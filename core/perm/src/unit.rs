//! The sets of keys that an actor's successions gave, as a graph (spec/actors.md §2), and what a node that goes by some of
//! them reads there (`Way`).
//!
//! Invariant: a set is named by the succession that gave it, and names those it replaces. So whether one counts, and what it came
//! of, is a function of it and of what it names alone, the graph has no circle, and it is as big as what the successions weigh.

use crate::actors::{Gives, Keys, Rivals, Succession};
use crate::auth::{Asked, Auth, Gave, Test};
use crate::count::walked;
use osis_base::{ActorId, ActorKeyId, Role, SuccessionId, Ts};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// A set, by its place in `Form::sets`: the first is 0, and each stands after those it names.
pub(super) type Ix = usize;

#[derive(Clone, Debug)]
pub(super) struct KeyedSet {
    /// None: a closing succession's.
    pub keys: Option<Keys>,
    pub lower: bool,
    /// The succession that gave it; none: the first.
    pub by: Option<SuccessionId>,
    /// Those that one replaced.
    of: Vec<Ix>,
    /// The whole sets it came of, itself for a whole one: a list of `Form::families`.
    family: usize,
    /// The sets given by what replaces it: by whole successions, and lower ones.
    next: [Vec<Ix>; 2],
    /// The families it is in.
    within: Vec<usize>,
    /// The lower successions that the one giving it takes in.
    names: BTreeSet<SuccessionId>,
    ts: Ts,
    received: u64,
}

/// Whole sets, and the lower ones that came of them all.
#[derive(Clone, Debug, Default)]
struct Family {
    sets: Vec<Ix>,
    lows: Vec<Ix>,
    /// Of several, those and all whole sets they came of: what gave one of these took none of the lower ones, which came of it.
    past: Bits,
}

impl Family {
    /// The sets by which whole successions replace its lower ones.
    fn next<'a>(&'a self, f: &'a Form) -> impl Iterator<Item = Ix> + 'a {
        self.sets.iter().filter_map(|&m| f.sets.get(m)).flat_map(|m| &m.next[0]).copied().filter(|&w| !self.past.has(w))
    }
}

/// The sets with a key, and the highest level it is of in one.
#[derive(Clone, Debug)]
pub(super) struct With {
    pub sets: Vec<Ix>,
    pub level: Role,
}

/// All sets of an actor: a function of its record and the successions held.
#[derive(Debug, Default)]
pub(super) struct Form {
    pub sets: Vec<KeyedSet>,
    families: Vec<Family>,
    pub with: BTreeMap<ActorKeyId, With>,
    /// The sets by name; none: of a succession that counts for nothing.
    at: BTreeMap<SuccessionId, Option<Ix>>,
    /// One held names what is not.
    waits: bool,
    /// A lower set came of several whole ones: then a whole set may have come of others than it replaces and these did.
    mixed: bool,
    /// Per set, whether no whole succession replaces it, or a lower one it replaced.
    open: Vec<bool>,
    all: OnceLock<Way>,
}

/// Sets, by their places.
#[derive(Clone, Debug, Default)]
struct Bits(Vec<u64>);

impl Bits {
    fn has(&self, x: Ix) -> bool {
        self.0.get(x / 64).is_some_and(|w| w >> (x % 64) & 1 == 1)
    }
    fn add(&mut self, x: Ix) {
        if self.0.len() <= x / 64 {
            self.0.resize(x / 64 + 1, 0);
        }
        if let Some(w) = self.0.get_mut(x / 64) {
            *w |= 1 << (x % 64);
        }
    }
    fn iter(&self) -> impl Iterator<Item = Ix> + '_ {
        self.0.iter().enumerate().flat_map(|(i, w)| (0..64).filter(move |b| w >> b & 1 == 1).map(move |b| i * 64 + b))
    }
}

/// A walk up or down, which takes each family once.
#[derive(Default)]
struct Walk {
    seen: Bits,
    families: [Bits; 2],
}

