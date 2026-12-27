//! A link's first contact over real connections (spec/links.md §2 First contact):
//! the redeemer dials the sharer node by the link's hints, opens K, pulls K and joins.

use crate::harness::{World, grant, fixture, fixture_with, two_nodes};
use osis_base::Role;
use osis_blob::ShareLink;
use osis_sync::types::Waiting;

/// Node 0 makes a read link to its profile; node 1 redeems it (cut off from node 0 when `apart`).
fn redeeming(apart: bool) -> (World, ShareLink) {
    let mut w = two_nodes();
    let p0 = w.node(0).profile.unwrap();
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

// spec/sync-set.md §2 (Sync set: a link's unit while its redeemer redeems it): the link text is untrusted. A link
// naming a thing node 1 syncs as K changes nothing of how node 1 syncs it.
#[test]
fn a_link_text_never_moves_another_things_unit() {
    let mut w = two_nodes();
    let real = w.make_link(0, w.node(0).profile.unwrap(), Role::Read);
    let set = w.store(1).syncs();
    let t = set.keys().next().expect("node 1 syncs something").tid;
    // K = that thing, under the real link's unit
    let as_k = ShareLink { k: t, ..real.clone() };
    w.write(1, |e| e.follow_link(&as_k)).unwrap();
    w.write(1, |_| ());
    // but what the target, wanted, may be as an actor
    let mut now = w.store(1).syncs();
    now.remove(&osis_blob::Unit::permissions(real.target));
    assert_eq!(now, set, "a held thing named as K syncs as before, and the link's is nobody's here");
    w.write(1, |e| e.unfollow_link(&t)).unwrap();
    assert_eq!(w.store(1).syncs(), set, "the sync set is as before");
}

// spec/links.md §2 (Redeem: the link has ended, and the redeemer stops there, when a held
// role history shows L's grant removed): a link finalized before it is redeemed answers `Never`
// and keeps nothing.
#[test]
fn an_ended_link_is_not_redeemed() {
    let mut w = two_nodes();
    let p0 = w.node(0).profile.unwrap();
    let link = w.make_link(0, p0, Role::Read);
    w.write(0, |e| e.finalize_link(&link.k)).unwrap();
    assert!(w.engine(0).link_ended(&link));
    assert!(matches!(w.redeem(0, &link), Waiting::Never(_)));
}

// spec/links.md §2 (Redeem: the join carries a box of K's key to
// the joiner): accounts 1 and 2 join K0 by node 0's link, account 0 joins K1 by node 1's link; node
// 2 then redeems node 1's link. Node 2 already shares a stream with node 1, so K1 joins it
// mid-stream and L's grant (roster) arrives before K1's keys;
// the join waits for them, never fails for want of them.
#[test]
fn a_third_redeemer_sharing_another_link_joins() {
    let mut w = three_nodes();
    let links: Vec<ShareLink> = (0..3).map(|i| {
        let p = w.node(i).profile.unwrap();
        w.make_link(i, p, Role::Read)
    }).collect();
    for (j, i) in [(1, 0), (2, 0), (0, 1), (2, 1)] {
        w.redeem(j, &links[i]);
        w.run();
        assert_eq!(w.redeem(j, &links[i]), Waiting::Done, "{j} redeems {i}'s link");
        let a = w.node(j).account.unwrap();
        assert!(w.engine(i).roster(&links[i].k).contains_key(&osis_base::Actor::Thing(a)), "{j}'s join held at {i}");
    }
}

// spec/links.md §3 (joiner's leave): a node of the joining account writes its leave of K
// once it holds K's grant on the link's target removed: node 0 takes K off its profile; node 1's
// account leaves K, at node 1 and at node 0.
#[test]
fn a_joiner_leaves_k_once_k_left_the_target() {
    let (mut w, link) = redeemed();
    w.expect_lost(1);
    let a1 = w.node(1).account.unwrap();
    assert!(w.engine(1).roster(&link.k).contains_key(&osis_base::Actor::Thing(a1)), "joined");
    w.write(0, |e| e.lower(&link.target, &osis_engine::flows::Lowering { actor: link.k.into(), new: None, retain: None })).unwrap();
    w.run();
    assert!(!w.engine(1).roster(&link.target).contains_key(&osis_base::Actor::Thing(link.k)), "K off the target at node 1");
    for i in 0..2 {
        assert!(!w.engine(i).roster(&link.k).contains_key(&osis_base::Actor::Thing(a1)), "node {i}: node 1's account still holds K");
    }
}

// spec/links.md §3 (joiner's leave: K's grant on the target past `until`): node 0 gives K's
// grant on its profile an `until` a minute ahead; once it passes, by time alone, node 1's account
// leaves K.
#[test]
fn a_joiner_leaves_k_once_its_grant_on_the_target_expired() {
    let (mut w, link) = redeemed();
    w.expect_lost(1);
    let a1 = w.node(1).account.unwrap();
    let until = osis_base::Time(w.now().0 + 60_000);
    let grant = osis_schema::core_types::Grant { role: Role::Read, until: Some(until), may_grant: false, retain: false, floor: None, keys: None };
    w.write(0, |e| e.grant(&link.target, link.k, &grant)).unwrap();
    w.run();
    assert!(w.now() >= until, "the run reached the expiry");
    for i in 0..2 {
        assert!(!w.engine(i).roster(&link.k).contains_key(&osis_base::Actor::Thing(a1)), "node {i}: node 1's account still holds K");
    }
}

// spec/links.md §3 (Joiner's leave): the held role history read as it shows K's grant on the
// target now: node 0, cut off from node 1, takes K off its profile and grants it again; once
// healed node 1 holds K's grant alive and its account stays in K (a hostile ordering of the
// removal and the re-grant removes no live join).
#[test]
fn a_joiner_stays_when_k_was_granted_again_before_it_heard() {
    let (mut w, link) = redeemed();
    let a1 = w.node(1).account.unwrap();
    w.partition(0, 1);
    w.write(0, |e| e.lower(&link.target, &osis_engine::flows::Lowering { actor: link.k.into(), new: None, retain: None })).unwrap();
    w.write(0, |e| e.grant(&link.target, link.k, &grant(Role::Read))).unwrap();
    w.heal();
    w.run();
    assert!(w.engine(1).roster(&link.target).contains_key(&osis_base::Actor::Thing(link.k)), "K on the target at node 1");
    for i in 0..2 {
        assert!(w.engine(i).roster(&link.k).contains_key(&osis_base::Actor::Thing(a1)), "node {i}: node 1's account left K");
    }
}

// spec/links.md §3 (joiner's leave: K's grant on the target past `until`, judged by the
// node's own clock): as above, but node 1 is cut off from node 0 once it holds the grant, so
// nothing arrives: the `until` passing alone makes node 1's account leave K there.
#[test]
fn a_joiner_leaves_k_by_its_clock_alone() {
    let (mut w, link) = redeemed();
    let a1 = w.node(1).account.unwrap();
    let until = osis_base::Time(w.now().0 + 60_000);
    let grant = osis_schema::core_types::Grant { role: Role::Read, until: Some(until), may_grant: false, retain: false, floor: None, keys: None };
    w.write(0, |e| e.grant(&link.target, link.k, &grant)).unwrap();
    w.advance(1000);
    assert!(w.engine(1).roster(&link.target).contains_key(&osis_base::Actor::Thing(link.k)) && w.engine(1).roster(&link.k).contains_key(&osis_base::Actor::Thing(a1)), "node 1 holds the grant, joined");
    w.partition(0, 1);
    w.advance(120_000);
    assert!(!w.engine(1).roster(&link.k).contains_key(&osis_base::Actor::Thing(a1)), "node 1's account still holds K");
}

// spec/sync-judgement.md §3 (required set: certificates the same at every node),
// spec/links.md §2 (Redeem): a reader through a link key alone logs nothing of its own under K. Node 2
// joins K by node 0's read link, then node 1 redeems it: L's grant to node 1's account is
// deposited and promoted. It verifies at node 2, which does not hold node 1's node thing.
#[test]
fn a_link_keys_promoted_grant_verifies_where_the_redeemers_node_is_not_held() {
    let mut w = three_nodes();
    let p0 = w.node(0).profile.unwrap();
    let link = w.make_link(0, p0, Role::Read);
    w.redeem(2, &link);
    w.run();
    assert_eq!(w.redeem(2, &link), Waiting::Done, "node 2 joined K");
    w.redeem(1, &link);
    w.run();
    assert_eq!(w.redeem(1, &link), Waiting::Done, "node 1 joined K");
    let a1 = w.node(1).account.unwrap();
    let n1 = w.engine(1).tid();
    for i in [0, 2] {
        assert!(w.engine(i).roster(&link.k).contains_key(&osis_base::Actor::Thing(a1)), "node 1's join verified at node {i}");
    }
    assert!(!w.engine(2).closure_holds(&n1), "node 1's node thing is not held at node 2");
}

// spec/links.md §2 (First contact: a node may stop following a link after a time of its
// choosing): node 1 redeems node 0's link while node 0 is unreachable; a restart halfway keeps
// the redeem and its start; at the follow time the redeem is given up: not redeemed, K's unit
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
    assert!(w.node(1).node.redeeming(&link.k), "kept across the restart");
    assert!(w.engine(1).wants(&link.k), "K wanted");
    let before = w.dials(1).work().dials;
    w.advance(FOLLOW_LINK_MS - off - 2);
    assert!(w.node(1).node.redeeming(&link.k), "still redeemed before the follow time from its start");
    assert!(w.dials(1).work().dials > before, "node 0 dialed meanwhile");
    w.advance(2);
    assert!(!w.node(1).node.redeeming(&link.k), "given up at the follow time from its start, woken for it");
    assert!(!w.engine(1).wants(&link.k), "K wanted no more");
    let after = w.dials(1).work().dials;
    w.advance(FOLLOW_LINK_MS);
    assert_eq!(w.dials(1).work().dials, after, "node 0 no longer dialed");
    w.power_off(1);
    w.power_on(1);
    w.advance(1);
    assert!(!w.node(1).node.redeeming(&link.k), "nothing kept");
    // redeeming it again starts again, and with node 0 back it joins
    w.heal();
    assert_eq!(w.redeem(1, &link), Waiting::Pending);
    w.run();
    assert_eq!(w.redeem(1, &link), Waiting::Done, "joined once redeemed again");
}

