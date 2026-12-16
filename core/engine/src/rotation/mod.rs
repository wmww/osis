//! Rotations (spec/keys.md §13 Rotation duties, spec/keys.md §13 Rotation duties): when one is due (`rotation_due`:
//! departures from the thing not covered, by any current epoch; stale
//! boxes to holders; holders boxed through a keyless grant; an epoch no rotator can
//! re-seal), the cascade
//! (`ensure_rotated`: the holders this node may rotate first, then the thing), making an
//! actor, re-seals and history adds. Rotating needs only the role to rotate,
//! never a prior secret: a rotation supersedes every current epoch, held or not, and any holder
//! of a superseded secret adds it to the new epoch's history (`add_history`). Departures from a
//! thing: `departures`; holders (key access, keysets, sealing, staleness): `members`;
//! dropping what this node lost read access to: `lost`.

pub(crate) mod claimed;
pub(crate) mod departures;
pub(crate) mod floors;
pub(crate) mod kem;
pub(crate) mod lost;
pub(crate) mod members;
pub(crate) mod readers;

use crate::engine::State;
use crate::engine::{Core, Engine, Tx};
use crate::error::{Error, Result};
use crate::flows::{self, Done, put_keysets, put_secrets, secrets_in};
use crate::Mutation;
use osis_base::{Role, Tid};
use osis_keys::{ThingEpochs, Departure, HistoryBoxes, ROLES, Rotation};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub use departures::{departures_with_own, may_rotate};
pub use lost::{Leaving, LostScope, TimedLoss, LOST_HEARD_WAIT_MS};
pub(crate) use lost::{forget_timed, load_kept, without_frozen};
#[cfg(debug_assertions)]
pub(crate) use lost::explain_due;
pub(crate) use departures::{departures, key_role, own_leave_waits, own_self_removal};
pub(crate) use members::{Boxing, Sealed, grant_keyless, sealed, sealed_granted};
pub(crate) use lost::{boxes_kept, load_lost, may_derive, may_take_role, role_here, role_here_in, touch_held, undecided};
pub use lost::node_role;
use osis_base::memo::Memo;

crate::engine::group::derived! {
/// What rotations are judged by.
pub(crate) struct Memos {
    /// `rotation::departures` per thing.
    departures: Memo<Tid, Vec<osis_keys::Departure>> = "departures",
    /// `rotation::grant_departures` per thing.
    grant_departures: Memo<Tid, Vec<osis_keys::Departure>> = "departures: grant",
    /// `rotation::blocked_roles_of` per (who, thing, walk).
    blocked_roles: Memo<(Tid, Tid, crate::rotation::Walk), BTreeSet<osis_base::Role>> = "blocked roles",
    /// `rotation::rotation_due` per (who, thing, mode, roles kept).
    rotations_due: Memo<(Tid, Tid, crate::rotation::Due, BTreeSet<osis_base::Role>), BTreeSet<osis_base::Role>> = "rotation due",
    /// The holders lacking a box of each thing (`rotation::reseal_candidates`): O(roster)
    /// a pass otherwise.
    reseal_scans: Memo<Tid, Vec<(Tid, BTreeSet<osis_base::Role>)>> = "reseal: scan",
}
}

/// How far `blocked_epoch` follows boxes to holders (spec/keys.md §11, Encrypting under).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Walk {
    /// For encrypting under, sealing a holder at a keyset included: through every holder
    /// whose boxes this node holds, roles aside (what a departed party opens does not
    /// depend on who may rotate), a stale box at any epoch walked blocking.
    Encrypt,
    /// For logging role commits and certificates under units (spec/sync-judgement.md §1): through the
    /// holders this node may rotate only, so a node that may not rotate a thing still
    /// logs the keysets and removals that tell that thing's rotators (node-sync's pass).
    Log,
}

/// The roles of `a` that `who` (its node thing, or a link key it signs as) may not encrypt under
/// (spec/keys.md §11, encrypting under), or log under (`walk`): those whose newest held
/// current epoch is blocked (`blocked_epoch`, with every departure from `a` this node knows). A
/// memo (`rotation::Memos::blocked_roles`): a cascade asks it of every thing it passes, each walk the length
/// of the boxes below it, so asked afresh a chain of n things costs n² keysets walked per
/// rotation.
pub fn blocked_roles_of(tx: &mut Tx<'_>, who: &Tid, a: &Tid, walk: Walk) -> Result<BTreeSet<Role>> {
    osis_base::memo::Memo::get_in(tx, |tx| &tx.core.rotation.blocked_roles, &(*who, *a, walk), |tx| {
        // a memo's frame is bounded by nothing: the roles at now it reads (`may_rotate`, key
        // access) hold until the next `until` or role commit on what reaches `a`, not every tick
        let _horizon = tx.core.bound_to_horizon([*a, *who].into_iter());
        let Some(epochs) = tx.core.epochs(a) else { return Ok(BTreeSet::new()) };
        let deps = departures(tx, a)?;
        let mut out = BTreeSet::new();
        for r in ROLES {
            let re = epochs.role(r);
            let Some((e, _)) = re.newest_held() else { continue };
            if blocked_epoch(tx, who, a, r, &e, &deps, walk)? {
                out.insert(r);
            }
        }
        Ok(out)
    })
}

/// Whether `who` may not encrypt under epoch `e` of role `r` of `a` (spec/keys.md §11,
/// encrypting under; sealing a holder at keyset `e` is encrypting under it), `deps` the
/// departures from `a` counted: `e` does not cover one of them (`uncovered`); or `e`, or an
/// epoch the walk follows from it, has a stale box to a holder (rule 2), whoever may rotate
/// it and whether or not its secret is held; or `who` may rotate `r` and `e` boxes a holder past
/// its key access to `a` (rule 4); or `e` boxes a holder M at a keyset of M under which
/// `who` may not encrypt, by this same rule with every departure from M this node knows (sealing
/// at that keyset was encrypting under it). A stale box names a keyset its own holder has
/// moved past: what that keyset's departed party opens, the epoch boxing it hands on, and past an
/// epoch whose secret this node lacks it is all the node can judge (a writer of G holding M's
/// new keyset but none of A's secrets would otherwise write under G's epoch boxing A at an epoch
/// boxing M at the old one). Keyless binds rotators only: it says a rotation is due, not that a
/// departed party opens `e`. The box clause follows every box at an epoch whose secret this node
/// holds (`Walk::Encrypt`: what a departed party opens does not depend on who may rotate), or for
/// logging only those of things it may rotate, stale boxes binding only those rotators
/// (`Walk::Log`): a node that may not rotate logs its certificates (and removals) under
/// the thing's units meanwhile, the holders' new `keys.0` among them, which is how the
/// rotators learn of the staleness. Only epochs whose secret this node holds are
/// walked past (it reads that thing's units, so it learns the thing's next keyset and re-seals
/// it), and only other parties' departures count (`others`); an epoch whose secret it lacks is
/// judged by order and its stale boxes alone, its boxes not followed (spec/keys.md §11 Blocked).
///
/// A joint box (several keysets) is judged as a whole: blocked by a departure only when every
/// keyset it names is (it opens only for a holder of every one, so for no party, alone or pooled
/// with others, that one of them keeps out), by a stale or keyless box when any is
/// (`joint_blocked`).
///
/// Invariant: a node holding M's secrets that knows a departure from M seals nothing at a keyset
/// of M not covering it (`members::sealed` leaves M out), and writes no box or history entry
/// under an epoch boxing M at such a keyset, at any height above M: the party removed from M
/// opens none of it, M's rotation made or not (model D0_above, D0_readers_out,
/// NoLeakAbove). Walked over the boxes without recursion (chains have no depth bound) but
/// at a joint box, each (thing, epoch) once per walk (boxes may cycle).
pub(crate) fn blocked_epoch(tx: &mut Tx<'_>, who: &Tid, a: &Tid, r: Role, e: &osis_crypto::Epoch, deps: &[Departure], walk: Walk) -> Result<bool> {
    Ok(walk_from(tx, who, a, r, (*a, *e), deps, walk, false, BTreeSet::new(), &mut BTreeSet::new())?.is_some() || root_blocking(tx, who, a, r, e, walk, false, &mut BTreeSet::new())?.is_some())
}

/// Where epoch `e` of role `r` of `a` is derived (spec/keys.md §3), `blocking` of the epoch of
/// the mint admin it derives from, at the end of its chain: a departure from a derived role is
/// its mint admin's, so a derived epoch is blocked where that epoch is (spec/keys.md §11). None
/// where `e` is not derived.
#[allow(clippy::too_many_arguments)]
fn root_blocking(tx: &mut Tx<'_>, who: &Tid, a: &Tid, r: Role, e: &osis_crypto::Epoch, walk: Walk, full: bool, causes: &mut BTreeSet<osis_base::CommitId>) -> Result<Option<Block>> {
    let (chain, root) = tx.core.derivation(a, r, e, true);
    let Some(m) = chain.last().copied() else { return Ok(None) };
    let deps = departures(tx, &m)?;
    walk_from(tx, who, &m, r, (m, root), &deps, walk, full, BTreeSet::new(), causes)
}

/// Why `who` may not encrypt under an epoch (`blocking`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Block {
    /// It misses a departure it must cover, here or at a keyset it boxes: the departed party may
    /// open it.
    Departure,
    /// It, or an epoch it boxes, has a stale box, one past key access, or one naming a keyset
    /// the boxing thing records its holder left out at: its rotator re-keys, whoever opens it.
    Box,
}

/// `blocked_epoch`, with why (a box reason where any is found, else a missed departure) and the
/// causes the judgement read (spec/keys.md §12, Left out): each missed departure's newest grant
/// write a covering epoch must name (`Departure::newest_needed`), each stale box's superseding
/// keyset's rotation commit, each keyless grant's grant write, each counting record's causes, and
/// for a box or rotator departure no grant shows, the rotation commit of each epoch its holder holds
/// (`departures::departure_causes`). The whole walk is judged, so every cause is found: every
/// block has one.
pub(crate) fn blocking(tx: &mut Tx<'_>, who: &Tid, a: &Tid, r: Role, e: &osis_crypto::Epoch, deps: &[Departure], walk: Walk) -> Result<Option<(Block, BTreeSet<osis_base::CommitId>)>> {
    let mut causes = BTreeSet::new();
    let own = walk_from(tx, who, a, r, (*a, *e), deps, walk, true, BTreeSet::new(), &mut causes)?;
    let root = root_blocking(tx, who, a, r, e, walk, true, &mut causes)?;
    // a box reason wins (`Block`)
    let b = match (own, root) {
        (Some(Block::Box), _) | (_, Some(Block::Box)) => Some(Block::Box),
        (x, y) => x.or(y),
    };
    Ok(b.map(|b| (b, causes)))
}

