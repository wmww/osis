//! What a peer proves on a connection (spec/sync-opens.md §2, spec/wire.md §11.2): the digest a key
//! actor signs, and the challenge by which a peer shows it reads a thing actor.

use crate::kdf::{self, kdf};
use crate::{Error, KemPublicKey, KemSecret, Secret32, agility_value, open_sealed, seal};
use osis_base::{KeyId, Tid, Value, encode};
use rand_core::CryptoRngCore;
use zeroize::Zeroizing;

/// Digest of what one side of a connection signs for the other (a signed proof, a Delete): the signing side's role, the verifier's Hello challenge and the listener's
/// transport key. Invariant: a proof made as one role cannot be accepted in the other, and is bound
/// to one challenge and one listener; so a peer that chooses or echoes a challenge gets no proof it
/// can present as anyone but the prover, on any other connection.
pub fn proof_digest(by_listener: bool, challenge: &[u8; 32], listener_key: &[u8; 32]) -> [u8; 32] {
    osis_base::hash::hash(&encode(&Value::List(vec![Value::uint(u64::from(by_listener)), Value::bytes(challenge), Value::bytes(listener_key)])))
}

/// How a side names thing actor `m` to a verifier of Hello challenge `challenge`: only who knows `m`
/// recognizes it, on this connection alone.
pub fn actor_name(m: &Tid, challenge: &[u8; 32]) -> [u8; 32] {
    *kdf(kdf::ACTOR_NAME, m.as_bytes(), challenge).expose()
}

/// A challenge: per key, the secret sealed to it; and the one answer that shows them all held.
pub type Challenge = (Vec<(KeyId, Value)>, [u8; 32]);

/// The connection and actor a challenge is bound to.
#[derive(Clone, Copy, Debug)]
pub struct KeyProof<'a> {
    /// Whether the challenger is the listener.
    pub by_listener: bool,
    /// The thing actor the peer is to show it reads.
    pub actor: &'a Tid,
    pub dialer_challenge: &'a [u8; 32],
    pub listener_challenge: &'a [u8; 32],
    pub listener_key: &'a [u8; 32],
}

impl KeyProof<'_> {
    /// `["osis v1 challenge", by_listener, actor, key?, challenges, listener key]`.
    fn context(&self, key: Option<&KeyId>) -> Vec<u8> {
        let mut v = vec![Value::Str("osis v1 challenge".into()), Value::uint(u64::from(self.by_listener)), Value::bytes(self.actor.as_bytes())];
        v.extend(key.map(|k| Value::bytes(&k.0)));
        v.extend([self.dialer_challenge, self.listener_challenge, self.listener_key].map(|b| Value::bytes(b)));
        encode(&Value::List(v))
    }
    fn mac(&self, secrets: &[Secret32]) -> [u8; 32] {
        let mut all = Zeroizing::new(Vec::with_capacity(32 * secrets.len()));
        for s in secrets {
            all.extend_from_slice(s.expose());
        }
        *kdf(kdf::KEY_PROOF, &all, &self.context(None)).expose()
    }
    /// A fresh secret to each of `keys`, the actor's current keys in one reading (ascending by ID):
    /// what is sent, and the one answer that shows all of them held. No key at all proves nothing.
    pub fn challenge(&self, keys: &[(KeyId, &KemPublicKey)], rng: &mut dyn CryptoRngCore) -> Result<Challenge, Error> {
        if keys.is_empty() {
            return Err(Error::Malformed("challenge to no key"));
        }
        let (mut sent, mut secrets) = (Vec::new(), Vec::new());
        for (id, pk) in keys {
            let s = Secret32::random(rng);
            sent.push((*id, agility_value(&seal(pk, &self.context(Some(id)), s.expose(), rng)?)));
            secrets.push(s);
        }
        Ok((sent, self.mac(&secrets)))
    }
    /// The answer to a whole set, with the KEM secret of each key it names; an error where one does
    /// not open. Invariant: what is returned is a MAC of nothing but fresh secrets sealed under this
    /// context, so a box of a thing's key sent as a challenge opens nothing.
    pub fn answer(&self, set: &[(KeyId, Value, &KemSecret)]) -> Result<[u8; 32], Error> {
        let mut secrets = Vec::new();
        for (id, v, sk) in set {
            let Value::Enum(crate::CASE_1, Some(p)) = v else { return Err(Error::Malformed("challenge")) };
            let pt = open_sealed(sk, &self.context(Some(id)), p.as_bytes().ok_or(Error::Malformed("challenge"))?)?;
            secrets.push(Secret32::from_bytes(pt.as_slice().try_into().map_err(|_| Error::Malformed("challenge"))?));
        }
        if secrets.is_empty() {
            return Err(Error::Malformed("challenge to no key"));
        }
        Ok(self.mac(&secrets))
    }
}

