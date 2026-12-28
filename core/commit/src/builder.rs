//! The commit builder (spec/commits.md §1, spec/wire.md §4).

use crate::blob::{CommitBlob, Part, Sigs};
use crate::header::{AspectEntry, Form, Header, Kind, Links, ListField, PurgeItem, RoleHead, aspect_order, purge_bytes};
use crate::ends::{COMMIT_PAST_BLOB, blob_bound};
use crate::keys::Prefix;
use crate::lists::{BlobSink, write_list};
use crate::Error;
use osis_base::format::{CHUNK_THRESHOLD, MAX_BLOB, MAX_LIST_BYTES};
use osis_base::{Ak, BlobId, CommitId, Tid, Ts};
use osis_crypto::{CryptoRng, Secret32, ActingKeys, delta_hash};
use osis_schema::PurgeBy;
use crate::Behind;

/// The writes of one `(tid, ak)` in a commit: one part.
#[derive(Clone, Debug)]
pub struct AspectWrite {
    pub tid: Tid,
    pub ak: Ak,
    /// Counter range `[lo, hi)` of own writes; ignored for kinds without own writes.
    pub lo: u64,
    pub hi: u64,
    /// Canonical delta (or snapshot) bytes, encoded against [`crate::writer_ctx`].
    pub delta: Vec<u8>,
    /// Resolved purge-by ([`crate::retention`] helpers: fixed, override, schema default,
    /// untyped default; snapshot).
    pub purge_by: PurgeBy,
    /// `AspectEntry::purge_on_replace`.
    pub purge_on_replace: bool,
    /// Expiry T, wall ms ([`crate::retention::write_expires`]).
    pub expires: Option<u64>,
    /// The fire this delta claims to replace (spec/history.md §7 Signals).
    pub replaces: Option<CommitId>,
    /// That fire's floor as the writer read it (`AspectEntry::original_floor`).
    pub original_floor: u64,
}

impl AspectWrite {
    /// One delta with untyped defaults; set the other fields as needed.
    pub fn new(tid: Tid, ak: Ak, lo: u64, hi: u64, delta: Vec<u8>) -> AspectWrite {
        AspectWrite { tid, ak, lo, hi, delta, purge_by: PurgeBy::default(), purge_on_replace: false, expires: None, replaces: None, original_floor: 0 }
    }
}

/// Builds and signs one commit.
#[derive(Clone, Debug)]
pub struct CommitBuilder {
    pub kind: Kind,
    pub ts: Ts,
    pub form: Form,
    pub aspects: Vec<AspectWrite>,
    pub purge: Vec<PurgeItem>,
    pub undoes: Option<CommitId>,
    /// The list of an explicit lowering or a vouch, its commit IDs ascending and distinct (spec/validity.md §1.7 Words).
    pub list: Option<std::sync::Arc<[CommitId]>>,
    /// What a role commit says besides (`Header::role`), set on one alone.
    pub role: Option<RoleHead>,
    /// The ephemeral marker (an ephemeral commit, spec/commits.md §2).
    pub ephemeral: Option<crate::header::EphClass>,
    /// The own-cover marker (spec/wire.md §4 field 12).
    pub own_cover: bool,
    /// The blob bound the commit is checked against: `MAX_BLOB` (tests shrink it).
    pub(crate) max_blob: usize,
}

/// A built commit: the blob holding every delta.
#[derive(Debug)]
pub struct Built {
    pub commit: CommitBlob,
    /// Blobs written for linked header lists; they go wherever the commit's blob goes.
    pub list_blobs: Vec<BlobId>,
    /// Its signatures, by the keys it was built with: verified by construction.
    pub signed: crate::Signed,
}

fn build_err(e: Error) -> Error {
    match e {
        Error::Malformed(m) | Error::Invalid(m) => Error::Build(m),
        e => e,
    }
}

impl CommitBuilder {
    pub fn new(kind: Kind, ts: Ts, form: Form) -> CommitBuilder {
        CommitBuilder { kind, ts, form, aspects: Vec::new(), purge: Vec::new(), undoes: None, list: None, role: (kind == Kind::Role).then(RoleHead::default), ephemeral: None, own_cover: false, max_blob: MAX_BLOB }
    }

