//! Journaled collections for the engine's in-memory indexes: every change records what it
//! replaced, so a failed transaction or step undoes exactly its own changes (O(changes)) instead
//! of restoring a copy of every index taken at its first change. Only the journaling methods
//! change the contents, and each change and undo stamps what it moved (`memo::Stamps`); a read
//! is stamped too: `get` and `contains` read one key, `Deref` the whole collection, so a `Memo`
//! computing depends on what it read here.

use osis_base::memo::Stamps;
use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;
use std::hash::Hash;
use std::ops::Deref;

/// What a journaled collection does at the end of a transaction, and at a step's start and
/// failure (`Tx::step`).
pub(crate) trait Journaled {
    /// A point in the journal.
    type Mark;
    /// Forgets the journal (the transaction committed).
    fn commit(&mut self);
    /// The journal's current point.
    fn mark(&mut self) -> Self::Mark;
    /// Undoes every change journaled after `m`, newest first.
    fn rollback_to(&mut self, m: Self::Mark);
    /// Names its stamps (`Effects` causes name an index by its field).
    fn name(&mut self, _name: &'static str) {}
    /// The contents, without journal or counters (tests: a rollback restores them).
    #[cfg(test)]
    fn contents(&self) -> String;
}

/// A map journaling each key's previous value, once per transaction or step (a rollback restores
/// the first: a value changed many times in one transaction, as a gone list growing by one
/// per expiry in a round, costs one copy, not one per change).
#[derive(Clone, Debug)]
pub struct JMap<K: Ord + Clone + Hash + Send + Sync + 'static, V: Clone> {
    map: BTreeMap<K, V>,
    stamps: Stamps,
    /// Each key's value before its first change since a mark, and whether a change since came or
    /// went (stamped the keys, `keys_held`: so does its undo).
    log: Vec<(K, Option<V>, bool)>,
    /// The keys `log` holds since the last mark, each with its entry's place.
    seen: BTreeMap<K, usize>,
    /// Each key's run (`by_run`): a write stamps its run too, read by `run`.
    run: Option<fn(&K) -> u64>,
    /// The keys committed transactions changed since `take_written` (`noting_writes`).
    written: Option<BTreeSet<K>>,
}

/// A `JSetMap`'s key set as its stamps name it (`JSetMap::keys_held`).
#[derive(Hash)]
struct Keys;

/// A run of a `JMap`'s keys as its stamps name it (`JMap::by_run`).
#[derive(Hash)]
struct Run(u64);

impl<K: Ord + Clone + Hash + Send + Sync + 'static, V: Clone> Default for JMap<K, V> {
    fn default() -> Self {
        JMap { map: BTreeMap::new(), stamps: Stamps::of::<Self>().undoable(), log: Vec::new(), seen: BTreeMap::new(), run: None, written: None }
    }
}

