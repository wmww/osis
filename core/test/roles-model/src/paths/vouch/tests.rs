//! The rule of `vouch`: compared with `loops` where nobody vouches or withdraws, then its stories, each with the control
//! that fails. The searches: `small` (every small world), `later` (random worlds
//! of every kind of write), `play` (honest admins who write by the writers' rule).

use super::*;
use crate::{Findings, Rng};
use Role::{Admin, None as Out, Read, Write};

mod attack;
mod later;
mod play;
mod small;

const ALICE: Thing = 1;
const BOB: Thing = 2;
const CAROL: Thing = 3;
const DAVE: Thing = 4;
const MALLORY: Thing = 5;
const ERIN: Thing = 6;

/// The rule with neither word: what spec/validity.md §1 says today.
pub const TODAY: How = How { act: false, concede: false, ..RULE };

/// Without vouches and withdrawals this is the rule `loops` reads, whatever is held and trusted.
#[test]
#[ignore = "property"]
fn the_rule_without_the_two_words_is_the_specs_plain() {
    let rules = Rules { judging: loops::Judging::Spec, ..Rules::fixed() };
    let f = crate::family_on_every_core(6_000, 1, |seed, t: &mut Findings<String>| {
        let mut rng = Rng::thread(0x70a5, seed);
        let acts = 3 + rng.below(9);
        let w = if seed % 2 == 0 { loops::worlds::any_world(&mut rng, acts) } else { loops::worlds::mostly_removals(&mut rng, acts) };
        let w = lasting(w);
        let f = Facts { w, backs: Set::new() };
        let part: Set = f.all().iter().copied().filter(|&i| f.w.grant_class(i) && rng.below(4) > 0).collect();
        let some = View { held: part, trust: Set::new() };
        let trust = loops::stood(&f.w, &rules, &some);
        let held: Set = f.all().iter().copied().filter(|&i| f.w.grant_class(i)).collect();
        let v = View { held: held.clone(), trust: trust.clone() };
        let (there, here) = (loops::verdicts(&f.w, &rules, &v), read(&f, TODAY, &held, &trust));
        t.worlds += 1;
        t.count("open", here.forks.len() as u64);
        t.count("settled by trust", here.decided.len() as u64);
        // (an idle act has no word of its own here)
        if there.iter().any(|(i, x)| here.on.get(i) != Some(x)) || loops::stood(&f.w, &rules, &v) != here.trust(&f) {
            t.failed(vec!["differ: ".into()], &format!("seed {seed} trust {trust:?} {:?}\n{}", there.iter().filter(|(i, x)| here.on.get(i) != Some(x)).map(|(i, x)| (*i, *x, here.on.get(i).copied())).collect::<Vec<_>>(), tiny_trace(&f.w)));
        }
    });
    assert!(f.failures == 0 && f.get("open") > 100 && f.get("settled by trust") > 100, "{f:#?}");
}

/// Team A, of the founder 9, administers D; the others are admins of A since 1. Their grants, in order.
const D: Thing = T1;
fn team(of: &[Thing]) -> (Facts, Vec<Id>) {
    let mut w = World::new(&[(9, A), (A, D)]);
    let g = of.iter().map(|&p| w.grant(9, 1, &[], A, p, Admin, &[])).collect();
    (Facts { w, backs: Set::new() }, g)
}
fn at(f: &Facts, how: How, trust: &[Id]) -> Reading {
    read(f, how, &f.all(), &list(trust))
}
/// Who has which role on `on`, along any one grant.
fn is(f: &Facts, r: &Reading, who: Thing, on: Thing) -> Role {
    r.now(f, who, on)
}

