//! The public (spec/permissions.md §1.1): as whom every node acts, by keys everybody holds.
use crate::common::{grant, world::World};
use osis_base::{ActorId, Clock, Role, Ts};
use osis_engine::{Error, flows::Revoke};

/// `t` of node 0, held by node 1, which has no role of its own on anything of node 0's, by `role` of the public.
fn open_to_all(role: Role) -> World {
    let mut w = World::new(2);
    w.make(0, "t", "#0", &[1]);
    let t = w.is("t");
    w.nodes[0].engine.grant(&t, ActorId::PUBLIC, &grant(role)).unwrap();
    w.writes(0, "t", "mine").unwrap();
    w.tell();
    w
}

// a stranger writes as the public, and what an admin had of that by its revoke stays
#[test]
fn who_acts_by_the_publics_role_signs_as_the_public() {
    let mut w = open_to_all(Role::Write);
    let t = w.is("t");
    assert!(w.nodes.iter().all(|p| p.engine.others_may(&t, Role::Write)), "others may hold what is written there");
    assert_eq!((w.role(1, "t"), w.reads(1, "t").as_deref()), (Some(Role::Write), Some("mine")));
    let c = w.writes(1, "t", "anybody's").unwrap();
    assert_eq!(w.nodes[1].engine.made_by(&c), [ActorId::PUBLIC]);
    w.tell();
    assert_eq!((w.nodes[0].engine.made_by(&c), w.reads(0, "t").as_deref()), (vec![ActorId::PUBLIC], Some("anybody's")));
    // who has a role of its own writes as itself
    let c = w.writes(0, "t", "mine again").unwrap();
    assert_eq!(w.nodes[0].engine.made_by(&c), [w.who("#0")]);
    let last = w.writes(0, "t", "and again").unwrap();
    assert_eq!(w.nodes[0].engine.made_by(&last), [w.who("#0")]);
    let t = w.is("t");
    w.nodes[0].engine.lower(&t, &osis_engine::flows::Lowering { actor: ActorId::PUBLIC, new: None, retain: None }).unwrap();
    w.writes(0, "t", "alone").unwrap();
    w.tell();
    assert_eq!((w.role(1, "t"), w.reads(0, "t").as_deref()), (None, Some("alone")));
}

// spec/permissions.md §1.1: nobody lowers what the public has by the public's own admin
#[test]
fn the_public_lowers_nothing_of_its_own() {
    for role in [Role::Read, Role::Write, Role::Admin] {
        let mut w = open_to_all(role);
        let t = w.is("t");
        let e = &mut w.nodes[1].engine;
        let r = e.lower(&t, &osis_engine::flows::Lowering { actor: ActorId::PUBLIC, new: None, retain: None });
        assert!(matches!(r, Err(Error::Permission { .. })), "{role:?}: {r:?}");
        assert_eq!(e.may_revoke(&t, ActorId::PUBLIC).unwrap(), None, "{role:?}");
        assert_eq!(w.nodes[0].engine.may_revoke(&t, ActorId::PUBLIC).unwrap(), Some(Revoke::Explicit));
    }
}

// spec/permissions.md §1.3: a thing minted with the public is everybody's, its key among it
#[test]
fn a_thing_minted_with_the_public_is_everybodys() {
    let mut w = World::new(2);
    w.make(0, "t", "public", &[1]);
    w.writes(0, "t", "a").unwrap();
    w.tell();
    assert_eq!((w.role(1, "t"), w.reads(1, "t").as_deref()), (Some(Role::Admin), Some("a")));
    w.writes(1, "t", "b").unwrap();
    w.tell();
    assert_eq!(w.reads(0, "t").as_deref(), Some("b"));
}

