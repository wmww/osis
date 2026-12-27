//! The role timeline (spec/validity.md §1): the settled walk along stated paths
//! (`paths::Paths`) over what a node holds, read per actor. The walk answers per grant (its
//! applied writes, its value before a key); this layer keeps the grant state those histories
//! end in and answers what is asked across grants: effective roles (spec/permissions.md §1.7 Effective role), rosters, tenures,
//! the default path, at the end or just before a key.
//!
//! The node gives it the held commits as the walk's input (`HeldSet`), naming what moved since
//! the last update; any order of updates reads as the walk from scratch over what is held.

use crate::graph::{Edges, EdgesAt, Need, Records, View, RECORD_GRANT};
use crate::paths::{self, Key, MemStore, Paths, Status, Store, Way};
use crate::types::{Grant, GrantOp, Point, RoleCommit, WriteId, takes_down};
use osis_base::{record_chain, ChainStep, CommitId, CreationRecord, Actor, Role, KeyActorId, Tid, Ts, Time};
use osis_base::flat::{Map, Set, SetMap};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A held commit as the walk reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub id: CommitId,
    pub ts: Ts,
    /// The thing it is signed as, and the key that signed it.
    pub author: Tid,
    pub key: KeyActorId,
    /// Its parts but its grant writes, in the node's numbering (`WriteId(id, index)`): a delta, or
    /// `PartKind::None` where nothing is read.
    pub parts: Vec<paths::Part>,
    /// Its grant writes, where it has any that count: op k is `WriteId(id, k)` in this layer's
    /// queries, along the path the commit states for its target, the frontier naming commits
    /// whole.
    pub role: Option<Arc<RoleCommit>>,
    /// The held snapshots' deltas carrying copies of its writes (spec/validity.md §2.6
    /// Copies). A snapshot's own part lists the commits it carries among those held
    /// (`DeltaClass::Snapshot`): the two say the same of every pair held.
    pub carriers: Vec<WriteId>,
}

impl Held {
    /// Its parts but its grant writes, as the walk's input.
    pub fn deltas(self) -> paths::Commit {
        paths::Commit { id: self.id, ts: self.ts, author: self.author, key: self.key, parts: self.parts }
    }

    /// Its parts and its grant writes as the walk's input: op k is part `parts.len() + k`, along
    /// the path the commit states for its target, the frontier naming commits whole.
    pub fn commit(&self) -> paths::Commit {
        let mut parts = self.parts.clone();
        if let Some(r) = &self.role {
            let list = r.frontier.as_ref().map(|f| (**f).clone());
            parts.extend(r.ops.iter().map(|o| paths::Part { on: o.target, path: r.path_to(&o.target).to_vec(), direct: r.direct, kind: paths::PartKind::Grant(paths::GrantWrite { actor: o.actor, value: o.grant, frontier: list.clone() }) }));
        }
        paths::Commit { id: self.id, ts: self.ts, author: self.author, key: self.key, parts }
    }
}

/// What the node holds that the walk reads. Applied, verified commits only (pending ones are
/// not held, spec/commits.md §4).
pub trait HeldSet {
    /// The `created.0` record of `thing`, if held.
    fn created(&self, thing: &Tid) -> Option<CreationRecord>;
    /// The held commits signed as `author`: asked when its record goes.
    fn signed_as(&self, author: &Tid) -> Vec<CommitId>;
    /// Held commit `id` as the walk reads it; `None` where it is not held or nothing of it is
    /// read.
    fn commit(&self, id: &CommitId) -> Option<Held>;
}

/// When a query is evaluated: the grant state just before `point` (`None`: after every held
/// write) with grants alive at `ts` (`None`: the end of time, where every `until` has passed).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct At {
    pub point: Option<Point>,
    pub ts: Option<Ts>,
}

impl At {
    /// Just before the write at `p`, as its author's authority is judged.
    pub fn before(p: Point) -> At {
        At { point: Some(p), ts: Some(p.ts) }
    }
    /// The current state, grants alive at `ts`.
    pub fn now(ts: Ts) -> At {
        At { point: None, ts: Some(ts) }
    }
    /// The current state at the end of time: only grants without `until` count.
    pub const END: At = At { point: None, ts: None };
    /// The current state as keys see it (spec/keys.md §4 Reading actors): every `until` disregarded, a
    /// removal's retain value (`until` 0, spec/permissions.md §2.2) counting as no grant.
    pub const KEYS: At = At { point: None, ts: Some(Ts::ZERO) };
}

/// The key just before every part of the commit at `p`.
pub fn key_of(p: Point) -> Key {
    Key { ts: p.ts, author: p.node, commit: p.commit, part: 0 }
}

/// The point of the commit holding the part at `k`.
pub fn point_of(k: Key) -> Point {
    Point { ts: k.ts, node: k.author, commit: k.commit }
}

/// What an update changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changed {
    /// What the walk reports (`paths::Changed`).
    pub walk: paths::Changed,
    /// Things whose record came or went: their record grant with it.
    pub created: BTreeSet<Tid>,
    /// The held deltas whose verdict may have moved (`Paths::reached`).
    pub reached: BTreeSet<WriteId>,
    /// The grant writes (commit, op) that are new or whose status changed.
    pub ops: BTreeSet<WriteId>,
    /// Of `ops`, those the walk applied before the update.
    pub was_applied: BTreeSet<WriteId>,
    /// The commits given that were not held before.
    pub fresh: BTreeSet<CommitId>,
    /// The things whose held grant writes (`Timeline::held_on`) changed.
    pub held: BTreeSet<Tid>,
    /// The things the timeline came to know or know no more (`Timeline::knows`).
    pub known: BTreeSet<Tid>,
}

