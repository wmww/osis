//! The network a node is on (`Net`) and how its sync outputs are carried out:
//! the handle holds one `osis_sync::Node` under its lock and steps it after each write
//! (`Input::Wrote`) and on each input its links report; `Wire` carries out what a step gives:
//! with no network (dials fail at once), through the driver task over the product's transports
//! (`TransportLinks`), or through a test's in-process fabric (`ManualNet`).

use crate::error::{Error, Result};
use crate::handle::{DriverAlive, Locked, WeakOsis};
use crate::internals::{Opening, Place};
use crate::manual_net::ManualNet;
use crate::share::Address;
use crate::watch::lock;
use osis_base::{Clock, Tid};
use osis_sync::{Input, Listening, Out, TransportLinks, apply};
pub(crate) use osis_transport::link::blocking;
use osis_transport::{StaticSecret, Transport};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tokio::sync::{mpsc, oneshot};

/// How a node is on the network while it is open, on threads of osis's own. Other programs of this user may then use the node too
/// (`Login::Store`).
#[derive(Clone, Debug)]
pub struct Net {
    /// Where to listen beside what osis does by itself, such as `quic://0.0.0.0:4040` (a port of 0: any): for a node that others
    /// are given an `Osis::addresses` of, a server or one that programs elsewhere use. `Network` where it cannot.
    pub listen: Vec<String>,
    /// Nodes to try whenever this one may share something with them, such as a server. What syncs is decided by what both hold,
    /// never by this, and none of it is stored. Others are found by what links and things say, and need not be here.
    pub dial: Vec<Address>,
    /// Whether to find others on the local network, and be found there, by a small message broadcast every so often. Who is on it
    /// then sees that osis runs here.
    pub lan: bool,
}

/// What the handle asks of its driver task.
pub(crate) enum Ctl {
    /// A step's outputs, in step order.
    Out(Vec<Out>),
    /// Listener set `set` listens at `urls` under `secret` in place of its URLs before (none:
    /// its own URLs again); a key other than the one listened under moves every other set to it
    /// first. No other set is touched (`Listening`: each set is its owner's).
    Listen { set: Listening, urls: Option<Vec<String>>, secret: StaticSecret, reply: oneshot::Sender<std::result::Result<Vec<osis_blob::Address>, String>> },
}

/// Where the driver task runs, what it hears from the handle, and where it hands its `DriverAlive` as it ends
/// (`OwnRuntime`).
pub(crate) type DriverStart = (tokio::runtime::Handle, mpsc::UnboundedReceiver<Ctl>, oneshot::Sender<DriverAlive>);

/// The runtime a node's network runs on. When the node goes it is shut down once the driver task has ended, on a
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
pub(crate) enum Wire {
    /// No network: a dial fails at once (`Input::Down`), a wake runs at the next call.
    Off,
    /// The driver task (`drive`) over the product's transports; none once the node closed.
    Driver { to: Mutex<Option<Driver>>, at: Listened },
    /// A test's in-process fabric, this node its `index`, listening at `urls`.
    Manual { net: ManualNet, index: usize, urls: Mutex<Vec<String>> },
}

pub(crate) struct Driver {
    ctl: mpsc::UnboundedSender<Ctl>,
    _own: OwnRuntime,
}

/// Each listener set's addresses as bound, kept by the driver task for whoever asks: asking the task itself would wait for ever
/// where it serves the one who asks (`Reads::step`).
type Listened = Arc<Mutex<BTreeMap<Listening, Vec<osis_blob::Address>>>>;

fn stopped() -> Error {
    Error::Network("sync stopped".into())
}

