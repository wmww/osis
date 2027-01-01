//! File backend over redb (choice recorded in notes/local-store.md).

use crate::backend::{Backend, BackendError, BackendView, KeyValue, Op, WriteBatch, blob_slice};
use osis_base::BlobId;
use redb::backends::FileBackend;
use redb::{Builder, Database, StorageBackend, TableDefinition};
use std::cell::RefCell;
use std::path::Path;
use std::sync::{Arc, PoisonError, RwLock, Weak};
use std::sync::atomic::{AtomicBool, Ordering};

const KV: TableDefinition<&[u8], &[u8]> = TableDefinition::new("kv");
const BLOBS: TableDefinition<&[u8], &[u8]> = TableDefinition::new("blobs");

fn io(e: impl std::fmt::Display) -> BackendError {
    BackendError::Io(e.to_string())
}

/// A failure of redb's: `Damaged` where what it read cannot be what was written.
fn failed(e: impl Into<redb::Error>) -> BackendError {
    use std::io::ErrorKind::{InvalidData, UnexpectedEof};
    match e.into() {
        redb::Error::Corrupted(m) => BackendError::Damaged(m),
        redb::Error::Io(e) if matches!(e.kind(), InvalidData | UnexpectedEof) => BackendError::Damaged(e.to_string()),
        e => io(e),
    }
}

/// How a call into redb failed.
struct Failed {
    e: BackendError,
    /// By a failure before it, which redb fails every later call for.
    cut: bool,
}

impl<E: Into<redb::Error>> From<E> for Failed {
    fn from(e: E) -> Failed {
        let e = e.into();
        Failed { cut: matches!(e, redb::Error::PreviousIo), e: failed(e) }
    }
}

/// `f`, a call into redb, its panic a failure. redb checks its pages at no read, and panics on a
/// file cut short or damaged (a bound, an unreachable type of page): all it is given to read is
/// that file, so a panic of its is `Damaged`. What `f` had open drops inside it.
fn guarded<T>(f: impl FnOnce() -> Result<T, BackendError>) -> Result<T, BackendError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|p| {
        let text = p.downcast_ref::<String>().map(String::as_str).or_else(|| p.downcast_ref::<&str>().copied());
        Err(BackendError::Damaged(text.unwrap_or("unreadable").into()))
    })
}

/// A failure to open the storage: `InUse` where it is redb's file lock (`FileBackend::new`'s
/// error, carried as the io error's source).
fn open_err(e: std::io::Error) -> BackendError {
    match e.get_ref().and_then(|s| s.downcast_ref::<redb::DatabaseError>()) {
        Some(redb::DatabaseError::DatabaseAlreadyOpen) => BackendError::InUse,
        _ => io(e),
    }
}

/// Opens the database, again after each failed call; given whether a sync of the file failed
/// since this backend first opened it.
type Opener = Box<dyn Fn(bool) -> Result<Database, BackendError> + Send>;

/// A redb database file. No call panics on a damaged one (`guarded`). `commit` uses redb's immediate durability (fsync before returning).
/// redb refuses every call after an I/O error until opened again, so a failed call, a view's read among them, closes
/// the database, and the next call ends its views (`Views`) and opens it again (redb repairs on open): it reads the
/// file as an open would, and fails while the open does. A call during which a sync of the file failed fails
/// `Unsynced`: what the file reads may not be on disk. Every open first drops the file's cached
/// pages (`drop_cache`), so it reads what the disk holds, never pages whose sync failed; where
/// the platform cannot (all but Linux and Android), an open after a failed sync fails.
pub struct RedbBackend {
    open: Opener,
    db: RefCell<Option<Database>>,
    views: RefCell<Views>,
    /// A sync of the file failed since the last call began.
    unsynced: Arc<AtomicBool>,
    /// A sync of the file failed since this backend opened it.
    sync_failed: std::cell::Cell<bool>,
}

/// The views of the database as opened once. Each keeps redb's hold of the file, its lock among it, so no open succeeds
/// beside one: they end with the database once a call of it failed, a view's read among them.
#[derive(Default)]
struct Views {
    failed: Arc<AtomicBool>,
    of: Vec<Weak<RedbView>>,
}

impl Views {
    /// Lets go of the file, once the reads under way at them end.
    fn end(self) {
        self.failed.store(true, Ordering::SeqCst);
        for v in self.of.iter().filter_map(Weak::upgrade) {
            drop(v.tables.write().unwrap_or_else(PoisonError::into_inner).take());
        }
    }
}

/// Drops the file's cached pages, so what is read next comes from the disk: an fsync first (its
/// result does not matter: a failed one leaves its pages clean), as only clean pages are dropped.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn drop_cache(file: &std::fs::File) -> std::io::Result<()> {
    let _ = file.sync_all();
    rustix::fs::fadvise(file, 0, None, rustix::fs::Advice::DontNeed).map_err(std::io::Error::from)
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn drop_cache(_file: &std::fs::File) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Storage that notes a failed sync.
#[derive(Debug)]
struct Watched<S> {
    inner: S,
    unsynced: Arc<AtomicBool>,
}

