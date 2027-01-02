//! `P2p`: nodes dialed by dialable key (`peer://`, spec/sync-transport.md §3) over UDP sockets: direct
//! QUIC, relaying by any willing node, hole punching through the relay, switching to a direct
//! connection by reconnecting. Generic over the sockets (`Udp`, `Sock`): QUIC (`QuicUdp`) and
//! the in-process NAT model (`nat::MemUdp`), so the default tests run the same code through NATs.
//!
//! - **Listener**: one socket, bound at the URL's socket address, accepting QUIC connections
//!   with ALPN `osis` (sessions) and, when this transport relays, `osis-relay`. It registers at
//!   every relay its URL lists from that socket, so a relay sees the address its peers punch to.
//! - **Dial**: a fresh socket per dial and address family its items use. Every direct address of the URL and every relay is tried
//!   at once (dialing an address shows ours there: the caller chooses the URL); the first
//!   connection up is returned. A direct one that completes after a relayed
//!   one was returned, its stream opened, is parked and the relayed one closed: the caller dials
//!   again and gets the parked one (switching; sync reconciles after a reconnect).
//! - **Relayed connection**: one stream, end-to-end TLS 1.3 with raw keys (as `quic://`) over
//!   bytes the relay forwards; the relay sees addresses and volume, never keys or data. The relay
//!   tells neither side the other's address. After the TLS handshake each side sends its own
//!   observed address; the target punches and the dialer dials direct from the same socket.
//!   The stream: `relayed`. What is said to a relay, and the relay's side: `relay`.

use crate::backoff::Backoff;
use crate::lan::{Discovery, Found, Heard, Joined, LanConfig, LanSocket};
use crate::quic::{self, ALPN, IDLE_TIMEOUT, Limits, PinnedKey, SNI_NAME};
use crate::relay::{BUSY, DIAL, OK, REGISTER, RelayConfig, RelayServer, UNKNOWN, read_addr, read_u8};
use crate::relayed::{Relayed, TlsRecv, TlsSend, exchange, handshake, tls_stream};
use crate::util::{Bounded, Gate, lock, race};
use crate::{Address, Connection, Error, ListenConfig, Listener, PublicKey, RANK_DIRECT, RANK_LAN, RANK_RELAYED, Rank, RecvStream, SendStream, StaticSecret, Transport};
use std::collections::BTreeMap;
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

/// ALPN of relay connections (spec/sync-transport.md §3).
pub(crate) const RELAY_ALPN: &[u8] = b"osis-relay";
/// ALPN of sessions with a LAN listener, the only one it serves (spec/sync-transport.md §3, §4).
pub(crate) const LAN_ALPN: &[u8] = b"osis-lan";

/// Items of a `peer://` URL looked at (resource bound: a published URL cannot make a dialer
/// start more attempts; past it items are ignored; 0 would dial nothing).
const MAX_ITEMS: usize = 16;
/// A direct connection found after a relayed one was returned waits this long for the next dial
/// (minor: past it the next dial goes through a relay and punches again): QUIC's idle timeout.
const PARK_MS: u64 = IDLE_TIMEOUT.as_secs() * 1000;
/// Connections waiting for `accept` (resource bound: past it relayed ones wait, counted in
/// `MAX_FORWARDED`, each holding its own stream's window, and direct ones pause the socket's
/// accepting; 0: tokio refuses it; unbounded: queued connections without bound).
const ACCEPT_QUEUE: usize = 64;
/// Forwarded streams a listener holds that `accept` has not handed out (handshaking, or waiting
/// for room in its queue), over all its registrations (resource bound: past it the oldest is
/// ended, so streams a dialer opens and never uses cannot fill the relay's grant; 0: no relayed
/// connection could complete; unbounded: they could). As `quic`'s handshakes in progress.
pub const MAX_FORWARDED: usize = 1024;
/// Streams a registration lets its relay open at once (resource bound: past it the relay
/// answers busy; 0: no relayed connection; unbounded: a relay's streams cost the target memory
/// without bound). Twice `MAX_FORWARDED`: as many again for the relayed connections `accept` handed
/// out (past it the relay answers busy) and ended streams the relay has not yet
/// seen end.
pub const REG_STREAMS: u32 = 2 * MAX_FORWARDED as u32;
/// Receive window per stream of a registration's relay connection (resource bound against
/// throughput: a relayed session moves at most this per round trip on the relay's hop; 0:
/// nothing flows; unbounded: a relay makes its registrants buffer without bound). The
/// connection window is `REG_STREAMS` times it, so no stream's unread bytes hold another's.
const RELAY_STREAM_WINDOW: u32 = 64 * 1024;
/// The port a node's P2P listener takes when it is free, else any (minor: a fixed port keeps a
/// node's socket address across restarts; 0: a new port per run).
pub const PORT: u16 = 47381;

