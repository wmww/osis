//! spec/wire.md §11.1, §11.2, §12: message layouts, ids, caps, rejections.

use super::*;
use crate::examples::{messages, rejections};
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

// spec/wire.md §11.2: every kind has a rejection of a canonical-form or layout rule, answered 2
// when it is a request and dropped otherwise
#[test]
fn every_kind_has_a_canonical_rejection() {
    let mut kinds = BTreeSet::new();
    for (name, rule, body) in rejections() {
        let r = Msg::decode(&body).expect_err(name);
        assert_eq!(r.code(), Code::MALFORMED, "{name} ({rule}): {:?}", r.error);
        assert_eq!(r.answered(), !r.read || flow(r.kind).is_none_or(|f| f == Flow::Request), "{name}");
        if let Some((kind, _)) = peek_head(&body) {
            kinds.insert(kind);
        }
    }
    assert_eq!(kinds, KINDS.into_iter().collect(), "a rejection per kind");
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
}

// spec/wire.md §11.2: a kind version 1 does not name is unknown: a request of it is answered
// Error 11 with its id
#[test]
fn unknown_kinds() {
    for kind in (0..64).filter(|k| !KINDS.contains(k)).chain([99, 1 << 40]) {
        for n in 2..=8 {
            let mut items = vec![Value::uint(kind), Value::Int(7)];
            items.resize(n, Value::Int(0));
            let r = rejected(Value::List(items));
            assert_eq!((r.id, r.code(), r.error.clone(), r.answered()), (7, Code::UNSUPPORTED, Error::UnknownKind(kind), true), "kind {kind}");
        }
        assert_eq!(flow(kind), None);
        assert!(!KINDS.contains(&kind));
    }
}

