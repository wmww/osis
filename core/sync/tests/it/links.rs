//! A link's first contact over real connections (spec/links.md §2 First contact):
//! the redeemer dials the sharer node by the link's peers, shows the link's actor there, and joins the target.

use crate::harness::Step::*;
use crate::harness::history::{Gives, world_of};
use crate::harness::{World, contacts, fixture, fixture_with, grant, play, two_nodes};
use osis_base::{Role, Tid};
use osis_blob::{ShareLink, Unit};
use osis_sync::types::Waiting;

/// The link's actor.
fn actor(link: &ShareLink) -> Tid {
    ShareLink::actor(&link.seed).1.tid()
}

/// Node 0 makes a read link to its profile; node 1 redeems it (cut off from node 0 when `apart`).
fn redeeming(apart: bool) -> (World, ShareLink) {
    let mut w = two_nodes();
    let p0 = w.node(0).account.unwrap().profile;
    let link = w.make_link(0, p0, Role::Read);
    if apart {
        w.partition(0, 1);
    }
    assert_eq!(w.redeem(1, &link), Waiting::Pending);
    (w, link)
}

/// `redeeming(false)`, run to quiet.
fn redeemed() -> (World, ShareLink) {
    let (mut w, link) = redeeming(false);
    w.run();
    (w, link)
}

/// Three nodes, each with an account of its own, quiet. Built once per process (`fixture`).
fn three_nodes() -> World {
    fixture("links three nodes", || {
        let mut w = World::new(0);
        for _ in 0..3 {
            w.add_node();
        }
        w.run();
        w
    })
}

// spec/sync-opens.md §1 (Whom to dial): a sharer known by other names too, configured with its address, is met by the link's
// though the listener answers to another first, whose keys the redeemer does not know.
#[test]
fn a_link_is_redeemed_at_a_sharer_configured_by_another_name() {
    let mut w = two_nodes();
    let p = w.node(1).account.unwrap().profile;
    let link = w.make_link(1, p, Role::Read);
    let linked = link.peers[0].name;
    let first = w.engine(1).names().into_iter().map(|x| x.1).filter(|n| *n < linked).min().expect("one sought before the link's: another seed");
    let a = w.address(1);
    w.configure(0, |c| c.dial = vec![(Some(first), a)]);
    assert_eq!(w.redeem(0, &link), Waiting::Pending);
    w.run();
    assert!(!w.node(0).node.redeeming(&actor(&link)) && w.engine(0).closure_holds(&p), "joined");
}

// spec/sync-set.md §2 (Sync set: a link's target while its redeemer redeems it): the link text is untrusted. A link
// naming a thing node 1 holds changes nothing of how node 1 syncs it.
#[test]
fn a_link_text_never_moves_another_things_unit() {
    let mut w = two_nodes();
    let real = w.make_link(0, w.node(0).account.unwrap().profile, Role::Read);
    let set = w.store(1).syncs();
    let named = ShareLink { target: w.node(1).account.unwrap().thing, ..real };
    let l = w.write(1, |e| e.follow_link(&named)).unwrap();
    w.write(1, |_| ());
    let mut now = w.store(1).syncs();
    assert!(now.remove(&Unit::Keys(l)).is_some(), "the link's own key unit beside");
    assert_eq!(now, set, "a held thing named as the target syncs as before");
    w.write(1, |e| e.unfollow_link(&l)).unwrap();
    assert_eq!(w.store(1).syncs(), set, "the sync set is as before");
}

// spec/links.md §2 (Redeem: the link has ended, and the redeemer stops there, when a held
// role history shows L's grant revoked): a link ended before it is redeemed answers `Never`
// and keeps nothing. Node 1 holds T's grants, as it keeps T in a blind store.
#[test]
fn an_ended_link_is_not_redeemed() {
    let mut w = world_of(0, 2, 2);
    play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Syncs), Run]);
    let link = w.make_link(0, w.history.things[0].0, Role::Read);
    w.write(0, |e| e.end_link(&actor(&link))).unwrap();
    w.run();
    assert!(w.engine(1).link_ended(&link));
    assert!(matches!(w.redeem(1, &link), Waiting::Never(_)));
    assert!(!w.node(1).node.redeeming(&actor(&link)));
}

