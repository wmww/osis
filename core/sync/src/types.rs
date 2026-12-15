//! Every type two modules share (notes/sync.md, Crates): each module builds
//! against these and its own section's types alone. The step's input and outputs are here too:
//! the driver makes them, every module's work ends in them.

use crate::store::Store;
use osis_base::{BlobId, Mono, Tid, Time};
use osis_crypto::{NodeRng, Signature};
use osis_engine::Engine;
use osis_blob::{Address, Class};

pub use osis_engine::sync::{Holding, Unit, UnitName, Wrap};

/// A source's head of a unit as its stream or a Head answer named it (spec/sync-store.md §6
/// Walk): per head sync epoch, its sync key and step keys (spec/wire.md §11.2 `head`).
pub type SrcHead = std::sync::Arc<osis_blob::WireHead>;

/// A source head's bytes, as rows keep it.
pub fn src_head_bytes(h: &osis_blob::WireHead) -> Vec<u8> {
    osis_base::cbor::encode(&osis_blob::wire_head_value(h))
}

/// A source head's ID: BLAKE3 of its bytes (`src_head_bytes`), what a stand records.
pub fn src_head_id(h: &osis_blob::WireHead) -> osis_blob::HeadId {
    osis_blob::HeadId(osis_base::hash::hash(&src_head_bytes(h)))
}

/// A source head read back from its bytes (`src_head_bytes`).
pub fn src_head_of(b: &[u8]) -> Option<SrcHead> {
    let v = osis_base::cbor::decode(b, &osis_base::Limits::new(8, osis_base::format::MAX_MESSAGE)).ok()?;
    osis_blob::wire_head_from(&v).ok().map(std::sync::Arc::new)
}
pub use osis_store::RecordId;

/// `resync_ms` (local policy, spec/sync.md): the wait after a peer refuses before asking again:
/// a whole filter after a refused generation (spec/sync-opens.md §5), a refused Pull sent again.
/// At 0 a peer refusing loops at the speed of the link; at infinity a refusal stops that filter or
/// stream on the connection for good (its opens and joins wait for the next connection).
pub const RESYNC_MS: u64 = 30_000;

/// A connection. A node numbers the connections it dials (`Out::Dial`); its `Links` numbers the
/// ones it accepts, with `ConnId::ACCEPTED` set, so the two never meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConnId(pub u64);

impl ConnId {
    /// The bit set in the numbers of accepted connections.
    pub const ACCEPTED: u64 = 1 << 63;
    /// The bit set in the numbers of the owner's client connections (`Node::connect`).
    pub const CLIENT: u64 = 1 << 62;

    pub fn accepted(self) -> bool {
        self.0 & ConnId::ACCEPTED != 0
    }
}

/// A peer's authenticated transport key (spec/sync-transport.md §1): the dialed node's dialable
/// key, or a dialer's ephemeral one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeKey(pub [u8; 32]);

/// A position in a node log (spec/sync-streams.md §3).
pub type Position = u64;

/// An opaque node-log cursor (spec/sync-streams.md §3).
pub type Cursor = Vec<u8>;

pub use osis_proto::SourceClass;

/// The class a node holding S as `h` declares (spec/sync-opens.md §4 Source).
pub fn class_of(h: Holding) -> SourceClass {
    match h {
        Holding::Read => SourceClass::Reader,
        Holding::Stub => SourceClass::Stub,
        Holding::Unread => SourceClass::Store,
    }
}

/// What a side opened S by (spec/sync-opens.md §4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Credential {
    /// The sync proof of this sync key.
    SyncProof([u8; 32]),
    /// A read proof (its value).
    ReadProof([u8; 32]),
    /// A claim key (its public key).
    ClaimKey([u8; 32]),
}

/// One entry of a store of S (spec/sync-store.md §5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub blob: BlobId,
    pub wrap: Wrap,
    pub stamp: Option<Signature>,
    pub deposited: bool,
    /// Logged by this node of its own.
    pub own: bool,
    /// Stamped, or signed as a deposit, under the role-entry domain (spec/sync-store.md §6 Role
    /// entries).
    pub role: bool,
    pub class: Class,
    pub expires: Option<Time>,
}

/// A node's input: what its transport, timer and owner tell it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    /// A connection is up: one this node dialed (`dialed`, the conn of its `Dial`) or accepted.
    /// `rank`: the route rank (spec/sync-transport.md §1). `listener`: the listening side's static
    /// key (spec/wire.md §11.1): the key dialed, or the key of this node's listener that took it
    /// (its dialable key, or a LAN transport key).
    Up { conn: ConnId, peer: NodeKey, rank: u8, dialed: bool, listener: NodeKey },
    /// Bytes arrived on a connection.
    Bytes { conn: ConnId, bytes: Vec<u8> },
    /// The transport took `bytes` of what this node sent on `conn`, in all so far (written out,
    /// no longer queued at this end): pushes wait on it, and it moves the stall clock
    /// (spec/sync-streams.md §1-§2).
    Taken { conn: ConnId, bytes: u64 },
    /// An up connection ended.
    Closed { conn: ConnId },
    /// A dial failed: the connection never came up (`error`: why, as the transport said).
    Down { conn: ConnId, error: String },
    /// A `Wake` came due (or any time the driver likes): the node reads its clocks.
    Tick,
    /// The node's owner wrote through the engine (or changed `SyncConfig`): what the write moved
    /// reaches sync through the memos it moved.
    Wrote,
    /// Discovery found a node to dial (spec/sync-transport.md §4): a dial candidate.
    Discovered { addr: Address },
}

