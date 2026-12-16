//! Stored facts: what the node keeps beside its commits, each declared once by the module that
//! owns it (`Fact`) and held as a field of `Indexes` (`Facts`). The owner alone changes it, in
//! memory; the rows follow: each transaction's end writes what it changed of every fact
//! (`Indexed::store`, as the persisted index is written), an open reads them back, a rollback
//! undoes the memory before any row was written. So no row is written by hand, and a row and
//! its copy in memory cannot differ.
//!
//! A row's class (the memory overlay or the durable store, notes/local-store.md) is its
//! owner's: a memory commit's and an ephemeral aspect's rows are memory, whichever transaction
//! writes them (`Owner`). `Facts::checked` compares every row and its class with memory, and
//! `check_records` the class of the records below (`Engine::check_index`).
//!
//! Not here: the rows of keys and roles (`records`), which
//! issues/keys-permissions-rethink.md replaces and which their modules still write by hand, and
//! records no copy of which is held in memory (commit records, leftovers, purge requests).

use super::Indexes;
use super::maps::{Indexed, JMap, JNested, JSet, JSetMap};
use super::rec::{Rec, dec, enc};
use super::records::{self, Rd};
use crate::error::Result;
use osis_base::{Ak, BlobId, CommitId, Tid, Ts};
use osis_store::{Shred, Transaction};
use std::collections::BTreeSet;
use std::fmt::Debug;
use std::hash::Hash;

/// A stored fact, declared by its owner: a type only the owner's module can make (a private
/// field), which `Facts`' writes ask for.
pub trait Fact: Sized + 'static {
    /// What its rows' keys start with.
    const PREFIX: &'static [u8];
    /// Its rows held in memory: the key of a row and its value.
    type Map: Mirror;
    /// Its rows by something else (`by`); `()`: nothing.
    type By: Inverse;
    /// Whether what a row held is unrecoverable once the row changes or goes (it holds a key, or
    /// names what was forgotten).
    const SHRED: bool = false;
    /// Whether a rebuild finds it afresh, so the index check compares it with one.
    const REBUILT: bool = false;
    /// Where the row is found in `By`.
    fn by(_: &KeyOf<Self>, _: &ValOf<Self>) -> Vec<<Self::By as Inverse>::Entry> {
        Vec::new()
    }
    /// Whether the row is memory: as its key's owner is. `None`: its owner is not held, so a row
    /// stays where it is (a new one durable).
    fn memory(ix: &Indexes, k: &KeyOf<Self>, _: &ValOf<Self>) -> Option<bool> {
        k.memory(ix)
    }
    /// An empty map.
    fn map() -> Self::Map {
        Self::Map::default()
    }
}

pub type KeyOf<F> = <<F as Fact>::Map as Mirror>::Key;
pub type ValOf<F> = <<F as Fact>::Map as Mirror>::Val;

/// What a row belongs to, as its key names it.
pub trait Owner {
    /// Whether its rows are memory; `None`: not known here. What has no class of its own is
    /// durable.
    fn memory(&self, _: &Indexes) -> Option<bool> {
        Some(false)
    }
}
impl Owner for Tid {}
impl Owner for BlobId {}
impl Owner for Ts {}
impl Owner for crate::sync::Unit {}

impl Owner for Ak {
    fn memory(&self, _: &Indexes) -> Option<bool> {
        Some(self.ephemeral())
    }
}
impl Owner for CommitId {
    fn memory(&self, ix: &Indexes) -> Option<bool> {
        ix.commits.get(self).map(|m| m.view.memory)
    }
}
impl<A: Owner, B: Owner> Owner for (A, B) {
    fn memory(&self, ix: &Indexes) -> Option<bool> {
        Some(self.0.memory(ix)? || self.1.memory(ix)?)
    }
}

/// An index holding a fact's rows in memory, each a key and its value.
pub trait Mirror: Indexed + Default + Clone + Debug {
    type Key: Rec + Owner + Ord + Clone + Debug;
    type Val: Rec + PartialEq + Clone + Debug;
    fn put(&mut self, k: Self::Key, v: Self::Val);
    fn take(&mut self, k: &Self::Key) -> Option<Self::Val>;
    /// The row at `k`, read by no memo.
    fn at(&self, k: &Self::Key) -> Option<&Self::Val>;
    /// The keys the running transaction changed.
    fn moved(&self) -> Vec<Self::Key>;
    /// Every row, read by no memo.
    fn rows(&self) -> impl Iterator<Item = (Self::Key, &Self::Val)>;
}

/// A fact's rows by something else.
pub trait Inverse: Indexed + Default + Clone + Debug {
    type Entry: Ord;
    fn add(&mut self, e: Self::Entry);
    fn drop(&mut self, e: &Self::Entry);
}

