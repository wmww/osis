//! Wire and session (spec/wire.md §11.1-§11.2, spec/sync-streams.md §1-§2, spec/sync-opens.md
//! §1 Dial timeout, §2 Connection proofs, spec/sync-transport.md §1): one connection's frames,
//! Hello and its negotiation, connection proofs, request ids and where each message goes, the
//! window, pushes, the stall clock, unanswered requests received, clock samples; and the
//! deadlines of dials not up yet.
//!
//! Pure: messages in, frames out. No I/O and no clock read: time comes in an input (`Cx::now`,
//! `Sessions::set_now`), and what the transport took on a connection as `Sessions::taken`.
//!
//! State, per connection, in memory: Hello and the challenges, proofs shown and proven, request
//! ids and their order, the window, the stall clock, unanswered-in bytes, the bytes written and
//! taken. Depends on osis-proto and the engine's proof calls (`provers`).

use crate::types::{ConnId, Cx, NodeKey, Out};
use osis_base::{Mono, Time};
use osis_proto::frame::MAX_HELLO_BODY;
use osis_proto::limits::{MAX_ID, MAX_MESSAGE, MAX_PROOFS, NO_RECORD_ID, REPLY_BUDGET, SMALL_REPLY, TOP_BIT, WINDOW};
use osis_proto::msg::{Flow, answers, peek_head};
use osis_proto::prove::verified;
use osis_proto::{ClockSamples, Code, FrameDecoder, Hello, Msg, OFFSET_REPORT_MS, OffsetSample, PROTOCOL_VERSION, Proof, Prover, encode_frame, negotiate};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// A request's id on its connection (spec/wire.md §11.2).
pub type RequestId = osis_proto::msg::Id;

/// How long the oldest answer the peer owes may stand without moving, and a connection may wait
/// for the peer's Hello, before it closes (spec/sync-streams.md §1 Stall, spec/sync-transport.md
/// §1). Local policy: "minutes". At 0 every connection with an answer owed closes at once; at
/// infinity a peer that answers nothing holds the connection, and every wait on it, for good.
pub const STALL_TIMEOUT_MS: u64 = 2 * 60 * 1000;

/// How long a dial may take to come up, whatever steps the transport takes, before it closes as
/// failed (spec/sync-opens.md §1 Dial timeout). Local policy, the stall bound: at 0 no dial comes
/// up; at infinity one silent route or peer stalls that peer for good.
pub const DIAL_TIMEOUT_MS: u64 = STALL_TIMEOUT_MS;

/// Pings a dialer sends on a connection, one at a time, for its clock offset estimate
/// (spec/sync-streams.md §1; `ClockSamples` reports after three). At 0 no offset is estimated;
/// at infinity a connection never goes idle.
pub const PINGS: u32 = 3;

/// Unwritten bytes a peer must allow before it may close a connection, beside the closer's own
/// bytes in flight (spec/sync-streams.md §1 Closing).
const CLOSING: u64 = (WINDOW + 2 * (MAX_MESSAGE + 4)) as u64;
/// What the requests a peer receives before it answers any may come to (spec/sync-streams.md §1
/// Unanswered requests).
const UNANSWERED: u64 = (WINDOW + 2 * MAX_MESSAGE + 4) as u64;
/// Other bytes received or taken that still move the stall clock since it last moved by its own
/// events (spec/sync-streams.md §1 Stall).
const OTHER_BYTES: u64 = CLOSING + UNANSWERED;

/// One message received, by role.
#[derive(Clone, Debug)]
pub enum Incoming {
    /// The peer's proofs are done (`Session::proven`): opens begins.
    Proved,
    /// A request of the peer's: answered with `Session::answer` and its id.
    Request(RequestId, Msg),
    /// The answer to a request the module `To` sent. A Pull or Fetch the peer skipped (a later
    /// one answered first, spec/sync-streams.md §4 Answer order) is answered here as refused (Error 14) or
    /// as answered with none of its IDs.
    Reply(To, RequestId, Msg),
    Push(Msg),
}

/// What a module waits on the peer for beside replies (spec/sync-streams.md §1 Stall: what the
/// peer owes): each its own place in the stall clock's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Owes {
    /// Its first actor names, answers to this side's statement pages, its size of a round this side began, its
    /// list (spec/sync-opens.md §2, §4).
    Statements,
    /// An Applied reporting each message asking `report`, or a Pull ending it
    /// (spec/sync-streams.md §4 Reports).
    Reports,
    /// Its next Pull while this side's stream to it is not followed with a member shared
    /// (spec/sync-streams.md §4 Pushes, Joining).
    Pull,
}

/// One thing the peer owes, in the stall clock's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Due {
    Reply(RequestId),
    Owed(Owes),
}

