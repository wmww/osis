//! A stored paged state read a page at a time, never loaded (spec/crdt.md §8).

use super::*;

/// A paged state's pages as stored, served a page at a time to `osis_crdt::page_view` (the
/// snapshot encoder and sweep, `osis_crdt::each_piece`). Holds the row keys of each collection
/// it read, never a page past the call that read it. A store
/// error is kept for `take_err` (the reader sees a page error).
pub struct StoredPages<'t, 's> {
    txn: &'t mut Transaction<'s>,
    t: Table,
    idx: &'t StatePages,
    rows: BTreeMap<Vec<Step>, Vec<Vec<u8>>>,
    err: Option<Error>,
}

impl<'t, 's> StoredPages<'t, 's> {
    /// The pages of `(tid, ak)`.
    pub fn new(txn: &'t mut Transaction<'s>, tid: &Tid, ak: &Ak, idx: &'t StatePages) -> Result<StoredPages<'t, 's>> {
        let t = table(txn, tid, ak)?;
        Ok(StoredPages { txn, t, idx, rows: BTreeMap::new(), err: None })
    }

    /// The store error a failed call kept.
    pub fn take_err(&mut self) -> Option<Error> {
        self.err.take()
    }

    fn set(&self, p: &[Step]) -> Result<&PageSet> {
        self.idx.sets.get(p).ok_or(Error::Corrupt("state page set"))
    }

    fn rows(&mut self, p: &[Step]) -> Result<&Vec<Vec<u8>>> {
        if !self.rows.contains_key(p) {
            let idx = self.idx;
            let set = idx.sets.get(p).ok_or(Error::Corrupt("state page set"))?;
            let rows = set_rows(self.txn, self.t, set)?;
            self.rows.insert(p.to_vec(), rows);
        }
        self.rows.get(p).ok_or(Error::Corrupt("state page set"))
    }

    /// A stored page row.
    fn read(&self, row: &[u8]) -> Result<osis_crdt::StoredPage> {
        // counted: scale tests read the pages a reader reads
        let _s = osis_base::costs::span("state page read");
        let ((lo, hi), frag) = parse_page_row(row)?;
        Ok(osis_crdt::StoredPage { lo, hi, frag })
    }

    /// Page `i` of the collection at `p` as stored, with its range.
    fn row(&mut self, p: &[Step], i: usize) -> Result<osis_crdt::StoredPage> {
        let key = self.rows(p)?.get(i).cloned().ok_or(Error::Corrupt("state page"))?;
        let row = self.txn.table_get(self.t, &key)?.ok_or(Error::Corrupt("state page"))?;
        self.read(&row)
    }

    /// The page of the collection at `p` holding `d`.
    fn row_of(&mut self, p: &[Step], d: &Dot) -> Result<osis_crdt::StoredPage> {
        let set = self.set(p)?;
        let (key, prefix) = (set.past(d), set.prefix());
        let (k, row) = row_below(self.txn, self.t, &key)?;
        if !k.starts_with(&prefix) {
            return Err(Error::Corrupt("state page missing"));
        }
        self.read(&row)
    }

    fn keep<T>(&mut self, r: Result<T>) -> std::result::Result<T, osis_crdt::Error> {
        r.map_err(|e| {
            self.err = Some(e);
            osis_crdt::Error::Page(osis_crdt::PageError::Storage)
        })
    }
}

impl osis_crdt::PageWalk for StoredPages<'_, '_> {
    fn pages(&mut self, path: &[Step]) -> std::result::Result<usize, osis_crdt::Error> {
        let r = self.rows(path).map(Vec::len);
        self.keep(r)
    }
    fn page(&mut self, path: &[Step], i: usize) -> std::result::Result<osis_crdt::StoredPage, osis_crdt::Error> {
        let r = self.row(path, i);
        self.keep(r)
    }
    fn page_of(&mut self, path: &[Step], d: &Dot) -> std::result::Result<osis_crdt::StoredPage, osis_crdt::Error> {
        let r = self.row_of(path, d);
        self.keep(r)
    }
}
