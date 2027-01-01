//! Blob ciphertexts in the node's one store (`osis_store::Ciphertext`), behind the traits of
//! osis-blob (pages, chunks) and osis-commit (header-list chunk trees).

use osis_base::{Ak, BlobId, CommitId, Link, Tid, Time};
use osis_crypto::{CryptoRng, Secret32};
use osis_base::memo::Stamps;
use osis_store::{CipherTx, Ciphertext};
use std::collections::{BTreeMap, BTreeSet};

/// One engine transaction's blobs: the ciphertext store locked at the first use. What it holds is
/// written there at once; what it releases, forgets or makes again goes at its commit (`commit`),
/// so a step rolled back (`Tx::step`) keeps none of it. The two stores are parts of one file and
/// land together (`Engine::land`), so engine state never names a blob gone. A failed write to the
/// ciphertext store (which drops its open writes) fails the commit.
///
/// It is the one door to what the engine holds, so it stamps it (`Engine::blob_stamps`): a blob
/// by ID, read by `held`, `read` and `len`, changed by a hold or release here and again by its
/// undo.
///
/// Invariant: nothing of a blob the engine does not hold is read here, though the store keeps it for others: it comes and
/// goes with no word to the engine.
pub struct Cipher<'a> {
    src: &'a dyn Ciphertext,
    stamps: &'a Stamps,
    tx: Option<CipherTx<'a>>,
    /// Blobs this transaction newly held, in order.
    held: Vec<BlobId>,
    /// Blobs it releases at its commit.
    releases: BTreeSet<BlobId>,
    /// Changes to `releases`, undone by `rollback_to`: a release added (`true`) or one taken
    /// back by a hold.
    journal: Vec<(BlobId, bool)>,
    /// Blobs of the commits it forgot: the store's own logs of them go
    /// with the releases (`CipherStore::forgot`).
    forgot: Vec<BlobId>,
    /// Blobs the engine makes again from now on (`CipherStore::made`), with their lengths and
    /// whether in memory: their bytes go with the releases.
    made: BTreeMap<BlobId, (u64, bool)>,
    /// Changes to `made`, undone by `rollback_to`: a blob made (`None`), or unmade
    /// (`Some`: its length and whether in memory, made again).
    made_journal: Vec<(BlobId, Option<(u64, bool)>)>,
    /// A write to the ciphertext store failed: what it held so far may be gone.
    failed: bool,
    done: bool,
    /// Blob reads made (`Engine::check_index`: an open from the persisted index reads none).
    pub reads: u64,
}

/// A point `Cipher::rollback_to` goes back to.
#[derive(Clone, Copy)]
pub struct CipherMark(usize, usize, usize, usize);

