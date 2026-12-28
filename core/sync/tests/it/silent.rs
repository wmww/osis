//! Silent peers (spec/sync-streams.md §1 Stall): a peer that stays connected but never gives
//! what it owes (a report of what it is served, an answer to a statement) holds no wait past the
//! stall bound, and a slow honest one is not cut. World: deletes.rs's `four` (node 0 admin,
//! node 1 keeping thing 0 in a blind store, nodes 2 and 3 writers).

use crate::deletes::four;
use crate::harness::lies::Lie;
use crate::harness::{Loss, Seen, World, bare_pair};
use osis_base::{Ak, Tid, Value};
use osis_engine::Mutation;
use osis_sync::session::STALL_TIMEOUT_MS;
use osis_sync::{ConnId, Out};
use osis_sync::types::{Scope, Waiting};

/// Node `i` writes a value of thing `t`.
fn write(w: &mut World, i: usize, t: Tid) {
    w.write(i, |e| {
        let mut m = Mutation::new();
        m.set(t, &Ak::new("u:n.0").unwrap(), &Value::Str(format!("by {i}"))).unwrap();
        e.commit(m).unwrap().unwrap();
    });
}

/// Steps the world one input at a time until node `i`'s wait on thing `t` is done, for at most
/// `ms`: the time it took, none if it never was.
fn synced_within(w: &mut World, i: usize, t: Tid, ms: u64) -> Option<u64> {
    let start = w.now().0;
    loop {
        if w.wait(i, Scope::Thing(t)) == Waiting::Done {
            return Some(w.now().0 - start);
        }
        if w.now().0 - start > ms || !w.step_or_wake() {
            return None;
        }
    }
}

// spec/sync-streams.md §1 (Stall: the peer owes a report of each message asking one),
// spec/sync-status.md §1 (caught up; heard out), §3 (`wait_synced`): writer 3 stays connected
// and pulls on but never reports what writer 2 serves it, so it is never caught up as writer
// 2's source and writer 2's wait on thing 0 never ends while it stays. The report it owes stops
// moving, so writer 2 closes the connection within the stall bound and the wait ends. Fails with
// the stall clock following requests alone.
#[test]
fn a_source_that_never_reports_holds_a_wait_to_the_stall_bound() {
    let (mut w, t, _) = four();
    w.lie(3, Some(Lie::Unreporting));
    write(&mut w, 2, t);
    let took = synced_within(&mut w, 2, t, 4 * STALL_TIMEOUT_MS);
    assert!(took.is_some_and(|ms| ms <= 2 * STALL_TIMEOUT_MS), "writer 2 synced within the stall bound: {took:?}");
}

// spec/sync-status.md §2 Held elsewhere: whenever writer 2's wait on a write ends, somebody else holds it: with writer
// 2 cut off for good at that moment, and what it sent last lost, writer 3 reads the write. Fails with a reader counted as
// holding what it reported applied, as it reports before it has fetched the bytes.
#[test]
fn a_wait_ends_only_once_another_node_holds_the_write() {
    let (mut w, t, _) = four();
    write(&mut w, 2, t);
    synced_within(&mut w, 2, t, STALL_TIMEOUT_MS).expect("writer 2 synced");
    for i in [0, 1, 3] {
        w.sever(2, i);
    }
    w.run();
    assert_eq!(w.engine(3).get(&t, &Ak::new("u:n.0").unwrap()).unwrap(), Some(Value::Str("by 2".into())));
}

