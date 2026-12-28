//! What a write made through another thing is worth as each grant on its way ends and comes back
//! (spec/permissions.md §1, spec/validity.md §2): the path it states judges it, and no other.

use super::*;
use Role::*;

/// "item", `A`'s alone, which THING writes: so `B` and `C` do, through it.
fn item() -> Vec<Step> {
    vec![A.mints("item").its_writers_alone(), A.grants(THING, Write).on("item"), A.sets("old").on("item"), B.adds("seen").on("item")]
}

fn then(steps: &[Step]) -> Played {
    play(&[&item()[..], steps].concat())
}

// §2.1: a cut of any grant on the way undoes what its author had not seen, and a grant of it again gives nothing back.
#[test]
fn a_cut_of_any_grant_on_the_way() {
    for (cut, again) in [(A.lowers(THING, Read).on("item"), A.grants(THING, Write).on("item")), (A.revokes(B), A.grants(B, Write))] {
        let away = [apart(B), B.adds("unseen").on("item"), cut, meet()];
        check(&then(&away), |n| assert_eq!(n.tags_on("item"), ["seen"]));
        check(&then(&[&away[..], &[again]].concat()), |n| assert_eq!(n.tags_on("item"), ["seen"]));
    }
}

// §2.1, §1.8, spec/permissions.md §1.4: another path, given since, upholds nothing that was not stated along it: what
// was falls but for a word, which its writer has by the other path. What is written then states it, and outlives the first.
#[test]
fn another_path_upholds_nothing_not_stated_along_it() {
    let cut = A.lowers(THING, Read).on("item");
    let h = then(&[apart(B), B.adds("unseen").on("item"), A.grants(B, Write).on("item"), cut.clone(), meet(), B.adds("after").on("item")]);
    check(&h, |n| assert_eq!(n.tags_on("item"), ["after", "seen", "unseen"]));
    assert_eq!(h.writers_of("vouches.0"), [B]);
    let h = then(&[A.grants(B, Write).on("item"), apart(B), B.adds("by itself").on("item"), cut, meet()]);
    check(&h, |n| assert_eq!(n.tags_on("item"), ["by itself", "seen"]));
}

// §2.1: a grant gives nothing from before it, neither the first nor one that follows a lowering.
#[test]
fn a_grant_gives_nothing_from_before_it() {
    let steps = [A.posts("old"), B.posts("early").anyway(), A.grants(B, Admin)];
    check(&play(&steps), |n| assert_eq!(n.value(THING, NOTICE), Some(s("old"))));
    let gap = [A.lowers(B, Write), B.posts("in the gap").anyway()];
    check(&play(&[&steps[..], &gap].concat()), |n| assert_eq!(n.value(THING, NOTICE), Some(s("old"))));
    check(&play(&[&steps[..], &gap, &[A.grants(B, Admin)]].concat()), |n| assert_eq!(n.value(THING, NOTICE), Some(s("old"))));
}

// §2.4: a witness that wrote only through the grant cut says so once it may write by another.
#[test]
fn a_witness_vouches_by_whatever_path_it_has_left() {
    let away = [apart(A), B.adds("witnessed").on("item"), A.lowers(THING, Read).on("item"), meet()];
    check(&then(&away), |n| assert_eq!(n.tags_on("item"), ["seen"]));
    check(&then(&[&away[..], &[A.grants(C, Write).on("item")]].concat()), |n| assert_eq!(n.tags_on("item"), ["seen", "witnessed"]));
}

// spec/permissions.md §1.5: a thing that ends being an actor, or is destroyed, gives no role from then on and puts
// nothing before it in question, heard or not; nothing gives it one again.
#[test]
fn a_thing_closed_gives_no_role_from_then_on() {
    let team = [A.mints("team").its_writers_alone().an_actor(), A.grants(B, Write).on("team"), A.grants(THING, Read).on("team"), A.mints("item").its_writers_alone(), A.grants(THING, Read).on("item"), A.grants("team", Write).on("item")];
    for close in [A.unmakes("team"), A.destroys("team")] {
        let h = play(&[&team[..], &[apart(B), B.adds("before").on("item"), close.clone(), B.adds("after").on("item"), meet()]].concat());
        check(&h, |n| assert_eq!(n.tags_on("item"), ["before"]));
        let h = play_allowing(&[&team[..], &[close, A.grants("team", Admin).on("item"), B.adds("late").on("item")]].concat());
        assert_eq!(h.refused.len(), 2, "{:#?}", h.refused);
    }
}

// spec/permissions.md §2.3 May-grant grant: one who may grant adds an actor up to its own role, and changes or
// revokes none; its grant falls as any it makes unseen.
#[test]
fn one_who_may_grant() {
    let given = [A.revokes(B), A.revokes(C), A.grants(B, Write).who_may_grant()];
    let h = play_allowing(&[&given[..], &[B.grants(C, Admin), B.grants(C, Read), B.grants(C, Write), B.revokes(C)]].concat());
    assert_eq!(h.refused.len(), 3, "{:#?}", h.refused);
    check(&h, |n| assert_eq!(n.role(C), Some(Read)));
    for (seen, role) in [(true, Some(Write)), (false, None)] {
        let granted = [B.grants(C, Write), C.adds("by C")];
        let steps = if seen { [&given[..], &granted, &[A.revokes(B)]].concat() } else { [&given[..], &[apart(A)], &granted, &[A.revokes(B), meet()]].concat() };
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
        let t = format!("{g} item");
        [A.mints(g).its_writers_alone().an_actor(), A.grants(B, Write).on(g), A.grants(THING, Read).on(g), A.mints(&t).under(g), A.grants(THING, Read).on(&t), A.sets(&format!("old {g}")).on(&t)]
    });
    let both = B.sets("here").on("left item").with(B.sets("there").on("right item"));
    let steps: Vec<Step> = made.chain([apart(B), both, A.revokes(B).on("left"), meet()]).collect();
    check(&play(&steps), |n| assert_eq!((n.read_on("left item").as_deref(), n.read_on("right item").as_deref()), (Some("old left"), Some("there"))));
}

// spec/keys.md §12 Lost, spec/crypto.md Deleted stays deleted: who loses the last role on the way to a thing holds
// nothing of it after.
#[test]
fn a_thing_no_path_reads_any_more_goes() {
    let h = then(&[A.adds("ours").on("item"), A.revokes(THING).on("item")]);
    check(&h, |n| assert!(!n.finds("ours")));
}
