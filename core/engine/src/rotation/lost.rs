//! The lost-access trigger (spec/keys.md §15 Lost access, "a node that learns it lost read access"):
//! dropping the secrets of things this node no longer reads, unless a pending grant may yet give
//! them back, and the pending-commit checks that decide it.

use crate::engine::State;
use crate::engine::{Core, Engine, Tx};
use crate::error::{Error, Result};
use crate::flows::now_ts;
use osis_base::{Role, Tid};
use osis_keys::{ThingEpochs, ROLES};
use osis_perm::At;
use osis_schema::core_types::BoxKey;
use std::collections::{BTreeMap, BTreeSet};

/// Things lost by an `until` passing alone (`lost_by_time`), left to node-sync to hear their
/// units out first (spec/keys.md §15 An `until` passing): `T/` + thing; value: when first judged (engine
/// ms, u64 BE), from which `LOST_HEARD_WAIT_MS` runs. Goes with the thing's drop, or when it
/// reads the thing again.
const TIMED_LOST: &[u8] = b"T/";

/// Kept copies (spec/keys.md §16, Retain): `K/` + lost thing; value: the tids of the holders
/// its copy hangs on, concatenated, recorded at the drop (durably, spec/keys.md §16 Retain).
const KEPT_COPY: &[u8] = b"K/";

/// Judges each of `tids` held again (its secrets' stamp moves): what made the node read it may
/// be gone with nothing else of it moving (the reading-only secrets a commit dropped as bad input
/// gave, an account it left). The drop follows that value (`Engine::lost_due`).
pub(crate) fn touch_held(tx: &mut Tx<'_>, tids: impl IntoIterator<Item = Tid>) {
    for t in tids {
        if let Some(e) = tx.core.ix.secrets.get(&t).cloned() {
            tx.core.ix.secrets.insert(t, e);
        }
    }
}

/// Loads the timed-loss records.
pub(crate) fn load_lost(tx: &mut Tx<'_>) -> Result<()> {
    let mut v = Vec::new();
    tx.scan(TIMED_LOST, |k, val| {
        let bad = || Error::Corrupt("timed-loss record");
        v.push((Tid::from_bytes(k.try_into().map_err(|_| bad())?), u64::from_be_bytes(val.try_into().map_err(|_| bad())?)));
        Ok(())
    })?;
    tx.core.ix.timed_lost.extend(v);
    Ok(())
}

/// When `a`, lost by the time alone, was first judged so: the record, or a new one at now.
fn timed_since(tx: &mut Tx<'_>, a: Tid) -> Result<u64> {
    if let Some(at) = tx.core.ix.timed_lost.get(&a) {
        return Ok(*at);
    }
    let now = tx.now().0;
    tx.txn.put_local(&[TIMED_LOST, a.as_bytes()].concat(), &now.to_be_bytes(), osis_store::Shred::No)?;
    tx.core.ix.timed_lost.insert(a, now);
    Ok(now)
}

/// Thing `a`'s secrets go: its timed-loss record goes with them (`sync::held::forget_thing`).
pub(crate) fn forget_timed(tx: &mut Tx<'_>, a: &Tid) -> Result<()> {
    if tx.core.ix.timed_lost.remove(a).is_some() {
        tx.txn.remove_local(&[TIMED_LOST, a.as_bytes()].concat(), osis_store::Shred::No)?;
    }
    Ok(())
}

/// Drops the timed-loss records of things read again or no longer held.
fn prune_timed(tx: &mut Tx<'_>) -> Result<()> {
    let mut gone = Vec::new();
    for a in tx.core.ix.timed_lost.keys().copied().collect::<Vec<_>>() {
        if !over_held(tx, &a)? {
            gone.push(a);
        }
    }
    for a in gone {
        tx.txn.remove_local(&[TIMED_LOST, a.as_bytes()].concat(), osis_store::Shred::No)?;
        tx.core.ix.timed_lost.remove(&a);
    }
    Ok(())
}

/// Loads the kept copies.
pub(crate) fn load_kept(tx: &mut Tx<'_>) -> Result<()> {
    let mut v = Vec::new();
    tx.scan(KEPT_COPY, |k, val| {
        let bad = || Error::Corrupt("kept copies");
        let via = val.chunks(osis_base::format::TID_LEN).map(|c| Ok(Tid::from_bytes(c.try_into().map_err(|_| bad())?))).collect::<Result<BTreeSet<Tid>>>()?;
        v.push((Tid::from_bytes(k.try_into().map_err(|_| bad())?), via));
        Ok(())
    })?;
    for (a, via) in v {
        tx.core.ix.kept.set(&a, &via);
    }
    Ok(())
}

/// Whether the node holds `min` or above on `a` now (`role_here`).
fn holds_at(core: &crate::engine::State, a: &Tid, min: Role) -> bool {
    role_here(core, a) >= Some(min)
}

/// The node's role on `a` (spec/sync-set.md §2 The node's role) as `Engine::role_on` reports it,
/// without its cap for a content write refused for want of an epoch (what read checks and role
/// commits, which that refusal does not reach, use): the role the node's writes are checked by (`engine::write::check_role`, signed as its node thing),
/// where the node holds `a` for reading by keys (`role_here`) and holds a read secret of it, else
/// `role_here`'s, or sync where it holds only a sync secret (its read keys not arrived), since it
/// writes only what it reads (spec/sync-set.md §2 Writing); at most read while no read secret it
/// holds is established (spec/keys.md §11 Writing). That is the best effective role its
/// node thing and the public (its grant gives every party its role, spec/permissions.md §1.2)
/// hold on `a` now by `a`'s grants as the node holds them, `until` honoured (`Core::role_now`),
/// keyless grants counting (spec/keys.md §2 Key access), and a held link key's at most read: the
/// node writes nothing as one (spec/links.md §1 Bearer use). Where `a`'s grants do not count
/// (`grants_count`), the public's alone. A role through the public is one of secrets: no path
/// lists the public, so it lets the node write nothing. It counts wherever the node holds the
/// grant, synced or not: it is every party's, so it gives no node a secret anyone else lacks.
pub fn node_role(core: &Core, a: &Tid) -> Option<Role> {
    let keyed = role_here(core, a);
    // pending on a fork: held as in a blind store, read and written by nothing (spec/validity.md
    // §5.2 Pending)
    if keyed < Some(Role::Read) || core.fork_pending(a) {
        return keyed.map(|r| r.min(Role::Sync));
    }
    // its keys not arrived: it holds `a` unread or as a stub, and writes nothing there; or none
    // it holds is established yet (spec/keys.md §9), so it reads and writes nothing there yet
    let keys = crate::engine::write::read_keys(core, a);
    if keys == crate::engine::write::ReadKeys::None {
        return core.epochs(a).filter(|e| !e.role(Role::Sync).held_newest_first().is_empty()).map(|_| Role::Sync);
    }
    let cap = if keys == crate::engine::write::ReadKeys::Established { Role::Admin } else { Role::Read };
    let me = core.tid();
    let role = |m: &Tid| core.role_now(m, a).map(|r| if *m == me || *m == Tid::PUBLIC { r } else { r.min(Role::Read) });
    if !grants_count(core, a) {
        return role(&Tid::PUBLIC).map(|r| r.min(cap));
    }
    held_by(core, core.timelines(), a, role).map(|r| r.min(cap))
}

/// What the node holds on `a` for keys (spec/keys.md §2 Holds): the best role its own things
/// (itself, a held link key) and the public hold on `a` by paths with key access
/// (`Core::keyed_role_now`), where `a`'s grants count (`grants_count`), else the public's. What
/// it may hold secrets of, read and keep.
///
/// Judged by `a`'s readings (notes/forks-store.md, One view): where this node's own
/// reading gives it less than sync and forks reach `a`, the sync some side's walk gives it
/// (`State::side_role`): a node keeping `a` in a blind store has no side, so it keeps syncing `a` while any
/// side gives it that role. Never more than sync by another side: it reads by its own. But `a`
/// pending on a fork, kept as in a blind store and judged by its sides there (spec/validity.md
/// §5.2 Pending, Sides of its forks): the best its own reading or any side gives, so it keeps
/// what some side's role gives until a side is recorded (`node_role` lets it read and write
/// nothing there meanwhile).
pub(crate) fn role_here(core: &State, a: &Tid) -> Option<Role> {
    let own = role_here_in(core, core.timelines(), a);
    if core.fork_pending(a) {
        return own.max(core.side_role(a));
    }
    if own >= Some(Role::Sync) {
        return own;
    }
    own.max(core.side_role(a).map(|r| r.min(Role::Sync)))
}

