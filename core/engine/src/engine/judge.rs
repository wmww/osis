//! The judging view (notes/engine-verdicts.md): what a verdict function may read. A verdict is a
//! function of the node's stamped state (`State`), the store's rows and the held blobs, each read
//! through a stamped container, and the time through the memo clock, so the reads `memo` records
//! while it runs are all its inputs; its table judges it again when one moves. A verdict takes a
//! `Judge` and reaches nothing else: the writer's fields (`Core` beside its `State`), the raw
//! time and every store or blob write are out of its reach, so a read of them does not compile.

use super::blobs::BlobRead;
use super::{Meta, State, Tx};
use crate::apply::Reason;
use osis_base::{Ak, BlobId, CommitId, CreationRecord, Tid};
use osis_commit::{CommitBlob, Header};
use osis_store::Transaction;

/// A verdict's view of the node (the module doc).
pub(crate) struct Judge<'j, 'a> {
    st: &'j State,
    rows: &'j mut Transaction<'a>,
    blobs: &'j mut dyn BlobRead,
    decoded: &'j super::decoded::DecodedCommits,
}

impl<'j, 'a> Judge<'j, 'a> {
    pub(crate) fn of(tx: &'j mut Tx<'a>) -> Self {
        Judge { st: &tx.core.st, rows: &mut tx.txn, blobs: &mut tx.blobs, decoded: &tx.core.decoded }
    }

    /// A judge over `st`, the store's rows `rows` and the held blobs `blobs` (a committed
    /// view's, `engine::view`), sharing the decode cache `decoded`.
    pub(crate) fn over(st: &'j State, rows: &'j mut Transaction<'a>, blobs: &'j mut dyn BlobRead, decoded: &'j super::decoded::DecodedCommits) -> Self {
        Judge { st, rows, blobs, decoded }
    }

    /// The stamp of commit `id`'s record, the read recorded (a cache key that is also an input).
    pub(crate) fn commit_stamp(&self, id: &CommitId) -> u64 {
        let key = super::records::commit_key(id);
        self.rows.noted_local(&key);
        self.rows.local_stamp(&key)
    }

    /// Whether the engine holds blob `id` (stamped).
    pub(crate) fn held_blob(&mut self, id: &BlobId) -> crate::error::Result<bool> {
        self.blobs.held(id)
    }

    /// Held blob `id`'s bytes, opened, if held (stamped by `Cipher`).
    pub(crate) fn blob(&mut self, id: &BlobId) -> crate::error::Result<Option<Vec<u8>>> {
        self.blobs.get(id)
    }

    /// The decode cache (`Core::decoded`): keyed by each record's stamp.
    pub(crate) fn decoded(&self) -> &super::decoded::DecodedCommits {
        self.decoded
    }

    /// The blob of the stored record of commit `id` (`Tx::get_commit`'s read, through the
    /// decode cache).
    pub(crate) fn get_commit(&mut self, id: &CommitId) -> crate::error::Result<Option<std::sync::Arc<CommitBlob>>> {
        let key = super::records::commit_key(id);
        self.rows.noted_local(&key);
        let at = self.rows.local_stamp(&key);
        let rows = &mut *self.rows;
        if let Some(b) = self.decoded.record(id, at, || osis_base::costs::paused(|| rows.get_local(&key)))? {
            return Ok(Some(b));
        }
        let Some(v) = self.rows.get_local(&key)? else { return Ok(None) };
        let b = std::sync::Arc::new(super::decode_commit_record(&v)?.1);
        self.decoded.keep_record(*id, at, b.clone(), &v);
        Ok(Some(b))
    }

