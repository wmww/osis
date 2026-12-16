//! Revert, an undo commit (spec/history.md §14), of a durable or an ephemeral
//! commit alike: stacks, scopes and redo live in the `osis` crate (`held_commits`). An undo
//! commit's deltas come from osis-crdt's `undo` against the current state and the state before
//! the undone commit as accessible history gives it (`kept_before`): never from a body held but not
//! kept, so whether an undo works and what it writes is alike at every node holding the same
//! commits. It reverts every part of the commit or none: a part it inverts that is not in kept
//! history by its thing's setting (`bounds::setting_keeps`, held or not) or whose body is not
//! held (purged, not fetched yet) is `NotKept`, as is an inverse writing back replaced content
//! (`osis_crdt::restores`, by the writes' kinds) where a part it may have replaced is not kept
//! (`replaced_kept`). Both read only the parts that matter to the undone delta (`touch`).

pub(crate) mod touch;

use crate::engine::write::{CommitPlan, Resolved, build_one, check_acts};
use crate::engine::{Core, Engine, Mutation, Owned, Tx};
use crate::ephemeral::Written;
use crate::error::{Error, Result};
use osis_commit::{Decoded, Form, Header, Kind};
use osis_base::{Ak, CommitId, Tid, Ts};
use osis_schema::RawKey;
use osis_schema::core_types::CREATED;
use osis_crdt::{AnyView, CounterRange, Dot, Fragment, Source, Undone, Writer};
use std::collections::BTreeSet;

/// What a revert did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reverted {
    Written(Written),
    /// Nothing to write: everything it wrote was superseded since.
    Superseded,
    /// A part is not in accessible history, or its inverse writes back content no accessible history holds
    /// (`Error::NotKept`).
    NotKept,
}

/// Whether part `a`'s history would be kept at wall ms `now` had a write stamped by `h`
/// replaced it: its thing's setting timeline counted from `h`'s `ts` (spec/history.md §3). By the
/// setting alone, never by what is held.
fn keeps_now(core: &Core, h: &Header, a: &osis_commit::AspectEntry, now: u64) -> bool {
    crate::retention::history::of(core, &a.tid, &a.ak).leaves_at(Some(h.ts)) > now
}

/// The valid parts of `(tid, ak)` ordered before `at` whose headers are held, oldest first, each
/// as `(ts, commit, part index)`.
fn parts_before(core: &Core, tid: &Tid, ak: &Ak, at: (Ts, CommitId)) -> Vec<(Ts, CommitId, usize)> {
    let ids = core.ix.by_aspect.get(&(*tid, ak.clone())).into_iter().flatten().filter(|x| **x < at);
    ids.filter_map(|(ts, c)| core.ix.commits.get(c).and_then(|m| m.aspect(tid, ak).filter(|ci| m.valid_at(*ci))).map(|ci| (*ts, *c, ci))).collect()
}

/// Whether part `ci` of `c` on `(tid, ak)` is in accessible history at wall ms `now`: held, and in
/// the aspect's read (a write of its own live, `delta_live`) or kept by its history until its
/// bound (`body_history_keep`), so listed (notes/listeners.md).
fn kept(tx: &mut Tx<'_>, c: &CommitId, ci: usize, tid: &Tid, ak: &Ak, now: u64) -> Result<bool> {
    if !tx.core.ix.commits.get(c).is_some_and(|m| m.holds(ci)) {
        return Ok(false);
    }
    crate::engine::listing::in_accessible_history(tx, c, tid, ak, now)
}

/// Strips what an undo must not write back from a state before (`undo_writes`).
type Strip<'a> = &'a dyn Fn(&Core, &mut Fragment);

/// The join `kept_before` builds: parts newest first, down to the newest kept whole reset, which
/// supersedes every write stamped before it (`snapshot::replaces`).
struct Before {
    at: (Ts, CommitId),
    f: Fragment,
    floor: Option<Ts>,
    seen: BTreeSet<CommitId>,
}

impl Before {
    /// Joins part `(ts, c)` of `(tid, ak)` if it is a valid part ordered before `at` and kept;
    /// a paged part is read at `read`'s positions (`apply::held_part_at`: its pages there
    /// alone) where those are found by dot alone (`Fragment::found_by_dot`: an undo of a map or
    /// set write reads records of other dots, by key or value), else whole; `false` once past
    /// the floor (no older part counts).
    fn add(&mut self, tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, (ts, c): (Ts, CommitId), now: u64, read: Option<&Fragment>) -> Result<bool> {
        if self.floor.is_some_and(|x| ts < x) {
            return Ok(false);
        }
        let ci = tx.core.ix.commits.get(&c).and_then(|m| m.aspect(tid, ak).filter(|ci| m.valid_at(*ci)));
        let Some(ci) = ci.filter(|_| (ts, c) < self.at && self.seen.insert(c)) else { return Ok(true) };
        if kept(tx, &c, ci, tid, ak, now)? {
            let delta = tx.core.ix.commits.get(&c).is_some_and(|m| !m.view.kind.is_compaction());
            let at = match read.filter(|x| x.found_by_dot()) {
                Some(x) if crate::apply::stored_page_index(tx, &c, ci)?.is_some() => Some(x),
                _ => None,
            };
            let f = match at {
                Some(x) => {
                    let (f, held) = crate::apply::held_part_at(tx, &c, ci, x)?;
                    held.map(|_| f)
                }
                None => crate::apply::held_part(tx, &c, ci)?.map(Decoded::into_fragment),
            };
            if let Some(f) = f {
                // a part at positions keeps its root's own writes
                if self.floor.is_none() && delta && crate::retention::snapshot::replaces(&f) {
                    self.floor = Some(ts);
                }
                self.f.join(f);
            }
        }
        Ok(true)
    }
}

/// The state of `(tid, ak)` just before the commit at `at` where an undo of `delta` reads it, as
/// accessible history gives it, stripped by `strip`: the join of the kept parts ordered before it
/// writing `delta`'s positions or the composites above them (`touch::candidates`), down to the
/// newest kept whole reset, plus, at each composite above them that this leaves absent, kept parts
/// writing inside it, newest first, until it is present (its presence is all an undo reads there,
/// spec/crdt.md §4.3). Elsewhere it may differ from the whole join; the undo reads nothing there.
/// A part replaced and not kept is left out, held or not.
fn kept_before(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, at: (Ts, CommitId), delta: &Fragment, strip: Strip<'_>) -> Result<Fragment> {
    let now = tx.now().0;
    let mut need = osis_crdt::touches(delta);
    need.sort();
    need.dedup();
    // the root's own writes: the whole state
    if need.iter().any(Vec::is_empty) {
        return kept_join(tx, tid, ak, at, now, strip);
    }
    touch::ensure(tx, tid, ak)?;
    let mut b = Before { at, f: Fragment::default(), floor: None, seen: BTreeSet::new() };
    for p in touch::candidates(tx.core, tid, ak, &need).range(..at).rev() {
        if !b.add(tx, tid, ak, *p, now, Some(delta))? {
            break;
        }
    }
    strip(tx.core, &mut b.f);
    // the composites above: struct fields and enum cases down from the root
    let composite = |s: &osis_crdt::Seg| matches!(s, osis_crdt::Seg::Field(_) | osis_crdt::Seg::Case(_));
    let above: BTreeSet<&[osis_crdt::Seg]> = need.iter().flat_map(|p| (0..p.len()).filter_map(|i| p.get(..i)).filter(|a| a.iter().all(composite))).collect();
    for a in above {
        match osis_crdt::present_at(&b.f, a) {
            Some(true) => continue,
            Some(false) => {}
            None => return kept_join(tx, tid, ak, at, now, strip),
        }
        let k = (*tid, ak.clone());
        let inside = (!a.is_empty()).then(|| touch::inside(tx.core, tid, ak, a));
        let mut from = at;
        loop {
            // newest first, one at a time: the root's are every part of the aspect
            let next = match &inside {
                Some(s) => s.range(..from).next_back().copied(),
                None => tx.core.ix.by_aspect.get(&k).and_then(|s| s.range(..from).next_back().copied()),
            };
            let Some(p) = next else { break };
            from = p;
            if b.seen.contains(&p.1) {
                continue;
            }
            if !b.add(tx, tid, ak, p, now, None)? {
                break;
            }
            strip(tx.core, &mut b.f);
            if osis_crdt::present_at(&b.f, a) == Some(true) {
                break;
            }
        }
    }
    Ok(b.f)
}

