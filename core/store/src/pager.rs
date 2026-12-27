//! Encrypted units on key trees (notes/local-store.md, Key tree).
//!
//! A store file (`File`: a backend and an erasable root) holds one or more parts, each a set of
//! units under a key tree of its own (`Pager`). A unit is a byte string addressed by a slot
//! number. Each version of a unit is a backend row `u part slot ver` encrypted under its own random
//! key. Unit keys sit in the leaves of an `arity`-ary tree with as many levels as the slots
//! allocated so far need (`height`); a tree node lists its present children as `(index, key, ver)`
//! and is a row `n part level index ver` encrypted under its own key, held by its parent. The top
//! row holds the top node and meta of every part, encrypted under the root key from
//! `RootStorage`: one row, so what the parts land together is there whole or not at all.
//!
//! A committed transaction is staged: later ones build on it in memory (`Pager::staged`). Landing
//! (`Pager::land`) writes what the parts staged at once, under new row versions, so the landed
//! trees stay readable until the commit point. Without erasure that is one backend batch that
//! writes the new top row and the pointer row `r` and deletes the superseded rows. With erasure
//! (a shredded write or delete) every touched node on a shredded path, the top included, gets a
//! fresh key: batch A writes the new rows, a journal and the pending pointer `p`; the new root
//! record is stored (the commit point, and the moment the old keys become unrecoverable); batch B
//! moves `r`, deletes old rows and the journal. Open finishes or rolls back from the journal.
//! Large transactions spill unit rows early under journal rows; their keys stay in memory.

use crate::btree::Page;
use crate::backend::{Backend, BackendError, BackendView, WriteBatch, lock};
use crate::codec::{R, W};
use crate::root::{RootRecord, RootStorage};
use crate::Error;
use imbl::{OrdMap, OrdSet};
use osis_base::BlobId;
use osis_crypto::aead::{self, NONCE_LEN, TAG_LEN};
use osis_crypto::{CryptoRngCore, Secret32, Zeroizing, padme};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// Shape and budgets. `arity` and `page_max` are fixed when the store is created (stored in the
/// meta); the rest are per open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoreConfig {
    /// Children per key tree node (256: a full node is about 11 KB). The tree has as many
    /// levels as its slots need (`height`).
    pub arity: u32,
    /// Target maximum encoded size of a table page (B-tree node).
    pub page_max: usize,
    /// Unspilled bytes a transaction holds in memory before writing rows early.
    pub spill_bytes: usize,
    /// Decrypted tree nodes kept in memory before the cache is emptied.
    pub node_cache: usize,
    /// Decrypted unit bytes kept in memory before the cache is emptied.
    pub unit_cache_bytes: usize,
    /// Ended node-log incarnations kept, oldest evicted (`INCARNATIONS_KEPT`).
    pub incarnations_kept: usize,
}

impl Default for StoreConfig {
    fn default() -> StoreConfig {
        StoreConfig { arity: 256, page_max: 8 * 1024, spill_bytes: 16 << 20, node_cache: 4096, unit_cache_bytes: 16 << 20, incarnations_kept: crate::INCARNATIONS_KEPT }
    }
}

impl StoreConfig {
    /// An error for a shape outside 2..=65536 children or pages below 64 bytes.
    fn validate(&self) -> Result<(), Error> {
        if !(2..=65536).contains(&self.arity) || self.page_max < 64 {
            return Err(Error::Misuse("config"));
        }
        Ok(())
    }
}

/// Levels of a key tree whose slots are `0..slots`: the fewest whose leaves cover them, at least
/// one (the top). Slots are never reused, so a tree only grows, one level per `arity` times the
/// slots, and a write rewrites a path no longer than the store needs.
fn height(arity: u32, slots: u64) -> u32 {
    let (mut h, mut cover) = (1, u64::from(arity));
    while cover < slots {
        cover = cover.saturating_mul(u64::from(arity));
        h += 1;
    }
    h
}

const ROW_R: &[u8] = b"r";
const ROW_P: &[u8] = b"p";
const JOURNAL: u8 = b'j';
/// Journal index of a rotation's final record (spill records count up from 0).
const FINAL: u32 = u32::MAX;

fn unit_row(part: u8, slot: u64, ver: u64) -> Vec<u8> {
    W::new().u8(b'u').u8(part).u64(slot).u64(ver).take()
}
fn node_row(part: u8, level: u32, idx: u64, ver: u64) -> Vec<u8> {
    W::new().u8(b'n').u8(part).u8(level as u8).u64(idx).u64(ver).take()
}
fn top_row(ver: u64) -> Vec<u8> {
    W::new().u8(b't').u64(ver).take()
}
fn journal_row(ver: u64, k: u32) -> Vec<u8> {
    W::new().u8(JOURNAL).u64(ver).u32(k).take()
}

#[derive(Clone)]
struct Entry {
    key: Secret32,
    ver: u64,
}

#[derive(Clone, Default)]
struct Node {
    entries: BTreeMap<u32, Entry>,
}

impl Node {
    /// Its encoded length: sized up front, a buffer holding keys is never reallocated (a
    /// reallocation frees a copy unwiped).
    fn len(&self) -> usize {
        4 + self.entries.len() * (4 + 32 + 8)
    }
    fn encode(&self, w: &mut W) {
        w.u32(self.entries.len() as u32);
        for (i, e) in &self.entries {
            w.u32(*i).raw(e.key.expose()).u64(e.ver);
        }
    }
    fn decode(r: &mut R, arity: u32) -> Result<Node, Error> {
        let n = r.u32()?;
        let mut entries = BTreeMap::new();
        for _ in 0..n {
            let i = r.u32()?;
            let key = Secret32::from_bytes(r.array()?);
            let ver = r.u64()?;
            if i >= arity || entries.insert(i, Entry { key, ver }).is_some() {
                return Err(Error::Corrupt("tree node"));
            }
        }
        Ok(Node { entries })
    }
}

/// A part's state kept in the top row, beside its top node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Meta {
    pub next_slot: u64,
    /// Slot of the catalog table's root page.
    pub catalog: u64,
    /// This open of the store has drawn its node log incarnation (nodelog.rs). Never encoded, so
    /// false after every open; carried in the transaction like the rest, so a transaction that
    /// draws and aborts, suspended or not, leaves it undrawn.
    pub log_drawn: bool,
}

/// The top row: the file's shape and next version, then each part's meta and top node.
struct Tops {
    arity: u32,
    page_max: u32,
    next_ver: u64,
    parts: Vec<(Meta, Arc<Node>)>,
}

impl Tops {
    fn encode(&self) -> Zeroizing<Vec<u8>> {
        let len = 3 * 4 + 8 + self.parts.iter().map(|(_, n)| 2 * 8 + n.len()).sum::<usize>();
        let mut w = W(Vec::with_capacity(len));
        w.u32(self.arity).u32(self.page_max).u64(self.next_ver).u32(self.parts.len() as u32);
        for (m, n) in &self.parts {
            w.u64(m.next_slot).u64(m.catalog);
            n.encode(&mut w);
        }
        debug_assert_eq!(w.0.len(), len);
        Zeroizing::new(w.0)
    }
    fn decode(b: &[u8]) -> Result<Tops, Error> {
        let mut r = R::new(b);
        let (arity, page_max, next_ver) = (r.u32()?, r.u32()?, r.u64()?);
        let parts = (0..r.u32()?).map(|_| {
            let meta = Meta { next_slot: r.u64()?, catalog: r.u64()?, log_drawn: false };
            Ok((meta, Arc::new(Node::decode(&mut r, arity)?)))
        }).collect::<Result<Vec<_>, Error>>()?;
        r.end()?;
        Ok(Tops { arity, page_max, next_ver, parts })
    }
}

/// Least padded plaintext of a unit row (class M): units below it all show this one length, so
/// a small page's version lengths say nothing; Padmé's class width reaches 32 bytes here. 0:
/// small units leak their length to within Padmé's few bytes; infinity: every unit this big.
const UNIT_MIN: usize = 512;

/// Padded plaintext length of a row: Padmé of `len + 1` (spec/wire.md §5), units at least
/// `UNIT_MIN`. Tree, top and journal rows hold keys and row names only: their lengths count
/// entries, which the row names show anyway.
fn padded_len(row: &[u8], len: usize) -> usize {
    let p = padme(len.saturating_add(1));
    if row.first() == Some(&b'u') { p.max(UNIT_MIN) } else { p }
}

/// `nonce || AEAD(key, AD row, plaintext || 0x80 || zeros)` up to `padded_len`.
fn seal(key: &Secret32, row: &[u8], plaintext: &[u8], rng: &mut dyn CryptoRngCore) -> Result<Vec<u8>, Error> {
    let len = NONCE_LEN + padded_len(row, plaintext.len());
    // `nonce || padded plaintext`, sealed in place: once sealed it holds no plaintext, so unlike
    // a padded copy it needs no wipe (`Zeroizing` byte by byte was half of a seal's work)
    let mut out = Vec::with_capacity(len + TAG_LEN);
    out.extend_from_slice(&[0; NONCE_LEN]);
    out.extend_from_slice(plaintext);
    out.push(0x80);
    out.resize(len, 0);
    match aead::seal_drawn(key.expose(), row, &mut out, rng) {
        Ok(()) => Ok(out),
        Err(_) => {
            drop(Zeroizing::new(out));
            Err(Error::Misuse("unit too large"))
        }
    }
}

/// Opens and unpads a row; the padded length must be `padded_len`'s.
fn open(key: &Secret32, row: &[u8], value: &[u8]) -> Result<Vec<u8>, Error> {
    let (nonce, ct) = value.split_first_chunk::<NONCE_LEN>().ok_or(Error::Corrupt("row"))?;
    let mut plain = aead::open(key.expose(), nonce, row, ct).map_err(|_| Error::Corrupt("row decryption"))?;
    let end = plain.iter().rposition(|&b| b != 0).ok_or(Error::Corrupt("row padding"))?;
    if plain.get(end) != Some(&0x80) || padded_len(row, end) != plain.len() {
        return Err(Error::Corrupt("row padding"));
    }
    plain.truncate(end);
    Ok(plain)
}

/// A journal record: rows and blobs a transaction wrote (deleted on rollback) and, for the
/// final record, rows and blobs to delete once committed.
#[derive(Default)]
struct Journal {
    new_rows: Vec<Vec<u8>>,
    new_blobs: Vec<BlobId>,
    old_rows: Vec<Vec<u8>>,
    old_blobs: Vec<BlobId>,
}

impl Journal {
    fn encode(&self) -> Vec<u8> {
        let mut w = W::new();
        for list in [&self.new_rows, &self.old_rows] {
            w.u32(list.len() as u32);
            for r in list {
                w.bytes(r);
            }
        }
        for list in [&self.new_blobs, &self.old_blobs] {
            w.u32(list.len() as u32);
            for b in list {
                w.raw(&b.0);
            }
        }
        w.0
    }
    fn decode(b: &[u8]) -> Result<Journal, Error> {
        let mut r = R::new(b);
        let rows = |r: &mut R| -> Result<Vec<Vec<u8>>, Error> { (0..r.u32()?).map(|_| r.bytes().map(<[u8]>::to_vec)).collect() };
        let new_rows = rows(&mut r)?;
        let old_rows = rows(&mut r)?;
        let blobs = |r: &mut R| -> Result<Vec<BlobId>, Error> { (0..r.u32()?).map(|_| r.array().map(BlobId)).collect() };
        let new_blobs = blobs(&mut r)?;
        let old_blobs = blobs(&mut r)?;
        r.end()?;
        Ok(Journal { new_rows, new_blobs, old_rows, old_blobs })
    }

