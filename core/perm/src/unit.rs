//! An actor's sets of keys as its successions give them (`Form`), and the ends of them a node comes to (`Unit`): spec/actors.md §2 to
//! §4.2.
//!
//! Invariant: a set is named by the succession that gave it, never known by its keys: they are public, and who held one that was replaced
//! can give an honest one's again.

use crate::actors::{Gives, Keys, Rivals, Succession};
use crate::auth::{Ask, Auth};
use crate::count::walked;
use osis_base::{ActorId, ActorKeyId, Role, SuccessionId};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::{Arc, Mutex};

/// A set, by its place in `Form::sets`: after each that its succession names.
pub(super) type Ix = usize;

/// A set of keys, or one that hands over.
#[derive(Clone, Debug)]
pub(super) struct KeyedSet {
    /// None: the first.
    pub by: Option<SuccessionId>,
    /// With the admin key of the whole set it is of. None: a closing one, or one that hands over.
    pub keys: Option<Keys>,
    pub lower: bool,
    /// The sets it names, those of them it puts out, the whole set it is of, and the one it hands over to.
    pub of: Vec<Ix>,
    puts: Vec<Ix>,
    pub base: Ix,
    pub to: Option<Ix>,
    /// The last ms by which what came was in time for it, and by which it came before it.
    until: u64,
    late: u64,
}

impl KeyedSet {
    /// The highest level `k` is of among the keys that came with it: of a lower one, never admin.
    fn level(&self, k: &ActorKeyId) -> Option<Role> {
        let keys = self.keys?;
        Keys { admin: keys.admin.filter(|_| !self.lower), ..keys }.level(k)
    }
    /// Those it goes on from.
    fn from(&self) -> impl Iterator<Item = Ix> + '_ {
        self.of.iter().copied().filter(|x| !self.puts.contains(x))
    }
}

/// What a key was given as: its greatest level, and the sets it came with.
#[derive(Clone, Debug)]
pub(super) struct Given {
    pub level: Role,
    sets: Vec<Ix>,
}

/// The sets of an actor by all its successions held.
#[derive(Clone, Debug)]
pub(super) struct Form {
    pub sets: Vec<KeyedSet>,
    at: HashMap<SuccessionId, Ix>,
    pub with: HashMap<ActorKeyId, Given>,
    /// Per whole set, the whole ones and those handing over that name a set of it; per set, the lower ones that name it.
    whole: HashMap<Ix, Vec<Ix>>,
    lower: HashMap<Ix, Vec<Ix>>,
    /// Those that name what is not held.
    waits: Vec<Arc<Succession>>,
}

impl Form {
    pub fn new(f: &ActorId, first: Keys, held: Vec<Arc<Succession>>) -> Form {
        let mut form = Form { sets: vec![], at: HashMap::new(), with: HashMap::new(), whole: HashMap::new(), lower: HashMap::new(), waits: vec![] };
        form.put(SuccessionId::first(f), KeyedSet { by: None, keys: Some(first), lower: false, of: vec![], puts: vec![], base: 0, to: None, until: 0, late: 0 }, first.all());
        form.take(held);
        form
    }

    /// This with successions that came.
    pub fn grown(&self, came: Vec<Arc<Succession>>) -> Form {
        let mut form = self.clone();
        walked(form.sets.len() as u64);
        form.take(came);
        form
    }

    fn take(&mut self, came: Vec<Arc<Succession>>) {
        // (each once what it names is there)
        let mut by: HashMap<SuccessionId, Vec<Arc<Succession>>> = HashMap::new();
        let mut todo: VecDeque<Arc<Succession>> = std::mem::take(&mut self.waits).into_iter().chain(came).collect();
        while let Some(s) = todo.pop_front() {
            walked(1);
            match s.names.iter().chain(s.to()).find(|n| !self.at.contains_key(*n)) {
                Some(n) => by.entry(*n).or_default().push(s),
                None => {
                    self.add(&s);
                    todo.extend(by.remove(&s.id).into_iter().flatten());
                }
            }
        }
        self.waits = by.into_values().flatten().collect();
    }

