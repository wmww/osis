//! A purge of a commit this node holds no header of (spec/history.md §8 Purge, Without the
//! header): judged by the facts the snapshots carrying its writes state (spec/crdt.md §8), so it
//! takes every copy at a node that holds only a snapshot and the request.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::local_peer::LocalPeer;
use crate::Mutation;
use osis_base::{Ak, CommitId, PurgeBy, Role, Tid, Value};
use osis_commit::PurgeItem;
use osis_schema::core_types as ct;

const T0: osis_base::Time = osis_base::Time(1_700_000_000_000);

fn reg() -> Ak {
    Ak::new("x:a.0").unwrap()
}

/// Admin 0, writer 1 and reader 2 on a thing of 0.
fn world() -> (LocalPeer, Tid) {
    LocalPeer::cached("retention::tests_carried::world", || {
        let (mut lp, t) = super::tests::admin_writer_reader(None);
        lp.sync_all().unwrap();
        lp.advance(60_000);
        (lp, t)
    })
}

/// Writer 1 writes `v1` then `SECRET` purgeable by `by` and compacts the register; admin 0
/// gets them all, reader 2 nothing. The commit of `SECRET` and the snapshot.
fn written(lp: &mut LocalPeer, t: Tid, by: PurgeBy) -> (CommitId, CommitId) {
    let mut c = None;
    for v in ["v1", "SECRET"] {
        let mut m = Mutation::new();
        m.purge_by(t, &reg(), by).unwrap();
        m.set(t, &reg(), &Value::Str(v.into())).unwrap();
        c = lp.peers[1].commit(m).unwrap();
        lp.advance(1_000);
    }
    let s = lp.peers[1].engine.snapshot(&t, &reg()).unwrap().unwrap();
    lp.advance(1_000);
    lp.sync(1, 0).unwrap();
    (c.unwrap(), s)
}

/// Peer `i`'s snapshots state `fact` of the commit stamped `k` from here on.
fn lie(i: usize, lp: &mut LocalPeer, k: (osis_base::Ts, osis_crdt::Source), fact: osis_crdt::Fact) {
    lp.peers[i].engine.core.faults.lie_facts = Some([(k, fact)].into());
}

/// Writer 3 signs a lasting snapshot of `ak` holding what `change` makes of its state.
fn forge(lp: &mut LocalPeer, t: Tid, ak: &Ak, change: &dyn Fn(&mut osis_crdt::Fragment)) -> CommitId {
    let e = &mut lp.peers[3].engine;
    let (at, node) = (osis_base::Ts::make(e.wall(), 0).unwrap(), e.tid());
    e.run(|tx| {
        let mut st = tx.state(&t, ak)?.cloned().unwrap();
        change(&mut st);
        super::snapshot::build_snapshot(tx, t, ak.clone(), st.into(), at, node, Default::default(), Default::default(), None, false)
    })
    .unwrap()
}

/// Peer `by`'s request carrying `item` (past its own refusal: receivers judge it).
fn request(lp: &mut LocalPeer, by: usize, t: Tid, item: PurgeItem) -> CommitId {
    request_as(lp, by, None, t, item)
}

/// `request`, acting as thing `x`.
fn request_as(lp: &mut LocalPeer, by: usize, x: Option<Tid>, t: Tid, item: PurgeItem) -> CommitId {
    let mut m = Mutation::new();
    if let Some(x) = x {
        m.act_as(x);
    }
    m.set(t, &ct::PURGE, &lp.peers[by].engine.wall()).unwrap();
    m.purge(item);
    let p = lp.peers[by].engine.commit_hostile(m).unwrap().unwrap();
    lp.advance(1_000);
    p
}

// spec/history.md §8 Purge (Without the header), spec/crdt.md §4.7 Gone writes, §8 Facts: a node that
// never received the purged commit, holding only a snapshot carrying it and the request, in
// either order, removes its copy: an admin's request or its
// author's under `author_or_admin`. Its author's under `admin` takes nothing, there as where the
// header is held: the snapshot states the class.
#[test]
fn snapshot_and_request_alone_take_the_copy() {
    let cases = [(0, PurgeBy::Admin, true), (1, PurgeBy::AuthorOrAdmin, true), (1, PurgeBy::Admin, false)];
    for (by, class, takes) in cases {
            for request_first in [false, true] {
                let what = format!("purger {by}, {class:?}, request first {request_first}");
                let (mut lp, t) = world();
                let (c, s) = written(&mut lp, t, class);
                let item = lp.peers[0].engine.purge_item(&c, t, reg()).unwrap();
                let p = request(&mut lp, by, t, item);
                let (sp, pp) = (lp.peers[1].engine.package(&s).unwrap().unwrap(), lp.peers[by].engine.package(&p).unwrap().unwrap());
                let order = if request_first { [&pp, &sp] } else { [&sp, &pp] };
                for pk in order {
                    lp.deliver(2, pk).unwrap();
                }
                let e = &mut lp.peers[2].engine;
                assert!(!e.commit_ids().contains(&c), "{what}: the commit never reached the reader");
                let read = e.get(&t, &reg()).unwrap();
                assert_eq!(read == Some(Value::Str("SECRET".into())), !takes, "{what}: reads {read:?}");
                // where the header is held the request judges alike
                lp.deliver(0, &pp).unwrap();
                let e = &mut lp.peers[0].engine;
                assert_eq!(e.get(&t, &reg()).unwrap() == Some(Value::Str("SECRET".into())), !takes, "{what}: at the admin");
            }
    }
}

