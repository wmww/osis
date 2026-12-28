//! Ephemeral state between whole nodes (spec/sync-compaction.md §2).

use osis_base::{Tid, Time};

/// Node `i` writes ephemeral `k` = `v` on `t`, expiring in a day (a `Put` for "zero", else a
/// set into its entry): its commit.
fn eph_sets(w: &mut crate::harness::World, i: usize, t: Tid, v: &str) -> osis_base::CommitId {
    use osis_base::Value;
    w.advance(10);
    w.write(i, |e| {
        let ak = osis_base::Ak::new("u:e+.0").unwrap();
        let v = Value::Str(v.into());
        let op = if v == Value::Str("zero".into()) { osis_crdt::Op::Put(v) } else { osis_crdt::Op::Set(v) };
        let mut m = osis_engine::Mutation::new();
        m.op(t, &ak, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(Value::Str("k".into()))], op }).unwrap();
        m.expires(t, &ak, Time(e.wall().0 + 86_400_000)).unwrap();
        e.write(m).unwrap().unwrap().id
    })
}

/// What node `i` reads of `t`'s `u:e+.0`.
fn eph_read(w: &mut crate::harness::World, i: usize, t: Tid) -> Option<osis_base::Value> {
    w.engine(i).get(&t, &osis_base::Ak::new("u:e+.0").unwrap()).unwrap()
}

// spec/sync-compaction.md §2 Superseded parts, §1 A snapshot turning invalid (a Pull with
// `ephemeral`): Bob (node 2, a writer) makes ephemeral `k` and sets it to "one"; apart from
// Alice (node 0) he sets it to "two", dropping "one" and forgetting it, while the blind store
// (node 1) keeps both. Alice, not holding "two", lowers him to reader and meets the store,
// which passes the lowering on to Bob on his stream as it stands: "two" is invalid at both,
// and Bob takes "one" again from the store's listing, since his held "two" falling asks his
// streams for their live ephemeral entries again, his tombstones of them lifted.
#[test]
fn a_superseder_falling_asks_again_for_what_it_superseded() {
    use crate::harness::history::{Gives, Grantee, three};
    use crate::harness::{Step, step};
    let (mut w, t, _) = three(Gives::Writes, 1);
    eph_sets(&mut w, 2, t, "zero");
    eph_sets(&mut w, 2, t, "one");
    w.run();
    w.partition(0, 1);
    w.partition(0, 2);
    eph_sets(&mut w, 2, t, "two");
    w.run();
    assert_eq!(w.engine(2).memory_commits().len(), 2, "Bob forgot \"one\"");
    step(&mut w, &Step::Lower(0, 0, Grantee::Node(2), Gives::Reads));
    w.run();
    w.rejoin(0, 1);
    w.run();
    let one = Some(osis_base::Value::Map(osis_base::ValueMap::from_iter([(osis_base::Value::Str("k".into()), osis_base::Value::Str("one".into()))])));
    for i in [0, 2] {
        assert_eq!(eph_read(&mut w, i, t), one, "node {i}");
    }
}