/// `redeeming(false)` with K's role commits refused at node 1 as they arrive (`Faults::open_fault`), a minute on:
/// the world, the link and when the redeem began.
fn keyset_refused() -> (World, ShareLink, osis_base::Time) {
    let (mut w, link) = redeeming(false);
    let start = w.now();
    let e0 = w.engine(0);
    let cs: Vec<_> = e0.commit_ids().into_iter().filter(|c| e0.header(c).is_some_and(|h| h.kind.is_role() && h.things().contains(&link.k))).collect();
    w.engine(1).core.faults.open_fault = cs.iter().flat_map(|c| w.engine(0).commit_blobs(c).unwrap().to_vec()).collect();
    w.advance(60_000);
    assert_eq!(w.closes, 0, "no step failed");
    assert!(!w.engine(1).opens_key(&link.k), "no key of K is here");
    (w, link, start)
}

// spec/links.md §2 (Redeem): the join is written once K's keys are here; until then the redeem waits with
// the node open (a refused join would close it at every step). Once they come (started again, the node fetches them anew) the redeem
// joins, within the follow time.
#[test]
fn a_redeem_whose_keyset_has_not_come_waits_and_joins_once_it_does() {
    let (mut w, link, start) = keyset_refused();
    assert!(!w.engine(1).redeemable(&link), "no join without K's keyset");
    assert!(w.node(1).node.redeeming(&link.k), "waiting");
    w.power_off(1);
    w.power_on(1);
    let a1 = w.node(1).account.unwrap();
    while !w.engine(1).roster(&link.k).contains_key(&osis_base::Actor::Thing(a1)) && w.step_or_wake() {}
    assert!(w.engine(1).roster(&link.k).contains_key(&osis_base::Actor::Thing(a1)), "joined once the keyset came");
    assert!(w.now().0 - start.0 < osis_sync::types::FOLLOW_LINK_MS, "within the follow time");
    w.run();
}