impl Changed {
    /// The grants (actor, target) whose value at some key changed, a record grant that came or went
    /// aside (`created`).
    pub fn grants(&self) -> impl Iterator<Item = (Actor, Tid)> + '_ {
        self.walk.grants.keys().copied()
    }
}

/// The timeline over a held set.
#[derive(Clone)]
pub struct Timeline<S: Store = MemStore> {
    paths: Paths<S>,
    records: Records,
    /// The grants after every applied write.
    now: Edges,
    /// The applied writes on grants in key order, each with its grant (actor, target).
    log: Map<Key, (Actor, Tid)>,
    /// Per target, the actors whose grant on it a held grant write sets, applied or not (never taken
    /// out).
    into: SetMap<Tid, Actor>,
    /// Per thing whose record is not held, the held commits with a path member whose record
    /// chain stops at it: given again when the record comes (their hops read the chain).
    waiting: SetMap<Tid, CommitId>,
    /// The held commits with grant writes, as given: each with its other parts, which its ops
    /// are numbered after in the walk.
    roles: Map<CommitId, (Arc<RoleCommit>, Arc<Vec<paths::Part>>)>,
    /// Per target, the held commits with a grant write on it.
    on: SetMap<Tid, CommitId>,
    /// Per (target, actor), the held commits with a grant write of it.
    on_by: SetMap<(Tid, Actor), CommitId>,
    /// The trust set as given (`set_trust`): grant writes (commit, op), held or not yet.
    trusted: Set<WriteId>,
    /// The things a grant write held at some point named as its actor (never taken out: a
    /// superset of those held now).
    actors: Set<Actor>,
}

impl Default for Timeline<MemStore> {
    fn default() -> Self {
        Timeline::new(BTreeSet::new())
    }
}

impl Timeline<MemStore> {
    /// Nothing held, under `trust`.
    pub fn new(trust: BTreeSet<WriteId>) -> Timeline {
        Timeline::with_store(trust, MemStore::default())
    }
}

impl<S: Store> Timeline<S> {
    pub fn with_store(trust: BTreeSet<WriteId>, store: S) -> Timeline<S> {
        Timeline { paths: Paths::with_store(&BTreeMap::new(), BTreeSet::new(), store), records: Records::default(), now: Edges::default(), log: Map::new(), into: SetMap::default(), waiting: SetMap::default(), roles: Map::new(), on: SetMap::default(), on_by: SetMap::default(), trusted: trust.iter().copied().collect(), actors: Set::new() }
    }

    /// The walk.
    pub fn paths(&self) -> &Paths<S> {
        &self.paths
    }

    pub fn records(&self) -> &Records {
        &self.records
    }

