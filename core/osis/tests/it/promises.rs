//! Promise tests (notes/test-design.md, The world): each names the promise it shows in a
//! `// promise: <id>` line (notes/promises.md); `tools/promises.py` lists them by promise.

use crate::world::{World, driver};
use osis::internals::core_types::NotificationKind as N;
use osis::{GrantOpts, Role, Tid, Value};
use std::collections::BTreeSet;

// promise: convergence, one-aspect-per-key
// Nodes apart write the same aspect and others; once they exchange what they hold, every
// holder reads alike, also one that restarted meanwhile, and lists the key written twice once.
#[test]
fn writes_made_apart_read_alike_once_exchanged() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Write, Role::Read]);
    w.quiet();
    w.online(1, false);
    let (a, b) = (w.write(0, t, 0).unwrap(), w.write(1, t, 0).unwrap());
    w.write(1, t, 1).unwrap();
    w.restart(2);
    w.quiet();
    w.check();
    let read = w.read(2, t, 0);
    assert!(read == Some(a) || read == Some(b), "one of the two writes wins: {read:?}");
    assert!(w.read(2, t, 1).is_some(), "the write apart arrives");
    let listed = w.db(2).aspects(t).unwrap();
    assert_eq!(listed.iter().filter(|a| a.as_str() == crate::world::ASPECTS[0]).count(), 1, "{listed:?}");
}

// promise: no-taking-back
// A removed reader reads nothing written after its removal by a writer that received it,
// though the reader was offline when it was removed.
#[test]
fn a_removed_reader_reads_nothing_written_after() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Write, Role::Read]);
    let before = w.write(0, t, 0).unwrap();
    w.quiet();
    assert_eq!(w.read(2, t, 0), Some(before));
    w.online(2, false);
    w.remove(0, t, 2).unwrap();
    w.run();
    w.write(0, t, 0).unwrap();
    w.write(1, t, 1).unwrap();
    w.quiet();
    w.check();
    assert!(!w.log.after_removal.is_empty(), "the check judges both writes");
}

// promise: crdt-ops
// A value written over by a node that read it never comes back, though a node holding it
// was away for the overwrite and returns.
#[test]
fn a_value_written_over_stays_gone() {
    let (mut w, t) = World::sharing(28, 2, &[Role::Write]);
    let old = w.write(1, t, 0).unwrap();
    w.quiet();
    w.online(1, false);
    w.write(0, t, 0).unwrap();
    w.clear(0, t, 1).unwrap();
    w.restart(1);
    w.quiet();
    w.check();
    assert!(w.log.superseded.contains(&(t, 0, old)));
}

// promise: crdt-ops
// The admin removes a writer, away, and grants it write again; the writer, not having heard, writes over a value, stamped
// before the removal. That write is dropped, and the new grant does not bring it back (spec/validity.md §2.3): the value it
// replaced reads on. What the writer writes once it has heard counts.
#[test]
fn a_new_grant_brings_back_no_write_a_removal_dropped() {
    let mut w = World::new(28, 2);
    let t = w.mint(1).unwrap();
    let old = w.write(1, t, 0).unwrap();
    w.share(1, t, 0, Role::Write).unwrap();
    w.quiet();
    w.online(0, false);
    w.skew(0, -60_000);
    w.remove(1, t, 0).unwrap();
    w.grant(1, t, 0, Role::Write, GrantOpts::default()).unwrap();
    w.write(0, t, 0).unwrap();
    w.quiet();
    w.check();
    assert_eq!([0, 1].map(|i| w.read(i, t, 0)), [Some(old); 2]);
    let v = w.write(0, t, 0).unwrap();
    w.quiet();
    w.check();
    assert_eq!([0, 1].map(|i| w.read(i, t, 0)), [Some(v); 2]);
}

// promise: wrong-clock
// A node whose clock runs six hours ahead (past `MAX_DRIFT_MS`, and past what a quiet's runs move
// the clock) writes: the others wait for that
// write until their clocks reach it, and meanwhile their own writes reach everyone at once.
#[test]
fn a_clock_far_ahead_delays_only_its_own_writes() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Write, Role::Read]);
    w.skew(1, 6 * 3_600_000);
    let ahead = w.write(1, t, 0).unwrap();
    let own = w.write(0, t, 1).unwrap();
    w.quiet();
    assert_eq!((w.read(1, t, 1), w.read(2, t, 1)), (Some(own), Some(own)), "an honest clock's write reaches everyone");
    assert_eq!(w.read(2, t, 0), None, "the write from ahead waits");
    w.net.advance(6 * 3_600_000);
    w.quiet();
    w.check();
    assert_eq!(w.read(2, t, 0), Some(ahead), "and arrives once the clocks reach it");
}

// promise: availability-only, blind-store-only-copy, roles-nest
// A reader whose admin is away syncs through a node keeping the thing in a blind store, which reads
// nothing of it; neither may write.
#[test]
fn a_reader_reads_through_a_node_keeping_it_in_a_blind_store() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Sync, Role::Read]);
    w.quiet();
    w.online(2, false);
    let v = w.write(0, t, 0).unwrap();
    w.run();
    w.online(0, false);
    w.online(2, true);
    w.run();
    assert_eq!(w.read(2, t, 0), Some(v), "through the blind store");
    assert_eq!(w.read(1, t, 0), None, "the blind store reads nothing");
    assert!(w.write(1, t, 1).is_err() && w.write(2, t, 1).is_err(), "sync and read do not write");
    w.quiet();
    w.check();
}

// promise: no-taking-back
// A reader lowered to sync keeps receiving the thing, in a blind store: no key it held as
// a reader, or holds now, opens an entry any node holds that the admin or a writer wrote after
// (spec/keys.md §4, §5). No read shows it: an honest node reads by its role.
// Fails with no rotation at all (the departure's, the duty's and the refusal to encrypt where
// blocked planted off); with the departure's alone off, the blind store receives nothing new.
#[test]
fn a_reader_lowered_to_sync_opens_nothing_written_after() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Write, Role::Read]);
    w.write(0, t, 0).unwrap();
    w.quiet();
    let mut secrets = w.read_secrets(2, t);
    w.lower(0, t, 2, Some(Role::Sync)).unwrap();
    w.quiet();
    let opened = |w: &World, secrets: &[_]| (0..3).map(|i| w.opened_by(i, t, secrets)).fold((BTreeSet::new(), BTreeSet::new()), |(h, o), (x, y)| (&h | &x, &o | &y));
    let (held, before) = opened(&w, &secrets);
    let kept = w.opened_by(2, t, &[]).0;
    w.write(0, t, 0).unwrap();
    w.write(1, t, 1).unwrap();
    w.quiet();
    w.check();
    secrets.extend(w.read_secrets(2, t));
    let (now, after) = opened(&w, &secrets);
    assert!(now.difference(&held).count() >= 2, "both writes are held");
    assert!(after.is_subset(&before), "node 2 opens {} entries written after its lowering", after.difference(&before).count());
    assert!(w.opened_by(2, t, &[]).0.difference(&kept).count() >= 2, "the blind store receives both writes");
}

// promise: deleted-stays-deleted
// A writer writes a marked value beside a kept one in one commit; the admin, which read both,
// purges the aspect of the marked one. Once all is exchanged an attacker holding any node's
// device (every row and blob it was given since, opened with what it yields now) recovers the
// kept value and never the purged one (spec/crypto.md, Deleted stays deleted).
#[test]
fn a_purged_value_is_recovered_from_no_device() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Write, Role::Read]);
    w.quiet();
    for i in 0..3 {
        w.record(i);
    }
    let (gone, kept) = (crate::common::untyped("w:p.0"), crate::common::untyped("w:k.0"));
    let (purged, stays) = (format!("PURGED-MARK-71c2{}", "x".repeat(300)), format!("KEPT-MARK-0e9d4{}", "x".repeat(300)));
    crate::common::TestWrites::commit_with(w.db(1), |x| {
        x.at(t, gone.clone()).set(&Value::Str(purged.clone()))?;
        x.at(t, kept.clone()).set(&Value::Str(stays.clone()))
    })
    .unwrap();
    w.quiet();
    assert_eq!(w.db(0).at(t, gone.clone()).get().unwrap(), Some(Value::Str(purged.clone())), "the admin read it");
    crate::common::TestWrites::commit_with(w.db(0), |x| x.at(t, gone.clone()).purge(osis::Purge::All)).unwrap();
    w.quiet();
    w.check();
    for i in 0..3 {
        let found = w.forensic(i);
        let found = |m: &str| found.iter().any(|p| p.windows(16).any(|x| x == &m.as_bytes()[..16]));
        assert!(found(&stays), "node {i}: the attack finds the kept value");
        assert!(!found(&purged), "node {i}: the purged value recovered");
        assert_eq!(w.db(i).at(t, kept.clone()).get().unwrap(), Some(Value::Str(stays.clone())), "node {i}");
    }
}

// promise: offline-returns
// A node loses power with a write no other node has: it starts again on its store, and the
// write reaches the others.
#[test]
fn a_write_outlives_a_power_loss_and_converges() {
    let (mut w, t) = World::sharing(28, 2, &[Role::Write]);
    w.online(1, false);
    let v = w.write(1, t, 1).unwrap();
    w.power_loss(1);
    w.quiet();
    w.check();
    assert_eq!(w.read(0, t, 1), Some(v));
}

// promise: offline-returns
// A node's device fails in the middle of an exchange, at one of its first durable writes there
// (spec/sync-store.md §5; notes/local-store.md, Failed writes): its power goes, a write fails, or a
// sync fails. The node closes, the others go on, it starts again on its store, and all converge.
// The driver's `Device` steps draw the rest.
#[test]
fn a_device_failing_mid_exchange_closes_its_node_and_converges() {
    use osis::internals::Fault;
    for (n, fault) in [(0, Fault::Crash), (1, Fault::Fail), (2, Fault::Unsynced)] {
        let mut w = World::new(28, 2);
        let t = w.mint(0).unwrap();
        w.share(0, t, 1, Role::Write).unwrap();
        let v = w.write(0, t, 0).unwrap();
        w.run_failing(1, n, fault);
        assert_eq!(w.log.failed_writes, 1, "{fault:?} at write {n}: the run reached it");
        let u = w.write(1, t, 1).unwrap();
        w.quiet();
        w.check();
        assert_eq!((w.read(1, t, 0), w.read(0, t, 1)), (Some(v), Some(u)), "{fault:?} at write {n}");
    }
}

// promise: convergence, reader-learns-only-what-it-may, no-taking-back, crdt-ops, common-synced, forks-permanent
// The random driver over any history (notes/test-design.md, The world): every quiet checks the
// promises `World::check` names, and every node's end checks run at its close (debug builds).
// Seeds: OSIS_WORLD_START, OSIS_WORLD_SEEDS (default 0..16; 0..160 under OSIS_FULL=1).
#[test]
#[ignore = "property"]
fn promises_hold_of_any_history_plain() {
    let seeds = osis::internals::base::testenv::Seeds::from_env("OSIS_WORLD_START", "OSIS_WORLD_SEEDS", osis::internals::base::testenv::large(0..160));
    let reached = seeds.run("promises_hold_of_any_history_plain", |s| format!("OSIS_WORLD_START={s} OSIS_WORLD_SEEDS=1"), |s| driver::history(s, driver::nodes(s), 120));
    assert!(reached.contains(&true), "no history wrote over a value and after a removal: the driver draws neither");
}

// spec/links.md §5 (Redeeming a locator): a locator of a thing the node holds already is redeemed at once, and its
// peers are asked then too, one whose connection closed sharing nothing among them: a new grant waiting there may be
// what it was handed for.
#[test]
fn a_locator_of_a_held_thing_asks_its_peers() {
    let mut w = World::strangers(28, 2);
    let t = w.mint(1).unwrap();
    w.share(1, t, 0, Role::Read).unwrap();
    let link = w.db(0).locator(t).unwrap();
    let me = w.party(1);
    let redeem = |w: &World| assert_eq!(w.net.drive(w.db(1).clone().redeem(&link, me)).0.unwrap(), t);
    redeem(&w);
    w.remove(1, t, 0).unwrap();
    w.run();
    w.run();
    let ups = |w: &World| w.net.ups(w.nodes[1].fab_index());
    let was = ups(&w);
    redeem(&w);
    while w.net.step() {}
    assert_eq!(ups(&w), was + 1);
}

// The world's word on a node without a key (`World::may_strand`): a reader that hears of a removal from the one
// removed, which has no seal for it, the remover then going, is told that one left it stranded, and reads on once
// it is back.
#[test]
fn a_reader_whose_seal_went_with_its_writer_is_stranded_until_it_is_back() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Read, Role::Read]);
    w.quiet();
    w.hold(0, 43, Some(t));
    w.remove(0, t, 2).unwrap();
    while osis::internals::with_engine(w.db(1), |e| e.keys_stand(&t)).1 > 0 {
        assert!(w.net.step(), "the one removed tells of its removal");
    }
    w.online(0, false);
    // an hour each: the pass it asks for the seal through, and the one after
    (0..3).for_each(|_| w.run());
    let told = |w: &World| crate::common::notified(w.db(1)).iter().filter(|k| matches!(&k.0, N::Stranded(x) if x.by == [osis::Weak(w.party(0))].into())).count();
    assert_eq!(told(&w), 1);
    w.quiet();
    let v = w.write(0, t, 0).unwrap();
    w.quiet();
    w.check();
    assert_eq!((w.read(1, t, 0), told(&w)), (Some(v), 1));
}