    /// Adds to `batch` the deletes that settle this record: what its transaction superseded
    /// once committed (`committed`), else what it wrote.
    fn settle(&self, committed: bool, batch: &mut WriteBatch) {
        let (rows, blobs) = if committed { (&self.old_rows, &self.old_blobs) } else { (&self.new_rows, &self.new_blobs) };
        rows.iter().for_each(|r| batch.delete(r.clone()));
        blobs.iter().for_each(|b| batch.delete_blob(*b));
    }
}

/// Deletes what the journal records under `prefix` say was written, and the records.
fn rollback(backend: &mut dyn Backend, prefix: &[u8]) -> Result<(), Error> {
    loop {
        let journals = backend.scan_prefix(prefix, 256)?;
        if journals.is_empty() {
            return Ok(());
        }
        let mut batch = WriteBatch::new();
        for (k, v) in journals {
            Journal::decode(&v)?.settle(false, &mut batch);
            batch.delete(k);
        }
        backend.commit(batch)?;
    }
}

/// A backend write's sync failed: what the backend reads may not be on disk, and nothing written
/// on top of it is known durable either, so its outcome stays unknown. (A root store whose sync
/// failed is not this: `RootStorage::repair` writes the record again.)
fn unsynced(e: &Error) -> bool {
    matches!(e, Error::Backend(BackendError::Unsynced))
}

fn pointer(epoch: u64, ver: u64) -> Vec<u8> {
    W::new().u64(epoch).u64(ver).take()
}
fn read_pointer(b: &[u8]) -> Result<(u64, u64), Error> {
    let mut r = R::new(b);
    let p = (r.u64()?, r.u64()?);
    r.end()?;
    Ok(p)
}

/// A unit's state inside a transaction.
#[derive(Clone)]
enum DirtyUnit {
    /// Written as bytes; `page`: those bytes decoded, when read as a table page.
    Plain { data: Arc<Vec<u8>>, shred: bool, page: Option<Arc<Page>> },
    /// A table page written, encoded (`len` bytes) only where its bytes are needed (a spill, the
    /// commit, a read of its bytes): a transaction changing one page many times encodes it once.
    Page { page: Arc<Page>, len: usize, shred: bool },
    /// A table page out for change (`txn_take_page`) until written back. Every table operation
    /// that takes a page writes it back or deletes it, so only one that failed part way leaves
    /// one: reading it fails, and so does the commit.
    Taken { shred: bool },
    /// Written early as row `u slot ver` under `key` (memory only until commit).
    Spilled { key: Secret32, shred: bool },
    Deleted { shred: bool },
}

impl DirtyUnit {
    fn shred(&self) -> bool {
        match self {
            DirtyUnit::Plain { shred, .. } | DirtyUnit::Page { shred, .. } | DirtyUnit::Taken { shred } | DirtyUnit::Spilled { shred, .. } | DirtyUnit::Deleted { shred } => *shred,
        }
    }

    /// Its unspilled bytes (`Dirty::plain_bytes`).
    fn plain_len(&self) -> usize {
        match self {
            DirtyUnit::Plain { data, .. } => data.len(),
            DirtyUnit::Page { len, .. } => *len,
            DirtyUnit::Taken { .. } | DirtyUnit::Spilled { .. } | DirtyUnit::Deleted { .. } => 0,
        }
    }

    /// Its bytes, if written in this transaction and not spilled.
    fn plain(&self) -> Option<std::borrow::Cow<'_, [u8]>> {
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
struct Staged<K, V>(OrdMap<K, V>);

impl<K, V> Default for Staged<K, V> {
    fn default() -> Staged<K, V> {
        Staged(OrdMap::new())
    }
}

impl<K: Ord + Clone, V: Clone> Staged<K, V> {
    fn get(&self, k: &K) -> Option<&V> {
        self.0.get(k)
    }
    fn get_mut(&mut self, k: &K) -> Option<&mut V> {
        self.0.get_mut(k)
    }
    fn insert(&mut self, k: K, v: V) -> Option<V> {
        self.0.insert(k, v)
    }
    fn remove(&mut self, k: &K) -> Option<V> {
        self.0.remove(k)
    }
    /// Every row, in key order.
    fn walk(&self) -> impl Iterator<Item = (&K, &V)> {
        osis_base::costs::count("store: staged rows walked", self.0.len() as u64);
        self.0.iter()
    }
    fn take(self) -> impl Iterator<Item = (K, V)> {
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
    ver: Option<u64>,
    pub meta: Meta,
    units: Staged<u64, DirtyUnit>,
    plain_bytes: usize,
    /// Blobs written (`Some`) or deleted (`None`), the last change of each.
    blobs: Staged<BlobId, Option<Arc<Vec<u8>>>>,
    /// Spill journal records written (`0..spills`).
    spills: u32,
    /// Slots changed after spilling: their spilled row is rewritten at the next spill or the
    /// landing, or deleted there if the slot is then deleted.
    dead_spills: OrdSet<u64>,
    /// Changes made (`Transaction::wrote`): equal at two times, nothing changed between.
    changes: u64,
    /// Savepoints open: while any is, nothing spills (a rollback to one restores memory only).
    open: usize,
    /// Pages out for change (`DirtyUnit::Taken`), counted, so that a commit walks no unit (`Staged`).
    taken: usize,
}

/// A savepoint of a transaction's changes (`Dirty::mark`).
pub(crate) struct DirtyMark(Dirty);

impl Dirty {
    /// Changes made so far, those staged before the transaction included.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// Sets a slot's state, keeping `plain_bytes`, `taken` and `dead_spills`.
    fn set_unit(&mut self, slot: u64, u: DirtyUnit) {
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

    fn set_blob(&mut self, id: BlobId, b: Option<Vec<u8>>) {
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

/// Finishes or rolls back an interrupted landing and loads the landed state: (epoch, root key,
/// top version, tops). The stored shape overrides `cfg`'s.
fn recover(backend: &mut dyn Backend, root: &mut dyn RootStorage, cfg: &mut StoreConfig) -> Result<(u64, Secret32, u64, Tops), Error> {
    root.repair().map_err(Error::Root)?;
    let Some(rec) = root.load().map_err(Error::Root)? else {
        return Err(if backend.get(ROW_R)?.is_some() { Error::RootGone } else { Error::NoStore });
    };
    if let Some(p) = backend.get(ROW_P)? {
        let (p_epoch, p_ver) = read_pointer(&p)?;
        // the root record stored was the commit point: finish, else roll back
        let committed = p_epoch == rec.epoch;
        let mut batch = WriteBatch::new();
        for (k, v) in backend.scan_prefix(&W::new().u8(JOURNAL).u64(p_ver).u32(FINAL).0, usize::MAX)? {
            Journal::decode(&v)?.settle(committed, &mut batch);
            batch.delete(k);
        }
        if committed {
            batch.put(ROW_R.to_vec(), pointer(p_epoch, p_ver));
        }
        batch.delete(ROW_P.to_vec());
        backend.commit(batch)?;
    }
    // Journals left by spills that never landed (a landing deletes its own).
    rollback(backend, &[JOURNAL])?;
    let (epoch, ver) = read_pointer(&backend.get(ROW_R)?.ok_or(Error::RowsGone)?)?;
    if epoch != rec.epoch {
        return Err(Error::Apart);
    }
    let row = top_row(ver);
    let v = backend.get(&row)?.ok_or(Error::Corrupt("top node missing"))?;
    let tops = Tops::decode(&Zeroizing::new(open(&rec.key, &row, &v)?))?;
    cfg.arity = tops.arity;
    cfg.page_max = tops.page_max as usize;
    cfg.validate()?;
    Ok((epoch, rec.key, ver, tops))
}

/// A unit's plain bytes and, where it was read or written as a table page, the page decoded.
type CachedUnit = (Vec<u8>, Option<Arc<Page>>);

/// A store file, shared by its parts' pagers.
pub(crate) struct File {
    /// A durable write failed: the file is closed, and every call of every part fails `Broken`
    /// until it is opened again, which reads what the disk holds (notes/local-store.md, Failed
    /// writes).
    closed: AtomicBool,
    /// Commits are staged and nothing lands until `Pager::land` (`Store::stage`).
    staging: AtomicBool,
    at: Mutex<Landed>,
}

/// A file's backend and root, and what the last landing left there.
struct Landed {
    backend: Box<dyn Backend>,
    root: Box<dyn RootStorage>,
    epoch: u64,
    root_key: Secret32,
    top_ver: u64,
    /// Next version (`Dirty::ver`): never repeats within a session, those of transactions that
    /// spilled and aborted included.
    next_ver: u64,
    parts: Vec<(Meta, Arc<Node>)>,
}

impl File {
    fn at(&self) -> MutexGuard<'_, Landed> {
        lock(&self.at)
    }

    pub fn closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
    }

    pub fn stage(&self, on: bool) {
        self.staging.store(on, Ordering::SeqCst);
    }

    pub fn staging(&self) -> bool {
        self.staging.load(Ordering::SeqCst)
    }

    pub fn epoch(&self) -> u64 {
        self.at().epoch
    }

    /// `f` over the backend.
    pub fn backend<T>(&self, f: impl FnOnce(&dyn Backend) -> T) -> T {
        f(&*self.at().backend)
    }

    fn check(&self) -> Result<(), Error> {
        if self.closed() { Err(Error::Broken) } else { Ok(()) }
    }

    /// `d`'s version, taken now if it has none (`Dirty::ver`).
    fn ver(&self, d: &mut Dirty) -> u64 {
        *d.ver.get_or_insert_with(|| {
            let mut at = self.at();
            let v = at.next_ver;
            at.next_ver += 1;
            v
        })
    }

    fn seal(&self, key: &Secret32, row: &[u8], plaintext: &[u8], rng: &mut dyn CryptoRngCore) -> Result<Vec<u8>, Error> {
        let v = seal(key, row, plaintext, rng)?;
        #[cfg(debug_assertions)]
        self.at().backend.note_sealed(&v, key.expose());
        Ok(v)
    }

    /// Commits `batch`; a failure closes the file.
    fn write(&self, batch: WriteBatch) -> Result<(), Error> {
        self.at().backend.commit(batch).map_err(Error::from).inspect_err(|_| self.close())
    }

    /// Tests only (`Store::test_copy`): one copy for every part inside a world copy.
    fn test_copy(self: &Arc<File>) -> Result<Arc<File>, Error> {
        if let Some(f) = osis_base::copying::found(self) {
            return Ok(f);
        }
        let none = || Error::Misuse("test copy: the backend or root has none");
        let copy = {
            let at = self.at();
            let backend = at.backend.test_copy_boxed().ok_or_else(none)?;
            let root = at.root.test_copy_boxed().ok_or_else(none)?;
            Landed { backend, root, epoch: at.epoch, root_key: at.root_key.clone(), top_ver: at.top_ver, next_ver: at.next_ver, parts: at.parts.clone() }
        };
        Ok(osis_base::copying::remap(self, |f| File { closed: AtomicBool::new(f.closed()), staging: AtomicBool::new(f.staging()), at: Mutex::new(copy) }))
    }
}

/// Where a pager's rows are.
#[derive(Clone)]
enum Rows {
    File(Arc<File>),
    /// A view's (`Committed`): what it decrypts is kept in the views' cache, and it writes
    /// nothing.
    View { rows: Arc<dyn BackendView>, epoch: u64, cache: Arc<ViewCache> },
}

impl Rows {
    fn get(&self, row: &[u8]) -> Result<Option<Vec<u8>>, Error> {
        Ok(match self {
            Rows::File(f) => f.at().backend.get(row)?,
            Rows::View { rows, .. } => rows.get(row)?,
        })
    }
    fn read_blob(&self, id: &BlobId, offset: u64, len: usize) -> Result<Option<Vec<u8>>, Error> {
        Ok(match self {
            Rows::File(f) => f.at().backend.read_blob(id, offset, len)?,
            Rows::View { rows, .. } => rows.read_blob(id, offset, len)?,
        })
    }
    fn blob_len(&self, id: &BlobId) -> Result<Option<u64>, Error> {
        Ok(match self {
            Rows::File(f) => f.at().backend.blob_len(id)?,
            Rows::View { rows, .. } => rows.blob_len(id)?,
        })
    }
}

/// One part of a store file: its units and key tree.
pub(crate) struct Pager {
    rows: Rows,
    part: u8,
    cfg: StoreConfig,
    /// Versions of transactions that spilled and did not commit (aborted unless running), or
    /// staged and not landed.
    open_spills: BTreeSet<u64>,
    meta: Meta,
    top: Arc<Node>,
    /// What the transactions committed since the last landing wrote: the next one builds on it.
    staged: Option<Dirty>,
    /// Landed tree nodes below the top by (level, index); `None`: absent.
    nodes: HashMap<(u32, u64), Option<Arc<Node>>>,
    /// Landed units read or written: their plain bytes and, for one read as a table page,
    /// the page decoded (`page`). Bounded by `unit_cache_bytes` (`cached_bytes`).
    units: HashMap<u64, CachedUnit>,
    unit_bytes: usize,
    /// Table pages decoded since the open (`Store::pages_decoded`).
    decoded: u64,
    /// `Store::committed`.
    committed: u64,
}

/// What a part's landing writes besides its rows (`Pager::seal_changes`), kept once it landed.
struct Sealed {
    top: Node,
    meta: Meta,
    /// It shreds: the root key goes.
    rotating: bool,
    nodes: Vec<((u32, u64), Option<Node>)>,
    units: Vec<(u64, Option<CachedUnit>)>,
}

/// What reads at views (`Store::view`) keep of what they decrypt, shared by every view of one
/// store and never touched by its writer: tree nodes and units by version, which a version never
/// changes, so an entry serves every view reading that version. Emptied when first read at a newer
/// epoch (a shredding commit rotated keys): plaintext a shred made unrecoverable outlives the
/// reads open at it only until the next read. Within the writer's bounds (`node_cache`,
/// `unit_cache_bytes`), emptied when full.
#[derive(Default)]
pub(crate) struct ViewCache(Mutex<ViewCached>);

#[derive(Clone, Default)]
struct ViewCached {
    epoch: u64,
    nodes: HashMap<(u32, u64, u64), Arc<Node>>,
    units: HashMap<(u64, u64), CachedUnit>,
    unit_bytes: usize,
}

impl ViewCache {
    /// A cache of its own holding what this one holds (a test copy of the store).
    pub fn copy(&self) -> ViewCache {
        ViewCache(Mutex::new(lock(&self.0).clone()))
    }

