//! Each blob of a commit as this node opened or sealed it (`BlobRows`), its seal, by which the blob is
//! made again from the commit as held, and which parts a blob still carries that are gone here.

use super::units::BodyId;
use crate::sync::{BlobOf, PartSet};
use crate::engine::facts::Fact;
use crate::engine::maps::{JMap, JSetMap};
use crate::engine::rec::rec;
use crate::engine::{DropFor, Engine, Indexes, Tx};
use crate::error::Result;
use osis_base::{BlobId, CommitId, Tid, Time};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Each blob of a commit as opened or sealed here; by commit. A seal's keys open the blob's bytes
/// wherever they still are, so they go shredded.
pub struct BlobRows(());

impl Fact for BlobRows {
    const PREFIX: &'static [u8] = b"bp/";
    type Map = JMap<BlobId, Arc<BlobOf>>;
    type By = JSetMap<CommitId, BlobId>;
    const SHRED: bool = true;
    fn by(b: &BlobId, row: &Arc<BlobOf>) -> Vec<(CommitId, BlobId)> {
        vec![(row.commit, *b)]
    }
    fn memory(_: &Indexes, _: &BlobId, row: &Arc<BlobOf>) -> Option<bool> {
        Some(row.memory)
    }
}
rec!(BlobOf { commit, memory, parts, sealed, shut, copy, ends, unchecked, salt, ais, things, grants, role, alone, seal });

/// Notes blob `b` as this node opened or sealed it (`row`), in place of what an earlier opening
/// noted (opened again once more is checked, `BlobOf::unchecked`). A blob with a seal is the
/// engine's to make again (`Cipher::made`): the store keeps no bytes of it; one losing its seal is
/// made a last time and its bytes kept again (`hand_back`), before what it was made from changes.
pub(crate) fn note_blob(tx: &mut Tx<'_>, b: &BlobId, row: BlobOf) -> Result<()> {
    put_row(tx, b, row, true)
}

/// `note_blob`; a blob losing its seal is made a last time only where `named` (its bytes kept
/// again for the entries naming it), else its bytes go with it.
fn put_row(tx: &mut Tx<'_>, b: &BlobId, mut row: BlobOf, named: bool) -> Result<()> {
    let old = tx.core.ix.blob_parts.get(b).cloned();
    // a seal is kept only where it makes its blob again from the commit as held, checked once as
    // it is noted (`unseal` keeps it so while what it reads stays): not where a part it keyed is
    // held here only in a blob (dropped, or never taken), nor where the copy held carries other
    // signatures; nor for a blob opened unchecked (its prefix not checked against the header's
    // lists)
    if let Some(s) = row.seal.clone()
        && (row.unchecked || (old.as_ref().is_none_or(|o| o.seal.as_ref() != Some(&s)) && regenerate_in(tx, b, &row)?.is_none()))
    {
        row.seal = None;
    }
    if old.as_deref() == Some(&row) {
        return Ok(());
    }
    if let Some(old) = &old
        && let Some(s) = &old.seal
        && row.seal.is_none()
    {
        match named {
            true => hand_back(tx, b, old)?,
            false => tx.blobs.unmade(b, None, s.len, old.memory),
        }
    }
    if let Some(s) = &row.seal
        && !old.is_some_and(|o| o.seal.is_some())
    {
        tx.blobs.made(b, s.len, row.memory);
    }
    tx.core.ix.blob_parts.put(BlobRows(()), *b, Arc::new(row));
    Ok(())
}

/// Blob `b` (noted as `row`, with a seal) is made again no more: made a last time from the commit
/// as held now, its bytes are kept again in the store (`Cipher::unmade`), wherever its entries
/// still name it.
fn hand_back(tx: &mut Tx<'_>, b: &BlobId, row: &BlobOf) -> Result<()> {
    let Some(seal) = &row.seal else { return Ok(()) };
    let bytes = regenerate_in(tx, b, row)?;
    debug_assert!(bytes.is_some(), "blob {b:?} of {:?} not made again as its seal goes", row.commit);
    tx.blobs.unmade(b, bytes, seal.len, row.memory);
    Ok(())
}

