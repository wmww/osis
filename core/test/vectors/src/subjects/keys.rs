//! `keys/`: key actors, read keys, key IDs and content hashes (spec/crypto.md §3, §5, spec/wire.md §6,
//! §7). Generated. Ed25519 keys are RFC 8032 keys from the 32-byte seed shown
//! or derived as stated.

use super::{case, generated_header, s32};
use crate::file::VecFile;
use crate::hex;
use osis_base::{Tid, encode};
use osis_crypto::*;

pub fn seed() -> VecFile {
    let seed = s32(0x05);
    let mut cases = Vec::new();
    let a = KeyActor::from_seed(&seed);
    cases.push(
        case("key actor from a seed", "spec/crypto.md §3, spec/wire.md §3")
            .with("seed", hex(seed.expose()))
            .with("ed25519-public", hex(&a.keys().sign))
            .with("kem-public", hex(a.keys().kem()))
            .with("actor-keys", hex(&encode(&a.keys().to_value())))
            .with("id", hex(&a.id().0)),
    );
    let (tid, derived) = (Tid::from_bytes([0x01; 24]), Tid::from_bytes([0x02; 24]));
    let k = ReadKey::new(seed.clone());
    let d = k.derive(&derived);
    cases.push(
        case("read key", "spec/crypto.md §3")
            .with("key", hex(seed.expose()))
            .with("thing", hex(tid.as_bytes()))
            .with("sealing-key-public", hex(k.sealing_key().as_bytes()))
            .with("roles-secret", hex(k.roles_secret().expose()))
            .with("check", hex(&k.check(&tid)))
            .with("derived-thing", hex(derived.as_bytes()))
            .with("derived-key", hex(d.secret().expose())),
    );
    // key IDs (spec/wire.md §7): of a record, and of a derived key by its base
    let kem = osis_schema::core_types::KemKey::X25519MlKem768(k.sealing_key().as_bytes().to_vec());
    let record = osis_schema::core_types::KeyRecord { suite: 1, n: 2, check: k.check(&tid), kem, floor: 1, base: None };
    let id = osis_keys::key_id(&tid, &record);
    cases.push(
        case("key ids", "spec/wire.md §7")
            .with("thing", hex(tid.as_bytes()))
            .with("record", hex(&encode(&osis_schema::Codec::to_value(&record))))
            .with("id", hex(&id.0))
            .with("derived-thing", hex(derived.as_bytes()))
            .with("derived-check", hex(&d.check(&derived)))
            .with("derived-id", hex(&osis_keys::derived_id(&derived, &id, &d.check(&derived)).0)),
    );

    let d = s32(0x07);
    let (a, b) = (link_hash(&d, b"chunk a"), link_hash(&d, b"chunk b"));
    cases.push(case("delta hash", "spec/crypto.md §5").with("dedup", hex(d.expose())).with("delta", hex(b"delta")).with("hash", hex(&delta_hash(&d, b"delta"))));
    cases.push(
        case("link hashes", "spec/wire.md §6")
            .with("dedup", hex(d.expose()))
            .with("chunk-a", hex(b"chunk a"))
            .with("chunk-b", hex(b"chunk b"))
            .with("link-a", hex(&a))
            .with("link-b", hex(&b))
            .with("tree-level", "1")
            .with("tree-lens", "7,7")
            .with("tree-ab", hex(&link_tree_hash(&d, 1, &[(a, 7), (b, 7)]))),
    );
    VecFile { header: generated_header("keys", "spec/crypto.md §3"), cases }
}
