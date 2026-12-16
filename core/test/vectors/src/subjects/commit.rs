//! `commit/`: commit headers, commit IDs, signatures and commit blob plaintexts (spec/wire.md §4,
//! spec/commits.md). Generated.

use super::{FixedRng, case, generated_header, s32};
use crate::file::{Record, VecFile};
use crate::hex;
use osis_commit::*;
use osis_base::{Ak, CommitId, Tid, Ts, Value, Time};
use osis_crdt::{AnyView, Delta, Frontiers, Snapshot, Source, Writer, create, encode_delta, encode_snapshot};
use osis_crypto::{Secret32, SigningSecret};
use osis_schema::{PurgeBy};

const SPEC: &str = "spec/wire.md §4";

struct VSecrets;

impl Secrets for VSecrets {
    fn dedup(&self, _: &Tid) -> Option<Secret32> {
        Some(s32(0x30))
    }
    // derived through one mint admin from its random epoch at n 2
    fn write_epoch(&self, _: &Tid) -> Option<osis_commit::WriteEpoch> {
        Some(osis_commit::WriteEpoch { epoch: osis_crypto::Epoch::new(2, [0x31; 32]).unwrap(), chain: vec![Tid::from_bytes([0x5a; 15])] })
    }
    // the thing's own sync epoch at n 1
    fn role_epoch(&self, _: &Tid) -> Option<osis_commit::WriteEpoch> {
        Some(osis_commit::WriteEpoch { epoch: osis_crypto::Epoch::new(1, [0x32; 32]).unwrap(), chain: Vec::new() })
    }
}

const AUTHOR: Tid = Tid::from_bytes([0x21; 15]);
/// The thing the content commits' paths list (spec/wire.md §4 field 2).
const LISTED: Tid = Tid::from_bytes([0x22; 15]);
const THING: Tid = Tid::from_bytes([0x23; 15]);
const BLIND: [u8; 16] = [0x34; 16];
/// The author's session nonce (spec/crdt.md §2.1).
const NONCE: [u8; osis_crdt::SESSION_NONCE_LEN] = [0x28; osis_crdt::SESSION_NONCE_LEN];
const SESSION: Form = Form::Session(NONCE);

fn ts(wall: u64) -> Ts {
    Ts::make(Time(wall), 0).unwrap()
}

/// The own source of a commit of `form` by the author (commit form: the placeholder).
fn own(form: Form) -> Source {
    form.own_source(AUTHOR, CommitId([0; 32]))
}

/// A writer's delta of one register write under the own source of `form`.
fn delta(form: Form, kind: Kind, at: Ts, lo: u64, v: Value, nonce: u8) -> Vec<u8> {
    let mut w = Writer::new(at, own(form), lo);
    let fragment = create(&mut w, &AnyView, &v).unwrap();
    encode_delta(&Delta { nonce: [nonce; 16], fragment }, &writer_ctx(form, kind, at, AUTHOR, lo, lo + 1), None).unwrap()
}

/// `delta` of core aspect `ak`, written through its core type (a core-aspect delta must fit it,
/// spec/crdt.md §3.3 rule 7).
fn core_delta(ak: &str, form: Form, kind: Kind, at: Ts, lo: u64, v: Value, nonce: u8) -> Vec<u8> {
    let mut w = Writer::new(at, own(form), lo);
    let fragment = create(&mut w, &osis_schema::core_schema().view(ak).unwrap(), &v).unwrap();
    encode_delta(&Delta { nonce: [nonce; 16], fragment }, &writer_ctx(form, kind, at, AUTHOR, lo, lo + 1), None).unwrap()
}

/// A `roles.0` value granting `role` (an enum case id) to the tid of bytes `m`.
fn grant(m: u8, role: u64) -> Value {
    let grant = Value::Map([(Value::Int(0), Value::Enum(role, None))].into_iter().collect());
    Value::Map([(Value::Weak(Tid::from_bytes([m; 15])), grant)].into_iter().collect())
}

fn built(b: CommitBuilder) -> CommitBlob {
    let key = SigningSecret::from_seed(&s32(0x35));
    let c = b.build(&key, &VSecrets, &mut MemoryBlobs::default(), &mut FixedRng::new(&[&BLIND])).unwrap().commit;
    let dedup = |_: &Tid| Some(s32(0x30));
    verify_blob(&c, &key.verifying_key(), &dedup, None).unwrap();
    c
}

