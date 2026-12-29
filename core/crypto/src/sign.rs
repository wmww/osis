//! ML-DSA-65 (FIPS 204, ml-dsa) over a 32-byte digest, one context string per signed object
//! (spec/crypto.md §1, §2). A signature is hedged: made with fresh randomness beside the key's own, so
//! neither a fault nor a side channel sees one computation twice, and a bad generator costs no
//! more than the deterministic form.

use crate::{Error, Secret32};
use ml_dsa::{EncodedSignature, EncodedVerifyingKey, ExpandedSigningKey, MlDsa65};
use osis_base::SIGN_KEY_LEN;
use rand_core::CryptoRng;
use std::fmt;
use std::sync::Arc;

/// Signature domains, one per signed object (spec/crypto.md §2): the FIPS 204 context strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Domain {
    Commit,
    /// New keys of an actor (spec/actors.md §2).
    Succession,
    Stamp,
    Delete,
    /// A proof on a connection of an actor a node acts as (spec/sync-opens.md §2, spec/wire.md §11.2).
    ConnectionProof,
    /// Who made a commit, for those behind its author (spec/crypto.md §2).
    InnerAuthor,
}

impl Domain {
    pub const ALL: [Domain; 6] = [Domain::Commit, Domain::Succession, Domain::Stamp, Domain::Delete, Domain::ConnectionProof, Domain::InnerAuthor];
    pub const fn as_str(self) -> &'static str {
        match self {
            Domain::Commit => "osis v1 commit",
            Domain::Succession => "osis v1 succession",
            Domain::Stamp => "osis v1 stamp",
            Domain::Delete => "osis v1 delete",
            Domain::ConnectionProof => "osis v1 connection proof",
            Domain::InnerAuthor => "osis v1 inner author signature",
        }
    }
    /// The `osis_base::costs` count a verification in this domain adds to.
    pub const fn verify_cost(self) -> &'static str {
        match self {
            Domain::Commit => "verify: commit",
            Domain::Succession => "verify: succession",
            Domain::Stamp => "verify: stamp",
            Domain::Delete => "verify: delete",
            Domain::ConnectionProof => "verify: connection proof",
            Domain::InnerAuthor => "verify: inner author",
        }
    }
}

/// ML-DSA-65 private key, expanded from its 32-byte seed; clones share it. Zeroized when the last
/// goes; `Debug` redacted.
#[derive(Clone)]
pub struct SigningSecret {
    key: Arc<ExpandedSigningKey<MlDsa65>>,
    public: VerifyingKey,
}

impl SigningSecret {
    /// `ML-DSA.KeyGen_internal` of a 32-byte seed (spec/crypto.md §3).
    pub fn from_seed(seed: &Secret32) -> SigningSecret {
        let mut xi = ml_dsa::Seed::from(*seed.expose());
        let pair = ml_dsa::SigningKey::<MlDsa65>::from_seed(&xi);
        zeroize::Zeroize::zeroize(&mut xi);
        let public = VerifyingKey(Arc::new(AsRef::<ml_dsa::VerifyingKey<MlDsa65>>::as_ref(&pair).encode().into()));
        SigningSecret { key: Arc::new(pair.expanded_key().clone()), public }
    }

    pub fn verifying_key(&self) -> &VerifyingKey {
        &self.public
    }

    /// Signs `digest` in `domain`. Fails only if every attempt FIPS 204 allows is rejected, which
    /// does not happen.
    pub fn sign(&self, domain: Domain, digest: &[u8; 32], mut rng: &mut dyn CryptoRng) -> Result<Signature, Error> {
        osis_base::costs::count("sign", 1);
        self.sign_bytes(domain.as_str().as_bytes(), digest, &mut rng)
    }

    fn sign_bytes(&self, context: &[u8], message: &[u8], rng: &mut &mut dyn CryptoRng) -> Result<Signature, Error> {
        let sig = self.key.sign_randomized(message, context, rng).map_err(|_| Error::Signing)?;
        Ok(Signature(Arc::new(sig.encode().into())))
    }
}

impl fmt::Debug for SigningSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SigningSecret({:?})", self.public)
    }
}

/// ML-DSA-65 public key, 1952 bytes: the agility enum `signing_key` case 1 (spec/wire.md §3).
/// Every byte string of the length encodes a key (FIPS 204 pkDecode), so the length is all there is
/// to check. Kept encoded: expanded it takes about 40 KB.
#[derive(Clone, PartialEq, Eq)]
pub struct VerifyingKey(Arc<[u8; SIGN_KEY_LEN]>);