    /// Brings the timeline up to what `held` holds: `commits` names every commit whose reading
    /// (`HeldSet::commit`) may have changed since the last update, held or not, `things` every
    /// thing whose record came or went. A commit read as it was is not taken again (one with
    /// grant writes would have its component walked again from its key), so the update reports
    /// what moved, never what was touched.
    pub fn update(&mut self, held: &dyn HeldSet, commits: &BTreeSet<CommitId>, things: &BTreeSet<Tid>) -> Changed {
        let mut out = Changed::default();
        let (mut came, mut went) = (Vec::new(), Vec::new());
        // each record's `expires`: its thing closes there (spec/permissions.md §1.5 Close)
        let mut expiries: Vec<(Tid, Option<Time>)> = Vec::new();
        let was: BTreeMap<Tid, bool> = things.iter().map(|t| (*t, self.knows(t))).collect();
        let mut again: BTreeSet<CommitId> = commits.clone();
        // given again whatever their reading: a record their shape reads moved
        let mut forced: BTreeSet<CommitId> = BTreeSet::new();
        for t in things {
            match (held.created(t).filter(|r| r.tid() == *t), self.records.link(t)) {
                (Some(rec), None) => {
                    self.records.insert(*t, &rec);
                    out.created.insert(*t);
                    came.push((*t, rec.actor()));
                    expiries.push((*t, rec.expires.map(Time)));
                    forced.extend(self.waiting.remove_key(t));
                }
                (None, Some(_)) => {
                    // a part whose hops read the record grant (a mint admin's, or the record's
                    // key's) loses it: given again
                    if let Some(h) = self.records.actor(t) {
                        forced.extend(self.paths.through(&h, t));
                        went.push((*t, h));
                    }
                    // a commit signed as a thing whose record is not held gives nothing
                    forced.extend(held.signed_as(t));
                    self.records.remove(t);
                    out.created.insert(*t);
                    expiries.push((*t, None));
                }
                _ => {}
            }
        }
        again.extend(forced.iter().copied());
        let held_on_before: BTreeSet<Tid> = again.iter().filter_map(|c| self.roles.get(c)).flat_map(|(r, _)| r.ops.iter().map(|o| o.target)).collect();
        let mut gone = Vec::new();
        let mut given = Vec::new();
        // per commit read again or gone, the held snapshots carrying it now
        let mut carriers: BTreeMap<CommitId, Vec<WriteId>> = BTreeMap::new();
        let held_before: BTreeSet<CommitId> = again.iter().filter(|c| self.paths.holds(c)).copied().collect();
        for id in &again {
            let now = held.commit(id);
            let was = self.roles.get(id);
            if let (Some(h), Some((role, parts))) = (&now, was)
                && h.role.as_ref().is_some_and(|r| Arc::ptr_eq(r, role) || r == role)
                && h.parts == **parts
                && !forced.contains(id)
            {
                continue;
            }
            if let Some((role, _)) = self.roles.remove(id) {
                for o in &role.ops {
                    out.held.insert(o.target);
                    self.on.remove(&o.target, id);
                    self.on_by.remove(&(o.target, o.actor), id);
                }
            }
            match now {
                // signed as a thing whose record is not held: nothing of it is read until that
                // record comes
                Some(h) if self.records.link(&h.author).is_none() => {
                    self.waiting.insert(h.author, *id);
                    carriers.insert(*id, Vec::new());
                    gone.push(*id);
                }
                Some(h) => {
                    if !held_before.contains(id) {
                        out.fresh.insert(*id);
                    }
                    let c = h.commit();
                    // read as it was (a touch that moved nothing the walk reads): not taken again
                    if h.role.is_none() && !forced.contains(id) && self.paths.reads(&c, &h.carriers) {
                        continue;
                    }
                    carriers.insert(*id, h.carriers.clone());
                    self.await_records(&c);
                    if let Some(role) = h.role {
                        for o in &role.ops {
                            out.held.insert(o.target);
                            self.on.insert(o.target, h.id);
                            self.into.insert(o.target, o.actor);
                            self.on_by.insert((o.target, o.actor), h.id);
                            self.actors.insert(o.actor);
                        }
                        self.roles.insert(h.id, (role, Arc::new(h.parts)));
                    }
                    given.push(c);
                }
                None => {
                    carriers.insert(*id, Vec::new());
                    gone.push(*id);
                }
            }
        }
        // known by a record or a held grant write: a thing whose grant writes changed was known
        // before by those or by its record, which only `things` move
        out.known = was.iter().filter(|(t, w)| self.knows(t) != **w).map(|(t, _)| *t).collect();
        for t in &out.held {
            if !was.contains_key(t) && self.records.link(t).is_none() && self.on.contains_key(t) != held_on_before.contains(t) {
                out.known.insert(*t);
            }
        }
        if came.is_empty() && went.is_empty() && gone.is_empty() && given.is_empty() {
            return out;
        }
        let went_things: Vec<Tid> = went.iter().map(|x| x.0).collect();
        osis_base::costs::count("timeline: commits given", given.len() as u64);
        out.walk = self.paths.sync(&came, &went_things, &gone, &given, &carriers);
        if !expiries.is_empty() {
            let more = self.paths.expiries(&expiries);
            out.walk.add(more);
        }
        // a trusted write that came or went: the walk's trust set names it by its part
        let named = |c: &CommitId| self.trusted.range(WriteId(*c, 0)..=WriteId(*c, u32::MAX)).next().is_some();
        if given.iter().map(|c| &c.id).chain(&gone).any(named) {
            let trust: BTreeSet<WriteId> = self.trusted.iter().filter_map(|w| self.part_of(w)).collect();
            if !trust.iter().eq(self.paths.trust().iter()) {
                let more = self.paths.set_trust(trust);
                out.walk.add(more);
            }
        }
        // a record grant that came or went does so from the start
        for (t, h) in came.iter().chain(&went) {
            let last = self.paths.last(h, t).map(|(_, w)| w.value);
            let value = self.closed_value(h, last.unwrap_or(self.records.is_record_grant(h, t).then_some(RECORD_GRANT)), None);
            self.now.set(&self.records, *h, *t, value);
        }
        self.follow(&mut out);
        out
    }

    /// Whether the timeline holds commit `id` as `held` reads it now: an update naming it would
    /// take nothing (checks that no input of a reading moved unnamed).
    pub fn reads_now(&self, held: &dyn HeldSet, id: &CommitId) -> bool {
        match held.commit(id) {
            None => !self.paths.holds(id) && !self.roles.contains_key(id),
            Some(h) if self.records.link(&h.author).is_none() => self.waiting.contains(&h.author, id),
            Some(h) => match self.roles.get(id) {
                Some((role, parts)) => h.role.as_ref().is_some_and(|r| r == role) && h.parts == **parts,
                None => h.role.is_none() && self.paths.reads(&h.commit(), &h.carriers),
            },
        }
    }

    /// Replaces the trust set (spec/validity.md §5.1 Trust set): grant writes (commit, op).
    pub fn set_trust(&mut self, trust: &BTreeSet<WriteId>) -> Changed {
        self.trusted = trust.iter().copied().collect();
        let trust = trust.iter().filter_map(|w| self.part_of(w)).collect();
        let mut out = Changed { walk: self.paths.set_trust(trust), ..Changed::default() };
        self.follow(&mut out);
        out
    }

    /// A timeline holding nothing under this one's trust set (tests: a from-scratch evaluation).
    pub fn emptied(&self) -> Timeline {
        Timeline::new(self.trusted.iter().copied().collect())
    }

    /// The trust set as last set, held or not.
    pub fn trusted(&self) -> BTreeSet<WriteId> {
        self.trusted.iter().copied().collect()
    }

    /// The held trusted grant writes.
    pub fn trust(&self) -> BTreeSet<WriteId> {
        self.paths.trust().iter().filter_map(|w| self.op_of(w)).collect()
    }

    /// The held lowerings whose trust would change the reading (`Paths::forks`).
    pub fn forks(&mut self) -> BTreeSet<WriteId> {
        self.paths.forks().iter().filter_map(|w| self.op_of(w)).collect()
    }

    /// Notes under the first thing with no held record up each member's chain that `c` is to be
    /// given again when it comes.
    fn await_records(&mut self, c: &paths::Commit) {
        for p in &c.parts {
            if matches!(p.kind, paths::PartKind::None) {
                continue;
            }
            for m in p.path.iter().chain([&p.on]) {
                if let ChainStep::Unknown(t) = record_chain(*m, |t| self.records.link(t)).end() {
                    self.waiting.insert(t, c.id);
                }
            }
        }
    }