impl<'a> Cipher<'a> {
    pub fn new(src: &'a dyn Ciphertext, stamps: &'a Stamps) -> Cipher<'a> {
        Cipher { src, stamps, tx: None, held: Vec::new(), releases: BTreeSet::new(), journal: Vec::new(), forgot: Vec::new(), made: BTreeMap::new(), made_journal: Vec::new(), failed: false, done: false, reads: 0 }
    }

    fn tx(&mut self) -> &mut CipherTx<'a> {
        let src = self.src;
        self.tx.get_or_insert_with(|| src.begin())
    }

    /// Whether a durable write of the ciphertext store failed, as this transaction's hold on it
    /// reads (no hold: it wrote nothing). Never takes the lock: sync may hold it while the engine
    /// runs a transaction that uses no blob.
    pub fn closed(&self) -> bool {
        self.tx.as_ref().is_some_and(|t| t.closed())
    }

    /// Whether the engine holds blob `id` (a release this transaction made counts).
    pub fn held(&mut self, id: &BlobId) -> crate::error::Result<bool> {
        self.stamps.read(id);
        Ok(!self.releases.contains(id) && self.tx().held(id)?)
    }

    /// Blob `id`'s bytes, if the engine holds it.
    pub fn get(&mut self, id: &BlobId) -> crate::error::Result<Option<Vec<u8>>> {
        self.read(id, 0, usize::MAX)
    }

    /// Bytes `offset..offset+len` of blob `id`.
    pub fn read(&mut self, id: &BlobId, offset: u64, len: usize) -> crate::error::Result<Option<Vec<u8>>> {
        self.reads += 1;
        match self.held(id)? {
            true => Ok(self.tx().read(id, offset, len)?),
            false => Ok(None),
        }
    }

    /// Blob `id`'s byte length, if the engine holds it, unread.
    pub fn len(&mut self, id: &BlobId) -> crate::error::Result<Option<u64>> {
        match self.held(id)? {
            true => Ok(self.tx().len(id)?),
            false => Ok(None),
        }
    }

    /// The engine holds `id` (`memory`: in memory only); whether it did not before.
    pub fn hold(&mut self, id: &BlobId, blob: Vec<u8>, memory: bool) -> crate::error::Result<bool> {
        if self.releases.remove(id) {
            // released and held again in one transaction: kept
            self.stamps.wrote(id, true);
            self.journal.push((*id, false));
            return Ok(false);
        }
        let r = self.tx().hold(id, blob, memory);
        self.failed |= r.is_err();
        let new = r?;
        if new {
            self.stamps.wrote(id, true);
            self.held.push(*id);
        }
        Ok(new)
    }

    /// The engine holds `id` no more (`memory`: memory data's work, a durable blob stays).
    pub fn release(&mut self, id: &BlobId, memory: bool) -> crate::error::Result<()> {
        if self.releases.contains(id) || memory && !self.tx().in_memory(id)? {
            return Ok(());
        }
        self.stamps.wrote(id, false);
        self.releases.insert(*id);
        self.journal.push((*id, true));
        Ok(())
    }

    /// Blob `id` of a commit forgotten: the store's own logs of
    /// it go at the commit (`CipherStore::forgot`).
    pub fn forgot(&mut self, id: &BlobId) {
        self.forgot.push(*id);
    }

    /// The engine makes blob `id` (`len` bytes; `memory`: a memory commit's) again from now on, from
    /// its seal (notes/engine-store.md, Blob seals): the store's bytes of it go at the commit
    /// (`CipherStore::made`).
    pub fn made(&mut self, id: &BlobId, len: u64, memory: bool) {
        self.stamps.wrote(id, false);
        self.made.insert(*id, (len, memory));
        self.made_journal.push((*id, None));
    }

    /// The engine makes blob `id` again no more: `bytes` (made a last time; `None`: gone here)
    /// are kept in the store's open transaction. One made in this transaction was never dropped.
    pub fn unmade(&mut self, id: &BlobId, bytes: Option<Vec<u8>>, len: u64, memory: bool) {
        self.stamps.wrote(id, true);
        if self.made.remove(id).is_some() {
            return;
        }
        let r = self.tx().unmade(id, bytes, memory);
        self.failed |= r.is_err();
        self.made_journal.push((*id, Some((len, memory))));
    }

    /// Blob `id`'s commit forgotten as never received (`CipherStore::unreceived`), in the store's
    /// open transaction.
    pub fn unreceived(&mut self, id: &BlobId) {
        let r = self.tx().unreceived(id);
        self.failed |= r.is_err();
    }

    /// Unit `s` is to be pulled anew from every source (`CipherStore::refetch`), written in the
    /// store's open transaction.
    pub fn refetch(&mut self, s: &crate::sync::Unit) {
        let r = self.tx().refetch(s);
        self.failed |= r.is_err();
    }

    /// Whether this transaction held, released or forgot anything (`Engine::read`'s check).
    pub fn changed(&self) -> bool {
        !self.held.is_empty() || !self.journal.is_empty() || !self.forgot.is_empty() || !self.made_journal.is_empty()
    }

    /// A point `rollback_to` goes back to.
    pub fn mark(&self) -> CipherMark {
        CipherMark(self.held.len(), self.journal.len(), self.forgot.len(), self.made_journal.len())
    }

    /// Releases what was newly held since `m` and undoes the releases made since.
    pub fn rollback_to(&mut self, m: CipherMark) {
        for (id, was) in self.journal.drain(m.1.min(self.journal.len())..).rev() {
            self.stamps.wrote(&id, true);
            match was {
                true => self.releases.remove(&id),
                false => self.releases.insert(id),
            };
        }
        self.forgot.truncate(m.2);
        for (id, was) in self.made_journal.drain(m.3.min(self.made_journal.len())..).rev() {
            self.stamps.wrote(&id, true);
            match was {
                None => drop(self.made.remove(&id)),
                // its bytes kept again stay: made again with the releases
                Some(x) => drop(self.made.insert(id, x)),
            }
        }
        let undo: Vec<BlobId> = self.held.drain(m.0.min(self.held.len())..).rev().collect();
        if let Some(t) = self.tx.as_mut() {
            for id in undo {
                self.stamps.wrote(&id, false);
                // a failure dropped the store's open writes: the commit fails
                self.failed |= t.release(&id).is_err();
            }
        }
    }

    /// Commits the ciphertext store's writes, what waited for the commit made first: the logs
    /// before the releases, as a blob goes once nothing names it.
    pub fn commit(&mut self) -> crate::error::Result<()> {
        if self.failed {
            return Err(crate::error::Error::Store(osis_store::Error::Broken));
        }
        self.done = true;
        let (forgot, releases, made) = (std::mem::take(&mut self.forgot), std::mem::take(&mut self.releases), std::mem::take(&mut self.made));
        if self.tx.is_none() && forgot.is_empty() && releases.is_empty() && made.is_empty() {
            return Ok(());
        }
        let t = self.tx();
        for id in &forgot {
            t.forgot(id)?;
        }
        for id in &releases {
            t.release(id)?;
        }
        for (id, (len, memory)) in &made {
            t.made(id, *len, *memory)?;
        }
        Ok(t.commit()?)
    }
}

