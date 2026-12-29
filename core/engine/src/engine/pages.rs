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
    /// Its block list's stretch rows as stored, by first block ID (`write_place` writes those
    /// that change).
    stretches: BTreeMap<u64, Vec<u8>>,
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
        PageSet { id, salt, path, enc, loaded: BTreeMap::new(), whole: false, place: Place::Unread, stretches: BTreeMap::new(), pending: false, relay: false }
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
// - top (`set ‖ 0`): `[cap, map entries, [waiting dot*], [broken-cycle dot*], [stretch*],
//   newest]`, the stretches by first block ID in order, newest `[ts, dot]` a stamp at or above
//   every position write's, or `[]`;
// - stretch (`set ‖ 0 ‖ u64 first block ID`): `[[block ID, rows, shown, least depth, shift
//   step]*]`, the blocks in order from the first and from each block whose ID is a multiple of
//   `STRETCH` (so a block added or removed changes its own stretch's row alone), a block's depth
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

/// Blocks per stretch row of the block list, on average: a stretch starts at each block whose ID is
/// a multiple of it.
const STRETCH: usize = 32;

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

/// A placement row key: kind 0 the top, 1 a block, 2 the chunk list, 3 a chunk, 4 a stretch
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

fn top_row(t: &PlaceTop, stretches: &[(u64, Vec<u8>)]) -> Vec<u8> {
    let dots = |x: &[Dot]| Value::List(x.iter().map(dot_value).collect());
    let newest = t.newest.as_ref().map_or(Value::List(Vec::new()), |s| Value::List(vec![Value::uint(s.ts.to_u64()), dot_value(&s.dot)]));
    osis_base::encode(&Value::List(vec![Value::uint(t.cap as u64), Value::uint(t.map_len as u64), dots(&t.waiting), dots(&t.cyc), Value::List(stretches.iter().map(|g| Value::uint(g.0)).collect()), newest]))
}

/// The stretch rows of `t` in order, by first block ID.
fn stretch_rows(t: &PlaceTop) -> Vec<(u64, Vec<u8>)> {
    let mut stretches: Vec<(u64, Vec<Value>)> = Vec::new();
    let mut prev = 0i64;
    for b in &t.blocks {
        let step = b.shift.wrapping_sub(prev);
        prev = b.shift;
        let v = Value::List(vec![Value::uint(b.id as u64), Value::uint(b.len as u64), Value::uint(b.shown as u64), Value::Int(b.min), Value::Int(step)]);
        match stretches.last_mut() {
            Some(g) if b.id % STRETCH != 0 => g.1.push(v),
            _ => stretches.push((b.id as u64, vec![v])),
        }
    }
    stretches.into_iter().map(|(k, g)| (k, osis_base::encode(&Value::List(g)))).collect()
}

fn chunks_row(t: &PlaceTop) -> Vec<u8> {
    let mut s = Srcs::default();
    let items = t.chunks.iter().map(|d| s.dot(d)).collect();
    s.row(items)
}

