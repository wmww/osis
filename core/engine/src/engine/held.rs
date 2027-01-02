//! What the engine gives perm (notes/perm.md, The engine), and perm over it. `Held`: the creation records and the grant writes of
//! the held role commits, by commit and by thing, persistent (a mark is a clone, `Held::restore`),
//! remembering what moved since perm last took it (`take_moves`). `Perms`: `osis_perm::Perm` over them.
//!
//! `Held` is made of stamped maps; what is read of perm is stamped by what it can see (`PermStamps`).

use super::maps::{Indexed, JMap, JNested, JSetMap};
use crate::apply::Lack;
use osis_base::memo::Stamps;
use osis_base::{ActorId, CommitId, CreationRecord, Role, SuccessionId, Tid, Ts};
use osis_perm::{Changed, Grant, GrantWrite, Moves, Perm, Side, WriteId};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A commit's place in time: its `ts`, then its author and ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Point {
    pub ts: Ts,
    pub author: ActorId,
    pub commit: CommitId,
}

/// The grant writes of a held role commit, all on `on`.
#[derive(Clone, Debug, PartialEq)]
pub struct Grants {
    pub id: CommitId,
    pub ts: Ts,
    pub author: ActorId,
    pub on: Tid,
    /// Its part on `roles.0`, by index (`WriteId`): one write per actor, in `ops`' order from there on.
    pub ops: Vec<(u32, GrantWrite)>,
}

/// What perm has to take up: the things and actors whose record, and the commits and successions whose reading, may have changed.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Moved {
    pub records: BTreeSet<Tid>,
    pub commits: BTreeSet<CommitId>,
    pub actors: BTreeSet<ActorId>,
    pub successions: BTreeSet<SuccessionId>,
}

#[derive(Clone, Default)]
pub struct Held {
    created: JMap<Tid, CreationRecord>,
    grants: JMap<CommitId, Arc<Grants>>,
    /// `grants` by the thing each is on.
    on: JNested<Tid, CommitId, Arc<Grants>>,
    /// Per actor, the things it is named on, by a grant write or a record, with how often; and the other way.
    named: JNested<ActorId, Tid, usize>,
    names: JSetMap<Tid, ActorId>,
    /// How often something was noted for perm.
    touches: u64,
    /// What perm has to take up (`take_moves`).
    moved: Moved,
    /// Things whose creation record `create` added since `take_records`.
    records: Vec<Tid>,
}

impl std::fmt::Debug for Held {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?} {:?} {:?}", self.created, self.grants, self.named)
    }
}

impl Held {
    // ---- records ----

    /// The record of `t`.
    pub fn created(&self, t: &Tid) -> Option<&CreationRecord> {
        self.created.get(t)
    }
    /// Every thing whose record is held.
    pub fn things(&self) -> impl Iterator<Item = &Tid> {
        self.created.keys()
    }
    /// A cursor over the things whose record is held from now on (`created`).
    pub(crate) fn records_feed(&self) -> osis_base::memo::Feed<Tid> {
        self.created.feed()
    }
    /// A cursor over the things whose record goes from now on.
    pub(crate) fn records_removals(&self) -> osis_base::memo::Removals<Tid> {
        self.created.removals()
    }