impl Drop for Cipher<'_> {
    fn drop(&mut self) {
        if !self.done {
            self.rollback_to(CipherMark(0, 0, 0, 0));
        }
    }
}

/// Blobs of one transaction.
pub struct TxBlobs<'t, 'a> {
    pub blobs: &'t mut Cipher<'a>,
    memory: bool,
}

impl<'t, 'a> TxBlobs<'t, 'a> {
    /// `memory`: the transaction works on memory data (`Transaction::is_memory`).
    pub fn new(blobs: &'t mut Cipher<'a>, memory: bool) -> TxBlobs<'t, 'a> {
        TxBlobs { blobs, memory }
    }
}

impl osis_blob::BlobSink for TxBlobs<'_, '_> {
    fn put(&mut self, id: BlobId, blob: Vec<u8>) -> Result<(), osis_blob::Error> {
        self.blobs.hold(&id, blob, self.memory).map_err(|_| osis_blob::Error::Missing)?;
        Ok(())
    }
}

impl osis_blob::BlobFetch for TxBlobs<'_, '_> {
    fn fetch(&mut self, id: &BlobId) -> Result<Vec<u8>, osis_blob::Error> {
        self.blobs.get(id).ok().flatten().ok_or(osis_blob::Error::Missing)
    }
}

/// Header-list chunk trees (osis-commit's traits): frames under the given prefix inputs.
pub struct ListBlobs<'t, 'a, 'r> {
    pub blobs: TxBlobs<'t, 'a>,
    pub rng: &'r mut dyn CryptoRng,
}

