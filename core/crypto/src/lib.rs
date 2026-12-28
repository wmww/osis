//! osis-crypto: suite 1 primitives and every derivation, box and wrap of spec/crypto.md
//! (layouts: spec/wire.md §3, §5, §7, §11.2). Pure functions; randomness is injected
//! (`&mut dyn CryptoRngCore`), secrets are zeroized on drop and never printed.
//! Layer 1 (notes/architecture.md). Notes: notes/crypto.md.
#![forbid(unsafe_code)]

pub mod aead;
mod blob;
mod boxes;
mod error;
pub mod kdf;
mod kem;
mod keys;
mod proofs;
mod rng;
mod secret;
mod sign;

#[doc(hidden)]
pub use aead::{Opener, opener, sealed_in};
pub use blob::{BlobKey, OPEN_WRAP_LEN, SECTION_NONCE_LEN, WRAP_LEN, blob_id, blob_len, decrypt_blob, encrypt_blob, filler_wrap, open_path_entry, open_section, open_wrap, pad, padme, read_open_wrap, reseal_section, seal_path_entry, seal_section, section_key, unpad, unwrap, unwrap_order, wrap};
pub use boxes::{BoxSlot, HISTORY_NONCE_LEN, open_box, open_history, open_public_box, public_box, seal_box, seal_history, sealed_bytes};
pub use error::Error;
pub use kem::{KEM_PUBLIC_LEN, KemPublicKey, KemSecret, MLKEM_CT_LEN, SEALED_OVERHEAD, open_sealed, seal};
pub use keys::{KeyActor, ReadKey, dedup_secret, delta_hash, link_hash, link_tree_hash, piece_salt, roles_check};
pub use proofs::proof_digest;
pub use rng::{NodeRng, SeededRng};
pub use secret::Secret32;
pub use sign::{Domain, Signature, SigningSecret, VerifyingKey};

pub use rand_core::OsRng;
pub use rand_core::{CryptoRng, CryptoRngCore, Error as RngError, RngCore};
pub use zeroize::Zeroizing;

/// The only suite (spec/crypto.md §6): suite byte of wraps and links, suite of key records.
pub const SUITE_1: u8 = 1;

/// Agility enum case of every suite 1 key, signature and sealed box (spec/wire.md §3).
const CASE_1: u64 = 1;

fn agility_value(bytes: &[u8]) -> osis_base::Value {
    osis_base::Value::Enum(CASE_1, Some(Box::new(osis_base::Value::Bytes(bytes.to_vec()))))
}
