//! Authority over one grant state (spec/permissions.md §1, §2, spec/validity.md §1.4): effective role as
//! the widest path over role edges, may-grant, the path search. Record grants
//! (spec/permissions.md §1.3 Mint admin) are virtual: a mint admin's grant on its thing is read from the
//! creation record (`Records`) unless a grant write set it (`Edges` holds the value written, or
//! that it was removed), so things nobody shared cost the grant state nothing.

use crate::types::{mark, Grant};
use osis_base::format::PathMarks;
use osis_base::{Actor, CreationRecord, RecordLink, Role, Tid, Ts, Time};
use osis_base::flat::{Map, NestMap, Set, SetMap};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The value of a record grant in force (spec/permissions.md §1.3 Mint admin).
pub const RECORD_GRANT: Grant = Grant { role: Role::Admin, may_grant: false, floor: None };
const RECORD: &[Grant] = &[RECORD_GRANT];

/// The record grant of every thing with a verified `created.0` (spec/permissions.md §1.3): each thing's
/// mint admin, and the things each actor is mint admin of.
#[derive(Clone, Debug, Default)]
pub struct Records {
    mint_admin: Map<Tid, Actor>,
    /// The `expires` of each record holding one: its thing closes there (spec/permissions.md §1.5
    /// Close).
    expires: Map<Tid, Time>,
    mint_admin_of: SetMap<Actor, Tid>,
}

impl crate::paths::path::Mint for Records {
    fn actor_of(&self, t: &Tid) -> Option<Actor> {
        self.actor(t)
    }
    fn count(&self) -> usize {
        self.things().count()
    }
}

impl Records {
    pub fn insert(&mut self, t: Tid, rec: &CreationRecord) {
        self.mint_admin_of.insert(rec.actor(), t);
        if let Some(x) = rec.expires {
            self.expires.insert(t, Time(x));
        }
        self.mint_admin.insert(t, rec.actor());
    }
    /// Forgets `t`'s record.
    pub fn remove(&mut self, t: &Tid) {
        self.expires.remove(t);
        if let Some(a) = self.mint_admin.remove(t) {
            self.mint_admin_of.remove(&a, t);
        }
    }
    /// Every thing whose record is held.
    pub fn things(&self) -> impl Iterator<Item = &Tid> {
        self.mint_admin.keys()
    }
    pub fn link(&self, t: &Tid) -> Option<RecordLink> {
        Some(match self.mint_admin.get(t)? {
            Actor::Thing(a) => RecordLink::Admin(*a),
            Actor::Key(_) => RecordLink::Key,
        })
    }
    /// The things up `t`'s record chain above it (`osis_base::record_chain`).
    pub fn ancestors(&self, t: Tid) -> impl Iterator<Item = Tid> + '_ {
        osis_base::record_chain(t, |x| self.link(x)).skip(1).filter_map(|s| s.thing())
    }
    /// The actor of `t`'s record grant from the start: its mint admin.
    pub fn actor(&self, t: &Tid) -> Option<Actor> {
        self.mint_admin.get(t).copied()
    }
    /// The things `a` is mint admin of (its record grants' targets).
    pub fn mint_admin_of<'a>(&'a self, a: &'a Actor) -> osis_base::flat::Members<'a, Actor, Tid> {
        self.mint_admin_of.of(a)
    }
    /// The mint admin of `t` where it is a thing: the next up its record chain.
    pub fn mint_admin(&self, t: &Tid) -> Option<Tid> {
        self.actor(t)?.thing()
    }
    /// `t`'s record `expires`, where it has one.
    pub fn expires(&self, t: &Tid) -> Option<Time> {
        self.expires.get(t).copied()
    }
    /// When `actor`'s record closes it, where it does: from then no grant it holds gives anything
    /// (spec/permissions.md §1.5 Close).
    pub fn closing(&self, actor: &Actor) -> Option<Time> {
        self.expires(&actor.thing()?)
    }
    /// Whether `actor`'s record leaves it open at `ts`.
    pub fn is_open(&self, actor: &Actor, ts: Ts) -> bool {
        self.closing(actor).is_none_or(|x| ts.wall_ms() < x)
    }
    /// Whether (`actor`, `target`) is `target`'s record grant.
    pub fn is_record_grant(&self, actor: &Actor, target: &Tid) -> bool {
        self.actor(target) == Some(*actor)
    }
}

