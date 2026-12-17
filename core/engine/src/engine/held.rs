//! perm's held set (notes/architecture.md §2: the node implements `HeldSet`): applied role
//! commits by target and `created.0` records, indexed by commit and by actor, persistent (a mark is a clone,
//! `Held::restore`), and remembering which things' inputs changed since perm last looked
//! (`take_touched`), so the timelines re-partition only around them. The timelines over it are
//! persistent too: a rollback puts back both (`Timelines::restore`).
//!
//! Reads and changes are stamped for memos (`memo::Stamps`): a record by its thing
//! (`created`), everything else per key of each map. `Timelines` holds perm's timelines over
//! it, its reads stamped by what they can see (`Read`).

use super::maps::Indexed;
use osis_base::memo::Stamps;
use imbl::{OrdMap, OrdSet};
use osis_base::{Actor, ActorKeys, CommitId, CreationRecord, KeyActorId, Role, Tid};
use osis_perm::{Point, RoleCommit};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Clone, Default)]
pub struct Held {
    /// (Target, commit) -> each grant commit with a write on the target.
    commits: OrdMap<(Tid, CommitId), Arc<RoleCommit>>,
    created: OrdMap<Tid, CreationRecord>,
    /// Actor -> things it is named on (grant writes, a creation record naming its mint admin), with counts.
    actors: OrdMap<Actor, OrdMap<Tid, usize>>,
    /// Actor -> things a grant write names it on, with counts (`actors` less the record
    /// namings): `granted_on`.
    granted: OrdMap<Actor, OrdMap<Tid, usize>>,
    /// Thing -> actors named on it (the same pairs as `actors`).
    named: OrdMap<Tid, OrdSet<Actor>>,
    /// Thing -> actor -> the points of the commits writing that grant (grants and removals), with
    /// counts: what a part's path wait reads (`validity::path_judged`).
    writes: OrdMap<Tid, OrdMap<Actor, OrdMap<Point, usize>>>,
    /// The public keys of each key actor a held record or grant names, with how many do.
    keys: OrdMap<KeyActorId, (ActorKeys, usize)>,
    /// Those each held grant commit names.
    keys_of: OrdMap<CommitId, Arc<[ActorKeys]>>,
    /// The secrets of the grants held, per (target, actor), each with how many held commits write it
    /// (spec/permissions.md §2.2 `secret`).
    secrets: OrdMap<(Tid, Actor), OrdMap<[u8; 32], usize>>,
    /// Those each held grant commit writes.
    secrets_in: OrdMap<CommitId, Arc<BTreeMap<Actor, [u8; 32]>>>,
    /// Mint admin -> the things whose creation record names it: the record chain's
    /// links down (spec/permissions.md §1.3 Mint admin).
    mint_admin_of: OrdMap<Tid, OrdSet<Tid>>,
    /// Mint admin -> the things whose record names it that are no leaf (`branches_of`).
    branching: OrdMap<Tid, OrdSet<Tid>>,
    /// Commit -> its grant commit held here.
    ids: OrdMap<CommitId, Arc<RoleCommit>>,
    /// The things the running transaction touched (`touched`): moved again by a rollback
    /// (`restore`).
    tx_things: OrdSet<Tid>,
    /// Its count of changes (`Indexed::writes`).
    changes: u64,
    /// What the walk has to take up since it last did (`take_touched`).
    touched: BTreeSet<Tid>,
    /// Commits whose reading by the walk (`validity::reading`) may have changed since
    /// `take_touched_commits`.
    touched_commits: BTreeSet<CommitId>,
    /// Things whose creation record `create` added since `take_records`.
    records: Vec<Tid>,
    /// Stamps `created`, per thing.
    records_read: HeldStamps,
    /// Stamps everything else, per key of each map (`Row`).
    rest: HeldStamps,
    /// Stamps each (actor, thing) pair of `actors` as it comes or goes (`pairs_feed`).
    pairs: HeldStamps,
}

impl std::fmt::Debug for Held {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?}", self.commits, self.created, self.actors, self.granted, self.named, self.writes, self.mint_admin_of, self.branching, self.ids, self.keys)
    }
}

/// `Held`'s stamps, put back by value with it (`Stamps::restored`).
#[derive(Clone, Debug)]
struct HeldStamps(Stamps);

impl Default for HeldStamps {
    #[track_caller]
    fn default() -> HeldStamps {
        HeldStamps(Stamps::default().restored())
    }
}

impl std::ops::Deref for HeldStamps {
    type Target = Stamps;
    fn deref(&self) -> &Stamps {
        &self.0
    }
}

