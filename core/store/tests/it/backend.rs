//! The trait-generic `Backend` suite, run against every backend (notes/architecture.md §2).
//! spec/commits.md §4 needs atomic batches.

use osis_base::BlobId;
use osis_store::{Backend, BackendError, Fault, Faults, MemoryBackend, WriteBatch};

fn suite(b: &mut dyn Backend) {
    // Empty.
    assert_eq!(b.get(b"a").unwrap(), None);
    assert!(b.scan(b"", None, 10).unwrap().is_empty());

    // DeltaBuilder puts, ordered scans, ranges, limits, prefixes.
    let mut w = WriteBatch::new();
    for k in [&b"b"[..], b"a", b"ab", b"c", b"\xff\xff"] {
        w.put(k.to_vec(), [k, b"!"].concat());
    }
    b.commit(w).unwrap();
    assert_eq!(b.get(b"ab").unwrap(), Some(b"ab!".to_vec()));
    let keys = |v: Vec<(Vec<u8>, Vec<u8>)>| v.into_iter().map(|(k, _)| k).collect::<Vec<_>>();
    assert_eq!(keys(b.scan(b"", None, 10).unwrap()), vec![b"a".to_vec(), b"ab".to_vec(), b"b".to_vec(), b"c".to_vec(), b"\xff\xff".to_vec()]);
    assert_eq!(keys(b.scan(b"ab", Some(b"c"), 10).unwrap()), vec![b"ab".to_vec(), b"b".to_vec()]);
    assert_eq!(keys(b.scan(b"a", None, 2).unwrap()), vec![b"a".to_vec(), b"ab".to_vec()]);
    assert!(b.scan(b"c", Some(b"a"), 10).unwrap().is_empty());
    assert_eq!(keys(b.scan_prefix(b"a", 10).unwrap()), vec![b"a".to_vec(), b"ab".to_vec()]);
    assert_eq!(keys(b.scan_prefix(b"\xff", 10).unwrap()), vec![b"\xff\xff".to_vec()]);

    // Overwrite and delete in one batch apply in order.
    let mut w = WriteBatch::new();
    w.put(b"a".to_vec(), b"1".to_vec());
    w.delete(b"b".to_vec());
    w.put(b"d".to_vec(), b"x".to_vec());
    w.delete(b"d".to_vec());
    b.commit(w).unwrap();
    assert_eq!(b.get(b"a").unwrap(), Some(b"1".to_vec()));
    assert_eq!(b.get(b"b").unwrap(), None);
    assert_eq!(b.get(b"d").unwrap(), None);

    // Blobs.
    let id = BlobId([7; 32]);
    assert_eq!(b.get_blob(&id).unwrap(), None);
    let mut w = WriteBatch::new();
    w.put_blob(id, b"hello world".to_vec());
    b.commit(w).unwrap();
    assert_eq!(b.get_blob(&id).unwrap(), Some(b"hello world".to_vec()));
    assert_eq!(b.blob_len(&id).unwrap(), Some(11));
    assert_eq!(b.read_blob(&id, 6, 100).unwrap(), Some(b"world".to_vec()));
    assert_eq!(b.read_blob(&id, 20, 1).unwrap(), Some(Vec::new()));
    let mut w = WriteBatch::new();
    w.delete_blob(id);
    b.commit(w).unwrap();
    assert_eq!(b.get_blob(&id).unwrap(), None);
    assert_eq!(b.blob_len(&id).unwrap(), None);

    // Large values.
    let big = vec![0xa5u8; 1 << 20];
    let mut w = WriteBatch::new();
    w.put(b"big".to_vec(), big.clone());
    b.commit(w).unwrap();
    assert_eq!(b.get(b"big").unwrap(), Some(big));
}

#[test]
fn memory_backend_suite() {
    let mut b = MemoryBackend::new();
    suite(&mut b);
}

