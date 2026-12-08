//! The engine's in-memory indexes as persistent collections (`imbl`): a clone costs a
//! pointer copy per collection, so a mark is a clone and a rollback puts the clone back
//! (`Core::rollback_to`), inside an `Undoable` stretch ended undone, which restores the stamps the
//! undone writes moved (`Stamps::restored`). Each change stamps what it moved (`memo::Stamps`); a
//! read is stamped too: `get` and `contains` read one key, `Deref` the whole collection, so a
//! `Memo` computing depends on what it read here. Each collection keeps what the running
//! transaction changed (since the last `commit`), which the persisted index is written from.

use osis_base::memo::Stamps;
use imbl::{OrdMap, OrdSet};
use std::borrow::Borrow;
use std::collections::BTreeMap;
use std::hash::Hash;
use std::ops::{Bound, Deref};

/// What an index does at the end of a transaction.
pub(crate) trait Indexed {
    /// Forgets what the running transaction changed (it committed).
    fn commit(&mut self);
    /// Names its stamps (`Effects` causes name an index by its field).
    fn name(&mut self, _name: &'static str) {}
    /// Its count of writes: equal at two points of its history, nothing was written between.
    fn writes(&self) -> u64;
}

/// Stamps of an index put back by value (`Stamps::restored`).
fn stamps<C>() -> Stamps {
    Stamps::of::<C>().restored()
}

/// A map, with each key the running transaction changed and its value before.
#[derive(Clone)]
pub struct JMap<K: Ord + Clone, V: Clone> {
    map: OrdMap<K, V>,
    /// The map as the last committed transaction left it.
    base: OrdMap<K, V>,
    /// The keys changed since.
    touched: OrdSet<K>,
    stamps: Stamps,
    /// Each key's run (`by_run`): a write stamps its run too, read by `run`.
    run: Option<fn(&K) -> u64>,
    /// The keys committed transactions changed since `take_written` (`noting_writes`).
    written: Option<OrdSet<K>>,
    writes: u64,
}

/// A `JSetMap`'s key set as its stamps name it (`JSetMap::keys_held`).
#[derive(Hash)]
struct Keys;

/// A run of a map's keys as its stamps name it (`JMap::by_run`).
#[derive(Hash)]
struct Run(u64);

impl<K: Ord + Clone + Hash + Send + Sync + 'static, V: Clone> Default for JMap<K, V> {
    fn default() -> Self {
        JMap { map: OrdMap::new(), base: OrdMap::new(), touched: OrdSet::new(), stamps: stamps::<Self>(), run: None, written: None, writes: 0 }
    }
}

impl<K: Ord + Clone + std::fmt::Debug, V: Clone + std::fmt::Debug> std::fmt::Debug for JMap<K, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.map.fmt(f)
    }
}

impl<K: Ord + Clone, V: Clone> Deref for JMap<K, V> {
    type Target = OrdMap<K, V>;
    fn deref(&self) -> &OrdMap<K, V> {
        self.stamps.read_all();
        &self.map
    }
}

