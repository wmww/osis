//! What waits on word from peers, or on sync: complete passes and self-removals held elsewhere
//! (`held`), parts asked for (`missing`), entries to open again (`redeliver`), stranded reports
//! (`stranded`).

pub(crate) mod held;
pub(crate) mod missing;
pub(crate) mod redeliver;
pub(crate) mod stranded;
use osis_base::CommitId;
use osis_base::memo::{Cutoff, Stamped};

crate::engine::group::derived! {
/// What sync is asked for.
pub(crate) struct Kept {
    /// `Engine::pass_wanted` per unit asked, refreshed by `follow`.
    pass_wanted: Cutoff<crate::sync::Unit, Option<u64>> = "sync: pass wanted",
    /// The commits whose held entries are wanted opened again (`Engine::redeliver_feed`), each
    /// with how many times it was named: named by the redelivery table (`redeliver`), sync
    /// follows them and lets each go once its entries opened (`Engine::redelivered`). Not put
    /// back by a rollback: naming one a rollback undid costs a look; never removed in a
    /// transaction, so a rollback leaves no owed commit unnamed.
    redeliver: Stamped<CommitId, u64> = "engine: redeliver",
}
}

impl Kept {
    /// What a reload keeps: the commits sync still opens again.
    pub(crate) fn carry(&mut self, was: &mut Kept) {
        self.redeliver = std::mem::take(&mut was.redeliver);
    }
}
