//! Who the node is (spec/permissions.md §1.1, spec/sync-set.md §1): its key actor, a 32-byte seed that
//! never leaves it, and the node thing minted with it, which it signs as. Creation records of new
//! things (spec/data-model.md §1).

use osis_base::{CreationRecord, Tid};
use osis_crypto::{CryptoRngCore, KeyActor, Secret32};

/// The node's key actor and its node thing.
#[derive(Clone)]
pub struct Identity {
    seed: Secret32,
    actor: KeyActor,
    record: CreationRecord,
    tid: Tid,
}

impl Identity {
    /// The node of seed `seed`, its node thing minted with creation nonce `nonce`.
    pub fn node(seed: Secret32, nonce: [u8; 32]) -> Identity {
        let actor = KeyActor::from_seed(&seed);
        let record = CreationRecord::with_key(actor.keys().clone(), nonce);
        Identity { tid: record.tid(), seed, actor, record }
    }

    /// A fresh node: a random seed and nonce.
    pub fn generate(rng: &mut dyn CryptoRngCore) -> Identity {
        let seed = Secret32::random(rng);
        let mut nonce = [0u8; 32];
        rng.fill_bytes(&mut nonce);
        Identity::node(seed, nonce)
    }

    /// The node thing's tid.
    pub fn tid(&self) -> Tid {
        self.tid
    }
    /// The node thing's record.
    pub fn record(&self) -> &CreationRecord {
        &self.record
    }
    pub fn actor(&self) -> &KeyActor {
        &self.actor
    }
    #[doc(hidden)]
    pub fn seed(&self) -> &Secret32 {
        &self.seed
    }
}

/// A fresh record for a link's thing K of `admin`, made for `target` (spec/links.md §1 Link).
pub fn link_record(admin: Tid, target: Tid, rng: &mut dyn CryptoRngCore) -> CreationRecord {
    CreationRecord { link: Some(target), ..thing_record(admin, None, rng) }
}

/// A fresh record for a thing whose mint admin is `admin` (32 random nonce bytes), ending at
/// `expires` (wall ms; `None`: never).
pub fn thing_record(admin: Tid, expires: Option<u64>, rng: &mut dyn CryptoRngCore) -> CreationRecord {
    let mut nonce = [0u8; 32];
    rng.fill_bytes(&mut nonce);
    CreationRecord { expires, ..CreationRecord::with_admin(admin, nonce) }
}
