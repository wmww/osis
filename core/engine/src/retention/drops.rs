//! The drop table (notes/engine-verdicts.md, stratum 4): one verdict per part dropped or judged
//! invalid, saying what drops it now (spec/history.md §1: a drop stands while any of its reasons
//! does). Its inputs are what the verdict read through the judging view (`Judge`), the time
//! through the memo clock among them, so whatever moves one judges the part again and nothing is
//! listed by hand: a cover falling, turning invalid or losing what it carried, a setting heard
//! late, a validity flip, a purge's fall, a destruction's fall, an epoch coming to wait. The act
//! brings the part's hold into line: dropped for the verdict's reason, or missing and fetched
//! again (as at a node that never received it) where nothing drops it.

use super::{DropFor, Dropped, State, destroy, is_gone, signal_bound};
use crate::engine::judge::Judge;
use crate::engine::maps::JSet;
use crate::engine::{Hold, Indexes, Meta, Missing, Step, Tx};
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

/// A new table, its subjects the keys of `Subjects::parts`.
pub(crate) fn table(subjects: &crate::engine::maps::JSet<Part>) -> Table {
    Verdicts::new("drops", STRATUM, subjects.feed(), subjects.removals())
}

/// Whether part `ai` of `m` is a subject of the table (`Subjects::parts`): dropped, or judged
/// invalid (held or missing, it may come to drop as invalid), or bounded by a time no setting
/// moves (it expires, or its commit carries a purge request whose floor keeps it: a fire to the
/// floor, a value part listed to it, `listing::Ends`), each read from the header alone. A fire
/// with no floor goes as its aspect's history cursor passes it (`leaving`).
pub(crate) fn subject(m: &Meta, ai: usize) -> bool {
    m.is_dropped(ai) || !m.valid_at(ai) || keyed(m, ai) || m.header.ends(ai).is_some() || osis_commit::retention::purge_keep_until(&m.header).is_some()
}

/// Whether part `ai` of `m` writes keys, which goes once each key it writes at is spent (spec/keys.md §9).
fn keyed(m: &Meta, ai: usize) -> bool {
    m.view.aspects.get(ai).is_some_and(|a| crate::keys::only_added(a.ak.as_str()))
}

/// The drop verdict of part `k` (the module doc): a dropped part stays dropped for its reason
/// while that stands, else for the first other reason standing (invalid, then purged, expired or
/// past a keep bound, then its thing's destruction); never as covered anew, which is judged from
/// the body on arrival (spec/history.md §1 Replaced at). A part held or missing drops as invalid
/// where judged so (`drops_invalid`); a part goes for its bounds (`DropFor::Other`) past its
/// expiry, held with its own writes not gone yet or missing (`expiry_due`), or held, a fire past
/// its keep bound where its commit's purge floor keeps it past its place in history (`floor_due`).
pub(crate) fn judge(j: &Judge<'_, '_>, k: &Part) -> Option<DropFor> {
    let st = j.st();
    let (c, ai) = (&k.0, k.1);
    let m = st.ix.commits.get(c)?;
    match m.dropped(ai) {
        Some(d) if stands(st, c, m, ai, d) => Some(d.why),
        Some(_) => [DropFor::Invalid, DropFor::Other, DropFor::Destroyed, DropFor::Spent].into_iter().find(|w| other_stands(st, c, m, ai, *w)),
        None if (m.holds(ai) || m.missing(ai)) && super::drops_invalid(st, c, m, ai) => Some(DropFor::Invalid),
        None if m.holds(ai) && keyed(m, ai) && st.keys_spent(c) => Some(DropFor::Spent),
        None => (m.holds(ai) && floor_due(st, &m.header, ai) || expiry_due(st, c, m, ai)).then_some(DropFor::Other),
    }
}

/// Whether held part `ai` of `h` is a fire past its keep bound (`past_signal_bound`) whose
/// commit carries a purge floor: one with none goes as its history cursor passes it
/// (`leaving`), so only these read the setting here.
fn floor_due(st: &State, h: &Header, ai: usize) -> bool {
    osis_commit::retention::purge_keep_until(h).is_some() && past_signal_bound(st, h, ai)
}

/// Whether part `ai` of `m` (commit `c`) is past its expiry with its own writes not gone
/// (spec/history.md §9: they go everywhere at T, spec/crdt.md §4.7): a held body with writes of
/// its own until they are on its aspect's gone list (`is_gone`), a held snapshot (none of its
/// own) until it drops whole, a missing part (never received) until it drops. Its act
/// (`bounded`) makes each so, so the verdict turns `None` (or stays dropped as expired) after it.
fn expiry_due(st: &State, c: &CommitId, m: &Meta, ai: usize) -> bool {
    m.header.ends(ai).is_some_and(|t| st.time.reached(t)) && (m.missing(ai) || m.holds(ai) && (super::writes_of(&m.header, c, ai).is_empty() || !is_gone(st, c, ai)))
}