/// Admin 0, writers 1 and 3 and reader 2 on a thing of 0.
fn four() -> (LocalPeer, Tid) {
    LocalPeer::cached("retention::tests_carried::four", || {
        let mut lp = LocalPeer::fresh(4, T0);
        lp.sync_all().unwrap();
        let me = |lp: &LocalPeer, i: usize| lp.peers[i].engine.tid();
        let mut m = Mutation::new();
        let a = me(&lp, 0);
        let t = lp.peers[0].engine.new_thing(&mut m, a);
        lp.peers[0].commit(m).unwrap();
        lp.hold(t);
        let grant = |role| ct::Grant { role, until: None, may_grant: false, retain: false, floor: None };
        for (i, role) in [(1, Role::Write), (2, Role::Read), (3, Role::Write)] {
            let who = me(&lp, i);
            lp.peers[0].engine.grant(&t, &who, &grant(role)).unwrap();
        }
        lp.sync_all().unwrap();
        lp.advance(60_000);
        (lp, t)
    })
}

// spec/history.md §5 Covered, spec/crdt.md §8 Facts: a snapshot stating wider facts for a carried
// commit than an earlier snapshot does never covers it, so a writer's lie cannot drop the honest
// statement and widen a purge where the header is not held. Writer 3 states `writer` for
// writer 1's `admin` write and purges it by stamp: the reader, holding both snapshots and the
// request but never the commit, still reads it.
#[test]
fn a_wider_fact_never_covers() {
    let (mut lp, t) = four();
    let (c, s1) = written(&mut lp, t, PurgeBy::Admin);
    lp.sync(1, 3).unwrap();
    let item = lp.peers[1].engine.purge_item(&c, t, reg()).unwrap();
    let PurgeItem::Commit { ts, src, .. } = item.clone() else { unreachable!() };
    let author = lp.peers[1].engine.tid();
    lie(3, &mut lp, (ts, src), osis_crdt::Fact::new(PurgeBy::Writer, author, false));
    let s2 = lp.peers[3].engine.snapshot(&t, &reg()).unwrap().unwrap();
    lp.advance(1_000);
    let p = request(&mut lp, 3, t, item);
    for (from, id) in [(1, s1), (3, s2), (3, p)] {
        let pk = lp.peers[from].engine.package(&id).unwrap().unwrap();
        lp.deliver(2, &pk).unwrap();
    }
    let e = &mut lp.peers[2].engine;
    assert!(!e.commit_ids().contains(&c));
    assert_eq!(e.run(|tx| super::snapshot::covered_join(tx, &s2, &s1, &t, &reg())).unwrap(), Some(false), "the wider statement covers the honest one");
    assert_eq!(e.get(&t, &reg()).unwrap(), Some(Value::Str("SECRET".into())), "the liar's purge took another's admin-class write");
}

/// Writer 3's snapshot of the thing's aspect, false of the commit stamped so.
type Lie<'a> = dyn Fn(&mut LocalPeer, Tid, &Ak, (osis_base::Ts, osis_crdt::Source)) -> CommitId + 'a;

