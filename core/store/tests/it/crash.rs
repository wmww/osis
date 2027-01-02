//! Crash safety: a crash at any durable write of a transaction (or of the recovery after it)
//! leaves the store as before or as after, never between; a shredding transaction counts as
//! committed exactly when its new root record is durable (spec/commits.md §4: one storage
//! transaction per commit applied; notes/local-store.md, Key tree: crash safety).

use crate::common::*;
use osis_crypto::SeededRng;
use osis_store::{Error, Fault, Shred, Store, StoreConfig, Transaction};

type State = (Vec<(Vec<u8>, Vec<u8>)>, Vec<(Vec<u8>, Vec<u8>)>);

fn crash_cfg() -> StoreConfig {
    StoreConfig { spill_bytes: 3000, ..cfg() }
}

fn snapshot(s: &mut Store) -> State {
    let mut rng = SeededRng::from_u64(0);
    let mut t = s.transaction(&mut rng).unwrap();
    let locals = t.scan_local(b"", b"", usize::MAX).unwrap();
    let table = match t.table(&tid(1), &ak("t.0"), 0).unwrap() {
        Some(tb) => t.table_range(tb, b"", None, usize::MAX).unwrap(),
        None => Vec::new(),
    };
    (locals, table)
}

fn setup(s: &mut Store, rng: &mut SeededRng) {
    let mut t = s.transaction(rng).unwrap();
    for i in 0..30u8 {
        t.put_local_in(&[b'k', i], &[i; 20], Shred::No, false).unwrap();
    }
    let tb = t.create_table(&tid(1), &ak("t.0"), 0).unwrap();
    for i in 0..200u32 {
        t.table_put(tb, &i.to_be_bytes(), vec![1; 24], Shred::No).unwrap();
    }
    t.commit().unwrap();
}

/// Transaction shapes: 0 plain (it removes nothing), 1 shredding, 2 large (spills) and shredding.
fn scenario(t: &mut Transaction, kind: u8) -> Result<(), Error> {
    let tb = t.table(&tid(1), &ak("t.0"), 0)?.unwrap();
    let shred = if kind == 0 { Shred::No } else { Shred::Yes };
    for i in 0..10u8 {
        t.put_local_in(&[b'k', i], b"changed", shred, false)?;
    }
    t.put_local_in(b"new", b"value", Shred::No, false)?;
    if kind > 0 {
        t.remove_local(&[b'k', 20])?;
        for i in (0..200u32).step_by(7) {
            t.table_remove(tb, &i.to_be_bytes())?;
        }
    }
    if kind == 2 {
        for i in 1000..1300u32 {
            t.table_put(tb, &i.to_be_bytes(), vec![2; 24], Shred::No)?;
        }
    }
    Ok(())
}

fn no_leftovers(s: &Store) {
    assert!(s.backend(|b| b.scan_prefix(b"j", 10)).unwrap().is_empty(), "journal left");
    assert!(s.backend(|b| b.get(b"p")).unwrap().is_none(), "pending pointer left");
}

