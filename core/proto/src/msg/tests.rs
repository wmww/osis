//! spec/wire.md §11.1, §11.2, §12: message layouts, ids, caps, rejections.

use super::*;
use crate::examples::{messages, proof};
use proptest::prelude::*;
use std::collections::BTreeSet;

/// Every kind version 1 names (spec/wire.md §11.2).
const KINDS: [u64; 35] = [0, 1, 2, 3, 11, 14, 19, 20, 24, 25, 26, 27, 28, 29, 30, 32, 33, 34, 35, 36, 37, 39, 40, 41, 42, 43, 44, 47, 48, 49, 50, 51, 52, 53, 54];

fn enc(v: Value) -> Vec<u8> {
    cbor::encode(&v)
}

fn rejected(v: Value) -> Rejected {
    Msg::decode(&enc(v)).expect_err("decoded")
}

// spec/wire.md §11.2: one example of every kind decodes to itself and re-encodes to its bytes
#[test]
fn every_kind_round_trips() {
    let mut kinds = BTreeSet::new();
    for (name, m) in messages() {
        let body = m.encode();
        assert_eq!(Msg::decode(&body).as_ref(), Ok(&m), "{name}");
        assert_eq!(Msg::decode(&body).map(|m| m.encode()), Ok(body), "{name}");
        kinds.insert(m.kind());
    }
    assert_eq!(kinds, KINDS.into_iter().collect());
}

/// `m`'s fields with the one at `at` (a place in each array down) set to `v`.
fn with(m: &Msg, at: &[usize], v: Value) -> Value {
    let mut out = m.to_value();
    let mut x = &mut out;
    for i in at {
        let Value::List(l) = x else { panic!("no array on the way") };
        x = &mut l[*i];
    }
    *x = v;
    out
}

fn list(items: &[Value]) -> Value {
    Value::List(items.to_vec())
}

