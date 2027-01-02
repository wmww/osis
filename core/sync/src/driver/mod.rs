//! The node, dials, timers and outputs (spec/sync-opens.md §1, spec/sync-transport.md).
//!
//! `Node::handle` is the whole of sync as a sans-IO step: it routes an input to its module (and
//! each member opens reports moved to streams; one opens holds until its connection runs waits there), then
//! settles every module (leave, store, read, opens, redeem, streams, status, life, again while one acted),
//! then decides its dials (`dials`), closes what a module closed, and collects sessions' bytes
//! and the earliest wake. `apply` is the one place outputs are carried out, through a `Links`:
//! the product's transports (`links`) or a test's network. Sync never knows how a peer is reached.
//!
//! State: connections and their sessions; dial candidates, redial times and the pair rule's held
//! dials (`dials`). A closed node (`Engine::closed`: a failed durable write, or a step that
//! failed) closes every connection and does nothing more (`shut`); the next open starts again
//! from what is durable. A connection this node dialed closes once it shares nothing and nothing
//! is under way on it (`keep_or_close`).

pub mod dials;
#[cfg(feature = "driver")]
pub mod links;

pub use crate::types::MAX_PEERS;
pub use dials::{DISCOVERED_KEEP, REDIAL_MS};

use crate::redeem::Redemptions;
use crate::opens::{Moved, Opens};
use crate::read::Read;
use crate::session::{Incoming, Owes, Session, Sessions, To};
use crate::status::{Counted, Everything, Standing, Status, SyncStatus};
use crate::store::Store;
use crate::streams::Streams;
use crate::types::{ConnId, Cx, FromEngine, Input, OrFail, Out, Result, Scope, SourceClass, SyncConfig, Unit, Waiting};
use dials::{Dials, NodePeers};
use crate::leave::Leave;
use crate::life::Life;
use osis_base::{Mono, Tid, Time};
use osis_crypto::NodeRng;
use osis_engine::Engine;
use osis_engine::sync::Holding;
use osis_blob::Address;
use osis_transport::Within;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Why a node closed, where only its store says that it failed (`Engine::close`).
const STORAGE: &str = "its storage failed";

/// The units carrying a thing that another node may hold; none for a thing not held.
type Carrying<'a> = dyn FnMut(&Tid) -> Result<Option<BTreeSet<Unit>>> + 'a;

/// Where a node's outputs go: a transport, or a test's network. Synchronous; what comes of each
/// call comes back as `Input`s (a dial as `Up` or `Down`, a peer's bytes as `Bytes`, a close as
/// `Closed` at the other end, a wake as `Tick`).
pub trait Links {
    fn dial(&mut self, conn: ConnId, to: &Address, within: Within);
    fn send(&mut self, conn: ConnId, bytes: &[u8]);
    fn close(&mut self, conn: ConnId);
    /// The node's one wake, on its monotonic clock (`Engine::mono`; `None`: none): replaces any
    /// earlier one.
    fn wake(&mut self, at: Option<Mono>);
}

/// Carries out `out`, the one place outputs are: sends and dials in the order made, then
/// closes (a closing node's last bytes go first, spec/sync-streams.md §4 Reports), then the
/// last wake given, the node's next as it stood then (one lost would stop the node; one left
/// standing once the node needs none ticks it idle, its time moving on unasked).
pub fn apply(out: Vec<Out>, links: &mut impl Links) {
    let mut closes = Vec::new();
    let mut wake: Option<Option<Mono>> = None;
    for o in out {
        match o {
            Out::Send(c, bytes) => links.send(c, &bytes),
            Out::Dial(c, to, within) => links.dial(c, &to, within),
            Out::Close(c) => closes.push(c),
            Out::Wake(at) => wake = Some(at),
        }
    }
    for c in closes {
        links.close(c);
    }
    if let Some(at) = wake {
        links.wake(at);
    }
}

/// The driver's own state.
#[derive(Clone, Debug, Default)]
struct Driver {
    sessions: Sessions,
    dials: Dials,
    /// What the store follows of the engine.
    store: crate::store::Follow,
    /// The memo effects the dial peers follow.
    fx: dials::PeersFx,
    /// Opens' `changed_end` and redeem's `follows` the dials last followed.
    changed: (u64, u64),
    /// What opens follows of the node, and leave.
    opens: crate::opens::holds::Fx,
    leave: crate::leave::Feeds,
    /// Connections that end as nobody is to be met there until something changes.
    useless: BTreeSet<ConnId>,
    /// What the client port's owner has to answer or forget (`Node::port`).
    port: Vec<PortEvent>,
    /// Outputs made outside a step (`Node::redeem`), carried out with the next step's.
    pending: Vec<Out>,
    /// The owner's client connections (`Node::connect`), dialing or up, and the last one's
    /// number.
    clients: std::collections::BTreeSet<ConnId>,
    next_client: u64,
    /// Connections whose peer owed this side something beside replies at the last step's end
    /// (`owe`).
    owing: std::collections::BTreeSet<ConnId>,
    /// The deliveries under way, each a read of a connection (`bytes`) by the pass it is
    /// (`Engine::open_pass`, spec/history.md §12 The passes): closed at a settle's end once
    /// streams has none of it under way (`Streams::deliveries`).
    delivering: BTreeSet<u64>,
    /// The things a held ephemeral part falls on (`Engine::fell_feed`).
    fell: Option<osis_base::memo::Feed<osis_base::Tid>>,
}

/// The client port as the node's owner sees it (spec/wire.md §11.2 kinds 24-29): sync carries
/// these requests and their answers on its sessions and judges none of them. Served: a peer's
/// requests on any connection. Used: the owner's own requests on its client connections
/// (`Node::connect`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortEvent {
    /// A request of the peer's (Auth, Call, Sub, Unsub): answered with `Node::port_answer`.
    Request(ConnId, crate::session::RequestId, Box<osis_proto::Msg>),
    /// A client connection came up: its requests may go (`Node::port_request`).
    Up(ConnId),
    /// The answer to the owner's request (`Node::port_request`): Reply, Ok or Error.
    Reply(ConnId, crate::session::RequestId, Box<osis_proto::Msg>),
    /// A Notify on a client connection.
    Notify(ConnId, Box<osis_proto::Msg>),
    /// A connection ended, or a client connection's dial failed: its port session goes, and
    /// every request of the owner's on it is unanswered.
    Closed(ConnId),
}

