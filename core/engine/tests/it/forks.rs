//! Forks end to end (spec/validity.md §5.1 Trust set; notes/forks.md
//! step 4): the backdating attack, default sides, switching, the
//! trust store across a restart. Over `LocalPeer`: commits delivered by hand, so who holds what
//! first is the test's.

use crate::flows::{grant_of, people, reopen, send_carried, spread, thing_of};
use osis_base::{CommitId, Role, Tid};
use osis_engine::flows::Lowering;
use osis_engine::local_peer::LocalPeer;
use osis_schema::core_types as ct;
use std::collections::BTreeSet;

/// Takes the walk's side in every fork `p` detected where it trusts the author or has no side
/// (pending), as a user choosing it would (the order harness's nodes, `order::deliver_with`);
/// how many forks `p` holds. A node's default side is the one it received first, so two arrival orders of one held set may rightly differ
/// until the sides agree; under the walk's side everywhere (an empty trust set) every order
/// must judge alike (spec/validity.md §5.1 Trust set).
pub(crate) fn walk_sides(p: &mut osis_engine::local_peer::Peer) -> usize {
    let (ds, _) = p.engine.forks(usize::MAX);
    for d in ds.iter().filter(|d| d.side.is_none_or(|s| s.trust)) {
        p.engine.choose(d.commit, d.op, d.holder, false).unwrap();
    }
    ds.len()
}

/// Admins `a` (peer 0) and `b` (peer 1) of thing `t` (mint admin `c`, peer 2) remove each
/// other, neither having seen the other's removal: `b` removes `a` at a later time (`w`), `a`
/// removes `b` stamped earlier (`r`: backdated, or a clock behind). Peer 2 and any
/// peers after it hold neither yet.
pub(crate) struct Fork {
    pub(crate) lp: LocalPeer,
    pub(crate) a: Tid,
    pub(crate) b: Tid,
    pub(crate) t: Tid,
    pub(crate) w: Vec<CommitId>,
    pub(crate) r: Vec<CommitId>,
}

/// Built once per `n` (`LocalPeer::cached`).
pub(crate) fn fork(n: usize) -> Fork {
    let (lp, (a, b, t, w, r)) = LocalPeer::cached(&format!("forks::fork/{n}"), || {
        let f = fork_built(n);
        (f.lp, (f.a, f.b, f.t, f.w, f.r))
    });
    Fork { lp, a, b, t, w, r }
}

fn fork_built(n: usize) -> Fork {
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
    Fork { lp, a, b, t, w, r }
}

fn ids(lp: &LocalPeer, i: usize) -> BTreeSet<CommitId> {
    lp.peers[i].engine.commit_ids().into_iter().collect()
}

fn new_ids(lp: &LocalPeer, i: usize, before: &BTreeSet<CommitId>) -> Vec<CommitId> {
    lp.peers[i].engine.commit_ids().into_iter().filter(|c| !before.contains(c)).collect()
}

/// Which of `a` and `b` peer `i` reads as admin of `t`.
pub(crate) fn admins(f: &Fork, i: usize) -> (bool, bool) {
    let r = f.lp.peers[i].engine.roster(&f.t);
    (r.contains_key(&f.a), r.contains_key(&f.b))
}

/// The one open fork at peer `i`: b's removal of a, voided by a's earlier-stamped one.
fn the_fork(f: &Fork, i: usize) -> osis_engine::sides::ForkInfo {
    let (ds, left) = f.lp.peers[i].engine.forks(64);
    assert_eq!((ds.len(), left), (1, 0), "{ds:?}");
    let d = ds[0].clone();
    assert_eq!((d.holder, d.author, d.target), (f.a.into(), f.lp.peers[1].engine.tid(), f.t));
    d
}

fn detected(lp: &LocalPeer, i: usize) -> Vec<(Tid, Tid, bool)> {
    use osis_schema::core_types::{ForkSide, NotificationKind};
    lp.peers[i].engine.noted().into_iter().filter_map(|(n, _)| if let NotificationKind::Fork(x) = n.kind { Some((x.holder.thing().unwrap(), x.author.0, x.side == Some(ForkSide::Author))) } else { None }).collect()
}

