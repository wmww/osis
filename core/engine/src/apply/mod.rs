//! Receiving commits (spec/commits.md §4; spec/versioning.md §2; spec/crdt.md §2.2): decode,
//! verify, dedup by commit ID, pending reasons and parking, re-examination, apply in one
//! store transaction (role before content), late deltas of applied commits. Loading the
//! engine's indexes from the store lives here too, since it replays what apply records.

pub(crate) mod atomic;
pub mod carriers;
pub(crate) mod copies;
pub(crate) mod unindex;
pub(crate) mod memory;
pub(crate) mod walks;
mod waits;
pub(crate) mod pend;
pub mod keys;
pub(crate) mod receipt;
pub(crate) mod validity;
pub(crate) mod paths;

#[cfg(test)]
mod tests_validity;
#[cfg(test)]
mod tests_addenda;
#[cfg(test)]
mod oracle;
#[cfg(test)]
mod tests_paged;
#[cfg(test)]
mod tests_steps;
#[cfg(test)]
mod tests_failed_writes;
#[cfg(test)]
mod tests_faults;

pub(crate) use unindex::{settle_forgotten, unindex_commit, unindex_unreceived, unjudge_part};
pub use pend::Await;
pub(crate) use waits::{awaited, awaits_record, loose_table, set_pending, Loose, LooseTable};
pub(crate) use waits::Waits;
#[cfg(debug_assertions)]
pub(crate) use atomic::{check_rebuilt, check_states};
pub(crate) use atomic::{apply_verified, carries_any, state_holds_any, each_held_valid_piece, forget_snapshot, index_commit, note_carried, ingest_secrets_keys, observe_state, rebuild, rejudged, remove_in_place, run_batched, shred_covered, remove_gone_writes};
#[cfg(debug_assertions)]
pub(crate) use atomic::joined_without;

use crate::engine::reads::Reads;
use crate::engine::blobs::TxBlobs;
use crate::engine::{Engine, Meta, Step, Tx, decode_commit_record, records};
use crate::error::{Error, Result};
use crate::events::Origin;
use crate::events::notices::Note;
use osis_schema::core_types::Refusal;
use osis_commit::{CommitBlob, Decoded, Header, Kind, delta_ctx, verify_part};
use osis_base::format::MAX_DRIFT_MS;
use osis_base::{BlobId, ChainStep, Classified, CommitId, CreationRecord, ErrorClass, Tid, Value, Time};
use osis_crdt::Interner;
use osis_crypto::{VerifyingKey, dedup_secret};
use osis_blob::BlobReader;
use osis_store::{PendingKind, Shred};
use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Why a commit is pending (spec/commits.md §4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Unjudgeable: the record of the author or of a thing on a record chain is missing, or nothing
    /// leads from the author to the thing.
    MissingChain(Tid),
    /// Unjudgeable: the record of a thing whose part it holds, or of its purge author, is unknown.
    UnknownCreated(Tid),
    /// Unjudgeable: a content part on a thing the node does not hold whole (outside the node
    /// closure, spec/commits.md §4 Outside the node closure), until it enters.
    Outside(Tid),
    /// A part waits: the write epoch its header names for its thing is not taken in for writes
    /// (spec/keys.md §9), until it is (spec/commits.md §4 Apply). The thing and that epoch.
    Epoch(Tid, osis_crypto::Epoch),
    /// `ts` more than `MAX_DRIFT` ahead of the wall clock.
    Drift,
    /// A page of a paged delta or a blob of a linked header list has not arrived.
    WaitBlobs,
    /// Parked: part of it is not interpretable by this build (spec/versioning.md §2).
    Parked,
    /// Stored pending; not examined since the node opened.
    Unexamined,
    /// Set aside: applying it failed for a fault of this node (`Error::is_fault`: a broken
    /// invariant of this build), never a judgment of the commit; examined again at the next open
    /// (`set_aside`).
    Fault,
}

/// What `ingest` did with a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ingested {
    Applied(CommitId),
    /// Already held (nothing new in it).
    Duplicate(CommitId),
    /// Kept pending: the commit, or parts of an applied one (`Engine::pends`).
    Pending(CommitId, Reason),
    /// Kept as bytes: this build cannot interpret part of it (spec/versioning.md §2).
    Parked(CommitId),
}

// one per examined commit, moved straight into a match
#[allow(clippy::large_enum_variant)]
pub(crate) enum Exam {
    /// `Parts::waiting`: the parts that wait alone, taken out of the blob.
    Ready(Parts),
    /// The commit itself waits (its header lists, its epoch, drift): never for its parts.
    Pending(Reason),
    /// The commit, or every held part of it, cannot be judged yet: it pends whole, its verdict
    /// naming what each part awaits (`pend`).
    Awaits(Reason),
}

/// Parts of an examined commit that wait alone (`examine`): the first reason, the others, and which.
#[derive(Default)]
struct Aside {
    reason: Option<Reason>,
    others: Vec<Reason>,
    keys: BTreeSet<usize>,
}

impl Aside {
    /// `keys` wait for `r`.
    fn add(&mut self, r: Reason, keys: impl IntoIterator<Item = usize>) {
        let before = self.keys.len();
        self.keys.extend(keys);
        if self.keys.len() > before {
            match &self.reason {
                None => self.reason = Some(r),
                Some(x) if *x != r && !self.others.contains(&r) => self.others.push(r),
                Some(_) => {}
            }
        }
    }
}

/// Parts `examine` set aside: stored pending under the commit's ID while the rest apply.
pub(crate) struct Waiting {
    pub parts: Vec<osis_commit::Part>,
    /// The entry keys of the things only these parts are on (`CommitBlob::keys`).
    pub keys: BTreeMap<usize, [u8; 32]>,
    pub reason: Reason,
    /// Any other reason.
    pub others: Vec<Reason>,
}

/// A part `examine` checked and keeps no content of: apply streams it again, one page at a
/// time (issues/paged-state-loaded-whole.md).
pub(crate) struct Streamed {
    pub ai: usize,
    /// Its thing's dedup secret (its hash, its pages' keys).
    pub dedup: osis_crypto::Secret32,
    /// A snapshot's frontiers and `Absorbed`.
    pub gives: Option<crate::engine::Gives>,
}

/// A commit's decoded parts, with what is read of them, each read once on first ask: each
/// `keys.0` part's keysets (`keys::KeysBody`) and perm's reading of its `roles.0` parts
/// (`validity::PermParts`, also its record's `node/perm` row). A part may come as several
/// deltas (pages of one rotation): each entry is read alone.
pub(crate) struct PartsRead<'a> {
    h: &'a Header,
    parts: &'a [(usize, Decoded)],
    keys: Cow<'a, [OnceCell<keys::KeysBody>]>,
    perm: OnceCell<validity::PermParts>,
}

impl<'a> PartsRead<'a> {
    pub(crate) fn of(h: &'a Header, parts: &'a [(usize, Decoded)]) -> Self {
        PartsRead { h, parts, keys: parts.iter().map(|_| OnceCell::new()).collect(), perm: OnceCell::new() }
    }

    /// The first `n` parts, sharing what is read of their `keys.0` parts.
    pub(crate) fn first(&self, n: usize) -> PartsRead<'_> {
        PartsRead { h: self.h, parts: self.parts.get(..n).unwrap_or(self.parts), keys: Cow::Borrowed(self.keys.get(..n).unwrap_or(&self.keys)), perm: OnceCell::new() }
    }

    /// The parts: part index and decoded delta or snapshot.
    pub(crate) fn all(&self) -> &'a [(usize, Decoded)] {
        self.parts
    }

    /// Entry `i` of the parts read, if it is a `keys.0` part.
    pub(crate) fn keys(&self, i: usize) -> Option<&keys::KeysBody> {
        let (ai, d) = self.parts.get(i)?;
        if !self.h.aspects.get(*ai).is_some_and(|a| a.ak.as_str() == "keys.0") {
            return None;
        }
        Some(self.keys.get(i)?.get_or_init(|| keys::KeysBody::of(d.fragment())))
    }

    /// What perm's adaptation reads of the `roles.0` parts.
    pub(crate) fn perm(&self) -> &validity::PermParts {
        self.perm.get_or_init(|| validity::PermParts::of(self.h, self.parts))
    }
}

/// A commit's examined parts. Those of role-class aspects, `created.0` and `addenda.0` are
/// decoded whole: their readers (perm's grants, rotations, creation records, the addenda index)
/// read them whole, and they hold rosters of thousands, or a frontier's worth of commit IDs, not
/// millions of elements; the rest are streamed.
pub(crate) struct Parts {
    /// The commit's signature, checked (`signature`).
    pub signed: osis_commit::Signed,
    pub whole: Vec<(usize, Decoded)>,
    pub streamed: Vec<Streamed>,
    /// Held parts that wait alone (spec/commits.md §4): for pages, parked, or unjudgeable.
    pub waiting: Option<Waiting>,
    /// Why the first part judged bad was (`examine`): dropped alone, or for a commit this node
    /// writes a refusal.
    pub bad: Option<Error>,
    /// Aspects of the parts in `whole` gone while they waited
    /// (`retention::strip_purged`): held so once joined (`retention::stripped_joined`).
    pub stripped: Vec<usize>,
}

impl Parts {
    /// The parts joined from stripped deltas (`stripped`): aspect and part.
    pub(crate) fn stripped_joined(&self) -> Vec<(usize, Decoded)> {
        self.whole.iter().filter(|x| self.stripped.contains(&x.0)).cloned().collect()
    }

    /// Whether a part of aspect `ai` is held.
    pub(crate) fn has(&self, ai: usize) -> bool {
        self.whole.iter().any(|p| p.0 == ai) || self.streamed.iter().any(|p| p.ai == ai)
    }
    /// The aspects with a part.
    pub(crate) fn ais(&self) -> BTreeSet<usize> {
        self.whole.iter().map(|p| p.0).chain(self.streamed.iter().map(|p| p.ai)).collect()
    }
}

/// Whether a content commit of the memory class (`memory`) or the durable one may carry `ak`,
/// alike at every node (spec/commits.md §2): its `+` marker is the class, and an ephemeral
/// signal is in neither (it travels in a relay-only commit, spec/sync-compaction.md §2). A part on an
/// aspect of another class is never applied, by anyone.
pub(crate) fn fits_class(ak: &osis_base::Ak, memory: bool) -> bool {
    ak.ephemeral() == memory && !(memory && ak.signal())
}

/// `fits_class` for a received part's header entry `a`; a signal's part is in no compaction
/// snapshot; `replaces` only on a durable signal's part of a durable commit (spec/commits.md §2,
/// spec/history.md §7 Signals).
fn fits_part(a: &osis_commit::AspectEntry, memory: bool, snapshot: bool) -> bool {
    fits_class(&a.ak, memory) && !(a.ak.signal() && snapshot) && (a.replaces.is_none() || (!memory && !snapshot && crate::engine::edits::durable_signal(&a.ak)))
}

/// Commit ID of a blob whose header this build cannot decode: BLAKE3 of the header value.
fn raw_id(bytes: &[u8]) -> Result<CommitId> {
    let lim = osis_base::Limits::new(osis_base::format::MAX_OBJECT_DEPTH, bytes.len());
    let v = osis_base::decode(bytes, &lim).map_err(|_| Error::BadInput("commit blob"))?;
    let Value::List(items) = v else { return Err(Error::BadInput("commit blob")) };
    let h = items.first().ok_or(Error::BadInput("commit blob"))?;
    Ok(CommitId(osis_base::hash::hash(&osis_base::encode(h))))
}

pub(crate) fn is_missing_page(e: &osis_commit::Error) -> bool {
    matches!(e, osis_commit::Error::Delta(osis_crdt::Error::Page(osis_crdt::PageError::Missing)) | osis_commit::Error::Missing)
}

/// The creation record a durable `created.0` part `p` mints, decoded without a hash check (the part
/// is verified later under the record's own dedup secret): a record hashes to its tid, so no relay
/// can forge one.
fn minted_record(h: &Header, id: &CommitId, p: &osis_commit::Part, tid: &Tid, interner: &mut Interner) -> Result<CreationRecord> {
    let cx = delta_ctx(h, id, p.ai, interner)?;
    let d = osis_crdt::decode_delta(&p.delta, &cx, interner, None)?;
    let v = d.fragment.read().ok_or(Error::BadInput("empty created.0"))?;
    let rec = CreationRecord::from_value(&v).ok_or(Error::BadInput("created.0 is not a creation record"))?;
    if rec.tid() != *tid {
        return Err(Error::BadInput("created.0 does not hash to its tid"));
    }
    if !crate::engine::write::is_minting(&d.fragment, &rec) {
        return Err(Error::BadInput("created.0 is not one minting of its record"));
    }
    // a minting never extends a thing: its commit ends with the record (spec/history.md §11 Destruction)
    if rec.expires() != h.expires {
        return Err(Error::BadInput("created.0 in a commit not expiring with its record"));
    }
    Ok(rec)
}

/// Creation records a durable commit carries on `created.0` (`minted_record`; a part giving none
/// gives nothing here, and is judged alone in `examine` once it can be). An ephemeral one carries
/// none (spec/commits.md §2).
pub(crate) fn carried_records(h: &Header, blob: &CommitBlob, id: &CommitId) -> BTreeMap<Tid, CreationRecord> {
    let mut out = BTreeMap::new();
    if h.ephemeral.is_some() {
        return out;
    }
    let mut interner = Interner::new();
    for p in &blob.parts {
        let Some(a) = h.aspects.get(p.ai) else { continue };
        if a.ak.as_str() != osis_commit::retention::CREATED {
            continue;
        }
        if let Ok(rec) = minted_record(h, id, p, &a.tid, &mut interner) {
            out.insert(a.tid, rec);
        }
    }
    out
}

/// The key a commit with header `h` is signed by, its author's record `author` (spec/wire.md §4
/// field 1): the key the header names (its second form), else the record's. Bad input, the
/// commit invalid whole at every reader alike: a second form naming the record's own key, or a
/// first form on a thing whose record holds none.
///
/// Invariant: the one source of a commit's key. Its signature is checked under this key and
/// the walk rests the commit on this key's hop (`validity::signing_key`), so the key a part's
/// role is judged by is exactly the key its signature verified with. Who writes each input: the
/// header is the commit's sender's (a forged second form names a key it holds no signature
/// of, and fails the check); the record is fixed by the author's tid.
pub(crate) fn commit_key(h: &Header, author: &CreationRecord) -> Result<VerifyingKey> {
    Ok(VerifyingKey::from_slice(&named_key(h.key, author)?.0)?)
}

/// `commit_key` of a header naming `named` (`None`: the first form).
fn named_key(named: Option<osis_base::SignKey>, author: &CreationRecord) -> Result<osis_base::SignKey> {
    Ok(match (named, author.key()) {
        (Some(k), Some(r)) if k == r => return Err(Error::BadInput("an author field's second form naming its record's key")),
        (Some(k), _) => k,
        (None, Some(r)) => r,
        (None, None) => return Err(Error::BadInput("an author field's first form on a thing whose record holds no key")),
    })
}

/// Whether `sigs` are commit `id`'s signatures under `key` (spec/crypto.md §2): their verdict, or
/// `None`. The one door to a commit's signature check, so a node checks each commit's once.
///
/// Invariant: a commit is treated as verified only if these exact signature bytes verified under
/// this exact key. A verdict (`osis_commit::Signed`) is a hash of the key, the signed digest and
/// the signature, made only by a check, by its writer, or kept with the commit: the held commit's
/// (`Meta::signed`, the verdict on the signatures its record holds) and `known` (one this
/// ingest already reached, or the author's own) answer only when they are the verdict on exactly
/// these bytes and key; a copy with other signature bytes, or a key resolved otherwise since
/// (another record or epoch key for its author), is checked anew.
pub(crate) fn signature(core: &crate::engine::Core, id: &CommitId, sigs: &osis_commit::Sigs, key: &VerifyingKey, known: Option<osis_commit::Signed>) -> Option<osis_commit::Signed> {
    // the held verdict only spares the check, its answer is the check's: read unrecorded, so no
    // memo asking moves with the commit's meta
    let held = osis_base::memo::unrecorded(|| core.ix.commits.get(id).map(|m| m.signed()));
    if let Some(s) = known.into_iter().chain(held).find(|s| s.vouches(id, sigs, key)) {
        return Some(s);
    }
    osis_commit::verify_signature(id, sigs, key).ok()
}

/// Whether `blob`'s signature is by its key (`commit_key`), the author's record from `record`,
/// `known` a verdict kept for it (`signature`): `None` when that cannot be told yet (no record).
pub(crate) fn signed_by_author(core: &crate::engine::Core, blob: &CommitBlob, id: &CommitId, record: Option<&CreationRecord>, known: Option<osis_commit::Signed>) -> Option<bool> {
    match commit_key(&blob.header, record?) {
        Ok(vk) => Some(signature(core, id, &blob.sigs, &vk, known).is_some()),
        Err(_) => Some(false),
    }
}

/// The verdict a stored pending copy keeps on its signatures (`pend`): this node's own.
pub(crate) fn kept_verdict(p: &osis_store::Pending) -> Option<osis_commit::Signed> {
    p.verdict.map(osis_commit::Signed::from_kept)
}

/// `signature` of `blob`, bad input when it fails.
fn check_signature(tx: &mut Tx<'_>, blob: &CommitBlob, id: &CommitId, vk: &VerifyingKey, known: Option<osis_commit::Signed>) -> Result<osis_commit::Signed> {
    let _s = osis_base::costs::span("examine: signature");
    let Some(s) = signature(tx.core, id, &blob.sigs, vk, known) else {
        return Err(osis_commit::Error::BadSignature.into());
    };
    Ok(s)
}

/// The stored bytes of pending commit `id`, decoded: `None` when they are gone (it pends no
/// more) or still unreadable by this build. A parked row may hold the bytes as received
/// (`park`): decoded as a peer's, checked canonical, before anything applies from them.
fn read_pending(tx: &mut Tx<'_>, id: &CommitId) -> Result<Option<CommitBlob>> {
    let _s = osis_base::costs::span("settle outside: read pending");
    expire_stored(tx, id)?;
    let Some(p) = tx.txn.get_pending(id)? else {
        set_pending(tx, id, None);
        return Ok(None);
    };
    Ok(decode_pending(&p))
}

/// A stored pending row decoded (`read_pending`): a parked row's bytes as a peer's, any other's as
/// this node stores them; `None` when this build cannot read them.
pub(crate) fn decode_pending(p: &osis_store::Pending) -> Option<CommitBlob> {
    let decode = if p.kind == PendingKind::Parked { CommitBlob::decode } else { CommitBlob::decode_stored };
    decode(&p.bytes).ok()
}

/// Notes what entered the node closure as seen (`entering`): the pend table judges what it
/// moved.
fn take_entered(tx: &mut Tx<'_>) {
    match tx.core.entered.as_mut() {
        Some(f) => drop(f.added()),
        None => tx.core.entered = Some(tx.core.ix.closure.read_feed()),
    }
}

/// The pend table's acts in this transaction (`pend`): each stored copy whose verdict differs
/// from what its last examination found is examined again, each as one step, so what waits for
/// a thing entering the node closure joins as it enters (spec/commits.md §4 Outside the node
/// closure), and what a clock bound, a record or a drop moved joins in the transaction that
/// moved it. How many were examined. None in a transaction taking one unit alone
/// (`Core::alone`): they stay given for the next.
pub(crate) fn take_due(tx: &mut Tx<'_>) -> Result<usize> {
    take_entered(tx);
    if tx.core.alone {
        return Ok(0);
    }
    let ids = pend::due(tx);
    if ids.is_empty() {
        return Ok(0);
    }
    round(tx, &ids, &walks::Arrived::default(), &BTreeSet::new())?;
    Ok(ids.len())
}

/// Whether a member entered the node closure since `take_entered` last looked (its feed, read
/// without moving it) and is a member still: one a failed step's rollback took out again is not,
/// so a write that fails and stays due brings no other round. O(what was logged since).
pub(crate) fn entering(tx: &Tx<'_>) -> bool {
    let cl = &tx.core.ix.closure;
    tx.core.entered.as_ref().is_some_and(|f| f.clone().added().iter().any(|t| cl.reads_now(t)))
}

/// The parts waiting for `t` to enter the node closure count as never received: `t` went whole
/// (`unreceive_on`).
pub(crate) fn unreceive_outside(tx: &mut Tx<'_>, t: &Tid) -> Result<()> {
    let ids: Vec<CommitId> = tx.core.ix.awaits.get(&Await::Enters(*t)).into_iter().flatten().copied().collect();
    for id in ids {
        unreceive_on(tx, &id, |x| x == t)?;
    }
    Ok(())
}

