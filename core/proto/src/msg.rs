//! Protocol version 1 messages (spec/wire.md §11.2) with their caps and decoder limits (§12).
//! Wraps, stamps and delete items are osis-blob's types. Decoding takes
//! only canonical CBOR (spec/data-model.md §5) in each kind's exact layout, so whatever decodes
//! re-encodes to the bytes it came from.

use crate::Error;
use crate::api::{Outcome, Payload, value};
use crate::dec::{self, Fields};
use crate::limits::*;
use crate::Proof;
use osis_base::{BlobId, CommitId, Limits, Value, cbor};
use osis_blob::UnitName;
pub use osis_blob::{Certificates, DeleteItem, Stamp, Wrap};

/// A request id, below 2^32 (spec/wire.md §11.1).
pub type Id = u32;

/// Status codes (spec/wire.md §11.2). An Error may carry a code this build does not name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Code(pub u64);

impl Code {
    pub const OK: Code = Code(0);
    /// Refused: a signature or credential that does not stand (Delete 1, Auth).
    pub const REFUSED: Code = Code(1);
    pub const MALFORMED: Code = Code(2);
    /// A relay-only blob above `MAX_RELAY_BLOB`.
    pub const TOO_LARGE: Code = Code(3);
    pub const RATE_LIMITED: Code = Code(4);
    pub const TOMBSTONED: Code = Code(6);
    pub const EXPIRED: Code = Code(7);
    /// No stamp the grants a store holds give write to (spec/sync-store.md §6).
    pub const NO_STAMP: Code = Code(9);
    pub const UNSUPPORTED: Code = Code(11);
    pub const STORAGE_CAP: Code = Code(12);
    pub const UNKNOWN_UNIT: Code = Code(13);
    /// Refused for no stated reason.
    pub const DECLINED: Code = Code(14);
}

/// A node-log cursor: at most `MAX_CURSOR_BYTES` opaque bytes the answering node sealed
/// (spec/wire.md §11.2 Pull).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cursor(Vec<u8>);

impl Cursor {
    pub fn new(bytes: Vec<u8>) -> Result<Cursor, Error> {
        if bytes.len() > MAX_CURSOR_BYTES {
            return Err(Error::Cap("cursor"));
        }
        Ok(Cursor(bytes))
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

/// `event := [0, blob_id, Opt(blob), wrap, Opt(stamp)] | [1, blob_id] | [2, full] |
/// [4, blob_id, code] | [6]` (spec/wire.md §11.2 Events).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// An entry added, or its stamp replaced. No stamp: a role entry, or one no writer stamped.
    Added { blob_id: BlobId, blob: Option<Vec<u8>>, wrap: Wrap, stamp: Option<Stamp> },
    Deleted(BlobId),
    /// The sender is full for the unit (true) or has room again (false). Only in a Stream
    /// with no cursor.
    Full(bool),
    /// The sender refused a pulled entry for anything but room, with the refusal's code. Only
    /// in a Stream with no cursor.
    Refused(BlobId, Code),
    /// The sender began holding the unit: its log of it starts a new incarnation
    /// (spec/sync-streams.md §3). Only in a message with a cursor.
    Began,
}

/// A record position (spec/sync-opens.md §5 Record position): `[incarnation, count]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordAt {
    pub inc: [u8; 16],
    pub count: u64,
}

impl RecordAt {
    fn value(&self) -> Value {
        Value::List(vec![Value::bytes(&self.inc), Value::uint(self.count)])
    }

    fn of(v: Value) -> Result<RecordAt, Error> {
        dec::tuple(v, "record position", |f| Ok(RecordAt { inc: f.fixed()?, count: f.uint()? }))
    }
}

/// A FetchReply item: the entry of the blob ID, or none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetched {
    pub blob_id: BlobId,
    /// `[blob, wrap, Opt(stamp)]`.
    pub entry: Option<(Vec<u8>, Wrap, Option<Stamp>)>,
}

/// A body asked for (spec/sync-judgement.md §4 Asked by ID): of a commit's deltas ending at `ends`
/// (wall ms; `None`: never).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WantId {
    pub commit: CommitId,
    pub ends: Option<u64>,
}

/// A Wanted item: the commit asked and an entry of its body under the item's unit, or none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WantedItem {
    pub commit: CommitId,
    /// `[blob, wrap, Opt(stamp)]`.
    pub entry: Option<(Vec<u8>, Wrap, Option<Stamp>)>,
}

/// A member entering a Pull's stream from its own cursor, or (none) the start; in a PullReply,
/// a join still in pages at its cursor or (none) one the server does not share.
pub type Join = (UnitName, Option<Cursor>);

/// `Pull [41, id, Opt(cursor), [join*], inline_limit, max_reply, follow, ephemeral]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pull {
    pub id: Id,
    pub cursor: Option<Cursor>,
    pub joins: Vec<Join>,
    pub inline_limit: u64,
    pub max_reply: u64,
    pub follow: bool,
    pub ephemeral: bool,
}

/// `PullReply [42, id, [[unit, event]*], Opt(cursor), whole, trimmed, more, report, [join*]]`:
/// `trimmed` (with `whole`): a cursor the Pull named is on this store's history below its
/// deletion horizon, so deletions since it are not all in the log. `joins` are the Pull's joins
/// not in the stream at `cursor`: still in pages at their own cursor, or (none) not shared here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullReply {
    pub id: Id,
    pub events: Vec<(UnitName, Event)>,
    pub cursor: Option<Cursor>,
    pub whole: bool,
    pub trimmed: bool,
    pub more: bool,
    pub report: bool,
    pub joins: Vec<Join>,
}

