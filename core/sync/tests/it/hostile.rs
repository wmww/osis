//! What a hostile party gets of an honest node (spec/sync-opens.md, Properties). It plays by the same engine, told
//! what it lies about.

use crate::harness::bent::{hold, make};
use crate::harness::{World, grant};
use osis_base::{Ak, Role, Tid, Value};
use osis_engine::Mutation;
use osis_engine::flows::Lowering;

/// Whether a change inside `m`, made and later undone by node `by`, comes to each of `at`.
fn hears(w: &mut World, by: usize, m: Tid, at: &[usize]) -> Vec<bool> {
    let x = make(w, by, true);
    let on = w.write(by, |e| e.grant(&m, x, &grant(Role::Write))).unwrap().commits[0];
    w.run();
    w.write(by, |e| e.lower(&m, &Lowering { actor: x.into(), new: None, retain: None })).unwrap();
    w.run();
    at.iter().map(|i| w.engine(*i).header(&on).is_some()).collect()
}

// spec/sync-store.md §4 Judged: a store takes a stamp only where its path gives write by the roles it holds now. Bob
// (node 1) writes T through M while Dan (node 3), who keeps T in a blind store, is away; Carol (node 2), a reader, takes
// it from him alone, with his stamp. Alice (node 0) has it from him too, removes him from M, tells Dan and leaves.
// Carol, meeting nobody else, passes Bob's write on to Dan as it came, with the removal: Dan refuses the stamp, though
// the write stands. (A writer holding the write, as Alice was, would stamp it again for Dan.)
#[test]
fn a_store_refuses_the_stamp_of_one_removed() {
    let mut w = World::new(0);
    w.cap = crate::harness::RULE_CAP * 5;
    w.expect_lost(1);
    for _ in 0..4 {
        w.add_node();
    }
    w.run();
    let m = make(&mut w, 0, true);
    let t = make(&mut w, 0, false);
    let [bob, carol, dan] = [1, 2, 3].map(|i| w.node(i).account.unwrap());
    w.told(0, m, bob, &grant(Role::Write)).unwrap();
    w.grants(0, t, m, &grant(Role::Write)).unwrap();
    w.told(0, t, carol, &grant(Role::Read)).unwrap();
    w.told(0, t, dan, &grant(Role::Sync)).unwrap();
    w.run();
    for (i, x) in [(1, m), (1, t), (2, t), (3, t)] {
        hold(&mut w, i, x);
    }
    w.run();
    // each meets every other once it holds what they share
    for (i, j) in (0..4).flat_map(|i| (0..4).map(move |j| (i, j))).filter(|(i, j)| i != j) {
        w.discover(i, j);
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
    let by = w.engine(1).signs_as(&t).unwrap().by;
    w.run();
    w.partition(1, 2);
    w.write(0, |e| e.lower(&m, &Lowering { actor: bob.into(), new: None, retain: None })).unwrap();
    // or she would stamp the write for Dan herself
    w.lies(0, &[crate::harness::lies::Lie::Omits(crate::harness::lies::Of::Content)]);
    w.rejoin(0, 3);
    w.advance(60_000);
    assert!(!w.engine(3).stamps(&t, &by), "Dan knows the removal");
    w.power_off(0);
    w.rejoin(2, 3);
    w.advance(60_000);
    assert_eq!(w.engine(2).get(&t, &ak).unwrap(), Some(Value::Str("before".into())), "made while he wrote");
    let s = osis_engine::sync::Unit::kept(t);
    let blobs = w.engine(2).commit_blobs(&body).unwrap();
    assert!(blobs.iter().any(|b| w.store(2).entry(&s, b).unwrap().and_then(|e| e.stamp).is_some_and(|st| st.by == by)), "Carol shows it with Bob's stamp alone");
    assert!(!blobs.iter().any(|b| w.store(3).entry(&s, b).unwrap().is_some()), "Dan takes no stamp of Bob's");
}

/// X (node 0) made M, which A, C and T's admin D are in or grant: nodes 1 (A) and 2 (C) have M; node 3 (D) made T,
/// read by M, and node 4 reads T by a grant of its own. A and C hold T.
fn through_m() -> (World, Tid, Tid) {
    let mut w = World::new(0);
    w.cap = crate::harness::RULE_CAP * 5;
    for _ in 0..5 {
        w.add_node();
    }
    w.run();
    for (i, j) in (0..5).flat_map(|i| (0..5).map(move |j| (i, j))).filter(|(i, j)| i != j) {
        w.discover(i, j);
    }
    w.run();
    let (m, t) = (make(&mut w, 0, true), make(&mut w, 3, false));
    for (i, role) in [(1, Role::Read), (2, Role::Admin)] {
        let to = w.node(i).account.unwrap();
        w.told(0, m, to, &grant(role)).unwrap();
        w.run();
        hold(&mut w, i, m);
        w.run();
    }
    w.grants(3, t, m, &grant(Role::Read)).unwrap();
    let to = w.node(4).account.unwrap();
    w.told(3, t, to, &grant(Role::Read)).unwrap();
    w.run();
    let link = w.locator(3, t).unwrap();
    for i in [1, 2] {
        w.redeem_any(i, &link);
        w.run();
        hold(&mut w, i, t);
        w.run();
    }
    (w, m, t)
}

/// Cuts every pair but those of `keep`.
fn only(w: &mut World, keep: &[(usize, usize)]) {
    for (i, j) in (0..5).flat_map(|i| (i + 1..5).map(move |j| (i, j))).filter(|p| !keep.contains(p)) {
        w.partition(i, j);
    }
}

// spec/sync-judgement.md §2 Permissions units: an actor's goes on from node to node that syncs it, none of which
// holds the actor: 4 meets only 3, which meets only 1, a plain reader of M.
#[test]
fn a_permissions_unit_goes_on_through_who_holds_no_actor() {
    let (mut w, m, _) = through_m();
    only(&mut w, &[(0, 1), (1, 3), (3, 4)]);
    w.run();
    assert_eq!(hears(&mut w, 0, m, &[3, 4]), [true; 2]);
    assert!(!w.engine(3).closure_holds(&m) && w.engine(4).syncs_permissions(&m));
}

/// `World::told` by node `i` on `t` of node `j`'s account.
pub(super) fn gives(w: &mut World, i: usize, t: Tid, j: usize, role: Role) {
    let a = w.node(j).account.unwrap();
    w.told(i, t, a, &grant(role)).unwrap();
}

// spec/sync-judgement.md §2 Permissions units, Reach: X reads M, M reads N and N reads X. 1 writes X and holds neither other; 2 has X by
// M alone. 1 comes to hold the grants of the ring, whichever comes first, and rests.
#[test]
fn a_ring_is_read_by_who_holds_one_of_it() {
    let mut w = World::new(0);
    w.cap = crate::harness::WIDE_CAP;
    for _ in 0..3 {
        w.add_node();
    }
    w.run();
    for (i, j) in (0..3).flat_map(|i| (0..3).map(move |j| (i, j))).filter(|(i, j)| i != j) {
        w.discover(i, j);
    }
    w.run();
    let [x, m, n] = [0; 3].map(|_| make(&mut w, 0, true));
    w.run();
    for (on, to) in [(m, x), (n, m), (x, n)] {
        w.told(0, on, to, &grant(Role::Read)).unwrap();
    }
    gives(&mut w, 0, x, 1, Role::Write);
    gives(&mut w, 0, m, 2, Role::Read);
    w.run();
    hold(&mut w, 2, m);
    w.run();
    hold(&mut w, 2, x);
    hold(&mut w, 1, x);
    w.run();
    for (on, to) in [(m, x), (n, m)] {
        assert!(!w.engine(1).closure_holds(&on));
        assert!(w.engine(1).core.ix.held.actors_of(&on).any(|a| *a == osis_base::Actor::Thing(to)), "{to:?} on {on:?} of {:?}", [x, m, n]);
        assert!(w.engine(1).pending().is_empty());
    }
}
