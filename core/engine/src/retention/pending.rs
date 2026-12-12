//! Parts held while their commit waits (spec/history.md §8): past their expiry they go, named by a
//! held purge request they are gone, what was stripped of them kept as the part's
//! leftover (`leftover`) until it joins.

use super::{T_EXPIRY, known_purged, leftover, make_leftover, writes_of};
use crate::engine::Tx;
use crate::engine::judge::Judge;
use crate::error::Result;
use osis_base::{Ak, CommitId, Tid};
use osis_commit::{Decoded, Header};
use osis_crdt::Fragment;
use osis_store::Shred;
use std::collections::BTreeSet;

/// Whether part `ai` of a commit (header `h`), held while it waits, is past its expiry: it goes
/// from the node (spec/history.md §9).
pub(crate) fn pending_expired(tx: &Tx<'_>, h: &Header, ai: usize) -> bool {
    h.aspects.get(ai).and(h.expires).is_some_and(|t| t <= tx.now().0)
}

/// Parts of commit `id` held pending (stored as `blob`, header `h`) whose expiry has passed count
/// as never received (spec/history.md §9: no copy past T): they leave the stored copy before it
/// is kept: their writes are gone everywhere (spec/crdt.md §4.7), so this node reads as one that
/// applied them before T. The others get a timer doing the same at T (`hold_gone`). One a held purge request names is gone instead
/// (`strip_purged`), as an applied one is: the request is a held commit, so nodes holding the same
/// commits read alike; one applied later wakes the commit (`purge_one`). A header whose aspects
/// are not resolved yet is judged once they are.
pub(crate) fn pending_drops(tx: &mut Tx<'_>, id: &CommitId, blob: &mut osis_commit::CommitBlob, h: &Header) -> Result<()> {
    let ais: BTreeSet<usize> = blob.parts.iter().map(|p| p.ai).collect();
    for ai in ais {
        if h.aspects.get(ai).is_none() {
            continue;
        }
        if pending_expired(tx, h, ai) {
            blob.parts.retain(|p| p.ai != ai);
            strip_pending(tx, id, ai)?;
            continue;
        }
        if let Some(t) = h.expires {
            tx.put_timer(t, id, ai, T_EXPIRY)?;
        }
        if known_purged(&mut Judge::of(tx), h, id, ai)? {
            strip_purged(tx, id, blob, h, ai)?;
        } else if h.kind.is_compaction() {
            strip_carried_waiting(tx, id, blob, h, ai)?;
        }
    }
    Ok(())
}

/// Snapshot part `ai` of pending commit `id` (in `blob`, header `h`) carrying a copy of a value of
/// a write on its aspect's gone list (purged): held as its leftover from now on, those
/// copies of gone writes stripped, as an applied carrier is (spec/crdt.md §4.7 Gone writes, `strip_carried`), its
/// slot emptied (`emptied`); it joins as that leftover, frontiers, `Absorbed` and facts kept. One
/// that cannot be read yet (a page away, parked) is stripped once it can, at the latest when it
/// joins (`drop_gone`). Called at every look at the stored copy (`settle_outside`), so a request
/// applied while it waits reaches it. Judged as a held snapshot is (`snapshot::Carried::meets`):
/// the part's bound is decoded once while its commit waits (a memo, `Core::waiting_carried`,
/// reading the commit's pending entry, which is noted after the first judgment: the first look
/// after storing decodes again), at the first look its aspect's list is not empty, and at each
/// look while it cannot be read; the part is decoded again only where the bound may hold a
/// listed write.
fn strip_carried_waiting(tx: &mut Tx<'_>, id: &CommitId, blob: &mut osis_commit::CommitBlob, h: &Header, ai: usize) -> Result<()> {
    let Some(a) = h.aspects.get(ai) else { return Ok(()) };
    let Some(part) = blob.parts.iter().find(|p| p.ai == ai && p.delta != emptied()).cloned() else { return Ok(()) };
    let list = tx.core.ix.gone.copy_of(&(a.tid, a.ak.clone()));
    if list.members().is_empty() {
        return Ok(());
    }
    let bound = osis_base::memo::Memo::get_in(&mut Judge::of(tx), |j| &j.st().waiting_carried, &(*id, ai), |j| {
        // read for the answer's life: its commit leaving the pending set moves it, so the memo's
        // sweep drops it (bounded by what waits); a look re-pending it unchanged does not (`pend`)
        let _ = j.st().ix.pending.get(id);
        bound(j, id, &part, h, ai)
    });
    if !bound.is_ok_and(|b| b.is_some_and(|b| b.meets(list.members()))) {
        return Ok(());
    }
    let Ok(Some(l)) = carried(tx, id, &part, h, ai) else { return Ok(()) };
    if let Some(p) = blob.parts.iter_mut().find(|p| p.ai == ai && p.delta != emptied()) {
        p.delta = emptied();
    }
    leftover::put(tx, &a.tid, &a.ak, id, ai, &l)?;
    tx.core.touch();
    // node-sync forgets the blobs holding it (`Engine::spent_copy`)
    rewrite_stored(tx, id, |b| empty_slot(b, ai))?;
    Ok(())
}

