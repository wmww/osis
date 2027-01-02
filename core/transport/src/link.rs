//! Sessions over any `Transport` for tokio drivers: a `Link` is one stream's two
//! directions as channel ends, with pump tasks between them and the stream. The dialer opens one
//! stream per session and closes the connection when the session ends; the accepting side takes
//! every stream the dialer opens as a session (spec/sync-transport.md §2), finishes its side when a session
//! ends, and closes only once the dialer closed or the connection sat idle without sessions.

use crate::{Address, Connection, Error, Listener, Peer, PublicKey, Rank, RecvStream, SendStream, Transport};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::time::timeout;

/// Largest piece the reader pump hands over. A session reads its stream only when its consumer
/// asks (`LinkRx::recv`), so beyond the transport's own window it holds at most this, twice
/// after a cancelled `recv`.
pub const READ_CHUNK: usize = 64 * 1024;
/// The most the transport holds for one served connection in either direction
/// (spec/sync-transport.md §5 Served connections): received, the QUIC connection window
/// (`quic`'s, which a `peer://` direct connection shares) and one read per stream the peer may
/// open; sent, the QUIC send window, as large as the connection window. A relayed connection holds
/// less (its bytes ride its registration's windows, `p2p::RELAY_STREAM_WINDOW` per stream); a
/// unix one, the kernel's socket buffers.
pub const CONN_MEMORY: usize = crate::quic::CONN_WINDOW as usize + crate::quic::MAX_STREAMS as usize * READ_CHUNK;
/// Largest piece the writer pump hands the transport at once: the grain of a link's `Progress`
/// (progress a slow link shows, spec/sync-streams.md §1). Minor: smaller costs more awaits, larger
/// shows a link slower than a piece per stall timeout as stalled.
const WRITE_CHUNK: usize = 16 * 1024;

/// The sending end of a link. Dropping it ends our side of the stream, after what is queued while the peer takes it.
#[derive(Debug)]
pub struct LinkTx {
    tx: mpsc::UnboundedSender<Vec<u8>>,
    queued: Arc<AtomicUsize>,
    taken: Arc<AtomicU64>,
    moved: Arc<tokio::sync::Notify>,
}

/// Where a link's `taken` stands, awaited apart from its sender (a driver's `Input::Taken`).
#[derive(Clone, Debug)]
pub struct Progress {
    taken: Arc<AtomicU64>,
    moved: Arc<tokio::sync::Notify>,
}

impl Progress {
    /// The bytes taken so far, once that moved since the last call (moves in between coalesce).
    pub async fn next(&self) -> u64 {
        self.moved.notified().await;
        self.taken.load(Ordering::Acquire)
    }
}

impl LinkTx {
    /// Queues `bytes` unless more than `cap` bytes would then wait unwritten (one run always fits
    /// an empty queue) or the stream is gone; false when refused.
    #[must_use]
    pub fn send(&self, bytes: Vec<u8>, cap: usize) -> bool {
        let n = bytes.len();
        let q = self.queued.load(Ordering::Acquire);
        if q > 0 && q.saturating_add(n) > cap {
            return false;
        }
        self.queued.fetch_add(n, Ordering::AcqRel);
        self.tx.send(bytes).is_ok()
    }

    /// A handle that waits for `taken` to move.
    pub fn progress(&self) -> Progress {
        Progress { taken: self.taken.clone(), moved: self.moved.clone() }
    }
}

/// The receiving end of a link: `None` once the peer finished or the stream failed. The stream
/// is read only as `recv` asks: what the consumer has not asked for stays in the transport,
/// under its flow-control window.
#[derive(Debug)]
pub struct LinkRx {
    rx: mpsc::Receiver<Vec<u8>>,
    want: Arc<tokio::sync::Notify>,
}

impl LinkRx {
    pub async fn recv(&mut self) -> Option<Vec<u8>> {
        self.want.notify_one();
        self.rx.recv().await
    }
}

/// Runs blocking driver work (storage, engine calls) without stalling the runtime:
/// `block_in_place` on a multi-thread runtime, inline otherwise.
pub fn blocking<R>(f: impl FnOnce() -> R) -> R {
    match tokio::runtime::Handle::try_current().map(|h| h.runtime_flavor()) {
        Ok(tokio::runtime::RuntimeFlavor::MultiThread) => tokio::task::block_in_place(f),
        _ => f(),
    }
}

