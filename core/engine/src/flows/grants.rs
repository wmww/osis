//! Grant writes (spec/permissions.md §2, spec/keys.md §12 Sealing, spec/validity.md §1.7 List, §1.8 The list): grants with the grantee's boxes, changes,
//! removals and lowerings carrying the target's rotation, may-grant grants and self-removals,
//! the frontier (spec/crypto.md §4).

use super::{Done, now_ts, put_grant, put_secrets};
use crate::engine::{Engine, Tx};
use crate::error::{Error, Result};
use crate::apply::validity::perm_grant;
use crate::rotation;
use crate::Mutation;
use crate::apply::validity::holder_key;
use osis_base::{CommitId, Holder, Role, Tid, Time};
use osis_keys::{Departure, ROLES, box_holder, roles_up_to};

use osis_perm::{At, Grant as PermGrant};
use osis_schema::core_types::{self as ct, Grant};
use std::collections::BTreeSet;

/// A role-lowering grant write: `holder`'s new grant on the target (`None` removes it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lowering {
    pub holder: Tid,
    pub new: Option<Grant>,
    /// A removal's word (`new` `None`): retain or erase; `None`: the thing's default in force
    /// (spec/keys.md §16, Retain).
    pub retain: Option<bool>,
}

/// What `d` writes on the holder's grant on `target`, standing at `old`: `d.new`, or for a removal
/// saying retain the value that says so (spec/keys.md §16, Retain).
fn written(core: &crate::engine::Core, target: &Tid, old: Option<&PermGrant>, d: &Lowering) -> Result<Option<Grant>> {
    if d.new.is_some() {
        return match d.retain.is_some() || d.new.as_ref().is_some_and(|n| n.until == Some(osis_base::Time(0))) {
            true => Err(Error::Misuse("only a removal says retain or erase, by `retain`")),
            false => Ok(d.new.clone()),
        };
    }
    // only a grant at read or above retains a copy (spec/keys.md §16 Retain): a removal of
    // a lower one is the plain reset whatever it says
    let retain = old.is_some_and(|o| o.role >= Role::Read) && d.retain.unwrap_or_else(|| crate::apply::validity::retain_default(core, target));
    Ok(retain.then_some(Grant { role: Role::Read, until: Some(osis_base::Time(0)), may_grant: false, retain: false, floor: None }))
}

/// What a grant hands its holder of what was written before it (spec/keys.md §8, Floors).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum History {
    /// Everything this node holds (the history boxes of each epoch it boxes).
    All,
    /// Nothing: the grant's commit makes a read rotation whose history box carries no earlier
    /// secret, and the grant's floor is its n (spec/keys.md §8 Without history).
    None,
}

