#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! Crashes, and one-off failed writes, at every durable write of a node transaction: a local
//! commit that also purges (a shredding transaction: counters, commit record, state, death
//! records, deletion log), then reopen, or (a failed write) go on in place. spec/commits.md §4: a node applies all the parts it may read at once, or none of
//! them; spec/crdt.md §2.3: counters are never reused by anything signed that left the node.

use crate::common;
use common::*;
use osis_base::{Clock, ManualClock, Tid, Value};
use osis_crypto::SeededRng;
use osis_engine::{Config, Engine, Mutation};
use osis_store::{Fault, Faults, MemoryBackend, MemoryRoot};
use std::sync::Arc;

struct Dev {
    faults: Faults,
    backend: MemoryBackend,
    root: MemoryRoot,
    blob_disk: (MemoryBackend, MemoryRoot),
    clock: Arc<ManualClock>,
}

impl Dev {
    fn new() -> Dev {
        let faults = Faults::new();
        let blob_disk = (MemoryBackend::with_faults(faults.clone()), MemoryRoot::with_faults(faults.clone()));
        Dev { backend: MemoryBackend::with_faults(faults.clone()), root: MemoryRoot::with_faults(faults.clone()), blob_disk, faults, clock: Arc::new(ManualClock::new(T0)) }
    }
    fn create(&self) -> Engine {
        let c: Arc<dyn Clock> = self.clock.clone();
        Engine::create(Box::new(self.backend.clone()), Box::new(self.root.clone()), osis_engine::local_peer::blob_area(&self.blob_disk, 0).unwrap(), Config::default(), c, Box::new(SeededRng::from_u64(0))).unwrap()
    }
    fn open(&self) -> osis_engine::Result<Engine> {
        let c: Arc<dyn Clock> = self.clock.clone();
        Engine::open(Box::new(self.backend.clone()), Box::new(self.root.clone()), osis_engine::local_peer::blob_area(&self.blob_disk, 1)?, Config::default(), c, Box::new(SeededRng::from_u64(1)))
    }
    /// A fresh open of a copy of the device as it stands (what a restart would read), leaving
    /// the device alone.
    fn open_copy(&self) -> Engine {
        let c: Arc<dyn Clock> = self.clock.clone();
        let blobs = (self.blob_disk.0.copy(), self.blob_disk.1.copy());
        Engine::open(Box::new(self.backend.copy()), Box::new(self.root.copy()), osis_engine::local_peer::blob_area(&blobs, 2).unwrap(), Config::default(), c, Box::new(SeededRng::from_u64(2))).unwrap()
    }
}

fn set(e: &mut Engine, t: Tid, v: &str) -> osis_base::CommitId {
    let mut m = Mutation::new();
    m.set(t, &REG, &s(v)).unwrap();
    e.commit(m).unwrap().unwrap()
}

/// The state before the transaction under test: a thing with a secret write to purge.
fn setup(dev: &Dev) -> (Engine, Tid, osis_base::CommitId) {
    let mut e = dev.create();
    let mut m = Mutation::new();
    let me = e.tid();
    let t = e.new_thing(&mut m, me);
    m.set(t, &REG, &s("one")).unwrap();
    e.commit(m).unwrap();
    dev.clock.advance(5);
    let secret = set(&mut e, t, "secret");
    dev.clock.advance(5);
    (e, t, secret)
}

fn purge(t: Tid, secret: osis_base::CommitId) -> Mutation {
    let mut m = Mutation::new();
    m.set(t, &REG, &s("public")).unwrap();
    m.purge_commit(secret, t, ak("t:reg.0"));
    m
}

