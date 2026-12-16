//! The engine's in-memory indexes as persistent collections (`imbl`): a clone costs a
//! pointer copy per collection, so a mark is a clone and a rollback puts the clone back
//! (`Core::rollback_to`), inside an `Undoable` stretch ended undone, which restores the stamps the
//! undone writes moved (`Stamps::restored`). Each change stamps what it moved (`memo::Stamps`); a
//! read is stamped too: `get` and `contains` read one key, `Deref` the whole collection, so a
//! `Memo` computing depends on what it read here. Each collection keeps what the running
//! transaction changed (since the last `commit`), which the persisted index is written from.

use crate::error::Result;
use osis_base::memo::Stamps;
use osis_store::Transaction;
use imbl::{OrdMap, OrdSet};
use std::borrow::Borrow;
use std::collections::BTreeMap;
use std::hash::Hash;
use std::ops::Deref;
pub use osis_base::flat::{Groups, Inner, Members, SetGroups};
use osis_base::flat::{NestMap, SetMap};

/// What an index does at the end of a transaction.
pub trait Indexed {
    /// Forgets what the running transaction changed (it committed).
    fn commit(&mut self);
    /// Names its stamps (`Effects` causes name an index by its field).
    fn name(&mut self, _name: &'static str) {}
    /// Its count of writes: equal at two points of its history, nothing was written between.
    fn writes(&self) -> u64;
    /// Writes the rows of what the running transaction changed, or of everything (`all`: after a
    /// rebuild); any index but a stored fact (`facts::Facts`) has none here.
    fn store(&self, _ix: &super::Indexes, _txn: &mut Transaction<'_>, _all: bool) -> Result<()> {
        Ok(())
    }
    /// Whether `store` has rows to write.
    fn unstored(&self) -> bool {
        false
    }
    /// Reads the rows back (an open or reload).
    fn load(&mut self, _txn: &mut Transaction<'_>) -> Result<()> {
        Ok(())
    }
    /// Its entries for the index check (`Core::same_index`), by name; a stored fact's are
    /// compared with the store's rows themselves (`checked`).
    fn tables<'a>(&'a self, _name: &'static str, _out: &mut Vec<(&'static str, &'a dyn Table)>) {}
    /// Panics unless the store's rows are these, each in its class.
    fn checked(&self, _ix: &super::Indexes, _txn: &mut Transaction<'_>) -> Result<()> {
        Ok(())
    }
}

/// One index as the index check compares it: typed (`Core::same_index`), shown entry by entry.
pub trait Table {
    fn same(&self, o: &dyn Table) -> bool;
    fn any(&self) -> &dyn std::any::Any;
    /// Each entry in key order as text: its key's `Debug`, and its value's (empty for a set).
    fn entries(&self) -> Vec<(String, String)>;
}

impl<K: std::fmt::Debug + Ord + 'static, V: std::fmt::Debug + PartialEq + 'static> Table for OrdMap<K, V> {
    fn same(&self, o: &dyn Table) -> bool {
        o.any().downcast_ref::<Self>().is_some_and(|o| self == o)
    }
    fn any(&self) -> &dyn std::any::Any {
        self
    }
    fn entries(&self) -> Vec<(String, String)> {
        self.iter().map(|(k, v)| (format!("{k:?}"), format!("{v:?}"))).collect()
    }
}

impl<T: std::fmt::Debug + Ord + 'static> Table for OrdSet<T> {
    fn same(&self, o: &dyn Table) -> bool {
        o.any().downcast_ref::<Self>().is_some_and(|o| self == o)
    }
    fn any(&self) -> &dyn std::any::Any {
        self
    }
    fn entries(&self) -> Vec<(String, String)> {
        self.iter().map(|t| (format!("{t:?}"), String::new())).collect()
    }
}

/// Index `M`, read by all and changed by its owner alone: `own` asks for `O`, a type only the
/// owner's module can make (a private field).
pub struct Sole<O, M> {
    map: M,
    owner: std::marker::PhantomData<fn(O)>,
}

impl<O, M> Sole<O, M> {
    pub fn over(map: M) -> Self {
        Sole { map, owner: std::marker::PhantomData }
    }
    pub fn own(&mut self, _: O) -> &mut M {
        &mut self.map
    }
}