    /// Succession `s`, all it names being there: where it lacks a signature it counts for nothing.
    fn add(&mut self, s: &Succession) {
        let of: BTreeSet<Ix> = s.names.iter().filter_map(|n| self.at(n)).collect();
        let puts: Vec<Ix> = s.puts_out.iter().filter_map(|n| self.at(n)).filter(|x| of.contains(x)).collect();
        let Some(first) = of.iter().find(|x| !puts.contains(x)).and_then(|&x| self.sets.get(x)).map(|x| x.base) else { return };
        let lower = matches!(s.gives, Gives::Keys(k) if k.admin.is_none());
        let signed = |x: &KeyedSet| x.keys.and_then(|k| if lower { Some(k.write) } else { k.admin }).is_some_and(|k| s.signed.contains(&k));
        if !of.iter().filter_map(|&x| self.sets.get(x)).all(|x| signed(x) && (!lower || x.base == first)) || s.to().is_some_and(|t| self.at(t).and_then(|t| self.sets.get(t)).is_none_or(|t| t.to.is_some())) {
            return;
        }
        let gives = if let Gives::Keys(k) = s.gives { Some(k) } else { None };
        let admin = |k: Keys| if lower { Keys { admin: self.sets.get(first).and_then(|b| b.keys?.admin), ..k } } else { k };
        let late = s.received.saturating_sub(1);
        let base = if lower { first } else { self.sets.len() };
        let set = KeyedSet { by: Some(s.id), keys: gives.map(admin), lower, of: of.into_iter().collect(), puts, base, to: s.to().and_then(|t| self.at(t)), until: late.min(s.ts.wall_ms().0), late };
        self.put(s.id, set, gives.iter().flat_map(Keys::all));
    }

    fn put(&mut self, id: SuccessionId, set: KeyedSet, gives: impl Iterator<Item = ActorKeyId>) {
        let y = self.sets.len();
        for k in gives.collect::<BTreeSet<_>>() {
            let Some(level) = set.level(&k) else { continue };
            let g = self.with.entry(k).or_insert(Given { level, sets: vec![] });
            g.level = g.level.max(level);
            g.sets.push(y);
        }
        let of: BTreeSet<Ix> = if set.lower { set.of.iter().copied().collect() } else { set.of.iter().filter_map(|&x| self.sets.get(x)).map(|x| x.base).collect() };
        for x in of {
            if set.lower { &mut self.lower } else { &mut self.whole }.entry(x).or_default().push(y);
        }
        self.at.insert(id, y);
        self.sets.push(set);
    }

    pub fn at(&self, s: &SuccessionId) -> Option<Ix> {
        self.at.get(s).copied()
    }
    pub fn by(&self, x: Ix) -> Option<SuccessionId> {
        self.sets.get(x)?.by
    }
    /// The highest level of a set's own keys that `keys` hold: of a lower one, never admin.
    fn level(&self, x: Ix, keys: &[ActorKeyId]) -> Option<Role> {
        let s = self.sets.get(x)?;
        keys.iter().filter_map(|a| s.level(a)).max()
    }

