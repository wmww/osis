//! Stored commit records (their blobs, spec/wire.md §4) decoded once per write of the record (`Core::decoded`).
//!
//! A record's blob and each of its decoded parts are functions of the record's bytes alone (a
//! part also of its header and its thing's dedup secret, both fixed by the commit's ID, and of
//! the pages its links name, fixed by each link's blob ID and hash), so they are kept with the
//! record row's change stamp (`Transaction::local_stamp`) and hold while it stands: a write or
//! a removal of the record moves it, a transaction rolled back restores it with the record
//! (`memo::Undoable`), so nothing drops an entry by hand.
//!
//! Debug builds keep with each entry the bytes it was decoded from and compare them with the
//! bytes read now: the part in the record read at every hit, the record's stored bytes at its
//! hits 1, 2, 4, 8 and so on (a read of the record costs its size, and a commit on n things reads
//! it once per part: n² at every hit). A stale or misfiled entry differs, and stays stale, so a
//! later sample still sees it; decoding the same bytes again would only repeat a pure function,
//! and an entry is never changed in place (`Arc`). Whether a part's pages are still held is not this
//! cache's to check: `apply::check_rebuilt` reads held bodies with their pages past it.
//!
//! Beside them, a paged part's page index (`osis_crdt::PageIndex`, one entry per leaf page),
//! read from its stored row (`apply::stored_page_index`, written at the part's apply) or found
//! by a first read streaming the part, so a read at some positions (`apply::held_part_at`)
//! fetches only the pages holding them.
//!
//! Bounded by bytes, which a memo (`osis_base::memo`) is not: its values are whole bodies.
//!
//! Shared by the writer and reads at committed views (`DecodedCommits::share`), locked per
//! access. A read at a view uses or keeps an entry only at a live stamp at most its view's
//! horizon (`memo::stamp_holds_here`): a record written since has a newer stamp than the bytes
//! the view reads, so it decodes them without keeping.

use osis_base::CommitId;
use osis_commit::{CommitBlob, Decoded, Part};
use std::collections::{BTreeMap, HashMap};
use osis_crdt::PageIndex;
use std::sync::{Arc, Mutex, MutexGuard};

/// Bytes `DecodedCommits` may hold: records by their stored bytes, decoded parts by
/// `Fragment::approx_bytes`, each with the bytes debug builds keep beside it. Performance switch: past it everything kept is forgotten. 0: every
/// read decodes its record and parts from the store; infinity: every commit read since the
/// open stays decoded in memory.
const DECODED_MAX: usize = 16 << 20;

struct KeptRecord {
    blob: Arc<CommitBlob>,
    /// Debug builds: the stored bytes it was decoded from, and its hits so far.
    #[cfg(debug_assertions)]
    stored: Vec<u8>,
    #[cfg(debug_assertions)]
    hits: std::sync::atomic::AtomicU64,
}

impl Clone for KeptRecord {
    fn clone(&self) -> KeptRecord {
        KeptRecord {
            blob: self.blob.clone(),
            #[cfg(debug_assertions)]
            stored: self.stored.clone(),
            #[cfg(debug_assertions)]
            hits: std::sync::atomic::AtomicU64::new(self.hits.load(std::sync::atomic::Ordering::Relaxed)),
        }
    }
}

#[derive(Clone)]
struct KeptPart {
    decoded: Arc<Decoded>,
    /// Debug builds: the part it was decoded from.
    #[cfg(debug_assertions)]
    from: Part,
}

#[derive(Clone)]
struct KeptIndex {
    index: Arc<PageIndex>,
    /// Debug builds: the part it was streamed from.
    #[cfg(debug_assertions)]
    from: Part,
}

/// What is kept of one commit's record, decoded at the record's stamp `at`.
#[derive(Clone, Default)]
struct Kept {
    at: u64,
    record: Option<KeptRecord>,
    parts: BTreeMap<usize, KeptPart>,
    indexes: BTreeMap<usize, KeptIndex>,
}

/// The cache (the module doc); a clone is a copy of its own, `share` the same cache.
#[derive(Default)]
pub(crate) struct DecodedCommits(Arc<Mutex<Tables>>);

#[derive(Clone, Default)]
struct Tables {
    commits: HashMap<CommitId, Kept>,
    bytes: usize,
}

impl Clone for DecodedCommits {
    fn clone(&self) -> Self {
        DecodedCommits(Arc::new(Mutex::new(self.lock().clone())))
    }
}

impl DecodedCommits {
    /// The same cache (a committed view's).
    pub(crate) fn share(&self) -> Self {
        DecodedCommits(self.0.clone())
    }

    fn lock(&self) -> MutexGuard<'_, Tables> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// `f` on what is kept of `id` decoded at the record's stamp `at`, if any, as this thread
    /// may use it (the module doc).
    fn at<T>(&self, id: &CommitId, at: u64, f: impl FnOnce(&Kept) -> Option<T>) -> Option<T> {
        if !osis_base::memo::stamp_holds_here(at) {
            return None;
        }
        self.lock().commits.get(id).filter(|k| k.at == at).and_then(f)
    }

