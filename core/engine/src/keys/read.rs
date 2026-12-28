//! What is derived of things' keys (spec/keys.md §1, §2, §4): per thing, the role commits held as their
//! bases name each other, its keys as what counts leaves them, its roster as keys read it, and the
//! keys this node opens there. Every answer is a function of the state, kept while what it read
//! stands.

use super::Secret;
use crate::engine::{State, thing_run};
use osis_base::memo::{Cutoff, Memo};
use osis_base::{Actor, CommitId, KeyId, Role, Tid};
use osis_commit::RoleHead;
use osis_crypto::{ReadKey, Secret32};
use osis_perm::paths::Side;
use osis_keys::{Counts, Ground, Heard, Readers, RoleLog, Roster, Seal, ThingKeys, Why, World};
use std::collections::{BTreeMap, BTreeSet};
use std::convert::Infallible;
use std::sync::Arc;

crate::engine::group::derived! {
shared
/// What is kept of each thing's keys as read.
pub(crate) struct Views {
    /// `State::role_reading`.
    readings: Memo<Tid, Arc<Reading>> = "keys: role commits",
    /// `State::thing_keys`: a row, as the things above an actor read its.
    rows: Cutoff<Tid, Arc<ThingKeys>> = "keys: row",
    /// `State::keys_may`.
    may: Memo<Tid, Arc<ThingKeys>> = "keys: on some side",
    /// `State::key_readers`.
    readers: Cutoff<Tid, Arc<Readers>> = "keys: readers",
    /// `State::derived_keys`.
    derived: Memo<Tid, Arc<BTreeMap<KeyId, (KeyId, ReadKey)>>> = "keys: derived",
    /// `State::unspent`.
    unspent: Cutoff<Tid, Arc<Unspent>> = "keys: unspent",
    /// `State::rotation_why`.
    whys: Cutoff<Tid, Option<Why>> = "keys: due",
    /// `State::role_there`.
    pub(crate) roles: Cutoff<Tid, Option<Role>> = "closure: own role",
}
}

impl Views {
    /// Every row due now, for a view published now (`memo::Cutoff::freeze`).
    pub(crate) fn freeze(&self, due: &mut osis_base::memo::Due) {
        self.rows.freeze(due);
        self.readers.freeze(due);
        self.unspent.freeze(due);
        self.whys.freeze(due);
        self.roles.freeze(due);
    }

