//! Rules stated over histories.

use super::*;

// spec/history.md Final: what left history stays out, whatever is set later.
#[test]
fn leaving_history_is_final() {
    let h = play(&[A.keeps(2 * DAY), B.sets("one"), B.sets("two"), wait(3 * DAY), A.keeps(u64::MAX)]);
    check(&h, |n| {
        assert!(!n.lists("one"));
        assert_eq!(n.read().as_deref(), Some("two"));
    });
}

// spec/history.md §3: a replaced write is listed while the thing's setting keeps it.
#[test]
fn history_lists_what_the_setting_keeps() {
    let h = play(&[A.keeps(2 * DAY), B.sets("one"), B.sets("two"), wait(DAY)]);
    check(&h, |n| assert!(n.lists("one") && n.lists("two")));
}

// spec/history.md §3: without history nothing is listed, the current value included; what was
// written then never is history, though history is kept later.
#[test]
fn only_what_was_written_under_history_is_listed() {
    let h = play(&[B.sets("one"), A.keeps(u64::MAX), B.sets("two"), C.sets("three"), A.keeps(0), B.sets("four"), A.keeps(u64::MAX), B.sets("five")]);
    check(&h, |n| {
        assert!(n.lists("five"));
        assert!(["one", "two", "three", "four"].iter().all(|v| !n.lists(v)));
        assert_eq!(n.read().as_deref(), Some("five"));
    });
    check(&play(&[B.sets("one"), C.sets("two")]), |n| assert!(!n.lists("one") && !n.lists("two")));
}

// spec/history.md §3, a snapshot is never history: compacting lists and hides nothing.
#[test]
fn compacting_changes_no_listing() {
    let h = play(&[A.keeps(u64::MAX), B.sets("one"), C.snapshots(), B.sets("two"), C.snapshots()]);
    check(&h, |n| assert!(n.lists("one") && n.lists("two")));
}

// spec/history.md §14: an undo that would restore what is not in history is refused, never
// emptying the value; one whose old value history tells goes through, whatever older text,
// entries or values were written without history.
#[test]
fn undo_restores_only_from_history() {
    let h = play_allowing(&[B.sets("one"), A.keeps(u64::MAX), C.sets("two"), B.undoes("two")]);
    assert_eq!(h.refused.len(), 1, "what it replaced was written without history");
    check(&h, |n| assert_eq!(n.read().as_deref(), Some("two")));
    let h = play(&[B.puts("k", "old"), B.sets("one"), A.keeps(u64::MAX), C.sets("two"), B.sets("three"), C.undoes("three"), C.puts("j", "new"), B.puts("j", "newer"), C.undoes("newer")]);
    check(&h, |n| assert_eq!(n.read().as_deref(), Some("two")));
}

// spec/history.md §14: with history since the thing was made, the first value undoes to nothing.
#[test]
fn undoing_the_first_value_empties_only_where_there_was_none() {
    let h = play_allowing(&[A.keeps(u64::MAX), B.sets("one"), B.undoes("one")]);
    assert_eq!(h.refused.len(), 1, "the thing is older than its history: there may have been one");
    check(&h, |n| assert_eq!(n.read().as_deref(), Some("one")));
}

// spec/history.md Final: what left history stays out when the rest of it is replaced too.
#[test]
#[ignore = "issues/history-of-a-half-replaced-delta.md"]
fn replacing_the_rest_brings_nothing_back() {
    let h = play(&[A.keeps(HOUR), B.puts("k", "entry"), C.counts("k", 7), C.snapshots(), wait(2 * HOUR), B.takes_out("k")]);
    check(&h, |n| assert!(!n.lists("entry")));
}

// spec/history.md §8 Purge: a purged write is gone from reads and listings, and what it replaced
// reads again.
#[test]
fn a_purged_write_is_gone() {
    let h = play(&[A.keeps(DAY), B.sets("first"), B.sets("second"), A.purges("second")]);
    check(&h, |n| {
        assert_eq!(n.read().as_deref(), Some("first"));
        assert!(n.lists("first") && !n.lists("second"));
    });
}

// spec/history.md §9 Expiry: the same of a write past its expiry.
#[test]
fn an_expired_write_is_gone() {
    let h = play(&[A.keeps(DAY), B.sets("first"), B.sets("second").expiring(HOUR), wait(2 * HOUR)]);
    check(&h, |n| {
        assert_eq!(n.read().as_deref(), Some("first"));
        assert!(n.lists("first") && !n.lists("second"));
    });
}

// spec/history.md §3: a write purged on replace is no history once it is replaced.
#[test]
fn a_write_purged_on_replace_is_no_history() {
    let h = play(&[A.keeps(DAY), B.sets("first").purged_on_replace(), B.sets("second")]);
    check(&h, |n| {
        assert_eq!(n.read().as_deref(), Some("second"));
        assert!(!n.lists("first") && n.lists("second"));
    });
}

// spec/history.md §11 Destruction: nothing of a destroyed thing reads, whoever wrote on it.
#[test]
fn a_destroyed_thing_is_gone() {
    let h = play(&[A.mints("note"), B.sets("text").on("note"), A.destroys("note")]);
    check(&h, |n| assert_eq!(n.read_on("note"), None));
}
