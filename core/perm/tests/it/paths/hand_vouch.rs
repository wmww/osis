//! Vouches and the end of a fork (spec/validity.md §1.5, §1.7), in people, each read as the model reads it, however it comes.

use super::{agree_all, all, cid, commit, every_order, made, ms, t, walk};
use osis_base::{Actor, Ak, Role as R};
use osis_perm::paths::{Commit, Delta, DeltaClass, GrantWrite, Part, PartKind, Verdict};
use osis_perm::{Frontier, Grant};
use roles_model::paths::{Id, Thing, World};
use roles_model::Role::{Admin, None as Out, Write};
use std::collections::BTreeSet;

const ALICE: Thing = 1;
const BOB: Thing = 2;
const CAROL: Thing = 3;
const DAVE: Thing = 4;
const ERIN: Thing = 5;
const FOUNDER: Thing = 9;
const ORG: Thing = 10;
const DOC: Thing = 11;

/// ORG, which administers DOC, with these its admins since 1.
fn team(of: &[Thing]) -> (World, Vec<Id>) {
    let mut w = World::new(&[(FOUNDER, ORG), (ORG, DOC)]);
    let g = of.iter().map(|&p| w.grant(FOUNDER, 1, &[], ORG, p, Admin, &[])).collect();
    (w, g)
}

/// Whether each of `of` stands at a node with no side, and at one trusting `trust`; and the open forks.
#[track_caller]
fn stand(w: &World, trust: &[Id], of: &[Id]) -> (Vec<bool>, usize) {
    agree_all(w, trust);
    let (inp, p) = walk(w, &all(w, trust));
    (of.iter().map(|i| p.applies(&inp.ids[i]) == Some(true)).collect(), p.forks().open.len())
}

// Alice revokes Bob from Org, not having his grant of Dave on Doc. Carol had it and says so. Then she is revoked too: her word
// falls with her, unless that revoke names what it is for.
#[test]
fn dave_stays_on_carols_word_and_no_longer_than_that() {
    let (mut w, _) = team(&[ALICE, BOB, CAROL]);
    let dave = w.grant(BOB, 3, &[ORG], DOC, DAVE, Write, &[]);
    let r = w.grant(ALICE, 9, &[], ORG, BOB, Out, &[]);
    assert_eq!(stand(&w, &[r], &[dave]), (vec![false], 0));
    w.vouch(CAROL, 10, &[ORG], DOC, r, &[dave]);
    assert_eq!(stand(&w, &[r], &[dave]), (vec![true], 0));
    every_order(&w);
    for (named, stands) in [(vec![], false), (vec![dave], true)] {
        let mut w = w.clone();
        w.grant(FOUNDER, 12, &[], ORG, CAROL, Out, &named);
        assert_eq!(stand(&w, &[r], &[dave]), (vec![stands], 0));
        every_order(&w);
    }
}

// Bob let Carol and Dave into Doc. Once he is revoked they vouch for each other: neither has anything else to do it by.
#[test]
fn two_let_in_by_the_revoked_one_do_not_hold_each_other_up() {
    let (mut w, _) = team(&[ALICE, BOB]);
    let (carol, dave) = (w.grant(BOB, 3, &[ORG], DOC, CAROL, Admin, &[]), w.grant(BOB, 3, &[ORG], DOC, DAVE, Admin, &[]));
    let r = w.grant(ALICE, 5, &[], ORG, BOB, Out, &[]);
    w.vouch(CAROL, 7, &[], DOC, r, &[dave]);
    w.vouch(DAVE, 7, &[], DOC, r, &[carol]);
    assert_eq!(stand(&w, &[r], &[carol, dave]), (vec![false, false], 0));
    every_order(&w);
    w.vouch(FOUNDER, 8, &[ORG], DOC, r, &[carol]);
    assert_eq!(stand(&w, &[r], &[carol, dave]), (vec![true, true], 0));
}