// spec/wire.md §11: one change to a valid message per rule of its layout, each refused by that rule;
// a malformed request is answered 2, a malformed reply or push dropped, an unknown kind answered 11.
// The sizes and counts every list and byte string shares are `dec`'s, so one row each stands for
// them; `differential` (tests/it) holds each message's own.
#[test]
fn rejections() {
    const ID: Error = Error::Malformed("id");
    const UNITS: Error = Error::Malformed("units");
    const STREAM: Error = Error::Malformed("stream");
    const REPLY: Error = Error::Malformed("max_reply");
    const CURSORLESS: Error = Error::Malformed("full or refused event outside a Stream with no cursor");
    const BLOB: fn(&'static str) -> Error = |what| Error::Blob(osis_blob::Error::Malformed(what));
    const GAP: Error = Error::Malformed("filter gap");
    let ms: std::collections::BTreeMap<_, _> = messages().into_iter().collect();
    let (int, yes, none) = (Value::uint, Value::Bool(true), list(&[]));
    let bytes = |n: usize| Value::Bytes(vec![1; n]);
    let top = u64::from(crate::limits::TOP_BIT);
    let unit = Value::Bytes(vec![0; 33]);
    let group = |u: u8, id: u8| list(&[Value::Bytes([vec![0], vec![u; 32]].concat()), list(&[Value::Bytes(vec![id; 32])])]);
    let asks = |u: u8| list(&[Value::Bytes([vec![0], vec![u; 32]].concat()), list(&[list(&[bytes(32), list(&[int(5)])])])]);
    let deep = (0..70).fold(int(0), |v, _| list(&[v]));
    let (full, refused, at) = (list(&[int(2), yes.clone()]), |code| list(&[int(4), bytes(32), int(code)]), list(&[list(&[bytes(16), int(1)])]));
    let gone = list(&[list(&[unit.clone(), int(255)])]);
    let me = proof(0x32);
    let tid = |t: Tid| Value::bytes(t.as_bytes());
    let records = list(&[proof(1).record.to_value(), proof(1).record.to_value()]);
    for (name, at, v, want) in [
        ("ok", &[1][..], int(0), ID),
        ("ping", &[1], int(0), ID),
        ("notify", &[1], int(27), ID),
        ("beacons", &[1], int(36), ID),
        ("no record", &[1], int(top | 1), ID),
        ("status", &[2], none.clone(), Error::Malformed("status codes")),
        ("head", &[2], bytes(14), Error::Malformed("message")),
        ("head reply", &[2, 0], list(&[list(&[bytes(31), none.clone()])]), BLOB("head sync key")),
        ("delete", &[2], bytes(32), Error::Malformed("message")),
        ("delete", &[2], Value::Bytes(vec![2; 33]), Error::Malformed("unit kind")),
        ("delete", &[3], none.clone(), Error::Malformed("delete items")),
        ("fetch", &[2], int(SMALL_REPLY as u64 - 1), REPLY),
        ("sub", &[2], int(REPLY_BUDGET as u64 + 1), REPLY),
        ("fetch", &[3], none.clone(), Error::Malformed("fetch ids")),
        ("fetch", &[3, 0, 1], none.clone(), Error::Malformed("fetch ids")),
        ("fetch", &[3], list(&[group(1, 7), group(2, 7)]), Error::Malformed("fetch: a blob ID twice")),
        ("want", &[3], list(&[asks(1), asks(1)]), Error::Malformed("want: a body twice under one unit")),
        ("fetch reply", &[2, 0, 1], list(&[list(&[bytes(10), bytes(56), none.clone()])]), Error::Malformed("item entry")),
        ("auth of a client's thing", &[2], list(&[bytes(31)]), Error::Malformed("client secret")),
        ("call", &[4], list(std::slice::from_ref(&deep)), Error::Malformed("value too deep")),
        ("sub", &[3], deep.clone(), Error::Malformed("value too deep")),
        ("reply", &[2, 0], int(2), Error::Malformed("reply outcome")),
        ("notify", &[3, 0], int(3), Error::Malformed("notify payload")),
        ("unsub", &[2], int(0), Error::Malformed("sub id 0")),
        ("unsub", &[2], int(1 << 32), Error::Malformed("sub id")),
        ("prove", &[2, 0, 3], list(&[tid(me.thing())]), Error::Malformed("proof path")),
        ("prove", &[2, 0, 3], list(&[bytes(15), bytes(15)]), Error::Malformed("proof path")),
        ("prove", &[3], list(&[int(1)]), BLOB("certificate commits")),
        ("prove", &[4], records, BLOB("creation records not sorted by tid")),
        ("resumed", &[3], list(&[bytes(32), bytes(32)]), Error::Malformed("message")),
        ("beacons", &[4], int(31), Error::Malformed("filter width")),
        ("beacons", &[4], int(7), Error::Malformed("filter width")),
        ("beacons additions", &[6], int(513), Error::Malformed("filter page range")),
        ("beacons additions", &[6], int(0), Error::Malformed("filter page range")),
        ("beacons", &[6], int(300), Error::Malformed("filter value outside its range")),
        ("beacons additions", &[7], Value::bytes(&[0]), GAP),
        ("beacons additions", &[7], Value::bytes(&[0x80]), GAP),
        ("offer", &[2], none.clone(), Error::Malformed("offer items")),
        ("offer", &[2, 0, 0], int(5), Error::Malformed("offer item")),
        ("offer", &[2, 0, 3], int(2), Error::Malformed("level")),
        ("shared", &[2], none.clone(), Error::Malformed("shared items")),
        ("shared", &[2, 1, 1], list(&[bytes(32)]), Error::Malformed("shared item")),
        ("shared", &[2, 1, 3], int(1), Error::Malformed("shared item")),
        ("shared on a claim", &[2, 0, 1], none.clone(), Error::Malformed("shared item")),
        ("pull", &[2], list(&[bytes(257)]), Error::Cap("cursor")),
        ("pull reply", &[2, 0, 1], full.clone(), CURSORLESS),
        ("stream", &[2, 0, 1], refused(9), STREAM),
        ("stream with no cursor", &[2, 0, 1], refused(0), Error::Malformed("refused event code")),
        ("stream with no cursor", &[2, 0, 1], refused(12), Error::Malformed("refused event code")),
        ("stream with no cursor", &[2, 0, 1], list(&[int(1), bytes(32)]), STREAM),
        ("stream with no cursor", &[2, 0, 1], list(&[int(3), list(&[none.clone(), none.clone()])]), STREAM),
        ("stream with no cursor", &[2, 0, 1], list(&[int(5), yes.clone()]), STREAM),
        ("stream with no cursor", &[2, 0, 1], list(&[int(6)]), STREAM),
        ("stream with no cursor", &[2, 0, 1], list(&[int(7)]), Error::Malformed("event")),
        ("stream with no cursor", &[4], yes.clone(), STREAM),
        ("stream with no cursor", &[5], int(1), STREAM),
        ("units size", &[3], int(5), Error::Malformed("units kind")),
        ("units size", &[5], int(0), UNITS),
        ("units size", &[6], list(&[list(&[unit.clone(), int(0)])]), UNITS),
        ("units size", &[7], yes.clone(), UNITS),
        ("units size", &[8], at, UNITS),
        ("units list", &[4], int(1), UNITS),
        ("units list", &[5], int(0), UNITS),
        ("units list", &[6], gone.clone(), UNITS),
        ("units list", &[6, 0, 1], int(3), Error::Malformed("class")),
        ("units answer", &[4], int(1), UNITS),
        ("units answer", &[5], int(1), UNITS),
        ("units answer", &[6], gone.clone(), UNITS),
        ("units answer", &[7], yes.clone(), UNITS),
        ("units name", &[4], int(1), UNITS),
        ("units name", &[5], int(1), UNITS),
        ("units open", &[4], int(3), UNITS),
        ("units open", &[5], int(1), UNITS),
        ("units open", &[6], gone, UNITS),
        ("units open", &[7], yes.clone(), UNITS),
        ("wants", &[2], yes, Error::Malformed("wants")),
        ("found", &[2, 0, 2], list(&[bytes(16)]), Error::Malformed("tid")),
    ] {
        let r = rejected(with(&ms[name], at, v));
        assert_eq!(r.error, want, "{name} {at:?}");
        assert_eq!((r.code(), r.answered()), (Code::MALFORMED, ms[name].flow() == Flow::Request), "{name} {at:?}");
    }
    for kind in (0..64).filter(|k| !KINDS.contains(k)).chain([1 << 40]) {
        let r = rejected(list(&[int(kind), int(7), none.clone()]));
        assert_eq!((r.id, r.code(), r.error.clone(), r.answered()), (7, Code::UNSUPPORTED, Error::UnknownKind(kind), true));
        assert_eq!(flow(kind), None);
    }
}

// spec/wire.md §1 (an array with exactly those positions): a message of every kind takes exactly its layout's
// fields: one more or one fewer is malformed
#[test]
fn exact_arity() {
    for (name, m) in messages() {
        let Value::List(items) = m.to_value() else { unreachable!() };
        let mut more = items.clone();
        more.push(Value::Int(0));
        let mut fewer = items;
        fewer.pop();
        for v in [more, fewer] {
            assert_eq!(rejected(Value::List(v)).code(), Code::MALFORMED, "{name}");
        }
    }
}

// spec/wire.md §11.1: an id is 0 in a push and nonzero in every request and reply, but an Error
// answering a frame whose id cannot be read; spec/wire.md §11.2: the shared set's and the
// stream's requests and answers (every Fetch and Want) have the top bit set, NoRecord exactly 2^31
#[test]
fn ids() {
    for (name, m) in messages() {
        let (kind, id) = (m.kind(), m.id());
        match flow(kind) {
            Some(Flow::Push) => assert_eq!(id, 0, "{name}"),
            Some(_) if kind == 0 => {}
            Some(_) => assert_ne!(id, 0, "{name}"),
            None => panic!("{name}"),
        }
        assert_eq!(top_bit_kind(kind), matches!(kind, 19 | 20 | 36 | 37 | 39..=42 | 47 | 48));
        if top_bit_kind(kind) {
            assert_ne!(id & crate::limits::TOP_BIT, 0, "{name}");
        }
    }
    let r = rejected(Value::List(vec![Value::Int(2), Value::Int(0), Value::Int(1)]));
    assert_eq!((r.error.clone(), r.answered()), (Error::Malformed("id"), true), "a request is answered");
    let r = rejected(Value::List(vec![Value::Int(1), Value::Int(0)]));
    assert_eq!((r.error.clone(), r.answered()), (Error::Malformed("id"), false), "a reply is dropped");
    let r = rejected(Value::List(vec![Value::Int(2), Value::Int(1 << 32), Value::Int(0)]));
    assert_eq!((r.id, r.code(), r.answered()), (0, Code::MALFORMED, true), "an id that cannot be read: answered with 0");
    let r = Msg::decode(&[0x9f, 0x02, 0x01, 0x00, 0xff]).expect_err("indefinite");
    assert_eq!((r.id, r.answered()), (0, true), "nor can one in a body that is not canonical CBOR");
    let r = Msg::decode(&[0x83, 0x02, 0x18, 0x05, 0x00]).expect_err("non-canonical");
    assert_eq!((r.kind, r.id, r.answered()), (2, 5, true), "a request whose head reads is answered with its id");
    let r = Msg::decode(&[0x82, 0x01, 0x18, 0x05]).expect_err("non-canonical");
    assert_eq!((r.kind, r.id, r.answered()), (1, 5, false), "a reply whose head reads is dropped");
    assert!(Msg::decode(&enc(Value::List(vec![Value::Int(0), Value::Int(0), Value::Int(2)]))).is_ok());
    assert!(Msg::decode(&enc(Value::List(vec![Value::Int(1), Value::uint(u64::from(Id::MAX))]))).is_ok());
}

/// `m`'s encoding with the list at position `pos`
/// holding `n` copies of its first element.
fn grown(m: &Msg, pos: usize, n: usize) -> Value {
    let Value::List(mut items) = m.to_value() else { unreachable!() };
    let l = &mut items[pos];
    let Value::List(l) = l else { unreachable!() };
    let first = l[0].clone();
    *l = vec![first; n];
    Value::List(items)
}

// spec/wire.md §11.2 (per-message caps): Offer, Units, Prove (proofs and copies), Head,
// Resume, Fetch, Want: every list cap takes its cap and refuses one more
#[test]
fn list_caps() {
    use crate::limits::*;
    let mut ms: std::collections::BTreeMap<_, _> = messages().into_iter().collect();
    // the least item, so a message has room for one past the cap
    ms.insert("resume", Msg::Resume { id: 34, nonce: [0x34; 32], tags: vec![([0x36; 32], None)] });
    let cases = [
        ("delete", 3, MAX_DELETE_ITEMS),
        ("status", 2, MAX_DELETE_ITEMS),
        ("fetch reply", 2, MAX_FETCH_IDS),
        ("wanted", 2, MAX_FETCH_IDS),
        ("offer", 2, MAX_OFFER_ITEMS),
        ("shared", 2, MAX_OFFER_ITEMS),
        ("prove", 2, MAX_PROOFS),
        ("prove", 3, MAX_PROOF_COPIES),
        ("resume", 3, MAX_RESUME_TAGS),
        ("units list", 6, MAX_UNITS),
        ("wants", 3, MAX_UNITS),
        ("found", 2, MAX_UNITS),
    ];
    for (name, pos, cap) in cases {
        let m = &ms[name];
        let at = enc(grown(m, pos, cap));
        assert!(at.len() <= MAX_MESSAGE, "{name}: {} bytes at its cap", at.len());
        assert!(Msg::decode(&at).is_ok(), "{name} at its cap");
        // past the cap: refused as over it (copies, a list of osis-blob's, as malformed)
        let e = rejected(grown(m, pos, cap + 1)).error;
        assert!(matches!(e, Error::Cap(_)) || e == Error::Blob(osis_blob::Error::Malformed("certificate commits")), "{name} past its cap: {e}");
    }
    // a Fetch names each blob ID once: its cap of distinct ones
    let fetch = |n: usize| Msg::Fetch { id: crate::limits::TOP_BIT | 1, max_reply: 32_768, ids: vec![({ let mut n = [0x0a; 33]; n[0] = 0; osis_blob::UnitName(n) }, (0..n).map(|i| { let mut b = [0u8; 32]; b[..8].copy_from_slice(&(i as u64).to_be_bytes()); osis_base::BlobId(b) }).collect())] };
    let at = fetch(MAX_FETCH_IDS).encode();
    assert!(at.len() <= MAX_MESSAGE, "fetch: {} bytes at its cap", at.len());
    assert!(Msg::decode(&at).is_ok(), "fetch at its cap");
    assert_eq!(rejected(fetch(MAX_FETCH_IDS + 1).to_value()).code(), Code::MALFORMED, "fetch past its cap");
    // a Want's cap counts its bodies in all, across its units
    let want = |n: usize| {
        let c = |i: usize| {
            let mut b = [0u8; 32];
            b[..8].copy_from_slice(&(i as u64).to_be_bytes());
            WantId { commit: osis_base::CommitId(b), ends: Some(i as u64) }
        };
        Msg::Want { id: crate::limits::TOP_BIT | 1, max_reply: 32_768, ids: vec![({ let mut n = [0x0a; 33]; n[0] = 0; osis_blob::UnitName(n) }, (0..n / 2).map(c).collect()), ({ let mut n = [0x0b; 33]; n[0] = 0; osis_blob::UnitName(n) }, (n / 2..n).map(c).collect())] }
    };
    let at = want(MAX_FETCH_IDS).encode();
    assert!(at.len() <= MAX_MESSAGE, "want: {} bytes at its cap", at.len());
    assert!(Msg::decode(&at).is_ok(), "want at its cap");
    assert_eq!(rejected(want(MAX_FETCH_IDS + 1).to_value()).code(), Code::MALFORMED, "want past its cap");
}

// spec/wire.md §11.2 (Offer: a Deposit item's blob at most `MAX_BLOB`; Pull: a cursor at most
// 256 bytes); spec/wire.md §12 (blob `MAX_BLOB`)
#[test]
fn byte_caps() {
    let m = messages().into_iter().find(|(n, _)| *n == "offer with a deposit").unwrap().1;
    let Msg::Offer { id, mut items } = m else { unreachable!() };
    let OfferItem::Deposit(d) = &mut items[0] else { unreachable!() };
    d.blob = vec![0; crate::limits::MAX_BLOB];
    let at = Msg::Offer { id, items: items.clone() };
    assert!(Msg::decode(&at.encode()).is_ok());
    let OfferItem::Deposit(d) = &mut items[0] else { unreachable!() };
    d.blob.push(0);
    assert!(matches!(Msg::decode(&Msg::Offer { id, items }.encode()).unwrap_err().error, Error::Cap(_)));
    assert!(Cursor::new(vec![0; 256]).is_ok());
    assert_eq!(Cursor::new(vec![0; 257]), Err(Error::Cap("cursor")));
}

// spec/wire.md §11.2 (Pull): `stream_event_len` is the exact size of an event in a reply, so a
// server pages by it
#[test]
fn stream_event_len_is_exact() {
    for (name, m) in messages() {
        let events = match m {
            Msg::PullReply(r) => r.events,
            Msg::Stream(s) => s.events,
            _ => continue,
        };
        for (s, e) in events {
            let v = Value::List(vec![Value::bytes(&s.0), event_value(&e)]);
            assert_eq!(stream_event_len(&e), enc(v).len(), "{name}: {e:?}");
        }
    }
    let big = Event::Refused(BlobId([1; 32]), Code(u64::MAX));
    assert_eq!(stream_event_len(&big), enc(Value::List(vec![Value::bytes(&[0; 33]), event_value(&big)])).len());
}

// spec/wire.md §11.1: the kind and id of a frame still arriving
#[test]
fn peek_head_reads_a_partial_frame() {
    for (name, m) in messages() {
        let body = m.encode();
        assert_eq!(peek_head(&body[..body.len().min(12)]), Some((m.kind(), m.id())), "{name}");
    }
    assert_eq!(peek_head(&[0x83, 0x02]), None);
}

proptest! {
    // spec/wire.md §12: decoders never panic on arbitrary or mutated bytes, and whatever decodes
    // is canonical: it re-encodes to the bytes it came from
    #[test]
    fn decode_never_panics_and_accepts_only_canonical(bytes in proptest::collection::vec(any::<u8>(), 0..200), which in any::<usize>(), pos in any::<usize>(), byte in any::<u8>()) {
        if let Ok(m) = Msg::decode(&bytes) {
            prop_assert_eq!(m.encode(), bytes);
        }
        let ms = messages();
        let mut enc = ms[which % ms.len()].1.encode();
        let p = pos % enc.len();
        enc[p] = byte;
        if let Ok(m) = Msg::decode(&enc) {
            prop_assert_eq!(m.encode(), enc);
        }
    }
}

// spec/wire.md §12 (a message at most 2^20 CBOR data items): a frame of one-byte items is
// refused before its value tree is built, while a frame densely full of valid events decodes
#[test]
fn item_cap() {
    let n = MAX_MESSAGE - 16;
    let mut body = vec![0x83, 0x0b, 0x01, 0x9a];
    body.extend_from_slice(&(n as u32).to_be_bytes());
    body.extend(std::iter::repeat_n(0u8, n));
    assert_eq!(Msg::decode(&body).expect_err("decoded").error, Error::Cap("message items"));
    let deleted = (osis_blob::UnitName([0; 33]), Event::Deleted(BlobId([0xee; 32])));
    let k = (MAX_MESSAGE - 300) / stream_event_len(&deleted.1);
    let m = Msg::PullReply(Box::new(PullReply { id: crate::limits::TOP_BIT | 1, events: vec![deleted; k], cursor: Some(Cursor::new(vec![1; 72]).unwrap()), whole: false, trimmed: false, more: true, report: false, joins: vec![] }));
    let body = m.encode();
    assert!(body.len() <= MAX_MESSAGE && body.len() + 400 > MAX_MESSAGE, "{}", body.len());
    assert_eq!(Msg::decode(&body), Ok(m));
}

// spec/wire.md §11.1 (`id` is 0 in a push): a request's or reply's id can be set; a push keeps 0
#[test]
fn set_id() {
    for (name, mut m) in messages() {
        m.set_id(9);
        assert_eq!(m.id(), if m.flow() == Flow::Push { 0 } else { 9 }, "{name}");
    }
}

// spec/wire.md §11.2: each request kind's answer kinds, an Error answering any
#[test]
fn each_request_kind_has_its_answers() {
    let pairs = [(2, 3), (7, 1), (14, 11), (19, 20), (24, 26), (25, 26), (27, 26), (28, 1), (30, 1), (31, 1), (32, 33), (53, 1), (54, 1), (34, 35), (36, 39), (37, 39), (38, 55), (40, 39), (41, 42), (47, 48), (49, 50)];
    for req in KINDS.into_iter().filter(|k| flow(*k) == Some(Flow::Request)) {
        assert!(answers(req, 0), "{req}");
        for rep in KINDS.into_iter().filter(|k| *k != 0 && flow(*k) == Some(Flow::Reply)) {
            assert_eq!(answers(req, rep), pairs.contains(&(req, rep)), "{req} {rep}");
        }
    }
}

// spec/wire.md §11.1: a message head is an array of two items or more; a one-item array shows
// no kind and id, whatever follows it
#[test]
fn peek_head_needs_two_items() {
    assert_eq!(peek_head(&[0x82, 0x05, 0x07]), Some((5, 7)));
    assert_eq!(peek_head(&[0x81, 0x05, 0x07]), None);
    assert!(!Msg::decode(&[0x81, 0x05, 0x07]).expect_err("decoded").read);
}

// spec/wire.md §12: at most MAX_MESSAGE_ITEMS data items, the outer array counted
#[test]
fn item_cap_is_exact() {
    // [11, 1, [0 * n]]: n + 4 items
    let body = |n: usize| {
        let mut b = vec![0x83, 0x0b, 0x01, 0x9a];
        b.extend_from_slice(&(n as u32).to_be_bytes());
        b.extend(std::iter::repeat_n(0u8, n));
        b
    };
    assert_ne!(Msg::decode(&body(MAX_MESSAGE_ITEMS - 4)).expect_err("decoded").error, Error::Cap("message items"));
    assert_eq!(Msg::decode(&body(MAX_MESSAGE_ITEMS - 3)).expect_err("decoded").error, Error::Cap("message items"));
}
