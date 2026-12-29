//! Seals of read keys and of actors' seeds (spec/keys.md §3, spec/actors.md §7, spec/wire.md §7), and what is encrypted under a
//! read key of a thing beside its content: history entries, hidden values, padded parts. What a seal names and
//! which keys an entry carries are osis-keys'; this module seals and opens the bytes.

use crate::aead::{self, TAG_LEN, ZERO_NONCE};
use crate::kdf::{self, kdf};
use crate::{Error, KemPublicKey, KemSecret, Secret32, open_sealed, seal};
use osis_base::{ActorId, ActorKeyId, KeyId, Limits, Tid, Value, decode, encode};
use rand_core::CryptoRng;
use zeroize::Zeroizing;

/// The case of a suite 1 `sealed` value (spec/wire.md §3).
const CASE_1: u64 = 1;

/// What a seal is of and to: the secret `key` names of `of`, a thing's read key or the seed of an actor's key, to `actor`,
/// sealed to its keys `to` (ascending).
#[derive(Clone, Copy, Debug)]
pub struct SealSlot<'a> {
    /// The bytes of the thing's tid, or of the actor's ID.
    pub of: &'a [u8],
    pub key: &'a [u8; 32],
    pub actor: &'a ActorId,
    pub to: &'a [ActorKeyId],
}

impl SealSlot<'_> {
    /// How many keys it takes to open, where the names are in order.
    fn layers(&self) -> Result<usize, Error> {
        if self.actor.is_public() || self.to.is_empty() || !self.to.is_sorted_by(|a, b| a < b) {
            return Err(Error::Malformed("what a seal is to"));
        }
        Ok(self.to.len())
    }
    /// AD `[of, key, actor, [key*]]`.
    pub fn ad(&self) -> Vec<u8> {
        let to = self.to.iter().map(|k| Value::bytes(&k.0)).collect();
        encode(&Value::List(vec![Value::bytes(self.of), Value::bytes(self.key), Value::bytes(self.actor.as_bytes()), Value::List(to)]))
    }
}

/// Seals `secret` to every one of `to`, in the order of the slot's names: the last name's
/// innermost, so that only all of them together open it (a joint seal). A `sealed` value.
pub fn make_seal(slot: &SealSlot, to: &[&KemPublicKey], secret: &Secret32, rng: &mut dyn CryptoRng) -> Result<Value, Error> {
    if slot.layers()? != to.len() {
        return Err(Error::Malformed("seal recipients"));
    }
    let ad = slot.ad();
    let mut payload = Zeroizing::new(secret.expose().to_vec());
    let mut out = None;
    for pk in to.iter().rev() {
        let v = Value::Enum(CASE_1, Some(Box::new(Value::Bytes(seal(pk, &ad, &payload, rng)?))));
        payload = Zeroizing::new(encode(&v));
        out = Some(v);
    }
    out.ok_or(Error::Malformed("seal recipients"))
}

/// Opens a seal with the KEM secret of each key its slot names, in that order.
pub fn open_seal(slot: &SealSlot, with: &[&KemSecret], sealed: &Value) -> Result<Secret32, Error> {
    if slot.layers()? != with.len() {
        return Err(Error::Malformed("seal recipients"));
    }
    let ad = slot.ad();
    let mut value = sealed.clone();
    let mut left = with.len();
    for sk in with {
        let payload = open_sealed(sk, &ad, &sealed_bytes(&value)?)?;
        left -= 1;
        if left == 0 {
            return read_key(&payload);
        }
        value = decode(&payload, &Limits::DEFAULT).map_err(|_| Error::Malformed("joint seal"))?;
    }
    Err(Error::Malformed("seal recipients"))
}

/// The public's seal: the key itself.
pub fn public_seal(secret: &Secret32) -> Value {
    Value::bytes(secret.expose())
}

pub fn open_public_seal(v: &Value) -> Result<Secret32, Error> {
    read_key(v.as_bytes().ok_or(Error::Malformed("public seal"))?)
}

/// The bytes of a `sealed` value; another case parks.
pub fn sealed_bytes(v: &Value) -> Result<Vec<u8>, Error> {
    match v {
        Value::Enum(CASE_1, Some(p)) => Ok(p.as_bytes().ok_or(Error::Malformed("sealed"))?.to_vec()),
        Value::Enum(c, _) => Err(Error::UnknownSuite(*c)),
        _ => Err(Error::Malformed("sealed")),
    }
}

fn read_key(b: &[u8]) -> Result<Secret32, Error> {
    Ok(Secret32::from_bytes(b.try_into().map_err(|_| Error::Malformed("sealed key length"))?))
}

/// A history entry's random nonce. Invariant: a key has an entry per rotation, grant and add, each
/// its own plaintext, so each is under a key of its own.
pub const HISTORY_NONCE_LEN: usize = 16;

