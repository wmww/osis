//! The sets of keys that an actor's successions gave, as a graph (spec/actors.md §2), and what a node that goes by some of
//! them reads there (`Way`).
//!
//! Sets that are replaced together are listed once (`Of`), and so are those a lower set came of (`Family`): where n sets give
//! one key and n successions are signed with it, each of these replaces each of those, and the graph is as big as the 2n.
//! Every walk takes such a list once.

use crate::actors::{Gives, Keys, Rivals, Succession};
use crate::auth::{Asked, Auth, Gave, Test};
use crate::count::walked;
use osis_base::{ActorKeyId, CommitId, Role, Ts};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// A set, by its place in `Form::sets`: the first is 0.
pub(super) type Ix = usize;

#[derive(Debug)]
pub(super) struct KeyedSet {
    /// None: a closing succession's.
    pub keys: Option<Keys>,
    pub lower: bool,
    /// The succession that gave it; none: the first.
    pub by: Option<CommitId>,
    /// What that one replaced, and of a lower set the whole ones it came of, of a whole one itself.
    of: usize,
    family: usize,
    /// The lists of either kind it is in.
    after: Vec<usize>,
    within: Vec<usize>,
    /// The lower successions that the one giving it names.
    names: BTreeSet<CommitId>,
    ts: Ts,
    received: u64,
}

/// Sets that successions replace together, and the sets these gave: whole ones and lower ones.
#[derive(Debug, Default)]
struct Of {
    sets: Vec<Ix>,
    whole: Vec<Ix>,
    low: Vec<Ix>,
    /// The keys of those sets, and of the lower ones that a whole succession takes with them.
    keys: OnceLock<Vec<ActorKeyId>>,
}

/// Whole sets, the lower ones that came of them all, and the lists `Of` that any of them is in.
#[derive(Debug, Default)]
struct Family {
    sets: Vec<Ix>,
    lows: Vec<Ix>,
    after: Vec<usize>,
}

/// The sets with a key, and the highest level it is of in one.
#[derive(Debug)]
pub(super) struct With {
    pub sets: Vec<Ix>,
    pub level: Role,
}

/// All sets of an actor: a function of its record and the successions held.
#[derive(Debug, Default)]
pub(super) struct Form {
    pub sets: Vec<KeyedSet>,
    ofs: Vec<Of>,
    families: Vec<Family>,
    pub with: BTreeMap<ActorKeyId, With>,
    at: BTreeMap<CommitId, Ix>,
    /// A set replaces one given later than it: a key given twice, the second time on a longer line.
    tangled: bool,
    /// So, or a lower set came of several whole ones: then a whole set may have come of others than it replaces and these did.
    mixed: bool,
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
    fn and(&mut self, o: &Bits) {
        if self.0.len() < o.0.len() {
            self.0.resize(o.0.len(), 0);
        }
        walked(o.0.len() as u64 / 16);
        self.0.iter_mut().zip(&o.0).for_each(|(a, b)| *a |= b);
    }
    fn len(&self) -> usize {
        self.0.iter().map(|w| w.count_ones() as usize).sum()
    }
    fn iter(&self) -> impl Iterator<Item = Ix> + '_ {
        self.0.iter().enumerate().flat_map(|(i, w)| (0..64).filter(move |b| w >> b & 1 == 1).map(move |b| i * 64 + b))
    }
}

/// What a succession signed with some keys replaces, as known when it counts.
#[derive(Default)]
struct Replaced {
    /// With those that another of them comes of.
    all: Vec<Ix>,
    /// How many sets were known to have the keys.
    known: usize,
    of: Option<usize>,
    above: Option<Rc<Bits>>,
}

type Signed = (bool, Vec<ActorKeyId>);

/// A `Form` being made.
#[derive(Default)]
struct Build {
    form: Form,
    /// The sets with a key that a whole succession, or a lower one, is signed with.
    signs: [HashMap<ActorKeyId, Vec<Ix>>; 2],
    ofs: HashMap<Vec<Ix>, usize>,
    families: HashMap<Vec<Ix>, usize>,
    /// Per `Of`: the sets it came of, and the family of the lower sets it gave.
    above: Vec<Option<Rc<Bits>>>,
    family: HashMap<usize, usize>,
    replaced: HashMap<Signed, Replaced>,
}

impl Build {
    fn of(&mut self, sets: Vec<Ix>) -> usize {
        walked(sets.len() as u64);
        if let Some(&o) = self.ofs.get(&sets) {
            return o;
        }
        let o = self.form.ofs.len();
        for &x in &sets {
            if let Some(x) = self.form.sets.get_mut(x) {
                x.after.push(o);
            }
        }
        self.form.ofs.push(Of { sets: sets.clone(), ..Of::default() });
        self.above.push(None);
        self.ofs.insert(sets, o);
        o
    }

    fn family(&mut self, sets: Vec<Ix>) -> usize {
        walked(sets.len() as u64);
        if let Some(&f) = self.families.get(&sets) {
            return f;
        }
        let f = self.form.families.len();
        for &x in &sets {
            if let Some(x) = self.form.sets.get_mut(x) {
                x.within.push(f);
            }
        }
        self.form.families.push(Family { sets: sets.clone(), ..Family::default() });
        self.families.insert(sets, f);
        f
    }

    /// `sets` and all these came of, by what successions replace alone.
    fn with_above(&mut self, sets: &[Ix]) -> Bits {
        let of = |b: &Build, x: Ix| b.form.sets.get(x).map(|s| s.of);
        let mut todo: Vec<usize> = sets.iter().filter_map(|&x| of(self, x)).collect::<BTreeSet<_>>().into_iter().collect();
        while let Some(&o) = todo.last() {
            if self.above.get(o).is_none_or(Option::is_some) {
                todo.pop();
                continue;
            }
            let on: Vec<Ix> = self.form.ofs.get(o).map(|o| o.sets.clone()).unwrap_or_default();
            let ofs: BTreeSet<usize> = on.iter().filter_map(|&x| of(self, x)).collect();
            let n = todo.len();
            todo.extend(ofs.iter().filter(|&&o| self.above.get(o).is_some_and(Option::is_none)));
            if todo.len() == n {
                let bits = self.joined(&on, &ofs);
                if let Some(a) = self.above.get_mut(o) {
                    *a = Some(Rc::new(bits));
                }
            }
        }
        let ofs = sets.iter().filter_map(|&x| of(self, x)).collect();
        self.joined(sets, &ofs)
    }

