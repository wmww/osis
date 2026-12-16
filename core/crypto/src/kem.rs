//! X25519, ML-KEM-768 (FIPS 203, libcrux-ml-kem) and their hybrid key pair (spec/crypto.md §1, §3).

use crate::aead::{self, TAG_LEN, ZERO_NONCE};
use crate::kdf::{HYBRID_KEM, KEM, kdf_xof};
use crate::{Error, Secret32, agility_value};
use libcrux_ml_kem::mlkem768;
use osis_base::Value;
use rand_core::CryptoRngCore;
use std::fmt;
use std::sync::Arc;
use zeroize::{Zeroize, Zeroizing};

const MLKEM_PK_LEN: usize = 1184;
/// ML-KEM-768 ciphertext.
pub const MLKEM_CT_LEN: usize = 1088;
/// `pk_x || pk_m` (spec/crypto.md §1).
pub const KEM_PUBLIC_LEN: usize = 32 + MLKEM_PK_LEN;
/// Sealed box size minus payload: `ct_x || ct_m || tag`.
pub const SEALED_OVERHEAD: usize = 32 + MLKEM_CT_LEN + TAG_LEN;

/// X25519 private key. Zeroized on drop; `Debug` redacted.
#[derive(Clone)]
pub struct X25519Secret(x25519_dalek::StaticSecret);

impl X25519Secret {
    pub fn from_secret(s: &Secret32) -> X25519Secret {
        X25519Secret(x25519_dalek::StaticSecret::from(*s.expose()))
    }
    pub fn public(&self) -> [u8; 32] {
        x25519_dalek::PublicKey::from(&self.0).to_bytes()
    }
    /// Shared secret; a non-contributory (all-zero) result is rejected (spec/crypto.md §1).
    pub fn dh(&self, their: &[u8; 32]) -> Result<Secret32, Error> {
        let ss = self.0.diffie_hellman(&x25519_dalek::PublicKey::from(*their));
        if !ss.was_contributory() {
            return Err(Error::NonContributory);
        }
        Ok(Secret32::from_bytes(*ss.as_bytes()))
    }
}

impl fmt::Debug for X25519Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("X25519Secret(..)")
    }
}

/// Hybrid public key `pk_x || pk_m`, 1216 bytes, validated where it is decoded: the agility enum
/// `kem_key` case 1. Ordered and hashed by its bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct KemPublicKey(Arc<[u8; KEM_PUBLIC_LEN]>);

impl KemPublicKey {
    /// Rejects a wrong length, a low-order X25519 half and an ML-KEM key failing the FIPS 203
    /// modulus check.
    pub fn from_slice(b: &[u8]) -> Result<KemPublicKey, Error> {
        let arr: [u8; KEM_PUBLIC_LEN] = b.try_into().map_err(|_| Error::BadKey)?;
        let k = KemPublicKey(Arc::new(arr));
        if low_order(&k.x25519()) || !mlkem768::validate_public_key(&k.mlkem()) {
            return Err(Error::BadKey);
        }
        Ok(k)
    }
    pub fn as_bytes(&self) -> &[u8; KEM_PUBLIC_LEN] {
        &self.0
    }
    /// The X25519 half: a read role's claim key (spec/sync-store.md §3).
    pub fn x25519(&self) -> [u8; 32] {
        let mut x = [0u8; 32];
        x.copy_from_slice(self.0.get(..32).unwrap_or(&[0; 32]));
        x
    }
    pub(crate) fn mlkem(&self) -> mlkem768::MlKem768PublicKey {
        let mut m = [0u8; MLKEM_PK_LEN];
        m.copy_from_slice(self.0.get(32..).unwrap_or(&[0; MLKEM_PK_LEN]));
        m.into()
    }
    pub fn to_value(&self) -> Value {
        agility_value(&self.0[..])
    }
}

