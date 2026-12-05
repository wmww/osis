//! Rotations (spec/permissions.md §3, spec/crypto.md §4): when one is due (`rotation_due`:
//! departures from the actor not covered, by any current epoch; stale
//! boxes to holders; holders boxed through a keyless grant; an epoch no rotator can
//! re-seal), the cascade
//! (`ensure_rotated`: the holders this node may rotate first, then the actor), making a
//! thing independent, re-seals and history adds. Rotating needs only the role to rotate,
//! never a prior secret: a rotation supersedes every current epoch, held or not, and any holder
//! of a superseded secret adds it to the new epoch's history (`add_history`). Departures from an
//! actor: `departures`; holders (key access, keysets, sealing, staleness): `members`;
//! dropping what this node lost read access to: `lost`.

pub(crate) mod departures;
pub(crate) mod floors;
pub(crate) mod kem;
mod lost;
pub(crate) mod members;

use crate::engine::{Core, Engine, Tx};
use crate::error::{Error, Result};
use crate::flows::{self, Done, put_keysets, put_secrets, secrets_in};
use crate::Mutation;
use osis_base::{Role, Tid};
use osis_keys::{ActorEpochs, Departure, HistoryBoxes, ROLES, Rotation};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub use departures::{departures_with_own, may_rotate};
pub use lost::{Leaving, LostScope, TimedLoss, LOST_HEARD_WAIT_MS};
pub(crate) use lost::{forget_timed, load_kept, without_frozen};
#[cfg(debug_assertions)]
pub(crate) use lost::explain_due;
pub(crate) use departures::{departures, key_role, own_self_removal};
pub(crate) use members::{Boxing, Sealed, grant_keyless, sealed, sealed_granted};
pub(crate) use lost::{boxes_kept, load_lost, may_take_role, role_here, touch_held};

/// How far `blocked_epoch` follows boxes to holders (spec/crypto.md §4, Encrypting under).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Walk {
    /// For encrypting under, sealing a holder at a keyset included: through every holder
    /// actor whose boxes this node holds, roles aside (what a departed party opens does not
    /// depend on who may rotate), a stale box at any epoch walked blocking.
    Encrypt,
    /// For logging role commits and certificates under units (spec/sync-judgement.md §1): through the
    /// holders this node may rotate only, so a node that may not rotate an actor still
    /// logs the keysets and removals that tell that actor's rotators (node-sync's pass).
    Log,
}

/// The roles of `a` that `who` (its node thing, or a link key it signs as) may not encrypt under
/// (spec/crypto.md §4, encrypting under), or log under (`walk`): those whose newest held
/// current epoch is blocked (`blocked_epoch`, with every departure from `a` this node knows), or
/// whose every held current epoch is foreign (blocked by the box that makes it so). A
/// memo (`Core::blocked_roles`): a cascade asks it of every actor it passes, each walk the length
/// of the boxes below it, so asked afresh a chain of n actors costs n² keysets walked per
/// rotation.
pub fn blocked_roles_of(tx: &mut Tx<'_>, who: &Tid, a: &Tid, walk: Walk) -> Result<BTreeSet<Role>> {
    osis_base::memo::Memo::get_in(tx, |tx| &tx.core.blocked_roles, &(*who, *a, walk), |tx| {
        // a memo's frame is bounded by nothing: the roles at now it reads (`may_rotate`, key
        // access) hold until the next `until` or role commit on what reaches `a`, not every tick
        let _horizon = tx.core.bound_to_horizon([*a, *who].into_iter());
        let Some(epochs) = tx.core.epochs(a) else { return Ok(BTreeSet::new()) };
        let deps = departures(tx, a)?;
        let mut out = BTreeSet::new();
        for r in ROLES {
            let re = epochs.role(r);
            let Some((e, _)) = re.newest_held() else {
                if re.current().iter().any(|e| re.is_foreign(e) && re.secret(e).is_some()) {
                    out.insert(r);
                }
                continue;
            };
            if blocked_epoch(tx, who, a, r, &e, &deps, walk)? {
                out.insert(r);
            }
        }
        if derived_write_reaches_outside(tx.core, a) {
            out.insert(Role::Write);
        }
        Ok(out)
    })
}

/// Whether `who` may not encrypt under epoch `e` of role `r` of `a` (spec/crypto.md §4,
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
/// logging only those of actors it may rotate, stale boxes binding only those rotators
/// (`Walk::Log`): a node that may not rotate logs its certificates (and removals) under
/// the actor's units meanwhile, the holders' new `keys.0` among them, which is how the
/// rotators learn of the staleness. Only epochs whose secret this node holds are
/// walked past (it reads that actor's units, so it learns the actor's next keyset and re-seals
/// it), and only other parties' departures count (`others`); an epoch whose secret it lacks is
/// judged by order and its stale boxes alone, its boxes not followed (spec/crypto.md §4).
///
/// A joint box (several keysets) is judged as a whole: blocked by a departure only when every
/// keyset it names is (it opens only for a holder of every one, so for no party, alone or pooled
/// with others, that one of them keeps out), by a stale or keyless box when any is
/// (`joint_blocked`).
///
/// Invariant: a node holding M's secrets that knows a departure from M seals nothing at a keyset
/// of M not covering it (`members::sealed` leaves M out), and writes no box or history entry
/// under an epoch boxing M at such a keyset, at any height above M: the party removed from M
/// opens none of it, M's rotation made or not (model `D0_above`, `D0_readers_out`,
/// `NoLeakAbove`). Walked over the boxes without recursion (chains have no depth bound) but
/// at a joint box, each (actor, epoch) once per walk (boxes may cycle).
pub(crate) fn blocked_epoch(tx: &mut Tx<'_>, who: &Tid, a: &Tid, r: Role, e: &osis_crypto::Epoch, deps: &[Departure], walk: Walk) -> Result<bool> {
    Ok(walk_from(tx, who, a, r, (*a, *e), deps, walk, false, BTreeSet::new(), &mut BTreeSet::new())?.is_some())
}

/// Why `who` may not encrypt under an epoch (`blocking`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Block {
    /// It misses a departure it must cover, here or at a keyset it boxes: the departed party may
    /// open it.
    Departure,
    /// It, or an epoch it boxes, has a stale box, one past key access, or one naming a keyset
    /// the boxing actor records its holder left out at: its rotator re-keys, whoever opens it.
    Box,
}

/// `blocked_epoch`, with why (a box reason where any is found, else a missed departure) and the
/// causes the judgement read (spec/crypto.md §4, Left out): each missed departure's newest grant
/// write a covering epoch must name (`Departure::newest_needed`), each stale box's superseding
/// keyset's rotation commit, each keyless grant's grant write, each counting record's causes, and
/// for a box or rotator departure no grant shows, the rotation commit of each epoch its holder holds
/// (`departures::departure_causes`). The whole walk is judged, so every cause is found: every
/// block has one.
pub(crate) fn blocking(tx: &mut Tx<'_>, who: &Tid, a: &Tid, r: Role, e: &osis_crypto::Epoch, deps: &[Departure], walk: Walk) -> Result<Option<(Block, BTreeSet<osis_base::CommitId>)>> {
    let mut causes = BTreeSet::new();
    Ok(walk_from(tx, who, a, r, (*a, *e), deps, walk, true, BTreeSet::new(), &mut causes)?.map(|b| (b, causes)))
}