/// The waiting parts of commit `id` on the things `on` takes count as never received (nothing
/// carries them, spec/commits.md §4 Pending storage, or their thing went whole). Each leaves the
/// commit's stored copy; a copy left with no part goes, as does a commit nothing of which
/// applied; one with other parts waiting is examined again.
pub(crate) fn unreceive_on(tx: &mut Tx<'_>, id: &CommitId, on: impl Fn(&Tid) -> bool) -> Result<()> {
    let Some(mut b) = read_pending(tx, id)? else { return Ok(()) };
    let things: Vec<Tid> = match tx.core.ix.commits.get(id).map(|m| m.view.aspects.iter().map(|a| a.tid).collect()) {
        Some(things) => things,
        None if resolve_held(&mut crate::engine::judge::Judge::of(tx), &mut b.header) => b.header.aspects.iter().map(|a| a.tid).collect(),
        None => return Ok(()),
    };
    let ais: BTreeSet<usize> = b.parts.iter().map(|p| p.ai).filter(|ai| things.get(*ai).is_some_and(&on)).collect();
    let Some(rest) = crate::retention::take_parts(tx, id, &ais)? else { return Ok(()) };
    tx.core.touch();
    if rest.parts.is_empty() {
        drop_pending(tx, id)?;
        return Ok(());
    }
    tx.core.waits.examined += 1;
    retry_pending(tx, *id, rest)?;
    Ok(())
}

/// Learns `records` in transaction `tx` (`Engine::learn_records`): how many were new. What
/// awaits a record pends on it and is examined when it comes (`pend::due`).
fn learn_records_in(tx: &mut Tx<'_>, records: Vec<CreationRecord>) -> Result<usize> {
    let mut n = 0;
    for r in records {
        #[cfg(test)]
        {
            tx.core.end_fault_due |= tx.core.end_fault == Some(crate::engine::EndFault::Record(r.tid()));
        }
        n += usize::from(atomic::learn_record(tx, r)?);
    }
    Ok(n)
}

/// Re-judges, inside the running transaction, every judgement letting a part in that an input moved by it
/// reads (spec/commits.md §4 Judged again), until none moves: validity and the joined
/// parts whose epoch now waits (`atomic::rejudged`, run at least once: an input moving no
/// validity may move an epoch's wait), then the stored copies whose pend verdict moved
/// (`pend::due`, as `settle_outside` takes them), each examined again as one step. A side chosen is such an input
/// (`sides::choose_in`), so one transaction leaves the node reading the side it chose.
pub(crate) fn take_in(tx: &mut Tx<'_>) -> Result<()> {
    rejudged(tx, true)?;
    let mut guard = osis_base::loop_guard::LoopGuard::new("apply::take_in (woken commits applying)");
    let pending = tx.core.ix.pending.len() as u64;
    loop {
        waits::arrivals(tx.core);
        let ids = pend::due(tx);
        let reread = std::mem::take(&mut tx.core.waits.reread_due);
        if !reread.is_empty() {
            keys::read_refused(tx, &reread)?;
        }
        if ids.is_empty() {
            return Ok(());
        }
        round(tx, &ids, &walks::Arrived::default(), &BTreeSet::new())?;
        rejudged(tx, false)?;
        guard.round(ids.len() as u64, || (pending + 2, format!("{pending} pending at the start")));
    }
}

/// A round of `Engine::settle_outside`: the walks lacking the held blobs `arrived` taken on and
/// the admitted memory commits' `trees` walked (`walks::round`), then the pending commits they
/// and `woken` name examined, role commits first. Whether one applied.
fn round(tx: &mut Tx<'_>, woken: &BTreeSet<CommitId>, arrived: &walks::Arrived, trees: &BTreeSet<CommitId>) -> Result<bool> {
    let mut ids = walks::round(tx, arrived, trees)?;
    ids.extend(woken);
    if ids.is_empty() {
        return Ok(false);
    }
    let mut blobs: Vec<(CommitId, CommitBlob)> = Vec::new();
    for id in ids {
        tx.core.waits.examined += 1;
        // no copy to read: what it stands on is recorded as such
        let Some(b) = read_pending(tx, &id)? else {
            pend::found(tx, &id);
            continue;
        };
        blobs.push((id, b));
    }
    blobs.sort_by_key(|(_, b)| (!b.header.kind.is_role(), b.header.ts));
    tx.core.touch();
    let mut progressed = false;
    for (id, b) in blobs {
        progressed |= matches!(retry_pending(tx, id, b)?, Some(Ingested::Applied(_)));
    }
    Ok(progressed)
}

/// Examines pending commit `id` (stored as `b`) again as one step: a commit refused leaves
/// nothing of its examination or apply, and bad input forgets it. `None` when it was bad.
fn retry_pending(tx: &mut Tx<'_>, id: CommitId, b: CommitBlob) -> Result<Option<Ingested>> {
    let things: Vec<Tid> = if b.header.kind.is_role() { b.header.aspects.iter().map(|a| a.tid).collect() } else { Vec::new() };
    match tx.step(Step::Commit, |tx| ingest_blob(tx, b, Origin::Remote)) {
        Ok(out) => Ok(Some(out)),
        Err(e) if e.is_store() => Err(e),
        Err(e) if e.class() == ErrorClass::BadInput => {
            drop_pending(tx, &id)?;
            keys::forget_unchecked(tx, &id)?;
            // secrets read from its boxes go unless something else reads them
            crate::rotation::touch_held(tx, things);
            tx.core.events.notify(Note::refused(Refusal::Malformed, None, Vec::new(), Some(id), e.to_string()), tx.core.mono);
            Ok(None)
        }
        // a fault, or what this build cannot read: one commit never rolls back the round beside
        // it (`set_aside`), examined again at the next open
        Err(e) => Ok(Some(set_aside(tx, &id, None, &e)?)),
    }
}

/// Whether a commit at `ts` from `origin` is parked at wall time `now` (spec/crdt.md §2.2): one
/// received (a sibling node's too) more than `MAX_DRIFT` ahead of it, until `parked_until`. One
/// this node makes never is: it is as far ahead as its HLC, which a wall clock set back must not
/// turn against it. A pending commit, or one relayed, is one received.
pub(crate) fn parked(origin: Origin, ts: osis_base::Ts, now: Time) -> bool {
    origin == Origin::Remote && ts.wall_ms().0 > now.0.saturating_add(MAX_DRIFT_MS)
}

/// Whether a received commit at `ts` is parked for drift (`parked`), the time read through the
/// memo clock up to when it joins: read alike by `examine` and the pend verdict (`pend::judge`).
pub(crate) fn drifts(core: &crate::engine::State, ts: osis_base::Ts) -> bool {
    !core.time.reached(parked_until(ts))
}

/// The wall time a commit parked at `ts` joins at (`parked`).
pub(crate) fn parked_until(ts: osis_base::Ts) -> u64 {
    ts.wall_ms().0.saturating_sub(MAX_DRIFT_MS)
}

/// Resolves the header lists of `blob` from held blobs: `false` when they wait for a blob, their
/// walk lacking one (notes/sync-facade.md, Blob waits), or a page found missing (noted,
/// `walks::wait_header`).
pub(crate) fn resolve_lists(tx: &mut Tx<'_>, blob: &mut CommitBlob, id: &CommitId, dedup: &osis_crypto::Secret32) -> Result<bool> {
    if walks::waits(&tx.core.st, id, walks::Slot::Header) {
        return Ok(false);
    }
    match blob.header.resolve(&mut TxBlobs::new(&mut tx.blobs, tx.txn.is_memory()), dedup) {
        Ok(()) => Ok(true),
        Err(e) if is_missing_page(&e) => {
            walks::wait_header(tx, id, blob)?;
            Ok(false)
        }
        Err(e) => Err(e.into()),
    }
}

/// Resolves the header lists of `h` from held blobs where its author's record and every list are
/// here, else leaves it as it was. Whether it is resolved.
pub(crate) fn resolve_held(j: &mut crate::engine::judge::Judge<'_, '_>, h: &mut Header) -> bool {
    if !h.is_resolved()
        && let Some(dedup) = j.st().dedup(&h.author)
    {
        let mut r = h.clone();
        if r.resolve(&mut j.blobs(), &dedup).is_ok() {
            *h = r;
        }
    }
    h.is_resolved()
}

/// Checks a commit and decodes its parts, or says why it waits. `known`: its signature's
/// verdict, as reached before (`signature`) and after, so a commit left pending keeps it.
///
/// Invariant (delivery-shape independence, spec/commits.md §4): what applies is a function of the
/// parts held and everything else held, never of which came first or which came together. One rule
/// gives that: the header's faults refuse the commit (every copy has the header), and each part is
/// judged by itself, from the signed header, its own bytes and held data:
/// - it does not hash to its header entry: not that part (junk from anyone). Dropped, nothing kept
///   of it: a true copy is still taken. While its header lists are not resolved the hash cannot be
///   read and the pending blob keeps the first copy of each slot, junk or not, and an unverified
///   signature likewise; the commit is named when one proves junk (`Core::redeliver`), and sync ingests the commit's other
///   entries again. So this holds at the node, not at one `Engine::ingest`.
/// - it hashes but is bad by itself (`judge_part`): the author signed garbage, and those bytes are
///   the only ones that can ever hash there, so no later copy can differ and no mark is needed. It
///   never applies and is dropped alone, judged so while its write epoch waits too (`bad_alone`).
/// - it waits (its pages, parked): alone. The commit's other parts apply, and its header with
///   none: it joins when its wait ends.
/// - it cannot be judged yet (its thing's record or chain, the author's reach): it waits alone
///   as well, parked under what it awaits; with every held part so the commit pends whole.
///
/// A wait ends as the held set grows, and a validity falling may start one again: an applied
/// commit whose every held part turns unjudgeable pends again (`atomic::pend_again`), so what
/// applies is one result for every order.
pub(crate) fn examine(tx: &mut Tx<'_>, blob: &mut CommitBlob, id: &CommitId, skip: &BTreeSet<usize>, origin: Origin, known: &mut Option<osis_commit::Signed>) -> Result<Exam> {
    // its blob waits taken on from what is held (this transaction's holds among them)
    walks::take_on(tx, id)?;
    if !blob.header.is_resolved() {
        // a held author's signature first: a false one costs no list. An author's record carried
        // by this commit waits for the lists: only the aspects say which part holds it
        if let Some(rec) = tx.core.created(&blob.header.author).cloned()
            && let Ok(vk) = commit_key(&blob.header, &rec)
        {
            *known = Some(check_signature(tx, blob, id, &vk, *known)?);
        }
        let Some(dedup) = tx.core.dedup(&blob.header.author) else { return Ok(Exam::Awaits(Reason::UnknownCreated(blob.header.author))) };
        if !resolve_lists(tx, blob, id, &dedup)? {
            return Ok(Exam::Pending(Reason::WaitBlobs));
        }
    }
    // a split commit's parts whose thing's path key no opened encryption carried, or whose entry
    // opens to a bad path, hold nothing (spec/wire.md §4 `Split`): every held part's path is known
    blob.settle_paths();
    let h = blob.header.clone();
    let carried = carried_records(&h, blob, id);
    // the record of its purge author, a member of every thing's path
    let acting = h.purge_author();
    let held: BTreeMap<Tid, CreationRecord> = h.aspects.iter().map(|a| a.tid).chain([h.author, acting]).filter_map(|t| tx.core.created(&t).map(|r| (t, r.clone()))).collect();
    let chain_rec = |t: &Tid, core: &crate::engine::State| -> Option<CreationRecord> { core.created(t).cloned().or_else(|| carried.get(t).cloned()) };
    let record = |t: &Tid| -> Option<CreationRecord> { held.get(t).cloned().or_else(|| carried.get(t).cloned()) };
    let author = match header_wait(&h, &record) {
        Ok(a) => a,
        Err(r) => return Ok(Exam::Awaits(r)),
    };
    // a part it cannot judge (its thing's record, record chain or the author's reach) waits; with
    // every held part such the commit is unjudgeable (spec/commits.md §4), found before a missing
    // epoch or a `ts` ahead names another wait
    let mut unjudged: BTreeMap<usize, Reason> = BTreeMap::new();
    // the parts whose write epoch waits here: each waits alone (`epoch_waits`)
    let mut named: BTreeMap<usize, (Tid, osis_crypto::Epoch)> = BTreeMap::new();
    let hostile = origin == Origin::Local && tx.core.skip_writer_rules;
    for (ai, a) in h.aspects.iter().enumerate() {
        if skip.contains(&ai) || blob.part(ai).is_none() {
            continue;
        }
        // a hostile writer (tests) applies its own commits whatever path they state
        let path = match blob.path(&a.tid) {
            Some(osis_commit::ThingPath::Known(p)) if !hostile => Some(p),
            _ => None,
        };
        match part_wait(tx.core, &h, id, a, path.as_ref().map(|p| (p.to(&a.tid), p.direct)), &record, &chain_rec, origin == Origin::Remote) {
            Some(Reason::Epoch(t, e)) => drop(named.insert(ai, (t, e))),
            Some(wait) => drop(unjudged.insert(ai, wait)),
            None => {}
        }
    }
    // the slots a held purge request emptied while they waited (`retention::strip_purged`; perhaps just
    // now, before the commit is first stored): the part's leftover, checked when kept, joins in
    // their place
    let emptied = crate::retention::emptied();
    let mut stripped: BTreeMap<usize, Decoded> = BTreeMap::new();
    for p in blob.parts.iter().filter(|p| p.delta == emptied) {
        if let Some(a) = h.aspects.get(p.ai)
            && let Some(l) = crate::retention::leftover::get(tx, &a.tid, &a.ak, id, p.ai)?
        {
            stripped.insert(p.ai, leftover_part(l));
        }
    }
    let stripped_ais: BTreeSet<usize> = stripped.keys().copied().collect();
    let kept = |p: &osis_commit::Part| p.delta == emptied && stripped_ais.contains(&p.ai);
    // a part that does not hash to its header entry is no part of this commit, and one on an aspect
    // of the wrong storage class is never applied: dropped
    // alone, before anything reads what is held (spec/commits.md §4)
    let fits = |a: &osis_commit::AspectEntry| fits_part(a, h.ephemeral.is_some(), h.kind.is_compaction());
    let junk: Vec<usize> = blob
        .parts
        .iter()
        .filter(|p| !kept(p))
        .filter(|p| {
            let Some(a) = h.aspects.get(p.ai) else { return true };
            !fits(a) || record(&a.tid).is_some_and(|r| osis_crypto::delta_hash(&dedup_secret(r.nonce()), &p.delta) != a.hash)
        })
        .map(|p| p.ai)
        .collect();
    // a copy holding only what does not hash is no copy of it: refused, as if it never came
    let only_junk = !blob.parts.is_empty() && junk.len() == blob.parts.len() && blob.parts.iter().any(|p| h.aspects.get(p.ai).is_none_or(fits));
    if !junk.is_empty() {
        // a slot's stored first copy, kept while it could not be checked: a true copy may be held. Not a
        // copy just come (it kept nothing out), nor a part of the wrong class (it has no true copy)
        blob.parts.retain(|p| !junk.contains(&p.ai));
        unjudged.retain(|ai, _| !junk.contains(ai));
        named.retain(|ai, _| !junk.contains(ai));
        tx.core.events.notify(Note::refused(Refusal::Malformed, Some(h.author), Vec::new(), Some(*id), "delta hash"), tx.core.mono);
    }
    if only_junk {
        return Err(Error::BadInput("delta hash"));
    }
    // the walks of parts no longer in it (junk, expired, stripped) go
    walks::keep_parts(tx.core, id, &blob.parts.iter().map(|p| p.ai).filter(|ai| !skip.contains(ai)).collect());
    let unjudgeable = unjudged.values().next().cloned().filter(|_| blob.parts.iter().all(|p| skip.contains(&p.ai) || unjudged.contains_key(&p.ai)));
    let vk = commit_key(&blob.header, &author)?;
    let signed = check_signature(tx, blob, id, &vk, *known)?;
    *known = Some(signed);
    h.validate()?;
    if let Some(r) = unjudgeable {
        return Ok(Exam::Awaits(r));
    }
    if origin == Origin::Remote && drifts(tx.core, h.ts) {
        return Ok(Exam::Pending(Reason::Drift));
    }
    let mut interner = Interner::new();
    // tests let a local writer break the writer rules, to test receivers
    let rules = !(tx.core.skip_writer_rules && h.author == tx.core.tid());
    let mut bad: Vec<usize> = Vec::new();
    let mut fault: Option<Error> = None;
    // a part waiting for its write epoch is judged bad by itself now (`bad_alone`)
    for p in blob.parts.iter().filter(|p| !skip.contains(&p.ai) && named.contains_key(&p.ai)) {
        if let Some(e) = bad_alone(tx, &h, id, p, &record, rules, &mut interner)? {
            bad.push(p.ai);
            fault.get_or_insert(e);
        }
    }
    named.retain(|ai, _| !bad.contains(ai));
    let mut aside = Aside::default();
    for (ai, (t, e)) in &named {
        aside.add(Reason::Epoch(*t, *e), [*ai]);
    }
    for (t, rec) in &carried {
        if let Some(held) = tx.core.created(t)
            && held != rec
        {
            tx.core.events.notify(Note::refused(Refusal::CollidingRecord, Some(h.author), vec![*t], Some(*id), ""), tx.core.mono);
        }
    }
    let mut out = Parts { signed, whole: Vec::new(), streamed: Vec::new(), waiting: None, bad: fault, stripped: Vec::new() };
    for p in &blob.parts {
        if skip.contains(&p.ai) || unjudged.contains_key(&p.ai) || named.contains_key(&p.ai) {
            continue;
        }
        let a = h.aspects.get(p.ai).ok_or(Error::BadInput("part index"))?;
        if kept(p) {
            if let Some(d) = stripped.remove(&p.ai) {
                out.whole.push((p.ai, d));
                out.stripped.push(p.ai);
            }
            continue;
        }
        // its pages' walk lacks a blob: it waits, not decoded again (notes/sync-facade.md, Blob
        // waits). Invariant: a part is decoded while waiting for pages only when its walk lacks
        // nothing, so filling it costs O(its pages) whatever the batching a server picks
        if walks::waits(&tx.core.st, id, walks::Slot::Part(p.ai)) {
            aside.add(Reason::WaitBlobs, [p.ai]);
            continue;
        }
        let dedup = record(&a.tid).map(|r| dedup_secret(r.nonce())).ok_or(Error::UnknownThing(a.tid))?;
        // one step: a part set aside or bad leaves nothing of its judging
        let judged = tx.step(Step::Part, |tx| judge_part(tx, &h, id, p, a, &dedup, rules, &mut interner));
        match &judged {
            Ok(Judged::Blobs) => walks::judged_waiting(tx, id, p.ai, &p.delta, h.ephemeral.is_some())?,
            _ => drop(walks::unkeep(tx.core, *id, walks::Slot::Part(p.ai))),
        }
        let wait = match judged {
            Ok(Judged::Whole(part)) => {
                out.whole.push(part);
                continue;
            }
            Ok(Judged::Streamed(s)) => {
                out.streamed.push(s);
                continue;
            }
            Ok(Judged::Blobs) => Reason::WaitBlobs,
            Err(e) if e.class() == ErrorClass::Parked => Reason::Parked,
            Err(e) if e.class() == ErrorClass::BadInput => {
                bad.push(p.ai);
                out.bad.get_or_insert(e);
                continue;
            }
            Err(e) => return Err(e),
        };
        aside.add(wait, [p.ai]);
    }
    // a grant part whose every write rests on a grant not arrived cannot be judged either
    let grants = if hostile { Vec::new() } else { grant_unreached(tx.core, &h, id, &out.whole, &chain_rec) };
    for ai in grants {
        out.whole.retain(|x| x.0 != ai);
        unjudged.insert(ai, Reason::MissingChain(h.author));
    }
    if !bad.is_empty() {
        // only bad parts beside parts of it awaiting a record (`unjudged`): unjudgeable,
        // as it would be judged with them
        if out.ais().is_empty() && aside.keys.is_empty() && unjudged.is_empty()
            && let Some(t) = tx.core.ix.pend_found.get(id).map(|f| f.stands.records()).unwrap_or_default().into_iter().find(|t| tx.core.created(t).is_none())
        {
            return Ok(Exam::Awaits(Reason::UnknownCreated(t)));
        }
        // only bad parts: refused, nothing stored
        if rules && out.ais().is_empty() && aside.keys.is_empty() && unjudged.is_empty() {
            return Err(out.bad.take().unwrap_or(Error::BadInput("a bad part")));
        }
        blob.parts.retain(|p| !bad.contains(&p.ai));
        let detail = out.bad.as_ref().map(|e| e.to_string()).unwrap_or_default();
        tx.core.events.notify(Note::refused(Refusal::Malformed, Some(h.author), Vec::new(), Some(*id), detail), tx.core.mono);
    }
    // nothing else held and a part cannot be judged: unjudgeable
    if out.ais().is_empty() && aside.keys.is_empty() && let Some(r) = unjudged.values().next().cloned() {
        return Ok(Exam::Awaits(r));
    }
    // nothing waits for a part, the header included (spec/commits.md §4): with every held part
    // waiting the commit applies as its header, the parts waiting under its ID. A part it cannot
    // judge waits so too, for what it awaits (spec/commits.md §4 Unjudgeable, Pending storage)
    for (ai, r) in unjudged {
        aside.add(r, [ai]);
    }
    if let Some(reason) = aside.reason {
        let (parts, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut blob.parts).into_iter().partition(|p| aside.keys.contains(&p.ai));
        blob.parts = rest;
        // a thing whose every held part waits keeps its entry's key with the waiting copy alone:
        // the applied record decides paths by what joins, whichever copy came first
        let on = |p: &osis_commit::Part| h.aspects.get(p.ai).map(|a| a.tid);
        let aside_only = |t: &Tid| parts.iter().any(|p| on(p) == Some(*t)) && !blob.parts.iter().any(|p| on(p) == Some(*t));
        let things = h.things();
        let keys: BTreeMap<usize, [u8; 32]> = blob.keys.iter().filter(|(i, _)| things.get(**i).is_some_and(aside_only)).map(|(i, k)| (*i, *k)).collect();
        blob.keys.retain(|i, _| !keys.contains_key(i));
        out.waiting = Some(Waiting { parts, keys, reason, others: aside.others });
    }
    // what joins of an emptied slot is the part's leftover: no stored copy holds it
    blob.parts.retain(|p| p.delta != emptied || !h.aspects.get(p.ai).is_some_and(|_| out.stripped.contains(&p.ai)));
    Ok(Exam::Ready(out))
}

