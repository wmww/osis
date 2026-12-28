//! Who vouches for what a removal's writer had not seen, and how often (spec/validity.md §1.7, §1.8).

use super::*;
use Role::*;

const VOUCHES: &str = "vouches.0";

// §1.8: each writer that had it answers, once, whatever comes after; one that had not, or has nothing to say,
// writes none.
#[test]
fn each_witness_answers_once() {
    let h = play(&[apart(A), B.adds("witnessed"), A.removes(B), meet(), C.adds("later"), C.restarts(), C.adds("last")]);
    assert_eq!(h.writers_of(VOUCHES), [C]);
    check(&h, |n| assert_eq!(n.tags(), ["last", "later", "witnessed"]));
    let h = play(&[apart(B), B.adds("unseen"), A.removes(B), meet(), C.adds("later")]);
    assert_eq!(h.writers_of(VOUCHES), []);
    let h = play(&[B.adds("seen"), A.removes(B), C.adds("later")]);
    assert_eq!(h.writers_of(VOUCHES), []);
}

// §1.8: what a node owes it works out of what it holds, so it owes it still once opened again; it writes it once it
// may.
#[test]
fn a_vouch_owed_is_owed_over_an_open() {
    let h = play(&[A.lowers(C, Read), apart(A), B.adds("witnessed"), A.removes(B), meet(), C.restarts(), A.grants(C, Write)]);
    assert_eq!(h.writers_of(VOUCHES), [C]);
    check(&h, |n| assert_eq!(n.tags(), ["witnessed"]));
}

// §1.7 Bound, §1.8: what a removal's list has no room for its writer's own vouch names.
#[test]
fn what_a_list_has_no_room_for() {
    let mut steps = vec![apart(C)];
    steps.extend((0..8).map(|i| B.adds(&format!("seen {i}"))));
    steps.extend([A.lists_at_most(120), apart(B), B.adds("unseen"), A.removes(B), meet()]);
    let h = play(&steps);
    let by = h.writers_of(VOUCHES);
    assert!(!by.is_empty() && by.iter().all(|w| *w == A), "{by:?}");
    check(&h, |n| assert_eq!(n.tags(), (0..8).map(|i| format!("seen {i}")).collect::<Vec<_>>()));
}

// §1.7: whose vouch counts, true or not: a writer, against the removal it names, for another's plain
// content, while it stands itself.
#[test]
fn whose_word_counts() {
    let late = |more: Vec<Step>| [vec![A.grants(C, Admin), apart(B), B.adds("late").with(B.sets("text")), B.adds("other"), A.removes(B), meet()], more].concat();
    let says = |more: Vec<Step>, want: &[&str]| check(&play(&late(more)), |n| assert_eq!(n.tags(), want));
    says(vec![], &[]);
    says(vec![C.vouches_for("late").anyway()], &["late"]);
    says(vec![B.vouches_for("late").anyway()], &[]);
    says(vec![A.lowers(C, Read), C.vouches_for("late").anyway()], &[]);
    says(vec![C.sets("no removal"), C.vouches_for_beside("late", "no removal").anyway()], &[]);
    // it falls with its writer, and no new grant gives a word back
    let fell = vec![apart(C), C.vouches_for("late").anyway(), A.removes(C), meet()];
    says(fell.clone(), &[]);
    says([fell, vec![A.grants(C, Write)]].concat(), &[]);
}

// §2.2, §1.7: what needed admin only an admin answers for; content beside it any writer does.
#[test]
fn an_admins_content_takes_an_admins_word() {
    for (role, notice) in [(Write, None), (Admin, Some("notice"))] {
        let mut steps = vec![A.grants(B, Admin)];
        steps.extend((role == Admin).then(|| A.grants(C, Admin)));
        steps.extend([apart(A), B.posts("notice").with(B.adds("tag")), A.removes(B), meet()]);
        let h = play(&steps);
        check(&h, |n| {
            assert_eq!(n.value(THING, NOTICE), notice.map(s));
            assert_eq!(n.tags(), ["tag"]);
        });
    }
}

// §1.7: an answer outlives a grant and another removal; what came between the two needs its own.
#[test]
fn an_answer_holds_against_its_own_removal_alone() {
    let h = play(&[apart(A), B.adds("one"), A.removes(B), meet(), A.grants(B, Write), apart(A), apart(C), B.adds("two"), A.removes(B), meet()]);
    check(&h, |n| assert_eq!(n.tags(), ["one"]));
}

// §1.7, spec/history.md §2 Holding a role: a purge by one removed since stands on the word of an admin who had it in time.
// Control: with nobody who had it, what it purged stays.
#[test]
fn a_purge_a_witness_had_stands() {
    for had in [true, false] {
        let mut steps = vec![A.grants(B, Admin), A.grants(C, Admin), A.posts("notice"), apart(A)];
        steps.extend((!had).then(|| apart(C)));
        steps.extend([B.purges("notice"), A.removes(B), meet()]);
        check(&play(&steps), |n| assert_eq!(n.value(THING, NOTICE), (!had).then(|| s("notice"))));
    }
}

// §1.7: B made C an admin, and A, who had not heard, removes B. C's own node has the grant in time, but its word would rest on
// that very grant.
#[test]
fn who_was_let_in_by_the_one_removed_has_no_word() {
    let h = play(&[A.grants(B, Admin), A.lowers(C, Read), apart(A), B.grants(C, Admin), C.adds("by c"), A.removes(B), meet()]);
    assert_eq!(h.writers_of(VOUCHES), []);
    check(&h, |n| assert_eq!(n.tags(), Vec::<String>::new()));
}