    /// What replaces set `x` (spec/actors.md §3.1). `hand`: those that hand over among them.
    fn then(&self, x: Ix, hand: bool) -> impl Iterator<Item = Ix> + '_ {
        let ok = move |y: &Ix| hand || self.sets.get(*y).is_some_and(|s| s.to.is_none());
        let of = |m: &'_ HashMap<Ix, Vec<Ix>>, x: Ix| m.get(&x).map(|l| l.iter().copied().filter(ok).collect::<Vec<_>>()).unwrap_or_default();
        let whole = self.sets.get(x).map(|s| of(&self.whole, s.base)).unwrap_or_default();
        if whole.is_empty() { of(&self.lower, x) } else { whole }.into_iter().inspect(|_| walked(1))
    }

    fn goes_to(&self, y: Ix) -> Ix {
        self.sets.get(y).and_then(|s| s.to).unwrap_or(y)
    }

    fn walk(&self, hand: bool, pick: &dyn Fn(Vec<Ix>) -> Vec<Ix>) -> BTreeSet<Ix> {
        let (mut seen, mut out, mut todo) = (vec![false; self.sets.len()], BTreeSet::new(), vec![0]);
        while let Some(x) = todo.pop() {
            if seen.get_mut(x).is_none_or(|s| std::mem::replace(s, true)) {
                continue;
            }
            walked(1);
            let next: Vec<Ix> = self.then(x, hand).collect();
            if next.is_empty() {
                out.insert(x);
            } else {
                todo.extend(pick(next).into_iter().map(|y| self.goes_to(y)));
            }
        }
        out
    }

    /// The ends the picks lead to from the first set: where they lead round alone, as if nobody handed over.
    fn ends(&self, pick: &dyn Fn(Vec<Ix>) -> Vec<Ix>) -> BTreeSet<Ix> {
        let out = self.walk(true, pick);
        if out.is_empty() { self.walk(false, pick) } else { out }
    }

    /// The sets from which a way leads to an end that `ok` holds.
    fn leading(&self, ok: &dyn Fn(Ix) -> bool) -> Vec<bool> {
        let mut from: HashMap<Ix, Vec<Ix>> = HashMap::new();
        let (mut out, mut todo) = (vec![false; self.sets.len()], vec![]);
        for x in 0..self.sets.len() {
            let mut end = true;
            for y in self.then(x, true) {
                end = false;
                from.entry(self.goes_to(y)).or_default().push(x);
            }
            if end && ok(x) {
                todo.push(x);
            }
        }
        while let Some(x) = todo.pop() {
            if let Some(o) = out.get_mut(x) && !std::mem::replace(o, true) {
                todo.extend(from.get(&x).into_iter().flatten());
            }
        }
        out
    }

    /// The line of `x` (spec/actors.md §3.1).
    fn line(&self, x: Ix) -> Vec<bool> {
        let (mut out, mut todo) = (vec![false; self.sets.len()], vec![x]);
        while let Some(x) = todo.pop() {
            if let Some(o) = out.get_mut(x) && !std::mem::replace(o, true) {
                walked(1);
                todo.extend(self.sets.get(x).into_iter().flat_map(KeyedSet::from));
            }
        }
        out
    }

    /// Of sets `of` on `line`, those on the line of no other.
    fn last(&self, line: &[bool], of: BTreeSet<Ix>) -> Vec<Ix> {
        if of.len() < 2 {
            return of.into_iter().collect();
        }
        // (a set comes after all it names)
        let mut before = vec![false; line.len()];
        let mut out = vec![];
        for x in (0..line.len()).rev().filter(|&x| has(line, x)) {
            walked(1);
            let past = has(&before, x);
            let is = of.contains(&x);
            if is && !past {
                out.push(x);
            }
            for o in self.sets.get(x).filter(|_| is || past).into_iter().flat_map(KeyedSet::from) {
                if let Some(b) = before.get_mut(o) {
                    *b = true;
                }
            }
        }
        out
    }

    /// What replaced set `z` on `line`: the lower ones that name it, else, or alone for `whole`, those of its whole one.
    fn next(&self, z: Ix, whole: bool, line: &[bool]) -> Vec<Ix> {
        let Some(base) = self.sets.get(z).map(|s| s.base) else { return vec![] };
        let names = |y: Ix, ok: &dyn Fn(Ix) -> bool| has(line, y) && self.sets.get(y).is_some_and(|s| s.from().any(ok));
        let low: Vec<Ix> = self.lower.get(&z).filter(|_| !whole).into_iter().flatten().copied().filter(|&y| names(y, &|o| o == z)).collect();
        if !low.is_empty() {
            return low;
        }
        self.whole.get(&base).into_iter().flatten().copied().filter(|&y| names(y, &|o| self.sets.get(o).is_some_and(|o| o.base == base))).collect()
    }

    /// What is asked at the end of `line` of a commit signed with `keys` (spec/actors.md §4.2). None: it is by no key of the actor's there.
    fn asked(&self, line: &[bool], keys: &[ActorKeyId], l: Role) -> Option<Vec<Ask>> {
        let mine: BTreeSet<Ix> = keys.iter().filter_map(|k| self.with.get(k)).flat_map(|g| g.sets.iter().copied()).filter(|&x| self.level(x, keys) >= Some(l)).collect();
        walked(1 + mine.len() as u64);
        let own: BTreeSet<Ix> = mine.iter().copied().filter(|&x| has(line, x)).collect();
        let has_one = !own.is_empty();
        let of = if has_one { own } else { self.left(line, mine) };
        let mut out: BTreeSet<Ix> = BTreeSet::new();
        for z in self.last(line, of) {
            let next = self.next(z, l == Role::Admin || self.level(z, keys) == Some(Role::Admin), line);
            if next.is_empty() && has_one {
                return Some(vec![]);
            }
            out.extend(next);
        }
        let ask = |y: Ix| self.sets.get(y).and_then(|s| Some(Ask { by: s.by?, until: if has_one { s.until } else { 0 }, late: if has_one { s.late } else { 0 } }));
        (!out.is_empty()).then(|| out.into_iter().filter_map(ask).collect())
    }

    /// The sets on `line` that those of `from` came of, whatever was put out.
    fn left(&self, line: &[bool], from: BTreeSet<Ix>) -> BTreeSet<Ix> {
        let (mut seen, mut out, mut todo) = (BTreeSet::new(), BTreeSet::new(), from.into_iter().collect::<Vec<_>>());
        while let Some(x) = todo.pop() {
            if !seen.insert(x) {
                continue;
            }
            walked(1);
            if has(line, x) {
                out.insert(x);
            }
            todo.extend(self.sets.get(x).into_iter().flat_map(|s| s.of.iter().copied()));
        }
        out
    }
}