    /// The state of `(tid, ak)` from the rows, loaded as far as `f` reaches (`None`: whole): its
    /// unit, and of a paged state its skeleton with the pages `f` touches (`pages::touch_of`; all
    /// of them where `f` may reset a paged collection), each row read stamped by the store. The
    /// rows are the state mid-transaction too: every writer stores what it changes as it goes, a
    /// state named as a body before that part leaves (`Tx::pin_states`), and a paged sequence's
    /// placement, laid out at the end (`Tx::settle_placements`), is not read.
    fn state_loaded(&mut self, tid: &Tid, ak: &Ak, f: Option<&osis_crdt::Fragment>) -> crate::error::Result<Option<osis_crdt::Fragment>> {
        use super::{pages, state};
        let Some(u) = self.rows.get_aspect(tid, ak)? else { return Ok(None) };
        Ok(Some(match state::stored(&u.state)? {
            state::Stored::Empty => return Ok(None),
            state::Stored::Whole(b) => state::decode(b)?,
            state::Stored::Body(c) => {
                let ai = self.st.ix.commits.get(&c).and_then(|m| m.aspect(tid, ak)).ok_or(crate::error::Error::Corrupt("state body"))?;
                crate::apply::stored_fragment(self, &c, ai)?.ok_or(crate::error::Error::Corrupt("state body"))?
            }
            state::Stored::Paged(b) => {
                let (mut st, mut idx) = pages::open(b, &self.st.key_salt)?;
                let touched = match f.and_then(|f| pages::touch_of(f, Some(&idx))) {
                    Some(mut t) => {
                        // what a join's placement follow needs: no read
                        t.seqs.clear();
                        pages::ensure_touch(self.rows, tid, ak, &mut idx, &mut st, &t)?
                    }
                    None => false,
                };
                if !touched {
                    pages::load_all(self.rows, tid, ak, &mut idx, &mut st)?;
                }
                st
            }
        }))
    }

    /// The state of `(tid, ak)` as stored, holding at most what `bound` leaves as it loads
    /// (`pages::charge`): whole, or a paged state's skeleton with its page index, its pages
    /// loaded as a read asks (`Opened`). `None`: empty.
    pub(crate) fn open(&mut self, tid: &Tid, ak: &Ak, bound: &mut super::pages::Bound) -> crate::error::Result<Option<Opened>> {
        use super::{pages, state};
        let Some(u) = self.rows.get_aspect(tid, ak)? else { return Ok(None) };
        Ok(Some(match state::stored(&u.state)? {
            state::Stored::Empty => return Ok(None),
            state::Stored::Whole(b) => Opened { f: pages::charge(bound, b.len(), || state::decode(b))?, pages: None },
            state::Stored::Paged(b) => {
                let mut idx = None;
                let f = pages::charge(bound, b.len(), || {
                    let (f, i) = pages::open(b, &self.st.key_salt)?;
                    idx = Some(i);
                    Ok(f)
                })?;
                Opened { f, pages: idx }
            }
            state::Stored::Body(c) => {
                let ai = self.st.ix.commits.get(&c).and_then(|m| m.aspect(tid, ak)).ok_or(crate::error::Error::Corrupt("state body"))?;
                let len = self.get_commit(&c)?.and_then(|r| r.part(ai).map(|p| p.delta.len())).unwrap_or(0);
                Opened { f: pages::charge(bound, len, || crate::apply::stored_fragment(self, &c, ai)?.ok_or(crate::error::Error::Corrupt("state body")))?, pages: None }
            }
        }))
    }

    /// `o` with every page loaded (`pages::load_all`), within `bound`.
    pub(crate) fn whole(&mut self, tid: &Tid, ak: &Ak, o: &mut Opened, bound: &mut super::pages::Bound) -> crate::error::Result<()> {
        if let Some(idx) = o.pages.as_mut().filter(|i| !i.whole()) {
            drop(osis_base::costs::span("paged state loaded whole"));
            idx.bound = bound.take();
            let r = super::pages::load_all(self.rows, tid, ak, idx, &mut o.f);
            *bound = idx.bound.take();
            r?;
        }
        Ok(())
    }

    /// `o` with what reads at `path` (op path segments) read loaded: the position and all below
    /// it (`pages::ensure_path`), else every page.
    pub(crate) fn ensure_path(&mut self, tid: &Tid, ak: &Ak, o: &mut Opened, path: &[osis_crdt::PathSeg], bound: &mut super::pages::Bound) -> crate::error::Result<()> {
        let Some(idx) = o.pages.as_mut().filter(|i| !i.whole()) else { return Ok(()) };
        idx.bound = bound.take();
        let r = super::pages::ensure_path(self.rows, tid, ak, idx, &mut o.f, path, true);
        *bound = idx.bound.take();
        if !r? {
            self.whole(tid, ak, o, bound)?;
        }
        Ok(())
    }

