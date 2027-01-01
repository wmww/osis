//! The tests' network (`internals::ManualNet`): nodes in one process, joined by queues the test
//! delivers, on one manual clock. No part of a product.

use crate::handle::WeakOsis;
use crate::watch::lock;
use osis_base::{Clock, ManualClock, Mono, Tid, Time};
use osis_sync::{ConnId, Input, Links, NodeKey, Out, apply};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

/// A test network: every node made with it (`internals::Knobs::net`) reaches the others by key,
/// in one process, deterministically, on one manual clock. Nothing moves until `run` (or
/// `advance`) delivers: each delivery steps one node under its lock, and what the step gives is
/// queued here. Sync never knows it runs on this: the nodes' outputs are their own.
#[derive(Clone)]
pub struct ManualNet(Arc<Mutex<Fabric>>);

struct Fabric {
    clock: Arc<ManualClock>,
    nodes: Vec<(Option<WeakOsis>, Option<[u8; 32]>)>,
    queue: VecDeque<(usize, Input)>,
    wakes: BTreeMap<usize, Mono>,
    /// Each live connection end: (node, conn) -> the other end.
    links: BTreeMap<(usize, ConnId), (usize, ConnId)>,
    /// Bytes each end sent so far (what the transport took).
    sent: BTreeMap<(usize, ConnId), u64>,
    accepted: u64,
    /// Nodes cut off from the network: dials to and from them fail.
    offline: std::collections::BTreeSet<usize>,
    /// Client sockets by URL (`Osis::listen` at a `unix://` URL), and the accepted ends of connections
    /// dialed there: main sessions (spec/sync-transport.md §6).
    sockets: BTreeMap<String, usize>,
    main: std::collections::BTreeSet<(usize, ConnId)>,
    /// `lose_next_bytes_to`: the node whose next bytes are lost, its connection cut.
    lose: Option<usize>,
    /// Connections that came up at each node so far (tests: what dialed).
    ups: BTreeMap<usize, usize>,
    /// Deliveries this run, against `MANUAL_CAP`.
    deliveries: u64,
    /// Deliveries since the clock last moved, over every run, against `MANUAL_STANDING_CAP`, and
    /// where it stood.
    standing: (u64, Time),
    /// The storm caps are divided by `SHRINK_STORM_DIV` (`ManualNet::storm_sooner`).
    sooner: bool,
    /// The notifications the test expects (`ManualNet::expect`).
    expected: Vec<Expected>,
    /// Holds armed (`ManualNet::hold`), by id, and the next id.
    holds: BTreeMap<u64, HoldRule>,
    next_hold: u64,
    /// Per receiving end held back: the hold that stopped it, and the bytes sent to it since, in
    /// order.
    held: BTreeMap<(usize, ConnId), (u64, Vec<u8>)>,
    /// Per node root, the place of the last notification checked.
    notified: BTreeMap<Tid, crate::Place>,
}

/// A notification a test expects: of the node (its node root) and the kind given.
type Expected = Arc<dyn Fn(Tid, &osis_engine::Note) -> bool + Send + Sync>;

/// A message on its way, as a hold judges it (`ManualNet::hold`): sent by node `from` to node `to`.
pub struct Sent<'a> {
    /// The sender's place on the network.
    pub from: usize,
    /// The receiver's place on the network.
    pub to: usize,
    /// The message.
    pub msg: &'a osis_proto::Msg,
}

/// What a hold stops at (`ManualNet::hold`).
type HoldRule = Arc<dyn Fn(&Sent) -> bool + Send + Sync>;

/// A hold armed (`ManualNet::hold`), for its `release`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hold(u64);

/// Deliveries one `run` may make before it panics as a storm. At 0 nothing runs; at infinity a
/// storm whose clock moves (wakes) hangs the test instead of failing it. A storm of costly ones
/// (a second each) ends where its seed runner marks it hung (`testenv::hung`).
const MANUAL_CAP: u64 = 20_000;

/// Deliveries the network may make with the clock standing, over every run, before it panics as
/// a storm: what a storm at one instant reaches first, in a fixed count of deliveries, so it fails
/// alike however costly each is (a shrink's candidates included). About 4x the most any test or
/// driver seed delivers so (506). At 0 nothing runs; at infinity such a storm runs to `MANUAL_CAP`
/// or the seed timeout.
const MANUAL_STANDING_CAP: u64 = 2_000;

/// What `ManualNet::storm_sooner` divides both storm caps by, for a shrink's candidates of a
/// storm: each runs to the cap, so the cap is their cost. At 1 a shrink of a storm of costly
/// deliveries takes an hour; past 4 the standing cap is under what a history with no storm
/// delivers (506), and a candidate that only looks like the storm is kept.
const SHRINK_STORM_DIV: u64 = 4;