// spec/commits.md §4: one storage transaction per commit applied; a failed or crashed batch has no
// effect; one whose sync failed reads as written until a power cut.
#[test]
fn memory_faults() {
    let faults = Faults::new();
    let mut b = MemoryBackend::with_faults(faults.clone());
    let batch = |k: &[u8]| {
        let mut w = WriteBatch::new();
        w.put(k.to_vec(), b"v".to_vec());
        w.put([k, b"2"].concat(), b"v".to_vec());
        w
    };
    faults.at(1, Fault::Fail);
    b.commit(batch(b"a")).unwrap();
    assert_eq!(b.commit(batch(b"b")), Err(BackendError::Fault));
    b.commit(batch(b"c")).unwrap();
    assert_eq!(b.get(b"b").unwrap(), None);
    assert_eq!(b.get(b"b2").unwrap(), None);
    faults.at(0, Fault::Crash);
    assert_eq!(b.commit(batch(b"d")), Err(BackendError::Crashed));
    assert_eq!(b.commit(batch(b"e")), Err(BackendError::Crashed));
    assert!(faults.crashed());
    faults.revive();
    let reopened = b.clone();
    assert_eq!(reopened.get(b"c2").unwrap(), Some(b"v".to_vec()));
    assert_eq!(reopened.get(b"d").unwrap(), None);
    // a failed sync: the next call reads what the disk holds, as a reopen dropping the cache
    // does; a power cut drops it too though later syncs succeeded
    faults.at(0, Fault::Unsynced);
    assert_eq!(b.commit(batch(b"f")), Err(BackendError::Unsynced));
    assert_eq!(b.get(b"f").unwrap(), None);
    faults.at(0, Fault::Unsynced);
    assert_eq!(b.commit(batch(b"f")), Err(BackendError::Unsynced));
    b.power_cut();
    assert_eq!(b.get(b"f").unwrap(), None);
    b.commit(batch(b"g")).unwrap();
    b.power_cut();
    assert_eq!(b.get(b"g").unwrap(), Some(b"v".to_vec()));
    assert_eq!(b.get(b"c").unwrap(), Some(b"v".to_vec()));
}

// While writes are forbidden, a durable write fails without effect and
// is counted.
#[test]
fn memory_forbid_writes() {
    let mut b = MemoryBackend::new();
    let put = |k: &[u8]| {
        let mut w = WriteBatch::new();
        w.put(k.to_vec(), b"v".to_vec());
        w
    };
    b.faults().forbid_writes(true);
    assert_eq!(b.commit(put(b"a")), Err(BackendError::Fault));
    assert_eq!(b.commit(put(b"b")), Err(BackendError::Fault));
    assert_eq!(b.faults().forbidden(), 2);
    assert_eq!(b.get(b"a").unwrap(), None);
    b.faults().forbid_writes(false);
    b.commit(put(b"c")).unwrap();
    assert_eq!(b.faults().forbidden(), 2);
}

