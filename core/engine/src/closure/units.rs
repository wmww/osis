//! The sync set (spec/sync-set.md §2): each thing held under its own unit, the kept units a reader
//! holds for its stores, and the permissions unit of each actor a held or wanted thing reaches
//! (spec/sync-judgement.md §2 Permissions units).
//!
//! Reach: a thing reaches its mint admin, the actor of each grant a write on it that could have applied puts, and
//! what those reach. It is read from the role commits held, the same of a thing held and of one held by its
//! permissions unit alone.

use crate::engine::{Engine, State};
use crate::error::Result;
use crate::sync::{Holding, Unit};
use osis_base::memo::{Effects, Feed, Stamped, StampedSet, Unrecorded};
use osis_base::{Actor, CommitId, Tid};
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
                out.push((Unit::thing(*t), Holding::Read));
                if self.kept_at_readers.contains(t) {
                    out.push((Unit::kept(*t), Holding::Read));
                }
            }
            Some(super::Class::Kept) => out.push((Unit::kept(*t), Holding::Kept)),
            None => {}
        }
        if self.syncs_permissions(t) {
            out.push((Unit::permissions(*t), Holding::Open));
        }
        out
    }

    /// Whether `m` is or was an actor: a role commit of its own holds a valid part writing its `actor.0` true. Any
    /// other thing has no permissions unit, whatever roster names it.
    pub(crate) fn was_actor(&self, m: &Tid) -> bool {
        self.ix.said.by().get(m).into_iter().flatten().any(|c| self.ix.said.get(c).is_some_and(|p| p.actor == Some(true)) && self.part_counts(c, m, "actor.0"))
    }

    /// Whether `m` counts as an actor for reach: not where this node holds it and it never was one. Of one it does not
    /// hold the unit itself tells, so it is asked for.
    fn may_have_unit(&self, m: &Tid) -> bool {
        !m.is_public() && (!self.ix.closure.reaches(m) || self.was_actor(m))
    }

    /// Whether `m`, an actor not held, is wanted for its boxes: this node reads a thing by it and by no actor it holds,
    /// and the permissions unit has no sealed key (spec/sync-set.md §2 Wanted).
    ///
    /// Invariant: an actor held already gives the thing wants none, so a grant another makes on it brings the node to
    /// name no other actor it reads.
    pub(crate) fn on_way(&self, m: &Tid) -> bool {
        self.gives_on_way(m)
    }

    /// This node's own thing's role on actor `a`, whether or not it counts here.
    fn role_there(&self, a: &Tid) -> Option<osis_base::Role> {
        crate::keys::read::sure(osis_base::memo::Cutoff::get_in(&mut &*self, |s| &s.keys.roles, a, |s, a| Ok(s.read_role_there(a))))
    }

    pub(crate) fn read_role_there(&self, a: &Tid) -> Option<osis_base::Role> {
        self.role_now(self.tid(), a)
    }

    fn has_read(&self, a: &Tid) -> bool {
        self.role_there(a) >= Some(osis_base::Role::Read)
    }

    fn gives_on_way(&self, m: &Tid) -> bool {
        let (mut seen, mut go) = (BTreeSet::from([*m]), vec![*m]);
        while let Some(y) = go.pop() {
            if m.is_public() || self.ix.closure.reaches(&y) || !self.has_read(&y) {
                continue;
            }
            for x in self.ix.held.named_on(y).filter(|x| self.way(x) == Some(y)) {
                if self.ix.closure.reads_now(x) {
                    return true;
                }
                go.extend(Some(*x).filter(|x| seen.insert(*x)));
            }
        }
        false
    }

    /// The actor this node reads `t` by where it holds none it reads it by: one of them, the first by tid.
    fn way(&self, t: &Tid) -> Option<Tid> {
        let by: Vec<Tid> = self.standing(t).into_iter().filter(|x| x.1 >= osis_base::Role::Read).filter_map(|(a, _)| a.thing()).collect();
        if by.iter().any(|a| a.is_public() || *a == self.tid() || self.ix.closure.reads_now(a)) {
            return None;
        }
        by.into_iter().filter(|a| self.has_read(a)).min()
    }

    /// The things `t` reaches in one step.
    fn reaches(&self, t: &Tid) -> BTreeSet<Tid> {
        let granted = self.timelines().on(t).map(|on| on.ever_granted()).unwrap_or_default();
        granted.iter().filter_map(Actor::thing).chain(self.mint_admin(t)).filter(|m| m != t && self.may_have_unit(m)).collect()
    }

    /// What the things of `from` reach.
    pub(crate) fn reached_from(&self, from: impl IntoIterator<Item = Tid>) -> BTreeSet<Tid> {
        let (mut out, mut go) = (BTreeSet::new(), from.into_iter().collect::<Vec<_>>());
        while let Some(x) = go.pop() {
            go.extend(self.reaches(&x).into_iter().filter(|m| out.insert(*m)));
        }
        out
    }

    /// Whether a thing this node holds or wants reaches `m`, so its permissions unit is in the sync set: a wanted
    /// thing's roster is judged by those it reaches before it gives this node a role.
    pub(crate) fn syncs_permissions(&self, m: &Tid) -> bool {
        self.may_have_unit(m) && (self.brings_units(m) || self.reached_by(m, &mut |x| self.brings_units(x)))
    }

    /// Whether the permissions units `t` reaches are synced for it.
    pub(crate) fn brings_units(&self, t: &Tid) -> bool {
        self.ix.closure.reaches(t) || self.followed.contains(t)
    }

    /// Whether `at` is true of a thing that reaches `m`, nearest first.
    fn reached_by(&self, m: &Tid, at: &mut dyn FnMut(&Tid) -> bool) -> bool {
        let mut seen = BTreeSet::from([*m]);
        let mut go = vec![*m];
        while let Some(y) = go.pop() {
            for x in self.ix.held.named_on(y).copied().filter(|x| self.reaches(x).contains(&y)).collect::<Vec<_>>() {
                if seen.insert(x) {
                    if at(&x) {
                        return true;
                    }
                    go.push(x);
                }
            }
        }
        false
    }

    /// What the permissions unit of `m` has of held commit `c`, by part: all held but its sealed keys. None where `c` is no
    /// role commit of `m`, or `m` never was an actor.
    pub(crate) fn permissions_parts(&self, m: &Tid, c: &CommitId) -> Option<BTreeSet<usize>> {
        let x = self.ix.commits.get(c).filter(|x| x.view.kind.is_role() && x.view.aspects.iter().all(|a| a.tid == *m))?;
        let shown = || x.view.aspects.iter().enumerate().filter(|(ai, a)| x.holds(*ai) && a.ak.as_str() != "secrets.0").map(|x| x.0).collect();
        self.was_actor(m).then(shown)
    }
}

