//! `Quic`: a direct transport, `quic://host:port` (spec/sync-transport.md §2).
//! QUIC v1 (quinn) with TLS 1.3 (rustls, aws-lc-rs provider), ALPN `osis`, X25519MLKEM768, both sides authenticated by
//! RFC 7250 raw ML-DSA-65 public keys: the listener's is its address key (pinned by the dialer), the
//! dialer's a fresh key per connection. No certificates, no CA. Needs a tokio runtime.

use crate::p2p::Sock;
use crate::{Address, Connection, Error, ListenConfig, Listener, PublicKey, Transport};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::verify_tls13_signature_with_raw_key;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, SubjectPublicKeyInfoDer, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::sign::CertifiedKey;
use rustls::{DigitallySignedStruct, DistinguishedName, SignatureScheme};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub(crate) const SCHEME: &str = "quic";
/// TLS ALPN protocol ID (spec/sync-transport.md §2).
pub(crate) const ALPN: &[u8] = b"osis";
/// SNI sent by clients; not checked (the key is).
pub(crate) const SNI_NAME: &str = "osis";
// QUIC settings (all provisional):
/// Keep-alive so idle subscriptions survive NAT and the idle timeout.
pub(crate) const KEEP_ALIVE: Duration = Duration::from_secs(15);
/// A connection silent this long is dropped; also bounds a handshake, which has no deadline of
/// its own (any link speed passes, spec/sync-transport.md §1).
pub(crate) const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
/// Flow-control windows per stream and per connection: the reader drains frames incrementally,
/// so a window need not hold a whole frame; these bound what a peer makes us buffer, and the
/// send window (the connection window's size) what a peer that does not acknowledge makes us
/// keep. A session is one stream, so the connection window is one stream's: streams of one
/// connection share it. Resource bound against throughput: a session moves at most this per round
/// trip; 0: nothing flows; unbounded: a peer makes us buffer without bound. So a served connection holds
/// at most `CONN_WINDOW` received and one read (`link::READ_CHUNK`) per stream the peer may open, and
/// as much sent as the window (spec/sync-transport.md §5). A relayed one holds less: its bytes ride its
/// registration's windows (`p2p::RELAY_STREAM_WINDOW`).
pub(crate) const STREAM_WINDOW: u32 = 1 << 20;
pub const CONN_WINDOW: u32 = STREAM_WINDOW;
/// Concurrent bidirectional streams a peer may open.
pub const MAX_STREAMS: u32 = 16;
/// Handshakes in progress per listener: past it the oldest is dropped (`util::Bounded`).
pub(crate) const MAX_INCOMING: usize = 1024;

/// What a listening socket hands to `accept`: a connection, its protocol and where it came from.
type Accepted = (QuicConn, crate::p2p::Alpn, SocketAddr);

/// An endpoint's accept loop: every incoming connection's handshake in its own task
/// (`util::Bounded`, at most `MAX_INCOMING` at once; each ends at the QUIC idle timeout when the
/// peer goes silent), so a silent or slow client blocks nobody; the
/// connections it yields go into the returned channel for `accept`.
fn accept_loop(ep: quinn::Endpoint) -> tokio::sync::mpsc::Receiver<Accepted> {
    let (tx, rx) = tokio::sync::mpsc::channel(64);
    let hs = Arc::new(crate::util::Bounded::new(MAX_INCOMING));
    tokio::spawn(async move {
        while let Some(inc) = ep.accept().await {
            let (tx, hs, ep) = (tx.clone(), hs.clone(), ep.clone());
            let (id, gate) = hs.start();
            tokio::spawn(async move {
                let _ = crate::util::race(&gate, async {
                    let from = canonical(inc.remote_address());
                    let c = inc.await.map_err(handshake_err)?;
                    let proto = protocol(&c).and_then(|p| crate::p2p::Alpn::of(&p));
                    if let (Some(alpn), Some(c)) = (proto, keyed(c, &ep)) {
                        let _ = tx.send((c, alpn, from)).await;
                    }
                    Ok(())
                })
                .await;
                hs.end(id);
            });
        }
    });
    rx
}

fn conn_err(e: quinn::ConnectionError) -> Error {
    use quinn::ConnectionError as E;
    match e {
        E::LocallyClosed | E::ApplicationClosed(_) | E::ConnectionClosed(_) | E::Reset | E::TimedOut => Error::Closed,
        E::VersionMismatch | E::TransportError(_) => Error::Protocol(e.to_string()),
        E::CidsExhausted => Error::Io(e.to_string()),
    }
}

pub struct QuicSend(quinn::SendStream);

impl crate::SendStream for QuicSend {
    async fn write_all(&mut self, buf: &[u8]) -> Result<(), Error> {
        self.0.write_all(buf).await.map_err(|_| Error::Closed)
    }

    async fn finish(&mut self) -> Result<(), Error> {
        let _ = self.0.finish(); // Err only when already finished
        self.0.stopped().await.map(|_| ()).map_err(|_| Error::Closed)
    }
}

pub struct QuicRecv(quinn::RecvStream);

impl crate::RecvStream for QuicRecv {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, Error> {
        match self.0.read(buf).await {
            Ok(Some(n)) => Ok(n),
            Ok(None) => Ok(0),
            Err(_) => Err(Error::Closed),
        }
    }
}

/// DER SubjectPublicKeyInfo of an ML-DSA-65 key up to its 1952 bytes (RFC 9881).
const SPKI_PREFIX: [u8; 22] = [0x30, 0x82, 0x07, 0xb2, 0x30, 0x0b, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x03, 0x12, 0x03, 0x82, 0x07, 0xa1, 0x00];
/// DER PKCS#8 of an ML-DSA-65 key held as its seed, up to the 32 bytes (RFC 9881).
const PKCS8_PREFIX: [u8; 22] = [0x30, 0x34, 0x02, 0x01, 0x00, 0x30, 0x0b, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x03, 0x12, 0x04, 0x22, 0x80, 0x20];

/// The public key of an ML-DSA-65 seed.
pub(crate) fn public_key(seed: &[u8; 32]) -> PublicKey {
    let mut xi = ml_dsa::Seed::from(*seed);
    let pair = ml_dsa::SigningKey::<ml_dsa::MlDsa65>::from_seed(&xi);
    zeroize::Zeroize::zeroize(&mut xi);
    let key = AsRef::<ml_dsa::VerifyingKey<ml_dsa::MlDsa65>>::as_ref(&pair).encode();
    osis_base::hash::hash(&[&SPKI_PREFIX[..], &key[..]].concat())
}