/// `role_here` on walk `w` alone: this node's own timeline, or one side's (`held::Walk`).
pub(crate) fn role_here_in(core: &State, w: &impl crate::engine::held::Walk, a: &Tid) -> Option<Role> {
    if !grants_count(core, a) {
        return core.keyed_role_in(w, &Tid::PUBLIC, a);
    }
    held_by(core, w, a, |m| core.keyed_role_in(w, m, a))
}

/// What the node holds on `a` for keys by `a`'s grants as held (`role_here`), whether or not
/// they count; on `a` pending, the best a side gives too (`role_here`).
pub(crate) fn held_role(core: &State, a: &Tid) -> Option<Role> {
    let own = held_by(core, core.timelines(), a, |m| core.keyed_role_now(m, a));
    if core.fork_pending(a) {
        return own.max(core.side_role(a));
    }
    own
}

/// The best `role` of its node thing, the public, and each own thing among the holders reaching
/// `a` (an own thing holding nothing there gives nothing, so a link key taken up moves only what
/// it holds on).
fn held_by(core: &State, w: &impl crate::engine::held::Walk, a: &Tid, role: impl Fn(&Tid) -> Option<Role>) -> Option<Role> {
    let holders = core.time.at(|now| {
        let (r, until) = w.roles_now(a, crate::flows::ts_at(now));
        (r, until.map(|u| u.0))
    });
    let own = holders.keys().filter(|h| core.is_own(h)).copied();
    [core.tid(), Tid::PUBLIC].into_iter().chain(own).map(|m| role(&m)).max().flatten()
}

/// Whether the grants the node holds of `a` count for its role (spec/sync-set.md §2 The node's role:
/// grants belong to the thing granted): the node holds `a` (read, kept in a blind store or as a stub),
/// redeems a link of it, or `a` is an own thing (`syncs`). A holder on the roster of a thing the
/// node holds is followed as a stub, so its grants count by that. A grant of any other thing is
/// held as some commit's certificate and gives the node nothing, whoever it names. The same on
/// every walk: what the node holds is blind to sides.
pub(crate) fn grants_count(core: &State, a: &Tid) -> bool {
    syncs(core, a)
}

/// Whether the node holds `t`'s role entries by its own choice (spec/sync-set.md §2 The node's role):
/// an own thing, a thing it holds (read, kept in a blind store or as a stub), or a thing a link or locator
/// it redeems follows (its unit is in the sync set from the link's text, spec/sync-set.md §4): a
/// locator's target among them, else its role there, which the locator waits on, would count
/// none of its grants (spec/links.md §5 Redeeming a locator).
fn syncs(core: &crate::engine::State, t: &Tid) -> bool {
    core.is_own(t) || core.ix.closure.holds_any(t) || core.followed_links.contains(t) || core.followed_links.is_locator_target(t)
}

/// The node's own things: its node thing, each held link key.
fn own_things(core: &Core) -> Vec<Tid> {
    std::iter::once(core.tid()).chain(core.link_keys.keys().copied()).collect()
}

/// Whether the node's roles give it `a`'s sync secrets (spec/keys.md §15 Lost access): sync
/// or above (`holds_at`).
fn holds_sync(core: &crate::engine::State, a: &Tid) -> bool {
    holds_at(core, a, Role::Sync)
}

/// Whether the node (`holds_at`) reads `a` now: read or above.
pub(crate) fn readable(core: &crate::engine::State, a: &Tid) -> bool {
    holds_at(core, a, Role::Read)
}

/// Whether the node's roles on `a` now give it `a`'s secrets of role `r` (spec/keys.md §15 No
/// secret taken back): sync and read's at read, write's and admin's each at that role.
fn may_hold(core: &crate::engine::State, a: &Tid, r: Role) -> bool {
    holds_at(core, a, r.max(Role::Read))
}

/// Whether the node's role on `a` is undecided (spec/keys.md §15 Undecided): `a` is no own thing,
/// its record is held, and no complete pass of its thing unit began after the newest role commit
/// on `a` from elsewhere arrived (`role_arrival`), or none at all. Meanwhile the secrets its roles
/// do not give are held for reading only (`Core::ingest_view`). A function of rows a load reads
/// before the secrets (passes, arrivals, records), never of the node closure, which a load walks
/// after: what an open reads whole is what the live node held.
pub(crate) fn undecided(core: &State, a: &Tid) -> bool {
    let u = crate::sync::Unit::thing(*a);
    !core.is_own(a) && core.created(a).is_some() && core.ix.passes.get(&u).is_none_or(|b| core.role_arrival(a).is_some_and(|at| *b <= at))
}

/// Whether a box may give this node `a`'s secret of role `r` (spec/keys.md §15 No secret
/// taken back): where its roles give it (`may_hold`), the sync secret where they give only
/// sync. Every applied box is opened by this rule (`Core::ingest_view`), so no
/// box gives back what the trigger dropped.
pub(crate) fn may_take_role(core: &crate::engine::State, a: &Tid, r: Role) -> bool {
    may_hold(core, a, r) || r == Role::Sync && holds_sync(core, a)
}

/// Whether the node may derive `a`'s secret of role `r` from its mint admin's (spec/keys.md
/// §15 No secret taken back: deriving is taking): where it may take it (`may_take_role`), or where
/// `a`'s grants as held, counted or not (`held_role`), give it `r`'s secrets, or it holds no
/// timeline of `a` (whose role parts the derived secrets open), or an own self-removal on `a`
/// waits for sync (`sync::held::wait_if_own`: the node seals it under the units it leaves): a
/// thing whose units the node opens before it holds them, or one let go and not yet released,
/// still derives (its release drops it), and a lowered record grant held ends it.
/// Invariant: once the role commits held of `a` give the node no role at `r`, it derives no
/// secret of `r` of `a` beyond an own self-removal's wait; what derivation read is dropped by the
/// lost-access drop (`content_unread`).
pub(crate) fn may_derive(core: &State, a: &Tid, r: Role) -> bool {
    let Some(on) = core.timelines().on(a) else { return true };
    held_role(core, a) >= Some(if r == Role::Sync { Role::Sync } else { r.max(Role::Read) }) || may_take_role(core, a, r) || core.ix.held_wait.iter().any(|c| on.grants().role_commit(c).is_some())
}

/// Whether the node holds secrets of `a` no current role of its there covers (lost access): a
/// sync secret below sync (`holds_at`), any other below read (`may_hold`). A sync secret the node
/// holds with no role giving it is judged by its roles only where its epoch does not cover every
/// departure of the node's own things from `a` known here (spec/keys.md §10 Covers): one that
/// covers them is what a claim made after those departures gives, beyond the roster the node
/// read (a sync grant it cannot read), so it is kept in a blind store, following only its own entries and
/// the steps registered with it (spec/sync.md §3 Kept units, spec/keys.md §15 Lost
/// access), its removal the step past its keys (spec/sync-judgement.md §6 Stops). With no
/// timeline of `a` nothing judges it. A function of what is held: which secrets the node took
/// before a departure applied (a grant and its removal applied in one release, or apart) never
/// decides it.
fn over_held(tx: &mut Tx<'_>, a: &Tid) -> Result<bool> {
    // what the node's own claim gave, before it holds a grant there (`claimed`), stays: a claimed
    // box whose box to the node's holder applied (in `a`'s `secrets.0` state), its secret held;
    // never one of a commit that never applies (any writer under a unit the node opens can make
    // one, naming any epoch, one the node took by another path among them), which pins nothing
    let claimed: Vec<(Role, osis_crypto::Epoch)> = super::claimed::gives(tx.core, a).into_iter().flatten().copied().collect();
    if !claimed.is_empty() {
        let s = crate::flows::secrets_in(tx, a)?;
        let core = &*tx.core;
        let held = |r: Role, e: &osis_crypto::Epoch| core.ix.secrets.get(a).is_some_and(|x| x.role(r).get(e).is_some_and(|i| i.checked().is_some()));
        let applied = |r: Role, e: &osis_crypto::Epoch| s.boxes.keys().any(|k| k.role == r && ours(core, &k.holder.0) && osis_keys::aspects::from_schema(&k.epoch).ok().as_ref() == Some(e));
        if claimed.iter().any(|(r, e)| held(*r, e) && applied(*r, e)) {
            return Ok(false);
        }
    }
    let core = &*tx.core;
    if content_unread(core, a) {
        return Ok(true);
    }
    let Some(e) = core.ix.secrets.get(a) else { return Ok(false) };
    if ROLES.iter().any(|r| *r != Role::Sync && holds_counted(core, e, *r) && !may_hold(core, a, *r)) {
        return Ok(true);
    }
    let held: Vec<osis_crypto::Epoch> = e.role(Role::Sync).held().map(|(k, _)| k).collect();
    Ok(!sync_kept(tx, a, &held)?)
}

