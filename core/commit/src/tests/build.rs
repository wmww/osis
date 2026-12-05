//! Builder, header-list links, sections, purge rewrite (spec/commits.md §1, §5; spec/wire.md
//! §4, §6; spec/sync-judgement.md §1).

use crate::tests::{SESSION, t, ts};
use crate::tests::verify::{TestSecrets, register_delta, sec};
use crate::*;
use osis_base::format::{CHUNK_THRESHOLD, MAX_BLOB};
use osis_base::{Ak, CommitId, Tid, Ts, Value};
use osis_crdt::{AnyView, Delta, Writer, create, encode_delta};
use osis_crypto::{SeededRng, Secret32, SigningSecret};
use osis_schema::{PurgeBy};

pub(crate) fn key() -> SigningSecret {
    SigningSecret::from_seed(&Secret32::from_bytes([0x41; 32]))
}

pub(crate) fn rng() -> SeededRng {
    SeededRng::from_seed([0x55; 32])
}

pub(crate) fn content(n: usize) -> CommitBuilder {
    let at = ts(1_000_000);
    let mut b = CommitBuilder::new(Kind::Content, at, t(1), crate::Path::through(t(2)), SESSION);
    for i in 0..n {
        let d = register_delta(t(1), at, 1, &format!("v{i}"));
        let tid = Tid::from_bytes([(i % 251) as u8, (i / 251) as u8, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7]);
        b.aspects.push(AspectWrite::new(tid, Ak::new("app:title.0").unwrap(), 1, 2, d));
    }
    b
}

/// A role commit writing one `roles.0` delta.
fn role() -> CommitBuilder {
    let at = ts(1_000_000);
    let mut b = CommitBuilder::new(Kind::Role, at, t(1), crate::Path::default(), Form::Commit);
    let mut a = AspectWrite::new(t(3), Ak::new("roles.0").unwrap(), 1, 2, register_delta(t(1), at, 1, "a"));
    a.purge_by = retention::ROLE_PURGE_BY;
    b.aspects.push(a);
    b
}

/// A frontier whose list goes by link in several chunks.
fn big_frontier() -> std::sync::Arc<[CommitId]> {
    let ids: std::collections::BTreeSet<CommitId> = (0..20_000u32).map(|i| CommitId(osis_base::hash::hash(&i.to_le_bytes()))).collect();
    ids.into_iter().collect()
}

fn dedup(t: &Tid) -> Option<Secret32> {
    TestSecrets { admin: true }.dedup(t)
}

fn build(b: CommitBuilder, sink: &mut MemoryBlobs) -> Result<Built, Error> {
    b.build(&key(), &TestSecrets { admin: true }, sink, &mut rng())
}

// spec/commits.md §1, §5, spec/wire.md §4: a built content commit verifies; its delete keys follow the
// untyped `admin` purge-by (level 1, one per thing).
#[test]
fn build_content() {
    let mut sink = MemoryBlobs::default();
    let built = build(content(3), &mut sink).unwrap();
    let c = &built.commit;
    assert!(sink.blobs.is_empty());
    assert_eq!(c.header.aspects.len(), 3);
    assert!(c.header.keys.iter().all(|t| t.level == 1));
    assert_eq!(c.header.keys.len(), 3);
    let back = CommitBlob::decode(&c.encode()).unwrap();
    assert_eq!(&back, c);
    assert_eq!(verify_blob(&back, &key().verifying_key(), &dedup, None).unwrap().len(), 3);
}