/// What a connection's dialer lets the other side do at once: open streams, and send per stream
/// and per connection without our reading. A relay forwards dials over a registration (a relay
/// connection dialed with a transport key: `REG_STREAMS`, each with its own `RELAY_STREAM_WINDOW`);
/// one dialed ephemerally (a dial through the relay, which opens its one stream itself) lets
/// the relay open none; otherwise as `quic://`.
pub(crate) fn dialer_limits(alpn: Alpn, registers: bool) -> Limits {
    match alpn {
        Alpn::Relay if registers => Limits { streams: REG_STREAMS, stream_window: RELAY_STREAM_WINDOW, conn_window: u64::from(REG_STREAMS) * u64::from(RELAY_STREAM_WINDOW) },
        Alpn::Relay => Limits { streams: 0, ..Limits::SESSIONS },
        Alpn::Osis | Alpn::Lan => Limits::SESSIONS,
    }
}

/// The protocol of a connection on a P2P socket. A dial for sessions (`Osis` or `Lan`) offers
/// both session protocols and the listener's choice tells its kind, so both ends rank the
/// connection alike (`Alpn::rank`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alpn {
    /// Sync sessions with any listener but a LAN one (`osis`).
    Osis,
    /// Sync sessions with a LAN listener (`osis-lan`).
    Lan,
    /// The relay protocol (`osis-relay`).
    Relay,
}

impl Alpn {
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Alpn::Osis => ALPN,
            Alpn::Lan => LAN_ALPN,
            Alpn::Relay => RELAY_ALPN,
        }
    }

    /// The protocol of ALPN `b`, if one of these.
    pub fn of(b: &[u8]) -> Option<Alpn> {
        [Alpn::Osis, Alpn::Lan, Alpn::Relay].into_iter().find(|a| a.bytes() == b)
    }

    /// What a dial for `self` offers: both session protocols, or the relay one.
    pub fn offer(self) -> &'static [&'static [u8]] {
        match self {
            Alpn::Osis | Alpn::Lan => &[ALPN, LAN_ALPN],
            Alpn::Relay => &[RELAY_ALPN],
        }
    }

    /// The route rank of a direct session of this protocol (spec/sync-transport.md §1).
    pub fn rank(self) -> Rank {
        if self == Alpn::Lan { RANK_LAN } else { RANK_DIRECT }
    }
}

/// Sockets, time and tasks for `P2p`.
pub trait Udp: Clone + Send + Sync + 'static {
    type Sock: Sock;
    /// A socket at `at` (port 0: any free one). With `secret` it accepts connections
    /// authenticating with that key (`osis`, `osis-relay`); without, it only dials.
    fn bind(&self, at: SocketAddr, secret: Option<&StaticSecret>) -> Result<Self::Sock, Error>;
    /// A LAN listener's socket at `at`: as `bind` with `secret`, serving `osis-lan` only.
    fn bind_lan(&self, at: SocketAddr, secret: &StaticSecret) -> Result<Self::Sock, Error>;
    fn now_ms(&self) -> u64;
    fn sleep_ms(&self, ms: u64) -> impl Future<Output = ()> + Send + 'static;
    fn spawn(&self, f: impl Future<Output = ()> + Send + 'static);
    /// 32 random bytes (an ephemeral key's seed).
    fn seed(&self) -> Result<[u8; 32], Error>;
    /// The LAN loop's announcement socket on this machine at `port`.
    fn lan(&self, port: u16) -> impl Future<Output = Result<Arc<dyn crate::lan::LanSocket>, Error>> + Send;
}

/// One UDP socket: dials and accepts QUIC connections from the same port, and punches.
pub trait Sock: Send + Sync + 'static {
    type Conn: Connection;
    fn local(&self) -> SocketAddr;
    /// A connection to `to` authenticating `key`, as `own`'s key or a fresh one, offering
    /// `alpn.offer()`, and the protocol the listener chose. Gives up as a QUIC handshake does
    /// (idle timeout).
    fn dial(&self, to: SocketAddr, key: PublicKey, own: Option<StaticSecret>, alpn: Alpn) -> impl Future<Output = Result<(Self::Conn, Alpn), Error>> + Send;
    /// The next connection that reached this socket, its protocol and where it came from.
    fn accept(&self) -> impl Future<Output = Result<(Self::Conn, Alpn, SocketAddr), Error>> + Send;
    /// Sends one datagram to `to` that no QUIC endpoint answers (`PUNCH`), so this socket's
    /// NAT lets `to`'s packets in.
    fn punch(&self, to: SocketAddr);
    /// A socket bound with a secret accepts under `secret` from now on; its connections go on.
    fn serve_as(&self, secret: &StaticSecret) -> Result<(), Error>;
    fn close(&self);
    /// `close`, resolving once the peers of its connections were told.
    fn shutdown(&self) -> impl Future<Output = ()> + Send {
        self.close();
        std::future::ready(())
    }
}

/// A punch's whole datagram: one byte, shorter than any QUIC packet, so a QUIC endpoint drops it
/// unanswered.
pub const PUNCH: [u8; 1] = [0];

/// Whether an address a relayed connection's peer sent (spec/sync-transport.md §3, hole punching) may be
/// punched to or dialed: a unicast address with a port, and global unless the relay `via` is not
/// (a relay on a LAN or loopback sees its peers there), loopback only by a relay on loopback. Anything else the peer chose would turn
/// this node's packets on a host it never meant to reach.
pub fn punchable(to: SocketAddr, via: SocketAddr) -> bool {
    let ip = to.ip().to_canonical();
    let broadcast = matches!(ip, IpAddr::V4(v) if v.is_broadcast());
    let unicast = !(ip.is_unspecified() || ip.is_multicast() || broadcast);
    let via = via.ip().to_canonical();
    unicast && to.port() != 0 && (crate::lan::is_global(ip) || !crate::lan::is_global(via)) && (!ip.is_loopback() || via.is_loopback())
}