impl Walk {
    fn first(&mut self, x: Ix) -> bool {
        walked(1);
        !self.seen.has(x) && { self.seen.add(x); true }
    }
    fn family<'a>(&mut self, f: &'a Form, down: bool, i: usize) -> Option<&'a Family> {
        let seen = self.families.get_mut(usize::from(down)).filter(|s| !s.has(i))?;
        seen.add(i);
        f.families.get(i)
    }
    /// Takes in `todo` and all these came of, the lower sets that whole successions took with them counted.
    fn up(&mut self, f: &Form, mut todo: Vec<Ix>) {
        while let Some(x) = todo.pop() {
            if self.first(x) {
                self.before(f, x, &mut todo);
            }
        }
    }
    /// The sets that the succession giving `x` took: a whole one the lower ones with those it replaces.
    fn before(&mut self, f: &Form, x: Ix, todo: &mut Vec<Ix>) {
        let Some(s) = f.sets.get(x) else { return };
        todo.extend(&s.of);
        for &l in s.of.iter().filter(|_| !s.lower).filter_map(|&x| f.sets.get(x)).flat_map(|x| &x.within) {
            if f.families.get(l).is_some_and(|l| !l.past.has(x)) {
                todo.extend(self.family(f, false, l).into_iter().flat_map(|l| &l.lows));
            }
        }
    }
    /// `up`, by whole successions alone.
    fn up_whole(&mut self, f: &Form, mut todo: Vec<Ix>) {
        while let Some(x) = todo.pop() {
            if self.first(x) {
                todo.extend(f.sets.get(x).into_iter().flat_map(|s| &s.of));
            }
        }
    }
    /// Takes in `todo` and all that came of these, so counted.
    fn down(&mut self, f: &Form, mut todo: Vec<Ix>) {
        while let Some(x) = todo.pop() {
            let Some(s) = f.sets.get(x).filter(|_| self.first(x)) else { continue };
            self.after(f, s, &mut todo);
            todo.extend(s.next.iter().flatten());
        }
    }
    /// The sets by which whole successions replace those that lower set `s` came of.
    fn after(&mut self, f: &Form, s: &KeyedSet, todo: &mut Vec<Ix>) {
        let of = Some(s).filter(|s| s.lower).and_then(|s| self.family(f, true, s.family));
        todo.extend(of.into_iter().flat_map(|l| l.next(f)));
    }
    /// The ends of the lines from `x`: those nothing of its kind, or above, replaces.
    fn ends(&mut self, f: &Form, x: Ix) -> Vec<Ix> {
        let (mut todo, mut out) = (vec![x], vec![]);
        while let Some(x) = todo.pop() {
            let Some(s) = f.sets.get(x).filter(|_| self.first(x)) else { continue };
            if f.is_end(x) {
                out.push(x);
            }
            if f.open.get(x) != Some(&true) {
                self.after(f, s, &mut todo);
            }
            todo.extend(s.next.get(usize::from(s.lower)).into_iter().flatten());
        }
        out
    }
}

/// How the lines from a set end.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum End {
    /// All with these keys.
    One(Option<Keys>),
    /// With several, as those of all sets that lead on as this one does, by its kind of succession.
    Next(usize, Ix),
    Many,
}

impl Form {
    /// The sets of `f`, `first` and those of `held`: a succession whose names are not all held waits, one that names what it may not
    /// replace gives none.
    pub fn new(f: &ActorId, first: Keys, held: Vec<Arc<Succession>>) -> Form {
        let mut out = Form::default();
        out.add(None, Some(first), vec![], BTreeSet::new());
        out.at.insert(SuccessionId::first(f), Some(0));
        out.with_all(held)
    }

    /// This one with the sets of `came` too, held beside those it has; none where one held waits.
    pub fn grown(&self, came: Vec<Arc<Succession>>) -> Option<Form> {
        let all = || Form { sets: self.sets.clone(), families: self.families.clone(), with: self.with.clone(), at: self.at.clone(), ..Form::default() };
        (!self.waits).then(|| all().with_all(came))
    }

    fn with_all(mut self, held: Vec<Arc<Succession>>) -> Form {
        // each after those it names
        let mut waits: HashMap<SuccessionId, Vec<usize>> = HashMap::new();
        let mut lacks: Vec<usize> = vec![];
        for (i, s) in held.iter().enumerate() {
            let names: BTreeSet<&SuccessionId> = s.names.iter().filter(|c| !self.at.contains_key(c)).collect();
            walked(1 + names.len() as u64);
            lacks.push(names.len());
            names.into_iter().for_each(|c| waits.entry(*c).or_default().push(i));
        }
        let mut ready: Vec<usize> = lacks.iter().enumerate().filter(|x| *x.1 == 0).map(|x| x.0).collect();
        while let Some(s) = ready.pop().and_then(|i| held.get(i)) {
            let x = self.take(s);
            self.at.insert(s.id, x);
            for w in waits.remove(&s.id).unwrap_or_default() {
                if let Some(n) = lacks.get_mut(w) {
                    *n -= 1;
                    if *n == 0 {
                        ready.push(w);
                    }
                }
            }
        }
        self.waits = !waits.is_empty();
        self.mixed = self.families.iter().any(|f| f.sets.len() > 1);
        self.open = self.open(|_| true, |x| self.sets.get(x).is_some_and(|s| s.next[0].is_empty()));
        self
    }

    /// Takes in `s`, whose names are held: the set it gives, where it counts (spec/actors.md §2).
    fn take(&mut self, s: &Succession) -> Option<Ix> {
        let keys = if let Gives::Keys(k) = s.gives { Some(k) } else { None };
        let lower = keys.is_some_and(|k| k.admin.is_none());
        let signed: BTreeSet<&ActorKeyId> = s.signed.iter().collect();
        let (mut of, mut names) = (BTreeSet::new(), BTreeSet::new());
        for c in &s.names {
            walked(1);
            let (x, set) = self.at(c).and_then(|x| Some((x, self.sets.get(x)?)))?;
            if set.lower && !lower {
                names.insert(*c);
                continue;
            }
            if !set.keys.and_then(|k| if lower { Some(k.write) } else { k.admin }).is_some_and(|k| signed.contains(&k)) {
                return None;
            }
            of.insert(x);
        }
        (!of.is_empty()).then(|| self.add(Some(s), keys, of.into_iter().collect(), names))
    }

