//! The drop table (notes/verdicts-design.md, stratum 4): one verdict per part dropped or judged
//! invalid, saying what drops it now (spec/history.md §1: a drop stands while any of its reasons
//! does). Its inputs are what the verdict read through the judging view (`Judge`), the time
//! through the memo clock among them, so whatever moves one judges the part again and nothing is
//! listed by hand: a cover falling, turning invalid or losing what it carried, a setting heard
//! late, a validity flip, a purge's fall, a destruction's fall, an epoch coming to wait. The act
//! brings the part's hold into line: dropped for the verdict's reason, or missing and fetched
//! again (as at a node that never received it) where nothing drops it.

use super::{DropFor, Dropped, State, destroy, is_gone, signal_bound, snapshot};
use crate::engine::judge::Judge;
use crate::engine::{Hold, Meta, Missing, Tx};
use crate::error::Result;
use osis_base::memo::Verdicts;
use osis_base::{Ak, CommitId, Tid};
use osis_commit::Header;
use std::collections::BTreeSet;

/// The table's place in the fixed order (`memo::Verdicts`).
pub(crate) const STRATUM: u8 = 4;

/// A part: its commit and index.
pub(crate) type Part = (CommitId, usize);

/// The drop table (`Tables::drops`): the reason each subject is dropped for now, `None` where
/// nothing drops it.
pub(crate) type Table = Verdicts<Part, Option<DropFor>>;

/// A new table, its subjects the keys of `Indexes::drops`.
pub(crate) fn table(subjects: &crate::engine::maps::JSet<Part>) -> Table {
    Verdicts::new("drops", STRATUM, subjects.feed(), subjects.removals())
}

/// Whether part `ai` of `m` is a subject of the table (`Indexes::drops`): dropped, or judged
/// invalid (held or missing, it may come to drop as invalid).
pub(crate) fn subject(m: &Meta, ai: usize) -> bool {
    m.is_dropped(ai) || !m.valid_at(ai)
}

/// The drop verdict of part `k` (the module doc): a dropped part stays dropped for its reason
/// while that stands, else for the first other reason standing (invalid, then purged, expired or
/// past a keep bound, then its thing's destruction); never as covered anew, which is judged from
/// the body on arrival (spec/history.md §1 Replaced at). A part held or missing drops as invalid
/// where judged so (`drops_invalid`).
pub(crate) fn judge(j: &Judge<'_, '_>, k: &Part) -> Option<DropFor> {
    let st = j.st();
    let (c, ai) = (&k.0, k.1);
    let m = st.ix.commits.get(c)?;
    match m.dropped(ai) {
        Some(d) if stands(st, c, m, ai, d) => Some(d.why),
        Some(_) => [DropFor::Invalid, DropFor::Other, DropFor::Destroyed].into_iter().find(|w| other_stands(st, c, m, ai, *w)),
        None => ((m.holds(ai) || m.missing(ai)) && super::drops_invalid(st, c, m, ai)).then_some(DropFor::Invalid),
    }
}

/// Whether dropped part `ai` of `m` (commit `c`, dropped as `d`) stays dropped for its own reason,
/// from what is held now (notes/convergence-design.md point 5):
/// - As covered, while a held valid snapshot on its chain of covers carries it (`Chains`), or two
///   valid held own replaces later than it do (`snapshot::own_covers`; spec/validity.md §2.6,
///   spec/history.md §6), and while a cover may drop it by what keeps it (`bounds::cover_due`,
///   the bound read from the date its drop kept and the setting timeline now: a setting heard
///   late that puts it back makes it missing, fetched back, spec/history.md §4 Fetched back) and
///   its write epoch does not wait.
/// - As invalid, while it is invalid, or a signal past its keep bound (spec/history.md §10).
/// - Either, never while its write epoch waits: a waiting part keeps its body and is judged once
///   its wait ends (spec/history.md §4, spec/commits.md §4 Apply).
/// - Purged, expired or past its bounds, or with its thing's destruction: `other_stands`.
///
/// Inputs: held commits' validity and drops, the gone lists (moved only by purge requests every
/// holder judges alike), the epochs' waits, the destructions, the setting timelines and the clock.
/// Each is a function of the held set, so nodes holding the same keep the same drops.
fn stands(st: &State, c: &CommitId, m: &Meta, ai: usize, d: &Dropped) -> bool {
    let Some(a) = m.header.aspects.get(ai) else { return true };
    match d.why {
        DropFor::Cover => super::bounds::cover_due(st, c, m, ai, super::bounds::cover_keep(st, c, m, ai, a, d.dated)) && (st.ix.chained.contains(&(*c, ai)) || snapshot::own_covers(st, c, &a.tid, &a.ak).len() >= 2),
        DropFor::Invalid => !super::cover_waits(st, m, ai) && (!m.valid_at(ai) || past_signal_bound(st, &m.header, ai)),
        why => other_stands(st, c, m, ai, why),
    }
}

