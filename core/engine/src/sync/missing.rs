//! The missing set's forgetting (spec/sync-judgement.md §4 Asked by ID; notes/convergence-design.md
//! point 5): a held commit with a part counting as never received is asked for, by sync, from the
//! moment it comes to have one (`Indexes::asks`, placed at the pass place, `Core::place`), until a
//! complete pass of every unit read here carrying a thing it has a part on, begun after
//! that, ends without them (none read: at once). Then it is unanswered: sync asks no more, a part
//! still fetched where a source's row shows it (that row, a holder appearing, brings it back), and
//! a content commit holding nothing else is forgotten as never received with its header
//! (`Engine::forgettable`). So what counts missing with no holder costs one pass of asking, and no
//! mark of it outlives the commit.
//!
//! A writer's wait for a setting it knows of and does not hold (spec/history.md §3 Waiting for
//! the setting) is the same wait: it waits while a valid `retention^.0` part of a held header is
//! missing and asked (`waiting`).
//!
//! Placed and dropped at the end of the transaction that moved a commit in `Indexes::missing`
//! (`judge_due`), placed anew when a part of it comes to count missing; whether each has ended is
//! judged after a transaction that placed one and at each complete pass noted
//! (`Engine::rejudge_asks`), once ended for good. Rows `mw/` keep each ask across a restart, so a
//! quiet start asks nothing again.

use crate::engine::{Core, Engine, Missing, Tx};
use crate::error::{Error, Result};
use osis_base::{CommitId, Tid};
use osis_store::Shred;
use std::collections::BTreeSet;

/// `mw/` + commit: an ask's place (u64 BE) and whether it ended (one byte).
const ROWS: &[u8] = b"mw/";

fn key(c: &CommitId) -> Vec<u8> {
    [ROWS, &c.0].concat()
}

fn put(tx: &mut Tx<'_>, c: CommitId, a: Ask) -> Result<()> {
    let v = [&a.at.to_be_bytes()[..], &[u8::from(a.ended)]].concat();
    tx.txn.put_local(&key(&c), &v, Shred::No)?;
    tx.core.ix.asks.insert(c, a);
    Ok(())
}

/// A held commit's ask for its missing parts (`Indexes::asks`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ask {
    /// The pass place it began at: a pass counts only begun above it.
    pub at: u64,
    /// A complete pass of each read unit carrying a thing it has a part on, begun after it, is
    /// noted (none: at once): asked no more.
    pub ended: bool,
}

/// Whether held commit `c` was asked for through a complete pass and is still missing a part.
pub(crate) fn unanswered(core: &Core, c: &CommitId) -> bool {
    core.ix.asks.get(c).is_some_and(|a| a.ended)
}

/// The things `c` has parts on: a unit of any carries its body (a missing part on a thing not
/// read here is asked for under the units its other parts are).
fn things(core: &Core, c: &CommitId) -> BTreeSet<Tid> {
    core.ix.commits.get(c).map(|m| m.view.aspects.iter().map(|a| a.tid).collect()).unwrap_or_default()
}

/// The valid `retention^.0` parts on `t` of headers held here whose bodies are not.
fn unreceived(core: &Core, t: &Tid) -> BTreeSet<CommitId> {
    let Ok(ak) = osis_base::Ak::new(osis_commit::retention::RETENTION) else { return BTreeSet::new() };
    core.ix.missing.get(&(ak.clone(), *t)).into_iter().flatten().filter(|c| {
        core.ix.commits.get(c).and_then(|m| Some((m, m.aspect(t, &ak)?))).is_some_and(|(m, ai)| m.valid_at(ai) && m.missing_as(ai) == Some(Missing::Plain))
    }).copied().collect()
}

/// Whether some part of `t`'s setting not received is still asked for (`awaits_setting`).
pub(crate) fn waiting(core: &Core, t: &Tid) -> bool {
    unreceived(core, t).iter().any(|c| !unanswered(core, c))
}