/// The key an SPKI names: the hash of its bytes, if it is exactly one ML-DSA-65 key, so that a key has one name.
pub(crate) fn key_of_spki(der: &[u8]) -> Option<PublicKey> {
    let key = der.strip_prefix(&SPKI_PREFIX[..])?;
    (key.len() == osis_base::SIGN_KEY_LEN).then(|| osis_base::hash::hash(der))
}

/// Public key and rustls signing key for an ML-DSA-65 seed.
pub(crate) fn keypair(seed: &[u8; 32]) -> Result<(PublicKey, Arc<CertifiedKey>), Error> {
    let der = zeroize::Zeroizing::new([&PKCS8_PREFIX[..], &seed[..]].concat());
    let key = provider().key_provider.load_private_key(PrivatePkcs8KeyDer::from(der.to_vec()).into()).map_err(|e| Error::Io(e.to_string()))?;
    let spki = key.public_key().ok_or_else(|| Error::Io("no public key".into()))?.to_vec();
    let pk = key_of_spki(&spki).ok_or_else(|| Error::Io("no ML-DSA-65 key".into()))?;
    Ok((pk, Arc::new(CertifiedKey::new(vec![CertificateDer::from(spki)], key))))
}

/// One key exchange and one signature scheme (`verify_sig`), so nothing classical alone can be settled on; and
/// ChaCha20-Poly1305 wherever both sides are osis (`server_tls`). The other suite is what protects QUIC's
/// Initial packets, under keys anyone can derive (RFC 9001 §5.2): rustls wants it listed for that.
fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    use rustls::crypto::aws_lc_rs::{cipher_suite, default_provider, kx_group};
    let cipher_suites = vec![cipher_suite::TLS13_CHACHA20_POLY1305_SHA256, cipher_suite::TLS13_AES_128_GCM_SHA256];
    Arc::new(rustls::crypto::CryptoProvider { cipher_suites, kx_groups: vec![kx_group::X25519MLKEM768], ..default_provider() })
}

fn tls_err(m: &str) -> rustls::Error {
    rustls::Error::General(m.to_owned())
}

fn verify_sig(msg: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
    if dss.scheme != SignatureScheme::ML_DSA_65 {
        return Err(tls_err("ML-DSA-65 only"));
    }
    verify_tls13_signature_with_raw_key(msg, &SubjectPublicKeyInfoDer::from(cert.as_ref()), dss, &provider().signature_verification_algorithms)
}

/// The signature checks of every verifier here: TLS 1.3, ML-DSA-65 raw public keys only.
macro_rules! raw_ml_dsa_only {
    () => {
        fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
            Err(tls_err("tls 1.3 only"))
        }
        fn verify_tls13_signature(&self, msg: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
            verify_sig(msg, cert, dss)
        }
        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            vec![SignatureScheme::ML_DSA_65]
        }
        fn requires_raw_public_keys(&self) -> bool {
            true
        }
    };
}

/// Dialing side: accepts exactly the pinned key.
#[derive(Debug)]
pub(crate) struct PinnedKey {
    key: PublicKey,
    mismatch: AtomicBool,
}

impl PinnedKey {
    pub(crate) fn new(key: PublicKey) -> Arc<PinnedKey> {
        Arc::new(PinnedKey { key, mismatch: AtomicBool::new(false) })
    }

    /// Whether the listener presented another key.
    pub(crate) fn mismatched(&self) -> bool {
        self.mismatch.load(Ordering::Relaxed)
    }
}

impl ServerCertVerifier for PinnedKey {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if key_of_spki(end_entity.as_ref()) == Some(self.key) {
            Ok(ServerCertVerified::assertion())
        } else {
            self.mismatch.store(true, Ordering::Relaxed);
            Err(tls_err("key does not match the address"))
        }
    }
    raw_ml_dsa_only!();
}

/// Serving side: any ML-DSA-65 client key (clients are ephemeral; authorization is above the transport).
#[derive(Debug)]
struct AnyClientKey;

impl ClientCertVerifier for AnyClientKey {
    fn offer_client_auth(&self) -> bool {
        true
    }
    fn client_auth_mandatory(&self) -> bool {
        true
    }
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }
    fn verify_client_cert(&self, end_entity: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: UnixTime) -> Result<ClientCertVerified, rustls::Error> {
        match key_of_spki(end_entity.as_ref()) {
            Some(_) => Ok(ClientCertVerified::assertion()),
            None => Err(tls_err("client key is not ML-DSA-65")),
        }
    }
    raw_ml_dsa_only!();
}

/// A listening endpoint's config: its stateless reset key derived from its listening secret and
/// its socket address (spec/sync-transport.md §2), and connection IDs it takes as possibly its own
/// whatever run made them (`AnyCids`), so a restarted node resets the connections of its earlier
/// run at the peer's next packet instead of leaving them to the idle timeout. The address keeps
/// the node's other sockets (one secret) from answering a connection ID seen on this one with its
/// valid reset token (RFC 9000 §10.3.2).
fn endpoint_config(secret: &[u8; 32], at: SocketAddr) -> quinn::EndpointConfig {
    let mut c = quinn::EndpointConfig::new(Arc::new(reset_key(secret, at)));
    c.cid_generator(|| Box::new(AnyCids));
    c
}

/// The stateless reset key of a listening socket at `at` under `secret` (`endpoint_config`).
fn reset_key(secret: &[u8; 32], at: SocketAddr) -> aws_lc_rs::hmac::Key {
    use aws_lc_rs::hmac;
    let k = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, secret), format!("osis quic stateless reset {at}").as_bytes());
    hmac::Key::new(hmac::HMAC_SHA256, k.as_ref())
}

/// Random 8-byte connection IDs, none told apart as another run's: an unknown one is answered
/// with a stateless reset (rate-limited by quinn, never larger than the packet it answers).
struct AnyCids;

