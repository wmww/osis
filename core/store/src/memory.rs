//! `MemoryBackend` (tests, simulator) and the shared fault plan that also drives `MemoryRoot`.

use crate::backend::{Backend, BackendError, BackendView, KeyValue, Op, WriteBatch, blob_slice, lock};
use osis_base::BlobId;
use std::collections::HashMap;
use std::ops::Bound;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// What happens at the planned write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// That write fails without effect; later writes work.
    Fail,
    /// That write and every later one fail without effect until `Faults::revive`: power loss.
    Crash,
    /// That write reaches storage but its sync fails (`BackendError::Unsynced`): it reads as
    /// written, and a power cut (`MemoryBackend::power_cut`, `MemoryRoot::power_cut`) drops it.
    /// Later syncs never make it durable (a failed fsync drops the pages from write-back); only
    /// writing it again does. A `MemoryBackend` reads it until its next call, which reads what
    /// the disk holds, as a file backend's reopen after the failed call does (`RedbBackend`).
    Unsynced,
}

/// Whether a durable write that `Faults::check` lets through reaches the disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Synced {
    Yes,
    /// It reads as written, but its sync fails (`Fault::Unsynced`).
    No,
}

#[derive(Clone, Debug, Default)]
struct FaultState {
    writes: u64,
    plan: Option<(u64, Fault)>,
    dead: bool,
    /// A planned `Fail` happened since the last `take_failed`.
    failed: bool,
    /// Reads since `fail_read`, the one to fail (0: none), and whether all after it fail too.
    reads: u64,
    bad_read: u64,
    bad_stays: bool,
    /// `forbid_writes`: on, and the writes refused so far.
    forbid: bool,
    forbidden: u64,
}

/// A fault plan shared by the backends and root storages of one simulated device. Every durable
/// write (a backend `commit`, a root `store`) counts as one write, numbered from 0.
#[derive(Clone, Debug, Default)]
pub struct Faults(Arc<Mutex<FaultState>>);

impl Faults {
    pub fn new() -> Faults {
        Faults::default()
    }
    /// Injects `fault` at write number `n` (counted from now on: the counter is reset).
    pub fn at(&self, n: u64, fault: Fault) {
        let mut s = self.lock();
        s.writes = 0;
        s.plan = Some((n, fault));
    }
    /// Fails read number `n` from now on (from 1; 0: none), once or with every later one
    /// (`stays`): a row, scan or blob read of a backend or its views. The reads counted since the
    /// last call.
    pub fn fail_read(&self, n: u64, stays: bool) -> u64 {
        let mut s = self.lock();
        (s.bad_read, s.bad_stays) = (n, stays);
        std::mem::take(&mut s.reads)
    }
    /// Called before a read (`fail_read`).
    fn read(&self) -> Result<(), BackendError> {
        let mut s = self.lock();
        s.reads += 1;
        if s.reads == s.bad_read || s.bad_stays && s.reads > s.bad_read { Err(BackendError::Fault) } else { Ok(()) }
    }
    /// Clears the plan and the crash: the device is powered up again.
    pub fn revive(&self) {
        let mut s = self.lock();
        s.plan = None;
        s.dead = false;
    }
    /// Tests: while on, every durable write fails without effect and is counted in `forbidden`,
    /// so a test can assert that memory-only work never writes.
    pub fn forbid_writes(&self, on: bool) {
        self.lock().forbid = on;
    }
    /// Durable writes refused by `forbid_writes` so far.
    pub fn forbidden(&self) -> u64 {
        self.lock().forbidden
    }
    /// Writes counted since the last `at` (or creation).
    pub fn writes(&self) -> u64 {
        self.lock().writes
    }
    pub fn crashed(&self) -> bool {
        self.lock().dead
    }
    /// Whether a planned `Fail` happened since the last call.
    pub fn take_failed(&self) -> bool {
        std::mem::take(&mut self.lock().failed)
    }
    /// Called before a durable write: `Err` means the write must not take effect; `Synced::No`
    /// that it takes effect but fails `BackendError::Unsynced` (`Fault::Unsynced`).
    pub fn check(&self) -> Result<Synced, BackendError> {
        let mut s = self.lock();
        if s.dead {
            return Err(BackendError::Crashed);
        }
        if s.forbid {
            s.forbidden = s.forbidden.saturating_add(1);
            return Err(BackendError::Fault);
        }
        let n = s.writes;
        s.writes = n.saturating_add(1);
        match s.plan {
            Some((at, Fault::Fail)) if at == n => {
                s.failed = true;
                Err(BackendError::Fault)
            }
            Some((at, Fault::Crash)) if at == n => {
                s.dead = true;
                Err(BackendError::Crashed)
            }
            Some((at, Fault::Unsynced)) if at == n => Ok(Synced::No),
            _ => Ok(Synced::Yes),
        }
    }
    /// Tests only (world copies, `osis_base::copying`): the copy's plan, as this one stands. One
    /// plan shared by a device's backend and root stays one plan in the copy.
    #[doc(hidden)]
    pub fn test_copy(&self) -> Faults {
        Faults(osis_base::copying::remap(&self.0, |m| Mutex::new(lock(m).clone())))
    }
    fn lock(&self) -> MutexGuard<'_, FaultState> {
        lock(&self.0)
    }
}

