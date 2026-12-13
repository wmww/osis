//! Sources (notes/client-port.md §1, §6, §8; spec/sync-set.md §4): a call on a thing goes to
//! this process's engine or to a node this process is a client of (`port::client`), decided per
//! call, never cached and never falling back to another source: an unreachable source is that
//! call's `Network`.
//!
//! **The rule** (`decide`), for a thing `t`: on a thin client, its node (the first of several
//! that holds `t`, an unreachable one stopping the search); else a sync unit in S = `t` and the
//! sync units holding it here that is sourced at another node: that node, connected or not;
//! else this engine. A write goes to one source and is refused while the thing is split
//! (`split`): carried also by a sync unit that syncs here or is sourced at a second node.
//!
//! Sync unit sources persist as the app record `sources` (a line `tid url#key` per sync unit), holding
//! no secret: `connect_node` brings the connection after each open.
//!
//! **Hand-off** (spec/sync-set.md §4): the engine's sync set leaves a sync unit sourced at another
//! node (`Engine::set_sourced`), so its units stop by spec/sync-set.md §3, once this node's
//! own commits there are held elsewhere: the move away waits for nothing itself. Moving back, the
//! sync unit syncs here again while still read at its node (`Locked::moving_back`), and the move answers
//! once it caught up (`Engine::caught_up`: history complete, spec/sync-status.md §3, so a source
//! gone ends it by `PASS_WAIT_MS`); only then is it recorded as read here. A client of this node reads
//! nothing of it until then.

use crate::error::{Error, Result};
use crate::handle::{AppConfig, Locked, Osis, ReadOnly};
use crate::share::Address;
use osis_base::Tid;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::Ordering;

/// How to log in to a node (`Osis::connect`, `Osis::connect_node`), and as what.
#[derive(Clone, Debug)]
pub enum NodeLogin {
    /// At `addr`, as the client `secret` proves (`Osis::add_client`): the node says which thing
    /// that makes it (`Osis::author`).
    Client {
        /// Where the node is.
        addr: Address,
        /// What proves who this client is.
        secret: crate::ClientSecret,
    },
    /// On a `unix://` URL the node listens at (`Osis::listen`), as the node itself: the kernel
    /// lets in only processes of the node's own user.
    Socket(crate::Url),
}

impl NodeLogin {
    /// Where to dial and the secret to show (none on a socket).
    fn parts(&self) -> Result<(Address, Option<crate::ClientSecret>)> {
        match self {
            NodeLogin::Client { addr, .. } if is_socket(&addr.0.url) => Err(Error::Invalid(format!("{addr}: a socket takes no secret (NodeLogin::Socket)"))),
            NodeLogin::Client { addr, secret } => Ok((addr.clone(), Some(secret.clone()))),
            NodeLogin::Socket(url) if !is_socket(&url.0) => Err(Error::Invalid(format!("{url}: not a unix:// URL"))),
            NodeLogin::Socket(url) => {
                let uid = osis_transport::unix::own_uid().map_err(|e| Error::Network(e.to_string()))?;
                Ok((Address(osis_blob::Address { url: url.0.clone(), key: osis_transport::unix::uid_key(uid) }), None))
            }
        }
    }
}

/// Whether `url` names a unix socket.
pub(crate) fn is_socket(url: &str) -> bool {
    url.starts_with("unix://")
}

/// Where a thing is read and written (`Osis::set_source`): here, or at another node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// This node.
    Local,
    /// The node at this address, which must be connected (`Osis::connect_node`).
    Node(Address),
}

/// The app record of the sync unit sources.
const SOURCES: &str = "sources";

/// A decision made under the lock: `Ask` needs the nodes' answers, off it.
enum Decided {
    At(Source),
    Ask(Vec<Address>),
}

