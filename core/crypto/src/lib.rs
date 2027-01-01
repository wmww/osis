//! osis-crypto: suite 1 primitives and every derivation, seal and wrap of spec/crypto.md
//! (layouts: spec/wire.md §3, §5, §7, §11.2). Pure functions; randomness is injected
//! (`&mut dyn CryptoRng`), secrets are zeroized on drop and never printed.
//! Layer 1 (notes/architecture.md). Notes: notes/crypto.md.
#![forbid(unsafe_code)]

pub mod aead;
mod blob;
mod seals;
mod error;
pub mod kdf;
mod kem;
mod keys;
#[cfg(test)]
mod nist;
mod proofs;
mod public;
mod rng;
mod secret;
mod sign;
mod acting;

#[doc(hidden)]
pub use aead::{Opener, opener, sealed_in};
pub use blob::{BlobKey, OPEN_WRAP_LEN, SECTION_NONCE_LEN, WRAP_LEN, blob_id, blob_len, decrypt_blob, encrypt_blob, filler_wrap, open_section, open_wrap, pad, padme, read_open_wrap, reseal_section, seal_section, section_key, unpad, unwrap, unwrap_order, wrap};
pub use seals::{SealSlot, HISTORY_NONCE_LEN, told_len, make_seal, open_hidden, open_history, open_inner_author, open_seal, open_told, seal_hidden, seal_history, seal_inner_author, seal_told, sealed_bytes};
pub use error::Error;
pub use kem::{KEM_PUBLIC_LEN, KemPublicKey, KemSecret, MLKEM_CT_LEN, SEALED_OVERHEAD, open_sealed, seal};
pub use keys::{ActingSecret, DataKey, actor_of, dedup_secret, delta_hash, header_list_key, link_hash, link_tree_hash, piece_salt, roles_check};
pub use proofs::proof_digest;
pub use public::{public_key, public_record};
pub use rng::{NodeRng, OsRng, SeededRng};
pub use secret::Secret32;
pub use sign::{Domain, SIGNATURE_LEN, Signature, SigningSecret, VerifyingKey};
pub use acting::{Signatures, ActingSecrets};

pub use rand_core::{CryptoRng, Rng, TryCryptoRng, TryRng};
pub use zeroize::Zeroizing;

/// The only suite (spec/crypto.md §6): suite byte of wraps and links, suite of key records.
pub const SUITE_1: u8 = 1;