// spec/actors.md §7: whoever has a role on a thing acts as its actor, the public as any
#[test]
fn a_role_of_the_publics_on_a_thing_lets_everybody_act_as_its_actor() {
    let mut w = World::new(2);
    w.make(0, "A", "#0", &[1]);
    w.actor(0, "F", "A");
    w.make(0, "t", "F", &[1]);
    w.writes(0, "t", "a").unwrap();
    let a = w.is("A");
    w.nodes[0].engine.grant(&a, ActorId::PUBLIC, &grant(Role::Write)).unwrap();
    w.writes(0, "A", "open").unwrap();
    w.tell();
    assert_eq!((w.role(1, "t"), w.reads(1, "t").as_deref()), (Some(Role::Write), Some("a")));
    let c = w.writes(1, "t", "b").unwrap();
    w.tell();
    assert_eq!((w.reads(0, "t").as_deref(), w.nodes[0].engine.made_by(&c)), (Some("b"), vec![w.who("F"), ActorId::PUBLIC]));
}

// spec/permissions.md §1.3 Writing: who may add others by a grant of its own does it as itself, though the public may too
#[test]
fn who_may_as_itself_grants_as_itself() {
    let mut w = World::new(3);
    w.make(0, "t", "#0", &[1]);
    let t = w.is("t");
    w.grants_with(0, "t", "#1", &osis_schema::core_types::Grant { may_grant: true, ..grant(Role::Write) }, osis_engine::flows::grants::History::All);
    w.nodes[0].engine.grant(&t, ActorId::PUBLIC, &osis_schema::core_types::Grant { may_grant: true, ..grant(Role::Write) }).unwrap();
    w.writes(0, "t", "a").unwrap();
    w.tell();
    let two = w.who("#2");
    let pass = w.nodes[1].engine.open_pass();
    w.show(1, two);
    let c = w.nodes[1].engine.grant(&t, two, &grant(Role::Read)).unwrap().commits[0];
    w.nodes[1].engine.close_pass(pass).unwrap();
    assert_eq!(w.nodes[1].engine.made_by(&c), [w.who("#1")]);
}

// spec/links.md §4 Ending: whom the link let add others goes with it, the public too, as whom the sharer acts itself
#[test]
fn a_links_end_takes_the_public_it_let_in() {
    let (mut w, link) = crate::links::shared_by(|_| ());
    w.follows(2, &link);
    let (t, l) = (w.is("t"), w.who("L"));
    let adds = osis_schema::core_types::Grant { may_grant: true, ..grant(Role::Write) };
    w.nodes[2].engine.grant_as(l, t, ActorId::PUBLIC, &adds).unwrap();
    w.writes(2, "t", "as the public").unwrap();
    w.tell();
    assert_eq!(w.nodes[0].engine.core.role_now(&ActorId::PUBLIC, &t), Some(Role::Write));
    w.nodes[0].engine.end_link(&l).unwrap();
    assert_eq!([l, ActorId::PUBLIC].map(|a| w.nodes[0].engine.core.role_now(&a, &t)), [None, None]);
}

// spec/crdt.md §2.2 Next stamp: what somebody writes as the public ahead of time on one thing, node 1 reads. What node 1 writes as the
// public on another says nothing of that, or who reads that one would know that its writer holds the first.
#[test]
fn a_write_as_the_public_tells_of_no_other_thing() {
    let mut w = World::new(3);
    for (name, held) in [("X", &[1, 2][..]), ("Y", &[1])] {
        w.make(0, name, "#0", held);
        let t = w.is(name);
        w.nodes[0].engine.grant(&t, ActorId::PUBLIC, &grant(Role::Write)).unwrap();
        w.writes(0, name, "open").unwrap();
    }
    w.tell();
    w.nodes[2].clock.advance(osis_base::format::MAX_DRIFT_MS / 2);
    let ahead = w.writes(2, "X", "ahead").unwrap();
    w.tell();
    let ts = |w: &World, c| w.nodes[1].engine.header(c).unwrap().ts;
    let over = w.writes(1, "X", "over it").unwrap();
    let now = w.nodes[1].clock.now_wall_ms();
    let beside = w.writes(1, "Y", "beside").unwrap();
    assert_eq!(w.nodes[1].engine.made_by(&beside), [ActorId::PUBLIC]);
    assert!(ts(&w, &ahead).wall_ms() > now && ts(&w, &over) > ts(&w, &ahead));
    assert_eq!(ts(&w, &beside), Ts::make(now, 0).unwrap());
}