impl<K: Ord + Clone + Hash + Send + Sync + 'static, V: Clone> JMap<K, V> {
    /// A map whose keys fall in runs (`run` names a key's: keys of one run are adjacent in key
    /// order), each readable alone (`run`): a reader of one run moves with a write in it alone.
    pub fn by_run(run: fn(&K) -> u64) -> Self {
        JMap { run: Some(run), ..JMap::default() }
    }
    /// A map noting the keys each committed transaction changed, for `take_written`.
    pub fn noting_writes() -> Self {
        JMap { written: Some(OrdSet::new()), ..JMap::default() }
    }
    /// The keys committed transactions changed since the last call (`noting_writes`).
    pub fn take_written(&mut self) -> Vec<K> {
        self.written.as_mut().map(|w| std::mem::take(w).iter().cloned().collect()).unwrap_or_default()
    }
    /// The entries in `range`, all of run `r` (`by_run`): a read of that run alone.
    pub fn run<R: std::ops::RangeBounds<K>>(&self, r: u64, range: R) -> impl DoubleEndedIterator<Item = (&K, &V)> + '_ {
        debug_assert!(self.run.is_some(), "a run read of a map without runs");
        self.stamps.read(&Run(r));
        self.map.range(range)
    }
    /// The keys, read as such (`JSetMap::keys_held`): moved when a key comes or goes, not when
    /// a value changes.
    pub fn keys_held(&self) -> impl DoubleEndedIterator<Item = &K> + '_ {
        self.stamps.read(&Keys);
        self.map.keys()
    }
    /// Stamps what a write of `k` moves beside `k`: its run, if the map has runs, and the keys
    /// when `k` came or went; notes `k` changed.
    fn wrote_also(&mut self, k: &K, came_or_went: bool) {
        if let Some(f) = self.run {
            self.stamps.wrote(&Run(f(k)), true);
        }
        if came_or_went {
            self.stamps.wrote(&Keys, true);
        }
        self.touched.insert(k.clone());
        self.writes += 1;
    }
    pub fn get<Q: Ord + Hash + ?Sized>(&self, k: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        self.stamps.read(k);
        self.map.get(k)
    }
    pub fn contains_key<Q: Ord + Hash + ?Sized>(&self, k: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.stamps.read(k);
        self.map.contains_key(k)
    }
    pub fn insert(&mut self, k: K, v: V) -> Option<V> {
        self.will_set(&k);
        self.map.insert(k, v)
    }
    /// Stamps a write setting `k`, present or not.
    fn will_set(&mut self, k: &K) {
        let added = !self.map.contains_key(k);
        self.stamps.wrote_added(k, true, added);
        self.wrote_also(k, added);
    }
    pub fn remove(&mut self, k: &K) -> Option<V> {
        if self.map.contains_key(k) {
            self.stamps.wrote_removed(k);
            self.wrote_also(k, true);
        }
        self.map.remove(k)
    }
    /// A reader's cursor over the keys added from now on (`memo::Feed`), an undo restoring one
    /// included; one added and then undone is given too (the reader finds it absent).
    pub fn feed(&self) -> osis_base::memo::Feed<K> {
        self.stamps.feed()
    }
    /// A reader's cursor over the keys removed from now on (`memo::Removals`); one removed and
    /// then undone is given too (the reader finds it present).
    pub fn removals(&self) -> osis_base::memo::Removals<K> {
        self.stamps.removals()
    }
    /// What the running transaction changed, each key with its value before it.
    pub fn before(&self) -> BTreeMap<&K, Option<&V>> {
        self.touched.iter().map(|k| (k, self.base.get(k))).collect()
    }
    /// The value to change in place.
    pub fn get_mut(&mut self, k: &K) -> Option<&mut V> {
        if !self.map.contains_key(k) {
            return None;
        }
        self.stamps.wrote(k, true);
        self.wrote_also(k, false);
        self.map.get_mut(k)
    }
    /// The value of `k`, inserted from `default` if absent, to change in place.
    pub fn entry_or(&mut self, k: K, default: impl FnOnce() -> V) -> &mut V {
        self.will_set(&k);
        self.map.entry(k).or_insert_with(default)
    }
    /// Changes the value of `k` (from `default` if absent) by `f`, written only if it changed.
    pub fn upsert(&mut self, k: K, default: impl FnOnce() -> V, f: impl FnOnce(&mut V))
    where
        V: PartialEq,
    {
        let old = self.map.get(&k);
        let mut v = old.cloned().unwrap_or_else(default);
        f(&mut v);
        if old != Some(&v) {
            let added = old.is_none();
            self.stamps.wrote_added(&k, true, added);
            self.wrote_also(&k, added);
            self.map.insert(k, v);
        }
    }
    pub fn entry_or_default(&mut self, k: K) -> &mut V
    where
        V: Default,
    {
        self.entry_or(k, V::default)
    }
    /// Keeps the entries `f` accepts.
    pub fn retain(&mut self, mut f: impl FnMut(&K, &V) -> bool) {
        let gone: Vec<K> = self.map.iter().filter(|(k, v)| !f(k, v)).map(|(k, _)| k.clone()).collect();
        for k in gone {
            self.remove(&k);
        }
    }
    pub fn extend(&mut self, it: impl IntoIterator<Item = (K, V)>) {
        for (k, v) in it {
            self.insert(k, v);
        }
    }
    /// Whether the running transaction changed any key.
    pub fn changed(&self) -> bool {
        !self.touched.is_empty()
    }
    /// The keys the running transaction changed.
    pub fn logged(&self) -> Vec<K> {
        self.touched.iter().cloned().collect()
    }
}

impl<K: Ord + Clone + Hash + Send + Sync + 'static, V: Clone> Indexed for JMap<K, V> {
    fn name(&mut self, name: &'static str) {
        self.stamps.rename(name);
    }
    fn commit(&mut self) {
        if self.touched.is_empty() {
            return;
        }
        let touched = std::mem::take(&mut self.touched);
        if let Some(w) = &mut self.written {
            w.extend(touched.iter().cloned());
        }
        self.base = self.map.clone();
    }
    fn writes(&self) -> u64 {
        self.writes
    }
}

/// A set, with each item the running transaction changed.
#[derive(Clone)]
pub struct JSet<T: Ord + Clone> {
    set: OrdSet<T>,
    touched: OrdSet<T>,
    stamps: Stamps,
    writes: u64,
}

impl<T: Ord + Clone + Hash + Send + Sync + 'static> Default for JSet<T> {
    fn default() -> Self {
        JSet { set: OrdSet::new(), touched: OrdSet::new(), stamps: stamps::<Self>(), writes: 0 }
    }
}

impl<T: Ord + Clone + std::fmt::Debug> std::fmt::Debug for JSet<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.set.fmt(f)
    }
}

impl<T: Ord + Clone> Deref for JSet<T> {
    type Target = OrdSet<T>;
    fn deref(&self) -> &OrdSet<T> {
        self.stamps.read_all();
        &self.set
    }
}

impl<T: Ord + Clone + Hash + Send + Sync + 'static> JSet<T> {
    /// A reader's cursor over the items added from now on (`memo::Feed`), an undo restoring one
    /// included.
    pub fn feed(&self) -> osis_base::memo::Feed<T> {
        self.stamps.feed()
    }
    pub fn contains<Q: Ord + Hash + ?Sized>(&self, t: &Q) -> bool
    where
        T: Borrow<Q>,
    {
        self.stamps.read(t);
        self.set.contains(t)
    }
    pub fn insert(&mut self, t: T) -> bool {
        let new = self.set.insert(t.clone()).is_none();
        if new {
            self.stamps.wrote_added(&t, true, true);
            self.touched.insert(t);
            self.writes += 1;
        }
        new
    }
    pub fn remove(&mut self, t: &T) -> bool {
        let was = self.set.remove(t).is_some();
        if was {
            self.stamps.wrote_removed(t);
            self.touched.insert(t.clone());
            self.writes += 1;
        }
        was
    }
    pub fn extend(&mut self, it: impl IntoIterator<Item = T>) {
        for t in it {
            self.insert(t);
        }
    }
    /// The items the running transaction changed.
    pub fn logged(&self) -> Vec<T> {
        self.touched.iter().cloned().collect()
    }
}