pub(crate) type SConn<U> = <<U as Udp>::Sock as Sock>::Conn;

/// A relay in a `peer://` URL: a node's dialable key and its socket address, written
/// `<64 hex key>@<socket address>`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Relay {
    pub key: PublicKey,
    pub addr: SocketAddr,
}

impl Relay {
    pub fn item(&self) -> String {
        format!("{}@{}", osis_base::hex::encode(&self.key), self.addr)
    }

    /// `<key>@<socket address>`, the key as 64 lowercase hex digits (spec/sync-transport.md §3).
    pub fn parse(s: &str) -> Option<Relay> {
        let (k, a) = s.split_once('@')?;
        if !k.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)) {
            return None;
        }
        let key = osis_base::hex::decode(k)?.try_into().ok()?;
        Some(Relay { key, addr: a.parse().ok()? })
    }
}

/// What a `peer://` URL lists: the peer's socket addresses and its relays, in order; items of
/// other forms are skipped, and items past `MAX_ITEMS`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Items {
    pub direct: Vec<SocketAddr>,
    pub relays: Vec<Relay>,
}

pub fn items(url: &str) -> Result<Items, Error> {
    let list = crate::peer_items(url).ok_or_else(|| Error::BadUrl(url.to_owned()))?;
    let mut out = Items::default();
    for i in list.iter().take(MAX_ITEMS) {
        if let Ok(a) = i.parse::<SocketAddr>() {
            out.direct.push(a);
        } else if let Some(r) = Relay::parse(i) {
            out.relays.push(r);
        }
    }
    Ok(out)
}

/// What a node's `peer://` URL lists for its listener at `listener` (the listener's `peer://`
/// address, spec/sync-transport.md §3): each socket address it is bound to that `lan::is_global` passes, an unspecified IP
/// standing for `routes` of the families it serves (the routes' local addresses,
/// `lan::route_ips`; `[::]` serves both), then its relays. Another scheme lists nothing.
pub fn peer_url_items(listener: &str, routes: &[IpAddr]) -> Vec<String> {
    let Ok(it) = items(listener) else { return Vec::new() };
    let mut direct: Vec<SocketAddr> = Vec::new();
    for a in it.direct {
        let ips: Vec<IpAddr> = match a.ip() {
            IpAddr::V4(v) if v.is_unspecified() => routes.iter().filter(|r| r.is_ipv4()).copied().collect(),
            IpAddr::V6(v) if v.is_unspecified() => routes.to_vec(),
            ip => vec![ip],
        };
        for ip in ips.into_iter().filter(|ip| crate::lan::is_global(*ip)) {
            let s = SocketAddr::new(ip, a.port());
            if !direct.contains(&s) {
                direct.push(s);
            }
        }
    }
    direct.iter().map(SocketAddr::to_string).chain(it.relays.iter().map(Relay::item)).collect()
}

/// A P2P connection: direct (its rank: `RANK_LAN` to or from a LAN listener, else
/// `RANK_DIRECT`), or through a relay.
pub enum P2pConn<C: Connection> {
    Direct(C, Rank),
    Relayed(Arc<Relayed<C>>),
}

impl<C: Connection> Clone for P2pConn<C> {
    fn clone(&self) -> Self {
        match self {
            P2pConn::Direct(c, r) => P2pConn::Direct(c.clone(), *r),
            P2pConn::Relayed(r) => P2pConn::Relayed(r.clone()),
        }
    }
}

pub enum P2pSend<C: Connection> {
    Direct(C::Send),
    Relayed(TlsSend<C::Send>),
}

pub enum P2pRecv<C: Connection> {
    Direct(C::Recv),
    Relayed(TlsRecv<C::Recv>),
}

impl<C: Connection> Connection for P2pConn<C> {
    type Send = P2pSend<C>;
    type Recv = P2pRecv<C>;

    fn peer_key(&self) -> PublicKey {
        match self {
            P2pConn::Direct(c, _) => c.peer_key(),
            P2pConn::Relayed(r) => r.peer,
        }
    }

    fn rank(&self) -> Rank {
        match self {
            P2pConn::Direct(_, r) => *r,
            P2pConn::Relayed(_) => RANK_RELAYED,
        }
    }

    /// A relayed connection carries one stream, which its dialer opens.
    async fn open_stream(&self) -> Result<(P2pSend<C>, P2pRecv<C>), Error> {
        match self {
            P2pConn::Direct(c, _) => c.open_stream().await.map(|(s, r)| (P2pSend::Direct(s), P2pRecv::Direct(r))),
            P2pConn::Relayed(r) if r.gate.is_closed() => Err(Error::Closed),
            P2pConn::Relayed(r) => match lock(&r.stream).take().filter(|_| r.dialer) {
                Some((s, rx)) => Ok((P2pSend::Relayed(s), P2pRecv::Relayed(rx))),
                None => Err(Error::Protocol("a relayed connection carries one stream".into())),
            },
        }
    }