/// A grant or a raise of `holder`'s grant on `target` by `who` (its node thing, or a held link key
/// signing), with the grantee's boxes for every granted role at each current epoch
/// (spec/keys.md §12 Sealing). An admin's grant, or a may-grant grant (spec/permissions.md §2.3) where
/// `who`'s effective may-grant allows it and the holder has no current grant. `leave`: the author's
/// own grant removed in the same commit (a single-use redemption, spec/links.md §1 Single use).
/// `frontier`: the one a grant that audits carries (`Engine::grant_signed_then`). `history`:
/// what it hands the holder of what was written before it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn grant_history(tx: &mut Tx<'_>, author: Option<Tid>, target: Tid, holder: Tid, grant: &Grant, leave: bool, frontier: Option<osis_perm::Frontier>, history: History) -> Result<Done> {
    let who = author.unwrap_or(tx.core.tid());
    if grant.until == Some(osis_base::Time(0)) {
        return Err(Error::Misuse("`until` 0 is a removal's saying retain"));
    }
    // the writer's check on a grant to the public (spec/permissions.md §2.5; no validity rule):
    // at most read, never may-grant. Nothing acts through the public, and every party opens its
    // boxes, so a write secret boxed to it would hand every party the secret for nothing
    if holder.is_public() && (grant.role > Role::Read || grant.may_grant) {
        return Err(Error::Misuse("the public is granted at most read, without may-grant"));
    }
    let role = tx.core.role_now(&who, &target);
    let admin = crate::engine::secrets::usable_role(tx.core, &target, role) == Some(Role::Admin);
    // a non-writer of the target's unit deposits its may-grant grant (spec/sync-judgement.md §1)
    let ts = now_ts(tx.core);
    let old = tx.core.timelines().get(&target).and_then(|tl| tl.roster(&target, At::now(ts)).get(&holder).copied());
    let may_grant = tx.core.timelines().get(&target).and_then(|tl| tl.may_grant(&who, &target, At::now(ts)));
    // below the holder's grant for keys (one past its `until` included, still in the state) a
    // grant would be the holder's departure, whose rotation it does not carry (spec/keys.md
    // §13 Rotation duties): a lowering makes it
    let below = tx.core.timelines().get(&target).is_some_and(|tl| rotation::key_role(tl.edges_at(None).get(&holder, &target)) > Some(grant.role));
    if admin && below {
        return Err(Error::Misuse("a grant below the holder's grant lowers it (use lower)"));
    }
    if !admin {
        let ok = old.is_none() && may_grant.is_some_and(|i| grant.role <= i);
        if !ok || below || history == History::None {
            return Err(Error::Permission { tid: target, needs: Role::Admin });
        }
    }
    // a holder reading the target already holds its history: a grant without history withholds nothing
    if history == History::None && tx.core.key_holders(&target).iter().any(|(m, _)| *m == holder) {
        return Err(Error::Misuse("a grant without history is for a holder that holds no role on the target"));
    }
    let mut done = Done::default();
    // only an actor is granted a role, refused at once otherwise (spec/permissions.md §2.5 Granting
    // to a thing); the public is no thing and needs no keys
    if !holder.is_public() && !tx.core.is_actor(&holder) {
        return Err(Error::NotActor(holder));
    }
    // a grant to a holder other than the mint admin makes each role it gives boxed
    // (spec/keys.md §3 Derived epochs, Freezing): write and admin, while derived, rotated random
    // first, so no derived write epoch reaches the holder (its node could recover the mint
    // admin's scalar from its additive write key); sync and read frozen in the grant itself
    let mint = tx.core.mint_admin(&target).filter(|m| *m != holder);
    if mint.is_some() && grant.role >= Role::Write {
        box_write(tx, who, target, grant.role, &mut done)?;
    }
    // rotate first where due (a holder's own epochs too, by this node where it may), then
    // box the holder at the current epochs held, blocked ones included: a box carrying a secret
    // is encrypted under its recipient's key, not under that epoch (spec/keys.md §11,
    // Encrypting under; `rotation::reseal_one` alike)
    let me = tx.core.tid();
    if !holder.is_public() {
        rotation::ensure_rotated(tx, me, holder, &mut done)?;
    }
    let mut roles = roles_up_to(grant.role);
    // a renewal of an ended grant is not finalized first: the grant writes it anew
    rotation::ensure_rotated_but(tx, who, target, &[holder], &BTreeSet::new(), &mut done)?;
    let epochs = tx.core.epochs(&target).ok_or(Error::Misuse("no secrets held for the target"))?;
    let keyless = rotation::grant_keyless(tx.core, &target, &holder);
    // a holder is boxed at the keyset Seal gives, per role (spec/keys.md §12 Sealing); one whose
    // grant would close a key cycle is keyless and boxed nothing; one this node can seal to no
    // keyset is left out, and re-sealed once its keys are reported (spec/keys.md §12 Reported)
    let rcpt = match keyless {
        true => None,
        false => match rotation::sealed_granted(tx, &who, &target, &holder, grant.role)? {
            // boxed at the floor this grant gives (spec/keys.md §8, A party's floor): its own
            // (a change keeping it), at least its author's
            rotation::Sealed::Boxed(r) => Some(osis_keys::Recipient { floor: grant.floor.unwrap_or(0).max(rotation::floors::holder_floor(tx.core, &target, &who)), ..r }),
            rotation::Sealed::Out => None,
        },
    };
    // the roles it leaves the holder out of record why, as a rotation's keysets do
    // (spec/keys.md §12 Left out): the holder's keysets blocked here, with their causes. A
    // record needs write (spec/keys.md §12 Sealing): a may-grant grant by a reader records nothing,
    // and its epochs, leaving the holder out unrecorded, are blocked where a departure is known
    let mut out = osis_keys::LeftOut::new();
    if !keyless && !holder.is_public() && role >= Some(Role::Write) {
        let boxed = rcpt.as_ref().map(|r| r.role);
        if boxed < Some(grant.role) {
            rotation::members::left_out(tx, &who, &target, &holder, grant.role, boxed, &mut out)?;
        }
    }
    let mut m = Mutation::new();
    reset_current(tx, &mut m, target, holder)?;
    if let Some(s) = author {
        m.sign_as(s);
    }
    // a box at a current epoch that would be stale as a box put later (spec/keys.md §5 Stale,
    // §12 Seal: naming a fork lowering the epoch does not) is none: the grant rotates that role in
    // its own commit, whose box names the lowering, where this node may; else the holder is left
    // out of it with nothing recorded, which blocks the epoch until a rotation
    let may = rotation::may_rotate(tx.core, &who, &target);
    let late = match &rcpt {
        Some(r) => rotation::members::late_roles(tx, &target, r)?.into_iter().filter(|r| roles.contains(r) && rotation::role_boxed(tx.core, &target, *r).is_some()).collect(),
        None => BTreeSet::new(),
    };
    let mut rotated: BTreeSet<Role> = late.iter().copied().filter(|r| may.contains(r)).collect();
    // a grant without history: a read rotation boxing every current holder and the
    // grantee, carrying no earlier secret; the grant's floor is its n (spec/keys.md §8, Floors)
    if history == History::None {
        if !may.contains(&Role::Read) {
            return Err(Error::Misuse("this node may not rotate the target's read role now"));
        }
        rotated.insert(Role::Read);
    }
    let mut grant = grant.clone();
    let rot = match rotated.is_empty() {
        true => None,
        false => {
            let mut boxing = rotation::recipients(tx, &who, &target, &[])?;
            boxing.holders.extend(rcpt.clone());
            for r in &rotated {
                if let Some(o) = out.remove(r) {
                    boxing.left_out.entry(*r).or_default().extend(o);
                }
            }
            let rot = rotation::rotation_into_with(tx, &mut m, target, &rotated, &epochs, &boxing, rotation::Departs::No, history == History::None, None)?;
            if history == History::None {
                grant.floor = rot.role(Role::Read).map(|x| x.epoch.n());
                // a re-add: boxes at each epoch the holder's removal's rotation listed that this node
                // holds (what its earlier nodes read before it left), below its floor; a holder that
                // holds the rest boxes them (the tip add)
                let listed = rotation::floors::removal_listed(tx.core, &target, &holder, &epochs, None);
                let held: BTreeSet<osis_crypto::Epoch> = listed.into_iter().filter(|e| epochs.read.is_established(e) && epochs.read.secret(e).is_some()).collect();
                if let Some(r) = rcpt.clone().filter(|_| !held.is_empty()) {
                    let w = osis_keys::box_dropped(&target, &epochs, &osis_keys::Recipient { floor: 0, ..r }, &held, &mut *tx.rng)?.ok_or(Error::Misuse("the holder's keyset is unknown"))?;
                    put_secrets(&mut m, target, &w, false)?;
                }
            }
            roles.retain(|r| !rotated.contains(r));
            Some(rot)
        }
    };
    let rcpt = match late.iter().find(|r| !rotated.contains(r)) {
        Some(r) => rcpt.and_then(|x| rotation::members::below(x, *r)),
        None => rcpt,
    };
    let freeze = match mint {
        Some(m) => freezing(tx, &who, target, m, &epochs, &roles, rcpt.as_ref())?,
        None => None,
    };
    if let Some((frozen, _)) = &freeze {
        roles.retain(|r| !frozen.contains(r));
    }
    let boxes = match rcpt {
        Some(rcpt) if !roles.is_empty() => {
            let hist = rotation::history_boxes(tx, &who, &target)?;
            Some(box_holder(&target, &epochs, &hist, &rcpt, &roles, &mut *tx.rng)?.ok_or(Error::Misuse("the holder's keyset is unknown"))?)
        }
        _ => None,
    };
    let grant = &grant;
    put_grant(&mut m, target, holder, grant)?;
    if leave {
        removal(tx, &mut m, target, who)?;
    }
    // its boxes are written as its author's re-seal would write them (spec/permissions.md §2.3
    // May-grant grant, spec/keys.md §12 What boxes): by a node that may not rotate a role it
    // boxes, as reader boxes beside whatever is at their keys, its history entries its own puts
    let reader = !roles_up_to(grant.role).iter().all(|r| may.contains(r));
    let place = |w: &osis_keys::SecretsWrite| match reader {
        true => osis_keys::SecretsWrite { readers: w.boxes.clone(), history: w.history.clone(), ..Default::default() },
        false => w.clone(),
    };
    if let Some(w) = &boxes {
        put_secrets(&mut m, target, &place(w), !admin)?;
    }
    let mut keys = osis_keys::KeysWrite::default();
    if let Some((_, (w, k))) = &freeze {
        put_secrets(&mut m, target, &place(w), !admin)?;
        keys = k.clone();
    }
    // its left-out records, at each current epoch of each role it leaves the holder out of
    for (r, ms) in &out {
        for (h, ks) in ms {
            for e in epochs.role(*r).current() {
                let k = ct::BoxKey { holder: osis_base::Weak(*h), role: *r, epoch: osis_keys::aspects::to_schema(&e) };
                keys.out.insert(k, ks.clone());
            }
        }
    }
    // the step entries its claims go under, where none this node derives is held
    if boxes.is_some() || freeze.is_some() {
        let frozen: Vec<osis_crypto::Epoch> = keys.keysets.get(&Role::Sync).and_then(|ks| osis_keys::aspects::from_schema(&ks.epoch).ok()).into_iter().collect();
        keys.steps = super::own_steps(tx.core, &target, &frozen);
    }
    super::put_keysets(&mut m, target, &keys)?;
    #[cfg(test)]
    if let Some(w) = tx.core.faults.junk_boxes.take() {
        put_secrets(&mut m, target, &w, !admin)?;
    }
    if let Some(f) = frontier {
        m.frontier(f);
    }
    if !admin {
        m.unchecked();
    }
    let c = Engine::commit_tx(tx, m)?;
    if let Some(rot) = &rot {
        rotation::recorded(tx, target, c, rot, &mut done)?;
    }
    // without history: the current state under the rotation, a snapshot owed of each aspect
    // holding content from before it (spec/keys.md §17, Granted without history), written right
    // after this transaction; and the current history setting, written again under it: the
    // holder opens no earlier one (spec/keys.md §8, Floors)
    let setting = match history {
        History::None => {
            rotation::floors::owe_state(tx, &target)?;
            crate::apply::validity::setting_now(tx.core, &target).map(|s| (*s).clone())
        }
        History::All => None,
    };
    done.add(c);
    if let Some(s) = setting {
        let mut m = Mutation::new();
        m.set(target, &ct::RETENTION, &s)?;
        done.add(Engine::commit_tx(tx, m)?);
    }
    Ok(done)
}