/// Whether snapshot part `part` (aspect `ai` of waiting commit `id`, header `h`) may carry a
/// copy of a write its aspect's gone list names (`strip_carried_waiting` strips it then): read by
/// the pend verdict (`apply::pend`), which a list moving judges again.
pub(crate) fn carries_gone(j: &mut Judge<'_, '_>, id: &CommitId, part: &osis_commit::Part, h: &Header, ai: usize) -> bool {
    let Some(a) = h.aspects.get(ai).filter(|_| h.kind.is_compaction() && part.delta != emptied()) else { return false };
    let list = j.st().ix.gone.copy_of(&(a.tid, a.ak.clone()));
    if list.members().is_empty() {
        return false;
    }
    let bound = osis_base::memo::Memo::get_in(j, |j| &j.st().waiting_carried, &(*id, ai), |j| {
        let _ = j.st().ix.pending.get(id);
        bound(j, id, part, h, ai)
    });
    bound.is_ok_and(|b| b.is_some_and(|b| b.meets(list.members())))
}

/// What snapshot part `part` (aspect `ai` of commit `id`, header `h`) carries (`Carried`);
/// `None` when it is no snapshot it can join, `Err` when it cannot be read yet.
fn bound(j: &mut Judge<'_, '_>, id: &CommitId, part: &osis_commit::Part, h: &Header, ai: usize) -> std::result::Result<Option<super::snapshot::Carried>, ()> {
    let Some(a) = h.aspects.get(ai) else { return Ok(None) };
    let Some(dedup) = j.st().dedup(&a.tid) else { return Err(()) };
    let Some(Decoded::Snapshot(snap)) = verify_waiting(j, id, part, h, &dedup)? else { return Ok(None) };
    let mut c = super::snapshot::Carried::default();
    c.add(&snap.fragment);
    Ok(Some(c))
}

/// Snapshot part `part` (aspect `ai` of commit `id`, header `h`) stripped of the copies its
/// aspect's gone list names, as its leftover; `None` when it carries none (or is no
/// snapshot), `Err` when it cannot be read yet (its thing's record, a page away; parked).
fn carried(tx: &mut Tx<'_>, id: &CommitId, part: &osis_commit::Part, h: &Header, ai: usize) -> std::result::Result<Option<leftover::Leftover>, ()> {
    let Some(a) = h.aspects.get(ai) else { return Ok(None) };
    let list = tx.core.ix.gone.copy_of(&(a.tid, a.ak.clone()));
    if list.members().is_empty() {
        return Ok(None);
    }
    let Some(dedup) = tx.core.dedup(&a.tid) else { return Err(()) };
    let Some(Decoded::Snapshot(snap)) = verify_waiting(&mut Judge::of(tx), id, part, h, &dedup)? else { return Ok(None) };
    let mut f = snap.fragment.clone();
    let taken = super::strip_taking(&list.members(), &mut f);
    if f == snap.fragment {
        return Ok(None);
    }
    Ok(Some(leftover::Leftover { fragment: f, gives: Some((snap.frontiers, snap.absorbed.into_iter().collect(), snap.facts)), taken }))
}

