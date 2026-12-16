//! A fixed unit and writer from fixed seeds, one message of every kind built on them (spec/wire.md
//! §8, §11.2), shared by tests, conformance vectors and fuzz seeds. Fixed inputs only, so
//! construction cannot fail on data.
#![allow(clippy::expect_used)]

use crate::api::{Outcome, Payload};
use crate::msg::*;
use crate::{Proof, Prover};
use osis_base::{BlobId, CreationRecord, KeyId, Tid, Value};
use osis_blob::{Along, Prefix};
use osis_commit::Path;
use osis_crypto::{KemSecret, KeyActor, KeyProof, SeededRng, Secret32};

/// The listener's transport key and the Hello challenge the examples' proofs are over.
pub const TRANSPORT_KEY: [u8; 32] = [0x5e; 32];
pub const CHALLENGE: [u8; 32] = [0x40; 32];

fn s32(b: u8) -> Secret32 {
    Secret32::from_bytes([b; 32])
}

/// One thing's unit and a writer of it.
pub struct Fixture {
    pub tid: Tid,
    /// Its thing unit's name.
    pub unit: osis_blob::UnitName,
    pub writer: KeyActor,
    /// How it signs: as its node thing, through an account.
    pub by: std::sync::Arc<Along>,
}

impl Fixture {
    /// The thing's tid all bytes `b`, its writer's seed bytes `b + 1`, signing as the thing of bytes
    /// `b + 2` through that of `b + 3`.
    pub fn new(b: u8) -> Fixture {
        let t = |b: u8| Tid::from_bytes([b; osis_base::format::TID_LEN]);
        Fixture {
            tid: t(b),
            unit: osis_blob::Unit::thing(t(b)).name(),
            writer: KeyActor::from_seed(&s32(b + 1)),
            by: Along { author: t(b + 2), key: None, path: Path { purge: 0, things: vec![t(b + 3)], direct: 0 } }.into(),
        }
    }

    /// A framed blob of `n`-derived plaintext under a prefix with salt `n` and no expiry.
    pub fn blob(n: u8) -> Vec<u8> {
        let p = Prefix::new([n; 16], None).expect("fixed prefix");
        osis_blob::frame(&p, &[n; 20], &mut SeededRng::from_seed([n; 32])).expect("small blob").1
    }

    /// An entry of `blob`, its wrap one byte repeated, with the writer's stamp.
    pub fn entry(&self, blob: Vec<u8>) -> (Vec<u8>, Wrap, Stamp) {
        let wrap = sealed(blob.len() as u8);
        let stamp = Stamp::sign(self.writer.sign(), self.by.clone(), &self.unit, &osis_blob::blob_id(&blob), &wrap);
        (blob, wrap, stamp)
    }
}

/// A wrap of one byte repeated, as a filler.
fn sealed(b: u8) -> Wrap {
    Wrap::Sealed([b; osis_crypto::WRAP_LEN])
}

/// A certificate copy in shape alone, with a creation record.
fn certificates() -> Certificates {
    Certificates { commits: vec![Value::List(vec![Value::List(vec![]), Value::Int(1), Value::List(vec![])])], records: vec![CreationRecord::with_admin(Tid::from_bytes([0x0e; 15]), [0x0f; 32])] }
}

fn cursor(b: u8) -> Cursor {
    Cursor::new(vec![b; 72]).expect("a short cursor")
}

/// A node thing's connection proof over the examples' challenge and transport key, claiming the
/// path [account] (`b`'s account).
pub fn proof(b: u8) -> Proof {
    let key = KeyActor::from_seed(&s32(b));
    let record = CreationRecord::with_key(key.keys().clone(), [b; 32]);
    Prover { key, record: Some(record), path: vec![Tid::from_bytes([b; 15])] }.sign(false, &CHALLENGE, &TRANSPORT_KEY)
}

