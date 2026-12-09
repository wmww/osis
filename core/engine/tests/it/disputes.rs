//! Admin disputes end to end (spec/validity.md §5.1 Trust set; notes/disputes.md
//! step 4): the backdating attack, default sides, switching, the
//! trust store across a restart. Over `LocalPeer`: commits delivered by hand, so who holds what
//! first is the test's.

use crate::flows::{grant_of, people, reopen, send_carried, spread, thing_of};
use osis_base::{CommitId, Role, Tid};
use osis_engine::flows::Lowering;
use osis_engine::local_peer::LocalPeer;
use osis_engine::Event;
use osis_schema::core_types as ct;
use std::collections::BTreeSet;

/// Takes the walk's side in every admin dispute `p` detected, as a user choosing it would (the
/// order harness's nodes, `order::deliver_with`); how many disputes `p` holds. A node's default
/// side is the one it received first, so two arrival orders of one held set may rightly differ
/// until the sides agree; under the walk's side everywhere (an empty trust set) every order
/// must judge alike (spec/validity.md §5.1 Trust set).
pub(crate) fn walk_sides(p: &mut osis_engine::local_peer::Peer) -> usize {
    let (ds, _) = p.engine.disputes(usize::MAX);
    for d in ds.iter().filter(|d| d.side.is_some_and(|s| s.trust)) {
        p.engine.choose(d.commit, d.op, d.holder, false).unwrap();
    }
    ds.len()
}

/// Every dispute `p` lists, none left out (`order::forgetting_alike`).
pub(crate) fn listed(p: &osis_engine::local_peer::Peer) -> Vec<osis_engine::sides::DisputeInfo> {
    p.engine.disputes(usize::MAX).0
}

/// Admins `a` (peer 0) and `b` (peer 1) of thing `t` (mint admin `c`, peer 2) remove each
/// other, neither having seen the other's removal: `b` removes `a` at a later time (`w`), `a`
/// removes `b` stamped earlier (`r`: backdated, or a clock behind). Peer 2 and any
/// peers after it hold neither yet.
pub(crate) struct Fight {
    pub(crate) lp: LocalPeer,
    pub(crate) a: Tid,
    pub(crate) b: Tid,
    pub(crate) t: Tid,
    pub(crate) w: Vec<CommitId>,
    pub(crate) r: Vec<CommitId>,
}

/// Built once per `n` (`LocalPeer::cached`).
pub(crate) fn fight(n: usize) -> Fight {
    let (lp, (a, b, t, w, r)) = LocalPeer::cached(&format!("disputes::fight/{n}"), || {
        let f = fight_built(n);
        (f.lp, (f.a, f.b, f.t, f.w, f.r))
    });
    Fight { lp, a, b, t, w, r }
}

fn fight_built(n: usize) -> Fight {
    let (mut lp, ps) = people(n);
    let (a, b, c) = (ps[0], ps[1], ps[2]);
    let t = crate::flows::actor_of(&mut lp, 2, c);
    lp.peers[2].engine.grant(&t, &a, &grant_of(Role::Admin)).unwrap();
    lp.peers[2].engine.grant(&t, &b, &grant_of(Role::Admin)).unwrap();
    // the other peers read t: content of a thing outside a node closure waits (spec/commits.md §4)
    for p in &ps[3..] {
        lp.peers[2].engine.grant(&t, p, &grant_of(Role::Read)).unwrap();
    }
    spread(&mut lp);
    lp.advance(1000);
    // b's clock runs ahead; a has not seen b's removal when it writes its own
    lp.peers[1].clock.advance(5000);
    let before = ids(&lp, 1);
    lp.peers[1].engine.lower(&t, &Lowering { holder: a, new: None, retain: None }).unwrap();
    let w = new_ids(&lp, 1, &before);
    let before = ids(&lp, 0);
    lp.peers[0].engine.lower(&t, &Lowering { holder: b, new: None, retain: None }).unwrap();
    let r = new_ids(&lp, 0, &before);
    Fight { lp, a, b, t, w, r }
}

fn ids(lp: &LocalPeer, i: usize) -> BTreeSet<CommitId> {
    lp.peers[i].engine.commit_ids().into_iter().collect()
}

fn new_ids(lp: &LocalPeer, i: usize, before: &BTreeSet<CommitId>) -> Vec<CommitId> {
    lp.peers[i].engine.commit_ids().into_iter().filter(|c| !before.contains(c)).collect()
}

/// Which of `a` and `b` peer `i` reads as admin of `t`.
pub(crate) fn admins(f: &Fight, i: usize) -> (bool, bool) {
    let r = f.lp.peers[i].engine.roster(&f.t);
    (r.contains_key(&f.a), r.contains_key(&f.b))
}

/// The one open dispute at peer `i`: b's removal of a, voided by a's earlier-stamped one.
fn the_dispute(f: &Fight, i: usize) -> osis_engine::sides::DisputeInfo {
    let (ds, left) = f.lp.peers[i].engine.disputes(64);
    assert_eq!((ds.len(), left), (1, 0), "{ds:?}");
    let d = ds[0].clone();
    assert_eq!((d.holder, d.author, d.target), (f.a.into(), f.lp.peers[1].engine.tid(), f.t));
    d
}

fn detected(lp: &LocalPeer, i: usize) -> Vec<(Tid, Tid, bool)> {
    lp.peers[i].drain_events().into_iter().filter_map(|e| if let Event::DisputeDetected { holder, author, trust, .. } = e { Some((holder.thing().unwrap(), author, trust)) } else { None }).collect()
}

// spec/validity.md §5.1 Trust set; notes/disputes.md, Detection and sides (first received): a
// node that held the honest removal first keeps its side when the backdated one arrives (the
// removal it applied stops applying: the dispute is detected, the side taken by default and
// told); one that got the backdated removal first stays with it, warned the same way, with no
// side recorded (No order).
#[test]
fn backdated_removal_loses_where_the_honest_one_was_first() {
    let mut f = fight(4);
    let (w, r) = (f.w.clone(), f.r.clone());
    // peer 2: b's removal first, then a's backdated one
    send_carried(&mut f.lp, 1, 2, &w);
    assert_eq!(admins(&f, 2), (false, true));
    f.lp.peers[2].drain_events();
    send_carried(&mut f.lp, 0, 2, &r);
    assert_eq!(admins(&f, 2), (false, true), "the side it had stays");
    assert_eq!(detected(&f.lp, 2), vec![(f.a, f.lp.peers[1].engine.tid(), true)]);
    let d = the_dispute(&f, 2);
    assert_eq!(d.side.map(|s| (s.trust, s.chosen)), Some((true, false)));
    // peer 3: the backdated one first
    send_carried(&mut f.lp, 0, 3, &r);
    assert_eq!(admins(&f, 3), (true, false));
    f.lp.peers[3].drain_events();
    send_carried(&mut f.lp, 1, 3, &w);
    assert_eq!(admins(&f, 3), (true, false), "first received: the backdated side, warned");
    assert_eq!(detected(&f.lp, 3), vec![(f.a, f.lp.peers[1].engine.tid(), false)]);
    let d = the_dispute(&f, 3);
    assert_eq!(d.side, None, "the seed held before the removal: no order, no side");
    // each party sides with itself
    send_carried(&mut f.lp, 0, 1, &r);
    send_carried(&mut f.lp, 1, 0, &w);
    assert_eq!((admins(&f, 0), admins(&f, 1)), ((true, false), (false, true)));
    assert_eq!(the_dispute(&f, 0).side, None);
    assert_eq!(the_dispute(&f, 1).side.map(|s| s.trust), Some(true));
}

