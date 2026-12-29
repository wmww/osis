//! The sync set (spec/sync-set.md §2): each thing held under its own unit, the kept units a reader holds for its stores, and
//! the key unit of each actor a held or wanted thing names (spec/actors.md §1).
//!
//! Names: a thing names its mint admin, the actor of each grant a write on it that could have applied puts, one of a commit
//! that pends among them, and, to its readers, its own actors. One step: an actor's unit names nobody.

use crate::engine::{Engine, State};
use crate::error::Result;
use crate::sync::{Holding, Unit};
use osis_base::memo::{Cutoff, Effects, Feed, Stamped, StampedSet, Unrecorded};
use osis_base::{ActorId, Tid};
use osis_commit::RecordId;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

impl State {
    /// The units `t` is synced under, each with how it is held: one that left the node closure as it was
    /// held until it is released (spec/sync-set.md §3).
    pub(crate) fn holdings(&self, t: &Tid) -> Vec<(Unit, Holding)> {
        let cl = &self.ix.closure;
        let mut out = Vec::new();
        match cl.class(t).or_else(|| cl.left_at(t)) {
            Some(super::Class::Read) => {
                out.push((Unit::Thing(*t), Holding::Read));
                if self.kept_at_readers.contains(t) {
                    out.push((Unit::Kept(*t), Holding::Read));
                }
            }
            Some(super::Class::Kept) => out.push((Unit::Kept(*t), Holding::Kept)),
            None => {}
        }
        out
    }

    /// The actors `t` names.
    pub(crate) fn names(&self, t: &Tid) -> BTreeSet<ActorId> {
        crate::keys::read::sure(Cutoff::get_in(&mut &*self, |s| &s.keys.names, t, |s, t| Ok(s.read_names(t))))
    }

    pub(crate) fn read_names(&self, t: &Tid) -> BTreeSet<ActorId> {
        let mut out = self.names_openly(t);
        out.extend(self.actors_claimed(t).filter(|f| !f.is_public()));
        out
    }

    /// Those named to whoever holds `t`'s role entries, one that does not read it too.
    fn names_openly(&self, t: &Tid) -> BTreeSet<ActorId> {
        let granted = self.perm().on(t).ever_granted(t);
        let pending = self.ix.pend_on.get(t).into_iter().flatten().filter_map(|c| self.ix.pend_found.get(c));
        let pending = pending.flat_map(|f| f.needs.iter()).filter_map(|r| if let RecordId::Actor(f) = r { Some(*f) } else { None });
        granted.into_iter().chain(self.mint_admin(t)).chain(pending).filter(|m| !m.is_public()).collect()
    }

    /// Whether the sync set has the key unit of `m`: this node acts as it, holds or wants a thing that names it, or means to
    /// grant to it.
    pub(crate) fn syncs_keys(&self, m: &ActorId) -> bool {
        *m == self.me() || self.link_actors.contains_key(m) || self.named_by(m).next().is_some()
    }

    /// The things that name `m` and whose names are synced (`names` read from its other end).
    pub(crate) fn named_by(&self, m: &ActorId) -> impl Iterator<Item = Tid> {
        let on = self.ix.held.named_on(*m).copied();
        let pending = self.ix.pend_by.get(&RecordId::Actor(*m)).into_iter().flatten().filter_map(|c| self.ix.pend_found.get(c)).flat_map(|f| f.on.iter().copied());
        let all: BTreeSet<Tid> = on.chain(pending).chain(self.claimed_by(m)).filter(|t| self.brings_units(t)).collect();
        all.into_iter().filter(|t| self.names(t).contains(m))
    }

    /// Whether the key units of the actors `t` names are synced for it.
    pub(crate) fn brings_units(&self, t: &Tid) -> bool {
        self.ix.closure.reaches(t) || self.followed.contains(t)
    }

}

/// The sync set as rows, followed per thing: a change re-judges the things it moved.
#[derive(Clone)]
pub(crate) struct SyncRows {
    things: Effects<Tid, Judged>,
    units: BTreeMap<Tid, Vec<(Unit, Holding)>>,
    pub(crate) held: Stamped<Unit, Holding>,
    ids: StampedSet<Unit>,
    /// Per actor, the things judged here that name it.
    on: Stamped<ActorId, BTreeSet<Tid>>,
    /// Per actor named, whether its key unit is held.
    actors: Effects<ActorId, bool>,
    /// The things newly reached by strongs, held, redeemed and kept for stores; and links' actors.
    feeds: Option<([Feed<Tid>; 4], Feed<ActorId>)>,
}

/// A thing's units; while the key units of the actors it names are synced, those it names.
type Judged = (Vec<(Unit, Holding)>, Option<BTreeSet<ActorId>>);

impl Default for SyncRows {
    fn default() -> SyncRows {
        SyncRows { things: Effects::new("sync: set rows"), units: BTreeMap::new(), held: Stamped::new("sync: held"), ids: StampedSet::default(), on: Stamped::new("sync: named by"), actors: Effects::new("sync: key units"), feeds: None }
    }
}