fn history_key(key: &Secret32, nonce: &[u8; HISTORY_NONCE_LEN]) -> Secret32 {
    kdf(kdf::HISTORY, key.expose(), nonce)
}

fn history_ad(thing: &Tid, id: &KeyId) -> Vec<u8> {
    encode(&Value::List(vec![Value::bytes(thing.as_bytes()), Value::bytes(&id.0)]))
}

/// What a history entry holds of one key: the rest of its ID's hash (spec/wire.md §7 Key ID), by
/// which its opener checks the secret against the name, and the secret.
pub type Carried = ([u8; 32], Secret32);

/// An entry at `key` (`id`) of `thing` holding `carried` in the order of the names beside it.
pub fn seal_history(thing: &Tid, id: &KeyId, key: &Secret32, carried: &[Carried], rng: &mut dyn CryptoRng) -> Result<([u8; HISTORY_NONCE_LEN], Vec<u8>), Error> {
    let nonce = aead::draw(rng);
    let mut pt = Zeroizing::new(Vec::with_capacity(64 * carried.len()));
    for (rest, s) in carried {
        pt.extend_from_slice(rest);
        pt.extend_from_slice(s.expose());
    }
    Ok((nonce, aead::seal(history_key(key, &nonce).expose(), &ZERO_NONCE, &history_ad(thing, id), &pt, &nonce)?))
}

/// The `count` keys an entry holds.
pub fn open_history(thing: &Tid, id: &KeyId, key: &Secret32, nonce: &[u8; HISTORY_NONCE_LEN], count: usize, sealed: &[u8]) -> Result<Vec<Carried>, Error> {
    let pt = Zeroizing::new(aead::open(history_key(key, nonce).expose(), &ZERO_NONCE, &history_ad(thing, id), sealed)?);
    let (halves, left) = pt.as_chunks::<32>();
    let (pairs, odd) = halves.as_chunks::<2>();
    if pairs.len() != count || !left.is_empty() || !odd.is_empty() {
        return Err(Error::Malformed("history length"));
    }
    Ok(pairs.iter().map(|[rest, s]| (*rest, Secret32::from_bytes(*s))).collect())
}

/// Bytes `nonce || AEAD` takes beside its plaintext.
const UNDER_OVERHEAD: usize = HISTORY_NONCE_LEN + TAG_LEN;

/// `nonce || AEAD` under a key of its own, `kdf(purpose, key, nonce)`.
fn seal_under(purpose: &str, key: &Secret32, ad: &[u8], plaintext: &[u8], rng: &mut dyn CryptoRng) -> Result<Vec<u8>, Error> {
    let nonce: [u8; HISTORY_NONCE_LEN] = aead::draw(rng);
    let mut out = nonce.to_vec();
    out.extend(aead::seal(kdf(purpose, key.expose(), &nonce).expose(), &ZERO_NONCE, ad, plaintext, &nonce)?);
    Ok(out)
}

fn open_under(purpose: &str, key: &Secret32, ad: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
    let (nonce, ct) = sealed.split_at_checked(HISTORY_NONCE_LEN).ok_or(Error::Malformed("no nonce"))?;
    aead::open(kdf(purpose, key.expose(), nonce).expose(), &ZERO_NONCE, ad, ct).map(Zeroizing::new)
}

/// The length to which a padded part of `len` bytes, its marker among them, is brought (spec/crypto.md §4 Inner author, Told).
type Pad = fn(usize) -> Option<usize>;

fn power_of_two(len: usize) -> Option<usize> {
    len.checked_next_power_of_two()
}
/// 64 KiB, then each time four times that, within what a blob holds.
fn coarse(len: usize) -> Option<usize> {
    std::iter::successors(Some(64 * osis_base::format::KIB), |n| n.checked_mul(4)).take_while(|n| *n < osis_base::format::MAX_BLOB).find(|n| len <= *n)
}

/// Bytes of what a succession tells sealed, of a plaintext of `len` bytes; `None`: it is too large for any, and its writer leaves
/// something out.
pub fn told_len(len: usize) -> Option<usize> {
    Some(coarse(len.checked_add(1)?)? + UNDER_OVERHEAD)
}

/// A padded part: what those with a read key of one thing learn of a commit on another. Nothing names the key, so a reader
/// tries those it holds.
fn seal_padded(purpose: &str, pad: Pad, key: &Secret32, ad: &[u8], plaintext: &[u8], rng: &mut dyn CryptoRng) -> Result<Vec<u8>, Error> {
    let len = pad(plaintext.len().saturating_add(1)).ok_or(Error::TooLarge)?;
    let mut padded = Zeroizing::new(Vec::with_capacity(len));
    padded.extend_from_slice(plaintext);
    padded.push(0x80);
    padded.resize(len, 0);
    seal_under(purpose, key, ad, &padded, rng)
}