impl<S: StorageBackend> StorageBackend for Watched<S> {
    fn len(&self) -> std::io::Result<u64> {
        self.inner.len()
    }
    fn read(&self, offset: u64, len: usize) -> std::io::Result<Vec<u8>> {
        self.inner.read(offset, len)
    }
    fn set_len(&self, len: u64) -> std::io::Result<()> {
        self.inner.set_len(len)
    }
    fn sync_data(&self, eventual: bool) -> std::io::Result<()> {
        self.inner.sync_data(eventual).inspect_err(|_| self.unsynced.store(true, Ordering::SeqCst))
    }
    fn write(&self, offset: u64, data: &[u8]) -> std::io::Result<()> {
        self.inner.write(offset, data)
    }
}

impl RedbBackend {
    /// Opens or creates the database at `path` (owner-only, an existing file made so).
    pub fn open(path: &Path) -> Result<RedbBackend, BackendError> {
        crate::backend::owner_only().create(true).truncate(false).write(true).open(path).map_err(failed)?;
        // best effort; the `osis` handle reports what it could not tighten
        let _ = crate::backend::restrict_to_owner(path);
        let path = path.to_owned();
        RedbBackend::with_storage(move |sync_failed| {
            let file = std::fs::OpenOptions::new().read(true).write(true).open(&path)?;
            // best effort, unless a sync failed: then reading the cache could see its pages
            drop_cache(&file).or_else(|e| if sync_failed { Err(e) } else { Ok(()) })?;
            FileBackend::new(file).map_err(std::io::Error::other)
        })
    }

    /// Opens or creates a database on the storage `open` gives, called again for each reopen
    /// with whether a sync failed since the first: it must then read what the disk holds, never
    /// pages whose sync failed (`drop_cache`), or fail. Tests inject faults through it. `open`
    /// passes `FileBackend::new`'s error on as `io::Error::other`, so a held lock is `InUse`.
    pub fn with_storage<S: StorageBackend>(open: impl Fn(bool) -> std::io::Result<S> + Send + 'static) -> Result<RedbBackend, BackendError> {
        let unsynced = Arc::new(AtomicBool::new(false));
        let watch = unsynced.clone();
        let open = move |sync_failed| Builder::new().create_with_backend(Watched { inner: open(sync_failed).map_err(open_err)?, unsynced: watch.clone() }).map_err(failed);
        let b = RedbBackend { open: Box::new(open), db: RefCell::new(None), views: RefCell::default(), unsynced, sync_failed: std::cell::Cell::new(false) };
        b.call(|_| Ok(()))?;
        Ok(b)
    }

    fn open_db(&self) -> Result<Database, BackendError> {
        let db = (self.open)(self.sync_failed.get())?;
        let w = db.begin_write().map_err(failed)?;
        w.open_table(KV).map_err(failed)?;
        w.open_table(BLOBS).map_err(failed)?;
        w.commit().map_err(failed)?;
        Ok(db)
    }

    /// Runs `f` on the database, opening it first if it is closed. A failure closes it (releasing
    /// the file lock), so the next call opens it again. One that is a view's, a read of which failed on another thread as
    /// `f` ran, is no failure of `f`: it runs again, beside no view.
    fn call<T>(&self, f: impl Fn(&Database) -> Result<T, Failed>) -> Result<T, BackendError> {
        match self.call_once(&f) {
            Err(Failed { cut: true, .. }) => self.call_once(&f),
            r => r,
        }
        .map_err(|f| f.e)
    }

    fn call_once<T>(&self, f: impl Fn(&Database) -> Result<T, Failed>) -> Result<T, Failed> {
        self.unsynced.store(false, Ordering::SeqCst);
        let mut slot = self.db.borrow_mut();
        let (db, refuses) = (slot.take(), self.views.borrow().failed.load(Ordering::SeqCst));
        let r = guarded(|| {
            let db = match db.filter(|_| !refuses) {
                Some(db) => db,
                None => {
                    self.views.take().end();
                    self.open_db()?
                }
            };
            Ok(f(&db).map(|v| (v, db)))
        });
        match r {
            Ok(Ok((v, db))) => {
                *slot = Some(db);
                Ok(v)
            }
            _ if self.unsynced.load(Ordering::SeqCst) => {
                self.sync_failed.set(true);
                Err(Failed { e: BackendError::Unsynced, cut: false })
            }
            Ok(Err(f)) => Err(f),
            Err(e) => Err(Failed { e, cut: false }),
        }
    }

    fn read<T>(&self, def: TableDefinition<&[u8], &[u8]>, f: impl Fn(&redb::ReadOnlyTable<&[u8], &[u8]>) -> Result<T, redb::StorageError>) -> Result<T, BackendError> {
        self.call(|db| {
            let r = db.begin_read()?;
            let t = r.open_table(def)?;
            Ok(f(&t)?)
        })
    }
}

type Table = redb::ReadOnlyTable<&'static [u8], &'static [u8]>;

fn get(t: &Table, key: &[u8]) -> Result<Option<Vec<u8>>, redb::StorageError> {
    Ok(t.get(key)?.map(|v| v.value().to_vec()))
}

