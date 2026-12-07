//! Key derivations (spec/crypto.md §3) and keyed content hashes (§6).

use crate::kdf::{self, DEDUP, kdf};
use crate::{KemSecret, Secret32, SigningSecret};
use osis_base::{Role, Tid};
use std::fmt;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// The signing key of a 32-byte seed, from `kdf("sign", seed)` (spec/crypto.md §3 Signing key).
pub fn signing_key(seed: &Secret32) -> SigningSecret {
    SigningSecret::from_seed(&kdf(kdf::SIGN, seed.expose(), b""))
}

/// A link key's role secret of its first epoch, `kdf("role <role>", seed)` of the link's seed
/// (spec/crypto.md §3: the one thing minted with a key whose secrets are not random).
pub fn link_key_role_secret(seed: &Secret32, role: Role) -> Secret32 {
    kdf(kdf::role_purpose(role), seed.expose(), b"")
}

/// A derived epoch's role secret `kdf("thing <role>", mint admin's secret, tid)`
/// (spec/crypto.md §4 Derived epochs).
pub fn thing_role_secret(base_secret: &Secret32, role: Role, tid: &Tid) -> Secret32 {
    kdf(kdf::thing_purpose(role), base_secret.expose(), tid.as_bytes())
}

/// A role's KEM key pair of one epoch, `kdf("kem", role secret)`.
pub fn role_kem(role_secret: &Secret32) -> KemSecret {
    KemSecret::derive(role_secret)
}

/// A role secret of one epoch held with its KEM key pair (`role_kem`), derived at its first use
/// and kept with it, and the claim keys asked of it lately (`claim_keys`): clones share them, so a
/// secret held is derived from once however often it opens. All zeroized when the last clone
/// goes; `Debug` redacted; equal by the secret.
#[derive(Clone)]
pub struct RoleSecret(Arc<Held>);

struct Held {
    secret: Secret32,
    kem: OnceLock<KemSecret>,
    claims: Mutex<HashMap<Tid, Asked>>,
}

/// One unit's claim keys by step key: of its last ask, and of the ask before.
#[derive(Default)]
struct Asked {
    now: HashMap<[u8; 32], Option<SigningSecret>>,
    before: HashMap<[u8; 32], Option<SigningSecret>>,
}

impl RoleSecret {
    pub fn new(secret: Secret32) -> RoleSecret {
        RoleSecret(Arc::new(Held { secret, kem: OnceLock::new(), claims: Mutex::default() }))
    }
    pub fn secret(&self) -> &Secret32 {
        &self.0.secret
    }
    /// Its KEM key pair.
    pub fn kem(&self) -> &KemSecret {
        self.0.kem.get_or_init(|| role_kem(&self.0.secret))
    }
    /// This holder's claim key at each of `step_keys` of unit `unit_tid` (`claim_key` with its
    /// X25519 key; none where the DH is non-contributory). Each is derived once while asked:
    /// a unit keeps those of its last two asks (units are never dropped: issues/claim-key-cache-outlives-unit.md).
    pub fn claim_keys(&self, unit_tid: &Tid, step_keys: &[[u8; 32]]) -> Vec<Option<SigningSecret>> {
        let mut claims = self.0.claims.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let a = claims.entry(*unit_tid).or_default();
        let mut now = HashMap::with_capacity(step_keys.len());
        let keys = step_keys
            .iter()
            .map(|sk| {
                let k = match a.now.remove(sk).or_else(|| a.before.remove(sk)).or_else(|| now.get(sk).cloned()) {
                    Some(k) => k,
                    None => crate::claim_key(self.kem().x25519(), sk, unit_tid, sk).ok(),
                };
                now.insert(*sk, k.clone());
                k
            })
            .collect();
        a.before = std::mem::replace(&mut a.now, now);
        keys
    }
}

impl std::ops::Deref for RoleSecret {
    type Target = Secret32;
    fn deref(&self) -> &Secret32 {
        &self.0.secret
    }
}

impl From<Secret32> for RoleSecret {
    fn from(s: Secret32) -> RoleSecret {
        RoleSecret::new(s)
    }
}

impl PartialEq for RoleSecret {
    fn eq(&self, other: &RoleSecret) -> bool {
        self.0.secret == other.0.secret
    }
}
impl Eq for RoleSecret {}

impl fmt::Debug for RoleSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RoleSecret(..)")
    }
}

/// Creation nonce of a link key, `kdf("creation nonce", seed, "")` (spec/wire.md §3).
pub fn creation_nonce(seed: &Secret32) -> [u8; 32] {
    *kdf(kdf::CREATION_NONCE, seed.expose(), b"").expose()
}

/// Dedup secret of a thing, `derive_key("osis v1 dedup", creation nonce)`.
pub fn dedup_secret(creation_nonce: &[u8; 32]) -> Secret32 {
    Secret32::from_bytes(blake3::derive_key(DEDUP, creation_nonce))
}

