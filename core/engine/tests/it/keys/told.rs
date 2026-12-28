//! Whom a writer that has not heard all seals a key to (spec/keys.md §6, spec/commits.md §2 Held beside).

use super::*;
use crate::common::forge::swapped;

fn blob(p: &Package) -> CommitBlob {
    CommitBlob::decode(&p.bytes).unwrap()
}

impl World {
    /// The role commits made on `on`.
    fn roles_on(&self, on: &str) -> Vec<Package> {
        let t = self.things[on];
        self.made.iter().filter(|p| blob(p).header.role.is_some() && blob(p).header.aspects[0].tid == t).cloned().collect()
    }

    /// The commits role commit `p` names of other things than its own.
    fn names(&self, p: &Package) -> Vec<CommitId> {
        let on = blob(p).header.aspects[0].tid;
        let of = |c: &CommitId| self.made.iter().find(|x| x.id == *c).map(|x| blob(x).header.aspects[0].tid);
        blob(p).header.role.unwrap().names().filter(|c| of(c) != Some(on)).copied().collect()
    }
}

/// #0 makes `t` a key it seals to `to` alone; what it adds since is held back.
fn sealed_to(w: &mut World, t: &str, to: &[&str]) {
    let actors: Vec<Actor> = to.iter().map(|a| w.actor(a)).collect();
    let tid = w.things[t];
    w.nodes[0].engine.rotate_sealing_only(&tid, &actors).unwrap();
    let before = w.made.len();
    w.note();
    let new = w.made.split_off(before);
    w.made.extend(new.into_iter().filter(|p| !blob(p).header.role.unwrap().supersedes.is_empty()));
}

// spec/keys.md §6 Re-seal: #1 holds t's key, which has no seal for #2, and a peer it knows is away, so no pass of its
// ends. It adds the seal at once, and #2 reads on.
#[test]
fn a_missing_seal_waits_for_nobody_away() {
    let mut w = World::new(3);
    w.make(&["t"]);
    w.given(&[("t", "#1", Write), ("t", "#2", Read)]);
    sealed_to(&mut w, "t", &["#0", "#1"]);
    let t = w.things["t"];
    w.nodes[1].engine.forget_pass(&Unit::thing(t)).unwrap();
    w.nodes[1].engine.open_pass();
    w.serve(0, 1, &Unit::thing(t));
    w.gone.insert(0);
    assert_eq!(w.note(), 1);
    w.sync(2);
    let c = w.writes(1, "t", "on").unwrap();
    w.note();
    w.sync(2);
    assert!(w.hears(2, &c));
    assert_eq!(w.reads(2, "t").as_deref(), Some("on"));
}

// ... but in a loop, where M reads T and T reads M: what tells that M's key leads back to an old one of T may be gone as
// spent, so M's seal waits for the pass.
#[test]
fn a_missing_seal_in_a_loop_waits_for_the_pass() {
    let mut w = World::new(3);
    w.make(&["M", "T"]);
    w.given(&[("T", "#1", Write), ("T", "M", Read), ("M", "T", Read), ("M", "#2", Read)]);
    let (m, t) = (w.things["M"], w.things["T"]);
    w.nodes[1].engine.unhold(Strong(m)).unwrap();
    w.tell();
    w.gone.insert(1);
    // M is left out of T's new key, and is sealed to it by one of its own; the seal of T to that is held back
    sealed_to(&mut w, "T", &["#0", "#1"]);
    w.gone.insert(0);
    w.nodes[1].engine.forget_pass(&Unit::thing(t)).unwrap();
    let pass = w.nodes[1].engine.open_pass();
    let ps: Vec<Package> = w.roles_on("T").into_iter().chain(rotated(&mut w, m)).collect();
    for p in ps {
        let _ = w.serves(1, &p);
    }
    assert!(w.nodes[1].engine.seals_owed(&t) > 0);
    w.gone.remove(&1);
    assert_eq!(w.note(), 0, "it waits");
    w.nodes[1].engine.close_pass(pass).unwrap();
    w.nodes[1].engine.passes_in_flight(&BTreeSet::new()).unwrap();
    assert!(w.note() > 0 && w.nodes[1].engine.seals_owed(&t) == 0);
}

/// The role commits #0 holds on `on`, those held back among them.
fn rotated(w: &mut World, on: Tid) -> Vec<Package> {
    let e = &mut w.nodes[0].engine;
    let mut ids: Vec<_> = e.commit_ids().into_iter().map(|c| (e.header(&c).unwrap(), c)).filter(|(h, _)| h.role.is_some() && h.aspects[0].tid == on).collect();
    ids.sort_by_key(|x| x.0.ts);
    ids.iter().map(|(_, c)| e.package(c).unwrap().unwrap()).collect()
}