    fn joined(&self, sets: &[Ix], ofs: &BTreeSet<usize>) -> Bits {
        let mut out = Bits::default();
        ofs.iter().filter_map(|&o| self.above.get(o)?.as_ref()).for_each(|a| out.and(a));
        sets.iter().for_each(|&x| out.add(x));
        out
    }

    /// Those of `of` that no other of them comes of.
    fn last_of(&mut self, of: &[Ix]) -> Vec<Ix> {
        if of.len() < 2 {
            return of.to_vec();
        }
        let strict = |b: &mut Build, x: Ix| {
            let on = b.form.of_sets(x).to_vec();
            b.with_above(&on)
        };
        let mut above = Bits::default();
        for o in of.iter().filter_map(|&x| Some(self.form.sets.get(x)?.of)).collect::<BTreeSet<_>>() {
            let on = self.form.ofs.get(o).map(|o| o.sets.clone()).unwrap_or_default();
            above.and(&self.with_above(&on));
        }
        let mut left: Vec<Ix> = of.iter().copied().filter(|&x| !above.has(x)).collect();
        // (a lower set that came of rivals is over once each of these is replaced, by one: on the line of another it stands)
        let lower = |f: &Form, x: Ix| f.sets.get(x).is_some_and(|x| x.lower);
        if left.iter().any(|&x| lower(&self.form, x)) {
            let whole: BTreeSet<Ix> = of.iter().flat_map(|&y| self.form.family(y).iter().copied()).collect();
            let whole: Vec<Bits> = whole.into_iter().map(|w| strict(self, w)).collect();
            let mut any = Bits::default();
            whole.iter().for_each(|w| any.and(w));
            left.retain(|&x| {
                let family = self.form.family(x);
                let over = |w: &Bits| { walked(1); family.iter().all(|&f| w.has(f)) };
                !lower(&self.form, x) || !over(&any) || family.len() > 1 && !whole.iter().any(over)
            });
        }
        left
    }

    /// What a succession signed so replaces, by the sets known now.
    fn replaces(&mut self, by: &Signed) {
        let level = usize::from(by.0);
        let known: Vec<&Vec<Ix>> = by.1.iter().filter_map(|k| self.signs.get(level)?.get(k)).collect();
        let n = known.iter().map(|l| l.len()).sum();
        if self.replaced.get(by).is_some_and(|r| r.known == n) {
            return;
        }
        // none where one of its keys is of no known set of the level asked
        let all: Vec<Ix> = if known.len() < by.1.len() { vec![] } else { known.into_iter().flatten().copied().collect::<BTreeSet<_>>().into_iter().collect() };
        walked(all.len() as u64);
        self.replaced.insert(by.clone(), Replaced { all, known: n, of: None, above: None });
    }

    /// The sets of `first` and `held`, in rounds: a succession counts once all it is signed with is known. So what comes of
    /// what is a function of what is held.
    fn make(first: Keys, held: &[Arc<Succession>]) -> Form {
        let mut b = Build::default();
        let root = b.of(vec![]);
        b.add(None, Some(first), root);
        let signed: Vec<Signed> = held.iter().map(|s| (matches!(s.gives, Gives::Keys(k) if k.admin.is_none()), s.signed.iter().copied().collect::<BTreeSet<_>>().into_iter().collect())).collect();
        let mut waits: HashMap<ActorKeyId, Vec<usize>> = HashMap::new();
        let mut lacks: Vec<usize> = vec![];
        let mut ready: Vec<usize> = vec![];
        for (i, s) in signed.iter().enumerate() {
            let new = s.1.iter().filter(|k| !b.form.with.contains_key(k)).inspect(|k| waits.entry(**k).or_default().push(i)).count();
            lacks.push(new);
            if new == 0 {
                ready.push(i);
            }
        }
        let mut first_seen: Vec<Option<(usize, usize)>> = vec![None];
        while !ready.is_empty() {
            ready.sort_unstable();
            ready.iter().filter_map(|&i| signed.get(i)).for_each(|s| b.replaces(s));
            for i in std::mem::take(&mut ready) {
                walked(1);
                let (Some(s), Some(by)) = (held.get(i), signed.get(i)) else { continue };
                let keys = if let Gives::Keys(k) = s.gives { Some(k) } else { None };
                let Some(of) = b.counts(by, keys) else { continue };
                b.add(Some(s), keys, of);
                first_seen.push(Some((i, b.replaced.get(by).map_or(0, |r| r.known))));
                for k in keys.iter().flat_map(|k| k.all()) {
                    for i in waits.remove(&k).unwrap_or_default() {
                        if let Some(n) = lacks.get_mut(i) {
                            *n -= 1;
                            if *n == 0 {
                                ready.push(i);
                            }
                        }
                    }
                }
            }
        }
        b.late(&signed, &first_seen);
        b.form.end();
        b.form
    }

