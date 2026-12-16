//! Which side of a fork a node is on (spec/validity.md §5.2): the one it heard first, none where one delivery
//! brought both, or the one its user chose, for good until it chooses again.

use super::*;

/// Admins 0 and 1 of `t`, with a write of each made before either heard the other, removed each other; nodes 2 and
/// 3 write it and have heard nothing of it. The commits of 0, then those of 1.
fn apart() -> (World, [Vec<Package>; 2]) {
    let mut w = World::new(4);
    w.make(&["t"]);
    for (to, role) in [("#1", Admin), ("#2", Write), ("#3", Write)] {
        w.grants(0, "t", to, role);
    }
    let before = w.made.len();
    for (by, who, v) in [(0, "#1", "by zero"), (1, "#0", "by one")] {
        w.removes(by, "t", who);
        w.writes(by, "t", v).unwrap();
    }
    w.note();
    let made = w.made.split_off(before);
    let by = |w: &World, i: usize| made.iter().filter(|x| CommitBlob::decode(&x.bytes).unwrap().header.author == w.node(i)).cloned().collect();
    let sides = [by(&w, 0), by(&w, 1)];
    w.made.extend(made);
    (w, sides)
}

impl World {
    /// Node `i` hears `side`.
    fn hears_of(&mut self, i: usize, side: &[Package]) {
        side.iter().for_each(|x| assert!(self.nodes[i].receive(x).is_ok()));
    }

    /// Which of admins 0 and 1 are on `t` at node `i`.
    fn admins(&self, i: usize) -> [bool; 2] {
        let r = self.nodes[i].engine.roster(&self.things["t"]);
        ["#0", "#1"].map(|n| r.contains_key(&self.actor(n)))
    }
}

#[test]
fn the_side_first_heard_stands_and_one_delivery_orders_nothing() {
    let (mut w, [zero, one]) = apart();
    w.hears_of(2, &zero);
    w.hears_of(2, &one);
    w.hears_of(3, &one);
    w.hears_of(3, &zero);
    assert_eq!((w.admins(2), w.admins(3)), ([true, false], [false, true]));
    let (mut w, [zero, one]) = apart();
    w.nodes[2].engine.begin_batch();
    w.hears_of(2, &one);
    w.hears_of(2, &zero);
    w.nodes[2].engine.end_batch().unwrap();
    let forks = w.nodes[2].engine.forks(usize::MAX).0;
    assert!(!forks.is_empty() && forks.iter().all(|f| f.side.is_none()), "{forks:?}");
    let mut m = Mutation::new();
    m.set(w.things["t"], &REG, &s("no side")).unwrap();
    assert!(matches!(w.nodes[2].engine.commit(m), Err(Error::Pending(_))), "it writes nothing of it until a side is taken");
}

#[test]
fn a_side_chosen_stays_over_an_open_and_can_be_left_again() {
    let (mut w, [zero, one]) = apart();
    for i in [2, 3] {
        w.hears_of(i, &zero);
        w.hears_of(i, &one);
    }
    for (with, admins, v) in [(1, [false, true], "by one"), (0, [true, false], "by zero"), (1, [false, true], "by one")] {
        w.sides(2, with);
        // what was dropped as another side's comes again from who has it
        w.hears_of(2, &zero);
        w.hears_of(2, &one);
        for opened in [false, true] {
            if opened {
                w.nodes[2].restart(1).unwrap();
            }
            assert_eq!(w.admins(2), admins, "with {with}, opened {opened}");
            assert_eq!(w.reads(2, "t").as_deref(), Some(v), "with {with}, opened {opened}");
        }
    }
    assert_eq!((w.admins(3), w.reads(3, "t").as_deref()), ([true, false], Some("by zero")), "another's side is its own");
}