/// The stored pending copy of `id`, if any, edited by `edit` and stored again where it says it
/// changed anything, shredded, in its class (a memory commit's in memory, whichever transaction
/// runs this). Its header, and whether it changed.
fn rewrite_stored(tx: &mut Tx<'_>, id: &CommitId, edit: impl FnOnce(&mut osis_commit::CommitBlob) -> bool) -> Result<Option<(Header, bool)>> {
    if !tx.core.ix.pending.contains_key(id) {
        return Ok(None);
    }
    let Some(osis_store::Pending { kind, verdict, received, bytes }) = tx.txn.get_pending(id)? else { return Ok(None) };
    let Ok(mut b) = osis_commit::CommitBlob::decode_stored(&bytes) else { return Ok(None) };
    let changed = edit(&mut b);
    if changed {
        crate::sync::bodies::unseal_pending(tx, id, Some(&b))?;
        tx.in_class(b.header.ephemeral.is_some(), |tx| {
            tx.txn.remove_pending(id, Shred::Yes)?;
            // its signatures unchanged: their verdict stays
            Ok(tx.txn.put_pending(id, kind, verdict, received, &b.encode())?)
        })?;
    }
    Ok(Some((b.header, changed)))
}

/// Empties slot `ai` of a stored pending copy (`emptied`).
fn empty_slot(b: &mut osis_commit::CommitBlob, ai: usize) -> bool {
    for p in b.parts.iter_mut().filter(|p| p.ai == ai) {
        p.delta = emptied();
    }
    true
}

/// Takes slot `ai` out of a stored pending copy: whether it held one.
fn take_slot(b: &mut osis_commit::CommitBlob, ai: usize) -> bool {
    let n = b.parts.len();
    b.parts.retain(|p| p.ai != ai);
    b.parts.len() != n
}

/// Part `part` of commit `id` (header `h`) checked and decoded as `apply::examine` would, `Err`
/// when it cannot be read yet (a page away; parked: this build cannot read it), `Ok(None)` when bad.
pub(crate) fn verify_waiting(j: &mut Judge<'_, '_>, id: &CommitId, part: &osis_commit::Part, h: &Header, dedup: &osis_crypto::Secret32) -> std::result::Result<Option<Decoded>, ()> {
    osis_base::costs::count("waiting snapshot: decoded", 1);
    let mut interner = osis_crdt::Interner::new();
    let mut blobs = j.blobs();
    let mut paged = osis_blob::BlobReader::judging(dedup, h, &mut blobs);
    let reader: &mut dyn osis_crdt::PageSource = &mut paged;
    match osis_commit::verify_part(h, id, part, dedup, &mut interner, Some(reader)) {
        Ok(d) => Ok(Some(d)),
        Err(e) if crate::apply::is_missing_page(&e) || osis_base::Classified::class(&e) == osis_base::ErrorClass::Parked => Err(()),
        Err(_) => Ok(None),
    }
}