/// Rows and blobs, in persistent maps: a view (`Backend::view`) is a clone, a pointer copy, and a
/// commit under a live view copies only the paths it writes.
#[derive(Clone, Debug, Default)]
struct Image {
    kv: imbl::OrdMap<Vec<u8>, Arc<Vec<u8>>>,
    blobs: imbl::OrdMap<BlobId, Arc<Vec<u8>>>,
}

impl Image {
    fn apply(&mut self, op: Op) {
        match op {
            Op::Put(k, v) => {
                self.kv.insert(k, Arc::new(v));
            }
            Op::Delete(k) => {
                self.kv.remove(&k);
            }
            Op::PutBlob(id, b) => {
                self.blobs.insert(id, Arc::new(b));
            }
            Op::DeleteBlob(id) => {
                self.blobs.remove(&id);
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Data {
    /// What reads see.
    live: Image,
    /// What a power cut leaves, where it differs from `live` (a write whose sync failed).
    disk: Option<Image>,
    /// A commit's sync failed: the next call reads `disk`, as a file backend's reopen does.
    reopen: bool,
    /// Every value ever written, if recording: what a forensic look at freed pages could find.
    history: Option<Vec<KeyValue>>,
    /// Every blob put (`Some`) and free (`None`), if recording.
    blob_history: Vec<(BlobId, Option<Vec<u8>>)>,
    /// If recording, the key each row value was sealed under, by its AEAD tag (its last 16
    /// bytes): not evidence, only which key a row opens under (`forensic::Evidence::sealed`).
    sealed: HashMap<[u8; 16], [u8; 32]>,
    /// Commits so far (what a file backend fsyncs).
    syncs: u64,
    /// Shared with its views, whose reads count too.
    io: Arc<IoCount>,
    /// A lease is out (`MemoryBackend::lease`).
    leased: bool,
}

/// `Io`'s counts, counted by the backend and its views alike.
#[derive(Debug, Default)]
struct IoCount {
    reads: AtomicU64,
    read_bytes: AtomicU64,
    writes: AtomicU64,
    written_bytes: AtomicU64,
}

impl IoCount {
    fn get(&self) -> Io {
        let l = |a: &AtomicU64| a.load(Ordering::Relaxed);
        Io { reads: l(&self.reads), read_bytes: l(&self.read_bytes), writes: l(&self.writes), written_bytes: l(&self.written_bytes) }
    }
    /// A read that found `found` bytes (`None`: nothing).
    fn read(&self, found: Option<usize>) {
        if let Some(n) = found {
            self.reads.fetch_add(1, Ordering::Relaxed);
            self.read_bytes.fetch_add(n as u64, Ordering::Relaxed);
        }
    }
    fn wrote(&self, n: usize) {
        self.writes.fetch_add(1, Ordering::Relaxed);
        self.written_bytes.fetch_add(n as u64, Ordering::Relaxed);
    }
    /// A count of its own at the same numbers (a copy of the backend).
    fn copy(&self) -> Arc<IoCount> {
        let io = self.get();
        Arc::new(IoCount { reads: io.reads.into(), read_bytes: io.read_bytes.into(), writes: io.writes.into(), written_bytes: io.written_bytes.into() })
    }
}

/// Rows and blobs read and written through a `MemoryBackend`, with their bytes: the store work
/// an operation did (scale tests count it at two sizes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Io {
    /// Rows a `get` found or a `scan` returned, and blobs or blob ranges read.
    pub reads: u64,
    pub read_bytes: u64,
    /// Rows and blobs put or deleted.
    pub writes: u64,
    pub written_bytes: u64,
}

impl std::ops::Sub for Io {
    type Output = Io;
    fn sub(self, o: Io) -> Io {
        Io { reads: self.reads - o.reads, read_bytes: self.read_bytes - o.read_bytes, writes: self.writes - o.writes, written_bytes: self.written_bytes - o.written_bytes }
    }
}

/// In-memory backend. Clones share the data, so a test keeps a handle, "crashes" the store and
/// reopens over the same durable state.
#[derive(Clone, Debug, Default)]
pub struct MemoryBackend {
    data: Arc<Mutex<Data>>,
    faults: Faults,
    /// This handle's lease, shared by its clones.
    _lease: Option<Arc<Lease>>,
}

/// Releases the lease when the last handle carrying it drops.
#[derive(Debug)]
struct Lease(Arc<Mutex<Data>>);

impl Drop for Lease {
    fn drop(&mut self) {
        lock(&self.0).leased = false;
    }
}

impl MemoryBackend {
    pub fn new() -> MemoryBackend {
        MemoryBackend::default()
    }
    pub fn with_faults(faults: Faults) -> MemoryBackend {
        MemoryBackend { data: Arc::default(), faults, _lease: None }
    }
    /// The one open of this storage, as a file backend's lock (`BackendError::InUse` while
    /// another lease lives): held until the handle returned and its clones drop. A store opened
    /// twice at once would have each open delete rows the other still reads.
    pub fn lease(&self) -> Result<MemoryBackend, BackendError> {
        let mut d = self.lock();
        if d.leased {
            return Err(BackendError::InUse);
        }
        d.leased = true;
        Ok(MemoryBackend { data: self.data.clone(), faults: self.faults.clone(), _lease: Some(Arc::new(Lease(self.data.clone()))) })
    }
    /// Records every value and blob written from now on (`history`, `blob_history`), for
    /// shredding tests.
    pub fn record_history(&self) {
        let mut d = self.lock();
        if d.history.is_none() {
            d.history = Some(Vec::new());
        }
    }
    /// Every (key, value) ever put while recording, overwritten and deleted ones included.
    pub fn history(&self) -> Vec<KeyValue> {
        self.lock().history.clone().unwrap_or_default()
    }
    /// Every blob put (`Some(bytes)`) and freed (`None`) while recording, in order.
    pub fn blob_history(&self) -> Vec<(BlobId, Option<Vec<u8>>)> {
        self.lock().blob_history.clone()
    }
    /// The key each row value written while recording was sealed under, by its tag (debug
    /// builds, `Backend::note_sealed`).
    #[doc(hidden)]
    pub fn sealed(&self) -> HashMap<[u8; 16], [u8; 32]> {
        self.lock().sealed.clone()
    }
    /// The bytes held: row keys and values, and blobs (measures).
    pub fn held_bytes(&self) -> u64 {
        let (rows, blobs, _) = self.held_split();
        rows + blobs
    }
    /// The bytes held in rows, and in blobs with their number (measures).
    pub fn held_split(&self) -> (u64, u64, u64) {
        let d = self.lock();
        let rows: usize = d.live.kv.iter().map(|(k, v)| k.len() + v.len()).sum();
        (rows as u64, d.live.blobs.values().map(|b| b.len()).sum::<usize>() as u64, d.live.blobs.len() as u64)
    }
    /// An independent copy of the durable state, recorded history and counters, sharing the
    /// faults: a backup, or one device set up once and run down several paths.
    pub fn copy(&self) -> MemoryBackend {
        MemoryBackend { data: Arc::new(Mutex::new(self.lock().copy())), faults: self.faults.clone(), _lease: None }
    }
    /// Tests only (world copies, `osis_base::copying`): an exact copy of the data, recorded
    /// history, counters and fault plan (`Faults::test_copy`), sharing none of them; two handles
    /// on one data stay one data in the copy, and a lease stays a lease: the copy of a leased
    /// handle holds the copy's lease. A copy of a live node's store, never for a product: a node
    /// and its copy would reuse one identity, session and rng stream.
    #[doc(hidden)]
    pub fn test_copy(&self) -> MemoryBackend {
        osis_base::copying::copying(|| {
            let data = |d: &Arc<Mutex<Data>>| osis_base::copying::remap(d, |m| {
                let d = lock(m);
                Mutex::new(Data { leased: d.leased, ..d.copy() })
            });
            let lease = self._lease.as_ref().map(|l| osis_base::copying::remap(l, |l| Lease(data(&l.0))));
            MemoryBackend { data: data(&self.data), faults: self.faults.test_copy(), _lease: lease }
        })
    }
    /// Power loss: what reads see falls back to what reached the disk, dropping writes whose
    /// sync failed (`Fault::Unsynced`).
    pub fn power_cut(&self) {
        let mut d = self.lock();
        if let Some(disk) = d.disk.take() {
            d.live = disk;
        }
    }
    /// The live key-value pairs.
    pub fn dump(&self) -> Vec<KeyValue> {
        self.lock().live.kv.iter().map(|(k, v)| (k.clone(), (**v).clone())).collect()
    }
    pub fn faults(&self) -> &Faults {
        &self.faults
    }
    /// Commits so far: a file backend's fsyncs.
    pub fn syncs(&self) -> u64 {
        self.lock().syncs
    }
    /// Store work so far (all clones share it).
    pub fn io(&self) -> Io {
        self.lock().io.get()
    }
    fn lock(&self) -> MutexGuard<'_, Data> {
        lock(&self.data)
    }
    /// The data as a call sees it: after a commit whose sync failed, what the disk holds.
    fn open(&self) -> MutexGuard<'_, Data> {
        let mut d = self.lock();
        if std::mem::take(&mut d.reopen)
            && let Some(disk) = d.disk.take()
        {
            d.live = disk;
        }
        d
    }
}

impl Data {
    /// A copy sharing nothing, its counts included; not leased.
    fn copy(&self) -> Data {
        Data { io: self.io.copy(), leased: false, ..self.clone() }
    }
}

impl Image {
    fn get(&self, io: &IoCount, key: &[u8]) -> Option<Vec<u8>> {
        let v = self.kv.get(key).map(|v| (**v).clone());
        io.read(v.as_ref().map(|v| key.len() + v.len()));
        v
    }
    fn scan(&self, io: &IoCount, start: &[u8], end: Option<&[u8]>, limit: usize) -> Vec<KeyValue> {
        if end.is_some_and(|e| e <= start) {
            return Vec::new();
        }
        let hi = match end {
            Some(e) => Bound::Excluded(e.to_vec()),
            None => Bound::Unbounded,
        };
        let rows: Vec<KeyValue> = self.kv.range((Bound::Included(start.to_vec()), hi)).take(limit).map(|(k, v)| (k.clone(), (**v).clone())).collect();
        for (k, v) in &rows {
            io.read(Some(k.len() + v.len()));
        }
        rows
    }
    fn read_blob(&self, io: &IoCount, id: &BlobId, offset: u64, len: usize) -> Option<Vec<u8>> {
        let b = self.blobs.get(id).map(|b| blob_slice(b, offset, len));
        io.read(b.as_ref().map(Vec::len));
        b
    }
    fn blob_len(&self, id: &BlobId) -> Option<u64> {
        self.blobs.get(id).map(|b| b.len() as u64)
    }
}

/// A `MemoryBackend`'s rows and blobs as of one commit (`Backend::view`): its own copy, so no
/// read takes the backend's lock.
struct MemoryView {
    image: Image,
    io: Arc<IoCount>,
    faults: Faults,
}

impl BackendView for MemoryView {
    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, BackendError> {
        self.faults.read()?;
        Ok(self.image.get(&self.io, key))
    }
    fn scan(&self, start: &[u8], end: Option<&[u8]>, limit: usize) -> Result<Vec<KeyValue>, BackendError> {
        self.faults.read()?;
        Ok(self.image.scan(&self.io, start, end, limit))
    }
    fn read_blob(&self, id: &BlobId, offset: u64, len: usize) -> Result<Option<Vec<u8>>, BackendError> {
        self.faults.read()?;
        Ok(self.image.read_blob(&self.io, id, offset, len))
    }
    fn blob_len(&self, id: &BlobId) -> Result<Option<u64>, BackendError> {
        self.faults.read()?;
        Ok(self.image.blob_len(id))
    }
}

impl Backend for MemoryBackend {
    fn view(&self) -> Result<Arc<dyn BackendView>, BackendError> {
        let d = self.open();
        Ok(Arc::new(MemoryView { image: d.live.clone(), io: d.io.clone(), faults: self.faults.clone() }))
    }

    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, BackendError> {
        self.faults.read()?;
        let d = self.open();
        Ok(d.live.get(&d.io, key))
    }

