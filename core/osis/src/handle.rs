//! The handle (notes/api.md Handle and lifecycle): `Osis` over one node's engine behind one lock;
//! every call drains the engine's events into the dispatcher queue before the lock is released,
//! so the queue is in commit order.

use crate::error::{Error, Result};
use crate::net::Runtime;
use crate::share::Address;
use crate::watch::{Dispatch, Dispatcher, Msg, lock};
use osis_base::{Clock, SystemClock, Tid};
use osis_crypto::{OsRng, SeededRng};
use osis_engine::{Engine, Event};
use osis_schema::Schema;
use osis_store::{MemoryBackend, MemoryRoot};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Default bound on what one read holds in memory: 64 MiB.
const DEFAULT_LIMIT: usize = 64 << 20;
/// Default inactivity before a text session commits.
const DEFAULT_IDLE_COMMIT: Duration = Duration::from_secs(2);

/// A store in memory; clones share it, so a test can close a node and open it again. Like a
/// store in a directory, it is one node's until that node is closed (`InUse`).
#[derive(Clone, Debug, Default)]
pub struct MemStore {
    pub(crate) backend: MemoryBackend,
    pub(crate) root: MemoryRoot,
    /// Sync's store (`osis_sync::Store`), which also holds the engine's ciphertext, its own key
    /// root beside it.
    pub(crate) blobs: MemoryBackend,
    pub(crate) blobs_root: MemoryRoot,
    /// Opens under a test seed, this store's and its backups' (`open_salt`).
    pub(crate) opens: Arc<std::sync::atomic::AtomicU64>,
}

impl MemStore {
    /// An empty store.
    pub fn new() -> MemStore {
        MemStore::default()
    }
}

/// Where a node's data lives.
#[derive(Clone, Debug)]
pub enum Store {
    /// In memory, gone with the last clone of the `MemStore`.
    Memory(MemStore),
    /// In this directory.
    Dir(std::path::PathBuf),
}

/// How a node with a store of its own runs (`Osis::create`, `open`, `pair`).
#[derive(Clone)]
pub struct Config {
    /// How this handle behaves, as a thin client's does.
    pub app: AppConfig,
    /// Where background sync runs (default `Runtime::None`: no network; `Invalid` with `dial`).
    pub runtime: Runtime,
    /// Nodes this node dials whenever it may share something with them: each a node listening
    /// at that address with that key. A dial candidate only: what syncs is decided by what both
    /// nodes hold, never by this list, and nothing of it is stored.
    pub dial: Vec<Address>,
    /// Finding other nodes on the local network, with a runtime (default on).
    pub lan: crate::Lan,
}

impl Default for Config {
    fn default() -> Config {
        Config { app: AppConfig::default(), runtime: Runtime::None, dial: Vec::new(), lan: crate::Lan::default() }
    }
}

impl Config {
    /// Whether a node made with this config reaches other nodes (it has a runtime): without,
    /// `dial` is `Invalid`.
    fn online(&self) -> bool {
        !matches!(self.runtime, Runtime::None) || self.app.internals.net.is_some()
    }

    /// `Invalid` for what would silently do nothing: nodes to dial with no runtime to reach them,
    /// LAN targets with nothing to announce (no runtime) or naming no place.
    pub(crate) fn check(&self) -> Result<()> {
        if !self.dial.is_empty() && !self.online() {
            return Err(Error::Invalid("Config.dial with Runtime::None: nothing would sync; set Config.runtime".into()));
        }
        if let crate::Lan::On { also_announce_to } = &self.lan {
            if let Some(a) = also_announce_to.iter().find(|a| a.ip().is_unspecified() || a.port() == 0) {
                return Err(Error::Invalid(format!("LAN announcement target {a}: needs an address and a port")));
            }
            if !also_announce_to.is_empty() && matches!(self.runtime, Runtime::None) {
                return Err(Error::Invalid("LAN announcement targets with no runtime: nothing would announce".into()));
            }
        }
        Ok(())
    }
}

/// How one `Osis` handle behaves, whether its data is here or at another node: all of a thin
/// client's config (`Osis::connect`, `connect_socket`), and `Config::app` of a node.
#[derive(Clone)]
pub struct AppConfig {
    /// The most a read holds, in bytes: of the value's canonical bytes, of what its links decode
    /// to, and of the aspect's state as held in memory (about 100 times its value for maps of small
    /// entries); past it the read fails `TooLarge` (read by stream or path).
    pub read_limit: usize,
    /// A text session commits after this much inactivity.
    pub idle_commit: Duration,
    /// Where watch callbacks run (default: a dispatcher thread).
    pub dispatch: Dispatcher,
    /// Test hooks.
    #[doc(hidden)]
    pub internals: crate::internals::Knobs,
}

impl Default for AppConfig {
    fn default() -> AppConfig {
        AppConfig { read_limit: DEFAULT_LIMIT, idle_commit: DEFAULT_IDLE_COMMIT, dispatch: Dispatcher::Thread, internals: Default::default() }
    }
}

