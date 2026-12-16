//! Commit decoders, and the one-delta commit other tests spoil (spec/wire.md §4).

use crate::tests::{SESSION, sample_header};
use crate::*;
use osis_base::{CommitId, Tid, Ts, Value};
use osis_crdt::{AnyView, Delta, Writer, create, encode_delta};
use osis_crypto::{Secret32, SigningSecret, delta_hash};

pub(crate) struct TestSecrets;

pub(crate) fn sec(tag: u8, tid: &Tid) -> Secret32 {
    let mut b = [tag; 32];
    b[..15].copy_from_slice(tid.as_bytes());
    Secret32::from_bytes(b)
}

impl Secrets for TestSecrets {
    fn dedup(&self, tid: &Tid) -> Option<Secret32> {
        Some(sec(0xd0, tid))
    }
    fn write_epoch(&self, tid: &Tid) -> Option<WriteEpoch> {
        Some(super::write_epoch(tid))
    }
    fn role_epoch(&self, tid: &Tid) -> Option<WriteEpoch> {
        Some(super::write_epoch(tid))
    }
}

/// A one-register delta by `author` at `ts`, counter `lo`.
pub(crate) fn register_delta(author: Tid, at: Ts, lo: u64, v: &str) -> Vec<u8> {
    let mut w = Writer::new(at, SESSION.own_source(author, CommitId([0; 32])), lo);
    let fragment = create(&mut w, &AnyView, &Value::Str(v.into())).unwrap();
    let d = Delta { nonce: [lo as u8; 16], fragment };
    encode_delta(&d, &writer_ctx(SESSION, Kind::Content, at, author, lo, lo + 1), None).unwrap()
}

/// A valid one-aspect content commit over a register delta, its blob and signing key.
pub(crate) fn one_commit() -> (CommitBlob, SigningSecret) {
    let key = SigningSecret::from_seed(&Secret32::from_bytes([0x41; 32]));
    let mut h = sample_header();
    let at = h.ts;
    let delta = register_delta(h.author, at, 1, "hello");
    h.aspects[0].hash = delta_hash(&sec(0xd0, &h.aspects[0].tid), &delta);
    let sigs = crate::Sigs::signed(&h.id(), &key);
    (CommitBlob { header: h, sigs, parts: vec![Part { ai: 0, delta }], keys: Default::default() }, key)
}

// spec/wire.md §4, spec/data-model.md §5: a header, commit blob or blob plaintext decodes only
// from its canonical bytes (one commit ID per header): every one-byte change of valid bytes is
// refused or is the canonical bytes of what it decodes to; widened heads, an indefinite array
// and trailing bytes are refused.
#[test]
fn commit_decoders_accept_only_canonical_bytes() {
    let (b, _) = one_commit();
    let secret = Secret32::from_bytes([7; 32]);
    let env = seal_commit(&b, &b.header, |_| 0, |_, _| Some((secret.clone(), vec![])), &[], &mut crate::tests::build::rng()).unwrap();
    type Decode<'a> = &'a dyn Fn(&[u8]) -> Option<Vec<u8>>;
    let canonical: [(&str, Vec<u8>, Decode); 3] = [
        ("header", b.header.encode(), &|x| Header::decode(x).ok().map(|h| h.encode())),
        ("blob", b.encode(), &|x| CommitBlob::decode(x).ok().map(|c| c.encode())),
        ("envelope", env.encode(), &|x| Envelope::decode(x).ok().map(|e| e.encode())),
    ];
    for (name, good, decode) in canonical {
        assert_eq!(decode(&good).as_ref(), Some(&good), "{name}");
        for i in 0..good.len() {
            let mut variants = vec![good[..i].to_vec(), [&good[..i], &[0u8][..], &good[i..]].concat()];
            for x in [0x01, 0x20, 0x80, 0xff] {
                let mut m = good.clone();
                m[i] ^= x;
                variants.push(m);
            }
            for m in variants {
                if let Some(again) = decode(&m) {
                    assert_eq!(again, m, "{name}: byte {i} changed, accepted, not canonical");
                }
            }
        }
        // the outer array head (5 or 17 items) widened to two bytes; as an indefinite array
        let n = good[0] & 31;
        let wide = [&[0x98, n][..], &good[1..]].concat();
        let indefinite = [&[0x9f][..], &good[1..], &[0xff][..]].concat();
        let trailing = [&good[..], &[0][..]].concat();
        for bad in [wide, indefinite, trailing] {
            assert_eq!(decode(&bad), None, "{name}");
        }
    }
}