// spec/links.md §2 (A redeemer not joined: only it stops at its node's follow time): a redeem
// of a K whose keys never come ends at its follow time (fails with `Engine::redeemable` blind to
// them: the redeem tries the join, is refused, and waits for good on what it read).
#[test]
fn a_redeem_whose_keyset_never_comes_ends_at_its_follow_time() {
    let (mut w, link, start) = keyset_refused();
    while w.step_or_wake() {}
    assert!(!w.node(1).node.redeeming(&link.k), "given up");
    assert!(w.now().0 - start.0 >= osis_sync::types::FOLLOW_LINK_MS, "not before its follow time");
}

// spec/links.md §2 (First contact): a sharer that answers within the follow time is joined
// as ever: node 0 back just before it, node 1 joins.
#[test]
fn a_sharer_answering_before_the_follow_time_is_joined() {
    use osis_sync::types::FOLLOW_LINK_MS;
    let (mut w, link) = redeeming(true);
    w.advance(FOLLOW_LINK_MS - 60_000);
    w.heal();
    w.run();
    assert_eq!(w.redeem(1, &link), Waiting::Done, "joined");
    let a1 = w.node(1).account.unwrap();
    assert!(w.engine(0).roster(&link.k).contains_key(&osis_base::Actor::Thing(a1)), "the join held at the sharer");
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
    let a1 = w.node(1).account.unwrap();
    while !w.engine(1).roster(&link.k).contains_key(&osis_base::Actor::Thing(a1)) && w.step_or_wake() {}
    w.partition(0, 1);
    assert!(w.engine(1).role_on(&link.k).is_some(), "joined within the follow time");
    assert!(!w.engine(0).roster(&link.k).contains_key(&osis_base::Actor::Thing(a1)), "the join not at the sharer");
    w.advance(2 * FOLLOW_LINK_MS);
    assert!(w.node(1).node.redeeming(&link.k), "joined, the join not held: followed on");
    assert!(w.store(1).synced(&osis_engine::sync::Unit::thing(link.k)).is_some(), "K's unit followed");
    w.heal();
    w.run();
    assert!(w.engine(0).roster(&link.k).contains_key(&osis_base::Actor::Thing(a1)), "the join held at the sharer");
    assert!(!w.node(1).node.redeeming(&link.k), "forgotten once held");
}