/// `Stream [43, 0, [[unit, event]*], Opt(cursor), report, seq]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stream {
    pub events: Vec<(UnitName, Event)>,
    pub cursor: Option<Cursor>,
    pub report: bool,
    /// Streams with a cursor the server sent on the connection since its last PullReply; 0 in
    /// one without a cursor.
    pub seq: u64,
}

/// As what a side names S to a peer (spec/sync-opens.md §4 Naming; spec/wire.md §11.2 Units `class`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SourceClass {
    /// It reads S (0).
    Reader,
    /// It keeps S in a blind store (1).
    Store,
    /// It wants S's thing, whose grants it does not hold, by its thing unit (2).
    Wanted,
    /// It syncs S, an actor's key unit, which is anyone's (3).
    Open,
}

/// A unit as a statement names it (spec/wire.md §11.2 Units).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub unit: UnitName,
    /// The sender's class; none: it names the unit no longer (255).
    pub class: Option<SourceClass>,
}

impl Named {
    pub fn new(unit: UnitName, class: Option<SourceClass>) -> Named {
        Named { unit, class }
    }

    fn value(&self) -> Value {
        Value::List(vec![Value::bytes(&self.unit.0), self.class.map_or(Value::uint(255), SourceClass::value)])
    }

    fn of(g: &mut Fields) -> Result<Named, Error> {
        let unit = unit(g)?;
        let class = match g.uint()? {
            255 => None,
            c => Some(SourceClass::of(c)?),
        };
        let fits = match class {
            None => true,
            Some(SourceClass::Reader) => unit.0[0] != 2,
            Some(SourceClass::Store) => unit.0[0] == 1,
            Some(SourceClass::Wanted) => unit.0[0] == 0,
            Some(SourceClass::Open) => unit.0[0] == 2,
        };
        if !fits {
            return Err(Error::Malformed("units"));
        }
        Ok(Named { unit, class })
    }
}

impl SourceClass {
    fn value(self) -> Value {
        Value::uint(match self {
            SourceClass::Reader => 0,
            SourceClass::Store => 1,
            SourceClass::Wanted => 2,
            SourceClass::Open => 3,
        })
    }

    fn of(n: u64) -> Result<SourceClass, Error> {
        match n {
            0 => Ok(SourceClass::Reader),
            1 => Ok(SourceClass::Store),
            2 => Ok(SourceClass::Wanted),
            3 => Ok(SourceClass::Open),
            _ => Err(Error::Malformed("class")),
        }
    }
}

/// What a Units page is (spec/wire.md §11.2 Units).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitsKind {
    /// 0: how many units the sender may name as reader or store (`n`) at round `round`, no units.
    Size,
    /// 1: a page of the sender's list.
    List,
    /// 2: units the sender names, or names no longer.
    Name,
    /// 3: of the page answered, the units the sender names there, with its class.
    Answer,
}

/// Every message after Hello (spec/wire.md §11.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Msg {
    Error { id: Id, code: Code },
    Ok { id: Id },
    Ping { id: Id, wall_ms: u64 },
    Pong { id: Id, wall_ms: u64 },
    /// One code per item of a Delete, in order.
    Status { id: Id, codes: Vec<Code> },
    Delete { id: Id, unit: UnitName, items: Vec<DeleteItem> },
    /// Blob IDs to fetch, by unit (each blob ID once; at most `MAX_FETCH_IDS` in all).
    Fetch { id: Id, max_reply: u64, ids: Vec<(UnitName, Vec<BlobId>)> },
    FetchReply { id: Id, items: Vec<Fetched> },
    /// Bodies asked for, by unit (spec/sync-judgement.md §4 Asked by ID; at most
    /// `MAX_FETCH_IDS` in all, each once per unit).
    Want { id: Id, max_reply: u64, ids: Vec<(UnitName, Vec<WantId>)> },
    /// One item per body asked, in request order, a prefix of them.
    Wanted { id: Id, items: Vec<WantedItem> },
    /// A main session sends no secret; a client session its bearer secret.
    Auth { id: Id, secret: Option<osis_crypto::Secret32>, session_id: [u8; SESSION_ID_LEN] },
    Call { id: Id, max_reply: u64, method: u64, args: Vec<Value> },
    Reply { id: Id, outcome: Outcome },
    /// The id names the subscription.
    Sub { id: Id, max_reply: u64, filter: Value },
    Unsub { id: Id, sub_id: Id },
    Notify { sub_id: Id, payload: Payload },
    /// The node names the dialer looks for here, each as its tag on this connection (`osis_crypto::kdf::seek_tag`).
    Seek { id: Id, tags: Vec<[u8; 32]> },
    /// The tag of a name the listener has, with its proof as that name's actor.
    Found { id: Id, found: Option<([u8; 32], Proof)> },
    /// The sender's proof as the one actor it shows on the connection, with its node name for that actor.
    Prove { id: Id, name: [u8; 32], proof: Proof },
    /// Each listed record's tag, with the latest record position of the listener's it was given.
    Resume { id: Id, nonce: [u8; 32], tags: Vec<([u8; 32], Option<RecordAt>)> },
    /// The tag of a listed record held, with the latest record position of the dialer's it was
    /// given.
    Resumed { id: Id, nonce: [u8; 32], tag: Option<[u8; 32]>, at: Option<RecordAt> },
    NoRecord { id: Id },
    Pull(Box<Pull>),
    PullReply(Box<PullReply>),
    Stream(Box<Stream>),
    /// `Applied [44, 0, cursor]`.
    Applied { cursor: Cursor },
    /// What the sender names to the peer (spec/sync-opens.md §4 Statements, Finding); a unit's
    /// class none: gone (255). `n` only in a size, `round` only in a size or a list; `at`, the
    /// sender's record position, never in a size.
    Units { kind: UnitsKind, n: u64, round: u64, units: Vec<Named>, more: bool, at: Option<RecordAt> },
    /// The write that ended the receiver's role on the thing at `address`, with its evidence
    /// (spec/sync-opens.md §6 Telling).
    Ended { address: [u8; 32], shown: Certificates },
    /// The role commits that give the sender its role there, each after its basis, to a peer that
    /// refused it the thing (spec/sync-opens.md §6 Show).
    Show { address: [u8; 32], shown: Certificates },
}

