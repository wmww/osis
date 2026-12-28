//! What a node holds: what its things reach by strongs, and nothing else (spec/sync-set.md §2, §3).

use super::*;

// spec/sync-set.md §2 Node closure, §3 Release: a thing is held while a held one has a strong to it, by
// whichever way; a ring of things nothing else holds goes whole.
#[test]
fn a_thing_is_held_while_something_held_refers_to_it() {
    let made = [A.mints("page"), A.mints("note").on("page"), A.sets("text").on("note")];
    let held = |h: &Played, want: [bool; 2]| check(h, |n| assert_eq!([n.has("page"), n.has("note")], want));
    held(&play(&[&made[..], &[A.lets_go_of("page")]].concat()), [false, false]);
    held(&play(&[&made[..], &[A.holds("note"), A.lets_go_of("page")]].concat()), [false, true]);
    held(&play(&[&made[..], &[A.holds("page").on("note"), A.lets_go_of("page")]].concat()), [false, false]);
    held(&play(&[&made[..], &[A.holds("note").expiring(HOUR), A.lets_go_of("page"), wait(2 * HOUR)]].concat()), [false, false]);
}

// spec/sync-set.md §3 Release: held again, a thing is fetched again whole, however it came to go.
#[test]
fn a_thing_held_again_reads_as_before() {
    let made = [A.mints("note"), B.sets("text").on("note"), C.adds("tag").on("note")];
    let back = [A.lets_go_of("note"), wait(60 * DAY), A.holds("note"), B.adds("more").on("note")];
    check(&play(&[&made[..], &back].concat()), |n| assert_eq!(n.read_on("note").as_deref(), Some("text")));
}

// spec/history.md §12 A released thing: of a commit on two things what is on the one still held stays.
#[test]
fn a_commit_on_a_thing_let_go_keeps_its_other_parts() {
    let h = play(&[vec![A.keeps(DAY)], A.mints_shared("note"), vec![B.sets("here").with(B.sets("there").on("note")), A.lets_go_of("note"), C.sets("later")]].concat());
    check(&h, |n| assert!(n.lists("here") && !n.has("note")));
}

// spec/commits.md §4 Judged again: a write on a thing waits until the strong to it stands, here by B's vouch.
#[test]
fn a_write_on_a_thing_waits_for_the_strong_to_it() {
    let h = play(&[A.grants(C, Role::Admin), apart(C), C.mints("note").its_writers_alone(), C.sets("text").on("note"), A.revokes(C), meet()]);
    check(&h, |n| assert!(!n.has("note")));
    let h = play(&[A.grants(C, Role::Admin), apart(A), C.mints("note"), C.sets("text").on("note"), A.revokes(C), meet()]);
    check(&h, |n| assert_eq!(n.read_on("note").as_deref(), Some("text")));
}

// spec/history.md §8 Waiting parts, §9: what waits outside goes when it is purged or expires.
#[test]
fn what_waits_for_its_thing_goes_when_purged_or_expired() {
    let made = [A.mints("note"), B.sets("text").on("note").expiring(HOUR)];
    for end in [wait(2 * HOUR), A.purges("text")] {
        let h = play(&[&made[..], &[end, A.lets_go_of("note"), A.holds("note")]].concat());
        check(&h, |n| assert_eq!(n.read_on("note"), None));
    }
}

// spec/history.md §11, §12: a destroyed thing's record stays while a held one rests on it: what was minted with it,
// and what it was granted on, is written and judged as before by whoever has another way.
#[test]
fn what_was_minted_with_a_destroyed_thing_lives_on() {
    let made = [A.mints("team").its_writers_alone().an_actor(), A.grants(THING, Role::Read).on("team"), A.grants(B, Role::Write).on("team"), A.mints("child").under("team"), A.grants(THING, Role::Write).on("child")];
    let h = play(&[&made[..], &[B.sets("before").on("child"), wait(MINUTE), A.destroys("team"), wait(60 * DAY), C.sets("after").on("child")]].concat());
    check(&h, |n| assert_eq!(n.read_on("child").as_deref(), Some("after")));
}
