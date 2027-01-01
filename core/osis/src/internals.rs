//! Engine access for the CLI's `inspect`, the simulator and test harnesses: not app API, so the
//! whole module is hidden from the docs and `Osis`'s own documentation stays app-only.

use crate::Osis;
use osis_engine::Engine;

pub use crate::commits::COMMIT_PAGE;
pub use osis_sync::types::FOLLOW_LINK_MS;
pub use osis_sync::driver::dials::REDIAL_MS;
pub use osis_base::{Clock, CommitId as RawCommitId, CreationRecord, ManualClock, Ts};
pub use osis_base::costs;
pub use osis_engine as engine;
pub use osis_base as base;
pub use osis_crypto as crypto;
pub use osis_crdt as crdt;
pub use osis_sync::trace as sync_trace;
pub use osis_schema as schema;
pub use osis_schema::core_types;
pub use osis_store::{Fault, Faults};
pub use crate::manual_net::{Hold, ManualNet, Sent};

/// Runs `f` on `db`'s engine: a harness reading what the engine holds (a commit's header).
pub fn with_engine<R>(db: &Osis, f: impl FnOnce(&mut Engine) -> R) -> R {
    db.engine(f)
}

/// The entries node `db`'s sync store holds under unit `s`, each with its wrap: a probe of what a
/// node holds, for a test trying secrets against it (notes/test-harnesses.md).
pub fn held_entries(db: &Osis, s: &osis_engine::sync::Unit) -> crate::Result<Vec<(osis_base::BlobId, osis_engine::sync::Wrap)>> {
    let es = db.locked(|l| l.node.store().entries(s)).map_err(crate::handle::sync_err)?;
    Ok(es.into_iter().map(|e| (e.blob, e.wrap)).collect())
}

/// How node `db` stands on each unit it holds or shares (`Node::status`), its sync status
/// whole: a probe of a wait that does not end (notes/test-harnesses.md).
pub fn unit_status(db: &Osis) -> std::collections::BTreeMap<osis_engine::sync::Unit, osis_sync::status::SyncStatus> {
    db.locked(|l| l.node.status())
}

/// `store` records every row and blob it is given from now on, for `forensic`.
pub fn record_history(store: &MemStore) {
    store.backend.record_history();
}

/// Tests only: `store` inside a world copy (`osis_base::copying`; notes/test-harnesses.md, Copied
/// worlds): the copy of every backend and root the copied node on it holds.
#[doc(hidden)]
pub fn test_copy_store(store: &MemStore) -> MemStore {
    let opens = osis_base::copying::remap(&store.opens, |o| std::sync::atomic::AtomicU64::new(o.load(std::sync::atomic::Ordering::SeqCst)));
    MemStore { backend: store.backend.test_copy(), root: store.root.test_copy(), opens }
}

