//! Authority over one grant state (spec/permissions.md §1, §2, spec/validity.md §1.4): effective role as
//! the widest path over role edges, may-grant, the path search. Record grants
//! (spec/permissions.md §1.3 Mint admin) are virtual: a mint admin's grant on its thing is read from the
//! creation record (`Records`) unless a grant write set it (`Edges` holds the value written, or
//! that it was removed), so things nobody shared cost the grant state nothing.

use crate::types::{earliest, mark, Grant};
use osis_base::format::PathMarks;
use osis_base::{Actor, CreationRecord, RecordLink, Role, Tid, Ts, Time};
use osis_base::flat::{Map, NestMap, Set, SetMap};
use std::collections::{BTreeMap, BTreeSet};

/// The value of a record grant in force (spec/permissions.md §1.3 Mint admin): admin, no `until`.
pub const RECORD_GRANT: Grant = Grant { role: Role::Admin, until: None, may_grant: false, retain: false, floor: None };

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
    /// Grant `g` held by `actor` as its record's `expires` leaves it: alive before it alone
    /// (spec/permissions.md §1.5 Close).
    pub fn closing(&self, actor: &Actor, g: &Grant) -> Grant {
        Grant { until: earliest(g.until, actor.thing().and_then(|t| self.expires(&t))), ..*g }
    }
    /// Whether (`actor`, `target`) is `target`'s record grant.
    pub fn is_record_grant(&self, actor: &Actor, target: &Tid) -> bool {
        self.actor(target) == Some(*actor)
    }
}

/// A grant state: every current `roles.0` grant set by a write (a record grant in force is read
/// from the records, `Records`; one written over is here, one removed in `cut`). Persistent: a
/// clone is a pointer copy per map, and a write copies one path of each.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edges {
    /// Target -> actor -> grant.
    by_target: NestMap<Tid, Actor, Grant>,
    targets_of: SetMap<Actor, Tid>,
    /// Record grants (actor, target) a write removed, with no value written since.
    cut: Set<(Actor, Tid)>,
}

impl Edges {
    /// The value a grant write set (actor, target) to, if one is in force (a record grant in
    /// force by the record alone is not here: `get`).
    pub fn explicit(&self, actor: &Actor, target: &Tid) -> Option<&Grant> {
        self.by_target.get2(target, actor)
    }
    /// Whether a write removed the record grant (actor, target).
    pub fn is_cut(&self, actor: &Actor, target: &Tid) -> bool {
        self.cut.contains(&(*actor, *target))
    }
    /// The grant (actor, target) in force: the value written, else the record grant unless cut.
    pub fn get(&self, records: &Records, actor: &Actor, target: &Tid) -> Option<&Grant> {
        self.explicit(actor, target).or_else(|| (records.is_record_grant(actor, target) && !self.is_cut(actor, target)).then_some(&RECORD_GRANT))
    }
    /// Sets (actor, target) to `grant`; a record grant set to its record value is in force by
    /// the record again.
    pub fn set(&mut self, records: &Records, actor: Actor, target: Tid, grant: Option<Grant>) {
        if records.is_record_grant(&actor, &target) {
            mark(&mut self.cut, (actor, target), grant.is_none());
            self.set_explicit(actor, target, grant.filter(|e| *e != RECORD_GRANT));
        } else {
            self.set_explicit(actor, target, grant);
        }
    }
    fn set_explicit(&mut self, actor: Actor, target: Tid, grant: Option<Grant>) {
        match grant {
            Some(e) => {
                if self.explicit(&actor, &target) == Some(&e) {
                    return;
                }
                self.by_target.insert(target, actor, e);
                self.targets_of.insert(actor, target);
            }
            None => {
                if self.explicit(&actor, &target).is_none() {
                    return;
                }
                self.by_target.remove(&target, &actor);
                self.targets_of.remove(&actor, &target);
            }
        }
    }
    /// Written edges on `target`, by actor.
    fn actors(&self, target: &Tid) -> impl Iterator<Item = (&Actor, &Grant)> {
        self.by_target.get(target).into_iter().flatten()
    }
    /// Targets of `actor`'s written edges.
    fn targets(&self, actor: &Actor) -> impl Iterator<Item = &Tid> {
        self.targets_of.get(actor).into_iter().flatten()
    }
}

