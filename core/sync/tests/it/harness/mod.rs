//! The one sync test harness (notes/sync-test-harness.md): a deterministic world of product
//! nodes (engine, store, `osis_sync::Node`) in one process, one manual clock that jumps to the
//! next wake (each node reading its wall clock through its own skew), a seeded rng, and a network of real
//! encoded frames routed by the network map (`netmap`). Every node output goes through
//! `osis_sync::apply` into the network (`Net`, the test `Links`), and every node input through
//! `World::deliver`, the one place a node is stepped: a test can reach a node's engine and status
//! but never its `handle`, so no test can drop an output. Faults are content-blind: the network
//! loses, repeats and delays sends (`Loss`), partitions and cuts; a node's device fails a durable
//! write (`DiskFault`) or loses power; a hostile node is an honest one whose frames pass through
//! a `Lie` (`lies`). Fixtures are worlds built once per process through the product's own flows
//! and copied per test (`fixture`). Random layers write a `Vec<Step>` and replay it with `play`;
//! a failure prints the script, `OSIS_SYNC_SHRINK=1` shrinks it.


pub mod history;
pub mod lies;
pub mod netmap;
pub mod scripted;
pub mod sid;
pub mod trace;

use lies::{Lie, Liar};
use osis_base::testenv::Script;
use osis_base::{Clock, ManualClock, Tid, Time};
use osis_crypto::{RngCore, SeededRng};
use osis_engine::Engine;
use osis_proto::FrameDecoder;
use osis_blob::{Address, Unit};
use osis_store::{Fault, Faults, MemoryBackend, MemoryRoot};
use osis_sync::{ConnId, Input, Links, Node, NodeKey, Out, Store, SyncConfig, apply};
use netmap::{NetMap, Route, Uplink, Who};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

/// Deliveries one `run` may make before it panics as a storm, unless a test sets its own
/// (`World::cap`). The rule-test layer's cap (notes/sync-test-harness.md, What a world offers).
pub const RULE_CAP: u64 = 2_000;

/// The cap a rule test sets (`World::cap`) whose runs carry more than `RULE_CAP` allows: a node
/// away for hours and redialed, four nodes reconciling after a split, a store moved. About 2.5x
/// the most such a test makes in one run (3,920). At 0 every such test storms; at infinity a
/// storm in one hangs the test instead of failing it in seconds.
pub const WIDE_CAP: u64 = 10_000;

/// Deliveries one `run` of a wide hand world may make before it panics as a storm: over 3x the
/// most one run made in any history it was set from (4,455, a lossy three-account history; a
/// history's median run 10). A run is bounded in time by its horizon, so what is paced by time (redials toward an
/// unreachable peer) stays under it, however many runs a history has. At 0 every history storms;
/// at infinity a livelock runs until the seed timeout (600 CPU-s) instead of failing in seconds.
pub const STORM_CAP: u64 = 15_000;

/// Own commits the nodes of a world may write in one `run` with its clock standing (no wake
/// fired between them) before it panics as a storm: duties undoing each other, writing without
/// end. Such a loop grows what every later delivery reads, so it passed the seed timeout (600
/// CPU-s) long before `STORM_CAP` (a rotation and a re-seal, 2 commits a turn); this fails it in
/// about a minute. Over 3x the most any default test, differential seed or simulation writes
/// (18, a full-size differential seed). At 0 any duty a node writes in a run storms; at infinity
/// such a loop runs to the seed timeout.
pub const WRITE_CAP: u64 = 60;

/// Settle rounds one step may take before the world panics: a settle loop that never ends is
/// two modules undoing each other's acts. A round runs again only for an act a module reads, so
/// a step takes a few. At 0 every step fails; at infinity such a loop hangs the test instead of
/// failing it.
pub const ROUND_CAP: u64 = 16;

/// How far ahead `run` looks for a wake before it calls the world quiet: an hour of simulated
/// time (`World::horizon_ms`). At 0, quiet is an empty queue, timers never run; at infinity a
/// node with a periodic timer is never quiet and runs into the delivery cap.
pub const HORIZON_MS: u64 = 3_600_000;

/// The world's start time (any fixed value).
pub const START: Time = Time(1_700_000_000_000);

/// A node's clock: the world's, its wall clock moved by the node's skew (`World::skew`), its
/// monotonic clock started again from 0 at each power loss (`World::power_off`), as a process's
/// is (`SystemClock`).
#[derive(Debug)]
pub struct NodeClock {
    world: Arc<ManualClock>,
    skew: AtomicI64,
    /// The world's monotonic clock at the node's last power loss (0 before any).
    boot: AtomicU64,
}

impl NodeClock {
    fn new(world: Arc<ManualClock>) -> NodeClock {
        NodeClock { world, skew: AtomicI64::new(0), boot: AtomicU64::new(0) }
    }

    fn boot(&self) -> u64 {
        self.boot.load(Ordering::SeqCst)
    }
}

impl Clock for NodeClock {
    fn now_wall_ms(&self) -> Time {
        Time(self.world.now_wall_ms().0.saturating_add_signed(self.skew.load(Ordering::SeqCst)))
    }
    /// The world's since the last power loss: a skew moves the wall clock alone.
    fn mono(&self) -> osis_base::Mono {
        osis_base::Mono(self.world.mono().0.saturating_sub(self.boot()))
    }
}

/// A node's durable state (engine and store, each a backend and its root record) on one device
/// with one fault plan: it survives a power loss, and the node reopens over it.
#[derive(Clone)]
struct Disks {
    engine: (MemoryBackend, MemoryRoot),
    store: (MemoryBackend, MemoryRoot),
    faults: Faults,
}

impl Disks {
    fn new() -> Disks {
        let f = Faults::new();
        let pair = || (MemoryBackend::with_faults(f.clone()), MemoryRoot::with_faults(f.clone()));
        Disks { engine: pair(), store: pair(), faults: f }
    }

    fn power_cut(&self) {
        self.engine.0.power_cut();
        self.engine.1.power_cut();
        self.store.0.power_cut();
        self.store.1.power_cut();
    }

    /// Tests of copies: inside the same `osis_base::copying` as the node's copy, so the copy's
    /// handles are the copied node's (one plan stays one plan).
    fn test_copy(&self) -> Disks {
        Disks { engine: (self.engine.0.test_copy(), self.engine.1.test_copy()), store: (self.store.0.test_copy(), self.store.1.test_copy()), faults: self.faults.test_copy() }
    }
}

/// One world node.
pub struct WNode {
    pub node: Node,
    disks: Disks,
    /// The node's store, the handle its node holds (tests reach its rows directly).
    pub store: Store,
    clock: Arc<NodeClock>,
    pub key: NodeKey,
    /// Its account (notes/accounts.md): the thing it acts for, signing as its node thing.
    pub account: Option<Tid>,
    /// Its account's profile thing.
    pub profile: Option<Tid>,
}

/// One delivery, as `World::trace` records it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    Up { node: usize, conn: ConnId, dialed: bool, rank: u8 },
    /// `digest`: the first 8 bytes of the bytes' BLAKE3, so a replay that sends other bytes differs.
    Bytes { node: usize, conn: ConnId, len: usize, digest: [u8; 8] },
    Taken { node: usize, conn: ConnId, bytes: u64 },
    Closed { node: usize, conn: ConnId },
    Down { node: usize, conn: ConnId },
    /// `at`: the node's monotonic clock then.
    Tick { node: usize, at: osis_base::Mono },
    Wrote { node: usize },
    Discovered { node: usize, key: [u8; 32] },
}

impl Seen {
    fn of(node: usize, input: &Input, mono: osis_base::Mono) -> Seen {
        match input {
            Input::Up { conn, rank, dialed, .. } => Seen::Up { node, conn: *conn, dialed: *dialed, rank: *rank },
            Input::Bytes { conn, bytes } => Seen::Bytes { node, conn: *conn, len: bytes.len(), digest: osis_base::hash::hash(bytes)[..8].try_into().unwrap() },
            Input::Taken { conn, bytes } => Seen::Taken { node, conn: *conn, bytes: *bytes },
            Input::Closed { conn } => Seen::Closed { node, conn: *conn },
            Input::Down { conn, .. } => Seen::Down { node, conn: *conn },
            Input::Tick => Seen::Tick { node, at: mono },
            Input::Wrote => Seen::Wrote { node },
            Input::Discovered { addr } => Seen::Discovered { node, key: addr.key },
        }
    }
}

/// The network's content-blind faults, per send of bytes, each in thousandths: the send is lost
/// and its connection resets (`drop`: an ordered stream never delivers past a hole, so both ends
/// are told it closed); it arrives, then its connection resets (`dup`: its sender cannot tell it
/// arrived and sends it again on a later connection, the one way a message repeats over an
/// ordered stream, which never repeats within itself); or it is held back 1..=`delay_ms` ms
/// (`delay`), later bytes on its connection queued behind it, so delay reorders across
/// connections, never within one. Drawn from the world's seed in send order; all zero, nothing
/// is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Loss {
    pub drop: u16,
    pub dup: u16,
    pub delay: u16,
    pub delay_ms: u64,
}

impl Loss {
    pub const NONE: Loss = Loss { drop: 0, dup: 0, delay: 0, delay_ms: 0 };

    fn none(&self) -> bool {
        self.drop == 0 && self.dup == 0 && (self.delay == 0 || self.delay_ms == 0)
    }
}

/// What a device does at a planned durable write (`osis_store::Fault`), named here so a printed
/// script compiles with `use crate::harness::script::*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskFault {
    /// The write fails without effect.
    Fail,
    /// It reads as written, but its sync fails: a power loss drops it.
    Unsynced,
    /// Power loss at that write.
    Crash,
}

impl DiskFault {
    fn store(self) -> Fault {
        match self {
            DiskFault::Fail => Fault::Fail,
            DiskFault::Unsynced => Fault::Unsynced,
            DiskFault::Crash => Fault::Crash,
        }
    }
}

/// Each blob a node fetched from one peer: how it held the unit it asked it under, per fetch.
pub type Fetches = BTreeMap<osis_base::BlobId, Vec<Option<osis_engine::sync::Holding>>>;

/// The network: links between world nodes, the inputs in flight (queued now, or held back to a
/// time), the wakes asked.
#[derive(Clone, Default)]
pub struct Net {
    pub map: NetMap,
    /// Each end of each connection up: (node, its conn) -> (peer, the peer's conn).
    links: BTreeMap<(usize, ConnId), (usize, ConnId)>,
    queue: VecDeque<(usize, Input)>,
    /// Inputs held back (`Loss::delay`), by (due, order).
    delayed: BTreeMap<(Time, u64), (usize, Input)>,
    /// Per receiving end, the due time of its last held-back input: later ones wait behind it.
    held_until: BTreeMap<(usize, ConnId), Time>,
    held: u64,
    /// The world's time, as the network last saw it.
    now: Time,
    /// Each node's one wake (`Links::wake` replaces it), in world time: a node's waits run on its
    /// monotonic clock, which no skew moves (its boot offset added back: `NodeLinks::boot`).
    wakes: BTreeMap<usize, Time>,
    /// Node pairs a partition separates (lower index first).
    cut_off: BTreeSet<(usize, usize)>,
    online: Vec<bool>,
    accepted: Vec<u64>,
    /// Bytes carried so far.
    pub bytes: u64,
    /// Bytes each node sent each other node, every connection between them summed.
    pub between: BTreeMap<(usize, usize), u64>,
    /// The frames each node sent each other node, per message kind (`Hello`, a `Msg` variant):
    /// (count, bytes with the length prefix). `census` prints it.
    pub frames: BTreeMap<(usize, usize, &'static str), (u64, u64)>,
    /// Set: each blob each node was sent with its entry in a FetchReply by each other node, with
    /// how the receiver held the unit it asked it under when it asked, once per fetch
    /// (`fetched`); off, no frame is decoded for it.
    pub count_fetched: bool,
    pub fetched: BTreeMap<(usize, usize), Fetches>,
    /// Each Fetch out, by its asker's end and id: per blob, how the asker held the unit it
    /// asked it under (`fetched`).
    asks: BTreeMap<(usize, ConnId, u32), BTreeMap<osis_base::BlobId, Option<osis_engine::sync::Holding>>>,
    /// Each end's sent bytes split into frames for `frames`, and whether its Hello went by.
    splitters: BTreeMap<(usize, ConnId), (FrameDecoder, bool)>,
    /// Bytes each end sent on each connection: the transport takes them at once (no buffer), so
    /// each send is answered `Taken` with the total.
    written: BTreeMap<(usize, ConnId), u64>,
    /// Hostile peers: bytes a deaf node is sent, and bytes a mute node sends, are lost (the
    /// transport still takes them).
    pub deaf: BTreeSet<usize>,
    pub mute: BTreeSet<usize>,
    /// Silent routes: a dial to one of these nodes neither comes up nor fails (the dialer's
    /// timeout ends it).
    pub hang: BTreeSet<usize>,
    /// Every dial made: (dialer, its conn, target key).
    pub dials: Vec<(usize, ConnId, [u8; 32])>,
    /// Every dial that came up: (dialer, target node).
    pub ups: Vec<(usize, usize)>,
    pub loss: Loss,
    /// What the faults did so far: (lost, arrived then reset, held back).
    pub faulted: (u64, u64, u64),
    rng_seed: u64,
    ephemerals: u64,
    draws: u64,
}

/// splitmix64: one deterministic draw.
fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

impl Net {
    fn blocked(&self, a: Who, b: Who) -> bool {
        match (a, b) {
            (Who::Node(x), Who::Node(y)) => self.cut_off.contains(&(x.min(y), x.max(y))),
            _ => false,
        }
    }