// spec/sync-streams.md §1 (Stall: the peer owes an answer to each statement page),
// spec/sync-set.md §3 (To be waited for: a naming unanswered on a connection up): writer 3
// answers every request and states its own naming but answers none of writer 2's, so writer 2's
// naming of a thing both now hold is never answered there; writer 2 closes the connection once
// the answer it owes stops moving (writer 3, answered, owes it nothing to close for).
// Fails with the stall clock following requests alone (the connection stays up, the naming
// waited on, for good).
#[test]
fn a_peer_that_never_answers_a_naming_is_closed_at_the_stall_bound() {
    let (mut w, _, _) = four();
    w.lie(3, Some(Lie::Unanswering));
    w.trace = true;
    let between = |w: &World, i: usize, j: usize| w.links_of(i).into_iter().filter(|(_, k)| *k == j).map(|(c, _)| c).collect::<Vec<_>>();
    let to3 = |w: &World| between(w, 2, 3);
    let before = to3(&w);
    let at3 = between(&w, 3, 2);
    assert!(!before.is_empty(), "writers 2 and 3 are connected");
    // a new thing writer 2 and 3 both hold: each names it to the other
    crate::harness::play(&mut w, &[crate::harness::Step::New(0), crate::harness::Step::Grant(0, 1, 2, crate::harness::history::Gives::Writes), crate::harness::Step::Grant(0, 1, 3, crate::harness::history::Gives::Writes)]);
    w.advance(2 * STALL_TIMEOUT_MS);
    assert!(before.iter().all(|c| !to3(&w).contains(c)), "the connection closed");
    assert!(w.seen.iter().any(|s| matches!(s, Seen::Closed { node: 3, conn } if at3.contains(conn))), "writer 2 closed it");
}

// spec/sync-streams.md §1 (Stall: what is owed moves), spec/overview.md Convergence: every send
// held back 40 s, a third of the stall bound, so each answer comes most of a stall bound after
// what it answers; writer 2's write still syncs and no connection closes.
#[test]
fn a_slow_honest_peer_is_not_cut() {
    let (mut w, t, _) = four();
    w.trace = true;
    w.net.loss = Loss { delay: 1000, delay_ms: STALL_TIMEOUT_MS / 3, ..Loss::NONE };
    let links = w.links_of(2);
    write(&mut w, 2, t);
    assert!(synced_within(&mut w, 2, t, 4 * STALL_TIMEOUT_MS).is_some(), "writer 2 synced");
    assert!(!w.seen.iter().any(|s| matches!(s, Seen::Closed { .. } | Seen::Down { .. })), "nothing closed");
    assert_eq!(w.links_of(2), links, "the same connections");
}

// spec/sync-streams.md §1 (Stall), spec/sync-transport.md §1: in a world, a dialer whose peer
// sends no Hello (mute), or never answers its Prove (deaf), closes the connection at its tick
// `STALL_TIMEOUT_MS` after it came up, not before; the close reaches the peer.
#[test]
fn silent_peers_close_at_the_tick() {
    for deaf in [false, true] {
        let mut w = bare_pair();
        if deaf {
            w.net.deaf.insert(1);
        } else {
            w.net.mute.insert(1);
        }
        w.trace = true;
        let to = w.address(1);
        w.apply_as(0, vec![Out::Dial(ConnId(1), to)]);
        let closed = |w: &World| w.seen.iter().any(|s| matches!(s, Seen::Closed { node: 1, .. }));
        w.advance(STALL_TIMEOUT_MS - 1);
        assert!(!closed(&w), "deaf {deaf}: kept until the bound");
        w.advance(1);
        assert!(closed(&w), "deaf {deaf}: closed at the bound");
    }
}

// spec/sync-opens.md §2, spec/sync-streams.md §1: two world nodes that connect run Hello, proofs and
// pings and go quiet: no deadline left, a handful of deliveries.
#[test]
fn a_connection_goes_quiet() {
    let mut w = bare_pair();
    let to = w.address(1);
    w.apply_as(0, vec![Out::Dial(ConnId(1), to)]);
    let before = w.deliveries;
    w.trace = true;
    w.run();
    assert!(!w.seen.iter().any(|s| matches!(s, Seen::Closed { .. })), "a deadline closed it: {:?}", w.seen);
    assert!(w.deliveries - before < 40, "{} deliveries", w.deliveries - before);
}