impl SyncRows {
    fn follow(&mut self, st: &State) {
        let _u = Unrecorded::start();
        match &mut self.feeds {
            Some((fs, links)) => {
                fs.iter_mut().flat_map(|f| f.added()).for_each(|t| self.things.want(t));
                links.added().into_iter().for_each(|f| self.actors.want(f));
            }
            None => {
                self.feeds = Some(([st.ix.closure.reached_feed(), st.ix.closure.things_feed(), st.followed.feed(), st.kept_at_readers.feed()], st.link_actors.feed()));
                st.link_actors.keys().copied().chain([st.me()]).for_each(|f| self.actors.want(f));
                let wanted = st.ix.closure.wanted();
                st.ix.closure.things().chain(st.ix.closure.left().keys()).chain(st.followed.things()).chain(&wanted).copied().for_each(|t| self.things.want(t));
            }
        }
        loop {
            let due = self.things.due();
            if due.is_empty() {
                break;
            }
            for t in due {
                let judge = || {
                    let units = st.holdings(&t);
                    let brings = !units.is_empty() || st.brings_units(&t);
                    (units, brings.then(|| st.names(&t)))
                };
                let Some((was, (units, on))) = self.things.settle(&t, judge) else { continue };
                if on.is_none() {
                    self.things.unwant(&t);
                }
                let (was, on) = (was.and_then(|w| w.1).unwrap_or_default(), on.unwrap_or_default());
                for m in was.difference(&on) {
                    self.on.update(*m, |x| x.map(|mut x| { x.remove(&t); x }).filter(|x| !x.is_empty()));
                }
                for m in on {
                    if !was.contains(&m) {
                        self.on.update(m, |x| { let mut x = x.unwrap_or_default(); x.insert(t); Some(x) });
                    }
                    self.actors.want(m);
                }
                self.set(t, units);
            }
        }
        for f in self.actors.due() {
            let Some((was, now)) = self.actors.settle(&f, || st.syncs_keys(&f)) else { continue };
            let u = Unit::Keys(f);
            match now {
                true => {
                    self.held.insert(u, Holding::Open);
                    self.ids.insert(u);
                }
                false => {
                    if was == Some(true) {
                        self.held.remove(&u);
                        self.ids.remove(&u);
                    }
                    self.actors.unwant(&f);
                }
            }
        }
    }

    fn set(&mut self, t: Tid, units: Vec<(Unit, Holding)>) {
        for (u, _) in self.units.remove(&t).unwrap_or_default() {
            if !units.iter().any(|x| x.0 == u) {
                self.held.remove(&u);
                self.ids.remove(&u);
            }
        }
        for (u, h) in &units {
            self.held.insert(*u, *h);
            self.ids.insert(*u);
        }
        if !units.is_empty() {
            self.units.insert(t, units);
        }
    }
}

/// What a kept unit read here covers: the things of its scope, whose commits it carries whole, and the actors they name, those
/// its own thing names openly aside, whose key units it carries sealed (spec/sync-judgement.md §2 Inside a kept unit).
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Cover {
    pub things: BTreeSet<Tid>,
    pub actors: BTreeSet<ActorId>,
}
pub(crate) type Covers = Arc<Cover>;

/// `Covers` of every kept unit read here, and the other way, followed per unit: one whose scope or names
/// move costs its own covers.
#[derive(Clone)]
pub(crate) struct Over {
    units: Effects<Tid, Covers>,
    over: Stamped<Tid, BTreeSet<Unit>>,
    feed: Option<Feed<Tid>>,
}

impl Default for Over {
    fn default() -> Over {
        Over { units: Effects::new("sync: kept covers"), over: Stamped::new("sync: kept over"), feed: None }
    }
}

impl Engine {
    /// Brings the sync set up to date with what moved.
    pub fn follow_units(&mut self) {
        let mut r = std::mem::take(&mut self.core.closure.sync_rows);
        r.follow(&self.core.st);
        self.core.closure.sync_rows = r;
    }

    /// Brings `Over` up to date.
    pub(crate) fn follow_kept(&mut self) -> Result<()> {
        let mut o = std::mem::take(&mut self.core.closure.over);
        let r = self.follow_kept_in(&mut o);
        self.core.closure.over = o;
        r
    }