// Bob showed his grant of Mallory to Carol alone, who named it as she revoked him. Alice revokes Carol, naming her revoke and
// not the grant, which she never had.
#[test]
fn a_grant_kept_back_and_named_by_a_friend_falls_with_the_friend() {
    let (mut w, g) = team(&[ALICE, BOB, CAROL]);
    let mallory = w.grant(BOB, 3, &[], ORG, 6, Admin, &[]);
    let rb = w.grant(CAROL, 5, &[], ORG, BOB, Out, &[g[1], mallory]);
    let rc = w.grant(ALICE, 8, &[], ORG, CAROL, Out, &[g[2], rb]);
    assert_eq!(stand(&w, &[rb, rc], &[mallory, rb]), (vec![false, true], 0));
    every_order(&w);
}

// Bob had revoked Erin, and Alice, unaware, revokes him; Carol keeps his revoke by her word. Erin dates a revoke of Carol back:
// at a node that trusts what stood nothing moves, and one with no side is asked.
#[test]
fn a_vouch_struck_by_whom_it_keeps_out_is_a_fork() {
    let (mut w, g) = team(&[ALICE, BOB, CAROL, ERIN]);
    let out = w.grant(BOB, 4, &[], ORG, ERIN, Out, &[g[3]]);
    let r = w.grant(ALICE, 6, &[], ORG, BOB, Out, &[g[1]]);
    w.vouch(CAROL, 7, &[], ORG, r, &[out]);
    let back = w.grant(ERIN, 5, &[], ORG, CAROL, Out, &[g[2]]);
    assert_eq!(stand(&w, &[], &[out, back]), (vec![false, false], 1));
    assert_eq!(stand(&w, &[out, r], &[out, back]), (vec![true, false], 0));
    every_order(&w);
}

// Bob and Carol revoked each other. Bob gives way by a leave dated before his revoke: at every node, whatever it trusted but his
// revoke and leave defended together, Carol is in, he is out, and there is no fork. A leave dated today ends nothing.
#[test]
fn a_leave_dated_before_ones_own_revoke_ends_the_fork() {
    for (day, forks) in [(4, 0), (20, 1)] {
        let (mut w, g) = team(&[ALICE, BOB, CAROL]);
        let (by_carol, by_bob) = (w.grant(CAROL, 5, &[], ORG, BOB, Out, &[g[1]]), w.grant(BOB, 6, &[], ORG, CAROL, Out, &[g[2]]));
        assert_eq!(stand(&w, &[], &[]).1, 1);
        w.grant(BOB, day, &[], ORG, BOB, Out, &[]);
        assert_eq!(stand(&w, &[], &[by_carol, by_bob]), (vec![forks == 0, false], forks));
        assert_eq!(stand(&w, &[by_carol], &[by_carol, by_bob]).0, [true, false]);
        assert_eq!(stand(&w, &[by_bob], &[by_carol, by_bob]).0, [forks == 0, forks == 1], "{day}");
        every_order(&w);
    }
}

// A ring of k, each having revoked the next: whoever gives way ends it for all.
#[test]
fn one_leave_ends_a_ring() {
    for k in 2..6 {
        let ring: Vec<Thing> = (20..20 + k).collect();
        let (mut w, g) = team(&ring);
        let next = |i: usize| (i + 1) % ring.len();
        let rs: Vec<Id> = (0..ring.len()).map(|i| w.grant(ring[i], 5 + i as u32, &[], ORG, ring[next(i)], Out, &[g[next(i)]])).collect();
        assert_eq!(stand(&w, &[], &[]).1, 1);
        w.grant(ring[0], 4, &[], ORG, ring[0], Out, &[]);
        let (on, forks) = stand(&w, &[], &rs);
        // the first falls, so the second stands, and so on in turn
        assert_eq!((on, forks), ((0..ring.len()).map(|i| i % 2 == 1).collect(), 0));
    }
}