/// The join of every kept part of `(tid, ak)` ordered before `at`, newest first and down to the
/// newest kept whole reset, stripped by `strip`.
fn kept_join(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, at: (Ts, CommitId), now: u64, strip: Strip<'_>) -> Result<Fragment> {
    let mut b = Before { at, f: Fragment::default(), floor: None, seen: BTreeSet::new() };
    for p in parts_before(tx.core, tid, ak, at).into_iter().rev() {
        if !b.add(tx, tid, ak, (p.0, p.1), now, None)? {
            break;
        }
    }
    strip(tx.core, &mut b.f);
    Ok(b.f)
}

/// Debug builds: whether this undo is compared with the one from the whole join (`kept_all`):
/// every one in this crate's tests, else the 1st, 2nd, 4th, ... on each thread.
#[cfg(debug_assertions)]
fn compared() -> bool {
    thread_local! {
        static N: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }
    let n = N.with(|n| {
        n.set(n.get() + 1);
        n.get()
    });
    cfg!(test) || n.is_power_of_two()
}

/// Debug builds: every kept part joined, past resets too: what `kept_before` stands for.
#[cfg(debug_assertions)]
fn kept_all(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, at: (Ts, CommitId), strip: Strip<'_>) -> Result<Fragment> {
    let now = tx.now().0;
    let mut f = Fragment::default();
    for (_, c, ci) in parts_before(tx.core, tid, ak, at) {
        if kept(tx, &c, ci, tid, ak, now)?
            && let Some(d) = crate::apply::held_part(tx, &c, ci)?
        {
            f.join(d.into_fragment());
        }
    }
    strip(tx.core, &mut f);
    Ok(f)
}

/// Whether every part the restoring part `a` of commit `h` (ID `id`) may have replaced is kept
/// at wall ms `now`, judged by each part's own retention and age (spec/history.md §14), never by
/// the undone part's own. A write does not record what it overwrote, so the valid parts of the
/// aspect ordered before it count, newest first. A part is excused only by a kept part that
/// supersedes it: a delta resetting the aspect whole stamped after it (`snapshot::replaces`; the walk
/// stops there), or a snapshot whose tables reach it (`retention::reaches`: what of it was still
/// live is in that snapshot). A snapshot part is excused only by a later reset: tables name
/// only commits with writes of their own, and a node may hold a snapshot without the parts that
/// wrote it. Any other part counts unless it is `kept` or, held or dropped, its retention would
/// keep it now had this write replaced it (then, not kept, it was replaced earlier). A part not
/// fetched yet counts (notes/listeners.md), and so does a commit forgotten here
/// (`Indexes::forgotten`: memory, or durable once covered) unless a reset
/// stamped after it is kept: its header is gone, so no snapshot can be shown to reach it. By headers and accessible history
/// alone, never by a body held but not kept.
fn replaced_kept(tx: &mut Tx<'_>, h: &Header, id: &CommitId, a: &osis_commit::AspectEntry, now: u64) -> Result<bool> {
    let k = (a.tid, a.ak.clone());
    // where this write's retention would keep what it replaced, a part not kept was replaced
    // earlier, so only a part not fetched yet, forgotten or purged on replace counts: none, and
    // nothing is walked
    if keeps_now(tx.core, h, a, now) && tx.core.ix.forgotten.get(&k).is_none() && !tx.core.ix.on_replace.contains_key(&k) {
        touch::ensure(tx, &a.tid, &a.ak)?;
        if !touch::missing_before(tx.core, &a.tid, &a.ak, (h.ts, *id)) {
            return Ok(true);
        }
    }
    // the `ts` of the newest kept reset met: older parts are covered by it
    let mut floor: Option<Ts> = None;
    // the kept snapshots met
    let mut snaps: Vec<CommitId> = Vec::new();
    for (ts, c, ci) in parts_before(tx.core, &a.tid, &a.ak, (h.ts, *id)).into_iter().rev() {
        if floor.is_some_and(|f| ts < f) {
            break;
        }
        if kept(tx, &c, ci, &a.tid, &a.ak, now)? {
            if tx.core.ix.commits.get(&c).is_some_and(|m| m.view.kind.is_compaction()) {
                snaps.push(c);
            } else if floor.is_none() && crate::apply::held_root(tx, &c, ci)?.is_some_and(|f| crate::retention::snapshot::replaces(&f)) {
                floor = Some(ts);
            }
            continue;
        }
        let Some(m) = tx.core.ix.commits.get(&c) else { return Ok(false) };
        let Some(p) = m.header.aspects.get(ci) else { return Ok(false) };
        let held = tx.core.held_snapshots(&k);
        if held.filter(|x| snaps.contains(&x.1)).any(|x| crate::retention::reaches((&x.2, &x.3), &m.header, &c, p.hi)) {
            continue;
        }
        if m.missing(ci) || tx.core.ix.on_replace.contains(&k, &(ts, c)) || !keeps_now(tx.core, h, p, now) {
            return Ok(false);
        }
    }
    let forgotten = tx.core.ix.forgotten.get(&k);
    Ok(forgotten.is_none_or(|t| floor.is_some_and(|f| *t < f)))
}

/// The expiry of the write dotted `d` in `(tid, ak)` an undo copies back (`undo_expiring`): its
/// held commit's, else that of the held expiring snapshots carrying it (`carried`, from
/// `retention::snapshot::expiring_copies`), the latest (`None`: none). An ephemeral write no held commit carries: a plain write of this
/// open's sessions never expires (covered by a snapshot); another session's expired or was
/// superseded (`Some(0)`: a session's write held nowhere vanished whole, spec/crdt.md §4.7).
fn copied_expiry(core: &Core, tid: &Tid, ak: &Ak, carried: &[(u64, Owned)], d: &Dot) -> Option<u64> {
    if let Some(e) = core.write_expiry(tid, ak, d) {
        return e;
    }
    // a value held from an expiring snapshot alone (no delta of it known: a holder granted
    // without history) lives as long as its longest-lived carrier (spec/crdt.md §4.7)
    if let Some(t) = carried.iter().filter(|(_, o)| o.owns(d)).map(|(t, _)| *t).max() {
        return Some(t);
    }
    match d.src.author().kind() {
        osis_crdt::SourceKind::Session(s) if ak.ephemeral() && !core.own_plain(&s.node, &s.nonce) => Some(0),
        _ => None,
    }
}

/// The expiries of the writes an undo copies back (`None`: one that never expires).
pub(crate) type Copies = BTreeSet<Option<u64>>;

/// The undo delta of `undone` against `state`, `pre` the state before it (spec/history.md §14),
/// and the expiries still ahead of the writes it copies back (`expiry` of an origin dot: `None`
/// for none, or for a dot whose commit is not known; a header outlives its body, so the commit
/// of a write still held is known). Invariant (spec/crdt.md §4.7, spec/history.md §14): an undo never extends a value's
/// lifetime, and never writes back content gone by expiry or purge: what has expired by `wall`
/// (the undo's `ts`) is stripped from `pre` first, and the caller strips what the node holds
/// gone (`remove_gone_writes`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn undo_expiring(mut w: Writer, undone: &Undone, state: &Fragment, mut pre: Fragment, schema: Option<&osis_schema::Schema>, ak: &Ak, wall: u64, expiry: &dyn Fn(&Dot) -> Option<u64>) -> Result<Option<(Fragment, CounterRange, Copies)>> {
    pre.remove_gone(&|d| expiry(d).is_some_and(|t| t <= wall));
    let out = match schema.and_then(|s| s.view(ak.as_str())) {
        Some(v) => osis_crdt::undo(&mut w, undone, state, &pre, &v)?,
        None => osis_crdt::undo(&mut w, undone, state, &pre, &AnyView)?,
    };
    let copies = w.copied().iter().map(expiry).filter(|t| t.is_none_or(|t| t > wall)).collect();
    Ok(out.map(|f| (f, w.range(), copies)))
}

