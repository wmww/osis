//! Chunk, tree-node and page blobs and the blob store plugs (spec/wire.md §6,
//! spec/data-model.md §6, spec/crypto.md §5). The chunk-tree writer and reader are osis-commit's
//! `tree` module, re-exported here under the same names; `BlobWriter`/`BlobReader` are the
//! blob-backed `TreeSink` and `LinkSource`, and implement osis-crdt's `PageSink`/`PageSource` for
//! pages and link pages.

pub use osis_commit::tree::{HashSink, Kid, LinkSource, TreeReader, TreeSink, TreeWriter, node_hash, node_plaintext, parse_node, read_tree, write_tree};

use crate::blob::{Prefix, frame_under, open};
use crate::Error;
use osis_base::{BlobId, ChunkParams, Link, Time};
use osis_crdt::{PageError, PageParams, PageSink, PageSource};
use osis_crypto::{BlobKey, CryptoRngCore, SUITE_1, Secret32, link_hash};
use std::collections::HashMap;

/// How the chunk, tree-node and page blobs of one delta (or one header list) are framed: the
/// thing's dedup secret keys the content hashes; expiry and class go into each prefix
/// (spec/wire.md §5).
#[derive(Clone)]
pub struct Framing {
    pub dedup: Secret32,
    pub expiry: Option<Time>,
    /// The class of the commit the blobs belong to (spec/wire.md §5): an ephemeral commit's
    /// pages are ephemeral.
    pub class: crate::blob::Class,
}

impl Framing {
    /// Whether the blob `link` reaches, framed earlier, keeps its encryption when a delta framed
    /// with `self` reuses it (spec/sync-store.md §1 Chunk reuse): its class is this one's (an
    /// ephemeral blob is held in memory at stores), its expiry is not earlier than this one's,
    /// and the link, carried over verbatim, bears its prefix's salt.
    pub fn keeps(&self, prefix: &Prefix, link: &Link) -> bool {
        let expiry_ok = match (prefix.expiry(), self.expiry) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(old), Some(new)) => old >= new,
        };
        prefix.class() == self.class && expiry_ok && link.salt == *prefix.salt()
    }
}

/// Where blobs go.
pub trait BlobSink {
    fn put(&mut self, id: BlobId, blob: Vec<u8>) -> Result<(), Error>;
}

/// Where blobs come from (`BlobFetch`, notes/architecture.md §2): `Missing` when not held.
pub trait BlobFetch {
    fn fetch(&mut self, id: &BlobId) -> Result<Vec<u8>, Error>;
}

/// A blob store both ways (the node's backs it with osis-store's blob area).
pub trait BlobStore: BlobSink + BlobFetch {}
impl<T: BlobSink + BlobFetch + ?Sized> BlobStore for T {}

/// In-memory blob store for tests.
#[derive(Default, Debug)]
pub struct MemoryBlobs(pub HashMap<BlobId, Vec<u8>>);

impl BlobSink for MemoryBlobs {
    fn put(&mut self, id: BlobId, blob: Vec<u8>) -> Result<(), Error> {
        self.0.insert(id, blob);
        Ok(())
    }
}

impl BlobFetch for MemoryBlobs {
    fn fetch(&mut self, id: &BlobId) -> Result<Vec<u8>, Error> {
        self.0.get(id).cloned().ok_or(Error::Missing)
    }
}

/// Writes chunk, tree-node, page and link-page blobs under one framing, each with a fresh salt
/// and key, and records what it wrote. Built from a [`Reuse`] index of the value's current tree
/// (`BlobWriter::reusing`, which takes the index's framing), a
/// chunk or node of equal content hash keeps its blob when the re-encryption rule allows
/// (spec/sync-store.md §1); reused blobs are not in `written` (the delta does not introduce them).
pub struct BlobWriter<'a> {
    framing: &'a Framing,
    store: &'a mut dyn BlobStore,
    rng: &'a mut dyn CryptoRngCore,
    written: Vec<BlobId>,
    reuse: Option<&'a Reuse>,
    reused: usize,
}