/// `holder`'s current entry on `target`: the one the grant write in force there in this node's
/// walk created (spec/permissions.md §2.1), whatever the `roles.0` state says of it (a void
/// finalize resets it in the state while the grant stands). At most one: a role commit creates
/// one entry per holder.
fn current_entry(tx: &Tx<'_>, target: &Tid, holder: &Holder) -> Option<(osis_crdt::Dot, osis_base::Value)> {
    let c = tx.core.timelines().get(target)?.in_force(holder, target)?;
    tx.core.ix.holder_keys.iter().find(|((t, _), (m, by))| t == target && m == holder && *by == c).map(|((_, d), (m, _))| (d.clone(), holder_key(m)))
}

/// Resets `holder`'s current entry on `target` in `m`, if it has one (spec/permissions.md §2.1):
/// every grant write does, so a holder's k-th write carries one reset, not k.
pub(crate) fn reset_current(tx: &Tx<'_>, m: &mut Mutation, target: Tid, holder: impl Into<Holder>) -> Result<bool> {
    let holder = holder.into();
    let Some(e) = current_entry(tx, &target, &holder) else { return Ok(false) };
    m.dead_resets.entry((target, super::ak("roles.0")?)).or_default().push(e);
    Ok(true)
}

/// The removal of `holder`'s grant on `target` in `m`: a reset of its current entry. A holder
/// with none (a mint admin's record grant, stored nowhere, or a grant already removed) gets an
/// entry of this delta reset in it: a removal naming the holder whose creation every reader
/// holds (spec/permissions.md §2.1), so it applies in any arrival order.
pub(crate) fn removal(tx: &Tx<'_>, m: &mut Mutation, target: Tid, holder: impl Into<Holder>) -> Result<()> {
    let holder = holder.into();
    if !reset_current(tx, m, target, holder)? {
        m.fresh_resets.entry((target, super::ak("roles.0")?)).or_default().push(holder_key(&holder));
    }
    Ok(())
}