impl quinn::ConnectionIdGenerator for AnyCids {
    fn generate_cid(&mut self) -> quinn::ConnectionId {
        let mut b = [0u8; 8];
        // the system's randomness failing leaves zeros: quinn draws again on a collision
        let _ = getrandom::fill(&mut b);
        quinn::ConnectionId::new(&b)
    }

    fn cid_len(&self) -> usize {
        8
    }

    fn cid_lifetime(&self) -> Option<Duration> {
        None
    }
}

/// What a connection's peer may do before we accept or read: open `streams` bidirectional streams at once, and send
/// `stream_window` bytes on each, `conn_window` in all.
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub streams: u32,
    pub stream_window: u32,
    pub conn_window: u64,
}

impl Limits {
    pub(crate) const SESSIONS: Limits = Limits { streams: MAX_STREAMS, stream_window: STREAM_WINDOW, conn_window: CONN_WINDOW as u64 };
}

/// Bounded per-connection memory: no uni streams or datagrams, and the peer within `limits`.
fn transport_config(limits: Limits) -> Result<Arc<quinn::TransportConfig>, Error> {
    let mut t = quinn::TransportConfig::default();
    t.keep_alive_interval(Some(KEEP_ALIVE));
    t.max_idle_timeout(Some(IDLE_TIMEOUT.try_into().map_err(|_| Error::Io("idle timeout".into()))?));
    t.max_concurrent_uni_streams(0u32.into());
    t.max_concurrent_bidi_streams(limits.streams.into());
    t.datagram_receive_buffer_size(None);
    t.stream_receive_window(limits.stream_window.into());
    t.receive_window(quinn::VarInt::from_u64(limits.conn_window).map_err(|_| Error::Io("window".into()))?);
    // unacknowledged bytes kept for the peer: as much as it may make us buffer
    t.send_window(limits.conn_window);
    Ok(Arc::new(t))
}

/// The port of a `quic://` URL that names none (spec/sync-transport.md §2).
const DEFAULT_PORT: u16 = 4040;

/// `url` with `:DEFAULT_PORT` appended when it is a `quic://` URL naming no port (one host,
/// one address text); any other URL unchanged.
pub fn explicit_port(url: &str) -> String {
    match url.strip_prefix("quic://") {
        Some(hp) if !hp.is_empty() && (hp.ends_with(']') || !hp.contains(':')) => format!("{url}:{DEFAULT_PORT}"),
        _ => url.to_owned(),
    }
}

/// `host:port` of a `quic://` URL: port `DEFAULT_PORT` when absent, IPv6 addresses in brackets.
fn host_port(url: &str) -> Result<String, Error> {
    crate::check_url(url)?;
    let bad = || Error::BadUrl(url.to_owned());
    let hp = match url.split_once("://") {
        Some((SCHEME, hp)) => hp,
        Some((s, _)) => return Err(Error::UnknownScheme(s.to_owned())),
        None => return Err(bad()),
    };
    let (host, port) = match hp.rsplit_once(':') {
        Some((h, p)) if !hp.ends_with(']') => (h, p.parse::<u16>().map_err(|_| bad())?),
        _ => (hp, DEFAULT_PORT),
    };
    let v6 = host.starts_with('[') && host.ends_with(']');
    if host.is_empty() || hp.contains('/') || (host.contains(':') && !v6) {
        return Err(bad());
    }
    Ok(format!("{host}:{port}"))
}

async fn resolve(url: &str, within: crate::Within) -> Result<SocketAddr, Error> {
    let hp = host_port(url)?;
    let mut it = tokio::net::lookup_host(&hp).await.map_err(|e| Error::Unreachable(format!("{url}: {e}")))?;
    it.find(|a| within.allows(a.ip())).ok_or_else(|| Error::Unreachable(url.to_owned()))
}

/// TLS 1.3 client settings: raw key `me`, the listener's key checked by `verifier`, offering the
/// protocols `alpn`, no SNI, no early data.
pub(crate) fn client_tls(me: Arc<CertifiedKey>, verifier: Arc<dyn ServerCertVerifier>, alpn: &[&[u8]]) -> Result<rustls::ClientConfig, Error> {
    let mut tls = rustls::ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| Error::Io(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_client_cert_resolver(Arc::new(rustls::client::AlwaysResolvesClientRawPublicKeys::new(me)));
    tls.alpn_protocols = alpn.iter().map(|a| a.to_vec()).collect();
    tls.enable_sni = false;
    tls.enable_early_data = false;
    Ok(tls)
}

/// TLS 1.3 serving settings: raw key `me`, any ML-DSA-65 client key, the protocols `alpn`, no
/// session tickets or early data.
pub(crate) fn server_tls(me: Arc<CertifiedKey>, alpn: &[&[u8]]) -> Result<rustls::ServerConfig, Error> {
    let mut tls = rustls::ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| Error::Io(e.to_string()))?
        .with_client_cert_verifier(Arc::new(AnyClientKey))
        .with_cert_resolver(Arc::new(rustls::server::AlwaysResolvesServerRawPublicKeys::new(me)));
    tls.alpn_protocols = alpn.iter().map(|a| a.to_vec()).collect();
    tls.ignore_client_order = true;
    tls.send_tls13_tickets = 0;
    tls.max_early_data_size = 0;
    Ok(tls)
}

/// quinn client settings over `client_tls`; the server may open streams and send within
/// `limits` (`p2p::dialer_limits`).
fn client_config(me: Arc<CertifiedKey>, verifier: Arc<dyn ServerCertVerifier>, alpn: &[&[u8]], limits: Limits) -> Result<quinn::ClientConfig, Error> {
    let qc = quinn::crypto::rustls::QuicClientConfig::try_from(client_tls(me, verifier, alpn)?).map_err(|e| Error::Io(e.to_string()))?;
    let mut cfg = quinn::ClientConfig::new(Arc::new(qc));
    cfg.transport_config(transport_config(limits)?);
    Ok(cfg)
}

/// quinn serving settings over `server_tls`.
pub(crate) fn server_config(me: Arc<CertifiedKey>, alpn: &[&[u8]]) -> Result<quinn::ServerConfig, Error> {
    let qs = quinn::crypto::rustls::QuicServerConfig::try_from(server_tls(me, alpn)?).map_err(|e| Error::Io(e.to_string()))?;
    let mut sc = quinn::ServerConfig::with_crypto(Arc::new(qs));
    sc.transport_config(transport_config(Limits::SESSIONS)?);
    sc.max_incoming(MAX_INCOMING);
    Ok(sc)
}