// issues/a-vouch-dated-back-settles-a-fork.md: Carol revoked Dave, which reached no other admin but Alice. Bob revokes Carol, not
// having it, so Dave is in again, and revokes Alice. She dates back a vouch for Carol's revoke. A node that trusted that, and
// hears all three at once, reads Dave out and Alice in, and asks nobody. It lists the fork; one that had heard Bob first does
// not move, and one with no side is asked.
#[test]
fn a_vouch_dated_back_is_listed_and_moves_none_who_heard() {
    let (w, [dave, carol, alice]) = vouched_late();
    assert_eq!(walk(&w, &all(&w, &[dave])).1.forks().settled.len(), 1);
    assert_eq!(stand(&w, &[carol, alice], &[dave, carol, alice]), (vec![false, true, true], 0));
    assert_eq!(stand(&w, &[], &[dave, carol, alice]), (vec![false, true, false], 1));
}

#[test]
#[ignore = "issues/a-vouch-dated-back-settles-a-fork.md"]
fn repro_a_vouch_dated_back_moves_no_reading_unasked() {
    let (w, [dave, carol, alice]) = vouched_late();
    let (on, forks) = stand(&w, &[dave], &[dave, carol, alice]);
    assert!(forks == 1 || on == [false, true, true], "{on:?}");
}

/// The revokes of Dave, Carol and Alice, and Alice's vouch.
fn vouched_late() -> (World, [Id; 3]) {
    let (mut w, _) = team(&[ALICE, BOB, CAROL, DAVE]);
    let dave = w.grant(CAROL, 4, &[], ORG, DAVE, Out, &[]);
    let carol = w.grant(BOB, 24, &[], ORG, CAROL, Out, &[]);
    let alice = w.grant(DAVE, 39, &[], ORG, ALICE, Out, &[]);
    w.vouch(ALICE, 30, &[], ORG, carol, &[dave]);
    (w, [dave, carol, alice])
}

// issues/vouches-open-forks-unasked.md: Bob, by Org, revoked Carol from Doc, and she Org from Doc. Alice ends that by revoking Bob
// from Org. Frank's node had Bob's revoke alone.
#[test]
#[ignore = "issues/vouches-open-forks-unasked.md"]
fn repro_a_vouch_opens_no_fork_that_was_ended() {
    const FRANK: Thing = 6;
    let (mut w, g) = team(&[ALICE, BOB]);
    for p in [CAROL, FRANK] {
        w.grant(FOUNDER, 2, &[ORG], DOC, p, Admin, &[]);
    }
    let by_bob = w.grant(BOB, 5, &[ORG], DOC, CAROL, Out, &[]);
    w.grant(CAROL, 6, &[], DOC, ORG, Out, &(0..by_bob).collect::<Vec<_>>());
    assert_eq!(stand(&w, &[], &[]).1, 1);
    let end = w.grant(ALICE, 9, &[], ORG, BOB, Out, &g);
    assert_eq!(stand(&w, &[], &[]).1, 0);
    w.vouch(FRANK, 10, &[], DOC, end, &[by_bob]);
    assert_eq!(stand(&w, &[], &[]).1, 0);
}

// issues/vouches-open-forks-unasked.md: Bob revoked Carol and Erin from Doc; each had his revoke of the other alone.
#[test]
#[ignore = "issues/vouches-open-forks-unasked.md"]
fn repro_two_vouches_open_no_fork() {
    let (mut w, _) = team(&[ALICE, BOB]);
    for p in [CAROL, ERIN] {
        w.grant(FOUNDER, 2, &[ORG], DOC, p, Admin, &[]);
    }
    let [carol, erin] = [CAROL, ERIN].map(|p| w.grant(BOB, 3, &[ORG], DOC, p, Out, &[]));
    let r = w.grant(ALICE, 6, &[], ORG, BOB, Out, &[]);
    w.vouch(CAROL, 7, &[], DOC, r, &[erin]);
    w.vouch(ERIN, 7, &[], DOC, r, &[carol]);
    assert_eq!(stand(&w, &[], &[]).1, 0);
}

