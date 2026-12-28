//! Connection proofs (spec/sync-opens.md §2, spec/wire.md §11.2 Prove): each signed as an actor, by its keys,
//! over this connection: the prover's side, the verifier's Hello challenge and the listener's transport
//! key (the one key both sides authenticated for the connection, whichever of them proves). Invariant: a
//! proof made as one side cannot be accepted in the other, and is bound to one challenge and one listener.
//! It claims no role: whose the keys are and what the actor may be served is read from what the verifier holds
//! (osis-engine).

use crate::Error;
use crate::dec;
use osis_base::{ActorKey, CreationRecord, SignedBy, Value};
use osis_crypto::{CryptoRng, Domain, Signatures, Signer, proof_digest};

/// A proof as the prover holds it, before the verifier's challenge is known.
#[derive(Clone)]
pub struct Prover {
    pub by: Signer,
    /// The actor's creation record, for a verifier that may not hold it.
    pub record: Option<CreationRecord>,
}

impl Prover {
    pub fn sign(&self, by_listener: bool, challenge: &[u8; 32], listener_key: &[u8; 32], rng: &mut dyn CryptoRng) -> Result<Proof, osis_crypto::Error> {
        let by = self.by.by();
        let sigs = self.by.sign(Domain::ConnectionProof, &proof_digest(by_listener, challenge, listener_key, by), rng)?;
        Ok(Proof { record: self.record.clone(), by: by.clone(), sigs })
    }
}

/// A proof `[actor, [key_id+], [sig+], Opt(creation)]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proof {
    pub by: SignedBy,
    pub sigs: Signatures,
    /// The actor's creation record.
    pub record: Option<CreationRecord>,
}

impl Proof {
    /// Whether each key it names signed this connection's challenge, as made by `by_listener`: `keys` are those, in its order.
    pub fn verify(&self, keys: &[ActorKey], by_listener: bool, challenge: &[u8; 32], listener_key: &[u8; 32]) -> bool {
        self.sigs.verify(Domain::ConnectionProof, &proof_digest(by_listener, challenge, listener_key, &self.by), &self.by, keys).is_ok()
    }

    pub fn to_value(&self) -> Value {
        let [actor, keys] = self.by.to_values();
        Value::List(vec![actor, keys, self.sigs.to_value(), Value::opt(self.record.as_ref().map(CreationRecord::to_value))])
    }

    pub fn from_value(v: Value) -> Result<Proof, Error> {
        dec::tuple(v, "proof", |f| {
            let by = SignedBy::from_values(&f.next()?, &f.next()?).ok_or(Error::Malformed("proof signer"))?;
            let sigs = Signatures::from_value(&f.next()?).filter(|s| s.iter().len() == by.keys().len()).ok_or(Error::Malformed("proof signatures"))?;
            let record = f.opt()?.map(|v| CreationRecord::from_value(&v).filter(|r| r.keys().is_some() && r.tid() == by.actor).ok_or(Error::Malformed("proof record"))).transpose()?;
            Ok(Proof { by, sigs, record })
        })
    }
}

/// The proofs that verify, in order, as made by `by_listener` over `challenge` and `listener_key`. `keys_of` gives the keys a
/// proof names, `None` where one is not known: that proof is passed over.
/// Stops at the first that does not verify: a bad proof comes only from a hostile peer, and a message of
/// bad signatures costs the peer's event loop one check, not one per proof.
pub fn verified(proofs: Vec<Proof>, by_listener: bool, challenge: &[u8; 32], listener_key: &[u8; 32], keys_of: &dyn Fn(&Proof) -> Option<Vec<ActorKey>>) -> Vec<Proof> {
    let known = proofs.into_iter().filter_map(|p| Some((keys_of(&p)?, p)));
    known.take_while(|(k, p)| p.verify(k, by_listener, challenge, listener_key)).map(|(_, p)| p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use osis_base::{KeySet, Tid};
    use osis_crypto::{ActorSecret, Secret32, SeededRng};

    const C: [u8; 32] = [1; 32];
    const L: [u8; 32] = [2; 32];

    fn prover(seed: u8) -> Prover {
        let key = ActorSecret::from_seed(&Secret32::from_bytes([seed; 32]));
        let record = CreationRecord::actor(KeySet::one(key.key().clone()), [seed; 32]);
        Prover { by: Signer::new(record.tid(), [key]).unwrap(), record: Some(record) }
    }

    fn proof(seed: u8, challenge: &[u8; 32]) -> Proof {
        prover(seed).sign(false, challenge, &L, &mut SeededRng::from_u64(0)).unwrap()
    }

    /// The keys a proof's own record gives.
    fn first(p: &Proof) -> Option<Vec<ActorKey>> {
        Some(vec![p.record.as_ref()?.keys()?.admin.clone()])
    }

    // spec/wire.md §11.2 Prove: a proof verifies only with the challenge and listener key it
    // was signed over, as the actor and under the keys it names
    #[test]
    fn proof_binds_challenge_listener_and_signer() {
        let p = proof(9, &C);
        let k = first(&p).unwrap();
        assert!(p.verify(&k, false, &C, &L), "the proof it was made for");
        assert!(!p.verify(&k, true, &C, &L), "the other direction");
        assert!(!p.verify(&k, false, &[3; 32], &L), "another session's challenge");
        assert!(!p.verify(&k, false, &C, &[3; 32]), "another listener");
        assert!(!p.verify(&first(&proof(8, &C)).unwrap(), false, &C, &L), "another key");
        let forged = Proof { by: SignedBy::new(Tid::from_bytes([1; 24]), p.by.keys().iter().copied()).unwrap(), record: None, ..p };
        assert!(!forged.verify(&k, false, &C, &L), "another actor");
    }

    // spec/sync-opens.md §2: checking stops at the first proof that does not verify: the ones
    // before it stand, it and the ones after it prove nothing; one of keys not known is passed over
    #[test]
    fn checking_stops_at_the_first_bad_proof() {
        let (good, also, bad) = (proof(9, &C), proof(8, &C), proof(7, &[3; 32]));
        let unknown = Proof { record: None, ..proof(6, &C) };
        assert_eq!(verified(vec![unknown, good.clone(), bad.clone(), also.clone()], false, &C, &L, &first), vec![good.clone()]);
        assert_eq!(verified(vec![bad, good, also], false, &C, &L, &first), Vec::new(), "a bad first proof ends it");
    }

    // spec/wire.md §11.2 Prove: a record is the proving actor's
    #[test]
    fn a_record_is_the_actors() {
        let p = proof(9, &C);
        assert_eq!(Proof::from_value(p.to_value()), Ok(p.clone()));
        let with = |record| Proof::from_value(Proof { record, ..p.clone() }.to_value());
        assert!(with(prover(8).record).is_err(), "another's");
        assert!(with(None).is_ok());
        let thing = CreationRecord::with_admin(Tid::from_bytes([1; 24]), [9; 32]);
        let by = SignedBy::new(thing.tid(), p.by.keys().iter().copied()).unwrap();
        assert!(Proof::from_value(Proof { by, record: Some(thing), ..p }.to_value()).is_err(), "of no actor");
    }

    // spec/wire.md §11.2 Prove: `MAX_PROOFS` proofs fit a frame
    #[test]
    fn caps_fit_a_frame() {
        let one = proof(8, &C);
        let mut proofs = vec![Proof { record: None, ..one.clone() }; crate::limits::MAX_PROOFS];
        proofs[0] = one;
        assert!(crate::encode_frame(&crate::Msg::Prove { id: 1, proofs }.encode()).len() <= osis_base::format::MAX_MESSAGE);
    }
}
