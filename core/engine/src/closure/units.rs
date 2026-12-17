//! The sync set (spec/sync-set.md §2): each thing held under its own unit, the kept units a reader
//! holds for its stores, and the log of each actor a held thing reaches (spec/sync-judgement.md §2
//! Logs).
//!
//! Logs: a thing reaches what its roster names as an actor and its mint admin, and what those reach; a
//! box is sealed to none but these. The grants held say so both ways (`Held::named_on`), so whether a
//! log is followed is walked up from the actor to the first thing held. The role commits of an actor not
//! held are held as any other's, kept while a held thing needs them (`retention::needed`) and read by
//! `State::role_reading`; what its log left out reads as absent.

use super::evidence::By;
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
        if self.follows_log(t) {
            out.push((Unit::log(*t), Holding::Log));
        }
        out
    }

    /// Whether `m`, an actor not held, is wanted for what it gives, or may (`may_give`): this node reads a thing by it
    /// and by no actor it holds, so the keys it opens that thing with are in `m`'s role commits (spec/sync-set.md §2 Wanted).
    ///
    /// Invariant: an actor held already gives the thing wants none, so a grant another makes on it brings the node to
    /// name no other actor it reads.
    pub(crate) fn on_way(&self, m: &Tid) -> bool {
        self.gives_on_way(m) || !m.is_public() && !self.ix.closure.reaches(m) && self.may_give(m, &mut BTreeSet::from([*m]))
    }

    /// Whether a thing this node wants, and has no role on that it knows of, names actor `m`, not held: what `m` gives
    /// it is shown to it by `m`'s own roster alone, as no log shows a grant nobody used (spec/sync-judgement.md §2
    /// Logs). It asks for `m`, and whoever knows of its role there answers.
    ///
    /// Invariant: it asks for every such actor alike, so asking tells nobody which of them it has a role on.
    fn may_give(&self, m: &Tid, seen: &mut BTreeSet<Tid>) -> bool {
        let by: Vec<Tid> = self.ix.held.named_on(m).copied().filter(|x| self.grant_now(x, &Actor::Thing(*m)).is_some() || self.mint_admin(x) == Some(*m)).collect();
        by.into_iter().any(|x| seen.insert(x) && self.role_there(&x).is_none() && !self.had_by(&x) && (self.ix.closure.wants(&x) || self.followed.contains(&x) && !self.ix.closure.holds(&x) || !self.ix.closure.reaches(&x) && self.may_give(&x, seen)))
    }

    /// This node's own thing's role on actor `a`, whether or not it counts here (`grants_count`).
    pub(super) fn role_there(&self, a: &Tid) -> Option<osis_base::Role> {
        crate::keys::read::sure(osis_base::memo::Cutoff::get_in(&mut &*self, |s| &s.keys.roles, a, |s, a| Ok(s.read_role_there(a))))
    }

    pub(crate) fn read_role_there(&self, a: &Tid) -> Option<osis_base::Role> {
        self.role_now(self.tid(), a)
    }

    fn has_read(&self, a: &Tid) -> bool {
        self.role_there(a) >= Some(osis_base::Role::Read)
    }

    /// Whether this node knows by what it has or had a role on `x`: a write on a grant of its own, there or on an actor
    /// on the way to it. One that was removed asks nobody else.
    pub(super) fn had_by(&self, x: &Tid) -> bool {
        self.ix.held.actors_of(x).any(|a| self.its_own(a))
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
        self.ix.held.actors_of(t).filter_map(Actor::thing).chain(self.mint_admin(t)).filter(|m| !m.is_public() && m != t).collect()
    }

    /// The actors `t` reaches, each with by whom (spec/sync-judgement.md §2 Logs, Reach): read from what `t`'s
    /// units and the logs carry, never from what this node holds of an actor besides.
    ///
    /// Invariant: so a node that holds an actor names nobody on its roster to a holder of `t`, and one that only
    /// follows `t` reads it as its log shows it.
    fn seen_by(&self, t: &Tid) -> BTreeMap<Tid, SeenBy> {
        // a wanted thing's roster is held too, and judged by the logs it reaches
        let held = self.ix.closure.holds(t) || self.ix.closure.wants(t) || self.on_way(t);
        let mut out: BTreeMap<Tid, SeenBy> = BTreeMap::new();
        let mut put = |m: Tid, s: SeenBy| {
            if !m.is_public() && m != *t {
                let x = out.entry(m).or_default();
                (x.reader, x.store, x.log) = (x.reader || s.reader, x.store || s.store, x.log || s.log);
            }
        };
        // its record chain, and what divides its keys, are in its log
        let chain = std::iter::successors(self.mint_admin(t), |m| self.mint_admin(m));
        chain.chain(self.divides(t).iter().filter_map(Actor::thing)).for_each(|m| put(m, SeenBy::ALL));
        for ((a, x), by) in self.acts_on(t) {
            // a role commit's evidence is in its log too; a body's goes to readers alone
            let s = match by {
                By::Role => SeenBy::ALL,
                By::Body => SeenBy { reader: true, ..SeenBy::default() },
                By::Stamp => SeenBy { reader: true, store: true, log: false },
                By::Idle | By::Waits => SeenBy { reader: true, store: true, log: false },
            };
            a.thing().into_iter().chain([x]).for_each(|m| put(m, if held { s } else { SeenBy::ALL.and(s.log) }));
        }
        // whom the boxes of its key records name by a secret held: one that follows `t` holds such a secret where `t`'s
        // log shows that grant, as it does a grant dividing `t`'s keys (spec/sync-judgement.md §2 Logs), or where the
        // grant is its own, which reaches nothing of `t`'s log
        let boxed = if held { SeenBy { reader: true, store: true, log: false } } else { SeenBy::ALL };
        let shown = |m: &Tid| held || !self.its_own(&Actor::Thing(*m));
        self.own_boxes(t).into_iter().filter(|(m, _)| shown(m)).for_each(|(m, _)| put(m, boxed));
        if held {
            // its roster, every `until` disregarded, on any side of a fork held
            let unit = SeenBy { reader: true, store: true, log: false };
            self.standing(t).into_iter().filter_map(|(a, _)| a.thing()).for_each(|m| put(m, unit));
            // a walk per side reads every timeline: only where a fork reaches `t`
            let forks = self.forks_reaching(t);
            if !forks.is_empty() {
                for w in self.side_walks(&forks).iter() {
                    w.tl.edges_at(None).actors(t).filter_map(|(a, _)| a.thing()).for_each(|m| put(m, unit));
                }
            }
            // the grants on a ring through it, sealed for its readers (spec/sync-judgement.md §2 Evidence, Rings)
            let rings = self.read_through(t).iter().filter(|b| self.read_through(b).contains(t)).copied().collect::<Vec<_>>();
            rings.into_iter().for_each(|b| put(b, SeenBy { reader: true, ..SeenBy::default() }));
            // a role commit of another thing opened under its units that pends here, for a log not followed yet or a
            // record not held: what it is on, and whom its grants are said to name. So the log that brings what it
            // waits for is followed, where reading held grants alone would wait for the commit itself
            let opened = SeenBy { reader: true, store: !self.ix.closure.reads_now(t), log: false };
            self.opened_on(t).into_iter().filter(|_| self.opens_reach(t)).for_each(|on| put(on, opened));
        }
        out
    }

    /// What the things of `from` reach.
    pub(crate) fn reached_from(&self, from: impl IntoIterator<Item = Tid>) -> BTreeSet<Tid> {
        let (mut out, mut go) = (BTreeSet::new(), from.into_iter().collect::<Vec<_>>());
        while let Some(x) = go.pop() {
            go.extend(self.reaches(&x).into_iter().filter(|m| out.insert(*m)));
        }
        out
    }

    /// Whether a thing this node holds or wants reaches `m`, so its log is in the sync set: a wanted thing's
    /// roster is judged by the logs it reaches before it gives this node a role.
    pub(crate) fn follows_log(&self, m: &Tid) -> bool {
        self.reached_by(m, &mut |x| self.brings_logs(x))
    }

    pub(crate) fn brings_logs(&self, t: &Tid) -> bool {
        self.ix.closure.reaches(t) || self.followed.contains(t)
    }

    /// Whether what is opened under `t`'s units counts for its reach: it is held or wanted.
    fn opens_reach(&self, t: &Tid) -> bool {
        self.ix.closure.holds(t) || self.ix.closure.wants(t)
    }

    /// The things the role commits of other things opened under `t`'s units and pending here are on.
    fn opened_on(&self, t: &Tid) -> BTreeSet<Tid> {
        self.ix.acts.opened.get(t).into_iter().flatten().filter(|x| self.ix.pending.contains_key(&x.0)).map(|x| x.1).collect()
    }

    /// The things under whose units a role commit on `m` was opened and pends here.
    fn opened_at(&self, m: &Tid) -> BTreeSet<Tid> {
        self.ix.acts.opened_at.get(m).into_iter().flatten().filter(|x| self.ix.pending.contains_key(&x.0)).map(|x| x.1).collect()
    }

    /// Whether `at` is true of a thing that reaches `m`, nearest first.
    fn reached_by(&self, m: &Tid, at: &mut dyn FnMut(&Tid) -> bool) -> bool {
        let mut seen = BTreeSet::from([*m]);
        let mut go = vec![*m];
        while let Some(y) = go.pop() {
            // a held thing reaches what is opened under its units (`seen_by`)
            let opened: Vec<Tid> = self.opened_at(&y).into_iter().filter(|x| self.opens_reach(x)).collect();
            for x in self.ix.held.named_on(y).chain(&opened) {
                if seen.insert(*x) {
                    if at(x) {
                        return true;
                    }
                    go.push(*x);
                }
            }
        }
        false
    }

    /// What the log of `m` shows of held commit `c`, by part (spec/sync-judgement.md §2 Logs): none where it
    /// is no role commit of `m` that gives. Its header always goes; its `roles.0` part, `evidence::shown_on`, where a
    /// role commit of `m` rests on a grant it writes. And whether that part is wanted here and not held.
    pub(crate) fn log_parts(&self, m: &Tid, c: &CommitId) -> Option<(BTreeSet<usize>, bool)> {
        let x = self.ix.commits.get(c).filter(|x| x.view.kind.is_role() && x.view.aspects.iter().all(|a| a.tid == *m))?;
        if !self.gives(c) {
            return None;
        }
        let grants = self.shown_on(m, &[By::Role], c).or_else(|| self.divides_shown(c)).or_else(|| self.shown_on(m, &[By::Waits, By::Idle], c).filter(|g| !g.1));
        let of = |ai: usize, ak: &str| match ak {
            "secrets.0" => false,
            osis_commit::retention::ROLES => grants.is_some_and(|g| g.0 == ai),
            _ => true,
        };
        let ends = self.path_ends(c, m);
        Some((x.view.aspects.iter().enumerate().filter(|(ai, a)| x.holds(*ai) && !ends && of(*ai, a.ak.as_str())).map(|x| x.0).collect(), grants.is_some_and(|g| !g.1)))
    }
}

