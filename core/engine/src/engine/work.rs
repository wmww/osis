//! What the running transaction has yet to settle (`Work`).

use super::Batched;
use crate::retention::dating::Dating;
use imbl::{OrdSet, Vector};
use osis_base::{Ak, CommitId, Tid};
use std::collections::BTreeMap;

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
    /// Parts reading otherwise by a change no meta shows (`Core::commits_named`): commit listeners
    /// are told of them.
    pub(crate) named: OrdSet<(Tid, Ak, CommitId)>,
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
    /// The things its own commits made or wrote, each held at its end
    /// (spec/sync-set.md §2 Writing, Minting a thing).
    pub(crate) wrote_on: Vector<Tid>,
    /// The commits on durable signal aspects `edits::settle` refolds besides those the changed
    /// commits name: a keep bound passed with no meta changing (`edits::time_passed`).
    pub(crate) refold: OrdSet<(Tid, Ak, CommitId)>,
    /// The aspects a judgement turned a part of (`apply::rejudged`), told at the end.
    pub(crate) flipped: OrdSet<(Tid, Ak)>,
    /// The things a held memory part fell on, told once it commits (`Core::fell`).
    pub(crate) fell: OrdSet<Tid>,
}

impl Work {
    /// Whether the batch running rebuilds `k` at its end.
    pub(crate) fn rebuild_asked(&self, k: &(Tid, Ak)) -> bool {
        self.batched.as_ref().and_then(|b| b.get(k)).is_some_and(|b| b.rebuild)
    }

    /// Whether anything but a count was noted since `m` (a read counts).
    #[cfg(debug_assertions)]
    pub(super) fn moved_since(&self, m: &Work) -> bool {
        let Work { written, dirty, counted: _, named, dating, gone, batched, own_wait, own_made, wrote_on, refold, flipped, fell } = self;
        dating.moved_since(&m.dating)
            || (written, dirty, named, gone, batched) != (&m.written, &m.dirty, &m.named, &m.gone, &m.batched)
            || (own_wait, own_made, wrote_on, refold, flipped, fell) != (&m.own_wait, &m.own_made, &m.wrote_on, &m.refold, &m.flipped, &m.fell)
    }
}