    async fn accept_stream(&self) -> Result<(P2pSend<C>, P2pRecv<C>), Error> {
        match self {
            P2pConn::Direct(c, _) => c.accept_stream().await.map(|(s, r)| (P2pSend::Direct(s), P2pRecv::Direct(r))),
            P2pConn::Relayed(r) => {
                let taken = if r.dialer { None } else { lock(&r.stream).take() };
                match taken {
                    Some((s, rx)) if !r.gate.is_closed() => Ok((P2pSend::Relayed(s), P2pRecv::Relayed(rx))),
                    _ => {
                        r.gate.closed().await;
                        Err(Error::Closed)
                    }
                }
            }
        }
    }

    fn close(&self) {
        match self {
            P2pConn::Direct(c, _) => c.close(),
            P2pConn::Relayed(r) => r.close(),
        }
    }

    /// A relayed one's listener has its relay told as its registration closes (`P2pListener`).
    async fn shutdown(&self) {
        match self {
            P2pConn::Direct(c, _) => c.shutdown().await,
            P2pConn::Relayed(r) => {
                r.close();
                if let Some(c) = &r.under {
                    c.shutdown().await;
                }
            }
        }
    }
}

impl<C: Connection> SendStream for P2pSend<C> {
    async fn write_all(&mut self, buf: &[u8]) -> Result<(), Error> {
        match self {
            P2pSend::Direct(s) => s.write_all(buf).await,
            P2pSend::Relayed(s) => s.write_all(buf).await,
        }
    }

    async fn finish(&mut self) -> Result<(), Error> {
        match self {
            P2pSend::Direct(s) => s.finish().await,
            P2pSend::Relayed(s) => s.finish().await,
        }
    }
}

impl<C: Connection> RecvStream for P2pRecv<C> {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, Error> {
        match self {
            P2pRecv::Direct(r) => r.read(buf).await,
            P2pRecv::Relayed(r) => r.read(buf).await,
        }
    }
}

/// Parked direct connections by peer key, with their rank.
struct Parked<C> {
    next: u64,
    conns: BTreeMap<PublicKey, (u64, C, Rank)>,
}

/// The P2P transport over `U`'s sockets (module comment).
#[derive(Clone)]
pub struct P2p<U: Udp> {
    udp: U,
    relay: Option<Arc<RelayServer<U>>>,
    parked: Arc<Mutex<Parked<SConn<U>>>>,
    /// How `discover` runs.
    lan: LanConfig,
}

impl<U: Udp> P2p<U> {
    pub fn new(udp: U) -> P2p<U> {
        P2p { udp, relay: None, parked: Arc::new(Mutex::new(Parked { next: 0, conns: BTreeMap::new() })), lan: LanConfig::default() }
    }

    /// Its LAN discovery (`Transport::discover`) runs by `cfg` (default: `LanConfig::default`).
    pub fn lan(mut self, cfg: LanConfig) -> P2p<U> {
        self.lan = cfg;
        self
    }

    /// Its listeners also relay, by `cfg`.
    pub fn relaying(mut self, cfg: RelayConfig) -> P2p<U> {
        self.relay = Some(Arc::new(RelayServer::new(self.udp.clone(), cfg)));
        self
    }

    /// Keys registered here as a relay.
    pub fn relayed_keys(&self) -> Vec<PublicKey> {
        self.relay.as_ref().map(|r| r.keys()).unwrap_or_default()
    }

    /// Ends the registrations here of keys `RelayConfig::allow` no longer allows (call when
    /// its answer may have changed).
    pub fn recheck_relayed(&self) {
        if let Some(r) = &self.relay {
            r.recheck();
        }
    }

    fn park(&self, tag: PublicKey, c: SConn<U>, rank: Rank) {
        let id = {
            let mut p = lock(&self.parked);
            p.next += 1;
            let id = p.next;
            if let Some((_, old, _)) = p.conns.insert(tag, (id, c, rank)) {
                old.close();
            }
            id
        };
        let (parked, sleep) = (self.parked.clone(), self.udp.sleep_ms(PARK_MS));
        self.udp.spawn(async move {
            sleep.await;
            let gone = {
                let mut p = lock(&parked);
                match p.conns.get(&tag) {
                    Some((i, ..)) if *i == id => p.conns.remove(&tag),
                    _ => None,
                }
            };
            if let Some((_, c, _)) = gone {
                c.close();
            }
        });
    }
}

/// A direct attempt from `sock` to `to`, ranked by the session protocol the listener chose; its
/// result goes to `tx`.
fn direct<U: Udp>(udp: &U, sock: &Arc<U::Sock>, to: SocketAddr, key: PublicKey, tx: mpsc::UnboundedSender<Result<P2pConn<SConn<U>>, Error>>) {
    let s = sock.clone();
    udp.spawn(async move {
        let _ = tx.send(s.dial(to, key, None, Alpn::Osis).await.and_then(|(c, a)| session(c, a)));
    });
}

/// A direct connection of session protocol `a`, ranked by it; another protocol is refused.
fn session<C: Connection>(c: C, a: Alpn) -> Result<P2pConn<C>, Error> {
    match a {
        Alpn::Osis | Alpn::Lan => Ok(P2pConn::Direct(c, a.rank())),
        Alpn::Relay => {
            c.close();
            Err(Error::Protocol("not a session".into()))
        }
    }
}