fn open_padded(purpose: &str, pad: Pad, key: &Secret32, ad: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
    let mut b = open_under(purpose, key, ad, sealed)?;
    let end = b.iter().rposition(|x| *x != 0).ok_or(Error::BadPadding)?;
    if b.get(end) != Some(&0x80) || pad(end + 1) != Some(b.len()) {
        return Err(Error::BadPadding);
    }
    b.truncate(end);
    Ok(b)
}

/// A value of aspect `ak` of `thing` that its readers alone see, under read key `key`, named `id` (spec/crypto.md §4
/// Hidden value).
pub fn seal_hidden(thing: &Tid, ak: &str, id: &KeyId, key: &Secret32, plaintext: &[u8], rng: &mut dyn CryptoRng) -> Result<Vec<u8>, Error> {
    seal_under(kdf::HIDDEN, key, &hidden_ad(thing, ak, id), plaintext, rng)
}

pub fn open_hidden(thing: &Tid, ak: &str, id: &KeyId, key: &Secret32, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
    open_under(kdf::HIDDEN, key, &hidden_ad(thing, ak, id), sealed)
}

fn hidden_ad(thing: &Tid, ak: &str, id: &KeyId) -> Vec<u8> {
    encode(&Value::List(vec![Value::bytes(thing.as_bytes()), Value::Str(ak.into()), Value::bytes(&id.0)]))
}

/// Who made a commit, under a read key of the thing behind its author (spec/crypto.md §4 Inner author). `of`: the hash its
/// inner authors sign (spec/wire.md §4).
pub fn seal_inner_author(of: &[u8; 32], key: &Secret32, plaintext: &[u8], rng: &mut dyn CryptoRng) -> Result<Vec<u8>, Error> {
    seal_padded(kdf::INNER_AUTHOR, power_of_two, key, of, plaintext, rng)
}

pub fn open_inner_author(of: &[u8; 32], key: &Secret32, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
    open_padded(kdf::INNER_AUTHOR, power_of_two, key, of, sealed)
}

/// What a succession of `actor` tells those behind it, under a read key of their thing (spec/crypto.md §4 Told).
pub fn seal_told(actor: &ActorId, key: &Secret32, plaintext: &[u8], rng: &mut dyn CryptoRng) -> Result<Vec<u8>, Error> {
    seal_padded(kdf::TOLD, coarse, key, actor.as_bytes(), plaintext, rng)
}