    /// Brings the grant state and the log to the walk after an update reporting `out.walk`, and
    /// fills what it reaches.
    fn follow(&mut self, out: &mut Changed) {
        for ((h, t), k) in &out.walk.grants {
            let stale: Vec<Key> = self.log.range(*k..).filter(|(_, e)| **e == (*h, *t)).map(|(k, _)| *k).collect();
            for k in stale {
                self.log.remove(&k);
            }
            for (key, _) in self.paths.history(h, t).into_iter().filter(|(key, _)| key >= k) {
                self.log.insert(key, (*h, *t));
            }
            let last = self.paths.last(h, t).map(|(_, w)| w.value);
            let value = last.unwrap_or(self.records.is_record_grant(h, t).then_some(RECORD_GRANT));
            let value = self.closed_value(h, value, None);
            self.now.set(&self.records, *h, *t, value);
        }
        out.reached = self.paths.reached(&out.walk);
        out.ops = out.walk.parts.iter().filter_map(|w| self.op_of(w)).collect();
        out.was_applied = out.walk.was_applied.iter().filter_map(|w| self.op_of(w)).collect();
    }

    /// The walk's ID of grant write `w` (commit, op).
    fn part_of(&self, w: &WriteId) -> Option<WriteId> {
        let (_, parts) = self.roles.get(&w.0)?;
        Some(WriteId(w.0, u32::try_from(parts.len()).ok()?.checked_add(w.1)?))
    }

    /// The grant write (commit, op) the walk's part `w` is, if one.
    fn op_of(&self, w: &WriteId) -> Option<WriteId> {
        let (_, parts) = self.roles.get(&w.0)?;
        Some(WriteId(w.0, w.1.checked_sub(u32::try_from(parts.len()).ok()?)?))
    }

    // ---- grant writes, each (commit, op) ----

    /// The held commit `id` with grant writes.
    pub fn role_commit(&self, id: &CommitId) -> Option<&Arc<RoleCommit>> {
        self.roles.get(id).map(|x| &x.0)
    }

    /// A grant write held here: its author, actor and target.
    pub fn grant_op(&self, w: &WriteId) -> Option<(Tid, Actor, Tid)> {
        let c = self.role_commit(&w.0)?;
        let op = c.ops.get(usize::try_from(w.1).ok()?)?;
        Some((c.author, op.actor, op.target))
    }

    /// The grant writes held on `t`, applied or not, each with its ID, commit and op.
    pub fn held_on<'t>(&'t self, t: &'t Tid) -> impl Iterator<Item = (WriteId, &'t RoleCommit, &'t GrantOp)> + 't {
        self.on.get(t).into_iter().flatten().filter_map(|id| self.roles.get(id)).flat_map(move |(c, _)| (0u32..).zip(&c.ops).filter(move |(_, o)| o.target == *t).map(move |(k, o)| (WriteId(c.id, k), &**c, o)))
    }