/// An attempt through `relay`: ask it for a stream to `key`, run TLS over the stream, exchange
/// addresses and dial the peer's from the same socket (the peer punches back). Ends early once
/// `stop` closes or the dial is no longer waited for.
async fn relayed<U: Udp>(udp: U, sock: Arc<U::Sock>, relay: Relay, key: PublicKey, tx: mpsc::UnboundedSender<Result<P2pConn<SConn<U>>, Error>>, stop: Arc<Gate>) {
    let work = async {
        // a relay that is another node says nothing of the peer
        let (rc, _) = sock.dial(relay.addr, relay.key, None, Alpn::Relay).await.map_err(|e| Error::Unreachable(format!("relay {}: {e}", relay.addr)))?;
        let (mut s, mut r) = rc.open_stream().await?;
        let mut req = vec![DIAL];
        req.extend_from_slice(&key);
        s.write_all(&req).await?;
        match read_u8(&mut r).await? {
            OK => {}
            UNKNOWN => return Err(Error::Unreachable(format!("{}: not registered at relay {}", osis_base::hex::encode(&key), relay.addr))),
            BUSY => return Err(Error::Unreachable(format!("relay {}: {} busy", relay.addr, osis_base::hex::encode(&key)))),
            _ => return Err(Error::Unreachable(format!("relay {} refused", relay.addr))),
        }
        let seen = read_addr(&mut r).await?;
        let seed = zeroize::Zeroizing::new(udp.seed()?);
        let pin = PinnedKey::new(key);
        let cfg = Arc::new(quic::client_tls(quic::keypair(&seed)?.1, pin.clone(), &[ALPN])?);
        let name = rustls::pki_types::ServerName::try_from(SNI_NAME).map_err(|e| Error::Io(e.to_string()))?;
        let mut tls = rustls::Connection::Client(rustls::ClientConnection::new(cfg, name).map_err(|e| Error::Io(e.to_string()))?);
        tls.set_buffer_limit(None);
        let raw = match handshake(&mut tls, &mut s, &mut r).await {
            Err(_) if pin.mismatched() => return Err(Error::KeyMismatch),
            x => x?,
        };
        let (mut ts, mut tr) = tls_stream(tls, s, r, raw);
        let theirs = exchange(&mut ts, &mut tr, seen).await?;
        if punchable(theirs, relay.addr) {
            direct(&udp, &sock, theirs, key, tx.clone());
        }
        Ok(P2pConn::Relayed(Arc::new(Relayed::new(key, true, (ts, tr), Some(rc)))))
    };
    let r = tokio::select! {
        biased;
        _ = stop.closed() => return,
        _ = tx.closed() => return,
        r = work => r,
    };
    let _ = tx.send(r);
}

/// A listener's registration at one relay, renewed (with backoff) whenever it ends.
struct Registration<U: Udp> {
    udp: U,
    sock: Arc<U::Sock>,
    relay: Relay,
    secret: StaticSecret,
    tx: mpsc::Sender<P2pConn<SConn<U>>>,
    observed: Arc<Mutex<BTreeMap<Relay, SocketAddr>>>,
    fwd: Arc<Bounded>,
}

impl<U: Udp> Registration<U> {
    async fn run(self, stop: Arc<Gate>) {
        let seed = self.udp.seed().unwrap_or_default();
        let mut backoff = Backoff::new(u64::from_le_bytes([seed[0], seed[1], seed[2], seed[3], seed[4], seed[5], seed[6], seed[7]]));
        while !stop.is_closed() {
            let _ = race(&stop, self.once(&mut backoff)).await;
            lock(&self.observed).remove(&self.relay);
            let sleep = self.udp.sleep_ms(backoff.next_delay_ms());
            let _ = race(&stop, async {
                sleep.await;
                Ok(())
            })
            .await;
        }
    }

    /// Registers, then hands over the streams the relay forwards until the registration ends.
    async fn once(&self, backoff: &mut Backoff) -> Result<(), Error> {
        let (c, _) = self.sock.dial(self.relay.addr, self.relay.key, Some(self.secret.clone()), Alpn::Relay).await?;
        let (mut s, mut r) = c.open_stream().await?;
        s.write_all(&[REGISTER]).await?;
        if read_u8(&mut r).await? != OK {
            return Err(Error::Unreachable(format!("relay {} refused the registration", self.relay.addr)));
        }
        let at = read_addr(&mut r).await?;
        lock(&self.observed).insert(self.relay.clone(), at);
        backoff.reset();
        let held = async {
            let mut b = [0u8; 64];
            while r.read(&mut b).await? > 0 {}
            Ok::<(), Error>(())
        };
        let incoming = async {
            loop {
                match c.accept_stream().await {
                    Ok((bs, br)) => {
                        self.udp.spawn(incoming::<U>(self.sock.clone(), self.secret.clone(), self.relay.addr, at, (bs, br), self.tx.clone(), self.fwd.clone()));
                    }
                    Err(e) => return Err::<(), Error>(e),
                }
            }
        };
        let res = tokio::select! {
            biased;
            r = held => r,
            r = incoming => r,
        };
        c.close();
        drop(s);
        res
    }
}

