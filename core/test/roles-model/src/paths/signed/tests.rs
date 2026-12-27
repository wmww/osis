//! Hand worlds of the rule of `signed`: each a story of notes/studies/removed-acts.md, with what the
//! design reads today or a control beside it; then the search.

use super::*;
use Role::{Admin, None as Out, Write};

const ALICE: Thing = 1;
const BOB: Thing = 2;
const CAROL: Thing = 3;
const DAVE: Thing = 4;
const MALLORY: Thing = 5;
const ERIN: Thing = 6;

const TODAY: Option<How> = None;
const RULE: Option<How> = Some(How::Rule);

/// Team A (made by Alice) administers D; Bob and Carol are admins of A since 1.
fn team() -> (World, Id, Id) {
    let mut w = World::new(&[(ALICE, A), (A, D)]);
    let b = w.grant(ALICE, 1, &[], A, BOB, Admin, &[]);
    let c = w.grant(ALICE, 1, &[], A, CAROL, Admin, &[]);
    (w, b, c)
}

fn read(w: &World, how: Option<How>, trust: &[Id]) -> Judged {
    judge_signed(w, &rules(how), &View::all(w).trusting(trust))
}

/// Alice removes Bob from A, syncing nothing of D. Bob had let Dave write D and removed Mallory
/// from it. Carol, who had both, signs them: Dave keeps his role and writes, Mallory stays out.
#[test]
fn a_removal_far_away_keeps_what_an_admin_of_the_thing_signs() {
    let (mut w, ..) = team();
    let gm = w.grant(ALICE, 2, &[A], D, MALLORY, Write, &[]);
    let gd = w.grant(BOB, 3, &[A], D, DAVE, Write, &[]);
    let out = w.grant(BOB, 4, &[A], D, MALLORY, Out, &[gm]);
    let text = w.content(DAVE, 5, &[], D);
    let r = w.grant(ALICE, 9, &[], A, BOB, Out, &[]);
    let before = read(&w, RULE, &[]);
    assert!(before.rd.role(DAVE, D) == Out && before.rd.role(MALLORY, D) == Write && !before.rd.valid.contains(&text));
    w.addendum(CAROL, 10, &[A], D, r, &[gd, out]);
    let j = read(&w, RULE, &[]);
    assert!(j.rd.role(DAVE, D) == Write && j.rd.role(MALLORY, D) == Out && j.rd.valid.contains(&text) && j.rd.role(BOB, A) == Out);
    assert!(j.forks().is_empty() && read(&w, TODAY, &[]).rd.role(DAVE, D) == Out);
    // Alice removes Carol too, still without D: her word goes, unless Erin, who saw it stand, adds hers
    let e = w.grant(ALICE, 2, &[A], D, ERIN, Admin, &[]);
    let r2 = w.grant(ALICE, 12, &[], A, CAROL, Out, &[]);
    assert_eq!(read(&w, RULE, &[]).rd.role(DAVE, D), Out);
    let (s1, s2) = (w.addendum(ERIN, 13, &[], D, r, &[gd, out]), w.addendum(ERIN, 13, &[], D, r2, &[gd, out]));
    let j = read(&w, RULE, &[]);
    assert!(j.rd.role(DAVE, D) == Write && j.rd.role(MALLORY, D) == Out && j.forks().is_empty());
    let _ = (e, s1, s2);
}

/// Alice and Carol each remove Bob, only Alice having his grant of Dave: one reading and no fork,
/// whichever came first. Today the one that lists less is a fork.
#[test]
fn two_removals_of_one_actor_are_no_fork() {
    for (at_a, at_c) in [(7, 9), (9, 7)] {
        let (mut w, ..) = team();
        let gd = w.grant(BOB, 3, &[], A, DAVE, Write, &[]);
        let ra = w.grant(ALICE, at_a, &[], A, BOB, Out, &[gd]);
        let rc = w.grant(CAROL, at_c, &[], A, BOB, Out, &[]);
        if at_a < at_c {
            assert_eq!(read(&w, TODAY, &[]).forks(), vec![rc]);
        }
        assert!(read(&w, RULE, &[]).forks().is_empty());
        if at_c < at_a {
            // Carol's removal is dated first: Alice, who had the grant by then, says so
            w.addendum(ALICE, 10, &[], A, rc, &[gd]);
        }
        for trust in [vec![], vec![ra], vec![rc], vec![ra, rc]] {
            assert_eq!(read(&w, RULE, &trust).rd.role(DAVE, A), Write, "{at_a} {at_c} {trust:?}");
        }
        assert!(read(&w, RULE, &[]).forks().is_empty());
    }
}