/// Writer 1 sets `d`, for an hour where `expires`, and writer 3 `k`, purged on replace, on one map;
/// writer 3 makes a snapshot of both by `lie` (given the stamp of `d`), and writer 1 replaces `k`.
/// Writer 1 ends holding one snapshot, its own, and reads both.
fn a_forged_snapshot_is_covered(expires: bool, lie: &Lie<'_>) {
    let (mut lp, t) = four();
    let ak = Ak::new("x:m.0").unwrap();
    let set = |lp: &mut LocalPeer, i: usize, k: &str, v: i64, gone: bool| {
        let mut m = Mutation::new();
        m.op(t, &ak, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(Value::Str(k.into()))], op: osis_crdt::Op::Set(Value::Int(v)) }).unwrap();
        m.purge_on_replace(t, &ak, gone).unwrap();
        if expires && k == "d" {
            m.expires(t, &ak, osis_base::Time(lp.peers[i].engine.wall().0 + 3_600_000)).unwrap();
        }
        let c = lp.peers[i].commit(m).unwrap().unwrap();
        lp.advance(1_000);
        c
    };
    let d = set(&mut lp, 1, "d", 1, false);
    lp.sync(1, 3).unwrap();
    set(&mut lp, 3, "k", 1, true);
    let PurgeItem::Commit { ts, src, .. } = lp.peers[3].engine.purge_item(&d, t, ak.clone()).unwrap() else { unreachable!() };
    let s = lie(&mut lp, t, &ak, (ts, src));
    lp.advance(1_000);
    lp.sync(3, 1).unwrap();
    assert!(lp.peers[1].engine.commit_ids().contains(&s), "writer 1 holds the forged snapshot");
    set(&mut lp, 1, "k", 2, false);
    let e = &mut lp.peers[1].engine;
    assert!(!e.body_not_dropped(&s, &t, &ak), "the replaced `k` left with the snapshot carrying it");
    assert_eq!(own_snapshots(&lp, 1, t, &ak), 1, "one cover");
    let Some(Value::Map(m)) = lp.peers[1].engine.get(&t, &ak).unwrap() else { panic!() };
    assert_eq!(m.len(), 2);
}

// spec/history.md §5 Covered, spec/crdt.md §8 Facts: a snapshot states each carried write as every
// held statement of it joined, so a writer's own cover covers another's snapshot whatever that
// one states falsely. Fails (the transaction never ends) with a fact taken from the header alone.
#[test]
fn a_false_fact_never_stops_a_cover() {
    for fact in [osis_crdt::Fact { on_replace: true, ..osis_crdt::Fact::ADMIN }, osis_crdt::Fact::new(PurgeBy::Writer, Tid::from_bytes([0; 15]), false), osis_crdt::Fact::new(PurgeBy::AuthorOrAdmin, Tid::from_bytes([9; 15]), false)] {
        a_forged_snapshot_is_covered(false, &|lp, t, ak, k| {
            lie(3, lp, k, fact);
            lp.peers[3].engine.snapshot(&t, ak).unwrap().unwrap()
        });
    }
}

// spec/history.md §5 Covered: a cover must hold each live write as the body does, so a writer's own
// cover, holding one copy of a write, never covers another's snapshot holding a false one: the
// transaction never ends.
#[test]
#[ignore = "issues/false-copies-loop-covers.md"]
fn repro_a_false_copy_stops_every_cover() {
    for v in [0, 9] {
        a_forged_snapshot_is_covered(false, &|lp, t, ak, (ts, src)| {
            forge(lp, t, ak, &|st| {
                let dots: Vec<_> = st.writes().into_iter().filter(|(d, at)| d.src == src && *at == Some(ts)).map(|x| x.0).collect();
                let lo = dots.iter().map(|d| d.ctr).min().unwrap();
                st.remove_writes(&|d| dots.contains(d));
                let empty = osis_crdt::Fragment::default();
                let mut b = osis_crdt::DeltaBuilder::new(&empty, osis_crdt::Writer::new(ts, src.clone(), lo));
                b.apply(&osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(Value::Str("d".into()))], op: osis_crdt::Op::Set(Value::Int(v)) }, &osis_crdt::AnyView).unwrap();
                st.join(b.finish().unwrap().0);
            })
        });
    }
}

// spec/history.md §5 Covered, spec/crdt.md §8 Values: a lasting snapshot carries no write that
// ends, so a writer's own cover lacks one another's lasting snapshot falsely carries, and never
// covers that snapshot: the transaction never ends.
#[test]
#[ignore = "issues/false-copies-loop-covers.md"]
fn repro_a_false_lasting_copy_stops_every_cover() {
    a_forged_snapshot_is_covered(true, &|lp, t, ak, _| forge(lp, t, ak, &|_| {}));
}

/// At peer `i`: every body a held valid snapshot of `ak` covers is dropped, then every
/// forgettable commit forgotten (what node-sync's compaction does).
fn compact_forget(lp: &mut LocalPeer, i: usize, t: Tid, ak: &Ak) {
    compact_maybe_forget(lp, i, t, ak, true)
}

/// `compact_forget`, forgetting only with `forget`.
fn compact_maybe_forget(lp: &mut LocalPeer, i: usize, t: Tid, ak: &Ak, forget: bool) {
    let e = &mut lp.peers[i].engine;
    for c in e.commit_ids() {
        // refused (nothing changes) unless a held valid snapshot covers it
        if e.header(&c).is_some_and(|h| h.aspects.iter().any(|a| a.tid == t && a.ak == *ak)) {
            let _ = e.drop_body(&c, &t, ak);
        }
    }
    if !forget {
        return;
    }
    let due: Vec<_> = e.commit_ids().into_iter().filter(|c| e.forgettable(c).unwrap()).collect();
    e.forget_commits(&due).unwrap();
}