/// Commit `c`'s record is about to be written as `record` (`None`: removed), its pending copy as
/// stored: `unseal` with the commit as it will be held.
pub(crate) fn unseal_record(tx: &mut Tx<'_>, c: &CommitId, record: Option<&osis_commit::CommitBlob>) -> Result<()> {
    if !sealed_any(tx, c) {
        return Ok(());
    }
    let future = whole(record.cloned(), pending_copy(tx, c)?);
    unseal(tx, c, future.as_ref())
}

/// Commit `c`'s pending copy is about to be written as `pending` (`None`: removed), its record as
/// stored: `unseal` with the commit as it will be held.
pub(crate) fn unseal_pending(tx: &mut Tx<'_>, c: &CommitId, pending: Option<&osis_commit::CommitBlob>) -> Result<()> {
    if !sealed_any(tx, c) {
        return Ok(());
    }
    let future = whole(tx.get_commit(c)?.map(|r| (*r).clone()), pending.cloned());
    unseal(tx, c, future.as_ref())
}

/// Whether a blob of `c` has a seal.
fn sealed_any(tx: &Tx<'_>, c: &CommitId) -> bool {
    tx.core.ix.blob_parts.by().get(c).into_iter().flatten().any(|b| tx.core.ix.blob_parts.get(b).is_some_and(|r| r.seal.is_some()))
}

/// Commit `c` is about to be held as `future` (`None`: neither its record nor a pending copy
/// stays): each seal of `c`'s blobs keeps keyed only the sections whose parts stay as held, each
/// other one verbatim as it is made now (`kept_seal`), so a part leaving the record (dropped as
/// covered or invalid, stripped) leaves its blob made again from the record and its section's
/// ciphertext; where the header, signatures or path keys change, or `c` is no longer held, the
/// seal goes (`note_blob`: made a last time first), shredded: its keys would open the blob's
/// bytes wherever they still are, so a commit no longer held stays unrecoverable. Called before
/// the record or pending copy is written.
fn unseal(tx: &mut Tx<'_>, c: &CommitId, future: Option<&osis_commit::CommitBlob>) -> Result<()> {
    let now = held_commit_whole(tx, c)?;
    let blobs: Vec<BlobId> = tx.core.ix.blob_parts.by().get(c).into_iter().flatten().copied().collect();
    for b in blobs {
        let Some(row) = tx.core.ix.blob_parts.get(&b).cloned() else { continue };
        let Some(s) = &row.seal else { continue };
        let seal = match (&now, future) {
            (Some(n), Some(f)) if n.header == f.header && n.sigs == f.sigs && n.keys == f.keys => kept_seal(tx, c, s, n, f),
            _ => None,
        };
        if seal.as_ref() == Some(s) {
            continue;
        }
        note_blob(tx, &b, BlobOf { seal, ..(*row).clone() })?;
    }
    Ok(())
}

/// Seal `s` of a blob of commit `c`, held as `now`, for `c` about to be held as `future` with the
/// same header, signatures and path keys: each keyed section listing a part `future` lacks or
/// holds otherwise is kept verbatim, its ciphertext as made from `now`. `None` where `now` does
/// not make the blob's sections.
fn kept_seal(tx: &mut Tx<'_>, c: &CommitId, s: &Arc<crate::sync::BlobSeal>, now: &osis_commit::CommitBlob, future: &osis_commit::CommitBlob) -> Option<Arc<crate::sync::BlobSeal>> {
    let moves = |x: &osis_commit::SectionSeal| matches!(x, osis_commit::SectionSeal::Keyed { .. }) && x.ais().iter().any(|ai| now.part(*ai).is_none() || now.part(*ai) != future.part(*ai));
    if !s.sections.iter().any(moves) {
        return Some(s.clone());
    }
    let resolved = resolved_header(tx, c, now)?;
    let env = osis_commit::regenerate(now, &resolved, &s.sections).ok()?;
    let sections = s.sections.iter().zip(env.sections).map(|(x, made)| if moves(x) { osis_commit::SectionSeal::Verbatim(made) } else { x.clone() }).collect();
    Some(Arc::new(crate::sync::BlobSeal { sections, ..(**s).clone() }))
}