/// A part's leftover as the part joins: a snapshot's with its frontiers, `Absorbed` and facts.
pub(crate) fn leftover_part(l: crate::retention::leftover::Leftover) -> Decoded {
    match l.gives {
        None => Decoded::Delta(osis_crdt::Delta { nonce: [0; osis_crdt::NONCE_LEN], fragment: l.fragment }),
        Some((frontiers, absorbed, facts)) => Decoded::Snapshot(osis_crdt::Snapshot { nonce: [0; osis_crdt::NONCE_LEN], fragment: l.fragment, frontiers, absorbed: absorbed.into_iter().collect(), facts }),
    }
}

/// What judging a part alone found, short of bad (`judge_part`'s `Err`, `Parked` among those).
enum Judged {
    /// Good, decoded whole.
    Whole((usize, Decoded)),
    /// Good, to stream at apply.
    Streamed(Streamed),
    /// A page is not held.
    Blobs,
}

/// Judges part `p` by itself, from the signed header, its bytes and held data. Bad input is about
/// this part alone (`examine`). `rules`: the writer rules hold.
#[allow(clippy::too_many_arguments)]
fn judge_part(tx: &mut Tx<'_>, h: &Header, id: &CommitId, p: &osis_commit::Part, a: &osis_commit::AspectEntry, dedup: &osis_crypto::Secret32, rules: bool, interner: &mut Interner) -> Result<Judged> {
    if rules && h.ephemeral.is_none() && a.ak.as_str() == osis_commit::retention::CREATED {
        minted_record(h, id, p, &a.tid, interner)?;
    }
    let mut blobs = TxBlobs::new(&mut tx.blobs, tx.txn.is_memory());
    let mut paged = BlobReader::judging(dedup, h, &mut blobs);
    let reader: &mut dyn osis_crdt::PageSource = &mut paged;
    // a snapshot's carried writes stamped after the commit (spec/crdt.md §8: a node's next stamp
    // exceeds every stamp it holds, §2.2)
    let carries = h.kind.delta_kind() == osis_crdt::DeltaKind::Snapshot;
    let mut late = false;
    #[cfg(test)]
    let whole = osis_schema::core_types::engine_written(a.ak.as_str()) || tx.core.whole_apply;
    #[cfg(not(test))]
    let whole = osis_schema::core_types::engine_written(a.ak.as_str());
    let r = if whole {
        verify_part(h, id, p, dedup, interner, Some(reader)).map(|d| {
            late = carries && d.fragment().max_ts().is_some_and(|t| t > h.ts);
            Judged::Whole((p.ai, d))
        })
    } else {
        // the full check, keeping nothing: apply streams it again
        let mut each = |f: osis_crdt::Fragment| {
            late |= carries && f.max_ts().is_some_and(|t| t > h.ts);
            Ok(())
        };
        osis_commit::stream_part(h, id, p, dedup, interner, Some(reader), &mut each)
            .map(|gives| Judged::Streamed(Streamed { ai: p.ai, dedup: dedup.clone(), gives: gives.map(|x| (x.frontiers, x.absorbed.into_iter().collect(), x.facts)) }))
    };
    let judged = match r {
        Ok(d) => d,
        Err(e) if is_missing_page(&e) => return Ok(Judged::Blobs),
        // an oversize value in a part is the part's fault, not this node's
        Err(osis_commit::Error::TooLarge(_)) => return Err(Error::BadInput("a part too large")),
        Err(e) => return Err(e.into()),
    };
    if late {
        return Err(Error::BadInput("carried write stamped after its commit"));
    }
    if rules && let Judged::Whole(part) = &judged {
        validity::check_holders_parts(h, id, std::slice::from_ref(part))?;
        keys::check_keysets(h, part)?;
    }
    Ok(judged)
}

/// The fault of part `p`, waiting for its write epoch, where it is bad by itself (`judge_part`)
/// with its pages held: that verdict reads its bytes alone, never what it waits for, so it is
/// judged on arrival. Else it waits, its decoding not kept (judged again when the wait ends).
///
/// Invariant (spec/commits.md §4 Judged alone, Apply's order independence): whether a commit is
/// refused as bad input, or applies its header with its parts waiting, is the same whether or not
/// a part's wait has started: a part judged before its epoch waits is refused as bad then, so it
/// is refused as bad also while it waits.
fn bad_alone(tx: &mut Tx<'_>, h: &Header, id: &CommitId, p: &osis_commit::Part, record: &dyn Fn(&Tid) -> Option<CreationRecord>, rules: bool, interner: &mut Interner) -> Result<Option<Error>> {
    let Some(a) = h.aspects.get(p.ai) else { return Err(Error::BadInput("part index")) };
    let Some(dedup) = record(&a.tid).map(|r| dedup_secret(r.nonce())) else { return Ok(None) };
    // its pages not all held: judged when they are, as a part waiting for pages
    if walks::waits(&tx.core.st, id, walks::Slot::Part(p.ai)) {
        return Ok(None);
    }
    match tx.step(Step::Part, |tx| judge_part(tx, h, id, p, a, &dedup, rules, interner)) {
        Err(e) if e.class() == ErrorClass::BadInput => Ok(Some(e)),
        Ok(_) => Ok(None),
        Err(e) if e.class() == ErrorClass::Parked => Ok(None),
        Err(e) => Err(e),
    }
}

/// Whether the write epoch commit `h` names for the thing of its part `a` waits here
/// (spec/commits.md §4 Apply, spec/keys.md §9 Taken in for writes): a content part is taken in
/// only with the epoch it names. Its wait never holds back its verdict: a part judged invalid is
/// dropped whatever epoch it names (`retention::drops_invalid`), roles being read before keys
/// (notes/forks-principle.md, The idea). A `created.0` part never waits: a record proves itself
/// by its hash (a record blob brings it under no epoch).
///
/// Invariant (security, convergence): a part waits exactly while the epoch its header names for
/// its thing (spec/wire.md §4 field 7: the random or frozen epoch atop its derivation list, of the
/// list's last thing, the list each hop's mint admin) is not taken in (`RoleEpochs::settle_taken`)
/// or the list is not the record chain's, a function of held data: the header is the writer's,
/// signed. An epoch this node does not know is not taken in, a made-up one included, so no box,
/// list, history entry or snapshot record lets in a write under an epoch no held valid rotation
/// commit makes. A reader outside the mint admin judges the epoch by the mint admin's rotation
/// commit, held as a certificate: a derived epoch of the thing itself would name nothing it can
/// tie to one (its nonce comes from its secret, spec/crypto.md §3). A part joined
/// so waits again once its epoch is not taken in (`atomic::wait_again`). No part counts toward
/// letting itself in: what takes an epoch in reads role parts and records, which wait for no
/// epoch, and validity reads grant writes alone. Who writes the inputs: any writer names any
/// epoch (the header is its claim); a `created.0` part is exactly one minting or bad by itself,
/// so nothing but a record passes the wait so. A role commit's parts wait on no epoch: rotating
/// needs no secret (spec/commits.md §4 Apply). The named epoch, with its thing, where it waits.
pub(crate) fn epoch_waits(core: &crate::engine::State, h: &Header, a: &osis_commit::AspectEntry) -> Option<(Tid, osis_crypto::Epoch)> {
    epoch_waits_minting(core, h, a, &|t| core.created(t).cloned())
}

/// `epoch_waits` for a commit not applied, `record` giving the records it carries too: a thing it
/// mints has its epochs derived from its mint admin's (spec/keys.md §3 Derived epochs).
fn epoch_waits_minting(core: &crate::engine::State, h: &Header, a: &osis_commit::AspectEntry, record: &dyn Fn(&Tid) -> Option<CreationRecord>) -> Option<(Tid, osis_crypto::Epoch)> {
    if h.kind.is_role() || a.ak.as_str() == osis_commit::retention::CREATED {
        return None;
    }
    // named as the epoch atop its derivation list, of the list's last thing (`write::write_epoch`),
    // the list each hop's mint admin up the record chain
    let w = h.epoch_of(&a.tid)?;
    let chained = w.chain.iter().try_fold(a.tid, |t, m| (record(&t).and_then(|r| r.mint_admin()) == Some(*m)).then_some(*m)).is_some();
    let view = |t: &Tid| core.epochs(t).or_else(|| minted_epochs(core, record, t, osis_base::format::MAX_CHAIN_DEPTH).map(std::sync::Arc::new));
    let mint_admin = |t: &Tid| record(t).and_then(|r| r.mint_admin());
    let k = (a.tid, w.epoch);
    let root = (*w.chain.last().unwrap_or(&a.tid), w.epoch);
    // every view on the list held, the walk is the held views' alone: kept (`State::taken_roots`)
    let held = core.epochs(&a.tid).is_some() && w.chain.iter().all(|m| core.created(m).is_some()) && core.created(&a.tid).is_some();
    let taken = if held { core.taken_roots(&a.tid).contains(&root) } else { taken_roots(&view, &mint_admin, &a.tid).contains(&root) };
    (!chained || !(taken || root.0 != a.tid && keyed_taken(core, &root.0, &root.1))).then_some(k)
}

/// Where each read epoch of `t` taken in for writes (`EpochInfo::taken`) ends, followed hop by
/// hop up the mint admins while it derives from theirs (`EpochInfo::derived`): a write naming one
/// of these atop its derivation list is taken in by it. Judged from `t`'s view, whose derived
/// epochs are taken in where their epoch of the mint admin is (`root_taken`) or derived here, so
/// it needs no view of the things above that this node does not hold. O(the taken epochs times
/// the list's depth).
pub(crate) fn taken_roots(view: &dyn Fn(&Tid) -> Option<std::sync::Arc<osis_keys::ThingEpochs>>, mint_admin: &dyn Fn(&Tid) -> Option<Tid>, t: &Tid) -> BTreeSet<(Tid, osis_crypto::Epoch)> {
    let Some(v) = view(t) else { return BTreeSet::new() };
    v.read.epochs().filter(|(_, i)| i.taken).filter_map(|(e, i)| {
        // scale checks: walked once per change of the views it reads (`State::taken_roots`)
        osis_base::costs::count("epochs: taken walked", 1);
        let (mut x, mut e, mut d) = (*t, *e, i.derived);
        for _ in 0..osis_base::format::MAX_CHAIN_DEPTH {
            let Some(up) = d.filter(|_| !i.is_frozen() || x != *t) else { break };
            let m = mint_admin(&x)?;
            (x, e) = (m, up);
            d = view(&x).and_then(|w| w.read.get(&e).and_then(|j| j.derived.filter(|_| !j.is_frozen())));
        }
        Some((x, e))
    }).collect()
}

/// The epochs of thing `t` whose record `record` carries and this node has not applied: derived
/// from its mint admin's, down the chain of such things.
fn minted_epochs(core: &crate::engine::State, record: &dyn Fn(&Tid) -> Option<CreationRecord>, t: &Tid, depth: usize) -> Option<osis_keys::ThingEpochs> {
    let m = record(t)?.mint_admin()?;
    let base = match core.epochs(&m) {
        Some(b) => (*b).clone(),
        None => minted_epochs(core, record, &m, depth.checked_sub(1)?)?,
    };
    let mut v = osis_keys::ThingEpochs::derived(&base, t);
    v.settle_taken();
    Some(v)
}

/// Whether read epoch `e` of `t` is not taken in for writes here (`EpochInfo::taken`, spec/keys.md
/// §9), so a write naming it waits (`epoch_waits`).
pub(crate) fn named_waits(core: &crate::engine::State, t: &Tid, e: &osis_crypto::Epoch) -> bool {
    !(core.epochs(t).is_some_and(|v| v.read.get(e).is_some_and(|i| i.taken)) || taken_naming_any(core, t, e))
}

/// Whether read epoch `e` of `t`, a thing up a write's derivation list, is taken in for writes:
/// by `t`'s view, or where this node holds none, by its held keysets judged as a view
/// (`State::keyset_view`).
fn keyed_taken(core: &crate::engine::State, t: &Tid, e: &osis_crypto::Epoch) -> bool {
    match core.epochs(t) {
        Some(v) if v.read.get(e).is_some() => v.read.get(e).is_some_and(|i| i.taken),
        _ => core.keyset_view(t).read.get(e).is_some_and(|i| i.taken),
    }
}

/// Whether a write on `t` naming `e` atop a derivation list not at hand is taken in: by any
/// thing up `t`'s record chain (`taken_roots`, `keyed_taken`).
fn taken_naming_any(core: &crate::engine::State, t: &Tid, e: &osis_crypto::Epoch) -> bool {
    let roots = core.taken_roots(t);
    let mut x = *t;
    for _ in 0..osis_base::format::MAX_CHAIN_DEPTH {
        let Some(m) = core.created(&x).and_then(|r| r.mint_admin()) else { return false };
        if roots.contains(&(m, *e)) || keyed_taken(core, &m, e) {
            return true;
        }
        x = m;
    }
    false
}

/// What part `a` of commit `h` (ID `id`) waits for, judged from held data alone: what it cannot be
/// judged without (`thing_wait`), its thing entering the node closure (`remote`: a received
/// commit; nothing but certificates applies on a thing outside it, and a node's own commits write
/// only what it holds, `check_written`), or its write epoch (`epoch_waits`, as `Reason::Epoch`).
/// Read alike by `examine` and the pend verdict (`pend::judge`), so a part waits exactly while
/// its verdict says so.
#[allow(clippy::too_many_arguments)]
pub(crate) fn part_wait(
    core: &crate::engine::State,
    h: &Header,
    id: &CommitId,
    a: &osis_commit::AspectEntry,
    path: Option<(&[Tid], osis_base::format::PathMarks)>,
    record: &dyn Fn(&Tid) -> Option<CreationRecord>,
    chain_rec: &dyn Fn(&Tid, &crate::engine::State) -> Option<CreationRecord>,
    remote: bool,
) -> Option<Reason> {
    if let Some(wait) = thing_wait(core, h, id, a, path, record, chain_rec) {
        return Some(wait);
    }
    if remote && record(&a.tid).is_some() && !crate::retention::needed::applies_on(core, &a.tid, &a.ak) {
        return Some(Reason::Outside(a.tid));
    }
    epoch_waits_minting(core, h, a, record).map(|(t, e)| Reason::Epoch(t, e))
}

/// The author's record of commit `h`, else what it waits for whole: that record, or the record
/// of its purge author, a member of every thing's path.
// the other listed things' records, and those up their chains, are each part's wait
// (`thing_wait`)
fn header_wait(h: &Header, record: &dyn Fn(&Tid) -> Option<CreationRecord>) -> std::result::Result<CreationRecord, Reason> {
    let author = record(&h.author).ok_or(Reason::MissingChain(h.author))?;
    let acting = h.purge_author();
    record(&acting).map(|_| author).ok_or(Reason::UnknownCreated(acting))
}

/// What thing `a.tid` waits for: its `created.0` record, the record chain up to its top, an
/// grant write on each grant of the path stated for it (spec/commits.md §4 Unjudgeable). A function of the thing, not of the part.
fn thing_wait(
    core: &crate::engine::State,
    h: &Header,
    id: &CommitId,
    a: &osis_commit::AspectEntry,
    path: Option<(&[Tid], osis_base::format::PathMarks)>,
    record: &dyn Fn(&Tid) -> Option<CreationRecord>,
    chain_rec: &dyn Fn(&Tid, &crate::engine::State) -> Option<CreationRecord>,
) -> Option<Reason> {
    // a destroyed thing is unknown, but for what judges its destruction written before it and its
    // grant writes whatever their stamp (`retention::destroy`); a minting never restores it, so one
    // waits while it is destroyed
    let destroyed = || {
        !crate::retention::destroy::judges_destruction(a.ak.as_str())
            || a.ak.as_str() == osis_commit::retention::CREATED
            || !validity::grant_ak(a.ak.as_str()) && crate::retention::destroy::Destruction::of(core, &a.tid).is_some_and(|e| e.after(h))
    };
    if record(&a.tid).is_none() || core.destroyed(&a.tid) && destroyed() {
        return Some(Reason::UnknownCreated(a.tid));
    }
    // every record up its chain, as far as the walk goes (`osis_base::record_chain`)
    for step in osis_base::record_chain(a.tid, |t| chain_rec(t, core).map(|r| r.record_link())) {
        match step {
            ChainStep::Unknown(t) => return Some(Reason::MissingChain(t)),
            ChainStep::Cycle => return None,
            ChainStep::Up { .. } | ChainStep::Key(_) => {}
        }
    }
    // every grant of the path stated for the thing is a record grant or has a held grant write
    // ordered before the part, and a path not opened here holds no part. A grant part is read here as a
    // self-removal after every grant write of its commit, the least any grant write needs (its path
    // to the holder it ends at): `examine` reads its writes once decoded (`grant_unreached`)
    let (along, direct) = path?;
    // every listed thing's record and those up its chain first (spec/commits.md §4
    // Unjudgeable): a wait by record wakes, and learns, the record a record blob brings
    for m in along {
        if chain_rec(m, core).is_none() {
            return Some(Reason::UnknownCreated(*m));
        }
        for step in osis_base::record_chain(*m, |t| chain_rec(t, core).map(|r| r.record_link())) {
            match step {
                ChainStep::Unknown(t) => return Some(Reason::UnknownCreated(t)),
                ChainStep::Cycle => return None,
                ChainStep::Up { .. } | ChainStep::Key(_) => {}
            }
        }
    }
    let grant = validity::grant_ak(a.ak.as_str());
    let at = if grant { validity::Place::Write(osis_perm::Point { ts: h.ts, node: h.author, commit: *id }, None) } else { validity::Place::Start(h.ts) };
    validity::unreached(core, h.author, h.key, along, direct, &a.tid, grant, grant, at, &|t| chain_rec(t, core)).then_some(Reason::MissingChain(h.author))
}

/// The decoded `roles.0` parts among `whole` whose every grant write is unjudgeable
/// (spec/commits.md §4, `validity::writes_unreached`). `skip`: parts held before, read by what the
/// index holds of them (`Indexes::unresolved`).
pub(crate) fn grant_unreached(core: &crate::engine::State, h: &Header, id: &CommitId, whole: &[(usize, Decoded)], chain_rec: &dyn Fn(&Tid, &crate::engine::State) -> Option<CreationRecord>) -> Vec<usize> {
    if !matches!(h.path, osis_commit::Paths::One(_)) {
        return Vec::new();
    }
    let whole: Vec<(usize, Decoded)> = whole.iter().filter(|(ai, _)| h.aspects.get(*ai).is_some_and(|a| validity::grant_ak(a.ak.as_str()))).cloned().collect();
    let perm = validity::PermParts::of(h, &whole);
    let known = !core.ix.unresolved.contains(id) && perm.grants.iter().all(|(ai, es)| validity::resolved(core, h, id, *ai, es));
    let record = |t: &Tid| chain_rec(t, core);
    perm.grants.iter().filter(|(ai, es)| validity::writes_unreached(core, h, id, *ai, es, known, &record)).map(|x| x.0).collect()
}

/// Whether part `ai` of an applied commit (`h`, its view `view`), held or not, cannot be judged
/// here (spec/commits.md §4 Unjudgeable): what `examine` waits for, read from the held records
/// (`header_wait`, `thing_wait`), or its thing's path opens nowhere here (a split commit's,
/// spec/wire.md §4 `Split`). Its
/// validity flag reads false meanwhile, but it is not judged invalid
/// (`retention::drops_invalid`).
pub(crate) fn unjudgeable(core: &crate::engine::State, id: &CommitId, h: &Header, view: &crate::engine::View, ai: usize) -> bool {
    let Some(a) = h.aspects.get(ai) else { return false };
    let held = |t: &Tid| core.created(t).cloned();
    let path = validity::stated(h, view, &a.tid);
    header_wait(h, &held).is_err()
        || view.paths.as_deref().is_some_and(|p| !p.contains_key(&a.tid))
        || thing_wait(core, h, id, a, path.as_ref().map(|p| (p.0.as_slice(), p.1)), &held, &|t, core| core.created(t).cloned()).is_some()
}

