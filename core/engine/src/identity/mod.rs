//! Who the node is (spec/actors.md §1, spec/sync-set.md §1): an actor with nothing behind it, its node root, of one key
//! whose seed never leaves the node. Creation records of new things (spec/data-model.md §1).

use osis_base::{CreationRecord, LevelKeys, Tid};
use osis_crypto::{ActorSecret, CryptoRng, Secret32, ActingKeys};

/// The node root and its key.
#[derive(Clone)]
pub struct Identity {
    key: ActorSecret,
    record: CreationRecord,
    tid: Tid,
}

impl Identity {
    /// The node of seed `seed`, its node root of creation nonce `nonce`.
    pub fn node(seed: Secret32, nonce: [u8; 32]) -> Identity {
        let key = ActorSecret::from_seed(&seed);
        // it is of no thing: bytes that open to none
        let of = osis_base::hash::derive_key("osis node root of", seed.expose());
        let record = CreationRecord::actor(LevelKeys::one(key.key().clone()), of, nonce);
        Identity { tid: record.tid(), key, record }
    }

    /// A fresh node: a random seed and nonce.
    pub fn generate(rng: &mut dyn CryptoRng) -> Identity {
        let seed = Secret32::random(rng);
        Identity::node(seed, nonce(rng))
    }

    /// The node root's tid.
    pub fn tid(&self) -> Tid {
        self.tid
    }
    /// The node root's record.
    pub fn record(&self) -> &CreationRecord {
        &self.record
    }
    pub fn key(&self) -> &ActorSecret {
        &self.key
    }
    /// What signs as the node root.
    pub fn acting_keys(&self) -> Option<ActingKeys> {
        ActingKeys::new(self.tid, [self.key.clone()])
    }
}

fn nonce(rng: &mut dyn CryptoRng) -> [u8; 32] {
    let mut nonce = [0u8; 32];
    rng.fill_bytes(&mut nonce);
    nonce
}

/// A fresh record for a thing whose mint admin is `admin`, ending at `expires` (wall ms; `None`: never).
pub fn thing_record(admin: Tid, expires: Option<u64>, rng: &mut dyn CryptoRng) -> CreationRecord {
    CreationRecord { expires, ..CreationRecord::with_admin(admin, nonce(rng)) }
}

/// The record of a fresh actor of `thing`, with its first keys, and what opens its commitment to it.
pub fn actor_record(keys: LevelKeys, thing: &Tid, rng: &mut dyn CryptoRng) -> (CreationRecord, [u8; 32]) {
    let opener = nonce(rng);
    (CreationRecord::actor(keys, osis_crypto::actor_of(thing, &opener), nonce(rng)), opener)
}