/// How far ahead `run` looks for a wake before it calls the network quiet: an hour of simulated
/// time. At 0 timers never run; at infinity a node with a periodic timer never lets `run` end.
const MANUAL_HORIZON_MS: u64 = 3_600_000;

impl ManualNet {
    /// A network whose nodes run on `clock` (give each node the same clock, `Knobs::clock`).
    pub fn new(clock: Arc<ManualClock>) -> ManualNet {
        ManualNet(Arc::new(Mutex::new(Fabric { clock, nodes: Vec::new(), queue: VecDeque::new(), wakes: BTreeMap::new(), links: BTreeMap::new(), sent: BTreeMap::new(), ups: BTreeMap::new(), accepted: 0, offline: Default::default(), sockets: BTreeMap::new(), main: Default::default(), lose: None, deliveries: 0, standing: (0, Time(0)), sooner: false, expected: Vec::new(), notified: BTreeMap::new(), holds: BTreeMap::new(), next_hold: 0, held: BTreeMap::new() })))
    }

    /// Tests only: this network as it stands, on `clock` (a copy of its own), inside a world copy
    /// (`osis_base::copying`; notes/test-harnesses.md, Copied worlds): its queue, connections,
    /// wakes and expectations, no node bound yet (`internals::test_copy_node` binds each copy at
    /// its original's place).
    #[doc(hidden)]
    pub fn test_copy(&self, clock: Arc<ManualClock>) -> ManualNet {
        let f = lock(&self.0);
        ManualNet(Arc::new(Mutex::new(Fabric {
            clock,
            nodes: f.nodes.iter().map(|n| (None, n.1)).collect(),
            queue: f.queue.clone(),
            wakes: f.wakes.clone(),
            links: f.links.clone(),
            sent: f.sent.clone(),
            accepted: f.accepted,
            offline: f.offline.clone(),
            sockets: f.sockets.clone(),
            main: f.main.clone(),
            lose: f.lose,
            ups: f.ups.clone(),
            deliveries: f.deliveries,
            standing: f.standing,
            sooner: f.sooner,
            expected: f.expected.clone(),
            notified: f.notified.clone(),
            holds: f.holds.clone(),
            next_hold: f.next_hold,
            held: f.held.clone(),
        })))
    }

    /// A new node's place (`Osis::start`).
    pub(crate) fn join(&self) -> usize {
        let mut f = lock(&self.0);
        f.nodes.push((None, None));
        f.nodes.len() - 1
    }

    pub(crate) fn bind(&self, i: usize, db: WeakOsis) {
        if let Some(n) = lock(&self.0).nodes.get_mut(i) {
            n.0 = Some(db);
        }
    }

    /// Node `i` listens under `key`, which no other place on the network does any longer (a node
    /// opened again on its store takes its key over from its closed self).
    pub(crate) fn listen(&self, i: usize, key: [u8; 32]) {
        let mut f = lock(&self.0);
        for n in f.nodes.iter_mut() {
            if n.1 == Some(key) {
                n.1 = None;
            }
        }
        if let Some(n) = f.nodes.get_mut(i) {
            n.1 = Some(key);
        }
    }

    /// Cuts node `i` off (`false`) or brings it back: its connections end, both ends told.
    pub fn set_online(&self, i: usize, online: bool) {
        let mut f = lock(&self.0);
        if online {
            f.offline.remove(&i);
            return;
        }
        f.offline.insert(i);
        let ends: Vec<_> = f.links.iter().filter(|((a, _), (b, _))| *a == i || *b == i).map(|(k, _)| *k).collect();
        for (a, c) in ends {
            f.cut(a, c);
        }
    }

    /// Loses the next bytes delivered to node `i` and cuts that connection, both ends told: a
    /// reply lost on the way.
    pub fn lose_next_bytes_to(&self, i: usize) {
        lock(&self.0).lose = Some(i);
    }

    /// Whether a loss `lose_next_bytes_to` armed has not happened yet.
    pub fn loss_armed(&self) -> bool {
        lock(&self.0).lose.is_some()
    }

    /// Holds back each connection's traffic from the first message sent on it that `f` takes on:
    /// that message and every one after it in that direction wait, as on a slow link (a
    /// connection still delivers in order, spec/sync-transport.md §1), until `release`, while
    /// every other connection goes on. A connection cut while held loses what it held. A
    /// message sent before the hold is armed is never held.
    pub fn hold(&self, f: impl Fn(&Sent) -> bool + Send + Sync + 'static) -> Hold {
        let mut fb = lock(&self.0);
        fb.next_hold += 1;
        let id = fb.next_hold;
        fb.holds.insert(id, Arc::new(f));
        Hold(id)
    }