/// Bob removed Mallory, an admin; Alice, not having heard, removes Bob; Carol signs Bob's removal of
/// Mallory. Mallory dates a removal of Carol back: the same commits as where Mallory was honest and Bob's
/// key made up the rest. It is shown as a fork, one side each.
#[test]
fn a_signed_removal_its_target_contests_is_a_fork() {
    let (mut w, ..) = team();
    let gm = w.grant(ALICE, 1, &[], A, MALLORY, Admin, &[]);
    let out = w.grant(BOB, 3, &[], A, MALLORY, Out, &[gm]);
    let r = w.grant(ALICE, 9, &[], A, BOB, Out, &[]);
    let s = w.addendum(CAROL, 10, &[], A, r, &[out]);
    let j = read(&w, RULE, &[]);
    assert!(j.rd.role(MALLORY, A) == Out && j.forks().is_empty());
    let back = w.grant(MALLORY, 2, &[], A, CAROL, Out, &[]);
    assert!(!read(&w, RULE, &[]).forks().is_empty());
    // at Alice's node, trusting her own removal, Carol's word is what is contested
    let j = read(&w, RULE, &[r]);
    let signed = (0..j.w.commits.len()).find(|&i| j.w.commits[i].signed.as_ref().is_some_and(|x| x.by == s)).unwrap();
    assert!(j.forks().contains(&signed) && j.rd.role(CAROL, A) == Out && j.rd.role(MALLORY, A) == Admin);
    let held = judge(&j.w, &rules(RULE), &j.v.clone().trusting(&[r, signed]));
    assert!(held.role(CAROL, A) == Admin && held.role(MALLORY, A) == Out && !held.applied.contains(&back));
}

/// Removed Bob dates a grant back and gives it to Erin, who has not heard and then removes him
/// herself, naming it. Alice's removal came before, so Erin's list does not speak against it.
#[test]
fn a_list_does_not_speak_against_an_earlier_removal() {
    let (mut w, ..) = team();
    w.grant(ALICE, 1, &[], A, ERIN, Admin, &[]);
    let r = w.grant(ALICE, 9, &[], A, BOB, Out, &[]);
    let made_up = w.grant(BOB, 8, &[], A, MALLORY, Admin, &[]);
    w.grant(ERIN, 15, &[], A, BOB, Out, &[made_up]);
    assert_eq!(read(&w, RULE, &[r]).rd.role(MALLORY, A), Out);
    assert_eq!(read(&w, Some(How::AnyDate), &[r]).rd.role(MALLORY, A), Admin);
}

/// Bob makes Mallory admin and keeps the grant back; his friend Carol removes him, naming it.
/// Alice, who has Carol's removal and not the grant, removes both. The grant then comes out: it
/// counts today, and nobody is told.
#[test]
fn a_grant_kept_back_and_named_by_a_friend_does_not_count() {
    let (mut w, ..) = team();
    let kept_back = w.grant(BOB, 3, &[], A, MALLORY, Admin, &[]);
    let rc = w.grant(CAROL, 5, &[], A, BOB, Out, &[kept_back]);
    let r = w.grant(ALICE, 9, &[], A, CAROL, Out, &[rc]);
    let today = read(&w, TODAY, &[rc, r]);
    assert!(today.rd.role(MALLORY, A) == Admin && read(&w, TODAY, &[]).forks().is_empty());
    assert_eq!(read(&w, Some(How::Planted), &[rc, r]).rd.role(MALLORY, A), Admin);
    assert_eq!(read(&w, RULE, &[rc, r]).rd.role(MALLORY, A), Out);
    // naming the grant, as one who has it does, keeps it
    w.edit(r, |k| k.listing(list(&[rc, kept_back])));
    assert_eq!(read(&w, RULE, &[rc, r]).rd.role(MALLORY, A), Admin);
}