/// Whether the node holds a secret of role `r` in `e` that its roles must give (spec/keys.md §15
/// When it learns it): any but, above read, one held for reading only from pending commits alone,
/// which may yet give it the role (a reader's write grant arriving before what it rests on).
fn holds_counted(core: &Core, e: &ThingEpochs, r: Role) -> bool {
    let pending = |i: &osis_keys::EpochInfo| i.checked().is_none() && i.sources().next().is_some() && i.sources().all(|u| core.ix.pending.contains_key(&u.commit));
    // one held while the role is undecided is no role's (a pass drops it)
    e.role(r).epochs().any(|(_, i)| i.secret.is_some() && !i.undecided && (r <= Role::Read || !pending(i)))
}

/// Whether the node holds content of `a` that `a`'s grants as held no longer give it read on
/// (`held_role`; spec/keys.md §15 Lost access: it drops every local unit it can no longer
/// read), outside a kept copy: content read by secrets derived from its mint admin's, which no
/// record of `a`'s secrets shows once the derivation stops (`may_take_role`). By the grants as
/// held, counted or not: a thing let go loses no role, its release drops it. Judged among the
/// held things: the lowering that ends the derivation comes with a rotation of `a`, whose
/// `secrets.0` entries a node still holding `a` reads into a record of `a`'s secrets.
fn content_unread(core: &Core, a: &Tid) -> bool {
    held_role(core, a) < Some(Role::Read) && !crate::retention::forget::is_copy(core, a) && crate::retention::needed::holds_content(core, a)
}

/// Whether the node keeps sync secrets `ks` of `a` (`over_held`'s rule for sync secrets): each
/// stays (`sync_staying`). A claim's sync secret is taken only where it is kept
/// (`Engine::take_claims`), so the trigger never drops what a claim just gave.
fn sync_kept(tx: &mut Tx<'_>, a: &Tid, ks: &[osis_crypto::Epoch]) -> Result<bool> {
    let held: Vec<(osis_crypto::Epoch, bool)> = ks.iter().map(|k| (*k, true)).collect();
    Ok(sync_staying(tx, a, &held)?.len() == ks.len())
}

/// Which of sync secrets `held` of `a` (each with whether it is checked) the node keeps: all where
/// its roles give `a`'s sync secrets (`role_here`: in some reading of `a`) or it holds no
/// timeline of `a`; else each checked one no
/// newer than the newest epoch covering every departure of its own things from `a` known here (a
/// claim's, after a grant it cannot read). An older one stays with it: the history boxes the
/// newer secret opens give it again at the next reading of `secrets.0`.
fn sync_staying(tx: &mut Tx<'_>, a: &Tid, held: &[(osis_crypto::Epoch, bool)]) -> Result<Vec<osis_crypto::Epoch>> {
    if held.is_empty() || tx.core.timelines().on(a).is_none() || holds_sync(tx.core, a) {
        return Ok(held.iter().map(|(k, _)| *k).collect());
    }
    let own: Vec<super::Departure> = super::departures(tx, a)?.into_iter().filter(|d| was_ours(tx.core, &d.holder)).collect();
    let mut top = None;
    for (k, checked) in held {
        if *checked && top.is_none_or(|t| k.n() > t) && covers_all(tx, a, k, &own)? {
            top = Some(k.n());
        }
    }
    Ok(held.iter().filter(|(k, checked)| *checked && top.is_some_and(|t| k.n() <= t)).map(|(k, _)| *k).collect())
}

/// Whether sync epoch `k` of `a` covers every departure of `own` as this node knows it
/// (spec/keys.md §10 Covers): its keyset known here (established with its secret, or held) and
/// none of them uncovered. An epoch known by nothing here covers nothing, though `uncovered`
/// finds no departure it leaves out.
fn covers_all(tx: &mut Tx<'_>, a: &Tid, k: &osis_crypto::Epoch, own: &[super::Departure]) -> Result<bool> {
    let core = &*tx.core;
    let known = core.epochs(a).is_some_and(|ep| ep.role(Role::Sync).is_established(k) && ep.role(Role::Sync).secret(k).is_some()) || core.keyset(a, Role::Sync, k).is_some();
    Ok(known && !super::uncovered(tx, a, Role::Sync, k, own)?)
}

/// Whether all that ended the node's (or a held link key's) role on `a` is an `until` passing:
/// walked with every grant's time ahead and every finalize undone (it counts as the `until` it
/// finalizes, spec/keys.md §15 An `until` passing), a role giving what it holds is there. A removal saying
/// its own retain is written with `until` 0, gone at every clock, so it never counts.
pub(super) fn lost_by_time(core: &Core, a: &Tid) -> bool {
    let ts = osis_base::Ts::default();
    let Some(tl) = core.timelines().get(a) else { return false };
    let need = held_need(core, a);
    let role = |x: &Tid| tl.role_unfinalized(x, a, ts).is_some_and(|r| r >= need);
    role(&core.tid()) || core.link_keys.keys().any(role)
}

/// The role giving what the node holds of `a` (`may_hold`): the highest whose secrets it holds,
/// read for content (a lowering to sync with times ahead is no loss by time), sync for a
/// sync-only holder.
fn held_need(core: &Core, a: &Tid) -> Role {
    let held = core.ix.secrets.get(a).and_then(|e| ROLES.iter().copied().filter(|r| *r != Role::Sync && holds_counted(core, e, *r)).max()).map(|r| r.max(Role::Read));
    let content = crate::retention::needed::holds_content(core, a).then_some(Role::Read);
    held.max(content).unwrap_or(Role::Sync)
}

/// Whether `a`'s grants as held, counted or not (`held_role`), give the node less than it holds
/// of `a` now (`held_need`): its role there ended, so a loss by time (`lost_by_time`) is an
/// `until` that passed, not the grants ceasing to count as `a` leaves the node closure (a thing
/// let go loses no role: its release drops it).
fn role_ended(core: &Core, a: &Tid) -> bool {
    held_role(core, a) < Some(held_need(core, a))
}

/// Whether the node's role on `a` ended by an `until` passing alone (`lost_by_time`), ended by
/// the grants held (`role_ended`): what a loss by time is (`timed_now`, `Leaving::timed`).
fn timed_loss(core: &Core, a: &Tid) -> bool {
    lost_by_time(core, a) && role_ended(core, a)
}

/// How long a thing lost by the time alone waits for node-sync to hear its units out before
/// it is dropped anyway (spec/keys.md §15 An `until` passing): a peer dead or hostile for good holds no
/// erasure off beyond it. `ROLE_KEEP_MS`, past which a node offline does not sync cleanly
/// anyway. Minor consequence: a node out of reach that long loses its unsent writes on what a
/// renewal it has not heard would have kept, and comes back by a re-seal; a later erase before
/// it. At 0 every offline holder loses those; at infinity one dead peer keeps every expired
/// share on the node for good.
pub const LOST_HEARD_WAIT_MS: u64 = osis_base::format::ROLE_KEEP_MS;

/// Whether box recipient `m` is this node, a held link key or a thing it holds and reads now.
pub(super) fn ours(core: &Core, m: &Tid) -> bool {
    *m == core.tid() || core.link_keys.contains_key(m) || (core.ix.secrets.contains_key(m) && readable(core, m))
}