/// A key of `Held`'s maps, as `Held::rest` stamps it.
#[derive(Hash)]
enum Row<'a> {
    /// The actors named on anything (`actors`): moved as one comes or goes.
    Actors,
    Commits(&'a Tid),
    Actor(&'a Actor),
    Granted(&'a Actor),
    Keys(&'a KeyActorId),
    Secrets(&'a Tid),
    Named(&'a Tid),
    Writes(&'a Tid),
    MintAdminOf(&'a Tid),
    Branching(&'a Tid),
    Id(&'a CommitId),
}

/// The grants a role commit writes, as (actor, target).
fn named(c: &RoleCommit) -> Vec<(Actor, Tid)> {
    c.ops.iter().map(|o| (o.actor, o.target)).collect()
}

impl Held {
    /// The record of `t`.
    pub fn created(&self, t: &Tid) -> Option<&CreationRecord> {
        self.records_read.read(t);
        self.created.get(t)
    }
    /// Key actor `k`'s public keys, where a held record or grant names it.
    pub fn actor_keys(&self, k: &KeyActorId) -> Option<&ActorKeys> {
        self.rest.read(&Row::Keys(k));
        self.keys.get(k).map(|x| &x.0)
    }
    fn count_keys(&mut self, ks: &[ActorKeys], add: bool) {
        for k in ks {
            let id = k.id();
            let n = match (self.keys.get(&id).map_or(0, |x| x.1), add) {
                (n, true) => n + 1,
                (n, false) => n.saturating_sub(1),
            };
            match n {
                0 => self.keys.remove(&id),
                n => self.keys.insert(id, (k.clone(), n)),
            };
            self.rest.wrote(&Row::Keys(&id), n > 0);
        }
    }
    /// The secrets held of `actor`'s grant on `t`, ascending.
    pub(crate) fn secrets_of(&self, t: &Tid, actor: &Actor) -> impl Iterator<Item = [u8; 32]> + use<'_> {
        self.rest.read(&Row::Secrets(t));
        self.secrets.get(&(*t, *actor)).into_iter().flat_map(|m| m.keys().copied())
    }
    /// Every secret held of a grant on `t`, with its actor.
    pub(crate) fn secrets_on(&self, t: &Tid) -> impl Iterator<Item = (Actor, [u8; 32])> + use<'_> {
        self.rest.read(&Row::Secrets(t));
        let t = *t;
        self.secrets.range((t, Actor::Thing(Tid::from_bytes([0; 15])))..).take_while(move |x| x.0.0 == t).flat_map(|((_, a), m)| m.keys().map(move |s| (*a, *s)))
    }
    /// The secret of the grant of `actor` that held commit `id` puts.
    pub(crate) fn secret_in(&self, id: &CommitId, actor: &Actor) -> Option<[u8; 32]> {
        self.rest.read(&Row::Id(id));
        self.secrets_in.get(id)?.get(actor).copied()
    }
    fn count_secrets(&mut self, t: &Tid, of: &BTreeMap<Actor, [u8; 32]>, add: bool) {
        for (a, s) in of {
            let m = self.secrets.entry((*t, *a)).or_default();
            let n = m.get(s).copied().unwrap_or(0);
            let now = if add { n + 1 } else { n.saturating_sub(1) };
            if now == 0 { m.remove(s) } else { m.insert(*s, now) };
            if m.is_empty() {
                self.secrets.remove(&(*t, *a));
            }
            if (n == 0) != (now == 0) {
                self.rest.wrote(&Row::Secrets(t), true);
            }
        }
    }
    /// Every thing whose record is held.
    pub fn things(&self) -> impl Iterator<Item = &Tid> {
        self.records_read.read_all();
        self.created.keys()
    }
    /// The held things whose record names `t` as mint admin (one link down the record
    /// chain).
    pub fn mint_admin_of(&self, t: &Tid) -> impl Iterator<Item = &Tid> {
        self.rest.read(&Row::MintAdminOf(t));
        self.mint_admin_of.get(t).into_iter().flatten()
    }
    /// The things whose record names `t` as mint admin that are no leaf: a leaf holds no grant
    /// write naming it (`granted_on`), names no mint admin and holds no
    /// grant write naming another than its mint admin, by any validity. A leaf reaches nothing and
    /// is reached only through its mint admin, which holds admin there (`reach_branching`).
    pub fn branches_of(&self, t: &Tid) -> impl Iterator<Item = &Tid> {
        self.rest.read(&Row::Branching(t));
        self.branching.get(t).into_iter().flatten()
    }

    /// `reach` over the things that are no leaf (`branches_of`): O(those reached), however many
    /// leaves are minted below them.
    pub fn reach_branching(&self, from: &BTreeSet<Tid>) -> BTreeSet<Tid> {
        walk(from, |t, s| s.extend(self.branches_of(t).chain(self.granted_on(t))))
    }

    /// The things named as a actor on some thing (grant writes, a creation record naming its
    /// mint admin).
    pub fn actors(&self) -> impl Iterator<Item = &Actor> {
        self.rest.read(&Row::Actors);
        self.actors.keys()
    }
    /// Role commits with a write on `t`, of any validity.
    pub fn commits_on(&self, t: &Tid) -> impl DoubleEndedIterator<Item = &Arc<RoleCommit>> {
        self.rest.read(&Row::Commits(t));
        self.commits.range((*t, CommitId([0; 32]))..=(*t, CommitId([0xff; 32]))).map(|(_, c)| c)
    }
    /// Whether a grant commit with a write on `t` is held (unstamped).
    fn commits_on_any(&self, t: &Tid) -> bool {
        self.commits.range((*t, CommitId([0; 32]))..=(*t, CommitId([0xff; 32]))).next().is_some()
    }
    /// Things `actor` is named on as a actor (grant writes, a creation record naming its mint admin).
    pub fn named_on(&self, actor: impl Into<Actor>) -> impl Iterator<Item = &Tid> {
        let actor = actor.into();
        self.rest.read(&Row::Actor(&actor));
        self.actors.get(&actor).into_iter().flat_map(|m| m.keys())
    }

    /// Things a grant write names `actor` on (`named_on` less its mint admin namings): O(those),
    /// however many things name it as mint admin.
    pub fn granted_on(&self, actor: impl Into<Actor>) -> impl Iterator<Item = &Tid> {
        let actor = actor.into();
        self.rest.read(&Row::Granted(&actor));
        self.granted.get(&actor).into_iter().flat_map(|m| m.keys())
    }

    /// A cursor over the things whose record is held from now on (`created`).
    pub(crate) fn records_feed(&self) -> osis_base::memo::Feed<Tid> {
        self.records_read.feed()
    }

    /// A cursor over the things whose record goes from now on.
    pub(crate) fn records_removals(&self) -> osis_base::memo::Removals<Tid> {
        self.records_read.removals()
    }

    /// A reader's cursor over the (actor, thing) pairs a naming is added to from now on: one
    /// named and then undone is given too.
    pub fn pairs_feed(&self) -> osis_base::memo::Feed<(Actor, Tid)> {
        self.pairs.feed()
    }

    /// Actors named on `thing` (grant writes, a creation record naming its mint admin).
    pub fn actors_of(&self, thing: &Tid) -> impl Iterator<Item = &Actor> {
        self.rest.read(&Row::Named(thing));
        self.named.get(thing).into_iter().flatten()
    }

    /// The points of the commits with a grant write (a grant or a removal, of any validity) on
    /// `actor`'s grant on `thing`, ascending, those after `after` alone where given.
    pub fn writes_on(&self, actor: Actor, thing: &Tid, after: Option<&Point>) -> impl Iterator<Item = &Point> {
        use std::ops::Bound::{Excluded, Unbounded};
        self.rest.read(&Row::Writes(thing));
        let from = after.map_or(Unbounded, Excluded);
        self.writes.get(thing).and_then(|m| m.get(&actor)).into_iter().flat_map(move |m| m.range::<_, Point>((from, Unbounded)).map(|(p, _)| p))
    }

    /// `from` and everything authority flows to from them: what they own, the things they are
    /// named on as actors, transitively (spec/permissions.md §1.7 Effective role: paths climb record links and
    /// role grants). A change of authority at `from` changes it only there.
    pub fn reach(&self, from: &BTreeSet<Tid>) -> BTreeSet<Tid> {
        walk(from, |t, s| s.extend(self.mint_admin_of(t).chain(self.named_on(t))))
    }

    /// `from` and every actor authority comes to them from: their mint admins and the actors named
    /// on them, transitively (the search `reach` answers forward). A changed grant to actor `z`
    /// changes the roles only of `upstream(z)`.
    pub fn upstream(&self, from: Actor) -> BTreeSet<Actor> {
        walk(&BTreeSet::from([from]), |a, s| {
            if let Some(t) = a.thing() {
                s.extend(self.created(&t).map(CreationRecord::actor).into_iter().chain(self.actors_of(&t).copied()));
            }
        })
    }

    /// Who named whom on `t` with `role` or above, as (author, actor), of any validity and whatever
    /// followed, by grant writes.
    fn named_with(&self, t: &Tid, role: Role) -> impl Iterator<Item = (Tid, Actor)> {
        self.commits_on(t).flat_map(move |r| r.ops.iter().filter(move |o| o.target == *t && o.grant.as_ref().is_some_and(|e| e.role >= role)).map(|o| (r.author, o.actor)))
    }

    /// `t`'s possible admins (spec/commits.md §4): the least set holding `t` and, with each member, its
    /// mint admin and any actor named with admin on it by a grant write a member signed; of any validity and whatever followed. So a forger is in it only if a
    /// member named it, and held inputs only grow, so it does, whatever the order: use it where
    /// "could this author ever have been admin" must not depend on arrival (a timeline read does).
    /// A member need not hold admin on the thing it signs for: it could as well have named the actor
    /// on `t`. Linear in the role writes on its members.
    pub fn ever_admins(&self, t: &Tid) -> BTreeSet<Actor> {
        let mut set = BTreeSet::from([Actor::Thing(*t)]);
        let mut todo = vec![*t];
        // actors named by an author not (yet) in the set
        let mut waiting: BTreeMap<Tid, Vec<Actor>> = BTreeMap::new();
        while let Some(c) = todo.pop() {
            let mut named = waiting.remove(&c).unwrap_or_default();
            named.extend(self.created(&c).map(CreationRecord::actor));
            for (by, h) in self.named_with(&c, Role::Admin) {
                if set.contains(&Actor::Thing(by)) { named.push(h) } else { waiting.entry(by).or_default().push(h) }
            }
            for h in named {
                if set.insert(h) {
                    todo.extend(h.thing());
                }
            }
        }
        set
    }

    /// `t`'s possible writers: the least set holding the possible admins of `t` and of each member,
    /// and any actor named with write or above on `t` or a member by one of that thing's possible
    /// admins, of any validity (a member's writers reach `t` through it). Monotone as `ever_admins`
    /// is, so a forger is in it only if a possible admin named it.
    pub fn ever_writers(&self, t: &Tid) -> BTreeSet<Actor> {
        let (mut set, mut todo, mut seen) = (BTreeSet::new(), vec![*t], BTreeSet::from([Actor::Thing(*t)]));
        while let Some(c) = todo.pop() {
            let admins = self.ever_admins(&c);
            let named: Vec<Actor> = self.named_with(&c, Role::Write).filter(|(by, _)| admins.contains(&Actor::Thing(*by))).map(|x| x.1).collect();
            for a in named.into_iter().chain(admins) {
                set.insert(a);
                if seen.insert(a) {
                    todo.extend(a.thing());
                }
            }
        }
        set
    }

    fn set_created(&mut self, t: Tid, r: Option<CreationRecord>) -> Option<CreationRecord> {
        self.changes += 1;
        match r.is_some() {
            true => self.records_read.wrote_added(&t, true, !self.created.contains_key(&t)),
            false if self.created.contains_key(&t) => self.records_read.wrote_removed(&t),
            false => {}
        }
        let old = match r {
            Some(r) => {
                if let Some(up) = r.mint_admin() {
                    self.mint_admin_of.entry(up).or_default().insert(t);
                    self.rest.wrote(&Row::MintAdminOf(&up), true);
                }
                self.created.insert(t, r)
            }
            None => self.created.remove(&t),
        };
        let same = matches!((&old, self.created.get(&t)), (Some(o), Some(n)) if o == n);
        if let Some(up) = old.as_ref().and_then(|o| o.mint_admin())
            && self.created.get(&t).is_none_or(|n| n.mint_admin() != Some(up))
            && let Some(s) = self.mint_admin_of.get_mut(&up)
        {
            s.remove(&t);
            if s.is_empty() {
                self.mint_admin_of.remove(&up);
            }
            self.rest.wrote(&Row::MintAdminOf(&up), self.mint_admin_of.contains_key(&up));
            if let Some(b) = self.branching.get_mut(&up)
                && b.remove(&t).is_some()
            {
                if b.is_empty() {
                    self.branching.remove(&up);
                }
                self.rest.wrote(&Row::Branching(&up), self.branching.contains_key(&up));
            }
            self.rebranch(up);
        }
        self.rebranch(t);
        if let Some(up) = self.created.get(&t).and_then(CreationRecord::mint_admin) {
            self.rebranch(up);
        }
        if same {
            // the same record: nothing perm reads changed
            return old;
        }
        // a thing's mint admin is named on it by its record (spec/permissions.md §1.3 Mint admin)
        let minted_by = |r: Option<&CreationRecord>| r.map(|r| (r.actor(), t)).into_iter().collect::<Vec<_>>();
        let (was, now) = (minted_by(old.as_ref()), minted_by(self.created.get(&t)));
        let keys = |r: Option<&CreationRecord>| r.and_then(|r| r.key_actor().cloned()).into_iter().collect::<Vec<_>>();
        self.count_keys(&keys(self.created.get(&t).cloned().as_ref()), true);
        self.count_keys(&keys(old.as_ref()), false);
        if was != now {
            self.count(was, false, false);
            self.count(now, true, false);
        }
        self.touched.insert(t);
        old
    }

    /// Adds or takes one naming of each pair, by a grant write where `grant` (else a record).
    fn count(&mut self, pairs: Vec<(Actor, Tid)>, add: bool, grant: bool) {
        for (m, t) in pairs {
            if grant {
                let g = self.granted.entry(m).or_default();
                let n = g.entry(t).or_default();
                if add {
                    *n += 1;
                } else {
                    *n = n.saturating_sub(1);
                    if *n == 0 {
                        g.remove(&t);
                    }
                }
                if g.is_empty() {
                    self.granted.remove(&m);
                }
                self.rest.wrote(&Row::Granted(&m), self.granted.contains_key(&m));
                if let Some(m) = m.thing() {
                    self.rebranch(m);
                }
            }
            if !self.actors.contains_key(&m) {
                self.rest.wrote(&Row::Actors, true);
            }
            let e = self.actors.entry(m).or_default();
            let n = e.entry(t).or_default();
            if add {
                *n += 1;
                // every naming added feeds the pair, not only its first
                self.pairs.wrote_added(&(m, t), true, true);
                self.named.entry(t).or_default().insert(m);
            } else {
                *n = n.saturating_sub(1);
                // stamped at every naming taken, as at every one added; a pair's last naming
                // taken is a removal, which a rollback's undo logs again (`Stamps::restored`)
                if *n > 0 {
                    self.pairs.wrote(&(m, t), true);
                } else {
                    self.pairs.wrote_removed(&(m, t));
                }
                if *n == 0 {
                    e.remove(&t);
                    if let Some(x) = self.named.get_mut(&t) {
                        x.remove(&m);
                        if x.is_empty() {
                            self.named.remove(&t);
                        }
                    }
                }
            }
            if e.is_empty() {
                self.actors.remove(&m);
                self.rest.wrote(&Row::Actors, true);
            }
            self.rest.wrote(&Row::Actor(&m), self.actors.contains_key(&m));
            self.rest.wrote(&Row::Named(&t), self.named.contains_key(&t));
        }
    }

    fn count_writes(&mut self, c: &RoleCommit, add: bool) {
        for o in &c.ops {
            let actor = o.actor;
            let on = self.writes.entry(o.target).or_default();
            let by = on.entry(actor).or_default();
            let n = by.entry(c.point()).or_default();
            if add {
                *n += 1;
            } else {
                *n = n.saturating_sub(1);
                if *n == 0 {
                    by.remove(&c.point());
                }
            }
            if by.is_empty() {
                on.remove(&actor);
            }
            if on.is_empty() {
                self.writes.remove(&o.target);
            }
            self.rest.wrote(&Row::Writes(&o.target), self.writes.contains_key(&o.target));
            self.rebranch(o.target);
        }
    }

    /// Lists `t` in `branching` under its mint admin where it is no leaf (`branches_of`), and
    /// nowhere otherwise: called on each change of what that reads.
    fn rebranch(&mut self, t: Tid) {
        let Some(up) = self.created.get(&t).and_then(CreationRecord::mint_admin) else { return };
        let shares = self.writes.get(&t).is_some_and(|w| w.keys().any(|h| *h != Actor::Thing(up)));
        let branch = shares || self.granted.contains_key(&Actor::Thing(t)) || self.mint_admin_of.contains_key(&t);
        let s = self.branching.entry(up).or_default();
        let moved = if branch { s.insert(t).is_none() } else { s.remove(&t).is_some() };
        if s.is_empty() {
            self.branching.remove(&up);
        }
        if moved {
            self.rest.wrote(&Row::Branching(&up), self.branching.contains_key(&up));
        }
    }

    fn put_commit(&mut self, c: Arc<RoleCommit>, keys: Arc<[ActorKeys]>, secrets: BTreeMap<Actor, [u8; 32]>) {
        self.changes += 1;
        self.count_keys(&keys, true);
        self.keys_of.insert(c.id, keys);
        if let Some(t) = c.ops.first().map(|o| o.target).filter(|_| !secrets.is_empty()) {
            self.count_secrets(&t, &secrets, true);
            self.secrets_in.insert(c.id, Arc::new(secrets));
        }
        let targets: BTreeSet<Tid> = c.ops.iter().map(|o| o.target).collect();
        for t in &targets {
            self.commits.insert((*t, c.id), c.clone());
            self.rest.wrote(&Row::Commits(t), true);
        }
        self.touched.extend(targets);
        self.touched.insert(c.author);
        self.count(named(&c), true, true);
        self.count_writes(&c, true);
        self.rest.wrote(&Row::Id(&c.id), true);
        self.touched_commits.insert(c.id);
        self.ids.insert(c.id, c);
    }

    /// Takes out the commit with this ID (exactly this Arc).
    fn take(&mut self, id: &CommitId) -> Option<Arc<RoleCommit>> {
        self.changes += 1;
        let c = self.ids.remove(id)?;
        if let Some(keys) = self.keys_of.remove(id) {
            self.count_keys(&keys, false);
        }
        if let Some((of, t)) = self.secrets_in.remove(id).zip(c.ops.first().map(|o| o.target)) {
            self.count_secrets(&t, &of, false);
        }
        self.touched_commits.insert(*id);
        self.rest.wrote(&Row::Id(id), false);
        for o in &c.ops {
            self.commits.remove(&(o.target, *id));
            self.rest.wrote(&Row::Commits(&o.target), self.commits_on_any(&o.target));
            self.touched.insert(o.target);
        }
        self.count(named(&c), false, true);
        self.count_writes(&c, false);
        Some(c)
    }

    /// Adds a creation record under its tid.
    pub fn create(&mut self, record: CreationRecord) {
        let t = record.tid();
        self.records.push(t);
        self.set_created(t, Some(record));
    }

    /// Forgets a thing's record (`retention::destroy`: the thing was destroyed).
    pub fn forget_record(&mut self, t: &Tid) {
        self.set_created(*t, None);
    }

    /// Holds grant commit `c`, its grants to key actors naming `keys`, each grant with its secret.
    pub fn add_commit(&mut self, c: RoleCommit, keys: Vec<ActorKeys>, secrets: BTreeMap<Actor, [u8; 32]>) {
        // an ID is held once: a re-derived commit replaces the earlier
        self.take(&c.id);
        self.put_commit(Arc::new(c), keys.into(), secrets);
    }

    /// The grant commit held under this ID: what the timeline reads.
    pub fn held_commit(&self, id: &CommitId) -> Option<Arc<RoleCommit>> {
        self.rest.read(&Row::Id(id));
        self.ids.get(id).cloned()
    }

    /// The grant commit held under this ID.
    pub fn grant_commit(&self, id: &CommitId) -> Option<&RoleCommit> {
        self.rest.read(&Row::Id(id));
        self.ids.get(id).map(|c| &**c)
    }

    /// Drops the grant writes of the commit with this ID: a commit applying none
    /// (`validity::add_role_commit`), or one no longer held. Invariant: perm reads only held
    /// commits (`apply::unindex`), so its held set is a function of the held commits, as an open
    /// finds it.
    pub fn remove(&mut self, id: &CommitId) {
        self.take(id);
    }

    /// Things whose creation record was added since the last call.
    /// `t`'s record counts as arrived again: its destruction fell, and what awaited it is judged again.
    pub fn record_back(&mut self, t: Tid) {
        self.records.push(t);
    }

    pub fn take_records(&mut self) -> Vec<Tid> {
        std::mem::take(&mut self.records)
    }

    /// What `take_records` would give now (a trial switch putting it back: `requeue`).
    pub(crate) fn queues(&self) -> Vec<Tid> {
        self.records.clone()
    }

    /// `queues` given back, beside what came since.
    pub(crate) fn requeue(&mut self, records: Vec<Tid>) {
        for t in records {
            if !self.records.contains(&t) {
                self.records.push(t);
            }
        }
    }


    /// Things whose held inputs changed since the last call.
    pub fn take_touched(&mut self) -> BTreeSet<Tid> {
        let t = std::mem::take(&mut self.touched);
        self.tx_things.extend(t.iter().copied());
        t
    }

    /// Notes that the walk's reading of commit `id` may have changed (it was indexed or
    /// unindexed, or an input of `validity::reading` moved).
    pub fn touch_commit(&mut self, id: CommitId) {
        self.changes += 1;
        self.touched_commits.insert(id);
    }

    /// Whether a change of the held set waits for the timeline.
    pub fn is_touched(&self) -> bool {
        !self.touched.is_empty() || !self.touched_commits.is_empty()
    }

    /// The commits touched since the last call (`touch_commit`, a grant commit added or
    /// removed).
    pub fn take_touched_commits(&mut self) -> BTreeSet<CommitId> {
        std::mem::take(&mut self.touched_commits)
    }

}

impl Held {
    /// Puts back the held set of `old` (a clone taken at a mark, `Core::rollback_to`, where the
    /// walk was up to it), keeping the queue others take from (`take_records`)
    /// as they are. The timelines are put back beside it (`Timelines::restore`).
    pub(crate) fn restore(&mut self, old: Held) {
        let things: Vec<Tid> = self.tx_things.iter().chain(&self.touched).copied().collect();
        let (records, tx_things) = (std::mem::take(&mut self.records), std::mem::take(&mut self.tx_things));
        *self = old;
        (self.records, self.tx_things) = (records, tx_things);
        self.tx_things.extend(things);
    }
}

impl Indexed for Held {
    fn commit(&mut self) {
        self.tx_things = OrdSet::new();
    }
    fn writes(&self) -> u64 {
        self.changes
    }
}

impl Held {
    /// Things with a held grant write or record.
    pub fn all_things(&self) -> Vec<Tid> {
        self.rest.read_all();
        self.records_read.read_all();
        let mut s: BTreeSet<Tid> = self.commits.keys().map(|k| k.0).collect();
        s.extend(self.created.keys().copied());
        s.into_iter().collect()
    }
    /// The grant commits on `thing`.
    pub fn grant_commits(&self, thing: &Tid) -> Vec<Arc<RoleCommit>> {
        self.rest.read(&Row::Commits(thing));
        self.commits_on(thing).cloned().collect()
    }
}

/// perm's timeline over the held set (`Core::timelines`), its reads stamped at the grain each
/// sees (`Read`): the whole of it (`get`), what is written on a thing's grants (`on`), the roles
/// on a thing (`roles_on`, `role`), each moved only by what it can see. Persistent: a rollback puts
/// back a mark's (`mark`, `restore`).
#[derive(Clone, Default)]
pub struct Timelines {
    of: osis_perm::Timeline,
    /// Its count of changes: equal at a mark and now, nothing changed between.
    changes: u64,
    stamps: TlStamps,
    /// The ways into a thing (`osis_perm::Timeline::ways_now`) searched since a grant or record
    /// into what they reach changed.
    ways: Now<(Tid, osis_perm::Need), Arc<osis_perm::graph::Ways>>,
    /// Every actor's role on a thing on the current grants (`osis_perm::Timeline::roles_on_now`)
    /// walked since a grant or record into what it reaches changed.
    roles: Now<Tid, Arc<BTreeMap<Actor, Role>>>,
    /// The held commits with deltas in the walk, each with the hops they are stated through and
    /// its receipt (`stated_to`).
    stated_by: OrdMap<CommitId, Arc<BTreeSet<Stated>>>,
    /// Per hop and receipt, the commits of `stated_by` there.
    stated_at: OrdMap<Stated, u32>,
    /// Per grant, the places of its history stamped present (`history_to`): each `ts` a change
    /// stamped where an applied write held it, kept until one no longer does (`placed`).
    placed: OrdSet<Placed>,
}

/// A grant (actor, target) and a place (`ts`) of its history (`Timelines::placed`).
type Placed = ((Actor, Tid), u64);

/// A hop (actor, target) and a receipt (wall-clock ms) a held delta is stated through
/// (`Timelines::stated_to`).
type Stated = ((Actor, Tid), u64);

/// A point `Timelines::restore` puts the timeline back to.
pub(crate) struct TlMark {
    of: osis_perm::Timeline,
    stated_by: OrdMap<CommitId, Arc<BTreeSet<Stated>>>,
    stated_at: OrdMap<Stated, u32>,
    placed: OrdSet<Placed>,
    changes: u64,
}

/// A cache of reads of the current grants: each answer with the ts it was read at and the
/// `until` it holds before, so it answers any ts between; dropped where a grant or record into
/// a thing it reached changes (`moved`).
struct Now<K, V>(std::sync::Mutex<BTreeMap<K, ReadAt<V>>>);
/// An answer, the ts it was read at, and the `until` it holds before.
type ReadAt<V> = (V, osis_base::Ts, Option<osis_base::Time>);

impl<K, V> Default for Now<K, V> {
    fn default() -> Self {
        Now(std::sync::Mutex::new(BTreeMap::new()))
    }
}

impl<K: Clone, V: Clone> Clone for Now<K, V> {
    fn clone(&self) -> Self {
        Now(std::sync::Mutex::new(self.0.lock().map(|m| m.clone()).unwrap_or_default()))
    }
}

impl<K: Ord, V: Clone> Now<K, V> {
    fn clear(&mut self) {
        *self = Now::default();
    }
    /// Keeps the answers `keep` says still hold.
    fn retain(&mut self, keep: impl Fn(&K, &V) -> bool) {
        if let Ok(m) = self.0.get_mut() {
            m.retain(|k, e| keep(k, &e.0));
        }
    }
    /// The answer for `k` at `ts`, read by `read` (the answer and its `until`) unless one held
    /// answers it.
    fn at(&self, k: K, ts: osis_base::Ts, read: impl FnOnce() -> (V, Option<osis_base::Time>)) -> (V, Option<osis_base::Time>) {
        let held = |e: &&ReadAt<V>| e.1 <= ts && e.2.is_none_or(|u| ts.wall_ms() < u);
        if let Some((v, _, until)) = self.0.lock().ok().and_then(|m| m.get(&k).filter(held).cloned()) {
            return (v, until);
        }
        let (v, until) = read();
        if let Ok(mut m) = self.0.lock() {
            m.insert(k, (v.clone(), ts, until));
        }
        (v, until)
    }
}

/// `Timelines`' stamps, a table per kind of read (`Read`), each named for it (`Effects` causes); put back by value (`Stamps::restored`) with the timeline (`Timelines::restore`).
#[derive(Clone)]
struct TlStamps {
    whole: Stamps,
    into: Stamps,
    held: Stamps,
    things: Stamps,
    known: Stamps,
    closed: Stamps,
    verdicts: Stamps,
    /// Each grant's history by key `ts` (`Timelines::history_to`), ordered range stamps.
    history: Stamps,
    /// The held deltas stated through each hop by receipt (`Timelines::stated_to`), ordered
    /// range stamps.
    stated: Stamps,
}

impl Default for TlStamps {
    fn default() -> Self {
        TlStamps {
            whole: Stamps::named("timelines: whole").restored(),
            into: Stamps::named("timelines: into").restored(),
            held: Stamps::named("timelines: held").restored(),
            things: Stamps::named("timelines: things").restored(),
            known: Stamps::named("timelines: known").restored(),
            closed: Stamps::named("timelines: closed").restored(),
            verdicts: Stamps::named("timelines: verdicts").restored(),
            history: Stamps::named("timelines: history").restored(),
            stated: Stamps::named("timelines: stated").restored(),
        }
    }
}

impl TlStamps {
    fn of(&self, r: &Read) -> &Stamps {
        match r {
            Read::Whole => &self.whole,
            Read::Into(_) => &self.into,
            Read::Held(_) => &self.held,
            Read::Things => &self.things,
            Read::Known(_) => &self.known,
            Read::Closed(_) => &self.closed,
            Read::Verdicts(_) => &self.verdicts,
        }
    }
    fn all(&self) -> [&Stamps; 9] {
        [&self.whole, &self.into, &self.held, &self.things, &self.known, &self.closed, &self.verdicts, &self.history, &self.stated]
    }
    fn read(&self, r: &Read) {
        self.of(r).read(r);
    }
    fn wrote(&self, r: &Read, present: bool) {
        self.of(r).wrote(r, present);
    }
    fn read_all(&self) {
        self.all().into_iter().for_each(Stamps::read_all);
    }
    fn wrote_all(&self) {
        self.all().into_iter().for_each(Stamps::wrote_all);
    }
}

/// A target's record grant, as `TlStamps::history` stamps it (`Timelines::history_to`).
#[derive(Hash)]
struct Record(Tid);

/// What a read of `Timelines` is stamped by.
#[derive(Hash)]
enum Read {
    /// The whole timeline: moved by every update that changed the walk.
    Whole,
    /// The history of the grants on a thing (its record grant included): moved by a change of
    /// one (`osis_perm::Changed::grants`) or of its record.
    Into(Tid),
    /// The grant writes held on a thing and whether each applies: moved by one coming or going
    /// (`osis_perm::Changed::held`) or changing its standing (`ops`).
    Held(Tid),
    /// The set of things known to the timeline.
    Things,
    /// Whether the timeline knows a thing (its record or a grant write on it held).
    Known(Tid),
    /// Whether a closing part closes a thing (`osis_perm::paths::Changed::closes`).
    Closed(Tid),
    /// The walk's verdicts on a held commit's parts: moved by what `Core::timelines_changed`
    /// names for it (`verdicts_moved`).
    Verdicts(CommitId),
}

impl std::ops::Deref for Timelines {
    type Target = osis_perm::Timeline;
    fn deref(&self) -> &osis_perm::Timeline {
        self.stamps.read_all();
        &self.of
    }
}

/// A thing's grants in the timeline (`Timelines::on`): what is read of them depends on the
/// history of the grants on it alone (spec/validity.md §1: its roster, each actor's
/// standing, the writes applied on them), and on the grant writes held on it (`held`).
pub struct On<'a> {
    tl: &'a osis_perm::Timeline,
    thing: Tid,
    stamps: &'a TlStamps,
}

impl<'a> On<'a> {
    /// The whole timeline, for what depends on more than the thing's grants (a write's
    /// authority): read whole (`Timelines::get`).
    pub fn whole(&self) -> &'a osis_perm::Timeline {
        self.stamps.read(&Read::Whole);
        self.tl
    }
    /// The timeline for what depends on its grants alone: their history (read on `on`) and the
    /// grant writes held on it with their standing (`held`), each stamped so; a reader reads
    /// nothing of another thing's grants through it.
    pub fn grants(&self) -> &'a osis_perm::Timeline {
        self.stamps.read(&Read::Held(self.thing));
        self.tl
    }
    /// The grant writes held on it, applied or not (`Timeline::held_on`).
    pub fn held(&self) -> impl Iterator<Item = (osis_perm::WriteId, &'a RoleCommit, &'a osis_perm::GrantOp)> + 'a {
        self.stamps.read(&Read::Held(self.thing));
        let (tl, thing) = (self.tl, self.thing);
        tl.held_on_owned(thing)
    }
    /// Those of actor `h` (`Timeline::held_on_by`).
    pub fn held_by(&self, h: Actor) -> impl Iterator<Item = (osis_perm::WriteId, &'a RoleCommit, &'a osis_perm::GrantOp)> + 'a {
        self.stamps.read(&Read::Held(self.thing));
        self.tl.held_on_by(self.thing, h)
    }
    /// The actors one of them ever named (`Timeline::actors_into`).
    pub fn actors_held(&self) -> impl Iterator<Item = &'a Actor> + 'a {
        self.stamps.read(&Read::Held(self.thing));
        self.tl.actors_into(&self.thing)
    }
    /// Whether one of them applies (`Timeline::is_applied`).
    pub fn is_applied(&self, w: &osis_perm::WriteId) -> bool {
        self.stamps.read(&Read::Held(self.thing));
        self.tl.is_applied(w)
    }
    /// The lowering whose drops hold grant write `w` (`Timeline::dropped_by`).
    pub fn dropped_by(&self, w: &osis_perm::WriteId) -> Option<osis_base::CommitId> {
        self.stamps.read(&Read::Held(self.thing));
        self.tl.dropped_by(w)
    }
    /// `actor`'s grant on it just before `point` (`None`: now).
    pub fn grant_at(&self, actor: &Actor, point: Option<osis_perm::Point>) -> Option<osis_perm::Grant> {
        self.tl.edges_at(point).get(actor, &self.thing).copied()
    }
    /// `actor`'s grant on it as the commit at `point` leaves it, its own grant writes applied
    /// (its record grant where nothing wrote it), none where a closing part closed `actor` there.
    pub fn grant_after(&self, actor: &Actor, point: osis_perm::Point) -> Option<osis_perm::Grant> {
        if let Some(a) = actor.thing() {
            self.stamps.read(&Read::Closed(a));
        }
        let k = osis_perm::paths::Key { part: u32::MAX, ..osis_perm::timeline::key_of(point) };
        let paths = self.tl.paths();
        paths.value_before(actor, &self.thing, &k).filter(|_| !actor.thing().is_some_and(|a| paths.closed_by_part(&a, Some((&k, k.ts)))))
    }
    /// Its actors by their current grants, its record grant included while it stands.
    pub fn actors(&self) -> Vec<(Actor, osis_perm::Grant)> {
        self.tl.edges_at(None).actors(&self.thing).map(|(m, e)| (*m, *e)).collect()
    }
    /// The grants on it of things that closed, but for that (`Timeline::grants_of_closed`).
    pub fn grants_of_closed(&self) -> Vec<(Tid, osis_perm::Grant)> {
        self.stamps.read(&Read::Held(self.thing));
        self.tl.actors_into(&self.thing).filter_map(Actor::thing).for_each(|m| self.stamps.read(&Read::Closed(m)));
        self.tl.grants_of_closed(&self.thing)
    }
    /// Its roster at `at` (`Timeline::roster`).
    pub fn roster(&self, at: osis_perm::At) -> BTreeMap<Actor, osis_perm::Grant> {
        self.tl.roster(&self.thing, at)
    }
    /// The grant write on it in force for `actor` (`Timeline::in_force`).
    pub fn in_force(&self, actor: &Actor) -> Option<osis_base::CommitId> {
        self.tl.in_force(actor, &self.thing)
    }
    /// The applied grant writes on it (`Timeline::applied_on`).
    pub fn applied(&self) -> impl Iterator<Item = (&'a RoleCommit, &'a osis_perm::GrantOp)> + 'a {
        self.stamps.read(&Read::Held(self.thing));
        let (tl, thing) = (self.tl, self.thing);
        tl.held_on_owned(thing).filter(move |(w, _, _)| tl.is_applied(w)).map(|(_, c, o)| (c, o))
    }
    /// The actors whose grant on it ended by `ts` (`Timeline::ended`).
    pub fn actors_gone(&self, ts: osis_base::Ts) -> BTreeMap<Actor, (bool, Option<osis_perm::Point>, Role)> {
        self.tl.ended(&self.thing, ts)
    }
    /// The actors whose grant on it fell below read by a write (`Timeline::fell_below_read`).
    pub fn actors_below_read(&self) -> BTreeMap<Actor, osis_perm::Point> {
        self.tl.fell_below_read(&self.thing)
    }
    /// The actors whose grant on it is lowered at `ts` (`Timeline::lowered`).
    pub fn actors_lowered(&self, ts: osis_base::Ts) -> BTreeSet<Actor> {
        self.tl.lowered(&self.thing, ts)
    }
    /// The floor of `actor`'s grant on it (`Timeline::floor`).
    pub fn floor(&self, actor: &Actor) -> u64 {
        self.stamps.read(&Read::Held(self.thing));
        self.tl.floor(actor, &self.thing)
    }
    /// Whether held commit `id`, its parts `closes` closing ones, is an end, and whether it stands
    /// (`Timeline::stands`).
    pub fn stands(&self, id: &CommitId, closes: &[u32]) -> bool {
        self.stamps.read(&Read::Held(self.thing));
        self.tl.stands(id, closes)
    }
}

impl Timelines {
    /// The first of `ids` the walk does not hold as `held` reads it now (`Timeline::reads_now`),
    /// unstamped: debug checks that no input of a reading moved without a touch.
    #[cfg(debug_assertions)]
    pub(crate) fn behind<'a>(&self, held: &dyn osis_perm::HeldSet, mut ids: impl Iterator<Item = &'a CommitId>) -> Option<CommitId> {
        ids.find(|c| !self.of.reads_now(held, c)).copied()
    }

    /// Whether a closing part the walk applies closes `thing` (spec/permissions.md §1.5 Close),
    /// read alone.
    pub fn closed(&self, thing: &Tid) -> bool {
        self.stamps.read(&Read::Closed(*thing));
        self.of.paths().closed(thing, None)
    }

    /// The timeline for the walk's verdicts on commit `id`'s parts (its deltas' `judge`, its
    /// closing parts' `status`), read alone (`Read::Verdicts`) where the walk holds the commit;
    /// one it does not hold yet is read whole too, as nothing names it before it comes.
    pub fn verdicts(&self, id: &CommitId) -> &osis_perm::Timeline {
        self.stamps.read(&Read::Verdicts(*id));
        if !self.of.paths().holds(id) {
            self.stamps.read(&Read::Whole);
        }
        &self.of
    }

    /// The timeline for the history of grant `e` (actor, target) up to and at key `ts`: which of
    /// its writes there apply and what each found (`Timeline::applied`, whether it cuts), with
    /// the record grant of its target. Read as a range of its keys (`Stamps::read_range`): a
    /// change of its history at a later key moves nothing here.
    pub fn history_to(&self, e: &(Actor, Tid), ts: osis_base::Ts) -> &osis_perm::Timeline {
        self.stamps.history.read_range(e, 0, ts.to_u64());
        self.stamps.history.read(&Record(e.1));
        &self.of
    }

    /// The held deltas stated through hop `e` (`osis_perm::paths::Paths::through`) received at
    /// or before `ms` (wall clock), as a range by receipt: one received later moves nothing
    /// here. The facts of each (its header, its stated path, its receipt) are its commit's own.
    pub fn stated_to(&self, e: &(Actor, Tid), ms: u64) -> BTreeSet<CommitId> {
        self.stamps.stated.read_range(e, 0, ms);
        self.of.paths().through(&e.0, &e.1)
    }

    /// Commit `id`'s deltas came into the walk stated through `hops`, received at `ms`
    /// (`stated_to`).
    pub(crate) fn stated_came(&mut self, id: CommitId, hops: &[(Actor, Tid)], ms: u64) {
        let mut set = self.stated_by.get(&id).map(|s| (**s).clone()).unwrap_or_default();
        for e in hops {
            if set.insert((*e, ms)) {
                self.changes += 1;
                *self.stated_at.entry((*e, ms)).or_default() += 1;
                self.stamps.stated.wrote_at(e, ms, |_, _| false);
            }
        }
        self.stated_by.insert(id, Arc::new(set));
    }



    /// Commit `id` left the held set: its deltas leave `stated_to`, and the stamps of a range of
    /// receipts no delta holds any more go (`Stamps::wrote_at`).
    pub(crate) fn stated_went(&mut self, id: &CommitId) {
        let Some(set) = self.stated_by.remove(id) else { return };
        self.changes += 1;
        for (e, ms) in set.iter() {
            let left = self.stated_at.get(&(*e, *ms)).map_or(0, |n| n.saturating_sub(1));
            match left {
                0 => self.stated_at.remove(&(*e, *ms)),
                n => self.stated_at.insert((*e, *ms), n),
            };
            let at = &self.stated_at;
            self.stamps.stated.wrote_at(e, *ms, |lo, hi| at.range((*e, lo)..=(*e, hi)).next().is_none());
        }
    }

    /// The walk's verdicts on `ids`' parts moved (`verdicts`).
    pub(crate) fn verdicts_moved(&self, ids: impl Iterator<Item = CommitId>) {
        for id in ids {
            self.stamps.wrote(&Read::Verdicts(id), true);
        }
    }

    /// The timeline where it knows `thing` (a record or a grant write on it held), read whole.
    pub fn get(&self, thing: &Tid) -> Option<&osis_perm::Timeline> {
        self.stamps.read(&Read::Known(*thing));
        if !self.of.knows(thing) {
            return None;
        }
        self.stamps.read(&Read::Whole);
        Some(&self.of)
    }

    /// `thing`'s grants, read alone (`On`). `None` where the timeline does not know it.
    pub fn on(&self, thing: &Tid) -> Option<On<'_>> {
        self.stamps.read(&Read::Known(*thing));
        if !self.of.knows(thing) {
            return None;
        }
        self.stamps.read(&Read::Into(*thing));
        Some(On { tl: &self.of, thing: *thing, stamps: &self.stamps })
    }

    /// Every actor's effective role on `thing` at `at` (`Timeline::roles_on`): a walk back from it
    /// reads the grants on each thing that reaches it and nothing else, so the answer moves with
    /// those alone.
    pub fn roles_on(&self, thing: &Tid, at: osis_perm::At) -> Arc<BTreeMap<Actor, Role>> {
        let roles = match (at.point, at.ts) {
            (None, Some(ts)) => self.roles.at(*thing, ts, || self.of.roles_on_now(thing, ts)).0,
            _ => self.of.roles_on(thing, at),
        };
        self.read_into(thing, &roles);
        roles
    }

    /// Notes a read of the grants on `thing` and on each thing among `roles`.
    fn read_into(&self, thing: &Tid, roles: &BTreeMap<Actor, Role>) {
        for t in roles.keys().filter_map(Actor::thing).chain([*thing]) {
            self.stamps.read(&Read::Into(t));
        }
    }

    /// The grants a stated path rests on (`Timeline::path_hops`): what its things' records say, no grant read.
    pub fn path_hops(&self, key: osis_base::KeyActorId, author: Tid, path: &[Tid], direct: osis_base::format::PathMarks, on: Tid) -> Option<Vec<(Actor, Tid)>> {
        // a record coming to be known moves what is read on its thing
        path.iter().chain([&author, &on]).for_each(|t| self.stamps.read(&Read::Known(*t)));
        self.of.path_hops(key, author, path, direct, on)
    }

    /// The path from thing `node` into `thing` giving `need` on the current grants at `ts`
    /// (`osis_perm::Timeline::ways_now`): the things listed, the hops marked direct, and whether
    /// its last hop is a record grant.
    pub fn path_now(&self, node: &Tid, thing: &Tid, need: osis_perm::Need, ts: osis_base::Ts) -> Option<(Vec<Tid>, osis_base::format::PathMarks, bool)> {
        // the search reads the grants on everything that reaches `thing`
        self.stamps.read(&Read::Whole);
        let (ways, _) = self.ways.at((*thing, need), ts, || {
            let (w, until) = self.of.ways_now(thing, need, ts);
            (Arc::new(w), until)
        });
        ways.path(self.of.records(), node)
    }

    /// Every actor's effective role on `thing` on the current grants at `ts`, and the earliest
    /// `until` before which they hold, read as `roles_on` is.
    pub fn roles_now(&self, thing: &Tid, ts: osis_base::Ts) -> (Arc<BTreeMap<Actor, Role>>, Option<osis_base::Time>) {
        let (roles, until) = self.roles.at(*thing, ts, || self.of.roles_on_now(thing, ts));
        self.read_into(thing, &roles);
        (roles, until)
    }

    /// `actor`'s effective role on `thing` at `at` (`roles_on`).
    pub fn role(&self, actor: &Actor, thing: &Tid, at: osis_perm::At) -> Option<Role> {
        self.roles_on(thing, at).get(actor).copied()
    }

    /// Every thing the timeline knows, read as a set.
    pub fn things(&self) -> BTreeSet<Tid> {
        self.stamps.read(&Read::Things);
        self.of.things()
    }

    /// Stamps what an update changed (`c`).
    fn moved(&mut self, c: &osis_perm::Changed) {
        // the whole of it as role state: a delta coming or going moves no grant write's
        // standing and no grant (what reads a delta's verdict is judged again by `Changed::reached`)
        let w = &c.walk;
        if !c.ops.is_empty() || !c.created.is_empty() || !c.held.is_empty() || !w.grants.is_empty() || !w.cuts.is_empty() || !w.regrant.is_empty() {
            self.stamps.wrote(&Read::Whole, true);
        }
        // an answer moves only where a changed thing reaches its thing: a grant or record into
        // anything else adds or takes no path there
        let into: BTreeSet<Tid> = c.created.iter().copied().chain(c.grants().map(|(_, t)| t)).collect();
        if !into.is_empty() {
            self.ways.retain(|(t, _), w| !into.iter().any(|x| x == t || w.reaches(x)));
            self.roles.retain(|t, r| !into.iter().any(|x| x == t || r.contains_key(&Actor::Thing(*x))));
        }
        // the grant writes held on a thing, and which of them apply: a write that came or went
        // (`held`), one whose standing moved (`ops`). A commit moves nothing of its author's.
        let stood: BTreeSet<Tid> = c.ops.iter().filter_map(|w| self.of.grant_op(w)).map(|(_, _, target)| target).collect();
        for t in c.held.iter().chain(&stood) {
            self.stamps.wrote(&Read::Held(*t), true);
        }
        for t in c.created.iter().copied().chain(c.grants().map(|(_, t)| t)) {
            self.stamps.wrote(&Read::Into(t), true);
        }
        // a thing is known by its record or a grant write on it: both are its held inputs
        for t in &c.known {
            self.stamps.wrote(&Read::Known(*t), true);
        }
        for t in &w.closes {
            self.stamps.wrote(&Read::Closed(*t), true);
        }
        // a grant's history changed from its key on: what read it up to a later key moved
        for (e, k) in &w.grants {
            self.placed(e, k.ts);
        }
        for t in &c.created {
            self.stamps.history.wrote(&Record(*t), self.of.records().link(t).is_some());
        }
        if !c.known.is_empty() {
            self.stamps.wrote(&Read::Things, true);
        }
    }

    /// Grant `e`'s history changed from `ts` on: stamps `ts`, moving what read it up to a later
    /// key. A stamped place goes once no applied write holds it, which a change at or before it
    /// reports (`osis_perm::paths::Changed::grants`): it is stamped again, so an interval holding
    /// no place is stamped a removal and the stamps follow the places held (`Stamps::wrote_at`).
    fn placed(&mut self, e: &(Actor, Tid), ts: osis_base::Ts) {
        let paths = self.of.paths();
        let holds = |p: u64| osis_base::Ts::from_u64(p).is_some_and(|ts| paths.writes_at(&e.0, &e.1, ts));
        let at = ts.to_u64();
        let gone: Vec<u64> = self.placed.range((*e, at)..=(*e, u64::MAX)).map(|(_, p)| *p).filter(|p| *p != at && !holds(*p)).collect();
        for p in &gone {
            self.placed.remove(&(*e, *p));
        }
        match holds(at) {
            true => self.placed.insert((*e, at)),
            false => self.placed.remove(&(*e, at)),
        };
        let placed = &self.placed;
        for p in gone.iter().chain([&at]) {
            self.stamps.history.wrote_at(e, *p, |lo, hi| placed.range((*e, lo)..=(*e, hi)).next().is_none());
        }
    }

    /// Brings the timeline up to the held set (`osis_perm::Timeline::update`): `commits` whose
    /// reading may have changed, `touched` things whose held inputs did.
    pub fn update(&mut self, held: &dyn osis_perm::HeldSet, commits: &BTreeSet<osis_base::CommitId>, touched: &BTreeSet<Tid>) -> osis_perm::Changed {
        self.changes += 1;
        let c = self.of.update(held, commits, touched);
        self.moved(&c);
        c
    }

    /// The timeline changed by `f` in a way that may move any thing's (a trust set switched):
    /// every read moves.
    pub fn change<T>(&mut self, f: impl FnOnce(&mut osis_perm::Timeline) -> T) -> T {
        self.changes += 1;
        self.stamps.wrote_all();
        self.ways.clear();
        self.roles.clear();
        let out = f(&mut self.of);
        // any history may have changed: each place no write holds now goes
        let paths = self.of.paths();
        let gone: Vec<Placed> = self.placed.iter().filter(|(e, p)| !osis_base::Ts::from_u64(*p).is_some_and(|ts| paths.writes_at(&e.0, &e.1, ts))).copied().collect();
        for (e, p) in gone {
            self.placed.remove(&(e, p));
            let placed = &self.placed;
            self.stamps.history.wrote_at(&e, p, |lo, hi| placed.range((e, lo)..=(e, hi)).next().is_none());
        }
        out
    }

    /// The timeline for a reading that changes it and puts it back (`Timeline::forks`).
    pub fn aside(&mut self) -> &mut osis_perm::Timeline {
        self.changes += 1;
        &mut self.of
    }

    /// A point to put the timeline back to (`restore`): a clone of what it holds.
    pub(crate) fn mark(&self) -> TlMark {
        TlMark { of: self.of.clone(), stated_by: self.stated_by.clone(), stated_at: self.stated_at.clone(), placed: self.placed.clone(), changes: self.changes }
    }

    /// Puts back the timeline of mark `m` (the held set put back beside it, `Held::restore`),
    /// dropping the reads of the current grants cached since. Inside the `Undoable` stretch the
    /// caller ends undone, which puts back the stamps of the reads it moved since (`TlStamps`).
    pub(crate) fn restore(&mut self, m: TlMark) {
        if m.changes == self.changes {
            return;
        }
        (self.of, self.stated_by, self.stated_at, self.placed, self.changes) = (m.of, m.stated_by, m.stated_at, m.placed, m.changes);
        self.ways.clear();
        self.roles.clear();
    }
}