// spec/links.md §2 (Redeem: a redeemer proves L until its grant is held elsewhere), spec/sync-opens.md §4 Naming: two that
// join by one link while apart, each join held by nobody else, meet with no other node: each proves L, which both hold a
// role of, and so gets the other's grant.
#[test]
fn two_that_joined_apart_meet_by_the_links_key() {
    let mut w = three_nodes();
    let (p0, a0) = (w.node(0).profile.unwrap(), w.node(0).account.unwrap());
    let joiners = [1, 2].map(|i| osis_base::Actor::Thing(w.node(i).account.unwrap()));
    w.partition(1, 2);
    let peers = osis_blob::link_peers(w.node(0).key.0, &w.net.map.items(0), &[]);
    let spec = osis_engine::flows::LinkSpec { target: p0, role: Role::Read, until: None, peers, single_use: false };
    let link = w.write(0, |e| e.create_link(&a0, &spec)).unwrap().0;
    for (i, a) in [1, 2].into_iter().zip(joiners) {
        w.redeem(i, &link);
        while !w.engine(i).roster(&link.k).contains_key(&a) && w.step_or_wake() {}
        w.sever(0, i);
        assert!(!w.engine(0).roster(&link.k).contains_key(&a), "node {i}'s join not at the sharer");
    }
    w.power_off(0);
    w.rejoin(1, 2);
    w.discover(1, 2);
    w.advance(60_000);
    for i in [1, 2] {
        let r = w.engine(i).roster(&link.k);
        assert!(joiners.iter().all(|a| r.contains_key(a)), "node {i}: {r:?}");
        assert!(!w.node(i).node.redeeming(&link.k), "its grant is held by the other");
    }
}

