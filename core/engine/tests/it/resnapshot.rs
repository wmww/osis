//! The re-snapshot a writer owes after a purge (spec/history.md §8 Purge) is written whatever
//! comes between the purge and the write, a stop included.

use osis_engine::Mutation;
use osis_engine::local_peer::LocalPeer;
use osis_base::{Ak, CommitId, PurgeBy, Role, Tid, Value};
use osis_schema::core_types as ct;
use crate::common::{T0, grant};

fn reg() -> Ak {
    Ak::new("x:a.0").unwrap()
}

/// Admin 0 and writer 1 on a thing of 0, 1 holding every commit of 0.
fn world() -> (LocalPeer, Tid) {
    LocalPeer::cached("retention::tests_resnapshot::world", || {
        let mut lp = LocalPeer::fresh(2, T0);
        lp.sync_all().unwrap();
        let (a, w) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid());
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, a);
        lp.peers[0].commit(m).unwrap();
        lp.hold(t);
        lp.peers[0].engine.grant(&t, &w, &grant(Role::Write)).unwrap();
        for pk in &lp.packages_for(0, 1).unwrap() {
            lp.deliver(1, pk).unwrap();
        }
        lp.advance(60_000);
        (lp, t)
    })
}

/// How the secret reaches 1 (`purged`).
#[derive(Clone, Copy, Debug)]
enum Secret {
    /// Before the request.
    First,
    /// After the request, whole: a copy taken before 0 purged it.
    LateBody,
    /// After the request, as 0 holds it then: the header without the purged body.
    LateHeader,
}

/// Admin 0 writes over an older value with a secret on `t`, 1 applying each; 0 purges the secret
/// and 1 applies the request (node-sync, which would write the re-snapshot at once, does not run).
/// Where 1 got the secret's body it reads the older value again, whichever came first
/// (spec/history.md §8 Purge, spec/crdt.md §4.7: a gone write has no effect on the read).
fn purged(lp: &mut LocalPeer, t: Tid, secret: Secret) {
    let send = |lp: &mut LocalPeer, id: CommitId| {
        let pk = lp.peers[0].engine.package(&id).unwrap().unwrap();
        lp.deliver(1, &pk).unwrap();
    };
    let mut c = None;
    let mut early = None;
    let mut old = None;
    for v in ["old", "SECRET"] {
        let mut m = Mutation::new();
        m.purge_by(t, &reg(), PurgeBy::Writer).unwrap();
        m.set(t, &reg(), &Value::Str(v.into())).unwrap();
        let id = lp.peers[0].commit(m).unwrap().unwrap();
        if v == "old" || matches!(secret, Secret::First) {
            send(lp, id);
        } else {
            early = lp.peers[0].engine.package(&id).unwrap();
        }
        c = Some(id);
        lp.advance(1_000);
        if v == "old" {
            // what the secret replaces, as this writer reads it
            old = lp.peers[1].engine.get(&t, &reg()).unwrap();
        }
    }
    let mut m = Mutation::new();
    m.set(t, &ct::PURGE, &lp.peers[0].engine.wall()).unwrap();
    m.purge(lp.peers[0].engine.purge_item(&c.unwrap(), t, reg()).unwrap());
    let p = lp.peers[0].commit(m).unwrap().unwrap();
    send(lp, p);
    match secret {
        Secret::First => {}
        Secret::LateBody => {
            lp.deliver(1, &early.unwrap()).unwrap();
        }
        Secret::LateHeader => send(lp, c.unwrap()),
    }
    if !matches!(secret, Secret::LateHeader) {
        assert_eq!(lp.peers[1].engine.get(&t, &reg()).unwrap(), old, "the purge applied, {secret:?}");
    }
}

/// The snapshots of `(t, reg)` writer 1 wrote.
fn own_snapshots(lp: &LocalPeer, t: Tid) -> usize {
    let e = &lp.peers[1].engine;
    let me = e.tid();
    e.core.held_snapshots(&(t, reg())).filter(|x| e.header(&x.1).is_some_and(|h| h.author == me)).count()
}

// spec/history.md §8 Purge: a writer applying a purge request writes the re-snapshot it owes in
// that transaction, once only, a stop included
#[test]
fn owed_resnapshot_written_once() {
    let (mut lp, t) = world();
    purged(&mut lp, t, Secret::First);
    assert_eq!(own_snapshots(&lp, t), 1, "written with the purge");
    lp.peers[1].restart(1).unwrap();
    lp.peers[1].engine.run(|_| Ok(())).unwrap();
    assert_eq!(own_snapshots(&lp, t), 1, "owed no more");
}