/// A fresh key's seed from the OS.
pub(crate) fn random_seed() -> Result<zeroize::Zeroizing<[u8; 32]>, Error> {
    let mut seed = zeroize::Zeroizing::new([0u8; 32]);
    getrandom::fill(&mut seed[..]).map_err(|_| Error::Io("rng".into()))?;
    Ok(seed)
}

/// A connection the serving side accepted, with its client's key; closed when the key is no
/// ML-DSA-65 key.
fn keyed(c: quinn::Connection, ep: &quinn::Endpoint) -> Option<QuicConn> {
    let peer = c.peer_identity().and_then(|id| id.downcast::<Vec<CertificateDer<'static>>>().ok()).and_then(|certs| certs.first().and_then(|d| key_of_spki(d.as_ref())));
    match peer {
        Some(peer) => Some(QuicConn { c, peer, ep: ep.clone() }),
        None => {
            c.close(0u32.into(), b"key");
            None
        }
    }
}

/// A client handshake on `ep` to `to`, which must present `key` (ends at `IDLE_TIMEOUT` of
/// silence): as `own`'s transport key, else a fresh one, offering `offer`; the server may open
/// streams and send within `dialer_limits`. The connection and the protocol the server chose.
async fn connect(ep: &quinn::Endpoint, to: SocketAddr, key: PublicKey, own: Option<&crate::StaticSecret>, alpn: crate::p2p::Alpn, offer: &[&[u8]]) -> Result<(QuicConn, Vec<u8>), Error> {
    let limits = crate::p2p::dialer_limits(alpn, own.is_some());
    let me = match own {
        Some(s) => keypair(s.as_bytes())?.1,
        None => keypair(&*random_seed()?)?.1,
    };
    let pin = PinnedKey::new(key);
    let cfg = client_config(me, pin.clone(), offer, limits)?;
    let connecting = ep.connect_with(cfg, to, SNI_NAME).map_err(|e| Error::BadUrl(format!("{to}: {e}")))?;
    match connecting.await {
        Ok(c) => {
            let proto = protocol(&c).unwrap_or_default();
            Ok((QuicConn { c, peer: key, ep: ep.clone() }, proto))
        }
        Err(_) if pin.mismatched() => Err(Error::KeyMismatch),
        Err(e) => Err(handshake_err(e)),
    }
}

/// The QUIC transport. Each dial uses its own UDP socket, so a listener cannot link a dialer's
/// connections by source port.
#[derive(Clone, Copy, Debug, Default)]
pub struct Quic;

impl Quic {
    pub fn new() -> Quic {
        Quic
    }
}

impl Transport for Quic {
    type Conn = QuicConn;
    type Listener = QuicListener;

    /// Dials from a fresh UDP socket.
    async fn dial_within(&self, addr: &Address, within: crate::Within) -> Result<QuicConn, Error> {
        let sa = resolve(&addr.url, within).await?;
        let bind: SocketAddr = if sa.is_ipv6() { (std::net::Ipv6Addr::UNSPECIFIED, 0).into() } else { (std::net::Ipv4Addr::UNSPECIFIED, 0).into() };
        let ep = quinn::Endpoint::client(bind).map_err(|e| Error::Io(e.to_string()))?;
        connect(&ep, sa, addr.key, None, crate::p2p::Alpn::Osis, &[ALPN]).await.map(|(c, _)| c)
    }

    async fn listen(&self, cfg: ListenConfig) -> Result<QuicListener, Error> {
        let sock = bind_sock(resolve(&cfg.url, crate::Within::Anywhere).await?, Some(&cfg.secret), &[ALPN])?;
        let addr = Address { url: format!("{SCHEME}://{}", sock.local), key: cfg.secret.public_key() };
        Ok(QuicListener { sock, addr })
    }
}

pub struct QuicListener {
    sock: QuicSock,
    addr: Address,
}

impl Listener for QuicListener {
    type Conn = QuicConn;

    /// Clients whose handshake fails or stalls are skipped.
    async fn accept(&mut self) -> Result<QuicConn, Error> {
        self.sock.accept().await.map(|(c, ..)| c)
    }

    fn address(&self) -> Address {
        self.addr.clone()
    }

    /// Its endpoint serves under the new key (quinn's server config swapped).
    async fn relisten(&mut self, cfg: &ListenConfig) -> Result<bool, Error> {
        if resolve(&cfg.url, crate::Within::Anywhere).await? != self.sock.local {
            return Ok(false);
        }
        self.sock.serve_as(&cfg.secret)?;
        self.addr.key = cfg.secret.public_key();
        Ok(true)
    }

    fn close(&self) {
        self.sock.close();
    }

    async fn shutdown(&self) {
        end(&self.sock.ep).await;
    }
}

impl Drop for QuicListener {
    fn drop(&mut self) {
        self.close();
    }
}

#[derive(Clone)]
pub struct QuicConn {
    pub(crate) c: quinn::Connection,
    pub(crate) peer: PublicKey,
    ep: quinn::Endpoint,
}

/// Closes `ep` and waits until nothing of it is left: its tasks, which send each close, run on a runtime about to go.
/// quinn ends each connection three probe timeouts after its close, whether or not its peer answers. The peer's
/// acknowledgements set how long that is: whoever waits bounds it.
async fn end(ep: &quinn::Endpoint) {
    ep.close(0u32.into(), b"");
    ep.wait_idle().await;
}

impl QuicConn {
    /// Tests only: the UDP bytes and datagrams sent and received so far.
    #[doc(hidden)]
    pub fn sent_and_received(&self) -> [(u64, u64); 2] {
        let s = self.c.stats();
        [(s.udp_tx.bytes, s.udp_tx.datagrams), (s.udp_rx.bytes, s.udp_rx.datagrams)]
    }
}

/// A failed handshake: the peer's protocol or TLS failures are `Protocol` (BadInput, not
/// retried), loss of contact `Unreachable`.
fn handshake_err(e: quinn::ConnectionError) -> Error {
    use quinn::ConnectionError as E;
    match e {
        E::VersionMismatch | E::TransportError(_) | E::ConnectionClosed(_) | E::ApplicationClosed(_) => Error::Protocol(e.to_string()),
        E::Reset | E::TimedOut => Error::Unreachable(e.to_string()),
        E::LocallyClosed => Error::Closed,
        E::CidsExhausted => Error::Io(e.to_string()),
    }
}

impl Connection for QuicConn {
    type Send = QuicSend;
    type Recv = QuicRecv;

    fn peer_key(&self) -> PublicKey {
        self.peer
    }

    async fn open_stream(&self) -> Result<(QuicSend, QuicRecv), Error> {
        let (s, r) = self.c.open_bi().await.map_err(conn_err)?;
        Ok((QuicSend(s), QuicRecv(r)))
    }

    async fn accept_stream(&self) -> Result<(QuicSend, QuicRecv), Error> {
        let (s, r) = self.c.accept_bi().await.map_err(conn_err)?;
        Ok((QuicSend(s), QuicRecv(r)))
    }

    fn close(&self) {
        self.c.close(0u32.into(), b"");
    }

    async fn shutdown(&self) {
        end(&self.ep).await;
    }
}

/// UDP sockets for `p2p` over QUIC: each socket one quinn endpoint, which dials and, when bound
/// with a secret, accepts (ALPN `osis` or `osis-relay`; a LAN listener's `osis-lan` only) on the
/// same port. Needs a tokio runtime.
#[derive(Clone, Debug)]
pub struct QuicUdp {
    start: std::time::Instant,
}

impl Default for QuicUdp {
    fn default() -> QuicUdp {
        QuicUdp { start: std::time::Instant::now() }
    }
}

impl QuicUdp {
    pub fn new() -> QuicUdp {
        QuicUdp::default()
    }
}

/// An address as quinn reports it on a dual-stack socket, IPv4-mapped addresses as IPv4.
fn canonical(a: SocketAddr) -> SocketAddr {
    SocketAddr::new(a.ip().to_canonical(), a.port())
}

impl crate::p2p::Udp for QuicUdp {
    type Sock = QuicSock;

    async fn lan(&self, port: u16) -> Result<std::sync::Arc<dyn crate::lan::LanSocket>, Error> {
        crate::lan::Lan::bind(port).await.map(|s| std::sync::Arc::new(s) as std::sync::Arc<dyn crate::lan::LanSocket>)
    }

    fn bind(&self, at: SocketAddr, secret: Option<&crate::StaticSecret>) -> Result<QuicSock, Error> {
        bind_sock(at, secret, &[ALPN, crate::p2p::RELAY_ALPN])
    }

    fn bind_lan(&self, at: SocketAddr, secret: &crate::StaticSecret) -> Result<QuicSock, Error> {
        bind_sock(at, Some(secret), &[crate::p2p::LAN_ALPN])
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn sleep_ms(&self, ms: u64) -> impl std::future::Future<Output = ()> + Send + 'static {
        tokio::time::sleep(Duration::from_millis(ms))
    }

    fn spawn(&self, f: impl std::future::Future<Output = ()> + Send + 'static) {
        tokio::spawn(f);
    }

    fn seed(&self) -> Result<[u8; 32], Error> {
        random_seed().map(|s| *s)
    }
}

/// A `QuicUdp` socket at `at`; with `secret` it accepts connections of the protocols `serves`.
fn bind_sock(at: SocketAddr, secret: Option<&crate::StaticSecret>, serves: &'static [&'static [u8]]) -> Result<QuicSock, Error> {
    let server = match secret {
        Some(s) => Some(server_config(keypair(s.as_bytes())?.1, serves)?),
        None => None,
    };
    // bound here, as quinn binds (an IPv6 socket serves both families), so punches can go
    // out of the same socket
    let raw = socket2::Socket::new(socket2::Domain::for_address(at), socket2::Type::DGRAM, Some(socket2::Protocol::UDP))?;
    if at.is_ipv6() {
        let _ = raw.set_only_v6(false);
    }
    raw.bind(&at.into())?;
    let udp: std::net::UdpSocket = raw.into();
    let punch = udp.try_clone()?;
    let at = udp.local_addr()?;
    let config = secret.map_or_else(quinn::EndpointConfig::default, |s| endpoint_config(s.as_bytes(), at));
    let ep = quinn::Endpoint::new(config, server, udp, std::sync::Arc::new(quinn::TokioRuntime))?;
    let local = ep.local_addr()?;
    let rx = match secret {
        Some(_) => accept_loop(ep.clone()),
        None => tokio::sync::mpsc::channel(1).1,
    };
    Ok(QuicSock { ep, punch, local, serves, rx: tokio::sync::Mutex::new(rx) })
}

