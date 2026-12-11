//! Hand worlds of purge requests' rights and own covers: counterparts of the rule-naming hand
//! tests of roles-model `paths::purge` (src/paths/purge/tests.rs, same names; not the two of
//! `purge_addenda`) that read a request's right or an own cover, read by the walk and the model
//! at the model test's views (`agree`, under `Rules::purging`: every request's right compared),
//! with the walk's reading asserted; then the walk's own worlds (a destruction by a writer, a
//! backdated cut giving a right back, an own cover by another author's lowering). What a request
//! names, and so what is purged, is the engine's (`retention::purge`).
//! spec/history.md §2 Holding a role, §11 Destruction; spec/validity.md §2.6 Own cover.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::{agree, all, as_known, model_cid, walk};
use osis_perm::paths::{Content, Right};
use roles_model::paths::*;
use roles_model::Role::{Admin, None as Gone, Write};

/// A minted by H, T1 minted with A, A2 by K; H pairs X and B (admin on A) and grants W write on T1.
fn base() -> World {
    let mut w = World::new(&[(H, A), (K, A2), (A, T1)]);
    w.grant(H, 1, &[], A, X, Admin, &[]);
    w.grant(H, 1, &[], A, B, Admin, &[]);
    w.grant(H, 1, &[A], T1, W, Write, &[]);
    w
}

/// The walk's right of request `q` at view `v`, once it agrees with the model there.
#[track_caller]
fn right(w: &World, v: &View, q: Id) -> Right {
    agree(w, v);
    let w = as_known(w, v);
    let (inp, p) = walk(&w, v);
    p.right(&inp.ids[&q]).unwrap()
}

const NONE: Right = Right { admin: false, write: false };
const ADMIN: Right = Right { admin: true, write: false };
const BOTH: Right = Right { admin: true, write: true };

/// Whether model content `i` shows in the walk at view `v` (valid, or a copy), once it agrees.
#[track_caller]
fn shows(w: &World, v: &View, i: Id) -> bool {
    agree(w, v);
    let w = as_known(w, v);
    let (inp, p) = walk(&w, v);
    inp.ids.get(&i).is_some_and(|id| matches!(p.content(id), Some(Content::Valid(_)))) || p.copies().contains(&model_cid(&w, i))
}

// ---- the model's hand worlds ----

// spec/history.md §2 Holding a role: a writer's request holds write alone, an admin's both.
#[test]
fn a_request_holds_each_class_of_its_named_deltas_alone() {
    let mut w = base();
    w.content(B, 2, &[A], T1);
    let by_w = w.request(W, 3, &[], T1, Names::Aspect);
    let by_b = w.request(B, 4, &[A], T1, Names::Aspect);
    assert_eq!((right(&w, &all(&w, &[]), by_w), right(&w, &all(&w, &[]), by_b)), (Right { admin: false, write: true }, BOTH));
}

// spec/history.md §2 Holding a role: a removed author's backdated request by whole aspect, and its
// backdated destruction, hold nothing, trusted or not; listed by the removal they hold admin.
#[test]
fn a_removed_authors_backdated_request_or_destruction_takes_nothing() {
    for names in [Names::Aspect, Names::Destroy] {
        let mut w = base();
        w.content(H, 2, &[A], T1);
        let q = w.request(X, 5, &[A], T1, names);
        let r = w.grant(H, 6, &[], A, X, Gone, &[]);
        for trust in [vec![], vec![r]] {
            assert_eq!(right(&w, &all(&w, &trust), q), NONE, "{names:?} {trust:?}");
        }
        w.edit(r, |k| k.listing(Set::from([q])));
        assert!(right(&w, &all(&w, &[r]), q).admin, "{names:?}");
    }
}

// spec/history.md §11 Destruction: a destruction is judged as any request: Z, admin of T1 by
// H's direct grant (or of A), destroys T1 at 4; H's removal of Z from that grant at 6, listing
// nothing, takes its right, as it would from a hostile party's backdated destruction made after the
// removal (one held set); listed by the removal it stands.
#[test]
fn a_destruction_falls_with_a_later_cut_as_any_request() {
    for on_thing in [true, false] {
        let mut w = base();
        w.content(H, 2, &[A], T1);
        let (path, grant): (&[Thing], Thing) = if on_thing { (&[], T1) } else { (&[A], A) };
        let at: &[Thing] = if on_thing { &[A] } else { &[] };
        w.grant(H, 1, at, grant, Z, Admin, &[]);
        let q = w.request(Z, 4, path, T1, Names::Destroy);
        let r = w.grant(H, 6, at, grant, Z, Gone, &[]);
        for trust in [vec![], vec![r]] {
            assert_eq!(right(&w, &all(&w, &trust), q), NONE, "{on_thing} {trust:?}");
        }
        w.edit(r, |k| k.listing(Set::from([q])));
        assert_eq!(right(&w, &all(&w, &[r]), q), ADMIN, "{on_thing}");
    }
}

// spec/validity.md §2.6: Own cover: an own cover stands while the removal naming it
// applies: H forgot X's write under its own cover S and its removal of X names S; B later removes
// H listing the removal but not S. X's write shows at H by S's copy; B listing nothing, H's removal
// falls and S with it.
#[test]
fn an_own_cover_stands_while_its_removal_applies() {
    for listed in [true, false] {
        let mut w = base();
        let x = w.content(X, 2, &[A], T1);
        let s = w.push(H, 5, &[A], T1, Kind::Cover { carries: Set::from([x]) });
        w.own_cover(s);
        let r = w.grant(H, 6, &[], A, X, Gone, &[s]);
        let got: Vec<Id> = w.through((H, A), |i| i != s && (listed || i != r));
        let rh = w.grant(B, 9, &[], A, H, Gone, &got);
        let at_h = View::all(&w).without(&[x]).trusting(&[r, rh]);
        assert_eq!(shows(&w, &at_h, x), listed);
    }
}

