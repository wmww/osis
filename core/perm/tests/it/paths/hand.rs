//! Hand worlds: one counterpart per rule-naming hand test of roles-model `paths` (src/paths/tests.rs,
//! same names), each read by the walk and the model at the views the model's test reads, so every
//! rule has a small named world besides the random runs. Each world is built as the model's test
//! builds it; `agree` compares the whole reading (statuses, histories, final roles and may-grants,
//! void trusted writes, forks). Content commits are left out: the walk judges grant-class parts.
//! spec/permissions.md §1, §2, spec/validity.md §1.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::{agree, agree_all, all, may_grant_world, paired, rows, walk};
use std::collections::BTreeSet;
use roles_model::paths::*;
use roles_model::Role::{self, Admin, None as Gone, Read, Write};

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
        // spec/validity.md §1.4: a lowering of h puts a self-removal of h in question like a write
        // through h (control `-leave`).
        ("a_backdated_leave_undoes_nothing_the_removed_node_made", || {
            let (mut w, _, gb) = paired();
            let down = w.grant(X, 3, &[], A, B, Write, &[gb]);
            let g5 = w.grant(X, 3, &[], A, N5, Admin, &[]);
            let r = w.grant(H, 6, &[], A, X, Gone, &[down, g5]);
            w.grant(X, 2, &[], A, X, Gone, &[]);
            (w, vec![vec![r], vec![]])
        }),
        // spec/validity.md §1.4: a judged lowering puts every self-removal of its grant before it
        // in question, whatever the leave needs (control `-leave-by-need`).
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
        // spec/validity.md §1.4: a void verdict is judged again by a later pass; the removal
        // its author's backdated leave voided applies once a later lowering drops the leave
        // (control `-void-once`), H's standing contested or not.
        ("a_lowering_voided_by_a_leave_a_later_lowering_drops_is_judged_again", || voided_then_judged_again(false)),
        ("a_lowering_voided_by_a_leave_a_later_lowering_drops_is_judged_again (contested)", || voided_then_judged_again(true)),
        // spec/validity.md §1.4: a void part is put in question as any, so a later lowering
        // leaving it out drops it before a later pass could judge it again
        ("a_void_lowering_a_later_lowering_leaves_out_falls", || {
            let mut w = minted_by(M);
            w.grant(M, 0, &[], A, H, Admin, &[]);
            w.grant(H, 1, &[], A, X, Admin, &[]);
            let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
            let out = w.grant(X, 3, &[], A, N5, Write, &[g5]);
            let r = w.grant(H, 6, &[], A, X, Write, &[]);
            w.grant(X, 1, &[], A, X, Gone, &[]);
            w.grant(N5, 2, &[], A, X, Admin, &[]);
            (w, vec![vec![], vec![out], vec![r]])
        }),
        // spec/validity.md §5.1 Seeds: a failing trusted write takes the self-removals of its
        // grant it does not name.
        ("a_failing_trusted_lowering_takes_the_leaves_it_does_not_name", || {
            let mut w = account();
            let gx = w.grant(H, 1, &[], A, X, Admin, &[]);
            let down = w.grant(X, 2, &[], A, H, Write, &[gx]);
            let back = w.grant(X, 4, &[], A, H, Admin, &[]);
            let r = w.grant(H, 6, &[], A, X, Write, &[down, back]);
            w.grant(X, 3, &[], A, X, Gone, &[]);
            (w, vec![vec![], vec![r]])
        }),
        ("a_holder_raises_no_fork_by_a_part_past_its_withheld_leave", || {
            let mut w = account();
            w.grant(H, 1, &[], A, X, Read, &[]);
            let junk = w.grant(X, 3, &[], A, Z, Admin, &[]);
            let r = w.grant(H, 5, &[], A, X, Write, &[junk]);
            w.grant(X, 2, &[], A, X, Gone, &[]);
            (w, vec![vec![], vec![r]])
        }),
        ("a_void_trusted_write_leaves_no_other_write_failing", || {
            let mut w = account();
            w.grant(H, 1, &[], A, RJ, Write, &[]);
            w.grant(RJ, 4, &[], A, RJ, Gone, &[]);
            let g = w.grant(H, 8, &[], A, RJ, Write, &[]);
            let z = w.grant(Z, 9, &[], A, H, Admin, &[]);
            w.set_until(z, 7);
            (w, vec![vec![g], vec![g, z]])
        }),
        ("a_leave_one_lowering_lists_is_no_seed_of_a_later_one", || {
            let (mut w, ..) = paired();
            let leave = w.grant(X, 2, &[], A, X, Gone, &[]);
            let h = w.grant(H, 6, &[], A, X, Gone, &[leave]);
            let b = w.grant(B, 7, &[], A, X, Gone, &[]);
            (w, vec![vec![], vec![h], vec![b], vec![h, b]])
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
        // A leave of a holder thing's grant by a member through it, backdated before what its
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
        // A pressed trusted write beside a void one.
        ("a_pressed_trusted_write_beside_a_void_one", || {
            let mut w = account();
            let gx = w.grant(H, 1, &[], A, X, Admin, &[]);
            let down = w.grant(X, 2, &[], A, H, Write, &[gx]);
            let back = w.grant(X, 4, &[], A, H, Admin, &[]);
            let r = w.grant(H, 6, &[], A, X, Write, &[down, back]);
            w.grant(X, 3, &[], A, X, Gone, &[]);
            let z = w.grant(Z, 9, &[], A, H, Gone, &[]);
            w.set_until(z, 7);
            (w, vec![vec![r], vec![r, z], vec![z]])
        }),
        ("a_backdated_leave_shields_nothing_from_the_removal", || {
            let (mut w, ..) = paired();
            w.grant(X, 4, &[], A, Z, Admin, &[]);
            w.grant(X, 5, &[], A, X, Gone, &[]);
            let r = w.grant(H, 6, &[], A, X, Gone, &[]);
            (w, vec![vec![r], vec![]])
        }),
        ("a_holder_things_leave_is_put_in_question_by_a_removal_of_its_grant", || {
            let mut w = account();
            w.grant(H, 1, &[], A, X, Admin, &[]);
            w.grant(H, 1, &[], A, B, Admin, &[]);
            let g2 = w.grant(H, 1, &[A], T1, A2, Admin, &[]);
            w.grant(X, 2, &[A], T1, A, Gone, &[]);
            let gn = w.grant(B, 3, &[A], T1, N6, Write, &[]);
            let rk = w.grant(K, 6, &[A2], T1, A, Gone, &[g2, gn]);
            (w, vec![vec![], vec![rk]])
        }),
        // spec/validity.md §1.1: the grant as restored reads each value's role with its `until`
        // disregarded, a value already ended at its own `ts` included: H gives B admin ending at 2 at 3
        // (a lowering), B grants N5 at 4 (holding nothing), H removes B at 5 listing nothing: restored at
        // admin, the removal falls and drops B's grant. (No model hand test: the walk's own world.)
        ("an_ended_value_restores_its_role", || {
            let mut w = account();
            let gb = w.grant(H, 1, &[], A, B, Admin, &[]);
            let ended = w.grant(H, 3, &[], A, B, Admin, &[gb]);
            w.set_until(ended, 2);
            w.grant(B, 4, &[], A, N5, Admin, &[]);
            let r = w.grant(H, 5, &[], A, B, Gone, &[]);
            (w, vec![vec![], vec![r]])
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

// notes/reference-models.md, paths 43: a self-removal rewriting its holder's own admin unchanged keeps
// no admin past a lowering's drops: B's removal of H, dropping H's grant of B, is void.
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
        assert_eq!(p.status(&super::input(&w, &View::all(&w)).ids[&r]), Some(osis_perm::paths::Status::Void), "{rewrite}");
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

// spec/permissions.md §2.3: a self-removal (a path ending at the holder) audits nothing and raises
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

// spec/validity.md §1.5: `keeps` passes over a finalize whose own `keeps` fails, as over
// a grant. H grants N5 and B admin; N5 grants N6; N6 gives B admin until 4, finalizes it at 5
// and grants B admin again at 6; B grants Z; Z removes N5 listing nothing. Its drop of N5's grant
// takes N6's writes' authority without dropping them: reading B's grant back for Z's path, N6's
// re-grant, finalize and timed grant are all passed over and H's grant decides: the removal
// applies. Stopping at the finalize would make it void. (No model hand test: the walk's own.)
#[test]
fn keeps_passes_over_a_fallen_finalize() {
    let mut w = account();
    w.grant(H, 1, &[], A, N5, Admin, &[]);
    w.grant(H, 1, &[], A, B, Admin, &[]);
    w.grant(N5, 2, &[], A, N6, Admin, &[]);
    let g = w.grant(N6, 3, &[], A, B, Admin, &[]);
    w.set_until(g, 4);
    w.push(N6, 5, &[], A, Kind::finalize(B));
    w.grant(N6, 6, &[], A, B, Admin, &[]);
    w.grant(B, 7, &[], A, Z, Admin, &[]);
    let l = w.grant(Z, 8, &[], A, N5, Gone, &[]);
    agree_all(&w, &[]);
    agree_all(&w, &[l]);
    let rd = judge(&w, &super::rules(), &View::all(&w));
    assert!(rd.applied.contains(&l), "{rd:?}");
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

// ---- Each lowering judged once: void, applied, drops that only grow ----

#[test]
fn each_lowering_judged_once() {
    rows(&[
        // spec/validity.md §1.4: a removal whose drops take its own standing is void (control
        // `-no-void`).
        ("a_removal_whose_drops_take_its_own_standing_is_void", || {
            let (mut w, ..) = paired();
            let rx = w.grant(X, 5, &[], A, H, Gone, &[]);
            (w, vec![vec![], vec![rx]])
        }),
        ("two_lowerings_unapplying_each_other_settle_on_the_earlier", || {
            let mut w = account();
            let gb = w.grant(H, 1, &[], A, B, Admin, &[]);
            let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
            w.grant(B, 3, &[], A, H, Gone, &[gb]);
            w.grant(N5, 4, &[], A, H, Gone, &[g5]);
            (w, vec![vec![]])
        }),
        ("a_lowering_dropped_later_keeps_its_drops", || {
            let mut w = account();
            w.grant(H, 1, &[], A, B, Admin, &[]);
            let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
            w.grant(H, 2, &[], A, N5, Gone, &[]);
            let lb = w.grant(B, 3, &[], A, H, Gone, &[0, g5]);
            w.grant(N5, 4, &[], A, B, Gone, &[]);
            (w, vec![vec![], vec![lb]])
        }),
        ("a_void_write_has_no_effect", || {
            let mut w = account();
            let gb = w.grant(H, 1, &[], A, B, Admin, &[]);
            w.grant(H, 1, &[], A, N5, Admin, &[]);
            w.grant(B, 2, &[], A, Z, Admin, &[]);
            w.grant(Z, 3, &[], A, H, Gone, &[gb]);
            w.grant(Z, 4, &[], A, B, Gone, &[]);
            (w, vec![vec![]])
        }),
        ("a_lowering_dropping_the_grant_it_rests_on_is_void", || {
            let mut w = account();
            w.grant(H, 3, &[], A, B, Admin, &[]);
            let g6 = w.grant(H, 3, &[], A, N6, Admin, &[]);
            let again = w.grant(N6, 5, &[], A, B, Admin, &[g6]);
            w.grant(N6, 5, &[], A, H, Gone, &[g6, again]);
            w.grant(B, 6, &[], A, N6, Gone, &[]);
            (w, vec![vec![]])
        }),
        ("an_earlier_void_write_has_no_effect", || {
            let mut w = account();
            let g1 = w.grant(H, 2, &[], A, B, Admin, &[]);
            w.grant(H, 10, &[], A, B, Admin, &[]);
            w.grant(B, 9, &[], A, H, Gone, &[]);
            w.grant(B, 10, &[], A, H, Gone, &[g1]);
            (w, vec![vec![]])
        }),
        ("small_world_830267_judged_once", || {
            let mut w = account();
            let gb = w.grant(H, 1, &[], A, B, Admin, &[]);
            let g5 = w.grant(H, 3, &[], A, N5, Admin, &[]);
            let g6 = w.grant(H, 3, &[], A, N6, Admin, &[]);
            let n6 = w.grant(N5, 3, &[], A, N6, Admin, &[gb, g5]);
            w.grant(B, 4, &[], A, N5, Gone, &[g6, gb]);
            w.grant(N6, 4, &[], A, H, Gone, &[g5, n6]);
            w.grant(N6, 8, &[], A, B, Gone, &[]);
            (w, vec![vec![]])
        }),
        ("small_world_360379_judged_once", || {
            let mut w = account();
            let gb = w.grant(H, 1, &[], A, B, Admin, &[]);
            w.grant(H, 1, &[], A, N6, Admin, &[gb]);
            let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
            let r5 = w.grant(N5, 1, &[], A, H, Gone, &[gb, g5]);
            w.grant(B, 2, &[], A, N5, Gone, &[g5]);
            w.grant(H, 9, &[], A, B, Gone, &[gb, r5]);
            (w, vec![vec![]])
        }),
        ("small_world_234147_judged_once", || {
            let mut w = account();
            let g5 = w.grant(H, 3, &[], A, N5, Admin, &[]);
            let gz = w.grant(N5, 3, &[], A, Z, Admin, &[g5]);
            w.grant(Z, 3, &[], A, H, Gone, &[g5, gz]);
            w.grant(N5, 8, &[], A, N6, Admin, &[g5]);
            let r6 = w.grant(N6, 8, &[], A, Z, Gone, &[]);
            w.grant(H, 9, &[], A, N6, Gone, &[g5]);
            w.grant(N5, 10, &[], A, H, Gone, &[r6]);
            (w, vec![vec![], vec![r6]])
        }),
        // spec/validity.md §1.5: the void check reads its grant chain back.
        ("a_lowering_dropping_its_granters_grant_is_void", || {
            let mut w = account();
            w.grant(H, 4, &[], A, Z, Admin, &[]);
            let g5 = w.grant(Z, 8, &[], A, N5, Admin, &[]);
            w.grant(N5, 10, &[], A, H, Gone, &[g5]);
            (w, vec![vec![]])
        }),
        ("a_lowering_taking_nothing_is_judged_when_a_restart_gives_it_the_grant", || {
            let (mut w, ..) = paired();
            let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
            let out = w.grant(X, 3, &[], A, N5, Gone, &[g5]);
            let r = w.grant(H, 6, &[], A, X, Gone, &[out]);
            w.grant(X, 2, &[], A, N5, Gone, &[g5]);
            w.grant(N5, 2, &[], A, Z, Admin, &[]);
            (w, vec![vec![], vec![r]])
        }),
        ("a_stray_drop_in_a_fork_of_admins_is_shown", || {
            let mut w = account();
            let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
            let g6 = w.grant(N5, 1, &[], A, N6, Admin, &[g5]);
            let gb = w.grant(N5, 7, &[], A, B, Admin, &[]);
            let gz = w.grant(B, 8, &[], A, Z, Admin, &[gb]);
            w.grant(N6, 8, &[], A, B, Gone, &[gb, gz, g6]);
            w.grant(Z, 9, &[], A, N6, Gone, &[g5, gz]);
            let rz = w.grant(H, 10, &[], A, Z, Gone, &[]);
            (w, vec![vec![], vec![rz]])
        }),
        ("a_removal_whose_author_falls_later_keeps_its_verdict", || {
            let (mut w, ..) = paired();
            w.grant(X, 2, &[], A, N5, Admin, &[]);
            w.grant(B, 3, &[A], T1, A2, Write, &[]);
            w.grant(N5, 4, &[], A, B, Gone, &[]);
            let r = w.grant(H, 6, &[], A, X, Gone, &[]);
            (w, vec![vec![], vec![r]])
        }),
    ]);
}

#[test]
fn a_lowerings_check_does_not_read_what_its_drops_free() {
    let mut w = account();
    let g6 = w.grant(H, 1, &[], A, N6, Admin, &[]);
    let g5 = w.grant(N6, 2, &[], A, N5, Admin, &[]);
    let r1 = w.grant(H, 4, &[], A, N6, Gone, &[g5]);
    let r2 = w.grant(H, 4, &[], A, N6, Gone, &[r1]);
    let l = w.grant(N5, 4, &[], A, H, Gone, &[r2, g6]);
    for t in [&[][..], &[r1], &[l], &[r2]] {
        agree_all(&w, t);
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

// ---- Nothing is exempt; the audit over the held writes ----

// spec/validity.md §1.7: nothing is exempt from a lowering's drops (control `-exempt`).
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

// spec/validity.md §1.4: the audit puts the held writes in question (control
// `-audit-applied`).
#[test]
fn the_audit_puts_the_held_writes_in_question() {
    let (mut w, gx, gb) = paired();
    w.grant(X, 5, &[], A, H, Gone, &[gx, gb]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    w.grant(X, 1, &[], A, X, Gone, &[]);
    agree_all(&w, &[]);
    agree_all(&w, &[r]);
}

// ---- Lists, trust, seeds, forks ----

#[test]
fn a_list_keeping_what_unmakes_its_removal_voids_it() {
    let (mut w, gx, gb) = paired();
    let rx = w.grant(X, 5, &[], A, H, Gone, &[gx, gb]);
    let listed = w.grant(H, 6, &[], A, X, Gone, &[rx]);
    agree_all(&w, &[listed]);
    agree_all(&w, &[]);
    let (mut w, gx, gb) = paired();
    w.grant(X, 5, &[], A, H, Gone, &[gx, gb]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    agree_all(&w, &[r]);
    agree_all(&w, &[]);
    for honest in [false, true] {
        let mut w = minted_by(M);
        let gh = w.grant(M, 0, &[], A, H, Admin, &[]);
        let gx = w.grant(M, 0, &[], A, X, Admin, &[]);
        let list = if honest { vec![gx, gh] } else { vec![gx] };
        let rm = w.grant(X, 3, &[], A, M, Gone, &list);
        let mut w2 = w.clone();
        let listed = w.grant(H, 6, &[], A, X, Gone, &[rm]);
        agree_all(&w, &[listed]);
        agree_all(&w, &[]);
        let left = w2.grant(H, 6, &[], A, X, Gone, &[]);
        agree_all(&w2, &[left]);
    }
}

/// What gives (spec/validity.md §4): Z's removal of N5 applies only in the round where N5's trusted
/// removal fails, or (X's removal trusted too) only in the void check of N5's removal.
#[test]
fn what_an_earlier_round_or_a_void_check_applied_gives() {
    let mut w = account();
    let gn = w.grant(H, 3, &[], A, N5, Admin, &[]);
    let gz = w.grant(H, 3, &[], A, Z, Admin, &[]);
    let zn = w.grant(Z, 6, &[], A, N5, Gone, &[gz]);
    let nh = w.grant(N5, 10, &[], A, H, Gone, &[gn, gz, zn]);
    let hc = w.commit(H, 4, &[], A, vec![Kind::set(N5, Gone).listing(list(&[zn, nh])), Kind::set(Z, Admin).until(6).listing(list(&[gn, gz]))]);
    let xh = w.grant(X, 11, &[], A, H, Gone, &[hc[0]]);
    for trust in [vec![nh], vec![nh, xh]] {
        let (inp, p) = super::walk(&w, &super::all(&w, &trust));
        let id = inp.ids[&zn];
        assert!(p.gives(&id) && p.status(&id) != Some(osis_perm::paths::Status::Applied), "{trust:?}");
        agree_all(&w, &trust);
    }
}

#[test]
fn a_remover_keeps_what_it_received_first() {
    let (mut w, gx, gb) = paired();
    let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
    let down = w.grant(X, 2, &[], A, H, Write, &[gx, gb, g5]);
    w.grant(N5, 3, &[], A, H, Admin, &[]);
    let out = w.grant(X, 4, &[], A, N5, Gone, &[g5]);
    for list in [vec![down, out], vec![down], vec![out]] {
        let mut w = w.clone();
        let r = w.grant(H, 6, &[], A, X, Gone, &list);
        agree_all(&w, &[r]);
        agree_all(&w, &[]);
    }
}

#[test]
fn lists_trust_seeds_forks() {
    rows(&[
        ("a_removed_node_writing_a_grant_to_the_remover_stays_removed", || {
            let (mut w, ..) = paired();
            let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
            let out = w.grant(X, 2, &[], A, N5, Gone, &[g5]);
            w.grant(N5, 3, &[], A, H, Admin, &[]);
            let r = w.grant(H, 6, &[], A, X, Gone, &[out]);
            (w, vec![vec![r], vec![]])
        }),
        ("a_made_up_key_regranting_the_remover_holds_nothing", || {
            let (mut w, ..) = paired();
            let tg = w.grant(X, 2, &[], A, H, Admin, &[]);
            w.set_until(tg, 7);
            let r = w.grant(H, 6, &[], A, X, Gone, &[]);
            (w, vec![vec![r]])
        }),
        ("a_party_removed_earlier_stays_removed", || {
            let (mut w, ..) = paired();
            let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
            let out = w.grant(X, 3, &[], A, N5, Gone, &[g5]);
            let x5 = w.grant(X, 5, &[], A, H, Gone, &[]);
            let r = w.grant(H, 6, &[], A, X, Gone, &[out, x5]);
            w.grant(N5, 2, &[], A, H, Admin, &[]);
            (w, vec![vec![], vec![r]])
        }),
        // spec/validity.md §5.1 Trust set: a node trusting nothing is shown the removal as a fork.
        ("a_node_trusting_nothing_is_shown_the_removal_as_a_fork", || {
            let (mut w, gx, gb) = paired();
            let tg = w.grant(X, 4, &[], A, H, Admin, &[]);
            w.set_until(tg, 7);
            let r = w.grant(H, 6, &[], A, X, Gone, &[]);
            w.grant(X, 7, &[], A, H, Gone, &[gx, gb]);
            (w, vec![vec![], vec![r]])
        }),
        ("a_fork_whose_write_is_a_no_op_where_trusted_is_shown", || {
            let (mut w, ..) = paired();
            w.grant(K, 1, &[], A2, X, Admin, &[]);
            let gs = w.grant(B, 2, &[A], T1, A2, Admin, &[]);
            w.grant(X, 3, &[A], T1, A2, Gone, &[]);
            w.grant(X, 3, &[A2], T1, A, Gone, &[gs]);
            let r = w.grant(H, 6, &[], A, X, Gone, &[]);
            let r3 = w.grant(B, 6, &[A], T1, A2, Gone, &[]);
            (w, vec![vec![], vec![r3], vec![r]])
        }),
        // spec/validity.md §5.1 Trust set: fork candidates are explicit lowerings (control
        // `-all-candidates`).
        ("an_honest_holder_leave_is_no_fork", || {
            let mut w = account();
            w.grant(H, 1, &[A], T1, A2, Admin, &[]);
            w.grant(K, 2, &[A2], T1, Z, Write, &[]);
            w.grant(K, 3, &[A2], T1, A2, Gone, &[]);
            (w, vec![vec![]])
        }),
        // spec/validity.md §5.1 Seeds: a trusted write void by its own seeds (X's removal of H,
        // taking X's grant and B's) takes no other trusted write with it: B's removal of A2 applies
        // trusted beside it, so it is a fork where untrusted (control `-void-together`).
        ("a_void_trusted_write_takes_no_other_trusted_write_with_it", || {
            let (mut w, ..) = paired();
            w.grant(K, 1, &[], A2, X, Admin, &[]);
            w.grant(B, 2, &[A], T1, A2, Admin, &[]);
            w.push(X, 4, &[A2], T1, Kind::set(A, Admin).until(6));
            let r = w.grant(B, 6, &[A], T1, A2, Gone, &[]);
            let off = w.grant(X, 7, &[], A, H, Gone, &[]);
            (w, vec![vec![off], vec![off, r]])
        }),
        // spec/validity.md §5.1 Seeds: a trusted lowering to write keeps the grants made by flag
        // (control `-seeds-all`).
        ("a_trusted_lowering_to_write_keeps_the_grants_made_by_flag", || {
            let mut w = account();
            w.grant(H, 1, &[], A, B, Admin, &[]);
            w.push(H, 1, &[A], T1, Kind::set(A2, Admin));
            w.grant_flagged(K, 1, &[], A2, X, Write, &[]);
            w.push(X, 4, &[A2], T1, Kind::set(G, Read));
            let flagged = w.push(B, 6, &[A], T1, Kind::set(A2, Write).may_grant());
            (w, vec![vec![], vec![flagged]])
        }),
    ]);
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
fn a_flagless_writer_grants_nothing_through_an_admin_holder() {
    let (w, flagless, flagged) = flag_every_hop();
    let (inp, p) = super::walk(&w, &View::all(&w));
    assert_eq!(p.status(&inp.ids[&flagless]), Some(osis_perm::paths::Status::Unapplied));
    assert_eq!(p.status(&inp.ids[&flagged]), Some(osis_perm::paths::Status::MayGrant));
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
        // spec/validity.md §1.3: a lowering applied by its verdict that would set its grant's
        // flag (its role not above the grant as restored) applies only by admin along its path. N6,
        // admin by H's grant, gives Z write and then read with the flag (a fall, judged and applied); B
        // gave Z read at 2; B removes H not listing H's grant of N6, and the restart finds N6 with no
        // authority: Z stays at B's read, with no flag. (No model hand test: the walk's own.)
        ("a_lowering_applied_by_its_verdict_sets_no_flag", || {
            let mut w = account();
            let gb = w.grant(H, 1, &[], A, B, Admin, &[]);
            w.grant(H, 1, &[], A, N6, Admin, &[]);
            w.grant(B, 2, &[], A, Z, Read, &[]);
            w.grant(N6, 3, &[], A, Z, Write, &[]);
            w.push(N6, 3, &[], A, Kind::set(Z, Read).may_grant());
            let r = w.grant(B, 7, &[], A, H, Gone, &[gb]);
            (w, vec![vec![], vec![r]])
        }),
        // spec/validity.md §1.3: a lowering applied by its verdict only lowers (finding 27).
        ("a_lowering_applied_by_its_verdict_raises_nothing", || {
            let mut w = account();
            let gb = w.grant(H, 1, &[], A, B, Admin, &[]);
            w.grant(H, 1, &[], A, N6, Admin, &[]);
            w.grant(N6, 3, &[], A, Z, Write, &[]);
            w.grant(N6, 3, &[], A, Z, Role::Read, &[]);
            let r = w.grant(B, 7, &[], A, H, Gone, &[gb]);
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
        let rd = judge(w, &Rules::fixed(), &View::all(w));
        (rd.role(Z, A), rd.role(N6, A))
    };
    assert_eq!(roles(&w), (Gone, Gone));
    agree_all(&w, &[]);
    agree_all(&w, &[down, plain]);
    let v = View::all(&w).without(&[plain]);
    let rd = judge(&w, &Rules::fixed(), &v);
    assert_eq!((rd.role(Z, A), rd.role(N6, A)), (Read, Gone));
    agree(&w, &v);
    w.edit(plain, |k| k.listing(Set::from([z])));
    assert_eq!(roles(&w), (Read, Gone));
    agree_all(&w, &[]);
}

// ---- Several grant writes in one commit ----

// spec/commits.md §2: a commit's lowerings judged part by part, `keeps` passing over the
// commit's earlier drops (control `-own-drops`).
#[test]
fn a_commit_whose_drops_together_take_its_path_applies_only_what_keeps_it() {
    let mut w = account();
    w.grant(H, 1, &[], A, B, Admin, &[]);
    w.grant(H, 1, &[], A, N5, Admin, &[]);
    w.grant(B, 2, &[], A, X, Admin, &[]);
    w.grant(N5, 3, &[], A, X, Admin, &[]);
    let ids = w.commit(X, 5, &[], A, vec![Kind::set(N5, Gone), Kind::set(B, Gone)]);
    agree_all(&w, &[]);
    agree_all(&w, &[ids[0]]);
}

// spec/validity.md §1.5: in `keeps`, a lowering left after the passing over decides by
// its value, never read through its own check. N5 (X's admin grant) lowers B to write, X raises B
// back to admin; B's removal of X drops X's grants (N5's and B's raise), so B's own grant is read
// back to N5's lowering, which decides: B's removal is void and X stays admin (passing over the
// lowering because N5's own grant is dropped would reach H's grant of B and apply it).
#[test]
fn a_lowering_whose_own_path_falls_still_decides_its_grant_in_keeps() {
    let (mut w, ..) = paired();
    w.grant(X, 2, &[], A, N5, Admin, &[]);
    w.grant(N5, 3, &[], A, B, Write, &[]);
    w.grant(X, 4, &[], A, B, Admin, &[]);
    let r = w.grant(B, 10, &[], A, X, Gone, &[]);
    agree_all(&w, &[]);
    agree_all(&w, &[r]);
}

// spec/validity.md §1.3: a commit's later part is taken in the same pass as an earlier
// part's drops, before the restart: X's commit removes B on A (dropping B's grant of X on ORG) and
// N5 on ORG through that grant, which still stands there, so the second applies, falls and is
// judged with the first's drops passed over: void (taken only after the restart it would apply
// nowhere and get no verdict).
#[test]
fn a_commits_later_part_is_taken_before_the_restart_its_earlier_drops_start() {
    let mut w = account();
    w.grant(H, 1, &[], A, X, Admin, &[]);
    w.grant(H, 1, &[], A, B, Admin, &[]);
    w.grant(H, 1, &[A], ORG, N5, Admin, &[]);
    w.grant(B, 2, &[A], ORG, X, Admin, &[]);
    let p1 = w.push(X, 5, &[], A, Kind::set(B, Gone));
    let p2 = w.push(X, 5, &[], ORG, Kind::set(N5, Gone));
    w.group(&[p1, p2]);
    agree_all(&w, &[]);
    let rd = judge(&w, &super::rules(), &View::all(&w));
    assert!(rd.applied.contains(&p1) && !rd.applied.contains(&p2), "the model: p1 applied, p2 not");
}

// spec/commits.md §2: the part on a grant of the commit's own path last; two parts on one grant
// are bad input (control `-refuse-shapes`).
#[test]
fn a_commit_of_several_writes_is_judged_part_by_part_its_own_path_last() {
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

// notes/perm-paths.md, Rejected (spec/validity.md §1.4: a drop takes a commit's grant-class parts on
// its thing together): a single-use link redeemed twice, the sharer listing what it saw, at nodes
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

// ---- Writes that apply nowhere and still decide a fork (findings 33 to 36: accepted) ----

#[test]
fn an_unapplied_grant_changes_nothing_observed() {
    let mut w = account();
    let again = w.grant(H, 11, &[], A, N5, Admin, &[]);
    w.grant(N5, 11, &[], A, H, Write, &[again]);
    w.edit(1, |k| k.may_grant());
    w.grant(N5, 9, &[], A, N6, Gone, &[]);
    let g6 = w.push(N5, 8, &[], A, Kind::set(N6, Write).may_grant().until(10));
    w.grant(H, 3, &[], A, N5, Admin, &[]);
    agree_all(&w, &[]);
    agree(&w, &View::all(&w).without(&[g6]));
}

fn h_lowers_n5(listing: &[Id]) -> World {
    let mut w = account();
    let h = w.push(H, 7, &[], A, Kind::set(N5, Write).may_grant());
    w.push(N5, 4, &[], A, Kind::set(Z, Write).may_grant().listing(list(&[h])));
    w.push(H, 4, &[], A, Kind::set(N5, Admin));
    w.push(H, 4, &[], A, Kind::set(Z, Admin));
    w.push(Z, 5, &[], A, Kind::set(H, Read).listing(list(&[0, 1, 2, 3])));
    w.push(Z, 5, &[], A, Kind::set(N5, Read).listing(list(&[0, 2, 3])));
    let f = list(listing);
    w.edit(h, |k| k.listing(f));
    w
}

#[test]
fn a_lowering_whose_drops_let_an_earlier_write_take_its_authority_changes_roles_unshown() {
    for listing in [&[][..], &[1]] {
        let w = h_lowers_n5(listing);
        agree_all(&w, &[]);
        agree(&w, &View::all(&w).without(&[0]));
    }
}

#[test]
fn a_grant_applying_nowhere_gives_a_lowering_its_verdict() {
    let mut w = account();
    w.push(H, 6, &[], A, Kind::set(N5, Gone));
    w.commit(N5, 2, &[], A, vec![Kind::set(H, Admin).until(4), Kind::set(B, Admin)]);
    let b = w.push(B, 4, &[], A, Kind::set(H, Admin).listing(list(&[1, 2])));
    w.push(H, 2, &[], A, Kind::set(N5, Admin).listing(list(&[b])));
    agree_all(&w, &[]);
    agree(&w, &View::all(&w).without(&[b]));
}

#[test]
fn with_honest_writers_a_grant_applying_nowhere_decides_a_fork() {
    for end in [Kind::set(H, Admin).until(8), Kind::set(H, Gone)] {
        let mut w = account();
        w.push(H, 5, &[], A, Kind::set(B, Admin));
        w.push(B, 6, &[], A, end.listing(list(&[0])));
        w.push(B, 7, &[], A, Kind::set(Z, Admin));
        let g = w.push(Z, 8, &[], A, Kind::set(H, Admin));
        let r = w.push(H, 12, &[], A, Kind::set(B, Gone));
        agree_all(&w, &[]);
        agree_all(&w, &[r]);
        agree(&w, &View::all(&w).without(&[g]));
    }
}

#[test]
fn an_end_judged_at_its_key_applies_for_good_and_can_strand_the_thing() {
    let mut w = account();
    let gb = w.push(H, 2, &[], A, Kind::set(B, Admin));
    let gn = w.push(H, 2, &[], A, Kind::set(N6, Admin));
    w.push(N6, 3, &[], A, Kind::set(H, Gone).listing(list(&[gn])));
    w.commit(B, 3, &[], A, vec![Kind::set(H, Admin).until(5).listing(list(&[gb, gn])), Kind::set(N6, Admin).until(5).listing(list(&[gb]))]);
    agree_all(&w, &[]);
}

/// roles-model `a_lowering_voided_by_a_leave_a_later_lowering_drops_is_judged_again`.
fn voided_then_judged_again(contested: bool) -> (World, Vec<Vec<Id>>) {
    let mut w = minted_by(M);
    w.grant(M, 0, &[], A, H, Admin, &[]);
    w.grant(H, 1, &[], A, X, Admin, &[]);
    let g5 = w.grant(H, 1, &[], A, N5, Admin, &[]);
    let out = w.grant(X, 3, &[], A, N5, Gone, &[g5]);
    let r = w.grant(H, 6, &[], A, X, Write, &[out]);
    if contested {
        w.grant(N5, 2, &[], A, H, Admin, &[]);
        w.push(X, 1, &[], A, Kind::set(H, Admin).until(6));
    }
    w.grant(X, 1, &[], A, X, Gone, &[]);
    w.grant(N5, 2, &[], A, X, Admin, &[]);
    (w, vec![vec![], vec![out], vec![r]])
}

// spec/validity.md §5.4 Fork lowerings, the forks a trust set decides (roles-model
// `an_inert_side_and_exclusion`). X lowers B (L); H, not having received it, removes X (R): R
// drops L whatever the trust set, so R is no fork, and a node that held R first and trusts it
// defeats nothing (counting every signed seed of a recorded side, it would defeat L, an honest
// lowering). Second world: Z grants H admin until 4, H makes Z then B admins; B removes H at 9
// (S); H removes B at 10 (R2), stamped after, so trusting R2 changes nothing read, yet S, a seed
// of R2, is an open fork of the walk trusting nothing: R2 decides it, so S is defeated at the
// node trusting R2 as where nothing is trusted (counting only the open forks, it would not be).
#[test]
fn a_trust_set_counts_the_forks_it_decides() {
    let (mut w, ..) = paired();
    let l = w.grant(X, 4, &[], A, B, Gone, &[]);
    let r = w.grant(H, 5, &[], A, X, Gone, &[]);
    agree_all(&w, &[r]);
    let (_, mut p) = walk(&w, &all(&w, &[r]));
    assert!(p.forks().is_empty());
    assert_eq!(p.fork_lowerings(&BTreeSet::new()).1, BTreeSet::new(), "L {l} not defeated");
    let mut w = account();
    let z = w.push(Z, 2, &[], A, Kind::set(H, Admin).until(4));
    let hz = w.grant(H, 2, &[], A, Z, Admin, &[]);
    let hb = w.grant(H, 4, &[], A, B, Admin, &[z, hz]);
    let r2 = w.grant(H, 10, &[], A, B, Gone, &[z, hb]);
    let s = w.grant(B, 9, &[], A, H, Gone, &[hb]);
    agree_all(&w, &[r2]);
    let (bi, mut bare) = walk(&w, &all(&w, &[]));
    assert_eq!(bare.forks(), BTreeSet::from([bi.ids[&s]]));
    let (inp, mut p) = walk(&w, &all(&w, &[r2]));
    assert!(p.forks().is_empty());
    assert!(p.fork_lowerings(&BTreeSet::new()).1.contains(&inp.ids[&s]));
}

// spec/validity.md §5.2 A fork, §5.4 Fork lowerings: a fork's seeds never take what a walk failing
// R takes. H, in one commit, gives N6 write and lowers itself to read, then grants Z admin listing
// that commit (applying nowhere: H is down to read). Z lowers H to write may-grant (R), naming only
// that grant. Trusted, R fails, so takes H's self-removal and with it N6's grant, and then applies:
// an open fork, its own fork where trusted, with no seed. N6's grant, which R's value lets sign, is
// no fork lowering. Failed where the walk read R's seeds as its last settle left them: trusted, or
// untrusted after a probe trusting it (world 847263059139 of `paths_tiny_agree_large`).
#[test]
fn a_forks_seeds_never_take_what_failing_it_takes() {
    let mut w = account();
    let c = w.commit(H, 3, &[], A, vec![Kind::set(N6, Write), Kind::set(H, Read)]);
    let z = w.grant(H, 3, &[], A, Z, Admin, &[c[0]]);
    let r = w.push(Z, 12, &[], A, Kind::set(H, Write).may_grant().listing(list(&[z])));
    agree_all(&w, &[]);
    agree_all(&w, &[r]);
}