/// The one expiry of an undo writing back values that expire at `copies` (`None`: never;
/// spec/history.md §14). An undo is one commit with one expiry, so it is refused while
/// they differ: taking the earliest would make a lasting value expire with the copy. Once the
/// sooner ones have expired nothing of theirs is written back and it goes through.
pub(crate) fn copy_expiry(copies: &Copies) -> Result<Option<u64>> {
    let mut it = copies.iter();
    match (it.next(), it.next()) {
        (Some(a), Some(b)) => {
            let at = |e: &Option<u64>| e.map_or("never".to_string(), |t| format!("at {t}"));
            Err(Error::Clash(format!("this undo writes back values expiring {} and {}: an undo is one commit with one expiry, so it cannot be undone while both stand", at(a), at(b))))
        }
        (a, _) => Ok(a.copied().flatten()),
    }
}

/// Builds and applies the undo commit of `target` (spec/history.md §14), in its class (an
/// ephemeral commit's undo is a memory commit). `confined`: every write it makes is held to `acts_for`'s roles (`Engine::revert_as`).
/// `Misuse("nothing to undo")` when it writes nothing (`undo_writes`).
pub(crate) fn undo_in(tx: &mut Tx<'_>, target: CommitId, acts_for: Tid, ts: Option<Ts>, confined: bool) -> Result<CommitId> {
    let ts = ts.unwrap_or_else(|| tx.core.next_ts());
    let Some((deltas, nonce)) = undo_writes(tx, target, ts)? else { return Err(Error::Misuse("nothing to undo")) };
    let node = tx.core.tid();
    // roles: its own commit applies only if valid here, as at every receiver (`apply_local`)
    check_acts(tx.core, node, &|_| None, &acts_for, ts)?;
    if confined {
        crate::engine::acting::check_undo(tx, acts_for, &deltas, ts)?;
    }
    // an undo writes under this open's session, like any content commit (spec/commits.md §3)
    let plan = CommitPlan { kind: Kind::Content, ts, acts_for, form: Form::Session(nonce), creates: Default::default(), purge: Vec::new(), undoes: Some(target), frontier: None, author: node, key: None, blind: crate::engine::write::draw_blind(&mut *tx.rng), expires: None, restores: false, own_cover: false, frozen_on: BTreeSet::new(), path: None };
    build_one(tx, plan, deltas)
}