fn has(l: &[bool], x: Ix) -> bool {
    l.get(x) == Some(&true)
}

/// How a set of keys stands at a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stand {
    Current,
    /// On the line of what is current here.
    Replaced,
    /// On none.
    Astray,
}

/// An actor's sets, and the ends this node comes to.
#[derive(Debug)]
pub(super) struct Unit {
    pub form: Arc<Form>,
    /// Each with its line.
    ends: Vec<(Ix, Vec<bool>)>,
    /// All there are.
    pub all: BTreeSet<Ix>,
    asks: Mutex<HashMap<(ActorKeyId, Role), Auth>>,
}

impl Unit {
    /// `trusted`: the successions it went by. `out`: those made by one who is out.
    pub fn new(form: Arc<Form>, trusted: impl Fn(&SuccessionId) -> bool, out: impl Fn(&SuccessionId) -> bool) -> Unit {
        let all = form.ends(&|l| l);
        let ends = if all.len() < 2 && form.sets.iter().all(|s| s.to.is_none()) {
            all.clone()
        } else {
            let by_in = |x: Ix| form.by(x).is_none_or(|s| !out(&s));
            let is_in = form.leading(&|e| by_in(e) && form.sets.get(e).is_some_and(|s| by_in(s.base)));
            let some = |l: Vec<Ix>, ok: &dyn Fn(Ix) -> bool| {
                let k: Vec<Ix> = l.iter().copied().filter(|&y| ok(y)).collect();
                if k.is_empty() { l } else { k }
            };
            form.ends(&|l| some(some(l, &|y| has(&is_in, form.goes_to(y))), &|y| form.by(y).is_some_and(|s| trusted(&s))))
        };
        // (one it is left at as its picks lead round is an end to it)
        let all = all.union(&ends).copied().collect();
        let ends = ends.into_iter().map(|e| (e, form.line(e))).collect();
        Unit { form, ends, all, asks: Mutex::default() }
    }