// By hand: the script a failing world history printed (`OSIS_WORLD_SCRIPT`, as printed, parsed
// by `driver::parse`) played on its seed's world (`OSIS_WORLD_START`), then quiet and checked;
// `OSIS_WORLD_DUMP=1` prints each node's `World::dump` after each step.
#[test]
#[ignore = "by hand"]
fn replay_a_world_script_by_hand() {
    use osis::internals::base::testenv;
    let seed = testenv::u64_var("OSIS_WORLD_START").expect("OSIS_WORLD_START: the seed");
    let steps = driver::parse(&testenv::str_var("OSIS_WORLD_SCRIPT").expect("OSIS_WORLD_SCRIPT: the script"));
    let dump = testenv::u64_var("OSIS_WORLD_DUMP") == Some(1);
    let mut w = driver::world(seed, driver::nodes(seed));
    for (k, s) in steps.iter().enumerate() {
        driver::play(&mut w, s);
        if dump {
            eprintln!("step {k}: {s:?}");
            for i in 0..w.nodes.len() {
                eprint!("{}", w.dump(i));
            }
        }
    }
    w.quiet();
    w.check();
}


// promise: common-synced
// A reader removed and granted again, told by a locator as the first time, reads the thing's
// current value again.
#[test]
fn a_reader_granted_again_reads_by_a_locator() {
    let mut w = World::new(28, 2);
    let t = w.mint(1).unwrap();
    let v = w.write(1, t, 0).unwrap();
    w.share(1, t, 0, Role::Read).unwrap();
    w.remove(1, t, 0).unwrap();
    w.run();
    assert_eq!(w.read(0, t, 0), None, "removed");
    w.share(1, t, 0, Role::Read).unwrap();
    w.quiet();
    assert_eq!(w.read(0, t, 0), Some(v));
}

// promise: deletion-binds
// The admin, away, removes a writer whose last write a reader already holds, and clears what all
// had read. Once the removal arrives, no other node reads that write or the cleared value.
#[test]
fn a_removal_and_a_clear_bind_every_node_receiving_them() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Write, Role::Read]);
    w.write(0, t, 0).unwrap();
    w.quiet();
    w.online(0, false);
    let late = w.write(1, t, 1).unwrap();
    w.run();
    assert_eq!(w.read(2, t, 1), Some(late), "the reader holds the write before the removal");
    w.remove(0, t, 1).unwrap();
    w.clear(0, t, 0).unwrap();
    w.quiet();
    w.check();
    for i in [0, 2] {
        assert_eq!((w.read(i, t, 0), w.read(i, t, 1)), (None, None), "node {i} reads the cleared value or the removed writer's {late}");
    }
}

// A join to a sharer already connected waits on no timer: node 1, holding t in a blind store
// from node 0, redeems node 0's locator of u at once (`ManualNet::drive`: no simulated time).
#[test]
fn a_second_join_from_a_connected_sharer_waits_on_no_timer() {
    let mut w = World::new(28, 2);
    let (t, u) = (w.mint(0).unwrap(), w.mint(0).unwrap());
    w.share(0, t, 1, Role::Sync).unwrap();
    w.grant(0, u, 1, Role::Read, GrantOpts::default()).unwrap();
    let link = w.db(0).locator(u).unwrap();
    let db = w.db(1).clone();
    let (r, ms) = w.net.drive(db.redeem(&link, w.party(1)));
    assert!(r.is_ok() && ms == 0, "{r:?} in {ms} ms");
}

// spec/sync-status.md §3, spec/sync-opens.md §4 (Finding): an admin that removed a reader and
// lowered a writer to sync while away, back, is synced on the thing within a redial pause: the
// store keeping it in a blind store holds its commits, and the removed reader, hearing its
// removal between its size and its list, lists no kept unit it stopped syncing (else the admin
// joins it there until the connection stalls).
#[test]
fn an_admin_back_from_removing_away_is_synced_within_a_redial() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Read, Role::Write]);
    w.quiet();
    w.online(0, false);
    w.remove(0, t, 1).unwrap();
    w.lower(0, t, 2, Some(Role::Sync)).unwrap();
    w.online(0, true);
    let db = w.db(0).clone();
    let (r, ms) = w.net.drive(db.wait_synced(osis::SyncScope::Thing(t)));
    assert!(r.is_ok() && ms <= osis::internals::REDIAL_MS, "{r:?} in {ms} ms");
}

// spec/sync-status.md §2 (what no other node may hold): a writer whose thing's only other holder
// keeps it in a blind store is synced on it once the store holds the write in the kept unit: no
// node could hold it in the thing unit, which the store follows for its role entries alone.
#[test]
fn a_writer_is_synced_on_a_thing_only_a_blind_store_also_holds() {
    let (mut w, t) = World::sharing(28, 2, &[Role::Sync]);
    w.quiet();
    w.write(0, t, 0).unwrap();
    let db = w.db(0).clone();
    let (r, ms) = w.net.drive(db.wait_synced(osis::SyncScope::Thing(t)));
    assert!(r.is_ok() && ms == 0, "{r:?} in {ms} ms");
}

// promise: offline-operations, no-coordinator
// A node with no peer online mints, grants, writes, clears, makes a locator, removes a reader and
// lowers a writer to sync; once its peers are reached, each reads what was done.
#[test]
fn every_operation_completes_with_no_peer_online() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Read, Role::Write]);
    w.quiet();
    w.online(0, false);
    let u = w.mint(0).unwrap();
    w.grant(0, u, 1, Role::Write, GrantOpts::default()).unwrap();
    let v = w.write(0, u, 0).unwrap();
    w.write(0, u, 1).unwrap();
    w.clear(0, u, 1).unwrap();
    w.db(0).locator(u).unwrap();
    w.remove(0, t, 1).unwrap();
    w.lower(0, t, 2, Some(Role::Sync)).unwrap();
    let after = w.write(0, t, 0).unwrap();
    w.run();
    w.online(0, true);
    w.hand(0, u, 1).unwrap();
    w.quiet();
    w.check();
    assert_eq!((w.read(1, u, 0), w.read(1, u, 1)), (Some(v), None));
    assert_eq!((w.read(1, t, 0), w.read(2, t, 0)), (None, None), "neither reads {after}, written after");
    assert!(w.grant(2, t, 1, Role::Read, GrantOpts::default()).is_err(), "node 2 lost write");
}

// promise: no-designated-node
// The admin that minted a thing goes away for good; its writers keep syncing with each other.
#[test]
fn writers_sync_with_their_admin_gone() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Write, Role::Write]);
    w.quiet();
    w.online(0, false);
    let (a, b) = (w.write(1, t, 0).unwrap(), w.write(2, t, 1).unwrap());
    w.run();
    assert_eq!((w.read(1, t, 1), w.read(2, t, 0)), (Some(b), Some(a)));
    w.quiet();
    w.check();
}

// promise: lost-message-rereads
// Writes cross while a message to one end or the other is lost each time, the connection cut.
// Read after every delivery, no node reads a value never written, loses a value it read, or reads
// again a value it moved past; at quiet both read alike.
#[test]
fn lost_messages_cost_no_wrong_view() {
    let (mut w, t) = World::sharing(28, 2, &[Role::Write]);
    w.quiet();
    // per node and aspect, the values read so far, in order
    let mut seen = [[Vec::<i64>::new(), Vec::new()], [Vec::new(), Vec::new()]];
    let mut last = 0;
    let ups = w.net.ups(w.nodes[0].fab_index());
    for k in 0..6 {
        last = w.write(k % 2, t, k / 3).unwrap();
        w.net.lose_next_bytes_to(w.nodes[(k + 1) % 2].fab_index());
        loop {
            for (i, node) in seen.iter_mut().enumerate() {
                for (a, s) in node.iter_mut().enumerate() {
                    let v = w.read(i, t, a);
                    match v {
                        None => assert!(s.is_empty(), "node {i} lost {} after reading {s:?}", crate::world::ASPECTS[a]),
                        Some(v) if s.last() == Some(&v) => {}
                        Some(v) => {
                            assert!(w.log.writes.contains_key(&(t, a, v)), "node {i} reads {v}, never written");
                            assert!(!s.contains(&v), "node {i} reads {v} again after {s:?}");
                            s.push(v);
                        }
                    }
                }
            }
            if !w.net.step() {
                break;
            }
        }
        w.run();
    }
    assert!(w.net.ups(w.nodes[0].fab_index()) - ups >= 6, "each loss cut a connection, dialed again");
    w.quiet();
    w.check();
    assert_eq!((w.read(0, t, 1), w.read(1, t, 1)), (Some(last), Some(last)));
}

// promise: may-grant
// A reader granted read with may_grant grants a third node read, which reads; write, above its
// own role, it may not grant.
#[test]
fn a_holder_may_grant_up_to_its_own_role() {
    let mut w = World::new(28, 3);
    let t = w.mint(0).unwrap();
    let v = w.write(0, t, 0).unwrap();
    w.grant(0, t, 1, Role::Read, GrantOpts { may_grant: true, ..Default::default() }).unwrap();
    w.hand(0, t, 1).unwrap();
    w.quiet();
    assert!(w.grant(1, t, 2, Role::Write, GrantOpts::default()).is_err(), "write is above node 1's role");
    w.grant(1, t, 2, Role::Read, GrantOpts::default()).unwrap();
    w.hand(1, t, 2).unwrap();
    w.quiet();
    w.check();
    assert_eq!(w.read(2, t, 0), Some(v));
}

// promise: common-synced
// Two admins apart: node 0 grants node 2 read while node 1 removes node 3, a rotation the grant
// does not seal to node 2. Once they meet, an admin re-seals node 1's key to node 2, and node 2
// reads what node 1 writes under it (spec/keys.md §6; fails with re-seals off).
#[test]
fn a_grant_raced_by_a_rotation_reads_once_resealed() {
    let mut w = World::new(28, 4);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Admin).unwrap();
    w.share(0, t, 3, Role::Read).unwrap();
    w.quiet();
    w.online(1, false);
    w.remove(1, t, 3).unwrap();
    // stranded at node 1's key until re-sealed
    w.expect(2, move |k| matches!(k, N::Stranded(x) if x.thing.0 == t));
    w.share(0, t, 2, Role::Read).unwrap();
    w.quiet();
    let v = w.write(1, t, 0).unwrap();
    w.quiet();
    w.check();
    assert_eq!(w.read(2, t, 0), Some(v));
}

// promise: close-leaks
// A reader is removed, then a stranger to it is granted write: once all is exchanged the
// stranger holds no commit it cannot judge (spec/commits.md §4).
#[test]
fn a_removed_readers_commits_leave_no_stranger_pending() {
    let mut w = World::strangers(17, 3);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Read).unwrap();
    w.remove(0, t, 1).unwrap();
    w.share(0, t, 2, Role::Write).unwrap();
    w.quiet();
    w.check();
}

// promise: close-leaks
// A writer is removed and goes offline, then a stranger to it is granted sync: once all is
// exchanged the stranger holds no commit it cannot judge (spec/commits.md §4).
#[test]
fn a_removed_writers_commits_leave_no_blind_stranger_pending() {
    let mut w = World::strangers(89, 4);
    let t = w.mint(1).unwrap();
    w.share(1, t, 0, Role::Write).unwrap();
    w.remove(1, t, 0).unwrap();
    w.online(0, false);
    w.share(1, t, 3, Role::Sync).unwrap();
    w.quiet();
    assert_eq!(osis::internals::with_engine(w.db(3), |e| e.pending()), vec![], "node 3 pends");
    w.check();
}

// promise: commit-whole, commit-any-parts
// One commit writes two aspects on each of three things. A reader of all three, read after every
// delivery, reads all six values or none; a reader of one reads its parts, and the parts on a
// thing it starts holding later join then.
#[test]
fn a_commit_on_several_things_applies_whole() {
    let mut w = World::new(28, 3);
    let ts: Vec<Tid> = (0..3).map(|_| w.mint(0).unwrap()).collect();
    for &t in &ts {
        w.share(0, t, 1, Role::Read).unwrap();
    }
    w.share(0, ts[0], 2, Role::Read).unwrap();
    w.quiet();
    let at: Vec<(Tid, usize)> = ts.iter().flat_map(|t| [(*t, 0), (*t, 1)]).collect();
    let vs = w.write_all(0, &at).unwrap();
    loop {
        let n = at.iter().filter(|(t, k)| w.read(1, *t, *k).is_some()).count();
        assert!(n == 0 || n == at.len(), "node 1 reads {n} of {} parts", at.len());
        if !w.net.step() {
            break;
        }
    }
    w.quiet();
    w.check();
    assert_eq!(at.iter().map(|(t, k)| w.read(1, *t, *k).unwrap()).collect::<Vec<_>>(), vs);
    assert_eq!((w.read(2, ts[0], 0), w.read(2, ts[1], 0)), (Some(vs[0]), None));
    w.share(0, ts[1], 2, Role::Read).unwrap();
    w.quiet();
    assert_eq!(w.read(2, ts[1], 1), Some(vs[3]), "a part on a thing held later joins");
}