/// Alice removes Bob from A, not syncing D. Carol had what he did there and says so: it stays. The founder then removes
/// Carol, not having her word; Erin, who had Bob's acts too, gives hers.
#[test]
fn a_removal_far_away_takes_what_no_admin_vouches_for() {
    let (mut f, _) = team(&[ALICE, BOB, CAROL, ERIN]);
    let gm = f.w.grant(ALICE, 2, &[A], D, MALLORY, Write, &[]);
    let gd = f.w.grant(BOB, 3, &[A], D, DAVE, Write, &[]);
    let out = f.w.grant(BOB, 4, &[A], D, MALLORY, Out, &[gm]);
    let text = f.w.content(DAVE, 5, &[], D);
    let r = f.w.grant(ALICE, 9, &[], A, BOB, Out, &[]);
    let j = at(&f, RULE, &[]);
    assert!(is(&f, &j, DAVE, D) == Out && is(&f, &j, MALLORY, D) == Write && !j.any(text));
    let v = f.vouch(CAROL, 10, &[A], D, r, &[gd, out]);
    let j = at(&f, RULE, &[]);
    assert!(is(&f, &j, DAVE, D) == Write && is(&f, &j, MALLORY, D) == Out && j.any(text) && j.forks.is_empty());
    let r2 = f.w.grant(9, 12, &[], A, CAROL, Out, &[]);
    assert_eq!(is(&f, &at(&f, RULE, &[]), DAVE, D), Out);
    assert_eq!(is(&f, &at(&f, How { falls: false, ..RULE }, &[]), DAVE, D), Write);
    let more = f.clone();
    // against the first removal, or for Carol's word against the second: one is enough
    f.vouch(ERIN, 13, &[A], D, r, &[gd, out]);
    assert_eq!(is(&f, &at(&f, RULE, &[]), DAVE, D), Write);
    let mut f = more;
    f.vouch(ERIN, 13, &[A], D, r2, &[v, gd]);
    let j = at(&f, RULE, &[]);
    assert!(is(&f, &j, DAVE, D) == Write && is(&f, &j, MALLORY, D) == Write && j.forks.is_empty());
}

/// Two remove Bob, only Alice having his grant of Dave: her node vouches against Carol's removal. No fork, no date decides.
#[test]
fn two_removals_of_one_admin_keep_what_either_had() {
    for (a, c) in [(7, 9), (9, 7)] {
        let (mut f, g) = team(&[ALICE, BOB, CAROL]);
        let gd = f.w.grant(BOB, 3, &[], A, DAVE, Write, &[]);
        f.w.grant(ALICE, a, &[], A, BOB, Out, &[g[1], gd]);
        let r = f.w.grant(CAROL, c, &[], A, BOB, Out, &[g[1]]);
        assert_eq!(is(&f, &at(&f, RULE, &[]), DAVE, A), Out);
        f.vouch(ALICE, 11, &[], A, r, &[gd]);
        let j = at(&f, RULE, &[]);
        assert!(is(&f, &j, DAVE, A) == Write && j.forks.is_empty());
    }
}

/// issues/a-grant-kept-back-and-named-counts.md: Bob's grant of Mallory was shown to Carol alone, who names it as she
/// removes him. Alice removes Carol, naming her removal and not the grant.
#[test]
fn a_grant_kept_back_and_named_by_a_friend_falls() {
    let (mut f, g) = team(&[ALICE, BOB, CAROL, ERIN]);
    let gm = f.w.grant(BOB, 3, &[], A, MALLORY, Admin, &[]);
    let rb = f.w.grant(CAROL, 5, &[], A, BOB, Out, &[g[1], gm]);
    let rc = f.w.grant(ALICE, 8, &[], A, CAROL, Out, &[g[2], rb]);
    assert_eq!(is(&f, &at(&f, TODAY, &[rb, rc]), MALLORY, A), Admin);
    for t in [&[][..], &[rb, rc]] {
        let j = at(&f, RULE, t);
        assert!(is(&f, &j, MALLORY, A) == Out && is(&f, &j, BOB, A) == Out && is(&f, &j, CAROL, A) == Out && j.forks.is_empty());
    }
    // Erin had it honestly, and says so of Alice's removal
    let mut more = f.clone();
    more.vouch(ERIN, 9, &[], A, rc, &[gm]);
    assert_eq!(is(&more, &at(&more, RULE, &[]), MALLORY, A), Admin);
    // or Alice had it
    let mut f = f.clone();
    f.w.edit(rc, |k| k.listing(list(&[g[2], rb, gm])));
    assert_eq!(is(&f, &at(&f, RULE, &[]), MALLORY, A), Admin);
}

