//! How a removal reaches a far thing (notes/write-path.md §2, How a removal reaches a far thing): by the log
//! of the actor it was removed from, which every node holding a thing that actor has a role on follows
//! (spec/sync-judgement.md §2 Logs).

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

/// An actor X's account mints and holds.
fn actor(w: &mut World) -> Tid {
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

/// Node `i` grants node `j`'s account `role` on `t`, and tells it.
fn give(w: &mut World, i: usize, t: Tid, j: usize, role: Role) {
    let h = w.node(j).account.unwrap();
    w.told(i, t, h, &grant(role)).unwrap();
}

fn read(w: &mut World, i: usize, t: Tid) -> Option<Value> {
    w.engine(i).get(&t, &ak()).unwrap()
}

/// X mints actor A, granting K's account write and Eve's read on it. Alice mints T and grants
/// Carol sync on it, and write to A or, `deep`, to actor O that A writes (X's). K
/// and Eve hold A (and O), K, Eve and Carol hold T. X never holds T, Alice never A, and Eve has T through A alone.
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
    let a = actor(&mut w);
    let o = deep.then(|| {
        let o = actor(&mut w);
        w.write(X, |e| e.grant(&o, a, &grant(Role::Write))).unwrap();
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
    w.grants(ALICE, t, g, &grant(Role::Write)).unwrap();
    give(&mut w, ALICE, t, CAROL, Role::Sync);
    w.run();
    let link = w.locator(ALICE, t).unwrap();
    w.redeem_any(K, &link);
    w.redeem_any(EVE, &link);
    w.run();
    for i in [K, EVE, CAROL] {
        hold(&mut w, i, t);
    }
    (w, a, t)
}

/// A removed key writes on (issues/removed-key-writes-show-far.md): the network splits (X meets only Eve,
/// Alice and Eve only Carol, K nobody); X removes K's account from A, and rotates A (and O); then K, unaware,
/// writes T through A and meets Carol's store alone. Eve reads T through A alone, and holds the removal.
/// Where A is on T's roster, Carol, keeping T in a blind store, follows A's log and takes the removal there from
/// Eve; Alice, who meets only Carol, takes it from her and drops K's write. Where A is only on O's roster, which
/// T's is, nobody signed a role commit of O through A, so O's log names A to none of them: K, behind on O's keys,
/// proves nothing to Carol and is served nothing of T, and its write reaches nobody.
fn removed_key_writes(deep: bool) {
    let (mut w, a, t) = world(deep);
    // K's account removed from A: K loses read, its writes after fall
    w.expect_lost(2);
    w.expect_fallen(2);
    let keep = [(X, EVE), (ALICE, CAROL), (EVE, CAROL)];
    for i in 0..5 {
        for j in i + 1..5 {
            if !keep.contains(&(i, j)) {
                w.partition(i, j);
            }
        }
    }
    let k = w.node(K).account.unwrap();
    let removal = w.write(X, |e| e.lower(&a, &Lowering { actor: k.into(), new: None, retain: None })).unwrap().commits[0];
    w.run();
    let late = w.write(K, |e| {
        let mut m = Mutation::new();
        m.set(t, &ak(), &Value::Str("late".into())).unwrap();
        e.commit(m).unwrap().expect("K writes T")
    });
    w.rejoin(K, CAROL);
    w.run();
    let blobs = w.engine(CAROL).commit_blobs(&removal).unwrap();
    let logged = blobs.iter().any(|b| w.store(CAROL).entry(&osis_blob::Unit::log(a), b).unwrap().is_some());
    assert_eq!(logged, !deep, "deep {deep}: Carol holds the removal in A's log");
    assert_eq!(w.engine(CAROL).follows_log(&a), !deep, "deep {deep}: Carol follows A");
    let held = w.engine(K).commit_blobs(&late).unwrap().iter().any(|b| w.store(CAROL).entry(&osis_blob::Unit::kept(t), b).unwrap().is_some());
    assert!(!deep || !held, "K's write is at Carol's store");
    for i in [EVE, ALICE] {
        assert_eq!(w.engine(i).header(&removal).is_some(), i == EVE || !deep, "deep {deep}: node {i} holds the removal");
        assert_eq!(read(&mut w, i, t), Some(Value::Str("hi".into())), "deep {deep}: node {i} drops K's write");
    }
}

// spec/sync-judgement.md §2 (Logs): A is on T's roster.
#[test]
fn a_removal_from_an_actor_reaches_by_its_log() {
    removed_key_writes(false);
}

// spec/sync-judgement.md §2 (Logs), spec/sync-opens.md §2 Key proof: A is on the roster of O, which is on T's.
#[test]
fn a_removal_from_an_actor_further_up_leaves_the_removed_key_behind() {
    removed_key_writes(true);
}
