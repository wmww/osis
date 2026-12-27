//! What a key actor signs to prove itself on a connection (spec/sync-opens.md §2, spec/wire.md §11.2).

use osis_base::{Value, encode};

/// Digest of what one side of a connection signs for the other (a proof, a Delete): the signing side's role, the
/// verifier's Hello challenge and the listener's transport key. Invariant: a proof made as one role cannot be accepted
/// in the other, and is bound to one challenge and one listener; so a peer that chooses or echoes a challenge gets no
/// proof it can present as anyone but the prover, on any other connection.
pub fn proof_digest(by_listener: bool, challenge: &[u8; 32], listener_key: &[u8; 32]) -> [u8; 32] {
    osis_base::hash::hash(&encode(&Value::List(vec![Value::uint(u64::from(by_listener)), Value::bytes(challenge), Value::bytes(listener_key)])))
}