/// `from` and everything `next` (pushing the next steps from one) leads to, transitively.
fn walk<T: Ord + Copy>(from: &BTreeSet<T>, next: impl Fn(&T, &mut Vec<T>)) -> BTreeSet<T> {
    let mut out = BTreeSet::new();
    let mut stack: Vec<T> = from.iter().copied().collect();
    while let Some(t) = stack.pop() {
        if out.insert(t) {
            next(&t, &mut stack);
        }
    }
    out
}

/// What a role is read on (layer 1 of the view): this node's own walk (`Timelines`) or one
/// side's (`SideWalk`). Roles depend on the walk and the trust set alone (notes/forks.md,
/// Keys and content on a side: nothing below feeds the walk), so the same rules read either.
pub(crate) trait Walk {
    /// Every actor's effective role on `thing` on the current grants at `ts`, and the earliest
    /// `until` before which they hold (`Timeline::roles_on_now`).
    fn roles_now(&self, thing: &Tid, ts: osis_base::Ts) -> (Arc<BTreeMap<Actor, Role>>, Option<osis_base::Time>);
}

impl Walk for Timelines {
    fn roles_now(&self, thing: &Tid, ts: osis_base::Ts) -> (Arc<BTreeMap<Actor, Role>>, Option<osis_base::Time>) {
        Timelines::roles_now(self, thing, ts)
    }
}