/// The rule, under the lock.
fn decide(db: &ReadOnly, l: &mut Locked, t: Tid) -> Decided {
    if db.inner.thin.get().is_some() {
        return match l.remotes.as_slice() {
            [one] => Decided::At(Source::Node(one.addr.clone())),
            all => Decided::Ask(all.iter().map(|r| r.addr.clone()).collect()),
        };
    }
    Decided::At(sourced_in(l, t).map_or(Source::Local, Source::Node))
}

/// The node `t` is read at through a sync unit sourced there, under the lock (a node's own
/// handle; a thin client's every thing is at its node).
pub(crate) fn sourced_in(l: &mut Locked, t: Tid) -> Option<Address> {
    if l.unit_sources.is_empty() {
        return None;
    }
    let s = l.engine().closure_path(&t);
    s.iter().find_map(|g| l.unit_sources.get(g)).cloned()
}

/// `t` is split (spec/sync-set.md §4): sourced at `at`, and carried by a sync unit that syncs here
/// (under a unit of its own in the sync set, spec/sync-judgement.md §1) or is sourced at
/// another node.
fn split(l: &mut Locked, t: Tid, at: &Address) -> Result<Option<Tid>> {
    for g in l.engine().closure_path(&t) {
        let elsewhere = match l.unit_sources.get(&g) {
            Some(a) => a != at,
            None => l.engine().syncs_here(&g)?,
        };
        if elsewhere {
            return Ok(Some(g));
        }
    }
    Ok(None)
}

impl ReadOnly {
    /// Whether this handle has a store of its own: `false` on a thin client (`connect`).
    pub fn has_store(&self) -> bool {
        self.inner.thin.get().is_none()
    }

    /// Where a call on `t` goes. Free while nothing is connected or sourced elsewhere.
    pub(crate) fn source(&self, t: Tid) -> Result<Source> {
        if !self.inner.has_sources.load(Ordering::Acquire) {
            return Ok(Source::Local);
        }
        let d = self.locked(|l| decide(self, l, t));
        let ask = match d {
            Decided::At(s) => return Ok(s),
            Decided::Ask(all) => all,
        };
        // the first node holding it answers; an unreachable one stops the search, so a later
        // one never answers for it
        for a in &ask {
            if self.forward(a, crate::port::method::HAS_RECORD, (t,))? {
                return Ok(Source::Node(a.clone()));
            }
        }
        Ok(ask.into_iter().next().map_or(Source::Local, Source::Node))
    }

    /// Where a write on `things` goes: one source; `Invalid` when they resolve to two, or a
    /// thing at another node is split (spec/sync-set.md §4).
    pub(crate) fn source_of_all(&self, things: &[Tid]) -> Result<Source> {
        let mut at = None;
        for t in things {
            let s = self.source(*t)?;
            if at.as_ref().is_some_and(|a| *a != s) {
                return Err(Error::Invalid("a write goes to one source: its things are at two nodes, or here and at a node".into()));
            }
            at = Some(s);
        }
        let at = match at {
            Some(a) => a,
            None if self.has_store() => Source::Local,
            None => self.locked(|l| l.remotes.first().map(|r| Source::Node(r.addr.clone()))).unwrap_or(Source::Local),
        };
        if let Source::Node(a) = &at
            && self.has_store()
        {
            for t in things {
                if let Some(g) = self.locked(|l| split(l, *t, a))? {
                    return Err(Error::Invalid(format!("{t} is read at {a} and also carried by {g}, which syncs elsewhere: move one of the sync units so the write reaches every holder")));
                }
            }
        }
        Ok(at)
    }

    /// Where a process-wide call (`what`) goes: `None` here, in the process holding the store; on
    /// a thin client its node, which answers it for a main session alone (a client session's is
    /// `Unsupported` there). A thin client of several nodes has no one node to ask: `Unsupported`.
    pub(crate) fn process_at(&self, what: &str) -> Result<Option<Address>> {
        if self.has_store() {
            return Ok(None);
        }
        match self.remote_addrs().as_slice() {
            [one] => Ok(Some(one.clone())),
            _ => Err(Error::Unsupported(format!("{what} through several nodes"))),
        }
    }