/// The protocol a connection's handshake settled on.
fn protocol(c: &quinn::Connection) -> Option<Vec<u8>> {
    c.handshake_data().and_then(|h| h.downcast::<quinn::crypto::rustls::HandshakeData>().ok()).and_then(|h| h.protocol)
}

/// One quinn endpoint (`QuicUdp`). Dropping it leaves its connections up (quinn's endpoint
/// lives while they do); `close` ends them all.
pub struct QuicSock {
    ep: quinn::Endpoint,
    /// The endpoint's socket, for punches.
    punch: std::net::UdpSocket,
    local: SocketAddr,
    /// The protocols it accepts, when bound with a secret.
    serves: &'static [&'static [u8]],
    rx: tokio::sync::Mutex<tokio::sync::mpsc::Receiver<Accepted>>,
}

impl Sock for QuicSock {
    type Conn = QuicConn;

    fn local(&self) -> SocketAddr {
        self.local
    }

    async fn dial(&self, to: SocketAddr, key: PublicKey, own: Option<crate::StaticSecret>, alpn: crate::p2p::Alpn) -> Result<(QuicConn, crate::p2p::Alpn), Error> {
        let (c, proto) = connect(&self.ep, to, key, own.as_ref(), alpn, alpn.offer()).await?;
        let got = crate::p2p::Alpn::of(&proto).ok_or_else(|| Error::Protocol("no protocol".into()))?;
        Ok((c, got))
    }

    async fn accept(&self) -> Result<(QuicConn, crate::p2p::Alpn, SocketAddr), Error> {
        self.rx.lock().await.recv().await.ok_or(Error::Closed)
    }