/// A grant state: every current `roles.0` grant set by a write (a record grant in force is read
/// from the records, `Records`; one written over is here, one removed in `cut`). Persistent: a
/// clone is a pointer copy per map, and a write copies one path of each. A grant is a list of values
/// (`paths::Values`), the highest first; none where it gives nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edges {
    /// Target -> actor -> grant.
    by_target: NestMap<Tid, Actor, Arc<[Grant]>>,
    targets_of: SetMap<Actor, Tid>,
    /// Record grants (actor, target) a write removed, with no value written since.
    cut: Set<(Actor, Tid)>,
}

impl Edges {
    /// The value a grant write set (actor, target) to, if one is in force (a record grant in
    /// force by the record alone is not here: `get`).
    fn explicit(&self, actor: &Actor, target: &Tid) -> Option<&[Grant]> {
        self.by_target.get2(target, actor).map(|g| &**g)
    }
    /// Whether a write removed the record grant (actor, target).
    fn is_cut(&self, actor: &Actor, target: &Tid) -> bool {
        self.cut.contains(&(*actor, *target))
    }
    /// The grant (actor, target) in force: the value written, else the record grant unless cut.
    pub fn get(&self, records: &Records, actor: &Actor, target: &Tid) -> &[Grant] {
        self.explicit(actor, target).unwrap_or(if records.is_record_grant(actor, target) && !self.is_cut(actor, target) { RECORD } else { &[] })
    }
    /// Sets (actor, target) to `grant`; a record grant set to its record value is in force by
    /// the record again.
    pub fn set(&mut self, records: &Records, actor: Actor, target: Tid, grant: &[Grant]) {
        let record = records.is_record_grant(&actor, &target);
        mark(&mut self.cut, (actor, target), record && grant.is_empty());
        if grant.is_empty() || record && grant == RECORD {
            self.by_target.remove(&target, &actor);
            self.targets_of.remove(&actor, &target);
        } else if self.explicit(&actor, &target) != Some(grant) {
            self.by_target.insert(target, actor, grant.into());
            self.targets_of.insert(actor, target);
        }
    }
    /// Written edges on `target`, by actor.
    fn actors(&self, target: &Tid) -> impl Iterator<Item = (&Actor, &[Grant])> {
        self.by_target.get(target).into_iter().flatten().map(|(a, g)| (a, &**g))
    }
    /// Targets of `actor`'s written edges.
    fn targets(&self, actor: &Actor) -> impl Iterator<Item = &Tid> {
        self.targets_of.get(actor).into_iter().flatten()
    }
}

/// Edges set over a base grant state: a grant here replaces the base's (empty: removed).
/// Sorted by (actor, target), with a 256-bit filter of
/// the actors and targets present so most lookups skip them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Overlay {
    set: Vec<(Actor, Tid, Vec<Grant>)>,
    actors: [u64; 4],
    targets: [u64; 4],
}

/// A tid standing for `a` in an `Overlay` filter: a key actor's is the first bytes of its ID.
fn name(a: &Actor) -> Tid {
    match a {
        Actor::Thing(t) => *t,
        Actor::Key(k) => Tid::from_bytes(k.0.first_chunk().copied().unwrap_or_default()),
    }
}

/// `t`'s bit in an `Overlay` filter.
fn bit(t: &Tid) -> (usize, u64) {
    let b = t.as_bytes().last().copied().unwrap_or(0);
    (usize::from(b >> 6), 1 << (b & 63))
}

fn has(mask: &[u64; 4], t: &Tid) -> bool {
    let (i, m) = bit(t);
    mask.get(i).is_some_and(|w| w & m != 0)
}

fn set_bit(mask: &mut [u64; 4], t: &Tid) {
    let (i, m) = bit(t);
    if let Some(w) = mask.get_mut(i) {
        *w |= m;
    }
}