impl<O, M: Default> Default for Sole<O, M> {
    fn default() -> Self {
        Sole::over(M::default())
    }
}
impl<O, M: Clone> Clone for Sole<O, M> {
    fn clone(&self) -> Self {
        Sole::over(self.map.clone())
    }
}
impl<O, M: std::fmt::Debug> std::fmt::Debug for Sole<O, M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.map.fmt(f)
    }
}
impl<O, M> Deref for Sole<O, M> {
    type Target = M;
    fn deref(&self) -> &M {
        &self.map
    }
}
impl<O, M: Indexed> Indexed for Sole<O, M> {
    fn commit(&mut self) {
        self.map.commit();
    }
    fn name(&mut self, name: &'static str) {
        self.map.name(name);
    }
    fn writes(&self) -> u64 {
        self.map.writes()
    }
    fn store(&self, ix: &super::Indexes, txn: &mut Transaction<'_>, all: bool) -> Result<()> {
        self.map.store(ix, txn, all)
    }
    fn unstored(&self) -> bool {
        self.map.unstored()
    }
    fn load(&mut self, txn: &mut Transaction<'_>) -> Result<()> {
        self.map.load(txn)
    }
    fn checked(&self, ix: &super::Indexes, txn: &mut Transaction<'_>) -> Result<()> {
        self.map.checked(ix, txn)
    }
    fn tables<'a>(&'a self, name: &'static str, out: &mut Vec<(&'static str, &'a dyn Table)>) {
        self.map.tables(name, out);
    }
}

/// No index.
impl Indexed for () {
    fn commit(&mut self) {}
    fn writes(&self) -> u64 {
        0
    }
}

/// Stamps of an index put back by value (`Stamps::restored`).
fn stamps<C>() -> Stamps {
    Stamps::of::<C>().restored()
}

/// A map, with each key the running transaction changed.
#[derive(Clone)]
pub struct JMap<K: Ord + Clone, V: Clone> {
    map: OrdMap<K, V>,
    /// The keys changed since the last committed transaction.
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
        JMap { map: OrdMap::new(), touched: OrdSet::new(), stamps: stamps::<Self>(), run: None, written: None, writes: 0 }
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
    /// What it holds, read by no memo.
    pub(super) fn unread(&self) -> &OrdMap<K, V> {
        &self.map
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
        let added = !self.map.contains_key(&k);
        self.stamps.wrote_added(&k, true, added);
        self.wrote_also(&k, added);
        self.map.insert(k, v)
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
    /// The value to change in place.
    pub fn get_mut(&mut self, k: &K) -> Option<&mut V> {
        if !self.map.contains_key(k) {
            return None;
        }
        self.stamps.wrote(k, true);
        self.wrote_also(k, false);
        self.map.get_mut(k)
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

impl<K: std::fmt::Debug + Ord + Clone + Hash + Send + Sync + 'static, V: Clone + std::fmt::Debug + PartialEq + 'static> Indexed for JMap<K, V> {
    fn tables<'a>(&'a self, name: &'static str, out: &mut Vec<(&'static str, &'a dyn Table)>) {
        out.push((name, &self.map));
    }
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
    /// What it holds, read by no memo.
    pub(super) fn unread(&self) -> &OrdSet<T> {
        &self.set
    }
    /// The items the running transaction changed.
    pub(super) fn logged(&self) -> Vec<T> {
        self.touched.iter().cloned().collect()
    }
    /// A reader's cursor over the items added from now on (`memo::Feed`), an undo restoring one
    /// included.
    pub fn feed(&self) -> osis_base::memo::Feed<T> {
        self.stamps.feed()
    }
    /// A reader's cursor over the items removed from now on (`memo::Removals`).
    pub fn removals(&self) -> osis_base::memo::Removals<T> {
        self.stamps.removals()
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
}

impl<T: std::fmt::Debug + Ord + Clone + Hash + Send + Sync + 'static> Indexed for JSet<T> {
    fn tables<'a>(&'a self, name: &'static str, out: &mut Vec<(&'static str, &'a dyn Table)>) {
        out.push((name, &self.set));
    }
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

/// One key's members of a `JSetMap`, owning a copy of the map (`JSetMap::copy_of`): held across
/// writes of the map, and unchanged by them.
#[derive(Clone)]
pub struct SetCopy<K: Ord + Clone, T: Ord + Clone> {
    set: SetMap<K, T>,
    k: K,
}

impl<K: Ord + Clone, T: Ord + Clone> SetCopy<K, T> {
    pub fn members(&self) -> Members<'_, K, T> {
        self.set.of(&self.k)
    }
}

/// A map of sets as one flattened set of `(key, member)` (`osis_base::flat::SetMap`), with each
/// entry the running transaction changed. A write copies one path, however many members its key
/// has (notes/committed-views.md, The engine's state).
#[derive(Clone)]
pub struct JSetMap<K: Ord + Clone, T: Ord + Clone> {
    set: SetMap<K, T>,
    /// The entries as the last committed transaction left them.
    base: SetMap<K, T>,
    /// The entries changed since.
    touched: OrdSet<(K, T)>,
    stamps: Stamps,
    /// Each key's run (`by_run`), as `JMap`'s.
    run: Option<fn(&K) -> u64>,
    writes: u64,
}

impl<K: Ord + Clone + Hash + Send + Sync + 'static, T: Ord + Clone + Send + Sync + 'static> Default for JSetMap<K, T> {
    fn default() -> Self {
        JSetMap { set: SetMap::default(), base: SetMap::default(), touched: OrdSet::new(), stamps: stamps::<Self>(), run: None, writes: 0 }
    }
}

impl<K: Ord + Clone + std::fmt::Debug, T: Ord + Clone + std::fmt::Debug> std::fmt::Debug for JSetMap<K, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.set.entries().keys()).finish()
    }
}