/// Whether the keysets `why` judged (`blocking`) block a box naming `n` of them, one or jointly:
/// any by a box reason, or every one by a missed departure. The keysets that leave the holder
/// out, none when the box may be made.
pub(crate) fn joint_blocked(why: BTreeMap<osis_crypto::Epoch, Block>, n: usize) -> BTreeSet<osis_crypto::Epoch> {
    if why.len() == n || why.values().any(|b| *b == Block::Box) { why.into_keys().collect() } else { BTreeSet::new() }
}

/// `blocking` from `root` (an epoch of an actor), past the epochs in `seen`. `full`: the whole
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
        }
        // encrypting under an epoch that boxes, at any depth, a superseded keyset hands the secret
        // to what that keyset's departed party opens; the box and keysets are state, so judged
        // without the epoch's secret; a keyset the actor records its holder left out at alike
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
        // (spec/crypto.md §4 Encrypting under): its boxes are not followed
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
/// (spec/crypto.md §4, Encrypting under): by its history entries where it holds `k`'s secret
/// established; else by order: an epoch covers no departure ordered after its minting rotation
/// (its rotator held none of them), read from the earliest held valid body of the keyset
/// (`HeldKeyset::since`). A departure no keyset of `x` held is known to cover leaves `x` out
/// until one is (a stranded report carries it, spec/permissions.md §4).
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
/// encrypting (spec/crypto.md §4, Encrypting under). Counted, a node removed from holder M
/// before M's new keyset reached it left M out of what it rotated and, gone from M, could never
/// re-seal it. Also less a departure made by this node's own self-removal of another holder (an
/// actor it administers, a link key) while sync waits on it (`held_wait`, spec/crypto.md §4
/// Exception): the self-removal carries no rotation, so counted it would keep the node from
/// logging that very commit, and the wait it is held for would end with no peer told.
///
/// The self-removal exception holds only for a node that may not rotate the role (`r`; `None`:
/// every role the departure concerns): one that may rotates first, and logs its leave under the
/// new epoch, so what it writes after the leave is never sealed to the party that left
/// (spec/crypto.md §4 Exception; roles-model `leave`, control `-rotating`).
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
    /// Only what encrypting under the actor waits for (`ensure_rotated`).
    Encrypt,
    /// Also withdraws and the like, at the end of a complete pass of this actor's units
    /// (`pass_end_rotations`), for it and the holders below it.
    PassEnd(Tid),
}

