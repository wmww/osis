//! Shredding: after a shredded drop, an attacker holding the device (every key the current root
//! yields) and every byte ever written (freed pages, old versions) recovers nothing
//! (spec/history.md §8; spec/crypto.md, Deleted stays deleted).

use crate::common::*;
use osis_base::{BlobId, CommitId};
use osis_crypto::SeededRng;
use osis_store::{AspectUnit, Evidence, PendingKind, Shred, Store};
use std::collections::BTreeSet;

/// A store on a device recording every row and blob written (`MemoryBackend::record_history`).
fn recorded() -> (MemDevice, SeededRng, Store) {
    let dev = MemDevice::new();
    dev.backend.record_history();
    let mut rng = SeededRng::from_u64(0);
    let s = create(&dev, &mut rng);
    (dev, rng, s)
}

/// Everything an attacker recovers (`osis_store::attack`): from the keys the current tree
/// yields and every row and blob ever written.
fn attack(s: &mut Store, dev: &MemDevice) -> Vec<Vec<u8>> {
    osis_store::attack(&Evidence::of(s.forensic_keys().unwrap(), &dev.backend), None).into_iter().map(|r| r.plain).collect()
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn recoverable(s: &mut Store, dev: &MemDevice, marker: &[u8]) -> bool {
    attack(s, dev).iter().any(|p| contains(p, marker))
}

/// Writes `marker` into every kind of unit, then rewrites some of them without shredding so old
/// versions pile up in the history.
fn plant(s: &mut Store, rng: &mut SeededRng, marker: &[u8]) {
    let (t1, a) = (tid(1), ak("doc.0"));
    let mut t = s.transaction(rng).unwrap();
    let unit = AspectUnit { state: [b"live:", marker].concat() };
    t.put_aspect(&t1, &a, &unit, Shred::No).unwrap();
    t.put_local_in(b"local/1", &[marker, b"local"].concat(), Shred::No, false).unwrap();
    t.put_local_in(b"local/2", b"other local", Shred::No, false).unwrap();
    let big = t.create_table(&t1, &ak("big.0"), 0).unwrap();
    for i in 0..300u32 {
        t.table_put(big, &i.to_be_bytes(), format!("element {i}").into_bytes(), Shred::No).unwrap();
    }
    t.table_put(big, &150u32.to_be_bytes(), [b"elem:", marker].concat(), Shred::No).unwrap();
    t.put_pending(&CommitId([3; 32]), PendingKind::Parked, None, 0, &[b"commit:", marker, &[0; 400]].concat(), false).unwrap();
    t.commit().unwrap();
    // Unrelated edits: same unit keys, new versions.
    for round in 0..3u8 {
        let mut t = s.transaction(rng).unwrap();
        let mut u = t.get_aspect(&t1, &a).unwrap().unwrap();
        u.state = vec![round; 5];
        t.put_aspect(&t1, &a, &u, Shred::No).unwrap();
        t.table_put(big, &151u32.to_be_bytes(), vec![round; 8], Shred::No).unwrap();
        t.commit().unwrap();
    }
}

/// The shredded drops of every unit kind holding the marker. The catalog record goes last, in a
/// transaction of its own: a shredded drop rewrites its whole catalog page under a fresh key, so
/// the earlier drops would otherwise erase the record's old copies whether it was shredded or not.
fn shred_all(s: &mut Store, rng: &mut SeededRng) {
    let (t1, a) = (tid(1), ak("doc.0"));
    let mut t = s.transaction(rng).unwrap();
    t.put_aspect(&t1, &a, &AspectUnit { state: b"live".to_vec() }, Shred::Yes).unwrap();
    let big = t.table(&t1, &ak("big.0"), 0).unwrap().unwrap();
    t.table_put(big, &150u32.to_be_bytes(), b"element 150".to_vec(), Shred::Yes).unwrap();
    assert!(t.remove_pending(&CommitId([3; 32])).unwrap());
    t.commit().unwrap();
    commit(s, rng, |t| assert!(t.remove_local(b"local/1").unwrap()));
}

// spec/history.md §8: dropping a body destroys every local copy so that later compromise recovers nothing; aspect units, catalog records, table pages and pending commits likewise.
#[test]
fn shredded_content_is_unrecoverable() {
    let (dev, mut rng, mut s) = recorded();
    let marker = b"MARKER-7f3a9c";
    plant(&mut s, &mut rng, marker);
    assert!(recoverable(&mut s, &dev, marker), "the attack finds live content");
    shred_all(&mut s, &mut rng);
    assert!(!recoverable(&mut s, &dev, marker), "shredded content recovered");
    // Live content is still readable, and still found by the attack.
    let mut t = s.transaction(&mut rng).unwrap();
    assert_eq!(t.get_local(b"local/2").unwrap(), Some(b"other local".to_vec()));
    drop(t);
    assert!(recoverable(&mut s, &dev, b"other local"));
    // Backends hold ciphertext only.
    assert!(dev.backend.history().iter().all(|(k, v)| !contains(k, marker) && !contains(v, marker)));
}

// spec/history.md §8: a record written before page splits moved it to other slots is still
// unrecoverable after its shredded removal (pages losing entries are rewritten shredded).
#[test]
fn shred_after_splits_and_merges() {
    let (dev, mut rng, mut s) = recorded();
    let mut t = s.transaction(&mut rng).unwrap();
    for i in 0..200u32 {
        t.put_local_in(format!("a{i:04}").as_bytes(), &[1; 40], Shred::No, false).unwrap();
    }
    t.commit().unwrap();
    commit(&mut s, &mut rng, |t| t.put_local_in(b"m-victim", b"SECRET-MARK", Shred::No, false).unwrap());
    // Inserts around the victim split its page (each transaction commits a page version);
    // removals merge pages.
    for i in 0..12u32 {
        let mut t = s.transaction(&mut rng).unwrap();
        for j in 0..5 {
            t.put_local_in(format!("l{i:02}{j}").as_bytes(), &[1; 40], Shred::No, false).unwrap();
            t.put_local_in(format!("b{i:02}{j}").as_bytes(), &[1; 40], Shred::No, false).unwrap();
        }
        t.commit().unwrap();
    }
    for i in 0..10u32 {
        let mut t = s.transaction(&mut rng).unwrap();
        for j in 0..20 {
            t.remove_local(format!("a{:04}", i * 20 + j).as_bytes()).unwrap();
        }
        t.commit().unwrap();
    }
    assert!(recoverable(&mut s, &dev, b"SECRET-MARK"));
    commit(&mut s, &mut rng, |t| assert!(t.remove_local(b"m-victim").unwrap()));
    assert!(!recoverable(&mut s, &dev, b"SECRET-MARK"), "recovered from a page version before a split or merge");
}

// notes/local-store.md, Key tree: without `Shred::Yes` an overwrite may stay recoverable from
// freed storage; any later shred along the same key path makes it unrecoverable too.
#[test]
fn unshredded_overwrite_is_recoverable_until_a_later_shred() {
    // the same bytes again, shredded, change nothing read and erase what came before
    for later in [&b"newer"[..], b"new"] {
        let (dev, mut rng, mut s) = recorded();
        commit(&mut s, &mut rng, |t| t.put_local_in(b"k", b"old-MARK", Shred::No, false).unwrap());
        commit(&mut s, &mut rng, |t| t.put_local_in(b"k", b"new", Shred::No, false).unwrap());
        assert!(recoverable(&mut s, &dev, b"old-MARK"));
        commit(&mut s, &mut rng, |t| t.put_local_in(b"k", later, Shred::Yes, false).unwrap());
        assert!(!recoverable(&mut s, &dev, b"old-MARK"));
    }
}

// notes/local-store.md, Shred semantics: a local record put in place of another erases it with nobody asking; a new one,
// and the same again, has nothing to erase and takes no new root.
#[test]
fn a_record_put_erases_what_it_replaces() {
    let (dev, mut rng, mut s) = recorded();
    let rotation = || dev.root().load().unwrap().unwrap().rotation;
    let first = rotation();
    commit(&mut s, &mut rng, |t| t.put_local(b"k", b"old-MARK").unwrap());
    commit(&mut s, &mut rng, |t| t.put_local(b"k", b"old-MARK").unwrap());
    assert_eq!(rotation(), first, "nothing was replaced");
    assert!(recoverable(&mut s, &dev, b"old-MARK"));
    commit(&mut s, &mut rng, |t| t.put_local(b"k", b"new").unwrap());
    assert!(!recoverable(&mut s, &dev, b"old-MARK"));
}

// notes/local-store.md, Shred semantics: a shredded write stays shredded through later writes
// of the same unit in its transaction, unshredded ones included: a page rewritten, a large value
// rewritten, a large value removed.
#[test]
fn a_shred_holds_through_later_writes_in_its_transaction() {
    let big = |m: &[u8]| [m, &[7u8; 300][..]].concat();
    type Then = fn(&mut osis_store::Transaction<'_>);
    let cases: [(&[u8], Then); 3] = [
        (b"old-MARK", |t| t.put_local_in(b"k", b"newer", Shred::No, false).unwrap()),
        (b"old-BIG-MARK", |t| t.put_local_in(b"k", &[b'x'; 301], Shred::No, false).unwrap()),
        (b"old-BIG-MARK", |t| assert!(t.remove_local(b"k").unwrap())),
    ];
    for (marker, then) in cases {
        let (dev, mut rng, mut s) = recorded();
        let old = if marker.len() > 8 { big(marker) } else { marker.to_vec() };
        commit(&mut s, &mut rng, |t| t.put_local_in(b"k", &old, Shred::No, false).unwrap());
        commit(&mut s, &mut rng, |t| {
            t.put_local_in(b"k", &if marker.len() > 8 { big(b"new") } else { b"new".to_vec() }, Shred::Yes, false).unwrap();
            then(t);
        });
        assert!(!recoverable(&mut s, &dev, marker), "{}", String::from_utf8_lossy(marker));
    }
}

// notes/local-store.md, Key tree: the same contract for a value above a quarter page (its own
// unit): a later shred of the key reaches every earlier unshredded version, though each lived
// in a unit of its own (spec/history.md §8: dropping destroys every local copy).
#[test]
fn unshredded_large_overwrite_is_unrecoverable_after_a_later_shred() {
    let (dev, mut rng, mut s) = recorded();
    let big = |m: &[u8]| [m, &[7u8; 300][..]].concat();
    // Other units around the old value, so its leaf of the key tree holds only units the later
    // writes leave alone.
    let fill = |s: &mut Store, rng: &mut SeededRng, tag: &str| {
        let mut t = s.transaction(rng).unwrap();
        for i in 0..64u32 {
            t.put_local_in(format!("{tag}{i:03}").as_bytes(), &big(b"filler"), Shred::No, false).unwrap();
        }
        t.commit().unwrap();
    };
    fill(&mut s, &mut rng, "a");
    commit(&mut s, &mut rng, |t| t.put_local_in(b"k", &big(b"old-BIG-MARK"), Shred::No, false).unwrap());
    fill(&mut s, &mut rng, "z");
    commit(&mut s, &mut rng, |t| t.put_local_in(b"k", &big(b"new"), Shred::No, false).unwrap());
    assert!(recoverable(&mut s, &dev, b"old-BIG-MARK"));
    commit(&mut s, &mut rng, |t| t.put_local_in(b"k", &big(b"newer"), Shred::Yes, false).unwrap());
    assert!(!recoverable(&mut s, &dev, b"old-BIG-MARK"), "an earlier version of a large value survived the shred");
}

// spec/crypto.md, Deleted stays deleted: the file backend holds ciphertext only.
#[test]
fn file_backend_holds_no_plaintext() {
    let dev = FileDevice::new("shred");
    let mut rng = SeededRng::from_u64(0);
    let mut s = create(&dev, &mut rng);
    plant(&mut s, &mut rng, b"MARKER-file");
    shred_all(&mut s, &mut rng);
    drop(s);
    let raw = std::fs::read(dev.dir.join("db")).unwrap();
    // Store files are readable by their owner only.
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(dev.dir.join("db")).unwrap().permissions()) & 0o077, 0);
    assert!(!contains(&raw, b"MARKER-file"));
    assert!(!contains(&raw, b"element 1"));
    let mut s = reopen(&dev);
    let mut t = s.transaction(&mut rng).unwrap();
    assert_eq!(t.get_local(b"local/1").unwrap(), None);
    assert_eq!(t.get_local(b"local/2").unwrap(), Some(b"other local".to_vec()));
}

