//! Re-snapshots owed (spec/history.md §8 Purge, spec/keys.md §11,
//! spec/sync-compaction.md §2): a writer of an aspect owes a snapshot from its whole state after a
//! purge dropped something there, where it holds a body below its seal floor, or where a held
//! valid memory snapshot fell, with the bodies the snapshot must cover
//! (`Indexes::resnapshots_owed`). Each owed aspect is a verdict
//! (`judge`, a table of stratum 5): due once this node may write a snapshot of it as the held
//! inputs say (`snapshot::may_snapshot_now`) and, for one owed for a body that arrived late
//! below a floor, once a complete pass of its thing's units began after it arrived (the pass
//! brought whatever snapshots cover it, spec/crypto.md §4 Order). Acted on at the transaction's
//! end (`settle`): written in a step of its own, unless a held valid snapshot covers every body
//! it names, or dropped where this node may not write it.

use crate::engine::facts::Fact;
use crate::engine::judge::Judge;
use crate::engine::maps::JMap;
use crate::engine::rec::rec;
use crate::engine::write::MayWrite;
use crate::engine::Tx;
use crate::error::{Error, Result};
use osis_base::memo::Verdicts;
use osis_base::{Ak, CommitId, Tid};
use std::collections::BTreeSet;
use std::sync::Arc;

/// A re-snapshot owed on an aspect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owed {
    /// The held bodies the snapshot must cover.
    pub held: BTreeSet<CommitId>,
    /// Owed for a body that arrived late below a floor: due once a complete pass of the thing's
    /// units began after this pass place. `None`: due now.
    pub after: Option<u64>,
}

rec!(Owed { held, after });

/// Per aspect, the re-snapshot owed.
pub struct Resnapshots(());

impl Fact for Resnapshots {
    const PREFIX: &'static [u8] = b"ro/";
    type Map = JMap<(Tid, Ak), Arc<Owed>>;
    type By = ();
    const SHRED: bool = true;
}

/// Notes in this transaction that this node, a writer of `(tid, ak)`, owes a re-snapshot, with
/// the bodies it holds that the snapshot must cover (`held`, joined to any owed already): after a
/// purge request dropped something there, the named bodies it had applied (spec/history.md §8
/// Purge); after a grant without history, those below the floor of its new key
/// (spec/keys.md §11). Either way a node that never held those bodies
/// reads as this one once it holds the snapshot. Durable, so a stop keeps the duty; an ephemeral
/// aspect's in memory, as its data (it goes with it at a stop). Nothing on an aspect never compacted, or where this node
/// does not write. `late`: owed for a body that arrived late below a floor, due once a complete
/// pass begun after now ends (one owed already for something else stays due now).
pub(crate) fn owe(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, held: BTreeSet<CommitId>, late: bool) -> Result<()> {
    if !super::snapshot::compacted(ak) || tx.core.role_now(tx.core.tid(), tid) < Some(osis_base::Role::Write) {
        return Ok(());
    }
    let k = (*tid, ak.clone());
    let had = tx.core.ix.resnapshots_owed.get(&k).cloned();
    let after = late.then_some(tx.core.place);
    let after = match &had {
        None => after,
        Some(h) => h.after.zip(after).map(|(a, b)| a.max(b)),
    };
    let mut all = had.as_ref().map(|h| h.held.clone()).unwrap_or_default();
    all.extend(held);
    let now = Owed { held: all, after };
    if had.as_deref() == Some(&now) {
        return Ok(());
    }
    tx.core.ix.resnapshots_owed.put(Resnapshots(()), k, Arc::new(now));
    Ok(())
}

impl crate::engine::State {
    /// The content aspects of `t` whose state this node's key there gives nobody (spec/keys.md §11), each with
    /// the bodies held of a floor below that key's that no held valid snapshot of at least its floor reaches.
    pub(crate) fn states_behind(&self, t: &Tid) -> Vec<(Ak, BTreeSet<CommitId>)> {
        let floor = self.write_floor(t);
        if floor == 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for ((_, ak), cs) in self.aspects_of(t).filter(|((_, ak), _)| osis_schema::core_types::is_content(ak.as_str()) && !ak.signal()) {
            let k = (*t, ak.clone());
            let at = |c: &CommitId| self.ix.commits.get(c).and_then(|m| Some((m, m.aspect(t, ak)?)));
            let snaps: Vec<_> = self.held_snapshots(&k).filter(|s| at(&s.1).is_some_and(|(m, ai)| m.valid_at(ai) && m.holds(ai) && self.part_floor(&s.1, ai, t) >= floor)).collect();
            let covered = |c: &CommitId, m: &crate::engine::Meta, ai: usize| m.header.aspects.get(ai).is_some_and(|a| snaps.iter().any(|s| s.1 == *c || super::snapshot::reaches((&s.2, &s.3), &m.header, c, a)));
            let behind = |c: &CommitId| at(c).is_some_and(|(m, ai)| m.holds(ai) && m.valid_at(ai) && m.header.ends(ai).is_none() && self.part_floor(c, ai, t) < floor && !covered(c, m, ai));
            let held: BTreeSet<CommitId> = cs.iter().map(|x| x.1).filter(behind).collect();
            if !held.is_empty() {
                out.push((ak.clone(), held));
            }
        }
        out
    }
}

/// Owes a snapshot of each aspect of `t`, and of every thing whose key derives from `t`'s, whose state is
/// behind its key (`State::states_behind`).
pub(crate) fn owe_state(tx: &mut Tx<'_>, t: &Tid) -> Result<()> {
    let below: Vec<Tid> = tx.core.ix.held.mint_admin_of(t).copied().filter(|x| tx.core.derives_from(x).is_some()).collect();
    for x in std::iter::once(*t).chain(below) {
        for (ak, held) in tx.core.states_behind(&x) {
            owe(tx, &x, &ak, held, false)?;
        }
    }
    Ok(())
}