// spec/history.md §8 Purge, spec/commits.md §4 Order independence: a writer owes the re-snapshot whichever of the
// request and the delta it names came first: the request dropped something here either way
#[test]
fn owed_resnapshot_whichever_comes_first() {
    for secret in [Secret::First, Secret::LateBody, Secret::LateHeader] {
        let (mut lp, t) = world();
        purged(&mut lp, t, secret);
        assert_eq!(own_snapshots(&lp, t), 1, "{secret:?}");
    }
}

// spec/history.md §8 Purge, spec/crdt.md §4.7, spec/overview.md Convergence: admin and writer
// read the value the purged secret replaced, whichever of it and the request reached the writer
// first (a writer given only the secret's header reads as one that held and removed it), also
// after exchanging their re-snapshots
#[test]
fn purged_secret_reads_what_it_replaced_whatever_reaches_first() {
    for secret in [Secret::First, Secret::LateBody, Secret::LateHeader] {
        let (mut lp, t) = world();
        purged(&mut lp, t, secret);
        lp.sync(1, 0).unwrap();
        lp.sync(0, 1).unwrap();
        for i in [0, 1] {
            assert_eq!(lp.peers[i].engine.get(&t, &reg()).unwrap(), Some(Value::Str("old".into())), "peer {i}, {secret:?}");
        }
    }
}

// spec/history.md §5 Covered (a cover that loses a copy to a strip carries nothing dropped under
// it), spec/overview.md Convergence: a node that compacted the value a purged write replaced
// (dropped as covered under a snapshot carrying the purged write) asks for it once the purge
// strips its cover, and reads it again from a writer holding it, before any re-snapshot
#[test]
fn a_compacted_node_reads_what_a_purge_brought_back_from_a_holder() {
    let (mut lp, t) = world();
    let mut ids = Vec::new();
    for v in ["old", "SECRET"] {
        let mut m = Mutation::new();
        m.purge_by(t, &reg(), PurgeBy::Writer).unwrap();
        m.set(t, &reg(), &Value::Str(v.into())).unwrap();
        let id = lp.peers[0].commit(m).unwrap().unwrap();
        let pk = lp.peers[0].engine.package(&id).unwrap().unwrap();
        lp.deliver(1, &pk).unwrap();
        ids.push(id);
        lp.advance(1_000);
    }
    let e = &mut lp.peers[0].engine;
    e.snapshot(&t, &reg()).unwrap().unwrap();
    for c in &ids {
        e.drop_body(c, &t, &reg()).unwrap();
    }
    let mut m = Mutation::new();
    m.set(t, &ct::PURGE, &lp.peers[0].engine.wall()).unwrap();
    m.purge(lp.peers[0].engine.purge_item(&ids[1], t, reg()).unwrap());
    let p = lp.peers[0].commit(m).unwrap().unwrap();
    let pk = lp.peers[0].engine.package(&p).unwrap().unwrap();
    lp.deliver(1, &pk).unwrap();
    let old = Some(Value::Str("old".into()));
    assert_eq!(lp.peers[1].engine.get(&t, &reg()).unwrap(), old, "the writer holding the old body reads it");
    assert_eq!(lp.peers[0].engine.get(&t, &reg()).unwrap(), None, "the compacted node does not yet");
    assert_eq!(own_snapshots(&lp, t), 1, "the writer re-snapshots with the purge");
    lp.sync(1, 0).unwrap();
    assert_eq!(lp.peers[0].engine.get(&t, &reg()).unwrap(), old, "fetched back from the writer");
}

// spec/sync-compaction.md §2 (A snapshot turning invalid), spec/validity.md §2.6: writer 1's
// memory snapshot, held valid by admin 0, falls as 0 removes 1 with a frontier listing nothing;
// 0, still holding a valid memory part of the aspect (its own later write), writes a snapshot of
// it in that transaction (`resnapshots::owe` at the flip).
#[test]
fn a_memory_snapshot_falling_is_written_again_by_a_writer() {
    let (mut lp, t) = world();
    let eph = Ak::new("x:e+.0").unwrap();
    let w = lp.peers[1].engine.tid();
    let mut m = Mutation::new();
    m.set(t, &eph, &Value::Str("one".into())).unwrap();
    lp.peers[1].engine.write(m).unwrap();
    lp.advance(10);
    let s = lp.peers[1].engine.snapshot(&t, &eph).unwrap().unwrap();
    for (c, ..) in lp.peers[1].engine.memory_commits() {
        let bl = lp.peers[1].engine.memory_blob(&c).unwrap().unwrap().encode();
        lp.peers[0].engine.ingest_memory(&bl).unwrap();
    }
    lp.advance(10);
    let mut m = Mutation::new();
    m.set(t, &eph, &Value::Str("two".into())).unwrap();
    lp.peers[0].engine.write(m).unwrap();
    let own = |lp: &LocalPeer| {
        let e = &lp.peers[0].engine;
        let me = e.tid();
        e.core.held_snapshots(&(t, eph.clone())).filter(|x| e.header(&x.1).is_some_and(|h| h.author == me && h.ephemeral.is_some())).count()
    };
    assert!(lp.peers[0].engine.core.held_snapshots(&(t, eph.clone())).any(|x| x.1 == s), "1's snapshot held by 0");
    assert_eq!(own(&lp), 0);
    lp.advance(10);
    crate::common::grant_write(&mut lp.peers[0].engine, t, w, None, Some(ct::Frontier::default()));
    assert_eq!(own(&lp), 1, "0 wrote its own snapshot of the aspect");
}

