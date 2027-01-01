//! Revert, an undo commit (spec/history.md §14), of a durable or an ephemeral commit alike:
//! stacks, scopes and redo live in the `osis` crate (`held_commits`). An undo commit's deltas
//! come from osis-crdt's `undo` against the current state and the state before the undone commit
//! as accessible history gives it (`kept_before`): never from a body held but out of history, so
//! whether an undo works and what it writes is alike at every node holding the same commits. It
//! reverts every part of the commit or none: `NotKept` where a part is not in history
//! (`bounds::in_history`) or not held, and where it replaced what history does not tell
//! (`history_tells`), so an undo never empties what it cannot restore.

pub(crate) mod touch;

use crate::engine::write::{Asked, CommitPlan, Resolved, build_and_apply, settle};
use crate::engine::{Core, Engine, Mutation, Owned, Tx};
use crate::ephemeral::Written;
use crate::error::{Error, Result};
use osis_commit::{Decoded, Form, Header, Kind};
use osis_base::{ActorId, Ak, CommitId, Role, Tid, Ts};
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

/// The valid parts of `(tid, ak)` ordered before `at` whose headers are held, oldest first, each
/// as `(ts, commit, part index)`.
fn parts_before(core: &Core, tid: &Tid, ak: &Ak, at: (Ts, CommitId)) -> Vec<(Ts, CommitId, usize)> {
    let ids = core.ix.by_aspect.get(&(*tid, ak.clone())).into_iter().flatten().filter(|x| **x < at);
    ids.filter_map(|(ts, c)| core.ix.commits.get(c).and_then(|m| m.aspect(tid, ak).filter(|ci| m.valid_at(*ci))).map(|ci| (*ts, *c, ci))).collect()
}