    fn add(&mut self, s: Option<&Succession>, keys: Option<Keys>, of: Vec<Ix>, names: BTreeSet<SuccessionId>) -> Ix {
        let ix = self.sets.len();
        let lower = keys.is_some_and(|k| k.admin.is_none());
        // (one that came of one set alone came of what that did)
        let came: BTreeSet<usize> = of.iter().filter(|_| lower).filter_map(|&x| Some(self.sets.get(x)?.family)).collect();
        let one = came.first().copied().filter(|_| came.len() == 1);
        let family = one.unwrap_or(self.families.len());
        if one.is_none() {
            let sets = came.iter().filter_map(|&f| self.families.get(f)).flat_map(|f| f.sets.iter().copied()).chain((!lower).then_some(ix)).collect::<BTreeSet<_>>();
            walked(sets.len() as u64);
            let mut past = Walk::default();
            if sets.len() > 1 {
                past.up_whole(self, sets.iter().copied().collect());
            }
            self.families.push(Family { sets: sets.into_iter().collect(), lows: vec![], past: past.seen });
        }
        for &x in &of {
            if let Some(n) = self.sets.get_mut(x).and_then(|x| x.next.get_mut(usize::from(lower))) {
                n.push(ix);
            }
        }
        self.sets.push(KeyedSet { keys, lower, by: s.map(|s| s.id), of, family, next: [vec![], vec![]], within: vec![], names, ts: s.map_or(Ts::ZERO, |s| s.ts), received: s.map_or(0, |s| s.received) });
        if let Some(f) = self.families.get_mut(family) {
            f.lows.extend(lower.then_some(ix));
            for &x in f.sets.iter().filter(|_| one.is_none()) {
                if let Some(x) = self.sets.get_mut(x) {
                    x.within.push(family);
                }
            }
        }
        for (k, a) in keys.iter().flat_map(|k| k.all().collect::<BTreeSet<_>>().into_iter().map(move |a| (k, a))) {
            let level = k.level(&a).unwrap_or(Role::Read);
            let w = self.with.entry(a).or_insert(With { sets: vec![], level });
            w.sets.push(ix);
            w.level = w.level.max(level);
        }
        ix
    }

