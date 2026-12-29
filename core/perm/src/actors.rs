//! Actors and their keys (spec/actors.md): the successions held and trusted, and what became of each actor's sets (`unit`)
//! and keys (`Auth`) as they come and go.
//!
//! Invariant: successions are judged by their keys alone, so what an actor's sets are is a function of its record and the
//! successions held. Which of rivals a node goes by reads its trust and whom it sees to be out (`Unit::new`).

use crate::auth::{Ask, Auth};
use crate::unit::{Form, Stand, Unit};
use osis_base::flat::{Map, Set, SetMap};
use osis_base::{ActorId, ActorKeyId, CommitId, LevelKeys, Role, SuccessionId, Tid, Ts};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The keys of one set by name: of each level the key a commit at it is signed with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Keys {
    /// None: the pair for write and read that a lower succession gives.
    pub admin: Option<ActorKeyId>,
    pub write: ActorKeyId,
    pub read: ActorKeyId,
}

impl Keys {
    pub fn one(k: ActorKeyId) -> Keys {
        Keys { admin: Some(k), write: k, read: k }
    }
    pub fn of(s: &LevelKeys) -> Keys {
        Keys { admin: Some(s.at(Role::Admin).id()), write: s.at(Role::Write).id(), read: s.at(Role::Read).id() }
    }
    pub(super) fn all(&self) -> impl Iterator<Item = ActorKeyId> {
        self.admin.into_iter().chain([self.write, self.read])
    }
    /// The highest level `k` is of here.
    pub(super) fn level(&self, k: &ActorKeyId) -> Option<Role> {
        if self.admin == Some(*k) {
            Some(Role::Admin)
        } else if self.write == *k {
            Some(Role::Write)
        } else {
            (self.read == *k).then_some(Role::Read)
        }
    }
}

/// What a succession gives (spec/actors.md §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gives {
    /// A whole set; with `admin` none, the lower one.
    Keys(Keys),
    /// A closing one: nothing.
    Nothing,
    /// One that hands over: a set that is there.
    To(SuccessionId),
}

impl From<&osis_base::Gives> for Gives {
    fn from(g: &osis_base::Gives) -> Gives {
        use osis_base::Gives as G;
        match g {
            G::Whole(k) => Gives::Keys(Keys::of(k)),
            G::Lower { write, read } => Gives::Keys(Keys { admin: None, write: write.id(), read: read.as_ref().unwrap_or(write).id() }),
            G::Nothing => Gives::Nothing,
            G::To(s) => Gives::To(*s),
        }
    }
}

/// A held succession.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Succession {
    pub id: SuccessionId,
    pub actor: ActorId,
    pub ts: Ts,
    /// The wall ms this node received it at.
    pub received: u64,
    pub signed: Vec<ActorKeyId>,
    pub gives: Gives,
    /// The sets it replaces, and those of them it puts out (spec/actors.md §2).
    pub names: Vec<SuccessionId>,
    pub puts_out: Vec<SuccessionId>,
    /// Who made it, where this node is behind the actor and opened that (spec/actors.md §6).
    pub inner_author: Option<InnerAuthor>,
}

impl Succession {
    /// The set it hands over to.
    pub(super) fn to(&self) -> Option<&SuccessionId> {
        if let Gives::To(s) = &self.gives { Some(s) } else { None }
    }
}

/// Who wrote a commit, a step in: `actor` through which its writer has its role on `thing`, the keys of it that signed, and
/// where this node is behind that one too, who wrote it there.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InnerAuthor {
    pub thing: Tid,
    pub actor: ActorId,
    pub signed: Vec<ActorKeyId>,
    pub inner: Option<Box<InnerAuthor>>,
}

/// Where this node comes to several ends of an actor's keys: a commit is to pass at each, or at one.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Rivals {
    Own,
    Any,
}

/// A fork of an actor's keys (spec/actors.md §3.3): its ends, and those of them this node comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyFork {
    pub actor: ActorId,
    pub rivals: BTreeSet<SuccessionId>,
    pub by: BTreeSet<SuccessionId>,
}

/// The actors whose key units are held.
#[derive(Clone, Debug, Default)]
pub struct Actors {
    first: Map<ActorId, Keys>,
    held: Map<SuccessionId, Arc<Succession>>,
    of: SetMap<ActorId, SuccessionId>,
    units: Map<ActorId, Arc<Unit>>,
    /// The successions trusted (spec/actors.md §3.2), held or not.
    trust: Set<SuccessionId>,
    /// Per actor, those of its successions trusted at the end of the last batch; what was said to be trusted since; and the
    /// actors whose own moved since.
    trusted: SetMap<ActorId, SuccessionId>,
    said: Set<SuccessionId>,
    moved: Set<ActorId>,
    /// Those made by one who is out.
    out: Set<SuccessionId>,
}