/// Why a list names nothing that fell in its writer's reading (spec/validity.md §1.8): Alice's removal of Bob had taken his
/// grant of Mallory, and Erin's removal of Carol names that grant. Carol, out, dates back a word for it, and it counts.
#[test]
fn a_list_that_names_what_fell_keeps_a_word_dated_back() {
    for (named, then) in [(true, Admin), (false, Out)] {
        let (mut f, g) = team(&[ALICE, BOB, CAROL, ERIN]);
        let gm = f.w.grant(BOB, 3, &[], A, MALLORY, Admin, &[]);
        let rb = f.w.grant(ALICE, 5, &[], A, BOB, Out, &[g[1]]);
        f.w.grant(ERIN, 8, &[], A, CAROL, Out, [&[][..], &[gm]][named as usize]);
        f.vouch(CAROL, 6, &[], A, rb, &[gm]);
        assert_eq!(is(&f, &at(&f, RULE, &[]), MALLORY, A), then);
    }
}

/// Bob and Erin, both removed, vouch for each other's acts and words, at any dates: nothing counts.
#[test]
fn removed_friends_vouch_for_nothing() {
    for (b, e) in [(5, 7), (7, 5)] {
        for dates in 0..64 {
            let (mut f, g) = team(&[ALICE, BOB, CAROL, ERIN]);
            let day = |k: u32| 3 + 3 * (dates >> (2 * k) & 3);
            let gm = f.w.grant(BOB, 2, &[], A, MALLORY, Admin, &[]);
            let rb = f.w.grant(ALICE, b, &[], A, BOB, Out, &[g[1]]);
            let re = f.w.grant(ALICE, e, &[], A, ERIN, Out, &[g[3]]);
            let v = f.vouch(ERIN, day(0), &[], A, rb, &[gm]);
            let u = f.vouch(BOB, day(1), &[], A, re, &[v, gm]);
            f.vouch(ERIN, day(2), &[], A, rb, &[u, gm]);
            let j = at(&f, RULE, &[]);
            assert!(is(&f, &j, MALLORY, A) == Out && j.forks.is_empty());
            assert_eq!(is(&f, &at(&f, How { falls: false, ..RULE }, &[]), MALLORY, A), if day(0) > b || day(2) > b { Admin } else { Out });
        }
    }
}

/// Bob let Carol and Dave in; Alice, far away, removes him. The two vouch for each other: neither has a role to do it by.
/// It is what Bob could make up with two keys of his own. The founder's word, or either's by another path, is enough.
#[test]
fn two_whose_roles_rest_on_the_fallen_cannot_vouch_for_each_other() {
    let (mut f, _) = team(&[ALICE, BOB]);
    let gc = f.w.grant(BOB, 3, &[A], D, CAROL, Admin, &[]);
    let gd = f.w.grant(BOB, 3, &[A], D, DAVE, Admin, &[]);
    let r = f.w.grant(ALICE, 5, &[], A, BOB, Out, &[]);
    f.vouch(CAROL, 7, &[], D, r, &[gd]);
    f.vouch(DAVE, 7, &[], D, r, &[gc]);
    let j = at(&f, RULE, &[]);
    assert!(is(&f, &j, CAROL, D) == Out && is(&f, &j, DAVE, D) == Out && j.forks.is_empty());
    f.vouch(9, 8, &[A], D, r, &[gc]);
    let j = at(&f, RULE, &[]);
    assert!(is(&f, &j, CAROL, D) == Admin && is(&f, &j, DAVE, D) == Admin);
}

/// Carol removed Alice, naming her grant of Dave. Erin removes Carol unaware. Dave's word cannot keep Carol's removal: his role
/// would rest on her list, which he keeps up himself. The founder's can.
#[test]
fn a_voucher_whose_role_rests_on_the_list_it_keeps() {
    let (mut f, g) = team(&[ALICE, CAROL, ERIN]);
    let gd = f.w.grant(ALICE, 3, &[], A, DAVE, Admin, &[]);
    let rc = f.w.grant(CAROL, 5, &[], A, ALICE, Out, &[gd]);
    let re = f.w.grant(ERIN, 7, &[], A, CAROL, Out, &[]);
    for (who, stands) in [(DAVE, false), (9, true)] {
        let mut f = f.clone();
        f.vouch(who, 8, &[], A, re, &[g[0], gd, rc]);
        let j = at(&f, RULE, &[]);
        assert_eq!((j.takes(rc), j.gives(gd), j.forks.is_empty()), (stands, stands, stands), "{who}");
    }
}