/// Whether reason `why` drops part `ai` of `m` (commit `c`) now, whatever it was dropped for:
/// invalid (`drops_invalid`); purged, expired or a signal past its keep bound (`DropFor::Other`,
/// spec/history.md §7, §8, §9: while a held request drops it, its own writes on the gone list,
/// for good once expired), or a memory part superseded while its superseder stands
/// (`superseded_stands`); its thing destroyed, where the destruction drops it
/// (`destroy::destruction_drops`, spec/history.md §11). Never as covered.
fn other_stands(st: &State, c: &CommitId, m: &Meta, ai: usize, why: DropFor) -> bool {
    let Some(a) = m.header.aspects.get(ai) else { return false };
    match why {
        DropFor::Invalid => super::drops_invalid(st, c, m, ai),
        DropFor::Other => m.header.expires.is_some_and(|t| st.time.reached(t)) || past_signal_bound(st, &m.header, ai) || is_gone(st, c, ai) || m.view.memory && superseded_stands(st, m, ai),
        DropFor::Destroyed => st.destroyed(&a.tid) && destroy::destruction_drops(destroy::Destruction::of(st, &a.tid).as_ref(), a.ak.as_str(), &m.header),
        DropFor::Cover => false,
    }
}

/// Whether memory part `ai` of `m`, dropped as superseded (`memory::drop_superseded_of`), stays
/// so (spec/sync-compaction.md §2 Superseded parts): while a superseder it dropped for holds its
/// body valid, or is dropped as superseded in turn (its own drop judged so: each superseder is
/// stamped later, so the chain ends). Invariant: a node drops a superseded part only while a
/// valid body read over it is held or itself so dropped; once none is (the superseder turned
/// invalid or purged), the part counts as never received and is fetched from any holder. Its
/// commit stays known until its expiry for this (`memory::forget_if_spent`). Inputs: the
/// superseders' holds and validity, each judged alike from the held set at every node.
fn superseded_stands(st: &State, m: &Meta, ai: usize) -> bool {
    let (Some(a), Some(d)) = (m.header.aspects.get(ai), m.dropped(ai)) else { return false };
    d.superseded_by.iter().any(|q| {
        let Some(qm) = st.ix.commits.get(q) else { return false };
        let Some(qai) = qm.aspect(&a.tid, &a.ak) else { return false };
        matches!(qm.hold(qai), Some(Hold::Body { .. })) && qm.valid_at(qai) || superseded(qm, qai)
    })
}

/// Whether part `ai` of `m` is dropped as superseded (`memory::drop_superseded_of`).
pub(crate) fn superseded(m: &Meta, ai: usize) -> bool {
    m.dropped(ai).is_some_and(|d| d.why == DropFor::Other && !d.superseded_by.is_empty())
}

/// The superseders part `ai` of `c`, dropped as superseded, stands by (`superseded_stands`): each
/// one it dropped for whose body is held valid, and those of each dropped as superseded in turn.
/// What carries it at a peer keeping S in a blind store (spec/sync-compaction.md §2).
pub(crate) fn superseders(st: &State, c: &CommitId, ai: usize) -> BTreeSet<CommitId> {
    let Some(m) = st.ix.commits.get(c) else { return BTreeSet::new() };
    let Some(a) = m.header.aspects.get(ai) else { return BTreeSet::new() };
    let mut out = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut todo: Vec<CommitId> = m.dropped(ai).map(|d| d.superseded_by.iter().copied().collect()).unwrap_or_default();
    while let Some(q) = todo.pop() {
        let Some(qm) = st.ix.commits.get(&q).filter(|_| seen.insert(q)) else { continue };
        let Some(qai) = qm.aspect(&a.tid, &a.ak) else { continue };
        if matches!(qm.hold(qai), Some(Hold::Body { .. })) && qm.valid_at(qai) {
            out.insert(q);
        } else if superseded(qm, qai) {
            todo.extend(qm.dropped(qai).into_iter().flat_map(|d| d.superseded_by.iter().copied()));
        }
    }
    out
}

