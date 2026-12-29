//! The public in sync (spec/sync-set.md §2 T's keys open; spec/sync-opens.md §4-§5; spec/wire.md
//! §10 locators): what the public reads
//! is carried whole by every unit whose strongs reach it, entered by readers served only that
//! unit, and opened by anyone holding a locator.

use crate::harness::history::{self, Gives, value_ak};
use crate::harness::{World, grant, two_nodes};
use osis_base::{Role, Tid, Value};
use osis_engine::Mutation;
use osis_schema::core_types as ct;

/// Node `i` makes a thing of its account, holding `v`, held from home.
fn make(w: &mut World, i: usize, v: &str) -> Tid {
    let a = w.node(i).account.unwrap();
    w.write(i, |e| {
        let mut m = Mutation::new();
        let t = m.create(e.thing_record(a.actor, None));
        m.set(t, &value_ak(), &Value::Str(v.into())).unwrap();
        strong(&mut m, a.home, t);
        e.commit(m).unwrap();
        t
    })
}

fn strong(m: &mut Mutation, from: Tid, to: Tid) {
    m.op(from, &ct::HOLDS, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Add(Value::Strong(to)) }).unwrap();
}

fn reads(w: &mut World, i: usize, t: &Tid) -> Option<Value> {
    w.engine(i).get(t, &value_ak()).ok().flatten()
}

/// T (node 0's, kept in a blind store by node 1, read by node 2) strongs P, a thing node 0 made public. Node 2 reaches
/// node 1 alone, which keeps T in a blind store: whatever node 2 reads of P it reads from T's unit.
fn reaching_public() -> (World, Tid, Tid) {
    let (mut w, t, _) = history::three(Gives::Reads, 1);
    let p = make(&mut w, 0, "p1");
    w.write(0, |e| e.grant(&p, osis_base::ActorId::PUBLIC, &grant(Role::Read))).unwrap();
    w.write(0, |e| {
        let mut m = Mutation::new();
        strong(&mut m, t, p);
        e.commit(m).unwrap();
    });
    w.partition(0, 2);
    w.run();
    (w, t, p)
}

// spec/permissions.md §1.1: the public's revoke is carried while a strong reaches the
// thing, and the public's departure rotates read as any. Node 0 revokes the public from P and
// writes again while cut off from node 2, whose one source is node 1's store of T. P's revoke is
// P's own role entry, under P's unit, which node 1 does not keep: until it reaches node 2,
// node 2's view still carries P in T's unit (spec/sync-judgement.md §1 Retag: each
// node by its own view), and it reads nothing written since. Once node 0 is back the revoke
// reaches node 2 and P leaves T's unit there as at node 0 (model control `WhileRead`: without the
// revoke it would keep P in the unit).
#[test]
fn revoking_the_public_ends_what_a_reader_of_the_referrer_reads() {
    let (mut w, t, p) = reaching_public();
    w.expect_lost(2);
    w.write(0, |e| e.lower(&p, &osis_engine::flows::Lowering { actor: osis_base::ActorId::PUBLIC, new: None, retain: None })).unwrap();
    w.set_value(0, p, "p2");
    w.run();
    assert!(!w.engine(0).carrying(&p).unwrap().contains(&osis_engine::sync::Unit::Thing(t)), "P left T's unit at its logger");
    assert_ne!(reads(&mut w, 2, &p), Some(Value::Str("p2".into())), "nothing written since the revoke");
    w.heal();
    w.run();
    assert!(!w.engine(2).carrying(&p).unwrap().contains(&osis_engine::sync::Unit::Thing(t)), "and at the reader, once the revoke reaches it");
    assert_ne!(reads(&mut w, 2, &p), Some(Value::Str("p2".into())), "nothing written since the revoke");
}

// spec/links.md §2 (First contact): node 1
// redeems a locator of P while node 0 is unreachable and restarts: the redeem goes on from its
// kept row (as a share link's), and once node 0 is back node 1 reads P.
#[test]
fn a_public_redeem_goes_on_across_a_restart() {
    let mut w = two_nodes();
    let p = make(&mut w, 0, "p1");
    w.write(0, |e| e.grant(&p, osis_base::ActorId::PUBLIC, &grant(Role::Read))).unwrap();
    w.run();
    let link = w.locator(0, p).expect("P is public");
    w.partition(0, 1);
    assert_eq!(w.redeem_any(1, &link), osis_sync::types::Waiting::Pending);
    w.advance(1_000);
    w.power_off(1);
    w.power_on(1);
    w.advance(1);
    assert!(w.locating(1, &p), "kept across the restart");
    w.heal();
    w.run();
    assert_eq!(reads(&mut w, 1, &p), Some(Value::Str("p1".into())), "read by the locator");
    assert!(!w.locating(1, &p), "redeemed");
    w.power_off(1);
    w.power_on(1);
    w.run();
    assert!(!w.locating(1, &p), "nothing kept once redeemed");
}


/// Node 0 grants node 1's account `role` on `t`, telling it (`World::told`).
fn give(w: &mut World, t: Tid, role: Role) {
    let b = w.node(1).account.unwrap().actor;
    w.told(0, t, b, &grant(role)).unwrap();
}

/// Node 0 revokes `actor` from `t`.
fn revoke(w: &mut World, t: Tid, actor: osis_base::ActorId) {
    w.write(0, |e| e.lower(&t, &osis_engine::flows::Lowering { actor, new: None, retain: None })).unwrap();
}

