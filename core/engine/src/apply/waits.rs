//! Around what waits (spec/commits.md §4): the one door to the pending set (`set_pending`), what
//! awaits what (from the pend table, `pend`), and loose records.

use super::Reason;
use super::pend::{self, Await};
use crate::engine::{Core, Tx};
use osis_base::{BlobId, CommitId, Tid};
use osis_commit::{Record, RecordId};
use std::collections::BTreeSet;

/// Asked for by every change of `pending`, `pend_since` (`maps::Sole`).
pub struct Pending(());

/// What of pending commit `id` nothing carries waits from now, for the passes in flight now
/// (`carriers::pend_over`): it came to wait on a thing's entry, which leaves a part of it carried by nothing.
pub(crate) fn grace_from_now(core: &mut Core, id: &CommitId) {
    if core.ix.pending.contains_key(id) {
        let since = core.st.flights.since_arrival(core.place);
        core.ix.pend_since.own(Pending(())).insert(*id, since);
    }
}

/// Commit `id` pends for `r` (`None`: no more). The one door
/// to `Indexes::pending`: what its last examination found follows it (`pend::found`).
pub(crate) fn set_pending(tx: &mut Tx<'_>, id: &CommitId, r: Option<Reason>) {
    let core = &mut *tx.core;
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

/// Whether something here awaits record `r`, not held (spec/commits.md §4 Records), and what it is judged by is held
/// (`State::judges`). A thing's: a stored copy whose
/// verdict names it (`pend::Await`), a held strong to it (`Closure::wants`), or a
/// link or locator being redeemed naming it.
pub(crate) fn awaits_record(core: &crate::engine::State, r: &Record) -> bool {
    match r {
        Record::Thing(x) => {
            let t = x.tid();
            pend::awaited(core, &Await::Record(t)) || core.ix.closure.wants(&t) || core.followed.contains(&t)
        }
        Record::Actor(a) => core.syncs_keys(&a.id()),
        // (one that cannot be judged is as never received)
        Record::Succession(_) | Record::Told(..) => core.judges(r),
    }
}

/// Creation and actor records known here only from record blobs no awaiting commit named yet (spec/commits.md §4
/// Pending storage), each of a few keys at most, and brought by who has a role on the thing whose unit it came by: kept only while a store entry of a blob carrying it is (its carrier),
/// learned for good once something here awaits it (`awaits_record`: the loose records table,
/// `Engine::promote_loose`). In memory: a start opens the carriers again (store `Follow`).
/// Stamped: the table's subjects.
#[derive(Clone, Default)]
pub(crate) struct Loose {
    recs: osis_base::memo::Stamped<RecordId, (Record, BTreeSet<BlobId>)>,
    by_blob: osis_base::memo::Stamped<BlobId, RecordId>,
}

impl Loose {
    /// `r`, carried by `b`, awaited by nothing here yet.
    pub fn keep(&mut self, b: BlobId, r: Record) {
        let t = r.id();
        self.recs.update_fed(t, |x| {
            let mut x = x.unwrap_or_else(|| (r, BTreeSet::new()));
            x.1.insert(b);
            Some(x)
        });
        self.by_blob.insert(b, t);
    }

    pub fn get(&self, t: &RecordId) -> Option<&Record> {
        self.recs.get(t).map(|x| &x.0)
    }

    /// Whether `b` carries one.
    pub fn carries(&self, b: &BlobId) -> bool {
        self.by_blob.contains_key(b)
    }

    /// `t` is learned (or known, or its learning faulted): loose no more.
    pub fn learned(&mut self, t: &RecordId) {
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

/// The actors of which a succession dated too far ahead was refused, each with the least such date: the clock says when it is to be
/// asked for again (`Engine::promote_loose`). Nothing of the succession is kept.
#[derive(Clone)]
pub(crate) struct Ahead {
    ts: std::collections::BTreeMap<osis_base::ActorId, osis_base::Ts>,
    fx: osis_base::memo::Effects<osis_base::ActorId, bool>,
}

impl Default for Ahead {
    fn default() -> Ahead {
        Ahead { ts: Default::default(), fx: osis_base::memo::Effects::new("actors: successions ahead") }
    }
}

impl Ahead {
    pub fn refused(&mut self, f: osis_base::ActorId, ts: osis_base::Ts) {
        self.ts.entry(f).and_modify(|x| *x = ts.min(*x)).or_insert(ts);
        self.fx.unwant(&f);
        self.fx.want(f);
    }

    /// The actors of which one may be taken now.
    pub fn due(&mut self, st: &crate::engine::State) -> Vec<osis_base::ActorId> {
        let mut out = vec![];
        for f in self.fx.due() {
            let Some(ts) = self.ts.get(&f).copied() else { continue };
            if self.fx.settle(&f, || super::drifts(st, ts)).is_some_and(|x| !x.1) {
                self.ts.remove(&f);
                self.fx.unwant(&f);
                out.push(f);
            }
        }
        out
    }
}

/// The loose records table (`apply::Kept::loose_records`): per loose record, whether something here
/// awaits it (`awaits_record`); one that is is learned (`Engine::promote_loose`).
pub(crate) type LooseTable = osis_base::memo::Verdicts<RecordId, bool>;

/// A new table, its subjects the loose records.
pub(crate) fn loose_table(l: &Loose) -> LooseTable {
    osis_base::memo::Verdicts::new("loose records", 7, l.recs.feed(), l.recs.removals())
}

/// Whether the loose records table may give a record to learn now.
pub(crate) fn loose_may_be_due(core: &Core) -> bool {
    core.applying.loose_records.as_ref().is_some_and(|t| t.may_be_due()) || core.applying.ahead.fx.may_be_due()
}

/// Records learned since, by whatever path, are loose no more (a carrier left carrying nothing gives
/// something held).
pub(crate) fn arrivals(core: &mut Core) {
    for t in core.ix.held.take_records() {
        core.st.loose.learned(&RecordId::Thing(t));
    }
}
