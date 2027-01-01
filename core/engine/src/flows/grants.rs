//! Grant writes (spec/permissions.md §2, spec/keys.md §5-§8, spec/validity.md §1.7 Words): grants with the
//! grantee's seals, changes, revokes and lowerings with the target's rotation, may-grant grants
//! and self-revokes, and the list a lowering carries.

use super::{Done, put_grant};
use crate::apply::validity::{entry_key, perm_grant};
use crate::engine::{Engine, State, Tx};
use crate::error::{Error, Result};
use crate::keys::act::{self, KeyWrite};
use crate::Mutation;
use osis_base::{ActorId, Tid, CommitId, Role};
use osis_keys::Readers;
use osis_perm::{Grant as PermGrant, WriteId};
use osis_schema::core_types::{self as ct, Grant};
use std::collections::{BTreeMap, BTreeSet};

/// A role-lowering grant write: `actor`'s new grant on the target (`None` revokes it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lowering {
    pub actor: ActorId,
    pub new: Option<Grant>,
    /// A revoke's word (`new` `None`): retain or erase; `None`: the thing's default in force
    /// (spec/keys.md §13 Retain).
    pub retain: Option<bool>,
}

/// What `d` writes on the actor's grant on `target`, standing at `old`: `d.new`, and whether a revoke
/// says retain (spec/permissions.md §2.2).
fn written(core: &crate::engine::Core, target: &Tid, old: Option<&PermGrant>, d: &Lowering) -> Result<(Option<Grant>, bool)> {
    if d.new.is_some() {
        return match d.retain.is_some() {
            true => Err(Error::Misuse("only a revoke says retain or erase, by `retain`")),
            false => Ok((d.new.clone(), false)),
        };
    }
    // only a grant at read or above retains a copy: a revoke of a lower one erases whatever it says
    let retain = old.is_some_and(|o| o.role >= Role::Read) && d.retain.unwrap_or_else(|| crate::apply::validity::retain_default(core, target));
    Ok((None, retain))
}

/// What a grant hands its actor of what was written before it (spec/keys.md §8 Floors).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum History {
    /// Everything this node holds.
    All,
    /// Nothing: the grant's commit rotates the target, and the grant's floor is the new key's `n`.
    None,
}

/// Whether `g` is a grant of read or above: whom keys are sealed to
/// (spec/keys.md §4).
fn reads(g: Option<&PermGrant>) -> bool {
    g.is_some_and(|g| g.role >= Role::Read)
}

/// A grant of `grant` to `actor` on `target`, or a raise of it, written as `author` (none: whom of the node's may), with its seals at
/// every tip this node holds (spec/keys.md §6). An admin's, or a may-grant grant where the author's own grant lets it
/// (spec/permissions.md §2.3). `list`: the list a grant that audits carries.
pub(crate) fn grant_history(tx: &mut Tx<'_>, author: Option<ActorId>, target: Tid, actor: ActorId, grant: &Grant, list: Option<osis_perm::CommitList>, history: History) -> Result<Done> {
    let (who, admin) = tx.core.granter(author, &target, grant.role)?;
    let held = tx.core.grant_now(&target, &actor);
    let author_floor = tx.core.grant_now(&target, &who).and_then(|g| g.floor).unwrap_or(0);
    let below = held.is_some_and(|g| g.role > grant.role);
    if admin && below {
        return Err(Error::Misuse("a grant below the actor's grant lowers it (use lower)"));
    }
    if !admin && (held.is_some() || history == History::None ) {
        return Err(Error::Permission { tid: target, needs: Role::Admin });
    }
    // one reading the target already holds its history: a grant without it withholds nothing
    if history == History::None && (held.is_some() || grant.role < Role::Read) {
        return Err(Error::Misuse("a grant without history gives read to an actor that holds no role on the target"));
    }
    let mut grant = grant.clone();
    if tx.core.actor(&actor).is_none() {
        return Err(Error::UnknownActor(actor));
    }
    // by the actor's own grant it would take nothing, and so apply nowhere (spec/validity.md §1.3)
    if held == Some(perm_grant(&grant)) && list.is_none() {
        return Ok(Done::default());
    }
    let mut m = Mutation::new();
    reset_current(tx, &mut m, target, actor)?;
    m.author(who);
    let keys = match grant.role >= Role::Read {
        false => None,
        true => {
            let floor = grant.floor.unwrap_or(0).max(author_floor);
            let mut w = KeyWrite::new(&tx.core.st, target, |r: &mut Readers| {
                r.insert(actor, floor);
            });
            if let Some(a) = tx.core.derives_from(&target).filter(|a| *a != actor) {
                w.freeze(tx, &a)?;
            }
            // an actor with keys not held here would get no seal (spec/permissions.md §2.4)
            if !acting_keys_held(&tx.core.st, &actor) {
                return Err(Error::Misuse("the actor's current keys are not held"));
            }
            match history {
                History::None => grant.floor = Some(w.rotate(tx, true)?),
                History::All => w.seal_at_tips(tx, &actor)?,
            }
            Some(w)
        }
    };
    put_grant(&mut m, target, actor, &grant)?;
    if let Some(f) = list {
        // it audits: below the grant as restored (spec/validity.md §1.1)
        m.list(f);
    }
    if !admin {
        m.unchecked();
        m.level = Some(Role::Write);
    }
    let mut done = Done::default();
    match keys {
        Some(w) => act::commit(tx, m, w, &mut done)?,
        None => done.add(Engine::commit_tx(tx, m)?),
    }
    // without history: the current state under the new key, a snapshot owed of each aspect holding
    // content from before it (spec/keys.md §11), and the current history setting, written again
    if history == History::None {
        crate::retention::resnapshots::owe_state(tx, &target)?;
        if let Some(s) = crate::apply::validity::setting_now(tx.core, &target) {
            let mut m = Mutation::new();
            m.set(target, &ct::RETENTION, &*s)?;
            done.add(Engine::commit_tx(tx, m)?);
        }
    }
    Ok(done)
}