// spec/links.md §2, §5: a link redeemed again to hold it from another thing, before it joined, is redeemed for that one: it may be written
// as another actor, and the first alone may have a role to come.
#[test]
fn a_link_is_redeemed_for_the_thing_named_last() {
    let mut w = contacts();
    let (home, me) = (w.node(1).account.unwrap().home, w.node(1).account.unwrap().actor);
    // F, the actor of a thing of node 1's, has a role on T; node 1's own actor has none
    let [m, theirs] = [0, 1].map(|_| w.write(1, |e| {
        let mut x = osis_engine::Mutation::new();
        let t = x.create(e.thing_record(me, None));
        x.op(home, &osis_schema::core_types::HOLDS, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Add(osis_base::Value::Strong(t)) }).unwrap();
        e.commit(x).unwrap();
        t
    }));
    let f = w.write(1, |e| e.make_actor(&m)).unwrap().0;
    w.write(1, |e| e.grant(&theirs, f, &grant(Role::Admin))).unwrap();
    w.write(1, |e| e.lower(&theirs, &osis_engine::flows::Lowering { actor: me, new: None, retain: None })).unwrap();
    assert_eq!(w.engine(1).writes_as(&theirs), Some(f));
    let (h0, a0) = (w.node(0).account.unwrap().home, w.node(0).account.unwrap().actor);
    let t = w.write(0, |e| {
        let mut x = osis_engine::Mutation::new();
        let t = x.create(e.thing_record(a0, None));
        x.op(h0, &osis_schema::core_types::HOLDS, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Add(osis_base::Value::Strong(t)) }).unwrap();
        e.commit(x).unwrap();
        t
    });
    w.grants(0, t, f, &grant(Role::Read)).unwrap();
    let link = w.locator(0, t).unwrap();
    for held_from in [home, theirs] {
        assert_eq!(w.node_mut(1).node.redeem(&link, held_from), Waiting::Pending);
        w.write(1, |_| ());
        w.advance(120_000);
    }
    assert!(w.engine(1).closure_holds(&t), "as F, whom T's grants name");
}

// spec/links.md §2 (First contact: a node may stop following a link after a time of its
// choosing): node 1 redeems node 0's link while node 0 is unreachable; a restart halfway keeps
// the redeem and its start; at the follow time the redeem is given up: not redeemed, the target's unit
// no longer followed, nothing kept across a restart, and node 0 no longer dialed.
#[test]
fn a_link_whose_sharer_never_answers_is_given_up() {
    use osis_sync::types::FOLLOW_LINK_MS;
    let (mut w, link) = redeeming(true);
    // the restart off the redial pace's grid (`REDIAL_MS` from each dial), so only the follow
    // time's own wake ticks node 1 at it
    let off = FOLLOW_LINK_MS / 2 + 7_001;
    w.advance(off);
    w.power_off(1);
    w.power_on(1);
    w.advance(1);
    assert!(w.node(1).node.redeeming(&actor(&link)), "kept across the restart");
    assert!(w.engine(1).wants(&link.target), "the target wanted");
    let before = w.dials(1).work().dials;
    w.advance(FOLLOW_LINK_MS - off - 2);
    assert!(w.node(1).node.redeeming(&actor(&link)), "still redeemed before the follow time from its start");
    assert!(w.dials(1).work().dials > before, "node 0 dialed meanwhile");
    w.advance(2);
    assert!(!w.node(1).node.redeeming(&actor(&link)), "given up at the follow time from its start, woken for it");
    assert!(!w.engine(1).wants(&link.target), "the target wanted no more");
    let after = w.dials(1).work().dials;
    w.advance(FOLLOW_LINK_MS);
    assert_eq!(w.dials(1).work().dials, after, "node 0 no longer dialed");
    w.power_off(1);
    w.power_on(1);
    w.advance(1);
    assert!(!w.node(1).node.redeeming(&actor(&link)), "nothing kept");
    // redeeming it again starts again, and with node 0 back it joins
    w.heal();
    assert_eq!(w.redeem(1, &link), Waiting::Pending);
    w.run();
    assert_eq!(w.redeem(1, &link), Waiting::Done, "joined once redeemed again");
}

