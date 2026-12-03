//! Every thing has an address (notes/thing-addresses.md; spec/sync-set.md §2, spec/sync-opens.md
//! §4): the carriage cases of issues/dependent-carriage.md and issues/public-read-through-holders.md
//! between real nodes, each a hand world of held-model `addresses` (core/test/held-model/tests/it/
//! spec_addresses.rs).

use crate::harness::history::value_ak;
use crate::harness::{World, grant};
use osis_base::{Role, Tid, Value};
use osis_engine::Mutation;
use osis_schema::core_types as ct;

fn strong(m: &mut Mutation, from: Tid, to: Tid, on: bool) {
    let op = if on { osis_crdt::Op::Add(Value::Strong(to)) } else { osis_crdt::Op::Remove(Value::Strong(to)) };
    m.op(from, &ct::HOLDS, osis_crdt::PathOp { path: Vec::new(), op }).unwrap();
}

/// Node `i` mints a thing with `admin`, strongly referenced from `from`.
fn make(w: &mut World, i: usize, admin: Tid, from: Tid) -> Tid {
    w.write(i, |e| {
        let mut m = Mutation::new();
        let t = m.create(e.thing_record(admin, None));
        strong(&mut m, from, t, true);
        e.commit(m).unwrap();
        t
    })
}

/// Node `i` sets (or removes) `from`'s strong to `to`.
fn hold(w: &mut World, i: usize, from: Tid, to: Tid, on: bool) {
    w.write(i, |e| {
        let mut m = Mutation::new();
        strong(&mut m, from, to, on);
        e.commit(m).unwrap();
    });
}

/// Node `i` writes `v` on `t`.
fn set(w: &mut World, i: usize, t: Tid, v: &str) {
    w.write(i, |e| {
        let mut m = Mutation::new();
        m.set(t, &value_ak(), &Value::Str(v.into())).unwrap();
        e.commit(m).unwrap();
    });
}

fn value(w: &mut World, i: usize, t: &Tid) -> Option<Value> {
    w.engine(i).get(t, &value_ak()).ok().flatten()
}

fn root(w: &mut World, i: usize) -> Tid {
    w.write(i, |e| e.node_root()).expect("a node root")
}

fn account(w: &World, i: usize) -> Tid {
    w.node(i).account.expect("an account")
}

/// Nodes with an account each, quiet: strangers.
fn nodes(n: usize) -> World {
    let mut w = World::new(0);
    for _ in 0..n {
        w.add_node();
    }
    w.run();
    w
}

/// `nodes`, each holding the others' keys (`history::introduce`): a grant boxes its holder.
fn contacts(n: usize) -> World {
    let mut w = nodes(n);
    crate::harness::history::introduce(&mut w);
    w
}

// issues/dependent-carriage.md, split units (held-model `addresses_split_units_share_the_dependent`):
// D is minted with T1 (node 0's), T2 (node 1's, independent) holds write on T1, node 2 reads T1, writes T2 and
// writes T2's strong to D, then lets go of both. Nodes 0 and 1 each write D and each gets the other's
// write, though no node reads both T1 and T2 any more: D syncs under its own address between its
// readers, found through T2's open (which covers D by T2's role there) and opened under T1's.
#[test]
fn split_units_share_the_dependent_spec_sync_opens_4() {
    let mut w = contacts(3);
    let (a0, a1, a2) = (account(&w, 0), account(&w, 1), account(&w, 2));
    let t1 = make(&mut w, 0, a0, a0);
    let t2 = make(&mut w, 1, a1, a1);
    w.write(1, |e| e.make_independent(&t2)).unwrap();
    w.run();
    w.told(0, t1, t2, &grant(Role::Write)).unwrap();
    w.told(0, t1, a2, &grant(Role::Read)).unwrap();
    w.told(1, t2, a2, &grant(Role::Write)).unwrap();
    let r2 = root(&mut w, 2);
    hold(&mut w, 2, r2, t1, true);
    hold(&mut w, 2, r2, t2, true);
    let d = make(&mut w, 0, t1, t1);
    w.run();
    hold(&mut w, 2, t2, d, true);
    w.run();
    hold(&mut w, 2, r2, t1, false);
    hold(&mut w, 2, r2, t2, false);
    w.run();
    set(&mut w, 0, d, "from 0");
    w.run();
    assert_eq!(value(&mut w, 1, &d), Some(Value::Str("from 0".into())), "node 1 has node 0's write");
    set(&mut w, 1, d, "from 1");
    w.run();
    assert_eq!(value(&mut w, 0, &d), Some(Value::Str("from 1".into())), "node 0 has node 1's write");
}

