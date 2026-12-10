//! Paged states (notes/local-store.md, Units). A state keeps its large collections (a page or
//! more of elements), at any depth below struct fields, enum payloads and map entries, as pages of
//! consecutive root elements in the aspect's table, the rest as a skeleton in the unit. The
//! store's B+tree is the index: a page's row key is its collection's set ID and the
//! order-preserving bytes of its first dot, so the page holding a dot is the last row at or below
//! it (`table_rank`, `table_nth`), and a map key's entries and a set value's elements are found
//! through an index (set ID, keyed hash of the key or value under a node-local secret, dot). In
//! memory a state is loaded lazily: the skeleton first, then the pages a read, write or join
//! needs (`ensure_*`), or all of them (`load_all`) where the whole state is needed.

use super::state::{decode, encode};
use super::{clear_table, scan_table};
use crate::error::{Error, Result};
use crate::retention::Killed;
use osis_base::{Ak, Tid, Value};
use osis_crdt::{Changes, Dot, Eid, Encoding, Fragment, PagedTouch, PathSeg, Paths, PlaceBlock, PlaceDiff, PlaceMisses, PlaceRow, PlaceTop, SeqPlace, SourceKind, Step};
use osis_store::{Shred, Table, Transaction};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range as Span;

/// Encoded bytes per local page, about; a collection above it pages, a page grown past twice
/// it splits. A write decodes and rewrites the pages it touches (and an unpaged collection
/// whole), so this is what a one-element write costs at most. Performance switch: at 0 every
/// element is a page of its own (a row and its overhead each), at infinity a write rewrites
/// its whole state. Above the store's inline limit (a quarter of its 8 KiB page), so a page
/// write leaves its neighbours' leaf alone.
const PAGE_BYTES: usize = 3 * 1024;
/// The aspect table holding its state pages.
const STATE_TABLE: u8 = 0;
/// The aspect table holding the index of its paged maps (by key) and sets (by value).
const KEY_TABLE: u8 = 1;
/// The aspect table holding the placement of its paged sequences (`write_placement`).
const PLACE_TABLE: u8 = 2;
/// The unit state tag of a paged state (`state::stored`).
pub const TAG: i64 = 1;

/// A path with the keys of its entry steps (to rebuild an entry's key from a page alone).
type KeyedPath = Vec<(Step, Option<Value>, Option<osis_crdt::Stamp>)>;

/// The range of a page: its first dot (`None`: the collection's first page) and the next page's.
type Range = (Option<Dot>, Option<Dot>);

/// A paged collection.
#[derive(Clone, Debug)]
struct PageSet {
    id: u32,
    /// The index's hash key (`Core::key_salt`).
    salt: [u8; 32],
    /// Invariant: `keyed(state, steps)` of the whole state as of this set's last write. The
    /// skeleton drops a record reduced to nothing (`Fragment::reduced`), so a record on the path
    /// holding only paged content keeps its creation here alone (`Fragment::wrap` gives it back
    /// to each page): every write of this set takes it again from the joined state, which holds
    /// it through a loaded page (`ensure_touch` loads one for each set touched; `write_touched`,
    /// `join_reset`), else a creation arriving after the content is lost to the store. Another
    /// set below the same record may lag a creation a later write brought: loading joins every
    /// set's path, and a creation leaves the state only by a reset the skeleton keeps (loading
    /// prunes it again) or with its record (a whole rewrite).
    path: KeyedPath,
    enc: Encoding,
    /// Pages in the in-memory state: row key -> range.
    loaded: BTreeMap<Vec<u8>, Range>,
    /// Every page of the set is loaded.
    whole: bool,
    /// A sequence's stored placement.
    place: Place,
    /// Its block list's group rows as stored, by first block ID (`write_place` writes those
    /// that change).
    groups: BTreeMap<u64, Vec<u8>>,
    /// A change of the sequence may be under way (`ensure_touch`, until `write_touched`): the
    /// stored placement may no longer be the records' (`place_whole` leaves it).
    pending: bool,
    /// Its placement is missing or damaged, to be laid out anew by the next transaction that
    /// writes the state, at its end (`unplaced`, `rebuild_placement`): a read never writes.
    relay: bool,
}

impl PageSet {
    /// A set with no page loaded and its placement not read.
    fn new(id: u32, salt: [u8; 32], path: KeyedPath, enc: Encoding) -> PageSet {
        PageSet { id, salt, path, enc, loaded: BTreeMap::new(), whole: false, place: Place::Unread, groups: BTreeMap::new(), pending: false, relay: false }
    }
    fn prefix(&self) -> Vec<u8> {
        self.id.to_be_bytes().to_vec()
    }
    /// The end of the set's rows: the next set's prefix.
    fn end(&self) -> [u8; 4] {
        self.id.saturating_add(1).to_be_bytes()
    }
    fn row_key(&self, first: Option<&Dot>) -> Vec<u8> {
        let mut k = self.prefix();
        if let Some(d) = first {
            dot_key(d, &mut k);
        }
        k
    }
    /// The loaded page holding `d`, if any.
    fn loaded_page(&self, d: &Dot) -> Option<(&Vec<u8>, &Range)> {
        let k = self.row_key(Some(d));
        let (pk, r) = self.loaded.range(..=k.clone()).next_back()?;
        r.1.as_ref().is_none_or(|hi| d < hi).then_some((pk, r))
    }
    /// A key just past `d`'s row key: the page holding `d` is the last row below it.
    fn past(&self, d: &Dot) -> Vec<u8> {
        [self.row_key(Some(d)), vec![0]].concat()
    }
    /// The stored placement as held, if read and present.
    fn stored(&self) -> Option<&SeqPlace> {
        match &self.place {
            Place::Held(p) => Some(p),
            _ => None,
        }
    }
    /// Notes the stored placement missing or damaged: laid out anew by the next transaction
    /// writing the state.
    fn lose_place(&mut self) {
        self.place = Place::Missing;
        self.relay = true;
    }
}

/// The paged collections of a state (keyed by path) and which of their pages are loaded.
#[derive(Clone, Debug)]
pub struct StatePages {
    sets: BTreeMap<Vec<Step>, PageSet>,
    paths: Paths,
    /// What the running read may still load of the state (`Tx::bound`, set by `Tx::with_pages`).
    pub(crate) bound: Bound,
}

impl StatePages {
    /// The paths below a paged collection's elements (what its pages reduce).
    fn nested(&self, p: &[Step]) -> Paths {
        below(&self.paths, p)
    }
    /// Notes no page loaded (the state reduced to its skeleton).
    fn unload(&mut self) {
        for set in self.sets.values_mut() {
            set.loaded.clear();
            set.whole = false;
        }
    }
    /// The paths of the paged collections.
    pub fn paths(&self) -> &Paths {
        &self.paths
    }
    /// Whether every page is loaded.
    pub fn whole(&self) -> bool {
        self.sets.values().all(|s| s.whole)
    }
    /// How many collections are paged.
    #[cfg(test)]
    pub fn sets(&self) -> usize {
        self.sets.len()
    }
}

/// The paths of `paths` strictly below `p`, relative to it.
fn below(paths: &Paths, p: &[Step]) -> Paths {
    Paths { here: false, next: paths.below(p).map(|x| x.next.clone()).unwrap_or_default() }
}

/// What a bounded read may still hold of the states it loads (`Tx::bound`); `None`: unbounded
/// (every write and join: what they load is bounded by the commits they apply).
pub type Bound = Option<Budget>;

/// A bounded read's bound and what it may still hold of it, in bytes.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    of: usize,
    left: usize,
}

impl Budget {
    /// The budget of a read holding at most `max` bytes.
    pub fn new(max: usize) -> Budget {
        Budget { of: max, left: max }
    }
}

/// Decodes a stored piece of a state (a unit, a body, a page) of `stored` bytes under `bound`:
/// refused before decoding when its bytes exceed what is left, then charged the greater of its
/// bytes and its decode (`Fragment::approx_bytes`, as a link is, notes/decode-bounds.md), so a
/// read holds at most its bound plus one piece. Past the bound: `PastBound`.
pub fn charge(bound: &mut Bound, stored: usize, decode: impl FnOnce() -> Result<Fragment>) -> Result<Fragment> {
    let past = |b: &Budget| Error::PastBound { bound: b.of };
    if let Some(b) = bound.as_ref().filter(|b| stored > b.left) {
        return Err(past(b));
    }
    let f = decode()?;
    if let Some(b) = bound {
        b.left = b.left.checked_sub(stored.max(f.approx_bytes())).ok_or_else(|| past(b))?;
    }
    Ok(f)
}

/// What joining a delta can change in a paged state (`None`: write whole).
pub type Touch = Option<PagedTouch>;

/// What joining `delta` can change in a state with page index `idx`.
pub fn touch_of(delta: &Fragment, idx: Option<&StatePages>) -> Touch {
    delta.touched_paths(&idx?.paths)
}

// ---- encodings

/// Order-preserving bytes of a dot (spec/crdt.md §2.2: source kind, source bytes, counter; a
/// `Derived(d)` dot `i` orders as `(d.source, d.ctr, i)`): fixed-width parts, so byte order is
/// dot order.
fn dot_key(d: &Dot, out: &mut Vec<u8>) {
    match d.src.kind() {
        SourceKind::Session(s) => {
            out.push(0);
            out.extend_from_slice(&s.to_bytes());
        }
        SourceKind::Commit(c) => {
            out.push(1);
            out.extend_from_slice(&c.0);
        }
        SourceKind::Derived(x) => dot_key(x, out),
    }
    out.extend_from_slice(&d.ctr.to_be_bytes());
}

use super::records::{dot_of, dot_value};

fn opt_dot_value(d: Option<&Dot>) -> Value {
    d.map_or(Value::List(Vec::new()), dot_value)
}

fn opt_dot_of(v: &Value) -> Result<Option<Dot>> {
    match v {
        Value::List(x) if x.is_empty() => Ok(None),
        v => dot_of(v).map(Some),
    }
}

fn path_value(p: &KeyedPath) -> Value {
    Value::List(
        p.iter()
            .map(|(s, k, c)| match s {
                Step::Field(id) => Value::List(vec![Value::Int(0), Value::uint(*id)]),
                Step::Case(id) => Value::List(vec![Value::Int(1), Value::uint(*id)]),
                Step::Entry(id) => Value::List(vec![
                    Value::Int(2),
                    dot_value(&id.dot),
                    k.clone().map_or(Value::List(Vec::new()), |k| Value::List(vec![k])),
                    Value::List(c.iter().map(|c| Value::uint(c.ts.to_u64())).collect()),
                ]),
            })
            .collect(),
    )
}

fn path_of(v: &Value) -> Result<KeyedPath> {
    let bad = || Error::Corrupt("state page path");
    let Value::List(steps) = v else { return Err(bad()) };
    let n = |x: &i64| u64::try_from(*x).map_err(|_| bad());
    steps
        .iter()
        .map(|s| match s {
            Value::List(x) => match x.as_slice() {
                [Value::Int(0), Value::Int(id)] => Ok((Step::Field(n(id)?), None, None)),
                [Value::Int(1), Value::Int(id)] => Ok((Step::Case(n(id)?), None, None)),
                [Value::Int(2), d, Value::List(k)] => Ok((Step::Entry(Eid::new(dot_of(d)?, k.first().cloned())), k.first().cloned(), None)),
                [Value::Int(2), d, Value::List(k), Value::List(c)] => {
                    let d = dot_of(d)?;
                    let created = match c.as_slice() {
                        [] => None,
                        [Value::Int(ts)] => Some(osis_crdt::Stamp::new(osis_base::Ts::from_u64(n(ts)?).ok_or_else(bad)?, d.src.clone(), d.ctr)),
                        _ => return Err(bad()),
                    };
                    Ok((Step::Entry(Eid::new(d, k.first().cloned())), k.first().cloned(), created))
                }
                _ => Err(bad()),
            },
            _ => Err(bad()),
        })
        .collect()
}

fn steps(p: &KeyedPath) -> Vec<Step> {
    p.iter().map(|(s, _, _)| s.clone()).collect()
}

/// Unit state of a paged state: `[1, skeleton, [[set ID, path, encoding]*]]`.
/// Unpaged states start `[bytes, ...]`.
fn unit_state(skeleton: &Fragment, idx: &StatePages) -> Result<Vec<u8>> {
    let sets = idx.sets.values().map(|s| Value::List(vec![Value::uint(u64::from(s.id)), path_value(&s.path), Value::uint(u64::from(s.enc.id()))])).collect();
    Ok(osis_base::encode(&Value::List(vec![Value::Int(TAG), Value::Bytes(encode(skeleton)?), Value::List(sets)])))
}

/// A page row: `[first dot or [], next page's first dot or [], page]`.
fn page_row(r: &Range, p: &Fragment) -> Result<Vec<u8>> {
    Ok(osis_base::encode(&Value::List(vec![opt_dot_value(r.0.as_ref()), opt_dot_value(r.1.as_ref()), Value::Bytes(encode(p)?)])))
}

/// A page row decoded under `bound` (`charge`).
fn charge_row(bound: &mut Bound, row: &[u8]) -> Result<(Range, Fragment)> {
    let mut range = (None, None);
    let p = charge(bound, row.len(), || {
        let (r, p) = parse_page_row(row)?;
        range = r;
        Ok(p)
    })?;
    Ok((range, p))
}

fn parse_page_row(b: &[u8]) -> Result<(Range, Fragment)> {
    let lim = osis_base::Limits::new(osis_base::format::MAX_OBJECT_DEPTH, b.len());
    let v = osis_base::decode(b, &lim).map_err(|_| Error::Corrupt("state page"))?;
    let Value::List(items) = v else { return Err(Error::Corrupt("state page")) };
    let [lo, hi, Value::Bytes(p)] = items.as_slice() else { return Err(Error::Corrupt("state page")) };
    Ok(((opt_dot_of(lo)?, opt_dot_of(hi)?), decode(p)?))
}

/// An index row of a paged map or set: set ID, the hash of the key or value (a link as its
/// content hash's bytes: equal values give equal rows, spec/data-model.md §6), the element's
/// dot.
fn key_row(set: &PageSet, k: &Value, d: Option<&Dot>) -> Vec<u8> {
    let mut out = set.id.to_be_bytes().to_vec();
    let ident = super::large::map_links(k, &|l| Value::Bytes(l.hash.to_vec()));
    out.extend_from_slice(&osis_base::hash::keyed_hash(&set.salt, &osis_base::encode(&ident)));
    if let Some(d) = d {
        out.extend_from_slice(&osis_base::encode(&dot_value(d)));
    }
    out
}

// ---- loading

/// Opens a paged state: its skeleton and index, no page loaded yet.
pub fn open(unit_state: &[u8], salt: &[u8; 32]) -> Result<(Fragment, StatePages)> {
    let bad = || Error::Corrupt("state");
    let lim = osis_base::Limits::new(osis_base::format::MAX_OBJECT_DEPTH, unit_state.len());
    let v = osis_base::decode(unit_state, &lim).map_err(|_| bad())?;
    let Value::List(items) = v else { return Err(bad()) };
    let [Value::Int(t), Value::Bytes(skel), Value::List(list)] = items.as_slice() else { return Err(bad()) };
    if *t != TAG {
        return Err(bad());
    }
    let f = decode(skel)?;
    let mut idx = StatePages { sets: BTreeMap::new(), paths: Paths::default(), bound: None };
    for x in list {
        let Value::List(x) = x else { return Err(bad()) };
        let [Value::Int(id), p, Value::Int(enc)] = x.as_slice() else { return Err(bad()) };
        let path = path_of(p)?;
        let enc = u64::try_from(*enc).ok().and_then(Encoding::from_id).ok_or_else(bad)?;
        let s = steps(&path);
        idx.paths.insert(&s);
        idx.sets.insert(s, PageSet::new(u32::try_from(*id).map_err(|_| bad())?, *salt, path, enc));
    }
    Ok((f, idx))
}

fn table(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak) -> Result<Table> {
    txn.table(tid, ak, STATE_TABLE)?.ok_or(Error::Corrupt("state pages missing"))
}

/// Joins one page row into `f` and notes it loaded.
fn join_row(f: &mut Fragment, set: &mut PageSet, bound: &mut Bound, key: Vec<u8>, row: &[u8]) -> Result<()> {
    if set.loaded.contains_key(&key) {
        return Ok(());
    }
    // counted: scale tests read the number of pages loaded
    let _s = osis_base::costs::span("state page load");
    let (range, p) = charge_row(bound, row)?;
    if set.row_key(range.0.as_ref()) != key {
        return Err(Error::Corrupt("state page key"));
    }
    // a page's records are the sequence's own, not a change its placement follows: detached
    // while it joins, then attached again with the page covered (any other cached placement of
    // a sequence held in part goes)
    let at = steps(&set.path);
    let pl = if is_seq(set) {
        f.at_steps_mut(&at).and_then(|x| {
            let c = x.seq_place_cached();
            x.set_seq_place(None);
            c
        })
    } else {
        None
    };
    f.join(Fragment::wrap(&set.path, p));
    set.loaded.insert(key, range);
    if let Some(pl) = pl.filter(SeqPlace::is_partial) {
        attach(f, set, Some(pl));
    }
    Ok(())
}

/// Loads every page not loaded yet: the whole state.
pub fn load_all(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &mut StatePages, f: &mut Fragment) -> Result<()> {
    if idx.whole() {
        return Ok(());
    }
    let t = table(txn, tid, ak)?;
    for set in idx.sets.values_mut() {
        ensure_set(txn, tid, ak, t, set, &mut idx.bound, f)?;
    }
    Ok(())
}

/// Whether a collection is paged inside another's elements (its path runs through pages).
fn nested(idx: &StatePages) -> bool {
    idx.sets.keys().any(|p| idx.sets.keys().any(|q| q.len() < p.len() && p.starts_with(q)))
}

/// Loads the page of `set` holding `d` (the last row at or below it).
fn ensure_dot(txn: &mut Transaction<'_>, t: Table, set: &mut PageSet, bound: &mut Bound, f: &mut Fragment, d: &Dot) -> Result<()> {
    if set.whole || set.loaded_page(d).is_some() {
        return Ok(());
    }
    let (k, v) = row_below(txn, t, &set.past(d))?;
    if !k.starts_with(&set.prefix()) {
        return Err(Error::Corrupt("state page missing"));
    }
    join_row(f, set, bound, k, &v)
}

/// The last row of `t` below `key`, the read recorded as that row's alone: a set's pages
/// partition its dots and each row holds its range up to the next page's first dot
/// (`page_row`), so a page split, merge or one added past it rewrites or removes the row found
/// whenever the row holding `key`'s dot changes; a write of another page moves no reader here.
fn row_below(txn: &mut Transaction<'_>, t: Table, key: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
    let found = osis_base::memo::unrecorded(|| -> Result<Option<osis_store::KeyValue>> {
        let below = txn.table_rank(t, key)?;
        match below.checked_sub(1) {
            Some(i) => Ok(txn.table_nth(t, i)?),
            None => Ok(None),
        }
    })?;
    let (k, _) = found.ok_or(Error::Corrupt("state page missing"))?;
    let v = txn.table_get(t, &k)?.ok_or(Error::Corrupt("state page missing"))?;
    Ok((k, v))
}

/// Loads the pages of `set` holding the elements from `a` to `b` (dot order).
fn ensure_span(txn: &mut Transaction<'_>, t: Table, set: &mut PageSet, bound: &mut Bound, f: &mut Fragment, a: &Dot, b: &Dot) -> Result<()> {
    ensure_dot(txn, t, set, bound, f, a)?;
    if set.whole || b <= a {
        return Ok(());
    }
    let (from, end) = (set.past(a), set.past(b));
    scan_table(txn, t, &from, Some(&end), |k, v| join_row(f, set, bound, k, &v))
}

/// Loads the first page of `set` (it holds records as long as the collection is paged:
/// records are never dropped but by a whole rewrite, which lays the pages out again).
fn ensure_first(txn: &mut Transaction<'_>, t: Table, set: &mut PageSet, bound: &mut Bound, f: &mut Fragment) -> Result<()> {
    let k = set.prefix();
    if set.whole || set.loaded.contains_key(&k) {
        return Ok(());
    }
    let v = txn.table_get(t, &k)?.ok_or(Error::Corrupt("first state page missing"))?;
    join_row(f, set, bound, k, &v)
}

/// Loads every page of `set`.
fn ensure_set(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, t: Table, set: &mut PageSet, bound: &mut Bound, f: &mut Fragment) -> Result<()> {
    if set.whole {
        return Ok(());
    }
    let (start, end) = (set.prefix(), set.end());
    scan_table(txn, t, &start, Some(&end), |k, v| join_row(f, set, bound, k, &v))?;
    if !set.loaded.contains_key(&start) {
        return Err(Error::Corrupt("first state page missing"));
    }
    set.whole = true;
    if is_seq(set) {
        place_whole(txn, tid, ak, set, f)?;
    }
    Ok(())
}

/// Loads the pages joining a delta touches (`touch_of`): those holding its dots (a sequence's:
/// the pages its records span), and for a paged sequence what its placement's follow of the
/// join needs (a dry run, `Fragment::dry_follow`, loading what it misses, until it follows or has done about one pass of work; the
/// placement is then attached to the sequence, which the join follows).
pub fn ensure_touch(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &mut StatePages, f: &mut Fragment, touch: &PagedTouch) -> Result<bool> {
    let t = table(txn, tid, ak)?;
    for (p, dots) in &touch.elems {
        let Some(set) = idx.sets.get_mut(p) else { return Ok(false) };
        if is_seq(set) {
            set.pending = true;
            if set.whole {
                continue;
            }
            for pair in dots.chunks(2) {
                if let (Some(a), Some(b)) = (pair.first(), pair.last()) {
                    ensure_span(txn, t, set, &mut idx.bound, f, a, b)?;
                }
            }
        } else {
            for d in dots {
                ensure_dot(txn, t, set, &mut idx.bound, f, d)?;
            }
        }
        // a page joins the set's keyed path into `f`, which `write_touched` takes again: a
        // delta reaching the set without elements (a `W`) would otherwise drop its creations
        if set.loaded.is_empty() {
            ensure_first(txn, t, set, &mut idx.bound, f)?;
        }
        if let Some(d) = touch.seqs.get(p) {
            prefetch(txn, tid, ak, t, set, &mut idx.bound, f, d)?;
        }
    }
    // every record of the values whose read the join may move (`PagedTouch::values`), through
    // the value index; also those the state's records of the delta's dots name (`dot_values`: a
    // map's keys, as a key-erased removal names none and resets every record of its dot; a set's
    // values holding references, as a copy the join replaces may name others)
    let paths: BTreeSet<&Vec<Step>> = touch.values.keys().chain(touch.elems.keys()).collect();
    for p in paths {
        let Some(set) = idx.sets.get_mut(p) else { return Ok(false) };
        let mut vs: BTreeSet<Value> = touch.values.get(p).into_iter().flatten().cloned().collect();
        if let Some(m) = f.at_steps(p) {
            vs.extend(touch.elems.get(p).into_iter().flatten().flat_map(|d| m.dot_values(d)).cloned());
        }
        for v in &vs {
            for d in key_dots(txn, tid, ak, set, v)? {
                ensure_dot(txn, t, set, &mut idx.bound, f, &d)?;
            }
        }
    }
    Ok(true)
}

/// Loads what following the join of `d` into the paged sequence `set` needs into its stored
/// placement and the pages, and attaches the placement (none if missing).
#[allow(clippy::too_many_arguments)]
fn prefetch(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, t: Table, set: &mut PageSet, bound: &mut Bound, f: &mut Fragment, d: &Fragment) -> Result<()> {
    let Some(mut pl) = held(txn, tid, ak, set)? else { return Ok(()) };
    let Some(pt) = txn.table(tid, ak, PLACE_TABLE)? else { return Ok(()) };
    let _s = osis_base::costs::span("placement prefetch");
    let at = steps(&set.path);
    // a dry run stops at its first miss, so a delta touching many places takes as many runs;
    // each costs its plans and follow work, the runs before the latest about one whole pass's at
    // most (the join repeats the latest's), then the join drops the placement (laid out anew, a
    // whole pass)
    let budget = pl.len().max(1024);
    let mut runs = Runs::default();
    loop {
        pl.cover(cover_of(set));
        let Some(s) = f.at_steps(&at) else { break };
        s.dry_follow(d, &pl);
        let m = pl.misses();
        runs.next(m.work);
        if !m.any() || runs.past(budget) {
            break;
        }
        if !absorb_into(txn, t, pt, set, bound, f, &mut pl, &m)? {
            break;
        }
    }
    hold(f, set, pl);
    Ok(())
}