fn crash_every_write(dev_name: &str, kind: u8) {
    // Reference run without faults.
    let reference = MemDevice::new();
    let mut rng = SeededRng::from_u64(0);
    let mut s = Store::create(reference.backend(), reference.root(), crash_cfg(), &mut rng).unwrap();
    setup(&mut s, &mut rng);
    let before = snapshot(&mut s);
    let mut t = s.transaction(&mut rng).unwrap();
    scenario(&mut t, kind).unwrap();
    t.commit().unwrap();
    let after = snapshot(&mut s);
    assert_ne!(before, after);

    let mut crashed_after_root = false;
    for n in 0.. {
        let dev = devices(&format!("crash-{kind}-{n}")).into_iter().find(|d| d.name() == dev_name).unwrap();
        let mut rng = SeededRng::from_u64(0);
        let mut s = Store::create(dev.backend(), dev.root(), crash_cfg(), &mut rng).unwrap();
        setup(&mut s, &mut rng);
        let rotation = dev.root().load().unwrap().unwrap().rotation;
        dev.faults().at(n, Fault::Crash);
        let result = {
            let mut t = s.transaction(&mut rng).unwrap();
            match scenario(&mut t, kind) {
                Ok(()) => t.commit(),
                Err(e) => Err(e),
            }
        };
        let crashed = dev.faults().crashed();
        assert_eq!(result.is_err(), crashed, "write {n}");
        drop(s);
        dev.faults().revive();
        let rooted = dev.root().load().unwrap().unwrap().rotation > rotation;
        // A crash during recovery too, when recovery has work.
        dev.faults().at(0, Fault::Crash);
        let s = Store::open(dev.backend(), dev.root(), crash_cfg());
        dev.faults().revive();
        drop(s);
        let mut s = Store::open(dev.backend(), dev.root(), crash_cfg()).unwrap();
        no_leftovers(&s);
        let state = snapshot(&mut s);
        if !crashed {
            assert_eq!(state, after);
            // Writes: plain 1; shredding 3 (batch, root, cleanup); spilling more.
            assert!(n >= [1, 3, 4][usize::from(kind)], "{dev_name} kind {kind}: {n} writes");
            assert_eq!(crashed_after_root, kind > 0, "{dev_name} kind {kind}: a crash after the root write");
            return;
        }
        assert!(state == before || state == after, "{dev_name} kind {kind}: torn state after crash at write {n}");
        crashed_after_root |= rooted;
        if kind > 0 {
            assert_eq!(state == after, rooted, "kind {kind}: committed exactly when the new root is durable (crash at {n})");
        }
        // The store works on.
        commit(&mut s, &mut rng, |t| t.put_local_in(b"later", b"x", Shred::Yes, false).unwrap());
        drop(s);
        let mut s = reopen_cfg(&*dev);
        assert_eq!(snapshot(&mut s).0.iter().find(|(k, _)| k == b"later").map(|(_, v)| v.clone()), Some(b"x".to_vec()));
    }
}

fn reopen_cfg(dev: &dyn Device) -> Store {
    Store::open(dev.backend(), dev.root(), crash_cfg()).unwrap()
}

// spec/commits.md §4: all or nothing at every crash point.
#[test]
fn crash_plain_transaction() {
    for d in devices("names-plain") {
        crash_every_write(d.name(), 0);
    }
}

// notes/local-store.md, Key tree: deletion counts only after the root replacement is durable.
#[test]
fn crash_shredding_transaction() {
    for d in devices("names-shred") {
        crash_every_write(d.name(), 1);
    }
}

// spec/crdt.md §8: a commit has no size limit; a large transaction spills and stays atomic.
#[test]
fn crash_spilling_transaction() {
    for d in devices("names-spill") {
        crash_every_write(d.name(), 2);
    }
}

// A blob a crashed commit put is gone with the rest of it, and one it put again stays: blobs
// land with their transaction, a shredding one's at its root record.
#[test]
fn a_crashed_commit_takes_only_the_blobs_it_added() {
    let (old, new) = (osis_base::BlobId([1; 32]), osis_base::BlobId([2; 32]));
    crash_at_each_write(
        0..16,
        |s, rng| commit(s, rng, |t| {
            t.put_blob(&old, vec![1; 40]).unwrap();
            t.put_local_in(b"x", b"", Shred::No, false).unwrap();
        }),
        |t, _| {
            t.put_blob(&old, vec![1; 40]).unwrap();
            t.put_blob(&new, vec![2; 40]).unwrap();
            assert!(t.remove_local(b"x").unwrap());
        },
        |k, t, _| {
            let landed = t.get_local(b"x").unwrap().is_none();
            assert_eq!(t.blob_len(&new).unwrap().is_some(), landed, "crash at {k}");
            assert_eq!(t.blob_len(&old).unwrap(), Some(40), "crash at {k}");
            landed
        },
    );
}