/// The module a received message goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    /// Proved; Resume, Actors, Challenge, NoRecord; Units, Ended, Show.
    Opens,
    /// Pull, Fetch, Want; Stream, Applied.
    Streams,
    /// Delete; answers to this side's.
    Read,
    /// The client port (spec/wire.md §11.2 kinds 24-29), the node's owner's (`Node::port`): the
    /// peer's Auth, Call, Sub and Unsub to answer; on a client connection (`Session::client`)
    /// the answers to the owner's own and the node's Notifies.
    Port,
}

impl Incoming {
    /// Which module takes this message; `None` for one no module takes.
    pub fn to(&self) -> Option<To> {
        match self {
            Incoming::Proved => Some(To::Opens),
            Incoming::Reply(to, ..) => Some(*to),
            Incoming::Request(_, m) | Incoming::Push(m) => match m.kind() {
                34 | 36 | 37 | 40 | 52..=54 => Some(To::Opens),
                19 | 41 | 43 | 44 | 47 => Some(To::Streams),
                14 => Some(To::Read),
                24 | 25 | 27 | 28 if matches!(self, Incoming::Request(..)) => Some(To::Port),
                29 if matches!(self, Incoming::Push(..)) => Some(To::Port),
                _ => None,
            },
        }
    }
}

/// Why a session closes its connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Close(pub &'static str);

/// The signed proofs the peer made on this connection (spec/sync-opens.md §2), each signature verified here.
/// What they give is judged by the roster (`Engine::peer_actors`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Proven {
    /// The peer's node thing: its first proof's, where the key that signed made it.
    pub node: Option<osis_base::Tid>,
    pub signed: osis_engine::sync::Presented,
}

impl Proven {
    pub fn is_empty(&self) -> bool {
        self.signed.is_empty()
    }
}

/// What this node proves by signature, each as a key actor and the things it claims.
pub type Claims = BTreeSet<(osis_base::KeyActorId, Vec<osis_base::Tid>)>;

/// The claims of this node's proofs now.
pub fn claims(provers: &[osis_engine::sync::Prover]) -> Claims {
    provers.iter().map(|p| (p.key.id(), p.record.iter().map(|r| r.tid()).chain(p.path.iter().copied()).collect())).collect()
}

/// What binds a signature or tag to this connection (spec/wire.md §11.1 Transport key,
/// spec/sync-opens.md §3-§5): both Hello challenges and the listener's transport key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding {
    pub dialer_challenge: [u8; 32],
    pub listener_challenge: [u8; 32],
    pub listener_key: [u8; 32],
}

impl Binding {
    /// What a side signs for the other on this connection, `by_listener` the one signing: its receiver alone can
    /// check it so (`osis_crypto::proof_digest`).
    pub fn said(&self, by_listener: bool) -> [u8; 32] {
        osis_crypto::proof_digest(by_listener, if by_listener { &self.dialer_challenge } else { &self.listener_challenge }, &self.listener_key)
    }
}

/// Where the proof exchange stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Proofs {
    /// Before the peer's Hello.
    Hello,
    /// The dialer's Prove out (dialer), or not received yet (listener).
    Proving,
    Done,
}

/// A request this side made: waiting for the window, or sent and not answered.
#[derive(Clone, Debug)]
struct Req {
    kind: u64,
    /// The module its answer goes to; `None`: the session's own (Prove, Ping).
    by: Option<To>,
    /// Its frame length plus its reply allowance (spec/sync-streams.md §1 Requester).
    cost: u64,
    sent: Option<Sent>,
}

#[derive(Clone, Copy, Debug)]
struct Sent {
    seq: u64,
    /// Where its frame ends in the bytes written on the connection.
    end: u64,
    /// The transport took it whole while it was the oldest: that moved the stall clock once.
    taken: bool,
}

/// One connection's session.
#[derive(Clone, Debug)]
pub struct Session {
    pub conn: ConnId,
    pub peer: NodeKey,
    pub dialer: bool,
    pub rank: u8,
    listener_key: NodeKey,
    challenge: [u8; 32],
    binding: Option<Binding>,
    frames: FrameDecoder,
    proofs: Proofs,
    proven: Proven,
    acted_for: Option<Claims>,
    /// The wall clock (Hello, Ping and Pong carry it) and the monotonic one (the stall clock).
    now: Time,
    mono: Mono,
    up_at: Mono,
    next_low: RequestId,
    next_top: RequestId,
    reqs: BTreeMap<RequestId, Req>,
    /// Requests made and not sent yet, for the window, in the order made, with their frames.
    waiting: VecDeque<(RequestId, Vec<u8>)>,
    /// What the peer owes (requests sent and not answered, and `owed`), by when it came to be
    /// owed: the stall clock follows the first.
    order: BTreeMap<u64, Due>,
    /// What modules wait on the peer for, each with its progress (a new value: the oldest of it
    /// was answered) and its place in `order`.
    owed: BTreeMap<Owes, (u64, Sent)>,
    /// Pulls and Fetches sent and not answered, oldest first: answered in order.
    ordered: VecDeque<RequestId>,
    seq: u64,
    in_flight: u64,
    /// When the oldest answer owed last moved, and other bytes received or taken since it last
    /// moved by its own events.
    moved: Mono,
    other: u64,
    /// The peer's requests not answered yet, with their costs.
    unanswered: BTreeMap<RequestId, u64>,
    unanswered_bytes: u64,
    bytes: Vec<u8>,
    /// Why a module closes this connection.
    closing: Option<&'static str>,
    /// Bytes written on the connection so far (handed out or still in `bytes`), and taken by
    /// the transport.
    written: u64,
    taken: u64,
    clock: ClockSamples,
    ping: Option<(RequestId, Time)>,
    pings: u32,
    offset: Option<i64>,
    /// Frames received after Hello.
    frames_in: u64,
    /// Keep or close: the quiet probe out (its Ping, and `frames_in` when it went), and whether
    /// the last one came back with nothing before it.
    probe: Option<(RequestId, u64)>,
    quiet: Option<u64>,
    /// A client connection (`client`): the dialer proves nothing.
    client: bool,
    /// The things whose grants this side showed before a delete here (spec/sync-opens.md §6 Show, Before a delete):
    /// the peer holds them while the connection is up.
    pub shown: std::collections::BTreeSet<osis_base::Tid>,
}

