//! What a reference holds besides a current strong in `holds.0` (spec/data-model.md §8): one in history, in a fire,
//! inside an entry or a large value; and what holds nothing.

use super::*;

#[track_caller]
fn holds(steps: Vec<Vec<Step>>, want: bool) {
    let h = play(&steps.concat());
    let at = std::panic::Location::caller();
    check(&h, |n| {
        assert_eq!(n.has("note"), want, "line {}", at.line());
        assert_eq!(n.read_on("note").as_deref(), want.then_some("text"));
    });
}

/// `A` makes "note", with text on it, held by THING alone through what `link` writes, and by no history of its
/// `holds.0`: a replaced body no snapshot covers yet holds too.
fn held_by(link: Step) -> Vec<Step> {
    vec![A.mints("shelf"), A.mints("note").on("shelf"), B.sets("text").on("note"), link, A.lets_go_of("note").on("shelf")]
}

/// The same, `link` made under setting `keep` while a strong that ends held it.
fn under(keep: Step, link: Step) -> Vec<Step> {
    [held_by(C.links("first", "note").expiring(HOUR)), vec![keep, link, wait(2 * HOUR)]].concat()
}

// Held history: a strong in a body of history holds its target while the setting says so and the body is kept. (How
// long after it leaves history turns on when a node drops it, so `check`, which compares nodes, says nothing of it.)
#[test]
fn history_holds_what_it_references_where_the_setting_says_so() {
    let gone = |keep: Step, end: Vec<Step>| vec![under(keep, C.links("k", "note").named("link")), vec![A.unlinks("k")], end];
    let keep = || A.keeps(u64::MAX).holding_targets();
    holds(gone(A.keeps(u64::MAX), vec![]), false);
    holds(gone(keep(), vec![]), true);
    holds(gone(keep(), vec![A.snapshots()]), true);
    holds(gone(keep(), vec![A.purges("link")]), false);
    holds(gone(keep(), vec![A.keeps(u64::MAX)]), false);
    // a snapshot's copy of it goes with it
    holds(vec![under(keep(), C.links("k", "note").named("link")), vec![A.snapshots(), A.purges("link")]], false);
    // in a large value, whose chunks may come after it was replaced
    holds(vec![under(keep(), C.links_in_a_large_value("k", "note")), vec![A.unlinks("k")]], true);
    // one written past its writer's role is no history
    holds(vec![under(keep(), A.lowers(C, Role::Read)), vec![C.links("k", "note").anyway()]], false);
}

// A fire is history once fired.
#[test]
fn a_fire_holds_its_target_as_history_does() {
    let called = |keep: Step, end: Vec<Step>| vec![under(keep, C.calls("note").named("call")), end];
    holds(called(A.keeps(DAY), vec![]), false);
    holds(called(A.keeps(u64::MAX).holding_targets(), vec![]), true);
    holds(called(A.keeps(DAY).holding_targets(), vec![wait(2 * DAY)]), false);
    holds(called(A.keeps(DAY).holding_targets(), vec![A.purges("call")]), false);
}

// Backlinks are of what is held: a fire's while it is, and of none of a thing gone.
#[test]
fn a_fire_is_a_backlink_while_it_is_held() {
    let shown = |end: Vec<Step>, want: &[&str]| {
        let h = play(&[vec![A.mints("note"), A.keeps(u64::MAX), C.calls("note").named("call")], end].concat());
        check(&h, |n| assert_eq!(n.backlinks("note"), want));
    };
    let [held, call] = ["holds.0", SIGNAL].map(|a| format!("{THING} {a} Strong x1"));
    shown(vec![], &[&held, &call]);
    shown(vec![A.purges("call")], &[&held]);
    shown(vec![A.revokes(C)], &[&held, &call]);
    shown(vec![A.destroys(THING)], &[]);
    // forgotten whole, with the thing it was on
    shown(vec![A.mints("shelf"), A.keeps(u64::MAX).on("shelf"), A.calls("note").on("shelf"), A.lets_go_of("shelf")], &[&held, &call]);
    shown(vec![A.purges("call"), A.lowers(C, Role::Read), C.calls("note").anyway()], &[&held]);
    // (at its writer's own node, which keeps it)
    shown(vec![A.purges("call"), A.grants(B, Role::Admin), apart(A), A.calls("note"), B.lowers(A, Role::Read), meet()], &[&held]);
}

// What counts: a strong at any depth of what a read returns, a large value's once its chunks are there.
#[test]
fn a_strong_anywhere_in_a_value_holds() {
    holds(vec![vec![A.maps("k")], held_by(C.links_inside("k", "note"))], true);
    holds(vec![held_by(C.links_in_a_large_value("k", "note"))], true);
    holds(vec![held_by(C.links_in_a_large_value("k", "note")), vec![B.unlinks("k")]], false);
    holds(vec![held_by(C.links("k", "note").expiring(HOUR)), vec![wait(2 * HOUR)]], false);
    // a snapshot carrying it ends it as well
    holds(vec![held_by(C.links("k", "note").expiring(HOUR)), vec![A.snapshots(), B.links("j", "shelf"), A.snapshots(), wait(2 * HOUR)]], false);
    // while a node holds an ephemeral value
    holds(vec![held_by(C.shows_link("note"))], true);
    holds(vec![held_by(C.shows_link("note")), vec![C.shows("nothing")]], false);
}

// One that a read hides counts for nothing: inside an entry taken out unseen, or written past its writer's role.
#[test]
fn a_strong_no_read_shows_holds_nothing() {
    let made = [A.maps("k"), A.mints("note"), B.sets("text").on("note")];
    let hidden = [apart(C), C.links_inside("k", "note"), B.unlinks("k"), meet(), A.lets_go_of("note")];
    holds(vec![made.to_vec(), hidden.to_vec()], false);
    let past = [A.lowers(C, Role::Read), C.links("j", "note").anyway(), A.lets_go_of("note")];
    holds(vec![made.to_vec(), past.to_vec()], false);
    let unseen = [apart(C), C.links("j", "note"), A.revokes(C), meet(), A.lets_go_of("note")];
    holds(vec![made.to_vec(), unseen.to_vec()], false);
}
