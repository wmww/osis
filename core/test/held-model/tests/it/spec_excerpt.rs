//! Certificate copies excerpted per unit (held_model::excerpt; spec/sync-judgement.md §2 Copies): a
//! reader of S holding S's excerpt of each copy judges everything it reads or does exactly as with
//! whole copies; each clause of the excerpt is needed (a control without it judges otherwise).
//! Findings: issues/account-evidence-per-unit.md.
use held_model::excerpt::*;

const SEEDS: u64 = 3000;

/// The first field two readings differ in.
fn differs(a: &Seen, b: &Seen) -> Option<&'static str> {
    if a.bodies != b.bodies {
        Some("bodies")
    } else if a.t_rotations != b.t_rotations {
        Some("t_rotations")
    } else if a.t_blocked != b.t_blocked {
        Some("t_blocked")
    } else if a.a_newest != b.a_newest {
        Some("a_newest")
    } else {
        None
    }
}

/// The seeds where `rule`'s excerpt reads otherwise than whole copies, with the field.
fn failures(rule: Rule) -> Vec<(u64, &'static str)> {
    (0..SEEDS)
        .filter_map(|s| {
            let w = world(s);
            differs(&judge(&w, &w.whole()), &judge(&w, &w.excerpt(rule))).map(|f| (s, f))
        })
        .collect()
}

#[test]
fn an_excerpted_copy_judges_as_the_whole_copy() {
    let fails = failures(Rule::Spec);
    assert!(fails.is_empty(), "{} of {SEEDS} worlds read otherwise, first {:?}", fails.len(), fails.first());
    // the excerpt leaves every box out, and what it keeps decides something
    let (mut dropped, mut blocked) = (0, 0);
    for s in 0..SEEDS {
        let w = world(s);
        let (wh, ex) = (w.whole(), w.excerpt(Rule::Spec));
        let outside = |h: &Held| h.iter().filter(|(c, ak)| *ak == Ak::Secrets && w.commits.iter().any(|x| x.id == *c && x.thing != T)).count();
        assert_eq!(outside(&ex), 0, "seed {s}: an excerpt carries a secrets.0 part");
        dropped += (outside(&wh) > 0) as u64;
        blocked += !judge(&w, &ex).t_blocked.is_empty() as u64;
    }
    assert!(dropped > 0 && blocked > 0, "dropped {dropped} blocked {blocked}");
}

/// A hand world: A minted with admin node 1, T with admin A; node 1 grants node 2 read with the
/// may-grant flag; node 2 grants node 3 read (a may-grant grant: its box at A's epoch 0 names
/// node 3's keyset 0); node 3 rotates its keyset (R holds it); node 1 rotates T boxing A at epoch
/// 0. Node 2 and 3 write nothing on T, so nothing of their grants is in T's unit.
/// `admin_rotates`: an admin node 2 (granted admin) rotates A instead of node 1's T rotation
/// needing it, and nobody writing T needs node 2's grant.
fn hand(admin_rotates: bool) -> World {
    let rd = |holder, epoch, keyset| BoxAt { holder, role: Role::Read, epoch, keyset };
    let mut cs = Vec::new();
    let mut c = |id, author, thing, hops: Vec<(Id, Id)>, parts| cs.push(Commit { id, author, thing, hops, ts: id, parts });
    c(1, 1, A, vec![(1, A)], vec![Delta::Keys { keyset: 0 }, Delta::Secrets(vec![rd(1, 0, 0)])]);
    if admin_rotates {
        c(2, 1, A, vec![(1, A)], vec![Delta::Roles(vec![Grant { holder: 2, role: Some(Role::Admin), may_grant: false }]), Delta::Secrets(vec![rd(2, 0, 0)])]);
        let b = vec![rd(1, 1, 0), rd(2, 1, 0)];
        c(3, 2, A, vec![(2, A)], vec![Delta::Keys { keyset: 1 }, Delta::Secrets(b)]);
        c(4, 1, T, vec![(1, A), (A, T)], vec![Delta::Secrets(vec![rd(A, 1, 1)])]);
    } else {
        c(2, 1, A, vec![(1, A)], vec![Delta::Roles(vec![Grant { holder: 2, role: Some(Role::Read), may_grant: true }]), Delta::Secrets(vec![rd(2, 0, 0)])]);
        c(3, 2, A, vec![(2, A)], vec![Delta::Roles(vec![Grant { holder: 3, role: Some(Role::Read), may_grant: false }]), Delta::Secrets(vec![rd(3, 0, 0)])]);
        c(4, 3, 3, vec![], vec![Delta::Keys { keyset: 1 }]);
        c(5, 1, T, vec![(1, A), (A, T)], vec![Delta::Secrets(vec![rd(A, 1, 0)])]);
    }
    let known = if admin_rotates { vec![] } else { vec![4] };
    World { commits: cs, records: [(A, 1), (T, A)].into(), known }
}

#[test]
fn the_hand_worlds_read_as_whole_copies() {
    for w in [hand(false), hand(true)] {
        assert_eq!(judge(&w, &w.whole()), judge(&w, &w.excerpt(Rule::Spec)));
    }
    // node 2's rotation of A is a keyset R seals T to A at
    let w = hand(true);
    assert!(judge(&w, &w.excerpt(Rule::Spec)).a_newest == Some(1));
}

/// Evidence closed over grant-class parts only: a `keys.0` part whose author's grant
/// no other part needs is unjudgeable, so its keyset is not sealed to.
#[test]
fn a_keyset_without_its_evidence_reads_otherwise() {
    let w = hand(true);
    assert_eq!(differs(&judge(&w, &w.whole()), &judge(&w, &w.excerpt(Rule::NoPartEvidence))), Some("a_newest"));
    assert!(!failures(Rule::NoPartEvidence).is_empty(), "the control never reads otherwise at random");
}

