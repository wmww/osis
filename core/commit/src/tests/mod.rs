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

/// The epoch the test writer writes `tid` under: random, at n 1.
pub(crate) fn write_epoch(tid: &Tid) -> WriteEpoch {
    WriteEpoch { epoch: osis_crypto::Epoch::new(1, *verify::sec(0xe0, tid).expose()).unwrap(), chain: Vec::new() }
}

/// A write epoch's bytes: `[[1, 32 zero bytes], []]`.
pub(crate) const EPOCH_BYTES: [u8; 38] = {
    let mut b = [0; 38];
    (b[0], b[1], b[2], b[3], b[4], b[37]) = (0x82, 0x82, 0x01, 0x58, 0x20, 0x80);
    b
};

/// A header with the write epochs its kind and things call for (`write_epoch`): what a test
/// changing them validates.
pub(crate) trait Fitted {
    fn fitted(&self) -> Header;
}

impl Fitted for Header {
    fn fitted(&self) -> Header {
        let mut h = self.clone();
        let kind = h.kind;
        h.epochs = h.aspects.chunk_by(|a, b| a.tid == b.tid).filter(|g| crate::header::names_epoch(kind.is_role(), g)).filter_map(|g| g.first()).map(|a| (a.tid, write_epoch(&a.tid))).collect();
        h
    }
}

/// The test author's session nonce (spec/crdt.md §2.1).
pub(crate) const NONCE: [u8; 16] = [0x5e; 16];
pub(crate) const SESSION: Form = Form::Session(NONCE);

pub(crate) fn sample_header() -> Header {
    Header {
        author: t(1),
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
        epochs: vec![(t(3), WriteEpoch { epoch: osis_crypto::Epoch::new(2, [6; 32]).unwrap(), chain: vec![t(7)] })],
        purge: vec![],
        undoes: Some(CommitId([4; 32])),
        blind: [5; 16],
        frontier: None,
        links: Links::default(),
        ephemeral: None,
        own_cover: false,
    }
}

// spec/wire.md §4: a stored header (verified on arrival) reads back as `decode` reads it,
// without the canonical re-encode
#[test]
fn stored_header_reads_alike() {
    let h = sample_header();
    let b = h.encode();
    assert_eq!(Header::decode_stored(&b).unwrap(), Header::decode(&b).unwrap());
    assert_eq!(Header::decode_stored(&b).unwrap(), h);
}

