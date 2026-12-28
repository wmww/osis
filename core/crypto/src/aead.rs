//! XChaCha20-Poly1305 (spec/crypto.md §1): 32-byte key, 24-byte nonce, 16-byte tag.
//!
//! Invariant: one key and nonce seal one plaintext. Outside this crate nothing chooses a nonce:
//! `seal_drawn` draws one, and each fixed-nonce form (blob, wrap, section, path entry, sealed body,
//! history entry) is a function here naming the random value (`draw`) its pair is fresh by. Debug
//! builds keep a ledger of every such pair and panic at a second plaintext; it says too what opens
//! each ciphertext (`opener`), for the forensic attack.

use crate::Error;
use chacha20poly1305::aead::{Aead, AeadInPlace, KeyInit, Payload};
use chacha20poly1305::XChaCha20Poly1305;
use rand_core::CryptoRngCore;

pub const TAG_LEN: usize = 16;
pub const NONCE_LEN: usize = 24;
pub(crate) const ZERO_NONCE: [u8; NONCE_LEN] = [0; NONCE_LEN];

/// A random value that makes a key or nonce a fresh one.
pub fn draw<const N: usize>(rng: &mut dyn CryptoRngCore) -> [u8; N] {
    let mut b = [0; N];
    rng.fill_bytes(&mut b);
    ledger::drew(&b);
    b
}

/// Tests that seal again under a value they hold (a forged blob): counts it as drawn once more.
#[doc(hidden)]
pub fn drawn_again(value: &[u8]) {
    ledger::drew(value);
}

/// Ciphertext || tag. `fresh` is the drawn value (`draw`) the pair of key and nonce is fresh by.
pub(crate) fn seal(key: &[u8; 32], nonce: &[u8; NONCE_LEN], ad: &[u8], plaintext: &[u8], fresh: &[u8]) -> Result<Vec<u8>, Error> {
    ledger::sealed(key, nonce, ad, plaintext, fresh);
    let ct = XChaCha20Poly1305::new(key.into()).encrypt(nonce.into(), Payload { msg: plaintext, aad: ad }).map_err(|_| Error::TooLarge)?;
    ledger::opens(&ct, Opener { key: *key, secret: None, wraps: None });
    Ok(ct)
}

/// Seals `buf` after its first `NONCE_LEN` bytes, which become a random nonce, and adds the tag:
/// `nonce || ciphertext || tag`. A buffer built to hold a plaintext then holds none, so it needs no
/// wipe; on an error it still does.
pub fn seal_drawn(key: &[u8; 32], ad: &[u8], buf: &mut Vec<u8>, rng: &mut dyn CryptoRngCore) -> Result<(), Error> {
    let (nonce, text) = buf.split_first_chunk_mut::<NONCE_LEN>().ok_or(Error::Malformed("no room for a nonce"))?;
    rng.fill_bytes(nonce);
    let tag = XChaCha20Poly1305::new(key.into()).encrypt_in_place_detached((&*nonce).into(), ad, text).map_err(|_| Error::TooLarge)?;
    buf.extend_from_slice(&tag);
    ledger::opens(buf, Opener { key: *key, secret: None, wraps: None });
    Ok(())
}

/// What opens a ciphertext this process sealed (`opener`).
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct Opener {
    pub key: [u8; 32],
    /// The secret `key` comes from, of a wrap or section.
    pub secret: Option<[u8; 32]>,
    /// The blob whose key it is a wrap of.
    pub wraps: Option<osis_base::BlobId>,
}

impl Opener {
    /// Each opens it.
    pub fn keys(&self) -> impl Iterator<Item = [u8; 32]> {
        [Some(self.key), self.secret].into_iter().flatten()
    }
}

/// The forensic attack (`osis_store::attack`), debug builds: what opens `sealed`, a ciphertext with its
/// tag at the end; `None`: nothing sealed here.
#[doc(hidden)]
pub fn opener(sealed: &[u8]) -> Option<Opener> {
    sealed_in(sealed.last_chunk::<TAG_LEN>()?).pop().map(|x| x.1)
}

/// `opener` of every ciphertext lying in `bytes`, each with where it ends.
#[doc(hidden)]
pub fn sealed_in(bytes: &[u8]) -> Vec<(usize, Opener)> {
    ledger::sealed_in(bytes)
}

/// The key `ct` was sealed under came from `secret`; `wraps`: the blob it is a wrap of.
pub(crate) fn opens_by(ct: &[u8], key: &[u8; 32], secret: &[u8; 32], wraps: Option<osis_base::BlobId>) {
    ledger::opens(ct, Opener { key: *key, secret: Some(*secret), wraps });
}