mod file {
    use super::*;
    use osis_store::RedbBackend;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("osis-store-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn redb_backend_suite() {
        let dir = temp_dir("suite");
        suite(&mut RedbBackend::open(&dir.join("db")).unwrap());
        // Durable across reopen.
        let b = RedbBackend::open(&dir.join("db")).unwrap();
        assert_eq!(b.get(b"a").unwrap(), Some(b"1".to_vec()));
        drop(b);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // spec/crypto.md, Deleted stays deleted (nothing on the device yields what it may no
    // longer read): existing store files open to others than their owner become owner-only on open.
    #[cfg(unix)]
    #[test]
    fn existing_store_files_become_owner_only() {
        use osis_store::{FileRoot, RootStorage};
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("modes");
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let open = |p: &std::path::Path| std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o644)).unwrap();
        drop(RedbBackend::open(&dir.join("db")).unwrap());
        let mut r = FileRoot::new(dir.join("root"));
        r.store(&osis_store::RootRecord { rotation: 1, key: osis_crypto::Secret32::from_bytes([1; 32]) }).unwrap();
        for p in [dir.join("db"), dir.join("root")] {
            open(&p);
        }
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        drop(RedbBackend::open(&dir.join("db")).unwrap());
        assert!(FileRoot::new(dir.join("root")).load().unwrap().is_some());
        assert_eq!(osis_store::restrict_to_owner(&dir), None);
        assert_eq!(mode(&dir.join("db")), 0o600);
        assert_eq!(mode(&dir.join("root")), 0o600);
        assert_eq!(mode(&dir), 0o700);
        // a symlink is never followed; a missing file is no error
        let other = dir.join("other");
        std::fs::write(&other, b"x").unwrap();
        open(&other);
        std::os::unix::fs::symlink(&other, dir.join("link")).unwrap();
        assert_eq!(osis_store::restrict_to_owner(&dir.join("link")), None);
        assert_eq!(mode(&other), 0o644);
        assert_eq!(osis_store::restrict_to_owner(&dir.join("missing")), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

// notes/architecture.md §3, no panics on data: a store file cut short, or with a sector zeroed anywhere, fails to open
// or to read, or its rows read as written. Never a panic, never other rows. (A blob is ciphertext the store does not
// check: who reads one checks it by its name. The panics redb makes of the file are printed.)
#[test]
fn a_damaged_file_fails_and_never_panics() {
    use osis_store::{Error, FileRoot, RedbBackend, Shred, Store};
    let dir = std::env::temp_dir().join(format!("osis-store-damaged-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (db, root) = (dir.join("db"), dir.join("root"));
    let mut rng = osis_crypto::SeededRng::from_u64(0);
    let mut s = Store::create(Box::new(RedbBackend::open(&db).unwrap()), Box::new(FileRoot::new(root.clone())), Default::default(), &mut rng).unwrap();
    for round in 0..4u8 {
        crate::common::commit(&mut s, &mut rng, |t| {
            (0..200u8).for_each(|i| t.put_local(&[i], &[round; 600], Shred::No).unwrap());
            t.put_blob(&osis_base::BlobId([round; 32]), vec![round; 100_000]).unwrap();
        });
    }
    drop(s);
    let (good, key) = (std::fs::read(&db).unwrap(), std::fs::read(&root).unwrap());
    let whole = |rng: &mut osis_crypto::SeededRng| -> Result<bool, Error> {
        let mut s = Store::open(Box::new(RedbBackend::open(&db)?), Box::new(FileRoot::new(root.clone())), Default::default())?;
        // through a view too: its reads go to redb by themselves
        s.view()?.read(|t| t.get_blob(&osis_base::BlobId([1; 32])))?;
        let mut t = s.transaction(rng)?;
        let rows = t.scan_local(b"", b"", usize::MAX)?;
        t.put_local(b"new", b"row", Shred::Yes)?;
        t.commit()?;
        Ok(rows.len() == 200 && rows.iter().all(|(_, v)| v == &[3; 600]))
    };
    assert_eq!(whole(&mut rng), Ok(true));
    let mut told = 0;
    let cuts = [1, 100, 4096, 8192, good.len() / 4, good.len() / 2, good.len() - 4096].map(|n| good[..n].to_vec());
    // each page of redb's its header's region first, then sectors all over
    let zeroed = (0..60).map(|k| {
        let (mut b, at) = (good.clone(), if k < 12 { k * 512 } else { k * 7919 * 512 % (good.len() - 512) });
        b[at..at + 512].fill(0);
        b
    });
    for (i, bytes) in cuts.into_iter().chain(zeroed).enumerate() {
        std::fs::write(&db, &bytes).unwrap();
        std::fs::write(&root, &key).unwrap();
        match whole(&mut rng) {
            Ok(as_written) => assert!(as_written && i >= 7, "damage {i} reads as other data"),
            Err(Error::Backend(BackendError::Damaged(_))) => told += 1,
            Err(e) => assert!(matches!(e, Error::Corrupt(_) | Error::RowsGone | Error::Backend(_)), "damage {i}: {e:?}"),
        }
    }
    assert!(told > 7, "{told} told as damage by redb");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A redb file whose next read fails once `bad` is set.
#[derive(Debug)]
struct BadReads {
    file: redb::backends::FileBackend,
    bad: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Run as the next write begins.
    beside: Beside,
}

type Act = Box<dyn FnOnce() + Send>;

#[derive(Clone, Default)]
struct Beside(std::sync::Arc<std::sync::Mutex<Option<Act>>>);

impl std::fmt::Debug for Beside {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Beside")
    }
}

impl redb::StorageBackend for BadReads {
    fn len(&self) -> std::io::Result<u64> {
        self.file.len()
    }
    fn read(&self, offset: u64, len: usize) -> std::io::Result<Vec<u8>> {
        match self.bad.swap(false, std::sync::atomic::Ordering::SeqCst) {
            true => Err(std::io::Error::other("injected read fault")),
            false => self.file.read(offset, len),
        }
    }
    fn set_len(&self, len: u64) -> std::io::Result<()> {
        self.file.set_len(len)
    }
    fn sync_data(&self, eventual: bool) -> std::io::Result<()> {
        self.file.sync_data(eventual)
    }
    fn write(&self, offset: u64, data: &[u8]) -> std::io::Result<()> {
        let f = self.beside.0.lock().unwrap().take();
        f.into_iter().for_each(|f| f());
        self.file.write(offset, data)
    }
}

// notes/local-store.md, Failed reads: a failed read does not close the store, one made at a view neither: redb refuses
// every call after it, and the next commit lands all the same, though views of before live on
#[test]
fn a_read_failing_at_a_view_does_not_close_the_store() {
    use osis_store::{MemoryRoot, RedbBackend, Shred, Store};
    let dir = std::env::temp_dir().join(format!("osis-store-bad-read-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bad = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let open = || {
        let (path, bad) = (dir.join("db"), bad.clone());
        Box::new(RedbBackend::with_storage(move |_| {
            let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&path)?;
            Ok(BadReads { file: redb::backends::FileBackend::new(file).map_err(std::io::Error::other)?, bad: bad.clone(), beside: Beside::default() })
        }).unwrap())
    };
    let id = |n| BlobId([n; 32]);
    let (root, mut rng) = (MemoryRoot::new(), osis_crypto::SeededRng::from_u64(0));
    let mut s = Store::create(open(), Box::new(root.clone()), Default::default(), &mut rng).unwrap();
    crate::common::commit(&mut s, &mut rng, |t| (0..40).for_each(|n| t.put_blob(&id(n), vec![n; 100_000]).unwrap()));
    drop(s);
    let mut s = Store::open(open(), Box::new(root), Default::default()).unwrap();
    let (v, other) = (s.view().unwrap(), s.view().unwrap());
    bad.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!((0..40).any(|n| v.read(|t| t.get_blob(&id(n))).is_err()), "every blob cached");
    crate::common::commit(&mut s, &mut rng, |t| t.put_local(b"k", b"v", Shred::No).unwrap());
    assert!(!s.closed());
    assert!(v.failed() && other.failed() && v.read(|t| t.get_blob(&id(39))).is_err(), "they hold the file no more");
    assert_eq!(s.view().unwrap().read(|t| t.get_blob(&id(39))).unwrap(), Some(vec![39; 100_000]));
    std::fs::remove_dir_all(&dir).unwrap();
}

// notes/local-store.md, Failed reads: a view's read that fails on another thread while a commit writes is no failure of the
// commit, which lands and says so.
#[test]
fn a_read_failing_at_a_view_beside_a_commit_does_not_fail_it() {
    use osis_store::{Backend, Op, RedbBackend, WriteBatch};
    let dir = std::env::temp_dir().join(format!("osis-store-cut-commit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (bad, beside) = (std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)), Beside::default());
    let open = || {
        let (path, bad, beside) = (dir.join("db"), bad.clone(), beside.clone());
        RedbBackend::with_storage(move |_| {
            let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&path)?;
            Ok(BadReads { file: redb::backends::FileBackend::new(file).map_err(std::io::Error::other)?, bad: bad.clone(), beside: beside.clone() })
        }).unwrap()
    };
    let id = |n| BlobId([n; 32]);
    let mut b = open();
    b.commit(WriteBatch { ops: (0..40).map(|n| Op::PutBlob(id(n), vec![n; 100_000])).collect() }).unwrap();
    drop(b);
    let mut b = open();
    let (v, failed) = (b.view().unwrap(), std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)));
    let f = failed.clone();
    *beside.0.lock().unwrap() = Some(Box::new(move || {
        bad.store(true, std::sync::atomic::Ordering::SeqCst);
        f.store((0..40).any(|n| v.read_blob(&id(n), 0, 1).is_err()), std::sync::atomic::Ordering::SeqCst);
    }));
    assert_eq!(b.commit(WriteBatch { ops: vec![Op::Put(b"k".to_vec(), b"v".to_vec())] }), Ok(()));
    assert!(failed.load(std::sync::atomic::Ordering::SeqCst), "every blob cached");
    assert_eq!(b.get(b"k").unwrap(), Some(b"v".to_vec()));
    std::fs::remove_dir_all(&dir).unwrap();
}