    /// A fresh ephemeral key for a dialer (spec/sync-transport.md §1): deterministic per world.
    fn ephemeral(&mut self) -> NodeKey {
        self.ephemerals += 1;
        let mut k = [0u8; 32];
        SeededRng::from_u64(self.rng_seed ^ self.ephemerals.rotate_left(17)).fill_bytes(&mut k);
        NodeKey(k)
    }

    /// The next fault draw, in 0..1000.
    fn draw(&mut self) -> u64 {
        self.draws += 1;
        mix(self.rng_seed ^ self.draws.wrapping_mul(0x2545_f491_4f6c_dd1d)) % 1000
    }

    /// `input` to `to`'s end `tc`, `delay` ms from now and never before what that end already
    /// waits for.
    fn push(&mut self, to: usize, tc: ConnId, input: Input, delay: u64) {
        let behind = self.held_until.get(&(to, tc)).copied().filter(|t| *t > self.now);
        let due = Time(self.now.0.saturating_add(delay));
        let due = behind.map_or(due, |b| b.max(due));
        if due > self.now {
            self.held += 1;
            self.delayed.insert((due, self.held), (to, input));
            self.held_until.insert((to, tc), due);
        } else {
            self.enqueue(to, input);
        }
    }

    /// `input` to node `to` now.
    fn enqueue(&mut self, to: usize, input: Input) {
        self.queue.push_back((to, input));
    }

    /// Moves every held-back input due by now to the queue, in order.
    fn release(&mut self) {
        while let Some(e) = self.delayed.first_entry() {
            if e.key().0 > self.now {
                break;
            }
            let (to, input) = e.remove();
            self.enqueue(to, input);
        }
    }

    fn dial(&mut self, from: usize, conn: ConnId, to: &Address) {
        self.dials.push((from, conn, to.key));
        if self.map.node_of(&to.key).is_some_and(|t| self.hang.contains(&t)) {
            return;
        }
        let route = self.map.node_of(&to.key).filter(|t| *t != from && self.online.get(*t) == Some(&true)).and_then(|t| Some((t, self.map.route(from, t, &to.url, |a, b| self.blocked(a, b))?)));
        let Some((target, route)) = route else {
            self.queue.push_back((from, Input::Down { conn, error: "unreachable".into() }));
            return;
        };
        let rank = match route {
            Route::Lan(_) => 0,
            Route::Public | Route::Punch(_) => 1,
            Route::Relay(_) => 2,
        };
        let n = self.accepted.get_mut(target).map(|a| {
            *a += 1;
            *a
        });
        let accepted = ConnId(ConnId::ACCEPTED | n.unwrap_or(0));
        let eph = self.ephemeral();
        self.ups.push((from, target));
        self.links.insert((from, conn), (target, accepted));
        self.links.insert((target, accepted), (from, conn));
        self.queue.push_back((from, Input::Up { conn, peer: NodeKey(to.key), rank, dialed: true, listener: NodeKey(to.key) }));
        self.queue.push_back((target, Input::Up { conn: accepted, peer: eph, rank, dialed: false, listener: NodeKey(to.key) }));
    }

    fn send(&mut self, from: usize, conn: ConnId, bytes: &[u8], store: &Store) {
        // bytes on a connection the peer already closed are lost, as on a transport
        let Some((to, tc)) = self.links.get(&(from, conn)).copied() else { return };
        self.bytes += bytes.len() as u64;
        *self.between.entry((from, to)).or_default() += bytes.len() as u64;
        let (f, hello) = self.splitters.entry((from, conn)).or_default();
        f.push(bytes);
        while let Ok(Some(body)) = f.next_frame() {
            let kind = if std::mem::replace(hello, true) { trace::kind_name(&body) } else { "Hello" };
            let t = self.frames.entry((from, to, kind)).or_default();
            t.0 += 1;
            t.1 += 4 + body.len() as u64;
            if self.count_fetched && (kind == "Fetch" || kind == "FetchReply") {
                match osis_proto::Msg::decode(&body) {
                    Ok(osis_proto::Msg::Fetch { id, ids, .. }) => {
                        let asked = ids.iter().flat_map(|(s, bs)| bs.iter().map(move |b| (*b, store.unit_named(s).and_then(|u| store.holding(&u))))).collect();
                        self.asks.insert((from, conn, id), asked);
                    }
                    Ok(osis_proto::Msg::FetchReply { id, items }) => {
                        let asked = self.asks.get(&(to, tc, id));
                        let per = self.fetched.entry((from, to)).or_default();
                        for f in items.iter().filter(|f| f.entry.is_some()) {
                            per.entry(f.blob_id).or_default().push(asked.and_then(|a| a.get(&f.blob_id).copied()).flatten());
                        }
                    }
                    _ => {}
                }
            }
        }
        let w = self.written.entry((from, conn)).or_default();
        *w += bytes.len() as u64;
        let total = *w;
        if !self.mute.contains(&from) && !self.deaf.contains(&to) {
            self.carry(from, conn, to, tc, bytes);
        }
        self.queue.push_back((from, Input::Taken { conn, bytes: total }));
    }

    /// `bytes` from `from`'s end `conn` to `to`'s end `tc`, through the faults.
    fn carry(&mut self, from: usize, conn: ConnId, to: usize, tc: ConnId, bytes: &[u8]) {
        let bytes = || Input::Bytes { conn: tc, bytes: bytes.to_vec() };
        if self.loss.none() {
            return self.push(to, tc, bytes(), 0);
        }
        let (l, r) = (self.loss, self.draw());
        let (drop, dup, delay) = (u64::from(l.drop), u64::from(l.dup), u64::from(l.delay));
        if r < drop {
            self.faulted.0 += 1;
            self.reset(from, conn);
        } else if r < drop + dup {
            self.faulted.1 += 1;
            self.push(to, tc, bytes(), 0);
            self.reset(from, conn);
        } else if r < drop + dup + delay && l.delay_ms > 0 {
            self.faulted.2 += 1;
            let d = 1 + self.draw() * l.delay_ms / 1000;
            self.push(to, tc, bytes(), d);
        } else {
            self.push(to, tc, bytes(), 0);
        }
    }

    fn close(&mut self, from: usize, conn: ConnId) {
        self.splitters.remove(&(from, conn));
        if let Some((to, tc)) = self.links.remove(&(from, conn)) {
            self.links.remove(&(to, tc));
            self.splitters.remove(&(to, tc));
            self.push(to, tc, Input::Closed { conn: tc }, 0);
        }
    }

    /// `frames`, one line per node pair, kinds by bytes, largest first.
    pub fn census(&self) -> String {
        let all: Vec<_> = self.frames.iter().collect();
        let mut out = String::from("frames sent (kind count/bytes):");
        for pair in all.chunk_by(|x, y| (x.0.0, x.0.1) == (y.0.0, y.0.1)) {
            let mut kinds = pair.to_vec();
            kinds.sort_by_key(|((_, _, k), (_, bytes))| (std::cmp::Reverse(*bytes), *k));
            let kinds: Vec<String> = kinds.iter().map(|((_, _, k), (n, bytes))| format!("{k} {n}/{bytes}")).collect();
            out.push_str(&format!("\n  n{} -> n{}: {}", pair[0].0.0, pair[0].0.1, kinds.join(", ")));
        }
        out
    }

    /// The connection resets: both ends are told it closed.
    fn reset(&mut self, from: usize, conn: ConnId) {
        if self.links.contains_key(&(from, conn)) {
            self.close(from, conn);
            self.push(from, conn, Input::Closed { conn }, 0);
        }
    }

    /// Cuts every connection of `n`, both ends told (its own end only when `tell_self`).
    fn cut(&mut self, n: usize, tell_self: bool) {
        let ends: Vec<_> = self.links.keys().filter(|(m, _)| *m == n).copied().collect();
        for (m, c) in ends {
            if tell_self {
                self.reset(m, c);
            } else {
                self.close(m, c);
            }
        }
    }

    /// The earliest wake of an online node or held-back input due by `until`.
    fn next_due(&self, until: Time) -> Option<Time> {
        let wake = self.wakes.iter().filter(|(n, _)| self.online.get(**n) == Some(&true)).map(|(_, at)| *at).min();
        let held = self.delayed.keys().next().map(|k| k.0);
        [wake, held].into_iter().flatten().min().filter(|at| *at <= until)
    }

    /// `next_due`, else the earliest held-back input past `until`: quiet is no input in flight,
    /// so one a node sent near the horizon still arrives (a timer's write at the horizon grant).
    /// Firing it ticks no wake past `until` (`World::fire`): what follows is the reaction to
    /// messages alone, so a timer chain cannot carry the run past the horizon.
    fn next_quiet(&self, until: Time) -> Option<Time> {
        self.next_due(until).or_else(|| self.delayed.keys().next().map(|k| k.0))
    }
}

/// The `Links` of one node: its outputs into the network.
struct NodeLinks<'a> {
    net: &'a mut Net,
    node: usize,
    /// The node's store: how it holds what it fetches (`Net::fetched`).
    store: &'a Store,
    /// The node's `NodeClock::boot`: its monotonic clock plus this is the world's.
    boot: u64,
}

impl Links for NodeLinks<'_> {
    fn dial(&mut self, conn: ConnId, to: &Address) {
        self.net.dial(self.node, conn, to);
    }

    fn send(&mut self, conn: ConnId, bytes: &[u8]) {
        self.net.send(self.node, conn, bytes, self.store);
    }

    fn close(&mut self, conn: ConnId) {
        self.net.close(self.node, conn);
    }

    fn wake(&mut self, at: Option<osis_base::Mono>) {
        // the world's clock never goes back: its monotonic clock reads as its time
        match at {
            Some(at) => drop(self.net.wakes.insert(self.node, Time(at.0.saturating_add(self.boot)))),
            None => drop(self.net.wakes.remove(&self.node)),
        }
    }
}