/// What each key and nonce sealed, and what opens each ciphertext, in debug builds.
mod ledger {
    use super::{Opener, TAG_LEN};
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex, PoisonError};

    type Digest = [u8; 16];

    #[derive(Default)]
    struct Ledger {
        /// Times a value was drawn. Seeded generators draw one value again where a test copies a
        /// world or plays one seed twice: each draw stands for a world of its own, so a pair may
        /// seal as many plaintexts as its value was drawn times, and one where it never was.
        drawn: HashMap<Digest, u32>,
        sealed: HashMap<Digest, Vec<Digest>>,
        /// By tag, a number (looked up at every byte of what an attack recovers).
        openers: HashMap<u64, ([u8; TAG_LEN], Opener), osis_base::hash::Ids>,
    }

    static LEDGER: LazyLock<Mutex<Ledger>> = LazyLock::new(Mutex::default);

    fn digest(parts: &[&[u8]]) -> Digest {
        let mut h = blake3::Hasher::new();
        for p in parts {
            h.update(&(p.len() as u64).to_le_bytes()).update(p);
        }
        let mut d = Digest::default();
        h.finalize_xof().fill(&mut d);
        d
    }

    pub fn drew(value: &[u8]) {
        if cfg!(debug_assertions) {
            *LEDGER.lock().unwrap_or_else(PoisonError::into_inner).drawn.entry(digest(&[value])).or_default() += 1;
        }
    }

    pub fn opens(ct: &[u8], by: Opener) {
        if cfg!(debug_assertions)
            && let Some(tag) = ct.last_chunk()
        {
            let mut l = LEDGER.lock().unwrap_or_else(PoisonError::into_inner);
            // sealed again (a copy, a section made anew), it opens as before
            if by.secret.is_some() || !l.openers.contains_key(&short(tag)) {
                l.openers.insert(short(tag), (*tag, by));
            }
        }
    }

    pub fn sealed_in(bytes: &[u8]) -> Vec<(usize, Opener)> {
        let l = LEDGER.lock().unwrap_or_else(PoisonError::into_inner);
        let tags = bytes.windows(TAG_LEN).zip(TAG_LEN..);
        tags.filter_map(|(w, end)| l.openers.get(&short(w.first_chunk()?)).filter(|x| x.0 == w).map(|x| (end, x.1))).collect()
    }

    fn short(tag: &[u8; TAG_LEN]) -> u64 {
        u128::from_le_bytes(*tag) as u64
    }

    pub fn sealed(key: &[u8], nonce: &[u8], ad: &[u8], plaintext: &[u8], fresh: &[u8]) {
        if !cfg!(debug_assertions) {
            return;
        }
        let (pair, text, fresh) = (digest(&[key, nonce]), digest(&[ad, plaintext]), digest(&[fresh]));
        let mut l = LEDGER.lock().unwrap_or_else(PoisonError::into_inner);
        let worlds = l.drawn.get(&fresh).map_or(1, |n| *n as usize);
        let texts = l.sealed.entry(pair).or_default();
        if !texts.contains(&text) {
            texts.push(text);
            let n = texts.len();
            drop(l);
            assert!(n <= worlds, "one key and nonce seal {n} plaintexts, drawn {worlds} times (spec/crypto.md §1)");
        }
    }
}

pub fn open(key: &[u8; 32], nonce: &[u8; NONCE_LEN], ad: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, Error> {
    XChaCha20Poly1305::new(key.into())
        .decrypt(nonce.into(), Payload { msg: ciphertext, aad: ad })
        .map_err(|_| Error::Decrypt)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        osis_base::hex::decode(s).unwrap()
    }

    // spec/crypto.md §1: XChaCha20-Poly1305 (draft-irtf-cfrg-xchacha-03 §A.3.1).
    #[test]
    fn xchacha_known_answer() {
        let key: [u8; 32] = hex("808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f").try_into().unwrap();
        let nonce: [u8; 24] = hex("404142434445464748494a4b4c4d4e4f5051525354555657").try_into().unwrap();
        let ad = hex("50515253c0c1c2c3c4c5c6c7");
        let pt = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";
        let ct = hex(concat!(
            "bd6d179d3e83d43b9576579493c0e939572a1700252bfaccbed2902c21396cbb",
            "731c7f1b0b4aa6440bf3a82f4eda7e39ae64c6708c54c216cb96b72e1213b452",
            "2f8c9ba40db5d945b11b69b982c1bb9e3f3fac2bc369488f76b2383565d3fff9",
            "21f9664c97637da9768812f615c68b13b52e",
            "c0875924c1c7987947deafd8780acf49"
        ));
        assert_eq!(seal(&key, &nonce, &ad, pt, b"").unwrap(), ct);
        let mut buf = [&[0; NONCE_LEN][..], pt].concat();
        seal_drawn(&key, &ad, &mut buf, &mut crate::SeededRng::from_u64(1)).unwrap();
        let (n, sealed) = buf.split_first_chunk().unwrap();
        assert_eq!(seal(&key, n, &ad, pt, b"").unwrap(), sealed, "a drawn nonce: the same ciphertext and tag");
        assert_eq!(open(&key, &nonce, &ad, &ct).unwrap(), pt);
        assert_eq!(open(&key, &nonce, b"", &ct), Err(Error::Decrypt));
        assert_eq!(open(&key, &nonce, &ad, &ct[..10]), Err(Error::Decrypt));
    }

    // spec/crypto.md §1: one key and nonce seal one plaintext under one AD. The ledger's control: it
    // refuses a second, sees the AD, and lets a value drawn again (a copied world's) seal again.
    #[test]
    fn a_second_plaintext_under_one_key_and_nonce_panics() {
        let refused = |k: [u8; 32], ad: &'static [u8], pt: &'static [u8]| std::panic::catch_unwind(move || seal(&k, &ZERO_NONCE, ad, pt, &k)).is_err();
        let k = [0xa1; 32];
        assert!(!refused(k, b"", b"one") && !refused(k, b"", b"one"), "the same again");
        assert!(refused(k, b"", b"two"));
        assert!(refused([0xa1; 32], b"ad", b"one"));
        let mut rng = crate::SeededRng::from_u64(0xa2);
        let mut copy = rng.test_copy();
        let (a, b) = (draw::<32>(&mut rng), draw::<32>(&mut copy));
        assert_eq!(a, b);
        assert!(!refused(a, b"", b"one") && !refused(b, b"", b"two"), "two worlds");
        assert!(refused(a, b"", b"three"));
    }
}