/// How a kind travels (spec/wire.md §11.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    /// Sent with a fresh nonzero id; the other side answers it.
    Request,
    /// Carries the id of the request it answers (Error: 0 for a frame whose id could not be read).
    Reply,
    /// Id 0, never answered.
    Push,
}

/// What version 1 says of a kind: its number, how it travels, the kind that answers a request beside Error, and whether
/// its ids have the top bit set (spec/wire.md §11.2 Shared-set request ids).
struct Kind {
    number: u64,
    flow: Flow,
    answer: Option<u64>,
    top_bit: bool,
}

/// Declares every kind once: a message without its line does not compile.
macro_rules! kinds {
    ($($m:ident = $number:literal, $flow:ident, $answer:expr, $top_bit:literal;)*) => {
        const KINDS: &[Kind] = &[$(Kind { number: $number, flow: Flow::$flow, answer: $answer, top_bit: $top_bit }),*];

        impl Msg {
            pub fn kind(&self) -> u64 {
                match self {
                    $(Msg::$m { .. } => $number,)*
                }
            }
        }
    };
}

kinds! {
    Error = 0, Reply, None, false;
    Ok = 1, Reply, None, false;
    Ping = 2, Request, Some(3), false;
    Pong = 3, Reply, None, false;
    Status = 11, Reply, None, false;
    Delete = 14, Request, Some(11), false;
    Fetch = 19, Request, Some(20), true;
    FetchReply = 20, Reply, None, true;
    Auth = 24, Request, Some(26), false;
    Call = 25, Request, Some(26), false;
    Reply = 26, Reply, None, false;
    Sub = 27, Request, Some(26), false;
    Unsub = 28, Request, Some(1), false;
    Notify = 29, Push, None, false;
    Seek = 32, Request, Some(33), false;
    Found = 33, Reply, None, false;
    Resume = 34, Request, Some(35), false;
    Resumed = 35, Reply, None, false;
    Prove = 36, Request, Some(1), false;
    NoRecord = 40, Request, Some(1), true;
    Pull = 41, Request, Some(42), true;
    PullReply = 42, Reply, None, true;
    Stream = 43, Push, None, false;
    Applied = 44, Push, None, false;
    Want = 47, Request, Some(48), true;
    Wanted = 48, Reply, None, true;
    Units = 52, Push, None, false;
    Ended = 53, Push, None, false;
    Show = 54, Push, None, false;
}

fn kind_of(number: u64) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.number == number)
}

/// The flow of a kind version 1 knows, `None` for any other.
pub fn flow(kind: u64) -> Option<Flow> {
    kind_of(kind).map(|k| k.flow)
}

/// Whether a message of kind `reply` answers a request of kind `request` (spec/wire.md §11.2):
/// an Error answers any request; any other reply kind only its own requests.
pub fn answers(request: u64, reply: u64) -> bool {
    reply == 0 || kind_of(request).is_some_and(|k| k.answer == Some(reply))
}

/// Kinds whose id has its top bit set: the shared set's and the stream's requests and their
/// answers, Fetch and FetchReply among them.
pub fn top_bit_kind(kind: u64) -> bool {
    kind_of(kind).is_some_and(|k| k.top_bit)
}

/// A frame body that is not a valid message: its kind and request id when readable (`read`;
/// else 0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rejected {
    pub kind: u64,
    pub id: Id,
    /// Whether `kind` and `id` were read: a frame whose id cannot be read is answered by an
    /// Error with id 0, whatever it was meant to be (spec/wire.md §11.1).
    pub read: bool,
    pub error: Error,
}

impl Rejected {
    /// The Error code that answers it: 11 for an unknown kind, else 2.
    pub fn code(&self) -> Code {
        match self.error {
            Error::UnknownKind(_) => Code::UNSUPPORTED,
            _ => Code::MALFORMED,
        }
    }

    /// Whether it is answered: a malformed request, a frame of unknown kind or one whose id
    /// cannot be read is answered by Error (with its id, or 0); a malformed reply or push is
    /// dropped (spec/wire.md §11.1).
    pub fn answered(&self) -> bool {
        !self.read || flow(self.kind).is_none_or(|f| f == Flow::Request)
    }
}