/// Whether part `ai` of `h` is a signal's past its keep bound (spec/history.md §7 Signals), the
/// time read through the clock up to the bound: past every bound, so no read shows it and no copy
/// of it is taken; only a setting heard later that puts it back in history (one stamped before it
/// left) makes it missing again, fetched back.
pub(crate) fn past_signal_bound(st: &State, h: &Header, ai: usize) -> bool {
    h.aspects.get(ai).filter(|a| a.ak.signal()).and_then(|a| signal_bound(st, h, a)).is_some_and(|t| st.time.reached(t))
}

/// Whether part `k`'s hold agrees with verdict `v`: dropped for it, or not dropped where `None`.
fn agrees(st: &State, k: &Part, v: &Option<DropFor>) -> bool {
    st.ix.commits.get(&k.0).is_none_or(|m| m.dropped(k.1).map(|d| d.why) == *v)
}

/// The parts whose hold differs from their drop verdict, judged again where what it read moved
/// (`memo::Verdicts::due`), with the verdict. A memory transaction acts on memory parts only (it
/// writes no durable row): the rest are given again at the next.
fn due(tx: &mut Tx<'_>) -> Vec<(Part, Option<DropFor>)> {
    let Some(mut t) = tx.core.tables.drops.take() else { return Vec::new() };
    let keys = t.due(tx, |tx, k| tx.core.ix.drops.contains(k), |tx, k| judge(&Judge::of(tx), k), |tx, k, v| agrees(&tx.core.st, k, v));
    let memory_only = tx.txn.is_memory();
    let out = keys.into_iter().filter(|k| !memory_only || tx.core.ix.commits.get(&k.0).is_some_and(|m| m.view.memory)).filter_map(|k| t.verdict(&k).map(|v| (k, v))).collect();
    tx.core.tables.drops = Some(t);
    out
}

/// The chains table (`Tables::chains`): per subject, whether a held valid snapshot on its chain
/// of covers carries it (spec/validity.md §2.6: one carries as the covers it dropped under do),
/// each link judged from its direct covers alone: one that carries (`super::carries`), or a
/// dropped one carried in turn (its flag, `Indexes::chained`), through forgotten coverers'
/// kept covers. A new cover dropping the last one moves that link, and the links below it only
/// where its flag turned: k covers of one key cost O(k), never a walk of the chain per drop.
pub(crate) type Chains = Verdicts<Part, bool>;

/// A new chains table, its subjects the drop table's (`Indexes::drops`).
pub(crate) fn chains(subjects: &crate::engine::maps::JSet<Part>) -> Chains {
    Verdicts::new("chains", STRATUM, subjects.feed(), subjects.removals())
}

/// Whether a held valid snapshot carries part `k` along its chain of covers (`Chains`).
fn chained(st: &State, k: &Part) -> bool {
    let Some(a) = st.ix.commits.get(&k.0).and_then(|m| m.header.aspects.get(k.1)) else { return false };
    let (tid, ak) = (&a.tid, &a.ak);
    let mut seen = BTreeSet::new();
    let mut todo = super::covers_named(st, &k.0, tid, ak);
    while let Some(y) = todo.pop() {
        if !seen.insert(y) {
            continue;
        }
        // scale checks: links read per judgement
        osis_base::costs::count("drops: chain links read", 1);
        match st.ix.commits.get(&y) {
            Some(m) => {
                if super::carries(st, &y, tid, ak) || m.aspect(tid, ak).is_some_and(|yai| st.ix.chained.contains(&(y, yai))) {
                    return true;
                }
            }
            // a forgotten coverer carries as the covers it kept do (`retention::handed`)
            None => todo.extend(super::covers_named(st, &y, tid, ak)),
        }
    }
    false
}

/// The first drop subject whose chain flag (`Indexes::chained`) differs from a walk of its whole
/// chain of covers afresh, reading no flag (`check_index`). The links are acyclic: a drop's covers
/// were held as it dropped, so each one dropped since dropped later, and a flag holds only where
/// a carrier is reached.
pub(crate) fn chained_wrong(st: &State) -> Option<Part> {
    let walk = |k: &Part| {
        let Some(a) = st.ix.commits.get(&k.0).and_then(|m| m.header.aspects.get(k.1)) else { return false };
        let (tid, ak) = (&a.tid, &a.ak);
        let mut seen = BTreeSet::new();
        let mut todo = super::covers_named(st, &k.0, tid, ak);
        while let Some(y) = todo.pop() {
            if !seen.insert(y) {
                continue;
            }
            if super::carries(st, &y, tid, ak) {
                return true;
            }
            todo.extend(super::covers_named(st, &y, tid, ak));
        }
        false
    };
    st.ix.drops.iter().find(|k| st.ix.chained.contains(*k) != walk(k)).copied()
}