// spec/validity.md §5.1 Trust set; notes/forks.md, Detection and sides (first received): a
// node that held the honest removal first keeps its side when the backdated one arrives (the
// removal it applied stops applying: the fork is detected, the side taken by default and
// told); one that got the backdated removal first stays with it, warned the same way, with no
// side recorded (No order).
#[test]
fn backdated_removal_loses_where_the_honest_one_was_first() {
    let mut f = fork(4);
    let (w, r) = (f.w.clone(), f.r.clone());
    // peer 2: b's removal first, then a's backdated one
    send_carried(&mut f.lp, 1, 2, &w);
    assert_eq!(admins(&f, 2), (false, true));
    f.lp.peers[2].drain_events();
    send_carried(&mut f.lp, 0, 2, &r);
    assert_eq!(admins(&f, 2), (false, true), "the side it had stays");
    assert_eq!(detected(&f.lp, 2), vec![(f.a, f.lp.peers[1].engine.tid(), true)]);
    let d = the_fork(&f, 2);
    assert_eq!(d.side.map(|s| (s.trust, s.chosen)), Some((true, false)));
    // peer 3: the backdated one first
    send_carried(&mut f.lp, 0, 3, &r);
    assert_eq!(admins(&f, 3), (true, false));
    f.lp.peers[3].drain_events();
    send_carried(&mut f.lp, 1, 3, &w);
    assert_eq!(admins(&f, 3), (true, false), "first received: the backdated side, warned");
    assert_eq!(detected(&f.lp, 3), vec![(f.a, f.lp.peers[1].engine.tid(), false)]);
    let d = the_fork(&f, 3);
    assert_eq!(d.side, None, "the seed held before the removal: no order, no side");
    assert!(f.lp.peers[3].engine.core.fork_pending(&f.t), "so pending");
    // each party sides with itself
    send_carried(&mut f.lp, 0, 1, &r);
    send_carried(&mut f.lp, 1, 0, &w);
    assert_eq!((admins(&f, 0), admins(&f, 1)), ((true, false), (false, true)));
    assert_eq!(the_fork(&f, 0).side.map(|s| s.trust), Some(false), "a: b's removal cannot stand beside its own");
    assert_eq!(the_fork(&f, 1).side.map(|s| s.trust), Some(true));
}

// spec/validity.md §5.2 No order, no side: what one delivery brings is first held after the same
// reading, however many writer steps take it in. Peer 2 takes b's removal and then a's in one
// batch (`Engine::begin_batch`): no side, so pending. Fails where each step of the batch is a reading
// of its own: b's removal, held first, is trusted (as above, apart).
#[test]
fn one_delivery_orders_nothing() {
    let mut f = fork(3);
    let (w, r) = (f.w.clone(), f.r.clone());
    f.lp.peers[2].engine.begin_batch();
    send_carried(&mut f.lp, 1, 2, &w);
    send_carried(&mut f.lp, 0, 2, &r);
    f.lp.peers[2].engine.end_batch().unwrap();
    assert_eq!(the_fork(&f, 2).side, None, "both held after the same reading: no side");
    assert!(f.lp.peers[2].engine.core.fork_pending(&f.t), "so pending");
}

// spec/validity.md §5.2 No order, no side: the node writes nothing of its own on a reading
// partway through a batch. c (peer 2) and d (peer 3) received a's write `x`, which b did not,
// so b's removal of a owes each an addendum vouching for it (§2.3 Addenda): d, taking that
// removal alone in a batch, writes one at the batch's end. c takes it and a's removal of b in one batch: pending at its end,
// it writes nothing. Fails where a step of the batch writes on b's removal alone (an addendum
// and the rotation it needs, excluded on a's side, so waiting for good once c takes it; world
// seed 759113532425).
#[test]
fn one_delivery_writes_nothing_partway_through() {
    use crate::common::{REG, put, s};
    let (mut lp, ps) = people(4);
    let (a, b, c, d) = (ps[0], ps[1], ps[2], ps[3]);
    let t = crate::flows::actor_of(&mut lp, 2, c);
    lp.peers[2].engine.grant(&t, &a, &grant_of(Role::Admin)).unwrap();
    lp.peers[2].engine.grant(&t, &b, &grant_of(Role::Admin)).unwrap();
    lp.peers[2].engine.grant(&t, &d, &grant_of(Role::Write)).unwrap();
    spread(&mut lp);
    let x = put(&mut lp, 0, t, &REG, &s("x"));
    for i in [2, 3] {
        send_carried(&mut lp, 0, i, &[x]);
    }
    lp.advance(1000);
    lp.peers[1].clock.advance(5000);
    let before = ids(&lp, 1);
    lp.peers[1].engine.lower(&t, &Lowering { holder: a, new: None, retain: None }).unwrap();
    let w = new_ids(&lp, 1, &before);
    let before = ids(&lp, 0);
    lp.peers[0].engine.lower(&t, &Lowering { holder: b, new: None, retain: None }).unwrap();
    let r = new_ids(&lp, 0, &before);
    let own = |lp: &LocalPeer, i: usize| lp.peers[i].engine.own_commit_count();
    let was = own(&lp, 3);
    lp.peers[3].engine.begin_batch();
    send_carried(&mut lp, 1, 3, &w);
    assert_eq!(own(&lp, 3), was, "nothing written partway through the batch");
    assert!(lp.peers[3].engine.end_batch().unwrap() && own(&lp, 3) > was, "b's removal alone owes an addendum, written at the batch's end");
    let was = own(&lp, 2);
    lp.peers[2].engine.begin_batch();
    send_carried(&mut lp, 1, 2, &w);
    send_carried(&mut lp, 0, 2, &r);
    lp.peers[2].engine.end_batch().unwrap();
    assert!(lp.peers[2].engine.core.fork_pending(&t), "both held after the same reading: pending");
    assert_eq!(own(&lp, 2), was, "nothing written partway through the batch");
}