/// The node's sync (which owns its engine) with the engine's event channel, the dispatcher
/// sequence number and the handle's bookkeeping, all under one lock.
pub(crate) struct Locked {
    pub node: osis_sync::Node,
    pub events: Receiver<Event>,
    pub seq: u64,
    /// What sync steps under this hold gave, for `Net::carry`.
    pub out: Vec<osis_sync::Out>,
    /// With no network: the node's wake (its monotonic clock), run at the next call due.
    pub wake: Option<osis_base::Mono>,
    /// Sync stepped under this hold.
    pub stepped: bool,
    /// This node's dialable secret (`rotate_peer_address` replaces it).
    pub secret: osis_transport::StaticSecret,
    /// The client port's sessions (`port`).
    pub port: crate::port::Port,
    /// The nodes this process is a client of (`Osis::connect`, `connect_node`), in the order
    /// connected.
    pub remotes: Vec<crate::port::client::Remote>,
    /// Sync units read and written at another node (`unit_source`), by its address.
    pub unit_sources: std::collections::BTreeMap<Tid, Address>,
    /// Of `unit_sources`, the sync units moving back (`unit_source`): they sync here while they
    /// catch up, still read at their node.
    pub moving_back: std::collections::BTreeSet<Tid>,
    /// When the armed timer writes the next notification edit due (`ReadOnly::locked`).
    pub notify_at: Option<osis_base::Mono>,
}

/// A clean close ends the session (`SESSION`); the store's own failure leaves it open.
impl Drop for Locked {
    fn drop(&mut self) {
        let e = self.engine();
        if !e.closed() {
            let _ = e.write_notifications(true);
            let _ = e.remove_app_record(SESSION);
        }
    }
}

impl Locked {
    pub fn engine(&mut self) -> &mut Engine {
        self.node.engine()
    }

    /// One sync step; its outputs go with the hold's.
    pub fn handle(&mut self, input: osis_sync::Input) {
        let o = self.node.handle(input);
        self.out.extend(o);
        self.stepped = true;
    }
}

pub(crate) struct Inner {
    pub eng: Mutex<Locked>,
    pub dispatch: Dispatch,
    pub node: Tid,
    pub limit: usize,
    pub idle_commit: Duration,
    /// `Knobs::text_save`.
    pub text_save: Option<Arc<dyn Fn() + Send + Sync>>,
    pub clock: Arc<dyn Clock>,
    pub schemas: Mutex<Vec<Arc<Schema>>>,
    /// Serializes undo and redo: candidate selection and commit.
    pub undo: Mutex<()>,
    /// A runtime is configured (`Config::runtime`): timers run (`Inner::after`).
    pub timers: bool,
    /// Where sync's outputs go.
    pub net: crate::net::Net,
    /// The store's directory (its client socket is named by it).
    pub store_dir: Option<std::path::PathBuf>,
    /// Futures waiting on sync (`wait_synced`, `redeem`): polled again after each step.
    pub waiters: Mutex<Vec<std::task::Waker>>,
    /// A thin client (`Osis::connect`, `connect_socket`): its node's answers to who it is. Its
    /// own engine is a scratch one no call reads.
    pub thin: std::sync::OnceLock<crate::port::client::Thin>,
    /// Some node is connected or some sync unit sourced elsewhere: only then is a source looked up
    /// (no cost on a local call).
    pub has_sources: std::sync::atomic::AtomicBool,
    /// User handles and whether the store closed (the last field: it drops after `eng`).
    pub life: LifeGuard,
}

impl Inner {
    /// Runs `f` once `d` has passed, on a thread of its own; `false` with no runtime configured
    /// (`Runtime::None`: nothing runs in the background).
    pub(crate) fn after(&self, d: Duration, f: Box<dyn FnOnce() + Send>) -> bool {
        self.timers
            && std::thread::Builder::new()
                .name("osis-timer".into())
                .spawn(move || {
                    std::thread::sleep(d);
                    f()
                })
                .is_ok()
    }
}

/// What `close` waits on: the count of user handles (clones, `WeakOsis::upgrade`, streams,
/// text sessions; not the dispatcher's or timers' short-lived ones), whether `Inner` is gone,
/// and whether the driver task still runs (`DriverAlive`).
#[derive(Default)]
pub(crate) struct Life {
    m: Mutex<(usize, bool, bool)>,
    cv: std::sync::Condvar,
}

impl Life {
    /// Changes the count of user handles, returning it.
    fn users(&self, d: isize) -> usize {
        let mut g = lock(&self.m);
        g.0 = g.0.saturating_add_signed(d);
        self.cv.notify_all();
        g.0
    }
}

/// Marks the store closed when `Inner` drops.
pub(crate) struct LifeGuard(pub(crate) Arc<Life>);

impl Drop for LifeGuard {
    fn drop(&mut self) {
        lock(&self.0.m).1 = true;
        self.0.cv.notify_all();
    }
}