impl Session {
    /// A session on a connection just up, with the listener's transport key (the key dialed, or the
    /// key of this node's listener that took it); queues Hello.
    pub fn new(conn: ConnId, peer: NodeKey, dialer: bool, rank: u8, listener_key: NodeKey, cx: &mut Cx) -> Session {
        let mut challenge = [0u8; 32];
        cx.rng.fill_bytes(&mut challenge);
        let mut frames = FrameDecoder::new();
        frames.set_max(MAX_HELLO_BODY);
        let mut s = Session {
            conn,
            peer,
            dialer,
            rank,
            listener_key,
            challenge,
            binding: None,
            frames,
            proofs: Proofs::Hello,
            proven: Proven::default(),
            acted_for: None,
            now: cx.now,
            mono: cx.mono,
            up_at: cx.mono,
            next_low: 0,
            next_top: TOP_BIT,
            reqs: BTreeMap::new(),
            waiting: VecDeque::new(),
            order: BTreeMap::new(),
            owed: BTreeMap::new(),
            ordered: VecDeque::new(),
            seq: 0,
            in_flight: 0,
            moved: cx.mono,
            other: 0,
            unanswered: BTreeMap::new(),
            unanswered_bytes: 0,
            bytes: Vec::new(),
            closing: None,
            shown: Default::default(),
            written: 0,
            taken: 0,
            clock: ClockSamples::default(),
            ping: None,
            pings: 0,
            offset: None,
            frames_in: 0,
            probe: None,
            quiet: None,
            client: false,
        };
        s.write(Hello::new(cx.now.0, challenge).encode());
        s
    }

    /// Makes this a client connection (spec/sync-transport.md §6): the owner's own, to use a
    /// node's client port. Its dialer sends no Prove, so it proves no thing, keeps no record and
    /// opens nothing (spec/sync-opens.md §2-§3): no pair rule closes it beside a sync connection
    /// to the same node. Set before the peer's Hello.
    pub fn client(&mut self) {
        self.client = true;
    }

    /// Takes bytes received; proofs run here. `Err`: the connection closes (with the Error frame
    /// queued that a broken frame is answered by).
    pub fn receive(&mut self, bytes: &[u8], cx: &mut Cx) -> Result<Vec<Incoming>, Close> {
        (self.now, self.mono) = (cx.now, cx.mono);
        self.frames.push(bytes);
        let mut ins = Vec::new();
        let mut own = false;
        loop {
            let body = match self.frames.next_frame() {
                Ok(Some(b)) => b,
                Ok(None) => break,
                Err(_) => {
                    self.error(0, Code::MALFORMED);
                    return Err(Close("frame length"));
                }
            };
            if self.binding.is_none() {
                self.hello(&body, cx)?;
            } else {
                self.frames_in += 1;
                own |= self.frame(body, cx, &mut ins)?;
            }
        }
        // bytes of a reply to the oldest request still arriving
        if let (false, Some(oldest), Some(part)) = (bytes.is_empty(), self.oldest(), self.frames.partial()) {
            own |= peek_head(part).is_some_and(|(kind, id)| id == oldest && osis_proto::msg::flow(kind) == Some(Flow::Reply));
        }
        if own {
            self.moved();
        } else {
            self.other_moved(bytes.len() as u64);
        }
        if self.unwritten() > CLOSING + self.in_flight {
            return Err(Close("the peer reads nothing"));
        }
        Ok(ins)
    }

    /// Sends a request for module `by`, in order while under `WINDOW`; its answer comes back as
    /// `Incoming::Reply(by, ..)`. Its id is chosen here (top bit set for the shared set's and the
    /// stream's requests, spec/wire.md §11.2).
    pub fn request(&mut self, by: To, m: Msg) -> RequestId {
        self.send_request(Some(by), m)
    }

