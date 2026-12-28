//! What is derived of things' keys (spec/keys.md §1, §2, §4): per thing, the role commits held as their
//! bases name each other, its keys as what counts leaves them, its grants as keys read it, and the
//! keys this node opens there. What is derived of actors' keys: `keys::seeds`. Every answer is a function of the state, kept while what it read
//! stands.

use super::Secret;
use crate::engine::{State, thing_run};
use osis_base::memo::{Cutoff, Memo};
use osis_base::{ActorKeyId, CommitId, KeyId, Role, Tid};
use osis_commit::RoleHead;
use osis_crypto::{ReadKey, Secret32};
use osis_perm::{Side, WriteId};
use osis_keys::{Actors, Counts, Grants, Readers, RoleLog, Said, Seal, ThingKeys, Why};
use std::collections::{BTreeMap, BTreeSet};
use std::convert::Infallible;
use std::sync::Arc;

crate::engine::declare::derived! {
shared
/// What is kept of each thing's keys as read.
pub(crate) struct Views {
    /// `State::actor_view`.
    pub(crate) actor: Memo<Tid, Arc<osis_keys::ActorView>> = "keys: an actor's",
    /// `State::node_actors`.
    pub(crate) behind: Cutoff<(), Arc<BTreeMap<Tid, Role>>> = "keys: whom the node is",
    /// `State::secrets_of`.
    pub(crate) secrets: Memo<Tid, super::seeds::Pairs> = "keys: an actor's seeds",
    /// `State::pair_of`.
    pub(crate) pairs: Memo<(Tid, ActorKeyId), super::seeds::Pairs> = "keys: a seed's pairs",
    /// `State::seals_of`.
    pub(crate) seals: Cutoff<Tid, Arc<osis_keys::SealsOf>> = "keys: seals of an actor's seeds",
    /// `State::actors_of`.
    pub(crate) actors: Cutoff<Tid, BTreeSet<Tid>> = "keys: a thing's actors",
    /// `State::names`.
    pub(crate) names: Cutoff<Tid, BTreeSet<Tid>> = "keys: whom a thing names",
    /// `State::inner_author_in`.
    pub(crate) inner_authors_in: Cutoff<(osis_perm::InnerAuthor, Role), bool> = "keys: who is in",
    /// `State::role_reading`.
    readings: Memo<Tid, Arc<Reading>> = "keys: role commits",
    /// `State::seeds_due`.
    pub(crate) seeds_due: Cutoff<(Tid, Tid), BTreeMap<Role, super::seeds::SeedDue>> = "keys: an actor's due",
    /// `State::thing_keys`.
    rows: Cutoff<Tid, Arc<ThingKeys>> = "keys: row",
    /// `State::keys_may`.
    may: Memo<Tid, Arc<ThingKeys>> = "keys: on some side",
    /// `State::key_readers`.
    readers: Cutoff<Tid, Arc<Readers>> = "keys: readers",
    /// `State::derived_keys`.
    derived: Memo<Tid, Arc<BTreeMap<KeyId, (ActorKeyId, ReadKey)>>> = "keys: derived",
    /// `State::unspent`.
    unspent: Cutoff<Tid, Arc<Unspent>> = "keys: unspent",
    /// `State::rotation_why`.
    whys: Cutoff<Tid, Option<Why>> = "keys: due",
}
}

impl Views {
    /// Every row due now, for a view published now (`memo::Cutoff::freeze`).
    pub(crate) fn freeze(&self, due: &mut osis_base::memo::Due) {
        self.behind.freeze(due);
        self.rows.freeze(due);
        self.readers.freeze(due);
        self.unspent.freeze(due);
        self.whys.freeze(due);
        self.seeds_due.freeze(due);
        self.seals.freeze(due);
        self.actors.freeze(due);
        self.names.freeze(due);
        self.inner_authors_in.freeze(due);
    }

    /// Brings the rows up to date (`Engine::follow`): only to keep work small, as a read of one due
    /// refreshes it.
    pub(crate) fn follow(st: &State) {
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.actors, |s, a| Ok(s.read_actors_of(a))));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.names, |s, t| Ok(s.read_names(t))));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.seals, |s, f| Ok(Arc::new(s.read_seals_of(f)))));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.inner_authors_in, |s, (m, l)| Ok(s.read_inner_author_in(m, *l))));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.behind, |s, ()| Ok(s.read_node_actors())));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.readers, |s, t| Ok(Arc::new(s.read_readers(t)))));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.rows, |s, t| Ok(s.read_keys(t))));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.unspent, |s, t| Ok(Arc::new(s.read_unspent(&s.keys_may(t))))));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.whys, |s, t| Ok(s.read_why(t))));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.seeds_due, |s, (a, f)| Ok(s.read_seeds_due(a, f))));
    }
}