impl<K: Ord + Clone + Hash + Send + Sync + 'static, V: Clone> Deref for JMap<K, V> {
    type Target = BTreeMap<K, V>;
    fn deref(&self) -> &BTreeMap<K, V> {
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
        JMap { written: Some(BTreeSet::new()), ..JMap::default() }
    }
    /// The keys committed transactions changed since the last call (`noting_writes`).
    pub fn take_written(&mut self) -> BTreeSet<K> {
        self.written.as_mut().map(std::mem::take).unwrap_or_default()
    }
    /// The entries in `range`, all of run `r` (`by_run`): a read of that run alone.
    pub fn run<R: std::ops::RangeBounds<K>>(&self, r: u64, range: R) -> std::collections::btree_map::Range<'_, K, V> {
        debug_assert!(self.run.is_some(), "a run read of a map without runs");
        self.stamps.read(&Run(r));
        self.map.range(range)
    }
    /// The keys, read as such (`JSetMap::keys_held`): moved when a key comes or goes, not when
    /// a value changes.
    pub fn keys_held(&self) -> std::collections::btree_map::Keys<'_, K, V> {
        self.stamps.read(&Keys);
        self.map.keys()
    }
    /// Stamps what a write of `k` moves beside `k`: its run, if the map has runs, and the keys
    /// when `k` came or went (`came_or_went`), noted in `k`'s journal entry.
    fn wrote_also(&mut self, k: &K, came_or_went: bool) {
        if let Some(f) = self.run {
            self.stamps.wrote(&Run(f(k)), true);
        }
        if came_or_went {
            self.stamps.wrote(&Keys, true);
            if let Some(e) = self.seen.get(k).and_then(|i| self.log.get_mut(*i)) {
                e.2 = true;
            }
        }
    }
    /// Journals `k`'s value before this transaction's first change of it.
    fn note(&mut self, k: &K, old: impl FnOnce(&BTreeMap<K, V>) -> Option<V>) {
        if !self.seen.contains_key(k) {
            self.seen.insert(k.clone(), self.log.len());
            self.log.push((k.clone(), old(&self.map), false));
        }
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
    /// Journals and stamps a write setting `k`, present or not.
    fn will_set(&mut self, k: &K) {
        self.note(k, |m| m.get(k).cloned());
        let added = !self.map.contains_key(k);
        self.stamps.wrote_added(k, true, added);
        self.wrote_also(k, added);
    }
    pub fn remove(&mut self, k: &K) -> Option<V> {
        if self.map.contains_key(k) {
            self.note(k, |m| m.get(k).cloned());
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
        let mut out = BTreeMap::new();
        for (k, v, _) in &self.log {
            out.entry(k).or_insert(v.as_ref());
        }
        out
    }
    /// The value to change in place (its previous value journaled).
    pub fn get_mut(&mut self, k: &K) -> Option<&mut V> {
        if !self.map.contains_key(k) {
            return None;
        }
        self.note(k, |m| m.get(k).cloned());
        self.stamps.wrote(k, true);
        self.wrote_also(k, false);
        self.map.get_mut(k)
    }
    /// The value of `k`, inserted from `default` if absent, to change in place.
    pub fn entry_or(&mut self, k: K, default: impl FnOnce() -> V) -> &mut V {
        self.will_set(&k);
        self.map.entry(k).or_insert_with(default)
    }
    /// Changes the value of `k` (from `default` if absent) by `f`, journaled only if it changed.
    pub fn upsert(&mut self, k: K, default: impl FnOnce() -> V, f: impl FnOnce(&mut V))
    where
        V: PartialEq,
    {
        let old = self.map.get(&k).cloned();
        let mut v = old.clone().unwrap_or_else(default);
        f(&mut v);
        if old.as_ref() != Some(&v) {
            let added = old.is_none();
            self.note(&k, |_| old);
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
        !self.log.is_empty()
    }
    /// The journal's length (a mark is one).
    pub fn journaled(&self) -> usize {
        self.log.len()
    }
    /// The keys the running transaction changed.
    pub fn logged(&self) -> Vec<K> {
        let s: std::collections::BTreeSet<&K> = self.log.iter().map(|(k, ..)| k).collect();
        s.into_iter().cloned().collect()
    }
}

impl<K: Ord + Clone + Hash + Send + Sync + 'static + Debug, V: Clone + Debug> Journaled for JMap<K, V> {
    #[cfg(test)]
    fn contents(&self) -> String {
        format!("{:?}", self.map)
    }
    type Mark = usize;
    fn name(&mut self, name: &'static str) {
        self.stamps.rename(name);
    }
    fn commit(&mut self) {
        if let Some(w) = &mut self.written {
            w.extend(self.log.iter().map(|(k, ..)| k.clone()));
        }
        self.log.clear();
        self.seen.clear();
    }
    // a key changed after the mark is journaled again: its entry restores the value at the mark
    fn mark(&mut self) -> usize {
        if !self.seen.is_empty() {
            self.seen.clear();
        }
        self.log.len()
    }
    fn rollback_to(&mut self, m: usize) {
        // nothing journaled since the mark (a read): no undo stretch to open
        if self.log.len() <= m {
            return;
        }
        osis_base::memo::undoing(|| {
            self.seen.clear();
            while self.log.len() > m {
                let Some((k, old, came_or_went)) = self.log.pop() else { break };
                self.stamps.wrote_added(&k, old.is_some(), !self.map.contains_key(&k));
                self.wrote_also(&k, came_or_went);
                match old {
                    Some(v) => self.map.insert(k, v),
                    None => self.map.remove(&k),
                };
            }
        })
    }
}

/// A set journaling each change.
#[derive(Clone, Debug)]
pub struct JSet<T: Ord + Clone + Hash> {
    set: BTreeSet<T>,
    stamps: Stamps,
    log: Vec<(T, bool)>,
}

impl<T: Ord + Clone + Hash> Default for JSet<T> {
    fn default() -> Self {
        JSet { set: BTreeSet::new(), stamps: Stamps::of::<Self>().undoable(), log: Vec::new() }
    }
}

impl<T: Ord + Clone + Hash> Deref for JSet<T> {
    type Target = BTreeSet<T>;
    fn deref(&self) -> &BTreeSet<T> {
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
        let new = self.set.insert(t.clone());
        if new {
            self.stamps.wrote_added(&t, true, true);
            self.log.push((t, false));
        }
        new
    }
    pub fn remove(&mut self, t: &T) -> bool {
        let was = self.set.remove(t);
        if was {
            self.stamps.wrote(t, false);
            self.log.push((t.clone(), true));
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
        let s: BTreeSet<&T> = self.log.iter().map(|(t, _)| t).collect();
        s.into_iter().cloned().collect()
    }
}

impl<T: Ord + Clone + Hash + Debug + Send + Sync + 'static> Journaled for JSet<T> {
    #[cfg(test)]
    fn contents(&self) -> String {
        format!("{:?}", self.set)
    }
    type Mark = usize;
    fn name(&mut self, name: &'static str) {
        self.stamps.rename(name);
    }
    fn commit(&mut self) {
        self.log.clear();
    }
    fn mark(&mut self) -> usize {
        self.log.len()
    }
    fn rollback_to(&mut self, m: usize) {
        // nothing journaled since the mark (a read): no undo stretch to open
        if self.log.len() <= m {
            return;
        }
        osis_base::memo::undoing(|| {
            while self.log.len() > m {
                let Some((t, was)) = self.log.pop() else { break };
                self.stamps.wrote_added(&t, was, was);
                if was {
                    self.set.insert(t);
                } else {
                    self.set.remove(&t);
                }
            }
        })
    }
}

/// A map of sets journaling each element change (an emptied set is removed).
#[derive(Clone, Debug)]
pub struct JSetMap<K: Ord + Clone + Hash, T: Ord + Clone> {
    map: BTreeMap<K, BTreeSet<T>>,
    stamps: Stamps,
    log: Vec<(K, T, bool)>,
    /// Each key's run (`by_run`), as `JMap`'s.
    run: Option<fn(&K) -> u64>,
    /// Each element's own stamps, written by a map made `by_element` (`elem_write`): its (key,
    /// element) pair as it comes or goes, which `contains` reads and `element_feed` follows.
    elems: Stamps,
    elem_write: Option<ElemWrite<K, T>>,
}

/// How a `by_element` map stamps an element (`JSetMap::elems`).
type ElemWrite<K, T> = fn(&Stamps, &K, &T, bool);

impl<K: Ord + Clone + Hash, T: Ord + Clone> Default for JSetMap<K, T> {
    fn default() -> Self {
        JSetMap { map: BTreeMap::new(), stamps: Stamps::of::<Self>().undoable(), log: Vec::new(), run: None, elems: Stamps::of::<Self>().undoable(), elem_write: None }
    }
}

impl<K: Ord + Clone + Hash + Send + Sync + 'static, T: Ord + Clone + Hash + Send + Sync + 'static> JSetMap<K, T> {
    /// A map whose elements are each readable alone (`contains`) and followed as they come
    /// (`element_feed`): a reader of one element moves with that element alone, not with its set.
    pub fn by_element() -> Self {
        fn wrote<K: Clone + Hash + Send + Sync + 'static, T: Clone + Hash + Send + Sync + 'static>(s: &Stamps, k: &K, t: &T, present: bool) {
            s.wrote_added(&(k.clone(), t.clone()), present, present);
        }
        JSetMap { elem_write: Some(wrote::<K, T>), ..JSetMap::default() }
    }
    /// Whether `k`'s set holds `t`: a read of that element alone (`by_element`).
    pub fn contains(&self, k: &K, t: &T) -> bool {
        match self.elem_write {
            Some(_) => self.elems.read(&(k.clone(), t.clone())),
            None => self.stamps.read(k),
        }
        self.map.get(k).is_some_and(|s| s.contains(t))
    }
    /// A reader's cursor over the (key, element) pairs added from now on, an undo restoring one
    /// included: of a `by_element` map (another adds none).
    pub fn element_feed(&self) -> osis_base::memo::Feed<(K, T)> {
        self.elems.feed()
    }
}

impl<K: Ord + Clone + Hash, T: Ord + Clone> Deref for JSetMap<K, T> {
    type Target = BTreeMap<K, BTreeSet<T>>;
    fn deref(&self) -> &BTreeMap<K, BTreeSet<T>> {
        self.stamps.read_all();
        &self.map
    }
}

impl<K: Ord + Clone + Hash + Send + Sync + 'static, T: Ord + Clone> JSetMap<K, T> {
    fn raw_insert(map: &mut BTreeMap<K, BTreeSet<T>>, k: K, t: T) -> bool {
        map.entry(k).or_default().insert(t)
    }
    fn raw_remove(map: &mut BTreeMap<K, BTreeSet<T>>, k: &K, t: &T) -> bool {
        let Some(s) = map.get_mut(k) else { return false };
        let was = s.remove(t);
        if s.is_empty() {
            map.remove(k);
        }
        was
    }
    /// The set of `k` (a read of that key: any change of its set moves it).
    pub fn get<Q: Ord + Hash + ?Sized>(&self, k: &Q) -> Option<&BTreeSet<T>>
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
    pub fn run<R: std::ops::RangeBounds<K>>(&self, r: u64, range: R) -> std::collections::btree_map::Range<'_, K, BTreeSet<T>> {
        debug_assert!(self.run.is_some(), "a run read of a map without runs");
        self.stamps.read(&Run(r));
        self.map.range(range)
    }
    /// Stamps `k`, a `Feed`'s key when its set was empty before (`added`), its run, and the
    /// keys (`keys_held`) when it came or went.
    fn stamp(&mut self, k: &K, t: &T, added: bool) {
        if let Some(wrote) = self.elem_write {
            wrote(&self.elems, k, t, self.map.get(k).is_some_and(|x| x.contains(t)));
        }
        let present = self.map.contains_key(k);
        self.stamps.wrote_added(k, present, added);
        if let Some(f) = self.run {
            self.stamps.wrote(&Run(f(k)), true);
        }
        if added || !present {
            self.stamps.wrote(&Keys, true);
        }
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
        let new = Self::raw_insert(&mut self.map, k.clone(), t.clone());
        if new {
            self.stamp(&k, &t, added);
            self.log.push((k, t, false));
        }
        new
    }
    pub fn remove(&mut self, k: &K, t: &T) -> bool {
        let was = Self::raw_remove(&mut self.map, k, t);
        if was {
            self.stamp(k, t, false);
            self.log.push((k.clone(), t.clone(), true));
        }
        was
    }
    /// Each element the running transaction changed, and whether it was in when it began.
    pub fn was_in(&self) -> BTreeMap<(K, T), bool> {
        let mut out = BTreeMap::new();
        for (k, t, was) in &self.log {
            out.entry((k.clone(), t.clone())).or_insert(*was);
        }
        out
    }

    /// The elements the running transaction changed.
    pub fn logged(&self) -> Vec<(K, T)> {
        let s: BTreeSet<(&K, &T)> = self.log.iter().map(|(k, t, _)| (k, t)).collect();
        s.into_iter().map(|(k, t)| (k.clone(), t.clone())).collect()
    }
}

