//! `tid/`: creation records and tids (spec/wire.md §3, spec/data-model.md §1). Generated.

use super::generated_header;
use crate::file::{Record, VecFile};
use crate::hex;
use osis_base::{CreationRecord, Tid, Value, encode};
use std::collections::BTreeMap;

const SPEC: &str = "spec/wire.md §3";

/// Thing records and the field rejections. An actor's need osis-crypto
/// (`tid/key.vec`).
pub fn thing() -> VecFile {
    let admin = Tid::from_bytes([1; 24]);
    let nonce = [2u8; 32];
    // a thing that expires: field 5, in the tid
    let mut cases: Vec<Record> = [("thing", None), ("thing that expires", Some(1_700_000_000_000u64))]
        .into_iter()
        .map(|(name, expires)| {
            let rec = CreationRecord { expires, ..CreationRecord::with_admin(admin, nonce) };
            let bytes = encode(&rec.to_value());
            let tid = rec.tid();
            assert_eq!(osis_base::hash::hash(&bytes)[..24], tid.as_bytes()[..], "tid is BLAKE3 of the record");
            let r = Record::new().with("case", name).with("spec", SPEC).with("admin", hex(admin.as_bytes())).with("nonce", hex(&nonce));
            let r = match expires {
                Some(t) => r.with("expires", t.to_string()),
                None => r,
            };
            r.with("record", hex(&bytes)).with("tid", hex(tid.as_bytes())).with("text", tid.to_string()).with("uri", tid.to_uri())
        })
        .collect();
    // Field numbers of spec/wire.md §3: 0 admin, 1 keys, 2 nonce, 3 expires.
    let key = |n: u8| osis_base::ActorKey::new([n; osis_base::SIGN_KEY_LEN], [n; osis_base::KEM_KEY_LEN]).to_value();
    let set = |keys: Vec<(i64, Value)>| Value::Map(keys.into_iter().map(|(f, k)| (Value::Int(f), k)).collect());
    let of = |keys: Value| BTreeMap::from([(Value::Int(1), keys), (Value::Int(2), Value::Bytes(nonce.to_vec())), (Value::Int(4), Value::Bytes(vec![7; 32]))]);
    let mut keyed_expiry = of(set(vec![(0, key(3))]));
    keyed_expiry.insert(Value::Int(3), Value::Int(1));
    let both = BTreeMap::from([
        (Value::Int(0), Value::Weak(admin)),
        (Value::Int(1), set(vec![(0, key(3))])),
        (Value::Int(2), Value::Bytes(nonce.to_vec())),
    ]);
    let neither = BTreeMap::from([(Value::Int(2), Value::Bytes(nonce.to_vec()))]);
    let extra = BTreeMap::from([(Value::Int(0), Value::Weak(admin)), (Value::Int(2), Value::Bytes(nonce.to_vec())), (Value::Int(6), Value::Weak(admin))]);
    for (name, m) in [("both admin and key", both), ("neither admin nor key", neither), ("an unknown field", extra), ("expires beside keys", keyed_expiry), ("a key twice", of(set(vec![(0, key(3)), (2, key(3))]))), ("a short commitment", BTreeMap::from([(Value::Int(1), set(vec![(0, key(3))])), (Value::Int(2), Value::Bytes(nonce.to_vec())), (Value::Int(4), Value::Bytes(vec![7; 31]))])), ("no admin key", of(set(vec![(1, key(3))])))] {
        let v = Value::Map(m.into_iter().collect());
        assert!(CreationRecord::from_value(&v).is_none(), "{name} must be rejected");
        cases.push(Record::new().with("case", name).with("spec", SPEC).with("record", hex(&encode(&v))).with("reject", "creation-fields"));
    }
    VecFile { header: generated_header("tid", SPEC), cases }
}

/// Records of actors, by the seeds of their first keys (admin, write, read, where each has its own): with one key, with three,
/// and a link's, whose one seed gives the nonce too.
pub fn key() -> VecFile {
    use osis_base::LevelKeys;
    let seed = |n: u8| osis_crypto::Secret32::from_bytes([n; 32]);
    let public = |n: u8| osis_crypto::ActorSecret::from_seed(&seed(n)).key().clone();
    let one = CreationRecord::actor(LevelKeys::one(public(3)), Some([7; 32]), [4; 32]);
    let three = CreationRecord::actor(LevelKeys { admin: public(3), write: Some(public(5)), read: Some(public(6)) }, Some([7; 32]), [4; 32]);
    let link = osis_blob::ShareLink::actor(&seed(3)).1;
    let mut cases = Vec::new();
    for (name, seeds, rec) in [("an actor of one key", vec![3], one), ("an actor of three keys", vec![3, 5, 6], three), ("a link's actor", vec![3], link)] {
        let bytes = encode(&rec.to_value());
        let tid = rec.tid();
        assert_eq!(CreationRecord::from_value(&rec.to_value()), Some(rec.clone()));
        let seeds = seeds.into_iter().map(|n| hex(seed(n).expose())).collect::<Vec<_>>().join(",");
        let case = Record::new().with("case", name).with("spec", SPEC).with("seeds", seeds).with("nonce", hex(rec.nonce()));
        let case = match rec.of() {
            Some(of) => case.with("of", hex(of)),
            None => case,
        };
        // (what names its first set of keys: spec/actors.md §2)
        let case = case.with("first-set", hex(&osis_base::CommitId::first_set(&tid).0));
        cases.push(case.with("record", hex(&bytes)).with("tid", hex(tid.as_bytes())).with("text", tid.to_string()).with("uri", tid.to_uri()));
    }
    VecFile { header: generated_header("tid", SPEC), cases }
}