/// Blobs as osis-blob frames them, without a prefix: enough for the attack's blob paths.
const CIPHERS: osis_store::Ciphers = osis_store::Ciphers {
    open: |blob, key| osis_crypto::decrypt_blob(blob, 0, &osis_crypto::Secret32::from_bytes(*key)).ok(),
    sections: |_| Vec::new(),
};

// spec/crypto.md, Deleted stays deleted: a blob's ciphertext outlives its deletion in
// freed storage, so its key must not: the attack opens a blob through a recorded key or a wrap
// under a data key the device still yields, and through neither once both are dropped
// shredded (the data key still held)
#[test]
fn blob_keys_and_wraps_dropped_leave_the_blob_unopenable() {
    let (dev, mut rng, mut s) = recorded();
    let secret = osis_crypto::Secret32::from_bytes([9; 32]);
    let blob = |m: &[u8], rng: &mut SeededRng| {
        let (key, b) = osis_crypto::encrypt_blob(&[], m, rng).unwrap();
        (osis_crypto::blob_id(&b), key, b)
    };
    let (wrapped, wkey, wb) = blob(b"WRAPPED-BLOB-MARK", &mut rng);
    // a wrap at the start of a value above a quarter page, which sits in a unit of its own
    let (big, bkey, bb) = blob(b"LARGE-WRAP-MARK", &mut rng);
    // the keyed blob holds the key of an inner one (as a large value's tree node holds chunk keys)
    let (inner, ikey, ib) = blob(b"INNER-BLOB-MARK", &mut rng);
    let (keyed, kkey, kb) = blob(&[b"KEYED-BLOB-MARK".as_slice(), ikey.expose()].concat(), &mut rng);
    let mut t = s.transaction(&mut rng).unwrap();
    t.put_blob(&inner, ib).unwrap();
    t.put_blob(&wrapped, wb).unwrap();
    t.put_local_in(&[b"wrap/".as_slice(), &wrapped.0].concat(), &osis_crypto::wrap(&secret, &wrapped, &wkey, 1).unwrap(), Shred::No, false).unwrap();
    t.put_blob(&big, bb).unwrap();
    t.put_local_in(&[b"wrap/".as_slice(), &big.0].concat(), &[&osis_crypto::wrap(&secret, &big, &bkey, 1).unwrap()[..], &[7u8; 300]].concat(), Shred::No, false).unwrap();
    t.put_blob(&keyed, kb).unwrap();
    t.put_local_in(&[b"blobkey/".as_slice(), &keyed.0].concat(), kkey.expose(), Shred::No, false).unwrap();
    t.commit().unwrap();
    let found = |s: &mut Store, m: &[u8]| {
        let ev = Evidence { secrets: vec![*secret.expose()], ..Evidence::of(s.forensic_keys().unwrap(), &dev.backend) };
        osis_store::attack(&ev, Some(&CIPHERS)).into_iter().filter(|r| contains(&r.plain, m)).map(|r| r.from).collect::<Vec<_>>()
    };
    assert_eq!(found(&mut s, b"WRAPPED-BLOB-MARK"), vec![osis_store::Source::Blob { id: wrapped, wrapped: true }]);
    assert_eq!(found(&mut s, b"LARGE-WRAP-MARK"), vec![osis_store::Source::Blob { id: big, wrapped: true }]);
    assert_eq!(found(&mut s, b"KEYED-BLOB-MARK"), vec![osis_store::Source::Blob { id: keyed, wrapped: false }]);
    assert_eq!(found(&mut s, b"INNER-BLOB-MARK"), vec![osis_store::Source::Blob { id: inner, wrapped: false }]);
    // one drop per transaction, each judged before the next: a shredded drop rewrites the whole
    // catalog page under a fresh key, erasing the other record's old copies too
    let mut t = s.transaction(&mut rng).unwrap();
    assert!(t.remove_local(&[b"blobkey/".as_slice(), &keyed.0].concat()).unwrap());
    t.delete_blob(&keyed);
    t.delete_blob(&inner);
    t.commit().unwrap();
    assert_eq!(found(&mut s, b"KEYED-BLOB-MARK"), vec![], "a dropped key opened its blob");
    assert_eq!(found(&mut s, b"INNER-BLOB-MARK"), vec![], "a key inside a dropped blob opened its blob");
    assert_eq!(found(&mut s, b"WRAPPED-BLOB-MARK").len(), 1, "the live wrap still opens its blob");
    let mut t = s.transaction(&mut rng).unwrap();
    assert!(t.remove_local(&[b"wrap/".as_slice(), &wrapped.0].concat()).unwrap());
    t.delete_blob(&wrapped);
    t.commit().unwrap();
    assert_eq!(found(&mut s, b"WRAPPED-BLOB-MARK"), vec![], "a dropped wrap opened its blob");
    // the freed ciphertexts are still in the attacker's hands
    assert_eq!(dev.backend.blob_history().iter().filter(|(_, b)| b.is_some()).count(), 4);
}