// spec/commits.md §2, §6: a role commit's `expires` is refused; so is `expires` beside a purge
// request.
#[test]
fn build_role_commit_and_refusals() {
    let at = ts(1_000_000);
    let mut b = CommitBuilder::new(Kind::Role, at, t(1), crate::Path::default(), Form::Commit);
    // empty `roles.0` maps: a core-aspect delta must fit the core type
    let roles = |nonce: u8| {
        let mut w = Writer::new(at, Form::Commit.own_source(t(1), CommitId([0; 32])), 1);
        let fragment = create(&mut w, &AnyView, &Value::Map(Default::default())).unwrap();
        encode_delta(&Delta { nonce: [nonce; 16], fragment }, &writer_ctx(Form::Commit, Kind::Role, at, t(1), 1, 2), None).unwrap()
    };
    let mut a = AspectWrite::new(t(3), Ak::new("roles.0").unwrap(), 1, 2, roles(1));
    a.purge_by = retention::ROLE_PURGE_BY;
    b.aspects.push(a);
    let mut sink = MemoryBlobs::default();
    let built = build(b.clone(), &mut sink).unwrap();
    assert_eq!(built.commit.header.keys.len(), 1);
    verify_blob(&built.commit, &key().verifying_key(), &dedup, None).unwrap();
    let mut bad = b.clone();
    bad.expires = Some(at.wall_ms().0 + 10);
    assert!(matches!(build(bad, &mut sink), Err(Error::Build(_))));
    let mut p = content(1);
    p.expires = Some(at.wall_ms().0 + 10);
    p.purge.push(PurgeItem::Aspect { tid: t(9), ak: Ak::new("app:title.0").unwrap() });
    assert_eq!(retention::purge_keep_until(&build(p.clone(), &mut sink).unwrap().commit.header), p.expires);
    p.expires = None;
    let built = build(p, &mut sink).unwrap();
    assert_eq!(retention::purge_keep_until(&built.commit.header), Some(at.wall_ms().0 + osis_base::format::ROLE_KEEP_MS));
}

// spec/wire.md §4 (Inline or link): the aspect list of a commit carrying its signer's own
// `created.0` is inline, whatever its size (a reader resolves a linked list by that record): too
// large to be inline, it is refused; another thing's creation goes by link as any.
#[test]
fn a_signers_creation_keeps_its_aspect_list_inline_spec_wire_4() {
    for (on, refused) in [(t(1), true), (t(9), false)] {
        let mut b = content(2000);
        let mut a = AspectWrite::new(on, Ak::new("created.0").unwrap(), 1, 2, register_delta(t(1), ts(1_000_000), 1, "r"));
        a.purge_by = PurgeBy::Admin;
        b.aspects.push(a);
        let r = build(b, &mut MemoryBlobs::default());
        if refused {
            assert!(matches!(r, Err(Error::TooLarge(m)) if m.contains("creation")));
        } else {
            assert!(r.unwrap().commit.header.links.aspects.is_some());
        }
    }
}

// spec/wire.md §4, §6: a list above CHUNK_THRESHOLD goes by link to a chunk tree keyed by the
// signer's dedup secret; a decoder resolves it and gets the same header and commit ID.
#[test]
fn list_overflow_links() {
    let mut sink = MemoryBlobs::default();
    let mut b = content(2000);
    // a level-2 key listed, to which the list blobs do not commit
    for a in &mut b.aspects {
        a.purge_by = PurgeBy::AuthorOrAdmin;
    }
    let built = build(b, &mut sink).unwrap();
    let h = &built.commit.header;
    assert!(h.links.aspects.is_some());
    assert!(h.links.keys.is_none());
    assert!(!built.list_blobs.is_empty());
    assert_eq!(built.list_blobs.len(), sink.blobs.len());
    // one path in the clear for its 2000 things: past its lists by link the header is small
    assert!(matches!(h.path, crate::Paths::One(_)));
    assert!(h.encode().len() < CHUNK_THRESHOLD);
    // header-list blobs commit to no delete key (spec/wire.md §5), under their own link
    // blinds (the sink draws each key)
    for (p, _) in sink.blobs.values() {
        assert!(p.keys.is_empty());
    }
    let bytes = built.commit.encode();
    let mut back = CommitBlob::decode(&bytes).unwrap();
    assert!(!back.header.is_resolved());
    assert!(matches!(back.header.validate(), Err(Error::Missing)));
    assert!(matches!(back.header.resolve(&mut MemoryBlobs::default(), &sec(0xd0, &t(1))), Err(Error::Missing)));
    assert!(matches!(back.header.resolve(&mut sink, &sec(0xd0, &t(9))), Err(Error::Corrupt)));
    back.header.resolve(&mut sink, &sec(0xd0, &t(1))).unwrap();
    assert_eq!(&back, &built.commit);
    assert_eq!(back.id(), built.commit.id());
    verify_blob(&back, &key().verifying_key(), &dedup, None).unwrap();
}