/// Held by the driver task on a multi-thread runtime until it ends (on osis's own, until that
/// runtime is shut down after it, `net::OwnRuntime`): `close` returns only after, so nothing of
/// the node is left to poll the runtime, and the app may shut its own down next.
pub(crate) struct DriverAlive(Arc<Life>);

impl DriverAlive {
    pub(crate) fn new(life: &Arc<Life>) -> DriverAlive {
        lock(&life.m).2 = true;
        DriverAlive(life.clone())
    }
}

impl Drop for DriverAlive {
    fn drop(&mut self) {
        lock(&self.0.m).2 = false;
        self.0.cv.notify_all();
    }
}

/// What `Osis::close` found. Either way this handle is gone.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Close {
    /// The node is closed: its store can be opened again.
    Closed,
    /// `handles` other handles keep the node open.
    StillOpen {
        /// How many.
        handles: usize,
    },
}

/// A handle to a node, or for a thin client to a node elsewhere. Clones share it, and it closes
/// with the last one. Every read is on `ReadOnly`, which this derefs to.
#[derive(Clone)]
pub struct Osis(ReadOnly);

impl std::ops::Deref for Osis {
    type Target = ReadOnly;
    fn deref(&self) -> &ReadOnly {
        &self.0
    }
}

/// What a `ReadOnly` cannot do, checked at compile time; what it can:
/// ```
/// # use osis::internals::checks::N;
/// # let (db, t) = osis::internals::checks::node().unwrap();
/// # let set = osis::ReadSet::new(|_| {});
/// # let r = db.tracking(&set);
///
/// let _ = r.at(t, N).get().unwrap();
/// let _ = r.author();
/// ```
///
/// writes:
/// ```compile_fail,E0599
/// # use osis::internals::checks::N;
/// # let (db, t) = osis::internals::checks::node().unwrap();
/// # let set = osis::ReadSet::new(|_| {});
/// # let r = db.tracking(&set);
///
/// let _ = r.write();
/// ```
///
/// listeners:
/// ```compile_fail,E0599
/// # use osis::internals::checks::N;
/// # let (db, t) = osis::internals::checks::node().unwrap();
/// # let set = osis::ReadSet::new(|_| {});
/// # let r = db.tracking(&set);
///
/// let _ = r.at(t, N).on_change(|_, _| {});
/// ```
///
/// a listener at a path:
/// ```compile_fail,E0599
/// # use osis::internals::checks::N;
/// # let (db, t) = osis::internals::checks::node().unwrap();
/// # let set = osis::ReadSet::new(|_| {});
/// # let r = db.tracking(&set);
///
/// let _ = r.at(t, N).path(osis::p![]).on_change::<i64>(|_, _| {});
/// ```
///
/// text sessions:
/// ```compile_fail,E0599
/// # use osis::internals::checks::N;
/// # let (db, t) = osis::internals::checks::node().unwrap();
/// # let set = osis::ReadSet::new(|_| {});
/// # let r = db.tracking(&set);
///
/// let _ = r.at(t, N).path(osis::p![]).edit_text();
/// ```
///
/// the clock:
/// ```compile_fail,E0599
/// # use osis::internals::checks::N;
/// # let (db, t) = osis::internals::checks::node().unwrap();
/// # let set = osis::ReadSet::new(|_| {});
/// # let r = db.tracking(&set);
///
/// let _ = r.now();
/// ```
///
/// creating the profile:
/// ```compile_fail,E0599
/// # use osis::internals::checks::N;
/// # let (db, t) = osis::internals::checks::node().unwrap();
/// # let set = osis::ReadSet::new(|_| {});
/// # let r = db.tracking(&set);
///
/// let _ = r.profile();
/// ```
///
/// escalating to a full handle:
/// ```compile_fail,E0599
/// # use osis::internals::checks::N;
/// # let (db, t) = osis::internals::checks::node().unwrap();
/// # let set = osis::ReadSet::new(|_| {});
/// # let r = db.tracking(&set);
///
/// let _ = r.downgrade();
/// ```
///
/// tracking again:
/// ```compile_fail,E0599
/// # use osis::internals::checks::N;
/// # let (db, t) = osis::internals::checks::node().unwrap();
/// # let set = osis::ReadSet::new(|_| {});
/// # let r = db.tracking(&set);
///
/// let _ = r.tracking(&set);
/// ```
#[cfg(doctest)]
pub struct ReadOnlyChecks;

impl std::borrow::Borrow<ReadOnly> for Osis {
    fn borrow(&self) -> &ReadOnly {
        &self.0
    }
}

/// A handle that reads and does nothing else: writes, listeners and sessions do not compile on
/// it. An `&Osis` is one (`Deref`); `tracking` makes one whose reads keep their listeners.
pub struct ReadOnly {
    pub(crate) inner: Arc<Inner>,
    /// Counted in `Life` (an app's handle; internal short-lived ones are not).
    user: bool,
    /// The thing this handle acts as (`act_as`): `author()`, and every read and write held to that
    /// thing's roles. `None`: this node's own.
    pub(crate) acting: Option<Tid>,
    /// The set this handle's reads are tracked in (`tracking`).
    pub(crate) tracking: Option<Arc<crate::track::SetInner>>,
}