/// Whether the keysets `why` judged (`blocking`) block a box naming `n` of them, one or jointly:
/// any by a box reason, or every one by a missed departure. The keysets that leave the holder
/// out, none when the box may be made.
pub(crate) fn joint_blocked(why: BTreeMap<osis_crypto::Epoch, Block>, n: usize) -> BTreeSet<osis_crypto::Epoch> {
    if why.len() == n || why.values().any(|b| *b == Block::Box) { why.into_keys().collect() } else { BTreeSet::new() }
}

/// `blocking` from `root` (an epoch of a thing), past the epochs in `seen`. `full`: the whole
/// walk, its causes added to `causes` (else the first reason found).
#[allow(clippy::too_many_arguments)]
fn walk_from(tx: &mut Tx<'_>, who: &Tid, a: &Tid, r: Role, root: (Tid, osis_crypto::Epoch), deps: &[Departure], walk: Walk, full: bool, mut seen: BTreeSet<(Tid, osis_crypto::Epoch)>, causes: &mut BTreeSet<osis_base::CommitId>) -> Result<Option<Block>> {
    seen.insert(root);
    let mut todo = vec![root];
    let (mut missed, mut boxed) = (false, false);
    while let Some((x, k)) = todo.pop() {
        osis_base::costs::count("rotation: keysets walked", 1);
        if full || !missed {
            let known = if x == *a { deps.to_vec() } else { departures(tx, &x)? };
            let deps = others(tx.core, &x, Some(r), known);
            let un = uncovered_by(tx, &x, r, &k, &deps)?;
            if !un.is_empty() {
                missed = true;
                if !full {
                    return Ok(Some(Block::Departure));
                }
                for d in un {
                    causes.extend(departures::departure_causes(tx, &x, r, d, &deps)?);
                }
            }
            // a fork on `x` this epoch names no side of, as this reading takes it: due as a
            // departure is (the rotation duty, `departures::fork_duty`)
            let unnamed = members::fork_unnamed(tx.core, &x, r, &k);
            if !unnamed.is_empty() {
                missed = true;
                if !full {
                    return Ok(Some(Block::Departure));
                }
                causes.extend(unnamed);
            }
        }
        // encrypting under an epoch that boxes, at any depth, a superseded keyset hands the secret
        // to what that keyset's departed party opens; the box and keysets are state, so judged
        // without the epoch's secret; a keyset the thing records its holder left out at alike
        if walk == Walk::Encrypt
            && let Some(c) = members::box_blocked(tx, &x, r, &k)?
        {
            causes.extend(c);
            if !full {
                return Ok(Some(Block::Box));
            }
            boxed = true;
        }
        // past an epoch whose secret this node lacks, judged by order and its stale boxes alone
        // (spec/keys.md §11 Encrypting under): its boxes are not followed
        if !tx.core.epochs(&x).is_some_and(|ep| ep.role(r).is_established(&k) && ep.role(r).secret(&k).is_some()) {
            continue;
        }
        let rotator = may_rotate(tx.core, who, &x).contains(&r);
        if rotator {
            let stale = if walk == Walk::Log { members::box_blocked(tx, &x, r, &k)? } else { None };
            let keyless = members::keyless_at(tx, &x, r, &k)?;
            if stale.is_some() || keyless.is_some() {
                causes.extend(stale.into_iter().chain(keyless).flatten());
                if !full {
                    return Ok(Some(Block::Box));
                }
                boxed = true;
            }
        }
        if !rotator && walk == Walk::Log {
            continue;
        }
        // a holder left out with nothing recorded counts as boxed at each of its held valid
        // keysets, by boxes put later (spec/keys.md §11): one superseded makes `k` stale
        if walk == Walk::Encrypt {
            for m in members::unrecorded_out(tx, &x, r, &k)? {
                for j in members::keysets_of(tx, &m, r, None)?.valid.into_keys() {
                    if let Some(c) = members::box_stale(tx, &x, r, &k, &m, &j, true)? {
                        causes.extend(c);
                        if !full {
                            return Ok(Some(Block::Box));
                        }
                        boxed = true;
                    }
                    if seen.insert((m, j)) {
                        todo.push((m, j));
                    }
                }
            }
        }
        for (m, js) in members::boxed_keysets(tx, &x, r, &k)? {
            if let [j] = js.as_slice() {
                if seen.insert((m, *j)) {
                    todo.push((m, *j));
                }
                continue;
            }
            // a joint box: each keyset it names judged on its own walk, the box as a whole. A
            // keyset already on this walk (or an enclosing one) counts as not blocked here: that
            // walk judges it, and blocks for it whatever this box does. The keysets are not marked
            // seen: one reached alone by another box is still walked.
            let mut why = BTreeMap::new();
            let mut found = BTreeSet::new();
            for j in js.iter().filter(|j| !seen.contains(&(m, **j))) {
                if let Some(b) = walk_from(tx, who, a, r, (m, *j), deps, walk, true, seen.clone(), &mut found)? {
                    why.insert(*j, b);
                }
            }
            let by_box = why.values().any(|b| *b == Block::Box);
            if !joint_blocked(why, js.len()).is_empty() {
                causes.extend(found);
                if !full {
                    return Ok(Some(if by_box { Block::Box } else { Block::Departure }));
                }
                if by_box {
                    boxed = true;
                } else {
                    missed = true;
                }
            }
        }
    }
    Ok(if boxed { Some(Block::Box) } else { missed.then_some(Block::Departure) })
}

/// Whether epoch `k` of role `r` of `x` does not cover one of `deps` as this node can tell
/// (`uncovered_by`).
pub(crate) fn uncovered(tx: &mut Tx<'_>, x: &Tid, r: Role, k: &osis_crypto::Epoch, deps: &[Departure]) -> Result<bool> {
    Ok(!uncovered_by(tx, x, r, k, deps)?.is_empty())
}

/// The departures of `deps` epoch `k` of role `r` of `x` does not cover as this node can tell
/// (spec/keys.md §11, Encrypting under): by its history entries where it holds `k`'s secret
/// established; else by order: an epoch covers no departure ordered after its minting rotation
/// (its rotator held none of them), read from the earliest held valid body of the keyset
/// (`HeldKeyset::since`). A departure no keyset of `x` held is known to cover leaves `x` out
/// until one is (a stranded report carries it, spec/sync-status.md §4 Stranded).
pub(crate) fn uncovered_by<'d>(tx: &mut Tx<'_>, x: &Tid, r: Role, k: &osis_crypto::Epoch, deps: &'d [Departure]) -> Result<Vec<&'d Departure>> {
    let point = |k: osis_keys::Key| osis_base::Ts::from_u64(k.ts).map(|ts| osis_perm::Point { ts, node: k.node, commit: k.commit });
    let core = &*tx.core;
    Ok(match core.epochs(x).filter(|ep| ep.role(r).is_established(k) && ep.role(r).secret(k).is_some()) {
        Some(epochs) => osis_keys::uncovered(&epochs, r, k, deps, &core.names_held(x)),
        None => match core.keyset(x, r, k) {
            Some(held) => deps.iter().filter(|d| d.concerns(r) && d.newest_needed(r).and_then(point).is_some_and(|p| held.held_before(&p))).collect(),
            None => Vec::new(),
        },
    })
}

/// `deps` from `x` less this node's own departures (its node thing's): the departed party
/// is the node itself, which holds the epoch already, so its own removal holds back none of its
/// encrypting (spec/keys.md §11, Encrypting under). Counted, a node removed from holder M
/// before M's new keyset reached it left M out of what it rotated and, gone from M, could never
/// re-seal it. Also less a departure made by this node's own self-removal of another holder (an
/// thing it administers, a link key) not yet out (`held_wait`, spec/keys.md §15 Own
/// self-removal): the self-removal carries no rotation, so counted it would keep the node from
/// logging that very commit, and the wait it is held for would end with no peer told.
///
/// Left out only for a role the node may not rotate (`r`; `None`: every role the departure
/// concerns): one that may rotates first, and logs its leave under the new epoch, so what it
/// writes after the leave is never sealed to the party that left (roles-model `leave`, control
/// `-rotating`).
pub(crate) fn others(core: &Core, x: &Tid, r: Option<Role>, deps: Vec<Departure>) -> Vec<Departure> {
    let me = core.tid();
    let rot = may_rotate(core, &me, x);
    let may_not = |d: &Departure| match r {
        Some(r) => !rot.contains(&r),
        None => osis_keys::ROLES.into_iter().filter(|q| d.concerns(*q)).all(|q| !rot.contains(&q)),
    };
    let own = |d: &Departure| d.holder == me || may_not(d) && departures::own_leaving(core, x, d).is_some_and(|c| core.ix.held_wait.contains(&c));
    deps.into_iter().filter(|d| !own(d)).collect()
}

/// `blocked_roles_of` for encrypting.
pub(crate) fn blocked_roles(tx: &mut Tx<'_>, who: &Tid, a: &Tid) -> Result<BTreeSet<Role>> {
    blocked_roles_of(tx, who, a, Walk::Encrypt)
}

/// What a rotation is due for (`rotation_due`) besides what encrypting waits for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Due {
    /// Only what encrypting under the thing waits for (`ensure_rotated`).
    Encrypt,
    /// Also withdraws, re-keys and low floors, at this thing's upkeep (`upkeep_rotations`), for
    /// it and the holders below it.
    Upkeep(Tid),
}

/// The roles of `a` that `who` may rotate, but `kept` (`Keep`), whose rotation is due
/// (spec/keys.md §11, encrypting under): blocked (`blocked_roles_of`), or some current epoch,
/// not only the newest, does not cover a known departure (one whose secret this node lacks
/// judged by order, `uncovered`), or some current epoch, held or not, has a stale box (rule 2)
/// or a box to a thing whose grant is keyless (the knowing re-key, rule 4), or is orphaned
/// (`orphaned`); one due only
/// for current epochs whose secret this node lacks, where its new epoch boxes a rotator
/// (`boxes_rotator`). With `Due::Upkeep` also when an unsuperseded epoch is not current here
/// and `who` withdraws it, when a current read epoch's floor is below a holder's
/// (`floors::low_floor_due`), or when the pass's thing leaves holder `a` out at a current
/// keyset of `a` (`members::rekey_due`). Concurrent epochs alone are due nothing else: they stand until the role next
/// rotates (spec/keys.md §4 Boxes). No secret of the role is needed; the commit must be
/// `wrappable`, else the rotation waits for a re-seal. A memo (`rotation::Memos::rotations_due`): every
/// cascade (`rotate_below`) asks it of each thing below the one it enters, so a chain of n
/// things made one by one would judge n² of them afresh.
fn rotation_due(tx: &mut Tx<'_>, who: &Tid, a: &Tid, mode: Due, kept: &BTreeSet<Role>) -> Result<BTreeSet<Role>> {
    osis_base::memo::Memo::get_in(tx, |tx| &tx.core.rotation.rotations_due, &(*who, *a, mode, kept.clone()), |tx| rotation_due_now(tx, who, a, mode, kept))
}