    /// Brings the rows up to date (`Engine::follow`): only to keep work small, as a read of one due
    /// refreshes it.
    pub(crate) fn follow(st: &State) {
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.readers, |s, t| Ok(Arc::new(s.read_readers(t)))));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.rows, |s, t| Ok(s.read_keys(t))));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.unspent, |s, t| Ok(Arc::new(s.read_unspent(t, |x| s.keys_may(x))))));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.whys, |s, t| Ok(s.read_why(t))));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.roles, |s, t| Ok(s.read_role_there(t))));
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
    heard: Arc<Heard>,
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

    /// Whether held role commit `c` on `t` is an end, and stands where it is one (spec/commits.md §2 Basis), read as
    /// `by`.
    fn end(&self, by: Side, t: &Tid, c: &CommitId, m: &crate::engine::Meta) -> (bool, bool) {
        let closes: Vec<u32> = (0u32..).zip(&m.header.aspects).filter(|(_, a)| crate::apply::validity::unmaking(self, c, a)).map(|x| x.0).chain(m.header.destroys().map(|_| crate::apply::validity::request_part(&m.header, 0))).collect();
        match self.timelines().unsettled().filter(|_| by != Side::Own) {
            None => self.timelines().on(t).map_or((false, true), |on| (on.is_end(c, &closes), on.stands(c, &closes))),
            Some(tl) => (tl.is_end(c, &closes), tl.stands(c, &closes, by)),
        }
    }

    /// Whether part `ai` of role commit `c` is valid, read as `by`.
    fn key_part_valid(&self, by: Side, c: &CommitId, m: &crate::engine::Meta, ai: usize) -> bool {
        match self.timelines().unsettled().filter(|_| by != Side::Own) {
            None => m.valid_at(ai),
            Some(tl) => u32::try_from(ai).ok().and_then(|ai| tl.judge(&crate::apply::validity::judged_by(self, tl, by, c, &m.header, &m.view), ai, by)) == Some(osis_perm::paths::Content::Valid),
        }
    }

    /// Whether `m` is closed, read as `by`: as hinders what a grant it holds gives, so `Side::May` says it is on every
    /// side.
    fn closed_as(&self, by: Side, m: &Tid) -> bool {
        match self.timelines().unsettled().filter(|_| by != Side::Own) {
            None => self.closed(m),
            Some(tl) => tl.paths().closed(m, None, by) || self.destroyed(m),
        }
    }

    /// `t`'s keys as they may stand on some side (spec/keys.md §9): one that counts on some side alone is frozen.
    fn keys_may(&self, t: &Tid) -> Arc<ThingKeys> {
        if self.timelines().unsettled().is_none() {
            return self.thing_keys(t);
        }
        self.keys.may.get(t, || self.named(t, self.keys_by(t, |x| self.read_roles(true, x).heard)))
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
            let (end, stands) = self.end(may, t, c, m);
            out.log.add(*c, r.basis.clone(), r.beside.clone(), end);
            out.superseded.extend(&r.supersedes);
            if end && !stands {
                out.fallen.insert(*c);
            } else if end && open && !self.end(sure, t, c, m).1 {
                unsure.insert(*c);
            }
        }
        let mut heard = Heard::default();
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
            // a record of a derived key is the key its holders derive, or nothing
            let false_one = |(k, r): (&KeyId, &osis_schema::core_types::KeyRecord)| {
                let mint = self.mint_admin(t);
                r.base.is_some_and(|b| mint.is_some_and(|m| self.read_key(&m, &b).is_some()) && !derived.get(k).is_some_and(|(_, d)| osis_schema::core_types::KemKey::X25519MlKem768(d.actor_key().as_bytes().to_vec()) == r.kem))
            };
            // one superseding a derived key recorded beside it is the thing's second at its first role commit
            let beside = u64::from(records.clone().any(|(_, r)| r.base.is_some()));
            let bounded = records.clone().filter(|(_, r)| r.base.is_none()).all(|(_, r)| out.log.bounds(c, r.n.saturating_sub(beside)));
            let sound = bounded && !records.clone().any(false_one);
            // (a mark that an actor is closed asks what a grant of the actor's does not)
            let closed = |by| part.is_none_or(|p| osis_keys::closed(&p.keys).all(|x| self.closed_as(by, &x)));
            let counts = |by, closes, falls: &dyn Fn(&CommitId) -> bool| match sound && self.key_part_valid(by, c, m, ai) && closed(closes) {
                true => out.log.counts(c, |e| !falls(e)),
                false => Counts::No,
            };
            let own = match counts(sure, may, &|e| out.fallen.contains(e) || unsure.contains(e)) {
                Counts::No if open => counts(may, sure, &|e| out.fallen.contains(e)).min(Counts::Frozen),
                x => x,
            };
            let found = self.ix.found.get(c).cloned().unwrap_or_default();
            if own == Counts::Yes {
                records.for_each(|(k, _)| good.entry(*k).or_default().extend([*c]));
            }
            let gone = m.view.aspect(t, "secrets.0").and_then(|ai| m.dropped(ai)).is_some_and(|d| d.why == crate::engine::DropFor::Spent);
            heard.said.push(match part {
                Some(p) => osis_keys::Said { gone, ..osis_keys::Said::of(own, *c, &r.supersedes, &p.keys, &p.boxes, found) },
                None => osis_keys::Said { own, supersedes: r.supersedes.clone(), ..Default::default() },
            });
        }
        // what a commit that pends says of keys: they neither count nor fail (spec/keys.md §1 Frozen)
        for c in self.ix.said.by().get(t).into_iter().flatten().filter(|c| !self.ix.commits.contains_key(c)) {
            if let Some(p) = self.ix.said.get(c) {
                p.keys.records.keys().for_each(|k| shown.entry(*k).or_default().extend([*c]));
                heard.said.push(osis_keys::Said::of(Counts::Frozen, *c, &[], &p.keys, &p.boxes, Default::default()));
            }
        }
        // a key is as good as its best commit (`osis_keys::world`)
        shown.extend(good);
        out.made = shown;
        out.heard = Arc::new(heard);
        out
    }

    /// `t`'s keys as what counts leaves them (spec/keys.md §1 Counts). Where an actor's keys come from is
    /// this function's alone to say.
    pub(crate) fn thing_keys(&self, t: &Tid) -> Arc<ThingKeys> {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.rows, t, |s, t| Ok(s.read_keys(t))))
    }

    /// `thing_keys` afresh, over everything its boxes are sealed to keys of.
    pub(crate) fn read_keys(&self, t: &Tid) -> Arc<ThingKeys> {
        self.named(t, self.keys_by(t, |x| self.role_reading(x).heard.clone()))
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

    fn keys_by(&self, t: &Tid, heard_of: impl Fn(&Tid) -> Arc<Heard>) -> Arc<ThingKeys> {
        let mut heard: BTreeMap<Tid, Arc<Heard>> = BTreeMap::new();
        let mut go = vec![*t];
        while let Some(x) = go.pop() {
            heard.entry(x).or_insert_with(|| {
                let h = heard_of(&x);
                go.extend(h.sealed_things());
                h
            });
        }
        osis_keys::world(&heard).remove(t).unwrap_or_default()
    }

    /// The keys of `things` and of everything their boxes lead to (spec/keys.md §6 Left out), each as `read`
    /// gives them.
    pub(crate) fn key_world(&self, things: impl IntoIterator<Item = Tid>, read: impl Fn(&Tid) -> Arc<ThingKeys>) -> World {
        let mut out = World::new();
        let mut go: Vec<Tid> = things.into_iter().filter(|t| !t.is_public()).collect();
        while let Some(x) = go.pop() {
            out.entry(x).or_insert_with(|| {
                let k = read(&x);
                go.extend(k.boxes.values().chain(k.unsound.values()).flatten().filter(|b| !b.1.is_empty()).filter_map(|b| b.0.thing()));
                k
            });
        }
        out
    }

    /// What judging or writing `t`'s keys reads: its keys, its reading actors' and what those lead to.
    pub(crate) fn world_of(&self, t: &Tid) -> World {
        self.key_world(self.key_readers(t).keys().filter_map(Actor::thing).chain([*t]), |x| self.thing_keys(x))
    }

    /// The reading actors of `t`, each with its floor (spec/keys.md §4, §8): read with no clock.
    pub(crate) fn key_readers(&self, t: &Tid) -> Arc<Readers> {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.readers, t, |s, t| Ok(Arc::new(s.read_readers(t)))))
    }

    pub(crate) fn read_readers(&self, t: &Tid) -> Readers {
        let Some(on) = self.timelines().on(t) else {
            return self.created(t).map(|r| (r.actor(), 0)).into_iter().collect();
        };
        // nothing can be sealed to a key actor of an invalid key: it is boxed nowhere, and no rotation fails for it
        let sealable = |a: &Actor| !matches!(a, Actor::Key(k) if self.keys_of(k).is_some_and(|k| osis_crypto::KemPublicKey::from_slice(k.kem()).is_err()));
        self.standing(t).into_iter().filter(|(a, r)| *r >= Role::Read && sealable(a)).map(|(a, _)| (a, on.floor(&a))).collect()
    }

    /// Each actor whose grant on `t` stands, with its role.
    pub(crate) fn standing(&self, t: &Tid) -> Vec<(Actor, Role)> {
        let Some(on) = self.timelines().on(t) else {
            return self.created(t).map(|r| (r.actor(), Role::Admin)).into_iter().collect();
        };
        on.actors().into_iter().filter(|(a, _)| !a.thing().is_some_and(|m| self.unmade(&m))).map(|(a, g)| (a, g.role)).collect()
    }

    /// Whether `who` reads `t` by the grants that stand, as keys read a roster: with no clock
    /// (spec/keys.md §4 Reading actors). Yes where an actor on the way is one this node holds no roster of.
    /// Invariant: whether a rotation is due never turns on when a node looks.
    pub(crate) fn reads_standing(&self, who: &Actor, t: &Tid) -> bool {
        let mut seen = BTreeSet::from([*t]);
        let mut go = vec![*t];
        while let Some(x) = go.pop() {
            if self.created(&x).is_none() {
                return true;
            }
            for a in self.key_readers(&x).keys() {
                if a == who || *a == Actor::PUBLIC {
                    return true;
                }
                go.extend(a.thing().filter(|m| seen.insert(*m)));
            }
        }
        false
    }

    /// Whether `t` is shown here to be no actor: it is closed. One whose `actor.0` is not held is not: a
    /// granter judged it one.
    fn unmade(&self, t: &Tid) -> bool {
        !t.is_public() && self.closed(t)
    }

    /// The mint admin whose keys `t`'s still derive from (spec/keys.md §2); none for a boxed thing, or
    /// one whose record is not held.
    pub(crate) fn derives_from(&self, t: &Tid) -> Option<Tid> {
        let m = self.mint_admin(t)?;
        let me = Actor::Thing(m);
        let on = self.timelines().on(t)?;
        let given = |a: &Actor, g: &Option<osis_perm::Grant>| *a != me && g.is_some_and(|g| g.role >= Role::Read);
        let boxed = on.applied().any(|(_, o)| o.target == *t && given(&o.actor, &o.grant))
            || !on.grant_at(&me, None).is_some_and(|g| g.role >= Role::Read)
            || self.unmade(&m)
            || self.ix.said.by().get(t).into_iter().flatten().filter_map(|c| self.ix.said.get(c).map(|p| (c, p))).any(|(c, p)| p.actor == Some(true) && self.part_counts(c, t, "actor.0"))
            || !self.thing_keys(t).known().is_empty();
        (!boxed).then_some(m)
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

    /// The keys of `t` derived from its mint admin's held here, each with its base (spec/keys.md §2): none of
    /// a thing whose first commit made it a key of its own, as it never was derived. The mint admin's are those
    /// opened and those derived themselves: one frozen on it is a key of it as any other.
    pub(crate) fn derived_keys(&self, t: &Tid) -> Arc<BTreeMap<KeyId, (KeyId, ReadKey)>> {
        self.keys.derived.get(t, || {
            // Invariant (security): anyone may sign a thing's record again beside a key of theirs, so only a valid
            // part says so. One that is not leaves the thing deriving (`derives_from`), and its keys are these
            let own = |t: &Tid| self.carrying_record(t).any(|(c, _)| self.part_counts(&c, t, "keys.0"));
            // up the mint admins, then down again: as long as others make it, so no recursion
            let mut chain = vec![*t];
            while let Some(m) = chain.last().filter(|x| !own(x)).and_then(|x| self.mint_admin(x)) {
                chain.push(m);
            }
            let mut held: BTreeMap<KeyId, (KeyId, ReadKey)> = BTreeMap::new();
            for (m, d) in chain.iter().zip(chain.iter().skip(1)).map(|(d, m)| (m, d)).rev() {
                let opened = self.opened(m).filter_map(|(id, s)| if let Secret::Key(k, _) = s { Some((id, k.clone())) } else { None });
                let keys: BTreeMap<KeyId, ReadKey> = held.into_iter().map(|(id, x)| (id, x.1)).chain(opened).collect();
                held = keys.into_iter().map(|(base, k)| {
                    let x = k.derive(d);
                    (osis_keys::derived_id(d, &base, &x.check(d)), (base, x))
                }).collect();
            }
            Arc::new(held)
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
            let (base, k) = self.write_key(&m)?;
            let d = k.derive(t);
            return Some((osis_keys::derived_id(t, &base, &d.check(t)), d));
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

    /// The floor a key of `t` has (spec/keys.md §8): a derived one's is its base's.
    pub(crate) fn key_floor(&self, t: &Tid, id: &KeyId) -> u64 {
        match self.derived_keys(t).get(id) {
            Some((base, _)) => self.mint_admin(t).map_or(0, |m| self.key_floor(&m, base)),
            None => self.thing_keys(t).floor(id).unwrap_or(0),
        }
    }

    /// The floor of the key this node writes `t` under.
    pub(crate) fn write_floor(&self, t: &Tid) -> u64 {
        self.write_key(t).map_or(0, |(k, _)| self.key_floor(t, &k))
    }

    /// The floor the node reads `t` from: the least of those of its ways there.
    pub(crate) fn own_floor(&self, t: &Tid) -> u64 {
        self.key_readers(t).iter().filter(|(a, _)| **a == Actor::PUBLIC || self.acts_as(a) || a.thing().is_some_and(|m| self.role_here(&m) >= Some(Role::Read))).map(|x| *x.1).min().unwrap_or(0)
    }

    // ---- what is due ----

    /// Whether the node writes `t`'s keys now: write or above by its own key actor, usable, on a thing it
    /// holds whole that is pending on no fork.
    pub(crate) fn writes_keys(&self, t: &Tid) -> bool {
        self.ix.closure.reads_now(t) && !self.fork_pending(t) && self.usable(t, self.own_role(t)) >= Some(Role::Write)
    }

    /// Why a rotation of `t` is due here (spec/keys.md §4), none for a derived thing, whose keys follow its
    /// mint admin's.
    pub(crate) fn rotation_why(&self, t: &Tid) -> Option<Why> {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.whys, t, |s, t| Ok(s.read_why(t))))
    }

    pub(crate) fn read_why(&self, t: &Tid) -> Option<Why> {
        if self.derives_from(t).is_some() {
            return None;
        }
        let opens = |k: &KeyId| self.read_key(t, k).is_some();
        self.with_roster(t, |w, r| osis_keys::due(w, r, self.writes_keys(t).then_some(&opens as &dyn Fn(&KeyId) -> bool)))
    }

    /// Whether what this node holds of `t`'s keys is all there is to hear now: no pass is under way, or a complete one
    /// has ended.
    pub(crate) fn keys_heard(&self, t: &Tid) -> bool {
        self.flights.none() || self.complete_pass(t)
    }

    /// The boxes this node adds at `t`'s keys now (spec/keys.md §6 Re-seal): in a loop, where `t` reads the actor to be
    /// boxed itself, once all is heard, as what tells that the actor's key leads back to an old one of `t` goes as spent.
    pub(crate) fn boxes_owed(&self, t: &Tid) -> Vec<Seal> {
        let loops = |s: &Seal| s.actor.thing().is_some_and(|m| self.reads_standing(&Actor::Thing(*t), &m));
        self.boxes_missing(t).into_iter().filter(|s| !loops(s) || self.keys_heard(t)).collect()
    }

    /// The boxes this node may add at `t`'s keys.
    pub(crate) fn boxes_missing(&self, t: &Tid) -> Vec<Seal> {
        self.with_roster(t, |w, r| osis_keys::missing(w, r, |k| self.read_key(t, k).is_some()))
    }

    fn with_roster<T>(&self, t: &Tid, f: impl FnOnce(&World, &Roster) -> T) -> T {
        let readers = self.key_readers(t);
        let author_reads = |c: &CommitId| self.ix.commits.get(c).is_none_or(|m| self.reads_standing(&Actor::Key(crate::apply::validity::signing_key(self, &m.view)), t));
        let roster = Roster { thing: t, readers: &readers, author_reads: &author_reads };
        f(&self.world_of(t), &roster)
    }

    /// Whether the node may encrypt under `t`'s write key (spec/keys.md §10): it holds it, and no
    /// rotation is due of `t` or of the mint admin it derives from.
    pub(crate) fn may_encrypt(&self, t: &Tid) -> bool {
        let at = self.derives_from(t).unwrap_or(*t);
        self.write_key(t).is_some() && self.rotation_why(&at).is_none()
    }

    // ---- what rests on what ----

    /// What key `k` of `t` rests on, of `t` and of every thing below it (spec/keys.md §7): the ends its commit
    /// does and the actors it marks closed, those of each key its commit's boxes seal it to, and of a derived key its base's. None
    /// where that cannot be told: one of them is frozen (spec/keys.md §1).
    /// One whose record went is spent (spec/keys.md §9), and its own ends went with its record: where `carried`, it rests on all the keys
    /// carrying it do, as their writers held its record. Without that a side of a fork would hand on what the other
    /// side made.
    /// Invariant: whoever an end or a close inside an actor left out opens no key sealed to the actor's keys
    /// since, so those count as the thing's own do.
    fn rests(&self, t: &Tid, k: &KeyId, carried: bool) -> Option<BTreeSet<Ground>> {
        let (mut out, mut seen, mut go) = (BTreeSet::new(), BTreeSet::from([(*t, *k)]), vec![(*t, *k)]);
        while let Some((t, k)) = go.pop() {
            let r = self.role_reading(&t);
            let mut to: Vec<(Tid, KeyId)> = Vec::new();
            if let Some(cs) = r.made.get(&k) {
                for c in cs {
                    out.extend(r.log.ends(c)?.into_iter().map(Ground::End));
                    let Some(p) = self.ix.said.get(c) else { continue };
                    out.extend(osis_keys::closed(&p.keys).map(Ground::Closed));
                    to.extend(p.keys.sealed_to.iter().filter(|x| x.0.key == k).filter_map(|(b, ks)| Some((b.actor.thing()?, ks))).flat_map(|(m, ks)| ks.iter().map(move |k| (m, *k))));
                }
            } else if let Some((base, _)) = self.derived_keys(&t).get(&k) {
                to.push((self.mint_admin(&t)?, *base));
            } else if carried && r.superseded.contains(&k) {
                let said = self.ix.said.by().get(&t).into_iter().flatten().filter(|c| self.ix.commits.contains_key(c)).filter_map(|c| self.ix.said.get(c));
                to.extend(said.flat_map(|p| &p.keys.carries).filter(|(_, x)| x.contains(&k)).map(|(by, _)| (t, *by)));
            }
            go.extend(to.into_iter().filter(|x| seen.insert(*x)));
        }
        Some(out)
    }

    /// Whether key `k` of `t` may be carried at a key resting on `at` (spec/keys.md §7).
    pub(crate) fn may_carry(&self, t: &Tid, k: &KeyId, at: &BTreeSet<Ground>) -> bool {
        self.rests(t, k, true).is_some_and(|on| self.lets_carry(&on, at))
    }

    /// Whether the ends `on` let a key be carried at one resting on `at`.
    fn lets_carry(&self, on: &BTreeSet<Ground>, at: &BTreeSet<Ground>) -> bool {
        osis_keys::may_carry(on, at, |g| self.ground(g) == End::Void)
    }

    /// Whether key `k` of `t` is of another side of a fork (spec/keys.md §10): it rests on an end this
    /// node's side defeats, or marks an actor closed that only another side closes.
    pub(crate) fn key_of_another_side(&self, t: &Tid, k: &KeyId) -> bool {
        // by their own records alone: else all from before a fork would wait wherever its keys went as spent
        self.rests(t, k, false).is_some_and(|on| on.iter().any(|g| self.ground(g) == End::Elsewhere))
    }

    /// How what a key rests on stands: the one answer history, passing on and reading go by.
    fn ground(&self, g: &Ground) -> End {
        let c = match g {
            Ground::End(c) => c,
            Ground::Closed(m) => return if !self.closed(m) && self.closed_as(Side::Surely, m) { End::Elsewhere } else { End::Stands },
        };
        let Some(t) = self.ix.commits.get(c).and_then(|m| m.view.aspects.first().map(|a| a.tid)) else { return End::Stands };
        match self.role_reading(&t).fallen.contains(c) {
            false => End::Stands,
            true if self.ix.commits.get(c).is_some_and(|m| self.timelines().unsettled().is_some() && self.end(Side::May, &t, c, m).1) => End::Elsewhere,
            true => End::Void,
        }
    }

    /// What a key made now on `t` rests on: by its basis, the closed actors it marks, and the current keys of the
    /// actors it is boxed to.
    pub(crate) fn rests_now(&self, t: &Tid) -> BTreeSet<Ground> {
        let r = self.role_reading(t);
        let own = self.role_head(t).basis.iter().filter_map(|c| r.log.ends(c)).flatten().map(Ground::End).collect::<Vec<_>>();
        let actors: Vec<Tid> = self.key_readers(t).keys().filter_map(Actor::thing).filter(|m| !m.is_public()).collect();
        let below = actors.iter().flat_map(|m| self.thing_keys(m).current().into_iter().filter_map(|k| self.rests(m, &k, true)).flatten().collect::<Vec<_>>());
        own.into_iter().chain(self.closed_readers(t).into_iter().map(Ground::Closed)).chain(below).collect()
    }

    /// What key `k` of `t` rests on, for an entry added at it.
    pub(crate) fn rests_of(&self, t: &Tid, k: &KeyId) -> BTreeSet<Ground> {
        self.rests(t, k, true).unwrap_or_default()
    }

    /// What a role commit written on `t` now names (spec/commits.md §2 Basis), its superseded keys aside.
    pub(crate) fn role_head(&self, t: &Tid) -> RoleHead {
        self.role_head_of(t, |_| true)
    }

    /// `role_head` of the held commits `among` gives.
    pub(crate) fn role_head_of(&self, t: &Tid, among: impl Fn(&CommitId) -> bool) -> RoleHead {
        let r = self.role_reading(t);
        let on = self.timelines().on(t);
        let applied = |c: &CommitId| among(c) && (on.as_ref().is_some_and(|on| on.applied().any(|(x, _)| x.id == *c)) || self.ix.said.get(c).is_some_and(|p| p.actor == Some(false)) && self.part_counts(c, t, "actor.0"));
        let valid = |c: &CommitId| {
            let m = self.ix.commits.get(c);
            applied(c) || among(c) && m.is_some_and(|m| m.view.aspects.iter().enumerate().any(|(ai, a)| a.ak.as_str() != "roles.0" && m.valid_at(ai)))
        };
        let basis = r.log.newest(valid, |e| !r.fallen.contains(e));
        let beside = r.log.beside(&basis, applied);
        RoleHead { basis, beside, ..RoleHead::default() }
    }

    /// What a role commit on `t` of head `head`, sealing to the things `to`, names of others (spec/commits.md §2 Held
    /// beside): of each thing that reads `t`, directly or through others, the role commits held that nothing named reaches.
    /// Invariant: so whoever holds a seal holds every removal its writer knew of below it, and seals to no key made
    /// before one. And what is named once is reached from then on, so names grow with the role commits of who reads,
    /// not with rotations.
    pub(crate) fn names_below(&self, t: &Tid, head: &RoleHead, to: &[Tid]) -> Vec<CommitId> {
        let (mut below, mut go) = (BTreeSet::new(), to.to_vec());
        while let Some(x) = go.pop() {
            if x != *t && !x.is_public() && below.insert(x) {
                go.extend(self.key_readers(&x).keys().filter_map(Actor::thing));
            }
        }
        // a name of what `t` does not reach would hold the commit up for ever (`apply::basis_wait`)
        let reached = self.reached_from(to.iter().copied().chain([*t]));
        let newest: BTreeSet<CommitId> = below.iter().filter(|x| to.contains(x) || reached.contains(x)).flat_map(|x| self.role_head(x).names().copied().collect::<Vec<_>>()).collect();
        let ts = |c: &CommitId| self.ix.commits.get(c).map(|m| m.header.ts);
        let Some(oldest) = newest.iter().filter_map(ts).min() else { return Vec::new() };
        let (mut seen, mut go): (BTreeSet<CommitId>, Vec<CommitId>) = (BTreeSet::new(), head.names().chain(&newest).copied().collect());
        let mut named: BTreeSet<CommitId> = head.names().copied().collect();
        while let Some(c) = go.pop() {
            // a commit names none stamped after it
            let Some(m) = self.ix.commits.get(&c).filter(|m| m.header.ts > oldest && seen.insert(c)) else { continue };
            for n in m.header.role.iter().flat_map(|r| r.names()) {
                named.insert(*n);
                go.push(*n);
            }
        }
        newest.difference(&named).copied().collect()
    }

    // ---- what is kept ----

    /// What is kept of `t`'s keys here, by what may stand on some side: a store serves every side, and a reader may take
    /// another.
    pub(crate) fn unspent(&self, t: &Tid) -> Arc<Unspent> {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.unspent, t, |s, t| Ok(Arc::new(s.read_unspent(t, |x| s.keys_may(x))))))
    }

    /// What is kept of `t`'s keys where `read` gives each thing's.
    pub(crate) fn read_unspent(&self, t: &Tid, read: impl Fn(&Tid) -> Arc<ThingKeys>) -> Unspent {
        let mut out = Unspent::default();
        let mut seen = BTreeSet::from([*t]);
        // the things `t` reads, and those that read by them, whose boxes may name its keys
        let mut go: Vec<Tid> = self.ix.held.named_on(t).copied().collect();
        while let Some(x) = go.pop() {
            if seen.insert(x) {
                go.extend(self.ix.held.named_on(x).copied());
            }
        }
        let world = self.key_world(seen.iter().copied(), read);
        out.keys.extend(osis_keys::unspent(&world).remove(t).unwrap_or_default());
        out.failing.extend(world.get(t).into_iter().flat_map(|k| &k.failing));
        out
    }

    /// Whether part `ak` of held role commit `c`, one that writes keys, goes as spent (spec/keys.md §9).
    /// Invariant: what says that a key does not count never goes, or the key would count again: its record, with what
    /// it is sealed to, and for a derived one its boxes too, as they decide the role its part needs.
    pub(crate) fn keys_spent(&self, c: &CommitId, ak: &str) -> bool {
        let Some(p) = self.ix.said.get(c) else { return false };
        let (at, kept) = (p.at(), self.unspent(&p.thing));
        !at.is_empty() && kept.keys.is_disjoint(&at) && !kept.failing.get(c).is_some_and(|derived| *derived || ak == "keys.0")
    }

    /// Whether all that held role commit `c` adds to its thing's keys is for the actors its own grant writes give read or
    /// above, and those apply in `tl` read as `side` (spec/keys.md §1 Who adds).
    pub(crate) fn boxes_its_grants(&self, tl: &osis_perm::Timeline, side: Side, c: &CommitId) -> bool {
        let Some(p) = self.ix.said.get(c).filter(|p| p.keyed()) else { return false };
        let ops = self.ix.held.grant_commit(c).map(|r| r.ops.as_slice()).unwrap_or_default();
        let gives = |o: &osis_perm::GrantOp| o.grant.is_some_and(|g| g.role >= Role::Read);
        let granted: BTreeSet<Actor> = ops.iter().filter(|o| gives(o)).map(|o| o.actor).collect();
        !osis_keys::needs_write(&p.keys, &p.boxes, &p.history, &granted, self.mint_admin(&p.thing)) && (0u32..).zip(ops).filter(|(_, o)| gives(o)).all(|(i, _)| tl.applies_as(&osis_perm::WriteId(*c, i), side))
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
            let own = st.thing_keys(t).current();
            let at = if own.is_empty() { st.derives_from(t).unwrap_or(*t) } else { *t };
            if st.thing_keys(&at).current().iter().any(|k| st.read_key(&at, k).is_some()) {
                return None;
            }
            // boxes a commit was shown without may still come: said once it was asked for through a pass
            let asked = |c: &CommitId| st.ix.asks.get(c).is_some_and(|a| !a.ended);
            if st.role_commits(&at).any(|(c, m)| m.view.aspect(&at, "secrets.0").is_some_and(|ai| m.missing(ai)) && asked(&c)) {
                return None;
            }
            Some(st.stranded_by(&at, &st.thing_keys(&at).current()))
        })
    }
}