impl Inverse for () {
    type Entry = ();
    fn add(&mut self, (): ()) {}
    fn drop(&mut self, (): &()) {}
}

impl<K: Ord + Clone + Debug + Hash + Send + Sync + 'static, T: Ord + Clone + Debug + Send + Sync + 'static> Inverse for JSetMap<K, T> {
    type Entry = (K, T);
    fn add(&mut self, (k, t): (K, T)) {
        self.insert(k, t);
    }
    fn drop(&mut self, (k, t): &(K, T)) {
        self.remove(k, t);
    }
}

impl<K: Ord + Clone + Debug + Hash + Send + Sync + 'static, V: Ord + Clone + Debug + 'static> Inverse for JMap<K, V> {
    type Entry = (K, V);
    fn add(&mut self, (k, v): (K, V)) {
        self.insert(k, v);
    }
    fn drop(&mut self, (k, v): &(K, V)) {
        if self.unread().get(k) == Some(v) {
            self.remove(k);
        }
    }
}

/// Fact `F` as held: read as its map (`Deref`) and by `by`, changed by its owner.
pub struct Facts<F: Fact> {
    map: F::Map,
    by: F::By,
}

impl<F: Fact> Default for Facts<F> {
    fn default() -> Self {
        Facts { map: F::map(), by: F::By::default() }
    }
}
impl<F: Fact> Clone for Facts<F> {
    fn clone(&self) -> Self {
        Facts { map: self.map.clone(), by: self.by.clone() }
    }
}
impl<F: Fact> Debug for Facts<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?} by {:?}", self.map, self.by)
    }
}
impl<F: Fact> std::ops::Deref for Facts<F> {
    type Target = F::Map;
    fn deref(&self) -> &F::Map {
        &self.map
    }
}

impl<F: Fact> Facts<F> {
    /// Its rows by what `Fact::by` names.
    pub fn by(&self) -> &F::By {
        &self.by
    }
    /// Sets the row at `k`; whether that changed it.
    pub fn put(&mut self, _: F, k: KeyOf<F>, v: ValOf<F>) -> bool {
        self.set(k, v)
    }
    /// Removes the row at `k`, which it gives.
    pub fn take(&mut self, _: F, k: &KeyOf<F>) -> Option<ValOf<F>> {
        let old = self.map.take(k)?;
        for e in F::by(k, &old) {
            self.by.drop(&e);
        }
        Some(old)
    }
    fn set(&mut self, k: KeyOf<F>, v: ValOf<F>) -> bool {
        let old = self.map.at(&k);
        if old == Some(&v) {
            return false;
        }
        let now: BTreeSet<_> = F::by(&k, &v).into_iter().collect();
        for e in old.map(|o| F::by(&k, o)).unwrap_or_default() {
            if !now.contains(&e) {
                self.by.drop(&e);
            }
        }
        now.into_iter().for_each(|e| self.by.add(e));
        self.map.put(k, v);
        true
    }
}

fn row<F: Fact>(k: &KeyOf<F>) -> Vec<u8> {
    [F::PREFIX, &enc(k)].concat()
}

/// The rows of `F` in the store.
fn scan<F: Fact>(txn: &mut Transaction<'_>) -> Result<Vec<(KeyOf<F>, ValOf<F>)>> {
    let mut out = Vec::new();
    super::scan_local_pages(txn, F::PREFIX, &mut |k, v| {
        out.push((dec(k)?, dec(&v)?));
        Ok(())
    })?;
    Ok(out)
}