// promise: part-authorized
// A writer on two things writes both in one commit while the admin, apart, removes it from one:
// once all is exchanged the part on the other stands at every reader, the part on the thing it
// was removed from at none, though a reader held the commit before the removal arrived.
#[test]
fn a_removal_from_one_thing_takes_only_that_part() {
    let mut w = World::new(28, 3);
    let (t, u) = (w.mint(0).unwrap(), w.mint(0).unwrap());
    for x in [t, u] {
        w.share(0, x, 1, Role::Write).unwrap();
        w.share(0, x, 2, Role::Read).unwrap();
    }
    w.quiet();
    w.online(0, false);
    let vs = w.write_all(1, &[(t, 0), (u, 0)]).unwrap();
    w.run();
    assert_eq!(w.read(2, u, 0), Some(vs[1]), "the reader holds the commit");
    w.remove(0, u, 1).unwrap();
    w.quiet();
    w.check();
    for i in [0, 2] {
        assert_eq!((w.read(i, t, 0), w.read(i, u, 0)), (Some(vs[0]), None), "node {i}");
    }
}

/// Node `i` writes `to` (none: removes it) at an aspect of `t`.
fn refer(w: &World, i: usize, t: Tid, to: Option<Value>) {
    let k = crate::common::untyped("w:r.0");
    crate::common::TestWrites::commit_with(w.db(i), |x| match &to {
        Some(v) => x.at(t, k.clone()).set(v),
        None => x.at(t, k.clone()).remove(),
    })
    .unwrap();
}

// promise: strong-ref, weak-ref, closure-synced, closure-collected
// Thing t holds read on u, so t's readers may read u; node 1 reads t. A weak to u at t brings node
// 1 nothing of u; a strong in its place brings u, which it then syncs; a weak in the strong's place
// again, u leaves node 1's node closure and is collected. (u is outside the log: it has no model
// of roles through things.)
#[test]
fn a_strong_holds_its_target_and_a_weak_nothing() {
    let mut w = World::new(28, 2);
    let me = w.party(0);
    // t holds a role, so an actor: minted as `mint` does, logged by hand
    let (t, u) = crate::common::TestWrites::commit_with(w.db(0), |x| {
        let (t, u) = (x.create_actor(me)?, x.create(me, None)?);
        x.hold(me, t)?;
        x.hold(me, u)?;
        Ok((t, u))
    })
    .unwrap();
    w.log.things.push((t, 0));
    w.log.roles.entry(t).or_default().insert(0, Role::Admin);
    w.db(0).grant(u, t, Role::Read, GrantOpts::default()).unwrap();
    w.share(0, t, 1, Role::Read).unwrap();
    let k = crate::world::key(0);
    let write = |w: &World, v: i64| crate::common::TestWrites::commit_with(w.db(0), |x| x.at(u, k.clone()).set(&Value::Int(v))).unwrap();
    let read = |w: &World| match w.db(1).at(u, k.clone()).get() {
        Ok(Some(Value::Int(v))) => Some(v),
        Ok(None) | Err(osis::Error::UnknownThing { .. } | osis::Error::Permission { .. }) => None,
        other => panic!("node 1 reads {other:?}"),
    };
    write(&w, 1);
    refer(&w, 0, t, Some(Value::Weak(u)));
    w.quiet();
    assert_eq!(read(&w), None, "a weak brings nothing");
    refer(&w, 0, t, Some(Value::Strong(u)));
    w.quiet();
    assert_eq!(read(&w), Some(1), "a strong brings its target");
    write(&w, 2);
    w.quiet();
    w.check();
    assert_eq!(read(&w), Some(2), "and syncs it");
    refer(&w, 0, t, Some(Value::Weak(u)));
    w.quiet();
    assert_eq!(read(&w), None, "out of the closure: collected");
}

// promise: strong-ref
// Node 1 reads t and is granted read on u, never told of u; t holds a strong to u: node 1 syncs u.
#[test]
fn a_strong_to_a_granted_thing_syncs_it() {
    let mut w = World::new(28, 2);
    let (t, u) = (w.mint(0).unwrap(), w.mint(0).unwrap());
    w.share(0, t, 1, Role::Read).unwrap();
    w.grant(0, u, 1, Role::Read, GrantOpts::default()).unwrap();
    let v = w.write(0, u, 0).unwrap();
    refer(&w, 0, t, Some(Value::Strong(u)));
    w.quiet();
    assert_eq!(w.db(1).at(u, crate::world::key(0)).get().ok().flatten(), Some(Value::Int(v)));
}

/// The typed aspects `nested_edits_merge_and_a_removed_entry_stays_gone` and `ephemeral_writes_converge` write.
const MERGES: &str = "revision 1;
aspect w:m.0: map<string, map<string, int>>;
ephemeral aspect w:e+.0: int;
";

fn typed(w: &World, i: usize, ak: &str) -> osis::DynamicAspectKey {
    let _ = w.db(i).register_schema("merges.osis", MERGES);
    w.db(i).aspect_key(ak).unwrap()
}

// promise: edits-merge, removal-final
// Two writers apart edit inside one nested map entry, and one removes another entry the other
// writes into: once exchanged both read every edit and not the removed entry, and a new creation
// at its key shows only what was written into it.
#[test]
fn nested_edits_merge_and_a_removed_entry_stays_gone() {
    let (mut w, t) = World::sharing(28, 2, &[Role::Write]);
    let m = typed(&w, 0, "w:m.0");
    typed(&w, 1, "w:m.0");
    let set = |w: &World, i: usize, a: &str, b: &str, v: i64| crate::common::TestWrites::commit_with(w.db(i), |x| x.at(t, m.clone()).path(osis::p![a, b]).set(&Value::Int(v))).unwrap();
    set(&w, 0, "x", "a", 1);
    set(&w, 0, "y", "c", 3);
    w.quiet();
    w.online(1, false);
    set(&w, 0, "x", "b", 2);
    crate::common::TestWrites::commit_with(w.db(0), |x| x.at(t, m.clone()).path(osis::p!["y"]).remove()).unwrap();
    set(&w, 1, "x", "d", 4);
    set(&w, 1, "y", "e", 5);
    w.quiet();
    let map = |xs: &[(&str, &[(&str, i64)])]| Some(Value::Map(xs.iter().map(|(k, ys)| (Value::Str(k.to_string()), Value::Map(ys.iter().map(|(k, v)| (Value::Str(k.to_string()), Value::Int(*v))).collect()))).collect()));
    for i in 0..2 {
        assert_eq!(w.db(i).at(t, m.clone()).get().unwrap(), map(&[("x", &[("a", 1), ("b", 2), ("d", 4)])]), "node {i}");
    }
    set(&w, 1, "y", "f", 6);
    w.quiet();
    for i in 0..2 {
        assert_eq!(w.db(i).at(t, m.clone()).get().unwrap(), map(&[("x", &[("a", 1), ("b", 2), ("d", 4)]), ("y", &[("f", 6)])]), "node {i}");
    }
}

// promise: ephemeral-converges
// Writers apart set an ephemeral aspect; once exchanged, every reader reads one value, also after
// a further write arrives through a node that restarted (ephemeral data is never stored).
#[test]
fn ephemeral_writes_converge() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Write, Role::Read]);
    let e: Vec<_> = (0..3).map(|i| typed(&w, i, "w:e+.0")).collect();
    w.quiet();
    w.online(1, false);
    let fire = |w: &World, i: usize, v: i64| crate::common::TestWrites::commit_with(w.db(i), |x| x.at(t, e[i].clone()).set(&Value::Int(v))).unwrap();
    fire(&w, 0, 1);
    fire(&w, 1, 2);
    w.quiet();
    let reads = |w: &World| (0..3).map(|i| w.db(i).at(t, e[i].clone()).get().unwrap()).collect::<Vec<_>>();
    let r = reads(&w);
    assert!(r[0].is_some() && r.iter().all(|x| *x == r[0]), "{r:?}");
    w.restart(2);
    typed(&w, 2, "w:e+.0");
    fire(&w, 1, 3);
    w.quiet();
    assert_eq!(reads(&w), vec![Some(Value::Int(3)); 3]);
}

// promise: join-laws, determinism, no-incidental-dependence
// One history of writes made apart, delivered in three schedules (all at once; pairwise with a
// lost message and a restart between; the other pair first): every node reads the same in each.
#[test]
fn delivery_order_decides_no_read() {
    let play = |order: usize| {
        let mut w = World::new(28, 3);
        let t = w.mint(0).unwrap();
        w.share(0, t, 1, Role::Write).unwrap();
        w.share(0, t, 2, Role::Write).unwrap();
        w.quiet();
        for i in 0..3 {
            w.online(i, false);
        }
        for (i, k) in [(0, 0), (1, 0), (2, 0), (1, 1), (2, 1), (0, 1), (2, 0)] {
            w.write(i, t, k).unwrap();
        }
        match order {
            1 => {
                w.online(1, true);
                w.online(2, true);
                w.net.lose_next_bytes_to(w.nodes[1].fab_index());
                w.run();
                w.restart(2);
                w.online(0, true);
                w.run();
            }
            2 => {
                w.online(0, true);
                w.online(2, true);
                w.run();
            }
            _ => {}
        }
        w.quiet();
        w.check();
        (0..3).flat_map(|i| [w.read(i, t, 0), w.read(i, t, 1)]).collect::<Vec<_>>()
    };
    let first = play(0);
    assert!(first.iter().all(|r| r.is_some()));
    for order in [1, 2] {
        assert_eq!(play(order), first, "schedule {order}");
    }
}

// promise: tids, no-coordinator
// Three nodes, all offline at one instant of one clock, each mint things: every tid is new, and
// each thing, shared once they meet, reads as the node that minted it wrote it.
#[test]
fn things_minted_apart_at_once_are_distinct() {
    let mut w = World::new(28, 3);
    for i in 0..3 {
        w.online(i, false);
    }
    let mut minted = Vec::new();
    for _ in 0..3 {
        for i in 0..3 {
            let t = w.mint(i).unwrap();
            minted.push((t, i, w.write(i, t, 0).unwrap()));
        }
    }
    w.quiet();
    let mut all: Vec<Tid> = minted.iter().map(|m| m.0).chain(w.homes.clone()).chain((0..3).map(|i| w.party(i))).collect();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), minted.len() + 6);
    for &(t, i, _) in &minted {
        w.share(i, t, (i + 1) % 3, Role::Read).unwrap();
    }
    w.quiet();
    w.check();
    for &(t, i, v) in &minted {
        assert_eq!(w.read((i + 1) % 3, t, 0), Some(v));
    }
}

// promise: no-server
// Nodes 0 and 2 cannot dial each other: each only dials node 1, a reader of the thing. Writes
// both ways and a removal reach through node 1.
#[test]
fn nodes_that_cannot_dial_each_other_sync_through_a_third() {
    let mut w = World::strangers(27, 3);
    w.contact(1, 0).unwrap();
    w.contact(1, 2).unwrap();
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Read).unwrap();
    w.grant(0, t, 2, Role::Write, GrantOpts::default()).unwrap();
    w.hand(1, t, 2).unwrap();
    assert!(w.reached(&t, 2) && !w.log.handed.iter().any(|h| (h.1, h.2) == (0, 2)));
    let (a, b) = (w.write(0, t, 0).unwrap(), w.write(2, t, 1).unwrap());
    w.quiet();
    w.check();
    assert_eq!((w.read(2, t, 0), w.read(0, t, 1)), (Some(a), Some(b)));
    w.remove(0, t, 2).unwrap();
    w.quiet();
    w.write(0, t, 0).unwrap();
    w.quiet();
    w.check();
    assert!(!w.log.after_removal.is_empty());
}

// promise: forks-permanent
// Two admins, cut off, remove each other; each writes after, at an aspect of its own. The readers
// hear node 0's removal first, so they stand on its side (spec/validity.md §5.1); writer 3 goes over to node 1's. Readers on either side
// read as their side's party does, never the other party's later write, and a writer's later
// write reaches its side alone.
#[test]
fn a_fork_keeps_each_side_apart_and_syncing() {
    let (mut w, t) = World::sharing(28, 4, &[Role::Admin, Role::Read, Role::Write]);
    let before = w.write(3, t, 0).unwrap();
    w.quiet();
    w.fork(t, 0, 1).unwrap();
    let (a, b) = (w.write(0, t, 1).unwrap(), w.write(1, t, 0).unwrap());
    w.online(0, true);
    w.run();
    w.quiet();
    w.check();
    assert_eq!([2, 3].map(|j| w.log.sides[&t].get(&j)), [Some(&0); 2], "what they heard first");
    w.choose_side(3, t, 1);
    let sides = w.log.sides[&t].clone();
    for j in [2, 3] {
        let want = if sides[&j] == 0 { (Some(before), Some(a)) } else { (Some(b), None) };
        assert_eq!((w.read(j, t, 0), w.read(j, t, 1)), want, "node {j} on node {}'s side", sides[&j]);
    }
    let v = w.write(3, t, 0).unwrap();
    w.quiet();
    w.check();
    assert_eq!(w.read(sides[&3], t, 0), Some(v), "the writer's side reads its write");
    assert_ne!(w.read(1 - sides[&3], t, 0), Some(v), "the other side does not");
}