// notes/disputes.md, Detection and sides (choices): the default side is durable: after a restart the
// node reads as before, and the dispute is listed with the side it took. A chosen side replaces
// the default, switching back and forth reads each side as a node that always stood there, and a
// choice survives a restart as the default does. A node on neither side of a fight reads the
// things the fight cannot reach alike whichever side it takes, and switching does not touch them.
#[test]
fn choose_switches_sides_and_persists() {
    let mut f = fight(3);
    let (w, r) = (f.w.clone(), f.r.clone());
    let c = f.lp.peers[2].engine.tid();
    let other = thing_of(&mut f.lp, 2, c);
    f.lp.peers[2].engine.grant(&other, &f.a, &grant_of(Role::Write)).unwrap();
    send_carried(&mut f.lp, 1, 2, &w);
    send_carried(&mut f.lp, 0, 2, &r);
    assert_eq!(admins(&f, 2), (false, true));
    reopen(&mut f.lp, 2).unwrap();
    assert_eq!(admins(&f, 2), (false, true));
    assert_eq!(the_dispute(&f, 2).side.map(|s| (s.trust, s.chosen)), Some((true, false)));
    assert!(detected(&f.lp, 2).is_empty(), "an open detects nothing anew");
    let d = the_dispute(&f, 2);
    let on_other = |f: &Fight| f.lp.peers[2].engine.roster(&other).get(&f.a).map(|e| e.role);
    assert_eq!(on_other(&f), Some(Role::Write));
    let e = &mut f.lp.peers[2].engine;
    e.choose(d.commit, d.op, d.holder, false).unwrap();
    assert_eq!(admins(&f, 2), (true, false), "a's side: its removal of b counts");
    assert_eq!(on_other(&f), Some(Role::Write));
    assert_eq!(the_dispute(&f, 2).side.map(|s| (s.trust, s.chosen)), Some((false, true)));
    let e = &mut f.lp.peers[2].engine;
    e.choose(d.commit, d.op, d.holder, true).unwrap();
    assert_eq!(admins(&f, 2), (false, true));
    let e = &mut f.lp.peers[2].engine;
    e.choose(d.commit, d.op, d.holder, false).unwrap();
    assert_eq!(admins(&f, 2), (true, false));
    reopen(&mut f.lp, 2).unwrap();
    assert_eq!(admins(&f, 2), (true, false), "the choice is durable");
    assert_eq!(the_dispute(&f, 2).side.map(|s| (s.trust, s.chosen)), Some((false, true)));
    // an unknown removal cannot be chosen
    assert!(matches!(f.lp.peers[2].engine.choose(d.commit, 7, d.holder, true), Err(osis_engine::Error::UnknownCommit(_))));
}

// spec/validity.md §5.2 Sides, spec/history.md §10 Invalid: a side chosen late, after content its
// default dropped as invalid, reads as a node that always stood there once the dropped write
// comes again. `a` writes, ordered between the two removals; peer 2, on b's side by default, drops the write, then takes a's side; peer 3 stood there
// from the start.
#[test]
fn late_choice_brings_back_what_the_default_dropped() {
    let mut f = fight(4);
    let (w, r) = (f.w.clone(), f.r.clone());
    let mut m = osis_engine::Mutation::new();
    m.set(f.t, &crate::common::REG, &crate::common::s("a's")).unwrap();
    let x = f.lp.peers[0].commit(m).unwrap().unwrap();
    let reg = |f: &mut Fight, i: usize| f.lp.peers[i].engine.get(&f.t, &crate::common::ak("t:reg.0")).unwrap();
    for (i, first, then) in [(2, &w, &r), (3, &r, &w)] {
        send_carried(&mut f.lp, if i == 2 { 1 } else { 0 }, i, first);
        send_carried(&mut f.lp, if i == 2 { 0 } else { 1 }, i, then);
        send_carried(&mut f.lp, 0, i, &[x]);
    }
    assert_eq!(reg(&mut f, 3), Some(crate::common::s("a's")));
    assert_ne!(reg(&mut f, 2), reg(&mut f, 3), "b's side: a's write dropped as invalid");
    let d = the_dispute(&f, 2);
    f.lp.peers[2].engine.choose(d.commit, d.op, d.holder, false).unwrap();
    assert_eq!(admins(&f, 2), (true, false));
    assert!(f.lp.peers[2].engine.commit_parts_missing().iter().any(|(c, m)| *c == x && !m.is_empty()), "valid again: missing");
    send_carried(&mut f.lp, 0, 2, &[x]);
    assert_eq!(reg(&mut f, 2), reg(&mut f, 3));
}

// spec/validity.md §5.2 Sides (a node keeps only what it judges valid on its own side): of the
// other side a node keeps the contested write alone, so it lists the dispute and offers the
// choice; switching fetches the newly valid side like anything newly valid. Peer 3 holds a's
// removal first (the walk's side): b's removal of a, the dispute, gives there though it does not
// apply, and b's grant written after it gives nothing. Peer 2 holds b's removal first and trusts
// it: a's removal, its seed, gives nothing there. Peer 3 forgets b's grant as no entry keeps it
// (past its bringer's budget), then takes b's side: the roles on t move, so what was refused there
// is pulled again (`Engine::role_moves`), and b's grant, arriving again, applies.
// Fails where a node keeps the other side's writes beyond the contested one (a dropped seed
// giving), drops the contested write, or switching moves no role on t.
#[test]
fn of_the_other_side_only_the_contested_write_is_kept_and_switching_fetches_the_rest() {
    let mut f = fight(4);
    let (w, r) = (f.w.clone(), f.r.clone());
    let k = f.lp.peers[3].engine.tid();
    let before = ids(&f.lp, 1);
    f.lp.peers[1].engine.grant(&f.t, &k, &grant_of(Role::Write)).unwrap();
    let g = new_ids(&f.lp, 1, &before);
    send_carried(&mut f.lp, 1, 2, &w);
    send_carried(&mut f.lp, 0, 2, &r);
    send_carried(&mut f.lp, 0, 3, &r);
    send_carried(&mut f.lp, 1, 3, &w);
    send_carried(&mut f.lp, 1, 3, &g);
    let d = the_dispute(&f, 3);
    assert!(f.lp.peers[3].engine.gives(&d.commit), "the contested write gives on the walk's side");
    assert!(g.iter().all(|c| !f.lp.peers[3].engine.gives(c)), "b's later grant gives nothing there");
    let removal: Vec<CommitId> = r.iter().copied().filter(|c| f.lp.peers[2].engine.header(c).is_some_and(|h| h.kind.is_role())).collect();
    assert!(removal.iter().all(|c| !f.lp.peers[2].engine.gives(c)), "a's removal, a seed of the trusted one, gives nothing at peer 2");
    for c in &g {
        assert!(f.lp.peers[3].engine.release_entry(c).unwrap(), "forgotten as no entry keeps it");
        assert!(f.lp.peers[3].engine.header(c).is_none(), "whole");
    }
    let role = |f: &Fight| f.lp.peers[3].engine.roster(&f.t).get(&k).map(|e| e.role);
    assert_eq!(role(&f), Some(Role::Read), "its read alone");
    let t = osis_engine::sync::Unit::thing(f.t);
    let before = f.lp.peers[3].engine.role_moves(&t).unwrap();
    f.lp.peers[3].engine.choose(d.commit, d.op, d.holder, true).unwrap();
    assert_eq!(admins(&f, 3), (false, true), "b's side");
    assert_ne!(f.lp.peers[3].engine.role_moves(&t).unwrap(), before, "what was refused on t is pulled again");
    send_carried(&mut f.lp, 1, 3, &g);
    assert_eq!(role(&f), Some(Role::Write), "b's grant applies on b's side");
}