// spec/links.md §2 (Redeem: a redeemer keeps the seed until its grant is at a source and
// SHOULD discard it then), spec/links.md §2 Redeeming, spec/sync-store.md §2
// (Unit: every holder of a role on a thing syncs it through its unit):
// node 1 redeems node 0's single-use link; once node 0 holds the join, node 1 forgets the link (L
// acted for no more) and syncs K read through D's strong to it: what node 0 writes
// on K after reaches it. Redeeming the link again, L long gone, is done and writes no second join.
#[test]
fn a_held_join_forgets_the_link_and_k_stays_synced() {
    let mut w = two_nodes();
    let (p0, a0, a1) = (w.node(0).profile.unwrap(), w.node(0).account.unwrap(), w.node(1).account.unwrap());
    let peers = osis_blob::link_peers(w.node(0).key.0, &w.net.map.items(0), &[]);
    let spec = osis_engine::flows::LinkSpec { target: p0, role: Role::Read, until: None, peers, single_use: true };
    let link = w.write(0, |e| e.create_link(&a0, &spec)).unwrap().0;
    assert_eq!(w.redeem(1, &link), Waiting::Pending);
    w.run();
    assert!(w.engine(0).roster(&link.k).contains_key(&osis_base::Actor::Thing(a1)), "the join held at the sharer");
    assert!(!w.node(1).node.redeeming(&link.k), "forgotten once held");
    let s = osis_engine::sync::Unit::thing(link.k);
    assert_eq!((s.tid, w.store(1).synced(&s)), (link.k, Some(osis_engine::sync::Holding::Read)), "K synced read");
    let on_k = w.engine(1).core.on_thing(&link.k).count();
    assert_eq!(w.redeem(1, &link), Waiting::Done, "joined: done");
    w.run();
    assert_eq!(w.engine(1).core.on_thing(&link.k).count(), on_k, "no second join");
    let ak = osis_base::Ak::new("t:reg.0").unwrap();
    w.write(0, |e| {
        let mut m = osis_engine::Mutation::new();
        m.set(link.k, &ak, &osis_base::Value::Int(7)).unwrap();
        e.commit(m).unwrap();
    });
    w.run();
    assert_eq!(w.engine(1).get(&link.k, &ak).unwrap(), Some(osis_base::Value::Int(7)), "K synced after the link");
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
    assert!(!w.node(1).node.redeeming(&link.k), "joined, the link forgotten");
    let hinted = |w: &World| w.dials(1).why(&sharer).contains(&Why::Hint);
    assert!(hinted(&w), "the link's peer kept as a dial hint");
    w.power_off(1);
    w.power_on(1);
    w.run();
    assert!(hinted(&w), "kept across a restart");
    w.write(0, |e| e.lower(&link.target, &osis_engine::flows::Lowering { actor: link.k.into(), new: None, retain: None })).unwrap();
    w.run();
    assert!(!w.engine(1).roster(&link.k).contains_key(&osis_base::Actor::Thing(w.node(1).account.unwrap())), "node 1's account left K");
    assert!(hinted(&w), "kept while its strong names the target");
    // the redeem's strongs, in the account's `holds.0`, go
    let account = w.node(1).account.unwrap();
    w.write(1, |e| {
        let mut m = osis_engine::Mutation::new();
        for t in [link.target, link.k] {
            m.op(account, &osis_schema::core_types::HOLDS, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Remove(osis_base::Value::Strong(t)) })?;
        }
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
    let a = w.node(0).account.unwrap();
    let dial = osis_base::Ak::new("dial.0").unwrap();
    assert_eq!(w.engine(1).get(&a, &dial).unwrap(), w.engine(0).get(&a, &dial).unwrap(), "the account synced with the pairer");
    w.power_off(1);
    w.power_on(1);
    w.run();
    let s = osis_engine::sync::Unit::thing(a);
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
    let a = w.node(0).account.unwrap();
    assert!(!w.node(j).node.redeeming(&a), "the account held, the locator forgotten");
    let hinted = |w: &World| w.dials(j).why(&pairer).contains(&Why::Hint);
    assert!(hinted(&w), "the locator's peer kept as a dial hint");
    w.power_off(j);
    w.power_on(j);
    w.run();
    assert!(hinted(&w), "kept across a restart");
}

// spec/links.md §2 (A redeemer not joined within a time of its node's choosing: a locator to
// the thing its node thing's settings name is followed until held),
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
    let a = w.node(0).account.unwrap();
    let e = w.engine(j);
    assert!(e.closure_holds(&a) && e.role_on(&a) == Some(Role::Admin), "the paired node entered its account");
}