    /// Disarms hold `h` and delivers, next, what it held back, each connection in order.
    pub fn release(&self, h: Hold) {
        let mut f = lock(&self.0);
        f.holds.remove(&h.0);
        let ends: Vec<(usize, ConnId)> = f.held.iter().filter(|(_, (id, _))| *id == h.0).map(|(k, _)| *k).collect();
        for (t, c) in ends {
            if let Some((_, bytes)) = f.held.remove(&(t, c)) {
                f.queue.push_back((t, Input::Bytes { conn: c, bytes }));
            }
        }
    }

    /// Messages held back now (`hold`), over every connection.
    pub fn held(&self) -> usize {
        lock(&self.0).held.values().map(|(_, b)| frames(b).len()).sum()
    }

    /// Connections that came up at node `i` so far.
    pub fn ups(&self, i: usize) -> usize {
        lock(&self.0).ups.get(&i).copied().unwrap_or(0)
    }

    /// Node `i` listens at the client sockets among `urls` too.
    pub(crate) fn listen_sockets(&self, i: usize, urls: &[String]) {
        lock(&self.0).sockets.extend(urls.iter().filter(|u| crate::thin::is_socket(u)).map(|u| (u.clone(), i)));
    }

    pub(crate) fn queue(&self, from: usize, out: Vec<Out>) {
        let mut f = lock(&self.0);
        apply(out, &mut FabricLinks { f: &mut f, node: from });
    }

    /// From now on a storm is one at a quarter of the caps (`SHRINK_STORM_DIV`): for a shrink's
    /// candidates of a history that stormed at the full ones, whose result is then played at
    /// the full caps again.
    pub fn storm_sooner(&self) {
        lock(&self.0).sooner = true;
    }

    /// Delivers until nothing is queued and no wake is due within an hour of simulated time,
    /// moving the clock to each wake. Panics as a storm past `MANUAL_CAP` deliveries, past
    /// `MANUAL_STANDING_CAP` with the clock standing, or once its seed is marked hung while it
    /// delivers; then at a notification the test does not expect (`expect`).
    pub fn run(&self) {
        let horizon = Time(lock(&self.0).clock.now_wall_ms().0.saturating_add(MANUAL_HORIZON_MS));
        self.until(horizon, false, false);
        self.check_notified();
    }

