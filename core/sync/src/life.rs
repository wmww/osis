//! The duties of links the engine judges and sync drives, each an `Effects` value over what makes it due
//! (notes/sync-driver.md, Duties). What a node owes of keys the engine writes itself, as the
//! passes end (`Engine::passes_in_flight`); losses are `leave`'s.
//!
//! - **Endings** (spec/links.md §4 Ending revoke, spec/permissions.md §2.5): per link whose seed this node holds (`Engine::held_links`), and per
//!   grant with may-grant whose holder left where this node is an admin (`Engine::left_open`), whether it ends that now
//!   (`Engine::end_due`: a complete pass of the thing's units after it came to be so); then it does (`Engine::end`). Any such node
//!   does it: a second one finds the first's lowering and owes nothing.
//!
//! A write refused for any reason but a store failure is tried again at the next move of what its value read.
//! State: one value per thing followed; a restart settles every key afresh.

use crate::types::{FromEngine, Result};
use osis_base::ActorId;
use osis_base::memo::Effects;
use osis_engine::Engine;
use osis_engine::flows::Ending;

#[derive(Clone)]
pub struct Life {
    /// The links, each its actor L, whose seed this node holds (`held_links`), as last settled.
    links: Effects<(), Vec<ActorId>>,
    /// Per link and per grant of one who left: whether it is to be ended, and now (`end_due`).
    ends: Effects<Ending, Option<bool>>,
}

impl Default for Life {
    fn default() -> Life {
        let mut links = Effects::new("life: held links");
        links.want(());
        Life { links, ends: Effects::new("life: to end") }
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
    /// Ends each link whose value moved and settles due (`end_due`); one whose
    /// seed went is followed no more once it settles owing nothing.
    pub fn settle(&mut self, engine: &mut Engine) -> Result<bool> {
        if !self.links.due().is_empty()
            && let Some((_, ks)) = self.links.try_settle(&(), || engine.held_links().isolate().map(|v| v.map(|v| v.iter().map(|h| h.l).collect()).unwrap_or_default()))?
        {
            for k in ks {
                if !self.ends.wants(&Ending::Link(k)) {
                    self.ends.want(Ending::Link(k));
                }
            }
        }
        for (t, a) in engine.left_open().isolate()?.unwrap_or_default() {
            if !self.ends.wants(&Ending::Left(t, a)) {
                self.ends.want(Ending::Left(t, a));
            }
        }
        let mut acted = false;
        for k in self.ends.due() {
            match self.ends.try_settle(&k, || engine.end_due(&k).isolate().map(Option::unwrap_or_default))? {
                Some((_, Some(true))) => acted |= engine.end(&k).isolate()?.is_some(),
                // the pass it waits for is asked for in this step: nothing else may come to wake the node
                Some((_, Some(false))) => acted = true,
                Some(_) if !follows(engine, &k)? => self.ends.unwant(&k),
                _ => {}
            }
        }
        Ok(acted)
    }
}

/// Whether `e` may still come to be due.
fn follows(engine: &mut Engine, e: &Ending) -> Result<bool> {
    Ok(match e {
        Ending::Link(l) => engine.held_links().isolate()?.is_some_and(|v| v.iter().any(|h| h.l == *l)),
        Ending::Left(t, a) => engine.left_open().isolate()?.is_some_and(|v| v.contains(&(*t, *a))),
    })
}
