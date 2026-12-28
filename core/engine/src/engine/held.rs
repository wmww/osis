//! What the engine gives perm (notes/engine-roles.md), and perm over it. `Held`: the creation records, the grant writes and
//! the successions of the held role commits, by commit and by thing, persistent (a mark is a clone, `Held::restore`),
//! remembering what moved since perm last took it (`take_moves`). `Perms`: `osis_perm::Perm` over them.
//!
//! Reads and changes are stamped for memos (`memo::Stamps`): a record by its thing (`created`), all else per key of each
//! map (`Row`), and what is read of perm by what it can see (`Read`).

use super::maps::Indexed;
use imbl::{OrdMap, OrdSet};
use osis_base::memo::Stamps;
use osis_base::{ActorKey, ActorKeyId, CommitId, CreationRecord, Role, Tid, Ts};
use osis_schema::core_types::Gives;
use osis_perm::{Changed, Grant, GrantWrite, Moves, Perm, Side, WriteId};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A commit's place in time: its `ts`, then its author and ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Point {
    pub ts: Ts,
    pub node: Tid,
    pub commit: CommitId,
}

/// The grant writes of a held role commit, all on `on`.
#[derive(Clone, Debug, PartialEq)]
pub struct Grants {
    pub id: CommitId,
    pub ts: Ts,
    pub author: Tid,
    pub on: Tid,
    /// Its part on `roles.0`, by index (`WriteId`): one write per actor, in `ops`' order from there on.
    pub ops: Vec<(u32, GrantWrite)>,
}

/// A held succession, with what it gives.
#[derive(Clone, Debug)]
pub struct Successor {
    pub it: osis_perm::Succession,
    pub gives: Gives,
    /// Its body holds what those behind its actor alone open.
    pub tells: bool,
}

impl Successor {
    /// The public halves of the keys it gives.
    pub fn keys(&self) -> impl Iterator<Item = &ActorKey> {
        let (set, pair) = match &self.gives {
            Gives::Whole(k) => (Some(k), None),
            Gives::Lower { write, read } => (None, Some([Some(write), read.as_ref()])),
            Gives::Nothing => (None, None),
        };
        set.into_iter().flat_map(|s| s.keys().map(|x| x.1)).chain(pair.into_iter().flatten().flatten())
    }
}

#[derive(Clone, Default)]
pub struct Held {
    created: OrdMap<Tid, CreationRecord>,
    grants: OrdMap<CommitId, Arc<Grants>>,
    /// (Thing, commit) of each of `grants`.
    on: OrdSet<(Tid, CommitId)>,
    /// (Actor, thing) it is named on, by a grant write or a record, with how often; and the other way.
    named: OrdMap<(Tid, Tid), usize>,
    names: OrdSet<(Tid, Tid)>,
    /// Mint admin, thing.
    minted: OrdSet<(Tid, Tid)>,
    successions: OrdMap<CommitId, Arc<Successor>>,
    /// (Actor, succession).
    of_actor: OrdSet<(Tid, CommitId)>,
    /// The keys these give.
    keys: OrdMap<(Tid, ActorKeyId, CommitId), ActorKey>,
    changes: u64,
    /// What perm has to take up (`take_moves`).
    records_moved: BTreeSet<Tid>,
    commits_moved: BTreeSet<CommitId>,
    /// Things whose creation record `create` added since `take_records`.
    records: Vec<Tid>,
    /// Stamps `created`, per thing.
    records_read: HeldStamps,
    /// Stamps everything else (`Row`).
    rest: HeldStamps,
}