/// Edges set over a base grant state: a grant here replaces the base's (`None`: removed).
/// Sorted by (actor, target), with a 256-bit filter of
/// the actors and targets present so most lookups skip them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Overlay {
    set: Vec<(Actor, Tid, Option<Grant>)>,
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
    pub fn set(&mut self, actor: Actor, target: Tid, grant: Option<Grant>) {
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
    fn of_actor(&self, actor: &Actor) -> &[(Actor, Tid, Option<Grant>)] {
        if !has(&self.actors, &name(actor)) {
            return &[];
        }
        let lo = self.set.partition_point(|x| x.0 < *actor);
        let hi = self.set.partition_point(|x| x.0 <= *actor);
        self.set.get(lo..hi).unwrap_or_default()
    }
    /// The edges on `target` set here, by actor.
    fn of_target<'s>(&'s self, target: &'s Tid) -> impl Iterator<Item = (&'s Actor, &'s Option<Grant>)> + 's {
        let any = has(&self.targets, target);
        self.set.iter().filter(move |x| any && x.1 == *target).map(|x| (&x.0, &x.2))
    }
    fn get(&self, actor: &Actor, target: &Tid) -> Option<&Option<Grant>> {
        let m = self.of_actor(actor);
        m.binary_search_by(|x| x.1.cmp(target)).ok().and_then(|i| m.get(i)).map(|x| &x.2)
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
    pub fn set(&mut self, actor: Actor, target: Tid, grant: Option<Grant>) {
        self.over.set(actor, target, grant);
    }
    pub fn get(&self, actor: &Actor, target: &Tid) -> Option<&Grant> {
        match self.over.get(actor, target) {
            Some(e) => e.as_ref(),
            None => self.base.get(self.records, actor, target),
        }
    }
    /// Whether the overlay or a write in the base sets (actor, target), so its record grant is
    /// not in force by the record.
    fn written(&self, actor: &Actor, target: &Tid) -> bool {
        self.over.get(actor, target).is_some() || self.base.explicit(actor, target).is_some() || self.base.is_cut(actor, target)
    }
    /// Edges on `target`, by actor.
    pub fn actors<'s>(&'s self, target: &'s Tid) -> impl Iterator<Item = (&'s Actor, &'s Grant)> + 's {
        let over = &self.over;
        let base = self.base.actors(target).filter(move |(m, _)| over.get(m, target).is_none());
        let record = self.records.mint_admin.get(target).filter(|a| !self.written(a, target)).map(|a| (a, &RECORD_GRANT));
        base.chain(over.of_target(target).filter_map(|(m, e)| e.as_ref().map(|e| (m, e)))).chain(record)
    }
    /// Targets of `actor`'s edges.
    pub fn targets<'s>(&'s self, actor: &'s Actor) -> impl Iterator<Item = &'s Tid> + 's {
        let over = self.over.of_actor(actor);
        let base = self.base.targets(actor).filter(move |t| over.binary_search_by(|x| x.1.cmp(t)).is_err());
        let record = self.records.mint_admin_of(actor).iter().filter(move |t| !self.written(actor, t));
        base.chain(over.iter().filter_map(|x| x.2.as_ref().map(|_| &x.1))).chain(record)
    }
}

/// One grant set to a value over a grant state: (actor, target, value).
type Patch = (Actor, Tid, Option<Grant>);

/// Authority queries over the records and a grant state (optionally a base with an overlay),
/// with edges alive at `ts` (`None`: the end of time), and optionally one grant patched.
#[derive(Clone)]
pub struct View<'a> {
    records: &'a Records,
    edges: &'a Edges,
    over: Option<&'a Overlay>,
    pub ts: Option<Ts>,
    patch: Option<Patch>,
}