/// The kind and id at the start of a frame body, when they are there (a frame still arriving);
/// `Msg::decode` checks the whole once it is in.
pub fn peek_head(body: &[u8]) -> Option<(u64, Id)> {
    fn uint(b: &[u8]) -> Option<(u64, &[u8])> {
        let (&ib, rest) = b.split_first()?;
        let n = match ib {
            0..=23 => return Some((u64::from(ib), rest)),
            24 => 1,
            25 => 2,
            26 => 4,
            27 => 8,
            _ => return None,
        };
        let (x, rest) = rest.split_at_checked(n)?;
        Some((x.iter().fold(0, |a, b| a << 8 | u64::from(*b)), rest))
    }
    let (&ib, rest) = body.split_first()?;
    // an array of at most 23 items: every v1 message
    if !(0x82..=0x97).contains(&ib) {
        return None;
    }
    let (kind, rest) = uint(rest)?;
    let (id, _) = uint(rest)?;
    Some((kind, Id::try_from(id).ok()?))
}

impl Msg {
    /// The request id (0 in a push).
    pub fn id(&self) -> Id {
        use Msg::*;
        match self {
            Error { id, .. } | Ok { id } | Ping { id, .. } | Pong { id, .. } | Status { id, .. } | Delete { id, .. } | Fetch { id, .. } | FetchReply { id, .. } | Want { id, .. } | Wanted { id, .. } | Auth { id, .. } | Call { id, .. } | Reply { id, .. } | Sub { id, .. } | Unsub { id, .. } | Seek { id, .. } | Found { id, .. } | Prove { id, .. } | Resume { id, .. } | Resumed { id, .. } | NoRecord { id } => *id,
            Pull(p) => p.id,
            PullReply(r) => r.id,
            Notify { .. } | Stream(_) | Applied { .. } | Units { .. } | Ended { .. } | Show { .. } => 0,
        }
    }

    pub fn flow(&self) -> Flow {
        flow(self.kind()).unwrap_or(Flow::Push)
    }

    /// Sets the request id (a request's, or the one a reply answers); a push keeps id 0.
    pub fn set_id(&mut self, new: Id) {
        use Msg::*;
        match self {
            Error { id, .. } | Ok { id } | Ping { id, .. } | Pong { id, .. } | Status { id, .. } | Delete { id, .. } | Fetch { id, .. } | FetchReply { id, .. } | Want { id, .. } | Wanted { id, .. } | Auth { id, .. } | Call { id, .. } | Reply { id, .. } | Sub { id, .. } | Unsub { id, .. } | Seek { id, .. } | Found { id, .. } | Prove { id, .. } | Resume { id, .. } | Resumed { id, .. } | NoRecord { id } => *id = new,
            Pull(p) => p.id = new,
            PullReply(r) => r.id = new,
            Notify { .. } | Stream(_) | Applied { .. } | Units { .. } | Ended { .. } | Show { .. } => {}
        }
    }

    pub fn to_value(&self) -> Value {
        use Msg as M;
        let k = Value::uint(self.kind());
        let id = Value::uint(u64::from(self.id()));
        let u = |x: &UnitName| Value::bytes(&x.0);
        let items = match self {
            M::Error { code, .. } => vec![k, id, Value::uint(code.0)],
            M::Ok { .. } | M::NoRecord { .. } => vec![k, id],
            M::Ping { wall_ms, .. } | M::Pong { wall_ms, .. } => vec![k, id, Value::uint(*wall_ms)],
            M::Status { codes, .. } => vec![k, id, Value::List(codes.iter().map(|c| Value::uint(c.0)).collect())],
            M::Delete { unit, items, .. } => vec![k, id, u(unit), Value::List(items.iter().map(DeleteItem::to_value).collect())],
            M::Fetch { max_reply, ids, .. } => vec![k, id, Value::uint(*max_reply), Value::List(ids.iter().map(|(x, bs)| Value::List(vec![u(x), Value::List(bs.iter().map(|i| Value::bytes(&i.0)).collect())])).collect())],
            M::FetchReply { items, .. } => vec![k, id, Value::List(items.iter().map(fetched_value).collect())],
            M::Want { max_reply, ids, .. } => vec![k, id, Value::uint(*max_reply), Value::List(ids.iter().map(|(x, cs)| Value::List(vec![u(x), Value::List(cs.iter().map(|c| Value::List(vec![Value::bytes(&c.commit.0), Value::opt(c.ends.map(Value::uint))])).collect())])).collect())],
            M::Wanted { items, .. } => vec![k, id, Value::List(items.iter().map(|w| entry_item(&w.commit.0, w.entry.as_ref())).collect())],
            M::Auth { secret, session_id, .. } => vec![k, id, Value::opt(secret.as_ref().map(|s| Value::bytes(s.expose()))), Value::bytes(session_id)],
            M::Call { max_reply, method, args, .. } => vec![k, id, Value::uint(*max_reply), Value::uint(*method), Value::List(args.clone())],
            M::Reply { outcome, .. } => vec![k, id, outcome.to_value()],
            M::Sub { max_reply, filter, .. } => vec![k, id, Value::uint(*max_reply), filter.clone()],
            M::Unsub { sub_id, .. } => vec![k, id, Value::uint(u64::from(*sub_id))],
            M::Notify { sub_id, payload } => vec![k, id, Value::uint(u64::from(*sub_id)), payload.to_value()],
            M::Seek { tags, .. } => vec![k, id, Value::List(tags.iter().map(|t| Value::bytes(t)).collect())],
            M::Found { found, .. } => vec![k, id, Value::opt(found.as_ref().map(|(t, p)| Value::List(vec![Value::bytes(t), p.to_value()])))],
            M::Prove { name, proof, .. } => vec![k, id, Value::bytes(name), proof.to_value()],
            M::Resume { nonce, tags, .. } => vec![k, id, Value::bytes(nonce), Value::List(tags.iter().map(|(t, at)| Value::List(vec![Value::bytes(t), Value::opt(at.as_ref().map(RecordAt::value))])).collect())],
            M::Resumed { nonce, tag, at, .. } => vec![k, id, Value::bytes(nonce), Value::opt(tag.as_ref().map(|t| Value::bytes(t))), Value::opt(at.as_ref().map(RecordAt::value))],
            M::Pull(p) => vec![k, id, opt_cursor(&p.cursor), joins_value(&p.joins), Value::uint(p.inline_limit), Value::uint(p.max_reply), Value::Bool(p.follow), Value::Bool(p.ephemeral)],
            M::PullReply(r) => vec![k, id, events_value(&r.events), opt_cursor(&r.cursor), Value::Bool(r.whole), Value::Bool(r.trimmed), Value::Bool(r.more), Value::Bool(r.report), joins_value(&r.joins)],
            M::Stream(st) => vec![k, id, events_value(&st.events), opt_cursor(&st.cursor), Value::Bool(st.report), Value::uint(st.seq)],
            M::Applied { cursor } => vec![k, id, Value::bytes(cursor.as_bytes())],
            M::Units { kind, n, round, units, more, at } => {
                let kind = match kind {
                    UnitsKind::Size => 0,
                    UnitsKind::List => 1,
                    UnitsKind::Name => 2,
                    UnitsKind::Answer => 3,
                };
                let us = units.iter().map(Named::value).collect();
                vec![k, id, Value::uint(kind), Value::uint(*n), Value::uint(*round), Value::List(us), Value::Bool(*more), Value::opt(at.as_ref().map(RecordAt::value))]
            }
            M::Ended { address, shown } | M::Show { address, shown } => {
                let [commits, records, pieces] = shown.to_values();
                vec![k, id, Value::bytes(address), commits, records, pieces]
            }
        };
        Value::List(items)
    }