// promise: fork-switchable
// Two admins remove each other. Readers 2 and 3 took node 0's side, and 2 switches to node 1's, whom it dials and
// reads by: it is told nothing. Reader 3, still on the side left, is a source and has no key of the new one.
#[test]
#[ignore = "issues/stranded-in-two-histories.md"]
fn repro_a_switch_is_no_stranding() {
    let mut w = World::strangers(28, 4);
    let t = w.mint(0).unwrap();
    for (i, r) in [(1, Role::Admin), (2, Role::Read), (3, Role::Read)] {
        w.share(0, t, i, r).unwrap();
    }
    w.hand(1, t, 2).unwrap();
    w.contact(2, 3).unwrap();
    w.quiet();
    w.fork(t, 0, 1).unwrap();
    w.online(0, true);
    w.run();
    w.quiet();
    assert_eq!(w.log.sides[&t].get(&2), Some(&0), "what it heard first");
    w.choose_side(2, t, 1);
    let v = w.write(1, t, 0).unwrap();
    w.quiet();
    assert_eq!(w.read(2, t, 0), Some(v));
}

// promise: forks-permanent
// As `a_fork_keeps_each_side_apart_and_syncing`, writer 3 hearing of node 1's removal first and reader 2 of
// node 0's, each then on that side: the writer's later write, under its side's key, reaches its
// side alone (notes/forks.md, Keys and content on a side).
#[test]
fn a_write_on_one_side_reaches_that_side_alone() {
    let (mut w, t) = World::sharing(28, 4, &[Role::Admin, Role::Read, Role::Write]);
    w.quiet();
    w.fork(t, 0, 1).unwrap();
    for (party, other) in [(1, 2), (0, 3)] {
        w.online(other, false);
        w.online(party, true);
        w.run();
        w.online(party, false);
        w.online(other, true);
    }
    w.quiet();
    assert_eq!([2, 3].map(|j| w.log.sides[&t].get(&j)), [Some(&0), Some(&1)], "each on the side it heard first");
    let v = w.write(3, t, 1).unwrap();
    w.quiet();
    w.check();
    assert_eq!((w.read(1, t, 1), w.read(2, t, 1)), (Some(v), None));
}

// promise: forks-permanent
// Reader 2 takes node 1's side (its removal heard first), is removed there, and node 0, the other
// party, then grants it write. No grant on the other side moves a node's side (notes/forks.md, Trust and choosing): it reads nothing of node 0's side.
#[test]
fn a_node_removed_on_its_side_stays_there_through_the_other_partys_grant() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Admin, Role::Read]);
    w.quiet();
    w.fork(t, 0, 1).unwrap();
    w.online(1, true);
    w.run();
    w.quiet();
    assert_eq!(w.log.sides[&t].get(&2), Some(&1), "on the side it heard first");
    w.remove(1, t, 2).unwrap();
    w.quiet();
    w.granting(0, t, 2, Role::Write, GrantOpts::default()).unwrap();
    let v = w.write(0, t, 0).unwrap();
    w.quiet();
    assert_eq!((w.read(0, t, 0), w.read(2, t, 0), w.pending(2, t)), (Some(v), None, false));
}

// promise: fork-switchable
// As `a_write_on_one_side_reaches_that_side_alone`, the writer switched to the side it did not
// take by default before it writes: its side's admin reads the write.
#[test]
fn a_writer_switched_to_a_side_reaches_it() {
    let mut w = World::new(28, 4);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Admin).unwrap();
    w.share(0, t, 3, Role::Write).unwrap();
    w.quiet();
    w.fork(t, 0, 1).unwrap();
    w.online(1, true);
    w.run();
    w.quiet();
    let other = 1 - w.log.sides[&t][&3];
    w.choose_side(3, t, other);
    let v = w.write(3, t, 0).unwrap();
    w.quiet();
    w.check();
    assert_eq!(w.read(other, t, 0), Some(v));
}

// promise: fork-blind-store
// A fork over a thing a third node keeps in a blind store (an admin lowered to sync): every node
// goes on reading and syncing (the driver's seed 2024, shrunk).
#[test]
fn a_fork_over_a_thing_kept_in_a_blind_store() {
    let mut w = driver::world(2024, 3);
    let t0 = w.mint(1).unwrap();
    w.share(1, t0, 0, Role::Write).unwrap();
    let t = w.mint(0).unwrap();
    w.share(0, t, 2, Role::Admin).unwrap();
    w.write(2, t, 0).unwrap();
    w.share(0, t, 1, Role::Admin).unwrap();
    w.write(1, t, 1).unwrap();
    w.lower(0, t, 2, Some(Role::Sync)).unwrap();
    w.write(1, t0, 0).unwrap();
    w.fork(t, 0, 1).unwrap();
    w.quiet();
    w.check();
}

// promise: fork-blind-store, forks-permanent
// Node 2 keeps t in a blind store holding both parties' locators; reader 3, a contact of the
// store's alone, lacks node 1's locator. With node 0 away it hears node 1's removal of node 0
// through the store first, so takes node 1's side, which it reaches through the store alone: node
// 1's later write reaches it.
#[test]
fn a_reader_reaches_its_side_through_a_blind_store_alone() {
    let mut w = World::strangers(28, 4);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Admin).unwrap();
    w.share(0, t, 2, Role::Sync).unwrap();
    w.hand(1, t, 2).unwrap();
    w.share(0, t, 3, Role::Read).unwrap();
    w.contact(2, 3).unwrap();
    w.fork(t, 0, 1).unwrap();
    for i in 1..4 {
        w.online(i, true);
    }
    w.run();
    w.quiet();
    w.check();
    assert_eq!(w.log.sides[&t].get(&3), Some(&1), "on the side it heard first");
    assert!(w.reached_on(&t, 3, 1) && !w.reached_on_sided(&t, 3, 1), "reached through the store alone");
    let v = w.write(1, t, 0).unwrap();
    w.quiet();
    w.check();
    assert_eq!(w.read(3, t, 0), Some(v));
}

// promise: forks-permanent, fork-switchable
// Node 0 grants reader 3 while admin 1 is away; 0 and 1 then remove each other, 1 never having
// heard the grant, so it falls on 1's side (spec/validity.md §1.4). Node 3 hears 1's removal
// of 0 first, through blind store 2: it lost read there and is told so (a fact, not a passing
// state), takes 1's side, reads nothing 1 writes, and reads again once its user switches to 0's.
#[test]
fn a_grant_one_fork_party_never_heard_falls_on_its_side() {
    let mut w = World::strangers(28, 4);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Admin).unwrap();
    w.share(0, t, 2, Role::Sync).unwrap();
    w.hand(1, t, 2).unwrap();
    w.quiet();
    w.online(1, false);
    w.share(0, t, 3, Role::Read).unwrap();
    w.contact(2, 3).unwrap();
    w.run();
    w.fork(t, 0, 1).unwrap();
    for i in 1..4 {
        w.online(i, true);
    }
    w.run();
    w.quiet();
    w.check();
    assert_eq!(w.log.sides[&t].get(&3), Some(&1), "on the side it heard first");
    assert!(told_lost(&w, 3, t), "told it lost read on its side");
    assert!(w.db(3).role_on(t).unwrap() < Some(Role::Read));
    // its side's writes since are not its to read
    let u = w.write(1, t, 1).unwrap();
    w.quiet();
    w.check();
    assert_eq!(w.read(3, t, 1), None, "reads node 1's write {u}");
    let v = w.write(0, t, 0).unwrap();
    w.choose_side(3, t, 0);
    w.quiet();
    w.check();
    assert_eq!(w.read(3, t, 0), Some(v), "reads node 0's side once on it");
}

// promise: forks-permanent
// Admins 0 and 2 fork over one thing; node 0 then grants node 2 read on another thing, which node
// 2 redeems by node 0's locator (the driver's seed 2025, shrunk).
#[test]
fn a_fork_party_redeems_the_other_partys_locator() {
    let mut w = driver::world(2025, 3);
    let t0 = w.mint(0).unwrap();
    w.share(0, t0, 2, Role::Write).unwrap();
    let t = w.mint(0).unwrap();
    w.remove(0, t0, 2).unwrap();
    w.share(0, t, 2, Role::Admin).unwrap();
    w.fork(t, 0, 2).unwrap();
    w.quiet();
    w.share(0, t0, 2, Role::Read).unwrap();
    w.quiet();
    w.check();
}

// promise: removed-never-held
// A writer lowered to sync while away writes before it hears of it; once it hears, it drops what
// it no longer reads, its own write too (losing access deletes): granted write again, it reads
// what the admin holds, and its write is gone everywhere.
#[test]
fn a_writer_lowered_while_away_loses_its_write_with_the_access() {
    let mut w = World::strangers(73, 3);
    let t = w.mint(0).unwrap();
    let before = w.write(0, t, 0).unwrap();
    w.share(0, t, 2, Role::Write).unwrap();
    w.quiet();
    w.online(2, false);
    w.lower(0, t, 2, Some(Role::Sync)).unwrap();
    w.write(2, t, 0).unwrap();
    w.quiet();
    assert_eq!(w.read(2, t, 0), None, "lowered to sync");
    w.share(0, t, 2, Role::Write).unwrap();
    w.quiet();
    w.check();
    assert_eq!((w.read(0, t, 0), w.read(2, t, 0)), (Some(before), Some(before)));
}

// A writer that wrote a role commit is lowered to sync while away: lost access drops that commit's
// parts too, its seals giving the keys it lost (spec/keys.md §12 Lost); the node's
// end check finds its store giving them back otherwise (world seed 57, shrunk).
#[test]
fn a_writer_lowered_while_away_keeps_no_seal_of_its_own() {
    use crate::world::driver::{Step::*, replay};
    replay(57, 3, &[Mint(2), Share(2, 0, 1, Role::Write), Share(2, 0, 0, Role::Write), Remove(2, 0, 1), Mint(1), Offline(1), Run, Offline(0), Write(1, 1, 0), Lower(2, 0, 0)]);
}


// promise: common-synced
// A node told of a thing only by a locator is removed and granted read again, the removal
// reaching it before the grant: it keeps the locator's peers to dial and reads on.
#[test]
fn a_reader_removed_and_granted_again_keeps_dialing_by_its_locator() {
    let mut w = World::strangers(2, 3);
    let t = w.mint(0).unwrap();
    w.share(0, t, 2, Role::Write).unwrap();
    // dialing again by the locator's peers alone
    w.online(2, false);
    w.quiet();
    w.remove(0, t, 2).unwrap();
    w.share(0, t, 2, Role::Read).unwrap();
    w.online(2, false);
    let v = w.write(0, t, 0).unwrap();
    w.quiet();
    w.check();
    assert_eq!(w.read(2, t, 0), Some(v));
}

// promise: common-synced
// A node lowered to sync is removed and granted write again; it hears the removal, but the
// granter goes away before the grant reaches it: it keeps dialing by the locator its own strong
// still wants, and reads once the granter is back.
#[test]
fn a_node_hearing_only_its_removal_dials_on_for_the_grant_behind_it() {
    let mut w = World::strangers(4, 2);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Write).unwrap();
    w.online(0, false);
    let v = w.write(0, t, 0).unwrap();
    w.lower(0, t, 1, Some(Role::Sync)).unwrap();
    w.quiet();
    w.remove(0, t, 1).unwrap();
    w.share(0, t, 1, Role::Write).unwrap();
    w.online(0, false);
    w.quiet();
    w.check();
    assert_eq!(w.read(1, t, 0), Some(v));
}

// promise: common-synced
// A link's joiner removed keeps the link's peers as dial hints while its node closure names the
// link's thing or target (spec/links.md §2 First contact, one lifetime for every kept peer row):
// granted again with no link or locator handed, at its next start it dials the granter and reads
// what it wrote. Fails where a link's peers end with the joiner's grant (nowhere to dial).
#[test]
fn a_link_joiner_removed_and_granted_again_dials_the_links_peers() {
    let mut w = World::strangers(4, 2);
    let t = w.mint(0).unwrap();
    w.link(0, t, 1, Role::Write).unwrap();
    w.quiet();
    w.remove(0, t, 1).unwrap();
    // its role on t was the link's thing's, which it loses
    w.expect(1, |k| matches!(k, N::LostAccess(_)));
    w.quiet();
    w.net.advance(3_600_000);
    w.run();
    w.grant(0, t, 1, Role::Read, osis::GrantOpts::default()).unwrap();
    let v = w.write(0, t, 0).unwrap();
    w.restart(1);
    w.quiet();
    w.check();
    assert_eq!(w.read(1, t, 0), Some(v));
}

// promise: common-synced
// A removed node keeps its locator's peers while its own strong wants the thing; once it closed
// its connection to them as sharing nothing, a locator handed to it again dials them at once.
#[test]
fn a_locator_handed_again_dials_a_peer_gone_quiet() {
    let mut w = World::strangers(6, 3);
    let t = w.mint(0).unwrap();
    w.share(0, t, 2, Role::Write).unwrap();
    w.quiet();
    w.remove(0, t, 2).unwrap();
    w.quiet();
    w.net.advance(3_600_000);
    w.run();
    let v = w.write(0, t, 0).unwrap();
    w.share(0, t, 2, Role::Read).unwrap();
    w.quiet();
    w.check();
    assert_eq!(w.read(2, t, 0), Some(v));
}


