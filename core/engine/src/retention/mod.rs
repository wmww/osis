//! Retention (spec/history.md §1-§12; spec/crdt.md §4.7, §4.8, §8). Principle: every drop that
//! is not expiry or purge is a right holder's valid covering snapshot; a node without
//! write drops nothing on its own but expired content. Here: when a body was replaced, judged from
//! the held set when asked (for keep-for-D, `bounds`), purge on replace (`replace`: the replacing writer's cover, covered
//! bodies dropped at every node), expiry at T (the body kept as its leftover), purge requests
//! judged by perm at the request's time (also against deltas arriving later), compaction
//! snapshots and the covered test. node-sync judges what to delete at peers and what to re-snapshot from the commit
//! index (parts with no body, `Meta::body_gone`, `covered`), so no queue is kept here.
//!
//! Here: bodies dropping and coming back, leftovers, what runs on apply and as the clock passes.
//! `purge`: purge requests. `pending`: parts held while their commit waits. `snapshot`: compaction.
//! `history`: the one door to what history keeps of a body. `bounds`: a body's keep bound, when
//! it was replaced, and liveness. `replace`: purge on
//! replace. `leftover`: the rows.
//!
//! Each part of a body is judged on its own: its keep bound by its own aspect (`bounds::part_keep`),
//! whether it is live by its own writes (`replace::replaced`); a part drops alone, and the blob is
//! rewritten without it (`drop_part_for`).

use crate::engine::{Core, State, DropFor, Dropped, Engine, Hold, Missing, Owned, Tx};
use crate::error::{Error, Result};
use crate::events::{Cause, Event};
use osis_commit::{Header, Kind};
use osis_base::memo::Memo;
use osis_base::{Ak, CommitId, Tid};
use osis_crdt::Fragment;
use osis_schema::core_types::is_role_class;
use osis_store::Shred;
use std::collections::BTreeSet;

pub(crate) mod bounds;
pub mod compact;
pub(crate) mod history;
pub(crate) mod dating;
pub(crate) mod leaving;
pub(crate) mod leftover;
mod pending;
pub(crate) mod purge;
pub(crate) mod release;
pub(crate) mod replace;
pub(crate) mod resnapshots;
pub(crate) mod snapshot;
pub(crate) mod destroy;
pub(crate) mod drops;
pub(crate) mod needed;
pub use destroy::{Goes, Minting, Order, highest};
/// A request's point in a `Goes` (`ts`, author, commit ID).
pub use osis_perm::Point;
pub(crate) mod forget;
pub mod freed;
pub(crate) mod memory;
pub(crate) mod names;
pub(crate) mod gone;
pub(crate) mod handed;
pub(crate) use snapshot::snapshot_state;
#[cfg(test)]
pub(crate) use snapshot::write_snapshot;

pub(crate) use replace::settle_none;
pub(crate) use pending::{carries_gone, verify_waiting, emptied, forget_joined_leftovers, forget_waiting_leftovers, pending_drops, stripped_joined, take_parts, waiting_stripped};
pub(crate) use gone::{SortedOwned, off_gone, persist_gone, sorted_owns};
use gone::{list_gone, sorted_owner};
use pending::strip_pending;
pub(crate) use purge::{check_request, known_purged, lasting, note_requests, purged_by, rejudge_purges, requests_resting_on};
pub(crate) use snapshot::covered;
pub(crate) use bounds::{Killed, mark_killed, mark_bounded};

crate::engine::group::derived! {
shared
/// What retention derives from the held set.
pub(crate) struct Derived {
    /// What a waiting snapshot part carries, per (commit, part index), as a held snapshot's
    /// bound (`snapshot::Carried`; `None`: no snapshot it can join): decoded once while
    /// its commit waits (`pending`).
    waiting_carried: Memo<(CommitId, usize), Option<snapshot::Carried>> = "waiting snapshot: bound",
    /// `history::of` per aspect: its setting timeline.
    setting_timelines: Memo<(Tid, Ak), history::Kept> = "setting timeline",
    /// `snapshot::covered` per (cover, body, aspect): a verdict reads it.
    covers: Memo<(CommitId, CommitId, Tid, Ak), Option<bool>> = "covered",
}
}

/// A signal delta's keep bound, wall ms (spec/history.md §7 Signals): any body's keep at least
/// (`bounds::part_keep`), replaced when written; `None`: kept for good.
pub(crate) fn signal_bound(core: &State, h: &Header, a: &osis_commit::AspectEntry) -> Option<u64> {
    let t = history::of(core, &a.tid, &a.ak).leaves(h.ts, Some(h.ts)).max(osis_commit::retention::purge_keep_until(h).unwrap_or(0));
    (t < osis_commit::FOREVER).then_some(t)
}

/// Whether part `ai` of `h` is a signal's past its keep bound at wall ms `now` (spec/history.md §7
/// Signals): past every bound, so no read shows it and no copy of it is taken; only a setting
/// heard later that puts it back in history (one stamped before it left) makes it missing again,
/// fetched back (the drop table).
pub(crate) fn past_signal_bound(core: &Core, h: &Header, ai: usize, now: u64) -> bool {
    h.aspects.get(ai).filter(|a| a.ak.signal()).and_then(|a| signal_bound(core, h, a)).is_some_and(|t| t <= now)
}

/// The part index of `(tid, ak)` in known commit `c`.
fn aspect_index(core: &crate::engine::State, c: &CommitId, tid: &Tid, ak: &Ak) -> Option<usize> {
    core.ix.commits.get(c)?.aspect(tid, ak)
}

/// The part index of `(tid, ak)` in known commit `c` and its header (`UnknownCommit`: not
/// known with that aspect).
fn known_part(core: &State, c: &CommitId, tid: &Tid, ak: &Ak) -> Result<(usize, std::sync::Arc<osis_commit::Header>)> {
    let m = core.ix.commits.get(c).ok_or(Error::UnknownCommit(*c))?;
    Ok((m.aspect(tid, ak).ok_or(Error::UnknownCommit(*c))?, m.header.clone()))
}

/// Whether the bodies of `(tid, ak)` have a relative keep bound (spec/history.md §3 Accessible history): only then is
/// when a body was replaced asked (`bounds::part_replaced_at`).
pub(crate) fn bounded(core: &State, tid: &Tid, ak: &Ak) -> bool {
    history::of(core, tid, ak).dated()
}

/// The part of `(tid, ak)` in held commit `c` that stands for its body there (`Meta::aspect`),
/// if held (`Meta::holds`: a late part still to arrive is not).
pub(crate) fn held_part(core: &State, c: &CommitId, tid: &Tid, ak: &Ak) -> Option<usize> {
    let m = core.ix.commits.get(c)?;
    m.aspect(tid, ak).filter(|ai| m.holds(*ai))
}