/// A world: nodes, the network, one clock, a seeded rng.
pub struct World {
    pub clock: Arc<ManualClock>,
    rng: SeededRng,
    nodes: Vec<WNode>,
    pub net: Net,
    /// Hostile nodes: each one's frames pass through its lie.
    liars: BTreeMap<usize, Liar>,
    /// Nodes that lied in their own log (`Lie::Withhold`, `Lie::Forget`) at some point: what
    /// their peers recorded of their logs stays as told after they tell the truth again.
    pub(crate) lied_log: BTreeSet<usize>,
    /// Paired nodes not yet seen in their account, each with its pairer (`pairs_entered`).
    pairing: BTreeMap<usize, usize>,
    /// Deliveries so far.
    pub deliveries: u64,
    /// `deliveries` when the last `run` began; past `cap` more the world panics as a storm (a
    /// delivery outside any run counts toward the run before it).
    run_from: u64,
    /// How often the last `run` waited for passes under way (`PASS_WAIT_MS` each).
    pub pass_waits: u32,
    /// Deliveries by node since the last `run` began (the storm panic names the busiest).
    delivered: BTreeMap<usize, u64>,
    /// The world time of the last delivery and the own commits nodes wrote at it since the last
    /// `run` began; past `write_cap` the world panics as a storm (`WRITE_CAP`, the default).
    instant: (Time, u64),
    pub write_cap: u64,
    pub cap: u64,
    pub horizon_ms: u64,
    /// Records every delivery in `seen` while set, and whether each step closed its node, and its
    /// sends, in `stepped`.
    pub trace: bool,
    pub seen: Vec<Seen>,
    /// Per step traced: the node, whether the step closed it (`closes`), its sends.
    pub stepped: Vec<(usize, bool, usize)>,
    /// Checks after every script step that no entry whose commit the engine knows is left
    /// unparked from a read secret it awaits (`Node::lost_parks`); an entry that never opened (no
    /// commit known) is outside it (issues/workflow-tools-owed.md, Quiet checks).
    pub parks: bool,
    /// Nodes added from now on record every row and blob their disks are given (`forensic`,
    /// `recorded`), for what an attacker holding a device or watching a store learns.
    pub record: bool,
    /// Nodes closed by a failed durable write (`DiskFault`), each opened again after a power
    /// loss (`reopen_closed`), so far.
    pub closes: u64,
    /// The differential's state: things minted, values written, commits handed to the reference.
    pub history: history::Made,
    /// The fixture this world is a copy of, live in this test.
    fixture: Option<String>,
    /// The per-node trace (`OSIS_SYNC_TRACE`, `trace`); none when off.
    tracer: Option<Box<trace::Tracer>>,
    /// This world's number on its thread, a copy's its own (`next_world`): the world part of
    /// the engine copy id hand probes print (`osis_base::trace::copy`).
    pub id: u32,
    /// The notifications the test expects (`expect`).
    expected: Vec<Expected>,
}

/// A notification a test expects: of the node and the kind given.
pub type Expected = Arc<dyn Fn(usize, &osis_schema::core_types::NotificationKind) -> bool + Send + Sync>;