/// `rotation_due`, judged afresh.
fn rotation_due_now(tx: &mut Tx<'_>, who: &Tid, a: &Tid, mode: Due, kept: &BTreeSet<Role>) -> Result<BTreeSet<Role>> {
    // the roles at now it reads (`may_rotate`) hold until the next `until` or role commit on
    // what reaches `a`: its memo frame is bounded by nothing else
    let _horizon = tx.core.bound_to_horizon(std::iter::once(*a));
    let may = may_rotate(tx.core, who, a);
    let Some(epochs) = tx.core.epochs(a) else { return Ok(BTreeSet::new()) };
    let deps = departures(tx, a)?;
    let blocked = blocked_roles_of(tx, who, a, Walk::Encrypt)?;
    let mut out = BTreeSet::new();
    // a derived epoch the record grant no longer stands at (the mint admin's departure from the
    // role, spec/keys.md §10 Covers): not current, and nothing covers it; the role rotates
    // random (spec/keys.md §3 Derived and boxed roles)
    let lapsed = |r: Role| !epochs.role(r).lapsed().is_empty();
    // a derived role is due nothing (spec/keys.md §3 Derived epochs): every holder holds it
    // through M, so a departure from it makes it boxed or is M's, and its epochs move with M's
    // rotations; a rotation of it here would be a state no other admin of M is in
    let roles: Vec<Role> = ROLES.into_iter().filter(|r| may.contains(r) && !kept.contains(r) && role_boxed(tx.core, a, *r).is_some() && (!epochs.role(*r).current().is_empty() || lapsed(*r))).collect();
    for r in roles {
        let held = tx.core.names_held(a);
        // a frozen epoch no frozen keyset names, or a junk keyset's own (spec/keys.md §3 Derived
        // epochs, Freezing): outside the mint admin nobody knows the one, inside it the other
        let unkeyed = epochs.role(r).current().iter().any(|e| epochs.role(r).get(e).is_some_and(|i| i.unkeyed || i.junk));
        let mut due = blocked.contains(&r) || lapsed(r) || unkeyed;
        // any current epoch, not only the newest, missing a known departure: a concurrent epoch made unaware
        // of it stays current otherwise and may win the (n, nonce) order, and a holder
        // anchored on it never moves to the knowing one. One whose secret this node lacks is
        // judged by order (`uncovered`): ordered after the departure, its rotator may have known
        // it, and the rotators boxed at it judge it. A rotation due only for current epochs whose
        // secret this node lacks (so judged, or orphaned: no re-sealer) is made where its new
        // epoch reaches a rotator (`boxes_rotator`)
        let current: Vec<(osis_crypto::Epoch, Option<bool>)> = epochs.role(r).current().into_iter().map(|e| (e, epochs.role(r).secret(&e).map(|_| !osis_keys::uncovered(&epochs, r, &e, &deps, &held).is_empty()))).collect();
        // stranded on the role: no current epoch's secret held (a rotation left this node out,
        // or boxed it only junk). It rotates, holding the new epoch as its rotator and boxing
        // every holder it can, so a writer boxing only whom it likes strands no honest holder
        // for good (spec/keys.md §13 Before encrypting, stranded).
        // Invariant (liveness, cost): the new epoch is held here and supersedes every current
        // one, so this node is due this again only after another rotation leaves it out: at
        // most one rotation per rotation stranding it. Two nodes so due at once make concurrent
        // epochs, each boxing the other where it can, so neither is stranded after
        // (`two_stranded_writers_rotate_once_each`). Inputs: the current epochs and the secrets this
        // node holds, its own; a rotation of anyone who may rotate the role can strand it.
        let stranded = current.iter().all(|(_, held)| held.is_none());
        let mut unread = false;
        for (e, uncovered_held) in current {
            due = due || members::keyless_at(tx, a, r, &e)?.is_some() || members::box_blocked(tx, a, r, &e)?.is_some() || !members::fork_unnamed(tx.core, a, r, &e).is_empty();
            match uncovered_held {
                Some(u) => due = due || u,
                None => unread = unread || uncovered(tx, a, r, &e, &deps)? || orphaned(tx, a, r, &e)?,
            }
        }
        due = due || stranded || unread && boxes_rotator(tx, who, a, r)?;
        // a derived epoch this node wrote under, current until a rotation carries it
        // withdraw: an unsuperseded epoch whose names this node does not meet, by its rotator,
        // or by any node that may rotate when its rotator may not (or is unknown: a snapshot's
        // epoch); withdraws by several make concurrent epochs, which stand
        let current = epochs.role(r).current();
        due = due || matches!(mode, Due::Upkeep(_)) && epochs.role(r).unsuperseded().iter().any(|e| !current.contains(e) && epoch_rotator(tx.core, who, a, r, e).is_none_or(|m| m.me || !m.may_rotate));
        // a current read epoch a holder's floor bars it from (spec/keys.md §8, Floors)
        due = due || matches!(mode, Due::Upkeep(_)) && r == Role::Read && floors::low_floor_due(tx, who, a)?;
        // the pass's thing leaves `a` out at a current keyset of `a` (spec/keys.md §13, Re-key)
        if let Due::Upkeep(p) = mode
            && p != *a
        {
            due = due || members::rekey_due(tx, &p, a, r)?;
        }
        if due {
            out.insert(r);
        }
    }
    Ok(if wrappable(&epochs, &out) { out } else { BTreeSet::new() })
}

/// Whether current epoch `e` of role `r` of `a`, whose secret this node lacks, is orphaned
/// (spec/keys.md §13 Rotation duties): it boxes no holder of `a` that may rotate `r`, so no node
/// can re-seal a holder it leaves out (a re-seal needs both). Judged from the state.
fn orphaned(tx: &mut Tx<'_>, a: &Tid, r: Role, e: &osis_crypto::Epoch) -> Result<bool> {
    let secrets = secrets_in(tx, a)?;
    let boxed = secrets.boxes.keys().filter(|k| k.role == r && osis_keys::aspects::from_schema(&k.epoch).is_ok_and(|x| x == *e));
    Ok(!boxed.into_iter().any(|k| may_rotate(tx.core, &k.holder.0, a).contains(&r)))
}

/// Whether a rotation of `a` by `who` would box a holder that may rotate `r` at `r`, so that
/// that rotator reads its new epoch (spec/keys.md §11, Encrypting under). A rotation due only
/// for current epochs whose secret this node lacks (ordered before a departure, or orphaned) is
/// made only then: else its epoch is one every other rotator lacks alike, which rotates again,
/// for good (a rotator holding `r` only through a holder with no keyset to seal to, which
/// every rotation leaves out).
fn boxes_rotator(tx: &mut Tx<'_>, who: &Tid, a: &Tid, r: Role) -> Result<bool> {
    let boxing = recipients(tx, who, a, &[])?;
    Ok(boxing.holders.iter().any(|h| h.role >= r && may_rotate(tx.core, &h.holder, a).contains(&r)))
}

/// Whether a rotation of `roles` can be wrapped (spec/crypto.md §4): rotating read, its commit
/// wraps under the newest established read secret held (current or not); otherwise under the
/// newest current read secret held, as any commit. A node holding neither is stranded
/// (spec/sync-status.md §4 Stranded): it waits for a re-seal.
fn wrappable(epochs: &ThingEpochs, roles: &BTreeSet<Role>) -> bool {
    if roles.contains(&Role::Read) { epochs.read.newest_secret().is_some() } else { epochs.read.newest_held().is_some() }
}

/// The roles of `left` (those a departure from `a` leaves) that the departing commit `who`
/// writes rotates: those it may rotate, where it can make the rotation now (`wrappable`, which
/// also gives a sync keyset its claim epoch); else none, and the departure goes alone,
/// uncovered, so `a`'s roles stay blocked until a rotation (`rotation_due`) covers it.
pub(crate) fn departure_rotates(tx: &mut Tx<'_>, who: &Tid, a: &Tid, left: BTreeSet<Role>) -> BTreeSet<Role> {
    let may = may_rotate(tx.core, who, a);
    let roles: BTreeSet<Role> = left.into_iter().filter(|r| may.contains(r)).collect();
    match tx.core.epochs(a) {
        Some(e) if wrappable(&e, &roles) => roles,
        _ => BTreeSet::new(),
    }
}

/// The rotator of an epoch as a node sees it (`epoch_rotator`): whether it is this node, and whether it
/// may rotate the role now.
struct Rotator {
    me: bool,
    may_rotate: bool,
}

/// The rotator of epoch `e` of role `r` of `a` as `who` sees it (withdraw, `rotation_due`): the
/// author of its rotation commit (`epoch_intro`); unknown without a record (a derived epoch). It
/// may rotate (`may_rotate`: over grants with key access): a rotator
/// whose role runs through a keyless grant makes no valid rotation. `me` is this node, not its
/// account: nodes of one account share an author, and two of them withdrawing alike would make concurrent epochs.
fn epoch_rotator(core: &Core, who: &Tid, a: &Tid, r: Role, e: &osis_crypto::Epoch) -> Option<Rotator> {
    let author = core.rotator(a, r, e)?;
    let me = author == *who && core.ix.epoch_intro.get(&(*a, r, *e)).and_then(|i| core.ix.commits.get(&i.commit)).is_some_and(|m| m.origin == crate::events::Origin::Local);
    Some(Rotator { me, may_rotate: may_rotate(core, &author, a).contains(&r) })
}

/// Current holders of `a` for keys (`Core::key_holders`) as a rotation by `who` boxes them
/// (`members::sealed`); each of `skip` gets its new role or is left out (departing holders).
/// Holders boxed nothing (keys unknown, no keyset to seal to or encrypt under, no key access) are left out:
/// re-sealed later where the re-seal trigger finds them; what the rotation records of the holders
/// so left out (`members::left_out`) goes with it.
pub(crate) fn recipients(tx: &mut Tx<'_>, who: &Tid, a: &Tid, skip: &[(Tid, Option<Role>)]) -> Result<Boxing> {
    let mut out = Boxing { holders: Vec::new(), left_out: osis_keys::LeftOut::new() };
    for (m, role) in tx.core.key_holders(a) {
        let role = match skip.iter().find(|(s, _)| *s == m) {
            Some((_, Some(r))) => *r,
            Some((_, None)) => continue,
            None => role,
        };
        let boxed = match members::sealed(tx, who, a, &m, role)? {
            Sealed::Boxed(r) => {
                let top = r.role;
                out.holders.push(r);
                Some(top)
            }
            Sealed::Out => None,
        };
        members::left_out(tx, who, a, &m, role, boxed, &mut out.left_out)?;
    }
    Ok(out)
}