/// A removal or lowering (or a self-removal) of `d.holder` on `target` by `who`: an explicit
/// lowering carries the frontier and the target's rotation of the roles the holder left in the
/// same commit (spec/keys.md §13 Rotation duties), after the cascade on the target, where `who` may rotate
/// those roles, else goes alone (its departure uncovered, the rotation due); no secret of the
/// target is needed
/// (the rotation supersedes every current epoch, held or not; a holder of one it lacks adds it
/// to the history). A self-removal carries no frontier and no rotation (the next node that may
/// rotate does), and the leaver drops what it lost. An explicit removal of an absent grant resets
/// its dead entries (spec/permissions.md §2.1). With `others`, an explicit removal of those
/// holders' grants too, under the same frontier and one rotation (spec/commits.md §2). With
/// `trusting`, a lowering by an admin this node's reading has lowered (`Engine::trusting`): its
/// path and rotation as read trusting it, no cascade.
pub(crate) fn lower_in(tx: &mut Tx<'_>, author: Option<Tid>, target: Tid, d: &Lowering, others: &[Tid], frontier: Option<osis_perm::Frontier>, trusting: Option<Trusting>) -> Result<Done> {
    let mut p = lowering(tx, author, target, d, others, frontier)?;
    let mut done = Done::default();
    let Some(t) = trusting else {
        if !p.selfr && !p.admin {
            return Err(Error::Permission { tid: target, needs: Role::Admin });
        }
        let mut roles = BTreeSet::new();
        if !p.selfr && !p.left.is_empty() {
            // boxing to the remaining holders encrypts under their keysets: the cascade first (no
            // finalize of a grant this commit removes; no rotation of a role of the target the
            // holders leave, which would box them at it: this commit rotates it)
            rotation::ensure_rotated_but(tx, p.who, target, &p.removing, &p.left, &mut done)?;
            roles = rotation::departure_rotates(tx, &p.who, &target, p.left.clone());
        }
        if p.selfr {
            p.m.unchecked();
        }
        rotation::commit_rotating(tx, p.m, p.who, target, &roles, &p.skip, p.departs, &mut done)?;
        return Ok(done);
    };
    // authority, path and rotation judged trusting it (`Engine::trusting`)
    p.m.path = Some(t.path);
    p.m.unchecked();
    match t.rotation {
        None => {
            let c = Engine::commit_tx(tx, p.m)?;
            done.add(c);
        }
        Some((r, rot)) => {
            merge_rotation(&mut p.m, r);
            let c = Engine::commit_tx(tx, p.m)?;
            rotation::recorded(tx, target, c, &rot, &mut done)?;
        }
    }
    Ok(done)
}

/// A lowering by an admin this node's reading has lowered, as read in the walk trusting it
/// (`Engine::trusting`): the path it states and the rotation it carries, if any.
pub(crate) struct Trusting {
    path: osis_commit::Path,
    rotation: Option<(Mutation, osis_keys::Rotation)>,
}

/// What a lowering's commit holds before its rotation (`lower_in`), and what its rotation reads.
struct Lowered {
    who: Tid,
    m: Mutation,
    selfr: bool,
    /// `who` holds admin on the target in this node's reading now.
    admin: bool,
    /// The holders lowered: `d.holder` and the others removed.
    removing: Vec<Tid>,
    /// The roles the holders left (none for a self-removal).
    left: BTreeSet<Role>,
    skip: Vec<(Tid, Option<Role>)>,
    departs: rotation::Departs,
}

/// The lowering `lower_in` writes, before its rotation.
fn lowering(tx: &mut Tx<'_>, author: Option<Tid>, target: Tid, d: &Lowering, others: &[Tid], frontier: Option<osis_perm::Frontier>) -> Result<Lowered> {
    let who = author.unwrap_or(tx.core.tid());
    let holder = d.holder;
    let ts = now_ts(tx.core);
    let tl = tx.core.timelines().get(&target).ok_or(Error::UnknownThing(target))?;
    let old = tl.edges_at(None).get(&holder, &target).copied();
    let new = written(tx.core, &target, old.as_ref(), d)?;
    let new_p = new.as_ref().map(perm_grant);
    if old.is_some() && !osis_perm::types::lowers(new_p.as_ref(), old.as_ref()) {
        return Err(Error::Misuse("not a lowering write (use grant)"));
    }
    // the other holders removed in the same commit: distinct present grants, not the author's
    let mut gone: Vec<(Tid, PermGrant)> = Vec::new();
    for o in others {
        let e = tl.edges_at(None).get(o, &target).copied().ok_or(Error::Misuse("no grant to remove"))?;
        if d.new.is_some() || *o == holder || *o == who || gone.iter().any(|(x, _)| x == o) {
            return Err(Error::Misuse("a removal of several holders removes distinct grants of others"));
        }
        gone.push((*o, e));
    }
    let selfr = old.is_some() && crate::apply::validity::self_removal(tx.core, &who, &target, &holder, ts);
    let admin = crate::engine::secrets::usable_role_now(tx.core, &who, &target) == Some(Role::Admin);
    if selfr && !gone.is_empty() {
        return Err(Error::Permission { tid: target, needs: Role::Admin });
    }
    let mut m = Mutation::new();
    // before the rotation: a departing commit's names carry its author (`rotation_into`)
    if let Some(s) = author {
        m.sign_as(s);
    }
    if old.is_none() && d.new.is_some() {
        return Err(Error::Misuse("no grant to lower"));
    }
    removal(tx, &mut m, target, holder)?;
    if let Some(n) = &new {
        put_grant(&mut m, target, holder, n)?;
    }
    for (o, _) in &gone {
        removal(tx, &mut m, target, *o)?;
    }
    if !selfr && let Some(f) = frontier {
        m.frontier(f);
    }
    // departures for keys: roles with `until` disregarded (spec/keys.md §10 Departures and covering), so a removal of an
    // grant past its `until` is the departure and rotates
    let new_role = rotation::key_role(new_p.as_ref());
    let mut left: BTreeSet<Role> = BTreeSet::new();
    let mut pending = Vec::new();
    // an explicit lowering from write or above lowers a writer or admin (spec/validity.md
    // §1.1): the target's keysets in this commit carry it (spec/keys.md §5, Carried
    // lowerings)
    let mut lowers = false;
    let removing: Vec<Tid> = std::iter::once(holder).chain(gone.iter().map(|(x, _)| *x)).collect();
    for (x, o, n) in std::iter::once((holder, old, new_role)).chain(gone.iter().map(|(x, e)| (*x, Some(*e), None))) {
        let held_role = rotation::key_role(o.as_ref());
        lowers |= !selfr && held_role >= Some(Role::Write) && n < held_role;
        if let Some(dep) = Departure::of_change(x, held_role, n) {
            left.extend(ROLES.into_iter().filter(|r| *r >= dep.from && Some(*r) <= held_role));
            pending.push(dep);
        }
    }
    // the mint admin's departure (spec/keys.md §3 Derived and boxed roles): derived epochs of the roles it left stop
    // being current, and the roles it left rotate random
    if removing.iter().any(|x| tx.core.mint_admin(&target) == Some(*x)) {
        tx.random.push(target);
    }
    if selfr {
        left.clear();
    }
    let skip = std::iter::once((holder, new_role)).chain(gone.iter().map(|(x, _)| (*x, None))).collect();
    let departs = match (pending.is_empty(), lowers) {
        (true, _) => rotation::Departs::No,
        (false, false) => rotation::Departs::Holder,
        (false, true) => rotation::Departs::Lowering,
    };
    Ok(Lowered { who, m, selfr, admin, removing, left, skip, departs })
}