// notes/test-security.md, Forensic attack: a key or a wrap opens its blob wherever it lies in what was recovered (at the
// start, at any offset, at the very end), however many others are looked for beside it, and one cut short opens nothing
#[test]
fn the_attack_finds_a_secret_wherever_it_lies() {
    for among in [0, 1, 4, 5, 60, 500] {
        let (dev, mut rng, mut s) = recorded();
        let secret = osis_crypto::Secret32::from_bytes([9; 32]);
        let mut due = BTreeSet::new();
        let mut keys = SeededRng::from_u64(1);
        let mut t = s.transaction(&mut rng).unwrap();
        let places = [(0, 0), (1, 0), (0, 1), (7, 9), (8, 8), (63, 0), (64, 65), (3000, 5), (5, 3000), (20_000, 0)];
        for (i, (before, after)) in places.into_iter().enumerate() {
            for (wrapped, cut) in [(false, false), (true, false), (false, true), (true, true)] {
                let (key, b) = osis_crypto::encrypt_blob(&[], format!("{i} {wrapped} {cut}").as_bytes(), &mut keys).unwrap();
                let id = osis_crypto::blob_id(&b);
                let mut left = if wrapped { osis_crypto::wrap(&secret, &id, &key, 1).unwrap().to_vec() } else { key.expose().to_vec() };
                if cut {
                    left.pop();
                } else {
                    due.insert(id);
                }
                t.put_blob(&id, b).unwrap();
                t.put_local_in(&[b"left/".as_slice(), &id.0].concat(), &[vec![0xee; before], left, vec![0xee; after]].concat(), Shred::No, false).unwrap();
            }
        }
        for _ in 0..among {
            let (_, b) = osis_crypto::encrypt_blob(&[], b"its key is nowhere", &mut keys).unwrap();
            t.put_blob(&osis_crypto::blob_id(&b), b).unwrap();
        }
        t.commit().unwrap();
        let ev = Evidence { secrets: vec![*secret.expose()], ..Evidence::of(s.forensic_keys().unwrap(), &dev.backend) };
        let found: BTreeSet<BlobId> = osis_store::attack(&ev, Some(&CIPHERS)).into_iter().filter_map(|r| match r.from {
            osis_store::Source::Blob { id, .. } => Some(id),
            _ => None,
        }).collect();
        assert_eq!(found, due, "beside {among} whose keys are nowhere");
    }
}