/// `(tid, ak)` owes no re-snapshot any more.
pub(crate) fn unowe(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak) {
    tx.core.ix.resnapshots_owed.take(Resnapshots(()), &(*tid, ak.clone()));
}

/// The table's place in the fixed order (`memo::Verdicts`).
pub(crate) const STRATUM: u8 = 5;

/// The re-snapshot table (`Tables::resnapshots`): whether each owed re-snapshot is due.
pub(crate) type Table = Verdicts<(Tid, Ak), bool>;

/// A new table, its subjects the keys of `Indexes::resnapshots_owed`.
pub(crate) fn table(owed: &crate::engine::maps::JMap<(Tid, Ak), Arc<Owed>>) -> Table {
    Verdicts::new("re-snapshots", STRATUM, owed.feed(), owed.removals())
}

/// Whether the re-snapshot owed on `k` is due (the module doc). `skip`: tests let local commits
/// break the writer-side role rules.
fn judge(j: &mut Judge<'_, '_>, k: &(Tid, Ak), skip: bool) -> bool {
    // scale checks: judged only as what it reads moves
    osis_base::costs::count("re-snapshots: judged", 1);
    let st = j.st();
    let Some(o) = st.ix.resnapshots_owed.get(k).cloned() else { return false };
    if o.after.is_some_and(|p| !st.thing_passed_after(&k.0, p)) {
        return false;
    }
    // a read failing judges it waiting: judged again when what it read moves
    super::snapshot::may_snapshot_now(j, &k.0, &k.1, k.1.ephemeral(), skip).is_ok_and(|m| m != MayWrite::Later)
}

/// Writes or drops every owed re-snapshot that is due (`judge`), each write in a step of its
/// own: one that fails is reported, never failing the transaction, and stays owed, tried again at
/// the next transaction's end. Partway through an input, none (`engine::own`).
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<()> {
    let Some(mut t) = tx.core.tables.resnapshots.take() else { return Ok(()) };
    if !t.may_be_due() {
        tx.core.tables.resnapshots = Some(t);
        return Ok(());
    }
    super::bounds::settle_changed(tx)?;
    let skip = tx.core.faults.skip_writer_rules;
    let keys = t.due(tx, |tx, k| tx.core.ix.resnapshots_owed.contains_key(k), |tx, k| judge(&mut Judge::of(tx), k, skip), |_, _, due| !*due);
    tx.core.tables.resnapshots = Some(t);
    // partway through an input each waits for its end, left due (`engine::own`)
    if !tx.core.writes_own(!keys.is_empty()) {
        return Ok(());
    }
    let memory_only = tx.txn.is_memory();
    for (tid, ak) in keys.into_iter().filter(|k| !memory_only || k.1.ephemeral()) {
        if let Some(e) = write_owed(tx, &tid, &ak)? {
            tx.core.events.notify(crate::Note::uncommitted(vec![tid], format!("snapshot: {e}")), tx.core.mono);
        }
    }
    Ok(())
}

/// The re-snapshot owed on `(tid, ak)`, due: where this node may write it (as its write's stamp
/// judges), a snapshot from its whole state, unless it holds a valid snapshot the purge left whole
/// covering every named body it had applied (spec/history.md §8 Purge); then it is owed no more.
/// One this node may write only later, or whose write failed, stays owed (the write's error).
fn write_owed(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak) -> Result<Option<Error>> {
    let Some(owed) = tx.core.ix.resnapshots_owed.get(&(*tid, ak.clone())).cloned() else { return Ok(None) };
    let memory = ak.ephemeral();
    let ts = tx.core.peek_ts();
    let may = super::snapshot::may_snapshot(tx, tid, ak, memory, ts)?;
    if may == MayWrite::Later {
        return Ok(None);
    }
    if may == MayWrite::No {
        unowe(tx, tid, ak);
        return Ok(None);
    }
    // a snapshot the purge stripped goes at sources (`snapshot_first`): only a whole, valid one
    // carries (and with no named body applied here, it alone decides); and one under a key of
    // at least the floor this node writes under (0 where `tid` was never granted without history): what a holder
    // granted without history reads (spec/keys.md §11)
    let floor = tx.core.write_floor(tid);
    let mut snaps = Vec::new();
    for s in tx.core.held_snapshots(&(*tid, ak.clone())).map(|x| x.1).filter(|s| super::bounds::valid_snapshot_held(tx.core, s, tid, ak)).collect::<Vec<_>>() {
        let ai = tx.core.ix.commits.get(&s).and_then(|m| m.aspect(tid, ak));
        let reads = floor == 0 || ai.is_some_and(|ai| tx.core.part_floor(&s, ai, tid) >= floor);
        if reads {
            snaps.push(s);
        }
    }
    'snaps: for s in &snaps {
        for b in owed.held.iter() {
            if super::snapshot::covered(tx, s, b, tid, ak)? != Some(true) {
                continue 'snaps;
            }
        }
        unowe(tx, tid, ak);
        return Ok(None);
    }
    // a holder granted without history holds none of the expiring bodies below its floor: their
    // writes go beside the snapshot, in snapshots ending with them (`write_expiring`)
    Ok(tx
        .step(crate::engine::Step::Resnapshot, |tx| {
            tx.in_class(memory, |tx| {
                super::snapshot::write_snapshot(tx, tid, ak, memory)?;
                if floor > 0 {
                    super::snapshot::write_expiring(tx, tid, ak, &owed.held)?;
                }
                Ok(())
            })?;
            unowe(tx, tid, ak);
            Ok(())
        })
        .err())
}
