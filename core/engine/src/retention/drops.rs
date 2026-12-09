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

/// The drop table (`Core::drops`): the reason each subject is dropped for now, `None` where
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
/// - As covered, while a held valid snapshot on its chain of covers carries it (`cover_carries`), or two
///   valid held own replaces later than it do (`snapshot::own_covers`; spec/validity.md §2.6,
///   spec/history.md §6), and while past what keeps it by its thing's setting timeline now
///   (`past_keep`): a setting heard late that puts it back makes it missing, fetched back
///   (spec/history.md §4 Fetched back).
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
    let waits = || crate::apply::epoch_waits(st, &m.header, a).is_some();
    match d.why {
        DropFor::Cover => !waits() && past_keep(st, c, m, ai, a, d) && (super::cover_carries(st, c, &a.tid, &a.ak) || snapshot::own_covers(st, c, &a.tid, &a.ak).len() >= 2),
        DropFor::Invalid => !waits() && (!m.valid_at(ai) || past_signal_bound(st, &m.header, ai)),
        why => other_stands(st, c, m, ai, why),
    }
}

/// Whether reason `why` drops part `ai` of `m` (commit `c`) now, whatever it was dropped for:
/// invalid (`drops_invalid`); purged, expired or a signal past its keep bound (`DropFor::Other`,
/// spec/history.md §7, §8, §9: while a held request drops it, its own writes on the gone list,
/// for good once expired), or a memory part superseded (spec/sync-compaction.md §2, for good); its thing destroyed, where the destruction drops it
/// (`destroy::destruction_drops`, spec/history.md §11). Never as covered.
fn other_stands(st: &State, c: &CommitId, m: &Meta, ai: usize, why: DropFor) -> bool {
    let Some(a) = m.header.aspects.get(ai) else { return false };
    match why {
        DropFor::Invalid => super::drops_invalid(st, c, m, ai),
        // a memory part superseded vanished whole, for good (`memory::drop_superseded_of`)
        DropFor::Other => m.header.expires.is_some_and(|t| st.time.reached(t)) || past_signal_bound(st, &m.header, ai) || is_gone(st, c, ai) || m.view.memory && m.dropped(ai).is_some_and(|d| !d.superseded_by.is_empty()),
        DropFor::Destroyed => st.destroyed(&a.tid) && destroy::destruction_drops(destroy::Destruction::of(st, &a.tid).as_ref(), a.ak.as_str(), &m.header),
        DropFor::Cover => false,
    }
}

/// Whether part `ai` of `h` is a signal's past its keep bound (spec/history.md §7 Signals), the
/// time read through the clock up to the bound: past every bound, so no read shows it and no copy
/// of it is taken; only a setting heard later that puts it back in history (one stamped before it
/// left) makes it missing again, fetched back.
pub(crate) fn past_signal_bound(st: &State, h: &Header, ai: usize) -> bool {
    h.aspects.get(ai).filter(|a| a.ak.signal()).and_then(|a| signal_bound(st, h, a)).is_some_and(|t| st.time.reached(t))
}

/// Whether part `a` of `h` (commit `c`, dropped as covered as `d`) is past what keeps it, the
/// time read through the clock: the keep bound its drop was judged by (`bounds::part_keep`),
/// read from the drop's record and the setting timeline now. Dated (`Dropped::dated`), what keeps
/// it as replaced then (`bounds::kept_until`); else what keeps it while live besides
/// (`bounds::live_until_of`). Leaving history is final, so only a setting stamped before it left
/// moves this (spec/history.md §3 In history, §4 Fetched back).
fn past_keep(st: &State, c: &CommitId, m: &Meta, ai: usize, a: &osis_commit::AspectEntry, d: &Dropped) -> bool {
    let h = &m.header;
    let keep = match d.dated {
        Some((r, w)) => super::bounds::kept_until(st, h, c, a, Some(r), w),
        None => super::bounds::kept_until(st, h, c, a, None, h.ts).max(super::bounds::live_until_of(st, m, ai, a)),
    };
    keep < osis_commit::FOREVER && st.time.reached(keep)
}

/// Whether part `k`'s hold agrees with verdict `v`: dropped for it, or not dropped where `None`.
fn agrees(st: &State, k: &Part, v: &Option<DropFor>) -> bool {
    st.ix.commits.get(&k.0).is_none_or(|m| m.dropped(k.1).map(|d| d.why) == *v)
}

/// The parts whose hold differs from their drop verdict, judged again where what it read moved
/// (`memo::Verdicts::due`), with the verdict. A memory transaction acts on memory parts only (it
/// writes no durable row): the rest are given again at the next.
fn due(tx: &mut Tx<'_>) -> Vec<(Part, Option<DropFor>)> {
    let Some(mut t) = tx.core.drops.take() else { return Vec::new() };
    let keys = t.due(tx, |tx, k| tx.core.ix.drops.contains(k), |tx, k| judge(&Judge::of(tx), k), |tx, k, v| agrees(&tx.core.st, k, v));
    let memory_only = tx.txn.is_memory();
    let out = keys.into_iter().filter(|k| !memory_only || tx.core.ix.commits.get(&k.0).is_some_and(|m| m.view.memory)).filter_map(|k| t.verdict(&k).map(|v| (k, v))).collect();
    tx.core.drops = Some(t);
    out
}

/// Brings every part whose drop verdict moved into line (`due`), validity judged again between
/// rounds (an act reopening a part marks its commit stale), until none differs.
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<()> {
    let mut guard = osis_base::loop_guard::LoopGuard::new("retention::drops::settle (validity flips moving drops)");
    loop {
        if tx.core.stale() {
            crate::apply::rejudged(tx, false)?;
        }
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