// spec/crypto.md, Deleted stays deleted: the attack reads what the store keeps in clear (pointer and
// journal rows) and blobs as stored
#[test]
fn attack_reads_clear_rows_and_raw_blobs() {
    let dev = MemDevice::new();
    dev.backend.record_history();
    let mut rng = SeededRng::from_u64(0);
    // every write spills, so a journal row is written
    let mut s = Store::create(dev.backend(), dev.root(), osis_store::StoreConfig { spill_bytes: 1, ..cfg() }, &mut rng).unwrap();
    commit(&mut s, &mut rng, |t| t.put_blob(&BlobId([5; 32]), b"CLEAR-BLOB-MARK".to_vec()).unwrap());
    let all = osis_store::attack(&Evidence::of(s.forensic_keys().unwrap(), &dev.backend), None);
    assert!(all.iter().any(|r| r.from == osis_store::Source::RawBlob(BlobId([5; 32])) && contains(&r.plain, b"CLEAR-BLOB-MARK")));
    assert!(all.iter().any(|r| r.from == osis_store::Source::Row(b"r".to_vec())), "the clear pointer row");
    assert!(all.iter().any(|r| matches!(&r.from, osis_store::Source::Row(k) if k.first() == Some(&b'j'))), "a clear journal row");
}

// spec/crypto.md, Nothing guessable (no confirmation of a guess): around a shredded drop of a small
// entry, every slot's rewritten unit keeps its padded length or moves one Padmé class step
// (notes/local-store.md, Row padding), so freed versions do not show the entry's length
#[test]
fn shredded_small_drop_keeps_unit_lengths_within_a_class_step() {
    let (dev, mut rng, mut s) = recorded();
    let mut t = s.transaction(&mut rng).unwrap();
    for i in 0..100u32 {
        t.put_local_in(format!("a{i:04}").as_bytes(), &[1; 40], Shred::No, false).unwrap();
    }
    t.put_local_in(b"m-victim", b"SMALL-SECRET", Shred::No, false).unwrap();
    t.commit().unwrap();
    let before = dev.backend.history().len();
    commit(&mut s, &mut rng, |t| assert!(t.remove_local(b"m-victim").unwrap()));
    // unit rows `u part slot ver`: the last version of each slot before the drop and the drop's
    let units = |rows: &[(Vec<u8>, Vec<u8>)]| -> std::collections::BTreeMap<Vec<u8>, usize> {
        let ct = |v: &Vec<u8>| v.len() - 24 - 16;
        rows.iter().filter(|(k, _)| k.len() == 18 && k[0] == b'u').map(|(k, v)| (k[..10].to_vec(), ct(v))).collect()
    };
    let h = dev.backend.history();
    let (old, new) = (units(&h[..before]), units(&h[before..]));
    let mut compared = 0;
    for (slot, n) in &new {
        let Some(o) = old.get(slot) else { continue };
        let (lo, hi) = ((*o).min(*n), (*o).max(*n));
        assert!(lo == hi || osis_crypto::padme(lo + 1) == hi, "slot {slot:?}: {o} B then {n} B");
        compared += 1;
    }
    assert!(compared > 0, "the drop rewrote a unit");
    assert!(!recoverable(&mut s, &dev, b"SMALL-SECRET"));
}