// spec/validity.md §5.2 Own writes: writer 1 takes admin 0's purge request and 0's own
// re-snapshot after it in one batch. The request alone owes 1 a re-snapshot; with 0's taken too
// it owes none, so 1 writes none: nothing partway through the batch.
#[test]
fn a_resnapshot_owed_partway_through_a_batch_is_judged_at_its_end() {
    let (mut lp, t) = world();
    let mut c = None;
    for v in ["old", "SECRET"] {
        let mut m = Mutation::new();
        m.purge_by(t, &reg(), PurgeBy::Writer).unwrap();
        m.set(t, &reg(), &Value::Str(v.into())).unwrap();
        let id = lp.peers[0].commit(m).unwrap().unwrap();
        let pk = lp.peers[0].engine.package(&id).unwrap().unwrap();
        lp.deliver(1, &pk).unwrap();
        c = Some(id);
        lp.advance(1_000);
    }
    let before = lp.peers[0].engine.commit_ids();
    let mut m = Mutation::new();
    m.set(t, &ct::PURGE, &lp.peers[0].engine.wall()).unwrap();
    m.purge(lp.peers[0].engine.purge_item(&c.unwrap(), t, reg()).unwrap());
    let p = lp.peers[0].commit(m).unwrap().unwrap();
    let after: Vec<CommitId> = lp.peers[0].engine.commit_ids().into_iter().filter(|x| !before.contains(x) && *x != p).collect();
    assert!(!after.is_empty(), "0 re-snapshots after its request");
    lp.peers[1].engine.begin_batch();
    for id in std::iter::once(p).chain(after) {
        let pk = lp.peers[0].engine.package(&id).unwrap().unwrap();
        lp.deliver(1, &pk).unwrap();
        assert_eq!(own_snapshots(&lp, t), 0, "nothing written partway through the batch");
    }
    lp.peers[1].engine.end_batch().unwrap();
    assert_eq!(own_snapshots(&lp, t), 0, "0's re-snapshot covers what the request dropped");
}

// spec/history.md §8 Re-snapshot (a fitting snapshot is not held as a leftover): writer 1 holds
// admin 0's snapshot carrying the secret, then 0's purge of it, which leaves that snapshot a
// leftover: 1 still owes and writes its own (`bounds::valid_snapshot_held`).
#[test]
fn a_snapshot_held_as_a_leftover_does_not_end_the_duty() {
    let (mut lp, t) = world();
    let send = |lp: &mut LocalPeer, id: &CommitId| {
        let pk = lp.peers[0].engine.package(id).unwrap().unwrap();
        lp.deliver(1, &pk).unwrap();
    };
    let mut c = None;
    for v in ["old", "SECRET"] {
        let mut m = Mutation::new();
        m.purge_by(t, &reg(), PurgeBy::Writer).unwrap();
        m.set(t, &reg(), &Value::Str(v.into())).unwrap();
        let id = lp.peers[0].commit(m).unwrap().unwrap();
        send(&mut lp, &id);
        c = Some(id);
        lp.advance(1_000);
    }
    let s = lp.peers[0].engine.snapshot(&t, &reg()).unwrap().unwrap();
    send(&mut lp, &s);
    lp.advance(1_000);
    let mut m = Mutation::new();
    m.set(t, &ct::PURGE, &lp.peers[0].engine.wall()).unwrap();
    m.purge(lp.peers[0].engine.purge_item(&c.unwrap(), t, reg()).unwrap());
    let p = lp.peers[0].commit(m).unwrap().unwrap();
    send(&mut lp, &p);
    assert_eq!(own_snapshots(&lp, t), 1, "the leftover fits not: 1 writes its own");
}
