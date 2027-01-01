//! osis-transport: `Transport`: confidential authenticated byte streams; QUIC (`quic`), P2P by dialable key with relaying and hole punching (`p2p`), LAN discovery (`lan`, run by `Transport::discover`), `Multi` (by scheme); `link` sessions for tokio drivers (`link`); the in-process test net (`mem`, `nat`, run by `Sched`) (spec/sync-transport.md §1).
//!
//! The boundary sync's driver uses: `Transport` (`dial`, `listen`, `discover`, `listen_all`) and
//! `Connection` (`peer_key`, `rank`, streams). Nothing above it names a transport or learns how a
//! peer is reached beyond a connection's `Rank`.
//! Layer 1 (notes/architecture.md). Notes: notes/networking.md (Implementation); P2P: notes/networking.md.
//!
//! Traits use `impl Future + Send` returns and no runtime types: `P2p` over `MemUdp` runs under
//! `Sched` without tokio; the QUIC transport needs a tokio runtime. Framing is proto's job.
#![forbid(unsafe_code)]

mod error;
pub mod link;
pub mod mem;
pub mod quic;
pub mod sched;
pub mod unix;
mod util;
pub mod manage;
pub mod multi;
pub mod nat;
pub mod p2p;

pub use error::Error;
pub use mem::{MemConn, MemRecv, MemSend, Net};
pub use sched::{Sched, Spawner};
pub use manage::Backoff;
pub use lan::{Discovery, Found, LanConfig};
pub use multi::{Multi, MultiConn, MultiListener, MultiRecv, MultiSend};
pub use link::{Link, LinkRx, LinkTx, Progress};
pub use quic::{Quic, QuicConn, QuicListener, QuicRecv, QuicSend, QuicSock, QuicUdp};
pub use nat::{Dep, MemLan, MemSock, MemUdp, Nat};
pub use p2p::{P2p, P2pConn, P2pListener, RelayConfig};
pub use unix::{Unix, UnixConn, UnixListener, UnixRecv, UnixSend};
pub mod lan;

use std::future::Future;

/// A transport key as everything but the handshake names it: the 32-byte hash of the public key
/// (spec/sync-transport.md §1).
pub type PublicKey = [u8; 32];

/// Where a relay connection comes from: an IPv4 address (as IPv4-mapped IPv6), or the /64 of an
/// IPv6 address (the usual allocation to one site; minor: one having a larger prefix counts as
/// many sources). A relay shares its connection slots (`evict_for`) and its rate by it.
pub type Source = [u8; 16];

/// The source of a connection from `ip`.
pub fn ip_source(ip: std::net::IpAddr) -> Source {
    match ip {
        std::net::IpAddr::V4(v4) => v4.to_ipv6_mapped().octets(),
        std::net::IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4.to_ipv6_mapped().octets(),
            None => {
                let mut s = [0u8; 16];
                if let (Some(d), Some(o)) = (s.get_mut(..8), v6.octets().get(..8)) {
                    d.copy_from_slice(o);
                }
                s
            }
        },
    }
}

/// Fair shares of a full set of connection slots, without a per-source number to pick: when a
/// connection from `new` arrives and every slot is taken (`held`: the slots per source), the
/// source holding the most gives one up if it holds at least two more than `new` (ties: the
/// greatest source); otherwise the newcomer is refused. Repeated, every source that keeps
/// connecting ends up with an equal share (max-min fairness), however many connections one
/// source opens.
pub fn evict_for<K: Ord + Copy>(held: &std::collections::BTreeMap<K, usize>, new: &K) -> Option<K> {
    let (top, n) = held.iter().max_by_key(|(k, n)| (**n, **k))?;
    let mine = held.get(new).copied().unwrap_or(0);
    (*n >= mine.saturating_add(2)).then_some(*top)
}

/// Who the peer of a connection is, as the transport type tells (notes/client-port.md §5): a
/// key it authenticated, or (a unix socket) the kernel's word for the peer's uid. Only `Unix`
/// reports `Unix`; no key value ever stands for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Peer {
    Key(PublicKey),
    Unix { uid: u32 },
}