impl Clone for ReadOnly {
    /// Always a user handle (a callback may keep a clone of the `&Osis` it is passed).
    fn clone(&self) -> ReadOnly {
        let mut o = ReadOnly::user(self.inner.clone());
        o.acting = self.acting;
        o.tracking = self.tracking.clone();
        o
    }
}

impl Drop for ReadOnly {
    fn drop(&mut self) {
        if self.user {
            self.inner.life.0.users(-1);
        }
    }
}

impl std::fmt::Debug for ReadOnly {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ReadOnly({})", self.inner.node)
    }
}

impl std::fmt::Debug for Osis {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Osis({})", self.inner.node)
    }
}

/// A handle that does not keep the node open (`Osis::downgrade`).
#[derive(Clone, Debug)]
pub struct WeakOsis(pub(crate) std::sync::Weak<Inner>);

impl WeakOsis {
    /// The node, if still open.
    pub fn upgrade(&self) -> Option<Osis> {
        self.0.upgrade().map(Osis::user)
    }

    /// For osis's own short-lived use (an engine call, a timer): not counted as a user handle,
    /// so `close` waits for it to end.
    pub(crate) fn hold(&self) -> Option<Osis> {
        self.0.upgrade().map(|i| Osis::internal(i, None))
    }
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Inner({})", self.node)
    }
}

/// A store's backend and key root: the engine's (`<store>/db.redb`, `<store>/root`), or with
/// `blobs` its ciphertext store's (`blobs.redb`, `blobs.root`).
fn parts(store: &Store, blobs: bool) -> Result<(Box<dyn osis_store::Backend>, Box<dyn osis_store::RootStorage>)> {
    match store {
        Store::Memory(m) if blobs => Ok((Box::new(m.blobs.lease().map_err(|_| Error::InUse)?), Box::new(m.blobs_root.clone()))),
        Store::Memory(m) => Ok((Box::new(m.backend.lease().map_err(|_| Error::InUse)?), Box::new(m.root.clone()))),
        Store::Dir(p) => {
            let mut d = std::fs::DirBuilder::new();
            d.recursive(true);
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut d, 0o700);
            let bad = |e: &dyn std::fmt::Display| Error::Storage(format!("{}: {e}", p.display()));
            d.create(p).map_err(|e| bad(&e))?;
            let (db, root) = if blobs { ("blobs.redb", "blobs.root") } else { ("db.redb", "root") };
            let b = osis_store::RedbBackend::open(&p.join(db)).map_err(|e| match e {
                osis_store::BackendError::InUse => Error::InUse,
                e => bad(&e),
            })?;
            Ok((Box::new(b), Box::new(osis_store::FileRoot::new(p.join(root)))))
        }
    }
}

fn rng(cfg: &Config, salt: u64) -> Box<dyn osis_crypto::NodeRng> {
    match cfg.app.internals.seed {
        Some(s) => Box::new(SeededRng::from_u64(s.wrapping_add(salt))),
        None => Box::new(OsRng),
    }
}

/// The rng salt of an open under a test seed: differs per open of a store, or every open would
/// draw one session nonce and void its earlier commits (spec/crdt.md §2.1). Deterministic per
/// store, kept beside it. Without a seed the rng is the OS's, so nothing is counted.
fn open_salt(store: &Store, cfg: &Config) -> Result<u64> {
    if cfg.app.internals.seed.is_none() {
        return Ok(0);
    }
    let n = match store {
        Store::Memory(m) => m.opens.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        Store::Dir(p) => {
            let f = p.join("seeded-opens");
            let n = std::fs::read_to_string(&f).ok().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            std::fs::write(&f, n.wrapping_add(1).to_string()).map_err(|e| Error::Storage(format!("{}: {e}", f.display())))?;
            n
        }
    };
    Ok(n.wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15))
}

/// Sync's store, which holds the engine's ciphertext (`Store::cipher`).
fn sync_store(store: &Store, cfg: &Config, salt: u64) -> Result<osis_sync::Store> {
    let (b, r) = parts(store, true)?;
    osis_sync::Store::open(b, r, rng(cfg, salt ^ 1)).map_err(sync_err)
}

pub(crate) fn sync_err(e: osis_sync::Error) -> Error {
    match e {
        osis_sync::Error::Engine(e) => e.into(),
        e => Error::Storage(e.to_string()),
    }
}

fn clock(cfg: &Config) -> Arc<dyn Clock> {
    cfg.app.internals.clock.clone().unwrap_or_else(|| Arc::new(SystemClock))
}

fn engine_cfg() -> osis_engine::Config {
    osis_engine::Config::default()
}

