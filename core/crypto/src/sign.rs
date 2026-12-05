//! Ed25519 with strict verification over `domain || digest` (spec/crypto.md §1, §2).
//! No batch verification: single verification is the only one, so the two trivially agree.

use crate::kdf;
use crate::{Error, Secret32, agility_bytes, agility_value};
use curve25519_dalek::Scalar;
use curve25519_dalek::constants::ED25519_BASEPOINT_TABLE;
use ed25519_dalek::Sha512;
use ed25519_dalek::hazmat::{ExpandedSecretKey, raw_sign};
use osis_base::format::TID_LEN;
use osis_base::{Tid, Value};
use std::fmt;
use zeroize::Zeroizing;

/// Signature domains, one per signed object (spec/crypto.md §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Domain {
    Commit,
    SyncOpen,
    Stamp,
    Deposit,
    Delete,
    /// An actor's proof on a connection (spec/sync-opens.md §2, spec/wire.md §11.2).
    ConnectionProof,
    /// A stamp or deposit signature of an entry deletes are judged by: a role commit or a
    /// request (spec/sync-store.md §6, storage caps).
    RoleEntry,
    /// A claim block's signature by the sync key it is bound to (spec/wire.md §5).
    ClaimBlock,
}

impl Domain {
    pub const ALL: [Domain; 8] = [
        Domain::Commit,
        Domain::SyncOpen,
        Domain::Stamp,
        Domain::Deposit,
        Domain::Delete,
        Domain::ConnectionProof,
        Domain::RoleEntry,
        Domain::ClaimBlock,
    ];
    pub const fn as_str(self) -> &'static str {
        match self {
            Domain::Commit => "osis v1 commit",
            Domain::SyncOpen => "osis v1 sync open",
            Domain::Stamp => "osis v1 stamp",
            Domain::Deposit => "osis v1 deposit",
            Domain::Delete => "osis v1 delete",
            Domain::ConnectionProof => "osis v1 connection proof",
            Domain::RoleEntry => "osis v1 role entry",
            Domain::ClaimBlock => "osis v1 claim block",
        }
    }
    /// The `osis_base::costs` count a verification in this domain adds to.
    pub const fn verify_cost(self) -> &'static str {
        match self {
            Domain::Commit => "verify: commit",
            Domain::SyncOpen => "verify: sync open",
            Domain::Stamp => "verify: stamp",
            Domain::Deposit => "verify: deposit",
            Domain::Delete => "verify: delete",
            Domain::ConnectionProof => "verify: connection proof",
            Domain::RoleEntry => "verify: role entry",
            Domain::ClaimBlock => "verify: claim block",
        }
    }
    fn message(self, digest: &[u8; 32]) -> Vec<u8> {
        let mut m = Vec::with_capacity(self.as_str().len() + 32);
        m.extend_from_slice(self.as_str().as_bytes());
        m.extend_from_slice(digest);
        m
    }
}

/// Ed25519 private key: the RFC 8032 scalar and nonce prefix with its public key, from a 32-byte
/// seed or additively derived from another (`derive`). Zeroized on drop; `Debug` redacted.
pub struct SigningSecret {
    esk: ExpandedSecretKey,
    vk: ed25519_dalek::VerifyingKey,
}

impl Clone for SigningSecret {
    fn clone(&self) -> SigningSecret {
        SigningSecret { esk: ExpandedSecretKey { scalar: self.esk.scalar, hash_prefix: self.esk.hash_prefix }, vk: self.vk }
    }
}

impl SigningSecret {
    /// RFC 8032 key from its 32-byte seed (spec/wire.md §8: role keys are seeded by a kdf output).
    pub fn from_seed(seed: &Secret32) -> SigningSecret {
        let esk = ExpandedSecretKey::from(seed.expose());
        let vk = ed25519_dalek::VerifyingKey::from(&esk);
        SigningSecret { esk, vk }
    }

