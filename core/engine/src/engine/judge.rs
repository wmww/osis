//! The judging view (notes/verdicts-design.md): what a verdict function may read. A verdict is a
//! function of the node's stamped containers and the memo clock alone, so the reads `memo`
//! records while it runs are all its inputs; its table judges it again when one moves. A verdict
//! takes a `Judge` and reaches nothing else: no raw time (`Tx::now`), no work list, no unstamped
//! field. Each method here is a read of stamped state, the time read through the clock up to the
//! bound the answer turns at.
//!
//! The functions behind some methods still take `Core` or `Tx` (the `State`/`Work` split,
//! notes/snapshot-reads-design.md piece 4, makes that structural): each is listed here once, and
//! `memo::Checks` compares the verdicts that read them with fresh runs.

use super::{Core, Meta, Tx};
use crate::apply::Reason;
use osis_base::{CommitId, CreationRecord, Tid};
use osis_commit::{CommitBlob, Header};

/// A verdict's view of the node (the module doc).
pub(crate) struct Judge<'j, 'a>(&'j mut Tx<'a>);

impl<'j, 'a> Judge<'j, 'a> {
    pub(crate) fn of(tx: &'j mut Tx<'a>) -> Self {
        Judge(tx)
    }

    fn core(&self) -> &Core {
        self.0.core
    }

    /// Whether the judging time is at or past `t` (`memo::Clock::reached`).
    pub(crate) fn reached(&self, t: u64) -> bool {
        self.core().time.reached(t)
    }

    /// Whether a received commit at `ts` is parked for drift (`apply::drifts`).
    pub(crate) fn drifts(&self, ts: osis_base::Ts) -> bool {
        crate::apply::drifts(self.core(), ts)
    }

    /// The reason `id` pends for, if it does.
    pub(crate) fn pending(&self, id: &CommitId) -> Option<Reason> {
        self.core().ix.pending.get(id).cloned()
    }

    /// The stored pending copy of `id` and whether it is parked for a newer format, where this
    /// build decodes it.
    pub(crate) fn stored(&mut self, id: &CommitId) -> Option<(bool, CommitBlob)> {
        let p = self.0.txn.get_pending(id).ok()??;
        let parked = p.kind == osis_store::PendingKind::Parked;
        let b = match parked {
            true => CommitBlob::decode(&p.bytes).ok()?,
            false => CommitBlob::decode_stored(&p.bytes).ok()?,
        };
        Some((parked, b))
    }

    /// Held commit `id`'s record.
    pub(crate) fn commit(&self, id: &CommitId) -> Option<&Meta> {
        self.0.core.ix.commits.get(id)
    }

    /// `t`'s creation record, if held.
    pub(crate) fn created(&self, t: &Tid) -> Option<CreationRecord> {
        self.core().created(t).cloned()
    }

    /// `h` with its lists resolved from held blobs, where they all are (`apply::resolve_held`).
    pub(crate) fn resolve(&mut self, h: &mut Header) -> bool {
        crate::apply::resolve_held(self.0, h)
    }

    /// What part `a` of `h` waits for (`apply::part_wait`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn part_wait(&self, h: &Header, id: &CommitId, a: &osis_commit::AspectEntry, path: Option<(&[Tid], osis_base::format::PathMarks)>, record: &dyn Fn(&Tid) -> Option<CreationRecord>, carried: &dyn Fn(&Tid) -> Option<CreationRecord>) -> Option<Reason> {
        let chain_rec = |t: &Tid, core: &Core| core.created(t).cloned().or_else(|| carried(t));
        crate::apply::part_wait(self.core(), h, id, a, path, record, &chain_rec, true)
    }

    /// The path a held commit states for thing `t` (`validity::stated`).
    pub(crate) fn stated(&self, m: &Meta, t: &Tid) -> Option<(Vec<Tid>, osis_base::format::PathMarks)> {
        crate::apply::validity::stated(&m.header, &m.view, t).map(|(along, direct, _)| (along, direct))
    }

    /// Whether a late copy of dropped or stripped part `ai` of held `id` joins (`retention::takes_late`).
    pub(crate) fn takes_late(&self, id: &CommitId, ai: usize) -> bool {
        crate::retention::takes_late(self.core(), id, ai)
    }

    /// Whether content on `a` is frozen in a kept copy (`retention::forget::frozen`).
    pub(crate) fn frozen(&self, a: &osis_commit::AspectEntry) -> bool {
        !self.core().ix.kept.is_empty() && crate::retention::forget::frozen(self.core(), &a.tid, &a.ak)
    }

    /// Whether a held purge request names part `ai` of `id` (`retention::known_purged`).
    pub(crate) fn purged(&mut self, h: &Header, id: &CommitId, ai: usize) -> bool {
        crate::retention::known_purged(self.0, h, id, ai).unwrap_or(false)
    }

    /// Whether snapshot part `p` of `id` may carry a gone write (`retention::carries_gone`).
    pub(crate) fn carries_gone(&mut self, id: &CommitId, p: &osis_commit::Part, h: &Header) -> bool {
        crate::retention::carries_gone(self.0, id, p, h, p.ai)
    }

    /// Whether grant part `p` of `id`, decoded where its pages are held, has every grant write
    /// resting on a grant not arrived (`apply::grant_unreached`).
    pub(crate) fn grant_unreached(&mut self, h: &Header, id: &CommitId, p: &osis_commit::Part, carried: &dyn Fn(&Tid) -> Option<CreationRecord>) -> bool {
        let Some(a) = h.aspects.get(p.ai).filter(|a| crate::apply::validity::grant_ak(a.ak.as_str())) else { return false };
        let Some(dedup) = self.core().dedup(&a.tid) else { return false };
        let Ok(Some(d)) = crate::retention::verify_waiting(self.0, id, p, h, &dedup) else { return false };
        let chain_rec = |t: &Tid, core: &Core| core.created(t).cloned().or_else(|| carried(t));
        !crate::apply::grant_unreached(self.core(), h, id, &[(p.ai, d)], &chain_rec).is_empty()
    }
}
