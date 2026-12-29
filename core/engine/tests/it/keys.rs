//! Who opens what, as grants change (spec/keys.md): keys sealed, rotated and carried among nodes that give each other every unit they
//! share. The ear (`World::shut`) holds each node to what the test's own script gives it.

use crate::common::world::World;
use crate::common::*;
use osis_base::{CommitId, Role, Strong, Tid};
use osis_engine::Mutation;
use osis_engine::flows::grants::History;
use osis_engine::peer::Package;
use osis_schema::core_types as ct;

use Role::*;

mod floors;
mod hostile;
mod leaving;
mod named;
mod retained;
mod sides;

/// `n` nodes and `t`, minted by node 0, which all of them hold and those of `given` have a role on.
fn shared(n: usize, given: &[(&str, Role)]) -> World {
    let mut w = World::new(n);
    w.make(0, "t", "#0", &(1..n).collect::<Vec<_>>());
    given.iter().for_each(|(to, role)| w.grants(0, "t", to, *role));
    w.tell();
    w
}

impl World {
    pub(crate) fn all_read(&mut self, on: &str, nodes: &[usize], v: &str) {
        for i in nodes {
            assert_eq!(self.reads(*i, on).as_deref(), Some(v), "{on} at node {i}");
        }
    }

    /// The role commits with a key record that node `i` holds on `on`.
    fn rotations(&self, i: usize, on: &str) -> usize {
        let (t, e) = (self.is(on), &self.nodes[i].engine);
        e.commit_ids().iter().filter(|c| e.header(c).unwrap().aspects.iter().any(|a| a.tid == t && a.ak.as_str() == "keys.0") && e.makes_key(c)).count()
    }

    /// Node `by` rotates `on` as a hostile writer, sealing to `to` alone.
    fn rotates_to(&mut self, by: usize, on: &str, to: &[&str]) {
        let (t, to) = (self.is(on), to.iter().map(|a| self.who(a)).collect::<Vec<_>>());
        self.nodes[by].engine.rotate_sealing_only(&t, &to).unwrap();
        self.tick();
    }
}

/// `t` is read by F1, that is behind it who reads G1, by F2 there, and so on in to G3, which nodes 1 and 2 read. Node 3 writes `t` by
/// its own grant; node 4 is an admin of all beside node 0.
fn deep() -> World {
    let mut w = World::new(5);
    for (g, f) in [("G1", "F1"), ("G2", "F2"), ("G3", "F3")] {
        w.make(0, g, "#0", &[1, 2, 4]);
        w.grants(0, g, "#4", Admin);
        w.actor(0, f, g);
    }
    w.make(0, "t", "#0", &[1, 2, 3, 4]);
    w.tell();
    w.given(&[("t", "F1", Read), ("G1", "F2", Read), ("G2", "F3", Read), ("G3", "#1", Read), ("G3", "#2", Read), ("t", "#3", Write), ("t", "#4", Admin)]);
    w
}

// Properties, Nobody is locked out, Revoked readers stop: three actors deep, what is written once the revoke and what follows from it
// are told is shut to the one revoked; the rest read on, and node 3, that writes, sees none of it but a new key of F1
#[test]
fn a_revoke_three_actors_deep() {
    let mut w = deep();
    let one = w.writes(3, "t", "one").unwrap();
    w.tell();
    w.all_read("t", &[0, 1, 2, 3, 4], "one");
    assert!(w.opens(1, &one) && w.opens(2, &one));
    w.revokes(0, "G3", "#1").unwrap();
    w.tell();
    let two = w.writes(3, "t", "two").unwrap();
    w.tell();
    assert!(!w.opens(1, &two), "the one revoked opens it");
    w.all_read("t", &[0, 2, 3, 4], "two");
    assert_eq!(w.reads(1, "t"), None, "lost is dropped");
    w.shut();
}

// §5 When, spec/actors.md §8: what a revoke makes due is several commits. Its writer gone for good after any of them, the others go on
// from what they hold
#[test]
fn a_rotation_stopped_after_each_of_its_commits() {
    let mut all = deep();
    let made = all.made_by(0, |w| w.revokes(0, "G3", "#1").unwrap());
    assert!(made.len() > 3, "a revoke three actors deep: a succession an actor at least");
    for stop in 1..=made.len() {
        let mut w = all.copy();
        w.away.insert(0);
        for i in [2, 4, 3, 1] {
            // (whoever has no use for one has not its thing)
            made[..stop].iter().for_each(|p| _ = w.nodes[i].receive(p));
            w.sync(i);
        }
        w.tell();
        let c = w.writes(3, "t", "two").unwrap();
        w.tell();
        assert!(!w.opens(1, &c), "stopped after {stop} of {}: the one revoked opens it", made.len());
        w.all_read("t", &[2, 3, 4], "two");
    }
}