/// `redeeming(false)` with the target's role commits refused at node 1 as they arrive (`Faults::open_fault`), a minute on:
/// the world, the link and when the redeem began.
fn key_refused() -> (World, ShareLink, osis_base::Time) {
    let (mut w, link) = redeeming(false);
    let start = w.now();
    let e0 = w.engine(0);
    let cs: Vec<_> = e0.commit_ids().into_iter().filter(|c| e0.header(c).is_some_and(|h| h.kind.is_role() && h.things().contains(&link.target))).collect();
    w.engine(1).core.faults.open_fault = cs.iter().flat_map(|c| w.engine(0).commit_blobs(c).unwrap().to_vec()).collect();
    w.advance(60_000);
    assert_eq!(w.closes, 0, "no step failed");
    assert!(!w.engine(1).opens_key(&link.target), "no key of the target is here");
    (w, link, start)
}

// spec/links.md §2 (Redeem): the join is written once the target's keys are here; until then the redeem waits with
// the node open (a refused join would close it at every step). Once they come (started again, the node fetches them anew) the redeem
// joins, within the follow time.
#[test]
fn a_redeem_whose_key_has_not_come_waits_and_joins_once_it_does() {
    let (mut w, link, start) = key_refused();
    assert!(!w.engine(1).redeemable(&link), "no join without the target's key");
    assert!(w.node(1).node.redeeming(&actor(&link)), "waiting");
    w.power_off(1);
    w.power_on(1);
    let a1 = w.node(1).account.unwrap().actor;
    while !w.engine(1).grants(&link.target).contains_key(&a1) && w.step_or_wake() {}
    assert!(w.engine(1).grants(&link.target).contains_key(&a1), "joined once the key came");
    assert!(w.now().0 - start.0 < osis_sync::types::FOLLOW_LINK_MS, "within the follow time");
    w.run();
}

// spec/links.md §2 (A redeemer not joined: only it stops at its node's follow time): a redeem
// of a K whose keys never come ends at its follow time (fails with `Engine::redeemable` blind to
// them: the redeem tries the join, is refused, and waits for good on what it read).
#[test]
fn a_redeem_whose_key_never_comes_ends_at_its_follow_time() {
    let (mut w, link, start) = key_refused();
    while w.step_or_wake() {}
    assert!(!w.node(1).node.redeeming(&actor(&link)), "given up");
    assert!(w.now().0 - start.0 >= osis_sync::types::FOLLOW_LINK_MS, "not before its follow time");
}

// spec/links.md §2 (Redeem: a redeemer keeps the seed until its grant is at a source),
// spec/links.md §2 (A redeemer not joined: only it stops at its node's follow time): a join
// written just before the follow time, its sharer gone before taking it, keeps the link followed
// past it (given up, the join could never reach a source, and redeeming again joins nothing);
// with node 0 back, the join is held there and the link forgotten.
#[test]
fn a_joined_redeem_is_followed_past_the_follow_time_until_its_join_is_held() {
    use osis_sync::types::FOLLOW_LINK_MS;
    let (mut w, link) = redeeming(true);
    w.advance(FOLLOW_LINK_MS - 60_000);
    w.heal();
    // one input at a time, so node 0 is cut off right after node 1 writes the join
    let a1 = w.node(1).account.unwrap().actor;
    while !w.engine(1).grants(&link.target).contains_key(&a1) && w.step_or_wake() {}
    w.partition(0, 1);
    assert!(w.engine(1).role_on(&link.target).is_some(), "joined within the follow time");
    assert!(!w.engine(0).grants(&link.target).contains_key(&a1), "the join not at the sharer");
    w.advance(2 * FOLLOW_LINK_MS);
    assert!(w.node(1).node.redeeming(&actor(&link)), "joined, the join not held: followed on");
    assert!(w.store(1).holding(&osis_engine::sync::Unit::Thing(link.target)).is_some(), "the target's unit followed");
    w.heal();
    w.run();
    assert!(w.engine(0).grants(&link.target).contains_key(&a1), "the join held at the sharer");
    assert!(!w.node(1).node.redeeming(&actor(&link)), "forgotten once held");
}