// spec/validity.md §5.4 Exclusion (notes/forks-principle.md, Properties 3 and 5): a node takes in
// nothing naming a lowering its reading defeats. Admins a (peer 0) and b (peer 1) of t remove
// each other (`fight`'s shape); t holds read on y, whose admins Bob (peer 2) and Carol (peer 3)
// hold their roles directly, so both are admins on both sides. Bob holds b's removal first (b's
// side) and rotates y knowing it: his keyset carries b's removal. Carol holds a's first (a's
// side): there b's removal is defeated, so Bob's epoch waits, and so does his write under it,
// though Bob is valid on both sides. Carol's own rotation of y then carries only what she takes
// in, so a, sealed into it, never holds what Bob wrote under knowing b had removed a. Carol
// choosing b's side takes both in. Fails with the defeated set left empty: Carol establishes
// Bob's epoch, her rotation's history hands it on, and a opens it.
#[test]
fn a_side_takes_in_nothing_naming_the_lowering_it_defeats() {
    let (mut lp, ps) = people(4);
    let (a, b, bob, carol) = (ps[0], ps[1], ps[2], ps[3]);
    let t = crate::flows::actor_of(&mut lp, 2, bob);
    lp.peers[2].engine.grant(&t, &a, &grant_of(Role::Admin)).unwrap();
    lp.peers[2].engine.grant(&t, &b, &grant_of(Role::Admin)).unwrap();
    let y = thing_of(&mut lp, 2, bob);
    lp.peers[2].engine.grant(&y, &carol, &grant_of(Role::Admin)).unwrap();
    lp.peers[2].engine.grant(&y, &t, &grant_of(Role::Read)).unwrap();
    spread(&mut lp);
    lp.advance(1000);
    lp.peers[1].clock.advance(5000);
    let before = ids(&lp, 1);
    lp.peers[1].engine.lower(&t, &Lowering { holder: a, new: None, retain: None }).unwrap();
    let w = new_ids(&lp, 1, &before);
    let before = ids(&lp, 0);
    lp.peers[0].engine.lower(&t, &Lowering { holder: b, new: None, retain: None }).unwrap();
    let r = new_ids(&lp, 0, &before);
    // Bob: b's removal first; Carol: a's first
    send_carried(&mut lp, 1, 2, &w);
    send_carried(&mut lp, 0, 2, &r);
    send_carried(&mut lp, 0, 3, &r);
    send_carried(&mut lp, 1, 3, &w);
    let admin_of_t = |lp: &LocalPeer, i: usize| lp.peers[i].engine.roster(&t).contains_key(&a);
    assert!(!admin_of_t(&lp, 2) && admin_of_t(&lp, 3), "Bob on b's side, Carol on a's");
    // Bob writes y: he first rotates it for the departure below t he knows
    let before = ids(&lp, 2);
    let mut m = osis_engine::Mutation::new();
    m.set(y, &crate::common::REG, &crate::common::s("Bob's")).unwrap();
    lp.peers[2].commit(m).unwrap().unwrap();
    let bobs = new_ids(&lp, 2, &before);
    let e = crate::flows::newest_read(&lp, 2, y).unwrap();
    send_carried(&mut lp, 2, 3, &bobs);
    let at = |lp: &LocalPeer, i: usize| lp.peers[i].engine.epochs(&y).and_then(|v| v.read.get(&e).cloned()).unwrap_or_default();
    // Carol rotates y on a's side; a takes it in
    let rot = lp.peers[3].engine.rotate_leaving_out(&y, &[Role::Read], &[]).unwrap().unwrap();
    for c in bobs.iter().chain([&rot]) {
        send_carried(&mut lp, 3, 0, &[*c]);
    }
    assert!(at(&lp, 0).secret.is_none(), "a never holds the secret of Bob's epoch");
    assert!(at(&lp, 3).waiting && at(&lp, 3).established.is_none(), "Bob's epoch waits at Carol");
    let reg = |lp: &mut LocalPeer, i: usize| lp.peers[i].engine.get(&y, &crate::common::ak("t:reg.0")).unwrap();
    assert_ne!(reg(&mut lp, 3), Some(crate::common::s("Bob's")), "Bob's write waits with it");
    // Carol takes b's side: Bob's epoch and write are taken in
    let d = lp.peers[3].engine.disputes(64).0.into_iter().find(|d| d.holder == a.into()).unwrap();
    lp.peers[3].engine.choose(d.commit, d.op, d.holder, true).unwrap();
    assert!(at(&lp, 3).established.is_some(), "taken in on b's side");
    assert_eq!(reg(&mut lp, 3), Some(crate::common::s("Bob's")));
}

// spec/validity.md §4 What gives, spec/permissions.md §2.1: what a node keeps is closed under what its
// kept grant writes are read through, and a removal waits for its entry's creation. At peer 3, on
// a's side, b's grant g to k gives nothing, but k's self-removal resets the entry g created, so it
// applies only while g is held. g gives with it and is not forgotten: forgetting it would leave k
// removed live and back at a reopen. Fails where `gives` judges g alone.
#[test]
fn a_creation_a_kept_removal_waits_for_is_kept() {
    let mut f = fight(5);
    let (w, r) = (f.w.clone(), f.r.clone());
    let k = f.lp.peers[4].engine.tid();
    let before = ids(&f.lp, 1);
    f.lp.peers[1].engine.grant(&f.t, &k, &grant_of(Role::Write)).unwrap();
    let g = new_ids(&f.lp, 1, &before);
    send_carried(&mut f.lp, 1, 4, &w);
    send_carried(&mut f.lp, 1, 4, &g);
    let before = ids(&f.lp, 4);
    f.lp.peers[4].engine.lower(&f.t, &Lowering { holder: k, new: None, retain: None }).unwrap();
    let sr = new_ids(&f.lp, 4, &before);
    send_carried(&mut f.lp, 0, 3, &r);
    send_carried(&mut f.lp, 1, 3, &w);
    send_carried(&mut f.lp, 1, 3, &g);
    send_carried(&mut f.lp, 4, 3, &sr);
    let e = &mut f.lp.peers[3].engine;
    assert!(!e.roster(&f.t).contains_key(&k), "k's self-removal applies");
    assert!(g.iter().all(|c| e.gives(c)), "g gives by the removal read through it");
    for c in &g {
        e.release_entry(c).unwrap();
    }
    e.reload().unwrap();
    assert!(!f.lp.peers[3].engine.roster(&f.t).contains_key(&k), "k stays removed across a reopen");
}

