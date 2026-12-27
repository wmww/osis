//! What a node writes to its disk (notes/sync-driver.md, The step: one step, one commit), counted and never
//! timed: each commit of its store file and each write of the file's root (`osis_store::Faults::writes`).

use crate::harness::{DiskFault, World, fixture_with};
use osis_base::{Actor, Role, Value};
use osis_blob::ShareLink;
use osis_engine::Mutation;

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