/// Drops the delta of aspect `ai` of `c` from its body (spec/history.md §8): the commit is kept
/// without it (same header), the aspect rebuilt
/// shredded (node-sync deletes it at peers, judged from
/// `Meta::body_gone`). A bare leftover stays for un-merge (spec/crdt.md §4.6) but past its
/// expiry, when a held snapshot covers it (`drops_as_covered`); one whose own writes live
/// (`Hold::Leftover::own_live`) is dropped as a whole body.
pub(crate) fn drop_part(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<()> {
    drop_part_for(tx, c, ai, DropFor::Other)
}

/// Whether a cover may drop part `ai` of commit `c` (`m`; spec/history.md §8): not dropped, not
/// of a role commit, which nothing covers (spec/commits.md §2 Snapshot), and a body, a leftover whose own writes live
/// (`Hold::Leftover::own_live`) or an own-gone leftover past its expiry (gone for good, its writes
/// in the coverer). A purge's bare leftover stays: the purge may fall and its writes come back.
/// The one judgment of which parts a cover drops: the drop (`drop_part_for`,
/// `Engine::droppable_if_covered`) and the compaction trigger's count (`compact::candidates`)
/// both ask it, so the trigger never counts a body its own snapshot leaves.
pub(crate) fn drops_as_covered(m: &crate::engine::Meta, ai: usize, now: u64) -> bool {
    !m.is_dropped(ai) && !m.view.kind.is_role() && (!m.own_gone(ai) || m.header.ends(ai).is_some_and(|t| t <= now))
}

/// Whether this node keeps held part `(tid, ak)` of `c` under cover `s` though `s` covers it:
/// `s` is another node's own cover at a removal (`others_own_cover`), or `c` is a delta this node
/// wrote none of whose writes is dead (`bounds::dead`), which drops only under a cover it wrote
/// (spec/sync-compaction.md §1 own bodies). The one judgment: the covered drops
/// (`Engine::covered_drops`) and the compaction trigger's count (`compact::covered_already`) ask it.
pub(crate) fn own_kept_under(tx: &mut Tx<'_>, s: &CommitId, c: &CommitId, tid: &Tid, ak: &Ak) -> Result<bool> {
    if others_own_cover(tx.core, s) {
        return Ok(true);
    }
    let own = |x: &CommitId| tx.core.ix.commits.get(x).is_some_and(|m| m.origin == crate::events::Origin::Local);
    if !own(c) || own(s) || tx.core.ix.commits.get(c).is_none_or(|m| m.view.kind.is_compaction()) {
        return Ok(false);
    }
    // as `Engine::replaced`: a part not held, or bare, is never replaced
    let Some(ai) = held_part(tx.core, c, tid, ak) else { return Ok(true) };
    if tx.core.ix.commits.get(c).is_none_or(|m| m.own_gone(ai)) {
        return Ok(true);
    }
    Ok(!bounds::dead(tx, c, ai)?)
}

/// Whether `s` is another node's own cover at a removal (its header's marker, spec/wire.md §4
/// field 12; spec/validity.md §1.7, Own cover). It stands on that removal, which may fall (its
/// author removed by an admin that never received it), so only the node that wrote it drops a
/// body under it (spec/history.md §5 Covered), whether or not the removal is held yet: every other
/// holder keeps what it held as before.
pub(crate) fn others_own_cover(core: &State, s: &CommitId) -> bool {
    core.ix.commits.get(s).is_some_and(|m| m.view.own_cover && m.origin != crate::events::Origin::Local)
}

/// `drop_part`, saying why.
pub(super) fn drop_part_for(tx: &mut Tx<'_>, c: &CommitId, ai: usize, why: DropFor) -> Result<()> {
    if drop_body(tx, c, ai, why)? && let Some(a) = tx.core.ix.commits.get(c).and_then(|m| m.header.aspects.get(ai).cloned()) {
        crate::apply::rebuild(tx, &a.tid, &a.ak)?;
    }
    Ok(())
}

/// `drop_part_for` but the rebuild: whether the aspect's state is to be rebuilt. A snapshot
/// dropped other than as covered carries nothing: the parts dropped under it alone are missing
/// again, by their drop verdicts (`drops`).
fn drop_body(tx: &mut Tx<'_>, c: &CommitId, ai: usize, why: DropFor) -> Result<bool> {
    tx.core.touch();
    let Some(mut m) = tx.core.ix.commits.get(c).cloned() else { return Ok(false) };
    let Some(a) = m.header.aspects.get(ai).cloned() else { return Ok(false) };
    // a part judged invalid drops as invalid, whatever else asks (spec/history.md §10): it
    // stays at peers and comes back once valid. As covered, a memory one would be forgotten,
    // and a holder judging it valid again would find it gone for good
    let why = if why == DropFor::Cover && goes_invalid(tx.core, c, &m, ai) { DropFor::Invalid } else { why };
    let invalid = why == DropFor::Invalid;
    // a bare leftover stays but past its expiry under a cover, or while invalid: then it gives
    // nothing; a signal's gives nothing ever, and goes at its keep bound
    let leftover = invalid || why == DropFor::Destroyed || why == DropFor::Cover && drops_as_covered(&m, ai, tx.now().0) || a.ak.signal();
    if m.is_dropped(ai) || (m.own_gone(ai) && !leftover) {
        return Ok(false);
    }
    // its keep-at-least bound, judged while it is held: peers delete it `MAX_DRIFT` past
    let keep = if why == DropFor::Cover { bounds::part_keep(tx, c, &a.tid, &a.ak)? } else { 0 };
    let peer_delete_from = bounds::peer_delete_from(keep);
    // what its drop as covered rests on: when it was replaced (spec/history.md §4 Fetched back)
    let dated = if why == DropFor::Cover { bounds::drop_date(tx, c, ai)? } else { None };
    // a setting dropped as covered stays in its thing's timeline, its entries kept with the drop
    // (spec/history.md §3 In force); dropped otherwise, it is none
    let mut setting = None;
    if a.ak.as_str() == osis_commit::retention::RETENTION {
        match why {
            DropFor::Cover => setting = tx.core.ix.retention.get(&a.tid).and_then(|l| l.iter().find(|(p, _)| p.commit == *c).map(|(p, s)| (p.ts, s.clone()))),
            _ => crate::apply::validity::forget_setting(tx.core, &a.tid, c),
        }
    }
    let k = (a.tid, a.ak.clone());
    // a stripped part's body is its leftover: read below as the held body, forgotten after
    let stripped = m.stripped(ai);
    // the held valid snapshots covering it: their copies of its writes stay its writes
    // (an invalid body's writes are none of the state's, whatever carries copies of them)
    // (a gone delta's writes no body carries: nothing covers it)
    let gone = why == DropFor::Other && is_gone(tx.core, c, ai);
    // a held memory part purged: what it superseded may come back (turning invalid:
    // `apply::validity`)
    if m.view.memory && m.holds(ai) && gone {
        memory::fell(tx, &a.tid, &a.ak);
    }
    let snaps: Vec<CommitId> = if invalid || gone || why == DropFor::Destroyed { Vec::new() } else { tx.core.held_snapshots(&k).map(|x| x.1).filter(|s| s != c).collect() };
    let mut covered_by = BTreeSet::new();
    for s in snaps {
        if covered(tx, &s, c, &a.tid, &a.ak)? == Some(true) {
            covered_by.insert(s);
        }
    }
    // as covered only under a coverer, which carries its writes (an expired leftover too)
    if why == DropFor::Cover && covered_by.is_empty() {
        return Ok(false);
    }
    // a valid fire's references leave the index with it: O(the fire), no rebuild
    let fire = a.ak.signal() && m.holds(ai) && m.valid_at(ai) && crate::engine::refs::indexed(&a.ak);
    let mut fire_refs = crate::engine::refs::Delta::default();
    if fire {
        crate::apply::each_held_piece(tx, c, ai, &mut |_, f| {
            fire_refs.add(&f, -1);
            Ok(())
        })?;
    }
    // what it links joins its thing's freed set first; an invalid body's stays at peers with its
    // pieces, a refetch source (spec/history.md §10)
    if !invalid {
        freed::free_part(tx, c, ai)?;
    }
    // as covered the state keeps its value (its coverer carries the body's writes): the rows
    // holding the body go shredded, read while it is held (`apply::shred_covered`); while the
    // aspect's gone list changed in this transaction the rebuild below strips carriers
    let in_place = why == DropFor::Cover && !a.ak.signal() && !tx.core.work.gone.contains(&k);
    if in_place {
        crate::apply::shred_covered(tx, c, ai, &a.tid, &a.ak)?;
    }
    if stripped {
        leftover::remove(tx, &a.tid, &a.ak, c, ai)?;
    }
    // a part missing (again) and dropped is dropped, as an open reads it: received
    m.set_hold(ai, Hold::Dropped(Dropped { covered_by, why, peer_delete_from, dated, setting, superseded: false, strips: false }));
    if osis_schema::core_types::is_addenda(a.ak.as_str()) {
        crate::apply::validity::forget_addendum_body(tx.core, c, &a.tid);
    }
    if let Some(blob) = tx.get_commit(c)? {
        let rest = osis_commit::rewrite(&blob, |x| x == ai);
        tx.put_commit(c, &rest, &m, Shred::Yes, None)?;
    }
    tx.core.put_meta(*c, m);
    crate::apply::forget_snapshot(tx.core, &a.tid, &a.ak, c);
    crate::keys::forget_part(&mut tx.core.ix, c, a.ak.as_str());
    // the one path (notes/engine-validity.md, Flips against dropped data): the aspect is rebuilt from what is
    // held now, shredded (every local copy of the body goes,
    // spec/history.md §8). A valid snapshot dropped vouches no more for invalid deltas' writes
    // it carried (spec/validity.md §2.6). A destroyed thing's aspects rebuild once, after its last part (`retention::destroy`).
    // An invalid part gave nothing (`apply::rebuilt`): its drop leaves the state as it is.
    if a.ak.signal() {
        crate::engine::refs::note(tx, &a.tid, &a.ak, fire_refs)?;
        return Ok(false);
    }
    Ok(!(why == DropFor::Destroyed || invalid || in_place))
}

/// The covers dropped part `ai` of `c` (or forgotten coverer `c`) dropped under on `(tid, ak)`
/// (`Dropped::covered_by`; a forgotten coverer's kept covers, `retention::handed`).
pub(super) fn covers_named(core: &State, x: &CommitId, tid: &Tid, ak: &Ak) -> Vec<CommitId> {
    match core.ix.commits.get(x) {
        Some(m) => m.aspect(tid, ak).and_then(|xai| m.dropped(xai)).map(|d| d.covered_by.iter().copied().collect()).unwrap_or_default(),
        None => core.ix.handed.get(x).map(|h| h.on(tid, ak).copied().collect()).unwrap_or_default(),
    }
}

/// The known commits that covered dropped part `ai` of `c` when it dropped, or covered such a
/// coverer dropped in turn, and so on (`Dropped::covered_by`), through forgotten coverers
/// (spec/validity.md §2.6: one carries as the covers it dropped under do).
pub(crate) fn coverers(core: &Core, c: &CommitId, ai: usize) -> Vec<CommitId> {
    let Some(a) = core.ix.commits.get(c).and_then(|m| m.view.aspects.get(ai)) else { return Vec::new() };
    let (tid, ak) = (a.tid, a.ak.clone());
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let mut todo = covers_named(core, c, &tid, &ak);
    while let Some(x) = todo.pop() {
        if seen.insert(x) {
            if core.ix.commits.contains_key(&x) {
                out.push(x);
            }
            todo.extend(covers_named(core, &x, &tid, &ak));
        }
    }
    out
}

/// Whether `s` is a held valid snapshot carrying its part on `(tid, ak)`: the end of a chain of
/// covers (`drops::Chains`).
pub(super) fn carries(core: &State, s: &CommitId, tid: &Tid, ak: &Ak) -> bool {
    let Some(m) = core.ix.commits.get(s) else { return false };
    let Some(ai) = m.aspect(tid, ak) else { return false };
    m.view.kind.is_compaction() && m.valid_at(ai) && !m.is_dropped(ai) && !m.missing(ai)
}

/// Whether held part `ai` of `m` goes once judged invalid (spec/history.md §10): any but a
/// role commit's (the role timeline and the possible holders read every held grant write, of any
/// validity, spec/validity.md §1, spec/commits.md §4; a unit holds and promotes the commit
/// whole, spec/sync-deposits.md §2) and a part of this node's own commit (its user is told the write was
/// refused and may write it again from it, an `own_write_invalid` notification). A memory part
/// goes as a durable one: its commit stays known while an entry of it is (`forgettable`).
fn goes_invalid(core: &State, c: &CommitId, m: &crate::engine::Meta, ai: usize) -> bool {
    m.holds(ai) && drops_invalid(core, c, m, ai)
}

/// Whether part `ai` of `m` is judged invalid here and so is not held, nor missing: invalid,
/// judgeable (a part judged on missing evidence is never judged invalid, spec/commits.md §4
/// Unjudgeable: `apply::unjudgeable`), and neither a role commit's nor this node's own
/// (`goes_invalid`), whatever its write epoch: a part waiting for one is judged too
/// (spec/commits.md §4 Apply: an invalid part waits for no epoch), so a party removed here, on a
/// side or not, has its writes dropped as a removed writer's, not held whole.
pub(super) fn drops_invalid(core: &State, c: &CommitId, m: &crate::engine::Meta, ai: usize) -> bool {
    !m.valid_at(ai) && m.view.author != core.tid() && !m.view.kind.is_role() && !crate::apply::unjudgeable(core, c, &m.header, &m.view, ai)
}

/// Whether commit `m` holds no part and is known only for a part dropped while invalid (its
/// header, so a copy is not taken while it stays invalid and valid again it is fetched,
/// `drops`) or, memory class, one reopened to be fetched (`Missing::ToFetch`): durable and
/// memory alike, kept while node-sync knows an entry of it (`Engine::forgettable`: one dropped
/// as invalid is forgettable, spec/history.md §12 Forgetting); a memory one goes at a restart.
pub(crate) fn kept_invalid(m: &crate::engine::Meta) -> bool {
    (0..m.view.aspects.len()).all(|ai| !m.holds(ai)) && (0..m.view.aspects.len()).any(|ai| m.missing_as(ai) == Some(Missing::ToFetch) || m.dropped_invalid(ai))
}

/// Whether content commit `c` holds no part but those dropped for a purge request, one at least
/// (each gone for a standing request, `held_purged`), is not lasting (`lasting_part`: no
/// permanent delta dropped, spec/history.md §8; one not held, invalid or never received, keeps
/// nothing, §12 Purged) and has no `created.0` delta (a thing's first commit stays): kept only so that
/// a fall of the request fetches a copy (`purge::rejudge_purges`), as one `kept_invalid` is.
/// Either class: node-sync forgets it once none of its purged parts is listed
/// (`Engine::forgettable`, `purged_unlisted`); a memory one is charged its own bytes until then.
pub(crate) fn kept_purged(core: &Core, c: &CommitId, m: &crate::engine::Meta) -> bool {
    if m.view.purges || m.view.kind != Kind::Content || core.ix.pending.contains_key(c) {
        return false;
    }
    // read on the memo clock: the answer holds until the part's expiry
    let purged = |ai: usize| m.dropped(ai).is_some_and(|d| d.why == DropFor::Other) && m.header.aspects.get(ai).is_some_and(|a| held_purged(core, c, &a.tid, &a.ak, ai, core.time.until(a.expires)));
    let n = m.view.aspects.len();
    // a thing's first commit stays (its `created.0` part never drops)
    let created = m.header.aspects.iter().any(|a| a.ak.as_str() == osis_commit::retention::CREATED);
    (0..n).any(purged) && (0..n).all(|ai| !m.holds(ai) || purged(ai)) && !created && !purge::lasting_part(core, m, &|_, _| true)
}

/// Whether no part of `m` dropped for a purge is listed (`listing::purged_keep` passed, spec/history.md
/// §13 Listed parts), read on the memo clock: a bound ahead wakes the reader then.
fn purged_unlisted(core: &Core, c: &CommitId, m: &crate::engine::Meta) -> bool {
    (0..m.view.aspects.len()).filter(|ai| m.dropped(*ai).is_some_and(|d| d.why == DropFor::Other)).all(|ai| purge_unlisted(core, c, ai))
}

/// Whether part `ai` of `c`, were it purged, would be listed no more (`listing::purged_keep`
/// passed), on the memo clock.
fn purge_unlisted(core: &Core, c: &CommitId, ai: usize) -> bool {
    let t = crate::engine::listing::purged_keep(core, c, ai);
    t < osis_commit::FOREVER && core.time.reached(t)
}

/// Makes dropped part `ai` of `c` missing, as at a node that never received it: what its body
/// judged or gave goes too (`Dropped::role`; the header's one-delta rule for `secrets.0` stays,
/// `validity::note_required`). Its meta after.
pub(super) fn reopen(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<Option<crate::engine::Meta>> {
    let Some(mut m) = tx.core.ix.commits.get(c).cloned() else { return Ok(None) };
    reopen_in(tx, c, &mut m, ai);
    tx.put_meta_record(c, m.clone())?;
    Ok(Some(m))
}

/// `reopen` on `m`, the caller writing it.
pub(super) fn reopen_in(tx: &mut Tx<'_>, c: &CommitId, m: &mut crate::engine::Meta, ai: usize) {
    tx.core.touch();
    m.set_hold(ai, Hold::Missing(Missing::Plain));
    crate::apply::unjudge_part(tx.core, c, ai);
}

/// Held part `ai` of `c` leaves the state for its commit's pending copy (`apply::atomic::wait_again`,
/// which keeps its bytes): its body goes with what it gave (as a drop other than as covered: a
/// snapshot's parts dropped under it alone are missing again), then it is missing (`reopen`),
/// as at a node holding it waiting.
pub(crate) fn unhold(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<()> {
    drop_part_for(tx, c, ai, DropFor::Other)?;
    reopen(tx, c, ai)?;
    if let Some(a) = tx.core.ix.commits.get(c).and_then(|m| m.header.aspects.get(ai).cloned()) {
        crate::apply::rebuild(tx, &a.tid, &a.ak)?;
    }
    Ok(())
}

/// Missing part `ai` of `c` judged invalid is dropped as invalid (`drops`): no body, so
/// nothing its body judged is kept.
pub(super) fn drop_missing_invalid(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<()> {
    let Some(mut m) = tx.core.ix.commits.get(c).cloned() else { return Ok(()) };
    tx.core.touch();
    m.set_hold(ai, Hold::Dropped(Dropped { why: DropFor::Invalid, ..Dropped::default() }));
    tx.put_meta_record(c, m)
}

/// Dropped part `ai` of `c` is dropped for `why` in place.
pub(crate) fn drop_again(tx: &mut Tx<'_>, c: &CommitId, ai: usize, why: DropFor) -> Result<()> {
    let Some(mut m) = tx.core.ix.commits.get(c).cloned() else { return Ok(()) };
    let Some(d) = m.dropped_mut(ai).filter(|d| d.why != why) else { return Ok(()) };
    tx.core.touch();
    *d = Dropped { why, ..Dropped::default() };
    tx.put_meta_record(c, m)
}

/// Whether a late copy of part `ai` of `c`, dropped or stripped, joins (`reopen_late` makes
/// way for it). A body dropped other than as covered (one missing when purged) counts as never
/// received (spec/history.md §10): its copy joins and is judged again (`on_late`: stripped if
/// expired or purged), so nodes holding the same bodies read alike. A leftover is replaced only by a whole copy: one of a delta no longer held
/// gone here (an expired delta's never comes back; its purge's fall made it missing
/// already, `rejudge_purges`); else the copy is the leftover and brings nothing. One dropped
/// as covered joins only once no cover carries it
/// (`drops` makes it missing), one dropped while invalid only once valid (`drops`). A memory part dropped other than as covered and gone by
/// no request (superseded, its thing deleted here) vanished whole and stays gone
/// (`memory::forget_if_spent` forgets a spent commit); one missing when purged is a durable one's
/// case. A signal's part past its keep bound is past every bound: no copy is taken
/// (spec/history.md §7 Signals), so a peer still holding it resends nothing that sticks.
///
/// A verdict of the pend table (`apply::pend`): it reads the time through the memo clock, up to
/// the bounds it turns at, so the copy is judged again when one passes.
pub(crate) fn takes_late(core: &State, c: &CommitId, ai: usize) -> bool {
    let Some(m) = core.ix.commits.get(c) else { return false };
    let signal = m.header.aspects.get(ai).filter(|a| a.ak.signal()).and_then(|a| signal_bound(core, &m.header, a));
    if signal.is_some_and(|t| core.time.reached(t)) {
        return false;
    }
    // an expiring snapshot past its expiry: a copy brings back nothing it may hold
    if m.header.kind.is_compaction() && m.header.ends(ai).is_some_and(|t| core.time.reached(t)) {
        return false;
    }
    if m.stripped(ai) {
        return gone_of(core, &m.header, c, ai).is_empty();
    }
    let gone = m.dropped(ai).is_some_and(|d| matches!(d.why, DropFor::Other | DropFor::Destroyed));
    gone && (!m.view.memory || is_gone(core, c, ai))
}

/// Whether the value-carrying writes of delta `ai` of `c` are gone here
/// (`make_leftover`, or missing past its expiry or under a standing request).
pub(crate) fn is_gone(core: &State, c: &CommitId, ai: usize) -> bool {
    core.ix.commits.get(c).is_some_and(|m| !gone_of(core, &m.header, c, ai).is_empty())
}

/// Whether part `ai` of `c` on `(tid, ak)` is gone for a purge request: its own writes
/// on the gone list, not past its expiry (an expired one is gone for good).
pub(crate) fn held_purged(core: &Core, c: &CommitId, tid: &Tid, ak: &Ak, ai: usize, now: u64) -> bool {
    if !core.ix.gone.contains_key(&(*tid, ak.clone())) {
        return false;
    }
    core.ix.commits.get(c).is_some_and(|m| m.header.ends(ai).is_none_or(|t| t > now)) && is_gone(core, c, ai)
}

/// The writes delta `ai` of `id` holds as its own: its counters or commit ID, a
/// snapshot's none (it copies). What invalidity, expiry and purge of the delta take.
pub(crate) fn writes_of(h: &Header, id: &CommitId, ai: usize) -> Vec<Owned> {
    if h.aspects.get(ai).is_some() && h.kind.has_own_writes() { Owned::of(h, id, ai).into_iter().collect() } else { Vec::new() }
}

/// `writes_of` the gone list of the aspect names.
pub(crate) fn gone_of(core: &State, h: &Header, id: &CommitId, ai: usize) -> Vec<Owned> {
    let Some(v) = h.aspects.get(ai).and_then(|a| core.ix.gone.get(&(a.tid, a.ak.clone()))) else { return Vec::new() };
    writes_of(h, id, ai).into_iter().filter(|o| v.contains(o)).collect()
}





/// Makes way for the late copies of parts `ais` of `c` (`takes_late`): a dropped part is
/// reopened, a stripped one gives up its leftover (`unstrip`).
pub(crate) fn reopen_late(tx: &mut Tx<'_>, c: &CommitId, ais: &BTreeSet<usize>) -> Result<()> {
    for ai in ais {
        let Some(m) = tx.core.ix.commits.get(c) else { continue };
        if m.stripped(*ai) {
            unstrip(tx, c, *ai, false)?;
        } else if m.is_dropped(*ai) {
            reopen(tx, c, *ai)?;
        }
    }
    Ok(())
}

/// Holds delta `ai` of `c` as gone from now on (spec/crdt.md §4.7): its own writes `o`
/// (`writes_of`) go on the gone list (the gone writes), its body and every local copy of its
/// writes go, shredded (`strip_leftover`), and the aspect's state is rebuilt from the held bodies
/// (`apply::rebuild`: removal does not commute with join), which also holds each snapshot carrying
/// such a write as its leftover. A copy of a write listed later goes on its join.
///
/// `in_place` (an expiry of a held body): while no held snapshot may carry a write of `o`
/// (`snapshot::carried_meets`), the state loses them in place (`gone_in_place`), O(the delta),
/// unless one superseded a write still held.
///
/// The leftover is the body as held (whole, or a leftover already), `extra` (what a waiting part
/// was stripped to, `pending::strip_purged`) or, dropped as covered, its held valid coverers'
/// copies of its writes, each without the gone writes (`Fragment::remove_gone`: nothing of its
/// own is left); a snapshot's keeps its frontiers and `Absorbed`. A part missing or dropped other
/// than as covered has none: the list alone holds it gone, and a copy joins without it
/// (`takes_late`, `drop_gone`); one missing is dropped (never fetched).
/// The aspect, when anything changed.
fn make_leftover(tx: &mut Tx<'_>, c: &CommitId, ai: usize, o: &[Owned], extra: &[Fragment], in_place: bool) -> Result<Option<(Tid, Ak)>> {
    let Some(mut m) = tx.core.ix.commits.get(c).cloned() else { return Ok(None) };
    let Some(a) = m.header.aspects.get(ai).cloned() else { return Ok(None) };
    if o.is_empty() {
        return Ok(None);
    }
    tx.core.touch();
    let k = (a.tid, a.ak.clone());
    list_gone(tx, &a.tid, &a.ak, o);
    let all = writes_of(&m.header, c, ai);
    let (mut body, gives) = held_body(tx, c, ai)?;
    for f in extra {
        body.get_or_insert_default().join(f.clone());
    }
    if body.is_none() && m.dropped(ai).is_some_and(|d| d.as_cover()) {
        // a covered body's live writes are in its coverers (a purge strips them next)
        for s in coverers(tx.core, c, ai) {
            let Some(sai) = held_part(tx.core, &s, &a.tid, &a.ak) else { continue };
            if !crate::apply::copies::snapshot_valid(tx.core, &s, &a.tid, &a.ak) {
                continue;
            }
            crate::apply::each_held_piece(tx, &s, sai, &mut |_, mut f| {
                f.remove_writes(&|d| !all.iter().any(|x| x.owns(d)));
                if f != Fragment::default() {
                    body.get_or_insert_default().join(f);
                }
                Ok(())
            })?;
        }
    }
    let Some(mut body) = body else {
        // nothing held of it: a leftover set aside at a fall (`unstrip`) is its body again;
        // else the list alone holds it gone, a copy joins stripped. A part missing when
        // purged counts as received and dropped, so never fetched (spec/history.md §8:
        // `purged_on`, `body_gone`); one dropped already stays so.
        if m.missing(ai) && leftover::get(tx, &a.tid, &a.ak, c, ai)?.is_some() {
            // as bare as `unstrip` left it
            m.set_hold(ai, Hold::Leftover { own_live: false });
            tx.put_meta_record(c, m)?;
            crate::apply::rebuild(tx, &a.tid, &a.ak)?;
        } else if m.missing(ai) {
            drop_part_for(tx, c, ai, DropFor::Other)?;
        } else {
            crate::apply::rebuild(tx, &a.tid, &a.ak)?;
        }
        return Ok(Some(k));
    };
    // where its writes sit in the state, for a removal in place: the held writes, kept, are up
    // to date before it leaves them
    let asks = in_place && m.holds(ai) && !a.ak.signal() && !(tx.txn.is_memory() && !a.ak.ephemeral()) && !snapshot::carried_meets(tx.core, &a.tid, &a.ak, o) && (bounded(tx.core, &a.tid, &a.ak) || bounds::followed(tx, &a.tid, &a.ak)?);
    if asks {
        bounds::settle_index(tx, &a.tid, &a.ak)?;
    }
    let at = asks.then(|| body.clone());
    let revivals = tx.core.work.dating.revivals;
    // a fire has no state to strip: its references go with its values, O(the fire)
    let mut fire_refs = (a.ak.signal() && m.valid_at(ai) && crate::engine::refs::indexed(&a.ak)).then(crate::engine::refs::Delta::default);
    if let Some(d) = &mut fire_refs {
        d.add(&body, -1);
    }
    let taken = strip_leftover(tx.core, &m.header, ai, &mut body);
    // a delta left with no write (its own all gone, none carried) is nothing: dropped, as gone
    // (a held one, its fire's references with it; one dropped as covered stays so), the aspect
    // without it
    if gives.is_none() && body.is_empty() {
        if m.holds(ai) {
            drop_body(tx, c, ai, DropFor::Other)?;
        }
        match at {
            Some(at) => gone_in_place(tx, &a.tid, &a.ak, &at, o, revivals)?,
            _ => crate::apply::rebuild(tx, &a.tid, &a.ak)?,
        }
        return Ok(Some(k));
    }
    if let Some(d) = &mut fire_refs {
        d.add(&body, 1);
    }
    put_leftover(tx, c, ai, m, body, gives, taken)?;
    if let Some(d) = fire_refs {
        crate::engine::refs::note(tx, &a.tid, &a.ak, d)?;
    }
    match at {
        Some(at) => gone_in_place(tx, &a.tid, &a.ak, &at, o, revivals)?,
        // the state from the held bodies, the leftover among them, each without the listed
        // writes, shredded (every local copy of the writes goes)
        None => crate::apply::rebuild(tx, &a.tid, &a.ak)?,
    }
    Ok(Some(k))
}

/// The writes of `o` left the held bodies of `(tid, ak)`; `at`, the body that held them, says
/// where they sit in the state. Removing them from the state in place is the join of the held
/// bodies (spec/crdt.md §4.7) unless one was the only superseder of a write still held, which
/// reads again (§4.8 Revival: a write only writes ending sooner superseded): the held writes
/// (kept from the aspect's first expiring part, `bounds::follow`), settled before they left and
/// again now, say whether one revived since `revivals` (`osis_crdt::Held::take_revived`). Then
/// the state is rebuilt.
fn gone_in_place(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, at: &Fragment, o: &[Owned], revivals: u64) -> Result<()> {
    bounds::settle_index(tx, tid, ak)?;
    if tx.core.work.dating.revivals != revivals {
        return crate::apply::rebuild(tx, tid, ak);
    }
    crate::apply::remove_in_place(tx, tid, ak, at, o)
}

/// Expiring snapshot part `ai` of `c` past its expiry (spec/crdt.md §4.7, §8): every node drops its
/// body whole, its aspect rebuilt from the held bodies (another may still hold a write it carried:
/// its own delta, a snapshot expiring later). The aspect, when held.
fn expire_snapshot(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<Option<(Tid, Ak)>> {
    let Some(m) = tx.core.ix.commits.get(c) else { return Ok(None) };
    let Some(a) = m.header.aspects.get(ai).cloned() else { return Ok(None) };
    if !m.holds(ai) {
        return Ok(None);
    }
    drop_part_for(tx, c, ai, DropFor::Other)?;
    Ok(Some((a.tid, a.ak)))
}

/// Snapshot part `ai` of `c` carries a copy of a write on its aspect's gone list
/// (spec/crdt.md §4.7 Gone writes, spec/history.md §8): held as its leftover from now on, without
/// those copies. Store only: the state took the copies stripped (`apply::join_into_state`), or the
/// caller rebuilds the aspect.
pub(crate) fn strip_carried(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<()> {
    let (Some(body), gives) = held_body(tx, c, ai)? else { return Ok(()) };
    hold_carrier(tx, c, ai, body, gives)
}

/// Held part `ai` of `c`, its pieces joined (`None`: none held), and what it gives.
fn held_body(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<(Option<Fragment>, Option<crate::engine::Gives>)> {
    let mut body: Option<Fragment> = None;
    let gives = crate::apply::each_held_piece(tx, c, ai, &mut |_, f| {
        body.get_or_insert_default().join(f);
        Ok(())
    })?;
    Ok((body, gives.flatten()))
}

/// Snapshot part `ai` of applied commit `c` joined as its leftover `body` (stripped while it
/// waited, `pending::strip_carried_waiting`): held so, as `strip_carried` holds an applied one.
pub(crate) fn hold_carrier(tx: &mut Tx<'_>, c: &CommitId, ai: usize, mut body: Fragment, gives: Option<crate::engine::Gives>) -> Result<()> {
    let Some(m) = tx.core.ix.commits.get(c).cloned() else { return Ok(()) };
    tx.core.touch();
    let taken = strip_leftover(tx.core, &m.header, ai, &mut body);
    put_leftover(tx, c, ai, m, body, gives, taken)
}

/// The leftover of `body`, held part `ai` (spec/crdt.md §4.7), the one strip of purge, expiry
/// and arrival. Invariant: no held body holds the value of a write the node holds gone
/// (purged, expired), its own or a snapshot's copy under its dot; no body loses a value of a write
/// not gone, but a carrier held through its purge's fall (`purge::rejudge_purges`).
/// So every listed write goes (`Fragment::remove_gone`), and a rebuild reads the same with it.
/// The list entries it took writes of (`Leftover::taken`).
fn strip_leftover(core: &Core, h: &Header, ai: usize, body: &mut Fragment) -> Vec<Owned> {
    let Some(list) = h.aspects.get(ai).and_then(|a| core.ix.gone.get(&(a.tid, a.ak.clone()))) else { return Vec::new() };
    strip_taking(&list, body)
}

/// `body` without the writes `list` owns, and the entries of `list` that owned one.
pub(crate) fn strip_taking(list: &(impl SortedOwned + ?Sized), body: &mut Fragment) -> Vec<Owned> {
    let taken = std::cell::RefCell::new(BTreeSet::new());
    body.remove_gone(&|d| {
        let hit = sorted_owner(list, d);
        if let Some(o) = hit {
            taken.borrow_mut().insert(o.clone());
        }
        hit.is_some()
    });
    taken.into_inner().into_iter().collect()
}

/// Stores `body` as the leftover of part `ai` of `c` (meta `m`): a part held whole loses its body
/// (the blob without the slot, shredded); one dropped as covered is held again, as its leftover.
/// Its own writes live while off the gone list (`Hold::Leftover::own_live`; a snapshot's while
/// unexpired): a body for keep bounds.
fn put_leftover(tx: &mut Tx<'_>, c: &CommitId, ai: usize, mut m: crate::engine::Meta, body: Fragment, gives: Option<crate::engine::Gives>, taken: Vec<Owned>) -> Result<()> {
    let Some(a) = m.header.aspects.get(ai).cloned() else { return Ok(()) };
    // a leftover stripped again lacks what each strip took
    let mut taken: BTreeSet<Owned> = taken.into_iter().collect();
    let mut had = BTreeSet::new();
    if m.stripped(ai)
        && let Some(old) = leftover::get(tx, &a.tid, &a.ak, c, ai)?
    {
        had = old.taken.into_iter().collect();
    }
    // a snapshot losing copies carries what dropped under it no more (`stripped_cover`)
    if m.header.kind.is_compaction() && !taken.is_subset(&had) {
        stripped_cover(tx, c, &a.tid, &a.ak)?;
    }
    taken.extend(had);
    let taken: Vec<Owned> = taken.into_iter().collect();
    if gives.is_some() {
        let mut carried = snapshot::Carried::default();
        carried.add(&body);
        crate::apply::note_carried(tx.core, &a.tid, &a.ak, c, carried);
    }
    leftover::put(tx, &a.tid, &a.ak, c, ai, &leftover::Leftover { fragment: body, gives, taken })?;
    // an expiring snapshot past its expiry holds no value (`expire_snapshot`)
    let ended = m.header.kind.is_compaction() && m.header.ends(ai).is_some_and(|t| t <= tx.now().0);
    let own_live = gone_of(tx.core, &m.header, c, ai).is_empty() && !ended;
    if m.stripped(ai) && m.own_live(ai) == own_live {
        return Ok(());
    }
    let fresh = !m.stripped(ai);
    m.set_hold(ai, Hold::Leftover { own_live });
    // a leftover says no entries (spec/validity.md §2.3, Addenda: a list counts while its
    // body is held)
    if osis_schema::core_types::is_addenda(a.ak.as_str()) {
        crate::apply::validity::forget_addendum_body(tx.core, c, &a.tid);
    }
    // its delta's links join the freed set: the leftover still links what it keeps
    if fresh {
        freed::free_part(tx, c, ai)?;
    }
    if let Some(blob) = tx.get_commit(c)? {
        // its body goes: the blob without the slot, shredded
        let (rest, shred) = if fresh { (osis_commit::rewrite(&blob, |x| x == ai), Shred::Yes) } else { (std::sync::Arc::unwrap_or_clone(blob), Shred::No) };
        tx.put_commit(c, &rest, &m, shred, None)?;
    }
    tx.core.put_meta(*c, m);
    Ok(())
}

/// Part `ai` of `c`, held as its leftover, gives it up: the part is missing (counts as never
/// received), its writes leave the state (`apply::rebuild`). For the whole copy
/// arriving (`takes_late`), whose join brings them back; or on its purge's fall
/// (`rejudge_purges`), a delta's leftover then `kept` aside for a rise before a copy comes (held
/// gone again, it holds what it left, as at a node that never saw the fall:
/// `make_leftover` adopts it).
fn unstrip(tx: &mut Tx<'_>, c: &CommitId, ai: usize, kept: bool) -> Result<()> {
    let Some(mut m) = tx.core.ix.commits.get(c).cloned() else { return Ok(()) };
    let Some(a) = m.header.aspects.get(ai).cloned() else { return Ok(()) };
    if !m.stripped(ai) {
        return Ok(());
    }
    tx.core.touch();
    if !kept {
        leftover::remove(tx, &a.tid, &a.ak, c, ai)?;
    }
    // a memory commit stays known while the part is to come back (`drops`); a copy
    // joining makes way itself (`kept` false)
    m.set_hold(ai, Hold::Missing(if kept && m.view.memory { Missing::ToFetch } else { Missing::Plain }));
    if let Some(blob) = tx.get_commit(c)? {
        tx.put_commit(c, &blob, &m, Shred::No, None)?;
    }
    // a snapshot missing indexes nothing, as an open reads it
    crate::apply::forget_snapshot(tx.core, &a.tid, &a.ak, c);
    tx.core.put_meta(*c, m);
    crate::apply::rebuild(tx, &a.tid, &a.ak)
}

/// Snapshot `s`, losing copies to a strip, carries nothing dropped under it on `(tid, ak)` any more
/// (spec/history.md §5 Covered): with the body gone, nothing tells whether a copy the strip took
/// was what covered it (a purge of the write that replaced it brings that write back to life), so
/// `s` leaves those parts' covers, and a forgotten coverer's kept covers (`handed::unname`); a part
/// no other cover carries is missing again by its drop verdict (`drops`), asked for and judged on
/// arrival against the covers held then. The strips are made only by gone lists every holder
/// judges alike, so nodes given the purge before or after the drop meet once the body comes from
/// any holder; with none, it is gone alike. Cost: per strip, the parts on the aspect.
fn stripped_cover(tx: &mut Tx<'_>, s: &CommitId, tid: &Tid, ak: &Ak) -> Result<()> {
    let named: Vec<CommitId> = tx.core.ix.by_aspect.get(&(*tid, ak.clone())).into_iter().flatten().map(|x| x.1).filter(|c| tx.core.ix.commits.get(c).and_then(|m| m.aspect(tid, ak).and_then(|ai| m.dropped(ai))).is_some_and(|d| d.covered_by.contains(s))).collect();
    for c in named {
        let Some(mut m) = tx.core.ix.commits.get(&c).cloned() else { continue };
        let Some(ai) = m.aspect(tid, ak) else { continue };
        if let Some(d) = m.dropped_mut(ai) {
            d.covered_by.remove(s);
        }
        tx.core.touch();
        tx.put_meta_record(&c, m)?;
    }
    handed::unname(tx, s, tid, ak);
    Ok(())
}

/// Takes delta `ai` of `c`'s writes off its body (`make_leftover`): at expiry, or `purged`. A snapshot has
/// no writes of its own: one a request names stays held, its copies of what the request takes
/// stripped by the rebuild that request runs (spec/history.md §8), so a purge never drops a
/// cover. A part of
/// it waiting in the stored pending copy goes at expiry (`strip_pending`); purged, the pend
/// verdict of the copy reads the request and holds it gone there as `pending_drops` does. A part missing
/// is gone by the list alone (a copy joins stripped).
fn hold_gone(tx: &mut Tx<'_>, c: &CommitId, ai: usize, purged: bool, changed: &mut BTreeSet<(Tid, Ak)>) -> Result<()> {
    if !purged {
        strip_pending(tx, c, ai)?;
    }
    let Some(m) = tx.core.ix.commits.get(c).cloned() else { return Ok(()) };
    // an expiring snapshot has no writes of its own: at its expiry its body drops whole
    // (spec/crdt.md §4.7); the writes stay wherever another body holds them
    if !purged
        && m.header.kind.is_compaction()
        && let Some(k) = expire_snapshot(tx, c, ai)?
    {
        changed.insert(k);
    }
    let own = writes_of(&m.header, c, ai);
    if let Some(k) = make_leftover(tx, c, ai, &own, &[], !purged)? {
        changed.insert(k);
    }
    // a memory commit's leftover may be superseded now (spec/sync-compaction.md §2), or covered by a
    // held snapshot (spec/history.md §5); its caller forgets it
    changed.extend(memory::superseded_rest(tx, c)?);
    if let Some(a) = m.header.aspects.get(ai) {
        let k = (a.tid, a.ak.clone());
        if tx.is_memory_commit(c) && tx.core.ix.commits.get(c).is_some_and(|m| m.holds(ai)) {
            memory::drop_covered(tx, &[k.clone()].into(), Some(c), Some(c))?;
        }
        // the compaction trigger weighs the aspect again (`retention::compact`)
        tx.core.compaction.weigh(k);
    }
    Ok(())
}

/// Part `ai` of `c` just joined, carrying a value of a write the gone list names (spec/crdt.md
/// §4.7: joined stripped): a late copy of an expired or purged delta is held as its leftover
/// (`make_leftover`); so is a snapshot carrying a copy of such a value (`strip_carried`).
fn drop_gone(tx: &mut Tx<'_>, c: &CommitId, ai: usize, changed: &mut BTreeSet<(Tid, Ak)>) -> Result<()> {
    let Some(m) = tx.core.ix.commits.get(c).filter(|m| m.holds(ai) && !m.stripped(ai)) else { return Ok(()) };
    let gone = gone_of(tx.core, &m.header, c, ai);
    if gone.is_empty() {
        let Some(k) = m.header.aspects.get(ai).map(|a| (a.tid, a.ak.clone())) else { return Ok(()) };
        let list: Vec<Owned> = tx.core.ix.gone.of(&k).iter().cloned().collect();
        if list.is_empty() || !m.header.kind.is_compaction() {
            return Ok(());
        }
        // the state took it stripped (`apply::join_into_state`): only the stored body changes
        if crate::apply::carries_any(tx, c, ai, &list)? {
            strip_carried(tx, c, ai)?;
            changed.insert(k);
        }
        return Ok(());
    }
    strip_pending(tx, c, ai)?;
    if let Some(k) = make_leftover(tx, c, ai, &gone, &[], false)? {
        changed.insert(k);
    }
    Ok(())
}

/// After commit `id` applied (`ais` `None`) or its late parts `ais` joined: their expiry (now or
/// by the drop table), held purge requests against them, and, the commit applied, its purge request
/// against held deltas.
pub(crate) fn on_late(tx: &mut Tx<'_>, id: &CommitId, ais: Option<&BTreeSet<usize>>, changed: &mut BTreeSet<(Tid, Ak)>) -> Result<()> {
    let Some(h) = tx.core.ix.commits.get(id).map(|m| m.header.clone()) else { return Ok(()) };
    let mut purged = BTreeSet::new();
    on_parts(tx, id, &h, ais.cloned().unwrap_or_else(|| (0..h.aspects.len()).collect()), &mut purged, changed)?;
    if ais.is_none() {
        purge::apply_request(tx, id, &h, &mut purged)?;
    }
    purged_changed(tx, purged, changed);
    Ok(())
}

/// Whether `(tid, ak)` lists copies of source `src`'s writes gone as a commit not held here
/// (`purge::rejudge_carried`'s entries).
fn carried_gone(core: &Core, tid: &Tid, ak: &Ak, src: &osis_crdt::Source) -> bool {
    core.ix.gone.of(&(*tid, ak.clone())).iter().any(|o| matches!(o, Owned::Dots { src: s, .. } if s == src))
}

/// Parts `ais` of applied commit `id`: expiry (now or by the drop table), held purge requests naming
/// them, held snapshots' parts carrying purged values, and on a memory commit what it supersedes
/// or covers. One gone (a copy of an expired or purged delta, joined stripped) is held
/// as its leftover: the list holds only what is past its expiry or a standing purge drops
/// (`rejudge_purges` takes the rest out; `drop_gone`).
fn on_parts(tx: &mut Tx<'_>, id: &CommitId, h: &Header, ais: BTreeSet<usize>, purged: &mut BTreeSet<(Tid, Ak)>, changed: &mut BTreeSet<(Tid, Ak)>) -> Result<()> {
    for &ai in &ais {
        let Some(a) = h.aspects.get(ai) else { continue };
        // past its expiry its writes go now; later, by the drop table (`drops::judge`)
        if let Some(t) = a.expires {
            bounds::follow(tx, &a.tid, &a.ak)?;
            if t <= tx.now().0 {
                hold_gone(tx, id, ai, false, purged)?;
            }
        }
        purge::purge_arrived(tx, id, h, ai, purged)?;
        // a snapshot's copies of commits not held here, judged by its facts; a commit whose copies
        // were judged so: its header decides from now on (spec/history.md §8 Without the header)
        if h.kind.is_compaction() || carried_gone(tx.core, &a.tid, &a.ak, &h.form.own_source(h.author, *id)) {
            purge::rejudge_carried(tx, &a.tid, &a.ak, purged)?;
        }
        drop_gone(tx, id, ai, purged)?;
        // a signal body goes at its keep bound, whole or as its leftover: by its aspect's walk
        // while its setting keeps it (`leaving`), then by its commit's purge floor if later (the
        // drop table, `drops::judge`)
        if a.ak.signal() {
            if history::of(tx.core, &a.tid, &a.ak).leaves(h.ts, Some(h.ts)) > tx.now().0 {
                leaving::fire_held(tx, &a.tid, &a.ak, (h.ts, *id));
            } else if past_signal_bound(tx.core, h, ai, tx.now().0) {
                drop_part(tx, id, ai)?;
            }
        }
    }
    if h.ephemeral.is_some() {
        let aspects = ais.iter().filter_map(|ai| h.aspects.get(*ai)).map(|a| (a.tid, a.ak.clone())).collect();
        changed.extend(memory::drop_superseded_by(tx, id)?);
        memory::drop_covered(tx, &aspects, Some(id), Some(id))?;
    }
    Ok(())
}

fn purged_changed(tx: &mut Tx<'_>, purged: BTreeSet<(Tid, Ak)>, changed: &mut BTreeSet<(Tid, Ak)>) {
    if !purged.is_empty() {
        tx.core.events.queue(Event::Changed { cause: Cause::Purge, changed: purged.iter().cloned().collect() });
        changed.extend(purged);
    }
}

/// Part `ai` of `c` past its expiry (spec/history.md §9): its own writes go (`hold_gone`), the
/// aspects that changed to `changed`. The act of a held part's expiry (`drops::judge`) and of a
/// part waiting in a stored pending copy (`expire_waiting`).
pub(crate) fn expire(tx: &mut Tx<'_>, c: &CommitId, ai: usize, changed: &mut BTreeSet<(Tid, Ak)>) -> Result<()> {
    hold_gone(tx, c, ai, false, changed)
}

/// The parts of commit `id`'s stored pending copy (header `h`, resolved) past their expiry go
/// (`expire`), before anything reads the copy to apply it: a part waiting when its expiry passes
/// counts as never received (spec/history.md §9), whenever its copy is examined.
pub(crate) fn expire_waiting(tx: &mut Tx<'_>, id: &CommitId, pending: &osis_commit::CommitBlob, h: &Header) -> Result<()> {
    let ais: BTreeSet<usize> = pending.parts.iter().map(|p| p.ai).filter(|ai| pending::pending_expired(tx, h, *ai)).collect();
    if ais.is_empty() {
        return Ok(());
    }
    let mut changed = BTreeSet::new();
    for ai in ais {
        expire(tx, id, ai, &mut changed)?;
    }
    memory::forget_if_spent(tx, id)?;
    if !changed.is_empty() {
        tx.core.events.queue(Event::Changed { cause: Cause::Expiry, changed: changed.into_iter().collect() });
    }
    Ok(())
}

/// `Engine::forget_commits` in `tx`.
fn forget_in(tx: &mut Tx<'_>, cs: &[CommitId]) -> Result<()> {
    crate::apply::run_batched(tx, |tx| {
        let mut aspects = BTreeSet::new();
        for c in cs {
            // a memory commit's is memory work (`forgettable`: one kept for an invalid part)
            let memory = tx.is_memory_commit(c);
            tx.in_class(memory, |tx| {
                let Some(m) = tx.core.ix.commits.get(c) else { return Ok(()) };
                aspects.extend(m.header.aspects.iter().map(|a| (memory, a.tid, a.ak.clone())));
                let held: Vec<(usize, Tid, Ak)> = m.stripped_parts().filter_map(|ai| m.header.aspects.get(ai).map(|a| (ai, a.tid, a.ak.clone()))).collect();
                for (ai, tid, ak) in held {
                    drop_part_for(tx, c, ai, DropFor::Destroyed)?;
                    crate::apply::rebuild(tx, &tid, &ak)?;
                }
                crate::apply::unindex_commit(tx, c)
            })?;
        }
        // its copies a held snapshot carries are judged as a commit not held from now on
        let mut changed = BTreeSet::new();
        for (memory, tid, ak) in aspects {
            tx.in_class(memory, |tx| purge::rejudge_carried(tx, &tid, &ak, &mut changed))?;
        }
        purged_changed(tx, changed, &mut BTreeSet::new());
        Ok(())
    })
}

impl Engine {
    /// A writer step at the wall clock: what the clock turned since the last step acts (each
    /// table's verdicts read the time through the memo clock: expiries, keep bounds and listing
    /// ends, bodies leaving history, the compaction trigger's live bounds, commits parked for
    /// drift), as at any step's end (`Engine::moved_between`).
    pub fn tick(&mut self) -> Result<()> {
        self.step_to_now();
        self.moved_between()
    }

    /// Whether the clock turned a verdict of a table acting at a step's end since its last
    /// judgement (`Tables::moved`, the pend table), judged at the wall clock: no store read.
    /// None on a closed node (`Engine::closed`).
    pub fn timers_due(&self) -> bool {
        if self.closed() {
            return false;
        }
        let _j = self.core.time.judging(self.wall().0.max(self.core.time.writer()));
        !self.core.tables.moved().is_empty() || self.core.pend.as_ref().is_some_and(|t| t.moved())
    }

    /// Whether part `ai` of commit `c` is held.
    pub fn part_held(&self, c: &CommitId, ai: usize) -> bool {
        self.core.ix.commits.get(c).is_some_and(|m| m.holds(ai))
    }

    /// Whether commit `c` is known with no part held, only for a part dropped while invalid
    /// (`kept_invalid`): sync keeps of it its header while an entry of it is known
    /// (`forgettable`).
    pub fn kept_invalid(&self, c: &CommitId) -> bool {
        self.core.ix.commits.get(c).is_some_and(kept_invalid)
    }

    /// Whether commit `c` is kept only for its purged parts (`kept_purged`): a memory one is
    /// charged its own bytes against its units' caps until it is forgotten, not through its
    /// entries, which the purger deletes at peers.
    #[cfg(test)]
    pub(crate) fn kept_purged(&self, c: &CommitId) -> bool {
        self.core.ix.commits.get(c).is_some_and(|m| kept_purged(&self.core, c, m))
    }

    /// Whether commit `c` may be forgotten, ID included, once node-sync knows no entry of it
    /// (spec/history.md §12, Forgetting): only where forgetting changes no read, every part of
    /// it covered, dropped as invalid or a fire dropped out of history, nothing waiting. A content
    /// commit or content snapshot every part of which dropped as covered (by any writer's cover),
    /// as invalid or as a fire out of history or expired, or missing on a thing whose record is not held (a
    /// release's marked part: the commit of a thing minted and released beside a write on a root
    /// stayed for good once that write was covered), no purge
    /// request (else each write another writer compacts, and each snapshot under a later one,
    /// would leave a header for good: `growth::several_writers_grow_nothing`; and a writer,
    /// removed or not, could pile up invalid headers for good:
    /// `tests_addenda::a_removed_writers_invalid_commits_are_forgotten`; a memory
    /// one all covered went at once, `forget_if_spent`); or one kept only for its purged parts
    /// (`kept_purged`, either class) once none of its purged parts is listed
    /// (`purged_unlisted`): its gone writes read nothing. One
    /// carrying a purge request, every part dropped as covered or invalid and one at least as
    /// invalid, goes where its request holds the right over nothing (`purge::drops_nothing`: an
    /// invalid request purges nothing) and it is not lasting. An invalid part that turns valid
    /// later comes back only as a copy arriving again, judged anew.
    pub fn forgettable(&mut self, c: &CommitId) -> Result<bool> {
        // counted: tests read how many commits forgetting looks at
        let _s = osis_base::costs::span("forgettable");
        let Some(m) = self.core.ix.commits.get(c).cloned() else { return Ok(false) };
        if self.core.ix.pending.contains_key(c) {
            return Ok(false);
        }
        let covered = |ai: usize| m.dropped(ai).is_some_and(|d| d.why == DropFor::Cover);
        // a fire out of history (or expired) is past every bound and listed nowhere; a purged
        // one once it is not listed
        let spent = |ai: usize| m.header.aspects.get(ai).is_some_and(|a| a.ak.signal()) && m.dropped(ai).is_some_and(|d| d.why == DropFor::Other) && purge_unlisted(&self.core, c, ai);
        // a part not held on a thing whose record is not held reads nothing here (one a release
        // forgot, a destroyed thing's, or never received): it arrives again with its commit, as
        // at a fresh node
        let unheld = |ai: usize| !m.holds(ai) && m.view.aspects.get(ai).is_some_and(|a| self.core.created(&a.tid).is_none());
        // a part asked for through a complete pass that no one answered is forgotten as never
        // received (`waits::missing`): another's commit holding nothing else goes with its header
        // (a creation stays: its header carries the minting)
        let unanswered = |ai: usize| m.missing(ai) && m.view.author != self.core.tid() && m.header.aspects.get(ai).is_some_and(|a| a.ak.as_str() != osis_commit::retention::CREATED) && crate::waits::missing::unanswered(&self.core, c);
        let gone = |ai: usize| covered(ai) || m.dropped_invalid(ai) || spent(ai) || unheld(ai) || unanswered(ai);
        let n = m.view.aspects.len();
        if matches!(m.view.kind, Kind::Content | Kind::Snapshot) && (0..n).all(gone) {
            if !m.view.purges {
                return Ok(true);
            }
            if (0..n).any(|ai| m.dropped_invalid(ai)) {
                let c = *c;
                return self.read(|tx| Ok(purge::drops_nothing(tx.core, &c, &m.header) && !lasting(tx, &c, &|_, _| true)?));
            }
        }
        // its gone writes read nothing (spec/crdt.md §4.7): forgetting it changes no read once
        // no purged part of it is listed
        Ok(kept_purged(&self.core, c, &m) && purged_unlisted(&self.core, c, &m))
    }

    /// Forgets commits `cs`, IDs included: as if they had never applied (`apply::unindex_commit`).
    /// Their leftovers held (`kept_purged`) go first, their aspects rebuilt once at the end
    /// without their gone writes, as at a node that never received them (one rebuild per
    /// commit made forgetting an aspect's `n` leftovers quadratic). The rebuild re-folds what
    /// peers wrote: each commit is a unit (`Engine::split_units`), one refusing but for the store
    /// is told and kept, so only a store failure fails the call.
    pub fn forget_commits(&mut self, cs: &[CommitId]) -> Result<()> {
        let refused: fn(&Error) -> bool = |e| !e.is_store();
        self.in_step(|e| match e.run(|tx| forget_in(tx, cs)) {
            Err(err) if refused(&err) => {
                let aside = |e: &mut Engine, c: CommitId, err: Error| {
                    crate::apply::tell_fault(&mut e.core, Some(c), Vec::new(), &err);
                    Ok(())
                };
                e.split_units(cs.to_vec(), err, refused, |tx, cs| forget_in(tx, &cs), aside).map(drop)
            }
            r => r,
        })
    }

    /// The parts of durable content or role commit `c` that drop as covered now, for node-sync to drop
    /// (`drop_body`; spec/history.md §5 Covered, §4 Keep bounds;
    /// spec/sync-compaction.md §1 Own bodies): each covered by a held valid snapshot (of two
    /// covered-equal ones the higher commit ID goes), past its
    /// keep-at-least bound (read on the memo clock: a bound ahead wakes the reader then), never a
    /// delta this node wrote with no dead write under another's snapshot.
    /// A valid part missing here drops as covered by the same rule (`snapshot::covered` judges a body not held by the snapshot's tables): a
    /// node that never received a part a strip left out reads it as one received and dropped
    /// under that cover, missing again once no coverer carries it (`drops`). A memo-read
    /// judgement: what it read moving makes it due again.
    pub fn covered_drops(&mut self, c: &CommitId) -> Result<Vec<(Tid, Ak)>> {
        let Some(m) = self.core.ix.commits.get(c).cloned() else { return Ok(Vec::new()) };
        if m.view.memory || !matches!(m.view.kind, Kind::Content | Kind::Snapshot) {
            return Ok(Vec::new());
        }
        let keeps = self.part_keeps(c)?;
        let reached = |e: &Engine, t: u64| e.core.time.reached(t);
        // held or missing parts a cover may drop: past their keep bound, an own-gone leftover
        // (never a missing part) only past its expiry
        let mut parts = Vec::new();
        for (ai, a) in m.header.aspects.iter().enumerate() {
            let missing = m.missing(ai) && m.valid_at(ai);
            if !missing && (!m.holds(ai) || m.is_dropped(ai)) {
                continue;
            }
            let leftover_due = !m.own_gone(ai) || a.expires.is_some_and(|t| reached(self, t));
            let keep = keeps.get(ai).copied().unwrap_or(osis_commit::FOREVER);
            if compact::compactable(&a.ak) && leftover_due && bounds::cover_due(&self.core, c, &m, ai, keep) {
                parts.push((a.tid, a.ak.clone(), missing));
            }
        }
        let c = *c;
        self.read(|tx| {
            let mut out = Vec::new();
            for (tid, ak, missing) in parts {
                let snaps: Vec<CommitId> = tx.core.held_snapshots(&(tid, ak.clone())).map(|x| x.1).filter(|s| *s != c).collect();
                for s in snaps {
                    // a part never received holds nothing to keep: any cover drops it,
                    // another node's own cover too (spec/history.md §5 Covered)
                    if snapshot::drops_under(tx, &s, &c, &tid, &ak)? && (missing || !own_kept_under(tx, &s, &c, &tid, &ak)?) {
                        out.push((tid, ak));
                        break;
                    }
                }
            }
            Ok(out)
        })
    }

    /// Drops a body as covered (compaction, executed by node-sync): aspect `ak` of commit `c`.
    /// Refused unless a held valid snapshot covers it (every drop but expiry and purge is one
    /// as covered, spec/history.md §5) and the drop stands (`drops`: past what keeps it).
    pub fn drop_body(&mut self, c: &CommitId, tid: &Tid, ak: &Ak) -> Result<()> {
        let (c, tid, ak) = (*c, *tid, ak.clone());
        self.run(|tx| {
            let ai = aspect_index(tx.core, &c, &tid, &ak).ok_or(Error::UnknownCommit(c))?;
            let keep = bounds::part_keep(tx, &c, &tid, &ak)?;
            if !tx.core.ix.commits.get(&c).is_some_and(|m| bounds::cover_due(tx.core, &c, m, ai, keep)) {
                return Err(Error::Misuse("the body is kept: its drop would not stand"));
            }
            drop_part_for(tx, &c, ai, DropFor::Cover)?;
            // a judgment the dropped body fed is kept with it (`Dropped`), but a keyset rebuild
            // marks its commits for judging again (as `drops::settle`)
            crate::apply::rejudged(tx, false)?;
            if !tx.core.ix.commits.get(&c).is_some_and(|m| !m.holds(ai) || m.own_gone(ai)) {
                return Err(Error::Misuse("no held valid snapshot covers the body"));
            }
            // the chain the verdict reads, its new link included
            drops::settle_chains(tx);
            if drops::judge(&crate::engine::judge::Judge::of(tx), &(c, ai)) != Some(DropFor::Cover) {
                return Err(Error::Misuse("the body is kept: its drop would not stand"));
            }
            Ok(())
        })
    }
}

