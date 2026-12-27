//! The node's one store of ciphertext (notes/sync-store.md): the blob ciphertexts the
//! engine writes and reads live in a store beside the engine's, a part of the same file
//! (`Store::create_parts`), shared with what that store keeps for others, so a blob is held once. An engine
//! transaction touching blobs locks it (`Ciphertext::begin`), and what the two commit lands
//! together (`Ciphertext::land`).
//!
//! `BlobArea` is the plain one, a store of blobs only, for an engine with no node (tests).

use crate::backend::lock;
use crate::{Error, Store, Suspended};
use osis_base::BlobId;
use std::any::Any;
use std::sync::{Arc, Mutex, MutexGuard};

/// A store of blob ciphertexts an engine shares (`Engine::open`): a `Mutex` of a `CipherStore`.
pub trait Ciphertext: Send + Sync + Any {
    /// The store locked for one engine transaction. Dropped uncommitted, it undoes nothing the
    /// engine journaled itself (`CipherStore::release` of what it held) but aborts its durable
    /// writes.
    fn begin(&self) -> CipherTx<'_>;

    /// Lands what this store and `engine`, the engine's, committed since the file stages
    /// (`Store::land`).
    fn land(&self, engine: &mut Store, rng: &mut dyn osis_crypto::CryptoRngCore) -> Result<(), Error>;

    /// The blobs as the last commit left them (`BlobView`), for reads that take no lock the
    /// engine's transactions hold. Taken between engine transactions.
    fn view(&self) -> Result<Arc<dyn BlobView>, Error>;

    /// Tests only: a copy of this store inside a world copy (`osis_base::copying::remap`: every
    /// holder of this handle gets the same copy), on `clock` where the store keeps time.
    #[doc(hidden)]
    fn test_copy(self: Arc<Self>, clock: Arc<dyn osis_base::Clock>) -> Result<Arc<dyn Ciphertext>, Error>;
}

/// A store of blob ciphertexts as one commit left it, read only (`Ciphertext::view`): later
/// transactions leave it as it was. Its reads take no lock the store's transactions hold.
pub trait BlobView: Send + Sync {
    /// Whether the engine held blob `id`.
    fn held(&self, id: &BlobId) -> Result<bool, Error>;
    /// Bytes `offset..offset+len` of blob `id`, held by the engine or not.
    fn read(&self, id: &BlobId, offset: u64, len: usize) -> Result<Option<Vec<u8>>, Error>;
    /// Blob `id`'s byte length, held by the engine or not.
    fn len(&self, id: &BlobId) -> Result<Option<u64>, Error>;
}

/// A store that can be an engine's ciphertext store, behind a `Mutex` (`Ciphertext`), locked
/// for one engine transaction at a time (`CipherTx`). Blobs the engine holds stay until it
/// releases them; others (what the store keeps for others) may be read too.
pub trait CipherStore: Send + Any {
    /// The store itself (`Ciphertext::land`).
    fn store(&mut self) -> &mut Store;
    /// Whether a durable write of the store failed (`Store::closed`): it is closed until opened
    /// again.
    fn closed(&self) -> bool;
    /// Whether the engine holds blob `id`.
    fn held(&mut self, id: &BlobId) -> Result<bool, Error>;
    /// The store as its last commit left it (`Ciphertext::view`), no transaction open.
    fn view(&mut self) -> Result<Arc<dyn BlobView>, Error>;
    /// Bytes `offset..offset+len` of blob `id`, held by the engine or not.
    fn read(&mut self, id: &BlobId, offset: u64, len: usize) -> Result<Option<Vec<u8>>, Error>;
    /// Blob `id`'s byte length, held by the engine or not, without reading it.
    fn len(&mut self, id: &BlobId) -> Result<Option<u64>, Error>;
    /// The engine holds `id` with bytes `blob` (stored unless held already; `memory`: in memory
    /// only, never on disk); whether it did not before.
    fn hold(&mut self, id: &BlobId, blob: Vec<u8>, memory: bool) -> Result<bool, Error>;
    /// The engine holds `id` no more: its bytes go once nothing else keeps them. `memory`: the
    /// transaction works on memory data, so a durable blob stays.
    fn release(&mut self, id: &BlobId, memory: bool) -> Result<(), Error>;
    /// The engine forgot blob `id` with its commit: what the store logged of it
    /// as the engine's own goes. A store of blobs only logs nothing.
    fn forgot(&mut self, id: &BlobId) -> Result<(), Error> {
        let _ = id;
        Ok(())
    }
    /// The engine forgot blob `id`'s commit as never received (spec/sync-judgement.md §4 Dropped
    /// bodies): what the store keeps out of it as the engine's own drop ends, in this transaction.
    /// A store of blobs only keeps nothing out.
    fn unreceived(&mut self, id: &BlobId) -> Result<(), Error> {
        let _ = id;
        Ok(())
    }
    /// Unit `s` is to be pulled anew from every source, durably in this transaction: a strong
    /// in its sync unit reaches a thing whose record the engine does not hold (spec/sync-judgement.md
    /// §4 Dropped bodies). A store of blobs only syncs nothing.
    fn refetch(&mut self, s: &osis_blob::Unit) -> Result<(), Error> {
        let _ = s;
        Ok(())
    }
    /// The engine makes blob `id` (`len` bytes long) again whenever asked (a commit blob from its
    /// seal, notes/engine-store.md, Blob seals): the store keeps no bytes of it but those the engine holds,
    /// and counts it held. A store of blobs only keeps its bytes.
    fn made(&mut self, id: &BlobId, len: u64, memory: bool) -> Result<(), Error> {
        let _ = (id, len, memory);
        Ok(())
    }
    /// The engine makes blob `id` again no more: `bytes`, made a last time, are kept where
    /// anything else names it (`None`: the blob is gone here, its entries held without bytes).
    fn unmade(&mut self, id: &BlobId, bytes: Option<Vec<u8>>, memory: bool) -> Result<(), Error> {
        let _ = (id, bytes, memory);
        Ok(())
    }
    /// Commits this transaction's writes.
    fn commit(&mut self) -> Result<(), Error>;
    /// Drops what this transaction wrote.
    fn abort(&mut self);
    /// Tests only: every key the store's tree yields, its open writes committed first.
    #[doc(hidden)]
    fn forensic_keys(&mut self) -> Result<Vec<[u8; 32]>, Error>;
    /// Tests only: an exact copy, on `clock` where it keeps time.
    #[doc(hidden)]
    fn test_copy(&self, clock: Arc<dyn osis_base::Clock>) -> Result<Self, Error>
    where
        Self: Sized;
}