    fn set_created(&mut self, t: Tid, r: Option<CreationRecord>) {
        if self.created.get(&t) == r.as_ref() {
            return;
        }
        let admin = r.as_ref().map(|r| r.admin);
        let old = match r {
            Some(r) => self.created.insert(t, r),
            None => self.created.remove(&t),
        };
        if let Some(r) = old {
            self.count(&r.admin, &t, false);
        }
        if let Some(a) = admin {
            self.count(&a, &t, true);
        }
        self.moved.records.insert(t);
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
    pub fn named_on(&self, actor: ActorId) -> impl Iterator<Item = &Tid> {
        self.named.get(&actor).into_iter().flat_map(|x| x.keys())
    }
    /// The actors named so on `thing`.
    pub fn actors_of(&self, thing: &Tid) -> impl Iterator<Item = &ActorId> {
        self.names.get(thing).into_iter().flatten()
    }
    /// The held role commits with a grant write on `t`, of any validity.
    pub fn grants_on(&self, t: &Tid) -> impl Iterator<Item = &Arc<Grants>> {
        self.on.get(t).into_iter().flat_map(|x| x.values())
    }
    /// The grant writes of held commit `id`.
    pub fn grants(&self, id: &CommitId) -> Option<&Arc<Grants>> {
        self.grants.get(id)
    }

    /// The actors that may ever have had `role` on `t`: its mint admin, and any named with it by one that may have
    /// had what giving it takes; of any validity and whatever followed. So a forger is in it only if a member named it, and
    /// held inputs only grow, so it does, whatever the order: use it where "could this author ever have had it" must not
    /// depend on arrival.
    pub fn ever(&self, t: &Tid, role: Role) -> BTreeSet<ActorId> {
        let mut lets: BTreeMap<ActorId, Role> = self.created(t).map(|r| r.admin).into_iter().map(|m| (m, Role::Admin)).collect();
        let mut out: BTreeSet<ActorId> = lets.keys().copied().collect();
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
    fn count(&mut self, actor: &ActorId, t: &Tid, add: bool) {
        let was = self.named.get(actor).and_then(|x| x.get(t).copied()).unwrap_or(0);
        match if add { was + 1 } else { was.saturating_sub(1) } {
            0 => {
                self.named.remove(actor, t);
                self.names.remove(t, actor);
            }
            n => {
                self.named.insert(*actor, *t, n);
                self.names.insert(*t, *actor);
            }
        }
    }

    /// Holds grant writes `c`; an ID is held once: a re-derived commit replaces the earlier.
    pub fn add_grants(&mut self, c: Grants) {
        self.remove(&c.id);
        let c = Arc::new(c);
        c.ops.iter().for_each(|(_, o)| self.count(&o.actor, &c.on, true));
        self.on.insert(c.on, c.id, c.clone());
        self.moved.commits.insert(c.id);
        self.grants.insert(c.id, c);
    }

    // ---- what perm takes ----

    /// Drops the grant writes of the commit with this ID, no longer held. Invariant: perm reads only held
    /// commits (`apply::unindex`), so its held set is a function of the held commits, as an open finds it.
    pub fn remove(&mut self, id: &CommitId) {
        if let Some(c) = self.grants.remove(id) {
            c.ops.iter().for_each(|(_, o)| self.count(&o.actor, &c.on, false));
            self.on.remove(&c.on, id);
            self.moved.commits.insert(*id);
        }
    }

    /// Notes that perm's reading of commit `id` may have changed: an input of `validity::reading` moved, its grant
    /// writes aside (`add_grants`, `remove`).
    pub(super) fn touch_commit(&mut self, _: super::filing::Filing, id: CommitId) {
        self.touches += 1;
        self.moved.commits.insert(id);
    }
    pub fn touch_actor(&mut self, f: ActorId) {
        self.touches += 1;
        self.moved.actors.insert(f);
    }
    pub fn touch_succession(&mut self, s: SuccessionId) {
        self.touches += 1;
        self.moved.successions.insert(s);
    }
    /// Whether a change of the held set waits for perm.
    pub fn is_touched(&self) -> bool {
        self.moved != Moved::default()
    }
    /// What may have changed since the last call.
    pub(crate) fn take_moves(&mut self) -> Moved {
        std::mem::take(&mut self.moved)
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
        let on: BTreeSet<Tid> = self.on.iter().map(|k| *k.0).chain(self.things().copied()).collect();
        on.into_iter().collect()
    }
}

impl Indexed for Held {
    fn commit(&mut self) {
        self.created.commit();
        self.grants.commit();
        self.on.commit();
        self.named.commit();
        self.names.commit();
    }
    fn name(&mut self, _: &'static str) {
        self.created.name("held: records");
        self.grants.name("held: grants");
        self.on.name("held: grants on");
        self.named.name("held: named on");
        self.names.name("held: names");
    }
    fn writes(&self) -> u64 {
        self.created.writes() + self.grants.writes() + self.on.writes() + self.named.writes() + self.names.writes() + self.touches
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
    pub fn keys(&self, actor: &ActorId) -> &Perm {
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
    pub fn words_for(&self, id: &CommitId, author: &ActorId) -> &Perm {
        self.stamps.keys.read(author);
        self.verdicts(id)
    }
    /// Perm for the things on which what succession `id` takes by its date is struck (`Perm::struck_dates`).
    pub fn dates(&self, id: &SuccessionId) -> &Perm {
        self.stamps.verdicts.read(&CommitId::from(*id));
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
    pub fn grants(&self, thing: &Tid, side: Side) -> BTreeMap<ActorId, Grant> {
        if side != Side::Own {
            self.stamps.sides.read(&());
        }
        self.on(thing).grants(thing, side).into_iter().filter_map(|(a, v)| Some((a, *v.first()?))).collect()
    }
    /// `grants`' of `actor`.
    pub fn grant(&self, actor: &ActorId, thing: &Tid, side: Side) -> Option<Grant> {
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
    pub fn could_feed(&self) -> osis_base::memo::Feed<Lack> {
        self.stamps.could.feed()
    }
    /// `lacks`, each with a number that moves as `could_feed` names it.
    pub(crate) fn could_at(&self, lacks: BTreeSet<Lack>) -> Vec<(Lack, u64)> {
        let at = |e: &Lack| {
            self.stamps.could.read(e);
            self.stamps.could.stamp(e)
        };
        lacks.into_iter().map(|e| (e, at(&e))).collect()
    }

    /// Stamps what an update changed: `c`, with the things and actors whose record came or went.
    fn moved(&mut self, c: &Changed, records: &BTreeSet<Tid>, actors: &BTreeSet<ActorId>) {
        let acts = c.parts.iter().filter(|w| self.of.applies(w).is_some()).count() > 0;
        let on: BTreeSet<Tid> = c.grants.keys().chain(c.cuts.keys()).chain(&c.could).map(|e| e.1).chain(records.iter().copied()).collect();
        if !on.is_empty() || acts {
            self.stamps.whole.wrote(&(), true);
        }
        on.iter().for_each(|t| self.stamps.on.wrote(t, true));
        let keys: BTreeSet<ActorId> = c.actors.iter().chain(actors).copied().collect();
        if !keys.is_empty() {
            self.stamps.whole.wrote(&(), true);
        }
        keys.iter().for_each(|f| self.stamps.keys.wrote(f, true));
        // what was refused for these is wanted again (`apply::lacking`); stamps take a key of any type, and a reader of this one asks by `Lack`
        let could = c.could.iter().map(|e| Lack::Grant(e.0, e.1)).chain(keys.iter().map(|f| Lack::Key(*f)));
        could.for_each(|l| self.wanted_again(l));
        // Invariant: content alone moves no side of a fork, or each delivery would judge everything again for as long as one stands
        let roles = acts || !on.is_empty() || !keys.is_empty() || !c.could.is_empty() || !c.named.is_empty();
        if roles {
            self.sides_moved(true);
        }
    }

    /// What was refused lacking `l` may be taken now (`could_feed`).
    pub(crate) fn wanted_again(&self, l: Lack) {
        self.stamps.could.wrote_added(&l, true, true);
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
        m.successions.iter().for_each(|s| self.wanted_again(Lack::Set(s.id)));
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
    /// undone, which moves again what read it since (`PermStamps`).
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