    fn follow_kept_in(&mut self, o: &mut Over) -> Result<()> {
        let _u = Unrecorded::start();
        match &mut o.feed {
            Some(f) => f.added().into_iter().for_each(|t| o.units.want(t)),
            None => {
                o.feed = Some(self.core.kept_at_readers.feed());
                self.core.kept_at_readers.iter().for_each(|t| o.units.want(*t));
            }
        }
        for t in o.units.due() {
            let Some((was, now)) = o.units.try_settle(&t, || self.covers_now(&t))? else { continue };
            let (u, was) = (Unit::Kept(t), was.unwrap_or_default());
            for x in was.things.difference(&now.things) {
                o.over.update(*x, |m| m.map(|mut m| { m.remove(&u); m }).filter(|m| !m.is_empty()));
            }
            for x in now.things.difference(&was.things) {
                o.over.update(*x, |m| { let mut m = m.unwrap_or_default(); m.insert(u); Some(m) });
            }
            if now.things.is_empty() {
                o.units.unwant(&t);
            }
        }
        Ok(())
    }

    /// `Covers` of `t`'s kept unit, nothing while it is not held as a reader's.
    fn covers_now(&mut self, t: &Tid) -> Result<Covers> {
        if !self.core.st.holdings(t).contains(&(Unit::Kept(*t), Holding::Read)) {
            return Ok(Arc::default());
        }
        self.covers(t)
    }

    /// What `t`'s kept unit covers, as a reader of `t` has it.
    pub(crate) fn covers(&mut self, t: &Tid) -> Result<Covers> {
        let scope = self.scope(&Unit::Kept(*t))?;
        let st = &self.core.st;
        let open = st.names_openly(t);
        Ok(Arc::new(Cover { actors: scope.iter().flat_map(|x| st.names(x)).filter(|f| !open.contains(f)).collect(), things: scope.iter().copied().collect() }))
    }

    /// The kept units read here that have `t` in their scope.
    pub(crate) fn kept_over(&self, t: &Tid) -> BTreeSet<Unit> {
        self.core.closure.over.over.get(t).cloned().unwrap_or_default()
    }

    /// How this node holds unit `u`, where the sync set has it (spec/sync-set.md §2 Sync set).
    pub fn sync_held(&mut self, u: &Unit) -> Result<Option<Holding>> {
        self.follow_units();
        Ok(self.core.closure.sync_rows.held.get(u).copied())
    }

    /// The units that came into the sync set since `f`'s last read; its first gives every one.
    pub fn sync_held_added(&mut self, f: &mut Option<Feed<Unit>>) -> Result<Vec<Unit>> {
        self.follow_units();
        let ids = &self.core.closure.sync_rows.ids;
        Ok(match f {
            Some(f) => f.added(),
            None => {
                *f = Some(ids.feed());
                ids.iter().copied().collect()
            }
        })
    }

    /// The things this node wants (spec/sync-opens.md §4 Wanted): each a strong, a link or a locator
    /// names, whose grants it does not hold or that give it no role.
    pub fn wants(&self, t: &Tid) -> bool {
        self.core.ix.closure.wants(t) || self.core.followed.is_locator_target(t) && !self.core.ix.closure.holds(t)
    }

    /// Every thing `wants` is true of.
    pub fn wanted(&self) -> Vec<Tid> {
        let mut out: BTreeSet<Tid> = self.core.ix.closure.wanted().into_iter().collect();
        out.extend(self.core.followed.locator_targets().filter(|t| !self.core.ix.closure.holds(t)));
        out.into_iter().collect()
    }

    /// Cursors over the things that may have come to be wanted.
    pub fn wanted_feed(&self) -> [Feed<Tid>; 2] {
        [self.core.ix.closure.reached_feed(), self.core.followed.feed()]
    }

    /// The things held, wanted or synced here that name actor `m`.
    pub fn naming(&mut self, m: &ActorId) -> Result<BTreeSet<Tid>> {
        self.follow_units();
        Ok(self.core.closure.sync_rows.on.get(m).cloned().unwrap_or_default())
    }

    /// The key units of the actors `t`'s role entries name, then those of its own actors, which are named to who reads `t`
    /// alone: that they are its is no one else's to know. One whose record is not held is among these, as its thing says so and
    /// only the record can show it. Invariant: one held that is not the thing's own is not, or whoever writes `t` could have
    /// this node tell its readers whose keys it holds.
    pub fn keys_of(&self, t: &Tid) -> (Vec<Unit>, Vec<Unit>) {
        let units = |of: BTreeSet<ActorId>| of.into_iter().map(Unit::Keys).collect();
        self.judged(|st| (units(st.names_openly(t)), units(st.actors_claimed(t).filter(|f| st.actor(f).is_none()).chain(st.actors_of(t)).collect())))
    }

    /// Whether this node syncs the key unit of `m`.
    pub fn syncs_keys(&self, m: &ActorId) -> bool {
        self.judged(|st| st.syncs_keys(m))
    }

    /// Sets whether this node, reading `t`, holds its kept unit for a store that names it
    /// (spec/sync-set.md §2 Kept units at readers).
    pub fn set_kept_at_readers(&mut self, t: Tid, on: bool) -> Result<()> {
        match on {
            true => drop(self.core.kept_at_readers.insert(t)),
            false => drop(self.core.kept_at_readers.remove(&t)),
        }
        self.moved_between()
    }
}