/// Node 1 holds `t` from home.
fn hold(w: &mut World, t: Tid) {
    let b = w.node(1).account.unwrap().home;
    w.write(1, |e| {
        let mut m = Mutation::new();
        strong(&mut m, b, t);
        e.commit(m).unwrap();
    });
}

// spec/keys.md §12 (Lost: a node keeps what its roles give), spec/permissions.md §1.1: node
// 1 redeems a locator of P and holds Q, public too, by its account's read. The public is revoked
// from both, P's revoke written while node 1's redemption of it is in flight: node 1 reads P no
// more, Q still.
#[test]
fn the_publics_revoke_ends_what_it_alone_gave() {
    let mut w = crate::harness::contacts();
    let [p, q] = ["p", "q"].map(|v| make(&mut w, 0, v));
    for t in [p, q] {
        w.write(0, |e| e.grant(&t, osis_base::ActorId::PUBLIC, &grant(Role::Read))).unwrap();
    }
    give(&mut w, q, Role::Read);
    hold(&mut w, q);
    w.run();
    let link = w.locator(0, p).expect("P is public");
    w.redeem_any(1, &link);
    for t in [p, q] {
        revoke(&mut w, t, osis_base::ActorId::PUBLIC);
    }
    w.run();
    assert_eq!(reads(&mut w, 1, &p), None, "P read after the public's revoke");
    assert_eq!(reads(&mut w, 1, &q), Some(Value::Str("q".into())), "Q read by the account's grant");
}


// links: a locator followed with nothing in the way
#[test]
fn a_public_thing_is_read_by_its_locator() {
    let mut w = two_nodes();
    let p = make(&mut w, 0, "p1");
    w.write(0, |e| e.grant(&p, osis_base::ActorId::PUBLIC, &grant(Role::Read))).unwrap();
    w.run();
    let link = w.locator(0, p).expect("P is public");
    w.redeem_any(1, &link);
    w.run();
    assert_eq!(reads(&mut w, 1, &p), Some(Value::Str("p1".into())));
}

// spec/sync-opens.md Properties (a reader of the public's): node 1 reads what node 0 made public by a locator, goes on reading over a
// restart, and is told of the revoke. In no frame it sends does an actor of its own stand, nor a name it is found by
#[test]
fn a_reader_of_a_public_thing_shows_no_actor_of_its_own() {
    let mut w = two_nodes();
    w.net.said = Some(Default::default());
    let p = make(&mut w, 0, "p1");
    w.write(0, |e| e.grant(&p, osis_base::ActorId::PUBLIC, &grant(Role::Read))).unwrap();
    w.run();
    let link = w.locator(0, p).expect("P is held");
    w.redeem_any(1, &link);
    w.run();
    w.power_off(1);
    w.power_on(1);
    w.set_value(0, p, "p2");
    w.run();
    assert_eq!(reads(&mut w, 1, &p), Some(Value::Str("p2".into())));
    w.expect_lost(1);
    revoke(&mut w, p, osis_base::ActorId::PUBLIC);
    w.run();
    let own: Vec<[u8; 32]> = w.engine(1).names().into_iter().flat_map(|(a, n)| [*a.as_bytes(), n]).collect();
    let said: Vec<Vec<u8>> = w.net.said_on.iter().filter(|(k, _)| k.2 == 1).map(|(_, v)| v.clone()).collect();
    let has = |id: &[u8]| said.iter().any(|p| p.windows(32).any(|x| x == id));
    assert!(own.len() >= 4 && has(osis_base::ActorId::PUBLIC.as_bytes()), "control: {} names, {} connections", own.len(), said.len());
    assert!(!own.iter().any(|x| has(x)), "it shows who it is");
}

// The same of one who writes: node 1 writes as the public what node 0 opened to everybody's writing, twice, over a restart. In no frame it sends does an
// actor of its own stand, nor a name it is found by, nor the actor of its account
#[test]
fn a_writer_as_the_public_shows_no_actor_of_its_own() {
    let mut w = two_nodes();
    w.net.said = Some(Default::default());
    let p = make(&mut w, 0, "p1");
    w.write(0, |e| e.grant(&p, osis_base::ActorId::PUBLIC, &grant(Role::Write))).unwrap();
    w.run();
    let link = w.locator(0, p).expect("P is held");
    w.redeem_any(1, &link);
    w.run();
    w.set_value(1, p, "by a stranger");
    w.run();
    w.power_off(1);
    w.power_on(1);
    w.set_value(1, p, "and again");
    w.run();
    w.advance(60_000);
    assert_eq!(reads(&mut w, 0, &p), Some(Value::Str("and again".into())), "control");
    let own: Vec<[u8; 32]> = w.engine(1).names().into_iter().flat_map(|(a, n)| [*a.as_bytes(), n]).collect();
    let said: Vec<Vec<u8>> = w.net.said_on.iter().filter(|(k, _)| k.2 == 1).map(|(_, v)| v.clone()).collect();
    let has = |id: &[u8]| said.iter().any(|p| p.windows(32).any(|x| x == id));
    assert!(own.len() >= 4 && has(osis_base::ActorId::PUBLIC.as_bytes()), "control: {} names, {} connections", own.len(), said.len());
    assert!(!own.iter().any(|x| has(x)), "it shows who it is");
}
