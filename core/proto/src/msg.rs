//! Protocol version 1 messages (spec/wire.md §11.2) with their caps and decoder limits (§12).
//! Steps, delete items and holder keys are osis-blob's types; the wire carries steps as their
//! canonical bytes in byte strings. Decoding takes
//! only canonical CBOR (spec/data-model.md §5) in each kind's exact layout, so whatever decodes
//! re-encodes to the bytes it came from.

use crate::Error;
use crate::api::{Outcome, Payload, value};
use crate::dec::{self, Fields};
use crate::limits::*;
use crate::Proof;
use osis_base::{BlobId, CommitId, Limits, Tid, Value, cbor};
pub use osis_crypto::Signature;
pub use osis_blob::{Certificates, DeleteItem, Step, StepId, UnitId};
use std::cell::Cell;

pub const WRAP_LEN: usize = osis_crypto::WRAP_LEN;
/// A wrap: 57 bytes (spec/wire.md §5).
pub type Wrap = [u8; WRAP_LEN];
/// A stamp: a raw Ed25519 signature by the head's write key (spec/wire.md §11.2 Stamp).
pub type Stamp = Signature;
/// A request id, below 2^32 (spec/wire.md §11.1).
pub type Id = u32;

/// Status codes (spec/wire.md §11.2). An Error or a Shared may carry a code this build does not
/// name.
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
    pub const DEPOSIT_BUDGET_FULL: Code = Code(5);
    pub const TOMBSTONED: Code = Code(6);
    pub const EXPIRED: Code = Code(7);
    pub const NOT_OPEN: Code = Code(8);
    /// A signature under an earlier key of the unit's role.
    pub const NOT_HEAD_KEY: Code = Code(9);
    pub const UNSUPPORTED: Code = Code(11);
    pub const STORAGE_CAP: Code = Code(12);
    pub const UNKNOWN_UNIT: Code = Code(13);
    /// Refused for no stated reason (an Offer item, a shared-set request with no shared set
    /// kept).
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

/// `event := [0, blob_id, Opt(blob), wrap, Opt(stamp)] | [1, blob_id] | [2, full] | [3, step] |
/// [4, blob_id, code]` (spec/wire.md §11.2 Events).
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)] // a step carries parsed keys; boxing buys nothing here
pub enum Event {
    /// An entry added, or a deposited one stamped: its wrap and stamp replaced. No stamp:
    /// deposited.
    Added { blob_id: BlobId, blob: Option<Vec<u8>>, wrap: Wrap, stamp: Option<Stamp> },
    Deleted(BlobId),
    /// The sender is full for the unit (true) or has room again (false). Only in a Stream
    /// with no cursor.
    Full(bool),
    /// A new head.
    Head(Step),
    /// The sender refused a pulled entry for anything but room, with the refusal's code. Only
    /// in a Stream with no cursor.
    Refused(BlobId, Code),
}

/// A FetchReply item: the entry of the blob ID, or none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetched {
    pub blob_id: BlobId,
    /// `[blob, wrap, Opt(stamp)]`.
    pub entry: Option<(Vec<u8>, Wrap, Option<Stamp>)>,
}

/// A Wanted item: the commit asked and an entry of its body under the item's unit, or none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WantedItem {
    pub commit: CommitId,
    /// `[blob, wrap, Opt(stamp)]`.
    pub entry: Option<(Vec<u8>, Wrap, Option<Stamp>)>,
}

/// A member entering a Pull's stream from its own cursor, or (none) the start; in a PullReply,
/// a join still in pages at its cursor or (none) one the server does not share. A Lost item has
/// the same shape: the unit and where it stopped for the receiver.
pub type Join = (UnitId, Option<Cursor>);

/// `Pull [41, id, Opt(cursor), [join*], inline_limit, max_reply, follow, ephemeral, Opt(anchor)]`:
/// `anchor` is a cursor of the server's log its Applied gave the requester, which the server
/// checks names a position of its history (spec/sync-streams.md §4 Reports).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pull {
    pub id: Id,
    pub cursor: Option<Cursor>,
    pub joins: Vec<Join>,
    pub inline_limit: u64,
    pub max_reply: u64,
    pub follow: bool,
    pub ephemeral: bool,
    pub anchor: Option<Cursor>,
}

/// `PullReply [42, id, [[unit, event]*], Opt(cursor), whole, trimmed, more, report, [join*]]`:
/// `trimmed` (with `whole`): a cursor the Pull named is on this store's history below its
/// deletion horizon, so deletions since it are not all in the log. `joins` are the Pull's joins
/// not in the stream at `cursor`: still in pages at their own cursor, or (none) not shared here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullReply {
    pub id: Id,
    pub events: Vec<(UnitId, Event)>,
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
    pub events: Vec<(UnitId, Event)>,
    pub cursor: Option<Cursor>,
    pub report: bool,
    /// Streams with a cursor the server sent on the connection since its last PullReply; 0 in
    /// one without a cursor.
    pub seq: u64,
}

/// A Deposit item `[2, unit, blob, wrap, sig]` (spec/wire.md §11.2 Offer, Deposit item).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DepositItem {
    pub unit: UnitId,
    pub blob: Vec<u8>,
    pub wrap: Wrap,
    /// By the deposit key under `"osis v1 deposit"` (`"osis v1 role entry"` for a role entry).
    pub sig: Signature,
}

/// What a side does with a unit, as it declares naming it (spec/sync-opens.md §4 Source; `class`,
/// spec/wire.md §11.2 Units): how it holds it (spec/sync.md §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SourceClass {
    /// It reads S (0).
    Reader,
    /// It keeps S unread (1).
    Store,
    /// It holds S's thing as a stub: S's role entries alone (2).
    Stub,
}

impl SourceClass {
    fn value(self) -> Value {
        Value::uint(match self {
            SourceClass::Reader => 0,
            SourceClass::Store => 1,
            SourceClass::Stub => 2,
        })
    }

