//! Hand worlds of step 3b: one counterpart per rule-naming hand test of roles-model `paths` on
//! content, addenda, covers and purges (src/paths/tests.rs, same names), read by the walk
//! and the model at the views the model's test reads (`agree`: statuses, histories, roles, void
//! trusted writes, every delta's validity, copies, purges, forks), with the walk's own reason
//! where the rule is named; then the walk's own worlds for spec sentences no model test reaches.
//! spec/validity.md §1, §2, spec/history.md §2.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::{agree, agree_all, all, cid, commit, may_grant_world, model_cid, ms, paired, t, verdict, walk};
use osis_base::{Ak, Actor, Role as R, KeyActorId, Tid};
use osis_perm::paths::{By, Commit, Content, Delta, DeltaClass, GrantWrite, Part, PartKind, Paths, Status};
use osis_perm::{Grant, Frontier, WriteId};
use roles_model::paths::*;
use roles_model::Role::{Admin, None as Gone, Write};
use roles_model::Rng;
use std::collections::{BTreeMap, BTreeSet};

// ---- Safety and liveness ----

// spec/validity.md §2.1: a cut write the removal or a writer's addendum names stands, a later
// one does not.
#[test]
fn a_write_the_remover_or_a_writer_received_shows_a_later_one_does_not() {
    let (mut w, ..) = paired();
    let listed = w.content(X, 3, &[A], T1);
    let witnessed = w.content(X, 4, &[A], T1);
    w.content(X, 4, &[A, ORG], T2);
    w.content(X, 5, &[A], T1);
    let r = w.grant(H, 6, &[], A, X, Gone, &[listed]);
    let ad = w.addendum(B, 7, &[A], T1, r, &[witnessed]);
    w.content(X, 8, &[A], T1);
    w.content(B, 8, &[A, ORG], T2);
    agree_all(&w, &[r]);
    agree(&w, &all(&w, &[r]).without(&[ad]));
    assert_eq!(verdict(&w, &all(&w, &[r]), listed), Some(Content::Valid(By::Listed)));
    assert_eq!(verdict(&w, &all(&w, &[r]), witnessed), Some(Content::Valid(By::Vouched)));
}

