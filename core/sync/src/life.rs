//! The duties of links the engine judges and sync drives, each an `Effects` value over what makes it due
//! (notes/sync-driver.md, Duties). What a node owes of keys the engine writes itself, as the
//! passes end (`Engine::passes_in_flight`); losses are `leave`'s.
//!
//! - **Joiner's leave** (spec/links.md §3 Joiner's leave): per thing this node reads, whether it is a link
//!   this node's account joined whose K's grant on its target ended (`Engine::joined_link_ended`); one
//!   that became so is left (`Engine::leave_link`).
//! - **Link's end** (spec/links.md §4 Sharer's removal): per link's thing K whose seed this
//!   node holds (`Engine::held_links`), whether it ends the link now
//!   (`Engine::link_end_due`: its end date come or its key gone, a complete pass of K's units after);
//!   then it does (`Engine::end_link`). Any node of the sharer holding the seed does it:
//!   a second one finds the first's removal and owes nothing.
//!
//! A write refused for any reason but a store failure is tried again at the next move of what its value read.
//! State: one value per thing followed; a restart settles every key afresh.

use crate::set::SyncsFollow;
use crate::store::Store;
use crate::types::{FromEngine, Holding, Result};
use osis_base::Tid;
use osis_base::memo::Effects;
use osis_blob::UnitKind;
use osis_engine::Engine;

#[derive(Clone)]
pub struct Life {
    set: SyncsFollow,
    /// Per thing read: a link its account joined that ended (`joined_link_ended`).
    leaves: Effects<Tid, bool>,
    /// The link's things K whose seed this node holds (`held_links`), as last settled.
    links: Effects<(), Vec<Tid>>,
    /// Per K followed: whether its link is to be ended, and now (`link_end_due`).
    ends: Effects<Tid, Option<bool>>,
}

impl Default for Life {
    fn default() -> Life {
        let mut links = Effects::new("life: held links");
        links.want(());
        Life { set: SyncsFollow::default(), leaves: Effects::new("life: joiner's leave"), links, ends: Effects::new("life: links to end") }
    }
}

impl std::fmt::Debug for Life {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Life").finish_non_exhaustive()
    }
}

impl Life {
    /// Follows what moved; runs each duty when due. Whether one wrote.
    pub fn settle(&mut self, engine: &mut Engine, store: &Store) -> Result<bool> {
        Ok(self.end(engine)? | self.leave(engine, store)?)
    }

    /// Ends each link whose K's value moved and settles due (`link_end_due`); a K whose
    /// seed went is followed no more once it settles owing nothing. Whether it wrote.
    fn end(&mut self, engine: &mut Engine) -> Result<bool> {
        if !self.links.due().is_empty()
            && let Some((_, ks)) = self.links.try_settle(&(), || engine.held_links().isolate().map(|v| v.map(|v| v.iter().map(|h| h.k).collect()).unwrap_or_default()))?
        {
            for k in ks {
                if !self.ends.wants(&k) {
                    self.ends.want(k);
                }
            }
        }
        let mut acted = false;
        for k in self.ends.due() {
            match self.ends.try_settle(&k, || engine.link_end_due(&k).isolate().map(Option::unwrap_or_default))? {
                Some((_, Some(true))) => acted |= engine.end_link(&k).isolate()?.is_some(),
                // the pass it waits for is asked for in this step: nothing else may come to wake the node
                Some((_, Some(false))) => acted = true,
                Some(_) if !engine.held_links().isolate()?.is_some_and(|v| v.iter().any(|h| h.k == k)) => self.ends.unwant(&k),
                _ => {}
            }
        }
        Ok(acted)
    }

    /// Leaves each joined link that ended.
    fn leave(&mut self, engine: &mut Engine, store: &Store) -> Result<bool> {
        for (s, _, now) in self.set.settle(store) {
            if s.kind == UnitKind::Thing {
                match now {
                    Some(Holding::Read) => self.leaves.want(s.tid),
                    _ => self.leaves.unwant(&s.tid),
                }
            }
        }
        let mut acted = false;
        for k in self.leaves.due() {
            if self.leaves.settle(&k, || engine.joined_link_ended(&k)).is_some_and(|x| x.1) {
                acted |= engine.leave_link(&k).isolate()?.is_some();
            }
        }
        Ok(acted)
    }
}