    /// The cache for a view at `epoch`: emptied first for a newer one; `None` for an older one,
    /// which keeps and takes nothing.
    fn at(&self, epoch: u64) -> Option<MutexGuard<'_, ViewCached>> {
        let mut c = lock(&self.0);
        if c.epoch < epoch {
            *c = ViewCached { epoch, ..ViewCached::default() };
        }
        (c.epoch == epoch).then_some(c)
    }
}

/// A part as its last commit left it, landed or not (`Pager::committed`): what a view's pagers
/// read.
#[derive(Clone)]
pub(crate) struct Committed {
    rows: Rows,
    part: u8,
    cfg: StoreConfig,
    meta: Meta,
    top: Arc<Node>,
    staged: Option<Dirty>,
}

impl Committed {
    /// A pager reading it, its own caches empty (the views' cache shared).
    pub fn pager(&self) -> Pager {
        let mut p = Pager::new(self.rows.clone(), self.part, self.cfg, (self.meta, self.top.clone()));
        p.staged = self.staged.clone();
        p
    }
}

impl Pager {
    /// A new store file of `N` parts, each with a catalog root (slot 0) holding `catalog`, staged
    /// (`File::stage`): the store comes to be with its first landing, whose commit point is the root
    /// record as of any landing that erases. So a file with a pointer row `r` had a root, and one
    /// with neither holds nobody's data: it is empty, or its making was cut short, and is made
    /// again. Refuses any other, writing nothing.
    pub fn create<const N: usize>(mut backend: Box<dyn Backend>, root: Box<dyn RootStorage>, cfg: StoreConfig, catalog: Vec<u8>, rng: &mut dyn CryptoRngCore) -> Result<[Pager; N], Error> {
        cfg.validate()?;
        if root.load().map_err(Error::Root)?.is_some() {
            return Err(Error::Exists);
        }
        if backend.get(ROW_R)?.is_some() {
            return Err(Error::RootGone);
        }
        rollback(&mut *backend, &[JOURNAL])?;
        let file = Landed { backend, root, epoch: 0, root_key: Secret32::random(rng), top_ver: 0, next_ver: 1, parts: vec![Default::default(); N] };
        let mut parts = Pager::parts::<N>(file, cfg)?;
        for p in &mut parts {
            let mut d = p.begin()?;
            let slot = p.alloc(&mut d)?;
            p.txn_write(&mut d, slot, catalog.clone(), false, rng)?;
            d.meta.catalog = slot;
            p.stage(d, rng)?;
        }
        if let Some(p) = parts.first() {
            p.file()?.stage(true);
        }
        Ok(parts)
    }

    /// The pagers of the parts of `file`.
    fn parts<const N: usize>(file: Landed, cfg: StoreConfig) -> Result<[Pager; N], Error> {
        let parts = file.parts.clone();
        let file = Arc::new(File { closed: AtomicBool::new(false), staging: AtomicBool::new(false), at: Mutex::new(file) });
        let pagers: Vec<Pager> = parts.into_iter().zip(0..).map(|(top, i)| Pager::new(Rows::File(file.clone()), i, cfg, top)).collect();
        pagers.try_into().map_err(|_| Error::Misuse("a store file of another number of parts"))
    }

    fn new(rows: Rows, part: u8, cfg: StoreConfig, (meta, top): (Meta, Arc<Node>)) -> Pager {
        Pager { rows, part, cfg, open_spills: BTreeSet::new(), meta, top, staged: None, nodes: HashMap::new(), units: HashMap::new(), unit_bytes: 0, decoded: 0, committed: 0 }
    }

    /// The part as it stands, for views (`Committed`), the views' cache `cache`.
    pub fn committed(&self, cache: &Arc<ViewCache>) -> Result<Committed, Error> {
        self.check()?;
        let rows = match &self.rows {
            Rows::File(f) => {
                let at = f.at();
                Rows::View { rows: at.backend.view()?, epoch: at.epoch, cache: cache.clone() }
            }
            v => v.clone(),
        };
        Ok(Committed { rows, part: self.part, cfg: self.cfg, meta: self.meta, top: self.top.clone(), staged: self.staged.clone() })
    }

    /// Opens a store file of `N` parts, finishing or rolling back an interrupted landing. The
    /// stored shape wins over `cfg.arity` and `cfg.page_max`.
    pub fn open<const N: usize>(mut backend: Box<dyn Backend>, mut root: Box<dyn RootStorage>, mut cfg: StoreConfig) -> Result<[Pager; N], Error> {
        let (epoch, root_key, top_ver, t) = recover(&mut *backend, &mut *root, &mut cfg)?;
        Pager::parts(Landed { backend, root, epoch, root_key, top_ver, next_ver: t.next_ver, parts: t.parts }, cfg)
    }

    /// The file; `Misuse` on a view's pager, which writes nothing.
    pub fn file(&self) -> Result<&Arc<File>, Error> {
        match &self.rows {
            Rows::File(f) => Ok(f),
            Rows::View { .. } => Err(Error::Misuse("a write on a store view")),
        }
    }

    /// Transactions committed since the open that changed anything.
    pub fn committed_count(&self) -> u64 {
        self.committed
    }

    /// Whether a durable write failed since the open (`File::closed`).
    pub fn closed(&self) -> bool {
        self.check().is_err()
    }

    /// Tests only (`Store::test_copy`).
    pub fn test_copy(&self) -> Result<Pager, Error> {
        let rows = Rows::File(self.file()?.test_copy()?);
        Ok(Pager { rows, open_spills: self.open_spills.clone(), top: self.top.clone(), staged: self.staged.clone(), nodes: self.nodes.clone(), units: self.units.clone(), ..*self })
    }

    pub fn cfg(&self) -> &StoreConfig {
        &self.cfg
    }
    pub fn meta(&self) -> Meta {
        self.meta
    }
    fn check(&self) -> Result<(), Error> {
        match &self.rows {
            Rows::File(f) => f.check(),
            Rows::View { .. } => Ok(()),
        }
    }

    fn arity(&self) -> u64 {
        u64::from(self.cfg.arity)
    }
    /// The committed tree's top level (its leaves, the unit keys, sit in level 0's nodes).
    fn top_level(&self) -> u32 {
        height(self.cfg.arity, self.meta.next_slot) - 1
    }

    /// Loads the committed node (level, idx) into the cache; false if absent. At and above the
    /// top only the top (index 0) is present: a slot the tree does not cover yet has no entry.
    fn ensure(&mut self, level: u32, idx: u64) -> Result<bool, Error> {
        if level >= self.top_level() {
            return Ok(level == self.top_level() && idx == 0);
        }
        if let Some(n) = self.nodes.get(&(level, idx)) {
            return Ok(n.is_some());
        }
        let entry = self.child_entry(level + 1, idx / self.arity(), (idx % self.arity()) as u32)?;
        let node = match entry {
            None => None,
            Some(e) => match self.view_cache().and_then(|c| c.nodes.get(&(level, idx, e.ver)).cloned()) {
                Some(n) => Some(n),
                None => {
                    let row = node_row(self.part, level, idx, e.ver);
                    let v = self.rows.get(&row)?.ok_or(Error::Corrupt("tree node missing"))?;
                    let plain = Zeroizing::new(open(&e.key, &row, &v)?);
                    let mut r = R::new(&plain);
                    let n = Arc::new(Node::decode(&mut r, self.cfg.arity)?);
                    r.end()?;
                    let max = self.cfg.node_cache;
                    if let Some(mut c) = self.view_cache() {
                        if c.nodes.len() >= max {
                            c.nodes.clear();
                        }
                        c.nodes.insert((level, idx, e.ver), n.clone());
                    }
                    Some(n)
                }
            },
        };
        if self.nodes.len() >= self.cfg.node_cache {
            self.nodes.clear();
        }
        let present = node.is_some();
        self.nodes.insert((level, idx), node);
        Ok(present)
    }

