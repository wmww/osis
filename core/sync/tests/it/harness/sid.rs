//! A unit's secrets and the heads they make (the store's and streams' tests): each `Step` is the
//! head of one set of role secrets, one epoch per role.

use osis_base::Tid;
use osis_blob::Unit;
use osis_blob::{Head, HeadId, HeadSync};
use osis_crypto::{RoleKey, Secret32, SigningSecret, VerifyingKey, X25519Secret, role_key};

/// The public role keys of one head.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keys {
    pub sync: VerifyingKey,
    pub write: VerifyingKey,
    pub delete: VerifyingKey,
    pub deposit: VerifyingKey,
}

/// One head of a unit: its keys and step key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub unit: Unit,
    pub head: Head,
    pub keys: Keys,
    pub step_key: [u8; 32],
}

impl Step {
    fn of(id: Unit, sync: &Secret32, write: &Secret32, admin: &Secret32, step_key: [u8; 32]) -> Step {
        let vk = |r, s| role_key(r, s).verifying_key();
        let keys = Keys { sync: vk(RoleKey::Sync, sync), write: vk(RoleKey::Write, write), delete: vk(RoleKey::Delete, admin), deposit: vk(RoleKey::Deposit, sync) };
        let head = Head::new(id.tid, vec![HeadSync { sync: Some(keys.sync), deposit: Some(keys.deposit), step_keys: vec![step_key] }], vec![keys.write], vec![keys.delete]);
        Step { unit: id, head, keys, step_key }
    }

    pub fn id(&self) -> HeadId {
        self.head.id()
    }
}

/// A unit's role secrets and the heads made so far: one secret is its first secret of every
/// role, so the first head bears its first keys.
#[derive(Clone)]
pub struct Sid {
    pub id: Unit,
    pub sync: Secret32,
    pub write: Secret32,
    pub admin: Secret32,
    pub steps: Vec<Step>,
}

pub const THING: Tid = Tid::from_bytes([0x51; 15]);

/// A step key standing for head `n`'s.
fn step_key(n: u64) -> [u8; 32] {
    X25519Secret::from_secret(&Secret32::from_bytes([n as u8 ^ 0x3c; 32])).public()
}

impl Sid {
    /// A thing unit of thing `[b; 15]`: for a node reading it.
    pub fn new(b: u8) -> Sid {
        Sid::of(Unit::thing(Tid::from_bytes([b; 15])), b)
    }
    /// A kept unit of thing `[b; 15]`: for a node keeping it unread.
    pub fn kept(b: u8) -> Sid {
        Sid::of(Unit::kept(Tid::from_bytes([b; 15])), b)
    }
    fn of(id: Unit, b: u8) -> Sid {
        let g = Secret32::from_bytes([b; 32]);
        let root = Step::of(id, &g, &g, &g, step_key(0));
        Sid { id, sync: g.clone(), write: g.clone(), admin: g, steps: vec![root] }
    }
    pub fn delete(&self) -> SigningSecret {
        role_key(RoleKey::Delete, &self.admin)
    }
    pub fn write_key(&self) -> SigningSecret {
        role_key(RoleKey::Write, &self.write)
    }
    pub fn sync_key(&self) -> SigningSecret {
        role_key(RoleKey::Sync, &self.sync)
    }
    pub fn deposit_key(&self) -> SigningSecret {
        role_key(RoleKey::Deposit, &self.sync)
    }
    /// The head of the secrets as they are now.
    pub fn issue(&self) -> Step {
        Step::of(self.id, &self.sync, &self.write, &self.admin, step_key(self.steps.len() as u64))
    }
    /// Rotates the write and sync secrets: the head they make.
    pub fn rotate(&mut self, b: u8) -> Step {
        self.write = Secret32::from_bytes([b; 32]);
        self.sync = Secret32::from_bytes([b + 1; 32]);
        let st = self.issue();
        self.steps.push(st.clone());
        st
    }
    /// Head `n` whose write secret is `[w; 32]` (the other secrets as they are; nothing made
    /// here changes).
    pub fn child(&self, n: u64, w: u8) -> Step {
        Step::of(self.id, &self.sync, &Secret32::from_bytes([w; 32]), &self.admin, step_key(n))
    }
    pub fn root(&self) -> &Step {
        &self.steps[0]
    }
    pub fn head(&self) -> &Step {
        self.steps.last().unwrap()
    }
}

/// `Store::serve_head` of `step`'s head.
pub trait Serve {
    fn serve(&mut self, step: &Step);
}

impl Serve for osis_sync::Store {
    fn serve(&mut self, step: &Step) {
        self.serve_head(&step.unit, &step.head).unwrap();
    }
}
