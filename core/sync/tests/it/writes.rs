//! What a node writes to its disk (notes/sync-driver.md, The step: one step, one commit), counted and never
//! timed: each commit of its store file and each write of the file's root (`osis_store::Faults::writes`).

use crate::harness::{DiskFault, World, fixture_with};
use osis_base::{Actor, Role, Tid, Value};
use osis_blob::ShareLink;
use osis_engine::Mutation;
use std::collections::BTreeSet;

/// The most writes a step makes: its rows, the new root where it shreds, and the old rows gone.
const LANDING: u64 = 3;

/// Node 0 shares its profile by a link, having made `n` others; node 1 is new.
fn sharer(n: usize) -> (World, ShareLink) {
    fixture_with(&format!("writes sharer {n}"), || {
        let mut w = World::new(0);
        w.add_node();
        w.add_node();
        let p = w.node(0).profile.unwrap();
        let link = (0..=n).map(|_| w.make_link(0, p, Role::Read)).last().unwrap();
        w.run();
        (w, link)
    })
}

/// Node 1 redeems the link: its writes, and its steps.
fn join(n: usize) -> (u64, u64) {
    let (mut w, link) = sharer(n);
    let at = (w.store_faults(1).writes(), w.steps_of(1));
    w.redeem(1, &link);
    w.run();
    joined(&mut w, &link);
    (w.store_faults(1).writes() - at.0, w.steps_of(1) - at.1)
}

fn joined(w: &mut World, link: &ShareLink) {
    let me = Actor::Thing(w.node(1).account.unwrap());
    for i in [0, 1] {
        assert!(w.engine(i).roster(&link.k).contains_key(&me), "node {i}: joined");
    }
}

/// A node paired into an account of `n` things of one value each: its writes, and its steps.
fn pair(n: usize) -> (u64, u64) {
    let mut w = World::new(0);
    w.add_node();
    let me = w.node(0).account.unwrap();
    for _ in 0..n {
        w.write(0, |e| {
            let mut m = Mutation::new();
            let t = e.new_thing(&mut m, me);
            m.set(t, &crate::harness::history::value_ak(), &Value::Int(1))?;
            e.commit(m)
        }).unwrap();
    }
    w.run();
    let j = w.pair(0);
    w.run();
    (w.store_faults(j).writes(), w.steps_of(j))
}

/// `small` and `large`: (writes, steps) at two sizes.
#[track_caller]
fn once_a_step(small: (u64, u64), large: (u64, u64)) {
    for (writes, steps) in [small, large] {
        assert!(writes <= LANDING * steps, "{writes} writes in {steps} steps");
    }
    assert!(large.0 <= small.0 + LANDING * 2, "{} writes, then {} at the larger size", small.0, large.0);
}

// notes/sync-driver.md, The step: joining by a link writes the disk once a step, whatever the sharer's profile
// brings (each link made before adds its commits).
#[test]
fn a_join_writes_once_a_step() {
    once_a_step(join(0), join(10));
}

// notes/sync-driver.md, The step: a node paired into an account takes in what it holds in as many writes at any size.
#[test]
fn a_pairing_writes_once_a_step() {
    once_a_step(pair(5), pair(30));
}

/// A crash at each `by`th write of a join.
fn crashed(by: usize) {
    let writes = join(0).0;
    for n in (0..writes).step_by(by) {
        let (mut w, link) = sharer(0);
        w.disk_fault(1, n, DiskFault::Crash);
        w.redeem(1, &link);
        w.run();
        assert_eq!(w.closes, 1, "write {n}: crashed");
        // a redemption is the session's: asked again
        w.redeem(1, &link);
        w.run();
        joined(&mut w, &link);
    }
}

// notes/sync-driver.md, The step; spec/commits.md §4: a crash at any write of a join leaves a node that opens and
// joins, nothing half taken in: what is then held at quiet is checked as every world's is. Every fourth write meets
// each of a landing's.
#[test]
fn a_join_crashed_at_a_write_ends_joined() {
    crashed(4);
}

#[test]
#[ignore = "property"]
fn a_join_crashed_at_any_write_ends_joined_exhaustive() {
    crashed(1);
}

const LET_GO: u64 = 20;

