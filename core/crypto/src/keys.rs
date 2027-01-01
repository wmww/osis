//! Key derivations (spec/crypto.md §3) and keyed content hashes (§5).

use crate::kdf::{self, DEDUP, HEADER_LIST, kdf};
use crate::{KemSecret, Secret32, SigningSecret};
use osis_base::{ActingKey, ActingKeyId, Tid};
use std::fmt;
use std::sync::Arc;

/// One acting key of an actor with its seed (spec/crypto.md §3): what signs as the actor and opens what is sealed to it. Clones
/// share it.
#[derive(Clone)]
pub struct ActingSecret(Arc<ActingSecretParts>);

struct ActingSecretParts {
    seed: Secret32,
    sign: SigningSecret,
    kem: KemSecret,
    key: ActingKey,
    id: ActingKeyId,
}

impl ActingSecret {
    pub fn from_seed(seed: &Secret32) -> ActingSecret {
        let sign = SigningSecret::from_seed(&kdf(kdf::SIGN, seed.expose(), b""));
        let kem = KemSecret::derive(seed);
        let key = ActingKey::new(*sign.verifying_key().as_bytes(), *kem.public().as_bytes());
        ActingSecret(Arc::new(ActingSecretParts { seed: seed.clone(), sign, kem, id: key.id(), key }))
    }
    /// What the thing behind its actor keeps, sealed (spec/actors.md §7).
    pub fn seed(&self) -> &Secret32 {
        &self.0.seed
    }
    pub fn sign(&self) -> &SigningSecret {
        &self.0.sign
    }
    pub fn kem(&self) -> &KemSecret {
        &self.0.kem
    }
    /// Its public halves.
    pub fn key(&self) -> &ActingKey {
        &self.0.key
    }
    pub fn id(&self) -> ActingKeyId {
        self.0.id
    }
    /// Where this is an actor's acting key for read: the data key of `thing`, one minted with it
    /// (spec/keys.md §2).
    pub fn derive(&self, thing: &Tid) -> DataKey {
        DataKey::new(kdf(kdf::DATA_KEY, self.seed().expose(), thing.as_bytes()))
    }
}

impl fmt::Debug for ActingSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ActingSecret({:?})", self.0.id)
    }
}

/// A thing's data key (spec/keys.md §1). Zeroized on drop; `Debug` redacted.
#[derive(Clone, PartialEq, Eq)]
pub struct DataKey(Secret32);

impl DataKey {
    pub fn new(secret: Secret32) -> DataKey {
        DataKey(secret)
    }
    pub fn secret(&self) -> &Secret32 {
        &self.0
    }
    /// What its record knows it by, as a key of `thing` (`roles_check` of its roles secret).
    pub fn check(&self, thing: &Tid) -> [u8; 32] {
        roles_check(&self.roles_secret(), thing)
    }
    /// Opens the grants a unit carries, and no content (spec/sync-store.md §2 Wraps).
    pub fn roles_secret(&self) -> Secret32 {
        kdf(kdf::ROLES, self.secret().expose(), b"")
    }
}

/// The check of the key of `thing` whose roles secret is `roles`: whoever holds either tells by it.
pub fn roles_check(roles: &Secret32, thing: &Tid) -> [u8; 32] {
    *kdf(kdf::KEY_CHECK, roles.expose(), thing.as_bytes()).expose()
}

impl From<Secret32> for DataKey {
    fn from(s: Secret32) -> DataKey {
        DataKey::new(s)
    }
}

impl fmt::Debug for DataKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DataKey(..)")
    }
}

/// What the record of an actor of `thing` commits it with (spec/crypto.md §3 Actor of): nobody tells the thing by it, and who is shown the
/// random bytes `opener` tells that it is this one.
pub fn actor_of(thing: &Tid, opener: &[u8; 32]) -> [u8; 32] {
    *kdf(kdf::ACTOR_OF, opener, thing.as_bytes()).expose()
}

/// Dedup secret of a thing, `derive_key("osis v1 dedup", creation nonce)`.
pub fn dedup_secret(creation_nonce: &[u8; 32]) -> Secret32 {
    Secret32::from_bytes(blake3::derive_key(DEDUP, creation_nonce))
}

