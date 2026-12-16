//! XChaCha20-Poly1305 (spec/crypto.md §1): 32-byte key, 24-byte nonce, 16-byte tag.
//!
//! Invariant: one key and nonce seal one plaintext. Outside this crate nothing chooses a nonce:
//! `seal_drawn` draws one, and each fixed-nonce form (blob, wrap, section, path entry, box body,
//! history entry) is a function here naming the random value (`draw`) its pair is fresh by. Debug
//! builds keep a ledger of every such pair and panic at a second plaintext.

use crate::Error;
use zeroize::Zeroizing;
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
    XChaCha20Poly1305::new(key.into())
        .encrypt(nonce.into(), Payload { msg: plaintext, aad: ad })
        .map_err(|_| Error::TooLarge)
}

/// Seals `buf` after its first `NONCE_LEN` bytes, which become a random nonce, and adds the tag:
/// `nonce || ciphertext || tag`. A buffer built to hold a plaintext then holds none, so it needs no
/// wipe; on an error it still does.
pub fn seal_drawn(key: &[u8; 32], ad: &[u8], buf: &mut Vec<u8>, rng: &mut dyn CryptoRngCore) -> Result<(), Error> {
    let (nonce, text) = buf.split_first_chunk_mut::<NONCE_LEN>().ok_or(Error::Malformed("no room for a nonce"))?;
    rng.fill_bytes(nonce);
    let tag = XChaCha20Poly1305::new(key.into()).encrypt_in_place_detached((&*nonce).into(), ad, text).map_err(|_| Error::TooLarge)?;
    buf.extend_from_slice(&tag);
    Ok(())
}