// A list no receiver would resolve (`MAX_LIST_BYTES`) fails at its signer, so a lowering's frontier
// too large stamps nothing only the signer could apply.
#[test]
fn list_over_the_bound_refused_at_the_signer() {
    let b = role();
    let mut sink = MemoryBlobs::default();
    // the most IDs that fit the bound, and one more
    let of = |n: usize| -> std::sync::Arc<[CommitId]> { (0..n as u32).map(|i| { let mut b = [0u8; 32]; b[..4].copy_from_slice(&i.to_be_bytes()); CommitId(b) }).collect() };
    let len = |ids: &[CommitId]| { let mut out = Vec::new(); crate::put_frontier(&mut out, ids); out.len() };
    let room = (MAX_LIST_BYTES - len(&of(0)) - 4) / 34;
    let mut fits = b.clone();
    fits.frontier = Some(of(room));
    assert!(len(fits.frontier.as_ref().unwrap()) <= MAX_LIST_BYTES && len(&of(room + 1)) > MAX_LIST_BYTES);
    let built = build(fits, &mut sink).unwrap();
    let link = built.commit.header.links.frontier.expect("linked");
    assert_eq!(read_list(&link, &built.commit.header.list_secret(&sec(0xd0, &t(1))), &mut sink, MAX_LIST_BYTES).unwrap().len(), len(&of(room)));
    let mut over = b;
    over.frontier = Some(of(room + 1));
    assert!(matches!(build(over, &mut sink), Err(Error::TooLarge("header list"))));
    // a hand-built commit past the bound is bad input at every receiver, not a local refusal
    let d = sec(0xd0, &t(1));
    let mut prefix = || crate::keys::Prefix { salt: [7; 16], thing: osis_base::Tid::from_bytes([0; 15]), expiry: None, keys: Vec::new() };
    let mut h = built.commit.header.clone();
    h.frontier = None;
    let mut bytes = Vec::new();
    crate::put_frontier(&mut bytes, &of(room + 1));
    let big = write_list(&bytes, &h.list_secret(&d), &mut sink, &mut prefix).unwrap();
    h.links.frontier = Some(big);
    let e = h.resolve(&mut sink, &d).unwrap_err();
    assert!(matches!(e, Error::Invalid(_)), "{e:?}");
    assert_eq!(osis_base::Classified::class(&e), osis_base::ErrorClass::BadInput);
}

// spec/wire.md §4 Inline or link (notes/decode-bounds.md): a linked list is keyed to its own header,
// so another commit naming its tree resolves nothing: a node holds a commit's lists only as its signer
// delivered them, never one shared list per small commit (each would hold it whole again)
#[test]
fn a_linked_list_serves_its_own_commit_only_spec_wire_4() {
    let mut b = role();
    b.frontier = Some(big_frontier());
    let mut sink = MemoryBlobs::default();
    let built = build(b, &mut sink).unwrap();
    let d = sec(0xd0, &t(1));
    let own = |h: &Header, sink: &mut MemoryBlobs| {
        let mut back = Header::decode(&h.encode())?;
        back.resolve(sink, &d).map(|()| back)
    };
    assert_eq!(own(&built.commit.header, &mut sink).unwrap().frontier, built.commit.header.frontier);
    // the same list under any other header: a later ts, another blind
    let mut later = built.commit.header.clone();
    later.ts = ts(1_000_001);
    let mut blind = built.commit.header.clone();
    blind.blind = [9; 16];
    for h in [later, blind] {
        assert!(matches!(own(&h, &mut sink), Err(Error::Corrupt)), "{:?}", own(&h, &mut sink).map(|h| h.id()));
    }
}

// spec/wire.md §4: a linked list at or below the threshold is rejected.
#[test]
fn small_linked_list_rejected() {
    let mut sink = MemoryBlobs::default();
    let built = build(content(2), &mut sink).unwrap();
    let mut h = built.commit.header.clone();
    let bytes = h.list_bytes(ListField::Aspects).unwrap();
    let d = sec(0xd0, &t(2));
    let key = h.list_secret_for(&d, &|f| f == ListField::Aspects);
    let mut salt = 0u8;
    let link = write_list(&bytes, &key, &mut sink, &mut || {
        salt += 1;
        Prefix { salt: [salt; 16], thing: osis_base::Tid::from_bytes([0; 15]), expiry: None, keys: vec![] }
    })
    .unwrap();
    assert_eq!(read_list(&link, &key, &mut sink, MAX_LIST_BYTES).unwrap(), bytes);
    h.links.aspects = Some(link);
    let mut back = Header::decode(&h.encode()).unwrap();
    assert!(back.aspects.is_empty());
    assert!(matches!(back.resolve(&mut sink, &d), Err(Error::Malformed(_))));
}