/// An output, carried out by `apply` alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    Send(ConnId, Vec<u8>),
    Dial(ConnId, Address),
    Close(ConnId),
    /// Tick the node at `at` on its monotonic clock (`None`: never): replaces any earlier wake.
    /// Each step gives one, last.
    Wake(Option<Mono>),
}

/// What a scope of `Node::wait` covers (the osis API's `SyncScope`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    All,
    Thing(Tid),
}

/// Where a wait stands (spec/sync-status.md §3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Waiting {
    Done,
    Pending,
    /// These units in scope are stranded here (spec/sync-status.md §4 Stranded): it fails, though a
    /// re-seal may still come.
    Stranded(Vec<Unit>),
    /// It can never end, and why.
    Never(&'static str),
}

/// The context every module's step runs in: the engine, the store, the time, the rng, and the
/// outputs other than sessions' bytes.
pub struct Cx<'a> {
    pub engine: &'a mut Engine,
    pub store: &'a mut Store,
    /// The wall clock: for stamps and judging stamped values only.
    pub now: Time,
    /// The monotonic clock: every wait kept in memory.
    pub mono: Mono,
    pub rng: &'a mut dyn NodeRng,
    pub out: &'a mut Vec<Out>,
    pub policy: &'a Policy,
}

/// One step's context for deposits, redeem and stranded: the engine, the store and the time;
/// status at a settle.
pub(crate) struct Here<'a> {
    pub engine: &'a mut Engine,
    pub status: Option<&'a crate::status::Status>,
    pub store: &'a mut Store,
    /// The wall clock (a link's follow time is dated by it: it outlives a restart).
    pub now: Time,
    /// The monotonic clock the back-offs run on.
    pub mono: Mono,
    pub policy: &'a Policy,
}

impl<'a> Here<'a> {
    pub(crate) fn of(cx: &'a mut Cx, status: Option<&'a crate::status::Status>) -> Here<'a> {
        let Cx { engine, store, now, mono, policy, .. } = cx;
        Here { engine, status, store, now: *now, mono: *mono, policy }
    }
}

/// Sync's error: a local fault, the one thing that fails a step and closes the node
/// (`Node::handle`). Invariant (security): nothing a peer sends, nor the order it arrives in,
/// makes one. A peer's malformed or refused message closes at most its connection; an item
/// the engine refuses for what peers wrote, or for what has not arrived yet, is set aside
/// until what it read moves. So no engine error becomes one implicitly: each engine call says
/// which it is (`FromEngine`), and peer bytes never reach a store write unbounded (osis-proto's
/// limits).
#[derive(Clone, Debug)]
pub enum Error {
    /// Local storage failed: the sync store's, or the engine's (`osis_engine::Error::is_store`).
    Store(osis_store::Error),
    /// The engine's own storage failed, or one of its invariants broke on this node's own state.
    Engine(osis_engine::Error),
    /// A broken invariant of sync's own.
    Fault(&'static str),
}

osis_base::impl_error!(Error {
    Store(e) => ("store: {e}"),
    Engine(e) => ("{e}"),
    Fault(m) => ("sync fault: {m}"),
});

impl Error {
    /// Local storage failed (else a broken invariant: a bug).
    pub fn is_store(&self) -> bool {
        match self {
            Error::Store(_) => true,
            Error::Engine(e) => e.is_store(),
            Error::Fault(_) => false,
        }
    }

    /// As a store error, for an interface that takes only those (the ciphertext door): a
    /// store's own, or `Corrupt` with the fault's text where it has one.
    pub fn into_store(self, what: &'static str) -> osis_store::Error {
        match self {
            Error::Store(e) | Error::Engine(osis_engine::Error::Store(e)) => e,
            Error::Engine(osis_engine::Error::Corrupt(m)) | Error::Fault(m) => osis_store::Error::Corrupt(m),
            Error::Engine(_) => osis_store::Error::Corrupt(what),
        }
    }
}

impl From<osis_store::Error> for Error {
    fn from(e: osis_store::Error) -> Error {
        Error::Store(e)
    }
}

/// How sync takes an engine call's outcome: the one way an engine error enters sync, so each
/// call site says whether a peer can cause its refusal.
pub(crate) trait FromEngine<T> {
    /// A call over this node's own state alone (what it wrote, what it judged, its own
    /// records): no peer's data or arrival order makes it refuse, so any error fails the step.
    fn local(self) -> Result<T>;
    /// A call a peer's data or arrival order can make refuse (what a peer wrote or sent, what
    /// has not arrived yet): a store failure fails the step; any other refusal is this item's
    /// alone, `None`, left to the next move of what it read.
    fn isolate(self) -> Result<Option<T>>;
}

impl<T> FromEngine<T> for std::result::Result<T, osis_engine::Error> {
    fn local(self) -> Result<T> {
        self.map_err(Error::Engine)
    }