/// A new store's engine, from the first commit on (it sees every event), and sync's store.
pub(crate) struct Fresh {
    pub engine: Engine,
    pub clock: Arc<dyn Clock>,
    pub sync: osis_sync::Store,
}

/// A new store's engine.
pub(crate) fn fresh_engine(store: &Store, cfg: &Config) -> Result<Fresh> {
    let (b, r) = parts(store, false)?;
    let clock = clock(cfg);
    let sync = sync_store(store, cfg, 0)?;
    let mut engine = Engine::create(b, r, sync.cipher(), engine_cfg(), clock.clone(), rng(cfg, 0))?;
    // the node thing keeps its notifications (spec/sync-set.md §1): an app may change it
    let node = engine.tid();
    let keep = osis_schema::History::Keep { until: None, after: Some(NOTIFICATION_KEEP_MS) };
    let mut m = osis_engine::Mutation::new();
    m.set(node, &osis_schema::core_types::RETENTION, &osis_schema::core_types::RetentionSetting::of(osis_schema::core_types::NOTIFICATION.name(), keep))?;
    engine.write(m)?;
    Ok(Fresh { engine, clock, sync })
}

/// The app record holding this node's dialable secret.
const NODE_KEY: &str = "sync/node-key";
/// The app record present while a session is open: written at open, removed by a clean close
/// (notes/notifications.md, Failed store).
const SESSION: &str = "session";
/// How long the node thing keeps a notification, written at first start (`fresh_engine`): long
/// enough to read what happened while no app ran. At 0 none is kept (notifications off), at
/// infinity they grow with the node's life.
const NOTIFICATION_KEEP_MS: u64 = 30 * 24 * 3_600_000;

/// This node's dialable secret, made on first use.
fn node_secret(e: &mut Engine, cfg: &Config, salt: u64) -> Result<osis_transport::StaticSecret> {
    if let Some(b) = e.app_record(NODE_KEY)? {
        let b: [u8; 32] = b.as_slice().try_into().map_err(|_| Error::Storage("node key record".into()))?;
        return Ok(osis_transport::StaticSecret::from_bytes(b));
    }
    new_node_secret(e, &mut *rng(cfg, salt ^ 3))
}

/// A new dialable secret from `rng`, in place of any old one (first use, `rotate_peer_address`).
pub(crate) fn new_node_secret(e: &mut Engine, rng: &mut dyn osis_crypto::RngCore) -> Result<osis_transport::StaticSecret> {
    let mut b = [0u8; 32];
    rng.fill_bytes(&mut b);
    e.set_app_record(NODE_KEY, &b)?;
    Ok(osis_transport::StaticSecret::from_bytes(b))
}

/// Sync's config from the handle's.
pub(crate) fn sync_config(cfg: &Config, key: [u8; 32]) -> osis_sync::SyncConfig {
    osis_sync::SyncConfig { key: Some(osis_sync::NodeKey(key)), dial: cfg.dial.iter().map(|a| a.0.clone()).collect(), ..Default::default() }
}

impl Osis {
    /// Creates a node: a new store, with the node's own thing (`node()`), which it writes as.
    pub fn create(store: Store, cfg: Config) -> Result<Osis> {
        cfg.check()?;
        let Fresh { engine, clock, sync } = fresh_engine(&store, &cfg)?;
        Osis::start(engine, sync, clock, store, &cfg, 0)
    }

    /// Opens an existing store.
    pub fn open(store: Store, cfg: Config) -> Result<Osis> {
        cfg.check()?;
        let (b, r) = parts(&store, false)?;
        let clock = clock(&cfg);
        let salt = open_salt(&store, &cfg)?;
        let sync = sync_store(&store, &cfg, salt)?;
        let e = Engine::open(b, r, sync.cipher(), engine_cfg(), clock.clone(), rng(&cfg, salt))?;
        Osis::start(e, sync, clock, store, &cfg, salt)
    }

