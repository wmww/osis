//! Actors and their keys (spec/actors.md): the sets that successions gave, which of them a node goes by, and what a
//! commit's keys take to be its actor's (`Auth`): nothing, or words.
//!
//! Invariant: successions are judged by their keys alone, so what an actor's sets are is a function of its record and the
//! successions held. Which of rivals a node goes by reads its trust and whom it sees to be out (`Unit::go_by`).

use osis_base::flat::{Map, Set};
use osis_base::{ActorKeyId, CommitId, LevelKeys, Role, Tid, Ts};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The keys of one set by name: of each level the key a commit at it is signed with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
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
    fn all(&self) -> impl Iterator<Item = ActorKeyId> {
        self.admin.into_iter().chain([self.write, self.read])
    }
    /// The highest level `k` is of here.
    fn level(&self, k: &ActorKeyId) -> Option<Role> {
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

/// A held succession.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Succession {
    pub id: CommitId,
    pub actor: Tid,
    pub ts: Ts,
    /// The wall ms this node received it at.
    pub received: u64,
    pub signed: Vec<ActorKeyId>,
    pub gives: Gives,
    /// Of a whole one, the lower successions it takes in (spec/actors.md §2).
    pub names: Vec<CommitId>,
    /// Who made it, where this node is behind the actor and opened that (spec/actors.md §6).
    pub inner_author: Option<InnerAuthor>,
}

/// Who wrote a commit, a step in: `actor` through which its writer has its role on `thing`, the keys of it that signed, and
/// where this node is behind that one too, who wrote it there.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InnerAuthor {
    pub thing: Tid,
    pub actor: Tid,
    pub signed: Vec<ActorKeyId>,
    pub inner: Option<Box<InnerAuthor>>,
}

/// A set, by its place in `Unit::sets`: the first is 0, and each comes after those it comes of.
type Ix = usize;

#[derive(Clone, Debug)]
struct KeyedSet {
    /// None: a closing succession's.
    keys: Option<Keys>,
    lower: bool,
    /// The succession that gave it (none: the first), and the sets that one replaced.
    by: Option<CommitId>,
    of: Vec<Ix>,
    /// Of a lower set, the whole ones it came of; of a whole one, itself.
    family: BTreeSet<Ix>,
    /// The sets given by what replaces it: whole and lower successions. Of a lower set, the lower alone.
    whole: Vec<Ix>,
    low: Vec<Ix>,
    /// Of a whole set, the lower ones of its family.
    lows: Vec<Ix>,
    /// The lower successions that the one giving it names.
    names: BTreeSet<CommitId>,
    ts: Ts,
    received: u64,
}

/// An actor's sets, and which of them this node goes by.
#[derive(Clone, Debug, Default)]
struct Unit {
    sets: Vec<KeyedSet>,
    /// The sets with a key.
    with: BTreeMap<ActorKeyId, Vec<Ix>>,
    /// Those this node came to, each by a succession it goes by.
    on: BTreeSet<Ix>,
    /// Those come to with no choice before them.
    trunk: BTreeSet<Ix>,
}

/// How a commit's keys answer whose it is (spec/actors.md §4.2), by when it came and the words for it: the first test is
/// what is asked. The same for every commit signed alike.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Auth(Arc<Vec<Test>>);

/// Each of several asks for one of its terms; none: it fails.
type Test = Option<Vec<Vec<Term>>>;

/// Holds for what came by `until`, with a word against `word`, or where the later test `next` does; and for what came by `late`,
/// before succession `by`, unless its date takes that (spec/actors.md §4.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Term {
    until: u64,
    late: u64,
    by: Option<CommitId>,
    word: Option<CommitId>,
    next: Option<usize>,
}