// spec/history.md §8, notes/local-store.md, Landing: a value shredded by one staged transaction is erased by the
// landing though a later one writes its page over without shredding; and one that was only ever staged is never
// given to the device.
#[test]
fn what_a_staged_transaction_shreds_is_erased_by_the_landing() {
    let (dev, mut rng, mut s) = recorded();
    commit(&mut s, &mut rng, |t| t.put_local_in(b"k", b"LANDED-SECRET", Shred::No, false).unwrap());
    s.stage();
    commit(&mut s, &mut rng, |t| t.put_local_in(b"k", b"STAGED-SECRET", Shred::Yes, false).unwrap());
    commit(&mut s, &mut rng, |t| t.put_local_in(b"k", b"public", Shred::Yes, false).unwrap());
    commit(&mut s, &mut rng, |t| t.put_local_in(b"l", b"other", Shred::No, false).unwrap());
    assert!(recoverable(&mut s, &dev, b"LANDED-SECRET"), "nothing is erased before the landing");
    Store::land(&mut [&mut s], &mut rng).unwrap();
    assert!(!recoverable(&mut s, &dev, b"LANDED-SECRET"));
    assert!(!recoverable(&mut s, &dev, b"STAGED-SECRET"));
    assert!(recoverable(&mut s, &dev, b"public"));
}

