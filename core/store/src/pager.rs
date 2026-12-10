//! Encrypted units on a key tree (notes/local-store.md, Key tree; layout in its Implementation
//! section).
//!
//! A unit is a byte string addressed by a slot number. Each version of a unit is a backend row
//! `u slot ver` encrypted under its own random key. Unit keys sit in the leaves of an `arity`-ary
//! tree with as many levels as the slots allocated so far need (`height`); a tree node lists its
//! present children as `(index, key, ver)` and is a row `n level index ver` encrypted under its
//! own key, held by its parent; the top node also holds the store's meta and is encrypted under
//! the root key from `RootStorage`.
//!
//! A transaction writes new row versions (`ver` = its number), so the committed tree stays
//! readable until the commit point. Without erasure the commit point is one backend batch that
//! writes the new top node and the pointer row `r` and deletes the superseded rows. With erasure
//! (a shredded write or delete) every touched node on a shredded path, the top included, gets a
//! fresh key: batch A writes the new rows, a journal and the pending pointer `p`; the new root
//! record is stored (the commit point, and the moment the old keys become unrecoverable); batch B
//! moves `r`, deletes old rows and the journal. Open finishes or rolls back from the journal.
//! Large transactions spill unit rows early under journal rows; their keys stay in memory.

use crate::btree::Page;
use crate::backend::{Backend, BackendError, BackendView, KeyValue, WriteBatch, lock};
use crate::codec::{R, W};
use crate::root::{RootRecord, RootStorage};
use crate::Error;
use osis_base::BlobId;
use osis_crypto::aead::{self, NONCE_LEN, TAG_LEN};
use osis_crypto::{CryptoRngCore, Secret32, Zeroizing, padme};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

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

fn unit_row(slot: u64, ver: u64) -> Vec<u8> {
    W::new().u8(b'u').u64(slot).u64(ver).take()
}
fn node_row(level: u32, idx: u64, ver: u64) -> Vec<u8> {
    W::new().u8(b'n').u8(level as u8).u64(idx).u64(ver).take()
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

/// Store-wide state kept in the top node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Meta {
    pub arity: u32,
    pub page_max: u32,
    pub next_slot: u64,
    pub next_ver: u64,
    /// Slot of the catalog table's root page (`u64::MAX` before the store layer sets it).
    pub catalog: u64,
    /// This open of the store has drawn its node log incarnation (nodelog.rs). Never encoded, so
    /// false after every open; carried in the transaction like the rest, so a transaction that
    /// draws and aborts, suspended or not, leaves it undrawn.
    pub log_drawn: bool,
}

impl Meta {
    const LEN: usize = 2 * 4 + 3 * 8;
    fn encode(&self, w: &mut W) {
        w.u32(self.arity).u32(self.page_max).u64(self.next_slot).u64(self.next_ver).u64(self.catalog);
    }
    fn decode(r: &mut R) -> Result<Meta, Error> {
        Ok(Meta { arity: r.u32()?, page_max: r.u32()?, next_slot: r.u64()?, next_ver: r.u64()?, catalog: r.u64()?, log_drawn: false })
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
    let mut nonce = [0u8; NONCE_LEN];
    rng.fill_bytes(&mut nonce);
    let len = NONCE_LEN + padded_len(row, plaintext.len());
    // `nonce || padded plaintext`, sealed in place: once sealed it holds no plaintext, so unlike
    // a padded copy it needs no wipe (`Zeroizing` byte by byte was half of a seal's work)
    let mut out = Vec::with_capacity(len + TAG_LEN);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(plaintext);
    out.push(0x80);
    out.resize(len, 0);
    let (_, padded) = out.split_at_mut(NONCE_LEN);
    match aead::seal_in_place(key.expose(), &nonce, row, padded) {
        Ok(tag) => {
            out.extend_from_slice(&tag);
            Ok(out)
        }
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
    Plain { data: Vec<u8>, shred: bool, page: Option<Arc<Page>> },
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
            DirtyUnit::Plain { data, .. } => Some(std::borrow::Cow::Borrowed(data)),
            DirtyUnit::Page { page, len, .. } => {
                let data = page.encode();
                debug_assert_eq!(data.len(), *len);
                Some(std::borrow::Cow::Owned(data))
            }
            DirtyUnit::Taken { .. } | DirtyUnit::Spilled { .. } | DirtyUnit::Deleted { .. } => None,
        }
    }
}

/// A transaction's uncommitted changes.
#[derive(Clone, Default)]
pub(crate) struct Dirty {
    /// Its version, taken when it first puts rows on the backend (a spill or its commit): a
    /// transaction that stores nothing takes none, so the versions and the rows named by them
    /// are a function of what was stored, not of how many transactions ran.
    ver: Option<u64>,
    pub meta: Meta,
    units: HashMap<u64, DirtyUnit>,
    plain_bytes: usize,
    /// Blobs written (`Some`) or deleted (`None`), the last change of each.
    blobs: HashMap<BlobId, Option<Vec<u8>>>,
    /// Spill journal records written (`0..spills`).
    spills: u32,
    /// Slots changed after spilling: their spilled row is rewritten at the next spill or the
    /// commit, or deleted at commit if the slot is then deleted.
    dead_spills: BTreeSet<u64>,
    /// What the first change of each slot and blob under each open savepoint replaced, oldest
    /// first (`DirtyMark`): bounded by what the savepoint touched, not by how often.
    undo: Vec<DirtyUndo>,
    /// The open savepoints, innermost last, each with the slots and blobs it has an `undo` entry
    /// for. While any is open nothing spills (a rollback to one restores memory only).
    open: Vec<(HashSet<u64>, HashSet<BlobId>)>,
}

/// A change undone by a rollback to a savepoint: what it replaced.
#[derive(Clone)]
enum DirtyUndo {
    /// The slot's previous state, and whether it was in `dead_spills`.
    Unit(u64, Option<DirtyUnit>, bool),
    Blob(BlobId, Option<Option<Vec<u8>>>),
}

/// A savepoint of a transaction's changes (`Pager::mark`).
pub(crate) struct DirtyMark {
    undo: usize,
    open: usize,
    meta: Meta,
    plain_bytes: usize,
}

impl Dirty {
    pub fn is_empty(&self) -> bool {
        self.units.is_empty() && self.blobs.is_empty() && self.spills == 0
    }

    /// Sets a slot's state, keeping `plain_bytes` and `dead_spills`.
    fn set_unit(&mut self, slot: u64, u: DirtyUnit) {
        let dead = self.dead_spills.contains(&slot);
        self.plain_bytes = self.plain_bytes.saturating_add(u.plain_len());
        let old = self.units.insert(slot, u);
        self.plain_bytes = self.plain_bytes.saturating_sub(old.as_ref().map_or(0, DirtyUnit::plain_len));
        if matches!(old, Some(DirtyUnit::Spilled { .. })) {
            self.dead_spills.insert(slot);
        }
        if self.open.last_mut().is_some_and(|l| l.0.insert(slot)) {
            self.undo.push(DirtyUndo::Unit(slot, old, dead));
        }
    }