impl<'a> BlobWriter<'a> {
    pub fn new(framing: &'a Framing, store: &'a mut dyn BlobStore, rng: &'a mut dyn CryptoRngCore) -> BlobWriter<'a> {
        BlobWriter { framing, store, rng, written: Vec::new(), reuse: None, reused: 0 }
    }

    /// Dedup by reuse against an index of the current tree, framing with the index's framing
    /// (the re-encryption rule was evaluated against it).
    pub fn reusing(reuse: &'a Reuse, store: &'a mut dyn BlobStore, rng: &'a mut dyn CryptoRngCore) -> BlobWriter<'a> {
        let mut w = BlobWriter::new(&reuse.framing, store, rng);
        w.reuse = Some(reuse);
        w
    }

    /// Blobs reused instead of written.
    pub fn reused(&self) -> usize {
        self.reused
    }

    /// A reusable old chunk: held, intact, equal bytes, and kept by the re-encryption rule.
    fn reuse_chunk(&mut self, hash: &[u8; 32], bytes: &[u8]) -> Result<Option<Link>, Error> {
        let Some(old) = self.reuse.and_then(|r| r.chunks.get(hash)).copied() else { return Ok(None) };
        Ok(match open_held(self.store, &old)? {
            Some((prefix, pt)) if pt == bytes && self.framing.keeps(&prefix, &old) => Some(old),
            _ => None,
        })
    }

    pub fn written(&self) -> &[BlobId] {
        &self.written
    }

    /// Frames `plaintext` under a fresh key, salted as a piece of the framing's thing, as a blob
    /// whose link carries `hash`.
    pub fn put_blob(&mut self, hash: [u8; 32], plaintext: &[u8]) -> Result<Link, Error> {
        let fresh = BlobKey::fresh(self.rng);
        let salt = osis_crypto::piece_salt(&self.framing.dedup, fresh.secret().expose());
        let prefix = Prefix::new(salt, self.framing.expiry)?.with_class(self.framing.class);
        let (key, blob) = frame_under(fresh, &prefix, plaintext)?;
        let id = crate::blob::blob_id(&blob);
        self.store.put(id, blob)?;
        self.written.push(id);
        Ok(Link { hash, blob: id, suite: SUITE_1, key: *key.expose(), salt })
    }
}

impl TreeSink for BlobWriter<'_> {
    fn chunk(&mut self, bytes: &[u8]) -> Result<Link, osis_commit::Error> {
        let hash = link_hash(&self.framing.dedup, bytes);
        if let Some(old) = self.reuse_chunk(&hash, bytes)? {
            self.reused += 1;
            return Ok(old);
        }
        self.put_blob(hash, bytes)
    }
    fn node(&mut self, level: u64, kids: &[Kid]) -> Result<Link, osis_commit::Error> {
        let hash = node_hash(&self.framing.dedup, level, kids);
        if let Some((old, children)) = self.reuse.and_then(|r| r.nodes.get(&hash))
            && *children == kids_digest(kids)
        {
            let old = *old;
            self.reused += 1;
            return Ok(old);
        }
        self.put_blob(hash, &node_plaintext(level, kids)?)
    }
}

/// Pages and link pages: content hash `kdf("link", d, plaintext)`.
impl PageSink for BlobWriter<'_> {
    fn put(&mut self, plaintext: &[u8]) -> Result<Link, PageError> {
        Ok(self.put_blob(link_hash(&self.framing.dedup, plaintext), plaintext)?)
    }
    fn params(&self) -> PageParams {
        PageParams::wire()
    }
}

/// The blob of `link` if held, intact and opening under its key; only `Storage` fails.
fn open_held(fetch: &mut dyn BlobFetch, link: &Link) -> Result<Option<(Prefix, Vec<u8>)>, Error> {
    let blob = match fetch.fetch(&link.blob) {
        Ok(b) => b,
        Err(e @ Error::Storage(_)) => return Err(e),
        Err(_) => return Ok(None),
    };
    if link.suite != SUITE_1 || crate::blob::blob_id(&blob) != link.blob {
        return Ok(None);
    }
    Ok(open(&blob, &Secret32::from_bytes(link.key)).ok())
}