impl Auth {
    pub fn yes() -> Auth {
        Auth(Arc::new(vec![Some(vec![])]))
    }
    /// The successions a word against which may be asked for, of what came at `received`.
    pub fn asks(&self, received: u64) -> BTreeSet<CommitId> {
        self.0.iter().flatten().flatten().flatten().filter(|t| t.until < received).filter_map(|t| t.word).collect()
    }
    /// The successions whose date takes what came at `received`, where they may: it came after that, and before them.
    pub fn dated(&self, received: u64) -> BTreeSet<CommitId> {
        self.0.iter().flatten().flatten().flatten().filter(|t| t.until < received && received <= t.late).filter_map(|t| t.by).collect()
    }
    /// Whether it holds for what came at `received`, `word` saying whether one against a succession stands, whatever a
    /// succession's date may take being taken.
    pub fn holds(&self, received: u64, word: impl FnMut(&CommitId) -> bool) -> bool {
        self.holds_by(received, word, |_| true)
    }
    /// `holds`, `takes` saying whether the date of a succession takes what came after it.
    pub fn holds_by(&self, received: u64, mut word: impl FnMut(&CommitId) -> bool, mut takes: impl FnMut(&CommitId) -> bool) -> bool {
        // (a test names only later ones)
        let mut out = vec![false; self.0.len()];
        for (n, t) in self.0.iter().enumerate().rev() {
            let next = |t: &Term| t.next.and_then(|n| out.get(n).copied()).unwrap_or(false);
            let mut late = |t: &Term| received <= t.late && t.by.is_some_and(|s| !takes(&s));
            let ok = t.as_ref().is_some_and(|t| t.iter().all(|g| g.iter().any(|t| received <= t.until || next(t)) || g.iter().any(&mut late) || g.iter().any(|t| t.word.is_some_and(|s| word(&s)))));
            if let Some(x) = out.get_mut(n) {
                *x = ok;
            }
        }
        out.first().copied().unwrap_or(false)
    }
    /// The successions against which a word is missing, of what came at `received`, where it does not hold.
    pub fn lacks(&self, received: u64, mut word: impl FnMut(&CommitId) -> bool, mut takes: impl FnMut(&CommitId) -> bool) -> BTreeSet<CommitId> {
        let mut out = BTreeSet::new();
        let (mut seen, mut todo) = (BTreeSet::new(), vec![0]);
        while let Some(n) = todo.pop() {
            let Some(Some(t)) = self.0.get(n).filter(|_| seen.insert(n)) else { continue };
            let mut had = |t: &Term| received <= t.until || received <= t.late && t.by.is_some_and(|s| !takes(&s));
            for g in t {
                if g.iter().any(&mut had) {
                    continue;
                }
                out.extend(g.iter().filter_map(|t| t.word).filter(|s| !word(s)));
                todo.extend(g.iter().filter_map(|t| t.next));
            }
        }
        out
    }
    /// The last ms at which what came then needs no word (0: never).
    pub fn until(&self) -> u64 {
        let mut out = vec![0; self.0.len()];
        for (n, t) in self.0.iter().enumerate().rev() {
            let one = |t: &Term| t.until.max(t.next.and_then(|n| out.get(n).copied()).unwrap_or(0));
            let v = t.as_ref().map_or(0, |t| t.iter().map(|g| g.iter().map(one).max().unwrap_or(0)).min().unwrap_or(u64::MAX));
            if let Some(x) = out.get_mut(n) {
                *x = v;
            }
        }
        out.first().copied().unwrap_or(0)
    }
}

/// How rivals are read: those this node goes by; every one, each asked for; or every one, any of them enough.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rivals {
    Own,
    All,
    Any,
}

/// Rivals of one actor (spec/actors.md §3.4): the successions, and the one this node goes by where it goes by one alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyFork {
    pub actor: Tid,
    pub rivals: BTreeSet<CommitId>,
    pub by: BTreeSet<CommitId>,
}

/// The actors whose key units are held.
#[derive(Clone, Debug, Default)]
pub struct Actors {
    first: Map<Tid, Keys>,
    held: Map<CommitId, Arc<Succession>>,
    of: osis_base::flat::SetMap<Tid, CommitId>,
    units: Map<Tid, Arc<Unit>>,
    /// The successions trusted (spec/actors.md §3.3), held or not.
    trust: Set<CommitId>,
    /// Those left out as the last of each of their lines was made by one who is out.
    out: Set<CommitId>,
}

fn get(sets: &[KeyedSet], x: Ix) -> Option<&KeyedSet> {
    sets.get(x)
}