/// Whether a grant of holder `h` that ended or lowered was one of the node's ways: `h` is an own
/// thing, or one an own thing reads by the grants held. Read without `grants_count`: a holder is
/// found from the thing its grant names up, so once that grant ended nothing finds it, its own
/// secrets go, and the loss it brings would be seen by no rule that asks whether it still counts.
pub(super) fn was_ours(core: &Core, h: &Tid) -> bool {
    let own = own_things(core);
    own.contains(h) || own.iter().any(|m| core.keyed_role_now(m, h) >= Some(Role::Read))
}

/// Whether a role on `x` gives one on `a`: `x` is `a`, on its record chain, or holds a role on it.
fn reaches(core: &Core, x: &Tid, a: &Tid) -> bool {
    core.record_chain(a).filter_map(|s| s.thing()).any(|c| c == *x) || core.role_now(x, a).is_some()
}

/// The things not applied commit `id` boxes to this node, a held link key or a thing it reads
/// a read epoch newer than any it held checked (`held`: newest checked read epoch number per
/// dropped thing; a grant from after a rotation that left the node out; reading candidates, as
/// a re-grant read before the removal applied gives, do not count), signed (`authentic`) by an
/// author who may grant on them now: forgetting keeps those `secrets.0` parts, whatever the
/// commit's age (spec/keys.md §15 Lost access), so a re-grant applied after the loss brings its boxes.
/// A box only at an epoch the node held (a grant from before the removal, which applied gives no
/// role) goes: kept, it would hold the lost secrets for good. Cost: such a re-grant that never
/// applies keeps its sealed box. `known`: the verdict its stored copy keeps (`apply::kept_verdict`).
pub(crate) fn boxes_kept(core: &Core, blob: &osis_commit::CommitBlob, id: &osis_base::CommitId, held: &BTreeMap<Tid, u64>, known: Option<osis_commit::Signed>) -> BTreeSet<Tid> {
    if core.ix.commits.contains_key(id) {
        return BTreeSet::new();
    }
    let newer = |x: &Tid, k: &BoxKey| ours(core, &k.holder.0) && k.role == Role::Read && held.get(x).is_none_or(|n| k.epoch.n > *n);
    crate::apply::keys::pending_secrets_writes(blob, id).into_iter().filter(|(x, w)| w.boxes.keys().any(|k| newer(x, k)) && may_grant(core, &blob.header.author, x) && authentic(core, blob, id, x, known)).map(|(x, _)| x).collect()
}

/// Whether pending `blob` is signed by its author and its `secrets.0` parts on `x` are the ones its
/// header lists: a commit waiting on its evidence or a creation record is stored unchecked, so its
/// `author` and `ts` could be anyone's. `known`: the verdict its stored copy keeps, if any.
pub(crate) fn authentic(core: &Core, blob: &osis_commit::CommitBlob, id: &osis_base::CommitId, x: &Tid, known: Option<osis_commit::Signed>) -> bool {
    let h = &blob.header;
    let mut interner = osis_crdt::Interner::new();
    crate::apply::signed_by_author(core, blob, id, core.created(&h.author), known) == Some(true)
        && blob.parts.iter().all(|p| match h.aspects.get(p.ai) {
            Some(a) if a.tid == *x && a.ak.as_str() == "secrets.0" => core.dedup(x).is_some_and(|d| osis_commit::verify_part(h, id, p, &d, &mut interner, None).is_ok()),
            _ => true,
        })
}

/// Whether `author` may grant on `x` now: admin, or a may-grant (spec/permissions.md §2.3).
fn may_grant(core: &Core, author: &Tid, x: &Tid) -> bool {
    let at = At::now(now_ts(core));
    core.role_now(author, x) == Some(Role::Admin) || core.timelines().get(x).and_then(|t| t.may_grant(author, x, at)).is_some()
}

/// Of `cands`, the things this node holds a secret of and lost read access to
/// (spec/keys.md §15 Lost access): no role on them by any path now and no pending grant
/// reaching them. Each thing is judged on its own, so what the node reached
/// only through a lost one is lost with it. (Epochs observed without a secret are no access.)
/// A thing this node holds checked secrets of is kept only by a plausible grant: anyone can
/// send a pending commit, which is kept until it applies, so any other would keep a node that
/// lost access holding it for good; reading-only candidates go with the commit that gave them.
/// Reading-only secrets of a thing (spec/keys.md §15 Lost access) are no loss of it while their source
/// commit may still be judged: a grant it may yet get.
fn judge(tx: &mut Tx<'_>, cands: Vec<Tid>) -> Result<Vec<Tid>> {
    let mut unread = Vec::new();
    for a in cands {
        if over_held(tx, &a)? {
            unread.push(a);
        }
    }
    if unread.is_empty() {
        return Ok(unread);
    }
    let core = &*tx.core;
    let sourced: Vec<Tid> = core.ix.secrets.iter().filter(|(_, e)| ROLES.iter().any(|r| e.role(*r).epochs().any(|(_, i)| i.sources().any(|u| core.waits.read_any(&u.commit))))).map(|(t, _)| *t).collect();
    let checked = |a: &Tid| core.ix.secrets.get(a).is_some_and(|e| ROLES.iter().any(|r| e.role(*r).held().next().is_some()));
    let kept = |a: &Tid| !checked(a) && sourced.iter().any(|x| reaches(core, x, a));
    Ok(unread.into_iter().filter(|a| !kept(a)).collect())
}

/// This node's own self-removals (`departures_with_own`) from `a` or from a thing holding a role
/// on it, transitively over the grants (`grant_holders`: a destroyed thing it left before the destruction
/// included): what made it lose `a` (a node that left a holder loses what that thing reads).
fn own_leaving(tx: &mut Tx<'_>, a: &Tid) -> Result<BTreeSet<osis_base::CommitId>> {
    let mut out = BTreeSet::new();
    let mut seen = BTreeSet::from([*a]);
    let mut work = vec![*a];
    while let Some(t) = work.pop() {
        out.extend(super::departures_with_own(tx, &t)?.into_iter().filter_map(|(_, c)| c));
        for (m, _) in tx.core.grant_holders(&t) {
            if seen.insert(m) {
                work.push(m);
            }
        }
    }
    Ok(out)
}

/// One way a lost thing's copy may hang on holder `via`.
#[derive(Clone, Copy)]
struct Way {
    /// The grant had key access as it last stood for keys, its holder is not destroyed, and it
    /// is alive (a grant, a record grant included, from a holder that is itself kept) or ended by
    /// a removal saying retain or by its `until` passing on a grant written to retain.
    retain: bool,
    /// The write that ended it: the node must have read the holder just before it.
    end: Option<osis_perm::Point>,
}

/// The ways to each of `things` the timeline shows.
fn ways(core: &Core, things: &BTreeSet<Tid>) -> BTreeMap<Tid, BTreeMap<Tid, Way>> {
    let ts = now_ts(core);
    let skip = crate::rotation::members::key_skip(core, core.timelines());
    let mut out: BTreeMap<Tid, BTreeMap<Tid, Way>> = BTreeMap::new();
    for a in things {
        let w = out.entry(*a).or_default();
        // every way by a grant with key access held by no destroyed thing: a keyless one, or one
        // a destroyed thing holds, reads nothing of `a` through it (spec/keys.md §2 Key access,
        // Destroyed), so it keeps the node nothing
        if let Some(tl) = core.timelines().get(a) {
            // an ended grant as it last stood for keys: one no removal ended (an `until` passed)
            // still counts and is judged with the other tenures; one a removal ended, over the
            // permission-checked writes before that removal (`members::keyed_before`)
            let tenures = tl.tenure_since(a);
            let keyed = |h: &Tid, end: Option<osis_perm::Point>| match end {
                Some(p) if !tenures.contains_key(h) => crate::rotation::members::keyed_before(tl, a, h, p) && !core.destroyed(h),
                _ => !skip.contains(&(*a, *h)),
            };
            // an ended grant of sync read nothing to keep
            w.extend(tl.ended(a, ts).into_iter().filter(|(_, (_, _, r))| *r >= Role::Read).map(|(h, (retain, end, _))| (h, Way { retain: retain && keyed(&h, end), end })));
        }
        // the roster now at read or above (a grant of sync reads nothing to keep), its record
        // grant included while it stands
        w.extend(core.current_holders(a).into_iter().filter(|(_, r, _)| *r >= Role::Read).map(|(h, _, _)| (h, Way { retain: !skip.contains(&(*a, h)), end: None })));
    }
    out
}