/// Whether part `ci` of `c` is held and in accessible history at wall ms `now`.
fn kept(tx: &mut Tx<'_>, c: &CommitId, ci: usize, now: u64) -> Result<bool> {
    Ok(tx.core.ix.commits.get(c).is_some_and(|m| m.holds(ci)) && crate::retention::bounds::in_history(tx, c, ci, now)?)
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
    /// Those of `seen` read at positions alone: what else they write is not joined.
    at_places: BTreeSet<CommitId>,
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
        if kept(tx, &c, ci, now)? {
            let delta = tx.core.ix.commits.get(&c).is_some_and(|m| !m.view.kind.is_compaction());
            let at = match read.filter(|x| x.found_by_dot()) {
                Some(x) if crate::apply::stored_page_index(tx, &c, ci)?.is_some() => Some(x),
                _ => None,
            };
            let f = match at {
                Some(x) => {
                    let (f, held) = crate::apply::held_part_at(tx, &c, ci, x)?;
                    self.at_places.insert(c);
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
    let mut b = Before { at, f: Fragment::default(), floor: None, seen: BTreeSet::new(), at_places: BTreeSet::new() };
    for p in touch::candidates(tx.core, tid, ak, &need).range(..at).rev() {
        if !b.add(tx, tid, ak, *p, now, Some(delta))? {
            break;
        }
    }
    strip(tx.core, &mut b.f);
    // the composites above: struct fields and enum cases down from the root
    let composite = |s: &osis_crdt::Place| matches!(s, osis_crdt::Place::Field(_) | osis_crdt::Place::Case(_));
    let above: BTreeSet<&[osis_crdt::Place]> = need.iter().flat_map(|p| (0..p.len()).filter_map(|i| p.get(..i)).filter(|a| a.iter().all(composite))).collect();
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
            // Invariant: what is read at `delta`'s places alone says nothing of whether `a` is present
            if b.at_places.remove(&p.1) {
                b.seen.remove(&p.1);
            }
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
    let mut b = Before { at, f: Fragment::default(), floor: None, seen: BTreeSet::new(), at_places: BTreeSet::new() };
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
        if kept(tx, &c, ci, now)?
            && let Some(d) = crate::apply::held_part(tx, &c, ci)?
        {
            f.join(d.into_fragment());
        }
    }
    strip(tx.core, &mut f);
    Ok(f)
}

/// Whether accessible history tells what `undone`, the part on `a` of commit `h` (ID `id`),
/// replaced, `pre` the state before it as history gives it (spec/history.md §14 What an undo
/// needs). By stamps, settings and history alone:
/// - what was replaced at `h`'s `ts` is in history still, and none of it is still to be fetched;
/// - where the aspect has had history since before the thing was made, every delta before it was
///   in history; else what it replaced must have been written in history
///   (`osis_crdt::tells_before`);
/// - no delta purged on replace lies between that and it.
fn history_tells(tx: &mut Tx<'_>, h: &Header, id: &CommitId, a: &osis_commit::AspectEntry, undone: &Undone<'_>, pre: &Fragment, now: u64) -> Result<bool> {
    if !osis_crdt::restores(undone) {
        return Ok(true);
    }
    let (k, at) = ((a.tid, a.ak.clone()), (h.ts, *id));
    let history = crate::retention::history::of(tx.core, &a.tid, &a.ak);
    let Some(since) = history.since().filter(|_| history.leaves(h.ts, Some(h.ts)) > now) else { return Ok(false) };
    touch::ensure(tx, &a.tid, &a.ak)?;
    if touch::missing_before(tx.core, &a.tid, &a.ak, since, at) {
        return Ok(false);
    }
    let ix = &tx.core.ix;
    let made = ix.by_aspect.get(&(a.tid, CREATED.name())).and_then(|s| s.iter().next().map(|x| x.0));
    if made.is_none_or(|t| t < since) && !osis_crdt::tells_before(undone, pre) {
        return Ok(false);
    }
    // a register's write, as a reset, leaves nothing older standing
    let reset = match pre {
        Fragment::Register(_) => pre.written(),
        _ => pre.reset(),
    }
    .map(|s| s.ts);
    let hidden = |ts: Ts| ts < h.ts && reset.is_none_or(|r| ts > r);
    let marked = ix.on_replace.get(&k).into_iter().flatten().any(|(ts, c)| hidden(*ts) && ix.commits.get(c).is_some_and(|m| m.aspect(&a.tid, &a.ak).is_some_and(|ai| m.valid_at(ai))));
    Ok(!marked && !ix.forgotten.get(&k).is_some_and(|ts| hidden(*ts)))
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
    // a value held from an expiring snapshot alone (no delta of it known: an actor granted
    // without history) lives as long as its longest-lived carrier (spec/crdt.md §4.7)
    if let Some(t) = carried.iter().filter(|(_, o)| o.owns(d)).map(|(t, _)| *t).max() {
        return Some(t);
    }
    match d.src.author().kind() {
        osis_crdt::SourceKind::Session(s) if ak.ephemeral() && !core.own_plain(&s.nonce) => Some(0),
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

/// The expiry of an undo's delta writing back values that expire at `copies` (`None`: never;
/// spec/history.md §14). A delta ends whole, so the undo is refused while they differ: taking the
/// earliest would make a lasting value expire with the copy. Once the sooner ones have expired
/// nothing of theirs is written back and it goes through.
pub(crate) fn copy_expiry(copies: &Copies) -> Result<Option<u64>> {
    let mut it = copies.iter();
    match (it.next(), it.next()) {
        (Some(a), Some(b)) => {
            let at = |e: &Option<u64>| e.map_or("never".to_string(), |t| format!("at {t}"));
            Err(Error::Clash(format!("this undo writes back into one aspect values expiring {} and {}, and one write of it expires whole: it cannot be undone while both stand", at(a), at(b))))
        }
        (a, _) => Ok(a.copied().flatten()),
    }
}

/// Builds and applies the undo commit of `target` (spec/history.md §14), in its class (an
/// ephemeral commit's undo is a memory commit), signed by `by` at `level`. `confined`: every write it makes is held to what
/// this client of the node may do (`Engine::revert_as`).
/// `Misuse("nothing to undo")` when it writes nothing (`undo_writes`).
pub(crate) fn undo_in(tx: &mut Tx<'_>, target: CommitId, (by, level): (osis_crypto::ActingSecrets, Role), ts: Option<Ts>, confined: Option<ActorId>) -> Result<CommitId> {
    let ts = ts.unwrap_or_else(|| tx.core.next_ts());
    let Some((deltas, form)) = undo_writes(tx, target, by.by().actor, ts)? else { return Err(Error::Misuse("nothing to undo")) };
    // roles: its own commit applies only if valid here, as at every receiver (`apply_local`)
    if let Some(client) = confined {
        crate::engine::acting::check_undo(tx, client, &deltas)?;
    }
    let plan = CommitPlan { kind: Kind::Content, ts, form, creates: Default::default(), purge: Vec::new(), undoes: Some(target), list: None, by, level, role: None, own_cover: false };
    build_and_apply(tx, plan, deltas)
}

/// The writes of `target`'s undo by actor `by`, stamped `ts`, with the form they are in; `None` when it writes
/// nothing (everything it wrote was superseded since). Each ends with the writes it copies back,
/// refused while those expire differently (`copy_expiry`). By the node root in this open's session, like any content
/// commit of its (spec/commits.md §3); an ephemeral one copying back expiring values alone in the expiring
/// session, both kinds in commit form (spec/crdt.md §2.1).
/// `NotKept` when a part is not in accessible history (`undone_parts`) or replaced what history does
/// not tell (`history_tells`).
fn undo_writes(tx: &mut Tx<'_>, target: CommitId, by: ActorId, ts: Ts) -> Result<Option<(Vec<Resolved>, Form)>> {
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
        let undone = Undone { delta: &delta, source: &source, range: CounterRange { lo: a.lo, hi: a.hi } };
        if !history_tells(tx, &h, &target, &a, &undone, &pre, wall)? {
            return Err(Error::NotKept(target));
        }
        #[cfg(debug_assertions)]
        let whole = if compared() { Some(osis_base::costs::paused(|| kept_all(tx, &a.tid, &a.ak, (h.ts, target), &strip))?) } else { None };
        parts.push(Undoing { a, delta, source, pre, carried, #[cfg(debug_assertions)] whole });
    }
    let session = by == tx.core.me();
    let mut form = if session { Form::Session(tx.core.session.nonce) } else { Form::Commit };
    let deltas = loop {
        let deltas = inverse(tx, &parts, by, ts, form)?;
        let ends = deltas.iter().filter(|d| d.settled.expires.is_some()).count();
        let want = match ends {
            _ if !session || !memory || deltas.is_empty() => form,
            0 => Form::Session(tx.core.session.nonce),
            n if n == deltas.len() => Form::Session(tx.core.expiring.nonce),
            _ => Form::Commit,
        };
        if want == form {
            break deltas;
        }
        form = want;
    };
    if deltas.is_empty() {
        return Ok(None);
    }
    Ok(Some((deltas, form)))
}

/// The parts of content commit `target` its undo inverts, each with its delta and its writer's
/// source. Left out: one invalid here, a signal's (it reads absent before and after), a `purge.0`
/// part (it only places a request, and a purge is never undone, spec/history.md §8) and every part
/// on a thing the commit mints, its creation record included: the undo writes nothing on those
/// (spec/history.md §14), so the thing leaves the closure once the strong to it is reverted. Every
/// other part is reverted, or there is no undo (`NotKept`): it is not
/// received yet; or it is not in accessible history at the undo's `ts` (`bounds::in_history`) or
/// its body is gone (purged, expired).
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
        if !m.valid_at(ai) {
            continue;
        }
        if m.missing(ai) {
            return Err(Error::NotKept(*target));
        }
        if m.body_gone(ai) || !crate::retention::bounds::in_history(tx, target, ai, now)? {
            return Err(Error::NotKept(*target));
        }
        let Some(Decoded::Delta(d)) = crate::apply::held_part(tx, target, ai)? else { return Err(Error::Corrupt("content part held without its delta")) };
        let source = h.form.own_source(h.author(), *target);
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

/// The undo's deltas of `parts` in `form`, each as its thing's setting says (`settle`) but ending
/// with what it copies back, never by its key's default (spec/history.md §14): the undone commit
/// may have overridden that, and undoing it must not need what it did not.
fn inverse(tx: &mut Tx<'_>, parts: &[Undoing], by: ActorId, ts: Ts, form: Form) -> Result<Vec<Resolved>> {
    let own = form.own_source(by, CommitId([0; 32]));
    let mut deltas = Vec::new();
    let mut next = 1u64;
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
            let lo = match form {
                Form::Commit => next,
                Form::Session(n) => tx.txn.counter(&a.tid, &a.ak, &n)?,
            };
            let empty = Fragment::default();
            let state = tx.core.states.get(&(a.tid, a.ak.clone())).and_then(Option::as_ref).unwrap_or(&empty);
            let w = Writer::new(ts, own.clone(), lo).keyed_removals(osis_schema::core_types::is_role_aspect(a.ak.as_str()));
            let core = &*tx.core;
            let expiry = |d: &Dot| copied_expiry(core, &a.tid, &a.ak, carried, d);
            let out = undo_expiring(w, &undone, state, pre.clone(), schema.as_deref(), &a.ak, ts.wall_ms().0, &expiry)?;
            #[cfg(debug_assertions)]
            if let Some(whole) = &p.whole {
                let w = Writer::new(ts, own.clone(), lo).keyed_removals(osis_schema::core_types::is_role_aspect(a.ak.as_str()));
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
            next = r.hi;
            // tests: a writer predating the undo expiry rule (spec/history.md §14)
            let expires = if tx.core.faults.skip_writer_rules { None } else { copy_expiry(&e)? };
            let (core, memory, own) = (&*tx.core, tx.txn.is_memory(), Default::default());
            let as_key = settle(core, &own, memory, Kind::Content, ts, &a.tid, &a.ak, schema.as_deref(), false, Asked { expires: expires.map(Some), ..Asked::default() })?;
            let settled = settle(core, &own, memory, Kind::Content, ts, &a.tid, &a.ak, None, false, Asked { purge_by: Some(as_key.purge_by), expires: expires.map(Some), ..Asked::default() })?;
            deltas.push(Resolved { tid: a.tid, ak: a.ak.clone(), fragment: f, lo: r.lo, hi: r.hi, settled, replaces: None, original_floor: 0, snapshot: None, chunks: Vec::new() });
        }
    }
    Ok(deltas)
}

/// The schema an undo writes `ak` under, so its writes take the aspect's purge-by and expiry
/// defaults as any write of it does: the registered one, else the core schema for a core key.
fn schema_of(core: &Core, ak: &Ak) -> Option<std::sync::Arc<osis_schema::Schema>> {
    core.schemas.get(ak.as_str()).cloned().or_else(|| osis_schema::core_types::is_core_key(ak.as_str()).then(|| std::sync::Arc::new(osis_schema::core_schema().clone())))
}

/// A held commit as the `osis` commit query reads it: its signed header.
#[derive(Clone, Debug)]
pub struct HeldCommit {
    pub id: CommitId,
    pub header: std::sync::Arc<osis_commit::Header>,
}

impl Engine {
    /// Reverts `target` (any held content commit; spec/history.md §14: an undo commit). `None` if
    /// there is nothing to write; `NotKept` (`Error`) when a part is not in accessible history or
    /// its inverse needs content no accessible history holds; `Clash` if its writes cannot share a commit.
    pub fn revert(&mut self, target: &CommitId) -> Result<Option<CommitId>> {
        match self.revert_commit(*target, None)? {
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
        self.check_revert(*c)
    }

    /// `check_revertible` for a client's revert too: whom it is by changes nothing of whether it writes.
    pub(crate) fn check_revert(&mut self, c: CommitId) -> Result<bool> {
        let memory = self.core.ix.commits.get(&c).is_some_and(|m| m.view.memory);
        // a read stamps nothing: the clock is not stepped
        let ts = self.core.peek_ts();
        self.read(|tx| tx.in_class(memory, |tx| undo_writes(tx, c, tx.core.me(), ts)).map(|w| w.is_some()))
    }

    /// Reverts commit `id`, durable or ephemeral, by an undo commit of its class (spec/history.md §14): as `by`, or as the
    /// actor any write there would be by.
    pub fn revert_commit(&mut self, id: CommitId, by: Option<ActorId>) -> Result<Reverted> {
        self.revert_inner(id, by, None)
    }

    /// `revert_commit`; `confined`: held to this client's roles on every write it really makes
    /// (`Engine::revert_as`), before anything applies.
    pub(crate) fn revert_inner(&mut self, c: CommitId, by: Option<ActorId>, confined: Option<ActorId>) -> Result<Reverted> {
        let memory = self.core.ix.commits.get(&c).is_some_and(|m| m.view.memory);
        let ts = self.core.next_ts();
        let done = self.run(|tx| {
            let mut m = Mutation::new();
            m.undo(c);
            (m.author, m.confined) = (by, confined);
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
                touches.then_some(HeldCommit { id, header })
            })
            .collect()
    }
}