    /// The key of a derived epoch of thing `tid` under `salt` (spec/crypto.md §4 Derived epochs,
    /// Write and delete keys): scalar a + t mod ℓ, public key A + t·B (`VerifyingKey::derive`),
    /// nonce prefix `kdf("key nonce", p, tid || salt)`, p this key's prefix.
    ///
    /// Invariant: parent and child never sign with one nonce. RFC 8032's nonce is
    /// H(prefix || message); were the prefix shared, one message signed by both would give one R
    /// under two scalars a and a + t with t public, and the two signatures would give a away. Each
    /// derived key's prefix is its own kdf output, so its nonces are unrelated to its parent's.
    pub fn derive(&self, tid: &Tid, salt: &[u8; 16]) -> Result<SigningSecret, Error> {
        let t = tweak(self.vk.as_bytes(), tid, salt);
        let esk = ExpandedSecretKey { scalar: self.esk.scalar + t, hash_prefix: *kdf::kdf(kdf::KEY_NONCE, &self.esk.hash_prefix, &tid_salt(tid, salt)).expose() };
        let vk = ed25519_dalek::VerifyingKey::from(&esk);
        if vk.is_weak() {
            return Err(Error::BadKey);
        }
        Ok(SigningSecret { esk, vk })
    }

    pub fn verifying_key(&self) -> VerifyingKey {
        VerifyingKey(self.vk)
    }
    /// Signs `domain || digest`.
    pub fn sign(&self, domain: Domain, digest: &[u8; 32]) -> Signature {
        osis_base::costs::count("sign", 1);
        Signature(raw_sign::<Sha512>(&self.esk, &domain.message(digest), &self.vk).to_bytes())
    }
}

/// `tid || salt`, a derived epoch's kdf input (spec/crypto.md §4 Derived epochs).
pub(crate) fn tid_salt(tid: &Tid, salt: &[u8; 16]) -> Vec<u8> {
    let mut x = Vec::with_capacity(TID_LEN + 16);
    x.extend_from_slice(tid.as_bytes());
    x.extend_from_slice(salt);
    x
}

/// The tweak t = `kdf("key tweak", A, tid || salt)` read as 64 XOF bytes, little-endian, mod ℓ.
fn tweak(a: &[u8; 32], tid: &Tid, salt: &[u8; 16]) -> Scalar {
    let mut wide = Zeroizing::new([0u8; 64]);
    kdf::kdf_xof(kdf::KEY_TWEAK, a, &tid_salt(tid, salt), &mut wide[..]);
    Scalar::from_bytes_mod_order_wide(&wide)
}

impl fmt::Debug for SigningSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SigningSecret({:?})", self.verifying_key())
    }
}

/// Ed25519 public key, canonically encoded and not of small order: its bytes and the
/// decompressed point, so it is parsed once, where it is decoded. The agility enum `signing_key`
/// case 1 (spec/wire.md §3). Ordered and hashed by its bytes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct VerifyingKey(pub(crate) ed25519_dalek::VerifyingKey);

impl VerifyingKey {
    /// Rejects non-canonical encodings and small-order points (spec/crypto.md §1).
    pub fn from_bytes(b: &[u8; 32]) -> Result<VerifyingKey, Error> {
        if !canonical_y(b) {
            return Err(Error::BadKey);
        }
        let k = ed25519_dalek::VerifyingKey::from_bytes(b).map_err(|_| Error::BadKey)?;
        if k.is_weak() {
            return Err(Error::BadKey);
        }
        Ok(VerifyingKey(k))
    }
    pub fn from_slice(b: &[u8]) -> Result<VerifyingKey, Error> {
        VerifyingKey::from_bytes(b.try_into().map_err(|_| Error::BadKey)?)
    }
    pub fn to_bytes(&self) -> [u8; 32] {
        self.0.to_bytes()
    }
    /// The public key of `SigningSecret::derive` of this key's secret: A + t·B. Whoever holds
    /// this key computes it (spec/crypto.md §4 Derived epochs).
    pub fn derive(&self, tid: &Tid, salt: &[u8; 16]) -> Result<VerifyingKey, Error> {
        let p = self.0.to_edwards() + &tweak(self.as_bytes(), tid, salt) * ED25519_BASEPOINT_TABLE;
        let k = ed25519_dalek::VerifyingKey::from(p);
        if k.is_weak() {
            return Err(Error::BadKey);
        }
        Ok(VerifyingKey(k))
    }
    pub fn as_bytes(&self) -> &[u8; 32] {
        self.0.as_bytes()
    }
    /// Strict verification of `sig` over `domain || digest`.
    pub fn verify(&self, domain: Domain, digest: &[u8; 32], sig: &Signature) -> Result<(), Error> {
        osis_base::costs::count(domain.verify_cost(), 1);
        let s = ed25519_dalek::Signature::from_bytes(&sig.0);
        self.0.verify_strict(&domain.message(digest), &s).map_err(|_| Error::BadSignature)
    }
    /// `1617([1, h'pk'])`.
    pub fn to_value(&self) -> Value {
        agility_value(&self.to_bytes())
    }
}