/// `m` carrying rotation `r`'s writes (`rotation::rotation_into` on a mutation of its own).
fn merge_rotation(m: &mut Mutation, r: Mutation) {
    m.aspects.extend(r.aspects);
    m.dead_resets.extend(r.dead_resets);
    m.fresh_resets.extend(r.fresh_resets);
    m.ts = r.ts.or(m.ts);
    m.blind = r.blind.or(m.blind);
}

impl Engine {
    /// A lowering by `author` (`None`: this node) of `d` and `others` on `target` with frontier
    /// `frontier`, where `author` holds admin there only in its own walk trusting the lowering
    /// (spec/validity.md §5.2 Its own, §1.8: its own removal not yet answered, a
    /// counter-removal): the path it states and the rotation it carries, read in a trial holding
    /// it trusted, undone after. `None` where its reading gives it admin, or for a self-removal;
    /// `Permission` where trusting it gives none.
    fn trusting(&mut self, author: Option<Tid>, target: Tid, d: &Lowering, others: &[Tid], frontier: &Option<osis_perm::Frontier>) -> Result<Option<Trusting>> {
        let who = author.unwrap_or(self.core.tid());
        if crate::engine::secrets::usable_role_now(&self.core, &who, &target) == Some(Role::Admin) {
            return Ok(None);
        }
        let ts = self.core.peek_ts();
        if self.core.timelines().get(&target).is_some_and(|tl| tl.edges_at(None).get(&d.holder, &target).is_some()) && crate::apply::validity::self_removal(&self.core, &who, &target, &d.holder, ts) {
            return Ok(None);
        }
        let Some(f) = frontier else { return Err(Error::Permission { tid: target, needs: Role::Admin }) };
        let new = match self.core.timelines().get(&target) {
            Some(tl) => written(&self.core, &target, tl.edges_at(None).get(&d.holder, &target), d)?,
            None => None,
        };
        let ops: Vec<osis_perm::GrantOp> = std::iter::once((d.holder, new.as_ref().map(perm_grant))).chain(others.iter().map(|x| (*x, None))).map(|(h, grant)| osis_perm::GrantOp { target, holder: Holder::Thing(h), grant }).collect();
        let key = self.core.created(&who).and_then(osis_base::CreationRecord::key).unwrap_or(osis_base::SignKey([0; 32]));
        let r = osis_perm::RoleCommit { id: CommitId([0; 32]), ts, author: who, key, listed: Vec::new(), direct: 0, frontier: Some(std::sync::Arc::new(f.clone())), ops };
        let Some((things, direct, _)) = self.core.trusting_path(r) else { return Err(Error::Permission { tid: target, needs: Role::Admin }) };
        let path = osis_commit::Path { purge: 0, things, direct };
        let (d, frontier, others) = (d.clone(), frontier.clone(), others.to_vec());
        self.undone(|tx| {
            // the lowering alone, held and trusted as its own: the reading trusting it
            let mut p = lowering(tx, author, target, &d, &others, frontier)?;
            p.m.path = Some(path.clone());
            p.m.unchecked();
            let stand_in = Engine::commit_tx(tx, p.m.clone())?;
            if crate::engine::secrets::usable_role_now(tx.core, &p.who, &target) != Some(Role::Admin) {
                return Err(Error::Permission { tid: target, needs: Role::Admin });
            }
            let roles = rotation::departure_rotates(tx, &p.who, &target, p.left.clone());
            let rotation = if roles.is_empty() {
                None
            } else {
                let held = tx.core.epochs(&target).ok_or(Error::Misuse("no secrets held for the thing"))?;
                let holders = rotation::recipients(tx, &p.who, &target, &p.skip)?;
                let mut r = Mutation::new();
                r.author = p.m.author;
                r.stood_for_by = stand_in;
                let rot = rotation::rotation_into(tx, &mut r, target, &roles, &held, &holders, p.departs)?;
                Some((r, rot))
            };
            Ok(Some(Trusting { path, rotation }))
        })
    }
}

/// The grants on `target` that `who` (its node thing, or a link key it signs as) may finalize now
/// (spec/permissions.md §2.3), each with whether its finalize says retain: past their `until` by
/// this node's clock (a grant the timeline holds with every applied write in effect), of a role
/// at most `who`'s own there, `who` holding write; not its own (that is a self-removal).
pub(crate) fn finalizable(core: &crate::engine::Core, who: &Tid, target: &Tid) -> Vec<(Tid, PermGrant, bool)> {
    let ts = now_ts(core);
    // read by the grants on `target` and what reaches it (`Timelines::on`, `role`)
    let Some(on) = core.timelines().on(target) else { return Vec::new() };
    let role = core.timelines().role(who, target, At::now(ts));
    if role < Some(Role::Write) {
        return Vec::new();
    }
    let ended: Vec<(Tid, PermGrant)> = on.holders().into_iter().filter(|(m, e)| m != who && e.until.is_some() && !e.says_retain() && !e.alive_at(Some(ts)) && Some(e.role) <= role).collect();
    if ended.is_empty() {
        return Vec::new();
    }
    // it says what the expiry would (spec/keys.md §16, Retain): what the grant was written
    // with
    ended.into_iter().map(|(m, e)| (m, e, e.retain)).collect()
}