    /// Where a read over `things` goes when not here: the one node they are all read at
    /// (`Invalid` when at two sources). A handle acting for a client of this node always reads
    /// here (notes/client-port.md §8 Catching up); a tracked read at another node is
    /// `Unsupported`, named `what`.
    pub(crate) fn remote_of(&self, things: &[Tid], what: &str) -> Result<Option<Address>> {
        if self.acting.is_some() {
            return Ok(None);
        }
        let mut at: Option<Option<Address>> = None;
        for t in things {
            let s = self.remote(*t, what)?;
            if at.as_ref().is_some_and(|a| *a != s) {
                return Err(Error::Invalid(format!("{what}: its things are read at two sources")));
            }
            at = Some(s);
        }
        Ok(at.flatten())
    }

    /// `Unsupported` on a thin client: `what` needs this process to be the node.
    pub(crate) fn local(&self, what: &str) -> Result<()> {
        if self.has_store() { Ok(()) } else { Err(Error::Unsupported(format!("{what}: not through a connection to a node"))) }
    }

    /// `Unsupported` when `t` is at another node: `what` is not built through a connection.
    pub(crate) fn local_at(&self, t: Tid, what: &str) -> Result<()> {
        match self.source(t)? {
            Source::Local => Ok(()),
            Source::Node(a) => Err(Error::Unsupported(format!("{what} of a thing at {a}: not through a connection"))),
        }
    }
}

/// The engine's copy of the source table (`Engine::set_sourced`): the sync set leaves a sync unit
/// read elsewhere unless it is moving back, and a client of this node reads nothing of it, its
/// copy here maybe behind (`readable_by`).
fn mirror(l: &mut Locked) -> Result<()> {
    let g = l.unit_sources.keys().copied().collect();
    let moving_back = l.moving_back.clone();
    Ok(l.engine().set_sourced(g, &moving_back)?)
}

/// Writes the source table to its app record and the engine (`mirror`).
fn record(db: &ReadOnly, l: &mut Locked) -> Result<()> {
    let text: String = l.unit_sources.iter().map(|(g, a)| format!("{g} {a}\n")).collect();
    l.engine().set_app_record(SOURCES, text.as_bytes())?;
    mirror(l)?;
    db.inner.has_sources.store(!l.remotes.is_empty() || !l.unit_sources.is_empty(), Ordering::Release);
    Ok(())
}

/// The scratch node a thin client stands on: in memory, dialing nothing, listening nowhere.
fn scratch(mut cfg: AppConfig) -> Result<Osis> {
    cfg.internals.thin = true;
    let runtime = if cfg.internals.net.is_some() {
        crate::Runtime::None
    } else {
        match tokio::runtime::Handle::try_current() {
            Ok(h) if h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => crate::Runtime::Tokio(h),
            _ => crate::Runtime::Own,
        }
    };
    let mut c = crate::Config { app: cfg, runtime, dial: Vec::new(), lan: crate::Lan::Off };
    c.app.internals.no_listen = true;
    Osis::create(crate::Store::Memory(crate::MemStore::new()), c)
}

impl Osis {
    /// Makes a thin client of the nodes it logs in to: every call goes to them, as the thing a
    /// login makes this program act as (`author()`). A login's address pins the node's key.
    /// Several logins must make it one thing (`Invalid` otherwise); a thing goes to the first
    /// node holding it.
    pub async fn connect(logins: &[NodeLogin], cfg: AppConfig) -> Result<Osis> {
        if logins.is_empty() {
            return Err(Error::Invalid("connect needs a node to log in to".into()));
        }
        let all = logins.iter().map(NodeLogin::parts).collect::<Result<Vec<_>>>()?;
        Osis::thin(&all, cfg).await
    }