impl<K: Ord + Clone + Hash + Debug + Send + Sync + 'static, T: Ord + Clone + Debug> Journaled for JSetMap<K, T> {
    #[cfg(test)]
    fn contents(&self) -> String {
        format!("{:?}", self.map)
    }
    type Mark = usize;
    fn name(&mut self, name: &'static str) {
        self.stamps.rename(name);
        self.elems.rename(name);
    }
    fn commit(&mut self) {
        self.log.clear();
    }
    fn mark(&mut self) -> usize {
        self.log.len()
    }
    fn rollback_to(&mut self, m: usize) {
        // nothing journaled since the mark (a read): no undo stretch to open
        if self.log.len() <= m {
            return;
        }
        osis_base::memo::undoing(|| {
            while self.log.len() > m {
                let Some((k, t, was)) = self.log.pop() else { break };
                let added = !self.map.contains_key(&k);
                if was {
                    Self::raw_insert(&mut self.map, k.clone(), t.clone());
                } else {
                    Self::raw_remove(&mut self.map, &k, &t);
                }
                self.stamp(&k, &t, added);
            }
        })
    }
}

/// A map of maps journaling each inner entry's previous value (an emptied inner map is removed).
#[derive(Clone, Debug)]
pub struct JNested<K: Ord + Clone + Hash, K2: Ord + Clone, V: Clone> {
    map: BTreeMap<K, BTreeMap<K2, V>>,
    stamps: Stamps,
    log: Vec<(K, K2, Option<V>)>,
}