/// The blobs of `c` that carry its `roles.0` part, `ai`, note that it writes the grants of `said`.
pub(crate) fn note_grants(tx: &mut Tx<'_>, c: &CommitId, ai: usize, said: &BTreeSet<osis_base::Actor>) -> Result<()> {
    let blobs: Vec<BlobId> = tx.core.ix.blob_parts.by().get(c).into_iter().flatten().copied().collect();
    for b in blobs {
        let Some(row) = tx.core.ix.blob_parts.get(&b).filter(|r| r.parts.contains(&ai) && r.grants != *said).cloned() else { continue };
        note_blob(tx, &b, BlobOf { grants: said.clone(), ..(*row).clone() })?;
    }
    Ok(())
}

/// Whose grants the pending copy of role commit `c` writes stays with its blobs as it goes: by now the record of its
/// thing may be here, which it opened without.
pub(crate) fn note_waited(tx: &mut Tx<'_>, c: &CommitId) -> Result<()> {
    let Some(copy) = pending_copy(tx, c)?.filter(|x| x.header.kind.is_role()) else { return Ok(()) };
    let Some(ai) = copy.header.aspects.iter().position(|a| a.ak.as_str() == osis_commit::retention::ROLES) else { return Ok(()) };
    let said = crate::closure::evidence::said(&tx.core.st, &copy.header, c, &copy.parts);
    if said.is_empty() { Ok(()) } else { note_grants(tx, c, ai, &said) }
}

/// Commit `c`'s pending copy, decoded (a parked one as received).
fn pending_copy(tx: &mut Tx<'_>, c: &CommitId) -> Result<Option<osis_commit::CommitBlob>> {
    Ok(tx.txn.get_pending(c)?.and_then(|p| match p.kind {
        osis_store::PendingKind::Parked => osis_commit::CommitBlob::decode(&p.bytes).ok(),
        _ => osis_commit::CommitBlob::decode_stored(&p.bytes).ok(),
    }))
}

/// Blob `b`'s row goes, from where it was noted (its commit forgotten, or the blob opened again
/// bad); one with a seal is made a last time first (`hand_back`).
fn unnote_blob(tx: &mut Tx<'_>, b: &BlobId) -> Result<()> {
    let Some(row) = tx.core.ix.blob_parts.get(b).cloned() else { return Ok(()) };
    hand_back(tx, b, &row)?;
    tx.core.ix.blob_parts.take(BlobRows(()), b);
    Ok(())
}

/// Blob `b` (noted as `row`) made again, byte for byte, from its seal and the commit as held now
/// (its record's parts and its pending copy's; notes/engine-store.md, Blob seals). `None`: no seal (not a
/// commit blob, or none kept), or the commit as held does not give `b`.
pub(crate) fn regenerate_in(tx: &mut Tx<'_>, b: &BlobId, row: &BlobOf) -> Result<Option<Vec<u8>>> {
    let Some(seal) = row.seal.clone() else { return Ok(None) };
    let Some(cb) = held_commit_whole(tx, &row.commit)? else { return Ok(None) };
    let Some(resolved) = resolved_header(tx, &row.commit, &cb) else { return Ok(None) };
    let Ok(env) = osis_commit::regenerate(&cb, &resolved, &seal.sections) else { return Ok(None) };
    let prefix = osis_blob::Prefix::new(row.salt, row.ends)?.with_class(osis_blob::Class::of_marker(resolved.ephemeral));
    let (_, blob) = osis_blob::frame_under(osis_crypto::BlobKey::of_blob(seal.key.clone()), &prefix, &env.encode())?;
    Ok((osis_blob::blob_id(&blob) == *b).then_some(blob))
}

/// Commit `c`'s header, held as `cb`, with its lists resolved: the held meta's, else resolved
/// here (`None`: not resolvable).
fn resolved_header(tx: &mut Tx<'_>, c: &CommitId, cb: &osis_commit::CommitBlob) -> Option<Arc<osis_commit::Header>> {
    let resolved = match tx.core.ix.commits.get(c) {
        Some(m) if !cb.header.is_resolved() => m.header.clone(),
        _ => Arc::new(cb.header.clone()),
    };
    if resolved.is_resolved() {
        return Some(resolved);
    }
    let mut h = (*resolved).clone();
    crate::apply::resolve_held(&mut crate::engine::judge::Judge::of(tx), &mut h).then(|| Arc::new(h))
}

