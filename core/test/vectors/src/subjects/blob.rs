//! `blob/`: clear prefixes and blobs (spec/wire.md §5, §6, spec/crypto.md §4). Generated.
//! `prefix.vec`: prefix fields → bytes. `blobs.vec`: chunk, tree-node and page blobs from fixed keys
//! and salts, with link content hashes.

use super::{FixedRng, case, generated_header, s32};
use crate::file::{Record, VecFile};
use crate::hex;
use osis_base::{Link, Value, Time, encode};
use osis_crypto::{SUITE_1, link_hash, link_tree_hash, pad};
use osis_blob::{Prefix, frame, open, tree::node_plaintext};

const SPEC: &str = "spec/wire.md §5";

fn prefix_case(name: &str, p: &Prefix) -> Record {
    case(name, SPEC)
        .with("salt", hex(p.salt()))
        .with("expiry", p.expiry().map_or("none".to_string(), |t| t.0.to_string()))
        .with("class", (p.class() as u8).to_string())
        .with("prefix", hex(&p.to_bytes()))
}

pub fn prefixes() -> VecFile {
    let salt = [0x21; 16];
    let base = Prefix::new(salt, None).unwrap();
    let mut cases = vec![prefix_case("no expiry", &base)];
    cases.push(prefix_case("expiry", &Prefix::new(salt, Some(Time(1_700_000_000_000))).unwrap()));
    cases.push(prefix_case("ephemeral class", &base.clone().with_class(osis_blob::Class::Ephemeral)));
    cases.push(prefix_case("relay-only class", &base.clone().with_class(osis_blob::Class::Relay)));
    VecFile { header: generated_header("blob", SPEC), cases }
}

fn blob_case(name: &str, spec: &str, prefix: &Prefix, plaintext: &[u8], key: [u8; 32], hash: [u8; 32]) -> (Record, Link) {
    let (k, blob) = frame(prefix, plaintext, &mut FixedRng::new(&[&key])).unwrap();
    assert_eq!(open(&blob, &k).unwrap().1, plaintext);
    let id = osis_blob::blob_id(&blob);
    let r = case(name, spec)
        .with("prefix", hex(&prefix.to_bytes()))
        .with("plaintext", hex(plaintext))
        .with("padded", hex(&pad(plaintext)))
        .with("blob-key", hex(&key))
        .with("blob", hex(&blob))
        .with("blob-id", hex(&id.0))
        .with("link-hash", hex(&hash));
    (r, Link { hash, blob: id, suite: SUITE_1, key, salt: *prefix.salt() })
}

pub fn blobs() -> VecFile {
    let dedup = s32(0x07);
    let mut cases = Vec::new();
    let salt = [0x27; 16];
    let p = Prefix::new(salt, Some(Time(1_800_000_000_000))).unwrap();
    let chunk = b"osis chunk bytes".to_vec();
    let (r, l1) = blob_case("chunk blob", "spec/wire.md §6", &p, &chunk, [0x28; 32], link_hash(&dedup, &chunk));
    cases.push(r.with("dedup", hex(dedup.expose())));
    // Tree node over that chunk, with its length.
    let node = node_plaintext(1, &[(l1, chunk.len() as u64)]).unwrap();
    let (r, _) = blob_case("tree node blob", "spec/wire.md §6", &p, &node, [0x29; 32], link_tree_hash(&dedup, 1, &[(l1.hash, chunk.len() as u64)]));
    cases.push(r.with("dedup", hex(dedup.expose())));
    // Page: the canonical array of its elements.
    let page = encode(&Value::List(vec![Value::Int(1), Value::Str("two".into())]));
    let p0 = Prefix::new(salt, None).unwrap();
    let (r, _) = blob_case("page blob", "spec/wire.md §6", &p0, &page, [0x2a; 32], link_hash(&dedup, &page));
    cases.push(r.with("dedup", hex(dedup.expose())));
    cases.push(case("commit blob", SPEC).with("pending", "osis-commit (CommitBlobPlaintext)"));
    VecFile { header: generated_header("blob", SPEC), cases }
}