/// The held role commits of one thing as this node reads them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Reading {
    log: RoleLog,
    /// The ends among them that do not stand.
    fallen: BTreeSet<CommitId>,
    /// The keys their headers supersede: heard of, however little of them is held.
    superseded: BTreeSet<KeyId>,
    /// What they say of keys.
    said: Vec<Said>,
    /// Per key a held record is of, the commits holding it: those that make it count, else all.
    made: BTreeMap<KeyId, BTreeSet<CommitId>>,
}

/// What is kept of a thing's keys (spec/keys.md §9).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Unspent {
    pub(crate) keys: BTreeSet<KeyId>,
    /// `ThingKeys::failing`.
    failing: BTreeMap<CommitId, bool>,
}

/// An answer that cannot fail.
pub(crate) fn sure<T>(r: Result<T, Infallible>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => match e {},
    }
}

impl State {
    /// The held role commits on `t`, with the index of each one's parts.
    pub(crate) fn role_commits(&self, t: &Tid) -> impl Iterator<Item = (CommitId, &crate::engine::Meta)> {
        self.on_thing(t).collect::<Vec<_>>().into_iter().filter_map(|c| Some((c, self.ix.commits.get(&c)?))).filter(|(_, m)| m.header.role.is_some())
    }

    /// Whether held role commit `c` on `t` is an end, and stands where it is one (spec/commits.md §2 Basis), read as `by`.
    fn end(&self, by: Side, t: &Tid, c: &CommitId) -> (bool, bool) {
        let perm = self.perm().unsettled().filter(|_| by != Side::Own).unwrap_or_else(|| self.perm().on(t));
        let ends: Vec<WriteId> = self.writes_of(c).into_iter().map(|x| x.0).filter(|w| perm.end(w)).collect();
        (!ends.is_empty(), ends.iter().all(|w| perm.end_stands(w, by)))
    }

    /// The grant writes of held commit `c`.
    pub(crate) fn writes_of(&self, c: &CommitId) -> Vec<(WriteId, osis_perm::GrantWrite)> {
        self.ix.held.grants(c).map(|g| g.ops.iter().map(|(i, o)| (WriteId(*c, *i), o.clone())).collect()).unwrap_or_default()
    }

    /// Whether part `ai` of role commit `c` is valid, read as `by`.
    fn key_part_valid(&self, by: Side, c: &CommitId, m: &crate::engine::Meta, ai: usize) -> bool {
        match self.perm().unsettled().filter(|_| by != Side::Own) {
            None => m.valid_at(ai),
            Some(tl) => u32::try_from(ai).ok().and_then(|ai| tl.judge_as(&crate::apply::validity::judged_by(self, tl, by, c, &m.header, &m.view), ai, by)) == Some(osis_perm::Content::Valid),
        }
    }

    /// `t`'s keys as they may stand on some side (spec/keys.md §9): one that counts on some side alone is frozen.
    fn keys_may(&self, t: &Tid) -> Arc<ThingKeys> {
        if self.perm().unsettled().is_none() {
            return self.thing_keys(t);
        }
        self.keys.may.get(t, || self.named(t, self.keys_of_said(&self.read_roles(true, t).said)))
    }

    /// What this node reads of `t`'s role commits.
    pub(crate) fn role_reading(&self, t: &Tid) -> Arc<Reading> {
        self.keys.readings.get(t, || Arc::new(self.read_roles(false, t)))
    }