thread_local! {
    /// Fixtures copied and still live on this thread (one test): a second live copy of one
    /// fixture is refused (one node twice would reuse nonces).
    static LIVE: RefCell<BTreeSet<String>> = const { RefCell::new(BTreeSet::new()) };
    /// Worlds made or copied on this thread so far (`World::id`).
    static WORLDS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// A fresh world number on this thread (`World::id`), from 1.
fn next_world() -> u32 {
    WORLDS.with(|n| {
        n.set(n.get() + 1);
        n.get()
    })
}

impl Drop for World {
    fn drop(&mut self) {
        // the trace's summary
        if self.tracer.is_some() && !osis_base::testenv::quiet() {
            eprintln!("w{} {}", self.id, self.net.census());
        }
        if let Some(k) = self.fixture.take() {
            LIVE.with(|l| l.borrow_mut().remove(&k));
        }
    }
}

impl World {
    /// An empty world, its rng and its faults seeded by `seed` (0 in rule tests), XORed with
    /// `OSIS_SYNC_SALT` if set: by hand, a test whose verdict moves with it reaches its case by
    /// the draws (notes/testing.md, Seeds are 0).
    pub fn new(seed: u64) -> World {
        let seed = seed ^ osis_base::testenv::u64_var("OSIS_SYNC_SALT").unwrap_or(0);
        let mut net = Net { rng_seed: seed ^ 0x6e65_7421, now: START, ..Net::default() };
        net.map = NetMap::default();
        World {
            clock: Arc::new(ManualClock::new(START)),
            rng: SeededRng::from_u64(seed),
            nodes: Vec::new(),
            net,
            liars: BTreeMap::new(),
            lied_log: BTreeSet::new(),
            pairing: BTreeMap::new(),
            deliveries: 0,
            run_from: 0,
            pass_waits: 0,
            delivered: BTreeMap::new(),
            instant: (Time(0), 0),
            write_cap: WRITE_CAP,
            cap: RULE_CAP,
            horizon_ms: HORIZON_MS,
            trace: false,
            seen: Vec::new(),
            stepped: Vec::new(),
            parks: false,
            record: false,
            closes: 0,
            history: history::Made::default(),
            fixture: None,
            tracer: trace::Tracer::from_env().map(Box::new),
            id: next_world(),
            expected: Vec::new(),
        }
    }

    /// The world's time.
    pub fn now(&self) -> Time {
        self.clock.now_wall_ms()
    }

    /// Node `i`'s time: the world's moved by its skew.
    pub fn node_now(&self, i: usize) -> Time {
        self.node(i).clock.now_wall_ms()
    }

    fn set_clock(&mut self, t: Time) {
        if t > self.now() {
            self.clock.set(t);
        }
        self.net.now = self.now();
        self.net.release();
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    fn seed(&mut self) -> u64 {
        self.rng.next_u64()
    }

    /// A new node with an account of its own (`osis_engine::local_peer::make_account`, as the account library's
    /// `Osis::create`), on LAN segment 0 with a public address, listening under a fresh key and
    /// publishing where (`publish`). Settled once.
    pub fn add_node(&mut self) -> usize {
        let i = self.add_bare_node();
        let acc = self.write(i, osis_engine::local_peer::make_account).expect("an account");
        if let Some(n) = self.nodes.get_mut(i) {
            n.account = Some(acc.thing);
            n.profile = Some(acc.profile);
        }
        self.publish(i);
        i
    }

    /// A world (seed 0) of one account's two nodes: node 0 and node 1 paired to it (`pair`), run.
    pub fn paired() -> World {
        let mut w = World::new(0);
        w.add_node();
        w.pair(0);
        w.run();
        w
    }

    /// A new node paired at admin as a node of node `i`'s account (notes/accounts.md
    /// Pairing, as osis-account's `Account::offer_pairing`/`Offering::accept`): it shows its node
    /// thing's public key record, node `i` grants it and hands back A's locator, which it
    /// redeems for its node thing; then it publishes where it is dialed.
    pub fn pair(&mut self, i: usize) -> usize {
        let j = self.add_bare_node();
        let (acc, profile) = (self.node(i).account.expect("an account"), self.node(i).profile);
        let (node, keys) = self.write(j, |e| (e.tid(), e.node_keys().expect("node keys")));
        let pair = |e: &mut Engine| e.pair(&acc, &node, &keys, osis_base::Role::Admin);
        match self.write(i, pair) {
            Err(osis_engine::Error::Store(_)) => drop(self.write(i, pair).expect("pairing again after a store failure")),
            r => drop(r.expect("pair")),
        }
        // A's locator, naming where the pairer is dialed: the new node redeems it for its
        // node thing, entering A by its role at the pairer
        let link = self.locator(i, acc).expect("A's locator");
        self.write(j, |e| e.take_pairing(&acc)).expect("name the account");
        let root = self.engine(j).tid();
        let n = self.node_mut(j);
        assert!(!matches!(n.node.redeem(&link, root), osis_sync::types::Waiting::Never(_)), "A's link redeemed");
        self.deliver(j, Input::Wrote);
        if let Some(n) = self.nodes.get_mut(j) {
            n.account = Some(acc);
            n.profile = profile;
        }
        self.publish(j);
        self.pairing.insert(j, i);
        j
    }

    /// At quiet, each paired node whose pairer it could reach this run (both on, no partition
    /// between them, no loss, no liar) holds its account at a role (notes/accounts.md
    /// Pairing): it entered by the account's locator.
    fn pairs_entered(&mut self) {
        let clean = self.net.loss.none() && self.liars.is_empty();
        for (j, i) in self.pairing.clone() {
            let Some(a) = self.node(j).account else {
                self.pairing.remove(&j);
                continue;
            };
            if !clean || !self.online(i) || !self.online(j) || self.net.cut_off.contains(&(i.min(j), i.max(j))) {
                continue;
            }
            let e = self.engine(j);
            assert!(e.closure_holds(&a) && e.role_on(&a).unwrap().is_some(), "node {j}, paired by node {i}, holds no role on its account at quiet");
            self.pairing.remove(&j);
        }
    }

    /// Node `i` publishes its address as it listens (`Engine::publish_dial`: its entry in the
    /// dial lists of its node thing, its account and the profile), as the product's `listen`
    /// does; then it is stepped.
    pub fn publish(&mut self, i: usize) {
        let (key, items) = (self.node(i).key.0, self.net.map.items(i));
        let also: Vec<Tid> = self.node(i).account.into_iter().chain(self.node(i).profile).collect();
        self.write(i, |e| e.publish_dial(key, items, &also)).expect("publish dial");
    }

    /// Node `i`'s read link to `target` as the product's `make_link` makes it (spec/wire.md §10:
    /// the node's dialable key and where it is reached, as first-contact hints).
    pub fn make_link(&mut self, i: usize, target: Tid, role: osis_base::Role) -> osis_blob::ShareLink {
        let me = self.node(i).account.expect("an account");
        let peers = osis_blob::link_peers(self.node(i).key.0, &self.net.map.items(i), &self.node(i).node.config().dial);
        let spec = osis_engine::flows::LinkSpec { target, role, until: None, peers, single_use: false };
        self.write(i, |e| e.create_link(&me, &spec)).expect("a link").0
    }

    /// Node `i`'s locator of `target` (`Engine::locator`, as the product's `locator`
    /// makes it: the node's dialable key and where it is reached, as first-contact hints); `None`
    /// while the thing `target`'s epochs derive from owns no unit at node `i`.
    pub fn locator(&mut self, i: usize, target: Tid) -> Option<osis_blob::Link> {
        let peers = osis_blob::link_peers(self.node(i).key.0, &self.net.map.items(i), &self.node(i).node.config().dial);
        self.write(i, |e| e.locator(&target, peers)).expect("a locator").map(osis_blob::Link::Locator)
    }

    /// Node `i` grants `holder` `grant` on `t`, then tells it (`tell`), as a grantee handed a
    /// locator is told (core tells no grantee, spec/permissions.md §2.5).
    pub fn told(&mut self, i: usize, t: Tid, holder: Tid, grant: &osis_schema::core_types::Grant) -> osis_engine::Result<osis_engine::flows::Done> {
        // only an actor is granted a role (spec/permissions.md §2.5): made one where node `i` may
        let done = self.write(i, |e| {
            if holder != Tid::PUBLIC {
                let _ = e.set_actor(&holder, true);
            }
            e.grant(&t, &holder, grant)
        })?;
        self.tell(i, t, holder);
        Ok(done)
    }

    /// Node `i` tells `holder` of its role on `t`: each node acting for `holder` (or whose node
    /// thing it is) redeems node `i`'s locator of `t`.
    pub fn tell(&mut self, i: usize, t: Tid, holder: Tid) {
        let to: Vec<usize> = (0..self.len()).filter(|&j| j != i && (self.node(j).account == Some(holder) || self.nodes[j].node.engine().tid() == holder)).collect();
        if !to.is_empty()
            && let Some(link) = self.locator(i, t)
        {
            for j in to {
                self.redeem_any(j, &link);
            }
        }
    }

    /// Where node `i`'s wait on `scope` stands (`Node::wait`).
    pub fn wait(&mut self, i: usize, scope: osis_sync::types::Scope) -> osis_sync::types::Waiting {
        self.node_mut(i).node.wait(scope)
    }

    /// Node `i` redeems `link` (`Node::redeem`), then it is stepped.
    pub fn redeem(&mut self, i: usize, link: &osis_blob::ShareLink) -> osis_sync::types::Waiting {
        self.redeem_any(i, &osis_blob::Link::Share(link.clone()))
    }

    /// Node `i` redeems a link of either format for its account (else its node thing).
    pub fn redeem_any(&mut self, i: usize, link: &osis_blob::Link) -> osis_sync::types::Waiting {
        let n = self.node_mut(i);
        let joiner = n.account.unwrap_or_else(|| n.node.engine().tid());
        let w = n.node.redeem(link, joiner);
        self.deliver(i, Input::Wrote);
        w
    }

    /// A new node with no account, placed and listening as `add_node`'s.
    pub fn add_bare_node(&mut self) -> usize {
        let i = self.nodes.len();
        let seed = self.seed();
        let disks = Disks::new();
        if self.record {
            for b in [&disks.engine.0, &disks.store.0] {
                b.record_history();
            }
        }
        let clock = Arc::new(NodeClock::new(self.clock.clone()));
        let store = Store::open(Box::new(disks.store.0.clone()), Box::new(disks.store.1.clone()), Box::new(SeededRng::from_u64(seed ^ 1))).expect("store");
        let c: Arc<dyn Clock> = clock.clone();
        let engine = Engine::create(Box::new(disks.engine.0.clone()), Box::new(disks.engine.1.clone()), store.cipher(), osis_engine::Config::default(), c, Box::new(SeededRng::from_u64(seed))).expect("engine");
        let mut key = [0u8; 32];
        self.rng.fill_bytes(&mut key);
        let key = NodeKey(key);
        let node = Node::open(engine, store.clone(), SyncConfig { key: Some(key), ..SyncConfig::default() }, Box::new(SeededRng::from_u64(seed ^ 2)));
        self.net.map.place(i, &[0], Uplink::Public, &[]);
        self.net.map.listen(i, key.0);
        self.net.online.push(true);
        self.net.accepted.push(0);
        self.nodes.push(WNode { node, disks, store, clock, key, account: None, profile: None });
        self.tick(i);
        i
    }

    pub fn node(&self, i: usize) -> &WNode {
        self.name_copy(i);
        self.nodes.get(i).expect("no such node")
    }

    /// Node `i`, named as the engine copy this thread runs (`name_copy`).
    pub fn node_mut(&mut self, i: usize) -> &mut WNode {
        self.name_copy(i);
        self.nodes.get_mut(i).expect("no such node")
    }

    /// Debug builds: names node `i` of this world as the engine copy this thread runs
    /// (`osis_base::trace::copy`), at every place the world hands out a node or steps one.
    fn name_copy(&self, i: usize) {
        #[cfg(debug_assertions)]
        osis_base::trace::set_copy(osis_base::trace::Copy { world: self.id, kind: 'n', index: i as u32 });
        let _ = i;
    }

    pub fn online(&self, i: usize) -> bool {
        self.net.online.get(i) == Some(&true)
    }

    /// Node `i`'s engine, for reads. A write goes through `write`.
    pub fn engine(&mut self, i: usize) -> &mut Engine {
        self.node_mut(i).node.engine()
    }

    /// What an attacker holding node `i`'s device recovers (`Engine::forensic`: every row and
    /// blob its engine's and store's disks were given since it was added under `record`).
    pub fn forensic(&mut self, i: usize) -> Vec<osis_store::Recovered> {
        assert!(self.record, "forensic needs a recording world");
        let n = self.node_mut(i);
        let (eb, sb) = (n.disks.engine.0.clone(), n.disks.store.0.clone());
        n.node.engine().forensic(&eb, &sb).expect("forensic")
    }

    /// What node `i`'s two disks hold, engine's then store's: (rows, row bytes, blobs, blob bytes).
    pub fn disk_use(&self, i: usize) -> [(u64, u64, u64, u64); 2] {
        let d = &self.node(i).disks;
        [&d.engine.0, &d.store.0].map(|b| {
            let (rb, bb, bn) = b.held_split();
            (b.dump().len() as u64, rb, bn, bb)
        })
    }

    /// Whether node `i`'s sync store disk holds blob `b`'s bytes (not made again from its seal,
    /// spec/sync-store.md §5 Across units).
    pub fn store_holds_bytes(&self, i: usize, b: &osis_base::BlobId) -> bool {
        use osis_store::Backend;
        self.node(i).disks.store.0.blob_len(b).ok().flatten().is_some()
    }

    /// Debug builds: why node `i` still holds `t` (`Engine::why_kept`; notes/test-harnesses.md,
    /// Why kept and row dumps).
    #[cfg(debug_assertions)]
    pub fn why_kept(&mut self, i: usize, t: &Tid) -> String {
        self.engine(i).why_kept(t)
    }

    /// Debug builds: node `i`'s role on `t` and its secrets (`Engine::why_role`;
    /// notes/test-harnesses.md, Why kept and row dumps).
    #[cfg(debug_assertions)]
    pub fn why_role(&mut self, i: usize, t: &Tid) -> String {
        self.engine(i).why_role(t)
    }

    /// Debug: per node, how it syncs thing `t`, one line each: the units its sync store syncs
    /// with `t` among their things and how (`Store::syncs`), `t`'s own unit where it has a head
    /// (`Engine::unit_head`, "hint" where not established) and those carrying it (`Engine::carrying`). Units as
    /// the trace prints them, so a reader syncing another unit than its writers shows at once.
    pub fn unit_tids_of(&mut self, t: &Tid) -> String {
        (0..self.nodes.len()).map(|i| self.sync_line(i, t)).collect::<Vec<_>>().join("\n")
    }

    /// Node `i`'s line of `unit_tids_of`.
    fn sync_line(&mut self, i: usize, t: &Tid) -> String {
        let s = trace::short;
        let synced: Vec<String> = self.store(i).syncs().into_iter().filter(|(x, _)| x.tid == *t).map(|(x, h)| format!("{} {h:?}", s(&x))).collect();
        let e = self.engine(i);
        osis_base::costs::paused(|| {
            let owned: Vec<String> = e.unit_head(t).map(|v| v.iter().map(|o| format!("{}{}", s(&Unit::thing(*t)), if !o.established { " hint" } else { "" })).collect()).unwrap_or_else(|x| vec![format!("{x:?}")]);
            let carrying: Vec<String> = e.carrying(t).map(|v| v.iter().map(s).collect()).unwrap_or_else(|x| vec![format!("{x:?}")]);
            format!("n{i}: syncs [{}]; owns [{}]; carrying [{}]", synced.join(", "), owned.join(", "), carrying.join(", "))
        })
    }

    /// Debug builds: node `i`'s view of thing `t`, for a sync failure that would otherwise need
    /// prints across engine and osis-sync: the roster it reads, each held commit writing `t`
    /// (`describe_commit`), how it syncs `t` (`unit_tids_of`'s line) and its open members of
    /// `t`'s units (`members_of`'s lines). Node tids are marked `(n<j>)`, accounts `(account of n<j>)`.
    #[cfg(debug_assertions)]
    pub fn view(&mut self, i: usize, t: &Tid) -> String {
        let mut names: Vec<(String, String)> = (0..self.nodes.len()).map(|j| (self.engine(j).tid().to_string(), format!("n{j}"))).collect();
        for j in 0..self.nodes.len() {
            if let Some(a) = self.node(j).account.map(|a| a.to_string())
                && !names.iter().any(|(x, _)| *x == a)
            {
                names.push((a, format!("account of n{j}")));
            }
        }
        let name = |x: String| names.iter().fold(x, |d, (tid, n)| d.replace(tid, &format!("{tid} ({n})")));
        let mut out = vec![format!("n{i}'s view of {}:", name(t.to_string()))];
        let roster = self.engine(i).roster(t);
        out.push(format!("  roster ({}):", roster.len()));
        out.extend(roster.iter().map(|(h, e)| name(format!("    {h}: {e:?}"))));
        let on = t.to_string();
        let e = self.engine(i);
        let commits: Vec<String> = e.commit_ids().iter().filter_map(|c| e.describe_commit(c)).filter(|d| d.split_once(" on [").is_some_and(|(_, parts)| parts.contains(&on))).collect();
        out.push(format!("  held commits writing it ({}):", commits.len()));
        out.extend(commits.into_iter().map(|d| name(format!("    {d}"))));
        out.push(format!("  {}", self.sync_line(i, t)));
        let ss: BTreeSet<Unit> = self.store(i).syncs().into_keys().filter(|x| x.tid == *t).collect();
        let members = self.open_members(i, &ss);
        out.push(format!("  open members ({}):", members.len()));
        out.extend(members.into_iter().map(|l| format!("    {l}")));
        out.join("\n")
    }

    /// Debug builds: per node, each open member of a unit its sync store syncs with `t` among its
    /// things, one line each: the connection (as the trace prints it) and its peer, the unit,
    /// and the member as `osis_sync::opens::Member` shows it (its class and own, what opened it,
    /// `until`), so what each serving side holds open is seen at once beside
    /// `why_role`; `n<i>: no open member` for a node with none.
    #[cfg(debug_assertions)]
    /// Each connection up between two online nodes, once: (node, its conn, peer, the peer's conn).
    pub fn links_up(&self) -> Vec<(usize, ConnId, usize, ConnId)> {
        self.net.links.iter().filter(|((i, _), (j, _))| i < j && self.online(*i) && self.online(*j)).map(|((i, c), (j, d))| (*i, *c, *j, *d)).collect()
    }

    pub fn members_of(&self, t: &Tid) -> String {
        let mut out = Vec::new();
        for i in 0..self.nodes.len() {
            let ss: BTreeSet<Unit> = self.store(i).syncs().into_keys().filter(|x| x.tid == *t).collect();
            let lines = self.open_members(i, &ss);
            if lines.is_empty() {
                out.push(format!("n{i}: no open member"));
            }
            out.extend(lines);
        }
        out.join("\n")
    }

    /// Node `i`'s open members of `ss`, a line each (`members_of`).
    #[cfg(debug_assertions)]
    fn open_members(&self, i: usize, ss: &BTreeSet<Unit>) -> Vec<String> {
        let mut out = Vec::new();
        for (&(_, conn), &(peer, _)) in self.net.links.range((i, ConnId(0))..).take_while(|((n, _), _)| *n == i) {
            for (s, m) in self.node(i).node.opens().members(conn) {
                if ss.contains(s) {
                    out.push(format!("n{i} {} n{peer} {}: {}", trace::conn_name(conn), trace::short(s), trace::brief(&format!("{m:?}"))));
                }
            }
        }
        out
    }

    /// Debug builds: commit `c` named, for a trace's `C..` (`Engine::describe_commit`, by the
    /// first node holding its record), each node's tid marked `(n<j>)`.
    #[cfg(debug_assertions)]
    pub fn describe_commit(&mut self, c: &osis_base::CommitId) -> String {
        let names: Vec<(String, String)> = (0..self.nodes.len()).map(|j| (self.engine(j).tid().to_string(), format!("n{j}"))).collect();
        let Some(mut d) = (0..self.nodes.len()).find_map(|i| self.engine(i).describe_commit(c)) else {
            return format!("{c:?}: held by no node");
        };
        for (tid, name) in names {
            d = d.replace(&tid, &format!("{tid} ({name})"));
        }
        d
    }

    /// Debug builds: node `i`'s local rows, its engine's (`"engine"`) and its sync store's
    /// (`"store"`), described by its engine (`Engine::describe_rows`), where the family starts
    /// with `prefix` and, with `tid`, the row names it.
    #[cfg(debug_assertions)]
    pub fn rows(&mut self, i: usize, prefix: &str, tid: Option<&Tid>) -> Vec<(&'static str, osis_engine::engine::Row)> {
        let store = self.store(i).with_read(|t| t.scan_local(b"", b"", usize::MAX)).expect("scan").into_iter().map(|kv| (kv.0, kv.1)).collect();
        let e = self.engine(i);
        let mut out: Vec<_> = e.rows(prefix.as_bytes(), tid).expect("rows").into_iter().map(|r| ("engine", r)).collect();
        out.extend(e.describe_rows(store, prefix.as_bytes(), tid).into_iter().map(|r| ("store", r)));
        out
    }

    /// Node `i`'s store, for reads.
    pub fn store(&self, i: usize) -> &Store {
        self.node(i).node.store()
    }

    /// Blob `b`'s bytes at node `i` (`osis_sync::store::blob_bytes`: made again where its engine
    /// keeps the blob's seal).
    pub fn bytes(&mut self, i: usize, b: &osis_base::BlobId) -> Option<Vec<u8>> {
        self.node_mut(i).node.blob_bytes(b).expect("bytes")
    }

    /// Node `i` sets thing `t`'s value (`history::value_ak`) to the string `v` (`write`): its
    /// commit, if it made one.
    pub fn set_value(&mut self, i: usize, t: Tid, v: &str) -> Option<osis_base::CommitId> {
        self.write(i, |e| {
            let mut m = osis_engine::Mutation::new();
            m.set(t, &history::value_ak(), &osis_base::Value::Str(v.into())).unwrap();
            e.commit(m).unwrap()
        })
    }

    /// Runs `f` on node `i`'s engine, then tells the node it wrote (or, when the write crashed
    /// its node, opens it again: `reopen_closed`).
    pub fn write<T>(&mut self, i: usize, f: impl FnOnce(&mut Engine) -> T) -> T {
        let t = f(self.engine(i));
        self.noted(Some(i));
        if !self.reopen_closed(i) {
            self.deliver(i, Input::Wrote);
        }
        t
    }

    pub fn status(&self, i: usize) -> std::collections::BTreeMap<Unit, osis_sync::status::SyncStatus> {
        self.node(i).node.status()
    }

    /// Node `i`'s address: its dialable key and what its `peer://` URL lists.
    pub fn address(&self, i: usize) -> Address {
        Address { url: osis_transport::peer_url(&self.net.map.items(i)), key: self.node(i).key.0 }
    }

    fn tick(&mut self, i: usize) {
        self.deliver(i, Input::Tick);
    }

    /// Panics as a storm, `why`, with where the world stands.
    fn storm(&self, why: &str) -> ! {
        let flowing: Vec<Seen> = self.net.queue.iter().take(8).map(|(n, x)| Seen::of(*n, x, self.node(*n).clock.mono())).collect();
        let off: Vec<usize> = (0..self.net.online.len()).filter(|n| !self.online(*n)).collect();
        let (busiest, most) = self.delivered.iter().max_by_key(|x| *x.1).map_or((0, 0), |(n, k)| (*n, *k));
        panic!(
            "storm: {why}; node {busiest} stepped most ({most} deliveries), its wake {:?} at {:?}; partitioned {:?}, powered off {off:?}; still flowing (first 8 of {}): {flowing:?}; wakes {:?}",
            self.net.wakes.get(&busiest), self.now(), self.net.cut_off, self.net.queue.len(), self.net.wakes
        );
    }

    /// Steps node `i` with `input` and carries out every output: the one place a node is stepped.
    pub fn deliver(&mut self, i: usize, input: Input) {
        // a recording thread's phases split by the node stepped (`costs::node`)
        let _node = osis_base::costs::node(i);
        // a hung seed prints its backtrace here (`testenv::checkpoint`)
        osis_base::testenv::checkpoint();
        self.deliveries += 1;
        *self.delivered.entry(i).or_default() += 1;
        let run = self.deliveries - self.run_from;
        MOST.set(MOST.get().max(run));
        if CANDIDATE_CAP.get().is_some_and(|c| run > c && c < self.cap) {
            std::panic::panic_any(Capped);
        }
        if run > self.cap {
            self.storm(&format!("past the cap of {} deliveries in one run (counted from the last `run`'s start: deliveries outside a run add to it; `World::cap` raises it, `flush()` delivers without firing wakes)", self.cap));
        }
        let seen = Seen::of(i, &input, self.node(i).clock.mono());
        if self.trace {
            self.seen.push(seen.clone());
        }
        let traced = self.tracer.as_ref().is_some_and(|t| t.traces(i));
        // engine and node lines (`osis_base::trace`) from outside a step: a check's reads
        self.noted(None);
        if traced && let Some(t) = self.tracer.as_mut() {
            let conn = match &input {
                Input::Up { conn, .. } | Input::Bytes { conn, .. } => Some(*conn),
                _ => None,
            };
            t.received(i, &input, conn.and_then(|c| self.net.links.get(&(i, c))).map(|x| x.0));
        }
        if let Some(l) = self.liars.get_mut(&i) {
            match &input {
                Input::Bytes { conn, bytes } => {
                    let nodes = &self.nodes;
                    l.heard(*conn, bytes, &|s, b| nodes.iter().any(|n| n.node.store().unit_named(s).is_some_and(|u| n.node.store().entry(&u, b).ok().flatten().is_some_and(|e| e.role))));
                }
                Input::Closed { conn } | Input::Down { conn, .. } => l.closed(*conn),
                _ => {}
            }
        }
        let n = self.node_mut(i);
        let own = n.node.engine().own_commit_count();
        let mut out = n.node.handle(input);
        let wrote = n.node.engine().own_commit_count().saturating_sub(own) as u64;
        let (closed, rounds) = (n.node.engine().closed(), n.node.rounds());
        self.noted(Some(i));
        if self.trace {
            self.stepped.push((i, closed, out.iter().filter(|o| matches!(o, Out::Send(..))).count()));
        }
        // round counts a test reads with `costs::take` (notes/test-harnesses.md, Measuring)
        osis_base::costs::count("settle steps", 1);
        osis_base::costs::count("settle rounds", rounds);
        osis_base::costs::peak("settle rounds most", rounds);
        if rounds > ROUND_CAP {
            panic!("settle loop: {rounds} rounds in one step ({seen:?})");
        }
        let now = self.now();
        self.instant = (now, if self.instant.0 == now { self.instant.1 } else { 0 } + wrote);
        if self.instant.1 > self.write_cap {
            self.storm(&format!("past the cap of {} own commits written with the clock standing (`World::write_cap`: duties writing without end, no wake between them)", self.write_cap));
        }
        // one place of outputs (scenario one-wake-last): a step gives one wake, last
        let wakes = out.iter().filter(|o| matches!(o, Out::Wake(_))).count();
        assert!(wakes == 1 && matches!(out.last(), Some(Out::Wake(_))), "a step's wake is one and last: {out:?}");
        if let Some(l) = self.liars.get_mut(&i) {
            out = l.rewrite(out);
        }
        if traced && let Some(t) = self.tracer.as_mut() {
            let links = &self.net.links;
            t.sent(i, &out, |c| links.get(&(i, c)).map(|x| x.0));
        }
        let boot = self.node(i).clock.boot();
        let store = &self.nodes[i].store;
        apply(out, &mut NodeLinks { net: &mut self.net, node: i, store, boot });
        self.reopen_closed(i);
        if traced {
            self.traced(i);
        }
    }

    /// With `parks`, every entry of each node on waiting for a read secret is parked
    /// (`Node::lost_parks`, a full scan): after each step, not each delivery (an entry left
    /// unparked stays unopened, so the step's end still finds it).
    pub fn check_parks(&mut self) {
        if !self.parks {
            return;
        }
        for i in 0..self.nodes.len() {
            if !self.online(i) {
                continue;
            }
            let lost = self.node_mut(i).node.lost_parks().expect("a full scan");
            assert!(lost.is_empty(), "node {i}: entries waiting for a read secret, not parked: {lost:?} (after {} deliveries)", self.deliveries);
        }
    }

    /// Stops this world's trace (`OSIS_SYNC_TRACE`): a replay that would print it again.
    pub fn untrace(&mut self) {
        self.tracer = None;
    }

    /// Debug builds, traced: hands the trace the lines the engines and nodes noted
    /// (`osis_base::trace`: verdicts moving, lost access, refused transactions) as node `i`'s
    /// (`None`: noted outside a step, printed as `n?`); turns the sink on for this thread.
    fn noted(&mut self, i: Option<usize>) {
        #[cfg(debug_assertions)]
        if let Some(t) = self.tracer.as_mut() {
            if !osis_base::trace::on() {
                osis_base::trace::set(true);
            }
            let lines = osis_base::trace::take();
            if i.is_none_or(|i| t.traces(i)) {
                t.noted(i, lines);
            }
        }
        #[cfg(not(debug_assertions))]
        let _ = i;
    }

    /// The trace of node `i`'s step: what it holds now against before, then the step's lines.
    fn traced(&mut self, i: usize) {
        let Some(mut t) = self.tracer.take() else { return };
        let store = self.store(i);
        let entries = store.held_ids().unwrap_or_default().into_iter().flat_map(|s| store.entries(&s).unwrap_or_default().into_iter().map(move |e| (s, e.blob))).collect();
        let commits = self.engine(i).commit_ids().into_iter().collect();
        t.applied(i, entries, commits);
        let mut things = Vec::new();
        for k in t.things() {
            let Some((tid, _)) = self.history.things.get(k).copied() else { continue };
            things.push(tid.to_string());
            things.push(trace::short(&Unit::thing(tid)));
        }
        t.flush(self.id, self.deliveries, self.now().0.saturating_sub(START.0), &things);
        self.tracer = Some(t);
    }

    /// Whether node `i` is closed (a failed durable write, `DiskFault`); if so it loses power and
    /// opens again over what reached its disks, as its next open would.
    fn reopen_closed(&mut self, i: usize) -> bool {
        if !self.node_mut(i).node.engine().closed() {
            return false;
        }
        self.closes += 1;
        self.power_off(i);
        self.power_on(i);
        true
    }

    /// Changes node `i`'s sync configuration, then steps it (`Input::Wrote`).
    pub fn configure(&mut self, i: usize, f: impl FnOnce(&mut SyncConfig)) {
        let n = self.node_mut(i);
        let mut cfg = n.node.config().clone();
        f(&mut cfg);
        n.node.set_config(cfg);
        self.deliver(i, Input::Wrote);
    }

    /// Node `i` discovers node `j` (its address), as LAN discovery hands it up.
    pub fn discover(&mut self, i: usize, j: usize) {
        let addr = self.address(j);
        self.deliver(i, Input::Discovered { addr });
    }

    /// Node `i`'s dial state.
    pub fn dials(&self, i: usize) -> &osis_sync::driver::dials::Dials {
        self.node(i).node.dials()
    }

    /// The fault plan of node `i`'s store device.
    pub fn store_faults(&self, i: usize) -> osis_store::Faults {
        self.node(i).disks.store.0.faults().clone()
    }

    /// Connections up at node `i` (each end of each link).
    pub fn links_of(&self, i: usize) -> Vec<(ConnId, usize)> {
        self.net.links.iter().filter(|((m, _), _)| *m == i).map(|((_, c), (t, _))| (*c, *t)).collect()
    }

    /// Tests of the harness only: carries out `out` as node `i`'s outputs.
    pub fn apply_as(&mut self, i: usize, out: Vec<Out>) {
        let boot = self.node(i).clock.boot();
        let store = &self.nodes[i].store;
        apply(out, &mut NodeLinks { net: &mut self.net, node: i, store, boot });
    }

    /// Steps node `i` with `input` from a scripted peer outside the network (a hostile probe):
    /// its outputs are returned, none carried out.
    pub fn probe(&mut self, i: usize, input: Input) -> Vec<Out> {
        self.node_mut(i).node.handle(input)
    }

    /// Delivers the next input in flight now; whether there was one.
    pub fn step(&mut self) -> bool {
        let Some((i, input)) = self.net.queue.pop_front() else { return false };
        if self.online(i) {
            self.deliver(i, input);
        }
        true
    }

    /// One input: the next in flight, else the earliest wake or held-back input within the
    /// horizon (`run`'s order, one at a time). False at quiet.
    pub fn step_or_wake(&mut self) -> bool {
        if self.step() {
            return true;
        }
        let horizon = Time(self.now().0.saturating_add(self.horizon_ms));
        let Some(at) = self.net.next_quiet(horizon) else { return false };
        self.fire(at, horizon);
        true
    }

    /// Delivers what is in flight now, in order.
    pub fn flush(&mut self) {
        while let Some((i, input)) = self.net.queue.pop_front() {
            if self.online(i) {
                self.deliver(i, input);
            }
        }
    }

    /// Moves the clock to `at` (when later), releases what is held back to then, and ticks the
    /// node whose wake is earliest by then and by `wakes`.
    fn fire(&mut self, at: Time, wakes: Time) {
        self.set_clock(at);
        let due = self.now().min(wakes);
        let next = self.net.wakes.iter().filter(|(n, w)| **w <= due && self.net.online.get(**n) == Some(&true)).min_by_key(|(n, w)| (**w, **n)).map(|(n, _)| *n);
        if let Some(n) = next {
            self.net.wakes.remove(&n);
            self.tick(n);
        }
    }

    /// Runs to quiet: delivers everything in flight, then jumps the clock to the earliest wake
    /// within `horizon_ms` or held-back input (at any time; no wake past the horizon fires on
    /// its way), until neither is left. A complete pass still under way
    /// there ends within `PASS_WAIT_MS` (spec/sync-status.md §1): quiet waits it out, and again
    /// while the last wait delivered anything (a pass begun meanwhile); a pass begun again by its
    /// node's wakes alone is never-quiet, and ends the run.
    pub fn run(&mut self) {
        self.run_from = self.deliveries;
        self.pass_waits = 0;
        self.delivered.clear();
        self.instant = (self.now(), 0);
        let mut horizon = Time(self.now().0.saturating_add(self.horizon_ms));
        let mut waited = None;
        loop {
            self.flush();
            match self.net.next_quiet(horizon) {
                Some(at) => self.fire(at, horizon),
                None if waited != Some(self.deliveries) && self.passes_under_way() => {
                    waited = Some(self.deliveries);
                    self.pass_waits += 1;
                    horizon = Time(self.now().0.saturating_add(osis_proto::limits::PASS_WAIT_MS));
                }
                None => break,
            }
        }
        // a by-hand replay inspecting the world (notes/test-harnesses.md, Why kept and row dumps);
        // the checks are the harness's: their reads are not the product's work
        if osis_base::testenv::end_checks() {
            osis_base::costs::paused(|| {
                self.notified_as_expected();
                self.sources_are_members();
                self.pairs_entered();
                self.unlogged_must_holds();
                self.wanted_blobs_in_reach();
            });
        }
    }

    /// From now on, notifications of node `i` of a kind `f` takes are expected: every other one a
    /// node notes fails the next `run` (`notified_as_expected`).
    pub fn expect(&mut self, f: impl Fn(usize, &osis_schema::core_types::NotificationKind) -> bool + Send + Sync + 'static) {
        self.expected.push(Arc::new(f));
    }

    /// Node `i` loses read on a thing in this test: it is told so; Interim
    /// (issues/removed-node-told-stranded.md): it may be told stranded first.
    pub fn expect_lost(&mut self, i: usize) {
        use osis_schema::core_types::NotificationKind as N;
        self.expect(move |n, k| n == i && matches!(k, N::LostAccess(_) | N::Stranded(_)));
    }

    /// Node `i` is stranded in this test (no box it can open at a current epoch).
    pub fn expect_stranded(&mut self, i: usize) {
        self.expect(move |n, k| n == i && matches!(k, osis_schema::core_types::NotificationKind::Stranded(_)));
    }

    /// Writes of node `i`'s fall in this test (a lowering left them out).
    pub fn expect_fallen(&mut self, i: usize) {
        self.expect(move |n, k| n == i && matches!(k, osis_schema::core_types::NotificationKind::OwnWriteInvalid(_)));
    }

    /// At quiet, every notification a node noted is one its test expects (`expect`): a
    /// notification reports a problem (notes/notifications-design.md), so an honest run notes
    /// none but those its test provokes.
    fn notified_as_expected(&mut self) {
        let mut out = Vec::new();
        for i in 0..self.nodes.len() {
            for (n, _) in self.engine(i).noted() {
                if !self.expected.iter().any(|e| e(i, &n.kind)) {
                    out.push((i, n));
                }
            }
        }
        assert!(out.is_empty(), "notifications no test step provoked at quiet (node, note): {out:?}");
    }

    /// Whether an online node has a complete pass under way.
    pub fn passes_under_way(&self) -> bool {
        (0..self.nodes.len()).filter(|i| self.online(*i)).any(|i| self.node(i).node.status().values().any(|x| x.pass_waits.is_some()))
    }

    /// At quiet, every source status counts of S at a node is a connection up on which S is a
    /// member (spec/sync-status.md §1: the sources connected now), whatever closed the member.
    fn sources_are_members(&mut self) {
        let mut stale = Vec::new();
        for i in (0..self.nodes.len()).filter(|i| self.online(*i)) {
            let up: BTreeSet<ConnId> = self.net.links.keys().filter(|(m, _)| *m == i).map(|(_, c)| *c).collect();
            for (s, st) in self.node(i).node.status() {
                for c in st.sources.keys() {
                    if !up.contains(c) || !self.node(i).node.opens().members(*c).contains_key(&s) {
                        stale.push((i, s, *c));
                    }
                }
            }
        }
        assert!(stale.is_empty(), "sources status counts that are no member at quiet (node, S, conn): {stale:?}");
    }

    /// At quiet, each node logs every body it judges must-hold under S, wherever a reader can
    /// pull S from it and the body counts as held (spec/sync-judgement.md §3: must-hold only what
    /// it may log under S; §4 Own store).
    fn unlogged_must_holds(&mut self) {
        let mut stuck = Vec::new();
        for i in 0..self.nodes.len() {
            let dials = self.engine(i).publishes_dial().unwrap();
            for (s, id) in self.musts(i, None) {
                if !dials && self.node(i).node.status_of(&s).is_none_or(|x| x.sources.is_empty()) {
                    continue;
                }
                if self.engine(i).read_facts(&s, &id).unwrap().missing {
                    continue;
                }
                // an entry of a blob of it (the store's lookup before the body's)
                let blobs = self.engine(i).commit_blobs(&id.commit).unwrap();
                if !blobs.iter().any(|b| self.store(i).entry(&s, b).unwrap().is_some() && self.engine(i).blob_body(&s, b).unwrap() == Some(id)) {
                    stuck.push((i, s, id));
                }
            }
        }
        let statuses: BTreeSet<String> = stuck.iter().map(|(i, s, _)| format!("\n  node {i} {s:?}: {:?}", self.node(*i).node.status_of(s))).collect();
        assert!(stuck.is_empty(), "must-hold bodies with no entry at quiet (node, S, commit): {stuck:?}\nS's status there:{}", statuses.into_iter().collect::<String>());
        self.unreached_must_holds();
    }

    /// The bodies of commits node `i` holds that its read judges must-hold, under `s` or every S
    /// (each a body `Engine::sync_bodies` names): read's verdicts, not every held commit's bodies.
    fn musts(&mut self, i: usize, s: Option<&Unit>) -> Vec<(Unit, osis_engine::sync::BodyId)> {
        let held: BTreeSet<osis_base::CommitId> = self.engine(i).commit_ids().into_iter().collect();
        let musts = self.node(i).node.read().must_bodies();
        musts
            .into_iter()
            .filter(|(x, id)| s.is_none_or(|s| s == x) && held.contains(&id.commit))
            .filter(|(x, id)| self.engine(i).sync_bodies(&id.commit).unwrap().contains_key(&(*x, id.on)))
            .collect()
    }

    /// The commits node `i`'s certificates of things `ts` name (`Engine::certificates`: copies,
    /// headers, mintings).
    fn certified(&mut self, i: usize, ts: &BTreeSet<osis_base::Tid>) -> BTreeSet<osis_base::CommitId> {
        let mut out = BTreeSet::new();
        for t in ts {
            let c = self.engine(i).certificates(&Unit::thing(*t)).unwrap();
            out.extend(c.commits.keys().chain(c.headers.iter()).chain(c.mintings.keys()).copied());
        }
        out
    }

    /// The blobs of body `id` under `s` as node `i` opened or sealed them (`Engine::blob_body`).
    fn body_blobs(&mut self, i: usize, s: &Unit, id: &osis_engine::sync::BodyId) -> Vec<osis_base::BlobId> {
        let blobs = self.engine(i).commit_blobs(&id.commit).unwrap();
        blobs.iter().copied().filter(|b| self.engine(i).blob_body(s, b).unwrap() == Some(*id)).collect()
    }

    /// At quiet, a body some node judges must-hold under S (so may log, and logs) reaches every
    /// reader of S connected to it, caught up on S there and able to open that node's entry of
    /// it (spec/sync-judgement.md §3 Loggable is no way to lose a body a reader needs: who may
    /// log it does). Not while a node lies (it may withhold). A certificate S carries at the
    /// holder (its things' certificates name the commit) is owed only to a reader whose own
    /// certificates of S name it. A reader the holder serves S outdated is owed only that
    /// service, and of it no body the reader deleted (spec/sync-opens.md §6 Service: the
    /// superseding entries of the epochs it proved and the entries carrying its claims; the
    /// holder is served no deletion): a store under a fork serves outdated a side that removed
    /// it. That holds only where their heads share no sync epoch, judged from what each holds at
    /// quiet, not from the holder's member: a reader sharing one proves it and is owed whole.
    /// Only between nodes on one side (`forks::trust_set`): another side's writes are no
    /// reader's to hold (spec/validity.md §5.2 Another side's writes).
    fn unreached_must_holds(&mut self) {
        if !self.liars.is_empty() {
            return;
        }
        let mut lost = Vec::new();
        let on: Vec<usize> = (0..self.nodes.len()).filter(|j| self.online(*j)).collect();
        let sides: BTreeMap<usize, _> = on.iter().map(|&i| (i, crate::forks::trust_set(self.engine(i)))).collect();
        for &j in &on {
            let peers: BTreeMap<ConnId, usize> = self.net.links.iter().filter(|((m, _), _)| *m == j).map(|((_, c), (t, _))| (*c, *t)).collect();
            for (s, h) in self.store(j).syncs() {
                if h != osis_engine::sync::Holding::Read {
                    continue;
                }
                let Some(st) = self.node(j).node.status_of(&s) else { continue };
                let holders: Vec<(usize, ConnId)> = st.sources.iter().filter(|(_, x)| x.caught_up).filter_map(|(c, _)| Some((*peers.get(c)?, *c))).filter(|(i, _)| on.contains(i)).collect();
                let t: BTreeSet<Tid> = [s.tid].into();
                let secrets: Vec<_> = t.iter().flat_map(|t| self.engine(j).opening_secrets_of(t)).flat_map(|x| [x.clone(), osis_crypto::roles_secret(&x)]).collect();
                let certified_at_j = self.certified(j, &t);
                let head_keys = |w: &mut Self, n: usize| -> BTreeSet<[u8; 32]> { w.engine(n).unit_head(&s.tid).unwrap().into_iter().flat_map(|o| o.head.sync.iter().filter_map(|h| h.sync.map(|k| k.to_bytes())).collect::<Vec<_>>()).collect() };
                let head_j = head_keys(self, j);
                for (i, c) in holders {
                    if sides.get(&i) != sides.get(&j) {
                        continue;
                    }
                    // what i serves j outdated, as i's member of the connection's other end
                    let Some(&(_, back)) = self.net.links.get(&(j, c)) else { continue };
                    let outdated = self.node(i).node.opens().member(back, &s).and_then(|m| m.outdated.clone()).filter(|_| head_j.is_disjoint(&head_keys(self, i)));
                    let held_at_i: BTreeSet<Tid> = self.store(i).syncs().contains_key(&s).then_some(s.tid).into_iter().collect();
                    let certified_at_i = self.certified(i, &held_at_i);
                    for (_, c) in self.musts(i, Some(&s)) {
                        if certified_at_i.contains(&c.commit) && !certified_at_j.contains(&c.commit) {
                            continue;
                        }
                        let blobs = self.body_blobs(i, &s, &c);
                        // needed: j opens the wrap of an entry of it at i (one under an epoch j
                        // never held, say before a grant without history, is not j's to read)
                        let opens = blobs.iter().any(|b| self.store(i).entry(&s, b).unwrap().is_some_and(|e| osis_blob::unwrap_any(secrets.iter(), b, &e.wrap).is_some()));
                        if !opens {
                            continue;
                        }
                        if let Some(o) = &outdated {
                            let deleted = blobs.iter().any(|b| self.store(j).tombstone(&s, b).unwrap().is_some());
                            let served = blobs.iter().any(|b| o.at.iter().any(|(r, e)| self.engine(i).supersedes_epoch(&s, *r, e, b).unwrap()) || o.claims.iter().any(|k| self.store(i).carries_claim(&s, b, k).unwrap()));
                            if deleted || !served {
                                continue;
                            }
                        }
                        // held with no part of its body under S missing, held with its entry
                        // and waiting for its epoch (excluded on j's side, spec/validity.md
                        // §5.4), or an entry of it fetched that waits to open (parked)
                        let entry = |w: &mut Self| blobs.iter().any(|b| w.store(j).entry(&s, b).unwrap().is_some());
                        let reached = if self.engine(j).holds_commit(&c.commit) {
                            let waits = self.engine(j).pending().iter().any(|(x, why)| *x == c.commit && matches!(why, osis_engine::Reason::Epoch(..)));
                            !self.engine(j).read_facts(&s, &c).unwrap().missing || waits && entry(self)
                        } else {
                            blobs.iter().any(|b| self.store(j).entry(&s, b).unwrap().is_some())
                        };
                        if !reached {
                            lost.push((i, j, s, c));
                        }
                    }
                }
            }
        }
        let first = lost.first().map(|&(i, j, s, c)| self.lost_body(i, j, &s, &c)).unwrap_or_default();
        assert!(lost.is_empty(), "must-hold bodies a caught-up reader lacks at quiet (holder, reader, S, commit): {lost:?}\nthe first: {first}");
    }

    /// At quiet, no commit waits at a node for a blob in its reach: one its own sync store holds
    /// the bytes of, or one a source connected to it holds an entry of under a unit the node
    /// pulls from that source, which waits on neither full nor refusing (spec/sync-streams.md §5: a waiting commit's blobs are
    /// fetched from the sources showing them). Not while a node lies (it may withhold).
    fn wanted_blobs_in_reach(&mut self) {
        if !self.liars.is_empty() {
            return;
        }
        let mut stalled = Vec::new();
        let on: Vec<usize> = (0..self.nodes.len()).filter(|j| self.online(*j)).collect();
        for &j in &on {
            let wants = self.engine(j).blob_wants().unwrap().missing;
            if wants.is_empty() {
                continue;
            }
            let peers: BTreeMap<ConnId, usize> = self.net.links.iter().filter(|((m, _), _)| *m == j).map(|((_, c), (t, _))| (*c, *t)).collect();
            let status = self.node(j).node.status();
            for b in wants {
                if self.store(j).blob_len(&b).unwrap().is_some() {
                    stalled.push((j, j, None, b));
                }
                for (s, st) in &status {
                    for (c, x) in st.sources.iter().filter(|(_, x)| x.waited()) {
                        let Some(i) = peers.get(c).copied().filter(|i| on.contains(i)) else { continue };
                        if self.store(i).entry(s, &b).unwrap().is_some() {
                            stalled.push((j, i, Some((*s, x.caught_up)), b));
                        }
                    }
                }
            }
        }
        let first = stalled.first().map(|(j, _, _, b)| {
            let waiting: Vec<String> = self.engine(*j).pending().into_iter().map(|(c, r)| format!("{c:?} {r:?}: {}", self.engine(*j).describe_commit(&c).unwrap_or_default())).collect();
            format!("{b:?}; pending at node {j}:\n  {}", waiting.join("\n  "))
        }).unwrap_or_default();
        assert!(stalled.is_empty(), "commits waiting at quiet for a blob in reach (node, holder, S and whether caught up there, blob): {stalled:?}\nthe first: {first}");
    }

    /// What holder `i` and reader `j` each hold of commit `c` under `s`, for a failing must-hold
    /// check: the reader's verdict and read facts, the commit's missing parts, and per blob each
    /// side's entry and whether the engine holds the body.
    fn lost_body(&mut self, i: usize, j: usize, s: &Unit, id: &osis_engine::sync::BodyId) -> String {
        let c = &id.commit;
        let mut out = format!("\n  body {id:?}");
        if let Some(h) = self.engine(i).header(c) {
            let parts: Vec<String> = h.aspects.iter().enumerate().map(|(ai, a)| format!("{ai} {:?} {}", a.tid, a.ak.as_str())).collect();
            out += &format!("\n  {:?} by {:?}: {}; synced at the reader {:?}", h.kind, h.author, parts.join(", "), self.store(j).syncs().get(s));
        }
        for (who, n) in [("holder", i), ("reader", j)] {
            let held = self.engine(n).holds_commit(c);
            let verdict = self.node(n).node.read().body_verdict(s, id);
            let facts = if held { format!("{:?}", self.engine(n).read_facts(s, id)) } else { "-".into() };
            let missing = self.engine(n).commit_parts_missing().get(c).cloned();
            out += &format!("\n  {who} {n}: holds commit {held}, verdict {verdict:?}, missing parts {missing:?}, facts {facts}");
            for b in self.engine(i).commit_blobs(c).unwrap().iter() {
                let entry = self.store(n).entry(s, b).unwrap().is_some();
                let body = self.engine(n).holds_body(s, b).unwrap();
                let tomb = self.store(n).tombstone(s, b).unwrap();
                let shown = self.node(n).node.streams().known().shown_at(s, b);
                out += &format!("\n    blob {b:?}: entry {entry}, holds body {body}, tombstone {tomb:?}, shown by {shown:?}");
            }
        }
        out
    }

    /// Moves the clock by `ms` (tests about time only) and runs every wake up to then.
    pub fn advance(&mut self, ms: u64) {
        let to = Time(self.now().0.saturating_add(ms));
        loop {
            self.flush();
            match self.net.next_due(to) {
                Some(at) => self.fire(at, to),
                None => break,
            }
        }
        self.set_clock(to);
        self.flush();
    }

    /// Moves the clock `ms` on with no wake fired between, as if every node slept through it, then
    /// runs: a long absence costs no dial ticks.
    pub fn jump(&mut self, ms: u64) {
        let to = Time(self.now().0.saturating_add(ms));
        self.set_clock(to);
        self.run();
    }

    /// Separates `a` and `b`: their connections are cut (both ends told), no dial between them
    /// connects.
    pub fn partition(&mut self, a: usize, b: usize) {
        self.net.cut_off.insert((a.min(b), a.max(b)));
        self.cut(a, b);
    }

    /// Cuts the connections between `a` and `b`, both ends told; they may dial again.
    pub fn cut(&mut self, a: usize, b: usize) {
        let ends: Vec<_> = self.net.links.iter().filter(|((m, _), (t, _))| (*m, *t) == (a, b)).map(|(k, _)| *k).collect();
        for (m, c) in ends {
            self.net.reset(m, c);
        }
    }

    pub fn heal(&mut self) {
        self.net.cut_off.clear();
    }

    /// Ends `partition(a, b)` alone.
    pub fn rejoin(&mut self, a: usize, b: usize) {
        self.net.cut_off.remove(&(a.min(b), a.max(b)));
    }

    /// Node `i`'s wall clock runs `ms` ahead of the world's (behind when negative) from now on;
    /// its monotonic clock does not move.
    pub fn skew(&mut self, i: usize, ms: i64) {
        self.node(i).clock.skew.store(ms, Ordering::SeqCst);
        // a clock this far from a peer's is told
        for j in 0..self.nodes.len() {
            if self.node(j).clock.skew.load(Ordering::SeqCst).abs_diff(ms) > osis_proto::OFFSET_REPORT_MS {
                self.expect(move |n, k| [i, j].contains(&n) && *k == osis_schema::core_types::NotificationKind::ClockSkew);
            }
        }
    }

    /// Node `i`'s device does `f` at its `n`-th durable write from now (0: the next).
    pub fn disk_fault(&mut self, i: usize, n: u64, f: DiskFault) {
        self.node(i).disks.faults.at(n, f.store());
    }

    /// Node `i`'s frames pass through `lie` from now on (`None`: it tells the truth again).
    pub fn lie(&mut self, i: usize, lie: Option<Lie>) {
        if matches!(lie, Some(Lie::Withhold | Lie::Forget)) {
            self.lied_log.insert(i);
        }
        match lie {
            Some(l) => self.liars.insert(i, Liar::new(l)),
            None => self.liars.remove(&i),
        };
    }

    /// Node `i` loses power: its connections are cut (peers told), its wake and inputs in flight
    /// to it are lost, and so is all it held in memory: it reopens over what reached its disks
    /// (`MemoryBackend::power_cut`; a crashed device powers up again) with its monotonic clock at
    /// 0, and is stepped again at `power_on`.
    pub fn power_off(&mut self, i: usize) {
        if let Some(t) = self.tracer.as_mut().filter(|t| t.traces(i)) {
            t.restarted(i);
        }
        self.net.cut(i, false);
        self.net.wakes.remove(&i);
        self.net.queue.retain(|(n, _)| *n != i);
        self.net.delayed.retain(|_, (n, _)| *n != i);
        self.net.held_until.retain(|(n, _), _| *n != i);
        if let Some(l) = self.liars.get_mut(&i) {
            *l = Liar::new(l.lie);
        }
        if let Some(o) = self.net.online.get_mut(i) {
            *o = false;
        }
        let seed = self.seed();
        self.name_copy(i);
        let n = self.nodes.get_mut(i).expect("no such node");
        n.disks.faults.revive();
        n.disks.power_cut();
        n.clock.boot.store(self.clock.mono().0, Ordering::SeqCst);
        let clock: Arc<dyn Clock> = n.clock.clone();
        let d = &n.disks;
        let store = Store::open(Box::new(d.store.0.clone()), Box::new(d.store.1.clone()), Box::new(SeededRng::from_u64(seed ^ 1))).expect("store reopens");
        let engine = Engine::open(Box::new(d.engine.0.clone()), Box::new(d.engine.1.clone()), store.cipher(), osis_engine::Config::default(), clock, Box::new(SeededRng::from_u64(seed))).expect("engine reopens");
        let cfg = n.node.config().clone();
        n.store = store.clone();
        n.node = Node::open(engine, store, cfg, Box::new(SeededRng::from_u64(seed ^ 2)));
    }

    pub fn power_on(&mut self, i: usize) {
        if self.online(i) {
            return;
        }
        if let Some(o) = self.net.online.get_mut(i) {
            *o = true;
        }
        self.tick(i);
    }

    /// An exact copy sharing nothing with this world (`osis_base::copying`).
    pub fn copy(&self) -> World {
        let clock = Arc::new(ManualClock::new(self.now()));
        let nodes = osis_base::copying::copying(|| {
            self.nodes
                .iter()
                .map(|n| {
                    let c = Arc::new(NodeClock { world: clock.clone(), skew: AtomicI64::new(n.clock.skew.load(Ordering::SeqCst)), boot: AtomicU64::new(n.clock.boot()) });
                    let dc: Arc<dyn Clock> = c.clone();
                    let node = n.node.test_copy(dc.clone()).expect("node copy");
                    let store = n.store.test_copy(dc).expect("store copy");
                    WNode { node, disks: n.disks.test_copy(), store, clock: c, key: n.key, account: n.account, profile: n.profile }
                })
                .collect()
        });
        World {
            clock,
            rng: self.rng.test_copy(),
            nodes,
            net: self.net.clone(),
            liars: self.liars.clone(),
            lied_log: self.lied_log.clone(),
            pairing: self.pairing.clone(),
            deliveries: 0,
            run_from: 0,
            pass_waits: 0,
            delivered: BTreeMap::new(),
            instant: (Time(0), 0),
            write_cap: self.write_cap,
            cap: self.cap,
            horizon_ms: self.horizon_ms,
            trace: self.trace,
            seen: Vec::new(),
            stepped: Vec::new(),
            parks: self.parks,
            record: self.record,
            closes: 0,
            history: self.history.clone(),
            fixture: None,
            tracer: self.tracer.clone(),
            id: next_world(),
            expected: self.expected.clone(),
        }
    }
}

/// A copy of the world `build` makes, built once per process per `key` (a name for the build
/// and every parameter it takes), through the product's own flows. A second live copy of one
/// fixture in one test is refused; a fixture may be built on another.
pub fn fixture(key: &str, build: impl FnOnce() -> World) -> World {
    fixture_with(key, || (build(), ())).0
}

/// `fixture` with a value the build names (the things it minted) handed out beside each copy.
pub fn fixture_with<T: Clone + Send + 'static>(key: &str, build: impl FnOnce() -> (World, T)) -> (World, T) {
    LIVE.with(|l| {
        if !l.borrow_mut().insert(key.to_string()) {
            panic!("fixture {key}: a second live copy in one test");
        }
    });
    let built = || {
        let (mut w, x) = build();
        // the kept original is no live copy of the fixture it was built on
        if let Some(k) = w.fixture.take() {
            LIVE.with(|l| l.borrow_mut().remove(&k));
        }
        (w, x)
    };
    let (mut w, x) = osis_base::copying::cached(key, built, |(w, x): &mut (World, T)| (w.copy(), x.clone()));
    w.fixture = Some(key.to_string());
    (w, x)
}

/// A plain grant of `role`: no `until`, may-grant flag, retain or floor.
pub fn grant(role: osis_base::Role) -> osis_schema::core_types::Grant {
    osis_schema::core_types::Grant { role, until: None, may_grant: false, retain: false, floor: None }
}


/// Two nodes, each with an account of its own, quiet.
pub fn two_nodes() -> World {
    fixture("two_nodes", || {
        let mut w = World::new(0);
        w.add_node();
        w.add_node();
        w.run();
        w
    })
}

/// Two nodes of two accounts, each the other's contact (`history::introduce`), quiet: each dials
/// the other by its dial list once they share something.
pub fn contacts() -> World {
    fixture("two contacts", || {
        let mut w = World::new(0);
        w.add_node();
        w.add_node();
        history::introduce(&mut w);
        w.run();
        w
    })
}

/// `contacts` with node 2 paired to node 1's account (`World::pair`: the product's pairing),
/// quiet: two sibling nodes and a contact.
pub fn siblings() -> World {
    fixture("siblings", || {
        let mut w = contacts();
        w.pair(1);
        w.run();
        w
    })
}

/// Two bare nodes (`World::add_bare_node`), quiet, no connection.
pub fn bare_pair() -> World {
    fixture("bare pair", || {
        let mut w = World::new(0);
        w.add_bare_node();
        w.add_bare_node();
        w.run();
        w
    })
}

/// Store caps of these policy entries, the rest default.
pub fn caps(policy: &[(&str, u64)]) -> osis_engine::sync::Caps {
    osis_engine::sync::Caps { policy: policy.iter().map(|(k, v)| (k.to_string(), *v)).collect(), ..Default::default() }
}

/// One step of a scripted run: what a random layer generates and `play` replays. Printed as
/// Rust on failure (`osis_base::testenv::Script`; `use crate::harness::script::*` brings every
/// name a printed step uses).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Run to quiet.
    Run,
    /// Move the clock this many ms.
    Advance(u64),
    Partition(usize, usize),
    Heal,
    /// Cut the connections between two nodes (both told); they may dial again.
    Cut(usize, usize),
    PowerOff(usize),
    PowerOn(usize),
    /// The network's faults from now on.
    Lossy(Loss),
    /// A node's clock runs this many ms ahead of the world's (behind when negative).
    Skew(usize, i64),
    /// A node's device does this at its n-th durable write from now.
    Disk(usize, u64, DiskFault),
    /// The differential's writes (`history`), each by node i: mints a thing with its account as admin
    /// (`New`) or with thing k as admin (`NewIn`), a value written, held by a strong from where it
    /// was made; writes thing k; gives a holder a role on thing k (`Give`: nothing more);
    /// `Grant`, a rule test's shorthand: gives node j's account the role and node j holds the
    /// thing from its account; lowers a holder to a role; removes a holder (`Remove`); rotates thing k's secrets; adds or removes a strong from its
    /// account (`None`) or from a thing to thing k; pairs a new node to its account (the next
    /// index); removes node j from its account (`Unpair`: erasing, notes/accounts.md
    /// Removing; node j acts for no account from then on).
    New(usize),
    NewIn(usize, usize),
    Write(usize, usize),
    Give(usize, usize, history::Holder, history::Gives),
    Grant(usize, usize, usize, history::Gives),
    Lower(usize, usize, history::Holder, history::Gives),
    Remove(usize, usize, history::Holder),
    Rotate(usize, usize),
    Strong(usize, Option<usize>, usize),
    Unstrong(usize, Option<usize>, usize),
    Pair(usize),
    Unpair(usize, usize),
    /// Node i redeems a locator of thing k for its account (`Node::redeem`), the link made at
    /// an online node where the public reads it, preferably the node that minted the thing.
    Redeem(usize, usize),
}