    fn node(&self, level: u32, idx: u64) -> Option<&Node> {
        if level >= self.top_level() { (level == self.top_level() && idx == 0).then_some(&*self.top) } else { self.nodes.get(&(level, idx)).and_then(|n| n.as_deref()) }
    }

    /// The views' cache, for a view's pager at its epoch (`ViewCache::at`).
    fn view_cache(&self) -> Option<MutexGuard<'_, ViewCached>> {
        match &self.rows {
            Rows::View { cache, epoch, .. } => cache.at(*epoch),
            Rows::File(_) => None,
        }
    }

    /// The committed entry for child `child` of node (level, idx).
    fn child_entry(&mut self, level: u32, idx: u64, child: u32) -> Result<Option<Entry>, Error> {
        if !self.ensure(level, idx)? {
            return Ok(None);
        }
        Ok(self.node(level, idx).and_then(|n| n.entries.get(&child)).cloned())
    }

    fn unit_entry(&mut self, slot: u64) -> Result<Option<Entry>, Error> {
        self.child_entry(0, slot / self.arity(), (slot % self.arity()) as u32)
    }

    /// Committed bytes of unit `slot`.
    pub fn read(&mut self, slot: u64) -> Result<Option<Vec<u8>>, Error> {
        self.check()?;
        if self.is_view() {
            return Ok(self.view_unit(slot, false)?.map(|u| u.0));
        }
        if let Some(u) = self.units.get(&slot) {
            return Ok(Some(u.0.clone()));
        }
        let Some(e) = self.unit_entry(slot)? else { return Ok(None) };
        let row = unit_row(self.part, slot, e.ver);
        let v = self.rows.get(&row)?.ok_or(Error::Corrupt("unit missing"))?;
        let plain = open(&e.key, &row, &v)?;
        self.cache_unit(slot, plain.clone());
        Ok(Some(plain))
    }

    /// A view's pager's read of committed unit `slot`, decoded as a table page where `page`,
    /// through the views' cache (`ViewCache`).
    fn view_unit(&mut self, slot: u64, page: bool) -> Result<Option<CachedUnit>, Error> {
        let Some(e) = self.unit_entry(slot)? else { return Ok(None) };
        let k = (slot, e.ver);
        if let Some(u) = self.view_cache().and_then(|c| c.units.get(&k).cloned()).filter(|u| !page || u.1.is_some()) {
            return Ok(Some(u));
        }
        let row = unit_row(self.part, slot, e.ver);
        let v = self.rows.get(&row)?.ok_or(Error::Corrupt("unit missing"))?;
        let plain = open(&e.key, &row, &v)?;
        let p = match page {
            true => Some(Arc::new(self.decode(&plain)?)),
            false => None,
        };
        let u: CachedUnit = (plain, p);
        let max = self.cfg.unit_cache_bytes;
        let n = Self::cached_bytes(&u);
        if let Some(mut c) = self.view_cache()
            && n <= max / 4
        {
            if c.unit_bytes.saturating_add(n) > max {
                c.units.clear();
                c.unit_bytes = 0;
            }
            c.unit_bytes = c.unit_bytes.saturating_add(n);
            if let Some(old) = c.units.insert(k, u.clone()) {
                c.unit_bytes = c.unit_bytes.saturating_sub(Self::cached_bytes(&old));
            }
        }
        Ok(Some(u))
    }

    fn cache_unit(&mut self, slot: u64, data: Vec<u8>) {
        if data.len() > self.cfg.unit_cache_bytes / 4 {
            self.units.remove(&slot);
            return;
        }
        if self.unit_bytes.saturating_add(data.len()) > self.cfg.unit_cache_bytes {
            self.units.clear();
            self.unit_bytes = 0;
        }
        self.unit_bytes = self.unit_bytes.saturating_add(data.len());
        if let Some(old) = self.units.insert(slot, (data, None)) {
            self.unit_bytes = self.unit_bytes.saturating_sub(Self::cached_bytes(&old));
        }
    }

    /// What a cached unit counts for: its bytes, and a decoded page as twice its bytes again
    /// (entries as owned keys and values take about that).
    fn cached_bytes(u: &CachedUnit) -> usize {
        u.0.len().saturating_mul(if u.1.is_some() { 3 } else { 1 })
    }

    /// The table page committed unit `slot` holds, decoded once while the unit stays cached.
    fn page(&mut self, slot: u64) -> Result<Arc<Page>, Error> {
        self.check()?;
        if self.is_view() {
            return self.view_unit(slot, true)?.and_then(|u| u.1).ok_or(Error::Corrupt("table page missing"));
        }
        if let Some((_, Some(p))) = self.units.get(&slot) {
            return Ok(p.clone());
        }
        let data = self.read(slot)?.ok_or(Error::Corrupt("table page missing"))?;
        let page = Arc::new(self.decode(&data)?);
        let more = data.len().saturating_mul(2);
        if self.unit_bytes.saturating_add(more) <= self.cfg.unit_cache_bytes
            && let Some(u) = self.units.get_mut(&slot)
        {
            self.unit_bytes = self.unit_bytes.saturating_add(more);
            u.1 = Some(page.clone());
        }
        Ok(page)
    }

    fn decode(&mut self, data: &[u8]) -> Result<Page, Error> {
        self.decoded = self.decoded.saturating_add(1);
        Page::decode(data)
    }

    pub fn pages_decoded(&self) -> u64 {
        self.decoded
    }

    /// The table page of unit `slot` as the transaction sees it.
    pub fn txn_page(&mut self, d: &mut Dirty, slot: u64) -> Result<Arc<Page>, Error> {
        match d.units.get_mut(&slot) {
            Some(DirtyUnit::Plain { page: Some(p), .. }) => Ok(p.clone()),
            Some(DirtyUnit::Plain { data, page, .. }) => Ok(page.insert(Arc::new(self.decode(data.as_slice())?)).clone()),
            Some(DirtyUnit::Page { page, .. }) => Ok(page.clone()),
            Some(DirtyUnit::Taken { .. }) => Err(Error::Corrupt("table page left out for change")),
            Some(_) => {
                let data = self.txn_read(d, slot)?.ok_or(Error::Corrupt("table page missing"))?;
                self.decode(&data).map(Arc::new)
            }
            None => self.page(slot),
        }
    }

    /// `txn_page` to change and write back: the transaction's own copy when it has one. A page
    /// written in this transaction is out (`DirtyUnit::Taken`) until `txn_put_page` or
    /// `txn_delete`; a savepoint keeps a copy of it as it was.
    pub fn txn_take_page(&mut self, d: &mut Dirty, slot: u64) -> Result<Page, Error> {
        if let Some(DirtyUnit::Page { page, shred, .. }) = d.units.get(&slot) {
            let (p, shred) = (page.clone(), *shred);
            d.set_unit(slot, DirtyUnit::Taken { shred });
            return Ok(Arc::unwrap_or_clone(p));
        }
        if let Some(DirtyUnit::Plain { page, .. }) = d.units.get_mut(&slot)
            && let Some(p) = page.take()
        {
            return Ok(Arc::unwrap_or_clone(p));
        }
        Ok(Arc::unwrap_or_clone(self.txn_page(d, slot)?))
    }

    /// Writes table page `page` as unit `slot` (`txn_write` of its bytes, encoded when needed).
    pub fn txn_put_page(&mut self, d: &mut Dirty, slot: u64, page: Page, shred: bool, rng: &mut dyn CryptoRngCore) -> Result<(), Error> {
        self.check()?;
        let shred = shred || d.units.get(&slot).is_some_and(DirtyUnit::shred);
        d.set_unit(slot, DirtyUnit::Page { len: page.size(), page: Arc::new(page), shred });
        self.spill_if_due(d, rng)
    }

    /// Starts a transaction on what is staged, first rolling back the spills of aborted ones.
    pub fn begin(&mut self) -> Result<Dirty, Error> {
        if self.is_view() {
            return Ok(self.at_commit());
        }
        self.check()?;
        let kept = self.staged.as_ref().and_then(|d| d.ver);
        let aborted: Vec<u64> = self.open_spills.iter().copied().filter(|v| Some(*v) != kept).collect();
        for ver in aborted {
            let f = self.file()?;
            rollback(&mut *f.at().backend, &W::new().u8(JOURNAL).u64(ver).take()).inspect_err(|_| f.close())?;
            self.open_spills.remove(&ver);
        }
        Ok(self.at_commit())
    }

    /// The part as its last commit left it: where a transaction starts.
    pub fn at_commit(&self) -> Dirty {
        self.staged.clone().unwrap_or_else(|| Dirty { meta: self.meta, ..Dirty::default() })
    }

    /// Whether this is a view's pager, which writes nothing.
    pub fn is_view(&self) -> bool {
        matches!(self.rows, Rows::View { .. })
    }

    pub fn alloc(&self, d: &mut Dirty) -> Result<u64, Error> {
        let slot = d.meta.next_slot;
        d.meta.next_slot = slot.checked_add(1).ok_or(Error::Misuse("unit slots exhausted"))?;
        Ok(slot)
    }

    /// A unit's bytes as the transaction sees them.
    pub fn txn_read(&mut self, d: &Dirty, slot: u64) -> Result<Option<Vec<u8>>, Error> {
        match d.units.get(&slot) {
            Some(DirtyUnit::Taken { .. }) => Err(Error::Corrupt("table page left out for change")),
            Some(u @ (DirtyUnit::Plain { .. } | DirtyUnit::Page { .. })) => Ok(u.plain().map(|b| b.into_owned())),
            Some(DirtyUnit::Deleted { .. }) => Ok(None),
            Some(DirtyUnit::Spilled { key, .. }) => {
                let row = unit_row(self.part, slot, d.ver.ok_or(Error::Corrupt("spilled with no version"))?);
                let v = self.rows.get(&row)?.ok_or(Error::Corrupt("spilled unit missing"))?;
                open(key, &row, &v).map(Some)
            }
            None => self.read(slot),
        }
    }

    /// Writes unit `slot`. `shred`: the previous content must become unrecoverable at commit.
    pub fn txn_write(&mut self, d: &mut Dirty, slot: u64, data: Vec<u8>, shred: bool, rng: &mut dyn CryptoRngCore) -> Result<(), Error> {
        self.check()?;
        let shred = shred || d.units.get(&slot).is_some_and(DirtyUnit::shred);
        d.set_unit(slot, DirtyUnit::Plain { data: Arc::new(data), shred, page: None });
        self.spill_if_due(d, rng)
    }

    /// Deletes unit `slot`; with `shred` its content becomes unrecoverable at commit.
    pub fn txn_delete(&mut self, d: &mut Dirty, slot: u64, shred: bool) {
        let shred = shred || d.units.get(&slot).is_some_and(DirtyUnit::shred);
        d.set_unit(slot, DirtyUnit::Deleted { shred });
    }