/// Whether `b` encodes its y below p = 2^255 - 19 (the sign bit aside). That is all of
/// canonical a decompressible point needs: the only points with x = 0, whose sign bit is free,
/// are of small order.
fn canonical_y(b: &[u8; 32]) -> bool {
    let [lo, mid @ .., hi] = b;
    *hi & 0x7f != 0x7f || mid.iter().any(|x| *x != 0xff) || *lo < 0xed
}

impl std::hash::Hash for VerifyingKey {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.as_bytes().hash(h);
    }
}
impl PartialOrd for VerifyingKey {
    fn partial_cmp(&self, other: &VerifyingKey) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for VerifyingKey {
    fn cmp(&self, other: &VerifyingKey) -> std::cmp::Ordering {
        self.as_bytes().cmp(other.as_bytes())
    }
}

impl fmt::Debug for VerifyingKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "VerifyingKey(")?;
        for b in self.0.as_bytes().iter().take(8) {
            write!(f, "{b:02x}")?;
        }
        write!(f, "..)")
    }
}

/// Raw 64-byte Ed25519 signature; the agility enum `signature` case 1 (spec/wire.md §3).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Signature(pub [u8; 64]);

impl Signature {
    pub fn from_slice(b: &[u8]) -> Result<Signature, Error> {
        Ok(Signature(b.try_into().map_err(|_| Error::Malformed("signature length"))?))
    }
    pub fn to_value(&self) -> Value {
        agility_value(&self.0)
    }
    pub fn from_value(v: &Value) -> Result<Signature, Error> {
        Signature::from_slice(agility_bytes(v, 64)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osis_base::Classified;

    fn hex<const N: usize>(s: &str) -> [u8; N] {
        osis_base::hex::decode(s).unwrap().try_into().unwrap()
    }

    // spec/crypto.md §1: Ed25519 is RFC 8032 (its section 7.1, test 1: empty message).
    #[test]
    fn rfc8032_known_answer() {
        let seed: [u8; 32] = hex("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60");
        let sk = SigningSecret::from_seed(&Secret32::from_bytes(seed));
        let pk: [u8; 32] = hex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
        assert_eq!(sk.verifying_key().to_bytes(), pk);
        let sig: [u8; 64] = hex(concat!(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155",
            "5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
        ));
        assert_eq!(raw_sign::<Sha512>(&sk.esk, b"", &sk.vk).to_bytes(), sig);
    }

    // spec/crypto.md §2: a signature verifies under its own domain only.
    #[test]
    fn domain_separation() {
        let sk = SigningSecret::from_seed(&Secret32::from_bytes([5; 32]));
        let pk = sk.verifying_key();
        let digest = [9u8; 32];
        for d in Domain::ALL {
            let sig = sk.sign(d, &digest);
            for e in Domain::ALL {
                assert_eq!(pk.verify(e, &digest, &sig).is_ok(), d == e, "{d:?} {e:?}");
            }
            assert_eq!(pk.verify(d, &[8; 32], &sig), Err(Error::BadSignature));
        }
    }

    // spec/crypto.md §1: strict verification rejects small-order and non-canonical keys and a
    // non-canonical s.
    #[test]
    fn strict_rejections() {
        let identity: [u8; 32] = hex("0100000000000000000000000000000000000000000000000000000000000000");
        assert_eq!(VerifyingKey::from_bytes(&identity), Err(Error::BadKey));
        // y = p + k encodes y = k non-canonically; reject those dalek alone would accept.
        let mut seen = 0;
        for k in 2u8..=18 {
            let mut b = [0xffu8; 32];
            b[0] = 0xed + k;
            b[31] = 0x7f;
            if let Ok(d) = ed25519_dalek::VerifyingKey::from_bytes(&b)
                && !d.is_weak()
            {
                seen += 1;
                assert_eq!(VerifyingKey::from_bytes(&b), Err(Error::BadKey));
            }
        }
        assert!(seen > 0);
        // the check by bytes agrees with recompressing every point dalek decodes: on the 8-torsion
        // (x = 0 at y = 1 and y = -1) and every y below 256, below 2^255 by 256 (p - 237 .. p + 18,
        // y = 0 .. 18 non-canonically) and random, each with the sign bit clear and set
        let by_point = |b: &[u8; 32]| ed25519_dalek::VerifyingKey::from_bytes(b).is_ok_and(|d| !d.is_weak() && d.to_edwards().compress().to_bytes() == *b);
        let mut cases: Vec<[u8; 32]> = curve25519_dalek::constants::EIGHT_TORSION.iter().map(|t| t.compress().to_bytes()).collect();
        for lo in 0u8..=255 {
            let mut small = [0u8; 32];
            small[0] = lo;
            let mut top = [0xffu8; 32];
            top[0] = lo;
            top[31] = 0x7f;
            cases.extend([small, top]);
        }
        cases.extend((0u32..512).map(|i| *blake3::hash(&i.to_le_bytes()).as_bytes()));
        for mut b in cases {
            for sign in [0, 0x80] {
                b[31] = b[31] & 0x7f | sign;
                assert_eq!(VerifyingKey::from_bytes(&b).is_ok(), by_point(&b), "{b:?}");
            }
        }
        let sk = SigningSecret::from_seed(&Secret32::from_bytes([5; 32]));
        let pk = sk.verifying_key();
        let digest = [1u8; 32];
        let mut sig = sk.sign(Domain::Commit, &digest);
        // s + l is a non-canonical scalar for the same signature.
        let l: [u8; 32] = hex("edd3f55c1a631258d69cf7a2def9de1400000000000000000000000000000010");
        let mut carry = 0u16;
        for (i, li) in l.iter().enumerate() {
            let v = u16::from(sig.0[32 + i]) + u16::from(*li) + carry;
            sig.0[32 + i] = v as u8;
            carry = v >> 8;
        }
        assert_eq!(pk.verify(Domain::Commit, &digest, &sig), Err(Error::BadSignature));
    }

    // spec/wire.md §3: signing_key and signature are enum values; spec/crypto.md §8: another case parks.
    #[test]
    fn agility_values() {
        let sk = SigningSecret::from_seed(&Secret32::from_bytes([5; 32]));
        let pk = sk.verifying_key();
        let [_, _, _, _, _, _, hi, lo] = osis_base::format::TAG_ENUM.to_be_bytes();
        assert_eq!(osis_base::encode(&pk.to_value())[..5], [0xd9, hi, lo, 0x82, 0x01]);
        let sig = sk.sign(Domain::Stamp, &[0; 32]);
        assert_eq!(Signature::from_value(&sig.to_value()), Ok(sig));
        let other = Value::Enum(2, Some(Box::new(Value::Bytes(vec![0; 64]))));
        let e = Signature::from_value(&other).unwrap_err();
        assert_eq!((e, e.class()), (Error::UnknownCase(2), osis_base::ErrorClass::Parked));
        assert!(Signature::from_value(&pk.to_value()).is_err());
    }

    // spec/crypto.md §4 Derived epochs (Write and delete keys): the derived key verifies under the
    // public derivation computed from the parent's public key alone, composes per hop, and is
    // distinct per tid and salt.
    #[test]
    fn derived_keys() {
        let parent = SigningSecret::from_seed(&Secret32::from_bytes([5; 32]));
        let (t1, t2) = (Tid::from_bytes([1; 15]), Tid::from_bytes([2; 15]));
        let (s1, s2) = ([3u8; 16], [4u8; 16]);
        let child = parent.derive(&t1, &s1).unwrap();
        assert_eq!(child.verifying_key(), parent.verifying_key().derive(&t1, &s1).unwrap());
        let d = [7u8; 32];
        let sig = child.sign(Domain::Stamp, &d);
        child.verifying_key().verify(Domain::Stamp, &d, &sig).unwrap();
        assert!(parent.verifying_key().verify(Domain::Stamp, &d, &sig).is_err());
        let keys = [child.verifying_key(), parent.derive(&t2, &s1).unwrap().verifying_key(), parent.derive(&t1, &s2).unwrap().verifying_key(), parent.verifying_key()];
        assert_eq!(keys.iter().collect::<std::collections::BTreeSet<_>>().len(), 4);
        // a second hop: the grandchild's public key from the child's public key
        let grand = child.derive(&t2, &s2).unwrap();
        assert_eq!(grand.verifying_key(), parent.verifying_key().derive(&t1, &s1).unwrap().derive(&t2, &s2).unwrap());
        grand.verifying_key().verify(Domain::Commit, &d, &grand.sign(Domain::Commit, &d)).unwrap();
        // the tweak follows the spec's formula: (a + t)·B with t from kdf("key tweak", A, tid || salt)
        let mut wide = [0u8; 64];
        kdf::kdf_xof("key tweak", parent.verifying_key().as_bytes(), &[[1u8; 15].as_slice(), &[3u8; 16]].concat(), &mut wide);
        let t = Scalar::from_bytes_mod_order_wide(&wide);
        assert_eq!(child.esk.scalar, parent.esk.scalar + t);
        assert_eq!(child.esk.hash_prefix, *kdf::kdf("key nonce", &parent.esk.hash_prefix, &[[1u8; 15].as_slice(), &[3u8; 16]].concat()).expose());
    }

    // spec/crypto.md §4 Derived epochs: a parent and its derived key never share a nonce. The same
    // message signed by both (and by a sibling) gives distinct R; with a shared prefix it would
    // not, and the two signatures would give the parent's scalar away (shown below).
    #[test]
    fn derived_keys_never_share_a_nonce() {
        let parent = SigningSecret::from_seed(&Secret32::from_bytes([9; 32]));
        let t = Tid::from_bytes([1; 15]);
        let kids = [parent.derive(&t, &[1; 16]).unwrap(), parent.derive(&t, &[2; 16]).unwrap()];
        let grand = kids[0].derive(&t, &[1; 16]).unwrap();
        for i in 0u8..32 {
            let d = [i; 32];
            let rs: std::collections::BTreeSet<[u8; 32]> = [&parent, &kids[0], &kids[1], &grand].iter().map(|k| k.sign(Domain::Stamp, &d).0[..32].try_into().unwrap()).collect();
            assert_eq!(rs.len(), 4, "message {i}");
        }
        // what an own prefix prevents: the child signing with the parent's prefix reuses its R, and
        // S1 - S2 = k1·a - k2·(a + t) gives a = (S1 - S2 + k2·t) / (k1 - k2)
        let m = Domain::Stamp.message(&[0; 32]);
        let tw = tweak(parent.vk.as_bytes(), &t, &[1; 16]);
        let shared = ExpandedSecretKey { scalar: parent.esk.scalar + tw, hash_prefix: parent.esk.hash_prefix };
        let shared_vk = ed25519_dalek::VerifyingKey::from(&shared);
        let (g1, g2) = (raw_sign::<Sha512>(&parent.esk, &m, &parent.vk).to_bytes(), raw_sign::<Sha512>(&shared, &m, &shared_vk).to_bytes());
        assert_eq!(g1[..32], g2[..32], "a shared prefix shares R");
        let k = |vk: &ed25519_dalek::VerifyingKey| {
            use ed25519_dalek::Digest;
            Scalar::from_hash(Sha512::new().chain_update(&g1[..32]).chain_update(vk.as_bytes()).chain_update(&m))
        };
        let s = |g: &[u8; 64]| Scalar::from_canonical_bytes(g[32..].try_into().unwrap()).unwrap();
        let (k1, k2) = (k(&parent.vk), k(&shared_vk));
        assert_eq!((s(&g1) - s(&g2) + k2 * tw) * (k1 - k2).invert(), parent.esk.scalar);
        // with its own prefix the child's R differs, and the recovery fails
        let own = raw_sign::<Sha512>(&kids[0].esk, &m, &kids[0].vk).to_bytes();
        assert_ne!(own[..32], g1[..32]);
    }

    // spec: none (notes/architecture.md §3: Debug of a private key shows only the public half)
    #[test]
    fn debug_redacted() {
        let sk = SigningSecret::from_seed(&Secret32::from_bytes([0xab; 32]));
        assert!(!format!("{sk:?}").contains("abab"));
    }
}
