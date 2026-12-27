//! The role timeline (spec/validity.md §1): the acts (`paths::Paths`) over what a node holds, read per actor. They
//! answer per grant (what it gives before a key); this layer keeps the grant state those histories
//! end in and answers what is asked across grants: effective roles (spec/permissions.md §1.7 Effective role), rosters, tenures,
//! the default path, at the end or just before a key.
//!
//! The node gives it the held commits as `paths`' input (`HeldSet`), naming what moved since
//! the last update; any order of updates reads as from scratch over what is held.

use crate::graph::{Edges, EdgesAt, Need, Records, View, RECORD_GRANT};
use crate::paths::{self, Forks, Key, MemStore, Moves, Paths, Side, Store, Values};
use crate::types::{Grant, GrantOp, Point, RoleCommit, WriteId};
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
    /// Its parts but its grant writes, as `paths`' input.
    pub fn deltas(self) -> paths::Commit {
        paths::Commit { id: self.id, ts: self.ts, author: self.author, key: self.key, parts: self.parts }
    }

    /// Its parts and its grant writes as `paths`' input: op k is part `parts.len() + k`, along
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
    /// An act was or is undecided with nothing trusted: what may be on some side (`Side`) may have moved.
    pub unsettled: bool,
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
        Timeline { paths: Paths::with_store(&BTreeMap::new(), trust, store), records: Records::default(), now: Edges::default(), log: Map::new(), into: SetMap::default(), waiting: SetMap::default(), roles: Map::new(), on: SetMap::default(), on_by: SetMap::default(), actors: Set::new() }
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
        let mut moved: Vec<(Tid, Option<Actor>)> = Vec::new();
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
                    moved.push((*t, Some(rec.actor())));
                    expiries.push((*t, rec.expires.map(Time)));
                    forced.extend(self.waiting.remove_key(t));
                }
                (None, Some(_)) => {
                    // a part whose hops read the record grant (a mint admin's, or the record's
                    // key's) loses it: given again
                    if let Some(h) = self.records.actor(t) {
                        forced.extend(self.paths.through(&h, t));
                    }
                    // a commit signed as a thing whose record is not held gives nothing
                    forced.extend(held.signed_as(t));
                    self.records.remove(t);
                    moved.push((*t, None));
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
        if moved.is_empty() && gone.is_empty() && given.is_empty() {
            return out;
        }
        osis_base::costs::count("timeline: commits given", given.len() as u64);
        out.unsettled = self.paths.unsettled();
        out.walk = self.paths.sync(&Moves { records: &moved, expires: &expiries, gone: &gone, commits: &given }, &carriers);
        out.unsettled |= self.paths.unsettled();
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

    // ---- trust (spec/validity.md §5): takings, each named as `paths` numbers the parts ----

    /// `Paths::resume`, before anything is given.
    pub fn resume(&mut self, answers: BTreeSet<WriteId>) {
        self.paths.resume(answers);
    }

    /// The end of a batch: `Paths::trust_what_stands`.
    pub fn trust_what_stands(&mut self) {
        self.paths.trust_what_stands();
    }

    /// Chooses the takings `picks`, all as one choice (spec/validity.md §5.2 Choosing).
    pub fn choose(&mut self, picks: &BTreeSet<WriteId>) -> Changed {
        let trust = self.paths.choosing(picks);
        let mut out = Changed { walk: self.paths.set_trust(trust), ..Changed::default() };
        self.follow(&mut out);
        self.trust_what_stands();
        out
    }

    /// The forks held (`Paths::forks`).
    pub fn forks(&self) -> Forks {
        self.paths.forks()
    }

    /// A timeline holding nothing under this one's trust set (tests: a from-scratch evaluation).
    pub fn emptied(&self) -> Timeline {
        Timeline::new(self.paths.trust().iter().copied().collect())
    }

    /// The takings of held commit `c` from `actor` (none: its closing parts).
    pub fn takings_from(&self, c: &CommitId, actor: Option<Actor>) -> BTreeSet<WriteId> {
        self.paths.takings(c).into_iter().filter(|w| self.taking(w).is_some_and(|x| x.1 == actor)).collect()
    }

    /// Whom part `w` takes from, with its author: the actor of a grant and its target, or the thing it closes.
    pub fn taking(&self, w: &WriteId) -> Option<(Tid, Option<Actor>, Tid)> {
        if let Some(op) = self.op_of(w) {
            return self.grant_op(&op).map(|(a, h, t)| (a, Some(h), t));
        }
        self.paths.closes(w).map(|(author, on)| (author, None, on))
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
            self.now.set(&self.records, *h, *t, &self.values(h, t, None, Side::Own));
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

    /// Whether `w` applies: an act of it stands.
    pub fn is_applied(&self, w: &WriteId) -> bool {
        self.applies_as(w, Side::Own)
    }

    /// `is_applied`, read as `side`.
    pub fn applies_as(&self, w: &WriteId, side: Side) -> bool {
        self.part_of(w).is_some_and(|p| self.paths.applies_as(&p, side))
    }

    /// Whether grant write `w` is a cut below `role` (`Paths::cuts`).
    pub fn cuts(&self, w: &WriteId, role: Role) -> bool {
        self.part_of(w).is_some_and(|p| self.paths.cuts(&p, role))
    }

    /// `Paths::cut_by` of grant write `w`.
    pub fn cut_by(&self, w: &WriteId) -> Option<CommitId> {
        self.paths.cut_by(&self.part_of(w)?)
    }

    /// Whether a write at `ts` on (`actor`, `target`) applies.
    pub fn applied_at(&self, actor: &Actor, target: &Tid, ts: Ts) -> bool {
        self.log.range(Key::start(ts)..).take_while(|(k, _)| k.ts == ts).any(|(_, g)| *g == (*actor, *target))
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

    /// Whether held commit `id`'s ends all stand, read as `side`, its closing parts `closes` (spec/commits.md §2 Basis).
    pub fn stands(&self, id: &CommitId, closes: &[u32], side: Side) -> bool {
        let ops: Vec<WriteId> = self.end_ops(id).filter_map(|(w, _)| self.part_of(&w)).collect();
        ops.into_iter().chain(closes.iter().map(|i| WriteId(*id, *i))).all(|w| self.paths.end_stands(&w, side))
    }

    /// Whether each of `hops` gives a role just before `at`, read as `side`.
    pub fn gave_along(&self, hops: &[(Actor, Tid)], at: &Key, side: Side) -> bool {
        self.paths.gave_along(hops, Role::Read, at, side)
    }

    /// Whether the header of commit `c`'s removal of `actor` on `target` says retain (spec/keys.md §13 Retain); none
    /// for a finalize, which says what the grant's `retain` does.
    fn retains(&self, c: &CommitId, actor: &Actor, target: &Tid) -> Option<bool> {
        let (i, op) = (0u32..).zip(&self.role_commit(c)?.ops).find(|(_, o)| o.actor == *actor && o.target == *target)?;
        (!self.paths.finalize(&self.part_of(&WriteId(*c, i))?)).then_some(op.retain)
    }

    /// The commit of the grant write in force on (`actor`, `target`): the last applied one, when
    /// it set a value (spec/permissions.md §2.1: the next grant write resets the entry it created).
    pub fn in_force(&self, actor: &Actor, target: &Tid) -> Option<CommitId> {
        self.paths.last(actor, target, None).filter(|(_, v)| v.is_some()).map(|(w, _)| w.0)
    }

    /// The verdict part `ix` of `h` (`Held::deltas`) has over what is held, read as `side`, whether `h` is held or
    /// not (`Paths::judge_as`).
    pub fn judge(&self, h: &paths::Commit, ix: u32, side: Side) -> Option<paths::Content> {
        self.paths.judge_as(h, ix, side)
    }


    /// Whether a thing's record or a grant write on it is held.
    pub fn knows(&self, t: &Tid) -> bool {
        self.records.link(t).is_some() || self.on.contains_key(t)
    }

    /// Every thing with a held record or grant write on it, in tid order.
    pub fn things(&self) -> BTreeSet<Tid> {
        self.records.things().copied().chain(self.on.keys().copied()).collect()
    }

    /// Whether (`actor`, `target`) gives less by a self-removal or a finalize, with no lowering since: no list has
    /// answered for what its actor did.
    pub fn unanswered(&self, actor: &Actor, target: &Tid) -> bool {
        self.paths.unanswered(actor, target)
    }

    /// Whether a write of `new` on (`actor`, `target`) is to take anything it gives now or later, and so, where it
    /// gives below admin, carries a list (spec/validity.md §1.7).
    pub fn takes_from(&self, actor: &Actor, target: &Tid, new: Option<Grant>) -> bool {
        let covers = |g: &Grant| new.is_some_and(|n| n.role >= g.role && n.lets_grant() >= g.lets_grant() && n.until.is_none_or(|u| g.until.is_some_and(|x| x <= u)));
        !self.values(actor, target, None, Side::Own).iter().all(covers)
    }

    // ---- the grant state ----

    /// The grant state just before `point` (`None`: after every applied write).
    pub fn edges_at(&self, point: Option<Point>) -> EdgesAt<'_> {
        let mut e = EdgesAt::new(&self.records, &self.now);
        let Some(p) = point else { return e };
        let k = key_of(p);
        let on: BTreeSet<(Actor, Tid)> = self.log.range(k..).map(|x| *x.1).collect();
        // a thing a closing part closes, or one first made an actor, after `k` held other grants there
        let shut = self.paths.closed_from(k.ts).into_iter().chain(self.paths.made_from(&k)).flat_map(|(g, ts)| ts.into_iter().map(move |t| (Actor::Thing(g), t)));
        for (h, t) in on.into_iter().chain(shut) {
            e.set(h, t, self.values(&h, &t, Some(&k), Side::Own));
        }
        e
    }

    /// The grant state at the end read as `side`, one of `Paths::parts` where asked for some side: a path along it is then of
    /// sides that belong together.
    fn edges_as(&self, side: Side) -> EdgesAt<'_> {
        let mut e = self.edges_at(None);
        for (h, t) in if side == Side::Own { BTreeSet::new() } else { self.paths.unsure() } {
            e.set(h, t, self.values(&h, &t, None, side));
        }
        e
    }

    /// What (`h`, `t`) gives just before `at` (`None`: in the end) read as `side`, as its actor's making and closes leave it
    /// (spec/permissions.md §1.5). A record's `expires` is read where a grant is judged at a ts
    /// (`Records::closing`): the values keep their own `until`, which the finalize duty reads.
    fn values(&self, h: &Actor, t: &Tid, at: Option<&Key>, side: Side) -> Values {
        let holds = |h: Tid| h.is_public() || self.paths.made(&h, at) && !self.paths.closed(&h, at.map(|k| k.ts), side);
        if h.thing().is_none_or(holds) { self.paths.values(h, t, at, side) } else { vec![] }
    }

    /// The grants on `thing` of the things a closing part closed, each as it would stand but for that.
    pub fn grants_of_closed(&self, thing: &Tid) -> Vec<(Tid, Grant)> {
        let named: BTreeSet<Actor> = self.into.get(thing).into_iter().flatten().copied().chain(self.records.actor(thing)).collect();
        let shut = named.into_iter().filter_map(|h| Some((h, h.thing().filter(|m| self.paths.closed(m, None, Side::Own))?)));
        shut.filter_map(|(h, m)| Some((m, *self.paths.values(&h, thing, None, Side::Own).first()?))).collect()
    }

    /// The grants at the end, each grant whose last write is a finalize (spec/permissions.md
    /// §2.3 Finalize) as it stood just before it: what an `until` passing alone ended (spec/keys.md §12).
    pub fn edges_unfinalized(&self) -> EdgesAt<'_> {
        let mut e = self.edges_at(None);
        for (t, hs) in self.into.iter() {
            for h in hs {
                if let Some((w, _)) = self.paths.last(h, t, None)
                    && self.paths.finalize(&w)
                {
                    e.set(*h, *t, self.values(h, t, self.paths.key(&w).as_ref(), Side::Own));
                }
            }
        }
        e
    }

    /// What the grants on `thing` give after each write on them that applies, in key order: (key, actor, highest value).
    fn writes_on(&self, thing: &Tid) -> Vec<(Key, Actor, Option<Grant>)> {
        let mut out: Vec<(Key, Actor, Option<Grant>)> = self.into.get(thing).into_iter().flatten().flat_map(|h| self.paths.history(h, thing).into_iter().map(|(k, v)| (k, *h, v.first().copied()))).collect();
        out.sort_by_key(|x| x.0);
        out
    }

    /// The roster of `thing` (spec/validity.md §1.6): its grants alive at `at`.
    pub fn roster(&self, thing: &Tid, at: At) -> BTreeMap<Actor, Grant> {
        let grants = self.edges_at(at.point);
        // an actor past its record's `expires` holds nothing (spec/permissions.md §1.5 Close)
        // (of several values the highest comes first)
        let mut out = BTreeMap::new();
        for (m, e) in grants.actors(thing).filter(|(m, e)| self.records.closing(m, e).alive_at(at.ts)) {
            out.entry(*m).or_insert(*e);
        }
        out
    }

    /// Whether every one of `hops` gives `r` at `ts` in the end, read as `side`: all on one side.
    pub fn gives_along(&self, hops: &[(Actor, Tid)], r: Role, ts: Ts, side: Side) -> bool {
        let on = |s: Side| hops.iter().all(|(h, t)| self.values(h, t, None, s).iter().any(|g| g.role >= r && self.records.closing(h, g).alive_at(Some(ts))));
        self.paths.parts(side).iter().all(|v| v.iter().any(|&s| on(s)))
    }

    /// The highest value (`actor`, `target`) gives now that is alive at `ts`, read as `side`.
    pub fn grant_as(&self, actor: &Actor, target: &Tid, ts: Ts, side: Side) -> Option<Grant> {
        self.values(actor, target, None, side).into_iter().find(|g| self.records.closing(actor, g).alive_at(Some(ts)))
    }

    /// Roles read as `side`: the higher over the sides of each two, the lowest over those (`Paths::parts`), and the earliest
    /// `until` met.
    fn each_part(&self, side: Side, of: impl Fn(Side) -> (BTreeMap<Actor, Role>, Option<Time>)) -> (BTreeMap<Actor, Role>, Option<Time>) {
        let (mut out, mut until) = (None::<BTreeMap<Actor, Role>>, None::<Time>);
        for v in self.paths.parts(side) {
            let mut some: BTreeMap<Actor, Role> = BTreeMap::new();
            for (roles, u) in v.into_iter().map(&of) {
                until = until.into_iter().chain(u).min();
                for (a, r) in roles {
                    let x = some.entry(a).or_insert(r);
                    *x = r.max(*x);
                }
            }
            out = Some(match out {
                None => some,
                Some(o) => o.into_iter().filter_map(|(a, r)| Some((a, r.min(*some.get(&a)?)))).collect(),
            });
        }
        (out.unwrap_or_default(), until)
    }

    /// The floor of `actor`'s grant on `thing` (spec/keys.md §8): what it says, at least that of the
    /// last grant of the path its writer stated, as that stood then. 0 where it has no grant.
    ///
    /// Invariant: an actor granted without history grants nobody more, itself under another name among
    /// them: whoever is handed the earlier keys was granted by one that could read them.
    pub fn floor(&self, actor: &Actor, thing: &Tid) -> u64 {
        let (mut floor, mut actor, mut at) = (0, *actor, None);
        // each step is to a write ordered before the last
        while let Some((w, v)) = self.paths.last_giving(&actor, thing, at.as_ref()) {
            floor = floor.max(v.floor.unwrap_or(0));
            let (Some(c), Some(k)) = (self.role_commit(&w.0), self.paths.key(&w)) else { break };
            actor = match c.path_to(thing).last() {
                Some(p) => Actor::Thing(*p),
                None if c.author != *thing => Actor::Thing(c.author),
                None => Actor::Key(c.key),
            };
            at = Some(k);
        }
        floor
    }

    /// The grants the path rests on that `key`, signing as `author`, states to `on` along `path` marking the hops
    /// `direct` (spec/permissions.md §1.4): none where it is badly stated.
    pub fn path_hops(&self, key: osis_base::KeyActorId, author: Tid, path: &[Tid], direct: osis_base::format::PathMarks, on: Tid) -> Option<Vec<(Actor, Tid)>> {
        let s = crate::paths::path::shape(&self.records, key, author, path, direct, on, None, false);
        s.well.then_some(s.hops)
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
        // one never made an actor yet, as far as is held, had nothing to lose
        let unmade = |m: &Actor| m.thing().is_some_and(|g| !g.is_public() && !self.paths.made(&g, None));
        out.retain(|m, _| !unmade(m) && !self.now.get(&self.records, m, thing).iter().any(|e| e.alive_at(Some(ts))));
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

    /// `roles_on` on the current grants at `ts`, read as `side`, and the earliest `until` the walk followed: the
    /// answer holds at any later ts before it.
    pub fn roles_on_now(&self, thing: &Tid, ts: Ts, side: Side) -> (Arc<BTreeMap<Actor, Role>>, Option<Time>) {
        let (r, u) = self.each_part(side, |s| View::at(&self.edges_as(s), Some(ts)).roles_to(thing, &BTreeSet::new()));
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
}
