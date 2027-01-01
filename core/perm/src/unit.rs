//! An actor's sets of keys as its successions give them (`Form`), and the ends of them a node comes to (`Unit`): spec/actors.md §2 to
//! §4.2.
//!
//! Invariant: a set is named by the succession that gave it, never known by its keys: they are public, and who held one that was replaced
//! can give an honest one's again.

use crate::actors::{Gives, Keys, Rivals, Succession};
use crate::auth::{Ask, Auth};
use crate::count::walked;
use osis_base::{ActorId, ActingKeyId, Role, SuccessionId};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};

/// A set, by its place in `Form::sets`: after each that its succession names.
pub(super) type Ix = usize;

/// A set of keys, or one that hands over.
#[derive(Clone, Debug)]
pub(super) struct KeyedSet {
    /// None: the first.
    pub by: Option<SuccessionId>,
    /// With the admin key of the admin set it is of. None: a closing one, or one that hands over.
    pub keys: Option<Keys>,
    pub write: bool,
    /// The sets it names, those of them it puts out, the admin set it is of, and the one it hands over to.
    pub of: Vec<Ix>,
    puts: Vec<Ix>,
    pub base: Ix,
    pub to: Option<Ix>,
    /// The last ms by which what came was in time for it, and by which it came before it.
    until: u64,
    late: u64,
}

impl KeyedSet {
    /// The highest level `k` is of among the keys that came with it: of a write set, never admin.
    fn level(&self, k: &ActingKeyId) -> Option<Role> {
        let keys = self.keys?;
        Keys { admin: keys.admin.filter(|_| !self.write), ..keys }.level(k)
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
    pub with: HashMap<ActingKeyId, Given>,
    /// Per admin set, the admin successions and those handing over that name a set of it; per set, the write successions that name it.
    admin: HashMap<Ix, Vec<Ix>>,
    write: HashMap<Ix, Vec<Ix>>,
    /// Per admin set, those of it, itself among them.
    sets_of: HashMap<Ix, Vec<Ix>>,
    /// Those that name what is not held.
    waits: Vec<Arc<Succession>>,
}

impl Form {
    pub fn new(f: &ActorId, first: Keys, held: Vec<Arc<Succession>>) -> Form {
        let mut form = Form { sets: vec![], at: HashMap::new(), with: HashMap::new(), admin: HashMap::new(), write: HashMap::new(), sets_of: HashMap::new(), waits: vec![] };
        form.put(SuccessionId::first(f), KeyedSet { by: None, keys: Some(first), write: false, of: vec![], puts: vec![], base: 0, to: None, until: 0, late: 0 }, first.all());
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
        let write = matches!(s.gives, Gives::Keys(k) if k.admin.is_none());
        let signed = |x: &KeyedSet| x.keys.and_then(|k| if write { Some(k.write) } else { k.admin }).is_some_and(|k| s.signed.contains(&k));
        if !of.iter().filter_map(|&x| self.sets.get(x)).all(|x| signed(x) && (!write || x.base == first)) || s.to().is_some_and(|t| self.at(t).and_then(|t| self.sets.get(t)).is_none_or(|t| t.to.is_some())) {
            return;
        }
        let gives = if let Gives::Keys(k) = s.gives { Some(k) } else { None };
        let admin = |k: Keys| if write { Keys { admin: self.sets.get(first).and_then(|b| b.keys?.admin), ..k } } else { k };
        let late = s.received.saturating_sub(1);
        let base = if write { first } else { self.sets.len() };
        let set = KeyedSet { by: Some(s.id), keys: gives.map(admin), write, of: of.into_iter().collect(), puts, base, to: s.to().and_then(|t| self.at(t)), until: late.min(s.ts.wall_ms().0), late };
        self.put(s.id, set, gives.iter().flat_map(Keys::all));
    }