/// Delta hash `kdf("delta", dedup secret, delta bytes)` (spec/crypto.md §6).
pub fn delta_hash(dedup: &Secret32, delta: &[u8]) -> [u8; 32] {
    *kdf(kdf::DELTA, dedup.expose(), delta).expose()
}

/// Prefix salt of a piece (chunk, tree node, page, link page): the first 16 bytes of
/// `kdf("piece salt", d, blob key)`, `d` the key keying its content hashes (spec/crypto.md §6).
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
    use crate::KemPublicKey;

    // spec/crypto.md §3: a signing key and a link key's role secrets follow from the seed alone;
    // role secrets differ per role; derived secrets differ per tid and role.
    #[test]
    fn seed_and_thing() {
        let seed = Secret32::from_bytes([5; 32]);
        assert_eq!(signing_key(&seed).verifying_key(), SigningSecret::from_seed(&kdf("sign", &[5; 32], b"")).verifying_key());
        let r = [Role::Read, Role::Write, Role::Admin].map(|role| link_key_role_secret(&seed, role));
        assert!(r[0] != r[1] && r[1] != r[2] && r[0] != r[2]);
        assert_eq!(*r[0].expose(), *kdf("role read", &[5; 32], b"").expose());
        let sync = link_key_role_secret(&seed, Role::Sync);
        assert!(r.iter().all(|x| *x != sync));
        let (t1, t2) = (Tid::from_bytes([1; 15]), Tid::from_bytes([2; 15]));
        assert_ne!(thing_role_secret(&r[0], Role::Read, &t1), thing_role_secret(&r[0], Role::Read, &t2));
        assert_ne!(thing_role_secret(&r[0], Role::Read, &t1), thing_role_secret(&r[0], Role::Write, &t1));
        assert_eq!(*thing_role_secret(&r[0], Role::Read, &t1).expose(), *kdf("thing read", r[0].expose(), &[1u8; 15]).expose());
        assert_ne!(role_kem(&r[0]).public(), role_kem(&r[1]).public());
        assert_ne!(creation_nonce(&seed), *dedup_secret(&creation_nonce(&seed)).expose());
    }

    // spec/crypto.md §3: a held role secret's KEM key pair is `role_kem` of it, derived once
    // however many times it is asked, by every clone
    #[test]
    fn role_secret_derives_once() {
        let want = role_kem(&Secret32::from_bytes([3; 32])).public().clone();
        let s = RoleSecret::new(Secret32::from_bytes([3; 32]));
        let c = s.clone();
        let _ = osis_base::costs::take();
        let got: Vec<KemPublicKey> = [&s, &c, &s].map(|k| k.kem().public().clone()).into();
        let keygens: u64 = osis_base::costs::take().into_iter().filter(|c| c.0 == "kem: keygen").map(|c| c.2).sum();
        assert!(got.iter().all(|p| *p == want));
        assert_eq!(keygens, 1);
        assert_eq!(format!("{s:?}"), "RoleSecret(..)");
    }

    // spec/sync-store.md §3 Claim key: a held role secret's claim keys are `claim_key` of its
    // X25519 key, each derived once while asked: those of a unit's last two asks are kept, by
    // every clone, so two callers asking in turn derive nothing again; older ones are not kept
    #[test]
    fn role_secret_claim_keys_kept_while_asked() {
        let s = RoleSecret::new(Secret32::from_bytes([3; 32]));
        let c = s.clone();
        let (u, v) = (Tid::from_bytes([1; 15]), Tid::from_bytes([2; 15]));
        let step = |i: u8| crate::X25519Secret::from_secret(&Secret32::from_bytes([i; 32])).public();
        let (a, b, d) = ([step(4), step(5)], [step(5), step(6)], [step(7)]);
        let want = |u: &Tid, sk: &[u8; 32]| Some(crate::claim_key(s.kem().x25519(), sk, u, sk).unwrap().verifying_key());
        let _ = osis_base::costs::take();
        let derived = |k: &RoleSecret, u: &Tid, sks: &[[u8; 32]]| {
            let got = k.claim_keys(u, sks);
            let n: u64 = osis_base::costs::take().into_iter().filter(|c| c.0 == "claim: key").map(|c| c.2).sum();
            let ok = got.iter().zip(sks).all(|(g, sk)| g.as_ref().map(SigningSecret::verifying_key) == want(u, sk));
            let _ = osis_base::costs::take();
            assert!(ok && got.len() == sks.len());
            n
        };
        assert_eq!(derived(&s, &u, &a), 2);
        assert_eq!(derived(&c, &u, &b), 1, "the shared step key is kept, by a clone too");
        assert_eq!((derived(&s, &u, &a), derived(&c, &u, &b)), (0, 0), "two asks in turn");
        assert_eq!(derived(&s, &v, &a), 2, "per unit");
        assert_eq!(derived(&s, &u, &d), 1);
        assert_eq!(derived(&s, &u, &b), 0, "the ask before is kept");
        assert_eq!(derived(&s, &u, &a), 1, "an older one is not");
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