/// Tests only: an exact copy of node `db` on `net`, a copy of its network
/// (`ManualNet::test_copy`), at its place there, on `clock`, inside a world copy
/// (`osis_base::copying`; notes/test-harnesses.md, Copied worlds): it goes on as `db` would.
/// Its sync node and engine are copies (`osis_sync::Node::test_copy`); not copied: subscriptions
/// and commit listeners (as the engine's), which the copy's owner makes again. A node with a
/// store on disk, a runtime, a client or a client port in use is refused. Never in a product: the
/// copy is the same node twice.
#[doc(hidden)]
pub fn test_copy_node(db: &Osis, net: &ManualNet, clock: std::sync::Arc<dyn Clock>) -> crate::Result<Osis> {
    use crate::handle::{Inner, Locked};
    use std::sync::{Arc, Mutex};
    let inner = &db.inner;
    let crate::net::Wire::Manual { index, urls, .. } = &inner.net else { return Err(crate::Error::Invalid("copy: a node on a test network only".into())) };
    if inner.thin.get().is_some() {
        return Err(crate::Error::Invalid("copy: no client".into()));
    }
    // a runtime's armed timers are threads holding the original
    if inner.timers {
        return Err(crate::Error::Invalid("copy: a node with no runtime only".into()));
    }
    let mut locked = {
        let l = crate::watch::lock(&inner.eng);
        if !l.port.unused() || !l.out.is_empty() {
            return Err(crate::Error::Invalid("copy: a node with no client port or output pending".into()));
        }
        let mut node = l.node.test_copy(clock.clone()).map_err(crate::handle::sync_err)?;
        let events = node.engine().subscribe();
        let secret = osis_transport::StaticSecret::from_bytes(*l.secret.as_bytes());
        Locked { node, events, seq: l.seq, out: Vec::new(), wake: l.wake, stepped: l.stepped, woken: l.woken, secret, port: Default::default(), remote: None, notify_at: l.notify_at, syncs: Default::default(), erased: l.erased }
    };
    let copy = Arc::new(Inner {
        shown: Mutex::new(crate::handle::publish(&mut locked)),
        found: Mutex::new(Vec::new()),
        again: Default::default(),
        eng: Mutex::new(locked),
        dispatch: inner.dispatch.fresh(),
        root: inner.root,
        actor: inner.actor,
        limit: inner.limit,
        _kept: None,
        statuses: Mutex::default(),
        readings: Default::default(),
        tick: Mutex::new(None),
        clock,
        timers: false,
        net: crate::net::Wire::Manual { net: net.clone(), index: *index, urls: Mutex::new(crate::watch::lock(urls).clone()) },
        waiters: Mutex::new(Vec::new()),
        thin: std::sync::OnceLock::new(),
        life: Arc::default(),
    });
    copy.dispatch.start(Arc::downgrade(&copy))?;
    let copy = Osis::of(copy, None);
    net.bind(*index, copy.downgrade());
    Ok(copy)
}

/// What an attacker holding the device of `db`, opened over `store`, recovers: every row and blob
/// `store` was given since `record_history`, opened with what the device yields now
/// (`Engine::forensic`; notes/test-security.md, Forensic attack).
pub fn forensic(db: &Osis, store: &MemStore) -> crate::Result<Vec<osis_store::Recovered>> {
    Ok(db.engine(|e| e.forensic(&store.backend))?)
}

/// `db` met actor `who`, whom `from` shows: `who` has a role on a thing of `db`'s, as one who joined by a link of `db`'s has,
/// so `db` keeps its keys and may grant to it (spec/permissions.md §2.4). Nothing where `db` keeps them already.
pub fn meet(db: &Osis, from: &Osis, who: crate::ActorId) -> crate::Result<()> {
    if db.engine(|e| e.syncs_keys(&who)) {
        return Ok(());
    }
    let (root, key) = (db.node_root(), untyped("t:met.0"));
    let met = match db.at(root, key.clone()).get()? {
        Some(osis_base::Value::Weak(t)) => t,
        _ => {
            let mut w = db.write();
            let t = w.create(db.actor(), None)?;
            w.at(root, crate::core::HOLDS).add(&crate::Strong(t))?;
            w.at(root, key).set(&osis_base::Value::Weak(t))?;
            w.commit()?;
            t
        }
    };
    introduced(from, who, db, || db.set_role(met, who, Some(crate::Grant { role: crate::Role::Sync, may_grant: false, history: true }), Default::default()))?
}

/// The key of value aspect `ak`, by no schema.
pub fn untyped(ak: &str) -> crate::Aspect<crate::Value> {
    crate::Aspect::read(crate::Ak::new(ak).unwrap_or(crate::Ak::MIN), None)
}

/// The key of signal `ak`, by no schema.
pub fn untyped_signal(ak: &str) -> crate::Signal<crate::Value> {
    crate::Signal::read(crate::Ak::new(ak).unwrap_or(crate::Ak::MIN), None)
}