/// Applies or stores one decoded commit blob.
/// A memory commit (session-form content or commit-form snapshot, spec/commits.md §2-§3) is applied as memory work: every row it
/// derives stays in the store's memory overlay, pending ones included.
fn ingest_blob(tx: &mut Tx<'_>, blob: CommitBlob, origin: Origin) -> Result<Ingested> {
    let planted = tx.core.apply_fault.is_some_and(|c| c == blob.id());
    #[cfg(test)]
    {
        tx.core.end_fault_due |= tx.core.end_fault == Some(crate::engine::EndFault::Commit(blob.id()));
    }
    let out = ingest_blob_class(tx, blob, origin);
    if planted {
        return out.and(Err(Error::Corrupt("a planted fault (tests)")));
    }
    out
}

fn ingest_blob_class(tx: &mut Tx<'_>, blob: CommitBlob, origin: Origin) -> Result<Ingested> {
    match (blob.header.ephemeral, blob.header.form) {
        (None, _) => ingest_class(tx, blob, origin),
        (Some(osis_commit::EphClass::Plain), osis_commit::Form::Session(_) | osis_commit::Form::Commit) => tx.in_class(true, |tx| ingest_class(tx, blob, origin)),
        // relay-only commits are delivered, never held
        _ => Err(Error::BadInput("a relay-only commit on the commit path")),
    }
}

/// What a received commit came with (`Engine::set_aside_arrival`): its bytes, the blobs handed
/// in with it, the records it carries sealed (`Engine::ingest_carrying`).
struct Came<'a> {
    bytes: &'a [u8],
    blobs: Vec<(BlobId, Vec<u8>)>,
    records: Vec<CreationRecord>,
}

/// Takes commit `blob` (ID `id`) as a carrier brings it, not as a re-examination: a copy that
/// brings nothing (`rearrival`) costs a lookup, else `ingest_blob` judges it. `blobs`: blobs new
/// here came with it (pages, header lists), which may be what it waits for.
fn arrive(tx: &mut Tx<'_>, id: &CommitId, blob: CommitBlob, blobs: bool) -> Result<Ingested> {
    if !blobs && let Some(out) = rearrival(tx, id, &blob)? {
        return Ok(out);
    }
    ingest_blob(tx, blob, Origin::Remote)
}

/// Tells the app that work on received commit `id` (on `things`; neither: a transaction whose
/// units each took alone) failed for fault `e` of this node (`set_aside`, `Engine::take_units`).
pub(crate) fn tell_fault(core: &mut crate::engine::Core, id: Option<CommitId>, things: Vec<Tid>, e: &Error) {
    core.events.notify(Note::fault(things, id, e.to_string()), core.mono);
}

/// Received commit `id` failed to apply for a fault of this node (`e`), never a judgment of it
/// (spec/commits.md §4 No local error from peer bytes): it pends set aside (`Reason::Fault`),
/// counted as not received like any pending commit, so nothing this node holds, writes or
/// claims reads it, and examined again only at the next open (an upgrade may apply it); the
/// app is told. Its stored copy stays if it had one, else `bytes` (as it came) are kept.
///
/// Where: a round's examination runs as a step (`retry_pending`), so its own fault sets it aside
/// in place; a fault elsewhere in a transaction is its units' (`Engine::take_units`), and an
/// arrival's transaction failing so is followed by one that only sets the commit aside
/// (`Engine::set_aside_arrival`: a streamed apply keeps spilling, which a step around it would
/// stop).
fn set_aside(tx: &mut Tx<'_>, id: &CommitId, bytes: Option<&[u8]>, e: &Error) -> Result<Ingested> {
    let mut things = Vec::new();
    if !tx.core.ix.pending.contains_key(id) {
        let Some(b) = bytes.map(CommitBlob::decode).transpose()? else { return Err(Error::Misuse("set aside: no copy")) };
        things = b.header.aspects.iter().map(|a| a.tid).collect();
        store_pending(tx, id, PendingKind::Pending, None, &b.encode(), Reason::Fault, Some(&b.header))?;
    }
    // what its parts awaited wakes it no more: an open does
    set_pending(tx, id, Some((Reason::Fault, None)));
    tell_fault(tx.core, Some(*id), things, e);
    Ok(Ingested::Pending(*id, Reason::Fault))
}

/// What a copy of commit `id` held or pending here returns when it brings nothing: each part it
/// carries is held as its body (an applied commit's) or is the stored pending copy's part byte
/// for byte, under the stored copy's signatures, its pend verdict where its last examination left
/// it (`pend::agrees`: no expiry, `ts` within reach or other input moved since).
/// Ingesting it would end where it began (the stored copy, its receipt, its wait); a carrier it
/// came by is still noted (`carriers::taken`, after). `None`: it may bring something, so
/// `ingest_blob` judges it. Bytes decide, not a part's hash in the header: a pending commit may
/// await the record whose dedup secret that hash is under, and a part differing from the stored
/// one (forged, or the true one where junk came first) is judged (`with_pending`). A parked
/// copy has its own path (`park`), and a memory commit is `memory_gate`'s: an arrival brings a room.
/// Whether a copy of `blob` arriving with the blobs `blobs` would bring nothing here: each blob
/// held already, and the commit held with every part it carries as its body (`rearrival`'s
/// `Duplicate`). A read.
pub(crate) fn brings_nothing(tx: &mut Tx<'_>, blob: &CommitBlob, blobs: &[BlobId]) -> Result<bool> {
    for b in blobs {
        if !tx.blobs.held(b)? {
            return Ok(false);
        }
    }
    Ok(matches!(rearrival(tx, &blob.id(), blob)?, Some(Ingested::Duplicate(_))))
}

fn rearrival(tx: &mut Tx<'_>, id: &CommitId, blob: &CommitBlob) -> Result<Option<Ingested>> {
    if blob.header.ephemeral.is_some() {
        return Ok(None);
    }
    let held: BTreeSet<usize> = tx.core.ix.commits.get(id).map(|m| blob.parts.iter().map(|p| p.ai).filter(|ai| matches!(m.hold(*ai), Some(crate::engine::Hold::Body { .. }))).collect()).unwrap_or_default();
    let Some(reason) = tx.core.ix.pending.get(id).cloned() else {
        let applied = tx.core.ix.commits.contains_key(id) && held.len() == blob.parts.len();
        return Ok(applied.then_some(Ingested::Duplicate(*id)));
    };
    // its verdict moved off what its last examination found (`pend`): examined now
    if !pend::agrees(tx, id) {
        return Ok(None);
    }
    let Some(stored) = tx.txn.get_pending(id)? else { return Ok(None) };
    if stored.kind != osis_store::PendingKind::Pending {
        return Ok(None);
    }
    let Ok(old) = CommitBlob::decode_stored(&stored.bytes) else { return Ok(None) };
    if old.sigs != blob.sigs {
        return Ok(None);
    }
    let same = blob.parts.iter().all(|p| held.contains(&p.ai) || old.part(p.ai).is_some_and(|x| x.delta == p.delta));
    Ok(same.then_some(Ingested::Pending(*id, reason)))
}

fn ingest_class(tx: &mut Tx<'_>, mut blob: CommitBlob, origin: Origin) -> Result<Ingested> {
    let id = blob.id();
    // the stored copy as the clock leaves it, ticks or not
    expire_stored(tx, &id)?;
    // a kept copy takes no new content (spec/keys.md §16, Retain)
    if !tx.core.ix.kept.is_empty() {
        let n = blob.parts.len();
        blob = crate::rotation::without_frozen(tx.core, blob);
        if n > 0 && blob.parts.is_empty() {
            return Ok(Ingested::Duplicate(id));
        }
    }
    if tx.core.memory_tx
        && origin == Origin::Remote
        && tx.core.ix.commits.contains_key(&id)
        && let Some(out) = memory::memory_gate(tx, &mut blob, &id, &mut None)?
    {
        return Ok(out);
    }
    if tx.core.ix.commits.contains_key(&id) {
        return late_parts(tx, &id, blob);
    }
    let (merged, mut known) = with_pending(tx, &id, blob)?;
    blob = merged;
    if tx.core.memory_tx
        && origin == Origin::Remote
        && let Some(out) = memory::memory_gate(tx, &mut blob, &id, &mut known)?
    {
        return Ok(out);
    }
    let received = first_received(tx, &id)?;
    let _s = osis_base::costs::span("examine");
    pend::examining(tx, &id, &blob);
    let exam = examine(tx, &mut blob, &id, &BTreeSet::new(), origin, &mut known)?;
    let out = match exam {
        Exam::Ready(mut parts) => {
            let w = parts.waiting.take();
            unpend(tx, &id)?;
            apply_verified(tx, &blob, parts, origin, received)?;
            // what a part still waiting read of its boxes may be what opens what it waits for
            match w {
                Some(w) => pend_aside(tx, &id, &blob, w)?,
                None if settled_boxes(tx, &id) => keys::forget_unchecked(tx, &id)?,
                None => {}
            }
            Ingested::Applied(id)
        }
        Exam::Pending(r) | Exam::Awaits(r) => {
            // parts past their expiry (or purged ones that cannot be stripped) count as never
            // received: examined again without them. One that awaits stays pending as any commit
            // that waits, its signature's verdict with it, while a carrier holds it
            // (spec/commits.md §4 Unjudgeable, Pending storage): every arrival that applies
            // examines it again (`settle_outside`)
            let (h, n) = (blob.header.clone(), blob.parts.len());
            crate::retention::pending_drops(tx, &id, &mut blob, &h)?;
            if blob.parts.len() != n {
                return ingest_class(tx, blob, origin);
            }
            pend(tx, &id, PendingKind::Pending, known, &blob.encode(), r.clone(), Some(&blob.header))?;
            Ingested::Pending(id, r)
        }
    };
    Ok(out)
}

/// Whether `id` gave reading-only secrets that may go now: no `secrets.0` part of it is missing
/// (a part waiting: its boxes may open what it awaits).
fn settled_boxes(tx: &Tx<'_>, id: &CommitId) -> bool {
    tx.core.waits.read_any(id) && !tx.core.ix.commits.get(id).is_some_and(|m| m.missing_parts().any(|ai| m.header.aspects.get(ai).is_some_and(|a| a.ak.as_str() == "secrets.0")))
}

/// Keeps commit `id` pending (`bytes` as stored) for `reason`, with its signature's verdict if
/// one was reached (`signature`): no re-examination checks those bytes again. Its boxes are read
/// for reading (`keys::read_pending_boxes`), as the open's sweep reads every pending row's.
/// `h`: its header, where it decoded (`waits::set_pending`).
fn pend(tx: &mut Tx<'_>, id: &CommitId, kind: PendingKind, signed: Option<osis_commit::Signed>, bytes: &[u8], reason: Reason, h: Option<&Header>) -> Result<()> {
    if let Some(copy) = store_pending(tx, id, kind, signed, bytes, reason, h)? {
        keys::read_pending_boxes(tx, &copy, id)?;
    }
    Ok(())
}

/// `pend` without reading its boxes: what a setting aside records (`set_aside`). Its copy, where
/// it decodes.
fn store_pending(tx: &mut Tx<'_>, id: &CommitId, kind: PendingKind, signed: Option<osis_commit::Signed>, bytes: &[u8], reason: Reason, h: Option<&Header>) -> Result<Option<CommitBlob>> {
    tx.core.touch();
    let received = first_received(tx, id)?;
    let copy = match kind {
        PendingKind::Parked => osis_commit::CommitBlob::decode(bytes).ok(),
        _ => osis_commit::CommitBlob::decode_stored(bytes).ok(),
    };
    crate::sync::bodies::unseal_pending(tx, id, copy.as_ref())?;
    tx.txn.put_pending(id, kind, signed.map(osis_commit::Signed::to_bytes), received.0, bytes)?;
    // unchanged at a look that keeps it waiting: what read it holds (`Core::waiting_carried`)
    set_pending(tx, id, Some((reason, h)));
    Ok(copy)
}

/// When commit `id` was received (spec/validity.md §1.7 Received: its header decrypted and
/// its signature verified, whether or not its deltas are held, applied or stored): at its first
/// arrival, kept with its applied copy (`Meta::received`) or its pending one, else now.
fn first_received(tx: &mut Tx<'_>, id: &CommitId) -> Result<Time> {
    if let Some(m) = tx.core.ix.commits.get(id) {
        return Ok(m.received);
    }
    if tx.core.ix.pending.contains_key(id)
        && let Some(p) = tx.txn.get_pending(id)?
    {
        return Ok(Time(p.received));
    }
    Ok(tx.now())
}

/// Keeps commit `id` parked (`bytes` as stored, spec/versioning.md §2), telling the app the first
/// time it parks (`tell_parked`).
fn park(tx: &mut Tx<'_>, id: &CommitId, bytes: &[u8], things: Vec<Tid>, peer: Option<Tid>, h: Option<&Header>) -> Result<()> {
    tell_parked(tx, id, things, peer);
    pend(tx, id, PendingKind::Parked, None, bytes, Reason::Parked, h)
}

/// Tells the app commit `id` waits for a newer format, unless it already waited for one: an update
/// may read it. Called before `id` pends for `Reason::Parked`, whether alone or with other reasons.
/// `things`: what its header names, `peer`: its author, or who sent it when the header does not
/// decode.
fn tell_parked(tx: &mut Tx<'_>, id: &CommitId, things: Vec<Tid>, peer: Option<Tid>) {
    if tx.core.ix.pending.get(id) == Some(&Reason::Parked) {
        return;
    }
    tx.core.events.notify(Note::parked(things, *id, peer), tx.core.mono);
}

/// Keeps the parts of applied commit `id` that wait alone pending under its ID, its verdict
/// naming what each awaits (`pend`). `applied`: its blob.
fn pend_aside(tx: &mut Tx<'_>, id: &CommitId, applied: &CommitBlob, w: Waiting) -> Result<()> {
    let mut rest = applied.clone();
    rest.parts = w.parts;
    rest.keys.extend(w.keys);
    // a part past its expiry counts as never received, a purged one is gone (`retention::pending_drops`)
    let h = rest.header.clone();
    crate::retention::pending_drops(tx, id, &mut rest, &h)?;
    if rest.parts.is_empty() {
        return Ok(());
    }
    if w.reason == Reason::Parked {
        return park(tx, id, &rest.encode(), rest.header.aspects.iter().map(|a| a.tid).collect(), Some(rest.header.author), Some(&rest.header));
    }
    // the applied commit's held verdict answers for these signatures (`signature`)
    pend(tx, id, PendingKind::Pending, None, &rest.encode(), w.reason.clone(), Some(&rest.header))
}

/// Commit `id` pends no more: its stored bytes go. Whether it was pending.
fn unpend(tx: &mut Tx<'_>, id: &CommitId) -> Result<bool> {
    let was = tx.core.ix.pending.contains_key(id);
    if was {
        set_pending(tx, id, None);
        tx.core.touch();
        crate::sync::bodies::unseal_pending(tx, id, None)?;
        tx.txn.remove_pending(id, Shred::Yes)?;
    }
    Ok(was)
}

/// The stored pending copy of `id` goes unapplied, with the leftovers its parts kept while they
/// waited (read from it: first); its parts count as never received (`Core::unreceived_on`).
/// Whether it was pending.
pub(crate) fn drop_pending(tx: &mut Tx<'_>, id: &CommitId) -> Result<bool> {
    let (was, things) = discard_pending(tx, id)?;
    for t in things {
        tx.core.unreceived_on(&t);
    }
    Ok(was)
}

/// The stored pending copy of `id` goes with its leftovers, nothing of it forgotten: alone where
/// each of its parts is held or dropped for good (`late_parts`). Whether it was pending, and the
/// things its header writes on.
fn discard_pending(tx: &mut Tx<'_>, id: &CommitId) -> Result<(bool, Vec<Tid>)> {
    let things = crate::retention::forget_waiting_leftovers(tx, id)?;
    let was = unpend(tx, id)?;
    // what was opened of it stays while its entries are owed opening again (`sync::redeliver`:
    // a kept copy proved bad, a true copy may be held)
    if !tx.core.ix.commits.contains_key(id) && crate::sync::redeliver::judge(tx.core, id).is_empty() {
        crate::per_unit::opened::forget(tx, id)?;
    }
    Ok((was, things))
}

/// The parts of the stored pending copy of `id` past their expiry go, as their timers take them
/// (`retention::expire_waiting`): what applies is a function of the arrivals and the clock, never
/// of when ticks ran.
fn expire_stored(tx: &mut Tx<'_>, id: &CommitId) -> Result<()> {
    if !tx.core.ix.pending.contains_key(id) {
        return Ok(());
    }
    let Some(osis_store::Pending { bytes, .. }) = tx.txn.get_pending(id)? else { return Ok(()) };
    let Ok(old) = CommitBlob::decode_stored(&bytes) else { return Ok(()) };
    if old.header.expires.is_none_or(|t| t > tx.now().0) {
        return Ok(());
    }
    let mut h = match tx.core.ix.commits.get(id) {
        Some(m) => (*m.header).clone(),
        None => old.header.clone(),
    };
    // a header whose lists are away is judged once they come (`retention::pending_drops`)
    resolve_held(&mut crate::engine::judge::Judge::of(tx), &mut h);
    // a memory commit's copy is memory work, as its ingest is (`ingest_blob`)
    let memory = h.ephemeral.is_some();
    tx.in_class(memory, |tx| crate::retention::expire_waiting(tx, id, &old, &h))
}

/// `blob` with the parts the stored pending copy of `id` holds: a slot keeps its first copy, and the
/// commit its first signature, until they can be checked (`examine`). A differing copy goes, its bytes
/// still in its unit entry; only its boxes are read now (spec/keys.md §9 Established and current): the keys in them may open
/// what the commit waits for, and nothing checks whose they are until then. With it, the verdict
/// on the merged copy's signatures kept with the stored copy or reached here, if any (`signature`).
fn with_pending(tx: &mut Tx<'_>, id: &CommitId, mut blob: CommitBlob) -> Result<(CommitBlob, Option<osis_commit::Signed>)> {
    if tx.core.ix.pending.contains_key(id)
        && let Some(stored) = tx.txn.get_pending(id)?
        && let Ok(mut old) = CommitBlob::decode_stored(&stored.bytes)
    {
        let mut verdict = kept_verdict(&stored);
        // a slot the header does not list has no true copy: a sender could grow the blob by them
        if resolve_held(&mut crate::engine::judge::Judge::of(tx), &mut old.header) {
            let n = old.header.aspects.len();
            blob.parts.retain(|p| p.ai < n);
        }
        let mut others: Vec<osis_commit::Part> = Vec::new();
        let mut rest = Vec::new();
        for p in std::mem::take(&mut blob.parts) {
            let proven = proves(tx.core, &old, id, &p);
            match old.parts.binary_search_by_key(&p.ai, |x| x.ai).ok() {
                Some(i) if old.parts.get(i).is_some_and(|x| x.delta == p.delta) => {}
                // a copy that proves itself against its header entry (by its thing's record held,
                // or the record it carries) replaces a kept first copy that does not: a commit
                // kept while it awaits a record is never held back by junk that came first
                Some(i) if proven && old.parts.get(i).is_some_and(|x| !proves(tx.core, &old, id, x)) => {
                    if let Some(x) = old.parts.get_mut(i) {
                        others.push(std::mem::replace(x, p));
                    }
                }
                Some(_) => others.push(p),
                None => rest.push(p),
            }
        }
        blob.parts = rest;
        if !others.is_empty() {
            keys::read_pending_boxes(tx, &CommitBlob { header: old.header.clone(), sigs: old.sigs.clone(), parts: others, keys: blob.keys.clone() }, id)?;
        }
        let sigs = blob.sigs.clone();
        let mut merged = merge_parts(old, blob);
        // a true copy's signatures replace the first once its author is known here, by what this
        // copy brought (its `created.0`) or by anything else: other bytes than the kept ones,
        // so checked as such
        if sigs != merged.sigs {
            let carried = carried_records(&merged.header, &merged, id);
            let author = tx.core.created(&merged.header.author).cloned().or_else(|| carried.get(&merged.header.author).cloned());
            if let Some(author) = author
                && let Ok(vk) = commit_key(&merged.header, &author)
                && let Some(s) = signature(tx.core, id, &sigs, &vk, None)
            {
                merged.sigs = sigs;
                verdict = Some(s);
            }
        }
        return Ok((merged, verdict));
    }
    Ok((blob, None))
}

/// Whether part `p` of commit `id` (`of`: a copy with a resolved header) hashes to its header
/// entry under its thing's record, held or carried by `p` itself (a `created.0` proves itself).
fn proves(core: &crate::engine::Core, of: &CommitBlob, id: &CommitId, p: &osis_commit::Part) -> bool {
    let h = &of.header;
    let Some(a) = h.aspects.get(p.ai).filter(|_| h.is_resolved()) else { return false };
    let record = core.created(&a.tid).cloned().or_else(|| carried_records(h, &CommitBlob { header: h.clone(), sigs: of.sigs.clone(), parts: vec![p.clone()], keys: of.keys.clone() }, id).remove(&a.tid));
    record.is_some_and(|r| osis_crypto::delta_hash(&dedup_secret(r.nonce()), &p.delta) == a.hash)
}