impl VerifyingKey {
    pub fn from_slice(b: &[u8]) -> Result<VerifyingKey, Error> {
        Ok(VerifyingKey(Arc::new(b.try_into().map_err(|_| Error::BadKey)?)))
    }
    pub fn as_bytes(&self) -> &[u8; SIGN_KEY_LEN] {
        &self.0
    }
    /// Verifies `sig` over `digest` in `domain`.
    pub fn verify(&self, domain: Domain, digest: &[u8; 32], sig: &Signature) -> Result<(), Error> {
        osis_base::costs::count(domain.verify_cost(), 1);
        self.verify_bytes(domain.as_str().as_bytes(), digest, sig)
    }

    fn verify_bytes(&self, context: &[u8], message: &[u8], sig: &Signature) -> Result<(), Error> {
        // sigDecode refuses a hint not in its one encoding and a response past its bound
        let s = ml_dsa::Signature::<MlDsa65>::decode(&EncodedSignature::<MlDsa65>::from(*sig.0)).ok_or(Error::BadSignature)?;
        let key = ml_dsa::VerifyingKey::<MlDsa65>::decode(&EncodedVerifyingKey::<MlDsa65>::from(*self.0));
        if key.verify_with_context(message, context, &s) { Ok(()) } else { Err(Error::BadSignature) }
    }
}

impl fmt::Debug for VerifyingKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "VerifyingKey(")?;
        for b in self.0.iter().take(8) {
            write!(f, "{b:02x}")?;
        }
        write!(f, "..)")
    }
}

/// Bytes of an ML-DSA-65 signature.
pub const SIGNATURE_LEN: usize = 3309;

/// Raw ML-DSA-65 signature; its key's case fixes its form (spec/wire.md §4 `sig`).
#[derive(Clone, PartialEq, Eq)]
pub struct Signature(Arc<[u8; SIGNATURE_LEN]>);

impl Signature {
    pub fn from_slice(b: &[u8]) -> Result<Signature, Error> {
        Ok(Signature(Arc::new(b.try_into().map_err(|_| Error::Malformed("signature length"))?)))
    }
    pub fn as_bytes(&self) -> &[u8; SIGNATURE_LEN] {
        &self.0
    }
}