    fn scan(&self, start: &[u8], end: Option<&[u8]>, limit: usize) -> Result<Vec<KeyValue>, BackendError> {
        self.faults.read()?;
        let d = self.open();
        Ok(d.live.scan(&d.io, start, end, limit))
    }

    fn commit(&mut self, batch: WriteBatch) -> Result<(), BackendError> {
        let mut d = self.open();
        let sync = self.faults.check()?;
        let d = &mut *d;
        if sync == Synced::No {
            // the old disk image stays; an earlier failed sync's one stays as it was
            if d.disk.is_none() {
                d.disk = Some(d.live.clone());
            }
        } else {
            d.syncs += 1;
            if let Some(disk) = &mut d.disk {
                batch.ops.iter().for_each(|op| disk.apply(op.clone()));
            }
        }
        for op in batch.ops {
            d.io.wrote(match &op {
                Op::Put(k, v) => k.len() + v.len(),
                Op::Delete(k) => k.len(),
                Op::PutBlob(_, b) => b.len(),
                Op::DeleteBlob(_) => 0,
            });
            if let Some(h) = d.history.as_mut() {
                match &op {
                    Op::Put(k, v) => h.push((k.clone(), v.clone())),
                    Op::PutBlob(id, b) => d.blob_history.push((*id, Some(b.clone()))),
                    Op::DeleteBlob(id) => d.blob_history.push((*id, None)),
                    Op::Delete(_) => {}
                }
            }
            d.live.apply(op);
        }
        if sync == Synced::No {
            d.reopen = true;
            return Err(BackendError::Unsynced);
        }
        Ok(())
    }

    fn note_sealed(&self, value: &[u8], key: &[u8; 32]) {
        let mut d = self.lock();
        if d.history.is_some()
            && let Some(tag) = value.last_chunk::<16>()
        {
            d.sealed.insert(*tag, *key);
        }
    }

    fn read_blob(&self, id: &BlobId, offset: u64, len: usize) -> Result<Option<Vec<u8>>, BackendError> {
        self.faults.read()?;
        let d = self.open();
        Ok(d.live.read_blob(&d.io, id, offset, len))
    }

    fn blob_len(&self, id: &BlobId) -> Result<Option<u64>, BackendError> {
        self.faults.read()?;
        Ok(self.open().live.blob_len(id))
    }

    fn test_copy_boxed(&self) -> Option<Box<dyn Backend>> {
        Some(Box::new(self.test_copy()))
    }
}