    /// By this node's own reading, or, where `open`, by what stands on every side, with what may stand on some frozen.
    fn read_roles(&self, open: bool, t: &Tid) -> Reading {
        let (sure, may) = if open { (Side::Surely, Side::May) } else { (Side::Own, Side::Own) };
        let mut unsure = BTreeSet::new();
        let mut out = Reading::default();
        let commits: Vec<(CommitId, &crate::engine::Meta)> = self.role_commits(t).collect();
        let key_part = |m: &crate::engine::Meta| m.view.aspect(t, "keys.0").or_else(|| m.view.aspect(t, "secrets.0"));
        for (c, m) in &commits {
            let Some(r) = &m.header.role else { continue };
            let (end, stands) = self.end(may, t, c);
            out.log.add(*c, r.basis.clone(), r.beside.clone(), end);
            out.superseded.extend(&r.supersedes);
            if end && !stands {
                out.fallen.insert(*c);
            } else if end && open && !self.end(sure, t, c).1 {
                unsure.insert(*c);
            }
        }
        // per key shown, each commit showing it, and those that make it count
        let (mut shown, mut good): (BTreeMap<KeyId, BTreeSet<CommitId>>, BTreeMap<KeyId, BTreeSet<CommitId>>) = Default::default();
        let derived = self.derived_keys(t);
        for (c, m) in &commits {
            let Some(r) = &m.header.role else { continue };
            let part = self.ix.said.get(c);
            let Some(ai) = key_part(m) else { continue };
            let records = part.map(|p| &p.keys.records).into_iter().flatten();
            for (k, _) in records.clone() {
                shown.entry(*k).or_default().insert(*c);
            }
            // a record of a derived key is the key its readers derive, or nothing
            let false_one = |(k, r): (&KeyId, &osis_schema::core_types::KeyRecord)| r.base.is_some_and(|b| derived.values().any(|x| x.0 == b) && !derived.contains_key(k));
            // one superseding a derived key recorded beside it is the thing's second at its first role commit
            let beside = u64::from(records.clone().any(|(_, r)| r.base.is_some()));
            let bounded = records.clone().filter(|(_, r)| r.base.is_none()).all(|(_, r)| out.log.bounds(c, r.n.saturating_sub(beside)));
            let sound = bounded && !records.clone().any(false_one);
            let counts = |by, falls: &dyn Fn(&CommitId) -> bool| match sound && self.key_part_valid(by, c, m, ai) {
                true => out.log.counts(c, |e| !falls(e)),
                false => Counts::No,
            };
            let own = match counts(sure, &|e| out.fallen.contains(e) || unsure.contains(e)) {
                Counts::No if open => counts(may, &|e| out.fallen.contains(e)).min(Counts::Frozen),
                x => x,
            };
            let found = self.ix.found.get(c).cloned().unwrap_or_default();
            if own == Counts::Yes {
                records.for_each(|(k, _)| good.entry(*k).or_default().extend([*c]));
            }
            let gone = m.view.aspect(t, "secrets.0").and_then(|ai| m.dropped(ai)).is_some_and(|d| d.why == crate::engine::DropFor::Spent);
            out.said.push(match part {
                Some(p) => Said { gone, ..Said::of(own, *c, &r.supersedes, &p.keys, &p.seals, found) },
                None => Said { own, supersedes: r.supersedes.clone(), ..Default::default() },
            });
        }
        // what a commit that pends says of keys: they neither count nor fail (spec/keys.md §1 Frozen)
        for c in self.ix.said.by().get(t).into_iter().flatten().filter(|c| !self.ix.commits.contains_key(c)) {
            if let Some(p) = self.ix.said.get(c) {
                p.keys.records.keys().for_each(|k| shown.entry(*k).or_default().extend([*c]));
                out.said.push(Said::of(Counts::Frozen, *c, &[], &p.keys, &p.seals, Default::default()));
            }
        }
        // a key is as good as its best commit (`ThingKeys::of`)
        shown.extend(good);
        out.made = shown;
        out
    }