/// A connection's route rank (spec/sync-transport.md §1): lower is better, the same at both
/// ends; all sync learns of how a peer is reached.
pub type Rank = u8;
/// A connection to a LAN listener (spec/sync-transport.md §4).
pub const RANK_LAN: Rank = 0;
/// Any other direct connection.
pub const RANK_DIRECT: Rank = 1;
/// A connection a relay carries (spec/sync-transport.md §3).
pub const RANK_RELAYED: Rank = 2;

/// Where to dial (spec/sync-transport.md §1): osis-base's one address type; the URL's scheme
/// picks the implementation.
pub use osis_base::Address;

/// Scheme of P2P addresses and their URLs (`p2p::items` reads one).
pub use osis_base::{PEER_SCHEME, peer_url};

/// The items of a `peer://` URL; none for another scheme.
pub fn peer_items(url: &str) -> Option<Vec<String>> {
    let rest = url.strip_prefix(PEER_SCHEME)?.strip_prefix("://")?;
    Some(rest.split(' ').filter(|r| !r.is_empty()).map(str::to_owned).collect())
}

/// URLs longer than `MAX_URL_BYTES` are refused (spec/wire.md §12).
pub(crate) fn check_url(url: &str) -> Result<(), Error> {
    if url.len() > osis_base::format::MAX_URL_BYTES { Err(Error::BadUrl(format!("{} bytes", url.len()))) } else { Ok(()) }
}

/// A listener's static secret: 32 seed bytes from which each transport derives its key pair.
/// Wiped on drop; `Debug` is redacted.
#[derive(Clone)]
pub struct StaticSecret(zeroize::Zeroizing<[u8; 32]>);

impl StaticSecret {
    pub fn from_bytes(b: [u8; 32]) -> Self {
        StaticSecret(zeroize::Zeroizing::new(b))
    }
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
    /// The key a listener (or a P2P registration) with this secret presents, on every transport but `Unix`:
    /// the ID of the ML-DSA-65 key with the secret as seed (spec/sync-transport.md §1).
    pub fn public_key(&self) -> PublicKey {
        quic::public_key(&self.0)
    }
}

impl core::fmt::Debug for StaticSecret {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("StaticSecret(..)")
    }
}

/// What to listen on: a URL (`quic://host:port`, `peer://ip:port`) and the static secret.
#[derive(Clone, Debug)]
pub struct ListenConfig {
    pub url: String,
    pub secret: StaticSecret,
}

/// Which IP addresses a dial may go to, by who gave the address (spec/sync-transport.md §1 Whose addresses).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Within {
    /// Any: its user configured it, or it was heard on the LAN.
    Anywhere,
    /// Global ones, and those of a private network (`lan::is_private`), a VPN's say: a link or locator its user redeems
    /// gave it.
    Private,
    /// Global ones alone (`lan::is_global`): another node gave it, unasked.
    Global,
}

impl Within {
    /// Invariant (security): nobody aims this node at itself, nor, but by a link its user redeems, at its private networks.
    /// So it is asked of the very address a packet goes to, after any lookup of a name.
    pub fn allows(self, ip: std::net::IpAddr) -> bool {
        match self {
            Within::Anywhere => true,
            Within::Private => lan::is_global(ip) || lan::is_private(ip),
            Within::Global => lan::is_global(ip),
        }
    }
}

