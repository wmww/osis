//! The public in sync (spec/sync-set.md §2 T's keys open; spec/sync-opens.md §4-§5; spec/wire.md
//! §10 locators): what the public reads
//! is carried whole by every unit whose strongs reach it, entered by readers served only that
//! unit, and opened by anyone holding a locator.

use crate::harness::history::{self, Gives, value_ak};
use crate::harness::{World, grant, two_nodes};
use osis_base::{Role, Tid, Value};
use osis_engine::Mutation;
use osis_schema::core_types as ct;

/// Node `i` makes a thing minted with `admin`, holding `v`, held by a strong from `admin`.
fn make(w: &mut World, i: usize, admin: Tid, v: &str) -> Tid {
    w.write(i, |e| {
        let mut m = Mutation::new();
        let t = m.create(e.thing_record(admin, None));
        m.set(t, &value_ak(), &Value::Str(v.into())).unwrap();
        strong(&mut m, admin, t);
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
    let a = w.node(0).account.unwrap();
    let p = make(&mut w, 0, a, "p1");
    w.write(0, |e| e.grant(&p, Tid::PUBLIC, &grant(Role::Read))).unwrap();
    w.write(0, |e| {
        let mut m = Mutation::new();
        strong(&mut m, t, p);
        e.commit(m).unwrap();
    });
    w.partition(0, 2);
    w.run();
    (w, t, p)
}

// spec/permissions.md §1.1: the public's removal is carried while a strong reaches the
// thing, and the public's departure rotates read as any. Node 0 removes the public from P and
// writes again while cut off from node 2, whose one source is node 1's store of T. P's removal is
// P's own role entry, under P's unit, which node 1 does not keep: until it reaches node 2,
// node 2's view still carries P in T's unit (spec/sync-judgement.md §1 Retag: each
// node by its own view), and it reads nothing written since. Once node 0 is back the removal
// reaches node 2 and P leaves T's unit there as at node 0 (model control `WhileRead`: without the
// removal it would keep P in the unit).
#[test]
fn removing_the_public_ends_what_a_reader_of_the_referrer_reads() {
    let (mut w, t, p) = reaching_public();
    w.expect_lost(2);
    w.write(0, |e| e.lower(&p, &osis_engine::flows::Lowering { actor: (Tid::PUBLIC).into(), new: None, retain: None })).unwrap();
    w.set_value(0, p, "p2");
    w.run();
    assert!(!w.engine(0).carrying(&p).unwrap().contains(&osis_engine::sync::Unit::thing(t)), "P left T's unit at its logger");
    assert_ne!(reads(&mut w, 2, &p), Some(Value::Str("p2".into())), "nothing written since the removal");
    w.heal();
    w.run();
    assert!(!w.engine(2).carrying(&p).unwrap().contains(&osis_engine::sync::Unit::thing(t)), "and at the reader, once the removal reaches it");
    assert_ne!(reads(&mut w, 2, &p), Some(Value::Str("p2".into())), "nothing written since the removal");
}

// spec/links.md §2 (First contact): node 1
// redeems a locator of P while node 0 is unreachable and restarts: the redeem goes on from its
// kept row (as a share link's), and once node 0 is back node 1 reads P.
#[test]
fn a_public_redeem_goes_on_across_a_restart() {
    let mut w = two_nodes();
    let a = w.node(0).account.unwrap();
    let p = make(&mut w, 0, a, "p1");
    w.write(0, |e| e.grant(&p, Tid::PUBLIC, &grant(Role::Read))).unwrap();
    w.run();
    let link = w.locator(0, p).expect("P is public");
    w.partition(0, 1);
    assert_eq!(w.redeem_any(1, &link), osis_sync::types::Waiting::Pending);
    w.advance(1_000);
    w.power_off(1);
    w.power_on(1);
    w.advance(1);
    assert!(w.node(1).node.redeeming(&p), "kept across the restart");
    w.heal();
    w.run();
    assert_eq!(reads(&mut w, 1, &p), Some(Value::Str("p1".into())), "read by the locator");
    assert!(!w.node(1).node.redeeming(&p), "redeemed");
    w.power_off(1);
    w.power_on(1);
    w.run();
    assert!(!w.node(1).node.redeeming(&p), "nothing kept once redeemed");
}


/// Node 0 grants node 1's account `role` on `t`, telling it (`World::told`).
fn give(w: &mut World, t: Tid, role: Role) {
    let b = w.node(1).account.unwrap();
    w.told(0, t, b, &grant(role)).unwrap();
}

/// Node 0 removes `holder` from `t`.
fn remove(w: &mut World, t: Tid, holder: Tid) {
    w.write(0, |e| e.lower(&t, &osis_engine::flows::Lowering { actor: holder.into(), new: None, retain: None })).unwrap();
}

/// Node 1's account strongs `t` from `holds.0`.
fn hold(w: &mut World, t: Tid) {
    let b = w.node(1).account.unwrap();
    w.write(1, |e| {
        let mut m = Mutation::new();
        strong(&mut m, b, t);
        e.commit(m).unwrap();
    });
}

// spec/keys.md §12 (Lost: a node keeps what its roles give), spec/permissions.md §1.1: node
// 1 redeems a locator of P and holds Q, public too, by its account's read. The public is removed
// from both, P's removal written while node 1's redemption of it is in flight: node 1 reads P no
// more, Q still.
#[test]
fn the_publics_removal_ends_what_it_alone_gave() {
    let mut w = crate::harness::contacts();
    let a = w.node(0).account.unwrap();
    let [p, q] = ["p", "q"].map(|v| make(&mut w, 0, a, v));
    for t in [p, q] {
        w.write(0, |e| e.grant(&t, Tid::PUBLIC, &grant(Role::Read))).unwrap();
    }
    give(&mut w, q, Role::Read);
    hold(&mut w, q);
    w.run();
    let link = w.locator(0, p).expect("P is public");
    w.redeem_any(1, &link);
    for t in [p, q] {
        remove(&mut w, t, Tid::PUBLIC);
    }
    w.run();
    assert_eq!(reads(&mut w, 1, &p), None, "P read after the public's removal");
    assert_eq!(reads(&mut w, 1, &q), Some(Value::Str("q".into())), "Q read by the account's grant");
}