    /// The kept blob of `id`, its record at stamp `at`. Debug builds, sampled (the module doc):
    /// `_stored` reads the record's stored bytes now, which must be those it was decoded from.
    pub(crate) fn record<E>(&self, id: &CommitId, at: u64, _stored: impl FnOnce() -> Result<Option<Vec<u8>>, E>) -> Result<Option<Arc<CommitBlob>>, E> {
        #[cfg(debug_assertions)]
        let Some((blob, check)) = self.at(id, at, |k| k.record.as_ref().map(|r| (r.blob.clone(), (r.hits.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1).is_power_of_two().then(|| r.stored.clone())))) else { return Ok(None) };
        #[cfg(not(debug_assertions))]
        let Some(blob) = self.at(id, at, |k| k.record.as_ref().map(|r| r.blob.clone())) else { return Ok(None) };
        #[cfg(debug_assertions)]
        if let Some(stored) = check {
            assert!(_stored()?.as_ref() == Some(&stored), "decoded record of {id:?} went stale");
        }
        Ok(Some(blob))
    }

    /// `record`, the record's stored bytes `stored` in hand (a scan of the records): debug builds
    /// compare them at every hit.
    pub(crate) fn record_read(&self, id: &CommitId, at: u64, _stored: &[u8]) -> Option<Arc<CommitBlob>> {
        self.at(id, at, |k| {
            let r = k.record.as_ref()?;
            #[cfg(debug_assertions)]
            assert!(r.stored == _stored, "decoded record of {id:?} went stale");
            Some(r.blob.clone())
        })
    }

    /// The kept decode of `p`, a part of the record of `id` as read now (at stamp `at`). Debug
    /// builds: it must have been decoded from `p`.
    pub(crate) fn part(&self, id: &CommitId, at: u64, p: &Part) -> Option<Arc<Decoded>> {
        self.at(id, at, |k| {
            let k = k.parts.get(&p.ai)?;
            #[cfg(debug_assertions)]
            assert!(k.from == *p, "decoded part {} of {id:?} went stale", p.ai);
            Some(k.decoded.clone())
        })
    }

    /// The kept page index of `p`, a part of the record of `id` as read now (at stamp `at`).
    pub(crate) fn page_index(&self, id: &CommitId, at: u64, p: &Part) -> Option<Arc<PageIndex>> {
        self.at(id, at, |k| {
            let k = k.indexes.get(&p.ai)?;
            #[cfg(debug_assertions)]
            assert!(k.from == *p, "page index of part {} of {id:?} went stale", p.ai);
            Some(k.index.clone())
        })
    }

    /// Keeps `blob`, decoded from the record's stored bytes `stored` at stamp `at`.
    pub(crate) fn keep_record(&self, id: CommitId, at: u64, blob: Arc<CommitBlob>, stored: &[u8]) {
        let mut t = self.lock();
        if osis_base::memo::stamp_holds_here(at) && t.room(stored.len().saturating_add(Self::debug_copy(stored.len()))) {
            t.kept(id, at).record = Some(KeptRecord { blob, #[cfg(debug_assertions)] stored: stored.to_vec(), #[cfg(debug_assertions)] hits: Default::default() });
        }
    }

    /// Keeps `decoded`, decoded from `p` (the record at stamp `at`).
    pub(crate) fn keep_part(&self, id: CommitId, at: u64, p: &Part, decoded: Arc<Decoded>) {
        let mut t = self.lock();
        if osis_base::memo::stamp_holds_here(at) && t.room(decoded.fragment().approx_bytes().saturating_add(Self::debug_copy(p.delta.len()))) {
            t.kept(id, at).parts.insert(p.ai, KeptPart { decoded, #[cfg(debug_assertions)] from: p.clone() });
        }
    }

    /// Keeps `index`, streamed from `p` (the record at stamp `at`).
    pub(crate) fn keep_page_index(&self, id: CommitId, at: u64, p: &Part, index: Arc<PageIndex>) {
        let mut t = self.lock();
        if osis_base::memo::stamp_holds_here(at) && t.room(index.approx_bytes().saturating_add(Self::debug_copy(p.delta.len()))) {
            t.kept(id, at).indexes.insert(p.ai, KeptIndex { index, #[cfg(debug_assertions)] from: p.clone() });
        }
    }

    /// The bytes debug builds keep beside an entry decoded from `n` bytes (none in release).
    fn debug_copy(n: usize) -> usize {
        if cfg!(debug_assertions) { n } else { 0 }
    }

    #[cfg(test)]
    pub(crate) fn clear(&self) {
        *self.lock() = Tables::default();
    }
}

impl Tables {
    /// The entry of `id` at stamp `at`: one kept at another stamp is forgotten. The bytes it
    /// held stay counted until the next `clear`: the count only decides when to forget, so it
    /// may run ahead.
    fn kept(&mut self, id: CommitId, at: u64) -> &mut Kept {
        let k = self.commits.entry(id).or_default();
        if k.at != at {
            *k = Kept { at, ..Kept::default() };
        }
        k
    }

    /// Whether `n` more bytes are kept, forgetting everything first when they do not fit beside
    /// what is.
    fn room(&mut self, n: usize) -> bool {
        if n > DECODED_MAX {
            return false;
        }
        if self.bytes.saturating_add(n) > DECODED_MAX {
            *self = Tables::default();
        }
        self.bytes = self.bytes.saturating_add(n);
        true
    }
}