impl<T: Ord + Clone + Hash + Send + Sync + 'static> Indexed for JSet<T> {
    fn name(&mut self, name: &'static str) {
        self.stamps.rename(name);
    }
    fn commit(&mut self) {
        self.touched = OrdSet::new();
    }
    fn writes(&self) -> u64 {
        self.writes
    }
}

/// A probe among a flattened map's keys `(key, inner key)`: one entry, or the edge before or
/// after all of one key's (a range or lookup by key needs no least or greatest inner key).
struct Probe<'a, K, K2> {
    k: &'a K,
    at: At<'a, K2>,
}

enum At<'a, K2> {
    Below,
    Inner(&'a K2),
    Above,
}

impl<K: Ord, K2: Ord> equivalent::Equivalent<(K, K2)> for Probe<'_, K, K2> {
    fn equivalent(&self, e: &(K, K2)) -> bool {
        equivalent::Comparable::compare(self, e).is_eq()
    }
}

impl<K: Ord, K2: Ord> equivalent::Comparable<(K, K2)> for Probe<'_, K, K2> {
    fn compare(&self, e: &(K, K2)) -> std::cmp::Ordering {
        self.k.cmp(&e.0).then(match self.at {
            At::Below => std::cmp::Ordering::Less,
            At::Inner(k2) => k2.cmp(&e.1),
            At::Above => std::cmp::Ordering::Greater,
        })
    }
}

fn below<K, K2>(k: &K) -> Probe<'_, K, K2> {
    Probe { k, at: At::Below }
}

fn above<K, K2>(k: &K) -> Probe<'_, K, K2> {
    Probe { k, at: At::Above }
}

fn inner<'a, K, K2>(k: &'a K, k2: &'a K2) -> Probe<'a, K, K2> {
    Probe { k, at: At::Inner(k2) }
}

/// Two probes bounding a run of entries.
type Bounds<'a, K, K2> = (Bound<Probe<'a, K, K2>>, Bound<Probe<'a, K, K2>>);

/// The probes bounding the entries whose keys are in `r`.
fn key_bounds<'a, K, K2>(r: &'a impl std::ops::RangeBounds<K>) -> Bounds<'a, K, K2> {
    let lo = match r.start_bound() {
        Bound::Included(k) => Bound::Excluded(below(k)),
        Bound::Excluded(k) => Bound::Excluded(above(k)),
        Bound::Unbounded => Bound::Unbounded,
    };
    let hi = match r.end_bound() {
        Bound::Included(k) => Bound::Excluded(above(k)),
        Bound::Excluded(k) => Bound::Excluded(below(k)),
        Bound::Unbounded => Bound::Unbounded,
    };
    (lo, hi)
}

type Flat<K, K2, V> = OrdMap<(K, K2), V>;
type Entries<'a, K, K2, V> = imbl::ordmap::RangedIter<'a, (K, K2), V, imbl::shared_ptr::DefaultSharedPtr>;

/// The entries of `map` between two probes.
fn entries<'a, K: Ord, K2: Ord, V>(map: &'a Flat<K, K2, V>, lo: Bound<Probe<'_, K, K2>>, hi: Bound<Probe<'_, K, K2>>) -> Entries<'a, K, K2, V> {
    map.range::<_, Probe<'_, K, K2>>((lo, hi))
}

/// One key's entries in a flattened map (`JNested`, and `JSetMap`'s `Members`), each inner key with
/// its value: a run of the flattened map, perhaps empty.
pub struct Inner<'a, K, K2, V> {
    map: &'a Flat<K, K2, V>,
    k: &'a K,
}

impl<K, K2, V> Clone for Inner<'_, K, K2, V> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<K, K2, V> Copy for Inner<'_, K, K2, V> {}

impl<K: Ord, K2: Ord + std::fmt::Debug, V: std::fmt::Debug> std::fmt::Debug for Inner<'_, K, K2, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

/// A key's entries, ascending by inner key (`Inner::iter`).
pub struct InnerIter<'a, K, K2, V>(Entries<'a, K, K2, V>);

impl<'a, K: Ord, K2: Ord, V> Iterator for InnerIter<'a, K, K2, V> {
    type Item = (&'a K2, &'a V);
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|(k, v)| (&k.1, v))
    }
}

impl<K: Ord, K2: Ord, V> DoubleEndedIterator for InnerIter<'_, K, K2, V> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.0.next_back().map(|(k, v)| (&k.1, v))
    }
}

