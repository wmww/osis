//! What sync reads of actors through the facade (`osis_engine::sync`): whom a node shows a peer, what the two have in
//! common, whose stamps and deletes a store takes, who wrote behind an actor.

use crate::common::world::World;
use osis_base::{ActorId, Role};
use osis_engine::sync::{Unit, role_in};
use std::collections::BTreeSet;

/// An account `A` of nodes 0 and 1 with actor `F`, its thing `t` granted to node 2, and `d`, a diary it keeps to itself.
fn world() -> World {
    let mut w = World::new(3);
    w.make(0, "A", "#0", &[1]);
    w.grants(0, "A", "#1", Role::Write);
    w.actor(0, "F", "A");
    w.make(0, "t", "F", &[1, 2]);
    w.make(0, "d", "F", &[1]);
    w.grants(0, "t", "#2", Role::Write);
    w.tell();
    w
}

fn set(w: &World, who: &[&str]) -> BTreeSet<ActorId> {
    who.iter().map(|n| w.who(n)).collect()
}

fn side(r: &osis_engine::sync::Roles) -> BTreeSet<ActorId> {
    r.keys().map(|b| *b.actor()).filter(|a| !a.is_public()).collect()
}

// spec/sync-opens.md §2 Whom to show, §3 Sides: nodes of one account meet as their own actors and have all it leads to in common;
// an outsider meets its actor alone, and has in common what grants both.
#[test]
fn whom_a_node_shows_and_what_two_have_in_common() {
    let w = world();
    let meets = |i: usize, peer: &str| w.nodes[i].engine.meets_as(&w.who(peer));
    assert_eq!(meets(0, "#1"), set(&w, &["#0"]));
    assert_eq!(meets(1, "#0"), set(&w, &["#1"]));
    assert_eq!(meets(0, "#2"), set(&w, &["F"]));
    assert_eq!(meets(1, "#2"), set(&w, &["F"]));
    assert_eq!(meets(2, "F"), set(&w, &["#2"]));
    let common = |i: usize, own: &str, peer: &str| w.nodes[i].engine.common(&w.who(own), &w.who(peer));
    let within = common(0, "#0", "#1");
    assert_eq!((side(&within.0), side(&within.1)), (set(&w, &["#0", "F"]), set(&w, &["#1", "F"])));
    let served = |i: usize, t: &str, to: &osis_engine::sync::Roles| role_in(to, &w.nodes[i].engine.served(&w.is(t)));
    assert_eq!(["A", "t", "d"].map(|t| served(0, t, &within.1)), [Some(Role::Write); 3]);
    let outside = common(0, "F", "#2");
    assert_eq!((side(&outside.0), side(&outside.1)), (set(&w, &["F"]), set(&w, &["#2"])));
    assert_eq!(["A", "t", "d"].map(|t| served(0, t, &outside.1)), [None, Some(Role::Write), None]);
    // the other end comes to the same
    let there = common(2, "#2", "F");
    assert_eq!((side(&there.1), side(&there.0)), (side(&outside.0), side(&outside.1)));
    for e in w.nodes.iter().map(|p| &p.engine) {
        let names = e.names();
        assert_eq!(names.iter().map(|x| x.1).collect::<BTreeSet<_>>().len(), names.len(), "a name an actor");
        assert!(names.iter().all(|(a, _)| e.shows(a).is_some_and(|s| e.current(s.by(), Role::Read, false))), "what it shows stands");
    }
}

// spec/sync-opens.md §2 Whom to show, §6: one whose role ended is met by whoever had one while it did, so that it can be told,
// and by nobody granted later; the other way round, one that left meets whom it left.
#[test]
fn one_that_lost_its_role_is_met_by_those_of_then() {
    let mut w = World::new(4);
    w.make(0, "t", "#0", &[1, 2, 3]);
    w.grants(0, "t", "#1", Role::Read);
    w.grants(0, "t", "#2", Role::Read);
    w.tell();
    let meets = |w: &World, i: usize, peer: &str| w.nodes[i].engine.meets_as(&w.who(peer));
    assert_eq!(meets(&w, 2, "#1"), set(&w, &["#2"]));
    w.revokes(0, "t", "#1").unwrap();
    w.tell();
    w.grants(0, "t", "#3", Role::Read);
    w.tell();
    assert_eq!([0, 2, 3].map(|i| meets(&w, i, "#1")), [set(&w, &["#0"]), set(&w, &["#2"]), set(&w, &[])]);
    // each still meets who is in
    assert_eq!((meets(&w, 3, "#2"), meets(&w, 2, "#3")), (set(&w, &["#3"]), set(&w, &["#2"])));
    let there = &w.nodes[1].engine;
    assert!(there.meets_as(&w.who("#0")) == set(&w, &["#1"]) && side(&there.common(&w.who("#1"), &w.who("#0")).0) == set(&w, &["#1"]), "in common, nothing");
    let sides = w.nodes[0].engine.common(&w.who("#0"), &w.who("#1"));
    assert_eq!(role_in(&sides.1, &w.nodes[0].engine.served(&w.is("t"))), None, "and it is served nothing");
}

