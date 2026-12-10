//! The writes a body holds by origin dot (spec/validity.md §2.6): which dots a snapshot
//! holds a write under (`CopyIndex`), for stripping what a snapshot gave
//! (`Fragment::remove_writes`). Copies of one write are never compared: they join by the copy order
//! (spec/crdt.md §4.1).

use crate::fragment::Fragment;
use crate::stamp::Dot;
use crate::walk::{Copies, walk};
use std::collections::BTreeSet;

impl Fragment {
    /// Its writes by origin dot (`CopyIndex`).
    pub fn copy_index(&self) -> CopyIndex {
        let mut c = Copies(BTreeSet::new());
        walk(self, &mut c);
        CopyIndex(c.0)
    }
}

/// A fragment's writes by origin dot (`Fragment::copy_index`).
#[derive(Debug, Default)]
pub struct CopyIndex(BTreeSet<Dot>);

impl CopyIndex {
    /// Whether a write is indexed under origin dot `d`.
    pub fn holds(&self, d: &Dot) -> bool {
        self.0.contains(d)
    }
    /// Adds `o`'s writes: the index of a fragment joined a piece at a time.
    pub fn extend(&mut self, o: CopyIndex) {
        self.0.extend(o.0);
    }
}
