//! Steps: role keys, steps, step IDs and paths (spec/sync-ids.md §2, §3, spec/wire.md §8). A
//! thing's steps form a forest under its tid: roots and children, unsigned; a step counts only by
//! the admin write recording it in `sync.0`.

use crate::cbor::{get_bytes, get_key};
use crate::Error;
use osis_base::cbor::{Limits, decode, encode};
use osis_base::format::{MAX_MESSAGE, MAX_OBJECT_DEPTH};
use osis_base::SyncId;
use osis_base::Value;
use osis_crypto::{RoleKey, Secret32, VerifyingKey, deposit_key, role_key};

/// BLAKE3 of a step's canonical bytes.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct StepId(pub [u8; 32]);

/// A step (spec/wire.md §8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub sync_id: SyncId,
    pub prev: Option<StepId>,
    pub keys: StepKeys,
    /// Raw X25519 public key: the public half of the step key of the sync epoch whose sync key
    /// the step bears.
    pub step_key: [u8; 32],
}

/// The four public keys a step registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepKeys {
    pub sync: VerifyingKey,
    pub write: VerifyingKey,
    pub delete: VerifyingKey,
    pub deposit: VerifyingKey,
}

impl StepKeys {
    /// Role public keys from the role secrets of the sync ID's thing, deposit key from the actor's
    /// deposit seed (spec/sync-ids.md §2).
    pub fn derive(sync: &Secret32, write: &Secret32, admin: &Secret32, deposit_seed: &Secret32, sync_id: &SyncId) -> StepKeys {
        StepKeys {
            sync: role_key(RoleKey::Sync, sync).verifying_key(),
            write: role_key(RoleKey::Write, write).verifying_key(),
            delete: role_key(RoleKey::Delete, admin).verifying_key(),
            deposit: deposit_key(deposit_seed, sync_id).verifying_key(),
        }
    }

    pub fn get(&self, role: RoleKey) -> &VerifyingKey {
        match role {
            RoleKey::Sync => &self.sync,
            RoleKey::Write => &self.write,
            RoleKey::Delete => &self.delete,
        }
    }
}

/// Limits for steps and the structures holding them (spec/wire.md §12).
pub(crate) const OBJECT_LIMITS: Limits = Limits::new(MAX_OBJECT_DEPTH, MAX_MESSAGE);

impl Step {
    /// A root of `sync_id` bearing `keys` and `step_key`.
    pub fn root(sync_id: SyncId, keys: StepKeys, step_key: [u8; 32]) -> Step {
        Step { sync_id, prev: None, keys, step_key }
    }

    /// A child of `parent` bearing `keys` and `step_key`.
    pub fn child(parent: &Step, keys: StepKeys, step_key: [u8; 32]) -> Step {
        Step { sync_id: parent.sync_id, prev: Some(parent.id()), keys, step_key }
    }

    pub fn to_value(&self) -> Value {
        let k = &self.keys;
        Value::List(vec![
            Value::bytes(&self.sync_id.0),
            Value::List(self.prev.iter().map(|p| Value::bytes(&p.0)).collect()),
            Value::bytes(&k.sync.to_bytes()),
            Value::bytes(&k.write.to_bytes()),
            Value::bytes(&k.delete.to_bytes()),
            Value::bytes(&k.deposit.to_bytes()),
            Value::bytes(&self.step_key),
        ])
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        encode(&self.to_value())
    }

    pub fn id(&self) -> StepId {
        StepId(osis_base::hash::hash(&self.to_bytes()))
    }

    pub fn parse(b: &[u8]) -> Result<Step, Error> {
        Step::from_value(&decode(b, &OBJECT_LIMITS)?)
    }

