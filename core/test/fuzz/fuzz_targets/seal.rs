//! Seal and wrap openers (spec/wire.md §7, spec/keys.md §3, spec/crypto.md §4) on hostile bytes under fixed
//! keys, plus the `secrets.0` and `keys.0` value decoders: never panic.
#![no_main]

use libfuzzer_sys::fuzz_target;
use osis_base::{Actor, BlobId, KeyActorId, KeyId, Limits, Tid, decode};
use osis_crypto::{SealSlot, HISTORY_NONCE_LEN, KemSecret, Secret32, decrypt_blob, open_seal, open_history, open_public_seal, open_sealed, unpad, unwrap};
use osis_schema::core_types as ct;
use osis_schema::RawKey;

fuzz_target!(|data: &[u8]| {
    let kem = KemSecret::derive(&Secret32::from_bytes([1; 32]));
    let s = Secret32::from_bytes([2; 32]);
    let thing = Tid::from_bytes([3; 15]);
    let key = KeyId([6; 32]);
    let _ = open_sealed(&kem, b"ad", data);
    if let Some((nonce, sealed)) = data.split_first_chunk::<HISTORY_NONCE_LEN>() {
        let _ = open_history(&thing, &key, &s, nonce, 1, sealed);
    }
    let _ = unwrap(&s, &BlobId([5; 32]), data);
    let prefix = data.first().map_or(0, |b| usize::from(*b));
    let _ = decrypt_blob(data, prefix, &s);
    let _ = unpad(data);
    if let Ok(v) = decode(data, &Limits::DEFAULT) {
        let _ = open_public_seal(&v);
        let _ = open_seal(&SealSlot { thing: &thing, key: &key, actor: &Actor::Key(KeyActorId([4; 32])), to: &[] }, &[&kem], &v);
        let joint = [KeyId([4; 32]), KeyId([5; 32])];
        let _ = open_seal(&SealSlot { thing: &thing, key: &key, actor: &Actor::Thing(Tid::from_bytes([4; 15])), to: &joint }, &[&kem, &kem], &v);
        let _ = ct::SECRETS.decode(&v);
        let _ = ct::KEYS.decode(&v);
    }
});