    /// The frame body. The sender keeps it within `MAX_MESSAGE` (it pages).
    pub fn encode(&self) -> Vec<u8> {
        cbor::encode(&self.to_value())
    }

    /// Decodes a frame body, enforcing every layout rule and cap of spec/wire.md §11.2 and the
    /// limits of §12. Memory: items are counted before they are built, so a message builds at
    /// most `MAX_MESSAGE_ITEMS` values in all beside its bytes.
    pub fn decode(body: &[u8]) -> Result<Msg, Rejected> {
        // a body that is not canonical CBOR may still show its kind and id
        let bad = |error: Error| match peek_head(body) {
            Some((kind, id)) => Rejected { kind, id, read: true, error },
            None => Rejected { kind: 0, id: 0, read: false, error },
        };
        let limits = Limits::new(MAX_OBJECT_DEPTH, MAX_MESSAGE);
        let mut items = 0usize;
        cbor::visit_items(body, &limits, &mut |_, _, _| items += 1).map_err(|e| bad(e.into()))?;
        if items > MAX_MESSAGE_ITEMS {
            return Err(bad(Error::Cap("message items")));
        }
        let v = cbor::decode(body, &limits).map_err(|e| bad(e.into()))?;
        let (kind, id) = match &v {
            Value::List(items) => match (items.first().and_then(Value::as_uint), items.get(1).and_then(Value::as_uint)) {
                (Some(k), Some(i)) if i <= MAX_ID => (k, i as Id),
                _ => return Err(Rejected { kind: 0, id: 0, read: false, error: Error::Malformed("message head") }),
            },
            _ => return Err(Rejected { kind: 0, id: 0, read: false, error: Error::Malformed("message head") }),
        };
        decode_body(kind, id, v).map_err(|error| Rejected { kind, id, read: true, error })
    }
}

/// The id rules of spec/wire.md §11.1 and §11.2 (Shared-set request ids, NoRecord).
fn check_id(kind: u64, id: Id) -> Result<(), Error> {
    let ok = match flow(kind) {
        None => return Err(Error::UnknownKind(kind)),
        Some(Flow::Push) => id == 0,
        Some(Flow::Reply) if kind == 0 => true,
        Some(_) => id != 0 && (!top_bit_kind(kind) || id & TOP_BIT != 0) && (kind != 40 || id == NO_RECORD_ID),
    };
    if ok { Ok(()) } else { Err(Error::Malformed("id")) }
}

fn decode_body(kind: u64, id: Id, v: Value) -> Result<Msg, Error> {
    check_id(kind, id)?;
    dec::tuple(v, "message", |f| message(kind, id, f))
}

