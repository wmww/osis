//! Where background sync runs (`Runtime`, `Lan`) and how a node's sync outputs are carried out:
//! the handle holds one `osis_sync::Node` under its lock and steps it after each write
//! (`Input::Wrote`) and on each input its links report; `Net` carries out what a step gives:
//! with no network (dials fail at once), through the driver task over the product's transports
//! (`TransportLinks`), or through a test's in-process fabric (`ManualNet`).

use crate::error::{Error, Result};
use crate::handle::{DriverAlive, Locked, WeakOsis};
use crate::watch::lock;
use osis_base::{Clock, ManualClock, Mono, Tid, Time};
use osis_sync::{ConnId, Input, Links, Listening, NodeKey, Out, TransportLinks, apply};
use osis_transport::{StaticSecret, Transport};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};
use tokio::sync::{mpsc, oneshot};

/// Where background sync runs.
#[derive(Clone, Debug, Default)]
pub enum Runtime {
    /// No network: everything works locally; calls that wait for another node fail `Network`.
    #[default]
    None,
    /// The app's tokio runtime (multi-thread recommended: osis's work blocks its thread for a moment).
    Tokio(tokio::runtime::Handle),
    /// A small tokio runtime of osis's own.
    Own,
}

/// Whether a node with a runtime finds other nodes on its local
/// network and is found by them, by a small UDP datagram it broadcasts there every so often.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lan {
    /// Announce on the local network.
    On {
        /// Further addresses to announce to, ones a broadcast does not reach, such as nodes of a
        /// routed mesh (each `<ip>:47380` unless it listens elsewhere).
        also_announce_to: Vec<std::net::SocketAddr>,
    },
    /// Stay quiet on the local network.
    Off,
}

impl Default for Lan {
    fn default() -> Lan {
        Lan::On { also_announce_to: Vec::new() }
    }
}

/// Runs `f`, which blocks; inside a multi-thread runtime in place, so that worker's tasks move
/// to others meanwhile.
pub(crate) fn blocking<R>(f: impl FnOnce() -> R) -> R {
    match tokio::runtime::Handle::try_current().map(|h| h.runtime_flavor()) {
        Ok(tokio::runtime::RuntimeFlavor::MultiThread) => tokio::task::block_in_place(f),
        _ => f(),
    }
}

/// What the handle asks of its driver task.
pub(crate) enum Ctl {
    /// A step's outputs, in step order.
    Out(Vec<Out>),
    /// Listener set `set` listens at `urls` under `secret` in place of its URLs before (none:
    /// its own URLs again); a key other than the one listened under moves every other set to it
    /// first. No other set is touched (`Listening`: each set is its owner's).
    Listen { set: Listening, urls: Option<Vec<String>>, secret: StaticSecret, reply: oneshot::Sender<std::result::Result<Vec<osis_blob::Address>, String>> },
    /// Tests: every address listened at now.
    Listening(oneshot::Sender<Vec<osis_blob::Address>>),
}

/// Where the driver task runs, what it hears from the handle, and, on osis's own runtime, where
/// it hands its `DriverAlive` as it ends (`OwnRuntime`).
pub(crate) type DriverStart = (tokio::runtime::Handle, mpsc::UnboundedReceiver<Ctl>, Option<oneshot::Sender<DriverAlive>>);

/// osis's own runtime. When the node goes it is shut down once the driver task has ended, on a
/// thread of its own: the node may go on the driver task, and a task that shuts its own runtime
/// down goes on polling it (a timer it then registers panics). The driver's `DriverAlive` drops
/// after, so `close` returns with nothing of the node left on the runtime.
pub(crate) struct OwnRuntime(Option<(tokio::runtime::Runtime, oneshot::Receiver<DriverAlive>)>);

