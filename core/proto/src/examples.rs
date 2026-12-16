//! A fixed unit (its head, keys) from fixed seeds, one message of
//! every kind built on it (spec/wire.md §8, §11.2), shared by tests,
//! conformance vectors and fuzz seeds. Fixed inputs only, so construction cannot fail on data.
#![allow(clippy::expect_used)]

use crate::api::{Outcome, Payload};
use crate::msg::*;
use crate::{Proof, Prover};
use osis_base::{BlobId, CreationRecord, Tid, Value};
use osis_crypto::{RoleKey, SeededRng, Secret32, SigningSecret, X25519Secret, role_key};
use osis_blob::{Head, HeadSync, Prefix, sign_stamp};

/// The listener's transport key and the Hello challenge the examples sign opens and proofs for.
pub const TRANSPORT_KEY: [u8; 32] = [0x5e; 32];
pub const CHALLENGE: [u8; 32] = [0x40; 32];

fn s32(b: u8) -> Secret32 {
    Secret32::from_bytes([b; 32])
}

/// One thing's unit and its head of one epoch per role.
pub struct Fixture {
    pub unit_tid: Tid,
    /// Its thing unit's name.
    pub unit: osis_blob::UnitName,
    pub head: Head,
    pub sync: SigningSecret,
    pub write: SigningSecret,
    pub deposit: SigningSecret,
}

impl Fixture {
    /// The thing's tid all bytes `b`; its write secret from bytes `b+1`; its step key from `b+5`; sync secret `b+8`.
    pub fn new(b: u8) -> Fixture {
        let (write, sync) = (s32(b + 1), s32(b + 8));
        let unit_tid = Tid::from_bytes([b; osis_base::format::TID_LEN]);
        let vk = |r, s| role_key(r, s).verifying_key();
        let epoch = HeadSync { sync: Some(vk(RoleKey::Sync, &sync)), deposit: Some(vk(RoleKey::Deposit, &sync)), step_keys: vec![X25519Secret::from_secret(&s32(b + 5)).public()] };
        let head = Head::new(unit_tid, vec![epoch], vec![vk(RoleKey::Write, &write)]);
        Fixture {
            unit_tid,
            unit: osis_blob::Unit::thing(unit_tid).name(),
            head,
            sync: role_key(RoleKey::Sync, &sync),
            write: role_key(RoleKey::Write, &write),
            deposit: role_key(RoleKey::Deposit, &sync),
        }
    }

    /// A framed blob of `n`-derived plaintext under a prefix with salt `n` and no expiry.
    pub fn blob(n: u8) -> Vec<u8> {
        let p = Prefix::new([n; 16], None).expect("fixed prefix");
        osis_blob::frame(&p, &[n; 20], &mut SeededRng::from_seed([n; 32])).expect("small blob").1
    }

    /// A stamped entry of `blob` under the head's write key (wrap: one byte repeated).
    pub fn entry(&self, blob: Vec<u8>) -> Stamped {
        let wrap = [blob.len() as u8; WRAP_LEN];
        let stamp = sign_stamp(&self.write, &self.unit, &osis_blob::blob_id(&blob), &wrap, false);
        Stamped { blob, wrap, stamp }
    }
}

/// A blob with its wrap and its stamp under a write key.
#[derive(Clone, Debug)]
pub struct Stamped {
    pub blob: Vec<u8>,
    pub wrap: Wrap,
    pub stamp: Signature,
}

fn cursor(b: u8) -> Cursor {
    Cursor::new(vec![b; 72]).expect("a short cursor")
}

/// A node thing's connection proof over the examples' challenge and transport key, claiming the
/// path [account] (`b`'s account).
pub fn proof(b: u8) -> Proof {
    let key = SigningSecret::from_seed(&s32(b));
    let record = CreationRecord::with_key(osis_base::SignKey(key.verifying_key().to_bytes()), [b; 32]);
    Prover { key, record, path: vec![Tid::from_bytes([b; 15])] }.sign(false, &CHALLENGE, &TRANSPORT_KEY)
}