/// One node's sync: its engine, its store and every module.
pub struct Node {
    engine: Engine,
    store: Store,
    rng: Box<dyn NodeRng>,
    cfg: SyncConfig,
    /// The wall clock, for stamps and what judges them: the latest reading, so it never goes
    /// back for the node (spec/sync-streams.md §1 Waits).
    now: Time,
    /// The monotonic clock every wait kept in memory runs on.
    mono: Mono,
    /// Settle rounds of the last step (tests: `rounds`).
    rounds: u64,
    driver: Driver,
    opens: Opens,
    read: Read,
    streams: Streams,
    redeem: Redemptions,
    status: Status,
    leave: Leave,
    life: Life,
    /// Debug builds: the node's own trace (`Node::trace`), printed as each step ends.
    #[cfg(debug_assertions)]
    trace: Option<Box<crate::trace::Own>>,
}

/// What acted in one settle round (`Node::settle`), shown when its loop guard fires.
#[derive(Clone, Copy)]
enum Act {
    Start,
    Leave,
    Store,
    Opens,
    Read,
    Redeem,
    Streams,
    Status,
    Pull,
    Life,
}

const ACTS: [&str; 10] = ["start", "leave", "store", "opens", "read", "redeem", "streams", "status", "pull again", "life"];

/// The `Act`s of one round, a bit each.
#[derive(Clone, Copy)]
struct Acts(u16);

impl Acts {
    /// `acted`, noted as `a`'s when true.
    fn by(&mut self, a: Act, acted: bool) -> bool {
        self.0 |= u16::from(acted) << a as u16;
        acted
    }
}

impl std::fmt::Debug for Acts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(ACTS.iter().enumerate().filter(|(i, _)| self.0 >> i & 1 == 1).map(|(_, n)| n)).finish()
    }
}

/// The `Cx` over a node's fields, borrowed apart from its modules.
macro_rules! cx {
    ($n:expr, $out:expr) => {
        Cx { engine: &mut $n.engine, store: &mut $n.store, now: $n.now, mono: $n.mono, rng: &mut *$n.rng, out: $out }
    };
}

