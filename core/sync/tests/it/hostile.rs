//! What a hostile party gets of an honest node (spec/sync-opens.md, Properties). It plays by the same engine, told
//! what it lies about.

use crate::harness::{World, actor_of, grant, hold, make};
use osis_base::{Ak, Role, Tid, Value};
use osis_engine::Mutation;
use osis_engine::flows::Lowering;

// spec/sync-store.md §4 Judged: a store takes a stamp only by keys current there. Bob (node 1), behind M's actor, writes T
// as that while Dan (node 3), who keeps T in a blind store, is away; Carol (node 2), a reader, takes it from him alone,
// with his stamp. Alice (node 0) has it from him too, revokes him from M, tells Dan and leaves. Carol, meeting nobody
// else, passes Bob's write on to Dan as it came, with the succession: Dan refuses the stamp, though the write stands. (A
// writer holding the write, as Alice was, would stamp it again for Dan.)
#[test]
fn a_store_refuses_the_stamp_of_one_revoked() {
    let mut w = World::new(0);
    w.cap = crate::harness::RULE_CAP * 5;
    w.expect_lost(1);
    for _ in 0..4 {
        w.add_node();
    }
    w.run();
    let [m, t] = [0; 2].map(|_| make(&mut w, 0));
    let f = actor_of(&mut w, 0, m);
    gives(&mut w, 0, m, 1, Role::Write);
    w.grants(0, t, f, &grant(Role::Write)).unwrap();
    gives(&mut w, 0, t, 2, Role::Read);
    gives(&mut w, 0, t, 3, Role::Sync);
    w.run();
    for (i, x) in [(1, m), (1, t), (2, t), (3, t)] {
        hold(&mut w, i, x);
    }
    w.run();
    // Carol finds Bob by what T says of whom to dial, and both find Dan, who writes nothing there, by his profile
    w.write(1, |e| e.publish_dial_on(&[t])).unwrap();
    let l = w.make_link(3, w.node(3).account.unwrap().profile, Role::Read);
    for i in [1, 2] {
        w.redeem(i, &l);
    }
    w.run();
    for (i, j) in [(0, 2), (0, 3), (1, 3), (2, 3)] {
        w.partition(i, j);
    }
    w.run();
    let ak = Ak::new("x:v.0").unwrap();
    let body = w.write(1, |e| {
        let mut b = Mutation::new();
        b.set(t, &ak, &Value::Str("before".into())).unwrap();
        e.commit(b).unwrap().unwrap()
    });
    let by = w.engine(1).signs_on(&t, None).unwrap().by().clone();
    w.run();
    assert!(w.engine(3).may_stamp(&t, &by), "control: Dan takes them before");
    w.partition(1, 2);
    let bob = w.node(1).account.unwrap().actor;
    w.write(0, |e| e.lower(&m, &Lowering { actor: bob, new: None, retain: None })).unwrap();
    // or she would stamp the write for Dan herself
    w.lies(0, &[crate::harness::lies::Lie::Omits(crate::harness::lies::Of::Content)]);
    w.rejoin(0, 3);
    w.advance(60_000);
    assert!(!w.engine(3).may_stamp(&t, &by), "Dan knows the succession");
    w.power_off(0);
    w.rejoin(2, 3);
    w.advance(60_000);
    assert_eq!(w.engine(2).get(&t, &ak).unwrap(), Some(Value::Str("before".into())), "made while he wrote");
    let s = osis_engine::sync::Unit::Kept(t);
    let blobs = w.engine(2).commit_blobs(&body).unwrap();
    assert!(blobs.iter().any(|b| w.store(2).entry(&s, b).unwrap().and_then(|e| e.stamp).is_some_and(|st| *st.by == by)), "Carol shows it with Bob's stamp alone");
    assert!(!blobs.iter().any(|b| w.store(3).entry(&s, b).unwrap().is_some()), "Dan takes no stamp of Bob's");
}

/// `World::told` by node `i` on `t` of node `j`'s account.
pub(super) fn gives(w: &mut World, i: usize, t: Tid, j: usize, role: Role) {
    let a = w.node(j).account.unwrap().actor;
    w.told(i, t, a, &grant(role)).unwrap();
}