impl Drop for OwnRuntime {
    fn drop(&mut self) {
        let Some((rt, ended)) = self.0.take() else { return };
        let (tx, rx) = std::sync::mpsc::channel::<tokio::runtime::Runtime>();
        let stopper = std::thread::Builder::new().name("osis-stop".into()).spawn(move || {
            let Ok(rt) = rx.recv() else { return };
            // the driver's mark, or none once it ended without one (never started)
            let alive = ended.blocking_recv().ok();
            rt.shutdown_background();
            drop(alive);
        });
        match stopper {
            Ok(_) => drop(tx.send(rt)),
            // no thread to wait on: as before the node had one
            Err(_) => rt.shutdown_background(),
        }
    }
}

/// Where a node's outputs go.
pub(crate) enum Net {
    /// No network: a dial fails at once (`Input::Down`), a wake runs at the next call.
    Off,
    /// The driver task (`drive`) over the product's transports.
    Driver { ctl: mpsc::UnboundedSender<Ctl>, _own: OwnRuntime },
    /// A test's in-process fabric, this node its `index`.
    Manual { net: ManualNet, index: usize },
}

impl Net {
    /// The net for `rt`, with the handle of the runtime the driver task runs on.
    pub(crate) fn new(rt: &Runtime, manual: Option<&ManualNet>) -> Result<(Net, Option<DriverStart>)> {
        if let Some(m) = manual {
            return Ok((Net::Manual { net: m.clone(), index: usize::MAX }, None));
        }
        let (handle, own, ended) = match rt {
            Runtime::None => return Ok((Net::Off, None)),
            Runtime::Tokio(h) => (h.clone(), None, None),
            Runtime::Own => {
                let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("osis-sync").enable_all().build().map_err(|e| Error::Network(e.to_string()))?;
                let (tx, rx) = oneshot::channel();
                (rt.handle().clone(), Some((rt, rx)), Some(tx))
            }
        };
        let (ctl, rx) = mpsc::unbounded_channel();
        Ok((Net::Driver { ctl, _own: OwnRuntime(own) }, Some((handle, rx, ended))))
    }

    /// Whether another node can ever be reached.
    pub(crate) fn online(&self) -> bool {
        !matches!(self, Net::Off)
    }

    /// Carries out the outputs a step under the lock gave (`l.out`), in order. Off, a dial fails
    /// at once: its `Down` is handled here, under the same lock.
    pub(crate) fn carry(&self, l: &mut Locked) {
        loop {
            let out = std::mem::take(&mut l.out);
            if out.is_empty() {
                return;
            }
            match self {
                Net::Off => {
                    let mut downs = Vec::new();
                    for o in out {
                        match o {
                            Out::Dial(conn, _) => downs.push(conn),
                            Out::Wake(at) => l.wake = at,
                            Out::Send(..) | Out::Close(_) => {}
                        }
                    }
                    for conn in downs {
                        let o = l.node.handle(Input::Down { conn, error: "no network (Config.runtime)".into() });
                        l.out.extend(o);
                    }
                }
                Net::Driver { ctl, .. } => {
                    // the task gone means the node is closing: nothing is carried out any more
                    let _ = ctl.send(Ctl::Out(out));
                }
                Net::Manual { net, index } => net.queue(*index, out),
            }
        }
    }

    /// Every address the driver listens at now (`Ctl::Listening`; none off the driver).
    pub(crate) fn listening(&self) -> Vec<osis_blob::Address> {
        let Net::Driver { ctl, .. } = self else { return Vec::new() };
        let (tx, rx) = oneshot::channel();
        if ctl.send(Ctl::Listening(tx)).is_err() {
            return Vec::new();
        }
        blocking(|| rx.blocking_recv()).unwrap_or_default()
    }