/// Bob removed Mallory; Alice removes Bob unaware; Carol vouches for his removal. Mallory dates a removal of Carol back: a
/// fork at a node that takes no side, nothing at one that trusts what stood.
#[test]
fn a_contested_vouch_is_a_fork_and_trust_settles_it() {
    let (mut f, g) = team(&[ALICE, BOB, CAROL, MALLORY]);
    let m = f.w.grant(BOB, 4, &[], A, MALLORY, Out, &[g[3]]);
    let r = f.w.grant(ALICE, 6, &[], A, BOB, Out, &[g[1]]);
    f.vouch(CAROL, 7, &[], A, r, &[m]);
    let before = at(&f, RULE, &[]);
    assert!(before.forks.is_empty() && is(&f, &before, MALLORY, A) == Out);
    f.w.grant(MALLORY, 5, &[], A, CAROL, Out, &[g[2]]);
    assert_eq!(at(&f, RULE, &[]).forks.len(), 1);
    let j = read(&f, RULE, &f.all(), &before.trust(&f));
    assert!(j.forks.is_empty() && is(&f, &j, MALLORY, A) == Out && is(&f, &j, CAROL, A) == Admin);
}

/// What an honest node does not vouch for unasked. Bob and Alice removed each other: Carol's word for his would settle their
/// fork for him at every node, where nobody chose. And Bob had removed Carol and Erin when Alice, far away, removed him:
/// did each vouch for the other's removal, or for both, two honest nodes would open a fork. So one whose own role was taken by
/// what it had vouches for no taking; an admin beside them does for both.
#[test]
fn what_a_node_does_not_vouch_for() {
    let (mut f, g) = team(&[ALICE, BOB, CAROL]);
    let m = f.w.grant(BOB, 5, &[], A, ALICE, Out, &[g[0]]);
    let r = f.w.grant(ALICE, 6, &[], A, BOB, Out, &[g[1]]);
    assert_eq!(at(&f, RULE, &[]).forks.len(), 1);
    f.vouch(CAROL, 7, &[], A, r, &[m]);
    let j = at(&f, RULE, &[]);
    assert!(j.forks.is_empty() && is(&f, &j, ALICE, A) == Out && is(&f, &j, BOB, A) == Admin);
    let (mut f, _) = team(&[ALICE, BOB]);
    for p in [CAROL, ERIN] {
        f.w.grant(9, 2, &[A], D, p, Admin, &[]);
    }
    let (mc, me) = (f.w.grant(BOB, 3, &[A], D, CAROL, Out, &[]), f.w.grant(BOB, 4, &[A], D, ERIN, Out, &[]));
    let (r, both) = (f.w.grant(ALICE, 6, &[], A, BOB, Out, &[]), [mc, me]);
    for all in [false, true] {
        let mut f = f.clone();
        f.vouch(CAROL, 7, &[], D, r, if all { &both } else { &both[1..] });
        f.vouch(ERIN, 7, &[], D, r, if all { &both } else { &both[..1] });
        assert_eq!(at(&f, RULE, &[]).forks.len(), 1);
    }
    f.vouch(9, 7, &[A], D, r, &[mc, me]);
    let j = at(&f, RULE, &[]);
    assert!(j.forks.is_empty() && is(&f, &j, CAROL, D) == Out && is(&f, &j, ERIN, D) == Out);
}

/// Erin came after Bob had let Dave in, and had left again: her word gives Dave's grant back in its own place, his leave after it.
#[test]
fn a_later_admins_vouch_puts_an_act_back_in_its_place() {
    let (mut f, _) = team(&[ALICE, BOB]);
    let gd = f.w.grant(BOB, 3, &[], A, DAVE, Write, &[]);
    let text = f.w.content(DAVE, 4, &[], A);
    let l = f.w.grant(DAVE, 5, &[], A, DAVE, Out, &[]);
    let after = f.w.content(DAVE, 6, &[], A);
    f.w.grant(9, 7, &[], A, ERIN, Admin, &[]);
    let r = f.w.grant(ALICE, 8, &[], A, BOB, Out, &[]);
    f.vouch(ERIN, 9, &[], A, r, &[gd]);
    let j = at(&f, RULE, &[]);
    assert!(j.gives(gd) && j.takes(l) && j.any(text) && !j.any(after) && is(&f, &j, DAVE, A) == Out);
}