    /// Builds the header (lists above `CHUNK_THRESHOLD` go by link through `sink`), signs it
    /// as `by`, seals who made it (`behind` the author, the outermost step first, none for an author with nothing behind it)
    /// and checks the result against every header rule and that the commit fits one blob.
    /// `dedup` gives each thing's dedup secret.
    pub fn build(mut self, by: &ActingKeys, behind: &[Behind], dedup: &dyn Fn(&Tid) -> Option<Secret32>, sink: &mut dyn BlobSink, rng: &mut dyn CryptoRng) -> Result<Built, Error> {
        let kind = self.kind;
        let author = by.by().actor;

        if let Some(r) = &mut self.role {
            r.sort();
        }

        // parts in canonical order, with their delta hashes
        let mut hashed = Vec::with_capacity(self.aspects.len());
        for a in std::mem::take(&mut self.aspects) {
            let dedup = dedup(&a.tid).ok_or(Error::Build("dedup secret not supplied"))?;
            hashed.push((delta_hash(&dedup, &a.delta), a));
        }
        hashed.sort_by(|(_, a), (_, b)| aspect_order(&a.tid, a.ak.as_str()).cmp(&aspect_order(&b.tid, b.ak.as_str())));
        let mut entries = Vec::with_capacity(hashed.len());
        let mut deltas = Vec::with_capacity(hashed.len());
        for (hash, a) in hashed {
            let (lo, hi) = if kind.has_own_writes() { (a.lo, a.hi) } else { (0, 0) };
            entries.push(AspectEntry {
                tid: a.tid,
                ak: a.ak,
                lo,
                hi,
                purge_by: a.purge_by,
                purge_on_replace: a.purge_on_replace,
                expires: a.expires,
                hash,
                replaces: a.replaces,
                original_floor: if a.replaces.is_some() { a.original_floor } else { 0 },
            });
            deltas.push(a.delta);
        }

        let mut purge = std::mem::take(&mut self.purge);
        purge.sort_by_cached_key(purge_bytes);

        let mut header = Header {
            by: by.by().clone(),
            kind,
            ts: self.ts,
            form: self.form,
            aspects: entries,
            role: self.role,
            purge,
            undoes: self.undoes,
            list: self.list,
            links: Links::default(),
            ephemeral: self.ephemeral,
            inner_author: None,
            own_cover: self.own_cover,
        };
        header.validate().map_err(build_err)?;

        // lists above the threshold go by link
        let mut list_blobs = Vec::new();
        let lists: Vec<(ListField, Vec<u8>)> = ListField::ALL.into_iter().filter_map(|f| header.list_bytes(f).map(|b| (f, b))).filter(|(_, b)| b.len() > CHUNK_THRESHOLD).collect();
        let linked = |f| lists.iter().any(|(g, _)| *g == f);
        // what the inner authors sign covers the lists whole, and the keys of linked ones what the inner authors signed
        let inner_author: Option<std::sync::Arc<[u8]>> = crate::inner_author::seal(&header.inner_digest_for(&linked), behind, rng)?.map(Into::into);
        header.inner_author = inner_author.as_ref().map(|m| osis_base::hash::hash(m));
        // keyed to this header alone, before any is linked (`Header::list_secret`)
        let list_key = if lists.is_empty() {
            None
        } else {
            let dedup = dedup(&author).ok_or(Error::Build("dedup secret of the author not supplied"))?;
            Some(header.list_secret_for(&dedup, &linked))
        };
        for (f, bytes) in lists {
            // its author's record is what a reader needs to resolve the list by: the aspect list
            // of a commit carrying it must be inline (spec/commits.md §2)
            if f == ListField::Aspects && header.aspects.iter().any(|a| a.tid == author && a.ak.as_str() == crate::retention::CREATED) {
                return Err(Error::TooLarge("the aspect list of a commit carrying its author's creation"));
            }
            // no receiver would resolve it (`Header::resolve`)
            if bytes.len() > MAX_LIST_BYTES {
                return Err(Error::TooLarge("header list"));
            }
            let Some(dedup) = &list_key else { continue };
            let mut written = Vec::new();
            let mut prefix = || {
                let mut salt = [0u8; 16];
                rng.fill_bytes(&mut salt);
                Prefix { salt, expiry: header.last_end() }
            };
            let mut rec = Recording { sink: &mut *sink, written: &mut written };
            let link = write_list(&bytes, dedup, &mut rec, &mut prefix)?;
            list_blobs.extend(written);
            header.links.set(f, Some(link));
        }

        let id = header.id();
        let sigs = Sigs::signed(&id, by, inner_author, rng)?;
        let parts = deltas.into_iter().enumerate().map(|(ai, delta)| Part { ai, delta }).collect();
        let commit = CommitBlob { header, sigs, parts };
        // paging keeps deltas far below a blob; a commit whose paged roots still pass it is
        // refused here (spec/commits.md §1)
        if blob_bound(&commit) > self.max_blob {
            return Err(Error::Build(COMMIT_PAST_BLOB));
        }
        // the writer checks its own signature once before anything leaves it (outside the counted
        // costs): a signing bug or a fault in signing fails here, and a faulty signature is
        // never published (it can leak the key)
        let signed = osis_base::costs::paused(|| by.verify(osis_crypto::Domain::Commit, &id.0, &commit.sigs.signatures).ok()).map(|()| crate::Signed::of(&id, &commit.sigs));
        let Some(signed) = signed else { return Err(Error::Build("a commit signature that does not verify")) };
        Ok(Built { commit, list_blobs, signed })
    }
}

/// Records the blobs a tree write puts.
struct Recording<'a> {
    sink: &'a mut dyn BlobSink,
    written: &'a mut Vec<BlobId>,
}

impl BlobSink for Recording<'_> {
    fn put(&mut self, prefix: &Prefix, plaintext: &[u8]) -> Result<(BlobId, [u8; 32]), Error> {
        let r = self.sink.put(prefix, plaintext)?;
        self.written.push(r.0);
        Ok(r)
    }
}