// spec/permissions.md §1.2: what the public reads is served to whoever asks, and joins nobody's side to it.
#[test]
fn a_public_thing_is_served_to_a_stranger() {
    let mut w = world();
    let (d, f) = (w.is("d"), w.who("F"));
    w.nodes[0].engine.grant(&d, ActorId::PUBLIC, &crate::common::grant(Role::Read)).unwrap();
    let stranger = ActorId::from_bytes([7; 32]);
    let sides = w.nodes[0].engine.common(&f, &stranger);
    assert_eq!(side(&sides.0), set(&w, &["F"]));
    assert_eq!(role_in(&sides.1, &w.nodes[0].engine.served(&d)), Some(Role::Read));
    assert_eq!(role_in(&sides.1, &w.nodes[0].engine.served(&w.is("t"))), None);
}

// spec/sync-store.md §4 Judged: a stamp is by an actor with write, by a key of it current there; so once the account's keys were
// replaced, those of whoever it shut out stamp and delete nothing.
#[test]
fn whose_stamps_and_deletes_are_taken() {
    let mut w = world();
    let (t, a) = (w.is("t"), w.is("A"));
    let own = w.nodes[1].engine.signs_on(&t, None).unwrap().by().clone();
    let theirs = w.nodes[2].engine.signs_on(&t, None).unwrap().by().clone();
    assert_eq!((own.actor, theirs.actor), (w.who("F"), w.who("#2")));
    for i in 0..3 {
        let e = &w.nodes[i].engine;
        assert!(e.may_stamp(&t, &own) && e.may_stamp(&t, &theirs) && e.may_delete(&t, &own, Some(&theirs)), "node {i}");
        // it writes `t`, and has nothing on `A`
        assert!(!e.may_stamp(&a, &theirs), "node {i}");
    }
    w.revokes(0, "A", "#1").unwrap();
    w.away.insert(1);
    w.tell();
    for i in [0, 2] {
        let e = &w.nodes[i].engine;
        assert!(!e.may_stamp(&t, &own) && !e.may_delete(&t, &own, Some(&own)), "node {i} takes no more of the one shut out");
        assert!(!e.current(&own, Role::Read, false), "node {i}");
        let now = w.nodes[0].engine.signs_on(&t, None).unwrap().by().clone();
        assert!(e.may_stamp(&t, &now) && e.may_delete(&t, &now, Some(&own)), "node {i} takes those of who is left");
    }
}

// spec/actors.md §6: those behind an actor know which of them wrote, and nobody else does.
#[test]
fn who_wrote_behind_an_actor() {
    let mut w = world();
    let c = w.writes(1, "t", "by one").unwrap();
    w.tell();
    let by = |i: usize| w.nodes[i].engine.made_by(&c);
    assert_eq!((by(0), by(1), by(2)), (vec![w.who("F"), w.who("#1")], vec![w.who("F"), w.who("#1")], vec![w.who("F")]));
    assert_eq!([0, 1, 2].map(|i| w.nodes[i].engine.made_here(&c)), [false, true, false]);
}

// spec/sync-status.md §3: a blind store of any thing that names an actor holds its keys, whatever way each thing is come to first
#[test]
fn a_blind_store_of_one_thing_of_several_holds_the_keys_they_name() {
    let mut w = World::new(2);
    w.make(0, "A", "#0", &[]);
    w.actor(0, "F", "A");
    for (t, f) in [("x", "X"), ("y", "Y"), ("z", "Z")] {
        w.make(0, t, "F", &[1]);
        w.actor(0, f, t);
    }
    // each leads to the others by their actors, and who keeps one in a blind store reads nothing behind it
    for (t, a) in [("x", "Y"), ("x", "Z"), ("y", "X"), ("y", "Z"), ("z", "X"), ("z", "Y")] {
        w.grants(0, t, a, Role::Write);
    }
    let keys = Unit::Keys(w.who("F"));
    assert!(!w.nodes[0].engine.others_may_hold(&keys).unwrap(), "nobody else has a role on any");
    for t in ["x", "y", "z"] {
        let mut w = w.copy();
        w.grants(0, t, "#1", Role::Sync);
        let e = &mut w.nodes[0].engine;
        assert!(e.others_may_hold(&keys).unwrap(), "a store of {t} holds them");
        assert!(!e.others_may(&w.things[t], Role::Read));
    }
}