impl Unit {
    /// The sets of `first` and `held`, in rounds: a succession counts once all it is signed with is known. So what comes of
    /// what is a function of what is held.
    fn new(first: Keys, held: &[Arc<Succession>]) -> Unit {
        let none = |keys, lower, by, ts, received| KeyedSet { keys, lower, by, of: vec![], family: BTreeSet::new(), whole: vec![], low: vec![], lows: vec![], names: BTreeSet::new(), ts, received };
        let mut u = Unit::default();
        let mut root = none(Some(first), false, None, Ts::ZERO, 0);
        root.family.insert(0);
        u.sets.push(root);
        for k in first.all() {
            u.with.entry(k).or_insert_with(|| vec![0]);
        }
        let mut left: Vec<&Arc<Succession>> = held.iter().collect();
        loop {
            let mut came: Vec<(&Arc<Succession>, Vec<Ix>)> = vec![];
            left.retain(|s| match u.replaced(s) {
                Some(of) => {
                    came.push((s, of));
                    false
                }
                None => true,
            });
            if came.is_empty() {
                break;
            }
            for (s, of) in came {
                // one that gives a key had on the way to it counts for nothing
                let (mut above, mut todo) = (BTreeSet::new(), of.clone());
                while let Some(x) = todo.pop() {
                    if above.insert(x) {
                        todo.extend(get(&u.sets, x).into_iter().flat_map(|k| k.of.iter().copied()));
                    }
                }
                let had = |k: ActorKeyId| above.iter().filter_map(|&x| get(&u.sets, x)?.keys).any(|b| b.level(&k).is_some());
                let keys = if let Gives::Keys(k) = s.gives { Some(k) } else { None };
                if of.is_empty() || keys.is_some_and(|k| k.all().any(had)) {
                    continue;
                }
                let lower = keys.is_some_and(|k| k.admin.is_none());
                let ix = u.sets.len();
                let of = u.last_of(of);
                let mut set = none(keys, lower, Some(s.id), s.ts, s.received);
                set.names = s.names.iter().copied().filter(|_| !lower).collect();
                set.family = if lower { u.last_of(of.iter().filter_map(|&x| get(&u.sets, x)).flat_map(|x| x.family.iter().copied()).collect()).into_iter().collect() } else { [ix].into() };
                for f in set.family.iter().filter(|_| lower) {
                    if let Some(f) = u.sets.get_mut(*f) {
                        f.lows.push(ix);
                    }
                }
                set.of.clone_from(&of);
                for x in of {
                    if let Some(x) = u.sets.get_mut(x) {
                        if lower { x.low.push(ix) } else { x.whole.push(ix) };
                    }
                }
                u.sets.push(set);
                for k in keys.iter().flat_map(|k| k.all()).collect::<BTreeSet<_>>() {
                    u.with.entry(k).or_default().push(ix);
                }
            }
        }
        u.by_key(held);
        u
    }

    /// A key given twice stands in several sets: what it signs replaces each, but one that came of what it gives.
    fn by_key(&mut self, held: &[Arc<Succession>]) {
        if !self.with.values().any(|v| v.len() > 1) {
            return;
        }
        for y in 1..self.sets.len() {
            let Some((by, lower)) = get(&self.sets, y).and_then(|s| Some((s.by?, s.lower))) else { continue };
            let Some(s) = held.iter().find(|s| s.id == by) else { continue };
            for x in self.replaced(s).unwrap_or_default() {
                // (nor one that another it replaces came of)
                if self.above_of(y).contains(&x) || self.above_of(x).contains(&y) {
                    continue;
                }
                if let Some(s) = self.sets.get_mut(y) {
                    s.of.push(x);
                }
                if let Some(x) = self.sets.get_mut(x) {
                    if lower { x.low.push(y) } else { x.whole.push(y) };
                }
            }
        }
    }

    /// All that `x` came of.
    fn above_of(&self, x: Ix) -> BTreeSet<Ix> {
        let (mut above, mut todo) = (BTreeSet::new(), self.before(x));
        while let Some(x) = todo.pop() {
            if above.insert(x) {
                todo.extend(self.before(x));
            }
        }
        above
    }

    /// The sets `s` replaces, none where one of its keys is of no known set of the level asked; not known yet: `None`.
    fn replaced(&self, s: &Succession) -> Option<Vec<Ix>> {
        let lower = matches!(s.gives, Gives::Keys(k) if k.admin.is_none());
        let mut out = BTreeSet::new();
        for k in &s.signed {
            let on = self.with.get(k)?;
            let of: Vec<Ix> = on.iter().copied().filter(|&x| get(&self.sets, x).and_then(|x| x.keys).is_some_and(|b| if lower { b.write == *k } else { b.admin == Some(*k) })).collect();
            if of.is_empty() {
                return Some(vec![]);
            }
            out.extend(of);
        }
        Some(out.into_iter().collect())
    }

    /// The sets that the succession giving `x` took: a whole one the lower ones with those it replaces.
    fn before(&self, x: Ix) -> Vec<Ix> {
        let Some(s) = get(&self.sets, x) else { return vec![] };
        let lows = s.of.iter().filter(|_| !s.lower).filter_map(|&f| get(&self.sets, f)).flat_map(|f| f.lows.iter().copied());
        s.of.iter().copied().chain(lows).collect()
    }