/// This node's actors, the public after those that say who it is.
fn public_last(own: &BTreeMap<ActorId, Role>) -> impl Iterator<Item = ActorId> {
    own.keys().copied().filter(|a| !a.is_public()).chain([ActorId::PUBLIC])
}

/// Whether the keys a seal to `m` is made with are held.
pub(crate) fn acting_keys_held(st: &State, m: &ActorId) -> bool {
    st.actor_view(m).is_some_and(|v| !v.current(Role::Read).is_empty())
}

/// `actor`'s current entry on `target`: the one the grant write in force there in this node's
/// walk created (spec/permissions.md §2.1), whatever the `roles.0` state says of it (a void
/// revoke resets it in the state while the grant stands). At most one: a role commit creates
/// one entry per actor.
fn current_entry(tx: &mut Tx<'_>, target: &Tid, actor: &ActorId) -> Result<Option<(osis_crdt::Dot, osis_base::Value)>> {
    let Some((WriteId(c, _), Some(_))) = tx.core.perm().on(target).last(actor, target, None) else { return Ok(None) };
    Ok(crate::apply::validity::entry_made(tx, &c, actor)?.map(|d| (d, entry_key(actor))))
}

/// Resets `actor`'s current entry on `target` in `m`, if it has one (spec/permissions.md §2.1):
/// every grant write does, so an actor's k-th write carries one reset, not k.
pub(crate) fn reset_current(tx: &mut Tx<'_>, m: &mut Mutation, target: Tid, actor: ActorId) -> Result<bool> {
    let Some(e) = current_entry(tx, &target, &actor)? else { return Ok(false) };
    m.dead_resets.entry((target, super::ak("roles.0")?)).or_default().push(e);
    Ok(true)
}

/// The revoke of `actor`'s grant on `target` in `m`: a reset of its current entry. An actor
/// with none (a mint admin's record grant, stored nowhere, or a grant already revoked) gets an
/// entry of this delta reset in it: a revoke naming the actor whose creation every reader
/// holds (spec/permissions.md §2.1), so it applies in any arrival order.
pub(crate) fn revoke(tx: &mut Tx<'_>, m: &mut Mutation, target: Tid, actor: ActorId) -> Result<()> {
    if !reset_current(tx, m, target, actor)? {
        m.fresh_resets.entry((target, super::ak("roles.0")?)).or_default().push(entry_key(&actor));
    }
    Ok(())
}