    /// `t`'s keys as what counts leaves them (spec/keys.md §1 Counts).
    pub(crate) fn thing_keys(&self, t: &Tid) -> Arc<ThingKeys> {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.rows, t, |s, t| Ok(s.read_keys(t))))
    }

    /// `thing_keys` afresh.
    pub(crate) fn read_keys(&self, t: &Tid) -> Arc<ThingKeys> {
        self.named(t, self.keys_of_said(&self.role_reading(t).said))
    }

    fn keys_of_said(&self, said: &[Said]) -> Arc<ThingKeys> {
        let to: BTreeSet<Tid> = said.iter().flat_map(|s| &s.seals).map(|b| b.to.0).collect();
        Arc::new(ThingKeys::of(said, &self.actor_views(to)))
    }

    /// `keys` of `t` with what says which of its keys that fell are tips (spec/keys.md §9): those a held section names,
    /// at a node that does not read `t` all of them.
    fn named(&self, t: &Tid, mut keys: Arc<ThingKeys>) -> Arc<ThingKeys> {
        if keys.failed.is_empty() {
            return keys;
        }
        let sees = self.ix.closure.reads_now(t);
        let named: BTreeSet<KeyId> = keys.failed.keys().filter(|k| !sees || self.ix.opened_under.by().contains_key(&(*t, **k))).copied().collect();
        Arc::make_mut(&mut keys).named = named;
        keys
    }

    /// The reading actors of `t`, each with its floor (spec/keys.md §4, §8): read with no clock.
    pub(crate) fn key_readers(&self, t: &Tid) -> Arc<Readers> {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.readers, t, |s, t| Ok(Arc::new(s.read_readers(t)))))
    }

    pub(crate) fn read_readers(&self, t: &Tid) -> Readers {
        if self.perm().on(t).record(t).is_none() {
            return self.mint_admin(t).map(|m| (m, 0)).into_iter().collect();
        }
        self.grants_now(t).into_iter().filter(|(_, g)| g.role >= Role::Read).map(|(a, g)| (a, g.floor.unwrap_or(0))).collect()
    }

    /// The actors of `t`'s readers, and those its keys were sealed to, as keys read them.
    pub(crate) fn keys_of_actors(&self, t: &Tid, readers: &Readers) -> Actors {
        let sealed = self.thing_keys(t).seals.values().flatten().map(|b| b.0).collect::<Vec<_>>();
        self.actor_views(readers.keys().copied().chain(sealed).chain(self.mint_admin(t)))
    }

    /// The actor whose keys for read `t`'s derive from (spec/keys.md §2): its mint admin, or itself where it is an actor;
    /// none for a thing of a sealed key, or one whose record is not held.
    pub(crate) fn derives_from(&self, t: &Tid) -> Option<Tid> {
        if self.is_actor(t) {
            return Some(*t);
        }
        let m = self.mint_admin(t)?;
        let perm = self.perm().on(t);
        let gave = |g: &std::sync::Arc<crate::engine::held::Grants>| g.ops.iter().any(|(i, o)| o.actor != m && o.value.is_some_and(|v| v.role >= Role::Read) && perm.applies(&WriteId(g.id, *i)) == Some(true));
        let sealed = self.ix.held.grants_on(t).any(gave) || perm.record(t).is_some() && self.role_now(&m, t) < Some(Role::Read) || !self.thing_keys(t).known().is_empty();
        (!sealed).then_some(m)
    }

    /// Whether held commit `c`'s part `ak` on `t` is valid.
    pub(crate) fn part_counts(&self, c: &CommitId, t: &Tid, ak: &str) -> bool {
        self.ix.commits.get(c).is_some_and(|m| m.view.aspect(t, ak).is_some_and(|ai| m.valid_at(ai)))
    }

    // ---- the keys held ----

    /// The secrets this node opened of `t`, one derived now aside.
    pub(crate) fn opened(&self, t: &Tid) -> impl Iterator<Item = (KeyId, &Secret)> {
        self.ix.opened.run(thing_run(t), (*t, KeyId([0; 32]))..).take_while(move |(k, _)| k.0 == *t).map(|(k, v)| (k.1, v))
    }

    /// The actor whose keys for read the first ones of `t` derive from, whatever came since.
    pub(crate) fn derived_from(&self, t: &Tid) -> Option<Tid> {
        if self.is_actor(t) { Some(*t) } else { self.mint_admin(t) }
    }

    /// The keys of `t` derived from the seeds held of its mint admin's keys for read, its own where it is an actor, each
    /// with its base (spec/keys.md §2): none of a thing whose first commit made it a key of its own, as it never was
    /// derived.
    pub(crate) fn derived_keys(&self, t: &Tid) -> Arc<BTreeMap<KeyId, (ActorKeyId, ReadKey)>> {
        self.keys.derived.get(t, || {
            // Invariant (security): anyone may sign a thing's record again beside a key of theirs, so only a valid
            // part says so. One that is not leaves the thing deriving (`derives_from`), and its keys are these
            let own = self.carrying_record(t).any(|(c, _)| self.part_counts(&c, t, "keys.0"));
            let m = if self.is_actor(t) { Some(*t) } else { self.mint_admin(t).filter(|_| !own) };
            let Some(m) = m else { return Arc::default() };
            let read = self.keys_for_read(&m);
            let secrets = self.secrets_of(&m).into_iter().filter(|s| read.contains(&s.id()));
            Arc::new(secrets.map(|s| (s.derive(t), s.id())).map(|(k, base)| (osis_keys::derived_id(t, &base, &k.check(t)), (base, k))).collect())
        })
    }

    /// Key `id` of `t`, where this node holds it.
    pub(crate) fn read_key(&self, t: &Tid, id: &KeyId) -> Option<ReadKey> {
        match self.ix.opened.get(&(*t, *id)) {
            Some(Secret::Key(k, _)) => Some(k.clone()),
            _ => self.derived_keys(t).get(id).map(|x| x.1.clone()),
        }
    }

    /// Every roles secret of `t` held, by itself or by its key.
    pub(crate) fn roles_secrets(&self, t: &Tid) -> Vec<Secret32> {
        let own = self.opened(t).map(|(_, s)| match s {
            Secret::Key(k, _) => k.roles_secret(),
            Secret::Roles(s, _) => s.clone(),
        });
        own.chain(self.derived_keys(t).values().map(|(_, k)| k.roles_secret())).collect()
    }

    /// Whether this node holds a key of `t`.
    pub(crate) fn holds_key(&self, t: &Tid) -> bool {
        self.opened(t).any(|(_, s)| matches!(s, Secret::Key(..))) || !self.derived_keys(t).is_empty()
    }

    /// Every key of `t` held here, those opened before those derived.
    pub(crate) fn read_keys_of(&self, t: &Tid) -> Vec<(KeyId, ReadKey)> {
        let mut out: Vec<(KeyId, ReadKey)> = self.opened(t).filter_map(|(id, s)| if let Secret::Key(k, _) = s { Some((id, k.clone())) } else { None }).collect();
        let own: BTreeSet<KeyId> = out.iter().map(|x| x.0).collect();
        out.extend(self.derived_keys(t).iter().filter(|(id, _)| !own.contains(*id)).map(|(id, (_, k))| (*id, k.clone())));
        out
    }

    /// The key this node writes `t` under (spec/keys.md §10): its newest current one, or the one derived
    /// from its mint admin's. None where it does not hold it.
    pub(crate) fn write_key(&self, t: &Tid) -> Option<(KeyId, ReadKey)> {
        if let Some(m) = self.derives_from(t) {
            let view = self.actor_view(&m)?;
            let derived = self.derived_keys(t);
            return derived.iter().filter(|(_, (base, _))| view.current(Role::Read).contains(base)).map(|(id, (_, k))| (*id, k.clone())).next();
        }
        let id = self.thing_keys(t).newest()?;
        Some((id, self.read_key(t, &id)?))
    }

    /// Whether key `id` of `t`, held here, counts (spec/keys.md §1), is frozen or is derived. One that counts is
    /// told by what counts: its record, a key that supersedes it or one that carries it. Its own record may
    /// be dropped as spent, as one of the other side of a fork is.
    pub(crate) fn key_counts(&self, t: &Tid, id: &KeyId) -> bool {
        let keys = self.thing_keys(t);
        keys.known().contains(id) || keys.frozen.contains(id) || self.derived_keys(t).contains_key(id)
    }

    /// The floor a key of `t` has (spec/keys.md §8): a derived one has none.
    pub(crate) fn key_floor(&self, t: &Tid, id: &KeyId) -> u64 {
        self.thing_keys(t).floor(id).unwrap_or(0)
    }

    /// The floor of the key this node writes `t` under.
    pub(crate) fn write_floor(&self, t: &Tid) -> u64 {
        self.write_key(t).map_or(0, |(k, _)| self.key_floor(t, &k))
    }

    /// The floor the node reads `t` from: the least of those of its ways there.
    pub(crate) fn own_floor(&self, t: &Tid) -> u64 {
        let own = self.node_actors();
        self.key_readers(t).iter().filter(|(a, _)| a.is_public() || own.contains_key(*a)).map(|x| *x.1).min().unwrap_or(0)
    }

    // ---- what is due ----

    /// Whether the node writes `t`'s keys now: write or above as an actor it signs as, usable, on a thing it
    /// holds whole that is pending on no fork.
    pub(crate) fn writes_keys(&self, t: &Tid) -> bool {
        self.ix.closure.reads_now(t) && !self.fork_pending(t) && self.usable(t, self.node_role(t)) >= Some(Role::Write)
    }

    /// Why a rotation of `t` is due here (spec/keys.md §4); none for a derived thing, whose keys follow its mint admin's.
    pub(crate) fn rotation_why(&self, t: &Tid) -> Option<Why> {
        let why = sure(Cutoff::get_in(&mut &*self, |s| &s.keys.whys, t, |s, t| Ok(s.read_why(t))));
        // (its actor's succession may be on the way)
        why.filter(|w| !matches!(w, Why::Unknown(_)) || self.keys_heard(t))
    }

    pub(crate) fn read_why(&self, t: &Tid) -> Option<Why> {
        if self.derives_from(t).is_some() {
            return None;
        }
        let opens = |k: &KeyId| self.read_key(t, k).is_some();
        self.with_grants(t, |k, g, a| osis_keys::due(k, g, a, self.writes_keys(t).then_some(&opens as &dyn Fn(&KeyId) -> bool)))
    }

    /// Whether what this node holds of `t`'s keys is all there is to hear now: no pass is under way, or a complete one
    /// has ended.
    pub(crate) fn keys_heard(&self, t: &Tid) -> bool {
        self.flights.none() || self.complete_pass(t)
    }

    /// The seals this node adds at `t`'s keys (spec/keys.md §6 Re-seal).
    pub(crate) fn seals_owed(&self, t: &Tid) -> Vec<Seal> {
        self.with_grants(t, |k, g, a| osis_keys::missing(k, g.readers, a, |k| self.read_key(t, k).is_some()))
    }

    fn with_grants<T>(&self, t: &Tid, f: impl FnOnce(&ThingKeys, &Grants<'_>, &Actors) -> T) -> T {
        let readers = self.key_readers(t);
        let actors = self.keys_of_actors(t, &readers);
        // Invariant: keys that signed beside one replaced since are as good as before: whoever was revoked from the author
        // held them or not, and those it held were replaced too
        let current = |f: &Tid, k: &ActorKeyId| self.actor_view(f).is_some_and(|v| [Role::Admin, Role::Write, Role::Read].iter().any(|l| v.current(*l).contains(k)));
        let rotator_reads = |c: &CommitId| self.ix.commits.get(c).is_none_or(|m| {
            let by = &m.header.by;
            (readers.contains_key(&by.actor) || readers.contains_key(&Tid::PUBLIC)) && by.keys().iter().any(|k| current(&by.actor, k))
        });
        f(&self.thing_keys(t), &Grants { readers: &readers, rotator_reads: &rotator_reads }, &actors)
    }

    /// Whether the node may encrypt under `t`'s write key (spec/keys.md §10): it holds it, and neither a rotation of `t` nor
    /// the keys of the actor it derives from are due.
    pub(crate) fn may_encrypt(&self, t: &Tid) -> bool {
        self.write_key(t).is_some() && self.rotation_why(t).is_none() && self.derives_from(t).is_none_or(|m| !self.due_behind(&m))
    }

    // ---- what rests on what ----

    /// What key `k` of `t` rests on (spec/keys.md §7): the ends its commits do. None where that cannot be told: one of them
    /// is frozen (spec/keys.md §1).
    /// One whose record went is spent (spec/keys.md §9), and its own ends went with its record: where `carried`, it rests on all the keys
    /// carrying it do, as their writers held its record. Without that a side of a fork would hand on what the other
    /// side made.
    fn rests(&self, t: &Tid, k: &KeyId, carried: bool) -> Option<BTreeSet<CommitId>> {
        let (mut out, mut seen, mut go) = (BTreeSet::new(), BTreeSet::from([*k]), vec![*k]);
        let r = self.role_reading(t);
        while let Some(k) = go.pop() {
            if let Some(cs) = r.made.get(&k) {
                for c in cs {
                    out.extend(r.log.ends(c)?);
                }
            } else if carried && r.superseded.contains(&k) {
                let said = self.ix.said.by().get(t).into_iter().flatten().filter(|c| self.ix.commits.contains_key(c)).filter_map(|c| self.ix.said.get(c));
                go.extend(said.flat_map(|p| &p.keys.carries).filter(|(_, x)| x.contains(&k)).map(|(by, _)| *by).filter(|by| seen.insert(*by)));
            }
        }
        Some(out)
    }

    /// Whether key `k` of `t` may be carried at a key resting on `at` (spec/keys.md §7).
    pub(crate) fn may_carry(&self, t: &Tid, k: &KeyId, at: &BTreeSet<CommitId>) -> bool {
        self.rests(t, k, true).is_some_and(|on| osis_keys::may_carry(&on, at, |c| self.ground(c) == End::Void))
    }

    /// Whether key `k` of `t` is of another side of a fork (spec/keys.md §10): it rests on an end this
    /// node's side defeats, or is sealed to a rival's keys the node does not go by.
    pub(crate) fn key_of_another_side(&self, t: &Tid, k: &KeyId) -> bool {
        // by their own records alone: else all from before a fork would wait wherever its keys went as spent
        self.thing_keys(t).astray.contains(k) || self.rests(t, k, false).is_some_and(|on| on.iter().any(|c| self.ground(c) == End::Elsewhere))
    }

    /// How end `c` stands: the one answer history, passing on and reading go by.
    fn ground(&self, c: &CommitId) -> End {
        let Some(t) = self.ix.commits.get(c).and_then(|m| m.view.aspects.first().map(|a| a.tid)) else { return End::Stands };
        match self.role_reading(&t).fallen.contains(c) {
            false => End::Stands,
            true if self.perm().unsettled().is_some() && self.end(Side::May, &t, c).1 => End::Elsewhere,
            true => End::Void,
        }
    }

    /// What a key made now on `t` rests on: by its basis.
    pub(crate) fn rests_now(&self, t: &Tid) -> BTreeSet<CommitId> {
        let r = self.role_reading(t);
        self.role_head(t).basis.iter().filter_map(|c| r.log.ends(c)).flatten().collect()
    }

    /// What key `k` of `t` rests on, for an entry added at it.
    pub(crate) fn rests_of(&self, t: &Tid, k: &KeyId) -> BTreeSet<CommitId> {
        self.rests(t, k, true).unwrap_or_default()
    }

    /// What a role commit written on `t` now names (spec/commits.md §2 Basis), its superseded keys aside.
    pub(crate) fn role_head(&self, t: &Tid) -> RoleHead {
        self.role_head_of(t, |_| true)
    }

    /// `role_head` of the held commits `among` gives.
    pub(crate) fn role_head_of(&self, t: &Tid, among: impl Fn(&CommitId) -> bool) -> RoleHead {
        let r = self.role_reading(t);
        let perm = self.perm().on(t);
        let applied = |c: &CommitId| among(c) && self.writes_of(c).iter().any(|(w, _)| perm.applies(w) == Some(true));
        let valid = |c: &CommitId| {
            let m = self.ix.commits.get(c);
            applied(c) || among(c) && m.is_some_and(|m| m.view.aspects.iter().enumerate().any(|(ai, a)| a.ak.as_str() != "roles.0" && m.valid_at(ai)))
        };
        let basis = r.log.newest(valid, |e| !r.fallen.contains(e));
        let beside = r.log.beside(&basis, applied);
        RoleHead { basis, beside, ..RoleHead::default() }
    }

    // ---- what is kept ----

    /// What is kept of `t`'s keys here, by what may stand on some side: a store serves every side, and a reader may take
    /// another.
    pub(crate) fn unspent(&self, t: &Tid) -> Arc<Unspent> {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.unspent, t, |s, t| Ok(Arc::new(s.read_unspent(&s.keys_may(t))))))
    }

    /// What is kept of a thing's `keys`.
    pub(crate) fn read_unspent(&self, keys: &ThingKeys) -> Unspent {
        Unspent { keys: keys.unspent(), failing: keys.failing.clone() }
    }

    /// Whether part `ak` of held role commit `c`, one that writes keys, goes as spent (spec/keys.md §9).
    /// Invariant: what says that a key does not count never goes, or the key would count again: its record, with what
    /// it is sealed to, and for a derived one its seals too, as they decide the role its part needs.
    pub(crate) fn keys_spent(&self, c: &CommitId, ak: &str) -> bool {
        let Some(p) = self.ix.said.get(c) else { return false };
        let (at, keys, kept) = (p.at(), self.keys_may(&p.thing), self.unspent(&p.thing));
        // Invariant: only a key heard of as a record, or as one a later key took over, goes. The seals of a commit may join
        // before its record, and are then those of the newest key
        !at.is_empty() && at.iter().all(|k| keys.heard_of(k) && !kept.keys.contains(k)) && !kept.failing.get(c).is_some_and(|derived| *derived || ak == "keys.0")
    }

    /// Whether all that held role commit `c` adds to its thing's keys is for the actors its own grant writes give read or
    /// above, and those apply in `tl` read as `side` (spec/keys.md §1 Who adds).
    pub(crate) fn seals_its_grants(&self, perm: &osis_perm::Perm, side: Side, c: &CommitId) -> bool {
        let said = self.ix.said.get(c).filter(|p| p.keyed());
        // Invariant: what went as spent had counted, or it would be kept (`keys_spent`), and reads on as it did
        let spent = |m: &crate::engine::Meta| (0..m.parts()).any(|ai| m.dropped(ai).is_some_and(|d| d.why == crate::engine::DropFor::Spent));
        if said.is_none() && !self.ix.commits.get(c).is_some_and(spent) {
            return false;
        }
        let gives: Vec<(WriteId, Tid)> = self.writes_of(c).into_iter().filter(|(_, o)| o.value.is_some_and(|g| g.role >= Role::Read)).map(|(w, o)| (w, o.actor)).collect();
        let granted: BTreeSet<Tid> = gives.iter().map(|x| x.1).collect();
        !gives.is_empty() && !said.is_some_and(|p| osis_keys::needs_write(&p.keys, &p.seals, &p.history, &granted, self.mint_admin(&p.thing))) && gives.iter().all(|(w, _)| perm.applies_as(w, side))
    }
}