/// The copies to keep among `lost` and the held copies `marks` (spec/keys.md §16, Retain), each
/// with the holders it hangs on. A copy hangs on holder H while the node still has H (it is H, reads
/// H, keeps H, or holds H's secrets not dropped in this judging) and the way through H is one that keeps; a holder already recorded goes
/// only on the timeline's word: the grant's end now says erase. Least fixpoint, so holders
/// cannot keep each other.
fn keeps(core: &Core, lost: &BTreeSet<Tid>, marks: &BTreeMap<Tid, BTreeSet<Tid>>) -> BTreeMap<Tid, BTreeSet<Tid>> {
    let me = core.tid();
    let own = |h: &Tid| *h == me || core.link_keys.contains_key(h);
    let all: BTreeSet<Tid> = lost.iter().chain(marks.keys()).copied().collect();
    let ways = ways(core, &all);
    let read_then = |a: &Tid, h: &Tid, end: Option<osis_perm::Point>| {
        let Some(p) = end else { return true };
        own(h) || core.timelines().get(a).is_some_and(|tl| std::iter::once(&me).chain(core.link_keys.keys()).any(|x| tl.role(x, h, At::before(p)) >= Some(Role::Read)))
    };
    // a holder lost but not dropped in this judging (left to node-sync, or held by a pending grant):
    // the node still has it until it is judged, and a copy hanging on it is judged again then
    let not_dropped = |h: &Tid| !all.contains(h) && core.ix.secrets.get(h).is_some_and(|e| ROLES.iter().any(|r| *r > Role::Sync && e.role(*r).holds_any()));
    let mut kept: BTreeMap<Tid, BTreeSet<Tid>> = BTreeMap::new();
    loop {
        let mut grew = false;
        for a in &all {
            let (w, old) = (ways.get(a), marks.get(a));
            let has = |h: &Tid| own(h) || readable(core, h) || kept.contains_key(h) || not_dropped(h);
            let mut via: BTreeSet<Tid> = w.into_iter().flatten().filter(|(h, x)| x.retain && has(h) && read_then(a, h, x.end)).map(|(h, _)| *h).collect();
            via.extend(old.into_iter().flatten().filter(|h| has(h) && w.and_then(|w| w.get(*h)).is_none_or(|x| x.retain && read_then(a, h, x.end))));
            if !via.is_empty() && kept.get(a) != Some(&via) {
                kept.insert(*a, via);
                grew = true;
            }
        }
        if !grew {
            return kept;
        }
    }
}

/// `blob` without its parts on a kept copy's content (`retention::forget::frozen`).
pub(crate) fn without_frozen(core: &Core, blob: osis_commit::CommitBlob) -> osis_commit::CommitBlob {
    let h = &blob.header;
    let frozen: BTreeSet<usize> = blob.parts.iter().map(|p| p.ai).filter(|ai| h.aspects.get(*ai).is_some_and(|a| crate::retention::forget::frozen(core, &a.tid, &a.ak))).collect();
    if frozen.is_empty() {
        return blob;
    }
    osis_commit::rewrite(&blob, |ai| frozen.contains(&ai))
}

/// Drops the secrets of `lost` things (a notification each) and forgets what only they read; keeps
/// what the rules keep, and erases the held copies (minus `dropped`, the user's) nothing keeps
/// now; of those it still reads, only the secrets above its role (`drop_above`). `rejudge`: a
/// role commit may have changed what the held copies hang on.
fn drop_things(tx: &mut Tx<'_>, lost: Vec<Tid>, dropped: &[Tid], rejudge: bool) -> Result<Vec<Tid>> {
    let (lowered, lost): (Vec<Tid>, Vec<Tid>) = lost.into_iter().partition(|a| readable(tx.core, a));
    for a in &lowered {
        drop_above(tx, a)?;
    }
    let lost = with_unread_below(tx.core, lost);
    if lost.is_empty() && dropped.is_empty() && !(rejudge && !tx.core.ix.kept.is_empty()) {
        return Ok(lowered);
    }
    tx.core.touch();
    // a copy re-granted is a holder's again once a secret came too: with none, a loss would not be
    // judged, and its content would stay with no mark
    let held: Vec<(Tid, BTreeSet<Tid>)> = kept_now(tx.core).into_iter().collect();
    let holder_again = |a: &Tid| readable(tx.core, a) && tx.core.ix.secrets.get(a).is_some_and(ThingEpochs::holds_any);
    let marks: BTreeMap<Tid, BTreeSet<Tid>> = held.iter().filter(|(a, _)| !dropped.contains(a) && !holder_again(a)).cloned().collect();
    let new: BTreeSet<Tid> = lost.iter().copied().collect();
    let kept = keeps(tx.core, &new, &marks);
    // every copy whose mark changes, the ones forgotten below included
    for (a, v) in &held {
        if kept.get(a) != Some(v) {
            tx.core.ix.kept.set(a, &BTreeSet::new());
            tx.txn.remove_local(&[KEPT_COPY, a.as_bytes()].concat(), osis_store::Shred::No)?;
        }
    }
    for (a, v) in &kept {
        if tx.core.ix.kept.set(a, v) {
            let val: Vec<u8> = v.iter().flat_map(|t| t.as_bytes().iter().copied()).collect();
            tx.txn.put_local(&[KEPT_COPY, a.as_bytes()].concat(), &val, osis_store::Shred::No)?;
        }
    }
    let gone: Vec<Tid> = held.iter().map(|(a, _)| *a).filter(|a| !kept.contains_key(a) && (dropped.contains(a) || marks.contains_key(a))).collect();
    let lost: Vec<Tid> = lost.into_iter().chain(gone).collect();
    let held: BTreeMap<Tid, u64> = lost.iter().filter_map(|a| Some((*a, tx.core.ix.secrets.get(a)?.read.held().map(|(e, _)| e.n()).max()?))).collect();
    for a in &lost {
        if tx.core.holds_sync_alone(a) {
            osis_base::costs::count("lost access: sync secrets alone dropped", 1);
        }
        // lowered to sync: its sync secrets stay, so it is kept in a blind store (spec/sync-judgement.md §6
        // Read and unread move, spec/sync-set.md §1); without sync, those whose epoch covers every
        // departure of its own things stay (a claim's, after a grant it cannot read), as do all of a
        // node holding none of its grants: judged by its steps (spec/keys.md §15 Lost access)
        let mut sync = tx.core.ix.secrets.get(a).map(|e| e.role(Role::Sync).clone());
        if let Some(r) = sync.as_mut() {
            // a reading-only secret (a pending commit's box) goes: nothing is read from it yet
            let held: Vec<(osis_crypto::Epoch, bool)> = r.epochs().filter(|(_, i)| i.secret.is_some()).map(|(k, i)| (*k, i.checked().is_some())).collect();
            let stays = sync_staying(tx, a, &held)?;
            for (k, _) in &held {
                if !stays.contains(k) {
                    r.forget(k);
                }
            }
        }
        let sync = sync.filter(|r| r.holds_any());
        let took: Vec<Role> = ROLES.into_iter().filter(|r| *r != Role::Sync || sync.is_none()).collect();
        crate::apply::keys::seal_invalid(tx, a, &took)?;
        #[cfg(debug_assertions)]
        osis_base::trace::note(|| {
            let went = tx.core.ix.secrets.get(a).map_or("none".into(), |e| secrets_brief(e, sync.is_some()));
            let copy = kept.get(a).map_or(String::new(), |v| format!(", read-only copy kept via {}", v.iter().map(Tid::to_string).collect::<Vec<_>>().join(",")));
            format!("lost access {a}: secrets dropped {went}{}{copy}", if sync.is_some() { ", sync kept (unread)" } else { "" })
        });
        match sync {
            Some(r) => {
                // its other roles as a sync holder knows them: what the role parts it still
                // holds give (their rotations' keysets name the head's write keys, spec/sync-store.md §3)
                let mut kept = ThingEpochs::default();
                if let Some(e) = tx.core.ix.secrets.get(a) {
                    for q in ROLES.into_iter().filter(|q| *q != Role::Sync) {
                        *kept.role_mut(q) = e.role(q).listed_only();
                    }
                }
                *kept.role_mut(Role::Sync) = r;
                tx.core.ix.secrets.insert(*a, kept);
            }
            None => {
                tx.core.ix.secrets.remove(a);
            }
        }
        crate::sync::stranded::drop_asks(tx, a, |_| false)?;
        crate::sync::held::forget_thing(tx, a)?;
        // lost by its own leave: the user's act, told nothing
        if !crate::rotation::departures::left_itself(tx.core, a) {
            tx.core.events.notify(crate::Note::lost_access(*a, if kept.contains_key(a) { "lost read access: secrets dropped, a read-only copy kept" } else { "lost read access: secrets and what only they read dropped" }), tx.core.mono);
        }
    }
    let set: BTreeSet<Tid> = lost.iter().copied().collect();
    crate::retention::forget::forget(tx, crate::retention::forget::Scope::Lost(&set), &held)?;
    // kept in a blind store: what its kept unit carries that the node knew as a reader is
    // fetched as a blind store takes it, from every source anew
    for a in &set {
        if tx.core.ix.secrets.contains_key(a) && tx.core.ix.closure.kept(a) {
            crate::flows::pull_anew(tx, a)?;
        }
    }
    // a kept sync role's history (what it supersedes, its names and floor) is what the entries
    // still held say, as a load reads them: those it opened while it read went with the read
    let ak = crate::flows::ak("secrets.0")?;
    for a in &lost {
        if tx.core.ix.secrets.contains_key(a) {
            crate::apply::observe_state(tx, a, &ak)?;
        }
    }
    Ok(lost.into_iter().chain(lowered).collect())
}