/// X and Y read each other, by F of X and G of Y: node 1 reads X, node 2 Y, node 3 administers both, `t` is read by F.
fn mutual() -> World {
    let mut w = World::new(4);
    for (x, f) in [("X", "F"), ("Y", "G")] {
        w.make(0, x, "#0", &[1, 2, 3]);
        w.actor(0, f, x);
    }
    w.make(0, "t", "#0", &[1, 2, 3]);
    w.tell();
    w.given(&[("X", "G", Read), ("Y", "F", Read), ("X", "#1", Read), ("Y", "#2", Read), ("X", "#3", Admin), ("Y", "#3", Admin), ("t", "F", Read), ("t", "#3", Write)]);
    w
}

// Whichever of two things that read each other one is revoked from, it opens neither after, nor what they read; whoever is left reads on
// by either
#[test]
fn things_that_read_each_other() {
    for (from, who, gone, stays) in [("X", "#1", 1, 2), ("Y", "#2", 2, 1)] {
        let mut w = mutual();
        let c = w.writes(3, "t", "one").unwrap();
        w.tell();
        assert!(w.opens(1, &c) && w.opens(2, &c), "both read it by X or through Y");
        w.revokes(0, from, who).unwrap();
        w.tell();
        for on in ["X", "Y", "t"] {
            let c = w.writes(3, on, "two").unwrap();
            w.tell();
            assert!(!w.opens(gone, &c), "{who} revoked from {from} opens {on}");
            w.all_read(on, &[stays], "two");
        }
        w.shut();
    }
}

// The same where Y is written only by who writes X, and the revoker is gone for good
#[test]
fn things_that_read_each_other_one_written_through_the_other() {
    let mut w = World::new(4);
    for (x, f) in [("X", "F"), ("Y", "G")] {
        w.make(0, x, "#0", &[1, 2, 3]);
        w.actor(0, f, x);
    }
    w.tell();
    w.given(&[("X", "G", Read), ("X", "#1", Read), ("X", "#3", Write), ("Y", "F", Write), ("Y", "#2", Read)]);
    let made = w.made_by(0, |w| w.revokes(0, "X", "#1").unwrap());
    w.away.insert(0);
    for i in [3, 1, 2] {
        made.iter().for_each(|p| _ = w.nodes[i].receive(p));
    }
    w.tell();
    for on in ["X", "Y"] {
        let c = w.writes(3, on, "two").unwrap();
        w.tell();
        assert!(!w.opens(1, &c), "{on}");
        w.all_read(on, &[2], "two");
    }
    w.shut();
}

// §10: an admin revoked and not knowing it revokes a reader and makes a key; a writer that has heard only that writes under it. Whoever
// may read reads it, and goes on under a key that one revoked does not have
#[test]
fn a_write_under_the_key_of_one_revoked() {
    let mut w = shared(5, &[("#1", Admin), ("#2", Write), ("#3", Read), ("#4", Read)]);
    w.revokes(0, "t", "#1").unwrap();
    let its = w.made_by(1, |w| w.revokes(1, "t", "#3").unwrap());
    w.falls_for_all();
    w.hears(2, &its);
    let c = w.writes(2, "t", "two").unwrap();
    w.tell();
    w.all_read("t", &[0, 2, 3, 4], "two");
    assert!([0, 2, 3, 4].iter().all(|i| w.opens(*i, &c)));
    let after = w.writes(2, "t", "three").unwrap();
    w.tell();
    w.all_read("t", &[0, 2, 3, 4], "three");
    assert!(!w.opens(1, &after));
    w.shut();
}

// §7 Carried: a key made after a revoke goes in no history at one made beside it, unheard, and sealed to the one revoked, itself or as
// who is behind an actor
#[test]
fn a_rotation_made_beside_a_revoke() {
    for through in [false, true] {
        let mut w = World::new(5);
        w.make(0, "G", "#0", &[1]);
        w.make(0, "t", "#0", &[1, 2, 3, 4]);
        w.actor(0, "F", "G");
        w.tell();
        w.given(&[("G", "#1", Read), ("t", "F", Read), ("t", "#2", Write), ("t", "#3", Write), ("t", "#4", Read)]);
        w.revokes(0, if through { "G" } else { "t" }, if through { "#1" } else { "F" }).unwrap();
        w.rotates_to(3, "t", &["#0", "#2", "#3", "#4", "F"]);
        let secret = w.writes(0, "t", "a secret").unwrap();
        w.tell();
        assert!(!w.opens(1, &secret), "through G {through}");
        w.all_read("t", &[0, 2, 3, 4], "a secret");
        // nor once more keys came of it
        for (by, v) in [(2, "by two"), (3, "by three")] {
            let c = w.writes(by, "t", v).unwrap();
            w.tell();
            assert!(!w.opens(1, &c) && !w.opens(1, &secret));
            w.all_read("t", &[4], v);
        }
        w.shut();
    }
}

// §5, §10: a writer that opens no current key writes under one of its own; what is written meanwhile under either is read by all
#[test]
fn a_writer_that_opens_no_current_key() {
    let mut w = shared(4, &[("#1", Read), ("#2", Write), ("#3", Write)]);
    let made = w.made_by(3, |w| w.rotates_to(3, "t", &["#1", "#3"]));
    w.hears(2, &made[..1]);
    w.writes(3, "t", "by three").unwrap();
    w.writes(2, "t", "by two").unwrap();
    w.tell();
    w.all_read("t", &[0, 1, 2, 3], "by two");
}

