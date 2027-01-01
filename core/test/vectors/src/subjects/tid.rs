//! `tid/`: the records of things and of actors, and the IDs they hash to (spec/wire.md §3). Generated.

use super::generated_header;
use crate::file::{Record, VecFile};
use crate::hex;
use osis_base::{ActorId, ActorKind, ActorRecord, CreationRecord, Value, encode};

const SPEC: &str = "spec/wire.md §3";

/// Things' records, and what is none.
pub fn thing() -> VecFile {
    let (admin, nonce) = (ActorId::from_bytes([1; 32]), [2u8; 32]);
    let mut cases: Vec<Record> = [("thing", None), ("thing that expires", Some(1_700_000_000_000u64))]
        .into_iter()
        .map(|(name, expires)| {
            let rec = CreationRecord { admin, nonce, expires };
            let (bytes, tid) = (encode(&rec.to_value()), rec.tid());
            assert_eq!(osis_base::hash::hash(&bytes)[..24], tid.as_bytes()[..], "tid is BLAKE3 of the record");
            let r = Record::new().with("case", name).with("spec", SPEC).with("admin", hex(admin.as_bytes())).with("nonce", hex(&nonce));
            let r = match expires {
                Some(t) => r.with("expires", t.to_string()),
                None => r,
            };
            r.with("record", hex(&bytes)).with("tid", hex(tid.as_bytes())).with("text", tid.to_string()).with("uri", tid.to_uri())
        })
        .collect();
    let (a, n) = ((0, Value::bytes(admin.as_bytes())), (1, Value::bytes(&nonce)));
    for (name, fields) in [("no admin", vec![n.clone()]), ("no nonce", vec![a.clone()]), ("an unknown field", vec![a.clone(), n.clone(), (3, Value::Int(0))]), ("a tid for an admin", vec![(0, Value::Bytes(vec![1; 24])), n])] {
        let v = Value::Map(fields.into_iter().map(|(f, v)| (Value::Int(f), v)).collect());
        assert!(CreationRecord::from_value(&v).is_none(), "{name} must be rejected");
        cases.push(Record::new().with("case", name).with("spec", SPEC).with("record", hex(&encode(&v))).with("reject", "creation-fields"));
    }
    VecFile { header: generated_header("tid", SPEC), cases }
}

/// Records of actors, by the seeds of their first keys (admin, write, read, where each has its own): an owned one with one key,
/// one with three, and a link's, whose one seed gives the nonce too.
pub fn key() -> VecFile {
    use osis_base::ActingKeySet;
    let seed = |n: u8| osis_crypto::Secret32::from_bytes([n; 32]);
    let public = |n: u8| osis_crypto::ActingSecret::from_seed(&seed(n)).key().clone();
    let owned = |keys| ActorRecord { keys, kind: ActorKind::Owned { of: [7; 32] }, nonce: [4; 32] };
    let three = ActingKeySet { admin: public(3), write: Some(public(5)), read: Some(public(6)) };
    let link = osis_blob::ShareLink::actor(&seed(3)).1;
    let mut cases = Vec::new();
    for (name, seeds, rec) in [("an actor of one key", vec![3], owned(ActingKeySet::one(public(3)))), ("an actor of three keys", vec![3, 5, 6], owned(three)), ("a link's actor", vec![3], link)] {
        let id = rec.id();
        assert_eq!(ActorRecord::from_value(&rec.to_value()), Some(rec.clone()));
        let seeds = seeds.into_iter().map(|n| hex(seed(n).expose())).collect::<Vec<_>>().join(",");
        let case = Record::new().with("case", name).with("spec", SPEC).with("seeds", seeds).with("nonce", hex(&rec.nonce));
        let case = match rec.of() {
            Some(of) => case.with("of", hex(of)),
            None => case,
        };
        cases.push(case.with("record", hex(&encode(&rec.to_value()))).with("actor", hex(id.as_bytes())).with("text", id.to_string()));
    }
    VecFile { header: generated_header("tid", SPEC), cases }
}