    /// Those of `of` that no other of them comes of.
    fn last_of(&self, of: Vec<Ix>) -> Vec<Ix> {
        if of.len() < 2 {
            return of;
        }
        // (a lower set that came of rivals is over once each of these is replaced, by one: on the line of another it stands)
        let strict = |x: Ix| {
            let (mut out, mut todo) = (BTreeSet::new(), vec![x]);
            while let Some(s) = todo.pop().and_then(|x| get(&self.sets, x)) {
                todo.extend(s.of.iter().filter(|&&x| out.insert(x)));
            }
            out
        };
        let mut above: BTreeSet<Ix> = BTreeSet::new();
        for &y in &of {
            let mine = strict(y);
            for w in mine.iter().copied().chain([y]).filter(|&w| get(&self.sets, w).is_some_and(|w| !w.lower)) {
                let of = strict(w);
                let lows = of.iter().filter_map(|&f| get(&self.sets, f)).flat_map(|f| f.lows.iter().copied());
                above.extend(lows.filter(|&x| get(&self.sets, x).is_some_and(|x| x.family.is_subset(&of))));
            }
            above.extend(mine);
        }
        of.into_iter().filter(|x| !above.contains(x)).collect()
    }

    /// The whole successions' sets that replace `x`, by itself or with the whole one it came of.
    fn whole(&self, x: Ix) -> impl Iterator<Item = Ix> + '_ {
        get(&self.sets, x).into_iter().flat_map(|s| &s.family).filter_map(|&f| get(&self.sets, f)).flat_map(|f| f.whole.iter().copied())
    }

    /// Whether a commit of set `x` is asked against the lower succession that gave `y`: not where each whole set that `x` came of
    /// is replaced, of those `goes` holds, and no succession doing so names it. So one dated back once its writer is out hides
    /// nothing from who goes by a whole one since.
    fn asked(&self, x: Ix, y: Ix, goes: &dyn Fn(&Ix) -> bool) -> bool {
        let of: Vec<&KeyedSet> = get(&self.sets, x).into_iter().flat_map(|s| &s.family).filter(|f| goes(f)).filter_map(|&f| get(&self.sets, f)).collect();
        let by = |f: &KeyedSet| f.whole.iter().copied().filter(|w| goes(w)).collect::<Vec<Ix>>();
        let named = |w: Ix| get(&self.sets, w).zip(self.by(y)).is_some_and(|(w, y)| w.names.contains(&y));
        of.iter().any(|f| by(f).is_empty()) || of.iter().flat_map(|f| by(f)).any(named)
    }

    /// The last sets of each line that starts with `x`: those nothing of its kind, or above, replaces.
    fn ends(&self, x: Ix) -> BTreeSet<Ix> {
        let (mut out, mut seen, mut todo) = (BTreeSet::new(), BTreeSet::new(), vec![x]);
        while let Some(x) = todo.pop() {
            let Some(s) = get(&self.sets, x).filter(|_| seen.insert(x)) else { continue };
            let next: Vec<Ix> = self.whole(x).chain(s.low.iter().copied().filter(|_| s.lower)).collect();
            if next.is_empty() {
                out.insert(x);
            }
            todo.extend(next);
        }
        out
    }

    /// Goes by what `trust` holds of rivals, else by all, those of `out` last.
    fn go_by(&mut self, trust: &Set<CommitId>, out: &Set<CommitId>) {
        let by = |x: &Ix| get(&self.sets, *x).and_then(|s| s.by);
        let pick = |of: &[Ix]| -> Vec<Ix> {
            let some = |of: &[Ix], f: &dyn Fn(&CommitId) -> bool| {
                let l: Vec<Ix> = of.iter().copied().filter(|x| by(x).is_some_and(|s| f(&s))).collect();
                if l.is_empty() { of.to_vec() } else { l }
            };
            some(&some(of, &|s| !out.contains(s)), &|s| trust.contains(s))
        };
        let (mut on, mut todo) = (BTreeSet::new(), vec![0]);
        while let Some(x) = todo.pop() {
            if on.insert(x) {
                todo.extend(get(&self.sets, x).into_iter().flat_map(|s| pick(&s.whole).into_iter().chain(pick(&s.low))));
            }
        }
        self.on = on;
        self.trunk = self.trunk_of();
    }

    fn trunk_of(&self) -> BTreeSet<Ix> {
        let mut out = BTreeSet::new();
        let one = |l: &[Ix]| {
            let mut l = l.iter().copied().filter(|x| self.on.contains(x));
            l.next().filter(|_| l.next().is_none())
        };
        let mut whole = Some(0);
        while let Some(x) = whole {
            let mut low = Some(x);
            while let Some(y) = low {
                out.insert(y);
                // (what is not asked against leads nowhere)
                low = get(&self.sets, y).and_then(|s| one(&s.low)).filter(|&z| self.asked(y, z, &|x| self.on.contains(x)));
            }
            whole = get(&self.sets, x).and_then(|s| one(&s.whole));
        }
        out
    }

    /// The highest level at which one of `keys` is of set `x`.
    fn level(&self, x: Ix, keys: &[ActorKeyId]) -> Option<Role> {
        let k = get(&self.sets, x)?.keys?;
        keys.iter().filter_map(|a| k.level(a)).max()
    }

    /// Whose a commit signed with `keys` is at level `l` (spec/actors.md §4.2).
    fn auth(&self, keys: &[ActorKeyId], l: Role, rivals: Rivals) -> Auth {
        // the sets it is signed with a key of, for level l
        let mine: BTreeSet<Ix> = keys.iter().filter_map(|k| self.with.get(k)).flatten().copied().filter(|&x| self.level(x, keys) >= Some(l)).collect();
        let Some(&one) = mine.first() else { return Auth::default() };
        // all before a set of the trunk lead to it alone
        let start = if rivals == Rivals::Own && mine.len() == 1 && self.trunk.contains(&one) { one } else { 0 };
        // the sets it is signed with a key of, or of what came of them
        let mut under: BTreeSet<Ix> = BTreeSet::from([start]);
        let mut todo: Vec<Ix> = if start == 0 { mine.iter().copied().collect() } else { vec![] };
        let mut seen = BTreeSet::new();
        while let Some(x) = todo.pop() {
            if seen.insert(x) {
                under.insert(x);
                // (an admin key comes of whole sets alone: a lower one that rivals gave together leads from none to another)
                if l == Role::Admin { todo.extend(get(&self.sets, x).into_iter().flat_map(|s| s.of.iter().copied())) } else { todo.extend(self.before(x)) };
            }
        }
        let next = |x: Ix| -> Vec<Ix> {
            // an admin key stays where a lower succession came
            let low = get(&self.sets, x).into_iter().flat_map(|s| s.low.iter().copied()).filter(|_| l < Role::Admin && self.level(x, keys) != Some(Role::Admin));
            let low = low.filter(|&y| self.asked(x, y, &|z| rivals != Rivals::Own || self.on.contains(z)));
            let out: BTreeSet<Ix> = self.whole(x).chain(low).filter(|y| rivals != Rivals::Own || self.on.contains(y)).collect();
            out.into_iter().collect()
        };
        // each set before those that replace it
        let (mut order, mut done, mut todo) = (vec![], BTreeSet::new(), vec![(start, false)]);
        while let Some((x, left)) = todo.pop() {
            if left {
                order.push(x);
            } else if done.insert(x) {
                todo.push((x, true));
                todo.extend(next(x).into_iter().filter(|y| under.contains(y) && !done.contains(y)).map(|y| (y, false)));
            }
        }
        order.reverse();
        let at: BTreeMap<Ix, usize> = order.iter().enumerate().map(|(n, x)| (*x, n)).collect();
        let test = |x: Ix| -> Test {
            let next = next(x);
            if next.is_empty() {
                return mine.contains(&x).then(Vec::new);
            }
            let of = get(&self.sets, x)?;
            let family = mine.iter().filter_map(|&m| get(&self.sets, m)).any(|m| m.lower && m.family.intersection(&of.family).next().is_some());
            let mut kinds: Vec<(bool, Vec<Term>)> = vec![];
            for y in next {
                let s = get(&self.sets, y)?;
                let before = if mine.contains(&x) || !s.lower && family { s.received.saturating_sub(1) } else { 0 };
                let until = s.ts.wall_ms().0.min(before);
                // (a word against what it came by says nothing)
                let t = Term { until, late: before, by: s.by, word: s.by.filter(|_| !under.contains(&y)), next: at.get(&y).copied() };
                match kinds.iter_mut().find(|g| rivals == Rivals::Any && g.0 == s.lower) {
                    Some(g) => g.1.push(t),
                    None => kinds.push((s.lower, vec![t])),
                }
            }
            Some(kinds.into_iter().map(|g| g.1).collect())
        };
        Auth(Arc::new(order.iter().map(|&x| test(x)).collect()))
    }
}

