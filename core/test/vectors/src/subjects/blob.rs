//! `blob/`: clear prefixes and blobs (spec/wire.md §5, §6, spec/crypto.md §5). Generated.
//! `prefix.vec`: prefix fields → bytes, and rejections. `blobs.vec`: chunk, tree-node and page
//! blobs from fixed keys and salts, with link content hashes; a bad-padding rejection.

use super::{FixedRng, case, generated_header, s32};
use crate::file::{Record, VecFile};
use crate::hex;
use osis_base::{Link, Value, Time, encode};
use osis_crypto::{SUITE_1, aead, link_hash, link_tree_hash, pad};
use osis_blob::{Error, Prefix, frame, open, tree::node_plaintext};

const SPEC: &str = "spec/wire.md §5";

fn prefix_case(name: &str, p: &Prefix) -> Record {
    case(name, SPEC)
        .with("salt", hex(p.salt()))
        .with("expiry", p.expiry().map_or("none".to_string(), |t| t.0.to_string()))
        .with("class", (p.class() as u8).to_string())
        .with("prefix", hex(&p.to_bytes()))
}

fn reject(name: &str, bytes: &[u8], rule: &str) -> Record {
    let got = Prefix::parse(bytes);
    let want = match rule {
        "framing" => Error::UnknownFraming(bytes[0]),
        "prefix-short" => Error::Malformed("short prefix"),
        "prefix-class" => Error::Malformed("blob class"),
        _ => panic!("unknown rule {rule}"),
    };
    assert_eq!(got, Err(want), "{name}");
    let key = if rule == "framing" { "parked" } else { "reject" };
    case(name, SPEC).with("prefix", hex(bytes)).with(key, rule)
}

pub fn prefixes() -> VecFile {
    let salt = [0x21; 16];
    let base = Prefix::new(salt, None).unwrap();
    let mut cases = vec![prefix_case("no expiry", &base)];
    cases.push(prefix_case("expiry", &Prefix::new(salt, Some(Time(1_700_000_000_000))).unwrap()));
    cases.push(prefix_case("ephemeral class", &base.clone().with_class(osis_blob::Class::Ephemeral)));
    cases.push(prefix_case("relay-only class", &base.clone().with_class(osis_blob::Class::Relay)));
    let base = base.to_bytes();
    let mut b = base.clone();
    b[25] = 3;
    cases.push(reject("class 3", &b, "prefix-class"));
    cases.push(reject("truncated", &base[..20], "prefix-short"));
    let mut b = base;
    b[0] = 2;
    cases.push(reject("unknown framing version", &b, "framing"));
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
    // Bad padding: a valid AEAD over a plaintext without the 0x80 marker.
    let key = [0x2b; 32];
    let pb = p0.to_bytes();
    let mut blob = pb.clone();
    blob.extend(aead::seal(&key, &aead::ZERO_NONCE, &pb, &[1, 0, 0, 0]).unwrap());
    assert_eq!(open(&blob, &osis_crypto::Secret32::from_bytes(key)).map(|_| ()), Err(Error::Crypto(osis_crypto::Error::BadPadding)));
    cases.push(case("bad padding", SPEC).with("blob-key", hex(&key)).with("blob", hex(&blob)).with("reject", "padding"));
    VecFile { header: generated_header("blob", SPEC), cases }
}