impl Wire {
    /// The wire for `o`, with what its driver task starts from.
    pub(crate) fn new(o: &Opening) -> Result<(Wire, Option<DriverStart>)> {
        if let Some(m) = &o.knobs.net {
            return Ok((Wire::Manual { net: m.clone(), index: m.join(), urls: Mutex::default() }, None));
        }
        if o.net.is_none() {
            return Ok((Wire::Off, None));
        }
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("osis-sync").enable_all().build().map_err(|e| Error::Network(e.to_string()))?;
        let (ended, end) = oneshot::channel();
        let (ctl, rx) = mpsc::unbounded_channel();
        let handle = rt.handle().clone();
        Ok((Wire::Driver { to: Mutex::new(Some(Driver { ctl, _own: OwnRuntime(Some((rt, end))) })), at: Arc::default() }, Some((handle, rx, ended))))
    }

    /// Whether another node can ever be reached.
    pub(crate) fn online(&self) -> bool {
        !matches!(self, Wire::Off)
    }

    /// Ends the driver task, which tells the peers.
    pub(crate) fn end(&self) {
        if let Wire::Driver { to, .. } = self {
            let gone = lock(to).take();
            drop(gone);
        }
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
                Wire::Off => {
                    let mut downs = Vec::new();
                    for o in out {
                        match o {
                            Out::Dial(conn, ..) => downs.push(conn),
                            Out::Wake(at) => l.wake = at,
                            Out::Send(..) | Out::Close(_) => {}
                        }
                    }
                    for conn in downs {
                        let o = l.node.handle(Input::Down { conn, error: "no network".into() });
                        l.out.extend(o);
                    }
                }
                Wire::Driver { to, .. } => {
                    // no task means the node is closing: nothing is carried out any more
                    if let Some(d) = &*lock(to) {
                        let _ = d.ctl.send(Ctl::Out(out));
                    }
                }
                Wire::Manual { net, index, .. } => net.queue(*index, out),
            }
        }
    }

    /// The addresses listener set `set` listens at now, or every one; on a test network those of `Listening::Urls`, under `key`.
    pub(crate) fn listening(&self, set: Option<Listening>, key: [u8; 32]) -> Vec<osis_blob::Address> {
        match self {
            Wire::Manual { urls, .. } => lock(urls).iter().map(|u| osis_blob::Address { url: u.clone(), key }).collect(),
            Wire::Driver { at, .. } => lock(at).iter().filter(|(s, _)| set.is_none_or(|x| x == **s)).flat_map(|(_, a)| a).cloned().collect(),
            Wire::Off => Vec::new(),
        }
    }

    /// Listener set `set` listens under `secret` (see `Ctl::Listen`); the addresses of `urls`. Never on the driver task, which does it.
    pub(crate) fn listen(&self, set: Listening, urls: Option<Vec<String>>, secret: StaticSecret) -> Result<Vec<osis_blob::Address>> {
        match self {
            Wire::Off => Err(Error::Network("this node has no network to listen on".into())),
            Wire::Manual { net, index, urls: at } => {
                let key = secret.public_key();
                net.listen(*index, key);
                if let Some(urls) = urls {
                    net.listen_sockets(*index, &urls);
                    *lock(at) = urls;
                }
                Ok(self.listening(None, key))
            }
            Wire::Driver { to, .. } => {
                let (reply, rx) = oneshot::channel();
                lock(to).as_ref().and_then(|d| d.ctl.send(Ctl::Listen { set, urls, secret, reply }).ok()).ok_or_else(stopped)?;
                blocking(|| rx.blocking_recv()).map_err(|_| stopped())?.map_err(Error::Network)
            }
        }
    }
}

/// What the driver task does before its loop: listen for direct sync (the first of `peer_urls`
/// that listens), discover (LAN).
pub(crate) struct Start {
    listen: Option<(Vec<String>, StaticSecret)>,
    discover: bool,
}

