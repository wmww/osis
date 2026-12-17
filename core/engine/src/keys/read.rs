//! What is derived of things' keys (spec/keys.md §1, §2, §4): per thing, the role commits held as their
//! bases name each other, its keys as what counts leaves them, its roster as keys read it, and the
//! keys this node opens there. Every answer is a function of the state, kept while what it read
//! stands.

use super::{Part, Secret};
use crate::engine::{State, thing_run};
use osis_base::memo::{Cutoff, Memo};
use osis_base::{Actor, CommitId, KeyId, Role, Tid};
use osis_commit::RoleHead;
use osis_crypto::{ReadKey, Secret32};
use osis_keys::{Counts, Ground, Heard, Names, Readers, RoleLog, Roster, Seal, ThingKeys, Why, World};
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
    /// `State::key_readers`.
    readers: Cutoff<Tid, Arc<Readers>> = "keys: readers",
    /// `State::derived_keys`.
    derived: Memo<Tid, Arc<BTreeMap<KeyId, (KeyId, ReadKey)>>> = "keys: derived",
    /// `State::unspent`.
    unspent: Cutoff<Tid, Arc<BTreeSet<KeyId>>> = "keys: unspent",
    /// `State::rotation_why`.
    whys: Cutoff<Tid, Option<Why>> = "keys: due",
    /// `State::names`.
    names: Cutoff<CommitId, Arc<Names>> = "keys: names",
    /// `State::known_keys`.
    known: Cutoff<Tid, Arc<BTreeSet<KeyId>>> = "keys: known",
    /// `State::divides`.
    pub(crate) divides: Cutoff<Tid, Arc<BTreeSet<Actor>>> = "evidence: divides",
    /// `State::read_through`.
    pub(crate) reach: Cutoff<Tid, Arc<BTreeSet<Tid>>> = "evidence: read through",
    /// `State::marked`.
    pub(crate) marked: Cutoff<CommitId, Arc<BTreeSet<Actor>>> = "evidence: marked",
    /// `State::grants_left`.
    pub(crate) left: Cutoff<CommitId, Arc<Vec<(osis_perm::paths::Key, CommitId)>>> = "evidence: grants left",
    /// `State::hop_gives`.
    pub(crate) hops: Cutoff<(Actor, Tid), bool> = "used: hops",
    /// `State::role_there`.
    pub(crate) roles: Cutoff<Tid, Option<Role>> = "used: own role",
    /// `State::uses`.
    pub(crate) uses: Cutoff<Tid, Arc<BTreeMap<Actor, bool>>> = "used: by a thing",
}
}

impl Views {
    /// Every row due now, for a view published now (`memo::Cutoff::freeze`).
    pub(crate) fn freeze(&self, due: &mut osis_base::memo::Due) {
        self.rows.freeze(due);
        self.readers.freeze(due);
        self.unspent.freeze(due);
        self.whys.freeze(due);
        self.names.freeze(due);
        self.known.freeze(due);
        self.marked.freeze(due);
        self.left.freeze(due);
        self.divides.freeze(due);
        self.reach.freeze(due);
        self.hops.freeze(due);
        self.roles.freeze(due);
        self.uses.freeze(due);
    }

    /// Brings the rows up to date (`Engine::follow`): only to keep work small, as a read of one due
    /// refreshes it.
    pub(crate) fn follow(st: &State) {
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.known, |s, t| Ok(Arc::new(s.read_known(t)))));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.names, |s, c| Ok(Arc::new(s.read_names(c)))));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.readers, |s, t| Ok(Arc::new(s.read_readers(t)))));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.rows, |s, t| Ok(s.read_keys(t))));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.unspent, |s, t| Ok(Arc::new(s.read_unspent(t)))));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.whys, |s, t| Ok(s.read_why(t))));
        Views::follow_used(st);
    }

    /// The rows of what things show used, before what reads them is judged: a grant inside an actor that moves
    /// none of them then judges none of its things again.
    pub(crate) fn follow_used(st: &State) {
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.divides, |s, t| Ok(Arc::new(s.read_divides(t)))));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.hops, |s, h| Ok(s.read_hop(h))));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.roles, |s, t| Ok(s.read_role_there(t))));
        sure(Cutoff::refresh_in(&mut &*st, |s| &s.keys.uses, |s, t| Ok(Arc::new(s.read_uses(t)))));
    }
}