/// Admin `by`'s request purging commit `c` on `(t, ak)` by ID, through the writer's own check.
fn purge_by_id(lp: &mut LocalPeer, by: usize, t: Tid, ak: &Ak, c: CommitId) -> crate::error::Result<Option<CommitId>> {
    let mut m = Mutation::new();
    m.set(t, &ct::PURGE, &lp.peers[by].engine.wall()).unwrap();
    m.purge_commit(c, t, ak.clone());
    let r = lp.peers[by].commit(m);
    lp.advance(1_000);
    r
}

fn names_on(lp: &LocalPeer, i: usize, t: Tid, ak: &Ak) -> usize {
    lp.peers[i].engine.core.ix.forgotten_names.get(&(t, ak.clone())).map_or(0, |m| m.len())
}

// spec/history.md §12 Forgetting, Purge: a purge by ID of a write its node forgot under a cover
// (header and ID gone) still reaches its value at every node: the purger (after a restart too),
// the writer, and a late joiner holding only the snapshot and the request. Only that write: the
// other aspect, written and forgotten alike, reads on.
#[test]
fn purge_by_id_reaches_a_forgotten_write() {
    let other = Ak::new("x:b.0").unwrap();
    for restart in [false, true] {
        let (mut lp, t) = world();
        let (c, s) = written(&mut lp, t, PurgeBy::Admin);
        let mut m = Mutation::new();
        m.set(t, &other, &Value::Str("KEEP".into())).unwrap();
        lp.peers[1].commit(m).unwrap();
        lp.advance(1_000);
        let so = lp.peers[1].engine.snapshot(&t, &other).unwrap().unwrap();
        lp.advance(1_000);
        lp.sync(1, 0).unwrap();
        // forgotten at the writer, then received again from the admin: its header decides again
        compact_forget(&mut lp, 1, t, &reg());
        assert_eq!(names_on(&lp, 1, t, &reg()), 1, "named at the writer");
        lp.sync(0, 1).unwrap();
        assert!(lp.peers[1].engine.commit_ids().contains(&c), "received again");
        assert_eq!(names_on(&lp, 1, t, &reg()), 0, "held again: no name");
        for i in [0, 1] {
            compact_forget(&mut lp, i, t, &reg());
            compact_forget(&mut lp, i, t, &other);
            assert!(!lp.peers[i].engine.commit_ids().contains(&c), "forgotten at {i}");
            assert_eq!(names_on(&lp, i, t, &reg()), 1, "named at {i}");
        }
        if restart {
            lp.peers[0].restart(7).unwrap();
        }
        // the writer holds no right over an admin-class write: refused by its name, as by its header
        assert!(matches!(purge_by_id(&mut lp, 1, t, &reg(), c), Err(crate::Error::Permission { .. })), "restart {restart}: the writer's purge");
        let p = purge_by_id(&mut lp, 0, t, &reg(), c).unwrap().unwrap();
        // the late joiner: the snapshots and the request, never the commit
        for (from, id) in [(1, s), (1, so), (0, p)] {
            let pk = lp.peers[from].engine.package(&id).unwrap().unwrap();
            lp.deliver(2, &pk).unwrap();
        }
        lp.sync(0, 1).unwrap();
        for i in 0..3 {
            let e = &mut lp.peers[i].engine;
            assert_ne!(e.get(&t, &reg()).unwrap(), Some(Value::Str("SECRET".into())), "restart {restart}: read at {i}");
            assert_eq!(e.get(&t, &other).unwrap(), Some(Value::Str("KEEP".into())), "restart {restart}: the other write at {i}");
        }
        assert!(lp.peers[2].engine.purge_item(&c, t, reg()).is_none(), "the late joiner never held the header: no name");
    }
}

// spec/history.md §12 Forgetting, spec/crdt.md §5.5: a removal from a set leaves a tombstone, a
// reset carrying no value, so no purge can act on it and its commit keeps no name; the adding
// commit keeps one while its other element lives, and none once that is removed too.
#[test]
fn a_set_removal_keeps_no_name() {
    let (mut lp, t) = world();
    let set = Ak::new("x:s.0").unwrap();
    let op = |m: &mut Mutation, v: i64, add: bool| {
        let v = Value::Int(v);
        let op = if add { osis_crdt::Op::Add(v) } else { osis_crdt::Op::Remove(v) };
        m.op(t, &set, osis_crdt::PathOp { path: vec![], op }).unwrap();
    };
    let mut m = Mutation::new();
    op(&mut m, 1, true);
    op(&mut m, 2, true);
    lp.peers[1].commit(m).unwrap();
    lp.advance(1_000);
    for (v, left) in [(1, 1), (2, 0)] {
        let mut m = Mutation::new();
        op(&mut m, v, false);
        lp.peers[1].commit(m).unwrap();
        lp.advance(1_000);
        lp.peers[1].engine.snapshot(&t, &set).unwrap().unwrap();
        lp.advance(1_000);
        compact_forget(&mut lp, 1, t, &set);
        assert_eq!(names_on(&lp, 1, t, &set), left, "{v} removed");
        let rows = lp.peers[1].engine.local_census().unwrap().get("fn/").map_or(0, |x| x.0);
        assert_eq!(rows, left, "{v} removed: rows");
    }
}