/// A stream the relay at `via` forwarded: serve TLS over it, exchange addresses (ours `at`, as
/// that relay sees it) and punch to the dialer's if `punchable`, then queue the connection for
/// `accept`. Counted in `fwd` until queued, which may end it first.
async fn incoming<U: Udp>(sock: Arc<U::Sock>, secret: StaticSecret, via: SocketAddr, at: SocketAddr, (mut s, mut r): (<SConn<U> as Connection>::Send, <SConn<U> as Connection>::Recv), tx: mpsc::Sender<P2pConn<SConn<U>>>, fwd: Arc<Bounded>) {
    let (id, gate) = fwd.start();
    let serve = async {
        if read_u8(&mut r).await? != DIAL {
            return Err(Error::Protocol("not a forwarded dial".into()));
        }
        let cfg = Arc::new(quic::server_tls(quic::keypair(secret.as_bytes())?.1, &[ALPN])?);
        let mut tls = rustls::Connection::Server(rustls::ServerConnection::new(cfg).map_err(|e| Error::Io(e.to_string()))?);
        tls.set_buffer_limit(None);
        let raw = handshake(&mut tls, &mut s, &mut r).await?;
        let peer = tls.peer_certificates().and_then(|c| c.first()).and_then(|d| quic::key_of_spki(d.as_ref())).ok_or_else(|| Error::Protocol("no client key".into()))?;
        let (mut ts, mut tr) = tls_stream(tls, s, r, raw);
        let theirs = exchange(&mut ts, &mut tr, at).await?;
        if punchable(theirs, via) {
            sock.punch(theirs);
        }
        let c = Relayed::<SConn<U>>::new(peer, false, (ts, tr), None);
        tx.send(P2pConn::Relayed(Arc::new(c))).await.map_err(|_| Error::Closed)
    };
    let _ = race(&gate, serve).await;
    fwd.end(id);
}

impl<U: Udp> Transport for P2p<U> {
    type Conn = P2pConn<SConn<U>>;
    type Listener = P2pListener<U>;

    async fn dial_within(&self, addr: &Address, within: crate::Within) -> Result<Self::Conn, Error> {
        let tag = addr.key;
        if let Some((_, c, rank)) = lock(&self.parked).conns.remove(&tag) {
            return Ok(P2pConn::Direct(c, rank));
        }
        // (a peer's address learned through a relay is judged by `punchable`, which goes no further than the relay allowed here)
        let mut it = items(&addr.url)?;
        it.direct.retain(|a| within.allows(a.ip()));
        it.relays.retain(|r| within.allows(r.addr.ip()));
        if it.direct.is_empty() && it.relays.is_empty() {
            return Err(Error::Unreachable(addr.url.clone()));
        }
        // a socket per address family the items use (a socket reaches its own family only); an
        // item whose family cannot bind fails alone
        type Slot<S> = Option<Result<Arc<S>, Error>>;
        let (mut v4, mut v6): (Slot<U::Sock>, Slot<U::Sock>) = (None, None);
        let mut sock_for = |to: SocketAddr| {
            let (slot, any): (_, IpAddr) = if to.is_ipv4() { (&mut v4, Ipv4Addr::UNSPECIFIED.into()) } else { (&mut v6, Ipv6Addr::UNSPECIFIED.into()) };
            slot.get_or_insert_with(|| self.udp.bind(SocketAddr::new(any, 0), None).map(Arc::new)).clone()
        };
        let (tx, mut rx) = mpsc::unbounded_channel();
        let stop = Arc::new(Gate::default());
        for d in it.direct {
            match sock_for(d) {
                Ok(sock) => direct(&self.udp, &sock, d, addr.key, tx.clone()),
                Err(e) => drop(tx.send(Err(e))),
            }
        }
        for r in it.relays {
            match sock_for(r.addr) {
                Ok(sock) => self.udp.spawn(relayed(self.udp.clone(), sock, r, addr.key, tx.clone(), stop.clone())),
                Err(e) => drop(tx.send(Err(e))),
            }
        }
        drop(tx);
        let mut err = Error::Unreachable(addr.url.clone());
        let first = loop {
            match rx.recv().await {
                Some(Ok(c)) => break c,
                Some(Err(e)) => {
                    if err != Error::KeyMismatch {
                        err = e;
                    }
                }
                None => return Err(err),
            }
        };
        // relayed attempts end; direct ones run on: one completing replaces a relayed connection
        stop.close();
        let me = self.clone();
        let mut relayed = match &first {
            P2pConn::Relayed(r) => Some(Arc::downgrade(r)),
            P2pConn::Direct(..) => None,
        };
        self.udp.spawn(async move {
            while let Some(r) = rx.recv().await {
                let Ok(c) = r else { continue };
                // the relayed connection returned, while its user holds it open with its stream
                // opened (`open_stream` right after `dial` must not fail: closed before that, the
                // caller would take a switch for a failed dial and wait out its retry pause)
                let rel = relayed.as_ref().and_then(std::sync::Weak::upgrade).filter(|r| !r.gate.is_closed() && lock(&r.stream).is_none());
                match (c, rel) {
                    (P2pConn::Direct(d, rank), Some(rel)) => {
                        relayed = None;
                        me.park(tag, d, rank);
                        rel.close();
                    }
                    (c, _) => c.close(),
                }
            }
        });
        Ok(first)
    }

