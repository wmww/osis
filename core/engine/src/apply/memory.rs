//! Memory class for node-sync (spec/sync-compaction.md §2, notes/ephemeral.md): what node-sync takes from
//! Core besides the ordinary change marks (commits forgotten with why, aspects whose snapshots
//! fell invalid), and the wait before a memory commit from others is decoded (`memory_gate`).
//! The compaction trigger, durable and ephemeral alike: `retention::compact`.

use crate::engine::{Engine, Tx};
use crate::error::{Error, Result};
use osis_base::CommitId;
use osis_commit::CommitBlob;

/// Bytes a holder spends per held part past its fragments (the part's and aspect's records, the
/// header's aspect entry), as the compaction trigger weighs it (`part_weight`). Measured: about
/// 2.3 KiB of RSS per part with one small write (release, x86-64). At 0 a holder of many small
/// parts waits for a snapshot as if they cost their bytes alone; at infinity every part
/// triggers one.
pub const PART_OVERHEAD: usize = 2048;

/// A part of `bytes` with the per-part overhead a holder spends (`PART_OVERHEAD`), as the
/// compaction trigger weighs it.
pub(crate) fn part_weight(bytes: usize) -> usize {
    bytes.saturating_add(PART_OVERHEAD)
}

/// What a walk calls per page reached (`walks::walk_deltas`): its blob, its plaintext.
pub(crate) type PageVisit<'a> = dyn FnMut(&[u8], &[u8]) -> Result<()> + 'a;

/// Each page and link page held here that a paged part's `delta` links (spec/crdt.md §8), with
/// its plaintext: a link from the delta or a page whose held blob is no tree node
/// (`walks::walk_deltas`); a large value's root is no page, and nothing below it is visited. A delta
/// that is not one CBOR value is `BadInput`; a page that is not ends that branch.
pub(crate) fn each_page(tx: &mut Tx<'_>, delta: &[u8], f: &mut PageVisit<'_>) -> Result<()> {
    let limits = osis_base::Limits::new(osis_base::format::MAX_OBJECT_DEPTH, delta.len());
    osis_base::visit_links(delta, &limits, &mut |_| {}).map_err(|_| Error::BadInput("part not one CBOR value"))?;
    super::walks::walk_deltas(tx, &[delta], false, true, f).map(|_| ())
}

/// What a received memory commit meets before anything of it is decoded (spec/sync-compaction.md §2
/// Holding), in stages: its header lists resolved, then every page and large value root its parts
/// link held (its kept walks, `walks::wait_parts`), else it waits for them, nothing decoded
/// (`Some(Pending)`). Admitted, its value trees are fetched at once (`walks::Walks::trees_of`).
/// `None`: go on. `signed`: its signature's verdict, as reached before (`signature`) and after.
pub(crate) fn memory_gate(tx: &mut Tx<'_>, blob: &mut CommitBlob, id: &CommitId, signed: &mut Option<osis_commit::Signed>) -> Result<Option<crate::Ingested>> {
    // its blob waits taken on from what arrived for them
    super::walks::take_on(tx, id)?;
    // only a commit its author signed is kept waiting (as `examine` keeps one): an author not
    // held makes it unjudgeable there, nothing kept
    let Some(author) = tx.core.created(&blob.header.author).cloned() else { return Ok(None) };
    let vk = super::commit_key(&blob.header, &author)?;
    *signed = Some(super::check_signature(tx, blob, id, &vk, *signed)?);
    if !blob.header.is_resolved() {
        // no dedup secret: examine finds it unjudgeable before it decodes anything
        let Some(dedup) = tx.core.dedup(&blob.header.author) else { return Ok(None) };
        if !super::resolve_lists(tx, blob, id, &dedup)? {
            return wait(tx, blob, id, *signed).map(Some);
        }
    }
    // a held commit's late parts wait alone for their pages (`examine`); a pending one is walked
    // again only when its kept walks lack nothing
    let held = tx.core.ix.commits.contains_key(id);
    if !held && (tx.core.walks.lacks(id) || super::walks::wait_parts(tx, id, blob)?) {
        return wait(tx, blob, id, *signed).map(Some);
    }
    tx.core.walks.trees_of(*id);
    Ok(None)
}