impl Overlay {
    pub fn set(&mut self, actor: Actor, target: Tid, grant: Vec<Grant>) {
        match self.set.binary_search_by(|x| (x.0, x.1).cmp(&(actor, target))) {
            Ok(i) => {
                if let Some(x) = self.set.get_mut(i) {
                    x.2 = grant;
                }
            }
            Err(i) => self.set.insert(i, (actor, target, grant)),
        }
        set_bit(&mut self.actors, &name(&actor));
        set_bit(&mut self.targets, &target);
    }
    fn is_empty(&self) -> bool {
        self.set.is_empty()
    }
    /// The edges of `actor` set here, by target.
    fn of_actor(&self, actor: &Actor) -> &[(Actor, Tid, Vec<Grant>)] {
        if !has(&self.actors, &name(actor)) {
            return &[];
        }
        let lo = self.set.partition_point(|x| x.0 < *actor);
        let hi = self.set.partition_point(|x| x.0 <= *actor);
        self.set.get(lo..hi).unwrap_or_default()
    }
    /// The edges on `target` set here, by actor.
    fn of_target<'s>(&'s self, target: &'s Tid) -> impl Iterator<Item = (&'s Actor, &'s [Grant])> + 's {
        let any = has(&self.targets, target);
        self.set.iter().filter(move |x| any && x.1 == *target).map(|x| (&x.0, &*x.2))
    }
    fn get(&self, actor: &Actor, target: &Tid) -> Option<&[Grant]> {
        let m = self.of_actor(actor);
        m.binary_search_by(|x| x.1.cmp(target)).ok().and_then(|i| m.get(i)).map(|x| &*x.2)
    }
}

/// A grant state as a base state (a kept one) with an overlay of the changes since: a past
/// state without copying the base. Record grants in force are read from `records`.
#[derive(Clone, Debug)]
pub struct EdgesAt<'a> {
    records: &'a Records,
    base: &'a Edges,
    over: Overlay,
}

impl<'a> EdgesAt<'a> {
    pub fn new(records: &'a Records, base: &'a Edges) -> EdgesAt<'a> {
        EdgesAt { records, base, over: Overlay::default() }
    }
    pub fn set(&mut self, actor: Actor, target: Tid, grant: Vec<Grant>) {
        self.over.set(actor, target, grant);
    }
    /// The grant's highest value.
    pub fn get(&self, actor: &Actor, target: &Tid) -> Option<&Grant> {
        self.over.get(actor, target).unwrap_or_else(|| self.base.get(self.records, actor, target)).first()
    }
    /// Whether the overlay or a write in the base sets (actor, target), so its record grant is
    /// not in force by the record.
    fn written(&self, actor: &Actor, target: &Tid) -> bool {
        self.over.get(actor, target).is_some() || self.base.explicit(actor, target).is_some() || self.base.is_cut(actor, target)
    }
    /// Edges on `target`, by actor: each value of a grant by itself.
    pub fn actors<'s>(&'s self, target: &'s Tid) -> impl Iterator<Item = (&'s Actor, &'s Grant)> + 's {
        let over = &self.over;
        let base = self.base.actors(target).filter(move |(m, _)| over.get(m, target).is_none());
        let record = self.records.mint_admin.get(target).filter(|a| !self.written(a, target)).map(|a| (a, RECORD));
        base.chain(over.of_target(target)).chain(record).flat_map(|(m, g)| g.iter().map(move |g| (m, g)))
    }
    /// Targets of `actor`'s edges.
    pub fn targets<'s>(&'s self, actor: &'s Actor) -> impl Iterator<Item = &'s Tid> + 's {
        let over = self.over.of_actor(actor);
        let base = self.base.targets(actor).filter(move |t| over.binary_search_by(|x| x.1.cmp(t)).is_err());
        let record = self.records.mint_admin_of(actor).iter().filter(move |t| !self.written(actor, t));
        base.chain(over.iter().filter(|x| !x.2.is_empty()).map(|x| &x.1)).chain(record)
    }
}