impl crate::Osis {
    /// Puts the node on its network: the driver task started and listening, at `urls` too (`Network` where it cannot),
    /// or this node placed on a test's network.
    pub(crate) fn go_online(&self, o: &Opening, urls: Vec<String>, driver: Option<DriverStart>) -> Result<()> {
        let secret = self.secret();
        let listen = !o.knobs.no_listen;
        match &self.inner.net {
            Wire::Off => {}
            Wire::Manual { net, index, .. } => {
                net.bind(*index, self.downgrade());
                if listen {
                    net.listen(*index, secret.public_key());
                    self.publish_dial(secret.public_key(), &[], &[]);
                }
            }
            Wire::Driver { at, .. } => {
                let Some((handle, rx, ended)) = driver else { return Ok(()) };
                let lan = osis_transport::lan::LanConfig::default();
                let multi = osis_transport::Multi { quic: osis_transport::Quic::new(), p2p: osis_transport::P2p::new(osis_transport::QuicUdp::new()).lan(lan), unix_dial: o.knobs.thin };
                let clock: Arc<dyn Clock> = self.inner.clock.clone();
                let links = TransportLinks::new(Arc::new(multi), clock);
                let start = Start { listen: listen.then(|| (peer_urls(), secret)), discover: listen && o.net.as_ref().is_some_and(|n| n.lan) };
                let db = self.downgrade();
                let alive = DriverAlive::new(&self.inner.life);
                let (hook, at) = (o.knobs.driver_step.clone(), at.clone());
                handle.spawn(async move {
                    drive(db, links, rx, start, hook, at).await;
                    drop(ended.send(alive));
                });
                // this user's programs; best effort, as the node does all else without
                if let Place::Dir(dir) = &o.place {
                    let at = crate::thin::socket_url(dir).and_then(|u| self.inner.net.listen(Listening::Programs, Some(vec![u]), self.secret()));
                    if let Err(e) = at {
                        tracing::warn!("no other program can use this node: {e}");
                    }
                }
            }
        }
        if !urls.is_empty() {
            self.listen_at(urls)?;
        }
        Ok(())
    }

    fn secret(&self) -> StaticSecret {
        self.locked(|l| StaticSecret::from_bytes(*l.secret.as_bytes()))
    }

    /// Listens at `urls`, checked, in place of those before, under this node's one key: what `addresses` gives.
    pub(crate) fn listen_at(&self, urls: Vec<String>) -> Result<()> {
        let secret = self.secret();
        let key = secret.public_key();
        let a = self.inner.net.listen(Listening::Urls, Some(urls), secret)?;
        // the driver publishes what it listens at itself, with the routes out it found
        if let Wire::Manual { .. } = &self.inner.net {
            self.publish_dial(key, &a, &[]);
        }
        Ok(())
    }

    /// Where this node listens (`Net::listen`), each with its real port, to hand out: another node dials it (`Net::dial`), and a
    /// client connects there (`Login::Client`). On one local network a link finds the node that made it without.
    pub fn addresses(&self) -> Result<Vec<Address>> {
        if !self.has_store() {
            return self.forward(crate::port::method::ADDRESSES, ());
        }
        let key = self.secret().public_key();
        Ok(self.named(self.inner.net.listening(Some(Listening::Urls), key)))
    }

    /// `at`, addresses of this node, as it gives them out: with its name for its own actor.
    pub(crate) fn named(&self, at: Vec<osis_blob::Address>) -> Vec<Address> {
        let node = self.inner.root;
        let name = self.engine(|e| e.name_on(&node));
        at.into_iter().map(|at| Address { at, name }).collect()
    }

    /// Gives this node a new key, so new `addresses`: every
    /// listener moves to it, and nodes that knew the old one reach this node again through
    /// the things `core::DIAL_ON` names. Links made before stop reaching it directly. Never
    /// done by itself. `Network` where a listener could not move: the new key is kept (the
    /// node's from then on), and calling this again moves every listener to a newer one.
    pub fn rotate_peer_address(&self) -> Result<()> {
        if !self.has_store() {
            return self.forward(crate::port::method::ROTATE_PEER_ADDRESS, ());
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
            Wire::Off => Ok(()),
            // every listener set moves to the new key (`Ctl::Listen`)
            Wire::Manual { .. } => {
                self.inner.net.listen(Listening::Dialable, None, secret)?;
                self.publish_dial(key, &[], &[]);
                Ok(())
            }
            net => net.listen(Listening::Dialable, None, secret).map(drop),
        }
    }

