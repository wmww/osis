//! Seal and wrap openers (spec/wire.md §7, spec/keys.md §3, spec/crypto.md §4) on hostile bytes under fixed
//! keys, plus the decoders of what holds keys: never panic.
#![no_main]

use libfuzzer_sys::fuzz_target;
use osis_base::{ActorKeyId, BlobId, KeyId, Limits, Tid, decode};
use osis_crypto::{SealSlot, HISTORY_NONCE_LEN, KemSecret, Secret32, decrypt_blob, open_hidden, open_history, open_inner_author, open_public_seal, open_seal, open_sealed, unpad, unwrap};
use osis_schema::core_types as ct;
use osis_schema::RawKey;

fuzz_target!(|data: &[u8]| {
    let kem = KemSecret::derive(&Secret32::from_bytes([1; 32]));
    let s = Secret32::from_bytes([2; 32]);
    let thing = Tid::from_bytes([3; 24]);
    let key = KeyId([6; 32]);
    let _ = open_sealed(&kem, b"ad", data);
    if let Some((nonce, sealed)) = data.split_first_chunk::<HISTORY_NONCE_LEN>() {
        let _ = open_history(&thing, &key, &s, nonce, 1, sealed);
    }
    let _ = open_hidden(&thing, "seeds.0", &key, &s, data);
    let _ = open_inner_author(&[7; 32], &s, data);
    let _ = unwrap(&s, &BlobId([5; 32]), data);
    let prefix = data.first().map_or(0, |b| usize::from(*b));
    let _ = decrypt_blob(data, prefix, &s);
    let _ = unpad(data);
    if let Ok(v) = decode(data, &Limits::DEFAULT) {
        let _ = open_public_seal(&v);
        let (actor, joint) = (Tid::from_bytes([4; 24]), [ActorKeyId([4; 32]), ActorKeyId([5; 32])]);
        let slot = SealSlot { of: &thing, key: &key.0, actor: &actor, to: &joint };
        let _ = open_seal(&SealSlot { to: &joint[..1], ..slot }, &[&kem], &v);
        let _ = open_seal(&slot, &[&kem, &kem], &v);
        let _ = ct::SUCCESSION.decode(&v).map(|s| s.gives());
        let _ = <ct::Seeds as osis_schema::Codec>::from_value(&v);
        let _ = ct::SECRETS.decode(&v);
        let _ = ct::KEYS.decode(&v);
    }
});