impl osis_commit::BlobSink for ListBlobs<'_, '_, '_> {
    fn put(&mut self, prefix: &osis_commit::Prefix, plaintext: &[u8]) -> Result<(BlobId, [u8; 32]), osis_commit::Error> {
        let p = osis_blob::Prefix::new(prefix.salt, prefix.expiry.map(Time)).map_err(|_| osis_commit::Error::Storage("prefix"))?;
        let (key, blob) = osis_blob::frame(&p, plaintext, self.rng).map_err(|_| osis_commit::Error::Storage("frame"))?;
        let id = osis_blob::blob_id(&blob);
        osis_blob::BlobSink::put(&mut self.blobs, id, blob).map_err(|_| osis_commit::Error::Storage("blob"))?;
        Ok((id, *key.expose()))
    }
}

impl osis_commit::BlobSource for TxBlobs<'_, '_> {
    fn get(&mut self, link: &Link) -> Result<Vec<u8>, osis_commit::Error> {
        source_get(self.blobs, link)
    }
}

/// What reads the blobs the engine holds, read only, each read stamped: a transaction's
/// (`Cipher`) or a committed view's (`ViewBlobs`).
pub(crate) trait BlobRead {
    /// Whether the engine holds blob `id`.
    fn held(&mut self, id: &BlobId) -> crate::error::Result<bool>;
    /// Bytes `offset..offset+len` of blob `id`, if the engine holds it.
    fn read(&mut self, id: &BlobId, offset: u64, len: usize) -> crate::error::Result<Option<Vec<u8>>>;
    /// Blob `id`'s bytes.
    fn get(&mut self, id: &BlobId) -> crate::error::Result<Option<Vec<u8>>> {
        self.read(id, 0, usize::MAX)
    }
}

impl BlobRead for Cipher<'_> {
    fn held(&mut self, id: &BlobId) -> crate::error::Result<bool> {
        Cipher::held(self, id)
    }
    fn read(&mut self, id: &BlobId, offset: u64, len: usize) -> crate::error::Result<Option<Vec<u8>>> {
        Cipher::read(self, id, offset, len)
    }
}

/// A committed view's blobs (`osis_store::BlobView`), each read stamped as `Cipher` stamps it.
pub(crate) struct ViewBlobs<'v> {
    pub view: &'v dyn osis_store::BlobView,
    pub stamps: &'v Stamps,
}

impl BlobRead for ViewBlobs<'_> {
    fn held(&mut self, id: &BlobId) -> crate::error::Result<bool> {
        self.stamps.read(id);
        Ok(self.view.held(id)?)
    }
    fn read(&mut self, id: &BlobId, offset: u64, len: usize) -> crate::error::Result<Option<Vec<u8>>> {
        match self.held(id)? {
            true => Ok(self.view.read(id, offset, len)?),
            false => Ok(None),
        }
    }
}

/// The plaintext `link` names, from the blobs `blobs` holds (`osis_commit::BlobSource`).
pub(crate) fn source_get(blobs: &mut dyn BlobRead, link: &Link) -> Result<Vec<u8>, osis_commit::Error> {
    let blob = blobs.get(&link.blob).map_err(|_| osis_commit::Error::Storage("blob"))?.ok_or(osis_commit::Error::Missing)?;
    if osis_blob::blob_id(&blob) != link.blob {
        return Err(osis_commit::Error::Corrupt);
    }
    let (_, pt) = osis_blob::open(&blob, &Secret32::from_bytes(link.key)).map_err(|_| osis_commit::Error::Corrupt)?;
    Ok(pt)
}

impl crate::engine::Engine {
    /// Stores blob ciphertexts (pages, chunks, commit blobs) by ID.
    pub fn put_blobs(&mut self, blobs: Vec<(BlobId, Vec<u8>)>) -> crate::error::Result<()> {
        if blobs.is_empty() {
            return Ok(());
        }
        if !self.run(|tx| tx.store_blobs(blobs))?.is_empty() {
            self.blobs_stored();
        }
        Ok(())
    }


    /// After a transaction that stored a new blob (`Tx::store_blobs`) committed: what reads
    /// noted missing was re-delivered.
    pub fn blobs_stored(&mut self) {
        self.core.missed.clear();
    }

