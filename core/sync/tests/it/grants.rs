//! Entering a granted thing over real connections (spec/sync-set.md §2):
//! the grantee holds the thing by a strong, syncs its unit and reads it.

use crate::harness::{World, contacts, fixture_with, grant, hold, make};
use osis_base::{Role, Tid};
use osis_engine::sync::{Holding, Unit};

// spec/links.md §5 Redeeming a locator, spec/sync-store.md §5: a locator's redemption is durable, and the store is
// the truth after a crash. Alice grants Bob read on T and tells him; while Bob's node redeems the
// locator it loses power at one of its next durable writes (its strong among them) and restarts
// in place. It redeems on from what its store holds and reads T, whichever write the crash took.
#[test]
fn a_crash_while_redeeming_still_enters_the_thing() {
    let (mut base, t) = {
        let mut w = contacts();
        let t = make(&mut w, 0);
        give_bob(&mut w, t, Role::Read);
        w.run();
        w.tell(0, t, w.actor(1));
        assert!(w.locating(1, &t) && !w.engine(1).closure_holds(&t), "redeeming");
        (w, t)
    };
    for n in 0..8 {
        let mut w = base.copy();
        w.disk_fault(1, n, crate::harness::DiskFault::Crash);
        w.run();
        assert_eq!(w.closes, 1, "crashed at write {n}");
        assert_eq!(w.value(1, t).as_deref(), Some("v1"), "Bob reads T (crash at write {n})");
    }
}

// spec/sync-opens.md §4 Wanted: a grant needs no telling: Bob, holding T by a strong, wants it, and Alice's
// node names it to him by his role.
#[test]
fn a_grant_is_found_by_a_strong_alone() {
    let mut w = contacts();
    let t = make(&mut w, 0);
    give_bob(&mut w, t, Role::Read);
    w.run();
    assert_eq!(w.engine(1).role_on(&t), None, "Bob holds nothing of T");
    hold(&mut w, 1, t);
    w.run();
    assert_eq!(w.value(1, t).as_deref(), Some("v1"), "Bob reads T");
}

// spec/sync-store.md Properties (a reader gets in at a store): Alice grants Bob read and tells him while Bob's
// node reaches only Carol's node, which keeps T in a blind store; Alice's node goes off. Bob's node names T
// wanted there, is served its kept unit by the grants the store holds, and reads T: no reader of T online.
#[test]
fn a_grantee_gets_in_at_a_store_with_no_reader_online() {
    let mut w = crate::harness::history::world_of(0, 3, 3);
    let t = make(&mut w, 0);
    let (carol, bob) = (w.actor(1), w.actor(2));
    w.told(0, t, carol, Role::Sync);
    w.run();
    hold(&mut w, 1, t);
    w.run();
    hold(&mut w, 2, t);
    w.run();
    let s = Unit::Kept(t);
    assert_eq!(w.store(1).holding(&s), Some(Holding::Kept), "Carol's node keeps T in a blind store");
    // the grant reaches Carol's store; Alice's node goes off as soon as Bob's holds the locator
    w.told(0, t, bob, Role::Read);
    while !w.locating(2, &t) || !w.engine(1).grants(&t).contains_key(&bob) {
        assert!(w.step_or_wake(), "the locator reaches Bob");
    }
    w.power_off(0);
    assert_eq!(w.value(2, t), None, "Bob reads nothing of T yet");
    w.run();
    assert_eq!(w.value(2, t).as_deref(), Some("v1"), "Bob reads T, got in at Carol's store");
}

// notes/sync-driver.md (Failures: only a local fault
// fails a step): Carol's node keeps T in a blind store and takes a role entry as it
// comes on the stream. Each blob of it refused as it is taken (planted, as a
// refusal of a peer's bytes: `Faults::open_fault`) is that entry's alone: her node stays open.
#[test]
fn a_refused_role_entry_at_a_blind_store_leaves_the_node_open() {
    let mut w = crate::harness::history::world_of(0, 2, 2);
    let t = make(&mut w, 0);
    let carol = w.actor(1);
    w.told(0, t, carol, Role::Sync);
    w.run();
    hold(&mut w, 1, t);
    w.run();
    let s = Unit::Kept(t);
    assert_eq!(w.store(1).holding(&s), Some(Holding::Kept), "Carol's node keeps T in a blind store");
    let c = *w.write(0, |e| e.grant(&t, osis_base::ActorId::PUBLIC, &grant(Role::Sync))).unwrap().commits.first().expect("a role commit");
    w.engine(1).core.faults.open_fault = w.engine(0).commit_blobs(&c).unwrap().iter().copied().collect();
    assert!(!w.engine(1).core.faults.open_fault.is_empty(), "its blobs");
    while w.step_or_wake() {}
    assert_eq!(w.closes, 0, "no step failed");
    assert!(!w.engine(1).closed(), "Carol's node open");
    assert!(!w.engine(1).holds_commit(&c), "refused");
    w.power_off(1);
    w.power_on(1);
    w.run();
    assert!(w.engine(1).holds_commit(&c), "taken once nothing refuses it");
}

/// Node 0 grants node 1's account `role` on `t`, telling nobody.
fn give_bob(w: &mut World, t: Tid, role: Role) {
    let bob = w.actor(1);
    w.write(0, |e| e.grant(&t, bob, &grant(role))).unwrap();
}

/// What node 1 holds of `t`'s unit.
fn bobs_holding(w: &mut World, t: Tid) -> Option<Holding> {
    [Unit::Kept(t), Unit::Thing(t)].iter().find_map(|u| w.store(1).holding(u))
}

