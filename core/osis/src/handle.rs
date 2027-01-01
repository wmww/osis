//! The handle (notes/api.md Handle and lifecycle): `Osis` over one node's engine behind one lock;
//! every call drains what the engine tells into the dispatcher's queue before the lock is released,
//! so the queue is in commit order.

use crate::error::{Error, Result};
use crate::net::Runtime;
use crate::share::Address;
use crate::syncing::{Asked, Statuses, Syncs};
use crate::watch::{Dispatch, Msg, Read, Reading, Readings, lock};
use osis_base::{ActorId, Clock, SystemClock, Tid};
use osis_crypto::{OsRng, SeededRng};
use osis_engine::{Engine, Event};
use osis_schema::{Schema, core_types as ct};
use osis_store::{MemoryBackend, MemoryRoot};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Default bound on what one read holds in memory: 64 MiB.
const DEFAULT_LIMIT: usize = 64 << 20;

/// A store in memory; clones share it, so a test can close a node and open it again. Like a
/// store in a directory, it is one node's until that node is closed (`InUse`).
#[derive(Clone, Debug, Default)]
pub struct MemStore {
    pub(crate) backend: MemoryBackend,
    pub(crate) root: MemoryRoot,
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
#[derive(Clone, Default)]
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

impl Config {
    /// `Invalid` for what would silently do nothing: nodes to dial with no runtime to reach them.
    fn check(&self) -> Result<()> {
        let offline = matches!(self.runtime, Runtime::None);
        if !self.dial.is_empty() && offline && self.app.internals.net.is_none() {
            return Err(Error::Invalid("Config.dial with Runtime::None: nothing would sync; set Config.runtime".into()));
        }
        Ok(())
    }
}

/// How one `Osis` handle behaves, whether its data is here or at another node: all of a thin
/// client's config (`Osis::connect`), and `Config::app` of a node.
#[derive(Clone)]
pub struct AppConfig {
    /// The most a read holds, in bytes: of the value's canonical bytes, of what its links decode
    /// to, and of the aspect's state as held in memory (about 100 times its value for maps of small
    /// entries); past it the read fails `TooLarge` (read by stream or path).
    pub read_limit: usize,
    /// Test hooks.
    #[doc(hidden)]
    pub internals: crate::internals::Knobs,
}

impl Default for AppConfig {
    fn default() -> AppConfig {
        AppConfig { read_limit: DEFAULT_LIMIT, internals: Default::default() }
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
    /// The next end on the clock as the node's wake last given knows it (`Out::Wake`).
    pub woken: Option<osis_base::Time>,
    /// This node's dialable secret (`rotate_peer_address` replaces it).
    pub secret: osis_transport::StaticSecret,
    /// The client port's sessions (`port`).
    pub port: crate::port::Port,
    /// The node this thin client is of (`Osis::connect`).
    pub remote: Option<crate::port::client::Remote>,
    /// When the armed timer writes the next notification edit due (`Reads::locked`).
    pub notify_at: Option<osis_base::Mono>,
    /// How what some watch reads it of syncs (`Inner::statuses`), as of the last step.
    pub syncs: Syncs,
    /// What the store had erased by then (`Engine::erased`).
    pub erased: u64,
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
        self.woken = self.engine().clock_next();
    }
}

/// The node as one reading sees it: an engine view at a time, and how what is watched syncs.
#[derive(Clone)]
pub(crate) struct Seen {
    pub v: osis_engine::View,
    pub statuses: Statuses,
}

/// What reads read (`Reads::shown`): the node as its last writer step left it, and when its writer next acts on the
/// clock alone (an expiry).
pub(crate) struct Shown {
    view: osis_engine::View,
    statuses: Statuses,
    due: Option<osis_base::Time>,
    /// The stamp of the process as it was published (`memo::latest`): no later one, nothing changed since.
    stamp: u64,
}

pub(crate) struct Inner {
    pub eng: Mutex<Locked>,
    /// What reads read, replaced at the end of each writer step; held for a copy alone. `Closed` once the node closed.
    pub shown: Mutex<Result<Arc<Shown>>>,
    /// What reads found for the writer (`Reads::tell_found`).
    pub found: Mutex<Vec<crate::read::Found>>,
    /// The writer is to step once more (`Reads::step_again`).
    pub again: std::sync::atomic::AtomicBool,
    pub dispatch: Dispatch,
    /// The node root, and the node's actor.
    pub root: Tid,
    pub actor: ActorId,
    pub limit: usize,
    /// `Knobs::kept`.
    pub _kept: Option<Arc<dyn std::any::Any + Send + Sync>>,
    /// Whose sync status is kept up to date.
    pub statuses: Mutex<Asked>,
    /// The watches' readings running.
    pub readings: Readings,
    /// With no network: when the node wakes, kept by the dispatcher.
    pub tick: Mutex<Option<osis_base::Mono>>,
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
    /// Futures waiting on sync (`redeem`): polled again after each step.
    pub waiters: Mutex<Vec<std::task::Waker>>,
    /// A thin client (`Osis::connect`): its node's answers to who it is. Its
    /// own engine is a scratch one no call reads.
    pub thin: std::sync::OnceLock<crate::port::client::Thin>,
    /// User handles and whether the store closed (the last field: it drops after `eng`).
    pub life: LifeGuard,
}

impl Inner {
    /// How long until the dispatcher is to wake the node: where no network's loop does, and for what failed to read.
    pub(crate) fn tick_in(&self) -> Option<Duration> {
        let at = [*lock(&self.tick), self.dispatch.retry()].into_iter().flatten().min()?;
        Some(Duration::from_millis(at.0.saturating_sub(self.clock.mono().0)))
    }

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
/// watches; not the dispatcher's or timers' short-lived ones), whether `Inner` is gone,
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
/// with the last one. Every read is on `Reads`, which this derefs to.
#[derive(Clone)]
pub struct Osis(Reads);

impl std::ops::Deref for Osis {
    type Target = Reads;
    fn deref(&self) -> &Reads {
        &self.0
    }
}

/// What a `Reads` cannot do, checked at compile time; what it can:
/// ```
/// # use osis::internals::checks::N;
/// # let (db, t) = osis::internals::checks::node().unwrap();
/// let _ = db.watch(move |w| {
///     w.read(|r| r.at(t, N).get()).unwrap();
/// });
/// ```
///
/// writes:
/// ```compile_fail,E0599
/// # use osis::internals::checks::N;
/// # let (db, t) = osis::internals::checks::node().unwrap();
/// let _ = db.watch(move |w| {
///     w.read(|r| r.write().commit());
/// });
/// ```
#[cfg(doctest)]
pub struct ReadsChecks;

impl std::borrow::Borrow<Reads> for Osis {
    fn borrow(&self) -> &Reads {
        &self.0
    }
}

/// A handle that reads and does nothing else. An `&Osis` is one (`Deref`), and a watch's `read` gives one, which is of no use
/// once that `read` ended.
pub struct Reads {
    pub(crate) inner: Arc<Inner>,
    /// Counted in `Life` (an app's handle; internal short-lived ones are not).
    user: bool,
    /// The actor this handle acts as (`act_as`): `author()`, and every read and write held to its
    /// roles. `None`: this node's own.
    pub(crate) acting: Option<ActorId>,
    /// The watch's reading this reads for (`Watch::read`).
    pub(crate) reading: Option<Arc<Reading>>,
}

impl Clone for Reads {
    /// Always a user handle (a callback may keep a clone of the `&Osis` it is passed).
    fn clone(&self) -> Reads {
        let mut o = Reads::user(self.inner.clone());
        o.acting = self.acting;
        o.reading = self.reading.clone();
        o
    }
}

impl Drop for Reads {
    fn drop(&mut self) {
        if self.user {
            self.inner.life.0.users(-1);
        }
    }
}

impl std::fmt::Debug for Reads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Reads({})", self.inner.root)
    }
}