impl std::fmt::Debug for Held {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?} {:?} {:?} {:?} {:?} {:?}", self.created, self.grants, self.named, self.minted, self.successions, self.of_actor)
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
    /// The grant writes on a thing.
    On(&'a Tid),
    /// What an actor is named on.
    Actor(&'a Tid),
    /// The actors named on a thing.
    Names(&'a Tid),
    Minted(&'a Tid),
    /// The successions of an actor.
    Unit(&'a Tid),
    Id(&'a CommitId),
}

const LOW: [u8; 24] = [0; 24];
const HIGH: [u8; 24] = [0xff; 24];

/// The entries of a pair set whose first is `a`.
fn of<'s>(s: &'s OrdSet<(Tid, Tid)>, a: &Tid) -> impl Iterator<Item = &'s Tid> + use<'s> {
    s.range((*a, Tid::from_bytes(LOW))..=(*a, Tid::from_bytes(HIGH))).map(|x| &x.1)
}

fn commits_of<'s>(s: &'s OrdSet<(Tid, CommitId)>, a: &Tid) -> impl DoubleEndedIterator<Item = &'s CommitId> + use<'s> {
    s.range((*a, CommitId([0; 32]))..=(*a, CommitId([0xff; 32]))).map(|x| &x.1)
}

impl Held {
    // ---- records ----

    /// The record of `t`.
    pub fn created(&self, t: &Tid) -> Option<&CreationRecord> {
        self.records_read.read(t);
        self.created.get(t)
    }
    /// Every thing whose record is held.
    pub fn things(&self) -> impl Iterator<Item = &Tid> {
        self.records_read.read_all();
        self.created.keys()
    }
    /// The held things whose record names `t` as mint admin.
    pub fn mint_admin_of(&self, t: &Tid) -> impl Iterator<Item = &Tid> {
        self.rest.read(&Row::Minted(t));
        of(&self.minted, t)
    }
    /// A cursor over the things whose record is held from now on (`created`).
    pub(crate) fn records_feed(&self) -> osis_base::memo::Feed<Tid> {
        self.records_read.feed()
    }
    /// A cursor over the things whose record goes from now on.
    pub(crate) fn records_removals(&self) -> osis_base::memo::Removals<Tid> {
        self.records_read.removals()
    }

    fn set_created(&mut self, t: Tid, r: Option<CreationRecord>) {
        self.changes += 1;
        let old = self.created.get(&t).cloned();
        match &r {
            Some(_) => self.records_read.wrote_added(&t, true, old.is_none()),
            None if old.is_some() => self.records_read.wrote_removed(&t),
            None => {}
        }
        if old == r {
            return;
        }
        let up = |r: &Option<CreationRecord>| r.as_ref().and_then(CreationRecord::mint_admin);
        if let Some(m) = up(&old) {
            self.minted.remove(&(m, t));
            self.rest.wrote(&Row::Minted(&m), of(&self.minted, &m).next().is_some());
            self.count(&m, &t, false);
        }
        if let Some(m) = up(&r) {
            self.minted.insert((m, t));
            self.rest.wrote(&Row::Minted(&m), true);
            self.count(&m, &t, true);
        }
        match r {
            Some(r) => self.created.insert(t, r),
            None => self.created.remove(&t),
        };
        self.rest.wrote(&Row::Unit(&t), self.created.contains_key(&t));
        self.records_moved.insert(t);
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
    /// `t`'s record counts as arrived again: its destruction fell, and what awaited it is judged again.
    pub fn record_back(&mut self, t: Tid) {
        self.records.push(t);
    }
    /// Things whose creation record was added since the last call.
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

    // ---- grant writes ----

    /// The things `actor` is named on: by a grant write, of any validity, or as mint admin.
    pub fn named_on(&self, actor: Tid) -> impl Iterator<Item = &Tid> {
        self.rest.read(&Row::Actor(&actor));
        self.named.range((actor, Tid::from_bytes(LOW))..=(actor, Tid::from_bytes(HIGH))).map(|(k, _)| &k.1)
    }
    /// The actors named so on `thing`.
    pub fn actors_of(&self, thing: &Tid) -> impl Iterator<Item = &Tid> {
        self.rest.read(&Row::Names(thing));
        of(&self.names, thing)
    }
    /// The held role commits with a grant write on `t`, of any validity.
    pub fn grants_on(&self, t: &Tid) -> impl Iterator<Item = &Arc<Grants>> {
        self.rest.read(&Row::On(t));
        commits_of(&self.on, t).filter_map(|c| self.grants.get(c))
    }
    /// The grant writes of held commit `id`.
    pub fn grants(&self, id: &CommitId) -> Option<&Arc<Grants>> {
        self.rest.read(&Row::Id(id));
        self.grants.get(id)
    }

    /// The actors that may ever have had `role` on `t`: its mint admin or itself, and any named with it by one that may have
    /// had what giving it takes; of any validity and whatever followed. So a forger is in it only if a member named it, and
    /// held inputs only grow, so it does, whatever the order: use it where "could this author ever have had it" must not
    /// depend on arrival.
    pub fn ever(&self, t: &Tid, role: Role) -> BTreeSet<Tid> {
        let mint = self.created(t).map(|r| r.mint_admin().unwrap_or(*t));
        let mut lets: BTreeMap<Tid, Role> = mint.into_iter().map(|m| (m, Role::Admin)).collect();
        let mut out: BTreeSet<Tid> = lets.keys().copied().collect();
        loop {
            let n = (out.len(), lets.clone());
            for c in self.grants_on(t) {
                let Some(&most) = lets.get(&c.author) else { continue };
                for (a, g) in c.ops.iter().filter_map(|(_, o)| Some((o.actor, o.value?))).filter(|(_, g)| g.role <= most) {
                    out.extend((g.role >= role).then_some(a));
                    if g.lets_grant() && lets.get(&a).is_none_or(|r| *r < g.role) {
                        lets.insert(a, g.role);
                    }
                }
            }
            if n == (out.len(), lets.clone()) {
                return out;
            }
        }
    }

    /// Adds or takes one naming of `actor` on `t`.
    fn count(&mut self, actor: &Tid, t: &Tid, add: bool) {
        let k = (*actor, *t);
        let was = self.named.get(&k).copied().unwrap_or(0);
        match if add { was + 1 } else { was.saturating_sub(1) } {
            0 => {
                self.named.remove(&k);
                self.names.remove(&(*t, *actor));
            }
            n => {
                self.named.insert(k, n);
                self.names.insert((*t, *actor));
            }
        }
        let there = self.named.range((*actor, Tid::from_bytes(LOW))..=(*actor, Tid::from_bytes(HIGH))).next().is_some();
        self.rest.wrote(&Row::Actor(actor), there);
        self.rest.wrote(&Row::Names(t), of(&self.names, t).next().is_some());
    }

    fn file(&mut self, c: &Grants, add: bool) {
        self.changes += 1;
        for (_, o) in &c.ops {
            self.count(&o.actor, &c.on, add);
        }
        if add { self.on.insert((c.on, c.id)) } else { self.on.remove(&(c.on, c.id)) };
        self.rest.wrote(&Row::On(&c.on), commits_of(&self.on, &c.on).next().is_some());
        self.rest.wrote(&Row::Id(&c.id), add);
        self.commits_moved.insert(c.id);
    }

    /// Holds grant writes `c`; an ID is held once: a re-derived commit replaces the earlier.
    pub fn add_grants(&mut self, c: Grants) {
        self.remove(&c.id);
        self.file(&c, true);
        self.grants.insert(c.id, Arc::new(c));
    }

    // ---- successions ----

    /// Holds succession `s`.
    pub fn add_succession(&mut self, s: Successor) {
        self.changes += 1;
        let (f, id) = (s.it.actor, s.it.id);
        self.of_actor.insert((f, id));
        self.keys.extend(s.keys().map(|k| ((f, k.id(), id), k.clone())));
        self.successions.insert(id, Arc::new(s));
        self.rest.wrote(&Row::Unit(&f), true);
        self.rest.wrote(&Row::Id(&id), true);
        self.commits_moved.insert(id);
    }
    /// The held successions of `actor`, whatever comes of them.
    pub fn successions(&self, actor: &Tid) -> impl Iterator<Item = &Arc<Successor>> {
        self.rest.read(&Row::Unit(actor));
        commits_of(&self.of_actor, actor).filter_map(|c| self.successions.get(c))
    }
    /// The public halves of the keys `actor` was ever given: by its record and each held succession.
    pub fn keys_of(&self, actor: &Tid) -> BTreeMap<ActorKeyId, ActorKey> {
        self.rest.read(&Row::Unit(actor));
        let first = self.created(actor).and_then(CreationRecord::keys).into_iter().flat_map(|s| s.keys().map(|x| x.1.clone()).collect::<Vec<_>>());
        first.chain(self.successions(actor).flat_map(|s| s.keys().cloned())).map(|k| (k.id(), k)).collect()
    }
    /// The one of them with this ID.
    pub fn key_of(&self, actor: &Tid, key: &ActorKeyId) -> Option<&ActorKey> {
        self.rest.read(&Row::Unit(actor));
        let first = self.created(actor).and_then(CreationRecord::keys).into_iter().flat_map(|s| s.keys()).map(|x| x.1).find(|k| k.id() == *key);
        first.or_else(|| self.keys.range((*actor, *key, CommitId([0; 32]))..=(*actor, *key, CommitId([0xff; 32]))).next().map(|x| x.1))
    }

    // ---- what perm takes ----

    /// The succession held under this ID.
    pub fn succession(&self, id: &CommitId) -> Option<&Arc<Successor>> {
        self.rest.read(&Row::Id(id));
        self.successions.get(id)
    }

    /// Drops the grant writes, or the succession, of the commit with this ID, no longer held. Invariant: perm reads only held
    /// commits (`apply::unindex`), so its held set is a function of the held commits, as an open finds it.
    pub fn remove(&mut self, id: &CommitId) {
        if let Some(c) = self.grants.remove(id) {
            self.file(&c, false);
        }
        if let Some(s) = self.successions.remove(id) {
            self.changes += 1;
            self.of_actor.remove(&(s.it.actor, *id));
            s.keys().for_each(|k| _ = self.keys.remove(&(s.it.actor, k.id(), *id)));
            self.rest.wrote(&Row::Unit(&s.it.actor), self.created.contains_key(&s.it.actor));
            self.commits_moved.insert(*id);
        }
    }

    /// Notes that perm's reading of commit `id` may have changed (it was indexed or unindexed, or an input of
    /// `validity::reading` moved).
    pub fn touch_commit(&mut self, id: CommitId) {
        self.changes += 1;
        self.commits_moved.insert(id);
    }
    /// Whether a change of the held set waits for perm.
    pub fn is_touched(&self) -> bool {
        !self.records_moved.is_empty() || !self.commits_moved.is_empty()
    }
    /// The things whose record, and the commits whose reading, may have changed since the last call.
    pub fn take_moves(&mut self) -> (BTreeSet<Tid>, BTreeSet<CommitId>) {
        (std::mem::take(&mut self.records_moved), std::mem::take(&mut self.commits_moved))
    }

    /// Puts back the held set of `old` (a clone taken at a mark, `Core::rollback_to`, where perm was up to it), keeping the
    /// queue others take from (`take_records`). Perm is put back beside it (`Perms::restore`).
    pub(crate) fn restore(&mut self, old: Held) {
        let records = std::mem::take(&mut self.records);
        *self = old;
        self.records = records;
    }

    /// Things with a held grant write or record.
    pub fn all_things(&self) -> Vec<Tid> {
        self.rest.read_all();
        let on: BTreeSet<Tid> = self.on.iter().map(|k| k.0).chain(self.things().copied()).collect();
        on.into_iter().collect()
    }
}

impl Indexed for Held {
    fn commit(&mut self) {}
    fn writes(&self) -> u64 {
        self.changes
    }
}

/// Perm over the held set (`State::perm`), its reads stamped at the grain each sees (`Read`). Persistent: a rollback puts back
/// a mark's (`mark`, `restore`).
#[derive(Clone, Default)]
pub struct Perms {
    of: Perm,
    /// Its count of changes: equal at a mark and now, nothing changed between.
    changes: u64,
    /// The things pending (`Perm::pending`), and whether a side may read otherwise than the node's own, as last worked out.
    pending: Arc<BTreeSet<Tid>>,
    sided: bool,
    stamps: PermStamps,
}

/// A point `Perms::restore` puts it back to.
pub(crate) struct PermMark {
    of: Perm,
    pending: Arc<BTreeSet<Tid>>,
    sided: bool,
    changes: u64,
}

/// `Perms`' stamps, a table per kind of read (`Read`), each named for it (`Effects` causes); put back by value
/// (`Stamps::restored`) with it.
#[derive(Clone)]
struct PermStamps {
    whole: Stamps,
    on: Stamps,
    could: Stamps,
    keys: Stamps,
    sides: Stamps,
    verdicts: Stamps,
}

impl Default for PermStamps {
    fn default() -> Self {
        let named = |n| Stamps::named(n).restored();
        PermStamps { whole: named("perm: whole"), on: named("perm: on"), could: named("perm: could"), keys: named("perm: keys"), sides: named("perm: sides"), verdicts: named("perm: verdicts") }
    }
}

impl PermStamps {
    fn all(&self) -> [&Stamps; 6] {
        [&self.whole, &self.on, &self.could, &self.keys, &self.sides, &self.verdicts]
    }
}

impl std::ops::Deref for Perms {
    type Target = Perm;
    /// Perm, read whole.
    fn deref(&self) -> &Perm {
        self.stamps.all().into_iter().for_each(Stamps::read_all);
        &self.of
    }
}

impl Perms {
    /// Perm unstamped: for what gives it its moves and reads what they changed.
    pub(crate) fn peek(&self) -> &Perm {
        &self.of
    }
    /// Perm for what depends on the grants of `thing` alone: its record, the grant writes held on it and how each stands.
    pub fn on(&self, thing: &Tid) -> &Perm {
        self.stamps.on.read(thing);
        &self.of
    }
    /// Perm for what depends on the keys of `actor` alone, its record and successions and which it goes by here.
    pub fn keys(&self, actor: &Tid) -> &Perm {
        self.stamps.keys.read(actor);
        &self.of
    }
    /// Perm for its verdicts on commit `id`'s parts, read alone where it holds the commit; one it does not hold yet is read
    /// whole, as nothing names it before it comes.
    pub fn verdicts(&self, id: &CommitId) -> &Perm {
        self.stamps.verdicts.read(id);
        if !self.of.holds(id) {
            self.stamps.whole.read(&());
        }
        &self.of
    }
    /// Perm for what is to be said for commit `id` of `author` (`Perm::fell_to`, `Perm::unsaid`): its verdicts, and its author's
    /// keys. Invariant: a word is owed against a rival this node does not go by too, which moves no verdict here.
    pub fn words_for(&self, id: &CommitId, author: &Tid) -> &Perm {
        self.stamps.keys.read(author);
        self.verdicts(id)
    }
    /// Perm for the things on which what succession `id` takes by its date is struck (`Perm::struck_dates`).
    pub fn dates(&self, id: &CommitId) -> &Perm {
        self.stamps.verdicts.read(id);
        &self.of
    }
    /// Perm to ask what may be on some side (`osis_perm::Side`); none while its own reading says all.
    pub fn unsettled(&self) -> Option<&Perm> {
        self.stamps.sides.read(&());
        self.sided.then_some(&self.of)
    }
    /// The things pending on a fork or a hidden role commit (`Perm::pending`).
    pub fn pending(&self) -> &BTreeSet<Tid> {
        self.stamps.sides.read(&());
        &self.pending
    }

    /// What each actor is granted on `thing` in the end, read as `side`: of several values the highest.
    pub fn grants(&self, thing: &Tid, side: Side) -> BTreeMap<Tid, Grant> {
        if side != Side::Own {
            self.stamps.sides.read(&());
        }
        self.on(thing).grants(thing, side).into_iter().filter_map(|(a, v)| Some((a, *v.first()?))).collect()
    }
    /// `grants`' of `actor`.
    pub fn grant(&self, actor: &Tid, thing: &Tid, side: Side) -> Option<Grant> {
        if side != Side::Own {
            self.stamps.sides.read(&());
        }
        self.on(thing).values(actor, thing, None, side).first().copied()
    }

    /// Perm's verdicts on `ids`' parts moved (`verdicts`).
    pub(crate) fn verdicts_moved(&self, ids: impl Iterator<Item = CommitId>) {
        ids.for_each(|id| self.stamps.verdicts.wrote(&id, true));
    }

    /// A cursor over the grants a write of which comes or goes as one that could have applied from now on: what a refused role
    /// commit waits for (`Ingested::Refused`).
    pub fn could_feed(&self) -> osis_base::memo::Feed<(Tid, Tid)> {
        self.stamps.could.feed()
    }
    /// `grants`, each with a number that moves as `could_feed` names it.
    pub(crate) fn could_at(&self, grants: BTreeSet<(Tid, Tid)>) -> Vec<((Tid, Tid), u64)> {
        let at = |e: &(Tid, Tid)| {
            self.stamps.could.read(e);
            self.stamps.could.stamp(e)
        };
        grants.into_iter().map(|e| (e, at(&e))).collect()
    }

    /// Stamps what an update changed: `c`, with the things and actors whose record came or went.
    fn moved(&mut self, c: &Changed, records: &BTreeSet<Tid>, actors: &BTreeSet<Tid>) {
        let acts = c.parts.iter().filter(|w| self.of.applies(w).is_some()).count() > 0;
        let on: BTreeSet<Tid> = c.grants.keys().chain(c.cuts.keys()).chain(&c.could).map(|e| e.1).chain(records.iter().copied()).collect();
        if !on.is_empty() || acts {
            self.stamps.whole.wrote(&(), true);
        }
        on.iter().for_each(|t| self.stamps.on.wrote(t, true));
        c.could.iter().for_each(|e| self.stamps.could.wrote_added(e, true, true));
        let keys: BTreeSet<Tid> = c.actors.iter().chain(actors).copied().collect();
        if !keys.is_empty() {
            self.stamps.whole.wrote(&(), true);
        }
        keys.iter().for_each(|f| self.stamps.keys.wrote(f, true));
        // what was refused for its author's keys is wanted again (`apply::lacking`)
        keys.iter().for_each(|f| self.stamps.could.wrote_added(&(*f, *f), true, true));
        // Invariant: content alone moves no side of a fork, or each delivery would judge everything again for as long as one stands
        let roles = acts || !on.is_empty() || !keys.is_empty() || !c.could.is_empty() || !c.named.is_empty();
        if roles {
            self.sides_moved(true);
        }
    }

    /// Works out what is pending again, and whether there are sides, as the trust moves too; `moved`: what may be on some side may read otherwise
    /// besides.
    fn sides_moved(&mut self, moved: bool) {
        let (pending, sided) = (Arc::new(self.of.pending()), self.of.unsettled() || !self.of.hidden().is_empty());
        if *pending != *self.pending || sided != self.sided || moved && sided {
            self.stamps.sides.wrote(&(), true);
        }
        (self.pending, self.sided) = (pending, sided);
    }

    /// Takes in what moved (`Perm::sync`), `actors` those whose record or successions did.
    pub(crate) fn update(&mut self, m: &Moves<'_>, carriers: &BTreeMap<CommitId, Vec<WriteId>>) -> Changed {
        self.changes += 1;
        let c = self.of.sync(m, carriers);
        let records = m.records.iter().map(|r| r.0).collect();
        // (a succession that goes is known to perm alone: its actor is among `Changed::actors`)
        let actors = m.actors.iter().map(|a| a.0).chain(m.successions.iter().map(|s| s.actor)).collect();
        self.moved(&c, &records, &actors);
        c
    }

    /// Perm changed by `f` in a way that may move any read (its trust, a choice).
    pub(crate) fn change(&mut self, f: impl FnOnce(&mut Perm) -> Changed) -> Changed {
        self.changes += 1;
        let c = f(&mut self.of);
        let moved = c != Changed::default();
        if moved {
            self.stamps.all().into_iter().for_each(Stamps::wrote_all);
        }
        self.sides_moved(moved);
        c
    }

    /// A point to put it back to (`restore`): a clone of what it holds.
    pub(crate) fn mark(&self) -> PermMark {
        PermMark { of: self.of.clone(), pending: self.pending.clone(), sided: self.sided, changes: self.changes }
    }
    /// Puts back mark `m` (the held set put back beside it, `Held::restore`), inside the `Undoable` stretch the caller ends
    /// undone, which puts back the stamps of the reads it moved since (`PermStamps`).
    pub(crate) fn restore(&mut self, m: PermMark) {
        if m.changes != self.changes {
            (self.of, self.pending, self.sided, self.changes) = (m.of, m.pending, m.sided, m.changes);
        }
    }

    /// The first of `commits` perm does not hold as given now, unstamped: debug checks that no input of a reading moved
    /// without a touch.
    #[cfg(debug_assertions)]
    pub(crate) fn behind(&self, commits: impl Iterator<Item = (osis_perm::Commit, Vec<WriteId>)>) -> Option<CommitId> {
        // (one with a grant write or a word perm never says it reads so)
        let told = |c: &osis_perm::Commit| c.word.is_none() && !c.parts.iter().any(|p| matches!(p.kind, osis_perm::PartKind::Grant(_)));
        commits.filter(|(c, by)| told(c) && !self.of.reads(c, by)).map(|x| x.0.id).next()
    }
}