// spec/validity.md §2.1: a write is judged along its stated path alone.
#[test]
fn a_write_on_a_cut_path_never_shows_by_another_path_its_author_holds() {
    let (mut w, ..) = paired();
    w.grant(K, 1, &[], A2, X, Write, &[]);
    w.grant(B, 2, &[A], T1, A2, Write, &[]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    w.content(X, 8, &[A], T1);
    let other = w.content(X, 8, &[A2], T1);
    w.content(X, 8, &[ORG], T1);
    w.content(X, 8, &[A2, A, A2], T1);
    agree_all(&w, &[r]);
    let r2 = w.grant(K, 9, &[], A2, X, Gone, &[other]);
    w.content(X, 7, &[A2], T1);
    w.content(X, 10, &[A2], T1);
    agree_all(&w, &[r, r2]);
}

// spec/validity.md §1: the hostile party's grant to a made-up key holds nothing where the removal is
// trusted, its content included.
#[test]
fn a_made_up_key_holds_nothing_where_the_removal_is_trusted() {
    let (mut w, gx, _) = paired();
    w.grant(X, 2, &[], A, Z, Admin, &[]);
    w.grant(Z, 3, &[], A, H, Gone, &[gx]);
    w.content(Z, 4, &[A], T1);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    w.content(H, 8, &[A], T1);
    agree_all(&w, &[]);
    agree_all(&w, &[r]);
}

// spec/validity.md §2.4 Writing addenda: a removal reaches a unit only through a node holding both.
#[test]
fn a_removal_logged_only_where_the_node_wrote_leaves_a_window() {
    let (mut w, gx, _) = paired();
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    let first = w.content(X, 8, &[A, ORG], T2);
    let source = Set::from([first, gx]);
    let v = View { held: evidence(&w, &Set::from([first]), &source), trust: Set::new() };
    agree(&w, &v);
    agree(&w, &View { held: evidence(&w, &Set::from([first, r]), &source), ..v });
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

// spec/validity.md §1.7 (List: nothing but the frontier decides what X's writes before T
// survive): X's grant H's removal does not list falls, with K's writes resting on it, whoever else
// received it; listed, it stands.
#[test]
fn a_grant_the_removal_does_not_list_falls_and_a_listed_one_stands() {
    let (mut w, gs, kc, r, later) = shared_by_x();
    agree_all(&w, &[r]);
    let (inp, p) = walk(&w, &all(&w, &[r]));
    assert_eq!(p.status(&inp.ids[&gs]), Some(Status::Dropped));
    assert_eq!((verdict(&w, &all(&w, &[r]), kc), verdict(&w, &all(&w, &[r]), later)), (Some(Content::Invalid), Some(Content::Invalid)));
    let f = list(&[gs]);
    w.edit(r, |k| k.listing(f));
    agree_all(&w, &[r]);
    let (inp, p) = walk(&w, &all(&w, &[r]));
    assert_eq!(p.status(&inp.ids[&gs]), Some(Status::Applied));
}

// spec/validity.md §1.4: the same for a removal X made: unlisted, it is undone and A2 holds T1
// again; listed, it stands.
#[test]
fn a_removal_the_removed_party_made_stands_only_where_listed() {
    let (mut w, ..) = paired();
    w.grant(B, 2, &[A], T1, A2, Write, &[]);
    let out = w.grant(X, 3, &[A], T1, A2, Gone, &[]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    w.content(K, 8, &[A2], T1);
    agree_all(&w, &[r]);
    let (inp, p) = walk(&w, &all(&w, &[r]));
    assert_eq!(p.status(&inp.ids[&out]), Some(Status::Dropped));
    let f = list(&[out]);
    w.edit(r, |k| k.listing(f));
    agree_all(&w, &[r]);
    let (inp, p) = walk(&w, &all(&w, &[r]));
    assert_eq!(p.status(&inp.ids[&out]), Some(Status::Applied));
}

// ---- Re-grant from the first applied write ----

// spec/validity.md §2.5 Re-grant: a re-granted path's writes count from each hop's first point,
// its first applied write: the collateral grantee's write before its re-grant stays invalid.
#[test]
fn a_collateral_grantees_writes_count_only_from_its_re_grant() {
    let (mut w, ..) = paired();
    w.grant(X, 2, &[], A, N5, Admin, &[]);
    let week = w.content(N5, 3, &[A], T1);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    w.grant(H, 8, &[], A, N5, Admin, &[]);
    let after = w.content(N5, 9, &[A], T1);
    agree_all(&w, &[r]);
    assert_eq!(verdict(&w, &all(&w, &[r]), week), Some(Content::Invalid));
    assert_eq!(verdict(&w, &all(&w, &[r]), after), Some(Content::Valid(By::Held)));
}

// spec/validity.md §2.5 Re-grant: a grant the hostile party backdates never applies, so an actor
// granted later may not stamp content back to it.
#[test]
fn a_backdated_grant_moves_no_first_point_back() {
    let (mut w, ..) = paired();
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    w.grant(X, 2, &[A], T1, A2, Write, &[]);
    w.grant(B, 7, &[A], T1, A2, Write, &[]);
    let early = w.content(K, 4, &[A2], T1);
    agree_all(&w, &[r]);
    assert_eq!(verdict(&w, &all(&w, &[r]), early), Some(Content::Invalid));
}

// spec/validity.md §2.5 Re-grant: a re-granted path counts from the latest of its hops' first
// points: X's write through A2 before A2's share of T1 stays invalid though X's own grant on A2 is
// older (the walk's own world, read by the model too).
#[test]
fn a_re_grant_counts_from_the_latest_hops_first_point() {
    let mut w = account();
    w.grant(K, 1, &[], A2, X, Write, &[]);
    let early = w.content(X, 3, &[A2], T1);
    w.grant(H, 5, &[A], T1, A2, Write, &[]);
    let late = w.content(X, 6, &[A2], T1);
    agree_all(&w, &[]);
    assert_eq!(verdict(&w, &all(&w, &[]), early), Some(Content::Invalid));
    assert_eq!(verdict(&w, &all(&w, &[]), late), Some(Content::Valid(By::Held)));
}

// spec/validity.md §2.5 Re-grant: each hop's first point is its own, not the first moment the
// whole path gave the role: N5 joins A2 while A2's share of T1 is cut, and its write in that gap
// counts once the share is re-granted, as an older member's does.
#[test]
fn a_hops_first_point_is_its_own() {
    let mut w = account();
    w.grant(K, 1, &[], A2, X, Write, &[]);
    w.grant(H, 1, &[A], T1, A2, Write, &[]);
    w.grant(H, 2, &[A], T1, A2, Gone, &[]);
    w.grant(K, 3, &[], A2, N5, Write, &[]);
    let old = w.content(X, 4, &[A2], T1);
    let new = w.content(N5, 4, &[A2], T1);
    w.grant(H, 5, &[A], T1, A2, Write, &[]);
    agree_all(&w, &[]);
    let p = all(&w, &[]);
    assert_eq!([verdict(&w, &p, old), verdict(&w, &p, new)], [Some(Content::Valid(By::Regranted)); 2]);
}

// spec/validity.md §2.5 Re-grant: an applied may-grant grant is its grant's first point: GU holds write on T1 with the flag, X (K's writer on A2 with the flag, GU's mint) grants N5 write
// through it; N5's write, cut by H's removal of N5, counts again once H grants N5 write back.
#[test]
fn an_applied_may_grant_grant_is_a_first_point() {
    let mut w = account();
    w.push(H, 1, &[A], T1, Kind::set(GU, Write).may_grant());
    w.grant_flagged(K, 1, &[], A2, X, Write, &[]);
    w.push(X, 2, &[A2, GU], T1, Kind::set(N5, Write));
    let early = w.content(N5, 3, &[], T1);
    w.grant(H, 5, &[A], T1, N5, Gone, &[]);
    w.grant(H, 7, &[A], T1, N5, Write, &[]);
    agree_all(&w, &[]);
    assert_eq!(verdict(&w, &all(&w, &[]), early), Some(Content::Valid(By::Regranted)));
}

// spec/validity.md §2.5 Re-grant: a stranger's grant applies nowhere, so it moves no first
// point back (the walk's own world, read by the model too).
#[test]
fn a_strangers_grant_moves_no_first_point_back() {
    let mut w = account();
    w.grant(Z, 2, &[], T1, A2, Write, &[]);
    let early = w.content(K, 4, &[A2], T1);
    w.grant(H, 7, &[A], T1, A2, Write, &[]);
    agree_all(&w, &[]);
    assert_eq!(verdict(&w, &all(&w, &[]), early), Some(Content::Invalid));
}

// ---- Addenda ----

// spec/validity.md §2.3: an addendum vouches only against a removal ordered before it: B's
// addendum stamped before H's removal keeps nothing; the one after keeps X's write.
#[test]
fn an_addendum_vouches_only_after_its_removal() {
    let (mut w, ..) = paired();
    let xc = w.content(X, 3, &[A], T1);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    w.addendum(B, 5, &[A], T1, r, &[xc]);
    agree_all(&w, &[r]);
    assert_eq!(verdict(&w, &all(&w, &[r]), xc), Some(Content::Invalid));
    w.addendum(B, 7, &[A], T1, r, &[xc]);
    agree_all(&w, &[r]);
    assert_eq!(verdict(&w, &all(&w, &[r]), xc), Some(Content::Valid(By::Vouched)));
}

// spec/validity.md §2.3 Addenda: an addendum keyed by a commit answers the cut its second part
// makes.
#[test]
fn an_addendum_answers_every_cut_its_removals_commit_makes() {
    let (mut w, ..) = paired();
    w.grant(K, 1, &[], A2, Z, Write, &[]);
    w.grant(H, 1, &[A], T1, A2, Write, &[]);
    let zc = w.content(Z, 3, &[A2], T1);
    let r = w.push(H, 6, &[], A, Kind::set(X, Gone));
    let cut = w.push(H, 6, &[A], T1, Kind::set(A2, Gone));
    w.group(&[r, cut]);
    w.addendum(B, 7, &[A], T1, r, &[zc]);
    agree_all(&w, &[]);
    assert_eq!(verdict(&w, &all(&w, &[]), zc), Some(Content::Valid(By::Vouched)));
}

// spec/validity.md §2.3: an addendum vouches for no commit of its own author.
#[test]
fn an_addendum_vouches_for_no_commit_of_its_own_author() {
    let (mut w, ..) = paired();
    w.grant(K, 1, &[], A2, X, Write, &[]);
    w.grant(B, 2, &[A], T1, A2, Write, &[]);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    let back = w.content(X, 4, &[A], T1);
    w.addendum(X, 7, &[A2], T1, r, &[back]);
    agree_all(&w, &[r]);
    assert_eq!(verdict(&w, &all(&w, &[r]), back), Some(Content::Invalid));
}

// spec/validity.md §2.3: a re-granted writer's addendum written after its new grant vouches.
#[test]
fn a_re_granted_writers_later_addendum_vouches() {
    let (mut w, ..) = paired();
    w.grant(X, 2, &[], A, N5, Admin, &[]);
    let xc = w.content(X, 3, &[A], T1);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    w.addendum(N5, 7, &[A], T1, r, &[xc]);
    w.grant(H, 8, &[], A, N5, Admin, &[]);
    agree_all(&w, &[r]);
    assert_eq!(verdict(&w, &all(&w, &[r]), xc), Some(Content::Invalid));
    w.addendum(N5, 9, &[A], T1, r, &[xc]);
    agree_all(&w, &[r]);
    assert_eq!(verdict(&w, &all(&w, &[r]), xc), Some(Content::Valid(By::Vouched)));
}

// ---- Purge authors ----

// spec/history.md §2: the author right is held only through the request's own chain.
#[test]
fn a_purge_holds_the_right_only_through_its_own_chain() {
    let mut w = may_grant_world();
    w.content_as(K, 2, &[A2], T1, 1);
    w.grant(H, 1, &[], A, X, Admin, &[]);
    w.purge(X, 3, &[A], T1, A2);
    agree_all(&w, &[]);
    w.purge(X, 4, &[A2], T1, A2);
    agree_all(&w, &[]);
}

// spec/history.md §2: a removed author's backdated purge through the cut grant takes nothing;
// listed by the removal it stands.
#[test]
fn a_removed_authors_backdated_purge_takes_nothing() {
    let mut w = may_grant_world();
    w.grant(H, 1, &[], A, X, Admin, &[]);
    w.content_as(H, 2, &[A], T1, 1);
    w.content_as(K, 2, &[A2], T1, 1);
    let q = w.purge(X, 5, &[A], T1, A);
    w.purge(X, 5, &[A2], T1, A2);
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    agree_all(&w, &[]);
    agree_all(&w, &[r]);
    w.edit(r, |kind| kind.listing(Set::from([q])));
    agree_all(&w, &[r]);
}

// ---- Covers ----

// spec/validity.md §2.6: a cover by a writer not yet holding the removal carries the late write
// for good (the accepted window).
#[test]
fn a_cover_by_a_writer_not_yet_holding_the_removal_carries_the_late_write() {
    let s = Setup { x_a2: 0, ..Setup::default() };
    let m = Sim::build(&s, &Rules::fixed(), &[Move { kind: 41, ts: 7, made: 7 }], &mut Rng(1));
    let late = *m.hostile_moves.keys().next().unwrap();
    for n in [B, K, RD, RD3] {
        let v = m.view(n, &Rules::fixed());
        agree(&m.w, &v);
        let (_, p) = walk(&m.w, &v);
        assert!(p.copies().contains(&model_cid(&m.w, late)), "node {n}");
    }
}

// spec/validity.md §2.6: an own cover named by the removal: the valid covers' copies show the
// forgotten write, named or not.
#[test]
fn a_removal_naming_its_own_cover_keeps_what_the_cover_carries() {
    let (mut w, ..) = paired();
    let x = w.content(X, 3, &[A], T1);
    w.push(B, 4, &[A], T1, Kind::Cover { carries: Set::from([x]) });
    let own = w.push(H, 5, &[A], T1, Kind::Cover { carries: Set::from([x]) });
    let r = w.grant(H, 6, &[], A, X, Gone, &[own]);
    agree(&w, &all(&w, &[r]).without(&[x]));
    w.edit(r, |k| k.listing(Set::new()));
    agree(&w, &all(&w, &[r]).without(&[x]));
}

// spec/validity.md §2.6: a fallen cover takes nothing honest; listed, it carries both.
#[test]
fn a_fallen_cover_takes_nothing_honest() {
    let (mut w, ..) = paired();
    let b = w.content(B, 2, &[A], T1);
    let x = w.content(X, 3, &[A], T1);
    let xc = w.push(X, 4, &[A], T1, Kind::Cover { carries: Set::from([b, x]) });
    let r = w.grant(H, 6, &[], A, X, Gone, &[]);
    agree_all(&w, &[r]);
    agree(&w, &all(&w, &[r]).without(&[b, x]));
    w.edit(r, |k| k.listing(Set::from([xc])));
    agree(&w, &all(&w, &[r]).without(&[b, x]));
    assert_eq!(verdict(&w, &all(&w, &[r]), b), Some(Content::Valid(By::Held)));
    assert_eq!(verdict(&w, &all(&w, &[r]), x), Some(Content::Valid(By::Listed)));
}

// ---- Forks ----

// spec/validity.md §5.1 Trust set: two removals each undoing one of two removed keys' backdated
// lowerings of B (X's and N5's, after X removed N5 and H removed X) change nothing trusted alone,
// so each is tried beside the other: at a node trusting nothing both are shown, and the walk and
// the model agree on them and on the reading once both are chosen.
#[test]
fn masking_lowerings_removals_are_shown_together() {
    let s = Setup { n5: 3, ..Setup::default() };
    let m = Sim::build(&s, &Rules::fixed(), &[Move { kind: 50, ts: 2, made: 7 }, Move { kind: 48, ts: 2, made: 8 }], &mut Rng(0));
    let v = m.view(N6, &Rules::fixed());
    agree(&m.w, &v);
    let (_, mut p) = walk(&m.w, &v);
    assert_eq!(p.forks().len(), 2);
    agree(&m.w, &v.trusting(&[m.r, m.out5.unwrap()]));
}

// ---- Alike: a reader outside A ----

// spec/validity.md §3: a reader holding its evidence reads as a member.
#[test]
fn a_reader_holding_its_evidence_reads_as_a_member() {
    let (mut w, ..) = paired();
    let g5 = w.grant(X, 2, &[], A, N5, Admin, &[]);
    w.content(N5, 3, &[A], T1);
    let r = w.grant(H, 6, &[], A, X, Gone, &[g5]);
    w.content(N5, 8, &[A], T1);
    let held = View::all(&w).held;
    let unit: Set = held.iter().copied().filter(|&i| w.commits[i].on == T1 || i == r).collect();
    agree(&w, &View { held: evidence(&w, &unit, &held), trust: Set::from([r]) });
}

// ---- The walk's own: spec sentences no model test reaches ----

fn role_class(on: u32, path: &[u32]) -> Part {
    let d = Delta { aspect: Ak::new("keys.0").unwrap(), needs: R::Admin, purge_author: 0, class: DeltaClass::RoleClass };
    Part { on: t(on), path: path.iter().map(|&x| t(x)).collect(), direct: 0, kind: PartKind::Delta(d) }
}

fn grant(on: u32, path: &[u32], actor: u32, value: Option<Grant>, listing: Option<&[u64]>) -> Part {
    let frontier = listing.map(|l| Frontier::new(l.iter().map(|&i| cid(i))));
    Part { on: t(on), path: path.iter().map(|&x| t(x)).collect(), direct: 0, kind: PartKind::Grant(GrantWrite { actor: Actor::Thing(t(actor)), value, frontier, ends: true }) }
}

const KH: u32 = 1;
const KX: u32 = 3;
const KB: u32 = 2;
const KA: u32 = 10;
const KT: u32 = 13;
const KS: u32 = 14;

fn recs() -> BTreeMap<Tid, Actor> {
    super::hand_records([(t(KA), t(KH)), (t(KT), t(KA)), (t(KS), t(KA))])
}

fn admin() -> Option<Grant> {
    Some(Grant::new(R::Admin))
}

// spec/permissions.md §1.4 Paths: a commit signed as S on S, nothing listed, has the members [S] and rests
// on its key hop alone; along any other path it names S twice.
#[test]
fn a_thing_writes_on_itself_as_its_only_member() {
    let commits = [commit(1, ms(2), KX, vec![role_class(KX, &[])]), commit(2, ms(2), KX, vec![role_class(KX, &[KA])])];
    let p = Paths::evaluate(&recs(), BTreeSet::new(), &commits);
    assert_eq!(p.content(&WriteId(cid(1), 0)), Some(Content::Valid(By::Held)));
    assert_eq!(p.content(&WriteId(cid(2), 0)), Some(Content::Invalid));
}

// spec/permissions.md §1.3 Mint admin: a record coming late gives its grant from the start: KX's grants on KA
// and KB (minted by KX) rest on KX's key hop and record grants, which no held part sets, so each is
// a component of its own; KX's record (its key) and the mint records arriving reads them as from
// scratch. Undone (the late record touching only its own grant's component), they stay unapplied.
#[test]
fn a_late_record_reaches_every_part_resting_on_its_grant() {
    let commits = [commit(1, ms(2), KX, vec![grant(KA, &[], KB, admin(), Some(&[]))]), commit(2, ms(3), KX, vec![grant(KT, &[], KZ, admin(), Some(&[]))])];
    let recs = super::hand_records([(t(KA), t(KX)), (t(KT), t(KX))]);
    let mut p = Paths::new(&BTreeMap::new(), BTreeSet::new());
    p.add(&commits);
    assert_eq!(p.status(&WriteId(cid(1), 0)), Some(Status::Unapplied));
    let came: Vec<(Tid, Actor)> = recs.iter().map(|(t, h)| (*t, *h)).collect();
    p.sync(&came, &[], &[], &[], &BTreeMap::new());
    let scratch = Paths::evaluate(&recs, BTreeSet::new(), &commits);
    for c in [1, 2] {
        assert_eq!(p.status(&WriteId(cid(c), 0)), Some(Status::Applied));
        assert_eq!(p.status(&WriteId(cid(c), 0)), scratch.status(&WriteId(cid(c), 0)));
    }
}

fn key_grant(on: u32, key: KeyActorId, value: Option<Grant>) -> Part {
    Part { on: t(on), path: vec![], direct: 0, kind: PartKind::Grant(GrantWrite { actor: Actor::Key(key), value, frontier: Some(Frontier::default()), ends: true }) }
}

/// A plain delta on `on` by `on` itself, nothing listed.
fn own_doc(on: u32) -> Part {
    doc(on, &[], "doc.0", DeltaClass::Plain)
}

fn signed(id: u64, ts: u64, key: KeyActorId, author: u32, parts: Vec<Part>) -> Commit {
    Commit { key, ..commit(id, ms(ts), author, parts) }
}

// spec/permissions.md §1.2, §2: a key hop's grant is a grant like any (Keys K1 to K5 of
// notes/write-path.md). A thing acting as itself writes its own roster and key grants by
// its key hop alone, as any admin of it: KX's
// record key grants KB admin on KX and a second key write; the second key signs content as KX
// (write) but grants nothing (explicit, needs admin); the record key lowering its own grant, acting
// as KX, is its self-removal (no hop), after which it signs nothing as KX.
#[test]
fn a_key_hops_grant_is_a_grant_like_any() {
    let k2 = KeyActorId([7; 32]);
    let rk = super::own(t(KX));
    let commits = [
        commit(1, ms(2), KX, vec![grant(KX, &[], KB, admin(), Some(&[]))]),
        commit(2, ms(3), KX, vec![key_grant(KX, k2, Some(Grant::new(R::Write)))]),
        signed(3, 4, k2, KX, vec![role_class(KX, &[]), own_doc(KX)]),
        signed(4, 5, k2, KX, vec![grant(KX, &[], KZ, admin(), Some(&[]))]),
        signed(5, 6, rk, KX, vec![key_grant(KX, rk, None)]),
        commit(6, ms(7), KX, vec![own_doc(KX)]),
        // a stranger's key holds nothing
        signed(7, 8, KeyActorId([9; 32]), KX, vec![own_doc(KX)]),
    ];
    let p = Paths::evaluate(&recs(), BTreeSet::new(), &commits);
    assert_eq!(p.status(&WriteId(cid(1), 0)), Some(Status::Applied));
    assert_eq!(p.status(&WriteId(cid(2), 0)), Some(Status::Applied));
    assert_eq!(p.content(&WriteId(cid(3), 0)), Some(Content::Invalid), "admin-only by a write key");
    assert_eq!(p.content(&WriteId(cid(3), 1)), Some(Content::Valid(By::Held)));
    assert_eq!(p.status(&WriteId(cid(4), 0)), Some(Status::Unapplied));
    assert_eq!(p.status(&WriteId(cid(5), 0)), Some(Status::Applied));
    assert_eq!(p.finals().get(&(Actor::Key(rk), t(KX))).map(|f| f.0), Some(None));
    assert_eq!(p.content(&WriteId(cid(6), 0)), Some(Content::Invalid));
    assert_eq!(p.content(&WriteId(cid(7), 0)), Some(Content::Invalid));
    // a thing's own grant on itself is still a grant write whose actor is its target
    let own = [commit(8, ms(2), KX, vec![grant(KX, &[], KX, None, Some(&[]))])];
    assert_eq!(Paths::evaluate(&recs(), BTreeSet::new(), &own).status(&WriteId(cid(8), 0)), Some(Status::Unapplied));
}

// spec/permissions.md §1.1: a grant write whose actor is its target is not applied, whoever
// writes it: KA's mint admin granting KA admin on KA sets no grant.
#[test]
fn an_grant_write_whose_actor_is_its_target_is_not_applied() {
    let commits = [commit(1, ms(2), KH, vec![grant(KA, &[], KA, admin(), Some(&[]))])];
    let p = Paths::evaluate(&recs(), BTreeSet::new(), &commits);
    assert_eq!(p.status(&WriteId(cid(1), 0)), Some(Status::Unapplied));
    assert!(p.history(&Actor::Thing(t(KA)), &t(KA)).is_empty());
}

// spec/validity.md §1.1: a removal saying retain (`until` 0, role read) restores read in the
// grant as restored, as the spec's words read it (issues/walk-open-readings.md 2, open):
// a second explicit removal of the same actor then falls from read to none and is judged.
#[test]
fn a_retain_removal_restores_read_as_the_spec_reads_it() {
    let commits = [
        commit(1, ms(1), KH, vec![grant(KA, &[], KX, admin(), Some(&[]))]),
        commit(2, ms(5), KH, vec![grant(KA, &[], KX, Some(Grant::kept_end()), Some(&[]))]),
        commit(3, ms(6), KH, vec![grant(KA, &[], KX, None, Some(&[]))]),
    ];
    let p = Paths::evaluate(&recs(), BTreeSet::new(), &commits);
    let w = p.writes(&Actor::Thing(t(KX)), &t(KA));
    assert_eq!(w.len(), 3);
    assert_eq!((w[2].restored, w[2].explicit), (Some(R::Read), true), "{w:?}");
    assert!(!w[2].cuts(R::Write) && w[1].cuts(R::Write));
}

fn admin_only(on: u32, path: &[u32], class: DeltaClass) -> Part {
    let aspect = Ak::new(if matches!(class, DeltaClass::Addendum { .. }) { "addenda.0" } else { "doc^.0" }).unwrap();
    let d = Delta { aspect, needs: R::Admin, purge_author: 0, class };
    Part { on: t(on), path: path.iter().map(|&x| t(x)).collect(), direct: 0, kind: PartKind::Delta(d) }
}

// spec/validity.md §2.2: an admin-only delta is judged with admin in place of write: cut by a
// fall from admin, vouched for only by an addendum whose path gives admin. X, admin on A, writes
// admin-only content on T; H lowers X to write listing nothing; N's addendum (write on A) vouches
// for nothing, B's (admin) does. X's plain write stays valid: the lowering is no cut below write.
#[test]
fn an_addendum_vouches_for_admin_only_content_only_by_admin() {
    const KN: u32 = 4;
    let base = vec![
        commit(1, ms(1), KH, vec![grant(KA, &[], KX, admin(), Some(&[]))]),
        commit(2, ms(1), KH, vec![grant(KA, &[], KB, admin(), Some(&[]))]),
        commit(3, ms(1), KH, vec![grant(KA, &[], KN, Some(Grant::new(R::Write)), Some(&[]))]),
        commit(4, ms(2), KX, vec![admin_only(KT, &[KA], DeltaClass::Plain)]),
        commit(5, ms(2), KX, vec![role_class(KT, &[KA])]),
        commit(6, ms(2), KX, vec![Part { direct: 0, kind: PartKind::Delta(Delta { aspect: Ak::new("doc.0").unwrap(), needs: R::Write, purge_author: 0, class: DeltaClass::Plain }), ..role_class(KT, &[KA]) }]),
        commit(7, ms(5), KH, vec![grant(KA, &[], KX, Some(Grant::new(R::Write)), Some(&[]))]),
    ];
    let by = |author, id| commit(id, ms(6), author, vec![admin_only(KT, &[KA], DeltaClass::Addendum { entries: BTreeMap::from([(cid(7), Frontier::new([cid(4), cid(5)]))]) })]);
    let p = Paths::evaluate(&recs(), BTreeSet::new(), &[base.clone(), vec![by(KN, 8)]].concat());
    assert_eq!(p.content(&WriteId(cid(4), 0)), Some(Content::Invalid));
    assert_eq!(p.content(&WriteId(cid(6), 0)), Some(Content::Valid(By::Held)));
    let p = Paths::evaluate(&recs(), BTreeSet::new(), &[base, vec![by(KB, 8)]].concat());
    assert_eq!(p.content(&WriteId(cid(4), 0)), Some(Content::Valid(By::Vouched)));
    // a role-class delta is no content an addendum vouches for
    assert_eq!(p.content(&WriteId(cid(5), 0)), Some(Content::Invalid));
}

// spec/validity.md §2.3: a commit carrying a purge request is no content an addendum vouches
// for: X's commit of a write and a purge request, cut, stays invalid whatever B's addendum lists.
#[test]
fn an_addendum_vouches_for_no_commit_carrying_a_purge_request() {
    let base = vec![
        commit(1, ms(1), KH, vec![grant(KA, &[], KX, admin(), Some(&[]))]),
        commit(2, ms(1), KH, vec![grant(KA, &[], KB, admin(), Some(&[]))]),
        commit(4, ms(2), KX, vec![admin_only(KT, &[KA], DeltaClass::Plain), Part { direct: 0, kind: PartKind::Delta(Delta { aspect: Ak::new("doc^.0").unwrap(), needs: R::Write, purge_author: 1, class: DeltaClass::Purge { destroy: false } }), ..role_class(KT, &[KA]) }]),
        commit(5, ms(2), KX, vec![admin_only(KT, &[KA], DeltaClass::Plain)]),
        commit(7, ms(5), KH, vec![grant(KA, &[], KX, None, Some(&[]))]),
        commit(8, ms(6), KB, vec![admin_only(KT, &[KA], DeltaClass::Addendum { entries: BTreeMap::from([(cid(7), Frontier::new([cid(4), cid(5)]))]) })]),
    ];
    let p = Paths::evaluate(&recs(), BTreeSet::new(), &base);
    assert_eq!(p.content(&WriteId(cid(4), 0)), Some(Content::Invalid));
    assert_eq!(p.content(&WriteId(cid(5), 0)), Some(Content::Valid(By::Vouched)));
}

// ---- Rules no model control names: one world each, failing where the rule is dropped ----

const KZ: u32 = 4;
const KY: u32 = 6;

fn doc(on: u32, path: &[u32], aspect: &str, class: DeltaClass) -> Part {
    let d = Delta { aspect: Ak::new(aspect).unwrap(), needs: R::Write, purge_author: 0, class };
    Part { on: t(on), path: path.iter().map(|&x| t(x)).collect(), direct: 0, kind: PartKind::Delta(d) }
}

fn plain(on: u32) -> Part {
    doc(on, &[KA], "doc.0", DeltaClass::Plain)
}

fn addendum(on: u32, removal: u64, list: &[u64]) -> Part {
    doc(on, &[KA], "addenda.0", DeltaClass::Addendum { entries: BTreeMap::from([(cid(removal), Frontier::new(list.iter().map(|&i| cid(i))))]) })
}

fn snapshot(on: u32, aspect: &str, carries: &[u64]) -> Part {
    doc(on, &[KA], aspect, DeltaClass::Snapshot { carries: Frontier::new(carries.iter().map(|&i| cid(i))), own: false })
}

/// H grants each of `who` admin on A at 1 (commit IDs 100 on).
fn admins(who: &[u32]) -> Vec<Commit> {
    (0u64..).zip(who).map(|(i, &k)| commit(100 + i, ms(1), KH, vec![grant(KA, &[], k, admin(), Some(&[]))])).collect()
}

fn verdicts(commits: &[Commit]) -> Paths {
    Paths::evaluate(&recs(), BTreeSet::new(), commits)
}

// spec/validity.md §2.3 Addenda: an addendum vouches only for a delta ordered before its
// removal: X's write stamped after H's removal stays invalid whatever B's addendum lists (else a
// colluding writer keeps the removed party's later writes).
#[test]
fn an_addendum_vouches_for_nothing_stamped_after_its_removal() {
    let mut w = admins(&[KX, KB]);
    w.push(commit(7, ms(6), KH, vec![grant(KA, &[], KX, None, Some(&[]))]));
    w.push(commit(8, ms(8), KX, vec![plain(KT)]));
    w.push(commit(9, ms(9), KB, vec![addendum(KT, 7, &[8])]));
    assert_eq!(verdicts(&w).content(&WriteId(cid(8), 0)), Some(Content::Invalid));
}

// spec/validity.md §2.3 Addenda: an addendum vouches only for deltas on its own thing: B's
// addendum on S names X's write on T in vain; the same on T vouches.
#[test]
fn an_addendum_vouches_only_on_its_own_thing() {
    let base = [admins(&[KX, KB]), vec![commit(4, ms(2), KX, vec![plain(KT)]), commit(7, ms(6), KH, vec![grant(KA, &[], KX, None, Some(&[]))])]].concat();
    let on = |thing| verdicts(&[base.clone(), vec![commit(9, ms(7), KB, vec![addendum(thing, 7, &[4])])]].concat()).content(&WriteId(cid(4), 0));
    assert_eq!(on(KS), Some(Content::Invalid));
    assert_eq!(on(KT), Some(Content::Valid(By::Vouched)));
}

// spec/validity.md §2.6 Copies: a list naming a snapshot names what it carries for that
// snapshot's thing and aspect, and only a valid snapshot of the delta's thing and aspect shows its
// copy: H's removal names B's snapshots of T's `other.0` and of S's `doc.0`, both carrying X's
// write on T's `doc.0`, which stays cut and is no copy; a snapshot of T's `doc.0` names it.
#[test]
fn a_snapshot_names_and_copies_only_its_own_thing_and_aspect() {
    let with = |s: Part| {
        let w = [admins(&[KX, KB]), vec![commit(4, ms(2), KX, vec![plain(KT)]), commit(5, ms(3), KB, vec![s]), commit(7, ms(6), KH, vec![grant(KA, &[], KX, None, Some(&[5]))])]].concat();
        verdicts(&w).content(&WriteId(cid(4), 0))
    };
    assert_eq!(with(snapshot(KT, "other.0", &[4])), Some(Content::Invalid));
    assert_eq!(with(snapshot(KS, "doc.0", &[4])), Some(Content::Invalid));
    assert_eq!(with(snapshot(KT, "doc.0", &[4])), Some(Content::Valid(By::Listed)));
}

// spec/validity.md §2.3 Addenda: addenda vouch for no snapshot: X's snapshot, cut, stays
// invalid whatever B's addendum lists.
#[test]
fn an_addendum_vouches_for_no_snapshot() {
    let w = [admins(&[KX, KB]), vec![commit(4, ms(2), KX, vec![snapshot(KT, "doc.0", &[])]), commit(7, ms(6), KH, vec![grant(KA, &[], KX, None, Some(&[]))]), commit(9, ms(7), KB, vec![addendum(KT, 7, &[4])])]].concat();
    assert_eq!(verdicts(&w).content(&WriteId(cid(4), 0)), Some(Content::Invalid));
}

// spec/validity.md §2.3 Addenda (no addendum vouches for an addendum): a witness's addendum falls
// with the witness. X's write is cut by H's removal at 5; Y's addendum at 6 vouches for it until
// H removes Y at 7 without listing it; B's addendum at 8 listing Y's keeps neither.
#[test]
fn a_witness_addendum_falls_with_the_witness() {
    let base = [
        admins(&[KX, KB, KY]),
        vec![
            commit(10, ms(2), KX, vec![plain(KT)]),
            commit(11, ms(5), KH, vec![grant(KA, &[], KX, None, Some(&[]))]),
            commit(12, ms(6), KY, vec![addendum(KT, 11, &[10])]),
        ],
    ]
    .concat();
    let ids = [10, 12].map(|i| WriteId(cid(i), 0));
    let p = verdicts(&base);
    assert_eq!(ids.map(|id| p.content(&id)), [Some(Content::Valid(By::Vouched)), Some(Content::Valid(By::Held))]);
    let removed = [base, vec![commit(13, ms(7), KH, vec![grant(KA, &[], KY, None, Some(&[]))]), commit(14, ms(8), KB, vec![addendum(KT, 13, &[12])])]].concat();
    let p = verdicts(&removed);
    assert!(ids.iter().all(|id| p.content(id) == Some(Content::Invalid)), "{:?}", ids.map(|id| p.content(&id)));
    assert_eq!(p.content(&WriteId(cid(14), 0)), Some(Content::Valid(By::Held)));
}

// spec/validity.md §2.6 Copies: no snapshot carries a role commit, so no list names one through
// a snapshot and no snapshot shows one as a copy: H's removal names B's `keys.0` snapshot claiming
// X's key rotation, which stays cut.
#[test]
fn no_snapshot_carries_a_role_commit() {
    let snap = doc(KT, &[KA], "keys.0", DeltaClass::Snapshot { carries: Frontier::new([cid(4)]), own: false });
    let snap = Part { kind: PartKind::Delta(Delta { needs: R::Admin, ..match snap.kind { PartKind::Delta(d) => d, _ => unreachable!() } }), ..snap };
    let w = [admins(&[KX, KB]), vec![commit(4, ms(2), KX, vec![role_class(KT, &[KA])]), commit(5, ms(3), KB, vec![snap]), commit(7, ms(6), KH, vec![grant(KA, &[], KX, None, Some(&[5]))])]].concat();
    let p = verdicts(&w);
    assert_eq!(p.content(&WriteId(cid(5), 0)), Some(Content::Valid(By::Held)));
    assert_eq!(p.content(&WriteId(cid(4), 0)), Some(Content::Invalid));
    assert!(p.copies().is_empty());
}

// spec/validity.md §2.6 Copies: only a list reads what a snapshot carries for validity. B's
// snapshot of X's cut write, coming and going, is reported in `carried` where no held list names
// it (the write turns a copy and back, never valid) and in `named` where H's removal lists it (the
// write turns valid and back): the two never hold the same commit.
#[test]
fn a_snapshot_reports_what_it_carries_as_named_only_where_a_list_names_it() {
    let write = WriteId(cid(4), 0);
    let snap = commit(5, ms(3), KB, vec![snapshot(KT, "doc.0", &[4])]);
    for (list, with) in [(&[][..], Content::Copied), (&[5][..], Content::Valid(By::Listed))] {
        let w = [admins(&[KX, KB]), vec![commit(4, ms(2), KX, vec![plain(KT)]), commit(7, ms(6), KH, vec![grant(KA, &[], KX, None, Some(list))])]].concat();
        let mut p = verdicts(&w);
        assert_eq!(p.content(&write), Some(Content::Invalid));
        for (add, now) in [(true, with), (false, Content::Invalid)] {
            let ch = if add { p.add(std::slice::from_ref(&snap)) } else { p.forget(&[cid(5)]) };
            let (named, carried) = (ch.named.contains(&cid(4)), ch.carried.contains(&cid(4)));
            assert_eq!((named, carried), (!list.is_empty(), list.is_empty()), "{list:?}: {ch:?}");
            assert_eq!(p.content(&write), Some(now), "{list:?}");
        }
    }
}

// spec/validity.md §2.6 Copies: a snapshot's reading lists the commits it carries among those
// held when it is read, and a carried commit arriving later brings its own pair (`Paths::sync`):
// X's write arriving after B's snapshot of it, which H's removal lists, reads as where the
// snapshot listed it from the start, with the snapshot not given again; going, it takes the pair.
#[test]
fn a_commit_arriving_after_its_snapshot_is_carried_by_it() {
    let (write, s) = (commit(4, ms(2), KX, vec![plain(KT)]), WriteId(cid(5), 0));
    let rest = |carries: &[u64]| [admins(&[KX, KB]), vec![commit(5, ms(3), KB, vec![snapshot(KT, "doc.0", carries)]), commit(7, ms(6), KH, vec![grant(KA, &[], KX, None, Some(&[5]))])]].concat();
    let mut p = verdicts(&rest(&[]));
    assert!(!p.reads(&write, &[s]));
    let ch = p.sync(&[], &[], &[], std::slice::from_ref(&write), &BTreeMap::from([(cid(4), vec![s])]));
    assert!(ch.parts.contains(&WriteId(cid(4), 0)), "{ch:?}");
    assert_eq!(p.content(&WriteId(cid(4), 0)), Some(Content::Valid(By::Listed)));
    let whole = verdicts(&[rest(&[4]), vec![write.clone()]].concat());
    assert_eq!(p.content(&s), whole.content(&s));
    // read as it is: giving either again changes nothing
    assert!(p.reads(&write, &[s]) && !p.reads(&write, &[]));
    assert!(p.reads(&commit(5, ms(3), KB, vec![snapshot(KT, "doc.0", &[4])]), &[]));
    // gone, it is no copy the snapshot's list still names
    p.sync(&[], &[], &[cid(4)], &[], &BTreeMap::from([(cid(4), vec![])]));
    assert!(p.copies().is_empty() && p.reads(&commit(5, ms(3), KB, vec![snapshot(KT, "doc.0", &[])]), &[]));
}

// spec/validity.md §2.1 Position: a commit with no grant-class part is ordered at the start of
// its `ts`, so X's key rotation stamped in the millisecond of H's removal is ordered before it and
// cut by it, whatever the authors' tids; listed, it stands.
#[test]
fn a_role_class_delta_in_its_removals_millisecond_is_ordered_before_it() {
    let w = [admins(&[KX, KB]), vec![commit(4, ms(6), KX, vec![role_class(KT, &[KA])]), commit(7, ms(6), KH, vec![grant(KA, &[], KX, None, Some(&[]))])]].concat();
    assert_eq!(verdicts(&w).content(&WriteId(cid(4), 0)), Some(Content::Invalid));
    let w = [admins(&[KX, KB]), vec![commit(4, ms(6), KX, vec![role_class(KT, &[KA])]), commit(7, ms(6), KH, vec![grant(KA, &[], KX, None, Some(&[4]))])]].concat();
    assert_eq!(verdicts(&w).content(&WriteId(cid(4), 0)), Some(Content::Valid(By::Listed)));
}

// ---- A cut's list answers that cut and, after a re-grant it took down, its grant's earlier cuts (notes/reference-models.md, evidence 26) ----

const CT: Thing = 43;

/// Z holds write on A (H's grant at 1); A holds write on CT (M's grant at 2, M CT's mint).
fn cut_twice() -> World {
    let mut w = World::new(&[(H, A), (M, CT)]);
    w.grant(H, 1, &[], A, Z, Write, &[]);
    w.grant(M, 2, &[], CT, A, Write, &[]);
    w
}

// spec/validity.md §2.1 (content): M's cut of (A, CT) refuses Z's later write through [A];
// H's later removal of Z listing it answers H's cut alone. Mutation: one answered cut answering
// every cut fails it.
#[test]
fn a_cuts_list_keeps_a_write_from_that_cut_alone() {
    let mut w = cut_twice();
    w.grant(M, 4, &[], CT, A, Gone, &[]);
    let c = w.content(Z, 5, &[A], CT);
    let r = w.grant(H, 7, &[], A, Z, Gone, &[c]);
    agree_all(&w, &[]);
    agree_all(&w, &[r]);
    assert_eq!(verdict(&w, &all(&w, &[]), c), Some(Content::Invalid));
    w.grant(H, 1, &[], A, B, Write, &[]);
    w.addendum(B, 8, &[A], CT, r, &[c]);
    agree_all(&w, &[]);
    assert_eq!(verdict(&w, &all(&w, &[]), c), Some(Content::Invalid));
}

// spec/validity.md §2.1 (content): Z's write, stamped after both removals and listed by both
// (backdated removals: an honest remover's clock passes what it received, spec/crdt.md HLC
// rules), stands where each cut lists it; where only M lists it H's cut, the grant's last
// write before it, refuses it.
#[test]
fn a_write_after_two_cuts_stands_where_each_lists_it() {
    for both in [true, false] {
        let mut w = cut_twice();
        let c = w.content(Z, 5, &[A], CT);
        w.grant(M, 4, &[], CT, A, Gone, &[c]);
        let list = if both { vec![c] } else { vec![] };
        w.grant(H, 4, &[], A, Z, Gone, &list);
        agree_all(&w, &[]);
        assert_eq!(verdict(&w, &all(&w, &[]), c), Some(if both { Content::Valid(By::Listed) } else { Content::Invalid }), "both {both}");
    }
}

// spec/validity.md §2.1 (content): two cuts of one grant after the write, the first listing it
// or not: it stands only where each cut after it is answered, an addendum against the first cut
// answering it alone, one against the second answering the first too. Mutations: an addendum
// answering any cut, a later cut answering none before it, fail it.
#[test]
fn a_write_stands_only_where_every_later_cut_of_its_grant_answers_it() {
    for listed in [true, false] {
        let mut w = World::new(&[(H, A)]);
        w.grant(H, 1, &[], A, Z, Write, &[]);
        w.grant(H, 1, &[], A, B, Write, &[]);
        let c = w.content(Z, 2, &[], A);
        let list = if listed { vec![c] } else { vec![] };
        let r1 = w.grant(H, 4, &[], A, Z, Gone, &list);
        w.grant(H, 5, &[], A, Z, Write, &[]);
        let r2 = w.grant(H, 6, &[], A, Z, Gone, &[]);
        agree_all(&w, &[]);
        assert_eq!(verdict(&w, &all(&w, &[]), c), Some(Content::Invalid));
        let mut w1 = w.clone();
        w1.addendum(B, 7, &[], A, r1, &[c]);
        agree_all(&w1, &[]);
        assert_eq!(verdict(&w1, &all(&w1, &[]), c), Some(Content::Invalid), "listed {listed}");
        w.addendum(B, 7, &[], A, r2, &[c]);
        agree_all(&w, &[]);
        assert_eq!(verdict(&w, &all(&w, &[]), c), Some(Content::Valid(By::Vouched)), "listed {listed}");
    }
}

// spec/validity.md §2.1 (content): a write stamped before its path gave the role, listed by a
// later cut: the list answers the cut, not the missing grant.
#[test]
fn a_list_gives_no_role_the_path_never_gave() {
    let mut w = World::new(&[(H, A)]);
    let c = w.content(Z, 1, &[], A);
    w.grant(H, 2, &[], A, Z, Write, &[]);
    w.grant(H, 4, &[], A, Z, Gone, &[c]);
    agree_all(&w, &[]);
    assert_eq!(verdict(&w, &all(&w, &[]), c), Some(Content::Invalid));
}

// spec/validity.md §2.1 (content): the grant before an answering cut is read at the write's
// `ts`: a grant ended by then gives nothing back. Mutation: read at the cut's `ts` fails it.
#[test]
fn an_answered_cut_gives_back_only_what_the_grant_gave_at_the_write() {
    for until in [true, false] {
        let mut w = World::new(&[(H, A)]);
        w.push(H, 1, &[], A, if until { Kind::set(Z, Write).until(3) } else { Kind::set(Z, Write) });
        let c = w.content(Z, 5, &[], A);
        w.grant(H, 2, &[], A, Z, Gone, &[c]);
        agree_all(&w, &[]);
        assert_eq!(verdict(&w, &all(&w, &[]), c), Some(if until { Content::Invalid } else { Content::Valid(By::Listed) }), "until {until}");
    }
}

// spec/validity.md §2.1 (content): a grant cut, re-granted and cut again, the second cut listing
// both of Z's writes: the one after the re-grant stands by it; the one the first cut refused,
// valid by the re-grant when H cut again, stands too, the second cut answering the first.
// Mutation: a cut answering itself alone fails it.
#[test]
fn a_second_cut_answers_the_first_cut_of_its_grant() {
    let mut w = World::new(&[(H, A)]);
    w.grant(H, 1, &[], A, Z, Write, &[]);
    let c0 = w.content(Z, 2, &[], A);
    w.grant(H, 3, &[], A, Z, Gone, &[]);
    w.grant(H, 4, &[], A, Z, Write, &[]);
    let c1 = w.content(Z, 5, &[], A);
    agree_all(&w, &[]);
    assert_eq!(verdict(&w, &all(&w, &[]), c0), Some(Content::Valid(By::Regranted)));
    w.grant(H, 6, &[], A, Z, Gone, &[c0, c1]);
    agree_all(&w, &[]);
    assert_eq!(verdict(&w, &all(&w, &[]), c0), Some(Content::Valid(By::Listed)));
    assert_eq!(verdict(&w, &all(&w, &[]), c1), Some(Content::Valid(By::Listed)));
}

// spec/validity.md §2.1 (content): as above, but Z's grant stops giving write before H cuts
// again (Z leaves and H's cut lists the leave, or the grant given back was timed): H's list
// answers its own cut alone, the first still refusing Z's write. An unlisted leave H's cut drops
// (spec/validity.md §1.4: only a list keeps a leave before a judged lowering), so it took down the
// re-grant and answers both. Mutation: any later answering cut answering the first fails it.
#[test]
fn a_second_cut_answers_the_first_only_after_a_re_grant_it_took_down() {
    for how in ["leave", "leave unlisted", "until", "timed"] {
        let mut w = World::new(&[(H, A)]);
        w.grant(H, 1, &[], A, Z, Write, &[]);
        let c0 = w.content(Z, 2, &[], A);
        w.grant(H, 3, &[], A, Z, Gone, &[]);
        let g = w.grant(H, 4, &[], A, Z, Write, &[]);
        let mut list = vec![c0];
        match how {
            "leave" => list.push(w.grant(Z, 5, &[], A, Z, Gone, &[])),
            "leave unlisted" => drop(w.grant(Z, 5, &[], A, Z, Gone, &[])),
            "until" => w.set_until(g, 5),
            _ => w.set_until(g, 9),
        }
        w.grant(H, 6, &[], A, Z, Gone, &list);
        agree_all(&w, &[]);
        let want = if how == "leave unlisted" { Content::Valid(By::Listed) } else { Content::Invalid };
        assert_eq!(verdict(&w, &all(&w, &[]), c0), Some(want), "{how}");
    }
    // the second cut still answers itself: Z's write after the timed re-grant stands
    let mut w = World::new(&[(H, A)]);
    let g = w.grant(H, 4, &[], A, Z, Write, &[]);
    w.set_until(g, 9);
    let c1 = w.content(Z, 5, &[], A);
    w.grant(H, 6, &[], A, Z, Gone, &[c1]);
    agree_all(&w, &[]);
    assert_eq!(verdict(&w, &all(&w, &[]), c1), Some(Content::Valid(By::Listed)));
}

// spec/validity.md §1.4: H lowers X from write to read, X's write at 3 kept by H's list or by B's
// addendum; X's backdated leave to none before it is dropped (unlisted), so the write stands.
#[test]
fn a_lowered_writers_backdated_leave_undoes_no_kept_write() {
    for listed in [true, false] {
        let mut w = account();
        w.grant(H, 1, &[], A, X, Write, &[]);
        w.grant(H, 1, &[], A, B, Admin, &[]);
        let c = w.content(X, 3, &[A], T1);
        let list: Vec<Id> = if listed { vec![c] } else { vec![] };
        let r = w.grant(H, 6, &[], A, X, roles_model::Role::Read, &list);
        if !listed {
            w.addendum(B, 7, &[A], T1, r, &[c]);
        }
        w.grant(X, 2, &[], A, X, Gone, &[]);
        agree_all(&w, &[]);
        agree_all(&w, &[r]);
        let want = Content::Valid(if listed { By::Listed } else { By::Vouched });
        assert_eq!(verdict(&w, &all(&w, &[]), c), Some(want), "{listed}");
    }
}

// spec/validity.md §2.3 (addenda): B's addendum against H's removal of Z keeps Z's write while
// the addendum stands against H's later removal of B: where H's list names it.
#[test]
fn an_addendum_keeps_a_write_while_it_stands_against_its_witness_removal() {
    for listed in [true, false] {
        let mut w = World::new(&[(H, A)]);
        w.grant(H, 1, &[], A, Z, Write, &[]);
        w.grant(H, 1, &[], A, B, Write, &[]);
        let c = w.content(Z, 2, &[], A);
        let r1 = w.grant(H, 4, &[], A, Z, Gone, &[]);
        let a = w.addendum(B, 5, &[], A, r1, &[c]);
        w.grant(H, 7, &[], A, B, Gone, &if listed { vec![a] } else { vec![] });
        agree_all(&w, &[]);
        assert_eq!(verdict(&w, &all(&w, &[]), c), Some(if listed { Content::Valid(By::Vouched) } else { Content::Invalid }), "listed {listed}");
    }
}

// spec/validity.md §2.3 (addenda): M cuts (A, CT) and H removes Z after Z's write through [A],
// neither listing it; W's addendum against H's removal answers H's cut alone: the write stands once
// W answers M's cut too. Mutation: an addendum answering every cut of the path fails it.
#[test]
fn an_addendum_answers_the_cut_it_is_against_alone() {
    let mut w = cut_twice();
    w.grant(M, 1, &[], CT, W, Write, &[]);
    let c = w.content(Z, 3, &[A], CT);
    let rm = w.grant(M, 4, &[], CT, A, Gone, &[]);
    let rh = w.grant(H, 5, &[], A, Z, Gone, &[]);
    w.addendum(W, 6, &[], CT, rh, &[c]);
    agree_all(&w, &[]);
    assert_eq!(verdict(&w, &all(&w, &[]), c), Some(Content::Invalid));
    w.addendum(W, 7, &[], CT, rm, &[c]);
    agree_all(&w, &[]);
    assert_eq!(verdict(&w, &all(&w, &[]), c), Some(Content::Valid(By::Vouched)));
}

// spec/validity.md §2.1 (content): Z's one commit on CT through [A] and on A; M cuts (A, CT),
// then H removes Z listing the commit: the part on A stands, the part on CT falls.
#[test]
fn a_commits_parts_answer_the_cuts_of_their_own_paths() {
    let mut w = cut_twice();
    let parts = w.split(Z, 3, Z, &[(&[A], CT), (&[], A)]);
    w.grant(M, 4, &[], CT, A, Gone, &[]);
    let honest = w.through((Z, A), |_| true);
    w.grant(H, 5, &[], A, Z, Gone, &honest);
    agree_all(&w, &[]);
    assert_eq!(verdict(&w, &all(&w, &[]), parts[0]), Some(Content::Invalid));
    assert_eq!(verdict(&w, &all(&w, &[]), parts[1]), Some(Content::Valid(By::Listed)));
}

// spec/validity.md §1.1 (names a part whose commit): an entry names its commit whole: Z's commit on T1 through [A]
// and on A, its part on T1 listed, keeps both parts; listing nothing, both fall. Mutation: an
// entry naming only its own part fails it.
#[test]
fn a_list_entry_names_its_commit_whole() {
    for listed in [false, true] {
        let (mut w, ..) = paired();
        w.grant(H, 1, &[], A, Z, Write, &[]);
        let parts = w.split(Z, 2, Z, &[(&[A], T1), (&[], A)]);
        w.grant(H, 4, &[], A, Z, Gone, &parts[..usize::from(listed)]);
        agree_all(&w, &[]);
        let want = if listed { Some(Content::Valid(By::Listed)) } else { Some(Content::Invalid) };
        assert_eq!((verdict(&w, &all(&w, &[]), parts[0]), verdict(&w, &all(&w, &[]), parts[1])), (want, want), "listed {listed}");
    }
}

// spec/validity.md §1.1 (names a part whose commit): the same for grant-class parts a lowering's audit drops: X's
// commit granting on T1 through [A] and on A, its part on T1 listed, keeps both grants; listing
// nothing, both drop.
#[test]
fn a_list_entry_keeps_every_grant_class_part_of_its_commit() {
    for listed in [false, true] {
        let mut w = World::new(&[(H, A), (A, T1)]);
        w.grant(H, 1, &[], A, X, Admin, &[]);
        let on_t1 = w.push(X, 2, &[A], T1, Kind::set(K, Write));
        let on_a = w.push(X, 2, &[], A, Kind::set(B, Write));
        w.group(&[on_t1, on_a]);
        w.grant(H, 4, &[], A, X, Gone, &[on_t1][..usize::from(listed)]);
        agree_all(&w, &[]);
    }
}