/// Authority queries over the records and a grant state (optionally a base with an overlay),
/// with actors open at `ts`.
#[derive(Clone)]
pub struct View<'a> {
    records: &'a Records,
    edges: &'a Edges,
    over: Option<&'a Overlay>,
    pub ts: Ts,
    /// The wall ms at which every record looked at so far leaves its actor as at `ts`, open or closed.
    holds: std::cell::Cell<(u64, u64)>,
}

/// The wall ms an answer holds over, on the grants it was read from.
pub type Times = std::ops::Range<u64>;

impl<'a> View<'a> {
    pub fn new(records: &'a Records, edges: &'a Edges, ts: Ts) -> View<'a> {
        View { records, edges, over: None, ts, holds: (0, u64::MAX).into() }
    }
    /// A view of a past grant state.
    pub fn at(edges: &'a EdgesAt<'a>, ts: Ts) -> View<'a> {
        let over = Some(&edges.over).filter(|o| !o.is_empty());
        View { records: edges.records, edges: edges.base, over, ts, holds: (0, u64::MAX).into() }
    }

    /// Whether `actor`'s record leaves it open here, kept in `holds`.
    fn is_open(&self, actor: &Actor) -> bool {
        let Some(x) = self.records.closing(actor) else { return true };
        let (from, to) = self.holds.get();
        let open = self.ts.wall_ms() < x;
        self.holds.set(if open { (from, to.min(x.0)) } else { (from.max(x.0), to) });
        open
    }

    fn holds(&self) -> Times {
        let (from, to) = self.holds.get();
        from..to
    }

    /// Whether the overlay or a write sets (actor, target): its record grant is then
    /// not in force by the record.
    fn written(&self, actor: &Actor, target: &Tid) -> bool {
        self.over.is_some_and(|o| o.get(actor, target).is_some())
            || self.edges.explicit(actor, target).is_some()
            || self.edges.is_cut(actor, target)
    }

    /// `f` on each value of each grant of `actor`, none where its record closed it: (target, value).
    fn each_target(&self, actor: &Actor, mut f: impl FnMut(&Tid, &Grant)) {
        if !self.is_open(actor) {
            return;
        }
        let mut f = |t: &Tid, gs: &[Grant]| gs.iter().for_each(|g| f(t, g));
        let over = self.over.map_or(&[][..], |o| o.of_actor(actor));
        for t in self.edges.targets(actor) {
            if over.is_empty() || over.binary_search_by(|x| x.1.cmp(t)).is_err() {
                f(t, self.edges.explicit(actor, t).unwrap_or_default());
            }
        }
        for (_, t, e) in over {
            f(t, e);
        }
        for t in self.records.mint_admin_of(actor) {
            if !self.written(actor, t) {
                f(t, RECORD);
            }
        }
    }

    /// `f` on each value of each grant on `target` whose actor its record leaves open: (actor, value).
    fn each_actor(&self, target: &Tid, mut f: impl FnMut(&Actor, &Grant)) {
        let mut f = |m: &Actor, gs: &[Grant]| if self.is_open(m) { gs.iter().for_each(|g| f(m, g)) };
        let over = self.over.filter(|o| has(&o.targets, target));
        for (m, e) in self.edges.actors(target) {
            if over.is_none_or(|o| o.get(m, target).is_none()) {
                f(m, e);
            }
        }
        for (m, e) in over.into_iter().flat_map(|o| o.of_target(target)) {
            f(m, e);
        }
        if let Some(a) = self.records.mint_admin.get(target)
            && !self.written(a, target)
        {
            f(a, RECORD);
        }
    }

    /// Effective role of `x` on every thing it reaches (spec/permissions.md §1.7 Effective role): the maximum
    /// over paths of the minimum role along the path; a thing is admin of itself.
    pub fn roles_from(&self, x: &Actor) -> BTreeMap<Tid, Role> {
        self.roles_walk(x, false)
    }

    /// The highest role at which a path from `x` gives may-grant on each thing it reaches
    /// (spec/permissions.md §2.3 Path's may-grant): `roles_from` over the edges that let grant
    /// (giving admin or carrying the flag). Invariant: a may-grant grant's every hop lets
    /// the role be granted, so a flagless writer of a thing grants nothing through it, on it
    /// or on what it reaches.
    pub fn may_grant_from(&self, x: &Actor) -> BTreeMap<Tid, Role> {
        self.roles_walk(x, true)
    }

    /// `roles_from`; `lets`: only over grants that let grant.
    fn roles_walk(&self, x: &Actor, lets: bool) -> BTreeMap<Tid, Role> {
        let mut best: BTreeMap<Actor, Role> = BTreeMap::from([(*x, Role::Admin)]);
        for level in Role::ALL.into_iter().rev() {
            let mut stack: Vec<Actor> = best.iter().filter(|&(_, &r)| r == level).map(|(t, _)| *t).collect();
            while let Some(e) = stack.pop() {
                self.each_target(&e, |t, grant| {
                    if !lets || grant.lets_grant() {
                        let (y, v) = (Actor::Thing(*t), level.min(grant.role));
                        if best.get(&y).is_none_or(|&b| v > b) {
                            best.insert(y, v);
                            if v == level {
                                stack.push(y);
                            }
                        }
                    }
                });
            }
        }
        crate::count::reached(best.len());
        // counted: tests read how much a role walk reaches
        osis_base::costs::count("perm: roles walked", best.len() as u64);
        best.into_iter().filter_map(|(a, r)| Some((a.thing()?, r))).collect()
    }

    /// Every actor's effective role on `y` (`roles_from(x)[y]` for each `x`), the widest paths
    /// searched backward from `y` over the edges not in `skip`, each named (target, actor), and
    /// the earliest time a record closes an actor it followed: the answer holds at any later ts before
    /// that, while no grant on a thing it reaches changes.
    pub(crate) fn roles_to(&self, y: &Tid, skip: &BTreeSet<(Tid, Actor)>) -> (BTreeMap<Actor, Role>, Times) {
        let mut best: BTreeMap<_, Role> = BTreeMap::from([(Actor::Thing(*y), Role::Admin)]);
        let mut stack = vec![*y];
        while let Some(t) = stack.pop() {
            let Some(&level) = best.get(&Actor::Thing(t)) else { continue };
            let mut up = Vec::new();
            self.each_actor(&t, |m, e| {
                if !skip.contains(&(t, *m)) {
                    up.push((*m, level.min(e.role)));
                }
            });
            for (z, v) in up {
                if best.get(&z).is_none_or(|&b| v > b) {
                    best.insert(z, v);
                    stack.extend(z.thing());
                }
            }
        }
        osis_base::costs::count("perm: roles walked", best.len() as u64);
        (best, self.holds())
    }

    /// The ways into `y` giving at least `need` (`Ways`): breadth first, backward from `y`, over
    /// edges each giving `need` or more (for `Need::MayGrant`, each also
    /// giving admin or carrying the flag: spec/permissions.md §2.3 Path's may-grant), actors
    /// taken in the order the grant state lists them; with the times it holds as `roles_to`. A
    /// mint ancestor two or more record grants up reaches a thing by its direct grant only as a hop
    /// marked direct (spec/permissions.md §1.4 Path, Direct mark): ways are the fewest
    /// edges (a descent counts each record grant), then the fewest marked hops, so a far mint
    /// ancestor's direct grant is stated wherever it gives the need: a write rests on the one
    /// grant rather than the record chain. The breadth-first search, ties to fewer marks. O(things reaching `y` × their edges into it × log).
    pub(crate) fn ways_to(&self, y: &Tid, need: Need) -> (Ways, Times) {
        let mut next: BTreeMap<Tid, Tid> = BTreeMap::new();
        let mut settled: BTreeSet<Tid> = BTreeSet::new();
        // (edges, marked hops, order met) → (thing, the thing it reaches next)
        let mut queue: BTreeMap<(u32, u32, u64), (Tid, Option<Tid>)> = BTreeMap::from([((0, 0, 0), (*y, None))]);
        let mut met = 0u64;
        let role = need.role();
        while let Some(((len, marks, _), (t, via))) = queue.pop_first() {
            if !settled.insert(t) {
                continue;
            }
            if let Some(v) = via {
                next.insert(t, v);
            }
            let parent = self.records.mint_admin(&t);
            let up: BTreeSet<Tid> = parent.into_iter().flat_map(|p| self.records.ancestors(p)).collect();
            let mut found: Vec<(Tid, bool)> = Vec::new();
            let lets = matches!(need, Need::MayGrant(_));
            self.each_actor(&t, |m, e| {
                let gives = e.role >= role && (!lets || e.lets_grant());
                // a key actor signs as a thing it holds a grant on: a way starts at that thing
                if let Some(m) = m.thing().filter(|_| gives) {
                    found.push((m, up.contains(&m)));
                }
            });
            for (m, marked) in found {
                if !settled.contains(&m) {
                    met += 1;
                    queue.insert((len + 1, marks + u32::from(marked), met), (m, Some(t)));
                }
            }
        }
        osis_base::costs::count("perm: ways walked", next.len() as u64 + 1);
        (Ways { to: *y, next }, self.holds())
    }
}