/// `a` with the parts of `b` on slots it lacks, and the path keys of `b`'s things. Each key either
/// holds is the one its header entry commits to (`CommitBlob::check_paths`, `Envelope::open`), so
/// a key both hold is one key, and the merge is the same in either order.
fn merge_parts(mut a: CommitBlob, b: CommitBlob) -> CommitBlob {
    for (i, k) in b.keys {
        let held = a.keys.entry(i).or_insert(k);
        debug_assert_eq!(*held, k, "two keys accepted for one entry");
    }
    for p in b.parts {
        if let Err(i) = a.parts.binary_search_by_key(&p.ai, |x| x.ai) {
            a.parts.insert(i, p);
        }
    }
    a
}

/// A delta of an already applied commit, arriving later, is joined on arrival (spec/commits.md
/// §4); dropped and stripped parts stay so, but for those a copy may replace
/// (`retention::takes_late`). Late deltas that wait (their pages, parked, unjudgeable) are kept
/// pending under the commit's ID and joined once they apply.
fn late_parts(tx: &mut Tx<'_>, id: &CommitId, mut blob: CommitBlob) -> Result<Ingested> {
    let (held, skip) = held_and_skip(tx, id)?;
    let (pending, mut known) = with_pending(tx, id, blob)?;
    blob = pending;
    blob.parts.retain(|p| !skip.contains(&p.ai));
    if blob.parts.is_empty() {
        discard_pending(tx, id)?;
        return Ok(Ingested::Duplicate(*id));
    }
    let mut merged = merge_parts(held, blob.clone());
    let _s = osis_base::costs::span("examine");
    pend::examining(tx, id, &merged);
    let out = match examine(tx, &mut merged, id, &skip, Origin::Remote, &mut known)? {
        // nothing joins: the late parts keep waiting under the applied commit
        Exam::Ready(Parts { waiting: Some(w), whole, streamed, .. }) if whole.is_empty() && streamed.is_empty() => {
            blob.parts = w.parts;
            let n = blob.parts.len();
            crate::retention::pending_drops(tx, id, &mut blob, &merged.header)?;
            if blob.parts.len() != n {
                return late_parts(tx, id, blob);
            }
            let things = blob.header.aspects.iter().map(|a| a.tid).collect();
            if w.reason == Reason::Parked && w.others.is_empty() {
                park(tx, id, &blob.encode(), things, Some(blob.header.author), Some(&blob.header))?;
                return Ok(Ingested::Parked(*id));
            }
            if w.reason == Reason::Parked {
                tell_parked(tx, id, things, Some(blob.header.author));
            }
            pend(tx, id, PendingKind::Pending, known, &blob.encode(), w.reason.clone(), Some(&blob.header))?;
            Ingested::Pending(*id, w.reason)
        }
        Exam::Ready(mut parts) => {
            let w = parts.waiting.take();
            unpend(tx, id)?;
            let ais = parts.ais();
            crate::retention::reopen_late(tx, id, &ais)?;
            atomic::join_late(tx, id, &merged, parts)?;
            match w {
                Some(w) => pend_aside(tx, id, &merged, w)?,
                None if settled_boxes(tx, id) => keys::forget_unchecked(tx, id)?,
                None => {}
            }
            Ingested::Applied(*id)
        }
        // every late part waits (`Exam::Awaits`: none can be judged, each one's record noted) or the commit's header does: kept pending under the applied commit
        Exam::Pending(r) | Exam::Awaits(r) => {
            // what `examine` dropped of the late parts goes from the stored copy too
            blob.parts.retain(|p| merged.parts.binary_search_by_key(&p.ai, |x| x.ai).is_ok());
            let n = blob.parts.len();
            crate::retention::pending_drops(tx, id, &mut blob, &merged.header)?;
            if blob.parts.len() != n {
                return late_parts(tx, id, blob);
            }
            pend(tx, id, PendingKind::Pending, known, &blob.encode(), r.clone(), Some(&blob.header))?;
            Ingested::Pending(*id, r)
        }
    };
    Ok(out)
}

/// Applied commit `id`'s stored blob (its resolved header), and the parts a late copy brings
/// nothing for: those held, those dropped for good.
fn held_and_skip(tx: &mut Tx<'_>, id: &CommitId) -> Result<(CommitBlob, BTreeSet<usize>)> {
    let mut held = Arc::unwrap_or_clone(tx.get_commit(id)?.ok_or(Error::Corrupt("commit record"))?);
    let meta = tx.core.ix.commits.get(id).cloned().ok_or(Error::Corrupt("commit index"))?;
    let mut skip: BTreeSet<usize> = held.parts.iter().map(|p| p.ai).collect();
    for ai in (0..meta.parts()).filter(|ai| meta.body_gone(*ai)) {
        if !crate::retention::takes_late(tx.core, id, ai) {
            skip.insert(ai);
        }
    }
    held.header = (*meta.header).clone();
    Ok((held, skip))
}

/// Applies a commit this node just built, `signed` its signature's verdict (no signature
/// check: it signed it).
pub(crate) fn apply_local(tx: &mut Tx<'_>, blob: &CommitBlob, signed: osis_commit::Signed, received: Time) -> Result<()> {
    let id = blob.id();
    let mut b = blob.clone();
    // a path stating a grant nobody granted its author gives it nothing (`thing_wait`)
    let h = blob.header.clone();
    let ungranted = |ai: usize| Error::Permission { tid: h.aspects.get(ai).map_or(h.author, |a| a.tid), needs: osis_base::Role::Write };
    match examine(tx, &mut b, &id, &BTreeSet::new(), Origin::Local, &mut Some(signed))? {
        Exam::Ready(Parts { waiting: Some(w), .. }) if w.reason == Reason::MissingChain(h.author) => Err(ungranted(w.parts.first().map_or(0, |p| p.ai))),
        Exam::Awaits(Reason::MissingChain(s)) if s == h.author => Err(ungranted(0)),
        Exam::Ready(parts) if parts.waiting.is_some() => Err(Error::Misuse("own commit not applicable: a part waits")),
        // a node never writes a part others would drop
        Exam::Ready(Parts { bad: Some(e), .. }) if !tx.core.skip_writer_rules => Err(e),
        Exam::Ready(parts) => {
            // writer-side rules: a received commit is judged by perm instead
            if !tx.core.skip_writer_rules {
                validity::check_content_rules(tx.core, &b.header, &parts.whole)?;
            }
            apply_verified(tx, &b, parts, Origin::Local, received)?;
            // its own write carries it (`carriers`): a part of it waiting again stays
            if !tx.txn.is_memory() {
                carriers::taken(tx, &id, Some(carriers::Carrier::Own))?;
            }
            // never emit a delta others would un-merge
            if !tx.core.skip_writer_rules && tx.core.ix.commits.get(&id).is_some_and(|m| m.valid().iter().any(|v| !v)) {
                return Err(Error::Permission { tid: b.header.aspects.first().map_or(b.header.author, |a| a.tid), needs: osis_base::Role::Write });
            }
            Ok(())
        }
        Exam::Awaits(r) | Exam::Pending(r) => Err(Error::Misuse(match r {
            Reason::MissingChain(_) => "own commit not applicable: a record on its chain is missing",
            Reason::UnknownCreated(_) => "own commit not applicable: a thing's record is unknown",
            Reason::Outside(_) => "own commit not applicable: a thing outside the node closure",
            Reason::Drift => "own commit not applicable: ts drift",
            Reason::Epoch(..) => "own commit not applicable: its write epoch waits",
            Reason::WaitBlobs => "own commit not applicable: blobs missing",
            Reason::Parked | Reason::Unexamined | Reason::Fault => "own commit not applicable: parked",
        })),
    }
}

impl Engine {
    /// `h` with its lists resolved from held blobs (`resolve_held`, in a transaction kept only
    /// when they resolve): `None` while one is away; a store failure fails it.
    pub(crate) fn held_resolved(&mut self, mut h: Header) -> Result<Option<Header>> {
        if !h.is_resolved() {
            match self.run(|tx| if resolve_held(&mut crate::engine::judge::Judge::of(tx), &mut h) { Ok(()) } else { Err(Error::Misuse("not resolved")) }) {
                Err(e) if e.is_store() => return Err(e),
                Err(_) => return Ok(None),
                Ok(()) => {}
            }
        }
        Ok(Some(h))
    }

    /// A cursor over the commits newly wanted redelivered: their held entries opened again while
    /// they may bring what the node lacks (`sync::redeliver`). A follower starting reads
    /// `redeliver_wanted` once, then the feed; each commit stays wanted until `redelivered`.
    pub fn redeliver_feed(&self) -> osis_base::memo::Feed<CommitId> {
        self.core.redeliver.feed()
    }

    /// The commits wanted redelivered now, each with its naming (`redelivered` takes it back).
    pub fn redeliver_wanted(&self) -> Vec<(CommitId, u64)> {
        self.core.redeliver.iter().map(|(c, n)| (*c, *n)).collect()
    }

    /// Commit `id`'s naming while it is wanted redelivered.
    pub fn redeliver_naming(&self, id: &CommitId) -> Option<u64> {
        self.core.redeliver.get(id).copied()
    }

    /// The carriers of commit `id`, read at naming `n` (`redeliver_naming`), were opened again: it
    /// is wanted no more, unless named again since (then given to the feed again). What was kept
    /// of it for that (its opened blobs) goes unless it is held, pending or wanted now.
    pub fn redelivered(&mut self, id: &CommitId, n: u64) -> Result<()> {
        match self.core.redeliver.remove(id) {
            Some(m) if m != n => {
                self.core.redeliver.update_fed(*id, |_| Some(m));
                return Ok(());
            }
            _ => {}
        }
        // a transaction's end lets go what it was named for, where it is owed nothing now
        // (`sync::redeliver::settle`)
        let id = *id;
        self.run(|tx| match tx.core.ix.commits.contains_key(&id) || tx.core.ix.pending.contains_key(&id) {
            true => Ok(()),
            false => crate::per_unit::opened::forget(tx, &id),
        })
    }

    /// Whether copy `copy` of commit `id` holds a part that went from the node (spec/history.md §8:
    /// dropped from the applied commit or held as its leftover while gone, held pending past
    /// its expiry, or gone while pending for a request, `retention::strip_purged`)
    /// and nothing a copy may still be needed for:
    /// its every other part went too, is applied, or, where parts of it wait, is in the pending copy
    /// alike, or provably does not hash to its header entry. Node-sync then forgets the copy's blob and key; one holding a true copy the
    /// node lacks stays, as does every copy of a commit named for redelivery.
    pub fn spent_copy(&mut self, id: &CommitId, copy: &CommitBlob) -> Result<bool> {
        if self.core.redeliver.contains_key(id) {
            return Ok(false);
        }
        self.read(|tx| {
            let meta = tx.core.ix.commits.get(id).cloned();
            let pending = if tx.core.ix.pending.contains_key(id) { tx.txn.get_pending(id)?.and_then(|p| CommitBlob::decode_stored(&p.bytes).ok()) } else { None };
            let Some(h) = meta.as_ref().map(|m| (*m.header).clone()).or_else(|| pending.as_ref().map(|b| b.header.clone())) else { return Ok(false) };
            let applied: BTreeSet<usize> = match &meta {
                Some(_) => tx.get_commit(id)?.map(|b| b.parts.iter().map(|p| p.ai).collect()).unwrap_or_default(),
                None => BTreeSet::new(),
            };
            let mut gone = false;
            for p in &copy.parts {
                if meta.as_ref().is_some_and(|m| m.is_dropped(p.ai) || m.stripped(p.ai) && crate::retention::is_gone(tx.core, id, p.ai)) || pending.is_some() && (crate::retention::pending_expired(tx, &h, p.ai) || pending.as_ref().map(|b| crate::retention::waiting_stripped(tx, b, id, p.ai)).transpose()?.unwrap_or(false) || pending.as_ref().is_some_and(|b| !b.parts.iter().any(|q| q.ai == p.ai)) && crate::retention::known_purged(&mut crate::engine::judge::Judge::of(tx), &h, id, p.ai)?) {
                    gone = true;
                    continue;
                }
                // applied, or nothing of the commit waits: no copy of it is needed
                let Some(held) = pending.as_ref().filter(|_| !applied.contains(&p.ai)) else { continue };
                if held.parts.iter().any(|q| q.ai == p.ai && q.delta == p.delta) {
                    continue;
                }
                // junk; one on a thing whose record is away may be the true copy of a slot the
                // pending copy holds unchecked
                let junk = match h.aspects.get(p.ai).map(|a| (a, tx.core.created(&a.tid))) {
                    None => true,
                    Some((_, None)) => false,
                    Some((a, Some(r))) => osis_crypto::delta_hash(&dedup_secret(r.nonce()), &p.delta) != a.hash,
                };
                if !junk {
                    return Ok(false);
                }
            }
            Ok(gone)
        })
    }

    /// Receives a commit blob's plaintext (`CommitBlobPlaintext`, spec/wire.md §4) with the page,
    /// chunk and header-list blobs it references (ciphertexts by ID). Bad input is reported as
    /// a notification and returned as an error; nothing of it is stored.
    pub fn ingest(&mut self, bytes: &[u8], blobs: Vec<(BlobId, Vec<u8>)>) -> Result<Ingested> {
        self.ingest_class(bytes, blobs, Vec::new(), None, false)
    }

    /// `ingest` of an opened commit blob (`OpenedBlob`) with `records`, the creation records it
    /// carries in sections left sealed here, taken alone (spec/sync-judgement.md §1 Sealed
    /// sections), in the same transaction: each a minting it brings (`Core::note_brought`).
    pub fn ingest_carrying(&mut self, bytes: &[u8], blobs: Vec<(BlobId, Vec<u8>)>, records: Vec<CreationRecord>) -> Result<Ingested> {
        self.ingest_class(bytes, blobs, records, None, false)
    }

    /// `ingest` of a commit taken only for what it proves here (a fire's carried commit, a
    /// stranded report's holder keys, spec/sync-status.md §4 Stranded), carried by `from` while it pends
    /// (`carriers`; `None`: by nothing, so nothing of it pends past this transaction): one that
    /// applies with a part it brings judged invalid or a grant write not applied
    /// (`judged_valid`) keeps nothing, as if never received (`None`), and so does one this build
    /// would park.
    pub fn ingest_valid(&mut self, bytes: &[u8], from: Option<carriers::Carrier>) -> Result<Option<Ingested>> {
        self.ingest_kept(bytes, from, |core, id, ais, out| matches!(out, Ingested::Parked(_)) || (matches!(out, Ingested::Applied(_)) && !crate::per_unit::judged_valid(core, id, ais)))
    }

    /// `f` of this node's state with `records` and `copies` taken in as any receipt takes them in
    /// (verified, applied, the sides their receipt records, spec/validity.md §5.2 Held first),
    /// all of it undone after: a trial, for one judgement alone (spec/sync-opens.md §2). A copy
    /// that is bad input or does not apply is as if not received. Invariant: nothing of the
    /// trial stays (the transaction rolls back), so a peer's copies change nothing this node holds.
    pub(crate) fn trial<T>(&mut self, records: Vec<CreationRecord>, copies: Vec<CommitBlob>, f: impl FnOnce(&mut crate::engine::Core) -> T) -> Result<T> {
        let mut out = None;
        let r = self.run(|tx| {
            learn_records_in(tx, records)?;
            for b in copies {
                let id = b.id();
                match arrive(tx, &id, b, false) {
                    Err(e) if e.class() == ErrorClass::Local => return Err(e),
                    _ => {}
                }
            }
            tx.core.update_timelines();
            out = Some(f(tx.core));
            // rolled back
            Err::<(), _>(Error::Misuse("trial"))
        });
        match (out, r) {
            (Some(v), _) => Ok(v),
            (None, Err(e)) => Err(e),
            (None, Ok(())) => Err(Error::Misuse("trial")),
        }
    }

    /// `ingest` keeping nothing of a commit `refuse` objects to (its outcome, judged in the
    /// transaction, which is then rolled back): `None` for those. One kept is carried by `from`.
    fn ingest_kept(&mut self, bytes: &[u8], from: Option<carriers::Carrier>, refuse: impl Fn(&crate::engine::Core, &CommitId, &[usize], &Ingested) -> bool) -> Result<Option<Ingested>> {
        // one step: a fault of its end is no fault of the commit's (`Engine::in_step`)
        self.in_step(|e| e.ingest_kept_in(bytes, from, refuse))
    }