impl<K: Ord + Clone, T: Ord + Clone> JSetMap<K, T> {
    /// Each key with its members: a read of the whole map.
    pub fn iter(&self) -> SetGroups<'_, K, T> {
        self.stamps.read_all();
        self.set.iter()
    }
    /// The keys with members: a read of the whole map.
    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.iter().map(|(k, _)| k)
    }
    /// Each key in `r` with its members: a read of the whole map.
    pub fn range<R: std::ops::RangeBounds<K>>(&self, r: R) -> SetGroups<'_, K, T> {
        self.stamps.read_all();
        self.set.range(r)
    }
    /// Every (key, member), as a map to nothing: a read of the whole map.
    pub fn entries(&self) -> &OrdMap<(K, T), ()> {
        self.stamps.read_all();
        self.set.entries()
    }
    pub fn is_empty(&self) -> bool {
        self.stamps.read_all();
        self.set.is_empty()
    }
}

impl<K: Ord + Clone + Hash + Send + Sync + 'static, T: Ord + Clone + Send + Sync + 'static> JSetMap<K, T> {
    /// What it holds, read by no memo.
    pub(super) fn unread(&self) -> &SetMap<K, T> {
        &self.set
    }
    /// Whether `k`'s set holds `t`: a read of `k`'s set.
    pub fn contains(&self, k: &K, t: &T) -> bool {
        self.stamps.read(k);
        self.set.contains(k, t)
    }
    /// The members of `k`, if any (a read of that key: any change of its members moves it).
    pub fn get(&self, k: &K) -> Option<Members<'_, K, T>> {
        self.stamps.read(k);
        self.set.get(k)
    }
    /// The members of `k`, none or some (a read of that key, as `get`).
    pub fn of<'a>(&'a self, k: &'a K) -> Members<'a, K, T> {
        self.stamps.read(k);
        self.set.of(k)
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
        self.set.range(range)
    }
    /// Stamps `k`, a `Feed`'s key when it had no member before (`added`), its run, and the keys
    /// (`keys_held`) when it came or went; notes `(k, t)` changed.
    fn stamp(&mut self, k: &K, t: &T, added: bool) {
        let present = self.set.contains_key(k);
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
        self.set.keys()
    }
    /// A reader's cursor over the keys that gain a first member from now on (`memo::Feed`), an
    /// undo restoring one included.
    pub fn feed(&self) -> osis_base::memo::Feed<K> {
        self.stamps.feed()
    }
    /// A reader's cursor over the keys that lose their last member from now on (`memo::Removals`).
    pub fn removals(&self) -> osis_base::memo::Removals<K> {
        self.stamps.removals()
    }
    pub fn insert(&mut self, k: K, t: T) -> bool {
        if self.set.contains(&k, &t) {
            return false;
        }
        let added = !self.set.contains_key(&k);
        self.set.insert(k.clone(), t.clone());
        self.stamp(&k, &t, added);
        true
    }
    pub fn remove(&mut self, k: &K, t: &T) -> bool {
        if !self.set.remove(k, t) {
            return false;
        }
        self.stamp(k, t, false);
        true
    }
    /// Sets the members of `k` to `now`: inserts and removes only the members that differ.
    /// Whether any did.
    pub fn set(&mut self, k: &K, now: &std::collections::BTreeSet<T>) -> bool {
        let gone: Vec<T> = self.set.of(k).iter().filter(|t| !now.contains(t)).cloned().collect();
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
        self.touched.iter().map(|e| (e.clone(), self.base.contains(&e.0, &e.1))).collect()
    }
    /// The entries the running transaction changed.
    pub fn logged(&self) -> Vec<(K, T)> {
        self.touched.iter().cloned().collect()
    }
}

