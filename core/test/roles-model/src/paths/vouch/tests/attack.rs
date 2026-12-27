//! A review's worlds against the two rules (notes/studies/vouching.md).

use super::*;
use play::unasked;

/// Bob and Erin removed each other. Alice, on Erin's side, removes Bob, which ends the fork at every node. Carol's node had
/// Bob's removal of Erin and has not heard Erin's of him: it vouches for Bob's, unasked, and the fork is open again.
/// Had it heard both, it would not.
#[test]
fn an_unasked_vouch_opens_a_fork_that_an_admin_had_ended() {
    for (b, e) in [(5, 6), (6, 5)] {
        let (mut f, g) = team(&[ALICE, BOB, CAROL, ERIN]);
        let start = f.w.commits.len();
        let m = f.w.grant(BOB, b, &[], A, ERIN, Out, &[g[3]]);
        let re = f.w.grant(ERIN, e, &[], A, BOB, Out, &[g[1]]);
        assert_eq!(at(&f, RULE, &[]).forks.len(), 1);
        let r = f.w.grant(ALICE, 8, &[], A, BOB, Out, &[g[1]]);
        let j = at(&f, RULE, &[]);
        assert!(j.forks.is_empty() && is(&f, &j, ERIN, A) == Admin && is(&f, &j, BOB, A) == Out);
        let trust = Vec::from_iter(j.trust(&f));
        let (both, n) = unasked(f.clone(), start, CAROL, &[(b, m), (7, re), (9, r)]);
        assert!(n == 0 && at(&both, RULE, &[]).forks.is_empty());
        let (f, n) = unasked(f, start, CAROL, &[(b, m), (9, r)]);
        assert_eq!(n, 1);
        assert_eq!(at(&f, RULE, &[]).forks.len(), 1);
        let j = at(&f, RULE, &trust);
        assert!(j.forks.is_empty() && is(&f, &j, ERIN, A) == Admin);
    }
}

/// Erin removes Carol and leaves out on purpose what Carol had just done. Another's node had it in time and vouches,
/// unasked: a list cannot say "I had this, and it goes".
#[test]
fn what_a_remover_leaves_out_on_purpose_comes_back() {
    let (mut f, g) = team(&[ALICE, CAROL, ERIN]);
    let start = f.w.commits.len();
    let gm = f.w.grant(CAROL, 5, &[], A, MALLORY, Admin, &[]);
    let r = f.w.grant(ERIN, 8, &[], A, CAROL, Out, &[g[1]]);
    assert_eq!(is(&f, &at(&f, RULE, &[]), MALLORY, A), Out);
    let (f, n) = unasked(f, start, ALICE, &[(5, gm), (9, r)]);
    assert!(n == 1 && is(&f, &at(&f, RULE, &[]), MALLORY, A) == Admin);
}