/// Every name a printed script uses.
#[allow(unused_imports)]
pub mod script {
    pub use super::DiskFault::*;
    pub use super::Loss;
    pub use super::Step::*;
    pub use super::history::Gives::*;
    pub use super::history::Holder;
    pub use super::lies::Lie::*;
}

impl Step {
    /// Simpler forms of this step, for shrinking: shorter times, fewer faults, a later device
    /// fault, a smaller skew, a lesser role.
    pub fn simpler(&self) -> Vec<Step> {
        match self {
            Step::Advance(ms) if *ms > 1 => vec![Step::Advance(ms / 2)],
            Step::Lossy(l) if !l.none() => {
                let mut v = Vec::new();
                for (i, f) in [l.drop, l.dup, l.delay].into_iter().enumerate() {
                    if f > 0 {
                        let mut x = *l;
                        let half = f / 2;
                        match i {
                            0 => x.drop = half,
                            1 => x.dup = half,
                            _ => x.delay = half,
                        }
                        v.push(Step::Lossy(x));
                    }
                }
                if l.delay_ms > 1 {
                    v.push(Step::Lossy(Loss { delay_ms: l.delay_ms / 2, ..*l }));
                }
                v
            }
            Step::Skew(i, ms) if *ms != 0 => vec![Step::Skew(*i, ms / 2)],
            Step::Disk(i, n, f) => {
                let mut v: Vec<Step> = (*f != DiskFault::Fail).then_some(Step::Disk(*i, *n, DiskFault::Fail)).into_iter().collect();
                if *n > 0 {
                    v.push(Step::Disk(*i, n / 2, *f));
                }
                v
            }
            Step::Grant(i, k, j, g) => g.lesser().map(|x| Step::Grant(*i, *k, *j, x)).into_iter().collect(),
            Step::Give(i, k, h, g) => g.lesser().map(|x| Step::Give(*i, *k, *h, x)).into_iter().collect(),
            _ => Vec::new(),
        }
    }
}