/// The dots of key `k`'s entries in the paged map `set`, or of value `k`'s elements in the paged
/// set `set` (a superset: the index is never pruned).
fn key_dots(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, set: &PageSet, k: &Value) -> Result<Vec<Dot>> {
    let Some(t) = txn.table(tid, ak, KEY_TABLE)? else { return Ok(Vec::new()) };
    let start = key_row(set, k, None);
    // every row of the key: the dot after the prefix is a CBOR array (first byte below 0xff)
    let end = [start.as_slice(), &[0xff]].concat();
    let mut out = Vec::new();
    scan_table(txn, t, &start, Some(&end), |key, _| {
        let Some(tail) = key.get(start.len()..) else { return Ok(()) };
        let lim = osis_base::Limits::new(8, tail.len());
        let v = osis_base::decode(tail, &lim).map_err(|_| Error::Corrupt("state key index"))?;
        out.push(dot_of(&v)?);
        Ok(())
    })?;
    Ok(out)
}

/// Loads what reading or writing at `path` (op path segments) needs: the pages of the map keys
/// along it (through the key index), the element a sequence index steps into (`walk`), and at its
/// end everything paged below, or, not `below`, only the records of the key it ends at (an entry
/// holding only paged collections is restored by the first page of one, `ensure_first`).
/// `Ok(false)`: not addressable that way (load whole).
pub fn ensure_path(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &mut StatePages, f: &mut Fragment, path: &[PathSeg], below: bool) -> Result<bool> {
    let t = table(txn, tid, ak)?;
    let at = walk(txn, tid, ak, t, idx, f, path)?;
    if !below {
        for p in at.iter().filter(|p| matches!(p.last(), Some(Step::Entry(_)))) {
            if let Some(q) = idx.sets.keys().find(|k| k.starts_with(p)).cloned()
                && let Some(set) = idx.sets.get_mut(&q)
            {
                ensure_first(txn, t, set, &mut idx.bound, f)?;
            }
        }
        return Ok(true);
    }
    // everything paged at or below the positions reached
    for p in at {
        let below: Vec<Vec<Step>> = idx.sets.keys().filter(|k| k.starts_with(&p)).cloned().collect();
        for q in below {
            if let Some(set) = idx.sets.get_mut(&q) {
                ensure_set(txn, tid, ak, t, set, &mut idx.bound, f)?;
            }
        }
    }
    Ok(true)
}

/// The positions `path` (op path segments) reaches, as steps from the root, with the pages of
/// the map keys along it loaded (through the key index) and, of a sequence it indexes into, the
/// element's block and page through the stored placement (attached; without one every page).
fn walk(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, t: Table, idx: &mut StatePages, f: &mut Fragment, path: &[PathSeg]) -> Result<Vec<Vec<Step>>> {
    // positions reached so far, as steps from the root
    let mut at: Vec<Vec<Step>> = vec![Vec::new()];
    for seg in path {
        let mut next = Vec::new();
        for p in at {
            // a field step into a map reads its integer key (`Fragment::read_at`)
            let map = idx.sets.get(&p).map_or(matches!(f.at_steps(&p), Some(Fragment::Map(_))), |s| s.enc == Encoding::Map);
            let key;
            let seg = match seg {
                PathSeg::Field(id) if map && let Ok(i) = i64::try_from(*id) => {
                    key = PathSeg::Key(Value::Int(i));
                    &key
                }
                seg => seg,
            };
            let paged = idx.sets.contains_key(&p);
            if paged {
                let Some(set) = idx.sets.get_mut(&p) else { continue };
                // the first page restores the entries leading here (the skeleton reduced them
                // away) even when the key has none: a write then finds the collection
                ensure_first(txn, t, set, &mut idx.bound, f)?;
                match seg {
                    // a key of a map; a value of a set (`op_paths` of an op by value)
                    PathSeg::Key(k) if is_keyed(set) => {
                        let ds = key_dots(txn, tid, ak, set, k)?;
                        for d in &ds {
                            ensure_dot(txn, t, set, &mut idx.bound, f, d)?;
                        }
                    }
                    // an element of a sequence: through its stored placement
                    PathSeg::Index(i) if is_seq(set) && !set.whole => {
                        if !step_index(txn, tid, ak, t, set, &mut idx.bound, f, &p, *i..i.saturating_add(1))? {
                            ensure_set(txn, tid, ak, t, set, &mut idx.bound, f)?;
                        }
                    }
                    _ => ensure_set(txn, tid, ak, t, set, &mut idx.bound, f)?,
                }
            }
            match seg {
                PathSeg::Field(id) => next.push([p.clone(), vec![Step::Field(*id)]].concat()),
                PathSeg::Case(id) => next.push([p.clone(), vec![Step::Case(*id)]].concat()),
                PathSeg::Key(k) => {
                    // the key's live entries loaded so far, and the entries the skeleton reduced
                    // away that lead to paged collections (their keys are on the sets' paths)
                    if let Some(Fragment::Map(m)) = f.at_steps(&p) {
                        next.extend(m.live(k).into_iter().map(|(d, _)| [p.clone(), vec![Step::Entry(d.clone())]].concat()));
                    }
                    for set in idx.sets.values() {
                        if set.path.len() > p.len()
                            && set.path.iter().zip(&p).all(|((s, _, _), q)| s == q)
                            && let Some((s @ Step::Entry(_), Some(key), _)) = set.path.get(p.len())
                            && key == k
                        {
                            let q = [p.clone(), vec![s.clone()]].concat();
                            if !next.contains(&q) {
                                next.push(q);
                            }
                        }
                    }
                    // the key-erased records of those dots: a record's read joins its dot's
                    // (spec/crdt.md §5.6)
                    let dots: Vec<Dot> = next.iter().filter(|q| q.starts_with(&p)).filter_map(|q| match q.get(p.len()) {
                        Some(Step::Entry(id)) if id.key.is_some() => Some(id.dot.clone()),
                        _ => None,
                    }).collect();
                    for d in dots {
                        let q = [p.clone(), vec![Step::Entry(Eid::erased(d))]].concat();
                        let held = matches!(f.at_steps(&p), Some(Fragment::Map(_))) && f.at_steps(&q).is_some();
                        if (held || idx.sets.keys().any(|x| x.starts_with(&q))) && !next.contains(&q) {
                            next.push(q);
                        }
                    }
                }
                // a list element's content is never paged apart from its list
                PathSeg::Index(_) => {}
            }
        }
        at = next;
    }
    Ok(at)
}

// ---- a stored state read a page at a time (spec/crdt.md §8)

/// A paged state's pages as stored, served a page at a time to `osis_crdt::page_view` (the
/// snapshot encoder and sweep, `osis_crdt::each_piece`). Holds the row keys of each collection
/// it read, never a page past the call that read it. Each page served is charged against what
/// its bound leaves (`charge`): a page asked for by index starts a piece, one by dot (a key's
/// records elsewhere, an outer collection's record) is charged to the piece under way. A store
/// error is kept for `take_err` (the reader sees a page error).
pub struct StoredPages<'t, 's> {
    txn: &'t mut Transaction<'s>,
    tid: Tid,
    ak: Ak,
    t: Table,
    idx: &'t StatePages,
    rows: BTreeMap<Vec<Step>, Vec<Vec<u8>>>,
    bound: Bound,
    piece: Bound,
    err: Option<Error>,
}

impl<'t, 's> StoredPages<'t, 's> {
    /// The pages of `(tid, ak)`, each piece read within `bound`.
    pub fn new(txn: &'t mut Transaction<'s>, tid: &Tid, ak: &Ak, idx: &'t StatePages, bound: Bound) -> Result<StoredPages<'t, 's>> {
        let t = table(txn, tid, ak)?;
        Ok(StoredPages { txn, tid: *tid, ak: ak.clone(), t, idx, rows: BTreeMap::new(), bound, piece: bound, err: None })
    }

    /// The store error a failed call kept.
    pub fn take_err(&mut self) -> Option<Error> {
        self.err.take()
    }

    fn set(&self, p: &[Step]) -> Result<&PageSet> {
        self.idx.sets.get(p).ok_or(Error::Corrupt("state page set"))
    }

    fn rows(&mut self, p: &[Step]) -> Result<&Vec<Vec<u8>>> {
        if !self.rows.contains_key(p) {
            let idx = self.idx;
            let set = idx.sets.get(p).ok_or(Error::Corrupt("state page set"))?;
            let rows = set_rows(self.txn, self.t, set)?;
            self.rows.insert(p.to_vec(), rows);
        }
        self.rows.get(p).ok_or(Error::Corrupt("state page set"))
    }

    /// A stored page row, charged to the piece.
    fn read(&mut self, row: &[u8]) -> Result<osis_crdt::StoredPage> {
        // counted: scale tests read the pages a reader reads
        let _s = osis_base::costs::span("state page read");
        let ((lo, hi), frag) = charge_row(&mut self.piece, row)?;
        Ok(osis_crdt::StoredPage { lo, hi, frag })
    }

    /// Page `i` of the collection at `p` as stored, with its range: a new piece.
    fn row(&mut self, p: &[Step], i: usize) -> Result<osis_crdt::StoredPage> {
        let key = self.rows(p)?.get(i).cloned().ok_or(Error::Corrupt("state page"))?;
        let row = self.txn.table_get(self.t, &key)?.ok_or(Error::Corrupt("state page"))?;
        self.piece = self.bound;
        self.read(&row)
    }

    /// The page of the collection at `p` holding `d`.
    fn row_of(&mut self, p: &[Step], d: &Dot) -> Result<osis_crdt::StoredPage> {
        let set = self.set(p)?;
        let (key, prefix) = (set.past(d), set.prefix());
        let (k, row) = row_below(self.txn, self.t, &key)?;
        if !k.starts_with(&prefix) {
            return Err(Error::Corrupt("state page missing"));
        }
        self.read(&row)
    }

    fn keep<T>(&mut self, r: Result<T>) -> std::result::Result<T, osis_crdt::Error> {
        r.map_err(|e| {
            self.err = Some(e);
            osis_crdt::Error::Page(osis_crdt::PageError::Storage)
        })
    }
}

impl osis_crdt::PageWalk for StoredPages<'_, '_> {
    fn pages(&mut self, path: &[Step]) -> std::result::Result<usize, osis_crdt::Error> {
        let r = self.rows(path).map(Vec::len);
        self.keep(r)
    }
    fn page(&mut self, path: &[Step], i: usize) -> std::result::Result<osis_crdt::StoredPage, osis_crdt::Error> {
        let r = self.row(path, i);
        self.keep(r)
    }
    fn keyed(&mut self, path: &[Step]) -> std::result::Result<osis_crdt::KeyedPath, osis_crdt::Error> {
        let r = self.set(path).map(|s| s.path.clone());
        self.keep(r)
    }
    fn page_of(&mut self, path: &[Step], d: &Dot) -> std::result::Result<osis_crdt::StoredPage, osis_crdt::Error> {
        let r = self.row_of(path, d);
        self.keep(r)
    }
    fn dots_of(&mut self, path: &[Step], k: &Value) -> std::result::Result<Vec<Dot>, osis_crdt::Error> {
        let r = match self.idx.sets.get(path) {
            Some(set) => key_dots(self.txn, &self.tid, &self.ak, set, k),
            None => Err(Error::Corrupt("state page set")),
        };
        self.keep(r)
    }
}

// ---- placement of paged sequences (spec/crdt.md §6)
//
// A paged sequence keeps its placement (`osis_crdt::SeqPlace`: every node in order, hidden ones
// included, with its depth, parent and grant, in blocks with their visible counts and least
// depths, and a dot → block map in chunks by dot) in the aspect's placement table:
// - top (`set ‖ 0`): `[cap, map entries, [waiting dot*], [broken-cycle dot*], [group*],
//   newest]`, the groups by first block ID in order, newest `[ts, dot]` a stamp at or above
//   every position write's, or `[]`;
// - group (`set ‖ 0 ‖ u64 first block ID`): `[[block ID, rows, shown, least depth, shift
//   step]*]`, the blocks in order from the first and from each block whose ID is a multiple of
//   `GROUP` (so a block added or removed changes its own group's row alone), a block's depth
//   shift the sum of its and every earlier block's steps (so a subtree moving by depth changes
//   the rows at its ends alone);
// - block (`set ‖ 1 ‖ u64 ID`): `[[source*], [row*]]`, a row `[source, ctr, span or n, flags,
//   parent, depth]` (flags: 1 created, 2 parent is HEAD, 4 shown, 8 a chain of `n` creations
//   each the only child of the one before; parent `[]` or `[source, ctr]`);
// - chunk list (`set ‖ 2`): `[[source*], [[source, ctr]*]]`, the first dots of the dot map's
//   chunks after the first;
// - chunk (`set ‖ 3 ‖ 0` the first, `set ‖ 3 ‖ 1 ‖ dot key` the others): `[[source*], [[source,
//   ctr, n, block ID]*]]` (`n` consecutive counters in one block).
// A session reads the top and chunk list once, then the blocks and chunks an operation misses
// (`SeqPlace::from_top`, `fill`): a join follows the placement attached to the sequence held in
// part (`ensure_touch` loads what a dry run of it misses first), an op by index resolves through
// it (`attach_ops`, `absorb`), a read by index reads its blocks (`seq_range`); `write_touched`
// writes what the join changed (`SeqPlace::diff`). A join or write it cannot follow (a reset, a
// strip, a rebuild fallback, a miss) removes the top (`invalidate_placement`), and the
// transaction laying it out anew at its end from the whole sequence (`unplaced`,
// `rebuild_placement`); a read by index finding none or a damaged one reads the sequence whole
// (`Ranged::Damaged`) and leaves the layout to the next transaction writing the state. So it is
// exact whenever present, and a read never writes. Rebuildable: the unit tag names its
// rules.

/// Blocks per group row of the block list, on average: a group starts at each block whose ID is
/// a multiple of it.
const GROUP: usize = 32;

/// The page target of `set`'s pages.
fn is_seq(set: &PageSet) -> bool {
    matches!(set.enc, Encoding::List | Encoding::Text)
}

/// Whether `set` pages a map or set: its keys or values are indexed (`KEY_TABLE`).
fn is_keyed(set: &PageSet) -> bool {
    matches!(set.enc, Encoding::Map | Encoding::Set)
}

/// A paged sequence's stored placement, as far as this session knows it.
#[derive(Clone, Debug, Default)]
enum Place {
    /// Not read yet.
    #[default]
    Unread,
    /// Missing, damaged or removed: a read by index lays it out anew.
    Missing,
    /// As stored, loaded in part.
    Held(SeqPlace),
}

/// A placement row key: kind 0 the top, 1 a block, 2 the chunk list, 3 a chunk, 4 a group
/// (next to the top: an edit writes both).
fn place_key(set: &PageSet, kind: u8, id: u64) -> Vec<u8> {
    let mut k = set.prefix();
    k.push(if kind == 4 { 0 } else { kind });
    if matches!(kind, 1 | 4) {
        k.extend_from_slice(&id.to_be_bytes());
    }
    k
}

/// The key of the dot-map chunk starting at `lo` (`None`: the first).
fn chunk_key(set: &PageSet, lo: Option<&Dot>) -> Vec<u8> {
    let mut k = place_key(set, 3, 0);
    match lo {
        None => k.push(0),
        Some(d) => {
            k.push(1);
            dot_key(d, &mut k);
        }
    }
    k
}

/// The sources of a row, written once each.
#[derive(Default)]
struct Srcs {
    list: Vec<Value>,
    at: std::collections::HashMap<osis_crdt::Source, usize>,
}

impl Srcs {
    fn of(&mut self, s: &osis_crdt::Source) -> Value {
        if let Some(i) = self.at.get(s) {
            return Value::uint(*i as u64);
        }
        let i = self.list.len();
        let v = match dot_value(&Dot::new(s.clone(), 0)) {
            Value::List(mut x) if !x.is_empty() => x.swap_remove(0),
            v => v,
        };
        self.list.push(v);
        self.at.insert(s.clone(), i);
        Value::uint(i as u64)
    }
    fn dot(&mut self, d: &Dot) -> Value {
        Value::List(vec![self.of(&d.src), Value::uint(d.ctr)])
    }
    fn row(self, items: Vec<Value>) -> Vec<u8> {
        osis_base::encode(&Value::List(vec![Value::List(self.list), Value::List(items)]))
    }
}

/// A row's sources and items (`None`: damaged).
fn parse_srcs(b: &[u8]) -> Option<(Vec<osis_crdt::Source>, Vec<Value>)> {
    let [Value::List(srcs), Value::List(items)] = <[Value; 2]>::try_from(decode_row(b)?).ok()? else { return None };
    let srcs = srcs.into_iter().map(|s| dot_of(&Value::List(vec![s, Value::Int(0)])).ok().map(|d| d.src)).collect::<Option<Vec<_>>>()?;
    Some((srcs, items))
}

fn src_at(srcs: &[osis_crdt::Source], v: &Value) -> Option<osis_crdt::Source> {
    let Value::Int(i) = v else { return None };
    srcs.get(usize::try_from(*i).ok()?).cloned()
}

fn dot_at(srcs: &[osis_crdt::Source], v: &Value) -> Option<Dot> {
    let Value::List(x) = v else { return None };
    let [s, Value::Int(c)] = x.as_slice() else { return None };
    Some(Dot::new(src_at(srcs, s)?, u64::try_from(*c).ok()?))
}

fn decode_row(b: &[u8]) -> Option<Vec<Value>> {
    let lim = osis_base::Limits::new(osis_base::format::MAX_OBJECT_DEPTH, b.len());
    match osis_base::decode(b, &lim).ok()? {
        Value::List(x) => Some(x),
        _ => None,
    }
}

fn int(v: &Value) -> Option<i64> {
    match v {
        Value::Int(x) => Some(*x),
        _ => None,
    }
}

fn block_row(rows: &[PlaceRow]) -> Vec<u8> {
    let mut t = Srcs::default();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(r) = rows.get(i) {
        // a chain: each next row a creation, the only child of the one before
        let mut n = 1;
        if r.span == 1 && r.created {
            while let (Some(x), Some(p)) = (rows.get(i + n), rows.get(i + n - 1)) {
                let next = x.span == 1 && x.created && !x.head && x.shown == r.shown && x.dot.src == p.dot.src && p.dot.ctr.checked_add(1) == Some(x.dot.ctr) && x.parent.as_ref() == Some(&p.dot) && x.depth == p.depth + 1;
                if !next {
                    break;
                }
                n += 1;
            }
        }
        let flags = u64::from(r.created) | (u64::from(r.head) << 1) | (u64::from(r.shown) << 2) | (u64::from(n > 1) << 3);
        let parent = r.parent.as_ref().map_or(Value::List(Vec::new()), |p| t.dot(p));
        out.push(Value::List(vec![t.of(&r.dot.src), Value::uint(r.dot.ctr), Value::uint(if n > 1 { n as u64 } else { r.span }), Value::uint(flags), parent, Value::Int(r.depth)]));
        i += n;
    }
    t.row(out)
}

fn parse_block(b: &[u8]) -> Option<Vec<PlaceRow>> {
    let (srcs, items) = parse_srcs(b)?;
    let mut out = Vec::new();
    for it in items {
        let Value::List(x) = it else { return None };
        let [s, Value::Int(ctr), Value::Int(n), Value::Int(flags), parent, Value::Int(depth)] = x.as_slice() else { return None };
        let (ctr, n, flags) = (u64::try_from(*ctr).ok()?, u64::try_from(*n).ok().filter(|n| *n >= 1)?, u64::try_from(*flags).ok().filter(|f| *f < 16)?);
        let dot = Dot::new(src_at(&srcs, s)?, ctr);
        ctr.checked_add(n)?;
        let parent = match parent {
            Value::List(p) if p.is_empty() => None,
            p => Some(dot_at(&srcs, p)?),
        };
        let (created, head, shown) = (flags & 1 != 0, flags & 2 != 0, flags & 4 != 0);
        if flags & 8 == 0 {
            out.push(PlaceRow { dot, span: n, created, parent, head, shown, depth: *depth });
            continue;
        }
        if !created || out.len() as u64 + n > 1 << 20 {
            return None;
        }
        let mut prev: Option<Dot> = None;
        for k in 0..n {
            let d = Dot::new(dot.src.clone(), ctr + k);
            let parent = if k == 0 { parent.clone() } else { prev.clone() };
            out.push(PlaceRow { dot: d.clone(), span: 1, created, parent, head: head && k == 0, shown, depth: depth.checked_add(i64::try_from(k).ok()?)? });
            prev = Some(d);
        }
    }
    Some(out)
}

fn chunk_row(e: &[(Dot, usize)]) -> Vec<u8> {
    let mut t = Srcs::default();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some((d, b)) = e.get(i) {
        let mut n = 1;
        while let Some((x, c)) = e.get(i + n) {
            if c != b || x.src != d.src || d.ctr.checked_add(n as u64) != Some(x.ctr) {
                break;
            }
            n += 1;
        }
        out.push(Value::List(vec![t.of(&d.src), Value::uint(d.ctr), Value::uint(n as u64), Value::uint(*b as u64)]));
        i += n;
    }
    t.row(out)
}

fn parse_chunk(b: &[u8]) -> Option<Vec<(Dot, usize)>> {
    let (srcs, items) = parse_srcs(b)?;
    let mut out = Vec::new();
    for it in items {
        let Value::List(x) = it else { return None };
        let [s, Value::Int(ctr), Value::Int(n), Value::Int(b)] = x.as_slice() else { return None };
        let (src, ctr, n, b) = (src_at(&srcs, s)?, u64::try_from(*ctr).ok()?, u64::try_from(*n).ok().filter(|n| *n >= 1)?, usize::try_from(*b).ok()?);
        ctr.checked_add(n)?;
        if out.len() as u64 + n > 1 << 20 {
            return None;
        }
        out.extend((0..n).map(|k| (Dot::new(src.clone(), ctr + k), b)));
    }
    Some(out)
}

fn top_row(t: &PlaceTop, groups: &[(u64, Vec<u8>)]) -> Vec<u8> {
    let dots = |x: &[Dot]| Value::List(x.iter().map(dot_value).collect());
    let newest = t.newest.as_ref().map_or(Value::List(Vec::new()), |s| Value::List(vec![Value::uint(s.ts.to_u64()), dot_value(&s.dot)]));
    osis_base::encode(&Value::List(vec![Value::uint(t.cap as u64), Value::uint(t.map_len as u64), dots(&t.waiting), dots(&t.cyc), Value::List(groups.iter().map(|g| Value::uint(g.0)).collect()), newest]))
}

/// The group rows of `t` in order, by first block ID.
fn group_rows(t: &PlaceTop) -> Vec<(u64, Vec<u8>)> {
    let mut groups: Vec<(u64, Vec<Value>)> = Vec::new();
    let mut prev = 0i64;
    for b in &t.blocks {
        let step = b.shift.wrapping_sub(prev);
        prev = b.shift;
        let v = Value::List(vec![Value::uint(b.id as u64), Value::uint(b.len as u64), Value::uint(b.shown as u64), Value::Int(b.min), Value::Int(step)]);
        match groups.last_mut() {
            Some(g) if b.id % GROUP != 0 => g.1.push(v),
            _ => groups.push((b.id as u64, vec![v])),
        }
    }
    groups.into_iter().map(|(k, g)| (k, osis_base::encode(&Value::List(g)))).collect()
}

fn chunks_row(t: &PlaceTop) -> Vec<u8> {
    let mut s = Srcs::default();
    let items = t.chunks.iter().map(|d| s.dot(d)).collect();
    s.row(items)
}