/// The top and chunk list of a stored placement (`None`: damaged).
fn parse_top(top: &[u8], stretches: &BTreeMap<u64, Vec<u8>>, chunks: &[u8]) -> Option<PlaceTop> {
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
    // the stretches the top lists, each once, no other
    if keys.len() != stretches.len() || keys.iter().collect::<BTreeSet<_>>().len() != keys.len() {
        return None;
    }
    let mut all = Vec::new();
    for k in &keys {
        all.extend(decode_row(stretches.get(&u64::try_from(int(k)?).ok()?)?)?);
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
    set.stretches.clear();
    if let Some(pt) = txn.table(tid, ak, PLACE_TABLE)?
        && let (Some(top), Some(chunks)) = (txn.table_get(pt, &place_key(set, 0, 0))?, txn.table_get(pt, &place_key(set, 2, 0))?)
    {
        let (start, end) = (place_key(set, 4, 0), [set.prefix(), vec![1]].concat());
        let mut stretches = BTreeMap::new();
        let mut ok = true;
        scan_table(txn, pt, &start, Some(&end), |k, v| {
            match k.get(start.len() - 8..).and_then(|x| <[u8; 8]>::try_from(x).ok()) {
                Some(id) => {
                    stretches.insert(u64::from_be_bytes(id), v);
                }
                None => ok = false,
            }
            Ok(())
        })?;
        p = ok.then(|| parse_top(&top, &stretches, &chunks)).flatten().and_then(|t| SeqPlace::from_top(&t));
        if p.is_some() {
            set.stretches = stretches;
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
            set.stretches.clear();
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
    let stretches = stretch_rows(&top);
    for (k, g) in &stretches {
        if set.stretches.get(k) != Some(g) {
            put_place(txn, pt, place_key(set, 4, *k), false, g.clone())?;
        }
    }
    let kept: BTreeSet<u64> = stretches.iter().map(|g| g.0).collect();
    for k in set.stretches.keys().filter(|k| !kept.contains(k)) {
        txn.table_remove(pt, &place_key(set, 4, *k), shred)?;
    }
    put_place(txn, pt, place_key(set, 0, 0), false, top_row(&top, &stretches))?;
    set.stretches = stretches.into_iter().collect();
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
    set.stretches.clear();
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

/// Prepares the ops `ops` on paged sequences (by index, an edit, anything inside an element at
/// an index) to run on the pages loaded: loads the pages along their paths and attaches each
/// sequence's stored placement; the caller runs them and loads what they missed (`absorb`)
/// until nothing is. `false`: not that kind (another op, a sequence not paged, loaded whole or
/// without a placement): load whole.
pub(crate) fn attach_ops(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &mut StatePages, f: &mut Fragment, ops: &[osis_crdt::PathOp]) -> Result<bool> {
    use osis_crdt::Op;
    let t = table(txn, tid, ak)?;
    for op in ops {
        // ops by index; an edit (resolved around its change when the read there matches its
        // base); anything inside an element at an index (never paged apart from its sequence)
        let k = op.path.iter().position(|s| matches!(s, PathSeg::Index(_)));
        if k.is_none() && !matches!(&op.op, Op::Insert { .. } | Op::Delete { .. } | Op::Move { .. } | Op::Edit { new: Value::Str(_) | Value::List(_), .. }) {
            return Ok(false);
        }
        let at = walk(txn, tid, ak, t, idx, f, op.path.get(..k.unwrap_or(op.path.len())).unwrap_or_default())?;
        let [p] = at.as_slice() else { return Ok(false) };
        let Some(set) = idx.sets.get_mut(p).filter(|s| is_seq(s) && !s.whole) else { return Ok(false) };
        if let Some(PathSeg::Index(i)) = k.and_then(|k| op.path.get(k)) {
            // the element loaded up front: a large value's lookup (`chunk_ops`) finds it held
            if !step_index(txn, tid, ak, t, set, &mut idx.bound, f, p, *i..i.saturating_add(1))? {
                return Ok(false);
            }
            continue;
        }
        let Some(pl) = held(txn, tid, ak, set)? else { return Ok(false) };
        // the skeleton holds no sequence without a reset or `W`: its first page restores it
        if f.at_steps(p).is_none() {
            ensure_first(txn, t, set, &mut idx.bound, f)?;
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
/// visible element there (`r`) through the stored placement and attaches it, so what reads or
/// writes inside the element resolves on the pages loaded. `false`: no placement (load the sequence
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

/// Debug: a state `f` as stored and loaded whole reads by its indexes as by a whole pass: each
/// paged sequence's stored placement gives its elements in order, and each key or value of a paged
/// map or set has its index row.
#[cfg(debug_assertions)]
pub(crate) fn check_indexes(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &StatePages, f: &Fragment) -> Result<()> {
    for (p, set) in &idx.sets {
        let Some(c) = f.at_steps(p) else { continue };
        if is_seq(set) {
            let order = |p: Option<SeqPlace>| p.map(|p| p.order());
            debug_assert!(order(c.seq_place_cached()) == order(decode(&encode(c)?)?.seq_place()), "the stored placement of {tid:?} {ak:?} at {p:?} is no whole pass's");
        }
        for d in c.elem_dots(None, None).iter().filter(|_| is_keyed(set)) {
            for k in c.index_values(d) {
                debug_assert!(key_dots(txn, tid, ak, set, &k)?.contains(d), "{tid:?} {ak:?} at {p:?}: {d:?} not found by {k:?}");
            }
        }
    }
    Ok(())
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

    /// A session of the made-up node `n` (tid bytes all `n`).
    fn sess(n: u8) -> Source {
        Source::session(osis_crdt::Session { author: osis_base::ActorId::from_bytes([n; 32]), nonce: [0; osis_crdt::SESSION_NONCE_LEN] })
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
        let (tid, ak) = (Tid::from_bytes([5; 24]), osis_base::Ak::new("app:keys.0").unwrap());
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
        let (tid, ak) = (Tid::from_bytes([7; 24]), osis_base::Ak::new("app:map.0").unwrap());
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
        assert!(idx.is_some_and(|i| i.sets.len() == 1));
        let removals = [op(&base, 1, 3, w.range().hi, vec![], Op::Remove(Value::Int(0))), op(&put(3, 1), 4, 3, 1, vec![], Op::Remove(Value::Int(1)))];
        for d in removals {
            let (mut f, mut idx) = open(&unit, &SALT).unwrap();
            let touch = touch_of(&d, Some(&idx)).unwrap();
            assert!(ensure_touch(&mut txn, &tid, &ak, &mut idx, &mut f, &touch).unwrap());
            assert!(!idx.whole(), "loaded in part");
            assert_eq!(moved(f, &d), moved(st.clone(), &d));
        }
    }

    // notes/engine-paged.md, The work bound: however a hostile delta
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
}