    pub fn by(&self, x: Ix) -> Option<SuccessionId> {
        self.sets.get(x)?.by
    }
    pub fn at(&self, s: &SuccessionId) -> Option<Ix> {
        self.at.get(s).copied().flatten()
    }
    pub fn keys(&self, x: Ix) -> Option<Keys> {
        self.sets.get(x)?.keys
    }
    fn family(&self, x: Ix) -> &[Ix] {
        self.sets.get(x).and_then(|x| self.families.get(x.family)).map_or(&[], |f| &f.sets)
    }
    /// Of a whole set, the lower ones that came of it.
    fn lows(&self, s: &KeyedSet) -> Vec<Ix> {
        s.within.iter().filter_map(|&f| self.families.get(f)).flat_map(|f| f.lows.iter().copied()).collect()
    }
    /// The highest level at which one of `keys` is of set `x`.
    pub fn level(&self, x: Ix, keys: &[ActorKeyId]) -> Option<Role> {
        let k = self.keys(x)?;
        keys.iter().filter_map(|a| k.level(a)).max()
    }
    pub fn ends(&self, x: Ix) -> Vec<Ix> {
        Walk::default().ends(self, x)
    }
    /// Per set, whether no whole succession replaced it, for one that has come to those `on`: `last` says it of a whole one, and a lower
    /// one stands so while one that it replaced does.
    fn open(&self, on: impl Fn(Ix) -> bool, last: impl Fn(Ix) -> bool) -> Vec<bool> {
        let mut out: Vec<bool> = vec![];
        for (x, s) in self.sets.iter().enumerate() {
            out.push(on(x) && if s.lower { s.of.iter().any(|&o| out.get(o) == Some(&true)) } else { last(x) });
        }
        out
    }
    /// Whether nothing of its kind, or above, replaces `x`.
    fn is_end(&self, x: Ix) -> bool {
        self.open.get(x) == Some(&true) && self.sets.get(x).is_some_and(|s| !s.lower || s.next[1].is_empty())
    }
    /// The successions that replace a set, of one kind, per set of `on`: the same ones once.
    pub fn rivals<'a>(&'a self, on: impl Iterator<Item = Ix> + 'a) -> impl Iterator<Item = &'a Vec<Ix>> + 'a {
        let mut seen = HashSet::new();
        on.filter_map(|x| self.sets.get(x)).flat_map(|s| &s.next).filter(move |l| !l.is_empty() && seen.insert(*l)).inspect(|l| walked(l.len() as u64))
    }
    /// How the lines from each set end.
    fn ended(&self) -> Vec<End> {
        let mut out = vec![End::Many; self.sets.len()];
        let join = |a: Option<End>, b: Option<End>| if a.is_none() || a == b { b } else if b.is_none() { a } else { Some(End::Many) };
        let all = |out: &[End], x: Ix, kind: usize, l: &[Ix]| match l.iter().map(|&y| out.get(y).copied()).fold(None, join) {
            Some(End::Many) => Some(End::Next(kind, x)),
            end => end,
        };
        // (each set stands before those of its kind that replace it, and lines of whole ones have no other)
        let mut whole: Vec<Option<End>> = vec![None; self.sets.len()];
        for lower in [false, true] {
            for (x, s) in self.sets.iter().enumerate().rev().filter(|s| s.1.lower == lower) {
                let end = if lower {
                    let of = match self.families.get(s.family).filter(|_| self.open.get(x) != Some(&true)) {
                        Some(f) if let [m] = f.sets[..] => whole.get(m).copied().flatten(),
                        Some(f) => f.next(self).map(|y| out.get(y).copied()).fold(None, join),
                        None => None,
                    };
                    join(of, all(&out, x, 1, &s.next[1]))
                } else {
                    all(&out, x, 0, &s.next[0])
                };
                if let Some(w) = whole.get_mut(x).filter(|_| !lower) {
                    *w = end;
                }
                if let Some(o) = out.get_mut(x) {
                    *o = end.unwrap_or(End::One(s.keys));
                }
            }
        }
        out
    }
    /// The rivals of the sets of `on` that have not come together (spec/actors.md §3.4), per set they replace.
    pub fn forks(&self, on: impl Iterator<Item = Ix>) -> Vec<Vec<Ix>> {
        let rivals: Vec<Vec<Ix>> = self.rivals(on).filter(|l| l.len() > 1).cloned().collect();
        if rivals.is_empty() {
            return rivals;
        }
        let ended = self.ended();
        let end = |x: Ix| ended.get(x).copied().unwrap_or(End::Many);
        // (they come together also where one gave the keys another ends with: spec/actors.md §8 Giving way)
        let keys = |x: Ix| self.ends(x).into_iter().map(|e| self.keys(e)).collect::<BTreeSet<_>>();
        let apart = |l: &Vec<Ix>| {
            let mut ends: Vec<(End, Ix)> = vec![];
            let mut seen = HashSet::new();
            ends.extend(l.iter().map(|&x| (end(x), x)).filter(|e| e.0 == End::Many || seen.insert(e.0)));
            if let [_] | [] = ends[..] {
                return false;
            }
            if ends.iter().any(|e| matches!(e.0, End::One(_))) {
                return true;
            }
            let first = ends.first().map(|e| keys(e.1));
            ends.iter().skip(1).any(|e| Some(keys(e.1)) != first)
        };
        rivals.into_iter().filter(apart).collect()
    }

    /// The keys whose commits may be taken by the date of a succession that replaces `x`, a whole or a lower one.
    fn dated_keys(&self, x: Ix, whole: bool) -> BTreeSet<ActorKeyId> {
        let mut sets = BTreeSet::from([x]);
        for l in self.sets.get(x).into_iter().filter(|_| whole).flat_map(|s| &s.within).filter_map(|&f| self.families.get(f)) {
            sets.extend(&l.lows);
            // (one signed with a lower set's key is in time for whatever replaces a whole one that came of too)
            sets.extend(l.sets.iter().filter(|_| l.sets.len() > 1).filter_map(|&m| self.sets.get(m)).flat_map(|m| self.lows(m)));
        }
        walked(sets.len() as u64);
        sets.into_iter().filter_map(|x| self.keys(x)).flat_map(|k| k.all().collect::<Vec<_>>()).collect()
    }
    /// The keys whose commits the succession that gave `x` may take by its date, with the ms after which and by which these came.
    pub fn takes(&self, x: Ix) -> Option<(BTreeSet<ActorKeyId>, u64, u64)> {
        let s = self.sets.get(x)?;
        let (_, until, late) = s.times().filter(|t| t.1 < t.2)?;
        Some((s.of.iter().flat_map(|&o| self.dated_keys(o, !s.lower)).collect(), until, late))
    }
    /// The same per key, of whatever succession.
    pub fn taken(&self) -> BTreeMap<ActorKeyId, (u64, u64)> {
        let mut out: BTreeMap<ActorKeyId, (u64, u64)> = BTreeMap::new();
        let join = |a: (u64, u64), b: (u64, u64)| (a.0.min(b.0), a.1.max(b.1));
        for (x, s) in self.sets.iter().enumerate() {
            for (l, whole) in s.next.iter().zip([true, false]) {
                let times = l.iter().filter_map(|&y| self.sets.get(y)?.times()).map(|t| (t.1, t.2)).filter(|t| t.0 < t.1);
                if let Some(t) = times.reduce(join) {
                    for k in self.dated_keys(x, whole) {
                        let at = out.entry(k).or_insert(t);
                        *at = join(*at, t);
                    }
                }
            }
        }
        out
    }
}

impl KeyedSet {
    /// Its succession, until when what came was in time for it, and by when it came before it.
    fn times(&self) -> Option<(SuccessionId, u64, u64)> {
        let late = self.received.saturating_sub(1);
        Some((self.by?, self.ts.wall_ms().0.min(late), late))
    }
}

