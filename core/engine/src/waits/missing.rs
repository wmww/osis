//! The missing set's forgetting (spec/sync-judgement.md §4 Asked by ID; notes/convergence-design.md
//! point 5): a held commit with a part counting as never received is asked for, by sync, from the
//! moment it comes to have one (`Indexes::asks`, placed at the pass place, `Core::place`), until a
//! complete pass of every unit read here carrying a thing it has a part on, begun after that,
//! ends without them (none read: not before one is, `Ask::unread`). Then it is unanswered: sync
//! asks no more, a part still fetched where a source's row shows it (that row, a holder
//! appearing, brings it back), and a content commit holding nothing else is forgotten as never
//! received with its header (`Engine::forgettable`). So what counts missing with no holder costs
//! one pass of asking, and no mark of it outlives the commit.
//!
//! A writer's wait for a setting it knows of and does not hold (spec/history.md §3 Waiting for
//! the setting) is the same wait: it waits while a valid `retention^.0` part of a held header is
//! missing and asked under a read unit (`waiting`; none read: it waits for nothing).
//!
//! Each held commit's ask is a verdict (`judge`, the asks table, stratum 4), acted on at the end
//! of each transaction (`settle`): placed while a part counts missing, anew when a part it did not
//! ask for comes to count missing, ended once the passes it waits for are noted (for good), gone
//! with its last missing part. Rows `mw/` keep each ask across a restart, so a quiet start asks
//! nothing again.

use crate::engine::facts::Fact;
use crate::engine::maps::JMap;
use crate::engine::{Core, Missing, State, Tx};
use crate::engine::rec::rec;
use osis_base::memo::Verdicts;
use crate::error::Result;
use osis_base::{CommitId, Tid};
use std::collections::BTreeSet;

/// Per held commit asked for, its ask.
pub struct Asks(());

impl Fact for Asks {
    const PREFIX: &'static [u8] = b"mw/";
    type Map = JMap<CommitId, Ask>;
    type By = ();
}

/// A held commit's ask for its missing parts (`Indexes::asks`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    /// The pass place it began at: a pass counts only begun above it.
    pub at: u64,
    /// A complete pass of each read unit carrying a thing it has a part on, begun after it, is
    /// noted: asked no more.
    pub ended: bool,
    /// No read unit carries a thing it has a part on, as last judged: nothing asks for it now,
    /// and no setting is waited for by it; it ends only after a pass of a unit coming to carry it.
    pub unread: bool,
    /// The parts missing when it was placed, by part index: one more missing places it anew.
    pub parts: BTreeSet<u32>,
}
rec!(Ask { at, ended, unread, parts });

/// Whether held commit `c` was asked for through a complete pass and is still missing a part.
pub(crate) fn unanswered(core: &Core, c: &CommitId) -> bool {
    core.ix.asks.get(c).is_some_and(|a| a.ended)
}

/// The things `c` has parts on: a unit of any carries its body (a missing part on a thing not
/// read here is asked for under the units its other parts are).
fn things(core: &State, c: &CommitId) -> BTreeSet<Tid> {
    core.ix.commits.get(c).map(|m| m.view.aspects.iter().map(|a| a.tid).collect()).unwrap_or_default()
}

/// The valid `retention^.0` parts on `t` of headers held here whose bodies are not.
fn unreceived(core: &crate::engine::State, t: &Tid) -> BTreeSet<CommitId> {
    let Ok(ak) = osis_base::Ak::new(osis_commit::retention::RETENTION) else { return BTreeSet::new() };
    core.ix.missing.get(&(ak.clone(), *t)).into_iter().flatten().filter(|c| {
        core.ix.commits.get(c).and_then(|m| Some((m, m.aspect(t, &ak)?))).is_some_and(|(m, ai)| m.valid_at(ai) && m.missing_as(ai) == Some(Missing::Plain))
    }).copied().collect()
}

/// Whether some part of `t`'s setting not received is still asked for under a read unit
/// (`awaits_setting`).
pub(crate) fn waiting(core: &crate::engine::State, t: &Tid) -> bool {
    unreceived(core, t).iter().any(|c| core.ix.asks.get(c).is_some_and(|a| !a.ended && !a.unread))
}

