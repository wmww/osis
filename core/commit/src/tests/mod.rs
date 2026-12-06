//! Unit tests (spec/wire.md §4, spec/commits.md): header round trips here, one module per area.

mod build;
mod paths;
mod prop;
mod review;
mod validate;
mod verify;

use crate::*;
use osis_base::{Ak, CommitId, Tid, Ts, Value, Time};
use osis_crypto::{Secret32, SigningSecret};
use osis_schema::{PurgeBy};

pub(crate) fn t(n: u8) -> Tid {
    Tid::from_bytes([n; 15])
}

pub(crate) fn ts(wall: u64) -> Ts {
    Ts::make(Time(wall), 0).unwrap()
}

/// The test signer's session nonce (spec/crdt.md §2.1).
pub(crate) const NONCE: [u8; 16] = [0x5e; 16];
pub(crate) const SESSION: Form = Form::Session(NONCE);

pub(crate) fn sample_header() -> Header {
    Header {
        signer: t(1),
        key: None,
        path: Paths::One(Path::through(t(2))),
        kind: Kind::Content,
        ts: ts(1_000_000),
        form: SESSION,
        expires: Some(2_000_000),
        aspects: vec![AspectEntry {
            tid: t(3),
            ak: Ak::new("app:title.0").unwrap(),
            lo: 1,
            hi: 2,
            purge_by: PurgeBy::AuthorOrAdmin,
            hash: [9; 32],
            replaces: Some(CommitId([8; 32])),
            original_floor: 3,
        }],
        epochs: [(t(3), crate::WriteEpoch { epoch: osis_crypto::Epoch::new(7, [6; 32]).unwrap(), chain: vec![(t(4), [2; 16]), (t(5), [0; 16])] })].into(),
        purge: vec![],
        undoes: Some(CommitId([4; 32])),
        blind: [5; 16],
        frontier: None,
        links: Links::default(),
        ephemeral: None,
        own_cover: false,
        adminless: false,
    }
}

// spec/wire.md §4: a stored header (verified on arrival) reads back as `decode` reads it,
// without the delete keys' point checks
#[test]
fn stored_header_reads_alike_spec_wire_4() {
    let h = sample_header();
    let b = h.encode();
    assert_eq!(Header::decode_stored(&b).unwrap(), Header::decode(&b).unwrap());
    assert_eq!(Header::decode_stored(&b).unwrap(), h);
}

// spec/wire.md §4 field 1: `[tid, signing_key]` names the signing key; it round-trips, is in the
// commit ID, and anything else in that place (another arity, a key of another case or length)
// is malformed
#[test]
fn second_signer_form_round_trips_spec_wire_4() {
    let h = Header { key: Some(osis_base::SignKey([7; 32])), ..sample_header() };
    let b = h.encode();
    assert_eq!(Header::decode(&b).unwrap(), h);
    assert_ne!(h.id(), sample_header().id());
    let Value::List(items) = header_value(&h) else { unreachable!() };
    let Value::List(signer) = &items[1] else { unreachable!("the second form is an array") };
    let mutate = |x: Value| {
        let mut it = items.clone();
        it[1] = x;
        Header::decode(&osis_base::encode(&Value::List(it))).unwrap_err()
    };
    let key = |case: u64, n: usize| Value::Enum(case, Some(Box::new(Value::Bytes(vec![7; n]))));
    for bad in [vec![signer[0].clone()], vec![signer[0].clone(), key(1, 32), key(1, 32)], vec![signer[0].clone(), key(2, 32)], vec![signer[0].clone(), key(1, 31)], vec![signer[0].clone(), Value::Bytes(vec![7; 32])]] {
        assert!(matches!(mutate(Value::List(bad)), Error::Malformed(_)));
    }
}

/// A header's value tree, to edit into malformed headers.
pub(crate) fn header_value(h: &Header) -> Value {
    osis_base::decode(&h.encode(), &osis_base::Limits::DEFAULT).unwrap()
}

// spec/wire.md §4: a field change changes the commit ID.
#[test]
fn id_covers_fields() {
    let h = sample_header();
    let mut h2 = h.clone();
    h2.blind[0] ^= 1;
    assert_ne!(h.id(), h2.id());
}

// spec/crypto.md §2: the signature is over the commit ID under the commit domain.
#[test]
fn sign_verify() {
    let h = sample_header();
    let k = SigningSecret::from_seed(&Secret32::from_bytes([3; 32]));
    let sigs = crate::Sigs::signed(&h.id(), &k);
    verify_signature(&h.id(), &sigs, &k.verifying_key()).unwrap();
    let mut h2 = h.clone();
    h2.ts = ts(1_000_001);
    assert!(matches!(verify_signature(&h2.id(), &sigs, &k.verifying_key()), Err(Error::BadSignature)));
}