/// Tests: a client of `db` made, its thing held by `kept_on`: the actor it is, and what it proves it by.
pub fn client(db: &Osis, kept_on: crate::Tid, until: Option<crate::Time>) -> crate::Result<(crate::ActorId, crate::Secret)> {
    let admin = if kept_on == db.node_root() { db.actor() } else { db.engine(|e| e.writes_as(&kept_on)).ok_or(crate::Error::Permission { thing: kept_on, needs: crate::Role::Admin })? };
    let mut w = db.write();
    let thing = w.create(admin, None)?;
    w.at(kept_on, crate::core::HOLDS).add(&crate::Strong(thing))?;
    w.commit()?;
    let (actor, secret) = (db.make_actor(thing)?, crate::Secret::random());
    let entry = crate::core::Client { secret_hash: secret.hash(), until, thing: crate::Weak(thing) };
    let mut w = db.write();
    w.at(db.node_root(), crate::core::CLIENTS).path(crate::p![actor]).set(&entry)?;
    w.commit()?;
    Ok((actor, secret))
}

/// Every commit and record `from` holds, taken in at `to` inside one pass of its own (`Engine::open_pass`,
/// spec/history.md §12 Judged at the end of the pass): what nothing at `to` needs of it goes as
/// it returns.
pub fn deliver(from: &Osis, to: &Osis) -> osis_engine::Result<Vec<osis_engine::Result<osis_engine::Ingested>>> {
    let ids = from.engine(|e| e.commit_ids());
    let mut pks = Vec::new();
    for id in &ids {
        pks.extend(from.engine(|e| e.package(id))?);
    }
    let records = from.engine(|e| e.actor_records().iter().filter_map(|r| e.record(r).transpose()).collect::<osis_engine::Result<Vec<_>>>())?;
    let p = to.engine(|e| e.open_pass());
    // a succession is judged by those before it, in no order here
    while to.engine(|e| e.learn_records(records.clone()))? > 0 {}
    let out = pks.into_iter().map(|pk| to.engine(|e| e.ingest(&pk.bytes, pk.blobs))).collect();
    to.engine(|e| e.close_pass(p))?;
    Ok(out)
}

/// `f` while `to` knows actor `t` as `from` holds it: what a node knows of whom it grants
/// comes by a thing both hold, for which a harness granting strangers stands in. What nothing at
/// `to` needs of it after `f` goes.
pub fn introduced<R>(from: &Osis, t: crate::ActorId, to: &Osis, f: impl FnOnce() -> R) -> osis_engine::Result<R> {
    let shown = from.engine(|e| e.key_unit_shown(&t))?;
    let p = to.engine(|e| e.open_pass());
    let r = to.engine(|e| e.take_shown(&shown)).map(|_| f());
    to.engine(|e| e.close_pass(p))?;
    r
}

/// What a watch's last reading read (its addresses, e.g. `value {tid} {ak} Path([])`, `aspects {tid}`)
/// and how often: a harness finds a read made twice by one node.
pub fn read_counts(w: &crate::Watch) -> Vec<(String, u32)> {
    w.counts()
}

/// Whether the time `t` has come: a read that turns on an end the node itself does nothing at.
pub fn reached(r: &crate::Reads, t: osis_base::Time) -> crate::Result<bool> {
    r.read_answer(|| format!("reached {}", t.0), crate::watch::digest, move |r| Ok(r.v.reached(t)))
}

/// The readings of `db`'s watches that hold a view of it now.
pub fn views_held(db: &Osis) -> usize {
    db.inner.readings.held()
}

/// What a commit's id holds, as a test asks.
pub trait CommitRaw {
    /// The engine's id of the commit it names.
    fn raw(&self) -> RawCommitId;
}

impl CommitRaw for crate::CommitId {
    fn raw(&self) -> RawCommitId {
        self.0
    }
}

/// The handle a `Write` writes through, for test helpers building on one.
pub trait WriteDb {
    fn db(&self) -> &Osis;
}