// spec/sync-streams.md §4 (Fill order: an entry opening with a section it cannot open, holding a
// part that counts missing, opens again as that part's thing gains a key),
// spec/links.md §2 (Redeem: wait for K's grant on the target): accounts 1 and 2 join node
// 0's link, so node 0 holds account 1's creation commit from a certificate copy (its keys only)
// and shares K0 with two sources (its pulls fetch every body, none inline). Node 0 then redeems
// node 1's link: the creation commit's blob under K1 opens before the target's secrets are held,
// its section with the target's `created.0` sealed; once the secrets arrive it opens, the record
// lets K1's grant on the target apply, and the join is written.
#[test]
fn a_held_commits_sealed_part_opens_once_its_things_secrets_arrive() {
    let mut w = three_nodes();
    let links: Vec<ShareLink> = (0..2).map(|i| {
        let p = w.node(i).profile.unwrap();
        w.make_link(i, p, Role::Read)
    }).collect();
    for j in [1, 2] {
        w.redeem(j, &links[0]);
        w.run();
    }
    assert_eq!(w.redeem(0, &links[1]), Waiting::Pending);
    w.run();
    let a0 = w.node(0).account.unwrap();
    assert!(w.engine(0).roster(&links[1].target).contains_key(&osis_base::Actor::Thing(links[1].k)), "K1's grant on the target held at node 0");
    assert!(w.engine(1).roster(&links[1].k).contains_key(&osis_base::Actor::Thing(a0)), "node 0's join held at node 1");
}

// spec/sync-judgement.md §2 (Permissions units: a node syncs that of each actor a thing it holds reaches,
// its mint admin's by the record grant), spec/links.md §2 Redeem: node 1 redeems node 0's link to
// its account's profile (which is not public); one redemption gives each the other's current
// keys: node 1 reads the profile, whose mint admin is account 0, and node 0 reads K, which
// account 1 now holds.
#[test]
fn a_link_redeemer_and_its_sharer_hold_each_others_keys() {
    let keys = |w: &mut World, i: usize, a: &osis_base::Tid| w.engine(i).current_keys(a).into_iter().collect::<Vec<_>>();
    let mut w = two_nodes();
    let (p0, a0, a1) = (w.node(0).profile.unwrap(), w.node(0).account.unwrap(), w.node(1).account.unwrap());
    assert!(w.engine(1).current_keys(&a0).is_empty(), "no keys of account 0 at node 1 before");
    let link = w.make_link(0, p0, Role::Read);
    w.redeem(1, &link);
    w.run();
    assert_eq!(w.redeem(1, &link), Waiting::Done);
    for (a, at, of) in [(a0, 1, 0), (a1, 0, 1)] {
        let k = keys(&mut w, of, &a);
        assert!(!k.is_empty());
        assert_eq!(keys(&mut w, at, &a), k, "node {at} holds account {of}'s current keys");
    }
}

// spec/links.md §2 (Redeem: at any node holding K's unit), spec/sync-set.md §2 (the node's
// role: its own things' effective role, through the holders on the way): node 0 makes T and a link
// to it; node 1's account is granted sync on T and on K, and node 1 holds K from its node thing (as
// `chat relay` and its host's `osis hold`), so it keeps K in a blind store; node 2 redeems while it reaches
// node 1 only, and reads T.
#[test]
fn a_link_is_redeemed_at_a_node_keeping_t_and_k_unread() {
    use crate::harness::history::{Gives, world_of, value_ak};
    use osis_crdt::{Op, PathOp};
    use crate::harness::script::*;
    use osis_engine::Mutation;
    use osis_schema::core_types as ct;
    let mut w = world_of(0, 3, 3);
    crate::harness::play(&mut w, &[New(0), Write(0, 0), Grant(0, 0, 1, Gives::Syncs), Run]);
    let t = w.history.things[0].0;
    let link = w.make_link(0, t, Role::Read);
    let a1 = w.node(1).account.unwrap();
    w.told(0, link.k, a1, &grant(Role::Sync)).unwrap();
    let root1 = w.engine(1).tid();
    w.write(1, |e| {
        let mut m = Mutation::new();
        m.op(root1, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(osis_base::Value::Strong(link.k)) }).unwrap();
        e.commit(m).unwrap();
    });
    w.run();
    assert!(w.engine(1).get(&t, &value_ak()).unwrap().is_none(), "node 1 keeps T in a blind store");
    w.partition(0, 2);
    assert_eq!(w.redeem(2, &link), Waiting::Pending);
    w.run();
    let want = w.engine(0).get(&t, &value_ak()).unwrap();
    assert!(want.is_some());
    assert_eq!(w.engine(2).get(&t, &value_ak()).unwrap(), want, "node 2 reads T through node 1");
}