    pub fn txn_put_blob(&mut self, d: &mut Dirty, id: BlobId, bytes: Vec<u8>, rng: &mut dyn CryptoRngCore) -> Result<(), Error> {
        self.check()?;
        d.plain_bytes = d.plain_bytes.saturating_add(bytes.len());
        d.set_blob(id, Some(bytes));
        self.spill_if_due(d, rng)
    }

    pub fn txn_delete_blob(&mut self, d: &mut Dirty, id: BlobId) {
        d.set_blob(id, None);
    }

    /// Spills when the unspilled bytes passed `spill_bytes`, where a rollback could still take the
    /// spill back whole: no savepoint is open (one's release spills what waited), nor is anything
    /// staged under the transaction (its commit spills, `stage`).
    pub fn spill_if_due(&mut self, d: &mut Dirty, rng: &mut dyn CryptoRngCore) -> Result<(), Error> {
        if d.plain_bytes > self.cfg.spill_bytes && d.open == 0 && self.staged.is_none() {
            self.spill(d, rng)?;
        }
        Ok(())
    }

    /// Bytes `offset..offset+len` of a blob as the transaction sees it.
    pub fn txn_get_blob(&self, d: &Dirty, id: &BlobId, offset: u64, len: usize) -> Result<Option<Vec<u8>>, Error> {
        self.check()?;
        match d.blobs.get(id) {
            Some(b) => Ok(b.as_ref().map(|b| crate::backend::blob_slice(b, offset, len))),
            None => self.rows.read_blob(id, offset, len),
        }
    }

    /// The byte length of a blob as the transaction sees it, without reading it.
    pub fn txn_blob_len(&self, d: &Dirty, id: &BlobId) -> Result<Option<u64>, Error> {
        self.check()?;
        match d.blobs.get(id) {
            Some(b) => Ok(b.as_ref().map(|b| b.len() as u64)),
            None => self.rows.blob_len(id),
        }
    }

    /// `seal`, the key noted to the backend in debug builds (the forensic attack,
    /// `Backend::note_sealed`).
    fn seal(&self, key: &Secret32, row: &[u8], plaintext: &[u8], rng: &mut dyn CryptoRngCore) -> Result<Vec<u8>, Error> {
        self.file()?.seal(key, row, plaintext, rng)
    }

    /// Writes plain units and blobs early, under a journal record.
    fn spill(&mut self, d: &mut Dirty, rng: &mut dyn CryptoRngCore) -> Result<(), Error> {
        let file = self.file()?.clone();
        let ver = file.ver(d);
        let mut batch = WriteBatch::new();
        let mut j = Journal::default();
        // in slot order, as each draws a key: equal transactions write alike
        let mut spilled = Vec::new();
        for (slot, u) in d.units.walk() {
            // a page out for change stays: the operation that took it writes it back
            let Some(data) = u.plain() else { continue };
            let key = Secret32::random(rng);
            let row = unit_row(self.part, *slot, ver);
            batch.put(row.clone(), self.seal(&key, &row, &data, rng)?);
            j.new_rows.push(row);
            spilled.push((*slot, DirtyUnit::Spilled { key, shred: u.shred() }));
        }
        debug_assert!(d.open == 0, "a spill under a savepoint");
        for (slot, u) in spilled {
            d.units.insert(slot, u);
        }
        let puts: Vec<BlobId> = d.blobs.walk().filter(|(_, b)| b.is_some()).map(|(id, _)| *id).collect();
        for id in puts {
            let Some(Some(bytes)) = d.blobs.remove(&id) else { continue };
            // A blob already there (content-addressed re-put) survives a rollback.
            if self.rows.blob_len(&id)?.is_none() {
                j.new_blobs.push(id);
            }
            batch.put_blob(id, Arc::unwrap_or_clone(bytes));
        }
        batch.put(journal_row(ver, d.spills), j.encode());
        self.open_spills.insert(ver);
        d.spills += 1;
        d.plain_bytes = 0;
        file.write(batch)
    }

    /// Commits a transaction: staged (`stage`), and landed at once unless the file
    /// stages (`Store::stage`).
    pub fn commit(&mut self, d: Dirty, rng: &mut dyn CryptoRngCore) -> Result<(), Error> {
        self.stage(d, rng)?;
        match self.file()?.staging() {
            true => Ok(()),
            false => Pager::land(&mut [self], rng),
        }
    }

    /// Takes a transaction's changes as the part's: the next transaction and every view starts
    /// from them.
    fn stage(&mut self, mut d: Dirty, rng: &mut dyn CryptoRngCore) -> Result<(), Error> {
        self.check()?;
        let was = self.staged.as_ref().map_or((0, self.meta), |s| (s.changes, s.meta));
        if (d.changes, d.meta) == was {
            return Ok(());
        }
        if d.taken > 0 {
            return Err(Error::Corrupt("table page left out for change"));
        }
        if d.plain_bytes > self.cfg.spill_bytes && self.file()?.staging() {
            self.spill(&mut d, rng)?;
        }
        self.staged = Some(d);
        self.committed += 1;
        Ok(())
    }

    /// Lands what `parts`, of one file, staged, whole or not at all (module doc for the protocol).
    /// The result is the outcome. A landing that fails closes the file (`File::closed`) and reads
    /// its outcome as `open` would: `Ok` if it landed (a rotation whose root record was stored
    /// did), else its error. If a backend sync failed, or reading the outcome fails, the outcome
    /// is unknown: `Unknown`.
    pub fn land(parts: &mut [&mut Pager], rng: &mut dyn CryptoRngCore) -> Result<(), Error> {
        let Some(file) = parts.first().map(|p| p.file().cloned()).transpose()? else { return Ok(()) };
        file.check()?;
        let mut staged: Vec<(&mut Pager, Dirty)> = Vec::new();
        for p in parts {
            if !Arc::ptr_eq(p.file()?, &file) {
                return Err(Error::Misuse("landing parts of two store files"));
            }
            if let Some(d) = p.staged.take() {
                staged.push((p, d));
            }
        }
        // the newest version among the parts' names the landing
        let Some(ver) = staged.iter_mut().map(|(_, d)| file.ver(d)).max() else { return Ok(()) };
        osis_base::costs::count("store: landings", 1);
        osis_base::costs::peak("store: most changes in a landing", staged.iter().map(|(_, d)| d.changes).sum());
        let Err(e) = Pager::land_inner(&file, staged, ver, rng) else { return Ok(()) };
        file.close();
        if unsynced(&e) {
            return Err(Error::Unknown);
        }
        // what the backend reads is durable (`Backend::commit`)
        let mut at = file.at();
        let Landed { backend, root, .. } = &mut *at;
        match recover(&mut **backend, &mut **root, &mut StoreConfig::default()) {
            Ok((_, _, top, _)) if top == ver => Ok(()),
            // no root: the first landing, which did not reach it
            Ok(_) | Err(Error::NoStore) => Err(e),
            Err(_) => Err(Error::Unknown),
        }
    }

    fn land_inner(file: &File, staged: Vec<(&mut Pager, Dirty)>, ver: u64, rng: &mut dyn CryptoRngCore) -> Result<(), Error> {
        let mut batch = WriteBatch::new();
        let mut j = Journal::default();
        let mut sealed = Vec::new();
        for (p, d) in staged {
            let s = p.seal_changes(d, &mut batch, &mut j, rng)?;
            sealed.push((p, s));
        }
        let (mut epoch, mut top_key, tops) = {
            let at = file.at();
            let mut parts = at.parts.clone();
            for (p, s) in &mut sealed {
                if let Some(x) = parts.get_mut(usize::from(p.part)) {
                    *x = (s.meta, Arc::new(std::mem::take(&mut s.top)));
                }
            }
            j.old_rows.push(top_row(at.top_ver));
            let cfg = sealed.first().map(|(p, _)| p.cfg).unwrap_or_default();
            let page_max = u32::try_from(cfg.page_max).map_err(|_| Error::Misuse("config"))?;
            (at.epoch, at.root_key.clone(), Tops { arity: cfg.arity, page_max, next_ver: at.next_ver, parts })
        };
        // the first landing stores the root as one that erases does (`Pager::create`)
        let rotating = epoch == 0 || sealed.iter().any(|(_, s)| s.rotating);
        if rotating {
            top_key = Secret32::random(rng);
        }
        let row = top_row(ver);
        batch.put(row.clone(), file.seal(&top_key, &row, &tops.encode(), rng)?);
        j.new_rows.push(row);
        // what a landing leaves: the superseded rows and blobs and the spills' journals gone, the
        // pointer at its top
        let settle = |b: &mut WriteBatch, epoch| {
            j.settle(true, b);
            b.put(ROW_R.to_vec(), pointer(epoch, ver));
        };
        {
            let mut at = file.at();
            if !rotating {
                settle(&mut batch, epoch);
                at.backend.commit(batch)?;
            } else {
                epoch += 1;
                batch.put(journal_row(ver, FINAL), j.encode());
                batch.put(ROW_P.to_vec(), pointer(epoch, ver));
                at.backend.commit(batch)?;
                at.root.store(&RootRecord { epoch, key: top_key.clone() }).map_err(Error::Root)?;
                // Landed: the old root is gone. Clean up.
                let mut b = WriteBatch::new();
                settle(&mut b, epoch);
                b.delete(journal_row(ver, FINAL));
                b.delete(ROW_P.to_vec());
                at.backend.commit(b)?;
            }
            at.root_key = top_key;
            at.epoch = epoch;
            at.top_ver = ver;
            at.parts = tops.parts;
        }
        for (p, s) in sealed {
            if let Some((meta, top)) = file.at().parts.get(usize::from(p.part)) {
                (p.meta, p.top) = (Meta { log_drawn: s.meta.log_drawn, ..*meta }, top.clone());
            }
            p.open_spills.clear();
            for (k, n) in s.nodes {
                p.nodes.insert(k, n.map(Arc::new));
            }
            for (slot, data) in s.units {
                match data {
                    Some((data, page)) => {
                        let n = data.len();
                        p.cache_unit(slot, data);
                        // the page the transaction wrote stays decoded beside its bytes
                        if let (Some(page), Some(u)) = (page, p.units.get_mut(&slot)) {
                            p.unit_bytes = p.unit_bytes.saturating_add(n.saturating_mul(2));
                            u.1 = Some(page);
                        }
                    }
                    None => {
                        p.units.remove(&slot);
                    }
                }
            }
        }
        Ok(())
    }