pub fn open_told(actor: &ActorId, key: &Secret32, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
    open_padded(kdf::TOLD, coarse, key, actor.as_bytes(), sealed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SeededRng;

    fn sec(b: u8) -> Secret32 {
        Secret32::from_bytes([b; 32])
    }
    fn kem(b: u8) -> KemSecret {
        KemSecret::derive(&sec(b))
    }
    const THING: Tid = Tid::from_bytes([1; 24]);
    const T2: Tid = Tid::from_bytes([2; 24]);
    const M: ActorId = ActorId::from_bytes([2; 32]);
    const M2: ActorId = ActorId::from_bytes([3; 32]);
    const KEY: KeyId = KeyId([9; 32]);

    // spec/keys.md §3: a joint seal opens only with every key it names, in order, and only as the seal
    // of its owner, key, actor and names
    #[test]
    fn a_joint_seal_takes_every_key() {
        let mut rng = SeededRng::from_u64(0);
        let (a, b) = (kem(1), kem(2));
        let to = [ActorKeyId([1; 32]), ActorKeyId([2; 32])];
        let slot = SealSlot { of: THING.as_bytes(), key: &KEY.0, actor: &M, to: &to };
        let v = make_seal(&slot, &[a.public(), b.public()], &sec(7), &mut rng).unwrap();
        assert_eq!(open_seal(&slot, &[&a, &b], &v), Ok(sec(7)));
        for with in [[&b, &a], [&a, &a], [&b, &b]] {
            assert!(open_seal(&slot, &with, &v).is_err());
        }
        let one = SealSlot { to: &to[..1], ..slot };
        assert!(open_seal(&one, &[&a], &v).is_err(), "one key of two, named alone");
        for other in [SealSlot { of: M.as_bytes(), ..slot }, SealSlot { key: &[8; 32], ..slot }, SealSlot { actor: &M2, ..slot }] {
            assert_eq!(open_seal(&other, &[&a, &b], &v), Err(Error::Decrypt));
        }
    }

    // spec/wire.md §7: a seal names at least one key of its actor, ascending, and the public is
    // sealed nothing; another `sealed` case parks
    #[test]
    fn what_a_seal_names() {
        let mut rng = SeededRng::from_u64(0);
        let a = kem(1);
        let (k1, k2) = (ActorKeyId([1; 32]), ActorKeyId([2; 32]));
        let one = [k1];
        let slot = SealSlot { of: THING.as_bytes(), key: &KEY.0, actor: &M, to: &one };
        assert_eq!(open_seal(&slot, &[&a], &Value::Enum(2, None)), Err(Error::UnknownSuite(2)));
        let bad = Err(Error::Malformed("what a seal is to"));
        let pk = a.public();
        assert_eq!(make_seal(&SealSlot { to: &[], ..slot }, &[], &sec(7), &mut rng), bad);
        assert_eq!(make_seal(&SealSlot { to: &[k2, k1], ..slot }, &[pk, pk], &sec(7), &mut rng), bad);
        assert_eq!(make_seal(&SealSlot { actor: &ActorId::PUBLIC, ..slot }, &[pk], &sec(7), &mut rng), bad);
        assert_eq!(open_public_seal(&public_seal(&sec(7))), Ok(sec(7)));
    }

    // spec/crypto.md §4: a hidden value opens in its place alone, a padded part for its commit or actor alone
    #[test]
    fn hidden_values_and_padded_parts() {
        let mut rng = SeededRng::from_u64(0);
        let v = seal_hidden(&THING, "seeds.0", &KEY, &sec(1), b"x", &mut rng).unwrap();
        assert_eq!(open_hidden(&THING, "seeds.0", &KEY, &sec(1), &v).unwrap()[..], *b"x");
        for (t, ak, k, s) in [(T2, "seeds.0", KEY, 1), (THING, "actor.0", KEY, 1), (THING, "seeds.0", KeyId([8; 32]), 1), (THING, "seeds.0", KEY, 2)] {
            assert_eq!(open_hidden(&t, ak, &k, &sec(s), &v), Err(Error::Decrypt));
        }
        // a padded part shows its size alone, to the power of two
        for (n, len) in [(0, 1), (1, 2), (3, 4), (4, 8), (4095, 4096), (4096, 8192)] {
            let m = seal_inner_author(&[1; 32], &sec(1), &vec![7; n], &mut rng).unwrap();
            assert_eq!(m.len(), len + UNDER_OVERHEAD, "{n}");
            assert_eq!(open_inner_author(&[1; 32], &sec(1), &m).unwrap()[..], vec![7; n]);
            assert_eq!((open_inner_author(&[2; 32], &sec(1), &m), open_inner_author(&[1; 32], &sec(2), &m)), (Err(Error::Decrypt), Err(Error::Decrypt)));
        }
        assert_eq!(open_inner_author(&[1; 32], &sec(1), &[0; 15]), Err(Error::Malformed("no nonce")));
        for padded in [&[0, 0][..], &[7, 0x80, 0, 0, 0, 0, 0, 0], &[7, 1]] {
            let m = seal_under(kdf::INNER_AUTHOR, &sec(1), &[1; 32], padded, &mut rng).unwrap();
            assert_eq!(open_inner_author(&[1; 32], &sec(1), &m), Err(Error::BadPadding));
        }
        let t = seal_told(&M, &sec(1), b"x", &mut rng).unwrap();
        assert_eq!(open_told(&M, &sec(1), &t).unwrap()[..], *b"x");
        assert_eq!(open_told(&M2, &sec(1), &t), Err(Error::Decrypt));
        let kib = |n: usize| n * 1024;
        assert_eq!(t.len(), kib(64) + UNDER_OVERHEAD);
        assert_eq!([1, kib(64) - 1, kib(64), kib(256), kib(4096) - 1].map(told_len), [64, 64, 256, 1024, 4096].map(|k| Some(kib(k) + UNDER_OVERHEAD)));
        assert_eq!((told_len(kib(4096)), seal_told(&M, &sec(1), &vec![0; kib(4096)], &mut rng)), (None, Err(Error::TooLarge)));
    }

    // spec/wire.md §7: two entries at one key are under two keys, each bound to its thing and key
    #[test]
    fn history_entries() {
        let mut rng = SeededRng::from_u64(0);
        let carried = [([4; 32], sec(2)), ([5; 32], sec(3))];
        let (n1, b1) = seal_history(&THING, &KEY, &sec(1), &carried, &mut rng).unwrap();
        let (n2, b2) = seal_history(&THING, &KEY, &sec(1), &carried, &mut rng).unwrap();
        assert!(n1 != n2 && b1 != b2);
        assert_eq!(open_history(&THING, &KEY, &sec(1), &n1, 2, &b1), Ok(carried.to_vec()));
        assert_eq!(open_history(&THING, &KEY, &sec(1), &n2, 2, &b1), Err(Error::Decrypt));
        assert_eq!(open_history(&THING, &KeyId([8; 32]), &sec(1), &n1, 2, &b1), Err(Error::Decrypt));
        assert_eq!(open_history(&THING, &KEY, &sec(1), &n1, 3, &b1), Err(Error::Malformed("history length")));
    }
}