/// Carol, an admin still, vouches for a removal of Alice that Bob made up after Alice removed him. Alice is out and Bob is in at
/// every node, whatever it trusts. She could do as much by dating back a removal of her own.
#[test]
fn a_friend_in_good_standing_vouches_for_a_removal_made_up() {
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
    // Erin removes Carol and leaves that out. Carol's own removal of Alice is undone at every node; of the one she vouched for
    // a fork stays, and who had heard it goes on without Alice. Erin has to remove Bob again as well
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

/// Bob's purge of an aspect, shown to Carol alone; she removes Bob, naming it; Alice removes Carol, not having it. As the study
/// advises for content (its list for good) it counts when it comes out, and a purge cannot be taken back.
#[test]
fn a_purge_kept_back_counts_where_lists_keep_content_for_good() {
    let (mut f, g) = team(&[ALICE, BOB, CAROL]);
    let purge = f.w.content(BOB, 3, &[], A);
    let rb = f.w.grant(CAROL, 5, &[], A, BOB, Out, &[g[1], purge]);
    f.w.grant(ALICE, 8, &[], A, CAROL, Out, &[g[2], rb]);
    assert!(!at(&f, RULE, &[]).any(purge));
    assert!(at(&f, How { content: false, ..RULE }, &[]).any(purge));
}

/// Bob removed Carol. Out, she removed Alice, which counted for nothing. A year later he takes his removal back: all she did
/// while out counts from its date. Alice is out with all she did since, no fork, whatever a node trusts. A plain grant to
/// Carol brings none of it back.
#[test]
fn taking_back_gives_what_was_done_while_out() {
    let (mut f, g) = team(&[ALICE, BOB, CAROL]);
    let rb = f.w.grant(BOB, 5, &[], A, CAROL, Out, &[g[2]]);
    f.w.grant(CAROL, 6, &[], A, ALICE, Out, &[g[0]]);
    let gd = f.w.grant(ALICE, 7, &[], A, DAVE, Write, &[]);
    let trust = Vec::from_iter(at(&f, RULE, &[]).trust(&f));
    let mut again = f.clone();
    f.withdraw(BOB, 30, &[], A, rb);
    for t in [&[][..], &trust] {
        let j = at(&f, RULE, t);
        assert!(j.forks.is_empty() && is(&f, &j, ALICE, A) == Out && !j.any(gd));
    }
    again.w.grant(BOB, 30, &[], A, CAROL, Admin, &[]);
    let j = at(&again, RULE, &trust);
    assert!(is(&again, &j, ALICE, A) == Admin && is(&again, &j, CAROL, A) == Admin && j.any(gd));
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

/// Taking back with no new act. Bob dates his own leave to just before his removal of Carol. It takes that removal's ground,
/// and Carol's removal of him strikes it: so no side holds his removal. Where the clause of loops speaks of any such removal,
/// not of withdrawn ones, the fork is over at every node, whatever it trusted, and all he did before stays. A leave of today's
/// date ends nothing, so one who removed Carol for good reason and left later gives her nothing.
#[test]
fn a_leave_dated_before_the_removal_takes_it_back() {
    let any = How { any: true, ..RULE };
    for (b, c) in [(5, 6), (6, 5)] {
        let (mut f, g) = team(&[BOB, CAROL]);
        let before = f.w.grant(BOB, 3, &[], A, DAVE, Write, &[]);
        let rb = f.w.grant(BOB, b, &[], A, CAROL, Out, &[g[1]]);
        let rc = f.w.grant(CAROL, c, &[], A, BOB, Out, &[g[0], before]);
        let after = f.w.grant(BOB, 7, &[], A, MALLORY, Write, &[]);
        let mut late = f.clone();
        late.w.grant(BOB, 9, &[], A, BOB, Out, &[]);
        assert_eq!(at(&late, any, &[]).forks.len(), 1);
        f.w.grant(BOB, 4, &[], A, BOB, Out, &[]);
        assert_eq!(at(&f, RULE, &[]).forks.len(), 1);
        for t in [&[][..], &[rb], &[rc]] {
            let j = at(&f, any, t);
            assert!(j.forks.is_empty() && is(&f, &j, CAROL, A) == Admin && is(&f, &j, BOB, A) == Out && j.any(before) && !j.any(after), "{b} {c} {t:?}");
        }
    }
    // out by a third's removal that names Bob's of Carol, he dates such a leave back, alone or with a removal of Alice by Carol
    let (mut f, g) = team(&[ALICE, BOB, CAROL]);
    let rb = f.w.grant(BOB, 4, &[], A, CAROL, Out, &[g[2]]);
    f.w.grant(ALICE, 8, &[], A, BOB, Out, &[g[1], rb]);
    let trust = Vec::from_iter(at(&f, any, &[]).trust(&f));
    f.w.grant(BOB, 3, &[], A, BOB, Out, &[]);
    let j = at(&f, any, &[]);
    assert!(j.forks.is_empty() && is(&f, &j, CAROL, A) == Out && j.takes(rb));
    f.w.grant(CAROL, 3, &[], A, ALICE, Out, &[g[0]]);
    assert_eq!(at(&f, any, &[]).forks.len(), 1);
    let j = at(&f, any, &trust);
    assert!(j.forks.is_empty() && is(&f, &j, ALICE, A) == Admin && is(&f, &j, CAROL, A) == Out);
}

/// The leave is of the grant that the other removal takes, on whatever thing, and may be dated between the two removals. Bob, by
/// his role on A, removed Carol from D; she, by D's role on A, removed him from A. It needs no vouch: today's rule with the
/// clause has it too.
#[test]
fn a_leave_dated_back_on_the_thing_one_is_removed_from() {
    for how in [How { any: true, ..RULE }, How { any: true, act: false, ..RULE }] {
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
    let any = How { any: true, ..RULE };
    for n in 2..=6usize {
        let people: Vec<Thing> = (1..=n as Thing).collect();
        let (mut f, g) = team(&people);
        for k in 0..n {
            f.w.grant(people[k], 5, &[], A, people[(k + 1) % n], Out, &[g[(k + 1) % n]]);
        }
        for who in 1..1usize << n {
            let mut f = f.clone();
            (0..n).filter(|k| who >> k & 1 == 1).for_each(|k| { f.w.grant(people[k], 4, &[], A, people[k], Out, &[]); });
            let j = at(&f, any, &[]);
            assert!(j.forks.is_empty(), "{n} {who:b} {:?}", j.forks);
        }
    }
}