    fn set_blob(&mut self, id: BlobId, b: Option<Vec<u8>>) {
        let old = self.blobs.insert(id, b);
        if self.open.last_mut().is_some_and(|l| l.1.insert(id)) {
            self.undo.push(DirtyUndo::Blob(id, old));
        }
    }

    /// Opens a savepoint.
    pub fn mark(&mut self) -> DirtyMark {
        self.open.push(Default::default());
        DirtyMark { undo: self.undo.len(), open: self.open.len(), meta: self.meta, plain_bytes: self.plain_bytes }
    }

    /// Closes savepoint `m` keeping its changes (an outer savepoint may still undo them).
    pub fn release(&mut self, m: DirtyMark) {
        debug_assert_eq!(m.open, self.open.len(), "savepoints release innermost first");
        let inner = self.open.pop().unwrap_or_default();
        match self.open.last_mut() {
            // its entries restore the outer one's values too: a slot unchanged since that mark
            Some(outer) => {
                outer.0.extend(inner.0);
                outer.1.extend(inner.1);
            }
            None => self.undo.clear(),
        }
    }

    /// Undoes every change since savepoint `m` and closes it.
    pub fn rollback_to(&mut self, m: DirtyMark) {
        debug_assert_eq!(m.open, self.open.len(), "savepoints roll back innermost first");
        while self.undo.len() > m.undo {
            match self.undo.pop() {
                Some(DirtyUndo::Unit(slot, old, dead)) => {
                    match old {
                        Some(u) => self.units.insert(slot, u),
                        None => self.units.remove(&slot),
                    };
                    if dead {
                        self.dead_spills.insert(slot);
                    } else {
                        self.dead_spills.remove(&slot);
                    }
                }
                Some(DirtyUndo::Blob(id, old)) => {
                    match old {
                        Some(b) => self.blobs.insert(id, b),
                        None => self.blobs.remove(&id),
                    };
                }
                None => break,
            }
        }
        self.meta = m.meta;
        self.plain_bytes = m.plain_bytes;
        self.open.pop();
        if self.open.is_empty() {
            self.undo.clear();
        }
    }

    pub fn open_savepoints(&self) -> usize {
        self.open.len()
    }
}

/// Finishes or rolls back an interrupted commit and loads the committed top: (epoch, root key,
/// top version, meta, top node). The stored shape overrides `cfg`'s.
fn recover(backend: &mut dyn Backend, root: &mut dyn RootStorage, cfg: &mut StoreConfig) -> Result<(u64, Secret32, u64, Meta, Node), Error> {
    root.repair().map_err(Error::Root)?;
    let rec = root.load().map_err(Error::Root)?.ok_or(Error::NoStore)?;
    if let Some(p) = backend.get(ROW_P)? {
        let (p_epoch, p_ver) = read_pointer(&p)?;
        // the root record stored was the commit point: finish, else roll back
        let committed = p_epoch == rec.epoch;
        let mut batch = WriteBatch::new();
        for (k, v) in backend.scan_prefix(&W::new().u8(JOURNAL).u64(p_ver).0, usize::MAX)? {
            Journal::decode(&v)?.settle(committed, &mut batch);
            batch.delete(k);
        }
        if committed {
            batch.put(ROW_R.to_vec(), pointer(p_epoch, p_ver));
        }
        batch.delete(ROW_P.to_vec());
        backend.commit(batch)?;
    }
    // Journals left by spills of transactions that never committed.
    rollback(backend, &[JOURNAL])?;
    let (epoch, ver) = read_pointer(&backend.get(ROW_R)?.ok_or(Error::NoStore)?)?;
    if epoch != rec.epoch {
        return Err(Error::Corrupt("root epoch"));
    }
    let row = top_row(ver);
    let v = backend.get(&row)?.ok_or(Error::Corrupt("top node missing"))?;
    let plain = Zeroizing::new(open(&rec.key, &row, &v)?);
    let mut r = R::new(&plain);
    let meta = Meta::decode(&mut r)?;
    let top = Node::decode(&mut r, meta.arity)?;
    r.end()?;
    cfg.arity = meta.arity;
    cfg.page_max = meta.page_max as usize;
    cfg.validate()?;
    Ok((epoch, rec.key, ver, meta, top))
}

/// A unit's plain bytes and, where it was read or written as a table page, the page decoded.
type CachedUnit = (Vec<u8>, Option<Arc<Page>>);