impl<'a, K: Ord, K2: Ord, V> Inner<'a, K, K2, V> {
    pub fn iter(&self) -> InnerIter<'a, K, K2, V> {
        InnerIter(entries(self.map, Bound::Excluded(below(self.k)), Bound::Excluded(above(self.k))))
    }
    pub fn keys(&self) -> impl DoubleEndedIterator<Item = &'a K2> + use<'a, K, K2, V> {
        self.iter().map(|(k2, _)| k2)
    }
    pub fn values(&self) -> impl DoubleEndedIterator<Item = &'a V> + use<'a, K, K2, V> {
        self.iter().map(|(_, v)| v)
    }
    pub fn is_empty(&self) -> bool {
        self.iter().next().is_none()
    }
    /// The count of entries: O(entries).
    pub fn len(&self) -> usize {
        self.iter().count()
    }
    pub fn get(&self, k2: &K2) -> Option<&'a V> {
        self.map.get(&inner(self.k, k2))
    }
    pub fn contains_key(&self, k2: &K2) -> bool {
        self.get(k2).is_some()
    }
    /// The entries with inner keys in `r`, ascending.
    pub fn range<R: std::ops::RangeBounds<K2>>(&self, r: R) -> InnerIter<'a, K, K2, V> {
        let lo = match r.start_bound() {
            Bound::Included(k2) => Bound::Included(inner(self.k, k2)),
            Bound::Excluded(k2) => Bound::Excluded(inner(self.k, k2)),
            Bound::Unbounded => Bound::Excluded(below(self.k)),
        };
        let hi = match r.end_bound() {
            Bound::Included(k2) => Bound::Included(inner(self.k, k2)),
            Bound::Excluded(k2) => Bound::Excluded(inner(self.k, k2)),
            Bound::Unbounded => Bound::Excluded(above(self.k)),
        };
        InnerIter(entries(self.map, lo, hi))
    }
}

impl<'a, K: Ord, K2: Ord, V> IntoIterator for Inner<'a, K, K2, V> {
    type Item = (&'a K2, &'a V);
    type IntoIter = InnerIter<'a, K, K2, V>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// The entries of `k` in `map`, if any.
fn inner_of<'a, K: Ord, K2: Ord, V>(map: &'a Flat<K, K2, V>, k: &K) -> Option<Inner<'a, K, K2, V>> {
    let (e, _) = entries(map, Bound::Excluded(below(k)), Bound::Excluded(above(k))).next()?;
    Some(Inner { map, k: &e.0 })
}

/// Each key of a run of a flattened map with its entries, ascending: a seek per key.
pub struct Groups<'a, K, K2, V> {
    map: &'a Flat<K, K2, V>,
    /// The first entry of the next key.
    next: Option<&'a K>,
    /// The key of the run's last entry.
    last: Option<&'a K>,
}

impl<'a, K: Ord, K2: Ord, V> Groups<'a, K, K2, V> {
    fn new(map: &'a Flat<K, K2, V>, lo: Bound<Probe<'_, K, K2>>, hi: Bound<Probe<'_, K, K2>>) -> Self {
        let mut run = entries(map, lo, hi);
        let next = run.next().map(|e| &e.0.0);
        let last = run.next_back().map(|e| &e.0.0).or(next);
        Groups { map, next, last }
    }
}

impl<'a, K: Ord, K2: Ord, V> Iterator for Groups<'a, K, K2, V> {
    type Item = (&'a K, Inner<'a, K, K2, V>);
    fn next(&mut self) -> Option<Self::Item> {
        let k = self.next?;
        self.next = match self.last {
            Some(l) if l > k => entries(self.map, Bound::Excluded(above(k)), Bound::Unbounded).next().map(|e| &e.0.0),
            _ => None,
        };
        Some((k, Inner { map: self.map, k }))
    }
}

/// One key's members in a `JSetMap`, perhaps none.
pub struct Members<'a, K, T>(Inner<'a, K, T, ()>);

impl<K, T> Clone for Members<'_, K, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<K, T> Copy for Members<'_, K, T> {}

impl<K: Ord, T: Ord + std::fmt::Debug> std::fmt::Debug for Members<'_, K, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

/// A key's members, ascending (`Members::iter`).
pub struct MemberIter<'a, K, T>(InnerIter<'a, K, T, ()>);

impl<'a, K: Ord, T: Ord> Iterator for MemberIter<'a, K, T> {
    type Item = &'a T;
    fn next(&mut self) -> Option<&'a T> {
        self.0.next().map(|(t, _)| t)
    }
}

impl<'a, K: Ord, T: Ord> DoubleEndedIterator for MemberIter<'a, K, T> {
    fn next_back(&mut self) -> Option<&'a T> {
        self.0.next_back().map(|(t, _)| t)
    }
}

impl<'a, K: Ord, T: Ord> Members<'a, K, T> {
    pub fn iter(&self) -> MemberIter<'a, K, T> {
        MemberIter(self.0.iter())
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// The count of members: O(members).
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn contains(&self, t: &T) -> bool {
        self.0.contains_key(t)
    }
    pub fn first(&self) -> Option<&'a T> {
        self.iter().next()
    }
    pub fn last(&self) -> Option<&'a T> {
        self.iter().next_back()
    }
    /// The members in `r`, ascending.
    pub fn range<R: std::ops::RangeBounds<T>>(&self, r: R) -> MemberIter<'a, K, T> {
        MemberIter(self.0.range(r))
    }
}

impl<'a, K: Ord, T: Ord> IntoIterator for Members<'a, K, T> {
    type Item = &'a T;
    type IntoIter = MemberIter<'a, K, T>;
    fn into_iter(self) -> MemberIter<'a, K, T> {
        self.iter()
    }
}