/// Alice removes Bob, never having had his grant of Mallory. Carol got it too late to vouch. Erin, who
/// also has it, removes Carol, naming it, and it stays fallen; Carol then dates a removal of Bob
/// back that names it.
#[test]
fn a_vouch_dated_back_does_not_count_where_only_the_act_is_named() {
    let (mut w, ..) = team();
    let ge = w.grant(ALICE, 1, &[], A, ERIN, Admin, &[]);
    let gm = w.grant(BOB, 3, &[], A, MALLORY, Admin, &[]);
    let r = w.grant(ALICE, 9, &[], A, BOB, Out, &[]);
    let rc = w.grant(CAROL, 10, &[], A, BOB, Out, &[gm]);
    let r2 = w.grant(ERIN, 12, &[], A, CAROL, Out, &[gm, rc]);
    assert_eq!(read(&w, RULE, &[r, rc, r2]).rd.role(MALLORY, A), Out);
    w.grant(CAROL, 5, &[], A, BOB, Out, &[gm]);
    assert_eq!(read(&w, RULE, &[r, rc, r2]).rd.role(MALLORY, A), Out);
    assert_eq!(read(&w, Some(How::ActNamed), &[r, rc, r2]).rd.role(MALLORY, A), Admin);
    let _ = ge;
}

/// Alice does not sync D: she names Carol's removal of Bob and none of what it
/// names on D. What Bob did there stands on the word of whoever else had it, like what Carol did.
#[test]
fn what_a_removed_admin_signed_far_away_falls_like_what_it_did() {
    let (mut w, ..) = team();
    let e = w.grant(ALICE, 1, &[A], D, ERIN, Admin, &[]);
    let gd = w.grant(BOB, 3, &[A], D, DAVE, Write, &[]);
    let rc = w.grant(CAROL, 5, &[], A, BOB, Out, &[gd]);
    assert_eq!(read(&w, RULE, &[]).rd.role(DAVE, D), Write);
    let r = w.grant(ALICE, 9, &[], A, CAROL, Out, &[rc]);
    assert_eq!((read(&w, RULE, &[]).rd.role(DAVE, D), read(&w, TODAY, &[]).rd.role(DAVE, D)), (Out, Write));
    w.addendum(ERIN, 10, &[], D, r, &[gd]);
    let j = read(&w, RULE, &[]);
    assert!(j.rd.role(DAVE, D) == Write && j.forks().is_empty() && j.acts().contains(&e));
}

/// Bob made Dave admin; Dave removes Bob, naming that grant. Were a list only its writer's word,
/// nobody could remove who added them.
#[test]
fn one_may_remove_who_added_one() {
    let (mut w, ..) = team();
    let gd = w.grant(BOB, 3, &[], A, DAVE, Admin, &[]);
    w.grant(DAVE, 9, &[], A, BOB, Out, &[gd]);
    let j = read(&w, RULE, &[]);
    assert!(j.rd.role(BOB, A) == Out && j.rd.role(DAVE, A) == Admin);
    assert_eq!(read(&w, Some(How::Word), &[]).rd.role(BOB, A), Admin);
}

/// Bob, removed, dates a grant of Mallory back to before Erin came, and Erin, his friend, removed
/// before she signs it, signs it all the same.
#[test]
fn a_signature_counts_only_while_its_voucher_could_have_done_the_act() {
    let (mut w, ..) = team();
    let made_up = w.grant(BOB, 2, &[], A, MALLORY, Admin, &[]);
    let ge = w.grant(ALICE, 5, &[], A, ERIN, Admin, &[]);
    let r = w.grant(ALICE, 9, &[], A, BOB, Out, &[]);
    let r2 = w.grant(ALICE, 11, &[], A, ERIN, Out, &[]);
    w.addendum(ERIN, 10, &[], A, r, &[made_up]);
    assert_eq!(read(&w, RULE, &[r, r2]).rd.role(MALLORY, A), Out);
    assert_eq!(read(&w, Some(How::AtSigning), &[r, r2]).rd.role(MALLORY, A), Admin);
    let _ = ge;
}

/// Erin came after Bob let Dave write. She signs from her own first day: Dave has his role from
/// then, and what he wrote before it counts too.
#[test]
fn one_who_came_later_signs_from_that_day() {
    let (mut w, ..) = team();
    let gd = w.grant(BOB, 2, &[A], D, DAVE, Write, &[]);
    let early = w.content(DAVE, 3, &[], D);
    w.grant(ALICE, 5, &[], A, ERIN, Admin, &[]);
    let r = w.grant(ALICE, 9, &[], A, BOB, Out, &[]);
    let s = w.addendum(ERIN, 10, &[A], D, r, &[gd]);
    assert_eq!(read(&w, RULE, &[]).rd.role(DAVE, D), Out);
    w.since.insert(s, 5);
    let j = read(&w, RULE, &[]);
    assert!(j.rd.role(DAVE, D) == Write && j.rd.valid.contains(&early));
    // where Dave had left before she came, he stays gone
    w.grant(DAVE, 4, &[], D, DAVE, Out, &[]);
    assert_eq!(read(&w, RULE, &[]).rd.role(DAVE, D), Out);
}

