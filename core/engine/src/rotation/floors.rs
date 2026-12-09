//! Floors (spec/keys.md §8, Floors): what a holder granted without history may be handed. A
//! party's floor on a thing is its newest grant's (without history, its rotation's n; with history, its
//! author's), the least over the paths it reaches the thing by; the read role of a thing's view
//! reads each epoch's floor from its opened history entries and each rotator's from its grant.
//!
//! Invariant (the property every rule here serves): no secret of an epoch below a holder's floor
//! reaches it from a box or history entry an honest node writes. A box goes only to a holder whose
//! floor the epoch's floor reaches (`RoleEpochs::allows`); an entry at e carries f only when f's
//! floor reaches e's and e's rotator's (`RoleEpochs::carries`): every epoch below a grant without
//! history's rotation has a floor below its n (floors never exceed n, n grows along every
//! supersedes chain), so neither hands it to a holder of that grant's floor, nor to a rotator that wrote a low floor.

use crate::engine::State;
use crate::engine::{Core, Tx};
use crate::error::Result;
use osis_base::{Role, Tid};
use osis_keys::ThingEpochs;
use std::collections::{BTreeMap, BTreeSet};

/// `p`'s floor on `a` (spec/keys.md §8, A party's floor): its grant in force there (its floor,
/// at least its author's: a party hands no history it was not given) and its floor through each
/// holder of `a` it reads for keys, the least of them; 0 holding `a` by none.
pub(crate) fn party_floor(core: &crate::engine::State, a: &Tid, p: &Tid) -> u64 {
    if !any_floor(core, a) {
        return 0;
    }
    floor_in(core, a, p, &mut BTreeSet::new())
}

/// `party_floor` where `a`'s view (`Core::epochs`) reads floors, else 0 at once: what a write path
/// asks per holder, so a thing never granted without history pays nothing per holder.
pub(crate) fn holder_floor(core: &Core, a: &Tid, p: &Tid) -> u64 {
    match core.epochs(a).is_some_and(|e| e.read.has_floors()) {
        true => floor_in(core, a, p, &mut BTreeSet::new()),
        false => 0,
    }
}

/// Whether some grant on `a` in force carries a floor: else every party's is 0.
fn any_floor(core: &crate::engine::State, a: &Tid) -> bool {
    core.timelines().on(a).is_some_and(|on| on.holders().iter().any(|(_, e)| e.floor.is_some()))
}

/// `party_floor`, `seen` the parties on the way (a cycle of grants reads as the greatest of its
/// written floors: the least fixpoint).
fn floor_in(core: &crate::engine::State, a: &Tid, p: &Tid, seen: &mut BTreeSet<Tid>) -> u64 {
    if !seen.insert(*p) {
        return 0;
    }
    let Some(on) = core.timelines().on(a) else { return 0 };
    let mut paths = Vec::new();
    if let Some(e) = on.grant_at(p, None) {
        let author = on.in_force(p).and_then(|c| core.ix.commits.get(&c)).map(|m| m.view.author).filter(|x| x != p);
        let by = author.map_or(0, |x| floor_in(core, a, &x, &mut seen.clone()));
        paths.push(e.floor.unwrap_or(0).max(by));
    }
    let holders: Vec<Tid> = on.holders().into_iter().map(|(h, _)| h).filter(|h| h != p).collect();
    for h in holders {
        if super::members::role_for_keys(core, core.timelines(), p, &h).is_some_and(|r| r >= Role::Read) {
            paths.push(floor_in(core, a, &h, &mut seen.clone()));
        }
    }
    paths.into_iter().min().unwrap_or(0)
}

/// Sets the read floors of `view`, `a`'s epochs as this node holds them (`RoleEpochs::set_floors`,
/// each epoch's own floor read from its opened history entries): its rotator's floor (the author of its
/// rotation commit; unknown, as for an epoch held by a snapshot alone: the greatest floor of any
/// holder, every rotator it could be), and this node's own.
pub(crate) fn set(core: &State, a: &Tid, view: &mut ThingEpochs) {
    // no party has a floor: no rule has anyone to keep anything from (things never granted without history pay nothing),
    // but a derived epoch reads its epoch of M's floor (spec/keys.md §8 Floors)
    let derived_floor = view.role(Role::Read).epochs().any(|(_, i)| i.derived.is_some() && i.floor.is_some_and(|f| f > 0));
    if !derived_floor && !any_floor(core, a) {
        return;
    }
    let re = view.role(Role::Read);
    let epochs: Vec<osis_crypto::Epoch> = re.epochs().map(|(e, _)| *e).collect();
    let mut rotators = BTreeMap::new();
    let mut unknown = None;
    for e in &epochs {
        let author = core.ix.epoch_intro.get(&(*a, Role::Read, *e)).and_then(|(_, c)| core.ix.commits.get(c)).map(|m| m.view.author);
        let f = match author {
            Some(x) => party_floor(core, a, &x),
            None => *unknown.get_or_insert_with(|| greatest(core, a)),
        };
        rotators.insert(*e, f);
    }
    let own = party_floor(core, a, &core.tid());
    view.role_mut(Role::Read).set_floors(rotators, own);
}