/// A vouch on D speaks for a commit's part on D, not for its part on A. (Modelled as two commits one list names.)
#[test]
fn a_vouch_speaks_for_its_own_thing_alone() {
    let (mut f, _) = team(&[ALICE, BOB]);
    f.w.grant(9, 2, &[A], D, ERIN, Admin, &[]);
    let on_a = f.w.grant(BOB, 3, &[], A, MALLORY, Admin, &[]);
    let on_d = f.w.grant(BOB, 3, &[A], D, DAVE, Write, &[]);
    let r = f.w.grant(ALICE, 8, &[], A, BOB, Out, &[]);
    f.vouch(ERIN, 9, &[], D, r, &[on_a, on_d]);
    let j = at(&f, RULE, &[]);
    assert!(is(&f, &j, MALLORY, A) == Out && is(&f, &j, DAVE, D) == Write);
    assert_eq!(is(&f, &at(&f, How { own_thing: false, ..RULE }, &[]), MALLORY, A), Admin);
}

/// Wendy writes D and is no admin of it: her word keeps a write of Bob's, and lets nobody in.
#[test]
fn a_writer_vouches_for_writes_alone() {
    let (mut f, _) = team(&[ALICE, BOB]);
    let wendy = 7;
    f.w.grant(9, 2, &[A], D, wendy, Write, &[]);
    let gm = f.w.grant(BOB, 3, &[A], D, MALLORY, Admin, &[]);
    let text = f.w.content(BOB, 4, &[A], D);
    let r = f.w.grant(ALICE, 8, &[], A, BOB, Out, &[]);
    f.vouch(wendy, 9, &[], D, r, &[gm, text]);
    let j = at(&f, RULE, &[]);
    assert!(j.any(text) && is(&f, &j, MALLORY, D) == Out);
    assert_eq!(is(&f, &at(&f, How { admins: false, ..RULE }, &[]), MALLORY, D), Admin);
}

/// A friend who left before Bob was removed dates a word to the days she was admin, naming that later removal.
#[test]
fn a_word_is_later_than_the_removal_it_is_on() {
    let (mut f, g) = team(&[ALICE, BOB, ERIN]);
    let gm = f.w.grant(BOB, 2, &[], A, MALLORY, Admin, &[]);
    f.w.grant(ERIN, 5, &[], A, ERIN, Out, &[]);
    let r = f.w.grant(ALICE, 8, &[], A, BOB, Out, &[g[1]]);
    f.vouch(ERIN, 4, &[], A, r, &[gm]);
    assert_eq!(is(&f, &at(&f, RULE, &[]), MALLORY, A), Out);
    assert_eq!(is(&f, &at(&f, How { later: false, ..RULE }, &[]), MALLORY, A), Admin);
}