fn record(name: &str, spec: &str, c: &CommitBlob) -> Record {
    let mut r = case(name, spec)
        .with("signing-seed", hex(s32(0x35).expose()))
        .with("dedup", hex(s32(0x30).expose()))
        .with("blind", hex(&BLIND));
    for p in &c.parts {
        r = r.with(&format!("delta-{}", p.ai), hex(&p.delta));
    }
    r.with("header", hex(&c.header.encode()))
        .with("commit-id", hex(&c.id().0))
        .with("signature", hex(&c.sigs.signature.0))
        .with("blob", hex(&c.encode()))
}

fn content() -> CommitBlob {
    let at = ts(1_700_000_000_000);
    let mut b = CommitBuilder::new(Kind::Content, at, AUTHOR, osis_commit::Path::through(LISTED), SESSION);
    let mut a = AspectWrite::new(THING, Ak::new("app:title.0").unwrap(), 1, 2, delta(SESSION, Kind::Content, at, 1, Value::Str("hello".into()), 1));
    // a purge-by other than the default, so `by` is a case
    a.purge_by = PurgeBy::AuthorOrAdmin;
    b.aspects.push(a);
    built(b)
}

fn role_commit() -> CommitBlob {
    let at = ts(1_700_000_001_000);
    let mut b = CommitBuilder::new(Kind::Role, at, AUTHOR, osis_commit::Path::default(), Form::Commit);
    let mut a = AspectWrite::new(THING, Ak::new("roles.0").unwrap(), 1, 2, core_delta("roles.0", Form::Commit, Kind::Role, at, 1, grant(0x41, 1), 2));
    a.purge_by = retention::ROLE_PURGE_BY;
    b.aspects.push(a);
    built(b)
}

/// A compaction snapshot carrying the author's session's write (spec/crdt.md §8: its frontier
/// names that session, which occurs in the fragment).
fn snapshot() -> CommitBlob {
    let at = ts(1_700_000_002_000);
    let mut w = Writer::new(ts(1_700_000_000_000), own(SESSION), 1);
    let fragment = create(&mut w, &AnyView, &Value::Str("hello".into())).unwrap();
    let frontiers = Frontiers { sessions: [(osis_crdt::Session { node: AUTHOR, nonce: NONCE }, 1)].into_iter().collect() };
    let s = Snapshot { absorbed: Default::default(), facts: Default::default(), nonce: [4; 16], fragment, frontiers };
    let bytes = encode_snapshot(&s, &writer_ctx(Form::Commit, Kind::ContentSnapshot, at, AUTHOR, 0, 0), None).unwrap();
    let mut b = CommitBuilder::new(Kind::ContentSnapshot, at, AUTHOR, osis_commit::Path::through(LISTED), Form::Commit);
    let mut a = AspectWrite::new(THING, Ak::new("app:title.0").unwrap(), 0, 0, bytes);
    a.purge_by = retention::snapshot_purge_by("app:title.0");
    b.aspects.push(a);
    built(b)
}

/// An ephemeral commit (spec/commits.md §2): a commit-form content snapshot with the marker,
/// carrying a write under a session of its author (spec/crdt.md §2.1) and that session's frontier.
fn ephemeral(class: osis_commit::EphClass) -> CommitBlob {
    let at = ts(1_700_000_004_000);
    let session = osis_crdt::Session { node: AUTHOR, nonce: [0x27; osis_crdt::SESSION_NONCE_LEN] };
    let mut w = Writer::new(ts(1_700_000_003_500), Source::session(session), 1);
    let fragment = create(&mut w, &AnyView, &Value::Str("typing".into())).unwrap();
    let frontiers = Frontiers { sessions: [(session, 1)].into_iter().collect() };
    let s = Snapshot { absorbed: Default::default(), facts: Default::default(), nonce: [6; 16], fragment, frontiers };
    let bytes = encode_snapshot(&s, &writer_ctx(Form::Commit, Kind::ContentSnapshot, at, AUTHOR, 0, 0), None).unwrap();
    let mut b = CommitBuilder::new(Kind::ContentSnapshot, at, AUTHOR, osis_commit::Path::through(LISTED), Form::Commit);
    let mut a = AspectWrite::new(THING, Ak::new("app:state.0").unwrap(), 0, 0, bytes);
    a.purge_by = PurgeBy::Writer;
    b.aspects.push(a);
    b.ephemeral = Some(class);
    built(b)
}