/// Entries of `near_merging`'s table, every third of them held.
const N: u32 = 120;

fn near_key(i: u32) -> String {
    format!("{i:04}{}", "k".repeat(30))
}

fn near_mark(v: &str, i: u32) -> String {
    format!("{v}-{i:04}-MARK")
}

fn near_table(t: &mut osis_store::Transaction<'_>) -> osis_store::Table {
    t.table(&tid(1), &ak("t.0"), 0).unwrap().unwrap()
}

/// A recording device with a table whose pages are all near empty, so that a removal merges two; each entry was "old" (`near_mark`)
/// and is "new", rewritten unshredded.
fn near_merging() -> (MemDevice, SeededRng) {
    let (dev, mut rng, mut s) = recorded();
    commit(&mut s, &mut rng, |t| {
        let tb = t.create_table(&tid(1), &ak("t.0"), 0).unwrap();
        (0..N).for_each(|i| assert!(t.table_put(tb, near_key(i).as_bytes(), vec![1; 24], Shred::No).unwrap()));
    });
    commit(&mut s, &mut rng, |t| {
        let tb = near_table(t);
        (0..N).filter(|i| i % 3 != 0).for_each(|i| assert!(t.table_remove(tb, near_key(i).as_bytes()).unwrap()));
    });
    for v in ["old", "new"] {
        commit(&mut s, &mut rng, |t| {
            let tb = near_table(t);
            (0..N).step_by(3).for_each(|i| assert!(!t.table_put(tb, near_key(i).as_bytes(), near_mark(v, i).into(), Shred::No).unwrap()));
        });
    }
    (dev, rng)
}