    fn of(n: u64) -> Result<SourceClass, Error> {
        match n {
            0 => Ok(SourceClass::Reader),
            1 => Ok(SourceClass::Store),
            2 => Ok(SourceClass::Stub),
            _ => Err(Error::Malformed("class")),
        }
    }
}

/// The level of an open (spec/sync-opens.md §4): 0 sync, 1 read. An open at read is one at
/// sync too.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Sync,
    Read,
}

impl Level {
    fn value(self) -> Value {
        Value::uint(match self {
            Level::Sync => 0,
            Level::Read => 1,
        })
    }

    fn of(n: u64) -> Result<Level, Error> {
        match n {
            0 => Ok(Level::Sync),
            1 => Ok(Level::Read),
            _ => Err(Error::Malformed("level")),
        }
    }
}

/// A Units item `[unit, class, flags, [tid*]]` (spec/wire.md §11.2 Units).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitItem {
    pub unit: UnitId,
    /// The sender's class for it; none (255): it no longer syncs it.
    pub class: Option<SourceClass>,
    /// Flag bit 0: the sender lacks the thing's record.
    pub wanted: bool,
    /// In an answer to a wanted unit: the thing's record chain up to its independent by the
    /// sender's view, its mint admin first (empty: not told, or the thing is independent).
    pub chain: Vec<Tid>,
}

/// What a Units message is (spec/wire.md §11.2 Units, spec/sync-opens.md §4 Finding units).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitsKind {
    /// Units the sender names, answered with those the receiver shares (0).
    Name,
    /// Units the sender shares of those named or listed to it (1).
    Answer,
    /// A page of the sender's list (2): the receiver answers after the last page.
    List,
    /// The answers to a list are all sent (3).
    Done,
    /// How many units the sender may name within the open (4): the side naming fewer lists.
    Size(u64),
}

/// `item := [0, hit, Opt(sig), level] | [2, unit, blob, wrap, sig]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OfferItem {
    /// A Hit with the open signature proving its credential, where it needs one; `level`: the
    /// open's (read only for a read proof's Hit).
    Hit { hit: [u8; 32], sig: Option<Signature>, level: Level },
    Deposit(DepositItem),
}

/// One answer of a Shared: `[code, Opt(tag), Opt(sig), level]`. Only code 0 carries anything
/// (any other names level 0), and a `sig` only beside a tag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedItem {
    pub code: Code,
    pub tag: Option<[u8; 32]>,
    /// An open signature by the sync key of the replier's step.
    pub sig: Option<Signature>,
    /// Accepting a Hit: the Hit's level.
    pub level: Level,
}

impl SharedItem {
    /// An answer carrying its code alone.
    pub fn code(code: Code) -> SharedItem {
        SharedItem { code, tag: None, sig: None, level: Level::Sync }
    }
}

/// `ditem` is osis-blob's `DeleteItem`; a proof is a `Proof`.
/// Every message after Hello (spec/wire.md §11.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Msg {
    Error { id: Id, code: Code },
    Ok { id: Id },
    Ping { id: Id, wall_ms: u64 },
    Pong { id: Id, wall_ms: u64 },
    /// One code per item of a Delete, in order.
    Status { id: Id, codes: Vec<Code> },
    /// The answerer's path of independent thing `tid` after `after` (none: from its root;
    /// spec/sync-store.md §6 Head).
    Head { id: Id, tid: Tid, after: Option<StepId> },
    /// Steps of the answerer's path, in order, at most `MAX_HEAD_STEPS`.
    HeadReply { id: Id, steps: Vec<Step> },
    Delete { id: Id, unit: UnitId, items: Vec<DeleteItem> },
    /// Blob IDs to fetch, grouped by unit (each blob ID once; at most `MAX_FETCH_IDS` in all).
    Fetch { id: Id, max_reply: u64, ids: Vec<(UnitId, Vec<BlobId>)> },
    FetchReply { id: Id, items: Vec<Fetched> },
    /// Commit IDs whose bodies are asked for, grouped by unit (spec/sync-judgement.md §3 Asked
    /// by ID; at most `MAX_FETCH_IDS` in all, each once per unit).
    Want { id: Id, max_reply: u64, ids: Vec<(UnitId, Vec<CommitId>)> },
    /// One item per commit asked, in request order, a prefix of them.
    Wanted { id: Id, items: Vec<WantedItem> },
    /// A main session sends no secret; a client session its bearer secret.
    Auth { id: Id, secret: Option<osis_crypto::Secret32>, session_id: [u8; SESSION_ID_LEN] },
    Call { id: Id, max_reply: u64, method: u64, args: Vec<Value> },
    Reply { id: Id, outcome: Outcome },
    /// The id names the subscription.
    Sub { id: Id, max_reply: u64, filter: Value },
    Unsub { id: Id, sub_id: Id },
    Notify { sub_id: Id, payload: Payload },
    /// A thing the sender is stranded on, the holder it reads the thing's actor through and
    /// that holder's holder keys (spec/wire.md §9).
    Stranded { id: Id, tid: Tid, holder: Tid, keys: Certificates },
    /// Proofs, and certificate copies of grant writes on their key hops and claimed paths with
    /// their evidence and records (spec/wire.md §11.2 Prove).
    Prove { id: Id, proofs: Vec<Proof>, copies: Certificates },
    Proved { id: Id, proofs: Vec<Proof>, copies: Certificates },
    Resume { id: Id, nonce: [u8; 32], tags: Vec<[u8; 32]> },
    Resumed { id: Id, nonce: [u8; 32], tag: Option<[u8; 32]> },
    /// One page of generation `generation` of a side's filter; `base` present: additions to it.
    Beacons { id: Id, generation: u64, base: Option<u64>, f: u8, lo: u64, hi: u64, gcs: Vec<u8>, more: bool },
    Offer { id: Id, items: Vec<OfferItem> },
    Lost { id: Id, items: Vec<Join> },
    Shared { id: Id, items: Vec<SharedItem> },
    NoRecord { id: Id },
    Pull(Box<Pull>),
    PullReply(Box<PullReply>),
    Stream(Box<Stream>),
    /// `Applied [44, 0, cursor, stored, Opt(anchor)]`: `stored`, the requester stored `cursor`
    /// (no listing from the start under way); `anchor`, a cursor of the requester's own log at or
    /// past its events of what the messages reported carried.
    Applied { cursor: Cursor, stored: bool, anchor: Option<Cursor> },
    /// The digest over the record's opens.
    Digest { digest: [u8; 32] },
    /// The record's opens, each with its units' digest.
    Members { opens: Vec<(Tid, Level, [u8; 32])>, more: bool },
    /// Units the sender names within its open of `tid` (spec/sync-opens.md §4 Finding units).
    Units { tid: Tid, kind: UnitsKind, units: Vec<UnitItem>, more: bool },
    /// The sender's head of `tid` moved (spec/sync-opens.md §5 HeadMoved).
    HeadMoved { tid: Tid },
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