// spec/history.md §12 Forgetting, notes/growth.md: a name lives while a held snapshot carries a
// write of it: overwritten and compacted again it goes, so a register overwritten n times holds
// at most one name, in the index and in the store, the same after a restart.
#[test]
fn a_dead_write_keeps_no_name() {
    let (mut lp, t) = world();
    for n in 0..12 {
        let mut m = Mutation::new();
        m.set(t, &reg(), &Value::Int(n)).unwrap();
        lp.peers[1].commit(m).unwrap();
        lp.advance(1_000);
        lp.peers[1].engine.snapshot(&t, &reg()).unwrap().unwrap();
        lp.advance(1_000);
        compact_forget(&mut lp, 1, t, &reg());
        assert!(names_on(&lp, 1, t, &reg()) <= 1, "write {n}: {} names", names_on(&lp, 1, t, &reg()));
        let rows = lp.peers[1].engine.local_census().unwrap().get("fn/").map_or(0, |x| x.0);
        assert!(rows <= 1, "write {n}: {rows} rows");
    }
    assert_eq!(names_on(&lp, 1, t, &reg()), 1, "the live write's");
    lp.peers[1].restart(3).unwrap();
    assert_eq!(names_on(&lp, 1, t, &reg()), 1, "after a restart");
    // overwritten again: the old snapshot leaving alone (nothing forgotten in its transaction)
    // takes the name with it, before the new write is forgotten
    let old = lp.peers[1].engine.core.held_snapshots(&(t, reg())).next().unwrap().1;
    let mut m = Mutation::new();
    m.set(t, &reg(), &Value::Int(99)).unwrap();
    let last = lp.peers[1].commit(m).unwrap().unwrap();
    lp.advance(1_000);
    lp.peers[1].engine.snapshot(&t, &reg()).unwrap().unwrap();
    lp.advance(1_000);
    lp.peers[1].engine.drop_body(&old, &t, &reg()).unwrap();
    assert_eq!(names_on(&lp, 1, t, &reg()), 0, "the dead write's name");
    compact_forget(&mut lp, 1, t, &reg());
    assert!(!lp.peers[1].engine.commit_ids().contains(&last));
    assert_eq!(names_on(&lp, 1, t, &reg()), 1, "only the live write's");
}

/// The snapshots of `(t, ak)` node `i` wrote, held or not (a re-snapshot owed is written at the
/// end of the transaction owing it, `retention::resnapshots`).
fn own_snapshots(lp: &LocalPeer, i: usize, t: Tid, ak: &Ak) -> usize {
    let e = &lp.peers[i].engine;
    let me = e.tid();
    e.commit_ids().iter().filter_map(|c| e.header(c)).filter(|h| h.author == me && h.kind.is_compaction() && h.aspects.iter().any(|a| a.tid == t && a.ak == *ak)).count()
}

// spec/history.md §8 Purge (the re-snapshot duty): a purge by ID of a write dead in the state,
// a copy of it carried by an older snapshot, changes no read, so no writer owes a snapshot:
// judged by its header, or through its name once its node forgot it.
#[test]
fn purging_a_dead_carried_write_owes_no_snapshot() {
    for forget in [false, true] {
        let (mut lp, t) = world();
        let (c, _) = written(&mut lp, t, PurgeBy::Admin);
        lp.sync_all().unwrap();
        for i in 0..3 {
            compact_maybe_forget(&mut lp, i, t, &reg(), forget);
        }
        assert_eq!(names_on(&lp, 0, t, &reg()), usize::from(forget), "forget {forget}: named");
        let mut m = Mutation::new();
        m.set(t, &reg(), &Value::Str("v2".into())).unwrap();
        lp.peers[1].commit(m).unwrap();
        lp.advance(1_000);
        lp.sync_all().unwrap();
        let before: Vec<usize> = (0..2).map(|i| own_snapshots(&lp, i, t, &reg())).collect();
        purge_by_id(&mut lp, 0, t, &reg(), c).unwrap().unwrap();
        lp.sync_all().unwrap();
        for (i, n) in before.into_iter().enumerate() {
            assert_eq!(own_snapshots(&lp, i, t, &reg()), n, "forget {forget}: node {i} wrote a snapshot");
            assert_eq!(lp.peers[i].engine.get(&t, &reg()).unwrap(), Some(Value::Str("v2".into())), "forget {forget}: node {i}");
        }
    }
}