/// The variable that shrinks a failing script.
pub const SHRINK_VAR: &str = "OSIS_SYNC_SHRINK";

/// Plays one step on `w`; a note of what it did (empty: nothing to say).
pub fn step(w: &mut World, s: &Step) -> String {
    let note = step_of(w, s);
    w.check_parks();
    note
}

fn step_of(w: &mut World, s: &Step) -> String {
    // a node a shrunk script no longer makes (its `Pair` dropped) is skipped, as history steps are
    let named = match s {
        Step::Partition(a, b) | Step::Cut(a, b) => vec![*a, *b],
        Step::PowerOff(i) | Step::PowerOn(i) | Step::Skew(i, _) | Step::Disk(i, ..) => vec![*i],
        _ => Vec::new(),
    };
    if named.iter().any(|i| *i >= w.len()) {
        return "skipped: no such node".into();
    }
    match s {
        Step::Run => {
            w.run();
            history::ran(w);
        }
        Step::Advance(ms) => w.advance(*ms),
        Step::Partition(a, b) => w.partition(*a, *b),
        Step::Heal => w.heal(),
        Step::Cut(a, b) => w.cut(*a, *b),
        Step::PowerOff(i) => w.power_off(*i),
        Step::PowerOn(i) => w.power_on(*i),
        Step::Lossy(l) => w.net.loss = *l,
        Step::Skew(i, ms) => w.skew(*i, *ms),
        Step::Disk(i, n, f) => w.disk_fault(*i, *n, *f),
        Step::New(..) | Step::NewIn(..) | Step::Write(..) | Step::Give(..) | Step::Grant(..) | Step::Lower(..) | Step::Remove(..) | Step::Rotate(..) | Step::Strong(..) | Step::Unstrong(..) | Step::Pair(..) | Step::Unpair(..) | Step::Redeem(..) => return history::step(w, s),
    }
    String::new()
}