/// Whether dropped part `ai` of `m` (commit `c`, dropped as `d`) stays dropped for its own reason,
/// from what is held now (notes/convergence-design.md point 5):
/// - As covered, while a held valid snapshot on its chain of covers carries it (`Chains`;
///   spec/validity.md §2.6), and while a cover may drop it by what keeps it (`bounds::cover_due`,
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
    if ai >= m.header.aspects.len() {
        return true;
    }
    match d.why {
        DropFor::Cover => super::bounds::cover_due(st, c, m, ai, super::bounds::cover_keep(st, c, m, ai, d.dated)) && st.ix.drops.chained.contains(&(*c, ai)),
        DropFor::Invalid => !m.valid_at(ai) || past_signal_bound(st, &m.header, ai),
        // a spent key needed again is not looked for (spec/keys.md §9)
        DropFor::Spent => true,
        why => other_stands(st, c, m, ai, why),
    }
}

/// Whether reason `why` drops part `ai` of `m` (commit `c`) now, whatever it was dropped for:
/// invalid (`drops_invalid`); purged, expired or a signal past its keep bound (`DropFor::Other`,
/// spec/history.md §7, §8, §9: while a held request drops it, its own writes on the gone list,
/// for good once expired), or a memory part superseded (`superseded`); its thing destroyed,
/// where the destruction drops it (`destroy::destruction_drops`, spec/history.md §11). Never as
/// covered.
fn other_stands(st: &State, c: &CommitId, m: &Meta, ai: usize, why: DropFor) -> bool {
    let Some(a) = m.header.aspects.get(ai) else { return false };
    match why {
        DropFor::Invalid => super::drops_invalid(st, c, m, ai),
        DropFor::Other => m.header.ends(ai).is_some_and(|t| st.time.reached(t)) || past_signal_bound(st, &m.header, ai) || is_gone(st, c, ai) || m.view.memory && superseded(m, ai),
        DropFor::Destroyed => st.destroyed(&a.tid) && destroy::destruction_drops(destroy::Destruction::of(st, &a.tid).as_ref(), a.ak.as_str(), &m.header),
        DropFor::Cover | DropFor::Spent => false,
    }
}

/// Whether part `ai` of `m` is dropped as superseded (`memory::drop_superseded_of`). Such a drop
/// stands until a held part on its aspect falls here (`memory::fell` clears it): what a fallen
/// superseder dropped is fetched again, and what a standing one still supersedes is dropped
/// again on arrival.
pub(crate) fn superseded(m: &Meta, ai: usize) -> bool {
    m.dropped(ai).is_some_and(|d| d.why == DropFor::Other && d.superseded)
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
    // a subject set aside agrees until the next open (`act_steps`)
    let keys = t.due(tx, |tx, k| tx.core.ix.drops.parts.contains(k), |tx, k| judge(&Judge::of(tx), k), |tx, k, v| tx.core.drops_aside.contains(k) || agrees(&tx.core.st, k, v));
    let memory_only = tx.txn.is_memory();
    let out = keys.into_iter().filter(|k| !memory_only || tx.core.ix.commits.get(&k.0).is_some_and(|m| m.view.memory)).filter_map(|k| t.verdict(&k).map(|v| (k, v))).collect();
    tx.core.tables.drops = Some(t);
    out
}

crate::engine::group::indexes! {
/// What the drop tables judge and say.
pub struct Subjects {
    /// The parts dropped or judged invalid (`subject`): the drop table's
    /// subjects. Derived from `commits` (`follow`), never persisted.
    parts: JSet<Part>,
    /// Of `parts`, the parts a held valid snapshot on whose chain of covers carries them (the
    /// chains table's output, `Chains`). Never persisted: judged again at an
    /// open.
    chained: JSet<Part> = apart,
}
}

impl Subjects {
    /// The parts dropped or judged invalid.
    pub(crate) fn parts(&self) -> &JSet<Part> {
        &self.parts
    }
}

