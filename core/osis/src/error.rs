//! The one `Error` of the API (notes/api.md Errors).

use osis_base::{ActorId, Role, Tid};
use osis_schema::PathError;

/// What a call can fail with, one case for each thing a program does about it. What is absent reads as `None`, and what another
/// node does wrong is a notification (`core::NOTIFICATION`): neither is an error.
///
/// A write that failed did not apply, but for `OutcomeUnknown`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The thing is not here, or this handle may not know of it. It may come: `Osis::redeem` a link to it, or watch what
    /// refers to it.
    UnknownThing(Tid),
    /// The actor is not known here, so nothing can be given to it yet: watch `Reads::knows`.
    UnknownActor(ActorId),
    /// That takes role `needs` on `thing`, and this handle has less. Right after a role was given it may be that what writing
    /// takes has not come yet: watch `Reads::role`.
    Permission {
        /// The thing. The node root, where a client asked for what the node alone may do.
        thing: Tid,
        /// The least role that would do.
        needs: Role,
    },
    /// The admins of the thing, or of one it depends on, revoked each other, and this node has not been told who is to stand:
    /// until its user chooses (`Reads::forks`, `Osis::choose_side`) nothing of the thing is read or written here.
    Pending(Tid),
    /// The thing would be left with no admin, for good. `RoleOpts::leave_adminless` says that is meant: ask the user.
    LeavesNoAdmin(Tid),
    /// The commit cannot be taken back: what it wrote, or what it replaced, is not in the history its things keep, or all it
    /// wrote was overwritten since.
    NotUndoable,
    /// The value is larger than one read may hold in memory: read it as a `stream`, or in parts by `path`.
    TooLarge,
    /// What was asked makes no sense or can never be: the text says what, for the developer. Asking again will not help.
    Invalid(String),
    /// Another node could not be reached, this one has no network (`Net`), or it cannot listen where it is to. Asking again
    /// later may help. The text says which.
    Network(String),
    /// Whether the write applied is not known: the connection to the node was lost before it answered, or storage failed before
    /// it confirmed. Read first, and repeat the write only if what it wrote is not there.
    OutcomeUnknown,
    /// No node was ever made in this directory: `Osis::create` makes one. One that lost a file is `Storage`, never this.
    NoStore,
    /// Another program has the node open, or another handle in this one. Nothing is wrong with it: `Osis::connect` with
    /// `Login::Store` may use it there.
    InUse,
    /// The disk failed, or the node's files are damaged or incomplete. Nothing was repaired or replaced. The text names the file
    /// and says what helps: show it to the user.
    Storage(String),
    /// This handle is of no use any more: the node was closed, its storage failed in a write, or this client was shut out. Open
    /// the node, or connect to it, again.
    Closed,
}

osis_base::impl_error!(Error {
    UnknownThing(thing) => ("{thing} is not known here"),
    UnknownActor(actor) => ("actor {actor} is not known here: it has to join a link of yours first, or to have a role on something this node reads"),
    Permission { thing, needs } => ("this takes {needs:?} on {thing}"),
    Pending(thing) => ("people revoked each other on {thing}, or on something it depends on: choose a side first"),
    LeavesNoAdmin(thing) => ("this would leave {thing} with no admin"),
    NotUndoable => ("this cannot be undone: it, or what it replaced, is not in history, or it was overwritten since"),
    TooLarge => ("the value is too large to read at once"),
    Invalid(m) => ("invalid: {m}"),
    Network(m) => ("network: {m}"),
    OutcomeUnknown => ("the write may have applied or not: read before repeating it"),
    NoStore => ("no node was made here"),
    InUse => ("in use by another program, or another handle in this one"),
    Storage(m) => ("storage: {m}"),
    Closed => ("closed: open the node, or connect to it, again"),
});

/// A result whose failure is an `Error`.
pub type Result<T> = std::result::Result<T, Error>;

/// What a client is told that asks for the node's own state.
pub(crate) fn main_only(root: Tid) -> Error {
    Error::Permission { thing: root, needs: Role::Admin }
}

pub(crate) fn not_acting(actor: ActorId) -> Error {
    Error::Invalid(format!("this handle may not act as {actor}, or not so far: that takes a role on the thing whose actor it is"))
}

impl From<PathError> for Error {
    fn from(e: PathError) -> Error {
        Error::Invalid(format!("at {}: {}", e.path, e.kind))
    }
}

/// So that `?` takes the parse of any text form of the crate.
macro_rules! parses {
    ($($t:ty),+) => {$(
        impl From<$t> for Error {
            fn from(e: $t) -> Error {
                Error::Invalid(e.to_string())
            }
        }
    )+};
}
parses!(osis_base::AkError, osis_base::TidParseError, osis_base::ActorIdParseError);

#[doc(hidden)]
impl From<osis_engine::Error> for Error {
    fn from(e: osis_engine::Error) -> Error {
        use osis_engine::Error as N;
        match e {
            N::Permission { tid, needs } => Error::Permission { thing: tid, needs },
            N::UnknownThing(tid) => Error::UnknownThing(tid),
            N::LeavesNoAdmin(tid) => Error::LeavesNoAdmin(tid),
            N::UnknownActor(actor) => Error::UnknownActor(actor),
            N::NotActing(actor) => not_acting(actor),
            N::Pending(tid) => Error::Pending(tid),
            N::Path(p) => p.into(),
            N::PastBound { .. } => Error::TooLarge,
            N::NotKept(_) => Error::NotUndoable,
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