/// A revoke or lowering (or a self-revoke) of `d.actor` on `target`, by `author`. An explicit
/// one carries, where it takes an actor below read and the node may, the target's rotation
/// (spec/keys.md §5); a self-revoke none. With `others`, an explicit revoke of those grants too,
/// under the same list and one rotation. With `trusting`, one by an admin this node's reading has
/// lowered (`Engine::trusting`).
pub(crate) fn lower_in(tx: &mut Tx<'_>, author: Option<ActorId>, target: Tid, d: &Lowering, others: &[ActorId], list: Option<osis_perm::CommitList>, trusting: Option<Trusting>) -> Result<Done> {
    let mut p = lowering(tx, trusting.as_ref().map(|t| t.author).or(author), target, d, others, list)?;
    let mut done = Done::default();
    let keys = match trusting {
        // its authority, path, basis and rotation as read trusting it
        Some(t) => {
            p.m.head = t.head;
            p.m.unchecked();
            t.keys
        }
        None if !p.selfr && !p.admin => return Err(Error::Permission { tid: target, needs: Role::Admin }),
        None => {
            if p.selfr {
                p.m.unchecked();
            }
            rotation(tx, target, &p.gone)?
        }
    };
    match keys {
        Some(w) => act::commit(tx, p.m, w, &mut done)?,
        None => done.add(Engine::commit_tx(tx, p.m)?),
    }
    // whoever lowers, one that reads on too, replaces at once (spec/actors.md §8 When); but words come first (§5.4), and one who left
    // acts no more
    if !p.selfr {
        crate::flows::vouches::write_owed(tx)?;
        act::replace_behind(tx, target, &mut done)?;
    }
    Ok(done)
}

/// The rotation a write on `target` taking `gone` below read carries: none where it takes nobody, the
/// node may not rotate, or the thing's keys follow its mint admin's still.
fn rotation(tx: &mut Tx<'_>, target: Tid, gone: &BTreeSet<ActorId>) -> Result<Option<KeyWrite>> {
    let readers = tx.core.key_readers(&target);
    let mint = tx.core.mint_admin(&target);
    let sealed = tx.core.derives_from(&target).is_none() || mint.is_some_and(|m| gone.contains(&m));
    if !sealed || !tx.core.writes_keys(&target) || !gone.iter().any(|a| readers.contains_key(a)) {
        return Ok(None);
    }
    let mut w = KeyWrite::new(&tx.core.st, target, |r| r.retain(|a, _| !gone.contains(a)));
    w.rotate(tx, false)?;
    Ok(Some(w))
}

/// A lowering by an admin this node's reading has lowered, as read in the walk trusting it
/// (`Engine::trusting`).
pub(crate) struct Trusting {
    author: ActorId,
    head: Option<osis_commit::RoleHead>,
    keys: Option<KeyWrite>,
}

/// What a lowering's commit holds before its rotation.
struct Lowered {
    m: Mutation,
    selfr: bool,
    /// Its author holds admin on the target in this node's reading now.
    admin: bool,
    /// The actors it takes below read; none for a self-revoke.
    gone: BTreeSet<ActorId>,
}

fn lowering(tx: &mut Tx<'_>, author: Option<ActorId>, target: Tid, d: &Lowering, others: &[ActorId], list: Option<osis_perm::CommitList>) -> Result<Lowered> {
    if tx.core.created(&target).is_none() {
        return Err(Error::UnknownThing(target));
    }
    let grant_of = |a: &ActorId| tx.core.grant_now(&target, a);
    let selfr = tx.core.leaves(author, &target, &d.actor) && others.is_empty();
    let who = if selfr { d.actor } else { author.or_else(|| tx.core.writer(&[(target, Role::Admin)], None)).ok_or(Error::Permission { tid: target, needs: Role::Admin })? };
    // Invariant: the public lowers nothing of its own: every node reads it as nothing (spec/permissions.md §1.1)
    if who.is_public() && d.actor.is_public() {
        return Err(Error::Permission { tid: target, needs: Role::Admin });
    }
    let old = grant_of(&d.actor);
    let (new, retain) = written(tx.core, &target, old.as_ref(), d)?;
    let new_p = new.as_ref().map(perm_grant);
    if old.is_some() && !osis_perm::lowers(new_p.as_ref(), old.as_ref()) {
        return Err(Error::Misuse("not a lowering write (use grant)"));
    }
    if old.is_none() && d.new.is_some() {
        return Err(Error::Misuse("no grant to lower"));
    }
    // the others revoked in the same commit: distinct grants not revoked explicitly yet, not the author's
    let mut all = vec![d.actor];
    for o in others {
        if d.new.is_some() || *o == who || all.contains(o) || grant_of(o).is_none() && !tx.core.perm().on(&target).unanswered(o, &target) {
            return Err(Error::Misuse("a revoke of several actors revokes distinct grants of others"));
        }
        all.push(*o);
    }
    let was_reading: BTreeSet<ActorId> = all.iter().filter(|a| reads(grant_of(a).as_ref())).copied().collect();
    let admin = tx.core.usable(&target, tx.core.role_now(&who, &target)) == Some(Role::Admin);
    let mut m = Mutation::new();
    m.author(who);
    for a in &all {
        revoke(tx, &mut m, target, *a)?;
    }
    if retain {
        m.retains.push(d.actor);
    }
    if let Some(n) = &new {
        put_grant(&mut m, target, d.actor, n)?;
    }
    if let Some(f) = list {
        m.list(f);
    }
    let gone = if selfr { BTreeSet::new() } else { was_reading.into_iter().filter(|a| *a != d.actor || !reads(new_p.as_ref())).collect() };
    Ok(Lowered { m, selfr, admin, gone })
}