// The same, neither giving: at peer 3 b's grant g to k and b's removal of k after it (resetting
// g's entry) are both of the other side. Forgetting g leaves the removal read as at a node that
// never held g: waiting for g's entry, as a reopen reads it. Fails where the commits reading
// through what goes are not read again.
#[test]
fn forgetting_a_creation_rereads_what_waits_for_it() {
    let mut f = fight(5);
    let (w, r) = (f.w.clone(), f.r.clone());
    let k = f.lp.peers[4].engine.tid();
    let before = ids(&f.lp, 1);
    f.lp.peers[1].engine.grant(&f.t, &k, &grant_of(Role::Write)).unwrap();
    let g = new_ids(&f.lp, 1, &before);
    let before = ids(&f.lp, 1);
    f.lp.peers[1].engine.lower(&f.t, &Lowering { holder: k, new: None, retain: None }).unwrap();
    let removal = new_ids(&f.lp, 1, &before);
    send_carried(&mut f.lp, 0, 3, &r);
    send_carried(&mut f.lp, 1, 3, &w);
    send_carried(&mut f.lp, 1, 3, &g);
    send_carried(&mut f.lp, 1, 3, &removal);
    let e = &mut f.lp.peers[3].engine;
    assert!(g.iter().chain(&removal).all(|c| !e.gives(c)), "both of the other side");
    for c in &g {
        assert!(e.release_entry(c).unwrap(), "g forgotten");
    }
    e.check_index();
}

// spec/validity.md §4 What gives, spec/sync-store.md §5 Peer budget: a role commit refused past
// its bringer's budget is pulled again once a role on its things moves. At peer 3, a's lowering L
// of b drops b's grant g to k, and g is forgotten; then the mint admin's removal of a, stamped
// before L, voids L: t's role moves stamp moves, and g, brought again, applies. Fails where the
// move owes nothing (g stays out for good).
#[test]
fn a_grant_refused_is_pulled_again_once_its_lowering_is_void() {
    refused_then_void(false);
}

// spec/permissions.md §1.7 Effective role: as above, with L and the removal on P and g on t,
// minted with admin P: b's standing on t is its role on P, so L voided on P makes g give on t.
// Fails where only the thing a role moved on owes a pull, not the things below it.
#[test]
fn a_grant_refused_below_its_lowering_is_pulled_again_once_that_is_void() {
    refused_then_void(true);
}

// spec/validity.md §4 What gives: what some pass of the walk applies gives. On P, a
// removes z (W); b, not having W, removes a (X, dropping W); d, not having X, removes b (Y,
// dropping X). At peer 2, X applies in no settled walk but its drop of W stands: it gives, and is
// kept. Fails where only the settled walk's writes give: X is forgotten, W applies and z loses P.
#[test]
fn a_dropped_lowering_whose_drops_stand_gives() {
    let (mut lp, ps) = people(5);
    let (a, b, d, z) = (ps[0], ps[1], ps[3], ps[4]);
    let p = crate::flows::actor_of(&mut lp, 2, ps[2]);
    for x in [a, b, d] {
        lp.peers[2].engine.grant(&p, &x, &grant_of(Role::Admin)).unwrap();
    }
    lp.peers[2].engine.grant(&p, &z, &grant_of(Role::Read)).unwrap();
    spread(&mut lp);
    let mut made = Vec::new();
    for (w, holder) in [(0, z), (1, a), (3, b)] {
        lp.advance(1000);
        let before = ids(&lp, w);
        lp.peers[w].engine.lower(&p, &Lowering { holder, new: None, retain: None }).unwrap();
        made.push((w, new_ids(&lp, w, &before)));
    }
    for (w, cs) in &made {
        send_carried(&mut lp, *w, 2, cs);
    }
    let x = made[1].1[0];
    let e = &mut lp.peers[2].engine;
    assert!(e.roster(&p).contains_key(&z) && !e.roster(&p).contains_key(&b));
    assert!(e.gives(&x), "the dropped lowering whose drop stands gives");
    assert!(!e.release_entry(&x).unwrap());
    assert!(e.roster(&p).contains_key(&z));
}

// spec/validity.md §4 What gives, notes/principles.md (Fast by construction): forgetting a role
// commit giving nothing moves no role, so it owes no pull. b, lowered by L at peer 3, raises and
// lowers k eight times there; each is forgotten in turn and P's role moves stamp stays. Fails
// where forgetting one owes the others again (n² fetches for a flood of n).
#[test]
fn forgetting_moves_no_role() {
    let (mut lp, ps) = people(4);
    let (a, b, c, k) = (ps[0], ps[1], ps[2], ps[3]);
    let p = crate::flows::actor_of(&mut lp, 2, c);
    lp.peers[2].engine.grant(&p, &a, &grant_of(Role::Admin)).unwrap();
    lp.peers[2].engine.grant(&p, &b, &grant_of(Role::Admin)).unwrap();
    lp.peers[2].engine.grant(&p, &k, &grant_of(Role::Read)).unwrap();
    spread(&mut lp);
    lp.advance(1000);
    let before = ids(&lp, 0);
    lp.peers[0].engine.lower(&p, &Lowering { holder: b, new: None, retain: None }).unwrap();
    let l = new_ids(&lp, 0, &before);
    send_carried(&mut lp, 0, 3, &l);
    let mut gs = Vec::new();
    for i in 0..8 {
        lp.advance(10);
        let before = ids(&lp, 1);
        let e = &mut lp.peers[1].engine;
        match i % 2 {
            0 => e.grant(&p, &k, &grant_of(Role::Write)).unwrap(),
            _ => e.lower(&p, &Lowering { holder: k, new: Some(grant_of(Role::Read)), retain: None }).unwrap(),
        };
        gs.extend(new_ids(&lp, 1, &before));
    }
    send_carried(&mut lp, 1, 3, &gs);
    let unit = osis_engine::sync::Unit::thing(p);
    let stamp = lp.peers[3].engine.role_moves(&unit).unwrap();
    for x in &gs {
        assert!(lp.peers[3].engine.release_entry(x).unwrap(), "forgotten");
    }
    assert_eq!(lp.peers[3].engine.role_moves(&unit).unwrap(), stamp, "forgetting moved no role");
}

