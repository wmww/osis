//! What covers a replaced body (spec/history.md §5 Covered) and what a node keeps of what it
//! forgot (§12 Forgetting).

use osis_engine::local_peer::LocalPeer;
use osis_engine::Mutation;
use osis_base::{Ak, CommitId, Tid, Value};
use crate::common::{T0, ak};

/// Two peers sharing a thing of peer 0.
fn thing() -> (LocalPeer, Tid) {
    LocalPeer::cached("retention::tests_own::thing", thing_build)
}

fn thing_build() -> (LocalPeer, Tid) {
    let mut lp = LocalPeer::fresh(2, T0);
    lp.sync_all().unwrap();
    let me = lp.peers[0].engine.tid();
    let mut m = Mutation::new();
    let t = lp.peers[0].engine.new_thing(&mut m, me);
    lp.peers[0].commit(m).unwrap();
    // peer 1 reads it: content of a thing outside a node closure waits (spec/commits.md §4)
    lp.share(0, t);
    lp.sync_all().unwrap();
    (lp, t)
}

/// Peer 0's whole replaces of `a`, one a second apart.
fn replaces(lp: &mut LocalPeer, t: Tid, a: &Ak, vs: std::ops::Range<i64>) -> Vec<CommitId> {
    vs.map(|v| {
        lp.advance(1000);
        let mut m = Mutation::new();
        m.set(t, a, &Value::Int(v)).unwrap();
        lp.peers[0].commit(m).unwrap().unwrap()
    })
    .collect()
}

// spec/history.md §5 Covered: only a snapshot covers. Its author's later whole replaces leave a
// replaced body held; a snapshot drops it.
#[test]
fn only_a_snapshot_covers_a_replaced_body() {
    let (mut lp, t) = thing();
    let a = ak("x:a.0");
    let cs = replaces(&mut lp, t, &a, 0..3);
    let e = &mut lp.peers[0].engine;
    assert!(e.covered_drops(&cs[0]).unwrap().is_empty(), "two later replaces drop nothing");
    e.snapshot(&t, &a).unwrap().unwrap();
    assert_eq!(e.covered_drops(&cs[0]).unwrap(), vec![(t, a)]);
}

// spec/sync-compaction.md §1 (trigger), spec/crdt.md §8 `Frontiers`: a purged write its author
// forgot leaves a hole in its session for good. Its later writes are still compacted.
#[test]
fn writes_after_a_purged_and_forgotten_one_are_compacted() {
    let (mut lp, t) = thing();
    let a = ak("x:a.0");
    let cs = replaces(&mut lp, t, &a, 0..2);
    lp.advance(1000);
    let mut m = Mutation::new();
    m.set(t, &osis_schema::core_types::PURGE, &lp.peers[0].engine.wall()).unwrap();
    m.purge_commit(cs[0], t, a.clone());
    let e = &mut lp.peers[0].engine;
    e.commit(m).unwrap();
    assert!(e.forgettable(&cs[0]).unwrap());
    e.forget_commits(&[cs[0]]).unwrap();
    for v in 2..30 {
        replaces(&mut lp, t, &a, v..v + 1);
        let e = &mut lp.peers[0].engine;
        e.compactions().unwrap();
        crate::covered::drop_all_covered(e).unwrap();
        assert!(e.held_bodies(&t, &a) < 6, "write {v}: {} bodies held", e.held_bodies(&t, &a));
    }
}

// spec/history.md §12 Forgetting, §14: what a forgotten durable commit stands for (`ix.forgotten`,
// read by `undo::replaced_kept`) is the same after a restart and after an index rebuild.
#[test]
fn forgotten_survives_restart() {
    let (mut lp, t) = thing();
    let a = ak("x:a.0");
    let c = replaces(&mut lp, t, &a, 0..1)[0];
    replaces(&mut lp, t, &a, 1..3);
    let e = &mut lp.peers[0].engine;
    e.snapshot(&t, &a).unwrap().unwrap();
    e.drop_body(&c, &t, &a).unwrap();
    assert!(e.forgettable(&c).unwrap());
    e.forget_commits(&[c]).unwrap();
    let before = e.core.ix.forgotten.get(&(t, a.clone())).copied();
    assert!(before.is_some());
    lp.peers[0].restart(0).unwrap();
    assert_eq!(lp.peers[0].engine.core.ix.forgotten.get(&(t, a.clone())).copied(), before, "after a restart");
    lp.peers[0].engine.rebuild_index().unwrap();
    assert_eq!(lp.peers[0].engine.core.ix.forgotten.get(&(t, a.clone())).copied(), before, "after a rebuild");
}

// spec/history.md §12 Forgetting: what a node keeps of a forgotten commit goes with its thing, as
// at a node that never held it (no row per destroyed thing).
#[test]
fn forgotten_goes_with_its_thing() {
    let mut lp = LocalPeer::fresh(1, T0);
    let e = &mut lp.peers[0].engine;
    let me = e.tid();
    let mut m = Mutation::new();
    // the creating commit's expiry is its thing's (spec/history.md §11 Destruction)
    let t = e.new_expiring_thing(&mut m, me, Some(osis_base::Time(T0.0 + 100_000)));
    m.set(t, &ak("x:b.0"), &Value::Int(0)).unwrap();
    m.expires_all(osis_base::Time(T0.0 + 100_000));
    e.commit(m).unwrap();
    let a = ak("x:a.0");
    let c = replaces(&mut lp, t, &a, 0..1)[0];
    replaces(&mut lp, t, &a, 1..3);
    let e = &mut lp.peers[0].engine;
    e.snapshot(&t, &a).unwrap().unwrap();
    e.drop_body(&c, &t, &a).unwrap();
    e.forget_commits(&[c]).unwrap();
    assert!(e.local_census().unwrap().contains_key("f/"), "the forgotten row");
    lp.advance(200_000);
    lp.peers[0].tick().unwrap();
    let e = &mut lp.peers[0].engine;
    assert_eq!(e.get(&t, &a).unwrap(), None, "destroyed");
    assert!(!e.core.ix.forgotten.contains_key(&(t, a.clone())));
    assert!(!e.local_census().unwrap().contains_key("f/"), "gone with the thing");
}

// spec/sync-judgement.md §3, spec/sync-compaction.md §1 (carriers): only a blob carries a delta kept or holding a live write: a delta's
// liveness is its own writes', whatever its commit's other deltas hold: C writes x:a and x:b in
// one body; once x:a is replaced, C's x:a delta has no live write while its x:b delta still has.
#[test]
fn delta_live_is_the_deltas_own() {
    let (mut lp, t) = thing();
    let (a, b) = (ak("x:a.0"), ak("x:b.0"));
    lp.advance(1000);
    let mut m = Mutation::new();
    m.set(t, &a, &Value::Int(1)).unwrap();
    m.set(t, &b, &Value::Int(1)).unwrap();
    let c = lp.peers[0].commit(m).unwrap().unwrap();
    let e = &mut lp.peers[0].engine;
    assert!(e.delta_live(&c, &t, &a).unwrap() && e.delta_live(&c, &t, &b).unwrap());
    replaces(&mut lp, t, &a, 2..3);
    let e = &mut lp.peers[0].engine;
    assert!(!e.delta_live(&c, &t, &a).unwrap(), "x:a replaced");
    assert!(e.delta_live(&c, &t, &b).unwrap(), "the x:b write lives");
}