// spec/versioning.md §2: an unknown (higher) format version parks; version 0 is malformed.
// spec/versioning.md §2 (park unknown), §2 (reject malformed)
#[test]
fn version_parks() {
    use osis_base::{Classified, ErrorClass};
    let mut v = header_value(&sample_header());
    if let Value::List(items) = &mut v {
        items[0] = Value::Int(2);
        items.push(Value::Int(0));
    }
    let e = Header::decode(&osis_base::encode(&v)).unwrap_err();
    assert!(matches!(e, Error::UnknownVersion(2)));
    assert_eq!(e.class(), ErrorClass::Parked);
    let mut v = header_value(&sample_header());
    if let Value::List(items) = &mut v {
        items[0] = Value::Int(0);
    }
    assert!(matches!(Header::decode(&osis_base::encode(&v)), Err(Error::Malformed(_))));
}

// spec/wire.md §1, §4: wrong arity, wrong types and out-of-range items are rejected.
// spec/versioning.md §2 (reject malformed)
#[test]
fn header_rejects_malformed() {
    let good = header_value(&sample_header());
    let Value::List(items) = good else { unreachable!() };
    let mutate = |i: usize, x: Value| {
        let mut it = items.clone();
        it[i] = x;
        Header::decode(&osis_base::encode(&Value::List(it))).unwrap_err()
    };
    assert!(matches!(mutate(1, Value::Bytes(vec![0; 14])), Error::Malformed(_)));
    assert!(matches!(mutate(3, Value::Int(6)), Error::Malformed(_)));
    assert!(matches!(mutate(5, Value::Int(2)), Error::Malformed(_)));
    assert!(matches!(mutate(6, Value::List(vec![Value::Int(1), Value::Int(2)])), Error::Malformed(_)));
    assert!(matches!(mutate(9, Value::List(vec![Value::Int(1), Value::Int(2)])), Error::Malformed(_)));
    assert!(matches!(mutate(10, Value::Bytes(vec![0; 15])), Error::Malformed(_)));
    let mut short = items.clone();
    short.pop();
    assert!(Header::decode(&osis_base::encode(&Value::List(short))).is_err());
    // an aspect's delta hash: one 32-byte string
    let Value::List(groups) = &items[7] else { unreachable!() };
    let Value::List(group) = &groups[0] else { unreachable!() };
    let groups_of = |gs: Vec<Vec<Value>>| Value::List(gs.into_iter().map(Value::List).collect());
    let hash = group[6].clone();
    for bad in [Value::Bytes(vec![0; 31]), Value::List(vec![hash])] {
        let mut g = group.clone();
        g[6] = bad;
        assert_eq!(osis_base::Classified::class(&mutate(7, groups_of(vec![g]))), osis_base::ErrorClass::BadInput);
    }
    // a write epoch of another shape, or a derivation list naming a thing twice or too long
    let Value::List(opt) = &group[1] else { unreachable!() };
    let Value::List(we) = &opt[0] else { unreachable!() };
    let Value::List(hops) = &we[1] else { unreachable!() };
    let with_hops = |hs: Vec<Value>| Value::List(vec![Value::List(vec![we[0].clone(), Value::List(hs)])]);
    let long = (0..=osis_base::format::MAX_CHAIN_DEPTH as u8).map(|i| Value::List(vec![Value::Bytes(t(i).as_bytes().to_vec()), Value::Bytes(vec![0; 16])])).collect();
    for bad in [Value::List(vec![Value::Int(1)]), Value::List(vec![Value::List(vec![Value::Int(1)])]), Value::List(vec![Value::List(vec![Value::Int(1), Value::Bytes(vec![0; 31])])]), with_hops(vec![hops[0].clone(), hops[0].clone()]), with_hops(long)] {
        let mut g = group.clone();
        g[1] = bad;
        assert_eq!(osis_base::Classified::class(&mutate(7, groups_of(vec![g]))), osis_base::ErrorClass::BadInput);
    }
    // a group of no aspect or of a partial one, or two groups of one thing
    assert!(matches!(mutate(7, groups_of(vec![group[..2].to_vec()])), Error::Malformed(_)));
    assert!(matches!(mutate(7, groups_of(vec![group[..7].to_vec()])), Error::Malformed(_)));
    let mut later = group.clone();
    later[2] = Value::Str("app:titles.0".into());
    assert!(matches!(mutate(7, groups_of(vec![group.clone(), later.clone()])), Error::Malformed(_)));
    // one group of the two aspects decodes; their order reversed does not
    let both = |a: &[Value], b: &[Value]| groups_of(vec![[a, &b[2..]].concat()]);
    let Value::List(items2) = header_value(&sample_header()) else { unreachable!() };
    let mut two = items2.clone();
    two[7] = both(group, &later);
    Header::decode(&osis_base::encode(&Value::List(two))).unwrap();
    assert!(matches!(mutate(7, both(&later, group)), Error::Malformed(_)));
}