// notes/forks.md, Detection and sides (choices): the default side is durable: after a restart the
// node reads as before, and the fork is listed with the side it took. A chosen side replaces
// the default, switching back and forth reads each side as a node that always stood there, and a
// choice survives a restart as the default does. A node on neither side of a fork reads the
// things the fork cannot reach alike whichever side it takes, and switching does not touch them.
#[test]
fn choose_switches_sides_and_persists() {
    let mut f = fork(3);
    let (w, r) = (f.w.clone(), f.r.clone());
    let c = f.lp.peers[2].engine.tid();
    let other = thing_of(&mut f.lp, 2, c);
    f.lp.peers[2].engine.grant(&other, &f.a, &grant_of(Role::Write)).unwrap();
    send_carried(&mut f.lp, 1, 2, &w);
    send_carried(&mut f.lp, 0, 2, &r);
    assert_eq!(admins(&f, 2), (false, true));
    reopen(&mut f.lp, 2).unwrap();
    assert_eq!(admins(&f, 2), (false, true));
    assert_eq!(the_fork(&f, 2).side.map(|s| (s.trust, s.chosen)), Some((true, false)));
    assert!(detected(&f.lp, 2).is_empty(), "an open detects nothing anew");
    let d = the_fork(&f, 2);
    let on_other = |f: &Fork| f.lp.peers[2].engine.roster(&other).get(&f.a).map(|e| e.role);
    assert_eq!(on_other(&f), Some(Role::Write));
    let e = &mut f.lp.peers[2].engine;
    e.choose(d.commit, d.op, d.holder, false).unwrap();
    assert_eq!(admins(&f, 2), (true, false), "a's side: its removal of b counts");
    assert_eq!(on_other(&f), Some(Role::Write));
    assert_eq!(the_fork(&f, 2).side.map(|s| (s.trust, s.chosen)), Some((false, true)));
    let e = &mut f.lp.peers[2].engine;
    e.choose(d.commit, d.op, d.holder, true).unwrap();
    assert_eq!(admins(&f, 2), (false, true));
    let e = &mut f.lp.peers[2].engine;
    e.choose(d.commit, d.op, d.holder, false).unwrap();
    assert_eq!(admins(&f, 2), (true, false));
    reopen(&mut f.lp, 2).unwrap();
    assert_eq!(admins(&f, 2), (true, false), "the choice is durable");
    assert_eq!(the_fork(&f, 2).side.map(|s| (s.trust, s.chosen)), Some((false, true)));
    // an unknown removal cannot be chosen
    assert!(matches!(f.lp.peers[2].engine.choose(d.commit, 7, d.holder, true), Err(osis_engine::Error::UnknownCommit(_))));
}

// spec/validity.md §5.2 Sides, §5.4 Exclusion (invalid before excluded), spec/history.md §10
// Invalid: a side chosen late, after content its default dropped as invalid, reads as a node that
// always stood there once the dropped write comes again. `a` writes under its own rotation,
// ordered between the two removals; peer 2, on b's side by default, drops the write (a is removed
// there, whatever epoch it names), then takes a's side; peer 3, with no order, chose it before the write. Fails
// with exclusion judged before validity: peer 2 holds the removed party's write whole, waiting.
#[test]
fn late_choice_brings_back_what_the_default_dropped() {
    let mut f = fork(4);
    let (w, r) = (f.w.clone(), f.r.clone());
    let mut m = osis_engine::Mutation::new();
    m.set(f.t, &crate::common::REG, &crate::common::s("a's")).unwrap();
    let x = f.lp.peers[0].commit(m).unwrap().unwrap();
    let reg = |f: &mut Fork, i: usize| f.lp.peers[i].engine.get(&f.t, &crate::common::ak("t:reg.0")).unwrap();
    for (i, first, then) in [(2, &w, &r), (3, &r, &w)] {
        send_carried(&mut f.lp, if i == 2 { 1 } else { 0 }, i, first);
        send_carried(&mut f.lp, if i == 2 { 0 } else { 1 }, i, then);
        if i == 3 {
            // no order: pending until it takes a's side
            let d = the_fork(&f, 3);
            f.lp.peers[3].engine.choose(d.commit, d.op, d.holder, false).unwrap();
        }
        send_carried(&mut f.lp, 0, i, &[x]);
    }
    assert_eq!(reg(&mut f, 3), Some(crate::common::s("a's")));
    assert_ne!(reg(&mut f, 2), reg(&mut f, 3), "b's side: a's write dropped as invalid");
    let d = the_fork(&f, 2);
    f.lp.peers[2].engine.choose(d.commit, d.op, d.holder, false).unwrap();
    assert_eq!(admins(&f, 2), (true, false));
    assert!(f.lp.peers[2].engine.commit_parts_missing().iter().any(|(c, m)| *c == x && !m.is_empty()), "valid again: missing");
    send_carried(&mut f.lp, 0, 2, &[x]);
    assert_eq!(reg(&mut f, 2), reg(&mut f, 3));
}

