//! Admin disputes end to end (spec/permissions.md §5.4; notes/disputes.md
//! step 4): the backdating attack, default sides, switching, the
//! trust store across a restart. Over `LocalPeer`: commits delivered by hand, so who holds what
//! first is the test's.

use crate::flows::{grant_of, newest_read, people, reopen, send_carried, spread, thing_of};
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
/// must judge alike (spec/permissions.md §5.1).
pub(crate) fn walk_sides(p: &mut osis_engine::local_peer::Peer) -> usize {
    let (ds, _) = p.engine.disputes(usize::MAX);
    for d in ds.iter().filter(|d| d.side.is_some_and(|s| s.with)) {
        p.engine.choose(d.commit, d.op, d.holder, false).unwrap();
    }
    ds.len()
}

/// Every dispute `p` lists, none left out (`order::let_go_alike`).
pub(crate) fn listed(p: &osis_engine::local_peer::Peer) -> Vec<osis_engine::sides::DisputeInfo> {
    p.engine.disputes(usize::MAX).0
}

/// Admins `a` (peer 0) and `b` (peer 1) of thing `t` (mint admin `c`, peer 2) remove each
/// other, neither having seen the other's removal: `b` removes `a` at a later time (`w`), `a`
/// removes `b` stamped earlier (`r`: the thief backdating, or a clock behind). Peer 2 and any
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
    lp.peers[i].drain_events().into_iter().filter_map(|e| if let Event::DisputeDetected { holder, author, with, .. } = e { Some((holder.thing().unwrap(), author, with)) } else { None }).collect()
}

// spec/permissions.md §5.4; notes/disputes.md, Detection and sides (first received): a
// node that held the honest removal first keeps its side when the backdated one arrives (the
// removal it applied stops applying: the dispute is detected, the side taken by default and
// told); one that got the backdated removal first stays with it, warned the same way, siding
// against the honest one (Otherwise against).
#[test]
fn backdated_removal_loses_where_the_honest_one_was_first_spec_permissions_5_1() {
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
    assert_eq!(d.side.map(|s| (s.with, s.chosen)), Some((true, false)));
    // peer 3: the backdated one first
    send_carried(&mut f.lp, 0, 3, &r);
    assert_eq!(admins(&f, 3), (true, false));
    f.lp.peers[3].drain_events();
    send_carried(&mut f.lp, 1, 3, &w);
    assert_eq!(admins(&f, 3), (true, false), "first received: the thief's side, warned");
    assert_eq!(detected(&f.lp, 3), vec![(f.a, f.lp.peers[1].engine.tid(), false)]);
    let d = the_dispute(&f, 3);
    assert_eq!(d.side.map(|s| (s.with, s.chosen)), Some((false, false)), "the seed held before the removal: against");
    // each party sides with itself
    send_carried(&mut f.lp, 0, 1, &r);
    send_carried(&mut f.lp, 1, 0, &w);
    assert_eq!((admins(&f, 0), admins(&f, 1)), ((true, false), (false, true)));
    assert_eq!(the_dispute(&f, 0).side.map(|s| s.with), Some(false));
    assert_eq!(the_dispute(&f, 1).side.map(|s| s.with), Some(true));
}

// notes/disputes.md, Detection and sides (choices): the default side is durable: after a restart the
// node reads as before, and the dispute is listed with the side it took. A chosen side replaces
// the default, switching back and forth reads each side as a node that always stood there, and a
// choice survives a restart as the default does. A node on neither side of a fight reads the
// things the fight cannot reach alike whichever side it takes, and switching does not touch them.
#[test]
fn choose_switches_sides_and_persists_spec_permissions_5_1() {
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
    assert_eq!(the_dispute(&f, 2).side.map(|s| (s.with, s.chosen)), Some((true, false)));
    assert!(detected(&f.lp, 2).is_empty(), "an open detects nothing anew");
    let d = the_dispute(&f, 2);
    let on_other = |f: &Fight| f.lp.peers[2].engine.roster(&other).get(&f.a).map(|e| e.role);
    assert_eq!(on_other(&f), Some(Role::Write));
    let e = &mut f.lp.peers[2].engine;
    e.choose(d.commit, d.op, d.holder, false).unwrap();
    assert_eq!(admins(&f, 2), (true, false), "a's side: its removal of b counts");
    assert_eq!(on_other(&f), Some(Role::Write));
    assert_eq!(the_dispute(&f, 2).side.map(|s| (s.with, s.chosen)), Some((false, true)));
    let e = &mut f.lp.peers[2].engine;
    e.choose(d.commit, d.op, d.holder, true).unwrap();
    assert_eq!(admins(&f, 2), (false, true));
    let e = &mut f.lp.peers[2].engine;
    e.choose(d.commit, d.op, d.holder, false).unwrap();
    assert_eq!(admins(&f, 2), (true, false));
    reopen(&mut f.lp, 2).unwrap();
    assert_eq!(admins(&f, 2), (true, false), "the choice is durable");
    assert_eq!(the_dispute(&f, 2).side.map(|s| (s.with, s.chosen)), Some((false, true)));
    // an unknown removal cannot be chosen
    assert!(matches!(f.lp.peers[2].engine.choose(d.commit, 7, d.holder, true), Err(osis_engine::Error::UnknownCommit(_))));
}