/// The flow of a kind version 1 knows, `None` for any other.
pub fn flow(kind: u64) -> Option<Flow> {
    Some(match kind {
        2 | 14 | 19 | 24 | 25 | 27 | 28 | 30 | 32 | 34 | 36 | 37 | 38 | 40 | 41 | 47 | 49 => Flow::Request,
        0 | 1 | 3 | 11 | 20 | 26 | 33 | 35 | 39 | 42 | 48 | 50 => Flow::Reply,
        29 | 43 | 44 | 45 | 46 | 51 | 52 => Flow::Push,
        _ => return None,
    })
}

/// Whether a message of kind `reply` answers a request of kind `request` (spec/wire.md §11.2):
/// an Error answers any request; any other reply kind only its own requests.
pub fn answers(request: u64, reply: u64) -> bool {
    reply == 0
        || match request {
            2 => reply == 3,
            28 | 30 => reply == 1,
            14 => reply == 11,
            19 => reply == 20,
            24 | 25 | 27 => reply == 26,
            32 => reply == 33,
            34 => reply == 35,
            36 | 37 | 38 | 40 => reply == 39,
            41 => reply == 42,
            47 => reply == 48,
            49 => reply == 50,
            _ => false,
        }
}

/// Kinds whose id has its top bit set: the shared set's and the stream's requests and their
/// answers, Fetch and FetchReply among them (spec/wire.md §11.2 Shared-set request ids).
pub fn top_bit_kind(kind: u64) -> bool {
    matches!(kind, 19 | 20 | 36..=42 | 47 | 48)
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
        !self.read || matches!(self.error, Error::UnknownKind(_)) || flow(self.kind).is_none_or(|f| f == Flow::Request)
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
    pub fn kind(&self) -> u64 {
        use Msg::*;
        match self {
            Error { .. } => 0,
            Ok { .. } => 1,
            Ping { .. } => 2,
            Pong { .. } => 3,
            Status { .. } => 11,
            Delete { .. } => 14,
            Fetch { .. } => 19,
            FetchReply { .. } => 20,
            Auth { .. } => 24,
            Call { .. } => 25,
            Reply { .. } => 26,
            Sub { .. } => 27,
            Unsub { .. } => 28,
            Notify { .. } => 29,
            Stranded { .. } => 30,
            Prove { .. } => 32,
            Proved { .. } => 33,
            Resume { .. } => 34,
            Resumed { .. } => 35,
            Beacons { .. } => 36,
            Offer { .. } => 37,
            Lost { .. } => 38,
            Shared { .. } => 39,
            NoRecord { .. } => 40,
            Pull(_) => 41,
            PullReply(_) => 42,
            Stream(_) => 43,
            Applied { .. } => 44,
            Digest { .. } => 45,
            Members { .. } => 46,
            Want { .. } => 47,
            Wanted { .. } => 48,
            Head { .. } => 49,
            HeadReply { .. } => 50,
            HeadMoved { .. } => 51,
            Units { .. } => 52,
        }
    }

    /// The request id (0 in a push).
    pub fn id(&self) -> Id {
        use Msg::*;
        match self {
            Error { id, .. } | Ok { id } | Ping { id, .. } | Pong { id, .. } | Status { id, .. } | Delete { id, .. } | Fetch { id, .. } | FetchReply { id, .. } | Want { id, .. } | Wanted { id, .. } | Auth { id, .. } | Call { id, .. } | Reply { id, .. } | Sub { id, .. } | Unsub { id, .. } | Stranded { id, .. } | Prove { id, .. } | Proved { id, .. } | Resume { id, .. } | Resumed { id, .. } | Beacons { id, .. } | Offer { id, .. } | Lost { id, .. } | Shared { id, .. } | NoRecord { id } | Head { id, .. } | HeadReply { id, .. } => *id,
            Pull(p) => p.id,
            PullReply(r) => r.id,
            Notify { .. } | Stream(_) | Applied { .. } | Digest { .. } | Members { .. } | Units { .. } | HeadMoved { .. } => 0,
        }
    }

    pub fn flow(&self) -> Flow {
        flow(self.kind()).unwrap_or(Flow::Push)
    }

    /// Sets the request id (a request's, or the one a reply answers); a push keeps id 0.
    pub fn set_id(&mut self, new: Id) {
        use Msg::*;
        match self {
            Error { id, .. } | Ok { id } | Ping { id, .. } | Pong { id, .. } | Status { id, .. } | Delete { id, .. } | Fetch { id, .. } | FetchReply { id, .. } | Want { id, .. } | Wanted { id, .. } | Auth { id, .. } | Call { id, .. } | Reply { id, .. } | Sub { id, .. } | Unsub { id, .. } | Stranded { id, .. } | Prove { id, .. } | Proved { id, .. } | Resume { id, .. } | Resumed { id, .. } | Beacons { id, .. } | Offer { id, .. } | Lost { id, .. } | Shared { id, .. } | NoRecord { id } | Head { id, .. } | HeadReply { id, .. } => *id = new,
            Pull(p) => p.id = new,
            PullReply(r) => r.id = new,
            Notify { .. } | Stream(_) | Applied { .. } | Digest { .. } | Members { .. } | Units { .. } | HeadMoved { .. } => {}
        }
    }

    pub fn to_value(&self) -> Value {
        use Msg as M;
        let k = Value::uint(self.kind());
        let id = Value::uint(u64::from(self.id()));
        let s = |x: &Tid| Value::bytes(x.as_bytes());
        let u = |x: &UnitId| Value::bytes(&x.0);
        let items = match self {
            M::Error { code, .. } => vec![k, id, Value::uint(code.0)],
            M::Ok { .. } | M::NoRecord { .. } => vec![k, id],
            M::Ping { wall_ms, .. } | M::Pong { wall_ms, .. } => vec![k, id, Value::uint(*wall_ms)],
            M::Status { codes, .. } => vec![k, id, Value::List(codes.iter().map(|c| Value::uint(c.0)).collect())],
            M::Delete { unit, items, .. } => vec![k, id, u(unit), Value::List(items.iter().map(DeleteItem::to_value).collect())],
            M::Fetch { max_reply, ids, .. } => vec![k, id, Value::uint(*max_reply), Value::List(ids.iter().map(|(x, bs)| Value::List(vec![u(x), Value::List(bs.iter().map(|i| Value::bytes(&i.0)).collect())])).collect())],
            M::FetchReply { items, .. } => vec![k, id, Value::List(items.iter().map(fetched_value).collect())],
            M::Want { max_reply, ids, .. } => vec![k, id, Value::uint(*max_reply), Value::List(ids.iter().map(|(x, cs)| Value::List(vec![u(x), Value::List(cs.iter().map(|c| Value::bytes(&c.0)).collect())])).collect())],
            M::Wanted { items, .. } => vec![k, id, Value::List(items.iter().map(|w| entry_item(&w.commit.0, w.entry.as_ref())).collect())],
            M::Auth { secret, session_id, .. } => vec![k, id, Value::opt(secret.as_ref().map(|s| Value::bytes(s.expose()))), Value::bytes(session_id)],
            M::Call { max_reply, method, args, .. } => vec![k, id, Value::uint(*max_reply), Value::uint(*method), Value::List(args.clone())],
            M::Reply { outcome, .. } => vec![k, id, outcome.to_value()],
            M::Sub { max_reply, filter, .. } => vec![k, id, Value::uint(*max_reply), filter.clone()],
            M::Unsub { sub_id, .. } => vec![k, id, Value::uint(u64::from(*sub_id))],
            M::Notify { sub_id, payload } => vec![k, id, Value::uint(u64::from(*sub_id)), payload.to_value()],
            M::Stranded { tid, holder, keys, .. } => {
                let [commits, records] = keys.to_values();
                vec![k, id, s(tid), Value::bytes(holder.as_bytes()), commits, records]
            }
            M::Prove { proofs, copies, .. } | M::Proved { proofs, copies, .. } => {
                let [commits, records] = copies.to_values();
                vec![k, id, proofs_value(proofs), commits, records]
            }
            M::Resume { nonce, tags, .. } => vec![k, id, Value::bytes(nonce), Value::List(tags.iter().map(|t| Value::bytes(t)).collect())],
            M::Resumed { nonce, tag, .. } => vec![k, id, Value::bytes(nonce), Value::opt(tag.as_ref().map(|t| Value::bytes(t)))],
            M::Beacons { generation, base, f, lo, hi, gcs, more, .. } => vec![k, id, Value::uint(*generation), Value::opt(base.map(Value::uint)), Value::uint(u64::from(*f)), Value::uint(*lo), Value::uint(*hi), Value::bytes(gcs), Value::Bool(*more)],
            M::Offer { items, .. } => vec![k, id, Value::List(items.iter().map(offer_item_value).collect())],
            M::Lost { items, .. } => vec![k, id, joins_value(items)],
            M::Shared { items, .. } => vec![k, id, Value::List(items.iter().map(shared_item_value).collect())],
            M::Pull(p) => vec![k, id, opt_cursor(&p.cursor), joins_value(&p.joins), Value::uint(p.inline_limit), Value::uint(p.max_reply), Value::Bool(p.follow), Value::Bool(p.ephemeral), opt_cursor(&p.anchor)],
            M::PullReply(r) => vec![k, id, events_value(&r.events), opt_cursor(&r.cursor), Value::Bool(r.whole), Value::Bool(r.trimmed), Value::Bool(r.more), Value::Bool(r.report), joins_value(&r.joins)],
            M::Stream(st) => vec![k, id, events_value(&st.events), opt_cursor(&st.cursor), Value::Bool(st.report), Value::uint(st.seq)],
            M::Applied { cursor, stored, anchor } => vec![k, id, Value::bytes(cursor.as_bytes()), Value::Bool(*stored), opt_cursor(anchor)],
            M::Digest { digest } => vec![k, id, Value::bytes(digest)],
            M::Members { opens, more } => vec![k, id, Value::List(opens.iter().map(|(t, l, d)| Value::List(vec![s(t), l.value(), Value::bytes(d)])).collect()), Value::Bool(*more)],
            M::Units { tid, kind, units, more } => {
                let (c, n) = match kind {
                    UnitsKind::Name => (0, 0),
                    UnitsKind::Answer => (1, 0),
                    UnitsKind::List => (2, 0),
                    UnitsKind::Done => (3, 0),
                    UnitsKind::Size(n) => (4, *n),
                };
                vec![k, id, s(tid), Value::uint(c), Value::uint(n), Value::List(units.iter().map(unit_item_value).collect()), Value::Bool(*more)]
            }
            M::Head { tid, after, .. } => vec![k, id, s(tid), Value::opt(after.map(|x| Value::bytes(&x.0)))],
            M::HeadReply { steps, .. } => vec![k, id, Value::List(steps.iter().map(step_value).collect())],
            M::HeadMoved { tid } => vec![k, id, s(tid)],
        };
        Value::List(items)
    }

    /// The frame body. The sender keeps it within `MAX_MESSAGE` (it pages).
    pub fn encode(&self) -> Vec<u8> {
        cbor::encode(&self.to_value())
    }

    /// Decodes a frame body, enforcing every layout rule and cap of spec/wire.md §11.2 and the
    /// limits of §13. Memory: items are counted before they are built, those of the canonical
    /// bytes a byte string carries (steps) included, so a message builds
    /// at most `MAX_MESSAGE_ITEMS` values in all beside its bytes.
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
        decode_body(kind, id, v, &Items(Cell::new(MAX_MESSAGE_ITEMS - items))).map_err(|error| Rejected { kind, id, read: true, error })
    }
}