/// Two stores of one file, each holding `old`, and a blob.
fn two(dev: &dyn Device, rng: &mut SeededRng) -> [Store; 2] {
    let mut parts = Store::create_parts::<2>(dev.backend(), dev.root(), crash_cfg(), rng).unwrap();
    let [a, b] = &mut parts;
    Store::land(&mut [a, b], rng).unwrap();
    for s in &mut parts {
        commit(s, rng, |t| t.put_local_in(b"old", b"value", Shred::No, false).unwrap());
    }
    commit(&mut parts[1], rng, |t| t.put_blob(&osis_base::BlobId([1; 32]), vec![1; 40]).unwrap());
    parts
}

/// Several transactions of each, staged: rows written over again, one aborted between, a blob for a blob; with
/// `large` past what is kept in memory.
fn stage(parts: &mut [Store; 2], rng: &mut SeededRng, shred: [Shred; 2], large: bool) -> Result<(), Error> {
    parts[0].stage();
    for round in 0..3u8 {
        for (s, shred) in parts.iter_mut().zip(shred) {
            let mut t = s.transaction(rng)?;
            t.put_local_in(b"old", &[round], if round == 0 { shred } else { Shred::No }, false)?;
            for i in 0..if large { 200u8 } else { 1 } {
                t.put_local_in(&[b'n', i], &[round; 30], Shred::No, false)?;
            }
            t.commit()?;
            let mut t = s.transaction(rng)?;
            for i in 0..if large { 200u8 } else { 1 } {
                t.put_local_in(&[b'n', i], b"aborted", Shred::Yes, false)?;
            }
            t.remove_local(b"old")?;
        }
    }
    let mut t = parts[1].transaction(rng)?;
    t.put_blob(&osis_base::BlobId([2; 32]), vec![2; 40])?;
    t.delete_blob(&osis_base::BlobId([1; 32]));
    t.commit()
}

// notes/local-store.md, Landing: what two stores of one file commit while it stages is durable at once: a crash
// at any write, and at the recovery after it, leaves both as before or both as after, blobs too, and nothing of an
// aborted transaction. Shredding in either, both or neither; small, or spilled.
#[test]
fn two_stores_land_together_or_not_at_all() {
    use Shred::{No, Yes};
    for shred in [[No, No], [Yes, No], [No, Yes], [Yes, Yes]] {
        for large in [false, true] {
            let what = format!("shred {shred:?}, large {large}");
            let state = |parts: &mut [Store; 2]| {
                let rows = [0, 1].map(|i| snapshot(&mut parts[i]).0);
                let blobs = [1, 2].map(|b| commit(&mut parts[1], &mut SeededRng::from_u64(1), |t| t.blob_len(&osis_base::BlobId([b; 32])).unwrap()));
                (rows, blobs)
            };
            let dev = MemDevice::new();
            let mut rng = SeededRng::from_u64(0);
            let mut parts = two(&dev, &mut rng);
            let before = state(&mut parts);
            stage(&mut parts, &mut rng, shred, large).unwrap();
            let after = state(&mut parts);
            assert_ne!(before, after, "{what}: a transaction reads what those before it staged");
            for n in 0.. {
                let dev = MemDevice::new();
                let mut rng = SeededRng::from_u64(0);
                let mut parts = two(&dev, &mut rng);
                dev.faults().at(n, Fault::Crash);
                let r = stage(&mut parts, &mut rng, shred, large).and_then(|()| {
                    let [a, b] = &mut parts;
                    Store::land(&mut [a, b], &mut rng)
                });
                let crashed = dev.faults().crashed();
                assert_eq!(r.is_err(), crashed, "{what}: write {n}: {r:?}");
                drop(parts);
                dev.faults().revive();
                dev.faults().at(0, Fault::Crash);
                drop(Store::open_parts::<2>(dev.backend(), dev.root(), crash_cfg()));
                dev.faults().revive();
                let mut parts = Store::open_parts::<2>(dev.backend(), dev.root(), crash_cfg()).unwrap();
                no_leftovers(&parts[0]);
                let now = state(&mut parts);
                if !crashed {
                    assert_eq!(now, after, "{what}");
                    assert!(if large { n > 3 } else { n == if shred == [No, No] { 1 } else { 3 } }, "{what}: {n} writes");
                    break;
                }
                assert!(now == before || now == after, "{what}: torn by a crash at write {n}: {now:?}");
            }
        }
    }
}