/// By whom a thing is taken to reach an actor (spec/sync-judgement.md §2 Logs, Reach): who holds the thing as a
/// reader, as a store, and who follows its log alone.
///
/// Invariant: a log is served by the class of what is shared, so nobody learns above an actor who is in it and did
/// nothing there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SeenBy {
    pub reader: bool,
    pub store: bool,
    pub log: bool,
}

impl SeenBy {
    pub const ALL: SeenBy = SeenBy { reader: true, store: true, log: true };

    fn and(self, on: bool) -> SeenBy {
        SeenBy { reader: self.reader && on, store: self.store && on, log: self.log && on }
    }
}

/// The sync set as rows, followed per thing: a change re-judges the things it moved.
#[derive(Clone)]
pub(crate) struct SyncRows {
    things: Effects<Tid, Judged>,
    units: BTreeMap<Tid, Vec<(Unit, Holding)>>,
    pub(crate) held: Stamped<Unit, Holding>,
    ids: StampedSet<Unit>,
    /// Per actor, the things judged here by which it is seen.
    on: Stamped<Tid, BTreeMap<Tid, SeenBy>>,
    /// The actors wanted for what they give (`State::on_way`).
    pub(crate) ways: StampedSet<Tid>,
    /// The things newly reached by strongs, held, redeemed, and kept for stores.
    feeds: Option<[Feed<Tid>; 4]>,
}