/// The roles of `a` that `who` may rotate, but `kept` (`Keep`), whose rotation is due
/// (spec/crypto.md §4, encrypting under): blocked (`blocked_roles_of`), or some current epoch,
/// not only the newest, does not cover a known departure (one whose secret this node lacks
/// judged by order, `uncovered`), or some current epoch, held or not, has a stale box (rule 2)
/// or a box to an actor whose grant is keyless (the knowing re-key, rule 4), or is orphaned
/// (`orphaned`); one due only
/// for current epochs whose secret this node lacks, where its new epoch boxes a rotator
/// (`boxes_rotator`). With `Due::PassEnd` also when an unsuperseded epoch is not current here
/// and `who` withdraws it, when a current read epoch's floor is below a holder's
/// (`floors::low_floor_due`), or when the pass's actor leaves holder `a` out at a current
/// keyset of `a` (`members::rekey_due`), or when a current keyset lacks a KEM key the rule gives
/// (`kem::due`). A fork alone is due nothing else: it stands until the role next
/// rotates (spec/crypto.md §4). No secret of the role is needed; the commit must be
/// `wrappable`, else the rotation waits for a re-seal. A memo (`Core::rotations_due`): every
/// cascade (`rotate_below`) asks it of each actor below the one it enters, so a chain of n
/// actors made independent one by one would judge n² of them afresh.
fn rotation_due(tx: &mut Tx<'_>, who: &Tid, a: &Tid, mode: Due, kept: &BTreeSet<Role>) -> Result<BTreeSet<Role>> {
    osis_base::memo::Memo::get_in(tx, |tx| &tx.core.rotations_due, &(*who, *a, mode, kept.clone()), |tx| rotation_due_now(tx, who, a, mode, kept))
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
    // role, spec/crypto.md §4 Covers): not current, and nothing covers it; the role rotates
    // random (May derive)
    let lapsed = |r: Role| !epochs.role(r).lapsed().is_empty();
    let roles: Vec<Role> = ROLES.into_iter().filter(|r| may.contains(r) && !kept.contains(r) && (!epochs.role(*r).current().is_empty() || lapsed(*r))).collect();
    for r in roles {
        let held = tx.core.names_held(a);
        let mut due = blocked.contains(&r) || lapsed(r);
        // any current epoch, not only the newest, missing a known departure: a fork made unaware
        // of it stays current otherwise and may win the (n, nonce) order, and a holder
        // anchored on it never moves to the knowing one. One whose secret this node lacks is
        // judged by order (`uncovered`): ordered after the departure, its rotator may have known
        // it, and the rotators boxed at it judge it. A rotation due only for current epochs whose
        // secret this node lacks (so judged, or orphaned: no re-sealer) is made where its new
        // epoch reaches a rotator (`boxes_rotator`)
        // a foreign epoch makes none of these due (spec/crypto.md §4 Holders, Foreign: it
        // rests on what this node's side does not apply; blocked by its own box, nobody here
        // encrypts under it): else each side of a fork on a holder rotates for the other's
        // epoch in turn, for good (ForkRot `FR_m_now`)
        let current: Vec<(osis_crypto::Epoch, Option<bool>)> = epochs.role(r).current().into_iter().filter(|e| !epochs.role(r).is_foreign(e)).map(|e| (e, epochs.role(r).secret(&e).map(|_| !osis_keys::uncovered(&epochs, r, &e, &deps, &held).is_empty()))).collect();
        let mut unread = false;
        for (e, uncovered_held) in current {
            due = due || members::keyless_at(tx, a, r, &e)?.is_some() || members::box_blocked(tx, a, r, &e)?.is_some();
            match uncovered_held {
                Some(u) => due = due || u,
                None => unread = unread || uncovered(tx, a, r, &e, &deps)? || orphaned(tx, a, r, &e)?,
            }
        }
        due = due || unread && boxes_rotator(tx, who, a, r)?;
        // a derived epoch this node wrote under, current until a rotation carries it
        // withdraw: an unsuperseded epoch whose names this node does not meet, by its rotator,
        // or by any node that may rotate when its rotator may not (or is unknown: a snapshot's
        // epoch); withdraws by several fork, which stands
        let current = epochs.role(r).current();
        due = due || matches!(mode, Due::PassEnd(_)) && epochs.role(r).unsuperseded().iter().any(|e| !current.contains(e) && epoch_rotator(tx.core, who, a, r, e).is_none_or(|m| m.me || !m.may_rotate));
        // a current read epoch a holder's floor bars it from (spec/crypto.md §4, Floors)
        due = due || matches!(mode, Due::PassEnd(_)) && r == Role::Read && floors::low_floor_due(tx, who, a)?;
        // a current keyset of `a` lacks a KEM key the rule now gives (spec/crypto.md §3, KEM key
        // due): it came to hold a role or a signal after the keyset was written, and a
        // granter that sealed to an older keyset of it finds that one stale; nothing else ever
        // rotates it (KemKeys.tla `KK_written`)
        due = due || matches!(mode, Due::PassEnd(_)) && kem::due(tx, a, r)?;
        // the pass's actor leaves `a` out at a current keyset of `a` (spec/crypto.md §4, Re-key)
        if let Due::PassEnd(p) = mode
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
/// (spec/crypto.md §4): it boxes no holder of `a` that may rotate `r`, so no node
/// can re-seal a holder it leaves out (a re-seal needs both). Judged from the state.
fn orphaned(tx: &mut Tx<'_>, a: &Tid, r: Role, e: &osis_crypto::Epoch) -> Result<bool> {
    let secrets = secrets_in(tx, a)?;
    let boxed = secrets.boxes.keys().filter(|k| k.role == r && osis_keys::aspects::from_schema(&k.epoch).is_ok_and(|x| x == *e));
    Ok(!boxed.into_iter().any(|k| may_rotate(tx.core, &k.holder.0, a).contains(&r)))
}

/// Whether a rotation of `a` by `who` would box a holder that may rotate `r` at `r`, so that
/// that rotator reads its new epoch (spec/crypto.md §4, Encrypting under). A rotation due only
/// for current epochs whose secret this node lacks (ordered before a departure, or orphaned) is
/// made only then: else its epoch is one every other rotator lacks alike, which rotates again,
/// for good (a rotator holding `r` only through a holder with no keyset to seal to, which
/// every rotation leaves out).
fn boxes_rotator(tx: &mut Tx<'_>, who: &Tid, a: &Tid, r: Role) -> Result<bool> {
    let boxing = recipients(tx, who, a, &[])?;
    Ok(boxing.holders.iter().any(|h| h.role >= r && may_rotate(tx.core, &h.holder, a).contains(&r)))
}

/// Whether a rotation of `roles` can be wrapped (spec/crypto.md §5): rotating read, its commit
/// wraps under the newest established read secret held (current or not); otherwise under the
/// newest current read secret held, as any commit. A node holding neither is stranded
/// (spec/permissions.md §4): it waits for a re-seal.
fn wrappable(epochs: &ActorEpochs, roles: &BTreeSet<Role>) -> bool {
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
/// author of its rotation commit (`epoch_intro`); unknown without one (a snapshot's epoch). It
/// may rotate (`may_rotate`: over grants with key access): a rotator
/// whose role runs through a keyless grant makes no valid rotation. `me` is this node, not its
/// account: nodes of one account share an author, and two of them withdrawing alike would fork.
fn epoch_rotator(core: &Core, who: &Tid, a: &Tid, r: Role, e: &osis_crypto::Epoch) -> Option<Rotator> {
    let (_, c) = core.ix.epoch_intro.get(&(*a, r, *e))?;
    let m = core.ix.commits.get(c)?;
    let author = m.view.signer;
    Some(Rotator { me: author == *who && m.origin == crate::events::Origin::Local, may_rotate: may_rotate(core, &author, a).contains(&r) })
}

/// Current holders of `a` for keys (`Core::key_holders`) as a rotation by `who` boxes them
/// (`members::sealed`); each of `skip` gets its new role or is left out (departing holders).
/// Holders boxed nothing (keys unknown, no keyset to seal to or encrypt under, no key access) are left out:
/// re-sealed later where the re-seal trigger finds them; what the rotation records of the holder
/// actors so left out (`members::left_out`) goes with it.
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

/// What the commit carrying a rotation of an actor departs from it (`rotation_into`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Departs {
    No,
    /// A holder's departure (a removal's or finalize's rotation): its names mark it.
    Holder,
    /// One that also lowers a writer or admin (an explicit lowering from write or above): its
    /// keysets carry their own commit too (spec/crypto.md §4, Carried lowerings).
    Lowering,
}

/// The rotation of `roles` of `a` (boxes and left-out records from `recipients`), written into `m`, its
/// history boxes carrying the secrets this node holds and the names of the departures from `a`
/// it holds (`departures::names`), its keysets the lowerings it holds in effect on `a`
/// (`departures::carried`). `held` is this node's view (derived epochs for the switch to secrets
/// of its own). `departs`: what the same commit departs from `a` (a removal's rotation): its
/// names mark it by `ts`, signer and blind, and the commit covers that departure itself
/// (spec/crypto.md §4, covers).
pub(crate) fn rotation_into(tx: &mut Tx<'_>, m: &mut Mutation, a: Tid, roles: &BTreeSet<Role>, held: &ActorEpochs, boxing: &Boxing, departs: Departs) -> Result<Rotation> {
    cut_into(tx, m, a, roles, held, boxing, departs, false, None)
}

/// `rotation_into`; `cut`: a grant without history's rotation (spec/crypto.md §4, Floors): its
/// read history box carries no earlier secret and its floor is its own n. `seed`: a link key's
/// minting, its secrets the seed's (spec/crypto.md §3).
#[allow(clippy::too_many_arguments)]
pub(crate) fn cut_into(tx: &mut Tx<'_>, m: &mut Mutation, a: Tid, roles: &BTreeSet<Role>, held: &ActorEpochs, boxing: &Boxing, departs: Departs, cut: bool, seed: Option<&osis_crypto::Secret32>) -> Result<Rotation> {
    let secrets = secrets_in(tx, &a)?;
    let own = if departs != Departs::No {
        let ts = *m.ts.get_or_insert_with(|| tx.core.hlc.next());
        let blind = *m.blind.get_or_insert_with(|| crate::engine::write::draw_blind(&mut *tx.rng));
        let author = match m.signer {
            Some(s) => s,
            None => tx.core.tid(),
        };
        Some(osis_keys::Own { ts: ts.to_u64(), author, blind })
    } else {
        None
    };
    let names = departures::names(tx.core, &a, own);
    let carried = osis_keys::Carried { lowerings: departures::carried(tx.core, &a), lowers: departs == Departs::Lowering };
    let bare = kem::bare(tx, &a, roles)?;
    let derive = match cut || seed.is_some() {
        true => osis_keys::Derive::default(),
        false => derive_from(tx, &a, roles)?,
    };
    let rot = osis_keys::rotate_leaving_out(&a, roles, held, &secrets, &boxing.holders, &boxing.left_out, &carried, &bare, &derive, &names, cut, seed, &mut *tx.rng)?;
    put_secrets(m, a, &rot.secrets, false)?;
    flows::unseal(tx, m, a, roles)?;
    put_keysets(m, a, &rot.keys)?;
    // the new derived epochs: their named epochs of the mint admin, and a sync one's step key,
    // for the holders outside the mint admin it boxes
    let new: BTreeMap<Role, (osis_crypto::Epoch, osis_keys::Derivation)> = roles
        .iter()
        .filter_map(|r| {
            let salt = rot.keys.keysets.get(r).and_then(|ks| ks.salt)?;
            let (base, _) = derive.roles.get(r)?;
            Some((*r, (rot.role(*r)?.epoch, osis_keys::Derivation { base: *base, salt })))
        })
        .collect();
    flows::put_steps(tx, m, a, &rot.secrets, new.get(&Role::Sync).copied())?;
    flows::put_named(tx, m, a, &rot.secrets, &new)?;
    Ok(rot)
}

/// The roles of `roles` a rotation of `a` makes derived, each from the mint admin's epoch it
/// derives from (spec/crypto.md §4 Derived epochs, May derive): `a` is no actor and is not
/// keyed at the role (its current keyset of it carries no KEM key), its record grant stands at
/// the role, this node holds an established current epoch of the mint admin's role not blocked
/// at it, and, at write, `a` has no holder for keys outside the mint admin, at admin no admin
/// outside it (so a derived write or admin epoch never reaches a holder whose node could recover
/// the mint admin's scalar from it). Never in a transaction marking `a` random (`Tx::random`).
pub(crate) fn derive_from(tx: &mut Tx<'_>, a: &Tid, roles: &BTreeSet<Role>) -> Result<osis_keys::Derive> {
    let mut out = osis_keys::Derive::default();
    let Some(m) = tx.core.mint_admin(a) else { return Ok(out) };
    if tx.random.contains(a) || tx.core.is_actor(a) {
        return Ok(out);
    }
    let Some(base) = tx.core.epochs(&m) else { return Ok(out) };
    let keys = Core::keys_in(tx, a)?;
    let outside: Vec<Role> = tx.core.key_holders(a).into_iter().filter(|(h, _)| *h != m).map(|(_, r)| r).collect();
    let me = tx.core.tid();
    let blocked = blocked_roles(tx, &me, &m)?;
    out.mint_admin = Some(m);
    for r in roles.iter().copied() {
        let keyed = keys.as_ref().and_then(|k| osis_keys::aspects::keyset_of(k, r)).is_some_and(|ks| ks.kem_key.is_some());
        let reaches_outside = match r {
            Role::Write => !outside.is_empty(),
            Role::Admin => outside.contains(&Role::Admin),
            _ => false,
        };
        if keyed || reaches_outside || blocked.contains(&r) || !tx.core.record_grant_gives(a, r) {
            continue;
        }
        let re = base.role(r);
        let held = re.current().into_iter().filter(|e| re.is_established(e) && !re.is_foreign(e)).filter_map(|e| Some((e, re.secret(&e)?.secret().clone())));
        if let Some(pick) = held.max_by_key(|(e, _)| (re.order(e), *e)) {
            out.roles.insert(r, pick);
        }
    }
    Ok(out)
}

/// Whether `a`'s current write epochs include a derived one while `a` has a holder for keys at
/// sync or above outside its mint admin (spec/crypto.md §4 Derived epochs, Boxed): blocked, so a
/// writer rotates write random before it next stamps.
pub(crate) fn derived_write_reaches_outside(core: &Core, a: &Tid) -> bool {
    let Some(m) = core.mint_admin(a) else { return false };
    let Some(e) = core.epochs(a) else { return false };
    let w = e.role(Role::Write);
    w.current().iter().any(|x| w.provenance(x) == Some(osis_keys::Provenance::Derived)) && core.key_holders(a).iter().any(|(h, _)| *h != m)
}

/// Records a rotation this node made (spec/crypto.md §4: its own epochs are established).
pub(crate) fn record(tx: &mut Tx<'_>, a: Tid, rot: &Rotation) -> Result<()> {
    tx.core.touch();
    // a dependent thing's: derived from its mint admin, with what an invalid rotation gave it for reading
    let base = tx.core.epochs(&a).map(Arc::unwrap_or_clone).or_else(|| tx.core.ix.secrets.get(&a).cloned()).unwrap_or_default();
    tx.core.ix.secrets.insert(a, base.into_record());
    let e = tx.core.ix.secrets.entry_or_default(a);
    rot.record(e);
    // the history boxes the new secrets open (spec/crypto.md §4), as a rebuild reads them
    crate::apply::observe_state(tx, &a, &flows::ak("secrets.0")?)?;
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
    let held = tx.core.epochs(&a).ok_or(Error::Misuse("no secrets held for the actor"))?;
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

/// Things whose units must learn a rotated actor's new `keys.0`: what it is a holder of and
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
/// encrypts under its secrets (spec/permissions.md §3): first, depth-first, those of the holder
/// actors of `a` with key access that `who` may rotate (boxing `a` to one is encrypting under
/// its epoch, so its rotation due goes first and `a`'s boxes then name its new keyset), each
/// once, then `a`'s (`rotation_due`). Each of those actors first gets the finalize `who` may
/// write of its grants past their `until` (`finalize_due`). Then, for each actor rotated, the
/// same for the actors it is a holder of, upward (`rotate_above`). Returns the roles of `a`
/// still blocked: it must not encrypt under them.
pub(crate) fn ensure_rotated(tx: &mut Tx<'_>, who: Tid, a: Tid, done: &mut Done) -> Result<BTreeSet<Role>> {
    ensure_rotated_but(tx, who, a, &[], &BTreeSet::new(), done)
}

/// What the cascade before a commit leaves alone on the actor `on` the commit writes, wherever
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
    let Some(a) = secret_actor_up(tx.core, &a) else { return Ok(BTreeSet::new()) };
    if who == tx.core.tid() {
        for (m, roles) in rebox_due(tx, &a)? {
            reseal_write(tx, a, m, &roles, Reseal::Missing, false, done)?;
        }
    }
    blocked_roles(tx, &who, &a)
}

/// After `who` rotated each of `rotated`: the rotations due (`rotate_below`) on the actors they
/// are holders of (`above`) that `who` may rotate, upward, each once. A rotation of M makes the
/// boxes to M at its old keyset stale; answered by M's rotator at once, no other rotator above M
/// meets them and answers with a fork of its own. On `keep.on`, what `keep` says.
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

/// `a` where its record or secrets are held: every thing has epochs of its own.
fn secret_actor_up(core: &Core, a: &Tid) -> Option<Tid> {
    core.secret_actor(a)
}

/// The rotations due on `a` and the holders below it (`ensure_rotated`, the downward
/// cascade): the actors rotated. On `keep.on`, what `keep` says.
fn rotate_below(tx: &mut Tx<'_>, who: Tid, a: Tid, keep: Option<Keep<'_>>, mode: Due, done: &mut Done) -> Result<Vec<Tid>> {
    let mut rotated = Vec::new();
    let Some(a) = secret_actor_up(tx.core, &a) else { return Ok(rotated) };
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
/// without writing: some actor the downward cascade enters (`rotate_below`) has a finalize due
/// or a rotation due. Its first write is one of those, so the state up to it is the state judged
/// here; the upward cascade (`rotate_above`) follows only a rotation below.
fn owed_below(tx: &mut Tx<'_>, who: Tid, a: Tid) -> Result<bool> {
    let Some(a) = secret_actor_up(tx.core, &a) else { return Ok(false) };
    if who == tx.core.tid() && !rebox_due(tx, &a)?.is_empty() {
        return Ok(true);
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

/// The rotations nothing waits for, on `a` and the holders below it (`rotate_below`) by
/// `who`, with the other rotations due there: withdraws of unsuperseded epochs not current here.
/// Decided at the end of a complete pass of `a`'s units (`Engine::pass_end`), as re-seals and
/// history adds are, never by `ensure_rotated`: no epoch they supersede is one this node would
/// encrypt under while it misses a departure.
fn pass_end_rotations(tx: &mut Tx<'_>, who: Tid, a: Tid, done: &mut Done) -> Result<()> {
    let Some(a) = secret_actor_up(tx.core, &a) else { return Ok(()) };
    let rotated = rotate_below(tx, who, a, None, Due::PassEnd(a), done)?;
    rotate_above(tx, who, rotated, None, done)
}

/// The finalize `who` may write of the grants on `a` past their `until` by this node's clock
/// (spec/permissions.md §2, `flows::grants::finalizable`), written now: a node with write on `a`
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

/// Keys `t`'s mint admin M at `roles` (spec/crypto.md §4 Derived epochs, Keyed mint admin): each
/// of them whose current keyset carries no KEM key, or that has no keyset (nothing rotated it),
/// rotated by `who`, random, publishing KEM keys, before any commit of `t` sealing to M there.
pub(crate) fn key_mint_admin(tx: &mut Tx<'_>, who: Tid, t: Tid, roles: &BTreeSet<Role>, done: &mut Done) -> Result<()> {
    let Some(m) = tx.core.mint_admin(&t) else { return Ok(()) };
    if tx.core.is_actor(&m) {
        return Ok(());
    }
    let unkeyed: BTreeSet<Role> = {
        let keys = Core::keys_in(tx, &m)?;
        let may = may_rotate(tx.core, &who, &m);
        roles.iter().copied().filter(|r| may.contains(r) && !keys.as_ref().and_then(|k| osis_keys::aspects::keyset_of(k, *r)).is_some_and(|ks| ks.kem_key.is_some())).collect()
    };
    if !unkeyed.is_empty() {
        tx.random.push(m);
        tx.publishing.push(m);
        rotate_roles(tx, who, m, &unkeyed, done)?;
    }
    Ok(())
}

/// Makes `t` an actor, or no longer one (`actor`; spec/crypto.md §3 Actors, spec/permissions.md
/// §3): an admin's rotation of all four roles, random, its keysets publishing KEM keys where it
/// becomes one, its `keys.0` writing the mark. Nothing when the mark is already so.
pub(crate) fn set_actor(tx: &mut Tx<'_>, t: Tid, actor: bool, done: &mut Done) -> Result<()> {
    if tx.core.created(&t).is_none() {
        return Err(Error::UnknownThing(t));
    }
    if tx.core.created(&t).is_some_and(|r| r.key().is_some()) {
        return Err(Error::Misuse("a thing minted with a key is an actor from its minting"));
    }
    if tx.core.is_actor(&t) == actor {
        return Ok(());
    }
    let (c, rot) = actor_rot(tx, t, None, None, Some(actor), done)?;
    recorded(tx, t, c, &rot, done)
}

/// Mints the thing of `rec` an actor (spec/permissions.md §3): its record goes in the rotation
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
    let signer = if rec.key().is_some() { t } else { tx.core.tid() };
    crate::engine::write::check_authority(tx.core, signer, &|x| creates.get(x), &t, osis_commit::retention::CREATED, tx.core.hlc.peek())?;
    let (c, rot) = actor_rot(tx, t, Some(rec), seed, Some(true), done)?;
    recorded(tx, t, c, &rot, done)?;
    Ok(t)
}

/// `set_actor` and `mint_actor` up to the commit, not yet recorded: the commit and the rotation.
/// `rec`: the record of a new `t`, held from here and carried by the rotation commit; `seed`: a
/// new link key's.
fn actor_rot(tx: &mut Tx<'_>, t: Tid, rec: Option<osis_base::CreationRecord>, seed: Option<&osis_crypto::Secret32>, actor: Option<bool>, done: &mut Done) -> Result<(Option<osis_base::CommitId>, Rotation)> {
    if let Some(r) = &rec {
        crate::apply::atomic::learn_record(tx, r.clone())?;
    }
    // a thing minted with a key: its minting is its rotation from none, signed by the key as it
    // (spec/permissions.md §3); it has no mint admin, nothing it derives from, nothing due
    let key = rec.as_ref().and_then(osis_base::CreationRecord::key).is_some();
    let who = if key { t } else { tx.core.tid() };
    if !key && tx.core.role_now(&who, &t) != Some(Role::Admin) {
        return Err(Error::Permission { tid: t, needs: Role::Admin });
    }
    // its keysets carry KEM keys from here (spec/crypto.md §3 Published KEM keys)
    if actor == Some(true) {
        tx.publishing.push(t);
    }
    // random: an actor's epochs publish KEM keys; a unit's steps take a random sync epoch's
    // claim epoch
    tx.random.push(t);
    let held = match key {
        true => Arc::new(ActorEpochs::default()),
        false => {
            ensure_rotated(tx, who, t, done)?;
            tx.core.epochs(&t).ok_or(Error::Misuse("no secrets held for the thing"))?
        }
    };
    // a holder whose grant this node may finalize is boxed nothing (spec/permissions.md §2), as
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
    let rot = cut_into(tx, &mut m, t, &ROLES.into_iter().collect(), &held, &holders, Departs::No, false, seed)?;
    if let Some(a) = actor.filter(|_| !key) {
        m.op(t, &osis_schema::core_types::KEYS, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Field(ACTOR)], op: osis_crdt::Op::Set(osis_base::Value::Bool(a)) })?;
    }
    if key {
        m.minted.insert(t, rot.preview(&held)?);
    }
    let c = Engine::commit_tx(tx, m)?;
    Ok((c, rot))
}

/// `keys.0`'s `actor` field (spec/wire.md §7).
const ACTOR: u64 = 11;

/// The re-seal trigger for `a` (spec/permissions.md §3): current holders for keys lacking a box
/// at a current epoch of a role this node may rotate, as `members::sealed` boxes them (none for
/// an actor without key access or one Seal leaves out, until a keyset exists).
///
/// Invariant: once re-seals and history adds settle (every node holding the same commits finds
/// no holder to re-seal and no history to add), every node counts the same current epochs of
/// each role, since what a rotation supersedes is read from its commit alone (its keyset's list,
/// `osis_keys::SecretsWrite::rotation_commit`, and its history box); every holder of a role
/// holds every current epoch of it that a node that may rotate the role holds, since a holder
/// lacking one lacks its box there (one box per (holder, role, epoch)), and such a node holding
/// it re-seals; and every holder of a current epoch holds every earlier established secret any
/// holder of that epoch holds (`add_history`: a current epoch only non-rotators hold is superseded
/// by the next rotation and its secret added by them). `tests_property::rotation_holds_*` checks it.
/// A memo (`Core::reseal_scans`).
pub(crate) fn reseal_candidates(tx: &mut Tx<'_>, a: &Tid) -> Result<Vec<(Tid, BTreeSet<Role>)>> {
    osis_base::memo::Memo::get_in(tx, |tx| &tx.core.reseal_scans, a, |tx| reseal_scan(tx, a))
}

fn reseal_scan(tx: &mut Tx<'_>, a: &Tid) -> Result<Vec<(Tid, BTreeSet<Role>)>> {
    // the roles at now it reads (`may_rotate`, `ended_holders`) hold until the clock reaches the
    // next `until` or role commit in `a`'s component, which holds its holders
    let _horizon = tx.core.bound_to_horizon(std::iter::once(*a));
    let me = tx.core.tid();
    let may = may_rotate(tx.core, &me, a);
    if may.is_empty() {
        return Ok(Vec::new());
    }
    let Some(epochs) = tx.core.epochs(a) else { return Ok(Vec::new()) };
    let secrets = secrets_in(tx, a)?;
    let holders: Vec<osis_keys::Holder> = tx.core.key_holders(a).into_iter().map(|(holder, role)| osis_keys::Holder { holder, role }).collect();
    let due = osis_keys::reseal_needed(a, &secrets, &epochs, &holders);
    let ended = ended_holders(tx.core, &me, a);
    let mut out = Vec::new();
    for (m, roles) in due.into_iter().filter(|(m, _)| !ended.contains(m)) {
        // Fixpoint (the re-seal is written on every pass otherwise): a re-seal is made only
        // when it adds a box the trigger asks for, each at its own key: so only by a node
        // holding the secret of an epoch the holder lacks a box at (`box_holder` boxes just
        // those held; a node may lack a fork's). Every re-seal adds a box until the forks end,
        // so the trigger settles.
        // and only at an epoch the holder's floor allows (spec/crypto.md §4, the boxing rule)
        // and none at a derived epoch to the mint admin, whose holders derive it (spec/crypto.md
        // §4 Derived epochs, Boxed)
        let floor = floors::holder_floor(tx.core, a, &m);
        let derives = tx.core.mint_admin(a) == Some(m);
        let mut keep: BTreeSet<Role> = roles.into_iter().filter(|r| may.contains(r) && osis_keys::reseal_missing(a, &secrets, &epochs, &m, *r).iter().any(|e| epochs.role(*r).secret(e).is_some() && epochs.role(*r).allows(e, floor) && osis_keys::boxed_to(&epochs, *r, e, derives))).collect();
        let Some(role) = holders.iter().find(|h| h.holder == m).map(|h| h.role) else { continue };
        if keep.is_empty() {
            continue;
        }
        // as `reseal_one` boxes it: a holder left out of a role is left out of the roles above
        let Sealed::Boxed(rc) = members::sealed(tx, &me, a, &m, role)? else { continue };
        keep.retain(|r| *r <= rc.role);
        if !keep.is_empty() {
            out.push((m, keep));
        }
    }
    Ok(out)
}

/// The re-boxes due before this node encrypts under `a` (spec/crypto.md §4 Re-box): each holder
/// outside the mint admin the re-seal trigger names (`reseal_candidates`) at a role where it
/// lacks a box at a current derived epoch this node holds, as after a rotation of the mint admin
/// moved it. Re-sealed before the write, so its log carries the re-box first: a node holding the
/// thing only moves its head by it before it takes the write (model depcarry `ReboxFirst`).
fn rebox_due(tx: &mut Tx<'_>, a: &Tid) -> Result<Vec<(Tid, BTreeSet<Role>)>> {
    let Some(mint) = tx.core.mint_admin(a) else { return Ok(Vec::new()) };
    let Some(epochs) = tx.core.epochs(a) else { return Ok(Vec::new()) };
    let derived = |r: Role| epochs.role(r).current().into_iter().filter(|e| epochs.role(r).get(e).is_some_and(osis_keys::EpochInfo::is_derived)).collect::<BTreeSet<_>>();
    if osis_keys::ROLES.iter().all(|r| derived(*r).is_empty()) {
        return Ok(Vec::new());
    }
    let secrets = secrets_in(tx, a)?;
    let mut out = Vec::new();
    for (m, roles) in reseal_candidates(tx, a)? {
        if m == mint {
            continue;
        }
        let roles: BTreeSet<Role> = roles.into_iter().filter(|r| osis_keys::reseal_missing(a, &secrets, &epochs, &m, *r).iter().any(|e| derived(*r).contains(e) && epochs.role(*r).secret(e).is_some())).collect();
        if !roles.is_empty() {
            out.push((m, roles));
        }
    }
    Ok(out)
}

/// The holders of `a` whose grant `who` may finalize (`flows::grants::finalizable`: past its
/// `until` by this node's clock): their departure is due here, so no grant or re-seal by `who`
/// boxes them, whether or not the finalize can be written yet (spec/permissions.md §2).
fn ended_holders(core: &Core, who: &Tid, a: &Tid) -> BTreeSet<Tid> {
    flows::grants::finalizable(core, who, a).into_iter().map(|x| x.0).collect()
}

/// Which boxes a re-seal writes (`reseal_one`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reseal {
    /// The trigger's (`pass_end`): at the current epochs the holder has no box at, whose
    /// secret this node holds; it replaces no box (`osis_keys::reseal_holder`).
    Missing,
    /// A stranded report's ask (spec/permissions.md §3, §4): at every current epoch held,
    /// replacing the holder's boxes there, written only when a box differs from the one Seal
    /// gives now or is missing, so asking again changes nothing once met.
    Asked,
}

/// A re-seal of `holder` for `roles` of `a` (spec/permissions.md §3): its boxes at the current
/// epochs `which` names, with history boxes, placed under the actor's units like any role commit (later removals reset its box entries: every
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
    // holder), not under the epoch it carries (spec/crypto.md §4, Encrypting under), so
    // nobody new reads under a blocked epoch
    let me = tx.core.tid();
    let before = done.commits.len();
    ensure_rotated(tx, me, a, done)?;
    // a rotation just made boxed the holder at the new epoch already
    let rotated = done.commits.len() > before;
    reseal_write(tx, a, holder, roles, which, rotated, done)
}