impl WriteDb for crate::Write<'_> {
    fn db(&self) -> &Osis {
        crate::Write::db(self)
    }
}

/// The exact order value behind a public time.
pub trait Exact {
    fn ts(&self) -> Ts;
}

impl Exact for crate::Commit {
    fn ts(&self) -> Ts {
        self.place.0.ts
    }
}

impl Exact for crate::Place {
    fn ts(&self) -> Ts {
        self.0.ts
    }
}

/// The length of a stream's value.
pub fn stream_len(s: &crate::Stream) -> u64 {
    s.len
}

/// A stream's chunks fetched so far, and the most bytes of chunk and tree path it held at once.
pub fn stream_work(s: &crate::Stream) -> (u64, usize) {
    s.work()
}

/// A store in memory whose every durable write (rows and key root) fails as `faults` plans.
pub fn faulty_store(faults: Faults) -> MemStore {
    use osis_store::{MemoryBackend as B, MemoryRoot as R};
    MemStore { backend: B::with_faults(faults.clone()), root: R::with_faults(faults), ..Default::default() }
}

/// The power goes off under `store`, no node open on it: writes whose sync failed are lost
/// (`Fault::Unsynced`).
pub fn power_cut(store: &MemStore) {
    store.backend.power_cut();
    store.root.power_cut();
}

/// What tests measure of a `MemStore`.
pub trait MemStoreMeasures {
    /// Rows in the store now.
    fn rows(&self) -> usize;
    /// The bytes held in rows, and in blobs with their number.
    fn held_split(&self) -> (u64, u64, u64);
}

impl MemStoreMeasures for MemStore {
    fn rows(&self) -> usize {
        self.backend.dump().len()
    }
    fn held_split(&self) -> (u64, u64, u64) {
        self.backend.held_split()
    }
}

/// Where a node's trace lines go (`Knobs::trace`).
#[cfg(debug_assertions)]
pub type TraceSink = std::sync::Arc<dyn Fn(&str) + Send + Sync>;

/// What tests set on an `Opening`.
#[derive(Clone, Default)]
pub struct Knobs {
    /// Wall clock in place of the system's.
    pub clock: Option<std::sync::Arc<dyn osis_base::Clock>>,
    /// Seed for a deterministic rng in place of OS randomness.
    pub seed: Option<u64>,
    /// Watches are called by whichever thread calls `settle`, and by no other: what they cost is counted there.
    pub pump: bool,
    /// Called by the driver task after each step it makes, once it let the node go; the driver
    /// keeps it until it ends.
    pub driver_step: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    /// Kept by the node for its life and no longer.
    pub kept: Option<std::sync::Arc<dyn std::any::Any + Send + Sync>>,
    /// A test network in place of the transports: the node joins it and nothing else.
    pub net: Option<ManualNet>,
    /// A thin client's scratch node (`thin::scratch`): it dials its node's socket.
    pub(crate) thin: bool,
    /// The node neither listens for other nodes nor finds them on the local network: it syncs
    /// only with those it dials (`Net::dial`): a thin client's scratch node, and a test that
    /// serves its socket on a real runtime without opening a network port.
    pub no_listen: bool,
    /// Debug builds: the node's own trace from its start (`osis_sync::Node::trace`; the daemon's
    /// `OSIS_NODE_TRACE`): its filter and where each line goes.
    #[cfg(debug_assertions)]
    pub trace: Option<(sync_trace::Only, TraceSink)>,
}