/// A session-form ephemeral content commit (spec/commits.md §2, §3): its own write under
/// `(Session(author, nonce), 1)`, the nonce in the header's form.
fn session_commit() -> CommitBlob {
    let at = ts(1_700_000_004_500);
    let bytes = delta(SESSION, Kind::Content, at, 1, Value::Str("typing".into()), 11);
    let mut b = CommitBuilder::new(Kind::Content, at, AUTHOR, osis_commit::Path::through(LISTED), SESSION);
    let mut a = AspectWrite::new(THING, Ak::new("app:state.0").unwrap(), 1, 2, bytes);
    a.purge_by = PurgeBy::Writer;
    b.aspects.push(a);
    b.ephemeral = Some(osis_commit::EphClass::Plain);
    built(b)
}

pub fn headers() -> VecFile {
    let mut cases = Vec::new();
    let c = content();
    cases.push(record("minimal content commit", "spec/wire.md §4; spec/commits.md §1", &c));
    cases.push(record("role commit", "spec/wire.md §4; spec/commits.md §2", &role_commit()));
    cases.push(record("content compaction snapshot", "spec/wire.md §4; spec/commits.md §2, spec/history.md §5", &snapshot()));
    let e = ephemeral(osis_commit::EphClass::Plain);
    cases.push(record("ephemeral commit", "spec/wire.md §4; spec/commits.md §2", &e));
    cases.push(record("relay-only commit", "spec/wire.md §4; spec/commits.md §2", &ephemeral(osis_commit::EphClass::Relay)));
    cases.push(record("session-form ephemeral content commit", "spec/wire.md §4; spec/commits.md §2, §3", &session_commit()));
    let mut purged = c.clone();
    purged.parts.clear();
    cases.push(case("header-only purge rewrite", "spec/wire.md §4; spec/history.md §8").with("blob", hex(&purged.encode())).with("commit-id", hex(&c.id().0)));

    cases.extend(more_accepted());
    cases.extend(several_things());
    VecFile { header: generated_header("commit", SPEC), cases }
}

/// `b` built under the rng seeded `seed`, with every byte it drew, so the vector can list them:
/// built again from just those bytes, it is the same commit.
fn build_recorded(b: CommitBuilder, key: &SigningSecret, seed: u8, sink: &mut MemoryBlobs) -> (Built, Vec<u8>) {
    let mut rec = Recording(osis_crypto::SeededRng::from_seed([seed; 32]), Vec::new());
    let first = b.clone().build(key, &VSecrets, &mut MemoryBlobs::default(), &mut rec).unwrap();
    let again = b.build(key, &VSecrets, sink, &mut FixedRng::new(&[&rec.1])).unwrap();
    assert_eq!(first.commit, again.commit);
    (again, rec.1)
}

/// Records every byte drawn from a seeded rng.
struct Recording(osis_crypto::SeededRng, Vec<u8>);

impl osis_crypto::RngCore for Recording {
    fn next_u32(&mut self) -> u32 {
        unimplemented!("vectors draw bytes only")
    }
    fn next_u64(&mut self) -> u64 {
        unimplemented!("vectors draw bytes only")
    }
    fn fill_bytes(&mut self, dest: &mut [u8]) {
        self.0.fill_bytes(dest);
        self.1.extend_from_slice(dest);
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), osis_crypto::RngError> {
        self.fill_bytes(dest);
        Ok(())
    }
}

impl osis_crypto::CryptoRng for Recording {}

/// The `purge.0` delta that carries a request on the thing.
fn purge_delta(at: Ts) -> AspectWrite {
    let d = core_delta("purge.0", SESSION, Kind::Content, at, 1, osis_schema::Codec::to_value(&at.wall_ms()), 11);
    AspectWrite { purge_by: PurgeBy::AuthorOrAdmin, ..AspectWrite::new(THING, Ak::new("purge.0").unwrap(), 1, 2, d) }
}