/// A finalize by `who` of the grants `ended` on `target` (`finalizable`; spec/permissions.md §2.3):
/// their removal with no frontier, each saying retain or erase as its expiry would, and the
/// rotation of the roles they held that `who` may rotate, in one role commit, none of `kept`
/// (the roles a removal of the same act rotates, `rotation::Keep`). The cascade below
/// `target` is the caller's (`rotation::ensure_rotated`).
pub(crate) fn finalize_in(tx: &mut Tx<'_>, who: Tid, target: Tid, ended: &[(Tid, PermGrant, bool)], kept: &BTreeSet<Role>, done: &mut Done) -> Result<()> {
    let mut m = Mutation::new();
    if who != tx.core.tid() {
        m.sign_as(who);
    }
    let mut left: BTreeSet<Role> = BTreeSet::new();
    let mut pending = Vec::new();
    for (x, e, keep) in ended {
        removal(tx, &mut m, target, *x)?;
        if *keep {
            put_grant(&mut m, target, *x, &Grant { role: Role::Read, until: Some(Time(0)), may_grant: false, retain: false, floor: None })?;
        }
        if let Some(dep) = Departure::of_change(*x, Some(e.role), None) {
            left.extend(ROLES.into_iter().filter(|r| *r <= e.role));
            pending.push(dep);
        }
    }
    left.retain(|r| !kept.contains(r));
    let roles = rotation::departure_rotates(tx, &who, &target, left);
    let skip: Vec<(Tid, Option<Role>)> = ended.iter().map(|(x, _, _)| (*x, None)).collect();
    // a finalize lowers nobody (spec/validity.md §1.3 Passes: it audits nothing)
    let departs = if pending.is_empty() { rotation::Departs::No } else { rotation::Departs::Holder };
    // a writer's write on `roles.0`: judged by the finalize authority, not an admin's
    m.unchecked();
    rotation::commit_rotating(tx, m, who, target, &roles, &skip, departs, done).map(|_| ())
}

/// Before a grant of `role` (write or admin) on `target` to a holder other than its mint admin
/// (spec/keys.md §3 Derived epochs, Freezing): each of `target`'s write and admin roles the
/// grant gives that is still derived and has a current derived epoch rotated random (one whose
/// current epochs are all random already needs none), and every rotation of `target` in this
/// transaction random (`Tx::random`: the grant's write has not applied yet).
fn box_write(tx: &mut Tx<'_>, who: Tid, target: Tid, role: Role, done: &mut Done) -> Result<()> {
    let epochs = tx.core.epochs(&target);
    let derived = |r: Role| epochs.as_ref().is_some_and(|e| e.role(r).current().iter().any(|x| e.role(r).get(x).is_some_and(osis_keys::EpochInfo::is_derived)));
    let roles: BTreeSet<Role> = [Role::Write, Role::Admin].into_iter().filter(|r| *r <= role && rotation::role_boxed(tx.core, &target, *r).is_none() && derived(*r)).collect();
    tx.random.push(target);
    if !roles.is_empty() {
        rotation::rotate_roles(tx, who, target, &roles, done)?;
    }
    Ok(())
}

/// The roles a freezing grant freezes, with the boxes, history boxes and keysets it writes.
type Frozen = (BTreeSet<Role>, (osis_keys::SecretsWrite, osis_keys::KeysWrite));

/// What a grant of `roles` on `target` to a holder other than its mint admin `m` freezes
/// (spec/keys.md §3 Derived epochs, Freezing): each of sync and read among `roles` whose newest
/// current epoch held is derived and named by no frozen keyset (r still derived, or a junk
/// keyset's derivation, `EpochInfo::unkeyed`), with the boxes of that epoch to the
/// grantee (`rcpt`, where boxed) and to `m`, its history box and frozen keyset. `None` where
/// nothing freezes.
///
/// Invariant: a frozen epoch is boxed to `m` at the epoch of `m` it derives from, so once `m`
/// rotates (a party leaving it, who derives that epoch) the box is stale at every node and a
/// node that may rotate `target` rotates it random before encrypting under it again (models
/// depjoint, depcarry C_f1; control E_f1stale).
fn freezing(tx: &mut Tx<'_>, who: &Tid, target: Tid, m: Tid, epochs: &osis_keys::ThingEpochs, roles: &BTreeSet<Role>, rcpt: Option<&osis_keys::Recipient>) -> Result<Option<Frozen>> {
    let mut frozen = Vec::new();
    for r in [Role::Sync, Role::Read].into_iter().filter(|r| roles.contains(r)) {
        let re = epochs.role(r);
        let Some((e, _)) = re.newest_held() else { continue };
        let Some(d) = re.get(&e).filter(|i| !i.is_frozen()).and_then(|i| i.derived) else { continue };
        frozen.push(osis_keys::Freeze { role: r, epoch: e, base: d });
    }
    if frozen.is_empty() {
        return Ok(None);
    }
    let top = frozen.iter().map(|f| f.role).max().unwrap_or(Role::Sync);
    let to_m = match rotation::sealed_granted(tx, who, &target, &m, top)? {
        rotation::Sealed::Boxed(r) => r,
        rotation::Sealed::Out => return Err(Error::Misuse("the mint admin's keyset is unknown")),
    };
    let hist = rotation::history_boxes(tx, who, &target)?;
    let rcpts: Vec<osis_keys::Recipient> = rcpt.cloned().into_iter().chain([to_m]).collect();
    let w = osis_keys::freeze(&target, epochs, &hist, &rcpts, &frozen, &mut *tx.rng)?.ok_or(Error::Misuse("a keyset is unknown"))?;
    Ok(Some((frozen.iter().map(|f| f.role).collect(), w)))
}