/// The top and chunk list of a stored placement (`None`: damaged).
fn parse_top(top: &[u8], groups: &BTreeMap<u64, Vec<u8>>, chunks: &[u8]) -> Option<PlaceTop> {
    let row = decode_row(top)?;
    let [cap, map_len, Value::List(waiting), Value::List(cyc), Value::List(keys), Value::List(newest)] = <[Value; 6]>::try_from(row).ok()? else { return None };
    // the newest position write's stamp
    let newest = match newest.as_slice() {
        [] => None,
        [Value::Int(ts), d] => Some(osis_crdt::Stamp { ts: osis_base::Ts::from_u64(u64::try_from(*ts).ok()?)?, dot: dot_of(d).ok()? }),
        _ => return None,
    };
    let n = |v: &Value| int(v).and_then(|x| usize::try_from(x).ok());
    let dots = |x: &[Value]| x.iter().map(|d| dot_of(d).ok()).collect::<Option<Vec<_>>>();
    // the groups the top lists, each once, no other
    if keys.len() != groups.len() || keys.iter().collect::<BTreeSet<_>>().len() != keys.len() {
        return None;
    }
    let mut all = Vec::new();
    for k in &keys {
        all.extend(decode_row(groups.get(&u64::try_from(int(k)?).ok()?)?)?);
    }
    let mut prev = 0i64;
    let blocks = all
        .iter()
        .map(|b| match b {
            Value::List(x) => match x.as_slice() {
                [id, len, shown, Value::Int(min), Value::Int(d)] => {
                    prev = prev.wrapping_add(*d);
                    Some(PlaceBlock { id: n(id)?, len: n(len)?, shown: n(shown)?, min: *min, shift: prev })
                }
                _ => None,
            },
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    let (srcs, items) = parse_srcs(chunks)?;
    let chunks = items.iter().map(|d| dot_at(&srcs, d)).collect::<Option<Vec<_>>>()?;
    Some(PlaceTop { cap: n(&cap)?, map_len: n(&map_len)?, waiting: dots(&waiting)?, cyc: dots(&cyc)?, blocks, chunks, newest })
}

fn put_place(txn: &mut Transaction<'_>, pt: Table, key: Vec<u8>, block: bool, row: Vec<u8>) -> Result<()> {
    // counted: scale tests read the number of placement rows written
    let _s = osis_base::costs::span(if block { "placement block write" } else { "placement row write" });
    txn.table_put(pt, &key, row, Shred::No)?;
    Ok(())
}

/// The stored placement of the paged sequence `set`, read once per session (`None`: missing or
/// damaged).
fn held(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, set: &mut PageSet) -> Result<Option<SeqPlace>> {
    match &set.place {
        Place::Held(p) => return Ok(Some(p.clone())),
        Place::Missing => return Ok(None),
        Place::Unread => {}
    }
    let _s = osis_base::costs::span("placement open");
    let mut p = None;
    set.groups.clear();
    if let Some(pt) = txn.table(tid, ak, PLACE_TABLE)?
        && let (Some(top), Some(chunks)) = (txn.table_get(pt, &place_key(set, 0, 0))?, txn.table_get(pt, &place_key(set, 2, 0))?)
    {
        let (start, end) = (place_key(set, 4, 0), [set.prefix(), vec![1]].concat());
        let mut groups = BTreeMap::new();
        let mut ok = true;
        scan_table(txn, pt, &start, Some(&end), |k, v| {
            match k.get(start.len() - 8..).and_then(|x| <[u8; 8]>::try_from(x).ok()) {
                Some(id) => {
                    groups.insert(u64::from_be_bytes(id), v);
                }
                None => ok = false,
            }
            Ok(())
        })?;
        p = ok.then(|| parse_top(&top, &groups, &chunks)).flatten().and_then(|t| SeqPlace::from_top(&t));
        if p.is_some() {
            set.groups = groups;
        }
    }
    set.place = p.clone().map_or(Place::Missing, Place::Held);
    Ok(p)
}

/// Loads into `p` the blocks and chunks `m` names; `false` if a row is missing or damaged.
fn fill_place(txn: &mut Transaction<'_>, pt: Table, set: &PageSet, p: &mut SeqPlace, blocks: &[usize], chunks: &[Option<Dot>]) -> Result<bool> {
    for b in blocks {
        let _s = osis_base::costs::span("placement block load");
        let Some(rows) = txn.table_get(pt, &place_key(set, 1, *b as u64))?.as_deref().and_then(parse_block) else { return Ok(false) };
        if !p.fill(*b, rows) {
            return Ok(false);
        }
    }
    for c in chunks {
        let Some(e) = txn.table_get(pt, &chunk_key(set, c.as_ref()))?.as_deref().and_then(parse_chunk) else { return Ok(false) };
        if !p.fill_chunk(c.as_ref(), e) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The dot ranges of `set`'s loaded pages.
fn cover_of(set: &PageSet) -> Vec<(Option<Dot>, Option<Dot>)> {
    set.loaded.values().cloned().collect()
}

/// Notes `p` as `set`'s stored placement and attaches it.
fn hold(f: &mut Fragment, set: &mut PageSet, p: SeqPlace) {
    set.place = Place::Held(p.clone());
    attach(f, set, Some(p));
}

/// Attaches `p` to the sequence of `set` in `f`, its cover the pages loaded.
fn attach(f: &mut Fragment, set: &PageSet, p: Option<SeqPlace>) {
    if let Some(p) = &p {
        p.cover(cover_of(set));
    }
    if let Some(s) = f.at_steps_mut(&steps(&set.path)) {
        s.set_seq_place(p);
    }
}

/// Loads what `p` missed (blocks, chunks, the pages of records); `Ok(false)`: give up (a row
/// damaged, or every record looked at).
#[allow(clippy::too_many_arguments)]
fn absorb_into(txn: &mut Transaction<'_>, t: Table, pt: Table, set: &mut PageSet, bound: &mut Bound, f: &mut Fragment, p: &mut SeqPlace, m: &PlaceMisses) -> Result<bool> {
    if m.all || !fill_place(txn, pt, set, p, &m.blocks, &m.chunks)? {
        return Ok(false);
    }
    for (a, b) in &m.recs {
        ensure_span(txn, t, set, bound, f, a, b)?;
    }
    Ok(true)
}

/// Writes the placement `cur` of `set`: what changed against `old` (the placement as stored,
/// which `cur` descends from), else all of it (`cur` loaded whole). `false`: neither fits.
fn write_place(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, set: &mut PageSet, cur: &SeqPlace, old: Option<&SeqPlace>, shred: Shred) -> Result<bool> {
    let _s = osis_base::costs::span("placement write");
    let top = cur.top();
    let pt = txn.create_table(tid, ak, PLACE_TABLE)?;
    let d = match old.and_then(|o| cur.diff(o)) {
        Some(d) => d,
        None if cur.is_partial() => return Ok(false),
        // all of it, over nothing
        None => {
            clear_placement(txn, pt, set, shred)?;
            set.groups.clear();
            let chunks = std::iter::once(None).chain(top.chunks.iter().cloned().map(Some)).collect();
            PlaceDiff { blocks: top.blocks.iter().map(|b| b.id).collect(), gone: Vec::new(), chunks, dir: true }
        }
    };
    for b in &d.blocks {
        let Some(rows) = cur.rows(*b) else { return Ok(false) };
        put_place(txn, pt, place_key(set, 1, *b as u64), true, block_row(&rows))?;
    }
    for b in &d.gone {
        txn.table_remove(pt, &place_key(set, 1, *b as u64), shred)?;
    }
    for c in &d.chunks {
        let Some(e) = cur.chunk(c.as_ref()) else { return Ok(false) };
        put_place(txn, pt, chunk_key(set, c.as_ref()), false, chunk_row(&e))?;
    }
    if d.dir {
        put_place(txn, pt, place_key(set, 2, 0), false, chunks_row(&top))?;
    }
    let groups = group_rows(&top);
    for (k, g) in &groups {
        if set.groups.get(k) != Some(g) {
            put_place(txn, pt, place_key(set, 4, *k), false, g.clone())?;
        }
    }
    let kept: BTreeSet<u64> = groups.iter().map(|g| g.0).collect();
    for k in set.groups.keys().filter(|k| !kept.contains(k)) {
        txn.table_remove(pt, &place_key(set, 4, *k), shred)?;
    }
    put_place(txn, pt, place_key(set, 0, 0), false, top_row(&top, &groups))?;
    set.groups = groups.into_iter().collect();
    set.place = Place::Held(cur.clone());
    Ok(true)
}

/// Lays out the placement of the paged sequence `set` (`c`, loaded whole) anew; the sequence
/// keeps it cached, so the session's joins follow it.
fn write_placement(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, set: &mut PageSet, c: &Fragment, shred: Shred) -> Result<()> {
    if !set.whole {
        return Err(Error::Corrupt("state sequence not loaded"));
    }
    let p = c.seq_place().ok_or(Error::Corrupt("state sequence"))?;
    if !write_place(txn, tid, ak, set, &p, None, shred)? {
        return Err(Error::Corrupt("state sequence placement"));
    }
    Ok(())
}

/// Invalidates the stored placement of the paged sequence `set` (a write changed it in a way
/// not followed): removes its top; the writing transaction lays it out anew at its end
/// (`unplaced`, `rebuild_placement`). The other rows stay until then.
fn invalidate_placement(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, set: &mut PageSet, shred: Shred) -> Result<()> {
    set.relay = true;
    if matches!(set.place, Place::Missing) {
        return Ok(());
    }
    if let Some(pt) = txn.table(tid, ak, PLACE_TABLE)? {
        txn.table_remove(pt, &place_key(set, 0, 0), shred)?;
    }
    set.place = Place::Missing;
    set.groups.clear();
    Ok(())
}

/// Drops every placement row of `set`.
fn clear_placement(txn: &mut Transaction<'_>, pt: Table, set: &PageSet, shred: Shred) -> Result<()> {
    clear_table(txn, pt, &set.prefix(), &set.end(), shred)
}

/// Once every page of the paged sequence `set` is loaded: its placement as stored, loaded whole
/// (its text's chars set), is the sequence's cached one, so a whole session's joins and ops
/// follow it and its writes keep it; none (missing or damaged) leaves the sequence to a whole
/// pass.
fn place_whole(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, set: &mut PageSet, f: &mut Fragment) -> Result<()> {
    let _s = osis_base::costs::span("placement whole");
    let at = steps(&set.path);
    let held = if set.pending { None } else { held(txn, tid, ak, set)? };
    let Some(mut p) = held else {
        // a whole pass of the records as they are (the next write writes it whole)
        attach(f, set, None);
        return Ok(());
    };
    let (bs, cs) = p.stubs();
    let ok = match txn.table(tid, ak, PLACE_TABLE)? {
        Some(pt) => fill_place(txn, pt, set, &mut p, &bs, &cs)?,
        None => false,
    };
    if !ok || !p.complete() {
        attach(f, set, None);
        set.lose_place();
        return Ok(());
    }
    if let Some(s) = f.at_steps(&at) {
        s.fill_chars(&mut p);
    }
    hold(f, set, p);
    Ok(())
}

/// What a sequence op does to the visible indices the ops after it in a commit name.
#[derive(Clone, Copy, Debug)]
enum Shift {
    /// `n` elements inserted before `at`.
    In { at: usize, n: usize },
    /// `len` elements from `at` deleted.
    Out { at: usize, len: usize },
    /// `len` elements from `at` moved to start at `to` of the sequence without them.
    Moved { at: usize, len: usize, to: usize },
}

/// `op`'s shift (`text`: a text's items are strings of chars); `None` if known only once it
/// runs (an edit, a paste).
fn shift(op: &osis_crdt::Op, text: bool) -> Option<Shift> {
    use osis_crdt::Op;
    match op {
        Op::Insert { at, items } => {
            let n = items.iter().map(|v| match v {
                Value::Str(x) if text => x.chars().count(),
                _ => 1,
            });
            Some(Shift::In { at: *at, n: n.sum() })
        }
        Op::Delete { at, len } => Some(Shift::Out { at: *at, len: *len }),
        Op::Move { at, len, to } => Some(Shift::Moved { at: *at, len: *len, to: *to }),
        _ => None,
    }
}

/// The visible indices `op` reads, on the sequence it runs on, and whether it reads their
/// records too (else their rows only): an insert's anchor (HEAD: the first element; placed by
/// the placement alone), a delete's range, a move's range and the anchors before it and at its
/// destination.
fn needs(op: &osis_crdt::Op) -> Vec<(Span<usize>, bool)> {
    use osis_crdt::Op;
    let anchor = |i: usize| i.saturating_sub(1)..i.max(1);
    match op {
        Op::Insert { at, .. } => vec![(anchor(*at), false)],
        Op::Delete { at, len } => vec![(*at..at.saturating_add(*len), true)],
        Op::Move { at, len, to } => {
            // `to` is on the sequence without the range: taken back to the sequence with it
            let q = if *to > *at { to.saturating_add(*len) } else { *to };
            vec![(anchor(*at), true), (*at..at.saturating_add(*len), true), (anchor(q), true)]
        }
        _ => Vec::new(),
    }
}

/// The ranges of visible indices `r`, named after the ops of `shifts` ran, on the sequence
/// before them (what those ops inserted left out).
fn back(shifts: &[Shift], r: Span<usize>) -> Vec<Span<usize>> {
    // the part of `a..b` in `lo..hi`, offset by `add` or `sub`
    fn part(out: &mut Vec<Span<usize>>, a: usize, b: usize, lo: usize, hi: usize, add: usize, sub: usize) {
        let (a, b) = (a.max(lo), b.min(hi));
        if a < b {
            out.push(a + add - sub..b + add - sub);
        }
    }
    let mut rs = vec![r];
    for s in shifts.iter().rev() {
        let mut out = Vec::new();
        for r in rs {
            let (a, b) = (r.start, r.end);
            match *s {
                Shift::In { at, n } => {
                    part(&mut out, a, b, 0, at, 0, 0);
                    part(&mut out, a, b, at.saturating_add(n), usize::MAX, 0, n);
                }
                Shift::Out { at, len } => {
                    part(&mut out, a, b, 0, at, 0, 0);
                    part(&mut out, a, b, at, usize::MAX, len, 0);
                }
                Shift::Moved { at, len, to } => {
                    // the sequence without the range (`w`), then the range at `to`
                    let mut w = Vec::new();
                    part(&mut w, a, b, 0, to, 0, 0);
                    part(&mut out, a, b, to, to.saturating_add(len), at, to);
                    part(&mut w, a, b, to.saturating_add(len), usize::MAX, 0, len);
                    for x in w {
                        part(&mut out, x.start, x.end, 0, at, 0, 0);
                        part(&mut out, x.start, x.end, at, usize::MAX, len, 0);
                    }
                }
            }
        }
        rs = out;
    }
    rs
}

/// Loads the rows of the visible elements `r` of the paged sequence `set` and their dot-map
/// chunks, and with `records` the pages holding their records. `false`: a row is missing or
/// damaged.
#[allow(clippy::too_many_arguments)]
fn load_ahead(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, t: Table, set: &mut PageSet, bound: &mut Bound, f: &mut Fragment, r: Span<usize>, records: bool) -> Result<bool> {
    let Some(pl) = held(txn, tid, ak, set)? else { return Ok(false) };
    let Some(dots) = load_rows(txn, tid, ak, set, pl, r)? else { return Ok(false) };
    let (Some(mut pl), Some(pt)) = (set.stored().cloned(), txn.table(tid, ak, PLACE_TABLE)?) else { return Ok(false) };
    for d in &dots {
        pl.index(d);
    }
    let m = pl.misses();
    if !fill_place(txn, pt, set, &mut pl, &m.blocks, &m.chunks)? {
        set.lose_place();
        return Ok(false);
    }
    set.place = Place::Held(pl);
    if records {
        for d in &dots {
            ensure_dot(txn, t, set, bound, f, d)?;
        }
    }
    Ok(true)
}

/// Loads where the commit's first new element `new` goes in the paged sequence `set`: its
/// dot-map chunk, the row at or before it there, and the page whose records it would join.
/// `false`: a row is missing or damaged.
#[allow(clippy::too_many_arguments)]
fn load_new(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, t: Table, set: &mut PageSet, bound: &mut Bound, f: &mut Fragment, new: &Dot) -> Result<bool> {
    let (Some(mut pl), Some(pt)) = (held(txn, tid, ak, set)?, txn.table(tid, ak, PLACE_TABLE)?) else { return Ok(false) };
    // the chunk, then the block its entry names
    for _ in 0..2 {
        pl.look(new);
        let m = pl.misses();
        if !fill_place(txn, pt, set, &mut pl, &m.blocks, &m.chunks)? {
            set.lose_place();
            return Ok(false);
        }
    }
    set.place = Place::Held(pl);
    ensure_dot(txn, t, set, bound, f, new)?;
    Ok(true)
}

/// Prepares the ops `ops` on paged sequences (by index, an edit, anything inside an element at
/// an index) to run on the pages loaded: loads the pages along their paths and attaches each
/// sequence's stored placement; the caller runs them and loads what they missed (`absorb`)
/// until nothing is. What the ops read by index, and where an insert's new elements (from `new`,
/// the commit's first) go, is loaded before the first run (notes/engine-paged.md, Loaded
/// ahead). A list edit whose items have large parts (`edits`, by op) first loads the elements
/// at its window, whose links it takes (`large::window_links`). `false`: not that kind
/// (another op, a sequence not paged, loaded whole or without a placement, a list edit taking
/// links from the whole list): load whole.
#[allow(clippy::too_many_arguments)]
pub(crate) fn attach_ops(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &mut StatePages, f: &mut Fragment, ops: &[osis_crdt::PathOp], edits: &[Option<super::large::ListEdit>], new: &Dot) -> Result<bool> {
    use osis_crdt::Op;
    let t = table(txn, tid, ak)?;
    let mut shifts: BTreeMap<Vec<Step>, Option<Vec<Shift>>> = BTreeMap::new();
    // the sequences where the new elements' place is loaded
    let mut inserted: BTreeSet<Vec<Step>> = BTreeSet::new();
    for (n, op) in ops.iter().enumerate() {
        // ops by index; an edit (resolved around its change when the read there matches its
        // base); anything inside an element at an index (never paged apart from its sequence)
        let k = op.path.iter().position(|s| matches!(s, PathSeg::Index(_)));
        let by_index = k.is_some() || matches!(op.op, Op::Insert { .. } | Op::Delete { .. } | Op::Move { .. } | Op::Paste { .. } | Op::Edit { .. });
        if !by_index {
            return Ok(false);
        }
        let at = walk(txn, tid, ak, t, idx, f, op.path.get(..k.unwrap_or(op.path.len())).unwrap_or_default())?;
        let [p] = at.as_slice() else { return Ok(false) };
        let Some(set) = idx.sets.get_mut(p).filter(|s| is_seq(s) && !s.whole) else { return Ok(false) };
        // the commit's ops before this one on the sequence, by what they do to its indices
        // (`None`: an edit or paste, whose effect is known only once it runs)
        let before = shifts.entry(p.clone()).or_insert_with(|| Some(Vec::new()));
        if let Some(PathSeg::Index(i)) = k.and_then(|k| op.path.get(k)) {
            // the element loaded up front: a large value's lookup (`chunk_ops`) finds it held
            // (none if an op before made it)
            let r = match before {
                Some(b) => back(b, *i..*i + 1).into_iter().next().unwrap_or(0..0),
                None => *i..*i + 1,
            };
            if !step_index(txn, tid, ak, t, set, &mut idx.bound, f, p, r)? {
                return Ok(false);
            }
            continue;
        }
        // what the op reads by index, on the sequence as stored: its rows, their dot-map chunks
        // and records loaded before the first run, so a later op does not miss only after the
        // ops before it ran (each run repeating them)
        if let Some(b) = before.as_ref() {
            for (r, records) in needs(&op.op).into_iter().flat_map(|(r, records)| back(b, r).into_iter().map(move |r| (r, records))) {
                if !load_ahead(txn, tid, ak, t, set, &mut idx.bound, f, r, records)? {
                    return Ok(false);
                }
            }
        }
        if matches!(op.op, Op::Insert { .. }) && !inserted.contains(p) {
            inserted.insert(p.clone());
            if !load_new(txn, tid, ak, t, set, &mut idx.bound, f, new)? {
                return Ok(false);
            }
        }
        *before = before.take().and_then(|mut b| {
            b.push(shift(&op.op, set.enc == Encoding::Text)?);
            Some(b)
        });
        let Some(pl) = held(txn, tid, ak, set)? else { return Ok(false) };
        // the skeleton holds no sequence without a reset or `W`: its first page restores it
        if f.at_steps(p).is_none() {
            ensure_first(txn, t, set, &mut idx.bound, f)?;
        }
        match (&op.op, edits.get(n).and_then(Option::as_ref)) {
            (Op::Edit { new: Value::Str(_), .. }, _) => {}
            (Op::Edit { new: Value::List(_), .. }, e) if e.is_none_or(|e| !e.large) => {}
            (Op::Edit { new: Value::List(_), .. }, Some(e)) => {
                // the elements at its window, whose links it takes; else the whole list's
                let Some(w) = e.win else { return Ok(false) };
                if pl.shown() != e.base_len() || load_range(txn, tid, ak, t, set, &mut idx.bound, f, pl, w.lo..w.hi)?.is_none() {
                    return Ok(false);
                }
                let Some(pl) = set.stored().cloned() else { return Ok(false) };
                attach(f, set, Some(pl.clone()));
                let lends = f.at(&op.path).is_some_and(|l| super::large::window_links(&l, e).is_some());
                if !lends || pl.misses().any() {
                    return Ok(false);
                }
                continue;
            }
            (Op::Edit { .. }, _) => return Ok(false),
            _ => {}
        }
        attach(f, set, Some(pl));
    }
    Ok(true)
}

/// The work bound of paged runs (notes/engine-paged.md): their work, the latest's apart. Runs
/// go on while those before the latest stay within `budget`, so all of them cost at most
/// `budget` plus two runs (the one passing it and the latest), each at most the run on the whole
/// state.
#[derive(Default)]
pub struct Runs {
    before: usize,
    latest: usize,
}

impl Runs {
    /// Charges a new run `work`; the latest so far joins those before.
    fn next(&mut self, work: usize) {
        self.before += std::mem::replace(&mut self.latest, work);
    }

    /// Whether the runs before the latest passed `budget` (go whole).
    fn past(&self, budget: usize) -> bool {
        self.before > budget
    }
}

/// Loads what the placements attached to the paged sequences missed since the last call,
/// charging the run's work to `runs` (its follows' and plans', at least one per sequence that
/// missed).
/// `Some(true)`: something was (run again), `Some(false)`: nothing, `None`: give up (load whole):
/// the runs so far looked at every record, or the runs before this one passed about one whole
/// pass of the paged sequences in work (a run stops at its first miss, so ops touching many
/// places take as many runs; a count of runs is no bound). The latest run's work is not
/// counted: going whole runs the op again, at about that cost, after a whole pass.
pub fn absorb(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &mut StatePages, f: &mut Fragment, runs: &mut Runs) -> Result<Option<bool>> {
    let t = table(txn, tid, ak)?;
    let mut any = false;
    let budget: usize = idx.sets.values().filter(|s| is_seq(s) && !s.whole).filter_map(|s| s.stored().map(|p| p.len().max(1024))).sum();
    runs.next(0);
    for set in idx.sets.values_mut().filter(|s| is_seq(s) && !s.whole) {
        let Some(mut p) = set.stored().cloned() else { continue };
        let m = p.misses();
        if !m.any() {
            continue;
        }
        any = true;
        runs.latest += m.work.max(1);
        if runs.past(budget) {
            let _s = osis_base::costs::span("paged op whole: runs");
            return Ok(None);
        }
        if m.all {
            // counted: how often an op on the pages loaded gives up and loads whole
            let _s = osis_base::costs::span(if m.whole { "paged op whole: whole pass" } else { "paged op whole: every record" });
            return Ok(None);
        }
        let Some(pt) = txn.table(tid, ak, PLACE_TABLE)? else { return Ok(None) };
        if !absorb_into(txn, t, pt, set, &mut idx.bound, f, &mut p, &m)? {
            return Ok(None);
        }
        hold(f, set, p);
    }
    Ok(Some(any))
}

/// What a read of a paged sequence's elements by index found (`seq_range`).
pub enum Ranged {
    /// The sequence's path; the elements' dots, in order, with the pages holding them loaded;
    /// the sequence's visible length.
    Read(Vec<Step>, Vec<Dot>, usize),
    /// The path does not lead to one paged sequence (read as usual).
    Unpaged,
    /// The sequence's placement is missing or damaged: read whole (the next transaction writing
    /// the state lays it out anew, `PageSet::relay`).
    Damaged,
}

/// The visible elements `r` (by index, clamped) of the paged sequence at `path` (op path
/// segments) through its placement: the top, the blocks holding them and the pages holding
/// their records, nothing else of the sequence.
pub fn seq_range(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &mut StatePages, f: &mut Fragment, path: &[PathSeg], r: Span<usize>) -> Result<Ranged> {
    let t = table(txn, tid, ak)?;
    let at = walk(txn, tid, ak, t, idx, f, path)?;
    let [p] = at.as_slice() else { return Ok(Ranged::Unpaged) };
    let Some(set) = idx.sets.get_mut(p).filter(|s| is_seq(s)) else { return Ok(Ranged::Unpaged) };
    let Some(pl) = held(txn, tid, ak, set)? else { return Ok(Ranged::Damaged) };
    let total = pl.shown();
    match load_range(txn, tid, ak, t, set, &mut idx.bound, f, pl, r)? {
        Some(dots) => Ok(Ranged::Read(p.clone(), dots, total)),
        None => Ok(Ranged::Damaged),
    }
}

/// The visible elements `r` (by index, clamped) of the paged sequence `set` through its stored
/// placement `pl`: loads the blocks holding them and the pages holding their records; `None`
/// if a row is missing or damaged (then noted missing).
#[allow(clippy::too_many_arguments)]
fn load_range(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, t: Table, set: &mut PageSet, bound: &mut Bound, f: &mut Fragment, pl: SeqPlace, r: Span<usize>) -> Result<Option<Vec<Dot>>> {
    let Some(dots) = load_rows(txn, tid, ak, set, pl, r)? else { return Ok(None) };
    for d in &dots {
        ensure_dot(txn, t, set, bound, f, d)?;
    }
    Ok(Some(dots))
}

/// `load_range`'s rows only: the blocks holding the visible elements `r`, their dots in order.
fn load_rows(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, set: &mut PageSet, mut pl: SeqPlace, r: Span<usize>) -> Result<Option<Vec<Dot>>> {
    let Some(pt) = txn.table(tid, ak, PLACE_TABLE)? else { return Ok(None) };
    let total = pl.shown();
    // a reversed range is empty
    let lo = r.start.min(total);
    let hi = r.end.min(total).max(lo);
    let mut dots = Vec::new();
    for _ in 0..2 {
        dots = pl.visible(lo..hi);
        let m = pl.misses();
        if !m.any() {
            break;
        }
        if !fill_place(txn, pt, set, &mut pl, &m.blocks, &m.chunks)? {
            set.lose_place();
            return Ok(None);
        }
    }
    if dots.len() != hi - lo {
        return Ok(None);
    }
    set.place = Place::Held(pl);
    Ok(Some(dots))
}

/// For a step at an index into the paged sequence `set`: loads the block and page holding the
/// visible element there (`r`, on the sequence as stored; empty for one the commit made) through
/// the stored placement and attaches it, so what reads or writes
/// inside the element resolves on the pages loaded. `false`: no placement (load the sequence
/// whole).
#[allow(clippy::too_many_arguments)]
fn step_index(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, t: Table, set: &mut PageSet, bound: &mut Bound, f: &mut Fragment, p: &[Step], r: Span<usize>) -> Result<bool> {
    let Some(pl) = held(txn, tid, ak, set)? else { return Ok(false) };
    if load_range(txn, tid, ak, t, set, bound, f, pl, r)?.is_none() {
        return Ok(false);
    }
    if f.at_steps(p).is_none() {
        ensure_first(txn, t, set, bound, f)?;
    }
    let Some(pl) = set.stored().cloned() else { return Ok(false) };
    attach(f, set, Some(pl));
    Ok(true)
}

/// Notes the placement of the paged sequence at `p` damaged: missing, laid out anew by the next
/// transaction writing the state.
pub fn damaged(idx: &mut StatePages, p: &[Step]) {
    if let Some(set) = idx.sets.get_mut(p) {
        set.lose_place();
    }
}

/// The paged sequences whose placement is to be laid out anew (`PageSet::relay`).
pub fn unplaced(idx: &StatePages) -> Vec<Vec<Step>> {
    idx.sets.iter().filter(|(_, s)| s.relay).map(|(p, _)| p.clone()).collect()
}

/// Lays the placement of the paged sequence at `p` out anew, its pages loaded whole (none for a
/// sequence no longer in the state: a removed entry's).
pub fn rebuild_placement(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &mut StatePages, f: &mut Fragment, p: &[Step]) -> Result<()> {
    let t = table(txn, tid, ak)?;
    let Some(set) = idx.sets.get_mut(p) else { return Ok(()) };
    ensure_set(txn, tid, ak, t, set, &mut idx.bound, f)?;
    set.relay = false;
    match f.at_steps(p) {
        Some(c @ Fragment::Seq(_)) => write_placement(txn, tid, ak, set, c, Shred::No),
        _ => Ok(()),
    }
}

// ---- writing

/// A page: the collection's root elements in `[lo, hi)`, collections paged below reduced.
fn page(c: &Fragment, nested: &Paths, r: &Range) -> Result<Fragment> {
    Ok(c.elem_range(r.0.as_ref(), r.1.as_ref(), false).ok_or(Error::Corrupt("state page"))?.reduced(nested))
}

/// A collection that splits: two elements or more (one alone is a page whatever its size).
fn splits(c: &Fragment) -> bool {
    c.elem_count().is_some_and(|n| n >= 2)
}

/// Whether `f` (encoding to `len` bytes, about) holds a collection to page (`paged_paths`).
fn holds_large(f: &Fragment, len: usize) -> Result<bool> {
    Ok(len > PAGE_BYTES && !paged_paths(f)?.is_empty())
}

/// The collections of a state to page: every collection of two elements or more whose own
/// bytes, with the collections paged below it taken out, encode to more than `PAGE_BYTES`, at
/// any depth below struct fields, enum payloads and map entries (inside a paged collection's
/// elements too). By bytes alone, so a few large elements page as many small ones do, and a
/// collection holding one paged collection and little else stays in the skeleton.
fn paged_paths(f: &Fragment) -> Result<Vec<Vec<Step>>> {
    let mut paged = Paths::default();
    let mut out = Vec::new();
    // deepest first (`collections` is in pre-order): what pages below a collection is known
    // before its own bytes are counted
    for (p, c) in f.collections().into_iter().rev() {
        if !splits(c) {
            continue;
        }
        let below = below(&paged, &p);
        let own = if below.is_empty() { encode(c)?.len() } else { encode(&c.reduced(&below))?.len() };
        if own > PAGE_BYTES {
            paged.insert(&p);
            out.push(p);
        }
    }
    out.reverse();
    Ok(out)
}

/// The path of `p` in `f` with the keys of its entry steps.
fn keyed(f: &Fragment, p: &[Step]) -> KeyedPath {
    let mut out = Vec::with_capacity(p.len());
    let mut cur = Some(f);
    for s in p {
        let (key, created) = match s {
            Step::Entry(id) => (id.key().cloned(), cur.and_then(|c| c.entry_created(id)).cloned()),
            _ => (None, None),
        };
        out.push((s.clone(), key, created));
        cur = cur.and_then(|c| c.step(s));
    }
    out
}

/// Adds the index rows of the map entries or set elements `dots` of `c` (`fresh`: the table is
/// new, no row exists).
fn index_keys(txn: &mut Transaction<'_>, kt: Table, set: &PageSet, c: &Fragment, dots: &mut dyn Iterator<Item = &Dot>, fresh: bool) -> Result<()> {
    if !is_keyed(set) {
        return Ok(());
    }
    for d in dots {
        for k in c.index_values(d) {
            // rows are never removed (a superset), so most are there already: a read, not a write
            let row = key_row(set, &k, Some(d));
            if fresh || txn.table_get(kt, &row)?.is_none() {
                txn.table_put(kt, &row, Vec::new(), Shred::No)?;
            }
        }
    }
    Ok(())
}

/// Writes one collection's pages (and key index) from scratch, about `PAGE_BYTES` each.
fn write_set(txn: &mut Transaction<'_>, t: Table, kt: Table, set: &mut PageSet, c: &Fragment, nested: &Paths) -> Result<()> {
    let n = c.elem_count().unwrap_or(0).max(1);
    let size = encode(&c.reduced(nested))?.len().max(1);
    let per = (n * PAGE_BYTES / size).max(1);
    let dots = c.elem_dots(None, None);
    set.loaded.clear();
    write_pieces(txn, t, set, c, nested, &dots, per, &(None, None), Shred::No)?;
    set.whole = true;
    // the tables were created for this write
    index_keys(txn, kt, set, c, &mut dots.iter(), true)
}

/// Writes a whole state: the unit's state field, and the pages when it holds large collections
/// (`paged_paths`; the old pages, if any, are dropped shredded).
/// `f` must be the whole state.
pub fn write_full(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, f: Option<&Fragment>, old_paged: bool, salt: &[u8; 32]) -> Result<(Vec<u8>, Option<StatePages>)> {
    if old_paged {
        txn.drop_table(tid, ak, STATE_TABLE)?;
        txn.drop_table(tid, ak, KEY_TABLE)?;
        txn.drop_table(tid, ak, PLACE_TABLE)?;
    }
    let Some(f) = f else { return Ok((Vec::new(), None)) };
    let bytes = encode(f)?;
    // no collection of it encodes to more than the whole
    if bytes.len() <= PAGE_BYTES {
        return Ok((bytes, None));
    }
    let paged = paged_paths(f)?;
    if paged.is_empty() {
        return Ok((bytes, None));
    }
    let t = txn.create_table(tid, ak, STATE_TABLE)?;
    let kt = txn.create_table(tid, ak, KEY_TABLE)?;
    let mut idx = StatePages { sets: BTreeMap::new(), paths: Paths::default(), bound: None };
    for p in &paged {
        idx.paths.insert(p);
    }
    for (i, p) in paged.into_iter().enumerate() {
        let c = f.at_steps(&p).ok_or(Error::Corrupt("state collection"))?;
        let mut set = PageSet::new(u32::try_from(i).map_err(|_| Error::Corrupt("state sets"))?, *salt, keyed(f, &p), c.encoding());
        write_set(txn, t, kt, &mut set, c, &idx.nested(&p))?;
        if is_seq(&set) {
            write_placement(txn, tid, ak, &mut set, c, Shred::No)?;
        }
        idx.sets.insert(p, set);
    }
    let unit = unit_state(&f.reduced(&idx.paths), &idx)?;
    Ok((unit, Some(idx)))
}

/// Points the page before row `key` at `hi` (its successor went).
fn relink_prev(txn: &mut Transaction<'_>, t: Table, set: &mut PageSet, key: &[u8], hi: Option<Dot>, shred: Shred) -> Result<()> {
    let (pk, v) = row_below(txn, t, key)?;
    let ((lo, _), p) = parse_page_row(&v)?;
    let r = (lo, hi);
    txn.table_put(t, &pk, page_row(&r, &p)?, shred)?;
    if let Some(x) = set.loaded.get_mut(&pk) {
        *x = r;
    }
    Ok(())
}

/// Rewrites the loaded pages of one collection holding `dots`: splits a page grown past twice
/// `PAGE_BYTES`, drops an emptied one. `Ok(false)`: an element alone outgrew a page, or a dot's
/// page is not loaded (write whole).
#[allow(clippy::too_many_arguments)]
fn rewrite_set(txn: &mut Transaction<'_>, t: Table, kt: Table, set: &mut PageSet, c: &Fragment, nested: &Paths, dots: &[Dot], shred: Shred) -> Result<bool> {
    let mut dirty: BTreeMap<Vec<u8>, Range> = BTreeMap::new();
    if is_seq(set) {
        // (first, last) per delta record: a range record touches every page between (all
        // loaded, or those its records span, `ensure_span`)
        for pair in dots.chunks(2) {
            let (Some(a), Some(b)) = (pair.first(), pair.last()) else { continue };
            let (Some((ka, _)), Some((kb, _))) = (set.loaded_page(a), set.loaded_page(b)) else { return Ok(false) };
            if ka <= kb {
                dirty.extend(set.loaded.range(ka.clone()..=kb.clone()).map(|(k, r)| (k.clone(), r.clone())));
            }
        }
    } else {
        for d in dots {
            let Some((k, r)) = set.loaded_page(d) else { return Ok(false) };
            dirty.insert(k.clone(), r.clone());
        }
    }
    index_keys(txn, kt, set, c, &mut dots.iter(), false)?;
    for (key, r) in dirty {
        // counted: scale tests read the number of pages written
        let _s = osis_base::costs::span("state page write");
        let ds = c.elem_dots(r.0.as_ref(), r.1.as_ref());
        if r.0.is_some() && ds.is_empty() {
            txn.table_remove(t, &key, shred)?;
            set.loaded.remove(&key);
            relink_prev(txn, t, set, &key, r.1.clone(), shred)?;
            continue;
        }
        let bytes = page_row(&r, &page(c, nested, &r)?)?;
        if bytes.len() <= 2 * PAGE_BYTES {
            txn.table_put(t, &key, bytes, shred)?;
            continue;
        }
        if ds.len() < 2 {
            // one element above a page: page what grew inside it (a whole rewrite re-lays out)
            if holds_large(&page(c, nested, &r)?, bytes.len())? {
                return Ok(false);
            }
            txn.table_put(t, &key, bytes, shred)?;
            continue;
        }
        let per = ds.len().div_ceil(bytes.len().div_ceil(PAGE_BYTES)).max(1);
        // elements moving to another row: the old versions go shredded, so a later shred of a
        // moved element's row reaches every copy
        write_pieces(txn, t, set, c, nested, &ds, per, &r, Shred::Yes)?;
    }
    Ok(true)
}

/// Writes the elements `ds` of `c` (those of range `r`) as pages of `per` elements, noted
/// loaded; one empty page when there are none.
#[allow(clippy::too_many_arguments)]
fn write_pieces(txn: &mut Transaction<'_>, t: Table, set: &mut PageSet, c: &Fragment, nested: &Paths, ds: &[Dot], per: usize, r: &Range, shred: Shred) -> Result<()> {
    let pieces: Vec<&[Dot]> = if ds.is_empty() { vec![&[]] } else { ds.chunks(per).collect() };
    let n = pieces.len();
    for (i, chunk) in pieces.into_iter().enumerate() {
        let lo = if i == 0 { r.0.clone() } else { chunk.first().cloned() };
        let hi = if i + 1 == n { r.1.clone() } else { ds.get((i + 1) * per).cloned() };
        let pr = (lo, hi);
        let pk = set.row_key(pr.0.as_ref());
        txn.table_put(t, &pk, page_row(&pr, &page(c, nested, &pr)?)?, shred)?;
        set.loaded.insert(pk, pr);
    }
    Ok(())
}

/// Rewrites what `touch` says changed in the paged state `f` (holding at least the pages
/// `ensure_touch` loaded for it). `Ok(None)`: it does not fit the pages (write whole);
/// `Ok(Some(unit))`: done, with the unit's new state field if the skeleton changed.
pub fn write_touched(txn: &mut Transaction<'_>, idx: &mut StatePages, tid: &Tid, ak: &Ak, f: &Fragment, touch: &PagedTouch, shred: Shred) -> Result<Option<Option<Vec<u8>>>> {
    // a touched collection that moved or changed encoding: lay out again
    for p in touch.elems.keys() {
        let (Some(set), Some(c)) = (idx.sets.get(p), f.at_steps(p)) else { return Ok(None) };
        if c.encoding() != set.enc {
            return Ok(None);
        }
    }
    let t = table(txn, tid, ak)?;
    let kt = txn.create_table(tid, ak, KEY_TABLE)?;
    let mut path_changed = false;
    for (p, dots) in &touch.elems {
        let nested = idx.nested(p);
        let (Some(set), Some(c)) = (idx.sets.get_mut(p), f.at_steps(p)) else { return Ok(None) };
        if !rewrite_set(txn, t, kt, set, c, &nested, dots, shred)? {
            return Ok(None);
        }
        let path = keyed(f, p);
        if path != set.path {
            set.path = path;
            path_changed = true;
        }
        if is_seq(set) {
            // the placement the sequence followed through the join (attached, or cached when
            // loaded whole): what changed is written; else (dropped, or not followed from the
            // stored one) a whole one is written whole, or the stored one invalidated
            let cur = c.seq_place_cached();
            let old = set.stored().cloned();
            let kept = match cur {
                Some(cur) if old.is_some() || set.whole => write_place(txn, tid, ak, set, &cur, old.as_ref(), shred)?,
                _ => false,
            };
            if !kept {
                invalidate_placement(txn, tid, ak, set, shred)?;
            }
            set.pending = false;
        }
    }
    if !touch.skeleton && !path_changed {
        return Ok(Some(None));
    }
    let skeleton = f.reduced(&idx.paths);
    let unit = unit_state(&skeleton, idx)?;
    // unpaged parts grown large: written whole, which pages them
    Ok((!holds_large(&skeleton, unit.len())?).then_some(Some(unit)))
}

/// Drops the loaded pages of the paged state `f` (written already: the store holds them),
/// keeping its skeleton, so a delta joined a page at a time holds about one page of its state
/// (issues/paged-state-loaded-whole.md). Not while it pages a sequence: those stay loaded for their
/// placement.
pub fn evict(idx: &mut StatePages, f: &mut Fragment) {
    if idx.sets.values().any(is_seq) {
        return;
    }
    *f = f.reduced(&idx.paths);
    idx.unload();
}

/// What `join_reset` did.
pub enum Reset {
    /// It does not fit the pages: join the whole state.
    Whole,
    /// Pages rewritten: the new skeleton (no page loaded) and the unit's state field.
    Paged { skeleton: Fragment, unit: Vec<u8>, changes: Changes },
    /// The joined state, to write whole (its pages joined already): a paged collection's
    /// encoding changed, an element outgrew a page, the skeleton outgrew the unit, or nothing
    /// is left.
    Laid { state: Option<Fragment>, changes: Changes },
}

/// `g` on each page of a paged collection, in order, one held at a time.
fn each_page(txn: &mut Transaction<'_>, t: Table, set: &PageSet, mut g: impl FnMut(Fragment)) -> Result<()> {
    for key in set_rows(txn, t, set)? {
        if let Some(row) = txn.table_get(t, &key)? {
            g(parse_page_row(&row)?.1);
        }
    }
    Ok(())
}

/// The row keys of a paged collection's pages, in order.
fn set_rows(txn: &mut Transaction<'_>, t: Table, set: &PageSet) -> Result<Vec<Vec<u8>>> {
    let mut out = Vec::new();
    scan_table(txn, t, &set.prefix(), Some(&set.end()), |k, _| {
        out.push(k);
        Ok(())
    })?;
    Ok(out)
}

/// Joins `d`, which may reset a paged collection or change its encoding (`touch_of` is `None`),
/// into the paged state `f` a page at a time instead of loading it whole: the skeleton joins
/// `d` (`j`); each page of a collection `d` reaches (`Fragment::reaches`) joins, below the
/// skeleton's and `d`'s spines along its path (`Fragment::spine`: all that a join's pruning
/// there depends on) with `d`'s elements in its range, and is written back; the new skeleton is
/// `j` reduced. That is the whole join: elements are independent per dot and a position is
/// pruned by the resets on its path alone (spec/crdt.md §4.2, §8). Not for a paged
/// sequence (its placement follows a join whole), a collection paged inside another's elements
/// (its path runs through pages) or `d` changing an encoding above a paged collection: `Whole`.
/// `moved`: the tids it adds and removes, for the reference index (meaningful for `Paged`; the
/// others write a whole state, which the index follows whole). `dead`: the writes it superseded,
/// noted per join as a whole join notes them (the skeleton's, then each page's).
#[allow(clippy::too_many_arguments)]
pub(crate) fn join_reset(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &mut StatePages, f: &Fragment, d: &Fragment, moved: &mut super::refs::Delta, mut dead: Option<&mut Killed>) -> Result<Reset> {
    if nested(idx) || idx.sets.values().any(is_seq) || !idx.sets.keys().all(|p| d.steps_through(p)) {
        return Ok(Reset::Whole);
    }
    let s0 = f.reduced(&idx.paths);
    moved.add(&s0, -1);
    let mut j = s0.clone();
    let before = dead.as_ref().map(|_| Killed::before(&j, d));
    let mut changes = j.join(d.clone());
    if let (Some(k), Some(w)) = (dead.as_deref_mut(), before) {
        k.note(&w, &j, d);
    }
    let t = table(txn, tid, ak)?;
    let kt = txn.create_table(tid, ak, KEY_TABLE)?;
    let none = Paths::default();
    // `relay`: lay the state out again; `kept`: a reached collection keeps an element
    let (mut relay, mut kept, mut all) = (false, false, true);
    for (p, set) in idx.sets.iter_mut() {
        if !d.reaches(p) {
            all = false;
            continue;
        }
        let spine = s0.spine(p, None);
        // the path's creations as joined: every page's join holds the same resets on the path,
        // and `d`'s creations where it has elements in the page's range
        let mut path: Option<KeyedPath> = None;
        for key in set_rows(txn, t, set)? {
            let Some(row) = txn.table_get(t, &key)? else { continue };
            let (r, pg) = parse_page_row(&row)?;
            let mut g = spine.clone();
            // the state's own page under its own skeleton: nothing dies
            g.join(Fragment::wrap(&set.path, pg.clone()));
            if osis_base::costs::on() {
                // counted: scale tests read the most of a state a reset by pages holds at once
                osis_base::costs::peak("reset: state held", (j.approx_bytes() + g.approx_bytes() + pg.approx_bytes() + d.approx_bytes()) as u64);
            }
            // the page's elements as a load reads them (pruned by the skeleton), and after the join
            if let Some(x) = g.at_steps(p) {
                moved.add(x, -1);
            }
            let dp = d.spine(p, Some((r.0.as_ref(), r.1.as_ref())));
            let before = dead.as_ref().map(|_| Killed::before(&g, &dp));
            let ch = g.join(dp.clone());
            if let (Some(k), Some(w)) = (dead.as_deref_mut(), before) {
                k.note(&w, &g, &dp);
            }
            if let Some(x) = g.at_steps(p) {
                moved.add(x, 1);
            }
            if g.at_steps(p).is_some() {
                let k = keyed(&g, p);
                path = Some(match path {
                    Some(q) => q.into_iter().zip(k).map(|((s, key, a), (_, _, b))| (s, key, a.max(b))).collect(),
                    None => k,
                });
            }
            let empty = pg.emptied().ok_or(Error::Corrupt("state page"))?;
            let c = match g.at_steps(p).and_then(|x| x.slot(set.enc)) {
                Some(osis_crdt::SlotRef::Frag(c)) => c,
                _ => &empty,
            };
            let now = c.elem_dots(r.0.as_ref(), r.1.as_ref());
            kept |= !now.is_empty();
            if ch.is_changed() {
                let mut dots = pg.elem_dots(None, None);
                dots.extend(now);
                dots.sort();
                dots.dedup();
                set.loaded = BTreeMap::from([(key.clone(), r.clone())]);
                if !dots.is_empty() && !rewrite_set(txn, t, kt, set, c, &none, &dots, Shred::No)? {
                    // one element alone outgrew a page: written as it is, laid out again below
                    txn.table_put(t, &key, page_row(&r, &page(c, &none, &r)?)?, Shred::No)?;
                    relay = true;
                }
                set.loaded.clear();
            }
            changes.merge(ch);
        }
        // a collection whose position the join pruned (no page's join holds it; every set has
        // its first page) is no longer paged: laid out again, as a whole layout leaves no set
        // there (its emptied first page and stale path would stay otherwise)
        match path {
            Some(path) => set.path = path,
            None => relay = true,
        }
    }
    idx.unload();
    // a collection now under another encoding (a `Slots` leaf, or gone into a register's
    // embedding) is no longer paged there
    relay |= !idx.sets.iter().all(|(p, set)| j.at_steps(p).is_none_or(|x| x.encoding() == set.enc));
    let skeleton = j.reduced(&idx.paths);
    moved.add(&skeleton, 1);
    let unit = unit_state(&skeleton, idx)?;
    if relay || holds_large(&skeleton, unit.len())? || all && !kept && skeleton.is_empty() {
        let mut m = j;
        for set in idx.sets.values() {
            each_page(txn, t, set, |pg| {
                if osis_base::costs::on() {
                    osis_base::costs::peak("reset: state held", (m.approx_bytes() + pg.approx_bytes() + d.approx_bytes()) as u64);
                }
                m.join(Fragment::wrap(&set.path, pg));
            })?;
        }
        return Ok(Reset::Laid { state: (!m.is_empty()).then_some(m), changes });
    }
    Ok(Reset::Paged { skeleton, unit, changes })
}

/// Whether `over` joins a page at a time (`osis_crdt::Joined`) into the paged state of reduced
/// skeleton `s` read without the writes `pre` names: as `join_reset`, no paged sequence, no
/// collection paged inside another's elements, and every paged collection keeps its encoding.
pub(crate) fn joins_by_page(idx: &StatePages, s: &Fragment, over: &Fragment, pre: &dyn Fn(&Dot) -> bool) -> bool {
    if nested(idx) || idx.sets.values().any(is_seq) || !idx.sets.keys().all(|p| over.steps_through(p)) {
        return false;
    }
    let mut j = s.clone();
    j.remove_gone(pre);
    j.join(over.clone());
    idx.sets.iter().all(|(p, set)| j.at_steps(p).is_none_or(|x| x.encoding() == set.enc))
}

/// Tests: the writes the stored pages of the paged state `f` hold that their own skeleton
/// prunes (a page left unwritten by a join that changed it: the page's winners that do not win
/// joined under the skeleton's spine along its path). Loading prunes them again, so reads
/// never show them.
#[cfg(test)]
pub fn stale_in_pages(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &StatePages, f: &Fragment) -> Result<usize> {
    let t = table(txn, tid, ak)?;
    let s0 = f.reduced(&idx.paths);
    let mut n = 0;
    for (p, set) in &idx.sets {
        let spine = s0.spine(p, None);
        each_page(txn, t, set, |pg| {
            let (mut g, p) = (spine.clone(), Fragment::wrap(&set.path, pg));
            let held = p.winners();
            g.join(p);
            n += held.minus(&g.winners()).len();
        })?;
    }
    Ok(n)
}

/// A position an op addresses (op path segments), and whether the op reads what lies below it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpPath {
    pub path: Vec<PathSeg>,
    pub below: bool,
}

/// The positions the ops of a mutation address if each addresses map keys, fields or set values
/// only, or replaces or removes a whole position: a `set` reads what lies below its position (it
/// writes the difference), an add or remove by value addresses its value as a key step, a
/// replace, put or removal of the aspect reads nothing below (its reset covers it: the apply
/// joins it a page at a time, `join_reset`). `None` when one needs the whole state (a `set` of a
/// whole aspect, a sequence op).
/// `key`: the form a key or value is looked up by (a large one: its link).
pub fn op_paths(ops: &[osis_crdt::PathOp], key: &mut dyn FnMut(&Value) -> Result<Value>) -> Result<Option<Vec<OpPath>>> {
    use osis_crdt::Op;
    let mut out = Vec::new();
    for o in ops {
        let mut path = o.path.clone();
        let below = match &o.op {
            Op::Add(k) | Op::Remove(k) => {
                path.push(PathSeg::Key(k.clone()));
                true
            }
            Op::Replace(_) | Op::Put(_) | Op::RemoveAspect => false,
            Op::Set(_) if matches!(o.path.last(), Some(PathSeg::Key(_) | PathSeg::Field(_))) => true,
            _ => return Ok(None),
        };
        for s in &mut path {
            match s {
                PathSeg::Index(_) => return Ok(None),
                // the crdt matches keys and elements as the writer's type projects them; only
                // a value without struct (map) parts projects from itself alone
                PathSeg::Key(k) if has_map(k) => return Ok(None),
                PathSeg::Key(k) => *k = key(k)?,
                _ => {}
            }
        }
        out.push(OpPath { path, below });
    }
    Ok(Some(out))
}

/// Whether `v` holds a map (a struct or map value) anywhere.
fn has_map(v: &Value) -> bool {
    match v {
        Value::Map(_) => true,
        Value::List(x) => x.iter().any(has_map),
        Value::Set(x) => x.iter().any(has_map),
        Value::Enum(_, Some(p)) => has_map(p),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;
    const SALT: [u8; 32] = [9; 32];
    use osis_base::Ts;
    use osis_crdt::{AnyView, DeltaBuilder, Op, PathOp, PathSeg, Source, Writer, create};
    use osis_store::{MemoryBackend, MemoryRoot, Store, StoreConfig};

    /// A memory store and its rng.
    fn store() -> (Store, osis_crypto::SeededRng) {
        let mut rng = osis_crypto::SeededRng::from_u64(0);
        let store = Store::create(Box::new(MemoryBackend::new()), Box::new(MemoryRoot::new()), StoreConfig::default(), &mut rng).unwrap();
        (store, rng)
    }

    /// Joins `delta` into the paged state `f` (`idx`, unit `unit`) as a write does: through the
    /// pages it touches, else loaded and written whole (still paged). Whether it joined in place.
    fn join_stored(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &mut StatePages, f: &mut Fragment, unit: &mut Vec<u8>, delta: Fragment) -> bool {
        let touch = touch_of(&delta, Some(idx));
        match &touch {
            Some(t) => assert!(ensure_touch(txn, tid, ak, idx, f, t).unwrap()),
            None => load_all(txn, tid, ak, idx, f).unwrap(),
        }
        f.join(delta);
        let done = touch.and_then(|t| write_touched(txn, idx, tid, ak, f, &t, Shred::No).unwrap());
        match &done {
            Some(Some(u)) => *unit = u.clone(),
            Some(None) => {}
            None => {
                load_all(txn, tid, ak, idx, f).unwrap();
                let (u, i) = write_full(txn, tid, ak, Some(f), true, &SALT).unwrap();
                *unit = u;
                *idx = i.expect("still paged");
            }
        }
        done.is_some()
    }

    /// A session of the made-up node `n` (tid bytes all `n`).
    fn sess(n: u8) -> Source {
        Source::session(osis_crdt::Session { node: Tid::from_bytes([n; 15]), nonce: [0; osis_crdt::SESSION_NONCE_LEN] })
    }

    /// The value of `n` ints keyed 0..n.
    fn ints(n: i64, x: i64) -> Value {
        Value::Map((0..n).map(|i| (Value::Int(i), Value::Int(i * x))).collect())
    }

    // spec/history.md §8 (every local index entry derived from it): the key
    // index rows of a removed key's entry go (shredded) when the bodies holding it are dropped;
    // the other keys' rows stay; rows are keyed hashes (another salt finds nothing).
    #[test]
    fn dropped_body_unindexed() {
        let (mut store, mut rng) = store();
        let (tid, ak) = (Tid::from_bytes([5; 15]), osis_base::Ak::new("app:keys.0").unwrap());
        let node = sess(1);
        let mut w = Writer::new(Ts::from_u64(1 << 16).unwrap(), node.clone(), 1);
        let body = create(&mut w, &AnyView, &ints(6000, 1)).unwrap();
        let mut txn = store.transaction(&mut rng).unwrap();
        let (unit, idx) = write_full(&mut txn, &tid, &ak, Some(&body), false, &SALT).unwrap();
        assert!(idx.is_some());
        let rows = |txn: &mut Transaction<'_>| txn.table(&tid, &ak, KEY_TABLE).unwrap().map_or(0, |t| txn.table_range(t, &[], None, 10_000).unwrap().len());
        assert_eq!(rows(&mut txn), 6000);
        let (mut f, mut idx) = open(&unit, &SALT).unwrap();
        load_all(&mut txn, &tid, &ak, &mut idx, &mut f).unwrap();
        let mut b = DeltaBuilder::new(&f, Writer::new(Ts::from_u64(2 << 16).unwrap(), node, w.range().hi));
        b.apply(&PathOp { path: Vec::new(), op: Op::Remove(Value::Int(5)) }, &AnyView).unwrap();
        let (d, _) = b.finish().unwrap();
        f.join(d);
        let set = idx.sets.values().next().unwrap().clone();
        let k5 = key_row(&set, &Value::Int(5), None);
        assert_eq!(key_dots(&mut txn, &tid, &ak, &set, &Value::Int(5)).unwrap().len(), 1, "a superset until the state is rewritten whole");
        write_full(&mut txn, &tid, &ak, Some(&f), true, &SALT).unwrap();
        assert_eq!(rows(&mut txn), 5999);
        assert!(key_dots(&mut txn, &tid, &ak, &set, &Value::Int(5)).unwrap().is_empty());
        assert_eq!(key_dots(&mut txn, &tid, &ak, &set, &Value::Int(6)).unwrap().len(), 1);
        let other = PageSet { salt: [8; 32], ..set };
        assert!(key_dots(&mut txn, &tid, &ak, &other, &Value::Int(6)).unwrap().is_empty(), "keyed");
        assert_ne!(k5, key_row(&other, &Value::Int(5), None));
    }

    // spec/crdt.md §5.6 (Read: a key reads as the join of its live records): a paged map's join loads every
    // record of each key whose read it may move, so what it moves in the values as read (the
    // reference index's count) is what it moves over the whole state. Key 0 has a second record
    // (source 2), dot (3, 1) records under keys 1 and 250 (a forged copy), each key's first record
    // on an early page: key-erased removals of key 0's first record and of dot (3, 1).
    #[test]
    fn map_join_loads_its_reach() {
        let (mut store, mut rng) = store();
        let (tid, ak) = (Tid::from_bytes([7; 15]), osis_base::Ak::new("app:map.0").unwrap());
        let ts = |n: u64| Ts::from_u64(n << 16).unwrap();
        let mut w = Writer::new(ts(1), sess(1), 1);
        let base = create(&mut w, &AnyView, &ints(300, 1)).unwrap();
        let op = |base: &Fragment, src: u8, t: u64, lo: u64, path: Vec<PathSeg>, op: Op| {
            let mut b = DeltaBuilder::new(base, Writer::new(ts(t), sess(src), lo));
            b.apply(&PathOp { path, op }, &AnyView).unwrap();
            b.finish().unwrap().0
        };
        let put = |src: u8, k: i64| op(&base, src, 2, 1, vec![PathSeg::Key(Value::Int(k))], Op::Put(Value::Int(1000 + k)));
        // what the join moves in the values as read (`refs::Delta`): those of its reach after, less
        // those before
        let moved = |mut f: Fragment, d: &Fragment| {
            let mut n: BTreeMap<Value, i64> = BTreeMap::new();
            let pre = f.reach(d);
            pre.each_read_value(&mut |v| *n.entry(v.clone()).or_default() -= 1);
            f.join(d.clone());
            f.reach_after(d, &pre).each_read_value(&mut |v| *n.entry(v.clone()).or_default() += 1);
            n.retain(|_, c| *c != 0);
            n
        };
        let mut st = base.clone();
        for (src, k) in [(2, 0), (3, 1), (3, 250)] {
            st.join(put(src, k));
        }
        let mut txn = store.transaction(&mut rng).unwrap();
        let (unit, idx) = write_full(&mut txn, &tid, &ak, Some(&st), false, &SALT).unwrap();
        assert!(idx.is_some_and(|i| i.sets() == 1));
        let removals = [op(&base, 1, 3, w.range().hi, vec![], Op::Remove(Value::Int(0))), op(&put(3, 1), 4, 3, 1, vec![], Op::Remove(Value::Int(1)))];
        for d in removals {
            let (mut f, mut idx) = open(&unit, &SALT).unwrap();
            let touch = touch_of(&d, Some(&idx)).unwrap();
            assert!(ensure_touch(&mut txn, &tid, &ak, &mut idx, &mut f, &touch).unwrap());
            assert!(!idx.whole(), "loaded in part");
            assert_eq!(moved(f, &d), moved(st.clone(), &d));
        }
    }

    // spec/crdt.md §5.5 (add v; remove v), spec/data-model.md §6 (two large values are equal iff their keyed content hashes are), spec/history.md §8 (every local index entry derived from it):
    // a paged set's value index finds a value's elements, a link by its hash alone; the rows of
    // a removed value go with the bodies holding it.
    #[test]
    fn set_value_index() {
        let (mut store, mut rng) = store();
        let (tid, ak) = (Tid::from_bytes([6; 15]), osis_base::Ak::new("app:set.0").unwrap());
        let node = sess(1);
        let mut w = Writer::new(Ts::from_u64(1 << 16).unwrap(), node.clone(), 1);
        let body = create(&mut w, &AnyView, &Value::Set((0..6000).map(Value::Int).collect())).unwrap();
        let mut txn = store.transaction(&mut rng).unwrap();
        let (unit, idx) = write_full(&mut txn, &tid, &ak, Some(&body), false, &SALT).unwrap();
        assert!(idx.is_some());
        let rows = |txn: &mut Transaction<'_>| txn.table(&tid, &ak, KEY_TABLE).unwrap().map_or(0, |t| txn.table_range(t, &[], None, 10_000).unwrap().len());
        assert_eq!(rows(&mut txn), 6000);
        // a value's page alone, then the op over it writes what it writes over the whole set
        let (mut f, mut idx) = open(&unit, &SALT).unwrap();
        let op = PathOp { path: Vec::new(), op: Op::Remove(Value::Int(5)) };
        for p in op_paths(std::slice::from_ref(&op), &mut |v| Ok(v.clone())).unwrap().unwrap() {
            assert!(ensure_path(&mut txn, &tid, &ak, &mut idx, &mut f, &p.path, p.below).unwrap());
        }
        assert!(!idx.whole());
        let mut b = DeltaBuilder::new(&f, Writer::new(Ts::from_u64(2 << 16).unwrap(), node.clone(), w.range().hi));
        b.apply(&op, &AnyView).unwrap();
        let (d, _) = b.finish().unwrap();
        let mut full = DeltaBuilder::new(&body, Writer::new(Ts::from_u64(2 << 16).unwrap(), node, w.range().hi));
        full.apply(&op, &AnyView).unwrap();
        assert_eq!(full.finish().unwrap().0, d);
        load_all(&mut txn, &tid, &ak, &mut idx, &mut f).unwrap();
        f.join(d);
        let set = idx.sets.values().next().unwrap().clone();
        write_full(&mut txn, &tid, &ak, Some(&f), true, &SALT).unwrap();
        assert_eq!(rows(&mut txn), 5999);
        assert!(key_dots(&mut txn, &tid, &ak, &set, &Value::Int(5)).unwrap().is_empty());
        assert_eq!(key_dots(&mut txn, &tid, &ak, &set, &Value::Int(6)).unwrap().len(), 1);
        // links: by content hash, whatever blob holds the value
        let link = |b: u8| Value::link(osis_base::Link { hash: [7; 32], blob: osis_base::BlobId([b; 32]), suite: 1, key: [b; 32], salt: [0; 16] });
        assert_eq!(link(1), link(2));
        assert_eq!(key_row(&set, &link(1), None), key_row(&set, &link(2), None));
        assert_eq!(key_row(&set, &Value::List(vec![link(1)]), None), key_row(&set, &Value::List(vec![link(2)]), None));
        // a value with struct parts is matched as projected: not by the index
        let st = Value::Map(osis_base::ValueMap::from([(Value::Int(0), Value::Int(1))]));
        assert_eq!(op_paths(&[PathOp { path: Vec::new(), op: Op::Add(Value::List(vec![st.clone()])) }], &mut |v| Ok(v.clone())).unwrap(), None);
        assert_eq!(op_paths(&[PathOp { path: vec![PathSeg::Key(st.clone()), PathSeg::Key(Value::Int(1))], op: Op::Set(Value::Int(2)) }], &mut |v| Ok(v.clone())).unwrap(), None);
        assert_eq!(op_paths(&[PathOp { path: vec![PathSeg::Key(st)], op: Op::Put(Value::Int(2)) }], &mut |v| Ok(v.clone())).unwrap(), None);
    }

    // spec/crdt.md §5.5 (add v; remove v), spec/data-model.md §6 (two large values are equal iff their keyed content hashes are): ops by value over the pages a paged set's index finds write what they write
    // over the whole state, for floats, links (alone and nested), enums, empty values, with a
    // concurrent writer's elements joined in.
    #[test]
    fn set_index_differential() {
        use osis_base::Float;
        let (mut store, mut rng) = store();
        let (tid, ak) = (Tid::from_bytes([3; 15]), osis_base::Ak::new("app:s.0").unwrap());
        let nodes = [sess(1), sess(2)];
        let link = |h: u8, b: u8| Value::link(osis_base::Link { hash: [h; 32], blob: osis_base::BlobId([b; 32]), suite: 1, key: [b; 32], salt: [0; 16] });
        let pool = |i: u64| -> Value {
            match i % 14 {
                0 => Value::Float(Float::new(0.0)),
                1 => Value::Float(Float::new(-0.0)),
                2 => Value::Float(Float::new(f64::NAN)),
                3 => Value::Int(0),
                4 => Value::Bool(true),
                5 => Value::Bool(false),
                6 => link(1, (i % 3) as u8),
                7 => Value::Bytes(vec![1; 32]),
                8 => Value::List(vec![link(2, (i % 5) as u8), Value::Int(1)]),
                9 => Value::Enum(3, Some(Box::new(link(1, (i % 4) as u8)))),
                10 => Value::Enum(3, None),
                11 => Value::Set([link(4, (i % 2) as u8), Value::Int(9)].into_iter().collect()),
                12 => Value::Str(String::new()),
                _ => Value::Int(i as i64 % 50),
            }
        };
        let base = Value::Set((0..3000).map(|i| Value::Str(format!("padding-padding-{i:05}"))).chain((0..200).map(pool)).collect());
        let mut ts = 1u64 << 16;
        let mut w = Writer::new(Ts::from_u64(ts).unwrap(), nodes[0].clone(), 1);
        let mut st = create(&mut w, &AnyView, &base).unwrap();
        let mut ctrs = [w.range().hi, 1];
        let mut txn = store.transaction(&mut rng).unwrap();
        let (mut unit, i0) = write_full(&mut txn, &tid, &ak, Some(&st), false, &SALT).unwrap();
        assert!(i0.is_some());
        let mut orng = osis_crypto::SeededRng::from_u64(0);
        let mut r = |n: u64| osis_crypto::RngCore::next_u64(&mut orng) % n;
        let mut old = st.clone();
        let (mut mism, mut writes) = (0, 0);
        for step in 0..60 {
            ts += 1 << 16;
            let v = pool(r(1000));
            let op = PathOp { path: vec![], op: if r(2) == 0 { Op::Add(v) } else { Op::Remove(v) } };
            let wi = r(2) as usize;
            // writer 1 writes against an old snapshot (concurrent), writer 0 against the paged state
            if wi == 1 {
                let mut b = DeltaBuilder::new(&old, Writer::new(Ts::from_u64(ts).unwrap(), nodes[1].clone(), ctrs[1]));
                if b.apply(&op, &AnyView).is_err() { continue; }
                let Some((delta, range)) = b.finish() else { continue };
                ctrs[1] = range.hi;
                let (mut f, mut idx) = open(&unit, &SALT).unwrap();
                st.join(delta.clone());
                join_stored(&mut txn, &tid, &ak, &mut idx, &mut f, &mut unit, delta);
                if r(4) == 0 { old = st.clone(); }
                continue;
            }
            let (mut f, mut idx) = open(&unit, &SALT).unwrap();
            match op_paths(std::slice::from_ref(&op), &mut |v| Ok(v.clone())).unwrap() {
                Some(paths) => for p in &paths { ensure_path(&mut txn, &tid, &ak, &mut idx, &mut f, &p.path, p.below).unwrap(); },
                None => load_all(&mut txn, &tid, &ak, &mut idx, &mut f).unwrap(),
            }
            let mut b = DeltaBuilder::new(&f, Writer::new(Ts::from_u64(ts).unwrap(), nodes[0].clone(), ctrs[0]));
            let mut full = DeltaBuilder::new(&st, Writer::new(Ts::from_u64(ts).unwrap(), nodes[0].clone(), ctrs[0]));
            let (ok, ok_full) = (b.apply(&op, &AnyView).is_ok(), full.apply(&op, &AnyView).is_ok());
            assert_eq!(ok, ok_full);
            if !ok { continue; }
            let (got, want) = (b.finish(), full.finish());
            if got.as_ref().map(|x| &x.0) != want.as_ref().map(|x| &x.0) {
                mism += 1;
                println!("mismatch at step {step}: {op:?}");
            }
            let Some((delta, range)) = want else { continue };
            writes += 1;
            ctrs[0] = range.hi;
            load_all(&mut txn, &tid, &ak, &mut idx, &mut f).unwrap();
            st.join(delta.clone()); f.join(delta);
            unit = write_full(&mut txn, &tid, &ak, Some(&f), true, &SALT).unwrap().0;
        }
        assert!(writes > 10, "{writes} writes");
        assert_eq!(mism, 0);
    }
    // spec: none (local store paging, for notes/test-scale.md, Scale: a change costs O(change) at any
    // depth; and spec/sync.md §2 Bounded input: no peer input causes unbounded work); notes/local-store.md (Units): a state with large collections inside map
    // entries pages each of them. Random edits, each made in a fresh session that loads only the
    // pages the edit touches (or everything where it does not fit), written page by page: a
    // whole load from the store always gives the reference state back, and reads by key in a
    // fresh session load the pages of that key only and read what the whole state reads.
    #[test]
    fn lazy_nested_paging() {
        let (mut store, mut rng) = store();
        let (tid, ak) = (Tid::from_bytes([3; 15]), osis_base::Ak::new("app:nested.0").unwrap());
        let node = sess(1);
        let big_set = Value::Set((0..2000).map(|i| Value::Str(format!("s{i}"))).collect());
        let v = Value::Map(
            [
                (Value::Str("big".into()), ints(2500, 1)),
                (Value::Str("small".into()), ints(3, 1)),
                (Value::Str("tags".into()), big_set),
                (Value::Str("x".into()), Value::Int(1)),
            ]
            .into_iter()
            .collect(),
        );
        let mut ts = 1u64 << 16;
        let mut w = Writer::new(Ts::from_u64(ts).unwrap(), node.clone(), 1);
        let mut st = create(&mut w, &AnyView, &v).unwrap();
        let mut ctr = w.range().hi;
        let mut txn = store.transaction(&mut rng).unwrap();
        let (mut unit, idx) = write_full(&mut txn, &tid, &ak, Some(&st), false, &SALT).unwrap();
        assert!(idx.unwrap().sets() >= 2);
        let whole = |txn: &mut Transaction<'_>, unit: &[u8]| {
            let (mut f, mut idx) = open(unit, &SALT).unwrap();
            load_all(txn, &tid, &ak, &mut idx, &mut f).unwrap();
            f
        };
        assert_eq!(whole(&mut txn, &unit), st);
        let mut orng = osis_crypto::SeededRng::from_u64(0);
        let mut r = |n: u64| osis_crypto::RngCore::next_u64(&mut orng) % n;
        let (mut in_place, mut partial) = (0, 0);
        for step in 0..30 {
            ts += 1 << 16;
            let key = |s: &str| PathSeg::Key(Value::Str(s.into()));
            let op = match r(6) {
                0 => PathOp { path: vec![key("big"), PathSeg::Key(Value::Int(r(3000) as i64))], op: Op::Set(Value::Int(-(step as i64))) },
                1 => PathOp { path: vec![key("big")], op: Op::Remove(Value::Int(r(2500) as i64)) },
                2 if r(2) == 0 => PathOp { path: vec![key("tags")], op: Op::Add(Value::Str(format!("n{step}"))) },
                2 => PathOp { path: vec![key("tags")], op: Op::Remove(Value::Str(format!("s{}", r(2000)))) },
                3 => PathOp { path: vec![key("small"), PathSeg::Key(Value::Int(r(10) as i64))], op: Op::Set(Value::Int(7)) },
                4 => PathOp { path: vec![PathSeg::Key(Value::Str(format!("k{}", r(5))))], op: Op::Set(ints(3, 2)) },
                _ => PathOp { path: vec![key("x")], op: Op::Set(Value::Int(step as i64)) },
            };
            // a fresh session: the skeleton, then the pages the op addresses
            let (mut f, mut idx) = open(&unit, &SALT).unwrap();
            match op_paths(std::slice::from_ref(&op), &mut |v| Ok(v.clone())).unwrap() {
                Some(paths) => {
                    for p in &paths {
                        assert!(ensure_path(&mut txn, &tid, &ak, &mut idx, &mut f, &p.path, p.below).unwrap());
                    }
                    partial += usize::from(!idx.whole());
                }
                None => load_all(&mut txn, &tid, &ak, &mut idx, &mut f).unwrap(),
            }
            let mut b = DeltaBuilder::new(&f, Writer::new(Ts::from_u64(ts).unwrap(), node.clone(), ctr));
            let mut full = DeltaBuilder::new(&st, Writer::new(Ts::from_u64(ts).unwrap(), node.clone(), ctr));
            let (ok, ok_full) = (b.apply(&op, &AnyView).is_ok(), full.apply(&op, &AnyView).is_ok());
            assert_eq!(ok, ok_full, "step {step}");
            if !ok {
                continue;
            }
            // the op over the loaded pages writes what it writes over the whole state
            let (got, want) = (b.finish(), full.finish());
            assert_eq!(got.as_ref().map(|x| &x.0), want.as_ref().map(|x| &x.0), "step {step}: {op:?}");
            let Some((delta, range)) = got else { continue };
            ctr = range.hi;
            st.join(delta.clone());
            if join_stored(&mut txn, &tid, &ak, &mut idx, &mut f, &mut unit, delta) {
                in_place += 1;
            } else {
                assert_eq!(f, st, "step {step}");
            }
            assert_eq!(whole(&mut txn, &unit), st, "step {step}: {op:?}");
            // a read by key in a fresh session
            let k = PathSeg::Key(Value::Int(r(2600) as i64));
            let (mut f, mut idx) = open(&unit, &SALT).unwrap();
            assert!(ensure_path(&mut txn, &tid, &ak, &mut idx, &mut f, &[key("big"), k.clone()], true).unwrap());
            assert!(!idx.whole(), "one key loads a page or two");
            assert_eq!(f.at(&[key("big"), k.clone()]).and_then(|x| x.read()), st.at(&[key("big"), k]).and_then(|x| x.read()));
        }
        assert!(in_place >= 20, "{in_place} of 30 written in place");
        assert!(partial >= 10, "{partial} of 30 made over some pages only");
    }

    // spec/crdt.md §5.6, §8: a replace, put or removal of a whole position reads nothing below it
    // (its reset covers it). Over the skeleton and the pages of the keys on its path alone
    // (`op_paths`, `ensure_path` not below), each writes what it writes over the whole state, at
    // the root, at an entry holding a paged collection, at a paged map's key and at a plain key.
    #[test]
    fn whole_position_writes_read_no_page_below() {
        let (mut store, mut rng) = store();
        let (tid, ak) = (Tid::from_bytes([4; 15]), osis_base::Ak::new("app:whole.0").unwrap());
        let node = sess(1);
        let key = |s: &str| PathSeg::Key(Value::Str(s.into()));
        let v = Value::Map(
            [
                (Value::Str("big".into()), ints(2500, 1)),
                (Value::Str("tags".into()), Value::Set((0..2000).map(|i| Value::Str(format!("s{i}"))).collect())),
                (Value::Str("x".into()), Value::Int(1)),
            ]
            .into_iter()
            .collect(),
        );
        let mut w = Writer::new(Ts::from_u64(1 << 16).unwrap(), node.clone(), 1);
        let st = create(&mut w, &AnyView, &v).unwrap();
        let mut txn = store.transaction(&mut rng).unwrap();
        let (unit, idx) = write_full(&mut txn, &tid, &ak, Some(&st), false, &SALT).unwrap();
        assert!(idx.unwrap().sets() >= 2);
        let ops = [
            PathOp { path: Vec::new(), op: Op::Replace(ints(2, 9)) },
            PathOp { path: Vec::new(), op: Op::Replace(Value::Int(9)) },
            PathOp { path: Vec::new(), op: Op::RemoveAspect },
            PathOp { path: vec![key("big")], op: Op::Replace(ints(2, 9)) },
            PathOp { path: vec![key("tags")], op: Op::Replace(Value::Int(9)) },
            PathOp { path: vec![key("big"), PathSeg::Key(Value::Int(7))], op: Op::Replace(Value::Int(9)) },
            PathOp { path: vec![key("big"), PathSeg::Key(Value::Int(9000))], op: Op::Put(Value::Int(9)) },
            PathOp { path: vec![key("x")], op: Op::Replace(ints(2, 9)) },
        ];
        for op in ops {
            let (mut f, mut idx) = open(&unit, &SALT).unwrap();
            for p in op_paths(std::slice::from_ref(&op), &mut |v| Ok(v.clone())).unwrap().unwrap() {
                assert!(!p.below, "{op:?}");
                assert!(ensure_path(&mut txn, &tid, &ak, &mut idx, &mut f, &p.path, p.below).unwrap());
            }
            let loaded: usize = idx.sets.values().map(|s| s.loaded.len()).sum();
            assert!(loaded <= 2, "{op:?}: {loaded} pages");
            let at = |s: &Fragment| {
                let mut b = DeltaBuilder::new(s, Writer::new(Ts::from_u64(2 << 16).unwrap(), node.clone(), w.range().hi));
                b.apply(&op, &AnyView).unwrap();
                b.finish().map(|x| x.0)
            };
            assert_eq!(at(&f), at(&st), "{op:?}");
        }
    }

    /// A struct with a padding map (field 0) and a sequence (field 1): a text, or a list of strings.
    #[derive(Clone, Copy)]
    enum SeqView {
        Root(bool),
        Seq(bool),
        Any,
    }

    impl osis_crdt::View for SeqView {
        fn encoding(&self) -> Option<Encoding> {
            match self {
                SeqView::Root(_) => Some(Encoding::Struct),
                SeqView::Seq(true) => Some(Encoding::Text),
                SeqView::Seq(false) => Some(Encoding::List),
                SeqView::Any => None,
            }
        }
        fn project<'a>(&self, v: &'a Value) -> Option<std::borrow::Cow<'a, Value>> {
            Some(std::borrow::Cow::Borrowed(v))
        }
        fn field(&self, id: u64) -> Option<SeqView> {
            match self {
                SeqView::Root(text) if id == 1 => Some(SeqView::Seq(*text)),
                _ => Some(SeqView::Any),
            }
        }
        fn field_default(&self, _: u64) -> Option<Value> {
            None
        }
        fn case(&self, _: u64) -> Option<SeqView> {
            None
        }
        fn element(&self) -> Option<SeqView> {
            Some(SeqView::Any)
        }
        fn key(&self) -> Option<SeqView> {
            Some(SeqView::Any)
        }
    }

    /// Items of the sequence: 4-byte chars (a text) or 30-byte strings (a list).
    fn seq_items(text: bool, from: u64, n: u64) -> Vec<Value> {
        (from..from + n)
            // a text not periodic (an edit's window repeated elsewhere matches whole)
            .map(|i| if text { Value::Str(char::from_u32(0x1F600 + (mix(i) % 64) as u32).unwrap().to_string()) } else { Value::Str(format!("item-{i:08}-padding-padding")) })
            .collect()
    }

    /// splitmix64's finalizer.
    fn mix(i: u64) -> u64 {
        let mut z = i.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn seq_value(text: bool, n: u64) -> Value {
        let items = seq_items(text, 0, n);
        let seq = if text { Value::Str(items.iter().map(|v| if let Value::Str(x) = v { x.as_str() } else { "" }).collect()) } else { Value::List(items) };
        // padding: a large map, in pages of its own
        let pad = Value::Map((0..300).map(|i| (Value::Int(i), Value::Str("p".repeat(250)))).collect());
        Value::Map([(Value::Int(0), pad), (Value::Int(1), seq)].into_iter().collect())
    }

    /// The visible elements of the sequence (field 1) of `f` by a whole pass of a fresh copy.
    fn vis_whole(f: &Fragment) -> Vec<Dot> {
        let fresh = decode(&encode(&f.at(&[PathSeg::Field(1)]).unwrap()).unwrap()).unwrap();
        fresh.visible_range(0..usize::MAX).unwrap()
    }

    // spec/crdt.md §5.7 (index paths never go on the wire): ops by index, §6 (a deterministic function of state), §8: a paged
    // text or list keeps its placement in the store, exactly a whole pass of the state's: random
    // inserts, deletes and moves by two writers (one writing against an old state: concurrent,
    // joined as received), each in the running session or a fresh one, written page by page;
    // after each, the placement read from the store equals a whole pass over the state loaded
    // whole, and a read by index in a fresh session loads a few pages and reads what the whole
    // state reads.
    #[test]
    fn seq_placement_differential_text() {
        seq_placement_run(true, 3_000);
    }

    // spec/crdt.md §5.7, §6, §8: as `seq_placement_differential_text`, for a list.
    #[test]
    fn seq_placement_differential_list() {
        seq_placement_run(false, 1_000);
    }

    // spec/crdt.md §4.2, §5.7 (`replace`: the old records go), §6, §8: as
    // `seq_placement_differential_text` over a text replaced before the edits, with
    // long received inserts (strips of them leave runs that span pages).
    #[test]
    fn seq_placement_differential_after_reset() {
        seq_placement_run_with(true, 3_000, true);
    }

    fn seq_placement_run(text: bool, n: u64) {
        seq_placement_run_with(text, n, false)
    }

    fn seq_placement_run_with(text: bool, n: u64, reset: bool) {
        let (mut store, mut rng) = store();
        let (tid, ak) = (Tid::from_bytes([7; 15]), osis_base::Ak::new("app:seq.0").unwrap());
        let nodes = [sess(1), sess(2)];
        let view = SeqView::Root(text);
        let field = || vec![PathSeg::Field(1)];
        let mut ts = 1u64 << 16;
        let mut w = Writer::new(Ts::from_u64(ts).unwrap(), nodes[0].clone(), 1);
        let mut st = create(&mut w, &view, &seq_value(text, n)).unwrap();
        let mut ctrs = [w.range().hi, 1];
        if reset {
            ts += 1 << 16;
            let items = seq_items(text, n, n);
            let v = if text { Value::Str(items.iter().map(|v| if let Value::Str(x) = v { x.as_str() } else { "" }).collect()) } else { Value::List(items) };
            let mut b = DeltaBuilder::new(&st, Writer::new(Ts::from_u64(ts).unwrap(), nodes[0].clone(), ctrs[0]));
            b.apply(&PathOp { path: field(), op: Op::Replace(v) }, &view).unwrap();
            let (d, range) = b.finish().unwrap();
            ctrs[0] = range.hi;
            st.join(d);
        }
        let mut txn = store.transaction(&mut rng).unwrap();
        let (mut unit, i0) = write_full(&mut txn, &tid, &ak, Some(&st), false, &SALT).unwrap();
        let i0 = i0.unwrap();
        assert!(i0.sets.values().any(is_seq), "the sequence is paged");
        let mut session = Some((st.clone(), i0));
        let whole = |txn: &mut Transaction<'_>, unit: &[u8]| {
            let (mut f, mut idx) = open(unit, &SALT).unwrap();
            load_all(txn, &tid, &ak, &mut idx, &mut f).unwrap();
            f
        };
        let mut orng = osis_crypto::SeededRng::from_u64(0);
        let mut r = |n: u64| osis_crypto::RngCore::next_u64(&mut orng) % n.max(1);
        let mut old = st.clone();
        // writer 1's deltas, for strips of their bodies: whether each is a long insert (a reset
        // run's: past a page), and its counters
        let mut received: Vec<(bool, osis_crdt::CounterRange)> = Vec::new();
        // every body joined (the first state one), and writer 1's ranges gone: a strip rebuilds
        // the state as their join without the gone writes, as the engine does (spec/crdt.md §4.7)
        let mut bodies = vec![st.clone()];
        let mut gone: Vec<osis_crdt::CounterRange> = Vec::new();
        let mut long_strips = 0;
        let (mut in_place, mut kept, mut fresh_item, mut rebuilt, mut cold, mut kept_placement) = (0, 0, n, 0, 0, 0);
        let idx_of = |unit: &[u8]| open(unit, &SALT).unwrap().1;
        let mut kinds = [0usize; 3];
        for step in 0..36 {
            ts += 1 << 16;
            // the running session (its placement invalidated already, or not) or a fresh one
            let (mut f, mut idx) = match session.take() {
                Some(x) if r(2) == 0 => {
                    kept += 1;
                    x
                }
                _ => open(&unit, &SALT).unwrap(),
            };
            // every twelfth step a special kind in turn, the rest random: an invalidation (9),
            // a validity rebuild (11), a strip of a received body (8)
            let kind = if step % 12 == 11 { [9, 11, 8][(step / 12) as usize % 3] } else { r(12) };
            if kind >= 8 && !received.is_empty() || kind >= 10 {
                let k = match kind {
                    8 => 0,
                    9 | 10 => 1,
                    _ => 2,
                };
                kinds[k] += 1;
                match k {
                    // an expiry or purge of a received body: its writes gone, the state rebuilt
                    // from the bodies without them and written whole again
                    0 => {
                        // a reset run strips a long insert where one was received
                        let at = r(received.len() as u64) as usize;
                        let (long, range) = received.iter().rev().find(|x| reset && x.0).copied().unwrap_or(received[at]);
                        long_strips += usize::from(long);
                        gone.push(range);
                        let pred = |d: &Dot| d.origin().src == sess(2) && gone.iter().any(|g| (g.lo..g.hi).contains(&d.origin().ctr));
                        let mut rebuilt_st: Option<Fragment> = None;
                        for b in &bodies {
                            let mut b = b.clone();
                            b.remove_gone(&pred);
                            match &mut rebuilt_st {
                                Some(x) => {
                                    x.join(b);
                                }
                                None => rebuilt_st = Some(b),
                            }
                        }
                        st = rebuilt_st.unwrap();
                        f = st.clone();
                        let (u, i) = write_full(&mut txn, &tid, &ak, Some(&f), true, &SALT).unwrap();
                        unit = u;
                        idx = i.unwrap();
                    }
                    // a write the stored placement cannot follow (`write_touched`): invalidated,
                    // the writing transaction lays it out anew (`unplaced`)
                    1 => {
                        if let Some(set) = idx.sets.values_mut().find(|s| is_seq(s)) {
                            invalidate_placement(&mut txn, &tid, &ak, set, Shred::No).unwrap();
                        }
                        unit = unit_state(&f.reduced(&idx.paths), &idx).unwrap();
                    }
                    // a validity rebuild: the whole state written again
                    _ => {
                        load_all(&mut txn, &tid, &ak, &mut idx, &mut f).unwrap();
                        let (u, i) = write_full(&mut txn, &tid, &ak, Some(&f), true, &SALT).unwrap();
                        unit = u;
                        idx = i.unwrap();
                    }
                }
            } else {
                // writer 1 first, so a body to strip is received
                let wi = if received.is_empty() { 1 } else { r(3) as usize % 2 };
                let base = if wi == 1 { &old } else { &st };
                let len = base.at(&field()).and_then(|s| s.visible_range(0..usize::MAX)).map_or(0, |v| v.len()) as u64;
                let mut long = false;
                let op = match r(8) {
                    0..=2 => {
                        long = reset && wi == 1 && r(2) == 0;
                        let k = if long { 4000 } else { 1 + r(3) };
                        fresh_item += k;
                        Op::Insert { at: r(len + 1) as usize, items: seq_items(text, fresh_item, k) }
                    }
                    3 | 4 => {
                        let most = if r(5) == 0 { 600 } else { 20 };
                        Op::Delete { at: r(len) as usize, len: 1 + r(most) as usize }
                    }
                    5 | 6 => {
                        let l = 1 + r(10);
                        Op::Move { at: r(len) as usize, len: l as usize, to: r(len.saturating_sub(l) + 1) as usize }
                    }
                    _ => Op::Insert { at: 0, items: seq_items(text, fresh_item, 1) },
                };
                let op = PathOp { path: field(), op };
                let mut b = DeltaBuilder::new(base, Writer::new(Ts::from_u64(ts).unwrap(), nodes[wi].clone(), ctrs[wi]));
                let Some((delta, range)) = b.apply(&op, &view).ok().and_then(|_| b.finish()) else {
                    session = Some((f, idx));
                    continue;
                };
                // a local op by index in a session that has not loaded the sequence whole: run on
                // the pages loaded through the stored placement, it writes what it writes on the
                // whole state
                if wi == 0
                    && attach_ops(&mut txn, &tid, &ak, &mut idx, &mut f, std::slice::from_ref(&op), &[], &Dot::new(nodes[wi].clone(), ctrs[wi])).unwrap()
                {
                    let got = run_cold(&mut txn, &tid, &ak, &mut idx, &mut f, &op, &view, || Writer::new(Ts::from_u64(ts).unwrap(), nodes[0].clone(), ctrs[0]));
                    assert!(got == Some((delta.clone(), range)), "step {step}: {:?} on the pages loaded\n got {got:?}\n want {:?}", op.op, (&delta, range));
                    assert!(!idx.whole());
                    cold += 1;
                }
                ctrs[wi] = range.hi;
                if wi == 1 {
                    received.push((long, range));
                }
                bodies.push(delta.clone());
                st.join(delta.clone());
                in_place += usize::from(join_stored(&mut txn, &tid, &ak, &mut idx, &mut f, &mut unit, delta));
                if wi == 0 && r(3) == 0 {
                    old = st.clone();
                }
            }
            session = Some((f, idx));
            // every stored page holds whole records: none starts before its range or ends past it
            if let Some(set) = idx_of(&unit).sets.values().find(|s| is_seq(s)) {
                let t = table(&mut txn, &tid, &ak).unwrap();
                for (_, v) in txn.table_range(t, &set.prefix(), Some(&set.id.saturating_add(1).to_be_bytes()), 10_000).unwrap() {
                    let ((lo, hi), pf) = parse_page_row(&v).unwrap();
                    for (d, span) in pf.elem_spans() {
                        let last = Dot { src: d.src.clone(), ctr: d.ctr + span - 1 };
                        assert!(lo.as_ref().is_none_or(|l| *l <= d) && hi.as_ref().is_none_or(|h| last < *h), "step {step}: record {d:?}+{span} outside its page {lo:?}..{hi:?}");
                    }
                }
            }
            // pages hold what a snapshot carries (deleted chars dropped): compare those bytes
            if step % 6 == 5 {
                assert!(encode(&whole(&mut txn, &unit)).unwrap() == encode(&st).unwrap(), "step {step}");
            }
            // the stored placement, when present, is a whole pass's; when invalidated, it is laid
            // out anew from the whole sequence (in the one session, as the engine's transaction
            // end does)
            let want = vis_whole(&st);
            let read_all = |txn: &mut Transaction<'_>, unit: &[u8]| {
                let (mut f, mut idx) = open(unit, &SALT).unwrap();
                seq_range(txn, &tid, &ak, &mut idx, &mut f, &field(), 0..usize::MAX).unwrap()
            };
            if let Some(set) = idx_of(&unit).sets.values().find(|s| is_seq(s))
                && let Some(stored) = stored_place(&mut txn, &tid, &ak, set)
            {
                assert!(stored.order() == place_whole_pass(&st).order(), "step {step}: stored placement differs from a whole pass");
                kept_placement += 1;
            }
            let mut got = read_all(&mut txn, &unit);
            if let Ranged::Damaged = &got {
                let p = &[Step::Field(1)];
                rebuilt += 1;
                let (mut f, mut idx) = session.take().unwrap();
                ensure_path(&mut txn, &tid, &ak, &mut idx, &mut f, &field(), true).unwrap();
                rebuild_placement(&mut txn, &tid, &ak, &mut idx, &mut f, p).unwrap();
                session = Some((f, idx));
                got = read_all(&mut txn, &unit);
            }
            let Ranged::Read(p, dots, total) = got else { panic!("step {step}: no placement after a rebuild") };
            assert_eq!((dots.len(), total), (want.len(), want.len()), "step {step}");
            assert!(dots == want, "step {step}: placement differs from a whole pass");
            assert_eq!(p, vec![Step::Field(1)]);
            // a read by index in a fresh session: a few pages
            let lo = r(want.len() as u64) as usize;
            let (mut f, mut idx) = open(&unit, &SALT).unwrap();
            let Ranged::Read(p, dots, _) = seq_range(&mut txn, &tid, &ak, &mut idx, &mut f, &field(), lo..lo + 40).unwrap() else { panic!() };
            let pages = idx.sets.get(&p).unwrap().loaded.len();
            let total_pages = whole_pages(&mut txn, &tid, &ak, idx.sets.get(&p).unwrap());
            // the pages holding the elements read (dot order is not placement order)
            assert!(pages < total_pages, "step {step}: {pages} of {total_pages} pages loaded");
            let ref_seq = st.at(&field()).unwrap();
            assert_eq!(f.at_steps(&p).unwrap().read_elems(&dots), ref_seq.read_elems(&ref_seq.visible_range(lo..lo + 40).unwrap()), "step {step}");
            // a reversed range reads empty
            let (mut f, mut idx) = open(&unit, &SALT).unwrap();
            let Ranged::Read(_, dots, _) = seq_range(&mut txn, &tid, &ak, &mut idx, &mut f, &field(), std::ops::Range { start: 10, end: 5 }).unwrap() else { panic!() };
            assert!(dots.is_empty());
        }
        assert!(in_place >= 8, "{in_place} written in place");
        assert!(kept >= 4, "{kept} steps in a running session");
        assert!(rebuilt >= 4, "{rebuilt} placements rebuilt");
        assert!(cold >= 4 && kept_placement >= 20, "{cold} edits through the stored placement, {kept_placement} writes kept it");
        assert!(kinds.iter().all(|k| *k >= 1), "strip, placement invalidated, validity rebuild: {kinds:?}");
        assert!(!reset || long_strips >= 1, "no long received insert stripped");
    }

    /// Whether the records of `d`'s sequence (field 1) fall on a node of a broken cycle (spec/crdt.md §6.2) in
    /// a whole pass of `st`'s.
    fn on_cycle(st: &Fragment, d: &Fragment) -> bool {
        let p = place_whole_pass(st);
        let top = p.top();
        let recs = d.at_steps(&[Step::Field(1)]).map(Fragment::elem_spans).unwrap_or_default();
        let overlaps = |r: &osis_crdt::PlaceRow| recs.iter().any(|(x, n)| x.src == r.dot.src && x.ctr < r.dot.ctr + r.span && r.dot.ctr < x.ctr + n);
        top.blocks.iter().flat_map(|b| p.rows(b.id).unwrap_or_default()).any(|r| top.cyc.contains(&r.dot) && overlaps(&r))
    }

    /// The placement of the sequence (field 1) of `f` by a whole pass of a fresh copy.
    fn place_whole_pass(f: &Fragment) -> SeqPlace {
        let fresh = decode(&encode(&f.at(&[PathSeg::Field(1)]).unwrap()).unwrap()).unwrap();
        fresh.seq_place().unwrap()
    }

    /// The stored placement of `set` read whole from the store, if present (its top not
    /// removed); its rows must fit.
    fn stored_place(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, set: &PageSet) -> Option<SeqPlace> {
        let mut s = set.clone();
        s.place = Place::Unread;
        let mut p = held(txn, tid, ak, &mut s).unwrap()?;
        let pt = txn.table(tid, ak, PLACE_TABLE).unwrap()?;
        let (bs, cs) = p.stubs();
        assert!(fill_place(txn, pt, &s, &mut p, &bs, &cs).unwrap(), "stored rows fit their counts");
        assert!(p.complete());
        Some(p)
    }

    /// `run` on the pages loaded of a state prepared by `attach_ops`, loading what it misses and
    /// running again until it misses nothing (as `run_attached` does); `None` if the runs gave up
    /// (the engine then loads whole).
    fn run_ops<T>(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &mut StatePages, f: &mut Fragment, run: impl Fn(&Fragment) -> T) -> Option<T> {
        let mut runs = Runs::default();
        loop {
            let got = run(f);
            match absorb(txn, tid, ak, idx, f, &mut runs).unwrap() {
                Some(false) => return Some(got),
                Some(true) => {}
                None => return None,
            }
        }
    }

    /// Runs `op` on the pages loaded of a state prepared by `attach_ops`, loading what it misses
    /// until nothing is (as `commit_in` does).
    #[allow(clippy::too_many_arguments)]
    fn run_cold(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &mut StatePages, f: &mut Fragment, op: &PathOp, view: &SeqView, w: impl Fn() -> Writer) -> Option<(Fragment, osis_crdt::CounterRange)> {
        let run = |f: &Fragment| {
            let mut b = DeltaBuilder::new(f, w());
            b.apply(op, view).ok().and_then(|_| b.finish())
        };
        run_ops(txn, tid, ak, idx, f, run).expect("gave up on the pages loaded")
    }

    /// A choice `seq_cold_edits` asks of its plan, at a step, among `n`.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum Pick {
        /// 0 (of 3): a received delta, made against an older state; else the writer's own.
        Writer,
        /// The op: 0, 1 insert; 2 insert at the start; 3 move; 4, 5 delete; 6 edit against the read
        /// (the step's first op), else insert.
        Kind,
        /// Where an op starts.
        At,
        /// An insert's items less one, a move's length less one, a delete's length less one.
        Len,
        /// 0: a long delete (up to 50), else a short one (up to 4).
        Long,
        /// An edit's deleted chars; its inserted ones.
        Cut,
    }

    // spec/crdt.md §5.7, §6, §8: ops by index into a paged text (inserts, deletes, moves, two in
    // one commit; edits against the read, as a text session writes) and received deltas from
    // another writer (concurrent: made against an older state), each in a new session, run on the
    // pages loaded through the stored placement and keeping it: after each, the stored placement
    // (rows, depths, waiting anchors) is a whole pass's, each loaded a few pages and blocks, and its
    // blocks split as they grow. 48 steps built on purpose: each kind of op at spread positions, a
    // received delta every third step, two ops every fourth.
    #[test]
    fn seq_cold_edits_keep_placement() {
        // the kinds in turn, every op kind in each run of 12
        const KINDS: [u64; 12] = [0, 3, 4, 6, 2, 3, 6, 5, 1, 3, 6, 4];
        let mut ops = 0u64;
        let (received, moves, edits, relaid) = seq_cold_edits(0, 48, &mut |_| true, &mut |pick, step, n| {
            let x = match pick {
                Pick::Writer => u64::from(step % 3 != 1),
                Pick::Kind => {
                    ops += 1;
                    KINDS[(ops % 12) as usize]
                }
                // spread over the text, the start and the end included
                Pick::At => n * ((step * 5 + ops) % 9) / 8,
                Pick::Len | Pick::Cut => (step + ops) % n,
                Pick::Long => ops % 4,
            };
            x.min(n.saturating_sub(1))
        });
        assert!(received >= 16 && moves >= 15 && edits >= 12, "{received} received, {moves} moves, {edits} edits");
        assert_eq!(relaid, 0, "placements laid out anew");
    }

    /// Where the seq tests' text lives.
    fn text_at() -> (Tid, Ak) {
        (Tid::from_bytes([9; 15]), Ak::new("app:seq.0").unwrap())
    }

    /// The text of `seq_value(true, 4_000)` at field 1, by `sess(1)` from counter 1: the state
    /// and the writer's next counter.
    fn text() -> (Fragment, u64) {
        let mut w = Writer::new(Ts::from_u64(1 << 16).unwrap(), sess(1), 1);
        let st = create(&mut w, &SeqView::Root(true), &seq_value(true, 4_000)).unwrap();
        (st, w.range().hi)
    }

    /// `st` written whole at `text_at`: its unit.
    fn write_text(txn: &mut Transaction<'_>, st: &Fragment) -> Vec<u8> {
        let (tid, ak) = text_at();
        write_full(txn, &tid, &ak, Some(st), false, &SALT).unwrap().0
    }

    /// `ops` at field 1.
    fn at_text(ops: Vec<Op>) -> Vec<PathOp> {
        ops.into_iter().map(|op| PathOp { path: vec![PathSeg::Field(1)], op }).collect()
    }

    /// The delta of `ops` on `st` by `sess(node)` from counter `lo` at `ts << 16` (`None`: an op
    /// failed).
    fn text_delta(st: &Fragment, ops: &[PathOp], ts: u64, node: u8, lo: u64) -> Option<(Fragment, osis_crdt::CounterRange)> {
        let mut b = DeltaBuilder::new(st, Writer::new(Ts::from_u64(ts << 16).unwrap(), sess(node), lo));
        ops.iter().try_for_each(|o| b.apply(o, &SeqView::Root(true)).map(|_| ())).ok()?;
        b.finish()
    }

    /// Joins `delta` into the paged text `f` (`idx`) through its pages, and into `st` beside:
    /// the join keeps the stored placement (not loaded whole), a whole pass's.
    fn join_kept(txn: &mut Transaction<'_>, idx: &mut StatePages, f: &mut Fragment, st: &mut Fragment, delta: Fragment) {
        let (tid, ak) = text_at();
        let t = touch_of(&delta, Some(idx)).unwrap();
        assert!(ensure_touch(txn, &tid, &ak, idx, f, &t).unwrap());
        f.join(delta.clone());
        st.join(delta);
        assert!(matches!(write_touched(txn, idx, &tid, &ak, f, &t, Shred::No).unwrap(), Some(None)));
        let set = idx.sets.values().find(|s| is_seq(s)).unwrap();
        assert!(!set.whole && matches!(set.place, Place::Held(_)), "placement kept");
        assert!(stored_place(txn, &tid, &ak, set).unwrap().order() == place_whole_pass(st).order());
    }

    /// `join_kept` of a received `delta` into the text stored as `unit`, in a new session.
    fn received_kept(txn: &mut Transaction<'_>, unit: &[u8], st: &mut Fragment, delta: Fragment) {
        let (mut f, mut idx) = open(unit, &SALT).unwrap();
        join_kept(txn, &mut idx, &mut f, st, delta);
    }

    /// An own commit of `ops` by `sess(1)` from counter `ctr` at `ts << 16` on the text stored as
    /// `unit`, in a new session, run on the pages (`attach_ops`, `run_ops`): the delta the whole
    /// state `st` gives, then joined (`join_kept`). The runs it took.
    fn own_kept(txn: &mut Transaction<'_>, unit: &[u8], st: &mut Fragment, ops: &[PathOp], ts: u64, ctr: u64) -> usize {
        let (tid, ak) = text_at();
        let runs = std::cell::Cell::new(0);
        let run = |f: &Fragment| {
            runs.set(runs.get() + 1);
            text_delta(f, ops, ts, 1, ctr)
        };
        let want = run(st).unwrap();
        runs.set(0);
        let (mut f, mut idx) = open(unit, &SALT).unwrap();
        assert!(attach_ops(txn, &tid, &ak, &mut idx, &mut f, ops, &[], &Dot::new(sess(1), ctr)).unwrap());
        assert!(run_ops(txn, &tid, &ak, &mut idx, &mut f, run).flatten().as_ref() == Some(&want), "same delta as on the whole state");
        let n = runs.get();
        join_kept(txn, &mut idx, &mut f, st, want.0);
        n
    }

    // spec/crdt.md §5.7, §6, §8: a received delta moving a range and inserting far from both
    // ends, in a new session: its follow misses rows, dot-map chunks and records at three places
    // in the text, each dry run stopping at its first miss, so it takes many dry runs of little
    // work each; the join follows the stored placement and keeps it.
    #[test]
    fn seq_received_move_and_insert_keeps_placement() {
        let (mut store, mut rng) = store();
        let mut txn = store.transaction(&mut rng).unwrap();
        let (mut st, _) = text();
        let unit = write_text(&mut txn, &st);
        let ops = at_text(vec![Op::Move { at: 2_000, len: 4, to: 100 }, Op::Insert { at: 3_500, items: seq_items(true, 0, 3) }]);
        let (delta, _) = text_delta(&st, &ops, 2, 2, 1).unwrap();
        received_kept(&mut txn, &unit, &mut st, delta);
    }

    // spec/crdt.md §5.7, §6, §8: an own commit of an insert and a move far apart, in a new session:
    // the move names indices after the insert; taken back to the stored sequence, what both read
    // (and where the new elements go) is loaded before the first run, so one run writes what the
    // whole state gives, through the stored placement, which the join keeps.
    #[test]
    fn seq_insert_and_move_loaded_ahead() {
        let (mut store, mut rng) = store();
        let mut txn = store.transaction(&mut rng).unwrap();
        let (mut st, ctr) = text();
        let unit = write_text(&mut txn, &st);
        let ops = at_text(vec![Op::Insert { at: 3_114, items: seq_items(true, 0, 3) }, Op::Move { at: 1_167, len: 4, to: 3_603 }]);
        assert_eq!(own_kept(&mut txn, &unit, &mut st, &ops, 2, ctr), 1, "loaded before the first run");
    }

    // spec/crdt.md §5.7, §6, §8: a delta of deletes and moves at far-apart places, received or an
    // own commit, in a new session: its follow misses rows at each place (a cut, a moved subtree
    // and its anchor, a flip) and records. Every record is planned and every row looked up by dot
    // before the follow changes anything, so those misses come in a few cheap runs, not a run
    // each repeating every placement before it: within the runs' budget, the join keeps the
    // placement and the commit writes what it writes on the whole state.
    #[test]
    fn seq_far_apart_misses_found_together() {
        let (mut store, mut rng) = store();
        let mut txn = store.transaction(&mut rng).unwrap();
        let (mut st, ctr) = text();
        let unit = write_text(&mut txn, &st);
        // received from another writer
        let recv = at_text(vec![Op::Delete { at: 359, len: 43 }, Op::Move { at: 2_185, len: 1, to: 3_421 }, Op::Move { at: 1_200, len: 2, to: 2_900 }, Op::Delete { at: 3_700, len: 3 }]);
        let (delta, _) = text_delta(&st, &recv, 2, 2, 1).unwrap();
        received_kept(&mut txn, &unit, &mut st, delta);
        // an own commit
        let own = at_text(vec![Op::Delete { at: 300, len: 40 }, Op::Move { at: 200, len: 3, to: 3_900 }, Op::Move { at: 1_500, len: 2, to: 2_600 }, Op::Insert { at: 3_300, items: seq_items(true, 0, 2) }]);
        own_kept(&mut txn, &unit, &mut st, &own, 3, ctr);
    }

    // spec/crdt.md §5.7: `back` takes each visible index named after a run of inserts, deletes
    // and moves to the element's index before them, and leaves out what they inserted: against
    // the ops run on a list of the elements' first indices.
    #[test]
    fn back_takes_indices_before_the_ops() {
        let mut x = 7u64;
        let mut r = |n: usize| {
            x = mix(x);
            (x % n.max(1) as u64) as usize
        };
        for _ in 0..200 {
            let mut v: Vec<Option<usize>> = (0..40).map(Some).collect();
            let mut shifts = Vec::new();
            for _ in 0..4 {
                let s = match r(3) {
                    0 => Shift::In { at: r(v.len() + 1), n: 1 + r(5) },
                    1 if v.len() > 1 => {
                        let at = r(v.len() - 1);
                        Shift::Out { at, len: 1 + r(v.len() - at - 1) }
                    }
                    _ if v.len() > 1 => {
                        let at = r(v.len() - 1);
                        let len = 1 + r(v.len() - at - 1);
                        Shift::Moved { at, len, to: r(v.len() - len + 1) }
                    }
                    _ => continue,
                };
                match s {
                    Shift::In { at, n } => drop(v.splice(at..at, std::iter::repeat_n(None, n))),
                    Shift::Out { at, len } => drop(v.drain(at..at + len)),
                    Shift::Moved { at, len, to } => {
                        let m: Vec<_> = v.drain(at..at + len).collect();
                        v.splice(to..to, m);
                    }
                }
                shifts.push(s);
            }
            for (i, e) in v.iter().enumerate() {
                let got: Vec<usize> = back(&shifts, i..i + 1).into_iter().flatten().collect();
                assert_eq!(got, e.iter().copied().collect::<Vec<_>>(), "{shifts:?} at {i}");
            }
        }
    }

    // spec/crdt.md §5.7, §6, §8: an own commit of many deletes and inserts at far-apart places,
    // in a new session: each op names indices on the state the ops before it made, so run by
    // run op j would miss its rows only after ops 1..j-1 ran, each run repeating them. What
    // every op reads by index, and where its new elements go, is taken back to the stored
    // sequence and loaded before the first run: one run, the delta the whole state gives.
    #[test]
    fn seq_far_apart_ops_of_one_commit() {
        let (mut store, mut rng) = store();
        let mut txn = store.transaction(&mut rng).unwrap();
        let (mut st, ctr) = text();
        let unit = write_text(&mut txn, &st);
        let own = at_text(
            (0..24)
                .map(|j| {
                    let at = 50 + 140 * j;
                    match j % 2 {
                        0 => Op::Delete { at, len: 40 },
                        _ => Op::Insert { at, items: seq_items(true, j as u64, 2) },
                    }
                })
                .collect(),
        );
        assert_eq!(own_kept(&mut txn, &unit, &mut st, &own, 3, ctr), 1, "loaded before the first run");
    }

    // spec/crdt.md §5.7, §6, §8: a stretch of a text split into rows of two chars (a char inserted
    // before every other one), then deleted in one commit, is one range record on the pages (the
    // chars dropped) over those rows; a received delta deleting every other pair cuts that record
    // only where a row already starts, many times: each cut costs the rows it looks at, not a
    // walk of the blocks, so the join follows the stored placement and keeps it.
    #[test]
    fn seq_cuts_where_rows_start_keep_placement() {
        let (mut store, mut rng) = store();
        let mut txn = store.transaction(&mut rng).unwrap();
        let (mut st, ctr) = text();
        let base = st.clone();
        // a char before each even position 1000..1114 of the text as created
        let (ins, r) = text_delta(&st, &at_text((0..58).map(|k| Op::Insert { at: 1_000 + 3 * k, items: seq_items(true, k as u64, 1) }).collect()), 2, 1, ctr).unwrap();
        st.join(ins);
        // the stretch and those chars deleted at once
        let (del, _) = text_delta(&st, &at_text(vec![Op::Delete { at: 1_000, len: 174 }]), 3, 1, r.hi).unwrap();
        st.join(del);
        let unit = write_text(&mut txn, &st);
        // concurrently, every other pair of the stretch: each record cuts at two row starts
        let (delta, _) = text_delta(&base, &at_text((0..19).map(|j| Op::Delete { at: 1_000 + 2 * j, len: 2 }).collect()), 4, 2, 1).unwrap();
        received_kept(&mut txn, &unit, &mut st, delta);
    }

    // spec: none (internal: notes/engine-paged.md, The work bound): however a hostile delta
    // spreads its runs' work (many cheap runs, many just under the budget, one dearer than it,
    // rising), the runs go whole after at most the budget plus two runs; one dear run runs again.
    #[test]
    fn runs_bound_total_work() {
        let budget = 1_000;
        let total = |ws: &mut dyn Iterator<Item = usize>| {
            let (mut runs, mut max) = (Runs::default(), 0);
            for w in ws.take(10 * budget) {
                runs.next(w);
                max = max.max(w);
                if runs.past(budget) {
                    break;
                }
            }
            (runs.before + runs.latest, max)
        };
        let shapes: [&mut dyn Iterator<Item = usize>; 5] = [&mut std::iter::repeat(1), &mut std::iter::repeat(budget - 1), &mut std::iter::repeat(budget), &mut (1..).map(|k| k * k), &mut std::iter::once(100 * budget).chain(std::iter::repeat(budget / 2))];
        for ws in shapes {
            let (t, max) = total(ws);
            assert!(t <= budget + 2 * max, "{t} past {budget} + 2 * {max}");
        }
        let (t, _) = total(&mut [5 * budget, 1].into_iter());
        assert_eq!(t, 5 * budget + 1, "a dear run runs again");
    }

    /// A text where a stretch was typed into (a char before each even position 1000..1114) and
    /// deleted here, while another writer typed `n` chars into it (by `sess(2)`, from counter
    /// 1): the visible chars there lie among the rows of the stretch's range record. The text
    /// and the next counter of `sess(1)`.
    fn typed_into_deleted(n: usize) -> (Fragment, u64) {
        let (mut st, ctr) = text();
        let base = st.clone();
        let (ins, r) = text_delta(&st, &at_text((0..58).map(|k| Op::Insert { at: 1_000 + 3 * k, items: seq_items(true, k as u64, 1) }).collect()), 2, 1, ctr).unwrap();
        st.join(ins);
        let (del, r) = text_delta(&st, &at_text(vec![Op::Delete { at: 1_000, len: 174 }]), 3, 1, r.hi).unwrap();
        st.join(del);
        let (typed, _) = text_delta(&base, &at_text((0..n).map(|k| Op::Insert { at: 1_001 + 3 * k, items: seq_items(true, k as u64, 1) }).collect()), 4, 2, 1).unwrap();
        st.join(typed);
        (st, r.hi)
    }

    // spec/crdt.md §5.7, §6, §8: an own commit, in a new session, deleting the visible chars of a
    // stretch typed into while deleted (a record per row, each cutting the stored range record,
    // in the second op's layered view and again in the delta's follow) and moving a range far
    // away (its subtree's end on rows not loaded): one run costs more than a whole pass, yet a
    // run on the whole state costs that too, so it runs again with what it missed loaded instead
    // of going whole (`absorb` counts the runs before the latest).
    #[test]
    fn seq_dear_run_runs_again() {
        let (mut store, mut rng) = store();
        let mut txn = store.transaction(&mut rng).unwrap();
        let (mut st, ctr) = typed_into_deleted(20);
        let unit = write_text(&mut txn, &st);
        let own = at_text(vec![Op::Delete { at: 1_000, len: 20 }, Op::Move { at: 3_068, len: 6, to: 1_975 }]);
        own_kept(&mut txn, &unit, &mut st, &own, 5, ctr);
    }

    // spec/crdt.md §5.7, §6, §8: as above, received: cheap dry runs missing records and chunks,
    // then two dear ones each missing rows, together past a whole pass. The runs before the
    // latest are not (`prefetch` counts those): the join keeps the placement.
    #[test]
    fn seq_dear_dry_run_runs_again() {
        let (mut store, mut rng) = store();
        let mut txn = store.transaction(&mut rng).unwrap();
        let (mut st, _) = typed_into_deleted(32);
        let unit = write_text(&mut txn, &st);
        let recv = at_text(vec![Op::Delete { at: 1_000, len: 20 }, Op::Move { at: 3_068, len: 6, to: 1_975 }]);
        let (delta, _) = text_delta(&st, &recv, 5, 3, 1).unwrap();
        received_kept(&mut txn, &unit, &mut st, delta);
    }

    // spec/crdt.md §5.7 (Ops: a delete writes a record per run of consecutive dots), §6, §8: a stretch
    // of a text deleted here as one range record, and received in a new session, another writer's
    // delete of it made concurrently, after typing a char before every other one: a record per
    // pair and per typed char, each cutting the stored records at its bounds, past 64 cuts. Each
    // costs the rows it looks at, within a whole pass's budget: the join follows the stored
    // placement and keeps it.
    #[test]
    fn seq_concurrent_delete_cutting_a_range_keeps_placement() {
        let (mut store, mut rng) = store();
        let mut txn = store.transaction(&mut rng).unwrap();
        let (mut st, ctr) = text();
        let base = st.clone();
        // here: the stretch 1000..1080 deleted
        let (del, _) = text_delta(&st, &at_text(vec![Op::Delete { at: 1_000, len: 80 }]), 2, 1, ctr).unwrap();
        st.join(del);
        // the other writer: a char before each even position of the stretch, then all of it deleted
        let mut other = base;
        let (ins, r) = text_delta(&other, &at_text((0..40).map(|k| Op::Insert { at: 1_000 + 3 * k, items: seq_items(true, k as u64, 1) }).collect()), 3, 2, 1).unwrap();
        other.join(ins.clone());
        st.join(ins);
        let unit = write_text(&mut txn, &st);
        let (delta, _) = text_delta(&other, &at_text(vec![Op::Delete { at: 1_000, len: 120 }]), 4, 2, r.hi).unwrap();
        received_kept(&mut txn, &unit, &mut st, delta);
    }

    // spec/crdt.md §5.7, §6, §8: as above, the plan's choices random: `OSIS_SEQ_COLD_START`, `OSIS_SEQ_COLD_SEEDS` (2 at small
    // size), 160 steps a seed. `OSIS_SEQ_COLD_SHRINK=1` on a failing seed's replay shrinks it to the
    // fewest steps failing with its failure's own check (`seq_cold_seed`).
    #[test]
    #[ignore = "property"]
    fn seq_cold_edits_keep_placement_plain() {
        use osis_base::testenv::{Seeds, large, reach_floor};
        let name = "engine::pages::tests::seq_cold_edits_keep_placement_plain";
        let seeds = Seeds::from_env("OSIS_SEQ_COLD_START", "OSIS_SEQ_COLD_SEEDS", large(0..20));
        let replay = |s: u64| format!("OSIS_SEQ_COLD_START={s} OSIS_SEQ_COLD_SEEDS=1 cargo test -p osis-engine --lib -- --ignored --exact {name}");
        let tallies = seeds.run(name, replay, |seed| seq_cold_seed(seed, &replay(seed)));
        // per seed, well under the mean over seeds 0..20
        reach_floor("received deltas", tallies.iter().map(|t| t.0), 30, 1);
        reach_floor("moves", tallies.iter().map(|t| t.1), 12, 1);
        reach_floor("edits", tallies.iter().map(|t| t.2), 10, 1);
    }

    /// One seed of `seq_cold_edits_keep_placement_plain`: 160 steps, each choice drawn from rng
    /// `seed`. With `OSIS_SEQ_COLD_SHRINK` set nonzero a failing seed is shrunk
    /// (`testenv::shrinking`): its script is the steps reached, a candidate keeps some of them
    /// (`seq_cold_edits`' `keep`: a step left out still draws its choices, so the others keep
    /// theirs) and counts only failing with the original failure's check (`Failure::class`), each
    /// smaller one printed; the shrunk run is replayed last, failing as the seed did.
    fn seq_cold_seed(seed: u64, line: &str) -> (usize, usize, usize, usize) {
        const SHRINK: &str = "OSIS_SEQ_COLD_SHRINK";
        let play = |keep: &mut dyn FnMut(u64) -> bool| {
            let mut orng = osis_crypto::SeededRng::from_u64(seed);
            seq_cold_edits(seed, 160, keep, &mut |_, _, n| osis_crypto::RngCore::next_u64(&mut orng) % n.max(1))
        };
        let mut out = None;
        let run = || {
            let mut script = osis_base::testenv::Script::new("std::primitive", SHRINK, line.to_string());
            out = Some(play(&mut |step| {
                script.push(step, String::new());
                true
            }));
        };
        let replay = |steps: &[u64], _: bool| {
            let mut script = osis_base::testenv::Script::new("std::primitive", SHRINK, line.to_string());
            play(&mut |step| {
                let kept = steps.contains(&step);
                if kept {
                    script.push(step, String::new());
                }
                kept
            });
        };
        osis_base::testenv::shrinking(SHRINK, run, replay, |_| vec![], &[]);
        out.unwrap_or_default()
    }

    /// The edits of `seq_cold_edits_keep_placement`: `steps` steps, each choice `pick(choice,
    /// step, n)` (below `n`), on a store made with rng `seed`; a step `keep` refuses draws its
    /// choices and writes nothing (a shrink's candidate, `seq_cold_seed`). The received deltas,
    /// moves and edits made, and the placements laid out anew or ops run on the whole state (deltas writing on a broken cycle).
    fn seq_cold_edits(seed: u64, steps: u64, keep: &mut dyn FnMut(u64) -> bool, pick: &mut dyn FnMut(Pick, u64, u64) -> u64) -> (usize, usize, usize, usize) {
        let mut rng = osis_crypto::SeededRng::from_u64(seed);
        let mut store = Store::create(Box::new(MemoryBackend::new()), Box::new(MemoryRoot::new()), StoreConfig::default(), &mut rng).unwrap();
        let (tid, ak) = text_at();
        let nodes = [sess(1), sess(2)];
        let view = SeqView::Root(true);
        let field = || vec![PathSeg::Field(1)];
        let mut ts = 1u64 << 16;
        let mut w = Writer::new(Ts::from_u64(ts).unwrap(), nodes[0].clone(), 1);
        let mut st = create(&mut w, &view, &seq_value(true, 4_000)).unwrap();
        let mut ctrs = [w.range().hi, 1];
        let mut txn = store.transaction(&mut rng).unwrap();
        let (unit, _) = write_full(&mut txn, &tid, &ak, Some(&st), false, &SALT).unwrap();
        let (mut most, mut received, mut moves, mut blocks, mut edits, mut relaid) = (0, 0, 0, 0, 0, 0);
        let mut old = st.clone();
        for step in 0..steps {
            ts += 1 << 16;
            let mut r = |p: Pick, n: u64| pick(p, step, n.max(1));
            let wi = usize::from(r(Pick::Writer, 3) == 0);
            let base = if wi == 1 { &old } else { &st };
            let len = base.at(&field()).and_then(|s| s.visible_range(0..usize::MAX)).unwrap().len() as u64;
            let read = base.at(&field()).and_then(|s| s.read());
            let mut mk = |first: bool| match r(Pick::Kind, 7) {
                // what a text session writes: an edit against the read
                6 if first => {
                    let Some(Value::Str(x)) = read.clone() else { panic!() };
                    let mut c: Vec<char> = x.chars().collect();
                    let at = r(Pick::At, c.len() as u64 + 1) as usize;
                    let del = (r(Pick::Cut, 5) as usize).min(c.len() - at);
                    c.splice(at..at + del, "ed".chars().take(r(Pick::Cut, 3) as usize));
                    Op::Edit { base: Value::Str(x), new: Value::Str(c.into_iter().collect()) }
                }
                0 | 1 | 6 => Op::Insert { at: r(Pick::At, len + 1) as usize, items: seq_items(true, step, 1 + r(Pick::Len, 3)) },
                2 => Op::Insert { at: 0, items: seq_items(true, step, 1) },
                3 => {
                    let l = 1 + r(Pick::Len, 6);
                    Op::Move { at: r(Pick::At, len - l) as usize, len: l as usize, to: r(Pick::At, len - l + 1) as usize }
                }
                _ => {
                    let most = if r(Pick::Long, 8) == 0 { 50 } else { 4 };
                    Op::Delete { at: r(Pick::At, len) as usize, len: 1 + r(Pick::Len, most) as usize }
                }
            };
            let mut ops = vec![PathOp { path: field(), op: mk(true) }];
            if step % 4 == 3 {
                ops.push(PathOp { path: field(), op: mk(false) });
            }
            if !keep(step) {
                continue;
            }
            edits += ops.iter().filter(|o| matches!(o.op, Op::Edit { .. })).count();
            moves += ops.iter().filter(|o| matches!(o.op, Op::Move { .. })).count();
            let lo = ctrs[wi];
            let w = || Writer::new(Ts::from_u64(ts).unwrap(), nodes[wi].clone(), lo);
            let run = |f: &Fragment| {
                let mut b = DeltaBuilder::new(f, w());
                ops.iter().try_for_each(|o| b.apply(o, &view).map(|_| ())).ok().and_then(|_| b.finish())
            };
            let Some((delta, range)) = run(base) else { continue };
            ctrs[wi] = range.hi;
            let (mut f, mut idx) = open(&unit, &SALT).unwrap();
            if wi == 0 {
                assert!(attach_ops(&mut txn, &tid, &ak, &mut idx, &mut f, &ops, &[], &Dot::new(nodes[wi].clone(), lo)).unwrap(), "step {step}: through the placement");
                // an op writing on a node of a broken cycle chooses positions over the whole
                // sequence (§6.2): it gives up on the pages and runs on the whole state, as
                // `Tx::run_attached` does
                let got = match run_ops(&mut txn, &tid, &ak, &mut idx, &mut f, run) {
                    Some(got) => got,
                    None => {
                        assert!(on_cycle(&st, &delta), "step {step}: gave up on the pages off a broken cycle");
                        relaid += 1;
                        load_all(&mut txn, &tid, &ak, &mut idx, &mut f).unwrap();
                        let got = run(&f);
                        (f, idx) = open(&unit, &SALT).unwrap();
                        got
                    }
                };
                assert!(got == Some((delta.clone(), range)), "step {step}: same delta as on the whole state");
            } else {
                received += 1;
            }
            let t = touch_of(&delta, Some(&idx)).unwrap();
            assert!(ensure_touch(&mut txn, &tid, &ak, &mut idx, &mut f, &t).unwrap());
            f.join(delta.clone());
            // a delta writing on a node of a broken cycle, before or after it joins, may change
            // which grants are lowered (spec/crdt.md §6.2): its follow gives up and the placement is laid out anew
            let cyc = on_cycle(&st, &delta);
            st.join(delta.clone());
            let cyc = cyc || on_cycle(&st, &delta);
            assert!(matches!(write_touched(&mut txn, &mut idx, &tid, &ak, &f, &t, Shred::No).unwrap(), Some(None)), "step {step}: written in place");
            let set = idx.sets.values().find(|s| is_seq(s)).unwrap();
            assert!(!set.whole, "step {step}");
            match &set.place {
                Place::Held(p) => {
                    most = most.max(set.loaded.len());
                    // a move's follow looks for the end of the moved subtrees: in a text whose
                    // depths moves made uneven, at the rows of many blocks
                    if !ops.iter().any(|o| matches!(o.op, Op::Move { .. })) {
                        blocks = blocks.max(p.top().blocks.len() - p.stubs().0.len());
                    }
                }
                // laid out anew, as the transaction's end does
                _ => {
                    assert!(cyc, "step {step}: placement kept (writer {wi}: {:?})", ops.iter().map(|o| match &o.op { Op::Insert { at, items } => format!("insert {at} {}", items.len()), Op::Move { at, len, to } => format!("move {at} {len} {to}"), Op::Delete { at, len } => format!("delete {at} {len}"), _ => "edit".into() }).collect::<Vec<_>>());
                    relaid += 1;
                    rebuild_placement(&mut txn, &tid, &ak, &mut idx, &mut f, &[Step::Field(1)]).unwrap();
                }
            }
            let set = idx.sets.values().find(|s| is_seq(s)).unwrap();
            let stored = stored_place(&mut txn, &tid, &ak, set).unwrap_or_else(|| panic!("step {step}: placement kept"));
            assert!(stored.order() == place_whole_pass(&st).order(), "step {step}: stored placement differs from a whole pass");
            if wi == 0 && step % 3 == 0 {
                old = st.clone();
            }
        }
        assert!(most <= 8, "{most} pages loaded by one edit");
        // blocks split
        let (_, idx) = open(&unit, &SALT).unwrap();
        let set = idx.sets.values().find(|s| is_seq(s)).unwrap();
        let all = stored_place(&mut txn, &tid, &ak, set).unwrap().top().blocks.len();
        assert!(all > 8 && blocks * 4 <= all, "{blocks} of {all} blocks loaded by one edit (no move)");
        // an edit against a stale read (the text changed since) writes what it writes on the whole
        // state: on the pages where the read matches base near the change, else loaded whole
        let Some(Value::Str(x)) = old.at(&field()).and_then(|s| s.read()) else { panic!() };
        let stale = vec![PathOp { path: field(), op: Op::Edit { base: Value::Str(x.clone()), new: Value::Str(format!("{x}!")) } }];
        ts += 1 << 16;
        let w = || Writer::new(Ts::from_u64(ts).unwrap(), nodes[0].clone(), ctrs[0]);
        let run = |f: &Fragment| {
            let mut b = DeltaBuilder::new(f, w());
            stale.iter().try_for_each(|o| b.apply(o, &view).map(|_| ())).ok().and_then(|_| b.finish())
        };
        if Some(Value::Str(x.clone())) != st.at(&field()).and_then(|s| s.read()) {
            let (mut f, mut idx) = open(&unit, &SALT).unwrap();
            assert!(attach_ops(&mut txn, &tid, &ak, &mut idx, &mut f, &stale, &[], &Dot::new(nodes[0].clone(), ctrs[0])).unwrap());
            let got = run_ops(&mut txn, &tid, &ak, &mut idx, &mut f, run).unwrap_or_else(|| {
                load_all(&mut txn, &tid, &ak, &mut idx, &mut f).unwrap();
                run(&f)
            });
            assert!(got == run(&st), "stale edit on the whole state");
        }
        // and the whole read is the state's
        let whole = {
            let (mut f, mut idx) = open(&unit, &SALT).unwrap();
            load_all(&mut txn, &tid, &ak, &mut idx, &mut f).unwrap();
            f
        };
        assert_eq!(whole.read(), st.read());
        (received, moves, edits, relaid)
    }

    // spec/crdt.md §5.7 (a path op into element i; index paths never go on the wire), §6, §8: a path stepping into
    // a paged list's element by index, to read it (`ensure_path`, as `get_at`) or to write inside
    // it (`attach_ops`), each in a new session, loads the element's block and page through the
    // stored placement, not the list: what it reads and writes equals the whole state's, and the
    // placement is kept.
    #[test]
    fn seq_index_segment_on_pages() {
        let (mut store, mut rng) = store();
        let (tid, ak) = text_at();
        let node = sess(1);
        let view = SeqView::Root(false);
        let mut ts = 1u64 << 16;
        let mut w = Writer::new(Ts::from_u64(ts).unwrap(), node.clone(), 1);
        let mut st = create(&mut w, &view, &seq_value(false, 1_500)).unwrap();
        let mut ctr = w.range().hi;
        let mut txn = store.transaction(&mut rng).unwrap();
        let (unit, _) = write_full(&mut txn, &tid, &ak, Some(&st), false, &SALT).unwrap();
        let mut orng = osis_crypto::SeededRng::from_u64(0);
        let mut r = |n: u64| osis_crypto::RngCore::next_u64(&mut orng) % n.max(1);
        let (mut most, mut reads, mut writes) = (0, 0, 0);
        for step in 0..40u64 {
            ts += 1 << 16;
            let len = st.at(&[PathSeg::Field(1)]).and_then(|s| s.visible_range(0..usize::MAX)).unwrap().len() as u64;
            let path = vec![PathSeg::Field(1), PathSeg::Index(r(len + 2) as usize)];
            // a read inside an element (one past the end reads nothing)
            let (mut f, mut idx) = open(&unit, &SALT).unwrap();
            assert!(ensure_path(&mut txn, &tid, &ak, &mut idx, &mut f, &path, true).unwrap());
            assert_eq!(f.at(&path).and_then(|x| x.read()), st.at(&path).and_then(|x| x.read()), "step {step}: read");
            let set = idx.sets.values().find(|s| is_seq(s)).unwrap();
            assert!(!set.whole, "step {step}");
            most = most.max(set.loaded.len());
            reads += 1;
            // a write inside an element, or an insert or delete by index, in a new session
            let op = match r(3) {
                0 => Op::Insert { at: r(len + 1) as usize, items: seq_items(false, 10_000 + step, 1) },
                1 => Op::Delete { at: r(len) as usize, len: 1 },
                _ => Op::Set(Value::Str(format!("set-{step}"))),
            };
            let path = if matches!(op, Op::Set(_)) { vec![PathSeg::Field(1), PathSeg::Index(r(len) as usize)] } else { vec![PathSeg::Field(1)] };
            writes += usize::from(matches!(op, Op::Set(_)));
            let ops = vec![PathOp { path, op }];
            let lo = ctr;
            let w = || Writer::new(Ts::from_u64(ts).unwrap(), node.clone(), lo);
            let run = |f: &Fragment| {
                let mut b = DeltaBuilder::new(f, w());
                ops.iter().try_for_each(|o| b.apply(o, &view).map(|_| ())).ok().and_then(|_| b.finish())
            };
            let Some((delta, range)) = run(&st) else { continue };
            ctr = range.hi;
            let (mut f, mut idx) = open(&unit, &SALT).unwrap();
            assert!(attach_ops(&mut txn, &tid, &ak, &mut idx, &mut f, &ops, &[], &Dot::new(node.clone(), lo)).unwrap(), "step {step}: through the placement");
            let got = run_ops(&mut txn, &tid, &ak, &mut idx, &mut f, run).flatten();
            assert!(got == Some((delta.clone(), range)), "step {step}: same delta as on the whole state");
            let t = touch_of(&delta, Some(&idx)).unwrap();
            assert!(ensure_touch(&mut txn, &tid, &ak, &mut idx, &mut f, &t).unwrap());
            f.join(delta.clone());
            st.join(delta);
            assert!(matches!(write_touched(&mut txn, &mut idx, &tid, &ak, &f, &t, Shred::No).unwrap(), Some(None)), "step {step}: written in place");
            let set = idx.sets.values().find(|s| is_seq(s)).unwrap();
            most = most.max(set.loaded.len());
            let stored = stored_place(&mut txn, &tid, &ak, set).unwrap_or_else(|| panic!("step {step}: placement kept"));
            assert!(stored.order() == place_whole_pass(&st).order(), "step {step}: stored placement differs from a whole pass");
        }
        let (_, idx) = open(&unit, &SALT).unwrap();
        let pages = idx.sets.values().find(|s| is_seq(s)).map(|s| whole_pages(&mut txn, &tid, &ak, s)).unwrap();
        assert!(reads == 40 && writes >= 8 && most * 4 <= pages, "{writes} writes, {most} of {pages} pages loaded");
    }

    // spec/crdt.md §6.1, §6.2, §8: a paged text loaded whole keeps its stored placement through a
    // session's ops and joins (the sequence follows it in memory, what changed is written); a
    // hostile received delta (many single-element moves to HEAD) on one held in part costs about
    // one pass of follow work at most, then the placement is dropped (laid out anew on the next
    // read) or followed, and either way is never wrong.
    #[test]
    fn seq_whole_session_and_hostile_delta() {
        let (mut store, mut rng) = store();
        let (tid, ak) = text_at();
        let me = sess(1);
        let view = SeqView::Root(true);
        let field = || vec![PathSeg::Field(1)];
        let mut w = Writer::new(Ts::from_u64(1 << 16).unwrap(), me.clone(), 1);
        let mut st = create(&mut w, &view, &seq_value(true, 4_000)).unwrap();
        let mut ctr = w.range().hi;
        let mut txn = store.transaction(&mut rng).unwrap();
        let (unit, _) = write_full(&mut txn, &tid, &ak, Some(&st), false, &SALT).unwrap();
        let (mut f, mut idx) = open(&unit, &SALT).unwrap();
        load_all(&mut txn, &tid, &ak, &mut idx, &mut f).unwrap();
        // the stored placement, loaded whole, is the sequence's: what its writes follow
        let set = idx.sets.values().find(|s| is_seq(s)).unwrap();
        let Place::Held(p) = &set.place else { panic!("placement read") };
        assert!(!p.is_partial() && f.at(&field()).unwrap().seq_place_cached().unwrap().diff(p) == Some(Default::default()), "attached as stored");
        let mut orng = osis_crypto::SeededRng::from_u64(0);
        let mut r = |n: u64| osis_crypto::RngCore::next_u64(&mut orng) % n.max(1);
        for step in 0..30u64 {
            let ts = (2 + step) << 16;
            let len = st.at(&field()).and_then(|s| s.visible_range(0..usize::MAX)).unwrap().len() as u64;
            let op = match r(3) {
                0 => Op::Insert { at: r(len + 1) as usize, items: seq_items(true, step, 2) },
                1 => Op::Delete { at: r(len) as usize, len: 3 },
                _ => Op::Move { at: r(len - 4) as usize, len: 4, to: r(len - 3) as usize },
            };
            let mut b = DeltaBuilder::new(&f, Writer::new(Ts::from_u64(ts).unwrap(), me.clone(), ctr));
            b.apply(&PathOp { path: field(), op }, &view).unwrap();
            let (delta, range) = b.finish().unwrap();
            ctr = range.hi;
            let t = touch_of(&delta, Some(&idx)).unwrap();
            assert!(ensure_touch(&mut txn, &tid, &ak, &mut idx, &mut f, &t).unwrap());
            f.join(delta.clone());
            st.join(delta);
            assert!(write_touched(&mut txn, &mut idx, &tid, &ak, &f, &t, Shred::No).unwrap().is_some());
            let set = idx.sets.values().find(|s| is_seq(s)).unwrap();
            let stored = stored_place(&mut txn, &tid, &ak, set).unwrap_or_else(|| panic!("step {step}: kept"));
            assert!(stored.order() == place_whole_pass(&st).order(), "step {step}");
        }
        // hostile: 300 single-element moves to HEAD in one delta, received cold
        let len = st.at(&field()).and_then(|s| s.visible_range(0..usize::MAX)).unwrap().len();
        let mut b = DeltaBuilder::new(&st, Writer::new(Ts::from_u64(100 << 16).unwrap(), sess(2), 1));
        for k in 0..300 {
            b.apply(&PathOp { path: field(), op: Op::Move { at: (k * 13) % (len - 1) + 1, len: 1, to: 0 } }, &view).unwrap();
        }
        let (delta, _) = b.finish().unwrap();
        let (mut f, mut idx) = open(&unit, &SALT).unwrap();
        let t = touch_of(&delta, Some(&idx)).unwrap();
        assert!(ensure_touch(&mut txn, &tid, &ak, &mut idx, &mut f, &t).unwrap());
        f.join(delta.clone());
        st.join(delta);
        assert!(write_touched(&mut txn, &mut idx, &tid, &ak, &f, &t, Shred::No).unwrap().is_some());
        let set = idx.sets.values().find(|s| is_seq(s)).unwrap();
        if let Some(stored) = stored_place(&mut txn, &tid, &ak, set) {
            assert!(stored.order() == place_whole_pass(&st).order(), "hostile delta followed exactly");
        }
        let (mut f, mut idx) = open(&unit, &SALT).unwrap();
        load_all(&mut txn, &tid, &ak, &mut idx, &mut f).unwrap();
        assert_eq!(f.read(), st.read());
        // a join held in part whose pages do not fit is written whole (`set_state_touched`):
        // the placement written is the joined records', not the one stored before the join
        let mut b = DeltaBuilder::new(&st, Writer::new(Ts::from_u64(200 << 16).unwrap(), me.clone(), ctr));
        b.apply(&PathOp { path: field(), op: Op::Insert { at: 7, items: seq_items(true, 99, 3) } }, &view).unwrap();
        let (delta, _) = b.finish().unwrap();
        let (unit, _) = write_full(&mut txn, &tid, &ak, Some(&st), true, &SALT).unwrap();
        let (mut f, mut idx) = open(&unit, &SALT).unwrap();
        let t = touch_of(&delta, Some(&idx)).unwrap();
        assert!(ensure_touch(&mut txn, &tid, &ak, &mut idx, &mut f, &t).unwrap());
        f.join(delta.clone());
        st.join(delta);
        load_all(&mut txn, &tid, &ak, &mut idx, &mut f).unwrap();
        let (_, i) = write_full(&mut txn, &tid, &ak, Some(&f), true, &SALT).unwrap();
        let set = i.unwrap().sets.into_values().find(is_seq).unwrap();
        assert!(stored_place(&mut txn, &tid, &ak, &set).unwrap().order() == place_whole_pass(&st).order(), "written whole after the join");
    }

    /// The number of pages of `set` in the store.
    fn whole_pages(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, set: &PageSet) -> usize {
        let t = table(txn, tid, ak).unwrap();
        txn.table_range(t, &set.prefix(), Some(&set.id.saturating_add(1).to_be_bytes()), 10_000).unwrap().len()
    }

    // spec/crdt.md §6 (a deterministic function of state); notes/local-store.md (Units): a
    // sequence's stored placement is rebuildable: a damaged or missing summary or block row reads as damaged, and laid out anew
    // from the whole sequence it reads by index again.
    #[test]
    fn seq_placement_rebuilt() {
        let (mut store, mut rng) = store();
        let (tid, ak) = (Tid::from_bytes([8; 15]), osis_base::Ak::new("app:seq.0").unwrap());
        let mut w = Writer::new(Ts::from_u64(1 << 16).unwrap(), sess(1), 1);
        let st = create(&mut w, &SeqView::Root(true), &seq_value(true, 6_000)).unwrap();
        let want = vis_whole(&st);
        let field = [PathSeg::Field(1)];
        let mut txn = store.transaction(&mut rng).unwrap();
        let (unit, _) = write_full(&mut txn, &tid, &ak, Some(&st), false, &SALT).unwrap();
        let read = |txn: &mut Transaction<'_>, unit: &[u8]| {
            let (mut f, mut idx) = open(unit, &SALT).unwrap();
            match seq_range(txn, &tid, &ak, &mut idx, &mut f, &field, 100..200).unwrap() {
                Ranged::Read(_, dots, _) => Some(dots),
                Ranged::Damaged => None,
                Ranged::Unpaged => panic!("paged"),
            }
        };
        assert_eq!(read(&mut txn, &unit).as_deref(), Some(&want[100..200]));
        // damaged rows: the summary, then a block row gone
        let pt = txn.table(&tid, &ak, PLACE_TABLE).unwrap().unwrap();
        let (mut f, mut idx) = open(&unit, &SALT).unwrap();
        let set = idx.sets.values().find(|s| is_seq(s)).unwrap().clone();
        let p = vec![Step::Field(1)];
        for damage in 0..2 {
            if damage == 0 {
                txn.table_put(pt, &place_key(&set, 0, 0), vec![0xff, 1], Shred::No).unwrap();
            } else {
                // the block holding element 150
                let top = stored_place(&mut txn, &tid, &ak, &set).unwrap().top();
                let mut seen = 0;
                let b = top.blocks.iter().find(|b| {
                    seen += b.shown;
                    seen > 150
                });
                txn.table_remove(pt, &place_key(&set, 1, b.unwrap().id as u64), Shred::No).unwrap();
            }
            assert_eq!(read(&mut txn, &unit), None, "damage {damage}");
            ensure_path(&mut txn, &tid, &ak, &mut idx, &mut f, &field, true).unwrap();
            rebuild_placement(&mut txn, &tid, &ak, &mut idx, &mut f, &p).unwrap();
            assert_eq!(read(&mut txn, &unit).as_deref(), Some(&want[100..200]), "damage {damage}");
        }
    }

    // spec/crdt.md §6 (a deterministic function of state); notes/local-store.md (Units): a
    // damaged stored block or dot-map chunk (garbage, truncated, another block's rows) never
    // panics or misplaces: a cold op writes what it writes on the whole state, a received join
    // keeps the state exact, and the next read by index reads the whole pass's order (laid out
    // anew if needed).
    #[test]
    fn seq_placement_damaged_rows() {
        let (mut store, mut rng) = store();
        let (tid, ak) = (Tid::from_bytes([7; 15]), osis_base::Ak::new("app:seq.0").unwrap());
        let me = sess(1);
        let view = SeqView::Root(true);
        let field = || vec![PathSeg::Field(1)];
        let mut w = Writer::new(Ts::from_u64(1 << 16).unwrap(), me.clone(), 1);
        let mut st = create(&mut w, &view, &seq_value(true, 6_000)).unwrap();
        let mut ctr = w.range().hi;
        let mut txn = store.transaction(&mut rng).unwrap();
        // every visible element by index through the stored placement, laid out anew if damaged
        let read_all = |txn: &mut Transaction<'_>, unit: &[u8]| {
            let (mut f, mut idx) = open(unit, &SALT).unwrap();
            match seq_range(txn, &tid, &ak, &mut idx, &mut f, &field(), 0..usize::MAX).unwrap() {
                Ranged::Read(_, dots, _) => dots,
                Ranged::Damaged => {
                    let p = vec![Step::Field(1)];
                    load_all(txn, &tid, &ak, &mut idx, &mut f).unwrap();
                    rebuild_placement(txn, &tid, &ak, &mut idx, &mut f, &p).unwrap();
                    let (mut f, mut idx) = open(unit, &SALT).unwrap();
                    let Ranged::Read(_, dots, _) = seq_range(txn, &tid, &ak, &mut idx, &mut f, &field(), 0..usize::MAX).unwrap() else { panic!("laid out anew") };
                    dots
                }
                Ranged::Unpaged => panic!("paged"),
            }
        };
        for damage in 0..4u64 {
            let (unit, idx) = write_full(&mut txn, &tid, &ak, Some(&st), true, &SALT).unwrap();
            let set = idx.unwrap().sets.into_values().find(is_seq).unwrap();
            let pt = txn.table(&tid, &ak, PLACE_TABLE).unwrap().unwrap();
            let top = stored_place(&mut txn, &tid, &ak, &set).unwrap().top();
            // the block holding element 150, and another with other counts
            let mut seen = 0;
            let b = top.blocks.iter().find(|b| {
                seen += b.shown;
                seen > 150
            });
            let b = b.unwrap().clone();
            let other = top.blocks.iter().find(|x| x.len != b.len || x.shown != b.shown || x.min != b.min).unwrap().id;
            let key = place_key(&set, 1, b.id as u64);
            let bytes = txn.table_get(pt, &key).unwrap().unwrap();
            match damage {
                0 => {
                    txn.table_put(pt, &key, vec![0xff, 1], Shred::No).unwrap();
                }
                1 => {
                    txn.table_put(pt, &key, bytes[..bytes.len() / 2].to_vec(), Shred::No).unwrap();
                }
                2 => {
                    let o = txn.table_get(pt, &place_key(&set, 1, other as u64)).unwrap().unwrap();
                    txn.table_put(pt, &key, o, Shred::No).unwrap();
                }
                3 => {
                    let c = chunk_key(&set, None);
                    let o = txn.table_get(pt, &c).unwrap().unwrap();
                    txn.table_put(pt, &c, o[..o.len() / 2].to_vec(), Shred::No).unwrap();
                }
                4.. => unreachable!(),
            }
            // a cold insert at element 150, then a received delete there
            let ops = [PathOp { path: field(), op: Op::Insert { at: 150, items: seq_items(true, damage, 2) } }];
            let lo = ctr;
            let wr = || Writer::new(Ts::from_u64((2 + damage) << 16).unwrap(), me.clone(), lo);
            let run = |f: &Fragment| {
                let mut b = DeltaBuilder::new(f, wr());
                ops.iter().try_for_each(|o| b.apply(o, &view).map(|_| ())).ok().and_then(|_| b.finish())
            };
            let want = run(&st).unwrap();
            ctr = want.1.hi;
            let (mut f, mut idx) = open(&unit, &SALT).unwrap();
            // the damage found up front (loading ahead) or by a run: loaded whole
            let attached = attach_ops(&mut txn, &tid, &ak, &mut idx, &mut f, &ops, &[], &Dot::new(me.clone(), lo)).unwrap();
            let got = attached.then(|| run_ops(&mut txn, &tid, &ak, &mut idx, &mut f, run)).flatten().unwrap_or_else(|| {
                load_all(&mut txn, &tid, &ak, &mut idx, &mut f).unwrap();
                run(&f)
            });
            assert!(got.as_ref() == Some(&want), "damage {damage}: same delta as on the whole state");
            let mut deltas = vec![want.0];
            let mut b = DeltaBuilder::new(&st, Writer::new(Ts::from_u64((2 + damage) << 16).unwrap(), sess(2), 1 + 10 * damage));
            b.apply(&PathOp { path: field(), op: Op::Delete { at: 140, len: 20 } }, &view).unwrap();
            deltas.push(b.finish().unwrap().0);
            for d in deltas {
                let t = touch_of(&d, Some(&idx)).unwrap();
                assert!(ensure_touch(&mut txn, &tid, &ak, &mut idx, &mut f, &t).unwrap());
                f.join(d.clone());
                st.join(d);
                if write_touched(&mut txn, &mut idx, &tid, &ak, &f, &t, Shred::No).unwrap().is_none() {
                    panic!("damage {damage}: written in place");
                }
            }
            assert_eq!(read_all(&mut txn, &unit), vis_whole(&st), "damage {damage}");
            let (mut g, mut i) = open(&unit, &SALT).unwrap();
            load_all(&mut txn, &tid, &ak, &mut i, &mut g).unwrap();
            assert_eq!(g.read(), st.read(), "damage {damage}");
        }
    }
}