fn more_accepted() -> Vec<Record> {
    let mut out = Vec::new();
    // commit form, expiring, undoes
    let at = ts(1_700_000_004_000);
    let mut b = CommitBuilder::new(Kind::Content, at, AUTHOR, osis_commit::Path::through(LISTED), Form::Commit);
    let mut a = AspectWrite::new(THING, Ak::new("app:title.0").unwrap(), 1, 2, delta(Form::Commit, Kind::Content, at, 1, Value::Str("typed".into()), 6));
    a.expires = Some(at.wall_ms().0 + 86_400_000);
    a.purge_by = PurgeBy::Writer;
    b.aspects.push(a);
    // a second delta, which never ends
    b.aspects.push(AspectWrite::new(THING, Ak::new("app:body.0").unwrap(), 2, 3, delta(Form::Commit, Kind::Content, at, 2, Value::Str("kept".into()), 6)));
    b.undoes = Some(CommitId([0x2c; 32]));
    let c = built(b);
    out.push(record("commit form, one delta of two expiring, undoes", "spec/wire.md §4; spec/commits.md §3, spec/history.md §9, §14", &c));
    // purge request, with a creation
    let at = ts(1_700_000_005_000);
    let mut b = CommitBuilder::new(Kind::Content, at, AUTHOR, osis_commit::Path::through(LISTED), SESSION);
    let cr = AspectWrite::new(THING, Ak::new("created.0").unwrap(), 1, 2, core_delta("created.0", SESSION, Kind::Content, at, 1, osis_base::CreationRecord::with_admin(LISTED, [0x2e; 32]).to_value(), 7));
    b.aspects.push(cr);
    b.aspects.push(AspectWrite::new(THING, Ak::new("app:body.0").unwrap(), 1, 2, delta(SESSION, Kind::Content, at, 1, Value::Str("".into()), 8)));
    b.aspects.push(purge_delta(at));
    b.purge = vec![
        PurgeItem::Aspect { tid: THING, ak: Ak::new("app:body.0").unwrap() },
        PurgeItem::Commit { tid: THING, ak: Ak::new("app:title.0").unwrap(), ts: osis_base::Ts::from_u64(0x1234_0000).unwrap(), src: osis_crdt::Source::commit(CommitId([0x2d; 32])) },
    ];
    out.push(record("purge request beside a creation", "spec/wire.md §4; spec/history.md §8", &built(b)));
    // a fire replacing an earlier one, expiring, with a purge request naming it
    let at = ts(1_700_000_005_500);
    let mut b = CommitBuilder::new(Kind::Content, at, AUTHOR, osis_commit::Path::through(LISTED), SESSION);
    let mut a = AspectWrite::new(THING, Ak::new("app:msg~0").unwrap(), 1, 2, delta(SESSION, Kind::Content, at, 1, Value::Str("edited".into()), 9));
    a.purge_by = PurgeBy::AuthorOrAdmin;
    a.replaces = Some(CommitId([0x2f; 32]));
    a.expires = Some(at.wall_ms().0 + 86_400_000);
    b.aspects.push(a);
    b.aspects.push(purge_delta(at));
    b.purge = vec![PurgeItem::Commit { tid: THING, ak: Ak::new("app:msg~0").unwrap(), ts: osis_base::Ts::from_u64(0x1234_0000).unwrap(), src: osis_crdt::Source::commit(CommitId([0x2f; 32])) }];
    out.push(record("signal fire replacing another, expiring, purging it", "spec/wire.md §4; spec/history.md §7, §8", &built(b)));
    // role commit with a frontier
    let at = ts(1_700_000_006_000);
    let mut b = CommitBuilder::new(Kind::Role, at, AUTHOR, osis_commit::Path::default(), Form::Commit);
    let mut a = AspectWrite::new(THING, Ak::new("roles.0").unwrap(), 1, 2, core_delta("roles.0", Form::Commit, Kind::Role, at, 1, grant(0x41, 0), 9));
    a.purge_by = retention::ROLE_PURGE_BY;
    b.aspects.push(a);
    b.frontier = Some(std::sync::Arc::from([CommitId([0x51; 32]), CommitId([0x52; 32])]));
    out.push(record("role lowering with a frontier", "spec/wire.md §4; spec/validity.md §1.7", &built(b)));
    // a linked aspect list (above CHUNK_THRESHOLD)
    let at = ts(1_700_000_007_000);
    let mut b = CommitBuilder::new(Kind::Content, at, AUTHOR, osis_commit::Path::through(LISTED), SESSION);
    let long = "x".repeat(990);
    for i in 0..140u32 {
        let mut a = AspectWrite::new(THING, Ak::new(format!("app:{long}{i:03}.0")).unwrap(), 1, 2, delta(SESSION, Kind::Content, at, 1, Value::Int(i64::from(i)), 10));
        // the commit lists a level-2 key, which its list blobs commit to alone
        a.purge_by = PurgeBy::AuthorOrAdmin;
        b.aspects.push(a);
    }
    let key = SigningSecret::from_seed(&s32(0x35));
    let mut sink = MemoryBlobs::default();
    let (bl, randomness) = build_recorded(b, &key, 0x36, &mut sink);
    let c = bl.commit;
    assert!(c.header.links.aspects.is_some());
    let mut back = CommitBlob::decode(&c.encode()).unwrap();
    back.header.resolve(&mut sink, &s32(0x30)).unwrap();
    assert_eq!(back, c);
    let mut r = case("linked aspect list", "spec/wire.md §4, §5, §6")
        .with("signing-seed", hex(s32(0x35).expose()))
        .with("dedup", hex(s32(0x30).expose()))
        .with("randomness", hex(&randomness))
        .with("aspect-list-blake3", hex(&osis_base::hash::hash(&c.header.list_bytes(ListField::Aspects).unwrap())));
    for (i, id) in bl.list_blobs.iter().enumerate() {
        let (p, plain) = &sink.blobs[id];
        r = r.with(&format!("list-blob-{i}"), format!("{} {} {}", hex(&id.0), hex(&p.salt), hex(plain)));
    }
    out.push(r.with("header", hex(&c.header.encode())).with("commit-id", hex(&c.id().0)).with("signature", hex(&c.sigs.signature.0)).with("blob", hex(&c.encode())));
    out
}