    /// Whether `x` is on a line this node goes by.
    pub fn has(&self, x: Ix) -> bool {
        self.ends.iter().any(|e| has(&e.1, x))
    }
    pub fn is_current(&self, x: Ix) -> bool {
        self.ends.iter().any(|e| e.0 == x)
    }
    /// Whether it comes to the same as `o` over the same sets.
    pub fn same(&self, o: &Unit) -> bool {
        self.ends.iter().map(|e| e.0).eq(o.ends.iter().map(|e| e.0))
    }
    pub fn goes_by(&self) -> impl Iterator<Item = SuccessionId> + '_ {
        (0..self.form.sets.len()).filter(|&x| self.has(x)).filter_map(|x| self.form.by(x))
    }
    pub fn line_of(&self, s: &SuccessionId) -> Vec<SuccessionId> {
        let line = self.form.at(s).map(|x| self.form.line(x)).unwrap_or_default();
        line.iter().enumerate().filter(|x| *x.1).filter_map(|x| self.form.by(x.0)).collect()
    }
    /// The ends, by name; `all`: also those it does not come to.
    pub fn ends(&self, f: &ActorId, all: bool) -> Vec<(SuccessionId, Keys)> {
        let of = |x: Ix| Some((self.form.by(x).unwrap_or_else(|| SuccessionId::first(f)), self.form.sets.get(x)?.keys?));
        if all { self.all.iter().copied().filter_map(of).collect() } else { self.ends.iter().filter_map(|e| of(e.0)).collect() }
    }

    /// Whose a commit signed with `keys` is at level `l`.
    pub fn auth(&self, keys: &[ActorKeyId], l: Role, rivals: Rivals) -> Auth {
        let l = l.max(Role::Read);
        let work = || Auth::at(self.ends.iter().map(|e| self.form.asked(&e.1, keys, l)).collect(), rivals == Rivals::Any);
        match keys {
            [k] if rivals == Rivals::Own => {
                if let Some(a) = self.asks.lock().ok().and_then(|m| m.get(&(*k, l)).cloned()) {
                    return a;
                }
                let a = work();
                if let Ok(mut m) = self.asks.lock() {
                    m.insert((*k, l), a.clone());
                }
                a
            }
            _ => work(),
        }
    }

    /// How each set with keys stands for the keys of each level, admin first.
    pub fn stands(&self, f: &ActorId) -> Vec<(SuccessionId, Keys, [Stand; 3])> {
        let form = &self.form;
        let ends: BTreeSet<Ix> = self.ends.iter().map(|e| e.0).collect();
        let bases: BTreeSet<Ix> = ends.iter().filter_map(|&e| form.sets.get(e)).map(|s| s.base).collect();
        // (all that what is current came of, put out or not, and what else went with that or was handed over)
        let mut past = vec![false; form.sets.len()];
        let mut todo: Vec<Ix> = ends.iter().copied().collect();
        while let Some(x) = todo.pop() {
            if let Some(p) = past.get_mut(x) && !std::mem::replace(p, true) {
                todo.extend(form.sets.get(x).into_iter().flat_map(|s| s.of.iter().copied()));
            }
        }
        let gone = |x: Ix, s: &KeyedSet| has(&past, x) || form.whole.get(&s.base).into_iter().chain(form.lower.get(&x)).flatten().any(|&y| has(&past, form.goes_to(y)));
        let one = |(x, s): (Ix, &KeyedSet)| {
            let at = |current: bool| if current { Stand::Current } else if gone(x, s) { Stand::Replaced } else { Stand::Astray };
            let low = at(ends.contains(&x));
            Some((s.by.unwrap_or_else(|| SuccessionId::first(f)), s.keys?, [at(bases.contains(&s.base)), low, low]))
        };
        form.sets.iter().enumerate().filter_map(one).collect()
    }

    /// The keys by which a commit may read otherwise here than by `was`.
    pub fn moved_since(&self, was: &Unit) -> BTreeSet<ActorKeyId> {
        let of = |k: &ActorKeyId| [Role::Read, Role::Write, Role::Admin].iter().any(|&l| self.auth(&[*k], l, Rivals::Own) != was.auth(&[*k], l, Rivals::Own));
        self.form.with.keys().chain(was.form.with.keys()).copied().collect::<BTreeSet<_>>().into_iter().filter(of).collect()
    }

    /// Per key, what a succession this node goes by may turn of what it signed: that asked about it, and until when that came.
    pub fn taken(&self) -> BTreeMap<ActorKeyId, Vec<Ask>> {
        let mut out: BTreeMap<ActorKeyId, Vec<Ask>> = BTreeMap::new();
        for k in self.form.with.keys() {
            let all: BTreeSet<Ask> = [Role::Read, Role::Write, Role::Admin].iter().flat_map(|&l| self.auth(&[*k], l, Rivals::Own).asked().collect::<Vec<_>>()).filter(|a| a.late > 0).collect();
            if !all.is_empty() {
                out.insert(*k, all.into_iter().collect());
            }
        }
        out
    }
}