impl<'a> View<'a> {
    pub fn new(records: &'a Records, edges: &'a Edges, ts: Option<Ts>) -> View<'a> {
        View { records, edges, over: None, ts, patch: None }
    }
    /// A view of a past grant state.
    pub fn at(edges: &'a EdgesAt<'a>, ts: Option<Ts>) -> View<'a> {
        let over = Some(&edges.over).filter(|o| !o.is_empty());
        View { records: edges.records, edges: edges.base, over, ts, patch: None }
    }
    /// The same view with grant (actor, target) set to `grant`.
    pub fn patched(self, actor: Actor, target: Tid, grant: Option<Grant>) -> View<'a> {
        View { patch: Some((actor, target, grant)), ..self }
    }

    /// Whether the patch, the overlay or a write sets (actor, target): its record grant is then
    /// not in force by the record.
    fn written(&self, actor: &Actor, target: &Tid) -> bool {
        self.patch.is_some_and(|p| p.0 == *actor && p.1 == *target)
            || self.over.is_some_and(|o| o.get(actor, target).is_some())
            || self.edges.explicit(actor, target).is_some()
            || self.edges.is_cut(actor, target)
    }

    /// `f` on each grant of `actor`: (target, value).
    fn each_target(&self, actor: &Actor, mut f: impl FnMut(&Tid, &Grant)) {
        // an actor's record `expires` ends every grant it holds there (§1.5 Close)
        let mut f = |t: &Tid, g: &Grant| f(t, &self.records.closing(actor, g));
        let patch = self.patch.as_ref().filter(|p| p.0 == *actor);
        let over = self.over.map_or(&[][..], |o| o.of_actor(actor));
        for t in self.edges.targets(actor) {
            if patch.is_some_and(|p| p.1 == *t) || (!over.is_empty() && over.binary_search_by(|x| x.1.cmp(t)).is_ok()) {
                continue;
            }
            if let Some(e) = self.edges.explicit(actor, t) {
                f(t, e);
            }
        }
        for (_, t, e) in over {
            if let Some(e) = e.as_ref().filter(|_| patch.is_none_or(|p| p.1 != *t)) {
                f(t, e);
            }
        }
        if let Some((_, t, Some(e))) = patch {
            f(t, e);
        }
        for t in self.records.mint_admin_of(actor) {
            if !self.written(actor, t) {
                f(t, &RECORD_GRANT);
            }
        }
    }

    /// `f` on each grant on `target`: (actor, value).
    fn each_actor(&self, target: &Tid, mut f: impl FnMut(&Actor, &Grant)) {
        // an actor's record `expires` ends every grant it holds there (§1.5 Close)
        let mut f = |m: &Actor, g: &Grant| f(m, &self.records.closing(m, g));
        let patch = self.patch.as_ref().filter(|p| p.1 == *target);
        let over = self.over.filter(|o| has(&o.targets, target));
        for (m, e) in self.edges.actors(target) {
            if patch.is_none_or(|p| p.0 != *m) && over.is_none_or(|o| o.get(m, target).is_none()) {
                f(m, e);
            }
        }
        for (m, e) in over.into_iter().flat_map(|o| o.of_target(target)) {
            if let Some(e) = e.as_ref().filter(|_| patch.is_none_or(|p| p.0 != *m)) {
                f(m, e);
            }
        }
        if let Some((m, _, Some(e))) = patch {
            f(m, e);
        }
        if let Some(a) = self.records.mint_admin.get(target)
            && !self.written(a, target)
        {
            f(a, &RECORD_GRANT);
        }
    }

    /// Effective role of `x` on every thing it reaches (spec/permissions.md §1.7 Effective role): the maximum
    /// over paths of the minimum role along the path; a thing is admin of itself.
    pub fn roles_from(&self, x: &Actor) -> BTreeMap<Tid, Role> {
        self.roles_walk(x, false).0
    }

    /// `roles_from`, and the earliest `until` of a grant it followed: the answer holds at any
    /// later ts before it.
    pub fn roles_from_until(&self, x: &Actor) -> (BTreeMap<Tid, Role>, Option<Time>) {
        self.roles_walk(x, false)
    }

    /// The highest role at which a path from `x` gives may-grant on each thing it reaches
    /// (spec/permissions.md §2.3 Path's may-grant): `roles_from` over the edges that let grant
    /// (giving admin or carrying the flag). Invariant: a may-grant grant's every hop lets
    /// the role be granted, so a flagless writer of a thing grants nothing through it, on it
    /// or on what it reaches.
    pub fn may_grant_from(&self, x: &Actor) -> BTreeMap<Tid, Role> {
        self.roles_walk(x, true).0
    }

    /// `roles_from`, and the earliest `until` of a grant it followed; `lets`: only over grants
    /// that let grant.
    fn roles_walk(&self, x: &Actor, lets: bool) -> (BTreeMap<Tid, Role>, Option<Time>) {
        let mut expires: Option<Time> = None;
        let mut best: BTreeMap<Actor, Role> = BTreeMap::from([(*x, Role::Admin)]);
        for level in Role::ALL.into_iter().rev() {
            let mut stack: Vec<Actor> = best.iter().filter(|&(_, &r)| r == level).map(|(t, _)| *t).collect();
            while let Some(e) = stack.pop() {
                self.each_target(&e, |t, grant| {
                    if grant.alive_at(self.ts) && (!lets || grant.lets_grant()) {
                        expires = earliest(expires, grant.until);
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
        (best.into_iter().filter_map(|(a, r)| Some((a.thing()?, r))).collect(), expires)
    }

    /// Every actor's effective role on `y` (`roles_from(x)[y]` for each `x`), the widest paths
    /// searched backward from `y` over the edges not in `skip`, each named (target, actor), and
    /// the earliest `until` of a grant it followed: the answer holds at any later ts before that,
    /// while no grant on a node it reaches changes.
    pub(crate) fn roles_to(&self, y: &Tid, skip: &BTreeSet<(Tid, Actor)>) -> (BTreeMap<Actor, Role>, Option<Time>) {
        let mut expires: Option<Time> = None;
        let mut best: BTreeMap<_, Role> = BTreeMap::from([(Actor::Thing(*y), Role::Admin)]);
        let mut stack = vec![*y];
        while let Some(t) = stack.pop() {
            let Some(&level) = best.get(&Actor::Thing(t)) else { continue };
            let mut up = Vec::new();
            self.each_actor(&t, |m, e| {
                if e.alive_at(self.ts) && !skip.contains(&(t, *m)) {
                    expires = earliest(expires, e.until);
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
        (best, expires)
    }

    /// The ways into `y` giving at least `need` (`Ways`): breadth first, backward from `y`, over
    /// edges alive at the view's `ts` each giving `need` or more (for `Need::MayGrant`, each also
    /// giving admin or carrying the flag: spec/permissions.md §2.3 Path's may-grant), actors
    /// taken in the order the grant state lists them; with the earliest `until` it followed. A
    /// mint ancestor two or more record grants up reaches a thing by its direct grant only as a hop
    /// marked direct (spec/permissions.md §1.4 Path, Direct mark): ways are the fewest
    /// edges (a descent counts each record grant), then the fewest marked hops, so a far mint
    /// ancestor's direct grant is stated wherever it gives the need: a write rests on the one
    /// grant rather than the record chain. The breadth-first search, ties to fewer marks. O(things reaching `y` × their edges into it × log).
    pub(crate) fn ways_to(&self, y: &Tid, need: Need) -> (Ways, Option<Time>) {
        let mut expires: Option<Time> = None;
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
                if let Some(m) = m.thing().filter(|_| e.alive_at(self.ts) && gives) {
                    expires = earliest(expires, e.until);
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
        (Ways { to: *y, next }, expires)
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