/// Notes which of the `parts` parts of commit `id` are the drop table's subjects, from its meta
/// now (none once it is not held).
pub(crate) fn follow(ix: &mut Indexes, id: &CommitId, parts: usize) {
    for k in (0..parts).map(|ai| (*id, ai)) {
        if ix.commits.get(id).is_some_and(|m| subject(m, k.1)) {
            ix.drops.parts.insert(k);
        } else {
            ix.drops.parts.remove(&k);
            ix.drops.chained.remove(&k);
            ix.listing_told.forget(&k);
        }
    }
}

/// The chains table (`Tables::chains`): per subject, whether a held valid snapshot on its chain
/// of covers carries it (spec/validity.md §2.6: one carries as the covers it dropped under do),
/// each link judged from its direct covers alone: one that carries (`super::carries`), or a
/// dropped one carried in turn (its flag, `Subjects::chained`), through forgotten coverers'
/// kept covers. A new cover dropping the last one moves that link, and the links below it only
/// where its flag turned: k covers of one key cost O(k), never a walk of the chain per drop.
pub(crate) type Chains = Verdicts<Part, bool>;

/// A new chains table, its subjects the drop table's (`Subjects::parts`).
pub(crate) fn chains(subjects: &crate::engine::maps::JSet<Part>) -> Chains {
    Verdicts::new("chains", STRATUM, subjects.feed(), subjects.removals())
}

/// Whether a held valid snapshot carries part `k` along its chain of covers (`Chains`).
fn chained(st: &State, k: &Part) -> bool {
    carried(st, k, true)
}

/// Whether a held valid snapshot carries part `k` along its chain of covers: a held coverer's
/// chain flag (`Subjects::chained`) read where `flags`, else its covers walked too. A forgotten
/// coverer carries as the covers it kept do (`retention::handed`).
fn carried(st: &State, k: &Part, flags: bool) -> bool {
    let Some(a) = st.ix.commits.get(&k.0).and_then(|m| m.header.aspects.get(k.1)) else { return false };
    let (tid, ak) = (&a.tid, &a.ak);
    let mut seen = BTreeSet::new();
    let mut todo = super::covers_named(st, &k.0, tid, ak);
    while let Some(y) = todo.pop() {
        if !seen.insert(y) {
            continue;
        }
        if flags {
            // scale checks: links read per judgement
            osis_base::costs::count("drops: chain links read", 1);
        }
        if super::carries(st, &y, tid, ak) {
            return true;
        }
        match st.ix.commits.get(&y) {
            Some(m) if flags => {
                if m.aspect(tid, ak).is_some_and(|yai| st.ix.drops.chained.contains(&(y, yai))) {
                    return true;
                }
            }
            _ => todo.extend(super::covers_named(st, &y, tid, ak)),
        }
    }
    false
}

/// The first drop subject whose chain flag (`Subjects::chained`) differs from a walk of its whole
/// chain of covers afresh, reading no flag (`check_index`). The links are acyclic: a drop's covers
/// were held as it dropped, so each one dropped since dropped later, and a flag holds only where
/// a carrier is reached.
pub(crate) fn chained_wrong(st: &State) -> Option<Part> {
    st.ix.drops.parts.iter().find(|k| st.ix.drops.chained.contains(*k) != carried(st, k, false)).copied()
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
        let due = t.due(tx, |tx, k| tx.core.ix.drops.parts.contains(k), |tx, k| chained(Judge::of(tx).st(), k), |tx, k, v| tx.core.ix.drops.chained.contains(k) == *v);
        let mut out: Vec<(Part, bool)> = due.into_iter().filter_map(|k| t.verdict(&k).map(|v| (k, v))).collect();
        tx.core.tables.chains = Some(t);
        if out.iter().any(|(_, on)| *on) {
            out.retain(|(_, on)| *on);
        }
        if out.is_empty() {
            return;
        }
        let n = tx.core.ix.drops.parts.len() as u64;
        guard.round(out.len(), || (2 * n + 2, format!("{n} subjects")));
        for (k, on) in out {
            match on {
                true => drop(tx.core.ix.drops.chained.insert(k)),
                false => drop(tx.core.ix.drops.chained.remove(&k)),
            }
        }
    }
}