/// What the commit carrying a rotation of a thing departs from it (`rotation_into`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Departs {
    No,
    /// A holder's departure (a removal's or finalize's rotation): its names mark it.
    Holder,
    /// One that also lowers a writer or admin (an explicit lowering from write or above): its
    /// keysets carry their own commit too (spec/keys.md §5, Carried lowerings).
    Lowering,
}

/// The rotation of `roles` of `a` (boxes and left-out records from `recipients`), written into `m`, its
/// history boxes carrying the secrets this node holds and the names of the departures from `a`
/// it holds (`departures::names`), its keysets the lowerings it holds in effect on `a`
/// (`departures::carried`). `held` is this node's view (derived epochs for the switch to secrets
/// of its own). `departs`: what the same commit departs from `a` (a removal's rotation): its
/// names mark it by `ts`, author and blind, and the commit covers that departure itself
/// (spec/keys.md §10, covers).
pub(crate) fn rotation_into(tx: &mut Tx<'_>, m: &mut Mutation, a: Tid, roles: &BTreeSet<Role>, held: &ThingEpochs, boxing: &Boxing, departs: Departs) -> Result<Rotation> {
    rotation_into_with(tx, m, a, roles, held, boxing, departs, false, None)
}

/// `rotation_into`; `without_history`: a grant without history's rotation (spec/keys.md §8 Without history): its
/// read history box carries no earlier secret and its floor is its own n. `seed`: a link key's
/// minting, its secrets the seed's (spec/crypto.md §3).
#[allow(clippy::too_many_arguments)]
pub(crate) fn rotation_into_with(tx: &mut Tx<'_>, m: &mut Mutation, a: Tid, roles: &BTreeSet<Role>, held: &ThingEpochs, boxing: &Boxing, departs: Departs, without_history: bool, seed: Option<&osis_crypto::Secret32>) -> Result<Rotation> {
    let secrets = secrets_in(tx, &a)?;
    let own = if departs != Departs::No {
        let ts = *m.ts.get_or_insert_with(|| tx.core.next_ts());
        let blind = *m.blind.get_or_insert_with(|| crate::engine::write::draw_blind(&mut *tx.rng));
        let author = match m.author {
            Some(s) => s,
            None => tx.core.tid(),
        };
        Some(osis_keys::Own { ts: ts.to_u64(), author, blind })
    } else {
        None
    };
    let mut names = departures::names(tx.core, &a, own);
    let mut lowerings = departures::carried(tx.core, &a);
    // a stand-in's departure and lowering are this commit's own: its departs mark and `lowers`
    if let Some(x) = m.stood_for_by {
        names.list.retain(|n| n.key.commit != x);
        lowerings.remove(&x);
    }
    let carried = osis_keys::Carried { lowerings, lowers: departs == Departs::Lowering };
    let bare = kem::bare(tx, &a, roles);
    // a derived role never rotates (spec/keys.md §3 Derived epochs): every holder holds it
    // through M, its epochs move with M's; it rotates random only where it is made boxed in this
    // transaction (`Tx::random`), by a grant without history, or at a link key's minting
    let random_ok = without_history || seed.is_some() || tx.random.contains(&a);
    let roles: &BTreeSet<Role> = &roles.iter().copied().filter(|r| random_ok || role_boxed(tx.core, &a, *r).is_some()).collect();
    let rot = osis_keys::rotate_leaving_out(&a, roles, held, &secrets, &boxing.holders, &boxing.left_out, &carried, &bare, &names, without_history, seed, &mut *tx.rng)?;
    put_secrets(m, a, &rot.secrets, false)?;
    flows::unseal(tx, m, a, roles)?;
    put_keysets(m, a, &rot.keys)?;
    Ok(rot)
}

/// How role `r` of `a` stands at this node (spec/keys.md §3 Derived and boxed roles), read off
/// its role history alone, never off which epochs it holds: `None` derived; `Some(by)` boxed,
/// `by` the commits of the applied grant writes giving a holder of `a` other than its mint admin
/// M `r` or above (those whose frozen keysets count: concurrent freezes make concurrent epochs), empty where it is
/// boxed otherwise (`a` minted with a key, an actor or un-made, its mint admin destroyed or
/// un-made, the record grant lowered: but while an own self-removal of it waits for sync,
/// `Core::record_grant_leaving`; `r` given, `given`). Boxed once such a grant write applies, or
/// one giving M less, or once `a`'s `actor.0` is written (made an actor, its roles rotated
/// random; un-making it leaves them so), or once a box of `r` or a rotation of it applies,
/// whatever became of the grant that prompted it; sticky, whoever leaves later.
///
/// Invariant: a party removed from M derives M's later epochs, so a role held outside M must
/// never follow them (models depjoint, depcarry E_f1), at any node; and a role whose secret
/// reached anyone but by derivation is boxed, so a box to a party holding no `r` is a departure
/// due a rotation (model rotboxed E_grant, E_rot: a grant made void by its granter's concurrent
/// lowering). Who writes the inputs: grant writes, judged by the walk; boxes and rotations, valid
/// by their author's role (write, or an applying may-grant grant's: a reader forces none); a
/// reader cannot make a role derived again by any keyset it writes.
pub(crate) fn role_boxed(core: &State, a: &Tid, r: Role) -> Option<BTreeSet<osis_base::CommitId>> {
    let Some(m) = core.mint_admin(a) else { return Some(BTreeSet::new()) };
    let leaving = core.record_grant_leaving(a, r);
    let outside = |op: &osis_perm::GrantOp| op.holder.thing().is_some_and(|h| h != m && h != *a) && key_role(op.grant.as_ref()) >= Some(r);
    let lowers = |op: &osis_perm::GrantOp| op.holder.thing() == Some(m) && !leaving && key_role(op.grant.as_ref()) < Some(r);
    let on = core.timelines().on(a);
    let by: BTreeSet<osis_base::CommitId> = on.iter().flat_map(|on| on.applied().filter(|(_, op)| outside(op)).map(|(c, _)| c.point().commit)).collect();
    let lowered = on.is_some_and(|on| on.applied().any(|(_, op)| lowers(op)));
    (!by.is_empty() || lowered || core.ix.actors.contains_key(a) || !core.record_grant_gives(a, r) && !leaving || given(core, a, r)).then_some(by)
}

/// Whether a box at an epoch of `r` of `a`, or a rotation of `r`, applies at this node
/// (spec/keys.md §3 Derived and boxed roles): a box of the `secrets.0` state (`Indexes::boxed`,
/// the open form's included), or a held valid
/// rotation commit writing `r`'s keyset (a frozen keyset is none) or snapshot keying
/// an epoch of `r`.
fn given(core: &crate::engine::State, a: &Tid, r: Role) -> bool {
    core.boxes_role(a, r) || core.ix.secrets.get(a).is_some_and(|e| e.role(r).epochs().any(|(_, i)| i.rotations.values().any(|l| l.frozen.is_none()) || !i.snapshots.is_empty()))
}

/// Records a rotation this node made (spec/keys.md §9 Established and current: its own epochs are established).
pub(crate) fn record(tx: &mut Tx<'_>, a: Tid, rot: &Rotation) -> Result<()> {
    tx.core.touch();
    // derived epochs from its mint admin's, with what an invalid rotation gave it for reading
    let base = tx.core.epochs(&a).map(Arc::unwrap_or_clone).or_else(|| tx.core.ix.secrets.get(&a).cloned()).unwrap_or_default();
    let mut e = base.into_record();
    rot.record(&mut e);
    // what the record gains (derived epochs it keeps, the new ones) opens pending commits
    // awaiting it (`apply::keys::reread_pending`)
    tx.core.note_learned(&a, &e);
    tx.core.ix.secrets.insert(a, e);
    // the history boxes the new secrets open (spec/keys.md §7 History), as a rebuild reads them
    crate::apply::observe_state(tx, &a, &flows::ak("secrets.0")?)?;
    if tx.core.work.learned.contains_key(&a) {
        flows::reopen_from(tx, a)?;
    }
    Ok(())
}

/// Rotates `roles` of `a` in a commit of its own (a cascade rotation: changes no grant), signed
/// by `who` (the tests' rotation by hand).
#[cfg(test)]
pub(crate) fn rotate_now(tx: &mut Tx<'_>, who: Tid, a: Tid, roles: &BTreeSet<Role>) -> Result<Done> {
    let mut done = Done::default();
    rotate_alone(tx, who, a, roles, &mut done)?;
    Ok(done)
}

/// Rotates `roles` of `a` in a commit of its own, signed by `who`, boxing every holder; the
/// cascade below it first.
pub(crate) fn rotate_roles(tx: &mut Tx<'_>, who: Tid, a: Tid, roles: &BTreeSet<Role>, done: &mut Done) -> Result<()> {
    ensure_rotated(tx, who, a, done)?;
    rotate_alone(tx, who, a, roles, done)
}

/// Rotates `roles` of `a` in a commit of its own, signed by `who`, boxing every holder.
fn rotate_alone(tx: &mut Tx<'_>, who: Tid, a: Tid, roles: &BTreeSet<Role>, done: &mut Done) -> Result<()> {
    let mut m = Mutation::new();
    if who != tx.core.tid() {
        m.sign_as(who);
    }
    commit_rotating(tx, m, who, a, roles, &[], Departs::No, done).map(|_| ())
}

/// Commits `m`, a role commit by `who` on `a`, with the rotation of `roles` (none: no rotation)
/// boxed to the holders but `skip` (`departs`); the rotation recorded and delivered (`recorded`). The commit made, if any.
#[allow(clippy::too_many_arguments)]
pub(crate) fn commit_rotating(tx: &mut Tx<'_>, mut m: Mutation, who: Tid, a: Tid, roles: &BTreeSet<Role>, skip: &[(Tid, Option<Role>)], departs: Departs, done: &mut Done) -> Result<Option<osis_base::CommitId>> {
    if roles.is_empty() {
        let c = Engine::commit_tx(tx, m)?;
        done.add(c);
        return Ok(c);
    }
    let held = tx.core.epochs(&a).ok_or(Error::Misuse("no secrets held for the thing"))?;
    let holders = recipients(tx, &who, &a, skip)?;
    let rot = rotation_into(tx, &mut m, a, roles, &held, &holders, departs)?;
    let c = Engine::commit_tx(tx, m)?;
    recorded(tx, a, c, &rot, done)?;
    Ok(c)
}