    fn put(&mut self, id: SuccessionId, set: KeyedSet, gives: impl Iterator<Item = ActingKeyId>) {
        let y = self.sets.len();
        for k in gives.collect::<BTreeSet<_>>() {
            let Some(level) = set.level(&k) else { continue };
            let g = self.with.entry(k).or_insert(Given { level, sets: vec![] });
            g.level = g.level.max(level);
            g.sets.push(y);
        }
        let of: BTreeSet<Ix> = if set.write { set.of.iter().copied().collect() } else { set.of.iter().filter_map(|&x| self.sets.get(x)).map(|x| x.base).collect() };
        for x in of {
            if set.write { &mut self.write } else { &mut self.admin }.entry(x).or_default().push(y);
        }
        self.sets_of.entry(set.base).or_default().push(y);
        self.at.insert(id, y);
        self.sets.push(set);
    }

    pub fn at(&self, s: &SuccessionId) -> Option<Ix> {
        self.at.get(s).copied()
    }
    pub fn by(&self, x: Ix) -> Option<SuccessionId> {
        self.sets.get(x)?.by
    }
    /// The highest level of a set's own keys that `keys` hold: of a write set, never admin.
    fn level(&self, x: Ix, keys: &[ActingKeyId]) -> Option<Role> {
        let s = self.sets.get(x)?;
        keys.iter().filter_map(|a| s.level(a)).max()
    }

