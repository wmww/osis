//! Retention (spec/history.md §1-§12; spec/crdt.md §4.7, §4.8, §8). Principle: every drop that
//! is not expiry or purge is a right holder's valid covering compaction snapshot; a node without
//! write drops nothing on its own but expired content. Here: when a body was replaced, judged from
//! the held set when asked (for keep-for-D, `bounds`), purge on replace (`replace`: the replacing writer's cover, covered
//! bodies dropped at every node), expiry at T (the body kept as its leftover), purge requests
//! judged by perm at the request's time (also against deltas arriving later), compaction
//! snapshots and the covered test. node-sync judges what to delete at peers and what to re-snapshot from the commit
//! index (parts with no body, `Meta::body_gone`, `covered`), so no queue is kept here.
//!
//! Here: bodies dropping and coming back, leftovers, what runs on apply and by timer.
//! `purge`: purge requests. `pending`: parts held while their commit waits. `snapshot`: compaction.
//! `history`: the one door to what history keeps of a body. `bounds`: a body's keep bound, when
//! it was replaced, and liveness. `replace`: purge on
//! replace. `leftover`: the rows.
//!
//! Each part of a body is judged on its own: its keep bound by its own aspect (`bounds::part_keep`),
//! whether it is live by its own writes (`replace::replaced`, `bounds::live_keep`); a part drops alone, and the blob is
//! rewritten without it (`drop_part_for`).

use crate::engine::records::{self, Rd, Wr};
use crate::engine::{Core, State, DropFor, Dropped, Engine, Hold, Missing, Owned, Tx};
use crate::error::{Error, Result};
use crate::events::{Cause, Event};
use osis_commit::{Header, Kind};
use osis_base::{Ak, CommitId, Tid};
use osis_crdt::Fragment;
use osis_schema::core_types::is_role_class;
use osis_store::Shred;
use std::collections::BTreeSet;
use std::ops::Bound;

pub(crate) mod bounds;
pub mod compact;
pub(crate) mod history;
pub(crate) mod leaving;
pub(crate) mod leftover;
mod pending;
pub(crate) mod purge;
pub(crate) mod release;
pub(crate) mod replace;
pub(crate) mod resnapshots;
pub(crate) mod snapshot;
#[cfg(test)]
mod oracle;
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
pub(crate) mod handed;
pub(crate) use snapshot::{reaches, snapshot_state};
#[cfg(test)]
pub(crate) use snapshot::write_snapshot;

pub(crate) use replace::settle_none;
pub(crate) use pending::{carries_gone, verify_waiting, emptied, forget_joined_leftovers, forget_waiting_leftovers, pending_drops, pending_expired, stripped_joined, take_parts, waiting_stripped};
use pending::strip_pending;
pub(crate) use purge::{check_request, known_purged, lasting, note_requests, purged_aspects, purged_by, rejudge_purges, requests_resting_on};
pub(crate) use snapshot::covered;
pub(crate) use bounds::{Killed, mark_killed, mark_bounded};

const T_EXPIRY: u8 = 1;
/// A part kept by a purge request's header (its commit's purge floor, the end of a purged fire's listing):
/// a signal's body goes then (`signal_bound`); a value part is told at its floor, armed when it
/// arrives (`listing::kept_passed`). Leaving history by the setting alone is `leaving`'s one
/// timer per aspect.
pub(crate) const T_KEPT: u8 = 3;

/// A signal delta's keep bound, wall ms (spec/history.md §7 Signals): any body's keep at least
/// (`bounds::part_keep`), replaced when written; `None`: kept for good.
pub(crate) fn signal_bound(core: &State, h: &Header, a: &osis_commit::AspectEntry) -> Option<u64> {
    let t = history::of(core, &a.tid, &a.ak).leaves_at(Some(h.ts), h.ts).max(osis_commit::retention::purge_keep_until(h).unwrap_or(0));
    (t < osis_commit::FOREVER).then_some(t)
}

/// Whether part `ai` of `h` is a signal's past its keep bound at wall ms `now` (spec/history.md §7
/// Signals): past every bound, so no read shows it and no copy of it is taken; only a setting
/// heard later that puts it back in history (one stamped before it left) makes it missing again,
/// fetched back (the drop table).
pub(crate) fn past_signal_bound(core: &Core, h: &Header, ai: usize, now: u64) -> bool {
    h.aspects.get(ai).filter(|a| a.ak.signal()).and_then(|a| signal_bound(core, h, a)).is_some_and(|t| t <= now)
}

/// A non-`Derived` source's bytes (its length tells the kind).
fn source_bytes(src: &osis_crdt::Source) -> Vec<u8> {
    match src.kind() {
        osis_crdt::SourceKind::Session(s) => s.to_bytes().to_vec(),
        osis_crdt::SourceKind::Commit(c) => c.0.to_vec(),
        osis_crdt::SourceKind::Derived(_) => Vec::new(),
    }
}

pub(crate) fn read_source(r: &mut Rd<'_>) -> Result<osis_crdt::Source> {
    Ok(match r.u8()? {
        31 => osis_crdt::Source::session(osis_crdt::Session::from_bytes(&r.arr()?)),
        32 => osis_crdt::Source::commit(CommitId(r.arr()?)),
        _ => return Err(crate::error::Error::Corrupt("owned source")),
    })
}

/// `src` (non-`Derived`) as its length and bytes.
pub(crate) fn write_source(w: Wr, src: &osis_crdt::Source) -> Wr {
    let b = source_bytes(src);
    w.u8(b.len() as u8).raw(&b)
}

pub(crate) fn encode_owned(v: &[Owned]) -> Vec<u8> {
    let mut w = Wr::new().u32(v.len() as u32);
    for o in v {
        w = match o {
            Owned::Range { src, lo, hi } => write_source(w.u8(0), src).u64(*lo).u64(*hi),
            Owned::Commit(c) => w.u8(1).raw(&c.0),
            Owned::Dots { src, ctrs } => {
                let mut w = write_source(w.u8(2), src).u32(ctrs.len() as u32);
                for c in ctrs {
                    w = w.u64(*c);
                }
                w
            }
        };
    }
    w.take()
}