// spec/permissions.md §5.1, spec/commits.md §5 Invalid: a side chosen late, after content its
// default dropped as invalid, reads as a node that always stood there once the dropped write
// comes again. `a` writes, ordered between the two removals; peer 2, on b's side by default, drops the write, then takes a's side; peer 3 stood there
// from the start.
#[test]
fn late_choice_brings_back_what_the_default_dropped_spec_permissions_5_1() {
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

// spec/permissions.md §5.4 What a node keeps: of what does not exist a node keeps each sided R,
// as evidence outside what it holds, so it lists the dispute and offers the choice; switching
// takes R in again and fetches the newly existing side like anything newly valid. Peer 3 holds
// a's removal first (the walk's side): b's removal of a, the dispute, does not exist there and
// gives nothing; let go, it stays listed. b's grant written after it gives nothing. Peer 2 holds
// b's removal first and sides with it: a's removal gives nothing there. Peer 3 lets b's grant go
// as no entry keeps it, then takes b's side: R is taken in again, its units are pulled anew, and
// b's grant, arriving again, applies, across a reopen. Fails where a node keeps the other side's
// writes beyond R (a dropped seed giving), loses R once let go, or switching fetches nothing.
#[test]
fn of_the_other_side_only_r_is_kept_as_evidence_and_switching_fetches_the_rest_spec_permissions_5_4() {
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
    assert!(!f.lp.peers[3].engine.gives(&d.commit), "R does not exist at peer 3");
    assert!(f.lp.peers[3].engine.release_entry(&d.commit).unwrap(), "R let go");
    reopen(&mut f.lp, 3).unwrap();
    assert_eq!(the_dispute(&f, 3), d, "R kept as evidence: still listed");
    assert!(g.iter().all(|c| !f.lp.peers[3].engine.gives(c)), "b's later grant gives nothing there");
    let removal: Vec<CommitId> = r.iter().copied().filter(|c| f.lp.peers[2].engine.header(c).is_some_and(|h| h.kind.is_role())).collect();
    assert!(removal.iter().all(|c| !f.lp.peers[2].engine.gives(c)), "a's removal, a seed of the trusted one, gives nothing at peer 2");
    for c in &g {
        assert!(f.lp.peers[3].engine.release_entry(c).unwrap(), "let go as no entry keeps it");
    }
    let role = |f: &Fight| f.lp.peers[3].engine.roster(&f.t).get(&k).map(|e| e.role);
    assert_eq!(role(&f), Some(Role::Read), "its read alone");
    f.lp.peers[3].engine.take_wakes();
    f.lp.peers[3].engine.choose(d.commit, d.op, d.holder, true).unwrap();
    assert_eq!(admins(&f, 3), (false, true), "b's side");
    let s = f.t;
    assert!(f.lp.peers[3].engine.take_wakes().pulled_anew.contains(&osis_engine::sync::Unit::thing(s)), "the other side is fetched anew");
    send_carried(&mut f.lp, 1, 3, &g);
    assert_eq!(role(&f), Some(Role::Write), "b's grant applies on b's side");
    reopen(&mut f.lp, 3).unwrap();
    assert_eq!((admins(&f, 3), role(&f)), ((false, true), Some(Role::Write)), "across a reopen");
}

// spec/permissions.md §5.4 Filter (the closure): what names a filtered commit does not exist.
// Peer 2 (c, t's mint admin) holds a's removal first and sides with it; peer 3 holds b's first
// and sides with b's, so a's removal is filtered there, and with it the epoch its rotation writes.
// c then grants d read, boxing d at a's epoch: at peer 3 the grant names a filtered keyset, so it
// does not exist: d holds nothing there, and a's epoch reaches peer 3 by no path. Fails where the
// closure reads no names (the grant of a party on both sides counts on the side it was not made on).
#[test]
fn a_grant_naming_the_other_sides_epoch_does_not_exist_spec_permissions_5_4() {
    let mut f = fight(5);
    let (w, r) = (f.w.clone(), f.r.clone());
    let d = f.lp.peers[4].engine.tid();
    send_carried(&mut f.lp, 0, 2, &r);
    send_carried(&mut f.lp, 1, 2, &w);
    send_carried(&mut f.lp, 1, 3, &w);
    send_carried(&mut f.lp, 0, 3, &r);
    assert_eq!((admins(&f, 2), admins(&f, 3)), ((true, false), (false, true)), "each on its first side");
    let xa = newest_read(&f.lp, 0, f.t).unwrap();
    assert!(f.lp.peers[2].engine.epochs(&f.t).unwrap().read.secret(&xa).is_some(), "c holds a's epoch");
    // d already reads t (`fight`): a write grant, boxed at c's current epochs
    let before = ids(&f.lp, 2);
    f.lp.peers[2].engine.grant(&f.t, &d, &grant_of(Role::Write)).unwrap();
    let g = new_ids(&f.lp, 2, &before);
    send_carried(&mut f.lp, 2, 3, &g);
    let role = |f: &Fight, i: usize| f.lp.peers[i].engine.roster(&f.t).get(&d).map(|e| e.role);
    assert_eq!(role(&f, 2), Some(Role::Write), "the grant applies on its side");
    assert_eq!(role(&f, 3), Some(Role::Read), "c's grant does not exist on b's side");
    assert!(f.lp.peers[3].engine.epochs(&f.t).is_none_or(|e| e.read.secret(&xa).is_none()), "a's epoch does not reach peer 3");
}

// spec/permissions.md §5.4 Filter (a filtered commit counts while its side stands, held or not):
// at peer 3, on b's side, a's removal is filtered, and a's write under its epoch; both are let go
// as no entry keeps them (a write that does not exist gives nothing held). c's grant
// to d, boxed at the epoch that removal's rotation wrote, arrives after: it still does not exist,
// across a reopen. Fails where a filtered commit no longer held filters nothing.
#[test]
fn a_filtered_commit_let_go_still_filters_what_names_it_spec_permissions_5_4() {
    let mut f = fight(5);
    let (w, r) = (f.w.clone(), f.r.clone());
    let d = f.lp.peers[4].engine.tid();
    send_carried(&mut f.lp, 0, 2, &r);
    send_carried(&mut f.lp, 1, 2, &w);
    send_carried(&mut f.lp, 1, 3, &w);
    send_carried(&mut f.lp, 0, 3, &r);
    // a's write under its removal's epoch does not exist at peer 3: let go like its removal
    let x = crate::common::put(&mut f.lp, 0, f.t, &crate::common::REG, &crate::common::s("a's"));
    send_carried(&mut f.lp, 0, 3, &[x]);
    let removal: Vec<CommitId> = r.iter().copied().filter(|c| f.lp.peers[3].engine.header(c).is_some_and(|h| h.kind.is_role())).collect();
    for c in removal.iter().chain([&x]) {
        assert!(f.lp.peers[3].engine.release_entry(c).unwrap(), "let go at peer 3: {c:?}");
    }
    assert_eq!(admins(&f, 3), (false, true), "b's side");
    let before = ids(&f.lp, 2);
    f.lp.peers[2].engine.grant(&f.t, &d, &grant_of(Role::Write)).unwrap();
    let g = new_ids(&f.lp, 2, &before);
    send_carried(&mut f.lp, 2, 3, &g);
    let role = |f: &Fight| f.lp.peers[3].engine.roster(&f.t).get(&d).map(|e| e.role);
    assert_eq!(role(&f), Some(Role::Read), "c's grant names a's gone epoch");
    f.lp.peers[3].engine.reload().unwrap();
    assert_eq!(role(&f), Some(Role::Read), "across a reopen");
}

// spec/permissions.md §5.4 Filter: the closure starts from a contested part only where the walk
// it was found in applies it. a removes b (r, rotating t); d holds r and writes under its epoch;
// c, t's mint admin, never held r and removes a, its frontier not naming r, so c's removal drops
// r as any removal drops the removed party's unlisted acts. No fight: at d c's removal is no
// dispute, and d's write still reads. Fails where a contested lowering the walk drops anyway
// takes what names it with it (siding with c would then change the reading: a dispute, sided
// against c as it came after r).
#[test]
fn a_removal_dropping_an_earlier_lowering_of_its_party_is_no_dispute_spec_permissions_5_4() {
    let (mut lp, ps) = people(4);
    let (a, b, c, d) = (ps[0], ps[1], ps[2], ps[3]);
    let t = crate::flows::actor_of(&mut lp, 2, c);
    lp.peers[2].engine.grant(&t, &a, &grant_of(Role::Admin)).unwrap();
    lp.peers[2].engine.grant(&t, &b, &grant_of(Role::Write)).unwrap();
    lp.peers[2].engine.grant(&t, &d, &grant_of(Role::Write)).unwrap();
    spread(&mut lp);
    lp.advance(1000);
    let before = ids(&lp, 0);
    lp.peers[0].engine.lower(&t, &Lowering { holder: b, new: None, retain: None }).unwrap();
    let r = new_ids(&lp, 0, &before);
    send_carried(&mut lp, 0, 3, &r);
    let xa = newest_read(&lp, 0, t).unwrap();
    assert_eq!(newest_read(&lp, 3, t), Some(xa), "d holds a's epoch");
    crate::common::put(&mut lp, 3, t, &crate::common::REG, &crate::common::s("d's"));
    lp.advance(1000);
    let before = ids(&lp, 2);
    lp.peers[2].engine.lower(&t, &Lowering { holder: a, new: None, retain: None }).unwrap();
    let rc = new_ids(&lp, 2, &before);
    send_carried(&mut lp, 2, 3, &rc);
    assert!(!lp.peers[3].engine.roster(&t).contains_key(&a), "c's removal applies at d");
    assert!(listed(&lp.peers[3]).is_empty(), "no dispute");
    assert_eq!(lp.peers[3].engine.get(&t, &crate::common::ak("t:reg.0")).unwrap(), Some(crate::common::s("d's")), "d's write reads");
}

// spec/permissions.md §5.4 Filter (the closure, to a fixpoint, from R sided against): at peer 3,
// on a's side, b's removal of a is filtered; b's grant g to k, boxed at the epochs that removal's
// rotation writes, does not exist; nor does k's self-removal on b's side, written under them.
// k reads as before both, across a reopen. Fails where the closure reads no names.
#[test]
fn the_other_sides_writes_after_its_removal_do_not_exist_spec_permissions_5_4() {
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
    assert_eq!(admins(&f, 3), (true, false), "a's side");
    let role = |f: &Fight| f.lp.peers[3].engine.roster(&f.t).get(&k).map(|e| e.role);
    assert_eq!(role(&f), Some(Role::Read), "neither b's grant nor k's self-removal exists");
    f.lp.peers[3].engine.reload().unwrap();
    assert_eq!(role(&f), Some(Role::Read), "across a reopen");
}

// spec/permissions.md §5.4 Filter, spec/wire.md §4 field 7: a write epoch derived from the mint
// admin's names the random epoch it derives from. D's mint admin is t; k writes on D. At peer 4
// on b's side, k removes itself from D under D's epoch derived from b's epoch of t; at peer 3, on
// a's side, b's removal of a is filtered, and with it k's self-removal. Fails where the write
// epoch names D's derived epoch alone (no rotation writes it).
#[test]
fn a_write_under_an_epoch_derived_from_the_other_sides_does_not_exist_spec_permissions_5_4() {
    let mut f = fight(5);
    let (w, r) = (f.w.clone(), f.r.clone());
    let k = f.lp.peers[4].engine.tid();
    let before = ids(&f.lp, 2);
    let d = thing_of(&mut f.lp, 2, f.t);
    f.lp.peers[2].engine.grant(&d, &k, &grant_of(Role::Write)).unwrap();
    let made = new_ids(&f.lp, 2, &before);
    for i in [3, 4] {
        send_carried(&mut f.lp, 2, i, &made);
    }
    send_carried(&mut f.lp, 1, 4, &w);
    let before = ids(&f.lp, 4);
    f.lp.peers[4].engine.lower(&d, &Lowering { holder: k, new: None, retain: None }).unwrap();
    let sr = new_ids(&f.lp, 4, &before);
    send_carried(&mut f.lp, 0, 3, &r);
    send_carried(&mut f.lp, 1, 3, &w);
    send_carried(&mut f.lp, 4, 3, &sr);
    assert_eq!(admins(&f, 3), (true, false), "a's side");
    let role = |f: &Fight, i: usize| f.lp.peers[i].engine.roster(&d).get(&k).map(|e| e.role);
    assert_eq!(role(&f, 4), None, "k's self-removal applies on its side");
    assert_eq!(role(&f, 3), Some(Role::Write), "k's self-removal does not exist on a's side");
}

// The same, neither giving: at peer 3 b's grant g to k and b's removal of k after it (resetting
// g's entry) are both of the other side. Letting g go leaves the removal read as at a node that
// never held g: waiting for g's entry, as a reopen reads it. Fails where the commits reading
// through what goes are not read again.
#[test]
fn letting_go_a_creation_rereads_what_waits_for_it_spec_permissions_5_1() {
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
        assert!(e.release_entry(c).unwrap(), "g let go");
    }
    e.check_index();
}