/// Which sets a reader has come to, and the successions it asks about at each.
#[derive(Debug, Default)]
struct Way {
    on: Vec<bool>,
    /// Per set: those come to of the sets given by what replaces it, by whole successions and lower ones.
    next: Vec<[Next; 2]>,
    /// The whole sets come to with no choice before them, in order; per set, whether it is one of them or a lower one so come
    /// to, and which of them is the last it came of (the least, of several).
    line: Vec<Ix>,
    trunk: Vec<bool>,
    top: Vec<usize>,
    /// Per set, whether it came to it with no whole succession it goes by replacing it, or, of a lower one, one that it replaced.
    open: Vec<bool>,
    /// Per family of several, what replaces one of it; per set the lower ones asked about there, where that is not all.
    whole: Vec<OnceLock<Next>>,
    low: Vec<OnceLock<Next>>,
}

/// Sets, in order, and what is asked of a commit about the successions that gave them.
#[derive(Debug, Default)]
struct Next {
    sets: Vec<Ix>,
    gave: OnceLock<Arc<Gave>>,
    /// The lower successions that these take in.
    names: OnceLock<BTreeSet<SuccessionId>>,
}

static NONE: Next = Next { sets: vec![], gave: OnceLock::new(), names: OnceLock::new() };

impl Next {
    fn of(sets: impl IntoIterator<Item = Ix>) -> Next {
        Next { sets: sets.into_iter().collect(), ..Next::default() }
    }
    fn gave(&self, f: &Form) -> Arc<Gave> {
        let make = || {
            let all: Vec<_> = self.sets.iter().filter_map(|&y| f.sets.get(y)?.times()).collect();
            walked(all.len() as u64);
            Arc::new(Gave { first: all.iter().map(|t| t.1).min().unwrap_or(0), all })
        };
        self.gave.get_or_init(make).clone()
    }
    fn names(&self, f: &Form) -> &BTreeSet<SuccessionId> {
        self.names.get_or_init(|| self.sets.iter().filter_map(|&w| f.sets.get(w)).flat_map(|w| w.names.iter().copied()).collect())
    }
}

impl Way {
    fn new(f: &Form, on: Vec<bool>) -> Way {
        let is = |x: &Ix| on.get(*x) == Some(&true);
        walked(on.len() as u64);
        let next: Vec<[Next; 2]> = f.sets.iter().map(|s| [0, 1].map(|k| Next::of(s.next.get(k).into_iter().flatten().copied().filter(is)))).collect();
        let open = f.open(|x| is(&x), |x| next.get(x).is_some_and(|n| n[0].sets.is_empty()));
        let mut w = Way { next, open, whole: f.families.iter().map(|_| OnceLock::new()).collect(), low: f.sets.iter().map(|_| OnceLock::new()).collect(), trunk: vec![false; on.len()], on, ..Way::default() };
        let one = |n: &Next| if let [x] = n.sets[..] { Some(x) } else { None };
        let mut at = Some(0);
        while let Some(x) = at {
            w.line.push(x);
            let mut low = Some(x);
            while let Some(y) = low {
                if let Some(t) = w.trunk.get_mut(y) {
                    *t = true;
                }
                // (what is not asked against leads nowhere)
                low = one(w.next(y, 1)).filter(|&z| w.asked(f, y, z));
            }
            at = one(w.next(x, 0));
        }
        let line: HashMap<Ix, usize> = w.line.iter().enumerate().map(|(i, x)| (*x, i)).collect();
        for (x, s) in f.sets.iter().enumerate() {
            let at = |y: &Ix| w.top.get(*y).copied();
            let above = || if s.lower { f.family(x).iter().filter_map(at).min() } else { s.of.iter().filter_map(at).max() };
            w.top.push(line.get(&x).copied().or_else(above).unwrap_or(0));
        }
        w
    }

    /// The sets come to by what replaces `x` itself.
    fn next(&self, x: Ix, kind: usize) -> &Next {
        self.next.get(x).and_then(|n| n.get(kind)).unwrap_or(&NONE)
    }

    /// Whether a commit of set `x` is asked against the lower succession that gave `y`: not where each whole set that `x` came of
    /// is replaced, of those come to, and no succession doing so names it. So one dated back once its writer is out hides
    /// nothing from who goes by a whole one since.
    fn asked(&self, f: &Form, x: Ix, y: Ix) -> bool {
        let Some(by) = f.by(y) else { return false };
        self.open.get(x) == Some(&true) || f.family(x).iter().any(|&m| self.on.get(m) == Some(&true) && self.next(m, 0).names(f).contains(&by))
    }

    /// The successions of a kind asked about at `x`: the whole ones that replace what it came of.
    fn about(&self, f: &Form, x: Ix, kind: usize) -> &Next {
        let Some(s) = f.sets.get(x) else { return &NONE };
        let of = f.family(x);
        if kind == 0 && s.lower && self.open.get(x) == Some(&true) {
            return &NONE;
        }
        if let (0, [m]) = (kind, of) {
            return self.next(*m, 0);
        }
        if kind == 1 && self.open.get(x) == Some(&true) {
            return self.next(x, 1);
        }
        let all = || if kind == 0 { Next::of(f.families.get(s.family).into_iter().flat_map(|l| l.next(f)).filter(|&w| self.on.get(w) == Some(&true)).collect::<BTreeSet<_>>()) } else { Next::of(self.next(x, 1).sets.iter().copied().filter(|&y| self.asked(f, x, y))) };
        let known = if kind == 0 { self.whole.get(s.family) } else { self.low.get(x) };
        known.map_or(&NONE, |k| k.get_or_init(all))
    }