    /// Which sets one signed so and giving `keys` replaces, where it counts: not where it gives a key had on the way to it.
    fn counts(&mut self, by: &Signed, keys: Option<Keys>) -> Option<usize> {
        let mut r = self.replaced.remove(by)?;
        if r.all.is_empty() {
            self.replaced.insert(by.clone(), r);
            return None;
        }
        let known: BTreeSet<ActorKeyId> = keys.iter().flat_map(|k| k.all()).filter(|k| self.form.with.contains_key(k)).collect();
        if !known.is_empty() && r.above.is_none() {
            r.above = Some(Rc::new(self.with_above(&r.all)));
        }
        let had = r.above.as_ref().filter(|_| !known.is_empty()).is_some_and(|above| {
            let few = above.len();
            known.iter().any(|k| match self.form.with.get(k) {
                Some(w) if w.sets.len() <= few => w.sets.iter().any(|&x| above.has(x)),
                _ => above.iter().inspect(|_| walked(1)).filter_map(|x| self.form.sets.get(x)?.keys).any(|b| b.level(k).is_some()),
            })
        });
        if !had && r.of.is_none() {
            // (of whole sets with one admin key none comes of another, or it had it on the way)
            let last = if by.0 || by.1.len() > 1 { self.last_of(&r.all) } else { r.all.clone() };
            r.of = Some(self.of(last));
        }
        let of = r.of.filter(|_| !had);
        self.replaced.insert(by.clone(), r);
        of
    }

    fn add(&mut self, s: Option<&Arc<Succession>>, keys: Option<Keys>, of: usize) {
        let ix = self.form.sets.len();
        let lower = keys.is_some_and(|k| k.admin.is_none());
        let names = s.iter().filter(|_| !lower).flat_map(|s| s.names.iter().copied()).collect();
        self.form.sets.push(KeyedSet { keys, lower, by: s.map(|s| s.id), of, family: 0, after: vec![], within: vec![], names, ts: s.map_or(Ts::ZERO, |s| s.ts), received: s.map_or(0, |s| s.received) });
        let family = match self.family.get(&of).filter(|_| lower) {
            Some(&f) => f,
            None if lower => {
                let on = self.form.ofs.get(of).map(|o| o.sets.clone()).unwrap_or_default();
                let all: Vec<Ix> = on.iter().filter_map(|&x| Some(self.form.sets.get(x)?.family)).collect::<BTreeSet<_>>().into_iter().filter_map(|f| self.form.families.get(f)).flat_map(|f| f.sets.iter().copied()).collect::<BTreeSet<_>>().into_iter().collect();
                let last = if all == on { all } else { self.last_of(&all) };
                let f = self.family(last);
                self.family.insert(of, f);
                f
            }
            None => self.family(vec![ix]),
        };
        if let Some(f) = self.form.families.get_mut(family).filter(|_| lower) {
            f.lows.push(ix);
        }
        if let Some(x) = self.form.sets.get_mut(ix) {
            x.family = family;
        }
        if let Some(s) = s {
            self.form.at.insert(s.id, ix);
            self.form.give(of, ix, lower);
        }
        let Some(k) = keys else { return };
        for (l, k) in [(0, k.admin), (1, Some(k.write))] {
            if let Some((l, k)) = self.signs.get_mut(l).zip(k) {
                l.entry(k).or_default().push(ix);
            }
        }
        for a in k.all().collect::<BTreeSet<_>>() {
            let level = k.level(&a).unwrap_or(Role::Read);
            let w = self.form.with.entry(a).or_insert(With { sets: vec![], level });
            w.sets.push(ix);
            w.level = w.level.max(level);
        }
    }

    /// A key given again later stands in several sets: what it signs replaces each, but one that came of what it gives, and
    /// one that another it replaces came of. `by`: per set, its succession's place and how many sets it knew to have its keys.
    fn late(&mut self, signed: &[Signed], by: &[Option<(usize, usize)>]) {
        for (y, s) in by.iter().enumerate() {
            let Some((s, known)) = s.and_then(|(i, n)| Some((signed.get(i)?, n))) else { continue };
            let lists: Vec<&Vec<Ix>> = s.1.iter().filter_map(|k| self.signs.get(usize::from(s.0))?.get(k)).collect();
            if lists.iter().map(|l| l.len()).sum::<usize>() == known {
                continue;
            }
            let all: BTreeSet<Ix> = lists.into_iter().flatten().copied().collect();
            let mut above = Walk::default();
            let mut todo = vec![];
            above.before(&self.form, y, &mut todo);
            above.up(&self.form, todo);
            let mut below = Walk::default();
            below.down(&self.form, vec![y]);
            let Some((lower, was)) = self.form.sets.get(y).map(|y| (y.lower, y.of)) else { continue };
            let mut of = self.form.ofs.get(was).map(|o| o.sets.clone()).unwrap_or_default();
            let n = of.len();
            for x in all {
                if above.seen.has(x) || below.seen.has(x) {
                    continue;
                }
                of.push(x);
                let lows = self.form.sets.get(x).filter(|_| !lower).map(|s| self.form.lows(s)).unwrap_or_default();
                above.up(&self.form, std::iter::once(x).chain(lows).collect());
            }
            if of.len() == n {
                continue;
            }
            self.form.tangled = true;
            if let Some(o) = self.form.ofs.get_mut(was) {
                (if lower { &mut o.low } else { &mut o.whole }).retain(|&x| x != y);
            }
            of.sort_unstable();
            let of = self.of(of);
            self.form.give(of, y, lower);
            if let Some(y) = self.form.sets.get_mut(y) {
                y.of = of;
            }
        }
    }
}

/// A walk up or down, which takes each list once.
#[derive(Default)]
struct Walk {
    seen: Bits,
    /// By the kind of list.
    lists: [Bits; 6],
}

