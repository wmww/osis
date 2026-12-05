//! What sync signs entries with (spec/sync-deposits.md, spec/sync-store.md §6): the role keys of a
//! unit's head held here.

use crate::sync::Unit;
use super::Signers;
use crate::engine::Engine;
use crate::error::Result;

impl Engine {
    /// The keys this node signs entries of `s` with: its head's write, delete and deposit keys
    /// where established here.
    pub fn signers(&mut self, s: &Unit) -> Result<Signers> {
        let mut out = Signers::default();
        if let Some((t, o)) = self.recorded_owner(s)? {
            let k = self.head_keys(&t, &o.head)?;
            out.stamp = k.write;
            out.delete = k.delete;
            out.deposit = k.deposit;
        }
        Ok(out)
    }
}