impl<K: std::fmt::Debug + Ord + Clone + Hash + Send + Sync + 'static, T: std::fmt::Debug + Ord + Clone + Send + Sync + 'static> Indexed for JSetMap<K, T> {
    fn tables<'a>(&'a self, name: &'static str, out: &mut Vec<(&'static str, &'a dyn Table)>) {
        out.push((name, self.entries()));
    }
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

/// A map of maps as one flattened map keyed by `(key, inner key)` (`osis_base::flat::NestMap`).
#[derive(Clone)]
pub struct JNested<K: Ord + Clone, K2: Ord + Clone, V: Clone> {
    map: NestMap<K, K2, V>,
    /// The entries the running transaction changed.
    touched: OrdSet<(K, K2)>,
    stamps: Stamps,
    writes: u64,
}

impl<K: Ord + Clone + Hash, K2: Ord + Clone, V: Clone> Default for JNested<K, K2, V> {
    fn default() -> Self {
        JNested { map: NestMap::default(), touched: OrdSet::new(), stamps: stamps::<Self>(), writes: 0 }
    }
}

impl<K: Ord + Clone + std::fmt::Debug, K2: Ord + Clone + std::fmt::Debug, V: Clone + std::fmt::Debug> std::fmt::Debug for JNested<K, K2, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.map.fmt(f)
    }
}

impl<K: Ord + Clone + Hash + Send + Sync + 'static, K2: Ord + Clone, V: Clone> JNested<K, K2, V> {
    /// What it holds, read by no memo.
    pub(super) fn unread(&self) -> &NestMap<K, K2, V> {
        &self.map
    }
    /// The entries of `k`, if any (a read of that key: any change of its entries moves it).
    pub fn get(&self, k: &K) -> Option<Inner<'_, K, K2, V>> {
        self.stamps.read(k);
        self.map.get(k)
    }
    /// Each key with its entries: a read of the whole map.
    pub fn iter(&self) -> Groups<'_, K, K2, V> {
        self.stamps.read_all();
        self.map.iter()
    }
    /// Each key in `r` with its entries: a read of the whole map.
    pub fn range<R: std::ops::RangeBounds<K>>(&self, r: R) -> Groups<'_, K, K2, V> {
        self.stamps.read_all();
        self.map.range(r)
    }
    /// Every entry by `(key, inner key)`: a read of the whole map.
    pub fn entries(&self) -> &OrdMap<(K, K2), V> {
        self.stamps.read_all();
        self.map.entries()
    }
    /// Stamps `k` after a change of its entry `k2`; `had`: it had entries before (a `Feed`'s key
    /// when it had none, a `Removals`' when it has none now).
    fn stamp(&mut self, k: &K, k2: &K2, had: bool) {
        if self.map.contains_key(k) {
            self.stamps.wrote_added(k, true, !had);
        } else {
            self.stamps.wrote_removed(k);
        }
        self.touched.insert((k.clone(), k2.clone()));
        self.writes += 1;
    }
    /// The keys the running transaction changed an entry of.
    pub fn logged(&self) -> Vec<K> {
        self.touched.iter().map(|e| e.0.clone()).collect::<OrdSet<K>>().into_iter().collect()
    }
    /// The entries the running transaction changed.
    pub(super) fn logged_entries(&self) -> Vec<(K, K2)> {
        self.touched.iter().cloned().collect()
    }
    /// The value of `(k, k2)` to change in place.
    pub fn get_mut(&mut self, k: &K, k2: &K2) -> Option<&mut V> {
        self.map.get2(k, k2)?;
        self.stamp(k, k2, true);
        self.map.get_mut(k, k2)
    }
    pub fn insert(&mut self, k: K, k2: K2, v: V) -> Option<V> {
        let had = self.map.contains_key(&k);
        let old = self.map.insert(k.clone(), k2.clone(), v);
        self.stamp(&k, &k2, had);
        old
    }
    pub fn remove(&mut self, k: &K, k2: &K2) -> Option<V> {
        let old = self.map.remove(k, k2)?;
        self.stamp(k, k2, true);
        Some(old)
    }
}

