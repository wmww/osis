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

// spec/history.md §9 Expiry: each delta of a commit ends alone, at its own time; what it had
// replaced reads again, in a snapshot too.
#[test]
fn each_delta_of_a_commit_ends_alone() {
    let mixed = || B.sets("soon").expiring(HOUR).with(B.puts("k", "late").expiring(3 * HOUR)).with(B.adds("never"));
    for hours in [0, 2, 4] {
        let h = play(&[A.keeps(DAY), C.sets("under"), mixed(), C.snapshots(), wait(hours * HOUR + 1)]);
        check(&h, |n| {
            assert_eq!(n.read().as_deref(), Some(if hours < 1 { "soon" } else { "under" }));
            assert_eq!(n.value(THING, ITEMS).is_some(), hours < 3);
            assert_eq!(n.tags(), ["never"]);
        });
    }
}

// spec/history.md §3 Defaults of a write: what a write does not say comes from the setting its own
// commit writes, else from the one held; neither touches writes made before it, nor the setting.
#[test]
fn a_write_takes_its_defaults_from_its_own_setting() {
    let h = play(&[A.puts("k", "before"), A.sets("one").with(A.ends_writes_after(HOUR)), B.adds("tag"), B.types(0, "kept").lasting(), wait(2 * HOUR), B.sets("two")]);
    check(&h, |n| {
        assert_eq!(n.read().as_deref(), Some("two"));
        assert!(n.value(THING, ITEMS).is_some() && n.tags().is_empty());
        assert_eq!(n.text(), "kept");
    });
    check(&play(&[A.sets("one").with(A.ends_writes_after(HOUR)), wait(2 * HOUR)]), |n| assert_eq!(n.read(), None));
    // purge on replace alike: `check` finds "one" in no store
    let h = play(&[A.keeps(DAY), A.sets("one").with(A.keeps_nothing_replaced()), B.sets("two")]);
    check(&h, |n| assert!(!n.lists("one")));
    // a fire alike: the setting held would keep none
    check(&play(&[A.fires("ping").with(A.keeps(DAY))]), |n| assert!(n.lists("ping")));
}

// spec/history.md §14 Undo expiry: each delta of an undo ends with what it writes back.
#[test]
fn an_undo_gives_each_delta_its_own_expiry() {
    let over = C.sets("over").with(C.puts("k", "over it"));
    let h = play(&[A.keeps(DAY), B.sets("brief").expiring(3 * HOUR), B.puts("k", "stays"), over, A.undoes("over"), wait(HOUR)]);
    check(&h, |n| assert_eq!(n.read().as_deref(), Some("brief")));
    let h = play(&[A.keeps(DAY), B.sets("brief").expiring(3 * HOUR), B.puts("k", "stays"), C.sets("over").with(C.puts("k", "over it")), A.undoes("over"), wait(4 * HOUR)]);
    check(&h, |n| {
        // as if the undo of the register had never been made
        assert_eq!(n.read().as_deref(), Some("over"));
        assert!(n.value(THING, ITEMS).is_some_and(|v| format!("{v:?}").contains("stays")));
    });
}

// spec/history.md §3: a write purged on replace is history while nothing replaces it, whatever covers it, and none after.
#[test]
fn a_write_purged_on_replace_is_history_while_it_stands() {
    let first = || vec![A.keeps(DAY), B.sets("first").purged_on_replace()];
    for h in [play(&first()), play(&[first(), vec![A.snapshots()]].concat())] {
        check(&h, |n| assert!(n.lists("first")));
    }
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
