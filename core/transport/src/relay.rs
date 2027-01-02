//! Relaying for others (spec/sync-transport.md §3, Relay wire): what a relay and its clients say on a stream, and the relay's side.

use crate::p2p::{SConn, Udp};
use crate::util::lock;
use crate::{Connection, Error, PublicKey, RecvStream, SendStream};
use std::collections::BTreeMap;
use std::future::Future;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

/// Relay stream kinds and answers (spec/sync-transport.md §3).
pub(crate) const REGISTER: u8 = 1;
pub(crate) const DIAL: u8 = 2;
pub(crate) const OK: u8 = 0;
const REFUSED: u8 = 1;
pub(crate) const UNKNOWN: u8 = 2;
pub(crate) const BUSY: u8 = 3;

/// An address on the relay wire: 16-byte IPv6 address (IPv4 as IPv4-mapped) || be16 port.
pub(crate) fn put_addr(out: &mut Vec<u8>, a: SocketAddr) {
    let ip = match a.ip() {
        IpAddr::V4(v4) => v4.to_ipv6_mapped(),
        IpAddr::V6(v6) => v6,
    };
    out.extend_from_slice(&ip.octets());
    out.extend_from_slice(&a.port().to_be_bytes());
}

async fn read_exact<R: RecvStream>(r: &mut R, buf: &mut [u8]) -> Result<(), Error> {
    let mut at = 0;
    while let Some(rest) = buf.get_mut(at..).filter(|b| !b.is_empty()) {
        match r.read(rest).await? {
            0 => return Err(Error::Closed),
            n => at += n,
        }
    }
    Ok(())
}

pub(crate) async fn read_u8<R: RecvStream>(r: &mut R) -> Result<u8, Error> {
    let mut b = [0u8; 1];
    read_exact(r, &mut b).await?;
    Ok(b[0])
}

pub(crate) async fn read_addr<R: RecvStream>(r: &mut R) -> Result<SocketAddr, Error> {
    let (mut ip, mut port) = ([0u8; 16], [0u8; 2]);
    read_exact(r, &mut ip).await?;
    read_exact(r, &mut port).await?;
    let ip = Ipv6Addr::from(ip);
    let ip = ip.to_ipv4_mapped().map_or(IpAddr::V6(ip), IpAddr::V4);
    Ok(SocketAddr::new(ip, u16::from_be_bytes(port)))
}

/// Per-source relaying rate, bytes per second (resource bound, provisional: forwarding past it
/// waits, so a source cannot take a relay's whole link; 0 is taken as 1; unbounded: one source
/// can). A source's burst is one second of it.
const RELAY_RATE: u64 = 1 << 20;
/// Relay connections at once (resource bound, provisional: past it the source holding the most
/// gives one up, `evict_for`, or the newcomer is refused; 0: relays nothing).
const RELAY_CONNS: usize = 1024;
/// Bytes a relay reads before forwarding, per direction of a forwarded stream (minor: memory per
/// stream against system calls per byte).
pub(crate) const COPY_BUF: usize = 16 * 1024;

/// Where a relay connection comes from: an IPv4 address (as IPv4-mapped IPv6), or the /64 of an
/// IPv6 address (the usual allocation to one site; minor: one having a larger prefix counts as
/// many sources). A relay shares its connection slots (`evict_for`) and its rate by it.
type Source = [u8; 16];