/// Every kind of act a removal takes, given back by a vouch: a grant by the may-grant flag, a lowering to write, a close, a making, an act through two things, and two parts of one commit.
#[test]
fn a_vouch_keeps_every_kind_of_act() {
    let org = 7;
    let mut w = World::new(&[(9, org), (9, A), (A, D)]);
    w.grant(9, 1, &[], A, org, Admin, &[]);
    let gb = w.grant(9, 1, &[], org, BOB, Admin, &[]);
    w.grant(9, 1, &[], org, CAROL, Admin, &[]);
    w.grant(9, 1, &[], D, ERIN, Admin, &[]);
    let through = [org, A];
    let by = |w: &mut World, ts, k| w.push(BOB, ts, &through, D, k);
    let flag = by(&mut w, 3, Kind::set(DAVE, Write).may_grant());
    let less = by(&mut w, 4, Kind::set(ERIN, Write));
    let read = by(&mut w, 5, Kind::set(MALLORY, Read));
    let two = w.commit(BOB, 6, &through, D, vec![Kind::set(20, Read), Kind::set(21, Write)]);
    let made = w.push(BOB, 7, &through, D, Kind::Make);
    let flagged = w.push(DAVE, 8, &[], D, Kind::set(22, Read));
    let close = w.push(BOB, 20, &through, D, Kind::Close);
    let acts = [flag, less, read, two[0], two[1], made, close];
    let mut f = Facts { w, backs: Set::new() };
    let r = f.w.grant(9, 30, &[], org, BOB, Out, &[gb]);
    let j = at(&f, RULE, &[]);
    assert!(acts.iter().all(|&i| !j.any(i)) && !j.any(flagged) && is(&f, &j, ERIN, D) == Admin);
    f.vouch(CAROL, 31, &through, D, r, &acts);
    let j = at(&f, RULE, &[]);
    assert!(acts.iter().all(|&i| j.any(i)) && j.any(flagged) && is(&f, &j, ERIN, D) == Write && j.forks.is_empty());
    assert!(j.role(&f, (MALLORY, D), (19, 0, 0)) == Read && is(&f, &j, 21, D) == Write);
}

/// Carol was lowered to write, not removed: what she did as an admin asks for a word, what she wrote does not.
#[test]
fn a_lowering_asks_for_what_needs_more_than_it_leaves() {
    let (mut f, _) = team(&[ALICE, BOB, CAROL]);
    let gd = f.w.grant(CAROL, 3, &[], A, DAVE, Read, &[]);
    let text = f.w.content(CAROL, 4, &[], A);
    let r = f.w.grant(ALICE, 5, &[], A, CAROL, Write, &[]);
    let j = at(&f, RULE, &[]);
    assert!(!j.any(gd) && j.any(text));
    f.vouch(BOB, 6, &[], A, r, &[gd]);
    let j = at(&f, RULE, &[]);
    assert!(j.any(gd) && is(&f, &j, CAROL, A) == Write);
}

/// Yan makes M an actor and T grants M a role; Xia, offline, removes Yan from M. Today M's roles stand though the making
/// fell; where a making must stand, its team is off T until an admin of M vouches for it, and then all is as it was.
/// A making Yan dates back once removed switches M's roles on today, and does nothing there.
#[test]
fn a_making_that_falls() {
    let (m, t, yan, xia, zed) = (11, 12, 2, 3, 4);
    let stands = How { made: true, ..RULE };
    let world = |make: bool| {
        let mut w = World::new(&[(9, m), (1, t)]);
        for p in [yan, xia] {
            w.grant(9, 1, &[], m, p, Admin, &[]);
        }
        w.grant(9, 1, &[], m, zed, Write, &[]);
        let made = make.then(|| w.push(yan, 2, &[], m, Kind::Make));
        w.grant(1, 3, &[], t, m, Write, &[]);
        let text = w.content(zed, 4, &[m], t);
        let r = w.grant(xia, 6, &[], m, yan, Out, &[1]);
        (Facts { w, backs: Set::new() }, made, text, r)
    };
    let (mut f, made, text, r) = world(true);
    let made = made.unwrap();
    assert!(at(&f, RULE, &[]).any(text) && !at(&f, RULE, &[]).any(made) && !at(&f, stands, &[]).any(text));
    f.vouch(9, 7, &[], m, r, &[made]);
    assert!([RULE, stands].iter().all(|&h| at(&f, h, &[]).any(text) && at(&f, h, &[]).any(made)));
    // one made up: M was no actor, and T's grant to it gave nothing
    let (mut f, _, text, _) = world(false);
    f.w.push(yan, 2, &[], m, Kind::Make);
    assert!(at(&f, RULE, &[]).any(text) && !at(&f, stands, &[]).any(text));
}

// Withdrawing one's own removal.

