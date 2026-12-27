//! Hand worlds: one counterpart per rule-naming hand test of roles-model `paths` (src/paths/tests.rs,
//! same names), each read here and by the model at the views the model's test reads, so every
//! rule has a small named world besides the random runs (`agree`).
//! spec/permissions.md §1, §2, spec/validity.md §1.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::{agree, agree_all, may_grant_world, paired, rows, walk};
use osis_perm::paths::Verdict;
use roles_model::paths::*;
use roles_model::Role::{Admin, None as Gone, Read, Write};

// ---- Descent, self-removal by path end, `until` ----

#[test]
fn descent_leaves_and_until() {
    rows(&[
        // spec/permissions.md §1.4 Paths: a write by descent rests on the record grants; a lowering of a record
        // grant audits what goes through it.
        ("a_write_by_descent_is_judged_along_the_record_grants", || {
            let (mut w, ..) = paired();
            w.grant(H, 3, &[A, T1], D1, A2, Write, &[]);
            let low = w.grant(H, 5, &[A], D1, T1, Gone, &[]);
            (w, vec![vec![], vec![low]])
        }),
        // spec/permissions.md §1.4 Direct mark: H takes admin on T1 (its direct grant, by [A]) and removes A's
        // record grant on T1 by the descent []: later content and grants by H stated along the descent or
        // through [A] rest on the removed record grant and apply nowhere; marking the hop H to T1 direct
        // (H's own grant), they apply, as in the model.
        ("a_detached_things_owner_writes_it_only_by_a_marked_direct_hop", || {
            let mut w = account();
            let g = w.grant(H, 1, &[A], T1, H, Admin, &[]);
            let cut = w.grant(H, 2, &[], T1, A, Gone, &[g]);
            w.grant(H, 4, &[], T1, B, Write, &[]);
            w.grant(H, 4, &[A], T1, N5, Write, &[]);
            w.content(H, 3, &[], T1);
            w.content(H, 3, &[A], T1);
            w.push_marked(H, 3, &[], T1, Kind::Content, &[0]);
            w.push_marked(H, 5, &[], T1, Kind::set(Z, Write), &[0]);
            (w, vec![vec![], vec![cut]])
        }),
        // The one-encoding rule (spec/permissions.md §1.4 Path, Direct mark): a mark on a hop not otherwise read as a
        // descent of two steps or more applies nowhere (B's direct grant; A's record grant, on H's path
        // through A; a hop past the members); H's marked hop applies where it holds a direct grant, nowhere
        // before. A's own writes stand nowhere: its record names a mint admin, so its key hop gives
        // nothing.
        ("a_mark_off_a_descent_of_two_steps_applies_nowhere", || {
            let mut w = account();
            w.content(H, 2, &[A], T1);
            w.push_marked(H, 2, &[A], T1, Kind::Content, &[0]);
            w.push_marked(H, 2, &[A], T1, Kind::Content, &[1]);
            w.push_marked(H, 2, &[A], T1, Kind::set(Z, Write), &[1]);
            w.push(H, 1, &[A], T1, Kind::set(B, Admin));
            w.content(B, 2, &[], T1);
            w.push_marked(B, 2, &[], T1, Kind::Content, &[0]);
            w.push_marked(B, 2, &[], T1, Kind::set(N5, Write), &[0]);
            w.content(A, 2, &[], T1);
            w.push_marked(A, 2, &[], T1, Kind::Content, &[0]);
            w.push_marked(B, 2, &[], T1, Kind::Content, &[1]);
            w.push_marked(H, 2, &[], T1, Kind::Content, &[0]);
            w.push_marked(H, 2, &[], T1, Kind::set(Z, Write), &[0]);
            w.content(H, 2, &[], T1);
            w.push(H, 3, &[A], T1, Kind::set(H, Write));
            w.push_marked(H, 4, &[], T1, Kind::Content, &[0]);
            (w, vec![vec![]])
        }),
        // The hostile party with the far ancestor's key (spec/permissions.md §1.4 Path, Direct mark): backdated marked writes
        // fall with the removal of H's direct grant, trusted or not.
        ("a_removed_far_ancestors_backdated_marked_writes_fall", || {
            let mut w = account();
            let gh = w.push(H, 1, &[A], T1, Kind::set(H, Admin));
            let gb = w.push(H, 1, &[A], T1, Kind::set(B, Admin));
            w.push(H, 2, &[], T1, Kind::set(A, Gone).listing(list(&[gh, gb])));
            let r = w.push(B, 5, &[], T1, Kind::set(H, Gone));
            w.push_marked(H, 4, &[], T1, Kind::Content, &[0]);
            w.push_marked(H, 4, &[], T1, Kind::set(Z, Admin), &[0]);
            w.push(H, 4, &[], T1, Kind::set(N5, Admin));
            (w, vec![vec![], vec![r]])
        }),
        // spec/validity.md §1.4: a lowering of h strikes a self-removal of h it does not name (control `-leave`).
        ("a_backdated_leave_undoes_nothing_the_removed_node_made", || {
            let (mut w, _, gb) = paired();
            let down = w.grant(X, 3, &[], A, B, Write, &[gb]);
            let g5 = w.grant(X, 3, &[], A, N5, Admin, &[]);
            let r = w.grant(H, 6, &[], A, X, Gone, &[down, g5]);
            w.grant(X, 2, &[], A, X, Gone, &[]);
            (w, vec![vec![r], vec![]])
        }),
        // spec/validity.md §1.4: a lowering strikes every self-removal of its grant it does not name,
        // whatever the leave needs (control `-leave-by-need`).
        ("a_lowered_partys_backdated_leave_undoes_nothing_listed", || {
            let mut w = account();
            w.grant(H, 1, &[], A, X, Admin, &[]);
            let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
            let out = w.grant(X, 3, &[], A, N5, Gone, &[g5]);
            let gz = w.grant(X, 3, &[], A, Z, Write, &[]);
            let r = w.grant(H, 6, &[], A, X, Write, &[out, gz]);
            w.grant(X, 2, &[], A, X, Read, &[]);
            (w, vec![vec![], vec![r]])
        }),
        ("a_actor_raises_no_fork_by_a_part_past_its_withheld_leave", || {
            let mut w = account();
            w.grant(H, 1, &[], A, X, Read, &[]);
            let junk = w.grant(X, 3, &[], A, Z, Admin, &[]);
            let r = w.grant(H, 5, &[], A, X, Write, &[junk]);
            w.grant(X, 2, &[], A, X, Gone, &[]);
            (w, vec![vec![], vec![r]])
        }),
        // A lowered party's backdated leave, then its honest leave after the lowering, then a
        // removal listing neither.
        ("a_lowered_then_removed_partys_leaves_undo_nothing_listed", || {
            let (mut w, ..) = paired();
            let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
            let out = w.grant(X, 3, &[], A, N5, Gone, &[g5]);
            let r1 = w.grant(H, 6, &[], A, X, Write, &[out]);
            w.grant(X, 7, &[], A, X, Read, &[]);
            let r2 = w.grant(H, 9, &[], A, X, Gone, &[out]);
            w.grant(X, 2, &[], A, X, Read, &[]);
            (w, vec![vec![], vec![r1], vec![r2], vec![r1, r2]])
        }),
        // A leave of an actor thing's grant by a member through it, backdated before what its
        // lowering lists.
        ("a_members_leave_for_its_thing_undoes_nothing_its_lowering_lists", || {
            let (mut w, ..) = paired();
            w.grant(K, 1, &[], A2, X, Admin, &[]);
            let g2 = w.grant(B, 1, &[A], T1, A2, Admin, &[]);
            let gn = w.grant(K, 3, &[A2], T1, N6, Admin, &[]);
            let r = w.grant(B, 6, &[A], T1, A2, Write, &[g2, gn]);
            w.grant(X, 2, &[A2], T1, A2, Gone, &[]);
            (w, vec![vec![], vec![r]])
        }),
        // Leaves after a fork: X removes H, H removes X unseen, then each leaves (agreement only).
        ("a_leave_after_a_fork", || {
            let (mut w, gx, gb) = paired();
            let xh = w.grant(X, 5, &[], A, H, Gone, &[gx, gb]);
            let hx = w.grant(H, 6, &[], A, X, Gone, &[]);
            w.grant(X, 7, &[], A, X, Gone, &[]);
            w.grant(H, 8, &[], A, H, Read, &[]);
            (w, vec![vec![], vec![xh], vec![hx]])
        }),
        ("a_backdated_leave_shields_nothing_from_the_removal", || {
            let (mut w, ..) = paired();
            w.grant(X, 4, &[], A, Z, Admin, &[]);
            w.grant(X, 5, &[], A, X, Gone, &[]);
            let r = w.grant(H, 6, &[], A, X, Gone, &[]);
            (w, vec![vec![r], vec![]])
        }),
        ("a_actor_things_leave_is_put_in_question_by_a_removal_of_its_grant", || {
            let mut w = account();
            w.grant(H, 1, &[], A, X, Admin, &[]);
            w.grant(H, 1, &[], A, B, Admin, &[]);
            let g2 = w.grant(H, 1, &[A], T1, A2, Admin, &[]);
            w.grant(X, 2, &[A], T1, A, Gone, &[]);
            let gn = w.grant(B, 3, &[A], T1, N6, Write, &[]);
            let rk = w.grant(K, 6, &[A2], T1, A, Gone, &[g2, gn]);
            (w, vec![vec![], vec![rk]])
        }),
    ]);
}