/// Tests only: `store`'s copy inside a world copy (`osis_base::copying::remap`), so every holder
/// of one store (a node's engine and its sync) shares one copy.
#[doc(hidden)]
pub fn test_copy_shared<T: CipherStore>(store: &Arc<Mutex<T>>, clock: Arc<dyn osis_base::Clock>) -> Result<Arc<Mutex<T>>, Error> {
    if let Some(c) = osis_base::copying::found(store) {
        return Ok(c);
    }
    let copy = lock(store).test_copy(clock)?;
    Ok(osis_base::copying::remap(store, move |_| Mutex::new(copy)))
}

impl<T: CipherStore> Ciphertext for Mutex<T> {
    fn begin(&self) -> CipherTx<'_> {
        let m: &Mutex<dyn CipherStore> = self;
        CipherTx { g: lock(m), done: false }
    }

    fn land(&self, engine: &mut Store, rng: &mut dyn osis_crypto::CryptoRngCore) -> Result<(), Error> {
        Store::land(&mut [engine, lock(self).store()], rng)
    }

    fn view(&self) -> Result<Arc<dyn BlobView>, Error> {
        lock(self).view()
    }

    fn test_copy(self: Arc<Self>, clock: Arc<dyn osis_base::Clock>) -> Result<Arc<dyn Ciphertext>, Error> {
        let copy: Arc<Mutex<T>> = test_copy_shared(&self, clock)?;
        Ok(copy)
    }
}

/// One engine transaction's hold on the ciphertext store (`Ciphertext::begin`): the store's
/// operations. Dropped uncommitted, it aborts the store's writes.
pub struct CipherTx<'a> {
    g: MutexGuard<'a, dyn CipherStore>,
    done: bool,
}

impl std::ops::Deref for CipherTx<'_> {
    type Target = dyn CipherStore;
    fn deref(&self) -> &Self::Target {
        &*self.g
    }
}

impl std::ops::DerefMut for CipherTx<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut *self.g
    }
}

impl CipherTx<'_> {
    /// Commits this transaction's writes.
    pub fn commit(&mut self) -> Result<(), Error> {
        self.done = true;
        self.g.commit()
    }
}

impl Drop for CipherTx<'_> {
    fn drop(&mut self) {
        if !self.done {
            self.g.abort();
        }
    }
}

/// A store of blob ciphertexts only, the engine their one holder: an engine with no node.
pub struct BlobArea {
    store: Store,
    rng: Box<dyn osis_crypto::NodeRng>,
    open: Option<Suspended>,
    mem: imbl::OrdMap<BlobId, Arc<Vec<u8>>>,
}

/// A `BlobArea` as one commit left it (`Ciphertext::view`).
struct AreaView {
    store: crate::StoreView,
    mem: imbl::OrdMap<BlobId, Arc<Vec<u8>>>,
}

impl BlobView for AreaView {
    fn held(&self, id: &BlobId) -> Result<bool, Error> {
        Ok(self.read(id, 0, 0)?.is_some())
    }
    fn read(&self, id: &BlobId, offset: u64, len: usize) -> Result<Option<Vec<u8>>, Error> {
        if let Some(b) = self.mem.get(id) {
            return Ok(Some(crate::backend::blob_slice(b, offset, len)));
        }
        self.store.read(|t| t.read_blob(id, offset, len))
    }
    fn len(&self, id: &BlobId) -> Result<Option<u64>, Error> {
        if let Some(b) = self.mem.get(id) {
            return Ok(Some(b.len() as u64));
        }
        self.store.read(|t| t.blob_len(id))
    }
}