/// The worlds above: L and the removal on `p` (an actor of c's), g on `t`, minted with admin `p`
/// when `below`, else `p` itself.
fn refused_then_void(below: bool) {
    let (mut lp, ps) = people(4);
    let (a, b, c, k) = (ps[0], ps[1], ps[2], ps[3]);
    let p = crate::flows::actor_of(&mut lp, 2, c);
    lp.peers[2].engine.grant(&p, &a, &grant_of(Role::Admin)).unwrap();
    lp.peers[2].engine.grant(&p, &b, &grant_of(Role::Admin)).unwrap();
    let t = if below { thing_of(&mut lp, 2, p) } else { p };
    lp.peers[2].engine.grant(&t, &k, &grant_of(Role::Read)).unwrap();
    spread(&mut lp);
    lp.advance(1000);
    // c removes a first; a lowers b later, not having seen it; b grants k later still
    let before = ids(&lp, 2);
    lp.peers[2].engine.lower(&p, &Lowering { holder: a, new: None, retain: None }).unwrap();
    let removal = new_ids(&lp, 2, &before);
    lp.advance(1000);
    let before = ids(&lp, 0);
    lp.peers[0].engine.lower(&p, &Lowering { holder: b, new: None, retain: None }).unwrap();
    let l = new_ids(&lp, 0, &before);
    lp.advance(1000);
    let before = ids(&lp, 1);
    lp.peers[1].engine.grant(&t, &k, &grant_of(Role::Write)).unwrap();
    let g = new_ids(&lp, 1, &before);
    send_carried(&mut lp, 0, 3, &l);
    send_carried(&mut lp, 1, 3, &g);
    let role = |lp: &LocalPeer| lp.peers[3].engine.roster(&t).get(&k).map(|e| e.role);
    assert_eq!(role(&lp), Some(Role::Read), "g gives nothing under L");
    for x in &g {
        assert!(lp.peers[3].engine.release_entry(x).unwrap(), "g forgotten");
    }
    let unit = osis_engine::sync::Unit::thing(t);
    let stamp = lp.peers[3].engine.role_moves(&unit).unwrap();
    send_carried(&mut lp, 2, 3, &removal);
    assert_ne!(lp.peers[3].engine.role_moves(&unit).unwrap(), stamp, "L void: what was refused on t is owed again");
    send_carried(&mut lp, 1, 3, &g);
    assert_eq!(role(&lp), Some(Role::Write), "g applies");
}

// spec/validity.md §5.1 Trust set: admins a,
// b and c of P (c's actor) and of t below it grant and lower one another and a holder k on P and
// t, on skewed clocks, now and then hearing one another; readers 3 and 4 take every commit, each
// in its own random order, and take the walk's side in every dispute (default sides follow
// arrival order). Both read the same rosters and hold alike what gives. Fails where arrival order
// decides a reading or what is kept.
#[test]
#[ignore = "property"]
fn orders_read_alike_plain() {
    let seeds: Vec<u64> = (0..16).collect();
    let idle = osis_base::testenv::run_seeds("disputes::orders_read_alike_plain", &seeds, false, |s| orders_replay(s, "orders_read_alike_large"), |s| orders_history(s, false));
    osis_base::testenv::reach_floor("seeds with a role commit giving nothing", idle.into_iter().map(|n| usize::from(n > 0)), 1, 4);
}

/// Seeds: OSIS_ORDERS_START, OSIS_ORDERS_SEEDS (default 0..400, a tenth at small size).
#[test]
#[ignore = "property"]
fn orders_read_alike_large() {
    let range = osis_base::testenv::Seeds::from_env("OSIS_ORDERS_START", "OSIS_ORDERS_SEEDS", osis_base::testenv::large(0..400));
    let idle = range.run("disputes::orders_read_alike_large", |s| orders_replay(s, "orders_read_alike_large"), |s| orders_history(s, false));
    osis_base::testenv::reach_floor("seeds with a role commit giving nothing", idle.into_iter().map(|n| usize::from(n > 0)), 1, 4);
}

// spec/validity.md §4 What gives, spec/sync-store.md §5 Peer budget: `orders_read_alike_plain`'s
// worlds, reader 3 standing for a node whose bringers' budgets refuse every role commit giving
// nothing: it forgets each at once, and takes one again from its author once the role moves
// stamp of a thing it is on moves (`Engine::role_moves`, as sync pulls a marked source again).
// Fails where a forgotten commit that would give is owed nothing when what decides it moves, or
// where forgetting one moves a reading.
#[test]
#[ignore = "property"]
fn refused_role_commits_come_back_plain() {
    let seeds: Vec<u64> = (0..16).collect();
    let given = osis_base::testenv::run_seeds("disputes::refused_role_commits_come_back_plain", &seeds, false, |s| orders_replay(s, "refused_role_commits_come_back_large"), |s| orders_history(s, true));
    osis_base::testenv::reach_floor("seeds where a commit pulled again gives in the end", given.into_iter().map(|n| usize::from(n > 0)), 1, 8);
}

/// Seeds: OSIS_ORDERS_START, OSIS_ORDERS_SEEDS (default 0..400, a tenth at small size).
#[test]
#[ignore = "property"]
fn refused_role_commits_come_back_large() {
    let range = osis_base::testenv::Seeds::from_env("OSIS_ORDERS_START", "OSIS_ORDERS_SEEDS", osis_base::testenv::large(0..400));
    let given = range.run("disputes::refused_role_commits_come_back_large", |s| orders_replay(s, "refused_role_commits_come_back_large"), |s| orders_history(s, true));
    osis_base::testenv::reach_floor("seeds where a commit pulled again gives in the end", given.into_iter().map(|n| usize::from(n > 0)), 1, 8);
}

fn orders_replay(s: u64, test: &str) -> String {
    format!("OSIS_ORDERS_START={s} OSIS_ORDERS_SEEDS=1 cargo test -p osis-engine --test it -- --ignored --exact disputes::{test}")
}

/// The world of `orders_read_alike_plain`, built once: peers 0-2 (a, b, c) admins of P and so
/// of t; readers 3 and 4 and holder k (5's account) read both.
fn orders_world() -> (LocalPeer, Vec<Tid>, Tid, Tid) {
    let (lp, (ps, p, t)) = LocalPeer::cached("disputes::orders_world", || {
        let (mut lp, ps) = people(6);
        let p = crate::flows::actor_of(&mut lp, 2, ps[2]);
        for x in [0, 1] {
            lp.peers[2].engine.grant(&p, &ps[x], &grant_of(Role::Admin)).unwrap();
        }
        let t = thing_of(&mut lp, 2, p);
        for x in [3, 4, 5] {
            for on in [p, t] {
                lp.peers[2].engine.grant(&on, &ps[x], &grant_of(Role::Read)).unwrap();
            }
        }
        spread(&mut lp);
        lp.advance(1000);
        (lp, (ps, p, t))
    });
    (lp, ps, p, t)
}