/// Records rotation `rot` of `a`, committed as `c`, into `done`.
pub(crate) fn recorded(tx: &mut Tx<'_>, a: Tid, c: Option<osis_base::CommitId>, rot: &Rotation, done: &mut Done) -> Result<()> {
    record(tx, a, rot)?;
    done.add(c);
    Ok(())
}

/// Things whose units must learn a rotated thing's new `keys.0`: what it is a holder of and
/// itself.
pub(crate) fn above(core: &Core, a: &Tid) -> Vec<Tid> {
    let mut out = vec![*a];
    if let Some(tl) = core.timelines().get(a) {
        let grants = tl.edges_at(None);
        out.extend(grants.targets(a).copied());
    }
    out.sort();
    out.dedup();
    out
}

/// Performs the rotations due on `a` before `who` (its node thing, or a link key it signs as)
/// encrypts under its secrets (spec/keys.md §12 Sealing): first, depth-first, those of the holders
/// of `a` with key access that `who` may rotate (boxing `a` to one is encrypting under
/// its epoch, so its rotation due goes first and `a`'s boxes then name its new keyset), each
/// once, then `a`'s (`rotation_due`). Each of those things first gets the finalize `who` may
/// write of its grants past their `until` (`finalize_due`). Then, for each thing rotated, the
/// same for the things it is a holder of, upward (`rotate_above`). Returns the roles of `a`
/// still blocked: it must not encrypt under them.
pub(crate) fn ensure_rotated(tx: &mut Tx<'_>, who: Tid, a: Tid, done: &mut Done) -> Result<BTreeSet<Role>> {
    ensure_rotated_but(tx, who, a, &[], &BTreeSet::new(), done)
}

/// What the cascade before a commit leaves alone on the thing `on` the commit writes, wherever
/// it meets `on` (below, or upward from a holder it rotated): it finalizes no grant of a
/// holder in `rewriting` (the commit writes those grants anew: a removal, which is their
/// departure, or a renewal) and no rotation of it, a finalize's included, rotates any of
/// `leaving` (the roles the removal's holders leave, which its own rotation rotates: so none
/// boxes a party at a role it is leaving).
#[derive(Clone, Copy)]
pub(crate) struct Keep<'k> {
    on: Tid,
    rewriting: &'k [Tid],
    leaving: &'k BTreeSet<Role>,
}

impl Keep<'_> {
    /// The roles of `x` no rotation in the cascade may rotate: `leaving` on `on`, none elsewhere.
    fn kept(keep: Option<Self>, x: &Tid) -> BTreeSet<Role> {
        keep.filter(|k| k.on == *x).map(|k| k.leaving.clone()).unwrap_or_default()
    }
}

/// `ensure_rotated` before a commit writing `rewriting`'s grants on `a`, whose holders leave
/// `leaving` of it (`Keep`).
pub(crate) fn ensure_rotated_but(tx: &mut Tx<'_>, who: Tid, a: Tid, rewriting: &[Tid], leaving: &BTreeSet<Role>, done: &mut Done) -> Result<BTreeSet<Role>> {
    let keep = Keep { on: a, rewriting, leaving };
    let rotated = rotate_below(tx, who, a, Some(keep), Due::Encrypt, done)?;
    rotate_above(tx, who, rotated, Some(keep), done)?;
    if tx.core.created(&a).is_none() {
        return Ok(BTreeSet::new());
    }
    blocked_roles(tx, &who, &a)
}

/// After `who` rotated each of `rotated`: the rotations due (`rotate_below`) on the things they
/// are holders of (`above`) that `who` may rotate, upward, each once. A rotation of M makes the
/// boxes to M at its old keyset stale; answered by M's rotator at once, no other rotator above M
/// meets them and answers with a concurrent epoch of its own. On `keep.on`, what `keep` says.
fn rotate_above(tx: &mut Tx<'_>, who: Tid, mut rotated: Vec<Tid>, keep: Option<Keep<'_>>, done: &mut Done) -> Result<()> {
    let mut entered: BTreeSet<Tid> = rotated.iter().copied().collect();
    while let Some(x) = rotated.pop() {
        for y in above(tx.core, &x) {
            if tx.core.ix.closure.holds(&y) && !may_rotate(tx.core, &who, &y).is_empty() && entered.insert(y) {
                rotated.extend(rotate_below(tx, who, y, keep, Due::Encrypt, done)?);
            }
        }
    }
    Ok(())
}

/// The rotations due on `a` and the holders below it (`ensure_rotated`, the downward
/// cascade): the things rotated. On `keep.on`, what `keep` says.
fn rotate_below(tx: &mut Tx<'_>, who: Tid, a: Tid, keep: Option<Keep<'_>>, mode: Due, done: &mut Done) -> Result<Vec<Tid>> {
    let mut rotated = Vec::new();
    if tx.core.created(&a).is_none() {
        return Ok(rotated);
    }
    // depth-first, post-order, without recursion (chains have no depth bound)
    let mut entered = BTreeSet::from([a]);
    let mut stack = vec![(a, below(tx.core, &who, &a))];
    while let Some((x, next)) = stack.last_mut() {
        if let Some(y) = next.pop() {
            if entered.insert(y) {
                let f = below(tx.core, &who, &y);
                stack.push((y, f));
            }
            continue;
        }
        let x = *x;
        stack.pop();
        finalize_due(tx, who, x, keep, done)?;
        let mine = rotation_due(tx, &who, &x, mode, &Keep::kept(keep, &x))?;
        if mine.is_empty() {
            continue;
        }
        rotate_alone(tx, who, x, &mine, done)?;
        rotated.push(x);
    }
    Ok(rotated)
}

/// The holders of `x` the downward cascade enters (`rotate_below`): keyed ones with secrets
/// of their own that `who` may rotate, held here (a node writes only what it holds, spec/sync-set.md
/// §2 Writing: one it holds secrets of and not the thing waits until it does), in the order the
/// walk pops them.
fn below(core: &Core, who: &Tid, x: &Tid) -> Vec<Tid> {
    let ms: Vec<Tid> = core.key_holders(x).into_iter().map(|m| m.0).filter(|m| m != x && core.ix.closure.holds(m)).collect();
    let mut out: Vec<Tid> = ms.into_iter().filter(|m| members::keyed(core, x, m) && !may_rotate(core, who, m).is_empty()).collect();
    out.reverse();
    out
}

/// Whether `ensure_rotated` would write a role commit on `a` (`Engine::role_duty_due`), judged
/// without writing: some thing the downward cascade enters (`rotate_below`) has a finalize due
/// or a rotation due. Its first write is one of those, so the state up to it is the state judged
/// here; the upward cascade (`rotate_above`) follows only a rotation below.
fn owed_below(tx: &mut Tx<'_>, who: Tid, a: Tid) -> Result<bool> {
    if tx.core.created(&a).is_none() {
        return Ok(false);
    }
    let mut entered = BTreeSet::from([a]);
    let mut next = vec![a];
    while let Some(x) = next.pop() {
        if !flows::grants::finalizable(tx.core, &who, &x).is_empty() || !rotation_due(tx, &who, &x, Due::Encrypt, &BTreeSet::new())?.is_empty() {
            return Ok(true);
        }
        next.extend(below(tx.core, &who, &x).into_iter().filter(|y| entered.insert(*y)));
    }
    Ok(false)
}

/// The rotations of `a`'s upkeep (spec/keys.md §13 Upkeep), on `a` and the holders below it
/// (`rotate_below`) by `who`: every one encrypting would make due, and withdraws, re-keys and
/// low floors, which `ensure_rotated` never makes: no epoch they supersede is one this node
/// would encrypt under while it misses a departure.
fn upkeep_rotations(tx: &mut Tx<'_>, who: Tid, a: Tid, done: &mut Done) -> Result<()> {
    if tx.core.created(&a).is_none() {
        return Ok(());
    }
    let rotated = rotate_below(tx, who, a, None, Due::Upkeep(a), done)?;
    rotate_above(tx, who, rotated, None, done)
}

/// The finalize `who` may write of the grants on `a` past their `until` by this node's clock
/// (spec/permissions.md §2.3, `flows::grants::finalizable`), written now: a node with write on `a`
/// writes it before its next commit encrypting under `a`. It is `a`'s departure for keys, and
/// carries the rotation where `who` can make it now, else goes alone (the departure uncovered,
/// so `a`'s roles stay blocked until a rotation covers it). Under `keep`: on `keep.on`, none of
/// its `rewriting`.
fn finalize_due(tx: &mut Tx<'_>, who: Tid, a: Tid, keep: Option<Keep<'_>>, done: &mut Done) -> Result<()> {
    let mut ended = flows::grants::finalizable(tx.core, &who, &a);
    ended.retain(|x| !keep.is_some_and(|k| k.on == a && k.rewriting.contains(&x.0)));
    if ended.is_empty() {
        return Ok(());
    }
    flows::grants::finalize_in(tx, who, a, &ended, &Keep::kept(keep, &a), done)
}

/// Makes `t` an actor, or no longer one (spec/keys.md §1 Actors): an admin's write of its
/// `actor.0`, making one with a rotation of all four roles, random, its keysets publishing KEM
/// keys, un-making one alone. Nothing when it is already so.
pub(crate) fn set_actor(tx: &mut Tx<'_>, t: Tid, actor: bool, done: &mut Done) -> Result<()> {
    if tx.core.created(&t).is_none() {
        return Err(Error::UnknownThing(t));
    }
    if tx.core.is_actor(&t) == actor {
        return Ok(());
    }
    // a close is final (spec/keys.md §1 Actors)
    if actor && tx.core.closed(&t) {
        return Err(Error::Misuse("a closed thing is never an actor again"));
    }
    if actor {
        let (c, rot) = actor_rot(tx, t, None, None, done)?;
        return recorded(tx, t, c, &rot, done);
    }
    if tx.core.role_now(&tx.core.tid(), &t) != Some(Role::Admin) {
        return Err(Error::Permission { tid: t, needs: Role::Admin });
    }
    let mut m = Mutation::new();
    m.op(t, &osis_schema::core_types::ACTOR, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Set(osis_base::Value::Bool(false)) })?;
    done.add(Engine::commit_tx(tx, m)?);
    Ok(())
}

