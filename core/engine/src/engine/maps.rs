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
use std::ops::Deref;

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

/// A map of sets (an emptied set is removed), with each element the running transaction changed.
#[derive(Clone)]
pub struct JSetMap<K: Ord + Clone, T: Ord + Clone> {
    map: OrdMap<K, OrdSet<T>>,
    /// The map as the last committed transaction left it.
    base: OrdMap<K, OrdSet<T>>,
    /// The elements changed since.
    touched: OrdSet<(K, T)>,
    stamps: Stamps,
    /// Each key's run (`by_run`), as `JMap`'s.
    run: Option<fn(&K) -> u64>,
    writes: u64,
}

impl<K: Ord + Clone + Hash + Send + Sync + 'static, T: Ord + Clone + Send + Sync + 'static> Default for JSetMap<K, T> {
    fn default() -> Self {
        JSetMap { map: OrdMap::new(), base: OrdMap::new(), touched: OrdSet::new(), stamps: stamps::<Self>(), run: None, writes: 0 }
    }
}

impl<K: Ord + Clone + std::fmt::Debug, T: Ord + Clone + std::fmt::Debug> std::fmt::Debug for JSetMap<K, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.map.fmt(f)
    }
}

impl<K: Ord + Clone, T: Ord + Clone> Deref for JSetMap<K, T> {
    type Target = OrdMap<K, OrdSet<T>>;
    fn deref(&self) -> &OrdMap<K, OrdSet<T>> {
        self.stamps.read_all();
        &self.map
    }
}

impl<K: Ord + Clone + Hash + Send + Sync + 'static, T: Ord + Clone + Send + Sync + 'static> JSetMap<K, T> {
    /// Whether `k`'s set holds `t`: a read of `k`'s set.
    pub fn contains(&self, k: &K, t: &T) -> bool {
        self.stamps.read(k);
        self.map.get(k).is_some_and(|s| s.contains(t))
    }
    /// The set of `k` (a read of that key: any change of its set moves it).
    pub fn get<Q: Ord + Hash + ?Sized>(&self, k: &Q) -> Option<&OrdSet<T>>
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
    /// A map whose keys fall in runs, each readable alone (`JMap::by_run`).
    pub fn by_run(run: fn(&K) -> u64) -> Self {
        JSetMap { run: Some(run), ..JSetMap::default() }
    }
    /// The entries in `range`, all of run `r` (`by_run`): a read of that run alone.
    pub fn run<R: std::ops::RangeBounds<K>>(&self, r: u64, range: R) -> impl DoubleEndedIterator<Item = (&K, &OrdSet<T>)> + '_ {
        debug_assert!(self.run.is_some(), "a run read of a map without runs");
        self.stamps.read(&Run(r));
        self.map.range(range)
    }
    /// Stamps `k`, a `Feed`'s key when its set was empty before (`added`), its run, and the
    /// keys (`keys_held`) when it came or went; notes `(k, t)` changed.
    fn stamp(&mut self, k: &K, t: &T, added: bool) {
        let present = self.map.contains_key(k);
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
    /// The keys with a set, read as such: moved when a key comes or goes, not when a set
    /// changes.
    pub fn keys_held(&self) -> impl Iterator<Item = &K> {
        self.stamps.read(&Keys);
        self.map.keys()
    }
    /// A reader's cursor over the keys whose set becomes non-empty from now on (`memo::Feed`),
    /// an undo restoring one included.
    pub fn feed(&self) -> osis_base::memo::Feed<K> {
        self.stamps.feed()
    }
    pub fn insert(&mut self, k: K, t: T) -> bool {
        let added = !self.map.contains_key(&k);
        if !added && self.map.get(&k).is_some_and(|s| s.contains(&t)) {
            return false;
        }
        self.map.entry(k.clone()).or_default().insert(t.clone());
        self.stamp(&k, &t, added);
        true
    }
    pub fn remove(&mut self, k: &K, t: &T) -> bool {
        if !self.map.get(k).is_some_and(|s| s.contains(t)) {
            return false;
        }
        let Some(s) = self.map.get_mut(k) else { return false };
        s.remove(t);
        if s.is_empty() {
            self.map.remove(k);
        }
        self.stamp(k, t, false);
        true
    }
    /// Each element the running transaction changed, and whether it was in when it began.
    pub fn was_in(&self) -> BTreeMap<(K, T), bool> {
        self.touched.iter().map(|(k, t)| ((k.clone(), t.clone()), self.base.get(k).is_some_and(|s| s.contains(t)))).collect()
    }
    /// The elements the running transaction changed.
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
            self.base = self.map.clone();
        }
    }
    fn writes(&self) -> u64 {
        self.writes
    }
}

/// A map of maps (an emptied inner map is removed).
#[derive(Clone)]
pub struct JNested<K: Ord + Clone, K2: Ord + Clone, V: Clone> {
    map: OrdMap<K, OrdMap<K2, V>>,
    stamps: Stamps,
    writes: u64,
}

impl<K: Ord + Clone + Hash, K2: Ord + Clone, V: Clone> Default for JNested<K, K2, V> {
    fn default() -> Self {
        JNested { map: OrdMap::new(), stamps: stamps::<Self>(), writes: 0 }
    }
}

impl<K: Ord + Clone + std::fmt::Debug, K2: Ord + Clone + std::fmt::Debug, V: Clone + std::fmt::Debug> std::fmt::Debug for JNested<K, K2, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.map.fmt(f)
    }
}

impl<K: Ord + Clone, K2: Ord + Clone, V: Clone> Deref for JNested<K, K2, V> {
    type Target = OrdMap<K, OrdMap<K2, V>>;
    fn deref(&self) -> &OrdMap<K, OrdMap<K2, V>> {
        self.stamps.read_all();
        &self.map
    }
}

impl<K: Ord + Clone + Hash, K2: Ord + Clone, V: Clone> JNested<K, K2, V> {
    /// The inner map of `k` (a read of that key: any change of its entries moves it).
    pub fn get<Q: Ord + Hash + ?Sized>(&self, k: &Q) -> Option<&OrdMap<K2, V>>
    where
        K: Borrow<Q>,
    {
        self.stamps.read(k);
        self.map.get(k)
    }
    fn stamp(&mut self, k: &K) {
        self.stamps.wrote(k, self.map.contains_key(k));
        self.writes += 1;
    }
    pub fn insert(&mut self, k: K, k2: K2, v: V) -> Option<V> {
        let old = self.map.entry(k.clone()).or_default().insert(k2, v);
        self.stamp(&k);
        old
    }
    pub fn remove(&mut self, k: &K, k2: &K2) -> Option<V> {
        let inner = self.map.get(k)?;
        if !inner.contains_key(k2) {
            return None;
        }
        let inner = self.map.get_mut(k)?;
        let old = inner.remove(k2);
        if inner.is_empty() {
            self.map.remove(k);
        }
        self.stamp(k);
        old
    }
}

impl<K: Ord + Clone + Hash, K2: Ord + Clone, V: Clone> Indexed for JNested<K, K2, V> {
    fn name(&mut self, name: &'static str) {
        self.stamps.rename(name);
    }
    fn commit(&mut self) {}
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
}
