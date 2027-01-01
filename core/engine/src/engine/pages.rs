//! Paged states (notes/local-store.md, Units). A state keeps its large collections (a page or
//! more of elements), at any depth below struct fields, enum payloads and map entries, as pages of
//! consecutive root elements in the aspect's table, the rest as a skeleton in the unit. The
//! store's B+tree is the index: a page's row key is its collection's set ID and the
//! order-preserving bytes of its first dot, so the page holding a dot is the last row at or below
//! it (`table_rank`, `table_nth`), and a map key's entries and a set value's elements are found
//! through an index (set ID, keyed hash of the key or value under a node-local secret, dot). In
//! memory a state is loaded lazily: the skeleton first, then the pages a read, write or join
//! needs (`ensure_*`), or all of them (`load_all`) where the whole state is needed.

mod place;
mod reset;
mod stored;

use place::{Place, attach, invalidate_placement, place_whole, prefetch, step_index, write_place, write_placement};
pub use place::{Ranged, Runs, absorb, rebuild_placement, seq_range, unplaced};
pub(crate) use place::attach_ops;
pub use reset::Reset;
pub(crate) use reset::{join_reset, joins_by_page};
pub use stored::StoredPages;
use super::state::{decode, encode};
use super::{clear_table, scan_table};
use crate::error::{Error, Result};
use osis_base::{Ak, Tid, Value};
use osis_crdt::{Dot, Eid, Encoding, Fragment, PagedTouch, PathSeg, Paths, SeqPlace, SourceKind, Step};
use osis_store::{Shred, Table, Transaction};
use std::collections::{BTreeMap, BTreeSet};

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

/// The range of a page: its first dot (`None`: the collection's first page) and the next page's.
type Range = (Option<Dot>, Option<Dot>);