/// What tells whether a part on a thing under `a`'s secrets lies sealed below this node's floor
/// (`ReadFloor::below`): `None` without a floor of its own on `a`'s read role.
pub(crate) fn read_floor(core: &Core, a: &Tid) -> Option<ReadFloor> {
    let view = core.epochs(a)?;
    let re = view.role(Role::Read);
    let own = re.own_floor();
    if own == 0 {
        return None;
    }
    let mut made = BTreeMap::new();
    for (e, i) in re.epochs() {
        for c in i.rotations.keys() {
            made.entry(*c).or_insert(e.n());
        }
    }
    Some(ReadFloor { own, held_from: re.held().map(|(e, _)| e.n()).min().unwrap_or(u64::MAX), made })
}

/// A thing's read floor here, as `read_floor` gives it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ReadFloor {
    own: u64,
    /// The lowest n of a read secret held (`u64::MAX`: none).
    held_from: u64,
    /// Per read rotation, the n of the epoch it made.
    made: BTreeMap<osis_base::CommitId, u64>,
}

impl ReadFloor {
    /// Whether a part (not under roles) of held commit `c` on a thing under these secrets lies sealed
    /// below this node's floor (spec/keys.md §17 Granted without history, §7 Roles secrets: a holder of a
    /// floor opens a role commit's role parts from below it, nothing else): it never opens here,
    /// so missing it is lacking nothing (spec/sync-judgement.md §1). Known where `c` is a read
    /// rotation to an epoch of n at most this node's floor: its sections lie under an epoch it
    /// supersedes (spec/wire.md §4), of lower n, so below the floor, and this node holds no read
    /// secret of lower n (every read secret it is handed below its floor is one it read before, a
    /// re-add; the module invariant). Any other commit's section epoch is not known here: its
    /// part counts as it is.
    pub(crate) fn below(&self, c: &osis_base::CommitId) -> bool {
        self.made.get(c).is_some_and(|made| *made <= self.own && self.held_from >= *made)
    }
}

/// The greatest floor of a holder of `a`.
fn greatest(core: &crate::engine::State, a: &Tid) -> u64 {
    let Some(on) = core.timelines().on(a) else { return 0 };
    let holders: Vec<Tid> = on.holders().into_iter().map(|(h, _)| h).collect();
    holders.iter().map(|h| party_floor(core, a, h)).max().unwrap_or(0)
}

/// The read epochs the rotation of `x`'s newest removal from `a` listed, of those `view` holds
/// (spec/keys.md §8, Floors: re-added without history): what `x`'s earlier nodes read before it
/// left. Empty without an applied removal of `x`, or when it went without its rotation. `before`:
/// only a removal ordered before that point (the re-add's grant).
pub(crate) fn removal_listed(core: &Core, a: &Tid, x: &Tid, view: &ThingEpochs, before: Option<osis_perm::Point>) -> BTreeSet<osis_crypto::Epoch> {
    let Some(on) = core.timelines().on(a) else { return BTreeSet::new() };
    let rm = on
        .applied()
        .filter(|(c, o)| o.holder == osis_base::Holder::Thing(*x) && o.grant.is_none_or(|e| e.says_retain()) && before.is_none_or(|p| c.point() < p))
        .max_by_key(|(c, _)| c.point())
        .map(|(c, _)| c.id);
    let Some(rm) = rm else { return BTreeSet::new() };
    let mut out = BTreeSet::new();
    for (e, _) in view.role(Role::Read).epochs() {
        if core.ix.epoch_intro.get(&(*a, Role::Read, *e)).is_some_and(|(_, c)| *c == rm) {
            out.extend(core.ix.keysets.get(&(*a, Role::Read, *e)).map(|k| k.lists.clone()).unwrap_or_default());
        }
    }
    out
}