// A final hop marked direct is the path's last grant (spec/permissions.md §1.4 Path's last grant): the path's
// may-grant reads the direct grant, as the model.
#[test]
fn a_marked_final_hop_is_the_last_grant() {
    let mut w = account();
    let gh = w.push(H, 1, &[A], T1, Kind::set(H, Admin));
    let gb = w.push(H, 1, &[A], T1, Kind::set(B, Admin));
    w.push(H, 2, &[], T1, Kind::set(A, Gone).listing(list(&[gh, gb])));
    w.push_marked(H, 3, &[], T1, Kind::set(B, Gone), &[0]);
    agree_all(&w, &[]);
    let mut w = account();
    let gh = w.push(H, 1, &[A], T1, Kind::set(H, Read).may_grant());
    let gb = w.push(H, 1, &[A], T1, Kind::set(B, Admin));
    w.push(B, 2, &[], T1, Kind::set(A, Gone).listing(list(&[gh, gb])));
    w.push_marked(H, 3, &[], T1, Kind::set(Z, Read), &[0]);
    w.push_marked(H, 3, &[], T1, Kind::set(N5, Write), &[0]);
    agree_all(&w, &[]);
}

// Two routes, two claims (spec/permissions.md §1.4 Path, Direct mark): a remover takes both, as the model.
#[test]
fn a_party_with_both_routes_is_cut_off_by_removing_both() {
    for listed in [true, false] {
        let mut w = account();
        let gh = w.push(H, 1, &[A], T1, Kind::set(H, Admin));
        let gb = w.push(H, 1, &[A], T1, Kind::set(B, Admin));
        let detach = w.push(B, 3, &[], T1, Kind::set(A, Gone).listing(list(&[gh, gb])));
        w.content(H, 4, &[], T1);
        let marked = w.push_marked(H, 4, &[], T1, Kind::Content, &[0]);
        let list = if listed { vec![marked] } else { vec![] };
        let r = w.push(B, 5, &[], T1, Kind::set(H, Gone).listing(list.iter().collect()));
        w.push_marked(H, 6, &[], T1, Kind::Content, &[0]);
        agree_all(&w, &[]);
        agree_all(&w, &[r]);
        agree_all(&w, &[detach]);
    }
}

