//! Unit tests (spec/wire.md §4, spec/commits.md): header round trips here, one module per area.

mod build;
mod inner_author;
mod succession;
mod prop;
mod refusals;
mod review;
mod validate;
mod verify;

use crate::*;
use osis_base::{ActorId, ActingKeyId, Ak, CommitId, KeyId, SignedBy, Tid, Ts, Value, Time};
use osis_schema::{PurgeBy};

pub(crate) fn act(n: u8) -> ActorId {
    ActorId::from_bytes([n; 32])
}
pub(crate) fn t(n: u8) -> Tid {
    Tid::from_bytes([n; 24])
}

pub(crate) fn ts(wall: u64) -> Ts {
    Ts::make(Time(wall), 0).unwrap()
}

/// The test author's session nonce (spec/crdt.md §2.1).
pub(crate) const NONCE: [u8; 16] = [0x5e; 16];
pub(crate) const SESSION: Form = Form::Session(NONCE);

pub(crate) fn sample_header() -> Header {
    Header {
        by: SignedBy::new(act(1), [ActingKeyId([7; 32])]).unwrap(),
        kind: Kind::Content,
        ts: ts(1_000_000),
        form: SESSION,
        aspects: vec![AspectEntry {
            tid: t(3),
            ak: Ak::new("app:title.0").unwrap(),
            lo: 1,
            hi: 2,
            purge_by: PurgeBy::AuthorOrAdmin,
            purge_on_replace: false,
            expires: Some(2_000_000),
            hash: [9; 32],
            replaces: Some(CommitId([8; 32])),
            original_floor: 3,
        }],
        role: None,
        purge: vec![],
        undoes: Some(CommitId([4; 32])),
        list: None,
        links: Links::default(),
        ephemeral: None,
        inner_author: None,
        own_cover: false,
    }
}

// spec/wire.md §4: who signs by which keys, and the hash of who made it, are in the commit ID
#[test]
fn who_signs_is_in_the_id() {
    let mut ids = std::collections::BTreeSet::from([sample_header().id()]);
    let by = |t, ks: &[u8]| SignedBy::new(t, ks.iter().map(|k| ActingKeyId([*k; 32]))).unwrap();
    for h in [Header { by: by(act(2), &[7]), ..sample_header() }, Header { by: by(act(1), &[8]), ..sample_header() }, Header { by: by(act(1), &[8, 7]), ..sample_header() }, Header { inner_author: Some([1; 32]), ..sample_header() }] {
        assert_eq!(Header::decode(&h.encode()).unwrap(), h);
        assert!(ids.insert(h.id()));
    }
}

/// A header's value tree, to edit into malformed headers.
pub(crate) fn header_value(h: &Header) -> Value {
    osis_base::decode(&h.encode(), &osis_base::Limits::DEFAULT).unwrap()
}

// spec/crypto.md §2: the signatures are over the commit ID, and a verdict on them is of their bytes alone
#[test]
fn sign_verify() {
    let (h, by, keys) = (Header { by: build::key().by().clone(), ..sample_header() }, build::key(), build::keys());
    let mut rng = osis_crypto::SeededRng::from_u64(0);
    let sigs = crate::Sigs::signed(&h.id(), &by, None, &mut rng).unwrap();
    let signed = verify_signatures(&h, &h.id(), &sigs, &keys).unwrap();
    let h2 = Header { ts: ts(1_000_001), ..h.clone() };
    assert!(matches!(verify_signatures(&h2, &h2.id(), &sigs, &keys), Err(Error::BadSignature)));
    let again = crate::Sigs::signed(&h.id(), &by, None, &mut rng).unwrap();
    assert!(signed.covers(&h.id(), &sigs) && !signed.covers(&h2.id(), &sigs) && !signed.covers(&h.id(), &again));
}

// spec/wire.md §4 `Role`: its lists are in the commit ID, and round-trip
#[test]
fn what_a_role_commit_says_is_signed() {
    let base = refusals::role("roles.0");
    let c = |n| CommitId([n; 32]);
    let none = RoleHead::default;
    let says = [
        RoleHead { basis: vec![c(1), c(2)], ..none() },
        RoleHead { against: vec![c(1), c(2)], ..none() },
        RoleHead { supersedes: vec![KeyId([3; 32])], ..none() },
        RoleHead { beside: vec![c(1)], ..none() },
        RoleHead { basis: vec![c(1)], against: vec![c(1)], beside: vec![c(2)], ..none() },
        RoleHead { retains: vec![act(7), ActorId::PUBLIC], ..none() },
    ];
    let mut ids = std::collections::BTreeSet::from([base.id()]);
    for r in says {
        let h = Header { role: Some(r), ..base.clone() };
        assert_eq!(Header::decode(&h.encode()).unwrap(), h);
        assert!(ids.insert(h.id()));
    }
}