    /// The keys that came with set `x`.
    fn keys_with(&self, x: Ix) -> impl Iterator<Item = ActingKeyId> + '_ {
        let s = self.sets.get(x);
        s.and_then(|s| s.keys).iter().flat_map(Keys::all).filter(|k| s.is_some_and(|s| s.level(k).is_some())).collect::<BTreeSet<_>>().into_iter()
    }
    /// The admin sets that admin succession `y` replaces.
    fn bases(&self, y: Ix) -> BTreeSet<Ix> {
        self.sets.get(y).filter(|s| !s.write).into_iter().flat_map(|s| &s.of).filter_map(|&x| self.sets.get(x)).map(|s| s.base).collect()
    }
    /// The sets of admin set `b`, itself among them.
    fn of_base(&self, b: Ix) -> impl Iterator<Item = Ix> + '_ {
        self.sets_of.get(&b).into_iter().flatten().copied()
    }
    /// Those that `y` replaces.
    fn replaces(&self, y: Ix) -> Vec<Ix> {
        match self.sets.get(y) {
            Some(s) if s.write => s.of.clone(),
            _ => self.bases(y).into_iter().flat_map(|b| self.of_base(b)).collect(),
        }
    }
    /// Those that name set `x`.
    fn came_of(&self, x: Ix) -> impl Iterator<Item = Ix> + '_ {
        let base = self.sets.get(x).map_or(x, |s| s.base);
        let all = self.write.get(&x).into_iter().flatten().chain(self.admin.get(&base).into_iter().flatten().filter(move |y| self.sets.get(**y).is_some_and(|s| s.of.contains(&x))));
        all.copied()
    }

    /// What replaces set `x` (spec/actors.md §3.1). `hand`: those that hand over among them.
    fn then(&self, x: Ix, hand: bool) -> impl Iterator<Item = Ix> + '_ {
        let ok = move |y: &Ix| hand || self.sets.get(*y).is_some_and(|s| s.to.is_none());
        let of = |m: &'_ HashMap<Ix, Vec<Ix>>, x: Ix| m.get(&x).map(|l| l.iter().copied().filter(ok).collect::<Vec<_>>()).unwrap_or_default();
        let admin = self.sets.get(x).map(|s| of(&self.admin, s.base)).unwrap_or_default();
        if admin.is_empty() { of(&self.write, x) } else { admin }.into_iter().inspect(|_| walked(1))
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

    /// The lines of `of` (spec/actors.md §3.1), as one.
    fn line(&self, of: impl IntoIterator<Item = Ix>) -> Line {
        let (mut out, mut todo) = (HashSet::new(), of.into_iter().collect::<Vec<_>>());
        while let Some(x) = todo.pop() {
            if out.insert(x) {
                walked(1);
                todo.extend(self.sets.get(x).into_iter().flat_map(KeyedSet::from));
            }
        }
        out
    }

    /// Of sets `of` on `line`, those on the line of no other.
    fn last(&self, line: &Line, of: BTreeSet<Ix>) -> Vec<Ix> {
        let Some(&first) = of.first().filter(|_| of.len() > 1) else { return of.into_iter().collect() };
        // (a set comes after all it names)
        let mut on: Vec<Ix> = line.iter().copied().filter(|x| *x >= first).collect();
        on.sort_unstable();
        let (mut before, mut out) = (HashSet::new(), vec![]);
        for x in on.into_iter().rev() {
            walked(1);
            let past = before.contains(&x);
            let is = of.contains(&x);
            if is && !past {
                out.push(x);
            }
            before.extend(self.sets.get(x).filter(|_| is || past).into_iter().flat_map(KeyedSet::from));
        }
        out
    }

    /// What replaced set `z` on `line`: the write successions that name it, else, or alone for `admin`, those of its admin set.
    fn next(&self, z: Ix, admin: bool, line: &Line) -> Vec<Ix> {
        let Some(base) = self.sets.get(z).map(|s| s.base) else { return vec![] };
        // (from whichever is less)
        let of = |all: Option<&Vec<Ix>>| -> Vec<Ix> {
            let Some(all) = all else { return vec![] };
            if all.len() <= line.len() { return all.iter().copied().filter(|y| line.contains(y)).collect() }
            let mut on: Vec<Ix> = line.iter().copied().filter(|y| all.binary_search(y).is_ok()).collect();
            on.sort_unstable();
            on
        };
        let names = |y: &Ix, ok: &dyn Fn(Ix) -> bool| self.sets.get(*y).is_some_and(|s| s.from().any(ok));
        let write: Vec<Ix> = of(self.write.get(&z).filter(|_| !admin)).into_iter().filter(|y| names(y, &|o| o == z)).collect();
        if !write.is_empty() {
            return write;
        }
        of(self.admin.get(&base)).into_iter().filter(|y| names(y, &|o| self.sets.get(o).is_some_and(|o| o.base == base))).collect()
    }

    /// The sets that have one of `keys` at level `l`.
    fn of_keys(&self, keys: &[ActingKeyId], l: Role) -> BTreeSet<Ix> {
        keys.iter().filter_map(|k| self.with.get(k)).flat_map(|g| g.sets.iter().copied()).filter(|&x| self.level(x, keys) >= Some(l)).collect()
    }

    /// What is asked at the end of `line` of a commit signed with `keys`, which `own` on it have (spec/actors.md §4.2).
    fn asked(&self, line: &Line, own: BTreeSet<Ix>, keys: &[ActingKeyId], l: Role) -> Vec<Ask> {
        let mut out: BTreeSet<Ix> = BTreeSet::new();
        for z in self.last(line, own) {
            let next = self.next(z, l == Role::Admin || self.level(z, keys) == Some(Role::Admin), line);
            if next.is_empty() {
                return vec![];
            }
            out.extend(next);
        }
        out.into_iter().filter_map(|y| self.sets.get(y)).filter_map(|s| Some(Ask { by: s.by?, until: s.until, late: s.late })).collect()
    }

    /// The same where sets of `keys` came of `past`, none of them on `line`: only words count. None: it is by no key of the actor's there.
    fn asked_beside(&self, line: &Line, past: &Line, l: Role) -> Option<Vec<SuccessionId>> {
        let (few, many) = if line.len() < past.len() { (line, past) } else { (past, line) };
        let left = few.iter().copied().filter(|x| many.contains(x)).collect();
        let next: BTreeSet<Ix> = self.last(line, left).into_iter().flat_map(|z| self.next(z, l == Role::Admin, line)).collect();
        walked(next.len() as u64);
        (!next.is_empty()).then(|| next.into_iter().filter_map(|y| self.by(y)).collect())
    }

    /// `from` and the sets they came of, whatever was put out.
    fn past(&self, from: impl IntoIterator<Item = Ix>) -> Line {
        let (mut out, mut todo) = (HashSet::new(), from.into_iter().collect::<Vec<_>>());
        while let Some(x) = todo.pop() {
            if out.insert(x) {
                walked(1);
                todo.extend(self.sets.get(x).into_iter().flat_map(|s| s.of.iter().copied()));
            }
        }
        out
    }
}