impl<K: Ord + Clone + Hash, K2: Ord + Clone, V: Clone> Default for JNested<K, K2, V> {
    fn default() -> Self {
        JNested { map: BTreeMap::new(), stamps: Stamps::of::<Self>().undoable(), log: Vec::new() }
    }
}

impl<K: Ord + Clone + Hash, K2: Ord + Clone, V: Clone> Deref for JNested<K, K2, V> {
    type Target = BTreeMap<K, BTreeMap<K2, V>>;
    fn deref(&self) -> &BTreeMap<K, BTreeMap<K2, V>> {
        self.stamps.read_all();
        &self.map
    }
}

impl<K: Ord + Clone + Hash, K2: Ord + Clone, V: Clone> JNested<K, K2, V> {
    fn put(map: &mut BTreeMap<K, BTreeMap<K2, V>>, k: K, k2: K2, v: Option<V>) -> Option<V> {
        match v {
            Some(v) => map.entry(k).or_default().insert(k2, v),
            None => {
                let inner = map.get_mut(&k)?;
                let old = inner.remove(&k2);
                if inner.is_empty() {
                    map.remove(&k);
                }
                old
            }
        }
    }
    /// The inner map of `k` (a read of that key: any change of its entries moves it).
    pub fn get<Q: Ord + Hash + ?Sized>(&self, k: &Q) -> Option<&BTreeMap<K2, V>>
    where
        K: Borrow<Q>,
    {
        self.stamps.read(k);
        self.map.get(k)
    }
    fn stamp(&mut self, k: &K) {
        self.stamps.wrote(k, self.map.contains_key(k));
    }
    pub fn insert(&mut self, k: K, k2: K2, v: V) -> Option<V> {
        let old = Self::put(&mut self.map, k.clone(), k2.clone(), Some(v));
        self.stamp(&k);
        self.log.push((k, k2, old.clone()));
        old
    }
    pub fn remove(&mut self, k: &K, k2: &K2) -> Option<V> {
        let old = Self::put(&mut self.map, k.clone(), k2.clone(), None);
        if old.is_some() {
            self.stamp(k);
            self.log.push((k.clone(), k2.clone(), old.clone()));
        }
        old
    }
}

