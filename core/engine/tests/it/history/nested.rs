//! A write inside what another writer made, once that goes (spec/crdt.md §4.7, §5.6, §5.7 Live).

use super::*;

fn entry(n: &mut Node) -> Option<Value> {
    match n.value(THING, ITEMS) {
        Some(Value::Map(m)) => m.get(&s("k")).cloned(),
        None => None,
        x => panic!("{x:?}"),
    }
}

/// Each way what B made goes: what is written between its making and its end, and its end.
fn ends(made: Step, name: &str, taken_out: Step) -> Vec<[Vec<Step>; 2]> {
    vec![
        [vec![made.clone().expiring(HOUR)], vec![wait(2 * HOUR)]],
        [vec![made.clone()], vec![A.purges(name)]],
        [vec![made.clone()], vec![apart(C), taken_out, C.sets("meanwhile"), meet()]],
        [vec![apart(A), A.removes(B), made], vec![meet()]],
    ]
}

// spec/crdt.md §5.6 Live, spec/sync-compaction.md §1 (sweep): an edit in a map entry goes with the entry, held
// in a snapshot or not, and a snapshot made after shows nothing of it.
#[test]
fn an_edit_in_an_entry_that_goes_shows_nothing() {
    for [made, end] in ends(B.puts("k", "made by B"), "made by B", A.takes_out("k")) {
        let h = play(&[vec![A.sets("other")], made.clone(), vec![C.counts("k", 7)], end.clone()].concat());
        check(&h, |n| assert_eq!(entry(n), None));
        let h = play(&[vec![A.sets("other")], made, vec![C.counts("k", 7)], end, vec![C.snapshots(), C.adds("tag"), A.snapshots()]].concat());
        check(&h, |n| assert_eq!(entry(n), None));
    }
}

// spec/crdt.md §5.7 Live: the same of a list element, its neighbours in their places.
#[test]
fn an_edit_in_an_element_that_goes_shows_nothing() {
    for [made, end] in ends(B.inserts(1, "made by B"), "made by B", A.strikes(1)) {
        let h = play(&[vec![A.inserts(0, "first")], made, vec![C.inserts(2, "last"), C.rewrites(1, "edited")], end, vec![A.snapshots()]].concat());
        check(&h, |n| assert_eq!(n.lines(), ["first", "last"]));
    }
}

// spec/crdt.md §5.6: what made the entry again, seeing it gone, makes a new one.
#[test]
fn an_entry_made_again_is_a_new_one() {
    let h = play(&[B.puts("k", "item"), C.counts("k", 7), A.takes_out("k"), A.snapshots(), C.puts("k", "again")]);
    check(&h, |n| assert_eq!(entry(n), Some(item("again", 1))));
}

// spec/crdt.md §8 Values: a snapshot that lasts carries nothing of a write that expires, which reads on until
// then wherever it is held.
#[test]
fn a_lasting_snapshot_leaves_what_expires_to_its_commit() {
    let before = [A.inserts(0, "first"), B.inserts(1, "brief").expiring(HOUR), C.inserts(2, "last"), A.snapshots()];
    check(&play(&before), |n| assert_eq!(n.lines(), ["first", "brief", "last"]));
    check(&play(&[&before[..], &[wait(2 * HOUR), C.snapshots()]].concat()), |n| assert_eq!(n.lines(), ["first", "last"]));
}
