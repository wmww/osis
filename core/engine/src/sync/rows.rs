//! The sync set kept per unit (spec/sync-set.md §2): each thing that may have entered the
//! closure (`Engine::things_entered`) followed through its own `Effects` key (whether the closure
//! holds it, and its `thing_sync`), folded per unit into a stamped row, so a reader of one
//! unit's holding, or of the read things, moves with what moved and costs that, never the
//! closure. `Engine::sync_set` folds the whole for listing.

use super::{Holding, ThingsFeed, Unit};
use crate::Engine;
use crate::error::Result;
use osis_base::memo::{Effects, Feed, Quiet, Stamped, StampedSet, Unrecorded};
use osis_base::Tid;
#[cfg(debug_assertions)]
use std::collections::BTreeSet;

#[derive(Clone)]
pub(crate) struct SyncRows {
    entered: ThingsFeed,
    /// Per thing that entered, the unit it is synced under and how (`Engine::thing_sync`;
    /// `None`: out of the closure, followed no more).
    thing: Effects<Tid, Option<Option<(Unit, Holding)>>>,
    /// Per unit of the sync set, how it is held, read per unit. A unit is its thing's alone, so
    /// one thing names it.
    pub(crate) held: Stamped<Unit, Holding>,
    /// `held`'s keys: a feed gives the units entering it.
    ids: StampedSet<Unit>,
    /// The things opening their unit by a read secret, read or held as a stub (read per thing;
    /// a feed gives those added).
    pub(crate) read: StampedSet<Tid>,
    /// The follow's fixed point.
    quiet: Quiet,
    /// Debug builds: the things followed in the closure, and the closure last compared with them.
    #[cfg(debug_assertions)]
    things: BTreeSet<Tid>,
    #[cfg(debug_assertions)]
    checked: Option<std::sync::Arc<std::collections::BTreeSet<Tid>>>,
}

impl Default for SyncRows {
    fn default() -> Self {
        SyncRows {
            entered: ThingsFeed::default(),
            thing: Effects::new("sync: set rows"),
            held: Stamped::default(),
            ids: StampedSet::default(),
            read: StampedSet::default(),
            quiet: Quiet::default(),
            #[cfg(debug_assertions)]
            things: BTreeSet::new(),
            #[cfg(debug_assertions)]
            checked: None,
        }
    }
}

impl SyncRows {
    /// Thing `t` is synced under `was` before and `now` now.
    fn moved(&mut self, t: &Tid, was: Option<(Unit, Holding)>, now: Option<(Unit, Holding)>) {
        if let Some((u, h)) = was {
            self.held.remove(&u);
            self.ids.remove(&u);
            if h.opens() {
                self.read.remove(t);
            }
        }
        if let Some((u, h)) = now {
            self.held.insert(u, h);
            self.ids.insert(u);
            if h.opens() {
                self.read.insert(*t);
            }
        }
    }
}

impl Engine {
    /// Brings the sync set's rows up to date: work in proportion to the things that may have
    /// entered and those whose place or keys moved (spec/sync-set.md §2 Cost).
    pub(crate) fn follow_rows(&mut self) -> Result<()> {
        if self.rows_quiet() {
            return Ok(());
        }
        osis_base::costs::count("sync set: follows", u64::from(!self.rows_settled(Quiet::holds_here)));
        let _u = Unrecorded::start();
        let from = Quiet::begin();
        let mut r = std::mem::take(&mut self.core.sync_rows);
        let out = self.follow_rows_in(&mut r);
        r.quiet.ended(from, out.is_ok());
        self.core.sync_rows = r;
        out
    }

    /// Whether `follow_rows` is at its fixed point (`Quiet`): a follow would do nothing.
    pub(crate) fn rows_quiet(&self) -> bool {
        self.rows_settled(Quiet::holds)
    }

    /// `rows_quiet` by `at` (`Quiet::holds`, or `holds_here` to count a follow).
    pub(crate) fn rows_settled(&self, at: fn(&Quiet, bool) -> bool) -> bool {
        let r = &self.core.sync_rows;
        at(&r.quiet, r.thing.idle())
    }

    fn follow_rows_in(&mut self, r: &mut SyncRows) -> Result<()> {
        let entered = self.things_entered(&mut r.entered)?;
        osis_base::costs::count("sync set: entered", entered.len() as u64);
        for t in entered {
            r.thing.want(t);
        }
        let due = r.thing.due();
        #[cfg(debug_assertions)]
        let moved = !due.is_empty();
        osis_base::costs::count("sync set: settled", due.len() as u64);
        for t in due {
            let Some((was, now)) = r.thing.try_settle(&t, || if self.in_sync_things(&t)? { Ok::<_, crate::error::Error>(Some(self.thing_sync(&t)?.unit(&t))) } else { Ok(None) })? else { continue };
            #[cfg(debug_assertions)]
            if now.is_some() {
                r.things.insert(t);
            } else {
                r.things.remove(&t);
            }
            if now.is_none() {
                r.thing.unwant(&t);
            }
            r.moved(&t, was.flatten().flatten(), now.flatten());
        }
        // a thing entering or leaving that no key moved for shows as the closure moving alone
        #[cfg(debug_assertions)]
        {
            let all = osis_base::costs::paused(|| self.sync_things())?;
            if moved || !r.checked.as_ref().is_some_and(|c| std::sync::Arc::ptr_eq(c, &all)) {
                debug_assert_eq!(r.things, *all, "the followed sync set differs from the closure derived anew");
                r.checked = Some(all);
            }
        }
        Ok(())
    }

    /// How unit `s` is held in the sync set (`sync_set`'s entry), read per unit.
    pub fn sync_held(&mut self, s: &Unit) -> Result<Option<Holding>> {
        self.follow_rows()?;
        Ok(self.core.sync_rows.held.get(s).copied())
    }

    /// The units that entered the sync set since `f`'s last read (its first: every one), each
    /// read by `sync_held`, which moves when it leaves or its entry changes. A reload replaces
    /// the rows both read: a follower starts again (`f` at `None`).
    pub fn sync_held_added(&mut self, f: &mut Option<Feed<Unit>>) -> Result<Vec<Unit>> {
        self.follow_rows()?;
        let ids = &self.core.sync_rows.ids;
        Ok(match f {
            Some(f) => f.added(),
            None => {
                *f = Some(ids.feed());
                ids.iter().copied().collect()
            }
        })
    }
}
