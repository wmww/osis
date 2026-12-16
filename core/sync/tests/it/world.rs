//! The harness itself: worlds run to quiet, and every output a node makes reaches the network.

use crate::harness::{Seen, bare_pair, two_nodes};
use osis_blob::Address;
use osis_sync::{ConnId, Links, Out, apply};

// A world of two nodes, each with its account, runs to quiet: nothing
// in flight, no wake within the horizon.
#[test]
fn two_nodes_run_to_quiet() {
    let mut w = two_nodes();
    w.run();
    assert_eq!(w.len(), 2);
    assert!(w.node(0).account.is_some() && w.node(1).account.is_some());
    assert_ne!(w.node(0).account, w.node(1).account);
    assert!(w.deliveries < 10, "an idle world does almost nothing: {} deliveries", w.deliveries);
}

// Each kind of output is carried out: a dial comes up at both ends (or
// down at the dialer for a key nobody listens with), bytes reach the peer and the sender learns the
// transport took them, a close reaches the peer, a wake ticks the node at its time.
#[test]
fn every_output_reaches_the_network() {
    let mut w = bare_pair();
    w.trace = true;
    let to = w.address(1);
    let nobody = Address { url: to.url.clone(), key: [9; 32] };
    let c = ConnId(1);
    w.apply_as(0, vec![Out::Dial(c, to), Out::Send(c, vec![1, 2, 3]), Out::Close(c), Out::Dial(ConnId(2), nobody)]);
    w.flush();
    // rank 1: node 1's address lists its public address, a direct route
    let acc = ConnId(ConnId::ACCEPTED | 1);
    let want = [
        Seen::Up { node: 0, conn: c, dialed: true, rank: 1 },
        Seen::Up { node: 1, conn: acc, dialed: false, rank: 1 },
        Seen::Bytes { node: 1, conn: acc, len: 3, digest: osis_base::hash::hash(&[1, 2, 3])[..8].try_into().unwrap() },
        Seen::Taken { node: 0, conn: c, bytes: 3 },
        Seen::Down { node: 0, conn: ConnId(2) },
        Seen::Closed { node: 1, conn: acc },
    ];
    assert_eq!(w.seen, want);
    w.run();
    w.seen.clear();
    let at = osis_base::Mono(w.now().0 + 5_000);
    w.apply_as(0, vec![Out::Wake(Some(at))]);
    w.run();
    assert_eq!(w.seen, [Seen::Tick { node: 0, at }]);
}

// notes/sync-driver.md, The step: a wake given as none cancels the one standing, so
// a node that needs no wake is never ticked idle on an old one (its time moving on unasked).
#[test]
fn a_wake_of_none_cancels_the_standing_one() {
    let mut w = bare_pair();
    w.run();
    w.trace = true;
    w.seen.clear();
    w.apply_as(0, vec![Out::Wake(Some(osis_base::Mono(w.now().0 + 5_000)))]);
    w.apply_as(0, vec![Out::Wake(None)]);
    let before = w.now();
    w.run();
    assert!(w.seen.is_empty() && w.now() == before, "no tick: {:?}", w.seen);
}

// A power loss starts the node's monotonic clock again from 0, as a
// process's is, while its wall clock and the other nodes' clocks run on; a wake asked on the
// restarted clock ticks the node at that time.
#[test]
fn power_loss_starts_the_monotonic_clock_again() {
    let mut w = bare_pair();
    w.advance(10_000);
    let (wall, other) = (w.node_now(0), w.engine(1).mono());
    assert!(w.engine(0).mono().0 > 10_000);
    w.power_off(0);
    w.power_on(0);
    w.run();
    assert!(w.engine(0).mono().0 < 10_000, "started again: {:?}", w.engine(0).mono());
    assert!(w.node_now(0) >= wall && w.engine(1).mono() >= other);
    w.trace = true;
    let at = osis_base::Mono(w.engine(0).mono().0 + 5_000);
    let due = w.now().0 + 5_000;
    w.apply_as(0, vec![Out::Wake(Some(at))]);
    w.run();
    assert_eq!(w.seen, [Seen::Tick { node: 0, at }]);
    assert_eq!(w.now().0, due, "at its time in the world");
}

#[derive(Default)]
struct Record(Vec<String>);

impl Links for Record {
    fn dial(&mut self, conn: ConnId, _: &Address) {
        self.0.push(format!("dial {}", conn.0));
    }
    fn send(&mut self, conn: ConnId, _: &[u8]) {
        self.0.push(format!("send {}", conn.0));
    }
    fn close(&mut self, conn: ConnId) {
        self.0.push(format!("close {}", conn.0));
    }
    fn wake(&mut self, at: Option<osis_base::Mono>) {
        self.0.push(format!("wake {at:?}"));
    }
}

// Sync's one place of outputs, notes/sync-driver.md, The step: sends and dials leave
// in the order made, closes after them, then one wake, the last given (none given: the wake left
// as it was).
#[test]
fn apply_orders_closes_and_the_wake_last() {
    let a = Address { url: String::new(), key: [0; 32] };
    let mut r = Record::default();
    apply(vec![Out::Wake(Some(osis_base::Mono(9))), Out::Close(ConnId(1)), Out::Send(ConnId(2), vec![]), Out::Wake(Some(osis_base::Mono(4))), Out::Dial(ConnId(3), a.clone()), Out::Send(ConnId(1), vec![])], &mut r);
    assert_eq!(r.0, ["send 2", "dial 3", "send 1", "close 1", "wake Some(Mono(4))"]);
    let mut r = Record::default();
    apply(vec![Out::Dial(ConnId(3), a)], &mut r);
    assert_eq!(r.0, ["dial 3"]);
}

// The storm cap counts one run, a run being bounded in time by its
// horizon: a node powered off across runs is redialed through each (spec/sync-opens.md §1
// Redial), which adds up past the cap over several runs with no run looping, and storms none.
#[test]
fn the_storm_cap_counts_one_run() {
    use crate::harness::{Step::*, contacts, play};
    let mut w = contacts();
    play(&mut w, &[PowerOff(1), Run]);
    let one = w.deliveries;
    assert!(one > 10, "redials toward the node powered off: {one} deliveries");
    w.cap = 2 * one;
    play(&mut w, &[Run, Run, Run, Run]);
    assert!(w.deliveries > w.cap, "the runs together pass the cap: {} of {}", w.deliveries, w.cap);
}

// Own commits nodes write with the clock standing are capped
// (`WRITE_CAP`): duties writing without end fail at it, the message naming the cap; a script's
// own writes count nothing.
#[test]
fn own_commits_written_with_the_clock_standing_are_capped() {
    use crate::harness::script::*;
    let script = [New(0), Give(0, 0, Holder::Node(1), Reads), Strong(1, None, 0), Run, Unpair(0, 2), Run];
    let mut w = crate::harness::history::world_of(0, 2, 3);
    w.write_cap = 0;
    let storm = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::harness::play(&mut w, &script)));
    let e = storm.expect_err("a duty written in a run");
    let m = e.downcast_ref::<String>().expect("a message");
    assert!(m.contains("storm: past the cap of 0 own commits written with the clock standing"), "{m}");
}
