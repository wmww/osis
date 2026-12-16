//! What a write made through another thing is worth as each grant on its way ends and comes back
//! (spec/permissions.md §1, spec/validity.md §2): the path it states judges it, and no other.

use super::*;
use Role::*;

/// "box", `A`'s alone, which THING writes: so `B` and `C` do, through it.
fn boxed() -> Vec<Step> {
    vec![A.mints("box").its_writers_alone(), A.grants(THING, Write).on("box"), A.sets("old").on("box"), B.adds("seen").on("box")]
}

fn then(steps: &[Step]) -> Played {
    play(&[&boxed()[..], steps].concat())
}

// §2.1: a cut of any grant on the way undoes what its author had not seen, and a grant of it again gives it back.
#[test]
fn a_cut_of_any_grant_on_the_way() {
    for (cut, again) in [(A.lowers(THING, Read).on("box"), A.grants(THING, Write).on("box")), (A.removes(B), A.grants(B, Write))] {
        let away = [apart(B), B.adds("unseen").on("box"), cut, meet()];
        check(&then(&away), |n| assert_eq!(n.tags_on("box"), ["seen"]));
        check(&then(&[&away[..], &[again]].concat()), |n| assert_eq!(n.tags_on("box"), ["seen", "unseen"]));
    }
}

// §2.1, spec/permissions.md §1.4: another path, given since, upholds nothing that was not stated along it; what is
// written then states it, and outlives the first.
#[test]
fn another_path_upholds_nothing_not_stated_along_it() {
    let cut = A.lowers(THING, Read).on("box");
    let h = then(&[apart(B), B.adds("unseen").on("box"), A.grants(B, Write).on("box"), cut.clone(), meet(), B.adds("after").on("box")]);
    check(&h, |n| assert_eq!(n.tags_on("box"), ["after", "seen"]));
    let h = then(&[A.grants(B, Write).on("box"), apart(B), B.adds("by itself").on("box"), cut, meet()]);
    check(&h, |n| assert_eq!(n.tags_on("box"), ["by itself", "seen"]));
}

// §2.5 First point: a grant gives back what came after the first that gave the role, nothing before.
#[test]
fn a_grant_gives_nothing_from_before_the_first() {
    let steps = [A.posts("old"), B.posts("early").anyway(), A.grants(B, Admin)];
    check(&play(&steps), |n| assert_eq!(n.value(THING, NOTICE), Some(s("old"))));
    let gap = [A.lowers(B, Write), B.posts("in the gap").anyway()];
    check(&play(&[&steps[..], &gap].concat()), |n| assert_eq!(n.value(THING, NOTICE), Some(s("old"))));
    check(&play(&[&steps[..], &gap, &[A.grants(B, Admin)]].concat()), |n| assert_eq!(n.value(THING, NOTICE), Some(s("in the gap"))));
}

// §2.4: a witness that wrote only through the grant cut says so once it may write by another.
#[test]
fn a_witness_vouches_by_whatever_path_it_has_left() {
    let away = [apart(A), B.adds("witnessed").on("box"), A.lowers(THING, Read).on("box"), meet()];
    check(&then(&away), |n| assert_eq!(n.tags_on("box"), ["seen"]));
    check(&then(&[&away[..], &[A.grants(C, Write).on("box")]].concat()), |n| assert_eq!(n.tags_on("box"), ["seen", "witnessed"]));
}

// spec/permissions.md §1.5: a thing that ends being an actor, or is destroyed, gives no role from then on and puts
// nothing before it in question, heard or not; nothing gives it one again.
#[test]
fn a_thing_closed_gives_no_role_from_then_on() {
    let team = [A.mints("team").its_writers_alone().an_actor(), A.grants(B, Write).on("team"), A.grants(THING, Read).on("team"), A.mints("box").its_writers_alone(), A.grants(THING, Read).on("box"), A.grants("team", Write).on("box")];
    for close in [A.unmakes("team"), A.destroys("team")] {
        let h = play(&[&team[..], &[apart(B), B.adds("before").on("box"), close.clone(), B.adds("after").on("box"), meet()]].concat());
        check(&h, |n| assert_eq!(n.tags_on("box"), ["before"]));
        let h = play_allowing(&[&team[..], &[close, A.grants("team", Admin).on("box"), B.adds("late").on("box")]].concat());
        assert_eq!(h.refused.len(), 2, "{:#?}", h.refused);
    }
}

// spec/permissions.md §2.2: past its `until` a grant gives nothing, at the write's own time; renewed, it gives back
// what came after.
#[test]
fn a_grant_that_ends() {
    let timed = [A.adds("old"), A.removes(B), A.grants(B, Write).until(2 * HOUR), B.adds("in time"), wait(3 * HOUR), B.adds("too late").anyway()];
    check(&play(&timed), |n| assert_eq!(n.tags(), ["in time", "old"]));
    check(&play(&[&timed[..], &[A.grants(B, Write)]].concat()), |n| assert_eq!(n.tags(), ["in time", "old", "too late"]));
}

// spec/permissions.md §2.3 May-grant grant: one who may grant adds an actor up to its own role, and changes or
// removes none; its grant falls as any it makes unseen.
#[test]
fn one_who_may_grant() {
    let given = [A.removes(B), A.removes(C), A.grants(B, Write).who_may_grant()];
    let h = play_allowing(&[&given[..], &[B.grants(C, Admin), B.grants(C, Read), B.grants(C, Write), B.removes(C)]].concat());
    assert_eq!(h.refused.len(), 3, "{:#?}", h.refused);
    check(&h, |n| assert_eq!(n.role(C), Some(Read)));
    for (seen, role) in [(true, Some(Write)), (false, None)] {
        let granted = [B.grants(C, Write), C.adds("by C")];
        let steps = if seen { [&given[..], &granted, &[A.removes(B)]].concat() } else { [&given[..], &[apart(A)], &granted, &[A.removes(B), meet()]].concat() };
        check(&play(&steps), |n| {
            assert_eq!(n.role(C), role);
            assert_eq!(n.tags(), if seen { vec!["by C"] } else { vec![] });
        });
    }
}

// spec/wire.md §4 `Split`: one commit on two things, each reached through a holder of its own: each part is judged
// by its own path.
#[test]
fn a_commit_through_two_holders() {
    let made = ["left", "right"].into_iter().flat_map(|g| {
        let t = format!("{g} box");
        [A.mints(g).its_writers_alone().an_actor(), A.grants(B, Write).on(g), A.grants(THING, Read).on(g), A.mints(&t).under(g), A.grants(THING, Read).on(&t), A.sets(&format!("old {g}")).on(&t)]
    });
    let both = B.sets("here").on("left box").with(B.sets("there").on("right box"));
    let steps: Vec<Step> = made.chain([apart(B), both, A.removes(B).on("left"), meet()]).collect();
    check(&play(&steps), |n| assert_eq!((n.read_on("left box").as_deref(), n.read_on("right box").as_deref()), (Some("old left"), Some("there"))));
    check(&play(&[&steps[..], &[A.grants(B, Write).on("left")]].concat()), |n| assert_eq!(n.read_on("left box").as_deref(), Some("here")));
}

// spec/keys.md §12 Lost, spec/crypto.md Deleted stays deleted: who loses the last role on the way to a thing holds
// nothing of it after.
#[test]
fn a_thing_no_path_reads_any_more_goes() {
    let h = then(&[A.adds("ours").on("box"), A.removes(THING).on("box")]);
    check(&h, |n| assert!(!n.finds("ours")));
}