    /// Publishes where this node is dialed after it listened under `key` at `addrs` (spec/sync-transport.md
    /// §3, §5 Key change; spec/sync-set.md §1): its entry, listing each `peer://`
    /// listener's global addresses (an unspecified one standing for `routes`) and relays, in the
    /// dial lists of the things its node root's `dial_on^.0` names. A failed write is
    /// published again at the next listen.
    pub(crate) fn publish_dial(&self, key: [u8; 32], addrs: &[osis_blob::Address], routes: &[std::net::IpAddr]) {
        let items: Vec<String> = addrs.iter().flat_map(|a| osis_transport::p2p::peer_url_items(&a.url, routes)).collect();
        let root = self.inner.root;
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
async fn drive<T: Transport>(db: WeakOsis, mut links: TransportLinks<T>, mut rx: mpsc::UnboundedReceiver<Ctl>, start: Start, hook: Option<Arc<dyn Fn() + Send + Sync>>, at: Listened) {
    let mut sets = Sets { at, ..Sets::default() };
    // a failed start is the node's to report: it syncs with what it dials meanwhile
    if let Some((candidates, secret)) = start.listen {
        sets.key = Some(secret.public_key());
        for u in candidates {
            if let Ok(a) = links.listen(Listening::Dialable, std::slice::from_ref(&u), &secret).await {
                // listened again as bound, so a key change keeps the port
                lock(&sets.at).insert(Listening::Dialable, a);
                sets.publish(&db).await;
                break;
            }
        }
    }
    if start.discover && let Some(key) = sets.key {
        let _ = links.discover(key).await;
    }
    // every way out tells the peers, before the runtime may go (`OwnRuntime`)
    loop {
        tokio::select! {
            input = links.next() => {
                let main = matches!(input, Input::Up { conn, .. } if links.unix(conn));
                let Some(db) = db.hold() else { break };
                blocking(|| db.step(input, main));
                drop(db);
                if let Some(h) = &hook {
                    blocking(|| h());
                }
            }
            c = rx.recv() => match c {
                None => break,
                Some(Ctl::Out(out)) => apply(out, &mut links),
                Some(Ctl::Listen { set, urls, secret, reply }) => {
                    let r = sets.listen(&mut links, set, urls, &secret).await;
                    if matches!(set, Listening::Dialable | Listening::Urls) || sets.key_moved {
                        sets.publish(&db).await;
                    }
                    if let Some(key) = sets.key.filter(|_| start.discover && sets.key_moved) {
                        let _ = links.discover(key).await;
                    }
                    let _ = reply.send(r);
                }
            },
        }
    }
    links.shutdown().await;
}

/// What the driver listens at: each listener set's addresses as bound (`Listening`), under one key.
#[derive(Default)]
struct Sets {
    key: Option<[u8; 32]>,
    at: Listened,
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
            let others: Vec<Listening> = lock(&self.at).keys().copied().filter(|s| *s != set).collect();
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
        let urls = urls.unwrap_or_else(|| lock(&self.at).get(&set).into_iter().flatten().map(|a| a.url.clone()).collect());
        lock(&self.at).remove(&set);
        let a = links.listen(set, &urls, secret).await.map_err(|e| e.to_string())?;
        lock(&self.at).insert(set, a.clone());
        Ok(a)
    }

    /// Publishes where the node is dialed: its dialable listener's and the app's `peer://`
    /// listeners' addresses (`Osis::publish_dial`).
    async fn publish(&self, db: &WeakOsis) {
        let Some(key) = self.key else { return };
        let addrs: Vec<osis_blob::Address> = {
            let at = lock(&self.at);
            [Listening::Dialable, Listening::Urls].iter().flat_map(|s| at.get(s)).flatten().cloned().collect()
        };
        published(db, key, &addrs).await;
    }
}
