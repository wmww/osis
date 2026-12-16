//! The duties of links the engine judges and sync drives, each an `Effects` value over what makes it due
//! (notes/sync-driver.md, Duties). What a node owes of keys and finalized grants the engine writes itself, as the
//! passes end (`Engine::passes_in_flight`); losses are `leave`'s.
//!
//! - **Joiner's leave** (spec/links.md §3 Joiner's leave): per thing this node reads, whether it is a link
//!   this node's account joined whose K's grant on its target ended (`Engine::joined_link_ended`); one
//!   that became so is left (`Engine::leave_link`).
//! - **Link finalization** (spec/links.md §4 Finalized): per link's thing K whose seed this
//!   node holds (`Engine::held_links`), the link keys it finalizes now
//!   (`Engine::link_finalize_due`: expired or self-removed, a complete pass of K's units after);
//!   each is finalized (`Engine::finalize_link`). Any node of the sharer holding the seed does it:
//!   a second one's finalization finds the first's explicit write and owes nothing.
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
    /// Per K followed: the link keys due to finalize (`link_finalize_due`).
    finals: Effects<Tid, Vec<osis_base::KeyActorId>>,
}

impl Default for Life {
    fn default() -> Life {
        let mut links = Effects::new("life: held links");
        links.want(());
        Life { set: SyncsFollow::default(), leaves: Effects::new("life: joiner's leave"), links, finals: Effects::new("life: link finalization") }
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
        Ok(self.finalize(engine)? | self.leave(engine, store)?)
    }

    /// Finalizes each link whose K's value moved and settles due (`link_finalize_due`); a K whose
    /// seed went is followed no more once it settles owing nothing. Whether it wrote.
    fn finalize(&mut self, engine: &mut Engine) -> Result<bool> {
        if !self.links.due().is_empty()
            && let Some((_, ks)) = self.links.try_settle(&(), || engine.held_links().isolate().map(|v| v.map(|v| v.iter().map(|h| h.k).collect()).unwrap_or_default()))?
        {
            for k in ks {
                if !self.finals.wants(&k) {
                    self.finals.want(k);
                }
            }
        }
        let mut acted = false;
        for k in self.finals.due() {
            match self.finals.try_settle(&k, || engine.link_finalize_due(&k).isolate().map(Option::unwrap_or_default))? {
                Some((_, ls)) if !ls.is_empty() => {
                    for l in ls {
                        acted |= engine.finalize_link(&k, &l).isolate().map(|w| w.is_some())?;
                    }
                }
                Some(_) if !engine.held_links().isolate()?.is_some_and(|v| v.iter().any(|h| h.k == k)) => self.finals.unwant(&k),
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
