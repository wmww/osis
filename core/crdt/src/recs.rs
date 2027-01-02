//! The records of a map, set or bag, held whole or in part (notes/engine-paged.md): a node keeps a large collection as pages and
//! loads those an operation asks for.
//!
//! Invariant: no answer given here takes a record that is not loaded for one that is not there. What an operation asks of
//! records not loaded is noted (`asking`), and what it gave is void: whoever ran it loads what was missed and runs it again
//! (osis-engine, `pages::ask`).

use crate::fragment::Eid;
use crate::stamp::Dot;
use osis_base::Value;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

/// A range of dots from the first up to the second (`None`: unbounded).
pub type DotRange = (Option<Dot>, Option<Dot>);

/// What an operation asked for that is not loaded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Missed {
    pub dots: BTreeSet<Dot>,
    /// The records of these keys, or the elements of these values.
    pub keys: BTreeSet<Value>,
    /// A sequence's records, from the first dot of each up to the second.
    pub spans: Vec<(Dot, Dot)>,
    /// Some more records: it found none loaded that it looked for.
    pub more: bool,
    /// Every record.
    pub all: bool,
    /// A sequence's placement (`seq_lin`), its blocks by ID, and its dot-map chunks by first dot (`None`: the first).
    pub place: bool,
    pub blocks: BTreeSet<usize>,
    pub chunks: BTreeSet<Option<Dot>>,
    /// Not missed but spent: what following and planning on its placement looked at, about one per row of a whole pass.
    pub work: usize,
}

impl Missed {
    /// Whether anything was missed.
    pub fn any(&self) -> bool {
        *self != Missed { work: self.work, ..Missed::default() }
    }
    fn add(&mut self, o: Missed) {
        self.dots.extend(o.dots);
        self.keys.extend(o.keys);
        self.spans.extend(o.spans);
        self.more |= o.more;
        self.all |= o.all;
        self.place |= o.place;
        self.blocks.extend(o.blocks);
        self.chunks.extend(o.chunks);
        self.work += o.work;
    }
}