impl Engine {
    /// Whether a removal from `t`, or a grant on it ending by `until`, retains a read-only copy
    /// unless its writer says otherwise: the `retain` of `t`'s current setting (spec/keys.md
    /// §16, Retain). A timed grant carries what it was written with (`Grant::retain`).
    pub fn retains_by_default(&self, t: &Tid) -> bool {
        crate::apply::validity::retain_default(&self.core, t)
    }

    /// Grants `holder` the grant `grant` on `target`, or raises its grant (spec/permissions.md §2.5),
    /// as an admin of the target or by a may-grant. Only an actor is granted (`Error::NotActor`); a
    /// write or admin grant outside the target's mint admin keys the mint admin and rotates
    /// derived write and admin epochs random first (spec/keys.md §3 Derived epochs).
    pub fn grant(&mut self, target: &Tid, holder: &Tid, grant: &Grant) -> Result<Done> {
        self.grant_with(target, holder, grant, History::All)
    }

    /// `grant` handing `history` of what was written before it (spec/keys.md §8, Floors): a
    /// grant without it makes a read rotation, so `holder` reads only what is written under its epoch and
    /// those after it. An admin's grant to a holder holding no role on the target.
    pub fn grant_with(&mut self, target: &Tid, holder: &Tid, grant: &Grant, history: History) -> Result<Done> {
        self.grant_signed_then(None, *target, *holder, grant, false, history, |_| Ok(()))
    }

    /// Writes `key`'s grant on `target` (spec/permissions.md §1.2 Key grant, §2.4 Key grants): `grant`
    /// grants or changes it, `None` removes it. A grant write as any other, by this node as itself:
    /// an admin's explicit write (a lowering of the grant as restored carrying its frontier: what
    /// this node received of the commits signed as `target`, those `key` signed among them), or a
    /// may-grant grant of a key holding none. Nothing is sealed to a key: no boxes, no rotation, no
    /// delivery. `key` then signs as `target` (`Mutation::sign_as`) where its key store holds it.
    pub fn grant_key(&mut self, target: &Tid, key: &osis_base::SignKey, grant: Option<&Grant>) -> Result<Done> {
        if grant.is_some_and(|e| !crate::apply::validity::perm_grant(e).fits_key()) {
            return Err(Error::Misuse("a key's grant carries no retain, no floor and no until 0"));
        }
        let (t, holder) = (*target, Holder::Key(*key));
        let me = self.core.tid();
        let admin = self.core.role_now(&me, &t) == Some(Role::Admin);
        let (frontier, covers) = match admin && self.needs_frontier_of(&t, &holder, grant) {
            true => self.lowering_frontier(t, vec![osis_perm::GrantOp { target: t, holder, grant: grant.map(perm_grant) }])?,
            false => (None, Vec::new()),
        };
        let grant = grant.cloned();
        let mut done = self.run(|tx| {
            let admin = crate::engine::secrets::usable_role_now(tx.core, &me, &t) == Some(Role::Admin);
            // a may-grant grant: a new grant, up to the role the path gives may-grant at (§2.3)
            if !admin {
                let ts = now_ts(tx.core);
                let may = tx.core.timelines().get(&t).and_then(|tl| tl.may_grant(&me, &t, At::now(ts)));
                let fresh = tx.core.timelines().key_grant(key, &t).is_none_or(|e| !e.alive_at(Some(ts)));
                if !grant.as_ref().is_some_and(|e| fresh && may.is_some_and(|r| e.role <= r)) {
                    return Err(Error::Permission { tid: t, needs: Role::Admin });
                }
            }
            let mut m = Mutation::new();
            match &grant {
                Some(e) => {
                    reset_current(tx, &mut m, t, holder)?;
                    put_grant(&mut m, t, holder, e)?;
                }
                None => removal(tx, &mut m, t, holder)?,
            }
            if let Some(f) = frontier {
                m.frontier(f);
            }
            if !admin {
                m.unchecked();
            }
            let mut done = Done::default();
            done.add(Engine::commit_tx(tx, m)?);
            Ok(done)
        })?;
        done.commits.splice(0..0, covers);
        Ok(done)
    }