/// The epochs re-added holder `x` of `a` is boxed at beside its floor (spec/keys.md §8, Floors):
/// those its removal's rotation listed, when its grant in force is without history and follows
/// that removal; else none.
pub(crate) fn readd_epochs(core: &Core, a: &Tid, x: &Tid, view: &ThingEpochs) -> BTreeSet<osis_crypto::Epoch> {
    let Some(on) = core.timelines().on(a) else { return BTreeSet::new() };
    if !on.grant_at(x, None).is_some_and(|e| e.floor.is_some()) {
        return BTreeSet::new();
    }
    let Some(grant) = on.in_force(x).and_then(|c| on.applied().find(|(rc, _)| rc.id == c).map(|(rc, _)| rc.point())) else { return BTreeSet::new() };
    removal_listed(core, a, x, view, Some(grant))
}

/// Whether some current read epoch of `a` has a floor below that of a holder a rotation by `who`
/// would box (spec/keys.md §8, Floors: a low floor): the boxing rule bars a re-seal of that
/// holder there, so its rotation is due instead, at the end of a complete pass. The rotation's
/// floor is the greatest of those holders' (`osis_keys::rotate`), so it settles: a fork beside a
/// grant without history, or a writer's low-floor epoch after it, is merged into one the holder is boxed at, whose
/// history entry carries the fork's roles secret (Roles secrets).
pub(crate) fn low_floor_due(tx: &mut Tx<'_>, who: &Tid, a: &Tid) -> Result<bool> {
    let Some(epochs) = tx.core.epochs(a).filter(|e| e.read.has_floors()) else { return Ok(false) };
    // not while it holds an epoch whose names it does not meet: it may lack a removal that epoch
    // descends from, and would box the removed holder (model `X_rmrace`)
    if epochs.read.unsuperseded().iter().any(|e| !epochs.read.is_established(e)) {
        return Ok(false);
    }
    // epochs whose secret is held: their floor is known (one held by others alone is re-sealed or
    // rotated by them)
    let Some(low) = epochs.read.current().iter().filter(|e| epochs.read.secret(e).is_some()).map(|e| epochs.read.floor(e)).min() else { return Ok(false) };
    // cheap first: no holder's floor above the lowest current epoch's
    if !tx.core.key_holders(a).iter().any(|(m, r)| *r >= Role::Read && holder_floor(tx.core, a, m) > low) {
        return Ok(false);
    }
    let boxing = super::recipients(tx, who, a, &[])?;
    Ok(boxing.holders.iter().any(|h| h.role >= Role::Read && h.floor > low))
}

/// The bodies of `(tid, ak)` held here with content whose floor (`per_unit::opened::part_floor`)
/// is below `f`, or unknown where `unknown` counts them.
fn below(tx: &mut Tx<'_>, tid: &Tid, ak: &osis_base::Ak, f: u64, unknown: bool) -> Result<BTreeSet<osis_base::CommitId>> {
    let held: Vec<(osis_base::CommitId, usize)> = tx.core.ix.by_aspect.get(&(*tid, ak.clone())).into_iter().flatten().filter_map(|(_, c)| {
        let m = tx.core.ix.commits.get(c)?;
        let ai = m.aspect(tid, ak)?;
        matches!(m.hold(ai), Some(crate::engine::Hold::Body { .. } | crate::engine::Hold::Leftover { own_live: true, .. })).then_some((*c, ai))
    }).collect();
    let mut out = BTreeSet::new();
    for (c, ai) in held {
        if crate::per_unit::opened::part_floor(tx, &c, ai, tid)?.map_or(unknown, |x| x < f) {
            out.insert(c);
        }
    }
    Ok(out)
}

/// Whether `(tid, ak)` is content a snapshot carries (spec/commits.md §2): no role part,
/// record, setting, addendum or signal.
fn stateful(ak: &osis_base::Ak) -> bool {
    osis_schema::core_types::is_content(ak.as_str()) && crate::retention::snapshot::compacted(ak)
}

