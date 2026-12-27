//! Release (spec/sync-set.md §3): a thing leaving the node closure is dropped once the sync pass
//! in flight with the connected peers has ended, never waiting for an absent peer. Leaving is the
//! node closure's (`closure`, which notes what left); when to
//! drop is sync's (`osis_sync::leave`); dropping is here.

use crate::engine::Engine;
use crate::error::Result;
use osis_base::Tid;
use std::collections::BTreeSet;

impl Engine {
    /// The things that left the node closure and are not released yet (spec/sync-set.md §3). A
    /// stamped read.
    pub fn left_closure(&self) -> BTreeSet<Tid> {
        self.core.ix.closure.left().keys().copied().collect()
    }

    /// Whether `t` left the node closure and is not released yet. A stamped read.
    pub fn has_left(&self, t: &Tid) -> bool {
        self.core.ix.closure.left_at(t).is_some()
    }

    /// The things that left the node closure since `f`'s last read; its first gives every one not released yet.
    pub fn left_added(&self, f: &mut Option<osis_base::memo::Feed<Tid>>) -> Vec<Tid> {
        match f {
            Some(f) => f.added(),
            None => {
                *f = Some(self.core.ix.closure.left_feed());
                self.left_closure().into_iter().collect()
            }
        }
    }

    /// Releases each of `ts` still outside the node closure (spec/sync-set.md §3): it and what
    /// it was named holder on are judged in the same transaction by what the node holds of a
    /// thing outside its node closure (`retention::needed::Holding`): its content goes as never
    /// received, its certificates stay while a held thing needs them, and the store's own
    /// entries of the commits it deleted whole go (`per_unit::bodies::forget`).
    /// A loss of read on one of them is carried out first, so that what it retains stays.
    pub fn released(&mut self, ts: &BTreeSet<Tid>) -> Result<()> {
        let out: BTreeSet<Tid> = ts.iter().filter(|t| !self.core.ix.closure.holds(t)).copied().collect();
        if out.is_empty() {
            return Ok(());
        }
        let lost: Vec<Tid> = out.iter().filter(|t| self.core.created(t).is_some()).copied().filter(|t| self.judged(|st| matches!(st.loss(t), Some(crate::keys::lost::Loss::Ended | crate::keys::lost::Loss::Timed(_))))).collect();
        self.run(|tx| {
            if !lost.is_empty() {
                crate::keys::lost::drop_things(tx, &lost, &[])?;
            }
            for t in &out {
                tx.core.ix.closure.released(t);
            }
            // and what each was named holder on: needed by it only while it was in the closure
            let named: Vec<Tid> = out.iter().flat_map(|t| tx.core.ix.held.named_on(t).copied().collect::<Vec<_>>()).collect();
            for t in out.iter().copied().chain(named) {
                tx.core.ix.needed.released(t);
            }
            Ok(())
        })
    }
}