/// The hooks on `Osis` (`use osis::internals::Internals;`).
pub trait Internals {
    /// Runs `f` on the engine under the node lock, then queues its events for the
    /// dispatcher.
    fn engine<R>(&self, f: impl FnOnce(&mut Engine) -> R) -> R;
    /// Live dispatcher registrations: this process's watches.
    fn watches(&self) -> usize;
    /// A handle acting as `actor`, as the client port serves a thin client's session.
    fn acting_as(&self, actor: osis_base::ActorId) -> Osis;
    /// Every address the driver listens at now, direct sync's dialable listener included
    /// (empty without a network).
    fn listening(&self) -> Vec<crate::Address>;
    /// Listens at `urls` in place of `Net::listen`'s, any transport's: the addresses.
    fn listen(&self, urls: &[&str]) -> crate::Result<Vec<crate::Address>>;
    /// The node's own actor, also through a client of it.
    fn node_actor(&self) -> osis_base::ActorId;
}

/// A node's address taken apart.
pub trait AddressParts {
    fn url(&self) -> &str;
    fn key(&self) -> [u8; 32];
}

impl AddressParts for crate::Address {
    fn url(&self) -> &str {
        &self.at.url
    }
    fn key(&self) -> [u8; 32] {
        self.at.key
    }
}

impl Internals for Osis {
    fn engine<R>(&self, f: impl FnOnce(&mut Engine) -> R) -> R {
        crate::handle::Reads::engine(self, f)
    }
    fn watches(&self) -> usize {
        self.inner.dispatch.registrations()
    }
    fn acting_as(&self, actor: osis_base::ActorId) -> Osis {
        self.act_as(actor)
    }
    fn listening(&self) -> Vec<crate::Address> {
        let key = self.locked(|l| l.secret.public_key());
        self.named(self.inner.net.listening(None, key))
    }
    fn listen(&self, urls: &[&str]) -> crate::Result<Vec<crate::Address>> {
        self.listen_at(urls.iter().map(|u| u.to_string()).collect())?;
        self.addresses()
    }
    fn node_actor(&self) -> osis_base::ActorId {
        self.inner.thin.get().map_or(self.inner.actor, |t| t.node)
    }
}

/// Where a node's data is.
#[derive(Clone, Debug)]
pub enum Place {
    Memory(MemStore),
    Dir(std::path::PathBuf),
}

/// All that a node is opened with (`Osis::create`, `open`, `in_memory`), and what tests set beside.
#[derive(Clone)]
pub struct Opening {
    pub place: Place,
    pub net: Option<crate::Net>,
    /// The most a read holds (`handle::READ_LIMIT`).
    pub read_limit: usize,
    pub knobs: Knobs,
}

impl Opening {
    pub fn new(place: Place, net: Option<crate::Net>) -> Opening {
        Opening { place, net, read_limit: crate::handle::READ_LIMIT, knobs: Knobs::default() }
    }

    pub fn memory() -> Opening {
        Opening::new(Place::Memory(MemStore::new()), None)
    }

    pub fn dir(path: impl Into<std::path::PathBuf>) -> Opening {
        Opening::new(Place::Dir(path.into()), None)
    }

    /// Where it is to listen, checked.
    pub(crate) fn urls(&self) -> crate::Result<Vec<String>> {
        self.net.iter().flat_map(|n| &n.listen).map(|u| crate::share::url(u)).collect()
    }
}

/// On the network, dialing `dial`: nowhere announced, as no harness does that on the machine's real network.
pub fn dialing(dial: Vec<crate::Address>) -> crate::Net {
    crate::Net { listen: Vec::new(), dial, lan: false }
}

pub fn create(o: Opening) -> crate::Result<Osis> {
    Osis::made(o)
}

pub fn open(o: Opening) -> crate::Result<Osis> {
    Osis::opened(o)
}

/// `Osis::connect`, its scratch node with `knobs`.
pub async fn connect(login: &crate::Login, knobs: Knobs) -> crate::Result<Osis> {
    Osis::connected(login, knobs).await
}

/// The client port's answers to `msgs` sent on connection `conn` (`main`: over the unix
/// transport), as the node gives them, with no transport between.
pub fn port_answers(db: &Osis, conn: u64, main: bool, msgs: Vec<osis_proto::Msg>) -> Vec<osis_proto::Msg> {
    crate::port::answer_all(db, osis_sync::ConnId(conn), main, msgs)
}

