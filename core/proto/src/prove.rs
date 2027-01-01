//! Connection proofs (spec/sync-opens.md §2, spec/wire.md §11.2 Seek, Found, Prove): each signed as one actor, by its
//! keys, over this connection: the prover's side, the verifier's Hello challenge and the listener's transport
//! key (the one key both sides authenticated for the connection, whichever of them proves). Invariant: a
//! proof made as one side cannot be accepted in the other, and is bound to one challenge and one listener.
//! It claims no role: whose the keys are and what the actor may be served is read from what the verifier holds
//! (osis-engine).

use crate::Error;
use crate::dec;
use osis_base::{ActingKey, SignedBy, Value};
use osis_crypto::{CryptoRng, Domain, Signatures, ActingSecrets, proof_digest};

/// A proof `[actor, [key_id+], [sig+]]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proof {
    pub by: SignedBy,
    pub sigs: Signatures,
}

impl Proof {
    pub fn sign(by: &ActingSecrets, by_listener: bool, challenge: &[u8; 32], listener_key: &[u8; 32], rng: &mut dyn CryptoRng) -> Result<Proof, osis_crypto::Error> {
        let sigs = by.sign(Domain::ConnectionProof, &proof_digest(by_listener, challenge, listener_key, by.by()), rng)?;
        Ok(Proof { by: by.by().clone(), sigs })
    }

    /// Whether each key it names signed this connection's challenge, as made by `by_listener`: `keys` are those, in its order.
    pub fn verify(&self, keys: &[ActingKey], by_listener: bool, challenge: &[u8; 32], listener_key: &[u8; 32]) -> bool {
        self.sigs.verify(Domain::ConnectionProof, &proof_digest(by_listener, challenge, listener_key, &self.by), &self.by, keys).is_ok()
    }

    pub fn to_value(&self) -> Value {
        let [actor, keys] = self.by.to_values();
        Value::List(vec![actor, keys, self.sigs.to_value()])
    }

    pub fn from_value(v: Value) -> Result<Proof, Error> {
        dec::tuple(v, "proof", |f| {
            let by = SignedBy::from_values(&f.next()?, &f.next()?).ok_or(Error::Malformed("proof author"))?;
            let sigs = Signatures::from_value(&f.next()?).filter(|s| s.iter().len() == by.keys().len()).ok_or(Error::Malformed("proof signatures"))?;
            Ok(Proof { by, sigs })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osis_base::ActorId;
    use osis_crypto::{ActingSecret, Secret32, SeededRng};

    const C: [u8; 32] = [1; 32];
    const L: [u8; 32] = [2; 32];

    fn key(seed: u8) -> ActingSecret {
        ActingSecret::from_seed(&Secret32::from_bytes([seed; 32]))
    }

    // spec/wire.md §11.2: a proof verifies only with the challenge and listener key it
    // was signed over, as the actor and under the keys it names
    #[test]
    fn proof_binds_challenge_listener_and_actor() {
        let t = ActorId::from_bytes([9; 32]);
        let p = Proof::sign(&ActingSecrets::new(t, [key(9)]).unwrap(), false, &C, &L, &mut SeededRng::from_u64(0)).unwrap();
        let k = [key(9).key().clone()];
        assert!(p.verify(&k, false, &C, &L), "the proof it was made for");
        assert!(!p.verify(&k, true, &C, &L), "the other direction");
        assert!(!p.verify(&k, false, &[3; 32], &L), "another session's challenge");
        assert!(!p.verify(&k, false, &C, &[3; 32]), "another listener");
        assert!(!p.verify(&[key(8).key().clone()], false, &C, &L), "another key");
        assert_eq!(Proof::from_value(p.to_value()), Ok(p.clone()));
        let forged = Proof { by: SignedBy::new(ActorId::from_bytes([1; 32]), p.by.keys().iter().copied()).unwrap(), ..p };
        assert!(!forged.verify(&k, false, &C, &L), "another actor");
    }
}