/// Plays `steps` on `w`, recording each so a failure prints the script with `replay` (the call
/// that replays it). The script is returned: held while the caller checks the outcome, a failed
/// check prints it too.
pub fn play(w: &mut World, steps: &[Step], replay: String) -> Script<Step> {
    let mut script = Script::new("crate::harness::script", SHRINK_VAR, replay);
    for (k, s) in steps.iter().enumerate() {
        if w.tracer.is_some() && !osis_base::testenv::quiet() {
            eprintln!("w{} step {k}: {s:?}", w.id);
        }
        script.push(s.clone(), String::new());
        let note = step(w, s);
        if !note.is_empty() {
            script.note(note);
        }
    }
    script
}

/// A shrink candidate (`shrinking`) that makes more than this many times the most deliveries in
/// one run of the history it shrinks counts as not failing: a storm the shrink made, not the
/// failure (a failing run that storms meets its world's own cap first). At 1 a candidate that only delivers in another
/// order may be cut; at infinity a livelocked candidate runs to its world's cap (`STORM_CAP`).
pub const SHRINK_STORM: u64 = 3;

thread_local! {
    /// The most deliveries any world on this thread has made in one run (`shrinking` measures
    /// the history it shrinks by it).
    static MOST: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// The delivery cap of the shrink candidate this thread plays (`capped`).
    static CANDIDATE_CAP: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// The panic of a world past its candidate cap (`capped`).
struct Capped;

/// `f` with every world on this thread capped at `cap` deliveries in one run, as its own cap
/// counts: `None` when one went past it (its world's own cap, when lower, panics as a storm as
/// ever).
pub fn capped<T>(cap: u64, f: impl FnOnce() -> T) -> Option<T> {
    use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
    let prev = CANDIDATE_CAP.replace(Some(cap));
    let r = catch_unwind(AssertUnwindSafe(f));
    CANDIDATE_CAP.set(prev);
    match r {
        Ok(t) => Some(t),
        Err(e) if e.is::<Capped>() => None,
        Err(e) => resume_unwind(e),
    }
}

/// Runs `run` (which plays a script with `play`); with `OSIS_SYNC_SHRINK` set, a failure is
/// shrunk (`osis_base::testenv::shrinking`): each candidate played once by `replay(steps,
/// false)` under a delivery cap of `SHRINK_STORM` times the most any world of `run` made in one
/// run (`capped`; past it the candidate does not fail), the shrunk run by `replay(steps, true)`.
/// Each of `elsewhere` plays the shrunk script under the same cap and says whether it fails the
/// same way (`reference::holds_on`: on seed 0's world).
pub fn shrinking(run: impl FnOnce(), replay: impl Fn(&[Step], bool), elsewhere: &[osis_base::testenv::Elsewhere<'_, Step>]) {
    MOST.set(0);
    let base = std::cell::Cell::new(None);
    // the run shrunk is measured before its first candidate plays
    let cap = || {
        let most = base.get().unwrap_or_else(|| MOST.get());
        base.set(Some(most));
        most.saturating_mul(SHRINK_STORM).max(1)
    };
    let candidate = |steps: &[Step], last: bool| {
        if last {
            return replay(steps, true);
        }
        let _ = capped(cap(), || replay(steps, false));
    };
    type Capped<'a> = Box<dyn Fn(&[Step]) + 'a>;
    let capped_plays: Vec<(&str, Capped)> = elsewhere.iter().map(|&(name, play)| (name, Box::new(move |steps: &[Step]| { capped(cap(), || play(steps)); }) as Capped)).collect();
    let elsewhere: Vec<osis_base::testenv::Elsewhere<Step>> = capped_plays.iter().map(|(name, play)| (*name, &**play)).collect();
    osis_base::testenv::shrinking(SHRINK_VAR, run, candidate, Step::simpler, &elsewhere);
}