/// Mints the thing of `rec` an actor (spec/keys.md §1 Epochs and keysets): its record goes in the rotation
/// commit making it one, held here ahead of it. A thing minted with a key is minted so, its
/// rotation from none signed by that key as it, its secrets random or, for a link key, `seed`'s
/// (spec/crypto.md §3). Its tid.
pub(crate) fn mint_actor(tx: &mut Tx<'_>, rec: osis_base::CreationRecord, seed: Option<&osis_crypto::Secret32>, done: &mut Done) -> Result<Tid> {
    let t = rec.tid();
    if tx.core.created(&t).is_some() {
        return Err(Error::Misuse("thing already exists"));
    }
    // as its commit would judge the creation, before anything is held of it: signed by the key
    // it is minted with as it, else by this node
    let creates = BTreeMap::from([(t, rec.clone())]);
    let author = if rec.key().is_some() { t } else { tx.core.tid() };
    crate::engine::write::check_authority(tx.core, author, &|x| creates.get(x), &t, osis_commit::retention::CREATED, tx.core.peek_ts())?;
    crate::engine::write::check_mint_admin(tx.core, &rec)?;
    let (c, rot) = actor_rot(tx, t, Some(rec), seed, done)?;
    recorded(tx, t, c, &rot, done)?;
    Ok(t)
}

/// Making `t` an actor (`set_actor`, `mint_actor`) up to the commit, not yet recorded: the commit
/// and the rotation. `rec`: the record of a new `t`, held from here and carried by the rotation
/// commit; `seed`: a new link key's.
fn actor_rot(tx: &mut Tx<'_>, t: Tid, rec: Option<osis_base::CreationRecord>, seed: Option<&osis_crypto::Secret32>, done: &mut Done) -> Result<(Option<osis_base::CommitId>, Rotation)> {
    if let Some(r) = &rec {
        crate::apply::atomic::learn_record(tx, r.clone())?;
    }
    // a thing minted with a key: its minting is its rotation from none, signed by the key as it
    // (spec/keys.md §1 Epochs and keysets); it has no mint admin, nothing it derives from, nothing due
    let key = rec.as_ref().and_then(osis_base::CreationRecord::key).is_some();
    let who = if key { t } else { tx.core.tid() };
    if !key && tx.core.role_now(&who, &t) != Some(Role::Admin) {
        return Err(Error::Permission { tid: t, needs: Role::Admin });
    }
    // random, its keysets carrying KEM keys from here (spec/keys.md §1 Published KEM keys)
    tx.publishing.push(t);
    tx.random.push(t);
    let held = match key {
        true => Arc::new(ThingEpochs::default()),
        false => {
            ensure_rotated(tx, who, t, done)?;
            tx.core.epochs(&t).ok_or(Error::Misuse("no secrets held for the thing"))?
        }
    };
    // a holder whose grant this node may finalize is boxed nothing (spec/permissions.md §2.3), as
    // a re-seal boxes it nothing: its departure is due, and the finalize follows
    let ended: Vec<(Tid, Option<Role>)> = ended_holders(tx.core, &who, &t).into_iter().map(|m| (m, None)).collect();
    let holders = recipients(tx, &who, &t, &ended)?;
    let mut m = Mutation::new();
    if let Some(r) = rec {
        m.create(r);
    }
    if key && t != tx.core.tid() {
        m.sign_as(t);
    }
    let rot = rotation_into_with(tx, &mut m, t, &ROLES.into_iter().collect(), &held, &holders, Departs::No, false, seed)?;
    m.op(t, &osis_schema::core_types::ACTOR, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Set(osis_base::Value::Bool(true)) })?;
    let c = Engine::commit_tx(tx, m)?;
    Ok((c, rot))
}

/// The re-seal trigger for `a` (spec/keys.md §14 Re-seal): current holders for keys lacking a box
/// at a current epoch of a role this node may rotate, as `members::sealed` boxes them (none for
/// a thing without key access or one Seal leaves out, until a keyset exists).
///
/// Invariant: once re-seals and history adds settle (every node holding the same commits finds
/// no holder to re-seal and no history to add), every node counts the same current epochs of
/// each role, since what a rotation supersedes is read from its commit alone (its keyset's list,
/// `osis_keys::SecretsWrite::rotation_commit`, and its history box); every holder of a role
/// holds every current epoch of it that a node that may rotate the role holds, since a holder
/// lacking one lacks its box there (one box per (holder, role, epoch)), and such a node holding
/// it re-seals; and every holder of a current epoch holds every earlier established secret any
/// holder of that epoch holds (`add_history`: a current epoch only non-rotators hold is superseded
/// by the next rotation and its secret added by them). The rotation oracle checks it
/// (`tests_property`).
/// A memo (`rotation::Memos::reseal_scans`).
pub(crate) fn reseal_candidates(tx: &mut Tx<'_>, a: &Tid) -> Result<Vec<(Tid, BTreeSet<Role>)>> {
    osis_base::memo::Memo::get_in(tx, |tx| &tx.core.rotation.reseal_scans, a, |tx| reseal_scan(tx, a))
}

fn reseal_scan(tx: &mut Tx<'_>, a: &Tid) -> Result<Vec<(Tid, BTreeSet<Role>)>> {
    // the roles at now it reads (`may_rotate`, `ended_holders`) hold until the clock reaches the
    // next `until` or role commit in `a`'s component, which holds its holders
    let _horizon = tx.core.bound_to_horizon(std::iter::once(*a));
    let me = tx.core.tid();
    let may = reseals(tx.core, &me, a);
    if may.is_empty() {
        return Ok(Vec::new());
    }
    let Some(epochs) = tx.core.epochs(a) else { return Ok(Vec::new()) };
    let secrets = trigger_secrets(tx, &me, a)?;
    let holders: Vec<osis_keys::Holder> = tx.core.key_holders(a).into_iter().map(|(holder, role)| osis_keys::Holder { holder, role }).collect();
    let due = osis_keys::reseal_needed(a, &secrets, &epochs, &holders);
    let ended = ended_holders(tx.core, &me, a);
    let mut out = Vec::new();
    for (m, roles) in due.into_iter().filter(|(m, _)| !ended.contains(m)) {
        // Fixpoint (the re-seal is written on every pass otherwise): a re-seal is made only
        // when it adds a box the trigger asks for, each at its own key: so only by a node
        // holding the secret of an epoch the holder lacks a box at (`box_holder` boxes just
        // those held; a node may lack a concurrent epoch's). Every re-seal adds a box until a rotation supersedes them,
        // so the trigger settles.
        // and only at an epoch the holder's floor allows (spec/keys.md §8 Floors, the boxing rule)
        // and none at a derived epoch (spec/keys.md §3 Derived epochs, Boxed: `reseal_missing`)
        let floor = floors::holder_floor(tx.core, a, &m);
        let mut keep: BTreeSet<Role> = roles.into_iter().filter(|r| may.contains(r) && osis_keys::reseal_missing(a, &secrets, &epochs, &m, *r).iter().any(|e| epochs.role(*r).secret(e).is_some() && epochs.role(*r).allows(e, floor))).collect();
        let Some(role) = holders.iter().find(|h| h.holder == m).map(|h| h.role) else { continue };
        if keep.is_empty() {
            continue;
        }
        // as `reseal_one` boxes it: a holder left out of a role is left out of the roles above
        let Sealed::Boxed(rc) = members::sealed_later(tx, &me, a, &m, role)? else { continue };
        keep.retain(|r| *r <= rc.role);
        if !keep.is_empty() {
            out.push((m, keep));
        }
    }
    Ok(out)
}

/// The boxes `who`'s re-seal trigger reads at `a` (spec/keys.md §14 Re-seal): a node that may
/// rotate reads `boxes` alone, so a junk reader box at a key it leaves empty hides no holder from
/// it; a reader reads the reader boxes that count too, so readers do not pile boxes at one key.
fn trigger_secrets(tx: &mut Tx<'_>, who: &Tid, a: &Tid) -> Result<std::sync::Arc<osis_schema::core_types::Secrets>> {
    if may_rotate(tx.core, who, a).is_empty() { secrets_in(tx, a) } else { flows::secrets_state(tx, a).map(std::sync::Arc::new) }
}