impl BlobArea {
    pub fn new(store: Store, rng: Box<dyn osis_crypto::NodeRng>) -> Arc<Mutex<BlobArea>> {
        Arc::new(Mutex::new(BlobArea { store, rng, open: None, mem: imbl::OrdMap::new() }))
    }

    fn run<R>(&mut self, f: impl FnOnce(&mut crate::Transaction<'_>) -> Result<R, Error>) -> Result<R, Error> {
        let BlobArea { store, rng, open, .. } = self;
        let mut t = match open.take() {
            Some(s) => store.resume(s, &mut **rng),
            None => store.transaction(&mut **rng)?,
        };
        let r = f(&mut t);
        *open = Some(t.suspend()?);
        r
    }
}

impl CipherStore for BlobArea {
    fn closed(&self) -> bool {
        self.store.closed()
    }

    fn store(&mut self) -> &mut Store {
        &mut self.store
    }

    fn held(&mut self, id: &BlobId) -> Result<bool, Error> {
        Ok(self.read(id, 0, 0)?.is_some())
    }

    fn view(&mut self) -> Result<Arc<dyn BlobView>, Error> {
        Ok(Arc::new(AreaView { store: self.store.view()?, mem: self.mem.clone() }))
    }

    fn read(&mut self, id: &BlobId, offset: u64, len: usize) -> Result<Option<Vec<u8>>, Error> {
        if let Some(b) = self.mem.get(id) {
            return Ok(Some(crate::backend::blob_slice(b, offset, len)));
        }
        self.run(|t| t.read_blob(id, offset, len))
    }

    fn len(&mut self, id: &BlobId) -> Result<Option<u64>, Error> {
        if let Some(b) = self.mem.get(id) {
            return Ok(Some(b.len() as u64));
        }
        self.run(|t| t.blob_len(id))
    }

    fn hold(&mut self, id: &BlobId, blob: Vec<u8>, memory: bool) -> Result<bool, Error> {
        if self.held(id)? {
            return Ok(false);
        }
        if memory {
            self.mem.insert(*id, Arc::new(blob));
        } else {
            self.run(|t| t.put_blob(id, blob))?;
        }
        Ok(true)
    }

    fn release(&mut self, id: &BlobId, memory: bool) -> Result<(), Error> {
        if self.mem.remove(id).is_none() && !memory {
            self.run(|t| {
                t.delete_blob(id);
                Ok(())
            })?;
        }
        Ok(())
    }

    fn commit(&mut self) -> Result<(), Error> {
        let BlobArea { store, rng, open, .. } = self;
        let Some(s) = open.take() else { return Ok(()) };
        store.resume(s, &mut **rng).commit()
    }

    fn abort(&mut self) {
        // a suspended transaction dropped aborts
        self.open = None;
    }

    fn forensic_keys(&mut self) -> Result<Vec<[u8; 32]>, Error> {
        self.commit()?;
        self.store.forensic_keys()
    }

    fn test_copy(&self, _clock: Arc<dyn osis_base::Clock>) -> Result<BlobArea, Error> {
        Ok(BlobArea { store: self.store.test_copy()?, rng: self.rng.test_copy(), open: self.open.as_ref().map(Suspended::test_copy), mem: self.mem.clone() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory() -> Result<Arc<Mutex<BlobArea>>, Error> {
        let mut rng = osis_crypto::OsRng;
        let store = Store::create(Box::new(crate::MemoryBackend::new()), Box::new(crate::MemoryRoot::new()), crate::StoreConfig::default(), &mut rng)?;
        Ok(BlobArea::new(store, Box::new(rng)))
    }

    /// notes/committed-views.md, The store view: a blob read on a view takes no lock an
    /// engine transaction holds, and reads the blobs as the commit before the view left them.
    #[test]
    fn a_view_reads_while_a_transaction_holds_the_store() {
        let area = memory().unwrap();
        let (a, b) = (BlobId([1; 32]), BlobId([2; 32]));
        {
            let mut t = area.begin();
            t.hold(&a, b"a".to_vec(), false).unwrap();
            t.commit().unwrap();
        }
        let v = area.view().unwrap();
        let mut t = area.begin();
        t.hold(&b, b"b".to_vec(), false).unwrap();
        t.release(&a, false).unwrap();
        // the transaction holds the store's lock: a read through it would wait forever
        assert_eq!(v.read(&a, 0, usize::MAX).unwrap(), Some(b"a".to_vec()));
        assert!(v.held(&a).unwrap() && !v.held(&b).unwrap());
        t.commit().unwrap();
        drop(t);
        assert!(v.held(&a).unwrap(), "a view keeps what its commit held");
        let now = area.view().unwrap();
        assert!(!now.held(&a).unwrap() && now.held(&b).unwrap());
    }
}
