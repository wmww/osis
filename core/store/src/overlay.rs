//! The memory overlay (notes/local-store.md, Memory overlay): rows of the memory class (what
//! ephemeral data derives, notes/ephemeral.md) kept in persistent maps beside the encrypted
//! store, never written to the backend: a store view's copy is a pointer copy (`Store::view`). A
//! store opens with an empty overlay. A transaction changes it in place, and puts back a clone taken
//! before when it is dropped uncommitted or rolls back to a savepoint.

use osis_base::BlobId;
use std::ops::Bound;
use std::sync::Arc;

/// Table IDs of tables created in memory (never a durable root slot).
pub(crate) const MEM_TABLE: u64 = 1 << 63;

/// What a row or blob held here costs beside its key and value bytes (`Store::memory_held`): a
/// B-tree slot of two `Vec` headers in nodes at worst half full (96), two allocations' headers
/// (32), the stamp of its key (32). Minor consequence: an estimate of this representation, off by
/// a few dozen bytes a row (0: only the bytes count; infinity: nothing seems to fit).
pub(crate) const ROW_COST: u64 = 160;

/// A row's value: shared, so a write under a live copy copies its path's entries, not their bytes.
pub(crate) type Val = Arc<Vec<u8>>;
pub(crate) type Rows = imbl::OrdMap<Vec<u8>, Val>;

#[derive(Clone, Default)]
pub(crate) struct Overlay {
    /// Catalog rows held in memory.
    pub cat: Rows,
    /// Table rows held in memory, by table ID: a memory table's whole content, or the memory rows
    /// of a durable table (an index naming memory commits).
    pub tables: imbl::OrdMap<u64, Rows>,
    pub blobs: imbl::OrdMap<BlobId, Val>,
    pub next_table: u64,
}

impl Overlay {
    /// Bytes held: each row's and blob's, and `ROW_COST` each. O(rows).
    pub fn held(&self) -> u64 {
        let rows = self.cat.iter().chain(self.tables.values().flat_map(|t| t.iter())).map(|(k, v)| k.len() + v.len());
        rows.chain(self.blobs.values().map(|b| b.len())).map(|n| n as u64 + ROW_COST).sum()
    }
}

/// A transaction's view of the overlay: changes applied in place, undone on drop unless `done`.
pub(crate) struct MemTxn<'a> {
    pub o: &'a mut Overlay,
    /// As the transaction found it.
    was: Overlay,
    /// Changes made (`Transaction::wrote`).
    pub changes: u64,
    pub done: bool,
}

/// A point to go back to (`MemTxn::rollback_to`).
pub(crate) struct MemMark(Overlay, u64);

impl Drop for MemTxn<'_> {
    fn drop(&mut self) {
        if !self.done {
            std::mem::swap(self.o, &mut self.was);
        }
    }
}

impl<'a> MemTxn<'a> {
    pub fn new(o: &'a mut Overlay) -> MemTxn<'a> {
        MemTxn { was: o.clone(), o, changes: 0, done: false }
    }
    pub fn mark(&self) -> MemMark {
        MemMark(self.o.clone(), self.changes)
    }
    pub fn rollback_to(&mut self, m: MemMark) {
        (*self.o, self.changes) = (m.0, m.1);
    }

    pub fn cat_put(&mut self, key: &[u8], val: Vec<u8>) {
        self.changes += 1;
        self.o.cat.insert(key.to_vec(), Arc::new(val));
    }
    pub fn cat_remove(&mut self, key: &[u8]) -> bool {
        let was = self.o.cat.remove(key).is_some();
        self.changes += u64::from(was);
        was
    }
    pub fn row_get(&self, t: u64, key: &[u8]) -> Option<&Vec<u8>> {
        self.o.tables.get(&t)?.get(key).map(|v| &**v)
    }
    pub fn row_put(&mut self, t: u64, key: &[u8], val: Vec<u8>) -> bool {
        self.changes += 1;
        self.o.tables.entry(t).or_default().insert(key.to_vec(), Arc::new(val)).is_none()
    }
    pub fn row_remove(&mut self, t: u64, key: &[u8]) -> bool {
        let Some(rows) = self.o.tables.get_mut(&t) else { return false };
        let was = rows.remove(key).is_some();
        if rows.is_empty() {
            self.o.tables.remove(&t);
        }
        self.changes += u64::from(was);
        was
    }
    pub fn drop_rows(&mut self, t: u64) {
        self.changes += u64::from(self.o.tables.remove(&t).is_some());
    }
    pub fn new_table(&mut self) -> u64 {
        self.changes += 1;
        self.o.next_table += 1;
        MEM_TABLE | self.o.next_table
    }
    pub fn blob_put(&mut self, id: BlobId, b: Vec<u8>) {
        self.changes += 1;
        self.o.blobs.insert(id, Arc::new(b));
    }
    /// Removes a memory blob; false when it was not one.
    pub fn blob_remove(&mut self, id: &BlobId) -> bool {
        let was = self.o.blobs.remove(id).is_some();
        self.changes += u64::from(was);
        was
    }
}

/// Merges two key-ordered pages, ascending or (`rev`) descending (memory wins on equal keys), up
/// to `limit` entries.
pub(crate) fn merge(mem: Vec<(Vec<u8>, Vec<u8>)>, durable: Vec<(Vec<u8>, Vec<u8>)>, limit: usize, rev: bool) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut out = Vec::with_capacity(limit.min(mem.len() + durable.len()));
    let (mut a, mut b) = (mem.into_iter().peekable(), durable.into_iter().peekable());
    while out.len() < limit {
        let next = match (a.peek(), b.peek()) {
            (Some(x), Some(y)) if x.0 == y.0 => {
                b.next();
                a.next()
            }
            (Some(x), Some(y)) if (x.0 < y.0) != rev => a.next(),
            (Some(_), Some(_)) => b.next(),
            (Some(_), None) => a.next(),
            (None, Some(_)) => b.next(),
            (None, None) => None,
        };
        let Some(n) = next else { break };
        out.push(n);
    }
    out
}

/// The rows of `m` with `start <= key < end` (`None`: unbounded), ascending or (`rev`)
/// descending, at most `limit`.
pub(crate) fn range(m: Option<&Rows>, start: &[u8], end: Option<&[u8]>, limit: usize, rev: bool) -> Vec<(Vec<u8>, Vec<u8>)> {
    let Some(m) = m else { return Vec::new() };
    if end.is_some_and(|e| start >= e) {
        return Vec::new();
    }
    let rows = m.range((Bound::Included(start.to_vec()), end.map_or(Bound::Unbounded, |e| Bound::Excluded(e.to_vec()))));
    let pair = |(k, v): (&Vec<u8>, &Val)| (k.clone(), (**v).clone());
    if rev { rows.rev().take(limit).map(pair).collect() } else { rows.take(limit).map(pair).collect() }
}
