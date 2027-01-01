//! QUIC transport on localhost (by hand: touches the network). spec/sync-transport.md §2.
//! Run: `cargo test -p osis-transport --test it -- --ignored quic::`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use osis_transport::*;
use std::sync::{Arc, Mutex};

type Keys = Arc<Mutex<Vec<PublicKey>>>;

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
}

async fn read_to_end<R: RecvStream>(r: &mut R) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = r.read(&mut buf).await.unwrap();
        if n == 0 {
            return out;
        }
        out.extend_from_slice(&buf[..n]);
    }
}

/// Listens on localhost; echoes every stream; records each connection's peer key.
async fn echo_listener(seed: u8) -> (Address, Keys) {
    let cfg = ListenConfig { url: "quic://127.0.0.1:0".into(), secret: StaticSecret::from_bytes([seed; 32]) };
    let mut l = Quic::new().listen(cfg).await.unwrap();
    let addr = l.address();
    let rx = Keys::default();
    let tx = rx.clone();
    tokio::spawn(async move {
        while let Ok(c) = l.accept().await {
            tx.lock().unwrap().push(c.peer_key());
            tokio::spawn(async move {
                while let Ok((mut s, mut r)) = c.accept_stream().await {
                    tokio::spawn(async move {
                        let d = read_to_end(&mut r).await;
                        s.write_all(&d).await.unwrap();
                        s.finish().await.unwrap();
                    });
                }
            });
        }
    });
    (addr, rx)
}

async fn echo(c: &QuicConn, data: &[u8]) -> Vec<u8> {
    let (mut s, mut r) = c.open_stream().await.unwrap();
    s.write_all(data).await.unwrap();
    s.finish().await.unwrap();
    read_to_end(&mut r).await
}

// What a handshake costs: UDP bytes and datagrams each way until the first stream's echo of one byte, and time.
#[test]
#[ignore = "by hand: real sockets; prints notes/networking.md's cost of a handshake"]
fn quic_handshake_cost() {
    rt().block_on(async {
        let (addr, _) = echo_listener(1).await;
        let c = Quic::new().dial(&addr).await.unwrap();
        assert_eq!(echo(&c, b"x").await, b"x");
        println!("handshake (bytes, datagrams) sent and received by the dialer: {:?}", c.sent_and_received());
        let t = std::time::Instant::now();
        for _ in 0..100 {
            Quic::new().dial(&addr).await.unwrap();
        }
        println!("a dial on loopback: {:?}", t.elapsed() / 100);
    });
}

/// Passes the first `n` datagrams of whoever sends to it on to `to`, and every answer back.
async fn cut_after(to: std::net::SocketAddr, n: usize) -> std::net::SocketAddr {
    let near = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let far = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let at = near.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut a, mut b) = ([0u8; 2048], [0u8; 2048]);
        let (mut dialer, mut passed) = (None, 0);
        loop {
            tokio::select! {
                Ok((len, who)) = near.recv_from(&mut a) => {
                    dialer = Some(who);
                    passed += 1;
                    if passed <= n {
                        far.send_to(&a[..len], to).await.unwrap();
                    }
                }
                Ok((len, _)) = far.recv_from(&mut b) => {
                    near.send_to(&b[..len], dialer.unwrap()).await.unwrap();
                }
            }
        }
    });
    at
}

// notes/networking.md, Handshake: the listener's whole answer fits what QUIC lets it send an address not yet proved
// (RFC 9000 §8.1), so a dial takes one round trip: it is up with nothing of the dialer's arriving but its first flight.
#[test]
#[ignore = "by hand: real sockets"]
fn quic_dial_takes_one_round_trip() {
    rt().block_on(async {
        let (mut addr, _) = echo_listener(2).await;
        let at = cut_after(addr.url.strip_prefix("quic://").unwrap().parse().unwrap(), 2).await;
        addr.url = format!("quic://{at}");
        Quic::new().dial(&addr).await.unwrap();
    });
}

// spec/sync-transport.md §1: pinned listener key, ephemeral dialer key per connection, ordered byte stream.
#[test]
#[ignore = "by hand: real sockets"]
fn quic_round_trip_keys() {
    rt().block_on(async {
        let (addr, keys) = echo_listener(7).await;
        assert_eq!(addr.key, StaticSecret::from_bytes([7; 32]).public_key());
        let t = Quic::new();
        let c1 = t.dial(&addr).await.unwrap();
        let c2 = t.dial(&addr).await.unwrap();
        assert_eq!(c1.peer_key(), addr.key);
        assert_eq!(echo(&c1, b"hello").await, b"hello");
        assert_eq!(echo(&c2, b"world").await, b"world");
        let ks = keys.lock().unwrap().clone();
        let (k1, k2) = (ks[0], ks[1]);
        assert_ne!(k1, k2);
        assert_ne!(k1, addr.key);
    });
}

