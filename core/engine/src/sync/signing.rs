//! What sync signs entries with (spec/sync-deposits.md, spec/sync-store.md §6): the role keys of a
//! unit's head held here.

use crate::sync::Unit;
use super::Signers;
use crate::engine::Engine;
use crate::error::Result;

impl Engine {
    /// The keys this node signs entries of `s` with: its head's write and deposit keys where
    /// established here.
    pub fn signers(&mut self, s: &Unit) -> Result<Signers> {
        let mut out = Signers::default();
        if let Some(o) = self.unit_head(&s.tid)?.filter(|o| o.established) {
            let k = self.head_keys(&s.tid, &o.head)?;
            out.stamp = k.write;
            out.deposit = k.deposit;
        }
        Ok(out)
    }
}
