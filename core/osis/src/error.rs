//! The one `Error` of the API (notes/api.md Errors).

use crate::commits::NotUndoableReason;
use osis_base::{Role, Tid};
use crate::commit_id::CommitId;
use osis_schema::{Path, PathError};

/// What a call can fail with. What is absent reads as `None`, and what another node does wrong is a
/// notification (`core::NOTIFICATION`): neither is an error.
#[derive(Clone, Debug, PartialEq, Eq)]
// each variant's doc says what its fields are
#[allow(missing_docs)]
pub enum Error {
    /// A write or call names a thing not known here, or not well enough yet to grant it a role
    /// (`Osis::wait_known`).
    UnknownThing { tid: Tid },
    /// The thing acting lacks `needs` on `tid`, or this node cannot write `tid` yet (`role_on`
    /// reads `Read` meanwhile). Checked locally before signing.
    Permission { tid: Tid, needs: Role },
    /// A typed write's value failed validation at `path` (unknown case, mismatch, missing
    /// field), or a typed path read named a path the key's schema does not have. Stored data
    /// never fails a read on typed grounds: it reads as absent (a `mismatch` notification).
    Type { path: Path, reason: String },
    /// The value is above `AppConfig::read_limit`; read it by path or stream.
    TooLarge { limit: usize },
    /// The newest commit in an undo or redo scope cannot be undone (its body was dropped, or a
    /// register it wrote is no longer its winner). Nothing older is undone instead.
    NotUndoable { commit: CommitId, reason: NotUndoableReason },
    /// These things are stranded here: they cannot catch up, and waiting would not help
    /// (`wait_synced`).
    Stranded { things: Vec<Tid> },
    /// The write would leave `tid` with no admin, so that nobody could change its grants again;
    /// the call's `leave_adminless` option says it is meant.
    LeavesNoAdmin { tid: Tid },
    /// A role was to go to `tid`, which is no actor: only an actor holds a role. `actor` is the thing's own, to name
    /// in its place; `None` where it has none or this node may not read it (`Osis::make_actor`, `ReadOnly::actors`).
    NotActor { tid: Tid, actor: Option<Tid> },
    /// This node has no side in a fork that `tid` depends on (its admins revoked each other, and
    /// nothing here says which revoke counts), so it reads and writes nothing of `tid` until a
    /// side is chosen (`Osis::forks`, `Osis::choose_side`). Not the caller's error: offer the
    /// choice to the user.
    Pending { tid: Tid },
    /// What was asked cannot be done as asked: a malformed argument (value, link, keys, path, op,
    /// purge-by), or writes that cannot share a commit. The text says which.
    Invalid(String),
    /// Local storage failed (or a local record is corrupt). A write failing so did not apply.
    /// A failed write closes the node: every call from then on fails `Closed`.
    Storage(String),
    /// Nothing to open: no store was made here, or its making was cut short before it held anything.
    /// `Osis::create` makes one. A store that lost a file is `Storage`, never this.
    NoStore,
    /// The store is open elsewhere: in another process, or in a node of this process not yet
    /// closed (`Osis::close` waits until it is free).
    InUse,
    /// Another node could not be reached, or this one has no network (`Runtime::None`).
    Network(String),
    /// A write may or may not have applied: its reply from another node was lost, or this node's
    /// storage failed to confirm it (the node is then closed: open it again to read). Repeating
    /// it is a new write: read first, repeat only if it is not there.
    OutcomeUnknown,
    /// This kind of handle does not carry this call: a handle with no store asked for what needs
    /// its process to be the node, or a client with a thing of its own for what only the node
    /// may do. Trying again will not help.
    Unsupported(String),
    /// The node at the other end will not take this session: it refused the client secret or the
    /// uid, or the address serves no client port.
    Refused(String),
    /// The node is closed: by `Osis::close`, or because its storage failed (open it again).
    Closed,
}

osis_base::impl_error!(Error {
    UnknownThing { tid } => ("unknown thing {tid}"),
    Permission { tid, needs } => ("needs {needs:?} on {tid} (or what writing it needs has not synced here yet)"),
    Type { path, reason } => ("type error at {path}: {reason}"),
    TooLarge { limit } => ("value larger than the read limit ({limit} bytes)"),
    NotUndoable { commit, reason } => ("cannot revert {commit:?}: {reason:?}"),
    Stranded { things } => ("{} thing(s) stranded: they cannot sync", things.len()),
    LeavesNoAdmin { tid } => ("this would leave {tid} with no admin"),
    NotActor { tid, actor: Some(a) } => ("{tid} is no actor: name {a}, its actor"),
    NotActor { tid, actor: None } => ("{tid} is no actor: only an actor holds a role, and one of its admins can make it one"),
    Pending { tid } => ("{tid} is pending on a fork: choose a side"),
    Invalid(m) => ("invalid: {m}"),
    Storage(m) => ("storage: {m}"),
    NoStore => ("no store here"),
    InUse => ("store in use by another process or another open node"),
    Network(m) => ("network: {m}"),
    OutcomeUnknown => ("outcome unknown: the write may have applied, read before repeating it"),
    Unsupported(m) => ("not available on this handle: {m}"),
    Refused(m) => ("refused by the node: {m}"),
    Closed => ("node closed"),
});

/// A result whose failure is an `Error`.
pub type Result<T> = std::result::Result<T, Error>;

impl From<PathError> for Error {
    fn from(e: PathError) -> Error {
        Error::Type { reason: e.kind.to_string(), path: e.path }
    }
}

#[doc(hidden)]
impl From<osis_engine::Error> for Error {
    fn from(e: osis_engine::Error) -> Error {
        use osis_engine::Error as N;
        match e {
            N::Permission { tid, needs } => Error::Permission { tid, needs },
            N::UnknownThing(tid) => Error::UnknownThing { tid },
            N::LeavesNoAdmin(tid) => Error::LeavesNoAdmin { tid },
            N::NotActor(tid) => Error::NotActor { tid, actor: None },
            N::Pending(tid) => Error::Pending { tid },
            N::Path(p) => p.into(),
            N::PastBound { bound } => Error::TooLarge { limit: bound },
            N::NotKept(commit) => Error::NotUndoable { commit: CommitId(commit), reason: NotUndoableReason::NotKept },
            N::Store(osis_store::Error::Backend(osis_store::BackendError::InUse)) => Error::InUse,
            N::Store(osis_store::Error::NoStore) => Error::NoStore,
            N::Store(osis_store::Error::Broken) => Error::Closed,
            N::Store(osis_store::Error::Unknown) => Error::OutcomeUnknown,
            e if e.is_store() => Error::Storage(e.to_string()),
            N::Corrupt(m) => Error::Storage(m.into()),
            N::Misuse(m) => Error::Invalid(m.into()),
            N::Clash(m) => Error::Invalid(m),
            e => Error::Invalid(e.to_string()),
        }
    }
}