/// The writes of `target`'s undo stamped `ts`, with the session nonce they are under; `None`
/// when it writes nothing (everything it wrote was superseded since). It expires with the writes
/// it copies back, refused while those expire differently (`copy_expiry`); an ephemeral one
/// copying back an expiring value is under the open's expiring session (spec/crdt.md §2.1).
/// `NotKept` when a part is not in accessible history or its inverse writes back replaced content not
/// kept (`undone_parts`).
fn undo_writes(tx: &mut Tx<'_>, target: CommitId, ts: Ts) -> Result<Option<(Vec<Resolved>, [u8; osis_crdt::SESSION_NONCE_LEN])>> {
    let m = tx.core.ix.commits.get(&target).cloned().ok_or(Error::UnknownCommit(target))?;
    let h = m.header.clone();
    if !matches!(h.kind, Kind::Content) {
        return Err(Error::Misuse("only content commits are undone here"));
    }
    let memory = m.view.memory;
    // the parts it undoes, each with the state before it as accessible history gives it, without what
    // the node holds gone or what has expired by the undo's `ts`
    let wall = ts.wall_ms().0;
    let mut parts = Vec::new();
    let undone = undone_parts(tx, &target, ts)?;
    for (a, delta, source) in undone {
        let (tid, ak) = (a.tid, a.ak.clone());
        let carried: Vec<(u64, Owned)> = crate::retention::snapshot::expiring_copies(tx, &tid, &ak)?.into_iter().flat_map(|(t, os)| os.into_iter().map(move |o| (t, o))).collect();
        let held = carried.clone();
        let strip = move |core: &Core, f: &mut Fragment| {
            crate::apply::remove_gone_writes(core, &tid, &ak, f);
            f.remove_gone(&|d| copied_expiry(core, &tid, &ak, &held, d).is_some_and(|t| t <= wall));
        };
        let pre = kept_before(tx, &a.tid, &a.ak, (h.ts, target), &delta, &strip)?;
        #[cfg(debug_assertions)]
        let whole = if compared() { Some(osis_base::costs::paused(|| kept_all(tx, &a.tid, &a.ak, (h.ts, target), &strip))?) } else { None };
        parts.push(Undoing { a, delta, source, pre, carried, #[cfg(debug_assertions)] whole });
    }
    let [plain, expiring] = [tx.core.session.nonce, tx.core.expiring.nonce];
    let mut nonce = plain;
    let (mut deltas, expires) = loop {
        let (deltas, copies) = inverse(tx, &parts, ts, nonce)?;
        // tests: a writer predating the undo expiry rule (spec/history.md §14)
        let expires = if tx.core.faults.skip_writer_rules { None } else { copy_expiry(&copies)? };
        if !memory || expires.is_none() || nonce == expiring {
            break (deltas, expires);
        }
        nonce = expiring;
    };
    if deltas.is_empty() {
        return Ok(None);
    }
    deltas.iter_mut().for_each(|d| d.expires = expires);
    Ok(Some((deltas, nonce)))
}

/// The parts of content commit `target` its undo inverts, each with its delta and its writer's
/// source. Left out: one invalid here, a signal's (it reads absent before and after), a `purge.0`
/// part (it only places a request, and a purge is never undone, spec/history.md §8) and every part
/// on a thing the commit mints, its creation record included: the undo writes nothing on those
/// (spec/history.md §14), so the thing leaves the closure once the strong to it is reverted. Every
/// other part is reverted, or there is no undo (`NotKept`): it is not
/// received yet; or it is not in accessible history by its thing's setting at the undo's `ts`
/// (spec/history.md §14: `bounds::setting_keeps`, whatever is held, so an undo is the same on
/// every node whatever compaction did) or its body is gone (purged, expired); or it writes back
/// replaced content (`osis_crdt::restores`) not kept (`replaced_kept`).
fn undone_parts(tx: &mut Tx<'_>, target: &CommitId, ts: Ts) -> Result<Vec<Inverted>> {
    let m = tx.core.ix.commits.get(target).cloned().ok_or(Error::UnknownCommit(*target))?;
    let h = m.header.clone();
    let now = ts.wall_ms().0;
    let minted: BTreeSet<Tid> = h.aspects.iter().filter(|a| a.ak.as_str() == CREATED.ak()).map(|a| a.tid).collect();
    let mut parts = Vec::new();
    for (ai, a) in h.aspects.iter().enumerate() {
        if a.ak.signal() || minted.contains(&a.tid) || a.ak.as_str() == osis_commit::retention::RETENTION || a.ak.as_str() == osis_commit::retention::PURGE {
            continue;
        }
        // a part not received on a thing whose path opens nowhere here is not judged here: the
        // commit cannot be undone here (spec/history.md §14)
        if m.missing(ai) && !m.view.path_known(&a.tid) {
            return Err(Error::NotKept(*target));
        }
        if !m.valid_at(ai) {
            continue;
        }
        if m.missing(ai) {
            return Err(Error::NotKept(*target));
        }
        if m.body_gone(ai) || !crate::retention::bounds::setting_keeps(tx, target, ai, now)? {
            return Err(Error::NotKept(*target));
        }
        let Some(Decoded::Delta(d)) = crate::apply::held_part(tx, target, ai)? else { return Err(Error::Corrupt("content part held without its delta")) };
        let source = h.form.own_source(h.author, *target);
        let undone = Undone { delta: &d.fragment, source: &source, range: CounterRange { lo: a.lo, hi: a.hi } };
        if osis_crdt::restores(&undone) && !replaced_kept(tx, &h, target, a, now)? {
            return Err(Error::NotKept(*target));
        }
        parts.push((a.clone(), d.fragment, source));
    }
    Ok(parts)
}

/// A part an undo inverts: its entry, delta and writer's source.
type Inverted = (osis_commit::AspectEntry, Fragment, Source);

/// A part an undo inverts: the undone delta with its writer's source, and the state before it
/// where the undo reads it (`kept_before`).
struct Undoing {
    a: osis_commit::AspectEntry,
    delta: Fragment,
    source: Source,
    pre: Fragment,
    /// The values held from expiring snapshots, with their expiries (`copied_expiry`).
    carried: Vec<(u64, Owned)>,
    /// Debug builds, when `compared`: the whole join of accessible history before it, which must give
    /// the same undo.
    #[cfg(debug_assertions)]
    whole: Option<Fragment>,
}

/// The undo's deltas of `parts`, stamped under session
/// `nonce`, with the expiries of what they copy back.
fn inverse(tx: &mut Tx<'_>, parts: &[Undoing], ts: Ts, nonce: [u8; osis_crdt::SESSION_NONCE_LEN]) -> Result<(Vec<Resolved>, Copies)> {
    let own = Form::Session(nonce).own_source(tx.core.tid(), CommitId([0; 32]));
    let mut deltas = Vec::new();
    let mut copies = Copies::new();
    for p in parts {
        let Undoing { a, delta, source, pre, carried, .. } = p;
        let undone = Undone { delta, source, range: CounterRange { lo: a.lo, hi: a.hi } };
        let schema = schema_of(tx.core, &a.ak);
        // the undo reads the current state along the delta's paths, or whole where the aspect was
        // absent before. A spot it resets is judged by its read (it may be made absent again), so
        // an undo whose reset reaches a paged collection held in part runs again on the whole
        // state: the collection may hold others' entries on pages the delta does not touch. A
        // reset elsewhere lies inside a loaded page or the skeleton, read whole already.
        let mut whole = !pre.present();
        let out = loop {
            if whole {
                tx.load(&a.tid, &a.ak)?;
            } else {
                tx.load_lazy(&a.tid, &a.ak)?;
                let touch = crate::engine::pages::touch_of(delta, tx.core.pages.get(&(a.tid, a.ak.clone())));
                tx.ensure_touch(&a.tid, &a.ak, &touch)?;
            }
            let lo = tx.txn.counter(&a.tid, &a.ak, &nonce)?;
            let empty = Fragment::default();
            let state = tx.core.states.get(&(a.tid, a.ak.clone())).and_then(Option::as_ref).unwrap_or(&empty);
            let w = Writer::new(ts, own.clone(), lo).keyed_removals(osis_schema::core_types::is_role_class(a.ak.as_str()));
            let core = &*tx.core;
            let expiry = |d: &Dot| copied_expiry(core, &a.tid, &a.ak, carried, d);
            let out = undo_expiring(w, &undone, state, pre.clone(), schema.as_deref(), &a.ak, ts.wall_ms().0, &expiry)?;
            #[cfg(debug_assertions)]
            if let Some(whole) = &p.whole {
                let w = Writer::new(ts, own.clone(), lo).keyed_removals(osis_schema::core_types::is_role_class(a.ak.as_str()));
                let all = osis_base::costs::paused(|| undo_expiring(w, &undone, state, whole.clone(), schema.as_deref(), &a.ak, ts.wall_ms().0, &expiry))?;
                let enc = |o: &Option<(Fragment, CounterRange, Copies)>| o.as_ref().map(|(f, r, c)| (crate::engine::state::encode(f).ok(), r.lo, r.hi, c.clone()));
                assert_eq!(enc(&out), enc(&all), "the undo from the state before at its positions differs from the whole join's");
                assert_eq!(pre.present(), whole.present(), "the state before at its positions reads present otherwise");
            }
            let pages = tx.core.pages.get(&(a.tid, a.ak.clone())).filter(|i| !i.whole());
            if whole || !out.as_ref().is_some_and(|x| pages.is_some() && x.0.has_position_reset() && crate::engine::pages::touch_of(&x.0, pages).is_none()) {
                break out;
            }
            whole = true;
        };
        if let Some((f, r, e)) = out {
            copies.extend(e);
            deltas.push(Resolved { tid: a.tid, ak: a.ak.clone(), fragment: f, lo: r.lo, hi: r.hi, schema, purge_by: None, purge_on_replace: None, expires: None, replaces: None, original_floor: 0, snapshot: None, chunks: Vec::new() });
        }
    }
    Ok((deltas, copies))
}

/// The schema an undo writes `ak` under, so its writes take the aspect's purge-by and expiry
/// defaults as any write of it does: the registered one, else the core schema for a core key.
fn schema_of(core: &Core, ak: &Ak) -> Option<std::sync::Arc<osis_schema::Schema>> {
    core.schemas.get(ak.as_str()).cloned().or_else(|| osis_schema::core_types::is_core_key(ak.as_str()).then(|| std::sync::Arc::new(osis_schema::core_schema().clone())))
}

/// A held commit as the `osis` commit query reads it: its signed header and purge author.
#[derive(Clone, Debug)]
pub struct HeldCommit {
    pub id: CommitId,
    pub header: std::sync::Arc<osis_commit::Header>,
    /// Its purge author (`View::purge_author`).
    pub purge_author: Tid,
}

impl Engine {
    /// Reverts `target` (any held content commit; spec/history.md §14: an undo commit). `None` if
    /// there is nothing to write; `NotKept` (`Error`) when a part is not in accessible history or
    /// its inverse needs content no accessible history holds; `Clash` if its writes cannot share a commit.
    pub fn revert(&mut self, target: &CommitId) -> Result<Option<CommitId>> {
        let me = self.core.tid();
        match self.revert_commit(*target, me)? {
            Reverted::Written(w) => Ok(Some(w.id)),
            Reverted::Superseded => Ok(None),
            Reverted::NotKept => Err(Error::NotKept(*target)),
        }
    }

    /// Whether reverting held content commit `c` now writes anything (`revert_commit` would
    /// answer `Superseded` when not), failing as it would before writing (`NotKept` when a
    /// part is not in accessible history or its inverse writes back content no accessible history holds). Computes
    /// the revert's writes in a transaction rolled back after.
    pub fn check_revertible(&mut self, c: &CommitId) -> Result<bool> {
        self.core.tid();
        self.check_revert(*c)
    }

    /// `check_revertible` acting for `acts_for`; `confined` as `revert_inner`.
    pub(crate) fn check_revert(&mut self, c: CommitId) -> Result<bool> {
        let memory = self.core.ix.commits.get(&c).is_some_and(|m| m.view.memory);
        // a read stamps nothing: the clock is not stepped
        let ts = self.core.peek_ts();
        self.read(|tx| tx.in_class(memory, |tx| undo_writes(tx, c, ts)).map(|w| w.is_some()))
    }

    /// Reverts commit `id`, durable or ephemeral, acting for `acts_for`, by an undo commit of its
    /// class (spec/history.md §14).
    pub fn revert_commit(&mut self, id: CommitId, acts_for: Tid) -> Result<Reverted> {
        self.revert_inner(id, acts_for, false)
    }

    /// `revert_commit`; `confined`: held to `acts_for`'s roles on every write it really makes
    /// (`Engine::revert_as`), before anything applies.
    pub(crate) fn revert_inner(&mut self, c: CommitId, acts_for: Tid, confined: bool) -> Result<Reverted> {
        let memory = self.core.ix.commits.get(&c).is_some_and(|m| m.view.memory);
        let ts = self.core.next_ts();
        let done = self.run(|tx| {
            let mut m = Mutation::new();
            m.act_as(acts_for).undo(c);
            m.confined = confined;
            m.ts = Some(ts);
            tx.in_class(memory, |tx| crate::engine::write::commit_in(tx, m))
        });
        match done {
            Ok(Some(u)) => Ok(Reverted::Written(self.written(u))),
            Ok(None) => Ok(Reverted::Superseded),
            Err(Error::NotKept(_)) => Ok(Reverted::NotKept),
            Err(e) => Err(e),
        }
    }

    /// Held commits validly touching `scope`, newest first by `(ts, ID)`.
    pub fn held_commits(&self, scope: &[(Tid, Ak)]) -> Vec<HeldCommit> {
        let ids: BTreeSet<(Ts, CommitId)> = scope.iter().flat_map(|k| self.core.ix.by_aspect.get(k).into_iter().flatten().copied()).collect();
        let keep: BTreeSet<&(Tid, Ak)> = scope.iter().collect();
        ids.into_iter()
            .rev()
            .filter_map(|(_, id)| {
                let m = self.core.ix.commits.get(&id)?;
                let header = m.header.clone();
                let touches = header.aspects.iter().enumerate().any(|(ai, a)| m.valid_at(ai) && keep.contains(&(a.tid, a.ak.clone())));
                touches.then_some(HeldCommit { id, header, purge_author: m.view.purge_author })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use crate::Mutation;
    use crate::error::Error;
    use crate::local_peer::LocalPeer;
    use osis_base::{Ak, Role, Value, Time};
    use osis_crdt::{Op, PathOp};
    use osis_schema::core_types as ct;
    

    // `check_revertible` runs the revert's own writes in a transaction rolled back after: it
    // changes nothing, whatever it answers. A creates a thing writing `x` on it, keeping history
    // (its undo writes nothing on what it minted), and sets register `x` twice keeping history, C
    // overwriting the first. Probing the creation, the first set (superseded) and the second
    // (revertible) leaves the state, the clock, the store's commits, the indexes, the session
    // counters and the events as they were; the revert then writes.
    #[test]
    fn check_revertible_changes_nothing() {
        let (mut lp, t, _, keep) = two();
        let x = Ak::new("x:r.0").unwrap();
        let set = |lp: &mut LocalPeer, i: usize, v: i64| {
            let mut m = Mutation::new();
            m.set(t, &x, &Value::Int(v)).unwrap().purge_by(t, &x, keep).unwrap();
            lp.advance(10);
            lp.peers[i].commit(m).unwrap().unwrap()
        };
        let a = lp.peers[0].engine.tid();
        // held by a strong committed first: the commit making `n` writes nothing else
        let mut m = Mutation::new();
        let n = m.create(lp.peers[0].engine.held_record(a).unwrap());
        m.set(n, &x, &Value::Int(1)).unwrap();
        m.set(n, &ct::RETENTION, &ct::RetentionSetting::of(x.clone(), osis_schema::History::Keep { until: None, after: Some(86_400_000) })).unwrap();
        let made = lp.peers[0].commit(m).unwrap().unwrap();
        let first = set(&mut lp, 0, 1);
        lp.sync_all().unwrap();
        set(&mut lp, 1, 2);
        lp.sync_all().unwrap();
        let second = set(&mut lp, 0, 3);
        let p = &mut lp.peers[0];
        p.drain_events();
        let nonce = p.engine.core.session.nonce;
        let seen = |e: &mut crate::Engine| {
            let ctr = e.run(|tx| Ok((tx.txn.counter(&t, &x, &nonce)?, tx.txn.counter(&n, &x, &nonce)?))).unwrap();
            (e.get(&t, &x).unwrap(), e.get(&n, &x).unwrap(), e.core.hlc.last(), e.committed(), e.index_digest(), ctr, e.commit_ids().len())
        };
        let before = seen(&mut p.engine);
        assert!(!p.engine.check_revertible(&made).unwrap(), "nothing but the minted thing");
        assert!(!p.engine.check_revertible(&first).unwrap(), "C overwrote it");
        assert!(p.engine.check_revertible(&second).unwrap());
        assert_eq!(seen(&mut p.engine), before);
        assert!(p.drain_events().is_empty());
        p.engine.revert(&second).unwrap().unwrap();
    }

    // spec/history.md §14: an undo of a commit that minted a thing writes nothing on it. The commit
    // minting `n` sets `x` on `n` (no history kept there) and on `t` (kept): its revert clears
    // `t`'s and leaves `n` as written, with no part on `n`; a redo writes `t`'s back.
    #[test]
    fn an_undo_writes_nothing_on_what_its_commit_minted() {
        let (mut lp, t, _, _) = two();
        let x = Ak::new("x:r.0").unwrap();
        let a = lp.peers[0].engine.tid();
        let mut m = Mutation::new();
        let n = m.create(lp.peers[0].engine.held_record(a).unwrap());
        m.set(n, &x, &Value::Int(1)).unwrap();
        m.set(t, &x, &Value::Int(2)).unwrap();
        let made = lp.peers[0].commit(m).unwrap().unwrap();
        lp.advance(10);
        let e = &mut lp.peers[0].engine;
        let undo = e.revert(&made).unwrap().unwrap();
        assert_eq!(e.get(&t, &x).unwrap(), None);
        assert_eq!(e.get(&n, &x).unwrap(), Some(Value::Int(1)));
        assert!(e.core.ix.commits.get(&undo).unwrap().header.aspects.iter().all(|a| a.tid != n));
        e.revert(&undo).unwrap().unwrap();
        assert_eq!(e.get(&t, &x).unwrap(), Some(Value::Int(2)));
    }

    /// What one check of the newest commit costs on a text field after `n` commits to it, kept
    /// past replacement (`whole`: each written whole, kept until a date; `typing`: one char each,
    /// kept a day after replaced; `delete`: typing, then a delete of the first char, which writes
    /// back replaced content; `map`: a map entry put each, the last two commits removing one each,
    /// kept a day, so the first check dates the aspect's held writes, `bounds::held_writes`),
    /// measured after a check of the commit before and the commit itself,
    /// as an Undo button asks on each redraw: `(bodies read, whole states copied)`. The check
    /// agrees with the revert.
    fn check_cost(shape: &str, n: usize) -> (u64, u64) {
        static TS: osis_schema::StaticSchema = osis_schema::StaticSchema::new("t.osis", "revision 1; purge_by(author, admin) aspect k:t.0: text;\n");
        let key: osis_schema::Aspect<Value> = osis_schema::Aspect::new("k:t.0", &TS);
        let x = Ak::new(if shape == "map" { "x:m.0" } else { "k:t.0" }).unwrap();
        let history = if shape == "whole" { osis_schema::History::Keep { until: Some(4_000_000_000_000), after: None } } else { osis_schema::History::Keep { until: None, after: Some(86_400_000) } };
        let keep = osis_schema::PurgeBy::Writer;
        let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
        let a = lp.peers[0].engine.tid();
        let (t, _) = lp.peers[0].engine.create_with_admin(&a).unwrap();
        lp.hold(t);
        let mut m = Mutation::new();
        m.set(t, &ct::RETENTION, &ct::RetentionSetting::of(x.clone(), history)).unwrap();
        lp.peers[0].commit(m).unwrap();
        let mut text = String::new();
        let write = |lp: &mut LocalPeer, i: usize, text: &mut String| {
            lp.advance(10);
            let op = match shape {
                "whole" => {
                    text.push('a');
                    Op::Replace(Value::Str(text.clone()))
                }
                _ if shape == "delete" && i == n => {
                    text.remove(0);
                    Op::Delete { at: 0, len: 1 }
                }
                "map" if i + 1 >= n => Op::Remove(Value::Str((n - i).to_string())),
                "map" => Op::Put(Value::Int(i as i64)),
                _ => {
                    text.push(char::from(b'a' + (i % 26) as u8));
                    Op::Insert { at: i, items: vec![Value::Str(text[i..].into())] }
                }
            };
            let mut m = Mutation::new();
            if shape == "map" {
                let path = if i + 1 >= n { vec![] } else { vec![osis_crdt::PathSeg::Key(Value::Str(i.to_string()))] };
                m.op(t, &x, PathOp { path, op }).unwrap().purge_by(t, &x, keep).unwrap();
            } else {
                m.op(t, &key, PathOp { path: vec![], op }).unwrap().purge_by(t, &x, keep).unwrap();
            }
            lp.peers[0].commit(m).unwrap().unwrap()
        };
        let mut last = None;
        for i in 0..n {
            last = Some(write(&mut lp, i, &mut text));
        }
        assert!(lp.peers[0].engine.check_revertible(&last.unwrap()).unwrap());
        let before = lp.peers[0].engine.get(&t, &x).unwrap();
        let last = write(&mut lp, n, &mut text);
        let e = &mut lp.peers[0].engine;
        osis_base::costs::take();
        assert!(e.check_revertible(&last).unwrap());
        let c = osis_base::costs::take();
        let count = |name: &str| c.iter().find(|x| x.0 == name).map_or(0, |x| x.2);
        let cost = (count("part read"), count("state copied whole"));
        e.revert(&last).unwrap().unwrap();
        assert_eq!(e.get(&t, &x).unwrap(), before);
        cost
    }

    // An undo check reads the target and the few parts writing its positions: flat in the
    // aspect's history, never a whole state copied per part.
    #[test]
    fn check_cost_scales() {
        for shape in ["whole", "typing", "delete", "map"] {
            let [small, big] = [10, 100].map(|n| check_cost(shape, n));
            assert_eq!(small, big, "{shape}: the cost grows with the history");
            assert_eq!(small.1, 0, "{shape}: a whole state copied");
        }
    }

    /// `f` is `Value::Map` of `(key, int)` pairs on aspect `x`.
    fn map_of(p: &[(&str, i64)]) -> Value {
        Value::Map(p.iter().map(|(k, v)| (Value::Str((*k).into()), Value::Int(*v))).collect())
    }

    fn put(lp: &mut LocalPeer, who: usize, t: osis_base::Tid, x: &Ak, k: &str, v: i64, keep: osis_schema::PurgeBy) -> osis_base::CommitId {
        lp.advance(10);
        let mut m = Mutation::new();
        m.op(t, x, PathOp { path: vec![osis_crdt::PathSeg::Key(Value::Str(k.into()))], op: Op::Put(Value::Int(v)) }).unwrap().purge_by(t, x, keep).unwrap();
        lp.peers[who].commit(m).unwrap().unwrap()
    }

    fn replace(lp: &mut LocalPeer, who: usize, t: osis_base::Tid, x: &Ak, v: Value, keep: osis_schema::PurgeBy, expires: Option<Time>) -> osis_base::CommitId {
        lp.advance(10);
        let mut m = Mutation::new();
        m.op(t, x, PathOp { path: vec![], op: Op::Replace(v) }).unwrap().purge_by(t, x, keep).unwrap();
        if let Some(e) = expires {
            m.expires(t, x, e).unwrap();
        }
        lp.peers[who].commit(m).unwrap().unwrap()
    }

    // The state before is joined only at the undone delta's positions and the presence of the
    // composites above (spec/crdt.md §4.3): a key new to field `m` reads the aspect present
    // through field `l`'s writes alone, which no position of the delta names, and a removal in
    // `l` the join leaves out cannot make it absent. Each revert is checked against the whole join.
    #[test]
    fn pre_state_presence_from_other_positions() {
        static TS: osis_schema::StaticSchema = osis_schema::StaticSchema::new("t.osis", "revision 1; purge_by(author, admin) aspect k:s.0: struct { m 0: map<string, int>, l 1: list<int> };\n");
        let key: osis_schema::Aspect<Value> = osis_schema::Aspect::new("k:s.0", &TS);
        let x = Ak::new("k:s.0").unwrap();
        let keep = osis_schema::PurgeBy::Writer;
        let (m_k, l) = (|| vec![osis_crdt::PathSeg::Field(0), osis_crdt::PathSeg::Key(Value::Str("k".into()))], || vec![osis_crdt::PathSeg::Field(1)]);
        let k = || Value::Str("k".into());
        for removed_k in [false, true] {
            let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
            let me = lp.peers[0].engine.tid();
            let (t, _) = lp.peers[0].engine.create_with_admin(&me).unwrap();
            lp.hold(t);
            let mut m = Mutation::new();
            m.set(t, &ct::RETENTION, &ct::RetentionSetting::of(x.clone(), osis_schema::History::Keep { until: Some(4_000_000_000_000), after: None })).unwrap();
            lp.peers[0].commit(m).unwrap();
            let step = |lp: &mut LocalPeer, ops: Vec<PathOp>| {
                lp.advance(10);
                let mut m = Mutation::new();
                for op in ops {
                    m.op(t, &key, op).unwrap();
                }
                m.purge_by(t, &x, keep).unwrap();
                lp.peers[0].commit(m).unwrap().unwrap()
            };
            let mut first = vec![PathOp { path: l(), op: Op::Insert { at: 0, items: vec![Value::Int(5)] } }];
            if removed_k {
                first.push(PathOp { path: m_k(), op: Op::Set(Value::Int(1)) });
            }
            step(&mut lp, first);
            step(&mut lp, vec![PathOp { path: l(), op: Op::Delete { at: 0, len: 1 } }]);
            if removed_k {
                step(&mut lp, vec![PathOp { path: vec![osis_crdt::PathSeg::Field(0)], op: Op::Remove(k()) }]);
            }
            let before = lp.peers[0].engine.get(&t, &x).unwrap();
            let last = step(&mut lp, vec![PathOp { path: m_k(), op: Op::Set(Value::Int(2)) }]);
            lp.peers[0].engine.revert(&last).unwrap().unwrap();
            assert_eq!(lp.peers[0].engine.get(&t, &x).unwrap(), before, "removed_k {removed_k}");
        }
    }

    // spec/crdt.md §4.2: a reset prunes by stamp, so the walk stops at the newest kept reset
    // whichever writes are concurrent with it, and a write stamped after it stays in. Each
    // revert also runs `kept_before`'s check against the whole join.
    #[test]
    fn pre_state_stops_at_a_reset_by_stamp() {
        for reset_first in [false, true] {
            let (mut lp, t, x, keep) = two();
            replace(&mut lp, 0, t, &x, map_of(&[("o", 0)]), keep, None);
            lp.sync_all().unwrap();
            let concurrent = |lp: &mut LocalPeer| { put(lp, 1, t, &x, "k", 1, keep); };
            let reset = |lp: &mut LocalPeer| { replace(lp, 0, t, &x, map_of(&[("j", 1)]), keep, None); };
            if reset_first {
                reset(&mut lp);
                concurrent(&mut lp);
            } else {
                concurrent(&mut lp);
                reset(&mut lp);
            }
            lp.sync_all().unwrap();
            let before = lp.peers[0].engine.get(&t, &x).unwrap();
            assert_eq!(before, Some(if reset_first { map_of(&[("j", 1), ("k", 1)]) } else { map_of(&[("j", 1)]) }), "a reset prunes what is stamped before it, seen or not");
            let last = put(&mut lp, 0, t, &x, "j", 2, keep);
            lp.peers[0].engine.revert(&last).unwrap().unwrap();
            assert_eq!(lp.peers[0].engine.get(&t, &x).unwrap(), before);
        }
    }

    // An expired or invalid reset gives nothing (spec/crdt.md §4.7, §4.6), so the walk passes it;
    // a purged one is left behind by the purge's own reset. Either way the undo reads as the whole
    // join does.
    #[test]
    fn pre_state_at_a_reset_gone_or_invalid() {
        for case in ["expired", "purged", "invalid"] {
            let (mut lp, t, x, keep) = two();
            let expires = (case == "expired").then(|| Time(lp.peers[0].engine.wall().0 + 100));
            replace(&mut lp, 0, t, &x, map_of(&[("j", 1)]), keep, None);
            lp.sync_all().unwrap();
            let r = replace(&mut lp, 1, t, &x, map_of(&[("r", 1)]), keep, expires);
            if case != "invalid" {
                lp.sync_all().unwrap();
            }
            match case {
                "expired" => {
                    lp.advance(1000);
                    (0..2).for_each(|i| lp.peers[i].tick().unwrap());
                }
                "purged" => {
                    lp.advance(10);
                    let mut m = Mutation::new();
                    m.purge_commit(r, t, x.clone()).op(t, &x, PathOp { path: vec![], op: Op::Replace(map_of(&[("p", 1)])) }).unwrap().purge_by(t, &x, keep).unwrap();
                    lp.peers[0].commit(m).unwrap();
                }
                _ => {
                    // not seen by the lowerer, so not vouched for
                    let c = lp.peers[1].engine.tid();
                    lp.peers[0].engine.lower(&t, &crate::flows::Lowering { holder: c, new: None, retain: None }).unwrap();
                }
            }
            lp.sync_all().unwrap();
            let before = lp.peers[0].engine.get(&t, &x).unwrap();
            let want_before = match case {
                "purged" => Some(map_of(&[("p", 1)])),
                _ => Some(map_of(&[("j", 1)])),
            };
            assert_eq!(before, want_before, "{case}");
            let last = put(&mut lp, 0, t, &x, "k", 2, keep);
            lp.peers[0].engine.revert(&last).unwrap().unwrap();
            assert_eq!(lp.peers[0].engine.get(&t, &x).unwrap(), before, "{case}");
        }
    }

    // A and C, a thing of A's that C may write, map aspect `x`, and a keep-history retention.
    fn two() -> (LocalPeer, osis_base::Tid, Ak, osis_schema::PurgeBy) {
        let (lp, (t, x, keep)) = LocalPeer::cached("undo::tests::two", || {
            let (lp, t, x, keep) = two_build();
            (lp, (t, x, keep))
        });
        (lp, t, x, keep)
    }

    fn two_build() -> (LocalPeer, osis_base::Tid, Ak, osis_schema::PurgeBy) {
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let [a, c] = [0, 1].map(|i| lp.peers[i].engine.tid());
        let keep = osis_schema::PurgeBy::Writer;
        let (t, _) = lp.peers[0].engine.create_with_admin(&a).unwrap();
        lp.hold(t);
        lp.peers[0].engine.grant(&t, &c, &ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        // history kept a day after replaced on `x:m.0` and `x:r.0`
        let day = osis_schema::History::Keep { until: None, after: Some(86_400_000) };
        let mut setting = ct::RetentionSetting::of(Ak::new("x:m.0").unwrap(), day);
        setting.rules.insert(Ak::new("x:r.0").unwrap(), ct::RetentionEntry { history: Some(day), ..Default::default() });
        let mut m = Mutation::new();
        m.set(t, &ct::RETENTION, &setting).unwrap();
        lp.peers[0].commit(m).unwrap();
        lp.sync_all().unwrap();
        lp.advance(10);
        (lp, t, Ak::new("x:m.0").unwrap(), keep)
    }

    // A removes entry `k` keeping history and undoes the removal.
    fn remove_k(lp: &mut LocalPeer, t: osis_base::Tid, x: &Ak, keep: osis_schema::PurgeBy) -> crate::error::Result<Option<osis_base::CommitId>> {
        lp.advance(10);
        let mut m = Mutation::new();
        m.op(t, x, PathOp { path: Vec::new(), op: Op::Remove(Value::Str("k".into())) }).unwrap().purge_by(t, x, keep).unwrap();
        let rm = lp.peers[0].commit(m).unwrap().unwrap();
        lp.peers[0].engine.revert(&rm)
    }

    // A removes entry `k` of `x:n.0`, which no setting keeps yet, then a setting keeps it a
    // millisecond (`two`'s rules plus `x:n.0`), and that passes: the parts the removal replaced
    // are out of history, the removal live and kept, so only a kept part superseding them lets
    // its undo restore (spec/history.md §14). The undo.
    fn remove_k_then_keep(lp: &mut LocalPeer, t: osis_base::Tid, x: &Ak, keep: osis_schema::PurgeBy) -> crate::error::Result<Option<osis_base::CommitId>> {
        lp.advance(10);
        let mut m = Mutation::new();
        m.op(t, x, PathOp { path: Vec::new(), op: Op::Remove(Value::Str("k".into())) }).unwrap().purge_by(t, x, keep).unwrap();
        let rm = lp.peers[0].commit(m).unwrap().unwrap();
        lp.advance(10);
        let day = osis_schema::History::Keep { until: None, after: Some(86_400_000) };
        let mut setting = ct::RetentionSetting::of(Ak::new("x:m.0").unwrap(), day);
        setting.rules.insert(Ak::new("x:r.0").unwrap(), ct::RetentionEntry { history: Some(day), ..Default::default() });
        setting.rules.insert(Ak::new("x:n.0").unwrap(), ct::RetentionEntry { history: Some(osis_schema::History::Keep { until: None, after: Some(1) }), ..Default::default() });
        let mut m = Mutation::new();
        m.set(t, &ct::RETENTION, &setting).unwrap();
        lp.peers[0].commit(m).unwrap();
        lp.advance(10);
        lp.peers[0].engine.revert(&rm)
    }

    // spec/history.md §14: a part out of history is excused by a snapshot reaching it only
    // while the snapshot is in accessible history itself, alike whether or not the node holds the part.
    // C puts `k` (after writing `j` in its own delta, when `live`) and snapshots; A, holding C's
    // put or only the snapshot, removes `k`, and a setting comes after, so the put is out of
    // history: the undo writes `k` back from the snapshot while `j` keeps it live (with the put's
    // header held, only the snapshot's reach excuses it), and is `NotKept` once the removal
    // replaced all of the snapshot.
    #[test]
    fn unkept_snapshot_without_its_writers() {
        for (live, headers) in [(true, true), (true, false), (false, true), (false, false)] {
            let (mut lp, t, _, keep) = two();
            let x = Ak::new("x:n.0").unwrap();
            if live {
                let mut m = Mutation::new();
                m.set(t, &x, &map_of(&[("j", 1)])).unwrap();
                lp.peers[1].commit(m).unwrap().unwrap();
                lp.advance(10);
            }
            let mut m = Mutation::new();
            m.op(t, &x, PathOp { path: vec![osis_crdt::PathSeg::Key(Value::Str("k".into()))], op: Op::Put(Value::Int(2)) }).unwrap();
            let d = lp.peers[1].commit(m).unwrap().unwrap();
            lp.advance(10);
            lp.peers[1].engine.snapshot(&t, &x).unwrap().unwrap();
            for pk in lp.packages_for(1, 0).unwrap() {
                if headers || pk.id != d {
                    lp.deliver(0, &pk).unwrap();
                }
            }
            let r = remove_k_then_keep(&mut lp, t, &x, keep);
            if live {
                r.unwrap().unwrap();
                assert_eq!(lp.peers[0].engine.get(&t, &x).unwrap(), Some(map_of(&[("j", 1), ("k", 2)])), "headers {headers}");
            } else {
                assert!(matches!(r, Err(Error::NotKept(_))), "headers {headers}");
            }
        }
    }

    // spec/crdt.md §4.6 (exactly the writes of invalid deltas are removed), spec/history.md §12
    // Forgetting: a commit known only for a part dropped as invalid, kept or forgotten,
    // stands for nothing an undo may have replaced. A puts `k` keeping history; R, a
    // reader of the thing, writes `x` past its rules; A drops it invalid, forgets it, and still
    // undoes its removal of `k`.
    #[test]
    fn invalid_commit_blocks_no_undo() {
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let a = lp.peers[0].engine.tid();
        let keep = osis_schema::PurgeBy::Writer;
        let (t, _) = lp.peers[0].engine.create_with_admin(&a).unwrap();
        lp.hold(t);
        let r = lp.peers[1].engine.tid();
        lp.peers[0].engine.grant(&t, &r, &ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        let x = Ak::new("x:m.0").unwrap();
        let day = osis_schema::History::Keep { until: None, after: Some(86_400_000) };
        let mut m = Mutation::new();
        m.set(t, &ct::RETENTION, &ct::RetentionSetting::of(x.clone(), day)).unwrap();
        lp.peers[0].commit(m).unwrap();
        let mut m = Mutation::new();
        m.set(t, &x, &Value::Map([(Value::Str("k".into()), Value::Int(1))].into_iter().collect())).unwrap().purge_by(t, &x, keep).unwrap();
        lp.peers[0].commit(m).unwrap().unwrap();
        lp.sync_all().unwrap();
        lp.advance(10);
        let mut m = Mutation::new();
        m.op(t, &x, PathOp { path: vec![osis_crdt::PathSeg::Key(Value::Str("j".into()))], op: Op::Put(Value::Int(2)) }).unwrap();
        let bad = lp.peers[1].engine.commit_hostile(m).unwrap().unwrap();
        let bytes = lp.peers[1].engine.take_forged(&bad).unwrap();
        lp.peers[0].receive(&bytes, Vec::new()).unwrap();
        let e = &mut lp.peers[0].engine;
        assert!(e.kept_invalid(&bad) && e.forgettable(&bad).unwrap(), "R's commit known for an invalid part only");
        e.forget_commits(&[bad]).unwrap();
        remove_k(&mut lp, t, &x, keep).unwrap().unwrap();
    }

    // Delivers `from`'s commits `to` peer `to`, `id` without its parts on `leave`'s thing (held
    // as missing there).
    fn deliver_leaving(lp: &mut LocalPeer, from: usize, to: usize, id: osis_base::CommitId, leave: osis_base::Tid) {
        for pk in lp.packages_for(from, to).unwrap() {
            let bytes = if pk.id == id {
                let b = osis_commit::CommitBlob::decode(&pk.bytes).unwrap();
                osis_commit::rewrite(&b, |ai| b.header.aspects[ai].tid == leave).encode()
            } else {
                pk.bytes.clone()
            };
            lp.peers[to].receive(&bytes, pk.blobs.clone()).unwrap();
        }
    }

    // A and B, things of A's that B may write, register aspects `x` and `y`.
    fn writable(n: usize) -> (LocalPeer, Vec<osis_base::Tid>, Ak, Ak) {
        let (lp, (ts, x, y)) = LocalPeer::cached(&format!("undo::tests::writable/{n}"), || {
            let (lp, ts, x, y) = writable_build(n);
            (lp, (ts, x, y))
        });
        (lp, ts, x, y)
    }

    fn writable_build(n: usize) -> (LocalPeer, Vec<osis_base::Tid>, Ak, Ak) {
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let [a, b] = [0, 1].map(|i| lp.peers[i].engine.tid());
        let ts: Vec<_> = (0..n).map(|_| lp.peers[0].engine.create_with_admin(&a).unwrap().0).collect();
        for t in &ts {
            lp.hold(*t);
        }
        // history kept a day after replaced on every aspect: only kept writes are undone
        let day = osis_schema::History::Keep { until: None, after: Some(86_400_000) };
        let setting = ct::RetentionSetting { default: Some(ct::RetentionEntry { history: Some(day), ..Default::default() }), ..Default::default() };
        for t in &ts {
            lp.peers[0].engine.grant(t, &b, &ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None }).unwrap();
            let mut m = Mutation::new();
            m.set(*t, &ct::RETENTION, &setting).unwrap();
            lp.peers[0].commit(m).unwrap();
        }
        lp.sync_all().unwrap();
        lp.advance(10);
        (lp, ts, Ak::new("x:r.0").unwrap(), Ak::new("y:r.0").unwrap())
    }

    // spec/history.md §14: an undo reverts every part of the commit or there is none, alike at
    // every node. T writes `x` on P and `y` on Q; B holds T's part on Q as missing. A's undo
    // reverts both; B's is `NotKept`, never an undo of `x` alone, until the part arrives.
    #[test]
    fn undo_needs_every_part_held() {
        let (mut lp, ts, x, y) = writable(2);
        let (p, q) = (ts[0], ts[1]);
        let mut m = Mutation::new();
        m.set(p, &x, &Value::Int(1)).unwrap().set(q, &y, &Value::Int(1)).unwrap();
        let t = lp.peers[0].commit(m).unwrap().unwrap();
        deliver_leaving(&mut lp, 0, 1, t, q);
        lp.advance(10);
        let b = &mut lp.peers[1].engine;
        assert!(matches!(b.revert(&t), Err(Error::NotKept(_))), "B holds T's part on Q as missing");
        assert!(matches!(b.check_revertible(&t), Err(Error::NotKept(_))));
        assert_eq!(b.get(&p, &x).unwrap(), Some(Value::Int(1)), "nothing reverted");
        lp.sync(0, 1).unwrap();
        lp.peers[1].engine.check_revertible(&t).unwrap();
        let a = &mut lp.peers[0].engine;
        a.revert(&t).unwrap().unwrap();
        assert_eq!((a.get(&p, &x).unwrap(), a.get(&q, &y).unwrap()), (None, None));
    }

    // spec/history.md §14, spec/crdt.md §8: a snapshot holds an expiring delta's writes
    // gone, so reaching it excuses nothing. A writes `j`; C puts `k` (expiring or not) and
    // snapshots the map (kept: `j` lives in it); A removes `k`, and a setting comes after, so
    // C's put is out of history: the undo writes `k` back from the snapshot only where `k` does
    // not expire.
    #[test]
    fn snapshot_excuses_no_expiring_part() {
        for expiring in [false, true] {
            let (mut lp, t, _, keep) = two();
            let x = Ak::new("x:n.0").unwrap();
            let mut m = Mutation::new();
            m.set(t, &x, &map_of(&[("j", 1)])).unwrap().purge_by(t, &x, keep).unwrap();
            lp.peers[0].commit(m).unwrap().unwrap();
            lp.sync(0, 1).unwrap();
            lp.advance(10);
            let mut m = Mutation::new();
            m.op(t, &x, PathOp { path: vec![osis_crdt::PathSeg::Key(Value::Str("k".into()))], op: Op::Put(Value::Int(2)) }).unwrap();
            if expiring {
                m.expires(t, &x, Time(1_800_000_000_000)).unwrap();
            }
            lp.peers[1].commit(m).unwrap().unwrap();
            lp.advance(10);
            lp.peers[1].engine.snapshot(&t, &x).unwrap().unwrap();
            lp.sync(1, 0).unwrap();
            let r = remove_k_then_keep(&mut lp, t, &x, keep);
            if expiring {
                assert!(matches!(r, Err(Error::NotKept(_))));
            } else {
                r.unwrap().unwrap();
                assert_eq!(lp.peers[0].engine.get(&t, &x).unwrap(), Some(map_of(&[("j", 1), ("k", 2)])));
            }
        }
    }
}