    fn ingest_kept_in(&mut self, bytes: &[u8], from: Option<carriers::Carrier>, refuse: impl Fn(&crate::engine::Core, &CommitId, &[usize], &Ingested) -> bool) -> Result<Option<Ingested>> {
        let blob = match CommitBlob::decode(bytes) {
            Ok(b) if b.header.ephemeral.is_none() => b,
            Ok(_) => return Err(Error::BadInput("an ephemeral commit on the durable path")),
            Err(e) if e.class() == ErrorClass::Parked => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let id = blob.id();
        let ais: Vec<usize> = blob.parts.iter().map(|p| p.ai).collect();
        let mut refused = false;
        // the retry decodes it again
        let mut first = Some(blob);
        let mut attempt = |e: &mut Engine, refused: &mut bool| {
            let blob = match first.take() {
                Some(b) => b,
                None => CommitBlob::decode(bytes)?,
            };
            e.run(|tx| {
                let out = arrive(tx, &id, blob, false)?;
                *refused = refuse(tx.core, &id, &ais, &out);
                if *refused {
                    // rolled back
                    return Err(Error::Misuse("refused"));
                }
                crate::per_unit::opened::persist(tx, &id)?;
                carriers::taken(tx, &id, from)?;
                Ok(out)
            })
        };
        let mut r = attempt(self, &mut refused);
        // a fault: taken again alone, as `ingest_class` does
        if !refused && matches!(&r, Err(e) if e.is_fault()) {
            r = self.alone(|e| attempt(e, &mut refused));
        }
        let set_aside = Ingested::Pending(id, Reason::Fault);
        // (a refusal rolls back by an error of its own)
        let r = match r {
            r if refused => r,
            Err(e) if e.is_fault() && refuse(&self.core, &id, &ais, &set_aside) => {
                tell_fault(&mut self.core, Some(id), Vec::new(), &e);
                refused = true;
                Ok(set_aside)
            }
            Err(e) if e.is_fault() => self.set_aside_arrival(&id, Came { bytes, blobs: Vec::new(), records: Vec::new() }, from, &e),
            r => r,
        };
        // written where kept, or nothing of it is kept (`per_unit::opened`)
        self.openings_done(&id);
        if refused {
            return Ok(None);
        }
        r.map(Some)
    }

    /// Receives raw creation records (a record blob, spec/sync-judgement.md §2 Logging certificates):
    /// a record proves itself by its hash, so it needs no commit. Returns how many were new.
    pub fn learn_records(&mut self, records: Vec<CreationRecord>) -> Result<usize> {
        self.run(|tx| learn_records_in(tx, records))
    }

    /// Learns the loose records something here came to await, with the loose records on their
    /// record chains (spec/commits.md §4 Pending storage). Whether one was learned.
    fn promote_loose(&mut self) -> Result<bool> {
        let Some(mut t) = self.core.loose_records.take() else { return Ok(false) };
        let seeds = t.due(&mut self.core.st, |st, k| st.loose.get(k).is_some(), |st, k| waits::awaits_record(st, k), |_, _, awaited| !*awaited);
        self.core.loose_records = Some(t);
        if seeds.is_empty() {
            return Ok(false);
        }
        let recs = crate::sync::with_chains(&self.core, seeds, &BTreeMap::new());
        // the due records were taken outside its transaction; one whose learning faults is loose
        // no more (an open loses it as well)
        let n = self.take_units(recs, true, learn_records_in, |e, r, err| {
            e.core.st.loose.learned(&r.tid());
            tell_fault(&mut e.core, None, vec![r.tid()], &err);
            Ok(())
        })?;
        Ok(n.into_iter().sum::<usize>() > 0)
    }

    /// The transaction taking received commit `id` (as it `came`) failed for fault `e` of this
    /// node: one that only sets it aside (`set_aside`), its blobs stored (what it waits for at the
    /// next open), with the records it carries, carried by `carrier` (`None`: a memory
    /// commit, or by nothing). The commit and each record are its units (`take_units`): a record
    /// whose learning faults is left unlearned, told; the commit's own setting aside faulting is a
    /// fault of the node's, the error.
    fn set_aside_arrival(&mut self, id: &CommitId, came: Came<'_>, carrier: Option<carriers::Carrier>, e: &Error) -> Result<Ingested> {
        let Came { bytes, blobs, records } = came;
        let blob = CommitBlob::decode(bytes)?;
        let memory = blob.header.ephemeral.is_some();
        // `None`: the commit; each record its own unit
        let units: Vec<Option<CreationRecord>> = std::iter::once(None).chain(records.into_iter().map(Some)).collect();
        let outs = self.take_units(
            units,
            false,
            |tx, units| {
                if memory {
                    tx.set_memory();
                }
                let commit = units.iter().any(Option::is_none);
                // the records it carries sealed are taken with it, set aside or not
                learn_records_in(tx, units.into_iter().flatten().collect())?;
                if !commit {
                    return Ok(None);
                }
                let fresh = !memory && !tx.store_blobs(blobs.clone())?.is_empty();
                let out = set_aside(tx, id, Some(bytes), e)?;
                crate::per_unit::opened::persist(tx, id)?;
                carriers::taken(tx, id, carrier)?;
                Ok(Some((out, fresh)))
            },
            |eng, unit, err| match unit {
                None => Err(err),
                Some(r) => {
                    tell_fault(&mut eng.core, Some(*id), vec![r.tid()], &err);
                    Ok(())
                }
            },
        )?;
        let (out, fresh) = outs.into_iter().flatten().next().ok_or(Error::Misuse("set aside: no outcome"))?;
        if fresh {
            self.blobs_stored();
        }
        Ok(out)
    }

    /// Receives a memory commit (session form, spec/commits.md §2-§3) through the commit path,
    /// every row it derives in memory: it waits undecoded until its header lists, pages and value
    /// roots are held (`memory::memory_gate`). Sync reaches it through `open_entry`; `ingest`
    /// refuses an ephemeral commit.
    pub fn ingest_memory(&mut self, bytes: &[u8]) -> Result<Ingested> {
        self.ingest_class(bytes, Vec::new(), Vec::new(), None, true)
    }

    /// `memory`: a memory commit's (`ingest_memory`). `records`: `ingest_carrying`'s.
    fn ingest_class(&mut self, bytes: &[u8], blobs: Vec<(BlobId, Vec<u8>)>, records: Vec<CreationRecord>, peer: Option<Tid>, memory: bool) -> Result<Ingested> {
        // one step: a fault of its end is no fault of the commit's (`Engine::in_step`)
        self.in_step(|e| e.ingest_class_in(bytes, blobs, records, peer, memory))
    }

    fn ingest_class_in(&mut self, bytes: &[u8], blobs: Vec<(BlobId, Vec<u8>)>, records: Vec<CreationRecord>, peer: Option<Tid>, memory: bool) -> Result<Ingested> {
        let _s = osis_base::costs::span("ingest");
        // (blobs new here, the commit's ID once decoded)
        let mut st: (bool, Option<CommitId>) = (false, None);
        let attempt = |e: &mut Engine, st: &mut (bool, Option<CommitId>)| {
            let (fresh, seen) = (&mut st.0, &mut st.1);
            e.run(|tx| {
            let decoded = CommitBlob::decode(bytes);
            *seen = decoded.as_ref().ok().map(CommitBlob::id);
            if matches!(&decoded, Ok(b) if b.header.ephemeral.is_some() != memory) {
                return Err(Error::BadInput(if memory { "a durable commit on the memory path" } else { "an ephemeral commit on the durable path" }));
            }
            // a memory commit stores nothing durable (`memory::memory_gate`)
            if memory {
                tx.set_memory();
            } else {
                // kept for a set-aside's transaction (`set_aside_arrival`)
                *fresh = !tx.store_blobs(blobs.clone())?.is_empty();
            }
            // each a minting the commit brings, its record held or not
            for r in &records {
                tx.core.note_brought(r.tid());
            }
            learn_records_in(tx, records.clone())?;
            match decoded {
                Ok(blob) => {
                    let id = blob.id();
                    let out = arrive(tx, &id, blob, *fresh)?;
                    crate::per_unit::opened::persist(tx, &id)?;
                    // an entry carries it (a memory commit's copy is the memory lane's)
                    if !memory {
                        carriers::taken(tx, &id, Some(carriers::Carrier::Entry))?;
                    }
                    Ok(out)
                }
                Err(e) if e.class() == ErrorClass::Parked => {
                    let id = raw_id(bytes)?;
                    // the same bytes parked again bring nothing
                    if !tx.core.ix.pending.contains_key(&id) || tx.txn.get_pending(&id)?.is_none_or(|p| p.bytes != bytes) {
                        park(tx, &id, bytes, Vec::new(), peer, None)?;
                    }
                    if !memory {
                        carriers::taken(tx, &id, Some(carriers::Carrier::Entry))?;
                    }
                    Ok(Ingested::Parked(id))
                }
                Err(e) => Err(e.into()),
            }
        })
        };
        let mut r = attempt(self, &mut st);
        // a fault: taken again alone, what it wakes left to the next round (`Core::alone`), so
        // a fault of a commit it brings in is that one's; set aside if it faults alone
        if st.1.is_some() && matches!(&r, Err(e) if e.is_fault()) {
            r = self.alone(|e| attempt(e, &mut st));
        }
        let (fresh, seen) = st;
        if fresh && r.is_ok() {
            self.blobs_stored();
        }
        let r = match (r, seen) {
            // a memory commit's copy is the memory lane's
            (Err(e), Some(id)) if e.is_fault() => self.set_aside_arrival(&id, Came { bytes, blobs, records }, (!memory).then_some(carriers::Carrier::Entry), &e),
            (r, _) => r,
        };
        // written where kept, or nothing of it is kept (`per_unit::opened`)
        if let Some(id) = seen {
            self.openings_done(&id);
        }
        match &r {
            Err(e) if e.class() == ErrorClass::BadInput => {
                self.core.events.notify(Note::refused(Refusal::Malformed, peer, Vec::new(), raw_id(bytes).ok(), e.to_string()), self.core.mono);
            }
            _ => {}
        }
        r
    }

    /// No entry in the sync store names a blob of commit `id` any more and no source serving its
    /// unit whole shows one (sync's `store::follow` entry carriers, or a test standing in for
    /// it), pending or applied: that carrier
    /// goes, and with its last carrier a pending copy (`carriers`). Whether it went and nothing
    /// pends of `id`.
    pub fn release_entry(&mut self, id: &CommitId) -> Result<bool> {
        if !self.core.ix.carriers.contains(id, &carriers::Carrier::Entry) {
            return Ok(false);
        }
        let id = *id;
        self.run(|tx| carriers::entry_gone(tx, &id))?;
        Ok(!self.core.ix.pending.contains_key(&id))
    }

    /// Whether an entry carries commit `id` (`carriers`): sync tells when it lets that go
    /// (`release_entry`).
    pub fn entry_carried(&self, id: &CommitId) -> bool {
        self.core.ix.carriers.contains(id, &carriers::Carrier::Entry)
    }

    /// The commits an entry carries (`entry_carried`).
    pub fn entry_carried_all(&self) -> Vec<CommitId> {
        self.core.ix.carriers.iter().filter(|(_, ks)| ks.contains(&carriers::Carrier::Entry)).map(|(c, _)| *c).collect()
    }

    /// Cursors over the commits whose carriers move from now on: one gaining its first, one
    /// losing its last (sync follows the entry carriers by them, `entry_carried`).
    pub fn carrier_feeds(&self) -> (osis_base::memo::Feed<CommitId>, osis_base::memo::Removals<CommitId>) {
        (self.core.ix.carriers.feed(), self.core.ix.carriers.removals())
    }

    /// The carriers of pending commit `id` (`carriers`).
    pub fn pending_carriers(&self, id: &CommitId) -> Vec<carriers::Carrier> {
        self.core.ix.carriers.get(id).into_iter().flatten().copied().collect()
    }

    /// Pending commits `settle_outside` read again so far (scale checks).
    pub fn examined(&self) -> u64 {
        self.core.waits.examined
    }

    /// A writer step with no work of its own (`Engine::moved_between`), for a harness that moved
    /// the clock between steps: every step ends so.
    pub fn reexamine(&mut self) -> Result<()> {
        self.moved_between()
    }

    /// The acts that run outside a transaction, at each writer step's end (`Engine::step_end`):
    /// loose records something now awaits are learned (`promote_loose`), refused boxes read again
    /// where the reading-only caps have room, and the stored copies whose pend verdict moved
    /// since the last transaction's end (`pend::due`: an end's drops, the clock, a follow) or
    /// whose slot came to lack nothing, its walk taken on from the held blobs it lacked
    /// (`walks::due`, `walks::round`), examined again, role commits first, until none applies. What moved inside a transaction
    /// is examined at its end (`take_due`).
    pub(crate) fn settle_outside(&mut self) -> Result<()> {
        let _s = osis_base::costs::span("settle outside");
        // the refused read again by the last pass that did nothing else
        let mut idle = BTreeSet::new();
        // each round applies a stored copy or learns a loose record it awaits, else it is the last
        let mut guard = osis_base::loop_guard::LoopGuard::new("Engine::settle_outside (stored copies applying)");
        let pending = self.core.ix.pending.len() as u64;
        loop {
            self.promote_loose()?;
            waits::arrivals(&mut self.core);
            // judged at the writer's time now (a writer step)
            self.step_to_now();
            // the stored copies whose pend verdict moved off what their last examination found
            // since the last transaction's end (`pend::due`), and the held blobs kept walks
            // lack (`walks::due`), judged in a transaction of their own taking no other work,
            // each commit then a unit of the round
            let pend_due = self.core.pend.as_ref().is_some_and(|t| t.may_be_due());
            let (ids, arrived) = match pend_due || walks::may_be_due(&self.core) {
                true => self.alone(|e| e.run(|tx| Ok((if pend_due { pend::due(tx) } else { BTreeSet::new() }, walks::due(tx)))))?,
                false => Default::default(),
            };
            // the refused boxes the reading-only caps have room for, read again
            let reread = std::mem::take(&mut self.core.waits.reread_due);
            if !reread.is_empty() {
                self.run(|tx| keys::read_refused(tx, &reread))?;
            }
            // the memory commits admitted, their trees walked in the round (`walks::round`)
            let trees: BTreeSet<CommitId> = self.core.ix.walk_trees.iter().copied().collect();
            if ids.is_empty() && arrived.is_empty() && trees.is_empty() {
                // what was read again may have taken less than the room: the caps looked at again.
                // The same refused twice running is a room the read disagrees with: no end.
                if !reread.is_empty() {
                    if reread == idle {
                        return Err(Error::Corrupt("the reading-only room gives the same refused commits again"));
                    }
                    idle = reread;
                    continue;
                }
                return Ok(());
            }
            let _s = osis_base::costs::span("settle outside: round");
            // each commit the round takes is a unit: one whose taking faults, its examination
            // or the transaction's work it brings, is set aside alone
            let units: Vec<CommitId> = ids.iter().chain(arrived.keys()).chain(&trees).copied().collect::<BTreeSet<_>>().into_iter().collect();
            let all = units.len();
            guard.round(all, || (pending + 2, format!("{pending} pending at the start")));
            let progressed = self.take_units(
                units,
                true,
                |tx, take| {
                    if take.len() == all {
                        return round(tx, &ids, &arrived, &trees);
                    }
                    let take: BTreeSet<CommitId> = take.into_iter().collect();
                    let arrived = arrived.iter().filter(|(c, _)| take.contains(c)).map(|(c, b)| (*c, b.clone())).collect();
                    round(tx, &ids.intersection(&take).copied().collect(), &arrived, &trees.intersection(&take).copied().collect())
                },
                |e, c, err| {
                    // its walks go, walked again at the next open
                    if !e.core.ix.pending.contains_key(&c) {
                        tell_fault(&mut e.core, Some(c), Vec::new(), &err);
                        return e.run(|tx| {
                            walks::forget(tx.core, &c);
                            Ok(())
                        });
                    }
                    e.run(|tx| {
                        walks::forget(tx.core, &c);
                        set_aside(tx, &c, None, &err).map(drop)
                    })
                },
            )?
            .into_iter()
            .any(|p| p);
            // a commit examined again may now await a record kept loose (`set_pending` named it
            // due): learned at the next round's `promote_loose`, though nothing applied; a blob
            // the round held may be one a walk lacks
            if !progressed && !waits::loose_may_be_due(&self.core) && !walks::may_be_due(&self.core) && self.core.ix.walk_trees.is_empty() {
                return Ok(());
            }
        }
    }

    /// Pending and parked commits with their reasons (`Unexamined` from a load until examined).
    pub fn pending(&self) -> Vec<(CommitId, Reason)> {
        self.core.ix.pending.iter().map(|(k, v)| (*k, v.clone())).collect()
    }

    /// The stored bytes of a held commit (applied: its current blob; pending or parked: as
    /// received), for relaying.
    pub fn commit_bytes(&mut self, id: &CommitId) -> Result<Option<Vec<u8>>> {
        let id = *id;
        self.read(|tx| {
            if let Some(b) = tx.get_commit(&id)? {
                return Ok(Some(b.encode()));
            }
            Ok(tx.txn.get_pending(&id)?.map(|p| p.bytes))
        })
    }

    /// The blob ciphertext `id`, if held (pages, chunks, header-list trees).
    pub fn blob(&mut self, id: &BlobId) -> Result<Option<Vec<u8>>> {
        let id = *id;
        self.read(|tx| tx.blobs.get(&id))
    }

    /// Whether commit `id` is applied, not pending, with the body of every part held: a copy
    /// delivered again can bring nothing (`late_parts`).
    pub(crate) fn holds_whole(&self, id: &CommitId) -> bool {
        !self.core.ix.pending.contains_key(id) && self.core.ix.commits.get(id).is_some_and(|m| m.hold_all().iter().all(|h| matches!(h, crate::engine::Hold::Body { .. })))
    }

    /// IDs of applied durable commits (no memory commit), in (`ts`, ID) order.
    pub fn commit_ids(&self) -> Vec<CommitId> {
        let mut v: Vec<(osis_base::Ts, CommitId)> = self.core.ix.commits.iter().filter(|(_, m)| !m.view.memory).map(|(id, m)| (m.view.ts, *id)).collect();
        v.sort();
        v.into_iter().map(|x| x.1).collect()
    }

    /// The one purge author of held commit `id` (spec/history.md §2).
    pub fn commit_purge_author(&self, id: &CommitId) -> Option<Tid> {
        self.core.ix.commits.get(id).map(|m| m.view.purge_author)
    }


    /// The header of an applied commit.
    pub fn header(&self, id: &CommitId) -> Option<Arc<Header>> {
        self.core.ix.commits.get(id).map(|m| m.header.clone())
    }

    /// The commit that created `tid` (`State::creation`).
    pub fn creation(&self, tid: &Tid) -> Option<Creation> {
        self.core.creation(tid)
    }

    /// The thing's last content change (`State::changed`).
    pub fn changed(&self, tid: &Tid) -> Option<Creation> {
        self.core.changed(tid)
    }
}

impl crate::engine::State {
    /// The commit that created `tid`: the oldest held commit carrying its `created.0` that is
    /// valid here (no durable snapshot carries `created.0`, spec/commits.md §2).
    /// `created.0` is kept forever, so every node reading the thing gets that commit; until it
    /// is here (only a snapshot held) `None`.
    pub fn creation(&self, tid: &Tid) -> Option<Creation> {
        let ak = osis_base::Ak::new("created.0").ok()?;
        self.ix.by_aspect.get(&(*tid, ak.clone()))?.iter().find_map(|(_, id)| {
            let m = self.ix.commits.get(id)?;
            let ai = m.aspect(tid, &ak)?;
            let purge_author = m.valid_at(ai).then_some(m.view.purge_author)?;
            Some(Creation { commit: *id, ts: m.header.ts, node: m.header.author, purge_author, received: m.received })
        })
    }