impl State {
    /// The writer of each box at `keys` of `t` this node should open and does not, and of each key with none for
    /// it, as its signed commits say: what it sees, no verdict.
    fn stranded_by(&self, t: &Tid, keys: &BTreeSet<KeyId>) -> BTreeSet<Tid> {
        let reads = |a: &Actor| *a == Actor::PUBLIC || self.acts_as(a) || a.thing().is_some_and(|m| self.role_here(&m) >= Some(Role::Read));
        let mut out = BTreeSet::new();
        for k in keys {
            let (mut rotator, mut bad) = (None, BTreeSet::new());
            for (c, m) in self.role_commits(t) {
                let Some(p) = self.ix.said.get(&c) else { continue };
                if p.keys.records.contains_key(k) {
                    rotator = Some(m.header.author);
                }
                let none = BTreeSet::new();
                let to = |b: &osis_schema::core_types::BoxKey| p.keys.sealed_to.get(b).unwrap_or(&none);
                let sealed = |b: &osis_schema::core_types::BoxKey| b.actor.thing().is_none_or(|x| x.is_public() || to(b).iter().all(|k| self.read_key(&x, k).is_some()));
                if p.boxes.iter().any(|b| b.key == *k && reads(&b.actor) && sealed(b)) {
                    bad.insert(m.header.author);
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