/// The rivals of one set, each with where its lines end.
type Ends = Vec<(Ix, BTreeSet<Ix>)>;

impl Unit {
    /// Per set this node came to that rivals replace, those that have not come together (spec/actors.md §3.4).
    fn rivals(&self) -> Vec<Ends> {
        let of = |l: &Vec<Ix>| -> Option<Ends> {
            let l: Ends = l.iter().map(|&x| (x, self.ends(x))).collect();
            // (they come together also where one gave the keys another ends with: spec/actors.md §8 Giving way)
            let keys = |x: &BTreeSet<Ix>| x.iter().map(|&x| get(&self.sets, x).and_then(|s| s.keys)).collect::<Vec<_>>();
            let same = |a: &BTreeSet<Ix>, b: &BTreeSet<Ix>| { let (a, b) = (keys(a), keys(b)); a.iter().all(|k| b.contains(k)) && b.iter().all(|k| a.contains(k)) };
            (l.len() > 1 && l.windows(2).any(|w| matches!(w, [a, b] if !same(&a.1, &b.1)))).then_some(l)
        };
        self.on.iter().filter_map(|&x| get(&self.sets, x)).flat_map(|s| [&s.whole, &s.low]).filter_map(of).collect()
    }

    fn by(&self, x: Ix) -> Option<CommitId> {
        get(&self.sets, x)?.by
    }