/// Each key of a run of a `JSetMap` with its members.
pub type SetGroups<'a, K, T> = std::iter::Map<Groups<'a, K, T, ()>, fn((&'a K, Inner<'a, K, T, ()>)) -> (&'a K, Members<'a, K, T>)>;

fn set_groups<'a, K: Ord, T: Ord>(g: Groups<'a, K, T, ()>) -> SetGroups<'a, K, T> {
    g.map(|(k, i)| (k, Members(i)))
}

/// One key's members of a `JSetMap`, owning a copy of the map (`JSetMap::copy_of`): held across
/// writes of the map, and unchanged by them.
#[derive(Clone)]
pub struct SetCopy<K: Ord + Clone, T: Ord + Clone> {
    set: Flat<K, T, ()>,
    k: K,
}

impl<K: Ord + Clone, T: Ord + Clone> SetCopy<K, T> {
    pub fn members(&self) -> Members<'_, K, T> {
        Members(Inner { map: &self.set, k: &self.k })
    }
}

/// A map of sets as one flattened set of `(key, member)` (a key with no member is absent), with
/// each entry the running transaction changed. A write copies one path, however many members its
/// key has (notes/snapshot-reads-design.md, The engine's state).
#[derive(Clone)]
pub struct JSetMap<K: Ord + Clone, T: Ord + Clone> {
    set: Flat<K, T, ()>,
    /// The entries as the last committed transaction left them.
    base: Flat<K, T, ()>,
    /// The entries changed since.
    touched: OrdSet<(K, T)>,
    stamps: Stamps,
    /// Each key's run (`by_run`), as `JMap`'s.
    run: Option<fn(&K) -> u64>,
    writes: u64,
}

impl<K: Ord + Clone + Hash + Send + Sync + 'static, T: Ord + Clone + Send + Sync + 'static> Default for JSetMap<K, T> {
    fn default() -> Self {
        JSetMap { set: OrdMap::new(), base: OrdMap::new(), touched: OrdSet::new(), stamps: stamps::<Self>(), run: None, writes: 0 }
    }
}

impl<K: Ord + Clone + std::fmt::Debug, T: Ord + Clone + std::fmt::Debug> std::fmt::Debug for JSetMap<K, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.set.keys()).finish()
    }
}

impl<K: Ord + Clone, T: Ord + Clone> JSetMap<K, T> {
    /// Each key with its members: a read of the whole map.
    pub fn iter(&self) -> SetGroups<'_, K, T> {
        self.stamps.read_all();
        set_groups(Groups::new(&self.set, Bound::Unbounded, Bound::Unbounded))
    }
    /// The keys with members: a read of the whole map.
    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.iter().map(|(k, _)| k)
    }
    /// Each key in `r` with its members: a read of the whole map.
    pub fn range<R: std::ops::RangeBounds<K>>(&self, r: R) -> SetGroups<'_, K, T> {
        self.stamps.read_all();
        let (lo, hi) = key_bounds(&r);
        set_groups(Groups::new(&self.set, lo, hi))
    }
    /// Every (key, member), as a map to nothing: a read of the whole map.
    pub fn entries(&self) -> &OrdMap<(K, T), ()> {
        self.stamps.read_all();
        &self.set
    }
    pub fn is_empty(&self) -> bool {
        self.stamps.read_all();
        self.set.is_empty()
    }
}