/// The place an open ask on a missing part on `t` began at, the newest: a pass of `t`'s units
/// begun after it is wanted (`Engine::pass_wanted`).
pub(crate) fn wanted_since(core: &Core, t: &Tid) -> Option<u64> {
    let aks: Vec<osis_base::Ak> = core.ix.missing_things.get(t).into_iter().flatten().cloned().collect();
    aks.into_iter().flat_map(|ak| core.ix.missing.get(&(ak, *t)).into_iter().flatten().copied().collect::<Vec<_>>()).filter_map(|c| core.ix.asks.get(&c).filter(|a| !a.ended).map(|a| a.at)).max()
}

/// What a held commit's ask is to be (`judge`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// No part missing (or the commit forgotten): no ask.
    None,
    /// Parts missing that no ask names: asked for anew from the place now.
    Place(BTreeSet<u32>),
    /// The ask stands, ended or carried by no read unit as judged now (once ended, for good).
    Stands { ended: bool, unread: bool },
}

/// The table's place in the fixed order (`memo::Verdicts`): the may-write table's setting wait
/// reads the asks (`waiting`).
pub(crate) const STRATUM: u8 = 4;

/// The asks table (`Tables::asks`).
pub(crate) type Table = Verdicts<CommitId, Asked>;

/// A new table, its subjects the held commits and those asked for.
pub(crate) fn table(ix: &crate::engine::Indexes) -> Table {
    Verdicts::new("asks", STRATUM, ix.commits.feed(), ix.commits.removals()).also(ix.asks.feed(), ix.asks.removals())
}

/// Commit `c`'s ask as what is held says (the module doc): placed while a part counts missing,
/// anew when one it does not name comes to; ended once a complete pass of every read unit
/// carrying a thing it has a part on, begun after it, is noted (none read: `Ask::unread`).
fn judge(st: &State, c: &CommitId) -> Asked {
    // scale checks: judged only as what it reads moves
    osis_base::costs::count("asks: judged", 1);
    let parts: BTreeSet<u32> = st.ix.commits.get(c).map(|m| m.missing_parts().filter_map(|p| u32::try_from(p).ok()).collect()).unwrap_or_default();
    match st.ix.asks.get(c) {
        _ if parts.is_empty() => Asked::None,
        Some(a) if parts.is_subset(&a.parts) => {
            if a.ended {
                return Asked::Stands { ended: true, unread: a.unread };
            }
            let mut ids = BTreeSet::new();
            for t in things(st, c) {
                if let crate::sync::ThingSync::Read(v) = st.thing_sync(&t) {
                    ids.extend(v);
                }
            }
            Asked::Stands { ended: !ids.is_empty() && st.passed_after(ids.iter(), a.at), unread: ids.is_empty() }
        }
        _ => Asked::Place(parts),
    }
}

/// Whether the asks held agree with verdict `v` of `c`.
fn agrees(tx: &mut Tx<'_>, c: &CommitId, v: &Asked) -> bool {
    let a = tx.core.ix.asks.get(c);
    match v {
        Asked::None => a.is_none(),
        Asked::Place(_) => false,
        Asked::Stands { ended, unread } => a.is_some_and(|a| a.ended == *ended && a.unread == *unread),
    }
}

/// At a transaction's end: every ask brought into line with its verdict (`judge`), to a
/// fixpoint (an ask placed is judged again from its place).
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<()> {
    let mut guard = osis_base::loop_guard::LoopGuard::new("waits::missing::settle");
    loop {
        let Some(mut t) = tx.core.tables.asks.take() else { return Ok(()) };
        if !t.may_be_due() {
            tx.core.tables.asks = Some(t);
            return Ok(());
        }
        let due = t.due(tx, |tx, c| tx.core.ix.commits.contains_key(c) || tx.core.ix.asks.contains_key(c), |tx, c| judge(tx.core, c), agrees);
        let out: Vec<(CommitId, Asked)> = due.into_iter().filter_map(|c| t.verdict(&c).map(|v| (c, v))).collect();
        tx.core.tables.asks = Some(t);
        if out.is_empty() {
            return Ok(());
        }
        let n = out.len() as u64;
        guard.round(n, || (n + 2, format!("{n} asks")));
        for (c, v) in out {
            match v {
                Asked::None => {
                    tx.core.ix.asks.take(Asks(()), &c);
                },
                Asked::Place(parts) => {
                    let at = tx.core.place;
                    tx.core.ix.asks.put(Asks(()), c, Ask { at, ended: false, unread: false, parts });
                }
                Asked::Stands { ended, unread } => {
                    let Some(a) = tx.core.ix.asks.get(&c).cloned() else { continue };
                    tx.core.ix.asks.put(Asks(()), c, Ask { ended, unread, ..a });
                }
            }
        }
    }
}
