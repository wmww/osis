//! Connection proofs (spec/sync-opens.md §2, spec/wire.md §11.2 Prove): each a signature by a key actor
//! over this connection: the prover's side, the verifier's Hello challenge and the listener's transport
//! key (the one key both sides authenticated for the connection, whichever of them proves). Invariant: a
//! proof made as one side cannot be accepted in the other, and is bound to one challenge and one listener.
//! It claims no role: what the key actor may be served is read from the grants the verifier holds
//! (osis-engine).

use crate::Error;
use crate::dec;
use osis_base::{ActorKeys, CreationRecord, Tid, Value};
use osis_crypto::{CryptoRng, Domain, KeyActor, SIGNATURE_LEN, Signature, VerifyingKey, proof_digest};

/// A proof as the prover holds it, before the verifier's challenge is known.
#[derive(Clone)]
pub struct Prover {
    pub key: KeyActor,
    /// The creation record of the prover's node root, for its own key actor.
    pub record: Option<CreationRecord>,
}

impl Prover {
    pub fn sign(&self, by_listener: bool, challenge: &[u8; 32], listener_key: &[u8; 32], rng: &mut dyn CryptoRng) -> Result<Proof, osis_crypto::Error> {
        let sig = self.key.sign().sign(Domain::ConnectionProof, &proof_digest(by_listener, challenge, listener_key), rng)?;
        Ok(Proof { record: self.record.clone(), key: self.key.keys().clone(), sig })
    }
}

/// A proof `[key, sig, Opt(creation)]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proof {
    /// The key actor that signed.
    pub key: ActorKeys,
    pub sig: Signature,
    /// The record of the prover's node root, which names `key`.
    pub record: Option<CreationRecord>,
}

impl Proof {
    /// The node root it proves.
    pub fn node(&self) -> Option<Tid> {
        self.record.as_ref().map(CreationRecord::tid)
    }

    /// Whether `key` signed this connection's challenge, as made by `by_listener`.
    pub fn verify(&self, by_listener: bool, challenge: &[u8; 32], listener_key: &[u8; 32]) -> bool {
        VerifyingKey::from_slice(self.key.sign()).is_ok_and(|k| k.verify(Domain::ConnectionProof, &proof_digest(by_listener, challenge, listener_key), &self.sig).is_ok())
    }

    pub fn to_value(&self) -> Value {
        Value::List(vec![self.key.to_value(), Value::bytes(self.sig.as_bytes()), Value::opt(self.record.as_ref().map(CreationRecord::to_value))])
    }

    pub fn from_value(v: Value) -> Result<Proof, Error> {
        dec::tuple(v, "proof", |f| {
            let key = ActorKeys::from_value(&f.next()?).ok_or(Error::Malformed("proof key actor"))?;
            let sig = Signature::from_slice(&f.bytes(SIGNATURE_LEN)?).map_err(|_| Error::Malformed("proof signature"))?;
            let record = f.opt()?.map(|v| CreationRecord::from_value(&v).filter(|r| r.key_actor() == Some(&key)).ok_or(Error::Malformed("proof record"))).transpose()?;
            Ok(Proof { key, sig, record })
        })
    }
}

/// The proofs that verify, in order, as made by `by_listener` over `challenge` and `listener_key`.
/// Stops at the first that does not: a bad proof comes only from a hostile peer, and a message of
/// bad signatures costs the peer's event loop one check, not one per proof.
pub fn verified(proofs: Vec<Proof>, by_listener: bool, challenge: &[u8; 32], listener_key: &[u8; 32]) -> Vec<Proof> {
    proofs.into_iter().take_while(|p| p.verify(by_listener, challenge, listener_key)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use osis_crypto::Secret32;

    fn prover(seed: u8) -> Prover {
        let key = KeyActor::from_seed(&Secret32::from_bytes([seed; 32]));
        let record = Some(CreationRecord::with_key(key.keys().clone(), [seed; 32]));
        Prover { key, record }
    }

    // spec/wire.md §11.2 Prove: a proof verifies only with the challenge and listener key it
    // was signed over, under the key it names
    #[test]
    fn proof_binds_challenge_listener_and_key() {
        let (c, l) = ([1; 32], [2; 32]);
        let p = prover(9).sign(false, &c, &l, &mut osis_crypto::SeededRng::from_u64(0)).unwrap();
        assert!(p.verify(false, &c, &l), "the proof it was made for");
        assert!(!p.verify(true, &c, &l), "the other direction");
        assert!(!p.verify(false, &[3; 32], &l), "another session's challenge");
        assert!(!p.verify(false, &c, &[3; 32]), "another listener");
        let mut forged = p.clone();
        forged.key = prover(8).key.keys().clone();
        assert!(!forged.verify(false, &c, &l), "another key");
    }

    // spec/sync-opens.md §2: checking stops at the first proof that does not verify: the ones
    // before it stand, it and the ones after it prove nothing
    #[test]
    fn checking_stops_at_the_first_bad_proof() {
        let (c, l) = ([1; 32], [2; 32]);
        let good = prover(9).sign(false, &c, &l, &mut osis_crypto::SeededRng::from_u64(0)).unwrap();
        let also = prover(8).sign(false, &c, &l, &mut osis_crypto::SeededRng::from_u64(0)).unwrap();
        let bad = prover(7).sign(false, &[3; 32], &l, &mut osis_crypto::SeededRng::from_u64(0)).unwrap();
        assert_eq!(verified(vec![good.clone(), bad.clone(), also.clone()], false, &c, &l), vec![good.clone()], "those before the bad one");
        assert_eq!(verified(vec![bad, good, also], false, &c, &l), Vec::new(), "a bad first proof ends it");
    }

    // spec/wire.md §11.2 Prove: a record is that of a node root of the key that signs
    #[test]
    fn a_record_names_the_key_that_signs() {
        let mut p = prover(9).sign(false, &[1; 32], &[2; 32], &mut osis_crypto::SeededRng::from_u64(0)).unwrap();
        p.record = prover(8).record;
        assert!(Proof::from_value(p.to_value()).is_err(), "another key's node root");
        p.record = Some(CreationRecord::with_admin(Tid::from_bytes([1; 24]), [9; 32]));
        assert!(Proof::from_value(p.to_value()).is_err(), "a thing minted with a thing");
        p.record = None;
        assert_eq!(Proof::from_value(p.to_value()).map(|p| p.node()), Ok(None), "a key alone");
    }

    // spec/wire.md §11.2 Prove: `MAX_PROOFS` proofs fit a frame
    #[test]
    fn caps_fit_a_frame() {
        let mut proofs = vec![Prover { record: None, ..prover(8) }.sign(false, &[1; 32], &[2; 32], &mut osis_crypto::SeededRng::from_u64(0)).unwrap(); crate::limits::MAX_PROOFS];
        proofs[0] = prover(8).sign(false, &[1; 32], &[2; 32], &mut osis_crypto::SeededRng::from_u64(0)).unwrap();
        assert!(crate::encode_frame(&crate::Msg::Prove { id: 1, proofs }.encode()).len() <= osis_base::format::MAX_MESSAGE);
    }

    // spec/wire.md §11.2 Prove: encodes and decodes
    #[test]
    fn proof_round_trips() {
        let p = prover(9).sign(false, &[1; 32], &[2; 32], &mut osis_crypto::SeededRng::from_u64(0)).unwrap();
        assert_eq!(Proof::from_value(p.to_value()), Ok(p));
    }
}