/// Whether X25519 public key `u` is of low order (on the curve or its twist): every clamped
/// scalar, a multiple of the cofactor, takes it to the all-zero shared secret. These are u = 0,
/// 1, -1 and the two of order 8, and the non-canonical p and p + 1 (bit 255 is ignored).
fn low_order(u: &[u8; 32]) -> bool {
    const ORDER_8: [[u8; 32]; 2] = [
        [
            0xe0, 0xeb, 0x7a, 0x7c, 0x3b, 0x41, 0xb8, 0xae, 0x16, 0x56, 0xe3, 0xfa, 0xf1, 0x9f, 0xc4, 0x6a, 0xda, 0x09, 0x8d, 0xeb, 0x9c, 0x32, 0xb1, 0xfd, 0x86, 0x62, 0x05, 0x16, 0x5f, 0x49, 0xb8, 0x00,
        ],
        [
            0x5f, 0x9c, 0x95, 0xbc, 0xa3, 0x50, 0x8c, 0x24, 0xb1, 0xd0, 0xb1, 0x55, 0x9c, 0x83, 0xef, 0x5b, 0x04, 0x44, 0x5c, 0xc4, 0x58, 0x1c, 0x8e, 0x86, 0xd8, 0x22, 0x4e, 0xdd, 0xd0, 0x9f, 0x11, 0x57,
        ],
    ];
    let mut m = *u;
    m[31] &= 0x7f;
    let [lo, rest @ ..] = m;
    let small = rest.iter().all(|x| *x == 0) && lo <= 1;
    // p - 1, p, p + 1: 0xec..0xee then all ones
    let near_p = (0xec..=0xee).contains(&lo) && rest.iter().take(30).all(|x| *x == 0xff) && rest.last() == Some(&0x7f);
    small || near_p || ORDER_8.contains(&m)
}

impl std::hash::Hash for KemPublicKey {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.0[..].hash(h);
    }
}
impl PartialOrd for KemPublicKey {
    fn partial_cmp(&self, other: &KemPublicKey) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for KemPublicKey {
    fn cmp(&self, other: &KemPublicKey) -> std::cmp::Ordering {
        self.0[..].cmp(&other.0[..])
    }
}

impl fmt::Debug for KemPublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "KemPublicKey(")?;
        for b in self.0.iter().take(8) {
            write!(f, "{b:02x}")?;
        }
        write!(f, "..)")
    }
}

/// Hybrid KEM private key. Zeroized on drop; `Debug` shows the public key only.
#[derive(Clone)]
pub struct KemSecret {
    x: X25519Secret,
    m: MlKemSk,
    public: KemPublicKey,
}

/// The libcrux private key, boxed so it does not move, wiped in place on drop.
#[derive(Clone)]
struct MlKemSk(Box<mlkem768::MlKem768PrivateKey>);

impl Drop for MlKemSk {
    fn drop(&mut self) {
        // libcrux keys have no zeroize; `[0..]` is the whole key and cannot panic.
        #[allow(clippy::indexing_slicing)]
        self.0[0..].zeroize();
    }
}

impl KemSecret {
    /// Key pair from a seed or role secret: `kdf("kem", secret, "")` as 96 XOF bytes, the first
    /// 64 the ML-KEM-768 keygen seed `d || z`, the last 32 the X25519 private key (spec/crypto.md §3).
    pub fn derive(secret: &Secret32) -> KemSecret {
        let mut out = Zeroizing::new([0u8; 96]);
        kdf_xof(KEM, secret.expose(), b"", &mut out[..]);
        let (mut seed, mut x) = ([0u8; 64], [0u8; 32]);
        seed.copy_from_slice(out.get(..64).unwrap_or(&[0; 64]));
        x.copy_from_slice(out.get(64..).unwrap_or(&[0; 32]));
        let k = KemSecret::from_parts(seed, &Secret32::from_bytes(x));
        seed.zeroize();
        x.zeroize();
        k
    }

    /// From the ML-KEM keygen seed `d || z` and the X25519 private key. For tests and vectors;
    /// keys come from `derive`.
    #[doc(hidden)]
    pub fn from_parts(mut mlkem_seed: [u8; 64], x25519: &Secret32) -> KemSecret {
        osis_base::costs::count("kem: keygen", 1);
        let (sk, pk) = mlkem768::generate_key_pair(mlkem_seed).into_parts();
        mlkem_seed.zeroize();
        let m = MlKemSk(Box::new(sk));
        let x = X25519Secret::from_secret(x25519);
        let mut public = [0u8; KEM_PUBLIC_LEN];
        if let Some(dst) = public.get_mut(..32) {
            dst.copy_from_slice(&x.public());
        }
        if let Some(dst) = public.get_mut(32..) {
            dst.copy_from_slice(pk.as_slice());
        }
        KemSecret { x, m, public: KemPublicKey(Arc::new(public)) }
    }