/// Lowered on `a` and still reading it: the secrets of each role above its own go, as a node
/// granted only its role now holds none (spec/keys.md §15 Lost access); its content stays.
/// Invariant: what the drop took comes back only by a box applied valid while its roles give
/// that role (`may_take_role`); the invalid boxes that gave it for reading are sealed
/// (`seal_invalid`), as at a loss of read access.
fn drop_above(tx: &mut Tx<'_>, a: &Tid) -> Result<()> {
    let Some(mut e) = tx.core.ix.secrets.get(a).cloned() else { return Ok(()) };
    tx.core.touch();
    let above: Vec<Role> = [Role::Write, Role::Admin].into_iter().filter(|q| !may_hold(tx.core, a, *q)).collect();
    crate::apply::keys::seal_invalid(tx, a, &above)?;
    for q in above {
        *e.role_mut(q) = e.role(q).listed_only();
    }
    #[cfg(debug_assertions)]
    osis_base::trace::note(|| format!("lowered on {a}: secrets above its role dropped"));
    tx.core.ix.secrets.insert(*a, e);
    Ok(())
}

/// `lost` and each thing minted below one of them, transitively, that the node does not read now
/// (`readable`): it read it through the record grant of a lost thing, so it goes with them
/// (spec/keys.md §15 Lost access; a sync role on it keeps its sync secrets). A thing it
/// reads stops the walk. O(the things below the lost things down to those it reads).
fn with_unread_below(core: &Core, mut lost: Vec<Tid>) -> Vec<Tid> {
    let mut seen: BTreeSet<Tid> = lost.iter().copied().collect();
    let mut work = lost.clone();
    while let Some(a) = work.pop() {
        for c in core.ix.held.mint_admin_of(&a).copied().collect::<Vec<_>>() {
            if readable(core, &c) || !seen.insert(c) {
                continue;
            }
            lost.push(c);
            work.push(c);
        }
    }
    lost
}

/// Which lost things `Engine::forget_lost` drops.
#[derive(Clone, Copy, Debug)]
pub enum LostScope<'a> {
    /// Every held thing this node lost read access to.
    All,
    /// An app driving the engine alone (`Engine::role_duties`): every held thing whose drop is
    /// due (`Engine::lost_due`; no complete pass is waited for, there being no sync), and the
    /// kept copies judged again where their marks moved (`Engine::copies_due`).
    Due,
    /// Those of these things this node lost read access to (sync's `Life` per thing once its
    /// pass is done; a self-removal's `removal_done` per thing, so one placed never takes
    /// another still waiting).
    Only(&'a [Tid]),
    /// The kept copies judged again (`Engine::copies_due`).
    Copies,
    /// The user drops these kept copies (`Engine::kept_copies`).
    Kept(&'a [Tid]),
}

/// The things whose roles reach `a` (`reaches`): `a`, its record chain, and the holders of an
/// grant on any of them, transitively: where a role commit that took `a` from
/// this node was written.
fn reaching(core: &Core, a: &Tid) -> BTreeSet<Tid> {
    let mut seen = BTreeSet::from([*a]);
    let mut work = vec![*a];
    while let Some(t) = work.pop() {
        let up = core.record_chain(&t).filter_map(|s| s.thing()).chain(core.grant_holders(&t).into_iter().map(|(m, _)| m));
        for m in up.collect::<Vec<_>>() {
            if seen.insert(m) {
                work.push(m);
            }
        }
    }
    seen
}

/// Whether what this node holds says it lost `a` (spec/keys.md §15 Lost access: a node that learns it
/// lost read access): a grant of it, a held link key, a thing it reads or the public (every
/// party's, so this node's too: spec/permissions.md §1.2) ended or lowered on a thing whose roles
/// reach `a` (`reaching`), or reading-only secrets of it outlived their source commit, or
/// its role commits show it a role on `a` (`role_here`: they show what it may hold).
fn loss_seen(core: &Core, a: &Tid) -> bool {
    let ts = now_ts(core);
    // reading-only secrets whose source commit is judged no more (dropped as bad input): what
    // made them readable is gone
    let stale = core.ix.secrets.get(a).is_some_and(|e| ROLES.iter().any(|r| e.role(*r).epochs().any(|(_, i)| i.sources().any(|u| !core.waits.read_any(&u.commit)))));
    // a grant of ours or the public's ended, or lowered (to sync: it stays alive) on a thing
    // reaching `a`
    stale || role_here(core, a).is_some() || reaching(core, a).iter().any(|x| core.timelines().on(x).is_some_and(|on| on.holders_gone(ts).keys().chain(on.holders_lowered(ts).iter()).any(|h| *h == Tid::PUBLIC || was_ours(core, h))))
}

/// Whether held thing `a` is lost and its drop is this trigger's (spec/keys.md §15 Lost access): lost
/// (`judge`), with no own self-removal behind it still waiting (`removal_done` drops those) and
/// not by an `until` passing alone (heard out first, `Leaving::timed`).
fn due_now(tx: &mut Tx<'_>, a: &Tid) -> Result<bool> {
    if !loss_seen(tx.core, a) || judge(tx, vec![*a])?.is_empty() || lost_by_time(tx.core, a) {
        return Ok(false);
    }
    Ok(!own_leaving(tx, a)?.iter().any(|c| tx.core.ix.held_wait.contains(c)))
}

/// Whether this node lost read on `a` (spec/keys.md §15 Lost access): its roles there, by the
/// grants as held, give no read, and it holds what they no longer give (`judge`: the loss
/// stands, its drop maybe waiting for a pass). A grantee before its grant holds nothing over.
pub(crate) fn read_lost(tx: &mut Tx<'_>, a: &Tid) -> Result<bool> {
    Ok(held_role(tx.core, a) < Some(Role::Read) && !judge(tx, vec![*a])?.is_empty())
}

/// Whether held thing `a` is lost by an `until` passing alone, no own self-removal behind it
/// (`Leaving::timed`, `timed_loss`): a thing let go is none, before its release as at it.
fn timed_now(tx: &mut Tx<'_>, a: &Tid) -> Result<bool> {
    Ok(!judge(tx, vec![*a])?.is_empty() && timed_loss(tx.core, a) && own_leaving(tx, a)?.is_empty())
}

/// The held copies' marks judged now differ from the marks kept (`keeps`): a role commit moved
/// what a copy hangs on, with no drop to judge it.
fn copies_moved(core: &Core) -> bool {
    if core.ix.kept.is_empty() {
        return false;
    }
    let holder_again = |a: &Tid| readable(core, a) && core.ix.secrets.get(a).is_some_and(ThingEpochs::holds_any);
    let held = kept_now(core);
    let marks: BTreeMap<Tid, BTreeSet<Tid>> = held.iter().filter(|(a, _)| !holder_again(a)).map(|(a, v)| (*a, v.clone())).collect();
    keeps(core, &BTreeSet::new(), &marks) != held
}

/// The kept copies, each with the holders it hangs on.
fn kept_now(core: &Core) -> BTreeMap<Tid, BTreeSet<Tid>> {
    core.ix.kept.iter().map(|(a, v)| (*a, v.iter().copied().collect())).collect()
}

fn drop_scope(tx: &mut Tx<'_>, scope: LostScope<'_>) -> Result<Vec<Tid>> {
    let (cands, rejudge): (Vec<Tid>, bool) = match scope {
        LostScope::All => (tx.core.ix.secrets.keys().copied().collect(), true),
        LostScope::Only(xs) => (xs.to_vec(), false),
        LostScope::Kept(_) => (Vec::new(), false),
        LostScope::Copies => (Vec::new(), true),
        LostScope::Due => {
            let mut due = Vec::new();
            for a in tx.core.ix.secrets.keys().copied().collect::<Vec<_>>() {
                if due_now(tx, &a)? {
                    due.push(a);
                }
            }
            (due, copies_moved(tx.core))
        }
    };
    let lost = judge(tx, cands)?;
    let dropped = match scope {
        LostScope::Kept(xs) => xs,
        _ => &[],
    };
    let things = drop_things(tx, lost, dropped, rejudge)?;
    // a loss ends with the last secret of its thing: one learned again later is judged afresh
    // and waits its own complete pass (spec/keys.md §15 When it learns it)
    for a in &things {
        let c = crate::sync::held::Cause::Lost(*a);
        if !tx.core.ix.secrets.contains_key(a) && tx.core.ix.cause_at.remove(&c).is_some() {
            tx.txn.remove_local(&c.key(), osis_store::Shred::No)?;
        }
    }
    prune_timed(tx)?;
    Ok(things)
}

/// What this node lost read access to and leaves to node-sync (`Engine::lost_leaving`): through
/// its own self-removals, or by an `until` passing alone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Leaving {
    /// Each thing lost through own self-removals, and the self-removals behind it.
    pub things: BTreeMap<Tid, BTreeSet<osis_base::CommitId>>,
    /// Each thing lost by the time alone (`lost_by_time`, no self-removal behind it) and when it
    /// was first judged so (engine ms): dropped once node-sync has heard its units out, or
    /// `LOST_HEARD_WAIT_MS` after that time.
    pub timed: BTreeMap<Tid, u64>,
    /// When to look again (engine ms): a thing with a self-removal behind it, kept now by a
    /// pending grant, may become lost as that grant ages out; a timed one's wait ends.
    pub recheck_at: Option<u64>,
}