    /// Whose a commit signed with `keys` is at level `l` (spec/actors.md §4.2); `any`: past one rival is enough.
    fn auth(&self, f: &Form, keys: &[ActorKeyId], l: Role, any: bool) -> Auth {
        let is_on = |x: &Ix| self.on.get(*x) == Some(&true);
        // the sets it is signed with a key of, for level l
        let mine: BTreeSet<Ix> = keys.iter().filter_map(|k| f.with.get(k)).flat_map(|w| &w.sets).inspect(|_| walked(1)).copied().filter(|&x| f.level(x, keys) >= Some(l)).collect();
        let Some(&one) = mine.first() else { return Auth::default() };
        // what is asked before a set of the trunk that they are of, or came of, leads to it alone
        let line = |x: &Ix| self.top.get(*x).copied().unwrap_or(0);
        let from = mine.iter().map(line).min().unwrap_or(0);
        let whole = self.line.get(from).copied().unwrap_or(0);
        let start = if mine.len() == 1 && self.trunk.get(one) == Some(&true) { one } else { whole };
        // the kinds asked about at a set (an admin key stays where a lower succession came)
        let kinds = |x: Ix| if l < Role::Admin && f.level(x, keys) != Some(Role::Admin) { 0..2 } else { 0..1 };
        // the sets it is signed with a key of, or of what came of them
        let mut under = Walk::default();
        under.seen.add(start);
        if start == whole {
            let beside = || !f.mixed && mine.len() == 1 && kinds(start).all(|k| self.about(f, start, k).sets.len() == usize::from(k == 0)) && from + 1 < self.line.len();
            if start != one && beside() {
                // (it came of the last one before the next of the trunk)
                under.seen.add(one);
            } else {
                self.line.iter().take(from + 1).for_each(|&x| under.seen.add(x));
                let todo = mine.iter().copied().collect();
                // (an admin key comes of whole sets alone: a lower one that rivals gave together leads from none to another)
                if l == Role::Admin { under.up_whole(f, todo) } else { under.up(f, todo) }
            }
        }
        let under: Vec<Ix> = under.seen.iter().filter(is_on).collect();
        // the sets asked about at `x` that it is of or came to, each with its place in the list
        let next = |x: Ix, kind: usize| -> Vec<(usize, Ix)> {
            let l = &self.about(f, x, kind).sets;
            walked(1 + l.len().min(under.len()) as u64);
            if l.len() < under.len() {
                l.iter().copied().enumerate().filter(|y| under.binary_search(&y.1).is_ok()).collect()
            } else {
                under.iter().filter_map(|y| Some((l.binary_search(y).ok()?, *y))).collect()
            }
        };
        // each set before those that replace it
        let (mut order, mut done, mut todo) = (vec![], HashSet::new(), vec![(start, false)]);
        while let Some((x, left)) = todo.pop() {
            if left {
                order.push(x);
            } else if done.insert(x) {
                todo.push((x, true));
                todo.extend(kinds(x).flat_map(|k| next(x, k)).filter(|y| !done.contains(&y.1)).map(|y| (y.1, false)));
            }
        }
        order.reverse();
        // (in time for a whole succession is also what is signed with a key of a lower set that it replaced beside `x`)
        let families: BTreeSet<usize> = mine.iter().filter_map(|&m| f.sets.get(m)).filter(|m| m.lower).map(|m| m.family).collect();
        let lows = |x: Ix| -> Vec<&Family> { families.iter().filter_map(|&l| f.families.get(l)).filter(|l| f.family(x).iter().any(|m| l.sets.binary_search(m).is_ok())).collect() };
        let at: HashMap<Ix, usize> = order.iter().enumerate().map(|(n, x)| (*x, n)).collect();
        let test = |x: Ix| -> Test {
            let one = |kind: usize| {
                let of = self.about(f, x, kind).gave(f);
                let next = next(x, kind).into_iter().filter_map(|(i, y)| Some((i, *at.get(&y)?))).collect();
                let lows = if kind == 0 && !mine.contains(&x) { lows(x) } else { vec![] };
                let untimed = if lows.is_empty() { vec![] } else { self.about(f, x, kind).sets.iter().enumerate().filter(|(_, w)| lows.iter().all(|l| l.past.has(**w))).map(|y| y.0).collect() };
                (!of.all.is_empty()).then_some(Asked { of, any, timed: mine.contains(&x) || !lows.is_empty(), untimed, next })
            };
            Test { here: mine.contains(&x), asked: kinds(x).filter_map(one).collect() }
        };
        Auth(Arc::new(order.iter().map(|&x| test(x)).collect()))
    }
}

/// How a set of keys stands at a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stand {
    Current,
    /// What the node goes by came after it.
    Replaced,
    /// Of a rival the node does not go by, or on its line.
    Astray,
}