/// The held role commits of one thing as this node reads them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Reading {
    log: RoleLog,
    /// The ends among them that do not stand.
    fallen: BTreeSet<CommitId>,
    /// What they say of keys.
    heard: Arc<Heard>,
    /// Per key a held record is of, the commits holding it: those that make it count, else all.
    made: BTreeMap<KeyId, BTreeSet<CommitId>>,
}

impl Reading {
    /// The keys shown that count for nothing by their own commit.
    #[cfg(debug_assertions)]
    pub(crate) fn void(&self) -> &BTreeSet<KeyId> {
        &self.heard.void
    }
}

/// Whose reading of the role commits: this node's (none), or a side's of a fork.
type Side<'a> = Option<&'a crate::sides::SideWalk>;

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

    /// Whether the ends of held role commit `c` on `t` stand (spec/commits.md §2 Basis).
    pub(crate) fn ends_stand(&self, by: Side<'_>, t: &Tid, c: &CommitId, m: &crate::engine::Meta) -> bool {
        let closes: Vec<u32> = (0u32..).zip(&m.header.aspects).filter(|(_, a)| crate::apply::validity::unmaking(&m.header, a)).map(|x| x.0).collect();
        match by {
            None => self.timelines().on(t).is_some_and(|on| on.stands(c, &closes)),
            Some(w) => w.tl.stands(c, &closes),
        }
    }

    /// Whether part `ai` of role commit `c` is valid.
    fn key_part_valid(&self, by: Side<'_>, c: &CommitId, m: &crate::engine::Meta, ai: usize) -> bool {
        match by {
            None => m.valid_at(ai),
            Some(w) => u32::try_from(ai).ok().and_then(|ai| w.tl.judge(&crate::apply::validity::reading_of(self, c, &m.header, &m.view).deltas(), ai)).is_some_and(|x| matches!(x, osis_perm::paths::Content::Valid(_))),
        }
    }

    /// Whether the keys part of held role commit `c` is valid by itself, here or on one of `sides`.
    fn makes_keys(&self, c: &CommitId, m: &crate::engine::Meta, sides: &[crate::sides::SideWalk]) -> bool {
        let Some(ai) = m.view.aspects.iter().position(|a| a.ak.as_str() == "keys.0") else { return false };
        m.valid_at(ai) || sides.iter().any(|w| self.key_part_valid(Some(w), c, m, ai))
    }

    /// `State::divides` afresh.
    pub(crate) fn read_divides(&self, t: &Tid) -> BTreeSet<Actor> {
        let sides = self.sides_of(t);
        let boxes = self.own_boxes(t);
        let void = |m: &Tid, j: &KeyId| !stands(&self.thing_keys(m), j) || sides.iter().any(|w| !stands(&self.keys_on(w, m), j));
        let open = |m: &Tid| !self.closed(m) || sides.iter().any(|w| !w.tl.paths().closed(m, None) && !self.destroyed(m));
        boxes.into_iter().filter(|(m, to)| if to.is_empty() { open(m) } else { to.iter().any(|j| void(m, j)) }).map(|x| Actor::Thing(x.0)).collect()
    }

    /// A walk per side of the forks that reach `t`. With none nothing walks: a walk reads the timeline whole.
    fn sides_of(&self, t: &Tid) -> Arc<Vec<crate::sides::SideWalk>> {
        let forks = self.forks_reaching(t);
        if forks.is_empty() { Arc::default() } else { self.side_walks(&forks) }
    }

    /// The boxes to thing actors in the held role commits of `t` that make a key, at that key, that a secret held names:
    /// each actor with the keys of it that it is sealed to, none where it is marked closed.
    ///
    /// Invariant: of a commit valid by itself alone, here or on a side: one that gives as another names it is anybody's,
    /// who would learn by a box it makes up whether an actor has a grant.
    pub(crate) fn own_boxes(&self, t: &Tid) -> Vec<(Tid, BTreeSet<KeyId>)> {
        let sides = self.sides_of(t);
        let mut out = Vec::new();
        for (c, m) in self.role_commits(t) {
            let Some(p) = self.ix.said.get(&c).filter(|p| !p.keys.records.is_empty() && self.makes_keys(&c, m, &sides)) else { continue };
            let names = self.names(&c);
            let own = names.iter().filter(|(b, ..)| p.keys.records.contains_key(&b.key) && p.keys.sealed_to.contains_key(b));
            out.extend(own.filter_map(|(_, a, to)| Some((a.thing()?, to.clone()))));
        }
        out
    }

    /// `m`'s keys as side `w` of a fork reads them.
    pub(crate) fn keys_on(&self, w: &crate::sides::SideWalk, m: &Tid) -> Arc<ThingKeys> {
        self.keys_by(m, |x| self.read_roles(Some(w), x).heard)
    }

    /// What this node reads of `t`'s role commits.
    pub(crate) fn role_reading(&self, t: &Tid) -> Arc<Reading> {
        self.keys.readings.get(t, || Arc::new(self.read_roles(None, t)))
    }

    fn read_roles(&self, by: Side<'_>, t: &Tid) -> Reading {
        let mut out = Reading::default();
        let commits: Vec<(CommitId, &crate::engine::Meta)> = self.role_commits(t).collect();
        let key_part = |m: &crate::engine::Meta| m.view.aspect(t, "keys.0").or_else(|| m.view.aspect(t, "secrets.0"));
        for (c, m) in &commits {
            let Some(r) = &m.header.role else { continue };
            out.log.add(*c, r.basis.clone(), r.beside.clone(), r.is_end());
            let tl = || by.map_or_else(|| &**self.timelines(), |w| &w.tl);
            let stands = !r.is_end() || match r.opens {
                Some(_) => self.leave(tl(), t, c).is_some_and(|l| l.0),
                None => self.ends_stand(by, t, c, m),
            };
            if !stands {
                out.fallen.insert(*c);
            }
            let keyed = key_part(m).is_none_or(|ai| self.key_part_valid(by, c, m, ai));
            let way = |i| by.map_or_else(|| self.timelines().verdicts(c), |w| &w.tl).way(&osis_perm::WriteId(*c, i));
            let turns = crate::apply::validity::turns_on(self, c, &m.header, t, way);
            if !turns.is_empty() && crate::apply::validity::applies_undecided(self, tl(), c, &m.header, &m.view, t, &turns) || !(stands && keyed) && ((0..m.view.aspects.len()).any(|ai| crate::apply::unjudgeable(self, c, &m.header, &m.view, ai)) || crate::apply::validity::undecided(self, tl(), c, &m.header, &m.view, t)) {
                out.log.freeze(c);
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
            let stands = out.log.counts(c, |e| !out.fallen.contains(e));
            if stands == Counts::Frozen {
                heard.frozen.extend(records.map(|x| *x.0));
                continue;
            }
            // one superseding a derived key recorded beside it is the thing's second at its first role commit
            let beside = u64::from(records.clone().any(|(_, r)| r.base.is_some()));
            let bounded = records.clone().filter(|(_, r)| r.base.is_none()).all(|(_, r)| out.log.bounds(c, r.n.saturating_sub(beside)));
            let names = self.names(c);
            let closed = part.is_none_or(|p| names.closed(&p.keys).all(|x| by.map_or_else(|| self.closed(&x), |w| w.tl.paths().closed(&x, None) || self.destroyed(&x))));
            let counts = self.key_part_valid(by, c, m, ai) && closed && stands == Counts::Yes && bounded && !records.clone().any(false_one);
            match (counts, part) {
                (true, Some(p)) => {
                    for k in p.keys.records.keys() {
                        good.entry(*k).or_default().insert(*c);
                    }
                    heard.said.push(osis_keys::Said::of(*c, &r.supersedes, &p.keys, &p.boxes, &names, self.ix.found.get(c).cloned().unwrap_or_default()))
                }
                (true, None) => heard.said.push(osis_keys::Said { supersedes: r.supersedes.clone(), ..Default::default() }),
                (false, _) => heard.void.extend(records.map(|x| *x.0)),
            }
        }
        // Invariant: a key is as good as its best commit: a copy of its record in a commit that does not count,
        // which anyone can sign, takes nothing from it
        heard.void.retain(|k| !good.contains_key(k));
        heard.frozen.retain(|k| !good.contains_key(k));
        let frozen = heard.frozen.clone();
        heard.void.retain(|k| !frozen.contains(k));
        shown.extend(good);
        out.made = shown;
        out.heard = Arc::new(heard);
        out
    }

    /// The secrets held of the grants on `t`, by which its boxes are named (spec/keys.md §3 Box names): its mint
    /// admin's from its record.
    fn box_secrets(&self, t: &Tid) -> Vec<(Actor, [u8; 32])> {
        let record = self.created(t).map(|r| (r.actor(), osis_keys::record_secret(r.nonce())));
        self.ix.held.secrets_on(t).chain(record).collect()
    }

    /// The secret the boxes this node writes `actor` on `t` are named by.
    pub(crate) fn box_secret(&self, t: &Tid, actor: &Actor) -> Option<[u8; 32]> {
        let record = self.created(t).filter(|r| r.actor() == *actor).map(|r| osis_keys::record_secret(r.nonce()));
        record.or_else(|| self.grant_secret(t, actor))
    }

    /// Whom the boxes of held role commit `c` are for, as far as a secret held here names them.
    pub(crate) fn names(&self, c: &CommitId) -> Arc<Names> {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.names, c, |s, c| Ok(Arc::new(s.read_names(c)))))
    }

    fn read_names(&self, c: &CommitId) -> Names {
        self.ix.said.get(c).map(|p| Names::read(&p.keys, &p.boxes, self.box_secrets(&p.thing), |m| self.known_keys(m))).unwrap_or_default()
    }

    /// Every key of `t` a held role commit tells of.
    fn known_keys(&self, t: &Tid) -> Arc<BTreeSet<KeyId>> {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.known, t, |s, t| Ok(Arc::new(s.read_known(t)))))
    }

    fn read_known(&self, t: &Tid) -> BTreeSet<KeyId> {
        let said = self.ix.said.by().get(t).into_iter().flatten().filter_map(|c| self.ix.said.get(c));
        let mut out: BTreeSet<KeyId> = said.flat_map(|p| p.keys.records.keys().chain(p.keys.carries.values().flatten())).copied().collect();
        out.extend(self.role_commits(t).filter_map(|(_, m)| m.header.role.as_ref()).flat_map(|r| &r.supersedes).copied());
        out
    }

    /// `t`'s keys as what counts leaves them (spec/keys.md §1 Counts). Where an actor's keys come from is
    /// this function's alone to say.
    pub(crate) fn thing_keys(&self, t: &Tid) -> Arc<ThingKeys> {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.rows, t, |s, t| Ok(s.read_keys(t))))
    }

    /// `thing_keys` afresh, over everything its boxes are sealed to keys of.
    pub(crate) fn read_keys(&self, t: &Tid) -> Arc<ThingKeys> {
        self.keys_by(t, |x| self.role_reading(x).heard.clone())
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
                go.extend(k.boxes.values().flatten().filter(|b| !b.1.is_empty()).filter_map(|b| b.0.thing()));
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

    /// Each actor whose grant on `t` stands, every `until` disregarded, with its role.
    pub(crate) fn standing(&self, t: &Tid) -> Vec<(Actor, Role)> {
        let Some(on) = self.timelines().on(t) else {
            return self.created(t).map(|r| (r.actor(), Role::Admin)).into_iter().collect();
        };
        on.actors().into_iter().filter(|(a, g)| !g.says_retain() && !a.thing().is_some_and(|m| self.unmade(&m))).map(|(a, g)| (a, g.role)).collect()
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
        let given = |a: &Actor, g: &Option<osis_perm::Grant>| *a != me && g.is_some_and(|g| g.role >= Role::Read && !g.says_retain());
        let boxed = on.applied().any(|(_, o)| o.target == *t && given(&o.actor, &o.grant))
            || !on.grant_at(&me, None).is_some_and(|g| g.role >= Role::Read && !g.says_retain())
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
            let own = |t: &Tid| self.mintings(t).any(|(c, _)| self.ix.commits.get(&c).is_some_and(|m| m.view.aspect(t, "keys.0").is_some()));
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

    /// The boxes this node may add at `t`'s keys (spec/keys.md §6 Re-seal).
    pub(crate) fn boxes_missing(&self, t: &Tid) -> Vec<Seal> {
        self.with_roster(t, |w, r| osis_keys::missing(w, r, |k| self.read_key(t, k).is_some()))
    }

    fn with_roster<T>(&self, t: &Tid, f: impl FnOnce(&World, &Roster) -> T) -> T {
        let readers = self.key_readers(t);
        let author_reads = |c: &CommitId| self.ix.commits.get(c).is_none_or(|m| self.reads_standing(&Actor::Key(crate::apply::validity::signing_key(self, &m.view)), t));
        let roster = Roster { thing: t, readers: &readers, author_reads: &author_reads, passed: self.complete_pass(t) };
        f(&self.world_of(t), &roster)
    }

    /// Whether the node may encrypt under `t`'s write key (spec/keys.md §10): it holds it, and no
    /// rotation is due of `t` or of the mint admin it derives from, nor a grant on either to finalize.
    pub(crate) fn may_encrypt(&self, t: &Tid) -> bool {
        let at = self.derives_from(t).unwrap_or(*t);
        self.write_key(t).is_some() && self.rotation_why(&at).is_none() && self.finalizable(&at).is_empty()
    }

    // ---- what rests on what ----

    /// What key `k` of `t` rests on, of `t` and of every thing below it (spec/keys.md §7): the ends its commit
    /// does and the actors it marks closed, those of each key its commit's boxes seal it to, and of a derived key its base's. One whose record
    /// went rests on what a key carrying it does. None where that cannot be told: one of them is frozen
    /// (spec/keys.md §1), or no held commit says.
    /// Invariant: whoever an end or a close inside an actor left out opens no key sealed to the actor's keys
    /// since, so those count as the thing's own do.
    fn rests(&self, t: &Tid, k: &KeyId) -> Option<BTreeSet<Ground>> {
        let (mut out, mut seen, mut go) = (BTreeSet::new(), BTreeSet::from([(*t, *k)]), vec![(*t, *k)]);
        while let Some((t, k)) = go.pop() {
            let keys = self.thing_keys(&t);
            if keys.frozen.contains(&k) {
                return None;
            }
            let r = self.role_reading(&t);
            let mut to: Vec<(Tid, KeyId)> = Vec::new();
            if let Some(cs) = r.made.get(&k) {
                for c in cs {
                    out.extend(r.log.ends(c)?.into_iter().map(Ground::End));
                    let names = self.names(c);
                    let boxes = names.iter().filter(|x| x.0.key == k);
                    out.extend(self.ix.said.get(c).iter().filter(|p| p.keys.records.contains_key(&k)).flat_map(|p| names.closed(&p.keys)).map(Ground::Closed));
                    to.extend(boxes.filter_map(|(_, a, ks)| Some((a.thing().filter(|m| !m.is_public())?, ks))).flat_map(|(m, ks)| ks.iter().map(move |k| (m, *k))));
                }
            } else if let Some((base, _)) = self.derived_keys(&t).get(&k) {
                to.push((self.mint_admin(&t)?, *base));
            } else {
                to.push((t, *keys.carries.iter().find(|(at, c)| c.contains(&k) && r.made.contains_key(*at))?.0));
            }
            go.extend(to.into_iter().filter(|x| seen.insert(*x)));
        }
        Some(out)
    }

    /// Whether key `k` of `t` may be carried at a key resting on `at` (spec/keys.md §7).
    pub(crate) fn may_carry(&self, t: &Tid, k: &KeyId, at: &BTreeSet<Ground>) -> bool {
        self.rests(t, k).is_some_and(|e| osis_keys::may_carry(&e, at, |g| self.ground(g) == End::Void))
    }

    /// Whether key `k` of `t` is of another side of a fork (spec/keys.md §10): it rests on an end this
    /// node's side defeats, or marks an actor closed that only another side closes.
    pub(crate) fn key_of_another_side(&self, t: &Tid, k: &KeyId) -> bool {
        self.rests(t, k).is_some_and(|on| on.iter().any(|g| self.ground(g) == End::Elsewhere))
    }

    /// How what a key rests on stands: the one answer history, passing on and reading go by.
    fn ground(&self, g: &Ground) -> End {
        let c = match g {
            Ground::End(c) => c,
            Ground::Closed(m) => return if !self.closed(m) && !self.forks_reaching(m).is_empty() { End::Elsewhere } else { End::Stands },
        };
        let Some(t) = self.ix.commits.get(c).and_then(|m| m.view.aspects.first().map(|a| a.tid)) else { return End::Stands };
        match self.role_reading(&t).fallen.contains(c) {
            false => End::Stands,
            true if self.sides_stand(&t, c) => End::Elsewhere,
            true => End::Void,
        }
    }

    /// What a key made now on `t` rests on: by its basis, the closed actors it marks, and the current keys of the
    /// actors it is boxed to.
    pub(crate) fn rests_now(&self, t: &Tid) -> BTreeSet<Ground> {
        let r = self.role_reading(t);
        let own = self.role_head(t).basis.iter().filter_map(|c| r.log.ends(c)).flatten().map(Ground::End).collect::<Vec<_>>();
        let actors: Vec<Tid> = self.key_readers(t).keys().filter_map(Actor::thing).filter(|m| !m.is_public()).collect();
        let below = actors.iter().flat_map(|m| self.thing_keys(m).current().into_iter().filter_map(|k| self.rests(m, &k)).flatten().collect::<Vec<_>>());
        own.into_iter().chain(self.closed_readers(t).into_iter().map(Ground::Closed)).chain(below).collect()
    }

    /// What key `k` of `t` rests on, for an entry added at it.
    pub(crate) fn rests_of(&self, t: &Tid, k: &KeyId) -> BTreeSet<Ground> {
        self.rests(t, k).unwrap_or_default()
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
        // a statement changes nothing, so nothing rests on it and no commit waits for one
        let states = |c: &CommitId| self.ix.said.get(c).is_some_and(|p| p.states);
        let basis = r.log.newest(|c| !states(c) && valid(c), |e| !r.fallen.contains(e));
        let beside = r.log.beside(&basis, applied);
        RoleHead { basis, beside, ..RoleHead::default() }
    }

    // ---- what is kept ----

    /// The unspent keys of `t` (spec/keys.md §9): its tips, and those a box at an unspent key of a thing
    /// held here is sealed to.
    pub(crate) fn unspent(&self, t: &Tid) -> Arc<BTreeSet<KeyId>> {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.unspent, t, |s, t| Ok(Arc::new(s.read_unspent(t)))))
    }

    fn read_unspent(&self, t: &Tid) -> BTreeSet<KeyId> {
        let keys = self.thing_keys(t);
        let mut out = keys.tips();
        let mut seen = BTreeSet::from([*t]);
        // the things `t` reads, and those that read by them, whose boxes may name its keys
        let mut go: Vec<Tid> = self.ix.held.named_on(t).copied().collect();
        while let Some(x) = go.pop() {
            if seen.insert(x) {
                go.extend(self.ix.held.named_on(x).copied());
            }
        }
        let world = self.key_world(seen.iter().copied(), |x| self.thing_keys(x));
        out.extend(osis_keys::unspent(&world).remove(t).unwrap_or_default());
        // and what any side of a fork held here keeps: a store serves every side, and a reader may take another
        let forks = self.forks_reaching(t);
        if !forks.is_empty() {
            for w in self.side_walks(&forks).iter() {
                let world = self.key_world(seen.iter().copied(), |x| self.keys_on(w, x));
                out.extend(osis_keys::unspent(&world).remove(t).unwrap_or_default());
                out.extend(&self.keys_on(w, t).frozen);
            }
        }
        // a key that does not count stays while a held section names it and no tip carries it
        let named = self.role_reading(t).heard.void.iter().filter(|k| self.ix.opened_under.by().contains_key(&(*t, **k)) && !out.iter().any(|x| keys.carries(x, k))).copied().collect::<Vec<_>>();
        out.extend(named);
        // what cannot be judged yet may count once it is
        out.extend(&keys.frozen);
        out
    }

    /// Whether what held role commit `c` writes of keys is spent: its parts go (spec/keys.md §9).
    pub(crate) fn keys_spent(&self, c: &CommitId) -> bool {
        let Some(p) = self.ix.said.get(c) else { return false };
        let at = p.at();
        !at.is_empty() && self.unspent(&p.thing).is_disjoint(&at)
    }

    /// Whether the keys parts `p` of a commit need write, or read alone (spec/keys.md §1 Who adds), by
    /// what its own grants as written give. A statement needs a role, whichever.
    pub(crate) fn keys_need(&self, c: &CommitId, p: &Part) -> Role {
        if p.states && !p.keyed() {
            return Role::Sync;
        }
        let granted = self.granted_by(c);
        // by its own grants and the record: who reads it later reads it alike
        let record = self.created(&p.thing).map(|r| (r.actor(), osis_keys::record_secret(r.nonce())));
        let secrets = granted.iter().filter_map(|a| Some((*a, self.ix.held.secret_in(c, a)?))).chain(record);
        let names = Names::read(&p.keys, &p.boxes, secrets, |_| Arc::default());
        if p.needs_write(&names, &granted, self.mint_admin(&p.thing)) { Role::Write } else { Role::Read }
    }

    /// Whether every grant write of held commit `c` giving read or above applies.
    pub(crate) fn grants_apply(&self, c: &CommitId) -> bool {
        let tl = self.timelines().verdicts(c);
        let ops = self.ix.held.grant_commit(c).map(|r| r.ops.as_slice()).unwrap_or_default();
        let gives = |g: &Option<osis_perm::Grant>| g.is_some_and(|g| g.role >= Role::Read && !g.says_retain());
        (0u32..).zip(ops).filter(|(_, o)| gives(&o.grant)).all(|(i, _)| tl.is_applied(&osis_perm::WriteId(*c, i)))
    }

    /// The actors the grant writes of held commit `c` give read or above.
    pub(crate) fn granted_by(&self, c: &CommitId) -> BTreeSet<Actor> {
        let ops = self.ix.held.grant_commit(c).map(|r| r.ops.as_slice()).unwrap_or_default();
        ops.iter().filter(|o| o.grant.is_some_and(|g| g.role >= Role::Read && !g.says_retain())).map(|o| o.actor).collect()
    }
}

/// Whether key `j` counts in `keys`, as one no record is held of does.
pub(crate) fn stands(keys: &ThingKeys, j: &KeyId) -> bool {
    !keys.frozen.contains(j) && !keys.failed.contains(j)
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
    /// (spec/sync-status.md §3 Who stranded, §4): none where it opens one.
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
                let sealed = |a: &Actor, to: &BTreeSet<KeyId>| a.thing().is_none_or(|x| x.is_public() || to.iter().all(|k| self.read_key(&x, k).is_some()));
                if self.names(&c).iter().any(|(b, a, to)| b.key == *k && p.boxes.contains(b) && reads(a) && sealed(a, to)) {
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