// issues/what-a-revoke-leaves-out-comes-back.md: Erin had Carol's grant of Mallory and left it out; Dave had it too.
#[test]
#[ignore = "issues/what-a-revoke-leaves-out-comes-back.md"]
fn repro_what_a_revoke_leaves_out_on_purpose_falls() {
    let (mut w, _) = team(&[CAROL, DAVE, ERIN]);
    let mallory = w.grant(CAROL, 3, &[], ORG, 6, Admin, &[]);
    let r = w.grant(ERIN, 5, &[], ORG, CAROL, Out, &[]);
    w.vouch(DAVE, 6, &[], ORG, r, &[mallory]);
    assert_eq!(stand(&w, &[], &[mallory]).0, [false]);
}

// spec/validity.md §1.5, 1: Carol lowers the founder, naming whom he had let in. Dave, unaware, revokes her, and Bob vouches for her
// lowering and not for his own grant, which her list names. Where that lowering is chosen, his grant would stand just where it
// falls, and there is nothing left to choose. It falls, and nothing is pending.
#[test]
fn a_loop_with_no_taking_falls() {
    let (mut w, g) = team(&[BOB, CAROL, DAVE]);
    let lowers = w.grant(CAROL, 3, &[], ORG, FOUNDER, Write, &g);
    let r = w.grant(DAVE, 12, &[], ORG, CAROL, Out, &[]);
    w.vouch(BOB, 13, &[], ORG, r, &[g[1], g[2], lowers]);
    assert_eq!(stand(&w, &[r, lowers], &[r, lowers, g[0], g[1], g[2]]), (vec![true, true, false, true, true], 0));
    every_order(&w);
}

fn put(id: u64, at: u64, by: u32, kind: PartKind) -> Commit {
    commit(id, ms(at), by, vec![Part { on: t(10), path: vec![], direct: 0, kind }])
}

// k revokes and vouches that all name one act: whether it stands is asked of each word once (spec/validity.md §1.7).
#[test]
fn each_word_is_asked_once() {
    let ids = |l: &[u64]| Frontier::new(l.iter().map(|&i| cid(i)));
    let grant = |whom: u32, role: Option<R>, list: Option<&[u64]>| PartKind::Grant(GrantWrite { actor: Actor::Thing(t(whom)), value: role.map(Grant::new), frontier: list.map(ids) });
    let cost = |k: u64| {
        let recs = super::hand_records([(t(10), t(1))]);
        let mut cs = vec![put(1, 1, 1, grant(2, Some(R::Admin), None)), put(2, 2, 2, grant(3, Some(R::Write), None))];
        for i in 0..k {
            cs.push(put(10 + 3 * i, 10 + 3 * i, 1, grant(2, None, Some(&[2]))));
            cs.push(put(11 + 3 * i, 11 + 3 * i, 1, grant(4, None, Some(&[2]))));
            let of = Delta { aspect: Ak::new("vouches.0").unwrap(), needs: R::Write, purge_author: 0, class: DeltaClass::Vouch { of: cid(10), list: ids(&[2]) } };
            cs.push(put(12 + 3 * i, 12 + 3 * i, 4, PartKind::Delta(of)));
        }
        let p = made::evaluate(&recs, BTreeSet::new(), &cs);
        assert_eq!(p.verdicts(false)[&osis_perm::WriteId(cid(2), 0)][0], Some(Verdict::Stands));
        let mut p = p;
        let was = osis_perm::commits_walked();
        p.add(&[put(9_999_999, 9_999, 1, grant(2, None, Some(&[2])))]);
        osis_perm::commits_walked() - was
    };
    let [few, many] = [10, 100].map(cost);
    println!("{few}, {many}");
    assert!(many <= 12 * few, "{few} beside 10, {many} beside 100");
}