/// A content commit writing two things along one listed thing: one `path` for both, in the clear
/// (spec/wire.md §4 field 2); and with the second thing's path differing (`[A, LISTED]`, purge
/// author LISTED): the split form, each entry sealed under its thing's path key from the read roles
/// secret given (`roles-i`), the second marking its hop into the thing direct (`marks`), the opened
/// form carrying each key; and one path in the clear marking the hop past LISTED direct. The
/// randomness is the header blind.
fn several_things() -> Vec<Record> {
    let at = ts(1_700_000_005_000);
    let other = Tid::from_bytes([0x24; 15]);
    let mut b = CommitBuilder::new(Kind::Content, at, AUTHOR, osis_commit::Path::through(LISTED), SESSION);
    for (i, t) in [THING, other].into_iter().enumerate() {
        b.aspects.push(AspectWrite::new(t, Ak::new("app:title.0").unwrap(), 1, 2, delta(SESSION, Kind::Content, at, 1, Value::Str(format!("t{i}")), 12 + i as u8)));
    }
    let key = SigningSecret::from_seed(&s32(0x35));
    let dedup = |_: &Tid| Some(s32(0x30));
    let roles = [(THING, s32(0x3a), vec![LISTED], 0), (other, s32(0x3b), vec![Tid::from_bytes([0x26; 15]), LISTED], 0b100)];
    let mut out = Vec::new();
    for split in [false, true] {
        let mut b = b.clone();
        if split {
            b.split = Some(osis_commit::SplitWrite { author: Some(LISTED), things: roles.iter().map(|(t, s, p, m)| (*t, ((p.clone(), *m), s.clone()))).collect() });
        }
        let (bl, randomness) = build_recorded(b, &key, 0x38, &mut MemoryBlobs::default());
        let c = bl.commit;
        verify_blob(&c, &key.verifying_key(), &dedup, None).unwrap();
        if !split {
            assert_eq!(c.header.path, osis_commit::Paths::One(osis_commit::Path::through(LISTED)));
            out.push(record("several things: one path", "spec/wire.md §4 field 2", &c).with("randomness", hex(&randomness)));
            continue;
        }
        assert!(c.header.is_split());
        let mut r = record("several things: split paths", "spec/wire.md §4 field 2, spec/crypto.md §4 Path entry", &c).with("randomness", hex(&randomness));
        for (i, (t, s, ..)) in roles.iter().enumerate() {
            assert_eq!(c.keys.get(&i), Some(&osis_commit::path_key(s, &c.header.blind, t)));
            r = r.with(&format!("roles-{i}"), hex(s.expose())).with(&format!("path-key-{i}"), hex(&c.keys[&i]));
        }
        out.push(r);
    }
    let mut b = b;
    b.path = osis_commit::Path { purge: 1, things: vec![LISTED], direct: 0b10 };
    let (bl, randomness) = build_recorded(b, &key, 0x39, &mut MemoryBlobs::default());
    verify_blob(&bl.commit, &key.verifying_key(), &dedup, None).unwrap();
    out.push(record("several things: one path marking a hop direct", "spec/wire.md §4 field 2, marks", &bl.commit).with("randomness", hex(&randomness)));
    out
}