// A self-removal rewriting its actor's own admin unchanged gives nothing: B's removal of H, taking H's grant of B, falls.
#[test]
fn a_self_rewrite_keeps_no_admin_its_grant_lost() {
    for rewrite in [false, true] {
        let mut w = account();
        w.push(H, 1, &[], A, Kind::set(B, Admin));
        if rewrite {
            w.push(B, 2, &[], A, Kind::set(B, Admin));
        }
        let r = w.push(B, 3, &[], A, Kind::set(H, Gone));
        agree_all(&w, &[]);
        agree_all(&w, &[r]);
        let (_, p) = super::walk(&w, &View::all(&w));
        assert_eq!(p.applies(&super::input(&w, &View::all(&w)).ids[&r]), Some(false), "{rewrite}");
    }
}

// roles-model `a_marked_hop_under_a_removal_with_a_list`: a grant along a marked direct hop of a
// detached thing, under a removal listing other writes, and the grant or not.
#[test]
fn a_marked_hop_under_a_removal_with_a_list() {
    for (marked, listed) in [(true, true), (true, false), (false, true)] {
        let mut w = account();
        let gs: Vec<Id> = [H, B, N5].iter().map(|&h| w.push(H, 1, &[A], T1, Kind::set(h, Admin))).collect();
        w.push(H, 2, &[], T1, Kind::set(A, Gone).listing(list(&gs)));
        let gx = w.push_marked(H, 3, &[], T1, Kind::set(X, Write), if marked { &[0] } else { &[] });
        let hc = w.push_marked(H, 4, &[], T1, Kind::Content, &[0]);
        w.content(X, 5, &[], T1);
        let list = if listed { vec![hc, gx] } else { vec![hc] };
        let r = w.push(B, 6, &[], T1, Kind::set(H, Gone).listing(list.iter().collect()));
        agree_all(&w, &[]);
        agree_all(&w, &[r]);
    }
}