impl Walk {
    fn first(&mut self, kind: u8, list: usize) -> bool {
        let of = self.lists.get_mut(usize::from(kind)).filter(|l| !l.has(list));
        of.map(|l| l.add(list)).is_some()
    }
    fn once(&mut self, kind: u8, list: usize, sets: &[Ix], todo: &mut Vec<Ix>) {
        if self.first(kind, list) {
            walked(1 + sets.len() as u64);
            todo.extend(sets);
        }
    }
    /// Takes in `todo` and all these came of, the lower sets that whole successions took with them counted.
    fn up(&mut self, f: &Form, mut todo: Vec<Ix>) {
        while let Some(x) = todo.pop() {
            if self.seen.has(x) {
                continue;
            }
            self.seen.add(x);
            self.before(f, x, &mut todo);
        }
    }
    /// The sets that the succession giving `x` took: a whole one the lower ones with those it replaces.
    fn before(&mut self, f: &Form, x: Ix, todo: &mut Vec<Ix>) {
        let Some((s, o)) = f.sets.get(x).and_then(|s| Some((s, f.ofs.get(s.of)?))) else { return };
        self.once(0, s.of, &o.sets, todo);
        if !s.lower && self.first(1, s.of) {
            for &l in o.sets.iter().filter_map(|&x| f.sets.get(x)).flat_map(|x| &x.within) {
                self.once(2, l, f.families.get(l).map_or(&[], |l| &l.lows), todo);
            }
        }
    }
    /// Takes in `todo` and all that came of these, so counted.
    fn down(&mut self, f: &Form, mut todo: Vec<Ix>) {
        while let Some(x) = todo.pop() {
            if self.seen.has(x) {
                continue;
            }
            self.seen.add(x);
            let Some(s) = f.sets.get(x) else { continue };
            for &o in &s.after {
                self.once(4, o, f.ofs.get(o).map_or(&[], |o| &o.low), &mut todo);
            }
            if self.first(5, s.family) {
                for &o in f.family(x).iter().filter_map(|&m| f.sets.get(m)).flat_map(|m| &m.after) {
                    self.once(3, o, f.ofs.get(o).map_or(&[], |o| &o.whole), &mut todo);
                }
            }
        }
    }
    /// The ends of the lines from `x`: those nothing of its kind, or above, replaces.
    fn ends(&mut self, f: &Form, x: Ix) -> Vec<Ix> {
        let (mut todo, mut out) = (vec![x], vec![]);
        while let Some(x) = todo.pop() {
            if self.seen.has(x) {
                continue;
            }
            self.seen.add(x);
            let Some(s) = f.sets.get(x) else { continue };
            let mut last = true;
            for (kind, o, next) in f.next(s) {
                last &= next.is_empty();
                self.once(kind, o, next, &mut todo);
            }
            if last {
                out.push(x);
            }
        }
        out
    }
}

/// How the lines from a set end.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum End {
    /// All with these keys.
    One(Option<Keys>),
    /// With several, as those of all sets with this list next.
    Next(u8, usize),
    Many,
}

impl Form {
    pub fn new(first: Keys, held: &[Arc<Succession>]) -> Form {
        Build::make(first, held)
    }

    /// Set `x` came by what replaces list `of`.
    fn give(&mut self, of: usize, x: Ix, lower: bool) {
        if let Some(o) = self.ofs.get_mut(of) {
            (if lower { &mut o.low } else { &mut o.whole }).push(x);
        }
    }

    fn end(&mut self) {
        for o in self.ofs.iter_mut().filter(|_| self.tangled) {
            o.whole.sort_unstable();
            o.low.sort_unstable();
        }
        self.mixed = self.tangled || self.families.iter().any(|f| f.sets.len() > 1);
        for i in 0..self.families.len() {
            let after: BTreeSet<usize> = self.families.get(i).iter().flat_map(|f| &f.sets).filter_map(|&x| self.sets.get(x)).flat_map(|x| x.after.iter().copied()).collect();
            if let Some(f) = self.families.get_mut(i) {
                f.after = after.into_iter().collect();
            }
        }
    }