/// How what a key rests on stands at this node (`State::ground`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    /// In its reading, or it is not held, or a close that stands nowhere, which no history passes over.
    Stands,
    /// Not in its reading, and on another side of a fork it holds.
    Elsewhere,
    /// On no side: void for good.
    Void,
}

impl crate::Engine {
    /// Whether this node may encrypt under `t`'s keys now (spec/keys.md §10).
    pub fn may_encrypt(&self, t: &Tid) -> bool {
        self.judged(|st| st.may_encrypt(t))
    }

    /// Who left this node without a current key of `t` it opens, while its role there is read or above
    /// (spec/sync-status.md §4 Who stranded, §4): none where it opens one.
    pub fn stranded(&self, t: &Tid) -> Option<BTreeSet<Tid>> {
        self.judged(|st| {
            if st.role_here(t) < Some(Role::Read) || !st.ix.closure.reads_now(t) {
                return None;
            }
            // its own keys where it has any, else those of the mint admin its key derives from
            if st.derives_from(t).is_some() {
                return st.write_key(t).is_none().then(BTreeSet::new);
            }
            let at = *t;
            if st.thing_keys(&at).current().iter().any(|k| st.read_key(&at, k).is_some()) {
                return None;
            }
            // seals a commit was shown without may still come: said once it was asked for through a pass
            let asked = |c: &CommitId| st.ix.asks.get(c).is_some_and(|a| !a.ended);
            if st.role_commits(&at).any(|(c, m)| m.view.aspect(&at, "secrets.0").is_some_and(|ai| m.missing(ai)) && asked(&c)) {
                return None;
            }
            Some(st.stranded_by(&at, &st.thing_keys(&at).current()))
        })
    }
}