impl<K: Ord + Clone + Hash + Debug, K2: Ord + Clone + Debug, V: Clone + Debug> Journaled for JNested<K, K2, V> {
    #[cfg(test)]
    fn contents(&self) -> String {
        format!("{:?}", self.map)
    }
    type Mark = usize;
    fn name(&mut self, name: &'static str) {
        self.stamps.rename(name);
    }
    fn commit(&mut self) {
        self.log.clear();
    }
    fn mark(&mut self) -> usize {
        self.log.len()
    }
    fn rollback_to(&mut self, m: usize) {
        // nothing journaled since the mark (a read): no undo stretch to open
        if self.log.len() <= m {
            return;
        }
        osis_base::memo::undoing(|| {
            while self.log.len() > m {
                let Some((k, k2, old)) = self.log.pop() else { break };
                Self::put(&mut self.map, k.clone(), k2, old);
                self.stamp(&k);
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec/commits.md §4 (applies in one storage transaction): undoing the journal restores the
    // indexes as they were before the transaction, whatever mix of changes it made.
    #[test]
    fn rollback_restores_spec_commits_4() {
        let mut m: JMap<u8, Vec<u8>> = JMap::default();
        m.insert(1, vec![1]);
        m.commit();
        m.insert(2, vec![2]);
        m.get_mut(&1).unwrap().push(9);
        m.entry_or_default(3).push(3);
        m.remove(&1);
        m.retain(|k, _| *k != 2);
        m.rollback_to(0);
        assert_eq!(*m, BTreeMap::from([(1, vec![1])]));
        // each key journaled once per transaction: set, removed, set again, either way
        m.insert(4, vec![4]);
        m.remove(&4);
        m.insert(4, vec![5]);
        m.remove(&1);
        m.insert(1, vec![7]);
        m.get_mut(&1).unwrap().push(8);
        m.rollback_to(0);
        assert_eq!(*m, BTreeMap::from([(1, vec![1])]));
        // a rollback forgets what it journaled: the next transaction journals afresh
        m.insert(1, vec![2]);
        m.commit();
        m.insert(1, vec![3]);
        m.rollback_to(0);
        assert_eq!(*m, BTreeMap::from([(1, vec![2])]));
        let mut s: JSetMap<u8, u8> = JSetMap::default();
        s.insert(1, 1);
        s.commit();
        s.insert(1, 2);
        s.remove(&1, &1);
        s.insert(2, 2);
        s.rollback_to(0);
        assert_eq!(*s, BTreeMap::from([(1, BTreeSet::from([1]))]));
        let mut n: JNested<u8, u8, u8> = JNested::default();
        n.insert(1, 1, 1);
        n.commit();
        n.insert(1, 1, 2);
        n.insert(2, 1, 1);
        n.rollback_to(0);
        assert_eq!(*n, BTreeMap::from([(1, BTreeMap::from([(1, 1)]))]));
        let mut t: JSet<u8> = JSet::default();
        t.insert(1);
        t.commit();
        t.remove(&1);
        t.insert(2);
        t.rollback_to(0);
        assert_eq!(*t, BTreeSet::from([1]));
    }

    // spec: none (internal: notes/engine.md, Derived values). A map's feed gives each key added
    // since its last read, whatever wrote it: an insert, an entry made, an upsert, an undo
    // restoring a removed key; a change of a key present gives nothing.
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
        let mark = m.mark();
        m.remove(&2);
        m.rollback_to(mark);
        assert_eq!(f.added(), [2], "restored by the undo");
        m.insert(5, 5);
        m.rollback_to(mark);
        assert_eq!(f.added(), [5], "added, then undone");
    }

    // spec: none (internal: notes/engine.md, Derived values). A write undone moves what read it
    // twice: a value followed is due after either, and settles to the value acted on once the
    // undo has run, so its owner acts on nothing.
    #[test]
    fn an_undone_write_settles_to_the_value_acted_on() {
        let mut m: JMap<u8, u8> = JMap::default();
        m.insert(1, 1);
        m.commit();
        let mut e: osis_base::memo::Effects<u8, Option<u8>> = osis_base::memo::Effects::new("test undone");
        e.want(1);
        e.due();
        e.settle(&1, || m.get(&1).copied());
        let mark = m.mark();
        m.insert(1, 2);
        m.remove(&1);
        m.rollback_to(mark);
        assert_eq!(e.due(), [1]);
        assert_eq!(e.settle(&1, || m.get(&1).copied()), None, "back to the value acted on");
        assert_eq!(e.due(), Vec::<u8>::new());
    }

    // spec: none (internal: notes/engine.md, Atomic steps). A rollback to a mark (a failed step, `Tx::step`) restores the contents at the mark: what
    // changed before it stays, also for a key changed both before and after it; a rollback to
    // the transaction's start still restores the first value.
    #[test]
    fn rollback_to_mark_keeps_earlier_changes() {
        let mut m: JMap<u8, u8> = JMap::default();
        m.insert(1, 1);
        m.commit();
        m.insert(1, 2);
        m.insert(2, 2);
        let mark = m.mark();
        m.insert(1, 3);
        m.remove(&2);
        m.insert(3, 3);
        m.rollback_to(mark);
        assert_eq!(*m, BTreeMap::from([(1, 2), (2, 2)]));
        m.insert(1, 4);
        m.rollback_to(0);
        assert_eq!(*m, BTreeMap::from([(1, 1)]));
        let mut s: JSetMap<u8, u8> = JSetMap::default();
        s.insert(1, 1);
        let mark = s.mark();
        s.remove(&1, &1);
        s.insert(2, 2);
        s.rollback_to(mark);
        assert_eq!(*s, BTreeMap::from([(1, BTreeSet::from([1]))]));
        let mut t: JSet<u8> = JSet::default();
        t.insert(1);
        let mark = t.mark();
        t.insert(2);
        t.rollback_to(mark);
        assert_eq!(*t, BTreeSet::from([1]));
    }
}