/// The place an open ask on a missing part on `t` began at, the newest: a pass of `t`'s units
/// begun after it is wanted (`Engine::pass_wanted`).
pub(crate) fn wanted_since(core: &Core, t: &Tid) -> Option<u64> {
    let aks: Vec<osis_base::Ak> = core.ix.missing_things.get(t).into_iter().flatten().cloned().collect();
    aks.into_iter().flat_map(|ak| core.ix.missing.get(&(ak, *t)).into_iter().flatten().copied().collect::<Vec<_>>()).filter_map(|c| core.ix.asks.get(&c).filter(|a| !a.ended).map(|a| a.at)).max()
}

/// At a transaction's end: each commit that moved in `Indexes::missing` (`Core::asks_due`) is
/// asked for from the place now while it has a missing part, an ask already placed kept unless a
/// part came to count missing (asked for anew, through a pass of its own); one holding every part
/// (or forgotten) leaves its ask.
pub(crate) fn judge_due(tx: &mut Tx<'_>) -> Result<()> {
    for (c, came) in std::mem::take(&mut tx.core.asks_due) {
        let missing = tx.core.ix.commits.get(&c).is_some_and(|m| m.missing_parts().next().is_some());
        let held = tx.core.ix.asks.contains_key(&c);
        if missing && (came || !held) {
            put(tx, c, Ask { at: tx.core.place, ended: false })?;
            tx.core.asks_new.insert(c);
        } else if !missing && held {
            tx.txn.remove_local(&key(&c), Shred::No)?;
            tx.core.ix.asks.remove(&c);
        }
    }
    Ok(())
}

/// Loads the asks at an open, once the held commits are indexed: indexing them came to count
/// nothing missing, so a stored ask stands (`judge_due`); the pass place goes on from the highest.
pub(crate) fn load(tx: &mut Tx<'_>) -> Result<()> {
    let bad = || Error::Corrupt("ask");
    let rows = tx.scan_rows(ROWS, |k, v| {
        let c = CommitId(k.try_into().map_err(|_| bad())?);
        let (at, ended) = v.split_at_checked(8).ok_or_else(bad)?;
        let at = u64::from_be_bytes(at.try_into().map_err(|_| bad())?);
        Ok((c, Ask { at, ended: ended == [1] }))
    })?;
    tx.core.place = tx.core.place.max(rows.iter().map(|(_, a)| a.at).max().unwrap_or(0));
    for (c, a) in rows {
        if !a.ended {
            tx.core.asks_new.insert(c);
        }
        tx.core.ix.asks.insert(c, a);
    }
    tx.core.asks_due.values_mut().for_each(|came| *came = false);
    Ok(())
}

impl Engine {
    /// Judges whether the asks placed since the last call, or every open one where `all`, have
    /// ended (`Ask::ended`): a complete pass of every read unit carrying a thing the commit has
    /// a part on, begun after it, is noted (none: ended). After a transaction that
    /// placed one, at an open, and at each complete pass noted: O(the asks judged).
    pub(crate) fn rejudge_asks(&mut self, all: bool) -> Result<()> {
        let mut due: BTreeSet<CommitId> = std::mem::take(&mut self.core.asks_new);
        if all {
            due.extend(self.core.ix.asks.iter().filter(|(_, a)| !a.ended).map(|(c, _)| *c));
        }
        let mut ended = Vec::new();
        for c in due {
            let Some(a) = self.core.ix.asks.get(&c).copied().filter(|a| !a.ended) else { continue };
            let mut ids = BTreeSet::new();
            // read anew, following no row: the commit may be on a thing released here
            for t in things(&self.core, &c) {
                if let crate::sync::ThingSync::Read(v) = self.thing_sync_now(&t)? {
                    ids.extend(v);
                }
            }
            if self.passed_after(ids.iter(), a.at) {
                ended.push((c, Ask { ended: true, ..a }));
            }
        }
        if ended.is_empty() {
            return Ok(());
        }
        self.run(|tx| {
            for (c, a) in ended {
                put(tx, c, a)?;
            }
            Ok(())
        })
    }
}