/// The source of a connection from `ip`.
fn ip_source(ip: IpAddr) -> Source {
    match ip {
        IpAddr::V4(v4) => v4.to_ipv6_mapped().octets(),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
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
fn evict_for<K: Ord + Copy>(held: &BTreeMap<K, usize>, new: &K) -> Option<K> {
    let (top, n) = held.iter().max_by_key(|(k, n)| (**n, **k))?;
    let mine = held.get(new).copied().unwrap_or(0);
    (*n >= mine.saturating_add(2)).then_some(*top)
}

// ---- relaying ----

/// Relaying for others (a node mode, off unless configured).
#[derive(Clone)]
pub struct RelayConfig {
    /// Which dialable keys may register: the node's co-readers by default, any when its user
    /// relays for strangers. Asked at registration and at each dial of the key (a key no longer
    /// allowed loses its registration), and by `P2p::recheck_relayed`. Dialers need no
    /// permission: they reach only registered keys.
    pub allow: Arc<dyn Fn(&PublicKey) -> bool + Send + Sync>,
    /// `RELAY_RATE`.
    pub rate: u64,
    /// `RELAY_CONNS`.
    pub max_conns: usize,
}

impl RelayConfig {
    pub fn new(allow: Arc<dyn Fn(&PublicKey) -> bool + Send + Sync>) -> RelayConfig {
        RelayConfig { allow, rate: RELAY_RATE, max_conns: RELAY_CONNS }
    }
}

/// Bytes a source may still send, in thousandths of a byte, and when that was reckoned.
struct Bucket {
    units: i128,
    at: u64,
}

struct RelayState<C> {
    next: u64,
    /// Relay connections by arrival: their source and handle.
    conns: BTreeMap<u64, (Source, C)>,
    /// Registered keys: the registering connection and its observed address.
    regs: BTreeMap<PublicKey, (u64, C, SocketAddr)>,
    buckets: BTreeMap<Source, Bucket>,
}

pub(crate) struct RelayServer<U: Udp> {
    udp: U,
    cfg: RelayConfig,
    st: Mutex<RelayState<SConn<U>>>,
}

impl<U: Udp> RelayServer<U> {
    pub fn new(udp: U, cfg: RelayConfig) -> RelayServer<U> {
        RelayServer { udp, cfg, st: Mutex::new(RelayState { next: 0, conns: BTreeMap::new(), regs: BTreeMap::new(), buckets: BTreeMap::new() }) }
    }

    /// The keys registered.
    pub fn keys(&self) -> Vec<PublicKey> {
        lock(&self.st).regs.keys().copied().collect()
    }

    /// Ends the registrations of keys `RelayConfig::allow` no longer allows.
    pub fn recheck(&self) {
        let regs: Vec<_> = lock(&self.st).regs.iter().map(|(k, (i, c, _))| (*k, *i, c.clone())).collect();
        for (k, i, c) in regs {
            if !(self.cfg.allow)(&k) {
                self.unregister(&k, i, &c);
            }
        }
    }

    /// Serves relay connection `c` from `from`, within `max_conns` (fair shares by source).
    pub fn serve(self: &Arc<Self>, c: SConn<U>, from: SocketAddr) {
        let src = ip_source(from.ip());
        let id = {
            let mut st = lock(&self.st);
            if st.conns.len() >= self.cfg.max_conns {
                let mut held: BTreeMap<Source, usize> = BTreeMap::new();
                for (s, _) in st.conns.values() {
                    *held.entry(*s).or_insert(0) += 1;
                }
                let Some(v) = evict_for(&held, &src) else {
                    drop(st);
                    c.close();
                    return;
                };
                // its registrations go as its serving loop ends, the connection closed
                let oldest = st.conns.iter().find(|(_, (s, _))| *s == v).map(|(i, _)| *i);
                if let Some((_, vc)) = oldest.and_then(|i| st.conns.remove(&i)) {
                    vc.close();
                }
            }
            st.next += 1;
            let id = st.next;
            st.conns.insert(id, (src, c.clone()));
            id
        };
        let me = self.clone();
        self.udp.spawn(async move {
            while let Ok((s, r)) = c.accept_stream().await {
                let (m, c2) = (me.clone(), c.clone());
                me.udp.spawn(async move { m.stream(id, c2, from, s, r).await });
            }
            let mut st = lock(&me.st);
            st.conns.remove(&id);
            st.regs.retain(|_, r| r.0 != id);
            if !st.conns.values().any(|(s, _)| *s == src) {
                st.buckets.remove(&src);
            }
        });
    }

    /// One relay stream: a registration or a dial.
    async fn stream(self: Arc<Self>, id: u64, c: SConn<U>, from: SocketAddr, mut s: <SConn<U> as Connection>::Send, mut r: <SConn<U> as Connection>::Recv) {
        match read_u8(&mut r).await {
            Ok(REGISTER) => {
                let key = c.peer_key();
                // a newer registration of the key replaces an older one
                let ok = (self.cfg.allow)(&key) && {
                    let mut st = lock(&self.st);
                    let live = st.conns.contains_key(&id);
                    if live {
                        st.regs.insert(key, (id, c.clone(), from));
                    }
                    live
                };
                if !ok {
                    let _ = s.write_all(&[REFUSED]).await;
                    let _ = s.finish().await;
                    return;
                }
                let mut msg = vec![OK];
                put_addr(&mut msg, from);
                // registered while the stream stays open
                if s.write_all(&msg).await.is_ok() {
                    let mut b = [0u8; 64];
                    while matches!(r.read(&mut b).await, Ok(n) if n > 0) {}
                }
                let mut st = lock(&self.st);
                if st.regs.get(&key).is_some_and(|e| e.0 == id) {
                    st.regs.remove(&key);
                }
            }
            Ok(DIAL) => {
                let mut key = [0u8; 32];
                if read_exact(&mut r, &mut key).await.is_err() {
                    return;
                }
                let reg = lock(&self.st).regs.get(&key).map(|(i, c, a)| (*i, c.clone(), *a));
                // a key no longer allowed loses its registration
                let reg = reg.filter(|(i, c, _)| {
                    let ok = (self.cfg.allow)(&key);
                    if !ok {
                        self.unregister(&key, *i, c);
                    }
                    ok
                });
                // never waits for the target: a stream it cannot open at once is busy
                let (answer, opened) = match reg {
                    None => (UNKNOWN, None),
                    Some((_, tc, at)) => match ready_now(tc.open_stream()) {
                        Some(Ok(o)) => (OK, Some((o, at))),
                        Some(Err(_)) => (UNKNOWN, None),
                        None => (BUSY, None),
                    },
                };
                let Some(((mut ts, tr), at)) = opened else {
                    let _ = s.write_all(&[answer]).await;
                    let _ = s.finish().await;
                    return;
                };
                // neither side learns the other's address here (the TLS exchange gives it)
                let mut msg = vec![OK];
                put_addr(&mut msg, from);
                // the target sees the stream at once (its first byte), so it can end silent ones
                if ts.write_all(&[DIAL]).await.is_err() || s.write_all(&msg).await.is_err() {
                    return;
                }
                tokio::join!(self.copy(r, ts, ip_source(from.ip())), self.copy(tr, s, ip_source(at.ip())));
            }
            _ => {}
        }
    }

    /// Forwards `from` to `to` until it ends, charging `src`.
    async fn copy(&self, mut from: impl RecvStream, mut to: impl SendStream, src: Source) {
        let mut buf = vec![0u8; COPY_BUF];
        loop {
            match from.read(&mut buf).await {
                Ok(0) => {
                    let _ = to.finish().await;
                    return;
                }
                Ok(n) => {
                    self.take(src, n).await;
                    let Some(b) = buf.get(..n) else { return };
                    if to.write_all(b).await.is_err() {
                        return;
                    }
                }
                Err(_) => return,
            }
        }
    }

    /// Ends the registration of `key` by connection `id`, and that connection.
    fn unregister(&self, key: &PublicKey, id: u64, c: &SConn<U>) {
        let mut st = lock(&self.st);
        if st.regs.get(key).is_some_and(|e| e.0 == id) {
            st.regs.remove(key);
        }
        st.conns.remove(&id);
        c.close();
    }

    /// Charges `n` bytes to `src`; waits while it is past its rate. Only a source holding a
    /// relay connection keeps a bucket (forwarding that outlives its connections is charged
    /// against a full one).
    async fn take(&self, src: Source, n: usize) {
        let wait = {
            let mut st = lock(&self.st);
            let now = self.udp.now_ms();
            let rate = i128::from(self.cfg.rate.max(1));
            let burst = rate.saturating_mul(1000);
            let mut b = st.buckets.remove(&src).unwrap_or(Bucket { units: burst, at: now });
            b.units = b.units.saturating_add(i128::from(now.saturating_sub(b.at)).saturating_mul(rate)).min(burst);
            b.at = now;
            b.units = b.units.saturating_sub((n as i128).saturating_mul(1000));
            let wait = if b.units < 0 { u64::try_from(b.units.saturating_neg() / rate + 1).unwrap_or(u64::MAX) } else { 0 };
            if st.conns.values().any(|(s, _)| *s == src) {
                st.buckets.insert(src, b);
            }
            wait
        };
        if wait > 0 {
            self.udp.sleep_ms(wait).await;
        }
    }
}

/// `f`'s output if it is ready when first polled.
fn ready_now<F: Future>(f: F) -> Option<F::Output> {
    let mut f = std::pin::pin!(f);
    match f.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(v) => Some(v),
        Poll::Pending => None,
    }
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
