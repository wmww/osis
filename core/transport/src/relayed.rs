//! A connection through a relay: one stream, TLS 1.3 end to end over the bytes the relay forwards (spec/sync-transport.md §3).

use crate::relay::{COPY_BUF, put_addr, read_addr};
use crate::util::{Gate, lock, race};
use crate::{Connection, Error, PublicKey, RecvStream, SendStream};
use std::io::{Read, Write};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

// ---- TLS over a forwarded stream ----

type Tls = Arc<Mutex<rustls::Connection>>;

/// TLS bytes rustls has to send.
fn drain(tls: &mut rustls::Connection) -> Vec<u8> {
    let mut out = Vec::new();
    while tls.wants_write() {
        if tls.write_tls(&mut out).is_err() {
            break;
        }
    }
    out
}

/// Hands `raw` to rustls as far as it takes it.
fn feed(tls: &mut rustls::Connection, raw: &mut Vec<u8>) -> Result<(), Error> {
    let mut sl = raw.as_slice();
    let n = tls.read_tls(&mut sl).map_err(|e| Error::Protocol(e.to_string()))?;
    raw.drain(..n);
    tls.process_new_packets().map(|_| ()).map_err(|e| Error::Protocol(e.to_string()))
}

/// Runs the TLS handshake over `s`/`r`; returns bytes read past it.
pub(crate) async fn handshake<S: SendStream, R: RecvStream>(tls: &mut rustls::Connection, s: &mut S, r: &mut R) -> Result<Vec<u8>, Error> {
    let mut buf = vec![0u8; COPY_BUF];
    let mut raw = Vec::new();
    loop {
        let out = drain(tls);
        if !out.is_empty() {
            s.write_all(&out).await?;
        }
        if !tls.is_handshaking() {
            return Ok(raw);
        }
        if raw.is_empty() {
            let n = r.read(&mut buf).await?;
            raw.extend_from_slice(buf.get(..n).ok_or(Error::Closed)?);
            if n == 0 {
                return Err(Error::Closed);
            }
        }
        if let Err(e) = feed(tls, &mut raw) {
            let alert = drain(tls);
            let _ = s.write_all(&alert).await;
            return Err(e);
        }
    }
}

/// The sending half of a relayed connection's stream.
pub struct TlsSend<S> {
    tls: Tls,
    inner: S,
    gate: Arc<Gate>,
    fin: bool,
}

impl<S: SendStream> SendStream for TlsSend<S> {
    async fn write_all(&mut self, buf: &[u8]) -> Result<(), Error> {
        if self.fin || self.gate.is_closed() {
            return Err(Error::Closed);
        }
        let out = {
            let mut t = lock(&self.tls);
            t.writer().write_all(buf).map_err(|e| Error::Io(e.to_string()))?;
            drain(&mut t)
        };
        race(&self.gate, self.inner.write_all(&out)).await
    }

    /// Sends TLS close_notify, then finishes the forwarded stream. Dropping without `finish`
    /// ends the stream without close_notify: the peer reads `Closed`, not the end.
    async fn finish(&mut self) -> Result<(), Error> {
        if !self.fin {
            self.fin = true;
            let out = {
                let mut t = lock(&self.tls);
                t.send_close_notify();
                drain(&mut t)
            };
            race(&self.gate, self.inner.write_all(&out)).await?;
        }
        race(&self.gate, self.inner.finish()).await
    }
}

/// The receiving half of a relayed connection's stream: `Ok(0)` only after the peer's TLS
/// close_notify (a stream the relay cut reads `Closed`).
pub struct TlsRecv<R> {
    tls: Tls,
    inner: R,
    gate: Arc<Gate>,
    raw: Vec<u8>,
    eof: bool,
    buf: Vec<u8>,
}

impl<R: RecvStream> RecvStream for TlsRecv<R> {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, Error> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            if self.gate.is_closed() {
                return Err(Error::Closed);
            }
            {
                let mut t = lock(&self.tls);
                match t.reader().read(buf) {
                    Ok(n) => return Ok(n),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(_) => return Err(Error::Closed),
                }
                if !self.raw.is_empty() {
                    feed(&mut t, &mut self.raw)?;
                    continue;
                }
                if self.eof {
                    return Err(Error::Closed);
                }
            }
            let n = race(&self.gate, self.inner.read(&mut self.buf)).await?;
            match self.buf.get(..n) {
                Some([]) | None => self.eof = true,
                Some(b) => self.raw.extend_from_slice(b),
            }
        }
    }
}

/// A relayed connection's one stream.
type Stream<C> = (TlsSend<<C as Connection>::Send>, TlsRecv<<C as Connection>::Recv>);

/// A connection through a relay: one stream.
pub struct Relayed<C: Connection> {
    pub(crate) peer: PublicKey,
    pub(crate) dialer: bool,
    pub(crate) stream: Mutex<Option<Stream<C>>>,
    /// The dialer's connection to the relay, which serves only this one.
    pub(crate) under: Option<C>,
    pub(crate) gate: Arc<Gate>,
}

/// The stream of a relayed connection whose TLS handshake is done (`raw`: bytes read past it).
pub(crate) fn tls_stream<S: SendStream, R: RecvStream>(tls: rustls::Connection, s: S, r: R, raw: Vec<u8>) -> (TlsSend<S>, TlsRecv<R>) {
    let (tls, gate) = (Arc::new(Mutex::new(tls)), Arc::new(Gate::default()));
    let send = TlsSend { tls: tls.clone(), inner: s, gate: gate.clone(), fin: false };
    let recv = TlsRecv { tls, inner: r, gate, raw, eof: false, buf: vec![0u8; COPY_BUF] };
    (send, recv)
}

/// The address exchange that opens a relayed session (IP consent, spec/sync-transport.md §3): sends
/// `mine`, reads the peer's. Inside TLS, so the peer's key is proven; the relay never forwards
/// an address (a Dial answer carries the dialer's own). Whom a node dials, and who knows its key and relays to dial it, is the caller's
/// choice.
pub(crate) async fn exchange<S: SendStream, R: RecvStream>(s: &mut TlsSend<S>, r: &mut TlsRecv<R>, mine: SocketAddr) -> Result<SocketAddr, Error> {
    let mut out = Vec::new();
    put_addr(&mut out, mine);
    s.write_all(&out).await?;
    read_addr(r).await
}

impl<C: Connection> Relayed<C> {
    pub(crate) fn new(peer: PublicKey, dialer: bool, stream: Stream<C>, under: Option<C>) -> Relayed<C> {
        let gate = stream.0.gate.clone();
        Relayed { peer, dialer, stream: Mutex::new(Some(stream)), under, gate }
    }

    pub(crate) fn close(&self) {
        self.gate.close();
        if let Some(c) = &self.under {
            c.close();
        }
    }
}