/// The part of aspect `ai` of pending commit `id` (in `blob`, header `h`) that a held purge
/// request names: gone from now on (spec/history.md §8). It is checked and decoded as
/// `apply::examine` would, its writes removed (spec/crdt.md §4.7) and the result joined into the
/// part's leftover (`records::LEFTOVER`); its slot in `blob` and the stored copy holds an empty
/// delta (`emptied`). `examine` joins the leftover in its place, and `stripped_joined` holds the
/// part as it once joined, as a purge holds an applied part. A waiting part of an applied commit
/// left with no write has nothing to join, as a held one is nothing (`make_leftover`). A part of
/// a pending commit pends with it whatever is left (a purge never makes a commit judgeable: a
/// minting on a destroyed thing keeps its commit pending, spec/history.md §11 Destruction). One
/// with a page away, or parked (this build cannot read it), cannot be decoded. Either goes, as a
/// part missing when purged, which reads as one held and removed (its writes have no effect). One with its thing's record away cannot occur: no right can stand without
/// it (`holds_right`), spec/history.md §8 states the limit. A bad one is `examine`'s. A snapshot
/// has no writes of its own: kept whole, dropped once applied (`purge_one`).
fn strip_purged(tx: &mut Tx<'_>, id: &CommitId, blob: &mut osis_commit::CommitBlob, h: &Header, ai: usize) -> Result<()> {
    let o = super::writes_of(h, id, ai);
    if o.is_empty() {
        return Ok(());
    }
    let Some(a) = h.aspects.get(ai) else { return Ok(()) };
    let Some(dedup) = tx.core.dedup(&a.tid) else { return Ok(()) };
    let Some(p) = blob.parts.iter_mut().find(|p| p.ai == ai && p.delta != emptied()) else { return Ok(()) };
    // done: stripped and emptied; else it goes (spec/history.md §8 Waiting parts; parked: spec/versioning.md §2)
    let done = match verify_waiting(&mut Judge::of(tx), id, p, h, &dedup) {
        Ok(Some(Decoded::Delta(mut d))) => {
            d.fragment.remove_gone(&|x| o.iter().any(|y| y.owns(x)));
            let mut kept = leftover::get(tx, &a.tid, &a.ak, id, ai)?.map(|l| l.fragment).unwrap_or_default();
            kept.join(d.fragment);
            if kept.is_empty() && tx.core.ix.commits.contains_key(id) {
                false
            } else {
                p.delta = emptied();
                leftover::put(tx, &a.tid, &a.ak, id, ai, &leftover::Leftover { fragment: kept, gives: None, taken: Vec::new() })?;
                true
            }
        }
        Err(()) => false,
        Ok(_) => return Ok(()),
    };
    if !done {
        blob.parts.retain(|p| p.ai != ai);
    }
    tx.core.touch();
    // node-sync forgets the blobs holding it (`Engine::spent_copy`)
    rewrite_stored(tx, id, |b| if done { empty_slot(b, ai) } else { take_slot(b, ai) })?;
    Ok(())
}

/// What the slot of a part gone holds in the pending copy (`strip_purged`): an empty
/// delta, which never hashes to a header entry.
pub(crate) fn emptied() -> Vec<u8> {
    osis_base::encode(&osis_base::Value::List(Vec::new()))
}

/// Whether part `ai` of commit `id`, whose stored pending copy is `pending`, is gone
/// while it waits (`strip_purged`): its slot there emptied, its leftover kept, the part not joined
/// (`Hold::Leftover`). The emptied slot tells it from a leftover set aside at a fall for a missing
/// part of the applied commit (`unstrip`), which no copy of the part replaces until one joins.
pub(crate) fn waiting_stripped(tx: &mut Tx<'_>, pending: &osis_commit::CommitBlob, id: &CommitId, ai: usize) -> Result<bool> {
    if tx.core.ix.commits.get(id).is_some_and(|m| m.stripped(ai)) || !pending.parts.iter().any(|p| p.ai == ai && p.delta == emptied()) {
        return Ok(false);
    }
    let Some(a) = pending.header.aspects.get(ai) else { return Ok(false) };
    leftover::has(tx, &a.tid, &a.ak, id, ai)
}

/// Forgets the leftover kept for waiting part `ai` of commit `id` (header `h`) not yet applied.
/// An applied commit's goes only when a copy joins whole (`forget_joined_leftovers`): a stripped
/// part's is its body, and a missing part's (set aside at its purge's fall, or what a waiting part
/// was stripped to) is adopted when the part is gone again (`make_leftover`), at expiry
/// as on a rise, as at a node that held the part throughout.
fn forget_waiting_leftover(tx: &mut Tx<'_>, h: &Header, id: &CommitId, ai: usize) -> Result<()> {
    if tx.core.ix.commits.contains_key(id) {
        return Ok(());
    }
    let Some(a) = h.aspects.get(ai) else { return Ok(()) };
    leftover::remove(tx, &a.tid, &a.ak, id, ai)
}

/// Forgets the leftovers kept for parts `ais` of commit `id` (header `h`) that just joined whole
/// (a waiting part's, or one set aside at its purge's fall).
pub(crate) fn forget_joined_leftovers(tx: &mut Tx<'_>, h: &Header, id: &CommitId, ais: &BTreeSet<usize>) -> Result<()> {
    for ai in ais {
        if tx.core.ix.commits.get(id).is_some_and(|m| m.stripped(*ai)) {
            continue;
        }
        if let Some(a) = h.aspects.get(*ai) {
            leftover::remove(tx, &a.tid, &a.ak, id, *ai)?;
        }
    }
    Ok(())
}

