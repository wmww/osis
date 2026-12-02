//! Credentials of a sync ID and the values a connection computes from them (spec/sync-opens.md
//! §4-§5, spec/wire.md §11.2): match values, beacons, Hits, tags and open signatures, each bound
//! to its sender's side and one connection.

use crate::types::Credential;
use osis_base::SyncId;
use osis_crypto::kdf::{beacon, beacon_hit, beacon_reply};
use osis_crypto::{sign_open, verify_open};
use osis_crypto::{Signature, SigningSecret, VerifyingKey};

/// One connection as opens binds to it (spec/wire.md §11.1-§11.2): this side's role, both Hello
/// challenges and the listener's static key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bind {
    /// This side dialed.
    pub dialer: bool,
    pub own_challenge: [u8; 32],
    pub peer_challenge: [u8; 32],
    /// The listener's static key (spec/wire.md §11.1 Static key).
    pub listener_key: [u8; 32],
    /// The route rank, the same at both ends (spec/sync-transport.md §1).
    pub rank: u8,
}

impl Bind {
    fn challenges(&self) -> (&[u8; 32], &[u8; 32]) {
        if self.dialer { (&self.own_challenge, &self.peer_challenge) } else { (&self.peer_challenge, &self.own_challenge) }
    }

    /// The side tuple of a Hit or tag sent by this side (`own`) or the peer.
    fn side(&self, own: bool) -> osis_crypto::kdf::Side<'_> {
        let (d, l) = self.challenges();
        let by_listener = if own { !self.dialer } else { self.dialer };
        (by_listener, &self.listener_key, d, l)
    }

    /// A Hit on `beacon` as this side sends it.
    pub fn hit(&self, m: &[u8; 32], s: &SyncId, b: &[u8; 32]) -> [u8; 32] {
        beacon_hit(m, &s.0, b, self.side(true))
    }

    /// A Hit on `beacon` as the peer sends it: what a Hit received must equal.
    pub fn peer_hit(&self, m: &[u8; 32], s: &SyncId, b: &[u8; 32]) -> [u8; 32] {
        beacon_hit(m, &s.0, b, self.side(false))
    }

    /// The tag this side answers a Hit with.
    pub fn tag(&self, m: &[u8; 32], s: &SyncId, b: &[u8; 32]) -> [u8; 32] {
        beacon_reply(m, &s.0, b, self.side(true))
    }

    /// The tag the peer must answer this side's Hit with.
    pub fn peer_tag(&self, m: &[u8; 32], s: &SyncId, b: &[u8; 32]) -> [u8; 32] {
        beacon_reply(m, &s.0, b, self.side(false))
    }

    /// An open signature by this side: over its side, S, the peer's challenge, the listener's key.
    pub fn sign(&self, key: &SigningSecret, s: &SyncId) -> Signature {
        sign_open(key, !self.dialer, s, &self.peer_challenge, &self.listener_key)
    }

    /// This connection's place among the connections of the record keyed `r` (spec/sync-opens.md
    /// §1 One connection per pair): its route rank, then `BLAKE3(key = r, dialer challenge ||
    /// listener challenge)`; the smaller stays. Both ends compute the same.
    pub fn pair_order(&self, r: &[u8; 32]) -> (u8, [u8; 32]) {
        let (d, l) = self.challenges();
        (self.rank, osis_crypto::kdf::connection_order(r, d, l))
    }

    /// Whether `sig` is the peer's open signature by `key` on this connection.
    pub fn peer_signed(&self, key: &[u8; 32], s: &SyncId, sig: &Signature) -> bool {
        VerifyingKey::from_bytes(key).is_ok_and(|k| verify_open(&k, self.dialer, s, &self.own_challenge, &self.listener_key, sig).is_ok())
    }
}

/// A beacon of a match value (spec/sync-opens.md §5): `BLAKE3(key = kdf("beacon", match, S), r)`.
pub fn beacon_of(m: &[u8; 32], s: &SyncId, r: &[u8; 32]) -> [u8; 32] {
    beacon(m, &s.0, r)
}

/// A credential this node shows in its filter (spec/sync-opens.md §4 Admissible), by its match value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    /// A sync proof, with the sync key it is of.
    Proof([u8; 32], [u8; 32]),
    /// A head claim key (its public key).
    ClaimKey([u8; 32]),
    /// Shown so a sealed fire's sender finds a peer that may hold S (spec/sync-deposits.md §2); its
    /// Hit opens nothing (spec/sync-opens.md §5 Proof).
    Deposit([u8; 32]),
    /// A path mark (spec/sync-opens.md §5 Beacon): a holder waiting at that sync key (or with no
    /// path) finds this node's path is past it, and asks Head; its Hit opens nothing.
    Mark([u8; 32]),
}

impl Shown {
    /// The match value (spec/sync-opens.md §5 Beacon).
    pub fn matched(&self) -> &[u8; 32] {
        match self {
            Shown::Proof(m, _) | Shown::ClaimKey(m) | Shown::Deposit(m) | Shown::Mark(m) => m,
        }
    }

    /// What S opens by on a Hit on it; none for a deposit key.
    pub fn credential(&self) -> Option<Credential> {
        Some(match self {
            Shown::Proof(_, k) => Credential::SyncProof(*k),
            Shown::ClaimKey(k) => Credential::ClaimKey(*k),
            Shown::Deposit(_) | Shown::Mark(_) => return None,
        })
    }
}

/// A credential this node tests against a peer's filter, with what it proves itself by.
#[derive(Clone, Debug)]
pub enum Tested {
    /// A sync proof, with the sync key it is of.
    Proof([u8; 32], [u8; 32]),
    /// A claim key, its secret half: the Hit carries an open signature by it; `sync` the sync key
    /// of the step it is a claim key at, which signs the answer.
    ClaimKey { key: SigningSecret, sync: [u8; 32] },
}

impl Tested {
    /// The match value (spec/sync-opens.md §5 Beacon).
    pub fn matched(&self) -> [u8; 32] {
        match self {
            Tested::Proof(p, _) => *p,
            Tested::ClaimKey { key, .. } => key.verifying_key().to_bytes(),
        }
    }

    pub fn credential(&self) -> Credential {
        match self {
            Tested::Proof(_, k) => Credential::SyncProof(*k),
            Tested::ClaimKey { key, .. } => Credential::ClaimKey(key.verifying_key().to_bytes()),
        }
    }
}