    pub fn by(&self, x: Ix) -> Option<CommitId> {
        self.sets.get(x)?.by
    }
    pub fn at(&self, s: &CommitId) -> Option<Ix> {
        self.at.get(s).copied()
    }
    pub fn keys(&self, x: Ix) -> Option<Keys> {
        self.sets.get(x)?.keys
    }
    /// The sets that the succession giving `x` replaced.
    fn of_sets(&self, x: Ix) -> &[Ix] {
        self.sets.get(x).and_then(|x| self.ofs.get(x.of)).map_or(&[], |o| &o.sets)
    }
    fn family(&self, x: Ix) -> &[Ix] {
        self.sets.get(x).and_then(|x| self.families.get(x.family)).map_or(&[], |f| &f.sets)
    }
    /// Of a whole set, the lower ones that came of it.
    fn lows(&self, s: &KeyedSet) -> Vec<Ix> {
        s.within.iter().filter_map(|&f| self.families.get(f)).flat_map(|f| f.lows.iter().copied()).collect()
    }
    /// The lists with which whole successions replace `s`, by itself or with the whole one it came of.
    fn replacing(&self, s: &KeyedSet) -> &[usize] {
        self.families.get(s.family).map_or(&[], |f| &f.after)
    }
    /// The lists of sets that come next on a line, each with a number for its kind.
    fn next<'a>(&'a self, s: &'a KeyedSet) -> impl Iterator<Item = (u8, usize, &'a [Ix])> {
        let whole = self.replacing(s).iter().filter_map(|&o| Some((3, o, &self.ofs.get(o)?.whole[..])));
        whole.chain(s.after.iter().filter(|_| s.lower).filter_map(|&o| Some((4, o, &self.ofs.get(o)?.low[..]))))
    }
    /// The highest level at which one of `keys` is of set `x`.
    pub fn level(&self, x: Ix, keys: &[ActorKeyId]) -> Option<Role> {
        let k = self.keys(x)?;
        keys.iter().filter_map(|a| k.level(a)).max()
    }
    pub fn ends(&self, x: Ix) -> Vec<Ix> {
        Walk::default().ends(self, x)
    }
    /// Whether nothing of its kind, or above, replaces `x`.
    fn is_end(&self, x: Ix) -> bool {
        self.sets.get(x).is_some_and(|s| self.next(s).all(|l| l.2.is_empty()))
    }
    /// The successions that replace a set, of one kind, per set of `on`: those of several sets once.
    pub fn rivals<'a>(&'a self, on: impl Iterator<Item = Ix> + 'a) -> impl Iterator<Item = Vec<Ix>> + 'a {
        let mut seen = HashSet::new();
        on.filter_map(|x| self.sets.get(x)).filter(move |s| !s.after.is_empty() && seen.insert(&s.after[..])).flat_map(|s| {
            let of = |f: fn(&Of) -> &Vec<Ix>| s.after.iter().filter_map(|&o| self.ofs.get(o)).flat_map(f).copied().collect::<Vec<_>>();
            [of(|o| &o.whole), of(|o| &o.low)]
        }).inspect(|l| walked(l.len() as u64)).filter(|l| !l.is_empty())
    }
    /// How the lines from each set end; none where that is to be walked.
    fn ended(&self) -> Option<Vec<End>> {
        if self.tangled {
            return None;
        }
        // (each set stands before those of its kind that replace it, and lines of whole ones have no other)
        let mut out = vec![End::Many; self.sets.len()];
        let mut lists: HashMap<(u8, usize), Option<End>> = HashMap::new();
        let join = |a: Option<End>, b: Option<End>| if a.is_none() || a == b { b } else if b.is_none() { a } else { Some(End::Many) };
        let of = |lower| self.sets.iter().enumerate().rev().filter(move |s| s.1.lower == lower);
        for (x, s) in of(false).chain(of(true)) {
            let mut end = None;
            for (kind, o, next) in self.next(s) {
                let one = *lists.entry((kind, o)).or_insert_with(|| match next.iter().filter_map(|&y| out.get(y).copied()).map(Some).fold(None, join) {
                    Some(End::Many) => Some(End::Next(kind, o)),
                    end => end,
                });
                end = join(end, one);
            }
            if let Some(o) = out.get_mut(x) {
                *o = end.unwrap_or(End::One(s.keys));
            }
        }
        Some(out)
    }
    /// The rivals of the sets of `on` that have not come together (spec/actors.md §3.4), per set they replace.
    pub fn forks(&self, on: impl Iterator<Item = Ix>) -> Vec<Vec<Ix>> {
        let rivals: Vec<Vec<Ix>> = self.rivals(on).filter(|l| l.len() > 1).collect();
        if rivals.is_empty() {
            return rivals;
        }
        let ended = self.ended();
        let end = |x: Ix| ended.as_ref().and_then(|e| e.get(x)).copied().unwrap_or(End::Many);
        // (they come together also where one gave the keys another ends with: spec/actors.md §8 Giving way)
        let keys = |x: Ix| self.ends(x).into_iter().map(|e| self.keys(e)).collect::<BTreeSet<_>>();
        let apart = |l: &Vec<Ix>| {
            let mut ends: Vec<(End, Ix)> = vec![];
            let mut seen = HashSet::new();
            ends.extend(l.iter().map(|&x| (end(x), x)).filter(|e| e.0 == End::Many || seen.insert(e.0)));
            if let [_] | [] = ends[..] {
                return false;
            }
            if ended.is_some() && ends.iter().any(|e| matches!(e.0, End::One(_))) {
                return true;
            }
            let first = ends.first().map(|e| keys(e.1));
            ends.iter().skip(1).any(|e| Some(keys(e.1)) != first)
        };
        rivals.into_iter().filter(apart).collect()
    }

    /// The keys whose commits a succession replacing list `of` may take by its date.
    fn dated_keys<'a>(&self, of: &'a Of) -> &'a [ActorKeyId] {
        of.keys.get_or_init(|| {
            let sets = of.sets.iter().filter_map(|&x| self.sets.get(x));
            let lows: BTreeSet<Ix> = sets.clone().flat_map(|s| self.lows(s)).collect();
            // (one signed with a lower set's key is in time for whatever replaces a whole one that came of too)
            let beside: BTreeSet<Ix> = lows.iter().filter_map(|&x| Some(self.sets.get(x)?.family)).collect::<BTreeSet<_>>().into_iter().filter_map(|f| self.families.get(f)).filter(|f| f.sets.len() > 1).flat_map(|f| &f.sets).filter_map(|&x| self.sets.get(x)).flat_map(|s| self.lows(s)).collect();
            let all = of.sets.iter().copied().chain(lows).chain(beside).filter_map(|x| self.keys(x)).flat_map(|k| k.all().collect::<Vec<_>>());
            all.collect::<BTreeSet<_>>().into_iter().collect()
        })
    }
    /// The keys whose commits the succession that gave `x` may take by its date, with the ms after which and by which these came.
    pub fn takes(&self, x: Ix) -> Option<(&[ActorKeyId], u64, u64)> {
        let s = self.sets.get(x).filter(|s| s.by.is_some())?;
        let (_, until, late) = s.times()?;
        (until < late).then(|| Some((self.dated_keys(self.ofs.get(s.of)?), until, late)))?
    }
    /// The same per key, of whatever succession.
    pub fn taken(&self) -> BTreeMap<ActorKeyId, (u64, u64)> {
        let mut out: BTreeMap<ActorKeyId, (u64, u64)> = BTreeMap::new();
        let join = |a: (u64, u64), b: (u64, u64)| (a.0.min(b.0), a.1.max(b.1));
        for o in &self.ofs {
            let times = o.whole.iter().chain(&o.low).filter_map(|&x| self.sets.get(x)?.times()).map(|t| (t.1, t.2)).filter(|t| t.0 < t.1);
            if let Some(t) = times.reduce(join) {
                for k in self.dated_keys(o) {
                    let at = out.entry(*k).or_insert(t);
                    *at = join(*at, t);
                }
            }
        }
        out
    }
    /// The lower sets of the sets that one signed with `keys` as whole replaces.
    pub fn taken_in(&self, keys: &[ActorKeyId]) -> BTreeSet<Ix> {
        let of = keys.iter().filter_map(|k| self.with.get(k)).flat_map(|w| &w.sets).filter(|&&x| self.level(x, keys) == Some(Role::Admin)).filter_map(|&x| self.sets.get(x));
        of.flat_map(|s| self.lows(s)).collect()
    }
}