/// Dials and listens. Dialing checks the peer's key against `Address::key` (spec/sync-transport.md §1)
/// and uses a fresh ephemeral key (and, for QUIC, UDP socket) of its own per connection.
pub trait Transport: Send + Sync + 'static {
    type Conn: Connection;
    type Listener: Listener<Conn = Self::Conn>;
    /// Dials `addr`, at an IP address only if `within` lets it.
    fn dial_within(&self, addr: &Address, within: Within) -> impl Future<Output = Result<Self::Conn, Error>> + Send;
    /// Dials an address of this node's own choosing.
    fn dial(&self, addr: &Address) -> impl Future<Output = Result<Self::Conn, Error>> + Send {
        self.dial_within(addr, Within::Anywhere)
    }
    fn listen(&self, cfg: ListenConfig) -> impl Future<Output = Result<Self::Listener, Error>> + Send;
    /// Starts discovery (spec/sync-transport.md §1; how is the transport's, configured when it
    /// is made: `P2p::lan`, spec/sync-transport.md §4): it hands up dial candidates and the
    /// connections its own listeners take, and starts afresh whenever the network may have
    /// changed or `Discovery::rejoin` asks. `me`: this node's dialable key, which its announcements
    /// show to who knows it. A transport with no discovery refuses.
    fn discover(&self, _me: PublicKey) -> impl Future<Output = Result<Discovery<Self::Conn>, Error>> + Send {
        async { Err(Error::Unreachable("no discovery on this transport".into())) }
    }
}

/// Listens at every URL of `urls` under one key (spec/sync-transport.md §5, One key): all or
/// none. `old` are the listeners a set held (none for a new set): a URL one of them is bound at
/// keeps it, moved to `secret` (`Listener::relisten`), so a key change never needs a socket
/// that its connections still hold; the rest of `old` close before any fresh listen. A URL that
/// cannot be listened on closes every listener here and is the error, naming it, so a failed
/// relisten is never an `Ok`. The listeners in `urls`' order.
pub async fn listen_all<T: Transport>(t: &T, mut old: Vec<T::Listener>, urls: &[String], secret: &StaticSecret) -> Result<Vec<T::Listener>, Error> {
    fn named(url: &str) -> impl FnOnce(Error) -> Error + '_ {
        move |e| Error::Listen(url.to_owned(), Box::new(e))
    }
    let mut out: Vec<Option<T::Listener>> = Vec::with_capacity(urls.len());
    for url in urls {
        let cfg = ListenConfig { url: url.clone(), secret: secret.clone() };
        let mut kept = None;
        for (i, l) in old.iter_mut().enumerate() {
            if l.relisten(&cfg).await.map_err(named(url))? {
                kept = Some(i);
                break;
            }
        }
        out.push(kept.map(|i| old.swap_remove(i)));
    }
    drop(old);
    for (slot, url) in out.iter_mut().zip(urls) {
        if slot.is_none() {
            *slot = Some(t.listen(ListenConfig { url: url.clone(), secret: secret.clone() }).await.map_err(named(url))?);
        }
    }
    Ok(out.into_iter().flatten().collect())
}

/// Incoming connections.
pub trait Listener: Send + 'static {
    type Conn: Connection;
    /// Next connection; `Err(Closed)` once the listener is closed.
    fn accept(&mut self) -> impl Future<Output = Result<Self::Conn, Error>> + Send;
    /// The address to dial this listener at (bound URL, public key).
    fn address(&self) -> Address;
    /// Listens at `cfg` on this listener's own socket when `cfg.url` names the socket it is
    /// bound to: under `cfg.secret` from now on, the connections it took going on (`true`).
    /// `false`: `cfg.url` names another socket, or this transport frees a listener's address the
    /// moment it closes, so a fresh `listen` takes it.
    fn relisten(&mut self, cfg: &ListenConfig) -> impl Future<Output = Result<bool, Error>> + Send;
    fn close(&self);
    /// `close` before the runtime goes: resolves once the peers of its connections were told.
    fn shutdown(&self) -> impl Future<Output = ()> + Send {
        self.close();
        std::future::ready(())
    }
}

