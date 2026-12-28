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

// §2.1: a grant gives nothing from before it, neither the first nor one that follows a lowering.
#[test]
fn a_grant_gives_nothing_from_before_it() {
    let steps = [A.posts("old"), B.posts("early").anyway(), A.grants(B, Admin)];
    check(&play(&steps), |n| assert_eq!(n.value(THING, NOTICE), Some(s("old"))));
    let gap = [A.lowers(B, Write), B.posts("in the gap").anyway()];
    check(&play(&[&steps[..], &gap].concat()), |n| assert_eq!(n.value(THING, NOTICE), Some(s("old"))));
    check(&play(&[&steps[..], &gap, &[A.grants(B, Admin)]].concat()), |n| assert_eq!(n.value(THING, NOTICE), Some(s("old"))));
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

// spec/keys.md §12 Lost, spec/crypto.md Deleted stays deleted: who loses the last role on the way to a thing holds
// nothing of it after.
#[test]
fn a_thing_no_path_reads_any_more_goes() {
    let h = then(&[A.adds("ours").on("item"), A.revokes(THING).on("item")]);
    check(&h, |n| assert!(!n.finds("ours")));
}
