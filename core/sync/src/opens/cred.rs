//! Credentials of a sharing point and the values a connection computes from them
//! (spec/sync-opens.md §4-§5, spec/wire.md §11.2): match values, beacons, Hits, tags and open
//! signatures, each bound to its sender's side and one connection.

use crate::types::Credential;
use osis_base::Tid;
use osis_crypto::kdf::{beacon, beacon_hit, beacon_reply};
use osis_crypto::{sign_open, verify_open};
use osis_crypto::{Signature, SigningSecret, VerifyingKey};
use osis_proto::Level;

/// One connection as opens binds to it (spec/wire.md §11.1-§11.2): this side's role, both Hello
/// challenges and the listener's transport key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bind {
    /// This side dialed.
    pub dialer: bool,
    pub own_challenge: [u8; 32],
    pub peer_challenge: [u8; 32],
    /// The listener's transport key (spec/wire.md §11.1 Transport key).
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
    pub fn hit(&self, m: &[u8; 32], p: &Tid, b: &[u8; 32]) -> [u8; 32] {
        beacon_hit(m, p.as_bytes(), b, self.side(true))
    }

    /// A Hit on `beacon` as the peer sends it: what a Hit received must equal.
    pub fn peer_hit(&self, m: &[u8; 32], p: &Tid, b: &[u8; 32]) -> [u8; 32] {
        beacon_hit(m, p.as_bytes(), b, self.side(false))
    }

    /// The tag this side answers a Hit with.
    pub fn tag(&self, m: &[u8; 32], p: &Tid, b: &[u8; 32]) -> [u8; 32] {
        beacon_reply(m, p.as_bytes(), b, self.side(true))
    }

    /// The tag the peer must answer this side's Hit with.
    pub fn peer_tag(&self, m: &[u8; 32], p: &Tid, b: &[u8; 32]) -> [u8; 32] {
        beacon_reply(m, p.as_bytes(), b, self.side(false))
    }

    /// An open signature by this side: over its side, P, the peer's challenge, the listener's key.
    pub fn sign(&self, key: &SigningSecret, p: &Tid) -> Signature {
        sign_open(key, !self.dialer, p, &self.peer_challenge, &self.listener_key)
    }

    /// Whether this side's Hello challenge is the lower (spec/sync-opens.md §4 Listing: of two
    /// sides naming as many units, the one with the lower challenge lists).
    pub fn lower(&self) -> bool {
        self.own_challenge < self.peer_challenge
    }

    /// This connection's place among the connections of the record keyed `r` (spec/sync-opens.md
    /// §1 One connection per pair): its route rank, then `BLAKE3(key = r, dialer challenge ||
    /// listener challenge)`; the smaller stays. Both ends compute the same.
    pub fn pair_order(&self, r: &[u8; 32]) -> (u8, [u8; 32]) {
        let (d, l) = self.challenges();
        (self.rank, osis_crypto::kdf::connection_order(r, d, l))
    }

    /// Whether `sig` is the peer's open signature by `key` on this connection.
    pub fn peer_signed(&self, key: &[u8; 32], p: &Tid, sig: &Signature) -> bool {
        VerifyingKey::from_bytes(key).is_ok_and(|k| verify_open(&k, self.dialer, p, &self.own_challenge, &self.listener_key, sig).is_ok())
    }
}

/// A beacon of a match value (spec/sync-opens.md §5): `BLAKE3(key = kdf("beacon", match, P), r)`.
pub fn beacon_of(m: &[u8; 32], p: &Tid, r: &[u8; 32]) -> [u8; 32] {
    beacon(m, p.as_bytes(), r)
}

/// A credential this node shows in its filter (spec/sync-opens.md §4 Admissible), by its match value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    /// A sync proof, with the sync key it is of.
    Proof([u8; 32], [u8; 32]),
    /// A read proof of a current read epoch.
    Read([u8; 32]),
    /// A head claim key (its public key).
    ClaimKey([u8; 32]),
}

impl Shown {
    /// The match value (spec/sync-opens.md §5 Beacon).
    pub fn matched(&self) -> &[u8; 32] {
        match self {
            Shown::Proof(m, _) | Shown::Read(m) | Shown::ClaimKey(m) => m,
        }
    }

    /// What P opens by on a Hit on it.
    pub fn credential(&self) -> Credential {
        match self {
            Shown::Proof(_, k) => Credential::SyncProof(*k),
            Shown::Read(m) => Credential::ReadProof(*m),
            Shown::ClaimKey(k) => Credential::ClaimKey(*k),
        }
    }

    /// The level an open by it is at.
    pub fn level(&self) -> Level {
        match self {
            Shown::Read(_) => Level::Read,
            _ => Level::Sync,
        }
    }
}

/// A credential this node tests against a peer's filter, with what it proves itself by.
#[derive(Clone, Debug)]
pub enum Tested {
    /// A sync proof, with the sync key it is of.
    Proof([u8; 32], [u8; 32]),
    /// A read proof.
    Read([u8; 32]),
    /// A claim key, its secret half: the Hit carries an open signature by it; `sync` the sync key
    /// of the head sync epoch it is a claim key at, which signs the answer; `holder` the X25519 key
    /// of the claimant keyset it derives from (none: the public's).
    ClaimKey { key: Box<SigningSecret>, sync: [u8; 32], holder: Option<[u8; 32]> },
}

impl Tested {
    /// The match value (spec/sync-opens.md §5 Beacon).
    pub fn matched(&self) -> [u8; 32] {
        match self {
            Tested::Proof(p, _) | Tested::Read(p) => *p,
            Tested::ClaimKey { key, .. } => key.verifying_key().to_bytes(),
        }
    }

    pub fn credential(&self) -> Credential {
        match self {
            Tested::Proof(_, k) => Credential::SyncProof(*k),
            Tested::Read(m) => Credential::ReadProof(*m),
            Tested::ClaimKey { key, .. } => Credential::ClaimKey(key.verifying_key().to_bytes()),
        }
    }

    pub fn level(&self) -> Level {
        match self {
            Tested::Read(_) => Level::Read,
            _ => Level::Sync,
        }
    }
}
