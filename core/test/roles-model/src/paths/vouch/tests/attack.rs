//! A review's worlds against the two rules (notes/studies/vouching.md).

use super::*;
use play::unasked;

/// Bob and Erin revoked each other. Alice, on Erin's side, revokes Bob, which ends the fork at every node. Carol's node had
/// Bob's revoke of Erin in time: did it vouch for it, the fork would be open again. It vouches for nothing that opens one.
/// It knows of Erin's revoke of Bob, as a node takes Alice's only with the role commits of the thing that stood at hers
/// (spec/commits.md §2 Basis, Held beside).
#[test]
fn no_unasked_vouch_opens_a_fork_that_an_admin_had_ended() {
    for (b, e) in [(5, 6), (6, 5)] {
        let (mut f, g) = team(&[ALICE, BOB, CAROL, ERIN]);
        let start = f.w.commits.len();
        let m = f.w.grant(BOB, b, &[], A, ERIN, Out, &[g[3]]);
        let re = f.w.grant(ERIN, e, &[], A, BOB, Out, &[g[1]]);
        assert_eq!(at(&f, RULE, &[]).forks.len(), 1);
        let r = f.w.grant(ALICE, 8, &[], A, BOB, Out, &[g[1]]);
        let j = at(&f, RULE, &[]);
        assert!(j.forks.is_empty() && is(&f, &j, ERIN, A) == Admin && is(&f, &j, BOB, A) == Out);
        let mut by_hand = f.clone();
        by_hand.vouch(CAROL, 10, &[], A, r, &[m]);
        assert_eq!(at(&by_hand, RULE, &[]).forks.len(), 1);
        for heard in [[(b, m), (9, re), (9, r)], [(b, m), (b + 1, re), (9, r)]] {
            let (f, n) = unasked(f.clone(), start, CAROL, &heard);
            assert!(n == 0 && at(&f, RULE, &[]).forks.is_empty());
        }
    }
}
/// Erin revokes Carol and leaves out on purpose what Carol had just done. Another's node had it in time and vouches,
/// unasked: a list cannot say "I had this, and it goes".
#[test]
fn what_a_revoker_leaves_out_on_purpose_comes_back() {
    let (mut f, g) = team(&[ALICE, CAROL, ERIN]);
    let start = f.w.commits.len();
    let gm = f.w.grant(CAROL, 5, &[], A, MALLORY, Admin, &[]);
    let r = f.w.grant(ERIN, 8, &[], A, CAROL, Out, &[g[1]]);
    assert_eq!(is(&f, &at(&f, RULE, &[]), MALLORY, A), Out);
    let (f, n) = unasked(f, start, ALICE, &[(5, gm), (9, r)]);
    assert!(n == 1 && is(&f, &at(&f, RULE, &[]), MALLORY, A) == Admin);
}

/// Carol, an admin still, vouches for a revoke of Alice that Bob made up after Alice revoked him. Alice is out and Bob is in at
/// every node, whatever it trusts. She could do as much by dating back a revoke of her own.
#[test]
fn a_friend_in_good_standing_vouches_for_a_revoke_made_up() {
    let (mut f, g) = team(&[ALICE, BOB, CAROL, ERIN]);
    let gd = f.w.grant(ALICE, 5, &[], A, DAVE, Write, &[]);
    let r = f.w.grant(ALICE, 8, &[], A, BOB, Out, &[g[1]]);
    let trust = [r];
    let mut own = f.clone();
    let m = f.w.grant(BOB, 3, &[], A, ALICE, Out, &[g[0]]);
    f.vouch(CAROL, 20, &[], A, r, &[m]);
    own.w.grant(CAROL, 3, &[], A, ALICE, Out, &[g[0]]);
    for (f, t) in [(&f, &trust[..]), (&f, &[]), (&own, &trust[..]), (&own, &[])] {
        let j = at(f, RULE, t);
        assert!(j.forks.is_empty() && is(f, &j, ALICE, A) == Out && is(f, &j, BOB, A) == Admin && !j.any(gd));
    }
    // Erin revokes Carol and leaves that out. Carol's own revoke of Alice is undone at every node; of the one she vouched for
    // a fork stays, and who had heard it goes on without Alice. Erin has to revoke Bob again as well
    let n = f.w.commits.len();
    for (f, forks) in [(&f, 1), (&own, 0)] {
        let mut f = f.clone();
        let had = Vec::from_iter(at(&f, RULE, &trust).trust(&f));
        f.w.grant(ERIN, 22, &[], A, CAROL, Out, &[g[2]]);
        assert_eq!(at(&f, RULE, &[]).forks.len(), forks);
        assert_eq!(is(&f, &at(&f, RULE, &had), ALICE, A), if forks == 1 { Out } else { Admin });
        f.w.grant(ERIN, 23, &[], A, BOB, Out, &[g[1]]);
        for t in [&[][..], &had] {
            let j = at(&f, RULE, t);
            assert!(j.forks.is_empty() && is(&f, &j, ALICE, A) == Admin && j.any(gd));
        }
    }
    // and any other admin's node vouches again, unasked, for what Erin left out
    let rc = f.w.grant(ERIN, 22, &[], A, CAROL, Out, &[g[2]]);
    f.w.grant(9, 1, &[], A, MALLORY, Admin, &[]);
    let (f, wrote) = unasked(f, 4, MALLORY, &[(1, rc + 1), (5, gd), (8, r), (21, m), (21, n - 1), (23, rc)]);
    assert_eq!((wrote, is(&f, &at(&f, RULE, &[]), ALICE, A)), (1, Out));
}