/// Granted without history (spec/keys.md §17 Passing on): where the floor of the epoch this node seals `a`'s
/// content under (`Core::seal_epoch`) rose past what it last owed for, it owes a snapshot
/// (`retention::purge::owe_resnapshot`) of every content aspect of a thing whose read secrets are
/// `a`'s or derived from them (`sealed_as`) holding a body written below its floor (or of unknown floor): the snapshot, sealed under
/// that epoch, carries the current state to a holder granted without history, which never opens
/// those bodies (spec/keys.md §17 Passing on). Signals hold no state, so nothing of them goes.
/// Run by a grant without history's author in the grant and by every node at the end of a complete pass: a scan of
/// the aspects held here once per floor the thing's content is sealed under (a grant without
/// history is rare), nothing for a thing never granted without history. The snapshots owed for bodies that arrived late
/// (`late_part`) fall due here too: the pass brought whatever snapshots cover them (a first
/// sync fetches the bodies before the grant's snapshots, spec/crypto.md §4 Order), so a node
/// fetching history writes none of what those carry.
pub(crate) fn owe_state(tx: &mut Tx<'_>, a: &Tid) -> Result<()> {
    if !any_floor(tx.core, a) {
        return Ok(());
    }
    let late: Vec<(Tid, osis_base::Ak)> = tx.core.ix.resnapshots_owed.iter().filter(|(t, _)| sealed_as(tx.core, t, a)).flat_map(|(t, m)| m.keys().map(|ak| (*t, ak.clone()))).collect();
    tx.core.resnapshots_due.extend(late);
    let Some((_, f)) = tx.core.seal_epoch(a) else { return Ok(()) };
    let key = [crate::engine::records::CUT_SETTLED, a.as_bytes().as_slice()].concat();
    let settled = tx.txn.get_local(&key)?.and_then(|v| v.try_into().ok()).map_or(0, u64::from_le_bytes);
    if f <= settled {
        return Ok(());
    }
    let mut of: BTreeMap<Tid, Option<u64>> = BTreeMap::new();
    let aspects: Vec<(Tid, osis_base::Ak, u64)> = tx
        .core
        .ix
        .by_aspect
        .keys()
        .filter(|(_, ak)| stateful(ak))
        .filter_map(|(t, ak)| {
            // each thing's own seal floor: a derived epoch's is its base's (spec/keys.md §8 Floors)
            let f = *of.entry(*t).or_insert_with(|| sealed_as(tx.core, t, a).then(|| tx.core.seal_epoch(t).map_or(0, |(_, f)| f)));
            f.map(|f| (*t, ak.clone(), f))
        })
        .collect();
    for (t, ak, f) in aspects {
        let held = below(tx, &t, &ak, f, true)?;
        if !held.is_empty() {
            crate::retention::purge::owe_resnapshot(tx, &t, &ak, held, true)?;
        }
    }
    tx.txn.put_local(&key, &f.to_le_bytes(), osis_store::Shred::No)?;
    Ok(())
}

/// Whether thing `t`'s content is sealed under `a`'s read secrets or ones derived from them
/// (spec/keys.md §17 Granted without history): `t` is `a`, or the read epoch it seals under is derived from
/// its mint admin's, which is so in turn.
fn sealed_as(core: &Core, t: &Tid, a: &Tid) -> bool {
    let mut x = *t;
    let mut seen = BTreeSet::new();
    while x != *a {
        let derived = core.epochs(&x).is_some_and(|e| osis_keys::wrap_epoch(&e.read).and_then(|ep| e.read.get(&ep)).is_some_and(|i| i.is_derived()));
        let Some(m) = core.mint_admin(&x).filter(|_| derived && seen.insert(x)) else { return false };
        x = m;
    }
    true
}

/// Granted without history, for part `ai` of commit `c` (header `h`) applied here: one opened under an
/// epoch whose floor is below the one this node seals its thing under (written beside the grant,
/// or arriving late) owes a snapshot of its aspect, due at the end of the next complete pass
/// (`owe_state`). A part of unknown floor (read
/// in no section) owes nothing here, nor does this node's own (`owe_state` judges it).
pub(crate) fn late_part(tx: &mut Tx<'_>, c: &osis_base::CommitId, h: &osis_commit::Header, ai: usize) -> Result<()> {
    let Some(x) = h.aspects.get(ai) else { return Ok(()) };
    if !stateful(&x.ak) || tx.core.ix.commits.get(c).is_some_and(|m| m.origin == crate::events::Origin::Local) {
        return Ok(());
    }
    // the memoized view: 0 on every thing never granted without history, so a part pays nothing more there
    let Some((_, f)) = tx.core.seal_epoch(&x.tid) else { return Ok(()) };
    if f == 0 || !crate::per_unit::opened::part_floor(tx, c, ai, &x.tid)?.is_some_and(|p| p < f) {
        return Ok(());
    }
    crate::retention::purge::owe_resnapshot(tx, &x.tid, &x.ak, BTreeSet::from([*c]), false)
}