impl State {
    /// The writer of each seal at `keys` of `t` this node should open and does not, and of each key with none for
    /// it, as its signed commits say: what it sees, no verdict.
    fn stranded_by(&self, t: &Tid, keys: &BTreeSet<KeyId>) -> BTreeSet<Tid> {
        let own = self.node_actors();
        let reads = |a: &Tid| a.is_public() || own.contains_key(a);
        let holds = |a: &Tid, k: &ActorKeyId| self.secrets_of(a).iter().any(|s| s.id() == *k);
        let mut out = BTreeSet::new();
        for k in keys {
            let (mut rotator, mut bad) = (None, BTreeSet::new());
            for (c, m) in self.role_commits(t) {
                let Some(p) = self.ix.said.get(&c) else { continue };
                if p.keys.records.contains_key(k) {
                    rotator = Some(m.header.author());
                }
                let none = BTreeSet::new();
                let to = |b: &osis_schema::core_types::SealId| p.keys.sealed_to.get(b).unwrap_or(&none);
                let sealed = |b: &osis_schema::core_types::SealId| b.actor.0.is_public() || to(b).iter().all(|k| holds(&b.actor.0, k));
                if p.seals.iter().any(|b| b.key == *k && reads(&b.actor.0) && sealed(b)) {
                    bad.insert(m.header.author());
                }
            }
            match bad.is_empty() {
                true => out.extend(rotator),
                false => out.extend(bad),
            }
        }
        out
    }
}
