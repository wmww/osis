//! Actors and their keys (spec/actors.md): the successions held and trusted, and what became of each actor's sets (`unit`)
//! and keys (`Auth`) as they come and go.
//!
//! Invariant: successions are judged by their keys alone, so what an actor's sets are is a function of its record and the
//! successions held. Which of rivals a node goes by reads its trust and whom it sees to be out (`Unit::new`).

use crate::auth::Auth;
use crate::unit::{Form, Ix, Stand, Unit};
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
}

impl From<&osis_base::Gives> for Gives {
    fn from(g: &osis_base::Gives) -> Gives {
        use osis_base::Gives as G;
        match g {
            G::Whole(k) => Gives::Keys(Keys::of(k)),
            G::Lower { write, read } => Gives::Keys(Keys { admin: None, write: write.id(), read: read.as_ref().unwrap_or(write).id() }),
            G::Nothing => Gives::Nothing,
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
    /// The sets it replaces, and of a whole one the lower successions it takes in (spec/actors.md §2).
    pub names: Vec<SuccessionId>,
    /// Who made it, where this node is behind the actor and opened that (spec/actors.md §6).
    pub inner_author: Option<InnerAuthor>,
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

/// How rivals are read: those this node goes by; every one, each asked for; or every one, any of them enough.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Rivals {
    Own,
    All,
    Any,
}

/// Rivals of one actor (spec/actors.md §3.4): the successions, and the one this node goes by where it goes by one alone.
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
    /// The successions trusted (spec/actors.md §3.3), held or not.
    trust: Set<SuccessionId>,
    /// Per actor, those of its successions trusted at the end of the last batch; what was said to be trusted since; and the
    /// actors whose own moved since.
    trusted: SetMap<ActorId, SuccessionId>,
    said: Set<SuccessionId>,
    moved: Set<ActorId>,
    /// Those left out as the last of each of their lines was made by one who is out.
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
    pub fn sync(&mut self, first: &[(ActorId, Option<Keys>)], gone: &[SuccessionId], came: &[Succession]) -> Moved {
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
        self.renew(of, Some(grown))
    }

    /// Works out the units of `of` again; `came`: with what sets they have, those there with these successions beside what they had.
    fn renew(&mut self, of: BTreeSet<ActorId>, came: Option<BTreeMap<ActorId, Vec<Arc<Succession>>>>) -> Moved {
        let mut out = Moved::default();
        for f in of {
            let was = self.units.get(&f).cloned();
            let form = self.first.get(&f).map(|k| match (&was, &came) {
                (Some(u), None) => u.form.clone(),
                (Some(u), Some(came)) if let Some(form) = came.get(&f).and_then(|came| u.form.grown(came.clone())) => Arc::new(form),
                _ => Arc::new(Form::new(&f, *k, self.of.of(&f).iter().filter_map(|c| self.held.get(c)).cloned().collect())),
            });
            let now = form.map(|form| Arc::new(Unit::new(form, |s| self.trust.contains(s), |s| self.out.contains(s))));
            if came.is_none() && was.as_ref().zip(now.as_ref()).is_some_and(|(a, b)| a.on().eq(b.on())) {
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
                        from = from.min(a.until()).min(b.until());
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

    /// The sets of `f` current at level `l`: here, or on every line (`all`), what a node signs with and replaces.
    pub fn current(&self, f: &ActorId, l: Role, all: bool) -> Vec<Keys> {
        self.units.get(f).into_iter().flat_map(|u| u.current(l, all).into_iter().filter_map(|x| u.form.keys(x))).collect()
    }

    /// Each set of keys that `f` was given by a succession that counts, or first, by name, and how it stands at admin, write and read.
    pub fn stands(&self, f: &ActorId) -> Vec<(SuccessionId, Keys, [Stand; 3])> {
        self.units.get(f).map(|u| u.stands(f)).unwrap_or_default()
    }

    /// The sets of `f` current at level `l` on some line, by name (spec/actors.md §2).
    pub fn ends(&self, f: &ActorId, l: Role) -> Vec<(SuccessionId, Keys)> {
        self.units.get(f).map(|u| u.ends(f, l)).unwrap_or_default()
    }

    /// What a succession of `f` at level `l` signed with `keys` is to name (spec/actors.md §2, §8): the sets that end a line and have
    /// one of these at that level, those of rivals this node does not go by among them, and for a whole one the lower successions it goes by
    /// that came of these, whoever made them.
    pub fn names(&self, f: &ActorId, l: Role, keys: &[ActorKeyId]) -> BTreeSet<SuccessionId> {
        self.units.get(f).map(|u| u.names(f, l, keys)).unwrap_or_default()
    }

    /// Per key of `f`, the ms after which and by which came what it signed that a succession may take by its date.
    pub fn late(&self, f: &ActorId) -> Vec<(ActorKeyId, u64, u64)> {
        self.units.get(f).map(|u| u.form.taken().into_iter().map(|(k, t)| (k, t.0, t.1)).collect()).unwrap_or_default()
    }

    /// `late`, of what held succession `s` may take alone.
    pub fn late_by(&self, s: &SuccessionId) -> Vec<(ActorKeyId, u64, u64)> {
        let takes = self.held.get(s).and_then(|x| self.units.get(&x.actor)).and_then(|u| u.form.takes(u.form.at(s)?));
        takes.filter(|_| self.is_gone_by(s)).map(|(keys, after, by)| keys.into_iter().map(|k| (k, after, by)).collect()).unwrap_or_default()
    }

    /// The successions of `f` this node goes by.
    pub fn goes_by(&self, f: &ActorId) -> BTreeSet<SuccessionId> {
        self.units.get(f).into_iter().flat_map(|u| u.goes_by()).collect()
    }

    /// Whether this node goes by held succession `s`.
    pub fn is_gone_by(&self, s: &SuccessionId) -> bool {
        self.held.get(s).and_then(|x| self.units.get(&x.actor)).is_some_and(|u| u.form.at(s).is_some_and(|x| u.has(x)))
    }

    /// Whether `f`'s succession `s` is on a line of its own still: this node does not go by it, and what that line ends with is
    /// not what it goes by.
    pub fn apart(&self, f: &ActorId, s: &SuccessionId) -> bool {
        let Some(u) = self.units.get(f) else { return false };
        let Some(x) = u.form.at(s) else { return false };
        !u.has(x) && !u.form.ends(x).into_iter().any(|e| u.ended().contains(&u.form.keys(e)))
    }

    /// The successions of `f` that a commit signed with `keys`, received at `received`, does not pass by itself, on whatever
    /// line: each that a word is to be written against (spec/actors.md §5.4), and whether it came in time against that one.
    pub fn against(&self, f: &ActorId, keys: &[ActorKeyId], l: Role, received: u64) -> BTreeMap<SuccessionId, bool> {
        let auth = self.auth(f, keys, l, Rivals::All);
        let in_time = |s: &SuccessionId| self.held.get(s).is_some_and(|s| received <= s.ts.wall_ms().0 && received < s.received);
        // (what came in time here reads as not asked, but another node is to hear of it)
        auth.each().filter(|t| t.3.is_none()).map(|t| (t.0, in_time(&t.0))).collect()
    }

    /// The forks of keys held (spec/actors.md §3.4).
    pub fn forks(&self) -> Vec<KeyFork> {
        let of = |(f, u): (&ActorId, &Arc<Unit>)| {
            let one = |r: Vec<Ix>| {
                let ids = |g: &dyn Fn(&Ix) -> bool| r.iter().copied().filter(g).filter_map(|x| u.form.by(x)).collect();
                KeyFork { actor: *f, rivals: ids(&|_| true), by: ids(&|x| u.has(*x)) }
            };
            u.form.forks(u.on()).into_iter().map(one).collect::<Vec<_>>()
        };
        self.units.iter().filter(|(_, u)| u.form.sets.len() > 2).flat_map(of).collect()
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

    /// Those trusted that have rivals: what a node keeps across restarts, as it goes by all others whatever it trusts.
    pub fn answers(&self) -> BTreeSet<SuccessionId> {
        let of = |u: &Arc<Unit>| u.form.rivals(0..u.form.sets.len()).filter(|l| l.len() > 1).flatten().filter_map(|&x| u.form.by(x)).filter(|s| self.trust.contains(s)).collect::<Vec<_>>();
        self.units.values().filter(|u| u.form.sets.len() > 2).flat_map(of).collect()
    }

    pub fn set_trust(&mut self, trust: BTreeSet<SuccessionId>) -> Moved {
        self.said = trust.iter().copied().chain(self.trust.iter().copied()).collect();
        self.trust = trust.into_iter().collect();
        self.renew(self.units.keys().copied().collect(), None)
    }

    /// Goes by `s` in place of its rivals.
    pub fn choose(&mut self, s: &SuccessionId) -> Moved {
        let Some(f) = self.held.get(s).map(|s| s.actor) else { return Moved::default() };
        if let Some(u) = self.units.get(&f) {
            let of = |l: &Vec<Ix>| l.iter().copied().filter_map(|x| u.form.by(x)).collect::<Vec<_>>();
            for r in u.form.rivals(0..u.form.sets.len()).map(of).filter(|l| l.contains(s)).flatten().collect::<Vec<_>>() {
                self.trust.remove(&r);
            }
        }
        self.trust.insert(*s);
        self.said.insert(*s);
        self.renew([f].into(), None)
    }

    /// The rivals made by those behind whom this node is, each with the inner authors of the last of its lines (none: not known).
    pub fn inner_authors(&self) -> Vec<(SuccessionId, Vec<(Role, InnerAuthor)>)> {
        let mut out = vec![];
        for f in self.units.values().filter(|u| u.form.sets.len() > 2).map(|u| &u.form) {
            let rivals: Vec<&Vec<Ix>> = f.rivals(0..f.sets.len()).filter(|l| l.len() > 1).collect();
            if rivals.is_empty() {
                continue;
            }
            let made = |y: Ix| -> Option<(Role, InnerAuthor)> {
                let s = f.sets.get(y)?;
                Some((if s.lower { Role::Write } else { Role::Admin }, self.held.get(&s.by?)?.inner_author.clone()?))
            };
            // (keys given twice are whoever's of those that gave them)
            let mut by: BTreeMap<Option<Keys>, Option<BTreeSet<(Role, InnerAuthor)>>> = BTreeMap::new();
            for (y, s) in f.sets.iter().enumerate() {
                let all = by.entry(s.keys).or_insert_with(|| Some(BTreeSet::new()));
                match (made(y), all.as_mut()) {
                    (Some(m), Some(all)) => _ = all.insert(m),
                    _ => *all = None,
                }
            }
            let last = |x: Ix| -> Option<Vec<(Role, InnerAuthor)>> {
                let ends: BTreeSet<Option<Keys>> = f.ends(x).into_iter().map(|e| f.keys(e)).collect();
                let all = ends.iter().map(|k| by.get(k)?.as_ref()).collect::<Option<Vec<_>>>()?;
                Some(all.into_iter().flatten().cloned().collect::<BTreeSet<_>>().into_iter().collect())
            };
            for l in rivals {
                // (one whose inner authors it cannot tell: it is not behind the actor)
                let all: Option<Vec<_>> = l.iter().map(|&x| Some((f.by(x)?, last(x)?))).collect();
                out.extend(all.into_iter().flatten());
            }
        }
        out
    }

    pub fn out(&self) -> &Set<SuccessionId> {
        &self.out
    }

    pub fn set_out(&mut self, out: Set<SuccessionId>) -> Moved {
        let of = [&self.out, &out].into_iter().flatten().filter_map(|s| self.held.get(s)).map(|s| s.actor).collect();
        self.out = out;
        self.renew(of, None)
    }
}