/// Bob's purge of an aspect, shown to Carol alone; she revokes Bob, naming it; Alice revokes Carol, not having it. It asks for
/// a word as a grant does, so it does not count when it comes out. Erin had it in time, and hers keeps it.
#[test]
fn a_purge_kept_back_falls_with_the_friend_who_named_it() {
    let (mut f, g) = team(&[ALICE, BOB, CAROL, ERIN]);
    let purge = f.w.push(BOB, 3, &[], A, Kind::Purge { names: Names::Aspect });
    let rb = f.w.grant(CAROL, 5, &[], A, BOB, Out, &[g[1], purge]);
    let request_roles = |f: &Facts, how| judge(&f.w, &rules(how), &View::all(&f.w)).requests.get(&purge).copied().unwrap_or_default();
    assert!(request_roles(&f, RULE).admin);
    let ra = f.w.grant(ALICE, 8, &[], A, CAROL, Out, &[g[2], rb]);
    assert!(!request_roles(&f, RULE).admin && request_roles(&f, LAST).admin);
    f.vouch(ERIN, 9, &[], A, ra, &[purge]);
    assert!(request_roles(&f, RULE).admin && request_roles(&f, RULE).write);
}
/// Without a new act: Bob lets Carol in again and leaves. Each side then has Carol in and Bob out, yet the two read what Carol
/// did meanwhile apart, and the fork is open.
#[test]
fn a_grant_and_a_leave_do_not_end_a_fork() {
    let (mut f, g) = team(&[BOB, CAROL]);
    let rb = f.w.grant(BOB, 5, &[], A, CAROL, Out, &[g[1]]);
    let rc = f.w.grant(CAROL, 6, &[], A, BOB, Out, &[g[0]]);
    let gd = f.w.grant(CAROL, 7, &[], A, DAVE, Write, &[]);
    f.w.grant(BOB, 8, &[], A, CAROL, Admin, &[]);
    f.w.grant(BOB, 9, &[], A, BOB, Out, &[]);
    assert_eq!(at(&f, RULE, &[]).forks.len(), 1);
    for (t, dave) in [(rb, Out), (rc, Write)] {
        let j = at(&f, RULE, &[t]);
        assert!(j.forks.is_empty() && is(&f, &j, CAROL, A) == Admin && is(&f, &j, BOB, A) == Out && is(&f, &j, DAVE, A) == dave && j.any(gd) == (t == rc));
    }
}