/// One session: the peer's authenticated transport key (spec/wire.md §11.1) and its byte stream.
#[derive(Debug)]
pub struct Link {
    pub peer_key: PublicKey,
    /// The peer as the transport type tells it (`Connection::peer`).
    pub peer: Peer,
    /// The connection's route rank (`Connection::rank`).
    pub rank: Rank,
    pub tx: LinkTx,
    pub rx: LinkRx,
    pub cut: Cut,
}

/// Ends a link's connection at once, before the runtime goes (`Connection::shutdown`).
#[derive(Debug)]
pub struct Cut {
    told: Arc<tokio::sync::Notify>,
    pump: tokio::task::JoinHandle<()>,
}

impl Cut {
    /// Starts it, for `ended` to wait on.
    pub fn start(&self) {
        self.told.notify_one();
    }

    /// Resolves once it is done, the peer told.
    pub async fn ended(&mut self) {
        let _ = (&mut self.pump).await;
    }
}

/// One of a connection's live sessions, counted until it drops.
struct Live(watch::Sender<usize>);

impl Live {
    fn new(count: &watch::Sender<usize>) -> Live {
        count.send_modify(|n| *n += 1);
        Live(count.clone())
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.0.send_modify(|n| *n -= 1);
    }
}

/// Resolves once `live` has stood at none for `idle`.
async fn unused(live: &watch::Sender<usize>, idle: Duration) {
    let mut live = live.subscribe();
    loop {
        let _ = live.wait_for(|n| *n == 0).await;
        if timeout(idle, live.changed()).await.is_err() {
            return;
        }
    }
}

/// Spawns the pumps of one stream of `c`. `closer`: the connection to close once our side is
/// finished (the dialer's role). Once the link is dropped its queue is still written out, while the
/// transport takes a piece of it each `wait`; the finish takes at most `wait`.
fn session<C: Connection>(c: &C, mut send: C::Send, mut recv: C::Recv, closer: Option<C>, live: Option<Live>, wait: Duration) -> Link {
    let (tx, mut wrx) = mpsc::unbounded_channel::<Vec<u8>>();
    let queued = Arc::new(AtomicUsize::new(0));
    let taken = Arc::new(AtomicU64::new(0));
    let moved = Arc::new(tokio::sync::Notify::new());
    let (q, t, m) = (queued.clone(), taken.clone(), moved.clone());
    let pump = async move {
        'pump: while let Some(b) = wrx.recv().await {
            for piece in b.chunks(WRITE_CHUNK) {
                let mut write = std::pin::pin!(send.write_all(piece));
                let r = loop {
                    match timeout(wait, &mut write).await {
                        Ok(r) => break r,
                        // nobody is left to give up on a peer that takes nothing
                        Err(_) if wrx.is_closed() => break Err(Error::Closed),
                        Err(_) => {}
                    }
                };
                q.fetch_sub(piece.len(), Ordering::AcqRel);
                if r.is_err() {
                    break 'pump;
                }
                t.fetch_add(piece.len() as u64, Ordering::AcqRel);
                m.notify_one();
            }
        }
        drop(wrx);
        let _ = timeout(wait, send.finish()).await;
        if let Some(c) = closer {
            c.close();
        }
        drop(live);
    };
    let told = Arc::new(tokio::sync::Notify::new());
    let (conn, asked) = (c.clone(), told.clone());
    let pump = tokio::spawn(async move {
        tokio::select! {
            () = pump => {}
            () = asked.notified() => conn.shutdown().await,
        }
    });
    let (rtx, rrx) = mpsc::channel(1);
    let want = Arc::new(tokio::sync::Notify::new());
    let asked = want.clone();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                () = asked.notified() => {}
                () = rtx.closed() => break,
            }
            // a buffer per read, handed over whole: an idle session holds none
            let mut buf = vec![0u8; READ_CHUNK];
            let Ok(n) = recv.read(&mut buf).await else { break };
            if n == 0 {
                break;
            }
            buf.truncate(n);
            if rtx.send(buf).await.is_err() {
                break;
            }
        }
    });
    Link { peer_key: c.peer_key(), peer: c.peer(), rank: c.rank(), tx: LinkTx { tx, queued, taken, moved }, rx: LinkRx { rx: rrx, want }, cut: Cut { told, pump } }
}

/// Dials `addr`, `within` what is allowed, and opens one session on it. The connection closes when the session ends.
pub async fn dial<T: Transport>(t: &T, addr: &Address, within: crate::Within, wait: Duration) -> Result<Link, Error> {
    let c = t.dial_within(addr, within).await?;
    let (send, recv) = c.open_stream().await?;
    Ok(session(&c, send, recv, Some(c.clone()), None, wait))
}

