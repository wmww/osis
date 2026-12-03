//! A unit's secrets and steps, as an admin issues them (the store's and streams' tests).

use osis_base::Tid;
use osis_blob::{Step, StepKeys, Unit};
use osis_crypto::{RoleKey, Secret32, SigningSecret, X25519Secret, role_key};

/// A unit's role secrets and the steps issued so far, from its root: one secret is its first
/// secret of every role, so the root bears its first keys.
#[derive(Clone)]
pub struct Sid {
    /// Its kept unit (stamps, deposits and Deletes go to kept units alone).
    pub id: Unit,
    pub sync: Secret32,
    pub write: Secret32,
    pub admin: Secret32,
    pub steps: Vec<Step>,
}

/// A step key standing for step `n`'s.
fn step_key(n: u64) -> [u8; 32] {
    X25519Secret::from_secret(&Secret32::from_bytes([n as u8 ^ 0x3c; 32])).public()
}

impl Sid {
    pub fn new(b: u8) -> Sid {
        let g = Secret32::from_bytes([b; 32]);
        let id = Unit::kept(Tid::from_bytes([b; 15]));
        let keys = StepKeys::derive(&g, &g, &g);
        let root = Step::root(id.tid, keys, step_key(0));
        Sid { id, sync: g.clone(), write: g.clone(), admin: g, steps: vec![root] }
    }
    pub fn keys(&self) -> StepKeys {
        StepKeys::derive(&self.sync, &self.write, &self.admin)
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
    /// The next step (a child of the last).
    pub fn issue(&self) -> Step {
        Step::child(self.steps.last().unwrap(), self.keys(), step_key(self.steps.len() as u64))
    }
    /// Rotates the write and sync secrets and issues the next step.
    pub fn rotate(&mut self, b: u8) -> Step {
        self.write = Secret32::from_bytes([b; 32]);
        self.sync = Secret32::from_bytes([b + 1; 32]);
        let st = self.issue();
        self.steps.push(st.clone());
        st
    }
    /// Step `n`, a child of `parent`, whose write secret is `[w; 32]` (the other secrets as
    /// they are; nothing issued here changes).
    pub fn child(&self, parent: &Step, n: u64, w: u8) -> Step {
        let write = Secret32::from_bytes([w; 32]);
        let keys = StepKeys::derive(&self.sync, &write, &self.admin);
        Step::child(parent, keys, step_key(n))
    }
    pub fn root(&self) -> &Step {
        &self.steps[0]
    }
    pub fn head(&self) -> &Step {
        self.steps.last().unwrap()
    }
}

/// `Store::serve_path` of the store's path with `steps` spliced on: from a root, or after the
/// step its first `prev` names (as the store's path would follow `sync.0` recording them).
pub trait Serve {
    fn serve(&mut self, s: &Sid, steps: &[Step]);
}

impl Serve for osis_sync::Store {
    fn serve(&mut self, s: &Sid, steps: &[Step]) {
        let u = s.id;
        let mut path = self.path(&u).unwrap().map(|p| p.steps.clone()).unwrap_or_default();
        match steps.first().and_then(|f| f.prev) {
            None => path.clear(),
            Some(p) => path.truncate(path.iter().position(|x| x.id() == p).map_or(0, |i| i + 1)),
        }
        path.extend(steps.iter().cloned());
        self.serve_path(&u, &u.tid, &osis_engine::sync::Path { steps: path }).unwrap();
    }
}
