//! The judging view (notes/verdicts-design.md): what a verdict function may read. A verdict is a
//! function of the node's stamped state (`State`), the store's rows and the held blobs, each read
//! through a stamped container, and the time through the memo clock, so the reads `memo` records
//! while it runs are all its inputs; its table judges it again when one moves. A verdict takes a
//! `Judge` and reaches nothing else: the writer's fields (`Core` beside its `State`), the raw
//! time and every store or blob write are out of its reach, so a read of them does not compile.

use super::blobs::Cipher;
use super::{Meta, State, Tx};
use crate::apply::Reason;
use osis_base::{BlobId, CommitId, CreationRecord, Tid};
use osis_commit::{CommitBlob, Header};
use osis_store::Transaction;

/// A verdict's view of the node (the module doc).
pub(crate) struct Judge<'j, 'a> {
    st: &'j State,
    rows: &'j mut Transaction<'a>,
    blobs: &'j mut Cipher<'a>,
}

impl<'j, 'a> Judge<'j, 'a> {
    pub(crate) fn of(tx: &'j mut Tx<'a>) -> Self {
        Judge { st: &tx.core.st, rows: &mut tx.txn, blobs: &mut tx.blobs }
    }

    /// The stamped state.
    pub(crate) fn st(&self) -> &'j State {
        self.st
    }

    /// Local row `key` (`Transaction::get_local`, stamped by the store).
    pub(crate) fn local(&mut self, key: &[u8]) -> crate::error::Result<Option<Vec<u8>>> {
        Ok(self.rows.get_local(key)?)
    }

    /// The held blobs, read only (`Reads`).
    pub(crate) fn blobs(&mut self) -> Reads<'_, 'a> {
        Reads(self.blobs)
    }

    /// Each piece of the held part of commit `id` on aspect `ai`, as `apply::each_held_piece`
    /// streams it: its leftover where stripped, else its body and pages, each read stamped (the
    /// commit's record and leftover rows, its page blobs). Whether a part is held.
    pub(crate) fn each_held_piece(&mut self, id: &CommitId, ai: usize, f: &mut dyn FnMut(osis_crdt::Fragment)) -> crate::error::Result<bool> {
        let Some(m) = self.st.ix.commits.get(id) else { return Ok(false) };
        let (h, stripped) = (m.header.clone(), m.stripped(ai));
        let Some(a) = h.aspects.get(ai) else { return Ok(false) };
        if stripped {
            let Some(row) = self.local(&super::records::leftover_key(&a.tid, &a.ak, id, ai))? else { return Err(crate::error::Error::Corrupt("leftover missing")) };
            f(crate::retention::leftover::fragment_of(&row)?);
            return Ok(true);
        }
        let Some(v) = self.local(&super::records::commit_key(id))? else { return Ok(false) };
        let blob = super::decode_commit_record(&v)?.1;
        let Some(p) = blob.part(ai) else { return Ok(false) };
        let dedup = self.st.dedup(&a.tid).ok_or(crate::error::Error::Corrupt("dedup"))?;
        let mut pages = JudgedPages { blobs: Reads(self.blobs), dedup: &dedup };
        let mut interner = osis_crdt::Interner::new();
        osis_commit::read_part(&h, id, ai, crate::apply::checked(&p.delta), &mut interner, Some(&mut pages), None, &mut |piece| {
            f(match piece {
                osis_crdt::Piece::Skeleton(x) | osis_crdt::Piece::Page { fragment: x, .. } => x,
            });
            Ok(())
        })
        .map_err(|_| crate::error::Error::Corrupt("a verified delta failed to decode again"))?;
        Ok(true)
    }

    /// Whether the judging time is at or past `t` (`memo::Clock::reached`).
    pub(crate) fn reached(&self, t: u64) -> bool {
        self.st.time.reached(t)
    }

    /// Whether a received commit at `ts` is parked for drift (`apply::drifts`).
    pub(crate) fn drifts(&self, ts: osis_base::Ts) -> bool {
        crate::apply::drifts(self.st, ts)
    }

    /// The reason `id` pends for, if it does.
    pub(crate) fn pending(&self, id: &CommitId) -> Option<Reason> {
        self.st.ix.pending.get(id).cloned()
    }

    /// The stored pending copy of `id` and whether it is parked for a newer format, where this
    /// build decodes it.
    pub(crate) fn stored(&mut self, id: &CommitId) -> Option<(bool, CommitBlob)> {
        let p = self.rows.get_pending(id).ok()??;
        let parked = p.kind == osis_store::PendingKind::Parked;
        let b = match parked {
            true => CommitBlob::decode(&p.bytes).ok()?,
            false => CommitBlob::decode_stored(&p.bytes).ok()?,
        };
        Some((parked, b))
    }

    /// Held commit `id`'s record.
    pub(crate) fn commit(&self, id: &CommitId) -> Option<&'j Meta> {
        self.st.ix.commits.get(id)
    }

    /// `t`'s creation record, if held.
    pub(crate) fn created(&self, t: &Tid) -> Option<CreationRecord> {
        self.st.created(t).cloned()
    }

    /// `h` with its lists resolved from held blobs, where they all are (`apply::resolve_held`).
    pub(crate) fn resolve(&mut self, h: &mut Header) -> bool {
        crate::apply::resolve_held(self, h)
    }

    /// What part `a` of `h` waits for (`apply::part_wait`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn part_wait(&self, h: &Header, id: &CommitId, a: &osis_commit::AspectEntry, path: Option<(&[Tid], osis_base::format::PathMarks)>, record: &dyn Fn(&Tid) -> Option<CreationRecord>, carried: &dyn Fn(&Tid) -> Option<CreationRecord>) -> Option<Reason> {
        let chain_rec = |t: &Tid, st: &State| st.created(t).cloned().or_else(|| carried(t));
        crate::apply::part_wait(self.st, h, id, a, path, record, &chain_rec, true)
    }

    /// The path a held commit states for thing `t` (`validity::stated`).
    pub(crate) fn stated(&self, m: &Meta, t: &Tid) -> Option<(Vec<Tid>, osis_base::format::PathMarks)> {
        crate::apply::validity::stated(&m.header, &m.view, t).map(|(along, direct, _)| (along, direct))
    }

    /// Whether a late copy of dropped or stripped part `ai` of held `id` joins (`retention::takes_late`).
    pub(crate) fn takes_late(&self, id: &CommitId, ai: usize) -> bool {
        crate::retention::takes_late(self.st, id, ai)
    }

    /// Whether content on `a` is frozen in a kept copy (`retention::forget::frozen`).
    pub(crate) fn frozen(&self, a: &osis_commit::AspectEntry) -> bool {
        !self.st.ix.kept.is_empty() && crate::retention::forget::frozen(self.st, &a.tid, &a.ak)
    }

    /// Whether a held purge request names part `ai` of `id` (`retention::known_purged`).
    pub(crate) fn purged(&mut self, h: &Header, id: &CommitId, ai: usize) -> bool {
        crate::retention::known_purged(self, h, id, ai).unwrap_or(false)
    }

    /// Whether snapshot part `p` of `id` may carry a gone write (`retention::carries_gone`).
    pub(crate) fn carries_gone(&mut self, id: &CommitId, p: &osis_commit::Part, h: &Header) -> bool {
        crate::retention::carries_gone(self, id, p, h, p.ai)
    }

    /// Whether grant part `p` of `id`, decoded where its pages are held, has every grant write
    /// resting on a grant not arrived (`apply::grant_unreached`).
    pub(crate) fn grant_unreached(&mut self, h: &Header, id: &CommitId, p: &osis_commit::Part, carried: &dyn Fn(&Tid) -> Option<CreationRecord>) -> bool {
        let Some(a) = h.aspects.get(p.ai).filter(|a| crate::apply::validity::grant_ak(a.ak.as_str())) else { return false };
        let Some(dedup) = self.st.dedup(&a.tid) else { return false };
        let Ok(Some(d)) = crate::retention::verify_waiting(self, id, p, h, &dedup) else { return false };
        let chain_rec = |t: &Tid, st: &State| st.created(t).cloned().or_else(|| carried(t));
        !crate::apply::grant_unreached(self.st, h, id, &[(p.ai, d)], &chain_rec).is_empty()
    }
}

/// A part's pages, read through a verdict's blob reads.
struct JudgedPages<'k, 'a, 'd> {
    blobs: Reads<'k, 'a>,
    dedup: &'d osis_crypto::Secret32,
}

impl osis_crdt::PageSource for JudgedPages<'_, '_, '_> {
    fn get(&mut self, link: &osis_base::Link) -> Result<Vec<u8>, osis_crdt::PageError> {
        osis_blob::BlobReader::new(self.dedup, &mut self.blobs).get(link)
    }
}

/// The held blobs, read only: a verdict's blob reads (each stamped by `Cipher`), and no hold or
/// release.
pub(crate) struct Reads<'k, 'a>(&'k mut Cipher<'a>);

impl osis_blob::BlobFetch for Reads<'_, '_> {
    fn fetch(&mut self, id: &BlobId) -> Result<Vec<u8>, osis_blob::Error> {
        self.0.get(id).ok().flatten().ok_or(osis_blob::Error::Missing)
    }
}

impl osis_commit::BlobSource for Reads<'_, '_> {
    fn get(&mut self, link: &osis_base::Link) -> Result<Vec<u8>, osis_commit::Error> {
        super::blobs::source_get(self.0, link)
    }
}
