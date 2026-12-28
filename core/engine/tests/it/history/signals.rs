//! Signals and their edits (spec/history.md §7): a fire naming the one it replaces reads in its place, for the
//! same writer alone. `check` gives them in every order, a version before its original among them.

use super::*;
use Role::*;

/// What the signal lists, oldest first, each in its place, a version as what it reads.
fn listed(n: &mut Node) -> Vec<String> {
    n.signals()
}

// The newest version reads in the original's place, and no version of its own; another's fire keeps its place.
#[test]
fn an_edit_reads_in_its_originals_place() {
    let h = play(&[A.keeps(u64::MAX), B.fires("one"), C.fires("carol"), B.fires("two").in_place_of("one"), B.fires("three").in_place_of("one")]);
    check(&h, |n| assert_eq!(listed(n), ["three", "carol"]));
}

// A claim on another's fire, or on a version, is a fire of its own.
#[test]
fn a_false_claim_stands_alone() {
    let h = play(&[A.keeps(u64::MAX), B.fires("one"), C.fires("forged").in_place_of("one"), B.fires("two").in_place_of("one"), B.fires("chain").in_place_of("two")]);
    check(&h, |n| assert_eq!(listed(n), ["two", "forged", "chain"]));
}

// An edit that falls gives way to the version before it; a valid one of a fallen original stands alone; both fold
// again once they stand.
#[test]
fn an_edit_falls_and_stands_with_its_writer() {
    let cut = [A.keeps(u64::MAX), B.fires("one"), apart(B), B.fires("two").in_place_of("one"), A.removes(B), meet()];
    check(&play(&cut), |n| assert_eq!(listed(n), ["one"]));
    let had = [A.keeps(u64::MAX), B.fires("one"), apart(A), B.fires("two").in_place_of("one"), A.removes(B), meet()];
    check(&play(&had), |n| assert_eq!(listed(n), ["two"]));
    let late = [A.keeps(u64::MAX), A.lowers(B, Read), B.fires("one").anyway(), A.grants(B, Write), B.fires("two").in_place_of("one")];
    check(&play(&late), |_| {});
}

// A purge takes what it names alone: a purged newest version keeps an older from showing, and an original purged
// leaves its version. The same of what expires, but that an ended edit shows what it replaced.
#[test]
fn a_version_and_its_original_go_apart() {
    let before = [A.keeps(u64::MAX), B.fires("one"), B.fires("two").in_place_of("one")];
    check(&play(&[&before[..], &[A.purges("two")]].concat()), |n| assert_eq!(listed(n), [] as [&str; 0]));
    check(&play(&[&before[..], &[A.purges("one")]].concat()), |n| assert_eq!(listed(n), ["two"]));
    let timed = [A.keeps(u64::MAX), B.fires("one").expiring(6 * HOUR), B.fires("short").in_place_of("one").expiring(2 * HOUR)];
    check(&play(&timed), |n| assert_eq!(listed(n), ["short"]));
    check(&play(&[&timed[..], &[wait(3 * HOUR)]].concat()), |n| assert_eq!(listed(n), ["one"]));
    check(&play(&[&timed[..], &[wait(7 * HOUR)]].concat()), |n| assert_eq!(listed(n), [] as [&str; 0]));
    let long = [A.keeps(u64::MAX), B.fires("one").expiring(HOUR), B.fires("long").in_place_of("one").expiring(9 * HOUR), wait(2 * HOUR)];
    check(&play(&long), |n| assert_eq!(listed(n), ["long"]));
}

// §3: fires are kept from when they are made; an original past it leaves its version alone.
#[test]
fn a_fire_leaves_history_by_its_own_time() {
    let h = play(&[A.keeps(3 * HOUR), B.fires("one"), wait(2 * HOUR), B.fires("two").in_place_of("one"), C.fires("carol"), wait(2 * HOUR)]);
    check(&h, |n| assert_eq!(listed(n), ["two", "carol"]));
}

// §14: an undo writes back nothing of a signal: an edit undone with what its commit wrote beside it still reads.
#[test]
fn an_undo_of_an_edit_leaves_it() {
    let both = B.sets("beside").with(B.fires("two").in_place_of("one"));
    let h = play(&[A.keeps(u64::MAX), C.sets("before"), B.fires("one"), both, B.undoes("two")]);
    check(&h, |n| {
        assert_eq!(listed(n), ["two"]);
        assert_eq!(n.read().as_deref(), Some("before"));
    });
}