/// Digest of a node's exact links (a node is reused only over the very blobs it links; its
/// content hash covers the lengths).
fn kids_digest(kids: &[Kid]) -> [u8; 32] {
    let mut h = osis_base::hash::Hasher::new();
    for (l, _) in kids {
        h.update(&osis_base::cbor::link_bytes(l));
    }
    h.finalize()
}

/// What a new version of a large value may reuse from the current tree (spec/sync-store.md §1,
/// notes/local-store.md): chunk links by content hash, and node links whose blob the
/// re-encryption rule keeps, with the digest of their children. Memory: one link per chunk and
/// node of the current tree.
pub struct Reuse {
    /// The new delta's framing: the rule is evaluated against it, and the writer frames with it.
    framing: Framing,
    chunks: HashMap<[u8; 32], Link>,
    nodes: HashMap<[u8; 32], (Link, [u8; 32])>,
}

impl Reuse {
    /// Walks the tree under `root` through the held node blobs (each verified; a missing,
    /// corrupt or foreign node just indexes nothing below it), visiting at most
    /// `max_len / CHUNK_MIN + 1` chunk links. Only `Storage` fails.
    pub fn index(root: &Link, framing: Framing, fetch: &mut dyn BlobFetch, params: ChunkParams, max_len: usize) -> Result<Reuse, Error> {
        let mut r = Reuse { framing, chunks: HashMap::new(), nodes: HashMap::new() };
        let mut budget = (max_len / params.min.max(1)).saturating_add(1);
        let mut stack = vec![*root];
        let mut seen = std::collections::HashSet::new();
        while let Some(link) = stack.pop() {
            if !seen.insert(link.hash) {
                continue;
            }
            let Some((prefix, level, kids)) = Self::node(&r.framing, fetch, &link)? else { continue };
            if r.framing.keeps(&prefix, &link) {
                r.nodes.insert(link.hash, (link, kids_digest(&kids)));
            }
            for (l, _) in kids.into_iter().rev() {
                if level > 1 {
                    stack.push(l);
                    continue;
                }
                if budget == 0 {
                    return Ok(r);
                }
                budget -= 1;
                r.chunks.entry(l.hash).or_insert(l);
            }
        }
        Ok(r)
    }

    fn node(framing: &Framing, fetch: &mut dyn BlobFetch, link: &Link) -> Result<Option<(Prefix, u64, Vec<Kid>)>, Error> {
        let Some((prefix, pt)) = open_held(fetch, link)? else { return Ok(None) };
        let Ok((level, kids)) = parse_node(&pt) else { return Ok(None) };
        if node_hash(&framing.dedup, level, &kids) != link.hash {
            return Ok(None);
        }
        Ok(Some((prefix, level, kids)))
    }

    /// Never reuses `blob` (a chunk or node a peer deleted, spec/sync-store.md §1): it is written
    /// afresh, and so is every node above it.
    pub fn exclude(&mut self, blob: &BlobId) {
        self.chunks.retain(|_, l| l.blob != *blob);
        self.nodes.retain(|_, (l, _)| l.blob != *blob);
    }
}

/// What a judged delta's pages are framed for: its expiry and its commit's class.
struct Judging {
    expiry: Option<Time>,
    class: crate::blob::Class,
}

/// Fetches and decrypts linked blobs, checking the blob ID and suite.
pub struct BlobReader<'a> {
    pub dedup: &'a Secret32,
    fetch: &'a mut dyn BlobFetch,
    /// Judging a delta: each page's prefix must be its framing (`judging`).
    judging: Option<Judging>,
}

