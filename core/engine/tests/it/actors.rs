//! Actors with a thing behind them (spec/actors.md): what those outside see of one, and what those behind it may do and keep as its
//! keys are replaced. Nodes 0 and 1 are behind the account A, whose actor is F; node 2 is outside and shares T with F.

use crate::common::world::World;
use crate::common::*;
use osis_base::{Role, Tid, Value};

use Role::*;

/// A with nodes 0 and 1 as admins and actor F, and T, minted by node 2, which F writes.
fn account() -> World {
    let mut w = World::new(3);
    w.make(0, "A", "#0", &[1]);
    w.grants(0, "A", "#1", Admin);
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(2, "T", "#2", &[0, 1]);
    w.grants(2, "T", "F", Write);
    w.tell();
    w
}

/// What an outsider must not find: those behind F, by tid and by key.
fn behind(w: &World) -> Vec<(&'static str, Vec<u8>)> {
    let tid = |t: Tid| t.as_bytes().to_vec();
    let key = |i: usize| w.nodes[i].engine.identity().key().id().0.to_vec();
    vec![("A", tid(w.is("A"))), ("#0", tid(w.is("#0"))), ("#1", tid(w.is("#1"))), ("key of #0", key(0)), ("key of #1", key(1))]
}

#[test]
fn both_behind_an_actor_write_as_it() {
    let mut w = account();
    for i in [0, 1] {
        assert_eq!(w.role(i, "T"), Some(Write), "node {i}");
        let c = w.writes(i, "T", &format!("by {i}")).unwrap();
        assert_eq!(w.nodes[i].engine.header(&c).unwrap().author(), w.is("F"));
        w.tell();
        for j in 0..3 {
            assert_eq!(w.reads(j, "T"), Some(format!("by {i}")), "node {j}");
        }
    }
}

#[test]
fn an_outsider_sees_an_actor_and_nobody_behind_it() {
    let mut w = account();
    w.writes(0, "T", "one").unwrap();
    w.writes(1, "T", "two").unwrap();
    w.tell();
    w.revokes(0, "A", "#1").unwrap();
    w.tell();
    w.writes(0, "T", "three").unwrap();
    w.tell();
    assert_eq!(w.reads(2, "T"), Some("three".into()));
    let names = behind(&w);
    assert!(w.found(2, &names).is_empty(), "{:?}", w.found(2, &names));
    // it reads what the node holds: the actor it does see, and one that leaks
    let seen = [("F", w.is("F").as_bytes().to_vec()), ("text", b"three".to_vec())];
    assert_eq!(w.found(2, &seen).len(), 2);
    let leak = Value::Weak(w.is("#0"));
    let mut m = osis_engine::Mutation::new();
    m.op(w.is("T"), &ak("x:leak.0"), osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Set(leak) }).unwrap();
    w.nodes[0].engine.commit(m).unwrap();
    w.tell();
    assert_eq!(w.found(2, &names).into_iter().collect::<Vec<_>>(), ["#0"]);
}

#[test]
fn a_node_revoked_from_an_account_acts_as_it_no_more() {
    let mut w = account();
    w.writes(1, "T", "in time").unwrap();
    w.tell();
    w.away.insert(1);
    w.revokes(0, "A", "#1").unwrap();
    w.tell();
    w.writes(0, "T", "after").unwrap();
    w.tell();
    // what it had made before stays, what it makes after counts for nobody
    let late = w.writes(1, "T", "too late").unwrap();
    w.away.clear();
    w.tell();
    for i in [0, 2] {
        assert_eq!(w.reads(i, "T"), Some("after".into()), "node {i}");
        assert!(w.nodes[i].engine.header(&late).is_none(), "node {i} takes no commit by a replaced key");
    }
    assert_eq!(w.role(1, "T"), None);
    assert_ne!(w.reads(1, "T"), Some("after".into()), "it opens nothing written after");
    assert!(w.writes(1, "T", "again").is_err());
}

#[test]
fn what_was_had_in_time_stays() {
    let mut w = account();
    w.writes(1, "T", "in time").unwrap();
    w.tell();
    w.revokes(0, "A", "#1").unwrap();
    w.tell();
    for i in [0, 2] {
        assert_eq!(w.reads(i, "T"), Some("in time".into()), "node {i}");
    }
}

#[test]
fn two_revokes_made_apart_settle() {
    let mut w = World::new(5);
    w.make(0, "A", "#0", &[1, 3, 4]);
    for n in ["#1", "#3", "#4"] {
        w.grants(0, "A", n, Admin);
    }
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(2, "T", "#2", &[0, 1, 3, 4]);
    w.grants(2, "T", "F", Write);
    w.tell();
    w.revokes(0, "A", "#3").unwrap();
    w.revokes(1, "A", "#4").unwrap();
    w.away = [3, 4].into();
    w.tell();
    for (i, v) in [(0, "by 0"), (1, "by 1")] {
        w.writes(i, "T", v).unwrap();
        w.tell();
        assert_eq!((w.reads(0, "T"), w.reads(1, "T"), w.reads(2, "T")), (Some(v.into()), Some(v.into()), Some(v.into())));
    }
    assert!(w.nodes.iter().take(3).all(|p| p.engine.forks_held().is_empty()));
}

#[test]
fn a_node_back_after_several_successions_keeps_its_writes() {
    let mut w = World::new(5);
    w.make(0, "A", "#0", &[1, 3, 4]);
    for n in ["#1", "#3", "#4"] {
        w.grants(0, "A", n, Admin);
    }
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(2, "T", "#2", &[0, 1]);
    w.grants(2, "T", "F", Write);
    w.tell();
    w.away = [1].into();
    let c = w.writes(1, "T", "made away").unwrap();
    for n in ["#3", "#4"] {
        w.revokes(0, "A", n).unwrap();
        w.tell();
    }
    w.away = [3, 4].into();
    w.tell();
    for i in 0..3 {
        assert_eq!(w.reads(i, "T"), Some("made away".into()), "node {i}");
        assert!(w.nodes[i].engine.header(&c).is_some(), "node {i}");
    }
    w.writes(1, "T", "and on").unwrap();
    w.tell();
    assert_eq!(w.reads(2, "T"), Some("and on".into()));
}