// issues/dependent-carriage.md, node roots (held-model `addresses_node_roots_share_the_dependent`):
// nodes 0 and 1 of one account hold D, minted with I (which the account reads), from their own
// node roots alone. Each gets the other's write.
#[test]
fn node_roots_share_the_dependent_spec_sync_set_2() {
    let mut w = contacts(2);
    let j = w.pair(0);
    w.run();
    let (a0, a1) = (account(&w, 0), account(&w, 1));
    let i = make(&mut w, 1, a1, a1);
    w.told(1, i, a0, &grant(Role::Write)).unwrap();
    w.run();
    let (r0, rj) = (root(&mut w, 0), root(&mut w, j));
    let d = make(&mut w, 0, i, r0);
    hold(&mut w, j, rj, d, true);
    set(&mut w, 0, d, "from 0");
    w.run();
    assert_eq!(value(&mut w, j, &d), Some(Value::Str("from 0".into())));
    set(&mut w, j, d, "from j");
    w.run();
    assert_eq!(value(&mut w, 0, &d), Some(Value::Str("from j".into())));
}

// issues/dependent-carriage.md (locators) and issues/public-read-through-holders.md (held-model
// `addresses_a_stranger_reads_a_public_things_dependent_after_promotion`): P is public, D minted
// with P. A stranger redeems a locator to D naming P and reads D; once D is promoted it still
// reads it: the public's role reaches D through P's record grant.
#[test]
fn a_locator_to_a_dependent_reads_it_also_after_promotion_spec_sync_set_4() {
    let mut w = nodes(2);
    let a0 = account(&w, 0);
    let p = make(&mut w, 0, a0, a0);
    w.write(0, |e| e.grant(&p, &Tid::PUBLIC, &grant(Role::Read))).unwrap();
    let d = make(&mut w, 0, p, p);
    set(&mut w, 0, d, "d1");
    w.run();
    let link = w.locator(0, d).expect("D's locator");
    w.redeem_any(1, &link);
    w.run();
    assert_eq!(value(&mut w, 1, &d), Some(Value::Str("d1".into())), "the stranger reads D");
    w.write(0, |e| e.make_independent(&d)).unwrap();
    set(&mut w, 0, d, "d2");
    w.run();
    assert_eq!(value(&mut w, 1, &d), Some(Value::Str("d2".into())), "and after its promotion");
}

// issues/dependent-carriage.md, a sync-only referrer (held-model
// `addresses_a_sync_only_referrer_keeps_the_dependent_unread`): G (node 1's, independent: a holder
// is made independent before its first grant) holds sync on I and
// strongly references D, minted with I. Node 1 keeps D unread: D's kept unit, served by node 0
// (which reads D) toward node 1 as a keeper, holds D's write, which node 1 reads none of.
#[test]
fn a_sync_only_referrer_keeps_the_dependent_unread_spec_sync_set_2() {
    let mut w = contacts(2);
    let (a0, a1) = (account(&w, 0), account(&w, 1));
    let i = make(&mut w, 0, a0, a0);
    let d = make(&mut w, 0, i, i);
    let g = make(&mut w, 1, a1, a1);
    w.write(1, |e| e.make_independent(&g)).unwrap();
    w.run();
    w.told(0, i, g, &grant(Role::Sync)).unwrap();
    hold(&mut w, 1, g, d, true);
    set(&mut w, 0, d, "d1");
    w.run();
    let kept = osis_blob::Unit::kept(d);
    assert_eq!(w.store(1).holding(&kept), Some(osis_engine::sync::Holding::Unread), "node 1 keeps D unread");
    assert!(!w.store(1).entries(&kept).unwrap().is_empty(), "D's kept unit holds entries");
    assert_eq!(value(&mut w, 1, &d), None, "read none of it");
}
