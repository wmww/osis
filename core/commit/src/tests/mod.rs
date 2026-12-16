//! Unit tests (spec/wire.md §4, spec/commits.md): header round trips here, one module per area.

mod build;
mod paths;
mod prop;
mod refusals;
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

// spec/wire.md §4 field 1: `[tid, signing_key]` names the signing key; it round-trips and is in the
// commit ID
#[test]
fn second_author_form_round_trips() {
    let h = Header { key: Some(osis_base::SignKey([7; 32])), ..sample_header() };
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

// spec/wire.md §4 `Group`: a write epoch is in the commit ID; a writer with none for a thing, or one
// no decoder takes, builds no commit
#[test]
fn write_epochs_are_signed_and_needed() {
    let h = sample_header();
    let mut other = h.clone();
    other.epochs[0].1.chain.clear();
    assert_ne!(other.id(), h.id());
    struct Epochs(Option<WriteEpoch>);
    impl Secrets for Epochs {
        fn dedup(&self, tid: &Tid) -> Option<Secret32> {
            verify::TestSecrets.dedup(tid)
        }
        fn write_epoch(&self, _: &Tid) -> Option<WriteEpoch> {
            self.0.clone()
        }
        fn role_epoch(&self, _: &Tid) -> Option<WriteEpoch> {
            self.0.clone()
        }
    }
    let bad = WriteEpoch { chain: vec![t(7); 2], ..h.epochs[0].1.clone() };
    for (epoch, why) in [(None, "no epoch to write a thing under"), (Some(bad), "write epoch derivation list")] {
        let built = build::content(1).build(&build::key(), &Epochs(epoch), &mut MemoryBlobs::default(), &mut build::rng());
        assert_eq!(built.unwrap_err(), Error::Build(why));
    }
    let built = build::content(2).build(&build::key(), &verify::TestSecrets, &mut MemoryBlobs::default(), &mut build::rng()).unwrap();
    assert_eq!(built.commit.header.epochs.len(), 2);
}