/// The re-seals stranded reports asked for on `a` (spec/sync-status.md §4 Stranded), each judged
/// now: an ask of a holder no longer current goes, met or not; one refused (nothing to seal to,
/// the grant ended, a rewrite Authority refuses: issues/asked-reseal-refused.md) stays asked,
/// tried again at the thing's next upkeep, the rest standing.
fn reseal_asked(tx: &mut Tx<'_>, a: Tid, done: &mut Done) -> Result<()> {
    let me = tx.core.tid();
    let holders: BTreeMap<Tid, Role> = tx.core.key_holders(&a).into_iter().collect();
    crate::waits::stranded::drop_asks(tx, &a, |m| holders.contains_key(m));
    for m in crate::waits::stranded::asked(tx, &a) {
        let Some(role) = holders.get(&m).copied() else { continue };
        let roles: BTreeSet<Role> = ROLES.into_iter().filter(|r| *r <= role && reseals(tx.core, &me, &a).contains(r)).collect();
        // a rotation it makes before a refusal stays in `done`
        match reseal_one_into(tx, a, m, &roles, Reseal::Asked, done) {
            Ok(()) => crate::waits::stranded::meet(tx, &a, &m),
            Err(Error::Misuse(_) | Error::Permission { .. }) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// The roles of `a` `who` re-seals (spec/keys.md §14 Re-seal): those it may rotate, writing
/// boxes, and those it holds, both for keys and now, writing reader boxes (spec/keys.md §4 Reader
/// boxes; a grant past its `until` gives none, as for a history add).
pub(crate) fn reseals(core: &Core, who: &Tid, a: &Tid) -> BTreeSet<Role> {
    let mut out = may_rotate(core, who, a);
    let held = members::role_for_keys(core, core.timelines(), who, a).min(core.role_now(who, a));
    out.extend(ROLES.into_iter().filter(|r| held >= Some(*r)));
    out
}

/// The holders of `a` whose grant `who` may finalize (`flows::grants::finalizable`: past its
/// `until` by this node's clock): their departure is due here, so no grant or re-seal by `who`
/// boxes them, whether or not the finalize can be written yet (spec/permissions.md §2.3).
fn ended_holders(core: &Core, who: &Tid, a: &Tid) -> BTreeSet<Tid> {
    flows::grants::finalizable(core, who, a).into_iter().map(|x| x.0).collect()
}

/// Which boxes a re-seal writes (`reseal_one`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reseal {
    /// The trigger's (`upkeep`): at the current epochs the holder has no box at, whose
    /// secret this node holds; it replaces no box (`osis_keys::reseal_holder`).
    Missing,
    /// A stranded report's ask (spec/keys.md §14 Re-seal, spec/sync-status.md §4 Stranded): at every current epoch held,
    /// replacing the holder's boxes there, whatever they are: a junk box looks like any other.
    Asked,
}

/// A re-seal of `holder` for `roles` of `a` (spec/keys.md §14 Re-seal): its boxes at the current
/// epochs `which` names, with history boxes, placed under the thing's units like any role commit (later removals reset its box entries: every
/// node must hold them, or the removal waits for good), with the keyset commits it names.
pub(crate) fn reseal_one(tx: &mut Tx<'_>, a: Tid, holder: Tid, roles: &BTreeSet<Role>, which: Reseal) -> Result<Done> {
    let mut done = Done::default();
    reseal_one_into(tx, a, holder, roles, which, &mut done)?;
    Ok(done)
}

/// `reseal_one` into `done`: the rotations it makes first stay in `done` (and stored) when the
/// re-seal itself is refused after them.
pub(crate) fn reseal_one_into(tx: &mut Tx<'_>, a: Tid, holder: Tid, roles: &BTreeSet<Role>, which: Reseal, done: &mut Done) -> Result<()> {
    // rotate first where due; then re-seal, blocked roles included: a box carrying a secret is
    // encrypted under its recipient's key (`members::sealed` leaves out a blocked keyset of a
    // holder), not under the epoch it carries (spec/keys.md §11, Encrypting under), so
    // nobody new reads under a blocked epoch
    let me = tx.core.tid();
    ensure_rotated(tx, me, a, done)?;
    reseal_write(tx, a, holder, roles, which, done)
}

/// `reseal_one_into` past its rotations.
fn reseal_write(tx: &mut Tx<'_>, a: Tid, holder: Tid, roles: &BTreeSet<Role>, which: Reseal, done: &mut Done) -> Result<()> {
    let me = tx.core.tid();
    let epochs = tx.core.epochs(&a).ok_or(Error::Misuse("no secrets held for the thing"))?;
    let secrets = trigger_secrets(tx, &me, &a)?;
    let role = tx.core.key_holders(&a).into_iter().find(|(m, _)| *m == holder).map(|x| x.1).ok_or(Error::Misuse("not a current holder"))?;
    if ended_holders(tx.core, &me, &a).contains(&holder) {
        return Err(Error::Misuse("the holder's grant has ended: it is finalized, not re-sealed"));
    }
    // a re-seal boxes no holder at a derived epoch (spec/keys.md §3 Derived epochs)
    let rcpt = match members::sealed_later(tx, &me, &a, &holder, role)? {
        Sealed::Boxed(r) => r,
        Sealed::Out => return Err(Error::Misuse("the holder has no key access or no keyset this node may seal it to")),
    };
    let boxed = |r: Role, e: &osis_crypto::Epoch| epochs.role(r).secret(e).is_some() && osis_keys::boxed_to(&epochs, r, e);
    let missing = |r: Role| osis_keys::reseal_missing(&a, &secrets, &epochs, &holder, r).iter().any(|e| boxed(r, e));
    let held = |r: Role| epochs.role(r).current().iter().any(|e| boxed(r, e));
    let roles: BTreeSet<Role> = roles
        .iter()
        .copied()
        .filter(|r| *r <= rcpt.role)
        .filter(|r| match which {
            Reseal::Missing => missing(*r),
            Reseal::Asked => held(*r),
        })
        .collect();
    if roles.is_empty() {
        return Ok(());
    }
    let hist = history_boxes(tx, &me, &a)?;
    let w = match which {
        Reseal::Missing => osis_keys::reseal_holder(&a, &epochs, &secrets, &hist, &rcpt, &roles, &mut *tx.rng)?,
        Reseal::Asked => osis_keys::box_holder(&a, &epochs, &hist, &rcpt, &roles, &mut *tx.rng)?,
    };
    // a node that may not rotate a role it re-seals writes reader boxes, beside whatever is at
    // their keys, and no history box: it may not write into another's entry, and the holder
    // reads the epoch's history from the entries there (spec/keys.md §4 Reader boxes)
    let reader = !roles.is_subset(&may_rotate(tx.core, &me, &a));
    let w = w.map(|w| if reader { osis_keys::SecretsWrite { readers: w.boxes, ..Default::default() } } else { w });
    // asked: written whatever `boxes` holds there. A box at the keyset Seal gives may be junk
    // (sealed to the holder's key, it looks like any other), which the holder asking shows; the
    // ask is one per report, so a holder asking again with nothing new costs nothing more
    let Some(w) = w else {
        return Err(Error::Misuse("the holder's keyset is unknown"));
    };
    let mut m = Mutation::new();
    put_secrets(&mut m, a, &w, false)?;
    // the step entries its claims go under, where none this node derives is held (a step entry
    // needs read)
    if !reader || tx.core.role_now(&me, &a) >= Some(Role::Read) {
        flows::put_keysets(&mut m, a, &osis_keys::KeysWrite { steps: flows::own_steps(tx.core, &a, &[]), ..Default::default() })?;
    }
    done.add(Engine::commit_tx(tx, m)?);
    Ok(())
}

/// The history boxes `who` writes for `a`'s current epochs (`osis_keys::history_boxes`): what the
/// live entries list, every earlier superseded established secret held, the names of a met
/// entry. At an epoch blocked for `who` (`blocked_epoch`) only what the live entries list: a
/// history entry is encrypted under its epoch (spec/keys.md §11, Encrypting under), and a
/// party the epoch does not cover opens it, so a grant or re-seal made while blocked (Seal
/// waiting, a remover that may not rotate) copies the history and adds nothing to it.
pub(crate) fn history_boxes(tx: &mut Tx<'_>, who: &Tid, a: &Tid) -> Result<HistoryBoxes> {
    let Some(epochs) = tx.core.epochs(a) else { return Ok(HistoryBoxes::new()) };
    let secrets = secrets_in(tx, a)?;
    let alts = flows::secrets_alts(tx, a)?;
    let mut hist = osis_keys::history_boxes(a, &epochs, &secrets, &alts, &tx.core.names_held(a));
    let deps = departures(tx, a)?;
    for ((r, e), h) in hist.iter_mut() {
        if blocked_epoch(tx, who, a, *r, e, &deps, Walk::Encrypt)? {
            h.earlier.retain(|x, _| h.listed.contains(x));
            h.roles.retain(|x, _| h.roles_listed.contains(x));
        }
    }
    Ok(hist)
}

/// The history add for `a` (spec/keys.md §13, History add): for each current epoch whose
/// secret this node holds established and may encrypt under (`history_boxes`), an entry carrying
/// every earlier superseded established secret it holds when one is not listed, put beside the
/// entries there, by any node holding the epoch's role (a reader too: a secret once shared
/// cannot be un-shared, and every holder of the epoch reads its history) both for keys
/// (spec/keys.md §2 Holds: a keyless grant gives none) and now (its add's validity: a grant
/// past its `until` gives none). Placed under `a`'s units like any role commit; nothing when
/// every secret held is listed.
pub(crate) fn add_history(tx: &mut Tx<'_>, a: Tid) -> Result<Done> {
    let mut done = Done::default();
    let Some(epochs) = tx.core.epochs(&a) else { return Ok(done) };
    let me = tx.core.tid();
    let Some(role) = members::role_for_keys(tx.core, tx.core.timelines(), &me, &a).min(tx.core.role_now(&me, &a)) else { return Ok(done) };
    // only at roles held: an add needs the role its keys name (a holder lowered still holds
    // the higher role's secrets, and its own departure does not block it)
    let mut hist = history_boxes(tx, &me, &a)?;
    hist.retain(|(r, _), _| *r <= role);
    // a derived epoch's history only for the holders outside the mint admin boxed there: those
    // through it derive the earlier epochs (spec/keys.md §7 History box)
    let secrets = secrets_in(tx, &a)?;
    hist.retain(|(r, e), _| !epochs.role(*r).get(e).is_some_and(osis_keys::EpochInfo::is_derived) || secrets.boxes.keys().any(|k| k.role == *r && osis_keys::aspects::from_schema(&k.epoch).is_ok_and(|x| x == *e)));
    let w = osis_keys::history_adds(&a, &epochs, &hist)?;
    if w.is_empty() {
        return Ok(done);
    }
    let mut m = Mutation::new();
    put_secrets(&mut m, a, &w, true)?;
    let c = Engine::commit_tx(tx, m)?;
    done.add(c);
    Ok(done)
}

/// The tip add for `a` (spec/keys.md §13 Tip add): a node holding read (reader boxes where it may
/// not rotate read) and holding a dropped epoch (one no history entry carries on: what a grant without history's rotation lists, a concurrent epoch beside it) boxes
/// it to each current holder of read its floor allows that cannot open it, as this node sees,
/// from the live boxes and the entries it opens; and a holder re-added without history, each
/// epoch its removal's rotation listed (`floors::readd_epochs`) alike. One commit; nothing when
/// none lacks one.
pub(crate) fn tip_add(tx: &mut Tx<'_>, a: Tid) -> Result<Done> {
    let mut done = Done::default();
    // no floors: nothing is dropped and nobody re-added without history
    let Some(epochs) = tx.core.epochs(&a).filter(|e| e.read.has_floors()) else { return Ok(done) };
    let dropped: BTreeSet<osis_crypto::Epoch> = epochs.read.dropped().into_iter().collect();
    let me = tx.core.tid();
    if !reseals(tx.core, &me, &a).contains(&Role::Read) {
        return Ok(done);
    }
    // a holder that may not rotate read boxes them as reader boxes (spec/keys.md §4 Reader boxes)
    let reader = !may_rotate(tx.core, &me, &a).contains(&Role::Read);
    let secrets = secrets_in(tx, &a)?;
    let mut w = osis_keys::SecretsWrite::default();
    for (x, role) in tx.core.key_holders(&a) {
        if x == me || role < Role::Read {
            continue;
        }
        let floor = floors::holder_floor(tx.core, &a, &x);
        let readd = floors::readd_epochs(tx.core, &a, &x, &epochs);
        let mut want: BTreeSet<osis_crypto::Epoch> = dropped.iter().filter(|t| epochs.read.allows(t, floor)).copied().collect();
        want.extend(readd.into_iter().filter(|t| epochs.read.is_established(t) && epochs.read.secret(t).is_some()));
        if want.is_empty() {
            continue;
        }
        let opens = opened_from(&epochs, &secrets, &x);
        want.retain(|t| !opens.contains(t));
        if want.is_empty() {
            continue;
        }
        let Sealed::Boxed(rcpt) = sealed(tx, &me, &a, &x, Role::Read)? else { continue };
        // the floors were judged above: a re-added holder's listed epochs lie below its floor
        let rcpt = osis_keys::Recipient { floor: 0, ..rcpt };
        if let Some(b) = osis_keys::box_dropped(&a, &epochs, &rcpt, &want, &mut *tx.rng)? {
            w.extend(b);
        }
    }
    if w.is_empty() {
        return Ok(done);
    }
    if reader {
        w = osis_keys::SecretsWrite { readers: w.boxes, ..Default::default() };
    }
    let mut m = Mutation::new();
    put_secrets(&mut m, a, &w, false)?;
    // logged under `a`'s units as an own commit, with the keysets its boxes carry (sync's
    // logging, notes/sync-facade.md)
    done.add(Engine::commit_tx(tx, m)?);
    Ok(done)
}

/// The read epochs of the thing holder `x` opens from the live boxes `secrets` to it and, through
/// them, the entries this node opens (`EpochInfo::supersedes`).
fn opened_from(epochs: &ThingEpochs, secrets: &osis_schema::core_types::Secrets, x: &Tid) -> BTreeSet<osis_crypto::Epoch> {
    let mut out: BTreeSet<osis_crypto::Epoch> = secrets.boxes.keys().filter(|k| k.holder == osis_base::Weak(*x) && k.role == Role::Read).filter_map(|k| osis_keys::aspects::from_schema(&k.epoch).ok()).collect();
    let mut todo: Vec<osis_crypto::Epoch> = out.iter().copied().collect();
    while let Some(e) = todo.pop() {
        for f in epochs.read.get(&e).map(|i| i.supersedes.clone()).unwrap_or_default() {
            if out.insert(f) {
                todo.push(f);
            }
        }
    }
    out
}

impl Engine {
    /// Rotations due before this node next encrypts under `thing`'s secrets (spec/keys.md
    /// §13 Rotation duties), performed now: unit_tids calls it before wrapping, stamping or boxing under the thing
    /// (or eagerly). Returns the commits written and the roles it still may not encrypt under.
    pub fn ensure_rotated(&mut self, thing: &Tid) -> Result<(Done, BTreeSet<Role>)> {
        let a = *thing;
        self.run(|tx| {
            let mut done = Done::default();
            let me = tx.core.tid();
            let still = ensure_rotated(tx, me, a, &mut done)?;
            Ok((done, still))
        })
    }

    /// What `ensure_rotated` would leave blocked of `thing`, changing nothing: the roles, or
    /// `None` when it would write or deliver something. Its transaction always rolls back, so
    /// neither its run nor the transaction's own follow-ups commit anything.
    pub fn rotated_already(&mut self, thing: &Tid) -> Result<Option<BTreeSet<Role>>> {
        const ASKED: &str = "rotated_already rolls back";
        let a = *thing;
        let mut out = None;
        let r = self.run(|tx| {
            let mut done = Done::default();
            let me = tx.core.tid();
            let still = ensure_rotated(tx, me, a, &mut done)?;
            if done.commits.is_empty() {
                out = Some(still);
            }
            Err::<(), _>(Error::Misuse(ASKED))
        });
        match r {
            Ok(()) | Err(Error::Misuse(ASKED)) => Ok(out),
            Err(e) => Err(e),
        }
    }

    /// The things this node holds secrets of: the keys of the role duties (`role_duty_due`),
    /// with `held_things_feed` for those added later.
    pub fn held_things(&self) -> Vec<Tid> {
        self.core.ix.secrets.keys_held().copied().collect()
    }

    /// Whether this node holds secrets of `thing` (`held_things`).
    pub fn held_things_has(&self, thing: &Tid) -> bool {
        self.core.ix.secrets.contains_key(thing)
    }

    /// A cursor over the things whose secrets this node comes to hold from now on.
    pub fn held_things_feed(&self) -> osis_base::memo::Feed<Tid> {
        self.core.ix.secrets.feed()
    }

    /// Whether this node owes a role commit on `thing` now (spec/permissions.md §2.3 Finalize, spec/keys.md §13
    /// Required rotation; spec/keys.md §11 Encrypting under), judged without a transaction
    /// (`owed_below`; debug builds check it against `rotated_already`): `ensure_rotated` would write
    /// something (the finalize of a grant past its `until`, a rotation a departure, a stale or
    /// keyless box or a blocked epoch makes due, on `thing` or a holder below it). Derived
    /// from the state alone, whatever made it due (an own commit, one received, a keyset or
    /// record arriving, a restart), so a follower (sync's `Life`, one `Effects` key per held
    /// thing) runs `ensure_rotated` when it settles true; its reads are stamped, and the memo
    /// clock is read up to the earliest `until` ahead on `thing`, so its passing moves it.
    /// Nothing on a thing that does not exist here (`Core::exists`): a destroyed thing's secrets
    /// are held for its destruction alone and nothing is written on it (spec/history.md §11);
    /// one whose record is not held yet is judged when it arrives.
    pub fn role_duty_due(&mut self, thing: &Tid) -> Result<bool> {
        // a node writes only what it holds (spec/sync-set.md §2 Writing): secrets of a thing it
        // does not hold owe nothing until it does
        if !self.core.ix.secrets.contains_key(thing) || !self.core.exists(thing) || !self.core.ix.closure.holds(thing) {
            return Ok(false);
        }
        self.core.roster_of(thing);
        let a = *thing;
        // the roles at now it reads (`finalizable`, `may_rotate`) hold until the clock reaches the
        // next `until` or role commit on what reaches `a`
        let _horizon = self.core.bound_to_horizon(std::iter::once(a));
        let owed = self.read(|tx| {
            let me = tx.core.tid();
            owed_below(tx, me, a)
        })?;
        // the judgement is what a run would write (its own reads apart)
        #[cfg(debug_assertions)]
        osis_base::costs::paused(|| osis_base::memo::unrecorded(|| self.rotated_already(&a).map(|x| assert_eq!(owed, x.is_none(), "role_duty_due disagrees with ensure_rotated on {a:?}"))))?;
        Ok(owed)
    }

    /// The departures from `thing` its epochs must cover, as this node knows them.
    pub fn departures(&mut self, thing: &Tid) -> Result<Vec<Departure>> {
        let a = *thing;
        self.read(|tx| departures(tx, &a))
    }

    /// Makes `thing` an actor, or no longer one (spec/keys.md §1 Actors): only an actor is
    /// granted a role, and un-making one ends its roles by grants for keys.
    pub fn set_actor(&mut self, thing: &Tid, actor: bool) -> Result<Done> {
        let t = *thing;
        self.run(|tx| {
            let mut done = Done::default();
            set_actor(tx, t, actor, &mut done)?;
            Ok(done)
        })
    }

    /// `upkeep` after a complete pass of `thing`'s units noted now (tests: the pass sync
    /// would note), run whether or not the thing has a unit read here.
    #[doc(hidden)]
    pub fn upkeep_after_pass(&mut self, thing: &Tid) -> Result<Done> {
        let now = self.begin_pass_now();
        if let crate::sync::ThingSync::Read(ids) = self.thing_sync(thing)? {
            for s in ids {
                self.note_complete_pass_now(&s, now)?;
            }
        }
        self.run_upkeep(thing)
    }

    /// `thing`'s upkeep (spec/keys.md §14 Complete pass), once a complete pass of its units began
    /// after every role commit on it received from elsewhere (`note_complete_pass`); nothing
    /// otherwise: its rotations (`upkeep_rotations`), the re-seals of the holders the trigger
    /// names, history adds, the tip add and the snapshots a grant without history owes. Partway
    /// through an input, at its end (`engine::own`).
    pub fn upkeep(&mut self, thing: &Tid) -> Result<Done> {
        if !self.core.complete_pass(thing) {
            return Ok(Done::default());
        }
        // partway through an input it waits for the input's end (`engine::own`)
        if self.partway() {
            self.core.own_owed.upkeep.insert(*thing);
            return Ok(Done::default());
        }
        self.run_upkeep(thing)
    }

    /// `upkeep`'s work, its complete pass found.
    fn run_upkeep(&mut self, thing: &Tid) -> Result<Done> {
        let a = *thing;
        // pending on a fork: this node writes nothing there (spec/validity.md §5.2 Pending)
        if self.core.fork_pending(&a) {
            return Ok(Done::default());
        }
        self.run(|tx| {
            let mut done = Done::default();
            // a node removed from its account writes nothing as it (it may still hold the read
            // secrets through the pass its drop waits for)
            let me = tx.core.tid();
            upkeep_rotations(tx, me, a, &mut done)?;
            let mut due = reseal_candidates(tx, &a)?;
            if !due.is_empty() {
                // the rotations due and the finalizes of ended grants go first where this node can
                // (`reseal_one` would make them before its re-seal): the candidates are read from
                // the state they leave, where a holder a rotation boxed or left out is none (an
                // ended holder is none either way, `ended_holders`)
                let me = tx.core.tid();
                ensure_rotated(tx, me, a, &mut done)?;
                due = reseal_candidates(tx, &a)?;
            }
            for (m, roles) in due {
                done.extend(reseal_one(tx, a, m, &roles, Reseal::Missing)?);
            }
            reseal_asked(tx, a, &mut done)?;
            done.extend(add_history(tx, a)?);
            done.extend(tip_add(tx, a)?);
            // the snapshots a grant without history owes, written at its end
            // (`retention::resnapshots`, spec/keys.md §17, Granted without history)
            floors::owe_state(tx, &a)?;
            Ok(done)
        })
    }

    /// The re-seals stranded reports asked for on `thing` (spec/keys.md §14 Re-seal: an asked one
    /// is answered at once, not at a pass's end), each judged now.
    pub(crate) fn reseal_asked(&mut self, thing: &Tid) -> Result<Done> {
        let a = *thing;
        if self.core.fork_pending(&a) {
            return Ok(Done::default());
        }
        self.run(|tx| {
            let mut done = Done::default();
            reseal_asked(tx, a, &mut done)?;
            Ok(done)
        })
    }

    /// `upkeep_rotations` alone (tests: the rotations without the re-seals and history adds of
    /// `upkeep`).
    #[cfg(test)]
    pub(crate) fn upkeep_rotations(&mut self, thing: &Tid) -> Result<Done> {
        let a = *thing;
        self.run(|tx| {
            let mut done = Done::default();
            // a node removed from its account writes nothing as it (it may still hold the read
            // secrets through the pass its drop waits for)
            let me = tx.core.tid();
            upkeep_rotations(tx, me, a, &mut done)?;
            Ok(done)
        })
    }
}

#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
mod tests_members;
#[cfg(test)]
mod tests_carried;
#[cfg(test)]
mod tests_deep;
#[cfg(test)]
mod tests_departs;
#[cfg(test)]
mod tests_without_history;
#[cfg(test)]
mod tests_property;
#[cfg(test)]
mod tests_reseal;
#[cfg(test)]
mod tests_readers;
#[cfg(test)]
mod tests_planted;
#[cfg(test)]
mod tests_stranded;
#[cfg(test)]
#[cfg(test)]
mod tests_public;
#[cfg(test)]
mod tests_kem;
#[cfg(test)]
mod tests_derived;
#[cfg(test)]
mod tests_left_out;
#[cfg(test)]
mod tests_readable;
#[cfg(test)]
mod tests_forks;