// spec/links.md §2 (Redeem: a redeemer keeps the seed until its grant is at a source and
// SHOULD discard it then), spec/links.md §2 Redeeming, spec/sync-store.md §2
// (Unit: every actor with a role on a thing syncs it through its unit):
// node 1 redeems node 0's single-use link; once node 0 holds the join, node 1 forgets the link (L
// acted for no more) and syncs K read through D's strong to it: what node 0 writes
// on it after reaches it. Redeeming the link again, L long gone, is done and writes no second join.
#[test]
fn a_held_join_forgets_the_link_and_k_stays_synced() {
    let mut w = two_nodes();
    let (p0, a0, a1) = (w.node(0).account.unwrap().profile, w.node(0).account.unwrap().home, w.node(1).account.unwrap().actor);
    let peers = w.own_hints(0, p0).unwrap();
    let spec = osis_engine::flows::LinkSpec { target: p0, role: Role::Read, until: None, peers, single_use: true };
    let link = w.write(0, |e| e.create_link(&a0, &spec)).unwrap().0;
    assert_eq!(w.redeem(1, &link), Waiting::Pending);
    w.run();
    assert!(w.engine(0).grants(&link.target).contains_key(&a1), "the join held at the sharer");
    assert!(!w.node(1).node.redeeming(&actor(&link)), "forgotten once held");
    let s = osis_engine::sync::Unit::Thing(link.target);
    assert_eq!((s.tid, w.store(1).holding(&s)), (link.target, Some(osis_engine::sync::Holding::Read)), "K synced read");
    let on_k = w.engine(1).core.on_thing(&link.target).count();
    assert_eq!(w.redeem(1, &link), Waiting::Done, "joined: done");
    w.run();
    assert_eq!(w.engine(1).core.on_thing(&link.target).count(), on_k, "no second join");
    let ak = osis_base::Ak::new("t:reg.0").unwrap();
    w.write(0, |e| {
        let mut m = osis_engine::Mutation::new();
        m.set(link.target, &ak, &osis_base::Value::Int(7)).unwrap();
        e.commit(m).unwrap();
    });
    w.run();
    assert_eq!(w.engine(1).get(&link.target, &ak).unwrap(), Some(osis_base::Value::Int(7)), "K synced after the link");
}

// spec/links.md §2 (Kept peers: once its join is held a redeemer keeps the link's peers, not the
// seed, as addresses to dial while it follows the thing they serve): node 1's link forgotten,
// node 0 stays a dial hint there, across a restart, and after node 1's account leaves K (K taken
// off the target) while its strongs name K and the target; once they go, the hint goes.
#[test]
fn a_joined_links_peers_stay_dial_hints_while_it_follows_k() {
    use osis_sync::driver::dials::Why;
    let (mut w, link) = redeemed();
    w.expect_lost(1);
    let sharer = w.node(0).key.0;
    assert!(!w.node(1).node.redeeming(&actor(&link)), "joined, the link forgotten");
    let hinted = |w: &World| w.dials(1).why(&sharer).contains(&Why::Hint);
    assert!(hinted(&w), "the link's peer kept as a dial hint");
    w.power_off(1);
    w.power_on(1);
    w.run();
    assert!(hinted(&w), "kept across a restart");
    let joiner = w.node(1).account.unwrap().actor;
    w.write(0, |e| e.lower(&link.target, &osis_engine::flows::Lowering { actor: joiner, new: None, retain: None })).unwrap();
    w.run();
    assert!(!w.engine(1).grants(&link.target).contains_key(&w.node(1).account.unwrap().actor), "node 1's account left");
    assert!(hinted(&w), "kept while its strong names the target");
    // the redeem's strongs, in the account's `holds.0`, go
    let account = w.node(1).account.unwrap().home;
    w.write(1, |e| {
        let mut m = osis_engine::Mutation::new();
        m.op(account, &osis_schema::core_types::HOLDS, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Remove(osis_base::Value::Strong(link.target)) })?;
        e.commit(m)
    })
    .unwrap();
    w.run();
    assert!(!hinted(&w), "the peer dropped once nothing follows the thing");
}