/// Brings every chain flag into line with its verdict (`Chains`), to a fixpoint (each flag is
/// read by the links below it): flags turning on first, so a link judged while a cover's flag is
/// still to turn on is not cleared and set again with all those below it.
pub(crate) fn settle_chains(tx: &mut Tx<'_>) {
    let mut guard = osis_base::loop_guard::LoopGuard::new("retention::drops::settle_chains");
    loop {
        let Some(mut t) = tx.core.tables.chains.take() else { return };
        if !t.may_be_due() {
            tx.core.tables.chains = Some(t);
            return;
        }
        let due = t.due(tx, |tx, k| tx.core.ix.drops.contains(k), |tx, k| chained(Judge::of(tx).st(), k), |tx, k, v| tx.core.ix.chained.contains(k) == *v);
        let mut out: Vec<(Part, bool)> = due.into_iter().filter_map(|k| t.verdict(&k).map(|v| (k, v))).collect();
        tx.core.tables.chains = Some(t);
        if out.iter().any(|(_, on)| *on) {
            out.retain(|(_, on)| *on);
        }
        if out.is_empty() {
            return;
        }
        let n = tx.core.ix.drops.len() as u64;
        guard.round(out.len(), || (2 * n + 2, format!("{n} subjects")));
        for (k, on) in out {
            match on {
                true => drop(tx.core.ix.chained.insert(k)),
                false => drop(tx.core.ix.chained.remove(&k)),
            }
        }
    }
}

/// Brings every part whose drop verdict moved into line (`due`), validity judged again between
/// rounds (an act reopening a part marks its commit stale), until none differs.
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<()> {
    let mut guard = osis_base::loop_guard::LoopGuard::new("retention::drops::settle (validity flips moving drops)");
    loop {
        if tx.core.stale() {
            crate::apply::rejudged(tx, false)?;
        }
        // the chains each covered drop reads
        settle_chains(tx);
        let due = due(tx);
        if due.is_empty() {
            return Ok(());
        }
        let n = due.len() as u64;
        guard.round(n, || {
            let held = tx.core.ix.drops.len() as u64;
            (held + 2, format!("{held} parts dropped or invalid"))
        });
        act(tx, due)?;
    }
}

/// The acts: each part dropped for its verdict, in place (`drop_again`) or as invalid from held
/// or missing, or reopened, missing and fetched again where nothing drops it (a memory commit
/// stays known while the part is to come, `Missing::ToFetch`). An aspect a part dropped as
/// covered reopened on is read again without what covers' copies gave as its writes; a part
/// dropped otherwise gave nothing, so its reopening changes no state. A `keys.0` part's keysets
/// are noted again.
fn act(tx: &mut Tx<'_>, due: Vec<(Part, Option<DropFor>)>) -> Result<()> {
    // the aspects a part dropped as covered reopened on (the state held its covers' copies as its
    // writes), and the things a `keys.0` part reopened on (its keysets left with it)
    let mut rebuilt: BTreeSet<(Tid, Ak)> = BTreeSet::new();
    let mut keys: BTreeSet<Tid> = BTreeSet::new();
    crate::apply::run_batched(tx, |tx| {
        for ((c, ai), v) in &due {
            let Some(m) = tx.core.ix.commits.get(c) else { continue };
            let Some(a) = m.header.aspects.get(*ai).cloned() else { continue };
            let (now, held, missing, memory) = (m.dropped(*ai).map(|d| d.why), m.holds(*ai), m.missing(*ai), m.view.memory);
            tx.in_class(memory, |tx| match (now, v) {
                (Some(why), None) => {
                    if let Some(mut m) = super::reopen(tx, c, *ai)?.filter(|m| m.view.memory) {
                        m.set_hold(*ai, Hold::Missing(Missing::ToFetch));
                        tx.core.put_meta(*c, m);
                    }
                    if why == DropFor::Cover {
                        rebuilt.insert((a.tid, a.ak.clone()));
                    }
                    if a.ak.as_str() == "keys.0" {
                        keys.insert(a.tid);
                    }
                    Ok(())
                }
                (Some(_), Some(why)) => super::drop_again(tx, c, *ai, *why),
                (None, Some(DropFor::Invalid)) if held => super::drop_part_for(tx, c, *ai, DropFor::Invalid),
                (None, Some(DropFor::Invalid)) if missing => super::drop_missing_invalid(tx, c, *ai),
                _ => Ok(()),
            })?;
        }
        Ok(())
    })?;
    if !keys.is_empty() {
        crate::apply::keys::rebuild_keysets(tx, &keys)?;
    }
    for (tid, ak) in rebuilt {
        crate::apply::rebuild(tx, &tid, &ak)?;
    }
    Ok(())
}