// spec/permissions.md §2.1: Bob, granted sync on T, revoked, granted read, revoked and granted sync again,
// holding T by a strong and told, keeps T in a blind store. Every transaction of Bob's equals a fresh load of
// his store (`Engine::check_every_tx`), not only an input's end.
#[test]
fn one_granted_and_revoked_in_turn_ends_as_the_last_grant_says() {
    let mut w = contacts();
    w.expect_lost(1);
    w.engine(1).check_every_tx(true);
    let t = make(&mut w, 0);
    for role in [Some(Role::Sync), None, Some(Role::Read), None, Some(Role::Sync)] {
        match role {
            Some(r) => give_bob(&mut w, t, r),
            None => w.lower(0, t, w.actor(1), None),
        }
    }
    hold(&mut w, 1, t);
    w.run();
    w.tell(0, t, w.actor(1));
    w.run();
    assert_eq!(bobs_holding(&mut w, t), Some(Holding::Kept), "Bob keeps T in a blind store");
}

/// Bob's account (nodes 1 and 3) reads Alice's T; Carol (node 2) keeps T in a blind store and is the
/// only node Alice (node 0) meets. Alice took Bob's and Carol's keys shown by hand, so nothing
/// she reads carries Bob's keys but T. Built once per process: the world, T, Bob, node 3.
fn reader_account() -> (World, (Tid, osis_base::ActorId, usize)) {
    fixture_with("grants reader account", || {
        let mut w = World::new(0);
        for _ in 0..3 {
            w.add_node();
        }
        let n3 = w.pair(1);
        w.run();
        let (bob, carol) = (w.actor(1), w.actor(2));
        let t = make(&mut w, 0);
        for (h, role) in [(bob, Role::Read), (carol, Role::Sync)] {
            w.grants(0, t, h, &grant(role)).unwrap();
        }
        w.run();
        w.tell(0, t, bob);
        w.tell(0, t, carol);
        for i in [1, 2] {
            hold(&mut w, i, t);
            w.run();
        }
        // Bob finds Carol by her profile: neither writes T, so its dial list names neither
        let l = w.make_link(2, w.node(2).account.unwrap().profile, Role::Read);
        w.redeem(1, &l);
        w.run();
        assert_eq!(w.value(n3, t).as_deref(), Some("v1"), "Bob's second node reads T");
        w.partition(0, 1);
        w.partition(0, n3);
        (w, (t, bob, n3))
    })
}

/// The keys of `t` node `i` opens.
fn keys(w: &mut World, i: usize, t: &Tid) -> std::collections::BTreeSet<osis_base::KeyId> {
    w.engine(i).unit_keys(t)
}

// spec/keys.md §5 (When: a revoke and its rotation are one role commit, a self-revoke carries none, so the next node that may
// rotate makes it), spec/actors.md §8: node 3 goes from Bob's account, revoked by his node 1 or leaving by itself, meeting only
// that. Bob's actor gets new keys, which reach T's readers in its key unit; Alice, meeting only Carol's store, takes them,
// rotates T before she writes and seals to Bob's new key: Bob reads what she writes, node 3 holds none of T's keys since, and
// Bob is never stranded.
#[test]
fn a_node_gone_from_a_reader_reaches_the_writer_as_its_new_key() {
    for by_itself in [false, true] {
        let (mut w, (t, _, n3)) = reader_account();
        w.expect_lost(3);
        let before = keys(&mut w, 0, &t);
        let (node3, account) = (w.engine(n3).node_actor(), w.node(1).account.unwrap().thing);
        w.partition(2, n3);
        w.lower(if by_itself { n3 } else { 1 }, account, node3, None);
        if by_itself {
            w.run();
        }
        w.partition(1, n3);
        w.run();
        w.set_value(0, t, "after");
        w.run();
        assert_eq!(w.value(1, t).as_deref(), Some("after"), "by itself {by_itself}: Bob reads what came after");
        let new: std::collections::BTreeSet<_> = keys(&mut w, 0, &t).difference(&before).copied().collect();
        assert!(!new.is_empty(), "by itself {by_itself}: Alice rotated T");
        assert!(keys(&mut w, n3, &t).is_disjoint(&new), "by itself {by_itself}: node 3 opens nothing new");
        assert!(w.engine(1).stranded(&t).is_none(), "by itself {by_itself}: Bob is not stranded");
    }
}

// A store failure at the old node's first write of a pairing (failed,
// unsynced, or a power loss), closing it, fails its part, and the pairing tried again
// makes the new node a node of the account once it enters the account at the old node. Every
// write of the pairing's own transaction: osis-engine `a_failed_pairing_keeps_no_seed_of_its_rotation`.
#[test]
fn a_pairing_hit_by_a_store_failure_pairs_when_tried_again() {
    for f in [crate::harness::DiskFault::Fail, crate::harness::DiskFault::Unsynced, crate::harness::DiskFault::Crash] {
        let mut w = crate::harness::two_nodes();
        let account = w.node(0).account;
        w.disk_fault(0, 0, f);
        let n = w.pair(0);
        w.run();
        assert!(w.store_faults(0).writes() > 0, "{f:?}: the planned write came");
        assert_eq!(w.engine(n).settings_named().unwrap(), account.map(|a| a.thing), "{f:?}");
        assert!(w.engine(0).grants(&account.unwrap().thing).contains_key(&w.engine(n).node_actor()), "{f:?}: granted");
    }
}
