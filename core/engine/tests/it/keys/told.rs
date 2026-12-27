//! Whom a writer leaves out of a new key (spec/keys.md §6 Left out).

use super::*;

// spec/keys.md §8: a key's floor is that of the actors it leaves out too. M, granted without history, reads T and T
// reads M, which nobody here writes: T is rotated once for a removal, and is due no more.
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
    w.removes(1, "T", "#2");
    w.note();
    assert_eq!(w.made.len() - before, 1);
    w.tell();
    assert_eq!(w.made.len() - before, 1);
}
