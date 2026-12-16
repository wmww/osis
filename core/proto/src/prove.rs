//! Connection proofs (spec/sync-opens.md §2, spec/wire.md §11.2 Prove): each proof is a signature
//! by a key actor over this connection, standing for a thing (its creation record) and the path
//! it claims through other things. The signature covers the prover's side, the verifier's Hello
//! challenge and the listener's transport key (the one key both sides authenticated for the
//! connection, whichever of them proves). Invariant: a proof made as one side cannot be accepted
//! in the other, and is bound to one challenge and one listener. Whether the key holds a grant on
//! the thing, and what the path gives, is the verifier's judgement (osis-engine), not this layer's.

use crate::Error;
use crate::dec;
use osis_base::format::MAX_PATH_THINGS;
use osis_base::{ActorKeys, CreationRecord, Tid, Value};
use osis_crypto::{Domain, KeyActor, Signature, VerifyingKey, proof_digest};

/// A proof as the prover holds it, before the verifier's challenge is known.
#[derive(Clone)]
pub struct Prover {
    /// A key actor holding a grant on the thing.
    pub key: KeyActor,
    /// The creation record of the thing it is granted on; none where the prover holds none (a link's, spec/links.md
    /// §2).
    pub record: Option<CreationRecord>,
    /// The things it claims to act through, in order.
    pub path: Vec<Tid>,
}

impl Prover {
    pub fn sign(&self, by_listener: bool, challenge: &[u8; 32], listener_key: &[u8; 32]) -> Proof {
        Proof { record: self.record.clone(), key: self.key.keys().clone(), sig: self.key.sign().sign(Domain::ConnectionProof, &proof_digest(by_listener, challenge, listener_key)), path: self.path.clone() }
    }
}

/// A proof `[key, sig, Opt(creation), [tid*]]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proof {
    /// Of the thing it is granted on: none claims no thing.
    pub record: Option<CreationRecord>,
    /// The key actor that signed.
    pub key: ActorKeys,
    pub sig: Signature,
    /// The things it claims to act through: at most `MAX_PATH_THINGS`, none twice, none the
    /// proven thing.
    pub path: Vec<Tid>,
}

impl Proof {
    /// The things it claims: the one its key is granted on, then its path.
    pub fn claims(&self) -> Vec<Tid> {
        self.record.iter().map(CreationRecord::tid).chain(self.path.iter().copied()).collect()
    }

    /// The node thing it proves: one whose record names the key that signed.
    pub fn node(&self) -> Option<Tid> {
        self.record.as_ref().filter(|r| r.key_actor() == Some(&self.key)).map(CreationRecord::tid)
    }

    /// Whether `key` signed this connection's challenge, as made by `by_listener`.
    pub fn verify(&self, by_listener: bool, challenge: &[u8; 32], listener_key: &[u8; 32]) -> bool {
        VerifyingKey::from_slice(&self.key.sign).is_ok_and(|k| k.verify(Domain::ConnectionProof, &proof_digest(by_listener, challenge, listener_key), &self.sig).is_ok())
    }

    pub fn to_value(&self) -> Value {
        Value::List(vec![self.key.to_value(), Value::bytes(&self.sig.0), Value::opt(self.record.as_ref().map(CreationRecord::to_value)), Value::List(self.path.iter().map(|t| Value::bytes(t.as_bytes())).collect())])
    }

    pub fn from_value(v: Value) -> Result<Proof, Error> {
        dec::tuple(v, "proof", |f| {
            let key = ActorKeys::from_value(&f.next()?).ok_or(Error::Malformed("proof key actor"))?;
            let sig = Signature(f.fixed()?);
            let record = f.opt()?.map(|v| CreationRecord::from_value(&v).ok_or(Error::Malformed("proof record"))).transpose()?;
            let path: Vec<Tid> = f.list(0, MAX_PATH_THINGS, "proof path")?.into_iter().map(|t| dec::fixed(t, "path tid").map(Tid::from_bytes)).collect::<Result<_, _>>()?;
            let mut seen: std::collections::BTreeSet<Tid> = record.iter().map(CreationRecord::tid).collect();
            if seen.is_empty() && !path.is_empty() || path.iter().any(|t| !seen.insert(*t)) {
                return Err(Error::Malformed("proof path"));
            }
            Ok(Proof { record, key, sig, path })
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
        Prover { key, record, path: vec![Tid::from_bytes([seed; 15])] }
    }

    // spec/wire.md §11.2 Prove: a proof verifies only with the challenge and listener key it
    // was signed over, under the key it names
    #[test]
    fn proof_binds_challenge_listener_and_key() {
        let (c, l) = ([1; 32], [2; 32]);
        let p = prover(9).sign(false, &c, &l);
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
        let good = prover(9).sign(false, &c, &l);
        let also = prover(8).sign(false, &c, &l);
        let bad = prover(7).sign(false, &[3; 32], &l);
        assert_eq!(verified(vec![good.clone(), bad.clone(), also.clone()], false, &c, &l), vec![good.clone()], "those before the bad one");
        assert_eq!(verified(vec![bad, good, also], false, &c, &l), Vec::new(), "a bad first proof ends it");
    }

    // spec/wire.md §11.2 Prove: a path naming the proven thing or a thing twice is malformed
    #[test]
    fn a_path_is_a_paths_list() {
        let mut p = prover(9).sign(false, &[1; 32], &[2; 32]);
        p.path = vec![p.node().unwrap()];
        assert!(Proof::from_value(p.to_value()).is_err(), "the proven thing");
        p.path = vec![Tid::from_bytes([1; 15]); 2];
        assert!(Proof::from_value(p.to_value()).is_err(), "a thing twice");
        p.record = None;
        p.path = vec![Tid::from_bytes([1; 15])];
        assert!(Proof::from_value(p.to_value()).is_err(), "a path from nothing");
        p.path = Vec::new();
        assert_eq!(Proof::from_value(p.to_value()).map(|p| p.claims()), Ok(Vec::new()), "a key alone");
        p.record = prover(9).record;
        p.path = (0..=MAX_PATH_THINGS as u8).map(|i| Tid::from_bytes([i; 15])).collect();
        assert!(Proof::from_value(p.to_value()).is_err(), "past MAX_PATH_THINGS");
    }

    // spec/wire.md §11.2 Prove: `MAX_PROOFS` proofs fit a frame
    #[test]
    fn caps_fit_a_frame() {
        let proofs = vec![prover(8).sign(false, &[1; 32], &[2; 32]); crate::limits::MAX_PROOFS];
        assert!(crate::encode_frame(&crate::Msg::Prove { id: 1, proofs, copies: Default::default() }.encode()).len() <= osis_base::format::MAX_MESSAGE);
    }

    // spec/wire.md §11.2 Prove: encodes and decodes
    #[test]
    fn proof_round_trips() {
        let p = prover(9).sign(false, &[1; 32], &[2; 32]);
        assert_eq!(Proof::from_value(p.to_value()), Ok(p));
    }
}