    /// Listener set `set` listens under `secret` (see `Ctl::Listen`); the addresses of `urls`.
    pub(crate) fn listen(&self, set: Listening, urls: Option<Vec<String>>, secret: StaticSecret) -> Result<Vec<osis_blob::Address>> {
        match self {
            Net::Off => Err(Error::Network("no runtime: listening needs one (Config.runtime)".into())),
            Net::Manual { net, index } => {
                let key = secret.public_key();
                net.listen(*index, key);
                let urls = urls.unwrap_or_default();
                if set == Listening::Socket {
                    lock(&net.0).sockets.extend(urls.iter().map(|u| (u.clone(), *index)));
                }
                Ok(urls.into_iter().map(|url| osis_blob::Address { url, key }).collect())
            }
            Net::Driver { ctl, .. } => {
                let (tx, rx) = oneshot::channel();
                ctl.send(Ctl::Listen { set, urls, secret, reply: tx }).map_err(|_| Error::Network("sync stopped".into()))?;
                match blocking(|| rx.blocking_recv()) {
                    Ok(r) => r.map_err(Error::Network),
                    Err(_) => Err(Error::Network("sync stopped".into())),
                }
            }
        }
    }
}

/// What the driver task does before its loop: listen (direct sync: the first of `peer_urls`
/// that listens), discover (LAN).
pub(crate) struct Start {
    listen: Option<(Vec<String>, StaticSecret)>,
    discover: bool,
}

impl crate::Osis {
    /// Puts the node on its network: the driver task started (listening with direct sync,
    /// discovering with LAN on), or this node placed on a test's network.
    pub(crate) fn go_online(&self, cfg: &crate::Config, driver: Option<DriverStart>) -> Result<()> {
        let secret = self.locked(|l| StaticSecret::from_bytes(*l.secret.as_bytes()));
        match &self.inner.net {
            Net::Off => {}
            Net::Manual { net, index } => {
                net.bind(*index, self.downgrade());
                if !cfg.app.internals.no_listen {
                    net.listen(*index, secret.public_key());
                    self.publish_dial(secret.public_key(), &[], &[]);
                }
            }
            Net::Driver { .. } => {
                let Some((handle, rx, ended)) = driver else { return Ok(()) };
                let mut lan = osis_transport::lan::LanConfig::default();
                if let Lan::On { also_announce_to } = &cfg.lan {
                    lan.to.extend(also_announce_to.iter().copied());
                }
                let multi = osis_transport::Multi { quic: osis_transport::Quic::new(), p2p: osis_transport::P2p::new(osis_transport::QuicUdp::new()).lan(lan), unix_dial: cfg.app.internals.thin };
                let clock: Arc<dyn Clock> = self.inner.clock.clone();
                let links = TransportLinks::new(Arc::new(multi), clock);
                let listen = !cfg.app.internals.no_listen;
                let start = Start { listen: listen.then(|| (peer_urls(), secret)), discover: listen && matches!(cfg.lan, Lan::On { .. }) };
                let db = self.downgrade();
                // `close` waits for the driver where it can block: a multi-thread runtime, the app's
                // or osis's own (there it waits for the runtime's shutdown too, `OwnRuntime`)
                let alive = (handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread).then(|| DriverAlive::new(&self.inner.life.0));
                let hook = cfg.app.internals.driver_step.clone();
                handle.spawn(async move {
                    drive(db, links, rx, start, hook).await;
                    match (alive, ended) {
                        (Some(a), Some(to)) => drop(to.send(a)),
                        (a, _) => drop(a),
                    }
                });
            }
        }
        Ok(())
    }

    /// Serves clients on this store's own unix socket: processes of this uid that connect
    /// (`Osis::connect_socket` with this store's directory) act as this node itself, with
    /// no authentication (there is no security boundary between them); the kernel refuses
    /// others. `Invalid` for a store in memory (no directory names it); `Storage` when the
    /// socket's directory is not safely this user's; `Network` without a runtime. Returns the
    /// socket's path, accepting clients from then on.
    pub fn listen_socket(&self) -> Result<std::path::PathBuf> {
        self.local("listen_socket")?;
        let Some(dir) = &self.inner.store_dir else { return Err(Error::Invalid("a store in memory has no client socket".into())) };
        let path = crate::sources::socket_path(dir)?;
        let url = osis_transport::unix::url_of(&path);
        let secret = self.locked(|l| StaticSecret::from_bytes(*l.secret.as_bytes()));
        self.inner.net.listen(Listening::Socket, Some(vec![url]), secret)?;
        Ok(path)
    }