// promise: common-synced
// A node that held admin, lowered to sync and removed, is granted write again: it redeems the
// granter's locator (gate seed 417567612320, shrunk).
#[test]
fn a_former_admin_granted_again_redeems_the_locator() {
    use crate::world::driver::{Step::*, replay};
    replay(417567612320, 3, &[Mint(2), Share(2, 0, 0, Role::Write), Lower(2, 0, 0), Quiet, Share(2, 0, 0, Role::Admin), Lower(2, 0, 0), Remove(2, 0, 0), Mint(2), Share(2, 1, 1, Role::Admin), Share(2, 0, 0, Role::Write)]);
}

// promise: convergence
// An admin logs a removed writer's node thing minting for a moment and withdraws it with the
// record it awaits; a reader that fetched the minting in between pends it. Still pending after a
// pass, its entry leaves and, shown nowhere, the pending commit goes (spec/sync-judgement.md §1
// Unjudged blobs; gate seed 208062627705, shrunk: node 2 pended it at quiet for good).
#[test]
fn an_entry_its_logger_withdrew_with_what_it_awaits_leaves_its_reader() {
    use crate::world::driver::{Step::*, replay};
    replay(208062627705, 4, &[Mint(1), Share(1, 0, 3, Role::Write), Share(1, 0, 3, Role::Write), Mint(0), Share(0, 1, 2, Role::Write), Write(3, 0, 0), Remove(1, 0, 3), Device(1, 1, osis::internals::Fault::Fail), Share(1, 0, 2, Role::Admin)]);
}

// promise: convergence
// A writer removed, granted write again, writes and is granted write a third time: it keeps
// syncing with the admin (seed 17740497786, shrunk).
#[test]
fn a_writer_removed_and_granted_write_twice_keeps_syncing() {
    let mut w = crate::world::driver::world(17740497786, 3);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Write).unwrap();
    w.remove(0, t, 1).unwrap();
    w.quiet();
    w.check();
    w.share(0, t, 1, Role::Write).unwrap();
    w.write(0, t, 1).unwrap();
    w.share(0, t, 1, Role::Write).unwrap();
    w.quiet();
    w.check();
}

// promise: convergence
// An admin lowered to sync is granted admin again while it still waits out its lost-access
// pass, the key rotated by a writer's removal meanwhile: it reads what the admin
// wrote meanwhile (seed 44, shrunk).
#[test]
fn a_node_lowered_to_sync_and_granted_again_within_its_wait_reads() {
    let mut w = crate::world::driver::world(44, 3);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Write).unwrap();
    w.lower(0, t, 1, Some(Role::Sync)).unwrap();
    w.share(0, t, 2, Role::Admin).unwrap();
    w.lower(0, t, 2, Some(Role::Sync)).unwrap();
    w.write(0, t, 0).unwrap();
    w.remove(0, t, 1).unwrap();
    w.share(0, t, 2, Role::Admin).unwrap();
    w.quiet();
    w.check();
}

// promise: convergence
// A writer lowered to sync and removed, granted read again, reads what the admin reads
// (gate seed 213656783744, shrunk).
#[test]
fn a_writer_lowered_removed_and_granted_read_again_reads() {
    let mut w = crate::world::driver::world(213656783744, 3);
    let t = w.mint(0).unwrap();
    w.write(0, t, 0).unwrap();
    w.share(0, t, 2, Role::Write).unwrap();
    w.lower(0, t, 2, Some(Role::Sync)).unwrap();
    w.remove(0, t, 2).unwrap();
    w.run();
    w.share(0, t, 2, Role::Read).unwrap();
    w.quiet();
    w.check();
}

// promise: convergence
// A writer granted write again writes over its value, a reader beside it is lowered to sync, and
// the writer writes once more: once quiet, the writer and the admin read alike (seed 91000283,
// shrunk; seed-dependent).
#[test]
fn a_writer_and_the_admin_read_alike_across_a_readers_lowering() {
    use crate::world::driver::{Step::*, replay};
    replay(91000283, 3, &[Mint(0), Share(0, 0, 1, Role::Write), Write(1, 0, 0), Share(0, 0, 2, Role::Read), Share(0, 0, 1, Role::Write), Write(1, 0, 0), Lower(0, 0, 2), Write(1, 0, 1)]);
}


/// Node `i` mints a thing it holds and administers, outside the log (the log has no model of
/// roles through things or the public): `actor` mints one that may hold roles.
fn mint_unlogged(w: &World, i: usize, actor: bool) -> Tid {
    let me = w.party(i);
    crate::common::TestWrites::commit_with(w.db(i), |x| {
        let t = if actor { x.create_actor(me)? } else { x.create(me, None)? };
        x.hold(me, t)?;
        Ok(t)
    })
    .unwrap()
}

// promise: least-role, any-holders, who-holds-roles
// Node 1 holds write on g, which holds read on t, and read on h, which holds write on t: each
// chain gives read, so node 1 reads t and may not write it. With g's grant gone it reads through h alone; with h's gone too, nothing written
// after. Then t is made public: node 1 reads on as the public does, and so does node 2, which
// holds nothing but the public's read.
#[test]
fn a_role_through_things_is_the_least_of_each_chain() {
    let mut w = World::new(28, 3);
    let t = mint_unlogged(&w, 0, false);
    let (g, h) = (mint_unlogged(&w, 0, true), mint_unlogged(&w, 0, true));
    w.log.things.extend([(g, 0), (h, 0)]);
    w.log.held.extend([(g, 0), (h, 0)]);
    for (x, r) in [(g, Role::Write), (h, Role::Read)] {
        w.log.roles.entry(x).or_default().insert(0, Role::Admin);
        w.share(0, x, 1, r).unwrap();
    }
    w.db(0).grant(t, g, Role::Read, GrantOpts::default()).unwrap();
    w.db(0).grant(t, h, Role::Write, GrantOpts::default()).unwrap();
    w.hand(0, t, 1).unwrap();
    let k = crate::world::key(0);
    let set = |w: &World, i: usize, v: i64| crate::common::TestWrites::commit_with(w.db(i), |x| x.at(t, k.clone()).set(&Value::Int(v)));
    let read = |w: &World, i: usize| w.db(i).at(t, k.clone()).get().ok().flatten();
    set(&w, 0, 1).unwrap();
    w.quiet();
    assert_eq!(read(&w, 1), Some(Value::Int(1)));
    assert_eq!(w.db(1).role_on(t).unwrap(), Some(Role::Read));
    assert!(matches!(set(&w, 1, 2), Err(osis::Error::Permission { .. })), "no chain gives write");
    w.db(0).set_role(t, g, None, osis::SetRoleOpts::default()).unwrap();
    set(&w, 0, 3).unwrap();
    w.quiet();
    assert_eq!(read(&w, 1), Some(Value::Int(3)), "through h alone");
    w.db(0).set_role(t, h, None, osis::SetRoleOpts::default()).unwrap();
    w.removed_from(1, t);
    set(&w, 0, 4).unwrap();
    w.quiet();
    assert_ne!(read(&w, 1), Some(Value::Int(4)), "no chain left");
    w.check();
    w.db(0).grant(t, Tid::PUBLIC, Role::Read, GrantOpts::default()).unwrap();
    w.hand(0, t, 2).unwrap();
    set(&w, 0, 5).unwrap();
    w.quiet();
    for i in [1, 2] {
        assert_eq!(read(&w, i), Some(Value::Int(5)), "node {i} reads as the public");
        assert!(matches!(set(&w, i, 6), Err(osis::Error::Permission { .. })), "node {i}");
    }
    w.check();
}

// promise: roster, blind-store-learns, one-kind-of-node
// Node 1 keeps t in a blind store and reads u; node 2 reads t alone. Node 2 sees t's roster; node 1
// reads nothing of t, holding none of t's keys, and the API
// shows it no roster of t (it shows none of a thing not read, though a blind store holds the
// roster: spec/sync-store.md §3); node 2, holding no role on u, sees
// nothing of u's roster.
#[test]
fn a_blind_store_learns_neither_roster_nor_content() {
    let mut w = World::new(28, 3);
    let (t, u) = (w.mint(0).unwrap(), w.mint(0).unwrap());
    w.share(0, t, 1, Role::Sync).unwrap();
    w.share(0, t, 2, Role::Read).unwrap();
    w.share(0, u, 1, Role::Read).unwrap();
    let (vt, vu) = (w.write(0, t, 0).unwrap(), w.write(0, u, 0).unwrap());
    w.quiet();
    w.check();
    let roster = |i: usize, x: Tid| w.db(i).actors(x).map(|hs| hs.iter().map(|h| (h.actor, h.role)).collect::<BTreeSet<_>>());
    let want: BTreeSet<_> = [(w.party(0).into(), Role::Admin), (w.party(1).into(), Role::Sync), (w.party(2).into(), Role::Read)].into();
    assert_eq!(roster(2, t).unwrap(), want, "a reader sees the roster");
    assert_eq!((w.read(2, t, 0), w.read(1, u, 0)), (Some(vt), Some(vu)));
    assert_eq!(w.read(1, t, 0), None, "the blind store reads nothing");
    assert!(roster(1, t).is_ok_and(|r| r.is_empty()), "nor the roster: {:?}", roster(1, t));
    assert!(roster(2, u).is_ok_and(|r| r.is_empty()), "nor does a stranger to u: {:?}", roster(2, u));
    assert!(w.read_secrets(1, t).is_empty());
    let (held, opened) = w.opened_by(1, t, &w.read_secrets(0, t));
    assert!(!opened.is_empty(), "node 1 holds t's entries, which t's read secrets open: {} of {}", opened.len(), held.len());
}

// promise: closure-decides-sync
// Node 1 is granted read on t and told nothing: it holds nothing of t. Redeeming a locator, its
// strong holds t, which it then reads and syncs; dropping that strong, still granted, it holds
// nothing of t again. Node 2 holds a strong to t with no role: it reads nothing.
#[test]
fn a_strong_decides_what_syncs_and_a_role_only_how() {
    let mut w = World::new(28, 3);
    let t = w.mint(0).unwrap();
    w.grant(0, t, 1, Role::Read, GrantOpts::default()).unwrap();
    let a = w.write(0, t, 0).unwrap();
    w.quiet();
    w.check();
    assert!(!w.db(1).has_content(t).unwrap(), "granted is not held");
    w.hand(0, t, 1).unwrap();
    w.quiet();
    assert_eq!(w.read(1, t, 0), Some(a));
    let b = w.write(0, t, 0).unwrap();
    w.quiet();
    assert_eq!(w.read(1, t, 0), Some(b), "and syncs it");
    w.unhold(1, t).unwrap();
    w.write(0, t, 1).unwrap();
    w.quiet();
    w.check();
    assert!(!w.db(1).has_content(t).unwrap(), "out of the closure, though granted");
    let them = w.party(2);
    w.expect(2, move |k| matches!(k, N::NotHeld(x) if x.target.0 == t));
    crate::common::TestWrites::commit_with(w.db(2), |x| x.hold(them, t)).unwrap();
    w.quiet();
    assert_eq!(w.read(2, t, 0), None, "a strong without a role reads nothing");
}

// promise: unknown-schemas
// Node 0 writes a typed map under a schema node 1 never registers; node 2 reaches node 0 only
// through node 1. Node 1 takes and passes the map on: node 2, registering the schema, reads it.
// A value of another type at one of node 2's typed aspects arrives too: node 2's typed read of it
// reads absent, its untyped read the value (spec/versioning.md §5).
#[test]
fn data_of_a_schema_a_node_lacks_syncs_through_it() {
    let mut w = World::strangers(33, 3);
    w.contact(1, 0).unwrap();
    w.contact(1, 2).unwrap();
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Read).unwrap();
    w.grant(0, t, 2, Role::Read, GrantOpts::default()).unwrap();
    w.hand(1, t, 2).unwrap();
    let m = typed(&w, 0, "w:m.0");
    let n = crate::common::untyped("w:n.0");
    crate::common::TestWrites::commit_with(w.db(0), |x| {
        x.at(t, m.clone()).path(osis::p!["x", "a"]).set(&Value::Int(1))?;
        x.at(t, n.clone()).set(&Value::Str("not an int".into()))
    })
    .unwrap();
    w.quiet();
    w.check();
    let m2 = typed(&w, 2, "w:m.0");
    let want = Value::Map([(Value::Str("x".into()), Value::Map([(Value::Str("a".into()), Value::Int(1))].into()))].into());
    assert_eq!(w.db(2).at(t, m2).get().unwrap(), Some(want), "through a node without the schema");
    w.db(2).register_schema("other.osis", "revision 1;\naspect w:n.0: int;\n").unwrap();
    let n2 = w.db(2).aspect_key("w:n.0").unwrap();
    assert_eq!(w.db(2).at(t, n2).get().unwrap(), None, "a typed read of the wrong type reads absent");
    assert_eq!(w.db(2).at(t, n).get().unwrap(), Some(Value::Str("not an int".into())), "the value is held");
}