/// Forgets every leftover kept for the parts of commit `id` not yet applied (`forget_waiting_leftover`):
/// the things its header writes on, none where no header is known.
pub(crate) fn forget_waiting_leftovers(tx: &mut Tx<'_>, id: &CommitId) -> Result<Vec<Tid>> {
    let h = match tx.core.ix.commits.get(id) {
        Some(m) => (*m.header).clone(),
        None => match tx.txn.get_pending(id)?.and_then(|p| osis_commit::CommitBlob::decode_stored(&p.bytes).ok()) {
            Some(b) => b.header,
            None => return Ok(Vec::new()),
        },
    };
    for ai in 0..h.aspects.len() {
        forget_waiting_leftover(tx, &h, id, ai)?;
    }
    Ok(h.aspects.iter().map(|a| a.tid).collect())
}

/// The parts of commit `id` just joined from their leftovers (`strip_purged`: aspect, fragment):
/// gone as a purge leaves an applied part, the leftover their body. One no held request drops
/// now (a purge that fell while it waited) has its aspect's purges judged again (`rejudge_purges`).
pub(crate) fn stripped_joined(tx: &mut Tx<'_>, id: &CommitId, joined: &[(usize, Decoded)], changed: &mut BTreeSet<(Tid, Ak)>) -> Result<()> {
    let ais: BTreeSet<usize> = joined.iter().map(|x| x.0).collect();
    for ai in ais {
        let kept: Vec<Fragment> = joined.iter().filter(|x| x.0 == ai).map(|x| x.1.fragment().clone()).collect();
        let Some(h) = tx.core.ix.commits.get(id).map(|m| m.header.clone()) else { continue };
        // a snapshot stripped of carried copies (`strip_carried_waiting`) is held as that leftover
        if let Some((_, Decoded::Snapshot(snap))) = joined.iter().find(|x| x.0 == ai) {
            let gives = Some((snap.frontiers.clone(), snap.absorbed.iter().map(|(c, t)| (*c, *t)).collect(), snap.facts.clone()));
            super::hold_carrier(tx, id, ai, snap.fragment.clone(), gives)?;
            if let Some(a) = h.aspects.get(ai) {
                changed.insert((a.tid, a.ak.clone()));
            }
            continue;
        }
        let own = writes_of(&h, id, ai);
        if let Some(k) = make_leftover(tx, id, ai, &own, &kept, false)? {
            changed.insert(k);
        }
        if let Some(a) = h.aspects.get(ai)
            && !known_purged(&mut Judge::of(tx), &h, id, ai)?
        {
            super::rejudge_purges(tx, &a.tid, &a.ak, changed)?;
        }
    }
    Ok(())
}

/// Parts `ais` of commit `id`'s stored pending copy go, as never received, with the leftovers
/// they kept (`apply::unreceive_outside`): what is left of the copy, `None` when none is stored.
pub(crate) fn take_parts(tx: &mut Tx<'_>, id: &CommitId, ais: &BTreeSet<usize>) -> Result<Option<osis_commit::CommitBlob>> {
    let Some((h, _)) = rewrite_stored(tx, id, |b| {
        let n = b.parts.len();
        b.parts.retain(|p| !ais.contains(&p.ai));
        b.parts.len() != n
    })?
    else {
        return Ok(None);
    };
    for ai in ais {
        forget_waiting_leftover(tx, &h, id, *ai)?;
        if let Some(a) = h.aspects.get(*ai) {
            tx.core.unreceived_on(&a.tid);
        }
    }
    Ok(tx.txn.get_pending(id)?.and_then(|p| osis_commit::CommitBlob::decode_stored(&p.bytes).ok()))
}

/// Part `ai` of the stored pending copy of `c` (waiting or parked), if any, goes (`pending_drops`,
/// `hold_gone`); sync then forgets the blobs holding it.
pub(super) fn strip_pending(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<()> {
    let Some((h, taken)) = rewrite_stored(tx, c, |b| take_slot(b, ai))? else { return Ok(()) };
    forget_waiting_leftover(tx, &h, c, ai)?;
    if !taken {
        return Ok(());
    }
    tx.core.touch();
    Ok(())
}