    async fn thin(logins: &[(Address, Option<crate::ClientSecret>)], cfg: AppConfig) -> Result<Osis> {
        let db = scratch(cfg)?;
        let mut who = None;
        for (a, s) in logins {
            let w = db.add_remote(a.clone(), s.clone()).await?;
            if who.is_some_and(|x: crate::port::client::Thin| x.author != w.author) {
                return Err(Error::Invalid(format!("{a} makes this client another thing than the nodes before it")));
            }
            who.get_or_insert(w);
        }
        if let Some(w) = who {
            let _ = db.inner.thin.set(w);
        }
        Ok(db)
    }

    /// Makes this node a client of the node `login` names, beside its own store: `set_source`
    /// can then read things there. Lasts until `disconnect_node` or this handle closes; a
    /// connection lost is dialed again. `Invalid` for a socket: a node is another node's client
    /// only as a client thing of it.
    pub async fn connect_node(&self, login: &NodeLogin) -> Result<()> {
        self.local("connect_node")?;
        let NodeLogin::Client { addr, secret } = login else { return Err(Error::Invalid("connect_node needs NodeLogin::Client".into())) };
        self.add_remote(addr.clone(), Some(secret.clone())).await.map(drop)
    }

    /// Moves where `thing` and what it holds are read and written, between this node and a node
    /// it is connected to (`connect_node`). At a node, they are read there and written there, and
    /// a write on one of them also held here through another thing read here or at a third node
    /// fails `Invalid`; this node keeps the copy it had and stops syncing `thing` once its own
    /// writes there reached another holder. Moving back here answers once this node's copy
    /// caught up with its connected holders; until then `thing` stays read at its node, and a
    /// call dropped before it answers leaves it so, syncing here too until a restart (moving it
    /// again ends that). `Invalid` for a node not connected, for the node thing (it always syncs
    /// here), or when `thing` moved away again before it caught up.
    pub async fn set_source(&self, thing: Tid, to: Source) -> Result<()> {
        self.local("set_source")?;
        let moving_back = self.locked(|l| -> Result<bool> {
            match &to {
                Source::Node(a) if !l.remotes.iter().any(|r| r.addr == *a) => Err(Error::Invalid(format!("not connected to {a} (connect_node)"))),
                // the node thing is this node's own: it always syncs here
                Source::Node(_) if thing == self.node() => Err(Error::Invalid("the node thing is never sourced at another node".into())),
                Source::Node(a) => {
                    l.unit_sources.insert(thing, a.clone());
                    l.moving_back.remove(&thing);
                    record(self, l)?;
                    // the sync set moved: sync steps now, as moving back does
                    l.handle(osis_sync::Input::Wrote);
                    Ok(false)
                }
                Source::Local if !l.unit_sources.contains_key(&thing) => Ok(false),
                Source::Local => {
                    // syncing here again, read at its node until it caught up
                    if l.moving_back.insert(thing) {
                        mirror(l)?;
                        l.handle(osis_sync::Input::Wrote);
                    }
                    Ok(true)
                }
            }
        })?;
        if !moving_back {
            return Ok(());
        }
        self.waiting(move |db| {
            db.locked(|l| -> Option<Result<()>> {
                if !l.unit_sources.contains_key(&thing) {
                    return Some(Ok(()));
                }
                if !l.moving_back.contains(&thing) {
                    return Some(Err(Error::Invalid(format!("{thing} moved away again before it caught up"))));
                }
                match l.engine().caught_up(&thing) {
                    Ok(false) => None,
                    Ok(true) => {
                        l.unit_sources.remove(&thing);
                        l.moving_back.remove(&thing);
                        Some(record(db, l))
                    }
                    Err(e) => Some(Err(e.into())),
                }
            })
        })
        .await
    }