pub(crate) struct Pager {
    backend: Box<dyn Backend>,
    root: Box<dyn RootStorage>,
    cfg: StoreConfig,
    epoch: u64,
    root_key: Secret32,
    top_ver: u64,
    /// Next transaction version (`Dirty::ver`): never repeats within a session, aborted ones that
    /// spilled included.
    next_ver: u64,
    /// Versions of transactions that spilled and have not committed (aborted unless running).
    open_spills: BTreeSet<u64>,
    meta: Meta,
    top: Arc<Node>,
    /// Committed tree nodes below the top by (level, index); `None`: absent.
    nodes: HashMap<(u32, u64), Option<Arc<Node>>>,
    /// Committed units read or written: their plain bytes and, for one read as a table page,
    /// the page decoded (`page`). Bounded by `unit_cache_bytes` (`cached_bytes`).
    units: HashMap<u64, CachedUnit>,
    unit_bytes: usize,
    /// Table pages decoded since the open (`Store::pages_decoded`).
    decoded: u64,
    /// A write failed: the transaction that made it goes no further, and the next `begin`
    /// recovers in place first.
    failed: bool,
    /// A write's outcome is unknown (its sync failed, or recovering in place after a failed
    /// commit failed too): every call fails `Broken` until a recovery in place (`begin`, at the
    /// earliest at the retry's time) reads what the disk holds.
    lost: Option<Retry>,
    /// `Store::writes`.
    writes: crate::Writes,
    /// A view's pager (`Pager::view`): what it decrypts is kept in the views' cache, and it
    /// writes nothing.
    view: Option<Arc<ViewCache>>,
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

/// The rows of a view's pager: a backend view, which takes no write.
struct ViewRows(Arc<dyn BackendView>);

impl Backend for ViewRows {
    fn view(&self) -> Result<Arc<dyn BackendView>, BackendError> {
        Ok(self.0.clone())
    }
    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, BackendError> {
        self.0.get(key)
    }
    fn scan(&self, start: &[u8], end: Option<&[u8]>, limit: usize) -> Result<Vec<KeyValue>, BackendError> {
        self.0.scan(start, end, limit)
    }
    fn commit(&mut self, _: WriteBatch) -> Result<(), BackendError> {
        Err(BackendError::Io("a store view is read only".into()))
    }
    fn read_blob(&self, id: &BlobId, offset: u64, len: usize) -> Result<Option<Vec<u8>>, BackendError> {
        self.0.read_blob(id, offset, len)
    }
    fn blob_len(&self, id: &BlobId) -> Result<Option<u64>, BackendError> {
        self.0.blob_len(id)
    }
}

/// A view's pager holds no root: it reads under the root key the view began with.
struct NoRoot;

impl RootStorage for NoRoot {
    fn load(&self) -> Result<Option<RootRecord>, BackendError> {
        Ok(None)
    }
    fn store(&mut self, _: &RootRecord) -> Result<(), BackendError> {
        Err(BackendError::Io("a store view is read only".into()))
    }
    fn erase(&mut self) -> Result<(), BackendError> {
        Err(BackendError::Io("a store view is read only".into()))
    }
}

/// The committed store as one commit left it (`Pager::committed`): what a view's pagers read.
#[derive(Clone)]
pub(crate) struct Committed {
    rows: Arc<dyn BackendView>,
    cfg: StoreConfig,
    epoch: u64,
    root_key: Secret32,
    top_ver: u64,
    meta: Meta,
    top: Arc<Node>,
    cache: Arc<ViewCache>,
}

impl Committed {
    /// A pager reading it, its own caches empty (the views' cache shared).
    pub fn pager(&self) -> Pager {
        let mut p = Pager::new(Box::new(ViewRows(self.rows.clone())), Box::new(NoRoot), self.cfg, self.epoch, self.root_key.clone(), self.top_ver, self.meta, self.top.clone());
        p.view = Some(self.cache.clone());
        p
    }
}

/// The wait after a store whose write's outcome is unknown first fails to recover, doubling up
/// to `RETRY_MAX` (minor consequence: each attempt reopens the backend, which may scan the file;
/// at 0 a failing device costs that on every call, at infinity it never recovers in place).
const RETRY_FIRST: Duration = Duration::from_secs(1);
/// The longest wait between attempts (minor consequence: recovery comes up to this late after
/// the device works again; at 0 as `RETRY_FIRST`'s, at infinity it stops retrying).
const RETRY_MAX: Duration = Duration::from_secs(60);

/// When a lost store next tries to recover in place, and the wait after that.
#[derive(Clone, Copy, Debug)]
struct Retry {
    at: Instant,
    wait: Duration,
}

impl Retry {
    fn failed(&mut self) {
        self.at = Instant::now() + self.wait;
        self.wait = (self.wait * 2).min(RETRY_MAX);
    }
}

impl Pager {
    /// Creates a store whose catalog root (slot 0) holds `catalog`, in one batch, then stores
    /// the root record: a crash before that leaves no root, and `create` can run again.
    /// Refuses if the root storage already holds a root.
    pub fn create(backend: Box<dyn Backend>, root: Box<dyn RootStorage>, cfg: StoreConfig, catalog: Vec<u8>, rng: &mut dyn CryptoRngCore) -> Result<Pager, Error> {
        cfg.validate()?;
        if root.load().map_err(Error::Root)?.is_some() {
            return Err(Error::Exists);
        }
        let root_key = Secret32::random(rng);
        let page_max = u32::try_from(cfg.page_max).map_err(|_| Error::Misuse("config"))?;
        let meta = Meta { arity: cfg.arity, page_max, next_slot: 0, next_ver: 1, catalog: u64::MAX, log_drawn: false };
        let mut p = Pager::new(backend, root, cfg, 1, root_key, 0, meta, Arc::default());
        let mut d = p.begin()?;
        let slot = p.alloc(&mut d)?;
        p.txn_write(&mut d, slot, catalog, false, rng)?;
        d.meta.catalog = slot;
        p.commit(d, rng)?;
        let record = RootRecord { epoch: 1, key: p.root_key.clone() };
        p.root.store(&record).map_err(Error::Root)?;
        Ok(p)
    }

    #[allow(clippy::too_many_arguments)]
    fn new(backend: Box<dyn Backend>, root: Box<dyn RootStorage>, cfg: StoreConfig, epoch: u64, root_key: Secret32, top_ver: u64, meta: Meta, top: Arc<Node>) -> Pager {
        Pager { backend, root, cfg, epoch, root_key, top_ver, next_ver: meta.next_ver, open_spills: BTreeSet::new(), meta, top, nodes: HashMap::new(), units: HashMap::new(), unit_bytes: 0, decoded: 0, failed: false, lost: None, writes: crate::Writes::default(), view: None }
    }

    /// The committed store as it stands, for views (`Committed`), the views' cache `cache`: its
    /// backend's view, the root key and top. Between transactions only (`begin` rolls back
    /// spills, which a view never reads anyway).
    pub fn committed(&self, cache: &Arc<ViewCache>) -> Result<Committed, Error> {
        self.check()?;
        Ok(Committed { rows: self.backend.view()?, cfg: self.cfg, epoch: self.epoch, root_key: self.root_key.clone(), top_ver: self.top_ver, meta: self.meta, top: self.top.clone(), cache: cache.clone() })
    }

    /// Opens a store, finishing or rolling back an interrupted commit. The stored shape wins
    /// over `cfg.arity` and `cfg.page_max`.
    pub fn open(mut backend: Box<dyn Backend>, mut root: Box<dyn RootStorage>, mut cfg: StoreConfig) -> Result<Pager, Error> {
        let (epoch, key, ver, meta, top) = recover(&mut *backend, &mut *root, &mut cfg)?;
        Ok(Pager::new(backend, root, cfg, epoch, key, ver, meta, Arc::new(top)))
    }

    /// Recovers in place as `open` would, after a failed write: caches emptied, versions not
    /// reused. A sync failing in it loses the store.
    fn recover_in_place(&mut self) -> Result<(), Error> {
        let mut cfg = self.cfg;
        let (epoch, key, ver, meta, top) = match recover(&mut *self.backend, &mut *self.root, &mut cfg) {
            Ok(r) => r,
            Err(e) => {
                match &mut self.lost {
                    Some(r) => r.failed(),
                    None if unsynced(&e) => self.lose(),
                    None => {}
                }
                return Err(e);
            }
        };
        self.next_ver = self.next_ver.max(meta.next_ver);
        (self.cfg, self.epoch, self.root_key, self.top_ver, self.meta, self.top) = (cfg, epoch, key, ver, meta, Arc::new(top));
        self.open_spills.clear();
        self.nodes.clear();
        self.units.clear();
        self.unit_bytes = 0;
        self.failed = false;
        self.lost = None;
        Ok(())
    }

    pub fn writes(&self) -> crate::Writes {
        self.writes
    }

    /// A write failed: its transaction goes no further. One whose sync failed loses the store.
    fn write_failed(&mut self, e: &Error) {
        self.failed = true;
        if unsynced(e) {
            self.lose();
        }
        self.writes.failed += 1;
    }

    /// A write's outcome is unknown: every call fails `Broken`, the next `begin` recovers in
    /// place (reading what the disk holds: a backend's open after a failed sync must, notes/local-store.md),
    /// later ones after a wait if that fails.
    fn lose(&mut self) {
        if self.lost.is_none() {
            self.lost = Some(Retry { at: Instant::now(), wait: RETRY_FIRST });
            self.writes.unknown += 1;
        }
    }