/// A thing's units, and, while the logs it reaches are followed, the actors seen by it; none while they are not. And
/// whether it is wanted for what it gives.
type Judged = (Vec<(Unit, Holding)>, Option<BTreeMap<Tid, SeenBy>>, bool);

impl Default for SyncRows {
    fn default() -> SyncRows {
        SyncRows { things: Effects::new("sync: set rows"), units: BTreeMap::new(), held: Stamped::new("sync: held"), ids: StampedSet::default(), on: Stamped::new("sync: logs on"), ways: StampedSet::default(), feeds: None }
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
                    let follows = !units.is_empty() || st.brings_logs(&t);
                    (units, follows.then(|| st.seen_by(&t)), st.on_way(&t))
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
                for m in was.keys().filter(|m| !on.contains_key(*m)) {
                    self.on.update(*m, |x| x.map(|mut x| { x.remove(&t); x }).filter(|x| !x.is_empty()));
                }
                for (m, seen) in on {
                    if was.get(&m) != Some(&seen) {
                        self.on.update(m, |x| { let mut x = x.unwrap_or_default(); x.insert(t, seen); Some(x) });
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
/// each the scope reaches that its thing does not (false), whose log it carries sealed
/// (spec/sync-judgement.md §2 Inside a kept unit).
pub(crate) type Covers = Arc<BTreeMap<Tid, bool>>;

/// `Covers` of every kept unit read here, and the other way, followed per unit: one whose scope or logs
/// move costs its own covers.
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

    /// The actors whose logs this node follows, as the sync set was last followed (`Engine::follow_units`).
    pub(crate) fn logs_followed(&self) -> Vec<Tid> {
        self.core.closure.sync_rows.held.iter().filter(|(u, _)| u.kind == osis_blob::UnitKind::Log).map(|(u, _)| u.tid).collect()
    }

    /// The things held, wanted or followed here by which actor `m` is seen.
    pub fn log_on(&mut self, m: &Tid) -> Result<BTreeMap<Tid, SeenBy>> {
        self.follow_units();
        Ok(self.core.closure.sync_rows.on.get(m).cloned().unwrap_or_default())
    }

    /// What the log of actor `m` shows of held role commit `c`, by part index (`State::log_parts`).
    pub fn log_parts(&self, m: &Tid, c: &CommitId) -> Option<BTreeSet<usize>> {
        self.judged(|st| st.log_parts(m, c).map(|x| x.0))
    }

    /// The log units of the actors `t` reaches (spec/sync-judgement.md §2 Logs).
    pub fn logs_of(&self, t: &Tid) -> Vec<Unit> {
        self.judged(|st| st.reached_from([*t]).into_iter().map(Unit::log).collect())
    }

    /// Whether this node follows actor `m`'s log (spec/sync-judgement.md §2 Logs).
    pub fn follows_log(&self, m: &Tid) -> bool {
        self.judged(|st| st.follows_log(m))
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