impl<'a> BlobReader<'a> {
    pub fn new(dedup: &'a Secret32, fetch: &'a mut dyn BlobFetch) -> BlobReader<'a> {
        BlobReader { dedup, fetch, judging: None }
    }

    /// A reader of the pages of delta `ai` of a commit headed `h` being judged (spec/commits.md §4,
    /// spec/wire.md §5): a page whose blob prefix does not bear its link's salt, or not the
    /// delta's expiry and the commit's class, is `PageError::Framing`. Invariant: a page applies only where its
    /// blob's prefix is its delta's framing, so it expires at stores with its delta. A part already
    /// judged is read again without it.
    pub fn judging(dedup: &'a Secret32, h: &osis_commit::Header, ai: usize, fetch: &'a mut dyn BlobFetch) -> BlobReader<'a> {
        let judging = Judging { expiry: h.ends(ai).map(Time), class: crate::blob::Class::of_marker(h.ephemeral) };
        BlobReader { dedup, fetch, judging: Some(judging) }
    }

    fn open_link(&mut self, link: &Link) -> Result<(Prefix, Vec<u8>), Error> {
        if link.suite != SUITE_1 {
            return Err(Error::Crypto(osis_crypto::Error::UnknownSuite(u64::from(link.suite))));
        }
        let blob = self.fetch.fetch(&link.blob)?;
        if crate::blob::blob_id(&blob) != link.blob {
            return Err(Error::Verify("blob id"));
        }
        open(&blob, &Secret32::from_bytes(link.key))
    }
}

impl LinkSource for BlobReader<'_> {
    fn plaintext(&mut self, link: &Link) -> Result<Vec<u8>, osis_commit::Error> {
        Ok(self.open_link(link)?.1)
    }
}