    /// Delivers one input or wake at a time until `f` is ready, and how long that took in
    /// simulated time (wakes move the clock; deliveries take none). Panics if no wake within an
    /// hour moves it on, or as `run` at a storm or a notification its test does not expect.
    pub fn drive<T>(&self, f: impl std::future::Future<Output = T>) -> (T, u64) {
        let mut f = std::pin::pin!(f);
        let start = lock(&self.0).clock.now_wall_ms();
        loop {
            if let std::task::Poll::Ready(r) = f.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) {
                self.check_notified();
                return (r, lock(&self.0).clock.now_wall_ms().0.saturating_sub(start.0));
            }
            let horizon = Time(lock(&self.0).clock.now_wall_ms().0.saturating_add(MANUAL_HORIZON_MS));
            assert!(self.until(horizon, false, true), "manual net: a call waits on nothing due within an hour");
        }
    }

    /// From now on, notifications of node root `node` of a kind `f` takes are expected: every
    /// other one a node on this network fires fails the next `run` or `advance`. A notification
    /// reports a problem (notes/notifications.md), so an honest run fires none but those
    /// its test provokes.
    pub fn expect(&self, f: impl Fn(Tid, &osis_engine::Note) -> bool + Send + Sync + 'static) {
        lock(&self.0).expected.push(Arc::new(f));
    }

    /// Panics at a notification fired by a node open on this network since the last check that
    /// the test does not expect (`expect`).
    fn check_notified(&self) {
        let (nodes, expected) = {
            let f = lock(&self.0);
            (f.nodes.iter().filter_map(|n| n.0.clone()).collect::<Vec<_>>(), f.expected.clone())
        };
        for n in nodes {
            let Some(db) = n.hold() else { continue };
            let node = db.node_root();
            loop {
                let from = lock(&self.0).notified.get(&node).map_or(crate::Start::Oldest, |p| crate::Start::After(*p));
                let Ok(page) = db.history(&crate::Scope::Aspects(vec![(node, osis_schema::core_types::NOTIFICATION.name())]), from, usize::MAX) else { break };
                for c in &page.items {
                    lock(&self.0).notified.insert(node, c.place);
                    let Some(crate::Body::Value(Some(x))) = c.at(node, osis_schema::core_types::NOTIFICATION).map(|p| p.body) else { continue };
                    assert!(x.kind.is_some(), "manual net: node {node} notified a kind this build does not know: {}", x.message);
                    let Some(kind) = x.kind else { continue };
                    let n = osis_engine::Note { kind, message: x.message, details: x.details, things: x.things, actors: x.actors, commit: x.commit };
                    assert!(expected.iter().any(|e| e(node, &n)), "manual net: node {node} notified unexpected {n:?}: an honest run notifies nothing (`ManualNet::expect`)");
                }
                if !page.more {
                    break;
                }
            }
        }
    }

    /// Delivers what is queued and the wakes due now, leaving the clock where it is: what a call
    /// through another node on this network waits on (`port::client`).
    pub(crate) fn deliver(&self) {
        let now = lock(&self.0).clock.now_wall_ms();
        self.until(now, false, false);
    }

    /// Delivers every input and wake up to `ms` from now, then sets the clock there.
    pub fn advance(&self, ms: u64) {
        let to = Time(lock(&self.0).clock.now_wall_ms().0.saturating_add(ms));
        self.until(to, true, false);
        self.check_notified();
    }

    /// Delivers one input or wake due now, if any: tests read a node between deliveries.
    pub fn step(&self) -> bool {
        let now = lock(&self.0).clock.now_wall_ms();
        self.until(now, false, true)
    }

    /// Delivers up to `to` (one delivery if `once`); whether anything was delivered.
    fn until(&self, to: Time, set: bool, once: bool) -> bool {
        let mut any = false;
        lock(&self.0).deliveries = 0;
        loop {
            osis_base::testenv::checkpoint();
            let next = {
                let mut f = lock(&self.0);
                if let Some(x) = f.queue.pop_front() {
                    Some(x)
                } else {
                    // wakes are on the monotonic clock: `to` read on it, as far ahead as on the wall
                    let (wall, mono) = (f.clock.now_wall_ms(), f.clock.mono());
                    let until = mono.after(to.0.saturating_sub(wall.0));
                    let w = f.wakes.iter().filter(|(n, at)| **at <= until && !f.offline.contains(n)).min_by_key(|(n, at)| (**at, **n)).map(|(n, at)| (*n, *at));
                    w.map(|(n, at)| {
                        f.wakes.remove(&n);
                        f.clock.advance(at.0.saturating_sub(mono.0));
                        (n, Input::Tick)
                    })
                }
            };
            let Some((i, input)) = next else { break };
            any = true;
            let (db, main) = {
                let mut f = lock(&self.0);
                f.deliveries += 1;
                let now = f.clock.now_wall_ms();
                f.standing = if now == f.standing.1 { (f.standing.0 + 1, now) } else { (1, now) };
                let still = f.standing.0;
                let hung = osis_base::testenv::hung();
                let div = if f.sooner { SHRINK_STORM_DIV } else { 1 };
                assert!(f.deliveries <= MANUAL_CAP / div && still <= MANUAL_STANDING_CAP / div && !hung, "manual net: a storm: {} deliveries this run, {still} with the clock standing, queued {}{}", f.deliveries, f.queue.len(), if hung { "; its seed hung" } else { "" });
                let main = matches!(input, Input::Up { conn, .. } if f.main.remove(&(i, conn)));
                if let (Some(l), Input::Bytes { conn, .. }) = (f.lose, &input)
                    && l == i
                {
                    f.lose = None;
                    let conn = *conn;
                    // Invariant: a transport gives nothing past a gap: what followed on it is lost too
                    f.queue.retain(|(n, x)| !(*n == i && matches!(x, Input::Bytes { conn: c, .. } if *c == conn)));
                    // the other end holds this end as its peer: cut from there
                    let other = f.links.get(&(i, conn)).copied();
                    if let Some((b, d)) = other {
                        f.cut(b, d);
                    }
                    continue;
                }
                (f.nodes.get(i).and_then(|n| n.0.as_ref()).and_then(WeakOsis::hold), main)
            };
            if let Some(db) = db {
                db.step(input, main);
            }
            if once {
                break;
            }
        }
        if set {
            let f = lock(&self.0);
            if f.clock.now_wall_ms() < to {
                f.clock.set(to);
            }
        }
        any
    }
}

impl Fabric {
    /// Ends the connection at (`a`, `c`): the other end hears `Closed`.
    fn cut(&mut self, a: usize, c: ConnId) {
        if let Some((b, d)) = self.links.remove(&(a, c)) {
            self.links.remove(&(b, d));
            self.held.remove(&(a, c));
            self.held.remove(&(b, d));
            self.queue.push_back((a, Input::Closed { conn: c }));
            self.queue.push_back((b, Input::Closed { conn: d }));
        }
    }