    /// The visible elements `r` (by index, clamped) of the sequence at `path` in `o`: a paged one
    /// through its placement (`pages::seq_range`), loading only the pages holding them; else, or
    /// where the placement is missing or names what its pages lack, from the whole sequence.
    /// `None` if absent or not a sequence.
    pub(crate) fn read_range(&mut self, tid: &Tid, ak: &Ak, o: &mut Opened, path: &[osis_crdt::PathSeg], r: std::ops::Range<usize>) -> crate::error::Result<Option<osis_base::Value>> {
        use super::pages;
        if let Some(idx) = o.pages.as_mut().filter(|i| !i.whole())
            && let pages::Ranged::Read(p, dots, total) = pages::seq_range(self.rows, tid, ak, idx, &mut o.f, path, r.clone())?
            && total > 0
            && let Some(v) = o.f.at_steps(&p).and_then(|s| s.read_elems(&dots))
        {
            return Ok(Some(v));
        }
        let mut bound = None;
        self.ensure_path(tid, ak, o, path, &mut bound)?;
        Ok(o.f.at(path).filter(osis_crdt::Fragment::present).and_then(|s| s.read_elems(&s.visible_range(r)?)))
    }

    /// Whether `o` is present (`Fragment::present`), within `bound`: its pieces up to the first
    /// present one (`osis_crdt::each_piece`; a state is present iff a write in it survives, and
    /// each piece holds what prunes its writes).
    pub(crate) fn present(&mut self, tid: &Tid, ak: &Ak, o: &Opened, bound: super::pages::Bound) -> crate::error::Result<bool> {
        if let Some(idx) = o.pages.as_ref().filter(|i| !i.whole()) {
            let skeleton = o.f.reduced(idx.paths());
            let mut present = false;
            let mut w = super::pages::StoredPages::new(self.rows, tid, ak, idx, bound)?;
            let r = osis_crdt::each_piece(osis_crdt::Paged { skeleton: &skeleton, paths: idx.paths(), pages: &mut w, gone: &|_| false }, false, &mut |f| {
                present = f.present();
                present
            });
            if let Some(e) = w.take_err() {
                return Err(e);
            }
            if r?.is_some() {
                return Ok(present);
            }
            let mut o = Opened { f: o.f.clone(), pages: o.pages.clone() };
            let mut bound = bound;
            self.whole(tid, ak, &mut o, &mut bound)?;
            return Ok(o.f.present());
        }
        Ok(o.f.present())
    }

    /// The AKs of `t` with a state stored (an aspect unit), in key order.
    pub(crate) fn state_aks(&mut self, t: &Tid) -> crate::error::Result<Vec<Ak>> {
        Ok(self.rows.aspects_of(t)?)
    }