    async fn listen(&self, cfg: ListenConfig) -> Result<P2pListener<U>, Error> {
        self.listen_on(cfg, false)
    }

    fn discover(&self, me: PublicKey) -> impl Future<Output = Result<Discovery<Self::Conn>, Error>> + Send {
        self.discover_as(me, |c| c)
    }
}

impl<U: Udp> P2p<U> {
    /// A listener (`Transport::listen`); `lan`: a LAN listener's, serving `osis-lan` only.
    fn listen_on(&self, cfg: ListenConfig, lan: bool) -> Result<P2pListener<U>, Error> {
        let it = items(&cfg.url)?;
        let [bind] = it.direct.as_slice() else { return Err(Error::BadUrl(format!("{}: one socket address to bind", cfg.url))) };
        let sock = Arc::new(if lan { self.udp.bind_lan(*bind, &cfg.secret)? } else { self.udp.bind(*bind, Some(&cfg.secret))? });
        let (tx, rx) = mpsc::channel(ACCEPT_QUEUE);
        let (s2, tx2, relay) = (sock.clone(), tx.clone(), self.relay.clone());
        self.udp.spawn(async move {
            loop {
                match s2.accept().await {
                    Ok((c, a @ (Alpn::Osis | Alpn::Lan), _)) => {
                        if tx2.send(P2pConn::Direct(c, a.rank())).await.is_err() {
                            return;
                        }
                    }
                    Ok((c, Alpn::Relay, from)) => match &relay {
                        Some(r) => r.serve(c, from),
                        None => c.close(),
                    },
                    Err(_) => return,
                }
            }
        });
        let addr = Address { url: String::new(), key: cfg.secret.public_key() };
        let mut l = P2pListener { rx, addr, stop: Arc::default(), sock, observed: Arc::default(), udp: self.udp.clone(), tx: tx.downgrade(), fwd: Arc::new(Bounded::new(MAX_FORWARDED)) };
        l.register(it.relays, &cfg.secret, &tx);
        Ok(l)
    }

    /// One LAN join (spec/sync-transport.md §4): a fresh key and a LAN listener at the first of
    /// `self.lan.listen` that binds (else the last URL's error), and its state in `joined`
    /// (nothing heard yet; no own key when it failed).
    fn join(&self, dialable: &PublicKey, joined: &Mutex<Joined>) -> Result<P2pListener<U>, Error> {
        let cap = self.lan.recent();
        *lock(joined) = Joined::new(None, cap);
        let secret = StaticSecret::from_bytes(self.udp.seed()?);
        let mut err = Error::BadUrl("no LAN listen URL".into());
        for url in &self.lan.listen {
            match self.listen_on(ListenConfig { url: url.clone(), secret: secret.clone() }, true) {
                Ok(l) => {
                    *lock(joined) = Joined::new(Some((*dialable, l.addr.key, l.sock.local().port())), cap);
                    return Ok(l);
                }
                Err(e) => err = e,
            }
        }
        Err(err)
    }

    /// `Transport::discover`, its connections as `wrap` makes them (`Multi`'s own type). Two
    /// tasks: one hears announcements, answers them and hands answers up to dial, `pace_ms` apart; one
    /// runs the joins, each announcing `1 + repeats` times and handing up its listener's
    /// connections until the next join. A join is asked for by `Discovery::rejoin` (calls while
    /// one is pending make one) or a network change.
    pub(crate) async fn discover_as<C: Send + 'static>(&self, dialable: PublicKey, wrap: fn(P2pConn<SConn<U>>) -> C) -> Result<Discovery<C>, Error> {
        let sock = self.udp.lan(self.lan.port).await?;
        let joined = Arc::new(Mutex::new(Joined::default()));
        let first = self.join(&dialable, &joined)?;
        let (tx, rx) = mpsc::channel(ACCEPT_QUEUE);
        let rejoin = Arc::new(tokio::sync::Notify::new());
        let stop = Arc::new(Gate::default());
        let (udp, s, t, st, j) = (self.udp.clone(), sock.clone(), tx.clone(), stop.clone(), joined.clone());
        let pace = self.lan.pace_ms;
        self.udp.spawn(async move {
            loop {
                let heard = tokio::select! {
                    h = s.recv() => h,
                    () = st.closed() => return,
                };
                // an error is the moment's, never the socket's end
                let Ok((a, from)) = heard else {
                    udp.sleep_ms(crate::lan::JOIN_GAP_MS).await;
                    continue;
                };
                let Heard { answer, dial } = lock(&j).heard(&a, from);
                let acts = answer.is_some() || dial.is_some();
                if let Some(a) = answer {
                    let _ = s.announce(&a, from).await;
                }
                if let Some((addr, tag)) = dial
                    && t.send(Found::Dial(addr, tag)).await.is_err()
                {
                    return;
                }
                if acts {
                    udp.sleep_ms(pace).await;
                }
            }
        });
        let (me, again) = (self.clone(), rejoin.clone());
        let st = stop.clone();
        self.udp.spawn(async move {
            let mut listener = Some(first);
            loop {
                let ended = Arc::new(Gate::default());
                if let Some(l) = listener.take() {
                    me.udp.spawn(announce(me.udp.clone(), sock.clone(), me.lan.clone(), announcement(&l), ended.clone()));
                    me.udp.spawn(hand_up(l, tx.clone(), wrap, ended.clone()));
                }
                tokio::select! {
                    () = st.closed() => {}
                    () = again.notified() => {}
                    Ok(()) = sock.changed() => {}
                }
                ended.close();
                if st.is_closed() {
                    return;
                }
                listener = me.join(&dialable, &joined).ok();
            }
        });
        Ok(Discovery { rx, rejoin, stop })
    }
}

