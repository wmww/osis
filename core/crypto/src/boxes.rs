//! Boxes and history entries of a thing's read keys (spec/keys.md §3, §7, spec/wire.md §7). What a
//! box names and which keys an entry carries are osis-keys'; this module seals and opens the bytes.

use crate::aead::{self, ZERO_NONCE};
use crate::kdf::{self, kdf};
use crate::{Error, KemPublicKey, KemSecret, Secret32, open_sealed, seal};
use osis_base::{Actor, KeyId, Limits, Tid, Value, decode, encode};
use rand_core::CryptoRngCore;
use zeroize::Zeroizing;

/// The case of a suite 1 `sealed` value (spec/wire.md §3).
const CASE_1: u64 = 1;

/// What a box is of and to: the key `key` of `thing`, to `actor`, sealed to the actor's keys
/// `to` (ascending; none for a key actor, whose one key is its own).
#[derive(Clone, Copy, Debug)]
pub struct BoxSlot<'a> {
    pub thing: &'a Tid,
    pub key: &'a KeyId,
    pub actor: &'a Actor,
    pub to: &'a [KeyId],
}

impl BoxSlot<'_> {
    /// How many keys it takes to open, where the names are in order.
    fn layers(&self) -> Result<usize, Error> {
        let ordered = self.to.iter().zip(self.to.iter().skip(1)).all(|(a, b)| a < b);
        match self.actor {
            Actor::Key(_) if self.to.is_empty() => Ok(1),
            Actor::Thing(t) if *t != Tid::PUBLIC && !self.to.is_empty() && ordered => Ok(self.to.len()),
            _ => Err(Error::Malformed("what a box is sealed to")),
        }
    }
    /// AD `[thing, key, actor, [key*]]`.
    pub fn ad(&self) -> Vec<u8> {
        let actor = match self.actor {
            Actor::Thing(t) => Value::bytes(t.as_bytes()),
            Actor::Key(k) => Value::bytes(&k.0),
        };
        let to = self.to.iter().map(|k| Value::bytes(&k.0)).collect();
        encode(&Value::List(vec![Value::bytes(self.thing.as_bytes()), Value::bytes(&self.key.0), actor, Value::List(to)]))
    }
}

/// Seals read key `secret` to every one of `to`, in the order of the slot's names: the last name's
/// innermost, so that only all of them together open it (a joint box). A `sealed` value.
pub fn seal_box(slot: &BoxSlot, to: &[&KemPublicKey], secret: &Secret32, rng: &mut dyn CryptoRngCore) -> Result<Value, Error> {
    if slot.layers()? != to.len() {
        return Err(Error::Malformed("box recipients"));
    }
    let ad = slot.ad();
    let mut payload = Zeroizing::new(secret.expose().to_vec());
    let mut out = None;
    for pk in to.iter().rev() {
        let v = Value::Enum(CASE_1, Some(Box::new(Value::Bytes(seal(pk, &ad, &payload, rng)?))));
        payload = Zeroizing::new(encode(&v));
        out = Some(v);
    }
    out.ok_or(Error::Malformed("box recipients"))
}

/// Opens a box with the KEM secret of each key its slot names, in that order.
pub fn open_box(slot: &BoxSlot, with: &[&KemSecret], sealed: &Value) -> Result<Secret32, Error> {
    if slot.layers()? != with.len() {
        return Err(Error::Malformed("box recipients"));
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
        value = decode(&payload, &Limits::DEFAULT).map_err(|_| Error::Malformed("joint box"))?;
    }
    Err(Error::Malformed("box recipients"))
}

/// The public's box: the key itself.
pub fn public_box(secret: &Secret32) -> Value {
    Value::bytes(secret.expose())
}