impl Engine {
    /// A lowering by an author that holds admin on `target` only with the lowering chosen
    /// (spec/validity.md §5.2 Its own: it answers its own revoke): the
    /// path it states, the basis it names and the rotation it carries, read in a trial holding it
    /// trusted, undone after. `None` where its reading gives it admin, or for a self-revoke;
    /// `Permission` where trusting it gives none.
    fn trusting(&mut self, author: Option<ActorId>, target: Tid, d: &Lowering, others: &[ActorId], list: &Option<osis_perm::CommitList>) -> Result<Option<Trusting>> {
        if self.core.leaves(author, &target, &d.actor) && others.is_empty() || self.core.writer(&[(target, Role::Admin)], None).is_some_and(|w| author.is_none_or(|a| a == w)) {
            return Ok(None);
        }
        let refused = || Error::Permission { tid: target, needs: Role::Admin };
        list.as_ref().ok_or_else(refused)?;
        // one that was an admin there once
        let once = |f: &ActorId| self.core.perm().on(&target).last_giving(f, &target, None).is_some_and(|g| g.1.role == Role::Admin) || self.core.mint_admin(&target) == Some(*f);
        let own = self.core.node_actors();
        let who = author.or_else(|| public_last(&own).find(|f| once(f) && self.core.signs(f) == Some(Role::Admin))).ok_or_else(refused)?;
        let admin = |st: &State| st.usable(&target, st.role_now(&who, &target)) == Some(Role::Admin);
        let (d, list, others) = (d.clone(), list.clone(), others.to_vec());
        self.undone(|tx| {
            // the basis is of what was held before the lowering
            let held: BTreeSet<CommitId> = tx.core.on_thing(&target).collect();
            let mut p = lowering(tx, Some(who), target, &d, &others, list)?;
            let gone = p.gone.clone();
            p.m.unchecked();
            Engine::commit_tx(tx, p.m)?;
            if !admin(&tx.core.st) {
                return Err(Error::Permission { tid: target, needs: Role::Admin });
            }
            let head = Some(tx.core.role_head_of(&target, |c| held.contains(c)));
            let keys = match gone.is_empty() || !tx.core.writes_keys(&target) {
                true => None,
                false => {
                    let mut w = KeyWrite::new(&tx.core.st, target, |_| ());
                    w.rotate(tx, false)?;
                    Some(w)
                }
            };
            Ok(Some(Trusting { author: who, head, keys }))
        })
    }
}

impl State {

    /// Who grants `role` on `target`, `author` where given, and whether as an admin of it: else by may-grant, which whoever has write
    /// behind the one that has it may use (spec/validity.md §1.3). `Permission`: the role on `target` this node lacks for either.
    pub(crate) fn granter(&self, author: Option<ActorId>, target: &Tid, role: Role) -> Result<(ActorId, bool)> {
        let own = self.node_actors();
        let admin = |f: &ActorId| self.role_now(f, target) == Some(Role::Admin) && self.signs(f) == Some(Role::Admin);
        let adds = |f: &ActorId| role < Role::Admin && self.perm().on(target).last_role(f, target).1 >= Some(role);
        let lets = |f: &ActorId| adds(f) && self.signs(f) >= Some(Role::Write);
        let refused = || {
            let short = author.map_or_else(|| own.keys().any(|f| !self.link_actors.contains_key(f) && adds(f) && !lets(f)), |f| adds(&f));
            Error::Permission { tid: *target, needs: if short { Role::Write } else { Role::Admin } }
        };
        let who = match author {
            Some(f) => Some(f),
            None => self.writer(&[(*target, Role::Admin)], None).or_else(|| public_last(&own).find(|f| !self.link_actors.contains_key(f) && lets(f))),
        }
        .ok_or_else(refused)?;
        let admin = admin(&who);
        match admin || lets(&who) {
            true if self.usable(target, Some(Role::Admin)) == Some(Role::Admin) => Ok((who, admin)),
            true => Err(Error::Permission { tid: *target, needs: Role::Admin }),
            false => Err(refused()),
        }
    }