impl KeyedSet {
    /// Its succession, until when what came was in time for it, and by when it came before it.
    fn times(&self) -> Option<(CommitId, u64, u64)> {
        let late = self.received.saturating_sub(1);
        Some((self.by?, self.ts.wall_ms().0.min(late), late))
    }
}

/// Sets with their places in a list of what is asked about.
type Places = Arc<[(usize, Ix)]>;

/// Which sets a reader has come to, and the successions it asks about at each.
#[derive(Debug, Default)]
struct Way {
    on: Vec<bool>,
    /// Per list `Of`: the sets come to of those that whole successions gave for it, and lower ones.
    next: Vec<[Next; 2]>,
    /// The whole sets come to with no choice before them, in order; per set, whether it is one of them or a lower one so come
    /// to, and which of them is the last it came of (the least, of several).
    line: Vec<Ix>,
    trunk: Vec<bool>,
    top: Vec<usize>,
    /// Per family, whether nothing it goes by replaces one of it that it has come to; and the successions asked about at sets that are in
    /// several lists.
    open: Vec<bool>,
    whole: Vec<OnceLock<Arc<Gave>>>,
    low: Vec<OnceLock<Arc<Gave>>>,
}

#[derive(Debug, Default)]
struct Next {
    sets: Vec<Ix>,
    gave: OnceLock<Arc<Gave>>,
    /// The lower successions that these name.
    names: OnceLock<BTreeSet<CommitId>>,
}

impl Way {
    fn new(f: &Form, on: Vec<bool>) -> Way {
        let is = |x: &Ix| on.get(*x) == Some(&true);
        let of = |l: &Vec<Ix>| Next { sets: l.iter().copied().filter(is).collect(), ..Next::default() };
        let next: Vec<[Next; 2]> = f.ofs.iter().map(|o| [of(&o.whole), of(&o.low)]).collect();
        walked(on.len() as u64);
        let mut w = Way { next, whole: f.families.iter().map(|_| OnceLock::new()).collect(), low: f.sets.iter().map(|_| OnceLock::new()).collect(), ..Way::default() };
        let whole = |s: &KeyedSet| s.after.iter().any(|&o| !w.of(o, 0).is_empty());
        w.open = f.families.iter().map(|m| m.sets.iter().filter(|x| is(x)).filter_map(|&x| f.sets.get(x)).any(|s| !whole(s))).collect();
        w.on = on;
        w.trunk = vec![false; f.sets.len()];
        let one = |mut l: std::iter::Copied<std::slice::Iter<'_, Ix>>| l.next().filter(|_| l.next().is_none());
        let mut at = Some(0);
        while let Some((x, s)) = at.and_then(|x| Some((x, f.sets.get(x)?))) {
            w.line.push(x);
            let mut low = Some(x);
            while let Some(y) = low {
                if let Some(t) = w.trunk.get_mut(y) {
                    *t = true;
                }
                // (what is not asked against leads nowhere)
                let after = f.sets.get(y).map_or(&[][..], |s| &s.after);
                let lows: Vec<Ix> = after.iter().flat_map(|&o| w.of(o, 1)).take(2).copied().collect();
                low = one(lows.iter().copied()).filter(|&z| w.asked(f, y, z));
            }
            let all: Vec<Ix> = s.after.iter().flat_map(|&o| w.of(o, 0)).take(2).copied().collect();
            at = one(all.iter().copied());
        }
        w.top = w.tops(f);
        w
    }

    fn of(&self, o: usize, kind: usize) -> &[Ix] {
        self.next.get(o).and_then(|n| n.get(kind)).map_or(&[], |n| &n.sets)
    }

    fn tops(&self, f: &Form) -> Vec<usize> {
        let mut top: Vec<usize> = vec![];
        let line: HashMap<Ix, usize> = self.line.iter().enumerate().map(|(i, x)| (*x, i)).collect();
        let (mut ofs, mut families) = (HashMap::new(), HashMap::new());
        for (x, s) in f.sets.iter().enumerate() {
            // (by those before it alone, where a key given again later makes others come before too: then it may be less)
            let at = |y: &Ix| top.get(*y).copied();
            let t = match line.get(&x) {
                Some(&i) => i,
                None if s.lower => *families.entry(s.family).or_insert_with(|| f.family(x).iter().filter_map(at).min().unwrap_or(0)),
                None => *ofs.entry(s.of).or_insert_with(|| f.of_sets(x).iter().filter_map(at).max().unwrap_or(0)),
            };
            top.push(t);
        }
        top
    }

    /// Whether a commit of set `x` is asked against the lower succession that gave `y`: not where each whole set that `x` came of
    /// is replaced, of those come to, and no succession doing so names it. So one dated back once its writer is out hides
    /// nothing from who goes by a whole one since.
    fn asked(&self, f: &Form, x: Ix, y: Ix) -> bool {
        let Some((s, by)) = f.sets.get(x).zip(f.by(y)) else { return false };
        if self.open.get(s.family) == Some(&true) {
            return true;
        }
        let named = |o: &usize| self.next.get(*o).is_some_and(|[whole, _]| {
            whole.names.get_or_init(|| whole.sets.iter().filter_map(|&w| f.sets.get(w)).flat_map(|w| w.names.iter().copied()).collect()).contains(&by)
        });
        f.family(x).iter().filter(|&&m| self.on.get(m) == Some(&true)).filter_map(|&m| f.sets.get(m)).any(|m| m.after.iter().any(named))
    }

    /// The successions of a kind that may be asked about at `x`, by the lists they are in, and whether each of these is.
    fn lists(&self, f: &Form, x: Ix, kind: usize) -> (Vec<usize>, bool) {
        let Some(s) = f.sets.get(x) else { return (vec![], true) };
        let of = if kind == 0 { f.replacing(s) } else { &s.after[..] };
        (of.iter().copied().filter(|&o| !self.of(o, kind).is_empty()).collect(), kind == 0 || self.open.get(s.family) == Some(&true))
    }