    pub fn public(&self) -> &KemPublicKey {
        &self.public
    }
    /// The X25519 half: claim key DH (spec/sync-store.md §3).
    pub fn x25519(&self) -> &X25519Secret {
        &self.x
    }
    pub(crate) fn decapsulate(&self, ct: &[u8; MLKEM_CT_LEN]) -> Secret32 {
        osis_base::costs::count("kem: decapsulate", 1);
        Secret32::from_bytes(mlkem768::decapsulate(&self.m.0, &(*ct).into()))
    }
}

impl fmt::Debug for KemSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "KemSecret({:?})", self.public)
    }
}

/// ML-KEM encapsulation with explicit randomness: `(ct_m, ss_m)`.
pub(crate) fn encapsulate(pk: &KemPublicKey, m: &[u8; 32]) -> ([u8; MLKEM_CT_LEN], Secret32) {
    osis_base::costs::count("kem: encapsulate", 1);
    let (ct, ss) = mlkem768::encapsulate(&pk.mlkem(), *m);
    (*ct.as_slice(), Secret32::from_bytes(ss))
}

/// Hybrid sealed box `ct_x || ct_m || AEAD_K(nonce 0, ad, payload)` (spec/crypto.md §1).
pub fn seal(pk: &KemPublicKey, ad: &[u8], payload: &[u8], rng: &mut dyn CryptoRngCore) -> Result<Vec<u8>, Error> {
    let eph = Secret32::random(rng);
    let mut m = Zeroizing::new([0u8; 32]);
    rng.fill_bytes(&mut m[..]);
    seal_with(pk, ad, payload, &eph, &m)
}

/// `seal` with explicit randomness: the ephemeral X25519 private key, then the ML-KEM
/// encapsulation bytes, in the order `seal` draws them. For tests and vectors: reused randomness
/// breaks the box.
pub fn seal_with(pk: &KemPublicKey, ad: &[u8], payload: &[u8], eph: &Secret32, m: &[u8; 32]) -> Result<Vec<u8>, Error> {
    let e = X25519Secret::from_secret(eph);
    let ct_x = e.public();
    let ss_x = e.dh(&pk.x25519())?;
    let (ct_m, ss_m) = encapsulate(pk, m);
    let k = combine(&ss_x, &ss_m, &ct_x, &ct_m, pk);
    let body = aead::seal(k.expose(), &ZERO_NONCE, ad, payload)?;
    let mut out = Vec::with_capacity(SEALED_OVERHEAD + payload.len());
    out.extend_from_slice(&ct_x);
    out.extend_from_slice(&ct_m);
    out.extend_from_slice(&body);
    Ok(out)
}

/// Opens a sealed box; any malformed or tampered box is `BadInput`.
pub fn open_sealed(sk: &KemSecret, ad: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
    let (ct_x, rest) = sealed.split_first_chunk::<32>().ok_or(Error::Malformed("sealed box length"))?;
    let (ct_m, body) = rest.split_first_chunk::<MLKEM_CT_LEN>().ok_or(Error::Malformed("sealed box length"))?;
    let ss_x = sk.x.dh(ct_x)?;
    let ss_m = sk.decapsulate(ct_m);
    let k = combine(&ss_x, &ss_m, ct_x, ct_m, &sk.public);
    Ok(Zeroizing::new(aead::open(k.expose(), &ZERO_NONCE, ad, body)?))
}

