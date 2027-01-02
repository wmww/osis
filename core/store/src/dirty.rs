//! What a part's transactions changed and has not landed (`pager`).

use crate::btree::Page;
use crate::rows::Meta;
use imbl::{OrdMap, OrdSet};
use osis_base::BlobId;
use osis_crypto::Secret32;
use std::sync::Arc;

/// A unit's state inside a transaction.
#[derive(Clone)]
pub(crate) enum DirtyUnit {
    /// Written as bytes.
    Plain { data: Arc<Vec<u8>>, shred: bool },
    /// A table page written, encoded (`len` bytes) only where its bytes are needed (a spill, the
    /// commit, a read of its bytes): a transaction changing one page many times encodes it once.
    Page { page: Arc<Page>, len: usize, shred: bool },
    /// A table page out for change (`txn_take_page`) until written back. Every table operation
    /// that takes a page writes it back or deletes it, so only one that failed part way leaves
    /// one: reading it fails, and so does the commit. Copying the page at each change instead costs a
    /// transaction of 40,000 rows half as many instructions again, one of ten 3%.
    Taken { shred: bool },
    /// Written early as row `u slot ver` under `key` (memory only until commit).
    Spilled { key: Secret32, shred: bool },
    Deleted { shred: bool },
}

impl DirtyUnit {
    pub fn shred(&self) -> bool {
        match self {
            DirtyUnit::Plain { shred, .. } | DirtyUnit::Page { shred, .. } | DirtyUnit::Taken { shred } | DirtyUnit::Spilled { shred, .. } | DirtyUnit::Deleted { shred } => *shred,
        }
    }

    /// Its unspilled bytes (`Dirty::plain_bytes`).
    pub fn plain_len(&self) -> usize {
        match self {
            DirtyUnit::Plain { data, .. } => data.len(),
            DirtyUnit::Page { len, .. } => *len,
            DirtyUnit::Taken { .. } | DirtyUnit::Spilled { .. } | DirtyUnit::Deleted { .. } => 0,
        }
    }

    /// Its bytes, if written in this transaction and not spilled.
    pub fn plain(&self) -> Option<std::borrow::Cow<'_, [u8]>> {
        match self {
            DirtyUnit::Plain { data, .. } => Some(std::borrow::Cow::Borrowed(data.as_slice())),
            DirtyUnit::Page { page, len, .. } => {
                let data = page.encode();
                debug_assert_eq!(data.len(), *len);
                Some(std::borrow::Cow::Owned(data))
            }
            DirtyUnit::Taken { .. } | DirtyUnit::Spilled { .. } | DirtyUnit::Deleted { .. } => None,
        }
    }
}

/// A persistent map of what is staged. Its walks are counted ("store: staged rows walked"): a step
/// stages thousands of commits over what it wrote before, so a commit walks none of it, only a
/// spill and the landing do.
#[derive(Clone)]
pub(crate) struct Staged<K, V>(OrdMap<K, V>);

impl<K, V> Default for Staged<K, V> {
    fn default() -> Staged<K, V> {
        Staged(OrdMap::new())
    }
}

impl<K: Ord + Clone, V: Clone> Staged<K, V> {
    pub fn get(&self, k: &K) -> Option<&V> {
        self.0.get(k)
    }
    pub fn insert(&mut self, k: K, v: V) -> Option<V> {
        self.0.insert(k, v)
    }
    pub fn remove(&mut self, k: &K) -> Option<V> {
        self.0.remove(k)
    }
    /// Every row, in key order.
    pub fn walk(&self) -> impl Iterator<Item = (&K, &V)> {
        osis_base::costs::count("store: staged rows walked", self.0.len() as u64);
        self.0.iter()
    }
    pub fn take(self) -> impl Iterator<Item = (K, V)> {
        osis_base::costs::count("store: staged rows walked", self.0.len() as u64);
        self.0.into_iter()
    }
}

/// Changes not landed: a transaction's, on top of what those before it staged. Persistent maps,
/// so a clone costs a pointer copy: a savepoint is one, a rollback puts it back, and a view of
/// what is staged holds one.
#[derive(Clone, Default)]
pub(crate) struct Dirty {
    /// Its version, taken when it first puts rows on the backend (a spill or the landing): what
    /// stores nothing takes none, so the versions and the rows named by them are a function of
    /// what was stored, not of how many transactions ran.
    pub ver: Option<u64>,
    pub meta: Meta,
    pub units: Staged<u64, DirtyUnit>,
    pub plain_bytes: usize,
    /// Blobs written (`Some`) or deleted (`None`), the last change of each.
    pub blobs: Staged<BlobId, Option<Arc<Vec<u8>>>>,
    /// Spill journal records written (`0..spills`).
    pub spills: u32,
    /// Slots changed after spilling: their spilled row is rewritten at the next spill or the
    /// landing, or deleted there if the slot is then deleted.
    pub dead_spills: OrdSet<u64>,
    /// Changes made (`Transaction::wrote`): equal at two times, nothing changed between.
    pub changes: u64,
    /// Savepoints open: while any is, nothing spills (a rollback to one restores memory only).
    pub open: usize,
    /// Pages out for change (`DirtyUnit::Taken`), counted, so that a commit walks no unit (`Staged`).
    pub taken: usize,
}

/// A savepoint of a transaction's changes (`Dirty::mark`).
pub(crate) struct DirtyMark(Dirty);

impl Dirty {
    /// Changes made so far, those staged before the transaction included.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// Sets a slot's state, keeping `plain_bytes`, `taken` and `dead_spills`.
    pub fn set_unit(&mut self, slot: u64, u: DirtyUnit) {
        self.changes += 1;
        self.plain_bytes = self.plain_bytes.saturating_add(u.plain_len());
        self.taken += usize::from(matches!(u, DirtyUnit::Taken { .. }));
        let old = self.units.insert(slot, u);
        self.taken -= usize::from(matches!(old, Some(DirtyUnit::Taken { .. })));
        self.plain_bytes = self.plain_bytes.saturating_sub(old.as_ref().map_or(0, DirtyUnit::plain_len));
        if matches!(old, Some(DirtyUnit::Spilled { .. })) {
            self.dead_spills.insert(slot);
        }
    }

    pub fn set_blob(&mut self, id: BlobId, b: Option<Vec<u8>>) {
        self.changes += 1;
        self.blobs.insert(id, b.map(Arc::new));
    }

    /// Opens a savepoint.
    pub fn mark(&mut self) -> DirtyMark {
        let m = DirtyMark(self.clone());
        self.open += 1;
        m
    }

    /// Closes savepoint `m` keeping its changes (an outer savepoint may still undo them).
    pub fn release(&mut self, m: DirtyMark) {
        debug_assert_eq!(m.0.open + 1, self.open, "savepoints release innermost first");
        self.open = m.0.open;
    }

    /// Undoes every change since savepoint `m` and closes it.
    pub fn rollback_to(&mut self, m: DirtyMark) {
        debug_assert_eq!(m.0.open + 1, self.open, "savepoints roll back innermost first");
        *self = m.0;
    }

    pub fn open_savepoints(&self) -> usize {
        self.open
    }
}
