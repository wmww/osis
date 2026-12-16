//! What the running transaction has yet to settle (`Work`).

use super::{Batched, listing::Listed};
use crate::retention::dating::Dating;
use crate::closure::Written;
use imbl::{OrdMap, OrdSet, Vector};
use osis_base::{Ak, CommitId, Role, Tid};
use std::collections::{BTreeMap, BTreeSet};

/// The running transaction's work lists: each noted as it changes something, taken by the step
/// of its end that acts on it (`Engine::run_tx`). Dropped when it commits, put back whole to
/// where a mark found it by a rollback (its lists are persistent, so a mark's copy costs a
/// pointer each). What a load notes is the first transaction's.
#[derive(Clone, Default)]
pub(crate) struct Work {
    /// States written: a rollback drops them from the cache (`Core::wrote`).
    pub(crate) written: Vector<(Tid, Ak)>,
    /// An index or a state changed (`Core::touch`): a rollback drops the caches.
    pub(crate) dirty: bool,
    /// The things whose blobs were counted (`State::reach`): a failure drops their counts, as
    /// they may have read blobs it held (`Core::forget_reach_since`).
    pub(crate) counted: Vector<Tid>,
    /// What commit listeners are told of.
    pub(crate) listed: Listed,
    /// The bodies whose replaced-at may have moved.
    pub(crate) dating: Dating,
    /// Gone lists to write (`retention::persist_gone`).
    pub(crate) gone: OrdSet<(Tid, Ak)>,
    /// While `Some` (a tick round's expiries): the rebuilds asked, one per aspect, run once when
    /// it ends (`apply::run_batched`).
    pub(crate) batched: Option<BTreeMap<(Tid, Ak), Batched>>,
    /// Partway through an input: the node's own writes wait (`own`).
    pub(crate) own_wait: bool,
    /// Own commits made (`write::commit_mutation`).
    pub(crate) own_made: u64,
    /// The things its own commits made or wrote, each held at its end as it says
    /// (spec/sync-set.md §2 Writing, Minting a thing).
    pub(crate) wrote_on: Vector<Written>,
    /// Commits some thing came to name or none names any more, judged again by the keep rule
    /// (`Core::judge_names`).
    pub(crate) names_moved: OrdSet<CommitId>,
    /// Per thing, the epochs whose secret its record came to hold (for reading, or checked), till
    /// the pending commits awaiting them are read (`apply::keys::reread_pending`).
    pub(crate) learned: OrdMap<Tid, BTreeSet<(Role, osis_keys::Epoch)>>,
    /// The commits on durable signal aspects `edits::settle` refolds besides those the changed
    /// commits name: a keep bound passed with no meta changing (`edits::time_passed`).
    pub(crate) refold: OrdSet<(Tid, Ak, CommitId)>,
    /// The things a held memory part fell on, told once it commits (`Core::fell`).
    pub(crate) fell: OrdSet<Tid>,
    /// It writes states no held body gives (`Engine::damage_index`: another build's rules), so
    /// the rebuild check (`apply::check_rebuilt`) skips it.
    #[cfg(debug_assertions)]
    pub(crate) unchecked: bool,
}

impl Work {
    /// Whether anything but a count was noted since `m` (a read counts).
    #[cfg(debug_assertions)]
    pub(super) fn moved_since(&self, m: &Work) -> bool {
        let Work { written, dirty, counted: _, listed, dating, gone, batched, own_wait, own_made, wrote_on, names_moved, learned, refold, fell, unchecked } = self;
        dating.moved_since(&m.dating)
            || (written, dirty, listed, gone, batched) != (&m.written, &m.dirty, &m.listed, &m.gone, &m.batched)
            || (own_wait, own_made, wrote_on, names_moved, learned, refold, fell, unchecked) != (&m.own_wait, &m.own_made, &m.wrote_on, &m.names_moved, &m.learned, &m.refold, &m.fell, &m.unchecked)
    }
}