fn combine(ss_x: &Secret32, ss_m: &Secret32, ct_x: &[u8; 32], ct_m: &[u8; MLKEM_CT_LEN], pk: &KemPublicKey) -> Secret32 {
    let mut h = blake3::Hasher::new_derive_key(HYBRID_KEM);
    h.update(ss_x.expose()).update(ss_m.expose()).update(ct_x).update(ct_m).update(&pk.0[..]);
    Secret32::from_bytes(h.finalize().into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex<const N: usize>(s: &str) -> [u8; N] {
        osis_base::hex::decode(s).unwrap().try_into().unwrap()
    }

    // spec/crypto.md §1: X25519 is RFC 7748 (§6.1 Diffie-Hellman example).
    #[test]
    fn rfc7748_known_answer() {
        let a = X25519Secret::from_secret(&Secret32::from_bytes(hex("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a")));
        let b = X25519Secret::from_secret(&Secret32::from_bytes(hex("5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb")));
        assert_eq!(a.public(), hex::<32>("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a"));
        assert_eq!(b.public(), hex::<32>("de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f"));
        let shared: [u8; 32] = hex("4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742");
        assert_eq!(*a.dh(&b.public()).unwrap().expose(), shared);
        assert_eq!(*b.dh(&a.public()).unwrap().expose(), shared);
    }

    // spec/crypto.md §1: a non-contributory X25519 result is rejected.
    #[test]
    fn non_contributory_rejected() {
        let a = X25519Secret::from_secret(&Secret32::from_bytes([7; 32]));
        assert_eq!(a.dh(&[0; 32]), Err(Error::NonContributory));
        let one: [u8; 32] = hex("0100000000000000000000000000000000000000000000000000000000000000");
        assert_eq!(a.dh(&one), Err(Error::NonContributory));
    }

    // spec/crypto.md §3: deterministic ML-KEM keygen from d || z. Cross-checked against the
    // RustCrypto ml-kem 0.3.2 crate (from_seed, encapsulate_deterministic) when the crate was chosen.
    #[test]
    fn mlkem_keygen_known_answer() {
        let k = KemSecret::from_parts([0x42; 64], &Secret32::from_bytes([0x43; 32]));
        let pk_m = &k.public().as_bytes()[32..];
        assert_eq!(pk_m.len(), MLKEM_PK_LEN);
        assert_eq!(blake3::hash(pk_m).to_hex().as_str(), MLKEM_PK_HASH);
        let (ct, ss) = encapsulate(k.public(), &[0x44; 32]);
        assert_eq!(blake3::hash(&ct).to_hex().as_str(), "ad1edbb53598d1667d505bf2f5b12ff058f932a60487ce4dd752ae29e7f79a62");
        assert_eq!(blake3::hash(ss.expose()).to_hex().as_str(), "f60dbed41561aab49b81770d266860aefa52ac4dab9e9b4e7c0935705ae8b521");
        assert_eq!(k.decapsulate(&ct), ss);
        assert_eq!(KemPublicKey::from_slice(k.public().as_bytes()), Ok(k.public().clone()));
    }
    fn acvp(field: &str) -> Vec<u8> {
        let text = include_str!("../tests/data/mlkem768_acvp.txt");
        let line = text.lines().find_map(|l| l.strip_prefix(field).and_then(|r| r.strip_prefix(": "))).unwrap();
        (0..line.len()).step_by(2).map(|i| u8::from_str_radix(&line[i..i + 2], 16).unwrap()).collect()
    }

    // spec/crypto.md §1: ML-KEM-768 is FIPS 203. NIST ACVP known answers (tests/data/mlkem768_acvp.txt):
    // keygen from d || z, encapsulation from m, decapsulation including implicit rejection.
    #[test]
    fn mlkem_fips203_acvp() {
        let seed: [u8; 64] = [acvp("keygen-d"), acvp("keygen-z")].concat().try_into().unwrap();
        let k = KemSecret::from_parts(seed, &Secret32::from_bytes([0x43; 32]));
        assert_eq!(k.public().as_bytes()[32..], acvp("keygen-ek")[..]);
        assert_eq!(k.m.0.as_slice()[..], acvp("keygen-dk")[..]);
        let with_dk = |dk: Vec<u8>, ek: &[u8]| {
            let mut public = [0u8; KEM_PUBLIC_LEN];
            public[..32].copy_from_slice(&k.public().x25519());
            public[32..].copy_from_slice(ek);
            let dk: [u8; 2400] = dk.try_into().unwrap();
            KemSecret { x: k.x.clone(), m: MlKemSk(Box::new(dk.into())), public: KemPublicKey(Arc::new(public)) }
        };
        let e = with_dk(acvp("encap-dk"), &acvp("encap-ek"));
        let (ct, ss) = encapsulate(e.public(), &acvp("encap-m").try_into().unwrap());
        assert_eq!(ct[..], acvp("encap-c")[..]);
        assert_eq!(ss.expose()[..], acvp("encap-k")[..]);
        assert_eq!(e.decapsulate(&ct), ss);
        let d = with_dk(acvp("decap-dk"), &acvp("encap-ek"));
        let c: [u8; MLKEM_CT_LEN] = acvp("decap-c").try_into().unwrap();
        assert_eq!(d.decapsulate(&c).expose()[..], acvp("decap-k")[..]);
    }

    // spec/crypto.md §1: K = derive_key("osis v1 hybrid kem", ss_x || ss_m || ct_x || ct_m ||
    // pk_x || pk_m), recomputed here from its inputs; the box body is AEAD_K(nonce 0, ad, payload).
    #[test]
    fn hybrid_k_formula() {
        use chacha20poly1305::aead::{Aead, KeyInit, Payload};
        let k = KemSecret::derive(&Secret32::from_bytes([5; 32]));
        let (eph, m) = (Secret32::from_bytes([0x0c; 32]), [0x0d; 32]);
        let sealed = seal_with(k.public(), b"ad", b"payload", &eph, &m).unwrap();
        let ss_x = X25519Secret::from_secret(&eph).dh(&k.public().x25519()).unwrap();
        let (ct_m, ss_m) = encapsulate(k.public(), &m);
        let ct_x = X25519Secret::from_secret(&eph).public();
        assert_eq!(sealed[..32], ct_x);
        assert_eq!(sealed[32..32 + MLKEM_CT_LEN], ct_m);
        let material = [&ss_x.expose()[..], &ss_m.expose()[..], &ct_x, &ct_m, &k.public().as_bytes()[..]].concat();
        let key = blake3::derive_key("osis v1 hybrid kem", &material);
        let body = chacha20poly1305::XChaCha20Poly1305::new(&key.into())
            .decrypt(&[0u8; 24].into(), Payload { msg: &sealed[32 + MLKEM_CT_LEN..], aad: b"ad" })
            .unwrap();
        assert_eq!(body, b"payload");
    }

    // promise: sealed-secrets
    // spec/crypto.md §1; Secrets travel sealed: a box's key needs both shared secrets. Knowing
    // the X25519 one (an attacker who broke X25519) with any other ML-KEM one, or the other way
    // round, derives a key that opens nothing.
    #[test]
    fn a_box_key_needs_both_shared_secrets() {
        use chacha20poly1305::aead::{Aead, KeyInit, Payload};
        let k = KemSecret::derive(&Secret32::from_bytes([5; 32]));
        let (eph, m) = (Secret32::from_bytes([0x0c; 32]), [0x0d; 32]);
        let sealed = seal_with(k.public(), b"ad", b"payload", &eph, &m).unwrap();
        let ss_x = X25519Secret::from_secret(&eph).dh(&k.public().x25519()).unwrap();
        let (ct_m, ss_m) = encapsulate(k.public(), &m);
        let ct_x = X25519Secret::from_secret(&eph).public();
        let other = Secret32::from_bytes([0x0e; 32]);
        let opens = |x: &Secret32, m: &Secret32| {
            let material = [&x.expose()[..], &m.expose()[..], &ct_x, &ct_m, &k.public().as_bytes()[..]].concat();
            let key = blake3::derive_key("osis v1 hybrid kem", &material);
            chacha20poly1305::XChaCha20Poly1305::new(&key.into()).decrypt(&[0u8; 24].into(), Payload { msg: &sealed[32 + MLKEM_CT_LEN..], aad: b"ad" }).is_ok()
        };
        assert!(opens(&ss_x, &ss_m), "both: opens");
        assert!(!opens(&ss_x, &other), "the X25519 secret alone opens nothing");
        assert!(!opens(&other, &ss_m), "the ML-KEM secret alone opens nothing");
    }

    const MLKEM_PK_HASH: &str ="fa88246c20b3b266f6dd762098c644f8758af78f1214964c87e50ac969082eb3";

    // spec/crypto.md §1, §3: keys that fail validation are rejected at parse.
    #[test]
    fn kem_public_rejections() {
        let k = KemSecret::derive(&Secret32::from_bytes([1; 32]));
        let good = k.public().as_bytes().to_vec();
        assert!(KemPublicKey::from_slice(&good[..100]).is_err());
        let mut low = good.clone();
        low[..32].copy_from_slice(&[0; 32]);
        assert_eq!(KemPublicKey::from_slice(&low), Err(Error::BadKey));
        let mut big = good.clone();
        big[32] = 0xff;
        big[33] |= 0x0f; // first 12-bit coefficient = 4095 >= q
        assert_eq!(KemPublicKey::from_slice(&big), Err(Error::BadKey));
    }

    // spec/crypto.md §1: the low-order check by comparison is the non-contributory DH check: on
    // the curve's 8-torsion (from Edwards), every u below 256, below 2^255 by 256 (p - 237 ..
    // p + 18: -1 and 0, 1 non-canonically), the order-8 values and their neighbours, and random
    // keys, each with bit 255 clear and set; the 7 listed values (14 with bit 255) are all it
    // rejects among them.
    #[test]
    fn low_order_is_non_contributory() {
        let by_dh = |u: &[u8; 32]| X25519Secret::from_secret(&Secret32::from_bytes([1; 32])).dh(u).is_err();
        let mut cases: Vec<[u8; 32]> = curve25519_dalek::constants::EIGHT_TORSION.iter().map(|t| t.to_montgomery().to_bytes()).collect();
        for lo in 0u8..=255 {
            let mut small = [0u8; 32];
            small[0] = lo;
            let mut top = [0xffu8; 32];
            top[0] = lo;
            top[31] = 0x7f;
            // the last byte, or all but the last, of those near p
            let (mut last, mut mid) = (small, top);
            (last[31], mid[31]) = (0x7f, 0x7e);
            cases.extend([small, top, last, mid]);
        }
        let order_8 = cases[..8].iter().filter(|u| u[0] != 0 && u[0] != 1).copied().collect::<Vec<_>>();
        for u in order_8 {
            for d in 0u8..=4 {
                let (mut up, mut down) = (u, u);
                up[0] += d;
                down[0] -= d;
                cases.extend([up, down]);
            }
        }
        cases.extend((0u32..1024).map(|i| *blake3::hash(&i.to_le_bytes()).as_bytes()));
        let mut rejected = std::collections::BTreeSet::new();
        for mut u in cases {
            for top in [0, 0x80] {
                u[31] = u[31] & 0x7f | top;
                assert_eq!(low_order(&u), by_dh(&u), "{u:?}");
                if low_order(&u) {
                    rejected.insert(u);
                }
            }
        }
        assert_eq!(rejected.len(), 14);
    }

    // notes/architecture.md §3: Debug of secrets redacted
    #[test]
    fn debug_redacted() {
        let k = KemSecret::derive(&Secret32::from_bytes([1; 32]));
        let d = format!("{k:?} {:?}", k.x25519());
        assert!(d.starts_with("KemSecret(KemPublicKey(") && d.ends_with("X25519Secret(..)"), "{d}");
    }

    // promise: sealed-secrets
    // spec/crypto.md §1: hybrid sealed box round trip, layout, and AD/tamper rejection.
    #[test]
    fn hybrid_box() {
        let mut rng = crate::SeededRng::from_u64(0);
        let k = KemSecret::derive(&Secret32::from_bytes([1; 32]));
        let b = seal(k.public(), b"ad", b"payload", &mut rng).unwrap();
        assert_eq!(b.len(), SEALED_OVERHEAD + 7);
        assert_eq!(&open_sealed(&k, b"ad", &b).unwrap()[..], b"payload");
        assert_eq!(open_sealed(&k, b"ae", &b), Err(Error::Decrypt));
        let other = KemSecret::derive(&Secret32::from_bytes([2; 32]));
        assert_eq!(open_sealed(&other, b"ad", &b), Err(Error::Decrypt));
        for i in [0, 40, 32 + MLKEM_CT_LEN, b.len() - 1] {
            let mut t = b.clone();
            t[i] ^= 1;
            assert!(open_sealed(&k, b"ad", &t).is_err(), "byte {i}");
        }
        assert!(open_sealed(&k, b"ad", &b[..SEALED_OVERHEAD - 1]).is_err());
        let mut low = b.clone();
        low[..32].copy_from_slice(&[0; 32]);
        assert_eq!(open_sealed(&k, b"ad", &low), Err(Error::NonContributory));
        // Deterministic given its randomness; ct_x is the ephemeral public key.
        let eph = Secret32::from_bytes([3; 32]);
        let b1 = seal_with(k.public(), b"ad", b"p", &eph, &[4; 32]).unwrap();
        assert_eq!(b1, seal_with(k.public(), b"ad", b"p", &eph, &[4; 32]).unwrap());
        assert_eq!(b1[..32], X25519Secret::from_secret(&eph).public());
    }

    proptest::proptest! {
        // spec/crypto.md §1: no panic on malformed boxes.
        #[test]
        fn open_never_panics(bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..1300)) {
            let k = KemSecret::derive(&Secret32::from_bytes([1; 32]));
            proptest::prop_assert!(open_sealed(&k, b"", &bytes).is_err());
        }
    }
}