    /// Tests only (`Store::test_copy`).
    pub fn test_copy(&self) -> Result<Pager, Error> {
        let none = || Error::Misuse("test copy: the backend or root has none");
        let backend = self.backend.test_copy_boxed().ok_or_else(none)?;
        let root = self.root.test_copy_boxed().ok_or_else(none)?;
        Ok(Pager { backend, root, root_key: self.root_key.clone(), open_spills: self.open_spills.clone(), top: self.top.clone(), nodes: self.nodes.clone(), units: self.units.clone(), view: self.view.clone(), ..*self })
    }

    pub fn cfg(&self) -> &StoreConfig {
        &self.cfg
    }
    pub fn meta(&self) -> Meta {
        self.meta
    }
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
    pub fn backend(&self) -> &dyn Backend {
        &*self.backend
    }
    fn check(&self) -> Result<(), Error> {
        if self.failed || self.lost.is_some() { Err(Error::Broken) } else { Ok(()) }
    }

    fn arity(&self) -> u64 {
        u64::from(self.meta.arity)
    }
    /// The committed tree's top level (its leaves, the unit keys, sit in level 0's nodes).
    fn top_level(&self) -> u32 {
        height(self.meta.arity, self.meta.next_slot) - 1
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
                    let row = node_row(level, idx, e.ver);
                    let v = self.backend.get(&row)?.ok_or(Error::Corrupt("tree node missing"))?;
                    let plain = Zeroizing::new(open(&e.key, &row, &v)?);
                    let mut r = R::new(&plain);
                    let n = Arc::new(Node::decode(&mut r, self.meta.arity)?);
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
        self.view.as_ref().and_then(|c| c.at(self.epoch))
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
        if self.view.is_some() {
            return Ok(self.view_unit(slot, false)?.map(|u| u.0));
        }
        if let Some(u) = self.units.get(&slot) {
            return Ok(Some(u.0.clone()));
        }
        let Some(e) = self.unit_entry(slot)? else { return Ok(None) };
        let row = unit_row(slot, e.ver);
        let v = self.backend.get(&row)?.ok_or(Error::Corrupt("unit missing"))?;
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
        let row = unit_row(slot, e.ver);
        let v = self.backend.get(&row)?.ok_or(Error::Corrupt("unit missing"))?;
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
        if self.view.is_some() {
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
            Some(DirtyUnit::Plain { data, page, .. }) => Ok(page.insert(Arc::new(self.decode(data)?)).clone()),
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

    /// Starts a transaction, first recovering in place after a failed write (one whose outcome
    /// is unknown once its retry is due: `Broken` before), or rolling back the spills of aborted
    /// transactions.
    pub fn begin(&mut self) -> Result<Dirty, Error> {
        if self.view.is_some() {
            return Ok(self.view_dirty());
        }
        if self.lost.is_some_and(|r| Instant::now() < r.at) {
            return Err(Error::Broken);
        }
        if self.failed || self.lost.is_some() {
            self.recover_in_place()?;
        }
        self.check()?;
        for ver in std::mem::take(&mut self.open_spills) {
            rollback(&mut *self.backend, &W::new().u8(JOURNAL).u64(ver).take()).inspect_err(|e| self.write_failed(e))?;
        }
        Ok(Dirty { meta: self.meta, ..Dirty::default() })
    }

    /// A view's pager's transaction: never committed (`ViewRows`), and no begin's recovery or
    /// rollback of spills.
    pub fn view_dirty(&self) -> Dirty {
        Dirty { meta: self.meta, ..Dirty::default() }
    }

    /// Whether this is a view's pager, which writes nothing.
    pub fn is_view(&self) -> bool {
        self.view.is_some()
    }

    /// `d`'s version, taken now if it has none (`Dirty::ver`).
    fn ver(&mut self, d: &mut Dirty) -> u64 {
        *d.ver.get_or_insert_with(|| {
            let v = self.next_ver;
            self.next_ver += 1;
            v
        })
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
                let row = unit_row(slot, d.ver.ok_or(Error::Corrupt("spilled with no version"))?);
                let v = self.backend.get(&row)?.ok_or(Error::Corrupt("spilled unit missing"))?;
                open(key, &row, &v).map(Some)
            }
            None => self.read(slot),
        }
    }