// spec/permissions.md §2.3: a self-removal (a path ending at the actor) audits nothing and raises
// nothing.
#[test]
fn a_self_removal_by_path_end_audits_nothing() {
    let (mut w, ..) = paired();
    w.grant(B, 2, &[], A, N5, Admin, &[]);
    w.grant(B, 3, &[], A, B, Gone, &[]);
    agree_all(&w, &[]);
    let (mut w, ..) = paired();
    w.grant(B, 2, &[], A, N5, Admin, &[]);
    let r = w.grant(H, 3, &[], A, B, Gone, &[]);
    agree_all(&w, &[]);
    agree_all(&w, &[r]);
    let mut w = account();
    w.grant(H, 1, &[A], T1, A2, Write, &[]);
    w.grant(K, 3, &[A2], T1, A2, Gone, &[]);
    agree_all(&w, &[]);
    let mut w = account();
    w.grant(H, 1, &[A], T1, A2, Write, &[]);
    w.grant(K, 2, &[A2], T1, A2, Admin, &[]);
    agree_all(&w, &[]);
}

#[test]
fn a_timed_self_removal_is_put_in_question_like_a_leave() {
    for (role, until) in [(Admin, 2), (Write, 20)] {
        let (mut w, _, gb) = paired();
        let down = w.grant(X, 3, &[], A, B, Write, &[gb]);
        let g5 = w.grant(X, 3, &[], A, N5, Admin, &[]);
        let r = w.grant(H, 6, &[], A, X, Gone, &[down, g5]);
        let timed = w.grant(X, 1, &[], A, X, role, &[]);
        w.set_until(timed, until);
        agree_all(&w, &[r]);
        agree_all(&w, &[]);
    }
}

// spec/validity.md §1.4: an `until` passing audits nothing; the next explicit write does.
#[test]
fn an_until_passing_audits_nothing_the_next_explicit_write_does() {
    let mut w = account();
    let gb = w.grant(H, 1, &[], A, B, Admin, &[]);
    w.set_until(gb, 5);
    w.grant(B, 3, &[], A, N5, Admin, &[]);
    agree_all(&w, &[]);
    let r = w.grant(H, 7, &[], A, B, Gone, &[]);
    agree_all(&w, &[]);
    agree_all(&w, &[r]);
}

// ---- Mutual removal ----

// Two admins removing each other, at every held subset and trust.
#[test]
fn two_nodes_removing_each_other_never_leave_no_admin() {
    let mut w = account();
    let gx = w.grant(H, 1, &[], A, X, Admin, &[]);
    let rh = w.grant(H, 6, &[], A, X, Gone, &[]);
    let rx = w.grant(X, 6, &[], A, H, Gone, &[gx]);
    let pick = |bits: u32, ids: &[Id]| -> Set { ids.iter().enumerate().filter(|(k, _)| bits >> k & 1 == 1).map(|(_, i)| *i).collect() };
    for h in 0..8u32 {
        for t in 0..4u32 {
            agree(&w, &View { held: pick(h, &[gx, rh, rx]), trust: pick(t, &[rh, rx]) });
        }
    }
}