    /// Listens at `urls` (`quic://example.org:4040`) under this node's one key: other nodes sync
    /// with it there, and clients use it as the things they authenticate for (`add_client`). Returns
    /// each address (with its real port) to hand out. Replaces the listeners of an earlier call;
    /// no URL stops them. Direct sync's own listener and the client socket are not this call's:
    /// they stay. Needs a runtime. Listening does not last past this process: call it at each
    /// start.
    pub fn listen(&self, urls: &[crate::Url]) -> Result<Vec<crate::Address>> {
        self.local("listen")?;
        let secret = self.locked(|l| StaticSecret::from_bytes(*l.secret.as_bytes()));
        let key = secret.public_key();
        let a = self.inner.net.listen(Listening::Urls, Some(urls.iter().map(ToString::to_string).collect()), secret)?;
        // the driver publishes what it listens at itself, with the routes out it found
        if let Net::Manual { .. } = &self.inner.net {
            self.publish_dial(key, &a, &[]);
        }
        Ok(a.into_iter().map(crate::Address).collect())
    }

    /// Gives this node a new key, so a new address for direct sync and for `listen`: every
    /// listener moves to it, and nodes that knew the old one reach this node again through
    /// its entries in the dial lists (`dial.0`) of the things `publish_dial_on` named. Links made before stop reaching it directly. Never
    /// done by itself. `Network` where a listener could not move: the new key is kept (the
    /// node's from then on), and calling this again moves every listener to a newer one.
    pub fn rotate_peer_address(&self) -> Result<()> {
        if let Some(at) = self.process_at("rotate_peer_address")? {
            return self.forward(&at, crate::port::method::ROTATE_PEER_ADDRESS, ());
        }
        let secret = self.locked(|l| -> Result<StaticSecret> {
            let s = crate::handle::new_node_secret(l.engine(), &mut osis_crypto::OsRng)?;
            let mut c = l.node.config().clone();
            c.key = Some(osis_sync::NodeKey(s.public_key()));
            l.node.set_config(c);
            l.secret = StaticSecret::from_bytes(*s.as_bytes());
            l.handle(Input::Wrote);
            Ok(s)
        })?;
        let key = secret.public_key();
        match &self.inner.net {
            Net::Off => Ok(()),
            // every listener set moves to the new key (`Ctl::Listen`)
            Net::Manual { .. } => {
                self.inner.net.listen(Listening::Dialable, None, secret)?;
                self.publish_dial(key, &[], &[]);
                Ok(())
            }
            net => net.listen(Listening::Dialable, None, secret).map(drop),
        }
    }

    /// Keeps this node's dial entry (its dialable key and where it listens) on `things`, in place
    /// of the things named before, so their readers can dial it: written now on each this node may
    /// write, and again wherever it listens anew. An entry already on a thing no longer named
    /// stays. `Unsupported` on a client with a thing of its own.
    pub fn publish_dial_on(&self, things: &[Tid]) -> Result<()> {
        if let Some(at) = self.process_at("publish_dial_on")? {
            return self.forward(&at, crate::port::method::PUBLISH_DIAL_ON, (things.to_vec(),));
        }
        Ok(self.engine(|e| e.publish_dial_on(things))?)
    }