fn message(kind: u64, id: Id, f: &mut Fields) -> Result<Msg, Error> {
    f.next()?;
    f.next()?;
    Ok(match kind {
        0 => Msg::Error { id, code: Code(f.uint()?) },
        1 => Msg::Ok { id },
        2 => Msg::Ping { id, wall_ms: f.uint()? },
        3 => Msg::Pong { id, wall_ms: f.uint()? },
        11 => Msg::Status { id, codes: f.list(1, MAX_DELETE_ITEMS, "status codes")?.into_iter().map(|v| dec::uint(v, "code").map(Code)).collect::<Result<_, _>>()? },
        14 => {
            let unit = unit(f)?;
            let items = f.list(1, MAX_DELETE_ITEMS, "delete items")?.iter().map(DeleteItem::from_value).collect::<Result<_, _>>()?;
            Msg::Delete { id, unit, items }
        }
        19 => Msg::Fetch { id, max_reply: max_reply(f)?, ids: fetch_ids(f)? },
        20 => Msg::FetchReply { id, items: f.list(0, MAX_FETCH_IDS, "fetch items")?.into_iter().map(fetched).collect::<Result<_, _>>()? },
        47 => Msg::Want { id, max_reply: max_reply(f)?, ids: want_ids(f)? },
        48 => Msg::Wanted {
            id,
            items: f.list(0, MAX_FETCH_IDS, "wanted items")?.into_iter().map(|v| item_entry(v, "wanted item").map(|(c, entry)| WantedItem { commit: CommitId(c), entry })).collect::<Result<_, _>>()?,
        },
        24 => Msg::Auth { id, secret: f.opt()?.map(|v| dec::fixed::<CLIENT_SECRET_LEN>(v, "client secret").map(osis_crypto::Secret32::from_bytes)).transpose()?, session_id: f.fixed()? },
        25 => Msg::Call { id, max_reply: max_reply(f)?, method: f.uint()?, args: f.list(0, usize::MAX, "args")?.into_iter().map(value).collect::<Result<_, _>>()? },
        26 => Msg::Reply { id, outcome: Outcome::from_value(f.next()?)? },
        27 => Msg::Sub { id, max_reply: max_reply(f)?, filter: value(f.next()?)? },
        28 => Msg::Unsub { id, sub_id: sub_id(f)? },
        29 => Msg::Notify { sub_id: sub_id(f)?, payload: Payload::from_value(f.next()?)? },
        32 => Msg::Seek { id, tags: f.list(0, MAX_SEEK_TAGS, "seek tags")?.into_iter().map(|v| dec::fixed(v, "tag")).collect::<Result<_, _>>()? },
        33 => Msg::Found { id, found: f.opt()?.map(|v| dec::tuple(v, "found", |g| Ok((g.fixed()?, Proof::from_value(g.next()?)?)))).transpose()? },
        36 => Msg::Prove { id, name: f.fixed()?, proof: Proof::from_value(f.next()?)? },
        34 => Msg::Resume {
            id,
            nonce: f.fixed()?,
            tags: f.tuples(0, MAX_RESUME_TAGS, "resume tags", |g| Ok((g.fixed()?, g.opt()?.map(RecordAt::of).transpose()?)))?,
        },
        35 => Msg::Resumed { id, nonce: f.fixed()?, tag: f.opt()?.map(|v| dec::fixed(v, "tag")).transpose()?, at: f.opt()?.map(RecordAt::of).transpose()? },
        40 => Msg::NoRecord { id },
        41 => Msg::Pull(Box::new(Pull {
            id,
            cursor: opt_cursor_of(f)?,
            joins: joins(f)?,
            inline_limit: f.uint()?,
            max_reply: max_reply(f)?,
            follow: f.bool()?,
            ephemeral: f.bool()?,
        })),
        42 => {
            let events = events(f)?;
            if events.iter().any(|(_, e)| cursorless_only(e)) {
                return Err(Error::Malformed("full or refused event outside a Stream with no cursor"));
            }
            Msg::PullReply(Box::new(PullReply { id, events, cursor: opt_cursor_of(f)?, whole: f.bool()?, trimmed: f.bool()?, more: f.bool()?, report: f.bool()?, joins: joins(f)? }))
        }
        43 => {
            let st = Stream { events: events(f)?, cursor: opt_cursor_of(f)?, report: f.bool()?, seq: f.uint()? };
            let ok = match st.cursor {
                Some(_) => !st.events.iter().any(|(_, e)| cursorless_only(e)),
                None => st.seq == 0 && !st.report && st.events.iter().all(|(_, e)| cursorless_only(e) || matches!(e, Event::Added { .. })),
            };
            if !ok {
                return Err(Error::Malformed("stream"));
            }
            Msg::Stream(Box::new(st))
        }
        44 => Msg::Applied { cursor: Cursor::new(f.bytes(MAX_CURSOR_BYTES)?)? },
        52 => units_msg(f)?,
        53 => {
            let (address, shown) = shown(f)?;
            Msg::Ended { address, shown }
        }
        54 => {
            let (address, shown) = shown(f)?;
            Msg::Show { address, shown }
        }
        _ => return Err(Error::UnknownKind(kind)),
    })
}