/// What an update of successions moved: the actors, and per actor and key by which a commit may read otherwise, after which ms
/// one signed with it alone came that does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Moved {
    pub actors: BTreeSet<ActorId>,
    pub keys: BTreeMap<(ActorId, ActorKeyId), u64>,
}

impl Actors {
    pub fn holds(&self, s: &SuccessionId) -> bool {
        self.held.contains_key(s)
    }
    /// Whether held succession `s` counts (spec/actors.md §2).
    pub fn counts(&self, s: &SuccessionId) -> bool {
        self.held.get(s).and_then(|x| self.units.get(&x.actor)).is_some_and(|u| u.form.at(s).is_some())
    }
    /// Whether `s` is a held lower one.
    pub fn is_lower(&self, s: &SuccessionId) -> bool {
        self.held.get(s).is_some_and(|s| matches!(s.gives, Gives::Keys(k) if k.admin.is_none()))
    }
    pub fn succession(&self, s: &SuccessionId) -> Option<&Succession> {
        self.held.get(s).map(|s| &**s)
    }
    /// The held one that words name so.
    pub(super) fn named(&self, c: &CommitId) -> Option<&Succession> {
        self.succession(&SuccessionId(c.0))
    }
    pub fn trust(&self) -> impl Iterator<Item = SuccessionId> + '_ {
        self.trust.iter().copied()
    }

    /// Takes in records of actors that came (with their first keys) or went, and successions that came or went.
    pub fn sync(&mut self, first: &[(ActorId, Option<Keys>)], gone: &[SuccessionId], came: &[Succession], worded: &dyn Fn(&SuccessionId) -> bool) -> Moved {
        let mut of = BTreeSet::new();
        for (f, k) in first {
            of.insert(*f);
            match k {
                Some(k) => self.first.insert(*f, *k),
                None => self.first.remove(f),
            };
        }
        for id in gone {
            if let Some(s) = self.held.remove(id) {
                self.of.remove(&s.actor, id);
                of.insert(s.actor);
            }
        }
        // the actors that had what they have but for successions new to them
        let mut grown: BTreeMap<ActorId, Vec<Arc<Succession>>> = BTreeMap::new();
        for s in came.iter().filter(|s| !of.contains(&s.actor)) {
            grown.entry(s.actor).or_default().push(Arc::new(s.clone()));
        }
        for s in came {
            of.insert(s.actor);
            self.of.insert(s.actor, s.id);
            self.held.insert(s.id, Arc::new(s.clone()));
        }
        self.renew(of, Some(grown), worded)
    }

    /// Works out the units of `of` again; `came`: with what sets they have, those there with these successions beside what they had.
    fn renew(&mut self, of: BTreeSet<ActorId>, came: Option<BTreeMap<ActorId, Vec<Arc<Succession>>>>, worded: &dyn Fn(&SuccessionId) -> bool) -> Moved {
        let mut out = Moved::default();
        for f in of {
            let was = self.units.get(&f).cloned();
            let form = self.first.get(&f).map(|k| match (&was, &came) {
                (Some(u), None) => u.form.clone(),
                (Some(u), Some(came)) if let Some(came) = came.get(&f) => Arc::new(u.form.grown(came.clone())),
                _ => Arc::new(Form::new(&f, *k, self.of.of(&f).iter().filter_map(|c| self.held.get(c)).cloned().collect())),
            });
            let now = form.map(|form| Arc::new(Unit::new(form, |s| self.trust.contains(s), |s| self.out.contains(s))));
            if came.is_none() && was.as_ref().zip(now.as_ref()).is_some_and(|(a, b)| a.same(b)) {
                continue;
            }
            self.moved.insert(f);
            out.actors.insert(f);
            let keys: BTreeSet<ActorKeyId> = match (&was, &now) {
                (Some(a), Some(b)) => b.moved_since(a),
                (a, b) => a.iter().chain(b).flat_map(|u| u.form.with.keys().copied()).collect(),
            };
            for k in keys {
                // (one signed with several may read otherwise though none of them does alone)
                let mut from = u64::MAX - 1;
                let of = |u: &Option<Arc<Unit>>, l| u.as_ref().filter(|u| u.form.with.contains_key(&k)).map(|u| u.auth(&[k], l, Rivals::Own)).unwrap_or_default();
                for l in [Role::Read, Role::Write, Role::Admin] {
                    let (a, b) = (of(&was, l), of(&now, l));
                    if a != b {
                        // (one asked for other words may read otherwise wherever it needs one)
                        from = from.min(a.until(worded)).min(b.until(worded));
                    }
                }
                out.keys.insert((f, k), from);
            }
            match now {
                Some(u) => self.units.insert(f, u),
                None => self.units.remove(&f),
            };
        }
        out
    }

    /// Whose a commit of `f` signed with `keys` is at level `l`. An actor not held has no key known.
    pub fn auth(&self, f: &ActorId, keys: &[ActorKeyId], l: Role, rivals: Rivals) -> Auth {
        self.units.get(f).map(|u| u.auth(keys, l, rivals)).unwrap_or_default()
    }

    /// The highest level one of `keys` was ever of for `f`, on whatever line.
    pub fn level(&self, f: &ActorId, keys: &[ActorKeyId]) -> Option<Role> {
        let u = self.units.get(f)?;
        keys.iter().filter_map(|k| u.form.with.get(k)).map(|w| w.level).max()
    }

    /// The ends of `f`'s keys that this node comes to, or all there are (`all`), what a node signs with and replaces: by name. A lower one's
    /// admin key is that of the whole set it is of.
    pub fn ends(&self, f: &ActorId, all: bool) -> Vec<(SuccessionId, Keys)> {
        self.units.get(f).map(|u| u.ends(f, all)).unwrap_or_default()
    }

    /// Each set of keys that `f` was given by a succession that counts, or first, by name, and how it stands at admin, write and read.
    pub fn stands(&self, f: &ActorId) -> Vec<(SuccessionId, Keys, [Stand; 3])> {
        self.units.get(f).map(|u| u.stands(f)).unwrap_or_default()
    }

    /// The whole set that set `s` of `f` is of.
    pub fn whole(&self, f: &ActorId, s: &SuccessionId) -> Option<SuccessionId> {
        let u = self.units.get(f)?;
        let base = u.form.sets.get(u.form.at(s)?)?.base;
        Some(u.form.by(base).unwrap_or_else(|| SuccessionId::first(f)))
    }

    /// Per key of `f`, the ms after which and by which came what it signed that a succession may take by its date.
    pub fn late(&self, f: &ActorId) -> Vec<(ActorKeyId, u64, u64)> {
        self.taken(f, |a| Some((a.until, a.late)))
    }

    /// What of its actor's held succession `s` may turn: of what came by its date too where it may be answered (`all`), else as `late`.
    pub fn late_by(&self, s: &SuccessionId, all: bool) -> Vec<(ActorKeyId, u64, u64)> {
        let Some(f) = self.held.get(s).map(|s| s.actor) else { return vec![] };
        self.taken(&f, |a| (a.by == *s).then_some((if all { 0 } else { a.until }, a.late)))
    }

    fn taken(&self, f: &ActorId, of: impl Fn(&Ask) -> Option<(u64, u64)>) -> Vec<(ActorKeyId, u64, u64)> {
        let join = |a: (u64, u64), b: (u64, u64)| (a.0.min(b.0), a.1.max(b.1));
        let all = self.units.get(f).map(|u| u.taken()).unwrap_or_default();
        all.into_iter().filter_map(|(k, l)| l.iter().filter_map(&of).filter(|t| t.0 < t.1).reduce(join).map(|t| (k, t.0, t.1))).collect()
    }

    /// The successions of `f` this node goes by.
    pub fn goes_by(&self, f: &ActorId) -> BTreeSet<SuccessionId> {
        self.units.get(f).into_iter().flat_map(|u| u.goes_by()).collect()
    }

    /// Whether this node goes by held succession `s`.
    pub fn is_gone_by(&self, s: &SuccessionId) -> bool {
        self.held.get(s).and_then(|x| self.units.get(&x.actor)).is_some_and(|u| u.form.at(s).is_some_and(|x| u.has(x)))
    }

    /// Whether `keys` of `f` sign at level `l` for ends alone that this node does not come to.
    pub fn beside(&self, f: &ActorId, keys: &[ActorKeyId], l: Role) -> bool {
        let of = |all| self.ends(f, all).iter().any(|e| keys.iter().any(|k| e.1.level(k) >= Some(l)));
        !of(false) && of(true)
    }

    /// The successions this node goes by that a commit signed with `keys`, received at `received`, does not pass by itself, as another node is to
    /// hear: whether it came in time against each.
    pub fn against(&self, f: &ActorId, keys: &[ActorKeyId], l: Role, received: u64) -> BTreeMap<SuccessionId, bool> {
        self.auth(f, keys, l, Rivals::Own).asked().map(|a| (a.by, self.held.get(&a.by).is_some_and(|s| received <= s.ts.wall_ms().0 && received < s.received))).collect()
    }

    /// The forks of keys held.
    pub fn forks(&self) -> Vec<KeyFork> {
        let of = |u: &Unit, all: bool| u.all.iter().filter(|&&x| all || u.is_current(x)).filter_map(|&x| u.form.by(x)).collect();
        self.units.iter().filter(|(_, u)| u.all.len() > 1).map(|(f, u)| KeyFork { actor: *f, rivals: of(u, true), by: of(u, false) }).collect()
    }

    /// The end of a batch: the successions gone by are the trusted ones, and no others.
    pub fn trust_path(&mut self) {
        for s in std::mem::take(&mut self.said) {
            match self.held.get(&s).map(|s| s.actor) {
                Some(f) => _ = self.moved.insert(f),
                None => _ = self.trust.remove(&s),
            }
        }
        for f in std::mem::take(&mut self.moved) {
            let on = self.goes_by(&f);
            // (those of `trusted` are gone, some of them)
            let had = self.trusted.of(&f).iter().chain(self.of.of(&f).iter().filter(|s| self.trust.contains(*s)));
            for s in had.filter(|s| !on.contains(*s)).copied().collect::<Vec<_>>() {
                self.trusted.remove(&f, &s);
                self.trust.remove(&s);
            }
            for s in on {
                if !self.trust.contains(&s) || !self.trusted.of(&f).contains(&s) {
                    self.trusted.insert(f, s);
                    self.trust.insert(s);
                }
            }
        }
    }

    /// Those trusted of actors whose keys may lead to several ends: what a node keeps across restarts, as it goes by all others whatever it trusts.
    pub fn answers(&self) -> BTreeSet<SuccessionId> {
        self.units.iter().filter(|(_, u)| u.all.len() > 1).flat_map(|(f, _)| self.trusted.of(f).iter().copied().collect::<Vec<_>>()).filter(|s| self.trust.contains(s)).collect()
    }

    pub fn set_trust(&mut self, trust: BTreeSet<SuccessionId>, worded: &dyn Fn(&SuccessionId) -> bool) -> Moved {
        self.said = trust.iter().copied().chain(self.trust.iter().copied()).collect();
        self.trust = trust.into_iter().collect();
        self.renew(self.units.keys().copied().collect(), None, worded)
    }

    /// Goes by the line of end `s` alone.
    pub fn choose(&mut self, s: &SuccessionId, worded: &dyn Fn(&SuccessionId) -> bool) -> Moved {
        let Some(f) = self.held.get(s).map(|s| s.actor) else { return Moved::default() };
        let line: Vec<SuccessionId> = self.units.get(&f).map(|u| u.line_of(s)).unwrap_or_default();
        for r in self.of.of(&f).iter().copied().collect::<Vec<_>>() {
            self.trust.remove(&r);
        }
        self.trust.extend(line.iter().copied());
        self.said.extend(line);
        self.renew([f].into(), None, worded)
    }

    /// Of the actors with several ends of their keys, the successions of which it is known who made them.
    pub fn inner_authors(&self) -> Vec<(SuccessionId, Role, InnerAuthor)> {
        let of = self.units.iter().filter(|(_, u)| u.all.len() > 1).flat_map(|(f, _)| self.of.of(f).iter().filter_map(|s| self.held.get(s)).collect::<Vec<_>>());
        of.filter_map(|s| Some((s.id, if self.is_lower(&s.id) { Role::Write } else { Role::Admin }, s.inner_author.clone()?))).collect()
    }

    pub fn out(&self) -> &Set<SuccessionId> {
        &self.out
    }

    pub fn set_out(&mut self, out: Set<SuccessionId>, worded: &dyn Fn(&SuccessionId) -> bool) -> Moved {
        let of = [&self.out, &out].into_iter().flatten().filter_map(|s| self.held.get(s)).map(|s| s.actor).collect();
        self.out = out;
        self.renew(of, None, worded)
    }
}