/// A paged collection.
#[derive(Clone, Debug)]
struct PageSet {
    id: u32,
    /// The index's hash key (`Core::key_salt`).
    salt: [u8; 32],
    path: Vec<Step>,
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
    fn new(id: u32, salt: [u8; 32], path: Vec<Step>, enc: Encoding) -> PageSet {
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

fn path_value(p: &[Step]) -> Value {
    Value::List(
        p.iter()
            .map(|s| match s {
                Step::Field(id) => Value::List(vec![Value::Int(0), Value::uint(*id)]),
                Step::Case(id) => Value::List(vec![Value::Int(1), Value::uint(*id)]),
                Step::Entry(id) => Value::List([Value::Int(2), dot_value(&id.dot)].into_iter().chain(id.key().cloned()).collect()),
            })
            .collect(),
    )
}

fn path_of(v: &Value) -> Result<Vec<Step>> {
    let bad = || Error::Corrupt("state page path");
    let Value::List(steps) = v else { return Err(bad()) };
    let n = |x: &i64| u64::try_from(*x).map_err(|_| bad());
    steps
        .iter()
        .map(|s| match s {
            Value::List(x) => match x.as_slice() {
                [Value::Int(0), Value::Int(id)] => Ok(Step::Field(n(id)?)),
                [Value::Int(1), Value::Int(id)] => Ok(Step::Case(n(id)?)),
                [Value::Int(2), d, k @ ..] if k.len() < 2 => Ok(Step::Entry(Eid::new(dot_of(d)?, k.first().cloned()))),
                _ => Err(bad()),
            },
            _ => Err(bad()),
        })
        .collect()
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
        idx.paths.insert(&path);
        idx.sets.insert(path.clone(), PageSet::new(u32::try_from(*id).map_err(|_| bad())?, *salt, path, enc));
    }
    Ok((f, idx))
}

fn table(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak) -> Result<Table> {
    txn.table(tid, ak, STATE_TABLE)?.ok_or(Error::Corrupt("state pages missing"))
}

/// Whether `set` pages a sequence.
fn is_seq(set: &PageSet) -> bool {
    matches!(set.enc, Encoding::List | Encoding::Text)
}

/// Whether `set` pages a map or set: its keys or values are indexed (`KEY_TABLE`).
fn is_keyed(set: &PageSet) -> bool {
    matches!(set.enc, Encoding::Map | Encoding::Set)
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
    let pl = if is_seq(set) {
        f.at_steps_mut(&set.path).and_then(|x| {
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

/// Loads the first page of `set`, and where a reset emptied that one the next, which holds an element if any does
/// (`rewrite_set`): a record on its path reads as there only once something below it is loaded.
fn ensure_first(txn: &mut Transaction<'_>, t: Table, set: &mut PageSet, bound: &mut Bound, f: &mut Fragment) -> Result<()> {
    let k = set.prefix();
    if set.whole {
        return Ok(());
    }
    if !set.loaded.contains_key(&k) {
        let v = txn.table_get(t, &k)?.ok_or(Error::Corrupt("first state page missing"))?;
        join_row(f, set, bound, k.clone(), &v)?;
    }
    let empty = f.at_steps(&set.path).and_then(Fragment::elem_count).is_none_or(|n| n == 0);
    match set.loaded.get(&k).and_then(|r| r.1.clone()).filter(|_| empty) {
        Some(next) => ensure_dot(txn, t, set, bound, f, &next),
        None => Ok(()),
    }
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

/// Loads what is read joined with what a join of `d` can change, or taking it out where `removing`, once `d`'s touch is
/// loaded (`ensure_touch`): of collections paged below map keys, what other records of those keys hold of the same keys and
/// values, and, below a key that names a reference, enough to tell that it reads (all of it where `removing`, as what is
/// loaded may be all that goes). So the references at the join's reach move as the whole state's do (`refs::Delta::reach`).
pub fn ensure_read_with(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &mut StatePages, f: &mut Fragment, d: &Fragment, removing: bool) -> Result<()> {
    let below: Vec<Vec<Step>> = idx.sets.iter().filter(|(p, s)| !s.whole && p.iter().any(|x| matches!(x, Step::Entry(_)))).map(|(p, _)| p.clone()).collect();
    if below.is_empty() {
        return Ok(());
    }
    let t = table(txn, tid, ak)?;
    // what it loads may hold further records of a dot
    loop {
        let at = f.reach(d);
        let mut more = false;
        for p in &below {
            let Some(set) = idx.sets.get_mut(p) else { continue };
            let had = set.loaded.len();
            let (a, b) = (at.read_with(p), d.read_with(p));
            for v in a.values.union(&b.values) {
                for d in key_dots(txn, tid, ak, set, v)? {
                    ensure_dot(txn, t, set, &mut idx.bound, f, &d)?;
                }
            }
            if (a.named || b.named) && removing {
                ensure_set(txn, tid, ak, t, set, &mut idx.bound, f)?;
            } else if (a.named || b.named) && set.loaded.is_empty() {
                ensure_first(txn, t, set, &mut idx.bound, f)?;
            }
            more |= set.loaded.len() > had;
        }
        if !more {
            return Ok(());
        }
    }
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
        out.push(row_dot(&key, start.len())?);
        Ok(())
    })?;
    Ok(out)
}

/// The dot of index row `key` (`key_row`), past its first `at` bytes.
fn row_dot(key: &[u8], at: usize) -> Result<Dot> {
    let bad = || Error::Corrupt("state key index");
    let tail = key.get(at..).ok_or_else(bad)?;
    dot_of(&osis_base::decode(tail, &osis_base::Limits::new(8, tail.len())).map_err(|_| bad())?)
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
                        if set.path.starts_with(&p)
                            && let Some(s @ Step::Entry(id)) = set.path.get(p.len())
                            && id.key() == Some(k)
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
        let mut set = PageSet::new(u32::try_from(i).map_err(|_| Error::Corrupt("state sets"))?, *salt, p.clone(), c.encoding());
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
    for (p, dots) in &touch.elems {
        let nested = idx.nested(p);
        let (Some(set), Some(c)) = (idx.sets.get_mut(p), f.at_steps(p)) else { return Ok(None) };
        if !rewrite_set(txn, t, kt, set, c, &nested, dots, shred)? {
            return Ok(None);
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
    if !touch.skeleton {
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
}