impl Node {
    /// A node over `engine`, whose ciphertext door is `store` (`Store::cipher`). Its first
    /// `handle` settles every module.
    pub fn open(engine: Engine, store: Store, cfg: SyncConfig, rng: Box<dyn NodeRng>) -> Node {
        let (now, mono) = (engine.wall(), engine.mono());
        let store_handle = store.clone();
        let mut driver = Driver::default();
        driver.dials.set_node(cfg.key.map(|k| k.0));
        Node { engine, store, rng, cfg, now, mono, rounds: 0, driver, opens: Opens::default(), read: Read::default(), streams: Streams::new(store_handle), redeem: Redemptions::default(), status: Status::default(), leave: Leave::default(), life: Life::default(), #[cfg(debug_assertions)] trace: None }
    }

    /// Debug builds: traces this node from now on (notes/sync-test-harness.md, Trace), each step's
    /// lines that `only` keeps handed to `sink` as the step ends (`d<step> +<ms>ms <took>ms <line>`). Turns
    /// `osis_base::trace`'s sink on for each thread that steps the node.
    #[cfg(debug_assertions)]
    pub fn trace(&mut self, only: crate::trace::Only, sink: Box<dyn FnMut(&str) + Send>) {
        let own = crate::trace::Own { trace: Default::default(), only, peers: Default::default(), steps: 0, since: self.mono, sink };
        self.trace = Some(Box::new(own));
    }

    /// Debug builds: lines noted on this thread for this node outside a step (a call on it
    /// reading or waiting) go to its own trace, if any, as a step with no input.
    #[cfg(debug_assertions)]
    pub fn trace_noted(&mut self) {
        if self.trace.is_some() && osis_base::trace::len() > 0 {
            self.traced(None, &[]);
        }
    }

    /// Debug builds: whether the node keeps its own trace (`trace`).
    #[cfg(debug_assertions)]
    pub fn traces(&self) -> bool {
        self.trace.is_some()
    }

    /// Debug builds: hands the node's own trace (if any) a step's input and outputs.
    #[cfg(debug_assertions)]
    fn traced(&mut self, input: Option<&Input>, out: &[Out]) {
        let Some(t) = self.trace.as_mut() else { return };
        if !osis_base::trace::on() {
            osis_base::trace::set(true);
        }
        let (store, engine) = (&self.store, &self.engine);
        let held = || {
            let entries = store.held_ids().unwrap_or_default().into_iter().flat_map(|s| store.entries(&s).unwrap_or_default().into_iter().map(move |e| (s, e.blob))).collect(); // not an answer: a debug trace
            (entries, engine.commit_ids().into_iter().collect())
        };
        t.stepped(input, out, held, (self.mono, engine.mono()));
    }

    /// One step: `input` taken, every module settled. The outputs must all reach `apply`.
    #[must_use = "every output must reach `apply`"]
    pub fn handle(&mut self, input: Input) -> Vec<Out> {
        #[cfg(debug_assertions)]
        let traced = self.trace.is_some().then(|| input.clone());
        let mut out = std::mem::take(&mut self.driver.pending);
        if self.store.closed() {
            self.engine.close(&STORAGE);
        }
        if self.engine.closed() {
            self.shut(Some(&input), &mut out);
            #[cfg(debug_assertions)]
            self.traced(traced.as_ref(), &out);
            return out;
        }
        self.read_clocks();
        self.rounds = 0;
        self.leave.begin(self.cfg.let_go);
        // one step, one commit: what it writes is durable, all or none, before any of its outputs
        // goes (notes/sync-driver.md, The step)
        self.engine.stage();
        // a step takes a delivery only where its input is a read (`bytes`)
        self.streams.set_delivery(None);
        // the compaction trigger runs at each step (spec/sync-compaction.md §1), on the reading
        // the last input left: what its snapshots cover is judged by the settle after it
        let r = self.engine.compactions().map(drop).local();
        // one delivery, one batch: what it brings is first held after the same reading, and this
        // node writes nothing of its own until it is taken in whole (spec/validity.md §5.1
        // Batch): the modules that write wait for the settle after it
        self.engine.begin_batch();
        let r = r.and_then(|()| self.step(input, &mut out)).and_then(|()| self.settle(&mut out, false));
        // on the reading it left: what the engine owes of its own (`Engine::end_batch`), and the
        // modules' writes
        let ended = self.engine.end_batch().local();
        let r = r.and(ended).and_then(|_| self.settle(&mut out, true)).and_then(|()| self.flush());
        // a failed step leaves what the modules hold in memory unknown beside the store: the
        // node closes. Only a local fault fails one (`Error`): a store failure, or a broken
        // invariant of this node's, which debug builds stop at
        if let Err(e) = &r {
            debug_assert!(e.is_store(), "a sync step failed on a fault: {e}");
            self.engine.close(e);
        }
        if self.store.closed() {
            self.engine.close(&STORAGE);
        }
        if !self.engine.closed() {
            self.owe();
            self.keep_or_close(&mut out);
            for c in self.driver.sessions.closing() {
                out.push(Out::Close(c));
                self.closed(c, "closed here", &mut out);
            }
            // last: what a close leaves due is dialed in this step, as nothing else may wake the node for it
            self.dial(&mut out);
        }
        // a failed step lands nothing (`Engine::land`)
        let landed = self.engine.land().local();
        if let Err(e) = &landed {
            self.engine.close(e);
            self.shut(None, &mut out);
            #[cfg(debug_assertions)]
            self.traced(traced.as_ref(), &out);
            return out;
        }
        self.driver.sessions.take_sends(&mut out);
        let at = osis_base::costs::scoped("next wake", || self.next_wake());
        out.push(Out::Wake(at));
        #[cfg(debug_assertions)]
        self.traced(traced.as_ref(), &out);
        out
    }

    /// The osis handle's writes and reads; after a write, `handle(Input::Wrote)`.
    pub fn engine(&mut self) -> &mut Engine {
        &mut self.engine
    }

    /// The node's store per unit, for reads (status views, tests).
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Blob `b`'s bytes held here (`store::blob_bytes`).
    pub fn blob_bytes(&mut self, b: &osis_base::BlobId) -> Result<Option<Vec<u8>>> {
        crate::store::blob_bytes(&mut self.engine, &self.store, b)
    }

    pub fn config(&self) -> &SyncConfig {
        &self.cfg
    }

    /// The owner changed its configuration; the next step follows it (`Input::Wrote`).
    pub fn set_config(&mut self, cfg: SyncConfig) {
        self.cfg = cfg;
        self.driver.dials.set_node(self.cfg.key.map(|k| k.0));
    }

    /// Where the node's dials stand.
    pub fn dials(&self) -> &Dials {
        &self.driver.dials
    }

    /// Tests only: the opens (`Opens`).
    #[doc(hidden)]
    pub fn opens(&self) -> &Opens {
        &self.opens
    }

    /// Tests only: streams (`Streams`).
    #[doc(hidden)]
    pub fn streams(&self) -> &crate::streams::Streams {
        &self.streams
    }

    /// Tests only: read (`Read`).
    #[doc(hidden)]
    pub fn read(&self) -> &crate::read::Read {
        &self.read
    }

    /// Tests only: what each module that keeps state per connection holds, as text.
    #[doc(hidden)]
    pub fn kept(&self) -> [(&'static str, String); 3] {
        [("driver", format!("{:?}", self.driver)), ("opens", format!("{:?}", self.opens)), ("streams", format!("{:?}", self.streams))]
    }

    /// Tests only: connection `c`'s session.
    #[doc(hidden)]
    pub fn session(&self, c: ConnId) -> Option<&Session> {
        self.driver.sessions.get(c)
    }

    /// How every unit held or shared stands, as of the last step (spec/sync-status.md §3).
    /// O(units × their sources): `status_of` reads one.
    pub fn status(&self) -> BTreeMap<Unit, SyncStatus> {
        self.status.all(&self.net())
    }

    fn net(&self) -> crate::status::Connected<'_> {
        crate::status::Connected { opens: &self.opens, streams: &self.streams }
    }

    /// How S stands, as of the last step: O(its sources).
    pub fn status_of(&self, s: &Unit) -> Option<SyncStatus> {
        self.status.of(s, &self.net())
    }

    /// The actor found by `name`, where this node met it since its start and a thing it holds names that actor: the proof of
    /// any other stands nowhere here.
    pub fn shown_by(&self, name: &crate::opens::Name) -> Option<osis_base::ActorId> {
        self.opens.found_by(name)
    }

    /// Connections up now, whichever side dialed.
    pub fn connections(&self) -> usize {
        self.driver.sessions.conns().count()
    }

    /// The client port's requests and ended connections since the last call, in order.
    pub fn port(&mut self) -> Vec<PortEvent> {
        std::mem::take(&mut self.driver.port)
    }

    /// Answers the client port's request `id` on `conn`; the bytes to send. Nothing for a
    /// connection gone.
    #[must_use = "every output must reach `apply`"]
    pub fn port_answer(&mut self, conn: ConnId, id: crate::session::RequestId, m: osis_proto::Msg) -> Vec<Out> {
        let Some(s) = self.driver.sessions.get_mut(conn) else { return Vec::new() };
        s.answer(id, m);
        let bytes = s.take_bytes();
        let out = if bytes.is_empty() { Vec::new() } else { vec![Out::Send(conn, bytes)] };
        #[cfg(debug_assertions)]
        self.traced(None, &out);
        out
    }

    /// Dials `to` as a client connection (spec/sync-transport.md §6), the owner's own: it proves
    /// nothing and shares nothing, so it carries only the client port's requests, kept until the
    /// owner ends it (`disconnect`) or it closes (`PortEvent::Closed`). `PortEvent::Up` once it is
    /// up. No dial candidate, never counted against `max_peers`.
    #[must_use = "every output must reach `apply`"]
    pub fn connect(&mut self, to: Address) -> (ConnId, Vec<Out>) {
        self.driver.next_client += 1;
        let conn = ConnId(ConnId::CLIENT | self.driver.next_client);
        self.driver.clients.insert(conn);
        self.read_clocks();
        self.driver.sessions.dialing(conn);
        let mut out = vec![Out::Dial(conn, to, Within::Anywhere)];
        out.push(self.wake_out());
        #[cfg(debug_assertions)]
        self.traced(None, &out);
        (conn, out)
    }

    /// Ends client connection `conn` (`connect`); `PortEvent::Closed` follows.
    #[must_use = "every output must reach `apply`"]
    pub fn disconnect(&mut self, conn: ConnId) -> Vec<Out> {
        let mut out = Vec::new();
        if self.driver.clients.contains(&conn) {
            out.push(Out::Close(conn));
            self.closed(conn, "disconnected by the owner", &mut out);
            out.push(self.wake_out());
        }
        #[cfg(debug_assertions)]
        self.traced(None, &out);
        out
    }

    /// Sends the owner's request `m` (Auth, Call, Sub, Unsub) on client connection `conn`, under
    /// the window; its answer comes as `PortEvent::Reply` with the id returned. `None`: the
    /// connection is not up.
    #[must_use = "every output must reach `apply`"]
    pub fn port_request(&mut self, conn: ConnId, m: osis_proto::Msg) -> Option<(crate::session::RequestId, Vec<Out>)> {
        if !self.driver.clients.contains(&conn) {
            return None;
        }
        self.read_clocks();
        let id = self.driver.sessions.get_mut(conn)?.request(To::Port, m);
        let mut out = Vec::new();
        self.driver.sessions.take_sends(&mut out);
        out.push(self.wake_out());
        #[cfg(debug_assertions)]
        self.traced(None, &out);
        Some((id, out))
    }

    /// Pushes a Notify on `conn` under the push rule (spec/sync-streams.md §2), or with `now`
    /// whatever the room (a lapse, the one small Notify that must go); `None`: it did not go, for
    /// lack of room (or the connection is gone).
    #[must_use = "every output must reach `apply`"]
    pub fn port_push(&mut self, conn: ConnId, m: osis_proto::Msg, now: bool) -> Option<Vec<Out>> {
        let s = self.driver.sessions.get_mut(conn)?;
        if now {
            s.push_now(m);
        } else if !s.push(m) {
            return None;
        }
        let mut out = Vec::new();
        self.driver.sessions.take_sends(&mut out);
        #[cfg(debug_assertions)]
        self.traced(None, &out);
        Some(out)
    }

    /// The node's wake as it stands, outside a step.
    pub fn wake_out(&mut self) -> Out {
        Out::Wake(self.next_wake())
    }

    /// Redeems a link (spec/links.md §2 Redeem) to hold its target from `held_from`, as whom this node writes that: a share link's
    /// first contact, kept until the join is held elsewhere, `Done` once the join is written; a
    /// locator's, `Done` once the node closure holds its target (spec/links.md §5 Redeeming a locator).
    pub fn redeem(&mut self, link: &osis_blob::Link, held_from: osis_base::Tid) -> Result<Waiting> {
        // its follow time runs from now (`FOLLOW_LINK_MS`)
        self.read_clocks();
        let mut out = Vec::new();
        let w = self.redeem.redeem(&mut cx!(self, &mut out), link, held_from);
        self.driver.pending.extend(out);
        w
    }

    /// Whether `link` is being redeemed here (`redeem`): not joined
    /// yet or the join not yet held at a source, and not ended or given up
    /// (`FOLLOW_LINK_MS`).
    pub fn redeeming(&self, link: &osis_blob::Link) -> bool {
        self.redeem.redeeming(link)
    }

    /// How thing `t` stands (spec/sync-status.md §3) for this node, or `of` one it serves; none of one not held, or that
    /// `of` may not read. Stamped reads alone.
    pub fn standing(&mut self, of: Option<osis_base::ActorId>, t: Tid) -> Result<Option<Standing>> {
        if of.is_some_and(|a| !self.engine.readable_by(&a, &t)) {
            return Ok(None);
        }
        let units: BTreeMap<Unit, SyncStatus> = self.engine.carrying(&t).local()?.into_iter().filter_map(|u| Some((u, self.status_of(&u)?))).filter(|(_, s)| s.holding.is_some()).collect();
        // held: read (its thing unit read) or kept in a blind store (its kept unit)
        let held = |u: Unit, h: Holding| units.get(&u).is_some_and(|s| s.holding == Some(h));
        if !held(Unit::Thing(t), Holding::Read) && !held(Unit::Kept(t), Holding::Kept) {
            return Ok(None);
        }
        let wait = self.wait(Scope::Thing(t));
        let connected = units.values().any(|s| !s.sources.is_empty());
        let full = units.values().flat_map(|s| s.sources.values()).any(|x| !x.waited());
        let by = units.values().filter_map(|s| s.stranded.as_ref()).flatten().copied().collect();
        Ok(Some(Standing::new(connected, matches!(wait, Waiting::Stranded(_)), wait == Waiting::Done, full, by)))
    }

    /// How everything `e` follows stands now: O(what moved since it was last asked).
    pub fn everything(&mut self, e: &mut Everything) -> Result<Standing> {
        let moved = match &mut e.moved {
            Some(f) => f.added(),
            None => {
                e.moved = Some(self.store.syncs_feed());
                self.store.syncs().into_keys().collect()
            }
        };
        for s in moved {
            e.note(s, self.store.holding(&s).is_some());
        }
        let of = e.of;
        e.follow(|s| {
            if of.is_some_and(|a| !s.tid().is_some_and(|t| self.engine.readable_by(&a, &t))) {
                return Ok(Counted::default());
            }
            let Some(st) = self.status_of(s) else { return Ok(Counted::default()) };
            let waits = self.on_status(|status, net, mut carrying, mut others| status.waits(net, s, &mut carrying, &mut others));
            Ok(Counted::new(&st, waits))
        })
    }

    /// Where a wait on `scope` stands (spec/sync-status.md §3): status's for its units.
    pub fn wait(&mut self, scope: Scope) -> Waiting {
        self.on_status(|status, net, carrying, others| status.wait(net, scope, carrying, others))
    }

    /// `f` of status, what it reads of opens and streams, the units carrying a thing that another node may hold (none for
    /// a thing not held), and whether another node may hold a unit.
    fn on_status<R>(&mut self, f: impl FnOnce(&Status, &crate::status::Connected<'_>, &mut Carrying<'_>, &mut dyn FnMut(&Unit) -> bool) -> R) -> R {
        let store = &self.store;
        // by the grants, not by who has S open: a unit just joined is open at no peer yet
        let others = |engine: &mut Engine, s: &Unit| engine.others_may_hold(s).local().or_fail(engine, store).unwrap_or(true);
        let engine = std::cell::RefCell::new(&mut self.engine);
        let mut carrying = |t: &Tid| {
            let mut e = engine.borrow_mut();
            let units = e.carrying(t).local()?;
            Ok((!units.is_empty()).then(|| units.into_iter().filter(|u| others(&mut e, u)).collect()))
        };
        let net = crate::status::Connected { opens: &self.opens, streams: &self.streams };
        f(&self.status, &net, &mut carrying, &mut |s| others(&mut engine.borrow_mut(), s))
    }

    /// Tests only: the settle rounds the last step took (the harness caps them: a settle loop
    /// that does not end is a pair of modules undoing each other).
    #[doc(hidden)]
    pub fn rounds(&self) -> u64 {
        self.rounds
    }

    fn step(&mut self, input: Input, out: &mut Vec<Out>) -> Result<()> {
        match input {
            // a dial this node ended as it came up
            Input::Up { conn, dialed: true, .. } if self.driver.dials.dialed_to(conn).is_none() && !self.driver.clients.contains(&conn) => out.push(Out::Close(conn)),
            Input::Up { conn, peer, rank, dialed, listener } => {
                let how = match (dialed, self.driver.dials.dialed_to(conn)) {
                    (true, Some(to)) => format!("dialed {}", osis_blob::address_to_text(&to)),
                    (true, None) => "dialed".into(),
                    (false, _) => "accepted".into(),
                };
                let detail = format!("{} up: {how}", conn_name(conn));
                log_conn(&detail);
                if dialed {
                    for other in self.driver.dials.up(conn, self.mono) {
                        out.push(Out::Close(other));
                        self.closed(other, "another address came up", out);
                    }
                }
                let mut s = Session::new(conn, peer, dialed, rank, listener, &mut cx!(self, out));
                if self.driver.clients.contains(&conn) {
                    s.client();
                    self.driver.port.push(PortEvent::Up(conn));
                }
                self.driver.sessions.insert(s);
            }
            Input::Taken { conn, bytes } => self.driver.sessions.taken(conn, bytes),
            Input::Bytes { conn, bytes } => self.bytes(conn, &bytes, out)?,
            Input::Closed { conn } => self.closed(conn, "ended", out),
            Input::Down { conn, error } => self.closed(conn, &error, out),
            Input::Tick => {
                osis_base::costs::count("driver: wakes", 1);
                self.engine.set_now(self.now);
                // the engine's own work runs once the clock turned a verdict: another module's
                // wake costs it no transaction
                if self.engine.timers_due() {
                    self.engine.tick().local()?;
                }
                for (conn, why) in self.driver.sessions.tick(self.mono) {
                    out.push(Out::Close(conn));
                    self.closed(conn, why.0, out);
                }
            }
            Input::Wrote => {
                self.driver.dials.configure(&self.cfg.dial, self.mono);
            }
            Input::Discovered { addr, tag } => self.driver.dials.heard(addr, tag, self.mono),
        }
        Ok(())
    }

    /// The dials the node makes now (spec/sync-opens.md §1): the dial peers that moved, a change
    /// that could make a peer share something, the pauses ended, within `max_peers`.
    fn dial(&mut self, out: &mut Vec<Out>) {
        let now = self.mono;
        let d = &mut self.driver;
        d.dials.settle_peers(&mut NodePeers { engine: &mut self.engine, store: &self.store, fx: &mut d.fx }, now);
        let redeem = &self.redeem;
        // the links' peers
        let all = || {
            redeem.dial_hints().into_iter().collect()
        };
        if let Some(hints) = d.fx.hints_moved(all) {
            d.dials.hint(&hints, now);
        }
        for (n, known) in d.dials.renamed() {
            if known { d.fx.lacks.want(n) } else { d.fx.lacks.unwant(&n) }
        }
        let (engine, opens) = (&self.engine, &self.opens);
        for n in d.fx.lacks.due() {
            // a link's actor is shown where its link says alone
            let meets = |p: &osis_base::ActorId| engine.meets_as(p).into_iter().filter(|a| !redeem.is_link(a)).collect();
            if let Some((_, lacks)) = d.fx.lacks.settle(&n, || opens.lacks(&n, &redeem.asks_as(engine, &n), meets)) {
                d.dials.cover(n, lacks, now);
            }
        }
        // a link or locator followed anew asks its peers for what they may now share, at once
        let changed = (self.opens.changed_end(), redeem.follows());
        if changed != d.changed {
            let redeemed = changed.1 != d.changed.1;
            d.changed = changed;
            d.dials.changed(now, redeemed);
        }
        d.dials.tick(now);
        for conn in d.dials.yields(now, self.cfg.max_peers) {
            d.sessions.remove(conn);
            out.push(Out::Close(conn));
        }
        for (conn, to) in d.dials.dial(now, self.cfg.max_peers) {
            d.sessions.dialing(conn);
            let within = d.dials.within(&to);
            out.push(Out::Dial(conn, to, within));
        }
    }

    /// What each peer owes beside replies, told to its session's stall clock (spec/sync-streams.md
    /// §1 Stall), for the sessions this step reached and those whose peer owed before: what a
    /// module waits on a peer for only changes by a step reaching its session, or ends.
    fn owe(&mut self) {
        // Invariant (security): a connected peer is waited for beyond what its record shows (a
        // source caught up, a naming answered) only for what it owes, and each module tells all
        // it waits on the peer for here, so a peer that stops answering is closed at its stall
        // and then counts by its record alone (spec/sync-streams.md §1 Stall). Only the peer's own
        // answers move it: what it owes is judged from this side's state, never its word.
        let conns: std::collections::BTreeSet<ConnId> = self.driver.sessions.touched().chain(self.driver.owing.iter().copied()).collect();
        for c in conns {
            let statements = self.opens.owed(c);
            let (reports, pull) = self.streams.owed(&self.opens, c);
            let owes = self.driver.sessions.get(c).is_some() && (statements.is_some() || reports.is_some() || pull.is_some());
            for (by, progress) in [(Owes::Statements, statements), (Owes::Reports, reports), (Owes::Pull, pull)] {
                self.driver.sessions.owe(c, by, progress);
            }
            match owes {
                true => self.driver.owing.insert(c),
                false => self.driver.owing.remove(&c),
            };
        }
    }

    /// Keep or close (spec/sync-opens.md §1), for the connections this node dialed (it never
    /// closes one it serves for sharing nothing, spec/sync-transport.md §5; those it dialed are
    /// at most `max_peers` sharing ones plus those about to close, so each step reads them all):
    /// one whose shared set has no member that counts, with nothing of opens under way and no link or locator redeemed on
    /// it, closes once its peer is quiet (`Session::quiet`: whatever the peer sent in answer to this side has arrived);
    /// its candidate is dialed again after a change. So does one on which this node showed the actor of a link it redeems
    /// no more.
    fn keep_or_close(&mut self, out: &mut Vec<Out>) {
        let mut close = Vec::new();
        for c in self.driver.dials.dialed_conns() {
            if !self.driver.sessions.get(c).is_some_and(|s| s.dialer && s.closing().is_none()) {
                continue;
            }
            // this node is a link's actor no more once the link is redeemed
            let over = self.opens.link_shown(c).is_some_and(|l| !self.redeem.is_link(&l));
            let useless = || self.opens.idle(c, |s| self.streams.read_out(c, s)) && !self.opens.shown_on(c).is_some_and(|(own, name)| self.redeem.asks_as(&self.engine, &name).iter().any(|a| a.0 == own));
            if (over || useless()) && self.driver.sessions.get_mut(c).is_some_and(Session::quiet) {
                close.push((c, over));
            }
        }
        for (c, over) in close {
            // (its peer may be met at once as another actor)
            if !over {
                self.driver.useless.insert(c);
            }
            out.push(Out::Close(c));
            self.closed(c, if over { "its link is redeemed" } else { "shares nothing" }, out);
        }
    }

    fn bytes(&mut self, conn: ConnId, bytes: &[u8], out: &mut Vec<Out>) -> Result<()> {
        let Some(s) = self.driver.sessions.get_mut(conn) else { return Ok(()) };
        // each read is a delivery of its own: what the peer sends later is another, so it
        // cannot keep this one under way
        let p = self.engine.open_pass();
        self.driver.delivering.insert(p);
        self.streams.set_delivery(Some(p));
        let r = s.receive(bytes, &mut cx!(self, out));
        self.dispatch(conn, r, out)
    }

    /// What `conn`'s session read (`Session::receive`), each message to its module, one opens holds back to it; a
    /// close closes the connection.
    fn dispatch(&mut self, conn: ConnId, r: std::result::Result<Vec<Incoming>, crate::session::Close>, out: &mut Vec<Out>) -> Result<()> {
        match r {
            Ok(ms) => {
                for m in ms {
                    if self.opens.holds_back(conn, &m) {
                        self.opens.hold(&mut self.driver.sessions, conn, m);
                    } else if !self.route(conn, m, out)? {
                        return Ok(());
                    }
                }
            }
            Err(e) => {
                out.push(Out::Close(conn));
                self.closed(conn, e.0, out);
            }
        }
        Ok(())
    }

    /// `m` to its module. Whether `conn` goes on: else it closed.
    fn route(&mut self, conn: ConnId, m: Incoming, out: &mut Vec<Out>) -> Result<bool> {
        let mut moved = Vec::new();
        let mut cx = cx!(self, out);
        let sessions = &mut self.driver.sessions;
        let mut known = true;
        match m.to() {
            Some(To::Opens) => self.opens.live(&mut cx, sessions, &mut self.driver.opens, (&self.driver.dials, &self.redeem), |o, x| o.message(x, conn, m, &mut moved)),
            Some(To::Streams) => self.streams.live(&mut cx, sessions, &self.opens, |st, x| st.message(x, conn, m)),
            Some(To::Read) => self.read.on_message(&mut cx, sessions, &self.opens, conn, m)?,
            Some(To::Port) => match m {
                Incoming::Request(id, m) => self.driver.port.push(PortEvent::Request(conn, id, Box::new(m))),
                Incoming::Reply(_, id, m) => self.driver.port.push(PortEvent::Reply(conn, id, Box::new(m))),
                // a Notify only where this node is the client
                Incoming::Push(m) if self.driver.clients.contains(&conn) => self.driver.port.push(PortEvent::Notify(conn, Box::new(m))),
                _ => {}
            },
            None => known = false,
        }
        self.moved(&mut moved, out)?;
        let why = if known { self.driver.sessions.get(conn).and_then(Session::closing) } else { Some("a message for no module") };
        if let Some(why) = why {
            out.push(Out::Close(conn));
            self.closed(conn, why, out);
        }
        Ok(why.is_none())
    }

    /// What opens held for connections that run now, to its modules. Whether there was any.
    fn release(&mut self, out: &mut Vec<Out>) -> Result<bool> {
        let mut any = false;
        for conn in self.opens.releasing() {
            while let Some(m) = self.opens.released(conn) {
                any = true;
                if !self.route(conn, m, out)? {
                    break;
                }
            }
        }
        Ok(any)
    }

    /// Hands each member opens reported moved to every module that follows members (and counts
    /// it for `max_peers`), whatever moved it.
    fn moved(&mut self, moved: &mut Vec<Moved>, out: &mut Vec<Out>) -> Result<()> {
        let mut cx = cx!(self, out);
        for m in moved.drain(..) {
            if let Moved::Joined(conn, s) = &m
                && self.opens.member(*conn, s).is_some_and(|x| x.own == SourceClass::Wanted)
            {
                self.leave.named(cx.store, s)?;
            }
            if let Moved::Left(conn, s, at) = m {
                self.status.left(s, conn, at);
            }
            if let Some(c) = m.conn() {
                self.driver.dials.sharing(c, self.opens.shares_any(c));
                match &m {
                    Moved::Showed(_, name, own) => self.driver.dials.found(c, *name, Some(*own), self.mono),
                    Moved::Found(_, name) => self.driver.dials.found(c, *name, None, self.mono),
                    Moved::Useless(_) => drop(self.driver.useless.insert(c)),
                    _ => {}
                }
            }
            self.streams.live(&mut cx, &mut self.driver.sessions, &self.opens, |st, x| st.member_moved(x, m));
        }
        Ok(())
    }

    /// A connection ended: its last bytes go (before the close, `apply`), its members leave.
    /// Connection `conn` ended or its dial failed, `why` (a module's own reason first).
    fn closed(&mut self, conn: ConnId, why: &str, out: &mut Vec<Out>) {
        let to = self.driver.dials.dialed_to(conn).map(|a| osis_blob::address_to_text(&a));
        let detail = match (self.driver.sessions.get(conn), to) {
            (Some(s), to) => format!("{} closed: {}{}", conn_name(conn), s.closing().unwrap_or(why), to.map(|t| format!(" (dialed {t})")).unwrap_or_default()),
            (None, Some(to)) => format!("{} dial to {to} failed: {why}", conn_name(conn)),
            (None, None) => String::new(),
        };
        if !detail.is_empty() {
            log_conn(&detail);
        }
        let s = self.driver.sessions.remove(conn);
        let useless = self.driver.useless.remove(&conn);
        self.driver.dials.ended(conn, useless, self.mono);
        if self.driver.clients.remove(&conn) && s.is_none() {
            self.driver.port.push(PortEvent::Closed(conn));
        }
        let Some(mut s) = s else { return };
        let bytes = s.take_bytes();
        if !bytes.is_empty() {
            out.push(Out::Send(conn, bytes));
        }
        self.streams.closed(conn);
        let mut moved = Vec::new();
        self.opens.closed(conn, &mut moved);
        let r = self.moved(&mut moved, out);
        r.or_fail(&mut self.engine, &self.store);
        self.read.closed(conn);
        self.driver.port.push(PortEvent::Closed(conn));
        // a store failure closes the node, whose next start drops the same entries
        let r = self.store.gone(crate::store::Source::Conn(conn));
        r.or_fail(&mut self.engine, &self.store);
    }

    /// Every module settled, again while one acted. One `Engine::follow` per round, before the modules: only to
    /// keep work small, as what they read refreshes itself. Not `own` (partway through a delivery's batch), the
    /// modules writing this node's own commits (redeem, life) wait: their values stay due for the settle after it.
    fn settle(&mut self, out: &mut Vec<Out>, own: bool) -> Result<()> {
        let mut moved = Vec::new();
        let mut guard = osis_base::loop_guard::LoopGuard::new("node-sync settle loop (Node::settle)");
        loop {
            self.rounds += 1;
            let mut acts = Acts(0);
            let mut cx = cx!(self, out);
            // the starts first: the links redeem has the engine follow, and the kept units this node's records
            // found it holding as a reader (spec/sync-set.md §2 Kept units at readers), are part of the sync set
            let mut acted = acts.by(Act::Start, osis_base::costs::scoped("redeem", || self.redeem.start(&mut cx))?);
            self.opens.live(&mut cx, &mut self.driver.sessions, &mut self.driver.opens, (&self.driver.dials, &self.redeem), |o, x| o.start(x, &mut moved))?;
            for (t, on) in self.opens.founding() {
                cx.engine.set_kept_at_readers(t, on).local()?;
                acted |= acts.by(Act::Opens, true);
            }
            cx.engine.follow().local()?;
            // leave first: what this node syncs, which every other module follows
            acted |= acts.by(Act::Leave, self.leave.settle(&mut crate::leave::Live { cx: &mut cx, opens: &self.opens, status: &self.status, feeds: &mut self.driver.leave })?);
            acted |= acts.by(Act::Store, osis_base::costs::scoped("driver store", || self.driver.store.settle(cx.engine, cx.store, cx.now))?);
            let sessions = &mut self.driver.sessions;
            let mut asks = Vec::new();
            acted |= acts.by(Act::Read, self.read.settle(&mut cx, sessions, &self.opens, &self.streams, &self.status, &mut asks)?);
            let settled = osis_base::costs::scoped("opens", || self.opens.live(&mut cx, sessions, &mut self.driver.opens, (&self.driver.dials, &self.redeem), |o, x| o.settle(x, &mut moved)))?;
            acted |= acts.by(Act::Opens, settled);
            self.moved(&mut moved, out)?;
            acted |= acts.by(Act::Opens, self.release(out)?);
            let mut cx = cx!(self, out);
            let sessions = &mut self.driver.sessions;
            for (conn, s, ask) in asks {
                self.streams.live(&mut cx, sessions, &self.opens, |st, x| st.ask(x, conn, s, ask));
            }
            if own {
                acted |= acts.by(Act::Redeem, osis_base::costs::scoped("redeem", || self.redeem.settle(&mut cx, &self.status))?);
            }
            // a held ephemeral part fell: the streams carrying its thing ask again
            let fell: BTreeSet<_> = self.driver.fell.get_or_insert_with(|| cx.engine.fell_feed()).added().into_iter().collect();
            if !fell.is_empty() {
                let mut units = BTreeSet::new();
                for s in self.streams.units(&self.opens) {
                    if cx.engine.scope(&s).local()?.iter().any(|t| fell.contains(t)) {
                        units.insert(s);
                    }
                }
                self.streams.live(&mut cx, sessions, &self.opens, |st, x| st.ephemeral_again(x, &units));
                acted = acts.by(Act::Streams, true);
            }
            acted |= acts.by(Act::Streams, self.streams.live(&mut cx, sessions, &self.opens, |st, x| st.tick(x))?);
                let mut pulls = Vec::new();
            acted |= acts.by(Act::Status, osis_base::costs::scoped("status", || self.status.settle(&mut cx, &self.opens, &self.streams, &self.read, &self.leave, &mut pulls))?);
            self.streams.live(&mut cx, sessions, &self.opens, |st, x| st.forget_gone(x));
            for conn in pulls {
                self.streams.live(&mut cx, sessions, &self.opens, |st, x| st.again(x, conn));
                acted = acts.by(Act::Pull, true);
            }
                // the duties of links the engine judges, on what this round settled
            if own {
                acted |= acts.by(Act::Life, self.life.settle(cx.engine)?);
            }
            // a delivery ends at a round that moved nothing, with no message it brought in hand
            // and nothing its step asked unanswered
            if !acted {
                let under_way = self.streams.deliveries(self.mono);
                let ended: Vec<u64> = self.driver.delivering.difference(&under_way).copied().collect();
                if ended.is_empty() {
                    return Ok(());
                }
                for p in ended {
                    self.driver.delivering.remove(&p);
                    self.engine.close_pass(p).local()?;
                }
            }
            if let Err(e) = guard.round(acts, || self.settle_bound()) {
                crate::types::restless(e);
                return Ok(());
            }
        }
    }

    /// The most settle rounds one step can take (`LoopGuard`): each act a round
    /// runs again for is one module moving one unit's or connection's state, and each of those
    /// settles once every module has read it, so a step takes at most every module acting once
    /// per unit and connection. At 0 every step that acts is cut short; at infinity a settle loop
    /// of two modules undoing each other's acts hangs the node.
    fn settle_bound(&self) -> (u64, String) {
        let (syncs, conns) = (self.store.synced_count(), self.driver.sessions.conns().count());
        (ACTS.len() as u64 * (syncs + conns + 1) as u64, format!("{syncs} units, {conns} connections"))
    }

    /// The end of a step: opens writes what changed of its records and evicts past
    /// `RECORD_BUDGET` (each record with every row of it and what was charged to it).
    fn flush(&mut self) -> Result<()> {
        self.opens.flush(&mut self.store)?;
        for id in self.opens.unloaded() {
            self.driver.opens.unloaded(id);
            self.streams.record_left(id);
        }
        Ok(())
    }

    /// The node is closed (`Engine::closed`): nothing queued goes (a frame may tell of what a
    /// failure undid: an Applied of a cursor not stored, a record answered but not written),
    /// every connection closes, a connection coming up (`input`) included, and nothing wakes the
    /// node. Peers see dropped connections, which every rule survives; the next open starts again
    /// from what is durable (spec/sync-store.md §5).
    fn shut(&mut self, input: Option<&Input>, out: &mut Vec<Out>) {
        out.clear();
        if let Some(Input::Up { conn, .. }) = input {
            out.push(Out::Close(*conn));
        }
        let conns: Vec<ConnId> = self.driver.sessions.conns().collect();
        for c in conns {
            self.driver.sessions.remove(c);
            out.push(Out::Close(c));
            self.driver.port.push(PortEvent::Closed(c));
        }
        for c in std::mem::take(&mut self.driver.clients) {
            out.push(Out::Close(c));
            self.driver.port.push(PortEvent::Closed(c));
        }
        out.push(Out::Wake(None));
    }

    /// The earliest wake any module, the store or the engine needs.
    /// The node's next wake, on its monotonic clock: the earliest of every wait (kept on it) and
    /// every time a stamped value is judged by (on the wall clock, as far ahead of the wall
    /// clock's reading now: a wall clock moved before it comes is followed at the next step).
    fn next_wake(&mut self) -> Option<Mono> {
        if self.leave.more() {
            return Some(self.mono);
        }
        let clock = self.engine.clock_next();
        let wall = [self.store.next_wake(), self.read.next_wake(), clock].into_iter().flatten().min();
        let (wall_now, mono) = (self.engine.wall(), self.engine.mono());
        let wall = wall.map(|t| mono.after(t.0.saturating_sub(wall_now.0)));
        [self.driver.sessions.next_wake(), self.driver.dials.next_wake(), self.streams.next_wake(), self.status.next_wake(), wall].into_iter().flatten().min()
    }

    /// Reads the clocks into the node's step (`now` and `mono` never go back).
    fn read_clocks(&mut self) {
        self.now = self.now.max(self.engine.wall());
        self.mono = self.mono.max(self.engine.mono());
        self.driver.sessions.set_now(self.now, self.mono);
    }

    /// Tests only: a copy of this node inside a world copy (`osis_base::copying`), its clock
    /// `clock`.
    #[doc(hidden)]
    pub fn test_copy(&self, clock: Arc<dyn osis_base::Clock>) -> Result<Node> {
        osis_base::copying::copying(|| {
            let store = self.store.test_copy(clock.clone())?;
            let mut streams = self.streams.clone();
            streams.set_store(store.clone());
            Ok(Node {
                engine: self.engine.test_copy(clock).local()?,
                store,
                rng: self.rng.test_copy(),
                cfg: self.cfg.clone(),
                now: self.now,
                mono: self.mono,
                rounds: self.rounds,
                driver: self.driver.clone(),
                opens: self.opens.clone(),
                read: self.read.clone(),
                streams,
                redeem: self.redeem.clone(),
                status: self.status.clone(),
                leave: self.leave.clone(),
                life: self.life.clone(),
                // a copy prints nothing: its trace is its world's
                #[cfg(debug_assertions)]
                trace: None,
            })
        })
    }
}

/// A connection came up or ended, or a dial failed: for a log (`tracing`), never read back and
/// never a notification (notes/notifications.md, Kinds).
fn log_conn(detail: &str) {
    tracing::info!(target: "osis::sync", "{detail}");
}

/// How a connection is named in the log: `d` dialed, `a` accepted, `c` the owner's client
/// connection, then its number.
fn conn_name(c: ConnId) -> String {
    let (tag, n) = if c.accepted() {
        ("a", c.0 & !ConnId::ACCEPTED)
    } else if c.0 & ConnId::CLIENT != 0 {
        ("c", c.0 & !ConnId::CLIENT)
    } else {
        ("d", c.0)
    };
    format!("connection {tag}{n}")
}