/// Commit `c` as held here (`whole`).
fn held_commit_whole(tx: &mut Tx<'_>, c: &CommitId) -> Result<Option<osis_commit::CommitBlob>> {
    let record = tx.get_commit(c)?.map(|r| (*r).clone());
    Ok(whole(record, pending_copy(tx, c)?))
}

/// A commit as held from its `record` and `pending` copy: the record's parts with those of the
/// pending copy (an applied commit's waiting parts, or a pending commit's).
fn whole(record: Option<osis_commit::CommitBlob>, pending: Option<osis_commit::CommitBlob>) -> Option<osis_commit::CommitBlob> {
    let (mut out, pending) = match (record, pending) {
        (Some(r), p) => (r, p),
        (None, Some(p)) => (p, None),
        (None, None) => return None,
    };
    if let Some(p) = pending {
        for part in p.parts {
            if out.part(part.ai).is_none() {
                out.parts.push(part);
            }
        }
        for (i, k) in p.keys {
            out.keys.entry(i).or_insert(k);
        }
        out.parts.sort_by_key(|p| p.ai);
    }
    Some(out)
}

/// Commit `c` is forgotten (`apply::unindex_commit`, a release): its blob parts go with it, in
/// its transaction, and so do the store's own entries of its blobs under every unit once the
/// engine's store committed (`CipherStore::forgot`): an own entry logs a commit held here. Losing
/// access keeps the rows, so its own entries wait for it to open again.
pub(crate) fn forget(tx: &mut Tx<'_>, c: &CommitId) -> Result<()> {
    let blobs: Vec<BlobId> = tx.core.ix.blob_parts.by().get(c).into_iter().flatten().copied().collect();
    for b in blobs {
        let memory = tx.core.ix.blob_parts.get(&b).is_some_and(|r| r.memory);
        unnote_blob(tx, &b)?;
        tx.blobs.forgot(&b, memory);
    }
    Ok(())
}

/// Part `ai` of meta `m` leaves every blob of its commit (spec/sync-judgement.md §3 Per blob;
/// `Engine::blob_gone`): its body is gone here other than while invalid (no right deletes that
/// one, and its blobs are its refetch source, spec/history.md §10 Invalid). One dropped as covered once
/// marked so (`Dropped::strips`: `strip_due`, or a purge request standing on it). A function of the
/// record alone: a strip is written.
pub(crate) fn strips(m: &crate::engine::Meta, ai: usize) -> bool {
    match m.dropped(ai) {
        Some(d) if d.why == DropFor::Invalid => false,
        Some(d) if d.as_cover() => d.strips,
        _ => m.body_gone(ai),
    }
}

/// Whether part `ai` of `c` (meta `m`), dropped as covered and not marked to strip, strips now
/// (the purge-on-replace verdict marks it, `retention::replace`, `Dropped::strips`): it is purged on
/// replace and a held valid snapshot of it reaches the part by
/// its tables (`reachers`): a node that never held it then counts it covered too, not missing
/// (spec/history.md §5 Covered). Elsewhere its blobs keep it: a new reader joins it and judges the
/// cover itself, as a snapshot covering the reacher may name no session left without a write
/// (spec/crdt.md §8 Absence), so tables prove nothing for good.
pub(crate) fn strip_due(core: &crate::engine::State, c: &CommitId, m: &crate::engine::Meta, ai: usize) -> bool {
    m.dropped(ai).is_some_and(|d| d.as_cover() && !d.strips) && m.header.aspects.get(ai).is_some_and(|a| a.purge_on_replace) && !reachers(core, c, m, ai).is_empty()
}