fn mixed() -> CommitBlob {
    let mut b = content(6);
    for (i, a) in b.aspects.iter_mut().enumerate() {
        // one thing, so the key sets differ only by purge-by
        a.tid = t(3);
        a.ak = Ak::new(format!("app:f{i}.0")).unwrap();
        if i % 2 == 1 {
            a.purge_by = PurgeBy::Writer;
        }
    }
    b.expires = Some(9_000_000_000);
    build(b, &mut MemoryBlobs::default()).unwrap().commit
}

// spec/wire.md §4, spec/sync-judgement.md §1: one blob per commit, one section per reader; a
// reader opens its section and nothing else (invariant: a non-reader learns only the `ai`
// list and the size), the opened parts verify alone, a sealed section is copied verbatim into
// a fresh encryption and still opens there; the prefix groups are the distinct key sets.
#[test]
fn sections_per_reader() {
    let c = mixed();
    let reader = |ai: usize| u8::from(ai.is_multiple_of(3));
    let secret = |r: &u8| Secret32::from_bytes([*r + 1; 32]);
    let mut rng = SeededRng::from_u64(0);
    let env = seal_commit(&c, &c.header, reader, |r, _| Some((secret(r), vec![])), &[], &mut rng).unwrap();
    assert_eq!(env.id(), c.id());
    assert_eq!(env.sections.len(), 2);
    assert_eq!(env.sections[0].ais, vec![0, 3]);
    assert_eq!(env.sections[1].ais, vec![1, 2, 4, 5]);
    let back = Envelope::decode(&env.encode()).unwrap();
    assert_eq!(back, env);
    // reader 1 opens its section alone; reader 0 (the other secret) its own; nobody neither
    let o1 = env.open(|_| vec![secret(&1)]).unwrap();
    assert_eq!(o1.commit.parts.iter().map(|p| p.ai).collect::<Vec<_>>(), vec![0, 3]);
    assert_eq!(o1.sealed.len(), 1);
    verify_blob(&o1.commit, &key().verifying_key(), &dedup, None).unwrap();
    assert_eq!(CommitBlob::decode(&o1.commit.encode()).unwrap(), o1.commit);
    let o0 = env.open(|s| if s.ais.contains(&1) { vec![Secret32::from_bytes([9; 32]), secret(&0)] } else { vec![] }).unwrap();
    assert_eq!(o0.commit.parts.iter().map(|p| p.ai).collect::<Vec<_>>(), vec![1, 2, 4, 5]);
    let none = env.open(|_| vec![Secret32::from_bytes([9; 32])]).unwrap();
    assert!(none.commit.parts.is_empty() && none.sealed.len() == 2);
    // a fresh encryption by reader 1 carries reader 0's section byte for byte
    let again = seal_commit(&o1.commit, &c.header, reader, |r, _| Some((secret(r), vec![])), &o1.sealed, &mut rng).unwrap();
    assert_eq!(again.sections[1], env.sections[1]);
    assert_ne!(again.sections[0], env.sections[0], "a fresh nonce and section key");
    let o = again.open(|_| vec![secret(&0), secret(&1)]).unwrap();
    assert_eq!(o.commit, c);
    // the section key encrypts one plaintext under the commit's ID only: another commit ID or
    // a byte of the nonce or ciphertext changed opens nothing, the section kept sealed
    let mut other = env.clone();
    other.header.blind = [0xee; 16];
    assert!(other.open(|_| vec![secret(&1)]).unwrap().commit.parts.is_empty());
    let sealed_first = |e: &Envelope| e.open(|_| vec![secret(&0), secret(&1)]).unwrap().sealed == vec![e.sections[0].clone()];
    let mut bent = env.clone();
    bent.sections[0].ciphertext[3] ^= 1;
    assert!(sealed_first(&bent));
    let mut bent = env.clone();
    bent.sections[0].nonce[3] ^= 1;
    assert!(sealed_first(&bent));
    // a section whose list disagrees with its parts is bad input
    let mut lied = env.clone();
    lied.sections[0].ais = vec![0];
    assert!(lied.open(|_| vec![secret(&1)]).is_err());
    // the prefix groups: the two key sets of `mixed` (alternating purge-by), by first aspect
    let groups = prefix_groups(&c.header, env.ais()).unwrap();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups, prefix_groups(&c.header, [0, 1]).unwrap());
    assert_eq!(prefix_groups(&c.header, [1, 0]).unwrap(), groups);
    assert!(prefix_groups(&c.header, []).unwrap().is_empty());
    assert!(prefix_groups(&c.header, [6]).is_err());
}