// spec/links.md §4 (Finalized: a sharer node finalizes an expired link once a complete pass
// of K's units ended after `until`): node 0's link expires; with nothing else moving, node 0
// finalizes it at its `until` (the memo clock's wake), and node 1, the joiner, holds the removal.
#[test]
fn an_expired_link_is_finalized_by_its_sharer() {
    let mut w = two_nodes();
    let (p0, a0, a1) = (w.node(0).profile.unwrap(), w.node(0).account.unwrap(), w.node(1).account.unwrap());
    let peers = osis_blob::link_peers(w.node(0).key.0, &w.net.map.items(0), &[]);
    let until = osis_base::Time(w.now().0 + 4 * 3_600_000);
    let spec = osis_engine::flows::LinkSpec { target: p0, role: Role::Read, until: Some(until), peers, single_use: false };
    let link = w.write(0, |e| e.create_link(&a0, &spec)).unwrap().0;
    let l = osis_crypto::KeyActor::from_seed(&link.seed).id();
    assert_eq!(w.redeem(1, &link), Waiting::Pending);
    w.run();
    assert!(w.engine(1).roster(&link.k).contains_key(&osis_base::Actor::Thing(a1)), "joined");
    assert!(w.now() < until && w.engine(0).held_links().unwrap().len() == 1, "not finalized before `until`");
    w.jump(until.0 - w.now().0);
    w.run();
    assert!(w.engine(0).held_links().unwrap().is_empty(), "finalized: the seed thing went");
    for i in [0, 1] {
        let tl = w.engine(i).core.timelines().get(&link.k).cloned().unwrap();
        assert!(tl.edges_at(None).get(&osis_base::Actor::Key(l), &link.k).is_none(), "node {i}: L removed");
    }
}

/// The race flipped by the sharer's finalization (spec/links.md §1 Single use, Finalized;
/// spec/validity.md §1): node 0 has a sibling node 3, which holds the link and goes off. Node 2 redeems node 0's
/// single-use link first, cut off from node 0; node 1 later, its join reaching node 0. Node 0
/// owes the finalization but waits for a complete pass of K's unit, which waits for node 3 (a peer
/// whose record holds it) up to `PASS_WAIT_MS`. Meanwhile node 1, cut off from node 0, hears node
/// 2's join and loses by its view. At the wait's end node 0, holding node 1's join alone,
/// finalizes by its duty (sync's `Life`): its frontier drops node 2's. Then every node but node 3
/// is reachable again, and run to quiet. Node 1 lost its role, but its join may still stand, so
/// it keeps dialing the sharer (`Engine::join_unsettled`). Returns the world, the link, node 1's
/// and node 2's accounts. Built once per process (`fixture_with`).
fn race_flipped() -> (World, ShareLink, osis_base::Tid, osis_base::Tid) {
    let (w, (link, a1, a2)) = fixture_with("links race flipped", race_flip);
    (w, link, a1, a2)
}

