//! Grant writes (spec/permissions.md §2, spec/keys.md §5-§8, spec/validity.md §1.7 List): grants with the
//! grantee's boxes, changes, removals and lowerings with the target's rotation, may-grant grants,
//! self-removals and finalizes, and the list a lowering carries.

use super::{Done, now_ts, put_grant};
use crate::apply::validity::{actor_key, perm_grant};
use crate::engine::{Core, Engine, State, Tx};
use crate::error::{Error, Result};
use crate::keys::act::{self, KeyWrite};
use crate::Mutation;
use osis_base::{Actor, CommitId, Role, Tid};
use osis_keys::Readers;
use osis_perm::types::End;
use osis_perm::{At, Grant as PermGrant};
use osis_schema::core_types::{self as ct, Grant};
use std::collections::BTreeSet;

/// A role-lowering grant write: `actor`'s new grant on the target (`None` removes it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lowering {
    pub actor: Actor,
    pub new: Option<Grant>,
    /// A removal's word (`new` `None`): retain or erase; `None`: the thing's default in force
    /// (spec/keys.md §13 Retain).
    pub retain: Option<bool>,
}

/// The value a removal saying retain writes (spec/permissions.md §2.2).
fn kept_end() -> Grant {
    crate::apply::validity::schema_grant(&PermGrant::kept_end())
}

/// `g` as a grant entry of `a`: one of a key actor holds its public keys, whatever it says
/// (spec/permissions.md §2.2 `keys`).
fn naming(core: &State, a: &Actor, mut g: Grant) -> Result<Grant> {
    g.keys = match a {
        Actor::Key(k) => Some(core.keys_of(k).cloned().ok_or(Error::Misuse("the key actor's public keys are not held"))?),
        Actor::Thing(_) => None,
    };
    Ok(g)
}

/// What `d` writes on the actor's grant on `target`, standing at `old`: `d.new`, or for a removal
/// saying retain the value that says so.
fn written(core: &crate::engine::Core, target: &Tid, old: Option<&PermGrant>, d: &Lowering) -> Result<Option<Grant>> {
    if d.new.is_some() {
        return match d.retain.is_some() || d.new.as_ref().is_some_and(|n| n.until == Some(osis_base::Time(0))) {
            true => Err(Error::Misuse("only a removal says retain or erase, by `retain`")),
            false => Ok(d.new.clone()),
        };
    }
    // only a grant at read or above retains a copy: a removal of a lower one is the plain reset
    // whatever it says
    let retain = old.is_some_and(|o| o.role >= Role::Read) && d.retain.unwrap_or_else(|| crate::apply::validity::retain_default(core, target));
    Ok(retain.then(kept_end))
}

/// What a grant hands its actor of what was written before it (spec/keys.md §8 Floors).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum History {
    /// Everything this node holds.
    All,
    /// Nothing: the grant's commit rotates the target, and the grant's floor is the new key's `n`.
    None,
}

/// Whether `g` is a grant of read or above, every `until` disregarded but a removal's: whom keys are
/// boxed to (spec/keys.md §4).
fn reads(g: Option<&PermGrant>) -> bool {
    g.is_some_and(|g| g.role >= Role::Read && !g.says_retain())
}