/// Sets, by their places.
type Line = HashSet<Ix>;

/// How a set of keys stands at a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stand {
    Current,
    /// Of an end this node does not come to.
    Astray,
    /// Of no end.
    Replaced,
}

/// Sets, and whether it is asked at admin.
type CameOf = (BTreeSet<Ix>, bool);

/// What is asked of a commit at the ends on whose lines it has no key: words alone. It goes by the sets that those of its keys came of, so all
/// whose keys came of the same share it, or n rivals would cost n² to hold; each end's is worked out where it is asked about.
#[derive(Debug)]
pub(super) struct Beside {
    form: Arc<Form>,
    lines: Arc<Vec<Line>>,
    past: Line,
    level: Role,
    at: Vec<OnceLock<Option<Vec<SuccessionId>>>>,
}

impl Beside {
    /// At each end but those of places `but`, ascending: the successions words against which are asked for. None: it is by nobody there.
    pub fn but<'a>(&'a self, but: &'a [usize]) -> impl Iterator<Item = Option<&'a Vec<SuccessionId>>> {
        let of = self.at.iter().zip(self.lines.iter()).enumerate().filter(|(i, _)| but.binary_search(i).is_err());
        of.map(|(_, (at, line))| at.get_or_init(|| self.form.asked_beside(line, &self.past, self.level)).as_ref())
    }
}