    /// The thing's last content change: of the held content commits (changes, reverts) validly writing one of its aspects other than `created.0` and the
    /// role-class ones, the one shown latest by `min(ts, received)` (an author's clock may
    /// run ahead; `received` is this node's), else its creation. Snapshots are no change, and
    /// ephemeral writes do not count.
    pub fn changed(&self, tid: &Tid) -> Option<Creation> {
        let shown = |c: &Creation| c.ts.wall_ms().min(c.received);
        let mut best = self.creation(tid);
        let aspects = self.aspects_of(tid);
        for ((_, ak), ids) in aspects {
            let a = ak.as_str();
            if !osis_schema::core_types::is_content(a) {
                continue;
            }
            for (ts, id) in ids.iter().rev() {
                // shown <= ts: nothing older can be shown later than the best so far
                if best.as_ref().is_some_and(|b| ts.wall_ms() <= shown(b)) {
                    break;
                }
                let Some(m) = self.ix.commits.get(id) else { continue };
                let valid = m.aspect(tid, ak).is_some_and(|ai| m.valid_at(ai));
                if m.header.kind != Kind::Content || !valid {
                    continue;
                }
                let purge_author = m.view.purge_author;
                let c = Creation { commit: *id, ts: m.header.ts, node: m.header.author, purge_author, received: m.received };
                if best.as_ref().is_none_or(|b| shown(&c) > shown(b)) {
                    best = Some(c);
                }
            }
        }
        best
    }
}

/// Rebuilds `(tid, ak)` from its held bodies under the current judgments, and what it derives.
pub(crate) fn rejoin(tx: &mut Tx<'_>, tid: &Tid, ak: &osis_base::Ak) -> Result<()> {
    atomic::rebuild(tx, tid, ak)?;
    atomic::observe_state(tx, tid, ak)
}

/// Loads the in-memory indexes from the store (open, and after forgetting): from the persisted
/// index when this build wrote it (`engine::index`: commit metas with their validity, the
/// indexes derived from role bodies, perm's reading of each role commit; no part is decoded),
/// else from every commit record, re-judging every delta. `Some(aspects)` when they were
/// rebuilt from the commit records: the aspects whose judgments differ from what the replaced
/// index held (their states follow the old judgments until rebuilt; every aspect with something
/// invalid when that index does not decode).
pub(crate) fn load(tx: &mut Tx<'_>, rebuild: bool) -> Result<Option<Vec<(Tid, osis_base::Ak)>>> {
    if let Some(b) = tx.txn.get_local(records::HLC)?
        && let Ok(a) = <[u8; 8]>::try_from(b.as_slice())
        && let Some(ts) = osis_base::Ts::from_u64(u64::from_be_bytes(a))
    {
        tx.core.hlc.observe(ts);
    }
    crate::sides::load(tx)?;
    let created = tx.scan_rows(records::CREATED, |_, v| {
        let lim = osis_base::Limits::new(8, v.len());
        osis_base::decode(&v, &lim).ok().and_then(|v| CreationRecord::from_value(&v)).ok_or(Error::Corrupt("creation record"))
    })?;
    for r in created {
        let t = r.tid();
        tx.core.ix.held.create(r);
        tx.core.note_record(t);
    }
    let void = tx.scan_keys(records::VOID, "void", CommitId)?;
    tx.core.ix.void.extend(void);
    crate::retention::freed::load(tx)?;
    crate::sync::held::load(tx)?;
    crate::sync::missing::load(tx)?;
    crate::sync::stranded::load(tx)?;
    crate::sync::ground::load(tx)?;
    crate::sync::bodies::load(tx)?;
    carriers::load(tx)?;
    crate::sync::certblobs::load(tx)?;
    crate::per_unit::opened::load(tx)?;
    crate::retention::resnapshots::load(tx)?;
    let vl = tx.scan_rows(records::GONE, |k, v| Ok((k.to_vec(), v)))?;
    for (k, v) in vl {
        let mut r = records::Rd::new(&k);
        let (tid, ak) = (r.tid()?, r.ak()?);
        for o in crate::retention::decode_owned(&v)? {
            tx.core.ix.gone.insert((tid, ak.clone()), o);
        }
    }
    let secrets = tx.scan_rows(crate::engine::records::SECRETS, |k, v| {
        let t = Tid::from_bytes(k.try_into().map_err(|_| Error::Corrupt("secrets"))?);
        Ok((t, crate::engine::secrets::decode_epochs(&v)?))
    })?;
    tx.core.ix.secrets.extend(secrets);
    // the `keys.0` parts that wrote a keyset, kept once their bodies dropped or went missing
    let parts = tx.scan_rows(records::OWN_SECRETS, |k, _| {
        let bad = || Error::Corrupt("own secrets");
        let (t, c) = k.split_at_checked(15).ok_or_else(bad)?;
        Ok((Tid::from_bytes(t.try_into().map_err(|_| bad())?), CommitId(c.try_into().map_err(|_| bad())?)))
    })?;
    for (t, c) in parts {
        tx.core.ix.keyset_parts.insert(t, c);
    }
    let unmakings = tx.scan_rows(records::UNMAKINGS, |k, _| {
        let bad = || Error::Corrupt("unmakings");
        let (c, t) = k.split_at_checked(32).ok_or_else(bad)?;
        Ok((CommitId(c.try_into().map_err(|_| bad())?), Tid::from_bytes(t.try_into().map_err(|_| bad())?)))
    })?;
    for x in unmakings {
        tx.core.ix.unmakings.insert(x);
    }
    // one record per AK; a schema's AKs share one `Arc`
    let mut schemas = BTreeMap::new();
    let mut parsed: BTreeMap<Vec<u8>, std::sync::Arc<osis_schema::Schema>> = BTreeMap::new();
    tx.scan(records::SCHEMAS, |k, v| {
        let ak = std::str::from_utf8(k).map_err(|_| Error::Corrupt("schema key"))?.to_string();
        let s = match parsed.get(&v) {
            Some(s) => s.clone(),
            None => {
                let bad = |_| Error::Corrupt("schema");
                let value = osis_base::decode(&v, &osis_base::Limits::default()).map_err(bad)?;
                let s = std::sync::Arc::new(osis_schema::Schema::from_value(&value).map_err(|_| Error::Corrupt("schema"))?);
                parsed.insert(v, s.clone());
                s
            }
        };
        schemas.insert(ak, s);
        Ok(())
    })?;
    tx.core.schemas.extend(schemas);
    let forgotten = tx.scan_rows(records::FORGOTTEN, |k, v| {
        let bad = || Error::Corrupt("forgotten row");
        let mut r = records::Rd::new(k);
        let (tid, ak) = (r.tid()?, r.ak()?);
        let ts = v.try_into().map_err(|_| bad()).and_then(|b: [u8; 8]| osis_base::Ts::from_u64(u64::from_be_bytes(b)).ok_or_else(bad))?;
        Ok(((tid, ak), ts))
    })?;
    for (k, ts) in forgotten {
        tx.core.ix.forgotten.insert(k, ts);
    }
    crate::retention::names::load(tx)?;
    crate::retention::handed::load(tx)?;
    // a rebuild's `index::write_all` drops the rows and fills them again
    crate::engine::refs::kept::load(tx)?;
    let fast = !rebuild && crate::engine::index::current(tx)?;
    let old = if fast { None } else { crate::engine::index::old_judgments(tx)? };
    if fast {
        {
            let _s = osis_base::costs::span("open: index");
            crate::engine::index::load(tx)?;
        }
        let _s = osis_base::costs::span("open: adapt");
        // perm's inputs: the grant writes of the role commits, oldest first, from what the
        // index keeps of their bodies
        let mut grants = crate::engine::index::load_perm(tx)?;
        let mut ids: Vec<(osis_base::Ts, CommitId)> = tx.core.ix.commits.iter().filter(|(_, m)| m.view.kind.is_role()).map(|(id, m)| (m.view.ts, *id)).collect();
        ids.sort();
        for (_, id) in ids {
            // the view, not the header
            let Some((v, path)) = tx.core.ix.commits.get(&id).map(|m| (m.view.clone(), m.header.path.clone())) else { continue };
            // every row is what its record reads now (rewritten with it: late parts, drops;
            // `Engine::check_index` compares them)
            let parts = grants.remove(&id).ok_or(Error::Corrupt("grants row missing"))?;
            validity::hold_role_commit(tx.core, &v, &path, &id, &parts);
        }
        // what each addendum says, from its row
        for (id, parts) in crate::engine::index::load_addenda(tx)? {
            let Some(v) = tx.core.ix.commits.get(&id).map(|m| m.view.clone()) else { continue };
            validity::index_addenda(tx.core, osis_perm::Point { ts: v.ts, node: v.author, commit: id }, &parts);
        }
        drop(_s);
    } else {
        // applied commits, each record decoded once per write of it (`Core::decoded`, kept as
        // `Tx::get_commit` reads it)
        let recs = tx.scan_rows(records::COMMIT, |k, v| Ok((CommitId(k.try_into().map_err(|_| Error::Corrupt("commit record key"))?), v.to_vec())))?;
        let mut bodies = Vec::new();
        let mut snaps = Vec::new();
        for (id, bytes) in recs {
            let at = tx.commit_stamp(&id);
            let (head, stored) = match tx.core.decoded.record_read(&id, at, &bytes) {
                Some(b) => (crate::engine::index::parse_head(&bytes)?.0, b),
                None => {
                    let (head, b) = decode_commit_record(&bytes)?;
                    let b = Arc::new(b);
                    tx.core.decoded.keep_record(id, at, b.clone(), &bytes);
                    (head, b)
                }
            };
            let blob = Arc::unwrap_or_clone(stored);
            if blob.id() != id {
                return Err(Error::Corrupt("commit record key"));
            }
            let h = Arc::new(blob.header.clone());
            let valid = vec![true; h.aspects.len()];
            let missing = (0..h.aspects.len()).filter(|ai| blob.part(*ai).is_none() && !head.dropped.contains_key(ai) && !head.stripped.contains(ai)).collect();
            // the paths of a split commit's things as the held keys and secrets open them, again
            // as the secrets load (`paths::settle`)
            let m = Meta::new(h.clone(), paths::decided(tx.core, &h, &blob.keys), valid, head, missing);
            // what a dropped part judged, kept in its record (`Dropped::role`)
            for (ai, d) in m.dropped_parts() {
                if let Some(r) = d.role {
                    tx.core.ix.rotation_role.insert((id, ai), r);
                }
            }
            atomic::index_commit(tx.core, &id, &m.view, &h);
            tx.core.put_meta(id, m);
            if blob.header.kind.is_compaction() {
                snaps.push(blob.clone());
            }
            if blob.header.kind.is_role() || blob.header.aspects.iter().any(|a| a.ak.as_str() == osis_commit::retention::RETENTION || osis_schema::core_types::is_addenda(a.ak.as_str())) {
                bodies.push(blob);
            }
        }
        // snapshots: their frontiers (the bodies carrying a write, `retention::carriers`) and
        // the writes they carry whose own delta was never received
        // (a part a piece at a time)
        for blob in snaps {
            let id = blob.id();
            // a part held as its leftover has no slot in the blob (`retention::leftover`)
            let stripped: Vec<usize> = tx.core.ix.commits.get(&id).map(|m| m.stripped_parts().collect()).unwrap_or_default();
            let ais: BTreeSet<usize> = blob.parts.iter().map(|p| p.ai).chain(stripped).collect();
            for ai in ais {
                let Some(a) = blob.header.aspects.get(ai) else { continue };
                let mut carried = crate::retention::snapshot::Carried::default();
                if let Some(g) = each_held_piece(tx, &id, ai, &mut |_, f| {
                    carried.add(&f);
                    Ok(())
                })?
                .flatten()
                {
                    atomic::note_snapshot(tx.core, &a.tid, &a.ak, blob.header.ts, &id, g);
                    atomic::note_carried(tx.core, &a.tid, &a.ak, &id, carried);
                }
            }
        }
        // what is a whole replace (`Hold::Body::whole`), from each held plain body on an own aspect
        let plain: Vec<(CommitId, Arc<crate::engine::View>)> = tx.core.ix.commits.iter().filter(|(_, m)| m.view.kind == Kind::Content && !m.view.memory).map(|(id, m)| (*id, m.view.clone())).collect();
        for (id, view) in plain {
            let own = |ai: usize| view.aspects.get(ai).is_some_and(|a| crate::retention::snapshot::own_aspect(&a.ak));
            let whole: BTreeSet<usize> = held_parts_at(tx, &id, &own)?.into_iter().filter(|(_, d)| matches!(d, Decoded::Delta(x) if crate::retention::snapshot::replaces(&x.fragment))).map(|(ai, _)| ai).collect();
            // judged by the header as apply judges it (decoded only where a part replaces)
            if let Some(mut m) = tx.core.ix.commits.get(&id).cloned().filter(|m| whole.iter().any(|ai| view.aspects.get(*ai).is_some_and(|a| crate::retention::snapshot::may_replace_whole(&m.header, &a.ak)))) {
                for ai in whole {
                    m.set_whole(ai);
                }
                tx.core.put_meta(id, m);
            }
        }
        // perm inputs from role bodies, oldest first
        bodies.sort_by_key(|b| b.header.ts);
        for b in bodies {
            let id = b.id();
            let at = tx.commit_stamp(&id);
            let mut parts = Vec::new();
            for p in &b.parts {
                parts.push((p.ai, (*decoded_part(tx, &b.header, &id, at, p)?).clone()));
            }
            let read = PartsRead::of(&b.header, &parts);
            validity::note_required(tx.core, &b.header, &id, &read);
            validity::note_settings(tx.core, &b.header, &id, &parts);
            validity::note_addenda(tx.core, &b.header, &id, &parts);
            if !b.header.kind.is_role() {
                continue;
            }
            for (ai, d) in &parts {
                if let (Some(a), Decoded::Delta(d)) = (b.header.aspects.get(*ai), d)
                    && a.ak.as_str() == "secrets.0"
                {
                    keys::note_boxes_to(tx.core, &a.tid, &d.fragment);
                }
            }
            let (v, path) = tx.core.ix.commits.get(&id).map(|m| (m.view.clone(), m.header.path.clone())).ok_or(Error::Corrupt("commit meta"))?;
            validity::hold_role_commit(tx.core, &v, &path, &id, read.perm());
            #[cfg(debug_assertions)]
            tx.core.rebuilt_perm.insert(id, read.perm().clone());
        }
    }
    // the role commits given to the walk at once (held one by one, each update would judge the
    // grants anew)
    tx.core.update_timelines();
    // which things are actors, before any box opens: a holder shown to be no actor holds
    // nothing for keys (`keys::refresh_actor`; with every commit's validity, a rebuild's
    // re-judging below re-derives what flips); the step keys of every `keys.0` held
    let actors: BTreeSet<Tid> = tx.core.ix.aspect_things.get(&crate::flows::ak("actor.0")?).into_iter().flatten().copied().collect();
    keys::refresh_actor(tx, &actors)?;
    let mut things: BTreeSet<Tid> = tx.core.ix.keyset_parts.keys().copied().collect();
    things.extend(tx.core.ix.aspect_things.get(&crate::flows::ak("keys.0")?).into_iter().flatten().copied());
    keys::refresh_keys_state(tx, &things)?;
    // a commit read before the record it needs (a nested grant write `ts`-ordered before its
    // grant: another node's clock) is derived now, as it was when that record arrived
    validity::resolve_unresolved(tx)?;
    if fast {
        let _s = osis_base::costs::span("open: walks");
        crate::engine::index::update_timelines_loaded(tx)?;
    }
    // what the reading defeats, before anything reads a keyset
    crate::sides::defeat(tx.core, None);
    // what the loaded names keep (`Core::judge_gives`; a rebuild's are judged as noted)
    tx.core.judge_names();
    crate::rotation::load_lost(tx)?;
    crate::rotation::claimed::load(tx)?;
    crate::rotation::load_kept(tx)?;
    crate::retention::leaving::load(tx)?;
    let mut pend = Vec::new();
    tx.each_pending(|id, p| pend.push((id, p.kind)))?;
    for (id, k) in pend {
        set_pending(tx, &id, Some((if k == PendingKind::Parked { Reason::Parked } else { Reason::Unexamined }, None)));
    }
    // each examined once by the open's `settle_outside`
    crate::retention::destroy::load(tx, fast)?;
    // derived indexes from states (secrets: persisted, read again on a rebuild once its
    // re-judge settled the node's roles they are judged by, below)
    let aspects = tx.txn.all_aspects()?;
    for (tid, ak) in aspects {
        match ak.as_str() {
            // what observing a `keys.0` state derives is the delete hints it ends, which a load
            // reads from the index or not at all (a rebuild holds none to end)
            "keys.0" => {}
            "secrets.0" => {}
            _ => atomic::observe_state(tx, &tid, &ak)?,
        }
    }
    if !fast {
        // the held keysets as the stored verdicts give them, which the re-judge reads (heads)
        let things: BTreeSet<Tid> = tx.core.ix.commits.values().flat_map(|m| m.view.aspects.iter().filter(|a| matches!(a.ak.as_str(), "keys.0" | "secrets.0")).map(|a| a.tid)).collect();
        keys::rebuild_keysets(tx, &things)?;
        validity::rejudge_all(tx, false, &mut BTreeSet::new())?;
        // the held keysets and boxes from the valid `keys.0` and `secrets.0` parts, now judged
        keys::rebuild_keysets(tx, &things)?;
        // the `secrets.0` states read again under the roles the re-judge settled, by the open's
        // sweep (what the live node reads them by): before it, a removal not yet judged removes
        // nobody, and its boxes would give back what the node dropped on
        // losing access; what they open is judged in turn
        crate::flows::reopen_all(tx)?;
        if tx.core.stale() {
            validity::rejudge_all(tx, false, &mut BTreeSet::new())?;
        }
    }
    if fast {
        return Ok(None);
    }
    // aspects whose judgments changed with the rules (or that hold anything invalid when the
    // old judgments are unknown)
    let mut stale: BTreeSet<(Tid, osis_base::Ak)> = BTreeSet::new();
    for (id, m) in tx.core.ix.commits.iter() {
        for (ai, a) in m.view.aspects.iter().enumerate() {
            let now = m.valid_at(ai);
            let was = old.as_ref().map(|o| o.get(id).and_then(|v| v.get(ai)).copied().unwrap_or(true));
            if was.map_or(!now, |w| w != now) {
                stale.insert((a.tid, a.ak.clone()));
            }
        }
    }
    stale.retain(|(_, ak)| !validity::perm_ak(ak.as_str()));
    crate::engine::edits::rebuild(tx)?;
    Ok(Some(stale.into_iter().collect()))
}

/// Rebuilds what the waits read after a load: the commits reading-only secrets came from. A load
/// is no arrival: what the index replayed wakes nothing.
pub(crate) fn load_waits(core: &mut crate::engine::Core) {
    core.ix.held.take_records();
    waits::load_reading(core);
}

/// Bytes to read decode-only, as checked: the delta of a part of a blob `examine` accepted
/// (`Exam::Ready`) or of a stored commit record, or a stored state, state page or leftover body
/// (`state::encode`'s snapshot bytes). A record holds only parts `examine` checked in full: bad,
/// junk, unjudged and waiting parts leave the blob before `Tx::put_commit`, and every rewrite of a
/// record only removes parts; a state is this node's own encoding, canonical as written. The
/// engine's one `Checked::verified` (tools/policy.py).
pub(crate) fn checked(bytes: &[u8]) -> osis_crdt::Checked<'_> {
    osis_crdt::Checked::verified(bytes)
}

/// Decodes the parts of a stored commit record (or of one about to be stored: a blob `examine`
/// accepted) whole, decode-only (`checked`, `osis_commit::read_part_whole`).
fn examine_stored<'p, R: Reads + ?Sized>(tx: &mut R, h: &Header, parts: impl IntoIterator<Item = &'p osis_commit::Part>, id: &CommitId) -> Result<Vec<(usize, Decoded)>> {
    let mut out = Vec::new();
    let mut interner = Interner::new();
    for p in parts {
        let a = h.aspects.get(p.ai).ok_or(Error::Corrupt("part index"))?;
        let dedup = tx.st().dedup(&a.tid).ok_or(Error::Corrupt("dedup"))?;
        let mut blobs = crate::engine::reads::Fetch(tx);
        let mut paged = BlobReader::new(&dedup, &mut blobs);
        let reader: &mut dyn osis_crdt::PageSource = &mut paged;
        out.push((p.ai, osis_commit::read_part_whole(h, id, p.ai, checked(&p.delta), &mut interner, Some(reader)).map_err(|_| Error::Corrupt("stored delta"))?));
    }
    Ok(out)
}

/// What perm's adaptation reads of a held role commit: its held `roles.0` parts.
pub(crate) fn perm_parts(tx: &mut Tx<'_>, id: &CommitId) -> Result<validity::PermParts> {
    // the header decoded only for a held record
    let Some(h) = tx.core.ix.commits.get(id).map(|m| m.header.clone()) else { return Ok(validity::PermParts::default()) };
    let Some(blob) = tx.get_commit(id)? else { return Ok(validity::PermParts::default()) };
    perm_parts_of(tx, id, &h, &blob)
}

/// `perm_parts` of a commit record's blob (`h`: its resolved header).
pub(crate) fn perm_parts_of(tx: &mut Tx<'_>, id: &CommitId, h: &Header, blob: &CommitBlob) -> Result<validity::PermParts> {
    let perm = blob.parts.iter().filter(|p| h.aspects.get(p.ai).is_some_and(|a| validity::grant_ak(a.ak.as_str())));
    Ok(validity::PermParts::of(h, &examine_stored(tx, h, perm, id)?))
}

/// The decoded part of a held commit on aspect `ai`.
pub(crate) fn held_part<R: Reads + ?Sized>(tx: &mut R, id: &CommitId, ai: usize) -> Result<Option<Decoded>> {
    Ok(held_parts_at(tx, id, &|x| x == ai)?.pop().map(|x| x.1))
}

/// The fragment of a held commit's part on aspect `ai`.
pub(crate) fn held_fragment<R: Reads + ?Sized>(tx: &mut R, id: &CommitId, ai: usize) -> Result<Option<osis_crdt::Fragment>> {
    Ok(held_part(tx, id, ai)?.map(Decoded::into_fragment))
}

/// The fragment of the part of commit `id` on aspect `ai` its record holds (never a leftover):
/// what a state stored as that body reads (`engine::state::Stored::Body`).
pub(crate) fn stored_fragment<R: Reads + ?Sized>(tx: &mut R, id: &CommitId, ai: usize) -> Result<Option<osis_crdt::Fragment>> {
    let Some(stored) = tx.get_commit(id)? else { return Ok(None) };
    let Some(p) = stored.part(ai) else { return Ok(None) };
    let Some(header) = tx.st().ix.commits.get(id).map(|m| m.header.clone()) else { return Ok(None) };
    let at = tx.commit_stamp(id);
    Ok(Some((*decoded_part(tx, &header, id, at, p)?).clone().into_fragment()))
}

/// Streams the held part of commit `id` on aspect `ai` a piece at a time (`atomic::stream_stored`:
/// the skeleton, then its pages; joining the pieces is joining the part): what reads a part
/// element by element holds about one page of it. `None` when no part is held, else a snapshot's
/// frontiers and `Absorbed`. A stripped part (`Hold::Leftover`) is its leftover, one piece
/// (`retention::leftover`).
pub(crate) fn each_held_piece<R: Reads + ?Sized>(tx: &mut R, id: &CommitId, ai: usize, f: &mut dyn FnMut(&mut R, osis_crdt::Fragment) -> Result<()>) -> Result<Option<Option<crate::engine::Gives>>> {
    each_held_page(tx, id, ai, None, &mut |tx, p| f(tx, atomic::piece_fragment(p)))
}

/// `each_held_piece` handing over the pieces themselves, only the pages `want` names (a
/// stripped part's leftover is one skeleton).
pub(crate) fn each_held_page<R: Reads + ?Sized>(tx: &mut R, id: &CommitId, ai: usize, want: Option<osis_crdt::Want<'_>>, f: &mut dyn FnMut(&mut R, osis_crdt::Piece) -> Result<()>) -> Result<Option<Option<crate::engine::Gives>>> {
    let Some((h, stripped)) = tx.st().ix.commits.get(id).map(|m| (m.header.clone(), m.stripped(ai))) else { return Ok(None) };
    let Some(a) = h.aspects.get(ai) else { return Ok(None) };
    if stripped {
        let Some(l) = crate::retention::leftover::get(tx, &a.tid, &a.ak, id, ai)? else { return Err(Error::Corrupt("leftover missing")) };
        f(tx, osis_crdt::Piece::Skeleton(l.fragment))?;
        return Ok(Some(l.gives));
    }
    let Some(blob) = tx.get_commit(id)? else { return Ok(None) };
    let Some(p) = blob.part(ai) else { return Ok(None) };
    let dedup = tx.st().dedup(&a.tid).ok_or(Error::Corrupt("dedup"))?;
    // counted with its pages (`atomic::SharedPages`)
    osis_base::costs::count("stream: bytes", p.delta.len() as u64);
    Ok(Some(atomic::stream_stored(tx, &h, id, ai, checked(&p.delta), &dedup, want, f)?))
}

/// The held part of commit `id` on aspect `ai` at `at`'s positions (`Fragment::positions_at`), with
/// what `each_held_piece` returns: one read of `PartAt`.
pub(crate) fn held_part_at<R: Reads + ?Sized>(tx: &mut R, id: &CommitId, ai: usize, at: &osis_crdt::Fragment) -> Result<(osis_crdt::Fragment, Option<Option<crate::engine::Gives>>)> {
    let mut p = PartAt::open(tx, id, ai)?;
    let f = p.at(tx, at)?;
    Ok((f, p.gives))
}

/// The held part of commit `id` on aspect `ai`, open to be read at positions (`at`): its root
/// and tables decoded once (`osis_crdt::Opened`), and each read fetching the pages holding its
/// positions alone (`PageIndex`, found by the first read of the part and kept per write of its
/// record, `Core::decoded`). A read costs its positions' pages, flat in the part's size, and a
/// judgement reading many groups of positions decodes the root once
/// (`retention::snapshot::covered_body`).
pub(crate) struct PartAt {
    /// What `each_held_piece` returns: `None` when no part is held, else a snapshot's frontiers
    /// and `Absorbed`.
    pub gives: Option<Option<crate::engine::Gives>>,
    how: PartHow,
}

enum PartHow {
    /// No part held.
    None,
    /// A part with no pages, decoded whole once per write of its record (`Core::decoded`).
    Whole(Arc<Decoded>),
    /// A stripped part's leftover.
    Leftover(osis_crdt::Fragment),
    /// A paged part: its root, and its page index.
    Paged { opened: Box<osis_crdt::Opened>, index: Arc<osis_crdt::PageIndex>, dedup: osis_crypto::Secret32 },
}