/// An actor's sets, and which of them this node goes by: those it came to, each by a succession it goes by.
#[derive(Debug)]
pub(super) struct Unit {
    pub form: Arc<Form>,
    way: Way,
    /// What a commit signed with one key alone is asked.
    asks: Mutex<HashMap<(ActorKeyId, Role, Rivals), Auth>>,
    ended: OnceLock<BTreeSet<Option<Keys>>>,
}

impl Unit {
    /// Goes by what `trusted` holds of rivals, else by all, those left `out` last.
    pub fn new(form: Arc<Form>, trusted: impl Fn(&SuccessionId) -> bool, out: impl Fn(&SuccessionId) -> bool) -> Unit {
        let f = &*form;
        let pick = |of: &[Ix]| -> Vec<Ix> {
            let some = |of: Vec<Ix>, ok: &dyn Fn(&SuccessionId) -> bool| {
                let l: Vec<Ix> = of.iter().copied().filter(|&x| f.by(x).is_some_and(|s| ok(&s))).collect();
                if l.is_empty() { of } else { l }
            };
            some(some(of.to_vec(), &|s| !out(s)), &trusted)
        };
        let mut on = vec![false; f.sets.len()];
        // (each stands after those it replaced; per set, at how many of these it is picked)
        let mut picks = vec![0; f.sets.len()];
        for (x, s) in f.sets.iter().enumerate() {
            let come = s.of.iter().filter(|&&o| on.get(o) == Some(&true)).count();
            // Invariant: where one is picked at a set and a rival of it at another, a join by replaced keys brings nobody along
            if x > 0 && (come == 0 || picks.get(x) != Some(&come)) {
                continue;
            }
            if let Some(o) = on.get_mut(x) {
                *o = true;
            }
            for y in s.next.iter().flat_map(|l| pick(l)) {
                if let Some(n) = picks.get_mut(y) {
                    *n += 1;
                }
            }
        }
        let way = Way::new(f, on);
        Unit { way, asks: Mutex::default(), ended: OnceLock::new(), form }
    }

