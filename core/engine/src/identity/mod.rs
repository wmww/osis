//! Who the node is (spec/actors.md §1, spec/sync-set.md §1): its own actor, a freestanding one of one key whose seed never leaves the
//! node, and the node root, an ordinary thing minted with that actor. Records of new things and actors.

use osis_base::{ActorId, ActorKind, ActorRecord, CreationRecord, ActingKeySet, Tid};
use osis_crypto::{ActingSecrets, ActingSecret, CryptoRng, Secret32};

/// The node's actor with its key, and the node root.
#[derive(Clone)]
pub struct Identity {
    key: ActingSecret,
    record: ActorRecord,
    actor: ActorId,
    root: CreationRecord,
    tid: Tid,
}

impl Identity {
    /// The node of seed `seed`, its actor of nonce `nonce`. The node root's nonce comes of the seed: who knows the actor's record
    /// knows nothing of the node root.
    pub fn node(seed: Secret32, nonce: [u8; 32]) -> Identity {
        let key = ActingSecret::from_seed(&seed);
        let record = ActorRecord { keys: ActingKeySet::one(key.key().clone()), kind: ActorKind::Freestanding, nonce };
        let actor = record.id();
        let root = CreationRecord::new(actor, osis_base::hash::derive_key("osis node root", seed.expose()));
        Identity { tid: root.tid(), root, actor, key, record }
    }

    /// A fresh node: a random seed and nonce.
    pub fn generate(rng: &mut dyn CryptoRng) -> Identity {
        let seed = Secret32::random(rng);
        Identity::node(seed, nonce(rng))
    }

    /// The node's actor.
    pub fn actor(&self) -> ActorId {
        self.actor
    }
    /// The node root.
    pub fn root(&self) -> Tid {
        self.tid
    }
    /// The record of the node's actor.
    pub fn record(&self) -> &ActorRecord {
        &self.record
    }
    pub fn root_record(&self) -> &CreationRecord {
        &self.root
    }
    pub fn key(&self) -> &ActingSecret {
        &self.key
    }
    /// What signs as the node's actor.
    pub fn acting_keys(&self) -> Option<ActingSecrets> {
        ActingSecrets::new(self.actor, [self.key.clone()])
    }
}

fn nonce(rng: &mut dyn CryptoRng) -> [u8; 32] {
    let mut nonce = [0u8; 32];
    rng.fill_bytes(&mut nonce);
    nonce
}

/// A fresh record for a thing whose mint admin is `admin`, ending at `expires` (wall ms; `None`: never).
pub fn thing_record(admin: ActorId, expires: Option<u64>, rng: &mut dyn CryptoRng) -> CreationRecord {
    CreationRecord { expires, ..CreationRecord::new(admin, nonce(rng)) }
}

/// The record of a fresh actor of `thing`, with its first keys, and what opens its commitment to it.
pub fn actor_record(keys: ActingKeySet, thing: &Tid, rng: &mut dyn CryptoRng) -> (ActorRecord, [u8; 32]) {
    let opener = nonce(rng);
    (ActorRecord { keys, kind: ActorKind::Owned { of: osis_crypto::actor_of(thing, &opener) }, nonce: nonce(rng) }, opener)
}
