//! The stamped read-only surface (notes/verdicts-design.md, What memo needs 1): what a reader of
//! held bodies needs, given alike by a writer's transaction (`Tx`) and a verdict's view
//! (`Judge`): the stamped state, the store's local rows (each read stamped by the store), the
//! held blobs and the decode cache (a cache keyed by each record's stamp, so a hit is the read it
//! stands for). Nothing else reaches through it: a reader that needs something unstamped gets it
//! stamped, never through here.

use super::decoded::DecodedCommits;
use super::{State, Tx, records};
use super::judge::Judge;
use crate::error::Result;
use osis_base::{BlobId, CommitId};
use osis_commit::CommitBlob;
use std::sync::Arc;

/// The stamped read-only surface (the module doc).
pub(crate) trait Reads {
    /// The stamped state.
    fn st(&self) -> &State;
    /// Local row `key`, stamped by the store.
    fn local(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>>;
    /// The stamp of local row `key` now (no read recorded: a cache key).
    fn local_stamp(&self, key: &[u8]) -> u64;
    /// Held blob `id`'s bytes, opened, if held.
    fn blob(&mut self, id: &BlobId) -> Result<Option<Vec<u8>>>;
    /// The decode cache (`Core::decoded`).
    fn decoded(&mut self) -> &mut DecodedCommits;

    /// The blob of the stored record of commit `id`, decoded once per write of the record (the
    /// read noted either way).
    fn get_commit(&mut self, id: &CommitId) -> Result<Option<Arc<CommitBlob>>>;

    /// The stamp of commit `id`'s record (a cache key).
    fn commit_stamp(&self, id: &CommitId) -> u64 {
        self.local_stamp(&records::commit_key(id))
    }
}

impl Reads for Tx<'_> {
    fn st(&self) -> &State {
        &self.core.st
    }
    fn local(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        Ok(self.txn.get_local(key)?)
    }
    fn local_stamp(&self, key: &[u8]) -> u64 {
        self.txn.local_stamp(key)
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
}

impl Reads for Judge<'_, '_> {
    fn st(&self) -> &State {
        self.st()
    }
    fn local(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        Judge::local(self, key)
    }
    fn local_stamp(&self, key: &[u8]) -> u64 {
        self.local_stamp(key)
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
}

/// A reader's held blobs as a blob fetcher (`osis_blob::BlobFetch`), read only.
pub(crate) struct Fetch<'r, R: ?Sized>(pub &'r mut R);

impl<R: Reads + ?Sized> osis_blob::BlobFetch for Fetch<'_, R> {
    fn fetch(&mut self, id: &BlobId) -> std::result::Result<Vec<u8>, osis_blob::Error> {
        self.0.blob(id).ok().flatten().ok_or(osis_blob::Error::Missing)
    }
}