    /// Publishes where this node is dialed after it listened under `key` at `addrs` (spec/sync-transport.md
    /// §3, §5 Key change; spec/sync-set.md §1): its entry, listing each `peer://`
    /// listener's global addresses (an unspecified one standing for `routes`) and relays, in the
    /// dial lists of the things its node thing's `dial_on^.0` names. A failed write is
    /// published again at the next listen.
    pub(crate) fn publish_dial(&self, key: [u8; 32], addrs: &[osis_blob::Address], routes: &[std::net::IpAddr]) {
        let items: Vec<String> = addrs.iter().flat_map(|a| osis_transport::p2p::peer_url_items(&a.url, routes)).collect();
        let root = self.inner.node;
        let _ = self.engine(|e| {
            let on: Vec<Tid> = e.get_typed(&root, &osis_schema::core_types::DIAL_ON)?.unwrap_or_default().into_iter().map(|w| w.0).collect();
            e.publish_dial(key, items, &on)
        });
    }
}

/// The local addresses of this host's routes out (the dial entry's stand-ins for an unspecified bound
/// address, spec/sync-transport.md §3).
async fn routes() -> Vec<std::net::IpAddr> {
    let (v4, v6) = osis_transport::lan::route_ips().await;
    v4.into_iter().chain(v6).collect()
}

/// The driver's half of `Osis::publish_dial`: after a listen that succeeded.
async fn published(db: &WeakOsis, key: [u8; 32], addrs: &[osis_blob::Address]) {
    let routes = routes().await;
    if let Some(db) = db.hold() {
        blocking(|| db.publish_dial(key, addrs, &routes));
    }
}

/// The dialable listener's URLs, tried in order: the fixed port when free (another node on this
/// host may hold it), else any; every address.
fn peer_urls() -> Vec<String> {
    [osis_transport::p2p::PORT, 0].map(|port| osis_transport::peer_url(&[format!("[::]:{port}")])).to_vec()
}

/// The driver task: steps the node on each input its links report (blocking work in place, the
/// lock held only for the step) and carries out what each step gave, until the node goes.
async fn drive<T: Transport>(db: WeakOsis, mut links: TransportLinks<T>, mut rx: mpsc::UnboundedReceiver<Ctl>, start: Start, hook: Option<Arc<dyn Fn() + Send + Sync>>) {
    let mut sets = Sets::default();
    // a failed start is the node's to report: it syncs with what it dials meanwhile
    if let Some((candidates, secret)) = start.listen {
        sets.key = Some(secret.public_key());
        for u in candidates {
            if let Ok(a) = links.listen(Listening::Dialable, std::slice::from_ref(&u), &secret).await {
                // listened again as bound, so a key change keeps the port
                sets.at.insert(Listening::Dialable, a);
                sets.publish(&db).await;
                break;
            }
        }
    }
    if start.discover {
        let _ = links.discover().await;
    }
    loop {
        tokio::select! {
            input = links.next() => {
                let main = matches!(input, Input::Up { conn, .. } if links.unix(conn));
                let Some(db) = db.hold() else { return };
                blocking(|| db.step(input, main));
                drop(db);
                if let Some(h) = &hook {
                    blocking(|| h());
                }
            }
            c = rx.recv() => match c {
                None => return,
                Some(Ctl::Out(out)) => apply(out, &mut links),
                Some(Ctl::Listening(reply)) => {
                    let _ = reply.send(sets.at.values().flatten().cloned().collect());
                }
                Some(Ctl::Listen { set, urls, secret, reply }) => {
                    let r = sets.listen(&mut links, set, urls, &secret).await;
                    if matches!(set, Listening::Dialable | Listening::Urls) || sets.key_moved {
                        sets.publish(&db).await;
                    }
                    let _ = reply.send(r);
                }
            },
        }
    }
}

/// What the driver listens at: each listener set's addresses as bound (`Listening`), under one key.
#[derive(Default)]
struct Sets {
    key: Option<[u8; 32]>,
    at: BTreeMap<Listening, Vec<osis_blob::Address>>,
    /// The last `listen` moved every set to a new key.
    key_moved: bool,
}