/// `(name, message)` for every kind, in kind order, plus variants of the sum types.
pub fn messages() -> Vec<(&'static str, Msg)> {
    let f = Fixture::new(0x10);
    let u = f.unit;
    let other = osis_blob::Unit::kept(Tid::from_bytes([0x0b; 15])).name();
    let log = osis_blob::Unit::log(Tid::from_bytes([0x0c; 15])).name();
    let id = |b: u8| BlobId([b; 32]);
    let top = |n: u32| crate::limits::TOP_BIT | n;
    let entry = f.entry(Fixture::blob(1));
    let added = Event::Added { blob_id: osis_blob::blob_id(&entry.0), blob: Some(entry.0), wrap: entry.1, stamp: Some(entry.2) };
    let role_wrap = Wrap::Open(osis_crypto::open_wrap(&s32(0x79), 0));
    let kem = |b: u8| (KeyId([b; 32]), KemSecret::derive(&s32(b)));
    let proof_of = KeyProof { by_listener: false, actor: &Tid::from_bytes([0x25; 15]), dialer_challenge: &CHALLENGE, listener_challenge: &CHALLENGE, listener_key: &TRANSPORT_KEY };
    let set = |keys: &[(KeyId, KemSecret)]| proof_of.challenge(&keys.iter().map(|(k, s)| (*k, s.public())).collect::<Vec<_>>(), &mut SeededRng::from_seed([0x25; 32])).expect("a set of keys");
    let (both, one) = (set(&[kem(1), kem(2)]), set(&[kem(2)]));
    vec![
        ("error", Msg::Error { id: 1, code: Code::DECLINED }),
        ("error answering an unreadable id", Msg::Error { id: 0, code: Code::MALFORMED }),
        ("ok", Msg::Ok { id: 2 }),
        ("ping", Msg::Ping { id: 3, wall_ms: 1_700_000_000_000 }),
        ("pong", Msg::Pong { id: 3, wall_ms: 1_700_000_000_123 }),
        ("status", Msg::Status { id: 14, codes: vec![Code::OK, Code::NO_STAMP] }),
        ("delete", Msg::Delete { id: 14, unit: u, items: vec![DeleteItem::sign(f.writer.sign(), (*f.by).clone(), &u, id(0xd1), None), DeleteItem::sign(f.writer.sign(), (*f.by).clone(), &u, id(0xd2), Some([0xd3; 16]))] }),
        ("fetch", Msg::Fetch { id: top(19), max_reply: 32_768, ids: vec![(u, vec![id(0xb2), id(0xb5)])] }),
        ("fetch reply", Msg::FetchReply { id: top(19), items: vec![Fetched { blob_id: id(0xb2), entry: Some((Fixture::blob(3), role_wrap, None)) }, Fetched { blob_id: id(0xb5), entry: None }] }),
        ("want", Msg::Want { id: top(47), max_reply: 32_768, ids: vec![(u, vec![crate::msg::WantId { commit: osis_base::CommitId([0xc1; 32]), ends: None }, crate::msg::WantId { commit: osis_base::CommitId([0xc4; 32]), ends: Some(77) }])] }),
        ("wanted", Msg::Wanted { id: top(47), items: vec![crate::WantedItem { commit: osis_base::CommitId([0xc1; 32]), entry: Some((Fixture::blob(3), role_wrap, None)) }, crate::WantedItem { commit: osis_base::CommitId([0xc4; 32]), entry: None }] }),
        ("auth of a main session", Msg::Auth { id: 24, secret: None, session_id: [0x24; 16] }),
        ("auth of a client's thing", Msg::Auth { id: 24, secret: Some(s32(0x25)), session_id: [0x24; 16] }),
        ("call", Msg::Call { id: 25, max_reply: 16_384, method: 3, args: vec![Value::bytes(&[0x25; 15]), Value::Str("t:reg.0".into())] }),
        ("reply", Msg::Reply { id: 25, outcome: Outcome::Ok { value: Value::uint(7) } }),
        ("reply with an error", Msg::Reply { id: 25, outcome: Outcome::Err { code: crate::ApiCode::PERMISSION, detail: vec![Value::bytes(&[0x26; 15]), Value::uint(1)] } }),
        ("sub", Msg::Sub { id: 27, max_reply: 65_536, filter: Value::List(vec![Value::uint(1)]) }),
        ("unsub", Msg::Unsub { id: 28, sub_id: 27 }),
        ("notify", Msg::Notify { sub_id: 27, payload: Payload::Delivery { value: Value::uint(9) } }),
        ("notify lapsed", Msg::Notify { sub_id: 27, payload: Payload::Lapsed }),
        ("notify too large", Msg::Notify { sub_id: 27, payload: Payload::TooLarge { source: Value::Str("t:reg.0".into()) } }),
        (
            "prove",
            Msg::Prove {
                id: 32,
                proofs: vec![proof(0x32), proof(0x33)],
                copies: certificates(),
            },
        ),
        ("proved", Msg::Proved { id: 32, proofs: vec![], copies: osis_blob::Certificates::default() }),
        ("resume", Msg::Resume { id: 34, nonce: [0x34; 32], tags: vec![([0x35; 32], Some(RecordAt { inc: [0x38; 16], count: i64::MAX as u64 })), ([0x36; 32], None)] }),
        ("resumed", Msg::Resumed { id: 34, nonce: [0x37; 32], tag: Some([0x35; 32]), at: Some(RecordAt { inc: [0x39; 16], count: 7 }) }),
        ("actors", Msg::Actors { names: vec![osis_crypto::actor_name(&f.tid, &CHALLENGE), [0x24; 32]] }),
        ("challenge", Msg::Challenge { id: top(37), name: [0x24; 32], sets: vec![both.0, one.0] }),
        ("answer", Msg::Answer { id: top(37), shown: Some((1, one.1)) }),
        ("answer out of date", Msg::Answer { id: top(37), shown: None }),
        ("no record", Msg::NoRecord { id: crate::limits::NO_RECORD_ID }),
        ("pull", Msg::Pull(Box::new(Pull { id: top(41), cursor: Some(cursor(0x2c)), joins: vec![(u, None), (other, Some(cursor(0x2d)))], inline_limit: 0, max_reply: 65_536, follow: true, ephemeral: true, anchor: Some(cursor(0x31)) }))),
        (
            "pull reply",
            Msg::PullReply(Box::new(PullReply { id: top(41), events: vec![(u, added.clone()), (u, Event::Deleted(id(0xb7))), (other, Event::Began)], cursor: Some(cursor(0x2e)), whole: false, trimmed: false, more: true, report: true, joins: vec![(other, Some(cursor(0x2f)))] })),
        ),
        ("stream", Msg::Stream(Box::new(Stream { events: vec![(u, added.clone())], cursor: Some(cursor(0x30)), report: true, seq: 3 }))),
        ("stream with no events", Msg::Stream(Box::new(Stream { events: vec![], cursor: Some(cursor(0x30)), report: true, seq: 0 }))),
        ("stream with no cursor", Msg::Stream(Box::new(Stream { events: vec![(u, Event::Full(true)), (u, Event::Refused(id(0xb1), Code::NO_STAMP)), (u, added)], cursor: None, report: false, seq: 0 }))),
        ("applied", Msg::Applied { cursor: cursor(0x30), stored: true, anchor: Some(cursor(0x32)) }),
        ("units size", Msg::Units { kind: UnitsKind::Size, n: 2, round: 1, units: vec![], more: false, at: None }),
        ("units list", Msg::Units { kind: UnitsKind::List, n: 0, round: 1, units: vec![Named::new(u, Some(SourceClass::Reader)), Named::new(other, Some(SourceClass::Store)), Named { unit: log, class: Some(SourceClass::Follower), fors: vec![[7; 32], [8; 32]] }], more: false, at: None }),
        ("units name", Msg::Units { kind: UnitsKind::Name, n: 0, round: 0, units: vec![Named::new(u, None), Named::new(u, Some(SourceClass::Wanted))], more: false, at: None }),
        ("units answer", Msg::Units { kind: UnitsKind::Answer, n: 0, round: 0, units: vec![Named::new(u, Some(SourceClass::Wanted))], more: false, at: Some(RecordAt { inc: [0x3a; 16], count: 3 }) }),
        ("ended", Msg::Ended { address: [0x53; 32], shown: certificates() }),
        ("show", Msg::Show { address: [0x54; 32], shown: certificates() }),
    ]
}