impl<K: Ord + Clone + Hash + Send + Sync + 'static, T: Ord + Clone + Send + Sync + 'static> JSetMap<K, T> {
    /// Whether `k`'s set holds `t`: a read of `k`'s set.
    pub fn contains(&self, k: &K, t: &T) -> bool {
        self.stamps.read(k);
        self.set.contains_key(&inner(k, t))
    }
    /// The members of `k`, if any (a read of that key: any change of its members moves it).
    pub fn get(&self, k: &K) -> Option<Members<'_, K, T>> {
        self.stamps.read(k);
        inner_of(&self.set, k).map(Members)
    }
    /// The members of `k`, none or some (a read of that key, as `get`).
    pub fn of<'a>(&'a self, k: &'a K) -> Members<'a, K, T> {
        self.stamps.read(k);
        Members(Inner { map: &self.set, k })
    }
    pub fn contains_key(&self, k: &K) -> bool {
        self.get(k).is_some()
    }
    /// A map whose keys fall in runs, each readable alone (`JMap::by_run`).
    pub fn by_run(run: fn(&K) -> u64) -> Self {
        JSetMap { run: Some(run), ..JSetMap::default() }
    }
    /// Each key in `range` with its members, all of run `r` (`by_run`): a read of that run alone.
    pub fn run<R: std::ops::RangeBounds<K>>(&self, r: u64, range: R) -> SetGroups<'_, K, T> {
        debug_assert!(self.run.is_some(), "a run read of a map without runs");
        self.stamps.read(&Run(r));
        let (lo, hi) = key_bounds(&range);
        set_groups(Groups::new(&self.set, lo, hi))
    }
    /// Stamps `k`, a `Feed`'s key when it had no member before (`added`), its run, and the keys
    /// (`keys_held`) when it came or went; notes `(k, t)` changed.
    fn stamp(&mut self, k: &K, t: &T, added: bool) {
        let present = inner_of(&self.set, k).is_some();
        if present {
            self.stamps.wrote_added(k, true, added);
        } else {
            self.stamps.wrote_removed(k);
        }
        if let Some(f) = self.run {
            self.stamps.wrote(&Run(f(k)), true);
        }
        if added || !present {
            self.stamps.wrote(&Keys, true);
        }
        self.touched.insert((k.clone(), t.clone()));
        self.writes += 1;
    }
    /// The keys with members, read as such: moved when a key comes or goes, not when its
    /// members change.
    pub fn keys_held(&self) -> impl Iterator<Item = &K> {
        self.stamps.read(&Keys);
        Groups::new(&self.set, Bound::Unbounded, Bound::Unbounded).map(|(k, _)| k)
    }
    /// A reader's cursor over the keys that gain a first member from now on (`memo::Feed`), an
    /// undo restoring one included.
    pub fn feed(&self) -> osis_base::memo::Feed<K> {
        self.stamps.feed()
    }
    pub fn insert(&mut self, k: K, t: T) -> bool {
        if self.set.contains_key(&inner(&k, &t)) {
            return false;
        }
        let added = inner_of(&self.set, &k).is_none();
        self.set.insert((k.clone(), t.clone()), ());
        self.stamp(&k, &t, added);
        true
    }
    pub fn remove(&mut self, k: &K, t: &T) -> bool {
        if self.set.remove(&inner(k, t)).is_none() {
            return false;
        }
        self.stamp(k, t, false);
        true
    }
    /// Sets the members of `k` to `now`: inserts and removes only the members that differ.
    /// Whether any did.
    pub fn set(&mut self, k: &K, now: &std::collections::BTreeSet<T>) -> bool {
        let gone: Vec<T> = Members(Inner { map: &self.set, k }).iter().filter(|t| !now.contains(t)).cloned().collect();
        let mut moved = !gone.is_empty();
        for t in &gone {
            self.remove(k, t);
        }
        for t in now {
            moved |= self.insert(k.clone(), t.clone());
        }
        moved
    }
    /// The members of `k` as an owned copy, for the price of a clone of the map's root (a read of
    /// that key, as `get`).
    pub fn copy_of(&self, k: &K) -> SetCopy<K, T> {
        self.stamps.read(k);
        SetCopy { set: self.set.clone(), k: k.clone() }
    }
    /// Each entry the running transaction changed, and whether it was in when it began.
    pub fn was_in(&self) -> BTreeMap<(K, T), bool> {
        self.touched.iter().map(|e| (e.clone(), self.base.contains_key(e))).collect()
    }
    /// The entries the running transaction changed.
    pub fn logged(&self) -> Vec<(K, T)> {
        self.touched.iter().cloned().collect()
    }
}

impl<K: Ord + Clone + Hash + Send + Sync + 'static, T: Ord + Clone + Send + Sync + 'static> Indexed for JSetMap<K, T> {
    fn name(&mut self, name: &'static str) {
        self.stamps.rename(name);
    }
    fn commit(&mut self) {
        if !self.touched.is_empty() {
            self.touched = OrdSet::new();
            self.base = self.set.clone();
        }
    }
    fn writes(&self) -> u64 {
        self.writes
    }
}

/// A map of maps as one flattened map keyed by `(key, inner key)` (a key with no entry is absent).
#[derive(Clone)]
pub struct JNested<K: Ord + Clone, K2: Ord + Clone, V: Clone> {
    map: Flat<K, K2, V>,
    /// The keys the running transaction changed an entry of.
    touched: OrdSet<K>,
    stamps: Stamps,
    writes: u64,
}

impl<K: Ord + Clone + Hash, K2: Ord + Clone, V: Clone> Default for JNested<K, K2, V> {
    fn default() -> Self {
        JNested { map: OrdMap::new(), touched: OrdSet::new(), stamps: stamps::<Self>(), writes: 0 }
    }
}

impl<K: Ord + Clone + std::fmt::Debug, K2: Ord + Clone + std::fmt::Debug, V: Clone + std::fmt::Debug> std::fmt::Debug for JNested<K, K2, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.map.fmt(f)
    }
}

impl<K: Ord + Clone + Hash, K2: Ord + Clone, V: Clone> JNested<K, K2, V> {
    /// The entries of `k`, if any (a read of that key: any change of its entries moves it).
    pub fn get(&self, k: &K) -> Option<Inner<'_, K, K2, V>> {
        self.stamps.read(k);
        inner_of(&self.map, k)
    }
    /// Each key with its entries: a read of the whole map.
    pub fn iter(&self) -> Groups<'_, K, K2, V> {
        self.stamps.read_all();
        Groups::new(&self.map, Bound::Unbounded, Bound::Unbounded)
    }
    /// Each key in `r` with its entries: a read of the whole map.
    pub fn range<R: std::ops::RangeBounds<K>>(&self, r: R) -> Groups<'_, K, K2, V> {
        self.stamps.read_all();
        let (lo, hi) = key_bounds(&r);
        Groups::new(&self.map, lo, hi)
    }
    /// Every entry by `(key, inner key)`: a read of the whole map.
    pub fn entries(&self) -> &OrdMap<(K, K2), V> {
        self.stamps.read_all();
        &self.map
    }
    fn stamp(&mut self, k: &K) {
        self.stamps.wrote(k, inner_of(&self.map, k).is_some());
        self.touched.insert(k.clone());
        self.writes += 1;
    }
    /// The keys the running transaction changed an entry of.
    pub fn logged(&self) -> Vec<K> {
        self.touched.iter().cloned().collect()
    }
    /// The value of `(k, k2)` to change in place.
    pub fn get_mut(&mut self, k: &K, k2: &K2) -> Option<&mut V> {
        if !self.map.contains_key(&inner(k, k2)) {
            return None;
        }
        self.stamp(k);
        self.map.get_mut(&inner(k, k2))
    }
    /// Removes every entry of `k`; whether there was one.
    pub fn remove_key(&mut self, k: &K) -> bool {
        let gone: Vec<K2> = inner_of(&self.map, k).map(|i| i.keys().cloned().collect()).unwrap_or_default();
        for k2 in &gone {
            self.map.remove(&inner(k, k2));
        }
        if !gone.is_empty() {
            self.stamp(k);
        }
        !gone.is_empty()
    }
    pub fn insert(&mut self, k: K, k2: K2, v: V) -> Option<V> {
        let old = self.map.insert((k.clone(), k2), v);
        self.stamp(&k);
        old
    }
    pub fn remove(&mut self, k: &K, k2: &K2) -> Option<V> {
        let old = self.map.remove(&inner(k, k2))?;
        self.stamp(k);
        Some(old)
    }
}