/// A grant of `grant` to `actor` on `target`, or a raise of it, signed as `author` (none: the node
/// thing), with its boxes at every tip this node holds (spec/keys.md §6). An admin's, or a may-grant
/// grant where the path gives that (spec/permissions.md §2.3). `frontier`: the list a grant that audits
/// carries.
pub(crate) fn grant_history(tx: &mut Tx<'_>, author: Option<Tid>, target: Tid, actor: Actor, grant: &Grant, frontier: Option<osis_perm::Frontier>, history: History) -> Result<Done> {
    if grant.until == Some(osis_base::Time(0)) {
        return Err(Error::Misuse("`until` 0 is a removal's saying retain"));
    }
    // the writer's check on a grant to the public (spec/permissions.md §2.4)
    if actor == Actor::PUBLIC && (grant.role > Role::Read || grant.may_grant) {
        return Err(Error::Misuse("the public is granted at most read, without may-grant"));
    }
    let who = tx.core.key_actor_of(author)?;
    let role = tx.core.usable(&target, tx.core.role_now(who, &target));
    let ts = now_ts(tx.core);
    let (old, held, may_grant, author_floor) = match tx.core.timelines().get(&target) {
        Some(tl) => (tl.roster(&target, At::now(ts)).get(&actor).copied(), tl.edges_at(None).get(&actor, &target).copied(), tl.may_grant(&who, &target, At::now(ts)), author_floor(tx.core, &who, &target)),
        None => (None, None, None, 0),
    };
    let below = held.is_some_and(|g| !g.says_retain() && g.role > grant.role);
    let admin = role == Some(Role::Admin);
    if admin && below {
        return Err(Error::Misuse("a grant below the actor's grant lowers it (use lower)"));
    }
    if !admin && (old.is_some() || below || history == History::None || !may_grant.is_some_and(|i| grant.role <= i)) {
        return Err(Error::Permission { tid: target, needs: Role::Admin });
    }
    // one reading the target already holds its history: a grant without it withholds nothing
    if history == History::None && (held.is_some_and(|g| !g.says_retain()) || grant.role < Role::Read) {
        return Err(Error::Misuse("a grant without history gives read to an actor that holds no role on the target"));
    }
    let mut grant = grant.clone();
    match &actor {
        Actor::Key(k) => {
            let keys = grant.keys.take().or_else(|| tx.core.keys_of(k).cloned()).filter(|x| x.id() == *k);
            grant.keys = Some(keys.ok_or(Error::Misuse("a key actor is granted a role with its public keys"))?);
        }
        Actor::Thing(m) if !m.is_public() && !tx.core.is_actor(m) => return Err(Error::NotActor(*m)),
        Actor::Thing(_) => grant.keys = None,
    }
    let secret = super::secret_for(tx, &target, &actor);
    grant.secret = Some(secret);
    let mut m = Mutation::new();
    reset_current(tx, &mut m, target, actor)?;
    if let Some(s) = author {
        m.sign_as(s);
    }
    let keys = match grant.role >= Role::Read {
        false => None,
        true => {
            let floor = grant.floor.unwrap_or(0).max(author_floor);
            let mut w = KeyWrite::new(&tx.core.st, target, |r: &mut Readers| {
                r.insert(actor, floor);
            });
            if let Some(k) = &grant.keys {
                w.knows(k.clone());
            }
            w.grants(actor, secret);
            if let Some(a) = tx.core.derives_from(&target).filter(|a| Actor::Thing(*a) != actor) {
                w.freeze(tx, &a)?;
            }
            // an actor with keys not held here would be boxed nowhere (spec/permissions.md §2.4)
            if let Actor::Thing(x) = actor
                && !actor_keys_held(&tx.core.st, &x)
            {
                return Err(Error::Misuse("the actor's current keys are not held"));
            }
            match history {
                History::None => grant.floor = Some(w.rotate(tx, true)?),
                History::All => w.box_at(tx, &actor)?,
            }
            Some(w)
        }
    };
    put_grant(tx, &mut m, target, actor, &grant)?;
    if let Some(f) = frontier {
        // it audits: below the grant as restored (spec/validity.md §1.1)
        m.ends.push(actor);
        m.frontier(f);
    }
    if !admin {
        m.unchecked();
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

/// Whether the keys `m` is boxed with are held: the public's are none.
pub(crate) fn actor_keys_held(st: &State, m: &Tid) -> bool {
    m.is_public() || !st.thing_keys(m).current().is_empty()
}

/// The floor of whom `who` grants by on `target` (spec/keys.md §8): that of the last grant of its path.
fn author_floor(core: &State, who: &Actor, target: &Tid) -> u64 {
    let Some(on) = core.timelines().on(target) else { return 0 };
    let reaches = |a: &Actor| a == who || a.thing().is_some_and(|m| core.role_now(who, &m).is_some());
    on.actors().into_iter().map(|x| x.0).filter(reaches).map(|a| on.floor(&a)).min().unwrap_or(0)
}

/// `actor`'s current entry on `target`: the one the grant write in force there in this node's
/// walk created (spec/permissions.md §2.1), whatever the `roles.0` state says of it (a void
/// finalize resets it in the state while the grant stands). At most one: a role commit creates
/// one entry per actor.
fn current_entry(tx: &Tx<'_>, target: &Tid, actor: &Actor) -> Option<(osis_crdt::Dot, osis_base::Value)> {
    let c = tx.core.timelines().get(target)?.in_force(actor, target)?;
    tx.core.ix.entry_actors.iter().find(|((t, _), (m, by))| t == target && m == actor && *by == c).map(|((_, d), (m, _))| (d.clone(), actor_key(m)))
}

/// Resets `actor`'s current entry on `target` in `m`, if it has one (spec/permissions.md §2.1):
/// every grant write does, so a actor's k-th write carries one reset, not k.
pub(crate) fn reset_current(tx: &Tx<'_>, m: &mut Mutation, target: Tid, actor: impl Into<Actor>) -> Result<bool> {
    let actor = actor.into();
    let Some(e) = current_entry(tx, &target, &actor) else { return Ok(false) };
    m.dead_resets.entry((target, super::ak("roles.0")?)).or_default().push(e);
    Ok(true)
}

/// The removal of `actor`'s grant on `target` in `m`: a reset of its current entry. A actor
/// with none (a mint admin's record grant, stored nowhere, or a grant already removed) gets an
/// entry of this delta reset in it: a removal naming the actor whose creation every reader
/// holds (spec/permissions.md §2.1), so it applies in any arrival order.
pub(crate) fn removal(tx: &Tx<'_>, m: &mut Mutation, target: Tid, actor: impl Into<Actor>) -> Result<()> {
    let actor = actor.into();
    m.ends.push(actor);
    if !reset_current(tx, m, target, actor)? {
        m.fresh_resets.entry((target, super::ak("roles.0")?)).or_default().push(actor_key(&actor));
    }
    Ok(())
}

/// A removal or lowering (or a self-removal) of `d.actor` on `target`, signed as `author`. An explicit
/// one carries the list and, where it takes an actor below read and the node may, the target's rotation
/// (spec/keys.md §5); a self-removal neither. With `others`, an explicit removal of those grants too,
/// under the same list and one rotation. With `trusting`, one by an admin this node's reading has
/// lowered (`Engine::trusting`).
pub(crate) fn lower_in(tx: &mut Tx<'_>, author: Option<Tid>, target: Tid, d: &Lowering, others: &[Actor], frontier: Option<osis_perm::Frontier>, trusting: Option<Trusting>) -> Result<Done> {
    let mut p = lowering(tx, author, target, d, others, frontier)?;
    let mut done = Done::default();
    let keys = match trusting {
        // its authority, path, basis and rotation as read trusting it
        Some(t) => {
            (p.m.path, p.m.head) = (Some(t.path), t.head);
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
    Ok(done)
}

/// The rotation a write on `target` taking `gone` below read carries: none where it takes nobody, the
/// node may not rotate, or the thing's keys follow its mint admin's still.
fn rotation(tx: &mut Tx<'_>, target: Tid, gone: &BTreeSet<Actor>) -> Result<Option<KeyWrite>> {
    let readers = tx.core.key_readers(&target);
    let mint = tx.core.mint_admin(&target).map(Actor::Thing);
    let boxed = tx.core.derives_from(&target).is_none() || mint.is_some_and(|m| gone.contains(&m));
    if !boxed || !tx.core.writes_keys(&target) || !gone.iter().any(|a| readers.contains_key(a)) {
        return Ok(None);
    }
    let mut w = KeyWrite::new(&tx.core.st, target, |r| r.retain(|a, _| !gone.contains(a)));
    w.rotate(tx, false)?;
    Ok(Some(w))
}

/// A lowering by an admin this node's reading has lowered, as read in the walk trusting it
/// (`Engine::trusting`).
pub(crate) struct Trusting {
    path: osis_commit::Path,
    head: Option<osis_commit::RoleHead>,
    keys: Option<KeyWrite>,
}

/// What a lowering's commit holds before its rotation.
struct Lowered {
    m: Mutation,
    selfr: bool,
    /// Its author holds admin on the target in this node's reading now.
    admin: bool,
    /// The actors it takes below read; none for a self-removal.
    gone: BTreeSet<Actor>,
}

fn lowering(tx: &mut Tx<'_>, author: Option<Tid>, target: Tid, d: &Lowering, others: &[Actor], frontier: Option<osis_perm::Frontier>) -> Result<Lowered> {
    let who = tx.core.key_actor_of(author)?;
    let ts = now_ts(tx.core);
    let tl = tx.core.timelines().get(&target).ok_or(Error::UnknownThing(target))?;
    let grant_of = |a: &Actor| tl.edges_at(None).get(a, &target).copied();
    let old = grant_of(&d.actor);
    let new = written(tx.core, &target, old.as_ref(), d)?;
    let new_p = new.as_ref().map(perm_grant);
    if old.is_some() && !osis_perm::types::lowers(new_p.as_ref(), old.as_ref()) {
        return Err(Error::Misuse("not a lowering write (use grant)"));
    }
    if old.is_none() && d.new.is_some() {
        return Err(Error::Misuse("no grant to lower"));
    }
    // the others removed in the same commit: distinct grants not removed explicitly yet, not the author's
    let mut all = vec![d.actor];
    for o in others {
        if d.new.is_some() || *o == who || all.contains(o) || grant_of(o).is_none() && !tl.lowered_unaudited(o, &target) {
            return Err(Error::Misuse("a removal of several actors removes distinct grants of others"));
        }
        all.push(*o);
    }
    let was_reading: BTreeSet<Actor> = all.iter().filter(|a| reads(grant_of(a).as_ref())).copied().collect();
    let selfr = old.is_some() && crate::apply::validity::self_removal(tx.core, &who, &target, &d.actor, ts);
    let admin = tx.core.usable(&target, tx.core.role_now(who, &target)) == Some(Role::Admin);
    if selfr && !others.is_empty() {
        return Err(Error::Permission { tid: target, needs: Role::Admin });
    }
    let mut m = Mutation::new();
    if let Some(s) = author {
        m.sign_as(s);
    }
    for a in &all {
        removal(tx, &mut m, target, *a)?;
    }
    if let Some(n) = &new {
        let n = naming(tx.core, &d.actor, n.clone())?;
        put_grant(tx, &mut m, target, d.actor, &n)?;
    }
    if selfr && new_p.is_none_or(|n| n.says_retain()) {
        m.opens = opens(tx.core, &target, &d.actor);
    }
    if !selfr && let Some(f) = frontier {
        m.frontier(f);
    }
    let gone = if selfr { BTreeSet::new() } else { was_reading.into_iter().filter(|a| *a != d.actor || !reads(new_p.as_ref())).collect() };
    Ok(Lowered { m, selfr, admin, gone })
}

impl Engine {
    /// A lowering by an author that holds admin on `target` only in its own walk trusting the lowering
    /// (spec/validity.md §5.2 Its own: its own removal not yet answered, a counter-removal): the
    /// path it states, the basis it names and the rotation it carries, read in a trial holding it
    /// trusted, undone after. `None` where its reading gives it admin, or for a self-removal;
    /// `Permission` where trusting it gives none.
    fn trusting(&mut self, author: Option<Tid>, target: Tid, d: &Lowering, others: &[Actor], frontier: &Option<osis_perm::Frontier>) -> Result<Option<Trusting>> {
        let who = self.core.key_actor_of(author)?;
        let admin = |st: &State| st.usable(&target, st.role_now(who, &target)) == Some(Role::Admin);
        let ts = self.core.peek_ts();
        let old = self.core.timelines().get(&target).and_then(|tl| tl.edges_at(None).get(&d.actor, &target).copied());
        if admin(&self.core) || old.is_some() && crate::apply::validity::self_removal(&self.core, &who, &target, &d.actor, ts) {
            return Ok(None);
        }
        let refused = || Error::Permission { tid: target, needs: Role::Admin };
        let f = frontier.as_ref().ok_or_else(refused)?;
        let new = written(&self.core, &target, old.as_ref(), d)?;
        let ops = std::iter::once((d.actor, new.as_ref().map(perm_grant))).chain(others.iter().map(|x| (*x, None))).map(|(actor, grant)| osis_perm::GrantOp { target, actor, grant, end: End::Named }).collect();
        let Actor::Key(key) = who else { return Err(refused()) };
        let r = osis_perm::RoleCommit { id: CommitId([0; 32]), ts, author: author.unwrap_or(self.core.tid()), key, listed: Vec::new(), direct: 0, frontier: Some(std::sync::Arc::new(f.clone())), ops };
        let (things, direct, _) = self.core.trusting_path(r).ok_or_else(refused)?;
        let path = osis_commit::Path { purge: 0, things, direct };
        let (d, frontier, others) = (d.clone(), frontier.clone(), others.to_vec());
        self.undone(|tx| {
            // the basis is of what was held before the lowering
            let held: BTreeSet<CommitId> = tx.core.on_thing(&target).collect();
            let mut p = lowering(tx, author, target, &d, &others, frontier)?;
            let gone = p.gone.clone();
            p.m.path = Some(path.clone());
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
            Ok(Some(Trusting { path, head, keys }))
        })
    }
}

/// What a leave of `actor` from `target` opens: the mark secret of each secret of its grant that what the leave names marks (spec/commits.md
/// §2 Opens); none of a record grant, which no commit made.
fn opens(core: &Core, target: &Tid, actor: &Actor) -> Option<osis_commit::Opens> {
    let names: Vec<_> = core.role_head(target).names().copied().collect();
    let now = osis_perm::timeline::key_of(osis_perm::Point { ts: core.peek_ts(), node: core.tid(), commit: CommitId([0; 32]) });
    let marks = |s: &[u8; 32]| !core.find_opened(&names, &osis_commit::Opens { keys: None, secrets: vec![*s] }, actor, &now).is_empty();
    let mut secrets: Vec<[u8; 32]> = core.ix.held.secrets_of(target, actor).map(|s| osis_commit::mark_secret(&s)).filter(marks).collect();
    secrets.sort_unstable();
    let keys = if let Actor::Key(k) = actor { core.keys_of(k).cloned() } else { None };
    (!secrets.is_empty()).then_some(osis_commit::Opens { keys, secrets })
}

impl State {
    /// The secret of the last applied write on `actor`'s grant on `target` held here that has one, else of the
    /// last held (spec/permissions.md §2.2 `secret`).
    pub(crate) fn grant_secret(&self, target: &Tid, actor: &Actor) -> Option<[u8; 32]> {
        let on = self.timelines().on(target)?;
        let held = on.held_by(*actor).filter_map(|(w, c, _)| Some(((on.is_applied(&w), c.point()), self.ix.held.secret_in(&c.id, actor)?)));
        held.max_by_key(|x| x.0).map(|x| x.1)
    }

    /// Whom a commit signed as `author` (none: the node thing) acts by: the key actor signing it.
    pub(crate) fn key_actor_of(&self, author: Option<Tid>) -> Result<Actor> {
        let s = author.unwrap_or(self.tid());
        let (_, named) = self.key_for(&s).ok_or(Error::Misuse("no key held with a grant on the author"))?;
        let key = named.or_else(|| self.created(&s).and_then(|r| r.key_actor()).map(|k| k.id())).unwrap_or(self.id.actor().id());
        Ok(Actor::Key(key))
    }

    /// The grants on `target` this node may finalize now (spec/permissions.md §2.3): past their `until`
    /// by its own clock, of a role at most its own there, itself holding write; not its own key
    /// actor's (that is a self-removal).
    pub(crate) fn finalizable(&self, target: &Tid) -> Vec<(Actor, PermGrant)> {
        let Some(on) = self.timelines().on(target) else { return Vec::new() };
        let timed: Vec<(Actor, PermGrant)> = on.actors().into_iter().filter(|(a, g)| g.until.is_some() && !g.says_retain() && !self.acts_as(a)).collect();
        let role = self.own_role(target).filter(|r| *r >= Role::Write && !timed.is_empty());
        self.time.at(|now| {
            let ts = super::ts_at(now);
            let ended = timed.iter().filter(|(_, g)| !g.alive_at(Some(ts)) && Some(g.role) <= role).copied().collect();
            (ended, timed.iter().filter_map(|(_, g)| g.until).map(|u| u.0).filter(|u| *u > now).min())
        })
    }
}

/// A finalize of the grants `ended` on `target` (`State::finalizable`): their removal with no list, each
/// saying retain or erase as its expiry would, and the rotation.
pub(crate) fn finalize_in(tx: &mut Tx<'_>, target: Tid, ended: &[(Actor, PermGrant)], done: &mut Done) -> Result<()> {
    let mut m = Mutation::new();
    for (a, g) in ended {
        removal(tx, &mut m, target, *a)?;
        if g.retain {
            let end = naming(tx.core, a, kept_end())?;
            put_grant(tx, &mut m, target, *a, &end)?;
        }
    }
    // a writer's write on `roles.0`: judged by the finalize authority, not an admin's
    m.unchecked();
    let gone = ended.iter().filter(|(_, g)| reads(Some(g))).map(|x| x.0).collect();
    match rotation(tx, target, &gone)? {
        Some(w) => act::commit(tx, m, w, done),
        None => {
            done.add(Engine::commit_tx(tx, m)?);
            Ok(())
        },
    }
}

impl Engine {
    /// Whether a removal from `t`, or a grant on it ending by `until`, retains a read-only copy
    /// unless its writer says otherwise: the `retain` of `t`'s current setting (spec/keys.md §13
    /// Retain).
    pub fn retains_by_default(&self, t: &Tid) -> bool {
        crate::apply::validity::retain_default(&self.core, t)
    }

    /// Grants `actor` the grant `grant` on `target`, or raises its grant (spec/permissions.md §2.4), as
    /// an admin of the target or by a may-grant. A key actor is granted with its public keys
    /// (spec/permissions.md §2.2), unless they are held.
    pub fn grant(&mut self, target: &Tid, actor: impl Into<Actor>, grant: &Grant) -> Result<Done> {
        self.grant_with(target, actor, grant, History::All)
    }

    /// `grant` handing `history` of what was written before it (spec/keys.md §8 Floors).
    pub fn grant_with(&mut self, target: &Tid, actor: impl Into<Actor>, grant: &Grant, history: History) -> Result<Done> {
        self.grant_signed_then(None, *target, actor.into(), grant, history, |_| Ok(()))
    }

    /// `grant_history` with the list of what this node received where the grant audits: an admin's below
    /// the grant as restored (spec/validity.md §1.1). Invariant: an explicit write that audits
    /// carries its author's list, else every write of the actor's it puts in question drops,
    /// received or not. `then` runs in the same transaction.
    pub(crate) fn grant_signed_then(&mut self, author: Option<Tid>, target: Tid, actor: Actor, grant: &Grant, history: History, then: impl FnOnce(&mut Tx<'_>) -> Result<()>) -> Result<Done> {
        let who = self.core.key_actor_of(author)?;
        let audits = self.core.role_now(who, &target) == Some(Role::Admin) && self.needs_frontier(&target, actor, Some(grant));
        let (frontier, covers) = match audits {
            true => {
                let ops = vec![osis_perm::GrantOp { target, actor, grant: Some(perm_grant(grant)), end: End::Named }];
                self.lowering_frontier(target, ops)?
            }
            false => (None, Vec::new()),
        };
        let mut done = self.run(|tx| {
            let done = grant_history(tx, author, target, actor, grant, frontier, history)?;
            then(tx)?;
            Ok(done)
        })?;
        done.commits.splice(0..0, covers);
        Ok(done)
    }

    /// Whether an explicit write of `grant` (`None`: a removal) on `actor`'s grant on `target`, stamped
    /// now, carries its author's list (spec/validity.md §1.7): a removal always (without one it is a
    /// finalize), another write when the grant as restored exceeds it.
    pub fn needs_frontier(&self, target: &Tid, actor: impl Into<Actor>, grant: Option<&Grant>) -> bool {
        let new = grant.map(perm_grant);
        new.is_none() || self.core.timelines().get(target).is_some_and(|tl| tl.audits(&actor.into(), target, new, self.core.peek_ts()))
    }

    /// The things a lowering of `actor` on `target` puts in question (spec/validity.md §1.4): what a
    /// caller syncs first when it wants the removal to keep more (spec/validity.md §1.8).
    pub fn removal_scope(&self, target: &Tid, actor: impl Into<Actor>) -> BTreeSet<Tid> {
        let scope = crate::apply::receipt::scope_of(&self.core, &[(actor.into(), *target)]);
        scope.roles.values().chain(scope.content.values()).flatten().copied().collect()
    }

    /// The frontier grant writes `ops` on `target`, stamped now, carry (spec/validity.md §1.7
    /// List): what this node received of the commits resting on the grants they lower
    /// (`receipt::scope_of`), and its own cover of what it no longer holds the ID of
    /// (`own_cover`). Returns the frontier and the own covers, which the caller's `Done` carries
    /// before the lowering. `None`: an unknown target.
    fn lowering_frontier(&mut self, target: Tid, ops: Vec<osis_perm::GrantOp>) -> Result<(Option<osis_perm::Frontier>, Vec<CommitId>)> {
        let as_of = self.core.now();
        if self.core.timelines().get(&target).is_none() {
            return Ok((None, Vec::new()));
        }
        let grants: Vec<(Actor, Tid)> = ops.iter().map(|o| (o.actor, o.target)).collect();
        let scope = crate::apply::receipt::scope_of(&self.core, &grants);
        let mut keep: BTreeSet<CommitId> = BTreeSet::new();
        let mut f = self.frontier_fitted(&scope, as_of, &keep)?;
        let named = self.own_cover(&scope)?;
        if !named.is_empty() {
            keep.extend(named.iter().copied());
            f = self.frontier_fitted(&scope, as_of, &keep)?;
        }
        let list = self.writers_list(target, &ops, f.commits);
        Ok((Some(osis_perm::Frontier::new(list)), named.into_iter().collect()))
    }

    /// Lowers or removes `d.actor`'s grant on `target` (spec/permissions.md §2, spec/validity.md §1): an
    /// explicit lowering by an admin, with the list of what this node had received, or a
    /// self-removal.
    pub fn lower(&mut self, target: &Tid, d: &Lowering) -> Result<Done> {
        self.remove_signed_then(None, target, d, &[], |_| Ok(()))
    }

    /// Whether writing `new` (`None`: a removal) on `actor`'s grant on `target` would leave `target`
    /// with no untimed admin here, so that it is refused unless meant (`leaving_adminless`).
    pub fn leaves_no_admin(&self, target: &Tid, actor: impl Into<Actor>, new: Option<&Grant>) -> bool {
        crate::apply::validity::leaves_no_admin(&self.core, target, &[(actor.into(), new.map(perm_grant))])
    }

    /// `f` with the grant writes it signs allowed to leave a thing with no untimed admin
    /// (notes/api.md, The last admin; otherwise `Error::LeavesNoAdmin`).
    pub fn leaving_adminless<R>(&mut self, f: impl FnOnce(&mut Engine) -> R) -> R {
        let was = std::mem::replace(&mut self.core.flows.leave_adminless, true);
        let r = f(self);
        self.core.flows.leave_adminless = was;
        r
    }

    /// `lower` signed as `author` that also removes `others` in the same commit under one rotation
    /// (spec/commits.md §2; `d.new` must then be `None`), then `then` in the same transaction.
    pub(crate) fn remove_signed_then(&mut self, author: Option<Tid>, target: &Tid, d: &Lowering, others: &[Actor], then: impl FnOnce(&mut Tx<'_>) -> Result<()>) -> Result<Done> {
        let t = *target;
        let old = self.core.timelines().get(&t).and_then(|tl| tl.edges_at(None).get(&d.actor, &t).copied());
        let new = written(&self.core, &t, old.as_ref(), d)?;
        let ops = std::iter::once((d.actor, new.as_ref().map(perm_grant))).chain(others.iter().map(|x| (*x, None))).map(|(actor, grant)| osis_perm::GrantOp { target: t, actor, grant, end: End::Named }).collect();
        let (frontier, covers) = if self.needs_frontier(&t, d.actor, new.as_ref()) { self.lowering_frontier(t, ops)? } else { (None, Vec::new()) };
        let trusting = self.trusting(author, t, d, others, &frontier)?;
        let d = d.clone();
        let mut done = self.run(|tx| {
            let done = lower_in(tx, author, t, &d, others, frontier, trusting)?;
            then(tx)?;
            Ok(done)
        })?;
        done.commits.splice(0..0, covers);
        Ok(done)
    }

    /// How this node may remove `actor`'s grant on `target` now, if at all: a self-removal (admin on the
    /// actor its only authority for it, spec/permissions.md §2.3), or an explicit lowering (admin on
    /// the target). Reads the clock up to the next `until` or role commit of the target's and the
    /// actor's components.
    pub fn may_remove(&mut self, target: &Tid, actor: impl Into<Actor>) -> Result<Option<Removal>> {
        let (actor, who) = (actor.into(), self.core.key_actor_of(None)?);
        let _horizon = self.core.bound_to_horizon([*target].into_iter().chain(actor.thing()));
        if crate::apply::validity::self_removal(&self.core, &who, target, &actor, now_ts(&self.core)) {
            return Ok(Some(Removal::SelfRemoval));
        }
        Ok((self.core.usable(target, self.core.role_now(who, target)) == Some(Role::Admin)).then_some(Removal::Explicit))
    }
}

/// How this node may remove an actor's grant (`Engine::may_remove`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Removal {
    /// A self-removal through admin on the actor: no list, no rotation, no pre-sync.
    SelfRemoval,
    /// An explicit lowering by an admin of the target, with this node's list.
    Explicit,
}
