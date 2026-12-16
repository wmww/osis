//! A store read that fails, once or with every later one, at any read of an operation
//! (`Faults::fail_read`): the operation gives the right answer, or the failure and an unchanged
//! state; given again, it ends where a node no read failed at ends (notes/local-store.md, Failed
//! reads).

use crate::common::*;
use osis_base::{Role, Tid, Value};
use osis_crdt::{Op, PathOp, PathSeg};
use osis_engine::flows::Lowering;
use osis_engine::local_peer::{LocalPeer, Package, Peer};
use osis_engine::{Config, Mutation, Result};
use osis_store::StoreConfig;

/// Nothing of the store kept in memory, so an operation's reads reach the disk.
fn cold() -> Config {
    Config { store: StoreConfig { node_cache: 1, unit_cache_bytes: 0, ..StoreConfig::default() } }
}

/// `v` with each byte string as its length: an operation given again draws its keys and ids anew.
fn shape(v: &Value) -> String {
    let list = |mut xs: Vec<String>| {
        xs.sort();
        xs.join(", ")
    };
    match v {
        Value::Bytes(b) => format!("{} bytes", b.len()),
        Value::Map(m) => format!("{{{}}}", list(m.iter().map(|(k, v)| format!("{}: {}", shape(k), shape(v))).collect())),
        Value::Set(x) => format!("{{{}}}", list(x.iter().map(shape).collect())),
        Value::List(x) => format!("{:?}", x.iter().map(shape).collect::<Vec<_>>()),
        Value::Enum(n, x) => format!("{n}({})", x.as_deref().map_or(String::new(), shape)),
        v => format!("{v:?}"),
    }
}

/// What `p` shows of `things`, with no id an operation given again draws anew.
fn seen(p: &mut Peer, things: &[Tid]) -> String {
    let e = &mut p.engine;
    let mut out = format!("pending {} owed {:?}\n", e.pending().len(), e.timers_due());
    for t in things {
        out += &format!("{t}: {:?}\n", e.roster(t));
        for ak in e.aspects(t).unwrap() {
            let v = match e.get(t, &ak).unwrap() {
                Some(Value::Link(l)) => e.read_large(t, &l).ok(),
                v => v,
            };
            out += &format!("  {} {} bodies {}\n", ak.as_str(), v.as_ref().map_or(String::new(), shape), e.held_bodies(t, &ak));
        }
        out += &format!("  refs {:?}\n", e.references_to(t).unwrap().iter().map(|r| (r.source, r.ak.clone(), r.kind, r.count)).collect::<Vec<_>>());
    }
    out
}

struct Sweep {
    lp: LocalPeer,
    things: Vec<Tid>,
    /// At most this many of an operation's reads of each disk are failed, evenly spread.
    most: u64,
    failed: usize,
}

impl Sweep {
    /// `op` at peer `at`, with each read of each of its two disks failing in turn, then as it is.
    fn op(&mut self, name: &str, at: usize, op: impl Fn(&mut Peer) -> Result<()>) {
        self.lp.advance(1000);
        let here = &mut self.lp.peers[at];
        here.restart_with(0, cold()).unwrap();
        let before = here.engine.index_digest();
        for disk in 0..2 {
            let faults = |p: &Peer| [&p.backend, &p.blob_disk.0][disk].faults().clone();
            let mut p = here.copy().unwrap();
            faults(&p).fail_read(0, false);
            op(&mut p).unwrap();
            let reads = faults(&p).fail_read(0, false);
            p.tick().unwrap();
            let want = seen(&mut p, &self.things);
            let step = reads / self.most + 1;
            // a copy's end checks its index against its store
            for (i, n) in (step.div_ceil(2)..=reads).step_by(step as usize).enumerate() {
                let stays = i % 2 == 1;
                let what = format!("{name}, disk {disk}, read {n} of {reads}{}", if stays { " and all after" } else { "" });
                let mut p = here.copy().unwrap();
                let f = faults(&p);
                f.fail_read(n, stays);
                let r = op(&mut p);
                f.fail_read(0, false);
                let closed = p.engine.closed();
                if closed {
                    p.restart_with(n, cold()).unwrap();
                }
                if let Err(e) = r {
                    self.failed += 1;
                    assert!(matches!(e, osis_engine::Error::Store(_)), "{what}: {e:?}");
                    // an open that fails leaves the node as it was before it, opened by another
                    if !closed && p.restarts == here.restarts {
                        assert_eq!(p.engine.index_digest().first_diff(&before), None, "{what}: a failed operation left a change");
                    }
                    op(&mut p).unwrap_or_else(|e| panic!("{what}, again: {e}"));
                }
                p.tick().unwrap();
                let got = seen(&mut p, &self.things);
                let differ = got.lines().zip(want.lines()).find(|(a, b)| a != b);
                assert!(got == want, "{what}: got and want {differ:#?}");
            }
        }
        op(here).unwrap_or_else(|e| panic!("{name}: {e}"));
    }