/// What a path must give on the thing it ends at (spec/permissions.md §1.4 Path, §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Need {
    /// At least this role on every grant.
    Role(Role),
    /// May-grant at this role (§2.3 Path's may-grant): at least the role on every grant, each
    /// giving admin or carrying the flag: what a may-grant grant of the role needs.
    MayGrant(Role),
}

impl Need {
    pub fn role(self) -> Role {
        match self {
            Need::Role(r) | Need::MayGrant(r) => r,
        }
    }
}

/// Every thing's shortest way into one thing `to` by edges giving some role (`View::ways_to`):
/// per thing, the next one on its way. A function of the grant state alone: the shortest way by
/// edges, and among ways as short the one the backward search met first (actors in the order the
/// grant state lists them).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ways {
    to: Tid,
    next: BTreeMap<Tid, Tid>,
}

impl Ways {
    /// Whether `t` is the thing or has a way into it: a grant into anything else moves no way.
    pub fn reaches(&self, t: &Tid) -> bool {
        *t == self.to || self.next.contains_key(t)
    }

    /// The path from `from` into the thing (spec/permissions.md §1.4 Path): the things listed
    /// between them, each hop a direct grant or a descent (a run of record grants, whose things in
    /// between are not listed), the hops marked direct (a mint ancestor two or more record grants
    /// up reaching by its direct grant), and whether its last hop is a record grant (so the things
    /// minted with it are reached from the same listed things); the empty path for `from` itself.
    /// `None` where no path reaches it from `from`. O(its length × the record chains' depth).
    pub fn path(&self, records: &Records, from: &Tid) -> Option<(Vec<Tid>, PathMarks, bool)> {
        if *from == self.to {
            return Some((Vec::new(), 0, true));
        }
        let mut hops = vec![*from];
        let mut at = *from;
        while at != self.to {
            at = *self.next.get(&at)?;
            hops.push(at);
        }
        let listed: Vec<Tid> = hops.windows(3).filter_map(|w| match w {
            [p, q, r] if !(records.is_record_grant(&Actor::Thing(*p), q) && records.is_record_grant(&Actor::Thing(*q), r)) => Some(*q),
            _ => None,
        }).collect();
        // a step that is no record grant from a mint ancestor of its target is a marked hop: its
        // first thing is a member (listed, or `from`), the hop's index its place among them
        let mut marks: PathMarks = 0;
        let mut members = 1u32;
        for w in hops.windows(2) {
            if let [p, q] = w {
                if !records.is_record_grant(&Actor::Thing(*p), q) && records.ancestors(*q).any(|a| a == *p) {
                    marks |= 1 << (members - 1);
                }
                if listed.contains(q) {
                    members += 1;
                }
            }
        }
        let last = hops.iter().rev().nth(1).is_some_and(|p| records.is_record_grant(&Actor::Thing(*p), &self.to));
        Some((listed, marks, last))
    }
}