/// One seed of `orders_read_alike_plain` (`forget`: of `refused_role_commits_come_back_plain`):
/// how many commits reader 3 took again give in the end (without `forget`: how many give nothing
/// at reader 4).
fn orders_history(seed: u64, forget: bool) -> usize {
    let (mut lp, ps, p, t) = orders_world();
    let mut pick = osis_base::testenv::picker(seed);
    // (author, commit) in the order made
    let mut made: Vec<(usize, CommitId)> = Vec::new();
    for _ in 0..14 {
        let w = pick(3);
        lp.peers[w].clock.advance(1 + pick(3000) as u64);
        let on = [p, t][pick(2)];
        let holder = ps[[0, 1, 2, 5][pick(4)]];
        let before = ids(&lp, w);
        let e = &mut lp.peers[w].engine;
        // refused where the writer holds no right to it as it knows
        let _ = match pick(3) {
            0 => e.grant(&on, &holder, &grant_of([Role::Admin, Role::Write, Role::Read][pick(3)])),
            1 => e.lower(&on, &Lowering { holder, new: Some(grant_of(Role::Read)), retain: None }),
            _ => e.lower(&on, &Lowering { holder, new: None, retain: None }),
        };
        made.extend(new_ids(&lp, w, &before).into_iter().map(|c| (w, c)));
        // now and then a writer hears what another made
        if pick(2) == 0 {
            let (from, to) = (pick(3), pick(3));
            let theirs: Vec<CommitId> = made.iter().filter(|(a, _)| *a == from).map(|x| x.1).collect();
            if from != to {
                send_carried(&mut lp, from, to, &theirs);
            }
        }
    }
    let author: std::collections::BTreeMap<CommitId, usize> = made.iter().map(|(a, c)| (*c, *a)).collect();
    let mut shuffled = || {
        let mut o = made.clone();
        for i in (1..o.len()).rev() {
            o.swap(i, pick(i + 1));
        }
        o
    };
    let (third, fourth) = (shuffled(), shuffled());
    for (a, c) in &fourth {
        send_carried(&mut lp, *a, 4, &[*c]);
    }
    // forgotten at reader 3: the role moves stamps of its things when it went
    let mut out: Forgotten = Default::default();
    let mut again = BTreeSet::new();
    for (a, c) in &third {
        send_carried(&mut lp, *a, 3, &[*c]);
        if forget {
            forget_and_pull(&mut lp, seed, &author, &mut out, &mut again);
        }
    }
    // default sides follow arrival order (`walk_sides`): both take the walk's
    walk_sides(&mut lp.peers[4]);
    for round in 0.. {
        assert!(round < 50, "seed {seed}: taking the walk's sides never settles");
        if !lp.peers[3].engine.disputes(usize::MAX).0.iter().any(|d| d.side.is_some_and(|s| s.trust)) {
            break;
        }
        walk_sides(&mut lp.peers[3]);
        if forget {
            forget_and_pull(&mut lp, seed, &author, &mut out, &mut again);
        }
    }
    if forget {
        forget_and_pull(&mut lp, seed, &author, &mut out, &mut again);
    }
    for (name, on) in [("P", p), ("t", t)] {
        assert_eq!(lp.peers[3].engine.roster(&on), lp.peers[4].engine.roster(&on), "seed {seed}: readers 3 and 4 read {name}'s roster unlike");
    }
    // what gives at the reader keeping all, the one forgetting holds as it does
    let held = |lp: &LocalPeer, i: usize, c: &CommitId| lp.peers[i].engine.core.ix.commits.get(c).map(|m| (0..m.parts()).map(|ai| m.holds(ai)).collect::<Vec<_>>());
    for c in author.keys() {
        if lp.peers[4].engine.gives(c) {
            assert_eq!(held(&lp, 3, c), held(&lp, 4, c), "seed {seed}: {c:?} gives at reader 4; reader 3 holds other parts of it");
        }
    }
    match forget {
        true => again.iter().filter(|c| lp.peers[4].engine.gives(c)).count(),
        false => author.keys().filter(|c| lp.peers[4].engine.header(c).is_some_and(|h| h.kind.is_role()) && !lp.peers[4].engine.gives(c)).count(),
    }
}

/// Per commit reader 3 forgot, the role moves stamp of each thing it is on when it went.
type Forgotten = std::collections::BTreeMap<CommitId, Vec<(osis_engine::sync::Unit, u64)>>;

/// Reader 3 forgets each held role commit giving nothing (all its bringers' budgets full) and
/// takes again from its author each forgotten one a thing of which saw a role move since, until
/// neither does anything; `again` gathers those taken again.
fn forget_and_pull(lp: &mut LocalPeer, seed: u64, author: &std::collections::BTreeMap<CommitId, usize>, out: &mut Forgotten, again: &mut BTreeSet<CommitId>) {
    for round in 0.. {
        assert!(round < 50, "seed {seed}: forgetting and pulling again never settle");
        let e = &mut lp.peers[3].engine;
        // a pending commit's entry is its carrier, kept while it pends (spec/commits.md §4)
        for c in author.keys() {
            let Some(h) = e.header(c) else { continue };
            if e.pends(c) {
                continue;
            }
            let units: BTreeSet<osis_engine::sync::Unit> = h.aspects.iter().map(|x| osis_engine::sync::Unit::thing(x.tid)).collect();
            let stamps: Vec<(osis_engine::sync::Unit, u64)> = units.into_iter().map(|u| (u, e.role_moves(&u).unwrap())).collect();
            if e.release_entry(c).unwrap() {
                out.insert(*c, stamps);
            }
        }
        let owed: Vec<CommitId> = out.iter().filter(|(_, us)| us.iter().any(|(u, st)| e.role_moves(u).unwrap() != *st)).map(|x| *x.0).collect();
        if owed.is_empty() {
            return;
        }
        for c in owed {
            out.remove(&c);
            again.insert(c);
            send_carried(lp, author[&c], 3, &[c]);
        }
    }
}

// notes/disputes.md, Detection and sides (first received): a removal waiting for an entry's creation
// (spec/permissions.md §2.1) counts from when it applies. `a` plants a forward-stamped removal of
// `b` waiting at peer 2 on an entry only `a` holds; `b`'s removal of `a` (stamped earlier)
// applies there; `a` then releases the entry: peer 2 keeps `b`.
#[test]
fn planted_removal_counts_from_when_it_applies() {
    let (mut lp, ps) = people(3);
    let (a, b, c) = (ps[0], ps[1], ps[2]);
    let t = crate::flows::actor_of(&mut lp, 2, c);
    lp.peers[2].engine.grant(&t, &a, &grant_of(Role::Admin)).unwrap();
    lp.peers[2].engine.grant(&t, &b, &grant_of(Role::Admin)).unwrap();
    spread(&mut lp);
    lp.advance(1000);
    let before = ids(&lp, 0);
    lp.peers[0].engine.grant(&t, &b, &ct::Grant { may_grant: true, ..grant_of(Role::Admin) }).unwrap();
    let e = new_ids(&lp, 0, &before);
    lp.peers[0].clock.advance(5000);
    let before = ids(&lp, 0);
    lp.peers[0].engine.lower(&t, &Lowering { holder: b, new: None, retain: None }).unwrap();
    let p = new_ids(&lp, 0, &before);
    send_carried(&mut lp, 0, 2, &p);
    let adm = |lp: &LocalPeer| { let r = lp.peers[2].engine.roster(&t); (r.contains_key(&a), r.contains_key(&b)) };
    assert_eq!(adm(&lp), (true, true), "a's planted removal waits");
    lp.advance(1000);
    let before = ids(&lp, 1);
    lp.peers[1].engine.lower(&t, &Lowering { holder: a, new: None, retain: None }).unwrap();
    let w = new_ids(&lp, 1, &before);
    send_carried(&mut lp, 1, 2, &w);
    assert_eq!(adm(&lp), (false, true));
    send_carried(&mut lp, 0, 2, &e);
    assert_eq!(adm(&lp), (false, true), "b's removal was first and is earlier: kept");
}

