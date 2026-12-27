//! Store errors (notes/architecture.md §3). All are Local: the store holds only the node's own
//! data, so nothing here is attributed to a peer.

use crate::backend::BackendError;
use osis_base::{Classified, ErrorClass};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Backend(BackendError),
    /// Root storage failed.
    Root(BackendError),
    /// Stored bytes fail decryption or their layout: damaged storage or a bug.
    Corrupt(&'static str),
    /// A durable write failed: the store is closed until it is opened again.
    Broken,
    /// A commit failed and whether it landed is unknown (a sync failed, or reading the outcome
    /// did): opening the store again shows it. The store is closed.
    Unknown,
    /// No store here (open): nothing, or a making cut short before it held anything.
    NoStore,
    /// A store is here already (create).
    Exists,
    /// The rows of a store are here and its root is not (missing, or no record in it reads).
    RootGone,
    /// A store's root is here and its rows are not.
    RowsGone,
    /// The root and the rows are of two times: one was put back without the other.
    Apart,
    /// Caller misuse: bad config, unknown table, a value that cannot be stored.
    Misuse(&'static str),
}

osis_base::impl_error!(Error {
    Backend(e) => ("{e}"),
    Root(e) => ("root storage: {e}"),
    Corrupt(what) => ("store corrupt: {what}"),
    Broken => ("a store write failed: open the store again"),
    Unknown => ("a commit failed and may have landed: open the store again to read it"),
    NoStore => ("no store"),
    Exists => ("a store is here already"),
    RootGone => ("the store's key is missing or damaged"),
    RowsGone => ("the store's key is here and its data is missing"),
    Apart => ("the store's key and data are from different times"),
    Misuse(what) => ("store misuse: {what}"),
});

impl Classified for Error {
    fn class(&self) -> ErrorClass {
        ErrorClass::Local
    }
}

impl From<BackendError> for Error {
    fn from(e: BackendError) -> Error {
        Error::Backend(e)
    }
}
