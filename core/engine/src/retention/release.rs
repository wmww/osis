//! Release (spec/sync-set.md §3): a thing leaving the node closure is dropped once the sync pass
//! in flight with the connected peers has ended, never waiting for an absent peer. Leaving is the
//! node closure's (`sync::units`, which notes what left); when to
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

    /// Releases each of `ts` still outside the node closure (spec/sync-set.md §3; one a unit it
    /// reads carries as a stub is held as that stub from then on): it and what
    /// it was named holder on are judged in the same transaction by what the node holds of a
    /// thing outside its node closure (`retention::needed::Holding`): its content goes as never
    /// received, its certificates stay while a held thing needs them, and the store's own
    /// entries of the commits it deleted whole go (`sync::bodies::forget`).
    /// A lost read access to one of them whose drop is due once released is carried out first
    /// (`lost_at_release`: due, or by an `until` passing alone, whose wait for a pass ends with
    /// the release), so what it retains stays (spec/sync-set.md §3: a retained copy is excepted).
    pub fn released(&mut self, ts: &BTreeSet<Tid>) -> Result<()> {
        let out: BTreeSet<Tid> = ts.iter().filter(|t| !self.core.ix.closure.holds(t)).copied().collect();
        if out.is_empty() {
            return Ok(());
        }
        let things: BTreeSet<Tid> = out.iter().filter(|t| self.core.created(t).is_some() && self.core.ix.secrets.contains_key(t)).copied().collect();
        let mut due = Vec::new();
        for a in things {
            if self.lost_at_release(&a)? {
                due.push(a);
            }
        }
        if !due.is_empty() {
            self.forget_lost(crate::rotation::LostScope::Only(&due))?;
        }
        self.run(|tx| {
            for t in &out {
                tx.core.ix.closure.released(t);
            }
            // and what each was named holder on: needed by it only while it was in the closure
            let named: Vec<Tid> = out.iter().flat_map(|t| tx.core.ix.held.named_on(t).copied().collect::<Vec<_>>()).collect();
            for t in out.iter().copied().chain(named) {
                tx.core.ix.needs_wait.insert(t, crate::retention::needed::Since::Now);
            }
            Ok(())
        })
    }
}