thread_local! {
    /// What was missed by what runs now (`asking`), by the collection (`Part::id`).
    static MISSED: RefCell<Option<BTreeMap<u32, Missed>>> = const { RefCell::new(None) };
    /// How often anything was missed.
    static COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Whether anything was missed with nobody asking.
    static UNASKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// How often anything was missed on this thread: what gave its answer meanwhile is void if that moved.
pub(crate) fn misses() -> usize {
    COUNT.get()
}

/// A collection held in part, by its ID among those of its state: whose misses these are.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Of(pub u32);

impl Of {
    pub(crate) fn miss(self, f: impl FnOnce(&mut Missed)) {
        COUNT.set(COUNT.get() + 1);
        if MISSED.with_borrow(Option::is_none) {
            debug_assert!(false, "a state held in part is asked for what is not loaded, and nobody loads it (`asking`)");
            UNASKED.set(true);
        }
        self.note(f);
    }
    fn note(self, f: impl FnOnce(&mut Missed)) {
        MISSED.with_borrow_mut(|m| {
            if let Some(m) = m {
                f(m.entry(self.0).or_default());
            }
        });
    }
    pub(crate) fn worked(self, n: usize) {
        self.note(|m| m.work += n);
    }
}

/// What `f` gives, and what it missed of each collection held in part that it looked at: what it gave is void unless that is
/// nothing.
pub fn asking<R>(f: impl FnOnce() -> R) -> (R, BTreeMap<u32, Missed>) {
    /// Puts back who asked before, though `f` panics: else whoever misses anything on this thread from then on seems to ask.
    struct Before(Option<BTreeMap<u32, Missed>>);
    impl Drop for Before {
        fn drop(&mut self) {
            MISSED.set(self.0.take());
        }
    }
    let _before = Before(MISSED.replace(Some(BTreeMap::new())));
    let r = f();
    (r, MISSED.take().unwrap_or_default())
}

/// `asking` of the collections from `ids` on alone: what was missed of others is missed by whoever asks outside.
pub fn asking_of<R>(ids: std::ops::RangeFrom<u32>, f: impl FnOnce() -> R) -> (R, BTreeMap<u32, Missed>) {
    let (r, mut others) = asking(f);
    let own = others.split_off(&ids.start);
    for (id, m) in others {
        if m.any() { Of(id).miss(|x| x.add(m)) } else { Of(id).worked(m.work) }
    }
    (r, own)
}

/// Whether anything was missed outside `asking` since the last call: an answer went out that took what is not loaded for what
/// is not there, so whatever was made of it has to fail.
pub fn unasked() -> bool {
    UNASKED.replace(false)
}

/// What `f` does with what is loaded of a state held in part, as who keeps its pages: it takes nothing for absent.
pub fn of_loaded<R>(f: impl FnOnce() -> R) -> R {
    let count = COUNT.get();
    let (r, _) = asking(f);
    COUNT.set(count);
    r
}

/// What is loaded of a collection held in part.
#[derive(Clone, Debug)]
pub(crate) struct Part {
    pub(crate) of: Of,
    /// The records of these ranges, ascending.
    ranges: Vec<DotRange>,
    /// Every record of these keys.
    keys: BTreeSet<Value>,
}

impl Part {
    pub(crate) fn new(id: u32) -> Part {
        Part { of: Of(id), ranges: Vec::new(), keys: BTreeSet::new() }
    }
    /// Whether the records from `a` to `b` are loaded.
    fn covers(&self, a: &Dot, b: &Dot) -> bool {
        let i = self.ranges.partition_point(|(lo, _)| lo.as_ref().is_none_or(|lo| lo <= a)).saturating_sub(1);
        let mut at = Some(a);
        for (lo, hi) in self.ranges.iter().skip(i) {
            if lo.as_ref().is_some_and(|lo| at.is_none_or(|at| lo > at)) {
                return false;
            }
            at = hi.as_ref();
            if at.is_none_or(|hi| b < hi) {
                return true;
            }
        }
        false
    }
    /// A miss of every record unless those in `[lo, hi)` (unbounded where `None`) are loaded.
    pub(crate) fn within(&self, lo: Option<&Dot>, hi: Option<&Dot>) {
        if !self.reaches(lo, hi) {
            self.of.miss(|m| m.all = true);
        }
    }
    /// Whether the records in `[lo, hi)` are loaded.
    pub(crate) fn reaches(&self, lo: Option<&Dot>, hi: Option<&Dot>) -> bool {
        let i = self.ranges.partition_point(|r| r.0.as_ref() <= lo).saturating_sub(1);
        let mut at = lo;
        for (a, b) in self.ranges.iter().skip(i) {
            if a.as_ref() > at {
                break;
            }
            at = b.as_ref();
            if at.is_none() || hi.is_some() && at >= hi {
                return true;
            }
        }
        false
    }
    /// Whether the record of `d` is loaded, if there is one.
    pub(crate) fn has(&self, d: &Dot) -> bool {
        self.covers(d, d)
    }
    fn dot(&self, d: &Dot) {
        if !self.has(d) {
            self.of.miss(|m| _ = m.dots.insert(d.clone()));
        }
    }
    /// Whether a sequence's records from `a` to `b` are loaded, else a miss.
    pub(crate) fn span(&self, a: &Dot, b: &Dot) -> bool {
        let ok = self.covers(a, b);
        if !ok {
            self.of.miss(|m| m.spans.push((a.clone(), b.clone())));
        }
        ok
    }
    /// The records of `range`, and every one of `keys`, are loaded now.
    pub(crate) fn cover(&mut self, range: Option<DotRange>, keys: BTreeSet<Value>) {
        self.keys.extend(keys);
        if let Some(r) = range {
            let i = self.ranges.partition_point(|(lo, _)| *lo <= r.0);
            self.ranges.insert(i, r);
        }
    }
}

/// Puts `page`, every record there is of `range`, into `held`, held in `part`: as it was stored, so nothing is joined. `false`, and
/// nothing is put: it is held whole, or holds one of them.
pub(crate) fn put_page<K: Rec, V>(held: &mut Noting<K, V>, part: &mut Option<Box<Part>>, range: DotRange, page: BTreeMap<K, V>) -> bool {
    let Some(p) = part.as_mut().filter(|_| !page.keys().any(|k| held.contains_key(k))) else { return false };
    p.cover(Some(range), BTreeSet::new());
    held.held.extend(page);
    true
}

/// What is held in `part` is held whole from now on, if every record of it is loaded: whether it is.
pub(crate) fn hold_whole(part: &mut Option<Box<Part>>) -> bool {
    part.take_if(|p| p.reaches(None, None));
    part.is_none()
}

/// The records of a collection, which note what changes of them while they are kept in pages, by dot: that decides which pages are
/// written (osis-engine, `pages::write_changed`).
///
/// Invariant: no record changes unnoted. They are changed through here alone, and `passing` changes none. A copy notes nothing, so a
/// collection that a copy took the place of is written whole.
#[derive(Debug)]
pub(crate) struct Noting<K, V> {
    held: BTreeMap<K, V>,
    /// `None`: not kept in pages, or not as they have it.
    noted: Option<Box<Noted>>,
}

#[derive(Debug)]
enum Noted {
    Dots(BTreeSet<Dot>),
    /// Any record may have changed.
    All,
}

impl<K: Clone, V: Clone> Clone for Noting<K, V> {
    fn clone(&self) -> Self {
        self.held.clone().into()
    }
}
impl<K, V> From<BTreeMap<K, V>> for Noting<K, V> {
    fn from(held: BTreeMap<K, V>) -> Self {
        Noting { held, noted: None }
    }
}
impl<K, V> std::ops::Deref for Noting<K, V> {
    type Target = BTreeMap<K, V>;
    fn deref(&self) -> &BTreeMap<K, V> {
        &self.held
    }
}

impl<K: Rec, V> Noting<K, V> {
    /// They are as the pages have them: notes from now on.
    pub(crate) fn start(&mut self) {
        self.noted = Some(Box::new(Noted::Dots(BTreeSet::new())));
    }
    pub(crate) fn stop(&mut self) {
        self.noted = None;
    }
    pub(crate) fn on(&self) -> bool {
        self.noted.is_some()
    }
    /// The dots whose records changed; `None` where any may have.
    pub(crate) fn changed(&self) -> Option<&BTreeSet<Dot>> {
        match self.noted.as_deref() {
            Some(Noted::Dots(d)) => Some(d),
            _ => None,
        }
    }
    /// The records of `d` count as changed.
    pub(crate) fn note(&mut self, d: &Dot) {
        if let Some(Noted::Dots(dots)) = self.noted.as_deref_mut()
            && !dots.contains(d)
        {
            dots.insert(d.clone());
        }
    }
    pub(crate) fn get_mut(&mut self, k: &K) -> Option<&mut V> {
        self.note(k.dot());
        self.held.get_mut(k)
    }
    pub(crate) fn insert(&mut self, k: K, v: V) -> Option<V> {
        self.note(k.dot());
        self.held.insert(k, v)
    }
    pub(crate) fn remove(&mut self, k: &K) -> Option<V> {
        self.note(k.dot());
        self.held.remove(k)
    }
    /// For a pass over all of them: any may have changed, so the collection is laid out anew.
    pub(crate) fn all_mut(&mut self) -> &mut BTreeMap<K, V> {
        self.noted.iter_mut().for_each(|n| **n = Noted::All);
        &mut self.held
    }
    pub(crate) fn into_held(self) -> BTreeMap<K, V> {
        self.held
    }
    /// On the way to what lies below them: who passes changes no record.
    pub(crate) fn passing(&mut self) -> &mut BTreeMap<K, V> {
        &mut self.held
    }
}

/// What a record is found by: its dot, in a map with its key.
pub(crate) trait Rec: Ord + Clone {
    fn dot(&self) -> &Dot;
    fn first(d: &Dot) -> Self;
}
impl Rec for Dot {
    fn dot(&self) -> &Dot {
        self
    }
    fn first(d: &Dot) -> Dot {
        d.clone()
    }
}
impl Rec for Eid {
    fn dot(&self) -> &Dot {
        &self.dot
    }
    fn first(d: &Dot) -> Eid {
        Eid::erased(d.clone())
    }
}

/// Records by dot. Equal by those loaded.
#[derive(Clone)]
pub(crate) struct Recs<K, V> {
    held: Noting<K, V>,
    /// Held in part.
    part: Option<Box<Part>>,
}

impl<K, V> Default for Recs<K, V> {
    fn default() -> Self {
        BTreeMap::new().into()
    }
}
impl<K: PartialEq, V: PartialEq> PartialEq for Recs<K, V> {
    fn eq(&self, o: &Self) -> bool {
        *self.held == *o.held
    }
}
impl<K: Eq, V: Eq> Eq for Recs<K, V> {}
impl<K: std::fmt::Debug, V: std::fmt::Debug> std::fmt::Debug for Recs<K, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.held.fmt(f)
    }
}
impl<K, V> From<BTreeMap<K, V>> for Recs<K, V> {
    fn from(held: BTreeMap<K, V>) -> Self {
        Recs { held: held.into(), part: None }
    }
}
impl<K: Ord, V, const N: usize> From<[(K, V); N]> for Recs<K, V> {
    fn from(x: [(K, V); N]) -> Self {
        BTreeMap::from(x).into()
    }
}
impl<K: Ord, V> FromIterator<(K, V)> for Recs<K, V> {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(i: I) -> Self {
        BTreeMap::from_iter(i).into()
    }
}
impl<K: Rec, V> Extend<(K, V)> for Recs<K, V> {
    fn extend<I: IntoIterator<Item = (K, V)>>(&mut self, i: I) {
        i.into_iter().for_each(|(k, v)| _ = self.insert(k, v));
    }
}
impl<K: Rec, V> IntoIterator for Recs<K, V> {
    type Item = (K, V);
    type IntoIter = std::collections::btree_map::IntoIter<K, V>;
    fn into_iter(self) -> Self::IntoIter {
        self.every();
        self.held.into_held().into_iter()
    }
}
impl<'a, K: Rec, V> IntoIterator for &'a Recs<K, V> {
    type Item = (&'a K, &'a V);
    type IntoIter = std::collections::btree_map::Iter<'a, K, V>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// As a `BTreeMap`'s, a miss noted where the answer is not of the records loaded alone.
impl<K: Rec, V> Recs<K, V> {
    fn at(&self, k: &K) {
        if let Some(p) = &self.part {
            p.dot(k.dot());
        }
    }
    /// A miss unless every record is loaded.
    pub(crate) fn every(&self) {
        if let Some(p) = &self.part {
            p.of.miss(|m| m.all = true);
        }
    }
    pub fn get(&self, k: &K) -> Option<&V> {
        self.at(k);
        self.held.get(k)
    }
    pub(crate) fn get_mut(&mut self, k: &K) -> Option<&mut V> {
        self.at(k);
        self.held.get_mut(k)
    }
    pub(crate) fn contains_key(&self, k: &K) -> bool {
        self.get(k).is_some()
    }
    pub(crate) fn insert(&mut self, k: K, v: V) -> Option<V> {
        self.at(&k);
        self.held.insert(k, v)
    }
    pub(crate) fn remove(&mut self, k: &K) -> Option<V> {
        self.at(k);
        self.held.remove(k)
    }
    /// The records of dot `d`.
    pub(crate) fn of_dot(&self, d: &Dot) -> impl Iterator<Item = (&K, &V)> + '_ {
        let d = d.clone();
        let from = K::first(&d);
        self.at(&from);
        self.held.range(from..).take_while(move |(k, _)| *k.dot() == d)
    }
    pub(crate) fn iter(&self) -> std::collections::btree_map::Iter<'_, K, V> {
        self.every();
        self.held.iter()
    }
    pub(crate) fn keys(&self) -> impl DoubleEndedIterator<Item = &K> + Clone {
        self.every();
        self.held.keys()
    }
    pub(crate) fn values(&self) -> std::collections::btree_map::Values<'_, K, V> {
        self.every();
        self.held.values()
    }
    pub(crate) fn values_mut(&mut self) -> std::collections::btree_map::ValuesMut<'_, K, V> {
        self.all_mut().values_mut()
    }
    pub(crate) fn retain(&mut self, f: impl FnMut(&K, &mut V) -> bool) {
        self.all_mut().retain(f);
    }
    /// `Noting::all_mut`, a miss unless every record is loaded.
    pub(crate) fn all_mut(&mut self) -> &mut BTreeMap<K, V> {
        self.every();
        self.held.all_mut()
    }
    /// The first record `f` takes.
    pub(crate) fn find(&self, mut f: impl FnMut(&K, &V) -> bool) -> Option<(&K, &V)> {
        // (a record not covered is known in part: another may take it)
        let x = self.held.iter().find(|(k, v)| self.part.as_ref().is_none_or(|p| p.has(k.dot())) && f(k, v));
        if let (None, Some(p)) = (&x, &self.part) {
            // (once those missed already are loaded, it may be found)
            p.of.miss(|m| m.more |= !m.any());
        }
        x
    }
    /// Whether it is known to have no record, so that it goes: one held in part stays, whatever its pages hold, until they are
    /// all loaded (`Fragment::hold_whole`). Whether something is there to read is another question (`Fragment::present`).
    pub(crate) fn is_empty(&self) -> bool {
        self.held.is_empty() && self.part.is_none()
    }
    /// The records loaded: a miss unless those in `[lo, hi)` are.
    pub(crate) fn within(&self, lo: Option<&Dot>, hi: Option<&Dot>) -> &BTreeMap<K, V> {
        self.part.iter().for_each(|p| p.within(lo, hi));
        &self.held
    }
    /// A miss unless every record of key or value `k` is loaded.
    pub(crate) fn of_key(&self, k: &Value) {
        if let Some(p) = self.part.as_ref().filter(|p| !p.keys.contains(k)) {
            p.of.miss(|m| _ = m.keys.insert(k.clone()));
        }
    }
    /// Those loaded: for who keeps the pages.
    pub(crate) fn loaded(&self) -> &BTreeMap<K, V> {
        &self.held
    }
    pub(crate) fn noting(&self) -> &Noting<K, V> {
        &self.held
    }
    pub(crate) fn noting_mut(&mut self) -> &mut Noting<K, V> {
        &mut self.held
    }
    /// Held in part from now on as the state's collection `id`, none of it loaded.
    pub(crate) fn set_part(&mut self, id: u32) {
        self.hold_in(Part::new(id));
    }
    /// Held in part from now on, `part` of it loaded.
    pub(crate) fn hold_in(&mut self, part: Part) {
        self.part = Some(Box::new(part));
    }
    /// Held whole from now on, if every record was loaded: whether it is.
    pub(crate) fn hold_whole(&mut self) -> bool {
        hold_whole(&mut self.part)
    }
    /// `put_page`.
    pub(crate) fn put_page(&mut self, range: DotRange, page: Recs<K, V>) -> bool {
        put_page(&mut self.held, &mut self.part, range, page.held.into_held())
    }
    /// What is loaded, if it is held in part.
    pub(crate) fn part(&self) -> Option<&Part> {
        self.part.as_deref()
    }
    pub(crate) fn part_mut(&mut self) -> Option<&mut Part> {
        self.part.as_deref_mut()
    }
}