/// The announcement of listener `l` to all: its key and its socket's port (one socket serves both
/// families, so the port is the same on each).
fn announcement<U: Udp>(l: &P2pListener<U>) -> crate::lan::Announce {
    crate::lan::Announce { key: l.addr.key, tag: crate::lan::TO_ALL, port: l.sock.local().port() }
}

/// A join's announcements: at once, then `cfg.repeats` more `cfg.gap_ms` apart, to every target
/// (an IPv6 one only when the socket has IPv6), until `ended`. A failed send is skipped.
async fn announce<U: Udp>(udp: U, sock: Arc<dyn LanSocket>, cfg: LanConfig, a: crate::lan::Announce, ended: Arc<Gate>) {
    for i in 0..=cfg.repeats {
        if i > 0 {
            tokio::select! {
                () = udp.sleep_ms(cfg.gap_ms) => {}
                () = ended.closed() => return,
            }
        }
        if ended.is_closed() {
            return;
        }
        for to in cfg.to.iter().filter(|t| t.is_ipv4() || sock.has_v6()) {
            let _ = sock.announce(&a, *to).await;
        }
    }
}

/// Hands up a join's listener's connections until `ended`, then drops (closes) it.
async fn hand_up<U: Udp, C>(mut l: P2pListener<U>, tx: mpsc::Sender<Found<C>>, wrap: fn(P2pConn<SConn<U>>) -> C, ended: Arc<Gate>) {
    let key = l.addr.key;
    loop {
        let c = tokio::select! {
            c = l.accept() => c,
            () = ended.closed() => return,
        };
        let Ok(c) = c else { return };
        if tx.send(Found::Conn(wrap(c), key)).await.is_err() {
            return;
        }
    }
}

/// A P2P listener (`peer://<socket address> <relays>...`): its address lists the bound socket
/// and the relays it registers at.
pub struct P2pListener<U: Udp> {
    rx: mpsc::Receiver<P2pConn<SConn<U>>>,
    addr: Address,
    /// Ends its registrations.
    stop: Arc<Gate>,
    sock: Arc<U::Sock>,
    observed: Arc<Mutex<BTreeMap<Relay, SocketAddr>>>,
    udp: U,
    /// What its registrations queue to (weak: `accept` ends once the socket and they are gone).
    tx: mpsc::WeakSender<P2pConn<SConn<U>>>,
    fwd: Arc<Bounded>,
}

impl<U: Udp> P2pListener<U> {
    /// Registers at each of `relays` under `secret` (spec/sync-transport.md §3), each relay's
    /// observed address in a fresh map; its address lists them.
    fn register(&mut self, relays: Vec<Relay>, secret: &StaticSecret, tx: &mpsc::Sender<P2pConn<SConn<U>>>) {
        let mut list = vec![self.sock.local().to_string()];
        self.observed = Arc::new(Mutex::new(BTreeMap::new()));
        for r in relays {
            list.push(r.item());
            let reg = Registration { udp: self.udp.clone(), sock: self.sock.clone(), relay: r, secret: secret.clone(), tx: tx.clone(), observed: self.observed.clone(), fwd: self.fwd.clone() };
            self.udp.spawn(reg.run(self.stop.clone()));
        }
        self.addr = Address { url: crate::peer_url(&list), key: secret.public_key() };
    }

    /// This socket's address as each relay it is registered at sees it.
    pub fn observed(&self) -> Vec<(Relay, SocketAddr)> {
        lock(&self.observed).iter().map(|(r, a)| (r.clone(), *a)).collect()
    }
}

impl<U: Udp> Listener for P2pListener<U> {
    type Conn = P2pConn<SConn<U>>;

    async fn accept(&mut self) -> Result<Self::Conn, Error> {
        self.rx.recv().await.ok_or(Error::Closed)
    }

    fn address(&self) -> Address {
        self.addr.clone()
    }

    /// Its socket accepts under the new key and its registrations start again under it, at
    /// `cfg`'s relays.
    async fn relisten(&mut self, cfg: &ListenConfig) -> Result<bool, Error> {
        let it = items(&cfg.url)?;
        if it.direct != [self.sock.local()] {
            return Ok(false);
        }
        let tx = self.tx.upgrade().ok_or(Error::Closed)?;
        self.sock.serve_as(&cfg.secret)?;
        self.stop.close();
        self.stop = Arc::new(Gate::default());
        self.register(it.relays, &cfg.secret, &tx);
        Ok(true)
    }

    fn close(&self) {
        self.stop.close();
        self.sock.close();
    }

    async fn shutdown(&self) {
        self.stop.close();
        self.sock.shutdown().await;
    }
}

impl<U: Udp> Drop for P2pListener<U> {
    fn drop(&mut self) {
        self.close();
    }
}