    /// Answers the peer's request `to`.
    pub fn answer(&mut self, to: RequestId, mut m: Msg) {
        m.set_id(to);
        if let Some(cost) = self.unanswered.remove(&to) {
            self.unanswered_bytes -= cost;
        }
        self.write(m.encode());
    }

    /// Pushes (a Stream, a Notify) while the bytes the transport has not taken on this
    /// connection, the push included, stay within `REPLY_BUDGET`, or none are; `false`: it did
    /// not go, the pusher waits for room (spec/sync-streams.md §2).
    pub fn push(&mut self, m: Msg) -> bool {
        let body = m.encode();
        let u = self.unwritten();
        let len = body.len() as u64 + 4;
        if u > 0 && u + len > REPLY_BUDGET as u64 {
            return false;
        }
        self.write(body);
        true
    }

    /// Pushes a message that never waits for room: opens', and a port's
    /// Notify that must go.
    pub fn push_now(&mut self, m: Msg) {
        self.write(m.encode());
    }

    /// A module closes the connection: the peer broke the protocol (the driver closes it after
    /// the message).
    pub fn close(&mut self, why: &'static str) {
        self.closing.get_or_insert(why);
    }

    /// Why a module closed the connection, if one did.
    pub fn closing(&self) -> Option<&'static str> {
        self.closing
    }

    /// What the peer proved: empty until `Incoming::Proved`.
    pub fn proven(&self) -> &Proven {
        &self.proven
    }

    /// Whether the proof exchange is done (`Incoming::Proved` was reported).
    pub fn proofs_done(&self) -> bool {
        self.proofs == Proofs::Done
    }

    /// The claims this node acted for when it proved on this connection (its Prove, or its
    /// Proved), whether or not its policy sent their proofs; none before it proved, and on a
    /// client connection.
    pub fn acted_for(&self) -> Option<&Claims> {
        self.acted_for.as_ref()
    }

    /// The challenges and the listener's key, once the peer's Hello came.
    pub fn binding(&self) -> Option<&Binding> {
        self.binding.as_ref()
    }

    /// The peer's clock minus this node's (ms), once enough Pongs came back (spec/sync-streams.md
    /// §1): reported as a notification, never applied.
    pub fn clock_offset(&self) -> Option<i64> {
        self.offset
    }

    /// The bytes to send, taken.
    pub fn take_bytes(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.bytes)
    }

    /// The transport took `total` bytes of this connection's so far (`Input::Taken`, through
    /// `Sessions`).
    pub fn taken(&mut self, total: u64, mono: Mono) {
        self.mono = self.mono.max(mono);
        let was = self.taken;
        self.taken = self.taken.max(total.min(self.written));
        let taken = self.taken;
        let sent = match self.order.first_key_value().map(|(_, d)| *d) {
            Some(Due::Reply(id)) => self.reqs.get_mut(&id).and_then(|r| r.sent.as_mut()),
            Some(Due::Owed(o)) => self.owed.get_mut(&o).map(|(_, s)| s),
            None => None,
        };
        if let Some(s) = sent.filter(|s| !s.taken && s.end <= taken) {
            s.taken = true;
            self.moved();
        } else {
            self.other_moved(taken - was);
        }
    }

    /// When this connection closes unless it moves: waiting for the peer's Hello, or for the
    /// oldest answer it owes.
    pub fn deadline(&self) -> Option<Mono> {
        let from = if self.binding.is_none() {
            self.up_at
        } else if !self.order.is_empty() {
            self.moved
        } else {
            return None;
        };
        Some(from.after(STALL_TIMEOUT_MS))
    }

    fn unwritten(&self) -> u64 {
        self.written - self.taken
    }

    /// The oldest request out, where it is the oldest answer owed.
    fn oldest(&self) -> Option<RequestId> {
        match self.order.first_key_value() {
            Some((_, Due::Reply(id))) => Some(*id),
            _ => None,
        }
    }

    /// What module `by` waits on the peer for now: `progress` some value that changes each time
    /// the peer answers the oldest of it (none: nothing). It is owed from when it began, or from
    /// the last change of `progress`, in the stall clock's order with the requests out
    /// (spec/sync-streams.md §1 Stall).
    pub fn owe(&mut self, by: Owes, progress: Option<u64>) {
        let was = self.owed.get(&by).map(|(p, _)| *p);
        if was == progress {
            return;
        }
        if let Some((_, s)) = self.owed.remove(&by) {
            let was_oldest = self.order.first_key_value().is_some_and(|(q, _)| *q == s.seq);
            self.order.remove(&s.seq);
            if was_oldest {
                self.moved();
            }
        }
        let Some(p) = progress else { return };
        if self.order.is_empty() {
            self.moved();
        }
        self.seq += 1;
        // what it answers was written by now; once taken already, taking moves nothing more
        let s = Sent { seq: self.seq, end: self.written, taken: self.taken >= self.written };
        self.order.insert(s.seq, Due::Owed(by));
        self.owed.insert(by, (p, s));
    }

    /// Other bytes moved on the connection, received or taken: they move the stall clock while
    /// within `OTHER_BYTES` since it last moved by its own events (spec/sync-streams.md §1 Stall).
    fn other_moved(&mut self, n: u64) {
        if n == 0 {
            return;
        }
        self.other = self.other.saturating_add(n);
        if self.other <= OTHER_BYTES {
            self.moved = self.mono;
        }
    }

    /// The oldest answer owed moved by its own events.
    fn moved(&mut self) {
        self.moved = self.mono;
        self.other = 0;
    }

    /// Frames `body` into the bytes to send.
    fn write(&mut self, body: Vec<u8>) {
        let frame = encode_frame(&body);
        self.written += frame.len() as u64;
        self.bytes.extend_from_slice(&frame);
    }

    fn error(&mut self, id: RequestId, code: Code) {
        self.write(Msg::Error { id, code }.encode());
    }

    fn send_request(&mut self, by: Option<To>, mut m: Msg) -> RequestId {
        let kind = m.kind();
        let id = self.fresh_id(kind);
        m.set_id(id);
        let body = m.encode();
        let cost = body.len() as u64 + 4 + allowance(&m);
        self.reqs.insert(id, Req { kind, by, cost, sent: None });
        self.waiting.push_back((id, body));
        self.pump();
        id
    }

    /// Tests only: the last ids given in each range, so the next wrap is reachable.
    #[doc(hidden)]
    pub fn last_ids(&mut self, low: RequestId, top: RequestId) {
        (self.next_low, self.next_top) = (low, top);
    }

    /// An id not in use: NoRecord's one id, else the next of its range (spec/wire.md §11.1-§11.2).
    fn fresh_id(&mut self, kind: u64) -> RequestId {
        if kind == 40 {
            return NO_RECORD_ID;
        }
        let top = osis_proto::msg::top_bit_kind(kind);
        loop {
            let id = if top {
                self.next_top = if self.next_top >= MAX_ID as RequestId { TOP_BIT + 1 } else { self.next_top + 1 };
                self.next_top
            } else {
                self.next_low = if self.next_low >= TOP_BIT - 1 { 1 } else { self.next_low + 1 };
                self.next_low
            };
            if !self.reqs.contains_key(&id) {
                return id;
            }
        }
    }

    /// Sends waiting requests while below `WINDOW` (so one always goes), in the order made.
    fn pump(&mut self) {
        while self.in_flight < WINDOW as u64 {
            let Some((id, body)) = self.waiting.pop_front() else { return };
            if self.order.is_empty() {
                self.moved();
            }
            self.write(body);
            self.seq += 1;
            let (seq, end) = (self.seq, self.written);
            let Some(r) = self.reqs.get_mut(&id) else { continue };
            r.sent = Some(Sent { seq, end, taken: false });
            self.in_flight += r.cost;
            if matches!(r.kind, 19 | 41) {
                self.ordered.push_back(id);
            }
            self.order.insert(seq, Due::Reply(id));
        }
    }

    /// Request `id` answered (or skipped): out of the window; the stall clock moves when it was
    /// the oldest.
    fn settled(&mut self, id: RequestId) -> Option<Req> {
        let r = self.reqs.remove(&id)?;
        if let Some(s) = r.sent {
            let was_oldest = self.order.first_key_value().is_some_and(|(q, _)| *q == s.seq);
            self.order.remove(&s.seq);
            self.in_flight -= r.cost;
            if was_oldest {
                self.moved();
            }
        }
        Some(r)
    }

    /// The peer's Hello: the version, the challenges, then the proofs (the dialer's first).
    fn hello(&mut self, body: &[u8], cx: &mut Cx) -> Result<(), Close> {
        let Ok(h) = Hello::decode(body) else {
            self.error(0, Code::MALFORMED);
            return Err(Close("malformed hello"));
        };
        negotiate(&[PROTOCOL_VERSION], &h.versions).map_err(|_| Close("no common version"))?;
        self.frames.set_max(MAX_MESSAGE);
        let (dialer_challenge, listener_challenge) = if self.dialer { (self.challenge, h.challenge) } else { (h.challenge, self.challenge) };
        self.binding = Some(Binding { dialer_challenge, listener_challenge, listener_key: self.listener_key.0 });
        self.proofs = Proofs::Proving;
        if self.dialer && !self.client {
            self.prove(cx);
        }
        self.next_ping();
        Ok(())
    }

    /// This side's Prove (spec/sync-opens.md §2 Signed proof), the dialer's first and either's once it acts
    /// for more: its node thing's proofs, then its link keys'; none where its policy proves nothing to this
    /// peer (`Policy::identify`).
    pub fn prove(&mut self, cx: &mut Cx) {
        let Some(b) = self.binding else { return };
        let identify = cx.policy.identify((self.proofs == Proofs::Done).then_some(&self.proven));
        let challenge = if self.dialer { b.listener_challenge } else { b.dialer_challenge };
        let proofs = self.signed(cx, identify, !self.dialer, &challenge);
        self.send_request(None, Msg::Prove { id: 0, proofs });
    }

    /// This node's proofs over `challenge`, by `by_listener`, in proof order, at most
    /// `MAX_PROOFS`; none unless `identify` (its policy). What it acts for is noted either way.
    ///
    /// Invariant: the proofs alone go: what judges a path is its actors' to show, and who the peer is is not known
    /// yet.
    fn signed(&mut self, cx: &mut Cx, identify: bool, by_listener: bool, challenge: &[u8; 32]) -> Vec<Proof> {
        let provers = cx.engine.provers();
        self.acted_for = Some(claims(&provers));
        if !identify {
            return Vec::new();
        }
        let listener = self.listener_key.0;
        provers.into_iter().take(MAX_PROOFS).map(|x| Prover { key: x.key, record: x.record, path: x.path }.sign(by_listener, challenge, &listener)).collect()
    }

    /// What verified proofs claim.
    fn judge(&self, proofs: Vec<Proof>) -> Proven {
        let node = proofs.first().and_then(Proof::node);
        let mut signed = osis_engine::sync::Presented::default();
        for p in proofs {
            signed.sign(p.key.id(), p.claims());
        }
        Proven { node, signed }
    }

    /// One frame after Hello: whether it is a reply to the oldest request out, the stall clock's
    /// own event.
    fn frame(&mut self, body: Vec<u8>, cx: &mut Cx, ins: &mut Vec<Incoming>) -> Result<bool, Close> {
        let len = body.len() as u64 + 4;
        let m = match Msg::decode(&body) {
            Ok(m) => m,
            Err(r) => {
                if r.answered() {
                    self.error(if r.read { r.id } else { 0 }, r.code());
                }
                return Ok(false);
            }
        };
        match m.flow() {
            Flow::Request => self.on_request(m, len, cx, ins).map(|()| false),
            Flow::Reply => self.on_reply(m, cx, ins),
            Flow::Push => {
                ins.push(Incoming::Push(m));
                Ok(false)
            }
        }
    }

    fn on_request(&mut self, m: Msg, len: u64, cx: &mut Cx, ins: &mut Vec<Incoming>) -> Result<(), Close> {
        let id = m.id();
        if self.unanswered.contains_key(&id) {
            self.error(id, Code::MALFORMED);
            return Err(Close("request id reused"));
        }
        let a = allowance(&m);
        let cost = len + a;
        if self.unanswered_bytes + cost > UNANSWERED {
            return Err(Close("too many requests unanswered"));
        }
        self.unanswered.insert(id, cost);
        self.unanswered_bytes += cost;
        // answered here (Ping, Prove) or handed on
        match m {
            Msg::Ping { .. } => self.answer(id, Msg::Pong { id, wall_ms: self.now.0 }),
            Msg::Prove { proofs, .. } => self.proved_to(id, proofs, cx, ins)?,
            m => ins.push(Incoming::Request(id, m)),
        }
        Ok(())
    }

    /// The peer's Prove, its proofs judged. The dialer's first is answered with the listener's own, by its
    /// policy (spec/sync-opens.md §1 Policy, §2 Signed proof); a later one, of either side, with none.
    fn proved_to(&mut self, id: RequestId, proofs: Vec<Proof>, cx: &mut Cx, ins: &mut Vec<Incoming>) -> Result<(), Close> {
        let Some(b) = self.binding.filter(|_| self.proofs == Proofs::Done || !self.dialer && self.proofs == Proofs::Proving) else {
            self.answer(id, Msg::Error { id, code: Code::MALFORMED });
            return Ok(());
        };
        let challenge = if self.dialer { b.dialer_challenge } else { b.listener_challenge };
        let proven = self.judge(verified(proofs, self.dialer, &challenge, &b.listener_key));
        if !cx.policy.sync_with(&proven) {
            return Err(Close("policy"));
        }
        let proofs = match self.proofs {
            Proofs::Done => Default::default(),
            _ => self.signed(cx, cx.policy.identify(Some(&proven)), true, &b.dialer_challenge),
        };
        self.proven = proven;
        self.proofs = Proofs::Done;
        self.answer(id, Msg::Proved { id, proofs });
        ins.push(Incoming::Proved);
        Ok(())
    }

    /// A reply: dropped unless it answers a request out, by its kind. Whether it was the oldest.
    fn on_reply(&mut self, m: Msg, cx: &mut Cx, ins: &mut Vec<Incoming>) -> Result<bool, Close> {
        let id = m.id();
        let Some((kind, by)) = self.reqs.get(&id).filter(|r| r.sent.is_some() && answers(r.kind, m.kind())).map(|r| (r.kind, r.by)) else { return Ok(false) };
        let oldest = self.oldest() == Some(id);
        if matches!(kind, 19 | 41) {
            // answered in order: those before it were skipped
            while let Some(skipped) = self.ordered.pop_front() {
                if skipped == id {
                    break;
                }
                if let Some(r) = self.settled(skipped) {
                    let reply = if r.kind == 41 { Msg::Error { id: skipped, code: Code::DECLINED } } else { Msg::FetchReply { id: skipped, items: Vec::new() } };
                    if let Some(to) = r.by {
                        ins.push(Incoming::Reply(to, skipped, reply));
                    }
                }
            }
        }
        self.settled(id);
        match by {
            Some(to) => ins.push(Incoming::Reply(to, id, m)),
            None => self.own_reply(kind, m, cx, ins)?,
        }
        self.pump();
        Ok(oldest)
    }

    /// The answer to the session's own Prove or Ping.
    fn own_reply(&mut self, kind: u64, m: Msg, cx: &mut Cx, ins: &mut Vec<Incoming>) -> Result<(), Close> {
        match (kind, m) {
            // a later Prove of this side's was judged
            (32, Msg::Proved { .. }) if self.proofs == Proofs::Done => {}
            (32, Msg::Proved { proofs, .. }) => {
                let Some(b) = self.binding else { return Ok(()) };
                self.proven = self.judge(verified(proofs, true, &b.dialer_challenge, &b.listener_key));
                if !cx.policy.sync_with(&self.proven) {
                    return Err(Close("policy"));
                }
                self.proofs = Proofs::Done;
                ins.push(Incoming::Proved);
            }
            (32, _) => return Err(Close("proofs refused")),
            (2, Msg::Pong { id, .. }) if self.probe.is_some_and(|(p, _)| p == id) => {
                // the peer answered the probe after everything it sent before it: quiet when
                // nothing else came between
                let at = self.probe.take().map_or(0, |(_, n)| n);
                self.quiet = (self.frames_in == at + 1).then_some(self.frames_in);
            }
            (2, Msg::Pong { wall_ms, .. }) => {
                if let Some((_, sent)) = self.ping.take() {
                    self.pings += 1;
                    let far = |o: Option<i64>| o.is_some_and(|o| o.unsigned_abs() > OFFSET_REPORT_MS);
                    let was = far(self.offset);
                    self.offset = self.clock.pong(OffsetSample { sent: sent.0, peer: wall_ms, received: self.now.0 }).or(self.offset);
                    // reported once a connection, when the estimate first goes past it
                    if let Some(o) = self.offset.filter(|_| far(self.offset) && !was) {
                        let key: String = self.peer.0[..8].iter().map(|b| format!("{b:02x}")).collect();
                        let detail = format!("the peer at key {key}.. runs {o:+} ms from this node's clock");
                        cx.engine.notify(osis_engine::Note::clock_skew(detail));
                    }
                }
                self.next_ping();
            }
            _ => self.ping = None,
        }
        Ok(())
    }

    /// Keep or close (spec/sync-opens.md §1): this side has nothing under way on the connection.
    /// Whether the peer is quiet too: a Ping sent while this side had nothing under way came back
    /// with no other frame before it, so whatever the peer sent in answer to what this side sent
    /// (a statement) has arrived and nothing came since. Else a probe
    /// goes (one at a time) and this is asked again when its Pong comes.
    pub fn quiet(&mut self) -> bool {
        let pings = [self.probe.map(|(p, _)| p), self.ping.map(|(p, _)| p)];
        if !self.unanswered.is_empty() || !self.waiting.is_empty() || self.reqs.keys().any(|id| !pings.contains(&Some(*id))) {
            self.quiet = None;
            return false;
        }
        if self.quiet == Some(self.frames_in) {
            return true;
        }
        if self.probe.is_none() {
            let id = self.send_request(None, Msg::Ping { id: 0, wall_ms: self.now.0 });
            self.probe = Some((id, self.frames_in));
        }
        false
    }

    /// The dialer's next Ping, one at a time, `PINGS` in all.
    fn next_ping(&mut self) {
        if self.dialer && self.ping.is_none() && self.pings < PINGS {
            let id = self.send_request(None, Msg::Ping { id: 0, wall_ms: self.now.0 });
            self.ping = Some((id, self.now));
        }
    }
}