impl<F: Fact> Indexed for Facts<F> {
    fn commit(&mut self) {
        self.map.commit();
        self.by.commit();
    }
    fn name(&mut self, name: &'static str) {
        self.map.name(name);
        self.by.name(name);
    }
    fn writes(&self) -> u64 {
        self.map.writes()
    }
    fn tables<'a>(&'a self, name: &'static str, out: &mut Vec<(&'static str, &'a dyn super::maps::Table)>) {
        if F::REBUILT {
            self.map.tables(name, out);
        }
    }
    fn unstored(&self) -> bool {
        !self.map.moved().is_empty()
    }
    fn store(&self, ix: &Indexes, txn: &mut Transaction<'_>, all: bool) -> Result<()> {
        let mut keys = self.map.moved();
        if all {
            keys.extend(self.map.rows().map(|r| r.0));
            keys.extend(scan::<F>(txn)?.into_iter().map(|r| r.0));
        }
        for k in keys {
            let key = row::<F>(&k);
            let shred = if F::SHRED { Shred::Yes } else { Shred::No };
            let Some(v) = self.map.at(&k) else {
                txn.remove_local(&key, shred)?;
                continue;
            };
            let mut held = txn.get_local(&key)?.is_some();
            let here = held && txn.local_in_memory(&key);
            let memory = F::memory(ix, &k, v).unwrap_or(here);
            // removed and added again in the other class: it moves there
            if held && memory != here {
                txn.remove_local(&key, shred)?;
                held = false;
            }
            // a new row holds nothing to shred
            txn.put_local_in(&key, &enc(v), if held { shred } else { Shred::No }, memory)?;
        }
        Ok(())
    }
    fn load(&mut self, txn: &mut Transaction<'_>) -> Result<()> {
        for (k, v) in scan::<F>(txn)? {
            self.set(k, v);
        }
        Ok(())
    }
    fn checked(&self, ix: &Indexes, txn: &mut Transaction<'_>) -> Result<()> {
        let mut rows = scan::<F>(txn)?;
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        let name = String::from_utf8_lossy(F::PREFIX);
        let mut held = self.map.rows();
        for (k, v) in &rows {
            let h = held.next();
            assert!(h.as_ref().is_some_and(|h| h.0 == *k && h.1 == v), "stored facts {name}: the store has {k:?} {v:?}, memory {h:?}");
            let here = txn.local_in_memory(&row::<F>(k));
            assert_eq!(here, F::memory(ix, k, v).unwrap_or(here), "stored facts {name}: the class of row {k:?} {v:?} (left: in memory, right: its owner's)");
        }
        let h = held.next();
        assert!(h.is_none(), "stored facts {name}: memory has {h:?}, the store none");
        Ok(())
    }
}