fn race_flip() -> (World, (ShareLink, osis_base::Tid, osis_base::Tid)) {
    let mut w = three_nodes();
    w.ears.log.raced = true;
    // node 2 may be told stranded on K and the target (spec/sync-status.md §4) while node 0 is cut off; node 1
    // loses both by its own view until the finalization, and node 2 by it
    w.expect_lost(1);
    w.expect_lost(2);
    w.expect_stranded(2);
    w.pair(0);
    w.run();
    let (p0, a0, a1, a2) = (w.node(0).profile.unwrap(), w.node(0).account.unwrap(), w.node(1).account.unwrap(), w.node(2).account.unwrap());
    let peers = osis_blob::link_peers(w.node(0).key.0, &w.net.map.items(0), &[]);
    let spec = osis_engine::flows::LinkSpec { target: p0, role: Role::Read, until: None, peers, single_use: true };
    w.partition(1, 2);
    w.partition(0, 1);
    let link = w.write(0, |e| e.create_link(&a0, &spec)).unwrap().0;
    w.run();
    assert_eq!(w.engine(3).held_links().unwrap().len(), 1, "node 3 holds the link");
    w.power_off(3);
    w.redeem(2, &link);
    while !w.engine(2).roster(&link.k).contains_key(&osis_base::Actor::Thing(a2)) && w.step_or_wake() {}
    w.sever(0, 2);
    assert!(!w.engine(0).roster(&link.k).contains_key(&osis_base::Actor::Thing(a2)), "node 2's join not at the sharer");
    w.advance(1000);
    w.rejoin(0, 1);
    w.redeem(1, &link);
    w.advance(60_000);
    assert!(w.engine(0).roster(&link.k).contains_key(&osis_base::Actor::Thing(a1)), "node 1's join at the sharer");
    assert_eq!(w.engine(0).held_links().unwrap().len(), 1, "node 0 waits for node 3 before it finalizes");
    w.partition(0, 1);
    w.rejoin(1, 2);
    w.discover(1, 2);
    // by node 1's roster the link's key left, so node 2 proves nothing there and the two do not meet over K: node 1 has
    // node 2's join by another way (issues/two-lacking-each-others-grants-do-not-meet.md)
    let e2 = w.engine(2);
    let of_k = e2.commit_ids().into_iter().filter(|c| e2.header(c).is_some_and(|h| h.kind.is_role() && h.things().contains(&link.k))).collect();
    let shown = e2.shown(&of_k).unwrap();
    w.write(1, |e| e.take_shown(&shown)).unwrap();
    w.advance(60_000);
    assert!(!w.engine(1).roster(&link.k).contains_key(&osis_base::Actor::Thing(a1)), "node 1 lost by its view");
    w.run();
    assert!(w.engine(0).held_links().unwrap().is_empty(), "node 0 finalized at the wait's end: the seed thing went");
    w.heal();
    w.run();
    (w, (link, a1, a2))
}

// spec/links.md §1 (Single use), §2 (First contact), spec/validity.md §1, spec/keys.md §12 (Lost): the
// flipped race's winner, which dropped K's keys and units, its grant void, kept the
// link's peers, so the finalization reaches it; it holds its grant, fetches what it dropped and
// reads K again (`race_flipped`).
#[test]
fn a_single_use_race_flipped_by_the_finalization_reads_again() {
    let (mut w, link, a1, a2) = race_flipped();
    for i in [0, 1] {
        let r = w.engine(i).roster(&link.k);
        assert!(r.contains_key(&osis_base::Actor::Thing(a1)) && !r.contains_key(&osis_base::Actor::Thing(a2)), "node {i}: {r:?}");
    }
    let ak = osis_base::Ak::new("t:reg.0").unwrap();
    w.write(0, |e| {
        let mut m = osis_engine::Mutation::new();
        m.set(link.k, &ak, &osis_base::Value::Int(7)).unwrap();
        e.commit(m).unwrap();
    });
    w.run();
    assert_eq!(w.engine(1).get(&link.k, &ak).unwrap(), Some(osis_base::Value::Int(7)), "the winner reads K");
    assert_eq!(w.engine(2).get(&link.k, &ak).unwrap(), None, "the loser does not");
}

// spec/links.md §1 (Single use), spec/sync-opens.md §6: the flipped race's loser is told the
// finalization that drops its join (`race_flipped`), and acts through K no more.
#[test]
fn a_single_use_race_flipped_by_the_finalization_reaches_its_loser() {
    let (mut w, link, a1, a2) = race_flipped();
    w.advance(3_600_000);
    assert!(w.engine(0).roster(&link.k).contains_key(&osis_base::Actor::Thing(a1)));
    let r = w.engine(2).roster(&link.k);
    assert!(!r.contains_key(&osis_base::Actor::Thing(a2)) && w.engine(2).role_on(&link.k).is_none(), "node 2: {r:?}");
}