    pub(crate) fn start(mut engine: Engine, sync: osis_sync::Store, clock: Arc<dyn Clock>, store: Store, cfg: &Config, salt: u64) -> Result<Osis> {
        // store files open to group or others: tightened where possible (best effort), else
        // reported
        if let Store::Dir(p) = &store {
            for f in [p.clone(), p.join("db.redb"), p.join("root"), p.join("blobs.redb"), p.join("blobs.root")] {
                if let Some(why) = osis_store::restrict_to_owner(&f) {
                    engine.notify(osis_engine::Note::store(osis_schema::core_types::StoreReport::Readable, why));
                }
            }
        }
        // a session left open: the last one ended without closing
        if engine.app_record(SESSION)?.is_some() {
            engine.notify(osis_engine::Note::store(osis_schema::core_types::StoreReport::Unclosed, ""));
        }
        engine.set_app_record(SESSION, &[])?;
        let node = engine.tid();
        let events = engine.subscribe();
        let secret = node_secret(&mut engine, cfg, salt)?;
        let key = secret.public_key();
        #[cfg_attr(not(debug_assertions), allow(unused_mut))]
        let mut sync = osis_sync::Node::open(engine, sync, sync_config(cfg, key), rng(cfg, salt ^ 2));
        #[cfg(debug_assertions)]
        if let Some((only, sink)) = cfg.app.internals.trace.clone() {
            sync.trace(only, Box::new(move |l| sink(l)));
        }
        let dispatch = Dispatch::new(&cfg.app.dispatch);
        let (mut net, driver) = crate::net::Net::new(&cfg.runtime, cfg.app.internals.net.as_ref())?;
        if let crate::net::Net::Manual { net: m, index } = &mut net {
            *index = m.join();
        }
        let locked = Locked { node: sync, events, seq: 0, out: Vec::new(), wake: None, stepped: false, secret, port: Default::default(), remotes: Vec::new(), unit_sources: Default::default(), moving_back: Default::default(), notify_at: None };
        let store_dir = match &store {
            Store::Dir(p) => Some(p.clone()),
            Store::Memory(_) => None,
        };
        let inner = Arc::new(Inner {
            eng: Mutex::new(locked),
            dispatch,
            node,
            limit: cfg.app.read_limit,
            idle_commit: cfg.app.idle_commit,
            text_save: cfg.app.internals.text_save.clone(),
            clock: clock.clone(),
            schemas: Mutex::new(Vec::new()),
            undo: Mutex::new(()),
            timers: !matches!(cfg.runtime, Runtime::None),
            net,
            store_dir,
            waiters: Mutex::new(Vec::new()),
            thin: std::sync::OnceLock::new(),
            has_sources: std::sync::atomic::AtomicBool::new(false),
            life: LifeGuard(Arc::default()),
        });
        inner.dispatch.start(Arc::downgrade(&inner))?;
        let db = Osis::user(inner);
        db.load_sources()?;
        db.go_online(cfg, driver)?;
        // the first step settles every module (and dials what the config names)
        db.locked(|l| l.handle(osis_sync::Input::Wrote));
        Ok(db)
    }

    pub(crate) fn user(inner: Arc<Inner>) -> Osis {
        Osis(ReadOnly::user(inner))
    }

    /// A handle for osis's own short-lived use (the dispatcher running a callback, as its
    /// subscriber's `acting`), not counted.
    pub(crate) fn internal(inner: Arc<Inner>, acting: Option<Tid>) -> Osis {
        Osis(ReadOnly { inner, user: false, acting, tracking: None })
    }

    /// A handle acting as `thing`, a thing this node administers (notes/client-port.md §3): `author()`
    /// is that thing, a read shows what it may read and nothing else (what it may not reads as a
    /// thing this node does not know), a write or revert needs its roles, not this node's. Calls
    /// on the tid-addressed read and write paths only: the sharing, sync and process-wide calls do
    /// not honour it yet (issues/act-as-several.md), so it stays inside the crate.
    pub(crate) fn act_as(&self, thing: Tid) -> Osis {
        Osis::internal(self.inner.clone(), Some(thing))
    }

    /// A handle that does not keep the node open (for the rare callback that must capture
    /// one; callbacks are passed `&Osis`).
    pub fn downgrade(&self) -> WeakOsis {
        WeakOsis(Arc::downgrade(&self.inner))
    }

    /// Closes this handle. With no other handle left (clones, upgraded `WeakOsis`, value streams,
    /// text sessions), returns once the node is closed (every commit is already
    /// durable), so the store can be opened again at once; a callback still running ends first.
    /// While other handles keep it open, this one is closed and it returns
    /// `Close::StillOpen` at once. From a callback (the dispatcher, which holds the node while it
    /// runs) it fails `Invalid` at once: drop the handle instead. Never call it while holding
    /// something a running callback may wait for (a lock, a channel it awaits): close waits for
    /// that callback.
    pub fn close(self) -> Result<Close> {
        if self.inner.dispatch.shared.on_dispatcher() {
            return Err(Error::Invalid("close() from a callback would wait on itself; drop the handle".into()));
        }
        let life = self.inner.life.0.clone();
        drop(self);
        // what still holds it besides user handles (a callback, an engine call, a timer) ends,
        // then the driver task (in place on a multi-thread runtime: the holder may need that
        // worker's tasks)
        let (users, closed, _) = crate::net::blocking(|| *life.cv.wait_while(lock(&life.m), |(users, closed, driver)| *users == 0 && !(*closed && !*driver)).unwrap_or_else(|e| e.into_inner()));
        if !closed {
            return Ok(Close::StillOpen { handles: users });
        }
        Ok(Close::Closed)
    }

}

impl ReadOnly {
    fn user(inner: Arc<Inner>) -> ReadOnly {
        inner.life.0.users(1);
        ReadOnly { inner, user: true, acting: None, tracking: None }
    }