/// The CBOR items a message may still build (spec/wire.md §12: at most `MAX_MESSAGE_ITEMS` in
/// all): canonical bytes carried in a byte string are counted against it before they are decoded.
struct Items(Cell<usize>);

impl Items {
    /// `bytes` decoded at `depth`, once its items fit what is left.
    fn decode(&self, bytes: &[u8], depth: usize) -> Result<Value, Error> {
        let limits = Limits::new(depth, MAX_MESSAGE);
        let mut n = 0usize;
        cbor::visit_items(bytes, &limits, &mut |_, _, _| n += 1)?;
        let left = self.0.get().checked_sub(n).ok_or(Error::Cap("message items"))?;
        self.0.set(left);
        Ok(cbor::decode(bytes, &limits)?)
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

fn decode_body(kind: u64, id: Id, v: Value, n: &Items) -> Result<Msg, Error> {
    check_id(kind, id)?;
    let mut f = Fields::range(v, 2, usize::MAX, "message")?;
    f.next()?;
    f.next()?;
    let msg = match kind {
        0 => Msg::Error { id, code: Code(f.uint()?) },
        1 => Msg::Ok { id },
        2 => Msg::Ping { id, wall_ms: f.uint()? },
        3 => Msg::Pong { id, wall_ms: f.uint()? },
        11 => Msg::Status { id, codes: f.list(1, MAX_DELETE_ITEMS, "status codes")?.into_iter().map(|v| dec::uint(v, "code").map(Code)).collect::<Result<_, _>>()? },
        14 => {
            let unit = unit_id(&mut f)?;
            let items = f.list(1, MAX_DELETE_ITEMS, "delete items")?.iter().map(DeleteItem::from_value).collect::<Result<_, _>>()?;
            Msg::Delete { id, unit, items }
        }
        19 => Msg::Fetch { id, max_reply: max_reply(&mut f)?, ids: fetch_ids(f.list(1, MAX_FETCH_IDS, "fetch groups")?)? },
        20 => Msg::FetchReply { id, items: f.list(0, MAX_FETCH_IDS, "fetch items")?.into_iter().map(fetched).collect::<Result<_, _>>()? },
        47 => Msg::Want { id, max_reply: max_reply(&mut f)?, ids: want_ids(f.list(1, MAX_FETCH_IDS, "want groups")?)? },
        48 => Msg::Wanted {
            id,
            items: f.list(0, MAX_FETCH_IDS, "wanted items")?.into_iter().map(|v| item_entry(v, "wanted item").map(|(c, entry)| WantedItem { commit: CommitId(c), entry })).collect::<Result<_, _>>()?,
        },
        24 => Msg::Auth { id, secret: f.opt()?.map(|v| dec::fixed::<CLIENT_SECRET_LEN>(v, "client secret").map(osis_crypto::Secret32::from_bytes)).transpose()?, session_id: f.fixed()? },
        25 => Msg::Call { id, max_reply: max_reply(&mut f)?, method: f.uint()?, args: f.list(0, usize::MAX, "args")?.into_iter().map(value).collect::<Result<_, _>>()? },
        26 => Msg::Reply { id, outcome: Outcome::from_value(f.next()?)? },
        27 => Msg::Sub { id, max_reply: max_reply(&mut f)?, filter: value(f.next()?)? },
        28 => Msg::Unsub { id, sub_id: sub_id(&mut f)? },
        29 => Msg::Notify { sub_id: sub_id(&mut f)?, payload: Payload::from_value(f.next()?)? },
        30 => {
            let tid = tid(&mut f)?;
            let holder = Tid::from_bytes(f.fixed()?);
            let (commits, records) = (f.next()?, f.next()?);
            Msg::Stranded { id, tid, holder, keys: Certificates::from_values(&commits, &records, usize::MAX)? }
        }
        32 => {
            let (proofs, copies) = proofs(&mut f)?;
            Msg::Prove { id, proofs, copies }
        }
        33 => {
            let (proofs, copies) = proofs(&mut f)?;
            Msg::Proved { id, proofs, copies }
        }
        34 => Msg::Resume { id, nonce: f.fixed()?, tags: f.list(0, MAX_RESUME_TAGS, "resume tags")?.into_iter().map(|v| dec::fixed(v, "tag")).collect::<Result<_, _>>()? },
        35 => Msg::Resumed { id, nonce: f.fixed()?, tag: f.opt()?.map(|v| dec::fixed(v, "tag")).transpose()? },
        36 => beacons(id, &mut f)?,
        37 => Msg::Offer { id, items: f.list(1, MAX_OFFER_ITEMS, "offer items")?.into_iter().map(offer_item).collect::<Result<_, _>>()? },
        38 => Msg::Lost { id, items: joins(f.list(1, MAX_OFFER_ITEMS, "lost items")?)? },
        39 => Msg::Shared { id, items: f.list(1, MAX_OFFER_ITEMS, "shared items")?.into_iter().map(shared_item).collect::<Result<_, _>>()? },
        40 => Msg::NoRecord { id },
        41 => Msg::Pull(Box::new(Pull {
            id,
            cursor: opt_cursor_of(&mut f)?,
            joins: joins(f.list(0, usize::MAX, "joins")?)?,
            inline_limit: f.uint()?,
            max_reply: max_reply(&mut f)?,
            follow: f.bool()?,
            ephemeral: f.bool()?,
            anchor: opt_cursor_of(&mut f)?,
        })),
        42 => {
            let events = events(f.list(0, usize::MAX, "events")?, n)?;
            if events.iter().any(|(_, e)| cursorless_only(e)) {
                return Err(Error::Malformed("full or refused event outside a Stream with no cursor"));
            }
            Msg::PullReply(Box::new(PullReply { id, events, cursor: opt_cursor_of(&mut f)?, whole: f.bool()?, trimmed: f.bool()?, more: f.bool()?, report: f.bool()?, joins: joins(f.list(0, usize::MAX, "joins")?)? }))
        }
        43 => {
            let st = Stream { events: events(f.list(0, usize::MAX, "events")?, n)?, cursor: opt_cursor_of(&mut f)?, report: f.bool()?, seq: f.uint()? };
            let ok = match st.cursor {
                Some(_) => !st.events.iter().any(|(_, e)| cursorless_only(e)),
                None => st.seq == 0 && !st.report,
            };
            if !ok {
                return Err(Error::Malformed("stream"));
            }
            Msg::Stream(Box::new(st))
        }
        44 => Msg::Applied { cursor: Cursor::new(f.bytes(MAX_CURSOR_BYTES)?)?, stored: f.bool()?, anchor: opt_cursor_of(&mut f)? },
        45 => Msg::Digest { digest: f.fixed()? },
        51 => Msg::HeadMoved { tid: tid(&mut f)? },
        46 => Msg::Members { opens: f.list(0, MAX_MEMBERS, "members")?.into_iter().map(open_digest).collect::<Result<_, _>>()?, more: f.bool()? },
        52 => {
            let tid = tid(&mut f)?;
            let (c, n) = (f.uint()?, f.uint()?);
            let kind = match (c, n) {
                (0, 0) => UnitsKind::Name,
                (1, 0) => UnitsKind::Answer,
                (2, 0) => UnitsKind::List,
                (3, 0) => UnitsKind::Done,
                (4, n) => UnitsKind::Size(n),
                _ => return Err(Error::Malformed("units kind")),
            };
            Msg::Units { tid, kind, units: f.list(0, MAX_MEMBERS, "units")?.into_iter().map(unit_item).collect::<Result<_, _>>()?, more: f.bool()? }
        }
        49 => {
            let tid = tid(&mut f)?;
            let after = f.opt()?.map(|v| dec::fixed(v, "step id").map(StepId)).transpose()?;
            Msg::Head { id, tid, after }
        }
        50 => Msg::HeadReply { id, steps: f.list(0, MAX_HEAD_STEPS, "head steps")?.into_iter().map(|v| step(v, n)).collect::<Result<_, _>>()? },
        _ => return Err(Error::UnknownKind(kind)),
    };
    f.end()?;
    Ok(msg)
}

/// Events only a Stream with no cursor carries (spec/wire.md §11.2 Events).
fn cursorless_only(e: &Event) -> bool {
    matches!(e, Event::Full(_) | Event::Refused(..))
}

/// `Beacons [36, id, generation, Opt(base), f, lo, hi, gcs, more]`: a width a filter of at most
/// `MAX_FILTER_ENTRIES` can have, a range inside `[0, 2^f)`, and a page that decodes inside it
/// (spec/wire.md §11.2 Beacons). The order of pages and the entry counts are the receiver's to
/// check across pages.
fn beacons(id: Id, f: &mut Fields) -> Result<Msg, Error> {
    let generation = f.uint()?;
    let base = f.opt()?.map(|v| dec::uint(v, "beacons base")).transpose()?;
    let width = u8::try_from(f.uint()?).ok().filter(|w| (MIN_FILTER_WIDTH..=MAX_FILTER_WIDTH).contains(w)).ok_or(Error::Malformed("filter width"))?;
    let (lo, hi) = (f.uint()?, f.uint()?);
    if lo >= hi || hi > 1 << width {
        return Err(Error::Malformed("filter page range"));
    }
    let gcs = f.bytes(MAX_MESSAGE)?;
    if crate::filter::count_gcs(&gcs, lo, hi)? > MAX_FILTER_ENTRIES {
        return Err(Error::Cap("filter entries"));
    }
    Ok(Msg::Beacons { id, generation, base, f: width, lo, hi, gcs, more: f.bool()? })
}

/// `[proof*], [copy*], [creation*]`: past `MAX_PROOFS` or `MAX_PROOF_COPIES` refused whole.
fn proofs(f: &mut Fields) -> Result<(Vec<Proof>, Certificates), Error> {
    let proofs = f.list(0, MAX_PROOFS, "proofs")?.into_iter().map(Proof::from_value).collect::<Result<_, _>>()?;
    let (commits, records) = (f.next()?, f.next()?);
    Ok((proofs, Certificates::from_values(&commits, &records, MAX_PROOF_COPIES)?))
}

fn proofs_value(proofs: &[Proof]) -> Value {
    Value::List(proofs.iter().map(Proof::to_value).collect())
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

fn tid(f: &mut Fields) -> Result<Tid, Error> {
    Ok(Tid::from_bytes(f.fixed()?))
}

fn unit_id(f: &mut Fields) -> Result<UnitId, Error> {
    Ok(UnitId(f.fixed()?))
}

/// A Members `[tid, level, digest]`.
fn open_digest(v: Value) -> Result<(Tid, Level, [u8; 32]), Error> {
    let mut g = Fields::exact(v, 3, "open digest")?;
    Ok((tid(&mut g)?, Level::of(g.uint()?)?, g.fixed()?))
}

/// A Units item `[unit, class, flags, [tid*]]`: class 0..2 or 255, flags bit 0 alone, at most
/// `MAX_CHAIN_DEPTH` tids.
fn unit_item(v: Value) -> Result<UnitItem, Error> {
    let mut g = Fields::exact(v, 4, "units item")?;
    let unit = unit_id(&mut g)?;
    let class = match g.uint()? {
        255 => None,
        n => Some(SourceClass::of(n)?),
    };
    let flags = g.uint()?;
    if flags > 1 {
        return Err(Error::Malformed("units flags"));
    }
    let chain = g.list(0, osis_base::format::MAX_CHAIN_DEPTH, "units chain")?.into_iter().map(|v| dec::fixed(v, "tid").map(Tid::from_bytes)).collect::<Result<_, _>>()?;
    Ok(UnitItem { unit, class, wanted: flags & 1 != 0, chain })
}

fn unit_item_value(i: &UnitItem) -> Value {
    let class = i.class.map_or(Value::uint(255), SourceClass::value);
    Value::List(vec![Value::bytes(&i.unit.0), class, Value::uint(u64::from(i.wanted)), Value::List(i.chain.iter().map(|t| Value::bytes(t.as_bytes())).collect())])
}

fn step(v: Value, n: &Items) -> Result<Step, Error> {
    let bytes = dec::bytes(v, MAX_STEP_BYTES, "step")?;
    Ok(Step::from_value(&n.decode(&bytes, MAX_OBJECT_DEPTH)?)?)
}

fn step_value(s: &Step) -> Value {
    Value::Bytes(s.to_bytes())
}

fn offer_item(v: Value) -> Result<OfferItem, Error> {
    let mut f = Fields::range(v, 4, 5, "offer item")?;
    let item = match (f.uint()?, f.remaining()) {
        (0, 3) => OfferItem::Hit { hit: f.fixed()?, sig: f.opt()?.map(|v| dec::fixed(v, "open signature").map(Signature)).transpose()?, level: Level::of(f.uint()?)? },
        (2, 4) => OfferItem::Deposit(DepositItem { unit: unit_id(&mut f)?, blob: f.bytes(MAX_BLOB)?, wrap: f.fixed()?, sig: Signature(f.fixed()?) }),
        _ => return Err(Error::Malformed("offer item")),
    };
    f.end()?;
    Ok(item)
}

fn offer_item_value(i: &OfferItem) -> Value {
    let sig = |s: &Signature| Value::bytes(&s.0);
    Value::List(match i {
        OfferItem::Hit { hit, sig: s, level } => vec![Value::uint(0), Value::bytes(hit), Value::opt(s.as_ref().map(sig)), level.value()],
        OfferItem::Deposit(d) => vec![Value::uint(2), Value::bytes(&d.unit.0), Value::bytes(&d.blob), Value::bytes(&d.wrap), sig(&d.sig)],
    })
}

fn shared_item(v: Value) -> Result<SharedItem, Error> {
    let mut g = Fields::exact(v, 4, "shared item")?;
    let item = SharedItem {
        code: Code(g.uint()?),
        tag: g.opt()?.map(|v| dec::fixed(v, "tag")).transpose()?,
        sig: g.opt()?.map(|v| dec::fixed(v, "open signature").map(Signature)).transpose()?,
        level: Level::of(g.uint()?)?,
    };
    let carries = item.tag.is_some() || item.sig.is_some() || item.level != Level::Sync;
    if (item.code != Code::OK && carries) || (item.sig.is_some() && item.tag.is_none()) {
        return Err(Error::Malformed("shared item"));
    }
    Ok(item)
}

fn shared_item_value(i: &SharedItem) -> Value {
    Value::List(vec![
        Value::uint(i.code.0),
        Value::opt(i.tag.as_ref().map(|t| Value::bytes(t))),
        Value::opt(i.sig.as_ref().map(|s| Value::bytes(&s.0))),
        i.level.value(),
    ])
}

/// An entry of a FetchReply or Wanted: `[blob, wrap, Opt(stamp)]`.
type ItemEntry = (Vec<u8>, Wrap, Option<Stamp>);

/// A FetchReply or Wanted item: `[id, Opt([blob, wrap, Opt(stamp)])]`.
fn item_entry(v: Value, what: &'static str) -> Result<([u8; 32], Option<ItemEntry>), Error> {
    let mut f = Fields::exact(v, 2, what)?;
    let id = f.fixed()?;
    let entry = match f.opt()? {
        None => None,
        Some(v) => {
            let mut e = Fields::exact(v, 3, "item entry")?;
            let r = (e.bytes(MAX_BLOB)?, e.fixed()?, e.opt()?.map(|v| dec::fixed(v, "stamp").map(Signature)).transpose()?);
            e.end()?;
            Some(r)
        }
    };
    f.end()?;
    Ok((id, entry))
}

fn entry_item(id: &[u8; 32], entry: Option<&ItemEntry>) -> Value {
    let e = entry.map(|(blob, wrap, stamp)| Value::List(vec![Value::bytes(blob), Value::bytes(wrap), Value::opt(stamp.as_ref().map(|s| Value::bytes(&s.0)))]));
    Value::List(vec![Value::bytes(id), Value::opt(e)])
}

fn fetched(v: Value) -> Result<Fetched, Error> {
    let (id, entry) = item_entry(v, "fetch item")?;
    Ok(Fetched { blob_id: BlobId(id), entry })
}

fn fetched_value(f: &Fetched) -> Value {
    entry_item(&f.blob_id.0, f.entry.as_ref())
}

fn event(v: Value, n: &Items) -> Result<Event, Error> {
    let mut f = Fields::range(v, 2, 5, "event")?;
    let e = match (f.uint()?, f.remaining()) {
        (0, 4) => Event::Added {
            blob_id: BlobId(f.fixed()?),
            blob: f.opt()?.map(|v| dec::bytes(v, MAX_BLOB, "blob")).transpose()?,
            wrap: f.fixed()?,
            stamp: f.opt()?.map(|v| dec::fixed(v, "stamp").map(Signature)).transpose()?,
        },
        (1, 1) => Event::Deleted(BlobId(f.fixed()?)),
        (2, 1) => Event::Full(f.bool()?),
        (3, 1) => Event::Head(step(f.next()?, n)?),
        (4, 2) => match (BlobId(f.fixed()?), Code(f.uint()?)) {
            (_, Code::OK | Code::STORAGE_CAP) => return Err(Error::Malformed("refused event code")),
            (b, c) => Event::Refused(b, c),
        },
        _ => return Err(Error::Malformed("event")),
    };
    f.end()?;
    Ok(e)
}

fn event_value(e: &Event) -> Value {
    Value::List(match e {
        Event::Added { blob_id, blob, wrap, stamp } => vec![Value::uint(0), Value::bytes(&blob_id.0), Value::opt(blob.as_deref().map(Value::bytes)), Value::bytes(wrap), Value::opt(stamp.as_ref().map(|s| Value::bytes(&s.0)))],
        Event::Deleted(id) => vec![Value::uint(1), Value::bytes(&id.0)],
        Event::Full(full) => vec![Value::uint(2), Value::Bool(*full)],
        Event::Head(step) => vec![Value::uint(3), step_value(step)],
        Event::Refused(id, code) => vec![Value::uint(4), Value::bytes(&id.0), Value::uint(code.0)],
    })
}

/// Bytes `[unit_tid, event]` takes inside a PullReply or Stream, exactly: what a server pages by
/// against `max_reply`. Counted from the heads, so nothing is copied.
pub fn stream_event_len(e: &Event) -> usize {
    let bstr = |n: usize| cbor::head_len(n as u64) + n;
    let uint = |n: u64| cbor::head_len(n);
    let opt = |inner: Option<usize>| 1 + inner.unwrap_or(0);
    let event = match e {
        Event::Added { blob, stamp, .. } => 1 + 1 + bstr(32) + opt(blob.as_ref().map(|b| bstr(b.len()))) + bstr(WRAP_LEN) + opt(stamp.map(|_| bstr(64))),
        Event::Deleted(_) => 1 + 1 + bstr(32),
        Event::Full(_) => 1 + 1 + 1,
        Event::Head(s) => 1 + 1 + bstr(s.to_bytes().len()),
        Event::Refused(_, c) => 1 + 1 + bstr(32) + uint(c.0),
    };
    1 + bstr(32) + event
}

fn events(vs: Vec<Value>, n: &Items) -> Result<Vec<(UnitId, Event)>, Error> {
    vs.into_iter()
        .map(|v| {
            let mut g = Fields::exact(v, 2, "stream event")?;
            let s = unit_id(&mut g)?;
            let e = event(g.next()?, n)?;
            Ok((s, e))
        })
        .collect()
}

fn events_value(es: &[(UnitId, Event)]) -> Value {
    Value::List(es.iter().map(|(s, e)| Value::List(vec![Value::bytes(&s.0), event_value(e)])).collect())
}

fn opt_cursor(c: &Option<Cursor>) -> Value {
    Value::opt(c.as_ref().map(|c| Value::bytes(c.as_bytes())))
}

fn opt_cursor_of(f: &mut Fields) -> Result<Option<Cursor>, Error> {
    f.opt()?.map(|v| dec::bytes(v, MAX_CURSOR_BYTES, "cursor").and_then(Cursor::new)).transpose()
}

/// A Fetch's groups: a unit and its blob IDs, at most `MAX_FETCH_IDS` blob IDs in all, each
/// blob ID once (a FetchReply item names its blob ID alone).
fn fetch_ids(vs: Vec<Value>) -> Result<Vec<(UnitId, Vec<BlobId>)>, Error> {
    let mut left = MAX_FETCH_IDS;
    let mut seen = std::collections::BTreeSet::new();
    vs.into_iter()
        .map(|v| {
            let mut g = Fields::exact(v, 2, "fetch group")?;
            let s = unit_id(&mut g)?;
            let ids: Vec<BlobId> = g.list(1, left, "fetch ids")?.into_iter().map(|v| dec::fixed(v, "blob id").map(BlobId)).collect::<Result<_, _>>()?;
            left -= ids.len();
            if !ids.iter().all(|b| seen.insert(*b)) {
                return Err(Error::Malformed("fetch: a blob ID twice"));
            }
            Ok((s, ids))
        })
        .collect()
}

/// A Want's groups: a unit and its commit IDs, at most `MAX_FETCH_IDS` in all, each commit ID
/// once per unit.
fn want_ids(vs: Vec<Value>) -> Result<Vec<(UnitId, Vec<CommitId>)>, Error> {
    let mut left = MAX_FETCH_IDS;
    vs.into_iter()
        .map(|v| {
            let mut g = Fields::exact(v, 2, "want group")?;
            let s = unit_id(&mut g)?;
            let ids: Vec<CommitId> = g.list(1, left, "want ids")?.into_iter().map(|v| dec::fixed(v, "commit id").map(CommitId)).collect::<Result<_, _>>()?;
            left -= ids.len();
            let mut seen = std::collections::BTreeSet::new();
            if !ids.iter().all(|c| seen.insert(*c)) {
                return Err(Error::Malformed("want: a commit ID twice under one unit"));
            }
            Ok((s, ids))
        })
        .collect()
}

fn joins(vs: Vec<Value>) -> Result<Vec<Join>, Error> {
    vs.into_iter()
        .map(|v| {
            let mut g = Fields::exact(v, 2, "join")?;
            Ok((unit_id(&mut g)?, opt_cursor_of(&mut g)?))
        })
        .collect()
}

fn joins_value(js: &[Join]) -> Value {
    Value::List(js.iter().map(|(s, c)| Value::List(vec![Value::bytes(&s.0), opt_cursor(c)])).collect())
}

#[cfg(test)]
mod tests;