// notes/local-store.md, Shred semantics: a shredded removal erases the earlier versions of every page it writes or deletes, both
// that it merges among them, and where the power goes at any of its writes, once it is done again. What the page merged into had
// replaced unshredded stayed in its freed versions otherwise.
#[test]
fn a_shredded_removal_that_merges_pages_erases_the_earlier_versions_of_both() {
    let (dev, mut rng) = near_merging();
    let (key, mark, table) = (near_key, near_mark, near_table);
    let units = |d: &MemDevice| osis_store::Backend::scan_prefix(&d.backend, b"u", usize::MAX).unwrap().len();
    // the first entry, whose page takes in the next one, and the last, whose page goes into the one before: each with an entry
    // of that other page
    for (gone, other) in [(0, 21), (N - 3, N - 21)] {
        for n in 0.. {
            let dev = dev.copy();
            let mut s = reopen(&dev);
            let before = units(&dev);
            let found = |s: &mut Store, m: String| recoverable(s, &dev, m.as_bytes());
            assert!(found(&mut s, mark("old", gone)) && found(&mut s, mark("old", other)));
            let remove = |s: &mut Store, rng: &mut SeededRng| {
                let mut t = s.transaction(rng)?;
                let tb = table(&mut t);
                assert!(t.table_remove(tb, key(gone).as_bytes())?);
                t.commit()
            };
            dev.faults.at(n, osis_store::Fault::Crash);
            let crashed = remove(&mut s, &mut rng).is_err();
            dev.faults.revive();
            if crashed {
                drop(s);
                s = reopen(&dev);
                let mut t = s.transaction(&mut rng).unwrap();
                let tb = table(&mut t);
                let left = t.table_get(tb, key(gone).as_bytes()).unwrap().is_some();
                drop(t);
                if left {
                    remove(&mut s, &mut rng).unwrap();
                }
            }
            assert!(units(&dev) < before, "merged");
            for m in [mark("old", gone), mark("new", gone), mark("old", other)] {
                assert!(!found(&mut s, m.clone()), "{m}, power lost at write {n}: {crashed}");
            }
            assert!(found(&mut s, mark("new", other)), "what stands is read");
            if !crashed {
                assert!(n > 2, "{n}");
                break;
            }
        }
    }
}