/// `reseal_one_into` past its rotations (`rotated`: whether it made one).
fn reseal_write(tx: &mut Tx<'_>, a: Tid, holder: Tid, roles: &BTreeSet<Role>, which: Reseal, rotated: bool, done: &mut Done) -> Result<()> {
    let me = tx.core.tid();
    let epochs = tx.core.epochs(&a).ok_or(Error::Misuse("no secrets held for the actor"))?;
    let secrets = secrets_in(tx, &a)?;
    let role = tx.core.key_holders(&a).into_iter().find(|(m, _)| *m == holder).map(|x| x.1).ok_or(Error::Misuse("not a current holder"))?;
    if ended_holders(tx.core, &me, &a).contains(&holder) {
        return Err(Error::Misuse("the holder's grant has ended: it is finalized, not re-sealed"));
    }
    let rcpt = match members::sealed(tx, &me, &a, &holder, role)? {
        Sealed::Boxed(r) => r,
        Sealed::Out => return Err(Error::Misuse("the holder has no key access or no keyset this node may seal it to")),
    };
    let boxed = |r: Role, e: &osis_crypto::Epoch| epochs.role(r).secret(e).is_some() && osis_keys::boxed_to(&epochs, r, e, rcpt.derives);
    let missing = |r: Role| osis_keys::reseal_missing(&a, &secrets, &epochs, &holder, r).iter().any(|e| boxed(r, e));
    let held = |r: Role| epochs.role(r).current().iter().any(|e| boxed(r, e));
    let roles: BTreeSet<Role> = roles
        .iter()
        .copied()
        .filter(|r| *r <= rcpt.role)
        .filter(|r| match which {
            Reseal::Missing => missing(*r),
            Reseal::Asked => held(*r) && (!rotated || missing(*r)),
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
    // asked: nothing to write when every box is there at the keysets Seal gives now
    if which == Reseal::Asked
        && let Some(w) = &w
        && w.boxes.iter().all(|(k, b)| secrets.boxes.get(k).is_some_and(|x| osis_keys::box_keysets(x) == osis_keys::box_keysets(b)))
    {
        return Ok(());
    }
    let Some(w) = w else {
        return Err(Error::Misuse("the holder's keyset is unknown"));
    };
    let mut m = Mutation::new();
    put_secrets(&mut m, a, &w, false)?;
    flows::put_steps(tx, &mut m, a, &w, None)?;
    flows::put_named(tx, &mut m, a, &w, &BTreeMap::new())?;
    done.add(Engine::commit_tx(tx, m)?);
    Ok(())
}

/// The history boxes `who` writes for `a`'s current epochs (`osis_keys::history_boxes`): what the
/// live entries list, every earlier superseded established secret held, the names of a met
/// entry. At an epoch blocked for `who` (`blocked_epoch`) only what the live entries list: a
/// history entry is encrypted under its epoch (spec/crypto.md §4, Encrypting under), and a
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

/// The history add for `a` (spec/crypto.md §4, History box): for each current epoch whose
/// secret this node holds established and may encrypt under (`history_boxes`), an entry carrying
/// every earlier superseded established secret it holds when one is not listed, put beside the
/// entries there, by any holder of the epoch's role now (a reader too: a secret once shared cannot be un-shared, and
/// every holder of the epoch reads its history). Placed under `a`'s units like any role commit;
/// nothing when every secret held is listed.
pub(crate) fn add_history(tx: &mut Tx<'_>, a: Tid) -> Result<Done> {
    let mut done = Done::default();
    let Some(epochs) = tx.core.epochs(&a) else { return Ok(done) };
    let me = tx.core.tid();
    let Some(role) = tx.core.role_now(&me, &a) else { return Ok(done) };
    // only at roles held: an add needs the role its keys name (a holder lowered still holds
    // the higher role's secrets, and its own departure does not block it)
    let mut hist = history_boxes(tx, &me, &a)?;
    hist.retain(|(r, _), _| *r <= role);
    // a derived epoch's history only for the holders outside the mint admin boxed there: those
    // through it derive the earlier epochs (spec/crypto.md §4 History box)
    let secrets = secrets_in(tx, &a)?;
    hist.retain(|(r, e), _| !epochs.role(*r).get(e).is_some_and(osis_keys::EpochInfo::is_derived) || secrets.boxes.keys().any(|k| k.role == *r && osis_keys::aspects::from_schema(&k.epoch).is_ok_and(|x| x == *e)));
    let w = osis_keys::history_adds(&a, &epochs, &hist)?;
    if w.is_empty() {
        return Ok(done);
    }
    let mut m = Mutation::new();
    put_secrets(&mut m, a, &w, true)?;
    // a reader's write on `secrets.0`: judged by the history-add rule, not the plain role check
    m.unchecked();
    let c = Engine::commit_tx(tx, m)?;
    done.add(c);
    Ok(done)
}

/// The tip add for `a` (spec/crypto.md §4, Floors): a node that may rotate read and holds a
/// dropped epoch (one no history entry carries on: what a cut lists, a fork beside a cut) boxes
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
    if !may_rotate(tx.core, &me, &a).contains(&Role::Read) {
        return Ok(done);
    }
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
    let mut m = Mutation::new();
    put_secrets(&mut m, a, &w, false)?;
    // logged under `a`'s units as an own commit, with the keysets its boxes carry (sync's
    // logging, notes/sync-facade.md)
    done.add(Engine::commit_tx(tx, m)?);
    Ok(done)
}

/// The read epochs of the actor holder `x` opens from the live boxes `secrets` to it and, through
/// them, the entries this node opens (`EpochInfo::supersedes`).
fn opened_from(epochs: &ActorEpochs, secrets: &osis_schema::core_types::Secrets, x: &Tid) -> BTreeSet<osis_crypto::Epoch> {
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
    /// Rotations due before this node next encrypts under `actor`'s secrets (spec/permissions.md
    /// §3), performed now: unit_tids calls it before wrapping, stamping or boxing under the actor
    /// (or eagerly). Returns the commits written and the roles it still may not encrypt under.
    pub fn ensure_rotated(&mut self, actor: &Tid) -> Result<(Done, BTreeSet<Role>)> {
        let a = *actor;
        self.run(|tx| {
            let mut done = Done::default();
            let me = tx.core.tid();
            let still = ensure_rotated(tx, me, a, &mut done)?;
            Ok((done, still))
        })
    }

    /// What `ensure_rotated` would leave blocked of `actor`, changing nothing: the roles, or
    /// `None` when it would write or deliver something. Its transaction always rolls back, so
    /// neither its run nor the transaction's own follow-ups commit anything.
    pub fn rotated_already(&mut self, actor: &Tid) -> Result<Option<BTreeSet<Role>>> {
        const ASKED: &str = "rotated_already rolls back";
        let a = *actor;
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

    /// The actors this node holds secrets of: the keys of the role duties (`role_duty_due`),
    /// with `held_actors_feed` for those added later.
    pub fn held_actors(&self) -> Vec<Tid> {
        self.core.ix.secrets.keys_held().copied().collect()
    }

    /// Whether this node holds secrets of `actor` (`held_actors`).
    pub fn held_actors_has(&self, actor: &Tid) -> bool {
        self.core.ix.secrets.contains_key(actor)
    }

    /// A cursor over the actors whose secrets this node comes to hold from now on.
    pub fn held_actors_feed(&self) -> osis_base::memo::Feed<Tid> {
        self.core.ix.secrets.feed()
    }

    /// Whether this node owes a role commit on `actor` now (spec/permissions.md §2 Finalize, §3
    /// Required rotation; spec/crypto.md §4 Encrypting under), judged without a transaction
    /// (`owed_below`; debug builds check it against `rotated_already`): `ensure_rotated` would write
    /// something (the finalize of a grant past its `until`, a rotation a departure, a stale or
    /// keyless box or a blocked epoch makes due, on `actor` or a holder below it). Derived
    /// from the state alone, whatever made it due (an own commit, one received, a keyset or
    /// record arriving, a restart), so a follower (sync's `Life`, one `Effects` key per held
    /// actor) runs `ensure_rotated` when it settles true; its reads are stamped, and the memo
    /// clock is read up to the earliest `until` ahead on `actor`, so its passing moves it.
    /// Nothing on an actor that does not exist here (`Core::exists`): a destroyed thing's secrets
    /// are held for its destruction alone and nothing is written on it (spec/commits.md §5,
    /// spec/sync-judgement.md §5); one whose record is not held yet is judged when it arrives.
    pub fn role_duty_due(&mut self, actor: &Tid) -> Result<bool> {
        // a node writes only what it holds (spec/sync-set.md §2 Writing): secrets of a thing it
        // does not hold owe nothing until it does
        if !self.core.ix.secrets.contains_key(actor) || !self.core.exists(actor) || !self.core.ix.closure.holds(actor) {
            return Ok(false);
        }
        self.core.roster_of(actor);
        let a = *actor;
        // the roles at now it reads (`finalizable`, `may_rotate`) hold until the clock reaches the
        // next `until` or role commit on what reaches `a` and the actor it follows
        let _horizon = self.core.bound_to_horizon(std::iter::once(a).chain(secret_actor_up(&self.core, &a)));
        let owed = self.read(|tx| {
            let me = tx.core.tid();
            owed_below(tx, me, a)
        })?;
        // the judgement is what a run would write (its own reads apart)
        #[cfg(debug_assertions)]
        osis_base::costs::paused(|| osis_base::memo::unrecorded(|| self.rotated_already(&a).map(|x| assert_eq!(owed, x.is_none(), "role_duty_due disagrees with ensure_rotated on {a:?}"))))?;
        Ok(owed)
    }

    /// The departures from `actor` its epochs must cover, as this node knows them.
    pub fn departures(&mut self, actor: &Tid) -> Result<Vec<Departure>> {
        let a = *actor;
        self.read(|tx| departures(tx, &a))
    }

    /// Makes `thing` an actor, or no longer one (`actor`; spec/crypto.md §3 Actors): only an
    /// actor is granted a role, and un-making one ends its roles by grants for keys.
    pub fn set_actor(&mut self, thing: &Tid, actor: bool) -> Result<Done> {
        let t = *thing;
        self.run(|tx| {
            let mut done = Done::default();
            set_actor(tx, t, actor, &mut done)?;
            Ok(done)
        })
    }

    /// `pass_end` after a complete pass of `actor`'s units noted now (tests: the pass sync
    /// would note), run whether or not the actor has a unit read here.
    #[doc(hidden)]
    pub fn reseal_after_pass(&mut self, actor: &Tid) -> Result<Done> {
        let now = self.begin_pass_now();
        if let crate::sync::ThingSync::Read(ids) = self.thing_sync(actor)? {
            for s in ids {
                self.note_complete_pass_now(&s, now)?;
            }
        }
        self.reseal_run(actor)
    }

    /// What a complete pass of `actor`'s units makes due, once one began after every role
    /// commit on it received from elsewhere (`note_complete_pass`); nothing otherwise: the
    /// rotations of `actor` nothing waits for
    /// (`pass_end_rotations`: withdraws), the re-seals of
    /// the holders the trigger names, the history its current epochs lack (spec/permissions.md §3,
    /// spec/crypto.md §4 History box) and the snapshots a cut owes (spec/crypto.md §4, State at
    /// a cut).
    pub fn pass_end(&mut self, actor: &Tid) -> Result<Done> {
        if !self.complete_pass(actor)? {
            return Ok(Done::default());
        }
        self.reseal_run(actor)
    }

    /// `pass_end`'s re-seal work, its complete pass found.
    fn reseal_run(&mut self, actor: &Tid) -> Result<Done> {
        let a = *actor;
        self.run(|tx| {
            let mut done = Done::default();
            // a node removed from its account writes nothing as it (it may still hold the read
            // secrets through the pass its drop waits for)
            let me = tx.core.tid();
            pass_end_rotations(tx, me, a, &mut done)?;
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
            // the re-seals stranded reports asked for (spec/permissions.md §4), each judged now:
            // an ask of a holder no longer current goes, met or not; one refused (nothing to seal
            // to, the grant ended, a rewrite Authority refuses: issues/asked-reseal-refused.md)
            // stays asked, tried again at the actor's next pass end, the rest of this one standing
            let holders: BTreeMap<Tid, Role> = tx.core.key_holders(&a).into_iter().collect();
            crate::sync::stranded::drop_asks(tx, &a, |m| holders.contains_key(m))?;
            for m in crate::sync::stranded::asked(tx, &a) {
                let Some(role) = holders.get(&m).copied() else { continue };
                let roles: BTreeSet<Role> = ROLES.into_iter().filter(|r| *r <= role && may_rotate(tx.core, &me, &a).contains(r)).collect();
                // a rotation it makes before a refusal stays in `done`
                match reseal_one_into(tx, a, m, &roles, Reseal::Asked, &mut done) {
                    Ok(()) => crate::sync::stranded::meet(tx, &a, &m)?,
                    Err(Error::Misuse(_) | Error::Permission { .. }) => {}
                    Err(e) => return Err(e),
                }
            }
            done.extend(add_history(tx, a)?);
            done.extend(tip_add(tx, a)?);
            floors::owe_state(tx, &a)?;
            Ok(done)
        })
        .and_then(|done| {
            // the snapshots a cut owes (spec/crypto.md §4, State at a cut)
            self.purge_resnapshots()?;
            Ok(done)
        })
    }

    /// `pass_end_rotations` alone, as a complete pass's end runs it (tests: the withdraws without the
    /// re-seals and history adds of `pass_end`).
    #[cfg(test)]
    pub(crate) fn pass_end_rotations(&mut self, actor: &Tid) -> Result<Done> {
        let a = *actor;
        self.run(|tx| {
            let mut done = Done::default();
            // a node removed from its account writes nothing as it (it may still hold the read
            // secrets through the pass its drop waits for)
            let me = tx.core.tid();
            pass_end_rotations(tx, me, a, &mut done)?;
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
mod tests_cut;
#[cfg(test)]
mod tests_property;
#[cfg(test)]
mod tests_reseal;
#[cfg(test)]
mod tests_planted;
#[cfg(test)]
mod tests_stranded;
#[cfg(test)]
mod tests_foreign;
#[cfg(test)]
mod tests_public;
#[cfg(test)]
mod tests_kem;
#[cfg(test)]
mod tests_derived;