impl Sets {
    /// `set` listens at `urls` (none: where it is) under `secret`; a new key moves every other
    /// set to it first, each where it was. The addresses of `set`; a set that fails stays closed.
    async fn listen<T: Transport>(&mut self, links: &mut TransportLinks<T>, set: Listening, urls: Option<Vec<String>>, secret: &StaticSecret) -> std::result::Result<Vec<osis_blob::Address>, String> {
        let key = secret.public_key();
        self.key_moved = self.key != Some(key);
        let mut err = None;
        if self.key_moved {
            self.key = Some(key);
            let others: Vec<Listening> = self.at.keys().copied().filter(|s| *s != set).collect();
            for o in others {
                if let Err(e) = self.relisten(links, o, None, secret).await {
                    err.get_or_insert(e);
                }
            }
        }
        let r = self.relisten(links, set, urls, secret).await;
        match err {
            Some(e) if r.is_ok() => Err(e),
            _ => r,
        }
    }

    async fn relisten<T: Transport>(&mut self, links: &mut TransportLinks<T>, set: Listening, urls: Option<Vec<String>>, secret: &StaticSecret) -> std::result::Result<Vec<osis_blob::Address>, String> {
        let urls = urls.unwrap_or_else(|| self.at.get(&set).into_iter().flatten().map(|a| a.url.clone()).collect());
        self.at.remove(&set);
        let a = links.listen(set, &urls, secret).await.map_err(|e| e.to_string())?;
        self.at.insert(set, a.clone());
        Ok(a)
    }

    /// Publishes where the node is dialed: its dialable listener's and the app's `peer://`
    /// listeners' addresses (`Osis::publish_dial`).
    async fn publish(&self, db: &WeakOsis) {
        let Some(key) = self.key else { return };
        let addrs: Vec<osis_blob::Address> = [Listening::Dialable, Listening::Urls].iter().flat_map(|s| self.at.get(s)).flatten().cloned().collect();
        published(db, key, &addrs).await;
    }
}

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
    /// Client sockets by URL (`Osis::listen_socket`), and the accepted ends of connections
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
    /// Per node thing, the place of the last notification checked.
    notified: BTreeMap<Tid, crate::CommitPos>,
}

/// A notification a test expects: of the node (its node thing) and the kind given.
type Expected = Arc<dyn Fn(Tid, &osis_schema::core_types::NotificationKind) -> bool + Send + Sync>;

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
    fn listen(&self, i: usize, key: [u8; 32]) {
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

    fn queue(&self, from: usize, out: Vec<Out>) {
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

    /// From now on, notifications of node thing `node` of a kind `f` takes are expected: every
    /// other one a node on this network fires fails the next `run` or `advance`. A notification
    /// reports a problem (notes/notifications.md), so an honest run fires none but those
    /// its test provokes.
    pub fn expect(&self, f: impl Fn(Tid, &osis_schema::core_types::NotificationKind) -> bool + Send + Sync + 'static) {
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
            let node = db.node();
            loop {
                let from = lock(&self.0).notified.get(&node).map_or(crate::CommitFrom::Oldest, |p| crate::CommitFrom::After(*p));
                let q = crate::CommitQuery { from, ..Default::default() };
                let Ok(page) = db.at(node, osis_schema::core_types::NOTIFICATION).fired(&q) else { break };
                for c in &page.commits {
                    lock(&self.0).notified.insert(node, c.pos());
                    let Some(crate::Body::Held(Some(x))) = c.at(node, osis_schema::core_types::NOTIFICATION).map(|p| p.body) else { continue };
                    assert!(x.kind.is_some(), "manual net: node {node} notified a kind this build does not know: {}", x.message);
                    let Some(kind) = x.kind else { continue };
                    assert!(expected.iter().any(|e| e(node, &kind)), "manual net: node {node} notified {kind:?} unexpected ({}; {}): an honest run notifies nothing (`ManualNet::expect`)", x.message, x.details);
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
                    // the other end holds this end as its peer: cut from there
                    let other = f.links.get(&(i, *conn)).copied();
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
}

impl Fabric {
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
    fn dial(&mut self, conn: ConnId, to: &osis_blob::Address) {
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
