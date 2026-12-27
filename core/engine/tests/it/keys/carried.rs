//! What a history never carries across the sides of a fork (spec/keys.md §7). In each, a writer makes a key on one
//! side, comes to the other, where that key counts no more and a write of its own names it, and rotates there: the
//! party its first side left out opens that write by no history.

use super::*;

/// Nodes 0 and 1, admins of `on`, remove each other; nodes 2 and 3 write, 2 on the side of node 0 and 3 on that of
/// node 1, and node 4 reads `M`.
fn apart(things: &[&'static str], on: &str, given: &[(&str, &str, Role)], between: impl FnOnce(&mut World)) -> World {
    let mut w = World::new(5);
    w.make(things);
    w.given(given);
    for (by, who) in [(1, 0), (0, 1)] {
        let (t, a) = (w.things[on], Actor::Thing(w.node(who)));
        w.nodes[by].engine.lower(&t, &Lowering { actor: a, new: None, retain: None }).unwrap();
        w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    }
    between(&mut w);
    w.tell();
    for (i, with) in [(2, 0), (3, 1), (4, 1)] {
        if i == 4 && w.nodes[i].engine.core.forks(usize::MAX, false).0.is_empty() {
            continue;
        }
        w.sides(i, with);
    }
    w.tell();
    w
}

/// Node `i` writes `t` on its side, goes over to that of node `with`, and rotates and writes there. What it wrote first.
fn goes_over(w: &mut World, i: usize, with: usize, t: &str) -> CommitId {
    let first = w.writes(i, t, "first").unwrap();
    w.tell();
    w.sides(i, with);
    w.tell();
    w.writes(i, t, "then").unwrap();
    w.tell();
    assert_eq!(w.reads(i, t).as_deref(), Some("then"));
    first
}

#[test]
fn no_key_made_knowing_an_end_of_its_thing() {
    let mut w = apart(&["t"], "t", &[("t", "#1", Admin), ("t", "#2", Write), ("t", "#3", Write)], |_| ());
    let c = goes_over(&mut w, 2, 1, "t");
    assert!(!w.hears(1, &c), "removed on the side it was written on");
}

#[test]
fn no_key_sealed_to_one_made_knowing_an_end() {
    let mut w = apart(&["M", "t"], "M", &[("M", "#1", Admin), ("M", "#2", Write), ("M", "#3", Write), ("t", "M", Write)], |_| ());
    let c = goes_over(&mut w, 2, 1, "t");
    assert!(!w.hears(1, &c), "removed from M on the side it was written on");
}

// The keys of `d` are derived from M's until it is granted to another, on the side gone over to.
#[test]
fn no_key_derived_of_one_made_knowing_an_end() {
    let mut w = apart(&["M", "N"], "M", &[("M", "#1", Admin), ("M", "#2", Admin), ("M", "#3", Write), ("N", "#4", Read)], |w| {
        let m = w.things["M"];
        let e = &mut w.nodes[0].engine;
        let mut x = Mutation::new();
        let t = e.new_thing(&mut x, m);
        e.commit(x).unwrap();
        w.things.insert("d", t);
        w.nodes.iter_mut().skip(1).for_each(|p| p.engine.hold(Strong(t)).unwrap());
    });
    let c = goes_over(&mut w, 2, 1, "d");
    w.grants(2, "d", "N", Read);
    w.writes(2, "d", "last").unwrap();
    w.tell();
    assert!(!w.hears(1, &c), "removed from M on the side it was written on");
}

// M closed on one side alone: no end of `t` or of a key says so but the mark.
#[test]
fn no_key_marking_an_actor_closed() {
    let given = [("M", "#1", Admin), ("M", "#4", Read), ("t", "M", Read), ("t", "#2", Write), ("t", "#3", Write)];
    let mut w = apart(&["M", "t"], "M", &given, |w| {
        let m = w.things["M"];
        w.nodes[0].engine.set_actor(&m, false).unwrap();
    });
    let c = goes_over(&mut w, 2, 1, "t");
    assert!(!w.hears(4, &c), "a reader of M, closed on the side it was written on");
    let last = w.writes(2, "t", "last").unwrap();
    w.tell();
    assert!(w.hears(4, &last), "M reads on this side");
}

// The same one thing further up: `T` reads `G`, and the mark is on `T`'s key.
#[test]
fn no_key_sealed_to_one_marking_an_actor_closed() {
    let given = [("M", "#1", Admin), ("M", "#4", Read), ("T", "M", Read), ("T", "#2", Write), ("T", "#3", Write), ("g", "T", Write)];
    let mut w = apart(&["M", "T", "g"], "M", &given, |w| {
        let m = w.things["M"];
        w.nodes[0].engine.set_actor(&m, false).unwrap();
    });
    let c = goes_over(&mut w, 2, 1, "g");
    assert!(!w.hears(4, &c), "a reader of M, closed on the side it was written on");
}
