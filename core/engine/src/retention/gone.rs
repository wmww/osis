//! The gone lists (spec/crdt.md §4.7): per aspect, the writes whose values are gone here
//! (expired, purged), each list one row (`records::GONE`).

use crate::engine::maps::{JSetMap, Members};
use crate::engine::rec::{dec, enc};
use crate::engine::records;
use crate::engine::{Owned, Tx};
use crate::error::Result;
use osis_base::{Ak, Tid};
use osis_store::Shred;
use std::ops::Bound;

crate::engine::declare::indexes! {
/// The lists: read as their map, changed here alone.
pub struct Gone {
    gone: JSetMap<(Tid, Ak), Owned>,
}
}

impl std::ops::Deref for Gone {
    type Target = JSetMap<(Tid, Ak), Owned>;
    fn deref(&self) -> &Self::Target {
        &self.gone
    }
}

/// Takes `gone` off the gone list of `(tid, ak)`.
pub(crate) fn off_gone(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, gone: &[Owned]) {
    let k = (*tid, ak.clone());
    let mut any = false;
    for o in gone {
        any |= tx.core.ix.gone.gone.remove(&k, o);
    }
    if any {
        tx.core.touch();
        tx.core.work.gone.insert(k);
    }
}

/// Puts `o` on the gone list of `(tid, ak)` (spec/crdt.md §4.7): the join-time predicate
/// that strips those writes' values from every body joined and holds the list elements they
/// created ended (`apply::remove_gone_writes`). Sorted: what the node holds, not the order it
/// learned it in. Whether any was new.
pub(super) fn list_gone(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, o: &[Owned]) -> bool {
    let k = (*tid, ak.clone());
    let mut new = false;
    for x in o {
        new |= tx.core.ix.gone.gone.insert(k.clone(), x.clone());
    }
    if new {
        tx.core.touch();
        tx.core.work.gone.insert(k);
    }
    new
}

/// Empties the gone list of `(tid, ak)`. Its row is written at the transaction's end.
pub(super) fn clear(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak) {
    let k = (*tid, ak.clone());
    if tx.core.ix.gone.gone.set(&k, &Default::default()) {
        tx.core.touch();
    }
    tx.core.work.gone.insert(k);
}

/// Writes the gone lists changed in this transaction, each once however many parts joined it.
pub(crate) fn persist_gone(tx: &mut Tx<'_>) -> Result<()> {
    for (tid, ak) in std::mem::take(&mut tx.core.work.gone) {
        match tx.core.ix.gone.get(&(tid, ak.clone())) {
            Some(list) => {
                let list: Vec<Owned> = list.iter().cloned().collect();
                tx.txn.put_local_in(&records::aspect_key(records::GONE, &tid, &ak), &enc(&list), Shred::No, ak.ephemeral())?;
            }
            None => {
                tx.txn.remove_local(&records::aspect_key(records::GONE, &tid, &ak), Shred::No)?;
            }
        }
    }
    Ok(())
}

/// Reads the lists back (an open or reload).
pub(crate) fn load(tx: &mut Tx<'_>) -> Result<()> {
    for (k, v) in tx.scan_rows(records::GONE, |k, v| Ok((k.to_vec(), v)))? {
        let mut r = records::Rd::new(&k);
        let (tid, ak) = (r.tid()?, r.ak()?);
        for o in dec::<Vec<Owned>>(&v)? {
            tx.core.ix.gone.gone.insert((tid, ak.clone()), o);
        }
    }
    Ok(())
}

/// A list of writes in `Owned`'s order, read by range: a gone list, or a sorted `Vec`.
pub(crate) trait SortedOwned {
    /// The entries between `lo` and `hi`, in order.
    fn between(&self, lo: Bound<&Owned>, hi: Bound<&Owned>) -> impl DoubleEndedIterator<Item = &Owned>;
}

impl SortedOwned for [Owned] {
    fn between(&self, lo: Bound<&Owned>, hi: Bound<&Owned>) -> impl DoubleEndedIterator<Item = &Owned> {
        let i = match lo {
            Bound::Included(x) => self.partition_point(|y| y < x),
            Bound::Excluded(x) => self.partition_point(|y| y <= x),
            Bound::Unbounded => 0,
        };
        let j = match hi {
            Bound::Included(x) => self.partition_point(|y| y <= x),
            Bound::Excluded(x) => self.partition_point(|y| y < x),
            Bound::Unbounded => self.len(),
        };
        self.get(i..j.max(i)).unwrap_or_default().iter()
    }
}

impl SortedOwned for Vec<Owned> {
    fn between(&self, lo: Bound<&Owned>, hi: Bound<&Owned>) -> impl DoubleEndedIterator<Item = &Owned> {
        self.as_slice().between(lo, hi)
    }
}

impl SortedOwned for Members<'_, (Tid, Ak), Owned> {
    fn between(&self, lo: Bound<&Owned>, hi: Bound<&Owned>) -> impl DoubleEndedIterator<Item = &Owned> {
        self.range((lo, hi))
    }
}

/// Whether a write of `list` owns `d`: O(log its length) but for exact-dot entries of `d`'s
/// source. A source's ranges are disjoint (a counter is one delta's), so the last starting at or
/// below `d`'s counter is the only one that can.
pub(crate) fn sorted_owns(list: &(impl SortedOwned + ?Sized), d: &osis_crdt::Dot) -> bool {
    sorted_owner(list, d).is_some()
}

/// The entry of `list` owning `d` (`sorted_owns`).
pub(super) fn sorted_owner<'a>(list: &'a (impl SortedOwned + ?Sized), d: &osis_crdt::Dot) -> Option<&'a Owned> {
    if let osis_crdt::SourceKind::Commit(c) = d.src.kind() {
        let k = Owned::Commit(*c);
        if let Some(x) = list.between(Bound::Included(&k), Bound::Included(&k)).next() {
            return Some(x);
        }
    }
    // `Owned`'s order: ranges by source and start, then commits, then exact dots by source
    let last = Owned::Range { src: d.src.clone(), lo: d.ctr, hi: u64::MAX };
    if let Some(x) = list.between(Bound::Unbounded, Bound::Included(&last)).next_back().filter(|x| matches!(x, Owned::Range { .. }) && x.owns(d)) {
        return Some(x);
    }
    let first = Owned::Dots { src: d.src.clone(), ctrs: Vec::new() };
    list.between(Bound::Included(&first), Bound::Unbounded).take_while(|x| matches!(x, Owned::Dots { src, .. } if *src == d.src)).find(|x| x.owns(d))
}