    /// Best effort, as any UDP datagram: a send that fails is a punch lost on the way.
    fn punch(&self, to: SocketAddr) {
        let to = match to {
            SocketAddr::V4(v) if self.local.is_ipv6() => SocketAddr::new(std::net::IpAddr::V6(v.ip().to_ipv6_mapped()), v.port()),
            _ => to,
        };
        let _ = self.punch.send_to(&crate::p2p::PUNCH, to);
    }

    fn serve_as(&self, secret: &crate::StaticSecret) -> Result<(), Error> {
        self.ep.set_server_config(Some(server_config(keypair(secret.as_bytes())?.1, self.serves)?));
        Ok(())
    }

    fn close(&self) {
        self.ep.close(0u32.into(), b"");
    }

    async fn shutdown(&self) {
        end(&self.ep).await;
    }
}

#[cfg(test)]
mod tests {
    //! Handshake failure modes (by hand: localhost sockets). spec/sync-transport.md §2.
    #![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
    use super::*;
    use crate::{Connection, Listener, SendStream, StaticSecret, Transport};

    fn rt() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
    }

    async fn listener(seed: u8) -> (QuicListener, SocketAddr) {
        let cfg = ListenConfig { url: "quic://127.0.0.1:0".into(), secret: StaticSecret::from_bytes([seed; 32]) };
        let l = Quic::new().listen(cfg).await.unwrap();
        let sa = resolve(&l.address().url, crate::Within::Anywhere).await.unwrap();
        (l, sa)
    }

    /// Accepts any listener key; optionally blocks its thread (a client that never finishes).
    #[derive(Debug)]
    struct Lax(bool);

    impl ServerCertVerifier for Lax {
        fn verify_server_cert(&self, _: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
            if self.0 {
                std::thread::sleep(Duration::from_secs(8));
            }
            Ok(ServerCertVerified::assertion())
        }
        raw_ml_dsa_only!();
    }

    // spec/sync-transport.md §2: a peer failing the protocol (wrong ALPN) is a protocol error, not retried.
    #[test]
    #[ignore = "by hand: real sockets"]
    fn wrong_alpn_is_protocol_error() {
        rt().block_on(async {
            let (_l, sa) = listener(1).await;
            let me = keypair(&[2; 32]).unwrap().1;
            let r = handshake(sa, me, Arc::new(Lax(false)), b"nope").await;
            let e = r.err().unwrap();
            assert!(matches!(e, Error::Protocol(_)), "{e:?}");
            assert_eq!(osis_base::Classified::class(&e), osis_base::ErrorClass::BadInput);
        });
    }

    // spec/sync-transport.md §1: a stalled handshake does not block accepting others.
    #[test]
    #[ignore = "by hand: real sockets"]
    fn stalled_handshake_does_not_block_accept() {
        let main = rt();
        let (mut l, sa) = main.block_on(listener(3));
        // the stalled client runs on its own thread and runtime; its verifier blocks it
        let stall = std::thread::spawn(move || {
            rt().block_on(async move {
                let me = keypair(&[4; 32]).unwrap().1;
                let _ = handshake(sa, me, Arc::new(Lax(true)), ALPN).await;
            })
        });
        main.block_on(async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let addr = l.address();
            let c = Quic::new().dial(&addr).await.unwrap();
            let s = tokio::time::timeout(Duration::from_secs(2), l.accept()).await.unwrap().unwrap();
            assert_ne!(s.peer_key(), addr.key);
            drop(c);
        });
        stall.join().unwrap();
    }

    // spec/sync-transport.md §2 (stateless reset): a node back at its address under its key after
    // a crash resets a connection of its earlier run at the dialer's next packet, not at the idle
    // timeout.
    #[test]
    #[ignore = "by hand: real sockets"]
    fn a_restarted_listener_resets_its_earlier_connections() {
        let multi = || tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let earlier = multi();
        let (l, sa) = earlier.block_on(listener(6));
        let addr = l.address();
        let client = rt();
        let c = client.block_on(Quic::new().dial(&addr)).unwrap();
        // the earlier run ends unpolled: no close goes out; its socket goes with its last handle
        earlier.shutdown_timeout(Duration::from_secs(5));
        drop(l);
        let later = multi();
        let cfg = ListenConfig { url: format!("quic://{sa}"), secret: StaticSecret::from_bytes([6; 32]) };
        let _l2 = later.block_on(Quic::new().listen(cfg)).unwrap();
        let why = client.block_on(async {
            let (mut s, _r) = c.open_stream().await.unwrap();
            let _ = s.write_all(b"x").await;
            c.c.closed().await
        });
        assert!(matches!(why, quinn::ConnectionError::Reset), "{why:?}");
    }

    // spec/sync-transport.md §2 (stateless reset): the reset key is the same for a socket back at
    // its address under its secret, and differs between a node's sockets (one secret, other
    // addresses), so one never answers a connection ID of another with its valid token.
    #[test]
    fn the_reset_key_is_of_the_secret_and_the_socket_address() {
        let tag = |s: u8, at: &str| aws_lc_rs::hmac::sign(&reset_key(&[s; 32], at.parse().unwrap()), b"cid").as_ref().to_vec();
        assert_eq!(tag(1, "127.0.0.1:4040"), tag(1, "127.0.0.1:4040"));
        assert_ne!(tag(1, "127.0.0.1:4040"), tag(1, "127.0.0.1:4041"));
        assert_ne!(tag(1, "127.0.0.1:4040"), tag(1, "[::1]:4040"));
        assert_ne!(tag(1, "127.0.0.1:4040"), tag(2, "127.0.0.1:4040"));
    }

    fn lax_client(early: bool, me: Option<Arc<CertifiedKey>>) -> quinn::ClientConfig {
        let b = rustls::ClientConfig::builder_with_provider(provider())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Lax(false)));
        let mut tls = match me {
            Some(me) => b.with_client_cert_resolver(Arc::new(rustls::client::AlwaysResolvesClientRawPublicKeys::new(me))),
            None => b.with_no_client_auth(),
        };
        tls.alpn_protocols = vec![ALPN.to_vec()];
        tls.enable_early_data = early;
        quinn::ClientConfig::new(Arc::new(quinn::crypto::rustls::QuicClientConfig::try_from(tls).unwrap()))
    }

    fn endpoint() -> quinn::Endpoint {
        quinn::Endpoint::client((std::net::Ipv4Addr::UNSPECIFIED, 0).into()).unwrap()
    }

    /// A client handshake to `sa` from a fresh socket, the listener's key checked by `verifier`.
    async fn handshake(sa: SocketAddr, me: Arc<CertifiedKey>, verifier: Arc<dyn ServerCertVerifier>, alpn: &[u8]) -> Result<quinn::Connection, Error> {
        let cfg = client_config(me, verifier, &[alpn], Limits::SESSIONS).unwrap();
        endpoint().connect_with(cfg, sa, SNI_NAME).unwrap().await.map_err(handshake_err)
    }

    // spec/sync-transport.md §2 (mutual auth): a client presenting no key is refused: the serving side yields
    // no connection and the client's is closed.
    #[test]
    #[ignore = "by hand: real sockets"]
    fn client_without_key_refused() {
        rt().block_on(async {
            let (mut l, sa) = listener(6).await;
            let ep = endpoint();
            let connecting = ep.connect_with(lax_client(false, None), sa, SNI_NAME).unwrap();
            if let Ok(Ok(c)) = tokio::time::timeout(Duration::from_secs(5), connecting).await {
                tokio::time::timeout(Duration::from_secs(5), c.closed()).await.unwrap();
            }
            assert!(!matches!(tokio::time::timeout(Duration::from_secs(1), l.accept()).await, Ok(Ok(_))));
        });
    }

    /// A client key of another scheme rustls knows, as a raw key.
    fn ed25519_key() -> Arc<CertifiedKey> {
        const ED25519_PKCS8: [u8; 16] = [0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20];
        let der = PrivatePkcs8KeyDer::from([&ED25519_PKCS8[..], &[1; 32]].concat());
        let key = rustls::crypto::aws_lc_rs::sign::any_eddsa_type(&der).unwrap();
        let spki = key.public_key().unwrap().to_vec();
        Arc::new(CertifiedKey::new(vec![CertificateDer::from(spki)], key))
    }

    // spec/sync-transport.md §2 (mutual auth): ML-DSA-65 only: a client presenting a raw Ed25519 key is refused.
    #[test]
    #[ignore = "by hand: real sockets"]
    fn a_client_key_of_another_scheme_refused() {
        rt().block_on(async {
            let (mut l, sa) = listener(9).await;
            let ep = endpoint();
            let connecting = ep.connect_with(lax_client(false, Some(ed25519_key())), sa, SNI_NAME).unwrap();
            if let Ok(Ok(c)) = tokio::time::timeout(Duration::from_secs(5), connecting).await {
                tokio::time::timeout(Duration::from_secs(5), c.closed()).await.unwrap();
            }
            assert!(!matches!(tokio::time::timeout(Duration::from_secs(1), l.accept()).await, Ok(Ok(_))));
        });
    }

    // spec/sync-transport.md §1, §2: a key's name is the BLAKE3 of its SPKI, the same by either implementation of
    // ML-DSA; the dialing verifier takes exactly the pinned key, the listening one any ML-DSA-65 key, neither one in another
    // encoding or of another scheme; both offer only the mldsa65 scheme and need raw keys.
    #[test]
    fn verifiers_take_ml_dsa_keys_only() {
        let ((k, ck), (_, other)) = (keypair(&[1; 32]).unwrap(), keypair(&[2; 32]).unwrap());
        let (spki, other) = (ck.cert[0].clone(), other.cert[0].clone());
        assert_eq!((k, k), (public_key(&[1; 32]), osis_base::hash::hash(&spki)));
        let changed = |f: &dyn Fn(&mut Vec<u8>)| {
            let mut b = spki.to_vec();
            f(&mut b);
            CertificateDer::from(b)
        };
        // ML-DSA-87's OID over the same bytes; a byte more; a byte less; an Ed25519 key
        let bad = [changed(&|b| b[16] = 0x13), changed(&|b| b.push(0)), changed(&|b| _ = b.pop()), ed25519_key().cert[0].clone()];
        let name = ServerName::try_from(SNI_NAME).unwrap();
        let dialing = |c: &CertificateDer<'_>| {
            let pin = PinnedKey::new(k);
            let ok = pin.verify_server_cert(c, &[], &name, &[], UnixTime::now()).is_ok();
            assert_eq!(pin.mismatched(), !ok);
            ok
        };
        assert!(dialing(&spki) && !dialing(&other) && !bad.iter().any(dialing));
        let listening = |c: &CertificateDer<'_>| AnyClientKey.verify_client_cert(c, &[], UnixTime::now()).is_ok();
        assert!(listening(&spki) && listening(&other) && !bad.iter().any(listening));
        assert!(AnyClientKey.offer_client_auth() && AnyClientKey.client_auth_mandatory());
        let pin = PinnedKey::new(k);
        assert_eq!((pin.supported_verify_schemes(), pin.requires_raw_public_keys()), (vec![SignatureScheme::ML_DSA_65], true));
        assert_eq!((AnyClientKey.supported_verify_schemes(), AnyClientKey.requires_raw_public_keys()), (vec![SignatureScheme::ML_DSA_65], true));
    }

    /// A TLS handshake of `client` and `server` in memory: both ends of it, or the first error.
    fn shake(client: rustls::ClientConfig, server: rustls::ServerConfig) -> Result<(rustls::ClientConnection, rustls::ServerConnection), rustls::Error> {
        let mut c = rustls::ClientConnection::new(Arc::new(client), ServerName::try_from(SNI_NAME).unwrap()).unwrap();
        let mut s = rustls::ServerConnection::new(Arc::new(server)).unwrap();
        while c.is_handshaking() || s.is_handshaking() {
            let mut out = Vec::new();
            while c.wants_write() {
                c.write_tls(&mut out).unwrap();
            }
            let mut r = &out[..];
            while !r.is_empty() {
                s.read_tls(&mut r).unwrap();
                s.process_new_packets()?;
            }
            out.clear();
            while s.wants_write() {
                s.write_tls(&mut out).unwrap();
            }
            let mut r = &out[..];
            while !r.is_empty() {
                c.read_tls(&mut r).unwrap();
                c.process_new_packets()?;
            }
        }
        Ok((c, s))
    }

    /// A resolver presenting one key and signing with another's.
    fn swapped() -> Arc<CertifiedKey> {
        let (mine, theirs) = (keypair(&[7; 32]).unwrap().1, keypair(&[1; 32]).unwrap().1);
        Arc::new(CertifiedKey::new(theirs.cert.clone(), mine.key.clone()))
    }

    // spec/sync-transport.md §2: what a handshake settles on is X25519MLKEM768, ChaCha20-Poly1305 and ML-DSA-65 keys;
    // whichever suite a dialer puts first; a side presenting a key it does not hold, or knowing classical exchanges
    // only, dialing or listening, gets no connection.
    #[test]
    fn a_handshake_is_post_quantum_or_none() {
        let (k, me) = keypair(&[1; 32]).unwrap();
        let dialer = keypair(&[2; 32]).unwrap().1;
        let client = |me: &Arc<CertifiedKey>| client_tls(me.clone(), PinnedKey::new(k), &[ALPN]).unwrap();
        let server = |me: &Arc<CertifiedKey>| server_tls(me.clone(), &[ALPN]).unwrap();
        let (c, s) = shake(client(&dialer), server(&me)).unwrap();
        assert_eq!(c.negotiated_key_exchange_group().unwrap().name(), rustls::NamedGroup::X25519MLKEM768);
        assert_eq!(c.negotiated_cipher_suite().unwrap().suite(), rustls::CipherSuite::TLS13_CHACHA20_POLY1305_SHA256);
        assert_eq!(key_of_spki(&s.peer_certificates().unwrap()[0]), Some(public_key(&[2; 32])));
        assert!(shake(client(&dialer), server(&swapped())).is_err(), "a listener without the pinned key's secret");
        assert!(shake(client(&swapped()), server(&me)).is_err(), "a dialer without its key's secret");
        assert!(shake(client(&dialer), server(&keypair(&[3; 32]).unwrap().1)).is_err(), "a listener of another key");
        // another peer's software, dialing and listening: the suite settled on, if any
        let other = |change: fn(&mut rustls::crypto::CryptoProvider)| {
            let mut p = (*provider()).clone();
            change(&mut p);
            let p = Arc::new(p);
            let c = rustls::ClientConfig::builder_with_provider(p.clone()).with_protocol_versions(&[&rustls::version::TLS13]).unwrap();
            let mut c = c.dangerous().with_custom_certificate_verifier(PinnedKey::new(k)).with_client_cert_resolver(Arc::new(rustls::client::AlwaysResolvesClientRawPublicKeys::new(dialer.clone())));
            let s = rustls::ServerConfig::builder_with_provider(p).with_protocol_versions(&[&rustls::version::TLS13]).unwrap();
            let mut s = s.with_client_cert_verifier(Arc::new(AnyClientKey)).with_cert_resolver(Arc::new(rustls::server::AlwaysResolvesServerRawPublicKeys::new(me.clone())));
            (c.alpn_protocols, s.alpn_protocols) = (vec![ALPN.to_vec()], vec![ALPN.to_vec()]);
            [shake(c, server(&me)), shake(client(&dialer), s)].map(|r| r.ok().map(|(c, _)| c.negotiated_cipher_suite().unwrap().suite()))
        };
        let chacha = Some(rustls::CipherSuite::TLS13_CHACHA20_POLY1305_SHA256);
        assert_eq!(other(|p| p.cipher_suites.reverse())[0], chacha, "a dialer that puts AES first");
        use rustls::crypto::aws_lc_rs::kx_group;
        assert_eq!(other(|p| p.kx_groups.push(kx_group::X25519)), [chacha; 2], "a classical exchange offered beside");
        assert_eq!(other(|p| p.kx_groups = vec![kx_group::X25519, kx_group::SECP256R1]), [None; 2], "classical exchanges alone");
    }

    // spec/sync-transport.md §2 (no 0-rtt): the serving side issues no session tickets, so a client asking for
    // 0-RTT cannot use it on its next connection.
    #[test]
    #[ignore = "by hand: real sockets"]
    fn no_zero_rtt() {
        rt().block_on(async {
            let (mut l, sa) = listener(7).await;
            let me = keypair(&[8; 32]).unwrap().1;
            let cfg = lax_client(true, Some(me));
            let ep = endpoint();
            let c1 = ep.connect_with(cfg.clone(), sa, SNI_NAME).unwrap().await.unwrap();
            let _s = tokio::time::timeout(Duration::from_secs(2), l.accept()).await.unwrap().unwrap();
            // a round trip, so post-handshake messages (session tickets, were any sent) have arrived
            let _ = c1.open_bi().await;
            tokio::time::sleep(Duration::from_millis(300)).await;
            c1.close(0u32.into(), b"");
            let connecting = ep.connect_with(cfg, sa, SNI_NAME).unwrap();
            assert!(connecting.into_0rtt().is_err(), "0-RTT offered");
        });
    }

    // spec/sync-transport.md §2 (port 4040 when absent, an IPv6 address in brackets), length cap
    #[test]
    fn url_forms() {
        assert_eq!(host_port("quic://example.org:4433").unwrap(), "example.org:4433");
        assert_eq!(host_port("quic://[::1]:4433").unwrap(), "[::1]:4433");
        assert!(host_port("quic://::1:4433").is_err());
        assert!(host_port("quic://::1").is_err());
        assert_eq!(host_port("quic://example.org").unwrap(), "example.org:4040");
        assert_eq!(host_port("quic://[::1]").unwrap(), "[::1]:4040");
        assert!(host_port("quic://example.org:").is_err());
        assert!(host_port("quic://").is_err() && host_port("quic://:4433").is_err(), "no host");
        assert!(host_port("quic://example.org/x").is_err() && host_port("quic://example.org/x:4433").is_err(), "a path");
        assert!(host_port("quic://example.org:x").is_err());
        assert!(host_port("quic://example.org:4433/x").is_err());
        assert!(host_port(&format!("quic://{}:1", "a".repeat(300))).is_err());
        assert_eq!(explicit_port("quic://example.org"), "quic://example.org:4040");
        assert_eq!(explicit_port("quic://[::1]"), "quic://[::1]:4040");
        for u in ["quic://example.org:4433", "quic://[::1]:1", "mem://x", "quic://"] {
            assert_eq!(explicit_port(u), u);
        }
    }
}
