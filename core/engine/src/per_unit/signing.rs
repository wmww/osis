//! What sync signs entries with (spec/sync-deposits.md, spec/sync-store.md §6): the role keys of a
//! unit's head held here.

use crate::sync::Unit;
use crate::sync::SigningKeys;
use crate::engine::Engine;
use crate::error::Result;

impl Engine {
    /// The keys this node signs entries of `s` with: its head's write and deposit keys where
    /// established here.
    pub fn signing_keys(&mut self, s: &Unit) -> Result<SigningKeys> {
        let mut out = SigningKeys::default();
        if let Some(o) = self.unit_head(&s.tid)?.filter(|o| o.established) {
            let k = self.head_keys(&s.tid, &o.head)?;
            out.stamp = k.write;
            out.deposit = k.deposit;
        }
        Ok(out)
    }
}
