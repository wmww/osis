//! Around what waits (spec/commits.md §4): the one door to the pending set (`set_pending`), what
//! awaits what (from the pend table, `pend`), and loose records.

use super::Reason;
use super::pend::{self, Await};
use crate::engine::{Core, Tx};
use osis_base::{BlobId, CommitId, CreationRecord, Tid};
use std::collections::BTreeSet;

/// Asked for by every change of `pending`, `pend_since`, `pend_gives` and its two maps (`maps::Sole`).
pub struct Pending(());

/// What of pending commit `id` nothing carries waits from now, for the passes in flight now
/// (`carriers::pend_over`): it came to wait on a thing's entry, which leaves a part of it carried by nothing.
pub(crate) fn grace_from_now(core: &mut Core, id: &CommitId) {
    if core.ix.pending.contains_key(id) {
        let since = core.st.flights.since_arrival(core.place);
        core.ix.pend_since.own(Pending(())).insert(*id, since);
    }
}

/// Role commit `id` comes to pend for what it names, giving `gives` a role: they count for reach.
pub(crate) fn note_gives(core: &mut Core, id: &CommitId, h: &osis_commit::Header, gives: Vec<Tid>) {
    let Some(t) = h.aspects.first().map(|a| a.tid).filter(|_| !gives.is_empty()) else { return };
    forget_gives(core, id);
    for m in &gives {
        core.ix.pend_on.own(Pending(())).insert(t, (*m, *id));
        core.ix.pend_to.own(Pending(())).insert(*m, (t, *id));
    }
    core.ix.pend_gives.own(Pending(())).insert(*id, std::sync::Arc::new((t, gives)));
}

fn forget_gives(core: &mut Core, id: &CommitId) {
    let Some(x) = core.ix.pend_gives.get(id).cloned() else { return };
    for m in &x.1 {
        core.ix.pend_on.own(Pending(())).remove(&x.0, &(*m, *id));
        core.ix.pend_to.own(Pending(())).remove(m, &(x.0, *id));
    }
    core.ix.pend_gives.own(Pending(())).remove(id);
}

/// Commit `id` pends for `r` (`None`: no more). The one door
/// to `Indexes::pending`: what its last examination found follows it (`pend::found`).
pub(crate) fn set_pending(tx: &mut Tx<'_>, id: &CommitId, r: Option<Reason>) {
    let core = &mut *tx.core;
    if !matches!(&r, Some(Reason::Basis(_))) {
        forget_gives(core, id);
    }
    match r {
        Some(r) => {
            if !core.ix.pending.contains_key(id) {
                let since = core.st.flights.since_arrival(core.place);
                core.ix.pend_since.own(Pending(())).insert(*id, since);
            }
            if core.ix.pending.get(id) != Some(&r) {
                core.ix.pending.own(Pending(())).insert(*id, r);
            }
        }
        None => {
            core.ix.pending.own(Pending(())).remove(id);
            core.ix.pend_since.own(Pending(())).remove(id);
        }
    }
    super::pend::found(tx, id);
}


/// Whether something here awaits a part of whose thing waits for what it needs there: its record
/// or its entry into the node closure.
pub(crate) fn awaited(core: &crate::engine::State, t: &Tid) -> bool {
    pend::awaited(core, &Await::Record(*t)) || pend::awaited(core, &Await::Enters(*t))
}

/// Whether something here awaits record `t` (spec/commits.md §4 Records): a stored copy whose
/// verdict names it (`pend::Await`), a held strong to it (`Closure::wants`), or a
/// link or locator being redeemed naming it, or its permissions unit synced: what names a loose record, so it is learned.
pub(crate) fn awaits_record(core: &crate::engine::State, t: &Tid) -> bool {
    pend::awaited(core, &Await::Record(*t)) || core.ix.closure.wants(t) || core.followed.contains(t) || core.syncs_permissions(t)
}

/// Records known here only from record blobs no awaiting commit named yet (spec/commits.md §4
/// Pending storage): each kept only while a store entry of a blob carrying it is (its carrier),
/// learned for good once something here awaits it (`awaits_record`: the loose records table,
/// `Engine::promote_loose`). In memory: a start opens the carriers again (store `Follow`).
/// Stamped: the table's subjects.
#[derive(Clone, Default)]
pub(crate) struct Loose {
    recs: osis_base::memo::Stamped<Tid, (CreationRecord, BTreeSet<BlobId>)>,
    by_blob: osis_base::memo::Stamped<BlobId, Tid>,
}

impl Loose {
    /// `r`, carried by `b`, awaited by nothing here yet.
    pub fn keep(&mut self, b: BlobId, r: CreationRecord) {
        let t = r.tid();
        self.recs.update_fed(t, |x| {
            let mut x = x.unwrap_or_else(|| (r, BTreeSet::new()));
            x.1.insert(b);
            Some(x)
        });
        self.by_blob.insert(b, t);
    }

    pub fn get(&self, t: &Tid) -> Option<&CreationRecord> {
        self.recs.get(t).map(|x| &x.0)
    }

    /// Whether `b` carries one.
    pub fn carries(&self, b: &BlobId) -> bool {
        self.by_blob.contains_key(b)
    }

    /// `t` is learned (or known, or its learning faulted): loose no more.
    pub fn learned(&mut self, t: &Tid) {
        for b in self.recs.remove_fed(t).map(|x| x.1).unwrap_or_default() {
            self.by_blob.remove(&b);
        }
    }

    /// No entry carries `b` any more: its record goes, where no other carries it.
    pub fn forget(&mut self, b: &BlobId) {
        let Some(t) = self.by_blob.remove(b) else { return };
        let Some(mut x) = self.recs.get(&t).cloned() else { return };
        x.1.remove(b);
        match x.1.is_empty() {
            true => drop(self.recs.remove_fed(&t)),
            false => drop(self.recs.replace(t, x)),
        }
    }
}

/// The loose records table (`apply::Kept::loose_records`): per loose record, whether something here
/// awaits it (`awaits_record`); one that is is learned (`Engine::promote_loose`).
pub(crate) type LooseTable = osis_base::memo::Verdicts<Tid, bool>;

/// A new table, its subjects the loose records.
pub(crate) fn loose_table(l: &Loose) -> LooseTable {
    osis_base::memo::Verdicts::new("loose records", 7, l.recs.feed(), l.recs.removals())
}

/// Whether the loose records table may give a record to learn now.
pub(crate) fn loose_may_be_due(core: &Core) -> bool {
    core.applying.loose_records.as_ref().is_some_and(|t| t.may_be_due())
}

/// Records learned since, by whatever path, are loose no more (a carrier left carrying nothing gives
/// something held).
pub(crate) fn arrivals(core: &mut Core) {
    for t in core.ix.held.take_records() {
        core.st.loose.learned(&t);
    }
}