/// `m`'s encoding with the list at position `pos` (or at field `inner.1` of its item `inner.0`)
/// holding `n` copies of its first element.
fn grown(m: &Msg, pos: usize, inner: Option<(usize, usize)>, n: usize) -> Value {
    let Value::List(mut items) = m.to_value() else { unreachable!() };
    let mut l = &mut items[pos];
    if let Some((at, i)) = inner {
        let Value::List(outer) = l else { unreachable!() };
        let Value::List(item) = &mut outer[at] else { unreachable!() };
        l = &mut item[i];
    }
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
    let ms: std::collections::BTreeMap<_, _> = messages().into_iter().collect();
    type Case<'a> = (&'a str, usize, Option<(usize, usize)>, usize);
    let cases: [Case; 9] = [
        ("delete", 3, None, MAX_DELETE_ITEMS),
        ("status", 2, None, MAX_DELETE_ITEMS),
        ("fetch reply", 2, None, MAX_FETCH_IDS),
        ("wanted", 2, None, MAX_FETCH_IDS),
        ("offer", 2, None, MAX_OFFER_ITEMS),
        ("shared", 2, None, MAX_OFFER_ITEMS),
        ("prove", 2, None, MAX_PROOFS),
        ("prove", 3, None, MAX_PROOF_COPIES),
        ("resume", 3, None, MAX_RESUME_TAGS),
    ];
    for (name, pos, inner, cap) in cases {
        let m = &ms[name];
        let at = enc(grown(m, pos, inner, cap));
        assert!(at.len() <= MAX_MESSAGE, "{name}: {} bytes at its cap", at.len());
        assert!(Msg::decode(&at).is_ok(), "{name} at its cap");
        // past the cap: refused as over it, or (Resume, whose cap fills a message) as too large
        assert_eq!(rejected(grown(m, pos, inner, cap + 1)).code(), Code::MALFORMED, "{name} past its cap");
    }
    // a Fetch names each blob ID once: its cap of distinct ones
    let fetch = |n: usize| Msg::Fetch { id: crate::limits::TOP_BIT | 1, max_reply: 32_768, ids: vec![({ let mut n = [0x0a; 33]; n[0] = 0; osis_blob::UnitName(n) }, (0..n).map(|i| { let mut b = [0u8; 32]; b[..8].copy_from_slice(&(i as u64).to_be_bytes()); osis_base::BlobId(b) }).collect())] };
    let at = fetch(MAX_FETCH_IDS).encode();
    assert!(at.len() <= MAX_MESSAGE, "fetch: {} bytes at its cap", at.len());
    assert!(Msg::decode(&at).is_ok(), "fetch at its cap");
    assert_eq!(rejected(fetch(MAX_FETCH_IDS + 1).to_value()).code(), Code::MALFORMED, "fetch past its cap");
    // a Want's cap counts its commit IDs in all, across its units
    let want = |n: usize| {
        let c = |i: usize| {
            let mut b = [0u8; 32];
            b[..8].copy_from_slice(&(i as u64).to_be_bytes());
            osis_base::CommitId(b)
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

// spec/wire.md §11.2: each layout rule a message's fields answer to together (PullReply, Stream,
// Units, Beacons, a unit's kind), shown by one change to a valid example
#[test]
fn field_rules() {
    let ms: std::collections::BTreeMap<&str, Msg> = messages().into_iter().collect();
    let refused = |m: Msg| Msg::decode(&m.encode()).expect_err("decoded").error;
    let full = |m: &mut Vec<(osis_blob::UnitName, Event)>| m[0].1 = Event::Full(true);
    // Full and Refused only in a Stream with no cursor; Outdated, report and seq only in one with one
    let Msg::PullReply(mut r) = ms["pull reply"].clone() else { unreachable!() };
    full(&mut r.events);
    assert_eq!(refused(Msg::PullReply(r)), Error::Malformed("full or refused event outside a Stream with no cursor"));
    let Msg::Stream(s) = ms["stream"].clone() else { unreachable!() };
    let mut x = s.clone();
    full(&mut x.events);
    assert_eq!(refused(Msg::Stream(x)), Error::Malformed("stream"));
    let Msg::Stream(s) = ms["stream with no cursor"].clone() else { unreachable!() };
    let mut x = s.clone();
    x.events.push((x.events[0].0, Event::Outdated(true)));
    assert_eq!(refused(Msg::Stream(x)), Error::Malformed("stream"));
    let mut x = s.clone();
    x.report = true;
    assert_eq!(refused(Msg::Stream(x)), Error::Malformed("stream"));
    // Units: `more` only in a list or a name, class 255 (gone) only in a name, no record position in a size
    let Msg::Units { tid, n, round, units, .. } = ms["units list"].clone() else { unreachable!() };
    let gone = vec![(units[0].0, None)];
    for m in [
        Msg::Units { tid, kind: UnitsKind::Size, n: 2, round: 1, units: vec![], more: true, at: None },
        Msg::Units { tid, kind: UnitsKind::List, n, round, units: gone.clone(), more: false, at: None },
        Msg::Units { tid, kind: UnitsKind::Answer, n, round: 0, units: gone.clone(), more: false, at: None },
        Msg::Units { tid, kind: UnitsKind::Open, n: 2, round: 0, units: vec![], more: true, at: None },
        Msg::Units { tid, kind: UnitsKind::Size, n: 2, round: 1, units: vec![], more: false, at: Some(RecordAt { inc: [1; 16], count: 1 }) },
    ] {
        assert_eq!(refused(m.clone()), Error::Malformed("units"), "{m:?}");
    }
    Msg::decode(&Msg::Units { tid, kind: UnitsKind::Name, n: 0, round: 0, units: gone, more: true, at: None }.encode()).unwrap();
    // a unit's kind byte is 0 or 1
    let mut bad = units[0].0;
    bad.0[0] = 2;
    assert_eq!(refused(Msg::Units { tid, kind: UnitsKind::List, n, round, units: vec![(bad, Some(SourceClass::Reader))], more: false, at: None }), Error::Malformed("unit kind"));
    // a Beacons page covers a range of at least one value
    let Msg::Beacons { id, generation, base, f, .. } = ms["beacons additions"].clone() else { unreachable!() };
    assert_eq!(refused(Msg::Beacons { id, generation, base, f, lo: 5, hi: 5, gcs: vec![], more: false }), Error::Malformed("filter page range"));
    Msg::decode(&Msg::Beacons { id, generation, base, f, lo: 5, hi: 6, gcs: vec![], more: false }.encode()).unwrap();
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