// spec/sync-transport.md §1 (node key check): the dialer checks the listener's key against the address.
#[test]
#[ignore = "by hand: real sockets"]
fn quic_pinned_key_mismatch_refused() {
    rt().block_on(async {
        let (mut addr, _keys) = echo_listener(8).await;
        addr.key[5] ^= 0x40;
        let r = Quic::new().dial(&addr).await.map(|_| ());
        assert_eq!(r, Err(Error::KeyMismatch));
    });
}

// spec/sync-transport.md §1: a large stream transfer arrives intact and in order.
#[test]
#[ignore = "by hand: real sockets"]
fn quic_large_transfer() {
    rt().block_on(async {
        let (addr, _keys) = echo_listener(9).await;
        let c = Quic::new().dial(&addr).await.unwrap();
        let data: Vec<u8> = (0..(16u32 << 20)).map(|k| (k ^ (k >> 13)) as u8).collect();
        assert!(echo(&c, &data).await == data);
    });
}

// URL dispatch: other schemes are not this transport's
#[test]
fn quic_unknown_scheme() {
    rt().block_on(async {
        let r = Quic::new().dial(&Address { url: "mem://x".into(), key: [0; 32] }).await.map(|_| ());
        assert_eq!(r, Err(Error::UnknownScheme("mem".into())));
    });
}

// spec/sync-transport.md §1 Whose addresses: an address another node gave is not dialed on loopback or the LAN, one that a
// name there stands for neither; one of a link this node's user redeems not on loopback
#[test]
fn quic_given_by_others_is_global() {
    rt().block_on(async {
        for host in ["127.0.0.1", "192.168.1.9", "[::1]", "[::ffff:127.0.0.1]", "localhost"] {
            for within in [Within::Global, Within::Private] {
                if within == Within::Private && host.starts_with("192") {
                    continue;
                }
                let a = Address { url: format!("quic://{host}:9"), key: [0; 32] };
                let r = Quic::new().dial_within(&a, within).await.map(|_| ());
                assert_eq!(r, Err(Error::Unreachable(a.url)), "{host} {within:?}");
            }
        }
    });
}

use crate::common;

// spec/wire.md §11.1: framed requests and replies on one stream, graceful close, over QUIC.
#[test]
#[ignore = "by hand: real sockets"]
fn quic_framed_session() {
    rt().block_on(async {
        let cfg = ListenConfig { url: "quic://127.0.0.1:0".into(), secret: StaticSecret::from_bytes([4; 32]) };
        let mut l = Quic::new().listen(cfg).await.unwrap();
        let addr = l.address();
        let serving = tokio::spawn(async move { common::serve(l.accept().await.unwrap()).await });
        let out = common::client(Quic::new().dial(&addr).await.unwrap(), 23).await;
        assert_eq!(out.len(), 23);
        serving.await.unwrap();
    });
}

// spec/sync-transport.md §5 (served connections; by hand: loopback QUIC): what a dialer sends on sessions
// the listener's consumer does not read stays in one connection window there
// (`quic::CONN_WINDOW`, shared by the streams; links read only as asked), so a served connection
// holds at most `link::CONN_MEMORY`; read again, the rest goes through
#[test]
#[ignore = "by hand: real sockets"]
fn quic_unread_sessions_hold_one_window() {
    const STREAMS: usize = 4;
    const PIECE: usize = 4096;
    rt().block_on(async {
        let cfg = ListenConfig { url: "quic://127.0.0.1:0".into(), secret: StaticSecret::from_bytes([5; 32]) };
        let l = Quic::new().listen(cfg).await.unwrap();
        let addr = l.address();
        let (out, mut incoming) = tokio::sync::mpsc::channel(STREAMS);
        let w = std::time::Duration::from_secs(30);
        tokio::spawn(link::serve(l, w, w, out));
        let c = Quic::new().dial(&addr).await.unwrap();
        let written = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut writers = Vec::new();
        for _ in 0..STREAMS {
            let (mut tx, rx) = c.open_stream().await.unwrap();
            let wr = written.clone();
            writers.push(tokio::spawn(async move {
                let _rx = rx;
                while tx.write_all(&[7; PIECE]).await.is_ok() {
                    wr.fetch_add(PIECE, std::sync::atomic::Ordering::Relaxed);
                }
            }));
        }
        // until nothing moves for half a second
        let settle = || async {
            let (mut last, mut still) = (usize::MAX, 0);
            while still < 5 {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                let n = written.load(std::sync::atomic::Ordering::Relaxed);
                still = if n == last { still + 1 } else { 0 };
                last = n;
            }
            last
        };
        let held = settle().await;
        let window = quic::CONN_WINDOW as usize;
        assert!(held >= window / 2, "flow stopped early: {held}");
        assert!(held <= window + STREAMS * PIECE, "{held} sent into a window of {window}");
        assert!(window + quic::MAX_STREAMS as usize * link::READ_CHUNK <= link::CONN_MEMORY);
        // read again: the rest moves
        for _ in 0..STREAMS {
            let mut s = incoming.recv().await.unwrap();
            tokio::spawn(async move { while s.rx.recv().await.is_some() {} });
        }
        while written.load(std::sync::atomic::Ordering::Relaxed) < held + 4 * window {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        for t in writers {
            t.abort();
        }
    });
}