    /// Writes unit `slot`. `shred`: the previous content must become unrecoverable at commit.
    pub fn txn_write(&mut self, d: &mut Dirty, slot: u64, data: Vec<u8>, shred: bool, rng: &mut dyn CryptoRngCore) -> Result<(), Error> {
        self.check()?;
        let shred = shred || d.units.get(&slot).is_some_and(DirtyUnit::shred);
        d.set_unit(slot, DirtyUnit::Plain { data, shred, page: None });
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

    /// Spills when the unspilled bytes passed `spill_bytes` and no savepoint is open (spilled rows
    /// are on the backend, out of a rollback's reach); a savepoint's release spills what waited.
    pub fn spill_if_due(&mut self, d: &mut Dirty, rng: &mut dyn CryptoRngCore) -> Result<(), Error> {
        if d.plain_bytes > self.cfg.spill_bytes && d.open.is_empty() {
            self.spill(d, rng)?;
        }
        Ok(())
    }

    /// Bytes `offset..offset+len` of a blob as the transaction sees it.
    pub fn txn_get_blob(&self, d: &Dirty, id: &BlobId, offset: u64, len: usize) -> Result<Option<Vec<u8>>, Error> {
        self.check()?;
        match d.blobs.get(id) {
            Some(b) => Ok(b.as_ref().map(|b| crate::backend::blob_slice(b, offset, len))),
            None => Ok(self.backend.read_blob(id, offset, len)?),
        }
    }

    /// The byte length of a blob as the transaction sees it, without reading it.
    pub fn txn_blob_len(&self, d: &Dirty, id: &BlobId) -> Result<Option<u64>, Error> {
        self.check()?;
        match d.blobs.get(id) {
            Some(b) => Ok(b.as_ref().map(|b| b.len() as u64)),
            None => Ok(self.backend.blob_len(id)?),
        }
    }

    /// `seal`, the key noted to the backend in debug builds (the forensic attack,
    /// `Backend::note_sealed`).
    fn seal(&self, key: &Secret32, row: &[u8], plaintext: &[u8], rng: &mut dyn CryptoRngCore) -> Result<Vec<u8>, Error> {
        let v = seal(key, row, plaintext, rng)?;
        #[cfg(debug_assertions)]
        self.backend.note_sealed(&v, key.expose());
        Ok(v)
    }

    /// Writes plain units and blobs early, under a journal record.
    fn spill(&mut self, d: &mut Dirty, rng: &mut dyn CryptoRngCore) -> Result<(), Error> {
        let ver = self.ver(d);
        let mut batch = WriteBatch::new();
        let mut j = Journal::default();
        // a page out for change stays: the operation that took it writes it back
        for (slot, u) in d.units.iter_mut() {
            let Some(data) = u.plain() else { continue };
            let key = Secret32::random(rng);
            let row = unit_row(*slot, ver);
            let sealed = self.seal(&key, &row, &data, rng)?;
            drop(data);
            batch.put(row.clone(), sealed);
            j.new_rows.push(row);
            *u = DirtyUnit::Spilled { key, shred: u.shred() };
        }
        debug_assert!(d.open.is_empty(), "a spill under a savepoint");
        let puts: Vec<BlobId> = d.blobs.iter().filter(|(_, b)| b.is_some()).map(|(id, _)| *id).collect();
        for id in puts {
            let Some(Some(bytes)) = d.blobs.remove(&id) else { continue };
            // A blob already there (content-addressed re-put) survives a rollback.
            if self.backend.blob_len(&id)?.is_none() {
                j.new_blobs.push(id);
            }
            batch.put_blob(id, bytes);
        }
        batch.put(journal_row(ver, d.spills), j.encode());
        self.open_spills.insert(ver);
        d.spills += 1;
        d.plain_bytes = 0;
        self.backend.commit(batch).map_err(Error::from).inspect_err(|e| self.write_failed(e))?;
        Ok(())
    }

    /// Commits a transaction (module doc for the protocol). The result is the outcome: a commit
    /// that fails recovers in place as `open` would and reads its outcome there, durable (a
    /// rotation whose root record was stored is committed: `Ok`). If a backend sync failed, or
    /// that recovery fails too, the outcome is unknown: `Err`, and every call fails `Broken`
    /// until the store is opened again.
    pub fn commit(&mut self, mut d: Dirty, rng: &mut dyn CryptoRngCore) -> Result<(), Error> {
        self.check()?;
        if d.is_empty() && d.meta == self.meta {
            return Ok(());
        }
        if d.units.values().any(|u| matches!(u, DirtyUnit::Taken { .. })) {
            return Err(Error::Corrupt("table page left out for change"));
        }
        let ver = self.ver(&mut d);
        let Err(e) = self.commit_inner(d, ver, rng) else {
            self.writes.committed += 1;
            return Ok(());
        };
        self.writes.failed += 1;
        if unsynced(&e) {
            self.lose();
            return Err(e);
        }
        match self.recover_in_place() {
            Ok(()) if self.top_ver == ver => {
                self.writes.committed += 1;
                Ok(())
            }
            Ok(()) => Err(e),
            Err(_) => {
                self.lose();
                Err(e)
            }
        }
    }

    fn commit_inner(&mut self, mut d: Dirty, ver: u64, rng: &mut dyn CryptoRngCore) -> Result<(), Error> {
        let arity = self.arity();
        let mut batch = WriteBatch::new();
        let mut j = Journal::default();
        let mut changes: BTreeMap<u64, BTreeMap<u32, Option<Entry>>> = BTreeMap::new();
        let mut rotate: BTreeSet<u64> = BTreeSet::new();
        let mut cached: Vec<(u64, Option<CachedUnit>)> = Vec::new();
        let mut units: Vec<(u64, DirtyUnit)> = d.units.drain().collect();
        units.sort_by_key(|(s, _)| *s);
        for (slot, u) in units {
            let old = self.unit_entry(slot)?;
            let row = unit_row(slot, ver);
            let shred = u.shred();
            let u = match u {
                DirtyUnit::Page { page, len, shred } => {
                    let data = page.encode();
                    debug_assert_eq!(data.len(), len);
                    DirtyUnit::Plain { data, shred, page: Some(page) }
                }
                u => u,
            };
            let entry = match u {
                DirtyUnit::Plain { data, page, .. } => {
                    let key = Secret32::random(rng);
                    batch.put(row.clone(), self.seal(&key, &row, &data, rng)?);
                    j.new_rows.push(row);
                    cached.push((slot, Some((data, page))));
                    Some(Entry { key, ver })
                }
                DirtyUnit::Page { .. } | DirtyUnit::Taken { .. } => return Err(Error::Corrupt("table page left out for change")),
                DirtyUnit::Spilled { key, .. } => {
                    cached.push((slot, None));
                    Some(Entry { key, ver })
                }
                DirtyUnit::Deleted { .. } => {
                    if d.dead_spills.contains(&slot) {
                        j.old_rows.push(row);
                    }
                    cached.push((slot, None));
                    None
                }
            };
            if let Some(o) = &old {
                j.old_rows.push(unit_row(slot, o.ver));
                rotate.extend(shred.then_some(slot / arity));
            } else if entry.is_none() {
                continue;
            }
            changes.entry(slot / arity).or_default().insert((slot % arity) as u32, entry);
        }
        // slots this transaction allocated past the tree's cover add levels: the old top becomes
        // node 0 of its level, under a fresh key, and new nodes 0 lead up to the new top
        let old_top = self.top_level();
        let top_level = height(self.meta.arity, d.meta.next_slot) - 1;
        let grows = top_level > old_top;
        let mut new_nodes: Vec<((u32, u64), Option<Node>)> = Vec::new();
        for level in 0..top_level {
            if grows && level == old_top {
                changes.entry(0).or_default();
            }
            let mut next: BTreeMap<u64, BTreeMap<u32, Option<Entry>>> = BTreeMap::new();
            let mut next_rotate = BTreeSet::new();
            for (idx, ch) in changes {
                let old = if level < old_top { self.child_entry(level + 1, idx / arity, (idx % arity) as u32)? } else { None };
                let mut node = if level == old_top && idx == 0 {
                    (*self.top).clone()
                } else if old.is_some() && self.ensure(level, idx)? {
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
                    j.old_rows.push(node_row(level, idx, o.ver));
                }
                let entry = if node.entries.is_empty() {
                    new_nodes.push(((level, idx), None));
                    None
                } else {
                    let key = match &old {
                        Some(o) if !rot => o.key.clone(),
                        _ => Secret32::random(rng),
                    };
                    let row = node_row(level, idx, ver);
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
        let rotating = !rotate.is_empty();
        let meta = Meta { next_ver: ver + 1, ..d.meta };
        let top_key = if rotating { Secret32::random(rng) } else { self.root_key.clone() };
        let top_row = top_row(ver);
        let mut w = W(Vec::with_capacity(Meta::LEN + top.len()));
        meta.encode(&mut w);
        top.encode(&mut w);
        debug_assert_eq!(w.0.len(), Meta::LEN + top.len());
        let plain = Zeroizing::new(w.0);
        batch.put(top_row.clone(), self.seal(&top_key, &top_row, &plain, rng)?);
        j.new_rows.push(top_row);
        j.old_rows.push(self::top_row(self.top_ver));
        for (id, b) in d.blobs.drain() {
            match b {
                Some(bytes) => {
                    if self.backend.blob_len(&id)?.is_none() {
                        j.new_blobs.push(id);
                    }
                    batch.put_blob(id, bytes);
                }
                None => j.old_blobs.push(id),
            }
        }
        // what a committed transaction leaves: the superseded rows and blobs and its journals
        // gone, the pointer at its top
        let settle = |b: &mut WriteBatch, epoch| {
            j.settle(true, b);
            (0..d.spills).for_each(|k| b.delete(journal_row(ver, k)));
            b.put(ROW_R.to_vec(), pointer(epoch, ver));
        };
        let mut epoch = self.epoch;
        if !rotating {
            settle(&mut batch, epoch);
            self.backend.commit(batch)?;
        } else {
            epoch += 1;
            batch.put(journal_row(ver, FINAL), j.encode());
            batch.put(ROW_P.to_vec(), pointer(epoch, ver));
            self.backend.commit(batch)?;
            self.root.store(&RootRecord { epoch, key: top_key.clone() }).map_err(Error::Root)?;
            // Committed: the old root is gone. Clean up.
            let mut b = WriteBatch::new();
            settle(&mut b, epoch);
            b.delete(journal_row(ver, FINAL));
            b.delete(ROW_P.to_vec());
            self.backend.commit(b)?;
        }
        self.root_key = top_key;
        self.epoch = epoch;
        self.top = Arc::new(top);
        self.top_ver = ver;
        self.meta = meta;
        self.open_spills.remove(&ver);
        for (k, n) in new_nodes {
            self.nodes.insert(k, n.map(Arc::new));
        }
        for (slot, data) in cached {
            match data {
                Some((data, page)) => {
                    let n = data.len();
                    self.cache_unit(slot, data);
                    // the page the transaction wrote stays decoded beside its bytes
                    if let (Some(page), Some(u)) = (page, self.units.get_mut(&slot)) {
                        self.unit_bytes = self.unit_bytes.saturating_add(n.saturating_mul(2));
                        u.1 = Some(page);
                    }
                }
                None => {
                    self.units.remove(&slot);
                }
            }
        }
        Ok(())
    }

    /// Every key the current tree yields (root, nodes, units): what an attacker holding the
    /// device now could start from. O(store); shredding tests only.
    pub fn forensic_keys(&mut self) -> Result<Vec<[u8; 32]>, Error> {
        let mut out = vec![*self.root_key.expose()];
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

/// The slot of a unit row (`u slot ver`). Shredding tests only.
pub(crate) fn forensic_unit_slot(row: &[u8]) -> Option<u64> {
    let mut r = R::new(row);
    (r.u8().ok()? == b'u').then(|| r.u64().ok()).flatten()
}

/// Whether a row is stored in the clear: the pointers `r`, `p` and journals `j`. Shredding
/// tests only.
pub(crate) fn forensic_clear_row(row: &[u8]) -> bool {
    row == ROW_R || row == ROW_P || row.first() == Some(&JOURNAL)
}

/// The keys a decrypted tree-node row lists (top node: after the meta). Shredding tests only.
pub(crate) fn forensic_node_keys(row: &[u8], plaintext: &[u8]) -> Vec<[u8; 32]> {
    let mut r = R::new(plaintext);
    let top = match row.first() {
        Some(b't') => true,
        Some(b'n') => false,
        _ => return Vec::new(),
    };
    if top && Meta::decode(&mut r).is_err() {
        return Vec::new();
    }
    let node = Node::decode(&mut r, 65536).ok().filter(|_| r.is_empty());
    node.map(|n| n.entries.values().map(|e| *e.key.expose()).collect()).unwrap_or_default()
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
        let mut p = Pager::create(Box::new(b.clone()), Box::new(r.clone()), cfg, Vec::new(), &mut rng).unwrap();
        // Free the catalog slot: these tests use units only (slots from 1).
        let mut d = p.begin().unwrap();
        p.txn_delete(&mut d, 0, false);
        p.commit(d, &mut rng).unwrap();
        (p, b, r, rng)
    }

    fn rows(b: &MemoryBackend, prefix: u8) -> usize {
        b.dump().iter().filter(|(k, _)| k.first() == Some(&prefix)).count()
    }

    // spec: none (internal). notes/local-store.md, Tables: a shape of 2..=65536 children and pages of 64 bytes or more.
    #[test]
    fn a_config_outside_its_shape_is_misuse() {
        let create = |arity, page_max| {
            let cfg = StoreConfig { arity, page_max, ..StoreConfig::default() };
            Pager::create(Box::new(MemoryBackend::new()), Box::new(MemoryRoot::new()), cfg, Vec::new(), &mut SeededRng::from_u64(0)).err()
        };
        for (arity, page_max) in [(1, 64), (65537, 64), (2, 63)] {
            assert!(matches!(create(arity, page_max), Some(Error::Misuse(_))), "{arity} {page_max}");
        }
        assert!(create(2, 64).is_none() && create(65536, 64).is_none());
    }

    // spec: none (internal). A key-tree node naming a child past its arity is corrupt, as is one naming a child twice.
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

    // spec/history.md §8: dropping destroys every local copy; notes/local-store.md, Key tree: units round-trip and survive reopen; rows hold ciphertext.
    #[test]
    fn units_roundtrip_and_reopen() {
        let (mut p, b, r, mut rng) = fresh(small());
        let mut d = p.begin().unwrap();
        let slots: Vec<u64> = (0..20).map(|_| p.alloc(&mut d).unwrap()).collect();
        assert_eq!(slots.first(), Some(&1), "slot 0 is the catalog's");
        for &s in &slots {
            p.txn_write(&mut d, s, format!("unit {s}").into_bytes(), false, &mut rng).unwrap();
        }
        assert_eq!(p.txn_read(&d, 3).unwrap(), Some(b"unit 3".to_vec()));
        p.commit(d, &mut rng).unwrap();
        assert_eq!(p.epoch(), 1, "no rotation without erasure");
        assert_eq!(rows(&b, b'u'), 20);
        assert!(b.dump().iter().all(|(_, v)| !v.windows(4).any(|w| w == b"unit")));
        let mut p = Pager::open(Box::new(b.clone()), Box::new(r.clone()), StoreConfig::default()).unwrap();
        assert_eq!(p.cfg().arity, 4, "stored shape wins");
        for &s in &slots {
            assert_eq!(p.read(s).unwrap(), Some(format!("unit {s}").into_bytes()));
        }
        assert_eq!(p.read(99).unwrap(), None);
    }

    // spec: none (internal). notes/local-store.md: the pointer row and the root record name one epoch; a root record of
    // another (one restored from elsewhere beside these rows) opens as corrupt.
    #[test]
    fn a_root_record_of_another_epoch_is_corrupt() {
        let (p, b, mut r, _) = fresh(small());
        let rec = r.load().unwrap().unwrap();
        drop(p);
        r.store(&RootRecord { epoch: rec.epoch + 1, key: rec.key }).unwrap();
        assert!(matches!(Pager::open(Box::new(b), Box::new(r), small()), Err(Error::Corrupt(_))));
    }

    // spec: none (internal). notes/local-store.md: a spilled transaction rolled back takes the blobs it added, never one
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

    // spec: none (internal). notes/local-store.md, Tables: the unit cache holds at most `unit_cache_bytes`, and no unit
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
        let mut p = Pager::open(Box::new(b), Box::new(r), cfg).unwrap();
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

    // spec: none (internal). notes/local-store.md: a lost store's recovery waits double after
    // each failed attempt, up to `RETRY_MAX`.
    #[test]
    fn recovery_waits_double_up_to_a_bound() {
        let mut r = Retry { at: Instant::now(), wait: RETRY_FIRST };
        let mut waits = Vec::new();
        for _ in 0..10 {
            r.failed();
            waits.push(r.wait.as_secs());
        }
        assert_eq!(waits, [2, 4, 8, 16, 32, 60, 60, 60, 60, 60]);
    }

    // spec: none (internal). notes/local-store.md: once a write's outcome is unknown (its sync
    // failed) every call fails `Broken` until a `begin` recovers.
    #[test]
    fn a_lost_store_reads_nothing_until_it_recovers() {
        let faults = crate::Faults::new();
        let (b, r) = (MemoryBackend::with_faults(faults.clone()), MemoryRoot::with_faults(faults.clone()));
        let mut rng = SeededRng::from_u64(0);
        let mut p = Pager::create(Box::new(b), Box::new(r), small(), b"catalog".to_vec(), &mut rng).unwrap();
        let mut d = p.begin().unwrap();
        p.txn_write(&mut d, 0, b"again".to_vec(), false, &mut rng).unwrap();
        faults.at(0, crate::Fault::Unsynced);
        assert!(p.commit(d, &mut rng).is_err());
        assert!(matches!(p.read(0), Err(Error::Broken)));
    }

    // spec: none (internal). notes/local-store.md: a transaction whose commit failed after it
    // spilled rows leaves its version behind: the store recovers in place and the next commit
    // writes under a version of its own, so no row name is ever written twice.
    #[test]
    fn a_failed_commits_version_is_not_reused() {
        let faults = crate::Faults::new();
        let (b, r) = (MemoryBackend::with_faults(faults.clone()), MemoryRoot::with_faults(faults.clone()));
        let mut rng = SeededRng::from_u64(0);
        let cfg = StoreConfig { spill_bytes: 1, ..small() };
        let mut p = Pager::create(Box::new(b.clone()), Box::new(r.clone()), cfg, Vec::new(), &mut rng).unwrap();
        b.record_history();
        let mut d = p.begin().unwrap();
        let slot = p.alloc(&mut d).unwrap();
        p.txn_write(&mut d, slot, vec![1; 40], false, &mut rng).unwrap();
        assert!(d.spills > 0, "spilled");
        faults.at(0, crate::Fault::Fail);
        assert!(p.commit(d, &mut rng).is_err());
        let mut d = p.begin().unwrap();
        let slot = p.alloc(&mut d).unwrap();
        p.txn_write(&mut d, slot, vec![2; 40], false, &mut rng).unwrap();
        p.commit(d, &mut rng).unwrap();
        let names: Vec<Vec<u8>> = b.history().into_iter().map(|(k, _)| k).filter(|k| matches!(k.first(), Some(b'u' | b'n'))).collect();
        let distinct: BTreeSet<&Vec<u8>> = names.iter().collect();
        assert!(!names.is_empty() && distinct.len() == names.len(), "a row name written twice: {names:?}");
    }

    // spec: none (internal). notes/local-store.md, Key tree: the node cache holds at most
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
        let mut p = Pager::open(Box::new(b), Box::new(r), cfg).unwrap();
        let mut most = 0;
        for &s in &slots {
            assert!(p.read(s).unwrap().is_some());
            most = most.max(p.nodes.len());
        }
        assert_eq!(most, 3, "nodes held");
    }

    // spec/history.md §8: dropping destroys every local copy; notes/local-store.md, Key tree: a shredded rewrite or delete rotates the path and the root
    // (one root write per transaction); others keep the root; old rows are deleted.
    #[test]
    fn rotation() {
        let (mut p, b, r, mut rng) = fresh(small());
        let mut d = p.begin().unwrap();
        for _ in 0..16 {
            let slot = p.alloc(&mut d).unwrap();
            p.txn_write(&mut d, slot, vec![slot as u8; 10], false, &mut rng).unwrap();
        }
        p.commit(d, &mut rng).unwrap();
        let key1 = r.load().unwrap().unwrap();
        let mut d = p.begin().unwrap();
        p.txn_write(&mut d, 5, b"new".to_vec(), false, &mut rng).unwrap();
        p.commit(d, &mut rng).unwrap();
        assert_eq!(r.load().unwrap().unwrap(), key1);
        let mut d = p.begin().unwrap();
        p.txn_write(&mut d, 5, b"newer".to_vec(), true, &mut rng).unwrap();
        p.txn_delete(&mut d, 9, true);
        p.commit(d, &mut rng).unwrap();
        let key2 = r.load().unwrap().unwrap();
        assert_eq!(key2.epoch, 2);
        assert_ne!(key2.key, key1.key);
        assert_eq!(rows(&b, b'u'), 15);
        assert_eq!(rows(&b, b't'), 1);
        assert_eq!(rows(&b, b'j'), 0);
        assert!(b.get(ROW_P).unwrap().is_none());
        let mut p = Pager::open(Box::new(b.clone()), Box::new(r), small()).unwrap();
        assert_eq!(p.read(5).unwrap(), Some(b"newer".to_vec()));
        assert_eq!(p.read(9).unwrap(), None);
        assert_eq!(p.read(10).unwrap(), Some(vec![10; 10]));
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

    // spec: none (internal: notes/local-store.md, Key tree; notes/principles.md, Check scaling). A write rewrites its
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
        let mut p = Pager::open(Box::new(b.clone()), Box::new(r), cfg).unwrap();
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
        let mut p = Pager::create(Box::new(b.clone()), Box::new(r), cfg, b"catalog".to_vec(), &mut rng).unwrap();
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
        let epoch = p.epoch();
        p.commit(d, &mut rng).unwrap();
        assert_eq!(p.epoch(), epoch + 1, "the root rotated");
        let keys = p.forensic_keys().unwrap();
        let found = crate::forensic::attack(&crate::Evidence::of(keys, &b), None);
        assert!(!found.iter().any(|f| f.plain.windows(11).any(|w| w == b"MARK-secret")));
    }

    // spec/history.md §8 Dropping a body; notes/local-store.md, Key tree: a unit spilled, written again and
    // deleted leaves no row at commit.
    #[test]
    fn spilled_rewritten_deleted_unit_leaves_no_row() {
        let cfg = StoreConfig { spill_bytes: 100, ..small() };
        let (mut p, b, _r, mut rng) = fresh(cfg);
        let mut d = p.begin().unwrap();
        let s0 = p.alloc(&mut d).unwrap();
        p.txn_write(&mut d, s0, vec![1; 10], false, &mut rng).unwrap();
        p.commit(d, &mut rng).unwrap();
        let u0 = rows(&b, b'u');
        let mut d = p.begin().unwrap();
        for _ in 0..10 {
            let s = p.alloc(&mut d).unwrap();
            p.txn_write(&mut d, s, vec![s as u8; 40], false, &mut rng).unwrap();
        }
        p.txn_write(&mut d, s0, vec![9; 300], false, &mut rng).unwrap();
        assert!(matches!(d.units.get(&s0), Some(DirtyUnit::Spilled { .. })));
        p.txn_write(&mut d, s0, vec![8; 5], false, &mut rng).unwrap();
        p.txn_delete(&mut d, s0, false);
        p.commit(d, &mut rng).unwrap();
        assert_eq!(rows(&b, b'u'), u0 - 1 + 10, "a stray spilled row");
    }

    // spec/commits.md §4: one storage transaction per commit applied; spilled rows are invisible until commit, readable inside
    // the transaction, and gone after abort and reopen.
    #[test]
    fn spill() {
        let cfg = StoreConfig { spill_bytes: 100, ..small() };
        let (mut p, b, r, mut rng) = fresh(cfg);
        let mut d = p.begin().unwrap();
        for _ in 0..10 {
            let s = p.alloc(&mut d).unwrap();
            p.txn_write(&mut d, s, vec![s as u8; 40], false, &mut rng).unwrap();
        }
        assert!(rows(&b, b'j') > 0);
        assert_eq!(p.txn_read(&d, 1).unwrap(), Some(vec![1; 40]));
        p.txn_delete(&mut d, 1, false);
        p.commit(d, &mut rng).unwrap();
        assert_eq!(rows(&b, b'j'), 0);
        assert_eq!(rows(&b, b'u'), 9);
        assert_eq!(p.read(2).unwrap(), Some(vec![2; 40]));
        // Abandoned spilled transaction: rolled back on open.
        let mut d = p.begin().unwrap();
        for _ in 0..5 {
            let s = p.alloc(&mut d).unwrap();
            p.txn_write(&mut d, s, vec![7; 40], false, &mut rng).unwrap();
        }
        drop(d);
        assert!(rows(&b, b'u') > 9);
        let mut p = Pager::open(Box::new(b.clone()), Box::new(r), cfg).unwrap();
        assert_eq!(rows(&b, b'u'), 9);
        assert_eq!(rows(&b, b'j'), 0);
        assert_eq!(p.read(2).unwrap(), Some(vec![2; 40]));
    }

    // spec: none (internal: notes/local-store.md, Savepoints). A savepoint's undo log holds one entry per slot and blob it touched, however often (a step
    // rewriting one page per op keeps one old copy, not one per op), and nested ones still
    // restore their own marks.
    #[test]
    fn savepoint_undo_per_touched_unit() {
        let (mut p, _b, _r, mut rng) = fresh(small());
        let mut d = p.begin().unwrap();
        let s = p.alloc(&mut d).unwrap();
        p.txn_write(&mut d, s, vec![1], false, &mut rng).unwrap();
        let outer = d.mark();
        for i in 0..100u8 {
            p.txn_write(&mut d, s, vec![2, i], false, &mut rng).unwrap();
            p.txn_put_blob(&mut d, BlobId([9; 32]), vec![i], &mut rng).unwrap();
        }
        assert_eq!(d.undo.len(), 2);
        let inner = d.mark();
        p.txn_write(&mut d, s, vec![3], false, &mut rng).unwrap();
        p.txn_write(&mut d, s, vec![4], false, &mut rng).unwrap();
        d.release(inner);
        let inner = d.mark();
        p.txn_write(&mut d, s, vec![5], false, &mut rng).unwrap();
        d.rollback_to(inner);
        assert_eq!(p.txn_read(&d, s).unwrap(), Some(vec![4]));
        assert_eq!(d.undo.len(), 3);
        d.rollback_to(outer);
        assert_eq!(p.txn_read(&d, s).unwrap(), Some(vec![1]));
        assert_eq!(p.txn_get_blob(&d, &BlobId([9; 32]), 0, 1).unwrap(), None);
    }

    // spec/history.md §8: dropping destroys every local copy; notes/local-store.md, Key tree: three levels of 256 cover 16M units. Same shape at arity 16:
    // a rotation rewrites exactly one node per level the slots need (5 for 200k).
    #[test]
    #[ignore = "by hand"]
    fn shape_reduced_arity() {
        let cfg = StoreConfig { arity: 16, ..StoreConfig::default() };
        let (mut p, b, _r, mut rng) = fresh(cfg);
        let n = 200_000u64;
        for _ in 0..n / 10_000 {
            let mut d = p.begin().unwrap();
            for _ in 0..10_000 {
                let s = p.alloc(&mut d).unwrap();
                p.txn_write(&mut d, s, s.to_be_bytes().to_vec(), false, &mut rng).unwrap();
            }
            p.commit(d, &mut rng).unwrap();
        }
        let before: std::collections::HashSet<_> = b.dump().into_iter().collect();
        let mut d = p.begin().unwrap();
        p.txn_write(&mut d, 123_456, b"x".to_vec(), true, &mut rng).unwrap();
        p.commit(d, &mut rng).unwrap();
        let changed: Vec<u8> = b.dump().into_iter().filter(|kv| !before.contains(kv)).map(|(k, _)| k[0]).collect();
        // One unit row, a node per level below the top, the top node, the pointer row.
        assert_eq!(changed.len(), 1 + 4 + 1 + 1, "{changed:?}");
        assert_eq!(p.read(123_456).unwrap(), Some(b"x".to_vec()));
        assert_eq!(p.read(7).unwrap(), Some(7u64.to_be_bytes().to_vec()));
    }

    // spec/history.md §8: dropping destroys every local copy, no fingerprint left; spec/wire.md §5:
    // Padmé; notes/local-store.md, Row padding: a row's length shows only its Padmé class, at least `UNIT_MIN` for units, and
    // the plaintext round-trips at every length around the class boundaries.
    #[test]
    fn row_lengths_show_only_the_class() {
        let key = Secret32::from_bytes([7; 32]);
        let mut rng = SeededRng::from_u64(0);
        let (unit, node) = (unit_row(5, 9), node_row(1, 3, 9));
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
        let (unit, node) = (unit_row(3, 1), node_row(0, 2, 1));
        let raw = |row: &[u8], padded: &[u8]| [&[0u8; NONCE_LEN][..], &aead::seal(key.expose(), &[0; NONCE_LEN], row, padded).unwrap()].concat();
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

    // spec/wire.md §5: Padmé; notes/local-store.md, Row padding: overhead measurement (no timing). Units above the floor
    // pay under 1/16 of their length; prints the mean over every length up to 16 KiB.
    #[test]
    fn row_padding_overhead() {
        let unit = unit_row(1, 1);
        let (mut plain, mut padded) = (0usize, 0usize);
        for len in UNIT_MIN..16 << 10 {
            let p = padded_len(&unit, len);
            assert!(p > len && p <= (len + 1) * 17 / 16, "len {len} pads to {p}");
            plain += len;
            padded += p;
        }
        println!("unit padding over {UNIT_MIN}..16 KiB: {:.2}% mean", 100.0 * (padded - plain) as f64 / plain as f64);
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
            let mut p = Pager::create(Box::new(b.clone()), Box::new(r.clone()), cfg, b"catalog".to_vec(), &mut rng).unwrap();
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
                    drop(Pager::open(Box::new(b.clone()), Box::new(r.clone()), cfg));
                    faults.revive();
                    p = Pager::open(Box::new(b.clone()), Box::new(r.clone()), cfg).unwrap();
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