    /// This node's own thing, the node thing: what it signs as and holds roles as, and what holds
    /// what this node keeps (`Write::hold(node(), t)`: this node alone syncs and keeps `t` so) and
    /// names the thing it keeps its settings on (`core::SETTINGS`, read by `settings_thing`). No
    /// other node reads it unless granted a role on it, as on any thing. Its writes beside others in a
    /// `Write` are a commit of their own in the same transaction, so a thing it holds can be made
    /// in one write with its strong. A thin client: its node's.
    pub fn node(&self) -> Tid {
        self.inner.thin.get().map_or(self.inner.node, |t| t.node)
    }

    /// The thing this handle writes as: the author of its writes (`Stamp::author`) and the holder
    /// whose roles they use. On a node, its node thing (`node()`); on a client with its own
    /// thing, that thing.
    pub fn author(&self) -> Tid {
        self.acting.unwrap_or_else(|| self.inner.thin.get().map_or(self.inner.node, |t| t.author))
    }

    /// The thing this node keeps its settings on (its entry in that thing's `core::CAPS`, keyed
    /// by `node()`), if it names one: `core::SETTINGS` on `node()`, written where the node
    /// comes to act for such a thing, as an account library does when it makes or pairs into an
    /// account; none while `node()` holds no grant of write or admin on it (removed from an account, say). On a
    /// thin client, its node's: `Network` when it cannot be reached.
    pub fn settings_thing(&self) -> Result<Option<Tid>> {
        if !self.has_store() {
            let at = self.locked(|l| l.remotes.first().map(|r| r.addr.clone())).ok_or_else(|| Error::Network("not connected".into()))?;
            let (_, _, settings): (Tid, Tid, Option<Tid>) = self.forward(&at, crate::port::method::WHOAMI, ())?;
            return Ok(settings);
        }
        Ok(self.engine(|e| e.settings_thing())?)
    }

    /// Runs `f` on the engine under the node lock, then queues its events for the
    /// dispatcher (`internals::Internals::engine` outside the crate).
    pub(crate) fn engine<R>(&self, f: impl FnOnce(&mut Engine) -> R) -> R {
        self.locked(|l| f(l.engine()))
    }

    /// Runs `f` under the node lock. A write in it steps sync (`Input::Wrote`); what sync steps
    /// give is carried out (`Net::carry`), the engine's events go to the dispatcher, and once
    /// the lock is released the futures waiting on sync are polled again.
    pub(crate) fn locked<R>(&self, f: impl FnOnce(&mut Locked) -> R) -> R {
        let mut g = lock(&self.inner.eng);
        // lines noted on this thread outside any node's hold are no node's
        #[cfg(debug_assertions)]
        if g.node.traces() {
            for l in osis_base::trace::take() {
                eprintln!("world {l}");
            }
        }
        let holder = &self.inner.dispatch.shared.holder;
        *lock(holder) = Some(std::thread::current().id());
        g.stepped = false;
        // a writer step: what it follows (`Dispatch::moved`) is judged at now
        let now = g.engine().wall();
        g.engine().set_now(now);
        // with no network nothing else ticks the node: a wake due runs now
        if g.wake.is_some_and(|at| at <= self.inner.clock.mono()) {
            g.wake = None;
            g.handle(osis_sync::Input::Tick);
        }
        // an expiry's commit is a write sync hears of, as any other
        let before = g.engine().committed();
        expire_due(g.engine());
        let stepped = g.stepped;
        let r = f(&mut g);
        // what the call noted outside a step is this node's
        #[cfg(debug_assertions)]
        g.node.trace_noted();
        // what the call noted, after its own work (notes/notifications.md, Writing)
        if let Some(at) = g.engine().write_notifications(false) {
            self.arm_notifications(&mut g, at);
        }
        if g.stepped == stepped && g.engine().committed() != before {
            g.handle(osis_sync::Input::Wrote);
        }
        // read before `carry` takes the node's wake: it holds the next `until` they read
        let moved = self.inner.dispatch.moved(g.engine());
        self.inner.net.carry(&mut g);
        let stepped = g.stepped;
        self.drain(&mut g, moved);
        if stepped && self.inner.dispatch.status_listened() {
            g.seq += 1;
            self.inner.dispatch.send(g.seq, Msg::Status);
        }
        *lock(holder) = None;
        drop(g);
        self.inner.dispatch.wake();
        if stepped {
            // taken first: a waker may poll its future in place (the port's rows that wait),
            // which registers again
            let woken = std::mem::take(&mut *lock(&self.inner.waiters));
            for w in woken {
                w.wake();
            }
        }
        r
    }

    /// Arms a timer to write the notification edit due at `at` (none without a runtime: the next
    /// call writes it), unless one is armed for no later.
    fn arm_notifications(&self, l: &mut Locked, at: osis_base::Mono) {
        if l.notify_at.is_some_and(|a| a <= at) {
            return;
        }
        let w = WeakOsis(Arc::downgrade(&self.inner));
        let d = Duration::from_millis(at.0.saturating_sub(self.inner.clock.mono().0));
        let armed = self.inner.after(d, Box::new(move || {
            if let Some(db) = w.hold() {
                db.locked(|l| l.notify_at = None);
            }
        }));
        if armed {
            l.notify_at = Some(at);
        }
    }

