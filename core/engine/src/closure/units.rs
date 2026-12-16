//! The sync set (spec/sync-set.md §2): each thing held under its own unit, the kept units a reader
//! holds for its stores, and the log of each actor a held thing reaches (spec/sync-judgement.md §2
//! Logs).
//!
//! Logs: a thing reaches what its roster names as an actor and its mint admin, and what those reach; a
//! box is sealed to none but these. The grants held say so both ways (`Held::named_on`), so whether a
//! log is followed is walked up from the actor to the first thing held. The role commits of an actor not
//! held are held as any other's, kept while a held thing needs them (`retention::needed`) and read by
//! `State::role_reading`; what its log left out reads as absent.
//!
//! Through whom a log may be named for a thing follows from the same walk and from one stored fact,
//! the things peers named it for (`Named`).

use crate::engine::facts::Fact;
use crate::engine::maps::JSetMap;
use crate::engine::{Engine, State};
use crate::error::Result;
use crate::events::Origin;
use crate::sync::{Holding, Unit};
use osis_base::memo::{Effects, Feed, Stamped, StampedSet, Unrecorded};
use osis_base::{Actor, CommitId, Tid};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Per actor whose log is held, the things peers named that log for.
pub struct Named(());

impl Fact for Named {
    const PREFIX: &'static [u8] = b"ln/";
    type Map = JSetMap<Tid, Tid>;
    type By = ();
}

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

    /// The things `t` reaches in one step.
    fn reaches(&self, t: &Tid) -> BTreeSet<Tid> {
        self.ix.held.actors_of(t).filter_map(Actor::thing).chain(self.mint_admin(t)).filter(|m| !m.is_public() && m != t).collect()
    }

    /// What the things of `from` reach.
    fn reached_from(&self, from: impl IntoIterator<Item = Tid>) -> BTreeSet<Tid> {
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

    fn brings_logs(&self, t: &Tid) -> bool {
        self.ix.closure.reaches(t) || self.followed.contains(t)
    }

    /// Whether `at` is true of a thing that reaches `m`, nearest first.
    fn reached_by(&self, m: &Tid, at: &mut dyn FnMut(&Tid) -> bool) -> bool {
        let mut seen = BTreeSet::from([*m]);
        let mut go = vec![*m];
        while let Some(y) = go.pop() {
            for x in self.ix.held.named_on(y) {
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

    /// The held and wanted things for which this node may name `m`'s log to whom it shares them with
    /// (spec/sync-judgement.md §2 Logs).
    ///
    /// Invariant: a grant on a thing shows nothing of the actor it names, so a log starts out only from a
    /// node that had the thing through the actor or wrote it along it: its own act, which nobody's grant
    /// made for it; and goes on for that thing alone.
    pub(crate) fn log_for(&self, m: &Tid) -> BTreeSet<Tid> {
        let mut out = BTreeSet::new();
        self.reached_by(m, &mut |t| {
            if (self.ix.closure.holds(t) || self.brings_logs(t)) && self.may_name(m, t) {
                out.insert(*t);
            }
            false
        });
        out
    }

    /// What the log of `m` shows of held commit `c`, by part (spec/sync-judgement.md §2 Logs): none where it
    /// is no role commit of `m` that gives. Its header always goes.
    ///
    /// Invariant: no follower learns who plainly reads `m`: a grant giving that alone is shown once a write
    /// that ends or raises it is, whose evidence it is.
    pub(crate) fn log_parts(&self, m: &Tid, c: &CommitId) -> Option<BTreeSet<usize>> {
        let x = self.ix.commits.get(c).filter(|x| x.view.kind.is_role() && x.view.aspects.iter().all(|a| a.tid == *m))?;
        if !self.gives(c) {
            return None;
        }
        let plain = |g: &Option<osis_perm::Grant>| g.is_some_and(|g| g.role == osis_base::Role::Read && !g.may_grant && !g.says_retain());
        let reads_plainly = |a: &Actor| self.ix.held.writes_on(*a, m, None).all(|p| self.ix.held.grant_commit(&p.commit).is_some_and(|r| r.ops.iter().filter(|o| o.actor == *a && o.target == *m).all(|o| plain(&o.grant))));
        let hidden = self.ix.held.grant_commit(c).is_some_and(|r| r.ops.iter().all(|o| reads_plainly(&o.actor)));
        let shown = |ak: &str| ak != "secrets.0" && !(hidden && ak == "roles.0");
        Some(x.view.aspects.iter().enumerate().filter(|(ai, a)| x.holds(*ai) && shown(a.ak.as_str())).map(|x| x.0).collect())
    }

    /// Whether this node may name `m`'s log for `t`: of itself (`names_itself`), or for a thing that reaches `m`
    /// whose own log it may name for `t`. A peer names the logs an actor reaches for that actor, however far up.
    pub(crate) fn may_name(&self, m: &Tid, t: &Tid) -> bool {
        let mut seen = BTreeSet::from([*m]);
        let mut go = vec![*m];
        while let Some(x) = go.pop() {
            if self.reached_by(&x, &mut |y| y == t) && self.names_itself(&x, t) {
                return true;
            }
            self.reached_by(&x, &mut |y| {
                if y != t && !seen.contains(y) && self.names_itself(&x, y) {
                    seen.insert(*y);
                    go.push(*y);
                }
                false
            });
        }
        false
    }

    fn names_itself(&self, m: &Tid, t: &Tid) -> bool {
        self.ix.log_named.contains(m, t) || self.ix.closure.holds(m) && (self.only_through(m, t) || self.wrote_through(m, t))
    }

    /// Whether the node has a role on `t`, and every way it has runs through `m`.
    fn only_through(&self, m: &Tid, t: &Tid) -> bool {
        let way = |without: Option<&Tid>| {
            let mut seen = BTreeSet::from([*t]);
            let mut go = vec![*t];
            while let Some(x) = go.pop() {
                // the node thing is a way through itself, its key actor's
                for (a, _) in self.standing(&x).into_iter().filter(|(a, _)| a.thing().as_ref() != without || without.is_none()) {
                    if a == Actor::PUBLIC || self.acts_as(&a) {
                        return true;
                    }
                    go.extend(a.thing().filter(|y| seen.insert(*y)));
                }
            }
            false
        };
        m != t && way(None) && !way(Some(m))
    }

    /// Whether a commit of this node's own writes `t` along a path through `m`.
    fn wrote_through(&self, m: &Tid, t: &Tid) -> bool {
        self.on_thing(t).any(|c| {
            let Some(x) = self.ix.commits.get(&c).filter(|x| x.origin == Origin::Local) else { return false };
            // the hops, as a path leaves out what creation records give
            let hops = || {
                let (along, direct, _) = crate::apply::validity::stated(&x.header, &x.view, t)?;
                self.timelines().path_hops(crate::apply::validity::signing_key(self, &x.view), x.header.author, &along, direct, *t)
            };
            x.header.author == *m || hops().is_some_and(|hs| hs.iter().any(|(_, on)| on == m))
        })
    }
}

/// The sync set as rows, followed per thing: a change re-judges the things it moved.
#[derive(Clone)]
pub(crate) struct SyncRows {
    things: Effects<Tid, Judged>,
    units: BTreeMap<Tid, Vec<(Unit, Holding)>>,
    pub(crate) held: Stamped<Unit, Holding>,
    ids: StampedSet<Unit>,
    /// The things newly reached by strongs, held, redeemed, and kept for stores.
    feeds: Option<[Feed<Tid>; 4]>,
}

/// A thing's units, and what it reaches while its logs are followed, with whether they are.
type Judged = (Vec<(Unit, Holding)>, BTreeSet<Tid>, bool);

impl Default for SyncRows {
    fn default() -> SyncRows {
        SyncRows { things: Effects::new("sync: set rows"), units: BTreeMap::new(), held: Stamped::new("sync: held"), ids: StampedSet::default(), feeds: None }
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
                    let on = if follows { st.reaches(&t) } else { BTreeSet::new() };
                    (units, on, follows)
                };
                let Some((_, (units, on, follows))) = self.things.settle(&t, judge) else { continue };
                if !follows {
                    self.things.unwant(&t);
                }
                on.into_iter().for_each(|m| self.things.want(m));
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
    pub(crate) fn follow_units(&mut self) {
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
    /// names, whose roster it does not hold or that gives it no role.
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

    /// A peer named actor `m`'s log for `t`: this node may pass it on for that thing. Kept while it
    /// follows the log.
    pub fn log_named(&mut self, m: Tid, t: Tid) -> Result<()> {
        if self.core.ix.log_named.contains(&m, &t) || !self.judged(|st| st.follows_log(&m)) {
            return Ok(());
        }
        self.run(|tx| {
            tx.core.ix.log_named.put(Named(()), (m, t), ());
            Ok(())
        })
    }

    /// The held things for which this node may name actor `m`'s log to the peers sharing them
    /// (`State::log_for`).
    pub fn log_for(&self, m: &Tid) -> BTreeSet<Tid> {
        self.judged(|st| st.log_for(m))
    }

    /// What the log of actor `m` shows of held role commit `c`, by part index (`State::log_parts`).
    pub fn log_parts(&self, m: &Tid, c: &CommitId) -> Option<BTreeSet<usize>> {
        self.judged(|st| st.log_parts(m, c))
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

/// Thing `m` goes: what its log was named for goes with it.
pub(crate) fn forget(tx: &mut crate::engine::Tx<'_>, m: &Tid) {
    let on: Vec<Tid> = tx.core.ix.log_named.get(m).into_iter().flatten().copied().collect();
    for t in on {
        tx.core.ix.log_named.take(Named(()), &(*m, t));
    }
}