// promise: status-true-now
// A thing two nodes hold reads synced at both once exchanged; with the other node gone, unconnected
// at once, also after a write that stays here; written with the other node connected, not synced
// until it holds the write; synced again once it does.
#[test]
fn status_says_what_is_true_now() {
    let (mut w, t) = World::sharing(28, 2, &[Role::Read]);
    w.quiet();
    let state = |w: &World, i: usize| w.db(i).status().unwrap().things.get(&t).map(|u| u.state);
    use osis::SyncState::*;
    assert_eq!((state(&w, 0), state(&w, 1)), (Some(Synced), Some(Synced)));
    w.online(1, false);
    w.run();
    assert_eq!(state(&w, 0), Some(NotConnected), "nothing is synced with nobody connected");
    w.write(0, t, 0).unwrap();
    w.run();
    assert_eq!(state(&w, 0), Some(NotConnected));
    w.online(1, true);
    w.run();
    assert_eq!(state(&w, 0), Some(Synced), "the write is held at node 1");
    w.write(0, t, 0).unwrap();
    assert_ne!(state(&w, 0), Some(Synced), "a write not yet held elsewhere");
    w.quiet();
    w.check();
    assert_eq!((state(&w, 0), state(&w, 1)), (Some(Synced), Some(Synced)));
}

// promise: history-verified
// t keeps the history of one aspect for good and none of the other. Two writers write each twice:
// a reader lists every write at the first, each valid (its author verified) and by the author that
// made it, and at the second nothing, though every write reached it.
#[test]
fn history_is_listed_only_where_retention_keeps_it() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Write, Role::Read]);
    let keep = crate::common::setting(&[(crate::world::ASPECTS[0], osis::History::Forever)]);
    crate::common::TestWrites::commit_with(w.db(0), |x| x.at(t, osis::core::RETENTION).set(&keep)).unwrap();
    w.quiet();
    let mut by = Vec::new();
    for i in [0, 1, 0, 1] {
        let v = w.write_all(i, &[(t, 0), (t, 1)]).unwrap();
        by.push((w.party(i), v));
        w.quiet();
    }
    w.check();
    let listed = |k: usize| {
        let scope = osis::Scope::Aspects(vec![(t, crate::world::key(k).name())]);
        let page = w.db(2).writes(&scope, &osis::CommitQuery::default()).unwrap();
        let mut l: Vec<(Tid, i64)> = page.commits.iter().map(|c| match c.at(t, crate::world::key(k)).map(|p| (p.valid, p.body)) {
            Some((true, osis::Body::Held(Some(Value::Int(v))))) => (c.stamp.author, v),
            other => panic!("{other:?}"),
        }).collect();
        l.sort_by_key(|x| x.1);
        l
    };
    assert_eq!(listed(0), by.iter().map(|(a, v)| (*a, v[0])).collect::<Vec<_>>(), "every write, by its author");
    assert_eq!(listed(1), vec![], "no history: nothing, the current write included");
}

// promise: fork-side-or-pending
// Node 2, granted t by node 0 after admins 0 and 1 of t forked, holds both lowerings first
// together, in one delivery: with no order it has no side, so it lists the fork with none, and
// reading or writing t fails `Pending` until it chooses a side; then it reads t as that side
// does. Each party is on its own side. Fails where a delivery's commits, taken in turn, order the
// lowerings: node 2 takes party 1's side by default, where it holds no role, and is told it lost
// access to what it never read.
#[test]
fn a_node_holding_both_lowerings_at_once_holds_the_thing_pending() {
    let mut w = World::new(28, 3);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Admin).unwrap();
    let v = w.write(0, t, 0).unwrap();
    w.quiet();
    w.fork(t, 0, 1).unwrap();
    w.quiet();
    w.share(0, t, 2, Role::Write).unwrap();
    w.quiet();
    let (forks, _) = w.db(2).forks().unwrap();
    assert!(forks.len() == 1 && forks[0].iter().all(|f| f.thing == t && !f.stands), "node 2 lists the fork with no side: {forks:?}");
    let pending = |r: osis::Result<_>| matches!(r, Err(osis::Error::Pending { tid }) if tid == t);
    assert!(pending(w.db(2).at(t, crate::world::key(0)).get().map(drop)), "a pending thing's read fails");
    assert!(pending(w.write(2, t, 1).map(drop)), "and its write");
    for i in [0, 1] {
        assert_eq!(w.read(i, t, 0), Some(v), "party {i} reads on its side");
    }
    w.choose_side(2, t, 0);
    w.quiet();
    assert_eq!(w.read(2, t, 0), Some(v), "readable once a side is chosen");
}

/// Nodes 0 and 1 remove each other from `t` and then hear each other's removal, node `i` away: back, it hears both at once.
fn hears_both_at_once(w: &mut World, t: Tid, i: usize) {
    w.online(i, false);
    w.fork(t, 0, 1).unwrap();
    [0, 1].iter().for_each(|p| w.online(*p, true));
    w.run();
    w.quiet();
}

// promise: fork-side-or-pending
// Admins 1 and 2 each remove admin 0, who removes both; node 3 hears all of it at once. Its user answers twice, for node 0
// each time (spec/validity.md §5.2): the second answer leaves the first standing, and nothing is asked any more.
#[test]
fn a_second_answer_withdraws_no_first() {
    let (mut w, t) = World::sharing(28, 4, &[Role::Admin, Role::Admin, Role::Read]);
    let v = w.write(0, t, 0).unwrap();
    w.quiet();
    (0..4).for_each(|i| {
        w.online(i, false);
        w.expect(i, |k| matches!(k, osis::core::NotificationKind::Fork(_) | osis::core::NotificationKind::Stranded(_)));
    });
    let removes = |w: &World, by: usize, whom: usize| w.db(by).set_role(t, w.party(whom), None, osis::SetRoleOpts::default()).unwrap();
    for (by, whom) in [(1, 0), (2, 0), (0, 1), (0, 2)] {
        removes(&w, by, whom);
    }
    (0..3).for_each(|i| w.online(i, true));
    w.run();
    w.online(3, true);
    w.run();
    assert!(w.pending(3, t));
    let of = |w: &World, whom: usize| -> osis::Taking {
        let (forks, _) = w.db(3).forks().unwrap();
        forks.into_iter().flatten().find(|f| f.author == w.party(0) && f.actor == Some(w.party(whom).into())).unwrap()
    };
    let first = of(&w, 1);
    w.db(3).choose_side(first.commit, first.actor).unwrap();
    assert!(w.pending(3, t) && of(&w, 1).stands, "node 2's removal is asked about still");
    let second = of(&w, 2);
    w.db(3).choose_side(second.commit, second.actor).unwrap();
    assert!(!w.pending(3, t) && of(&w, 1).stands && of(&w, 2).stands);
    let who: Vec<bool> = (0..3).map(|i| w.db(3).grants(t).unwrap().contains_key(&w.party(i).into())).collect();
    assert_eq!((who, w.read(3, t, 0)), (vec![true, false, false], Some(v)));
}

// promise: fork-side-or-pending
// As above on actor a; node 0 granted a read on y, and node 2 read on y: y, which a holds a
// role on, is pending at node 2 too though node 2 reads it by its own grant, and choosing a side
// in a's fork gives it back.
#[test]
fn what_a_pending_actor_holds_a_role_on_is_pending() {
    let mut w = World::new(28, 3);
    let a = w.mint(0).unwrap();
    w.db(0).set_actor(a, true).unwrap();
    w.share(0, a, 1, Role::Admin).unwrap();
    w.share(0, a, 2, Role::Read).unwrap();
    let y = w.mint(0).unwrap();
    w.db(0).grant(y, a, Role::Read, osis::GrantOpts::default()).unwrap();
    w.share(0, y, 2, Role::Read).unwrap();
    let v = w.write(0, y, 0).unwrap();
    w.quiet();
    hears_both_at_once(&mut w, a, 2);
    for t in [a, y] {
        assert!(matches!(w.db(2).at(t, crate::world::key(0)).get(), Err(osis::Error::Pending { tid }) if tid == t), "{t} pending at node 2");
    }
    w.choose_side(2, a, 0);
    w.quiet();
    assert_eq!(w.read(2, y, 0), Some(v), "y readable once a side of a's fork is chosen");
}

// promise: fork-side-or-pending
// Node 1 leaves t and node 0 grants it read again, or (not having received the leave) lowers it
// from write to read: a leave rests on no authority but node 1's own, so neither is a fork
// (spec/validity.md §1.4, a self-removal's need). Node 2, reading t throughout, lists no fork,
// holds nothing pending and reads on.
#[test]
fn a_leave_and_a_grant_again_leave_readers_reading() {
    let mut w = World::new(28, 3);
    // t: node 0 grants again after the leave; u: node 0 lowers node 1 not having received it
    let (t, u) = (w.mint(0).unwrap(), w.mint(0).unwrap());
    for (x, r) in [(t, Role::Read), (u, Role::Write)] {
        w.share(0, x, 1, r).unwrap();
        w.share(0, x, 2, Role::Read).unwrap();
    }
    w.quiet();
    let leave = |w: &World, x: Tid| w.db(1).leave(w.party(1), x, osis::SetRoleOpts::default()).unwrap();
    leave(&w, t);
    w.quiet();
    leave(&w, u);
    let mut v = vec![];
    for x in [t, u] {
        w.db(0).set_role(x, w.party(1), Some(Role::Read), osis::SetRoleOpts::default()).unwrap();
        v.push(w.write(0, x, 0).unwrap());
    }
    w.quiet();
    for j in [0, 2] {
        let (forks, _) = w.db(j).forks().unwrap();
        assert!(forks.is_empty(), "node {j}: {forks:?}");
    }
    for (x, v) in [(t, v[0]), (u, v[1])] {
        assert_eq!(w.db(0).grants(x).unwrap().get(&w.party(1).into()).map(|g| g.role), Some(Role::Read));
        assert!(!w.pending(2, x));
        assert_eq!(w.read(2, x, 0), Some(v));
    }
}

// promise: fork-side-or-pending
// As above, but node 0 removed a from y before the fork: a holds no role on y on any side, so y,
// which node 2 reads by its own grant, is not pending there.
#[test]
fn what_a_pending_actor_was_removed_from_is_not_pending() {
    let mut w = World::new(28, 3);
    let a = w.mint(0).unwrap();
    w.db(0).set_actor(a, true).unwrap();
    w.share(0, a, 1, Role::Admin).unwrap();
    let y = w.mint(0).unwrap();
    w.db(0).grant(y, a, Role::Read, osis::GrantOpts::default()).unwrap();
    w.db(0).set_role(y, a, None, osis::SetRoleOpts::default()).unwrap();
    w.share(0, a, 2, Role::Read).unwrap();
    w.share(0, y, 2, Role::Read).unwrap();
    let v = w.write(0, y, 0).unwrap();
    w.quiet();
    hears_both_at_once(&mut w, a, 2);
    assert!(w.pending(2, a), "a pending at node 2");
    assert!(!w.pending(2, y), "y, which a no longer holds a role on, is not");
    assert_eq!(w.read(2, y, 0), Some(v));
}

// promise: fork-resolves
// Admins 0 and 1 of t fork; admin 2, on both sides, takes node 0's and removes node 1: the fork ends at every node,
// listed nowhere, and every reader reads node 0's side, node 3 that never chose among them.
#[test]
fn a_fork_ends_once_a_party_is_removed_on_every_side() {
    let (mut w, t) = World::sharing(28, 4, &[Role::Admin, Role::Admin, Role::Read]);
    w.quiet();
    w.fork(t, 0, 1).unwrap();
    let (a, b) = (w.write(0, t, 0).unwrap(), w.write(1, t, 1).unwrap());
    w.quiet();
    if w.log.sides[&t].get(&2) != Some(&0) {
        w.choose_side(2, t, 0);
    }
    w.db(2).set_role(t, w.party(1), None, osis::SetRoleOpts::default()).unwrap();
    w.quiet();
    for j in [0, 2, 3] {
        let (forks, _) = w.db(j).forks().unwrap();
        assert!(forks.is_empty(), "node {j} lists the fork");
        assert_eq!((w.read(j, t, 0), w.read(j, t, 1)), (Some(a), None), "node {j}");
    }
    let _ = b;
}

// promise: convergence
// A reader holding t by its admin's locator redeems a writer's locator of t too: with the admin
// away, it reaches the writer by that locator alone and reads its write (spec/links.md §5).
#[test]
fn a_second_locator_of_a_held_thing_is_dialed() {
    let mut w = World::strangers(28, 3);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Read).unwrap();
    w.share(0, t, 2, Role::Write).unwrap();
    w.hand(2, t, 1).unwrap();
    w.quiet();
    w.online(0, false);
    let v = w.write(2, t, 0).unwrap();
    w.run();
    assert_eq!(w.read(1, t, 0), Some(v));
}

// promise: too-large-refused
// One commit setting 72 aspects of 120 KiB each (inline, each under the chunking threshold) is
// past `MAX_BLOB`: it is refused whole, and no node reads any of it (spec/overview.md, Commits).
#[test]
fn a_commit_past_the_blob_bound_is_refused_whole() {
    let (mut w, t) = World::sharing(28, 2, &[Role::Read]);
    let keys: Vec<_> = (0..72).map(|i| crate::common::untyped(&format!("w:big{i}.0"))).collect();
    let r = crate::common::TestWrites::commit_with(w.db(0), |x| keys.iter().enumerate().try_for_each(|(i, k)| x.at(t, k.clone()).set(&Value::Bytes(vec![i as u8; 120 * 1024]))));
    assert!(r.is_err(), "the commit is refused");
    w.quiet();
    for i in 0..2 {
        assert!(keys.iter().all(|k| w.db(i).at(t, k.clone()).get().unwrap().is_none()), "node {i} reads none of it");
    }
}