// spec/validity.md §1.7 (Frontier): nothing but a removal's frontier decides which of the
// removed party's role writes before it survive, whoever received them. H (peer 0) makes `t`
// with X (peer 1) and W (peer 2) its admins; X grants K (peer 3) write, which H and W receive,
// then L (peer 4) write, which W alone receives; H removes X. At W, which held both grants before
// the removal: K's, listed, stands, and L's, unlisted, falls, as at H.
#[test]
fn a_removed_partys_grant_the_removal_does_not_list_falls_where_it_was_held() {
    let (mut lp, ps) = people(5);
    let (h, x, w, k, l) = (ps[0], ps[1], ps[2], ps[3], ps[4]);
    let t = thing_of(&mut lp, 0, h);
    for p in [x, w] {
        lp.peers[0].engine.grant(&t, &p, &grant_of(Role::Admin)).unwrap();
    }
    spread(&mut lp);
    lp.advance(1000);
    lp.peers[1].engine.grant(&t, &k, &grant_of(Role::Write)).unwrap();
    lp.sync(1, 0).unwrap();
    lp.sync(1, 2).unwrap();
    lp.advance(1000);
    lp.peers[1].engine.grant(&t, &l, &grant_of(Role::Write)).unwrap();
    lp.sync(1, 2).unwrap();
    lp.advance(1000);
    let roles = |lp: &LocalPeer, i: usize| [x, k, l].map(|p| lp.peers[i].engine.core.role_now(&p, &t));
    assert_eq!(roles(&lp, 2), [Some(Role::Admin), Some(Role::Write), Some(Role::Write)], "W holds both grants");
    lp.peers[0].engine.lower(&t, &Lowering { holder: x, new: None, retain: None }).unwrap();
    lp.advance(1000);
    lp.sync(0, 2).unwrap();
    assert_eq!(roles(&lp, 2), [None, Some(Role::Write), None], "at W: X removed, K's listed grant stands, L's falls");
    lp.sync(2, 0).unwrap();
    assert_eq!(roles(&lp, 0), roles(&lp, 2), "H, having received L's grant from W, reads alike");
}

// spec/sync-set.md §3 Release, spec/history.md §12 A released thing, §10 Invalid,
// spec/sync-judgement.md §4 Dropped bodies: `a`, past its backdated removal of `b`, mints Y with
// admin `t` (the strong to Y on `t`'s `holds.0` and Y's record in one commit) and writes Y's content.
// Peer 3, given `b`'s removal first, sides with `b`: `a`'s writes are invalid, the pass ends and Y,
// out of the node closure, is released. Taking `a`'s side then makes the minting's part on `t`
// valid again: the node keeps that commit known through the release and fetches it again; Y,
// back in the node closure, is found again, its record follows under its unit and the unit joins,
// so it reads Y as a node that always stood on `a`'s side. Fails where a release forgets whole a
// commit whose other part was dropped while invalid (nothing left to fetch). A record arriving
// again after a release counting as brought: `closure::a_thing_released_in_the_pass_that_brought_it_is_pulled_anew`.
#[test]
fn a_thing_released_while_its_minting_was_invalid_comes_back_whole_with_the_side_taken() {
    use crate::common::{ak, s, REG};
    let mut f = fight(4);
    let (w, r) = (f.w.clone(), f.r.clone());
    let before = ids(&f.lp, 0);
    let (y, _) = f.lp.peers[0].engine.create_with_admin(&f.t).unwrap();
    let mut m = osis_engine::Mutation::new();
    m.set(y, &REG, &s("y")).unwrap();
    f.lp.peers[0].commit(m).unwrap().unwrap();
    let ys = new_ids(&f.lp, 0, &before);
    send_carried(&mut f.lp, 1, 3, &w);
    send_carried(&mut f.lp, 0, 3, &r);
    send_carried(&mut f.lp, 0, 3, &ys);
    let p = &mut f.lp.peers[3];
    let pass_end = |e: &mut osis_engine::Engine| {
        e.role_duties().unwrap();
        let left: BTreeSet<Tid> = e.left_closure();
        e.released(&left).unwrap();
        e.settle_needs().unwrap();
    };
    pass_end(&mut p.engine);
    assert_eq!(p.engine.get(&y, &ak("t:reg.0")).unwrap(), None, "b's side: Y never applied");
    let (ds, _) = p.engine.disputes(usize::MAX);
    let d = ds.iter().find(|d| d.side.is_some_and(|s| s.trust)).expect("b's side taken by default");
    p.engine.choose(d.commit, d.op, d.holder, false).unwrap();
    // the sync exchange: what the node counts missing, then all again
    let missing: Vec<CommitId> = p.engine.commit_parts_missing().into_iter().filter(|(_, m)| !m.is_empty()).map(|(c, _)| c).collect();
    assert!(missing.contains(&ys[0]), "the minting is fetched again: {missing:?}");
    send_carried(&mut f.lp, 0, 3, &missing);
    // the minting's part on `t` brings Y back into the node closure; found again, its record
    // follows, and its unit joins the sync set (pulled from the start)
    assert!(f.lp.synced(3).unwrap().get(&osis_engine::sync::Unit::thing(y)) == Some(&osis_engine::sync::Holding::Read), "Y's record arriving again brings Y's unit back");
    send_carried(&mut f.lp, 0, 3, &ys);
    pass_end(&mut f.lp.peers[3].engine);
    assert_eq!(f.lp.peers[3].engine.get(&y, &ak("t:reg.0")).unwrap(), Some(s("y")));
}

// spec/commits.md §4 Outside the node closure, spec/history.md §12 What a held thing needs, spec/sync-judgement.md
// §4 Dropped bodies: `a`, past its backdated removal of `b`, mints W with admin its own account (a
// record valid on either side) with `t`'s strong to it, then writes W's content apart (D). Peer 3,
// on `b`'s side, holds the minting with its part on `t` dropped while invalid: W is outside its
// node closure with its minting held, so at the pass end D counts as never received, and W,
// needed by nothing, goes whole. Taking `a`'s side, `t`'s strong reaches W again: W, found
// again, enters with its unit, so D comes back.
#[test]
fn content_dropped_as_not_carried_comes_back_with_a_minting_valid_again() {
    use crate::common::{ak, s, REG, TAGS};
    let mut f = fight(4);
    let (w, r, t, a) = (f.w.clone(), f.r.clone(), f.t, f.a);
    let strong = |m: &mut osis_engine::Mutation, y: Tid| {
        m.op(t, &ct::HOLDS, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Add(osis_base::Value::Strong(y)) }).unwrap();
    };
    // Z minted with admin `t`, `a` granted write on it by `t`'s mint admin: a write of `a` on either side
    let before = ids(&f.lp, 2);
    let e2 = &mut f.lp.peers[2].engine;
    let rec = e2.thing_record(t, None);
    let mut m = osis_engine::Mutation::new();
    let z = m.create_actor(rec);
    strong(&mut m, z);
    e2.commit(m).unwrap().unwrap();
    e2.grant(&z, &a, &grant_of(Role::Write)).unwrap();
    let zs = new_ids(&f.lp, 2, &before);
    send_carried(&mut f.lp, 2, 0, &zs);
    let e0 = &mut f.lp.peers[0].engine;
    let rec = e0.thing_record(z, None);
    let mut m = osis_engine::Mutation::new();
    let y = m.create(rec);
    m.set(y, &REG, &s("y")).unwrap();
    strong(&mut m, y);
    let mc = f.lp.peers[0].commit(m).unwrap().unwrap();
    f.lp.peers[0].clock.advance(5);
    let tags = osis_base::Value::Set([s("d")].into_iter().collect());
    let mut m = osis_engine::Mutation::new();
    m.set(y, &TAGS, &tags).unwrap();
    let d = f.lp.peers[0].commit(m).unwrap().unwrap();
    send_carried(&mut f.lp, 2, 3, &zs);
    send_carried(&mut f.lp, 1, 3, &w);
    send_carried(&mut f.lp, 0, 3, &r);
    send_carried(&mut f.lp, 0, 3, &[mc, d]);
    let pass_end = |e: &mut osis_engine::Engine| {
        e.role_duties().unwrap();
        let left: BTreeSet<Tid> = e.left_closure();
        e.released(&left).unwrap();
        e.settle_needs().unwrap();
    };
    let p = &mut f.lp.peers[3];
    pass_end(&mut p.engine);
    assert!(!p.engine.closure_holds(&y) && p.engine.header(&d).is_none() && p.engine.get(&y, &ak("t:reg.0")).unwrap().is_none(), "b's side: W outside, D never received");
    let (ds, _) = p.engine.disputes(usize::MAX);
    let dp = ds.iter().find(|d| d.side.is_some_and(|s| s.trust)).expect("b's side taken by default");
    p.engine.choose(dp.commit, dp.op, dp.holder, false).unwrap();
    // the sync exchange: what the node counts missing, the minting where it holds none of it
    // (its author logs it again), then all again: W found again, its unit joins
    let mut missing: Vec<CommitId> = p.engine.commit_parts_missing().into_iter().filter(|(_, m)| !m.is_empty()).map(|(c, _)| c).collect();
    if p.engine.header(&mc).is_none() {
        missing.push(mc);
    }
    send_carried(&mut f.lp, 0, 3, &missing);
    assert!(f.lp.peers[3].engine.closure_holds(&y), "W entered");
    send_carried(&mut f.lp, 0, 3, &[mc, d]);
    pass_end(&mut f.lp.peers[3].engine);
    let e3 = &mut f.lp.peers[3].engine;
    assert_eq!(e3.get(&y, &ak("t:reg.0")).unwrap(), Some(s("y")), "the minting's content");
    assert_eq!(e3.get(&y, &ak("t:tags.0")).unwrap(), Some(tags), "D");
}