// spec/commits.md §4 (applies in one storage transaction): all or none, §5 (purge), spec/crdt.md §2.3 (counters): a crash at any
// write of a purging commit leaves the node, reopened, at the state before or after it, never
// between; it then commits on, and a commit that did land keeps its counters
#[test]
fn crash_every_write_of_a_purging_commit() {
    let reg = ak("t:reg.0");
    for n in 0.. {
        let dev = Dev::new();
        let (mut e, t, secret) = setup(&dev);
        let before = e.commit_ids().len();
        dev.faults.at(n, Fault::Crash);
        let r = e.commit(purge(t, secret));
        let crashed = dev.faults.crashed();
        // a crash at the releases after the engine's commit leaves the commit done
        assert!(r.is_ok() || crashed, "write {n}");
        drop(e);
        dev.faults.revive();
        // a crash during recovery as well
        dev.faults.at(0, Fault::Crash);
        drop(dev.open());
        dev.faults.revive();
        let mut e = dev.open().unwrap();
        let v = e.get(&t, &reg).unwrap();
        let landed = v == Some(s("public"));
        assert!(landed || v == Some(s("secret")), "torn state after a crash at write {n}: {v:?}");
        assert_eq!(e.body_not_dropped(&secret, &t, &reg), !landed, "write {n}");
        assert_eq!(e.commit_ids().len(), before + usize::from(landed), "write {n}");
        if !crashed {
            assert!(landed);
            assert!(n >= 3, "a shredding commit is at least batch, root, cleanup: {n}");
            return;
        }
        // The node works on; a landed commit's counters are not handed out again.
        dev.clock.advance(5);
        let later = set(&mut e, t, "later");
        let h = e.header(&later).unwrap();
        let ids: Vec<_> = e.commit_ids();
        for id in ids.iter().filter(|c| **c != later) {
            let o = e.header(id).unwrap();
            // counters are per session (spec/crdt.md §2.1): a commit of this open against its own
            if o.signer == h.signer && o.form == h.form {
                for a in &o.aspects {
                    for b in h.aspects.iter().filter(|b| b.tid == a.tid && b.ak == a.ak && b.lo < b.hi && a.lo < a.hi) {
                        assert!(a.lo >= b.hi || b.lo >= a.hi, "counters reused after a crash at write {n}");
                    }
                }
            }
        }
        drop(e);
        let mut e = dev.open().unwrap();
        assert_eq!(e.get(&t, &reg).unwrap(), Some(Value::Str("later".into())));
    }
}

// spec/commits.md §4 (applies in one storage transaction): all or none: one failed write (`Fault::Fail`: the device stays up) at any
// write of a purging commit fails it or lands it, as its answer says; the node reads as a fresh
// open of its store would (`check_index`, and reads against a restart's), and its next write
// works with no restart
#[test]
fn a_failed_write_at_any_write_of_a_purging_commit_needs_no_restart() {
    let reg = ak("t:reg.0");
    for n in 0.. {
        let dev = Dev::new();
        let (mut e, t, secret) = setup(&dev);
        let before = e.commit_ids().len();
        dev.faults.at(n, Fault::Fail);
        let r = e.commit(purge(t, secret));
        if dev.faults.writes() <= n {
            assert!(r.is_ok());
            assert!(n >= 3, "a shredding commit is at least batch, root, cleanup: {n}");
            return;
        }
        let landed = r.is_ok();
        assert_eq!(e.get(&t, &reg).unwrap(), Some(s(if landed { "public" } else { "secret" })), "write {n}: as answered");
        assert_eq!(e.commit_ids().len(), before + usize::from(landed), "write {n}");
        e.check_index();
        let mut fresh = dev.open_copy();
        let ids = |e: &Engine| {
            let mut v = e.commit_ids();
            v.sort();
            v
        };
        assert_eq!(ids(&e), ids(&fresh), "write {n}: commits as a restart reads them");
        assert_eq!(e.get(&t, &reg).unwrap(), fresh.get(&t, &reg).unwrap(), "write {n}");
        assert_eq!(e.body_not_dropped(&secret, &t, &reg), fresh.body_not_dropped(&secret, &t, &reg), "write {n}");
        dev.clock.advance(5);
        set(&mut e, t, "later");
        assert_eq!(e.get(&t, &reg).unwrap(), Some(s("later")), "write {n}: the next write works");
        drop(e);
        assert_eq!(dev.open().unwrap().get(&t, &reg).unwrap(), Some(s("later")), "write {n}: and is durable");
    }
}