    /// `grant_history` with the frontier of what this node received when the grant audits: an admin's
    /// grant below the grant as restored (spec/validity.md §1.1), such as a may-grant taken
    /// away or a role below one the holder lost with no explicit write on the grant since. Invariant: an
    /// explicit write that audits carries its author's frontier, else every write of the holder's
    /// it puts in question drops, received or not. `then` runs in the same transaction.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn grant_signed_then(&mut self, author: Option<Tid>, target: Tid, holder: Tid, grant: &Grant, leave: bool, history: History, then: impl FnOnce(&mut Tx<'_>) -> Result<()>) -> Result<Done> {
        let who = author.unwrap_or(self.core.tid());
        let new = Some(perm_grant(grant));
        let audits = self.core.role_now(&who, &target) == Some(Role::Admin) && self.needs_frontier(&target, &holder, Some(grant));
        let frontier = match audits {
            true => {
                let ops: Vec<osis_perm::GrantOp> = std::iter::once((holder, new)).chain(leave.then_some((who, None))).map(|(holder, grant)| osis_perm::GrantOp { target, holder: osis_base::Holder::Thing(holder), grant }).collect();
                self.lowering_frontier(target, ops)?
            }
            false => (None, Vec::new()),
        };
        let (frontier, covers) = frontier;
        let mut done = self.run(|tx| {
            let done = grant_history(tx, author, target, holder, grant, leave, frontier, history)?;
            then(tx)?;
            Ok(done)
        })?;
        done.commits.splice(0..0, covers);
        Ok(done)
    }

    /// Whether an explicit write of `grant` (`None`: a removal) on `holder`'s grant on `target`,
    /// stamped now, carries its author's frontier (spec/validity.md §1.7): a removal
    /// always (without one it is a finalize), another write when the grant as restored exceeds it
    /// (an `until` alive then takes nothing). The writer rule refuses either way of getting it
    /// wrong (`check_content_rules`).
    pub fn needs_frontier(&self, target: &Tid, holder: &Tid, grant: Option<&Grant>) -> bool {
        self.needs_frontier_of(target, &Holder::Thing(*holder), grant)
    }

    /// `needs_frontier` of a thing's grant or a key's.
    fn needs_frontier_of(&self, target: &Tid, holder: &Holder, grant: Option<&Grant>) -> bool {
        let new = grant.map(perm_grant);
        new.is_none() || self.core.timelines().get(target).is_some_and(|tl| tl.audits(holder, target, new, self.core.peek_ts()))
    }

    /// The role for keys of `holder`'s grant on `target` in the state (one past its `until`
    /// included): a grant below it would be the holder's departure, which only a lowering makes
    /// (spec/keys.md §13 Rotation duties).
    pub fn key_role(&self, target: &Tid, holder: &Tid) -> Option<Role> {
        rotation::key_role(self.core.timelines().get(target)?.edges_at(None).get(holder, target))
    }

    /// The things a lowering of `holder` on `target` puts in question (spec/validity.md §1.4):
    /// every thing the lowered authority gave write or role authority on. What a caller syncs
    /// first when it wants the removal to keep more (spec/validity.md §1.8).
    pub fn removal_scope(&self, target: &Tid, holder: &Tid) -> BTreeSet<Tid> {
        let scope = crate::apply::receipt::scope_of(&self.core, &[(Holder::Thing(*holder), *target)]);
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
        let grants: Vec<(Holder, Tid)> = ops.iter().map(|o| (o.holder, o.target)).collect();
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

    /// Lowers or removes `d.holder`'s grant on `target` (spec/permissions.md §2, spec/keys.md §13 Rotation duties, spec/validity.md §1): an
    /// explicit lowering by an admin (with the frontier of what this node had received of the
    /// lowered nodes), or a
    /// self-removal. The rotation of the roles the holder left goes in the same commit (while Seal
    /// waits, none: it stays due).
    pub fn lower(&mut self, target: &Tid, d: &Lowering) -> Result<Done> {
        self.remove_signed(None, target, d, &[])
    }

    /// Whether writing `new` (`None`: a removal) on `holder`'s grant on `target` would leave
    /// `target` with no untimed admin here, so that it is refused unless meant
    /// (`leaving_adminless`): for a caller writing several commits that checks before the first.
    pub fn leaves_no_admin(&self, target: &Tid, holder: &Tid, new: Option<&Grant>) -> bool {
        crate::apply::validity::leaves_no_admin(&self.core, target, &[(Holder::Thing(*holder), new.map(perm_grant))])
    }

    /// `f` with the grant writes it signs allowed to leave a thing with no untimed admin
    /// (notes/api.md, The last admin; otherwise `Error::LeavesNoAdmin`).
    pub fn leaving_adminless<R>(&mut self, f: impl FnOnce(&mut Engine) -> R) -> R {
        let was = std::mem::replace(&mut self.core.flows.leave_adminless, true);
        let r = f(self);
        self.core.flows.leave_adminless = was;
        r
    }

    /// `lower` that also removes `others` in the same commit under one rotation
    /// (spec/commits.md §2); `d.new` must then be `None`.
    pub(crate) fn remove_signed(&mut self, author: Option<Tid>, target: &Tid, d: &Lowering, others: &[Tid]) -> Result<Done> {
        self.remove_signed_then(author, target, d, others, |_| Ok(()))
    }

    /// `remove_signed`, then `then` in the same transaction.
    pub(crate) fn remove_signed_then(&mut self, author: Option<Tid>, target: &Tid, d: &Lowering, others: &[Tid], then: impl FnOnce(&mut Tx<'_>) -> Result<()>) -> Result<Done> {
        let t = *target;
        let new = match self.core.timelines().get(&t) {
            Some(tl) => written(&self.core, &t, tl.edges_at(None).get(&d.holder, &t), d)?,
            None => None,
        };
        let audits = self.needs_frontier(&t, &d.holder, new.as_ref());
        let new = new.as_ref().map(perm_grant);
        let ops: Vec<osis_perm::GrantOp> = std::iter::once((d.holder, new)).chain(others.iter().map(|x| (*x, None))).map(|(holder, grant)| osis_perm::GrantOp { target: t, holder: osis_base::Holder::Thing(holder), grant }).collect();
        let (frontier, covers) = if audits { self.lowering_frontier(t, ops)? } else { (None, Vec::new()) };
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
}

/// How this node may remove a holder's grant (`Engine::may_remove`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Removal {
    /// A self-removal through admin on the holder: no frontier, no rotation, no pre-sync.
    SelfRemoval,
    /// An explicit lowering by an admin of the target: audited with this node's frontier.
    Explicit,
}

impl Engine {
    /// How this node may remove `holder`'s grant on `target` now, if at all: a self-removal
    /// (admin on the holder its only authority for it, spec/permissions.md §2.3), or an
    /// explicit lowering (admin on the target, `usable_role`). Reads the clock up to the next
    /// `until` or role commit of the target's and the holder's components (an authority ending by
    /// time alone moves it).
    pub fn may_remove(&mut self, target: &Tid, holder: &Tid) -> Result<Option<Removal>> {
        let me = self.core.tid();
        let _horizon = self.core.bound_to_horizon([*target, *holder].into_iter());
        if crate::apply::validity::self_removal(&self.core, &me, target, holder, now_ts(&self.core)) {
            return Ok(Some(Removal::SelfRemoval));
        }
        Ok((self.usable_role(target, self.core.role_now(&me, target)) == Some(Role::Admin)).then_some(Removal::Explicit))
    }
}