/// `Units [52, 0, kind, n, round, [[unit, class]*], more, Opt(at)]` (spec/wire.md §11.2
/// Units): `n` only in a size, which has no units; `round` (from 1) only in a size or a
/// list; class 255 (gone) only in a name; `more` only in a list; `at` never in a size.
fn units_msg(f: &mut Fields) -> Result<Msg, Error> {
    let kind = match f.uint()? {
        0 => UnitsKind::Size,
        1 => UnitsKind::List,
        2 => UnitsKind::Name,
        3 => UnitsKind::Answer,
        _ => return Err(Error::Malformed("units kind")),
    };
    let n = f.uint()?;
    let round = f.uint()?;
    let units = f.tuples(0, MAX_UNITS, "units", Named::of)?;
    let more = f.bool()?;
    let at = f.opt()?.map(RecordAt::of).transpose()?;
    let ok = (at.is_none() || kind != UnitsKind::Size) && match kind {
        UnitsKind::Size => round > 0 && units.is_empty() && !more,
        UnitsKind::List => n == 0 && round > 0 && units.iter().all(|n| n.class.is_some()),
        UnitsKind::Name => n == 0 && round == 0 && !more,
        UnitsKind::Answer => n == 0 && round == 0 && !more && units.iter().all(|n| n.class.is_some()),
    };
    if !ok {
        return Err(Error::Malformed("units"));
    }
    Ok(Msg::Units { kind, n, round, units, more, at })
}

/// Events only a Stream with no cursor carries (spec/wire.md §11.2 Events).
fn cursorless_only(e: &Event) -> bool {
    matches!(e, Event::Full(_) | Event::Refused(..))
}

/// `address, [copy*], [record*], [piece*]`, one copy or record at least.
fn shown(f: &mut Fields) -> Result<([u8; 32], Certificates), Error> {
    let address = f.fixed()?;
    let (commits, records, pieces) = (f.next()?, f.next()?, f.next()?);
    let shown = Certificates::from_values(&commits, &records, &pieces)?;
    if shown.is_empty() {
        return Err(Error::Malformed("nothing shown"));
    }
    Ok((address, shown))
}

/// A reply allowance: `SMALL_REPLY..=REPLY_BUDGET` (spec/wire.md §11.2).
fn max_reply(f: &mut Fields) -> Result<u64, Error> {
    let m = f.uint()?;
    if m < SMALL_REPLY as u64 || m > REPLY_BUDGET as u64 {
        return Err(Error::Malformed("max_reply"));
    }
    Ok(m)
}

/// A subscription's id: a request id, so nonzero and below 2^32.
fn sub_id(f: &mut Fields) -> Result<Id, Error> {
    match f.uint()? {
        0 => Err(Error::Malformed("sub id 0")),
        n => Id::try_from(n).map_err(|_| Error::Malformed("sub id")),
    }
}

/// A unit's name (spec/wire.md §8 Unit): a kind byte, 0 to 2, then an address.
fn unit(f: &mut Fields) -> Result<UnitName, Error> {
    let n: [u8; osis_blob::UNIT_NAME_LEN] = f.fixed()?;
    if n[0] > 2 {
        return Err(Error::Malformed("unit kind"));
    }
    Ok(UnitName(n))
}

fn wrap(f: &mut Fields) -> Result<Wrap, Error> {
    Ok(Wrap::from_slice(&f.bytes(osis_crypto::WRAP_LEN)?)?)
}

/// `Opt(stamp)`.
fn stamp_of(f: &mut Fields) -> Result<Option<Stamp>, Error> {
    Ok(f.opt()?.map(|v| Stamp::from_value(&v)).transpose()?)
}

/// An entry of a FetchReply or Wanted: `[blob, wrap, Opt(stamp)]`.
type ItemEntry = (Vec<u8>, Wrap, Option<Stamp>);

/// A FetchReply or Wanted item: `[id, Opt([blob, wrap, Opt(stamp)])]`.
fn item_entry(v: Value, what: &'static str) -> Result<([u8; 32], Option<ItemEntry>), Error> {
    let entry = |v| dec::tuple(v, "item entry", |e| Ok((e.bytes(MAX_BLOB)?, wrap(e)?, stamp_of(e)?)));
    dec::tuple(v, what, |f| Ok((f.fixed()?, f.opt()?.map(entry).transpose()?)))
}

fn entry_item(id: &[u8; 32], entry: Option<&ItemEntry>) -> Value {
    let e = entry.map(|(blob, wrap, stamp)| Value::List(vec![Value::bytes(blob), Value::bytes(wrap.as_bytes()), Value::opt(stamp.as_ref().map(Stamp::to_value))]));
    Value::List(vec![Value::bytes(id), Value::opt(e)])
}

fn fetched(v: Value) -> Result<Fetched, Error> {
    let (id, entry) = item_entry(v, "fetch item")?;
    Ok(Fetched { blob_id: BlobId(id), entry })
}

fn fetched_value(f: &Fetched) -> Value {
    entry_item(&f.blob_id.0, f.entry.as_ref())
}

fn event(v: Value) -> Result<Event, Error> {
    dec::tuple(v, "event", |f| {
        Ok(match f.uint()? {
            0 => Event::Added {
                blob_id: BlobId(f.fixed()?),
                blob: f.opt()?.map(|v| dec::bytes(v, MAX_BLOB, "blob")).transpose()?,
                wrap: wrap(f)?,
                stamp: stamp_of(f)?,
            },
            1 => Event::Deleted(BlobId(f.fixed()?)),
            2 => Event::Full(f.bool()?),
            4 => match (BlobId(f.fixed()?), Code(f.uint()?)) {
                (_, Code::OK | Code::STORAGE_CAP) => return Err(Error::Malformed("refused event code")),
                (b, c) => Event::Refused(b, c),
            },
            6 => Event::Began,
            _ => return Err(Error::Malformed("event")),
        })
    })
}

