//! `commit/`: commit headers, commit IDs, signatures and commit blob plaintexts (spec/wire.md §4,
//! spec/commits.md). Generated.

use super::{FixedRng, case, generated_header, s32};
use crate::file::{Record, VecFile};
use crate::hex;
use std::convert::Infallible;
use osis_commit::*;
use osis_base::{ActorId, Ak, CommitId, Tid, Ts, Value, Time};
use osis_crdt::{AnyView, Delta, Frontiers, Snapshot, Source, Writer, create, encode_delta, encode_snapshot};
use osis_crypto::{ActingSecret, DataKey, Secret32, ActingSecrets};
use osis_schema::{PurgeBy};

const SPEC: &str = "spec/wire.md §4";

fn dedup(_: &Tid) -> Option<Secret32> {
    Some(s32(0x30))
}

const AUTHOR: ActorId = ActorId::from_bytes([0x21; 32]);
const THING: Tid = Tid::from_bytes([0x23; 24]);
/// The signature's randomness (spec/crypto.md §1).
const RND: [u8; 32] = [0x33; 32];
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
/// spec/crdt.md §3.3).
fn core_delta(ak: &str, form: Form, kind: Kind, at: Ts, lo: u64, v: Value, nonce: u8) -> Vec<u8> {
    let mut w = Writer::new(at, own(form), lo);
    let fragment = create(&mut w, &osis_schema::core_schema().view(ak).unwrap(), &v).unwrap();
    encode_delta(&Delta { nonce: [nonce; 16], fragment }, &writer_ctx(form, kind, at, AUTHOR, lo, lo + 1), None).unwrap()
}

/// A `roles.0` value granting `role` (an enum case id) to the actor of bytes `m`.
fn grant(m: u8, role: u64) -> Value {
    let grant = Value::Map([(Value::Int(0), Value::Enum(role, None))].into_iter().collect());
    Value::Map([(Value::Bytes(vec![m; 32]), grant)].into_iter().collect())
}

/// The author, by its one key.
fn acting_keys() -> ActingSecrets {
    ActingSecrets::new(AUTHOR, [ActingSecret::from_seed(&s32(0x35))]).unwrap()
}

fn verified(c: &CommitBlob) {
    verify_blob(c, &[ActingSecret::from_seed(&s32(0x35)).key().clone()], &dedup, None).unwrap();
}

fn built(b: CommitBuilder) -> CommitBlob {
    let c = b.build(&acting_keys(), &[], &dedup, &mut MemoryBlobs::default(), &mut FixedRng::new(&[&RND])).unwrap().commit;
    verified(&c);
    c
}

/// `randomness`: every byte its build drew, the signature's last.
fn record(name: &str, spec: &str, c: &CommitBlob, randomness: &[u8]) -> Record {
    let mut r = case(name, spec)
        .with("seed", hex(s32(0x35).expose()))
        .with("dedup", hex(s32(0x30).expose()))
        .with("randomness", hex(randomness));
    for p in &c.parts {
        r = r.with(&format!("delta-{}", p.ai), hex(&p.delta));
    }
    r.with("header", hex(&c.header.encode()))
        .with("commit-id", hex(&c.id().0))
        .with("signature", signatures(c))
        .with("blob", hex(&c.encode()))
}

fn signatures(c: &CommitBlob) -> String {
    c.sigs.signatures.iter().map(|s| hex(s.as_bytes())).collect::<Vec<_>>().join(",")
}

fn content() -> CommitBlob {
    let at = ts(1_700_000_000_000);
    let mut b = CommitBuilder::new(Kind::Content, at, SESSION);
    let mut a = AspectWrite::new(THING, Ak::new("app:title.0").unwrap(), 1, 2, delta(SESSION, Kind::Content, at, 1, Value::Str("hello".into()), 1));
    // a purge-by other than the default, so `by` is a case
    a.purge_by = PurgeBy::AuthorOrAdmin;
    b.aspects.push(a);
    built(b)
}

fn role_commit() -> CommitBlob {
    let at = ts(1_700_000_001_000);
    let mut b = CommitBuilder::new(Kind::Role, at, Form::Commit);
    let mut a = AspectWrite::new(THING, Ak::new("roles.0").unwrap(), 1, 2, core_delta("roles.0", Form::Commit, Kind::Role, at, 1, grant(0x41, 1), 2));
    a.purge_by = retention::ROLE_PURGE_BY;
    b.aspects.push(a);
    built(b)
}

