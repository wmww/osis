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