/// Bob and Carol removed each other. Bob takes his back: Carol is in and Bob out at every node, whatever it trusted.
/// Controls: without the clause it stays a fork; his leave, dated back, never settled it.
#[test]
fn one_of_a_pair_concedes_everywhere() {
    for (b, c) in [(5, 6), (6, 5)] {
        let (mut f, g) = team(&[BOB, CAROL]);
        let rb = f.w.grant(BOB, b, &[], A, CAROL, Out, &[g[1]]);
        let rc = f.w.grant(CAROL, c, &[], A, BOB, Out, &[g[0]]);
        assert_eq!(at(&f, RULE, &[]).forks, [vec![rb, rc]]);
        let mut left = f.clone();
        left.w.grant(BOB, 9, &[], A, BOB, Out, &[]);
        assert_eq!(at(&left, RULE, &[]).forks.len(), 1);
        let gd = f.w.grant(BOB, 7, &[], A, DAVE, Write, &[]);
        f.withdraw(BOB, 9, &[], A, rb);
        for t in [&[][..], &[rb], &[rc]] {
            let j = at(&f, RULE, t);
            assert!(is(&f, &j, CAROL, A) == Admin && is(&f, &j, BOB, A) == Out && j.forks.is_empty() && !j.any(gd));
        }
        assert_eq!(at(&f, How { concede: false, ..RULE }, &[]).forks.len(), 1);
        // both at once: both are in
        f.withdraw(CAROL, 9, &[], A, rc);
        let j = at(&f, RULE, &[]);
        assert!(is(&f, &j, CAROL, A) == Admin && is(&f, &j, BOB, A) == Admin && j.any(gd) && j.forks.is_empty());
    }
}

/// With no fork a withdrawal undoes one's own removal: Carol is back, with all she did. Nobody else's undoes it, nor does
/// Bob's once Alice removed him without it, whatever he dates it; one she had stands.
#[test]
fn a_withdrawal_undoes_ones_own_removal() {
    let (mut f, g) = team(&[ALICE, BOB, CAROL]);
    let gd = f.w.grant(CAROL, 3, &[], A, DAVE, Write, &[]);
    let rb = f.w.grant(BOB, 5, &[], A, CAROL, Out, &[g[2]]);
    let mut other = f.clone();
    other.withdraw(ALICE, 6, &[], A, rb);
    assert_eq!(is(&other, &at(&other, RULE, &[]), CAROL, A), Out);
    assert_eq!(is(&other, &at(&other, How { own_back: false, ..RULE }, &[]), CAROL, A), Admin);
    let x = f.withdraw(BOB, 6, &[], A, rb);
    let j = at(&f, RULE, &[]);
    assert!(is(&f, &j, CAROL, A) == Admin && j.any(gd));
    let ra = f.w.grant(ALICE, 8, &[], A, BOB, Out, &[g[1], rb]);
    let j = at(&f, RULE, &[]);
    assert!(is(&f, &j, CAROL, A) == Out && is(&f, &j, BOB, A) == Out && !j.any(x));
    let mut had = f.clone();
    had.vouch(9, 9, &[], A, ra, &[x]);
    assert_eq!(is(&had, &at(&had, RULE, &[]), CAROL, A), Admin);
    f.w.edit(ra, |k| k.listing(list(&[g[1], rb, x])));
    assert_eq!(is(&f, &at(&f, RULE, &[]), CAROL, A), Admin);
}

/// Bob removed Carol, Alice then Bob, naming that. The two work together: Bob dates a withdrawal back, Carol a removal of
/// Alice. A new node is shown a fork; one that heard Alice reads as before. Control: a withdrawal that counts for having
/// ground wherever nothing else strikes puts Alice out unshown.
#[test]
fn a_pair_working_together_opens_a_fork_and_no_more() {
    let (mut f, g) = team(&[ALICE, BOB, CAROL]);
    let rb = f.w.grant(BOB, 4, &[], A, CAROL, Out, &[g[2]]);
    f.w.grant(ALICE, 8, &[], A, BOB, Out, &[g[1], rb]);
    let trust = at(&f, RULE, &[]).trust(&f);
    f.withdraw(BOB, 5, &[], A, rb);
    f.w.grant(CAROL, 3, &[], A, ALICE, Out, &[g[0]]);
    assert_eq!(at(&f, RULE, &[]).forks.len(), 1);
    let j = read(&f, RULE, &f.all(), &trust);
    assert!(j.forks.is_empty() && is(&f, &j, ALICE, A) == Admin && is(&f, &j, CAROL, A) == Out);
    let j = at(&f, How { eager: true, ..RULE }, &[]);
    assert!(j.forks.is_empty() && is(&f, &j, ALICE, A) == Out);
}