impl PageSource for BlobReader<'_> {
    fn get(&mut self, link: &Link) -> Result<Vec<u8>, PageError> {
        // counted: tests read how many pages decodes and walks opened
        osis_base::costs::count("pages read", 1);
        let (prefix, pt) = self.open_link(link)?;
        if link_hash(self.dedup, &pt) != link.hash {
            return Err(PageError::Corrupt);
        }
        if let Some(j) = &self.judging
            && (prefix.salt() != &link.salt || prefix.expiry() != j.expiry || prefix.class() != j.class)
        {
            return Err(PageError::Framing);
        }
        Ok(pt)
    }
    fn params(&self) -> PageParams {
        PageParams::wire()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osis_base::{Value, encode};
    use osis_crypto::SeededRng;
    use proptest::prelude::*;

    const SMALL: ChunkParams = ChunkParams { min: 16, max: 64, mask_bits: 4 };

    fn data(n: usize, seed: u8) -> Vec<u8> {
        let mut out = vec![0u8; n];
        osis_base::hash::Hasher::new().update(&[seed]).finalize_xof(&mut out);
        out
    }

    fn framing() -> Framing {
        Framing { dedup: Secret32::from_bytes([7; 32]), expiry: Some(Time(99)), class: crate::blob::Class::Durable }
    }

    // spec/wire.md §6, spec/crypto.md §5: chunk and node blobs round trip through framing; the
    // reader verifies blob IDs and content hashes; prefixes carry the expiry and fresh salts.
    #[test]
    fn blob_round_trip() {
        let f = framing();
        let mut store = MemoryBlobs::default();
        let mut rng = SeededRng::from_u64(0);
        let d = data(5_000, 0);
        let mut w = BlobWriter::new(&f, &mut store, &mut rng);
        let root = write_tree(&mut w, SMALL, &d).unwrap();
        let written = w.written().to_vec();
        assert_eq!(written.len(), store.0.len());
        let mut salts = std::collections::BTreeSet::new();
        for id in &written {
            let p = Prefix::parse(&store.0[id]).unwrap();
            assert_eq!(p.expiry(), Some(Time(99)));
            salts.insert(*p.salt());
        }
        assert_eq!(salts.len(), written.len());
        let dedup = f.dedup.clone();
        let mut r = BlobReader::new(&dedup, &mut store);
        assert_eq!(read_tree(&root, &dedup, &mut r, SMALL, usize::MAX).unwrap(), d);
        assert!(matches!(read_tree(&root, &dedup, &mut r, SMALL, 100), Err(osis_commit::Error::TooLarge(_))));
        // Same content, another writer: same root hash, other blobs.
        let mut store2 = MemoryBlobs::default();
        let mut w2 = BlobWriter::new(&f, &mut store2, &mut rng);
        let root2 = write_tree(&mut w2, SMALL, &d).unwrap();
        assert_eq!(root2.hash, root.hash);
        assert_ne!(root2.blob, root.blob);
    }

    // spec/wire.md §6: a mismatched content hash, swapped blob or wrong level is bad input.
    #[test]
    fn reader_rejects() {
        let f = framing();
        let mut store = MemoryBlobs::default();
        let mut rng = SeededRng::from_u64(0);
        let d = data(3_000, 0);
        let root = write_tree(&mut BlobWriter::new(&f, &mut store, &mut rng), SMALL, &d).unwrap();
        let dedup = f.dedup.clone();
        let other = Secret32::from_bytes([8; 32]);
        assert!(matches!(read_tree(&root, &other, &mut BlobReader::new(&other, &mut store), SMALL, usize::MAX), Err(osis_commit::Error::Corrupt)));
        let mut bad = root;
        bad.hash[0] ^= 1;
        assert!(read_tree(&bad, &dedup, &mut BlobReader::new(&dedup, &mut store), SMALL, usize::MAX).is_err());
        // Replace one chunk blob by another's bytes: blob ID mismatch.
        let ids: Vec<BlobId> = store.0.keys().copied().collect();
        let swapped = store.0[&ids[1]].clone();
        store.0.insert(ids[0], swapped);
        assert!(read_tree(&root, &dedup, &mut BlobReader::new(&dedup, &mut store), SMALL, usize::MAX).is_err());
        // A level-2 root claimed over chunk links fails its level check.
        assert!(parse_node(&node_plaintext(49, &[(root, 1)]).unwrap()).is_err());
        assert!(parse_node(&node_plaintext(1, &[]).unwrap()).is_err());
        assert!(parse_node(&encode(&Value::List(vec![Value::Int(1), Value::List(vec![Value::Int(0)]), Value::List(vec![Value::Int(0)])]))).is_err());
        // A node without lengths does not parse.
        assert!(parse_node(&encode(&Value::List(vec![Value::Int(1), Value::List(vec![Value::link(root)])]))).is_err());
    }

    /// Counts fetches.
    struct Counting<'a>(&'a mut MemoryBlobs, usize);
    impl BlobFetch for Counting<'_> {
        fn fetch(&mut self, id: &BlobId) -> Result<Vec<u8>, Error> {
            self.1 += 1;
            self.0.fetch(id)
        }
    }

    /// The blob of `link` framed again under its own key and salt with a later expiry (one a
    /// reuse keeps): another blob ID, the same plaintext.
    fn reframed(store: &MemoryBlobs, link: &Link) -> Vec<u8> {
        let (p, pt) = open(&store.0[&link.blob], &Secret32::from_bytes(link.key)).unwrap();
        let p2 = Prefix::new(*p.salt(), Some(Time(1_000))).unwrap().with_class(p.class());
        osis_crypto::aead::drawn_again(&link.key);
        crate::blob::frame_under(osis_crypto::BlobKey::of_blob(Secret32::from_bytes(link.key)), &p2, &pt).unwrap().1
    }

    // spec/sync-store.md §1 (chunk reuse), spec/wire.md §6: an index of the current tree walks a
    // node repeated by content once, visits at most max_len / CHUNK_MIN + 1 chunk links, and indexes
    // only a node whose blob is the one its link names, in suite 1, of its link's content hash.
    #[test]
    fn reuse_indexes_only_what_reads_back() {
        let f = framing();
        let mut store = MemoryBlobs::default();
        let mut rng = SeededRng::from_u64(0);
        // equal chunks of 64 bytes: three equal level-1 nodes of 512 links (a link whose hash
        // starts 0x00 would close them early)
        let p = ChunkParams { min: 64, max: 64, mask_bits: 63 };
        let chunk = (0u8..).map(|i| data(64, i)).find(|c| link_hash(&f.dedup, c)[0] != 0).unwrap();
        let root = write_tree(&mut BlobWriter::new(&f, &mut store, &mut rng), p, &chunk.repeat(3 * 512)).unwrap();
        let mut c = Counting(&mut store, 0);
        let r = Reuse::index(&root, f.clone(), &mut c, p, usize::MAX).unwrap();
        assert_eq!((c.1, r.nodes.len(), r.chunks.len()), (2, 2, 1), "the root and one level-1 node");
        // distinct chunks past the budget
        let d = data(5_000, 1);
        let root = write_tree(&mut BlobWriter::new(&f, &mut store, &mut rng), SMALL, &d).unwrap();
        assert_eq!(Reuse::index(&root, f.clone(), &mut store, SMALL, 10 * SMALL.min).unwrap().chunks.len(), 11);
        assert!(Reuse::index(&root, f.clone(), &mut store, SMALL, usize::MAX).unwrap().chunks.len() > 11);
        let indexes = |store: &mut MemoryBlobs, l: &Link| Reuse::index(l, f.clone(), store, SMALL, usize::MAX).unwrap().nodes.contains_key(&l.hash);
        assert!(indexes(&mut store, &root));
        // a link of another content hash, another suite, or a blob held under another's ID
        assert!(!indexes(&mut store, &Link { hash: [3; 32], ..root }));
        assert!(!indexes(&mut store, &Link { suite: 2, ..root }));
        let other = reframed(&store, &root);
        store.0.insert(root.blob, other);
        assert!(!indexes(&mut store, &root));
    }

    // spec/wire.md §5, §6: a reader takes a blob only as the one its link names
    #[test]
    fn reader_checks_the_blob_id() {
        let f = framing();
        let mut store = MemoryBlobs::default();
        let mut rng = SeededRng::from_u64(0);
        let link = PageSink::put(&mut BlobWriter::new(&f, &mut store, &mut rng), b"page").unwrap();
        let other = reframed(&store, &link);
        store.0.insert(link.blob, other);
        let dedup = f.dedup.clone();
        assert!(matches!(BlobReader::new(&dedup, &mut store).plaintext(&link), Err(osis_commit::Error::Verify(_))), "same key and plaintext, another blob");
    }

    // spec/crdt.md §8, spec/wire.md §6: pages go through PageSink/PageSource as blobs with
    // content hash kdf("link", d, plaintext).
    #[test]
    fn pages() {
        let f = framing();
        let mut store = MemoryBlobs::default();
        let mut rng = SeededRng::from_u64(0);
        let link = PageSink::put(&mut BlobWriter::new(&f, &mut store, &mut rng), b"page").unwrap();
        assert_eq!(link.hash, link_hash(&f.dedup, b"page"));
        let dedup = f.dedup.clone();
        let mut r = BlobReader::new(&dedup, &mut store);
        assert_eq!(r.get(&link).unwrap(), b"page");
        let mut bad = link;
        bad.hash = [0; 32];
        assert_eq!(r.get(&bad), Err(PageError::Corrupt));
        bad = link;
        bad.blob = BlobId([1; 32]);
        assert_eq!(r.get(&bad), Err(PageError::Missing));
        bad = Link { suite: 2, ..link };
        assert_eq!(r.plaintext(&bad), Err(Error::Crypto(osis_crypto::Error::UnknownSuite(2))), "parked");
        // spec/commits.md §4: judged, a page bears its link's salt, its delta's expiry and its commit's class
        let mut get = |link: &Link, expiry, class| BlobReader { judging: Some(Judging { expiry, class }), ..BlobReader::new(&dedup, &mut store) }.get(link).map(drop);
        use crate::Class::{Durable, Ephemeral};
        assert_eq!(get(&link, f.expiry, Durable), Ok(()));
        for (link, expiry, class) in [(Link { salt: [9; 16], ..link }, f.expiry, Durable), (link, None, Durable), (link, f.expiry, Ephemeral)] {
            assert_eq!(get(&link, expiry, class), Err(PageError::Framing));
        }
    }

    // spec/crdt.md §8, spec/sync-streams.md §5, spec/commits.md §1: a paged snapshot goes out through
    // BlobWriter (pages framed with the delta's expiry and class) and
    // back through BlobReader; without a page the commit cannot apply (Missing, fetch and retry).
    #[test]
    fn paged_snapshot() {
        use osis_crdt::{AnyView, CounterRange, DeltaCtx, DeltaKind, Frontiers, Interner, Snapshot, Source, Writer, create, decode_snapshot, encode_snapshot};
        use osis_base::{Tid, Ts};
        let ts = Ts::from_u64(1 << 40).unwrap();
        let own = Source::session(osis_crdt::Session { node: Tid::from_bytes([5; 15]), nonce: [0; osis_crdt::SESSION_NONCE_LEN] });
        let elems: osis_base::ValueSet = (0..20_000).map(|i| Value::Str(format!("element {i}"))).collect();
        let fragment = create(&mut Writer::new(ts, own.clone(), 1), &AnyView, &Value::Set(elems)).unwrap();
        let snap = Snapshot { absorbed: Default::default(), facts: Default::default(), nonce: [0; 16], fragment, frontiers: Frontiers::default() };
        let cx = DeltaCtx { ts, own: Source::session(osis_crdt::Session { node: Tid::from_bytes([250; 15]), nonce: [0; osis_crdt::SESSION_NONCE_LEN] }), range: CounterRange::EMPTY, kind: DeltaKind::Snapshot };
        let f = framing();
        let mut store = MemoryBlobs::default();
        let mut rng = SeededRng::from_u64(0);
        let mut w = BlobWriter::new(&f, &mut store, &mut rng);
        let bytes = encode_snapshot(&snap, &cx, Some(&mut w)).unwrap();
        let written = w.written().to_vec();
        assert!(written.len() > 3);
        for id in &written {
            assert_eq!(Prefix::parse(&store.0[id]).unwrap().expiry(), f.expiry);
        }
        let mut r = BlobReader::new(&f.dedup, &mut store);
        assert_eq!(decode_snapshot(&bytes, &cx, &mut Interner::new(), Some(&mut r)).unwrap().fragment, snap.fragment);
        store.0.remove(&written[1]);
        let mut r = BlobReader::new(&f.dedup, &mut store);
        assert!(matches!(decode_snapshot(&bytes, &cx, &mut Interner::new(), Some(&mut r)), Err(osis_crdt::Error::Page(PageError::Missing))));
    }

    proptest! {
        // spec/wire.md §6: round trip for random sizes incl. empty; incremental equals one-shot.
        #[test]
        fn round_trip(n in 0usize..3000, seed in any::<u8>(), piece in 1usize..500) {
            let f = framing();
            let d = data(n, seed);
            let mut store = MemoryBlobs::default();
            let mut rng = SeededRng::from_u64(u64::from(seed));
            let mut bw = BlobWriter::new(&f, &mut store, &mut rng);
            let mut w = TreeWriter::new(SMALL);
            for p in d.chunks(piece) {
                w.write(&mut bw, p).unwrap();
            }
            let root = w.finish(&mut bw).unwrap();
            let mut hs = HashSink::new(f.dedup.clone());
            prop_assert_eq!(write_tree(&mut hs, SMALL, &d).unwrap().hash, root.hash);
            let dedup = f.dedup.clone();
            prop_assert_eq!(read_tree(&root, &dedup, &mut BlobReader::new(&dedup, &mut store), SMALL, usize::MAX).unwrap(), d);
        }
    }
}
