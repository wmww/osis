//! Key derivations (spec/crypto.md §3) and keyed content hashes (§5).

use crate::kdf::{self, DEDUP, kdf};
use crate::{KemPublicKey, KemSecret, Secret32, SigningSecret};
use osis_base::{ActorKeys, KeyActorId, Tid};
use std::fmt;
use std::sync::{Arc, OnceLock};

/// A key actor whose seed is held (spec/permissions.md §1.1): its signing and KEM key pairs.
#[derive(Clone)]
pub struct KeyActor {
    sign: SigningSecret,
    kem: Arc<KemSecret>,
    keys: ActorKeys,
    id: KeyActorId,
}

impl KeyActor {
    pub fn from_seed(seed: &Secret32) -> KeyActor {
        let sign = SigningSecret::from_seed(&kdf(kdf::SIGN, seed.expose(), b""));
        let kem = KemSecret::derive(seed);
        let keys = ActorKeys::new(*sign.verifying_key().as_bytes(), *kem.public().as_bytes());
        KeyActor { id: keys.id(), sign, kem: Arc::new(kem), keys }
    }
    pub fn sign(&self) -> &SigningSecret {
        &self.sign
    }
    pub fn kem(&self) -> &KemSecret {
        &self.kem
    }
    /// Its public keys, which grants to it hold.
    pub fn keys(&self) -> &ActorKeys {
        &self.keys
    }
    pub fn id(&self) -> KeyActorId {
        self.id
    }
}

impl fmt::Debug for KeyActor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "KeyActor({:?})", self.id)
    }
}

/// A thing's read key (spec/keys.md §1) held with its sealing key, derived at its first use and shared
/// by clones. Zeroized when the last clone goes; `Debug` redacted; equal by the key.
#[derive(Clone)]
pub struct ReadKey(Arc<(Secret32, OnceLock<KemSecret>)>);

impl ReadKey {
    pub fn new(secret: Secret32) -> ReadKey {
        ReadKey(Arc::new((secret, OnceLock::new())))
    }
    pub fn secret(&self) -> &Secret32 {
        &self.0.0
    }
    /// The KEM key pair other things' keys are sealed to its thing with: `kdf("actor kem", k)`'s.
    pub fn kem(&self) -> &KemSecret {
        self.0.1.get_or_init(|| KemSecret::derive(&kdf(kdf::ACTOR_KEM, self.secret().expose(), b"")))
    }
    pub fn sealing_key(&self) -> &KemPublicKey {
        self.kem().public()
    }
    /// What its record knows it by, as a key of `thing` (`roles_check` of its roles secret).
    pub fn check(&self, thing: &Tid) -> [u8; 32] {
        roles_check(&self.roles_secret(), thing)
    }
    /// Opens the grants a unit carries, and no content (spec/sync-store.md §2 Wraps).
    pub fn roles_secret(&self) -> Secret32 {
        kdf(kdf::ROLES, self.secret().expose(), b"")
    }
    /// The key of `thing`, minted with this key's thing, at this base (spec/keys.md §2).
    pub fn derive(&self, thing: &Tid) -> ReadKey {
        ReadKey::new(kdf(kdf::THING_READ, self.secret().expose(), thing.as_bytes()))
    }
}

/// The check of the key of `thing` whose roles secret is `roles`: whoever holds either tells by it.
pub fn roles_check(roles: &Secret32, thing: &Tid) -> [u8; 32] {
    *kdf(kdf::KEY_CHECK, roles.expose(), thing.as_bytes()).expose()
}

impl From<Secret32> for ReadKey {
    fn from(s: Secret32) -> ReadKey {
        ReadKey::new(s)
    }
}

impl PartialEq for ReadKey {
    fn eq(&self, other: &ReadKey) -> bool {
        self.secret() == other.secret()
    }
}

impl Eq for ReadKey {}

impl fmt::Debug for ReadKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ReadKey(..)")
    }
}

/// Dedup secret of a thing, `derive_key("osis v1 dedup", creation nonce)`.
pub fn dedup_secret(creation_nonce: &[u8; 32]) -> Secret32 {
    Secret32::from_bytes(blake3::derive_key(DEDUP, creation_nonce))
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

    fn read(b: u8) -> ReadKey {
        ReadKey::new(Secret32::from_bytes([b; 32]))
    }

    // spec/crypto.md §3: what a key derives differs per purpose and per thing, its KEM key pair is
    // made once for every clone, and a key actor is named by both its keys
    #[test]
    fn derivations() {
        let (t1, t2) = (Tid::from_bytes([1; 24]), Tid::from_bytes([2; 24]));
        let k = read(5);
        assert_eq!(*k.derive(&t1).secret().expose(), *kdf("thing read", &[5; 32], &[1; 24]).expose());
        assert_ne!(k.derive(&t1), k.derive(&t2));
        assert_ne!(k.check(&t1), k.check(&t2));
        assert_ne!(k.check(&t1), read(6).check(&t1));
        let _ = osis_base::costs::take();
        let c = k.clone();
        assert_eq!((k.sealing_key(), k.sealing_key()), (c.sealing_key(), c.sealing_key()));
        let keygens: u64 = osis_base::costs::take().into_iter().filter(|c| c.0 == "kem: keygen").map(|c| c.2).sum();
        assert_eq!(keygens, 1);
        // a key used as a seed elsewhere gives another pair: no read key is a key actor
        let seed = Secret32::from_bytes([5; 32]);
        let a = KeyActor::from_seed(&seed);
        assert_eq!(a.kem().public(), KemSecret::derive(&seed).public(), "from `kdf(\"kem\", seed)`");
        assert_ne!(a.kem().public(), k.sealing_key());
        assert_eq!(a.id(), a.keys().id());
        let other_kem = ActorKeys::new(*a.sign().verifying_key().as_bytes(), [0; osis_base::KEM_KEY_LEN]);
        assert_ne!(a.id(), other_kem.id());
        assert_eq!(format!("{k:?}"), "ReadKey(..)");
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