    pub fn from_value(v: &Value) -> Result<Step, Error> {
        let Value::List(items) = v else { return Err(Error::Malformed("step")) };
        let [sync_id, prev, sync, write, delete, deposit, step_key] = items.as_slice() else {
            return Err(Error::Malformed("step"));
        };
        let prev = match prev {
            Value::List(p) => match p.as_slice() {
                [] => None,
                [id] => Some(StepId(get_bytes(id, "step prev")?)),
                _ => return Err(Error::Malformed("step prev")),
            },
            _ => return Err(Error::Malformed("step prev")),
        };
        Ok(Step {
            sync_id: SyncId(get_bytes(sync_id, "step sync ID")?),
            prev,
            keys: StepKeys {
                sync: get_key(sync, "step sync key")?,
                write: get_key(write, "step write key")?,
                delete: get_key(delete, "step delete key")?,
                deposit: get_key(deposit, "step deposit key")?,
            },
            step_key: get_bytes(step_key, "step key")?,
        })
    }
}

/// Whether `path` is a path of `sync_id`: a root of it, then each step a child of the one before
/// (spec/sync-ids.md §3). It says nothing of whether a step counts: only the write recording it
/// does.
pub fn is_path(sync_id: &SyncId, path: &[Step]) -> bool {
    let Some((first, _)) = path.split_first() else { return false };
    first.sync_id == *sync_id && first.prev.is_none() && path.windows(2).all(|w| matches!(w, [p, c] if c.sync_id == p.sync_id && c.prev == Some(p.id())))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) struct Secrets {
        pub write: Secret32,
        pub admin: Secret32,
        pub deposit: Secret32,
        pub sync: Secret32,
    }

    pub(crate) const ID: SyncId = SyncId([5; 15]);

    impl Secrets {
        pub fn new(b: u8) -> Secrets {
            Secrets { write: Secret32::from_bytes([b + 1; 32]), admin: Secret32::from_bytes([b + 2; 32]), deposit: Secret32::from_bytes([b + 3; 32]), sync: Secret32::from_bytes([b + 4; 32]) }
        }
        pub fn keys(&self) -> StepKeys {
            StepKeys::derive(&self.sync, &self.write, &self.admin, &self.deposit, &ID)
        }
        pub fn root(&self) -> Step {
            Step::root(ID, self.keys(), [0; 32])
        }
    }

    // spec/wire.md §8, spec/sync-ids.md §3: step bytes round trip; the ID is BLAKE3 of the bytes;
    // a path is a root of its sync ID, then each step a child of the one before.
    #[test]
    fn steps_and_paths() {
        let g = Secrets::new(10);
        let s0 = g.root();
        assert_eq!(Step::parse(&s0.to_bytes()).unwrap(), s0);
        assert_eq!(s0.id().0, osis_base::hash::hash(&s0.to_bytes()));
        let s1 = Step::child(&s0, Secrets::new(20).keys(), [1; 32]);
        let s2 = Step::child(&s1, Secrets::new(30).keys(), [2; 32]);
        assert!(is_path(&ID, &[s0.clone(), s1.clone(), s2.clone()]));
        assert!(!is_path(&ID, &[s0.clone(), s2.clone()]));
        assert!(!is_path(&ID, std::slice::from_ref(&s1)));
        assert!(!is_path(&SyncId([0; 15]), std::slice::from_ref(&s0)));
    }

    // spec/wire.md §8, §1: step decoder rejections: wrong length, bad prev, bad key.
    #[test]
    fn step_rejections() {
        let s0 = Secrets::new(30).root();
        let Value::List(items) = s0.to_value() else { panic!() };
        let mut short = items.clone();
        short.pop();
        assert!(Step::from_value(&Value::List(short)).is_err());
        let mut two_prev = items.clone();
        two_prev[1] = Value::List(vec![Value::bytes(&[0; 32]), Value::bytes(&[0; 32])]);
        assert!(Step::from_value(&Value::List(two_prev)).is_err());
        let mut bad_key = items.clone();
        bad_key[2] = Value::bytes(&[0; 32]);
        assert!(Step::from_value(&Value::List(bad_key)).is_err());
        let mut short_key = items.clone();
        short_key[6] = Value::bytes(&[0; 31]);
        assert!(Step::from_value(&Value::List(short_key)).is_err());
        let mut long_id = items;
        long_id[0] = Value::bytes(&[0; 16]);
        assert!(Step::from_value(&Value::List(long_id)).is_err());
        assert!(Step::parse(&[0x80]).is_err());
    }
}