// spec/wire.md §4: sections sorted by first aspect, no aspect twice, a nonce of its length.
#[test]
fn envelope_rejections() {
    let c = mixed();
    let mut rng = SeededRng::from_u64(0);
    let env = seal_commit(&c, &c.header, |ai| ai % 2, |_, _| Some((Secret32::from_bytes([1; 32]), vec![])), &[], &mut rng).unwrap();
    let mut swapped = env.clone();
    swapped.sections.swap(0, 1);
    assert!(Envelope::decode(&swapped.encode()).is_err());
    let mut twice = env.clone();
    twice.sections[1].ais = vec![0, 1];
    assert!(Envelope::decode(&twice.encode()).is_err());
    // a derivation chain rides in the clear and round-trips; one past MAX_CHAIN_DEPTH, or listing a
    // tid twice (a reader would derive through it again and again), is bad input
    let mut chain = env.clone();
    chain.sections[0].chain = vec![(t(7), [1; 16]), (t(8), [0; 16])];
    assert_eq!(Envelope::decode(&chain.encode()).unwrap(), chain);
    chain.sections[0].chain = (0..=osis_base::format::MAX_CHAIN_DEPTH as u8).map(|i| (t(i), [0; 16])).collect();
    assert!(Envelope::decode(&chain.encode()).is_err());
    chain.sections[0].chain = vec![(t(7), [0; 16]), (t(8), [0; 16]), (t(7), [1; 16])];
    assert!(Envelope::decode(&chain.encode()).is_err());
    // a nonce of another length
    let b = env.encode();
    let n = env.sections[0].nonce;
    let at = b.windows(17).position(|w| w[0] == 0x50 && w[1..] == n).unwrap();
    let short = [&b[..at], &[0x4f], &n[..15], &b[at + 17..]].concat();
    assert!(Envelope::decode(&short).is_err());
    // a section whose secret is not held is left out
    assert!(seal_commit(&c, &c.header, |_| (), |_, _| None::<(Secret32, Vec<crate::blob::Hop>)>, &[], &mut rng).unwrap().sections.is_empty());
    assert_eq!(seal_commit(&c, &c.header, |ai| ai % 2, |r, _| (*r == 0).then(|| (Secret32::from_bytes([1; 32]), vec![])), &[], &mut rng).unwrap().ais(), vec![0, 2, 4]);
    // an extra section on an aspect a sealed part is on is dropped, one clashing with another
    // extra is bad input
    let extra = env.sections[1].clone();
    let one = seal_commit(&c, &c.header, |_| (), |_, _| Some((Secret32::from_bytes([2; 32]), vec![])), std::slice::from_ref(&extra), &mut rng).unwrap();
    assert_eq!(one.sections.len(), 1);
    assert!(seal_commit(&rewrite(&c, |_| true), &c.header, |_| (), |_, _| Some((Secret32::from_bytes([2; 32]), vec![])), &[extra.clone(), extra], &mut rng).is_err());
}

fn big_delta(signer: Tid, at: Ts, len: usize) -> Vec<u8> {
    let mut w = Writer::new(at, SESSION.own_source(signer, CommitId([0; 32])), 1);
    let fragment = create(&mut w, &AnyView, &Value::Bytes(vec![0x5a; len])).unwrap();
    encode_delta(&Delta { nonce: [1; 16], fragment }, &writer_ctx(SESSION, Kind::Content, at, signer, 1, 2), None).unwrap()
}