// spec/keys.md Properties, Growth: a reader is granted and revoked again and again. What is kept of keys, and the names of
// other things' commits, stay as after the first few.
#[test]
fn a_long_life_of_revokes_keeps_no_more() {
    let mut w = World::new(4);
    w.make(&["G", "t"]);
    w.given(&[("G", "#1", Read), ("t", "G", Read), ("t", "#2", Write)]);
    let kept = |w: &mut World| {
        let ps = w.roles_on("t");
        let names: usize = ps.iter().map(|p| w.names(p).len()).sum();
        let e = &mut w.nodes[2].engine;
        let parts = |b: CommitBlob| b.parts.iter().filter(|p| matches!(b.header.aspects[p.ai].ak.as_str(), "keys.0" | "secrets.0")).count();
        let parts: usize = ps.iter().filter_map(|p| e.package(&p.id).unwrap()).map(|p| parts(blob(&p))).sum();
        (names, parts)
    };
    let mut seen = Vec::new();
    for n in 1..=12 {
        w.grants(0, "t", "#3", Read);
        w.revokes(0, "t", "#3");
        w.tell();
        if n % 4 == 0 {
            seen.push(kept(&mut w));
        }
    }
    assert!(seen[0].0 > 0 && seen[0].1 > 0, "{seen:?}");
    assert!(seen.iter().all(|x| *x == seen[0]), "{seen:?}");
}

// Writers that hold different things of a loop of three and of what reads it, each hearing one commit at a time, in any
// order, and acting at once: they come to rest, everyone reads, and nobody revoked does.
#[test]
fn heard_one_commit_at_a_time_all_come_to_rest() {
    for seed in 0..2u64 {
        let mut w = osis_base::copying::cached("a loop of three and a team", || {
            let mut w = World::new(6);
            w.make(&["X", "M", "N", "G"]);
            w.given(&[("M", "X", Read), ("N", "M", Read), ("X", "N", Read), ("G", "#5", Read), ("M", "G", Read)]);
            w.given(&[("X", "#1", Admin), ("X", "#3", Admin), ("M", "#2", Admin), ("N", "#4", Write), ("X", "#5", Read), ("G", "#2", Admin)]);
            for (i, holds) in [(1, "X"), (2, "M"), (3, "X"), (4, "N")] {
                for on in ["X", "M", "N", "G"].iter().filter(|x| **x != holds && !(i == 2 && **x == "G")) {
                    w.nodes[i].engine.unhold(Strong(w.things[on])).unwrap();
                }
            }
            w.tell();
            w
        }, World::copy);
        let mut rng = osis_base::hash::hash(&seed.to_be_bytes());
        let mut any = |n: usize| {
            rng = osis_base::hash::hash(&rng);
            u64::from_le_bytes(rng[..8].try_into().unwrap()) as usize % n
        };
        let before = w.made.len();
        // apart: a reader out of X, of G and with it of M, and a rotation of each
        w.revokes(1, "X", "#5");
        w.revokes(2, "G", "#5");
        for (i, on) in [(3, "X"), (4, "N"), (0, "M")] {
            let t = w.things[on];
            w.nodes[i].engine.rotate_now(&t).unwrap();
        }
        w.note();
        for _ in 0..150 {
            let i = any(6);
            let lacks: Vec<Package> = w.made[before..].iter().filter(|p| !w.nodes[i].engine.holds_commit(&p.id)).cloned().collect();
            if lacks.is_empty() {
                continue;
            }
            let _ = w.serves(i, &lacks[any(lacks.len())]);
            w.note();
            assert!(w.made.len() - before < 80, "seed {seed}: no rest");
        }
        w.tell();
        assert!(w.made.len() - before < 80, "seed {seed}: no rest");
        for (by, on) in [(1, "X"), (2, "M"), (4, "N")] {
            let c = w.writes(by, on, "at rest").unwrap();
            w.tell();
            assert!(!w.hears(5, &c), "seed {seed}: {on}");
            assert_eq!(w.reads(0, on).as_deref(), Some("at rest"), "seed {seed}: {on}");
        }
    }
}

// spec/keys.md §8: a key's floor is that of the actors it leaves out too. M, granted without history, reads T and T
// reads M, which nobody here writes: T is rotated once for a revoke, and is due no more.
#[test]
fn a_floor_of_an_actor_left_out_rotates_nothing_again() {
    let mut w = World::new(3);
    w.make(&["M", "T"]);
    w.given(&[("T", "#1", Admin), ("T", "#2", Read)]);
    w.grants_with(0, "T", "M", Read, History::None);
    w.tell();
    w.grants(0, "M", "T", Read);
    w.leaves(0);
    let before = w.made.len();
    w.revokes(1, "T", "#2");
    w.note();
    assert_eq!(w.made.len() - before, 1);
    w.tell();
    assert_eq!(w.made.len() - before, 1);
}