// spec/validity.md §2.6: Own cover, "a lowering R the timeline applies as an explicit write": an
// own cover stands while its removal applies, whatever that removal takes from its grant here: a
// node holding H's removal of X but not H's grant of X reads H's own cover as H does.
#[test]
fn an_own_cover_stands_while_its_removal_applies_whatever_it_takes_here() {
    let mut w = base();
    let x = w.content(X, 2, &[A], T1);
    let s = w.push(H, 5, &[A], T1, Kind::Cover { carries: Set::from([x]) });
    w.own_cover(s);
    let r = w.grant(H, 6, &[], A, X, Gone, &[s]);
    let got: Vec<Id> = w.through((H, A), |i| i != s);
    let rh = w.grant(B, 9, &[], A, H, Gone, &got);
    let v = View::all(&w).without(&[0, x]).trusting(&[r, rh]);
    assert!(shows(&w, &v, s) && shows(&w, &v, x));
    let (inp, p) = walk(&w, &v);
    assert_eq!(p.content(&inp.ids[&s]), Some(Content::Valid(osis_perm::paths::By::OwnCover)));
}

// spec/validity.md §2.6: Own cover, "every hop of its path gave the role S needs just
// before S's key": an own cover whose path gave its writer no role just before it stands by
// nothing: Z, granted admin on A only after writing it, lists it in its removal of B.
#[test]
fn an_own_cover_whose_path_gave_no_role_stands_by_nothing() {
    let mut w = base();
    let d = w.content(B, 2, &[A], T1);
    let s = w.push(Z, 5, &[A], T1, Kind::Cover { carries: Set::from([d]) });
    w.own_cover(s);
    w.grant(H, 6, &[], A, Z, Admin, &[]);
    let r = w.grant(Z, 7, &[], A, B, Gone, &[s, d]);
    assert!(!shows(&w, &all(&w, &[r]), s));
}

// spec/history.md §2: a request X makes after its removal is kept by nothing; one made before,
// not listed, falls (no addendum vouches for a request yet: issues/addenda-gaps.md).
#[test]
fn a_request_made_after_the_removal_is_kept_by_no_witness() {
    let mut w = base();
    w.content(H, 2, &[A], T1);
    let q = w.request(X, 4, &[A], T1, Names::Aspect);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    w.addendum(B, 7, &[A], T1, r, &[]);
    assert_eq!(right(&w, &all(&w, &[r]), q), NONE);
}

// ---- the walk's own ----

// spec/history.md §11 Destruction (spec/history.md §2): a destruction holds the `admin` right
// alone: a writer's holds nothing; an admin's holds admin.
#[test]
fn a_destruction_by_a_writer_takes_nothing() {
    let mut w = base();
    w.content(W, 2, &[], T1);
    let by_w = w.request(W, 3, &[], T1, Names::Destroy);
    assert_eq!(right(&w, &all(&w, &[]), by_w), NONE);
    let mut w = base();
    w.content(W, 2, &[], T1);
    let by_b = w.request(B, 3, &[A], T1, Names::Destroy);
    assert_eq!(right(&w, &all(&w, &[]), by_b), ADMIN);
}

// spec/history.md §2: Holding a role, "a cut's list names it, whatever their order":
// X's request, cut by H's removal of X at 9 listing nothing, holds no right; H's backdated
// removal at 5 listing it gives the right back (the removal at 9 then takes nothing: no cut).
// In every arrival order `Changed` reaches the request where its right moves (here only a cut
// changes: no final role nor first point moves, and X's own roles are unchanged after 5).
#[test]
fn a_backdated_cut_listing_a_request_gives_its_right_back() {
    let mut w = World::new(&[(H, A), (A, T1)]);
    w.grant(H, 1, &[], A, X, Admin, &[]);
    w.content(H, 2, &[A], T1);
    let q = w.request(X, 3, &[A], T1, Names::Aspect);
    w.grant(H, 9, &[], A, X, Gone, &[]);
    assert_eq!(right(&w, &all(&w, &[]), q), NONE);
    w.grant(H, 5, &[], A, X, Gone, &[q]);
    assert_eq!(right(&w, &all(&w, &[]), q), BOTH);
    super::incremental::every_order(&w);
}

// spec/validity.md §2.6: Own cover, "signed as the thing S is signed as": an own cover stands only by
// its own writer's lowering: B's removal of X lists H's own cover, H lists nothing of it, and B's
// later removal of H (listing H's grants, not the cover) cuts it: it falls, and X's write it
// carried with it.
#[test]
fn an_own_cover_stands_only_by_its_writers_lowering() {
    let mut w = base();
    let x = w.content(X, 2, &[A], T1);
    let s = w.push(H, 5, &[A], T1, Kind::Cover { carries: Set::from([x]) });
    w.own_cover(s);
    let r = w.grant(B, 6, &[], A, X, Gone, &[s]);
    let got: Vec<Id> = w.through((H, A), |i| i != s);
    let rh = w.grant(B, 9, &[], A, H, Gone, &got);
    let v = View::all(&w).without(&[x]).trusting(&[r, rh]);
    assert!(!shows(&w, &v, s) && !shows(&w, &v, x));
}