impl<K: Ord + Clone + Hash + Send + Sync + 'static, K2: Ord + Clone, V: Clone> JNested<K, K2, V> {
    /// A reader's cursor over the keys that gain a first entry from now on (`memo::Feed`), an
    /// undo restoring one included.
    pub fn feed(&self) -> osis_base::memo::Feed<K> {
        self.stamps.feed()
    }
    /// A reader's cursor over the keys that lose their last entry from now on (`memo::Removals`).
    pub fn removals(&self) -> osis_base::memo::Removals<K> {
        self.stamps.removals()
    }
}

impl<K: std::fmt::Debug + Ord + Clone + Hash + Send + Sync + 'static, K2: std::fmt::Debug + Ord + Clone + 'static, V: Clone + std::fmt::Debug + PartialEq + 'static> Indexed for JNested<K, K2, V> {
    fn tables<'a>(&'a self, name: &'static str, out: &mut Vec<(&'static str, &'a dyn Table)>) {
        out.push((name, self.entries()));
    }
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

    // notes/engine.md, Where state lives: an index with an owner keeps its rows as it would alone.
    // Fails if `Sole` leaves out a call with a default: its rows would never be stored, unseen.
    #[test]
    fn an_owned_index_keeps_its_rows() {
        #[derive(Default)]
        struct Rows;
        impl Indexed for Rows {
            fn commit(&mut self) {}
            fn writes(&self) -> u64 {
                0
            }
            fn store(&self, _: &super::super::Indexes, _: &mut Transaction<'_>, _: bool) -> Result<()> {
                Err(crate::error::Error::BadInput("stored"))
            }
            fn unstored(&self) -> bool {
                true
            }
            fn load(&mut self, _: &mut Transaction<'_>) -> Result<()> {
                Err(crate::error::Error::BadInput("loaded"))
            }
            fn checked(&self, _: &super::super::Indexes, _: &mut Transaction<'_>) -> Result<()> {
                Err(crate::error::Error::BadInput("checked"))
            }
        }
        let mut x: Sole<(), Rows> = Sole::default();
        let mut lp = crate::local_peer::LocalPeer::new(1, 1, osis_base::Time(1_000_000)).unwrap();
        lp.peers[0].engine.read(|tx| {
            let ix = super::super::Indexes::default();
            assert!(x.unstored() && x.store(&ix, &mut tx.txn, false).is_err() && x.load(&mut tx.txn).is_err() && x.checked(&ix, &mut tx.txn).is_err());
            Ok(())
        }).unwrap();
    }

    // notes/engine.md, Derived values. A map's feed gives each key added
    // since its last read, whatever wrote it: an insert, an upsert, a rollback
    // putting back a removed key; a change of a key present gives nothing.
    #[test]
    fn a_maps_feed_gives_the_keys_added() {
        let mut m: JMap<u8, u8> = JMap::default();
        m.insert(1, 1);
        let mut f = m.feed();
        m.insert(1, 2);
        m.insert(2, 2);
        m.upsert(4, || 0, |v| *v = 4);
        assert_eq!(f.added(), [2, 4]);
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

    // notes/engine.md, Derived values. A rollback puts back the stamps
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

    // notes/engine.md, Atomic steps. What the running transaction changed
    // (the persisted index's input): each key, a key changed and changed back included; a commit
    // forgets them; a set map's elements with whether each was in.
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
        assert_eq!(m.logged(), vec![1, 2, 3]);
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
}