/// Brings every part whose drop verdict moved into line (`due`), validity judged again between
/// rounds (an act reopening a part marks its commit stale), until none differs; partway through
/// an input while addenda wait, none dropping as invalid.
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<()> {
    let mut guard = osis_base::loop_guard::LoopGuard::new("retention::drops::settle (validity flips moving drops)");
    loop {
        if tx.core.stale() {
            crate::apply::rejudged(tx, false)?;
        }
        // the chains each covered drop reads
        settle_chains(tx);
        let mut due = due(tx);
        // partway through an input, while addenda wait (`engine::own`), a body judged invalid
        // stays till its end, where they vouch for what they list first
        let invalid = |v: &Option<DropFor>| *v == Some(DropFor::Invalid);
        if !tx.core.faults.no_addenda && tx.core.addenda_owed.may_be_due() && !tx.core.writes_own(due.iter().any(|(_, v)| invalid(v))) {
            due.retain(|(_, v)| !invalid(v));
        }
        if due.is_empty() {
            return Ok(());
        }
        let n = due.len() as u64;
        guard.round(n, || {
            let held = tx.core.ix.drops.parts.len() as u64;
            (held + 2, format!("{held} parts dropped or invalid"))
        });
        act_steps(tx, due)?;
    }
}

/// `due`'s acts in one step (`Step::Drop`). On a fault (anything but the store: an act works over
/// held data peers wrote) each is tried alone in a step of its own, and one faulting alone is
/// set aside until the next open (`Core::drops_aside`) and told, so no part's fault holds back
/// another's act (an expiry, a purge) or fails the transaction.
fn act_steps(tx: &mut Tx<'_>, due: Vec<(Part, Option<DropFor>)>) -> Result<()> {
    let one = due.len() == 1;
    match tx.step(Step::Drop, |tx| act(tx, due.clone())) {
        Err(e) if e.is_fault() => {
            let mut faults = Vec::new();
            match one {
                true => faults.extend(due.into_iter().map(|d| (d, e.clone()))),
                false => {
                    for d in due {
                        match tx.step(Step::Drop, |tx| act(tx, vec![d])) {
                            Err(e) if e.is_fault() => faults.push((d, e)),
                            r => r?,
                        }
                    }
                }
            }
            for (((c, ai), _), e) in faults {
                let things = tx.core.ix.commits.get(&c).and_then(|m| m.header.aspects.get(ai)).map(|a| vec![a.tid]).unwrap_or_default();
                crate::apply::tell_fault(tx.core, Some(c), things, &e);
                tx.core.drops_aside.insert((c, ai));
            }
            Ok(())
        }
        r => r,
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
    // the aspects an expiry changed (told as one event)
    let mut expired: BTreeSet<(Tid, Ak)> = BTreeSet::new();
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
                    Ok(())
                }
                (Some(_), Some(why)) => super::drop_again(tx, c, *ai, *why),
                (None, Some(DropFor::Invalid)) if held => super::drop_part_for(tx, c, *ai, DropFor::Invalid),
                (None, Some(DropFor::Spent)) if held => super::drop_part_for(tx, c, *ai, DropFor::Spent),
                (None, Some(DropFor::Invalid)) if missing => super::drop_missing_invalid(tx, c, *ai),
                (None, Some(DropFor::Other)) if held || missing => bounded(tx, c, *ai, &mut expired),
                _ => Ok(()),
            })?;
        }
        Ok(())
    })?;
    if !expired.is_empty() {
        tx.core.events.queue(crate::events::Event::Changed { cause: crate::events::Cause::Expiry, changed: expired.into_iter().collect() });
    }
    for (tid, ak) in rebuilt {
        crate::apply::rebuild(tx, &tid, &ak)?;
    }
    Ok(())
}

/// Part `ai` of `c` goes for its bounds (`judge`'s held or missing branch): past its expiry its
/// own writes go (`super::expire`), one still missing then dropped (never fetched); then a held
/// fire past its keep bound drops, its versions read again (`edits::time_passed`). The aspects
/// the expiry changed go to `changed`.
fn bounded(tx: &mut Tx<'_>, c: &CommitId, ai: usize, changed: &mut BTreeSet<(Tid, Ak)>) -> Result<()> {
    #[cfg(test)]
    if tx.core.faults.end_fault == Some(crate::engine::faults::EndFault::Commit(*c)) {
        return Err(crate::Error::Corrupt("a drop act's fault (tests)"));
    }
    let Some(m) = tx.core.ix.commits.get(c) else { return Ok(()) };
    if expiry_due(&tx.core.st, c, m, ai) {
        super::expire(tx, c, ai, changed)?;
        if tx.core.ix.commits.get(c).is_some_and(|m| m.missing(ai)) {
            super::drop_part(tx, c, ai)?;
        }
    }
    let Some(m) = tx.core.ix.commits.get(c) else { return Ok(()) };
    if m.holds(ai) && floor_due(&tx.core.st, &m.header, ai) {
        super::drop_part(tx, c, ai)?;
        crate::engine::edits::time_passed(tx, c, ai);
    }
    super::memory::forget_if_spent(tx, c)
}