/// The sync set as rows, followed per thing: a change re-judges the things it moved.
#[derive(Clone)]
pub(crate) struct SyncRows {
    things: Effects<Tid, Judged>,
    units: BTreeMap<Tid, Vec<(Unit, Holding)>>,
    pub(crate) held: Stamped<Unit, Holding>,
    ids: StampedSet<Unit>,
    /// Per actor, the things judged here that reach it in one step.
    on: Stamped<Tid, BTreeSet<Tid>>,
    /// The actors wanted for what they give (`State::on_way`).
    pub(crate) ways: StampedSet<Tid>,
    /// The things newly reached by strongs, held, redeemed, and kept for stores.
    feeds: Option<[Feed<Tid>; 4]>,
}

/// A thing's units; while the units it reaches are synced, those it reaches in one step; and whether it is wanted for
/// its boxes.
type Judged = (Vec<(Unit, Holding)>, Option<BTreeSet<Tid>>, bool);

impl Default for SyncRows {
    fn default() -> SyncRows {
        SyncRows { things: Effects::new("sync: set rows"), units: BTreeMap::new(), held: Stamped::new("sync: held"), ids: StampedSet::default(), on: Stamped::new("sync: reached by"), ways: StampedSet::default(), feeds: None }
    }
}

impl SyncRows {
    fn follow(&mut self, st: &State) {
        let _u = Unrecorded::start();
        match &mut self.feeds {
            Some(fs) => fs.iter_mut().flat_map(|f| f.added()).for_each(|t| self.things.want(t)),
            None => {
                self.feeds = Some([st.ix.closure.reached_feed(), st.ix.closure.things_feed(), st.followed.feed(), st.kept_at_readers.feed()]);
                let wanted = st.ix.closure.wanted();
                st.ix.closure.things().chain(st.ix.closure.left().keys()).chain(st.followed.things()).chain(&wanted).copied().for_each(|t| self.things.want(t));
            }
        }
        loop {
            let due = self.things.due();
            if due.is_empty() {
                return;
            }
            for t in due {
                let judge = || {
                    let units = st.holdings(&t);
                    let brings = !units.is_empty() || st.brings_units(&t);
                    (units, brings.then(|| st.reaches(&t)), st.on_way(&t))
                };
                let Some((was, (units, on, way))) = self.things.settle(&t, judge) else { continue };
                match way {
                    true => drop(self.ways.insert(t)),
                    false => drop(self.ways.remove(&t)),
                }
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
                    self.things.want(m);
                }
                self.set(t, units);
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

/// What a kept unit read here covers: each thing of its scope (true), whose commits it carries whole, and
/// each the scope reaches that its thing does not (false), whose permissions unit it carries sealed
/// (spec/sync-judgement.md §2 Inside a kept unit).
pub(crate) type Covers = Arc<BTreeMap<Tid, bool>>;

/// `Covers` of every kept unit read here, and the other way, followed per unit: one whose scope or reach
/// moves costs its own covers.
#[derive(Clone)]
pub(crate) struct Over {
    units: Effects<Tid, Covers>,
    over: Stamped<Tid, BTreeMap<Unit, bool>>,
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
            let (u, was) = (Unit::kept(t), was.unwrap_or_default());
            for x in was.keys().filter(|x| !now.contains_key(*x)) {
                o.over.update(*x, |m| m.map(|mut m| { m.remove(&u); m }).filter(|m| !m.is_empty()));
            }
            for (x, whole) in now.iter().filter(|(x, w)| was.get(*x) != Some(*w)) {
                o.over.update(*x, |m| { let mut m = m.unwrap_or_default(); m.insert(u, *whole); Some(m) });
            }
            if now.is_empty() {
                o.units.unwant(&t);
            }
        }
        Ok(())
    }

    /// `Covers` of `t`'s kept unit, nothing while it is not held as a reader's.
    fn covers_now(&mut self, t: &Tid) -> Result<Covers> {
        if !self.core.st.holdings(t).contains(&(Unit::kept(*t), Holding::Read)) {
            return Ok(Arc::default());
        }
        self.covers(&Unit::kept(*t))
    }

    /// What kept unit `u` covers, as a reader of its thing has it.
    pub(crate) fn covers(&mut self, u: &Unit) -> Result<Covers> {
        let scope = self.scope(u)?;
        let st = &self.core.st;
        let own = st.reached_from([u.tid]);
        let mut out: BTreeMap<Tid, bool> = scope.iter().map(|x| (*x, true)).collect();
        for x in st.reached_from(scope.iter().copied()).difference(&own) {
            out.entry(*x).or_insert(false);
        }
        Ok(Arc::new(out))
    }

    /// The kept units read here that cover `t`, each with whether it has `t` in its scope.
    pub(crate) fn kept_over(&self, t: &Tid) -> BTreeMap<Unit, bool> {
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
    /// names, whose roster it does not hold or that gives it no role; or an actor it reads a held thing by.
    pub fn wants(&self, t: &Tid) -> bool {
        self.core.closure.sync_rows.ways.contains(t) || self.core.ix.closure.wants(t) || self.core.followed.is_locator_target(t) && !self.core.ix.closure.holds(t)
    }

    /// Every thing `wants` is true of.
    pub fn wanted(&self) -> Vec<Tid> {
        let mut out: BTreeSet<Tid> = self.core.ix.closure.wanted().into_iter().collect();
        out.extend(self.core.followed.locator_targets().filter(|t| !self.core.ix.closure.holds(t)));
        out.extend(self.core.closure.sync_rows.ways.iter());
        out.into_iter().collect()
    }

    /// Cursors over the things that may have come to be wanted.
    pub fn wanted_feed(&self) -> [Feed<Tid>; 3] {
        [self.core.ix.closure.reached_feed(), self.core.followed.feed(), self.core.closure.sync_rows.ways.feed()]
    }

    /// The actors whose permissions units this node syncs, as the sync set was last followed (`Engine::follow_units`).
    pub(crate) fn permissions_synced(&self) -> Vec<Tid> {
        self.core.closure.sync_rows.held.iter().filter(|(u, _)| u.kind == osis_blob::UnitKind::Permissions).map(|(u, _)| u.tid).collect()
    }

    /// The things held, wanted or synced here that reach actor `m` in one step.
    pub fn reached_through(&mut self, m: &Tid) -> Result<BTreeSet<Tid>> {
        self.follow_units();
        Ok(self.core.closure.sync_rows.on.get(m).cloned().unwrap_or_default())
    }

    /// The permissions units of the actors `t` reaches.
    pub fn permissions_of(&self, t: &Tid) -> Vec<Unit> {
        self.judged(|st| st.reached_from([*t]).into_iter().map(Unit::permissions).collect())
    }

    /// Whether this node syncs the permissions unit of `m`.
    pub fn syncs_permissions(&self, m: &Tid) -> bool {
        self.judged(|st| st.syncs_permissions(m))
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
