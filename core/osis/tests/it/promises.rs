//! Promise tests (notes/test-design.md, The world): each names the promise it shows in a
//! `// promise: <id>` line (notes/promises.md); `tools/promises.py` lists them by promise.

use crate::world::{World, driver};
use osis::{GrantOpts, Role};

// promise: convergence
// Nodes apart write the same aspect and others; once they exchange what they hold, every
// holder reads alike, also one that restarted meanwhile.
#[test]
fn writes_made_apart_read_alike_once_exchanged() {
    let mut w = World::new(0, 3);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Write).unwrap();
    w.share(0, t, 2, Role::Read).unwrap();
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
}

// promise: no-taking-back
// A removed reader reads nothing written after its removal by a writer that received it,
// though the reader was offline when it was removed.
#[test]
fn a_removed_reader_reads_nothing_written_after() {
    let mut w = World::new(1, 3);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Write).unwrap();
    w.share(0, t, 2, Role::Read).unwrap();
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
    let mut w = World::new(2, 2);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Write).unwrap();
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

// promise: wrong-clock
// A node whose clock runs six hours ahead (past `MAX_DRIFT_MS`, and past what a quiet's runs move
// the clock) writes: the others wait for that
// write until their clocks reach it, and meanwhile their own writes reach everyone at once.
#[test]
fn a_clock_far_ahead_delays_only_its_own_writes() {
    let mut w = World::new(3, 3);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Write).unwrap();
    w.share(0, t, 2, Role::Read).unwrap();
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

// promise: availability-only, blind-store-only-copy
// A reader whose admin is away syncs through a node keeping the thing in a blind store, which reads
// nothing of it.
#[test]
fn a_reader_reads_through_a_node_keeping_it_in_a_blind_store() {
    let mut w = World::new(4, 3);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Sync).unwrap();
    w.share(0, t, 2, Role::Read).unwrap();
    w.quiet();
    w.online(2, false);
    let v = w.write(0, t, 0).unwrap();
    w.run();
    w.online(0, false);
    w.online(2, true);
    w.run();
    assert_eq!(w.read(2, t, 0), Some(v), "through the blind store");
    assert_eq!(w.read(1, t, 0), None, "the blind store reads nothing");
    w.quiet();
    w.check();
}

// promise: offline-returns
// A node loses power with a write no other node has: it starts again on its store, and the
// write reaches the others.
#[test]
fn a_write_outlives_a_power_loss_and_converges() {
    let mut w = World::new(5, 2);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Write).unwrap();
    w.online(1, false);
    let v = w.write(1, t, 1).unwrap();
    w.power_loss(1);
    w.quiet();
    w.check();
    assert_eq!(w.read(0, t, 1), Some(v));
}

// promise: convergence, reader-learns-only-what-it-may, no-taking-back, crdt-ops, common-synced
// The random driver over any history (notes/test-design.md, The world): every quiet checks the
// promises `World::check` names, and every node's end checks run at its close (debug builds).
// Seeds: OSIS_WORLD_START, OSIS_WORLD_SEEDS (default 0..16; 0..160 under OSIS_FULL=1).
#[test]
#[ignore = "property"]
fn promises_hold_of_any_history_plain() {
    let seeds = osis::internals::base::testenv::Seeds::from_env("OSIS_WORLD_START", "OSIS_WORLD_SEEDS", osis::internals::base::testenv::large(0..160));
    let reached = seeds.run("promises_hold_of_any_history_plain", |s| format!("OSIS_WORLD_START={s} OSIS_WORLD_SEEDS=1"), |s| driver::history(s, 3, 120));
    osis::internals::base::testenv::reach_floor("values written after a removal", reached.iter().map(|r| r.0), 2, 1);
    osis::internals::base::testenv::reach_floor("values superseded", reached.iter().map(|r| r.1), 5, 1);
    osis::internals::base::testenv::reach_floor("durable writes failed", reached.iter().map(|r| r.2), 1, 2);
    osis::internals::base::testenv::reach_floor("readers reached only by a locator", reached.iter().map(|r| r.3), 1, 8);
}


// promise: common-synced
// A reader removed and granted again, told by a locator as the first time, reads the thing's
// current value again.
#[test]
fn a_reader_granted_again_reads_by_a_locator() {
    let mut w = World::new(9, 2);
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
    let mut w = World::new(11, 3);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Write).unwrap();
    w.share(0, t, 2, Role::Read).unwrap();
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

// promise: offline-operations
// A node with no peer online mints, grants, writes, clears, makes a locator, removes a reader and
// lowers a writer to sync; once its peers are reached, each reads what was done.
#[test]
fn every_operation_completes_with_no_peer_online() {
    let mut w = World::new(12, 3);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Read).unwrap();
    w.share(0, t, 2, Role::Write).unwrap();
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
    let mut w = World::new(13, 3);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Write).unwrap();
    w.share(0, t, 2, Role::Write).unwrap();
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
    let mut w = World::new(14, 2);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Write).unwrap();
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
    let mut w = World::new(15, 3);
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
// does not box node 2 at. Once they meet, an admin re-seals node 2 at node 1's epoch, and node 2
// reads what node 1 writes under it (spec/keys.md §14 Re-seal; fails with re-seals off).
#[test]
fn a_grant_raced_by_a_rotation_reads_once_resealed() {
    let mut w = World::new(16, 4);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Admin).unwrap();
    w.share(0, t, 3, Role::Read).unwrap();
    w.quiet();
    w.online(1, false);
    w.remove(1, t, 3).unwrap();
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
#[ignore = "issues/stranger-pends-removed-readers-commit.md"]
fn a_removed_readers_commits_leave_no_stranger_pending() {
    let mut w = World::strangers(17, 3);
    let t = w.mint(0).unwrap();
    w.share(0, t, 1, Role::Read).unwrap();
    w.remove(0, t, 1).unwrap();
    w.share(0, t, 2, Role::Write).unwrap();
    w.quiet();
    w.check();
}