    fn isolate(self) -> Result<Option<T>> {
        match self {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.is_store() => Err(Error::Engine(e)),
            Err(_) => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::FromEngine;

    // notes/sync-driver.md Failures: a refusal a peer can
    // cause is its item's alone; only a store failure goes up
    #[test]
    fn an_isolated_refusal_is_its_items_unless_the_store_failed() {
        assert_eq!(Ok::<u8, osis_engine::Error>(1).isolate().unwrap(), Some(1));
        assert_eq!(Err::<u8, _>(osis_engine::Error::Misuse("one thing")).isolate().unwrap(), None);
        assert!(Err::<u8, _>(osis_engine::Error::Store(osis_store::Error::Corrupt("disk"))).isolate().is_err());
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// How sync takes a failure where its caller has no `Result` to return it through (a trait's
/// answer, a judge's closure): the step fails all the same. Never a default read as an answer
/// (a failed read is no answer); `tools/policy.py` refuses an engine or store call's error
/// dropped so in osis-sync.
pub(crate) trait OrFail<T> {
    /// The value; an error fails the step: the engine and the sync store close (`Engine::close`,
    /// `Store::fail`), so nothing after it commits and the step ends sending nothing it queued
    /// (`Node::handle`). `None` then only lets the caller finish: nothing acts on what it answers.
    fn or_fail(self, engine: &mut Engine, store: &Store) -> Option<T>;
}

impl<T> OrFail<T> for Result<T> {
    fn or_fail(self, engine: &mut Engine, store: &Store) -> Option<T> {
        match self {
            Ok(v) => Some(v),
            Err(e) => {
                debug_assert!(e.is_store(), "a sync step failed on a fault: {e}");
                engine.close();
                store.fail();
                None
            }
        }
    }
}

/// Sync's per-node configuration (local policy).
#[derive(Clone, Debug)]
pub struct SyncConfig {
    /// This node's dialable key, as its transport listens with it.
    pub key: Option<NodeKey>,
    /// Configured dial candidates (spec/sync-opens.md §1): never a filter, never stored as data.
    pub dial: Vec<Address>,
    /// `max_peers` (spec/sync-opens.md §1): this node dials while fewer connections than this
    /// share something with it or are being dialed (`driver::MAX_PEERS` by default).
    pub max_peers: usize,
    pub policy: Policy,
}

impl Default for SyncConfig {
    fn default() -> SyncConfig {
        SyncConfig { key: None, dial: Vec::new(), max_peers: crate::driver::MAX_PEERS, policy: Policy::default() }
    }
}

/// How long a redeem not joined yet is followed (spec/links.md §2 Redeem, local policy;
/// minor consequence): an hour, long enough for a sharer's sleeping device to wake, short enough
/// not to dial a gone one forever. At 0 a redeem gives up at once; at infinity a sharer that never
/// answers is followed and dialed forever. Past it the user redeems the link again.
pub const FOLLOW_LINK_MS: u64 = 60 * 60 * 1000;

/// Which nodes this node dials, syncs with and proves the things it acts for to (spec/sync-opens.md §1
/// Policy): its account's choice, overridable per node. The one seam such a choice goes through:
/// the dial candidates (`dial`), the session's proofs (`identify`), whether a proven peer is
/// kept (`sync_with`) and how long a link's sharer is followed (`follow_link_ms`). Only the
/// default policy exists, every answer yes and `FOLLOW_LINK_MS`; a configuration adds
/// its options here and answers from them (and from what the engine holds, e.g. the account's
/// contacts, once it takes the engine).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Policy {}

impl Policy {
    /// Whether this node dials `to`, a dial candidate: a node that dials nobody still serves.
    pub fn dial(&self, _to: &Address) -> bool {
        true
    }

    /// Whether this node proves the things it acts for on a connection: as the dialer before anything is
    /// proven (`peer` `None`), as the listener once the dialer's proofs are judged. Else it proves
    /// none there, and keeps no record of the peer (spec/sync-opens.md §3).
    pub fn identify(&self, _peer: Option<&crate::session::Proven>) -> bool {
        true
    }

    /// Whether this node syncs with a peer that proved `peer`: else it closes the connection once
    /// the proofs are judged.
    pub fn sync_with(&self, _peer: &crate::session::Proven) -> bool {
        true
    }

    /// How long, from its start, a redeem not joined yet is followed before this node gives it up
    /// (spec/links.md §2 Redeem): `FOLLOW_LINK_MS`.
    pub fn follow_link_ms(&self) -> u64 {
        FOLLOW_LINK_MS
    }
}