/// A snapshot carrying the author's session's write (spec/crdt.md §8: its frontiers
/// names that session, which occurs in the fragment).
fn snapshot() -> CommitBlob {
    let at = ts(1_700_000_002_000);
    let mut w = Writer::new(ts(1_700_000_000_000), own(SESSION), 1);
    let fragment = create(&mut w, &AnyView, &Value::Str("hello".into())).unwrap();
    let frontiers = Frontiers { sessions: [(osis_crdt::Session { author: AUTHOR, nonce: NONCE }, 1)].into_iter().collect() };
    let s = Snapshot { absorbed: Default::default(), facts: Default::default(), nonce: [4; 16], fragment, frontiers };
    let bytes = encode_snapshot(&s, &writer_ctx(Form::Commit, Kind::Snapshot, at, AUTHOR, 0, 0), None).unwrap();
    let mut b = CommitBuilder::new(Kind::Snapshot, at, Form::Commit);
    let mut a = AspectWrite::new(THING, Ak::new("app:title.0").unwrap(), 0, 0, bytes);
    a.purge_by = retention::SNAPSHOT_PURGE_BY;
    b.aspects.push(a);
    built(b)
}

/// An ephemeral commit (spec/commits.md §2): a commit-form content snapshot with the marker,
/// carrying a write under a session of its author (spec/crdt.md §2.1) and its frontiers.
fn ephemeral(class: osis_commit::EphClass) -> CommitBlob {
    let at = ts(1_700_000_004_000);
    let session = osis_crdt::Session { author: AUTHOR, nonce: [0x27; osis_crdt::SESSION_NONCE_LEN] };
    let mut w = Writer::new(ts(1_700_000_003_500), Source::session(session), 1);
    let fragment = create(&mut w, &AnyView, &Value::Str("typing".into())).unwrap();
    let frontiers = Frontiers { sessions: [(session, 1)].into_iter().collect() };
    let s = Snapshot { absorbed: Default::default(), facts: Default::default(), nonce: [6; 16], fragment, frontiers };
    let bytes = encode_snapshot(&s, &writer_ctx(Form::Commit, Kind::Snapshot, at, AUTHOR, 0, 0), None).unwrap();
    let mut b = CommitBuilder::new(Kind::Snapshot, at, Form::Commit);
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
    let mut b = CommitBuilder::new(Kind::Content, at, SESSION);
    let mut a = AspectWrite::new(THING, Ak::new("app:state.0").unwrap(), 1, 2, bytes);
    a.purge_by = PurgeBy::Writer;
    b.aspects.push(a);
    b.ephemeral = Some(osis_commit::EphClass::Plain);
    built(b)
}

pub fn headers() -> VecFile {
    let mut cases = Vec::new();
    let c = content();
    cases.push(record("minimal content commit", "spec/wire.md §4; spec/commits.md §1", &c, &RND));
    cases.push(record("role commit", "spec/wire.md §4; spec/commits.md §2", &role_commit(), &RND));
    cases.push(record("content snapshot", "spec/wire.md §4; spec/commits.md §2, spec/history.md §5", &snapshot(), &RND));
    let e = ephemeral(osis_commit::EphClass::Plain);
    cases.push(record("ephemeral commit", "spec/wire.md §4; spec/commits.md §2", &e, &RND));
    cases.push(record("relay-only commit", "spec/wire.md §4; spec/commits.md §2", &ephemeral(osis_commit::EphClass::Relay), &RND));
    cases.push(record("session-form ephemeral content commit", "spec/wire.md §4; spec/commits.md §2, §3", &session_commit(), &RND));
    let mut purged = c.clone();
    purged.parts.clear();
    cases.push(case("header-only purge rewrite", "spec/wire.md §4; spec/history.md §8").with("blob", hex(&purged.encode())).with("commit-id", hex(&c.id().0)));

    cases.extend(more_accepted());
    cases.push(made_behind());
    VecFile { header: generated_header("commit", SPEC), cases }
}