/// Dave had removed Carol as well: Bob's withdrawal leaves that standing. And one that Erin vouched for against an earlier
/// removal of Bob is still his to take back.
#[test]
fn a_withdrawal_leaves_what_others_did() {
    let (mut f, g) = team(&[BOB, CAROL, DAVE, ERIN]);
    let rb = f.w.grant(BOB, 4, &[], A, CAROL, Out, &[g[1]]);
    let rd = f.w.grant(DAVE, 5, &[], A, CAROL, Out, &[g[1]]);
    f.withdraw(BOB, 6, &[], A, rb);
    let j = at(&f, RULE, &[]);
    assert!(is(&f, &j, CAROL, A) == Out && j.takes(rd) && !j.takes(rb));
    let (mut f, g) = team(&[ALICE, BOB, CAROL, ERIN]);
    let rb = f.w.grant(BOB, 4, &[], A, CAROL, Out, &[g[2]]);
    let ra = f.w.grant(ALICE, 5, &[], A, BOB, Out, &[g[1]]);
    f.vouch(ERIN, 6, &[], A, ra, &[rb]);
    f.w.grant(ALICE, 7, &[], A, BOB, Admin, &[]);
    assert_eq!(is(&f, &at(&f, RULE, &[]), CAROL, A), Out);
    f.withdraw(BOB, 8, &[], A, rb);
    assert_eq!(is(&f, &at(&f, RULE, &[]), CAROL, A), Admin);
}

/// Rings, each removing the next: any withdrawals settle one at a node with no side, as if what was withdrawn had not
/// been done. Where a user chose, one left out by that choice turns nothing round. Controls: the clause asked before
/// trust is; the narrower one, that leaves a ring of odd length open.
#[test]
fn a_withdrawal_settles_a_ring() {
    for n in 3..=6usize {
        let people: Vec<Thing> = (1..=n as Thing).collect();
        let (mut f, g) = team(&people);
        let rs: Vec<Id> = (0..n).map(|k| f.w.grant(people[k], 5, &[], A, people[(k + 1) % n], Out, &[g[(k + 1) % n]])).collect();
        assert_eq!(at(&f, RULE, &[]).forks.len(), 1);
        for who in 1..1usize << n {
            let mut f = f.clone();
            (0..n).filter(|k| who >> k & 1 == 1).for_each(|k| { f.withdraw(people[k], 9, &[], A, rs[k]); });
            let j = at(&f, RULE, &[]);
            let less = |j: &Reading| (0..n).map(|k| is(&f, j, people[k], A)).collect::<Vec<_>>();
            assert!(j.forks.is_empty(), "{n} {who:b}");
            // it is as if only those who are in had withdrawn, and had not removed anybody
            let without: Set = f.all().iter().copied().filter(|&i| !f.backs.iter().any(|&x| j.any(x) && (i == x || on_removal(&f.w, x) == Some(i)))).collect();
            let was = read(&f, RULE, &without, &Set::new());
            assert!(was.forks.is_empty() && less(&was) == less(&j), "{n} {who:b}");
        }
        assert_eq!(at(&{ let mut f = f.clone(); f.withdraw(people[0], 9, &[], A, rs[0]); f }, How { narrow: true, ..RULE }, &[]).forks.len(), n % 2);
        if n == 3 {
            let t = choose(&f, RULE, &f.all(), &Set::new(), rs[0]);
            let chosen = read(&f, RULE, &f.all(), &t);
            assert!(chosen.forks.is_empty() && is(&f, &chosen, people[0], A) == Out && is(&f, &chosen, people[2], A) == Admin);
            f.withdraw(people[0], 9, &[], A, rs[0]);
            assert_eq!(is(&f, &read(&f, RULE, &f.all(), &t), people[2], A), Admin);
            assert_eq!(is(&f, &read(&f, How { first: true, ..RULE }, &f.all(), &t), people[2], A), Out);
        }
    }
}
