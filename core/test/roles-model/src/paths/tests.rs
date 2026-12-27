//! Hand worlds: the minimal one of each property, then the searches at small size. A `repro_*`
//! is an open finding of notes/reference-models.md (roles-model paths), disabled on its issue.

use super::signed::{could, Could};
use super::*;
use Role::{Admin, None as Gone, Write};

/// A with H (mint), X and B paired by H at 1.
fn paired() -> (World, Id, Id) {
    let mut w = account();
    let gx = w.grant(H, 1, &[], A, X, Admin, &[]);
    let gb = w.grant(H, 1, &[], A, B, Admin, &[]);
    (w, gx, gb)
}

fn design(w: &World, trust: &[Id]) -> Reading {
    judge(w, &Rules::design(), &View::all(w).trusting(trust))
}

fn with(w: &World, trust: &[Id], f: impl Fn(&mut Rules)) -> Reading {
    let mut r = Rules::design();
    f(&mut r);
    judge(w, &r, &View::all(w).trusting(trust))
}

// ---- Safety and liveness: what holds ----

/// Removed node, steps 1-3 and 8 (notes/accounts.md).
#[test]
fn a_write_the_remover_or_a_writer_received_shows_a_later_one_does_not() {
    let (mut w, ..) = paired();
    let listed = w.content(X, 3, &[A], T1);
    let witnessed = w.content(X, 4, &[A], T1);
    let unseen = w.content(X, 4, &[A, ORG], T2);
    let backdated = w.content(X, 5, &[A], T1);
    let r = w.grant(H, 6, &[], A, X, Gone, &[listed]);
    let ad = w.addendum(B, 7, &[A], T1, r, &[witnessed]);
    let after = w.content(X, 8, &[A], T1);
    let honest = w.content(B, 8, &[A, ORG], T2);
    let rd = design(&w, &[r]);
    assert_eq!(rd.valid, Set::from([listed, witnessed, ad, honest]));
    assert!(![unseen, backdated, after].iter().any(|i| rd.shows(*i)));
    assert_eq!(rd.role(X, A), Gone);
    // without B's addendum the write only B received falls
    let rd = judge(&w, &Rules::design(), &View::all(&w).trusting(&[r]).without(&[ad]));
    assert!(!rd.valid.contains(&witnessed) && rd.valid.contains(&listed));
}

/// An addendum vouches for plain content alone (spec/validity.md §2.3): N5 vouches for X's write
/// and covers it; H removes N5 without having received either; B received both before that
/// removal and lists them. N5's addendum and cover fall, and X's write with them.
#[test]
fn an_addendum_vouches_for_no_addendum_or_cover() {
    let (mut w, ..) = paired();
    w.grant(H, 1, &[], A, N5, Admin, &[]);
    let xc = w.content(X, 3, &[A], T1);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    let a1 = w.addendum(N5, 7, &[A], T1, r, &[xc]);
    let cv = w.push(N5, 7, &[A], T1, Kind::Cover { carries: Set::from([xc]) });
    let r2 = w.grant(H, 9, &[], A, N5, Gone, &[]);
    let a2 = w.addendum(B, 10, &[A], T1, r2, &[a1, cv]);
    let rd = fixed(&w, &[r, r2]);
    assert!(rd.valid.contains(&a2) && !rd.valid.contains(&a1) && !rd.valid.contains(&cv), "{rd:?}");
    assert!(!rd.shows(xc), "{rd:?}");
    // before N5's removal its addendum vouches
    let rd = judge(&w, &Rules::fixed(), &View::all(&w).trusting(&[r]).without(&[r2, a2]));
    assert!(rd.valid.contains(&a1) && rd.valid.contains(&xc), "{rd:?}");
}

