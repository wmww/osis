//! Redelivery (spec/commits.md §4 Copies; spec/sync-streams.md §4 Fill order): the entries of a
//! commit that a blob of it opened here are opened again, by sync (`Engine::redeliver_feed`),
//! while the node lacks something they may bring:
//! - a part a blob of it opened, missing from the held commit, on a thing held whole now (taken
//!   out as outside the node closure, its thing entered since);
//! - a role part a blob of it opened, missing from the held commit, on a thing followed by its
//!   role entries alone (a stub, a blind store: a loss forgot its `secrets.0` parts), again as
//!   each sync secret of that thing arrives;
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
    /// A role part of the held commit, missing, that a blob opened, its thing followed by its
    /// role entries alone, with how many sync secrets of it that open role sections are held.
    Role(usize, usize),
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
    // a role part on a thing followed by its role entries alone (a stub, a blind store): what a
    // loss forgot of them is taken again (spec/keys.md §15 Lost access) though the blob that
    // carried it stays held for its other parts, opened again as each sync secret opening role
    // sections arrives (how many are held is part of the ground)
    let retaken = |t: &Tid, ak: &osis_base::Ak| -> Option<usize> {
        let n = st.ix.secrets.get(t).map_or(0, |e| e.role(osis_base::Role::Sync).opening_newest_first().len());
        (n > 0 && !crate::retention::forget::content(ak) && crate::retention::needed::takes_part(st, t, ak)).then_some(n)
    };
    let mut owed = Owed::new();
    if !pending {
        owed.extend(rows.iter().filter(|(_, r)| r.unchecked).map(|(b, _)| Ground::Unchecked(*b)));
    }
    match st.ix.commits.get(c) {
        Some(m) => {
            let opened = rows.iter().flat_map(|(_, r)| r.parts.iter().copied());
            for (ai, a) in opened.filter(|ai| m.missing(*ai)).filter_map(|ai| Some((ai, m.view.aspects.get(ai)?))) {
                if whole(&a.tid) {
                    owed.insert(Ground::Part(ai));
                } else if let Some(n) = retaken(&a.tid, &a.ak) {
                    owed.insert(Ground::Role(ai, n));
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
            crate::per_unit::opened::forget(tx, &c)?;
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
            false => crate::per_unit::opened::forget(tx, &id),
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use crate::per_unit::bodies::note_blob;
    use crate::sync::BlobOf;
    use crate::Mutation;
    use crate::local_peer::LocalPeer;
    use osis_base::{BlobId, CommitId, Tid};
    use std::collections::BTreeSet;

    const T0: osis_base::Time = osis_base::Time(1_700_000_000_000);

    /// One node with a thing of its own, held whole (`lp`, the thing).
    fn node() -> (LocalPeer, Tid) {
        let mut lp = LocalPeer::new(1, 0, T0).unwrap();
        let e = &mut lp.peers[0].engine;
        let mut m = Mutation::new();
        let t = e.new_thing(&mut m, e.tid());
        e.commit(m).unwrap().unwrap();
        (lp, t)
    }

    /// Peer 0 notes blob `b` of `c` as opened, a part on each of `things`, `unchecked` or not.
    fn opened(lp: &mut LocalPeer, b: BlobId, c: CommitId, things: &[Tid], unchecked: bool) {
        let row = BlobOf { commit: c, memory: false, parts: BTreeSet::from([0]), sealed: Default::default(), copy: false, ends: None, unchecked, salt: [0; 16], ais: BTreeSet::from([0]), things: things.iter().copied().collect(), seal: None };
        lp.peers[0].engine.run(|tx| note_blob(tx, &b, row)).unwrap();
    }

    // spec/sync-streams.md §4 Fill order (an entry of a commit neither held nor pending opens again
    // as its thing comes to be held whole): a blob of such a commit with a part on a thing held
    // whole names it, once; a reopening that brings nothing names it no more; owed nothing (its
    // thing not held whole) it is named no more, and owed again it is named again. Fails if the
    // verdict is acted on as an edge (never named again) or every end names it (named again after
    // its reopening).
    #[test]
    fn a_commit_neither_held_nor_pending_is_named_while_a_thing_it_opened_on_is_held_whole() {
        let (mut lp, t) = node();
        let (b, c) = (BlobId([9; 32]), CommitId([7; 32]));
        opened(&mut lp, b, c, &[t], false);
        let e = &mut lp.peers[0].engine;
        let n = e.redeliver_naming(&c).expect("named");
        e.redelivered(&c, n).unwrap();
        e.run(|_| Ok(())).unwrap();
        assert_eq!(e.redeliver_naming(&c), None, "reopened, owed nothing new");
        let away = Tid::from_bytes([3; 15]);
        opened(&mut lp, b, c, &[away], false);
        assert_eq!(lp.peers[0].engine.redeliver_naming(&c), None, "a thing not held whole: owed nothing");
        opened(&mut lp, b, c, &[t], false);
        assert!(lp.peers[0].engine.redeliver_naming(&c).is_some(), "owed again: named again");
    }

    // spec/commits.md §4 Copies (a copy that proves not to match goes, and the node judges again the
    // copies it holds as blobs), BlobOf::unchecked: a blob opened short of a check names its commit
    // once it is not pending, held or not; checked, it is owed nothing, so opened short of a check
    // again it is named again. Fails without the unchecked clause, or if what it was named for
    // outlives a verdict owing nothing.
    #[test]
    fn a_blob_opened_unchecked_names_its_commit_not_pending() {
        let (mut lp, _) = node();
        let e = &mut lp.peers[0].engine;
        let mut m = Mutation::new();
        e.new_thing(&mut m, e.tid());
        let held = e.commit(m).unwrap().unwrap();
        for c in [held, CommitId([7; 32])] {
            let b = BlobId([c.0[0]; 32]);
            opened(&mut lp, b, c, &[], true);
            assert!(lp.peers[0].engine.redeliver_naming(&c).is_some(), "{c:?} named");
            opened(&mut lp, b, c, &[], false);
            let e = &mut lp.peers[0].engine;
            let n = e.redeliver_naming(&c).expect("named until sync opens it");
            e.redelivered(&c, n).unwrap();
            opened(&mut lp, b, c, &[], true);
            assert!(lp.peers[0].engine.redeliver_naming(&c).is_some(), "{c:?} named again");
        }
    }

    // spec/sync-streams.md §4 Fill order (an entry of a held commit missing a part on a thing
    // held whole opens again): a blob that opened part 0 of a held commit names it once that part
    // counts missing (its thing held whole), and one that opened no part of it does not. Fails
    // without the held-commit clause.
    #[test]
    fn a_held_commit_missing_a_part_a_blob_opened_is_named() {
        let named = |opens: bool| {
            let (mut lp, t) = node();
            let e = &mut lp.peers[0].engine;
            let k = osis_base::Ak::new("x:a.0").unwrap();
            let mut m = Mutation::new();
            m.set(t, &k, &osis_base::Value::Int(1)).unwrap();
            let c = e.commit(m).unwrap().unwrap();
            let ai = e.core.ix.commits.get(&c).unwrap().aspect(&t, &k).unwrap();
            let parts: BTreeSet<usize> = if opens { BTreeSet::from([ai]) } else { BTreeSet::new() };
            let row = BlobOf { commit: c, memory: false, ais: BTreeSet::from([ai]), parts, sealed: Default::default(), copy: false, ends: None, unchecked: false, salt: [0; 16], things: BTreeSet::from([t]), seal: None };
            e.run(|tx| note_blob(tx, &BlobId([1; 32]), row)).unwrap();
            assert_eq!(e.redeliver_naming(&c), None, "the part held: owed nothing");
            e.run(|tx| {
                crate::retention::drop_part(tx, &c, ai)?;
                let mut m = tx.core.ix.commits.get(&c).cloned().unwrap();
                crate::retention::reopen_in(tx, &c, &mut m, ai);
                tx.put_meta_record(&c, m.clone())
            })
            .unwrap();
            assert!(e.core.ix.commits.get(&c).unwrap().missing(ai));
            e.redeliver_naming(&c).is_some()
        };
        assert_eq!((named(true), named(false)), (true, false));
    }

    // spec/sync-streams.md §4 Fill order, spec/keys.md §15 Lost access (`secrets.0` taken again
    // from the role entries): a held role commit missing its `secrets.0` part on a thing kept in
    // a blind store, which a blob of it opened, is named while a sync secret of that thing is
    // held, though the thing is not held whole. Fails without the role-part clause (`judge`'s `retaken`).
    #[test]
    fn a_role_part_missing_on_a_thing_kept_in_a_blind_store_is_named() {
        use crate::rotation::tests::{grant, synced, target_thing};
        let mut lp = synced(2);
        let g = target_thing(&mut lp, 0);
        let h = lp.peers[1].engine.tid();
        lp.peers[0].engine.grant(&g, &h, &grant(osis_base::Role::Sync)).unwrap();
        lp.sync_all().unwrap();
        let e = &mut lp.peers[1].engine;
        assert!(!e.judged(|st| crate::retention::needed::whole(st, &g)), "g kept in a blind store");
        let k = osis_base::Ak::new("secrets.0").unwrap();
        let (c, ai) = e.core.ix.by_aspect.get(&(g, k.clone())).into_iter().flatten().map(|x| x.1).find_map(|c| {
            let m = e.core.ix.commits.get(&c)?;
            m.aspect(&g, &k).filter(|ai| m.holds(*ai)).map(|ai| (c, ai))
        }).expect("a held secrets.0 part on g");
        let row = BlobOf { commit: c, memory: false, ais: BTreeSet::from([ai]), parts: BTreeSet::from([ai]), sealed: Default::default(), copy: false, ends: None, unchecked: false, salt: [0; 16], things: BTreeSet::from([g]), seal: None };
        e.run(|tx| note_blob(tx, &BlobId([1; 32]), row)).unwrap();
        // a loss of g forgets its `secrets.0` parts, as at a node lowered from read
        let lost = BTreeSet::from([g]);
        e.run(|tx| crate::retention::forget::forget(tx, crate::retention::forget::Scope::Lost(&lost), &Default::default())).unwrap();
        assert!(e.core.ix.commits.get(&c).unwrap().missing(ai), "forgotten as never received");
        assert!(e.redeliver_naming(&c).is_some(), "a sync secret of g held: named");
    }

    // The module doc (while named, what it was named for stays named for): a ground going and
    // coming back while the commit is named, as its reopening may move it, leaves the naming as
    // it was, so sync's `redelivered` lets it go; once the name went, the ground coming back
    // names it again. Fails if the act names it anew while named (each reopening that flips its
    // own ground names it again, without end).
    #[test]
    fn a_ground_back_while_named_names_it_no_more() {
        let (mut lp, _) = node();
        let (b, c) = (BlobId([9; 32]), CommitId([7; 32]));
        opened(&mut lp, b, c, &[], true);
        let n = lp.peers[0].engine.redeliver_naming(&c).expect("named");
        opened(&mut lp, b, c, &[], false);
        opened(&mut lp, b, c, &[], true);
        let e = &mut lp.peers[0].engine;
        assert_eq!(e.redeliver_naming(&c), Some(n), "back while named: as it was");
        e.redelivered(&c, n).unwrap();
        assert_eq!(e.redeliver_naming(&c), None);
        opened(&mut lp, b, c, &[], false);
        opened(&mut lp, b, c, &[], true);
        assert!(lp.peers[0].engine.redeliver_naming(&c).is_some(), "back once the name went: named again");
    }

    // Kept::redeliver (never removed in a transaction): a transaction that finds a named commit
    // owed nothing and then fails leaves it named, as what it was named for comes back. Fails if
    // the act lets the name go (the commit, owed again, named no more).
    #[test]
    fn a_rolled_back_transaction_leaves_an_owed_commit_named() {
        let (mut lp, _) = node();
        let (b, c) = (BlobId([9; 32]), CommitId([7; 32]));
        opened(&mut lp, b, c, &[], true);
        let e = &mut lp.peers[0].engine;
        assert!(e.redeliver_naming(&c).is_some(), "named");
        let row = BlobOf { unchecked: false, ..(*e.blob_of(&b).unwrap()).clone() };
        let r = e.run(|tx| {
            note_blob(tx, &b, row.clone())?;
            tx.core.faults.end_fault_due = true;
            Ok(())
        });
        assert!(r.is_err());
        assert!(e.blob_of(&b).unwrap().unchecked, "rolled back");
        e.run(|_| Ok(())).unwrap();
        assert!(e.redeliver_naming(&c).is_some(), "still owed: still named");
    }

    // notes/principles.md, Check scaling: an edit on a thing judges no commit's redelivery, however
    // many commits with blob rows read whether it is held whole (n and 10n). Fails if the verdict
    // reads wider than its rows, the held commit and the things' holding.
    #[test]
    fn an_edit_judges_no_redelivery() {
        let work = |n: u8| {
            let (mut lp, t) = node();
            let e = &mut lp.peers[0].engine;
            e.run(|tx| {
                for i in 0..n {
                    let (b, c) = (BlobId([i; 32]), CommitId([i; 32]));
                    let row = BlobOf { commit: c, memory: false, parts: BTreeSet::from([0]), sealed: Default::default(), copy: false, ends: None, unchecked: false, salt: [0; 16], ais: BTreeSet::from([0]), things: BTreeSet::from([t]), seal: None };
                    note_blob(tx, &b, row)?;
                }
                Ok(())
            })
            .unwrap();
            assert_eq!(e.redeliver_wanted().len(), usize::from(n), "each named");
            osis_base::costs::take();
            let mut m = Mutation::new();
            m.set(t, &osis_base::Ak::new("x:a.0").unwrap(), &osis_base::Value::Int(1)).unwrap();
            lp.peers[0].commit(m).unwrap();
            osis_base::costs::take().iter().filter(|x| x.0 == "redeliver: judged").map(|x| x.2).sum::<u64>()
        };
        assert_eq!((work(20), work(200)), (0, 0));
    }
}