    /// Of `bytes` sent by node `from` to end (`to`, `c`), what goes now: all of it but where a
    /// hold stops the connection (`ManualNet::hold`), whose held bytes take the rest.
    fn hold_back(&mut self, from: usize, to: usize, c: ConnId, bytes: &[u8]) -> Vec<u8> {
        if let Some((_, held)) = self.held.get_mut(&(to, c)) {
            held.extend_from_slice(bytes);
            return Vec::new();
        }
        if self.holds.is_empty() {
            return bytes.to_vec();
        }
        // a session sends whole frames: the Hello decodes as no message
        for (at, body) in frames(bytes) {
            let Ok(msg) = osis_proto::Msg::decode(body) else { continue };
            let sent = Sent { from, to, msg: &msg };
            if let Some(id) = self.holds.iter().find(|(_, f)| f(&sent)).map(|(id, _)| *id) {
                let (now, held) = bytes.split_at(at);
                self.held.insert((to, c), (id, held.to_vec()));
                return now.to_vec();
            }
        }
        bytes.to_vec()
    }
}

/// The frames of `bytes` (spec/wire.md §11.1), each where it starts and its body; a frame cut
/// short ends them.
fn frames(bytes: &[u8]) -> Vec<(usize, &[u8])> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(&[a, b, c, d]) = bytes.get(at..at + 4) {
        let len = u32::from_be_bytes([a, b, c, d]) as usize;
        let Some(body) = bytes.get(at + 4..at + 4 + len) else { break };
        out.push((at, body));
        at += 4 + len;
    }
    out
}

/// One node's `Links` on the fabric.
struct FabricLinks<'a> {
    f: &'a mut Fabric,
    node: usize,
}

impl Links for FabricLinks<'_> {
    fn dial(&mut self, conn: ConnId, to: &osis_blob::Address, _: osis_transport::Within) {
        let f = &mut *self.f;
        let socket = f.sockets.get(&to.url).copied();
        let target = socket.or_else(|| f.nodes.iter().position(|n| n.1 == Some(to.key)));
        let Some(t) = target.filter(|t| *t != self.node && !f.offline.contains(t) && !f.offline.contains(&self.node)) else {
            f.queue.push_back((self.node, Input::Down { conn, error: "unreachable".into() }));
            return;
        };
        f.accepted += 1;
        let acc = ConnId(ConnId::ACCEPTED | f.accepted);
        if socket.is_some() {
            f.main.insert((t, acc));
        }
        f.links.insert((self.node, conn), (t, acc));
        f.links.insert((t, acc), (self.node, conn));
        // a dialer's key is ephemeral (spec/sync-transport.md §1): any key no node listens with
        let mut eph = [0u8; 32];
        eph[..8].copy_from_slice(&f.accepted.to_le_bytes());
        eph[31] = 0xee;
        f.queue.push_back((self.node, Input::Up { conn, peer: NodeKey(to.key), rank: 0, dialed: true, listener: NodeKey(to.key) }));
        *f.ups.entry(self.node).or_default() += 1;
        *f.ups.entry(t).or_default() += 1;
        f.queue.push_back((t, Input::Up { conn: acc, peer: NodeKey(eph), rank: 0, dialed: false, listener: NodeKey(to.key) }));
    }

    fn send(&mut self, conn: ConnId, bytes: &[u8]) {
        let f = &mut *self.f;
        let Some((t, c)) = f.links.get(&(self.node, conn)).copied() else { return };
        let total = f.sent.entry((self.node, conn)).or_default();
        *total += bytes.len() as u64;
        let total = *total;
        let bytes = f.hold_back(self.node, t, c, bytes);
        if !bytes.is_empty() {
            f.queue.push_back((t, Input::Bytes { conn: c, bytes }));
        }
        f.queue.push_back((self.node, Input::Taken { conn, bytes: total }));
    }

    fn close(&mut self, conn: ConnId) {
        let f = &mut *self.f;
        if let Some((t, c)) = f.links.remove(&(self.node, conn)) {
            f.links.remove(&(t, c));
            f.held.remove(&(t, c));
            f.held.remove(&(self.node, conn));
            f.queue.push_back((t, Input::Closed { conn: c }));
        }
    }

    fn wake(&mut self, at: Option<Mono>) {
        match at {
            Some(at) => drop(self.f.wakes.insert(self.node, at)),
            None => drop(self.f.wakes.remove(&self.node)),
        }
    }
}
