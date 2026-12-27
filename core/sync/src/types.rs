//! Every type two modules share (notes/sync.md, Crates): each module builds
//! against these and its own section's types alone. The step's input and outputs are here too:
//! the driver makes them, every module's work ends in them.

use crate::store::Store;
use osis_base::{BlobId, Mono, Tid, Time};
use osis_crypto::NodeRng;
use osis_engine::Engine;
use osis_blob::{Address, Class, Stamp};

pub use osis_engine::sync::{Holding, Unit, UnitName, Wrap};

pub use osis_store::RecordId;

/// `resync_ms` (local policy, spec/sync.md): the wait after a peer refuses before asking again:
/// a refused Pull sent again.
/// At 0 a peer refusing loops at the speed of the link; at infinity a refusal stops that stream on the
/// connection for good.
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
        Holding::Open => SourceClass::Open,
        Holding::Kept => SourceClass::Store,
        Holding::Wanted => SourceClass::Wanted,
    }
}

/// What read asks a source for on a connection, outside any message (spec/sync-judgement.md §4
/// Dropped bodies): an entry its stream showed, or a body by its commit ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Entry(BlobId),
    Body(osis_engine::sync::BodyId),
}

/// Whether a unit held as `h` is opened and judged here (a blind store's opens role entries alone, as a wanted
/// thing's does).
pub fn opens(h: Holding) -> bool {
    matches!(h, Holding::Read | Holding::Open)
}

/// One entry of a store of S (spec/sync-store.md §5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub blob: BlobId,
    pub wrap: Wrap,
    /// A writer's, its signature verified when the entry was taken.
    pub stamp: Option<Stamp>,
    /// Logged by this node of its own.
    pub own: bool,
    pub class: Class,
    pub expires: Option<Time>,
}

impl Entry {
    /// What every node holding S opens: its blob's key in the clear (spec/sync-store.md §2 Wraps).
    pub fn role(&self) -> bool {
        self.wrap.is_open()
    }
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

/// A settle loop did not come to rest within its bound: a fault of this build, which fails a debug build at once.
/// A release leaves the loop, and what is still due waits for the next step.
///
/// Invariant: what a peer sends neither hangs a node nor closes it.
pub(crate) fn restless(e: osis_base::loop_guard::Endless) {
    debug_assert!(false, "{e}");
    tracing::error!("{e}");
}

/// `max_peers` by default (spec/sync-opens.md §1, local policy): connections this node dialed that share
/// something with it, or are being dialed, before it dials no more. Resource bound: at 0
/// the node dials nobody (it only serves); at infinity it dials every candidate at once.
pub const MAX_PEERS: usize = 32;

/// Sync's per-node configuration (local policy).
#[derive(Clone, Debug)]
pub struct SyncConfig {
    /// This node's dialable key, as its transport listens with it.
    pub key: Option<NodeKey>,
    /// Configured dial candidates (spec/sync-opens.md §1): never a filter, never stored as data.
    pub dial: Vec<Address>,
    /// `max_peers` (spec/sync-opens.md §1): this node dials while fewer connections than this
    /// that it dialed share something with it or are being dialed (`MAX_PEERS` by default).
    pub max_peers: usize,
    pub policy: Policy,
}

impl Default for SyncConfig {
    fn default() -> SyncConfig {
        SyncConfig { key: None, dial: Vec::new(), max_peers: MAX_PEERS, policy: Policy::default() }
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    /// The entries, things and units one step lets go of, and at least one thing or unit: `LET_GO`.
    pub let_go: u64,
}

impl Default for Policy {
    fn default() -> Policy {
        Policy { let_go: crate::leave::LET_GO }
    }
}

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