// notes/accounts.md (Pairing), spec/links.md §5 (Redeeming: a locator is kept until
// its target is held): node 1, paired to node 0's account and configured to dial nothing,
// restarts before it has met node 0: it still dials node 0 by the peers pairing handed over and
// syncs the account; across a later restart it dials node 0 as a dial peer of the account.
#[test]
fn a_paired_node_restarted_before_first_contact_still_dials_the_pairer() {
    use osis_sync::driver::dials::Why;
    let mut w = World::new(0);
    w.add_node();
    w.run();
    let pairer = w.node(0).key.0;
    w.partition(0, 1);
    let j = w.pair(0);
    assert_eq!(j, 1);
    w.power_off(1);
    w.power_on(1);
    w.advance(1);
    let hinted = |w: &World| w.dials(1).why(&pairer).contains(&Why::Hint);
    assert!(hinted(&w), "the pairer kept as a dial hint across the restart");
    w.heal();
    w.run();
    let a = w.node(0).account.unwrap().thing;
    let dial = osis_base::Ak::new("dial.0").unwrap();
    assert_eq!(w.engine(1).get(&a, &dial).unwrap(), w.engine(0).get(&a, &dial).unwrap(), "the account synced with the pairer");
    w.power_off(1);
    w.power_on(1);
    w.run();
    let s = osis_engine::sync::Unit::Thing(a);
    assert!(w.dials(1).why(&pairer).contains(&Why::Sync(s)), "the pairer dialed as the account's");
}

// spec/links.md §5 (Redeeming: once the node closure holds a locator's target it keeps the
// locator's peers as addresses to dial while an own thing holds a role on it by a grant): node 1,
// paired to node 0's account, enters it; the locator forgotten, node 0 stays a dial hint there,
// across a restart. A paired node may hold its account before the `dial.0` entries naming where
// its nodes are reached (failed: the hint went with the locator, and a paired node whose
// connection reset in that window dialed nobody, for good).
#[test]
fn a_held_locators_peers_stay_dial_hints() {
    use osis_sync::driver::dials::Why;
    let mut w = World::new(0);
    w.add_node();
    w.run();
    let pairer = w.node(0).key.0;
    let j = w.pair(0);
    w.run();
    let a = w.node(0).account.unwrap().thing;
    assert!(!w.node(j).node.redeeming(&a), "the account held, the locator forgotten");
    let hinted = |w: &World| w.dials(j).why(&pairer).contains(&Why::Hint);
    assert!(hinted(&w), "the locator's peer kept as a dial hint");
    w.power_off(j);
    w.power_on(j);
    w.run();
    assert!(hinted(&w), "kept across a restart");
}

// spec/links.md §2 (A redeemer not joined within a time of its node's choosing: a locator to
// the thing its node root's settings name is followed until held),
// notes/accounts.md (Pairing): node 1, paired to node 0's account, is off for longer than a
// redeem's follow time before it meets node 0; back on, it still enters its account. Failed with
// the follow time ending the pairing's locator: the node gave it up at its start and never entered.
#[test]
fn a_paired_node_off_past_the_follow_time_still_enters_its_account() {
    let mut w = World::new(0);
    w.add_node();
    w.run();
    let j = w.pair(0);
    w.power_off(j);
    w.advance(2 * osis_sync::types::FOLLOW_LINK_MS);
    w.power_on(j);
    w.run();
    let a = w.node(0).account.unwrap().thing;
    let e = w.engine(j);
    assert!(e.closure_holds(&a) && e.role_on(&a) == Some(Role::Admin), "the paired node entered its account");
}

// spec/links.md §2 (Redeem: at any node the link names that holds the target): node 0 makes T, which node 1 keeps in a
// blind store, and a link to it naming node 1 beside itself; node 2 redeems it while it reaches node 1 only, and reads T.
#[test]
fn a_link_is_redeemed_at_a_node_keeping_its_target_unread() {
    use crate::harness::history::value_ak;
    use crate::harness::script::*;
    let mut w = world_of(0, 3, 3);
    play(&mut w, &[New(0), Write(0, 0), Grant(0, 0, 1, Gives::Syncs), Run]);
    let t = w.history.things[0].0;
    let store = w.node(1).account.unwrap().actor;
    let name = w.engine(1).names().into_iter().find(|x| x.0 == store).unwrap().1;
    let mut peers = w.own_hints(0, t).unwrap();
    peers.extend(osis_blob::link_peers(name, w.node(1).key.0, &w.net.items(1), &[]));
    let home = w.node(0).account.unwrap().home;
    let spec = osis_engine::flows::LinkSpec { target: t, role: Role::Read, until: None, peers, single_use: false };
    let link = w.write(0, |e| e.create_link(&home, &spec)).unwrap().0;
    w.run();
    assert!(w.engine(1).get(&t, &value_ak()).unwrap().is_none(), "node 1 keeps T in a blind store");
    w.partition(0, 2);
    assert_eq!(w.redeem(2, &link), Waiting::Pending);
    w.run();
    let want = w.engine(0).get(&t, &value_ak()).unwrap();
    assert!(want.is_some());
    assert_eq!(w.engine(2).get(&t, &value_ak()).unwrap(), want, "node 2 reads T through node 1");
}