/// Memory commit `id` waits for blobs its header names, nothing of it decoded.
fn wait(tx: &mut Tx<'_>, blob: &CommitBlob, id: &CommitId, signed: Option<osis_commit::Signed>) -> Result<crate::Ingested> {
    super::pend(tx, id, osis_store::PendingKind::Pending, signed, &blob.encode(), crate::Reason::WaitBlobs, Some(&blob.header))?;
    Ok(crate::Ingested::Pending(*id, crate::Reason::WaitBlobs))
}

impl Engine {
    /// Whether memory commit `id` is held here (any part, or pending).
    pub fn holds_memory(&self, id: &CommitId) -> bool {
        self.core.ix.commits.get(id).is_some_and(|m| m.view.memory)
    }

    /// Whether memory commit `id` waits here (pending or parked): not fully checked yet.
    pub fn memory_pending(&self, id: &CommitId) -> bool {
        self.core.ix.pending.contains_key(id)
    }

    /// The blob of held memory commit `id` (header and the parts held), for the lane to place.
    pub fn memory_blob(&mut self, id: &CommitId) -> Result<Option<CommitBlob>> {
        if !self.holds_memory(id) {
            return Ok(None);
        }
        let id = *id;
        self.run(|tx| {
            tx.set_memory();
            Ok(tx.get_commit(&id)?.map(std::sync::Arc::unwrap_or_clone))
        })
    }

    /// Held memory commits: id, how many of its parts are held, whether this node authored it
    /// (tests, diagnostics).
    /// The things a held memory part fell on since the last call (`Core::refetch`): node-sync
    /// asks its peers for their live ephemeral entries of the units holding them again.
    pub fn take_refetch(&mut self) -> std::collections::BTreeSet<osis_base::Tid> {
        std::mem::take(&mut self.core.refetch)
    }

    pub fn memory_commits(&self) -> Vec<(CommitId, usize, bool)> {
        let me = self.core.tid();
        self.core.ix.commits.iter().filter(|(_, m)| m.view.memory).map(|(id, m)| (*id, (0..m.view.aspects.len()).filter(|ai| m.holds(*ai)).count(), m.view.author == me)).collect()
    }

    /// Writes a fresh snapshot of each aspect a held valid memory compaction snapshot turned
    /// invalid on (`Core::fallen`; a compactor's lowering not listing it, spec/validity.md
    /// §2.6): its covered bodies were forgotten here and deleted at peers by any writer, so a
    /// writer that still holds a valid memory part of the aspect writes what it holds
    /// (spec/sync-compaction.md §2), stamped after every held snapshot. Run by `tick`.
    pub(crate) fn resnapshot_fallen(&mut self) -> Result<()> {
        let out = self.core.fallen.clone();
        for (tid, ak) in &out {
            let holds_valid = self.core.ix.by_aspect.get(&(*tid, ak.clone())).into_iter().flatten().any(|(_, c)| {
                self.core.ix.commits.get(c).is_some_and(|m| m.view.memory && m.aspect(tid, ak).is_some_and(|ai| m.holds(ai) && m.valid_at(ai)))
            });
            if !holds_valid {
                continue;
            }
            // a node that may not write the aspect leaves it to the authors
            // each aspect a unit: one refusing but for the store is told, and leaves `fallen`
            // until it falls again (a held part's state is what peers wrote: no refusal of it
            // fails the tick)
            match self.snapshot(tid, ak) {
                Ok(_) | Err(Error::Permission { .. }) => {}
                Err(e) if e.is_store() => return Err(e),
                Err(e) => crate::apply::tell_fault(&mut self.core, None, vec![*tid], &e),
            }
        }
        self.core.fallen.retain(|x| !out.contains(x));
        Ok(())
    }
}