// promise: removed-never-held
// A reader removed holds, opens and lists of the thing nothing a node never given a role there
// does, once it has heard of its removal (`World::removed_never_held`).
#[test]
#[ignore = "issues/revoked-holds-what-never-held-lacks.md"]
fn a_removed_reader_holds_what_a_node_never_granted_does() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Write, Role::Read]);
    w.write(0, t, 0).unwrap();
    w.write(1, t, 1).unwrap();
    w.quiet();
    w.remove(0, t, 2).unwrap();
    w.write(0, t, 0).unwrap();
    w.quiet();
    w.check();
    w.removed_never_held();
}

// promise: removed-never-held
// A reader lowered to sync holds what a node only ever given sync does.
#[test]
fn a_reader_lowered_to_sync_holds_what_a_blind_store_does() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Write, Role::Read]);
    w.write(0, t, 0).unwrap();
    w.write(1, t, 1).unwrap();
    w.quiet();
    w.lower(0, t, 2, Some(Role::Sync)).unwrap();
    w.write(0, t, 0).unwrap();
    w.quiet();
    w.check();
    w.removed_never_held();
}

// promise: removed-never-held
// An admin lowered to write, and a writer lowered to read, hold what a node only ever given the
// lower role does: no secret of the role above it.
#[test]
fn a_holder_lowered_holds_what_one_given_the_lower_role_does() {
    for (from, to) in [(Role::Admin, Role::Write), (Role::Write, Role::Read)] {
        let mut w = World::new(28, 3);
        let t = w.mint(0).unwrap();
        w.share(0, t, 1, Role::Write).unwrap();
        w.share(0, t, 2, from).unwrap();
        w.write(0, t, 0).unwrap();
        w.write(2, t, 1).unwrap();
        w.quiet();
        w.db(0).set_role(t, w.party(2), Some(to), osis::SetRoleOpts::default()).unwrap();
        w.log.roles.entry(t).or_default().insert(2, to);
        w.write(0, t, 0).unwrap();
        w.quiet();
        w.check();
        assert_eq!(w.removed_never_held(), 1, "{from:?} to {to:?}");
    }
}

// promise: removed-never-held
// A reader that leaves holds what a node never given a role there does.
#[test]
#[ignore = "issues/revoked-holds-what-never-held-lacks.md"]
fn a_reader_that_left_holds_what_a_node_never_granted_does() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Write, Role::Read]);
    w.write(1, t, 1).unwrap();
    w.quiet();
    w.leave(2, t).unwrap();
    w.quiet();
    w.write(0, t, 0).unwrap();
    w.quiet();
    w.check();
    w.removed_never_held();
}

// promise: removed-never-held
// Node 1 holds write on p, which held read on x and was removed from it; later x gains a reader.
// Node 1 holds of x what a twin does that holds write on q, never granted on x, both holding x
// by a strong: nothing of x's content or of its roster after p left.
#[test]
#[ignore = "issues/revoked-holds-what-never-held-lacks.md"]
fn a_holder_of_a_thing_removed_holds_what_one_never_granted_does() {
    let mut w = World::new(28, 3);
    let x = w.mint(0).unwrap();
    let (p, q) = (mint_unlogged(&w, 0, true), mint_unlogged(&w, 0, true));
    w.log.things.extend([(p, 0), (q, 0)]);
    w.log.held.extend([(p, 0), (q, 0)]);
    w.log.roles.entry(p).or_default().insert(0, Role::Admin);
    w.log.roles.entry(q).or_default().insert(0, Role::Admin);
    w.share(0, p, 1, Role::Write).unwrap();
    w.db(0).grant(x, p, Role::Read, GrantOpts::default()).unwrap();
    w.hand(0, x, 1).unwrap();
    w.write(0, x, 0).unwrap();
    w.quiet();
    assert!(w.read(1, x, 0).is_some(), "node 1 reads x through p");
    w.removed_from(1, x);
    w.db(0).set_role(x, p, None, osis::SetRoleOpts::default()).unwrap();
    w.write(0, x, 0).unwrap();
    w.share(0, x, 2, Role::Read).unwrap();
    w.quiet();
    let t = w.join(4300);
    for i in 0..3 {
        w.contact(i, t).unwrap();
        w.contact(t, i).unwrap();
    }
    w.share(0, q, t, Role::Write).unwrap();
    let me = w.party(t);
    w.expect(t, move |k| matches!(k, N::NotHeld(n) if n.target.0 == x));
    crate::common::TestWrites::commit_with(w.db(t), |c| c.hold(me, x)).unwrap();
    w.quiet();
    w.holds_alike(1, t, x, &[(q, p)], &format!("node 1, a writer of p, removed from {x},"));
    w.check();
}

// promise: removed-never-held
// Node 1 reads p, which reads x; node 1 is removed from p, so loses x too. It then holds of x what a node never granted does, holding x by
// a strong: nothing (spec/keys.md §12 Lost).
#[test]
#[ignore = "issues/revoked-holds-what-never-held-lacks.md"]
fn a_reader_of_a_holder_removed_holds_of_its_thing_what_one_never_granted_does() {
    let mut w = World::new(28, 3);
    let x = w.mint(0).unwrap();
    let p = mint_unlogged(&w, 0, true);
    w.log.things.push((p, 0));
    w.log.held.insert((p, 0));
    w.log.roles.entry(p).or_default().insert(0, Role::Admin);
    w.share(0, p, 1, Role::Read).unwrap();
    w.db(0).grant(x, p, Role::Read, GrantOpts::default()).unwrap();
    w.hand(0, x, 1).unwrap();
    w.write(0, x, 0).unwrap();
    w.quiet();
    assert!(w.read(1, x, 0).is_some(), "node 1 reads x through p");
    w.removed_from(1, x);
    w.remove(0, p, 1).unwrap();
    w.write(0, x, 0).unwrap();
    w.quiet();
    let t = w.join(4400);
    for i in 0..3 {
        w.contact(i, t).unwrap();
        w.contact(t, i).unwrap();
    }
    let me = w.party(t);
    w.expect(t, move |k| matches!(k, N::NotHeld(n) if n.target.0 == x));
    crate::common::TestWrites::commit_with(w.db(t), |c| c.hold(me, x)).unwrap();
    w.quiet();
    w.holds_alike(1, t, x, &[], &format!("node 1, a reader of p, removed from p and so from {x},"));
}

fn told_lost(w: &World, i: usize, t: Tid) -> bool {
    crate::common::notified(w.db(i)).iter().any(|(k, _)| matches!(k, N::LostAccess(x) if x.thing.0 == t))
}

// notes/notifications.md (`lost_access`): node 1 reads t through g and h; it leaves g
// itself, still reading t through h, and is then removed from h: it lost t to another's act, and
// is told so.
#[test]
fn a_leave_then_a_removal_on_another_path_tells_lost_access() {
    let mut w = World::new(28, 2);
    let (t, g, h) = (w.mint(0).unwrap(), w.mint(0).unwrap(), w.mint(0).unwrap());
    for x in [g, h] {
        w.db(0).set_actor(x, true).unwrap();
        w.db(0).grant(t, x, Role::Read, GrantOpts::default()).unwrap();
        w.share(0, x, 1, Role::Read).unwrap();
    }
    let v = w.write(0, t, 0).unwrap();
    w.hand(0, t, 1).unwrap();
    w.quiet();
    assert_eq!(w.read(1, t, 0), Some(v));
    w.leave(1, g).unwrap();
    w.quiet();
    assert_eq!(w.read(1, t, 0), Some(v), "read through h");
    w.removed_from(1, t);
    w.remove(0, h, 1).unwrap();
    w.quiet();
    assert_eq!(w.read(1, t, 0), None);
    assert!(told_lost(&w, 1, t), "told lost access to t");
}

// promise: convergence
// A grant to a stranger reaches a reader pending on the admin's clock, with the record blob
// carrying the grantee's record, which nothing there awaits yet, so the reader lets the blob go.
// Once the grantee writes, the reader awaits its record and fetches the blob again
// (spec/sync-judgement.md §2 Records: kept and fetched while a record it carries is
// awaited; fails without).
#[test]
fn a_record_blob_let_go_is_fetched_again_once_its_record_is_awaited() {
    let mut w = World::strangers(17, 3);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Read).unwrap();
    w.quiet();
    w.skew(0, 6 * 3_600_000);
    // the grantee's own grant waits on the clock too
    w.expect(2, |k| matches!(k, N::Stranded(_)));
    w.grant(0, t, 2, Role::Write, GrantOpts::default()).unwrap();
    w.quiet();
    w.net.advance(6 * 3_600_000);
    w.hand(0, t, 2).unwrap();
    let v = w.write(2, t, 0).unwrap();
    w.quiet();
    w.check();
    assert_eq!(w.read(1, t, 0), Some(v));
}

/// Node `i` commits `v` at aspect `k` of `t` past its own rules, as a hostile node would
/// (`Engine::commit_hostile`), and sends the commit as made to each node of `to`, which takes it
/// as from a peer, judging it (`Ingested::Applied`): the forger's own judgement would serve none
/// of it. The commit.
fn forge(w: &World, i: usize, t: Tid, k: &osis::DynamicAspectKey, v: Value, to: &[usize]) -> osis::internals::RawCommitId {
    let (c, bytes) = osis::internals::with_engine(w.db(i), |e| {
        let mut m = osis::internals::engine::Mutation::new();
        m.set(t, k, &v).unwrap();
        let c = e.commit_hostile(m).unwrap().expect("a commit");
        (c, e.take_forged(&c).expect("its bytes"))
    });
    for &j in to {
        take(w, j, &bytes, Vec::new(), c);
    }
    c
}

/// Node `j` takes commit `c`'s `bytes` as from a peer and judges it.
fn take(w: &World, j: usize, bytes: &[u8], blobs: Vec<(osis::internals::base::BlobId, Vec<u8>)>, c: osis::internals::RawCommitId) {
    osis::internals::with_engine(w.db(j), |e| {
        let r = e.ingest(bytes, blobs).unwrap();
        assert!(matches!(r, osis::internals::engine::Ingested::Applied(x) if x == c), "node {j} took {r:?}");
        e.reexamine().unwrap();
    });
}

// promise: hostile-readers
// A reader commits a write past its own rules, as a hostile node would: it reaches the other
// nodes, which read none of it; the honest writes before and after read as ever.
#[test]
fn a_readers_forged_write_is_read_by_no_one() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Write, Role::Read]);
    let v = w.write(1, t, 0).unwrap();
    w.quiet();
    forge(&w, 2, t, &crate::world::key(0), Value::Int(-1), &[0, 1]);
    w.quiet();
    for i in 0..3 {
        assert_eq!(w.read(i, t, 0), Some(v), "node {i}");
    }
    let after = w.write(1, t, 0).unwrap();
    w.quiet();
    w.check();
    assert_eq!(w.read(2, t, 0), Some(after));
}

// promise: hostile-writers
// A writer's write to an admin-only aspect is refused by its own node; committed past its
// rules, no other node reads it. The admin sees the writer's junk and removes it while it is
// away; what it writes then reaches no one (principles: the floor for a hostile writer).
#[test]
fn a_writer_is_bounded_by_its_role_and_its_removal() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Write, Role::Read]);
    w.quiet();
    let admin_only = crate::common::untyped("w:c^.0");
    let r = crate::common::TestWrites::commit_set(w.db(1), t, admin_only.clone(), &Value::Int(7));
    assert!(matches!(r, Err(osis::Error::Permission { .. })), "{r:?}");
    forge(&w, 1, t, &admin_only, Value::Int(7), &[0, 2]);
    let junk = w.write(1, t, 0).unwrap();
    w.quiet();
    for i in [0, 2] {
        assert_eq!(w.db(i).at(t, admin_only.clone()).get().unwrap(), None, "node {i} reads the forged write");
    }
    assert_eq!(w.read(0, t, 0), Some(junk), "the admin sees the writer's writes");
    w.online(1, false);
    w.remove(0, t, 1).unwrap();
    w.run();
    w.write(1, t, 0).unwrap();
    w.write(1, t, 1).unwrap();
    w.quiet();
    w.check();
    assert_eq!((w.read(0, t, 0), w.read(2, t, 1)), (Some(junk), None), "nothing written after its removal");
}

// promise: own-verification
// A write node 1 alone brings node 2 reads. Writer 1, away while the admin removes it, writes;
// node 2, holding the removal, receives the write from node 1 alone: it judges it by what it
// holds and reads none of it.
#[test]
fn a_write_only_its_removed_writer_carries_is_judged_by_the_receiver() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Write, Role::Read]);
    w.quiet();
    w.online(0, false);
    let before = w.write(1, t, 0).unwrap();
    w.run();
    assert_eq!(w.read(2, t, 0), Some(before), "brought by node 1 alone");
    w.quiet();
    w.online(1, false);
    w.remove(0, t, 1).unwrap();
    w.run();
    w.online(0, false);
    let c = new_commit(&mut w, 1, |w| {
        w.write(1, t, 0).unwrap();
    });
    // node 1, told its removal, would hold the write back: it is sent as made
    let pk = osis::internals::with_engine(w.db(1), |e| e.package(&c).unwrap().expect("its package"));
    take(&w, 2, &pk.bytes, pk.blobs.clone(), c);
    assert_eq!(w.read(2, t, 0), Some(before), "node 2 reads node 1's write on its word");
    w.quiet();
    w.check();
}