// spec/wire.md §4 field 1: `[tid, signing_key]` names the signing key; it round-trips, is in the
// commit ID, and anything else in that place (another arity, a key of another case or length)
// is malformed
#[test]
fn second_author_form_round_trips() {
    let h = Header { key: Some(osis_base::SignKey([7; 32])), ..sample_header() };
    let b = h.encode();
    assert_eq!(Header::decode(&b).unwrap(), h);
    assert_ne!(h.id(), sample_header().id());
    let Value::List(items) = header_value(&h) else { unreachable!() };
    let Value::List(author) = &items[1] else { unreachable!("the second form is an array") };
    let mutate = |x: Value| {
        let mut it = items.clone();
        it[1] = x;
        Header::decode(&osis_base::encode(&Value::List(it))).unwrap_err()
    };
    let key = |case: u64, n: usize| Value::Enum(case, Some(Box::new(Value::Bytes(vec![7; n]))));
    for bad in [vec![author[0].clone()], vec![author[0].clone(), key(1, 32), key(1, 32)], vec![author[0].clone(), key(2, 32)], vec![author[0].clone(), key(1, 31)], vec![author[0].clone(), Value::Bytes(vec![7; 32])]] {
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
    // [tid, write epoch, ak, lo, hi, by, hash, replaces]
    let hash = group[6].clone();
    for bad in [Value::Bytes(vec![0; 31]), Value::List(vec![hash])] {
        let mut g = group.clone();
        g[6] = bad;
        assert_eq!(osis_base::Classified::class(&mutate(7, groups_of(vec![g]))), osis_base::ErrorClass::BadInput);
    }
    // a group of no aspect or of a partial one, without its write epoch, or two groups of one thing
    assert!(matches!(mutate(7, groups_of(vec![group[..2].to_vec()])), Error::Malformed(_)));
    assert!(matches!(mutate(7, groups_of(vec![group[..7].to_vec()])), Error::Malformed(_)));
    assert!(matches!(mutate(7, groups_of(vec![[&group[..1], &group[2..]].concat()])), Error::Malformed(_)));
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

// spec/wire.md §4 `Group`: a content commit's group names its thing's write epoch after its tid
// (round-trips, in the commit ID), a role commit's only where it holds a role-class part; a derivation list past
// `MAX_CHAIN_DEPTH`, repeating a thing or listing the group's own, an `n` past the int range, or
// a group missing or adding the epoch, is malformed. A writer with no epoch for a thing builds
// no content commit.
#[test]
fn write_epoch_in_its_group() {
    use osis_base::format::MAX_CHAIN_DEPTH;
    let h = sample_header();
    assert_eq!(Header::decode(&h.encode()).unwrap(), h);
    let mut other = h.clone();
    other.epochs[0].1.chain.clear();
    assert_ne!(other.id(), h.id());
    let at = |e: WriteEpoch| {
        let mut x = h.clone();
        x.epochs[0].1 = e;
        Header::decode(&x.encode())
    };
    let n = |n: u64, chain: Vec<Tid>| WriteEpoch { epoch: osis_crypto::Epoch::new(n, [6; 32]).unwrap(), chain };
    let deep: Vec<Tid> = (0..MAX_CHAIN_DEPTH as u8).map(|i| Tid::from_bytes([i + 100; 15])).collect();
    at(n(1, deep.clone())).unwrap();
    for (bad, what) in [(n(1, [deep, vec![t(99)]].concat()), "past MAX_CHAIN_DEPTH"), (n(1, vec![t(7), t(7)]), "a thing twice"), (n(1, vec![t(3)]), "the thing itself")] {
        assert!(matches!(at(bad), Err(Error::Malformed(_))), "{what}");
    }
    // `n` above 2^63 - 1: the epoch's bytes with n's head widened
    let good = h.encode();
    let mut x = h.clone();
    x.epochs[0].1.epoch = osis_crypto::Epoch::new(i64::MAX as u64, [6; 32]).unwrap();
    let max = x.encode();
    let at_n = max.windows(9).position(|w| w == [0x1b, 0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]).unwrap();
    let over = [&max[..at_n], &[0x1b, 0x80, 0, 0, 0, 0, 0, 0, 0], &max[at_n + 9..]].concat();
    let e = Header::decode(&over).unwrap_err();
    assert_eq!(osis_base::Classified::class(&e), osis_base::ErrorClass::BadInput, "{e:?}");
    // the same group read by a role commit (no role-class part), and a content group without it
    let mut role = h.clone();
    role.kind = Kind::Role;
    assert!(matches!(Header::decode(&role.encode()), Err(Error::Malformed(_))), "an epoch in a role commit's group of no role-class part");
    // a role commit's group of a role-class part names one, and is malformed without
    role.aspects.iter_mut().for_each(|a| a.ak = osis_base::Ak::new("keys.0").unwrap());
    role.aspects.dedup_by(|a, b| a.tid == b.tid);
    let role = role.fitted();
    assert!(!role.epochs.is_empty());
    assert_eq!(Header::decode(&role.encode()).unwrap(), role);
    let mut bare_role = role.clone();
    bare_role.epochs.clear();
    assert!(matches!(Header::decode(&bare_role.encode()), Err(Error::Malformed(_))), "a role-class group without one");
    let mut bare = h.clone();
    bare.epochs.clear();
    assert!(matches!(Header::decode(&bare.encode()), Err(Error::Malformed(_))), "a content group without one");
    assert!(good.len() > bare.encode().len());

    struct NoEpoch;
    impl Secrets for NoEpoch {
        fn dedup(&self, tid: &Tid) -> Option<Secret32> {
            verify::TestSecrets.dedup(tid)
        }
        fn write_epoch(&self, _: &Tid) -> Option<WriteEpoch> {
            None
        }
        fn role_epoch(&self, _: &Tid) -> Option<WriteEpoch> {
            None
        }
    }
    let built = build::content(1).build(&build::key(), &NoEpoch, &mut MemoryBlobs::default(), &mut build::rng());
    assert!(matches!(built, Err(Error::Build("no epoch to write a thing under"))));
    let built = build::content(2).build(&build::key(), &verify::TestSecrets, &mut MemoryBlobs::default(), &mut build::rng()).unwrap();
    assert_eq!(built.commit.header.epochs.len(), 2);
}