/// A request's reply allowance (spec/sync-streams.md §1 Requester).
fn allowance(m: &Msg) -> u64 {
    match m {
        Msg::Prove { .. } => MAX_MESSAGE as u64,
        Msg::Fetch { max_reply, .. } | Msg::Want { max_reply, .. } | Msg::Call { max_reply, .. } | Msg::Sub { max_reply, .. } => *max_reply,
        Msg::Pull(p) => p.max_reply,
        _ => SMALL_REPLY as u64,
    }
}

/// Every connection's session: the driver owns it; a module that sends takes it `&mut` and sends
/// through `request`, `answer` and `push` of the connection it acts on. What a module sends
/// leaves at the end of the step (`take_sends`). Also the deadlines: each session's (the stall
/// clock, the peer's Hello) and each dial's not up yet; work per step is in proportion to the
/// sessions the step touched.
#[derive(Clone, Debug, Default)]
pub struct Sessions {
    conns: BTreeMap<ConnId, Session>,
    now: Time,
    mono: Mono,
    /// Sessions this step reached: their bytes and deadlines are taken at its end.
    touched: BTreeSet<ConnId>,
    deadlines: BTreeSet<(Mono, ConnId)>,
    deadline: BTreeMap<ConnId, Mono>,
    /// Dials not up yet (their deadline is in `deadlines`).
    dials: BTreeSet<ConnId>,
}