    /// Seals what `d` changed, up its paths to the part's new top node: the rows and blobs to
    /// write go to `batch`, each noted in `j` beside those they supersede.
    fn seal_changes(&mut self, d: Dirty, batch: &mut WriteBatch, j: &mut Journal, rng: &mut dyn CryptoRngCore) -> Result<Sealed, Error> {
        let part = self.part;
        let ver = d.ver.ok_or(Error::Corrupt("landing with no version"))?;
        let arity = self.arity();
        let mut changes: BTreeMap<u64, BTreeMap<u32, Option<Entry>>> = BTreeMap::new();
        let mut rotate: BTreeSet<u64> = BTreeSet::new();
        let mut cached: Vec<(u64, Option<CachedUnit>)> = Vec::new();
        for (slot, u) in d.units.take() {
            let old = self.unit_entry(slot)?;
            let row = unit_row(part, slot, ver);
            let shred = u.shred();
            let plain = match u {
                DirtyUnit::Page { page, len, .. } => {
                    let data = page.encode();
                    debug_assert_eq!(data.len(), len);
                    Some((data, Some(page)))
                }
                DirtyUnit::Plain { data, page, .. } => Some((Arc::unwrap_or_clone(data), page)),
                DirtyUnit::Taken { .. } => return Err(Error::Corrupt("table page left out for change")),
                DirtyUnit::Spilled { key, .. } => {
                    cached.push((slot, None));
                    changes.entry(slot / arity).or_default().insert((slot % arity) as u32, Some(Entry { key, ver }));
                    None
                }
                DirtyUnit::Deleted { .. } => {
                    if d.dead_spills.contains(&slot) {
                        j.old_rows.push(row.clone());
                    }
                    cached.push((slot, None));
                    if old.is_some() {
                        changes.entry(slot / arity).or_default().insert((slot % arity) as u32, None);
                    }
                    None
                }
            };
            if let Some((data, page)) = plain {
                let key = Secret32::random(rng);
                batch.put(row.clone(), self.seal(&key, &row, &data, rng)?);
                j.new_rows.push(row);
                cached.push((slot, Some((data, page))));
                changes.entry(slot / arity).or_default().insert((slot % arity) as u32, Some(Entry { key, ver }));
            }
            if let Some(o) = &old {
                j.old_rows.push(unit_row(part, slot, o.ver));
                rotate.extend(shred.then_some(slot / arity));
            }
        }
        // slots allocated past the tree's cover add levels: the old top becomes node 0 of its
        // level, under a fresh key, and new nodes 0 lead up to the new top
        let old_top = self.top_level();
        let top_level = height(self.cfg.arity, d.meta.next_slot) - 1;
        let grows = top_level > old_top;
        let mut new_nodes: Vec<((u32, u64), Option<Node>)> = Vec::new();
        for level in 0..top_level {
            if grows && level == old_top {
                changes.entry(0).or_default();
            }
            let mut next: BTreeMap<u64, BTreeMap<u32, Option<Entry>>> = BTreeMap::new();
            let mut next_rotate = BTreeSet::new();
            for (idx, ch) in changes {
                let old = self.child_entry(level + 1, idx / arity, (idx % arity) as u32)?;
                let mut node = if level == old_top && idx == 0 {
                    (*self.top).clone()
                } else if self.ensure(level, idx)? {
                    self.node(level, idx).cloned().unwrap_or_default()
                } else {
                    Node::default()
                };
                for (i, e) in ch {
                    match e {
                        Some(e) => node.entries.insert(i, e),
                        None => node.entries.remove(&i),
                    };
                }
                let rot = rotate.contains(&idx);
                if let Some(o) = &old {
                    j.old_rows.push(node_row(part, level, idx, o.ver));
                }
                let entry = if node.entries.is_empty() {
                    new_nodes.push(((level, idx), None));
                    None
                } else {
                    let key = match &old {
                        Some(o) if !rot => o.key.clone(),
                        _ => Secret32::random(rng),
                    };
                    let row = node_row(part, level, idx, ver);
                    let mut w = W(Vec::with_capacity(node.len()));
                    node.encode(&mut w);
                    debug_assert_eq!(w.0.len(), node.len());
                    let plain = Zeroizing::new(w.0);
                    batch.put(row.clone(), self.seal(&key, &row, &plain, rng)?);
                    j.new_rows.push(row);
                    new_nodes.push(((level, idx), Some(node)));
                    Some(Entry { key, ver })
                };
                // a node on a shredded path reaches its parent even when it held nothing before
                // and holds nothing now (the old top emptied in a commit adding two levels), so the
                // rotation reaches the root
                if old.is_some() || entry.is_some() || rot {
                    next.entry(idx / arity).or_default().insert((idx % arity) as u32, entry);
                }
                if rot {
                    next_rotate.insert(idx / arity);
                }
            }
            changes = next;
            rotate = next_rotate;
        }
        let mut top = if grows { Node::default() } else { (*self.top).clone() };
        for (i, e) in changes.into_values().flatten() {
            match e {
                Some(e) => top.entries.insert(i, e),
                None => top.entries.remove(&i),
            };
        }
        for (id, b) in d.blobs.take() {
            match b {
                Some(bytes) => {
                    if self.rows.blob_len(&id)?.is_none() {
                        j.new_blobs.push(id);
                    }
                    batch.put_blob(id, Arc::unwrap_or_clone(bytes));
                }
                None => j.old_blobs.push(id),
            }
        }
        j.old_rows.extend((0..d.spills).map(|k| journal_row(ver, k)));
        Ok(Sealed { top, meta: d.meta, rotating: !rotate.is_empty(), nodes: new_nodes, units: cached })
    }