// spec/links.md §4 (Ending revoke: once the link's end date has come, after a complete pass of the target's units), §2 (The
// link has ended): with nothing else moving, node 0 ends its link at its end date (the memo clock's wake), and node 1,
// the joiner, stays and holds the revoke. Node 2, redeeming it cut off from both, stops at that date by its own clock.
#[test]
fn a_link_ends_at_its_end_date() {
    let mut w = three_nodes();
    let (p0, a0, a1) = (w.node(0).account.unwrap().profile, w.node(0).account.unwrap().home, w.node(1).account.unwrap().actor);
    let peers = w.own_hints(0, p0).unwrap();
    let until = osis_base::Time(w.now().0 + 4 * 3_600_000);
    let spec = osis_engine::flows::LinkSpec { target: p0, role: Role::Read, until: Some(until), peers, single_use: false };
    let link = w.write(0, |e| e.create_link(&a0, &spec)).unwrap().0;
    let l = actor(&link);
    assert_eq!(w.redeem(1, &link), Waiting::Pending);
    w.run();
    assert!(w.engine(1).grants(&link.target).contains_key(&a1), "joined");
    assert!(w.now() < until && w.engine(0).held_links().unwrap().len() == 1, "not ended before its date");
    // (a run goes on past the hour)
    w.advance(until.0 - w.now().0 - 60_000);
    w.partition(0, 2);
    w.partition(1, 2);
    assert_eq!(w.redeem(2, &link), Waiting::Pending);
    w.advance(50_000);
    assert!(w.node(2).node.redeeming(&actor(&link)), "still redeemed before its date");
    w.advance(10_000);
    assert!(!w.node(2).node.redeeming(&actor(&link)) && matches!(w.redeem(2, &link), Waiting::Never(_)));
    w.heal();
    w.run();
    assert!(w.engine(0).held_links().unwrap().is_empty(), "ended: the seed thing went");
    for i in [0, 1] {
        assert!(w.engine(i).grants(&link.target).contains_key(&a1), "node {i}: the joiner stays");
        assert!(!w.engine(i).grants(&link.target).contains_key(&l), "node {i}: L revoked");
    }
}

/// The race flipped by the sharer's revoke (spec/links.md §1 Single use, §4 Ending revoke;
/// spec/validity.md §1): node 0 has a sibling node 3, which holds the link and goes off. Node 2 redeems node 0's
/// single-use link first, cut off from node 0; node 1 later, its join reaching node 0. Node 0
/// owes the revoke but waits for a complete pass of the target's unit, which waits for node 3 (a peer
/// whose record holds it) up to `PASS_WAIT_MS`. Meanwhile node 1, cut off from node 0, hears node
/// 2's join and loses by its view. At the wait's end node 0, holding node 1's join alone,
/// ends the link by its duty (sync's `Life`): its list drops node 2's. Then every node but node 3
/// is reachable again, and run to quiet. Node 1 lost its role, but its join may still stand, so
/// it keeps dialing the sharer. Returns the world, the link, node 1's
/// and node 2's accounts. Built once per process (`fixture_with`).
fn race_flipped() -> (World, ShareLink, osis_base::Tid, osis_base::Tid) {
    let (w, (link, a1, a2)) = fixture_with("links race flipped", race_flip);
    (w, link, a1, a2)
}