// spec/sync-judgement.md §1 (no size split), spec/commits.md §1 (commit fits a blob): the whole commit
// must fit one blob: two 3 MiB deltas do, four do not; a delta over MAX_BLOB (a caller's
// mistake: a value left unchunked) is refused.
#[test]
fn commit_fits_one_blob() {
    let at = ts(1_000_000);
    let mut b = CommitBuilder::new(Kind::Content, at, t(1), crate::Path::through(t(2)), SESSION);
    for i in 0..2u8 {
        b.aspects.push(AspectWrite::new(t(3), Ak::new(format!("app:f{i}.0")).unwrap(), 1, 2, big_delta(t(1), at, 3 << 20)));
    }
    let c = build(b, &mut MemoryBlobs::default()).unwrap().commit;
    assert!(blob_bound(&c) < MAX_BLOB);
    let mut b = CommitBuilder::new(Kind::Content, at, t(1), crate::Path::through(t(2)), SESSION);
    for i in 0..4u8 {
        b.aspects.push(AspectWrite::new(t(3), Ak::new(format!("app:f{i}.0")).unwrap(), 1, 2, big_delta(t(1), at, 3 << 20)));
    }
    assert!(matches!(build(b, &mut MemoryBlobs::default()), Err(Error::Build(COMMIT_PAST_BLOB))));
    let mut huge = CommitBuilder::new(Kind::Content, at, t(1), crate::Path::through(t(2)), SESSION);
    huge.aspects.push(AspectWrite::new(t(3), Ak::new("app:f.0").unwrap(), 1, 2, big_delta(t(1), at, MAX_BLOB)));
    assert!(matches!(build(huge, &mut MemoryBlobs::default()), Err(Error::Build(_))));
}

/// A struct of string registers (spec/crdt.md §3.1).
struct Wide(bool);

impl osis_crdt::View for Wide {
    fn encoding(&self) -> Option<osis_crdt::Encoding> {
        Some(if self.0 { osis_crdt::Encoding::Struct } else { osis_crdt::Encoding::Register })
    }
    fn project<'a>(&self, v: &'a Value) -> Option<std::borrow::Cow<'a, Value>> {
        Some(std::borrow::Cow::Borrowed(v))
    }
    fn field(&self, _: u64) -> Option<Wide> {
        self.0.then_some(Wide(false))
    }
    fn field_default(&self, _: u64) -> Option<Value> {
        None
    }
    fn case(&self, _: u64) -> Option<Wide> {
        None
    }
    fn element(&self) -> Option<Wide> {
        None
    }
    fn key(&self) -> Option<Wide> {
        None
    }
}

// spec/commits.md §1 (a delta pages): delta fits a blob, spec/crdt.md §8: a struct of many registers just
// under the chunk threshold pages its field map, so its delta fits a blob; left unpaged it would
// not and is refused. A small blob bound and page parameters stand in for the format's (65
// fields, MAX_BLOB / 64 each).
#[test]
fn wide_struct_delta_fits_spec_commits_1() {
    use osis_crdt::{MemoryPages, PageParams};
    let at = ts(1_000_000);
    let max_blob = 64 << 10;
    let v = Value::Map((0..65).map(|i| (Value::Int(i), Value::Str("w".repeat(max_blob / 64 - 16)))).collect());
    let mut w = Writer::new(at, SESSION.own_source(t(1), CommitId([0; 32])), 1);
    let fragment = create(&mut w, &Wide(true), &v).unwrap();
    let hi = w.range().hi;
    let small = PageParams { target: 4096, cut: osis_base::ChunkParams { min: 1024, max: 4096, mask_bits: 8 }, fanout: 8, ..PageParams::FORMAT };
    let enc = |params: PageParams| {
        let mut pages = MemoryPages::with_params(params);
        encode_delta(&Delta { nonce: [1; 16], fragment: fragment.clone() }, &writer_ctx(SESSION, Kind::Content, at, t(1), 1, hi), Some(&mut pages)).unwrap()
    };
    let attempt = |delta: Vec<u8>| {
        let mut b = CommitBuilder::new(Kind::Content, at, t(1), crate::Path::through(t(2)), SESSION);
        b.max_blob = max_blob;
        b.aspects.push(AspectWrite::new(t(3), Ak::new("app:w.0").unwrap(), 1, hi, delta));
        build(b, &mut MemoryBlobs::default())
    };
    let paged = enc(small);
    assert!(paged.len() <= small.target);
    attempt(paged).unwrap();
    assert!(matches!(attempt(enc(PageParams { target: usize::MAX, ..small })), Err(Error::Build(_))));
}

