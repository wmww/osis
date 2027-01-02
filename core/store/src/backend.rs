//! `Backend`: transactional ordered KV of opaque bytes plus a blob area (notes/architecture.md §2).
//! Holds ciphertext only; the store above never hands it plaintext (notes/local-store.md).

use osis_base::{BlobId, Classified, ErrorClass};

/// A backend failure. Always Local (notes/architecture.md §3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackendError {
    /// Underlying storage failed.
    Io(String),
    /// What the storage holds is no longer what was written there.
    Damaged(String),
    /// Injected by a `Faults` plan (tests, simulator).
    Fault,
    /// The simulated device crashed; nothing more is written until `Faults::revive`.
    Crashed,
    /// The write reached storage but syncing it failed: it may read as written and still be
    /// lost to a power cut, and so may whatever is written after it on this storage (a failed
    /// fsync drops pages from write-back). Its outcome is unknown.
    Unsynced,
    /// The storage is locked by another open of it: another process, or an open in this one.
    InUse,
}

osis_base::impl_error!(BackendError {
    Io(m) => ("storage: {m}"),
    Damaged(m) => ("the file is damaged: {m}"),
    Fault => ("injected storage fault"),
    Crashed => ("storage crashed"),
    Unsynced => ("storage sync failed"),
    InUse => ("in use by another open of it"),
});

impl Classified for BackendError {
    fn class(&self) -> ErrorClass {
        ErrorClass::Local
    }
}

/// A key and its value.
pub type KeyValue = (Vec<u8>, Vec<u8>);

/// One write of a batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Put(Vec<u8>, Vec<u8>),
    Delete(Vec<u8>),
    PutBlob(BlobId, Vec<u8>),
    DeleteBlob(BlobId),
}

/// Writes applied all-or-nothing and durably by `Backend::commit`, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WriteBatch {
    pub ops: Vec<Op>,
}

impl WriteBatch {
    pub fn new() -> WriteBatch {
        WriteBatch::default()
    }
    pub fn put(&mut self, key: Vec<u8>, value: Vec<u8>) {
        self.ops.push(Op::Put(key, value));
    }
    pub fn delete(&mut self, key: Vec<u8>) {
        self.ops.push(Op::Delete(key));
    }
    pub fn put_blob(&mut self, id: BlobId, bytes: Vec<u8>) {
        self.ops.push(Op::PutBlob(id, bytes));
    }
    pub fn delete_blob(&mut self, id: BlobId) {
        self.ops.push(Op::DeleteBlob(id));
    }
}

/// What a backend held at one commit, read only (`Backend::view`): later commits leave it as it
/// was, the rows and blobs they delete included, until it is dropped. Shared by readers on any
/// thread, with no lock the backend's writer takes.
pub trait BackendView: Send + Sync {
    /// Whether it reads nothing any more, as a read or a call of its backend failed: a new view does.
    fn failed(&self) -> bool;
    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, BackendError>;
    /// As `Backend::scan`.
    fn scan(&self, start: &[u8], end: Option<&[u8]>, limit: usize) -> Result<Vec<KeyValue>, BackendError>;
    fn read_blob(&self, id: &BlobId, offset: u64, len: usize) -> Result<Option<Vec<u8>>, BackendError>;
    fn blob_len(&self, id: &BlobId) -> Result<Option<u64>, BackendError>;
}

/// Transactional ordered KV with a blob area. Reads see the last committed batch (one handle,
/// one writer: `&mut self` commits exclude reads, so every read is a snapshot).
pub trait Backend: Send {
    /// What it holds now, as of its last commit (`BackendView`).
    fn view(&self) -> Result<std::sync::Arc<dyn BackendView>, BackendError>;
    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, BackendError>;
    /// Up to `limit` pairs with `start <= key < end` (`None`: unbounded), ascending.
    fn scan(&self, start: &[u8], end: Option<&[u8]>, limit: usize) -> Result<Vec<KeyValue>, BackendError>;
    /// Applies `batch` atomically; durable when it returns `Ok`. On another `Err`, what it
    /// reads (as before or as after) is durable; on `Unsynced` the outcome is unknown.
    fn commit(&mut self, batch: WriteBatch) -> Result<(), BackendError>;
    /// Bytes `offset..offset+len` of a blob (clipped at its end); `None` if absent.
    fn read_blob(&self, id: &BlobId, offset: u64, len: usize) -> Result<Option<Vec<u8>>, BackendError>;
    fn blob_len(&self, id: &BlobId) -> Result<Option<u64>, BackendError>;

