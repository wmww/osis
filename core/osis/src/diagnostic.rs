//! `Diagnostic`: what osis tells an app about things nobody asked (`Osis::on_diagnostic`), from the
//! engine's kinds. No correctness depends on one; each says what happened and to what.

use osis_base::Tid;
use crate::commit_id::CommitId;
use osis_engine::DiagnosticKind as K;

/// Something an app may want to log, or tell its user. All but `Handled` name what an app could do
/// something about; more kinds may come.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
// each variant's doc says what its fields are
#[allow(missing_docs)]
pub enum Diagnostic {
    /// A background write could not commit (a text session, a kept-alive value), and is still waiting.
    Uncommitted { thing: Tid, detail: String },
    /// A write of this node turned invalid after it was written: it no longer reads, and nothing
    /// sends it again. Write it again if it still matters.
    OwnWriteInvalid { commit: CommitId, things: Vec<Tid>, detail: String },
    /// A stored value did not match the reader's type, and read as absent.
    Mismatch { thing: Tid, detail: String },
    /// A large value could not be read (not fetched yet, or failing verification), and read as absent.
    Unreadable { thing: Tid, detail: String },
    /// This node lost read access to `thing` and dropped its secrets (a copy may stay: `retained_copies`).
    LostAccess { thing: Tid, detail: String },
    /// `thing` holds a strong whose target `target` is neither in its sync unit nor held otherwise:
    /// it reaches no other node by it (interim (notes/dependence-proposal.md Build order): was Not carried).
    NotCarried { thing: Tid, target: Tid, detail: String },
    /// This node cannot open `thing`'s sync (`SyncState::Stranded`) until a holder gives it the keys.
    Stranded { thing: Tid, detail: String },
    /// Ephemeral data was not synced or not applied: a cap was reached.
    EphemeralRefused { things: Vec<Tid>, detail: String },
    /// Something about the local store, such as a file others can read.
    Storage { detail: String },
    /// An app callback panicked.
    Callback { detail: String },
    /// This node's clock and a peer's differ by more than a few seconds: one of them is wrong.
    /// A clock far behind holds back others' writes here; one far ahead has this node's writes
    /// held back elsewhere. Fix the device's clock if it is this one.
    ClockSkew { detail: String },
    /// Other nodes sent more unverified data under a unit than this node keeps: what came past
    /// the bound was dropped. Real data among it arrives again from the nodes that hold it; a
    /// lasting flood means another node misbehaves.
    InputCapped { detail: String },
    /// A connection to another node came up or ended, or a dial failed (which address, why):
    /// for a log, and to tell why nothing syncs.
    Connection { detail: String },
    /// Background sync died: nothing syncs until the node is opened again, and waits fail
    /// `Network`.
    SyncStopped { detail: String },
    /// This node failed to apply data from another node for a fault of its own (a bug in this
    /// build, or damaged storage), not because of the data. A `commit` named waits here and is
    /// tried again when the node opens (an update may apply it). Worth reporting as a bug.
    Fault { things: Vec<Tid>, commit: Option<CommitId>, detail: String },
    /// A commit from a newer format than this build reads: it waits here, and an update may read it.
    Parked { things: Vec<Tid>, commit: Option<CommitId>, peer: Option<Tid>, detail: String },
    /// Data from another node was refused or is waiting for what it depends on, all
    /// without any part for an app: for a log.
    Handled { things: Vec<Tid>, commit: Option<CommitId>, peer: Option<Tid>, detail: String },
}

#[doc(hidden)]
impl From<osis_engine::Diagnostic> for Diagnostic {
    fn from(d: osis_engine::Diagnostic) -> Diagnostic {
        let osis_engine::Diagnostic { kind, tids, commit, peer, detail } = d;
        let first = tids.first().copied();
        match (kind, first, tids.get(1).copied(), commit) {
            (K::Uncommitted, Some(thing), ..) => Diagnostic::Uncommitted { thing, detail },
            (K::OwnWriteInvalid, _, _, Some(c)) => Diagnostic::OwnWriteInvalid { commit: c.into(), things: tids, detail },
            (K::Mismatch, Some(thing), ..) => Diagnostic::Mismatch { thing, detail },
            (K::Unreadable, Some(thing), ..) => Diagnostic::Unreadable { thing, detail },
            (K::Removed, Some(thing), ..) => Diagnostic::LostAccess { thing, detail },
            (K::NotCarried, Some(thing), Some(target), _) => Diagnostic::NotCarried { thing, target, detail },
            (K::Stranded, Some(thing), ..) => Diagnostic::Stranded { thing, detail },
            (K::EphemeralRefused, ..) => Diagnostic::EphemeralRefused { things: tids, detail },
            (K::Storage, ..) => Diagnostic::Storage { detail },
            (K::Callback, ..) => Diagnostic::Callback { detail },
            (K::SyncStopped, ..) => Diagnostic::SyncStopped { detail },
            (K::ClockSkew, ..) => Diagnostic::ClockSkew { detail },
            (K::InputCapped, ..) => Diagnostic::InputCapped { detail },
            (K::Connection, ..) => Diagnostic::Connection { detail },
            (K::Fault, ..) => Diagnostic::Fault { things: tids, commit: commit.map(Into::into), detail },
            (K::Parked, ..) => Diagnostic::Parked { things: tids, commit: commit.map(Into::into), peer, detail },
            _ => Diagnostic::Handled { things: tids, commit: commit.map(Into::into), peer, detail: format!("{kind:?}: {detail}") },
        }
    }
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (what, detail) = match self {
            Diagnostic::Uncommitted { detail, .. } => ("uncommitted", detail),
            Diagnostic::OwnWriteInvalid { detail, .. } => ("own write invalid", detail),
            Diagnostic::Mismatch { detail, .. } => ("mismatch", detail),
            Diagnostic::Unreadable { detail, .. } => ("unreadable", detail),
            Diagnostic::LostAccess { detail, .. } => ("lost access", detail),
            Diagnostic::NotCarried { detail, .. } => ("not carried", detail),
            Diagnostic::Stranded { detail, .. } => ("stranded", detail),
            Diagnostic::EphemeralRefused { detail, .. } => ("ephemeral refused", detail),
            Diagnostic::Storage { detail } => ("storage", detail),
            Diagnostic::Callback { detail } => ("callback", detail),
            Diagnostic::SyncStopped { detail } => ("sync stopped", detail),
            Diagnostic::ClockSkew { detail } => ("clock skew", detail),
            Diagnostic::InputCapped { detail } => ("unverified input capped", detail),
            Diagnostic::Connection { detail } => ("connection", detail),
            Diagnostic::Fault { detail, .. } => ("fault", detail),
            Diagnostic::Parked { detail, .. } => ("from a newer format", detail),
            Diagnostic::Handled { detail, .. } => ("handled", detail),
        };
        write!(f, "{what}: {detail}")
    }
}