/// redb reads the whole value (at most `MAX_BLOB`) before slicing.
fn blob(t: &Table, id: &BlobId, offset: u64, len: usize) -> Result<Option<Vec<u8>>, redb::StorageError> {
    Ok(t.get(id.0.as_slice())?.map(|v| blob_slice(v.value(), offset, len)))
}

fn len(t: &Table, id: &BlobId) -> Result<Option<u64>, redb::StorageError> {
    Ok(t.get(id.0.as_slice())?.map(|v| v.value().len() as u64))
}

fn scan(t: &Table, start: &[u8], end: Option<&[u8]>, limit: usize) -> Result<Vec<KeyValue>, redb::StorageError> {
    if end.is_some_and(|e| e <= start) {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    let iter = match end {
        Some(e) => t.range::<&[u8]>(start..e)?,
        None => t.range::<&[u8]>(start..)?,
    };
    for item in iter.take(limit) {
        let (k, v) = item?;
        out.push((k.value().to_vec(), v.value().to_vec()));
    }
    Ok(out)
}

/// A redb read transaction's tables (`Backend::view`): redb keeps the pages it reads until it
/// drops, whatever commits after.
struct RedbView {
    /// None once it ended. Written only then (`Views::end`).
    tables: RwLock<Option<Tables>>,
    /// Its database's (`Views`).
    failed: Arc<AtomicBool>,
}

struct Tables {
    kv: Table,
    blobs: Table,
}

impl RedbView {
    fn read<T>(&self, of: impl FnOnce(&Tables) -> &Table, f: impl FnOnce(&Table) -> Result<T, redb::StorageError>) -> Result<T, BackendError> {
        let t = self.tables.read().unwrap_or_else(PoisonError::into_inner);
        match &*t {
            Some(t) if !self.failed() => guarded(|| f(of(t)).map_err(failed)).inspect_err(|_| self.failed.store(true, Ordering::SeqCst)),
            _ => Err(BackendError::Io("an earlier call failed".into())),
        }
    }
}

impl BackendView for RedbView {
    fn failed(&self) -> bool {
        self.failed.load(Ordering::SeqCst)
    }
    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, BackendError> {
        self.read(|t| &t.kv, |t| get(t, key))
    }
    fn scan(&self, start: &[u8], end: Option<&[u8]>, limit: usize) -> Result<Vec<KeyValue>, BackendError> {
        self.read(|t| &t.kv, |t| scan(t, start, end, limit))
    }
    fn read_blob(&self, id: &BlobId, offset: u64, len: usize) -> Result<Option<Vec<u8>>, BackendError> {
        self.read(|t| &t.blobs, |t| blob(t, id, offset, len))
    }
    fn blob_len(&self, id: &BlobId) -> Result<Option<u64>, BackendError> {
        self.read(|t| &t.blobs, |t| len(t, id))
    }
}

/// A database let go of ends its views, which would keep its file from being opened.
impl Drop for RedbBackend {
    fn drop(&mut self) {
        self.views.take().end();
    }
}

impl Backend for RedbBackend {
    fn view(&self) -> Result<std::sync::Arc<dyn BackendView>, BackendError> {
        self.call(|db| {
            let r = db.begin_read()?;
            let tables = Tables { kv: r.open_table(KV)?, blobs: r.open_table(BLOBS)? };
            let v = Arc::new(RedbView { tables: RwLock::new(Some(tables)), failed: self.views.borrow().failed.clone() });
            let of = &mut self.views.borrow_mut().of;
            of.retain(|v| v.strong_count() > 0);
            of.push(Arc::downgrade(&v));
            Ok(v as Arc<dyn BackendView>)
        })
    }

    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, BackendError> {
        self.read(KV, |t| get(t, key))
    }

    fn scan(&self, start: &[u8], end: Option<&[u8]>, limit: usize) -> Result<Vec<KeyValue>, BackendError> {
        self.read(KV, |t| scan(t, start, end, limit))
    }

    fn commit(&mut self, batch: WriteBatch) -> Result<(), BackendError> {
        self.call(|db| {
            let mut w = db.begin_write()?;
            w.set_durability(redb::Durability::Immediate);
            {
                let mut kv = w.open_table(KV)?;
                let mut blobs = w.open_table(BLOBS)?;
                for op in &batch.ops {
                    match op {
                        Op::Put(k, v) => {
                            kv.insert(k.as_slice(), v.as_slice())?;
                        }
                        Op::Delete(k) => {
                            kv.remove(k.as_slice())?;
                        }
                        Op::PutBlob(id, b) => {
                            blobs.insert(id.0.as_slice(), b.as_slice())?;
                        }
                        Op::DeleteBlob(id) => {
                            blobs.remove(id.0.as_slice())?;
                        }
                    }
                }
            }
            Ok(w.commit()?)
        })
    }

    fn read_blob(&self, id: &BlobId, offset: u64, len: usize) -> Result<Option<Vec<u8>>, BackendError> {
        self.read(BLOBS, |t| blob(t, id, offset, len))
    }

    fn blob_len(&self, id: &BlobId) -> Result<Option<u64>, BackendError> {
        self.read(BLOBS, |t| len(t, id))
    }
}