    pub fn has(&self, x: Ix) -> bool {
        self.way.on.get(x) == Some(&true)
    }
    pub fn on(&self) -> impl Iterator<Item = Ix> + '_ {
        self.way.on.iter().enumerate().filter(|x| *x.1).map(|x| x.0)
    }
    pub fn goes_by(&self) -> impl Iterator<Item = SuccessionId> + '_ {
        self.on().filter_map(|x| self.form.by(x))
    }

    fn all(&self) -> &Way {
        self.form.all.get_or_init(|| Way::new(&self.form, vec![true; self.form.sets.len()]))
    }

    pub fn auth(&self, keys: &[ActorKeyId], l: Role, rivals: Rivals) -> Auth {
        let way = if rivals == Rivals::Own { &self.way } else { self.all() };
        let new = || way.auth(&self.form, keys, l, rivals == Rivals::Any);
        let [k] = keys else { return new() };
        if !self.form.with.contains_key(k) {
            return Auth::default();
        }
        self.asks.lock().unwrap_or_else(PoisonError::into_inner).entry((*k, l, rivals)).or_insert_with(new).clone()
    }

    /// The sets current at level `l`: of those this node goes by, or of every line (`all`).
    pub fn current(&self, l: Role, all: bool) -> Vec<Ix> {
        let (f, way) = (&*self.form, if all { self.all() } else { &self.way });
        // (a lower set that came of rivals goes with one of them on that one's line alone)
        let stands = |x: &Ix| way.open.get(*x) == Some(&true);
        let last = |x: &Ix, s: &KeyedSet| if l == Role::Admin { !s.lower } else { way.next(*x, 1).sets.is_empty() };
        f.sets.iter().enumerate().filter(|(x, s)| way.on.get(*x) == Some(&true) && s.keys.is_some() && stands(x) && last(x, s)).map(|x| x.0).collect()
    }

    /// How each set with keys stands for the keys of each level, admin first.
    pub fn stands(&self, f: &ActorId) -> Vec<(SuccessionId, Keys, [Stand; 3])> {
        let name = |s: &KeyedSet| s.by.unwrap_or_else(|| SuccessionId::first(f));
        let f = &*self.form;
        // (what it came to, or what that replaced, came of is behind it)
        let mut past = Walk::default();
        let mut todo = vec![];
        self.on().for_each(|x| past.before(f, x, &mut todo));
        past.up(f, todo);
        let one = |(x, s): (Ix, &KeyedSet)| {
            let after = |x: Ix, kind| !self.way.next(x, kind).sets.is_empty();
            let whole = if self.has(x) { self.way.open.get(x) != Some(&true) } else { f.family(x).iter().all(|&m| after(m, 0)) };
            let replaced = [whole, whole || after(x, 1)];
            let at = |l: usize| match (self.has(x), replaced.get(l) == Some(&true)) {
                (_, true) => Stand::Replaced,
                (true, _) => Stand::Current,
                _ if past.seen.has(x) => Stand::Replaced,
                _ => Stand::Astray,
            };
            Some((name(s), s.keys?, [at(0), at(1), at(1)]))
        };
        f.sets.iter().enumerate().filter_map(one).collect()
    }

    /// The sets current at level `l` on some line, by name.
    pub fn ends(&self, f: &ActorId, l: Role) -> Vec<(SuccessionId, Keys)> {
        self.current(l, true).into_iter().filter_map(|x| Some((self.form.by(x).unwrap_or_else(|| SuccessionId::first(f)), self.form.keys(x)?))).collect()
    }

    /// What a succession at level `l` signed with `keys` names: of the sets that end a line, those with one of them at that level,
    /// and for a whole one the lower successions it goes by that came of these.
    pub fn names(&self, f: &ActorId, l: Role, keys: &[ActorKeyId]) -> BTreeSet<SuccessionId> {
        let form = &self.form;
        let has = |k: Keys| if l == Role::Admin { k.admin } else { Some(k.write) }.is_some_and(|k| keys.contains(&k));
        let of: BTreeSet<Ix> = [true, false].into_iter().flat_map(|all| self.current(l, all)).filter(|&x| form.keys(x).is_some_and(has)).collect();
        let lows: Vec<Ix> = of.iter().filter(|_| l == Role::Admin).filter_map(|&x| form.sets.get(x)).flat_map(|s| form.lows(s)).filter(|&y| self.has(y)).collect();
        of.into_iter().chain(lows).map(|x| form.by(x).unwrap_or_else(|| SuccessionId::first(f))).collect()
    }

    /// The keys of what it goes by and nothing replaces.
    pub fn ended(&self) -> &BTreeSet<Option<Keys>> {
        self.ended.get_or_init(|| self.on().filter(|&x| self.form.is_end(x)).map(|x| self.form.keys(x)).collect())
    }

    /// The keys of `was` or this one that a commit may read otherwise by, since that one. What a commit is asked is what is
    /// asked at the last set of the trunk that a set with its keys came of, and at those on the way from there.
    pub fn moved_since(&self, was: &Unit) -> BTreeSet<ActorKeyId> {
        let sides = [(was, self), (self, was)].map(|(a, b)| a.moved(b));
        let mut out: BTreeSet<ActorKeyId> = BTreeSet::new();
        for (u, moved) in [was, self].into_iter().zip(&sides) {
            let f = &u.form;
            out.extend(f.sets.iter().zip(moved).filter(|x| *x.1).filter_map(|x| x.0.keys).flat_map(|k| k.all().collect::<Vec<_>>()));
        }
        out
    }

    /// Per set, whether what a commit with a key of it is asked may be other than in `o`: it is not there, or something it is asked
    /// about, itself or on the way to it, moved. What a set came of is the same wherever it is.
    fn moved(&self, o: &Unit) -> Vec<bool> {
        let (f, g) = (&*self.form, &*o.form);
        let to: Vec<Option<Ix>> = f.sets.iter().map(|s| s.by.map_or(Some(0), |c| g.at(&c))).collect();
        let there = |x: Ix| to.get(x).copied().flatten();
        let same = |a: &[Ix], b: &[Ix]| {
            walked(1 + a.len().min(b.len()) as u64);
            a.len() == b.len() && {
                let mut a: Vec<Option<Ix>> = a.iter().map(|&x| there(x)).collect();
                a.sort_unstable();
                a.iter().zip(b).all(|(a, b)| *a == Some(*b))
            }
        };
        let mut moved: Vec<bool> = vec![];
        // whether both go by one line, with no choice: then a set reads as the last of it that it came of
        let plain = |u: &Unit| !u.form.mixed && u.way.on.iter().zip(&u.way.trunk).all(|(on, trunk)| on == trunk);
        let plain = plain(self) && plain(o);
        let mut line = vec![false; self.way.line.len()];
        let mut whole = vec![true; f.sets.len()];
        for (x, s) in f.sets.iter().enumerate() {
            let Some((y, t)) = there(x).and_then(|y| Some((y, g.sets.get(y)?))) else {
                moved.push(true);
                continue;
            };
            let mut ok = (s.keys, s.ts, s.received) == (t.keys, t.ts, t.received) && self.has(x) == o.has(y);
            let next = same(&self.way.next(x, 0).sets, &o.way.next(y, 0).sets);
            if let Some(w) = whole.get_mut(x) {
                *w = next;
            }
            ok &= next && f.family(x).iter().all(|&m| whole.get(m) == Some(&true)) && same(&self.way.about(f, x, 1).sets, &o.way.about(g, y, 1).sets);
            if plain {
                let at = |u: &Unit, x: Ix| u.way.top.get(x).and_then(|&t| u.way.line.get(t)).copied();
                ok &= at(self, x).and_then(there) == at(o, y);
                if !ok && self.has(x) && let Some(l) = self.way.top.get(x).and_then(|&t| line.get_mut(t)) {
                    *l = true;
                }
            }
            moved.push(!ok);
        }
        if plain {
            for (m, t) in moved.iter_mut().zip(&self.way.top) {
                *m |= line.get(*t) == Some(&true);
            }
        } else {
            let mut below = Walk::default();
            below.down(f, moved.iter().enumerate().filter(|x| *x.1).map(|x| x.0).collect());
            moved = (0..f.sets.len()).map(|x| below.seen.has(x)).collect();
        }
        moved
    }
}