impl<K: Ord + Clone + Hash, K2: Ord + Clone, V: Clone> Indexed for JNested<K, K2, V> {
    fn name(&mut self, name: &'static str) {
        self.stamps.rename(name);
    }
    fn commit(&mut self) {
        if !self.touched.is_empty() {
            self.touched = OrdSet::new();
        }
    }
    fn writes(&self) -> u64 {
        self.writes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osis_base::memo::{Effects, Undoable};

    /// `m` put back to `old` as `Core::rollback_to` does: inside a stretch ended undone.
    fn undo<T>(stretch: Undoable, live: &mut T, old: T) {
        *live = old;
        stretch.end(true);
    }

    // spec: none (internal: notes/engine.md, Derived values). A map's feed gives each key added
    // since its last read, whatever wrote it: an insert, an entry made, an upsert, a rollback
    // putting back a removed key; a change of a key present gives nothing.
    #[test]
    fn a_maps_feed_gives_the_keys_added() {
        let mut m: JMap<u8, u8> = JMap::default();
        m.insert(1, 1);
        let mut f = m.feed();
        m.insert(1, 2);
        m.insert(2, 2);
        *m.entry_or(3, || 3) += 1;
        m.upsert(4, || 0, |v| *v = 4);
        assert_eq!(f.added(), [2, 3, 4]);
        m.commit();
        let s = Undoable::start();
        let mark = m.clone();
        m.remove(&2);
        undo(s, &mut m, mark);
        assert_eq!(f.added(), [2], "put back by the rollback");
        assert_eq!(m.get(&2), Some(&2));
        let s = Undoable::start();
        let mark = m.clone();
        m.insert(5, 5);
        undo(s, &mut m, mark);
        assert_eq!(f.added(), [5, 5], "added, then undone");
        assert!(!m.contains_key(&5));
    }

    // spec: none (internal: notes/engine.md, Derived values). A rollback puts back the stamps
    // with the values: a memo and a follower settled before the write hold again (nothing they
    // read moved); a follower that settled on the written value is due, and settles back.
    #[test]
    fn a_rollback_puts_back_what_read_it() {
        let mut m: JMap<u8, u8> = JMap::default();
        m.insert(1, 1);
        m.commit();
        let follower = || {
            let mut e: Effects<u8, Option<u8>> = Effects::new("test undone");
            e.want(1);
            e.due();
            e
        };
        let (mut before, mut during) = (follower(), follower());
        before.settle(&1, || m.get(&1).copied());
        during.settle(&1, || m.get(&1).copied());
        let memo: osis_base::memo::Memo<u8, Option<u8>> = osis_base::memo::Memo::new("test memo");
        assert_eq!(memo.get(&1, || m.get(&1).copied()), Some(1));
        let s = Undoable::start();
        let mark = m.clone();
        m.insert(1, 2);
        assert_eq!(during.due(), [1]);
        assert!(during.settle(&1, || m.get(&1).copied()).is_some(), "acted on the write");
        m.remove(&1);
        undo(s, &mut m, mark);
        osis_base::costs::take();
        assert_eq!(memo.get(&1, || m.get(&1).copied()), Some(1));
        let runs = osis_base::costs::take().iter().filter(|x| x.0 == "test memo").map(|x| x.2).sum::<u64>();
        assert_eq!(runs, 0, "held from before the write");
        assert_eq!(before.due(), Vec::<u8>::new(), "nothing it read moved");
        assert_eq!(during.due(), [1]);
        assert!(during.settle(&1, || m.get(&1).copied()).is_some(), "back to the value before");
    }

    // spec: none (internal: notes/engine.md, Atomic steps). What the running transaction changed
    // (the persisted index's input): each key with its value at the last commit, a key changed
    // and changed back included; a commit forgets them; a set map's elements with whether each
    // was in.
    #[test]
    fn what_a_transaction_changed() {
        let mut m: JMap<u8, u8> = JMap::default();
        m.insert(1, 1);
        m.insert(2, 2);
        m.commit();
        m.insert(1, 3);
        m.remove(&2);
        m.insert(3, 3);
        m.remove(&3);
        assert_eq!(m.before(), BTreeMap::from([(&1, Some(&1)), (&2, Some(&2)), (&3, None)]));
        m.commit();
        assert!(!m.changed());
        let mut s: JSetMap<u8, u8> = JSetMap::default();
        s.insert(1, 1);
        s.commit();
        s.insert(1, 2);
        s.remove(&1, &1);
        assert_eq!(s.was_in(), BTreeMap::from([((1, 1), true), ((1, 2), false)]));
        assert_eq!(s.get(&1).map(|x| x.iter().copied().collect::<Vec<_>>()), Some(vec![2]));
    }

    // spec: none (internal: notes/snapshot-reads-design.md, The engine's state). A flattened set
    // map and nested map read as a `BTreeMap` of sets and of maps written alike: per key (`get`,
    // `of`, `contains`, a member range), by key range (`range`, `run`) and whole (`iter`,
    // `keys_held`), with keys past one node's worth of entries so runs cross nodes.
    #[test]
    fn flattened_maps_read_as_maps_of_sets() {
        use std::collections::BTreeSet;
        use std::ops::Bound::{Excluded, Included, Unbounded};
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n) as u8
        };
        let mut s: JSetMap<u8, u8> = JSetMap::by_run(|k| u64::from(*k / 4));
        let mut n: JNested<u8, u8, u8> = JNested::default();
        let mut rs: BTreeMap<u8, BTreeSet<u8>> = BTreeMap::new();
        let mut rn: BTreeMap<u8, BTreeMap<u8, u8>> = BTreeMap::new();
        let bound = |b: u8, k: u8| match b {
            0 => Unbounded,
            1 => Included(k),
            _ => Excluded(k),
        };
        for _ in 0..3000 {
            let (k, t, v) = (next(12), next(40), next(255));
            if next(3) == 0 {
                let had = rs.get_mut(&k).is_some_and(|x| x.remove(&t));
                rs.retain(|_, x| !x.is_empty());
                assert_eq!(s.remove(&k, &t), had);
                let old = rn.get_mut(&k).and_then(|x| x.remove(&t));
                rn.retain(|_, x| !x.is_empty());
                assert_eq!(n.remove(&k, &t), old);
            } else {
                assert_eq!(s.insert(k, t), rs.entry(k).or_default().insert(t));
                assert_eq!(n.insert(k, t, v), rn.entry(k).or_default().insert(t, v));
            }
            let k = next(13);
            let want: Vec<u8> = rs.get(&k).into_iter().flatten().copied().collect();
            assert_eq!(s.get(&k).map(|m| m.iter().copied().collect::<Vec<_>>()), rs.contains_key(&k).then(|| want.clone()));
            assert_eq!(s.of(&k).iter().rev().copied().collect::<Vec<_>>(), want.iter().rev().copied().collect::<Vec<_>>());
            assert_eq!(s.contains(&k, &t), want.contains(&t));
            let (lo, hi) = (bound(next(3), next(40)), bound(next(3), next(40)));
            if !matches!((lo, hi), (Included(a) | Excluded(a), Included(b) | Excluded(b)) if a > b || (a == b && (matches!(lo, Excluded(_)) || matches!(hi, Excluded(_))))) {
                let got: Vec<u8> = s.of(&k).range((lo, hi)).copied().collect();
                assert_eq!(got, rs.get(&k).map(|x| x.range((lo, hi)).copied().collect::<Vec<_>>()).unwrap_or_default());
                let got: Vec<(u8, u8)> = n.get(&k).map(|m| m.range((lo, hi)).map(|(a, b)| (*a, *b)).collect()).unwrap_or_default();
                assert_eq!(got, rn.get(&k).map(|x| x.range((lo, hi)).map(|(a, b)| (*a, *b)).collect::<Vec<_>>()).unwrap_or_default());
            }
            let (lo, hi) = (bound(next(3), next(13)), bound(next(3), next(13)));
            if !matches!((lo, hi), (Included(a) | Excluded(a), Included(b) | Excluded(b)) if a > b || (a == b && (matches!(lo, Excluded(_)) || matches!(hi, Excluded(_))))) {
                let got: Vec<(u8, Vec<u8>)> = s.range((lo, hi)).map(|(k, m)| (*k, m.iter().copied().collect())).collect();
                assert_eq!(got, rs.range((lo, hi)).map(|(k, x)| (*k, x.iter().copied().collect())).collect::<Vec<_>>());
                let got: Vec<(u8, Vec<u8>)> = s.run(0, (lo, hi)).map(|(k, m)| (*k, m.iter().copied().collect())).collect();
                assert_eq!(got, rs.range((lo, hi)).map(|(k, x)| (*k, x.iter().copied().collect())).collect::<Vec<_>>());
                let got: Vec<(u8, Vec<(u8, u8)>)> = n.range((lo, hi)).map(|(k, m)| (*k, m.iter().map(|(a, b)| (*a, *b)).collect())).collect();
                assert_eq!(got, rn.range((lo, hi)).map(|(k, x)| (*k, x.iter().map(|(a, b)| (*a, *b)).collect())).collect::<Vec<_>>());
            }
        }
        assert_eq!(s.keys_held().copied().collect::<Vec<_>>(), rs.keys().copied().collect::<Vec<_>>());
        assert_eq!(n.iter().map(|(k, m)| (*k, m.len())).collect::<Vec<_>>(), rn.iter().map(|(k, m)| (*k, m.len())).collect::<Vec<_>>());
        assert!(s.entries().len() > 2 * 16, "runs cross nodes");
    }
}