pub fn open_public_box(v: &Value) -> Result<Secret32, Error> {
    read_key(v.as_bytes().ok_or(Error::Malformed("public box"))?)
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
    Ok(Secret32::from_bytes(b.try_into().map_err(|_| Error::Malformed("boxed key length"))?))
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
pub fn seal_history(thing: &Tid, id: &KeyId, key: &Secret32, carried: &[Carried], rng: &mut dyn CryptoRngCore) -> Result<([u8; HISTORY_NONCE_LEN], Vec<u8>), Error> {
    let nonce = aead::draw(rng);
    let mut pt = Zeroizing::new(Vec::with_capacity(64 * carried.len()));
    for (rest, s) in carried {
        pt.extend_from_slice(rest);
        pt.extend_from_slice(s.expose());
    }
    Ok((nonce, aead::seal(history_key(key, &nonce).expose(), &ZERO_NONCE, &history_ad(thing, id), &pt, &nonce)?))
}

/// The `count` keys an entry holds.
pub fn open_history(thing: &Tid, id: &KeyId, key: &Secret32, nonce: &[u8; HISTORY_NONCE_LEN], count: usize, boxed: &[u8]) -> Result<Vec<Carried>, Error> {
    let pt = Zeroizing::new(aead::open(history_key(key, nonce).expose(), &ZERO_NONCE, &history_ad(thing, id), boxed)?);
    let (halves, left) = pt.as_chunks::<32>();
    let (pairs, odd) = halves.as_chunks::<2>();
    if pairs.len() != count || !left.is_empty() || !odd.is_empty() {
        return Err(Error::Malformed("history length"));
    }
    Ok(pairs.iter().map(|[rest, s]| (*rest, Secret32::from_bytes(*s))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SeededRng;
    use osis_base::KeyActorId;

    fn sec(b: u8) -> Secret32 {
        Secret32::from_bytes([b; 32])
    }
    fn kem(b: u8) -> KemSecret {
        KemSecret::derive(&sec(b))
    }
    const THING: Tid = Tid::from_bytes([1; 15]);
    const M: Actor = Actor::Thing(Tid::from_bytes([2; 15]));
    const KEY: KeyId = KeyId([9; 32]);

    // spec/keys.md §3: a joint box opens only with every key it names, in order, and only as the box
    // of its thing, key, actor and names
    #[test]
    fn a_joint_box_takes_every_key() {
        let mut rng = SeededRng::from_u64(0);
        let (a, b) = (kem(1), kem(2));
        let to = [KeyId([1; 32]), KeyId([2; 32])];
        let slot = BoxSlot { thing: &THING, key: &KEY, actor: &M, to: &to };
        let v = seal_box(&slot, &[a.public(), b.public()], &sec(7), &mut rng).unwrap();
        assert_eq!(open_box(&slot, &[&a, &b], &v), Ok(sec(7)));
        for with in [[&b, &a], [&a, &a], [&b, &b]] {
            assert!(open_box(&slot, &with, &v).is_err());
        }
        let one = BoxSlot { to: &to[..1], ..slot };
        assert!(open_box(&one, &[&a], &v).is_err(), "one key of two, named alone");
        let (thing, key, actor) = (Tid::from_bytes([3; 15]), KeyId([8; 32]), Actor::Thing(THING));
        for other in [BoxSlot { thing: &thing, ..slot }, BoxSlot { key: &key, ..slot }, BoxSlot { actor: &actor, ..slot }] {
            assert_eq!(open_box(&other, &[&a, &b], &v), Err(Error::Decrypt));
        }
    }

    // spec/wire.md §7: a box to a key actor names no key, one to a thing at least one, ascending, and
    // the public is sealed nothing; another `sealed` case parks
    #[test]
    fn what_a_box_names() {
        let mut rng = SeededRng::from_u64(0);
        let a = kem(1);
        let (k1, k2) = (KeyId([1; 32]), KeyId([2; 32]));
        let k = Actor::Key(KeyActorId([5; 32]));
        let slot = BoxSlot { thing: &THING, key: &KEY, actor: &k, to: &[] };
        let v = seal_box(&slot, &[a.public()], &sec(7), &mut rng).unwrap();
        assert_eq!(open_box(&slot, &[&a], &v), Ok(sec(7)));
        assert_eq!(open_box(&slot, &[&a], &Value::Enum(2, None)), Err(Error::UnknownSuite(2)));
        let bad = Err(Error::Malformed("what a box is sealed to"));
        let pk = a.public();
        assert_eq!(seal_box(&BoxSlot { to: &[k1], ..slot }, &[pk], &sec(7), &mut rng), bad);
        assert_eq!(seal_box(&BoxSlot { actor: &M, ..slot }, &[pk], &sec(7), &mut rng), bad);
        assert_eq!(seal_box(&BoxSlot { actor: &M, to: &[k2, k1], ..slot }, &[pk, pk], &sec(7), &mut rng), bad);
        assert_eq!(seal_box(&BoxSlot { actor: &Actor::PUBLIC, to: &[k1], ..slot }, &[pk], &sec(7), &mut rng), bad);
        assert_eq!(open_public_box(&public_box(&sec(7))), Ok(sec(7)));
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