/// What each key and nonce sealed, in debug builds.
mod ledger {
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

/// XChaCha20's keystream under one key and nonce, its HChaCha20 step done once: plaintext bytes
/// of ciphertexts sealed under them, NOT authenticated, and `open`'s tag check alone. Forensic
/// tests only (`osis_store::attack` tries hundreds of thousands of candidate keys): a byte every
/// plaintext of its kind has (a padded one ends in 0x80 or 0x00) rules a key out without
/// `open`'s pass over the whole ciphertext. Scalar ChaCha20 and Poly1305 (RFC 8439), a block at a
/// time: the crates' wide backends set up for long messages cost several times one block.
#[doc(hidden)]
pub struct Keystream {
    subkey: Zeroizing<[u32; 8]>,
    /// ChaCha20's nonce words: zero, then the last 8 bytes of XChaCha's.
    nonce: [u32; 3],
    /// The message's first keystream block (block 1), once asked.
    first: std::sync::OnceLock<[u32; 16]>,
}

/// ChaCha20's 20 rounds over `s` (RFC 8439 §2.3), no feed-forward.
fn rounds(s: &mut [u32; 16]) {
    #[inline(always)]
    fn q(a: u32, b: u32, c: u32, d: u32) -> (u32, u32, u32, u32) {
        let a = a.wrapping_add(b);
        let d = (d ^ a).rotate_left(16);
        let c = c.wrapping_add(d);
        let b = (b ^ c).rotate_left(12);
        let a = a.wrapping_add(b);
        let d = (d ^ a).rotate_left(8);
        let c = c.wrapping_add(d);
        (a, (b ^ c).rotate_left(7), c, d)
    }
    let [mut x0, mut x1, mut x2, mut x3, mut x4, mut x5, mut x6, mut x7, mut x8, mut x9, mut x10, mut x11, mut x12, mut x13, mut x14, mut x15] = *s;
    for _ in 0..10 {
        (x0, x4, x8, x12) = q(x0, x4, x8, x12);
        (x1, x5, x9, x13) = q(x1, x5, x9, x13);
        (x2, x6, x10, x14) = q(x2, x6, x10, x14);
        (x3, x7, x11, x15) = q(x3, x7, x11, x15);
        (x0, x5, x10, x15) = q(x0, x5, x10, x15);
        (x1, x6, x11, x12) = q(x1, x6, x11, x12);
        (x2, x7, x8, x13) = q(x2, x7, x8, x13);
        (x3, x4, x9, x14) = q(x3, x4, x9, x14);
    }
    *s = [x0, x1, x2, x3, x4, x5, x6, x7, x8, x9, x10, x11, x12, x13, x14, x15];
}

/// The ChaCha20 state of `key` and `words` (counter and nonce, or HChaCha20's 16-byte input).
fn state(key: &[u32; 8], words: [u32; 4]) -> [u32; 16] {
    let mut s = [0x6170_7865, 0x3320_646e, 0x7962_2d32, 0x6b20_6574, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    s[4..12].copy_from_slice(key);
    s[12..].copy_from_slice(&words);
    s
}

fn le_words<const N: usize>(b: &[u8]) -> [u32; N] {
    std::array::from_fn(|i| b.get(i * 4..i * 4 + 4).and_then(|w| w.try_into().ok()).map_or(0, u32::from_le_bytes))
}

impl Keystream {
    pub fn new(key: &[u8; 32], nonce: &[u8; NONCE_LEN]) -> Keystream {
        // HChaCha20 (draft-irtf-cfrg-xchacha-03 §2.2): the rounds' words 0-3 and 12-15
        let mut s = state(&le_words(key), le_words(nonce));
        rounds(&mut s);
        let subkey = Zeroizing::new([s[0], s[1], s[2], s[3], s[12], s[13], s[14], s[15]]);
        zeroize::Zeroize::zeroize(&mut s);
        let [_, n1, n2] = le_words::<3>(nonce.get(12..).unwrap_or_default());
        Keystream { subkey, nonce: [0, n1, n2], first: std::sync::OnceLock::new() }
    }

    /// The keystream of a key sealing under nonce zero.
    pub fn zero(key: &[u8; 32]) -> Keystream {
        Keystream::new(key, &ZERO_NONCE)
    }

    /// Keystream block `counter`'s words (block 0 is the Poly1305 key; the message starts at
    /// block 1).
    fn block(&self, counter: u32) -> [u32; 16] {
        let [_, n1, n2] = self.nonce;
        let init = state(&self.subkey, [counter, 0, n1, n2]);
        let mut s = init;
        rounds(&mut s);
        for (x, i) in s.iter_mut().zip(init) {
            *x = x.wrapping_add(i);
        }
        s
    }

    /// The one-time Poly1305 key (block 0): forensic tests building a ciphertext that
    /// authenticates under two keys (Poly1305 commits to no key).
    pub fn poly_key(&self) -> [u8; 32] {
        let mut key = [0u8; 32];
        for (k, w) in key.as_chunks_mut::<4>().0.iter_mut().zip(self.block(0)) {
            *k = w.to_le_bytes();
        }
        key
    }

    /// Keystream byte `i` of the message.
    pub fn byte(&self, i: usize) -> u8 {
        let at = |b: &[u32; 16]| b.get(i % 64 / 4).map_or(0, |w| (w >> (8 * (i % 4))) as u8);
        if i < 64 {
            return at(self.first.get_or_init(|| self.block(1)));
        }
        // a message past 2^38 bytes has no such byte under one nonce
        u32::try_from(i / 64 + 1).map_or(0, |c| at(&self.block(c)))
    }

    /// Plaintext byte `i` of `ciphertext` (with its tag); `None`: the plaintext has no byte `i`.
    pub fn plain_byte(&self, ciphertext: &[u8], i: usize) -> Option<u8> {
        if i >= ciphertext.len().checked_sub(TAG_LEN)? {
            return None;
        }
        Some(ciphertext.get(i)? ^ self.byte(i))
    }

    /// The last plaintext byte.
    pub fn last_plain_byte(&self, ciphertext: &[u8]) -> Option<u8> {
        self.plain_byte(ciphertext, ciphertext.len().checked_sub(TAG_LEN + 1)?)
    }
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

    // The unauthenticated first and last bytes are the
    // plaintext's, at every length across block boundaries
    #[test]
    fn keystream_bytes_are_the_plaintexts() {
        // bytes all distinct: a key or nonce byte out of place shows
        let key: [u8; 32] = std::array::from_fn(|i| i as u8 * 7 + 1);
        let nonce: [u8; NONCE_LEN] = std::array::from_fn(|i| i as u8 * 5 + 100);
        for n in 0..200usize {
            let pt: Vec<u8> = (0..n).map(|i| (i * 7 + n) as u8).collect();
            let nonce = [&nonce[..23], &[n as u8]].concat().try_into().unwrap();
            let ct = seal(&key, &nonce, b"ad", &pt, b"").unwrap();
            let ks = Keystream::new(&key, &nonce);
            assert_eq!(ks.last_plain_byte(&ct), pt.last().copied(), "length {n}");
            assert_eq!(ks.plain_byte(&ct, 0), pt.first().copied(), "length {n}");
            assert_eq!(ks.plain_byte(&ct, n), None);
        }
        assert_eq!(Keystream::new(&key, &nonce).last_plain_byte(&[0; TAG_LEN]), None);
    }
}