/// Accepts connections on `l` and hands each stream they open to `out` as a session, until
/// `out` or the listener closes; any number of them (spec/sync-transport.md §5 served connections). One
/// with no live session for `idle` is closed. The listener, once `out` closes (to listen again
/// with it, `listen_all`).
pub async fn serve<L: Listener>(mut l: L, idle: Duration, wait: Duration, out: mpsc::Sender<Link>) -> L {
    loop {
        let c = tokio::select! {
            c = l.accept() => c,
            () = out.closed() => break,
        };
        let Ok(c) = c else { break };
        tokio::spawn(serve_conn(c, idle, wait, out.clone()));
    }
    l
}

/// Hands each stream accepted connection `c`'s dialer opens to `out` as a session, as `serve`
/// does for a listener's (a connection discovery hands up, `Found::Conn`).
pub async fn serve_conn<C: Connection>(c: C, idle: Duration, wait: Duration, out: mpsc::Sender<Link>) {
    let live = watch::Sender::new(0);
    loop {
        let stream = tokio::select! {
            s = c.accept_stream() => s,
            () = unused(&live, idle) => break,
        };
        let Ok((send, recv)) = stream else { break };
        let link = session(&c, send, recv, None, Some(Live::new(&live)), wait);
        if out.send(link).await.is_err() {
            break;
        }
    }
    c.close();
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{ListenConfig, Quic, StaticSecret};

    const W: Duration = Duration::from_secs(5);

    // spec/sync-transport.md §2, spec/wire.md §11.1: a session per dialer stream, peer keys as the transport authenticated them, bytes in order both ways, the end of one side ends the other's link
    #[tokio::test]
    async fn session_round_trip_and_end() {
        let l = Quic::new().listen(ListenConfig { url: "quic://127.0.0.1:0".into(), secret: StaticSecret::from_bytes([1; 32]) }).await.unwrap();
        let addr = l.address();
        let (out, mut incoming) = mpsc::channel(4);
        tokio::spawn(serve(l, W, W, out));
        let mut a = dial(&Quic::new(), &addr, crate::Within::Anywhere, W).await.unwrap();
        assert_eq!(a.peer_key, addr.key);
        assert!(a.tx.send(b"hi".to_vec(), usize::MAX));
        let mut b = incoming.recv().await.unwrap();
        assert_ne!(b.peer_key, addr.key);
        assert_eq!(b.rx.recv().await.unwrap(), b"hi");
        assert!(b.tx.send(b"yo".to_vec(), usize::MAX));
        assert_eq!(a.rx.recv().await.unwrap(), b"yo");
        drop(b.tx);
        assert_eq!(a.rx.recv().await, None);
        drop(a.tx);
        assert_eq!(b.rx.recv().await, None);
    }

    // spec/sync-streams.md §1: `taken` counts what the transport took, piece by piece, for the stall timeout
    #[tokio::test]
    async fn taken_counts_written_bytes() {
        let l = Quic::new().listen(ListenConfig { url: "quic://127.0.0.1:0".into(), secret: StaticSecret::from_bytes([1; 32]) }).await.unwrap();
        let addr = l.address();
        let (out, mut incoming) = mpsc::channel(4);
        tokio::spawn(serve(l, W, W, out));
        let a = dial(&Quic::new(), &addr, crate::Within::Anywhere, W).await.unwrap();
        let n = 3 * WRITE_CHUNK + 5;
        assert!(a.tx.send(vec![7; n], usize::MAX));
        let mut b = incoming.recv().await.unwrap();
        let mut got = 0;
        while got < n {
            got += b.rx.recv().await.unwrap().len();
        }
        let p = a.tx.progress();
        let mut taken = 0;
        while taken < n as u64 {
            taken = timeout(W, p.next()).await.unwrap();
        }
        assert_eq!(taken, n as u64);
    }

    /// A connection whose peer keeps it open and takes nothing.
    #[derive(Clone, Default)]
    struct Deaf(Arc<tokio::sync::Notify>);

    struct DeafHalf;

    impl SendStream for DeafHalf {
        async fn write_all(&mut self, _: &[u8]) -> Result<(), Error> {
            std::future::pending().await
        }
        async fn finish(&mut self) -> Result<(), Error> {
            std::future::pending().await
        }
    }

    impl RecvStream for DeafHalf {
        async fn read(&mut self, _: &mut [u8]) -> Result<usize, Error> {
            std::future::pending().await
        }
    }

    impl Connection for Deaf {
        type Send = DeafHalf;
        type Recv = DeafHalf;
        fn peer_key(&self) -> PublicKey {
            [0; 32]
        }
        async fn open_stream(&self) -> Result<(DeafHalf, DeafHalf), Error> {
            Ok((DeafHalf, DeafHalf))
        }
        async fn accept_stream(&self) -> Result<(DeafHalf, DeafHalf), Error> {
            std::future::pending().await
        }
        fn close(&self) {
            self.0.notify_one();
        }
    }

    // spec/sync-transport.md §5 (what a node holds is bounded per connection): a link dropped with bytes queued to a
    // peer that takes none ends, its queue and its connection with it, dialed or served
    #[tokio::test]
    async fn a_dropped_link_to_a_deaf_peer_ends() {
        let (wait, c, live) = (Duration::from_millis(20), Deaf::default(), watch::Sender::new(0));
        let l = session(&c, DeafHalf, DeafHalf, Some(c.clone()), Some(Live::new(&live)), wait);
        assert!(l.tx.send(vec![0; 3 * WRITE_CHUNK], usize::MAX));
        // the first piece is being written
        tokio::time::sleep(wait).await;
        drop(l);
        timeout(W, c.0.notified()).await.expect("the connection closes");
        timeout(W, unused(&live, Duration::ZERO)).await.expect("its session over");
    }

    /// A connection whose dialer opens one session, which ends as `over` says, and keeps it open.
    #[derive(Clone)]
    struct OneSession(Arc<std::sync::Mutex<Option<tokio::sync::oneshot::Receiver<()>>>>, Arc<tokio::sync::Notify>);

    struct Ends(Option<tokio::sync::oneshot::Receiver<()>>);

    impl SendStream for Ends {
        async fn write_all(&mut self, _: &[u8]) -> Result<(), Error> {
            Ok(())
        }
        async fn finish(&mut self) -> Result<(), Error> {
            let _ = self.0.take().unwrap().await;
            Ok(())
        }
    }

    impl Connection for OneSession {
        type Send = Ends;
        type Recv = DeafHalf;
        fn peer_key(&self) -> PublicKey {
            [0; 32]
        }
        async fn open_stream(&self) -> Result<(Ends, DeafHalf), Error> {
            Err(Error::Closed)
        }
        async fn accept_stream(&self) -> Result<(Ends, DeafHalf), Error> {
            let over = self.0.lock().unwrap().take();
            match over {
                Some(over) => Ok((Ends(Some(over)), DeafHalf)),
                None => std::future::pending().await,
            }
        }
        fn close(&self) {
            self.1.notify_one();
        }
    }

    // spec/sync-transport.md §5; notes/networking.md, Implementation (Closing): the serving side leaves its dialer the whole idle
    // time after a session's end to read its last bytes, whenever in it the session ended
    #[tokio::test]
    async fn a_served_connection_stays_its_idle_time_after_a_session() {
        let idle = Duration::from_millis(300);
        let (end, over) = tokio::sync::oneshot::channel();
        let c = OneSession(Arc::new(std::sync::Mutex::new(Some(over))), Arc::default());
        let (out, mut sessions) = mpsc::channel(1);
        tokio::spawn(serve_conn(c.clone(), idle, W, out));
        drop(sessions.recv().await.unwrap());
        tokio::time::sleep(idle * 2 / 3).await;
        let ended = std::time::Instant::now();
        end.send(()).unwrap();
        timeout(W, c.1.notified()).await.expect("closed");
        assert!(ended.elapsed() >= idle, "closed {:?} after the session", ended.elapsed());
    }

    // Driver policy: bytes the transport has not taken count against the cap; one run fits an empty queue
    #[test]
    fn send_cap() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let t = LinkTx { tx, queued: Arc::new(AtomicUsize::new(0)), taken: Arc::new(AtomicU64::new(0)), moved: Arc::default() };
        assert!(t.send(vec![0; 100], 10));
        assert!(!t.send(vec![0; 1], 10));
        assert_eq!(t.queued.load(Ordering::Acquire), 100);
        // a queue filled to its cap exactly, not past it
        t.queued.store(5, Ordering::Release);
        assert!(t.send(vec![0; 5], 10));
        assert!(!t.send(vec![0; 1], 10));
    }
}