/// The entry of held commit `c` holding its delta on `(tid, ak)`.
pub(crate) fn holding(core: &crate::engine::State, c: &CommitId, tid: &Tid, ak: &osis_base::Ak) -> BodyId {
    BodyId::of(*c, core.ix.commits.get(c).and_then(|m| m.header.ends(m.aspect(tid, ak)?)).map(Time))
}

/// The held valid snapshots of part `ai`'s aspect that reach it by their tables (`snapshot::reaches`): what a
/// node lacking the part counts it covered by.
pub(crate) fn reachers(core: &crate::engine::State, c: &CommitId, m: &crate::engine::Meta, ai: usize) -> BTreeSet<BodyId> {
    let Some(a) = m.header.aspects.get(ai) else { return BTreeSet::new() };
    let carries = |s: &CommitId| core.ix.commits.get(s).is_some_and(|sm| sm.view.kind.is_compaction() && sm.aspect(&a.tid, &a.ak).is_some_and(|sai| sm.valid_at(sai) && !sm.body_gone(sai) && !sm.missing(sai)));
    core.held_snapshots(&(a.tid, a.ak.clone())).filter(|x| x.1 != *c && carries(&x.1) && crate::retention::snapshot::reaches((&x.2, &x.3), &m.header, c, a)).map(|x| holding(core, &x.1, &a.tid, &a.ak)).collect()
}

impl Engine {

    /// Blob `b` as this node opened or sealed it.
    pub fn blob_of(&self, b: &BlobId) -> Option<Arc<BlobOf>> {
        self.core.ix.blob_parts.get(b).cloned()
    }

    /// Unit S is about to be shredded, and `blobs` are those no other unit's entry or
    /// tombstone names (spec/sync-set.md §3, Nothing of R stays): what this node noted of each
    /// that only S's entries own goes. A per-unit copy is S's (sealed for its unit's thing,
    /// spec/sync-judgement.md §1), whether its commit is held or not; a blob of a commit neither
    /// held nor pending (forgotten with lost access) is its entries'. A shared blob of a held commit stays the commit's, and openings under S's
    /// thing go with the thing (`per_unit::opened::forget_thing`). Before the shred, so a crash
    /// between does both again.
    pub fn shredding(&mut self, blobs: &[BlobId]) -> Result<()> {
        let ix = &self.core.ix;
        let gone: Vec<BlobId> = blobs.iter().filter(|b| ix.blob_parts.get(b).is_some_and(|x| x.copy || !(ix.commits.contains_key(&x.commit) || ix.pending.contains_key(&x.commit)))).copied().collect();
        if gone.is_empty() {
            return Ok(());
        }
        self.run(|tx| {
            for b in &gone {
                unnote_blob(tx, b)?;
            }
            Ok(())
        })
    }

    /// No entry names blob `b` any more (the store's `unnamed_feed`): what this node noted of it
    /// goes where its commit is neither held nor pending (forgotten with lost access, its notes
    /// kept for its entries alone: spec/sync-set.md §3, Nothing of R stays), or it is a copy no
    /// tombstone names and no source shows (`tombstoned`: sealed for the units whose entries
    /// named it, so a certificate copy its units need no more leaves nothing; a tombstone of it
    /// is still found by its row; `shown`: some source's stream shows it present, so its want
    /// reads it as known, judged as its body is, and a copy dropped here is not fetched again,
    /// spec/sync-judgement.md §4 Rows). A held or pending commit's shared blob, or such a copy,
    /// stays the commit's, its seal gone: a blob nothing names is made again for nobody (its
    /// bytes would have gone with its last entry).
    pub fn unnamed_blob(&mut self, b: &BlobId, tombstoned: bool, shown: bool) -> Result<()> {
        let ix = &self.core.ix;
        let Some(row) = ix.blob_parts.get(b).cloned() else { return Ok(()) };
        let b = *b;
        if (row.copy && !tombstoned && !shown) || !(ix.commits.contains_key(&row.commit) || ix.pending.contains_key(&row.commit)) {
            return self.run(|tx| unnote_blob(tx, &b));
        }
        if row.seal.is_none() {
            return Ok(());
        }
        self.run(|tx| put_row(tx, &b, BlobOf { seal: None, ..(*row).clone() }, false))
    }

