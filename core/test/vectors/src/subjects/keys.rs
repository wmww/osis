//! `keys/`: actors' keys, data keys, key IDs and content hashes (spec/crypto.md §3, §5, spec/wire.md §6,
//! §7). Generated. ML-DSA-65 keys are FIPS 204 ones from the 32-byte seed derived
//! as stated.

use super::{case, generated_header, s32};
use crate::file::VecFile;
use crate::hex;
use osis_base::{Tid, encode};
use osis_crypto::*;

pub fn seed() -> VecFile {
    let seed = s32(0x05);
    let mut cases = Vec::new();
    let a = ActingSecret::from_seed(&seed);
    let (tid, derived) = (Tid::from_bytes([0x01; 24]), Tid::from_bytes([0x02; 24]));
    let d = a.derive(&derived);
    cases.push(
        case("acting key from a seed", "spec/crypto.md §3, spec/wire.md §3")
            .with("seed", hex(seed.expose()))
            .with("ml-dsa-65-public", hex(a.key().sign()))
            .with("kem-public", hex(a.key().kem()))
            .with("acting-key", hex(&encode(&a.key().to_value())))
            .with("id", hex(&a.id().0))
            .with("derived-thing", hex(derived.as_bytes()))
            .with("derived-key", hex(d.secret().expose())),
    );
    let k = DataKey::new(seed.clone());
    cases.push(
        case("data key", "spec/crypto.md §3")
            .with("key", hex(seed.expose()))
            .with("thing", hex(tid.as_bytes()))
            .with("roles-secret", hex(k.roles_secret().expose()))
            .with("check", hex(&k.check(&tid))),
    );
    cases.push(case("actor of a thing", "spec/crypto.md §3 Actor of").with("thing", hex(tid.as_bytes())).with("opener", hex(seed.expose())).with("of", hex(&actor_of(&tid, seed.expose()))));
    // key IDs (spec/wire.md §7): of a record, and of a derived key by its base
    let record = osis_schema::core_types::KeyRecord { suite: 1.into(), n: 2.into(), check: k.check(&tid), floor: 1.into(), base: None };
    let id = osis_keys::key_id(&tid, &record);
    cases.push(
        case("key ids", "spec/wire.md §7")
            .with("thing", hex(tid.as_bytes()))
            .with("record", hex(&encode(&osis_schema::Codec::to_value(&record))))
            .with("id", hex(&id.0))
            .with("derived-thing", hex(derived.as_bytes()))
            .with("base", hex(&a.id().0))
            .with("derived-check", hex(&d.check(&derived)))
            .with("derived-id", hex(&osis_keys::derived_id(&derived, &a.id(), &d.check(&derived)).0)),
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