// spec/history.md §8 Purge (the re-snapshot duty, whichever came first): a write arriving
// after the request naming it, dead in the state on arrival, owes no snapshot, as where it
// arrived first (`purging_a_dead_carried_write_owes_no_snapshot`).
#[test]
fn a_dead_write_arriving_after_its_purge_owes_no_snapshot() {
    let (mut lp, t) = four();
    let mut ids = Vec::new();
    for v in 1..3 {
        let mut m = Mutation::new();
        m.set(t, &reg(), &Value::Int(v)).unwrap();
        ids.push(lp.peers[1].commit(m).unwrap().unwrap());
        lp.advance(1_000);
    }
    lp.sync(1, 0).unwrap();
    let p = purge_by_id(&mut lp, 0, t, &reg(), ids[0]).unwrap().unwrap();
    for (from, id) in [(1, ids[1]), (0, p), (1, ids[0])] {
        let pk = lp.peers[from].engine.package(&id).unwrap().unwrap();
        lp.deliver(3, &pk).unwrap();
    }
    assert!(lp.peers[3].engine.commit_ids().contains(&ids[0]), "the purged write arrived");
    assert_eq!(own_snapshots(&lp, 3, t, &reg()), 0, "the late dead write owes a snapshot");
    assert_eq!(lp.peers[3].engine.get(&t, &reg()).unwrap(), Some(Value::Int(2)));
}

// spec/history.md §8 Purge: a purge that expires reaches only deltas expiring no later, so one
// naming a write that never expires is refused, never written to drop less than it says: by its
// name as by its header.
#[test]
fn an_expiring_purge_of_a_forgotten_write_is_refused() {
    for forget in [false, true] {
        let (mut lp, t) = world();
        let (c, _) = written(&mut lp, t, PurgeBy::Admin);
        if forget {
            compact_forget(&mut lp, 0, t, &reg());
            assert!(!lp.peers[0].engine.commit_ids().contains(&c));
        }
        let mut m = Mutation::new();
        let other = Ak::new("x:b.0").unwrap();
        m.set(t, &other, &Value::Int(1)).unwrap();
        m.expires(t, &other, osis_base::Time(T0.0 + 3_600_000)).unwrap();
        m.purge_commit(c, t, reg());
        let r = lp.peers[0].commit(m);
        assert!(matches!(r, Err(crate::Error::Clash(_))), "forget {forget}: {r:?}");
    }
}

/// `world` with admin 0's thing X, which writer 1 writes and which holds write on the thing:
/// writer 1 writes `SECRET` acting as X, purgeable by its author or an admin (X its purge author,
/// writer 1 its author); admin 0 gets it and writes a snapshot of the register. X, the commit and
/// admin 0's snapshot.
fn written_as_x(lp: &mut LocalPeer, t: Tid) -> (Tid, CommitId, CommitId) {
    let mut m = Mutation::new();
    let me = lp.peers[0].engine.tid();
    let x = lp.peers[0].engine.new_thing(&mut m, me);
    lp.peers[0].commit(m).unwrap();
    lp.peers[0].engine.set_actor(&x, true).unwrap();
    lp.hold(x);
    let grant = ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None };
    let w = lp.peers[1].engine.tid();
    lp.peers[0].engine.grant(&x, &w, &grant).unwrap();
    lp.peers[0].engine.grant(&t, &x, &grant).unwrap();
    lp.sync_all().unwrap();
    lp.advance(1_000);
    let mut m = Mutation::new();
    m.purge_by(t, &reg(), PurgeBy::AuthorOrAdmin).unwrap();
    m.set(t, &reg(), &Value::Str("SECRET".into())).unwrap();
    m.act_as(x);
    let c = lp.peers[1].commit(m).unwrap().unwrap();
    assert_eq!(lp.peers[1].engine.header(&c).unwrap().purge_author(), x, "X is the commit's purge author");
    lp.advance(1_000);
    lp.sync(1, 0).unwrap();
    let s = lp.peers[0].engine.snapshot(&t, &reg()).unwrap().unwrap();
    lp.advance(1_000);
    (x, c, s)
}

/// Whether reader 2, given packages `ids` (by peer) and writer 1's request purging `c`, made as
/// itself or as thing `x`, and never `c`, reads `SECRET`.
fn reads_after(lp: &mut LocalPeer, t: Tid, c: CommitId, ids: &[(usize, CommitId)], x: Option<Tid>) -> bool {
    let item = lp.peers[1].engine.purge_item(&c, t, reg()).unwrap();
    let p = request_as(lp, 1, x, t, item);
    for (from, id) in ids.iter().chain([&(1, p)]) {
        let pk = lp.peers[*from].engine.package(id).unwrap().unwrap();
        lp.deliver(2, &pk).unwrap();
    }
    let e = &mut lp.peers[2].engine;
    assert!(!e.commit_ids().contains(&c), "the commit never reached the reader");
    e.get(&t, &reg()).unwrap() == Some(Value::Str("SECRET".into()))
}