// notes/disputes.md, Detection and sides (first received): a removal waiting for an entry's creation
// (spec/permissions.md §2) counts from when it applies. `a` plants a forward-stamped removal of
// `b` waiting at peer 2 on an entry only `a` holds; `b`'s removal of `a` (stamped earlier)
// applies there; `a` then releases the entry: peer 2 keeps `b`.
#[test]
fn planted_removal_counts_from_when_it_applies_spec_permissions_5_1() {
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

// spec/permissions.md §5.1 (Frontier): nothing but a removal's frontier decides which of the
// removed party's role writes before it survive, whoever received them. H (peer 0) makes `t`
// with X (peer 1) and W (peer 2) its admins; X grants K (peer 3) write, which H and W receive,
// then L (peer 4) write, which W alone receives; H removes X. At W, which held both grants before
// the removal: K's, listed, stands, and L's, unlisted, falls, as at H.
#[test]
fn a_removed_partys_grant_the_removal_does_not_list_falls_where_it_was_held_spec_perm_5_1() {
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

// spec/sync-set.md §3 Release, spec/commits.md §5 A released thing and Invalid,
// spec/sync-judgement.md §3 Dropped bodies: `a`, past its backdated removal of `b`, mints Y with
// admin `t` (the strong to Y on `t`'s `holds.0` and Y's record in one commit) and writes Y's content.
// Peer 3, given `b`'s removal first, sides with `b`: `a`'s writes are invalid, the pass ends and Y,
// out of the node closure, is released. Taking `a`'s side then makes the minting's part on `t`
// valid again: the node keeps that commit known through the release and fetches it again, and,
// Y's record arriving again, pulls anew what it forgot of Y, so it reads Y as a node that always
// stood on `a`'s side. Fails where a release forgets whole a commit whose other part was dropped
// while invalid (nothing left to fetch), or where a record arriving again counts as new (a strong
// reaching a thing whose record its transaction brought pulls nothing anew).
#[test]
fn a_thing_released_while_its_minting_was_invalid_comes_back_whole_with_the_side_taken_spec_sync_set_3() {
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
    let d = ds.iter().find(|d| d.side.is_some_and(|s| s.with)).expect("b's side taken by default");
    p.engine.choose(d.commit, d.op, d.holder, false).unwrap();
    // the sync exchange: what the node counts missing, then all again where it pulls anew
    p.pulled_anew.clear();
    let missing: Vec<CommitId> = p.engine.commit_parts_missing().into_iter().filter(|(_, m)| !m.is_empty()).map(|(c, _)| c).collect();
    assert!(missing.contains(&ys[0]), "the minting is fetched again: {missing:?}");
    send_carried(&mut f.lp, 0, 3, &missing);
    assert!(!f.lp.peers[3].pulled_anew.is_empty(), "Y's record arriving again pulls Y anew");
    send_carried(&mut f.lp, 0, 3, &ys);
    pass_end(&mut f.lp.peers[3].engine);
    assert_eq!(f.lp.peers[3].engine.get(&y, &ak("t:reg.0")).unwrap(), Some(s("y")));
}

// spec/commits.md §4 Outside the node closure, §5 What a held thing needs, spec/sync-judgement.md
// §3 Dropped bodies: `a`, past its backdated removal of `b`, mints W with admin its own account (a
// record valid on either side) with `t`'s strong to it, then writes W's content apart (D). Peer 3,
// on `b`'s side, holds the minting with its part on `t` dropped while invalid: W is outside its
// node closure with its minting held, so at the pass end D counts as never received, and W,
// needed by nothing, goes whole. Taking `a`'s side, `t`'s strong reaches W again: W is pulled
// anew, so D comes back. Fails where W's going forgets the minting whole (it then arrives as a
// commit held nothing of, W's record counted learned with the strong, and nothing pulls D again)
// or where W's record in the minting's late part counts as learned.
#[test]
fn content_dropped_as_not_carried_comes_back_with_a_minting_valid_again_spec_sync_judgement_3() {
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
    let dp = ds.iter().find(|d| d.side.is_some_and(|s| s.with)).expect("b's side taken by default");
    p.engine.choose(dp.commit, dp.op, dp.holder, false).unwrap();
    // the sync exchange: what the node counts missing, the minting where it holds none of it
    // (its signer logs it again), then all again where it pulls anew
    p.pulled_anew.clear();
    let mut missing: Vec<CommitId> = p.engine.commit_parts_missing().into_iter().filter(|(_, m)| !m.is_empty()).map(|(c, _)| c).collect();
    if p.engine.header(&mc).is_none() {
        missing.push(mc);
    }
    send_carried(&mut f.lp, 0, 3, &missing);
    if !f.lp.peers[3].pulled_anew.is_empty() {
        send_carried(&mut f.lp, 0, 3, &[mc, d]);
    }
    assert!(f.lp.peers[3].engine.closure_holds(&y), "W entered");
    pass_end(&mut f.lp.peers[3].engine);
    let e3 = &mut f.lp.peers[3].engine;
    assert_eq!(e3.get(&y, &ak("t:reg.0")).unwrap(), Some(s("y")), "the minting's content");
    assert_eq!(e3.get(&y, &ak("t:tags.0")).unwrap(), Some(tags), "D");
}

// spec/commits.md §5 Invalid, What a held thing needs: a part dropped while invalid and made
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
    let d = ds.iter().find(|d| d.side.is_some_and(|s| s.with)).expect("b's side taken by default").clone();
    p.engine.choose(d.commit, d.op, d.holder, false).unwrap();
    assert!(p.engine.commit_parts_missing().get(&ys[0]).is_some_and(|m| !m.is_empty()), "a's side: the minting's part on t is fetched again");
    p.engine.choose(d.commit, d.op, d.holder, true).unwrap();
    assert!(p.engine.commit_parts_missing().get(&ys[0]).is_none_or(|m| m.is_empty()), "b's side again: nothing to fetch");
    for i in [2, 3] {
        let e = &mut f.lp.peers[i].engine;
        e.role_duties().unwrap();
        let left: BTreeSet<Tid> = e.left_closure();
        e.released(&left).unwrap();
        e.settle_needs().unwrap();
    }
    assert_eq!(f.lp.peers[3].engine.roster(&y), f.lp.peers[2].engine.roster(&y));
}

// spec/commits.md §5 Invalid, spec/permissions.md §6 Invalid deltas: a part never received that a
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
    let d = ds.iter().find(|d| d.side.is_some_and(|s| s.with)).expect("b's side taken by default").clone();
    p.engine.choose(d.commit, d.op, d.holder, false).unwrap();
    assert!(p.engine.commit_parts_missing().get(&id).is_some_and(|m| m.contains(&reg)), "a's side: it is fetched");
    send_carried(&mut f.lp, 0, 3, &[id]);
    assert_eq!(f.lp.peers[3].engine.get(&t, &ak("t:reg.0")).unwrap(), Some(s("x")));
}
