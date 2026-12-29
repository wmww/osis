//! The duties of links the engine judges and sync drives, each an `Effects` value over what makes it due
//! (notes/sync-driver.md, Duties). What a node owes of keys the engine writes itself, as the
//! passes end (`Engine::passes_in_flight`); losses are `leave`'s.
//!
//! - **Link's end** (spec/links.md §4 Ending revoke): per link whose seed this
//!   node holds (`Engine::held_links`), whether it ends the link now
//!   (`Engine::link_end_due`: its end date come or its key gone, a complete pass of its target's units after);
//!   then it does (`Engine::end_link`). Any node of the sharer holding the seed does it:
//!   a second one finds the first's revoke and owes nothing.
//!
//! A write refused for any reason but a store failure is tried again at the next move of what its value read.
//! State: one value per thing followed; a restart settles every key afresh.

use crate::types::{FromEngine, Result};
use osis_base::ActorId;
use osis_base::memo::Effects;
use osis_engine::Engine;

#[derive(Clone)]
pub struct Life {
    /// The links, each its actor L, whose seed this node holds (`held_links`), as last settled.
    links: Effects<(), Vec<ActorId>>,
    /// Per L followed: whether its link is to be ended, and now (`link_end_due`).
    ends: Effects<ActorId, Option<bool>>,
}

impl Default for Life {
    fn default() -> Life {
        let mut links = Effects::new("life: held links");
        links.want(());
        Life { links, ends: Effects::new("life: links to end") }
    }
}

impl std::fmt::Debug for Life {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Life").finish_non_exhaustive()
    }
}

impl Life {
    /// Follows what moved; runs each duty when due. Whether one wrote.
    ///
    /// Ends each link whose value moved and settles due (`link_end_due`); one whose
    /// seed went is followed no more once it settles owing nothing.
    pub fn settle(&mut self, engine: &mut Engine) -> Result<bool> {
        if !self.links.due().is_empty()
            && let Some((_, ks)) = self.links.try_settle(&(), || engine.held_links().isolate().map(|v| v.map(|v| v.iter().map(|h| h.l).collect()).unwrap_or_default()))?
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
                Some(_) if !engine.held_links().isolate()?.is_some_and(|v| v.iter().any(|h| h.l == k)) => self.ends.unwant(&k),
                _ => {}
            }
        }
        Ok(acted)
    }
}