/// An actor's sets, and the ends this node comes to.
#[derive(Debug)]
pub(super) struct Unit {
    pub form: Arc<Form>,
    ends: BTreeSet<Ix>,
    /// All there are.
    pub all: BTreeSet<Ix>,
    /// Those on the lines of `ends`, and each line where something is asked of it.
    on: Line,
    lines: OnceLock<Arc<Vec<Line>>>,
    asks: Mutex<HashMap<(ActingKeyId, Role), Auth>>,
    /// By the sets that what is asked came of, at admin or not.
    beside: Mutex<HashMap<CameOf, Arc<Beside>>>,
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
            form.ends(&|l| some(some(l, &|y| is_in.get(form.goes_to(y)) == Some(&true)), &|y| form.by(y).is_some_and(|s| trusted(&s))))
        };
        // (one it is left at as its picks lead round is an end to it)
        let all = all.union(&ends).copied().collect();
        let on = form.line(ends.iter().copied());
        Unit { form, ends, all, on, lines: OnceLock::new(), asks: Mutex::default(), beside: Mutex::default() }
    }

    /// Whether `x` is on a line this node goes by.
    pub fn has(&self, x: Ix) -> bool {
        self.on.contains(&x)
    }
    pub fn is_current(&self, x: Ix) -> bool {
        self.ends.contains(&x)
    }
    /// Whether it comes to the same as `o` over the same sets.
    pub fn same(&self, o: &Unit) -> bool {
        self.ends == o.ends
    }
    pub fn goes_by(&self) -> impl Iterator<Item = SuccessionId> + '_ {
        self.on.iter().filter_map(|&x| self.form.by(x))
    }
    pub fn line_of(&self, s: &SuccessionId) -> Vec<SuccessionId> {
        self.form.line(self.form.at(s)).into_iter().filter_map(|x| self.form.by(x)).collect()
    }
    /// The ends, by name; `all`: also those it does not come to.
    pub fn ends(&self, f: &ActorId, all: bool) -> Vec<(SuccessionId, Keys)> {
        let of = |x: Ix| Some((self.form.by(x).unwrap_or_else(|| SuccessionId::first(f)), self.form.sets.get(x)?.keys?));
        if all { &self.all } else { &self.ends }.iter().copied().filter_map(of).collect()
    }

    /// Whose a commit signed with `keys` is at level `l`.
    pub fn auth(&self, keys: &[ActingKeyId], l: Role, rivals: Rivals) -> Auth {
        let l = l.max(Role::Read);
        match keys {
            [k] if rivals == Rivals::Own => {
                if let Some(a) = self.asks.lock().ok().and_then(|m| m.get(&(*k, l)).cloned()) {
                    return a;
                }
                let a = self.work_out(keys, l, rivals);
                if let Ok(mut m) = self.asks.lock() {
                    m.insert((*k, l), a.clone());
                }
                a
            }
            _ => self.work_out(keys, l, rivals),
        }
    }

    fn work_out(&self, keys: &[ActingKeyId], l: Role, rivals: Rivals) -> Auth {
        let lines = self.lines.get_or_init(|| Arc::new(self.ends.iter().map(|&e| self.form.line([e])).collect()));
        let mine = self.form.of_keys(keys, l);
        walked(1 + mine.len() as u64);
        if mine.is_empty() {
            return Auth::default();
        }
        let (mut own, mut at): (BTreeSet<Ask>, Vec<usize>) = Default::default();
        let mut each = vec![];
        for (i, line) in lines.iter().enumerate() {
            let here: BTreeSet<Ix> = mine.iter().copied().filter(|x| line.contains(x)).collect();
            if !here.is_empty() {
                at.push(i);
                let asks = self.form.asked(line, here, keys, l);
                if rivals == Rivals::Any { each.push(Some(asks)) } else { own.extend(asks) }
            }
        }
        let of = || mine.iter().filter_map(|&x| self.form.sets.get(x)).flat_map(|s| s.of.iter().copied()).collect();
        let beside = (at.len() < lines.len()).then(|| (at, self.beside(of(), l, lines)));
        if rivals == Rivals::Any {
            let words = |l: &Vec<SuccessionId>| l.iter().map(|&by| Ask { by, until: 0, late: 0 }).collect();
            each.extend(beside.iter().flat_map(|(at, b)| b.but(at)).map(|x| x.map(words)));
            return Auth::One(each);
        }
        Auth::All { own: own.into_iter().collect(), beside }
    }

    fn beside(&self, of: BTreeSet<Ix>, l: Role, lines: &Arc<Vec<Line>>) -> Arc<Beside> {
        let make = |of: &BTreeSet<Ix>| Arc::new(Beside { form: self.form.clone(), lines: lines.clone(), past: self.form.past(of.iter().copied()), level: l, at: lines.iter().map(|_| OnceLock::new()).collect() });
        match self.beside.lock() {
            Ok(mut m) => m.entry((of, l == Role::Admin)).or_insert_with_key(|k| make(&k.0)).clone(),
            Err(_) => make(&of),
        }
    }

    /// How each set with keys stands for the keys of each level, admin first.
    pub fn stands(&self, f: &ActorId) -> Vec<(SuccessionId, Keys, [Stand; 3])> {
        let form = &self.form;
        let own = self.ends.clone();
        let bases = |l: &BTreeSet<Ix>| l.iter().filter_map(|&e| form.sets.get(e)).map(|s| s.base).collect::<BTreeSet<Ix>>();
        let (own_bases, all_bases) = (bases(&own), bases(&self.all));
        let at = |x: Ix, own: &BTreeSet<Ix>, all: &BTreeSet<Ix>| if own.contains(&x) { Stand::Current } else if all.contains(&x) { Stand::Astray } else { Stand::Replaced };
        let one = |(x, s): (Ix, &KeyedSet)| {
            let own_keys = at(x, &own, &self.all);
            Some((s.by.unwrap_or_else(|| SuccessionId::first(f)), s.keys?, [at(s.base, &own_bases, &all_bases), own_keys, own_keys]))
        };
        form.sets.iter().enumerate().filter_map(one).collect()
    }

    /// The keys by which a commit may read otherwise here than by `was`, over the sets of which this may have more: after which ms what came,
    /// signed with that alone, does. `worded`: whether somebody speaks against a succession anywhere.
    ///
    /// Told by the sets that came on a line or left all, and not by asking of each key: n rivals ask n things of each of n keys.
    pub fn moved_since(&self, was: &Unit, worded: &dyn Fn(&SuccessionId) -> bool) -> BTreeMap<ActingKeyId, u64> {
        let form = &self.form;
        let mut out: BTreeMap<ActingKeyId, u64> = BTreeMap::new();
        let mut tell = |x: Ix, from: u64| {
            for k in form.keys_with(x) {
                out.entry(k).and_modify(|f| *f = from.min(*f)).or_insert(from);
            }
        };
        let moved: BTreeSet<Ix> = self.on.symmetric_difference(&was.on).copied().chain(self.ends.symmetric_difference(&was.ends).copied()).collect();
        // what they replace: what came by a key of that in time for all that did counts as it did
        let until = |y: Ix| form.sets.get(y).map_or(0, |s| if s.by.is_some_and(|s| worded(&s)) { 0 } else { s.until });
        let on = |y: &Ix| self.on.contains(y) || was.on.contains(y);
        let least = |of: Option<&Vec<Ix>>| of.into_iter().flatten().filter(|y| on(y)).map(|&y| until(y)).min().unwrap_or(u64::MAX - 1);
        let bases: BTreeMap<Ix, u64> = moved.iter().flat_map(|&y| form.bases(y)).collect::<BTreeSet<_>>().into_iter().map(|b| (b, least(form.admin.get(&b)))).collect();
        let named: BTreeSet<Ix> = moved.iter().flat_map(|&y| form.replaces(y)).collect();
        for &x in &named {
            let by_admin = form.sets.get(x).and_then(|s| bases.get(&s.base)).copied().unwrap_or(0);
            tell(x, by_admin.min(least(form.write.get(&x))));
        }
        // and what came of that, beside them: by words alone. (One new to this, and on no line, may have made what now could have applied)
        let mut seen = HashSet::new();
        let mut todo: Vec<Ix> = named.iter().flat_map(|x| form.came_of(*x)).chain(moved).chain(was.form.sets.len()..form.sets.len()).collect();
        while let Some(x) = todo.pop() {
            if seen.insert(x) {
                walked(1);
                tell(x, 0);
                todo.extend(form.came_of(x));
            }
        }
        out
    }

    /// Per key on a line gone by, the ms after which and by which came what it signed that one of `of` may take by its date (all: that
    /// it may turn, answered).
    pub fn late(&self, of: impl IntoIterator<Item = Ix>, all: bool) -> Vec<(ActingKeyId, u64, u64)> {
        let mut sets: BTreeMap<Ix, (u64, u64)> = BTreeMap::new();
        let mut bases: BTreeMap<Ix, (u64, u64)> = BTreeMap::new();
        let join = |m: &mut BTreeMap<Ix, (u64, u64)>, x: Ix, t: (u64, u64)| _ = m.entry(x).and_modify(|h| *h = (h.0.min(t.0), h.1.max(t.1))).or_insert(t);
        for (y, s) in of.into_iter().filter(|y| self.has(*y)).filter_map(|y| Some((y, self.form.sets.get(y)?))) {
            walked(1);
            let t = (if all { 0 } else { s.until }, s.late);
            if t.0 >= t.1 {
                continue;
            }
            if s.write { s.of.iter().for_each(|&x| join(&mut sets, x, t)) } else { self.form.bases(y).into_iter().for_each(|b| join(&mut bases, b, t)) }
        }
        for (b, t) in bases {
            self.form.of_base(b).for_each(|x| join(&mut sets, x, t));
        }
        let mut out: BTreeMap<ActingKeyId, (u64, u64)> = BTreeMap::new();
        for (x, t) in sets.into_iter().filter(|x| self.has(x.0)) {
            for k in self.form.keys_with(x) {
                out.entry(k).and_modify(|h| *h = (h.0.min(t.0), h.1.max(t.1))).or_insert(t);
            }
        }
        out.into_iter().map(|(k, t)| (k, t.0, t.1)).collect()
    }
}