    /// `held_on` of `t` by value.
    pub fn held_on_owned(&self, t: Tid) -> impl Iterator<Item = (WriteId, &RoleCommit, &GrantOp)> + '_ {
        self.on.get(&t).into_iter().flatten().filter_map(|id| self.roles.get(id)).flat_map(move |(c, _)| (0u32..).zip(&c.ops).filter(move |(_, o)| o.target == t).map(move |(k, o)| (WriteId(c.id, k), &**c, o)))
    }

    /// The grant writes held on `t` of actor `h`, applied or not: `held_on` of them alone.
    pub fn held_on_by(&self, t: Tid, h: Actor) -> impl Iterator<Item = (WriteId, &RoleCommit, &GrantOp)> + '_ {
        self.on_by.get(&(t, h)).into_iter().flatten().filter_map(|id| self.roles.get(id)).flat_map(move |(c, _)| (0u32..).zip(&c.ops).filter(move |(_, o)| o.target == t && o.actor == h).map(move |(k, o)| (WriteId(c.id, k), &**c, o)))
    }

    /// The actors a held grant write on `t` ever named (a superset of those granted now).
    pub fn actors_into(&self, t: &Tid) -> impl Iterator<Item = &Actor> + '_ {
        self.into.get(t).into_iter().flatten()
    }

    /// The grant writes applied on `t`, each with its commit and op.
    pub fn applied_on<'t>(&'t self, t: &'t Tid) -> impl Iterator<Item = (&'t RoleCommit, &'t GrantOp)> + 't {
        self.held_on(t).filter(|(w, _, _)| self.is_applied(w)).map(|(_, c, o)| (c, o))
    }

    /// What the settled walk did with held grant write `w`.
    pub fn status(&self, w: &WriteId) -> Option<Status> {
        self.paths.status(&self.part_of(w)?)
    }

    /// Whether held grant write `w` could have applied (spec/validity.md §1.9).
    pub fn could(&self, w: &WriteId) -> bool {
        self.part_of(w).is_some_and(|p| self.paths.could(&p))
    }

    /// `Paths::takes`, of a commit held or not.
    pub fn takes(&self, c: &Held, carried: &BTreeMap<Tid, Actor>) -> Result<(), BTreeSet<(Actor, Tid)>> {
        self.paths.takes(&c.commit(), carried)
    }

    /// The actors a grant write on `t` that could have applied puts a grant of: whom `t` reaches by its roster
    /// (spec/sync-judgement.md §2 Reach).
    pub fn ever_granted<'t>(&'t self, t: &'t Tid) -> impl Iterator<Item = Actor> + 't {
        self.held_on(t).filter(|(w, _, o)| o.grant.is_some() && self.could(w)).map(|x| x.2.actor)
    }

    /// Whether a held grant write on `t` that could have applied names `actor`.
    pub fn once_named(&self, t: &Tid, actor: &Actor) -> bool {
        self.held_on_by(*t, *actor).any(|(w, _, _)| self.could(&w))
    }

    /// Whether the settled walk applies `w`.
    pub fn is_applied(&self, w: &WriteId) -> bool {
        matches!(self.status(w), Some(Status::Applied | Status::MayGrant))
    }

    /// Held grant write `w`'s span (notes/write-path.md §1 L3): when its own path stops giving
    /// admin, `Nothing` where the settled walk does not apply it.
    pub fn span(&self, w: &WriteId) -> paths::Span {
        self.part_of(w).map_or(paths::Span::Nothing, |p| self.paths.span(&p))
    }

    /// How the settled walk applies `w`.
    pub fn way(&self, w: &WriteId) -> Option<Way> {
        self.paths.way(&self.part_of(w)?)
    }

    /// The commits holding the seeds held grant write `w` would have were it trusted
    /// (spec/validity.md §5.1 Seeds): what Sides' held first reads.
    pub fn seed_commits(&mut self, w: &WriteId) -> BTreeSet<CommitId> {
        match self.part_of(w) {
            Some(p) => self.paths.seed_commits(&p),
            None => BTreeSet::new(),
        }
    }

    /// The held lowerings of another actor's grant that a grant-class part of one of `commits`
    /// seeds (spec/validity.md §5.1 Seeds), as grant writes: what Sides' held first reads.
    pub fn seeded_by(&self, commits: &BTreeSet<CommitId>) -> BTreeSet<WriteId> {
        self.paths.seeded_by(commits).iter().filter_map(|w| self.op_of(w)).collect()
    }

    /// The held lowerings that cannot stand beside held lowering `r` (spec/validity.md §5.2), as
    /// grant writes.
    pub fn cannot_stand_beside(&mut self, r: &WriteId) -> BTreeSet<WriteId> {
        let Some(r) = self.part_of(r) else { return BTreeSet::new() };
        self.paths.cannot_stand_beside(&r).iter().filter_map(|w| self.op_of(w)).collect()
    }

    /// `Paths::contested_of`, as grant writes.
    pub fn contested_of(&self, commits: &BTreeSet<CommitId>) -> BTreeSet<WriteId> {
        self.paths.contested_of(commits).iter().filter_map(|w| self.op_of(w)).collect()
    }

    /// `Paths::trust_matters`, of grant write `op`.
    pub fn trust_matters(&mut self, op: &WriteId) -> bool {
        self.part_of(op).is_some_and(|r| self.paths.trust_matters(&r))
    }

    /// `Paths::countered`, of grant write `op`.
    pub fn countered(&mut self, op: &WriteId) -> bool {
        self.part_of(op).is_some_and(|r| self.paths.countered(&r))
    }

    /// `Paths::deciding`, of grant writes `ops`.
    pub fn deciding(&mut self, ops: &BTreeSet<WriteId>) -> BTreeSet<WriteId> {
        let parts: BTreeSet<WriteId> = ops.iter().filter_map(|w| self.part_of(w)).collect();
        self.paths.deciding(&parts).iter().filter_map(|w| self.op_of(w)).collect()
    }

    /// Whether held role commit `id`, its closing parts `closes`, is an end (spec/commits.md §2 Basis).
    pub fn is_end(&self, id: &CommitId, closes: &[u32]) -> bool {
        !closes.is_empty() || self.end_ops(id).next().is_some()
    }

    /// The grant writes of held commit `id` that make it an end.
    fn end_ops(&self, id: &CommitId) -> impl Iterator<Item = (WriteId, &GrantOp)> {
        let ops = self.role_commit(id).map_or(&[][..], |c| &c.ops);
        let id = *id;
        (0u32..).zip(ops).map(move |(k, o)| (WriteId(id, k), o)).filter(|(w, _)| self.part_of(w).is_some_and(|p| self.paths.end(&p)))
    }

    /// Whether held commit `id`'s ends stand, its closing parts `closes` (spec/commits.md §2 Basis): each
    /// applies, or applies nothing only because the grant gave no more than it leaves already. One the
    /// walk drops or refuses does not stand.
    pub fn stands(&self, id: &CommitId, closes: &[u32]) -> bool {
        self.end_ops(id).all(|(w, o)| self.end_stands(&w, o)) && closes.iter().all(|i| self.paths.status(&WriteId(*id, *i)) == Some(Status::Applied))
    }

    fn end_stands(&self, w: &WriteId, op: &GrantOp) -> bool {
        let Some((p, k)) = self.part_of(w).and_then(|p| Some((p, self.paths.key(&p)?))) else { return false };
        let had: Vec<Grant> = self.had(&op.actor, &op.target, &k).collect();
        self.is_applied(w) || !had.iter().any(|v| takes_down(op.grant.as_ref(), Some(v))) || self.status(w) != Some(Status::Dropped) && had.into_iter().any(|v| self.paths.would_apply(&p, Some(v)))
    }

    /// Whether each of `hops` gives a role just before `at`.
    pub fn gave_along(&self, hops: &[(Actor, Tid)], at: &Key) -> bool {
        self.all_give(hops, at, |_| true)
    }

    /// Whether each of `hops` gives admin just before `at`.
    pub fn admin_along(&self, hops: &[(Actor, Tid)], at: &Key) -> bool {
        self.all_give(hops, at, |v| v.role == Role::Admin)
    }

    fn all_give(&self, hops: &[(Actor, Tid)], at: &Key, gives: impl Fn(&Grant) -> bool) -> bool {
        hops.iter().all(|(h, t)| {
            let v = match self.paths.last_before(h, t, at) {
                Some((_, a)) => a.value,
                None => self.records.is_record_grant(h, t).then_some(RECORD_GRANT),
            };
            self.closed_value(h, v, Some((at, at.ts))).is_some_and(|v| v.alive_at(Some(at.ts)) && gives(&v))
        })
    }

    /// Whether the header of commit `c`'s removal of `actor` on `target` says retain (spec/keys.md §13 Retain); none
    /// for a finalize, which says what the grant's `retain` does.
    fn retains(&self, c: &CommitId, actor: &Actor, target: &Tid) -> Option<bool> {
        let (i, op) = (0u32..).zip(&self.role_commit(c)?.ops).find(|(_, o)| o.actor == *actor && o.target == *target)?;
        (self.paths.way(&self.part_of(&WriteId(*c, i))?) != Some(Way::Finalize)).then_some(op.retain)
    }

    /// The values the grant of `actor` on `target` had before key `k`.
    fn had(&self, actor: &Actor, target: &Tid, k: &Key) -> impl Iterator<Item = Grant> {
        let record = self.records.is_record_grant(actor, target).then_some(RECORD_GRANT);
        let k = *k;
        self.paths.history(actor, target).into_iter().filter(move |(at, _)| *at < k).filter_map(|(_, v)| v).chain(record)
    }

    /// Applied grant write `w`: what it found on its grant.
    pub fn applied(&self, w: &WriteId) -> Option<paths::Applied> {
        self.paths.applied(&self.part_of(w)?).map(|x| x.1)
    }

    /// Every held grant write the settled walk applies, with its commit's point.
    pub fn applied_writes(&self) -> BTreeMap<WriteId, Point> {
        self.ops().filter(|(w, _)| self.is_applied(w)).collect()
    }

    /// Every held grant write in the drop set, with the point of the lowering whose drops hold it
    /// (a trusted write's seed: its own point).
    pub fn dropped_writes(&self) -> BTreeMap<WriteId, Point> {
        let by = |w: &WriteId| self.part_of(w).and_then(|p| self.paths.dropped_by(&p)).and_then(|d| self.paths.key(&d)).map(point_of);
        self.ops().filter(|(w, _)| self.status(w) == Some(Status::Dropped)).map(|(w, p)| (w, by(&w).unwrap_or(p))).collect()
    }

    /// The lowering whose drops hold grant write `w`, none where none does.
    pub fn dropped_by(&self, w: &WriteId) -> Option<CommitId> {
        self.part_of(w).and_then(|p| self.paths.dropped_by(&p)).map(|d| d.0)
    }

    /// Every held grant write with its commit's point.
    fn ops(&self) -> impl Iterator<Item = (WriteId, Point)> + '_ {
        self.roles.values().flat_map(|(c, _)| (0u32..).zip(&c.ops).map(move |(k, _)| (WriteId(c.id, k), c.point())))
    }

    /// The commit of the grant write in force on (`actor`, `target`): the last applied one, when
    /// it set a value (spec/permissions.md §2.1: the next grant write resets the entry it created).
    pub fn in_force(&self, actor: &Actor, target: &Tid) -> Option<CommitId> {
        self.paths.last(actor, target).filter(|(_, a)| a.value.is_some()).map(|(w, _)| w.0)
    }

    /// The verdict part `ix` of `h` (`Held::deltas`) has over what is held, whether `h` is held
    /// or not (`Paths::judge`).
    pub fn judge(&self, h: &paths::Commit, ix: u32) -> Option<paths::Content> {
        self.paths.judge(h, ix)
    }


    /// Whether a held grant write names `t` as its actor.
    pub fn holds_grant(&self, t: &Actor) -> bool {
        self.actors.contains(t)
    }

    /// Whether a thing's record or a grant write on it is held.
    pub fn knows(&self, t: &Tid) -> bool {
        self.records.link(t).is_some() || self.on.contains_key(t)
    }

    /// Every thing with a held record or grant write on it, in tid order.
    pub fn things(&self) -> BTreeSet<Tid> {
        self.records.things().copied().chain(self.on.keys().copied()).collect()
    }

    /// Whether (`actor`, `target`) as restored (spec/validity.md §1.1) gives or lets grant more than its value
    /// now: a self-removal, a finalize or a may-grant grant lowered it with no explicit write
    /// since. An expiry by `until` is read from the grant itself.
    pub fn lowered_unaudited(&self, actor: &Actor, target: &Tid) -> bool {
        let v = self.now.get(&self.records, actor, target);
        let (role, grant) = (v.map(|v| v.role), v.filter(|v| v.lets_grant()).map(|v| v.role));
        let (r, g) = self.paths.restored(actor, target);
        r > role || g > grant
    }

    /// Whether an explicit write of `new` on (`actor`, `target`) at `ts`, after every held
    /// write, takes the grant down (spec/validity.md §1.1): the grant as restored gives or lets grant more.
    pub fn audits(&self, actor: &Actor, target: &Tid, new: Option<Grant>, ts: Ts) -> bool {
        let role = new.filter(|v| v.alive_at(Some(ts))).map(|v| v.role);
        let grant = role.filter(|r| *r == Role::Admin || new.is_some_and(|v| v.may_grant));
        let (r, g) = self.paths.restored(actor, target);
        role < r || grant < g
    }

    // ---- the grant state ----

    /// The grant state just before `point` (`None`: after every applied write).
    pub fn edges_at(&self, point: Option<Point>) -> EdgesAt<'_> {
        let mut e = EdgesAt::new(&self.records, &self.now);
        let Some(p) = point else { return e };
        let k = key_of(p);
        let at = Some((&k, k.ts));
        let mut seen = BTreeSet::new();
        for (_, (h, t)) in self.log.range(k..) {
            if seen.insert((*h, *t)) {
                e.set(*h, *t, self.closed_value(h, self.paths.value_before(h, t, &k), at));
            }
        }
        // a thing a closing part closes after `k` held its grants there (spec/permissions.md §1.5 Close): only one
        // stamped at `k`'s ts or later can be
        for (g, ts) in self.paths.closed_from(k.ts) {
            if self.paths.closed_by_part(&g, at) {
                continue;
            }
            for t in ts {
                let g = Actor::Thing(g);
                e.set(g, t, self.closed_value(&g, self.paths.value_before(&g, &t, &k), at));
            }
        }
        // and one first made an actor after `k` held none
        for (g, ts) in self.paths.made_from(&k) {
            ts.into_iter().for_each(|t| e.set(Actor::Thing(g), t, None));
        }
        e
    }

    /// Grant value `v` of actor `h` as its making and close leave it (spec/permissions.md §1.5): none before a making
    /// of it, nor once a closing part closes it (at the end, or for a part at `at`). A record's `expires` is read where a grant
    /// is judged at a ts (`Records::closing`): the value keeps its own `until`, which the
    /// finalize duty reads.
    fn closed_value(&self, h: &Actor, v: Option<Grant>, at: Option<(&Key, Ts)>) -> Option<Grant> {
        let holds = |h: Tid| h.is_public() || self.paths.made(&h, at.map(|x| x.0)) && !self.paths.closed_by_part(&h, at);
        v.filter(|_| h.thing().is_none_or(holds))
    }

    /// The grants on `thing` of the things a closing part closed, each as it would stand but for that.
    pub fn grants_of_closed(&self, thing: &Tid) -> Vec<(Tid, Grant)> {
        let named: BTreeSet<Actor> = self.into.get(thing).into_iter().flatten().copied().chain(self.records.actor(thing)).collect();
        let shut = named.into_iter().filter_map(|h| Some((h, h.thing().filter(|m| self.paths.closed_by_part(m, None))?)));
        shut.filter_map(|(h, m)| Some((m, self.paths.last(&h, thing).map_or_else(|| self.records.is_record_grant(&h, thing).then_some(RECORD_GRANT), |x| x.1.value)?))).collect()
    }

    /// The grants at the end, each grant whose last write is a finalize (spec/permissions.md
    /// §2.3 Finalize) as it stood just before it: what an `until` passing alone ended (spec/keys.md §12).
    pub fn edges_unfinalized(&self) -> EdgesAt<'_> {
        let mut e = self.edges_at(None);
        for (t, hs) in self.into.iter() {
            for h in hs {
                if let Some((w, a)) = self.paths.last(h, t)
                    && self.paths.way(&w) == Some(Way::Finalize)
                {
                    e.set(*h, *t, self.closed_value(h, a.before, None));
                }
            }
        }
        e
    }

    /// The applied writes on the grants on `thing`, in key order: (key, actor, value).
    fn writes_on(&self, thing: &Tid) -> Vec<(Key, Actor, Option<Grant>)> {
        let mut out: Vec<(Key, Actor, Option<Grant>)> = self.into.get(thing).into_iter().flatten().flat_map(|h| self.paths.history(h, thing).into_iter().map(|(k, v)| (k, *h, v))).collect();
        out.sort_by_key(|x| x.0);
        out
    }

    /// The roster of `thing` (spec/validity.md §1.6): its grants alive at `at`.
    pub fn roster(&self, thing: &Tid, at: At) -> BTreeMap<Actor, Grant> {
        let grants = self.edges_at(at.point);
        // an actor past its record's `expires` holds nothing (spec/permissions.md §1.5 Close)
        grants.actors(thing).filter(|(m, e)| self.records.closing(m, e).alive_at(at.ts)).map(|(m, e)| (*m, *e)).collect()
    }

    /// The floor of `actor`'s grant on `thing` (spec/keys.md §8): what it says, at least that of the
    /// last grant of the path its writer stated, as that stood then. 0 where it has no grant.
    ///
    /// Invariant: an actor granted without history grants nobody more, itself under another name among
    /// them: whoever is handed the earlier keys was granted by one that could read them.
    pub fn floor(&self, actor: &Actor, thing: &Tid) -> u64 {
        let (mut floor, mut actor) = (0, *actor);
        let mut at = self.paths.last(&actor, thing);
        // each step is to a write ordered before the last
        while let Some((w, a)) = at {
            floor = floor.max(a.value.and_then(|v| v.floor).unwrap_or(0));
            let (Some(c), Some(k)) = (self.op_of(&w).and_then(|w| self.role_commit(&w.0)), self.paths.key(&w)) else { break };
            actor = match c.path_to(thing).last() {
                Some(p) => Actor::Thing(*p),
                None if c.author != *thing => Actor::Thing(c.author),
                None => Actor::Key(c.key),
            };
            at = self.paths.last_before(&actor, thing, &k);
        }
        floor
    }

    /// The grants the path rests on that `key`, signing as `author`, states to `on` along `path` marking the hops
    /// `direct` (spec/permissions.md §1.4): none where it is badly stated.
    pub fn path_hops(&self, key: osis_base::KeyActorId, author: Tid, path: &[Tid], direct: osis_base::format::PathMarks, on: Tid) -> Option<Vec<(Actor, Tid)>> {
        let s = crate::paths::path::shape(&self.records, key, author, path, direct, on, None, false);
        s.well.then_some(s.hops)
    }

    /// The actors whose grant on `thing`, alive at `ts`, gives a role below one an earlier write
    /// of it (or its record grant) gave: lowered, not ended (`ended`).
    pub fn lowered(&self, thing: &Tid, ts: Ts) -> BTreeSet<Actor> {
        let mut top: BTreeMap<Actor, Role> = self.records.actor(thing).map(|a| (a, RECORD_GRANT.role)).into_iter().collect();
        for (_, h, v) in self.writes_on(thing) {
            if let Some(e) = v {
                let r = top.entry(h).or_insert(e.role);
                *r = (*r).max(e.role);
            }
        }
        top.into_iter().filter(|(m, r)| self.now.get(&self.records, m, thing).is_some_and(|e| e.alive_at(Some(ts)) && e.role < *r)).map(|(m, _)| m).collect()
    }

    /// The actors with no grant alive on `thing` at `ts` that the walk saw one of: whether each
    /// one's grant ended saying retain (`Grant::ends_retaining`), the point of its last write
    /// (`None`: its record grant, never written) and the role the grant last gave.
    pub fn ended(&self, thing: &Tid, ts: Ts) -> BTreeMap<Actor, (bool, Option<Point>, Role)> {
        let mut out: BTreeMap<Actor, (bool, Option<Point>, Role)> = self.records.actor(thing).map(|a| (a, (RECORD_GRANT.ends_retaining(), None, RECORD_GRANT.role))).into_iter().collect();
        for (k, h, v) in self.writes_on(thing) {
            match (v, out.get_mut(&h)) {
                (Some(e), _) => {
                    out.insert(h, (e.ends_retaining(), Some(point_of(k)), e.role));
                }
                // a finalize says what the grant's `retain` does, any other removal what its header does
                (None, Some(x)) => (x.0, x.1) = (self.retains(&k.commit, &h, thing).unwrap_or(x.0), Some(point_of(k))),
                (None, None) => {}
            }
        }
        out.retain(|m, _| !self.now.get(&self.records, m, thing).is_some_and(|e| e.alive_at(Some(ts))));
        out
    }

    /// The actors whose grant on `thing` gave read and now gives less or nothing by a write, each with the point
    /// of its last write.
    pub fn fell_below_read(&self, thing: &Tid) -> BTreeMap<Actor, Point> {
        let mut read: BTreeSet<Actor> = self.records.actor(thing).into_iter().collect();
        let mut out = BTreeMap::new();
        for (k, h, v) in self.writes_on(thing) {
            if v.is_some_and(|e| e.role >= Role::Read) {
                read.insert(h);
                out.remove(&h);
            } else if read.contains(&h) {
                out.insert(h, point_of(k));
            }
        }
        out
    }

    // ---- roles ----

    /// The highest role at which a path from `actor` gives may-grant on `thing` (spec/permissions.md §2.3 Path's may-grant).
    pub fn may_grant(&self, actor: &Actor, thing: &Tid, at: At) -> Option<Role> {
        let grants = self.edges_at(at.point);
        View::at(&grants, at.ts).may_grant_from(actor).get(thing).copied()
    }

    /// Effective role (spec/permissions.md §1.7), read backward from `thing`.
    pub fn role(&self, actor: &Actor, thing: &Tid, at: At) -> Option<Role> {
        self.roles_on(thing, at).get(actor).copied()
    }

    /// Every actor's effective role on `thing` at `at`, by the widest paths into it.
    pub fn roles_on(&self, thing: &Tid, at: At) -> Arc<BTreeMap<Actor, Role>> {
        Arc::new(self.roles_on_without(thing, at, &BTreeSet::new()))
    }

    /// `roles_on` on the current grants at `ts`, and the earliest `until` the walk followed: the
    /// answer holds at any later ts before it.
    pub fn roles_on_now(&self, thing: &Tid, ts: Ts) -> (Arc<BTreeMap<Actor, Role>>, Option<Time>) {
        let grants = self.edges_at(None);
        let (r, u) = View::at(&grants, Some(ts)).roles_to(thing, &BTreeSet::new());
        (Arc::new(r), u)
    }

    /// `roles_on` over the grants not in `skip`, each named (target, actor).
    pub fn roles_on_without(&self, thing: &Tid, at: At, skip: &BTreeSet<(Tid, Actor)>) -> BTreeMap<Actor, Role> {
        let grants = self.edges_at(at.point);
        View::at(&grants, at.ts).roles_to(thing, skip).0
    }

    /// `actor`'s effective role on `thing` at `ts` over `edges_unfinalized`.
    pub fn role_unfinalized(&self, actor: &Actor, thing: &Tid, ts: Ts) -> Option<Role> {
        let grants = self.edges_unfinalized();
        View::at(&grants, Some(ts)).roles_to(thing, &BTreeSet::new()).0.get(actor).copied()
    }

    /// Every thing's way into `thing` giving `need` on the current grants at `ts`
    /// (`graph::Ways`), and the earliest `until` the search followed: the answer holds at any
    /// later ts before it, while no grant changes.
    pub fn ways_now(&self, thing: &Tid, need: Need, ts: Ts) -> (crate::graph::Ways, Option<Time>) {
        let grants = self.edges_at(None);
        View::at(&grants, Some(ts)).ways_to(thing, need)
    }

    /// `actor`'s roles over every grant the walk applied, the ended ones included: what it
    /// reached by the paths the held writes show (spec/keys.md §13 Retain: removals,
    /// finalizes and a retain value end a path; `until` is disregarded). A path may join grants
    /// that never stood at once. O(the applied writes).
    pub fn roles_ever(&self, actor: &Actor) -> BTreeMap<Tid, Role> {
        let mut ever = Edges::default();
        for (t, hs) in self.into.iter() {
            for h in hs {
                let best = self.paths.history(h, t).into_iter().filter_map(|(_, v)| v).max_by_key(|e| e.role);
                if let Some(e) = best {
                    ever.set(&self.records, *h, *t, Some(Grant { until: None, ..e }));
                }
            }
        }
        View::new(&self.records, &ever, Some(Ts::ZERO)).roles_from(actor)
    }
}