    /// Whether a lowering of `actor`'s grant on `target`, by `author` where given, is a self-revoke (spec/permissions.md §2.3): this
    /// node writes it as that actor, for want of another of its own that is an admin there. Never one of the public's, which has
    /// none.
    pub(crate) fn leaves(&self, author: Option<ActorId>, target: &Tid, actor: &ActorId) -> bool {
        !actor.is_public() && author.or_else(|| self.writer(&[(*target, Role::Admin)], None)).is_none_or(|a| a == *actor) && self.grant_now(target, actor).is_some() && self.signs(actor) == Some(Role::Admin)
    }
}

impl Engine {
    /// Grants `actor` the grant `grant` on `target`, or raises its grant (spec/permissions.md §2.4), as
    /// an admin of the target or by a may-grant. `UnknownThing` where its key unit is not held.
    pub fn grant(&mut self, target: &Tid, actor: ActorId, grant: &Grant) -> Result<Done> {
        self.grant_with(target, actor, grant, History::All)
    }

    /// `grant` handing `history` of what was written before it (spec/keys.md §8 Floors).
    pub fn grant_with(&mut self, target: &Tid, actor: ActorId, grant: &Grant, history: History) -> Result<Done> {
        self.grant_signed_then(None, *target, actor, grant, history, |_| Ok(()))
    }