impl fmt::Debug for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Signature({}..)", osis_base::hex::encode(self.0.get(..8).unwrap_or_default()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SeededRng, nist};

    fn secret(n: u8) -> SigningSecret {
        SigningSecret::from_seed(&Secret32::from_bytes([n; 32]))
    }

    // spec/crypto.md §1: ML-DSA-65 is FIPS 204. NIST's ACVP known answers (tests/data/acvp.txt): keys from
    // seeds, hedged signatures from their randomness, and verdicts, the refused each for its reason.
    #[test]
    fn fips204_acvp() {
        let n = nist::cases("dsa-keygen", |[seed, pk, sk]| {
            let k = SigningSecret::from_seed(&Secret32::from_bytes(seed.try_into().unwrap()));
            assert_eq!(k.verifying_key().as_bytes()[..], pk);
            #[allow(deprecated)]
            let expanded = k.key.to_expanded();
            assert_eq!(expanded[..], sk);
        });
        let signed = nist::cases("dsa-sign", |[sk, pk, context, message, rnd, sig]| {
            #[allow(deprecated)]
            let key = Arc::new(ExpandedSigningKey::from_expanded(&sk[..].try_into().unwrap()));
            let k = SigningSecret { key, public: VerifyingKey::from_slice(&pk).unwrap() };
            let mut rng = nist::Given(rnd);
            assert_eq!(k.sign_bytes(&context, &message, &mut (&mut rng as &mut dyn CryptoRng)).unwrap().as_bytes()[..], sig);
        });
        let mut verdicts = [0, 0];
        nist::cases("dsa-verify", |[pk, context, message, sig, valid]| {
            let got = VerifyingKey::from_slice(&pk).unwrap().verify_bytes(&context, &message, &Signature::from_slice(&sig).unwrap());
            assert_eq!(got.is_ok(), valid == [1]);
            verdicts[usize::from(got.is_ok())] += 1;
        });
        assert!(n > 0 && signed > 0 && verdicts[0] >= 4 && verdicts[1] > 0, "{n} {signed} {verdicts:?}");
    }

    // spec/crypto.md §1: AWS-LC makes the same key of a seed, takes signatures made here and makes ones taken here (the
    // empty context, all it offers; other contexts are in NIST's vectors).
    #[test]
    fn a_second_implementation_agrees() {
        use aws_lc_rs::signature::{KeyPair, ML_DSA_65, ML_DSA_65_SIGNING, ParsedPublicKey, PqdsaKeyPair};
        let mut rng = SeededRng::from_u64(0);
        for n in 0..8 {
            let (ours, theirs) = (secret(n), PqdsaKeyPair::from_seed(&ML_DSA_65_SIGNING, &[n; 32]).unwrap());
            let pk = ours.verifying_key();
            assert_eq!(pk.as_bytes()[..], *theirs.public_key().as_ref());
            let there = ParsedPublicKey::new(&ML_DSA_65, pk.as_bytes()).unwrap();
            let sig = ours.sign_bytes(b"", &[n; 32], &mut (&mut rng as &mut dyn CryptoRng)).unwrap();
            there.verify_sig(&[n; 32], sig.as_bytes()).unwrap();
            assert!(there.verify_sig(&[n + 1; 32], sig.as_bytes()).is_err());
            let mut sig = [0; SIGNATURE_LEN];
            theirs.sign(&[n; 32], &mut sig).unwrap();
            pk.verify_bytes(b"", &[n; 32], &Signature::from_slice(&sig).unwrap()).unwrap();
        }
    }

    // spec/crypto.md §2: a signature verifies in its own domain only, over its own digest, under
    // its own key; two of one digest differ (hedged).
    #[test]
    fn a_signature_is_of_one_domain_digest_and_key() {
        let mut rng = SeededRng::from_u64(0);
        let (sk, digest) = (secret(5), [9u8; 32]);
        let pk = sk.verifying_key();
        for d in Domain::ALL {
            let sig = sk.sign(d, &digest, &mut rng).unwrap();
            for e in Domain::ALL {
                assert_eq!(pk.verify(e, &digest, &sig).is_ok(), d == e, "{d:?} {e:?}");
            }
            assert_eq!(pk.verify(d, &[8; 32], &sig), Err(Error::BadSignature));
            assert_eq!(secret(6).verifying_key().verify(d, &digest, &sig), Err(Error::BadSignature));
            assert_ne!(sk.sign(d, &digest, &mut rng).unwrap(), sig);
        }
    }

    // spec/crypto.md §1: a key or signature of another length is refused, as is a signature with any part changed
    // (commitment, response, hint), a response past its bound, and a hint in another encoding of itself.
    #[test]
    fn hostile_keys_and_signatures() {
        let sk = secret(5);
        let (pk, digest) = (sk.verifying_key(), [1u8; 32]);
        let good = sk.sign(Domain::Commit, &digest, &mut SeededRng::from_u64(0)).unwrap();
        for n in [0, 32, SIGN_KEY_LEN - 1, SIGN_KEY_LEN + 1] {
            assert_eq!(VerifyingKey::from_slice(&vec![1; n]), Err(Error::BadKey));
        }
        for n in [0, 64, SIGNATURE_LEN - 1, SIGNATURE_LEN + 1] {
            assert_eq!(Signature::from_slice(&vec![1; n]), Err(Error::Malformed("signature length")));
        }
        let refused = |what: &str, change: &dyn Fn(&mut [u8; SIGNATURE_LEN])| {
            let mut b = *good.as_bytes();
            change(&mut b);
            assert_ne!(b, *good.as_bytes(), "{what}");
            assert_eq!(pk.verify(Domain::Commit, &digest, &Signature(Arc::new(b))), Err(Error::BadSignature), "{what}");
        };
        // c (48 bytes), z (5 polynomials of 640), the hint: 55 positions, then where each of 6 rows ends
        const HINT: usize = 48 + 5 * 640;
        refused("commitment", &|b| b[0] ^= 1);
        refused("response", &|b| b[48] ^= 1);
        refused("a response past its bound", &|b| b[48..HINT].fill(0));
        refused("hint", &|b| b[HINT] ^= 1);
        refused("hint positions out of order", &|b| b.swap(HINT, HINT + 1));
        refused("a hint byte past the last row's", &|b| b[HINT + 54] = 7);
        refused("a row ending past the hint", &|b| b[SIGNATURE_LEN - 1] = 56);
        refused("nothing", &|b| b.fill(0));
        refused("ones", &|b| b.fill(0xff));
        assert_eq!(pk.verify(Domain::Commit, &digest, &good), Ok(()));
        // any bytes of the length are a key. Some anyone can sign under (all zeros after the seed: t1 = 0), as if
        // their owner had given the private key away
        for b in [0, 0xff] {
            assert_eq!(VerifyingKey::from_slice(&[b; SIGN_KEY_LEN]).unwrap().verify(Domain::Commit, &digest, &good), Err(Error::BadSignature));
        }
    }

    // notes/architecture.md §3: Debug of a private key shows only the public half
    #[test]
    fn debug_redacted() {
        assert!(format!("{:?}", secret(0xab)).starts_with("SigningSecret(VerifyingKey("));
    }
}