// spec/validity.md §5.2 Sides (a node keeps only what it judges valid on its own side): of the
// other side a node keeps the contested write alone, so it lists the fork and offers the
// choice; switching fetches the newly valid side like anything newly valid. Peer 3 holds a's
// removal first, then b's (no order), and takes the walk's side: b's removal of a, the fork, gives there though it does not
// apply, and b's grant written after it gives nothing. Peer 2 holds b's removal first and trusts
// it: a's removal, its seed, gives nothing there. Peer 3, holding b's grant whole, takes b's side:
// the grant applies. Fails where a node keeps the other side's writes beyond the contested one (a
// dropped seed giving), drops the contested write, or switching leaves b's grant out.
#[test]
fn of_the_other_side_only_the_contested_write_gives_and_switching_applies_the_rest() {
    let mut f = fork(4);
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
    let d = the_fork(&f, 3);
    // no order: pending, judged by every side, until it takes the walk's
    f.lp.peers[3].engine.choose(d.commit, d.op, d.holder, false).unwrap();
    assert!(f.lp.peers[3].engine.gives(&d.commit).unwrap(), "the contested write gives on the walk's side");
    assert!(g.iter().all(|c| !f.lp.peers[3].engine.gives(c).unwrap()), "b's later grant gives nothing there");
    let removal: Vec<CommitId> = r.iter().copied().filter(|c| f.lp.peers[2].engine.header(c).is_some_and(|h| h.kind.is_role())).collect();
    assert!(removal.iter().all(|c| !f.lp.peers[2].engine.gives(c).unwrap()), "a's removal, a seed of the trusted one, gives nothing at peer 2");
    assert!(g.iter().all(|c| f.lp.peers[3].engine.header(c).is_some()), "held whole all the same");
    let role = |f: &Fork| f.lp.peers[3].engine.roster(&f.t).get(&k).map(|e| e.role);
    assert_eq!(role(&f), Some(Role::Read), "its read alone");
    f.lp.peers[3].engine.choose(d.commit, d.op, d.holder, true).unwrap();
    assert_eq!(admins(&f, 3), (false, true), "b's side");
    assert_eq!(role(&f), Some(Role::Write), "b's grant applies on b's side");
}

// spec/validity.md §5.4 Exclusion (notes/forks-principle.md, Properties 3 and 5): a node takes in
// nothing naming a lowering its reading defeats. Admins a (peer 0) and b (peer 1) of t remove
// each other (`fork`'s shape); t holds read on y, whose admins Bob (peer 2) and Carol (peer 3)
// hold their roles directly, so both are admins on both sides. Bob holds b's removal first (b's
// side) and rotates y as the fork reaches him: his keyset carries b's removal. Carol holds a's first (a's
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
    let before = ids(&lp, 2);
    send_carried(&mut lp, 0, 2, &r);
    send_carried(&mut lp, 0, 3, &r);
    send_carried(&mut lp, 1, 3, &w);
    let admin_of_t = |lp: &LocalPeer, i: usize| lp.peers[i].engine.roster(&t).contains_key(&a);
    assert!(!admin_of_t(&lp, 2) && admin_of_t(&lp, 3), "Bob on b's side, Carol on a's");
    // Bob rotates y holding the fork below t (the rotation duty), then writes it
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
    let d = lp.peers[3].engine.forks(64).0.into_iter().find(|d| d.holder == a.into()).unwrap();
    lp.peers[3].engine.choose(d.commit, d.op, d.holder, true).unwrap();
    assert!(at(&lp, 3).established.is_some(), "taken in on b's side");
    assert_eq!(reg(&mut lp, 3), Some(crate::common::s("Bob's")));
}

// spec/validity.md §4 What gives, spec/permissions.md §2.1: what gives is closed under what its
// kept grant writes are read through, and a removal waits for its entry's creation. At peer 3, on
// a's side, b's grant g to k gives nothing by itself, but k's self-removal resets the entry g
// created, so it applies only while g is held: g gives with it, so a reader logs it beside the
// removal. Fails where `gives` judges g alone.
#[test]
fn a_creation_a_giving_removal_waits_for_gives() {
    let mut f = fork(5);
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
    assert!(g.iter().all(|c| e.gives(c).unwrap()), "g gives by the removal read through it");
}

// spec/validity.md §4 What gives: what some pass of the walk applies gives. On P, a
// removes z (W); b, not having W, removes a (X, dropping W); d, not having X, removes b (Y,
// dropping X). At peer 2, X applies in no settled walk but its drop of W stands: it gives, so a
// reader logs it. Fails where only the settled walk's writes give.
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
    assert!(e.gives(&x).unwrap(), "the dropped lowering whose drop stands gives");
}

// spec/validity.md §5.1 Trust set: admins a,
// b and c of P (c's actor) and of t below it grant and lower one another and a holder k on P and
// t, on skewed clocks, now and then hearing one another; readers 3 and 4 take every commit, each
// in its own random order, and take the walk's side in every fork (default sides follow
// arrival order). Both read the same rosters. Fails where arrival order decides a reading.
#[test]
#[ignore = "property"]
fn orders_read_alike_plain() {
    let seeds: Vec<u64> = (0..16).collect();
    let idle = osis_base::testenv::run_seeds("forks::orders_read_alike_plain", &seeds, false, |s| orders_replay(s, "orders_read_alike_large"), orders_history);
    osis_base::testenv::reach_floor("seeds with a role commit giving nothing", idle.into_iter().map(|n| usize::from(n > 0)), 1, 4);
}