    fn take(&mut self, name: &str, at: usize, pk: &Package) {
        self.op(name, at, |p| p.engine.ingest(&pk.bytes, pk.blobs.clone()).map(drop));
    }

    fn package(&mut self, at: usize, id: &osis_base::CommitId) -> Package {
        self.lp.peers[at].engine.package(id).unwrap().unwrap()
    }
}

/// `n` entries of the paged map.
fn fill(m: &mut Mutation, t: Tid, from: usize, n: usize) {
    for i in from..from + n {
        m.op(t, &BIG, PathOp { path: vec![PathSeg::Key(s(&format!("key {i:04}")))], op: Op::Put(s(&format!("{i} {}", "x".repeat(60)))) }).unwrap();
    }
}

fn sweep(most: u64) {
    let mut lp = net(4, 0);
    let t = new_thing(&mut lp, 0);
    let x = new_thing(&mut lp, 0);
    let who: Vec<Tid> = lp.peers.iter().map(|p| p.engine.tid()).collect();
    for (i, role) in [(1, Role::Admin), (2, Role::Write)] {
        lp.peers[0].engine.grant(&t, &who[i], &grant(role)).unwrap();
        lp.peers[0].engine.grant(&x, &who[i], &grant(Role::Read)).unwrap();
    }
    let mut m = Mutation::new();
    fill(&mut m, t, 0, 100);
    lp.peers[0].commit(m).unwrap();
    lp.advance(1000);
    let secret = put(&mut lp, 0, t, &KEPT, &s("secret"));
    lp.sync_all().unwrap();
    let mut w = Sweep { lp, things: vec![t, x], most, failed: 0 };

    w.op("a write of a paged state", 0, |p| {
        let mut m = Mutation::new();
        fill(&mut m, t, 50, 3);
        m.set(t, &REFS, &Value::Set([Value::Strong(x)].into_iter().collect()))?;
        p.commit(m).map(drop)
    });
    w.op("a chunked value naming a thing", 0, |p| {
        let mut m = Mutation::new();
        let v = Value::Map((0..3000).map(|i| (s(&format!("entry {i}")), s(&format!("{:x}", i * 7919)))).chain([(s("to"), Value::Weak(x))]).collect());
        m.set(t, &ak("x:large.0"), &v)?;
        p.commit(m).map(drop)
    });
    w.op("a purge", 0, |p| {
        let mut m = Mutation::new();
        m.set(t, &KEPT, &s("public"))?;
        m.purge_commit(secret, t, ak("t:kept.0"));
        p.commit(m).map(drop)
    });
    w.op("a snapshot", 0, |p| p.engine.snapshot(&t, &ak("t:big.0")).map(drop));
    w.op("a grant", 0, |p| p.engine.grant(&t, &who[3], &grant(Role::Write)).map(drop));

    // everything peer 0 wrote, received in reverse: most wait for what they rest on
    let mut pks = w.lp.packages_for(0, 1).unwrap();
    pks.reverse();
    assert!(pks.len() >= 5, "{}", pks.len());
    for (i, pk) in pks.iter().enumerate() {
        w.take(&format!("arrival {i}"), 1, pk);
    }
    w.lp.sync_all().unwrap();

    // a write by one removed since, its witness owing an addendum
    let mut m = Mutation::new();
    fill(&mut m, t, 100, 2);
    let late = w.lp.peers[2].commit(m).unwrap().unwrap();
    let late = w.package(2, &late);
    w.take("a write", 1, &late);
    w.op("a removal", 0, |p| p.engine.lower(&t, &Lowering { holder: who[2], new: None, retain: None }).map(drop));
    for (i, pk) in w.lp.packages_for(0, 1).unwrap().iter().enumerate() {
        w.take(&format!("the removal's commit {i}"), 1, pk);
    }
    w.op("an open", 1, |p| p.restart_with(0, cold()));
    w.lp.advance(2 * 86_400_000);
    w.op("what the clock turned", 1, Peer::tick);
    assert!(w.failed > 10, "{} reads failed an operation", w.failed);
}

// spec/commits.md §4 (applies in one storage transaction).
#[test]
fn a_failed_read_is_never_an_answer() {
    sweep(2);
}

#[test]
#[ignore = "property"]
fn a_failed_read_at_every_read_plain() {
    sweep(osis_base::testenv::large_n(150));
}