    /// Every copy's blob row (a start judges again which no entry names, `unnamed_blob`).
    /// O(the blob rows).
    pub fn copy_blobs(&self) -> Vec<BlobId> {
        self.core.ix.blob_parts.iter().filter(|(_, o)| o.copy).map(|(b, _)| *b).collect()
    }

    /// The parts blob `b` holds of its commit, as this node opened or sealed it.
    pub fn blob_parts(&self, b: &BlobId) -> Option<PartSet> {
        self.core.ix.blob_parts.get(b).map(|x| x.parts.clone())
    }

    /// Whether held blob `b` carries a part of its commit that strips (`strips`: its body gone
    /// here, purged, past its bounds, destroyed, or dropped as covered under purge on replace by a snapshot reaching it;
    /// spec/sync-judgement.md §3 per blob: must-not-hold, whatever unit it is under). `false`
    /// for a blob not opened or sealed here.
    pub fn blob_gone(&self, b: &BlobId) -> bool {
        let Some(x) = self.core.ix.blob_parts.get(b) else { return false };
        let Some(m) = self.core.ix.commits.get(&x.commit) else { return false };
        x.parts.iter().any(|ai| strips(m, *ai))
    }

    /// Held blob `b` made again, byte for byte, from its seal (`BlobOf::seal`) and the commit as
    /// held here (`regenerate_in`). `None`: no seal (not a commit blob, or none kept), or the commit
    /// as held no longer gives it: its bytes are the store's (`osis_sync::store::blob_bytes`).
    pub fn regenerate(&mut self, b: &BlobId) -> Result<Option<Vec<u8>>> {
        let Some(row) = self.core.ix.blob_parts.get(b).filter(|r| r.seal.is_some()).cloned() else { return Ok(None) };
        self.read(|tx| regenerate_in(tx, b, &row))
    }

    /// The parts that strip now (`strip_due`) but are not marked so (`Dropped::strips`): none, as
    /// every strip is written in the transaction that makes it true (`retention::replace`). Debug
    /// builds check it at the end of every engine's history.
    #[doc(hidden)]
    pub fn unwritten_strips(&self) -> Vec<(CommitId, usize)> {
        let core = &self.core;
        core.ix.commits.iter().flat_map(|(c, m)| (0..m.view.aspects.len()).filter(move |ai| strip_due(core, c, m, *ai)).map(move |ai| (*c, ai))).collect()
    }

    /// Every blob with a seal is made again (`regenerate`), to the bytes the store keeps where
    /// it keeps any: how many were, and each that was not, described. Debug builds check it at
    /// the end of every engine's history.
    #[doc(hidden)]
    pub fn check_seals(&mut self) -> (usize, Vec<String>) {
        let rows: Vec<(BlobId, Arc<BlobOf>)> = self.core.ix.blob_parts.iter().filter(|(_, r)| r.seal.is_some()).map(|(b, r)| (*b, r.clone())).collect();
        let (mut made, mut out) = (0, Vec::new());
        for (b, row) in rows {
            let kept = self.read(|tx| tx.blobs.get(&b)).ok().flatten(); // not an answer: a debug check; an unread blob compares nothing
            match self.regenerate(&b) {
                Ok(Some(r)) if kept.is_none_or(|k| k == r) => made += 1,
                r => {
                    let c = row.commit;
                    let m = self.core.ix.commits.get(&c);
                    let holds: Vec<String> = row.seal.iter().flat_map(|s| s.sections.iter()).filter(|s| matches!(s, osis_commit::SectionSeal::Keyed { .. })).flat_map(|s| s.ais().to_vec()).map(|ai| format!("{ai}:{:?}", m.and_then(|m| m.hold(ai)))).collect();
                    let pending = self.core.ix.pending.contains_key(&c);
                    out.push(format!("blob {b:?} of {c:?} copy {} unchecked {} held {} pending {pending} keyed parts [{}]: {}", row.copy, row.unchecked, m.is_some(), holds.join(", "), match r { Ok(Some(_)) => "differs".to_string(), Ok(None) => "not made again".to_string(), Err(e) => format!("{e:?}") }));
                }
            }
        }
        (made, out)
    }
}