fn race_flip() -> (World, (ShareLink, osis_base::Tid, osis_base::Tid)) {
    let mut w = three_nodes();
    // node 2 may be told stranded on it and the target (spec/sync-status.md §4) while node 0 is cut off; node 1
    // loses both by its own view until the revoke, and node 2 by it
    w.expect_lost(1);
    w.expect_lost(2);
    w.expect_stranded(2);
    // the join of each counts for nothing by its own view, one meanwhile and one at the end
    w.expect(|i, k| [1, 2].contains(&i) && matches!(k, osis_schema::core_types::NotificationKind::OwnWriteInvalid(_)));
    w.pair(0);
    w.run();
    let (p0, a0, a1, a2) = (w.node(0).account.unwrap().profile, w.node(0).account.unwrap().home, w.node(1).account.unwrap().actor, w.node(2).account.unwrap().actor);
    let peers = w.own_hints(0, p0).unwrap();
    let spec = osis_engine::flows::LinkSpec { target: p0, role: Role::Read, until: None, peers, single_use: true };
    w.partition(1, 2);
    w.partition(0, 1);
    let link = w.write(0, |e| e.create_link(&a0, &spec)).unwrap().0;
    w.run();
    assert_eq!(w.engine(3).held_links().unwrap().len(), 1, "node 3 holds the link");
    w.power_off(3);
    w.redeem(2, &link);
    while !w.engine(2).grants(&link.target).contains_key(&a2) && w.step_or_wake() {}
    w.sever(0, 2);
    assert!(!w.engine(0).grants(&link.target).contains_key(&a2), "node 2's join not at the sharer");
    w.advance(1000);
    w.rejoin(0, 1);
    w.redeem(1, &link);
    w.advance(60_000);
    assert!(w.engine(0).grants(&link.target).contains_key(&a1), "node 1's join at the sharer");
    assert_eq!(w.engine(0).held_links().unwrap().len(), 1, "node 0 waits for node 3 before it ends the link");
    w.partition(0, 1);
    w.rejoin(1, 2);
    w.discover(1, 2);
    // by node 1's grants the link's key left, so node 2 proves nothing there and the two do not meet over K: node 1 has
    // node 2's join by another way (issues/two-lacking-each-others-grants-do-not-meet.md)
    let e2 = w.engine(2);
    let of_k = e2.commit_ids().into_iter().filter(|c| e2.header(c).is_some_and(|h| h.kind.is_role() && h.things().contains(&link.target))).collect();
    let shown = e2.shown(&of_k).unwrap();
    w.write(1, |e| e.take_shown(&shown)).unwrap();
    w.advance(60_000);
    assert!(!w.engine(1).grants(&link.target).contains_key(&a1), "node 1 lost by its view");
    w.run();
    assert!(w.engine(0).held_links().unwrap().is_empty(), "node 0 ended it at the wait's end: the seed thing went");
    w.heal();
    w.run();
    (w, (link, a1, a2))
}

// spec/links.md §1 (Single use), §2 (First contact), spec/validity.md §1, spec/keys.md §12 (Lost): the
// flipped race's winner, which dropped the target's keys and units, its grant void, kept the
// link's peers, so the revoke reaches it; it holds its grant, fetches what it dropped and
// reads it again (`race_flipped`).
#[test]
fn a_single_use_race_flipped_by_the_sharer_reads_again() {
    let (mut w, link, a1, a2) = race_flipped();
    for i in [0, 1] {
        let r = w.engine(i).grants(&link.target);
        assert!(r.contains_key(&a1) && !r.contains_key(&a2), "node {i}: {r:?}");
    }
    let ak = osis_base::Ak::new("t:reg.0").unwrap();
    w.write(0, |e| {
        let mut m = osis_engine::Mutation::new();
        m.set(link.target, &ak, &osis_base::Value::Int(7)).unwrap();
        e.commit(m).unwrap();
    });
    w.run();
    assert_eq!(w.engine(1).get(&link.target, &ak).unwrap(), Some(osis_base::Value::Int(7)), "the winner reads it");
    assert_eq!(w.engine(2).get(&link.target, &ak).unwrap(), None, "the loser does not");
}

// spec/links.md §1 (Single use), spec/sync-opens.md §6: the flipped race's loser is told the
// revoke that drops its join (`race_flipped`), and has no role on the target any more.
#[test]
fn a_single_use_race_flipped_by_the_sharer_reaches_its_loser() {
    let (mut w, link, a1, a2) = race_flipped();
    w.advance(3_600_000);
    assert!(w.engine(0).grants(&link.target).contains_key(&a1));
    let r = w.engine(2).grants(&link.target);
    assert!(!r.contains_key(&a2) && w.engine(2).role_on(&link.target).is_none(), "node 2: {r:?}");
}