// notes/local-store.md, Shred semantics: an entry that an unshredded removal beside it moved to another page is erased by a
// shredded write of it, in the page it was moved from too.
#[test]
fn an_entry_moved_by_a_merge_is_erased_where_it_was() {
    let (dev, mut rng) = near_merging();
    for i in (0..N).step_by(3) {
        for j in [i.checked_sub(3), Some(i + 3)].into_iter().flatten().filter(|j| *j < N) {
            let dev = dev.copy();
            let mut s = reopen(&dev);
            commit(&mut s, &mut rng, |t| {
                let tb = near_table(t);
                assert!(t.table_remove(tb, near_key(i).as_bytes()).unwrap());
            });
            // (a removal would merge again, and erase more)
            commit(&mut s, &mut rng, |t| {
                let tb = near_table(t);
                assert!(!t.table_put(tb, near_key(j).as_bytes(), b"public".to_vec(), Shred::Yes).unwrap());
            });
            let found = attack(&mut s, &dev);
            for v in ["old", "new"] {
                assert!(!found.iter().any(|p| contains(p, near_mark(v, j).as_bytes())), "{v} {j}, after {i}");
            }
        }
    }
}

// spec/crypto.md, Deleted stays deleted; notes/sync-store.md: a unit a node stopped holding leaves its name neither in the peer
// records nor in the log, the log's earlier events of it included
#[test]
fn a_unit_forgotten_leaves_its_name_nowhere() {
    const GONE: [u8; 6] = [0x07, 0x37, 0x67, 0x97, 0xc7, 0xe7];
    const IN_SHORT: u8 = 0xf7;
    let unit = |n: u8| osis_blob::Unit::Kept(tid(n));
    type Write = fn(&mut osis_store::Transaction<'_>, &osis_blob::Unit, &osis_store::RecordId);
    type Forget = fn(&mut osis_store::Transaction<'_>, &osis_blob::Unit);
    let cases: [(&str, Write, Forget); 3] = [
        ("a row in a record", |t, u, r| t.record_put_row(r, b'm', u, b"", vec![1]).unwrap(), |t, u| t.records_forget_unit(u, b"").unwrap()),
        ("a row with a key in a record", |t, u, r| t.record_put_row(r, b'k', u, &[0xff, u.to_bytes()[0]], vec![1]).unwrap(), |t, u| t.records_forget_unit(u, b"").unwrap()),
        ("events", |t, u, _| _ = t.log_added(*u, BlobId([3; 32])).unwrap(), |t, u| t.log_forget(*u).unwrap()),
    ];
    for (what, write, forget) in cases {
        let (dev, mut rng, mut s) = recorded();
        let (r, short) = commit(&mut s, &mut rng, |t| (t.record_create([1; 32], &[1; 32]).unwrap(), t.record_create([2; 32], &[2; 32]).unwrap()));
        for round in 0..4 {
            commit(&mut s, &mut rng, |t| (0..240).filter(|n| n % 4 == round).for_each(|n| write(t, &unit(n), &r)));
            commit(&mut s, &mut rng, |t| GONE.iter().for_each(|n| write(t, &unit(*n), &r)));
            commit(&mut s, &mut rng, |t| write(t, &unit(IN_SHORT), &short));
        }
        for n in GONE {
            assert!(recoverable(&mut s, &dev, &[n; 24]), "{what} of {n}: found while held");
            commit(&mut s, &mut rng, |t| forget(t, &unit(n)));
            assert!(!recoverable(&mut s, &dev, &[n; 24]), "{what} of {n}");
        }
        if what != "events" {
            commit(&mut s, &mut rng, |t| assert!(t.record_remove(&short).unwrap()));
            assert!(!recoverable(&mut s, &dev, &[IN_SHORT; 24]), "{what}, the record gone");
        }
    }
}