    /// A read of `tid`'s `ak` (its state, or with `entry` that commit's part) found a
    /// link whose blob is not held: the next blob stored re-delivers it to watches (`put_blobs`).
    pub fn missed_blob(&mut self, tid: Tid, ak: Ak, entry: Option<CommitId>) {
        self.core.missed.insert((tid, ak, entry));
    }

    /// Whether the engine holds blob `id`, as the last commit left the store: a stamped read of
    /// `id` alone, moved by its hold or release.
    pub fn holds_blob(&self, id: &BlobId) -> crate::error::Result<bool> {
        self.blob_stamps.read(id);
        Ok(self.blobs.view()?.held(id)?)
    }
}

impl crate::engine::Tx<'_> {
    /// Stores blob ciphertexts by ID (one not matching its ID, or held already, is skipped);
    /// those it stored. A new one re-delivers what reads noted missing (`Core::missed`):
    /// aspects as `Cause::Fetched`, history entries as `Event::Commits`; a read still missing
    /// a blob notes it again. The notes stay until `Engine::blobs_stored` clears them after the
    /// commit, so a rolled back transaction (its events discarded) loses none.
    pub fn store_blobs(&mut self, blobs: Vec<(BlobId, Vec<u8>)>) -> crate::error::Result<Vec<BlobId>> {
        let mut stored = Vec::new();
        let memory = self.txn.is_memory();
        for (id, b) in blobs {
            if osis_blob::blob_id(&b) == id && self.blobs.hold(&id, b, memory)? {
                stored.push(id);
            }
        }
        // the references of large values waiting for them (`refs::fetched`)
        if !stored.is_empty() {
            crate::engine::refs::fetched(self, &stored)?;
        }
        if !stored.is_empty() && !self.core.missed.is_empty() {
            let (mut changed, mut entries) = (Vec::new(), Vec::new());
            for (tid, ak, entry) in &self.core.missed {
                match entry {
                    None => changed.push((*tid, ak.clone())),
                    Some(c) => entries.push((*tid, ak.clone(), *c)),
                }
            }
            if !changed.is_empty() {
                self.core.events.queue(crate::events::Event::Changed { cause: crate::events::Cause::Fetched, changed });
            }
            self.core.commits_touched(entries);
        }
        Ok(stored)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use osis_base::memo::Memo;
    use osis_store::{BlobArea, MemoryBackend, MemoryRoot, Store, StoreConfig};

    /// notes/engine.md, Derived values: what is read of a blob partway through a transaction, released by memory data's work or
    /// by any, is what its commit leaves.
    #[test]
    fn a_release_reads_partway_as_after() {
        for memory in [true, false] {
            let mut rng = osis_crypto::OsRng;
            let store = Store::create(Box::new(MemoryBackend::new()), Box::new(MemoryRoot::new()), StoreConfig::default(), &mut rng).unwrap();
            let (area, stamps, b) = (BlobArea::new(store, Box::new(rng)), Stamps::default(), BlobId([1; 32]));
            let mut tx = Cipher::new(&*area, &stamps);
            tx.hold(&b, b"b".to_vec(), false).unwrap();
            tx.commit().unwrap();
            drop(tx);
            let memo: Memo<(), (bool, Option<Vec<u8>>)> = Memo::new("test blob");
            let read = |tx: &mut Cipher<'_>| Memo::get_in(&mut (tx, &memo), |c| c.1, &(), |c| Ok::<_, crate::Error>((c.0.held(&b)?, c.0.get(&b)?))).unwrap();
            let mut tx = Cipher::new(&*area, &stamps);
            tx.release(&b, memory).unwrap();
            let partway = read(&mut tx);
            tx.commit().unwrap();
            drop(tx);
            let mut tx = Cipher::new(&*area, &stamps);
            let fresh = (tx.held(&b).unwrap(), tx.get(&b).unwrap());
            assert_eq!(fresh.0, memory, "memory data's work leaves a durable blob");
            assert_eq!((partway, read(&mut tx)), (fresh.clone(), fresh), "memory {memory}");
        }
    }
}
