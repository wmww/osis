//! Redelivery (spec/commits.md §4 Copies; spec/sync-streams.md §4 Fill order): the entries of a
//! commit that a blob of it opened here are opened again, by sync (`Engine::redeliver_feed`),
//! while the node lacks something they may bring:
//! - a part a blob of it opened, or holds in a section shut then and opening now, missing from the held
//!   commit, on a thing held whole now (taken out as outside the node closure, its thing entered since; or
//!   its key came since);
//! - a thing a blob of it opened a part on, held whole now, the commit neither held nor pending
//!   (forgotten to pend again, `apply::atomic::pend_again`; thrown out as bad);
//! - a blob of it opened short of a check (`BlobOf::unchecked`), the commit no longer pending:
//!   it opens again checked, and a kept copy that proved bad is judged again from the copies the
//!   store holds.
//!
//! Each commit with blob rows has its verdict (`judge`, the redelivery table); the act names it
//! for sync where the verdict owes something it was not named for (`Indexes::redeliver_found`),
//! so a reopening that brings nothing names it no more, and an input moving again (a thing
//! leaving and entering) names it again once its name went. While named, what it was named for
//! stays named for: the reopening to come covers it, so a ground the reopening itself takes away
//! and brings back names it no more. A name never goes in a transaction (sync lets it go,
//! `Engine::redelivered`), so the names cover the owed whatever a rollback puts back; a commit
//! owed nothing and no longer named loses what it was named for, and its openings where it is
//! neither held nor pending. Names and what they were named for are memory only: an open names
//! every owed commit once.

use crate::engine::{State, Tx};
use crate::error::Result;
use osis_base::memo::Verdicts;
use osis_base::{BlobId, CommitId, Tid};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Asked for by every change of `Indexes::redeliver_found` (`maps::Sole`).
pub struct Naming(());

/// One thing a commit's entries may bring (`judge`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ground {
    /// A part of the held commit, missing, that a blob opened, its thing held whole.
    Part(usize),
    /// A thing held whole that a blob opened a part on, the commit neither held nor pending.
    Thing(Tid),
    /// A blob opened short of a check, the commit not pending.
    Unchecked(BlobId),
}

/// What a commit's entries may bring: empty when nothing.
pub type Owed = BTreeSet<Ground>;

/// The table's place in the fixed order (`memo::Verdicts`): no table reads its names.
pub(crate) const STRATUM: u8 = 7;

/// The redelivery table (`Tables::redeliver`).
pub(crate) type Table = Verdicts<CommitId, Owed>;

/// A new table, its subjects the commits with blob rows and those named.
pub(crate) fn table(ix: &crate::engine::Indexes) -> Table {
    Verdicts::new("redeliver", STRATUM, ix.blob_parts.by().feed(), ix.blob_parts.by().removals()).also(ix.redeliver_found.feed(), ix.redeliver_found.removals())
}

/// What commit `c`'s entries may bring (the module doc).
pub(crate) fn judge(st: &State, c: &CommitId) -> Owed {
    // scale checks: judged only as what it reads moves
    osis_base::costs::count("redeliver: judged", 1);
    let rows: Vec<(BlobId, Arc<crate::sync::BlobOf>)> = st.ix.blob_parts.by().get(c).into_iter().flatten().filter_map(|b| Some((*b, st.ix.blob_parts.get(b)?.clone()))).collect();
    let pending = st.ix.pending.contains_key(c);
    let whole = |t: &Tid| crate::retention::needed::whole(st, t);
    let mut owed = Owed::new();
    if !pending {
        owed.extend(rows.iter().filter(|(_, r)| r.unchecked).map(|(b, _)| Ground::Unchecked(*b)));
    }
    match st.ix.commits.get(c) {
        Some(m) => {
            let opens = |r: &crate::sync::BlobOf| r.shut.iter().filter(|(ai, k)| m.view.aspects.get(**ai).is_some_and(|a| whole(&a.tid) && st.read_key(&a.tid, k).is_some())).map(|x| *x.0).collect::<Vec<_>>();
            let opened = rows.iter().flat_map(|(_, r)| r.parts.iter().copied().chain(opens(r)));
            for (ai, a) in opened.filter(|ai| m.missing(*ai)).filter_map(|ai| Some((ai, m.view.aspects.get(ai)?))) {
                if whole(&a.tid) {
                    owed.insert(Ground::Part(ai));
                }
            }
        }
        None if !pending => owed.extend(rows.iter().flat_map(|(_, r)| r.things.iter()).filter(|t| whole(t)).map(|t| Ground::Thing(*t))),
        None => {}
    }
    owed
}