pub(crate) fn decode_owned(b: &[u8]) -> Result<Vec<Owned>> {
    let mut r = Rd::new(b);
    let mut out = Vec::new();
    for _ in 0..r.u32()? {
        out.push(match r.u8()? {
            0 => Owned::Range { src: read_source(&mut r)?, lo: r.u64()?, hi: r.u64()? },
            1 => Owned::Commit(CommitId(r.arr()?)),
            _ => {
                let src = read_source(&mut r)?;
                let mut ctrs = Vec::new();
                for _ in 0..r.u32()? {
                    ctrs.push(r.u64()?);
                }
                Owned::Dots { src, ctrs }
            }
        });
    }
    r.end()?;
    Ok(out)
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

/// Whether the bodies of `(tid, ak)` have a relative keep bound (spec/history.md §3 Keeps): only then is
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
/// waiting for its write epoch (`cover_waits`), not kept by the keys (`role_keeps`), and a body, a leftover whose own writes live
/// (`Hold::Leftover::own_live`) or an own-gone leftover past its expiry (gone for good, its writes
/// in the coverer). A purge's bare leftover stays: the purge may fall and its writes come back.
/// The one judgment of which parts a cover drops: the drop (`drop_part_for`,
/// `Engine::droppable_if_covered`) and the compaction trigger's count (`compact::candidates`)
/// both ask it, so the trigger never counts a body its own snapshot leaves.
pub(crate) fn drops_as_covered(st: &State, c: &CommitId, m: &crate::engine::Meta, ai: usize, now: u64) -> bool {
    !m.is_dropped(ai) && !cover_waits(st, m, ai) && !role_keeps(st, c, m, ai) && (!m.own_gone(ai) || m.header.expires.is_some_and(|t| t <= now))
}

/// Whether part `ai` of `m` waits for its write epoch: no cover drops it while it does
/// (spec/history.md §1: a drop as covered does not stand while its part waits), as the drop table
/// judges (`drops::judge`), so node-sync's covered drops (`Engine::covered_drops`) never make a
/// drop the table fetches back.
pub(crate) fn cover_waits(st: &State, m: &crate::engine::Meta, ai: usize) -> bool {
    m.header.aspects.get(ai).is_some_and(|a| crate::apply::epoch_waits(st, &m.header, a).is_some())
}

/// Whether the keys keep part `ai` of role commit `c` (`m`) however it is covered (spec/history.md
/// §4 Kept for keys), each bounded by current state: its `keys.0` or `secrets.0` part where it is
/// the rotation commit of an epoch not superseded here (`rotation_keeps`), and a `secrets.0` part
/// whose boxes at an epoch name a keyset not taken in (`Core::named_held`): a grant write of its
/// commit is not taken in for keys meanwhile (`members::write_taken`); a wait, ending as the
/// keyset arrives.
///
/// Read from the held bodies' boxes by `c` (`Indexes::sealed`): a dropped part names nothing, as
/// `write_taken` reads it. O(the epochs `c` boxes at, and the keysets they name).
pub(crate) fn role_keeps(st: &State, c: &CommitId, m: &crate::engine::Meta, ai: usize) -> bool {
    if rotation_keeps(st, c, m, ai) {
        return true;
    }
    let Some(a) = m.header.aspects.get(ai) else { return false };
    if m.header.kind != Kind::Role || a.ak.as_str() != "secrets.0" || !m.valid_at(ai) {
        return false;
    }
    let t = a.tid;
    st.sealed_by(&t, c).any(|((r, _), s)| s.keysets.iter().any(|(h, ks)| ks.iter().any(|k| !st.named_held(h, r, k))))
}

/// Whether part `ai` of role commit `c` (`m`), its `keys.0` or `secrets.0` part, is kept as the
/// rotation commit of an epoch not superseded here, or of a read epoch a held write names, its
/// own or one derived from it (`Indexes::epoch_intro`, `Indexes::writes_at`; spec/history.md §4
/// Kept for keys): Established reads its record and boxes, only it takes an epoch in for writes
/// (spec/keys.md §9), and nothing stands in for it, so it is kept and must-hold under the units
/// carrying it (spec/sync-judgement.md §3) however covered: a node granted later fetches it, at
/// any depth back. O(the epochs of the thing).
pub(crate) fn rotation_keeps(st: &State, c: &CommitId, m: &crate::engine::Meta, ai: usize) -> bool {
    let Some(a) = m.header.aspects.get(ai) else { return false };
    if m.header.kind != Kind::Role || !matches!(a.ak.as_str(), "keys.0" | "secrets.0") || !m.valid_at(ai) {
        return false;
    }
    let t = a.tid;
    let mut rotated = st.ix.epoch_intro.run(crate::engine::thing_run(&t), (t, osis_base::Role::Sync, osis_crypto::Epoch::ZERO)..).take_while(|x| x.0.0 == t).filter(|x| x.1.commit == *c).map(|x| (x.0.1, x.0.2)).peekable();
    if rotated.peek().is_none() {
        return false;
    }
    let v = st.epochs(&t);
    rotated.any(|(r, e)| v.as_ref().is_none_or(|x| !x.role(r).superseded(&e)) || r == osis_base::Role::Read && st.ix.writes_at.contains_key(&(t, e)))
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
/// field 17; spec/validity.md §1.7, Own cover). It stands on that removal, which may fall (its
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
/// dropped other than as covered carries nothing, and an own replace dropped replaces nothing: the
/// parts dropped under them alone are missing again, by their drop verdicts (`drops`).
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
    let leftover = invalid || why == DropFor::Destroyed || why == DropFor::Cover && drops_as_covered(tx.core, c, &m, ai, tx.now().0) || a.ak.signal();
    if m.is_dropped(ai) || (m.own_gone(ai) && !leftover) {
        return Ok(false);
    }
    // its keep-at-least bound, judged while it is held: peers delete it `MAX_DRIFT` past
    let keep = if why == DropFor::Cover { bounds::part_keep(tx, c, &a.tid, &a.ak)? } else { 0 };
    let peer_delete_from = bounds::peer_delete_from(keep);
    // what its drop as covered rests on: when it was replaced (spec/history.md §4 Fetched back)
    let dated = if why == DropFor::Cover { bounds::drop_date(tx, c, ai)? } else { crate::engine::Dating::Live };
    // a setting dropped as covered stays in its thing's timeline, its entries kept with the drop
    // (spec/history.md §3 Timeline); dropped otherwise, it is none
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
    // (a plain commit counts only as its author's own whole replace: `snapshot::own_covers`)
    // (a gone delta's writes no body carries: nothing covers it)
    let gone = why == DropFor::Other && is_gone(tx.core, c, ai);
    let snaps: Vec<CommitId> = if invalid || gone || why == DropFor::Destroyed { Vec::new() } else { tx.core.held_snapshots(&k).map(|x| x.1).chain(snapshot::own_covers(tx.core, c, &a.tid, &a.ak)).filter(|s| s != c).collect() };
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
    let role = tx.core.ix.rotation_role.get(&(*c, ai)).copied();
    // a role-class body whole: what keys noted from it (`keys::keysets_of`, `forget_dropped`)
    let role_bodies: Vec<Fragment> = if is_role_class(a.ak.as_str()) { crate::apply::held_fragment(tx, c, ai)?.into_iter().collect() } else { Vec::new() };
    let keysets = crate::apply::keys::keysets_of(&m.header, ai, &role_bodies);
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
    let in_place = why == DropFor::Cover && !a.ak.signal() && !tx.core.gone_dirty.contains(&k);
    if in_place {
        crate::apply::shred_covered(tx, c, ai, &a.tid, &a.ak)?;
    }
    if stripped {
        leftover::remove(tx, &a.tid, &a.ak, c, ai)?;
    }
    // a part missing (again) and dropped is dropped, as an open reads it: received
    m.set_hold(ai, Hold::Dropped(Dropped { covered_by, why, peer_delete_from, dated, setting, role, keysets, superseded_by: BTreeSet::new(), strips: false }));
    if osis_schema::core_types::is_addenda(a.ak.as_str()) {
        crate::apply::validity::forget_addendum_body(tx.core, c, &a.tid);
    }
    if let Some(blob) = tx.get_commit(c)? {
        let rest = osis_commit::rewrite(&blob, |x| x == ai);
        tx.put_commit(c, &rest, &m, Shred::Yes, None)?;
    }
    let header = m.header.clone();
    tx.core.put_meta(*c, m);
    crate::apply::forget_snapshot(tx.core, &a.tid, &a.ak, c);
    crate::apply::keys::forget_dropped(tx, &header, ai, &role_bodies)?;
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
/// (each gone for a standing request, `held_purged`), no permanent delta (a lasting header stays,
/// spec/history.md §8) and no `created.0` delta (a thing's first commit stays): kept only so that
/// a fall of the request fetches a copy (`purge::rejudge_purges`), as one `kept_invalid` is.
/// Either class: node-sync forgets it once none of its purged parts is listed
/// (`Engine::forgettable`, `purged_unlisted`); a memory one is charged its own bytes until then.
pub(crate) fn kept_purged(core: &Core, c: &CommitId, m: &crate::engine::Meta) -> bool {
    if m.view.purges || m.view.kind != Kind::Content || core.ix.pending.contains_key(c) {
        return false;
    }
    // read on the memo clock: the answer holds until the commit's expiry
    let now = core.time.until(m.header.expires);
    let purged = |ai: usize| m.dropped(ai).is_some_and(|d| d.why == DropFor::Other) && m.header.aspects.get(ai).is_some_and(|a| held_purged(core, c, &a.tid, &a.ak, ai, now));
    let n = m.view.aspects.len();
    // a thing's first commit stays (its `created.0` part never drops)
    let kept = |a: &osis_commit::AspectEntry| a.ak.as_str() == osis_commit::retention::CREATED || history::permanent(core, &m.header, a);
    (0..n).any(purged) && (0..n).all(|ai| !m.holds(ai) || purged(ai)) && !m.header.aspects.iter().any(kept)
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
    tx.in_class(m.view.memory, |tx| tx.put_meta_record(c, m.clone()))?;
    Ok(Some(m))
}

/// `reopen` on `m`, the caller writing it.
pub(super) fn reopen_in(tx: &mut Tx<'_>, c: &CommitId, m: &mut crate::engine::Meta, ai: usize) {
    tx.core.touch();
    m.set_hold(ai, Hold::Missing(Missing::Plain));
    crate::apply::unjudge_part(tx.core, c, ai);
    // those are inputs of its judgment (`validity::rejudge_all` judges it again)
    tx.core.stale_commits.insert(*c);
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
    tx.in_class(m.view.memory, |tx| tx.put_meta_record(c, m))
}

/// Dropped part `ai` of `c` is dropped for `why` in place, keeping the judgments its body made
/// (`Dropped::role`); judged again (`stale_commits`).
pub(crate) fn drop_again(tx: &mut Tx<'_>, c: &CommitId, ai: usize, why: DropFor) -> Result<()> {
    let Some(mut m) = tx.core.ix.commits.get(c).cloned() else { return Ok(()) };
    let view = m.view.clone();
    let Some(d) = m.dropped_mut(ai).filter(|d| d.why != why) else { return Ok(()) };
    tx.core.touch();
    *d = Dropped { why, role: d.role, keysets: std::mem::take(&mut d.keysets), ..Dropped::default() };
    tx.core.stale_commits.insert(*c);
    tx.in_class(view.memory, |tx| tx.put_meta_record(c, m))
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
    if m.header.kind.is_compaction() && m.header.expires.is_some_and(|t| core.time.reached(t)) {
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
    core.ix.commits.get(c).is_some_and(|m| m.header.expires.is_none_or(|t| t > now)) && is_gone(core, c, ai)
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

/// A list of writes in `Owned`'s order, read by range: a gone list, or a sorted `Vec`.
pub(crate) trait SortedOwned {
    /// The entries between `lo` and `hi`, in order.
    fn between(&self, lo: Bound<&Owned>, hi: Bound<&Owned>) -> impl DoubleEndedIterator<Item = &Owned>;
}

impl SortedOwned for [Owned] {
    fn between(&self, lo: Bound<&Owned>, hi: Bound<&Owned>) -> impl DoubleEndedIterator<Item = &Owned> {
        let i = match lo {
            Bound::Included(x) => self.partition_point(|y| y < x),
            Bound::Excluded(x) => self.partition_point(|y| y <= x),
            Bound::Unbounded => 0,
        };
        let j = match hi {
            Bound::Included(x) => self.partition_point(|y| y <= x),
            Bound::Excluded(x) => self.partition_point(|y| y < x),
            Bound::Unbounded => self.len(),
        };
        self.get(i..j.max(i)).unwrap_or_default().iter()
    }
}

impl SortedOwned for Vec<Owned> {
    fn between(&self, lo: Bound<&Owned>, hi: Bound<&Owned>) -> impl DoubleEndedIterator<Item = &Owned> {
        self.as_slice().between(lo, hi)
    }
}

impl SortedOwned for crate::engine::maps::Members<'_, (Tid, Ak), Owned> {
    fn between(&self, lo: Bound<&Owned>, hi: Bound<&Owned>) -> impl DoubleEndedIterator<Item = &Owned> {
        self.range((lo, hi))
    }
}

/// Whether a write of `list` owns `d`: O(log its length) but for exact-dot entries of `d`'s
/// source. A source's ranges are disjoint (a counter is one delta's), so the last starting at or
/// below `d`'s counter is the only one that can.
pub(crate) fn sorted_owns(list: &(impl SortedOwned + ?Sized), d: &osis_crdt::Dot) -> bool {
    sorted_owner(list, d).is_some()
}

/// The entry of `list` owning `d` (`sorted_owns`).
fn sorted_owner<'a>(list: &'a (impl SortedOwned + ?Sized), d: &osis_crdt::Dot) -> Option<&'a Owned> {
    if let osis_crdt::SourceKind::Commit(c) = d.src.kind() {
        let k = Owned::Commit(*c);
        if let Some(x) = list.between(Bound::Included(&k), Bound::Included(&k)).next() {
            return Some(x);
        }
    }
    // `Owned`'s order: ranges by source and start, then commits, then exact dots by source
    let last = Owned::Range { src: d.src.clone(), lo: d.ctr, hi: u64::MAX };
    if let Some(x) = list.between(Bound::Unbounded, Bound::Included(&last)).next_back().filter(|x| matches!(x, Owned::Range { .. }) && x.owns(d)) {
        return Some(x);
    }
    let first = Owned::Dots { src: d.src.clone(), ctrs: Vec::new() };
    list.between(Bound::Included(&first), Bound::Unbounded).take_while(|x| matches!(x, Owned::Dots { src, .. } if *src == d.src)).find(|x| x.owns(d))
}

/// Takes `gone` off the gone list of `(tid, ak)`.
pub(crate) fn off_gone(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, gone: &[Owned]) {
    let k = (*tid, ak.clone());
    let mut any = false;
    for o in gone {
        any |= tx.core.ix.gone.remove(&k, o);
    }
    if any {
        tx.core.touch();
        tx.core.gone_dirty.insert(k);
    }
}

/// Puts `o` on the gone list of `(tid, ak)` (spec/crdt.md §4.7): the join-time predicate
/// that strips those writes' values from every body joined and holds the list elements they
/// created ended (`apply::remove_gone_writes`). Sorted: what the node holds, not the order it
/// learned it in. Whether any was new.
fn list_gone(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, o: &[Owned]) -> bool {
    let k = (*tid, ak.clone());
    let mut new = false;
    for x in o {
        new |= tx.core.ix.gone.insert(k.clone(), x.clone());
    }
    if new {
        tx.core.touch();
        tx.core.gone_dirty.insert(k);
    }
    new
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
        if m.missing(ai)
            && let Some(l) = leftover::get(tx, &a.tid, &a.ak, c, ai)?
        {
            // as bare as `unstrip` left it; a whole replace by the leftover, as a load reads it
            let whole = l.gives.is_none() && snapshot::whole_replace(&m.header, &a.ak, &l.fragment);
            m.set_hold(ai, Hold::Leftover { whole, own_live: false });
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
    let revivals = tx.core.revivals;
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
    if tx.core.revivals != revivals {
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
    // a held body keeps what it was judged; one held again (dropped as covered, missing) is a
    // whole replace by its leftover, as a load from the commit records reads it
    let whole_replace = m.whole(ai) || !m.holds(ai) && gives.is_none() && snapshot::whole_replace(&m.header, &a.ak, &body);
    leftover::put(tx, &a.tid, &a.ak, c, ai, &leftover::Leftover { fragment: body, gives, taken })?;
    // an expiring snapshot past its expiry holds no value (`expire_snapshot`)
    let ended = m.header.kind.is_compaction() && m.header.expires.is_some_and(|t| t <= tx.now().0);
    let own_live = gone_of(tx.core, &m.header, c, ai).is_empty() && !ended;
    if m.stripped(ai) && m.own_live(ai) == own_live {
        return Ok(());
    }
    let fresh = !m.stripped(ai);
    m.set_hold(ai, Hold::Leftover { whole: whole_replace, own_live });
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
/// `make_leftover` adopts it). A whole replace missing at the fall is no own replace: the
/// bodies dropped under it alone are missing again (`drops`), as `drop_part_for` judges an own
/// cover dropped; for a joining copy the replace stays one.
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
    tx.core.stale_commits.insert(*c);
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
        tx.in_class(m.view.memory, |tx| tx.put_meta_record(&c, m))?;
    }
    handed::unname(tx, s, tid, ak)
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

/// Writes the gone lists changed in this transaction, each once however many parts joined it.
pub(crate) fn persist_gone(tx: &mut Tx<'_>) -> Result<()> {
    for (tid, ak) in std::mem::take(&mut tx.core.gone_dirty) {
        match tx.core.ix.gone.get(&(tid, ak.clone())) {
            Some(list) => {
                let enc = encode_owned(&list.iter().cloned().collect::<Vec<_>>());
                tx.put_aspect_local(records::GONE, &tid, &ak, &enc)?;
            }
            None => {
                tx.txn.remove_local(&records::aspect_key(records::GONE, &tid, &ak), Shred::No)?;
            }
        }
    }
    Ok(())
}

/// After commit `id` applied (`ais` `None`) or its late parts `ais` joined: their expiry (now or
/// by timer), held purge requests against them, and, the commit applied, its purge request
/// against held deltas.
pub(crate) fn on_late(tx: &mut Tx<'_>, id: &CommitId, ais: Option<&BTreeSet<usize>>, changed: &mut BTreeSet<(Tid, Ak)>) -> Result<()> {
    let Some(h) = tx.core.ix.commits.get(id).map(|m| m.header.clone()) else { return Ok(()) };
    let mut purged = BTreeSet::new();
    on_parts(tx, id, &h, ais.cloned().unwrap_or_else(|| (0..h.aspects.len()).collect()), &mut purged, changed)?;
    if ais.is_none() {
        purge::apply_request(tx, id, &h, &mut purged)?;
        // a further minting of a held thing may bring it back after its expiry (`destroy::apply_destructions`)
        for a in h.aspects.iter().filter(|a| a.ak.as_str() == osis_commit::retention::CREATED) {
            if tx.core.mintings(&a.tid).nth(1).is_some() {
                tx.core.gone_dirty.insert((a.tid, a.ak.clone()));
            }
        }
    }
    purged_changed(tx, purged, changed);
    Ok(())
}

/// Whether `(tid, ak)` lists copies of source `src`'s writes gone as a commit not held here
/// (`purge::rejudge_carried`'s entries).
fn carried_gone(core: &Core, tid: &Tid, ak: &Ak, src: &osis_crdt::Source) -> bool {
    core.ix.gone.of(&(*tid, ak.clone())).iter().any(|o| matches!(o, Owned::Dots { src: s, .. } if s == src))
}

/// Parts `ais` of applied commit `id`: expiry (now or by timer), held purge requests naming
/// them, held snapshots' parts carrying purged values, and on a memory commit what it supersedes
/// or covers. One gone (a copy of an expired or purged delta, joined stripped) is held
/// as its leftover: the list holds only what is past its expiry or a standing purge drops
/// (`rejudge_purges` takes the rest out; `drop_gone`).
fn on_parts(tx: &mut Tx<'_>, id: &CommitId, h: &Header, ais: BTreeSet<usize>, purged: &mut BTreeSet<(Tid, Ak)>, changed: &mut BTreeSet<(Tid, Ak)>) -> Result<()> {
    for &ai in &ais {
        let Some(a) = h.aspects.get(ai) else { continue };
        if let Some(t) = h.expires {
            bounds::follow(tx, &a.tid, &a.ak)?;
            if t <= tx.now().0 {
                hold_gone(tx, id, ai, false, purged)?;
            } else {
                tx.put_timer(t, id, ai, T_EXPIRY)?;
            }
        }
        purge::purge_arrived(tx, id, h, ai, purged)?;
        // a snapshot's copies of commits not held here, judged by its facts; a commit whose copies
        // were judged so: its header decides from now on (spec/history.md §8 Without the header)
        if h.kind.is_compaction() || carried_gone(tx.core, &a.tid, &a.ak, &h.form.own_source(h.author, *id)) {
            purge::rejudge_carried(tx, &a.tid, &a.ak, purged)?;
        }
        drop_gone(tx, id, ai, purged)?;
        // a value part a purge request's header keeps listed to its floor, replaced or not by then,
        // whatever its aspect keeps: told when the floor passes (`listing::kept_passed`)
        if let Some(t) = osis_commit::retention::purge_keep_until(h).filter(|t| *t > tx.now().0 && *t < osis_commit::FOREVER)
            && !a.ak.signal()
        {
            tx.put_timer(t, id, ai, T_KEPT)?;
        }
        // a signal body goes at its keep bound, whole or as its leftover: by its aspect's walk
        // while its setting keeps it (`leaving`), then by its commit's purge floor if later
        if a.ak.signal() {
            let now = tx.now().0;
            if history::of(tx.core, &a.tid, &a.ak).leaves_at(Some(h.ts), h.ts) > now {
                leaving::fire_held(tx, &a.tid, &a.ak, (h.ts, *id))?;
            } else {
                match signal_bound(tx.core, h, a) {
                    Some(t) if t <= now => drop_part(tx, id, ai)?,
                    Some(t) => tx.put_timer(t, id, ai, T_KEPT)?,
                    None => {}
                }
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

/// A due timer: its time, commit, part index and kind (`T_EXPIRY`, `T_KEPT`).
pub(crate) type Due = (u64, CommitId, usize, u8);

/// A unit of a tick's work (`Engine::tick`), set aside alone at a fault (`Engine::take_units`,
/// `Core::ticks_aside`): finding what is due (`find_due`), or a due timer row (its time, commit,
/// part and kind).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum TickUnit {
    Find,
    Timer(Due),
}

/// What a tick has due (`TickUnit::Find`, a unit of its own): the timers not set aside, the timer floor moved past them all.
/// Set aside, it finds nothing until the next open, and the floor waits on drift alone.
fn find_due(tx: &mut Tx<'_>) -> Result<Vec<TickUnit>> {
    if tx.core.ticks_aside.contains(&TickUnit::Find) {
        tx.core.timer_floor = u64::MAX;
        return Ok(Vec::new());
    }
    #[cfg(test)]
    if tx.core.end_fault == Some(crate::engine::EndFault::Find) {
        return Err(crate::error::Error::Corrupt("a find fault (tests)"));
    }
    let (due, next) = due_timers(tx)?;
    // the timers these put lower it again
    tx.core.timer_floor = next;
    Ok(due.into_iter().map(TickUnit::Timer).collect())
}

/// The timers due by the wall clock, and when the first of the others is (`u64::MAX`: none).
fn due_timers(tx: &mut Tx<'_>) -> Result<(Vec<Due>, u64)> {
    let now = tx.now().0;
    let mut due = Vec::new();
    // keys sort by time: read up to the first not due
    let mut from: Vec<u8> = Vec::new();
    loop {
        let page = tx.txn.scan_local(records::TIMER, &from, 64)?;
        let n = page.len();
        for (k, v) in page {
            let tail = k.get(records::TIMER.len()..).unwrap_or_default();
            let (t, c, ai) = records::parse_timer(tail)?;
            if t > now {
                return Ok((due, t));
            }
            from = [tail, &[0]].concat();
            let d = (t, c, ai, v.first().copied().unwrap_or(0));
            if !tx.core.ticks_aside.contains(&TickUnit::Timer(d)) {
                due.push(d);
            }
        }
        if n < 64 {
            return Ok((due, u64::MAX));
        }
    }
}

/// Runs a tick's `units` (`Engine::tick`), their rebuilds once per aspect (`run_batched`).
fn tick_units(tx: &mut Tx<'_>, units: Vec<TickUnit>) -> Result<()> {
    let mut changed = BTreeSet::new();
    crate::apply::run_batched(tx, |tx| {
        for u in units {
            match u {
                // taken alone: what it finds are units of their own
                TickUnit::Find => {
                    find_due(tx)?;
                }
                TickUnit::Timer((t, c, ai, kind)) => {
                    // a memory commit's timer is memory work: what it writes stays in memory
                    let memory = tx.is_memory_commit(&c);
                    tx.in_class(memory, |tx| run_timer(tx, t, &c, ai, kind, &mut changed))?;
                }
            }
        }
        Ok(())
    })?;
    if !changed.is_empty() {
        tx.core.events.queue(Event::Changed { cause: Cause::Expiry, changed: changed.into_iter().collect() });
    }
    Ok(())
}

/// Runs due timer `t` of part `ai` of `c`, of `kind`; the aspects it changed go to `changed`.
fn run_timer(tx: &mut Tx<'_>, t: u64, c: &CommitId, ai: usize, kind: u8, changed: &mut BTreeSet<(Tid, Ak)>) -> Result<()> {
    #[cfg(test)]
    {
        tx.core.end_fault_due |= tx.core.end_fault == Some(crate::engine::EndFault::Commit(*c));
    }
    tx.remove_timer(t, c, ai)?;
    // a value part's keep bound changes nothing held, only its listing
    if kind == T_KEPT && tx.core.ix.commits.get(c).and_then(|m| m.view.aspects.get(ai)).is_some_and(|a| !a.ak.signal()) {
        return crate::engine::listing::kept_passed(tx, c, ai);
    }
    // judged again by node-sync whatever the timer did
    let mut ch = BTreeSet::new();
    if kind == T_KEPT {
        // a setting since may have moved the bound: judged by the setting now
        let now = tx.now().0;
        let bound = tx.core.ix.commits.get(c).map(|m| m.header.clone()).and_then(|h| Some(signal_bound(tx.core, &h, h.aspects.get(ai)?)));
        match bound {
            Some(Some(t)) if t > now => tx.put_timer(t, c, ai, T_KEPT)?,
            Some(None) => {}
            _ => {
                drop_part(tx, c, ai)?;
                crate::engine::edits::time_passed(tx, c, ai);
            }
        }
    } else {
        hold_gone(tx, c, ai, false, &mut ch)?;
    }
    // the bound may have ended the part's listing with nothing held changing (a purged
    // part's): its fold under its original judged again, and told (an event repeating a
    // page is harmless)
    if crate::engine::listing::listed(tx, c, ai)?.is_none()
        && let Some(a) = tx.core.ix.commits.get(c).and_then(|m| m.view.aspects.get(ai))
    {
        let (tid, ak) = (a.tid, a.ak.clone());
        tx.core.commits_named(tid, ak, *c);
        crate::engine::edits::time_passed(tx, c, ai);
    }
    memory::forget_if_spent(tx, c)?;
    changed.extend(ch);
    Ok(())
}

/// The parts of commit `id`'s stored pending copy (header `h`, resolved) past their expiry go as
/// their expiry timers take them (`Engine::tick`), before anything reads the copy to apply it: a
/// part waiting when its expiry passes counts as never received (spec/history.md §9), whenever
/// ticks run.
pub(crate) fn expire_waiting(tx: &mut Tx<'_>, id: &CommitId, pending: &osis_commit::CommitBlob, h: &Header) -> Result<()> {
    let Some(t) = h.expires.filter(|t| *t <= tx.now().0) else { return Ok(()) };
    let ais: BTreeSet<usize> = pending.parts.iter().map(|p| p.ai).filter(|ai| h.aspects.get(*ai).is_some()).collect();
    if ais.is_empty() {
        return Ok(());
    }
    let mut changed = BTreeSet::new();
    for ai in ais {
        run_timer(tx, t, id, ai, T_EXPIRY, &mut changed)?;
    }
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
    /// Runs what is due by the wall clock: expiries, purge floors (`T_KEPT`), and a transaction
    /// whose end acts on the verdicts the clock turned (bodies leaving history, `leaving`; live
    /// bounds the compaction trigger waits for, `compact::settle`; commits parked for drift).
    pub fn tick(&mut self) -> Result<()> {
        // one step: a fault of its end is no timer's (`Engine::in_step`)
        self.in_step(Engine::tick_in)
    }

    fn tick_in(&mut self) -> Result<()> {
        if !self.core.fallen.is_empty() {
            self.resnapshot_fallen()?;
        }
        // finding what is due, each due timer and each leaving aspect is a unit
        // (`Engine::take_units`): one failing is set aside alone, until the next open. Any
        // failure but the store's: a timer runs on held data peers wrote, so only a store
        // failure fails a tick (node-sync closes the node on it)
        let mut units = Vec::new();
        let r = self.run(|tx| {
            units = vec![TickUnit::Find];
            let found = find_due(tx)?;
            units.extend(found.iter().cloned());
            tick_units(tx, found)
        });
        let aside: fn(&crate::Error) -> bool = |e| !e.is_store();
        let r = match r {
            Err(e) if aside(&e) => self.split_units(units, e, aside, tick_units, |e, u, err| {
                let (commit, things) = match &u {
                    TickUnit::Find => (None, Vec::new()),
                    TickUnit::Timer((_, c, _, _)) => (Some(*c), Vec::new()),
                };
                crate::apply::tell_fault(&mut e.core, commit, things, &err);
                e.core.ticks_aside.insert(u);
                Ok(())
            }),
            r => r.map(|()| Vec::new()),
        };
        if r.is_err() {
            // the timers stay: due again
            self.core.timer_floor = 0;
        }
        r?;
        self.core.timer_floor = match self.core.ticks_aside.contains(&TickUnit::Find) {
            // as `find_due` set aside leaves it, whatever the faulting finding did not get to
            true => u64::MAX,
            false => self.core.timer_floor,
        };
        Ok(())
    }

    /// Whether a retention timer, durable or memory, is due by the wall
    /// clock: in memory, no store read (a timer removed without running may leave a false
    /// `true`, which the next `tick` clears). None on a closed node (`Engine::closed`).
    pub fn timers_due(&self) -> bool {
        !self.closed() && self.core.timer_floor.min(self.verdicts_next().unwrap_or(u64::MAX)) <= self.wall().0
    }

    /// When a stored copy's pend verdict, a part's drop verdict or an aspect's purge-on-replace,
    /// history cursor or trigger verdict next turns by the time alone (`memo::Verdicts::next`).
    fn verdicts_next(&self) -> Option<u64> {
        self.core.pend.as_ref().and_then(|t| t.next()).into_iter().chain(self.core.tables.drops.as_ref().and_then(|t| t.next())).chain(replace::none_next(&self.core)).chain(leaving::next(&self.core)).chain(compact::next(&self.core)).min()
    }

    /// When the next retention timer is due (wall ms).
    /// Asked by a driver at every step: one row read and the in-memory indexes borrowed, with
    /// none of a read's in-memory work (`Engine::read`: a mark, an undo, its debug check), which
    /// a borrow cannot need.
    pub fn next_timer(&mut self) -> Result<Option<u64>> {
        // past the rows set aside (`Core::ticks_aside`), each due already; with the finding set
        // aside, nothing it would find
        let found = !self.core.ticks_aside.contains(&TickUnit::Find);
        let aside = self.core.ticks_aside.len();
        let first = if found { self.scan_local(records::TIMER, aside + 1)? } else { Vec::new() };
        let core = &self.core;
        let part = first.iter().filter_map(|(k, v)| Some((records::parse_timer(k.get(records::TIMER.len()..)?).ok()?, v.first().copied().unwrap_or(0)))).find(|((t, c, ai), kind)| !core.ticks_aside.contains(&TickUnit::Timer((*t, *c, *ai, *kind)))).map(|((t, _, _), _)| t);
        let fallen = (!core.fallen.is_empty()).then(|| self.wall().0);
        // a stored copy whose pend verdict turns at a time (a `ts` ahead, an expiry, a signal's
        // keep bound: `apply::pend`), a part's drop verdict, an aspect's purge-on-replace
        // verdict or its history cursor's (`leaving`)
        let drift = self.verdicts_next();
        // blob waits a round takes on (`apply::walks::Walks::due`)
        let walks = core.walks.due().then(|| self.wall().0);
        Ok(part.into_iter().chain(fallen).chain(drift).chain(walks).min())
    }

    /// Whether held commit `c` is an own replace of `(tid, ak)` (`snapshot::covered`).
    pub fn own_replace(&self, c: &CommitId, tid: &Tid, ak: &Ak) -> bool {
        snapshot::own_replace(&self.core, c, tid, ak)
    }

    /// `s`'s author's held commits on `(tid, ak)` stamped before `s` (`Indexes::own_held`).
    pub fn own_held_before(&self, s: &CommitId, tid: &Tid, ak: &Ak) -> Vec<CommitId> {
        let Some(m) = self.core.ix.commits.get(s) else { return Vec::new() };
        let ts = m.view.ts;
        self.core.ix.own_held.get(&(*tid, ak.clone(), m.view.author)).into_iter().flatten().take_while(|x| x.0 < ts).map(|x| x.1).collect()
    }

    /// The own replaces that may cover `c` on `(tid, ak)` (`snapshot::own_covers`).
    pub fn own_covers(&self, c: &CommitId, tid: &Tid, ak: &Ak) -> Vec<CommitId> {
        snapshot::own_covers(&self.core, c, tid, ak)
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
        // received (`sync::missing`): another's commit holding nothing else goes with its header
        // (a creation stays: its header carries the minting)
        let unanswered = |ai: usize| m.missing(ai) && m.view.author != self.core.tid() && m.header.aspects.get(ai).is_some_and(|a| a.ak.as_str() != osis_commit::retention::CREATED) && crate::sync::missing::unanswered(&self.core, c);
        let gone = |ai: usize| covered(ai) || m.dropped_invalid(ai) || spent(ai) || unheld(ai) || unanswered(ai);
        let n = m.view.aspects.len();
        if matches!(m.view.kind, Kind::Content | Kind::ContentSnapshot) && (0..n).all(gone) {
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
    /// (`drop_body`; spec/history.md §5 Covered, Own replaces, Keep bounds;
    /// spec/sync-compaction.md §1 Own bodies): each covered by a held valid snapshot (of two
    /// covered-equal ones the higher commit ID goes) or by its author's own replaces, past its
    /// keep-at-least bound (read on the memo clock: a bound ahead wakes the reader then), never a
    /// delta this node wrote with no dead write under another's snapshot; under own replaces the
    /// commit goes only whole. A valid part missing here drops as covered by the same rule, under
    /// a snapshot alone (`snapshot::covered` judges a body not held by the snapshot's tables): a
    /// node that never received a part a strip left out reads it as one received and dropped
    /// under that cover, missing again once no coverer carries it (`drops`). A memo-read
    /// judgement: what it read moving makes it due again.
    pub fn covered_drops(&mut self, c: &CommitId) -> Result<Vec<(Tid, Ak)>> {
        let Some(m) = self.core.ix.commits.get(c).cloned() else { return Ok(Vec::new()) };
        if m.view.memory || !matches!(m.view.kind, Kind::Content | Kind::ContentSnapshot | Kind::Role | Kind::RoleSnapshot) {
            return Ok(Vec::new());
        }
        let keeps = self.part_keeps(c)?;
        let reached = |e: &Engine, t: u64| e.core.time.reached(t);
        // held or missing parts a cover may drop: past their keep bound, an own-gone leftover
        // (never a missing part) only past its expiry
        let mut parts = Vec::new();
        let mut held = 0;
        for (ai, a) in m.header.aspects.iter().enumerate() {
            let missing = m.missing(ai) && m.valid_at(ai);
            if !missing && (!m.holds(ai) || m.is_dropped(ai)) {
                continue;
            }
            held += usize::from(!missing);
            let leftover_due = !m.own_gone(ai) || m.header.expires.is_some_and(|t| reached(self, t));
            let keep = keeps.get(ai).copied().unwrap_or(osis_commit::FOREVER);
            if compact::compactable(&a.ak) && leftover_due && bounds::cover_due(&self.core, c, &m, ai, keep) {
                parts.push((a.tid, a.ak.clone(), missing));
            }
        }
        let c = *c;
        self.read(|tx| {
            let mut by_snapshot = Vec::new();
            let mut by_own = Vec::new();
            let mut unheld = Vec::new();
            for (tid, ak, missing) in parts {
                let snaps: Vec<CommitId> = tx.core.held_snapshots(&(tid, ak.clone())).map(|x| x.1).filter(|s| *s != c).collect();
                let mut done = false;
                for s in snaps {
                    // a part never received holds nothing to keep: any cover drops it,
                    // another node's own cover too (spec/history.md §5 Covered)
                    if snapshot::drops_under(tx, &s, &c, &tid, &ak)? && (missing || !own_kept_under(tx, &s, &c, &tid, &ak)?) {
                        done = true;
                        break;
                    }
                }
                if done {
                    if missing { unheld.push((tid, ak)) } else { by_snapshot.push((tid, ak)) };
                    continue;
                }
                if missing {
                    continue;
                }
                // `covered` asks a plain cover for its second own replace itself
                if let Some(q) = snapshot::own_covers(tx.core, &c, &tid, &ak).first()
                    && snapshot::covered(tx, q, &c, &tid, &ak)? == Some(true)
                {
                    by_own.push((tid, ak));
                }
            }
            // own replaces drop a commit only whole: every part it holds covered (by them or a snapshot)
            if by_snapshot.len() + by_own.len() == held {
                by_snapshot.extend(by_own);
            }
            by_snapshot.extend(unheld);
            Ok(by_snapshot)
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

#[cfg(test)]
mod tests_carried;
#[cfg(test)]
mod tests_forged;
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use crate::Mutation;
    use crate::engine::{DropFor, Hold, Missing};
    use crate::flows::Lowering;
    use crate::local_peer::LocalPeer;
    use osis_base::{Ak, CommitId, Role, Value, Time};
    use osis_crdt::{Op, PathOp, PathSeg};
    use osis_schema::core_types as ct;

    // spec/sync-set.md §3 (Nothing of R stays), spec/history.md §12 (What a held thing needs):
    // peer 1 holds peer 0's thing, lets it go and restarts before any pass ends. No open keeps what
    // was leaving, and an idle node ends no pass: with none in flight the open's judgement runs at
    // once and the content goes (failed: it waited for a pass end, and the content stayed read).
    #[test]
    fn a_thing_leaving_at_a_restart_goes_with_no_pass_in_flight() {
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let me = lp.peers[0].engine.tid();
        let x = Ak::new("x:a.0").unwrap();
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, me);
        m.set(t, &x, &Value::Int(1)).unwrap();
        lp.peers[0].commit(m).unwrap();
        lp.share(0, t);
        lp.sync_all().unwrap();
        assert_eq!(lp.peers[1].engine.get(&t, &x).unwrap(), Some(Value::Int(1)), "control: held, read");
        lp.peers[1].engine.unhold(osis_base::Strong(t)).unwrap();
        lp.peers[1].restart(1).unwrap();
        lp.peers[1].engine.passes_in_flight(&Default::default()).unwrap();
        assert_eq!(lp.peers[1].engine.get(&t, &x).unwrap(), None);
    }

    /// `n` writes, each of one key of a dated map on its own, then one replacing the first key:
    /// how many of the first `n` writes' "replaced" verdicts (`bounds::dead`, read through
    /// `Judge` at row grain) the last write moved, and whether the first is replaced.
    fn deaths_moved(n: usize) -> (usize, bool) {
        let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
        let (t, x) = kept_on(&mut lp);
        let mut m = Mutation::new();
        m.set(t, &x, &Value::Map(Default::default())).unwrap();
        lp.peers[0].commit(m).unwrap();
        let put = |lp: &mut LocalPeer, k: usize, v: &str| {
            let mut m = Mutation::new();
            m.op(t, &x, PathOp { path: vec![PathSeg::Key(Value::Int(k as i64))], op: Op::Set(Value::Str(v.repeat(200))) }).unwrap();
            lp.advance(1);
            lp.peers[0].commit(m).unwrap().unwrap()
        };
        let writes: Vec<CommitId> = (0..n).map(|k| put(&mut lp, k, "a")).collect();
        let e = &mut lp.peers[0].engine;
        let judge = |e: &mut crate::Engine, c: &CommitId| e.read(|tx| {
            let ai = super::aspect_index(tx.core, c, &t, &x).unwrap();
            super::bounds::dead(&mut crate::engine::judge::Judge::of(tx), c, ai)
        }).unwrap();
        let mut fx: osis_base::memo::Effects<CommitId, bool> = osis_base::memo::Effects::new("test: replaced");
        for c in &writes {
            fx.want(*c);
        }
        for c in fx.due() {
            fx.settle(&c, || judge(e, &c));
        }
        put(&mut lp, 0, "b");
        let e = &mut lp.peers[0].engine;
        let moved = fx.due();
        (moved.len(), judge(e, &writes[0]))
    }

    // spec/history.md §1 (Bodies and deaths), notes/verdicts-design.md (Build order 3): a verdict
    // reading whether a body is replaced reads the state and the held writes at its positions,
    // a row at a time: a write at one key of a large paged map moves the verdicts of the bodies on
    // the pages it touched, never every body's.
    #[test]
    fn a_replaced_verdict_moves_with_its_own_pages() {
        let (small, first) = deaths_moved(40);
        assert!(first, "the replaced write is dead");
        let (big, _) = deaths_moved(400);
        assert!(small > 0 && big <= small + 2, "verdicts moved by one write: {small} of 40, {big} of 400");
    }

    /// One writer's thing with `n` purge-on-replace aspects, each written twice, a commit each; how many
    /// purge-on-replace verdicts one more edit of the first judges, and whether that aspect's
    /// replaced body went under its cover.
    fn none_judged(n: usize) -> (u64, bool) {
        judged_by_an_edit(n, osis_schema::History::PurgeOnReplace, "purge on replace: judged")
    }

    /// `none_judged` with every aspect's entry `history`, counting `what`.
    fn judged_by_an_edit(n: usize, history: osis_schema::History, what: &str) -> (u64, bool) {
        let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
        let me = lp.peers[0].engine.tid();
        let aks: Vec<Ak> = (0..n).map(|i| Ak::new(format!("x:a{i}.0")).unwrap()).collect();
        let purge = ct::RetentionEntry { history: Some(history), ..Default::default() };
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, me);
        let setting: ct::RetentionSetting = aks.iter().map(|a| (a.clone(), purge)).collect();
        m.set(t, &ct::RETENTION, &setting).unwrap();
        lp.peers[0].commit(m).unwrap();
        // a commit per aspect: a commit with parts on many moves each of their verdicts
        let mut last = None;
        for v in 0..2 {
            lp.advance(1000);
            for a in aks.iter().rev() {
                let mut m = Mutation::new();
                m.set(t, a, &Value::Int(v)).unwrap();
                last = lp.peers[0].commit(m).unwrap();
            }
        }
        lp.advance(1000);
        osis_base::costs::take();
        let mut m = Mutation::new();
        m.set(t, &aks[0], &Value::Int(9)).unwrap();
        lp.peers[0].commit(m).unwrap();
        let judged = osis_base::costs::take().iter().filter(|c| c.0 == what).map(|c| c.2).sum();
        (judged, !lp.peers[0].engine.body_not_dropped(&last.unwrap(), &t, &aks[0]))
    }

    // spec/history.md §3 (In history), notes/verdicts-design.md (history cursors): a replaced body
    // kept a second is told leaving when the clock passes that, by its cursor's verdict alone (no
    // timer), and a write on another thing judges no cursor.
    #[test]
    fn a_body_leaves_history_as_the_clock_passes_its_bound() {
        let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
        let me = lp.peers[0].engine.tid();
        let x = Ak::new("x:a.0").unwrap();
        let keep = ct::RetentionEntry { history: Some(osis_schema::History::Keep { until: None, after: Some(1_000) }), ..Default::default() };
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, me);
        m.set(t, &ct::RETENTION, &[(x.clone(), keep)].into_iter().collect::<ct::RetentionSetting>()).unwrap();
        lp.peers[0].commit(m).unwrap();
        let ids: Vec<CommitId> = (0..2)
            .map(|v| {
                lp.advance(100);
                let mut m = Mutation::new();
                m.set(t, &x, &Value::Int(v)).unwrap();
                lp.peers[0].commit(m).unwrap().unwrap()
            })
            .collect();
        lp.peers[0].engine.listen_commits(std::sync::Arc::new(move |y: &osis_base::Tid| *y == t));
        lp.peers[0].drain_events();
        let told = |lp: &mut LocalPeer| lp.peers[0].drain_events().into_iter().any(|e| matches!(e, crate::Event::Commits(ch) if ch.iter().any(|c| c.id == ids[0])));
        let mut m = Mutation::new();
        let u = lp.peers[0].engine.new_thing(&mut m, me);
        m.set(u, &x, &Value::Int(1)).unwrap();
        lp.peers[0].commit(m).unwrap();
        osis_base::costs::take();
        let mut m = Mutation::new();
        m.set(u, &x, &Value::Int(2)).unwrap();
        lp.peers[0].commit(m).unwrap();
        let judged: u64 = osis_base::costs::take().iter().filter(|c| c.0 == "leaving: judged").map(|c| c.2).sum();
        assert_eq!(judged, 0, "a write elsewhere judges no cursor");
        assert!(!told(&mut lp), "in history for a second");
        lp.advance(1_000);
        lp.peers[0].tick().unwrap();
        assert!(told(&mut lp), "told leaving once the clock passed its bound");
    }

    // notes/verdicts-design.md (history cursors), notes/principles.md (Check scaling): an edit of
    // one dated aspect judges that aspect's cursor alone, at 4 and 40 aspects with cursors.
    #[test]
    fn an_edit_judges_its_own_aspects_cursor() {
        let keep = osis_schema::History::Keep { until: None, after: Some(1_000_000) };
        let (small, _) = judged_by_an_edit(4, keep, "leaving: judged");
        let (big, _) = judged_by_an_edit(40, keep, "leaving: judged");
        assert!(small > 0 && big == small, "cursors judged by one edit: {small} of 4 aspects, {big} of 40");
    }

    // spec/history.md §4 (Purge on replace), notes/verdicts-design.md (the none table): an edit
    // of one purge-on-replace aspect judges that aspect's verdict alone, whatever the other
    // aspects held: its cover written and the body it replaced dropped, at 4 and 40 aspects.
    #[test]
    fn an_edit_judges_its_own_aspects_purge_on_replace_verdict() {
        let (small, went) = none_judged(4);
        assert!(went, "the replaced body went under the cover");
        let (big, _) = none_judged(40);
        assert!(small > 0 && big == small, "verdicts judged by one edit: {small} of 4 aspects, {big} of 40");
    }

    /// A purge-on-replace body whose commit carries a purge request, replaced and covered: whether
    /// it is held just short of its purge floor and just past it, the clock passing it with no
    /// write, a restart between when `restart`; and whether its aspect's verdict wakes the node at
    /// the floor.
    fn floor_kept(restart: bool) -> (bool, bool, bool) {
        let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
        let me = lp.peers[0].engine.tid();
        let (x, y) = (Ak::new("x:a.0").unwrap(), Ak::new("x:b.0").unwrap());
        let purge = ct::RetentionEntry { history: Some(osis_schema::History::PurgeOnReplace), ..Default::default() };
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, me);
        m.set(t, &ct::RETENTION, &[(x.clone(), purge)].into_iter().collect::<ct::RetentionSetting>()).unwrap();
        m.set(t, &y, &Value::Int(0)).unwrap();
        let first = lp.peers[0].commit(m).unwrap().unwrap();
        lp.advance(1000);
        let mut m = Mutation::new();
        m.set(t, &x, &Value::Int(1)).unwrap();
        m.purge_commit(first, t, y.clone());
        let body = lp.peers[0].commit(m).unwrap().unwrap();
        lp.advance(1000);
        let mut m = Mutation::new();
        m.set(t, &x, &Value::Int(2)).unwrap();
        lp.peers[0].commit(m).unwrap();
        let floor = lp.peers[0].engine.header(&body).unwrap().ts.wall_ms().0 + osis_base::format::ROLE_KEEP_MS;
        let now = lp.peers[0].engine.wall().0;
        lp.advance(floor - now - 1);
        lp.peers[0].tick().unwrap();
        let before = lp.peers[0].engine.body_not_dropped(&body, &t, &x);
        if restart {
            lp.peers[0].restart(1).unwrap();
        }
        // the verdict's own wake, not a timer (a listing's at the floor may come too)
        let woken = super::replace::none_next(&lp.peers[0].engine.core) == Some(floor);
        lp.advance(2);
        lp.peers[0].tick().unwrap();
        (before, lp.peers[0].engine.body_not_dropped(&body, &t, &x), woken)
    }

    // spec/history.md §4 (A request's commit), notes/verdicts-design.md (the
    // none table): a replaced purge-on-replace body its commit's purge floor keeps goes as the
    // clock passes the floor, by its aspect's verdict alone (no timer), across a restart alike.
    #[test]
    fn a_purge_on_replace_body_goes_at_its_purge_floor() {
        assert_eq!(floor_kept(false), (true, false, true), "held to its floor, a wake there, gone past it");
        assert_eq!(floor_kept(true), (true, false, true), "the same across a restart");
    }

    // spec/history.md §12 Forgetting, §14: a forgotten commit's mark (`f/`) stays while the aspect
    // holds a body an undo could revert (an undo of it may have replaced what was forgotten) and
    // goes with the last of them: storage as a node's that never held the forgotten commit
    // (`apply::settle_forgotten`; sync `growth::releasing_own_things_*`).
    #[test]
    fn a_forgotten_mark_goes_with_the_last_revertible_body() {
        let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
        let me = lp.peers[0].engine.tid();
        let x = Ak::new("x:a.0").unwrap();
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, me);
        lp.peers[0].commit(m).unwrap();
        let cs: Vec<CommitId> = (0..3)
            .map(|v| {
                lp.advance(1000);
                let mut m = Mutation::new();
                m.set(t, &x, &Value::Int(v)).unwrap();
                lp.peers[0].commit(m).unwrap().unwrap()
            })
            .collect();
        let e = &mut lp.peers[0].engine;
        e.snapshot(&t, &x).unwrap().unwrap();
        e.drop_body(&cs[0], &t, &x).unwrap();
        e.forget_commits(&[cs[0]]).unwrap();
        let k = (t, x.clone());
        assert!(e.core.ix.forgotten.get(&k).is_some(), "an undo of a later held body counts it");
        assert!(e.local_census().unwrap().contains_key("f/"), "its row");
        for c in &cs[1..] {
            e.drop_body(c, &t, &x).unwrap();
        }
        assert_eq!(e.core.ix.forgotten.get(&k), None, "no body left to revert");
        assert!(!e.local_census().unwrap().contains_key("f/"), "no row");
    }

    // spec/history.md §1 (replaced), scale: a reset killing every write of a filled map dates
    // the fill and a snapshot of it walking each held part a few times for its winners, never
    // once per death: the same count for 10 times the writes.
    #[test]
    fn reset_judged_walks_parts_once() {
        let walks = |n: usize| {
            let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
            let (t, x) = kept_on(&mut lp);
            let mut m = Mutation::new();
            m.set(t, &x, &Value::Map((0..n).map(|i| (Value::Str(format!("k{i}")), Value::Int(i as i64))).collect())).unwrap();
            let fill = lp.peers[0].commit(m).unwrap().unwrap();
            lp.advance(10);
            let snap = lp.peers[0].engine.snapshot(&t, &x).unwrap().unwrap();
            lp.advance(10);
            let mut m = Mutation::new();
            m.set(t, &x, &Value::Int(0)).unwrap();
            osis_base::costs::take();
            let reset = lp.peers[0].commit(m).unwrap().unwrap();
            let e = &mut lp.peers[0].engine;
            let at = Some(e.header(&reset).unwrap().ts);
            assert_eq!([e.replaced_at(&fill, &t, &x).unwrap(), e.replaced_at(&snap, &t, &x).unwrap()], [at, at]);
            osis_base::costs::take().iter().filter(|c| c.0 == "death walks").map(|c| c.2).sum::<u64>()
        };
        let w = walks(20);
        assert!(w > 0);
        assert_eq!(walks(200), w, "walks per judgment grow with the deaths");
    }

    // spec/history.md §1 (replaced), issues/derived-state-recomputed.md: a replaced body's keep
    // bound is judged once per change of what it reads (its date, held as its row): asked again,
    // after writes on another aspect, or after a write on its aspect superseding another body's
    // writes, it judges nothing; the body that write replaces is judged again.
    #[test]
    fn replaced_bound_judged_once_per_change_of_its_aspect() {
        let (mut lp, t, x) = kept_register(954);
        let y = Ak::new("x:n.0").unwrap();
        let first = write_x(&mut lp, t, &x, 1);
        let second = write_x(&mut lp, t, &x, 2);
        let judged_of = |lp: &mut LocalPeer, c: &CommitId| {
            osis_base::costs::take();
            let k = lp.peers[0].engine.part_keeps(c).unwrap();
            let n = |name: &str, c: &[(&str, std::time::Duration, u64)]| c.iter().filter(|x| x.0 == name).map(|x| x.2).sum::<u64>();
            let c = osis_base::costs::take();
            (k, n("part bounds", &c) + n("replaced at", &c) + n("held writes", &c) + n("deaths: a body", &c))
        };
        let judged = |lp: &mut LocalPeer| judged_of(lp, &first);
        let (k, n) = judged(&mut lp);
        assert!(n > 0 && k.iter().any(|k| *k > 0), "judged: {k:?}");
        assert_eq!(judged(&mut lp), (k.clone(), 0), "asked again");
        write_x(&mut lp, t, &y, 1);
        write_x(&mut lp, t, &y, 2);
        assert_eq!(judged(&mut lp), (k.clone(), 0), "writes on another aspect");
        let live = judged_of(&mut lp, &second);
        write_x(&mut lp, t, &x, 3);
        assert_eq!(judged(&mut lp), (k.clone(), 0), "a write on its aspect replacing another body");
        let (dated, n) = judged_of(&mut lp, &second);
        assert!(n > 0 && dated != live.0, "the body it replaces judged again: {live:?} then {dated:?}");
    }

    /// Three synced peers: admin 0 makes a thing (with `setting`, if any), grants peer 1 write
    /// and peer 2 read on it.
    pub(super) fn admin_writer_reader(setting: Option<ct::RetentionSetting>) -> (LocalPeer, osis_base::Tid) {
        let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let [a, w, r] = [0, 1, 2].map(|i| lp.peers[i].engine.tid());
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, a);
        if let Some(s) = setting {
            m.set(t, &ct::RETENTION, &s).unwrap();
        }
        lp.peers[0].commit(m).unwrap();
        lp.hold(t);
        for (who, role) in [(w, Role::Write), (r, Role::Read)] {
            lp.peers[0].engine.grant(&t, &who, &ct::Grant { role, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        }
        (lp, t)
    }

    // spec/history.md §3 The setting (a write waits for the setting the node knows its thing
    // has), §4 Purge on replace: writer 1 holds two bodies of a register and knows t's setting
    // only by a header whose part it lacks, so it may write on t only later and t waits
    // (`Indexes::cover_waiting`); the setting's part arriving ends the wait, with nothing else
    // moving (the may-write verdict reads the setting; failed with a wait woken by `created.0`,
    // `keys.0` and `secrets.0` alone).
    #[test]
    fn a_wait_to_write_ends_with_the_settings_arrival() {
        let reg = Ak::new("x:a.0").unwrap();
        let (mut lp, t) = admin_writer_reader(None);
        for v in [1, 2] {
            lp.advance(10);
            let mut m = Mutation::new();
            m.set(t, &reg, &Value::Int(v)).unwrap();
            lp.peers[0].commit(m).unwrap();
        }
        lp.sync_all().unwrap();
        lp.advance(10);
        let mut m = Mutation::new();
        m.set(t, &ct::RETENTION, &ct::RetentionSetting::of(reg.clone(), osis_schema::History::Keep { until: None, after: Some(3_600_000) })).unwrap();
        let s = lp.peers[0].commit(m).unwrap().unwrap();
        let whole = lp.peers[0].engine.package(&s).unwrap().unwrap();
        let mut header_only = whole.clone();
        let mut blob = osis_commit::CommitBlob::decode(&whole.bytes).unwrap();
        blob.parts.clear();
        header_only.bytes = blob.encode();
        lp.deliver_any(1, &header_only).unwrap();
        let e = &mut lp.peers[1].engine;
        e.core.compaction.weigh((t, reg.clone()));
        e.compactions().unwrap();
        assert!(e.core.ix.cover_waiting.contains(&(t, reg.clone())), "t waits for its setting");
        lp.deliver_any(1, &whole).unwrap();
        assert!(!lp.peers[1].engine.core.ix.cover_waiting.contains(&(t, reg)), "the setting's arrival ends the wait");
    }

    /// A thing of peer 0 whose `x:m.0` keeps history an hour (so replaced bodies are dated).
    fn kept_on(lp: &mut LocalPeer) -> (osis_base::Tid, Ak) {
        let a = lp.peers[0].engine.tid();
        let x = Ak::new("x:m.0").unwrap();
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, a);
        m.set(t, &ct::RETENTION, &ct::RetentionSetting::of(x.clone(), osis_schema::History::Keep { until: None, after: Some(3_600_000) })).unwrap();
        lp.peers[0].commit(m).unwrap();
        lp.hold(t);
        (t, x)
    }

    /// One peer and `kept_on`.
    fn kept_register(seed: u64) -> (LocalPeer, osis_base::Tid, Ak) {
        let mut lp = LocalPeer::new(1, seed, Time(1_700_000_000_000)).unwrap();
        let (t, x) = kept_on(&mut lp);
        (lp, t, x)
    }

    /// A write of `x` 10 ms after the last.
    fn write_x(lp: &mut LocalPeer, t: osis_base::Tid, x: &Ak, v: i64) -> CommitId {
        let mut m = Mutation::new();
        m.set(t, x, &Value::Int(v)).unwrap();
        lp.advance(10);
        lp.peers[0].commit(m).unwrap().unwrap()
    }

    // issues/derived-state-recomputed.md item 1. Dating a replaced body
    // reads its aspect's held writes, amended by each join: a write decodes its own body however
    // many the aspect holds (read anew, the aspect's every body: n at n, 10n at 10n).
    #[test]
    fn a_join_decodes_its_own_body_not_the_aspects() {
        let per_join = |n: i64| {
            let (mut lp, t, x) = kept_register(957);
            let mut prev = write_x(&mut lp, t, &x, 0);
            for v in 1..=n {
                let c = write_x(&mut lp, t, &x, v);
                lp.peers[0].engine.part_keeps(&prev).unwrap();
                prev = c;
            }
            osis_base::costs::take();
            write_x(&mut lp, t, &x, n + 1);
            assert!(lp.peers[0].engine.part_keeps(&prev).unwrap().iter().any(|k| *k > 0), "dated");
            let c = osis_base::costs::take();
            let count = |name: &str| c.iter().filter(|s| s.0 == name).map(|s| s.2).sum::<u64>();
            (count("deaths: a body"), count("held writes"))
        };
        assert_eq!(per_join(8), (1, 0), "at 8 bodies");
        assert_eq!(per_join(80), (1, 0), "at 80 bodies");
    }

    // notes/engine-retention-dating.md, Rows. The aspect's held writes, kept
    // in rows and followed by each join and leave, are those its held bodies give from nothing,
    // row for row: after a join, a snapshot's join, a join undone by a failed transaction that
    // brought them up to date, and a body dropped as covered.
    #[cfg(debug_assertions)]
    #[test]
    fn held_writes_kept_are_those_of_the_held_bodies() {
        use crate::error::Error;
        let (mut lp, t, x) = kept_register(958);
        let check = |lp: &mut LocalPeer, what: &str| {
            lp.peers[0]
                .engine
                .run(|tx| super::bounds::index_exact(tx, &t, &x, what))
                .unwrap();
        };
        let first = write_x(&mut lp, t, &x, 0);
        check(&mut lp, "built");
        write_x(&mut lp, t, &x, 1);
        check(&mut lp, "a join");
        lp.advance(10);
        let snap = lp.peers[0].engine.snapshot(&t, &x).unwrap().unwrap();
        check(&mut lp, "a snapshot's join");
        let r = lp.peers[0].engine.run(|tx| {
            let mut m = Mutation::new();
            m.set(t, &x, &Value::Int(2)).unwrap();
            crate::engine::write::commit_in(tx, m)?;
            super::bounds::settle_index(tx, &t, &x)?;
            Err::<(), _>(Error::Misuse("test: undo"))
        });
        assert!(r.is_err());
        check(&mut lp, "a join undone after it was followed");
        write_x(&mut lp, t, &x, 3);
        check(&mut lp, "a join after the undone one");
        lp.advance(3_600_000);
        lp.peers[0].engine.drop_body(&first, &t, &x).unwrap();
        check(&mut lp, "a body dropped");
        assert!(lp.peers[0].engine.core.ix.commits.get(&snap).is_some());
    }

    // notes/engine-retention-dating.md, Rows. The aspect's held writes kept
    // are those of its held bodies when a part invalid here joins (un-merged: it gives nothing),
    // and when a valid one joins inside its record.
    #[cfg(debug_assertions)]
    #[test]
    fn held_writes_over_an_invalid_part_are_those_of_the_held_bodies() {
        let mut lp = LocalPeer::new(4, 959, Time(1_700_000_000_000)).unwrap();
        let (t, x) = kept_on(&mut lp);
        lp.sync_all().unwrap();
        for (w, role) in [(1, Role::Write), (2, Role::Write), (3, Role::Read)] {
            let w = lp.peers[w].engine.tid();
            lp.peers[0].engine.grant(&t, &w, &ct::Grant { role, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        }
        lp.sync_all().unwrap();
        let check = |lp: &mut LocalPeer, what: &str| {
            lp.peers[3]
                .engine
                .run(|tx| super::bounds::index_exact(tx, &t, &x, what))
                .unwrap();
        };
        // node 2 puts a map at `a`, node 1 writes inside it; node 0 removes node 2 before seeing it
        let mut m = Mutation::new();
        m.set(t, &x, &Value::Map(osis_base::ValueMap::from([(Value::Str("a".into()), Value::Map(osis_base::ValueMap::from([(Value::Str("b".into()), Value::Int(1))])))]))).unwrap();
        lp.advance(10);
        let rogue = lp.peers[2].commit(m).unwrap().unwrap();
        let rogue = lp.peers[2].engine.package(&rogue).unwrap().unwrap();
        lp.deliver(1, &rogue).unwrap();
        let mut m = Mutation::new();
        m.op(t, &x, PathOp { path: vec![PathSeg::Key(Value::Str("a".into())), PathSeg::Key(Value::Str("c".into()))], op: Op::Set(Value::Int(2)) }).unwrap();
        lp.advance(10);
        let inside = lp.peers[1].commit(m).unwrap().unwrap();
        let inside = lp.peers[1].engine.package(&inside).unwrap().unwrap();
        let r = lp.peers[2].engine.tid();
        use std::collections::{BTreeMap, BTreeSet};
        let scope = crate::apply::receipt::LoweringScope { roles: BTreeMap::from([(r, BTreeSet::from([t]))]), content: BTreeMap::from([(r, BTreeSet::from([t]))]) };
        let f = lp.peers[0].engine.frontier(&scope, Time(1_700_000_000_000)).unwrap();
        let mut m = Mutation::new();
        m.op(t, &ct::ROLES, PathOp { path: Vec::new(), op: Op::Remove(Value::Weak(r)) }).unwrap();
        m.frontier(osis_perm::Frontier::new(f.commits));
        lp.advance(10);
        let lower = lp.peers[0].commit(m).unwrap().unwrap();
        let lower = lp.peers[0].engine.package(&lower).unwrap().unwrap();
        check(&mut lp, "every part valid");
        lp.deliver(3, &lower).unwrap();
        lp.deliver(3, &rogue).unwrap();
        assert!(lp.peers[3].engine.core.ix.invalid.get(&(t, x.clone())).is_some_and(|s| !s.is_empty()));
        check(&mut lp, "an invalid part joined");
        lp.deliver(3, &inside).unwrap();
        check(&mut lp, "a join inside the invalid part's record");
        // with the invalid part held, a join reads its own body alone
        let mut m = Mutation::new();
        m.op(t, &x, PathOp { path: vec![PathSeg::Key(Value::Str("d".into()))], op: Op::Set(Value::Int(3)) }).unwrap();
        lp.advance(10);
        let more = lp.peers[1].commit(m).unwrap().unwrap();
        let more = lp.peers[1].engine.package(&more).unwrap().unwrap();
        osis_base::costs::take();
        lp.deliver(3, &more).unwrap();
        let c = osis_base::costs::take();
        let count = |name: &str| c.iter().filter(|s| s.0 == name).map(|s| s.2).sum::<u64>();
        // nothing held supersedes another write (the invalid part gives none): no held writes
        // are kept, and the join reads no body
        assert_eq!((count("deaths: a body"), count("held writes")), (0, 0), "a join beside an invalid part");
        check(&mut lp, "a join beside an invalid part");
    }

    // notes/engine.md, Derived values. A memo reading a commit's leftover
    // runs again when the record is written, and again when a failed transaction undoes that
    // write.
    #[test]
    fn memos_follow_leftovers_through_writes_and_undo() {
        use crate::engine::Tx;
        use osis_base::memo::Memo;
        use crate::error::Error;
        let mut lp = LocalPeer::new(1, 956, Time(1_700_000_000_000)).unwrap();
        let a = lp.peers[0].engine.tid();
        let x = Ak::new("x:m.0").unwrap();
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, a);
        m.set(t, &x, &Value::Int(1)).unwrap();
        let c = lp.peers[0].commit(m).unwrap().unwrap();
        lp.hold(t);
        let e = &mut lp.peers[0].engine;
        let ai = e.core.ix.commits.get(&c).unwrap().aspect(&t, &x).unwrap();
        let runs = |name: &str| osis_base::costs::take().iter().filter(|s| s.0 == name).map(|s| s.2).sum::<u64>();
        let undo = || Err::<(), _>(Error::Misuse("test: undo"));

        // leaked: `Memo::get_in` finds its memo through the transaction's borrow
        let memo: &'static Memo<u8, String> = Box::leak(Box::new(Memo::new("test record")));
        let left = |tx: &mut Tx<'_>| Memo::get_in(tx, |_| memo, &0, |tx| Ok::<_, Error>(format!("{:?}", super::leftover::get(tx, &t, &x, &c, ai)?.map(|l| l.fragment))));
        let put = |tx: &mut Tx<'_>, f: osis_crdt::Fragment| super::leftover::put(tx, &t, &x, &c, ai, &super::leftover::Leftover { fragment: f, gives: None, taken: Vec::new() });
        e.run(|tx| {
            let f = crate::apply::held_fragment(tx, &c, ai)?.unwrap();
            put(tx, f)
        })
        .unwrap();
        osis_base::costs::take();
        let one = e.run(left).unwrap();
        assert_eq!((e.run(left).unwrap(), runs("test record")), (one.clone(), 1), "asked again");
        e.run(|tx| put(tx, osis_crdt::Fragment::default())).unwrap();
        let two = e.run(left).unwrap();
        assert_ne!(two, one, "a leftover written");
        let r = e.run(|tx| {
            let f = crate::apply::held_fragment(tx, &c, ai)?.unwrap();
            put(tx, f)?;
            assert_eq!(left(tx).unwrap(), one, "written in the transaction");
            undo()
        });
        assert!(r.is_err());
        assert_eq!(e.run(left).unwrap(), two, "the write undone");
    }

    // spec/sync-compaction.md §1 (carriers): a body with live writes needs a carrier, spec/validity.md §2: a
    // write made invalid (its author's removal by an admin that had not received it) counts
    // dead; a re-grant that makes it valid again counts it live again.
    #[test]
    fn delta_live_follows_validity() {
        let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (a, w, x) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid(), lp.peers[2].engine.tid());
        let ak = Ak::new("x:a.0").unwrap();
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, a);
        m.set(t, &ak, &Value::Int(0)).unwrap();
        lp.peers[0].commit(m).unwrap();
        lp.hold(t);
        let write = ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None };
        let admin = ct::Grant { role: Role::Admin, ..write.clone() };
        lp.peers[0].engine.grant(&t, &w, &write).unwrap();
        lp.peers[0].engine.grant(&t, &x, &admin).unwrap();
        lp.sync_all().unwrap();
        lp.advance(60_000);
        let mut m = Mutation::new();
        m.set(t, &ak, &Value::Int(1)).unwrap();
        let c = lp.peers[1].commit(m).unwrap().unwrap();
        lp.sync(1, 0).unwrap();
        assert!(lp.peers[0].engine.delta_live(&c, &t, &ak).unwrap(), "W's write is the value");
        // no addendum of A's would list it
        lp.peers[0].engine.core.addenda_on = false;
        lp.advance(1_000);
        lp.peers[2].engine.lower(&t, &Lowering { holder: w, new: None, retain: None }).unwrap();
        lp.sync(2, 0).unwrap();
        let e = &mut lp.peers[0].engine;
        assert!(!e.delta_live(&c, &t, &ak).unwrap(), "invalid after a removal not listing it: dead");
        assert!(!e.core.ix.commits.get(&c).unwrap().holds(0), "dropped while invalid");
        e.grant(&t, &w, &write).unwrap();
        assert!(e.core.ix.commits.get(&c).unwrap().missing(0), "valid again after the re-grant: missing, fetched");
        lp.sync(1, 0).unwrap();
        assert!(lp.peers[0].engine.delta_live(&c, &t, &ak).unwrap(), "fetched from its author: live");
    }

    // spec/history.md §1 live writes, by dot, and a delta stamp marks many positions: C's snapshot,
    // invalid at C after A's lowering, holds A's write to field 0 (dead here), and of field 1 only
    // C's reset of it (invalid too), so field 1's entry, under the same stamp, is live here at a
    // position the snapshot does not hold.
    #[test]
    fn invalid_snapshot_is_live_by_dot() {
        static TS: osis_schema::StaticSchema = osis_schema::StaticSchema::new("t.osis", "revision 1; aspect k:s.0: struct { a 0: int, m 1: map<string, int> };\n");
        let key: osis_schema::Aspect<Value> = osis_schema::Aspect::new("k:s.0", &TS);
        let ak = Ak::new("k:s.0").unwrap();
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let [a, c] = [0, 1].map(|i| lp.peers[i].engine.tid());
        let (t, _) = lp.peers[0].engine.create_with_admin(&a).unwrap();
        lp.hold(t);
        lp.peers[0].engine.grant(&t, &c, &ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        use osis_crdt::{Op, PathOp, PathSeg};
        let mut m = Mutation::new();
        m.op(t, &key, PathOp { path: vec![PathSeg::Field(0)], op: Op::Set(Value::Int(1)) }).unwrap();
        m.op(t, &key, PathOp { path: vec![PathSeg::Field(1), PathSeg::Key(Value::Str("x".into()))], op: Op::Put(Value::Int(2)) }).unwrap();
        lp.peers[0].commit(m).unwrap().unwrap();
        lp.sync_all().unwrap();
        lp.advance(10);
        let mut m = Mutation::new();
        m.op(t, &key, PathOp { path: vec![PathSeg::Field(1)], op: Op::Replace(Value::Map(Default::default())) }).unwrap();
        lp.peers[1].commit(m).unwrap().unwrap();
        lp.advance(10);
        let snap = lp.peers[1].engine.snapshot(&t, &ak).unwrap().unwrap();
        lp.advance(10);
        let mut m = Mutation::new();
        m.op(t, &key, PathOp { path: vec![PathSeg::Field(0)], op: Op::Set(Value::Int(3)) }).unwrap();
        lp.peers[0].commit(m).unwrap().unwrap();
        lp.peers[0].engine.lower(&t, &Lowering { holder: c, new: None, retain: None }).unwrap();
        lp.sync(0, 1).unwrap();
        let e = &mut lp.peers[1].engine;
        assert_eq!(e.body_valid(&snap, &t, &ak), Some(false), "the snapshot is invalid here");
        assert!(e.delta_live(&snap, &t, &ak).unwrap(), "its stamp is live at field 1");
    }

    // spec/crdt.md §4.6 Un-merge, §4.7: after an expiry and after a purge the state is the join
    // of the held bodies without the gone writes (`apply::check_rebuilt` checks every
    // transaction): it reads the value the gone write replaced, "old", whose body is held (no
    // snapshot covers it: none carries the expiring write that superseded it).
    #[test]
    fn gone_write_reads_what_it_replaced() {
        let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
        let a = lp.peers[0].engine.tid();
        let (reg, other) = (Ak::new("x:a.0").unwrap(), Ak::new("x:b.0").unwrap());
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, a);
        m.set(t, &reg, &Value::Str("old".into())).unwrap();
        lp.peers[0].commit(m).unwrap();
        lp.hold(t);
        lp.advance(10);
        let now = lp.peers[0].engine.wall();
        let mut m = Mutation::new();
        m.set(t, &reg, &Value::Str("brief".into())).unwrap();
        m.expires(t, &reg, Time(now.0 + 1000)).unwrap();
        lp.peers[0].commit(m).unwrap().unwrap();
        lp.advance(2000);
        lp.peers[0].tick().unwrap();
        let e = &mut lp.peers[0].engine;
        assert_eq!(e.get(&t, &reg).unwrap(), Some(Value::Str("old".into())), "expired: what it replaced");
        lp.advance(10);
        let mut m = Mutation::new();
        m.set(t, &reg, &Value::Str("secret".into())).unwrap();
        let c = lp.peers[0].commit(m).unwrap().unwrap();
        lp.advance(10);
        let mut m = Mutation::new();
        m.purge_commit(c, t, reg.clone());
        m.set(t, &other, &Value::Int(1)).unwrap();
        lp.peers[0].commit(m).unwrap().unwrap();
        let e = &mut lp.peers[0].engine;
        assert_eq!(e.get(&t, &reg).unwrap(), Some(Value::Str("old".into())), "purged: what it replaced");
        assert!(e.core.ix.commits.get(&c).unwrap().dropped(0).is_some_and(|d| d.why == DropFor::Other), "the purged part is dropped: nothing of it is left");
    }

    // spec/history.md §6 (own replaces; purge), spec/crdt.md §4.7: a purged whole replace is gone,
    // so no own replace, through a fall (missing: never received) and a rise of its purge
    // (dropped again); `check_index` compares the index with a load from the commit records.
    #[test]
    fn purged_whole_replace_is_no_own_replace_through_a_fall_and_rise() {
        let (mut lp, t, x, w, reg, other) = purger_and_writer();
        lp.advance(10);
        let mut m = Mutation::new();
        m.set(t, &reg, &Value::Str("secret".into())).unwrap();
        let c = lp.peers[2].commit(m).unwrap().unwrap();
        lp.sync_all().unwrap();
        let hold = |lp: &LocalPeer| lp.peers[2].engine.core.ix.commits.get(&c).unwrap().hold_all()[0].clone();
        let own = |lp: &LocalPeer| lp.peers[2].engine.core.ix.own_replaces.get(&(t, reg.clone(), w)).is_some_and(|s| s.iter().any(|x| x.1 == c));
        assert_eq!(hold(&lp), Hold::Body { whole: true });
        // x purges it; the owner removes x before hearing of it, so the purge falls
        lp.advance(10);
        let (p1, ds) = falling_purge(&mut lp, t, c, &reg, &other, x);
        lp.deliver(2, &p1).unwrap();
        assert!(matches!(hold(&lp), Hold::Dropped(d) if d.why == DropFor::Other), "purged");
        assert!(!own(&lp));
        for d in &ds {
            lp.deliver(2, d).unwrap();
        }
        assert_eq!(hold(&lp), Hold::Missing(Missing::Plain), "fallen: never received");
        assert!(!own(&lp));
        // the owner purges it: dropped again, no own replace
        lp.advance(10);
        let mut m = Mutation::new();
        m.purge_commit(c, t, reg.clone());
        m.set(t, &other, &Value::Int(2)).unwrap();
        let p2 = lp.peers[0].commit(m).unwrap().unwrap();
        let p2 = lp.peers[0].engine.package(&p2).unwrap().unwrap();
        lp.deliver(2, &p2).unwrap();
        assert!(matches!(hold(&lp), Hold::Dropped(d) if d.why == DropFor::Other), "purged again");
        assert!(!own(&lp));
        lp.peers[2].engine.check_index();
    }

    /// T of admin A (0) with admin X (1) and writer W (2), `other` set: (lp, T, X, W, reg, other).
    fn purger_and_writer() -> (LocalPeer, osis_base::Tid, osis_base::Tid, osis_base::Tid, Ak, Ak) {
        let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (a, x, w) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid(), lp.peers[2].engine.tid());
        let (reg, other) = (Ak::new("x:a.0").unwrap(), Ak::new("x:b.0").unwrap());
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, a);
        m.set(t, &other, &Value::Int(0)).unwrap();
        lp.peers[0].commit(m).unwrap();
        lp.hold(t);
        let write = ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &x, &ct::Grant { role: Role::Admin, ..write.clone() }).unwrap();
        lp.peers[0].engine.grant(&t, &w, &write).unwrap();
        lp.sync_all().unwrap();
        (lp, t, x, w, reg, other)
    }

    /// X purges part `reg` of `c`; the owner removes X before hearing of it, so the purge falls
    /// where the removal follows it: the purge's package and the removal's.
    fn falling_purge(lp: &mut LocalPeer, t: osis_base::Tid, c: CommitId, reg: &Ak, other: &Ak, x: osis_base::Tid) -> (crate::local_peer::Package, Vec<crate::local_peer::Package>) {
        let mut m = Mutation::new();
        m.purge_commit(c, t, reg.clone());
        m.set(t, other, &Value::Int(1)).unwrap();
        let p1 = lp.peers[1].commit(m).unwrap().unwrap();
        let p1 = lp.peers[1].engine.package(&p1).unwrap().unwrap();
        lp.advance(10);
        let d = lp.peers[0].engine.lower(&t, &Lowering { holder: x, new: None, retain: None }).unwrap();
        let ds: Vec<_> = d.commits.iter().map(|c| lp.peers[0].engine.package(c).unwrap().unwrap()).collect();
        (p1, ds)
    }

    // spec/history.md §6 (own replaces; purge), spec/crdt.md §4.7: a purged own replace is gone,
    // so no cover: a body dropped under it and one other own replace is missing again at the
    // purge, and stays so through its fall, as at a node that holds the same commits and never saw
    // the fall. W writes C0, then whole replaces C2, C3; C0 is dropped as covered; the admin X
    // purges C2; the owner removes X before hearing of it, so the purge falls and C2 is missing.
    #[test]
    fn purged_own_replace_uncovers() {
        let (mut lp, t, x, _, reg, other) = purger_and_writer();
        let cs: Vec<CommitId> = (0..3)
            .map(|v| {
                lp.advance(10);
                let mut m = Mutation::new();
                m.set(t, &reg, &Value::Int(v)).unwrap();
                lp.peers[2].commit(m).unwrap().unwrap()
            })
            .collect();
        let (c0, c2) = (cs[0], cs[1]);
        lp.sync_all().unwrap();
        lp.peers[2].engine.drop_body(&c0, &t, &reg).unwrap();
        let hold = |lp: &LocalPeer, c: &CommitId| lp.peers[2].engine.core.ix.commits.get(c).unwrap().hold_all()[0].clone();
        assert!(matches!(hold(&lp, &c0), Hold::Dropped(_)), "covered by C2, C3");
        lp.advance(10);
        let (p, ds) = falling_purge(&mut lp, t, c2, &reg, &other, x);
        lp.deliver(2, &p).unwrap();
        assert_eq!(hold(&lp, &c0), Hold::Missing(Missing::Plain), "C2 purged is no own replace: C0 is missing again");
        for d in &ds {
            lp.deliver(2, d).unwrap();
        }
        assert_eq!(hold(&lp, &c2), Hold::Missing(Missing::Plain), "fallen: never received");
        assert_eq!(hold(&lp, &c0), Hold::Missing(Missing::Plain), "C0 stays missing: one own replace covers nothing");
        assert_eq!(lp.peers[2].engine.get(&t, &reg).unwrap(), Some(Value::Int(2)));
        lp.peers[2].engine.check_index();
        // the cycle ends: C2 and C0 fetched back, C0 drops again under C2, C3 and stays dropped
        lp.sync_all().unwrap();
        assert!(matches!(hold(&lp, &c2), Hold::Body { whole: true }), "C2 back whole");
        lp.peers[2].engine.drop_body(&c0, &t, &reg).unwrap();
        assert!(matches!(hold(&lp, &c0), Hold::Dropped(_)), "covered by C2, C3 again");
        lp.sync_all().unwrap();
        assert!(matches!(hold(&lp, &c0), Hold::Dropped(_)), "nothing fetches it back");
        assert_eq!(lp.peers[2].engine.get(&t, &reg).unwrap(), Some(Value::Int(2)));
        lp.peers[2].engine.check_index();
    }

    // spec/history.md §1 (A drop stands while its reason does), §11 (Destruction): W writes C;
    // the owner purges C (P); X destroys T; the owner removes X before hearing of it, so the
    // destruction falls. Given P before or after the destruction (C dropped by purge, or with T),
    // once it falls C is gone for P alike: P's drop stands, the destruction's does not.
    #[test]
    fn a_purge_outlasts_a_fallen_destruction_in_either_order() {
        for purge_first in [true, false] {
            let (mut lp, t, x, _, reg, other) = purger_and_writer();
            lp.advance(10);
            let mut m = Mutation::new();
            m.set(t, &reg, &Value::Int(1)).unwrap();
            let c = lp.peers[2].commit(m).unwrap().unwrap();
            lp.sync_all().unwrap();
            lp.advance(10);
            let mut m = Mutation::new();
            m.purge_commit(c, t, reg.clone());
            m.set(t, &other, &Value::Int(1)).unwrap();
            let p = lp.peers[0].commit(m).unwrap().unwrap();
            let p = lp.peers[0].engine.package(&p).unwrap().unwrap();
            lp.advance(10);
            let mut m = Mutation::new();
            let now = lp.peers[1].engine.wall();
            m.set(t, &ct::PURGE, &now).unwrap();
            m.purge(osis_commit::PurgeItem::Aspect { tid: t, ak: ct::CREATED.name() });
            let k = lp.peers[1].commit(m).unwrap().unwrap();
            let k = lp.peers[1].engine.package(&k).unwrap().unwrap();
            lp.advance(10);
            let d = lp.peers[0].engine.lower(&t, &Lowering { holder: x, new: None, retain: None }).unwrap();
            let ds: Vec<_> = d.commits.iter().map(|c| lp.peers[0].engine.package(c).unwrap().unwrap()).collect();
            let hold = |lp: &LocalPeer| lp.peers[2].engine.core.ix.commits.get(&c).unwrap().hold_all()[0].clone();
            for pk in if purge_first { [&p, &k] } else { [&k, &p] } {
                lp.deliver_any(2, pk).unwrap();
            }
            assert!(lp.peers[2].engine.core.destroyed(&t), "purge first {purge_first}: destroyed");
            for d in &ds {
                lp.deliver_any(2, d).unwrap();
            }
            let e = &mut lp.peers[2].engine;
            assert!(!e.core.destroyed(&t), "purge first {purge_first}: the destruction fell");
            assert!(matches!(hold(&lp), Hold::Dropped(d) if d.why == DropFor::Other), "purge first {purge_first}: {:?}", hold(&lp));
            let e = &mut lp.peers[2].engine;
            assert!(super::is_gone(&e.core, &c, 0) && e.get(&t, &reg).unwrap().is_none(), "purge first {purge_first}: gone for P");
            e.check_index();
        }
    }

    // spec/history.md §5 Covered (a cover held as its leftover carries what dropped under it no
    // more): W writes "e" (C), then "f" (B) replacing it; A snapshots (S, carrying B's write) and
    // drops C under S; X's purge of B strips S, so C counts missing and comes back from X, which
    // kept it: A reads "e" as X does, as a node given the purge before the drop would.
    #[test]
    fn a_stripped_cover_gives_back_what_dropped_under_it() {
        let (mut lp, t, _, _, reg, other) = purger_and_writer();
        let set = |lp: &mut LocalPeer, v: &str| {
            lp.advance(10);
            let mut m = Mutation::new();
            m.set(t, &reg, &Value::Str(v.into())).unwrap();
            lp.peers[2].commit(m).unwrap().unwrap()
        };
        let c = set(&mut lp, "e");
        let b = set(&mut lp, "f");
        lp.sync_all().unwrap();
        lp.advance(10);
        let s = lp.peers[0].engine.snapshot(&t, &reg).unwrap().expect("a snapshot");
        lp.peers[0].engine.drop_body(&c, &t, &reg).unwrap();
        let hold = |lp: &LocalPeer| lp.peers[0].engine.core.ix.commits.get(&c).unwrap().hold_all()[0].clone();
        assert!(matches!(hold(&lp), Hold::Dropped(d) if d.covered_by.contains(&s)), "C dropped under S");
        lp.advance(10);
        let mut m = Mutation::new();
        m.purge_commit(b, t, reg.clone());
        m.set(t, &other, &Value::Int(1)).unwrap();
        let p = lp.peers[1].commit(m).unwrap().unwrap();
        assert_eq!(lp.peers[1].engine.get(&t, &reg).unwrap(), Some(Value::Str("e".into())), "X kept C");
        let p = lp.peers[1].engine.package(&p).unwrap().unwrap();
        lp.deliver(0, &p).unwrap();
        assert!(lp.peers[0].engine.core.ix.commits.get(&s).unwrap().stripped(0), "S held as its leftover");
        assert!(matches!(hold(&lp), Hold::Missing(_)), "S carries C no more: missing, asked for");
        lp.peers[0].engine.check_index();
        lp.sync_all().unwrap();
        assert!(matches!(hold(&lp), Hold::Body { .. }), "C back from X");
        assert_eq!(lp.peers[0].engine.get(&t, &reg).unwrap(), Some(Value::Str("e".into())), "A reads as X");
    }

    // spec/history.md §1 (A drop stands while its reason does), §9: as
    // `a_stripped_cover_gives_back_what_dropped_under_it`, but C expires, and has expired by the
    // time S is stripped: C stays dropped for its expiry, never asked for.
    #[test]
    fn a_stripped_cover_gives_back_nothing_expired() {
        let (mut lp, t, _, _, reg, other) = purger_and_writer();
        let exp = lp.peers[2].engine.wall().0 + 1_000;
        let set = |lp: &mut LocalPeer, v: &str, expires: bool| {
            lp.advance(10);
            let mut m = Mutation::new();
            m.set(t, &reg, &Value::Str(v.into())).unwrap();
            if expires {
                m.expires(t, &reg, Time(exp)).unwrap();
            }
            lp.peers[2].commit(m).unwrap().unwrap()
        };
        let c = set(&mut lp, "e", true);
        let b = set(&mut lp, "f", false);
        lp.sync_all().unwrap();
        lp.advance(10);
        let s = lp.peers[0].engine.snapshot(&t, &reg).unwrap().expect("a snapshot");
        lp.peers[0].engine.drop_body(&c, &t, &reg).unwrap();
        let hold = |lp: &LocalPeer| lp.peers[0].engine.core.ix.commits.get(&c).unwrap().hold_all()[0].clone();
        assert!(matches!(hold(&lp), Hold::Dropped(d) if d.covered_by.contains(&s)), "C dropped under S: {:?}", hold(&lp));
        lp.advance(2_000);
        let mut m = Mutation::new();
        m.purge_commit(b, t, reg.clone());
        m.set(t, &other, &Value::Int(1)).unwrap();
        let p = lp.peers[1].commit(m).unwrap().unwrap();
        let p = lp.peers[1].engine.package(&p).unwrap().unwrap();
        lp.deliver(0, &p).unwrap();
        assert!(lp.peers[0].engine.core.ix.commits.get(&s).unwrap().stripped(0), "S held as its leftover");
        assert!(matches!(hold(&lp), Hold::Dropped(d) if d.why == DropFor::Other), "C dropped for its expiry, not asked for: {:?}", hold(&lp));
        lp.peers[0].engine.check_index();
    }

    // spec/sync-judgement.md §4 (Asked by ID: until a complete pass ends without it),
    // spec/history.md §12 Forgetting: C, missing again once its cover is stripped, is asked for;
    // a complete pass of its unit begun after that ends with no answer, so C is asked no more and,
    // holding nothing else, is forgotten as never received. A pass begun before the ask ends
    // nothing. Fails with the ask never ending (C kept missing for good).
    #[test]
    fn a_missing_part_no_one_answers_within_a_pass_is_forgotten() {
        let (mut lp, t, _, _, reg, other) = purger_and_writer();
        let set = |lp: &mut LocalPeer, v: &str| {
            lp.advance(10);
            let mut m = Mutation::new();
            m.set(t, &reg, &Value::Str(v.into())).unwrap();
            lp.peers[2].commit(m).unwrap().unwrap()
        };
        let c = set(&mut lp, "e");
        let b = set(&mut lp, "f");
        lp.sync_all().unwrap();
        lp.advance(10);
        lp.peers[0].engine.snapshot(&t, &reg).unwrap().expect("a snapshot");
        lp.peers[0].engine.drop_body(&c, &t, &reg).unwrap();
        let early = lp.peers[0].engine.begin_pass();
        let mut m = Mutation::new();
        m.purge_commit(b, t, reg.clone());
        m.set(t, &other, &Value::Int(1)).unwrap();
        lp.peers[0].commit(m).unwrap().unwrap();
        let e = &mut lp.peers[0].engine;
        assert!(e.core.ix.commits.get(&c).unwrap().missing(0), "missing again");
        let s = crate::sync::Unit::thing(t);
        e.note_complete_pass(&s, early).unwrap();
        assert!(!crate::sync::missing::unanswered(&e.core, &c), "a pass begun before the ask ends nothing");
        assert!(!e.forgettable(&c).unwrap());
        let began = e.begin_pass();
        e.note_complete_pass(&s, began).unwrap();
        assert!(crate::sync::missing::unanswered(&e.core, &c), "no answer within the pass");
        assert!(e.forgettable(&c).unwrap(), "holding nothing else, forgotten as never received");
    }

    // spec/history.md §5 Covered, §1, §8: a drop stands while a reason does. As
    // `a_stripped_cover_gives_back_what_dropped_under_it`, but X purged C too, and A holds that
    // purge: once S is stripped C stays dropped for the purge, never asked for, and syncing W
    // (which has neither purge) brings nothing back: A reads nothing.
    #[test]
    fn a_stripped_cover_gives_back_nothing_a_standing_purge_names() {
        let (mut lp, t, _, _, reg, other) = purger_and_writer();
        let set = |lp: &mut LocalPeer, v: &str| {
            lp.advance(10);
            let mut m = Mutation::new();
            m.set(t, &reg, &Value::Str(v.into())).unwrap();
            lp.peers[2].commit(m).unwrap().unwrap()
        };
        let c = set(&mut lp, "e");
        let b = set(&mut lp, "f");
        lp.sync_all().unwrap();
        lp.advance(10);
        lp.peers[0].engine.snapshot(&t, &reg).unwrap().expect("a snapshot");
        lp.peers[0].engine.drop_body(&c, &t, &reg).unwrap();
        for (i, x) in [c, b].into_iter().enumerate() {
            lp.advance(10);
            let mut m = Mutation::new();
            m.purge_commit(x, t, reg.clone());
            m.set(t, &other, &Value::Int(i as i64 + 1)).unwrap();
            let p = lp.peers[1].commit(m).unwrap().unwrap();
            let p = lp.peers[1].engine.package(&p).unwrap().unwrap();
            lp.deliver(0, &p).unwrap();
        }
        let hold = |lp: &LocalPeer| lp.peers[0].engine.core.ix.commits.get(&c).unwrap().hold_all()[0].clone();
        assert!(matches!(hold(&lp), Hold::Dropped(d) if d.why == DropFor::Other), "S stripped: C dropped for the purge, not asked for: {:?}", hold(&lp));
        assert_eq!(lp.peers[2].engine.get(&t, &reg).unwrap(), Some(Value::Str("f".into())), "W has neither purge");
        lp.sync(2, 0).unwrap();
        assert_eq!(lp.peers[0].engine.get(&t, &reg).unwrap(), None, "C stays purged at A");
        let e = &mut lp.peers[0].engine;
        assert!(e.core.ix.commits.get(&c).is_none_or(|m| !matches!(m.hold_all()[0], Hold::Body { .. })), "C's body not held");
        e.check_index();
    }

    // spec/sync-judgement.md §4 (Asked by ID: from when a part of it comes to count so): C
    // writes two aspects, both dropped under snapshots. Its first part goes missing (its cover
    // stripped) and is unanswered through a pass; its second goes missing later: asked for anew,
    // through a pass of its own, before C may be forgotten; the end outlasts a restart. Fails with the ask kept ended (C forgotten at once, its second part never asked for).
    #[test]
    fn a_part_missing_after_its_commit_went_unanswered_is_asked_for() {
        let (mut lp, t, _, _, reg, other) = purger_and_writer();
        let third = Ak::new("x:c.0").unwrap();
        let set = |lp: &mut LocalPeer, v: &str, both: bool| {
            lp.advance(10);
            let mut m = Mutation::new();
            m.set(t, &reg, &Value::Str(v.into())).unwrap();
            if both {
                m.set(t, &third, &Value::Str(v.into())).unwrap();
            }
            lp.peers[2].commit(m).unwrap().unwrap()
        };
        let c = set(&mut lp, "e", true);
        let b1 = set(&mut lp, "f", false);
        lp.advance(10);
        let mut m = Mutation::new();
        m.set(t, &third, &Value::Str("f".into())).unwrap();
        let b2 = lp.peers[2].commit(m).unwrap().unwrap();
        lp.sync_all().unwrap();
        lp.advance(10);
        for ak in [&reg, &third] {
            lp.peers[0].engine.snapshot(&t, ak).unwrap().expect("a snapshot");
            lp.peers[0].engine.drop_body(&c, &t, ak).unwrap();
        }
        let purge = |lp: &mut LocalPeer, x: CommitId, ak: &Ak, v: i64| {
            lp.advance(10);
            let mut m = Mutation::new();
            m.purge_commit(x, t, ak.clone());
            m.set(t, &other, &Value::Int(v)).unwrap();
            lp.peers[0].commit(m).unwrap().unwrap();
        };
        let s = crate::sync::Unit::thing(t);
        let pass = |lp: &mut LocalPeer| {
            let e = &mut lp.peers[0].engine;
            let began = e.begin_pass();
            e.note_complete_pass(&s, began).unwrap();
        };
        purge(&mut lp, b1, &reg, 1);
        pass(&mut lp);
        assert!(crate::sync::missing::unanswered(&lp.peers[0].engine.core, &c), "the first part unanswered");
        purge(&mut lp, b2, &third, 2);
        let e = &mut lp.peers[0].engine;
        let ai = e.core.ix.commits.get(&c).unwrap().aspect(&t, &third).unwrap();
        assert!(e.core.ix.commits.get(&c).unwrap().missing(ai), "the second part missing");
        assert!(!crate::sync::missing::unanswered(&e.core, &c), "asked for anew");
        assert!(!e.forgettable(&c).unwrap());
        pass(&mut lp);
        assert!(lp.peers[0].engine.forgettable(&c).unwrap(), "unanswered through a pass of its own");
        lp.peers[0].restart(1).unwrap();
        assert!(crate::sync::missing::unanswered(&lp.peers[0].engine.core, &c), "a quiet start asks nothing again");
    }

    // spec/history.md §1 Bodies and deaths (a write of a delta invalid here supersedes nothing):
    // reader R holds A's C1 on a register kept an hour after replaced and W's C2 replacing it;
    // A's removal of W, written before C2, reaches R last: C2 turns invalid and C1's date moves
    // back to none (live again), its row with it.
    #[test]
    fn a_superseder_judged_invalid_later_moves_its_victims_date_back() {
        let reg = Ak::new("x:a.0").unwrap();
        let (mut lp, t) = admin_writer_reader(Some(ct::RetentionSetting::of(reg.clone(), osis_schema::History::Keep { until: None, after: Some(3_600_000) })));
        let w = lp.peers[1].engine.tid();
        let set = |lp: &mut LocalPeer, p: usize, v: i64| {
            lp.advance(10);
            let mut m = Mutation::new();
            m.set(t, &reg, &Value::Int(v)).unwrap();
            lp.peers[p].commit(m).unwrap().unwrap()
        };
        let c1 = set(&mut lp, 0, 1);
        lp.sync_all().unwrap();
        lp.advance(10);
        let d = lp.peers[0].engine.lower(&t, &Lowering { holder: w, new: None, retain: None }).unwrap();
        let ds: Vec<_> = d.commits.iter().map(|c| lp.peers[0].engine.package(c).unwrap().unwrap()).collect();
        let c2 = set(&mut lp, 1, 2);
        let c2p = lp.peers[1].engine.package(&c2).unwrap().unwrap();
        lp.deliver(2, &c2p).unwrap();
        let e = &mut lp.peers[2].engine;
        let at = e.header(&c2).unwrap().ts;
        assert_eq!(e.replaced_at(&c1, &t, &reg).unwrap(), Some(at), "C2 replaced C1");
        assert_eq!(e.core.ix.dated.get(&(c1, t, reg.clone())), Some(&at), "its row");
        for d in &ds {
            lp.deliver(2, d).unwrap();
        }
        let e = &mut lp.peers[2].engine;
        assert!(!e.core.ix.commits.get(&c2).unwrap().valid_at(0), "C2 fell with W's removal");
        assert_eq!(e.get(&t, &reg).unwrap(), Some(Value::Int(1)));
        assert_eq!(e.replaced_at(&c1, &t, &reg).unwrap(), None, "C1 live again");
        assert_eq!(e.core.ix.dated.get(&(c1, t, reg.clone())), None, "its row gone");
    }

    // spec/history.md §3 (The setting: only held valid settings make the timeline), notes/verdicts-design.md
    // (history cursors): reader R holds admin W's setting keeping a register's history and A's
    // body C1 replaced by writer V's under it, so the register is dated (a cursor, C1's row in
    // history); A's removal of W, written before the setting, reaches R last: the setting turns
    // invalid, the register undated, its row and cursor go and C1 is told leaving history.
    #[test]
    fn an_aspect_turning_undated_loses_its_rows_and_cursor() {
        let reg = Ak::new("x:a.0").unwrap();
        let mut lp = LocalPeer::fresh(4, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let [a, w, v, r] = [0, 1, 2, 3].map(|i| lp.peers[i].engine.tid());
        let (t, _) = lp.peers[0].engine.create_with_admin(&a).unwrap();
        lp.hold(t);
        for (who, role) in [(w, Role::Admin), (v, Role::Write), (r, Role::Read)] {
            lp.peers[0].engine.grant(&t, &who, &ct::Grant { role, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        }
        let set = |lp: &mut LocalPeer, p: usize, val: i64| {
            lp.advance(10);
            let mut m = Mutation::new();
            m.set(t, &reg, &Value::Int(val)).unwrap();
            lp.peers[p].commit(m).unwrap().unwrap()
        };
        let c1 = set(&mut lp, 0, 1);
        lp.sync_all().unwrap();
        lp.advance(10);
        let d = lp.peers[0].engine.lower(&t, &Lowering { holder: w, new: None, retain: None }).unwrap();
        let ds: Vec<_> = d.commits.iter().map(|c| lp.peers[0].engine.package(c).unwrap().unwrap()).collect();
        lp.advance(10);
        let mut m = Mutation::new();
        m.set(t, &ct::RETENTION, &ct::RetentionSetting::of(reg.clone(), osis_schema::History::Keep { until: None, after: Some(3_600_000) })).unwrap();
        let s = lp.peers[1].commit(m).unwrap().unwrap();
        let sp = lp.peers[1].engine.package(&s).unwrap().unwrap();
        lp.deliver(3, &sp).unwrap();
        lp.deliver(2, &sp).unwrap();
        let c2 = set(&mut lp, 2, 2);
        let c2p = lp.peers[2].engine.package(&c2).unwrap().unwrap();
        lp.deliver(3, &c2p).unwrap();
        let k = (t, reg.clone());
        let e = &mut lp.peers[3].engine;
        assert_eq!(e.core.ix.leave_from.get(&k), Some(&None), "dated: a cursor, nothing out");
        assert!(e.core.ix.dated.contains_key(&(c1, t, reg.clone())), "C1 replaced: its row");
        e.listen_commits(std::sync::Arc::new(move |y: &osis_base::Tid| *y == t));
        lp.peers[3].drain_events();
        for d in &ds {
            lp.deliver(3, d).unwrap();
        }
        let told = lp.peers[3].drain_events().into_iter().any(|e| matches!(e, crate::Event::Commits(ch) if ch.iter().any(|c| c.id == c1)));
        let e = &mut lp.peers[3].engine;
        assert!(!e.core.ix.commits.get(&s).unwrap().valid_at(0), "the setting fell with W's removal");
        assert_eq!(e.core.ix.leave_from.get(&k), None, "undated: no cursor");
        assert!(e.core.ix.leaving.get(&k).is_none_or(|s| s.is_empty()) && !e.core.ix.dated.contains_key(&(c1, t, reg.clone())), "no row");
        assert!(told, "C1 told leaving history");
        e.check_index();
    }

    // spec/validity.md §2.6, spec/history.md §12 Forgetting: a coverer forgotten while a body
    // dropped under it is still known (its entries not deleted yet) leaves that body under the
    // covers it dropped under: a snapshot falling invalid later uncovers nothing a held valid one
    // still carries. Reader R drops W's C under A's S1, S1 under A's S2, forgets S1; W's
    // snapshot falls invalid at R (A removed W not having heard of it): C stays dropped,
    // nothing is fetched.
    #[test]
    fn forgotten_coverer_keeps_its_covers() {
        let reg = Ak::new("x:a.0").unwrap();
        let (mut lp, t) = admin_writer_reader(None);
        lp.sync_all().unwrap();
        let w = lp.peers[1].engine.tid();
        let set = |lp: &mut LocalPeer, p: usize, v: i64| {
            lp.advance(10);
            let mut m = Mutation::new();
            m.set(t, &reg, &Value::Int(v)).unwrap();
            lp.peers[p].commit(m).unwrap().unwrap()
        };
        let c = set(&mut lp, 1, 1);
        lp.sync_all().unwrap();
        lp.advance(10);
        let s1 = lp.peers[0].engine.snapshot(&t, &reg).unwrap().unwrap();
        lp.sync_all().unwrap();
        lp.peers[2].engine.drop_body(&c, &t, &reg).unwrap();
        set(&mut lp, 0, 2);
        lp.advance(10);
        lp.peers[0].engine.snapshot(&t, &reg).unwrap().unwrap();
        lp.sync_all().unwrap();
        let e = &mut lp.peers[2].engine;
        e.drop_body(&s1, &t, &reg).unwrap();
        assert!(e.forgettable(&s1).unwrap());
        e.forget_commits(&[s1]).unwrap();
        // what S1 dropped under is kept: the same after a restart
        lp.peers[2].restart(0).unwrap();
        lp.peers[2].engine.check_index();
        lp.advance(10);
        let sw = lp.peers[1].engine.snapshot(&t, &reg).unwrap().unwrap();
        let sw = lp.peers[1].engine.package(&sw).unwrap().unwrap();
        lp.advance(10);
        let d = lp.peers[0].engine.lower(&t, &Lowering { holder: w, new: None, retain: None }).unwrap();
        let ds: Vec<_> = d.commits.iter().map(|c| lp.peers[0].engine.package(c).unwrap().unwrap()).collect();
        lp.deliver(2, &sw).unwrap();
        for d in &ds {
            lp.deliver(2, d).unwrap();
        }
        let e = &mut lp.peers[2].engine;
        assert!(!e.core.ix.commits.get(&sw.id).unwrap().valid_at(0), "W's snapshot fell");
        assert!(matches!(e.core.ix.commits.get(&c).unwrap().hold_all()[0], Hold::Dropped(_)), "S2 carries C");
        assert_eq!(e.get(&t, &reg).unwrap(), Some(Value::Int(2)));
        e.check_index();
    }

    // spec/history.md §12 (Forgetting), notes/verdicts-design.md (names, forgotten marks): with n
    // aspects each holding a forgotten commit's name and mark, an edit and a snapshot of one aspect
    // judge that aspect's verdicts alone, at 4 and 40 aspects.
    #[test]
    fn forgotten_names_and_marks_are_judged_per_aspect() {
        let work = |n: usize| {
            let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
            let me = lp.peers[0].engine.tid();
            let aks: Vec<Ak> = (0..n).map(|i| Ak::new(format!("x:a{i}.0")).unwrap()).collect();
            let mut m = Mutation::new();
            let t = lp.peers[0].engine.new_thing(&mut m, me);
            lp.peers[0].commit(m).unwrap();
            for a in &aks {
                lp.advance(10);
                let e = &mut lp.peers[0].engine;
                let mut m = Mutation::new();
                m.set(t, a, &Value::Int(1)).unwrap();
                let c = e.commit(m).unwrap().unwrap();
                e.snapshot(&t, a).unwrap().unwrap();
                e.drop_body(&c, &t, a).unwrap();
                e.forget_commits(&[c]).unwrap();
            }
            assert_eq!(lp.peers[0].engine.core.ix.forgotten_names.entries().len(), n, "a name per aspect");
            lp.advance(10);
            osis_base::costs::take();
            let e = &mut lp.peers[0].engine;
            let mut m = Mutation::new();
            m.set(t, &aks[0], &Value::Int(2)).unwrap();
            e.commit(m).unwrap();
            e.snapshot(&t, &aks[0]).unwrap().unwrap();
            let costs = osis_base::costs::take();
            let n = |k: &str| costs.iter().filter(|x| x.0 == k).map(|x| x.2).sum::<u64>();
            (n("names: judged"), n("forgotten: judged"))
        };
        let ((n4, f4), (n40, f40)) = (work(4), work(40));
        assert!(n4 > 0 && n40 == n4, "names judged: {n4} of 4 aspects, {n40} of 40");
        assert!(f40 == f4, "forgotten marks judged: {f4} of 4 aspects, {f40} of 40");
    }

    // spec/validity.md §2.6, scale: a body dropped under a snapshot that drops under the next
    // and is forgotten, n times over, is carried by the newest alone: each forget writes one row of
    // kept covers (`retention::handed`: the first S's, then that row spliced past each next),
    // O(1) whatever is dropped under it, its verdict judged once, and the chain reaches the
    // newest, at n and 10n.
    #[test]
    fn forgotten_coverers_keep_the_chain_short() {
        let work = |n: i64| {
            let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
            let e = &mut lp.peers[0].engine;
            let me = e.tid();
            let reg = Ak::new("x:a.0").unwrap();
            let mut m = Mutation::new();
            let t = e.new_thing(&mut m, me);
            m.set(t, &reg, &Value::Int(0)).unwrap();
            let c = e.commit(m).unwrap().unwrap();
            let mut last: Option<CommitId> = None;
            osis_base::costs::take();
            for v in 1..=n {
                lp.advance(10);
                let e = &mut lp.peers[0].engine;
                let mut m = Mutation::new();
                m.set(t, &reg, &Value::Int(v)).unwrap();
                e.commit(m).unwrap();
                let s = e.snapshot(&t, &reg).unwrap().unwrap();
                match last {
                    None => e.drop_body(&c, &t, &reg).unwrap(),
                    Some(p) => {
                        e.drop_body(&p, &t, &reg).unwrap();
                        e.forget_commits(&[p]).unwrap();
                    }
                }
                last = Some(s);
            }
            let costs = osis_base::costs::take();
            let handed = costs.iter().find(|x| x.0 == "forget: covers kept").map_or(0, |x| x.2);
            let judged = costs.iter().find(|x| x.0 == "handed: judged").map_or(0, |x| x.2);
            let e = &mut lp.peers[0].engine;
            assert_eq!(e.coverers_of(&c, &t, &reg), vec![last.unwrap()], "the newest alone");
            e.check_index();
            (handed, judged)
        };
        let ((h4, j4), (h40, j40)) = (work(4), work(40));
        assert_eq!((h4, h40), (3, 39), "one row written per forget");
        assert_eq!((j4, j40), (1, 1), "one entry (the first S's), judged as it came: its rewrites move nothing it reads");
    }

    // spec/validity.md §2.6: a forgotten coverer held again decides its covers by its meta: its
    // kept covers go (`retention::handed`, the verdict reads whether it is held). C drops under
    // S1, S1 under S2, S1 forgotten while C names it; S1 arrives again (fails with an entry kept
    // while held).
    #[test]
    fn a_forgotten_coverer_held_again_keeps_no_covers() {
        let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
        let reg = Ak::new("x:a.0").unwrap();
        let e = &mut lp.peers[0].engine;
        let me = e.tid();
        let mut m = Mutation::new();
        let t = e.new_thing(&mut m, me);
        e.commit(m).unwrap();
        let step = |lp: &mut LocalPeer, v: i64| {
            lp.advance(10);
            let e = &mut lp.peers[0].engine;
            let mut m = Mutation::new();
            m.set(t, &reg, &Value::Int(v)).unwrap();
            let c = e.commit(m).unwrap().unwrap();
            (c, e.snapshot(&t, &reg).unwrap().unwrap())
        };
        let (c, s1) = step(&mut lp, 1);
        let s1_copy = lp.peers[0].engine.package(&s1).unwrap().unwrap();
        lp.peers[0].engine.drop_body(&c, &t, &reg).unwrap();
        let (_, _s2) = step(&mut lp, 2);
        let e = &mut lp.peers[0].engine;
        e.drop_body(&s1, &t, &reg).unwrap();
        e.forget_commits(&[s1]).unwrap();
        assert_eq!(e.core.ix.handed.keys().copied().collect::<Vec<_>>(), vec![s1], "C names S1");
        // fetched again from a peer still showing it (as once S2 falls)
        lp.deliver_any(0, &s1_copy).unwrap();
        let e = &mut lp.peers[0].engine;
        assert!(e.core.ix.commits.contains_key(&s1), "S1 held again");
        assert!(e.core.ix.handed.is_empty(), "its meta decides its covers");
        e.check_index();
    }

    // spec/validity.md §2.6: a forgotten coverer keeps its covers only while a held part names
    // it, and one no held part names is spliced out of the chain. C drops under S1, D under S2,
    // S1 under S2 and S2 under S3, each forgotten: C names S1 and D names S2, so both keep their
    // covers. D forgotten: S2 goes and S1 names S3, so C is still carried by S3. C forgotten:
    // nothing is kept, before and after a restart.
    #[test]
    fn a_forgotten_coverers_covers_go_with_what_names_it() {
        let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
        let reg = Ak::new("x:a.0").unwrap();
        let e = &mut lp.peers[0].engine;
        let me = e.tid();
        let mut m = Mutation::new();
        let t = e.new_thing(&mut m, me);
        e.commit(m).unwrap();
        let step = |lp: &mut LocalPeer, v: i64| {
            lp.advance(10);
            let e = &mut lp.peers[0].engine;
            let mut m = Mutation::new();
            m.set(t, &reg, &Value::Int(v)).unwrap();
            let c = e.commit(m).unwrap().unwrap();
            (c, e.snapshot(&t, &reg).unwrap().unwrap())
        };
        let (c, s1) = step(&mut lp, 1);
        lp.peers[0].engine.drop_body(&c, &t, &reg).unwrap();
        let (d, s2) = step(&mut lp, 2);
        let e = &mut lp.peers[0].engine;
        e.drop_body(&d, &t, &reg).unwrap();
        e.drop_body(&s1, &t, &reg).unwrap();
        e.forget_commits(&[s1]).unwrap();
        let (x, s3) = step(&mut lp, 3);
        let e = &mut lp.peers[0].engine;
        e.drop_body(&x, &t, &reg).unwrap();
        e.forget_commits(&[x]).unwrap();
        e.drop_body(&s2, &t, &reg).unwrap();
        e.forget_commits(&[s2]).unwrap();
        assert_eq!(e.core.ix.handed.keys().copied().collect::<Vec<_>>(), { let mut v = vec![s1, s2]; v.sort(); v }, "C names S1, D names S2");
        assert!(e.forgettable(&d).unwrap());
        e.forget_commits(&[d]).unwrap();
        assert_eq!(e.core.ix.handed.keys().copied().collect::<Vec<_>>(), vec![s1], "S2 spliced out");
        assert_eq!(e.coverers_of(&c, &t, &reg), vec![s3], "C carried by S3");
        e.check_index();
        e.forget_commits(&[c]).unwrap();
        assert!(e.core.ix.handed.is_empty(), "nothing names S1");
        e.check_index();
        lp.peers[0].restart(0).unwrap();
        assert!(lp.peers[0].engine.core.ix.handed.is_empty(), "nor after a restart");
    }

    // spec/history.md §12 (Forgetting: parts dropped for a purge request, not past its `expires`):
    // whether a purged commit is forgettable is read on the memo clock, with a wake at its expiry
    // for a follower, so a follower is due then with nothing else moving.
    #[test]
    fn a_purged_commit_wakes_its_reader_at_its_expiry() {
        let mut lp = LocalPeer::new(1, 955, Time(1_700_000_000_000)).unwrap();
        let a = lp.peers[0].engine.tid();
        let x = Ak::new("x:m.0").unwrap();
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, a);
        lp.peers[0].commit(m).unwrap();
        lp.hold(t);
        lp.advance(10);
        let expires = lp.peers[0].engine.wall().0 + 100_000;
        let mut m = Mutation::new();
        m.set(t, &x, &Value::Int(1)).unwrap();
        m.expires_all(Time(expires));
        let w = lp.peers[0].commit(m).unwrap().unwrap();
        lp.advance(10);
        let mut m = Mutation::new();
        m.purge_commit(w, t, x.clone());
        m.set(t, &x, &Value::Int(2)).unwrap();
        lp.peers[0].commit(m).unwrap();
        let e = &mut lp.peers[0].engine;
        let mut fx: osis_base::memo::Effects<u8, bool> = osis_base::memo::Effects::new("test follower");
        fx.want(1);
        fx.due();
        assert_eq!(fx.settle(&1, || e.kept_purged(&w)), Some((None, true)), "kept only for its purged part");
        assert_eq!(e.core.time.next_wake(), Some(expires), "a wake at its expiry");
    }

    // spec/history.md §12 (Forgetting: only where forgetting changes no read), spec/crdt.md §4.7:
    // a purged write has no effect on the read, so its commit, kept only for its purged part, may
    // be forgotten at once, the read unchanged: the write it replaced.
    #[test]
    fn a_purged_commit_goes_at_once() {
        let mut lp = LocalPeer::new(1, 956, Time(1_700_000_000_000)).unwrap();
        let a = lp.peers[0].engine.tid();
        let x = Ak::new("x:m.0").unwrap();
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, a);
        lp.peers[0].commit(m).unwrap();
        lp.hold(t);
        let set = |lp: &mut LocalPeer, v: i64, purge: Option<CommitId>| {
            lp.advance(10);
            let mut m = Mutation::new();
            if let Some(c) = purge {
                m.purge_commit(c, t, x.clone());
                m.set(t, &Ak::new("x:n.0").unwrap(), &Value::Int(v)).unwrap();
            } else {
                m.set(t, &x, &Value::Int(v)).unwrap();
            }
            lp.peers[0].commit(m).unwrap().unwrap()
        };
        let one = set(&mut lp, 1, None);
        let two = set(&mut lp, 2, None);
        set(&mut lp, 0, Some(two));
        let e = &mut lp.peers[0].engine;
        let before = e.get(&t, &x).unwrap();
        assert!(e.kept_purged(&two));
        assert!(e.forgettable(&two).unwrap(), "its writes read nothing");
        e.forget_commits(&[two]).unwrap();
        assert_eq!(e.get(&t, &x).unwrap(), before, "read unchanged");
        assert_eq!(before, Some(Value::Int(1)), "the write it replaced");
        assert!(!e.forgettable(&one).unwrap(), "the replaced write reads again: kept");
    }

    /// Peer 0 makes things `t` and `u` and grants peer 1's account write on `t` and admin on `u`,
    /// synced; then lowers it to read on `t` without telling peer 1.
    fn lowered_writer() -> (LocalPeer, osis_base::Tid, osis_base::Tid, osis_base::Tid) {
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let a = lp.peers[0].engine.tid();
        let r = lp.peers[1].engine.tid();
        let (t, _) = lp.peers[0].engine.create_with_admin(&a).unwrap();
        lp.hold(t);
        let (u, _) = lp.peers[0].engine.create_with_admin(&a).unwrap();
        lp.hold(u);
        let grant = |role| ct::Grant { role, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &r, &grant(Role::Write)).unwrap();
        lp.peers[0].engine.grant(&u, &r, &grant(Role::Admin)).unwrap();
        lp.sync_all().unwrap();
        lp.advance(10);
        lp.peers[0].engine.lower(&t, &Lowering { holder: r, new: Some(grant(Role::Read)), retain: None }).unwrap();
        lp.advance(10);
        (lp, t, u, r)
    }

    /// Peer 1 commits `m` and peer 0 receives it: its ID.
    fn from_1(lp: &mut LocalPeer, m: Mutation) -> CommitId {
        lp.advance(10);
        let c = lp.peers[1].commit(m).unwrap().unwrap();
        let pk = lp.peers[1].engine.package(&c).unwrap().unwrap();
        lp.deliver(0, &pk).unwrap();
        c
    }

    // spec/history.md §12 (Forgetting: a commit judged invalid, every part dropped as invalid, goes
    // once no entry of it is known), spec/history.md §10 (Invalid deltas: valid again, it is
    // received again from any holder): a lowered writer's write is forgettable at the remover,
    // forgetting it changes no read, survives a restart, and a copy arriving again is dropped and
    // forgettable again; after a re-grant the copy is held and read.
    #[test]
    fn a_commit_judged_invalid_is_forgettable_and_comes_back_valid() {
        let (mut lp, t, _, r) = lowered_writer();
        let x = Ak::new("x:m.0").unwrap();
        let mut m = Mutation::new();
        m.set(t, &x, &Value::Int(1)).unwrap();
        let c = from_1(&mut lp, m.clone());
        let e = &mut lp.peers[0].engine;
        assert!(e.kept_invalid(&c) && e.forgettable(&c).unwrap(), "dropped as invalid: forgettable");
        let before = e.state_bytes(&t, &x).unwrap();
        e.forget_commits(&[c]).unwrap();
        assert!(!e.holds_commit(&c));
        assert_eq!(e.state_bytes(&t, &x).unwrap(), before, "no read changed");
        e.check_index();
        lp.peers[0].restart(7).unwrap();
        assert!(!lp.peers[0].engine.holds_commit(&c), "forgotten across a restart");
        let pk = lp.peers[1].engine.package(&c).unwrap().unwrap();
        lp.deliver(0, &pk).unwrap();
        let e = &mut lp.peers[0].engine;
        assert!(e.kept_invalid(&c) && e.forgettable(&c).unwrap(), "arrived again: dropped again");
        e.forget_commits(&[c]).unwrap();
        lp.advance(10);
        lp.peers[0].engine.grant(&t, &r, &ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        lp.deliver(0, &pk).unwrap();
        let e = &mut lp.peers[0].engine;
        assert!(!e.forgettable(&c).unwrap() && e.get(&t, &x).unwrap() == Some(Value::Int(1)), "re-granted: held and read");
    }

    // spec/history.md §10 (Invalid deltas: a node keeps a delta of its own commit judged
    // invalid), spec/history.md §12 (Forgetting): the lowered writer's own write, invalid once it
    // holds the lowering, stays held across a restart (judging at open knows its account), so it
    // is never forgettable there and a re-grant gives it back from its author.
    #[test]
    fn an_own_invalid_write_stays_held_across_a_restart() {
        let (mut lp, t, _, _) = lowered_writer();
        let x = Ak::new("x:m.0").unwrap();
        let mut m = Mutation::new();
        m.set(t, &x, &Value::Int(1)).unwrap();
        lp.advance(10);
        let c = lp.peers[1].commit(m).unwrap().unwrap();
        lp.sync(0, 1).unwrap();
        let held = |lp: &mut LocalPeer| {
            let e = &mut lp.peers[1].engine;
            e.part_held(&c, 0) && !e.kept_invalid(&c) && !e.forgettable(&c).unwrap()
        };
        assert!(held(&mut lp), "its own invalid part is held");
        lp.peers[1].restart(8).unwrap();
        assert!(held(&mut lp), "and still after a restart");
    }

    // spec/history.md §12 (Forgetting: a commit judged invalid carrying a purge request goes only
    // where the request holds the right over nothing), spec/history.md §8 (A purge request: an invalid one
    // purges nothing): the lowered writer's invalid commit purging its write on `t` (it lost write
    // there) is forgettable; one purging its write on `u`, where it is still admin, drops that
    // write and is kept, also past a lowering on `u` whose frontier lists it.
    #[test]
    fn an_invalid_commits_request_is_forgotten_only_where_it_drops_nothing() {
        let (mut lp, t, u, r) = lowered_writer();
        let (x, y, z) = (Ak::new("x:m.0").unwrap(), Ak::new("x:y.0").unwrap(), Ak::new("x:z.0").unwrap());
        // `x` keeps history for good at peer 0: a drop as invalid leaves no lasting header (an
        // invalid delta shows nothing)
        let mut m = Mutation::new();
        m.set(t, &ct::RETENTION, &ct::RetentionSetting::of(x.clone(), osis_schema::History::FOREVER)).unwrap();
        lp.peers[0].commit(m).unwrap();
        // its write as it holds write on `t` and admin on `u`, stamped after the lowering: its
        // part on `t` invalid at peer 0
        let mut m = Mutation::new();
        m.set(t, &y, &Value::Int(1)).unwrap().purge_by(t, &y, osis_schema::PurgeBy::Writer).unwrap();
        m.set(u, &y, &Value::Int(1)).unwrap();
        lp.advance(10);
        let own = lp.peers[1].commit(m).unwrap().unwrap();
        // then, stamped after the lowering: invalid on `t`
        let mut m = Mutation::new();
        m.set(t, &x, &Value::Int(2)).unwrap();
        m.purge_commit(own, t, y.clone());
        let q_t = from_1(&mut lp, m);
        let mut m = Mutation::new();
        m.set(t, &z, &Value::Int(3)).unwrap();
        m.purge_commit(own, u, y.clone());
        let q_u = from_1(&mut lp, m);
        let pk = lp.peers[1].engine.package(&own).unwrap().unwrap();
        lp.deliver(0, &pk).unwrap();
        let e = &mut lp.peers[0].engine;
        assert!(e.kept_invalid(&q_t) && e.kept_invalid(&q_u));
        assert!(e.forgettable(&q_t).unwrap(), "lost write on t: its request drops nothing");
        assert_eq!(e.get(&u, &y).unwrap(), None, "admin on u: its request drops the write there");
        assert!(!e.forgettable(&q_u).unwrap(), "a request dropping a write is kept");
        lp.advance(10);
        lp.peers[0].engine.lower(&u, &Lowering { holder: r, new: Some(ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None }), retain: None }).unwrap();
        let e = &mut lp.peers[0].engine;
        assert!(!e.forgettable(&q_u).unwrap(), "a lowering whose frontier lists it leaves the purge standing: still kept");
        e.forget_commits(&[q_t]).unwrap();
        assert_eq!(e.get(&u, &y).unwrap(), None, "forgetting the request that dropped nothing changes no read");
        e.check_index();
    }

    // spec/history.md §10 (Invalid deltas: dropped as invalid, whatever else asks),
    // spec/history.md §12 (Forgetting): peer 2 takes a lowered writer's write and its purge of it
    // before the lowering; with the lowering both are invalid and the purge falls, yet the write
    // stays dropped as invalid, not missing (no honest node logs it while invalid, so missing it
    // was kept for good): both are forgettable and forgetting them changes no read.
    #[test]
    fn an_invalid_write_whose_purge_falls_stays_dropped_as_invalid() {
        let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let a = lp.peers[0].engine.tid();
        let r = lp.peers[1].engine.tid();
        let (t, _) = lp.peers[0].engine.create_with_admin(&a).unwrap();
        lp.hold(t);
        let grant = |role| ct::Grant { role, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &r, &grant(Role::Write)).unwrap();
        let r2 = lp.peers[2].engine.tid();
        lp.peers[0].engine.grant(&t, &r2, &grant(Role::Read)).unwrap();
        lp.sync_all().unwrap();
        lp.advance(10);
        lp.peers[0].engine.lower(&t, &Lowering { holder: r, new: Some(grant(Role::Read)), retain: None }).unwrap();
        lp.advance(10);
        let (x, z) = (Ak::new("x:m.0").unwrap(), Ak::new("x:z.0").unwrap());
        let mut m = Mutation::new();
        m.set(t, &x, &Value::Int(1)).unwrap().purge_by(t, &x, osis_schema::PurgeBy::Writer).unwrap();
        let c1 = lp.peers[1].commit(m).unwrap().unwrap();
        lp.advance(10);
        let mut m = Mutation::new();
        m.set(t, &z, &Value::Int(2)).unwrap();
        m.purge_commit(c1, t, x.clone());
        let p = lp.peers[1].commit(m).unwrap().unwrap();
        for c in [c1, p] {
            let pk = lp.peers[1].engine.package(&c).unwrap().unwrap();
            lp.deliver(2, &pk).unwrap();
        }
        assert_eq!(lp.peers[2].engine.get(&t, &x).unwrap(), None, "purged at peer 2");
        lp.sync(0, 2).unwrap();
        let e = &mut lp.peers[2].engine;
        assert!(e.kept_invalid(&c1) && e.forgettable(&c1).unwrap(), "the write: dropped as invalid");
        assert!(e.kept_invalid(&p) && e.forgettable(&p).unwrap(), "the purge: dropped as invalid");
        let before = (e.state_bytes(&t, &x).unwrap(), e.state_bytes(&t, &z).unwrap());
        e.forget_commits(&[c1, p]).unwrap();
        assert_eq!((e.state_bytes(&t, &x).unwrap(), e.state_bytes(&t, &z).unwrap()), before, "no read changed");
        e.check_index();
    }
}