// spec/crdt.md §8 (Facts: its purge author where that is not its author),
// spec/history.md §8 (Without the header): admin 0's snapshot states, for writer 1's write made as X, the
// purge author its own commit named: X, neither writer 1 (its author) nor admin 0 (the
// snapshot's). Reader 2, holding the snapshot and never the commit, has the copy taken by a
// request of writer 1 as X and kept against one as itself. Fails with a fact naming the
// snapshot's author or the carried commit's.
#[test]
fn a_snapshot_states_each_carried_writes_own_purge_author() {
    for as_x in [true, false] {
        let (mut lp, t) = world();
        let (x, c, s) = written_as_x(&mut lp, t);
        assert_eq!(!reads_after(&mut lp, t, c, &[(0, s)], as_x.then_some(x)), as_x, "as X {as_x}");
    }
}

// spec/history.md §8 (Without the header: judged by what the held snapshots state joined),
// issues/forged-copy-undetected.md (a snapshot's word for a carried write is never compared with
// the original): admin 0's snapshot
// misnames writer 1's write made as X, stating its author, writer 1, as its purge author. Reader 2 holding that
// snapshot alone has the copy taken by a request of writer 1 as itself, as by any snapshot's word;
// holding writer 1's honest snapshot too, the two
// disagree and the request takes nothing.
#[test]
fn a_misnamed_purge_author_misleads_only_a_node_holding_no_honest_snapshot() {
    for honest_too in [false, true] {
        let (mut lp, t) = world();
        let me = lp.peers[1].engine.tid();
        let (_, c, _) = written_as_x(&mut lp, t);
        let honest = lp.peers[1].engine.snapshot(&t, &reg()).unwrap().unwrap();
        let item = lp.peers[0].engine.purge_item(&c, t, reg()).unwrap();
        let PurgeItem::Commit { ts, src, .. } = item else { unreachable!() };
        lie(0, &mut lp, (ts, src), osis_crdt::Fact::new(PurgeBy::AuthorOrAdmin, me, false));
        lp.advance(1_000);
        let lie = lp.peers[0].engine.snapshot(&t, &reg()).unwrap().unwrap();
        lp.advance(1_000);
        let mut held = vec![(0, lie)];
        if honest_too {
            held.push((1, honest));
        }
        assert_eq!(reads_after(&mut lp, t, c, &held, None), honest_too, "honest snapshot held too {honest_too}");
    }
}

// spec/history.md §8 (Without the header), spec/history.md §2 (author: the purge author with
// write on the thing), issues/forged-copy-undetected.md: a writer's snapshot misnaming the purge
// author of an ADMIN's write as the writer itself lets the writer's own request take
// that write at a node holding the snapshot and the request alone: a writer erases a write only
// admins may purge (`author_or_admin`, the admin its author), there. Admin 0, holding the header,
// still reads it; reader 2 reads it again once the commit reaches it (the header decides), so
// the loss lasts only while no honest carrying body reaches it: the lie never covers the
// original (its facts disagree with the header, spec/history.md §5 Covered), so honest holders
// keep logging it. Today's behaviour, the owner's question (the issue).
#[test]
fn a_writers_misnamed_fact_lets_it_erase_an_admins_write_at_a_snapshot_only_node() {
    let (mut lp, t) = world();
    let mut m = Mutation::new();
    m.purge_by(t, &reg(), PurgeBy::AuthorOrAdmin).unwrap();
    m.set(t, &reg(), &Value::Str("SECRET".into())).unwrap();
    let c = lp.peers[0].commit(m).unwrap().unwrap();
    lp.advance(1_000);
    lp.sync(0, 1).unwrap();
    let forger = lp.peers[1].engine.tid();
    let item = lp.peers[1].engine.purge_item(&c, t, reg()).unwrap();
    let PurgeItem::Commit { ts, src, .. } = item.clone() else { unreachable!() };
    lie(1, &mut lp, (ts, src), osis_crdt::Fact::new(PurgeBy::AuthorOrAdmin, forger, false));
    let lie = lp.peers[1].engine.snapshot(&t, &reg()).unwrap().unwrap();
    lp.advance(1_000);
    let p = request(&mut lp, 1, t, item);
    let secret = |lp: &mut LocalPeer, i: usize| lp.peers[i].engine.get(&t, &reg()).unwrap() == Some(Value::Str("SECRET".into()));
    for id in [lie, p] {
        let pk = lp.peers[1].engine.package(&id).unwrap().unwrap();
        lp.deliver(2, &pk).unwrap();
        lp.deliver(0, &pk).unwrap();
    }
    assert!(!lp.peers[2].engine.commit_ids().contains(&c), "the commit never reached the reader");
    assert!(!secret(&mut lp, 2), "the writer's request took the admin's write at the reader");
    assert!(secret(&mut lp, 0), "the admin, holding the header, still reads it");
    let pk = lp.peers[0].engine.package(&c).unwrap().unwrap();
    lp.deliver(2, &pk).unwrap();
    assert!(secret(&mut lp, 2), "the header decides once it arrives");
}

