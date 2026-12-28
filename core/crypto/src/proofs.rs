//! What an actor signs to prove itself on a connection (spec/sync-opens.md §2, spec/wire.md §11.2).

use osis_base::{SignedBy, Value, encode};

/// Digest of what one side of a connection signs for the other (a proof, a Delete): the signing side's role, the
/// verifier's Hello challenge, the listener's transport key, and as whom by which keys. Invariant: a proof made as one role
/// cannot be accepted in the other, and is bound to one challenge and one listener; so a peer that chooses or echoes a
/// challenge gets no proof it can present as anyone but the prover, on any other connection.
pub fn proof_digest(by_listener: bool, challenge: &[u8; 32], listener_key: &[u8; 32], by: &SignedBy) -> [u8; 32] {
    let keys = by.keys().iter().map(|k| Value::bytes(&k.0)).collect();
    osis_base::hash::hash(&encode(&Value::List(vec![Value::uint(u64::from(by_listener)), Value::bytes(challenge), Value::bytes(listener_key), Value::bytes(by.actor.as_bytes()), Value::List(keys)])))
}