    /// The sets that these gave.
    fn after(&self, f: &Form, x: Ix, kind: usize) -> Vec<Ix> {
        let (l, all) = self.lists(f, x, kind);
        l.into_iter().flat_map(|o| self.of(o, kind).iter().copied()).filter(|&y| all || self.asked(f, x, y)).collect()
    }

    fn gave(&self, f: &Form, x: Ix, kind: usize) -> Arc<Gave> {
        let make = |l: &mut dyn Iterator<Item = Ix>| {
            let all: Vec<_> = l.filter_map(|y| f.sets.get(y)?.times()).collect();
            walked(all.len() as u64);
            Arc::new(Gave { first: all.iter().map(|t| t.1).min().unwrap_or(0), all })
        };
        match self.lists(f, x, kind) {
            (l, true) if let [o] = l[..] && let Some(n) = self.next.get(o).and_then(|n| n.get(kind)) => n.gave.get_or_init(|| make(&mut n.sets.iter().copied())).clone(),
            _ => {
                let one = if kind == 0 { f.sets.get(x).and_then(|s| self.whole.get(s.family)) } else { self.low.get(x) };
                let new = || make(&mut self.after(f, x, kind).into_iter());
                one.map_or_else(new, |o| o.get_or_init(new).clone())
            }
        }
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
            let beside = || !f.mixed && mine.len() == 1 && kinds(start).all(|k| self.lists(f, start, k).0.iter().map(|&o| self.of(o, k).len()).sum::<usize>() == usize::from(k == 0)) && from + 1 < self.line.len();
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
        let mut known: HashMap<(usize, Vec<usize>), Places> = HashMap::new();
        let mut next = |x: Ix, kind: usize| -> Places {
            let (lists, all) = self.lists(f, x, kind);
            if let Some(l) = known.get(&(kind, lists.clone())).filter(|_| all) {
                return l.clone();
            }
            let by = (kind, lists.clone());
            let n: usize = lists.iter().map(|&o| self.of(o, kind).len()).sum();
            walked(1 + n.min(under.len()) as u64);
            if !all {
                return self.after(f, x, kind).into_iter().enumerate().filter(|y| under.binary_search(&y.1).is_ok()).collect();
            }
            let (mut out, mut before) = (vec![], 0);
            for l in lists.into_iter().map(|o| self.of(o, kind)) {
                if l.len() < under.len() {
                    out.extend(l.iter().copied().enumerate().filter(|y| under.binary_search(&y.1).is_ok()).map(|(i, y)| (before + i, y)));
                } else {
                    out.extend(under.iter().filter_map(|y| Some((before + l.binary_search(y).ok()?, *y))));
                }
                before += l.len();
            }
            let out: Places = out.into();
            known.insert(by, out.clone());
            out
        };
        // each set before those that replace it, one list of several taken once, as it is come to
        enum Step {
            Set(Ix),
            List(Places),
            Left(Ix),
        }
        let (mut order, mut done, mut lists, mut todo) = (vec![], HashSet::new(), HashMap::new(), vec![Step::Set(start)]);
        while let Some(step) = todo.pop() {
            match step {
                Step::Left(x) => order.push(x),
                Step::Set(x) if done.insert(x) => {
                    todo.push(Step::Left(x));
                    todo.extend(kinds(x).map(|k| Step::List(next(x, k))));
                }
                Step::Set(_) => {}
                Step::List(l) => {
                    if lists.insert(l.as_ptr(), l.clone()).is_none() {
                        todo.extend(l.iter().filter(|y| !done.contains(&y.1)).map(|y| Step::Set(y.1)));
                    }
                }
            }
        }
        order.reverse();
        let families: BTreeSet<Ix> = mine.iter().filter(|&&m| f.sets.get(m).is_some_and(|m| m.lower)).flat_map(|&m| f.family(m)).copied().collect();
        let timed = |x: Ix, kind: usize| mine.contains(&x) || kind == 0 && !families.is_empty() && f.family(x).iter().any(|m| families.contains(m));
        // sets of which the same is asked are one test, at the place of the last
        let as_one = |x: Ix| -> Vec<(bool, Vec<usize>, Option<Ix>)> {
            let of = kinds(x).map(|k| (k, self.lists(f, x, k))).map(|(k, (l, all))| (timed(x, k), l, (!all).then_some(x)));
            std::iter::once((mine.contains(&x), vec![], None)).chain(of).collect()
        };
        let one: Vec<_> = order.iter().map(|&x| as_one(x)).collect();
        let last: HashMap<_, Ix> = one.iter().zip(&order).map(|(o, x)| (o, *x)).collect();
        let mut asked: Vec<Ix> = vec![];
        let mut place: HashMap<Ix, usize> = HashMap::new();
        for (o, x) in one.iter().zip(&order).filter(|(o, x)| last.get(o) == Some(*x)) {
            place.insert(*x, asked.len());
            asked.push(*x);
            walked(o.len() as u64);
        }
        let at: HashMap<Ix, usize> = one.iter().zip(&order).filter_map(|(o, x)| Some((*x, *place.get(last.get(o)?)?))).collect();
        let mut test = |x: Ix| -> Test {
            let mut one = |kind: usize| {
                let of = self.gave(f, x, kind);
                let next = next(x, kind).iter().filter_map(|(i, y)| Some((*i, *at.get(y)?))).collect();
                (!of.all.is_empty()).then_some(Asked { of, any, timed: timed(x, kind), next })
            };
            Test { here: mine.contains(&x), asked: kinds(x).filter_map(&mut one).collect() }
        };
        Auth(Arc::new(asked.into_iter().map(&mut test).collect()))
    }
}