impl Sessions {
    pub fn get(&self, conn: ConnId) -> Option<&Session> {
        self.conns.get(&conn)
    }

    pub fn get_mut(&mut self, conn: ConnId) -> Option<&mut Session> {
        let (now, mono) = (self.now, self.mono);
        let s = self.conns.get_mut(&conn)?;
        self.touched.insert(conn);
        (s.now, s.mono) = (s.now.max(now), s.mono.max(mono));
        Some(s)
    }

    pub fn conns(&self) -> impl Iterator<Item = ConnId> + '_ {
        self.conns.keys().copied()
    }

    /// The driver's: the step's clocks.
    pub fn set_now(&mut self, now: Time, mono: Mono) {
        (self.now, self.mono) = (self.now.max(now), self.mono.max(mono));
    }

    /// The driver's: a dial started now (`Out::Dial`): it closes as failed unless up within
    /// `DIAL_TIMEOUT_MS`.
    pub fn dialing(&mut self, conn: ConnId) {
        self.dials.insert(conn);
        self.track(conn, Some(self.mono.after(DIAL_TIMEOUT_MS)));
    }

    /// The driver's: a connection up.
    pub fn insert(&mut self, s: Session) {
        let conn = s.conn;
        self.dials.remove(&conn);
        self.track(conn, None);
        self.conns.insert(conn, s);
        self.touched.insert(conn);
    }

    /// The driver's: a connection ended, or a dial failed.
    pub fn remove(&mut self, conn: ConnId) -> Option<Session> {
        self.dials.remove(&conn);
        self.track(conn, None);
        self.touched.remove(&conn);
        self.conns.remove(&conn)
    }

    /// The driver's: what module `by` waits on `conn`'s peer for now (`Session::owe`).
    pub fn owe(&mut self, conn: ConnId, by: Owes, progress: Option<u64>) {
        if let Some(s) = self.get_mut(conn) {
            s.owe(by, progress);
        }
    }

    /// The sessions this step reached so far.
    pub(crate) fn touched(&self) -> impl Iterator<Item = ConnId> + '_ {
        self.touched.iter().copied()
    }

    /// The driver's: the transport took `total` bytes of `conn`'s so far.
    pub fn taken(&mut self, conn: ConnId, total: u64) {
        if let Some(s) = self.get_mut(conn) {
            s.taken(total, s.mono);
        }
    }

    /// The driver's: the connections and dials whose deadline passed by `now`, each to close.
    pub fn tick(&mut self, now: Mono) -> Vec<(ConnId, Close)> {
        self.mono = self.mono.max(now);
        let mut out = Vec::new();
        while let Some((at, conn)) = self.deadlines.first().copied().filter(|(at, _)| *at <= now) {
            self.deadlines.remove(&(at, conn));
            self.deadline.remove(&conn);
            if self.dials.remove(&conn) {
                out.push((conn, Close("dial timed out")));
            } else if let Some(s) = self.conns.get(&conn) {
                match s.deadline() {
                    Some(d) if d <= now => out.push((conn, Close(if s.binding.is_none() { "no hello" } else { "stalled" }))),
                    _ => {
                        self.touched.insert(conn);
                    }
                }
            }
        }
        out
    }

    /// The earliest deadline.
    pub fn next_wake(&self) -> Option<Mono> {
        self.deadlines.first().map(|(at, _)| *at)
    }

    /// The driver's: the sessions this step touched that a module closed (their closes go with
    /// the step's outputs).
    pub(crate) fn closing(&self) -> Vec<ConnId> {
        self.touched.iter().filter(|c| self.conns.get(c).is_some_and(|s| s.closing().is_some())).copied().collect()
    }

    /// The driver's: the bytes of every session the step touched as sends, their deadlines
    /// taken again.
    pub fn take_sends(&mut self, out: &mut Vec<Out>) {
        for c in std::mem::take(&mut self.touched) {
            let Some(s) = self.conns.get_mut(&c) else { continue };
            let bytes = s.take_bytes();
            let d = s.deadline();
            if !bytes.is_empty() {
                out.push(Out::Send(c, bytes));
            }
            self.track(c, d);
        }
    }

    fn track(&mut self, conn: ConnId, at: Option<Mono>) {
        if let Some(old) = self.deadline.remove(&conn) {
            self.deadlines.remove(&(old, conn));
        }
        if let Some(at) = at {
            self.deadline.insert(conn, at);
            self.deadlines.insert((at, conn));
        }
    }
}