    /// One sync step on `input` from the node's links (`main`: a connection over the unix
    /// transport coming up, a main session's, spec/sync-transport.md §6), then the client
    /// port's requests served in order, off the lock. Only the one loop feeding the node's
    /// inputs calls it, so no API call ever runs a client's request, and requests are served one
    /// at a time. A request from a step another call made waits for the next step here.
    pub(crate) fn step(&self, input: osis_sync::Input, main: bool) {
        let port = self.locked(|l| {
            if let (true, osis_sync::Input::Up { conn, .. }) = (main, &input) {
                l.port.main(*conn);
            }
            l.handle(input);
            l.node.port()
        });
        crate::port::serve(&self.inner, port);
    }

    /// Queues the engine's events for the dispatcher, then what `moved` names that none of them
    /// told (`Dispatch::moved`): a roster event for each watched roster that reads otherwise, and
    /// a call to each followed tracked read that does (no event reaches those).
    fn drain(&self, l: &mut Locked, (mut rosters, ids): (Vec<Tid>, Vec<u64>)) {
        while let Ok(e) = l.events.try_recv() {
            if let Event::Roster { thing } | Event::Created { thing } = &e {
                rosters.retain(|t| t != thing);
            }
            l.seq += 1;
            self.inner.dispatch.send(l.seq, Msg::Event(e));
        }
        for thing in rosters {
            l.seq += 1;
            self.inner.dispatch.send(l.seq, Msg::Event(Event::Roster { thing }));
        }
        // a tracked read the role graph decides hears only its own answer moving
        for id in ids {
            l.seq += 1;
            self.inner.dispatch.send(l.seq, Msg::Deliver(id, crate::watch::Delivery::Due));
        }
    }
}

/// Acts on what the clock turned (`Engine::tick`: expiries among it, spec/history.md §9), so
/// nothing past its expiry is seen. A failure goes to the log (a store failure closes the node);
/// what was due stays due.
fn expire_due(e: &mut Engine) {
    if e.timers_due()
        && let Err(x) = e.tick()
    {
        tracing::warn!("tick: {x}");
    }
}

impl Osis {
    /// Returns once every callback for commits made so far has run: with
    /// `Dispatcher::Thread` it waits for the dispatcher thread (tests and scripts wait this
    /// way without sleeping); with `Dispatcher::Pump` it runs them on this thread, which is
    /// how the app pumps (after its wake callback). Returns at once inside a callback.
    // Never inside an `Internals::engine` closure: a callback may need the lock it holds (deadlock).
    pub fn settle(&self) {
        if self.inner.dispatch.shared.on_dispatcher() {
            return;
        }
        // the nodes this process watches at: their Notifies for commits so far come first
        let remotes: Vec<Address> = if self.inner.has_sources.load(std::sync::atomic::Ordering::Acquire) { self.remote_addrs() } else { Vec::new() };
        for a in remotes {
            let _: Result<()> = self.forward(&a, crate::port::method::SETTLE, ());
        }
        self.settle_here();
    }

    /// `settle` for this process's own callbacks alone (the port never waits on another node).
    pub(crate) fn settle_here(&self) {
        self.inner.dispatch.settle(Arc::downgrade(&self.inner));
    }

    /// Registers a `*.osis` schema source in this process (it reaches no node this process is a
    /// client of): `aspect_key` then types its aspects, and undo and large values follow the
    /// schema. `name` appears in its errors (name:line:col). Generated keys carry their schema and
    /// need no registration. The newest registration of an aspect types `aspect_key` for this
    /// session; the store keeps the highest revision.
    /// A schema of an app declares no core aspect.
    pub fn register_schema(&self, name: &str, source: &str) -> Result<()> {
        let s = osis_schema::parse(name, source).map_err(|e| Error::Invalid(e.to_string()))?;
        if s.declares_core() {
            return Err(Error::Invalid("an app schema declares no core AK".into()));
        }
        let s = Arc::new(s);
        self.engine(|e| e.register_schema(s.clone()))?;
        let mut v = lock(&self.inner.schemas);
        v.retain(|x| x.aspects.keys().any(|k| !s.aspects.contains_key(k)));
        v.push(s);
        Ok(())
    }

}

impl ReadOnly {
    /// The key named `ak`: typed by the registered schema that declares it, else untyped.
    pub fn aspect_key(&self, ak: &str) -> Result<crate::DynamicAspectKey> {
        let ak = osis_base::Ak::new(ak).map_err(|_| Error::Invalid(format!("bad AK {ak:?}")))?;
        let core = crate::keys::core_schema();
        let schema = if core.aspects.contains_key(ak.as_str()) {
            Some(core)
        } else {
            lock(&self.inner.schemas).iter().rev().find(|s| s.aspects.contains_key(ak.as_str())).cloned()
        };
        Ok(crate::DynamicAspectKey { ak, schema })
    }
}