// spec/history.md §10 Invalid, §12 What a held thing needs: a part dropped while invalid and made
// valid again (missing, to fetch) that turns invalid again before it arrives is dropped as
// invalid, as one held throughout: neither held nor missing. `a`, past its backdated removal of
// `b`, mints Y with the strong on `t`'s `holds.0`. Peer 3 takes `a`'s side, then `b`'s again
// before the pass ends; peer 2 is given the same and stays on `b`'s side. Both then release Y
// alike. Fails where the part stays missing: a missing part on a held thing keeps its commit's
// other things needed, so peer 3 would keep Y's record and read its roster.
#[test]
fn a_part_missing_again_that_turns_invalid_drops_as_invalid() {
    let mut f = fight(4);
    let (w, r) = (f.w.clone(), f.r.clone());
    let before = ids(&f.lp, 0);
    let (y, _) = f.lp.peers[0].engine.create_with_admin(&f.t).unwrap();
    let ys = new_ids(&f.lp, 0, &before);
    for i in [2, 3] {
        send_carried(&mut f.lp, 1, i, &w);
        send_carried(&mut f.lp, 0, i, &r);
        send_carried(&mut f.lp, 0, i, &ys);
    }
    let p = &mut f.lp.peers[3];
    let (ds, _) = p.engine.disputes(usize::MAX);
    let d = ds.iter().find(|d| d.side.is_some_and(|s| s.trust)).expect("b's side taken by default").clone();
    p.engine.choose(d.commit, d.op, d.holder, false).unwrap();
    // the minting's part on t (its part on Y, under Y's unit, never came: Y was never wanted)
    let on_t = p.engine.header(&ys[0]).unwrap().aspects.iter().position(|x| x.tid == f.t).unwrap();
    assert!(p.engine.commit_parts_missing().get(&ys[0]).is_some_and(|m| m.contains(&on_t)), "a's side: the minting's part on t is fetched again");
    p.engine.choose(d.commit, d.op, d.holder, true).unwrap();
    assert!(p.engine.commit_parts_missing().get(&ys[0]).is_none_or(|m| !m.contains(&on_t)), "b's side again: nothing to fetch");
    for i in [2, 3] {
        let e = &mut f.lp.peers[i].engine;
        e.role_duties().unwrap();
        let left: BTreeSet<Tid> = e.left_closure();
        e.released(&left).unwrap();
        e.settle_needs().unwrap();
    }
    assert_eq!(f.lp.peers[3].engine.roster(&y), f.lp.peers[2].engine.roster(&y));
}

// spec/history.md §10 Invalid: a part never received that a
// node judges invalid is dropped as invalid with no body, not fetched; valid again (the other side
// taken) it counts as never received, is fetched and applies. `a`, past its backdated removal of
// `b`, writes two aspects of `t` in one commit; peer 3, on `b`'s side, receives one part only;
// peer 2 receives that part between the removals, pending (its keys are placed by a's removal),
// and ends alike.
#[test]
fn a_part_never_received_dropped_as_invalid_is_fetched_once_valid() {
    use crate::common::{ak, s, REG, TAGS};
    let mut f = fight(4);
    let (w, r, t) = (f.w.clone(), f.r.clone(), f.t);
    let mut m = osis_engine::Mutation::new();
    m.set(t, &REG, &s("x")).unwrap();
    m.set(t, &TAGS, &osis_base::Value::Set([s("a")].into_iter().collect())).unwrap();
    let id = f.lp.peers[0].commit(m).unwrap().unwrap();
    send_carried(&mut f.lp, 1, 3, &w);
    send_carried(&mut f.lp, 0, 3, &r);
    let h = f.lp.peers[0].engine.header(&id).unwrap();
    let tags = h.aspects.iter().position(|a| a.ak.as_str() == "t:tags.0").unwrap();
    let reg = h.aspects.iter().position(|a| a.ak.as_str() == "t:reg.0").unwrap();
    let pk = f.lp.peers[0].engine.package_of_parts(&id, &BTreeSet::from([tags])).unwrap().unwrap();
    f.lp.deliver(3, &pk).unwrap();
    send_carried(&mut f.lp, 1, 2, &w);
    f.lp.deliver(2, &pk).unwrap();
    send_carried(&mut f.lp, 0, 2, &r);
    assert_eq!(f.lp.peers[2].engine.commit_parts_missing().get(&id), f.lp.peers[3].engine.commit_parts_missing().get(&id), "either order");
    let p = &mut f.lp.peers[3];
    assert_ne!(p.engine.get(&t, &ak("t:reg.0")).unwrap(), Some(s("x")));
    assert!(p.engine.commit_parts_missing().get(&id).is_some_and(|m| !m.contains(&reg)), "b's side: the part never received is not fetched");
    let (ds, _) = p.engine.disputes(usize::MAX);
    let d = ds.iter().find(|d| d.side.is_some_and(|s| s.trust)).expect("b's side taken by default").clone();
    p.engine.choose(d.commit, d.op, d.holder, false).unwrap();
    assert!(p.engine.commit_parts_missing().get(&id).is_some_and(|m| m.contains(&reg)), "a's side: it is fetched");
    send_carried(&mut f.lp, 0, 3, &[id]);
    assert_eq!(f.lp.peers[3].engine.get(&t, &ak("t:reg.0")).unwrap(), Some(s("x")));
}