    /// Ends the connection to the node at `addr`. `false`: no such connection.
    pub fn disconnect_node(&self, addr: &Address) -> Result<bool> {
        Ok(self.drop_remote(addr))
    }

    /// The things read at another node, with its address (`set_source`).
    pub fn sources(&self) -> BTreeMap<Tid, Address> {
        self.locked(|l| l.unit_sources.clone())
    }

    /// Reads the sync unit sources this store keeps (`Osis::start`).
    pub(crate) fn load_sources(&self) -> Result<()> {
        let rec = self.engine(|e| e.app_record(SOURCES))?;
        let Some(b) = rec else { return Ok(()) };
        let text = String::from_utf8(b).map_err(|_| Error::Storage("sources record".into()))?;
        let mut m = BTreeMap::new();
        for line in text.lines() {
            let (g, a) = line.split_once(' ').ok_or_else(|| Error::Storage("sources record".into()))?;
            let g = Tid::parse(g).map_err(|_| Error::Storage("sources record".into()))?;
            m.insert(g, a.parse::<Address>().map_err(|_| Error::Storage("sources record".into()))?);
        }
        let any = !m.is_empty();
        self.locked(|l| {
            l.unit_sources = m;
            mirror(l)
        })?;
        self.inner.has_sources.store(any, Ordering::Release);
        Ok(())
    }
}

/// The URL of the client socket of the store at `store`: a `unix://` path under
/// `$XDG_RUNTIME_DIR/osis/`, else `/tmp/osis-<uid>/` (made 0700 and checked), named by a hash
/// of the store's path. Where a node on that store listens for its own user's programs
/// (`Osis::listen`) and they find it (`NodeLogin::Socket`).
pub fn socket_url(store: &Path) -> Result<crate::Url> {
    let path = socket_path_under(std::env::var_os("XDG_RUNTIME_DIR").as_deref().map(Path::new), store)?;
    osis_transport::unix::url_of(&path).parse()
}

/// The socket path `socket_url` gives, under `runtime_dir` (`None`: `/tmp/osis-<uid>/`).
pub fn socket_path_under(runtime_dir: Option<&Path>, store: &Path) -> Result<std::path::PathBuf> {
    let uid = osis_transport::unix::own_uid().map_err(|e| Error::Storage(e.to_string()))?;
    let dir = match runtime_dir.filter(|d| !d.as_os_str().is_empty()) {
        Some(d) => d.join("osis"),
        None => std::path::PathBuf::from(format!("/tmp/osis-{uid}")),
    };
    socket_dir(&dir, uid)?;
    let abs = std::fs::canonicalize(store).or_else(|_| std::path::absolute(store)).map_err(|e| Error::Storage(e.to_string()))?;
    let h = osis_base::hash::hash(abs.as_os_str().as_encoded_bytes());
    let name: String = h.iter().take(8).map(|b| format!("{b:02x}")).collect();
    let sock = dir.join(format!("{name}.sock"));
    if sock.as_os_str().len() > osis_transport::unix::MAX_PATH {
        return Err(Error::Storage(format!("{}: too long a path for a socket", sock.display())));
    }
    Ok(sock)
}

/// Makes `dir` 0700 if missing, then checks it is a directory of `uid`'s, mode 0700, not a
/// symlink; refuses it otherwise (another user's or a planted directory).
pub fn socket_dir(dir: &Path, uid: u32) -> Result<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let mut b = std::fs::DirBuilder::new();
    b.mode(0o700);
    match b.create(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(Error::Storage(format!("{}: {e}", dir.display()))),
    }
    let m = std::fs::symlink_metadata(dir).map_err(|e| Error::Storage(format!("{}: {e}", dir.display())))?;
    if m.file_type().is_symlink() || !m.is_dir() || m.uid() != uid || m.mode() & 0o777 != 0o700 {
        return Err(Error::Storage(format!("{}: not a directory of this user's with mode 0700", dir.display())));
    }
    Ok(())
}