// spec/commits.md §2: a relay-only commit's deltas never page, so one linking a page is bad
// input whatever pages its reader holds (no one holds a relay-only commit's blobs).
#[test]
fn relay_only_delta_never_pages_spec_commits_2() {
    use osis_crdt::{MemoryPages, PageParams, Snapshot};
    let at = ts(1_000_000);
    let v = Value::Map((0..65).map(|i| (Value::Int(i), Value::Str("w".repeat(1000)))).collect());
    let mut w = Writer::new(at, SESSION.own_source(t(1), CommitId([0; 32])), 1);
    let fragment = create(&mut w, &Wide(true), &v).unwrap();
    let small = PageParams { target: 4096, cut: osis_base::ChunkParams { min: 1024, max: 4096, mask_bits: 8 }, fanout: 8, ..PageParams::FORMAT };
    let cx = writer_ctx(Form::Commit, Kind::ContentSnapshot, at, t(1), 0, 0);
    let commit = |relay: bool, pages: &mut MemoryPages| {
        let s = Snapshot { nonce: [1; 16], fragment: fragment.clone(), frontiers: Default::default(), absorbed: Default::default(), facts: Default::default() };
        let delta = osis_crdt::encode_snapshot(&s, &cx, Some(pages)).unwrap();
        let mut b = CommitBuilder::new(Kind::ContentSnapshot, at, t(1), crate::Path::through(t(2)), Form::Commit);
        let mut a = AspectWrite::new(t(3), Ak::new("app:w.0").unwrap(), 0, 0, delta);
        a.purge_by = crate::retention::EPHEMERAL_PURGE_BY;
        b.aspects.push(a);
        b.ephemeral = Some(if relay { EphClass::Relay } else { EphClass::Plain });
        build(b, &mut MemoryBlobs::default()).unwrap().commit
    };
    let mut pages = MemoryPages::with_params(small);
    let listed = crate::delete_keys(&TestSecrets { admin: true }, &t(3), &crate::retention::EPHEMERAL_PURGE_BY).unwrap();
    pages.del = osis_base::Del::from_keys(listed.iter().map(|k| (k.level, k.key))).unwrap();
    let plain = commit(false, &mut pages);
    assert!(!pages.is_empty(), "paged");
    verify_blob(&plain, &key().verifying_key(), &dedup, Some(&mut pages)).unwrap();
    // spec/crypto.md §7 Page links: pages naming other delete keys than the delta lists
    pages.del = osis_base::Del::NONE;
    let unkeyed = commit(false, &mut pages);
    assert!(matches!(verify_blob(&unkeyed, &key().verifying_key(), &dedup, Some(&mut pages)), Err(Error::Delta(osis_crdt::Error::Page(osis_crdt::PageError::Framing)))));
    pages.del = osis_base::Del::from_keys(listed.iter().map(|k| (k.level, k.key))).unwrap();
    let relay = commit(true, &mut pages);
    let err = verify_blob(&relay, &key().verifying_key(), &dedup, Some(&mut pages)).unwrap_err();
    assert_eq!(osis_base::Classified::class(&err), osis_base::ErrorClass::BadInput, "{err}");
}

// spec/commits.md §5: a purge rewrite keeps header and commit ID, drops bodies, may be
// header-only; its prefix inputs follow the remaining parts.
#[test]
fn purge_rewrite() {
    let c = mixed();
    let r = rewrite(&c, |ai| ai == 5);
    assert_eq!(r.id(), c.id());
    assert_eq!(r.missing(), vec![5]);
    let all = rewrite(&c, |_| true);
    assert!(all.parts.is_empty());
    let back = CommitBlob::decode(&all.encode()).unwrap();
    verify_blob(&back, &key().verifying_key(), &dedup, None).unwrap();
    assert!(prefix_groups(&c.header, r.parts.iter().map(|p| p.ai)).unwrap().len() == 2);
    assert!(prefix_groups(&c.header, []).unwrap().is_empty());
}