/// A loss by an `until` alone, as `Engine::lost_timed` judges it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimedLoss {
    /// When it drops whatever is heard (`LOST_HEARD_WAIT_MS` after it was first judged).
    pub wait_end: osis_base::Time,
    /// Each unit of the thing read here, and whether a complete pass of it begun after the
    /// loss was first judged ended.
    pub ids: Vec<(crate::sync::Unit, bool)>,
}

impl Engine {
    /// Drops the secrets of things this node lost read access to, and of what it reached only
    /// through them, and forgets every thing it no longer reads by another path
    /// (spec/keys.md §15 Lost access), with a notification per thing. Returns them.
    pub fn drop_lost_secrets(&mut self) -> Result<Vec<Tid>> {
        self.forget_lost(LostScope::All)
    }

    /// The held things this node lost read access to with its own self-removals
    /// (`departures_with_own`) behind a departure from them. The trigger leaves them; node-sync
    /// drops each (`LostScope::Only`) once its self-removals are placed. From stored state only,
    /// so a restart between a self-removal and its drop finds them.
    pub fn lost_leaving(&mut self) -> Result<Leaving> {
        self.run(|tx| {
            let all: Vec<Tid> = tx.core.ix.secrets.keys().copied().collect();
            let lost = judge(tx, all)?;
            let mut out = Leaving::default();
            let again = |out: &mut Leaving, t: u64| out.recheck_at = Some(out.recheck_at.map_or(t, |x| x.min(t)));
            for a in lost {
                let own = own_leaving(tx, &a)?;
                if !own.is_empty() {
                    out.things.insert(a, own);
                } else if timed_loss(tx.core, &a) {
                    let since = timed_since(tx, a)?;
                    out.timed.insert(a, since);
                    again(&mut out, since.saturating_add(LOST_HEARD_WAIT_MS));
                }
            }
            prune_timed(tx)?;
            Ok(out)
        })
    }

    /// Whether held thing `a`'s drop is due (spec/keys.md §15 Lost access): this node
    /// lost read access to it by every path (no pending grant keeping it), no own
    /// self-removal behind it still waits for sync (`removal_done`), and not by an `until`
    /// passing alone. A value of the state, read without a transaction, so a follower (sync's
    /// `Life`, one key per held thing) is due again when anything it read moves; the memo clock is
    /// read up to the next `until` on the things reaching `a`, so an `until` passing wakes it.
    pub fn lost_due(&mut self, a: &Tid) -> Result<bool> {
        let reach = reaching(&self.core, a);
        for x in &reach {
            self.core.roster_of(x);
        }
        // the roles at now it reads (`loss_seen`, `judge`) hold until the clock reaches the next
        // `until` or role commit on what reaches `a`
        let _horizon = self.core.bound_to_horizon(reach.into_iter());
        let a = *a;
        let due = self.core.ix.secrets.contains_key(&a) && self.read(|tx| due_now(tx, &a))?;
        // a loss judged afresh once it ends: a later one waits its own pass (`lost_passed`); a
        // loss by an `until` alone keeps its place (`lost_timed` waits on its pass too)
        if !due && !self.read(|tx| timed_now(tx, &a))? {
            self.judge_cause(crate::sync::held::Cause::Lost(a), false)?;
        }
        Ok(due)
    }

    /// Whether held thing `a`'s drop is due once its things are released (`Engine::released`):
    /// due (`lost_due`), or lost by an `until` that passed (`lost_timed`), whose wait for its sync
    /// IDs heard out ends there, a released thing's units being synced no more (`opened_ids`). A
    /// loss waiting on own self-removals waits on: they reach peers first. A thing merely let go
    /// loses no role (`timed_now`): its release drops it. Read as `lost_due` is.
    pub fn lost_at_release(&mut self, a: &Tid) -> Result<bool> {
        let reach = reaching(&self.core, a);
        for x in &reach {
            self.core.roster_of(x);
        }
        let _horizon = self.core.bound_to_horizon(reach.into_iter());
        let a = *a;
        Ok(self.core.ix.secrets.contains_key(&a) && self.read(|tx| Ok(due_now(tx, &a)? || timed_now(tx, &a)?))?)
    }

    /// Held thing `a` lost by an `until` passing alone, no own self-removal behind it
    /// (spec/keys.md §15 An `until` passing, `Leaving::timed`): when it drops anyway (`LOST_HEARD_WAIT_MS`
    /// after its loss was first judged, the `T/` record), and per unit of it read here whether
    /// a complete pass begun after that ended (`lost_passed`'s place, whose pass this wants).
    /// A value of the state read with the memo clock up to the next `until` on the things
    /// reaching `a`, as `lost_due` is. None for any other thing.
    pub fn lost_timed(&mut self, a: &Tid) -> Result<Option<TimedLoss>> {
        for x in reaching(&self.core, a) {
            self.core.roster_of(&x);
        }
        let a = *a;
        if !self.core.ix.secrets.contains_key(&a) || !self.read(|tx| timed_now(tx, &a))? {
            return Ok(None);
        }
        let since = self.run(|tx| timed_since(tx, a))?;
        let place = self.judge_cause(crate::sync::held::Cause::Lost(a), true)?;
        let ids = self.opened_ids(&a)?.into_iter().map(|s| (s, self.passed_after(std::iter::once(&s), place))).collect();
        Ok(Some(TimedLoss { wait_end: osis_base::Time(since.saturating_add(LOST_HEARD_WAIT_MS)), ids }))
    }