impl PartAt {
    pub(crate) fn open<R: Reads + ?Sized>(tx: &mut R, id: &CommitId, ai: usize) -> Result<PartAt> {
        let none = PartAt { gives: None, how: PartHow::None };
        let Some((h, stripped)) = tx.st().ix.commits.get(id).map(|m| (m.header.clone(), m.stripped(ai))) else { return Ok(none) };
        let Some(a) = h.aspects.get(ai) else { return Ok(none) };
        if stripped {
            let Some(l) = crate::retention::leftover::get(tx, &a.tid, &a.ak, id, ai)? else { return Err(Error::Corrupt("leftover missing")) };
            return Ok(PartAt { gives: Some(l.gives), how: PartHow::Leftover(l.fragment) });
        }
        let Some(p) = tx.get_commit(id)?.and_then(|b| b.part(ai).cloned()) else { return Ok(none) };
        let stamp = tx.commit_stamp(id);
        let mut kept = tx.decoded().page_index(id, stamp, &p);
        // a paged part's index is stored beside it since its apply: a session streams no page to
        // find the pages of a position
        if kept.is_none() {
            let x = match stored_page_index(tx, id, ai)? {
                Some(x) => x,
                None => {
                    let mut x = osis_crdt::PageIndex::default();
                    each_held_page(tx, id, ai, None, &mut |_, piece| {
                        x.add(&piece);
                        Ok(())
                    })?;
                    x
                }
            };
            let x = Arc::new(x);
            tx.decoded().keep_page_index(*id, stamp, &p, x.clone());
            kept = Some(x);
        }
        let index = kept.ok_or(Error::Corrupt("page index"))?;
        // a part with no pages is its skeleton: read decoded once per write of its record, not
        // streamed whole at each read
        if index.unpaged() {
            let d = decoded_part(tx, &h, id, stamp, &p)?;
            let gives = match &*d {
                Decoded::Snapshot(x) => Some((x.frontiers.clone(), x.absorbed.iter().map(|(c, t)| (*c, *t)).collect(), x.facts.clone())),
                Decoded::Delta(_) => None,
            };
            return Ok(PartAt { gives: Some(gives), how: PartHow::Whole(d) });
        }
        let dedup = tx.st().dedup(&a.tid).ok_or(Error::Corrupt("dedup"))?;
        // counted with its pages (`atomic::TxPages`)
        osis_base::costs::count("stream: bytes", p.delta.len() as u64);
        let (opened, gives) = atomic::open_stored(tx, &h, id, ai, checked(&p.delta), &dedup)?;
        Ok(PartAt { gives: Some(gives), how: PartHow::Paged { opened: Box::new(opened), index, dedup } })
    }

    /// The part at `at`'s positions.
    pub(crate) fn at<R: Reads + ?Sized>(&mut self, tx: &mut R, at: &osis_crdt::Fragment) -> Result<osis_crdt::Fragment> {
        match &mut self.how {
            PartHow::None => Ok(osis_crdt::Fragment::default()),
            PartHow::Whole(d) => Ok(d.fragment().positions_at(at)),
            PartHow::Leftover(f) => Ok(f.positions_at(at)),
            PartHow::Paged { opened, index, dedup } => {
                let mut part = opened.skeleton().positions_at(at);
                let wanted = index.wanted(at);
                atomic::stream_opened(tx, opened, dedup, &|path: &[osis_crdt::Step], x: &[usize]| wanted.wants(path, x), &mut |p| {
                    part.join(atomic::piece_fragment(p).positions_at(at));
                })?;
                Ok(part)
            }
        }
    }
}

/// The root of the held part of commit `id` on aspect `ai`: its skeleton, no page read (a
/// stripped part's leftover whole). What its root's own writes read (a whole reset).
pub(crate) fn held_root<R: Reads + ?Sized>(tx: &mut R, id: &CommitId, ai: usize) -> Result<Option<osis_crdt::Fragment>> {
    let mut root = None;
    let none = |_: &[osis_crdt::Step], _: &[usize]| false;
    let held = each_held_page(tx, id, ai, Some(&none), &mut |_, p| {
        if let osis_crdt::Piece::Skeleton(f) = p {
            root = Some(f);
        }
        Ok(())
    })?;
    Ok(held.and(root))
}

fn page_index_key(id: &CommitId, ai: usize) -> Vec<u8> {
    [crate::engine::records::PAGE_INDEX, &id.0[..], &(ai as u32).to_be_bytes()].concat()
}

/// The stored page index of part `ai` of commit `id` (`put_page_index`), if it has one: a paged
/// part applied here.
pub(crate) fn stored_page_index<R: Reads + ?Sized>(tx: &mut R, id: &CommitId, ai: usize) -> Result<Option<osis_crdt::PageIndex>> {
    match tx.local(&page_index_key(id, ai))? {
        Some(b) => Ok(Some(osis_crdt::PageIndex::from_bytes(&b)?)),
        None => Ok(None),
    }
}

/// Keeps the page index of paged part `ai` of commit `id`, in the commit's class.
pub(crate) fn put_page_index(tx: &mut Tx<'_>, id: &CommitId, ai: usize, x: &osis_crdt::PageIndex) -> Result<()> {
    let memory = tx.is_memory_commit(id);
    let (k, v) = (page_index_key(id, ai), x.to_bytes());
    tx.in_class(memory, |tx| Ok(tx.txn.put_local(&k, &v, osis_store::Shred::No)?))
}

/// Forgets the page index of part `ai` of commit `id` (its body goes), every part's with `None`.
pub(crate) fn remove_page_index(tx: &mut Tx<'_>, id: &CommitId, ai: Option<usize>) -> Result<()> {
    match ai {
        Some(ai) => drop(tx.txn.remove_local(&page_index_key(id, ai), osis_store::Shred::Yes)?),
        None => {
            let prefix = [crate::engine::records::PAGE_INDEX, &id.0[..]].concat();
            for (k, _) in tx.txn.scan_local(&prefix, &[], usize::MAX)? {
                tx.txn.remove_local(&k, osis_store::Shred::Yes)?;
            }
        }
    }
    Ok(())
}

/// Whether commit `id` holds a body on aspect `ai` to read (what `each_held_piece` reads): a
/// part in its stored blob, or its leftover.
pub(crate) fn stores_part<R: Reads + ?Sized>(tx: &mut R, id: &CommitId, ai: usize) -> Result<bool> {
    if tx.st().ix.commits.get(id).is_some_and(|m| m.stripped(ai)) {
        return Ok(true);
    }
    Ok(tx.get_commit(id)?.is_some_and(|b| b.part(ai).is_some()))
}

/// Decoded parts of a held commit on the aspects `keep` selects, with their part indexes (a
/// stripped part as its leftover).
pub(crate) fn held_parts_at<R: Reads + ?Sized>(tx: &mut R, id: &CommitId, keep: &dyn Fn(usize) -> bool) -> Result<Vec<(usize, Decoded)>> {
    let Some(stored) = tx.get_commit(id)? else { return Ok(Vec::new()) };
    let Some((header, stripped)) = tx.st().ix.commits.get(id).map(|m| (m.header.clone(), (0..m.parts()).filter(|ai| keep(*ai) && m.stripped(*ai)).collect::<Vec<_>>())) else { return Ok(Vec::new()) };
    // each stored part decoded once per write of the record (`Core::decoded`)
    let at = tx.commit_stamp(id);
    let mut out = Vec::new();
    for p in stored.parts.iter().filter(|p| keep(p.ai)) {
        let d = decoded_part(tx, &header, id, at, p)?;
        out.push((p.ai, (*d).clone()));
    }
    // cost tests: bodies read, decoded or kept
    osis_base::costs::count("part read", out.len() as u64);
    for ai in stripped {
        let Some(a) = header.aspects.get(ai) else { continue };
        let Some(l) = crate::retention::leftover::get(tx, &a.tid, &a.ak, id, ai)? else { return Err(Error::Corrupt("leftover missing")) };
        let d = leftover_part(l);
        let at = out.partition_point(|x| x.0 < ai);
        out.insert(at, (ai, d));
    }
    Ok(out)
}

/// Stored part `p` of commit `id` (header `header`, record stamp `at`) decoded, once per write
/// of the record (`Core::decoded`).
fn decoded_part<R: Reads + ?Sized>(tx: &mut R, header: &Header, id: &CommitId, at: u64, p: &osis_commit::Part) -> Result<Arc<Decoded>> {
    if let Some(d) = tx.decoded().part(id, at, p) {
        return Ok(d);
    }
    drop(osis_base::costs::span("part decode"));
    let d = Arc::new(examine_stored(tx, header, [p], id)?.pop().map(|x| x.1).ok_or(Error::Corrupt("stored delta"))?);
    tx.decoded().keep_part(*id, at, p, d.clone());
    Ok(d)
}

/// A commit as a thing's time (`Engine::creation`, `Engine::changed`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Creation {
    pub commit: CommitId,
    pub ts: osis_base::Ts,
    pub node: Tid,
    pub purge_author: Tid,
    pub received: Time,
}

#[cfg(test)]
mod tests {
    // spec/wire.md §4 field 1: the first form names the record's key, the second any other; a
    // second form naming the record's key, or a first form on a record holding none, is invalid
    // whole (two encodings of one signing, or none)
    #[test]
    fn a_author_form_names_one_key() {
        use osis_base::{CreationRecord, SignKey, Tid};
        let keyed = CreationRecord::with_key(osis_base::SignKey([3; 32]), [0; 32]);
        let minted = CreationRecord::with_admin(Tid::from_bytes([1; 15]), [0; 32]);
        let (own, other) = (SignKey([3; 32]), SignKey([4; 32]));
        assert_eq!(super::named_key(None, &keyed).ok(), Some(own));
        assert_eq!(super::named_key(Some(other), &keyed).ok(), Some(other));
        assert_eq!(super::named_key(Some(other), &minted).ok(), Some(other));
        assert!(super::named_key(Some(own), &keyed).is_err(), "the record's key in the second form");
        assert!(super::named_key(None, &minted).is_err(), "the first form with no record key");
    }

    use crate::local_peer::LocalPeer;
    use crate::{Ingested, Mutation};
    use osis_base::{Ak, Role, Value, Time};
    use osis_crdt::{Op, PathOp, PathSeg};
    use osis_schema::Codec;
    use osis_schema::core_types as ct;

    // spec/validity.md §1; spec/commits.md §2: the role content rules bind writers
    // only; a received commit breaking them is applied and judged by perm per grant write, so
    // delivery order cannot change the held set.
    #[test]
    fn content_rules_writer_side_only() {
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let p0 = &mut lp.peers[0];
        let me = p0.engine.tid();
        let mut m = Mutation::new();
        let t = p0.engine.new_thing(&mut m, me);
        m.set(t, &Ak::new("x:a.0").unwrap(), &Value::Int(1)).unwrap();
        p0.commit(m).unwrap();
        // peer 1 holds t: it follows t's role entries as a stub until it reads t (once told of its
        // grant below)
        lp.hold_at(1, t);
        let b = lp.peers[1].engine.tid();
        let c = osis_base::Tid::from_bytes([7; 15]);
        let mut m = Mutation::new();
        for x in [b, c] {
            let e = ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None };
            m.op(t, &ct::ROLES, PathOp { path: vec![PathSeg::Key(Value::Weak(x))], op: Op::Set(e.to_value()) }).unwrap();
        }
        lp.peers[0].engine.core.skip_writer_rules = true;
        let id = lp.peers[0].commit(m).unwrap().unwrap();
        // peer 1, told of its grant, finds t
        let pk = lp.peers[0].engine.package(&id).unwrap().unwrap();
        for p in lp.packages_for(0, 1).unwrap() {
            if p.id != id {
                lp.deliver(1, &p).unwrap();
            }
        }
        assert_eq!(lp.deliver(1, &pk).unwrap(), Ingested::Applied(id));
        assert_eq!(lp.peers[1].engine.roster(&t), lp.peers[0].engine.roster(&t));
    }

    // spec/sync-judgement.md §4 (Dropped bodies): a copy of a held commit bringing nothing new
    // forgets nothing, so a thing it writes on stays brought (`Core::unreceived_on`; failed: its
    // discarded copy counted as never received)
    #[test]
    fn a_copy_bringing_nothing_leaves_its_things_brought() {
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let me = lp.peers[0].engine.tid();
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, me);
        let c = lp.peers[0].commit(m).unwrap().unwrap();
        let pk = lp.peers[0].engine.package(&c).unwrap().unwrap();
        let e = &mut lp.peers[1].engine;
        e.passes_in_flight(&Default::default()).unwrap();
        e.open_pass();
        lp.deliver_any(1, &pk).unwrap();
        assert!(lp.peers[1].engine.core.brought.contains_key(&t), "control: brought");
        let mut none = osis_commit::CommitBlob::decode(&pk.bytes).unwrap();
        none.parts.clear();
        let out = lp.peers[1].engine.run(|tx| super::late_parts(tx, &c, none)).unwrap();
        assert_eq!(out, Ingested::Duplicate(c));
        assert!(lp.peers[1].engine.core.brought.contains_key(&t), "still brought");
    }

    // spec/permissions.md §1.3 (record grant), spec/validity.md §1: a writer of X mints A, B and C with admin X in one
    // commit; the commit is valid wherever applied. It gets no admin on them by doing so, and with
    // a mint admin it may not write the same minting fails the local check.
    #[test]
    fn things_minted_in_one_commit() {
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (a0, a1) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid());
        let reg = Ak::new("x:a.0").unwrap();
        let mut things = Vec::new();
        for _ in 0..2 {
            let t = lp.peers[0].engine.new_actor(a0).unwrap();
            lp.hold(t);
            things.push(t);
        }
        let (x, y) = (things[0], things[1]);
        // peer 1 writes in x, which it holds: it opens it
        lp.peers[0].engine.grant(&x, &a1, &ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        lp.sync_all().unwrap();
        let p1 = &mut lp.peers[1];
        p1.engine.hold(osis_base::Strong(x)).unwrap();
        let mut m = Mutation::new();
        let made: Vec<osis_base::Tid> = (0..3).map(|_| p1.engine.new_thing(&mut m, x)).collect();
        for (i, t) in made.iter().enumerate() {
            m.set(*t, &reg, &Value::Int(i as i64 + 1)).unwrap();
            m.op(x, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(*t)) }).unwrap();
        }
        let id = p1.commit(m).unwrap().unwrap();
        let pk = lp.package_carried(1, 0, &id).unwrap().unwrap();
        assert_eq!(lp.deliver(0, &pk).unwrap(), Ingested::Applied(id));
        lp.fetch(0).unwrap();
        let p0 = &mut lp.peers[0];
        assert!(p0.engine.core.ix.commits.get(&id).unwrap().valid().iter().all(|v| *v));
        assert!(p0.engine.pending().is_empty());
        for (i, t) in made.iter().enumerate() {
            assert!(p0.engine.creation(t).is_some());
            assert_eq!(p0.engine.get(t, &reg).unwrap(), Some(Value::Int(i as i64 + 1)));
        }
        // a writer of X gets no admin on what it mints with X: no grants there
        let adm = ct::Grant { role: Role::Admin, until: None, may_grant: false, retain: false, floor: None };
        let p1 = &mut lp.peers[1];
        let mut m = Mutation::new();
        let t = m.create(p1.engine.thing_record(x, None));
        m.op(t, &ct::ROLES, PathOp { path: vec![PathSeg::Key(Value::Weak(a1))], op: Op::Set(adm.to_value()) }).unwrap();
        assert!(matches!(p1.commit(m), Err(crate::Error::Permission { .. })));
        // with admin Y (no role there) the minting is refused
        let mut m = Mutation::new();
        p1.engine.new_thing(&mut m, x);
        p1.engine.new_thing(&mut m, y);
        assert!(matches!(p1.commit(m), Err(crate::Error::Permission { .. })));
    }

    /// Whether `sigs` are the signature of commit `id` (header `h`) by its key (`commit_key`), from
    /// what is held: `false` when that cannot be told.
    fn signed_at(core: &crate::engine::Core, id: &osis_base::CommitId, h: &osis_commit::Header, sigs: &osis_commit::Sigs) -> bool {
        let Some(r) = core.created(&h.author) else { return false };
        super::commit_key(h, r).is_ok_and(|vk| super::signature(core, id, sigs, &vk, None).is_some())
    }

    // spec/crypto.md §2: a node checks each commit's signature once. Invariant (`signature`): a
    // commit is treated as verified only if these exact signature bytes verified under the key
    // that signed them. The writer checks none (it signed them); a receiver one per commit, at n
    // and 10n commits, asked again (`signed_at`) or after a restart none; a copy
    // with forged signature bytes after the genuine one, and the genuine bytes under another key,
    // are refused.
    #[test]
    fn a_commit_signature_is_checked_once_per_node() {
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let me = lp.peers[0].engine.tid();
        let ak = Ak::new("x:a.0").unwrap();
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, me);
        lp.peers[0].commit(m).unwrap();
        lp.share(0, t);
        lp.sync_all().unwrap();
        let verifies = || osis_base::costs::take().iter().find(|c| c.0 == osis_crypto::Domain::Commit.verify_cost()).map_or(0, |c| c.2);
        let held = |lp: &mut LocalPeer, id: &osis_base::CommitId| (*lp.peers[1].engine.run(|tx| tx.get_commit(id)).unwrap().unwrap()).clone();
        let mut ids = Vec::new();
        for (round, n) in [3, 30].into_iter().enumerate() {
            verifies();
            let mut new = Vec::new();
            for i in 0..n {
                let mut m = Mutation::new();
                m.set(t, &ak, &Value::Int(i)).unwrap();
                new.push(lp.peers[0].commit(m).unwrap().unwrap());
            }
            assert_eq!(verifies(), 0, "the writer signed them");
            for id in &new {
                let pk = lp.peers[0].engine.package(id).unwrap().unwrap();
                assert_eq!(lp.deliver(1, &pk).unwrap(), Ingested::Applied(*id));
                let b = held(&mut lp, id);
                assert!(signed_at(&lp.peers[1].engine.core, id, &b.header, &b.sigs));
            }
            assert_eq!(verifies(), n as u64, "round {round}: one per commit at the receiver");
            ids.extend(new);
        }
        lp.peers[1].restart(7).unwrap();
        verifies();
        for id in &ids {
            let b = held(&mut lp, id);
            assert!(signed_at(&lp.peers[1].engine.core, id, &b.header, &b.sigs));
        }
        assert_eq!(verifies(), 0, "kept with the record across a restart");
        let other = lp.peers[1].engine.tid();
        for id in &ids {
            let genuine = held(&mut lp, id);
            let mut forged = genuine.clone();
            forged.sigs.signature.0[0] ^= 1;
            let e = &mut lp.peers[1].engine;
            assert!(!signed_at(&e.core, id, &genuine.header, &forged.sigs), "forged signature bytes");
            assert!(signed_at(&e.core, id, &genuine.header, &genuine.sigs));
            let as_other = osis_commit::Header { author: other, ..genuine.header.clone() };
            assert!(!signed_at(&e.core, id, &as_other, &genuine.sigs), "the genuine bytes under another key");
        }
    }

    // spec/crypto.md §2: a pending commit's signature is checked once too, kept with its pending
    // copy: re-examinations (one after every applied commit) and its apply check none again; a
    // restart keeps it as well. A copy with forged signature bytes is checked anew and replaces
    // nothing.
    #[test]
    fn a_pending_commits_signature_is_checked_once() {
        use osis_commit::CommitBlob;
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let me = lp.peers[0].engine.tid();
        let ak = Ak::new("x:a.0").unwrap();
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, me);
        lp.peers[0].commit(m).unwrap();
        lp.share(0, t);
        lp.sync_all().unwrap();
        let verifies = || osis_base::costs::take().iter().find(|c| c.0 == osis_crypto::Domain::Commit.verify_cost()).map_or(0, |c| c.2);
        lp.peers[0].clock.advance(2 * osis_base::format::MAX_DRIFT_MS);
        let mut m = Mutation::new();
        m.set(t, &ak, &Value::Int(1)).unwrap();
        let id = lp.peers[0].commit(m).unwrap().unwrap();
        let pk = lp.peers[0].engine.package(&id).unwrap().unwrap();
        let mut forged = pk.clone();
        let mut b = CommitBlob::decode(&forged.bytes).unwrap();
        b.sigs.signature.0[0] ^= 1;
        forged.bytes = b.encode();
        verifies();
        assert!(matches!(lp.deliver(1, &pk).unwrap(), Ingested::Pending(_, super::Reason::Drift)));
        for _ in 0..5 {
            lp.peers[1].reexamine().unwrap();
        }
        assert_eq!(verifies(), 1, "checked once while it waits");
        lp.peers[1].restart(7).unwrap();
        lp.peers[1].reexamine().unwrap();
        assert_eq!(verifies(), 0, "kept with its pending copy across a restart");
        assert!(matches!(lp.deliver(1, &forged).unwrap(), Ingested::Pending(..)), "the stored copy's signatures stay");
        assert_eq!(verifies(), 1, "forged signature bytes are checked as such");
        lp.peers[1].clock.advance(2 * osis_base::format::MAX_DRIFT_MS);
        lp.peers[1].tick().unwrap();
        assert!(lp.peers[1].engine.pending().is_empty());
        assert_eq!(verifies(), 0, "applied on the kept verdict");
        let held = (*lp.peers[1].engine.run(|tx| tx.get_commit(&id)).unwrap().unwrap()).clone();
        assert_eq!(held.sigs, CommitBlob::decode(&pk.bytes).unwrap().sigs, "applied with the genuine signatures");
    }
}