/// `b` built under the rng seeded `seed`, with every byte it drew, so the vector can list them:
/// built again from just those bytes, it is the same commit.
fn build_recorded(b: CommitBuilder, by: &ActingSecrets, behind: &[Behind], seed: u8, sink: &mut MemoryBlobs) -> (Built, Vec<u8>) {
    let mut rec = Recording(osis_crypto::SeededRng::from_seed([seed; 32]), Vec::new());
    let first = b.clone().build(by, behind, &dedup, &mut MemoryBlobs::default(), &mut rec).unwrap();
    let again = b.build(by, behind, &dedup, sink, &mut FixedRng::new(&[&rec.1])).unwrap();
    assert_eq!(first.commit, again.commit);
    (again, rec.1)
}

/// Records every byte drawn from a seeded rng.
struct Recording(osis_crypto::SeededRng, Vec<u8>);

impl osis_crypto::TryRng for Recording {
    type Error = Infallible;
    fn try_next_u32(&mut self) -> Result<u32, Infallible> {
        unimplemented!("vectors draw bytes only")
    }
    fn try_next_u64(&mut self) -> Result<u64, Infallible> {
        unimplemented!("vectors draw bytes only")
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Infallible> {
        self.0.try_fill_bytes(dest)?;
        self.1.extend_from_slice(dest);
        Ok(())
    }
}

impl osis_crypto::TryCryptoRng for Recording {}

/// The `purge.0` delta that carries a request on the thing.
fn purge_delta(at: Ts) -> AspectWrite {
    let d = core_delta("purge.0", SESSION, Kind::Content, at, 1, osis_schema::Codec::to_value(&at.wall_ms()), 11);
    AspectWrite { purge_by: PurgeBy::Admin, ..AspectWrite::new(THING, Ak::new("purge.0").unwrap(), 1, 2, d) }
}

fn more_accepted() -> Vec<Record> {
    let mut out = Vec::new();
    // commit form, expiring, undoes
    let at = ts(1_700_000_004_000);
    let mut b = CommitBuilder::new(Kind::Content, at, Form::Commit);
    let mut a = AspectWrite::new(THING, Ak::new("app:title.0").unwrap(), 1, 2, delta(Form::Commit, Kind::Content, at, 1, Value::Str("typed".into()), 6));
    a.expires = Some(at.wall_ms().0 + 86_400_000);
    a.purge_by = PurgeBy::Writer;
    b.aspects.push(a);
    // a second delta, which never ends
    b.aspects.push(AspectWrite::new(THING, Ak::new("app:body.0").unwrap(), 2, 3, delta(Form::Commit, Kind::Content, at, 2, Value::Str("kept".into()), 6)));
    b.undoes = Some(CommitId([0x2c; 32]));
    let c = built(b);
    out.push(record("commit form, one delta of two expiring, undoes", "spec/wire.md §4; spec/commits.md §3, spec/history.md §9, §14", &c, &RND));
    // purge request, with a creation
    let at = ts(1_700_000_005_000);
    let mut b = CommitBuilder::new(Kind::Content, at, SESSION);
    let cr = AspectWrite::new(THING, Ak::new("created.0").unwrap(), 1, 2, core_delta("created.0", SESSION, Kind::Content, at, 1, osis_base::CreationRecord::new(AUTHOR, [0x2e; 32]).to_value(), 7));
    b.aspects.push(cr);
    b.aspects.push(AspectWrite::new(THING, Ak::new("app:body.0").unwrap(), 1, 2, delta(SESSION, Kind::Content, at, 1, Value::Str("".into()), 8)));
    b.aspects.push(purge_delta(at));
    b.purge = vec![
        PurgeItem::Aspect { tid: THING, ak: Ak::new("app:body.0").unwrap() },
        PurgeItem::Commit { tid: THING, ak: Ak::new("app:title.0").unwrap(), ts: osis_base::Ts::from_u64(0x1234_0000).unwrap(), src: osis_crdt::Source::commit(CommitId([0x2d; 32])) },
    ];
    out.push(record("purge request beside a creation", "spec/wire.md §4; spec/history.md §8", &built(b), &RND));
    // a fire replacing an earlier one, expiring, with a purge request naming it
    let at = ts(1_700_000_005_500);
    let mut b = CommitBuilder::new(Kind::Content, at, SESSION);
    let mut a = AspectWrite::new(THING, Ak::new("app:msg~0").unwrap(), 1, 2, delta(SESSION, Kind::Content, at, 1, Value::Str("edited".into()), 9));
    a.purge_by = PurgeBy::AuthorOrAdmin;
    a.replaces = Some(CommitId([0x2f; 32]));
    a.expires = Some(at.wall_ms().0 + 86_400_000);
    b.aspects.push(a);
    b.aspects.push(purge_delta(at));
    b.purge = vec![PurgeItem::Commit { tid: THING, ak: Ak::new("app:msg~0").unwrap(), ts: osis_base::Ts::from_u64(0x1234_0000).unwrap(), src: osis_crdt::Source::commit(CommitId([0x2f; 32])) }];
    out.push(record("signal fire replacing another, expiring, purging it", "spec/wire.md §4; spec/history.md §7, §8", &built(b), &RND));
    // a role commit with a basis and a list
    let at = ts(1_700_000_006_000);
    let mut b = CommitBuilder::new(Kind::Role, at, Form::Commit);
    let mut a = AspectWrite::new(THING, Ak::new("roles.0").unwrap(), 1, 2, core_delta("roles.0", Form::Commit, Kind::Role, at, 1, grant(0x41, 0), 9));
    a.purge_by = retention::ROLE_PURGE_BY;
    b.aspects.push(a);
    b.role = Some(RoleHead { basis: vec![CommitId([0x53; 32]), CommitId([0x54; 32])], against: vec![CommitId([0x56; 32])], beside: vec![CommitId([0x55; 32])], ..RoleHead::default() });
    b.list = Some(std::sync::Arc::from([CommitId([0x51; 32]), CommitId([0x52; 32])]));
    out.push(record("role lowering with its basis and list", "spec/wire.md §4; spec/commits.md §2; spec/validity.md §1.7", &built(b), &RND));
    // a linked aspect list (above CHUNK_THRESHOLD)
    let at = ts(1_700_000_007_000);
    let mut b = CommitBuilder::new(Kind::Content, at, SESSION);
    let long = "x".repeat(990);
    for i in 0..140u32 {
        let mut a = AspectWrite::new(THING, Ak::new(format!("app:{long}{i:03}.0")).unwrap(), 1, 2, delta(SESSION, Kind::Content, at, 1, Value::Int(i64::from(i)), 10));
        a.purge_by = PurgeBy::AuthorOrAdmin;
        b.aspects.push(a);
    }
    let mut sink = MemoryBlobs::default();
    let (bl, randomness) = build_recorded(b, &acting_keys(), &[], 0x36, &mut sink);
    let c = bl.commit;
    assert!(c.header.links.aspects.is_some());
    let mut back = CommitBlob::decode(&c.encode()).unwrap();
    back.header.resolve(&mut sink).unwrap();
    assert_eq!(back, c);
    let mut r = case("linked aspect list", "spec/wire.md §4, §5, §6")
        .with("seed", hex(s32(0x35).expose()))
        .with("dedup", hex(s32(0x30).expose()))
        .with("randomness", hex(&randomness))
        .with("aspect-list-blake3", hex(&osis_base::hash::hash(&c.header.list_bytes(ListField::Aspects).unwrap())));
    for (i, id) in bl.list_blobs.iter().enumerate() {
        let (p, plain) = &sink.blobs[id];
        r = r.with(&format!("list-blob-{i}"), format!("{} {} {}", hex(&id.0), hex(&p.salt), hex(plain)));
    }
    out.push(r.with("header", hex(&c.header.encode())).with("commit-id", hex(&c.id().0)).with("signature", signatures(&c)).with("blob", hex(&c.encode())));
    out
}

/// A commit by an actor of two rival keys, writing two things, made by an actor on the thing behind it, and by another on the thing behind
/// that one (spec/wire.md §4 Inner author).
fn made_behind() -> Record {
    let at = ts(1_700_000_005_000);
    let mut b = CommitBuilder::new(Kind::Content, at, SESSION);
    for (i, t) in [THING, Tid::from_bytes([0x24; 24])].into_iter().enumerate() {
        b.aspects.push(AspectWrite::new(t, Ak::new("app:title.0").unwrap(), 1, 2, delta(SESSION, Kind::Content, at, 1, Value::Str(format!("t{i}")), 12 + i as u8)));
    }
    let secret = |n: u8| ActingSecret::from_seed(&s32(n));
    let by = ActingSecrets::new(AUTHOR, [secret(0x35), secret(0x37)]).unwrap();
    let inner_authors = [(DataKey::new(s32(0x3a)), ActorId::from_bytes([0x25; 32]), 0x3b), (DataKey::new(s32(0x3c)), ActorId::from_bytes([0x26; 32]), 0x3d)];
    let acting = inner_authors.clone().map(|(_, t, seed)| ActingSecrets::new(t, [secret(seed)]).unwrap());
    let behind: Vec<Behind> = inner_authors.iter().zip(&acting).map(|((key, ..), by)| Behind { key, by }).collect();
    let (bl, randomness) = build_recorded(b, &by, &behind, 0x38, &mut MemoryBlobs::default());
    let c = bl.commit;
    let digest = c.header.inner_digest().unwrap();
    let mut r = record("made behind its author, whose keys are rivals", "spec/wire.md §1, §4 Inner author", &c, &randomness).with("rival-seed", hex(s32(0x37).expose())).with("inner-digest", hex(&digest));
    let mut sealed = c.sigs.inner_author.clone().map(|m| m.to_vec());
    for (i, (key, actor, seed)) in inner_authors.iter().enumerate() {
        let m = InnerAuthor::open(&digest, &sealed.unwrap(), key).unwrap().unwrap();
        m.verify(&digest, &[secret(*seed).key().clone()]).unwrap();
        assert_eq!(m.by.actor, *actor);
        r = r.with(&format!("inner-{i}-data-key"), hex(key.secret().expose())).with(&format!("inner-{i}-actor"), hex(actor.as_bytes())).with(&format!("inner-{i}-seed"), hex(s32(*seed).expose()));
        sealed = m.inner;
    }
    assert_eq!(sealed, None);
    r
}

/// Successions of one actor (spec/wire.md §4 Successions): an admin one that tells those behind the actor and puts out one of two sets, a write one, a closing one, one that hands over.
pub fn successions() -> VecFile {
    use osis_base::{Gives, ActingKeySet, SuccessionId};
    const SPEC: &str = "spec/wire.md §4 Successions";
    let secret = |n: u8| ActingSecret::from_seed(&s32(n));
    let key = |n: u8| secret(n).key().clone();
    let by = ActingSecrets::new(AUTHOR, [secret(0x35)]).unwrap();
    let (read, inner) = (DataKey::new(s32(0x3a)), ActingSecrets::new(ActorId::from_bytes([0x25; 32]), [secret(0x3b)]).unwrap());
    let told = osis_schema::core_types::SuccessionTold { commits: vec![vec![0x3e; 9]], ..Default::default() };
    let tell = Tell { key: &read, by: &inner, behind: &[], told: &told };
    let admin = Gives::Admin(ActingKeySet { admin: key(0x40), write: Some(key(0x41)), read: Some(key(0x42)) });
    let mut cases = Vec::new();
        let other = SuccessionId([0x44; 32]);
    for (name, puts_out, gives, tell) in [("admin", Some(other), admin, Some(tell)), ("write", None, Gives::Write { write: key(0x41), read: None }, None), ("closing", None, Gives::Nothing, None), ("handing-over", None, Gives::To(other), None)] {
        let mut rng = osis_crypto::SeededRng::from_seed([0x43; 32]);
        let (s, sealed) = SignedSuccession::make(&by, std::iter::once(SuccessionId::first(&AUTHOR)).chain(puts_out), puts_out, gives, ts(1_700_000_006_000), tell, &mut rng).unwrap();
        let record = osis_commit::Record::Succession(std::sync::Arc::new(s.clone()));
        let blob = record.encode();
        assert_eq!(osis_commit::Record::decode(&blob), Ok(record));
        s.verify(&[key(0x35)]).unwrap();
        let r = case(name, SPEC).with("seed", hex(s32(0x35).expose())).with("body", hex(&s.body.encode())).with("succession-id", hex(&s.body.id().0)).with("blob", hex(&blob));
        cases.push(match sealed {
            Some(b) => {
                let t = s.open_told(&b, &read).unwrap().unwrap();
                t.inner_author.verify(&t.digest, &[key(0x3b)]).unwrap();
                r.with("told", hex(&osis_commit::Record::Told(s.id(), b).encode())).with("told-data-key", hex(read.secret().expose())).with("inner-digest", hex(&t.digest)).with("inner-seed", hex(s32(0x3b).expose()))
            }
            None => r,
        });
    }
    VecFile { header: generated_header("commit", SPEC), cases }
}