    /// Tests only: an exact copy sharing nothing with this backend (`MemoryBackend::test_copy`),
    /// for a world copy (`Store::test_copy`); `None`: this backend has none.
    #[doc(hidden)]
    fn test_copy_boxed(&self) -> Option<Box<dyn Backend>> {
        None
    }

    fn get_blob(&self, id: &BlobId) -> Result<Option<Vec<u8>>, BackendError> {
        self.read_blob(id, 0, usize::MAX)
    }

    /// Up to `limit` pairs whose key starts with `prefix`.
    fn scan_prefix(&self, prefix: &[u8], limit: usize) -> Result<Vec<KeyValue>, BackendError> {
        let end = prefix_end(prefix);
        self.scan(prefix, end.as_deref(), limit)
    }
}

/// The backend of a store that let go of its own (`File::release`).
pub(crate) struct Released;

const RELEASED: fn() -> BackendError = || BackendError::Io("the store is closed".into());

impl Backend for Released {
    fn view(&self) -> Result<std::sync::Arc<dyn BackendView>, BackendError> {
        Err(RELEASED())
    }
    fn get(&self, _: &[u8]) -> Result<Option<Vec<u8>>, BackendError> {
        Err(RELEASED())
    }
    fn scan(&self, _: &[u8], _: Option<&[u8]>, _: usize) -> Result<Vec<KeyValue>, BackendError> {
        Err(RELEASED())
    }
    fn commit(&mut self, _: WriteBatch) -> Result<(), BackendError> {
        Err(RELEASED())
    }
    fn read_blob(&self, _: &BlobId, _: u64, _: usize) -> Result<Option<Vec<u8>>, BackendError> {
        Err(RELEASED())
    }
    fn blob_len(&self, _: &BlobId) -> Result<Option<u64>, BackendError> {
        Err(RELEASED())
    }
}

/// Options creating a file readable by its owner only (a store file, the root).
pub(crate) fn owner_only() -> std::fs::OpenOptions {
    let mut o = std::fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o
}

/// Best effort: makes an existing store file (0600) or directory (0700) readable by its owner
/// only when it is open to others than its owner.
/// Never follows a symlink; the system lets only the file's owner (or a privileged user) change
/// its mode. Returns why it could not, for a notification; never fails the open. No-op off unix.
pub fn restrict_to_owner(path: &std::path::Path) -> Option<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let m = match std::fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(e) => return Some(format!("{}: {e}", path.display())),
        };
        if m.file_type().is_symlink() || m.permissions().mode() & 0o077 == 0 {
            return None;
        }
        let mode = if m.is_dir() { 0o700 } else { 0o600 };
        if let Err(e) = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)) {
            return Some(format!("{} is readable by others and its mode cannot be changed: {e}", path.display()));
        }
    }
    #[cfg(not(unix))]
    let _ = path;
    None
}

/// The least key greater than every key starting with `prefix`; `None` if there is none.
pub(crate) fn prefix_end(prefix: &[u8]) -> Option<Vec<u8>> {
    let mut end = prefix.to_vec();
    while let Some(last) = end.pop() {
        if last < 0xff {
            end.push(last + 1);
            return Some(end);
        }
    }
    None
}

/// Locks `m`, a poisoned lock's data as it stands.
pub(crate) fn lock<T: ?Sized>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Clips `offset..offset+len` to a blob of `blob.len()` bytes.
pub(crate) fn blob_slice(blob: &[u8], offset: u64, len: usize) -> Vec<u8> {
    let start = usize::try_from(offset).unwrap_or(usize::MAX).min(blob.len());
    let end = start.saturating_add(len).min(blob.len());
    blob.get(start..end).map(<[u8]>::to_vec).unwrap_or_default()
}