/// The client port's sessions and nonce sessions (per identity and session id) `db` holds.
pub fn port_held(db: &Osis) -> (usize, usize) {
    db.locked(|l| l.port.held())
}

/// The rows that wait (`redeem`) the port holds for clients.
pub fn port_waits(db: &Osis) -> usize {
    db.locked(|l| l.port.waits())
}

pub use crate::port::method as port_method;
pub use osis_proto as proto;
pub use osis_crypto::Secret32;
pub use osis_blob as blob;

/// What the compile-time checks of key kinds and of `Reads` (doc tests) share: a signal
/// `PING` and a value aspect `N`.
pub mod checks {
    static S: crate::generated::StaticSchema = crate::generated::StaticSchema::new("t.osis", "revision 1;\nsignal t:ping~0: int;\naspect t:n.0: int;\n");
    pub const PING: crate::Signal<i64> = crate::Signal::new("t:ping~0", &S);
    pub const N: crate::Aspect<i64> = crate::Aspect::new("t:n.0", &S);

    /// A node in memory and a thing it holds.
    pub fn node() -> crate::Result<(crate::Osis, crate::Tid)> {
        let db = crate::Osis::in_memory(None)?;
        let mut w = db.write();
        let t = w.create(db.actor(), None)?;
        w.at(db.node_root(), crate::core::HOLDS).add(&crate::Strong(t))?;
        w.commit()?;
        Ok((db, t))
    }
}

/// What the crate's documentation calls its reader's own schema.
pub mod note {
    use crate::{Aspect, Signal, Weak};
    use std::collections::BTreeMap;
    static S: crate::generated::StaticSchema = crate::generated::StaticSchema::new("note.osis", "revision 1;
aspect note:title.0: string;
aspect note:text.0: text;
aspect note:labels.0: map<string, string>;
aspect note:about.0: weak;
aspect note:photo.0: blob;
ephemeral aspect note:typing+.0: bool;
signal note:said~0: string;
ephemeral signal note:ring+~0: string;
");
    pub const TITLE: Aspect<String> = Aspect::new("note:title.0", &S);
    pub const TEXT: Aspect<String> = Aspect::new("note:text.0", &S);
    pub const LABELS: Aspect<BTreeMap<String, String>> = Aspect::new("note:labels.0", &S);
    pub const ABOUT: Aspect<Weak> = Aspect::new("note:about.0", &S);
    pub const PHOTO: Aspect<Vec<u8>> = Aspect::new("note:photo.0", &S);
    pub const TYPING: Aspect<bool> = Aspect::new("note:typing+.0", &S);
    pub const SAID: Signal<String> = Signal::new("note:said~0", &S);
    pub const RING: Signal<String> = Signal::new("note:ring+~0", &S);
}

/// The client socket's directory and path rules (`socket_url`).
pub use crate::handle::MemStore;
pub use crate::thin::{socket_dir, socket_path_under, socket_url};
pub use osis_transport::unix::{MAX_PATH as SOCKET_MAX_PATH, own_uid};

/// What the crate's documentation calls its shopping list's schema, as generated from it.
#[allow(missing_docs)]
pub mod shop {
    use crate::generated as osis_schema;
    static S: osis_schema::StaticSchema = osis_schema::StaticSchema::new("shop.osis", "revision 1;
type item = struct { text 0: string, done 1: bool, picture 2: option<blob> };
aspect shop:items.0: list<item>;
");
    osis_schema::codec_struct! {
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct Item {
            0 text: String,
            1 done: bool,
            2 picture: Option<Vec<u8>>,
        }
    }
    osis_schema::named_type!(Item, "item", S);
    pub const ITEMS: osis_schema::Aspect<Vec<Item>> = osis_schema::Aspect::new("shop:items.0", &S);
}