// §6 Re-seal: a seal that is missing is added at once by a writer that holds the key, though a pass of its is under way
#[test]
fn a_missing_seal_waits_for_nobody_away() {
    let mut w = shared(4, &[("#1", Write), ("#2", Read), ("#3", Read)]);
    w.away.insert(0);
    let lacks = w.made_by(0, |w| w.rotates_to(0, "t", &["#0", "#1", "#3"]));
    let pass = w.nodes[1].engine.open_pass();
    // (the seals node 0 adds behind it are kept back)
    let seals = w.made_by(1, |w| w.hears(1, &lacks[..1]));
    assert_eq!(w.nodes[1].engine.seals_owed(&w.is("t")), 0);
    w.hears(2, &[&lacks[..1], &seals[..]].concat());
    w.nodes[1].engine.close_pass(pass).unwrap();
    let c = w.writes(1, "t", "under it").unwrap();
    assert_eq!(w.rotations(1, "t"), w.rotations(0, "t"), "with no rotation");
    let c = w.nodes[1].engine.package(&c).unwrap().unwrap();
    w.hears(2, &[c]);
    w.all_read("t", &[2], "under it");
}

// spec/commits.md §2: role changes on several things are several commits, each whole without the others. In any order, and one at a
// time, they come to the same
#[test]
fn role_commits_arriving_in_any_order() {
    let mut was = deep();
    let made: Vec<Package> = was.made_by(0, |w| w.revokes(0, "G3", "#1").unwrap()).into_iter().chain(was.made_by(4, |w| {
        w.revokes(4, "t", "F1").unwrap();
        w.grants(4, "t", "F2", Read);
    })).collect();
    let orders: [fn(usize, usize) -> usize; 3] = [|i, _| i, |i, n| n - 1 - i, |i, n| (i * 5 + 2) % n];
    for (n, order) in orders.iter().enumerate() {
        let mut w = was.copy();
        w.away = [0, 4].into();
        let len = if made.len().is_multiple_of(5) { made.len() - 1 } else { made.len() };
        for i in 0..len {
            for node in 1..4 {
                _ = w.nodes[node].receive(&made[order(i, len)]);
            }
        }
        w.away.clear();
        w.tell();
        let c = w.writes(3, "t", "two").unwrap();
        w.tell();
        assert!(!w.opens(1, &c), "order {n}");
        w.all_read("t", &[0, 2, 3, 4], "two");
        assert_eq!(w.reads(1, "t"), None, "order {n}");
        w.shut();
    }
}

// Properties, Growth: a reader is granted and revoked again and again; what is kept of keys grows by no more than a history entry each
#[test]
fn a_long_life_of_revokes_keeps_no_seals() {
    let mut w = shared(4, &[("#1", Write), ("#2", Read)]);
    let kept = |w: &mut World| {
        let t = w.is("t");
        let parts = |p: &Package| { let b = osis_commit::CommitBlob::decode(&p.bytes).unwrap(); b.parts.iter().filter(|x| ["keys.0", "secrets.0"].contains(&b.header.aspects[x.ai].ak.as_str())).map(|x| x.delta.len()).sum::<usize>() };
        [0, 1].map(|i| on(&mut w.nodes[i], &t).iter().map(parts).sum::<usize>())
    };
    let mut sizes = Vec::new();
    for _ in 0..8 {
        w.grants(0, "t", "#3", Read);
        w.tell();
        w.revokes(0, "t", "#3").unwrap();
        w.tell();
        sizes.push(kept(&mut w));
    }
    for i in [0, 1] {
        let grows = (sizes[7][i] as f64 - sizes[3][i] as f64) / 4.0;
        assert!(grows < 200.0, "{grows} bytes a rotation at node {i}: {sizes:?}");
    }
}

// spec/history.md §11: what a destroyed thing's roles and keys were stays with who held it, so one whose destruction falls is read and
// written on by what each node has
#[test]
fn a_destruction_that_falls_leaves_the_keys() {
    let mut w = shared(4, &[("#1", Admin), ("#2", Write), ("#3", Read)]);
    w.revokes(0, "t", "#3").unwrap();
    w.tell();
    w.writes(0, "t", "before").unwrap();
    w.tell();
    let t = w.is("t");
    let gone = w.nodes[1].engine.destroy(&t).unwrap().commits[0];
    let gone = w.nodes[1].engine.package(&gone).unwrap().unwrap();
    let revoke = w.made_by(0, |w| w.revokes(0, "t", "#1").unwrap());
    w.hears(2, &[gone]);
    assert!(w.nodes[2].engine.destroyed(&t));
    w.hears(2, &revoke[..1]);
    assert!(!w.nodes[2].engine.destroyed(&t));
    w.writes(2, "t", "on").unwrap();
    w.away.insert(1);
    w.tell();
    w.all_read("t", &[0, 2], "on");
    w.shut();
}