/// Seeds: OSIS_ORDERS_START, OSIS_ORDERS_SEEDS (default 0..400, a tenth at small size).
#[test]
#[ignore = "property"]
fn orders_read_alike_large() {
    let range = osis_base::testenv::Seeds::from_env("OSIS_ORDERS_START", "OSIS_ORDERS_SEEDS", osis_base::testenv::large(0..400));
    let idle = range.run("forks::orders_read_alike_large", |s| orders_replay(s, "orders_read_alike_large"), orders_history);
    osis_base::testenv::reach_floor("seeds with a role commit giving nothing", idle.into_iter().map(|n| usize::from(n > 0)), 1, 4);
}

fn orders_replay(s: u64, test: &str) -> String {
    format!("OSIS_ORDERS_START={s} OSIS_ORDERS_SEEDS=1 cargo test -p osis-engine --test it -- --ignored --exact forks::{test}")
}

/// The world of `orders_read_alike_plain`, built once: peers 0-2 (a, b, c) admins of P and so
/// of t; readers 3 and 4 and holder k (5's account) read both.
fn orders_world() -> (LocalPeer, Vec<Tid>, Tid, Tid) {
    let (lp, (ps, p, t)) = LocalPeer::cached("forks::orders_world", || {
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

/// One seed of `orders_read_alike_plain`: how many role commits give nothing at reader 4.
fn orders_history(seed: u64) -> usize {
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
    let made_ids: BTreeSet<CommitId> = made.iter().map(|x| x.1).collect();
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
    for (a, c) in &third {
        send_carried(&mut lp, *a, 3, &[*c]);
    }
    // default sides follow arrival order: both take the walk's (`walk_sides`) in every fork
    // told, and in those a choice then tells
    for r in [4, 3] {
        for round in 0.. {
            assert!(round < 50, "seed {seed}: taking the walk's sides never settles");
            if !lp.peers[r].engine.forks(usize::MAX).0.iter().any(|d| d.side.is_some_and(|s| s.trust)) {
                break;
            }
            walk_sides(&mut lp.peers[r]);
        }
    }
    for (name, on) in [("P", p), ("t", t)] {
        assert_eq!(lp.peers[3].engine.roster(&on), lp.peers[4].engine.roster(&on), "seed {seed}: readers 3 and 4 read {name}'s roster unlike");
    }
    made_ids.iter().filter(|c| lp.peers[4].engine.header(c).is_some_and(|h| h.kind.is_role()) && !lp.peers[4].engine.gives(c).unwrap()).count()
}

// notes/forks.md, Detection and sides (first received): a removal waiting for an entry's creation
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
    let mut f = fork(4);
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
    let upkeep = |e: &mut osis_engine::Engine| {
        e.role_duties().unwrap();
        let left: BTreeSet<Tid> = e.left_closure();
        e.released(&left).unwrap();
        e.settle_needs().unwrap();
    };
    upkeep(&mut p.engine);
    assert_eq!(p.engine.get(&y, &ak("t:reg.0")).unwrap(), None, "b's side: Y never applied");
    let (ds, _) = p.engine.forks(usize::MAX);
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
    upkeep(&mut f.lp.peers[3].engine);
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
    let mut f = fork(4);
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
    let before = ids(&f.lp, 0);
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
    // with `a`'s rotation of Z, its write epoch there (spec/keys.md §9 Taken in for writes)
    let made = new_ids(&f.lp, 0, &before);
    send_carried(&mut f.lp, 2, 3, &zs);
    send_carried(&mut f.lp, 1, 3, &w);
    send_carried(&mut f.lp, 0, 3, &r);
    send_carried(&mut f.lp, 0, 3, &made);
    let upkeep = |e: &mut osis_engine::Engine| {
        e.role_duties().unwrap();
        let left: BTreeSet<Tid> = e.left_closure();
        e.released(&left).unwrap();
        e.settle_needs().unwrap();
    };
    let p = &mut f.lp.peers[3];
    upkeep(&mut p.engine);
    assert!(!p.engine.closure_holds(&y) && p.engine.header(&d).is_none() && p.engine.get(&y, &ak("t:reg.0")).unwrap().is_none(), "b's side: W outside, D never received");
    let (ds, _) = p.engine.forks(usize::MAX);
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
    send_carried(&mut f.lp, 0, 3, &made);
    upkeep(&mut f.lp.peers[3].engine);
    let e3 = &mut f.lp.peers[3].engine;
    assert_eq!(e3.get(&y, &ak("t:reg.0")).unwrap(), Some(s("y")), "the minting's content");
    assert_eq!(e3.get(&y, &ak("t:tags.0")).unwrap(), Some(tags), "D");
}

// spec/history.md §10 Invalid, §12 What a held thing needs; spec/commits.md §4 Apply (an invalid
// part waits for no epoch): a part dropped while invalid and made
// valid again (missing, to fetch) that turns invalid again before it arrives is dropped as
// invalid, as one held throughout: neither held nor missing. `a`, past its backdated removal of
// `b`, mints Y with the strong on `t`'s `holds.0`. Peer 3 takes `a`'s side, then `b`'s again
// before the pass ends; peer 2 is given the same and stays on `b`'s side. Both then release Y
// alike. Fails where the part stays missing: a missing part on a held thing keeps its commit's
// other things needed, so peer 3 would keep Y's record and read its roster.
#[test]
fn a_part_missing_again_that_turns_invalid_drops_as_invalid() {
    let mut f = fork(4);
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
    let (ds, _) = p.engine.forks(usize::MAX);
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

// spec/history.md §10 Invalid; spec/commits.md §4 Apply (an invalid part waits for no epoch): a
// part never received that a node judges invalid is dropped as invalid with no body, not fetched; valid again (the other side
// taken) it counts as never received, is fetched and applies. `a`, past its backdated removal of
// `b`, writes two aspects of `t` in one commit; peer 3, on `b`'s side, receives one part only;
// peer 2 receives that part between the removals, pending (its keys are placed by a's removal),
// and ends alike.
#[test]
fn a_part_never_received_dropped_as_invalid_is_fetched_once_valid() {
    use crate::common::{ak, s, REG, TAGS};
    let mut f = fork(4);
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
    let (ds, _) = p.engine.forks(usize::MAX);
    let d = ds.iter().find(|d| d.side.is_some_and(|s| s.trust)).expect("b's side taken by default").clone();
    p.engine.choose(d.commit, d.op, d.holder, false).unwrap();
    assert!(p.engine.commit_parts_missing().get(&id).is_some_and(|m| m.contains(&reg)), "a's side: it is fetched");
    send_carried(&mut f.lp, 0, 3, &[id]);
    assert_eq!(f.lp.peers[3].engine.get(&t, &ak("t:reg.0")).unwrap(), Some(s("x")));
}

// spec/keys.md §15 Lost access (what a drop took comes back by a box applied valid): c lowers
// peer 3 to sync on t; b, on its side, grants it read and writes. Peer 3 holds a's removal
// first and takes a's side (pending, b's side would keep it a reader: spec/validity.md §5.2), so
// b's commits are invalid there and their boxes give t's read secrets for reading only: the
// drop takes them and seals those boxes (taken again, they give nothing). Taking b's side
// applies them valid: peer 3 reads b's write. Fails where the seal leaves a box readable, or
// hides one applied valid.
#[test]
fn a_box_sealed_by_a_drop_gives_once_its_side_is_taken() {
    let mut f = fork(4);
    let (w, r) = (f.w.clone(), f.r.clone());
    let k = f.lp.peers[3].engine.tid();
    let before = ids(&f.lp, 2);
    f.lp.peers[2].engine.lower(&f.t, &Lowering { holder: k, new: Some(grant_of(Role::Sync)), retain: None }).unwrap();
    let low = new_ids(&f.lp, 2, &before);
    send_carried(&mut f.lp, 2, 1, &low);
    let before = ids(&f.lp, 1);
    f.lp.peers[1].engine.grant(&f.t, &k, &grant_of(Role::Read)).unwrap();
    let g = new_ids(&f.lp, 1, &before);
    let mut m = osis_engine::Mutation::new();
    m.set(f.t, &crate::common::REG, &crate::common::s("b's")).unwrap();
    let x = f.lp.peers[1].commit(m).unwrap().unwrap();
    send_carried(&mut f.lp, 0, 3, &r);
    send_carried(&mut f.lp, 1, 3, &w);
    send_carried(&mut f.lp, 2, 3, &low);
    let gx: Vec<CommitId> = g.iter().copied().chain([x]).collect();
    send_carried(&mut f.lp, 1, 3, &gx);
    let d = the_fork(&f, 3);
    let e = &mut f.lp.peers[3].engine;
    assert!(!e.lost_due(&f.t).unwrap(), "pending, b's side keeps it a reader: {}", e.why_role(&f.t));
    e.choose(d.commit, d.op, d.holder, false).unwrap();
    assert!(e.lost_due(&f.t).unwrap(), "lost: {}", e.why_role(&f.t));
    assert_eq!(e.role_duties().unwrap(), vec![f.t], "dropped");
    send_carried(&mut f.lp, 1, 3, &w);
    send_carried(&mut f.lp, 1, 3, &gx);
    let e = &mut f.lp.peers[3].engine;
    assert!(!e.lost_due(&f.t).unwrap(), "sealed: {}", e.why_role(&f.t));
    f.lp.peers[3].engine.choose(d.commit, d.op, d.holder, true).unwrap();
    assert_eq!(f.lp.peers[3].engine.roster(&f.t).get(&k).map(|e| e.role), Some(Role::Read), "b's side: the grant applies");
    send_carried(&mut f.lp, 1, 3, &[x]);
    let e = &mut f.lp.peers[3].engine;
    assert!(!e.lost_due(&f.t).unwrap(), "{}", e.why_role(&f.t));
    assert_eq!(e.get(&f.t, &crate::common::ak("t:reg.0")).unwrap(), Some(crate::common::s("b's")), "read again");
}

// spec/commits.md §4 Outside the node closure, spec/validity.md §5.2 Pending: a thing pending on
// a fork is kept in the node closure as in a blind store, its units synced, so a write on it
// waits carried across a pass end and applies once a side is taken. Peer 3 holds both removals
// with no order, then a's write. Fails with a part on a thing the node closure keeps read as
// carried by nothing: gone at the pass end, and taking the side fetches nothing again.
#[test]
fn a_write_waiting_on_a_pending_fork_stays_until_a_side_is_taken() {
    let mut f = fork(4);
    let (w, r) = (f.w.clone(), f.r.clone());
    let mut m = osis_engine::Mutation::new();
    m.set(f.t, &crate::common::REG, &crate::common::s("a's")).unwrap();
    let x = f.lp.peers[0].commit(m).unwrap().unwrap();
    send_carried(&mut f.lp, 0, 3, &r);
    send_carried(&mut f.lp, 1, 3, &w);
    let pk = f.lp.peers[0].engine.package(&x).unwrap().unwrap();
    // as a source holding it whole sends it (peer 0 sends peer 3 nothing of t while pending there)
    f.lp.deliver_any(3, &pk).unwrap();
    let e3 = &mut f.lp.peers[3].engine;
    assert!(e3.core.fork_pending(&f.t), "no order: pending");
    assert!(e3.pending().iter().any(|(c, r)| *c == x && *r == osis_engine::Reason::Outside(f.t)), "a's write waits: {:?}", e3.pending());
    crate::common::upkeep(e3);
    assert!(f.lp.peers[3].engine.pends(&x), "carried across the pass end");
    let d = the_fork(&f, 3);
    f.lp.peers[3].engine.choose(d.commit, d.op, d.holder, false).unwrap();
    assert_eq!(f.lp.peers[3].engine.get(&f.t, &crate::common::ak("t:reg.0")).unwrap(), Some(crate::common::s("a's")), "a's side taken: the write applies");
}

/// Admins a, b and c of P (peers 0-2, `orders_world`), none hearing another, cross their
/// removals: b removes a, a removes b, b removes c, c removes b, stamped in that order. The
/// walk keeps b alone: b's removal of a defeats a's of b, and b's of c defeats c's.
fn crossed_removals() -> (LocalPeer, Vec<Tid>, Tid, [(usize, CommitId); 4]) {
    let (mut lp, ps, p, _) = orders_world();
    let mut made = Vec::new();
    for (i, (w, holder)) in [(1, 0), (0, 1), (1, 2), (2, 1)].into_iter().enumerate() {
        lp.peers[w].clock.advance(10 * (i as u64 + 1));
        let before = ids(&lp, w);
        lp.peers[w].engine.lower(&p, &Lowering { holder: ps[holder], new: None, retain: None }).unwrap();
        let c = new_ids(&lp, w, &before);
        assert_eq!(c.len(), 1);
        made.push((w, c[0]));
    }
    (lp, ps, p, [made[0], made[1], made[2], made[3]])
}

/// Reader 3 takes the removals of `crossed_removals` in order `order` (indices into them), then
/// the walk's side in every fork listed trusted until none is: whether it reads b admin alone,
/// as the walk does.
fn crossed_read_as_walk(order: [usize; 4]) -> bool {
    let (mut lp, ps, p, made) = crossed_removals();
    for i in order {
        send_carried(&mut lp, made[i].0, 3, &[made[i].1]);
    }
    for _ in 0..8 {
        if !lp.peers[3].engine.forks(usize::MAX).0.iter().any(|d| d.side.is_some_and(|s| s.trust)) {
            break;
        }
        walk_sides(&mut lp.peers[3]);
    }
    let r = lp.peers[3].engine.roster(&p);
    (r.contains_key(&ps[0]), r.contains_key(&ps[1]), r.contains_key(&ps[2])) == (false, true, false)
}

// spec/validity.md §5.2 Sides decide together: the reader holds a's and c's removals of b,
// then b's of c, which seeds c's, then b's of a, which seeds both: both recorded trusted (held
// first), each one alone enough to drop b's removals, so trusting either changes nothing beside
// the other. Trusting neither reads otherwise: both are told. Fails where a side is judged
// against the others still trusted (each hides the other: neither listed, the reader keeps a
// and c).
#[test]
fn two_sides_taking_one_seed_are_both_told() {
    assert!(crossed_read_as_walk([1, 3, 2, 0]));
}

// spec/validity.md §5.4 Fork lowerings: the reader holds a's and c's removals of b, then b's of
// a, a seed of both, and of c: both recorded trusted (held first), each alone enough to keep a
// and c. b's removal of a, signed with authority, is defeated (b's of c is not: in this reading
// b holds no admin by then). Fails where the forks a side decides are read only beside the rest
// of the trust set: each hides the other, nothing is defeated, and b's rotation leaving a out
// would be taken in though the reading keeps a admin.
#[test]
fn two_sides_taking_one_seed_defeat_it() {
    let (mut lp, _, _, made) = crossed_removals();
    for i in [1, 3, 0, 2] {
        send_carried(&mut lp, made[i].0, 3, &[made[i].1]);
    }
    let defeated: BTreeSet<CommitId> = lp.peers[3].engine.core.ix.defeated.iter().copied().collect();
    assert_eq!(defeated, BTreeSet::from([made[0].1]));
}

// spec/validity.md §5.2 Sides decide together: c grants itself admin on t through P (g) and
// removes k there along it (l); a, holding neither, lowers c on P to read and then removes it,
// each taking g, a grant: neither has a counter-removal. The walk applies l by the verdict it got
// while g stood. The reader holds a's two first, then g (both recorded trusted, held first),
// then l: trusting either drops g and l with it, so they decide together and both are told,
// and taking the walk's side it reads l applied. forks::orders_read_alike_large seed
// 129050663671. Fails where a side is told only when choosing a counter-removal changes the
// reading (none here: the reader keeps k).
#[test]
fn two_sides_taking_one_grant_are_both_told() {
    let (mut lp, ps, p, t) = orders_world();
    let (a, c, k) = (ps[0], ps[2], ps[5]);
    let made = |lp: &mut LocalPeer, w: usize, f: &dyn Fn(&mut osis_engine::Engine)| {
        lp.advance(1000);
        let before = ids(lp, w);
        f(&mut lp.peers[w].engine);
        new_ids(lp, w, &before)
    };
    let g = made(&mut lp, 2, &|e| { e.grant(&t, &c, &grant_of(Role::Admin)).unwrap(); });
    let l = made(&mut lp, 2, &|e| { e.lower(&t, &Lowering { holder: k, new: None, retain: None }).unwrap(); });
    let r1 = made(&mut lp, 0, &|e| { e.lower(&p, &Lowering { holder: c, new: Some(grant_of(Role::Read)), retain: None }).unwrap(); });
    let r2 = made(&mut lp, 0, &|e| { e.lower(&p, &Lowering { holder: c, new: None, retain: None }).unwrap(); });
    send_carried(&mut lp, 0, 3, &r1);
    send_carried(&mut lp, 0, 3, &r2);
    send_carried(&mut lp, 2, 3, &g);
    assert!(lp.peers[3].engine.roster(&t).contains_key(&k) && !lp.peers[3].engine.roster(&p).contains_key(&c));
    send_carried(&mut lp, 2, 3, &l);
    let told = lp.peers[3].engine.forks(usize::MAX).0;
    assert_eq!(told.iter().filter(|d| d.author == a && d.side.is_some_and(|s| s.trust)).count(), 2, "both told: {told:?}");
    walk_sides(&mut lp.peers[3]);
    assert!(!lp.peers[3].engine.roster(&t).contains_key(&k), "the walk's side: l applies");
}

// spec/validity.md §5.1 Trust set (nodes holding the same commits under the same trust set read
// alike): the reader holds a's and c's removals of b, then b's of a, which seeds both: both
// recorded trusted, neither told, since c's removal drops b's of a in the walk anyway. b's
// removal of c then comes, a seed of c's removal alone, and makes b's removal of a apply without
// the sides: a's side now decides too. Fails where only the sides the update seeds are judged
// again (a's stays untold and trusted: the reader keeps a and c).
#[test]
fn a_side_is_told_when_a_commit_seeding_another_makes_it_decide() {
    assert!(crossed_read_as_walk([1, 3, 0, 2]));
}

// spec/validity.md §5.2 The counter-removal is a side: b lowers a to write (l1), then removes a
// (l2); a, holding neither, grants the reader write (g) and removes b (r), stamped between them:
// seeds of l2, not of l1. The reader holds l1 and l2, then g: l2 recorded trusted (held first);
// then r, which l2's seeds take, so no open fork. Trusting none of its sides reads the same (l1
// voids r anyway), so l2 decides nothing together; yet choosing r keeps a admin, so l2 is told.
// Fails where only the sides deciding together are told: the reader silently keeps b's side
// (roles-model `paths::tests::an_inert_side_is_told_by_its_counter_removal`).
#[test]
fn an_inert_side_whose_counter_removal_changes_the_reading_is_told() {
    let (mut lp, ps) = people(4);
    let (a, b) = (ps[0], ps[1]);
    let t = crate::flows::actor_of(&mut lp, 2, ps[2]);
    for p in [a, b] {
        lp.peers[2].engine.grant(&t, &p, &grant_of(Role::Admin)).unwrap();
    }
    lp.peers[2].engine.grant(&t, &ps[3], &grant_of(Role::Read)).unwrap();
    spread(&mut lp);
    lp.advance(1000);
    let lp = &mut lp;
    let made = |lp: &mut LocalPeer, w: usize, l: Lowering| {
        let before = ids(lp, w);
        lp.peers[w].engine.lower(&t, &l).unwrap();
        new_ids(lp, w, &before)
    };
    let l1 = made(lp, 1, Lowering { holder: a, new: Some(grant_of(Role::Write)), retain: None });
    lp.peers[0].clock.advance(2000);
    let before = ids(lp, 0);
    lp.peers[0].engine.grant(&t, &ps[3], &grant_of(Role::Write)).unwrap();
    let g = new_ids(lp, 0, &before);
    let r = made(lp, 0, Lowering { holder: b, new: None, retain: None });
    lp.peers[1].clock.advance(5000);
    let l2 = made(lp, 1, Lowering { holder: a, new: None, retain: None });
    // the reader holds b's lowerings first
    send_carried(lp, 1, 3, &[l1.clone(), l2.clone()].concat());
    send_carried(lp, 0, 3, &g);
    send_carried(lp, 0, 3, &r);
    let roster = lp.peers[3].engine.roster(&t);
    assert!(!roster.contains_key(&a) && roster.contains_key(&b), "the walk's reading: {roster:?}");
    let (ds, _) = lp.peers[3].engine.forks(usize::MAX);
    assert!(ds.iter().any(|d| l2.contains(&d.commit) && d.side.is_some_and(|s| s.trust)), "a's removal of b silently lost: {ds:?}");
}
