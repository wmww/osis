//! The public (spec/crypto.md §3 The public): a freestanding actor like any, but that its seed is no secret. All of it is made here, and
//! `ActorId::PUBLIC` is its ID.

use crate::{ActingSecret, Secret32, kdf};
use osis_base::{ActorKind, ActorRecord, ActingKeySet};
use std::sync::OnceLock;

/// Its one key, which everybody holds.
pub fn public_key() -> &'static ActingSecret {
    static KEY: OnceLock<ActingSecret> = OnceLock::new();
    KEY.get_or_init(|| ActingSecret::from_seed(&Secret32::from_bytes(blake3::derive_key(kdf::PUBLIC, b""))))
}

/// Its record, which no node asks for.
pub fn public_record() -> &'static ActorRecord {
    static RECORD: OnceLock<ActorRecord> = OnceLock::new();
    RECORD.get_or_init(|| ActorRecord { keys: ActingKeySet::one(public_key().key().clone()), kind: ActorKind::Freestanding, nonce: [0; 32] })
}

#[cfg(test)]
mod tests {
    use super::*;

    // the ID stands in osis-base, which makes no keys
    #[test]
    fn its_id_is_its_records() {
        assert_eq!(public_record().id(), osis_base::ActorId::PUBLIC, "{:?}", public_record().id().as_bytes());
    }
}