/// Panics unless each local record held by no fact (`records`) is in its owner's class: the commit
/// or aspect its key starts with, or the purge requests it lists (no ephemeral commit carries one,
/// spec/commits.md §2).
pub(crate) fn check_records(ix: &Indexes, txn: &mut Transaction<'_>) -> Result<()> {
    let commit = |r: &mut Rd<'_>| Ok(CommitId(r.arr()?).memory(ix));
    let aspect = |r: &mut Rd<'_>| {
        r.tid()?;
        Ok(r.ak()?.memory(ix))
    };
    let request = |_: &mut Rd<'_>| Ok(Some(false));
    type Of<'a> = &'a dyn Fn(&mut Rd<'_>) -> Result<Option<bool>>;
    let kinds: [(&[u8], Of<'_>); 6] = [(records::COMMIT, &commit), (records::PAGE_INDEX, &commit), (records::GONE, &aspect), (records::LEFTOVER, &aspect), (records::PURGES, &request), (records::PURGES_NAMED, &request)];
    for (prefix, owner) in kinds {
        let mut keys = Vec::new();
        super::scan_local_pages(txn, prefix, &mut |k, _| {
            keys.push(k.to_vec());
            Ok(())
        })?;
        for k in keys {
            let here = txn.local_in_memory(&[prefix, &k].concat());
            let memory = owner(&mut Rd::new(&k))?.unwrap_or(here);
            assert_eq!(here, memory, "record {} {k:?}: its class (left: in memory, right: its owner's)", String::from_utf8_lossy(prefix));
        }
    }
    Ok(())
}

impl<K: Rec + Owner + Ord + Clone + Debug + Hash + Send + Sync + 'static, V: Rec + PartialEq + Clone + Debug + 'static> Mirror for JMap<K, V> {
    type Key = K;
    type Val = V;
    fn put(&mut self, k: K, v: V) {
        self.insert(k, v);
    }
    fn take(&mut self, k: &K) -> Option<V> {
        self.remove(k)
    }
    fn at(&self, k: &K) -> Option<&V> {
        self.unread().get(k)
    }
    fn moved(&self) -> Vec<K> {
        self.logged()
    }
    fn rows(&self) -> impl Iterator<Item = (K, &V)> {
        self.unread().iter().map(|(k, v)| (k.clone(), v))
    }
}

impl<T: Rec + Owner + Ord + Clone + Debug + Hash + Send + Sync + 'static> Mirror for JSet<T> {
    type Key = T;
    type Val = ();
    fn put(&mut self, t: T, (): ()) {
        self.insert(t);
    }
    fn take(&mut self, t: &T) -> Option<()> {
        self.remove(t).then_some(())
    }
    fn at(&self, t: &T) -> Option<&()> {
        self.unread().contains(t).then_some(&())
    }
    fn moved(&self) -> Vec<T> {
        self.logged()
    }
    fn rows(&self) -> impl Iterator<Item = (T, &())> {
        self.unread().iter().map(|t| (t.clone(), &()))
    }
}

impl<K: Rec + Owner + Ord + Clone + Debug + Hash + Send + Sync + 'static, T: Rec + Owner + Ord + Clone + Debug + Send + Sync + 'static> Mirror for JSetMap<K, T> {
    type Key = (K, T);
    type Val = ();
    fn put(&mut self, (k, t): (K, T), (): ()) {
        self.insert(k, t);
    }
    fn take(&mut self, (k, t): &(K, T)) -> Option<()> {
        self.remove(k, t).then_some(())
    }
    fn at(&self, (k, t): &(K, T)) -> Option<&()> {
        self.unread().contains(k, t).then_some(&())
    }
    fn moved(&self) -> Vec<(K, T)> {
        self.logged()
    }
    fn rows(&self) -> impl Iterator<Item = ((K, T), &())> {
        self.unread().entries().iter().map(|(e, v)| (e.clone(), v))
    }
}

impl<K: Rec + Owner + Ord + Clone + Debug + Hash + Send + Sync + 'static, K2: 'static + Rec + Owner + Ord + Clone + Debug, V: 'static + Rec + PartialEq + Clone + Debug> Mirror for JNested<K, K2, V> {
    type Key = (K, K2);
    type Val = V;
    fn put(&mut self, (k, k2): (K, K2), v: V) {
        self.insert(k, k2, v);
    }
    fn take(&mut self, (k, k2): &(K, K2)) -> Option<V> {
        self.remove(k, k2)
    }
    fn at(&self, (k, k2): &(K, K2)) -> Option<&V> {
        self.unread().get2(k, k2)
    }
    fn moved(&self) -> Vec<(K, K2)> {
        self.logged_entries()
    }
    fn rows(&self) -> impl Iterator<Item = ((K, K2), &V)> {
        self.unread().entries().iter().map(|(k, v)| (k.clone(), v))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;
    use crate::apply::carriers::{Carrier, Carriers};
    use crate::local_peer::LocalPeer;

    // Stored facts (the module doc). The index check refuses a row out of its owner's class, one
    // the store has and memory does not, and one memory has and the store does not.
    #[test]
    fn the_check_finds_a_misplaced_a_stray_and_a_lost_row() {
        let mut lp = LocalPeer::fresh(1, osis_base::Time(1_700_000_000_000));
        let e = &mut lp.peers[0].engine;
        // an own commit's carrier: a durable commit's, so a durable row
        let k = e.core.ix.carriers.entries().keys().find(|k| k.1 == Carrier::Own).copied().unwrap();
        let (own, stray) = (row::<Carriers>(&k), row::<Carriers>(&(k.0, Carrier::Entry)));
        type Act<'a> = &'a dyn Fn(&mut Transaction<'_>) -> Result<()>;
        let mut says = |plant: Act<'_>, undo: Act<'_>| {
            e.check_index();
            e.run(|tx| plant(&mut tx.txn)).unwrap();
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| e.check_index()));
            e.run(|tx| undo(&mut tx.txn)).unwrap();
            r.unwrap_err().downcast_ref::<String>().cloned().unwrap_or_default()
        };
        let cut = |txn: &mut Transaction<'_>, k: &[u8]| Ok(txn.remove_local(k, Shred::No).map(|_| ())?);
        let put = |txn: &mut Transaction<'_>, k: &[u8], memory| {
            cut(txn, k)?;
            Ok(txn.put_local_in(k, &enc(&()), Shred::No, memory)?)
        };
        let d = says(&|t| put(t, &own, true), &|t| put(t, &own, false));
        assert!(d.contains("the class of row"), "{d}");
        let d = says(&|t| put(t, &stray, false), &|t| cut(t, &stray));
        assert!(d.contains("the store has"), "{d}");
        let d = says(&|t| cut(t, &own), &|t| put(t, &own, false));
        assert!(d.contains("the store has") || d.contains("the store none"), "{d}");
    }

    /// A test's fact whose rows say their class.
    struct Classed(());
    impl Fact for Classed {
        const PREFIX: &'static [u8] = b"zz/";
        type Map = JMap<Tid, bool>;
        type By = ();
        fn memory(_: &Indexes, _: &Tid, memory: &bool) -> Option<bool> {
            Some(*memory)
        }
    }

    // Stored facts (the module doc). A row removed and added again in the other class within one
    // transaction (a link freed by a durable body, then by a memory one) is in its new class alone.
    #[test]
    fn a_row_added_again_in_the_other_class_moves() {
        let mut lp = LocalPeer::fresh(1, osis_base::Time(1_700_000_000_000));
        let e = &mut lp.peers[0].engine;
        let k = e.tid();
        let mut f = Facts::<Classed>::default();
        for memory in [false, true, false] {
            e.run(|tx| {
                f.take(Classed(()), &k);
                f.put(Classed(()), k, memory);
                f.store(&tx.core.ix, &mut tx.txn, false)?;
                f.checked(&tx.core.ix, &mut tx.txn)
            })
            .unwrap();
            f.commit();
        }
        f.take(Classed(()), &k);
        e.run(|tx| f.store(&tx.core.ix, &mut tx.txn, false)).unwrap();
    }
}
