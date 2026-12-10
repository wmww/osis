//! The stamped read-only surface (notes/verdicts-design.md, What memo needs 1): what a reader of
//! held bodies needs, given alike by a writer's transaction (`Tx`) and a verdict's view
//! (`Judge`): the stamped state, the store's local rows (each read stamped by the store), the
//! held blobs and the decode cache (a cache keyed by each record's stamp, so a hit is the read it
//! stands for). Nothing else reaches through it: a reader that needs something unstamped gets it
//! stamped, never through here.

use super::decoded::DecodedCommits;
use super::{State, Tx};
use super::judge::Judge;
use crate::error::Result;
use osis_base::{Ak, BlobId, CommitId, Tid};
use osis_crdt::{Fragment, HeldWrite, Won};
use osis_commit::CommitBlob;
use std::sync::Arc;

/// The stamped read-only surface (the module doc).
pub(crate) trait Reads {
    /// The stamped state.
    fn st(&self) -> &State;
    /// Local row `key`, stamped by the store.
    fn local(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>>;
    /// Held blob `id`'s bytes, opened, if held.
    fn blob(&mut self, id: &BlobId) -> Result<Option<Vec<u8>>>;
    /// The decode cache (`Core::decoded`).
    fn decoded(&mut self) -> &mut DecodedCommits;

    /// The blob of the stored record of commit `id`, decoded once per write of the record (the
    /// read noted either way).
    fn get_commit(&mut self, id: &CommitId) -> Result<Option<Arc<CommitBlob>>>;

    /// The stamp of commit `id`'s record, the read recorded: a cache key that is also an input.
    fn commit_stamp(&self, id: &CommitId) -> u64;

    /// The state of `(tid, ak)` at `f`'s positions (`Fragment::part_at`: what a join of `f`
    /// meets), reading only the rows holding them: O(f) whatever the state's size. `None`: the
    /// state is empty.
    fn state_part_at(&mut self, tid: &Tid, ak: &Ak, f: &Fragment) -> Result<Option<Fragment>>;
    /// Whether the held writes of `(tid, ak)` are kept (`retention::bounds::followed`).
    fn held_kept(&mut self, tid: &Tid, ak: &Ak) -> Result<bool>;
    /// When held write `w` of `(tid, ak)` died for a holder ending at `ends`
    /// (`retention::bounds::held_write`).
    fn held_write(&mut self, tid: &Tid, ak: &Ak, w: &Won, ends: Option<u64>) -> Result<Option<HeldWrite>>;
    /// When held valid part `(tid, ak)` of `c` was replaced, on a dated aspect
    /// (`retention::bounds::held_date`).
    fn replaced_at(&mut self, c: &CommitId, tid: &Tid, ak: &Ak) -> Result<Option<osis_base::Ts>>;
    /// The live writes of body `c` in the held writes of `(tid, ak)` (`osis_crdt::Held::alive`).
    fn held_alive(&mut self, tid: &Tid, ak: &Ak, c: &CommitId) -> Result<u64>;
    /// The part of the state of `(tid, ak)` a join of `f` meets: its skeleton and the pages
    /// holding `f`'s dots (`Tx::state_at`).
    fn state_at(&mut self, tid: &Tid, ak: &Ak, f: &Fragment) -> Result<Option<Fragment>>;
    /// The whole state of `(tid, ak)`: O(state), for rare paths.
    fn state(&mut self, tid: &Tid, ak: &Ak) -> Result<Option<Fragment>>;
    /// Calls `f` on every local row starting with `prefix` (its key without it), in key order.
    fn scan_local(&mut self, prefix: &[u8], f: &mut super::EachRow<'_>) -> Result<()>;
    /// The openings of commit `c` noted and not yet written (`Core::openings`): the writer's,
    /// during the ingest that writes them (`per_unit::opened::persist`) and for a commit only
    /// relayed; none for a verdict, which judges once they are written.
    fn unwritten_openings(&self, c: &CommitId) -> crate::per_unit::opened::Rows;
}

impl Reads for Tx<'_> {
    fn st(&self) -> &State {
        &self.core.st
    }
    fn local(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        Ok(self.txn.get_local(key)?)
    }
    fn commit_stamp(&self, id: &CommitId) -> u64 {
        Tx::commit_stamp(self, id)
    }
    fn blob(&mut self, id: &BlobId) -> Result<Option<Vec<u8>>> {
        self.blobs.get(id)
    }
    fn decoded(&mut self) -> &mut DecodedCommits {
        &mut self.core.decoded
    }
    fn get_commit(&mut self, id: &CommitId) -> Result<Option<Arc<CommitBlob>>> {
        Tx::get_commit(self, id)
    }
    fn state_part_at(&mut self, tid: &Tid, ak: &Ak, f: &Fragment) -> Result<Option<Fragment>> {
        Tx::state_part_at(self, tid, ak, f)
    }
    // the writer settles what it reads first (`bounds::settle_index`)
    fn held_kept(&mut self, tid: &Tid, ak: &Ak) -> Result<bool> {
        crate::retention::bounds::settle_index(self, tid, ak)?;
        crate::retention::bounds::followed(self, tid, ak)
    }
    fn held_write(&mut self, tid: &Tid, ak: &Ak, w: &Won, ends: Option<u64>) -> Result<Option<HeldWrite>> {
        crate::retention::bounds::settle_index(self, tid, ak)?;
        crate::retention::bounds::held_write(self, tid, ak, w, ends)
    }
    // the part's history row, or the held writes where the rows may lag (`leaving::dating_due`)
    fn replaced_at(&mut self, c: &CommitId, tid: &Tid, ak: &Ak) -> Result<Option<osis_base::Ts>> {
        if crate::retention::leaving::dating_due(self.core, tid, ak) {
            return crate::retention::bounds::held_date(self, c, tid, ak);
        }
        Ok(self.core.ix.dated.get(&(*c, *tid, ak.clone())).copied())
    }
    fn held_alive(&mut self, tid: &Tid, ak: &Ak, c: &CommitId) -> Result<u64> {
        crate::retention::bounds::settle_index(self, tid, ak)?;
        crate::retention::bounds::held_alive(self, tid, ak, c)
    }
    fn state_at(&mut self, tid: &Tid, ak: &Ak, f: &Fragment) -> Result<Option<Fragment>> {
        Tx::state_at(self, tid, ak, f)
    }
    fn state(&mut self, tid: &Tid, ak: &Ak) -> Result<Option<Fragment>> {
        Ok(Tx::state(self, tid, ak)?.cloned())
    }
    fn scan_local(&mut self, prefix: &[u8], f: &mut super::EachRow<'_>) -> Result<()> {
        super::scan_local_pages(&mut self.txn, prefix, f)
    }
    fn unwritten_openings(&self, c: &CommitId) -> crate::per_unit::opened::Rows {
        self.core.openings.get(c).cloned().unwrap_or_default()
    }
}

impl Reads for Judge<'_, '_> {
    fn st(&self) -> &State {
        self.st()
    }
    fn local(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        Judge::local(self, key)
    }
    fn commit_stamp(&self, id: &CommitId) -> u64 {
        Judge::commit_stamp(self, id)
    }
    fn blob(&mut self, id: &BlobId) -> Result<Option<Vec<u8>>> {
        self.blob(id)
    }
    fn decoded(&mut self) -> &mut DecodedCommits {
        self.decoded()
    }
    fn get_commit(&mut self, id: &CommitId) -> Result<Option<Arc<CommitBlob>>> {
        Judge::get_commit(self, id)
    }
    fn state_part_at(&mut self, tid: &Tid, ak: &Ak, f: &Fragment) -> Result<Option<Fragment>> {
        Judge::state_part_at(self, tid, ak, f)
    }
    fn held_kept(&mut self, tid: &Tid, ak: &Ak) -> Result<bool> {
        Judge::held_kept(self, tid, ak)
    }
    fn held_write(&mut self, tid: &Tid, ak: &Ak, w: &Won, ends: Option<u64>) -> Result<Option<HeldWrite>> {
        Judge::held_write(self, tid, ak, w, ends)
    }
    fn replaced_at(&mut self, c: &CommitId, tid: &Tid, ak: &Ak) -> Result<Option<osis_base::Ts>> {
        Judge::replaced_at(self, c, tid, ak)
    }
    fn held_alive(&mut self, tid: &Tid, ak: &Ak, c: &CommitId) -> Result<u64> {
        Judge::held_alive(self, tid, ak, c)
    }
    fn state_at(&mut self, tid: &Tid, ak: &Ak, f: &Fragment) -> Result<Option<Fragment>> {
        Judge::state_at(self, tid, ak, f)
    }
    fn state(&mut self, tid: &Tid, ak: &Ak) -> Result<Option<Fragment>> {
        Judge::state(self, tid, ak)
    }
    fn scan_local(&mut self, prefix: &[u8], f: &mut super::EachRow<'_>) -> Result<()> {
        Judge::scan_local(self, prefix, f)
    }
    fn unwritten_openings(&self, _: &CommitId) -> crate::per_unit::opened::Rows {
        Vec::new()
    }
}

/// A reader's held blobs as a blob fetcher (`osis_blob::BlobFetch`), read only.
pub(crate) struct Fetch<'r, R: ?Sized>(pub &'r mut R);

impl<R: Reads + ?Sized> osis_blob::BlobFetch for Fetch<'_, R> {
    fn fetch(&mut self, id: &BlobId) -> std::result::Result<Vec<u8>, osis_blob::Error> {
        self.0.blob(id).ok().flatten().ok_or(osis_blob::Error::Missing)
    }
}