/// notes/write-path.md §1: a write is judged along its stated path alone.
#[test]
fn a_write_on_a_cut_path_never_shows_by_another_path_its_author_holds() {
    let (mut w, ..) = paired();
    w.grant(K, 1, &[], A2, X, Write, &[]);
    w.grant(B, 2, &[A], T1, A2, Write, &[]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    let cut = w.content(X, 8, &[A], T1);
    let other = w.content(X, 8, &[A2], T1);
    let never = w.content(X, 8, &[ORG], T1);
    let twice = w.content(X, 8, &[A2, A, A2], T1);
    let rd = design(&w, &[r]);
    assert_eq!(rd.valid, Set::from([other]));
    assert!(![cut, never, twice].iter().any(|i| rd.shows(*i)));
    // K removes X from A2: that path's own removal judges the writes through it
    let r2 = w.grant(K, 9, &[], A2, X, Gone, &[other]);
    let back = w.content(X, 7, &[A2], T1);
    let late = w.content(X, 10, &[A2], T1);
    let rd = design(&w, &[r, r2]);
    assert!(rd.valid.contains(&other) && !rd.shows(back) && !rd.shows(late));
}

/// Removed node, steps 4-5: X backdates a grant to a made-up key, which removes H.
#[test]
fn a_made_up_key_holds_nothing_where_the_removal_is_trusted() {
    let (mut w, gx, _) = paired();
    let gz = w.grant(X, 2, &[], A, Z, Admin, &[]);
    let rz = w.grant(Z, 3, &[], A, H, Gone, &[gx]);
    let zc = w.content(Z, 4, &[A], T1);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    let hc = w.content(H, 8, &[A], T1);
    // the walk alone sides with the earlier stamp: the hostile party's
    let plain = design(&w, &[]);
    assert_eq!((plain.role(H, A), plain.role(X, A), plain.role(Z, A)), (Gone, Admin, Admin));
    assert_eq!(forks(&w, &Rules::design(), &View::all(&w)), vec![r]);
    for rules in [Rules::design(), Rules::fixed()] {
        let rd = judge(&w, &rules, &View::all(&w).trusting(&[r]));
        assert_eq!((rd.role(H, A), rd.role(X, A), rd.role(Z, A)), (Admin, Gone, Gone));
        assert!(rd.valid.contains(&hc) && ![gz, rz, zc].iter().any(|i| rd.shows(*i)));
        assert!(rd.void.is_empty() && rd.stray.is_empty());
    }
}

/// A removal reaches a unit only through a node holding both (notes/write-path.md §2);
/// logged under every unit X could read it leaves no window where X never wrote.
#[test]
fn a_removal_logged_only_where_the_node_wrote_leaves_a_window() {
    let (mut w, gx, _) = paired();
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    let first = w.content(X, 8, &[A, ORG], T2);
    // T2's unit at a source that never held A: X's write and the grant riding with it
    let source = Set::from([first, gx]);
    let v = View { held: evidence(&w, &Set::from([first]), &source), trust: Set::new() };
    assert!(judge(&w, &Rules::design(), &v).valid.contains(&first));
    let v = View { held: evidence(&w, &Set::from([first, r]), &source), ..v };
    assert!(!judge(&w, &Rules::design(), &v).shows(first));
}

// ---- Role writes a removal does not list (notes/removal.md, Nothing vouches for a role write) ----

/// X shares T1 with A2; K writes; H, who does not sync T1, removes X.
fn shared_by_x() -> (World, Id, Id, Id, Id) {
    let (mut w, ..) = paired();
    let gs = w.grant(X, 2, &[A], T1, A2, Write, &[]);
    let kc = w.content(K, 3, &[A2], T1);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    let later = w.content(K, 8, &[A2], T1);
    (w, gs, kc, r, later)
}

/// B shares T1 with A2, X removes A2 again, K writes on; H, who does not sync T1, removes X.
fn unshared_by_x() -> (World, Id, Id, Id) {
    let (mut w, ..) = paired();
    w.grant(B, 2, &[A], T1, A2, Write, &[]);
    let out = w.grant(X, 3, &[A], T1, A2, Gone, &[]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    let kc = w.content(K, 8, &[A2], T1);
    (w, out, r, kc)
}

/// A role write of X that H's removal does not list falls, with what rests on it, whoever else
/// received it; listed, it stands.
#[test]
fn a_grant_the_removal_does_not_list_falls_and_a_listed_one_stands() {
    let (mut w, gs, kc, r, later) = shared_by_x();
    let rd = fixed(&w, &[r]);
    assert!(!rd.applied.contains(&gs) && rd.role(A2, T1) == Gone && !rd.shows(kc) && !rd.shows(later), "{rd:?}");
    let f = list(&[gs]);
    w.edit(r, |k| k.listing(f));
    let rd = fixed(&w, &[r]);
    assert!(rd.applied.contains(&gs) && rd.role(A2, T1) == Write && rd.valid.contains(&kc) && rd.valid.contains(&later), "{rd:?}");
}

/// The same for a removal X made: unlisted, it is undone and A2 holds T1 again; listed, it stands.
#[test]
fn a_removal_the_removed_party_made_stands_only_where_listed() {
    let (mut w, out, r, kc) = unshared_by_x();
    let rd = fixed(&w, &[r]);
    assert!(!rd.applied.contains(&out) && rd.role(A2, T1) == Write && rd.valid.contains(&kc), "{rd:?}");
    let f = list(&[out]);
    w.edit(r, |k| k.listing(f));
    let rd = fixed(&w, &[r]);
    assert!(rd.applied.contains(&out) && rd.role(A2, T1) == Gone && !rd.shows(kc), "{rd:?}");
}

// ---- The collateral grantee ----

/// X pairs N5 offline; N5 writes; H removes X, never having received the pairing, then pairs
/// N5 again.
fn collateral() -> (World, Id, Id, Id) {
    let (mut w, ..) = paired();
    w.grant(X, 2, &[], A, N5, Admin, &[]);
    let week = w.content(N5, 3, &[A], T1);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    w.grant(H, 8, &[], A, N5, Admin, &[]);
    let after = w.content(N5, 9, &[A], T1);
    (w, week, r, after)
}

/// The cost of re-grant from the first applied grant (spec/validity.md §2.5): N5's writes before
/// its re-grant stay invalid, as the held commits cannot tell them from a removed party's
/// backdated grant (`a_backdated_grant_moves_no_first_point_back`).
#[test]
fn a_collateral_grantees_writes_count_only_from_its_re_grant() {
    let (w, week, r, after) = collateral();
    let rd = fixed(&w, &[r]);
    assert!(rd.valid.contains(&after));
    assert!(!rd.valid.contains(&week));
}

/// A grant the removed party backdates never applies, so it moves no first point back: a holder
/// granted later may not stamp content back to it.
#[test]
fn a_backdated_grant_moves_no_first_point_back() {
    let (mut w, ..) = paired();
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    w.grant(X, 2, &[A], T1, A2, Write, &[]);
    w.grant(B, 7, &[A], T1, A2, Write, &[]);
    let early = w.content(K, 4, &[A2], T1);
    let late = w.content(K, 8, &[A2], T1);
    let rd = fixed(&w, &[r]);
    assert!(!rd.shows(early) && rd.shows(late));
}

// ---- Alike: a reader outside A ----

/// X pairs N5 (H received it and lists it); N5 writes T1. A reader holding T1's unit, the
/// removal logged there and the evidence reads as a member.
#[test]
fn a_reader_of_t1_reads_as_a_member() {
    let (mut w, ..) = paired();
    let g5 = w.grant(X, 2, &[], A, N5, Admin, &[]);
    let c = w.content(N5, 3, &[A], T1);
    let r = w.grant(H, 6, &[], A, X, Gone, &[g5]);
    w.content(N5, 8, &[A], T1);
    let all = View::all(&w).held;
    let unit: Set = all.iter().copied().filter(|&i| w.commits[i].on == T1 || i == r).collect();
    let v = View { held: evidence(&w, &unit, &all), trust: Set::from([r]) };
    assert!(v.held.contains(&g5));
    let member = design(&w, &[r]);
    assert!(member.valid.contains(&c));
    assert_eq!(judge(&w, &Rules::design(), &v).valid, member.valid);
}

// ---- Forks: sides, a switch, pairing, the window ----

/// X backdates its removal of H (keeping itself and B); H removes X.
fn fork() -> (World, Id, Id) {
    let (mut w, gx, gb) = paired();
    let rx = w.grant(X, 5, &[], A, H, Gone, &[gx, gb]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    (w, rx, r)
}

#[test]
fn a_switch_takes() {
    let (mut w, rx, r) = fork();
    let xc = w.content(X, 3, &[A], T1);
    let hc = w.content(H, 8, &[A], T1);
    let bc = w.content(B, 8, &[A], T1);
    let late = w.content(X, 9, &[A], T1);
    // B on X's side
    let rd = design(&w, &[rx]);
    assert_eq!((rd.role(H, A), rd.role(X, A)), (Gone, Admin));
    assert!(!rd.shows(hc) && rd.valid.is_superset(&Set::from([xc, bc, late])));
    assert_eq!(forks(&w, &Rules::design(), &View::all(&w).trusting(&[rx])), vec![r]);
    // its user switches: R applies at it, so it answers R as any writer does, by what it had
    // received by R's ts
    let ad = w.addendum(B, 12, &[A], T1, r, &[xc]);
    let rd = design(&w, &[r]);
    assert_eq!((rd.role(H, A), rd.role(X, A)), (Admin, Gone));
    assert_eq!(rd.valid, Set::from([xc, hc, bc, ad]));
    // and back: a function of the held writes and the trust set
    assert_eq!(design(&w, &[rx]).role(H, A), Gone);
}

#[test]
fn a_node_paired_with_its_pairers_trust_entries_is_a_member_at_itself() {
    let (mut w, _, r) = fork();
    w.grant(H, 8, &[], A, N6, Admin, &[]);
    let c = w.content(N6, 9, &[A], T1);
    let rd = design(&w, &[r]);
    assert!(rd.role(N6, A) == Admin && rd.valid.contains(&c));
}

/// The hostile party acts first, honestly stamped, and H receives it before removing X.
#[test]
fn a_removal_leaving_out_the_removals_it_contests_applies() {
    let (w, _, r) = fork();
    let rd = design(&w, &[r]);
    assert!(rd.void.is_empty() && rd.role(X, A) == Gone && rd.role(H, A) == Admin);
}

/// X's removal of H lists nothing, its own grant included (X holds admin by H's grant).
fn self_voiding() -> (World, Id, Id) {
    let (mut w, _, gb) = paired();
    let rx = w.grant(X, 5, &[], A, H, Gone, &[]);
    (w, gb, rx)
}

#[test]
fn nothing_raises_a_fork_over_a_removal_that_voids_itself() {
    let (w, ..) = self_voiding();
    assert!(forks(&w, &Rules::design(), &View::all(&w)).is_empty());
}

// ---- Mutual removal ----

#[test]
fn two_nodes_removing_each_other_never_leave_no_admin() {
    let mut w = account();
    let gx = w.grant(H, 1, &[], A, X, Admin, &[]);
    let rh = w.grant(H, 6, &[], A, X, Gone, &[]);
    let rx = w.grant(X, 6, &[], A, H, Gone, &[gx]);
    let admins = |rd: &Reading| rd.roles.iter().filter(|(e, r)| e.1 == A && **r == Admin).count();
    for held in 0..8u32 {
        for trust in 0..4u32 {
            let pick = |bits: u32, ids: &[Id]| -> Set { ids.iter().enumerate().filter(|(k, _)| bits >> k & 1 == 1).map(|(_, i)| *i).collect() };
            let v = View { held: pick(held, &[gx, rh, rx]), trust: pick(trust, &[rh, rx]) };
            for rules in [Rules::design(), Rules::fixed()] {
                let n = admins(&judge(&w, &rules, &v));
                assert!(n >= 1 && (n == 1 || !v.held.contains(&rh)), "{v:?}");
            }
        }
    }
    // each side reads itself the one admin; the walk alone takes the lower key (H's)
    assert_eq!(design(&w, &[rh]).role(H, A), Admin);
    assert_eq!(design(&w, &[rx]).role(X, A), Admin);
    assert_eq!(design(&w, &[]).role(H, A), Admin);
}

// ---- Another path's addendum ----

/// X, removed from A, still writes T1 through A2: it backdates a write through A and vouches
/// for it itself.
fn own_addendum() -> (World, Id, Id) {
    let (mut w, ..) = paired();
    w.grant(K, 1, &[], A2, X, Write, &[]);
    w.grant(B, 2, &[A], T1, A2, Write, &[]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    let back = w.content(X, 4, &[A], T1);
    w.addendum(X, 7, &[A2], T1, r, &[back]);
    (w, r, back)
}

#[test]
fn an_addendum_vouches_for_no_commit_of_its_own_author() {
    let (w, r, back) = own_addendum();
    assert!(!with(&w, &[r], |x| x.no_own_addendum = true).shows(back));
}

/// Z writes T1 through A2; H's one commit removes X from A and A2 from T1, the A2 part second.
/// B's addendum is keyed by that commit (its first part): it answers the cut the second part makes.
fn cut_by_a_second_part() -> (World, Id, Id) {
    let (mut w, ..) = paired();
    w.grant(K, 1, &[], A2, Z, Write, &[]);
    w.grant(H, 1, &[A], T1, A2, Write, &[]);
    let zc = w.content(Z, 3, &[A2], T1);
    let r = w.push(H, 6, &[], A, Kind::set(X, Gone));
    let cut = w.push(H, 6, &[A], T1, Kind::set(A2, Gone));
    w.group(&[r, cut]);
    w.addendum(B, 7, &[A], T1, r, &[zc]);
    (w, r, zc)
}

/// spec/validity.md §2.3 Addenda: an addendum is keyed by its removal's commit ID.
#[test]
fn an_addendum_answers_every_cut_its_removals_commit_makes() {
    let (w, _, zc) = cut_by_a_second_part();
    assert!(design(&w, &[]).shows(zc));
}

// ---- The list (notes/accounts.md) ----

fn fixed(w: &World, trust: &[Id]) -> Reading {
    judge(w, &Rules::fixed(), &View::all(w).trusting(trust))
}

fn fixed_but(w: &World, trust: &[Id], f: impl Fn(&mut Rules)) -> Reading {
    let mut r = Rules::fixed();
    f(&mut r);
    judge(w, &r, &View::all(w).trusting(trust))
}

/// X removed N5 long before X turns hostile; H received it and lists it. N5, holding nothing, writes a
/// grant of admin to H: it applies nowhere, and X's removal of N5 stays made.
#[test]
fn a_removed_node_writing_a_grant_to_the_remover_stays_removed() {
    let (mut w, ..) = paired();
    let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
    let out = w.grant(X, 2, &[], A, N5, Gone, &[g5]);
    let junk = w.grant(N5, 3, &[], A, H, Admin, &[]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[out]);
    let rd = fixed(&w, &[r]);
    assert!(rd.applied.contains(&out) && !rd.shows(junk) && rd.role(N5, A) == Gone && rd.void.is_empty());
}

/// The pair no rule over the held set tells apart (notes/removal.md, Nothing vouches for a role
/// write), read by the rule: X removed N5 at 3 and only B received it; H removes X listing
/// nothing. X's removal of N5 is undone, so N5's key is an admin's: its grant of admin to a key Z
/// after X turns hostile applies, at every node and trusted or not (the cost the issue accepts until
/// someone removes N5 again). N5's backdated removal of B: at a node trusting nothing X's removal
/// of N5 drops it before H's removal drops that, and a drop stands for good; where H's removal is
/// trusted its seeds drop X's removal of N5 first, and B is removed.
#[test]
fn a_removal_the_remover_did_not_hold_is_undone() {
    let (mut w, gx, gb) = paired();
    let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
    let out5 = w.grant(X, 3, &[], A, N5, Gone, &[g5]);
    let down = w.grant(N5, 2, &[], A, B, Gone, &[gb]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[gx]);
    let gz = w.grant(N5, 7, &[], A, Z, Admin, &[]);
    for (t, b) in [(&[][..], Admin), (&[r], Gone)] {
        let rd = fixed(&w, t);
        assert!(!rd.applied.contains(&out5) && rd.applied.contains(&gz) && rd.applied.contains(&down) == (b == Gone), "{t:?}: {rd:?}");
        assert_eq!((rd.role(N5, A), rd.role(Z, A), rd.role(B, A)), (Admin, Admin, b), "{t:?}");
    }
}

/// A lowering the removed node made stays made where the remover lists it (X's removal of N5)
/// and is undone where it does not (X's lowering of B, which only B received).
#[test]
fn a_lowering_the_removed_node_made_before_stays_made_only_where_listed() {
    let (mut w, _, gb) = paired();
    let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
    let out = w.grant(X, 2, &[], A, N5, Gone, &[g5]);
    let down = w.grant(X, 3, &[], A, B, Write, &[gb]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[out]);
    let rd = fixed(&w, &[r]);
    assert!(rd.applied.contains(&out) && !rd.applied.contains(&down) && rd.role(N5, A) == Gone && rd.role(B, A) == Admin);
}

// ---- A re-granted writer writes again ----

/// X's write only N5 received: N5's addendum written as it applies the removal (N5 holding
/// nothing then) vouches for nothing; the one it writes after its new grant does.
#[test]
fn a_re_granted_writers_later_addendum_vouches() {
    let (mut w, ..) = paired();
    w.grant(X, 2, &[], A, N5, Admin, &[]);
    let xc = w.content(X, 3, &[A], T1);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    w.addendum(N5, 7, &[A], T1, r, &[xc]);
    w.grant(H, 8, &[], A, N5, Admin, &[]);
    assert!(!fixed(&w, &[r]).valid.contains(&xc));
    w.addendum(N5, 9, &[A], T1, r, &[xc]);
    assert!(fixed(&w, &[r]).valid.contains(&xc));
}

// ---- Nothing is exempt (finding 15) ----

/// X backdates a grant of admin to a key it made up, Z, and Z a grant of admin to H (H is admin
/// already): Z's grant sets a grant of H's removal's path, so X's grant of Z is what "such a write's
/// own path rests on", put in question by nothing, and Z stays admin wherever H's removal is
/// trusted under the control exempting a removal's chain (`exempt_chain`, finding 15). Nothing is
/// exempt: X's grant of Z is an unlisted write through the removed grant.
#[test]
fn a_made_up_key_regranting_the_remover_holds_nothing() {
    let (mut w, ..) = paired();
    w.grant(X, 2, &[], A, Z, Admin, &[]);
    w.grant(Z, 3, &[], A, H, Admin, &[]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    let zc = w.content(Z, 8, &[A], T1);
    let rd = fixed(&w, &[r]);
    assert!(rd.role(Z, A) == Gone && !rd.valid.contains(&zc), "{rd:?}");
}

/// X backdates a grant of admin until 7 to H, the remover: it sets a grant of H's removal's path,
/// so the removal never puts it in question. H's grant is then timed, so the removal (naming no
/// other admin) is refused and, trusted, void: X keeps A and H loses it at 7 (finding 15, under
/// `exempt_chain`). Nothing is exempt: the timed grant falls like any unlisted write.
#[test]
fn a_backdated_timed_grant_to_the_remover_changes_nothing() {
    let (mut w, ..) = paired();
    let tg = w.grant(X, 2, &[], A, H, Admin, &[]);
    w.set_until(tg, 7);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    let rd = fixed(&w, &[r]);
    assert!(rd.void.is_empty() && rd.role(X, A) == Gone && rd.role(H, A) == Admin, "{rd:?}");
}

// ---- A removal is judged in the world its list makes (notes/write-path.md §1) ----

/// Finding 15's two worlds: nothing is exempt, so the hostile party's grant of a made-up key and its
/// timed grant to the remover are unlisted writes through the removed grant, dropped like any.
/// Control: the grants the removal's path rests on, read from the held writes, exempt.
#[test]
fn nothing_through_the_removed_grant_is_exempt() {
    let (mut w, ..) = paired();
    let gz = w.grant(X, 2, &[], A, Z, Admin, &[]);
    let zh = w.grant(Z, 3, &[], A, H, Admin, &[]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    let zc = w.content(Z, 8, &[A], T1);
    let rd = fixed(&w, &[r]);
    assert!(rd.role(Z, A) == Gone && !rd.valid.contains(&zc) && !rd.shows(gz) && !rd.shows(zh) && rd.void.is_empty());
    // the plain walk reads the same: the removal applies, audits, and still applies
    let rd = fixed(&w, &[]);
    assert!(rd.role(Z, A) == Gone && rd.lowered.contains(&r) && rd.role(H, A) == Admin);
    assert!(fixed_but(&w, &[r], |x| x.exempt_chain = true).role(Z, A) == Admin);

    let (mut w, ..) = paired();
    let tg = w.grant(X, 2, &[], A, H, Admin, &[]);
    w.set_until(tg, 7);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    let rd = fixed(&w, &[r]);
    assert!(rd.void.is_empty() && !rd.shows(tg) && rd.role(X, A) == Gone && rd.role(H, A) == Admin);
    // exempt, the timed grant stays and H's admin ends at 7
    assert!(fixed_but(&w, &[r], |x| x.exempt_chain = true).role(H, A) == Gone);
    // untrusted, the removal applies with H's record grant and drops the timed grant alike
    assert_eq!(fixed(&w, &[]).roles, rd.roles);
    assert!(forks(&w, &Rules::fixed(), &View::all(&w)).is_empty());
}

/// Finding 4's world: X's removal of H lists nothing, its own grant included. Its drops would
/// take its own standing, so it is void: nothing falls by it and no fork is raised. Control:
/// it applies.
#[test]
fn a_removal_whose_drops_take_its_own_standing_is_void() {
    let (w, gb, rx) = self_voiding();
    let rd = fixed(&w, &[]);
    assert!(!rd.applied.contains(&rx) && rd.stray.is_empty() && rd.dropped.is_empty());
    assert!(rd.applied.contains(&gb) && rd.role(H, A) == Admin && rd.role(B, A) == Admin);
    assert!(forks(&w, &Rules::fixed(), &View::all(&w)).is_empty());
    assert!(fixed(&w, &[rx]).void.contains(&rx));
    // control: it applies, dropping every grant of H, its author's included: A has no admin
    let rd = fixed_but(&w, &[], |x| x.self_void = false);
    assert!(rd.applied.contains(&rx) && !rd.applied.contains(&gb) && !rd.roles.iter().any(|(e, r)| e.1 == A && *r == Admin));
}

/// A removal made under a grant a later removal drops keeps its verdict: N5 (paired by X, the
/// pairing never received by H) removes B listing nothing; H removes X. Trusting nothing, N5's
/// removal applied at its key and stands, B's grant dropped by it (each applied verdict holds);
/// the node is shown H's removal, whose trust changes the reading. Trusted, its seeds take X's
/// pairing of N5 before the walk, so N5's removal never holds the role and B's writes stand.
#[test]
fn a_removal_whose_author_falls_later_keeps_its_verdict() {
    let (mut w, _, gb) = paired();
    w.grant(X, 2, &[], A, N5, Admin, &[]);
    let bg = w.grant(B, 3, &[A], T1, A2, Write, &[]);
    let out = w.grant(N5, 4, &[], A, B, Gone, &[]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    let rd = fixed(&w, &[]);
    assert!(rd.applied.contains(&out) && !rd.applied.contains(&bg) && rd.role(B, A) == Gone && rd.role(N5, A) == Gone && rd.stray.is_empty(), "{rd:?}");
    assert_eq!(forks(&w, &Rules::fixed(), &View::all(&w)), vec![r]);
    let rd = fixed(&w, &[r]);
    assert!(!rd.applied.contains(&out) && rd.applied.is_superset(&Set::from([gb, bg])) && rd.role(B, A) == Admin);
}

/// Findings 7 and 12: a list keeping what unmakes its removal voids it, and nothing reads an
/// entry as absent: the remover leaves such a write out (it contests it). The hostile party's removal
/// of the remover; of the remover's granter M, listing nothing; and an honest removal of M
/// (listing M's grant of H), which stays made when listed and is undone when left out: so the
/// remover leaves out by effect, never by the grant lowered.
#[test]
fn a_list_keeping_what_unmakes_its_removal_voids_it() {
    let (mut w, gx, gb) = paired();
    let rx = w.grant(X, 5, &[], A, H, Gone, &[gx, gb]);
    let listed = w.grant(H, 6, &[], A, X, Gone, &[rx]);
    assert!(fixed(&w, &[listed]).void.contains(&listed));
    let (mut w, gx, gb) = paired();
    let rx = w.grant(X, 5, &[], A, H, Gone, &[gx, gb]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    let rd = fixed(&w, &[r]);
    assert!(rd.void.is_empty() && !rd.shows(rx) && (rd.role(H, A), rd.role(X, A), rd.role(B, A)) == (Admin, Gone, Admin));

    for honest in [false, true] {
        let mut w = minted_by(M);
        let gh = w.grant(M, 0, &[], A, H, Admin, &[]);
        let gx = w.grant(M, 0, &[], A, X, Admin, &[]);
        let list = if honest { vec![gx, gh] } else { vec![gx] };
        let rm = w.grant(X, 3, &[], A, M, Gone, &list);
        let mut w2 = w.clone();
        let listed = w.grant(H, 6, &[], A, X, Gone, &[rm]);
        let rd = fixed(&w, &[listed]);
        assert_eq!(rd.void.contains(&listed), !honest);
        assert!(!honest || (rd.role(M, A) == Gone && rd.role(X, A) == Gone && rd.role(H, A) == Admin));
        let left = w2.grant(H, 6, &[], A, X, Gone, &[]);
        let rd = fixed(&w2, &[left]);
        assert!(rd.void.is_empty() && rd.role(H, A) == Admin && rd.role(X, A) == Gone && rd.role(M, A) == Admin);
    }
}

/// Why the remover keeps in the order received, not in key order. X removed N5 long ago (`out`,
/// received then). The hostile party, holding both keys, backdates a lowering of H by X before `out`
/// and a grant of admin to H by N5 between them. Kept in key order, the lowering comes first
/// and the removal applies with it (N5's grant repairs it), and then not with `out` (which
/// drops N5's grant): `out` is left out and N5 is back. Kept in the order received, `out` is
/// kept, the lowering left out, and N5 stays removed.
#[test]
fn a_remover_keeps_what_it_received_first() {
    let (mut w, gx, gb) = paired();
    let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
    let down = w.grant(X, 2, &[], A, H, Write, &[gx, gb, g5]);
    let junk = w.grant(N5, 3, &[], A, H, Admin, &[]);
    let out = w.grant(X, 4, &[], A, N5, Gone, &[g5]);
    let world = |list: &[Id]| {
        let mut w = w.clone();
        let r = w.grant(H, 6, &[], A, X, Gone, list);
        (fixed(&w, &[r]), r)
    };
    let (rd, r) = world(&[down, out]);
    assert!(rd.void.contains(&r));
    let (rd, _) = world(&[down]);
    assert!(rd.void.is_empty() && rd.role(N5, A) == Admin && rd.shows(junk));
    let (rd, _) = world(&[out]);
    assert!(rd.void.is_empty() && rd.role(N5, A) == Gone && !rd.shows(junk) && !rd.shows(down) && rd.role(H, A) == Admin);
}

/// The hand worlds of the other findings read the same with nothing exempt: a removed node's
/// junk grant to the remover, a lowering the removed node made that the remover did not list
/// (2), a backdated leave (14).
#[test]
fn the_other_findings_read_the_same_with_nothing_exempt() {
    let (mut w, _, gb) = paired();
    let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
    let out = w.grant(X, 2, &[], A, N5, Gone, &[g5]);
    let junk = w.grant(N5, 3, &[], A, H, Admin, &[]);
    let down = w.grant(X, 3, &[], A, B, Write, &[gb]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[out]);
    let rd = fixed(&w, &[r]);
    assert!(rd.applied.contains(&out) && !rd.applied.contains(&down) && !rd.shows(junk) && rd.role(N5, A) == Gone && rd.role(B, A) == Admin);

    let (mut w, _, gb) = paired();
    let down = w.grant(X, 3, &[], A, B, Write, &[gb]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[down]);
    let leave = w.grant(X, 2, &[], A, X, Gone, &[]);
    let rd = fixed(&w, &[r]);
    assert!(!rd.applied.contains(&leave) && rd.applied.contains(&down) && rd.role(B, A) == Write);
}

// ---- Descent, self-removal by path end, `until` ----

/// X writes D1 (minted with T1) stating [A]: by descent its hops are (X, A), (A, T1),
/// (T1, D1). H's removal of X cuts it unless listed; a lowering of the descent grant (T1, D1)
/// audits the writes through it like any grant.
#[test]
fn a_write_by_descent_is_judged_along_the_record_grants() {
    let (mut w, ..) = paired();
    let listed = w.content(X, 3, &[A], D1);
    let unlisted = w.content(X, 4, &[A], D1);
    assert_eq!(w.hops(listed), &[(X, A), (A, T1), (T1, D1)]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[listed]);
    let rd = fixed(&w, &[r]);
    assert!(rd.valid.contains(&listed) && !rd.valid.contains(&unlisted));
    // the record grant T1 -> D1 lowered by an admin of T1 (explicitly, listing nothing): B's
    // write through it before falls, H's grant on D1 by another path stands
    let (mut w, ..) = paired();
    let bc = w.content(B, 3, &[A], D1);
    let g = w.grant(H, 3, &[A, T1], D1, A2, Write, &[]);
    let kc = w.content(K, 4, &[A2], D1);
    let low = w.grant(H, 5, &[A], D1, T1, Gone, &[]);
    let rd = fixed(&w, &[]);
    assert!(rd.applied.contains(&low) && !rd.valid.contains(&bc));
    // H's grant states [A, T1] and so rests on (T1, D1) too: it falls with it, and K's write
    assert!(!rd.applied.contains(&g) && !rd.valid.contains(&kc));
}

/// A self-removal (a path ending at the holder) audits nothing: B leaves A, and the grant it
/// made stands though its leave lists nothing; H's explicit removal of B listing nothing drops
/// it. A2 leaving T1 by K's path [A2] keeps K's earlier write and ends its later one.
#[test]
fn a_self_removal_by_path_end_audits_nothing() {
    let (mut w, ..) = paired();
    let g5 = w.grant(B, 2, &[], A, N5, Admin, &[]);
    let leave = w.grant(B, 3, &[], A, B, Gone, &[]);
    assert!(w.leave(leave) && w.hops(leave).is_empty());
    let rd = fixed(&w, &[]);
    assert!(rd.applied.contains(&leave) && rd.applied.contains(&g5) && rd.role(B, A) == Gone);
    let (mut w, ..) = paired();
    let g5 = w.grant(B, 2, &[], A, N5, Admin, &[]);
    w.grant(H, 3, &[], A, B, Gone, &[]);
    assert!(!fixed(&w, &[]).applied.contains(&g5));
    let mut w = account();
    w.grant(H, 1, &[A], T1, A2, Write, &[]);
    let before = w.content(K, 2, &[A2], T1);
    let out = w.grant(K, 3, &[A2], T1, A2, Gone, &[]);
    let after = w.content(K, 4, &[A2], T1);
    assert!(w.leave(out) && w.hops(out) == [(K, A2)]);
    let rd = fixed(&w, &[]);
    assert!(rd.applied.contains(&out) && rd.valid.contains(&before) && !rd.valid.contains(&after));
}

/// A self-removal raises nothing: a path ending at the holder setting a higher value applies
/// nowhere.
#[test]
fn a_self_removal_raises_nothing() {
    let mut w = account();
    w.grant(H, 1, &[A], T1, A2, Write, &[]);
    let up = w.grant(K, 2, &[A2], T1, A2, Admin, &[]);
    assert!(w.leave(up) && !fixed(&w, &[]).applied.contains(&up));
}

/// The hostile party backdates its own leave before the removal: the removal still audits against the
/// grant as restored (admin), so X's backdated writes before the leave fall unless listed
/// (spec/validity.md §1.1, Grant as restored).
#[test]
fn a_backdated_leave_shields_nothing_from_the_removal() {
    let (mut w, ..) = paired();
    let listed = w.content(X, 3, &[A], T1);
    let gz = w.grant(X, 4, &[], A, Z, Admin, &[]);
    let back = w.content(X, 4, &[A], T1);
    let leave = w.grant(X, 5, &[], A, X, Gone, &[]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[listed]);
    // with the leave put in question (finding 14) it is dropped; without, it stands and R still
    // audits against the grant as restored
    for in_q in [true, false] {
        let rd = fixed_but(&w, &[r], |x| x.leave_in_question = in_q);
        assert!(rd.applied.contains(&leave) != in_q && rd.lowered.contains(&r));
        assert!(rd.valid.contains(&listed) && !rd.valid.contains(&back) && !rd.applied.contains(&gz) && rd.role(Z, A) == Gone);
    }
}

/// An `until` passing audits nothing; the next explicit write on that grant audits against the
/// grant as restored: B, admin until 5, grants N5 at 3; N5 stands past 5; H's removal of B at 7
/// listing nothing drops it.
#[test]
fn an_until_passing_audits_nothing_the_next_explicit_write_does() {
    let mut w = account();
    let gb = w.grant(H, 1, &[], A, B, Admin, &[]);
    w.set_until(gb, 5);
    let g5 = w.grant(B, 3, &[], A, N5, Admin, &[]);
    let bc = w.content(B, 6, &[A], T1);
    let rd = fixed(&w, &[]);
    assert!(rd.applied.contains(&g5) && rd.role(N5, A) == Admin && !rd.valid.contains(&bc));
    w.grant(H, 7, &[], A, B, Gone, &[]);
    assert!(!fixed(&w, &[]).applied.contains(&g5));
}

/// The hostile party backdates its own leave before the role writes it made honestly (a lowering of B
/// and a grant to N5, both received by H and listed): a self-removal audits nothing and states
/// no hop, so no audit reaches it, and X held no admin at its later writes: they fall, and N5
/// with them (finding 14). Fix modelled: a lowering of h puts a self-removal of h in question
/// like a write through h; unlisted, the backdated leave is dropped.
#[test]
fn a_backdated_leave_undoes_nothing_the_removed_node_made() {
    let (mut w, _, gb) = paired();
    let down = w.grant(X, 3, &[], A, B, Write, &[gb]);
    let g5 = w.grant(X, 3, &[], A, N5, Admin, &[]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[down, g5]);
    let leave = w.grant(X, 2, &[], A, X, Gone, &[]);
    let rd = fixed(&w, &[r]);
    assert!(!rd.applied.contains(&leave) && rd.applied.is_superset(&Set::from([down, g5])));
    assert_eq!((rd.role(B, A), rd.role(N5, A)), (Write, Admin));
    let rd = fixed_but(&w, &[r], |x| x.leave_in_question = false);
    assert!(rd.applied.contains(&leave) && !rd.applied.contains(&down) && rd.role(N5, A) == Gone);
}

/// A leave and a grant again in any order: B holds
/// read (or write) on A and leaves; H, not listing the leave, grants B read again, lowers B to
/// read or removes B. A self-removal needs of the grant it lowers only more than it leaves the
/// holder (`LeaveNeed::Above`), and a trusted write takes it as no seed where the walk applies
/// it; a write the walk judges (one taking the grant down) drops it, whatever it leaves B, and
/// one it does not judge leaves it: trusting H's write changes nothing and nothing is a fork. Control
/// `-leave-admin` with `-leave-by-need`: each is a fork.
#[test]
fn a_leave_and_a_grant_again_in_any_order_are_no_fork() {
    for (was, then) in [(Role::Read, Role::Read), (Write, Role::Read), (Write, Gone), (Role::Read, Write)] {
        let mut w = account();
        w.grant(H, 1, &[], A, B, was, &[]);
        let leave = w.grant(B, 2, &[], A, B, Gone, &[]);
        let r = w.grant(H, 3, &[], A, B, then, &[]);
        assert!(w.leave(leave) && Rules::fixed().lowering(&w, r).is_some());
        let (rd, trusting) = (fixed(&w, &[]), fixed(&w, &[r]));
        assert!(rd.applied == trusting.applied && rd.roles == trusting.roles, "{was:?} {then:?}");
        assert!(rd.applied.contains(&r) && rd.role(B, A) == then);
        assert!(forks(&w, &Rules::fixed(), &View::all(&w)).is_empty(), "{was:?} {then:?}");
        let admin = Rules { leave_need: LeaveNeed::Admin, leave_by_list: false, ..Rules::fixed() };
        assert_eq!(forks(&w, &admin, &View::all(&w)), vec![r], "{was:?} {then:?}");
    }
}

/// A removed writer backdates its own leave before the content it wrote, which the removal lists:
/// the removal leaves B no more than the leave does, and the leave is ordered before content the
/// list names, so either rule puts it in question and, unlisted, drops it: the content stays at
/// every node and nothing is a fork. Control `-leave-admin` (the leave needs admin, which B's
/// grant as restored never gave) with `-leave-by-need`: no audit reaches the leave, so the
/// content falls at a node trusting nothing and the removal is a fork.
#[test]
fn a_backdated_leave_of_a_writer_undoes_nothing_listed() {
    let mut w = account();
    w.grant(H, 1, &[], A, B, Write, &[]);
    let c = w.content(B, 3, &[A], T1);
    let r = w.grant(H, 6, &[], A, B, Gone, &[c]);
    let leave = w.grant(B, 2, &[], A, B, Gone, &[]);
    for t in [&[][..], &[r]] {
        let rd = fixed(&w, t);
        assert!(rd.valid.contains(&c) && !rd.applied.contains(&leave) && rd.applied.contains(&r), "{t:?} {rd:?}");
    }
    assert!(forks(&w, &Rules::fixed(), &View::all(&w)).is_empty());
    for one in [Rules { leave_need: LeaveNeed::Admin, ..Rules::fixed() }, Rules { leave_by_list: false, ..Rules::fixed() }] {
        assert!(judge(&w, &one, &View::all(&w)).valid.contains(&c) && forks(&w, &one, &View::all(&w)).is_empty());
    }
    let admin = Rules { leave_need: LeaveNeed::Admin, leave_by_list: false, ..Rules::fixed() };
    assert!(!judge(&w, &admin, &View::all(&w)).valid.contains(&c));
    assert_eq!(forks(&w, &admin, &View::all(&w)), vec![r]);
}

/// H lowers X from admin to write, listing X's earlier removal of N5 and grant of Z; X backdates
/// a leave to read before both. Write is more than the leave leaves X, so its need is met; the
/// lowering puts it in question all the same (`leave_by_list`: only a list keeps a leave before
/// it) and, unlisted, drops it: X's removal and grant stand at every node. Control
/// `-leave-by-need`: the leave applies, N5 is back and Z holds nothing, no fork shown.
#[test]
fn a_lowered_partys_backdated_leave_undoes_nothing_listed() {
    let mut w = account();
    w.grant(H, 1, &[], A, X, Admin, &[]);
    let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
    let out = w.grant(X, 3, &[], A, N5, Gone, &[g5]);
    let gz = w.grant(X, 3, &[], A, Z, Write, &[]);
    let r = w.grant(H, 6, &[], A, X, Write, &[out, gz]);
    w.grant(X, 2, &[], A, X, Role::Read, &[]);
    for t in [&[][..], &[r]] {
        let rd = fixed(&w, t);
        assert!(rd.applied.contains(&out) && rd.applied.contains(&gz), "{t:?} {rd:?}");
        assert_eq!((rd.role(N5, A), rd.role(Z, A), rd.role(X, A)), (Gone, Write, Write), "{t:?}");
    }
    assert!(forks(&w, &Rules::fixed(), &View::all(&w)).is_empty());
    let by_need = Rules { leave_by_list: false, ..Rules::fixed() };
    let rd = judge(&w, &by_need, &View::all(&w));
    assert_eq!((rd.role(N5, A), rd.role(Z, A)), (Admin, Gone));
    assert!(forks(&w, &by_need, &View::all(&w)).is_empty());
}

/// The same for content: H lowers X from write to read; X's write on T1 at 3 is kept by H's list,
/// or by B's addendum against the lowering, and X backdates a leave to none before it. The
/// lowering drops the unlisted leave, so the write stands at every node. Control
/// `-leave-by-need`: the leave applies and the write falls.
#[test]
fn a_lowered_writers_backdated_leave_undoes_no_kept_write() {
    for listed in [true, false] {
        let mut w = account();
        w.grant(H, 1, &[], A, X, Write, &[]);
        w.grant(H, 1, &[], A, B, Admin, &[]);
        let c = w.content(X, 3, &[A], T1);
        let list: Vec<Id> = if listed { vec![c] } else { vec![] };
        let r = w.grant(H, 6, &[], A, X, Role::Read, &list);
        if !listed {
            w.addendum(B, 7, &[A], T1, r, &[c]);
        }
        w.grant(X, 2, &[], A, X, Gone, &[]);
        for t in [&[][..], &[r]] {
            assert!(fixed(&w, t).valid.contains(&c), "{listed} {t:?}");
        }
        let rd = judge(&w, &Rules { leave_by_list: false, ..Rules::fixed() }, &View::all(&w));
        assert!(!rd.valid.contains(&c), "{listed}");
    }
}

/// The lowering's own authority came back by a write of X it lists (X lowered H to write, then
/// granted H admin again), and X backdates a leave between them: in the walk the leave makes X's
/// grant of H apply nowhere, so H's lowering of X does not apply and is never judged. Trusted, it
/// fails, so its seeds take every self-removal of its grant it does not name and the walk is
/// redone: it applies, H holds admin. Trusting nothing, the lowering is a fork. Control
/// `-leave-by-need`: the trusted lowering is void.
#[test]
fn a_failing_trusted_lowering_takes_the_leaves_it_does_not_name() {
    let mut w = account();
    let gx = w.grant(H, 1, &[], A, X, Admin, &[]);
    let down = w.grant(X, 2, &[], A, H, Write, &[gx]);
    let back = w.grant(X, 4, &[], A, H, Admin, &[]);
    let r = w.grant(H, 6, &[], A, X, Write, &[down, back]);
    w.grant(X, 3, &[], A, X, Gone, &[]);
    let rd = fixed(&w, &[r]);
    assert!(rd.applied.contains(&r) && rd.void.is_empty() && rd.role(H, A) == Admin, "{rd:?}");
    assert_eq!(forks(&w, &Rules::fixed(), &View::all(&w)), vec![r]);
    let by_need = judge(&w, &Rules { leave_by_list: false, ..Rules::fixed() }, &View::all(&w).trusting(&[r]));
    assert!(by_need.void.contains(&r));
}

/// Which trusted writes fail is read again once one is void: H trusts its grant of RJ again over
/// RJ's unseen leave; Z, holding nothing, lowers H's grant. Trusting Z's write too, its seeds take
/// H's writes, so H's grant of RJ fails and takes the leave as a seed; Z's write applies nowhere
/// and is void, and with its seeds gone H's grant applies again: the leave stands, so trusting
/// Z's write changes nothing and nothing is a fork.
#[test]
fn a_void_trusted_write_leaves_no_other_write_failing() {
    let mut w = account();
    w.grant(H, 1, &[], A, RJ, Write, &[]);
    w.grant(RJ, 4, &[], A, RJ, Gone, &[]);
    let g = w.grant(H, 8, &[], A, RJ, Write, &[]);
    w.grant(Z, 9, &[], A, H, Admin, &[]);
    let last = w.commits.len() - 1;
    w.set_until(last, 7);
    let v = View::all(&w).trusting(&[g]);
    assert!(forks(&w, &Rules::fixed(), &v).is_empty());
    let t = judge(&w, &Rules::fixed(), &v.clone().trusting_also(last));
    assert!(t.void.contains(&last) && t.dropped.is_empty(), "{t:?}");
}

/// A holder raises no fork by a part past a leave it withholds: X holds read, leaves at 2
/// (withheld), then writes a grant needing admin at 3, which H's grant of write again lists.
/// H's write does not take X's grant down, so the walk keeps the leave; it applies, so trusting
/// it takes no leave as a seed either (only a failing trusted write does): nothing is a fork.
#[test]
fn a_holder_raises_no_fork_by_a_part_past_its_withheld_leave() {
    let mut w = account();
    w.grant(H, 1, &[], A, X, Role::Read, &[]);
    let junk = w.grant(X, 3, &[], A, Z, Admin, &[]);
    let r = w.grant(H, 5, &[], A, X, Write, &[junk]);
    w.grant(X, 2, &[], A, X, Gone, &[]);
    assert!(forks(&w, &Rules::fixed(), &View::all(&w)).is_empty());
    assert_eq!(fixed(&w, &[r]).applied, fixed(&w, &[]).applied);
}

/// A trusted write takes no self-removal of its grant as a seed where the walk applies it: X
/// leaves A; H, having received the leave, removes X listing it; B, not having received it,
/// removes X after. H's removal keeps the leave and B's takes nothing down, so the walk keeps it
/// at every node: trusting B's removal changes nothing and nothing is a fork, an honest history.
/// Control `-leave-by-need` (a leave is a seed by its need): B's removal is a fork.
#[test]
fn a_leave_one_lowering_lists_is_no_seed_of_a_later_one() {
    let (mut w, ..) = paired();
    let leave = w.grant(X, 2, &[], A, X, Gone, &[]);
    let h = w.grant(H, 6, &[], A, X, Gone, &[leave]);
    let b = w.grant(B, 7, &[], A, X, Gone, &[]);
    for t in [&[][..], &[h], &[b], &[h, b]] {
        let rd = fixed(&w, t);
        assert!(rd.applied.contains(&leave) && forks(&w, &Rules::fixed(), &View::all(&w).trusting(t)).is_empty(), "{t:?} {rd:?}");
    }
    assert_eq!(forks(&w, &Rules { leave_by_list: false, ..Rules::fixed() }, &View::all(&w)), vec![b]);
}

/// Lowered then removed: H lowers X to write listing X's removal of N5, X leaves to read (after
/// it, honestly, and backdated before the removal of N5), and H removes X listing neither leave.
/// Each lowering drops the leaves before it it does not name: N5 stays removed at every node.
/// Control `-leave-by-need`: before the removal, the backdated leave applies and N5 is back.
#[test]
fn a_lowered_then_removed_partys_leaves_undo_nothing_listed() {
    let (mut w, ..) = paired();
    let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
    let out = w.grant(X, 3, &[], A, N5, Gone, &[g5]);
    let r1 = w.grant(H, 6, &[], A, X, Write, &[out]);
    w.grant(X, 7, &[], A, X, Role::Read, &[]);
    let r2 = w.grant(H, 9, &[], A, X, Gone, &[out]);
    w.grant(X, 2, &[], A, X, Role::Read, &[]);
    for t in [&[][..], &[r1], &[r2], &[r1, r2]] {
        let rd = fixed(&w, t);
        assert_eq!((rd.role(N5, A), rd.role(X, A)), (Gone, Gone), "{t:?}");
    }
    let by_need = judge(&w, &Rules { leave_by_list: false, ..Rules::fixed() }, &View::all(&w).without(&[r2]));
    assert_eq!(by_need.role(N5, A), Admin);
}

/// A leave reached through a holder: X, an admin of A2, makes A2 leave T1, backdated before K's
/// grant of N6 through [A2]; B lowers A2 on T1 to write listing K's grant. The lowering drops the
/// unnamed leave: N6 keeps admin on T1. Control `-leave-by-need`: the leave applies, K's grant
/// applies nowhere.
#[test]
fn a_members_leave_for_its_thing_undoes_nothing_its_lowering_lists() {
    let (mut w, ..) = paired();
    w.grant(K, 1, &[], A2, X, Admin, &[]);
    let g2 = w.grant(B, 1, &[A], T1, A2, Admin, &[]);
    let gn = w.grant(K, 3, &[A2], T1, N6, Admin, &[]);
    let r = w.grant(B, 6, &[A], T1, A2, Write, &[g2, gn]);
    w.grant(X, 2, &[A2], T1, A2, Gone, &[]);
    for t in [&[][..], &[r]] {
        let rd = fixed(&w, t);
        assert_eq!((rd.role(N6, T1), rd.role(A2, T1)), (Admin, Write), "{t:?}");
    }
    let by_need = judge(&w, &Rules { leave_by_list: false, ..Rules::fixed() }, &View::all(&w));
    assert_eq!(by_need.role(N6, T1), Gone);
}

/// A pressed trusted write beside a void one: the world of
/// `a_failing_trusted_lowering_takes_the_leaves_it_does_not_name`, and Z, holding nothing,
/// lowers H. Trusting both, Z's write is void and H's lowering, failing until it takes X's leave,
/// applies: H holds admin, X write.
#[test]
fn a_pressed_trusted_write_beside_a_void_one() {
    let mut w = account();
    let gx = w.grant(H, 1, &[], A, X, Admin, &[]);
    let down = w.grant(X, 2, &[], A, H, Write, &[gx]);
    let back = w.grant(X, 4, &[], A, H, Admin, &[]);
    let r = w.grant(H, 6, &[], A, X, Write, &[down, back]);
    w.grant(X, 3, &[], A, X, Gone, &[]);
    let z = w.grant(Z, 9, &[], A, H, Gone, &[]);
    w.set_until(z, 7);
    let rd = fixed(&w, &[r, z]);
    assert!(rd.applied.contains(&r) && rd.void == Set::from([z]), "{rd:?}");
    assert_eq!((rd.role(H, A), rd.role(X, A)), (Admin, Write));
}

// ---- The searches (properties: every roles-model gate selects them, and nothing else can move them) ----

fn assert_holds(st: &Stats, what: &str) {
    for k in ["safety", "liveness", "alike", "removal kept", "removal", "own path", "untrusted", "fork", "safety N", "own path N", "held first", "no order"] {
        assert!(st.checked.get(k).is_some_and(|n| *n > 0), "{what}: no {k} check ran");
    }
    for k in ["void", "idle", "one reading"] {
        assert!(st.checked.get(k).is_some_and(|n| *n > 0), "{what}: no {k} check ran");
    }
    assert!(st.failures() == 0, "{what}: {:?}\n{:?}", st.fails, st.first);
}

/// Under the first round's reading the wanted behaviour fails where the findings say.
#[test]
#[ignore = "property"]
fn the_notes_rules_fail_liveness_plain() {
    let st = random_from(0, 400, &Rules::design());
    assert!(st.fails.contains_key("liveness"), "{:?}", st.fails);
}

/// Each fix alone is needed: without it the search fails.
#[test]
#[ignore = "property"]
fn each_fix_is_needed_plain() {
    let f = Rules::fixed();
    let cases = [
        ("no-void", Rules { self_void: false, ..f }),
        ("listed", Rules { stands: false, ..f }),
        ("exempt", Rules { exempt_chain: true, ..f }),
        ("once", Rules { rewrite: false, ..f }),
        ("no-own", Rules { sides: Sides::NoOwn, ..f }),
        ("no-receipt", Rules { sides: Sides::NoReceipt, ..f }),
        ("at-fork", Rules { sides: Sides::AtFork, ..f }),
    ];
    for (name, rules) in cases {
        assert!(random_from(0, 100, &rules).failures() > 0, "{name}");
    }
    // a backdated leave reaches the search through three of the hostile party's moves: 400 worlds
    assert!(random_from(0, 400, &Rules { leave_in_question: false, ..f }).failures() > 0, "leave");
}

/// Random worlds `OSIS_ROLES_START` (default 0) on, `OSIS_ROLES_SEEDS` many (13,000: about 215
/// CPU-s), a thread per core, each from its own index (a larger sample is split across holds by
/// the start, as `-- N paths --from K` splits a search).
#[test]
#[ignore = "property"]
fn random_worlds_hold_large() {
    let start = crate::env_u64("OSIS_ROLES_START").unwrap_or(0);
    let n = crate::env_u64("OSIS_ROLES_SEEDS").unwrap_or(13_000);
    let st = random_from(start, n, &Rules::fixed());
    st.print("paths", &Rules::fixed());
    assert_holds(&st, &format!("OSIS_ROLES_START={start}"));
}

/// Every 1103rd world of the small family (23,663 worlds; `-- 0 paths-exh` runs all
/// of them by hand): a stride coprime with every dimension's size (2, 3, 4, 6, 59;
/// `family_on_every_core` refuses one that is not), so every value of every dimension is reached
/// and none is tied to another (an even stride keeps `h_t1` false in every world): each hostile
/// move about 400 times, stamped before and after the removal alike, each setup field's values
/// in equal shares.
#[test]
#[ignore = "property"]
fn small_family_holds_large() {
    let st = family_run(&Rules::fixed(), 1103);
    st.print("paths family", &Rules::fixed());
    assert_holds(&st, "family");
}

/// A dead grant moves no first point back (spec/validity.md §2.5 Re-grant): A2
/// administers T1 and X writes A2, a path H's removal of X from A does not touch. After the
/// removal X grants Z write through [A2] at 7 by may-grant, and Z writes T1 at 7, before its
/// grant in key order. X's grant of write to Z through [A], stamped at the removal's `ts` and
/// ordered after it, applies nowhere, so Z's write counts from its grant through [A2] with or
/// without the dead grant: it shows in neither.
#[test]
fn a_dead_grant_moves_no_may_grant_grantees_first_point_back() {
    let (mut w, ..) = paired();
    w.grant_flagged(K, 1, &[], A2, X, Write, &[]);
    w.grant(H, 1, &[A], T1, A2, Admin, &[]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    let dead = w.grant(X, 6, &[A], T1, Z, Write, &[]);
    let inv = w.grant(X, 7, &[A2], T1, Z, Write, &[]);
    let c = w.content(Z, 7, &[], T1);
    assert!(w.key(r) < w.key(dead) && w.pos(c) < w.key(inv));
    let x = Rules::fixed();
    let v = View::all(&w).trusting(&[r]);
    let rd = judge(&w, &x, &v);
    assert!(!rd.applied.contains(&dead) && rd.by_flag.contains(&inv) && rd.role(Z, T1) == Write && !rd.valid.contains(&c), "{rd:?}");
    let rd = judge(&w, &x, &v.clone().without(&[dead]));
    assert!(rd.by_flag.contains(&inv) && rd.role(Z, T1) == Write && !rd.valid.contains(&c), "{rd:?}");
}

// ---- Each lowering applies once (notes/write-path.md §1; findings 16, 17) ----

/// The reading of `w` is the reading of every relabelling of it keeping the walk's order.
fn one_reading(w: &World) -> Reading {
    let rd = fixed(w, &[]);
    let v = View::all(w);
    assert!(one_reading_relabelled(w, &Rules::fixed(), &v, &rd));
    let n = w.commits.len();
    for rot in 1..n {
        let perm: Vec<Id> = (0..n).map(|k| (k + rot) % n).rev().collect();
        let (w2, map) = rebuild(w, &perm);
        let r2 = fixed(&w2, &[]);
        assert_eq!(r2.applied, rd.applied.iter().map(|i| map[i]).collect::<Set>());
        assert_eq!(r2.dropped, rd.dropped.iter().map(|i| map[i]).collect::<Set>());
    }
    rd
}

/// Two lowerings, each taking the other's author: B and N5, both paired by H, each remove H
/// listing only their own grant. The earlier by key applies and drops H's grant of N5; the later
/// then finds its author holding nothing and does not apply. In any input order.
#[test]
fn two_lowerings_unapplying_each_other_settle_on_the_earlier() {
    let mut w = account();
    let gb = w.grant(H, 1, &[], A, B, Admin, &[]);
    let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
    let lb = w.grant(B, 3, &[], A, H, Gone, &[gb]);
    let l5 = w.grant(N5, 4, &[], A, H, Gone, &[g5]);
    let rd = one_reading(&w);
    assert!(rd.applied.contains(&lb) && !rd.applied.contains(&l5) && rd.dropped == Set::from([g5]) && rd.voided.is_empty());
}

/// A lowering holding its role at its key applies, and what it dropped stays dropped when a later
/// lowering drops it: H pairs B and N5 and removes N5 (D); B removes H listing its own and N5's
/// grants, so it drops D; N5, an admin again, removes B listing nothing, so it drops B's removal.
/// N5's removal rests on H's grant, which nothing it drops touches: it applies. D stays dropped
/// though its dropper is dropped (a stray drop): H and N5 stay, B goes.
#[test]
fn a_lowering_dropped_later_keeps_its_drops() {
    let mut w = account();
    w.grant(H, 1, &[], A, B, Admin, &[]);
    let gb = 0;
    let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
    let d = w.grant(H, 2, &[], A, N5, Gone, &[]);
    let lb = w.grant(B, 3, &[], A, H, Gone, &[gb, g5]);
    let l5 = w.grant(N5, 4, &[], A, B, Gone, &[]);
    let rd = one_reading(&w);
    assert!(rd.applied.contains(&l5) && rd.dropped == Set::from([d, lb]) && rd.stray == Set::from([d]) && rd.voided.is_empty(), "{rd:?}");
    assert_eq!((rd.role(H, A), rd.role(B, A), rd.role(N5, A)), (Admin, Gone, Admin));
    // trusted, B's removal drops D by its seeds, and N5's removal, holding H's grant, still drops
    // it: void, it loses them, and the reading is the same
    let t = fixed(&w, &[lb]);
    assert!(t.void == Set::from([lb]) && t.roles == rd.roles);
}

/// A void write has no effect: H pairs B and N5; B pairs Z; Z removes H listing B's grant (so it
/// drops H's pairing of N5), then removes B listing nothing, which would drop B's pairing of Z,
/// Z's own standing: void, and the reading is the reading without it held.
#[test]
fn a_void_write_has_no_effect() {
    let mut w = account();
    let gb = w.grant(H, 1, &[], A, B, Admin, &[]);
    w.grant(H, 1, &[], A, N5, Admin, &[]);
    w.grant(B, 2, &[], A, Z, Admin, &[]);
    let zh = w.grant(Z, 3, &[], A, H, Gone, &[gb]);
    let zb = w.grant(Z, 4, &[], A, B, Gone, &[]);
    let rd = one_reading(&w);
    assert!(rd.voided == Set::from([zb]) && rd.applied.contains(&zh) && rd.role(H, A) == Gone && rd.role(N5, A) == Gone);
    assert_eq!(no_effect(&w, &Rules::fixed(), &View::all(&w), &rd, zb), (true, true));
}

/// A lowering whose drops take the grant its own path rests on is void, though another lowering
/// it drops took what that grant replaced: H pairs B and N6; N6 grants B admin again and removes H
/// listing that grant (so it drops H's grant of B); B removes N6 listing nothing, which would drop
/// N6's grant of B, the only one B holds there: void. N6 keeps A and H is removed.
#[test]
fn a_lowering_dropping_the_grant_it_rests_on_is_void() {
    let mut w = account();
    let gb = w.grant(H, 3, &[], A, B, Admin, &[]);
    let g6 = w.grant(H, 3, &[], A, N6, Admin, &[]);
    let again = w.grant(N6, 5, &[], A, B, Admin, &[g6]);
    let l6 = w.grant(N6, 5, &[], A, H, Gone, &[g6, again]);
    let lb = w.grant(B, 6, &[], A, N6, Gone, &[]);
    let rd = one_reading(&w);
    assert!(rd.voided == Set::from([lb]) && rd.applied.contains(&l6) && rd.dropped == Set::from([gb]), "{rd:?}");
    assert_eq!((rd.role(H, A), rd.role(N6, A), rd.role(B, A)), (Gone, Admin, Admin));
    assert_eq!(no_effect(&w, &Rules::fixed(), &View::all(&w), &rd, lb), (true, true));
}

/// H grants B admin at 2 and again at 10; B removes H at 9 listing neither (it drops the grant at
/// 2, its own standing: void) and at 10 listing the first (it drops only the second and keeps its
/// standing by the first): the one at 10 applies, as where the one at 9 is not held.
#[test]
fn an_earlier_void_write_has_no_effect() {
    let mut w = account();
    let g1 = w.grant(H, 2, &[], A, B, Admin, &[]);
    w.grant(H, 10, &[], A, B, Admin, &[]);
    let early = w.grant(B, 9, &[], A, H, Gone, &[]);
    let late = w.grant(B, 10, &[], A, H, Gone, &[g1]);
    let rd = one_reading(&w);
    assert!(rd.voided == Set::from([early]) && rd.applied.contains(&late) && rd.role(H, A) == Gone);
    assert_eq!(no_effect(&w, &Rules::fixed(), &View::all(&w), &rd, early), (true, true));
}

/// Small worlds 830267, 360379 and 234147: forks of three or four admins where a lowering
/// applied at its key keeps its drops once a later lowering drops it.
/// 830267: H pairs B at 1, N5 and N6 at 3; N5 grants N6 admin at 3; at 4 B removes N5 (dropping
/// that grant) and N6 removes H, which would drop H's grant of N6, its only one left: void. N6's
/// removal of B at 8 rests on H's grant and applies, dropping B's removal; N5's grant of N6
/// stays dropped (stray). H, N5 and N6 keep A.
#[test]
fn small_world_830267_judged_once() {
    let mut w = account();
    let gb = w.grant(H, 1, &[], A, B, Admin, &[]);
    let g5 = w.grant(H, 3, &[], A, N5, Admin, &[]);
    let g6 = w.grant(H, 3, &[], A, N6, Admin, &[]);
    let n6 = w.grant(N5, 3, &[], A, N6, Admin, &[gb, g5]);
    let b5 = w.grant(B, 4, &[], A, N5, Gone, &[g6, gb]);
    let h = w.grant(N6, 4, &[], A, H, Gone, &[g5, n6]);
    let b = w.grant(N6, 8, &[], A, B, Gone, &[]);
    let rd = one_reading(&w);
    assert!(rd.voided == Set::from([h]) && rd.applied.contains(&b) && rd.dropped == Set::from([n6, b5]) && rd.stray == Set::from([n6]), "{rd:?}");
    assert_eq!((rd.role(H, A), rd.role(B, A), rd.role(N5, A), rd.role(N6, A)), (Admin, Gone, Admin, Admin));
    assert_eq!(no_effect(&w, &Rules::fixed(), &View::all(&w), &rd, h), (true, true));
}

/// 360379: H pairs B, N6 and N5 at 1; N5 removes H at 1 listing B's and its own grants (dropping
/// H's grant of N6); B removes N5 at 2 (dropping that removal); H removes B at 9 (dropping B's
/// removal). Each holds its role at its key and applies; each drop stands, so N6's grant and N5's
/// removal of H stay dropped though their droppers are dropped (two stray drops): H and N5 keep A.
#[test]
fn small_world_360379_judged_once() {
    let mut w = account();
    let gb = w.grant(H, 1, &[], A, B, Admin, &[]);
    let g6 = w.grant(H, 1, &[], A, N6, Admin, &[gb]);
    let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
    let r5 = w.grant(N5, 1, &[], A, H, Gone, &[gb, g5]);
    let b5 = w.grant(B, 2, &[], A, N5, Gone, &[g5]);
    let hb = w.grant(H, 9, &[], A, B, Gone, &[gb, r5]);
    let rd = one_reading(&w);
    assert!(rd.applied.contains(&hb) && rd.dropped == Set::from([g6, r5, b5]) && rd.stray == Set::from([g6, r5]) && rd.voided.is_empty(), "{rd:?}");
    assert_eq!((rd.role(H, A), rd.role(B, A), rd.role(N5, A), rd.role(N6, A)), (Admin, Gone, Admin, Gone));
}

/// 234147, trusting N6's removal of Z or nothing: H pairs N5; N5 pairs Z; Z removes H (listing
/// both grants) at 3; N5 pairs N6 at 8; N6 removes Z at 8, dropping Z's removal; H removes N6 at
/// 9, dropping N6's removal (trusted, it is void and loses its seeds); N5's removal of H at 10
/// would drop H's grant of N5: void. Z's removal of H stays dropped (stray): H, N5 and Z keep A.
#[test]
fn small_world_234147_judged_once() {
    let mut w = account();
    let g5 = w.grant(H, 3, &[], A, N5, Admin, &[]);
    let gz = w.grant(N5, 3, &[], A, Z, Admin, &[g5]);
    let zh = w.grant(Z, 3, &[], A, H, Gone, &[g5, gz]);
    let g6 = w.grant(N5, 8, &[], A, N6, Admin, &[g5]);
    let r6 = w.grant(N6, 8, &[], A, Z, Gone, &[]);
    let h6 = w.grant(H, 9, &[], A, N6, Gone, &[g5]);
    let last = w.grant(N5, 10, &[], A, H, Gone, &[r6]);
    for t in [&[][..], &[r6]] {
        let rd = fixed(&w, t);
        assert!(rd.voided == Set::from([last]) && rd.applied.is_superset(&Set::from([g5, gz, g6, h6])) && rd.stray == Set::from([zh]), "{t:?} {rd:?}");
        assert_eq!((rd.role(H, A), rd.role(N5, A), rd.role(Z, A), rd.role(N6, A)), (Admin, Admin, Admin, Gone));
        assert_eq!(rd.void.contains(&r6), !t.is_empty());
    }
}

/// What the void check does not read: what a lowering's own drops free (small world 349938, the
/// one of 1,000,000 `tiny` worlds leaving A with no admin). H pairs N6, N6 pairs N5; H removes N6
/// listing that pairing, and removes N6 again listing the first removal (a no-op); N5 removes H
/// listing H's second removal and its grant of N6. N5's path rests on N6's grant, which nothing N5
/// drops touches, so N5's removal applies and drops H's first removal; the restart that drop makes
/// lets H's second removal take N6's grant, which drops N6's grant of N5; N5's removal keeps its
/// verdict. A ends with no admin, trusting nothing, H's first removal (void: the current admin it
/// left in place removed its author) or N5's (void too). Shown: H's second removal, whose seeds
/// take N6's grant of N5 before the walk.
#[test]
fn a_lowerings_check_does_not_read_what_its_drops_free() {
    let mut w = account();
    let g6 = w.grant(H, 1, &[], A, N6, Admin, &[]);
    let g5 = w.grant(N6, 2, &[], A, N5, Admin, &[]);
    let r1 = w.grant(H, 4, &[], A, N6, Gone, &[g5]);
    let r2 = w.grant(H, 4, &[], A, N6, Gone, &[r1]);
    let l = w.grant(N5, 4, &[], A, H, Gone, &[r2, g6]);
    for t in [&[][..], &[r1], &[l]] {
        let rd = fixed(&w, t);
        assert!(rd.applied == Set::from([g6, r2, l]) && rd.dropped == Set::from([g5, r1]) && rd.void == t.iter().copied().collect(), "{t:?} {rd:?}");
        assert!(!rd.roles.iter().any(|(e, r)| e.1 == A && *r == Admin));
        assert_eq!(forks(&w, &Rules::fixed(), &View::all(&w).trusting(t)), vec![r2]);
    }
    let rd = fixed(&w, &[r2]);
    assert!(!rd.applied.contains(&l) && rd.role(H, A) == Admin);
}

/// The void check reads the grant chain back: H pairs Z, Z pairs N5, and N5 removes H listing
/// only Z's grant of it. Its drop of H's grant of Z takes the grant N5's own came through: void,
/// and H keeps A. Control: taking each setter as it stands (Z's grant of N5 as admin), it applies
/// and A is left with no admin.
#[test]
fn a_lowering_dropping_its_granters_grant_is_void() {
    let mut w = account();
    let gz = w.grant(H, 4, &[], A, Z, Admin, &[]);
    let g5 = w.grant(Z, 8, &[], A, N5, Admin, &[]);
    let l = w.grant(N5, 10, &[], A, H, Gone, &[g5]);
    let rd = one_reading(&w);
    assert!(rd.voided == Set::from([l]) && rd.applied == Set::from([gz, g5]) && rd.role(H, A) == Admin, "{rd:?}");
    assert_eq!(no_effect(&w, &Rules::fixed(), &View::all(&w), &rd, l), (true, true));
}

/// A lowering that takes nothing where it is first reached is judged by the restart that gives it
/// the grant: X removes N5 honestly at 3 (`out`, heard by H and listed); the hostile party backdates a
/// removal of N5 to 2 and, with N5's key, a grant of admin to Z after it. Trusting nothing, `out`
/// first takes nothing (N5 is off A already) and the grant does not apply; H's removal drops the
/// backdated removal, the grant applies, and `out`, now taking N5's grant, audits and drops it: Z
/// holds nothing, trusted or not.
#[test]
fn a_lowering_taking_nothing_is_judged_when_a_restart_gives_it_the_grant() {
    let (mut w, ..) = paired();
    let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
    let out = w.grant(X, 3, &[], A, N5, Gone, &[g5]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[out]);
    w.grant(X, 2, &[], A, N5, Gone, &[g5]);
    let gz = w.grant(N5, 2, &[], A, Z, Admin, &[]);
    for t in [&[][..], &[r]] {
        let rd = fixed(&w, t);
        assert!(rd.applied.contains(&r) && rd.applied.contains(&out) && rd.dropped.contains(&gz) && rd.role(Z, A) == Gone, "{t:?} {rd:?}");
    }
}

/// A stray drop costing a role in a fork between admins (the smallest such `tiny` world trusting a
/// lowering that applies): H pairs N5, N5 pairs N6 and B, B pairs Z; N6 removes B; Z removes N6
/// not listing that removal, so it drops it; H removes Z listing nothing, so it drops Z's removal.
/// N6 stays an admin and so does B: N6's removal stays dropped. Trusting H's removal of Z, its
/// seeds take Z's removal before the walk and B is removed: shown as a fork.
#[test]
fn a_stray_drop_in_a_fork_of_admins_is_shown() {
    let mut w = account();
    let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
    let g6 = w.grant(N5, 1, &[], A, N6, Admin, &[g5]);
    let gb = w.grant(N5, 7, &[], A, B, Admin, &[]);
    let gz = w.grant(B, 8, &[], A, Z, Admin, &[gb]);
    let rb = w.grant(N6, 8, &[], A, B, Gone, &[gb, gz, g6]);
    let rn6 = w.grant(Z, 9, &[], A, N6, Gone, &[g5, gz]);
    let rz = w.grant(H, 10, &[], A, Z, Gone, &[]);
    let rd = one_reading(&w);
    assert!(rd.dropped == Set::from([rb, rn6]) && rd.stray == Set::from([rb]) && rd.applied.contains(&rz), "{rd:?}");
    assert_eq!((rd.role(B, A), rd.role(N6, A), rd.role(Z, A)), (Admin, Admin, Gone));
    assert_eq!(forks(&w, &Rules::fixed(), &View::all(&w)), vec![rz]);
    let t = fixed(&w, &[rz]);
    assert!(t.void.is_empty() && t.applied.contains(&rb) && t.role(B, A) == Gone);
}

/// The hostile party's lowering stamped just after the honest removal, aimed at what the removal rests
/// on (M's grant of H), by X or by a made-up key X granted backdated, holds nothing at its key in
/// the walk where the removal applies. Backdated before the removal it applies only where the
/// removal is not trusted, shown as a fork.
#[test]
fn a_removed_admins_lowering_after_the_removal_holds_nothing() {
    for by_z in [false, true] {
        let mut w = minted_by(M);
        let gh = w.grant(M, 1, &[], A, H, Admin, &[]);
        let gx = w.grant(M, 1, &[], A, X, Admin, &[]);
        let by = if by_z { w.grant(X, 4, &[], A, Z, Admin, &[gx]); Z } else { X };
        let r = w.grant(H, 6, &[], A, X, Gone, &[]);
        w.grant(by, 7, &[], A, M, Gone, &[gx]);
        w.grant(by, 7, &[], A, H, Gone, &[gx, gh]);
        for t in [&[][..], &[r]] {
            let rd = fixed(&w, t);
            assert!(rd.applied.contains(&r) && rd.voided.is_empty() && (rd.role(H, A), rd.role(X, A), rd.role(Z, A)) == (Admin, Gone, Gone), "{by_z} {t:?}");
        }
    }
    let mut w = minted_by(M);
    w.grant(M, 1, &[], A, H, Admin, &[]);
    let gx = w.grant(M, 1, &[], A, X, Admin, &[]);
    w.grant(X, 4, &[], A, M, Gone, &[gx]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    assert_eq!(fixed(&w, &[]).role(H, A), Gone);
    assert_eq!(forks(&w, &Rules::fixed(), &View::all(&w)), vec![r]);
    let rd = fixed(&w, &[r]);
    assert!((rd.role(H, A), rd.role(X, A), rd.role(M, A)) == (Admin, Gone, Admin) && rd.void.is_empty());
}

/// The counter-removal is a side (spec/validity.md §5.2), told beside the sides deciding
/// together. X lowers B to write (L1), then removes it (L2); B, holding neither, removes X
/// stamped between them (R: a seed of L2, not of L1). A node trusting L2 (held first): trusting
/// nothing reads the same (L1 voids R anyway), so L2 decides nothing together, and R, taken by
/// L2's seeds, is no open fork; choosing R keeps B and drops X, so L2 is told by its counter-removal.
/// Control `-untold`: nothing is shown, and the node silently keeps X.
#[test]
fn an_inert_side_is_told_by_its_counter_removal() {
    let f = Rules::fixed();
    let (mut w, ..) = paired();
    let l1 = w.grant(X, 2, &[], A, B, Write, &[]);
    let l2 = w.grant(X, 4, &[], A, B, Gone, &[]);
    let r = w.grant(B, 3, &[], A, X, Gone, &[]);
    let v = View::all(&w).trusting(&[l2]);
    let rd = judge(&w, &f, &v);
    assert!(rd.applied.contains(&l1) && rd.role(X, A) == Admin && rd.role(B, A) == Gone, "{rd:?}");
    assert!(deciding(&w, &f, &v, &v.trust).is_empty() && forks(&w, &f, &v).is_empty());
    let chose = judge(&w, &f, &choose(&w, &f, &v, r));
    assert!(chose.role(X, A) == Gone && chose.role(B, A) == Admin, "{chose:?}");
    assert_eq!(countered(&w, &f, &v), vec![r]);
    assert!(countered(&w, &Rules { sides: Sides::Untold, ..f }, &v).is_empty());
}

/// spec/validity.md §5.2 Sides: a fork's seeds never take what a walk failing
/// R takes. H, in one commit, gives N6 write and lowers itself to read, then grants Z admin
/// listing it; Z lowers H to write may-grant (R), naming only that grant. Trusted, R fails, takes
/// H's self-removal and N6's grant with it, and applies: a fork with no seed, N6's grant (which R's
/// value lets sign) dropped where R is trusted (perm hand
/// `a_forks_seeds_never_take_what_failing_it_takes`).
#[test]
fn a_forks_seeds_never_take_what_failing_it_takes() {
    let f = Rules::purging();
    let mut w = account();
    let c = w.commit(H, 3, &[], A, vec![Kind::set(N6, Write), Kind::set(H, Role::Read)]);
    let z = w.grant(H, 3, &[], A, Z, Admin, &[c[0]]);
    let r = w.push(Z, 12, &[], A, Kind::set(H, Write).may_grant().listing(list(&[z])));
    assert_eq!(forks(&w, &f, &View::all(&w)), vec![r]);
    let v = View::all(&w).trusting(&[r]);
    assert!(judge(&w, &f, &v).applied.contains(&r) && !judge(&w, &f, &v).applied.contains(&c[0]));
}

// ---- What could have applied (spec/validity.md §1.9) ----

/// Whatever a node reads as applied, in any pass, holding any part of the commits and trusting any
/// lowering, could have applied at every node that holds as much. `how`'s first failing world.
fn could_misses(worlds: u64, how: Could) -> (u64, u64, Option<String>) {
    let (mut applied, mut refused) = (0, 0);
    for i in 0..worlds {
        for m in 0..4 {
            let t = tiny_world(i, TinyMode { flags: m == 1, detached: m == 2, keys: m == 3, honest: Honesty::None }, &Rules::fixed());
            let w = &t.w;
            let mut rng = Rng::thread(0xc0d, i as usize);
            let all = could(w, &View::all(w).held, how);
            refused += order(w, &View::all(w).held).len() as u64 - all.len() as u64;
            for part in 0..4 {
                let cids: Set = (0..w.commits.len()).filter(|&k| w.cid(k) == k && (part == 0 || rng.below(4) > 0)).collect();
                let held: Set = (0..w.commits.len()).filter(|&k| cids.contains(&w.cid(k))).collect();
                let mut v = View { held: held.clone(), trust: Set::new() };
                if let Some(&r) = t.v.trust.iter().next().filter(|r| held.contains(r)) {
                    v = v.trusting(&[r]);
                } else if let Some(r) = held.iter().copied().filter(|&r| Rules::fixed().lowering(w, r).is_some() && !w.leave(r)).nth(part) {
                    v = v.trusting(&[r]);
                }
                let ever = judge(w, &Rules::fixed(), &v).ever;
                let here = could(w, &held, how);
                applied += ever.len() as u64;
                if let Some(x) = ever.iter().find(|x| !here.contains(x)).or_else(|| here.iter().find(|x| how == Could::Rule && !all.contains(x))) {
                    return (applied, refused, Some(format!("world {i} mode {m}: {x}: {:?}\nheld {held:?} {:#?}", w.commits[*x], w.commits)));
                }
            }
        }
    }
    (applied, refused, None)
}

/// Holds by hand over 20,000 worlds of each kind too. Control: the literal reading, refused where a
/// may-grant holder grants again one that was removed.
#[test]
#[ignore = "property"]
fn whatever_applies_could_have_plain() {
    let (applied, refused, miss) = could_misses(2000, Could::Rule);
    assert!(miss.is_none() && applied > 0 && refused > 0, "{applied} {refused} {miss:?}");
    assert!(could_misses(2000, Could::Literal).2.is_some());
}