impl std::fmt::Debug for Osis {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Osis({})", self.inner.root)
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
        write!(f, "Inner({})", self.root)
    }
}

/// What a store's directory is told as where it holds no whole store: which file, what is wrong
/// with it, and what helps. Nothing is ever repaired or replaced for it.
fn told(dir: &std::path::Path, e: osis_store::Error) -> Error {
    use osis_store::{BackendError as B, Error as S};
    let (db, root) = (dir.join("db.redb"), dir.join("root"));
    let (db, root) = (db.display(), root.display());
    const LEFT: &str = "Nothing was changed.";
    const BACK: &str = "If you have a copy of the folder, put both files back from that one copy.";
    Error::Storage(match e {
        S::Exists => format!("{} holds a store already: open it, or make one elsewhere. {LEFT}", dir.display()),
        S::RootGone => format!("{root} is missing or damaged. It is the only key to {db}, which holds a store's data and cannot be read without it. {LEFT} {BACK}"),
        S::RowsGone => format!("{db} is missing or empty. The store's data was in it; {root} is only its key. {LEFT} {BACK}"),
        S::Apart => format!("{db} and {root} are from different times, so the one does not open the other: one of them was replaced alone. {LEFT} {BACK}"),
        S::Backend(B::Damaged(m)) => format!("{db} is damaged ({m}). Nothing was repaired. {BACK}"),
        S::Corrupt(m) => format!("{db} or {root} is damaged, or another version of osis made it ({m}). Nothing was repaired. {BACK}"),
        e => return Error::from(osis_engine::Error::from(e)),
    })
}