impl Walk {
    /// `up`, by whole successions alone.
    fn up_whole(&mut self, f: &Form, mut todo: Vec<Ix>) {
        while let Some(x) = todo.pop() {
            if !self.seen.has(x) {
                self.seen.add(x);
                if let Some(s) = f.sets.get(x) {
                    self.once(0, s.of, f.of_sets(x), &mut todo);
                }
            }
        }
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
    pub fn new(form: Arc<Form>, trusted: impl Fn(&CommitId) -> bool, out: impl Fn(&CommitId) -> bool) -> Unit {
        let f = &*form;
        let pick = |of: Vec<Ix>| -> Vec<Ix> {
            let some = |of: Vec<Ix>, ok: &dyn Fn(&CommitId) -> bool| {
                let l: Vec<Ix> = of.iter().copied().filter(|&x| f.by(x).is_some_and(|s| ok(&s))).collect();
                if l.is_empty() { of } else { l }
            };
            some(some(of, &|s| !out(s)), &trusted)
        };
        let mut on = vec![false; f.sets.len()];
        let (mut todo, mut lists) = (vec![0], HashSet::new());
        while let Some(x) = todo.pop() {
            if let Some(o) = on.get_mut(x).filter(|o| !**o) {
                *o = true;
                if f.sets.get(x).is_some_and(|s| lists.insert(&s.after)) {
                    todo.extend(f.rivals(std::iter::once(x)).flat_map(pick));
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
    pub fn goes_by(&self) -> impl Iterator<Item = CommitId> + '_ {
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
    pub fn current(&self, l: Role, all: bool) -> Vec<Keys> {
        let (f, way) = (&*self.form, if all { self.all() } else { &self.way });
        let replaced = |s: &KeyedSet| f.replacing(s).iter().any(|&o| !way.of(o, 0).is_empty());
        // (a lower set that came of rivals goes with one of them on that one's line alone)
        let stands = |s: &KeyedSet| if all { way.open.get(s.family) == Some(&true) } else { !replaced(s) };
        let last = |s: &KeyedSet| if l == Role::Admin { !s.lower } else { s.after.iter().all(|&o| way.of(o, 1).is_empty()) };
        f.sets.iter().zip(&way.on).filter(|(s, on)| **on && stands(s) && last(s)).filter_map(|(s, _)| s.keys).collect()
    }

    /// How each set with keys stands for the keys of each level, admin first.
    pub fn stands(&self) -> Vec<(Keys, [Stand; 3])> {
        let f = &*self.form;
        // (what it came to, or what that replaced, came of is behind it)
        let mut past = Walk::default();
        let mut todo = vec![];
        self.on().for_each(|x| past.before(f, x, &mut todo));
        past.up(f, todo);
        let one = |(x, s): (Ix, &KeyedSet)| {
            let after = |of: &[usize], kind| of.iter().any(|&o| !self.way.of(o, kind).is_empty());
            let whole = after(f.replacing(s), 0);
            let replaced = [whole, whole || after(&s.after, 1)];
            let at = |l: usize| match (self.has(x), replaced.get(l) == Some(&true)) {
                (_, true) => Stand::Replaced,
                (true, _) => Stand::Current,
                _ if past.seen.has(x) => Stand::Replaced,
                _ => Stand::Astray,
            };
            Some((s.keys?, [at(0), at(1), at(1)]))
        };
        f.sets.iter().enumerate().filter_map(one).collect()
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

    /// Per set, whether what a commit with a key of it is asked may be other than in `o`: it is not there or came of other sets,
    /// or something it is asked about, itself or on the way to it, moved.
    fn moved(&self, o: &Unit) -> Vec<bool> {
        let (f, g) = (&*self.form, &*o.form);
        let to: Vec<Option<Ix>> = f.sets.iter().map(|s| match s.by {
            None => Some(0),
            Some(c) => g.at(&c),
        }).collect();
        let there = |x: Ix| to.get(x).copied().flatten();
        let same = |a: &[Ix], b: &[Ix]| {
            walked(1 + a.len().min(b.len()) as u64);
            a.len() == b.len() && {
                let mut a: Vec<Option<Ix>> = a.iter().map(|&x| there(x)).collect();
                a.sort_unstable();
                a.iter().zip(b).all(|(a, b)| *a == Some(*b))
            }
        };
        // (lists are compared once)
        let mut lists: HashMap<(u8, usize, usize), bool> = HashMap::new();
        let mut moved: Vec<bool> = vec![];
        // whether both go by one line, with no choice: then a set reads as the last of it that it came of
        let plain = |u: &Unit| !u.form.mixed && u.way.on.iter().zip(&u.way.trunk).all(|(on, trunk)| on == trunk);
        let plain = plain(self) && plain(o);
        let mut line = vec![false; self.way.line.len()];
        for (x, s) in f.sets.iter().enumerate() {
            let Some((y, t)) = there(x).and_then(|y| Some((y, g.sets.get(y)?))) else {
                moved.push(true);
                continue;
            };
            let mut one = |kind, a: usize, b: usize, l: &dyn Fn() -> bool| *lists.entry((kind, a, b)).or_insert_with(l);
            let mut ok = (s.keys, s.ts, s.received) == (t.keys, t.ts, t.received) && self.has(x) == o.has(y);
            ok &= one(0, s.family, t.family, &|| same(f.family(x), g.family(y)));
            if self.has(x) {
                for (kind, n) in [(0, 2), (1, 3)] {
                    let next = || {
                        let l = |u: &Unit, x: Ix| { let mut l = u.way.after(&u.form, x, kind); l.sort_unstable(); l };
                        same(&l(self, x), &l(o, y))
                    };
                    let ((a, whole), (b, also)) = (self.way.lists(f, x, kind), o.way.lists(g, y, kind));
                    ok &= match (&a[..], &b[..]) {
                        ([], []) => true,
                        ([a], [b]) if whole && also => one(n, *a, *b, &next),
                        _ => next(),
                    };
                }
            }
            if plain {
                let at = |u: &Unit, x: Ix| u.way.top.get(x).and_then(|&t| u.way.line.get(t)).copied();
                ok &= at(self, x).and_then(there) == at(o, y);
                if !ok && self.has(x) && let Some(l) = self.way.top.get(x).and_then(|&t| line.get_mut(t)) {
                    *l = true;
                }
            } else {
                ok &= one(1, s.of, t.of, &|| same(f.of_sets(x), g.of_sets(y)));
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