fn event_value(e: &Event) -> Value {
    Value::List(match e {
        Event::Added { blob_id, blob, wrap, stamp } => vec![Value::uint(0), Value::bytes(&blob_id.0), Value::opt(blob.as_deref().map(Value::bytes)), Value::bytes(wrap.as_bytes()), Value::opt(stamp.as_ref().map(Stamp::to_value))],
        Event::Deleted(id) => vec![Value::uint(1), Value::bytes(&id.0)],
        Event::Full(full) => vec![Value::uint(2), Value::Bool(*full)],
        Event::Refused(id, code) => vec![Value::uint(4), Value::bytes(&id.0), Value::uint(code.0)],
        Event::Began => vec![Value::uint(6)],
    })
}

/// Bytes one unit's event takes inside a PullReply or Stream, exactly: what a server pages by
/// against `max_reply`. Counted from the heads, so no blob is copied.
pub fn stream_event_len(e: &Event) -> usize {
    let bstr = |n: usize| cbor::head_len(n as u64) + n;
    let uint = |n: u64| cbor::head_len(n);
    let opt = |inner: Option<usize>| 1 + inner.unwrap_or(0);
    let event = match e {
        Event::Added { blob, wrap, stamp, .. } => 1 + 1 + bstr(32) + opt(blob.as_ref().map(|b| bstr(b.len()))) + bstr(wrap.as_bytes().len()) + opt(stamp.as_ref().map(|s| cbor::encode(&s.to_value()).len())),
        Event::Deleted(_) => 1 + 1 + bstr(32),
        Event::Full(_) => 1 + 1 + 1,
        Event::Refused(_, c) => 1 + 1 + bstr(32) + uint(c.0),
        Event::Began => 1 + 1,
    };
    1 + bstr(osis_blob::UNIT_NAME_LEN) + event
}

fn events(f: &mut Fields) -> Result<Vec<(UnitName, Event)>, Error> {
    f.tuples(0, usize::MAX, "events", |g| Ok((unit(g)?, event(g.next()?)?)))
}

fn events_value(es: &[(UnitName, Event)]) -> Value {
    Value::List(es.iter().map(|(s, e)| Value::List(vec![Value::bytes(&s.0), event_value(e)])).collect())
}

fn opt_cursor(c: &Option<Cursor>) -> Value {
    Value::opt(c.as_ref().map(|c| Value::bytes(c.as_bytes())))
}

fn opt_cursor_of(f: &mut Fields) -> Result<Option<Cursor>, Error> {
    f.opt()?.map(|v| dec::bytes(v, MAX_CURSOR_BYTES, "cursor").and_then(Cursor::new)).transpose()
}

/// What a Fetch asks: a unit and its blob IDs, at most `MAX_FETCH_IDS` blob IDs in all, each
/// blob ID once (a FetchReply item names its blob ID alone).
fn fetch_ids(f: &mut Fields) -> Result<Vec<(UnitName, Vec<BlobId>)>, Error> {
    let asked = ids_by_unit(f, "fetch ids", |v, what| dec::fixed(v, what).map(BlobId))?;
    let mut seen = std::collections::BTreeSet::new();
    if !asked.iter().flat_map(|(_, ids)| ids).all(|b| seen.insert(*b)) {
        return Err(Error::Malformed("fetch: a blob ID twice"));
    }
    Ok(asked)
}

/// `[[unit, [id+]]+]`, at most `MAX_FETCH_IDS` IDs in all.
fn ids_by_unit<T>(f: &mut Fields, what: &'static str, id: fn(Value, &'static str) -> Result<T, Error>) -> Result<Vec<(UnitName, Vec<T>)>, Error> {
    let mut left = MAX_FETCH_IDS;
    // a unit's list holds an ID or more, so the IDs left bound the lists too
    f.tuples(1, usize::MAX, what, |g| {
        let s = unit(g)?;
        let ids: Vec<T> = g.list(1, left, what)?.into_iter().map(|v| id(v, what)).collect::<Result<_, _>>()?;
        left -= ids.len();
        Ok((s, ids))
    })
}

/// What a Want asks: a unit and the bodies asked of it, at most `MAX_FETCH_IDS` in all, each once
/// per unit.
fn want_ids(f: &mut Fields) -> Result<Vec<(UnitName, Vec<WantId>)>, Error> {
    let body = |v, what| dec::tuple(v, what, |g| Ok(WantId { commit: CommitId(g.fixed()?), ends: g.opt()?.map(|t| dec::uint(t, what)).transpose()? }));
    let asked = ids_by_unit(f, "want ids", body)?;
    let mut seen = std::collections::BTreeSet::new();
    if !asked.iter().flat_map(|(s, ids)| ids.iter().map(move |c| (s, c))).all(|x| seen.insert(x)) {
        return Err(Error::Malformed("want: a body twice under one unit"));
    }
    Ok(asked)
}

fn joins(f: &mut Fields) -> Result<Vec<Join>, Error> {
    f.tuples(0, usize::MAX, "joins", |g| Ok((unit(g)?, opt_cursor_of(g)?)))
}

fn joins_value(js: &[Join]) -> Value {
    Value::List(js.iter().map(|(s, c)| Value::List(vec![Value::bytes(&s.0), opt_cursor(c)])).collect())
}

#[cfg(test)]
mod tests;