// spec/history.md §5 Covered, spec/crdt.md §8 Values, Frontiers: admin 1, lowered to
// write by 0 in a commit 1 has not seen, purges its own `SECRET` (purge-by `admin`) and compacts
// the register without it, its frontier counting `SECRET` applied. A reader given the request,
// the snapshot and the writes before the lowering drops `SECRET` for the request; the lowering
// takes the request's right, so `SECRET` counts as never received, and the snapshot, whose
// tables reach it without carrying it, does not cover it: given again it reads `SECRET`, as the
// admin that had the lowering first does.
#[test]
fn a_fallen_purge_brings_back_a_write_its_snapshot_left_out() {
    let (mut lp, t) = world();
    let w = lp.peers[1].engine.tid();
    let g = |role| ct::Grant { role, until: None, may_grant: false, retain: false, floor: None };
    lp.peers[0].engine.grant(&t, &w, &g(Role::Admin)).unwrap();
    lp.sync_all().unwrap();
    lp.advance(1_000);
    let lower = lp.peers[0].engine.lower(&t, &crate::flows::Lowering { holder: w, new: Some(g(Role::Write)), retain: None }).unwrap().commits;
    lp.advance(1_000);
    let mut made = Vec::new();
    for v in ["v1", "SECRET"] {
        let mut m = Mutation::new();
        m.set(t, &reg(), &Value::Str(v.into())).unwrap();
        made.push(lp.peers[1].commit(m).unwrap().unwrap());
        lp.advance(1_000);
    }
    // its body as made: the purge drops it at its writer
    let secret = lp.peers[1].engine.package(&made[1]).unwrap().unwrap();
    let item = lp.peers[1].engine.purge_item(&made[1], t, reg()).unwrap();
    let mut m = Mutation::new();
    m.set(t, &ct::PURGE, &lp.peers[1].engine.wall()).unwrap();
    m.purge(item);
    made.push(lp.peers[1].commit(m).unwrap().unwrap());
    lp.advance(1_000);
    made.push(lp.peers[1].engine.snapshot(&t, &reg()).unwrap().unwrap());
    for c in made.iter().rev().chain(&lower) {
        let pk = if *c == made[1] { secret.clone() } else { lp.peers[if lower.contains(c) { 0 } else { 1 }].engine.package(c).unwrap().unwrap() };
        lp.deliver(2, &pk).unwrap();
        lp.deliver(0, &pk).unwrap();
    }
    let e = &mut lp.peers[2].engine;
    // node-sync's drops: whatever covers it
    for c in e.commit_ids() {
        for (tid, ak) in e.covered_drops(&c).unwrap() {
            e.drop_body(&c, &tid, &ak).unwrap();
        }
    }
    lp.deliver(2, &secret).unwrap();
    for i in [0, 2] {
        assert_eq!(lp.peers[i].engine.get(&t, &reg()).unwrap(), Some(Value::Str("SECRET".into())), "peer {i}");
    }
}

// spec/validity.md §2.6 Copies, spec/history.md §1 (live writes): a snapshot holding only the
// tombstone of a removed entry, keyed by its dot, carries no copy of the commit that created it:
// a list naming the snapshot does not name that commit.
#[test]
fn a_tombstone_carries_no_copy_of_its_creator() {
    let (mut lp, t) = world();
    let ak = Ak::new("x:m.0").unwrap();
    let map = |v: Option<i64>| Value::Map(osis_base::ValueMap::from_iter(v.map(|v| (Value::Str("k".into()), Value::Int(v)))));
    let mut ids = Vec::new();
    for v in [Some(1), None] {
        let mut m = Mutation::new();
        m.set(t, &ak, &map(v)).unwrap();
        ids.push(lp.peers[1].commit(m).unwrap().unwrap());
        lp.advance(1_000);
    }
    let s = lp.peers[1].engine.snapshot(&t, &ak).unwrap().unwrap();
    let carried = crate::retention::snapshot::carried(&lp.peers[1].engine.core, &s, &t, &ak);
    assert_eq!(carried, vec![ids[1]], "the remover's commit alone");
}