/// Nobody but Dave had Bob's grant of him: he cannot sign for himself, and falls.
#[test]
fn nobody_signs_for_their_own_role() {
    let (mut w, ..) = team();
    let gd = w.grant(BOB, 3, &[A], D, DAVE, Admin, &[]);
    let r = w.grant(ALICE, 9, &[], A, BOB, Out, &[]);
    w.addendum(DAVE, 10, &[], D, r, &[gd]);
    assert_eq!(read(&w, RULE, &[]).rd.role(DAVE, D), Out);
}

fn search(seeds: std::ops::Range<u64>, controls: u64) {
    let f = run(seeds, RULE);
    f.print("rule");
    assert!(f.failures == 0 && f.get("signatures") > 0 && f.get("hostile ends") > 0 && f.get("acts refused") > 0, "{:?}", f.fail);
    for (how, kind) in [(TODAY, "forks"), (TODAY, "kept"), (TODAY, "moved"), (Some(How::FirstAsks), "forks"), (Some(How::ListsOnly), "kept"), (Some(How::Planted), "moved"), (Some(How::AtSigning), "moved")] {
        let f = run(0..controls, how);
        f.print(&format!("{how:?}"));
        assert!(f.kinds.contains_key(kind), "{how:?} fails no {kind}: {:?}", f.kinds);
    }
}

/// The study's search: a rule nobody builds yet, so no gate runs it.
#[test]
#[ignore = "by hand"]
fn signed_acts_hold() {
    let from = crate::env_u64("SIGNED_FROM").unwrap_or(0);
    search(from..from + crate::env_u64("SIGNED_WORLDS").unwrap_or(10_000), 20_000);
}

/// World `SEED` under `HOW`, whole.
#[test]
#[ignore = "by hand"]
fn one() {
    let how = match std::env::var("HOW").as_deref() {
        Ok("today") => TODAY,
        Ok("planted") => Some(How::Planted),
        Ok("atsigning") => Some(How::AtSigning),
        _ => RULE,
    };
    let s = crate::env_u64("SEED").unwrap_or(0);
    let fails = check_play(s, &rules(how), &mut crate::Findings::default());
    let j = read(&play(s, &rules(how)).0.w, how, &[]);
    println!("{}{fails:?}", trace_acts(&j));
}

/// A hole of the design as it is, found by the search: issues/walk-open-readings.md.
/// Carol removes Mallory; Erin removes Carol, naming all she wrote. Carol then dates a leave of hers
/// back to before her removal of Mallory, and Mallory a removal of Bob to after it. A first pass
/// reads Carol gone, so Mallory's removal applies; Erin's drops the leave, Carol's removal
/// of Mallory applies again, and Mallory's verdict stands. Bob is out, and no fork is shown.
#[test]
#[ignore = "issues/walk-open-readings.md"]
fn repro_a_removal_whose_author_was_out_applies_nowhere() {
    let mut w = World::new(&[(MALLORY, A)]);
    let gb = w.grant(MALLORY, 1, &[], A, BOB, Admin, &[]);
    let gc = w.grant(MALLORY, 1, &[], A, CAROL, Admin, &[]);
    let ge = w.grant(CAROL, 10, &[], A, ERIN, Admin, &[]);
    let r = w.grant(CAROL, 21, &[], A, MALLORY, Out, &[gb, gc]);
    let r2 = w.grant(ERIN, 55, &[], A, CAROL, Out, &[gc, ge, r]);
    w.grant(CAROL, 12, &[], A, CAROL, Out, &[]);
    let x = w.grant(MALLORY, 43, &[], A, BOB, Out, &[]);
    for how in [TODAY, RULE] {
        for t in [&[][..], &[r], &[r, r2]] {
            let j = read(&w, how, t);
            assert!(j.rd.role(BOB, A) == Admin && !j.acts().contains(&x), "{how:?} {t:?}");
        }
    }
}