// spec/commits.md §4 (applies in one storage transaction): all or none, notes/local-store.md Failed writes: a failed sync
// (`Fault::Unsynced`: the device stays up) at any write of a purging commit leaves its outcome
// unknown; with no restart the node reads as a fresh open of its store would and its next write
// works, and every write answered `Ok` survives a later power cut
#[test]
fn a_failed_sync_at_any_write_of_a_purging_commit_needs_no_restart() {
    let reg = ak("t:reg.0");
    for n in 0.. {
        let dev = Dev::new();
        let (mut e, t, secret) = setup(&dev);
        dev.faults.at(n, Fault::Unsynced);
        let r = e.commit(purge(t, secret));
        if dev.faults.writes() <= n {
            assert!(r.is_ok());
            assert!(n >= 3, "a shredding commit is at least batch, root, cleanup: {n}");
            return;
        }
        dev.clock.advance(5);
        set(&mut e, t, "later");
        assert_eq!(e.get(&t, &reg).unwrap(), Some(s("later")), "write {n}: the next write works");
        e.check_index();
        let mut fresh = dev.open_copy();
        let ids = |e: &Engine| {
            let mut v = e.commit_ids();
            v.sort();
            v
        };
        assert_eq!(ids(&e), ids(&fresh), "write {n}: commits as a restart reads them");
        assert_eq!(e.body_not_dropped(&secret, &t, &reg), fresh.body_not_dropped(&secret, &t, &reg), "write {n}");
        assert_eq!(fresh.get(&t, &reg).unwrap(), Some(s("later")), "write {n}");
        let landed = !e.body_not_dropped(&secret, &t, &reg);
        assert!(landed || r.is_err(), "write {n}: Ok, yet not landed");
        drop((e, fresh));
        for (b, root) in [(&dev.backend, &dev.root), (&dev.blob_disk.0, &dev.blob_disk.1)] {
            b.power_cut();
            root.power_cut();
        }
        let mut e = dev.open().unwrap();
        assert_eq!(e.get(&t, &reg).unwrap(), Some(s("later")), "write {n}: survives a power cut");
        assert!(r.is_err() || !e.body_not_dropped(&secret, &t, &reg), "write {n}: the purge answered Ok survives a power cut");
    }
}

// spec/crdt.md §2.1 (a new start is a new session; two copies of one store running at once),
// spec/commits.md §4: two live copies of one store (an old phone kept in use, a backup restored
// beside the original) write the same aspect concurrently; neither commit is void and both
// copies read alike once exchanged.
#[test]
fn two_live_copies_of_one_store_converge_spec_crdt_2_1() {
    let dev = Dev::new();
    let mut e = dev.create();
    let mut m = Mutation::new();
    let me = e.tid();
    let t = e.new_thing(&mut m, me);
    m.set(t, &REG, &s("one")).unwrap();
    e.commit(m).unwrap();
    let copy = (dev.backend.copy(), dev.root.copy());
    let blob_copy = (dev.blob_disk.0.copy(), dev.blob_disk.1.copy());
    let c: Arc<dyn Clock> = dev.clock.clone();
    let mut r = Engine::open(Box::new(copy.0), Box::new(copy.1), osis_engine::local_peer::blob_area(&blob_copy, 2).unwrap(), Config::default(), c, Box::new(SeededRng::from_u64(2))).unwrap();
    assert_eq!(r.tid(), e.tid(), "the same node identity");
    let ak = osis_base::Ak::new(osis_schema::RawKey::ak(&REG)).unwrap();
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for i in 0..3 {
        dev.clock.advance(5);
        a.push(set(&mut e, t, &format!("original {i}")));
        dev.clock.advance(5);
        b.push(set(&mut r, t, &format!("copy {i}")));
    }
    let form = |x: &Engine, c: &osis_base::CommitId| x.header(c).unwrap().form;
    assert!(matches!(form(&e, &a[0]), osis_commit::Form::Session(_)) && form(&e, &a[0]) != form(&r, &b[0]), "two sessions");
    for c in &b {
        let p = r.package(c).unwrap().unwrap();
        e.ingest(&p.bytes, p.blobs.clone()).unwrap();
    }
    for c in &a {
        let p = e.package(c).unwrap().unwrap();
        r.ingest(&p.bytes, p.blobs.clone()).unwrap();
    }
    assert!(e.core.ix.void.is_empty() && r.core.ix.void.is_empty(), "void: {:?} {:?}", e.core.ix.void, r.core.ix.void);
    assert_eq!(e.get_typed(&t, &REG).unwrap(), Some(s("copy 2")));
    assert_eq!(e.get_typed(&t, &REG).unwrap(), r.get_typed(&t, &REG).unwrap());
    assert_eq!(e.state(&t, &ak).unwrap(), r.state(&t, &ak).unwrap());
}