/// What keys the hashes of a header's linked lists (spec/wire.md §4 Inline or link), from the header's skeleton.
pub fn header_list_key(skeleton: &[u8]) -> Secret32 {
    Secret32::from_bytes(blake3::derive_key(HEADER_LIST, skeleton))
}

/// Delta hash `kdf("delta", dedup secret, delta bytes)` (spec/crypto.md §5).
pub fn delta_hash(dedup: &Secret32, delta: &[u8]) -> [u8; 32] {
    *kdf(kdf::DELTA, dedup.expose(), delta).expose()
}

/// Prefix salt of a piece (chunk, tree node, page, link page): the first 16 bytes of
/// `kdf("piece salt", d, blob key)`, `d` the key keying its content hashes (spec/crypto.md §5).
pub fn piece_salt(dedup: &Secret32, blob_key: &[u8; 32]) -> [u8; 16] {
    let mut s = [0; 16];
    s.copy_from_slice(&kdf(kdf::PIECE_SALT, dedup.expose(), blob_key).expose()[..16]);
    s
}

/// Link content hash of a chunk, page or link page: `kdf("link", d, bytes)` (spec/wire.md §6).
pub fn link_hash(dedup: &Secret32, bytes: &[u8]) -> [u8; 32] {
    *kdf(kdf::LINK, dedup.expose(), bytes).expose()
}

/// Link content hash of a tree node: `kdf("link tree", d, le64(level) || for each child:
/// hash || le64(len))`, `len` the plaintext length under the child (spec/wire.md §6).
pub fn link_tree_hash(dedup: &Secret32, level: u64, children: &[([u8; 32], u64)]) -> [u8; 32] {
    let mut input = Vec::with_capacity(8 + 40 * children.len());
    input.extend_from_slice(&level.to_le_bytes());
    for (h, len) in children {
        input.extend_from_slice(h);
        input.extend_from_slice(&len.to_le_bytes());
    }
    *kdf(kdf::LINK_TREE, dedup.expose(), &input).expose()
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec/crypto.md §3: what a key derives differs per purpose and per thing, and an actor's key is
    // named by both its halves
    #[test]
    fn derivations() {
        let (t1, t2) = (Tid::from_bytes([1; 24]), Tid::from_bytes([2; 24]));
        let seed = Secret32::from_bytes([5; 32]);
        let a = ActingSecret::from_seed(&seed);
        assert_eq!(a.kem().public(), KemSecret::derive(&seed).public());
        assert_eq!(*a.derive(&t1).secret().expose(), *kdf("data key", &[5; 32], &[1; 24]).expose());
        assert_ne!(a.derive(&t1), a.derive(&t2));
        let k = DataKey::new(seed);
        assert_ne!(k.check(&t1), k.check(&t2));
        assert_ne!(k.check(&t1), DataKey::new(Secret32::from_bytes([6; 32])).check(&t1));
        assert_eq!(a.id(), a.key().id());
        let other_kem = ActingKey::new(*a.sign().verifying_key().as_bytes(), [0; osis_base::KEM_KEY_LEN]);
        assert_ne!(a.id(), other_kem.id());
        assert_eq!(format!("{k:?}"), "DataKey(..)");
        assert!(!format!("{a:?}").contains("5, 5"));
    }

    // spec/wire.md §6: tree-node hashes cover the level and the children's hashes and lengths
    // in order.
    #[test]
    fn content_hashes() {
        let d = Secret32::from_bytes([7; 32]);
        let (a, b) = ((link_hash(&d, b"a"), 1), (link_hash(&d, b"b"), 1));
        assert_ne!(link_tree_hash(&d, 1, &[a, b]), link_tree_hash(&d, 1, &[b, a]));
        assert_ne!(link_tree_hash(&d, 1, &[a, b]), link_tree_hash(&d, 2, &[a, b]));
        assert_ne!(link_tree_hash(&d, 1, &[a, b]), link_tree_hash(&d, 1, &[(a.0, 2), (b.0, 0)]));
        assert_ne!(link_hash(&d, b"a"), delta_hash(&d, b"a"));
        assert_ne!(link_hash(&d, b"a"), link_hash(&Secret32::from_bytes([8; 32]), b"a"));
    }
}
