//! Signing as an actor (spec/crypto.md §2): by one key of it, or by one of each rival, a signature each.

use crate::{ActingSecret, Domain, Error, Signature, VerifyingKey};
use osis_base::{ActorId, ActingKey, SignedBy, Value};
use rand_core::CryptoRng;

/// An actor and the secrets of its acting keys, to sign as it with.
#[derive(Clone, Debug)]
pub struct ActingSecrets {
    by: SignedBy,
    /// In the order of `by`'s.
    keys: Vec<ActingSecret>,
}

impl ActingSecrets {
    /// `None` where `keys` is empty.
    pub fn new(actor: ActorId, keys: impl IntoIterator<Item = ActingSecret>) -> Option<ActingSecrets> {
        let mut keys: Vec<ActingSecret> = keys.into_iter().collect();
        keys.sort_by_key(ActingSecret::id);
        keys.dedup_by_key(|k| k.id());
        Some(ActingSecrets { by: SignedBy::new(actor, keys.iter().map(ActingSecret::id))?, keys })
    }
    pub fn by(&self) -> &SignedBy {
        &self.by
    }
    pub fn sign(&self, domain: Domain, digest: &[u8; 32], rng: &mut dyn CryptoRng) -> Result<Signatures, Error> {
        Ok(Signatures(self.keys.iter().map(|k| k.sign().sign(domain, digest, rng)).collect::<Result<_, _>>()?))
    }
    /// Whether `sigs` are of its keys.
    pub fn verify(&self, domain: Domain, digest: &[u8; 32], sigs: &Signatures) -> Result<(), Error> {
        let keys: Vec<ActingKey> = self.keys.iter().map(|k| k.key().clone()).collect();
        sigs.verify(domain, digest, &self.by, &keys)
    }
}

/// A signature of each key a `SignedBy` names, in its order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signatures(Vec<Signature>);

impl Signatures {
    /// From the raw signatures: `Malformed` where one is of another length.
    pub fn from_raw<'a>(sigs: impl IntoIterator<Item = &'a [u8]>) -> Result<Signatures, Error> {
        Ok(Signatures(sigs.into_iter().map(Signature::from_slice).collect::<Result<_, _>>()?))
    }
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Signature> {
        self.0.iter()
    }
    /// `[sig+]`.
    pub fn to_value(&self) -> Value {
        Value::List(self.0.iter().map(|s| Value::bytes(s.as_bytes())).collect())
    }
    pub fn from_value(v: &Value) -> Option<Signatures> {
        let Value::List(l) = v else { return None };
        Signatures::from_raw(l.iter().map(Value::as_bytes).collect::<Option<Vec<_>>>()?).ok()
    }
    /// Verifies one signature of every key `by` names. `keys`: those keys, in its order; others, or
    /// another number of signatures, verify nothing.
    pub fn verify(&self, domain: Domain, digest: &[u8; 32], by: &SignedBy, keys: &[ActingKey]) -> Result<(), Error> {
        if self.0.len() != keys.len() || !keys.iter().map(ActingKey::id).eq(by.keys().iter().copied()) {
            return Err(Error::BadSignature);
        }
        keys.iter().zip(&self.0).try_for_each(|(k, s)| VerifyingKey::from_slice(k.sign())?.verify(domain, digest, s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Secret32, SeededRng};

    // spec/crypto.md §2: every key named signs, and nothing else does
    #[test]
    fn every_named_key_signs() {
        let mut rng = SeededRng::from_u64(0);
        let key = |n| ActingSecret::from_seed(&Secret32::from_bytes([n; 32]));
        let t = ActorId::from_bytes([1; 32]);
        let acting_keys = ActingSecrets::new(t, [key(2), key(1), key(2)]).unwrap();
        let sigs = acting_keys.sign(Domain::Commit, &[7; 32], &mut rng).unwrap();
        let keys: Vec<ActingKey> = acting_keys.by().keys().iter().map(|i| [key(1), key(2)].iter().find(|k| k.id() == *i).unwrap().key().clone()).collect();
        let ok = |s: &Signatures, by: &SignedBy, keys: &[ActingKey]| s.verify(Domain::Commit, &[7; 32], by, keys).is_ok();
        assert!(ok(&sigs, acting_keys.by(), &keys));
        assert!(!ok(&Signatures(sigs.0[..1].to_vec()), acting_keys.by(), &keys), "one missing");
        assert!(!ok(&Signatures(vec![sigs.0[0].clone(); 2]), acting_keys.by(), &keys), "one twice");
        let one = SignedBy::new(t, [keys[0].id()]).unwrap();
        assert!(ok(&Signatures(sigs.0[..1].to_vec()), &one, &keys[..1]));
        assert!(!ok(&Signatures(sigs.0[1..].to_vec()), &one, &keys[1..]), "a key not named");
        assert!(ActingSecrets::new(t, []).is_none());
    }
}