    /// The sets current at level `l`: of those this node goes by, or of every line (`all`).
    fn current(&self, l: Role, all: bool) -> Vec<Keys> {
        let goes = |x: &Ix| all || self.on.contains(x);
        let on = (0..self.sets.len()).filter(goes);
        // (a lower set that came of rivals goes with one of them on that one's line alone)
        let left = |f: &Ix| get(&self.sets, *f).is_some_and(|f| !f.whole.iter().any(goes));
        on.filter(|&x| if all { get(&self.sets, x).is_some_and(|s| s.family.iter().any(left)) } else { !self.whole(x).any(|y| goes(&y)) }).filter_map(|x| get(&self.sets, x)).filter(|s| if l == Role::Admin { !s.lower } else { !s.low.iter().any(goes) }).filter_map(|s| s.keys).collect()
    }
}

/// What an update of successions moved: per actor and key, after which ms commits signed with it alone came that may read
/// otherwise.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Moved {
    pub actors: BTreeSet<Tid>,
    pub keys: BTreeMap<(Tid, ActorKeyId), u64>,
}

impl Actors {
    pub fn is_actor(&self, f: &Tid) -> bool {
        self.first.contains_key(f)
    }
    pub fn holds(&self, s: &CommitId) -> bool {
        self.held.contains_key(s)
    }
    pub fn succession(&self, s: &CommitId) -> Option<&Succession> {
        self.held.get(s).map(|s| &**s)
    }
    pub fn trust(&self) -> impl Iterator<Item = CommitId> + '_ {
        self.trust.iter().copied()
    }

    /// Takes in records of actors that came (with their first keys) or went, and successions that came or went.
    pub fn sync(&mut self, first: &[(Tid, Option<Keys>)], gone: &[CommitId], came: &[Succession]) -> Moved {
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
        for s in came {
            of.insert(s.actor);
            self.of.insert(s.actor, s.id);
            self.held.insert(s.id, Arc::new(s.clone()));
        }
        self.renew(of, true)
    }

    /// Works out the units of `of` again; `sets`: with what sets they have.
    fn renew(&mut self, of: BTreeSet<Tid>, sets: bool) -> Moved {
        let mut out = Moved::default();
        for f in of {
            let was = self.units.get(&f).cloned();
            let held = || self.of.of(&f).iter().filter_map(|c| self.held.get(c)).cloned().collect::<Vec<_>>();
            let now = match (self.first.get(&f), &was) {
                (Some(k), None) => Some(Unit::new(*k, &held())),
                (Some(k), Some(_)) if sets => Some(Unit::new(*k, &held())),
                (Some(_), Some(u)) => Some((**u).clone()),
                (None, _) => None,
            }
            .map(|mut u| {
                u.go_by(&self.trust, &self.out);
                Arc::new(u)
            });
            if !sets && was.as_ref().map(|u| &u.on) == now.as_ref().map(|u| &u.on) {
                continue;
            }
            out.actors.insert(f);
            let keys: BTreeSet<ActorKeyId> = [&was, &now].into_iter().flatten().flat_map(|u| u.with.keys().copied()).collect();
            for k in keys {
                // (one signed with several may read otherwise though none of them does alone)
                out.keys.entry((f, k)).or_insert(u64::MAX - 1);
                for l in [Role::Read, Role::Write, Role::Admin] {
                    let until = |u: &Option<Arc<Unit>>| u.as_ref().map(|u| u.auth(&[k], l, Rivals::Own)).unwrap_or_default();
                    let (a, b) = (until(&was), until(&now));
                    if a != b {
                        // (one asked for other words may read otherwise wherever it needs one)
                        let from = a.until().min(b.until());
                        let at = out.keys.entry((f, k)).or_insert(from);
                        *at = (*at).min(from);
                    }
                }
            }
            match now {
                Some(u) => self.units.insert(f, u),
                None => self.units.remove(&f),
            };
        }
        out
    }

    /// Whose a commit of `f` signed with `keys` is at level `l`. An actor not held has no key known.
    pub fn auth(&self, f: &Tid, keys: &[ActorKeyId], l: Role, rivals: Rivals) -> Auth {
        self.units.get(f).map(|u| u.auth(keys, l, rivals)).unwrap_or_default()
    }

    /// The highest level one of `keys` was ever of for `f`, on whatever line.
    pub fn level(&self, f: &Tid, keys: &[ActorKeyId]) -> Option<Role> {
        let u = self.units.get(f)?;
        keys.iter().filter_map(|k| u.with.get(k)).flatten().filter_map(|&x| u.level(x, keys)).max()
    }

    /// The sets of `f` current at level `l`: here, or on every line (`all`), what a node signs with and replaces.
    pub fn current(&self, f: &Tid, l: Role, all: bool) -> Vec<Keys> {
        self.units.get(f).map(|u| u.current(l, all)).unwrap_or_default()
    }

    /// The lower successions that a whole one of `f` signed with `keys` is to name (spec/actors.md §2): those this node goes by, of
    /// the sets that replaces, whoever made them.
    pub fn takes_in(&self, f: &Tid, keys: &[ActorKeyId]) -> BTreeSet<CommitId> {
        let Some(u) = self.units.get(f) else { return BTreeSet::new() };
        let of: BTreeSet<Ix> = keys.iter().filter_map(|k| u.with.get(k)).flatten().copied().filter(|&x| u.level(x, keys) == Some(Role::Admin)).collect();
        let lows = of.iter().filter_map(|&x| get(&u.sets, x)).flat_map(|s| s.lows.iter().copied());
        lows.filter(|y| u.on.contains(y)).filter_map(|y| u.by(y)).collect()
    }

    /// Per key of `f`, the ms after which and by which came what it signed that a succession may take by its date.
    pub fn late(&self, f: &Tid) -> Vec<(ActorKeyId, u64, u64)> {
        let Some(u) = self.units.get(f).filter(|u| u.sets.len() > 1) else { return vec![] };
        let of = |k: &ActorKeyId| {
            let terms = [Role::Read, Role::Write, Role::Admin].into_iter().flat_map(|l| u.auth(&[*k], l, Rivals::All).0.iter().flatten().flatten().flatten().copied().collect::<Vec<_>>());
            terms.filter(|t| t.until < t.late).map(|t| (*k, t.until, t.late)).reduce(|a, b| (a.0, a.1.min(b.1), a.2.max(b.2)))
        };
        u.with.keys().filter_map(of).collect()
    }

    /// The successions of `f` this node goes by.
    pub fn goes_by(&self, f: &Tid) -> BTreeSet<CommitId> {
        self.units.get(f).into_iter().flat_map(|u| u.on.iter().filter_map(|&x| u.by(x))).collect()
    }

    /// Whether `f`'s succession `s` is on a line of its own still: this node does not go by it, and what that line ends with is
    /// not what it goes by.
    pub fn apart(&self, f: &Tid, s: &CommitId) -> bool {
        let Some(u) = self.units.get(f) else { return false };
        let Some(x) = (0..u.sets.len()).find(|&x| u.by(x) == Some(*s)) else { return false };
        let keys = |x: &Ix| get(&u.sets, *x).and_then(|s| s.keys);
        let mine: Vec<Option<Keys>> = u.on.iter().filter(|x| u.ends(**x) == BTreeSet::from([**x])).map(keys).collect();
        !u.on.contains(&x) && !u.ends(x).iter().any(|e| mine.contains(&keys(e)))
    }

    /// The successions of `f` that a commit signed with `keys`, received at `received`, does not pass by itself, on whatever
    /// line: each that a word is to be written against (spec/actors.md §5.4), and whether it came in time against that one.
    pub fn against(&self, f: &Tid, keys: &[ActorKeyId], l: Role, received: u64) -> BTreeMap<CommitId, bool> {
        let auth = self.auth(f, keys, l, Rivals::All);
        let in_time = |s: &CommitId| self.held.get(s).is_some_and(|s| received <= s.ts.wall_ms().0 && received < s.received);
        // (what came in time here reads as not asked, but another node is to hear of it)
        auth.0.iter().flatten().flatten().flatten().filter_map(|t| t.word).map(|s| (s, in_time(&s))).collect()
    }

    /// The forks of keys held (spec/actors.md §3.4).
    pub fn forks(&self) -> Vec<KeyFork> {
        let of = |(f, u): (&Tid, &Arc<Unit>)| {
            let one = |r: Ends| {
                let ids = |g: &dyn Fn(&Ix) -> bool| r.iter().map(|x| x.0).filter(|x| g(x)).filter_map(|x| u.by(x)).collect();
                KeyFork { actor: *f, rivals: ids(&|_| true), by: ids(&|x| u.on.contains(x)) }
            };
            u.rivals().into_iter().map(one).collect::<Vec<_>>()
        };
        self.units.iter().filter(|(_, u)| u.sets.len() > 2).flat_map(of).collect()
    }

    /// The end of a batch: the successions gone by are the trusted ones, and no others.
    pub fn trust_path(&mut self) {
        let on = self.units.iter().filter(|(_, u)| u.sets.len() > 1).flat_map(|(_, u)| u.on.iter().filter_map(|&x| u.by(x)).collect::<Vec<_>>());
        let on: Set<CommitId> = on.collect();
        if on != self.trust {
            self.trust = on;
        }
    }

    /// Those trusted that have rivals: what a node keeps across restarts, as it goes by all others whatever it trusts.
    pub fn answers(&self) -> BTreeSet<CommitId> {
        let of = |u: &Arc<Unit>| {
            let kinds = u.sets.iter().flat_map(|s| [&s.whole, &s.low]).filter(|l| l.len() > 1);
            kinds.flatten().filter_map(|&x| u.by(x)).filter(|s| self.trust.contains(s)).collect::<Vec<_>>()
        };
        self.units.values().filter(|u| u.sets.len() > 2).flat_map(of).collect()
    }

    pub fn set_trust(&mut self, trust: BTreeSet<CommitId>) -> Moved {
        self.trust = trust.into_iter().collect();
        self.renew(self.units.keys().copied().collect(), false)
    }

    /// Goes by `s` in place of its rivals.
    pub fn choose(&mut self, s: &CommitId) -> Moved {
        let Some(f) = self.held.get(s).map(|s| s.actor) else { return Moved::default() };
        if let Some(u) = self.units.get(&f) {
            let kinds = u.sets.iter().flat_map(|x| [&x.whole, &x.low]);
            for r in kinds.filter(|l| l.iter().any(|&x| u.by(x) == Some(*s))).flatten().filter_map(|&x| u.by(x)) {
                self.trust.remove(&r);
            }
        }
        self.trust.insert(*s);
        self.renew([f].into(), false)
    }

    /// The rivals made by those behind whom this node is, each with the inner authors of the last of its lines (none: not known).
    pub fn inner_authors(&self) -> Vec<(CommitId, Vec<(Role, InnerAuthor)>)> {
        let mut out = vec![];
        for u in self.units.values().filter(|u| u.sets.len() > 2) {
            for l in u.sets.iter().flat_map(|s| [&s.whole, &s.low]).filter(|l| l.len() > 1) {
                let last = |x: Ix| -> Option<Vec<(Role, InnerAuthor)>> {
                    // (keys given twice are whoever's of those that gave them)
                    let same = |e: Ix| (0..u.sets.len()).filter(move |&y| get(&u.sets, y).and_then(|s| s.keys) == get(&u.sets, e).and_then(|s| s.keys));
                    let all: BTreeSet<Ix> = u.ends(x).into_iter().flat_map(same).collect();
                    all.into_iter().map(|e| {
                        let s = get(&u.sets, e)?;
                        Some((if s.lower { Role::Write } else { Role::Admin }, self.held.get(&s.by?)?.inner_author.clone()?))
                    }).collect()
                };
                // (one whose inner authors it cannot tell: it is not behind the actor)
                let all: Option<Vec<_>> = l.iter().map(|&x| Some((u.by(x)?, last(x)?))).collect();
                out.extend(all.into_iter().flatten());
            }
        }
        out
    }

    pub fn out(&self) -> &Set<CommitId> {
        &self.out
    }

    pub fn set_out(&mut self, out: Set<CommitId>) -> Moved {
        let of = [&self.out, &out].into_iter().flatten().filter_map(|s| self.held.get(s)).map(|s| s.actor).collect();
        self.out = out;
        self.renew(of, false)
    }
}