    /// The store's rows, for the readers that take a transaction and only read it (the reference
    /// index, `refs`). Never written: a view's fails its writes (`osis_store::StoreView`).
    pub(crate) fn rows(&mut self) -> &mut Transaction<'a> {
        self.rows
    }

    /// The state of `(tid, ak)` at `f`'s positions (`Reads::state_part_at`), from the rows.
    pub(crate) fn state_part_at(&mut self, tid: &Tid, ak: &Ak, f: &osis_crdt::Fragment) -> crate::error::Result<Option<osis_crdt::Fragment>> {
        Ok(self.state_loaded(tid, ak, Some(f))?.map(|st| st.part_at(f)))
    }

    /// The part of the state of `(tid, ak)` a join of `f` meets (`Reads::state_at`), from the rows.
    pub(crate) fn state_at(&mut self, tid: &Tid, ak: &Ak, f: &osis_crdt::Fragment) -> crate::error::Result<Option<osis_crdt::Fragment>> {
        self.state_loaded(tid, ak, Some(f))
    }

    /// The whole state of `(tid, ak)` (`Reads::state`), from the rows.
    pub(crate) fn state(&mut self, tid: &Tid, ak: &Ak) -> crate::error::Result<Option<osis_crdt::Fragment>> {
        self.state_loaded(tid, ak, None)
    }

    /// The local rows starting with `prefix`, keys without it, in key order (`Reads::scan_local`).
    pub(crate) fn scan_local(&mut self, prefix: &[u8], f: &mut super::EachRow<'_>) -> crate::error::Result<()> {
        super::scan_local_pages(self.rows, prefix, f)
    }

    /// The live writes of body `c` in the held writes of `(tid, ak)` (`osis_crdt::Held::alive`),
    /// from the rows as the writer last settled them (`bounds::settle_changed`).
    pub(crate) fn held_alive(&mut self, tid: &Tid, ak: &Ak, c: &CommitId) -> crate::error::Result<u64> {
        crate::retention::bounds::held_alive_in(self.rows, tid, ak, c)
    }

    /// When held valid part `(tid, ak)` of `c` was replaced, by the held writes' rows as the
    /// writer last settled them (`bounds::settle_changed`).
    pub(crate) fn replaced_at(&mut self, c: &CommitId, tid: &Tid, ak: &Ak) -> crate::error::Result<Option<osis_base::Ts>> {
        crate::retention::bounds::held_date_in(self.rows, tid, ak, c)
    }

    /// Whether the held writes of `(tid, ak)` are kept, from the rows as the writer last settled
    /// them (`bounds::settle_changed`).
    pub(crate) fn held_kept(&mut self, tid: &Tid, ak: &Ak) -> crate::error::Result<bool> {
        crate::retention::bounds::held_kept_in(self.rows, tid, ak)
    }

    /// When held write `w` of `(tid, ak)` died for a holder ending at `ends`, from the rows as the
    /// writer last settled them (`bounds::settle_changed`).
    pub(crate) fn held_write(&mut self, tid: &Tid, ak: &Ak, w: &osis_crdt::Won, ends: Option<u64>) -> crate::error::Result<Option<Option<osis_base::Ts>>> {
        crate::retention::bounds::held_write_in(self.rows, tid, ak, w, ends)
    }

    /// The stamped state.
    pub(crate) fn st(&self) -> &'j State {
        self.st
    }

    /// Local row `key` (`Transaction::get_local`, stamped by the store).
    pub(crate) fn local(&mut self, key: &[u8]) -> crate::error::Result<Option<Vec<u8>>> {
        Ok(self.rows.get_local(key)?)
    }

    /// The held blobs, read only (`BlobReads`).
    pub(crate) fn blobs(&mut self) -> BlobReads<'_> {
        BlobReads(self.blobs)
    }

    /// Whether the judging time is at or past `t` (`memo::Clock::reached`).
    pub(crate) fn reached(&self, t: u64) -> bool {
        self.st.time.reached(t)
    }

    /// Whether a received commit at `ts` is ahead of the clock (`apply::drifts`).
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

    /// `apply::key_wait`.
    pub(crate) fn key_wait(&self, h: &Header, author: &CreationRecord) -> Option<Reason> {
        crate::apply::key_wait(self.st(), h, author)
    }

    /// `apply::basis_wait`.
    pub(crate) fn basis_wait(&self, h: &Header) -> Option<CommitId> {
        crate::apply::basis_wait(self.st(), h)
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

/// A state opened for a read (`Judge::open`): whole, or a paged state's skeleton with its page
/// index, pages loaded as the read asks.
pub(crate) struct Opened {
    pub f: osis_crdt::Fragment,
    pub pages: Option<super::pages::StatePages>,
}

/// The held blobs, read only: a verdict's blob reads (each stamped), and no hold or release.
pub(crate) struct BlobReads<'k>(&'k mut dyn BlobRead);

impl osis_blob::BlobFetch for BlobReads<'_> {
    fn fetch(&mut self, id: &BlobId) -> Result<Vec<u8>, osis_blob::Error> {
        self.0.get(id).ok().flatten().ok_or(osis_blob::Error::Missing)
    }
}

impl osis_commit::BlobSource for BlobReads<'_> {
    fn get(&mut self, link: &osis_base::Link) -> Result<Vec<u8>, osis_commit::Error> {
        super::blobs::source_get(self.0, link)
    }
}
