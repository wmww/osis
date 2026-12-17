//! Unit tests (spec/wire.md §4, spec/commits.md): header round trips here, one module per area.

mod build;
mod paths;
mod prop;
mod refusals;
mod review;
mod validate;
mod verify;

use crate::*;
use osis_base::{Ak, CommitId, KeyActorId, KeyId, Tid, Ts, Value, Time};
use osis_crypto::{Secret32, SigningSecret};
use osis_schema::{PurgeBy};

pub(crate) fn t(n: u8) -> Tid {
    Tid::from_bytes([n; 15])
}

pub(crate) fn ts(wall: u64) -> Ts {
    Ts::make(Time(wall), 0).unwrap()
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
        blind: [5; 16],
        frontier: None,
        links: Links::default(),
        ephemeral: None,
        own_cover: false,
    }
}

// spec/wire.md §4 field 1: `[tid, key actor]` names the key actor that signs; it round-trips and is in the
// commit ID
#[test]
fn second_author_form_round_trips() {
    let h = Header { key: Some(KeyActorId([7; 32])), ..sample_header() };
    let b = h.encode();
    assert_eq!(Header::decode(&b).unwrap(), h);
    assert_ne!(h.id(), sample_header().id());
}

/// A header's value tree, to edit into malformed headers.
pub(crate) fn header_value(h: &Header) -> Value {
    osis_base::decode(&h.encode(), &osis_base::Limits::DEFAULT).unwrap()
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

// spec/wire.md §4 `Role`: a basis, the keys superseded and the ends are in the commit ID, and round-trip
#[test]
fn what_a_role_commit_says_is_signed() {
    let base = refusals::role("keys.0");
    let says = [(vec![CommitId([1; 32]), CommitId([2; 32])], vec![], vec![]), (vec![], vec![KeyId([3; 32])], vec![]), (vec![], vec![], vec![CommitId([1; 32])]), (vec![CommitId([1; 32])], vec![], vec![CommitId([2; 32])])].map(|(basis, supersedes, beside)| RoleHead { basis, supersedes, beside, ..RoleHead::default() });
    let ends = [RoleHead { ends: vec![t(7).into()], ..RoleHead::default() }, RoleHead { ends: vec![osis_base::KeyActorId([7; 32]).into()], ..RoleHead::default() }, RoleHead { closes: true, ..RoleHead::default() }, RoleHead { marks: vec![[1; 32], [2; 32]], ..RoleHead::default() }, RoleHead { opens: Some(crate::Opens { keys: None, secrets: vec![[1; 32]] }), ..RoleHead::default() }, RoleHead { opens: Some(crate::Opens { keys: Some(osis_base::ActorKeys::new([4; 32], [5; osis_base::KEM_KEY_LEN])), secrets: vec![[1; 32], [2; 32]] }), ..RoleHead::default() }];
    let mut ids = std::collections::BTreeSet::from([base.id()]);
    for r in says.into_iter().chain(ends) {
        let h = Header { role: Some(r), ..base.clone() };
        assert_eq!(Header::decode(&h.encode()).unwrap(), h);
        assert!(ids.insert(h.id()));
    }
}