#[test]
fn a_removed_admins_lowering_after_the_removal_holds_nothing() {
    for by_z in [false, true] {
        let mut w = minted_by(M);
        let gh = w.grant(M, 1, &[], A, H, Admin, &[]);
        let gx = w.grant(M, 1, &[], A, X, Admin, &[]);
        let by = if by_z {
            w.grant(X, 4, &[], A, Z, Admin, &[gx]);
            Z
        } else {
            X
        };
        let r = w.grant(H, 6, &[], A, X, Gone, &[]);
        w.grant(by, 7, &[], A, M, Gone, &[gx]);
        w.grant(by, 7, &[], A, H, Gone, &[gx, gh]);
        agree_all(&w, &[]);
        agree_all(&w, &[r]);
    }
    let mut w = minted_by(M);
    w.grant(M, 1, &[], A, H, Admin, &[]);
    let gx = w.grant(M, 1, &[], A, X, Admin, &[]);
    w.grant(X, 4, &[], A, M, Gone, &[gx]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    agree_all(&w, &[]);
    agree_all(&w, &[r]);
}

// ---- Nothing is exempt ----

// spec/validity.md §1.7: nothing is exempt from a lowering's list.
#[test]
fn nothing_through_the_removed_grant_is_exempt() {
    let (mut w, ..) = paired();
    w.grant(X, 2, &[], A, Z, Admin, &[]);
    w.grant(Z, 3, &[], A, H, Admin, &[]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    agree_all(&w, &[r]);
    agree_all(&w, &[]);
    let (mut w, ..) = paired();
    let tg = w.grant(X, 2, &[], A, H, Admin, &[]);
    w.set_until(tg, 7);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    agree_all(&w, &[r]);
    agree_all(&w, &[]);
}

#[test]
fn a_removal_of_two_hops_holds_against_a_lowering_above_its_author() {
    let (mut w, ..) = paired();
    w.grant(K, 1, &[], A2, X, Admin, &[]);
    let gs = w.grant(B, 2, &[A], T1, A2, Admin, &[]);
    w.grant(X, 5, &[A2], T1, A, Gone, &[gs]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    let r3 = w.grant(B, 6, &[A], T1, A2, Gone, &[]);
    agree_all(&w, &[]);
    agree_all(&w, &[r, r3]);
    w.grant(X, 5, &[A], T1, A, Gone, &[]);
    agree_all(&w, &[r, r3]);
}

// ---- May-grant and finalizes ----

/// The model's `a_may_grant_grant_needs_the_flag_on_every_hop`: M holds admin on T (both minted by
/// H); B writes M without the flag, X with it. Each grants on T through [M]: B's grant (Z read) and
/// X's (K read).
fn flag_every_hop() -> (World, Id, Id) {
    const M: Thing = 41;
    const T: Thing = 42;
    let mut w = World::new(&[(H, M), (H, T)]);
    w.grant(H, 1, &[], T, M, Admin, &[]);
    w.grant(H, 1, &[], M, B, Write, &[]);
    w.grant_flagged(H, 1, &[], M, X, Write, &[]);
    w.grant_flagged(H, 1, &[], M, N5, Read, &[]);
    let flagless = w.push(B, 2, &[M], T, Kind::set(Z, Read));
    let flagged = w.push(X, 2, &[M], T, Kind::set(K, Read));
    w.push(X, 2, &[M], T, Kind::set(A2, Write).may_grant());
    w.push(X, 2, &[M], T, Kind::set(N6, Admin));
    w.push(N5, 3, &[M], T, Kind::set(G, Read));
    w.push(N5, 3, &[M], T, Kind::set(GU, Write));
    (w, flagless, flagged)
}

// spec/permissions.md §2.3 Path's may-grant: every hop lets grant. A writer of M without the flag
// grants nothing on T through M, though M administers T; one with the flag does, by the same path.
#[test]
fn a_flagless_writer_grants_nothing_through_an_admin_actor() {
    let (w, flagless, flagged) = flag_every_hop();
    let (inp, p) = super::walk(&w, &View::all(&w));
    assert_eq!(p.applies(&inp.ids[&flagless]), Some(false));
    assert_eq!(p.applies(&inp.ids[&flagged]), Some(true));
}

#[test]
fn may_grant_and_finalizes() {
    rows(&[
        // notes/write-path.md §1 G1, G2: a may-grant grant applies by its path's flag (controls
        // `-no-flag`, `-flag-last`, `-last-hop`).
        ("a_may_grant_grant_needs_the_flag_on_every_hop", || (flag_every_hop().0, vec![vec![]])),
        ("a_may_grant_grant_applies_by_its_paths_flag", || {
            let mut w = may_grant_world();
            w.push(X, 2, &[A2, GU], T1, Kind::set(Z, Read));
            w.push(X, 2, &[A2, GU], T1, Kind::set(N6, Write));
            w.push(X, 2, &[A2], T1, Kind::set(N5, Read));
            w.push(X, 3, &[A2, GU], T1, Kind::set(Z, Read).until(9));
            w.push(X, 4, &[A2, GU], T1, Kind::set(Z, Gone));
            (w, vec![vec![]])
        }),
        ("a_may_grant_grant_needs_its_role_on_every_hop", || {
            let mut w = account();
            w.push(H, 1, &[A], T1, Kind::set(GU, Write).may_grant());
            w.grant_flagged(K, 1, &[], A2, X, Read, &[]);
            w.push(X, 2, &[A2, GU], T1, Kind::set(Z, Read));
            w.push(X, 2, &[A2, GU], T1, Kind::set(N6, Write));
            (w, vec![vec![]])
        }),
        // spec/validity.md §1.4: a lowering falls in role or flag (control `-admin-falls`).
        ("a_may_grant_grant_by_a_removed_writer_falls_unless_listed", || {
            let mut w = may_grant_world();
            let z = w.push(X, 3, &[A2, GU], T1, Kind::set(Z, Read));
            w.push(X, 4, &[A2, GU], T1, Kind::set(N6, Read));
            let r = w.grant(K, 6, &[], A2, X, Gone, &[z]);
            (w, vec![vec![], vec![r]])
        }),
    ]);
}

// spec/permissions.md §2.3 (Finalize).
#[test]
fn a_finalize_ends_an_ended_grant_and_a_may_grant_grant_follows_it() {
    let mut w = may_grant_world();
    w.push(X, 2, &[A2, GU], T1, Kind::set(Z, Read).until(4));
    w.push(K, 3, &[A2], T1, Kind::finalize(Z));
    w.push(X, 2, &[A2, GU], T1, Kind::set(N6, Read));
    w.push(N6, 3, &[], T1, Kind::finalize(Z));
    let fin = w.push(K, 4, &[A2], T1, Kind::finalize(Z));
    w.push(X, 5, &[A2, GU], T1, Kind::set(Z, Read));
    agree_all(&w, &[]);
    agree(&w, &View::all(&w).without(&[fin]));
    let mut w = may_grant_world();
    w.grant(H, 1, &[], A, B, Admin, &[]);
    w.push(H, 2, &[A], T1, Kind::set(N6, Admin).until(4));
    w.push(K, 5, &[A2], T1, Kind::finalize(N6));
    w.push(B, 6, &[A], T1, Kind::finalize(N6));
    agree_all(&w, &[]);
}

// spec/validity.md §1.5, §1.8: Alice and Bob take each other's role, undecided. Alice's finalize of Zoe's role, which has not
// ended, falls whoever of them is right, so a list leaves it out; one of a role that may have ended is undecided and is
// named. Either way Zoe holds what she held.
#[test]
fn a_finalize_of_a_role_that_surely_stands_falls_beside_a_fork() {
    for ends in [None, Some(5)] {
        let mut w = minted_by(H);
        let bob = w.push(H, 1, &[], A, Kind::set(B, Admin));
        let k = Kind::set(Z, Read);
        let zoe = w.push(H, 2, &[], A, ends.into_iter().fold(k, |k, u| k.until(u)));
        w.grant(B, 6, &[], A, H, Gone, &[bob, zoe]);
        w.grant(H, 6, &[], A, B, Gone, &[]);
        let fin = w.push(H, 8, &[], A, Kind::finalize(Z));
        let v = View::all(&w);
        agree(&w, &v);
        let (inp, p) = walk(&w, &v);
        let id = inp.ids[&fin];
        let all = inp.ids.values().map(|x| x.0).collect();
        let out = p.unlisted(&all, &[], super::ms(9));
        assert_eq!((p.verdicts(false)[&id][0], out.contains(&id.0)), if ends.is_none() { (Some(Verdict::Falls), true) } else { (Some(Verdict::Open), false) });
        assert_eq!(p.last_role(&super::actor(Z), &super::tid(A)).0, ends.is_none().then_some(osis_base::Role::Read));
    }
}

// spec/permissions.md §2.3 (Finalize): a finalize is a shape: a frontier-less removal of one's own
// grant by path end is a self-removal, along a path ending elsewhere an explicit removal.
#[test]
fn a_frontier_less_removal_of_ones_own_grant_is_no_finalize() {
    let mut w = may_grant_world();
    w.push(X, 2, &[A2, GU], T1, Kind::set(Z, Read).until(4));
    w.push(Z, 3, &[], T1, Kind::finalize(Z));
    w.push(K, 4, &[A2], T1, Kind::finalize(Z));
    agree_all(&w, &[]);
    let mut w = account();
    w.grant(H, 1, &[], A, Z, Admin, &[]);
    w.push(H, 1, &[A], T1, Kind::set(Z, Admin).until(3));
    w.grant(Z, 2, &[], T1, N5, Write, &[]);
    w.push(Z, 5, &[A], T1, Kind::finalize(Z));
    agree_all(&w, &[]);
}

// spec/permissions.md §2.3 (Self-removal): it lowers in every component; a removal always lowers.
#[test]
fn a_self_removal_lowers_in_every_component() {
    for k in [Kind::set(Z, Gone), Kind::set(Z, Read).until(5), Kind::set(Z, Read).until(9).may_grant(), Kind::set(Z, Read)] {
        let mut w = may_grant_world();
        w.push(X, 2, &[A2, GU], T1, Kind::set(Z, Read).until(9));
        w.push(Z, 3, &[], T1, k);
        agree_all(&w, &[]);
    }
}

#[test]
fn the_explicit_removal_after_a_finalize_audits_the_grants_made_by_flag() {
    let mut w = account();
    let l = N6;
    w.push(H, 1, &[A], T1, Kind::set(l, Write).may_grant().until(5));
    let z = w.push(l, 2, &[], T1, Kind::set(Z, Write));
    w.push(l, 3, &[], T1, Kind::set(N5, Write));
    w.push(B, 6, &[A], T1, Kind::finalize(l));
    w.grant(H, 1, &[], A, B, Admin, &[]);
    agree_all(&w, &[]);
    let r = w.grant(H, 7, &[A], T1, l, Gone, &[z]);
    agree_all(&w, &[]);
    agree_all(&w, &[r]);
}

#[test]
fn a_write_clearing_the_flag_audits_the_grants_made_by_it() {
    let mut w = may_grant_world();
    let z = w.push(X, 2, &[A2, GU], T1, Kind::set(Z, Read));
    let plain = w.push(B, 5, &[A], T1, Kind::set(GU, Read));
    w.grant(H, 1, &[], A, B, Admin, &[]);
    agree_all(&w, &[]);
    agree_all(&w, &[plain]);
    w.edit(plain, |k| k.listing(Set::from([z])));
    agree_all(&w, &[]);
}

// G5 with the flag below the role it was granted at (the level it may grant up to, the role, falls
// with it): N5 holds write with the flag on A and grants Z read and N6 write by it; H lowers N5 to
// read with the flag (N6's grant falls, Z's stands), then sets it to write without the flag (Z's
// falls, or stands where listed).
#[test]
fn a_flag_kept_below_the_granted_role_keeps_the_grants_it_still_covers() {
    let mut w = account();
    w.push(H, 1, &[], A, Kind::set(N5, Write).may_grant());
    let z = w.push(N5, 2, &[], A, Kind::set(Z, Read));
    w.push(N5, 2, &[], A, Kind::set(N6, Write).may_grant());
    let down = w.push(H, 3, &[], A, Kind::set(N5, Read).may_grant());
    let plain = w.push(H, 4, &[], A, Kind::set(N5, Write));
    let roles = |w: &World| {
        let rd = judge(w, &super::rules(), &View::all(w));
        (rd.role(Z, A), rd.role(N6, A))
    };
    assert_eq!(roles(&w), (Gone, Gone));
    agree_all(&w, &[]);
    agree_all(&w, &[down, plain]);
    let v = View::all(&w).without(&[plain]);
    let rd = judge(&w, &super::rules(), &v);
    assert_eq!((rd.role(Z, A), rd.role(N6, A)), (Read, Gone));
    agree(&w, &v);
    w.edit(plain, |k| k.listing(Set::from([z])));
    assert_eq!(roles(&w), (Read, Gone));
    agree_all(&w, &[]);
}

// ---- Several grant writes in one commit ----

// spec/validity.md §1.2: a commit's lowerings are judged each by itself.
#[test]
fn a_commits_removals_of_its_two_grounds_are_judged_apart() {
    let mut w = account();
    w.grant(H, 1, &[], A, B, Admin, &[]);
    w.grant(H, 1, &[], A, N5, Admin, &[]);
    w.grant(B, 2, &[], A, X, Admin, &[]);
    w.grant(N5, 3, &[], A, X, Admin, &[]);
    let ids = w.commit(X, 5, &[], A, vec![Kind::set(N5, Gone), Kind::set(B, Gone)]);
    agree_all(&w, &[]);
    agree_all(&w, &[ids[0]]);
}

// spec/validity.md §1.2: no part of a commit says anything of another; two parts on one grant are bad input.
#[test]
fn a_commit_of_several_writes_is_judged_part_by_part() {
    let (mut w, ..) = paired();
    let ga = w.grant(H, 1, &[A, T1], D1, A, Admin, &[]);
    w.commit(X, 5, &[], A, vec![Kind::set(X, Gone), Kind::set(B, Gone)]);
    w.commit(X, 5, &[], A, vec![Kind::set(N5, Admin), Kind::set(N5, Write)]);
    let rec = w.commit(H, 5, &[A], D1, vec![Kind::set(T1, Gone).listing(list(&[ga])), Kind::set(N5, Admin)]);
    agree_all(&w, &[]);
    agree_all(&w, &[rec[1]]);
}

const LK: Thing = 30;
const L: Thing = 31;
const R1: Thing = 32;
const R2: Thing = 33;

fn link() -> World {
    let mut w = World::new(&[(H, A), (A, LK)]);
    w.push(H, 1, &[A], LK, Kind::set(L, Read).may_grant());
    w
}

fn redeem(w: &mut World, ts: u32, r: Thing) -> Vec<Id> {
    w.commit(L, ts, &[], LK, vec![Kind::set(r, Read), Kind::set(L, Gone)])
}

// spec/links.md §1 Single use: the single-use link redemption, once, twice concurrently, and a party
// with the link key after it.
#[test]
fn a_link_redemption_grants_once_and_ends_the_link() {
    let mut w = link();
    redeem(&mut w, 3, R1);
    agree_all(&w, &[]);
    for later in [3, 4] {
        let mut w = link();
        redeem(&mut w, 3, R1);
        redeem(&mut w, later, R2);
        agree_all(&w, &[]);
    }
    let (z1, z2) = (34, 35);
    let mut w = link();
    let red = redeem(&mut w, 3, R1);
    w.push(L, 5, &[], LK, Kind::set(z1, Read));
    let back = w.push(L, 2, &[], LK, Kind::set(z2, Read));
    agree_all(&w, &[]);
    let mut w2 = w.clone();
    let end = w.push(H, 6, &[A], LK, Kind::set(L, Gone).listing(list(&red)));
    agree_all(&w, &[]);
    agree_all(&w, &[end]);
    let end = w2.push(H, 6, &[A], LK, Kind::set(L, Gone).listing(list(&[red[0], red[1], back])));
    agree_all(&w2, &[end]);
}

// spec/links.md §1 Single use: a single-use link redeemed twice, the sharer listing what it saw, at nodes
// trusting nothing and trusting the removal; roles-model
// `a_single_use_link_redeemed_twice_stays_with_the_redemption_the_sharer_listed`, its worlds.
#[test]
fn a_single_use_link_redeemed_twice_stays_with_the_redemption_the_sharer_listed() {
    // (the unseen redeemer's ts, the seen redeemer's ts, the sharer lists the unseen one's too, single use)
    for (t2, t1, both, single) in [(3, 4, false, true), (2, 3, false, true), (4, 3, false, true), (3, 4, true, true), (3, 4, false, false)] {
        for neither in [false, true] {
            let mut w = link();
            let one = |w: &mut World, ts: u32, r: Thing| if single { redeem(w, ts, r) } else { vec![w.push(L, ts, &[], LK, Kind::set(r, Read))] };
            let (seen, other) = if t2 < t1 {
                let b = one(&mut w, t2, R2);
                (one(&mut w, t1, R1), b)
            } else {
                let a = one(&mut w, t1, R1);
                (a, one(&mut w, t2, R2))
            };
            let list: Vec<Id> = if neither { vec![] } else if both { seen.iter().chain(&other).copied().collect() } else { seen.clone() };
            let end = w.push(H, 6, &[A], LK, Kind::set(L, Gone).listing(list.iter().collect()));
            agree_all(&w, &[]);
            agree_all(&w, &[end]);
        }
    }
}