/// `e` of making or opening `store`'s file, told by its files where it has any (`told`).
fn told_of(store: &Store, e: osis_store::Error) -> Error {
    match store {
        Store::Dir(p) => told(p, e),
        Store::Memory(_) => osis_engine::Error::from(e).into(),
    }
}

/// Why `store`'s node is not open.
fn unopened(store: &Store, why: &str) -> Error {
    Error::Storage(match store {
        Store::Dir(p) => format!("{} could not be opened: {why}. The disk failed, the file is damaged, or another version of osis made it. Nothing was repaired.", p.join("db.redb").display()),
        Store::Memory(_) => why.into(),
    })
}

/// A store's backend and key root (`<store>/db.redb`, `<store>/root`), for `create` (`make`) or
/// `open`. The files that show no store can be made, or opened, here are left untouched, and
/// opening makes none.
fn disk(store: &Store, make: bool) -> Result<(Box<dyn osis_store::Backend>, Box<dyn osis_store::RootStorage>)> {
    match store {
        Store::Memory(m) => Ok((Box::new(m.backend.lease().map_err(|_| Error::InUse)?), Box::new(m.root.clone()))),
        Store::Dir(p) => {
            use osis_store::RootStorage;
            let root = osis_store::FileRoot::new(p.join("root"));
            let keyed = root.load().map_err(|e| told(p, osis_store::Error::Root(e)))?.is_some();
            // an empty file is none: redb would make a database of it
            let rows = std::fs::metadata(p.join("db.redb")).is_ok_and(|m| m.len() > 0);
            match (keyed, rows) {
                (true, false) => return Err(told(p, osis_store::Error::RowsGone)),
                (true, true) if make => return Err(told(p, osis_store::Error::Exists)),
                (false, false) if !make => return Err(Error::NoStore),
                _ => {}
            }
            let bad = |e: &dyn std::fmt::Display| Error::Storage(format!("{}: {e}", p.display()));
            if make {
                let mut d = std::fs::DirBuilder::new();
                d.recursive(true);
                #[cfg(unix)]
                std::os::unix::fs::DirBuilderExt::mode(&mut d, 0o700);
                // the folder's own too where it is there: an earlier making may have been cut short
                let made = p.ancestors().take_while(|a| !a.as_os_str().is_empty() && !a.exists()).count().max(1);
                d.create(p).map_err(|e| bad(&e))?;
                p.ancestors().take(made).try_for_each(osis_store::sync_parent).map_err(|e| bad(&e))?;
            }
            let b = osis_store::RedbBackend::open(&p.join("db.redb")).map_err(|e| match e {
                e @ osis_store::BackendError::Io(_) => bad(&e),
                e => told(p, e.into()),
            })?;
            Ok((Box::new(b), Box::new(root)))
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

pub(crate) fn sync_err(e: osis_sync::Error) -> Error {
    match e {
        osis_sync::Error::Engine(e) => e.into(),
        e => Error::Storage(e.to_string()),
    }
}

fn clock(cfg: &Config) -> Arc<dyn Clock> {
    cfg.app.internals.clock.clone().unwrap_or_else(|| Arc::new(SystemClock))
}

/// The app record holding this node's dialable secret.
const NODE_KEY: &str = "sync/node-key";
/// The app record present while a session is open: written at open, removed by a clean close
/// (notes/notifications.md, Failed store).
const SESSION: &str = "session";
/// How long the node root keeps a notification, written at first start (`Osis::create`): long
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
pub(crate) fn new_node_secret(e: &mut Engine, rng: &mut dyn osis_crypto::Rng) -> Result<osis_transport::StaticSecret> {
    let mut b = [0u8; 32];
    rng.fill_bytes(&mut b);
    e.set_app_record(NODE_KEY, &b)?;
    Ok(osis_transport::StaticSecret::from_bytes(b))
}

impl Osis {
    /// Creates a node: a new store, with its actor (`node_actor()`) and its node root (`node_root()`). Fails
    /// `Storage` where the directory holds a store or a part of one, which it leaves as it is. One
    /// cut short by a crash left nothing, and is run again.
    pub fn create(store: Store, cfg: Config) -> Result<Osis> {
        cfg.check()?;
        let (b, r) = disk(&store, true)?;
        let clock = clock(&cfg);
        let [part, sync] = osis_store::Store::create_parts(b, r, Default::default(), &mut *rng(&cfg, 4)).map_err(|e| told_of(&store, e))?;
        let sync = osis_sync::Store::open(sync, rng(&cfg, 1)).map_err(sync_err)?;
        let mut engine = Engine::create(part, sync.cipher(), clock.clone(), rng(&cfg, 0))?;
        // the node root keeps its notifications (spec/sync-set.md §1): an app may change it
        let keep = osis_schema::History::AfterReplaced(NOTIFICATION_KEEP_MS);
        let mut m = osis_engine::Mutation::new();
        m.set(engine.root(), &ct::RETENTION, &ct::RetentionSetting::of(ct::NOTIFICATION.name(), keep))?;
        engine.write(m)?;
        Osis::start(engine, sync, clock, store, &cfg, 0)
    }

    /// Opens an existing store. `NoStore` where `create` never finished one. `Storage` says which of
    /// its files is missing or damaged; nothing is repaired or made.
    pub fn open(store: Store, cfg: Config) -> Result<Osis> {
        cfg.check()?;
        let (b, r) = disk(&store, false)?;
        let clock = clock(&cfg);
        let salt = open_salt(&store, &cfg)?;
        let opened = || {
            let [part, sync] = osis_store::Store::open_parts(b, r, Default::default()).map_err(|e| told_of(&store, e))?;
            let sync = osis_sync::Store::open(sync, rng(&cfg, salt ^ 1)).map_err(sync_err)?;
            let e = Engine::open(part, sync.cipher(), clock.clone(), rng(&cfg, salt))?;
            Osis::start(e, sync, clock, store.clone(), &cfg, salt)
        };
        // (a store that failed fails what comes after as closed)
        opened().map_err(|e| if e == Error::Closed { unopened(&store, "its storage failed") } else { e })
    }

    fn start(mut engine: Engine, sync: osis_sync::Store, clock: Arc<dyn Clock>, store: Store, cfg: &Config, salt: u64) -> Result<Osis> {
        // store files open to others than their owner: tightened where possible (best effort), else
        // reported
        if let Store::Dir(p) = &store {
            for f in [p.clone(), p.join("db.redb"), p.join("root")] {
                if let Some(why) = osis_store::restrict_to_owner(&f) {
                    engine.notify(osis_engine::Note::store(ct::StoreReport::Readable, why));
                }
            }
        }
        // a session left open: the last one ended without closing
        if engine.app_record(SESSION)?.is_some() {
            engine.notify(osis_engine::Note::store(ct::StoreReport::Unclosed, ""));
        }
        engine.set_app_record(SESSION, &[])?;
        let (root, actor) = (engine.root(), engine.node_actor());
        let events = engine.subscribe();
        let secret = node_secret(&mut engine, cfg, salt)?;
        let config = osis_sync::SyncConfig { key: Some(osis_sync::NodeKey(secret.public_key())), dial: cfg.dial.iter().map(|a| (a.name, a.at.clone())).collect(), ..Default::default() };
        #[cfg_attr(not(debug_assertions), allow(unused_mut))]
        let mut sync = osis_sync::Node::open(engine, sync, config, rng(cfg, salt ^ 2));
        #[cfg(debug_assertions)]
        if let Some((only, sink)) = cfg.app.internals.trace.clone() {
            sync.trace(only, Box::new(move |l| sink(l)));
        }
        let dispatch = Dispatch::new(cfg.app.internals.pump);
        let (mut net, driver) = crate::net::Net::new(&cfg.runtime, cfg.app.internals.net.as_ref())?;
        if let crate::net::Net::Manual { net: m, index } = &mut net {
            *index = m.join();
        }
        let mut locked = Locked { node: sync, events, seq: 0, out: Vec::new(), wake: None, stepped: false, woken: None, secret, port: Default::default(), remote: None, notify_at: None, syncs: Syncs::default(), erased: 0 };
        let store_dir = match &store {
            Store::Dir(p) => Some(p.clone()),
            Store::Memory(_) => None,
        };
        let inner = Arc::new(Inner {
            shown: Mutex::new(publish(&mut locked)),
            found: Mutex::new(Vec::new()),
            again: Default::default(),
            eng: Mutex::new(locked),
            dispatch,
            root,
            actor,
            limit: cfg.app.read_limit,
            _kept: cfg.app.internals.kept.clone(),
            statuses: Mutex::default(),
            readings: Readings::default(),
            tick: Mutex::new(None),
            clock: clock.clone(),
            schemas: Mutex::new(Vec::new()),
            undo: Mutex::new(()),
            timers: !matches!(cfg.runtime, Runtime::None),
            net,
            store_dir,
            waiters: Mutex::new(Vec::new()),
            thin: std::sync::OnceLock::new(),
            life: LifeGuard(Arc::default()),
        });
        inner.dispatch.start(Arc::downgrade(&inner))?;
        let db = Osis::user(inner);
        db.go_online(cfg, driver)?;
        // the first step settles every module (and dials what the config names)
        let failed = db.locked(|l| {
            l.handle(osis_sync::Input::Wrote);
            let e = l.engine();
            e.closed().then(|| e.fault().unwrap_or("its storage failed").to_string())
        });
        let Some(why) = failed else { return Ok(db) };
        drop(db.close());
        Err(unopened(&store, &why))
    }

    pub(crate) fn user(inner: Arc<Inner>) -> Osis {
        Osis(Reads::user(inner))
    }

    /// A handle for osis's own short-lived use, not counted.
    pub(crate) fn internal(inner: Arc<Inner>, acting: Option<ActorId>) -> Osis {
        Osis(Reads { inner, user: false, acting, reading: None })
    }

    /// A handle acting as `actor`, whose keys this node holds (notes/client-port.md §3): `author()`
    /// is that one, a read shows what it may read and nothing else (what it may not reads as a
    /// thing this node does not know), a write or revert needs its roles, not this node's. Calls
    /// on the tid-addressed read and write paths only: the sharing, sync and process-wide calls do
    /// not honour it yet (issues/act-as-several.md), so it stays inside the crate.
    pub(crate) fn act_as(&self, actor: ActorId) -> Osis {
        Osis::internal(self.inner.clone(), Some(actor))
    }

    /// A handle that does not keep the node open.
    pub fn downgrade(&self) -> WeakOsis {
        WeakOsis(Arc::downgrade(&self.inner))
    }

    /// Closes this handle. With no other handle left (clones, watches, upgraded `WeakOsis`, value streams),
    /// returns once the node is closed (every commit is already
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
        // then the driver task (in place on a multi-thread runtime: the task holding the lock may need that
        // worker's tasks)
        let (users, closed, _) = crate::net::blocking(|| *life.cv.wait_while(lock(&life.m), |(users, closed, driver)| *users == 0 && !(*closed && !*driver)).unwrap_or_else(|e| e.into_inner()));
        if !closed {
            return Ok(Close::StillOpen { handles: users });
        }
        Ok(Close::Closed)
    }
}

impl Reads {
    fn user(inner: Arc<Inner>) -> Reads {
        inner.life.0.users(1);
        Reads { inner, user: true, acting: None, reading: None }
    }

    /// The node root, this node's own thing: it holds what this node alone keeps and syncs (`core::HOLDS`), and
    /// names the thing it keeps its settings on (`core::SETTINGS`, read by `settings_thing`). No
    /// other node reads it unless granted a role on it, as on any thing. Its writes beside others in a
    /// `Write` are a commit of their own in the same transaction, so a thing it holds can be made
    /// in one write with its strong. A thin client: its node's.
    pub fn node_root(&self) -> Tid {
        self.inner.thin.get().map_or(self.inner.root, |t| t.root)
    }

    /// The node's actor: whom to grant what this node alone is to have. A thin client: its node's.
    pub fn node_actor(&self) -> ActorId {
        self.inner.thin.get().map_or(self.inner.actor, |t| t.actor)
    }

    /// Who this handle is: `node_actor()`, or on a client with an actor of its own, that one. What it
    /// writes is written as this one, or as an actor this one may write as (`Write::act_as`).
    pub fn author(&self) -> ActorId {
        self.acting.unwrap_or_else(|| self.inner.thin.get().map_or(self.inner.actor, |t| t.author))
    }

    /// The thing this node keeps its settings on (its entry in that thing's `core::CAPS`, keyed
    /// by `node_actor()`), if it names one: `core::SETTINGS` on `node_root()`, written where the node
    /// comes to act for such a thing, as an account library does when it makes or pairs into an
    /// account; none while the node may not write it (revoked from an account, say). On a
    /// thin client, its node's: `Network` when it cannot be reached.
    pub fn settings_thing(&self) -> Result<Option<Tid>> {
        if !self.has_store() {
            let (_, _, _, settings): (ActorId, ActorId, Tid, Option<Tid>) = self.forward(crate::port::method::WHOAMI, ())?;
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
        self.holding(lock(&self.inner.eng), f)
    }

    /// `locked`, the lock taken.
    fn holding<R>(&self, mut g: std::sync::MutexGuard<'_, Locked>, f: impl FnOnce(&mut Locked) -> R) -> R {
        // no app code runs under this lock, so what panicked is osis or its storage, a step or a call cut
        // part way: what is staged and in memory is unknown, and only an open derives it again
        if self.inner.eng.is_poisoned() {
            g.engine().close(&"a step was cut short");
        }
        // lines noted on this thread outside any node's hold are no node's
        #[cfg(debug_assertions)]
        if g.node.traces() {
            for l in osis_base::trace::take() {
                eprintln!("world {l}");
            }
        }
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
        for x in std::mem::take(&mut *lock(&self.inner.found)) {
            match x {
                crate::read::Found::Note(n) => g.engine().notify(n),
                crate::read::Found::Missed(t, ak, c) => g.engine().missed_blob(t, ak, c),
            }
        }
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
        if g.stepped {
            let Locked { node, syncs, .. } = &mut *g;
            syncs.follow(node, &self.inner.statuses);
        }
        let closed = g.engine().closed();
        // what reads read from here on, before anybody is told: who hears of it reads what it did
        {
            // in one: who takes what moved takes the view it moved by (`Reads::moved_of`)
            let mut follows = self.inner.dispatch.follows();
            self.publish(&mut g);
            self.inner.dispatch.moved(&mut follows, closed, self.inner.clock.mono());
        }
        // no older view is held on to past an erasure
        let erased = g.engine().erased();
        if std::mem::replace(&mut g.erased, erased) != erased {
            self.inner.readings.give_up();
        }
        self.drain(&mut g);
        // an end that only what listens turns on wakes the node too
        let next = g.engine().clock_next();
        if next != g.woken {
            g.woken = next;
            let w = g.node.wake_out();
            g.out.push(w);
        }
        self.inner.net.carry(&mut g);
        let stepped = g.stepped;
        self.keep_tick(&g);
        drop(g);
        // what a read asked for while this held the lock
        if self.inner.again.swap(false, std::sync::atomic::Ordering::AcqRel) {
            self.locked(STEP);
        }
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

    /// Has the dispatcher wake the node, where no network's loop does.
    fn keep_tick(&self, l: &Locked) {
        if matches!(self.inner.net, crate::net::Net::Off) {
            let was = std::mem::replace(&mut *lock(&self.inner.tick), l.wake);
            if l.wake.is_some_and(|at| was.is_none_or(|w| at < w)) {
                self.inner.dispatch.send(0, Msg::Tick);
            }
        }
    }

    /// What the node is now is what reads read from here on.
    fn publish(&self, l: &mut Locked) {
        let due = l.engine().clock_next();
        let same = |s: &Shown| s.stamp == osis_base::memo::latest() && s.due == due && !s.view.failed();
        if l.engine().closed() || !lock(&self.inner.shown).as_ref().is_ok_and(|s| same(s)) {
            let now = publish(l);
            // the old one goes past the lock: with it go the pages it kept
            let old = std::mem::replace(&mut *lock(&self.inner.shown), now);
            drop(old);
        }
    }

    /// The node as this handle reads it: inside a watch's reading as that began. Else as it is now. A writer step running is
    /// not waited for: what it does shows once it ends. Only where an end came that the writer has not acted on (an
    /// expiry) does the read wait until it has: nothing is read past its end.
    /// After a failed read, or a publish that failed, the writer publishes anew, as there is nothing else to read.
    pub(crate) fn shown(&self) -> Result<Seen> {
        if let Some(r) = &self.reading {
            return r.seen(self);
        }
        if let Some(s) = self.latest()? {
            return Ok(s);
        }
        self.locked(STEP);
        self.published()
    }

    /// The node as last published, now; none where an end came that the writer has not acted on, or storage failed it: a
    /// view reads nothing more after a failed read.
    fn latest(&self) -> Result<Option<Seen>> {
        let s = match lock(&self.inner.shown).clone() {
            Ok(s) => s,
            Err(e @ Error::Closed) => return Err(e),
            Err(_) => return Ok(None),
        };
        let v = s.view.now();
        Ok((s.due.is_none_or(|t| t > v.time()) && !v.failed()).then(|| Seen { v, statuses: s.statuses.clone() }))
    }

    /// The node as last published, at the writer's time then: an end that came since is not acted on.
    fn published(&self) -> Result<Seen> {
        let s = lock(&self.inner.shown).clone()?;
        Ok(Seen { v: s.view.published(), statuses: s.statuses.clone() })
    }

    /// The node as it is now, and the reads of watch `id` that may answer otherwise by then: each other answers as it did.
    pub(crate) fn moved_of(&self, id: u64) -> (Result<Seen>, Vec<Arc<Read>>) {
        let d = &self.inner.dispatch;
        {
            let mut f = d.follows();
            if let Some(s) = self.latest().transpose() {
                return (s, f.take(id));
            }
        }
        self.locked(STEP);
        let mut f = d.follows();
        (self.published(), f.take(id))
    }

    /// This handle, reading for no watch.
    pub(crate) fn outside(&self) -> Reads {
        let mut o = Reads::user(self.inner.clone());
        o.acting = self.acting;
        o
    }

    /// This handle, reading for `r`.
    pub(crate) fn reading(&self, r: Arc<Reading>) -> Reads {
        Reads { inner: self.inner.clone(), user: false, acting: self.acting, reading: Some(r) }
    }

    /// When the writer next acts on the clock, as it last published.
    pub(crate) fn due(&self) -> Option<osis_base::Time> {
        lock(&self.inner.shown).as_ref().ok().and_then(|s| s.due)
    }

    /// Hands the writer what reads found.
    pub(crate) fn tell_found(&self) {
        if !lock(&self.inner.found).is_empty() {
            self.step_again();
        }
    }

    /// Has the writer step for what a read left it (`Inner::found`, a followed read made on a view since passed): now where
    /// it is free, else right after the step running. Waits for none.
    pub(crate) fn step_again(&self) {
        let again = &self.inner.again;
        again.store(true, std::sync::atomic::Ordering::Release);
        if let Ok(g) = self.inner.eng.try_lock() {
            again.store(false, std::sync::atomic::Ordering::Release);
            self.holding(g, STEP);
        }
    }

    /// Reports `n`, found by a read.
    pub(crate) fn note(&self, n: osis_engine::Note) {
        lock(&self.inner.found).push(crate::read::Found::Note(n));
        self.tell_found();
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

    /// Queues what the engine tells of commits for the dispatcher: what hears fires.
    fn drain(&self, l: &mut Locked) {
        while let Ok(e) = l.events.try_recv() {
            if let Event::Commits(all) = e {
                l.seq += 1;
                self.inner.dispatch.send(l.seq, Msg::Commits(all));
            }
        }
    }
}

/// A hold that does what is due and nothing else (one type: `holding` ends in another hold).
const STEP: fn(&mut Locked) = |_| ();

/// What `l`'s node is, for reads.
pub(crate) fn publish(l: &mut Locked) -> Result<Arc<Shown>> {
    let stamp = osis_base::memo::latest();
    let due = l.engine().clock_next();
    Ok(Arc::new(Shown { view: l.engine().view()?, statuses: l.syncs.now.clone(), due, stamp }))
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
    /// Returns once each watch and each listener to fires has been called for everything committed so far. At once inside
    /// such a call. `Network` where a client's node cannot be reached.
    // Never inside an `Internals::engine` closure: a call may need the lock it holds (deadlock).
    pub fn settle(&self) -> Result<()> {
        if self.inner.dispatch.shared.on_dispatcher() {
            return Ok(());
        }
        // a client's node tells its watches first
        let far = if self.has_store() { Ok(()) } else { self.forward(crate::port::method::SETTLE, ()) };
        self.settle_here();
        far
    }

    /// `settle` for this process's own calls alone (the port never waits on another node).
    pub(crate) fn settle_here(&self) {
        self.inner.dispatch.settle(&Arc::downgrade(&self.inner));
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

impl Reads {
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
