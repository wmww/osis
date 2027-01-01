//! How long history keeps what was replaced (spec/history.md §1, §3, §4): by when it was replaced, under the
//! setting in force then, in whatever order either is heard.

use super::*;

// §1 Bodies and deaths: replaced by whatever replaced it first that stands: not by a write purged or fallen
// since, nor by one that ends sooner (spec/crdt.md §4.8 When).
#[test]
fn a_write_is_replaced_by_what_stands() {
    let kept = |mid: Vec<Step>, lists: bool| {
        let h = play(&[vec![A.keeps(3 * HOUR), B.sets("old")], mid, vec![wait(2 * HOUR), A.sets("last"), wait(2 * HOUR)]].concat());
        check(&h, |n| assert_eq!(n.lists("old"), lists));
    };
    kept(vec![C.sets("over")], false);
    kept(vec![C.sets("over"), A.purges("over")], true);
    kept(vec![C.sets("brief").expiring(HOUR)], true);
    kept(vec![apart(C), C.sets("unseen"), A.revokes(C), meet()], true);
}

// §4 Dated per delta: each delta of a commit is dated and kept by its own writes.
#[test]
fn each_delta_is_kept_by_its_own_writes() {
    let h = play(&[A.keeps(3 * HOUR), B.sets("in the register").with(B.puts("k", "in the map")), C.sets("over"), wait(2 * HOUR), C.puts("k", "later"), wait(2 * HOUR)]);
    check(&h, |n| assert!(!n.lists("in the register") && n.lists("in the map")));
}

// §1: a body is replaced once the last of its writes is.
#[test]
fn a_body_goes_with_the_last_of_its_writes() {
    let two = || B.puts("k", "left").with(B.puts("j", "right"));
    let h = play(&[A.keeps(3 * HOUR), two(), C.puts("k", "over"), wait(2 * HOUR), C.puts("j", "later"), wait(2 * HOUR)]);
    check(&h, |n| assert!(n.lists("left") && n.lists("right")));
    let h = play(&[A.keeps(3 * HOUR), two(), C.puts("k", "over"), C.puts("j", "later"), wait(4 * HOUR)]);
    check(&h, |n| assert!(!n.lists("left") && !n.lists("right")));
}

// §3 In force: what a setting keeps follows its own time, not when it was heard: one made in time keeps a write a
// node had let go of; one too late keeps nothing; a shorter one acts at once.
#[test]
fn a_setting_acts_from_its_own_time() {
    let start = [A.keeps(2 * HOUR), B.sets("one"), B.sets("two"), apart(A)];
    let in_time = [wait(HOUR), A.keeps(DAY), wait(3 * HOUR), meet()];
    check(&play(&[&start[..], &in_time].concat()), |n| assert!(n.lists("one")));
    let too_late = [wait(3 * HOUR), A.keeps(DAY), meet()];
    check(&play(&[&start[..], &too_late].concat()), |n| assert!(!n.lists("one")));
    let shorter = [A.keeps(MINUTE), wait(5 * MINUTE), meet()];
    check(&play(&[&start[..], &shorter].concat()), |n| assert!(!n.lists("one") && n.lists("two")));
}

// §3 Settings kept: between two settings one that keeps nothing was in force: what was replaced then is gone for
// good, though the one before it kept all.
#[test]
fn a_gap_between_two_settings() {
    let h = play(&[A.keeps(u64::MAX), B.sets("one"), B.sets("two"), A.keeps(0), B.sets("three"), B.sets("four"), A.snapshots(), A.keeps(u64::MAX), B.sets("five")]);
    check(&h, |n| assert!(n.lists("five") && ["one", "two", "three"].iter().all(|v| !n.lists(v))));
}

// §3 In force, Settings kept: a setting replaced and compacted away stays what was in force then, for what was replaced
// under it, heard then or late; and no longer than any write may be in history by it.
#[test]
fn a_setting_compacted_away_was_in_force() {
    let steps = |days: u64| [A.keeps(2 * DAY), B.sets("one"), B.sets("two"), wait(HOUR), A.keeps(5 * DAY), A.snapshots(), C.snapshots(), B.sets("three"), wait(days * DAY)];
    for (days, lists) in [(1, [true, true]), (4, [true, true]), (6, [false, false])] {
        check(&play(&steps(days)), |n| assert_eq!([n.lists("one"), n.lists("two")], lists, "{days}"));
    }
    let h = play(&[A.keeps(u64::MAX), B.sets("one"), B.sets("two"), A.keeps(HOUR), A.snapshots(), wait(2 * HOUR), A.keeps(u64::MAX), A.snapshots()]);
    check(&h, |n| assert!(!n.lists("one") && n.lists("two")));
    let none = play(&[A.keeps(u64::MAX), B.sets("one"), B.sets("two"), A.keeps(0), A.snapshots(), wait(HOUR), A.keeps(u64::MAX), A.snapshots(), B.sets("three")]);
    check(&none, |n| assert!(["one", "two"].iter().all(|v| !n.lists(v)) && n.lists("three")));
}

// spec/validity.md §2.2, spec/history.md §10: a writer's setting is none, and two admins' at one time are ordered alike.
#[test]
fn whose_setting_counts() {
    assert_eq!(play_allowing(&[B.keeps(DAY)]).refused.len(), 1);
    let h = play(&[B.keeps(DAY).anyway(), C.sets("one"), C.sets("two")]);
    check(&h, |n| assert!(!n.lists("one")));
    let h = play(&[A.grants(B, Role::Admin), apart(B), A.keeps(0), B.keeps(DAY).at_once(), meet(), C.sets("one"), C.sets("two")]);
    check(&h, |_| {});
}

// §3 Purge on replace: a write says it of itself, whatever the setting then says; a snapshot says it on.
#[test]
fn purge_on_replace_is_the_writes_own() {
    let h = play(&[A.keeps(DAY), B.sets("gone").purged_on_replace(), A.snapshots(), A.keeps(u64::MAX), C.sets("over")]);
    check(&h, |n| assert!(!n.lists("gone")));
    // covered while it stands it stays, and goes with its replacement, whatever covers that
    for after in [vec![], vec![A.snapshots()], vec![wait(2 * DAY)]] {
        let h = play(&[vec![A.keeps(u64::MAX), B.sets("a buried line").purged_on_replace(), A.snapshots(), C.sets("public")], after].concat());
        check(&h, |n| {
            assert!(!n.finds("a buried line"));
            assert!(n.lists("public"));
        });
    }
    let h = play(&[A.keeps_nothing_replaced(), C.sets("under it"), A.keeps(DAY), B.sets("last")]);
    check(&h, |n| assert!(n.lists("last") && !n.lists("under it")));
}

// §5 Covered, spec/crdt.md §4.8: covers end with what they cover: writes of many lifetimes over each other, each
// purged on replace, come to rest and read alike as each ends.
#[test]
fn covers_of_many_lifetimes_come_to_rest() {
    let w = |who: Who, v: &str, hours: u64| {
        let x = who.sets(v).purged_on_replace();
        if hours == 0 { x } else { x.expiring(hours * HOUR) }
    };
    for order in [[0, 2, 5, 3], [5, 2, 0, 3], [3, 5, 2, 0], [2, 3, 0, 5]] {
        let steps: Vec<Step> = ["first value", "second value", "third value", "fourth value"].iter().zip(order).zip([A, B, C, B]).map(|((v, h), who)| w(who, v, h)).collect();
        for hours in [0, 1, 4] {
            check(&play(&[&steps[..], &[wait(hours * HOUR + 1)]].concat()), |_| {});
        }
    }
}