/// `(name, message)` for every kind, in kind order, plus variants of the sum types.
pub fn messages() -> Vec<(&'static str, Msg)> {
    let f = Fixture::new(0x10);
    let l = f.unit_tid;
    let u = f.unit;
    let other = osis_blob::Unit::kept(Tid::from_bytes([0x0b; 15])).name();
    let id = |b: u8| BlobId([b; 32]);
    let top = |n: u32| crate::limits::TOP_BIT | n;
    let entry = f.entry(Fixture::blob(1));
    let added = Event::Added { blob_id: osis_blob::blob_id(&entry.blob), blob: Some(entry.blob.clone()), wrap: entry.wrap, stamp: Some(entry.stamp) };
    let deposited = Fixture::blob(2);
    let dep_wrap = [0x78; WRAP_LEN];
    let dep_sig = osis_blob::sign_deposit(&f.deposit, &u, &osis_blob::blob_id(&deposited), &dep_wrap, false);
    let open = |k: &SigningSecret| osis_crypto::sign_open(k, false, &l, &CHALLENGE, &TRANSPORT_KEY);
    let gcs = crate::filter::encode_gcs(&[3, 200, 201, 511], 0);
    vec![
        ("error", Msg::Error { id: 1, code: Code::NOT_OPEN }),
        ("error answering an unreadable id", Msg::Error { id: 0, code: Code::MALFORMED }),
        ("ok", Msg::Ok { id: 2 }),
        ("ping", Msg::Ping { id: 3, wall_ms: 1_700_000_000_000 }),
        ("pong", Msg::Pong { id: 3, wall_ms: 1_700_000_000_123 }),
        ("status", Msg::Status { id: 14, codes: vec![Code::OK, Code::NOT_HEAD_KEY] }),
        ("head", Msg::Head { id: 15, unit_tid: l }),
        ("head reply", Msg::HeadReply { id: 15, head: f.head.wire() }),
        ("head reply of no head", Msg::HeadReply { id: 16, head: Default::default() }),
        ("delete", Msg::Delete { id: 14, unit: u, items: vec![DeleteItem::sign(&f.write, &u, id(0xd1), None), DeleteItem::sign(&f.write, &u, id(0xd2), Some([0xd3; 16]))] }),
        ("fetch", Msg::Fetch { id: top(19), max_reply: 32_768, ids: vec![(u, vec![id(0xb2), id(0xb5)])] }),
        ("fetch reply", Msg::FetchReply { id: top(19), items: vec![Fetched { blob_id: id(0xb2), entry: Some((Fixture::blob(3), [0x79; WRAP_LEN], None)) }, Fetched { blob_id: id(0xb5), entry: None }] }),
        ("want", Msg::Want { id: top(47), max_reply: 32_768, ids: vec![(u, vec![crate::msg::WantId { commit: osis_base::CommitId([0xc1; 32]), ends: None }, crate::msg::WantId { commit: osis_base::CommitId([0xc4; 32]), ends: Some(77) }])] }),
        ("wanted", Msg::Wanted { id: top(47), items: vec![crate::WantedItem { commit: osis_base::CommitId([0xc1; 32]), entry: Some((Fixture::blob(3), [0x79; WRAP_LEN], None)) }, crate::WantedItem { commit: osis_base::CommitId([0xc4; 32]), entry: None }] }),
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
            "stranded",
            Msg::Stranded {
                id: 30,
                unit_tid: l,
                holder: Tid::from_bytes([0x0d; 15]),
                keys: osis_blob::Certificates { commits: vec![Value::List(vec![Value::List(vec![]), Value::Int(1), Value::List(vec![])])], records: vec![CreationRecord::with_admin(Tid::from_bytes([0x0e; 15]), [0x0f; 32])] },
            },
        ),
        (
            "prove",
            Msg::Prove {
                id: 32,
                proofs: vec![proof(0x32), proof(0x33)],
                copies: osis_blob::Certificates { commits: vec![Value::List(vec![Value::List(vec![]), Value::Int(1), Value::List(vec![])])], records: vec![CreationRecord::with_admin(Tid::from_bytes([0x0e; 15]), [0x0f; 32])] },
            },
        ),
        ("proved", Msg::Proved { id: 32, proofs: vec![], copies: osis_blob::Certificates::default() }),
        ("resume", Msg::Resume { id: 34, nonce: [0x34; 32], tags: vec![([0x35; 32], Some(RecordAt { inc: [0x38; 16], count: i64::MAX as u64 })), ([0x36; 32], None)] }),
        ("resumed", Msg::Resumed { id: 34, nonce: [0x37; 32], tag: Some([0x35; 32]), at: Some(RecordAt { inc: [0x39; 16], count: 7 }) }),
        ("beacons", Msg::Beacons { id: top(36), generation: 1, base: None, f: 9, lo: 0, hi: 512, gcs, more: false }),
        ("beacons additions", Msg::Beacons { id: top(37), generation: 2, base: Some(1), f: 9, lo: 0, hi: 512, gcs: vec![], more: false }),
        ("offer", Msg::Offer { id: top(37), items: vec![OfferItem::Hit { hit: [9; 32], sig: None, level: Level::Read }, OfferItem::Hit { hit: [10; 32], sig: Some(open(&f.sync)), level: Level::Sync }] }),
        ("offer with a deposit", Msg::Offer { id: top(38), items: vec![OfferItem::Deposit(DepositItem { unit: u, blob: deposited, wrap: dep_wrap, sig: dep_sig })] }),
        ("shared", Msg::Shared { id: top(37), items: vec![SharedItem { code: Code::OK, tag: Some([7; 32]), sig: None, level: Level::Read }, SharedItem::code(Code::DECLINED)], at: Some(RecordAt { inc: [0x3d; 16], count: 2 }) }),
        ("shared on a claim", Msg::Shared { id: top(39), items: vec![SharedItem { code: Code::OK, tag: Some([7; 32]), sig: Some(open(&f.sync)), level: Level::Sync }, SharedItem::code(Code::UNKNOWN_UNIT)], at: None }),
        ("no record", Msg::NoRecord { id: crate::limits::NO_RECORD_ID }),
        ("pull", Msg::Pull(Box::new(Pull { id: top(41), cursor: Some(cursor(0x2c)), joins: vec![(u, None), (other, Some(cursor(0x2d)))], inline_limit: 0, max_reply: 65_536, follow: true, ephemeral: true, anchor: Some(cursor(0x31)) }))),
        (
            "pull reply",
            Msg::PullReply(Box::new(PullReply { id: top(41), events: vec![(u, added.clone()), (u, Event::Deleted(id(0xb7))), (u, Event::Head(f.head.wire())), (other, Event::Began)], cursor: Some(cursor(0x2e)), whole: false, trimmed: false, more: true, report: true, joins: vec![(other, Some(cursor(0x2f)))] })),
        ),
        ("stream", Msg::Stream(Box::new(Stream { events: vec![(u, added.clone())], cursor: Some(cursor(0x30)), report: true, seq: 3 }))),
        ("stream with no events", Msg::Stream(Box::new(Stream { events: vec![], cursor: Some(cursor(0x30)), report: true, seq: 0 }))),
        ("stream with outdated members", Msg::Stream(Box::new(Stream { events: vec![(u, Event::Outdated(true)), (other, Event::Outdated(false))], cursor: Some(cursor(0x30)), report: true, seq: 1 }))),
        ("stream with no cursor", Msg::Stream(Box::new(Stream { events: vec![(u, Event::Full(true)), (u, Event::Refused(id(0xb1), Code::NOT_HEAD_KEY)), (u, added)], cursor: None, report: false, seq: 0 }))),
        ("applied", Msg::Applied { cursor: cursor(0x30), stored: true, anchor: Some(cursor(0x32)) }),
        ("units size", Msg::Units { tid: l, kind: UnitsKind::Size, n: 2, round: 1, units: vec![], more: false, at: None }),
        ("units list", Msg::Units { tid: l, kind: UnitsKind::List, n: 0, round: 1, units: vec![(u, Some(SourceClass::Reader)), (other, Some(SourceClass::Store))], more: false, at: None }),
        ("units name", Msg::Units { tid: l, kind: UnitsKind::Name, n: 0, round: 0, units: vec![(u, None)], more: true, at: None }),
        ("units answer", Msg::Units { tid: l, kind: UnitsKind::Answer, n: 0, round: 0, units: vec![(u, Some(SourceClass::Stub))], more: false, at: Some(RecordAt { inc: [0x3a; 16], count: 3 }) }),
        ("units open", Msg::Units { tid: l, kind: UnitsKind::Open, n: 2, round: 0, units: vec![], more: false, at: Some(RecordAt { inc: [0x3b; 16], count: 4 }) }),
        ("wants", Msg::Wants { id: 3, whole: false, items: vec![([3; 32], true), ([4; 32], false)] }),
        ("wants whole", Msg::Wants { id: 3, whole: true, items: vec![([3; 32], true)] }),
        ("found", Msg::Found { id: 4, items: vec![([3; 32], l, vec![l])] }),
        ("head moved", Msg::HeadMoved { unit_tid: l }),
    ]
}