/// Whether an answer is the one a challenge expects, in constant time.
pub fn answers(expected: &[u8; 32], mac: &[u8; 32]) -> bool {
    use subtle::ConstantTimeEq;
    expected.ct_eq(mac).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BoxSlot, SeededRng, seal_box};
    use osis_base::Actor;

    // spec/sync-opens.md §2 Key proof: only whoever holds every key of the set answers, on this
    // connection, for this actor and to this side; an answer is no other set's
    #[test]
    fn a_key_proof_takes_every_key_of_the_set() {
        let mut rng = SeededRng::from_u64(0);
        let (a, b) = (KemSecret::derive(&Secret32::from_bytes([1; 32])), KemSecret::derive(&Secret32::from_bytes([2; 32])));
        let (ka, kb) = (KeyId([1; 32]), KeyId([2; 32]));
        let (m, other) = (Tid::from_bytes([5; 15]), Tid::from_bytes([6; 15]));
        let p = KeyProof { by_listener: true, actor: &m, dialer_challenge: &[1; 32], listener_challenge: &[2; 32], listener_key: &[3; 32] };
        let (sent, want) = p.challenge(&[(ka, a.public()), (kb, b.public())], &mut rng).unwrap();
        let with = |x, y| vec![(ka, sent[0].1.clone(), x), (kb, sent[1].1.clone(), y)];
        assert!(answers(&want, &p.answer(&with(&a, &b)).unwrap()));
        assert_eq!(p.answer(&with(&a, &a)), Err(Error::Decrypt), "a member holding one of two current keys");
        assert!(!answers(&want, &p.answer(&with(&a, &b)[..1]).unwrap()), "part of the set");
        assert!(p.answer(&[]).is_err() && p.challenge(&[], &mut rng).is_err());
        for q in [
            KeyProof { by_listener: false, ..p },
            KeyProof { actor: &other, ..p },
            KeyProof { dialer_challenge: &[9; 32], ..p },
            KeyProof { listener_challenge: &[9; 32], ..p },
            KeyProof { listener_key: &[9; 32], ..p },
        ] {
            assert_eq!(q.answer(&with(&a, &b)), Err(Error::Decrypt), "{q:?}");
        }
        assert_ne!(actor_name(&m, &[1; 32]), actor_name(&m, &[2; 32]));
        assert_ne!(actor_name(&m, &[1; 32]), actor_name(&other, &[1; 32]));
    }

    // the answer's invariant: a box taken from a roster and sent as a challenge is not opened
    #[test]
    fn a_box_is_no_challenge() {
        let mut rng = SeededRng::from_u64(0);
        let a = KemSecret::derive(&Secret32::from_bytes([1; 32]));
        let (ka, m) = (KeyId([1; 32]), Tid::from_bytes([5; 15]));
        let slot = BoxSlot { thing: &Tid::from_bytes([7; 15]), key: &KeyId([8; 32]), actor: &Actor::Thing(m), to: &[ka] };
        let boxed = seal_box(&slot, &[a.public()], &Secret32::from_bytes([4; 32]), &mut rng).unwrap();
        let p = KeyProof { by_listener: true, actor: &m, dialer_challenge: &[1; 32], listener_challenge: &[2; 32], listener_key: &[3; 32] };
        assert_eq!(p.answer(&[(ka, boxed, &a)]), Err(Error::Decrypt));
    }

    // spec/wire.md §11.2: a signed proof binds its side, challenge and listener
    #[test]
    fn a_signed_proof_binds_its_connection() {
        let d = proof_digest(true, &[1; 32], &[2; 32]);
        for other in [proof_digest(false, &[1; 32], &[2; 32]), proof_digest(true, &[3; 32], &[2; 32]), proof_digest(true, &[1; 32], &[3; 32])] {
            assert_ne!(d, other);
        }
    }
}