/// Taking back with no new act. Bob dates his own leave to just before his revoke of Carol. It takes that revoke's ground,
/// and Carol's revoke of him strikes it: so no side holds his revoke. So the fork is over at every node, whatever it trusted, and all he did before stays. A leave of today's
/// date ends nothing, so one who revoked Carol for good reason and left later gives her nothing.
#[test]
fn a_leave_dated_before_the_revoke_takes_it_back() {
    for (b, c) in [(5, 6), (6, 5)] {
        let (mut f, g) = team(&[BOB, CAROL]);
        let before = f.w.grant(BOB, 3, &[], A, DAVE, Write, &[]);
        let rb = f.w.grant(BOB, b, &[], A, CAROL, Out, &[g[1]]);
        let rc = f.w.grant(CAROL, c, &[], A, BOB, Out, &[g[0], before]);
        let after = f.w.grant(BOB, 7, &[], A, MALLORY, Write, &[]);
        let mut late = f.clone();
        late.w.grant(BOB, 9, &[], A, BOB, Out, &[]);
        assert_eq!(at(&late, RULE, &[]).forks.len(), 1);
        f.w.grant(BOB, 4, &[], A, BOB, Out, &[]);
        assert_eq!(at(&f, Judging::Shown, &[]).forks.len(), 1);
        for t in [&[][..], &[rb], &[rc]] {
            let j = at(&f, RULE, t);
            assert!(j.forks.is_empty() && is(&f, &j, CAROL, A) == Admin && is(&f, &j, BOB, A) == Out && j.any(before) && !j.any(after), "{b} {c} {t:?}");
        }
    }
    // out by a third's revoke that names Bob's of Carol, he dates such a leave back, alone or with a revoke of Alice by Carol
    let (mut f, g) = team(&[ALICE, BOB, CAROL]);
    let rb = f.w.grant(BOB, 4, &[], A, CAROL, Out, &[g[2]]);
    f.w.grant(ALICE, 8, &[], A, BOB, Out, &[g[1], rb]);
    let trust = Vec::from_iter(at(&f, RULE, &[]).trust(&f));
    f.w.grant(BOB, 3, &[], A, BOB, Out, &[]);
    let j = at(&f, RULE, &[]);
    assert!(j.forks.is_empty() && is(&f, &j, CAROL, A) == Out && j.takes(rb));
    f.w.grant(CAROL, 3, &[], A, ALICE, Out, &[g[0]]);
    assert_eq!(at(&f, RULE, &[]).forks.len(), 1);
    let j = at(&f, RULE, &trust);
    assert!(j.forks.is_empty() && is(&f, &j, ALICE, A) == Admin && is(&f, &j, CAROL, A) == Out);
}

/// The leave is of the grant that the other revoke takes, on whatever thing, and may be dated between the two revokes. Bob, by
/// his role on A, revoked Carol from D; she, by D's role on A, revoked him from A. It needs no vouch: today's rule with the
/// clause has it too.
#[test]
fn a_leave_dated_back_on_the_thing_one_is_revoked_from() {
    for how in [RULE] {
        for (back, c, b) in [(4, 5, 7), (6, 5, 7), (4, 7, 5)] {
            let (mut f, g) = team(&[BOB]);
            f.w.grant(9, 1, &[], A, D, Admin, &[]);
            let gc = f.w.grant(9, 1, &[A], D, CAROL, Admin, &[]);
            f.w.grant(CAROL, c, &[D], A, BOB, Out, &[g[0]]);
            f.w.grant(BOB, b, &[A], D, CAROL, Out, &[gc]);
            assert_eq!(at(&f, how, &[]).forks.len(), 1);
            f.w.grant(BOB, back, &[], A, BOB, Out, &[]);
            let j = at(&f, how, &[]);
            assert!(j.forks.is_empty() && is(&f, &j, CAROL, D) == Admin && is(&f, &j, BOB, A) == Out);
        }
    }
}

/// ... and in rings of any length, for any of those in it.
#[test]
fn leaves_dated_back_settle_a_ring() {
    for n in 2..=6usize {
        let people: Vec<Thing> = (1..=n as Thing).collect();
        let (mut f, g) = team(&people);
        for k in 0..n {
            f.w.grant(people[k], 5, &[], A, people[(k + 1) % n], Out, &[g[(k + 1) % n]]);
        }
        for who in 1..1usize << n {
            let mut f = f.clone();
            (0..n).filter(|k| who >> k & 1 == 1).for_each(|k| { f.w.grant(people[k], 4, &[], A, people[k], Out, &[]); });
            let j = at(&f, RULE, &[]);
            assert!(j.forks.is_empty(), "{n} {who:b} {:?}", j.forks);
        }
    }
}