    /// Whether a complete pass of each unit of `a` opened here (`opened_ids`) began after the loss
    /// (spec/keys.md §15 Lost access: a node that loses read keeps syncing until it
    /// completes a pass after the cause, then judges again): after the place this node first
    /// judged it lost at (`Cause::Lost`, noted here when sync's `Life` asks, `lost_due` holding;
    /// forgotten by `lost_due` once it does not), so role commits arriving later never hold the
    /// drop off. True with none read.
    pub fn lost_passed(&mut self, a: &Tid) -> Result<bool> {
        let since = self.judge_cause(crate::sync::held::Cause::Lost(*a), true)?;
        let ids = self.opened_ids(a)?;
        Ok(self.passed_after(ids.iter(), since))
    }

    /// The units of `a` this node syncs and opens (`ThingSync::opened`: read, or its thing unit
    /// followed as a stub, where the role commits behind a loss come; never a kept unit, whose
    /// pass is never noted): in the sync set, or left the node closure and not released yet
    /// (its units wait to stop by the release's timing, spec/sync-set.md §3 Stopping, so its own
    /// writes there are served first). None once released or sourced away, whatever secrets of
    /// it are held, as no pass of them comes (spec/keys.md §15 Lost access: a node syncing none
    /// drops at once).
    pub(crate) fn opened_ids(&mut self, a: &Tid) -> Result<Vec<crate::sync::Unit>> {
        if !self.in_sync_things(a)? && !self.core.ix.closure.left().contains_key(a) {
            return Ok(Vec::new());
        }
        Ok(self.thing_sync(a)?.opened())
    }

    /// Drops `a` if this node lost read access to it (`LostScope::Only`): sync's `Life` once
    /// `lost_due` and `lost_passed` hold. Whether it dropped.
    pub fn drop_lost(&mut self, a: &Tid) -> Result<bool> {
        Ok(!self.forget_lost(LostScope::Only(&[*a]))?.is_empty())
    }

    /// Whether a held copy's marks moved with no drop to judge them (`LostScope::Copies`): a
    /// stamped read, so a follower is due again when a role commit moves what a copy hangs on.
    pub fn copies_due(&self) -> bool {
        copies_moved(&self.core)
    }

    /// Judges the held copies' marks again (`copies_due`): a copy whose way now says erase goes.
    pub fn rejudge_copies(&mut self) -> Result<()> {
        self.forget_lost(LostScope::Copies).map(|_| ())
    }

    /// Whether `role_duties` has a drop to make now (`lost_due` of any held thing, or
    /// `copies_due`). O(held things).
    pub fn role_duties_due(&mut self) -> Result<bool> {
        for a in self.held_things() {
            if self.lost_due(&a)? {
                return Ok(true);
            }
        }
        Ok(self.copies_due())
    }

    /// The lost-access drop for an app driving the engine alone (spec/keys.md §15 Lost access): drops
    /// each held thing whose drop is due (`lost_due`) and judges the kept copies again
    /// (`copies_due`), forgetting what only the dropped read. With no sync there is no complete
    /// pass to wait for (`lost_passed`, which sync's `Life` adds). Call it after ingesting and at
    /// the memo clock's wake (`clock_next`). Returns the things dropped.
    pub fn role_duties(&mut self) -> Result<Vec<Tid>> {
        self.forget_lost(LostScope::Due)
    }

    /// The things whose read-only copy this node keeps (spec/keys.md §16, Retain): no secret, no
    /// sync, no write; `get` and the rest still read what it held.
    pub fn kept_copies(&self) -> Vec<Tid> {
        self.core.ix.kept.keys().copied().collect()
    }

    /// Whether a client of this node, `thing`, reads `t` as a kept copy (notes/client-port.md §3):
    /// it is a holder the copy hangs on, or an app of the account, holding a role on the account
    /// that is its mint admin, with a role now on such a holder (through a holder that is itself
    /// kept, too).
    /// Invariant: a copy is the account's: a role on a holder alone, as one of the holders
    /// the account holds a role through, reads nothing of it, nor does any other client; no write role follows.
    pub fn copy_readable_by(&self, thing: &Tid, t: &Tid) -> bool {
        copy_readable_by(&self.core, thing, t)
    }

    /// Drops lost things (`scope`): the things dropped.
    pub fn forget_lost(&mut self, scope: LostScope<'_>) -> Result<Vec<Tid>> {
        self.run(|tx| drop_scope(tx, scope))
    }
}

/// Debug builds: the secrets `e` holds per role, as `read[3,4]`; `keep_sync`: its sync ones stay.
#[cfg(debug_assertions)]
pub(crate) fn secrets_brief(e: &ThingEpochs, keep_sync: bool) -> String {
    let roles: Vec<String> = ROLES.iter().filter(|r| !(keep_sync && **r == Role::Sync)).filter_map(|r| {
        let ns: Vec<String> = e.role(*r).epochs().filter(|(_, i)| i.secret.is_some()).map(|(ep, i)| format!("{}{}", ep.n(), if i.checked().is_some() { "" } else { "?" })).collect();
        (!ns.is_empty()).then(|| format!("{}[{}]", format!("{r:?}").to_lowercase(), ns.join(",")))
    }).collect();
    if roles.is_empty() { "none".into() } else { roles.join(" ") }
}

/// Debug builds (`Engine::why_role`): `Engine::lost_due`'s judgement of `a` read without its
/// side effects, clause by clause (`due_now`, `timed_now`).
#[cfg(debug_assertions)]
pub(crate) fn explain_due(tx: &mut Tx<'_>, a: &Tid) -> Result<String> {
    let Some(e) = tx.core.ix.secrets.get(a).cloned() else { return Ok("not due: no secrets of it held".into()) };
    let over = over_held(tx, a)?;
    let lost = !judge(tx, vec![*a])?.is_empty();
    let core = &*tx.core;
    let seen = loss_seen(core, a);
    let timed = lost_by_time(core, a);
    let mut out = format!("held {}; over-held (a secret no role covers) {over}; loss seen {seen}; judged lost {lost}", secrets_brief(&e, false));
    if lost {
        out.push_str(&format!("; by an until alone {timed}"));
    }
    if over && !lost {
        out.push_str(" (kept by a pending grant reaching it, `judge`)");
    }
    let leaving = own_leaving(tx, a)?;
    let waiting: Vec<String> = leaving.iter().filter(|c| tx.core.ix.held_wait.contains(c)).map(|c| format!("{c:?}")).collect();
    if !leaving.is_empty() {
        out.push_str(&format!("; own self-removals behind it {}, waiting for sync {waiting:?}", leaving.len()));
    }
    let due = due_now(tx, a)?;
    let timed_due = timed_now(tx, a)?;
    out.push_str(&match (due, timed_due) {
        (true, _) => "; DUE (sync drops it once a complete pass after the cause ends: `lost_passed`)".to_string(),
        (false, true) => "; not due: lost by an until alone, left to sync (`lost_timed`)".to_string(),
        (false, false) if !over => "; not due: its roles cover every secret held".to_string(),
        (false, false) if !seen => "; not due: nothing held says it lost it (no ended or lowered grant of ours reaching it, no role shown)".to_string(),
        (false, false) if !lost => "; not due: kept (above)".to_string(),
        (false, false) => "; not due: an own self-removal behind it waits for sync (`removal_done`)".to_string(),
    });
    Ok(out)
}

/// `Engine::copy_readable_by` over the stamped state.
pub(crate) fn copy_readable_by(core: &crate::engine::State, thing: &Tid, t: &Tid) -> bool {
    if !crate::retention::forget::is_copy(core, t) {
        return false;
    }
    let a = *t;
    let app = core.mint_admin(thing).is_some_and(|p| core.role_now(thing, &p).is_some());
    let mut seen = BTreeSet::from([a]);
    let mut todo = vec![a];
    while let Some(x) = todo.pop() {
        for h in core.ix.kept.get(&x).into_iter().flatten() {
            if h == thing || (app && core.role_now(thing, h) >= Some(Role::Read)) {
                return true;
            }
            if seen.insert(*h) {
                todo.push(*h);
            }
        }
    }
    false
}