// spec/commits.md §4 (applies in one storage transaction): all or none, notes/local-store.md (Ciphertext store): a crash at any write
// of a commit whose value is chunked, between the ciphertext store's commit and the engine's
// included, leaves the node, reopened, at the state before or after it, the value whole; one that
// did not land leaves no blob behind (`Engine::settle_blobs` releases what it held)
#[test]
fn crash_every_write_of_a_chunked_commit() {
    let mut big = vec![0u8; 300 * 1024];
    osis_crypto::RngCore::fill_bytes(&mut SeededRng::from_u64(0), &mut big);
    let blob = ak("t:blob.0");
    for n in 0.. {
        let dev = Dev::new();
        let (mut e, t, _) = setup(&dev);
        let blobs = || dev.blob_disk.0.held_split().2;
        let before = blobs();
        dev.faults.at(n, Fault::Crash);
        let mut m = Mutation::new();
        m.set(t, &BLOB, &Value::Bytes(big.clone())).unwrap();
        let r = e.commit(m);
        let crashed = dev.faults.crashed();
        // a crash at the releases after the engine's commit leaves the commit done
        assert!(r.is_ok() || crashed, "write {n}");
        drop(e);
        dev.faults.revive();
        let mut e = dev.open().unwrap();
        let v = e.get(&t, &blob).unwrap();
        let landed = v.is_some();
        assert!(landed || r.is_err(), "write {n}: a commit answered done is there");
        if let Some(Value::Link(l)) = v {
            assert_eq!(e.read_large(&t, &l).unwrap(), Value::Bytes(big.clone()), "write {n}");
        } else {
            assert_eq!(v, None, "write {n}");
            assert_eq!(blobs(), before, "write {n}: a commit that did not land leaves no blob");
        }
        if !crashed {
            assert!(landed && blobs() > 0);
            return;
        }
    }
}

// notes/local-store.md (Ciphertext store, add before, remove after): a crash at any write of a
// transaction that holds one blob and releases another leaves, reopened, either both as before
// or both changed, never a held blob gone or bytes the engine no longer holds
#[test]
fn crash_every_write_of_a_hold_and_release() {
    let blob = |n: u8| {
        let b = vec![n; 512];
        (osis_blob::blob_id(&b), b)
    };
    let ((a, ab), (c, cb)) = (blob(1), blob(2));
    for n in 0.. {
        let dev = Dev::new();
        let (mut e, _, _) = setup(&dev);
        e.put_blobs(vec![(a, ab.clone())]).unwrap();
        dev.faults.at(n, Fault::Crash);
        let r = e.run(|tx| {
            tx.blobs.release(&a, false)?;
            tx.blobs.hold(&c, cb.clone(), false).map(drop)
        });
        let crashed = dev.faults.crashed();
        assert!(r.is_ok() || crashed, "write {n}");
        drop(e);
        dev.faults.revive();
        let mut e = dev.open().unwrap();
        let (held_a, held_c) = (e.has_blob(&a), e.has_blob(&c));
        let bytes = |e: &mut Engine, id| e.run(|tx| tx.blobs.get(&id)).unwrap();
        assert_ne!(held_a, held_c, "write {n}: before or after");
        assert!(held_c || r.is_err(), "write {n}: a transaction answered done is there");
        assert_eq!(bytes(&mut e, a).is_some(), held_a, "write {n}: blob a");
        assert_eq!(bytes(&mut e, c).is_some(), held_c, "write {n}: blob c");
        if !crashed {
            return;
        }
    }
}

// notes/node-closure.md (a rollback past the settle resets the follower), spec/sync-set.md §2:
// a write removing D -> X fails at its store commit, after the node closure settled it (X and
// Y, X -> Y, dropped and their grants no longer followed). The rollback holds them again, and Y
// becoming independent then enters Y's sync unit at X's strong: the node closure equals one walked
// afresh.
#[test]
#[ignore = "step 3 piece 1 (notes/dependence-proposal.md Build order): make_independent and units_holding gone"]
fn a_write_failing_past_the_closures_settle_leaves_it_followed() {
    use osis_crdt::{Op, PathOp};
    use osis_schema::core_types as ct;
    let dev = Dev::new();
    let mut e = dev.create();
    let d = osis_engine::local_peer::make_account(&mut e).unwrap().thing;
    let holds = |from: Tid, to: Tid, on: bool| {
        let mut m = Mutation::new();
        let v = Value::Strong(to);
        m.op(from, &ct::HOLDS, PathOp { path: vec![], op: if on { Op::Add(v) } else { Op::Remove(v) } }).unwrap();
        m
    };
    let mut m = Mutation::new();
    let rec = e.thing_record(d, None);
    let x = m.create(rec.clone());
    let y = m.create(rec);
    m.op(d, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(x)) }).unwrap();
    m.op(x, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(y)) }).unwrap();
    e.commit(m).unwrap();
    dev.faults.at(0, Fault::Fail);
    assert!(e.commit(holds(d, x, false)).is_err());
    dev.faults.revive();
    assert!(e.closure_holds(&x) && e.closure_holds(&y));
    e.check_closure();
}