    /// Every key the current tree yields (root, nodes, units): what an attacker holding the
    /// device now could start from. O(store); shredding tests only.
    pub fn forensic_keys(&mut self) -> Result<Vec<[u8; 32]>, Error> {
        let mut out = vec![*self.file()?.at().root_key.expose()];
        let mut stack = vec![(self.top_level(), 0u64)];
        while let Some((level, idx)) = stack.pop() {
            if !self.ensure(level, idx)? {
                continue;
            }
            let entries: Vec<(u32, [u8; 32])> = self.node(level, idx).map(|n| n.entries.iter().map(|(i, e)| (*i, *e.key.expose())).collect()).unwrap_or_default();
            for (i, k) in entries {
                out.push(k);
                if level > 0 {
                    stack.push((level - 1, idx * self.arity() + u64::from(i)));
                }
            }
        }
        Ok(out)
    }
}

/// Opens a stored row with a candidate key: the plaintext, or `None`. Shredding tests only.
pub(crate) fn forensic_open(row: &[u8], value: &[u8], key: &[u8; 32]) -> Option<Vec<u8>> {
    // a padded row ends in 0x80 or 0x00 (`open`): another last byte rules the key out without
    // the whole AEAD pass (an attack tries every key on every row)
    let (nonce, ct) = value.split_first_chunk::<NONCE_LEN>()?;
    if !matches!(aead::Keystream::new(key, nonce).last_plain_byte(ct), Some(0 | 0x80)) {
        return None;
    }
    open(&Secret32::from_bytes(*key), row, value).ok()
}

/// The part and slot of a unit row (`u part slot ver`). Shredding tests only.
pub(crate) fn forensic_unit(row: &[u8]) -> Option<(u8, u64)> {
    let mut r = R::new(row);
    (r.u8().ok()? == b'u').then(|| Some((r.u8().ok()?, r.u64().ok()?))).flatten()
}

/// Whether a row is stored in the clear: the pointers `r`, `p` and journals `j`. Shredding
/// tests only.
pub(crate) fn forensic_clear_row(row: &[u8]) -> bool {
    row == ROW_R || row == ROW_P || row.first() == Some(&JOURNAL)
}

/// The keys a decrypted tree-node row lists (the top row: every part's). Shredding tests only.
pub(crate) fn forensic_node_keys(row: &[u8], plaintext: &[u8]) -> Vec<[u8; 32]> {
    let nodes = match row.first() {
        Some(b't') => Tops::decode(plaintext).map(|t| t.parts.into_iter().map(|p| p.1).collect()).unwrap_or_default(),
        Some(b'n') => {
            let mut r = R::new(plaintext);
            Node::decode(&mut r, 65536).ok().filter(|_| r.is_empty()).map(Arc::new).into_iter().collect()
        }
        _ => Vec::new(),
    };
    nodes.iter().flat_map(|n| n.entries.values().map(|e| *e.key.expose())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MemoryBackend, MemoryRoot};
    use osis_crypto::SeededRng;

    fn small() -> StoreConfig {
        StoreConfig { arity: 4, ..StoreConfig::default() }
    }

    fn fresh(cfg: StoreConfig) -> (Pager, MemoryBackend, MemoryRoot, SeededRng) {
        let (b, r) = (MemoryBackend::new(), MemoryRoot::new());
        let mut rng = SeededRng::from_u64(0);
        let [mut p] = created(Box::new(b.clone()), Box::new(r.clone()), cfg, Vec::new(), &mut rng).unwrap();
        // Free the catalog slot: these tests use units only (slots from 1).
        let mut d = p.begin().unwrap();
        p.txn_delete(&mut d, 0, false);
        p.commit(d, &mut rng).unwrap();
        (p, b, r, rng)
    }

    /// `Pager::create`, landed.
    fn created(b: Box<dyn Backend>, r: Box<dyn RootStorage>, cfg: StoreConfig, catalog: Vec<u8>, rng: &mut SeededRng) -> Result<[Pager; 1], Error> {
        let mut parts = Pager::create::<1>(b, r, cfg, catalog, rng)?;
        parts[0].file()?.stage(false);
        Pager::land(&mut parts.each_mut(), rng)?;
        Ok(parts)
    }

    fn rows(b: &MemoryBackend, prefix: u8) -> usize {
        b.dump().iter().filter(|(k, _)| k.first() == Some(&prefix)).count()
    }

    // notes/local-store.md, Tables: a shape of 2..=65536 children and pages of 64 bytes or more.
    #[test]
    fn a_config_outside_its_shape_is_misuse() {
        let create = |arity, page_max| {
            let cfg = StoreConfig { arity, page_max, ..StoreConfig::default() };
            created(Box::new(MemoryBackend::new()), Box::new(MemoryRoot::new()), cfg, Vec::new(), &mut SeededRng::from_u64(0)).err()
        };
        for (arity, page_max) in [(1, 64), (65537, 64), (2, 63)] {
            assert!(matches!(create(arity, page_max), Some(Error::Misuse(_))), "{arity} {page_max}");
        }
        assert!(create(2, 64).is_none() && create(65536, 64).is_none());
    }

    // A key-tree node naming a child past its arity is corrupt, as is one naming a child twice.
    #[test]
    fn a_node_child_past_its_arity_is_corrupt() {
        let node = |i: &[u32]| {
            let mut w = W(Vec::new());
            w.u32(i.len() as u32);
            for i in i {
                w.u32(*i).raw(&[0; 32]).u64(1);
            }
            Node::decode(&mut R::new(&w.0), 4).map(|n| n.entries.len())
        };
        assert_eq!(node(&[0, 3]).ok(), Some(2));
        assert!(matches!(node(&[4]), Err(Error::Corrupt(_))) && matches!(node(&[1, 1]), Err(Error::Corrupt(_))));
    }

    // spec/wire.md §5 (Padding: Padmé), notes/local-store.md: a row is `nonce || AEAD(padded
    // plaintext)` under a fresh nonce: the same row and plaintext sealed twice share no nonce and
    // no ciphertext, and neither holds the plaintext.
    #[test]
    fn a_row_seals_under_a_fresh_nonce() {
        let mut rng = SeededRng::from_u64(1);
        let key = Secret32::random(&mut rng);
        let (row, pt) = (b"u row".as_slice(), [7u8; 40]);
        let (a, b) = (seal(&key, row, &pt, &mut rng).unwrap(), seal(&key, row, &pt, &mut rng).unwrap());
        assert_ne!(a[..NONCE_LEN], b[..NONCE_LEN], "a nonce used twice");
        assert_ne!(a[NONCE_LEN..], b[NONCE_LEN..]);
        for v in [&a, &b] {
            assert!(!v.windows(pt.len()).any(|w| w == pt), "the row holds its plaintext");
            assert_eq!(v.len(), NONCE_LEN + padded_len(row, pt.len()) + TAG_LEN);
            assert_eq!(open(&key, row, v).unwrap(), pt);
        }
    }

    // notes/local-store.md: the pointer row and the root record name one epoch; a root record of
    // another (one restored from elsewhere beside these rows) is told as such.
    #[test]
    fn a_root_record_of_another_epoch_is_told() {
        let (p, b, mut r, _) = fresh(small());
        let rec = r.load().unwrap().unwrap();
        drop(p);
        r.store(&RootRecord { epoch: rec.epoch + 1, key: rec.key }).unwrap();
        assert!(matches!(Pager::open::<1>(Box::new(b), Box::new(r), small()), Err(Error::Apart)));
    }

    // notes/local-store.md: a spilled transaction rolled back takes the blobs it added, never one
    // that was there before it (a content-addressed blob put again).
    #[test]
    fn a_rolled_back_spill_takes_only_the_blobs_it_added() {
        let (mut p, _b, _r, mut rng) = fresh(StoreConfig { spill_bytes: 1, ..small() });
        let (old, new) = (BlobId([5; 32]), BlobId([6; 32]));
        let mut d = p.begin().unwrap();
        p.txn_put_blob(&mut d, old, vec![1; 10], &mut rng).unwrap();
        p.commit(d, &mut rng).unwrap();
        let mut d = p.begin().unwrap();
        for id in [old, new] {
            p.txn_put_blob(&mut d, id, vec![1; 10], &mut rng).unwrap();
        }
        assert!(d.spills > 0, "spilled");
        drop(d);
        let d = p.begin().unwrap();
        assert_eq!((p.txn_blob_len(&d, &old).unwrap(), p.txn_blob_len(&d, &new).unwrap()), (Some(10), None));
    }

    // notes/local-store.md, Tables: the unit cache holds at most `unit_cache_bytes`, and no unit
    // above a quarter of it.
    #[test]
    fn the_unit_cache_holds_within_its_bytes() {
        let cfg = StoreConfig { unit_cache_bytes: 1000, ..small() };
        let (mut p, b, r, mut rng) = fresh(cfg);
        let mut d = p.begin().unwrap();
        let slots: Vec<u64> = (0..40).map(|_| p.alloc(&mut d).unwrap()).collect();
        for &s in &slots {
            p.txn_write(&mut d, s, vec![s as u8; [251, 250].get(s as usize - 1).copied().unwrap_or(100)], false, &mut rng).unwrap();
        }
        p.commit(d, &mut rng).unwrap();
        let [mut p] = Pager::open(Box::new(b), Box::new(r), cfg).unwrap();
        for &s in &slots {
            assert!(p.read(s).unwrap().is_some());
            assert!(p.unit_bytes <= 1000 && p.units.values().map(Pager::cached_bytes).sum::<usize>() == p.unit_bytes, "{} bytes", p.unit_bytes);
        }
        p.read(1).unwrap();
        assert!(!p.units.contains_key(&1), "a unit above a quarter of the cache");
        p.read(2).unwrap();
        assert!(p.units.contains_key(&2), "a unit of a quarter of the cache");
    }

    // spec/history.md §8: dropping destroys every local copy; notes/local-store.md: a rollback to a
    // savepoint keeps knowing that a slot's spilled row went stale before it, so deleting the slot
    // after deletes that row.
    #[test]
    fn a_rollback_keeps_a_stale_spill_known() {
        let (mut p, b, _r, mut rng) = fresh(StoreConfig { spill_bytes: 20, ..small() });
        let mut d = p.begin().unwrap();
        let slot = p.alloc(&mut d).unwrap();
        p.txn_write(&mut d, slot, vec![1; 40], false, &mut rng).unwrap();
        assert!(d.spills > 0, "spilled");
        p.txn_write(&mut d, slot, vec![2; 2], false, &mut rng).unwrap();
        let m = d.mark();
        p.txn_write(&mut d, slot, vec![3; 2], false, &mut rng).unwrap();
        d.rollback_to(m);
        p.txn_delete(&mut d, slot, false);
        p.commit(d, &mut rng).unwrap();
        assert_eq!(rows(&b, b'u'), 0, "a unit row left");
    }

    // A commit holding a table page still taken out for change is refused before it writes
    // anything: the misuse leaves the store open (only a failed durable write closes it).
    #[test]
    fn a_commit_with_a_page_left_out_is_refused_and_the_store_stays_open() {
        let (mut p, _b, _r, mut rng) = fresh(small());
        let mut d = p.begin().unwrap();
        let slot = p.alloc(&mut d).unwrap();
        p.txn_put_page(&mut d, slot, Page::Leaf(Vec::new()), false, &mut rng).unwrap();
        p.txn_take_page(&mut d, slot).unwrap();
        assert!(matches!(p.commit(d, &mut rng), Err(Error::Corrupt(_))));
        assert_eq!(p.read(slot).unwrap(), None, "still open, nothing written");
    }

    // notes/local-store.md, Failed writes: a commit whose sync failed is
    // `Unknown`, not the backend's error.
    #[test]
    fn a_commit_whose_sync_failed_is_unknown() {
        let faults = crate::Faults::new();
        let (b, r) = (MemoryBackend::with_faults(faults.clone()), MemoryRoot::with_faults(faults.clone()));
        let mut rng = SeededRng::from_u64(0);
        let [mut p] = created(Box::new(b), Box::new(r), small(), b"catalog".to_vec(), &mut rng).unwrap();
        let mut d = p.begin().unwrap();
        p.txn_write(&mut d, 0, b"again".to_vec(), false, &mut rng).unwrap();
        faults.at(0, crate::Fault::Unsynced);
        assert!(matches!(p.commit(d, &mut rng), Err(Error::Unknown)));
        assert!(matches!(p.read(0), Err(Error::Broken)));
    }

    // notes/local-store.md, Key tree: the node cache holds at most
    // `node_cache` decrypted nodes, emptied when full, however many a read walks.
    #[test]
    fn the_node_cache_holds_within_its_count() {
        let cfg = StoreConfig { node_cache: 3, ..small() };
        let (mut p, b, r, mut rng) = fresh(cfg);
        let mut d = p.begin().unwrap();
        let slots: Vec<u64> = (0..200).map(|_| p.alloc(&mut d).unwrap()).collect();
        for &s in &slots {
            p.txn_write(&mut d, s, vec![1; 4], false, &mut rng).unwrap();
        }
        p.commit(d, &mut rng).unwrap();
        let [mut p] = Pager::open(Box::new(b), Box::new(r), cfg).unwrap();
        let mut most = 0;
        for &s in &slots {
            assert!(p.read(s).unwrap().is_some());
            most = most.max(p.nodes.len());
        }
        assert_eq!(most, 3, "nodes held");
    }

    // spec/history.md §8: dropping destroys every local copy; notes/local-store.md, Key tree: the
    // tree has the levels its slots need; slots are never reused; empty nodes disappear.
    #[test]
    fn full_tree() {
        let cfg = StoreConfig { arity: 2, ..StoreConfig::default() };
        let (mut p, b, _r, mut rng) = fresh(cfg);
        let mut d = p.begin().unwrap();
        for _ in 1..8 {
            let s = p.alloc(&mut d).unwrap();
            p.txn_write(&mut d, s, vec![1], false, &mut rng).unwrap();
        }
        p.commit(d, &mut rng).unwrap();
        // Levels 0 and 1 below the top: 4 + 2 nodes.
        assert_eq!(rows(&b, b'n'), 6);
        let mut d = p.begin().unwrap();
        for s in 1..8 {
            p.txn_delete(&mut d, s, false);
        }
        p.commit(d, &mut rng).unwrap();
        assert_eq!(rows(&b, b'n'), 0);
        assert_eq!(rows(&b, b'u'), 0);
    }

    // notes/local-store.md, Key tree; notes/principles.md, Check scaling. A write rewrites its
    // units and one path of the tree, as long as the slots need: a commit writing one unit seals
    // it, a node per level below the top and the top (and the old top, when it adds a level), at
    // every size, and a reopen reads every unit through the grown tree.
    #[test]
    fn a_write_seals_one_path_as_tall_as_the_slots_need() {
        let cfg = StoreConfig { arity: 2, ..StoreConfig::default() };
        let (mut p, b, r, mut rng) = fresh(cfg);
        for n in 1..40u64 {
            let before: std::collections::HashSet<_> = b.dump().into_iter().collect();
            let mut d = p.begin().unwrap();
            let s = p.alloc(&mut d).unwrap();
            p.txn_write(&mut d, s, s.to_be_bytes().to_vec(), false, &mut rng).unwrap();
            p.commit(d, &mut rng).unwrap();
            let sealed = b.dump().into_iter().filter(|kv| !before.contains(kv) && kv.0 != ROW_R).count();
            // a commit that adds a level also writes the old top as a node
            let grew = height(2, n + 1) > height(2, n);
            assert_eq!(sealed, 1 + height(2, n + 1) as usize + usize::from(grew), "slot {s}");
        }
        let [mut p] = Pager::open(Box::new(b.clone()), Box::new(r), cfg).unwrap();
        for s in 1..40u64 {
            assert_eq!(p.read(s).unwrap(), Some(s.to_be_bytes().to_vec()), "slot {s}");
        }
        assert_eq!(p.read(40).unwrap(), None);
    }

    // spec/history.md §8: dropping destroys every local copy; notes/local-store.md, Key tree: a shredded delete in a
    // commit that adds two levels and leaves the old top empty still rotates the root, so the
    // deleted unit is unrecoverable from every byte the device was ever given.
    #[test]
    fn a_shred_that_empties_the_old_top_while_growing_two_levels_rotates_the_root() {
        let (b, r) = (MemoryBackend::new(), MemoryRoot::new());
        b.record_history();
        let cfg = StoreConfig { arity: 2, ..StoreConfig::default() };
        let mut rng = SeededRng::from_u64(0);
        let [mut p] = created(Box::new(b.clone()), Box::new(r), cfg, b"catalog".to_vec(), &mut rng).unwrap();
        let mut d = p.begin().unwrap();
        let s = p.alloc(&mut d).unwrap();
        p.txn_write(&mut d, s, b"MARK-secret".to_vec(), false, &mut rng).unwrap();
        p.commit(d, &mut rng).unwrap();
        // two slots under the top alone; the next three take the tree to three levels
        let mut d = p.begin().unwrap();
        p.txn_delete(&mut d, 0, false);
        p.txn_delete(&mut d, s, true);
        for _ in 0..3 {
            p.alloc(&mut d).unwrap();
        }
        let epoch = p.file().unwrap().epoch();
        p.commit(d, &mut rng).unwrap();
        assert_eq!(p.file().unwrap().epoch(), epoch + 1, "the root rotated");
        let keys = p.forensic_keys().unwrap();
        let found = crate::forensic::attack(&crate::Evidence::of(keys, &b), None);
        assert!(!found.iter().any(|f| f.plain.windows(11).any(|w| w == b"MARK-secret")));
    }

    // notes/local-store.md, Savepoints: nested ones each restore their own mark.
    #[test]
    fn a_savepoint_restores_its_own_mark() {
        let (mut p, _b, _r, mut rng) = fresh(small());
        let mut d = p.begin().unwrap();
        let s = p.alloc(&mut d).unwrap();
        p.txn_write(&mut d, s, vec![1], false, &mut rng).unwrap();
        let outer = d.mark();
        for i in 0..100u8 {
            p.txn_write(&mut d, s, vec![2, i], false, &mut rng).unwrap();
            p.txn_put_blob(&mut d, BlobId([9; 32]), vec![i], &mut rng).unwrap();
        }
        let inner = d.mark();
        p.txn_write(&mut d, s, vec![3], false, &mut rng).unwrap();
        p.txn_write(&mut d, s, vec![4], false, &mut rng).unwrap();
        d.release(inner);
        let inner = d.mark();
        p.txn_write(&mut d, s, vec![5], false, &mut rng).unwrap();
        d.rollback_to(inner);
        assert_eq!(p.txn_read(&d, s).unwrap(), Some(vec![4]));
        d.rollback_to(outer);
        assert_eq!(p.txn_read(&d, s).unwrap(), Some(vec![1]));
        assert_eq!(p.txn_get_blob(&d, &BlobId([9; 32]), 0, 1).unwrap(), None);
    }

    // spec/history.md §8: dropping destroys every local copy, no fingerprint left; spec/wire.md §5:
    // Padmé; notes/local-store.md, Row padding: a row's length shows only its Padmé class, at least `UNIT_MIN` for units, and
    // the plaintext round-trips at every length around the class boundaries.
    #[test]
    fn row_lengths_show_only_the_class() {
        let key = Secret32::from_bytes([7; 32]);
        let mut rng = SeededRng::from_u64(0);
        let (unit, node) = (unit_row(0, 5, 9), node_row(0, 1, 3, 9));
        let sealed = |row: &[u8], len: usize, rng: &mut SeededRng| seal(&key, row, &vec![0xa5; len], rng).unwrap();
        assert_eq!(sealed(&unit, 0, &mut rng).len(), sealed(&unit, UNIT_MIN - 1, &mut rng).len(), "below the floor: one length");
        assert_eq!(sealed(&unit, 4200, &mut rng).len(), sealed(&unit, 4220, &mut rng).len(), "one class at 4 KB");
        assert!(sealed(&node, 1, &mut rng).len() < sealed(&unit, 1, &mut rng).len(), "no floor for tree nodes");
        // the class, from the rule: Padmé of the plaintext and its marker, units at least `UNIT_MIN`
        let class = |floor: usize, len: usize| padme(len + 1).max(floor);
        for (row, floor) in [(&unit, UNIT_MIN), (&node, 0)] {
            let mut lens: Vec<usize> = (0..=16).collect();
            for len in 0..9000 {
                if class(floor, len) != class(floor, len + 1) {
                    lens.extend([len, len + 1]);
                }
            }
            for len in lens {
                let plain: Vec<u8> = (0..len).map(|i| (i % 3) as u8).collect();
                let v = seal(&key, row, &plain, &mut rng).unwrap();
                assert_eq!(v.len(), NONCE_LEN + class(floor, len) + aead::TAG_LEN, "len {len}");
                assert_eq!(open(&key, row, &v).unwrap(), plain, "len {len}");
            }
        }
        // A trailing zero in the plaintext survives (the marker ends the scan).
        let v = seal(&key, &unit, &[0, 0x80, 0], &mut rng).unwrap();
        assert_eq!(open(&key, &unit, &v).unwrap(), vec![0, 0x80, 0]);
    }

    // spec/wire.md §5: `P || 0x80 || zeros`; notes/local-store.md, Row padding: open accepts only that, at exactly the class length.
    #[test]
    fn row_padding_rejects_other_shapes() {
        let key = Secret32::from_bytes([5; 32]);
        let (unit, node) = (unit_row(0, 3, 1), node_row(0, 0, 2, 1));
        let raw = |row: &[u8], padded: &[u8]| {
            let mut out = [&[0u8; NONCE_LEN][..], padded].concat();
            aead::seal_drawn(key.expose(), row, &mut out, &mut SeededRng::from_u64(1)).unwrap();
            out
        };
        let mut marker_then_byte = vec![0x80; 1];
        marker_then_byte.resize(UNIT_MIN, 0);
        marker_then_byte[UNIT_MIN - 1] = 1;
        let mut short = vec![9u8; 10];
        short.push(0x80);
        for (row, padded) in [(&unit, vec![]), (&unit, vec![0; UNIT_MIN]), (&unit, marker_then_byte), (&unit, short.clone()), (&node, vec![0x80, 0])] {
            assert_eq!(open(&key, row, &raw(row, &padded)), Err(Error::Corrupt("row padding")), "{padded:?}");
        }
        short.resize(padme(11), 0);
        assert_eq!(open(&key, &node, &raw(&node, &short)).unwrap(), vec![9; 10], "the same bytes are a valid node row");
    }

    /// A step of `growth_erasure_and_crashes`: a new unit (or a bare allocation), a rewrite or a
    /// delete of a live unit picked by index, with its shred flag.
    #[derive(Clone, Debug)]
    enum TreeOp {
        New,
        Alloc,
        Write(usize, bool),
        Delete(usize, bool),
    }

    fn tree_op() -> impl proptest::strategy::Strategy<Value = TreeOp> {
        use proptest::prelude::*;
        prop_oneof![
            3 => Just(TreeOp::New),
            1 => Just(TreeOp::Alloc),
            2 => (any::<usize>(), any::<bool>()).prop_map(|(i, s)| TreeOp::Write(i, s)),
            2 => (any::<usize>(), any::<bool>()).prop_map(|(i, s)| TreeOp::Delete(i, s)),
        ]
    }

    proptest::proptest! {
        // spec/crypto.md, Deleted stays deleted; spec/commits.md §4, spec/history.md §5; notes/local-store.md, Key tree:
        // random commits over a binary key tree that grows a level every few commits, with
        // crashes at any durable write (and in the recovery after it), checked against a model:
        // the store holds exactly the committed state (before or after a crashed commit, never
        // between), a slot it never wrote reads as absent, no key is reachable twice from the
        // root, and no version superseded by a committed shredded write or delete of its slot is
        // recoverable from every byte the device was ever given with every key it yields now.
        #[test]
        fn growth_erasure_and_crashes(txns in proptest::collection::vec((proptest::collection::vec(tree_op(), 1..8), proptest::option::of(0u64..4)), 1..14)) {
            use proptest::{prop_assert, prop_assert_eq};
            let faults = crate::Faults::new();
            let (b, r) = (MemoryBackend::with_faults(faults.clone()), MemoryRoot::with_faults(faults.clone()));
            b.record_history();
            let cfg = StoreConfig { arity: 2, ..StoreConfig::default() };
            let mut rng = SeededRng::from_u64(0);
            let [mut p] = created(Box::new(b.clone()), Box::new(r.clone()), cfg, b"catalog".to_vec(), &mut rng).unwrap();
            let mark = |n: u64| format!("MARK{n:08}").into_bytes();
            let (mut marks, mut live) = (0u64, BTreeMap::from([(0u64, b"catalog".to_vec())]));
            // committed versions superseded without shredding, by slot; versions a shred erased
            let mut pending: BTreeMap<u64, Vec<Vec<u8>>> = BTreeMap::new();
            let mut erased: Vec<Vec<u8>> = Vec::new();
            let mut slots = 1u64;
            for (ops, crash) in txns {
                let mut d = p.begin().unwrap();
                let mut after = live.clone();
                let mut shredded: BTreeMap<u64, bool> = BTreeMap::new();
                for op in ops {
                    let keys: Vec<u64> = after.keys().copied().collect();
                    match op {
                        TreeOp::New | TreeOp::Alloc => {
                            let s = p.alloc(&mut d).unwrap();
                            if matches!(op, TreeOp::New) {
                                marks += 1;
                                p.txn_write(&mut d, s, mark(marks), false, &mut rng).unwrap();
                                after.insert(s, mark(marks));
                            }
                        }
                        TreeOp::Write(i, sh) if !keys.is_empty() => {
                            let s = keys[i % keys.len()];
                            marks += 1;
                            p.txn_write(&mut d, s, mark(marks), sh, &mut rng).unwrap();
                            after.insert(s, mark(marks));
                            *shredded.entry(s).or_default() |= sh;
                        }
                        TreeOp::Delete(i, sh) if !keys.is_empty() => {
                            let s = keys[i % keys.len()];
                            p.txn_delete(&mut d, s, sh);
                            after.remove(&s);
                            *shredded.entry(s).or_default() |= sh;
                        }
                        _ => {}
                    }
                }
                let next_slots = d.meta.next_slot;
                if let Some(n) = crash {
                    faults.at(n, crate::Fault::Crash);
                }
                let ok = p.commit(d, &mut rng).is_ok();
                let committed = if faults.crashed() || !ok {
                    drop(p);
                    faults.revive();
                    // a crash in the recovery too
                    faults.at(0, crate::Fault::Crash);
                    drop(Pager::open::<1>(Box::new(b.clone()), Box::new(r.clone()), cfg));
                    faults.revive();
                    [p] = Pager::open(Box::new(b.clone()), Box::new(r.clone()), cfg).unwrap();
                    let state: BTreeMap<u64, Vec<u8>> = (0..next_slots).filter_map(|s| p.read(s).unwrap().map(|v| (s, v))).collect();
                    prop_assert!(state == live || state == after, "torn state after a crash");
                    // a commit of allocations alone shows only in the slots allocated
                    state == after && (state != live || p.meta().next_slot == next_slots)
                } else {
                    faults.revive();
                    true
                };
                if committed {
                    for (s, sh) in shredded {
                        let old = live.get(&s).cloned();
                        let earlier = pending.entry(s).or_default();
                        earlier.extend(old);
                        if sh {
                            erased.append(earlier);
                        }
                    }
                    live = after;
                    slots = next_slots;
                }
                prop_assert_eq!(p.meta().next_slot, slots);
                for s in 0..slots + 8 {
                    prop_assert_eq!(p.read(s).unwrap(), live.get(&s).cloned(), "slot {}", s);
                }
                let keys = p.forensic_keys().unwrap();
                prop_assert_eq!(keys.iter().collect::<BTreeSet<_>>().len(), keys.len(), "a key reached twice");
                let found = crate::forensic::attack(&crate::Evidence::of(keys, &b), None);
                let has = |m: &[u8]| found.iter().any(|f| f.plain.windows(m.len()).any(|w| w == m));
                for m in live.values() {
                    prop_assert!(has(m), "a live unit the attack cannot read: the attack is blind");
                }
                for m in &erased {
                    prop_assert!(!has(m), "erased {} recoverable", String::from_utf8_lossy(m));
                }
            }
        }
    }
}