/// An authenticated, confidential connection carrying ordered bidirectional streams.
/// Clones share the connection; it closes on `close` or when the last handle (streams included) drops.
pub trait Connection: Clone + Send + Sync + 'static {
    type Send: SendStream;
    type Recv: RecvStream;
    /// The key the transport authenticated for the peer: a listener's transport key, a dialer's
    /// per-connection ephemeral key (spec/wire.md §11.1).
    fn peer_key(&self) -> PublicKey;
    /// The peer as the transport type tells it: `Peer::Key(peer_key)` unless overridden.
    fn peer(&self) -> Peer {
        Peer::Key(self.peer_key())
    }
    /// The route rank (spec/sync-transport.md §1): both ends tell alike. `RANK_DIRECT` unless
    /// overridden.
    fn rank(&self) -> Rank {
        RANK_DIRECT
    }
    /// A new stream. The peer's `accept_stream` sees it once data (or finish) is sent on it.
    fn open_stream(&self) -> impl Future<Output = Result<(Self::Send, Self::Recv), Error>> + Send;
    fn accept_stream(&self) -> impl Future<Output = Result<(Self::Send, Self::Recv), Error>> + Send;
    /// Abrupt close: pending and later operations on both sides fail with `Closed`;
    /// data not yet read is lost. A graceful end finishes streams and waits for the peer first.
    fn close(&self);
    /// `close` before the runtime goes: resolves once the peer was told, and ends whatever shares its socket.
    fn shutdown(&self) -> impl Future<Output = ()> + Send {
        self.close();
        std::future::ready(())
    }
}

/// The sending half of a stream. Dropping it finishes the stream.
pub trait SendStream: Send + 'static {
    fn write_all(&mut self, buf: &[u8]) -> impl Future<Output = Result<(), Error>> + Send;
    /// End of stream: the peer reads `Ok(0)` after the data. Completes once the peer's transport
    /// has received everything (or stopped reading), so a `close` after it loses nothing of ours.
    /// Finishing twice is a no-op.
    fn finish(&mut self) -> impl Future<Output = Result<(), Error>> + Send;
}

/// The receiving half of a stream: bytes in order, `Ok(0)` after the peer finished.
pub trait RecvStream: Send + 'static {
    fn read(&mut self, buf: &mut [u8]) -> impl Future<Output = Result<usize, Error>> + Send;
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::collections::BTreeMap;

    // Relay policy: full slots go to the source holding the most only while it holds
    // two more than the newcomer's; repeated arrivals end in equal shares
    #[test]
    fn evict_for_shares_fairly() {
        let mut held: BTreeMap<u8, usize> = BTreeMap::from([(1, 8)]);
        let cap = 8;
        // sources 2, 3 and 4 keep arriving; 1 holds every slot at first
        for _ in 0..20 {
            for s in [2u8, 3, 4] {
                if held.values().sum::<usize>() >= cap {
                    match evict_for(&held, &s) {
                        Some(v) => *held.get_mut(&v).unwrap() -= 1,
                        None => continue,
                    }
                }
                *held.entry(s).or_insert(0) += 1;
            }
        }
        assert_eq!(held.values().sum::<usize>(), cap);
        assert!(held.values().all(|n| (2..=3).contains(n)), "{held:?}");
        // the source holding the most never gives one up to itself, nor at a difference of one
        assert_eq!(evict_for(&BTreeMap::from([(1u8, 5)]), &1), None);
        assert_eq!(evict_for(&BTreeMap::from([(1u8, 3), (2, 2)]), &2), None);
        assert_eq!(evict_for(&BTreeMap::from([(1u8, 3), (2, 1)]), &2), Some(1));
        assert_eq!(evict_for(&BTreeMap::<u8, usize>::new(), &1), None);
        // sources: an IPv4 address and its mapped form are one; an IPv6 /64 is one
        let v4 = ip_source("192.0.2.1".parse().unwrap());
        assert_eq!(v4, ip_source("::ffff:192.0.2.1".parse().unwrap()));
        assert_eq!(ip_source("2001:db8::1".parse().unwrap()), ip_source("2001:db8::ffff:2".parse().unwrap()));
        assert_ne!(ip_source("2001:db8::1".parse().unwrap()), ip_source("2001:db8:0:1::1".parse().unwrap()));
    }
}
