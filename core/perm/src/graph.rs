//! Authority over one grant state (spec/permissions.md §1, §2, spec/validity.md §1.4): effective role as
//! the widest path over role edges, may-grant, the path search. Record grants
//! (spec/permissions.md §1.3 Mint admin) are virtual: a mint admin's grant on its thing is read from the
//! creation record (`Records`) unless a grant write set it (`Edges` holds the value written, or
//! that it was revoked), so things nobody shared cost the grant state nothing.

use crate::types::{mark, Grant};
use osis_base::format::PathMarks;
use osis_base::{Actor, RecordLink, Role, Tid, Ts, Time};
use osis_base::flat::{Map, NestMap, Set};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The value of a record grant in force (spec/permissions.md §1.3 Mint admin).
pub const RECORD_GRANT: Grant = Grant { role: Role::Admin, may_grant: false, floor: None };
const RECORD: &[Grant] = &[RECORD_GRANT];

/// The record grant of every thing with a verified `created.0` (spec/permissions.md §1.3): each thing's
/// mint admin.
#[derive(Clone, Debug, Default)]
pub struct Records {
    mint_admin: Map<Tid, Actor>,
    /// The `expires` of each record holding one: its thing closes there (spec/permissions.md §1.5
    /// Close).
    expires: Map<Tid, Time>,
}

impl Records {
    /// Thing `t`'s record actor (`None`: its record is not held).
    pub fn set(&mut self, t: Tid, actor: Option<Actor>) {
        match actor {
            Some(a) => self.mint_admin.insert(t, a),
            None => self.mint_admin.remove(&t),
        };
    }
    /// Its record's `expires`, where it has one.
    pub fn set_expires(&mut self, t: Tid, at: Option<Time>) {
        match at {
            Some(x) => self.expires.insert(t, x),
            None => self.expires.remove(&t),
        };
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
/// from the records, `Records`; one written over is here, one revoked in `cut`). Persistent: a
/// clone is a pointer copy per map, and a write copies one path of each. A grant is a list of values
/// (`paths::Values`), the highest first; none where it gives nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edges {
    /// Target -> actor -> grant.
    by_target: NestMap<Tid, Actor, Arc<[Grant]>>,
    /// Record grants (actor, target) a write revoked, with no value written since.
    cut: Set<(Actor, Tid)>,
}

impl Edges {
    /// The value a grant write set (actor, target) to, if one is in force (a record grant in
    /// force by the record alone is not here: `get`).
    fn explicit(&self, actor: &Actor, target: &Tid) -> Option<&[Grant]> {
        self.by_target.get2(target, actor).map(|g| &**g)
    }
    /// Whether a write revoked the record grant (actor, target).
    fn is_cut(&self, actor: &Actor, target: &Tid) -> bool {
        self.cut.contains(&(*actor, *target))
    }
    /// Whether `target`'s record grant, `actor`'s, is in force by the record alone.
    fn by_record(&self, actor: &Actor, target: &Tid) -> bool {
        self.explicit(actor, target).is_none() && !self.is_cut(actor, target)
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
        } else if self.explicit(&actor, &target) != Some(grant) {
            self.by_target.insert(target, actor, grant.into());
        }
    }
    /// Written edges on `target`, by actor.
    fn actors(&self, target: &Tid) -> impl Iterator<Item = (&Actor, &[Grant])> {
        self.by_target.get(target).into_iter().flatten().map(|(a, g)| (a, &**g))
    }
}

/// A grant state read with the records: now, or as it was (a clone with what changed since set back).
#[derive(Clone, Debug)]
pub struct EdgesAt<'a> {
    records: &'a Records,
    edges: Edges,
}

impl<'a> EdgesAt<'a> {
    pub fn new(records: &'a Records, edges: &Edges) -> EdgesAt<'a> {
        EdgesAt { records, edges: edges.clone() }
    }
    pub fn set(&mut self, actor: Actor, target: Tid, grant: &[Grant]) {
        self.edges.set(self.records, actor, target, grant);
    }
    /// The grant's highest value.
    pub fn get(&self, actor: &Actor, target: &Tid) -> Option<&Grant> {
        self.edges.get(self.records, actor, target).first()
    }
    /// Edges on `target`, by actor: each value of a grant by itself.
    pub fn actors<'s>(&'s self, target: &'s Tid) -> impl Iterator<Item = (&'s Actor, &'s Grant)> + 's {
        let record = self.records.mint_admin.get(target).filter(|a| self.edges.by_record(a, target)).map(|a| (a, RECORD));
        self.edges.actors(target).chain(record).flat_map(|(m, g)| g.iter().map(move |g| (m, g)))
    }
}

/// Authority queries over a grant state, with actors open at `ts`.
pub(crate) struct View<'a> {
    records: &'a Records,
    grants: &'a EdgesAt<'a>,
    ts: Ts,
    /// The wall ms at which every record looked at so far leaves its actor as at `ts`, open or closed.
    holds: std::cell::Cell<(u64, u64)>,
}

/// The wall ms an answer holds over, on the grants it was read from.
pub type Times = std::ops::Range<u64>;

impl<'a> View<'a> {
    pub fn at(grants: &'a EdgesAt<'a>, ts: Ts) -> View<'a> {
        View { records: grants.records, grants, ts, holds: (0, u64::MAX).into() }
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

    /// The grants on `target` whose actor its record leaves open, each value by itself.
    fn open_actors<'s>(&'s self, target: &'s Tid) -> impl Iterator<Item = (&'s Actor, &'s Grant)> + 's {
        self.grants.actors(target).filter(|(m, _)| self.is_open(m))
    }

    /// Every actor's effective role on `y` (spec/permissions.md §1.7 Effective role): the widest paths, searched backward
    /// from `y`; and the times that holds over, while no grant on a thing it reaches changes. `lets`: only over grants that
    /// let grant, so the highest role at which a path gives may-grant (§2.3 Path's may-grant). `without`: as if that grant
    /// were not.
    pub fn roles_to(&self, y: &Tid, lets: bool, without: Option<&(Actor, Tid)>) -> (BTreeMap<Actor, Role>, Times) {
        let mut best: BTreeMap<_, Role> = BTreeMap::from([(Actor::Thing(*y), Role::Admin)]);
        let mut stack = vec![*y];
        while let Some(t) = stack.pop() {
            let Some(&level) = best.get(&Actor::Thing(t)) else { continue };
            for (z, g) in self.open_actors(&t).filter(|(z, g)| (!lets || g.lets_grant()) && without != Some(&(**z, t))) {
                let v = level.min(g.role);
                if best.get(z).is_none_or(|&b| v > b) {
                    best.insert(*z, v);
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
    pub fn ways_to(&self, y: &Tid, need: Need) -> (Ways, Times) {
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
            let lets = matches!(need, Need::MayGrant(_));
            // a key actor signs as a thing it holds a grant on: a way starts at that thing
            for m in self.open_actors(&t).filter(|(_, g)| g.role >= role && (!lets || g.lets_grant())).filter_map(|x| x.0.thing()) {
                if !settled.contains(&m) {
                    met += 1;
                    queue.insert((len + 1, marks + u32::from(up.contains(&m)), met), (m, Some(t)));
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