/// Node 0 (and node 1, `paired` into its account) holds `n` things of one value; node 0 then lets go of them all.
/// The world as that is written, node 0 not stepped since. A step lets go of `LET_GO` entries, things and units.
fn letting_go(n: usize, paired: bool) -> World {
    let mut w = fixture_with(&format!("writes letting go {n} {paired}"), || {
        let mut w = World::new(0);
        w.cap = crate::harness::WIDE_CAP;
        w.add_node();
        let me = w.node(0).account.unwrap();
        for i in (0..n).step_by(100) {
            w.write(0, |e| {
                let mut m = Mutation::new();
                for _ in i..n.min(i + 100) {
                    let t = e.new_thing(&mut m, me);
                    m.set(t, &crate::harness::history::value_ak(), &Value::Int(1))?;
                }
                e.commit(m)
            }).unwrap();
        }
        if paired {
            w.pair(0);
        }
        w.run();
        for i in 0..=usize::from(paired) {
            let mut cfg = w.node(i).node.config().clone();
            cfg.policy.let_go = LET_GO;
            w.node_mut(i).node.set_config(cfg);
        }
        (w, ())
    }).0;
    let me = w.node(0).account.unwrap();
    let e = w.engine(0);
    let Some(Value::Set(held)) = e.get(&me, &osis_schema::core_types::HOLDS.name()).unwrap() else { panic!("holds") };
    let mut m = Mutation::new();
    for v in held.into_iter().filter(|v| matches!(v, Value::Strong(_))) {
        m.op(me, &osis_schema::core_types::HOLDS, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Remove(v) }).unwrap();
    }
    e.commit(m).unwrap();
    w
}

/// The things of one value node `i` holds, and the things whose units its store holds or syncs.
fn held(w: &mut World, i: usize) -> (BTreeSet<Tid>, BTreeSet<Tid>) {
    let things = w.engine(i).all_aspects().unwrap().into_iter().filter(|x| x.1 == crate::harness::history::value_ak()).map(|x| x.0).collect();
    let mut units = w.store(i).held_ids().unwrap();
    units.extend(w.store(i).syncs().into_keys());
    (things, units.into_iter().filter(|s| s.kind == osis_blob::UnitKind::Thing).map(|s| s.tid).collect())
}

/// A removal reaching `n` things, the node killed after each step that lands any of it: it ends, each life letting go
/// of as much as a step does, and what is left between two is a store any start goes on from.
fn killed_letting_go(n: usize) {
    let mut w = letting_go(n, false);
    let all = held(&mut w, 0).0;
    assert_eq!(all.len(), n);
    let (mut left, mut lives) = (n, 0);
    while left > 0 {
        w.power_off(0);
        w.power_on(0);
        let (things, units) = held(&mut w, 0);
        assert!(things.len() < left, "life {lives} let go of nothing: {left}");
        // a thing and its unit go in one landing, or the next start would fetch the one for the other
        assert_eq!(things, &all & &units, "life {lives}");
        left = things.len();
        lives += 1;
    }
    let least = n as u64 / LET_GO;
    assert!(lives > least, "{lives} lives: more than one step let go of too much");
    w.run();
    assert_eq!(held(&mut w, 0).0.len(), 0);
}

// notes/sync-leave.md, So much a step: a removal reaching many things ends though the node is killed after every
// landing of it.
#[test]
fn a_large_removal_killed_at_each_landing_ends() {
    killed_letting_go(50);
}

// notes/sync-leave.md, So much a step: no landing grows with the things a removal reaches, at the node that wrote it
// or another of its account; both end with none, and another call has the node between two landings.
#[test]
fn no_landing_grows_with_what_a_removal_reaches() {
    let most = |n: usize| {
        let mut w = letting_go(n, true);
        osis_base::costs::take();
        let steps = w.steps_of(0);
        w.write(0, |_| ());
        // one step is over and the removal is not: whoever waits for the node has it now
        let between = held(&mut w, 0).0.len();
        w.run();
        assert_eq!((held(&mut w, 0).0.len(), held(&mut w, 1).0.len()), (0, 0));
        let most = osis_base::costs::take().into_iter().filter(|x| x.0 == "store: most changes in a landing").map(|x| x.2).max().unwrap();
        (most, w.steps_of(0) - steps, between)
    };
    let (small, large) = (most(30), most(90));
    assert!(large.0 <= small.0 + small.0 / 10, "{small:?} then {large:?}");
    assert!(large.1 > small.1 && large.2 > 0, "{small:?} then {large:?}");
}

// notes/sync-leave.md, So much a step: what a step leaves over goes at once, the clock standing and nothing else to
// wake the node.
#[test]
fn what_a_step_leaves_over_goes_at_once() {
    let mut w = letting_go(50, false);
    w.write(0, |_| ());
    assert!(!held(&mut w, 0).0.is_empty(), "more than a step's");
    w.advance(0);
    assert_eq!(held(&mut w, 0).0.len(), 0);
}