/// The one commit node `i` makes in `f`.
fn new_commit(w: &mut World, i: usize, f: impl FnOnce(&mut World)) -> osis::internals::RawCommitId {
    let ids = |w: &World| osis::internals::with_engine(w.db(i), |e| e.commit_ids().into_iter().collect::<BTreeSet<_>>());
    let known = ids(w);
    f(w);
    let new: Vec<_> = ids(w).difference(&known).copied().collect();
    assert_eq!(new.len(), 1, "{new:?}");
    new[0]
}

// promise: no-combining
// Writer 1, cut off from the admin, writes and syncs with node 2 alone; the admin, not holding
// the write, removes node 1. A reader holding the write vouches for nothing (spec/validity.md
// §1.7: a writer's), so the removed writer's write and the reader's holding of it do
// not combine into a write standing: it falls everywhere. Where node 2 is a writer, its
// vouch keeps the write.
#[test]
fn a_cut_write_a_reader_held_falls_where_a_writers_stands() {
    for role in [Role::Read, Role::Write] {
        let (mut w, t) = World::sharing(28, 3, &[Role::Write, role]);
        w.quiet();
        w.online(0, false);
        let v = w.write(1, t, 0).unwrap();
        w.run();
        assert_eq!(w.read(2, t, 0), Some(v), "{role:?}");
        w.online(1, false);
        w.remove(0, t, 1).unwrap();
        w.online(0, true);
        w.run();
        let want = if role == Role::Write { Some(v) } else { None };
        assert_eq!((w.read(0, t, 0), w.read(2, t, 0)), (want, want), "{role:?}");
        w.quiet();
        w.check();
    }
}

// promise: units-for-life
// A thing's thing unit outlives its rotations: the entries of a write node 2 held under it
// before node 1's removal (a rotation) it holds there still, beside what was written after;
// node 2, away for the removal, catches up under the same unit.
#[test]
fn a_things_unit_outlives_its_rotations() {
    use osis::internals::engine::sync::Unit;
    let (mut w, t) = World::sharing(28, 3, &[Role::Write, Role::Read]);
    let first = new_commit(&mut w, 0, |w| {
        w.write(0, t, 0).unwrap();
    });
    w.quiet();
    let held = |w: &World, i: usize| osis::internals::held_entries(w.db(i), &Unit::thing(t)).unwrap().into_iter().map(|e| e.0).collect::<BTreeSet<_>>();
    let blobs: BTreeSet<_> = osis::internals::with_engine(w.db(2), |e| e.commit_blobs(&first).unwrap().iter().copied().collect());
    let before = held(&w, 2);
    assert!(!blobs.is_empty() && blobs.is_subset(&before));
    let keys = |w: &World| osis::internals::with_engine(w.db(0), |e| e.secrets_held(&t).keys.len());
    let n = keys(&w);
    w.online(2, false);
    w.remove(0, t, 1).unwrap();
    w.run();
    let v = w.write(0, t, 1).unwrap();
    w.quiet();
    w.check();
    assert!(keys(&w) > n, "the removal rotated");
    assert_eq!(w.read(2, t, 1), Some(v));
    let after = held(&w, 2);
    assert!(blobs.is_subset(&after), "the write before the rotation is held under the unit still");
    assert!(after.difference(&before).count() > 0, "beside the write after");
    assert!(osis::internals::unit_status(w.db(2)).keys().filter(|u| u.tid == t).all(|u| [Unit::thing(t), Unit::kept(t)].contains(u)));
}

// promise: transport-blind
// Node 0, away, takes a new transport key and so a new address (`rotate_peer_address`): its
// peers reach it again by its dial entries, and nothing above the transport moves: its node
// thing and role, and what is read; writes made apart meanwhile reach every node.
#[test]
fn a_node_at_a_new_address_syncs_as_before() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Write, Role::Read]);
    w.write(0, t, 0).unwrap();
    w.quiet();
    let party = w.db(0).node();
    w.online(0, false);
    w.db(0).rotate_peer_address().unwrap();
    let (a, b) = (w.write(0, t, 0).unwrap(), w.write(1, t, 1).unwrap());
    w.quiet();
    w.check();
    assert_eq!((w.db(0).node(), w.db(0).role_on(t).unwrap()), (party, Some(Role::Admin)));
    for i in 0..3 {
        assert_eq!((w.read(i, t, 0), w.read(i, t, 1)), (Some(a), Some(b)), "node {i}");
    }
}

// promise: same-thing-other-cost
// Node 0 mints t and makes node 1 an admin, which removes node 0: t keeps its tid and what it
// reads, and node 1 does on it what node 0 did: writes, shares read with node 2 and removes it,
// node 2 then reading nothing written after.
#[test]
fn a_thing_handed_to_another_admin_works_as_one_it_minted() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Admin]);
    let a = w.write(0, t, 0).unwrap();
    w.quiet();
    w.remove(1, t, 0).unwrap();
    w.quiet();
    assert_eq!(w.read(1, t, 0), Some(a));
    w.share(1, t, 2, Role::Read).unwrap();
    let b = w.write(1, t, 1).unwrap();
    w.quiet();
    assert_eq!((w.read(2, t, 0), w.read(2, t, 1)), (Some(a), Some(b)));
    w.remove(1, t, 2).unwrap();
    w.quiet();
    w.write(1, t, 0).unwrap();
    w.quiet();
    w.check();
    assert!(!w.log.after_removal.is_empty(), "the check judges the write after");
}

// promise: same-stuff
// Node 0 mints u with another thing, g, as its mint admin; it then takes admin on u itself and
// removes g, so nothing of how u came to exist holds a role on it. u works as any thing: node 0
// writes, shares read with node 1, which reads, and removes it, node 1 then reading nothing
// written after.
#[test]
fn a_thing_whose_mint_admin_is_gone_works_as_any() {
    let mut w = World::new(28, 2);
    let g = w.mint(0).unwrap();
    w.db(0).set_actor(g, true).unwrap();
    let me = w.party(0);
    let u = crate::common::TestWrites::commit_with(w.db(0), |x| {
        let u = x.create(g, None)?;
        x.hold(me, u)?;
        Ok(u)
    })
    .unwrap();
    w.db(0).grant(u, me, Role::Admin, GrantOpts::default()).unwrap();
    w.db(0).set_role(u, g, None, osis::SetRoleOpts::default()).unwrap();
    w.log.things.push((u, 0));
    w.log.roles.entry(u).or_default().insert(0, Role::Admin);
    w.log.held.insert((u, 0));
    let a = w.write(0, u, 0).unwrap();
    w.share(0, u, 1, Role::Read).unwrap();
    w.quiet();
    assert_eq!(w.read(1, u, 0), Some(a));
    w.remove(0, u, 1).unwrap();
    w.quiet();
    w.write(0, u, 0).unwrap();
    w.quiet();
    w.check();
    assert!(!w.log.after_removal.is_empty(), "the check judges the write after");
}

// promise: same-stuff
// A node thing, minted with the node's key, is a thing like any other: its node writes there and
// shares read on it with another node, which reads it; removed, that node reads nothing written
// after.
#[test]
fn a_node_thing_is_shared_like_any_thing() {
    let mut w = World::new(28, 2);
    let t = w.party(0);
    w.log.things.push((t, 0));
    w.log.roles.entry(t).or_default().insert(0, Role::Admin);
    w.log.held.insert((t, 0));
    let a = w.write(0, t, 0).unwrap();
    w.share(0, t, 1, Role::Read).unwrap();
    w.quiet();
    assert_eq!(w.read(1, t, 0), Some(a));
    w.remove(0, t, 1).unwrap();
    w.quiet();
    w.write(0, t, 0).unwrap();
    w.quiet();
    w.check();
    assert!(!w.log.after_removal.is_empty(), "the check judges the write after");
}

// promise: options-keep-property
// t keeps the history of one aspect for good and purges the other on replace. A writer replaces a
// marked value at each: a reader lists the replaced one kept, and an attacker holding any node's
// device recovers the one purged on replace from none (spec/history.md §4 Purge on replace,
// notes/principles.md Options keep their property). The replacing value is large, so no
// compaction's cost trigger drops the replaced one: under no setting it stays.
#[test]
fn each_history_option_keeps_its_property() {
    let (mut w, t) = World::sharing(28, 3, &[Role::Write, Role::Read]);
    let (kept, gone) = (crate::common::untyped("w:k.0"), crate::common::untyped("w:p.0"));
    let mut x = crate::common::setting(&[("w:k.0", osis::History::Forever)]);
    // whatever the history promised beside it
    x.rules.insert(crate::common::ak("w:p.0"), osis::core::RetentionEntry { history: Some(osis::History::Forever), purge_on_replace: true, ..Default::default() });
    crate::common::TestWrites::commit_with(w.db(0), |c| c.at(t, osis::core::RETENTION).set(&x)).unwrap();
    w.quiet();
    for i in 0..3 {
        w.record(i);
    }
    let mark = |s: &str| format!("{s}{}", "x".repeat(300));
    let (k0, p0) = (mark("KEPT-OLD-5b1e"), mark("PURGED-OLD-93ac"));
    let write = |w: &World, k: &str, p: &str| {
        crate::common::TestWrites::commit_with(w.db(1), |c| {
            c.at(t, kept.clone()).set(&Value::Str(k.into()))?;
            c.at(t, gone.clone()).set(&Value::Str(p.into()))
        })
        .unwrap()
    };
    write(&w, &k0, &p0);
    w.quiet();
    write(&w, "new", &"n".repeat(4000));
    w.quiet();
    let scope = osis::Scope::Aspects(vec![(t, kept.name())]);
    let page = w.db(2).writes(&scope, &osis::CommitQuery::default()).unwrap();
    assert!(page.commits.iter().any(|c| matches!(c.at(t, kept.clone()).map(|p| p.body), Some(osis::Body::Held(Some(Value::Str(s)))) if s == k0)), "the kept write is listed");
    for i in 0..3 {
        let found = w.forensic(i);
        let found = |m: &str| found.iter().any(|b| b.windows(16).any(|x| x == &m.as_bytes()[..16]));
        assert!(!found(&p0), "node {i}: the value purged on replace recovered");
        assert!(found(&k0), "node {i}: the kept value is held");
    }
}

// promise: common-synced
// Node 2, connected to node 1 since a moment ago, redeems its locator. Node 1 comes to act for a
// thing of node 0's meanwhile, so closes the connection to prove that thing, and has no address to
// dial node 2 at. The join (`JOIN_MS`) does not wait out node 2's redial pause.
#[test]
fn a_join_does_not_wait_out_its_sharers_new_claim() {
    let mut w = World::strangers(1, 3);
    w.contact(1, 2).unwrap();
    let a = w.mint(0).unwrap();
    w.run();
    let b = w.mint(1).unwrap();
    w.share(0, a, 1, Role::Write).unwrap();
    w.share(1, b, 2, Role::Read).unwrap();
}

// promise: convergence
// Admin 0 of an organization that administers t, not holding t itself, removes admin 1, who had let node 3 write t; admin 2,
// whose node had that grant, is away. Node 3 hears of the removal and is out. It is in again once node 2 is back and says so
// unasked (spec/validity.md §1.8), and reads what node 2 had of its writes, with nobody writing anything; what it had sent to
// nobody is gone (issues/unsent-writes-of-one-put-back.md).
#[test]
fn whom_a_removed_admin_let_in_waits_for_another_admin() {
    use crate::common::{TestWrites as _, s, untyped};
    let mut w = World::strangers(28, 4);
    let org = w.mint(0).unwrap();
    w.db(0).set_actor(org, true).unwrap();
    for j in [1, 2] {
        w.share(0, org, j, Role::Admin).unwrap();
    }
    w.contact(0, 3).unwrap();
    w.contact(2, 3).unwrap();
    w.run();
    let one = w.party(1);
    let t = w.db(1).commit_with(|x| { let t = x.create(org, None)?; x.hold(one, t)?; Ok(t) }).unwrap();
    w.hand(1, t, 2).unwrap();
    w.share(1, t, 3, Role::Write).unwrap();
    w.run();
    let write = |w: &World, k: &str| w.db(3).commit_with(|x| x.at(t, untyped(k)).set(&s(k))).unwrap();
    let stands = |w: &World, i: usize| (w.db(i).role_on(t).unwrap(), ["t:a.0", "t:b.0"].map(|k| w.db(i).at(t, untyped(k)).get().unwrap().is_some()));
    write(&w, "t:a.0");
    w.run();
    w.online(1, false);
    w.online(2, false);
    write(&w, "t:b.0");
    w.removed_from(3, t);
    w.db(0).set_role(org, one, None, Default::default()).unwrap();
    w.run();
    assert_eq!(stands(&w, 3), (None, [false; 2]));
    w.online(2, true);
    w.run();
    assert_eq!(stands(&w, 2), (Some(Role::Admin), [true, false]));
    assert_eq!(stands(&w, 3), (Some(Role::Write), [true, false]));
    write(&w, "t:b.0");
    w.run();
    assert_eq!(stands(&w, 2).1, [true; 2]);
}
