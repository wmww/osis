//! How a removal reaches a far unit (notes/write-path.md §2, How a removal reaches a far thing):
//! a node syncing the unit that holds the removal logs it there, stamped where it writes the
//! unit, else deposited (spec/sync-judgement.md §2 Logging certificates).

use crate::harness::{RULE_CAP, World, grant};
use osis_base::{Ak, Role, Tid, Value};
use osis_crdt::{Op, PathOp};
use osis_engine::Mutation;
use osis_engine::flows::grants::Lowering;
use osis_schema::core_types as ct;

fn ak() -> Ak {
    Ak::new("x:v.0").unwrap()
}

const X: usize = 0;
const ALICE: usize = 1;
const K: usize = 2;
const EVE: usize = 3;
const CAROL: usize = 4;

/// Node `i`'s account holds `t` by a strong; run.
fn hold(w: &mut World, i: usize, t: Tid) {
    let d = w.node(i).account.unwrap();
    w.write(i, |e| {
        let mut m = Mutation::new();
        m.op(d, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t)) }).unwrap();
        e.commit(m).unwrap();
    });
    w.run();
}

/// A group X's account mints and holds.
fn group(w: &mut World) -> Tid {
    let x = w.node(X).account.unwrap();
    let g = w.write(X, |e| {
        let mut m = Mutation::new();
        let g = e.new_actor_in(&mut m, x);
        m.op(x, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(g)) }).unwrap();
        e.commit(m).unwrap();
        g
    });
    w.run();
    g
}

/// Node `i` grants node `j`'s account `role` on `t`, taking its keys by hand, and tells it.
fn give(w: &mut World, i: usize, t: Tid, j: usize, role: Role) {
    let h = w.node(j).account.unwrap();
    let keys = w.engine(j).holder_keys(&h).unwrap();
    w.write(i, |e| e.take_holder_keys(&h, &keys, None).and_then(|_| e.grant(&t, &h, &grant(role)))).unwrap();
    w.tell(i, t, h);
}

fn read(w: &mut World, i: usize, t: Tid) -> Option<Value> {
    w.engine(i).get(&t, &ak()).unwrap()
}

/// X mints group A, granting K's account write and Eve's read on it. Alice mints T and grants
/// Eve read and Carol sync on it, and write to A or, `deep`, to group O that A writes (X's). K
/// and Eve hold A (and O), K, Eve and Carol hold T. X never holds T, Alice never A.
fn world(deep: bool) -> (World, Tid, Tid) {
    let mut w = World::new(0);
    w.cap = RULE_CAP * 5;
    for _ in 0..5 {
        w.add_node();
    }
    w.run();
    for i in 0..5 {
        for j in 0..5 {
            if i != j {
                w.discover(i, j);
            }
        }
    }
    w.run();
    let a = group(&mut w);
    let o = deep.then(|| {
        let o = group(&mut w);
        w.write(X, |e| e.grant(&o, &a, &grant(Role::Write))).unwrap();
        o
    });
    give(&mut w, X, a, K, Role::Write);
    give(&mut w, X, a, EVE, Role::Read);
    w.run();
    for g in [Some(a), o].into_iter().flatten() {
        hold(&mut w, K, g);
        hold(&mut w, EVE, g);
    }
    let alice = w.node(ALICE).account.unwrap();
    let t = w.write(ALICE, |e| {
        let mut m = Mutation::new();
        let t = e.new_thing(&mut m, alice);
        m.set(t, &ak(), &Value::Str("hi".into())).unwrap();
        m.op(alice, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t)) }).unwrap();
        e.commit(m).unwrap();
        t
    });
    w.run();
    let g = o.unwrap_or(a);
    let keys = w.engine(X).holder_keys(&g).unwrap();
    w.write(ALICE, |e| e.take_holder_keys(&g, &keys, None).and_then(|_| e.grant(&t, &g, &grant(Role::Write)))).unwrap();
    give(&mut w, ALICE, t, EVE, Role::Read);
    give(&mut w, ALICE, t, CAROL, Role::Sync);
    w.run();
    let link = w.locator(ALICE, t).unwrap();
    w.redeem_any(K, &link);
    w.run();
    for i in [K, EVE, CAROL] {
        hold(&mut w, i, t);
    }
    (w, a, t)
}

/// The thief (issues/removed-key-writes-show-far.md): the network splits (X meets only Eve,
/// Alice and Eve only Carol, K nobody); X removes K's account from A; then K, unaware, writes T
/// through A, past the writer's rules (the engine refuses its own write through a group:
/// issues/write-through-group-refused.md), and gives it to Carol's store alone. Eve reads T and
/// holds the removal; she does not write T, so she logs the removal's copy under T's thing unit
/// unstamped. Carol, keeping T unread, holds that unit as a stub and pulls it by the stream
/// (spec/sync-judgement.md §4 Between readers: no Deposit item goes there), logs it unstamped
/// too, and Alice, who meets only Carol, drops K's write.
fn thief(deep: bool) {
    let (mut w, a, t) = world(deep);
    let keep = [(X, EVE), (ALICE, CAROL), (EVE, CAROL)];
    for i in 0..5 {
        for j in i + 1..5 {
            if !keep.contains(&(i, j)) {
                w.partition(i, j);
            }
        }
    }
    let k = w.node(K).account.unwrap();
    let removal = w.write(X, |e| e.lower(&a, &Lowering { holder: k, new: None, retain: None })).unwrap().commits[0];
    w.run();
    w.write(K, |e| {
        let mut m = Mutation::new();
        m.set(t, &ak(), &Value::Str("stolen".into())).unwrap();
        e.commit_hostile(m).unwrap()
    });
    w.rejoin(K, CAROL);
    w.run();
    let blobs = w.engine(CAROL).commit_blobs(&removal).unwrap();
    let logged = blobs.iter().filter_map(|b| w.store(CAROL).entry(&osis_blob::Unit::thing(t), b).unwrap()).any(|e| e.own && e.stamp.is_none());
    assert!(logged, "deep {deep}: Carol logs the removal under T unstamped");
    for i in [EVE, ALICE] {
        assert!(w.engine(i).header(&removal).is_some(), "deep {deep}: node {i} holds the removal");
        assert_eq!(read(&mut w, i, t), Some(Value::Str("hi".into())), "deep {deep}: node {i} drops K's write");
    }
}

// spec/sync-judgement.md §2 (Logging certificates; Public key record: a holder's current key
// commits go under the unit, a removal's grant parts beside its rotation's keys): A, on T's
// roster, is the hop removed, so the removal is A's current key commit, in T's walk's excerpt.
#[test]
fn a_reader_holding_a_removal_of_a_holder_logs_it_in_the_unit() {
    thief(false);
}

// spec/sync-judgement.md §2 (Logging certificates; Evidence of a unit), spec/keys.md §5 (Carried
// lowerings): the hop removed, K's grant on A, is on the write's path but A is not on T's roster:
// the removal reaches T as evidence of K's write and as the lowering O's new keyset carries.
#[test]
#[ignore = "issue: issues/carried-lowering-dropped-at-pass-end.md"]
fn a_reader_holding_a_removal_on_the_path_logs_it_in_the_unit() {
    thief(true);
}