/// Whether what `c` was last named for is verdict `v`.
fn agrees(tx: &mut Tx<'_>, c: &CommitId, v: &Owed) -> bool {
    tx.core.ix.redeliver_found.get(c).map_or(v.is_empty(), |f| **f == *v)
}

/// At a transaction's end: each commit whose entries may bring what they were not named for is
/// named (`Core::name_redeliver`); what each is named for follows (the module doc).
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<()> {
    let Some(mut t) = tx.core.tables.redeliver.take() else { return Ok(()) };
    if !t.may_be_due() {
        tx.core.tables.redeliver = Some(t);
        return Ok(());
    }
    let due = t.due(tx, |tx, c| tx.core.ix.blob_parts.by().contains_key(c) || tx.core.ix.redeliver_found.contains_key(c), |tx, c| judge(tx.core, c), agrees);
    let out: Vec<(CommitId, Owed)> = due.into_iter().filter_map(|c| t.verdict(&c).map(|v| (c, v))).collect();
    tx.core.tables.redeliver = Some(t);
    for (c, v) in out {
        let found = tx.core.ix.redeliver_found.get(&c).cloned().unwrap_or_default();
        if !v.is_subset(&found) {
            tx.core.name_redeliver(c);
        }
        // while named, what it was named for stays covered by the reopening to come: a ground
        // gone and back meanwhile (as that reopening itself may move it) names it no more
        let covered: Owed = match tx.core.asked.redeliver.contains_key(&c) {
            true => found.union(&v).cloned().collect(),
            false => v,
        };
        if !covered.is_empty() {
            tx.core.ix.redeliver_found.own(Naming(())).insert(c, Arc::new(covered));
            continue;
        }
        tx.core.ix.redeliver_found.own(Naming(())).remove(&c);
        if !tx.core.ix.commits.contains_key(&c) && !tx.core.ix.pending.contains_key(&c) {
            crate::per_unit::opened::forget(tx, &c);
        }
    }
    Ok(())
}

impl crate::engine::Core {
    /// Commit `c`'s held entries are wanted opened again (`Engine::redeliver_feed`): named anew,
    /// so a follower reading an earlier naming does not let it go (`Engine::redelivered`).
    pub(crate) fn name_redeliver(&mut self, c: CommitId) {
        self.asked.redeliver.update_fed(c, |n| Some(n.map_or(0, |n| n.wrapping_add(1))));
    }
}

impl crate::engine::Engine {
    /// A cursor over the commits newly wanted redelivered: their held entries opened again while
    /// they may bring what the node lacks (`waits::redeliver`). A follower starting reads
    /// `redeliver_wanted` once, then the feed; each commit stays wanted until `redelivered`.
    pub fn redeliver_feed(&self) -> osis_base::memo::Feed<CommitId> {
        self.core.asked.redeliver.feed()
    }

    /// The commits wanted redelivered now, each with its naming (`redelivered` takes it back).
    pub fn redeliver_wanted(&self) -> Vec<(CommitId, u64)> {
        self.core.asked.redeliver.iter().map(|(c, n)| (*c, *n)).collect()
    }

    /// Commit `id`'s naming while it is wanted redelivered.
    pub fn redeliver_naming(&self, id: &CommitId) -> Option<u64> {
        self.core.asked.redeliver.get(id).copied()
    }

    /// The carriers of commit `id`, read at naming `n` (`redeliver_naming`), were opened again: it
    /// is wanted no more, unless named again since (then given to the feed again). What was kept
    /// of it for that (its opened blobs) goes unless it is held, pending or wanted now.
    pub fn redelivered(&mut self, id: &CommitId, n: u64) -> Result<()> {
        match self.core.asked.redeliver.remove(id) {
            Some(m) if m != n => {
                self.core.asked.redeliver.update_fed(*id, |_| Some(m));
                return Ok(());
            }
            _ => {}
        }
        // a transaction's end lets go what it was named for, where it is owed nothing now
        // (`waits::redeliver::settle`)
        let id = *id;
        self.run(|tx| match tx.core.ix.commits.contains_key(&id) || tx.core.ix.pending.contains_key(&id) {
            true => Ok(()),
            false => {
                crate::per_unit::opened::forget(tx, &id);
                Ok(())
            }
        })
    }
}