// spec/commits.md §1 (commit fits a blob): the
// writer's bound counts a section per thing and a commitment group per key set, not per
// aspect: 2500 things of three writes each build, and seal well within it.
#[test]
fn many_writes_per_thing_fit_one_blob() {
    let mut b = content(7500);
    for (i, a) in b.aspects.iter_mut().enumerate() {
        a.tid = Tid::from_bytes([(i / 3 % 251) as u8, (i / 3 / 251) as u8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8]);
        a.ak = Ak::new(format!("app:f{}.0", i % 3)).unwrap();
    }
    let c = build(b, &mut MemoryBlobs::default()).unwrap().commit;
    assert!(blob_bound(&c) <= MAX_BLOB);
    let things: Vec<Tid> = c.header.aspects.iter().map(|a| a.tid).collect();
    let mut rng = SeededRng::from_u64(0);
    let env = seal_commit(&c, &c.header, |ai| things[ai], |_, _| Some((Secret32::from_bytes([1; 32]), vec![(t(9), [0; 16]); osis_base::format::MAX_CHAIN_DEPTH])), &[], &mut rng).unwrap();
    assert_eq!(env.sections.len(), 2500);
    let groups = prefix_groups(&c.header, env.ais()).unwrap();
    let prefix = osis_base::format::PREFIX_FIXED_LEN + groups.iter().map(|g| 1 + g.len() * osis_base::format::COMMITMENT_LEN).sum::<usize>();
    assert!(osis_crypto::blob_len(prefix, env.encode().len()) <= blob_bound(&c), "the bound bounds");
}

// spec: none (forensic test support): `Section::may_open_with` never rules out a section's own
// key, at part counts past one byte's CBOR head too, and rules out most other keys
#[test]
fn section_key_filter_keeps_the_key() {
    let (commit, secret) = (CommitId([4; 32]), Secret32::from_bytes([1; 32]));
    let mut rng = SeededRng::from_u64(0);
    let mut wrong = 0;
    let keys = std::collections::BTreeMap::from([(0, [5; 32])]);
    for split in [false, true] {
        for n in [0usize, 1, 3, 23, 24, 30] {
            let parts: Vec<Part> = (0..n).map(|ai| Part { ai: ai * 30, delta: osis_base::encode(&Value::Int(ai as i64)) }).collect();
            let s = Section::seal(&commit, &parts, split.then_some(&keys), vec![(t(1), [0; 16])], &secret, &mut rng).unwrap();
            let key = osis_crypto::section_key(&secret, &commit, &s.nonce);
            let zero = |k: &[u8; 32]| osis_crypto::aead::Keystream::new(k, &osis_crypto::aead::ZERO_NONCE);
            assert!(s.may_open_with(&zero(key.expose()), split), "{n} parts");
            wrong += (0..64u8).filter(|i| s.may_open_with(&zero(&[*i; 32]), split)).count();
        }
    }
    assert!(wrong < 64, "{wrong} of {} wrong keys pass", 12 * 64);
}

// spec/wire.md §4-§5: a linked list's links name no delete key; a root naming one, or a link
// inside the list's tree naming other keys than its root, is bad input.
#[test]
fn header_list_link_del_is_empty() {
    let mut b = role();
    b.frontier = Some(big_frontier());
    let mut sink = MemoryBlobs::default();
    let built = build(b, &mut sink).unwrap();
    let d = sec(0xd0, &t(1));
    let link = built.commit.header.links.frontier.expect("linked");
    assert_eq!(link.del, osis_base::Del::NONE);
    let resolved = |h: &Header, sink: &mut MemoryBlobs| {
        let mut back = Header::decode(&h.encode())?;
        back.resolve(sink, &d)?;
        back.validate()
    };
    resolved(&built.commit.header, &mut sink).unwrap();
    // a root naming another key
    let mut h = built.commit.header.clone();
    let mut wrong = link;
    wrong.del = osis_base::Del::from_keys([(1, [9; 32])]).unwrap();
    h.links.frontier = Some(wrong);
    assert!(matches!(resolved(&h, &mut sink), Err(Error::Malformed(_))));
    // a tree whose chunks name other keys than its root
    let bytes = built.commit.header.list_bytes(ListField::Frontier).unwrap();
    let mut n = 0u8;
    let mixed = write_list(&bytes, &built.commit.header.list_secret(&d), &mut sink, &mut || {
        n += 1;
        let keys = if n == 1 { vec![crate::DeleteKey { level: 1, key: [9; 32] }] } else { Vec::new() };
        Prefix { salt: [n; 16], thing: t(1), expiry: None, keys }
    })
    .unwrap();
    assert_eq!(mixed.del, osis_base::Del::NONE, "the root is written last");
    let mut h = built.commit.header.clone();
    h.links.frontier = Some(mixed);
    assert!(matches!(resolved(&h, &mut sink), Err(Error::Malformed(_))));
}