    /// `grant_history` with the list of what this node received where the grant audits: an admin's below
    /// the grant as restored (spec/validity.md §1.1). Invariant: an explicit write that audits
    /// carries its author's list, else every write of the actor's it puts in question drops,
    /// received or not. `then` runs in the same transaction.
    pub(crate) fn grant_signed_then(&mut self, author: Option<ActorId>, target: Tid, actor: ActorId, grant: &Grant, history: History, then: impl FnOnce(&mut Tx<'_>) -> Result<()>) -> Result<Done> {
        let who = self.core.granter(author, &target, grant.role).ok().filter(|x| x.1).map(|x| x.0);
        let audits = who.filter(|_| self.needs_list(&target, actor, Some(grant)));
        let (list, covers) = match audits {
            Some(who) => self.lowering_list(who, target, &[actor])?,
            None => (None, Vec::new()),
        };
        let mut done = self.run(|tx| {
            let done = grant_history(tx, author, target, actor, grant, list, history)?;
            then(tx)?;
            Ok(done)
        })?;
        done.commits.splice(0..0, covers);
        Ok(done)
    }

    /// Whether an explicit write of `grant` (`None`: a revoke) on `actor`'s grant on `target`, stamped
    /// now, carries its author's list (spec/validity.md §1.7): a revoke always, another write below admin when it
    /// takes anything.
    pub fn needs_list(&self, target: &Tid, actor: ActorId, grant: Option<&Grant>) -> bool {
        crate::apply::validity::lists(&self.core, &actor, target, grant.map(perm_grant))
    }

    /// The list that a lowering by `author` of the grants of `actors` on `target`, stamped now, carries (spec/validity.md §1.7
    /// List): what this node received of the commits resting on the grants they lower
    /// (`receipt::scope_of`), and its own cover of what it no longer holds the ID of
    /// (`own_cover`). Returns the list and the own covers, which the caller's `Done` carries
    /// before the lowering. `None`: an unknown target.
    pub(crate) fn lowering_list(&mut self, author: ActorId, target: Tid, actors: &[ActorId]) -> Result<(Option<osis_perm::CommitList>, Vec<CommitId>)> {
        let as_of = self.core.now();
        if self.core.created(&target).is_none() {
            return Ok((None, Vec::new()));
        }
        let grants: Vec<(ActorId, Tid)> = actors.iter().map(|a| (*a, target)).collect();
        let scope = crate::apply::receipt::scope_of(&grants);
        let mut keep: BTreeSet<CommitId> = BTreeSet::new();
        let mut f = self.list_fitted(&scope, as_of, &keep)?;
        // (whoever leaves has none: what stands by a cover of somebody else's does so by itself)
        let leaves = actors.iter().all(|a| *a == author);
        let named = if leaves { BTreeSet::new() } else { self.own_cover(&scope, author)? };
        if !named.is_empty() {
            keep.extend(named.iter().copied());
            f = self.list_fitted(&scope, as_of, &keep)?;
        }
        let list = self.writers_list(author, target, leaves, f.commits);
        Ok((Some(osis_perm::CommitList::new(list)), named.into_iter().collect()))
    }

    /// Lowers or revokes `d.actor`'s grant on `target` (spec/permissions.md §2, spec/validity.md §1): an
    /// explicit lowering by an admin, with the list of what this node had received, or a
    /// self-revoke.
    pub fn lower(&mut self, target: &Tid, d: &Lowering) -> Result<Done> {
        self.revoke_signed_then(None, target, d, &[], |_| Ok(()))
    }

    /// Revokes the grant of `actor`, one of this node's, on `target` as that actor itself (spec/permissions.md §2.3), whoever else of
    /// its own is an admin there. `retain` as a `Lowering`'s.
    pub fn leave(&mut self, target: &Tid, actor: ActorId, retain: Option<bool>) -> Result<Done> {
        self.revoke_signed_then(Some(actor), target, &Lowering { actor, new: None, retain }, &[], |_| Ok(()))
    }

    /// Whether writing `new` (`None`: a revoke) on `actor`'s grant on `target` would leave `target`
    /// with no admin here, so that it is refused unless meant (`leaving_adminless`).
    pub fn leaves_no_admin(&self, target: &Tid, actor: ActorId, new: Option<&Grant>) -> bool {
        crate::apply::validity::leaves_no_admin(&self.core, target, &[(actor, new.map(perm_grant))])
    }

    /// `f` with the grant writes it signs allowed to leave a thing with no admin
    /// (notes/api.md, The last admin; otherwise `Error::LeavesNoAdmin`).
    pub fn leaving_adminless<R>(&mut self, f: impl FnOnce(&mut Engine) -> R) -> R {
        let was = std::mem::replace(&mut self.core.flows.leave_adminless, true);
        let r = f(self);
        self.core.flows.leave_adminless = was;
        r
    }

    /// `lower` by `author` that also revokes `others` in the same commit under one rotation
    /// (spec/commits.md §2; `d.new` must then be `None`), then `then` in the same transaction.
    pub(crate) fn revoke_signed_then(&mut self, author: Option<ActorId>, target: &Tid, d: &Lowering, others: &[ActorId], then: impl FnOnce(&mut Tx<'_>) -> Result<()>) -> Result<Done> {
        let t = *target;
        let old = self.core.grant_now(&t, &d.actor);
        let (new, _) = written(&self.core, &t, old.as_ref(), d)?;
        let actors: Vec<ActorId> = std::iter::once(d.actor).chain(others.iter().copied()).collect();
        let who = author.or_else(|| self.core.writer(&[(t, Role::Admin)], None)).unwrap_or(self.core.me());
        // (who leaves speaks as itself)
        let who = if others.is_empty() && self.core.leaves(author, &t, &d.actor) { d.actor } else { who };
        let (list, covers) = if self.needs_list(&t, d.actor, new.as_ref()) { self.lowering_list(who, t, &actors)? } else { (None, Vec::new()) };
        let trusting = self.trusting(author, t, d, others, &list)?;
        let d = d.clone();
        let mut done = self.run(|tx| {
            let done = lower_in(tx, author, t, &d, others, list, trusting)?;
            then(tx)?;
            Ok(done)
        })?;
        done.commits.splice(0..0, covers);
        Ok(done)
    }

    /// How this node may revoke `actor`'s grant on `target` now, if at all: a self-revoke (admin on the
    /// actor its only authority for it, spec/permissions.md §2.3), or an explicit lowering (admin on
    /// the target).
    pub fn may_revoke(&self, target: &Tid, actor: ActorId) -> Result<Option<Revoke>> {
        if self.core.leaves(None, target, &actor) {
            return Ok(Some(Revoke::SelfRevoke));
        }
        let by = self.core.writer(&[(*target, Role::Admin)], None).filter(|w| !(w.is_public() && actor.is_public()));
        Ok((by.is_some() && self.core.usable(target, self.core.node_role(target)) == Some(Role::Admin)).then_some(Revoke::Explicit))
    }
}

/// How this node may revoke an actor's grant (`Engine::may_revoke`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Revoke {
    /// A self-revoke through admin on the actor: no rotation, no pre-sync.
    SelfRevoke,
    /// An explicit lowering by an admin of the target, with this node's list.
    Explicit,
}
