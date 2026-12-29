//! A world of actors, things and commits, what a node holds of it, and how it reads that: worked out from nothing each
//! time, straight from the text. Whose a commit is: spec/actors.md §2 to §5. What stands: spec/validity.md §1. Content: §2.

use crate::case::{Case, Cut, Part, Settled, Way};
use crate::Role;
use std::collections::{BTreeMap, BTreeSet};

pub type Id = usize;
pub type Set = BTreeSet<Id>;
/// The public: a fixed actor whose keys everybody has (spec/actors.md §1).
pub const PUBLIC: Tid = 0;
/// The name of an actor's first set.
pub const FIRST: Id = Id::MAX;
/// An actor or a thing.
pub type Tid = u32;
pub type KeyId = u32;

/// The keys of a set: admin's (none in what a lower succession gives), write's and read's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Keys(pub Option<KeyId>, pub KeyId, pub KeyId);

impl Keys {
    fn level(&self, k: KeyId) -> Role {
        if self.0 == Some(k) { Role::Admin } else if self.1 == k { Role::Write } else if self.2 == k { Role::Read } else { Role::None }
    }
    fn best(&self, ks: &BTreeSet<KeyId>) -> Role {
        ks.iter().map(|&k| self.level(k)).max().unwrap_or(Role::None)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    /// On (actor, the commit's thing): a role (None: a revoke), whether it carries the flag, and its list.
    Grant { actor: Tid, role: Role, flag: bool, list: Option<Set> },
    Content { needs: Role },
    Purge,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Of one thing.
    On { on: Tid, parts: Vec<Piece>, names: Set, against: Set },
    /// A succession of its author: the keys it gives (none: closing), a lower one no admin key, and the sets it names, by the
    /// successions that gave them or `FIRST`.
    Next(Option<Keys>, Set),
}

#[derive(Clone, Debug)]
pub struct Commit {
    pub author: Tid,
    pub keys: BTreeSet<KeyId>,
    pub ts: u64,
    pub kind: Kind,
}

/// Commits by number: a later one has a greater ID, and names only earlier ones.
#[derive(Clone, Debug, Default)]
pub struct World {
    pub actors: BTreeMap<Tid, Keys>,
    /// Each thing's mint admin.
    pub things: BTreeMap<Tid, Tid>,
    pub commits: Vec<Commit>,
    /// Of the sets a succession names, those it puts out; and of one that hands over, the set it names in place of keys.
    pub puts: BTreeMap<Id, Set>,
    pub to: BTreeMap<Id, Id>,
    pub off: Off,
}

/// Controls: a rule left out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Off {
    /// The public lowers its own grants as any actor does.
    pub public: bool,
    /// One that hands over is passed over where some way on from the set it names leads back.
    pub round: bool,
    /// Of a lower set that ends a line only who made that is asked to be in.
    pub base: bool,
    /// Of rivals those a node went by first are as any.
    pub first: bool,
    /// What came in time counts for good.
    pub answers: bool,
    /// Whoever could do the like answers a succession.
    pub anyone: bool,
    /// An answer ends the question of what is hidden, whatever that would say of who gave it.
    pub camps: bool,
}

/// What a node holds, when each came, and what it goes by.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub held: BTreeMap<Id, u64>,
    /// The takings trusted (commit, part), and the successions.
    pub trust: BTreeSet<(Id, usize)>,
    pub keys: Set,
    /// Rivals left out, as who made the last of their lines is out.
    pub out: Set,
    /// Successions of another side of a fork behind their actor: passed over.
    pub aside: Set,
    /// Commits read as authored.
    pub taken: Set,
}

/// (ts, author, commit), and a point before all of a ts.
type Key = (u64, Tid, usize);

/// A set of an actor's keys, or one that hands over.
#[derive(Clone, Debug)]
struct KeyedSet {
    by: Option<Id>,
    keys: Option<Keys>,
    lower: bool,
    of: BTreeSet<usize>,
    /// Those of `of` that it puts out, and the whole set it is of.
    puts: BTreeSet<usize>,
    base: usize,
    to: Option<usize>,
}

/// Where a node comes to several ends of its author's keys: a commit is to pass at each, or at one.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Rivals {
    Own,
    Any,
}

/// What a word is asked for (spec/validity.md §1.7): an act or a purge; other content; or what no vouch speaks for.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Class {
    Asked,
    Kept,
    Listed,
}

/// A commit a word is asked for, and the role that needs.
type Of = (Id, Class, Role);

struct Unit {
    sets: Vec<KeyedSet>,
    /// The ends it comes to, each with all it came of, itself too.
    ends: Vec<(usize, BTreeSet<usize>)>,
    /// The ends there are with those of another side passed over.
    near: BTreeSet<usize>,
    aside: BTreeSet<usize>,
    off: Off,
}

type Pick<'a> = &'a dyn Fn(Vec<usize>) -> Vec<usize>;

impl Unit {
    /// `x` and what it came of; `puts`: also by what was put out.
    fn back(&self, x: usize, puts: bool) -> BTreeSet<usize> {
        let (mut out, mut todo) = (BTreeSet::new(), vec![x]);
        while let Some(x) = todo.pop() {
            if out.insert(x) {
                todo.extend(self.sets[x].of.iter().copied().filter(|y| puts || !self.sets[x].puts.contains(y)));
            }
        }
        out
    }
    /// Of those `on`, what replaced set `x`: the lower ones that name it, else the whole ones that name a set of its base.
    fn next_on(&self, x: usize, whole: bool, on: &BTreeSet<usize>) -> Vec<usize> {
        let of = |lower: bool, ok: &dyn Fn(usize) -> bool| -> Vec<usize> { on.iter().copied().filter(|&y| self.sets[y].lower == lower && self.sets[y].of.iter().any(|&o| !self.sets[y].puts.contains(&o) && ok(o))).collect() };
        let low = if whole { vec![] } else { of(true, &|o| o == x) };
        if low.is_empty() { of(false, &|o| self.sets[o].base == self.sets[x].base) } else { low }
    }
    /// What replaces the keys of `x`: the whole ones that name a set of its base, else the lower ones that name it.
    /// `near`: those of another side are as absent.
    fn then(&self, x: usize, hand: bool, near: bool) -> Vec<usize> {
        let of = |lower: bool, ok: &dyn Fn(usize) -> bool| -> Vec<usize> { (1..self.sets.len()).filter(|&y| !(near && self.aside.contains(&y)) && (hand || self.sets[y].to.is_none()) && self.sets[y].lower == lower && self.sets[y].of.iter().any(|&o| ok(o))).collect() };
        let whole = of(false, &|o| self.sets[o].base == self.sets[x].base);
        if whole.is_empty() { of(true, &|o| o == x) } else { whole }
    }
    fn walk(&self, x: usize, hand: bool, near: bool, pick: Pick) -> BTreeSet<usize> {
        let (mut seen, mut out, mut todo) = (BTreeSet::new(), BTreeSet::new(), vec![x]);
        while let Some(x) = todo.pop() {
            if !seen.insert(x) {
                continue;
            }
            let mut next = self.then(x, hand, near);
            if self.off.round {
                next.retain(|&y| self.sets[y].to.is_none_or(|t| !self.reaches(t, x)));
            }
            if next.is_empty() {
                out.insert(x);
            }
            todo.extend(pick(next).into_iter().map(|y| self.sets[y].to.unwrap_or(y)));
        }
        out
    }
    fn reaches(&self, t: usize, x: usize) -> bool {
        let (mut seen, mut todo) = (BTreeSet::new(), vec![t]);
        while let Some(t) = todo.pop() {
            if seen.insert(t) {
                todo.extend(self.then(t, true, false).into_iter().map(|y| self.sets[y].to.unwrap_or(y)));
            }
        }
        seen.contains(&x)
    }
    /// All ends there are, and those it comes to: one it is left at as its picks lead round is an end to it.
    fn all(&self) -> BTreeSet<usize> {
        self.tips(false, &|l| l).into_iter().chain(self.ends.iter().map(|e| e.0)).collect()
    }
    /// The ends that the picks lead to from the first set: where they lead round alone, as if none handed over.
    fn tips(&self, near: bool, pick: Pick) -> BTreeSet<usize> {
        let out = self.walk(0, true, near, pick);
        if out.is_empty() { self.walk(0, false, near, pick) } else { out }
    }
}

/// What asks for a word: a part, or a commit's own words (`None`).
type Who = (Id, Option<usize>);

/// An act, a word or a step of whose a commit is, as `Case` numbers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Node {
    /// What a part gives, as an admin's or, where the flag is set, as a may-grant grant; and what it takes.
    Gives(Id, usize),
    As(Id, usize, bool),
    Takes(Id, usize),
    /// What a leave takes of its author's own that needed this role, as a lowering: where the grant still gave it.
    Ends(Id, usize, Role),
    /// What succession s hides on a thing by its date alone, of what needed this of its actor's grant there.
    Hides(Id, Tid, Need),
    /// That succession s is answered on a thing, for what needs this role of a word: what came in time counts no more for that.
    Answers(Id, Tid, Role),
    /// Commit w's word, as a list of its lowerings' or its own.
    Word(Id, bool, Of),
    /// Commit x is its author's at the level, by what that needs of the grant; and at one end of its keys.
    Pass(Id, Role, Need),
    At(Id, usize, Role, Need),
    /// W's word that x is its author's at the level, where a date takes x by the need (and what x needs of another's role).
    Own(Id, Id, Role, Need, Option<Role>),
    /// A part of content has the role by its author's grant, and is its author's.
    Counts(Id, usize, Role, Rivals),
}

pub struct Read {
    nodes: BTreeMap<Node, usize>,
    pub case: Case,
    pub s: Settled,
}

impl Read {
    fn up(&self, n: Node) -> bool {
        self.nodes.get(&n).is_some_and(|&i| self.s.stands[i])
    }
    /// The takings among `l`.
    pub fn takings_of(&self, l: &[usize]) -> BTreeSet<(Id, usize)> {
        self.nodes.iter().filter(|x| l.contains(x.1)).filter_map(|(n, _)| taking(*n)).collect()
    }
}

pub struct Model<'a> {
    pub w: &'a World,
    pub v: &'a View,
    units: BTreeMap<Tid, Unit>,
    could: BTreeSet<Who>,
}

impl World {
    pub fn on(&self, c: Id) -> Option<Tid> {
        match self.commits[c].kind {
            Kind::On { on, .. } => Some(on),
            Kind::Next(..) => None,
        }
    }
    pub fn parts(&self, c: Id) -> &[Piece] {
        match &self.commits[c].kind {
            Kind::On { parts, .. } => parts,
            Kind::Next(..) => &[],
        }
    }
    fn key(&self, c: Id) -> Key {
        (self.commits[c].ts, self.commits[c].author, c + 1)
    }
    fn words(&self, c: Id) -> Option<(&Set, &Set)> {
        match &self.commits[c].kind {
            Kind::On { names, against, .. } if !against.is_empty() => Some((names, against)),
            _ => None,
        }
    }
    /// Whether `a` has admin on `t` from the start.
    fn record(&self, a: Tid, t: Tid) -> bool {
        self.things.get(&t) == Some(&a) || a == t && self.actors.contains_key(&t)
    }
    fn grant(&self, (c, p): (Id, usize)) -> Option<(Tid, Role, bool, Option<&Set>)> {
        match self.parts(c).get(p)? {
            Piece::Grant { actor, role, flag, list } => Some((*actor, *role, *flag, list.as_ref())),
            _ => None,
        }
    }
    fn leave(&self, x: (Id, usize)) -> bool {
        self.grant(x).is_some_and(|g| g.0 == self.commits[x.0].author)
    }
    /// A lowering (spec/validity.md §1.1), its author's own grant's among them.
    pub fn takes(&self, x: (Id, usize)) -> bool {
        self.grant(x).is_some_and(|g| g.3.is_some() && (self.leave(x) || g.1 < Role::Admin || !g.2))
    }
    pub fn gives(&self, x: (Id, usize)) -> bool {
        !self.leave(x) && self.grant(x).is_some_and(|g| g.1 > Role::None)
    }
}

/// What a value gives, and up to what with may-grant.
fn value(role: Role, flag: bool) -> (Role, Role) {
    (role, if flag { role } else { Role::None })
}
/// What a record grant gives.
const RECORD: (Role, Role) = (Role::Admin, Role::None);

/// The level at which a commit is to be its author's for what needs role `r`: none is asked for at read.
fn level(r: Role) -> Role {
    r.max(Role::Write)
}

/// In what ways a giving of `role` stands (spec/validity.md §1.3): the need, the level, and whether as a may-grant grant.
fn ways_of(role: Role) -> Vec<(Need, Role, bool)> {
    let flag = (role < Role::Admin).then_some((Need::Flag(role), Role::Write, true));
    std::iter::once((Need::Role(Role::Admin), Role::Admin, false)).chain(flag).collect()
}

/// What an act asks of its author's grant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Need {
    Role(Role),
    /// That it give this role or more with may-grant.
    Flag(Role),
    Above(Role, Role),
}

impl Need {
    fn met(self, (role, flag): (Role, Role)) -> bool {
        match self {
            Need::Role(r) => role >= r,
            Need::Flag(r) => flag >= r,
            Need::Above(r, g) => role > r || flag > g,
        }
    }
}

impl<'a> Model<'a> {
    pub fn new(w: &'a World, v: &'a View) -> Model<'a> {
        let mut m = Model { w, v, units: BTreeMap::new(), could: BTreeSet::new() };
        for (&f, &k) in &w.actors {
            m.units.insert(f, m.unit(f, k));
        }
        m.could = m.could_all();
        m
    }

    // ---- spec/actors.md §2, §3 ----

    /// The sets, each signed by the key of every set it names, and the ends the node comes to.
    fn unit(&self, f: Tid, first: Keys) -> Unit {
        let mut u = Unit { sets: vec![KeyedSet { by: None, keys: Some(first), lower: false, of: BTreeSet::new(), puts: BTreeSet::new(), base: 0, to: None }], ends: vec![], near: BTreeSet::new(), aside: BTreeSet::new(), off: self.w.off };
        // (a name is of an earlier one)
        for &c in self.v.held.keys().filter(|&&c| self.w.commits[c].author == f) {
            let Kind::Next(keys, names) = &self.w.commits[c].kind else { continue };
            let at = |n: Id| u.sets.iter().position(|s| s.to.is_none() && s.by == Some(n).filter(|&n| n != FIRST));
            let to = self.w.to.get(&c).map(|&n| at(n));
            let lower = to.is_none() && keys.is_some_and(|k| k.0.is_none());
            let Some(of) = names.iter().map(|&n| at(n)).collect::<Option<BTreeSet<usize>>>() else { continue };
            let puts: BTreeSet<usize> = self.w.puts.get(&c).into_iter().flatten().filter_map(|&n| at(n)).filter(|x| of.contains(x)).collect();
            let Some(&first) = of.iter().find(|x| !puts.contains(x)) else { continue };
            let signed = |&x: &usize| if lower { u.sets[x].keys.map(|k| k.1) } else { u.sets[u.sets[x].base].keys.and_then(|k| k.0) }.is_some_and(|k| self.w.commits[c].keys.contains(&k));
            let one = !lower || of.iter().all(|&x| u.sets[x].base == u.sets[first].base);
            if of.iter().all(signed) && one && to != Some(None) {
                let base = if lower { u.sets[first].base } else { u.sets.len() };
                let keys = keys.filter(|_| to.is_none());
                u.sets.push(KeyedSet { by: Some(c), keys, lower, of, puts, base, to: to.flatten() });
            }
        }
        let some = |l: Vec<usize>, ok: &dyn Fn(usize) -> bool| {
            let k: Vec<usize> = l.iter().copied().filter(|&y| ok(y)).collect();
            if k.is_empty() { l } else { k }
        };
        let by_in = |x: usize| u.sets[x].by.is_none_or(|s| !self.v.out.contains(&s));
        u.aside = (1..u.sets.len()).filter(|&y| u.sets[y].by.is_some_and(|s| self.v.aside.contains(&s))).collect();
        let is_in = |y: usize| u.walk(u.sets[y].to.unwrap_or(y), true, true, &|l| l).into_iter().any(|e| by_in(e) && (self.w.off.base || by_in(u.sets[e].base)));
        let ends = u.tips(true, &|l| l);
        let tips = u.tips(true, &|l| some(some(l, &is_in), &|y| !self.w.off.first && self.v.keys.contains(&u.sets[y].by.unwrap())));
        u.ends = tips.into_iter().map(|t| (t, u.back(t, false))).collect();
        u.near = ends;
        u
    }

    /// The ends of an actor's keys that a node comes to, and all there are, by name: with its keys, admin's that of the whole one it is of.
    pub fn tips(&self, f: Tid) -> [Vec<(Id, Keys)>; 2] {
        let u = &self.units[&f];
        let of = |x: usize| u.sets[x].keys.map(|k| (u.sets[x].by.unwrap_or(FIRST), Keys(u.sets[u.sets[x].base].keys.and_then(|k| k.0), k.1, k.2)));
        [u.ends.iter().filter_map(|e| of(e.0)).collect(), u.all().into_iter().filter_map(of).collect()]
    }

    /// The ends of an actor's keys there are beside those of another side, by name.
    pub fn near(&self, f: Tid) -> Set {
        let u = &self.units[&f];
        u.near.iter().map(|&x| u.sets[x].by.unwrap_or(FIRST)).collect()
    }

    /// The commits with a taking that is undecided where nothing is trusted.
    pub fn unsure(&self) -> Set {
        let r = self.settled(false, &BTreeSet::new());
        r.nodes.iter().filter(|x| r.s.open[*x.1]).filter_map(|(n, _)| if let Node::Takes(c, _) = n { Some(*c) } else { None }).collect()
    }

    /// The whole set that a set is of, by name.
    pub fn base_of(&self, f: Tid, name: Id) -> Id {
        let u = &self.units[&f];
        let of = |x: usize| u.sets[x].by.unwrap_or(FIRST);
        (0..u.sets.len()).find(|&x| of(x) == name).map_or(FIRST, |x| of(u.sets[x].base))
    }

    /// Whether succession `s` is asked about commit `c` of its actor at level `l`, at an end the node comes to.
    pub fn asks_of(&self, c: Id, s: Id, l: Role) -> bool {
        let Some(u) = self.units.get(&self.w.commits[c].author) else { return false };
        (0..u.ends.len()).any(|e| self.asked(c, e, l).is_some_and(|l| l.0.iter().any(|&y| u.sets[y].by == Some(s))))
    }

    /// What is asked of a commit at an end (spec/actors.md §4.2): about what replaced the last sets there that it has a key of or, with
    /// none there, came of. Whether it has one; none: by no key of its author's.
    fn asked(&self, c: Id, end: usize, l: Role) -> Option<(BTreeSet<usize>, bool)> {
        let com = &self.w.commits[c];
        let u = self.units.get(&com.author)?;
        let on = &u.ends[end].1;
        let level = |x: usize| u.sets[x].keys.map_or(Role::None, |k| k.best(&com.keys));
        let mine: Vec<usize> = (0..u.sets.len()).filter(|&y| level(y) >= l).collect();
        let own: BTreeSet<usize> = mine.iter().copied().filter(|z| on.contains(z)).collect();
        let has = !own.is_empty();
        // (else where what it has a key of left this line)
        let of = if has { own } else { mine.iter().flat_map(|&m| u.back(m, true)).filter(|x| on.contains(x)).collect() };
        let last = of.iter().copied().filter(|&z| !of.iter().any(|&y| y != z && u.back(y, false).contains(&z)));
        let next: Vec<Vec<usize>> = last.map(|z| u.next_on(z, l == Role::Admin || level(z) == Role::Admin, on)).collect();
        if has && next.iter().any(|n| n.is_empty()) {
            return Some((BTreeSet::new(), true));
        }
        let next: BTreeSet<usize> = next.into_iter().flatten().collect();
        (!next.is_empty()).then_some((next, has))
    }

    /// The successions of the line of end `s` of `f`'s keys, and all of that actor's.
    pub fn line(&self, f: Tid, s: Id) -> [Set; 2] {
        let u = &self.units[&f];
        let of = |l: BTreeSet<usize>| l.into_iter().filter_map(|x| u.sets[x].by).collect();
        let x = (0..u.sets.len()).find(|&x| u.sets[x].by == Some(s)).unwrap();
        [of(u.back(x, false)), of((0..u.sets.len()).collect())]
    }

    /// The line of the set that `s` gives, none where it does not count.
    pub fn line_of(&self, f: Tid, s: Id) -> Option<Set> {
        self.units[&f].sets.iter().any(|x| x.by == Some(s)).then(|| self.line(f, s)[0].clone())
    }

    /// The successions gone by.
    pub fn goes_by(&self) -> Set {
        self.units.values().flat_map(|u| u.ends.iter().flat_map(|e| &e.1).filter_map(|&x| u.sets[x].by)).collect()
    }

    /// The forks of keys: where an actor's have several ends, these.
    pub fn key_forks(&self) -> BTreeSet<Set> {
        self.units.values().map(|u| (u, u.all())).filter(|x| x.1.len() > 1).map(|(u, l)| l.into_iter().map(|x| u.sets[x].by.unwrap()).collect()).collect()
    }

    fn ever(&self, c: Id) -> Role {
        let Some(u) = self.units.get(&self.w.commits[c].author) else { return Role::None };
        u.sets.iter().filter_map(|s| s.keys).map(|k| k.best(&self.w.commits[c].keys)).max().unwrap()
    }

    // ---- spec/validity.md §1.9 ----

    fn could_all(&self) -> BTreeSet<Who> {
        let mut out: BTreeSet<Who> = BTreeSet::new();
        let mut order: Vec<(Key, Who)> = vec![];
        for &c in self.v.held.keys() {
            let k = self.w.key(c);
            order.extend((0..self.w.parts(c).len()).map(|p| (k, (c, Some(p)))));
            order.extend(self.w.words(c).map(|_| ((k.0, 0, 0), (c, None))));
        }
        order.sort();
        for (k, x) in order {
            let c = x.0;
            let (a, on) = (self.w.commits[c].author, self.w.on(c).unwrap());
            let ways = match x.1 {
                None => vec![(Need::Role(Role::Write), Role::Write)],
                Some(p) => match &self.w.parts(c)[p] {
                    Piece::Grant { actor, .. } if *actor == on || self.w.actors.contains_key(&on) || self.twice(c) => continue,
                    // (nobody lowers what the public has by the public's own keys)
                    Piece::Grant { .. } if a == PUBLIC && self.w.leave((c, p)) && !self.w.off.public => continue,
                    Piece::Grant { role, flag, .. } if self.w.leave((c, p)) => vec![(Need::Above(*role, value(*role, *flag).1), Role::Admin)],
                    Piece::Grant { role: Role::None, .. } => vec![(Need::Role(Role::Admin), Role::Admin)],
                    Piece::Grant { role, .. } => ways_of(*role).into_iter().map(|w| (w.0, w.1)).collect(),
                    Piece::Content { needs } => vec![(Need::Role(*needs), level(*needs))],
                    Piece::Purge => vec![(Need::Role(Role::Write), Role::Write)],
                },
            };
            let given = |need: Need| self.w.record(a, on) && need.met(RECORD)
                || out.iter().any(|&(g, p)| p.is_some_and(|p| self.w.on(g) == Some(on) && self.w.key(g) < k && self.w.grant((g, p)).is_some_and(|v| v.0 == a && v.1 > Role::None && need.met(value(v.1, v.2)))));
            if ways.into_iter().any(|(need, l)| given(need) && (self.v.taken.contains(&c) || self.ever(c) >= l)) {
                out.insert(x);
            }
        }
        out
    }

    /// Whether a commit writes one grant twice.
    fn twice(&self, c: Id) -> bool {
        let of: Vec<Tid> = (0..self.w.parts(c).len()).filter_map(|p| self.w.grant((c, p))).map(|g| g.0).collect();
        of.iter().collect::<BTreeSet<_>>().len() < of.len()
    }

    pub fn could(&self, c: Id, p: usize) -> bool {
        self.could.contains(&(c, Some(p)))
    }

    /// The grant writes that could have applied.
    fn acts(&self) -> Vec<(Id, usize)> {
        self.could.iter().filter_map(|&(c, p)| Some((c, p?))).filter(|&x| self.w.grant(x).is_some()).collect()
    }
}

impl Model<'_> {
    /// The role with which another actor's word says that commit `c` is its author's at level `l` (spec/actors.md §5.2).
    fn role_for(&self, c: Id, l: Role) -> Role {
        let parts = self.w.parts(c);
        if parts.iter().any(|p| matches!(p, Piece::Content { .. })) { l } else { Role::Admin }
    }

    /// The held commits whose own words name `x` against `r`, on its thing.
    fn speakers(&self, r: Id, x: Id) -> Vec<Id> {
        let w = self.w;
        self.v.held.keys().copied().filter(|&v| w.on(v).is_some() && (w.on(v) == w.on(x) || w.on(x).is_none() && w.on(v) == w.on(r)) && w.words(v).is_some_and(|(n, a)| n.contains(&x) && a.contains(&r))).collect()
    }

}

/// The case being made of what a node holds.
struct Build<'a> {
    m: &'a Model<'a>,
    nodes: BTreeMap<Node, usize>,
    case: Case,
    todo: Vec<Node>,
    acts: Vec<(Id, usize)>,
}

/// The role by which what a word is asked for is a leave's to take: its own, for content; else admin.
fn class_role(of: &Option<Of>) -> Role {
    of.filter(|o| o.1 == Class::Kept).map_or(Role::Admin, |o| o.2)
}

impl Build<'_> {
    fn n(&mut self, n: Node) -> usize {
        if let Some(&i) = self.nodes.get(&n) {
            return i;
        }
        let i = self.nodes.len();
        self.nodes.insert(n, i);
        self.case.needs.push(vec![]);
        self.case.strikes.push(matches!(n, Node::Takes(..) | Node::Ends(..) | Node::Hides(..) | Node::Answers(..)));
        if matches!(n, Node::Word(..) | Node::Pass(..) | Node::At(..) | Node::Own(..)) {
            self.case.words.insert(i);
        }
        if matches!(n, Node::Word(_, true, _) | Node::As(..)) {
            self.case.lists.insert(i);
        }
        self.todo.push(n);
        i
    }

    /// The words by which lowering `r` does not strike `of`. None: one that needs nothing more.
    fn against(&mut self, r: (Id, usize), (x, class, role): Of) -> Option<Vec<usize>> {
        let w = self.m.w;
        let listed = w.grant(r).unwrap().3.is_some_and(|l| l.contains(&x));
        if listed && class != Class::Asked {
            return None;
        }
        let mut out = vec![];
        if listed {
            out.push(self.n(Node::Word(r.0, true, (x, class, role))));
        }
        for v in self.m.speakers(r.0, x) {
            if class != Class::Listed && (w.commits[v].ts, 0, 0) > w.key(r.0) {
                // (a vouch for content speaks while itself is spared)
                out.push(self.n(Node::Word(v, false, if class == Class::Kept { (v, Class::Listed, role) } else { (x, class, role) })));
            }
        }
        Some(out)
    }

    /// The ways author `a` of `x` has what `need` asks of its grant on `on` at `key`. `of`: that of a word for a commit needing
    /// a role. `list`: a list's word, which stands where its lowering does.
    #[allow(clippy::too_many_arguments)]
    fn ways(&mut self, x: Who, on: Tid, key: Key, need: Need, of: Option<Of>, list: bool) -> Vec<Way> {
        let w = self.m.w;
        let a = w.commits[x.0].author;
        let acts: Vec<(Id, usize)> = self.acts.iter().copied().filter(|&g| w.on(g.0) == Some(on) && w.grant(g).unwrap().0 == a).collect();
        let val = |g: (Id, usize)| { let v = w.grant(g).unwrap(); value(v.1, v.2) };
        let leaves = of.is_none() && x.1.is_some_and(|p| w.leave((x.0, p)));
        let mut from = |g: Option<(Id, usize)>| -> Way {
            let mut cuts = vec![];
            for &r in &acts {
                if !w.takes(r) || r.0 == x.0 || Some(r) == g || g.is_some_and(|g| w.key(r.0) <= w.key(g.0)) {
                    continue;
                }
                let left = w.leave(r);
                if left {
                    // (leaves of one grant with one list are one; and a list speaks for what is dated after its leave too)
                    let l = w.grant(r).unwrap().3;
                    if leaves && w.grant((x.0, x.1.unwrap())).unwrap().3 == l || !list && w.key(r.0) < key && l.is_some_and(|l| l.contains(&x.0)) {
                        continue;
                    }
                }
                // (one that was no admin leaves nobody without what it gave, nor strikes another leave of its own)
                let gave = matches!(need, Need::Flag(_));
                let by = |a: bool| if a { Node::Ends(r.0, r.1, class_role(&of)) } else { Node::Takes(r.0, r.1) };
                if w.key(r.0) < key {
                    if !list && !need.met(val(r)) {
                        cuts.push(Cut { by: self.n(by(left && (gave || leaves))), but: vec![], with: vec![] });
                    }
                    continue;
                }
                if !leaves && need.met(val(r)) {
                    continue;
                }
                let with = if list { self.against(r, (x.0, Class::Asked, Role::Admin)).unwrap() } else { vec![] };
                if list && with.is_empty() {
                    continue;
                }
                let Some(but) = self.against(r, of.unwrap_or((x.0, Class::Asked, Role::Admin))) else { continue };
                cuts.push(Cut { by: self.n(by(left)), but, with });
            }
            Way { by: g.map(|g| self.n(Node::Gives(g.0, g.1))), cuts }
        };
        if list {
            return vec![from(None)];
        }
        let mut out = vec![];
        if w.record(a, on) && need.met(RECORD) {
            out.push(from(None));
        }
        out.extend(acts.iter().filter(|&&g| w.gives(g) && w.key(g.0) < key && g.0 != x.0 && need.met(val(g))).map(|&g| from(Some(g))).collect::<Vec<_>>());
        out
    }

    fn sure(&mut self, n: Node) -> Vec<Way> {
        vec![Way { by: Some(self.n(n)), cuts: vec![] }]
    }

    fn mine(&mut self, c: Id, l: Role, how: Rivals, need: Need) -> Vec<Vec<Way>> {
        if self.m.v.taken.contains(&c) {
            return vec![];
        }
        if how == Rivals::Own {
            return vec![self.sure(Node::Pass(c, l, need))];
        }
        let ends = self.m.units.get(&self.m.w.commits[c].author).map_or(0, |u| u.ends.len());
        vec![(0..ends).map(|e| Way { by: Some(self.n(Node::At(c, e, l, need))), cuts: vec![] }).collect()]
    }

    /// By what `c` passes succession `s` (spec/actors.md §4.2). `own`: it has a key of a set there.
    fn past(&mut self, c: Id, s: Id, l: Role, need: Need, own: bool) -> Vec<Way> {
        let (m, w) = (self.m, self.m.w);
        let (got, on, role) = (m.v.held[&c], w.on(c).unwrap(), m.role_for(c, l));
        let mut out = vec![];
        if own && got < m.v.held[&s] {
            let mut cuts = vec![];
            if got > w.commits[s].ts {
                cuts.push(Cut { by: self.n(Node::Hides(s, on, need)), but: vec![], with: vec![] });
            }
            if !w.off.answers && m.answers(s, on).next().is_some() {
                cuts.push(Cut { by: self.n(Node::Answers(s, on, role)), but: vec![], with: vec![] });
            }
            out.push(Way { by: None, cuts });
        }
        for v in m.speakers(s, c) {
            // (another than its author speaks for what is dated after the succession as an admin alone)
            let other = (w.commits[v].author != w.commits[c].author).then_some(if w.commits[c].ts < w.commits[s].ts { role } else { Role::Admin });
            out.push(Way { by: Some(self.n(Node::Own(v, c, l, need, other))), cuts: vec![] });
        }
        out
    }

    fn fill(&mut self, n: Node) {
        let w = self.m.w;
        let admin = Need::Role(Role::Admin);
        let needs = match n {
            Node::Gives(c, p) => {
                let ways = ways_of(w.grant((c, p)).unwrap().1);
                vec![ways.into_iter().map(|x| Way { by: Some(self.n(Node::As(c, p, x.2))), cuts: vec![] }).collect()]
            }
            Node::As(c, p, flag) => {
                let (need, l, _) = ways_of(w.grant((c, p)).unwrap().1).into_iter().find(|x| x.2 == flag).unwrap();
                let mut out = self.mine(c, l, Rivals::Own, need);
                out.push(self.ways((c, Some(p)), w.on(c).unwrap(), w.key(c), need, None, false));
                out
            }
            Node::Takes(c, p) | Node::Ends(c, p, _) => {
                let g = w.grant((c, p)).unwrap();
                let need = if let Node::Ends(_, _, r) = n { Need::Role(r) } else if w.leave((c, p)) { Need::Above(g.1, value(g.1, g.2).1) } else { admin };
                let mut out = self.mine(c, Role::Admin, Rivals::Own, if w.leave((c, p)) { Need::Role(Role::Sync) } else { need });
                out.push(self.ways((c, Some(p)), w.on(c).unwrap(), w.key(c), need, None, false));
                out
            }
            Node::Answers(s, on, role) => {
                let f = w.commits[s].author;
                let l: Vec<Id> = self.m.answers(s, on).collect();
                let by = l.into_iter().flat_map(|v| [(v, Role::Admin)].into_iter().chain((role < Role::Admin && (w.commits[v].author == f || w.off.anyone)).then_some((v, role))));
                vec![by.map(|(v, r)| Way { by: Some(self.n(Node::Word(v, false, (v, Class::Listed, r)))), cuts: vec![] }).collect()]
            }
            Node::Word(v, list, of) => {
                let on = w.on(v).unwrap();
                if list {
                    vec![self.ways((v, Some(0)), on, w.key(v), Need::Role(of.2), Some(of), true)]
                } else {
                    let mut out = self.mine(v, level(of.2), Rivals::Own, Need::Role(of.2));
                    out.push(self.ways((v, None), on, (w.commits[v].ts, 0, 0), Need::Role(of.2), Some(of), false));
                    out
                }
            }
            Node::Hides(s, on, need) => vec![self.ways((s, None), on, w.key(s), need, None, false)],
            Node::Pass(c, l, need) => {
                let ends = self.m.units.get(&w.commits[c].author).map_or(0, |u| u.ends.len());
                if ends == 0 { vec![vec![]] } else { (0..ends).map(|e| self.sure(Node::At(c, e, l, need))).collect() }
            }
            Node::At(c, e, l, need) => match self.m.asked(c, e, l) {
                None => vec![vec![]],
                Some((next, own)) => {
                    let u = &self.m.units[&w.commits[c].author];
                    next.into_iter().map(|y| self.past(c, u.sets[y].by.unwrap(), l, need, own)).collect()
                }
            },
            Node::Own(v, x, l, need, other) => match other {
                None => self.mine(v, l, Rivals::Own, need),
                Some(role) => {
                    // as the word of a vouch against a lowering, for what it names
                    let content = w.parts(x).iter().any(|p| matches!(p, Piece::Content { .. }));
                    vec![self.sure(Node::Word(v, false, if content { (v, Class::Listed, role.max(l)) } else { (x, Class::Asked, role.max(l)) }))]
                }
            },
            Node::Counts(c, p, r, how) => {
                let class = if matches!(w.parts(c)[p], Piece::Purge) { Class::Asked } else { Class::Kept };
                let mut out = vec![self.ways((c, Some(p)), w.on(c).unwrap(), (w.commits[c].ts, 0, 0), Need::Role(r), Some((c, class, r)), false)];
                out.extend(self.mine(c, level(r), how, Need::Role(r)));
                out
            }
        };
        let i = self.nodes[&n];
        self.case.needs[i] = needs;
    }
}

/// A part's two acts, what it gives and what it takes: whether each stands, and whether it is undecided.
pub type Verdicts = BTreeMap<(Id, usize), [Option<(bool, bool)>; 2]>;

/// A grant, asked in the end: (actor, thing).
pub type Grant = (Tid, Tid);

impl Model<'_> {
    /// What it holds, as acts and words: every grant write, every part of content at each role it may be asked at, as it
    /// reads rivals and as every side does, and whose each role commit is.
    pub fn read(&self) -> Read {
        self.settled(true, &BTreeSet::new())
    }

    fn settled(&self, trust: bool, picks: &BTreeSet<(Id, usize)>) -> Read {
        let mut b = Build { m: self, nodes: BTreeMap::new(), case: Case::default(), todo: vec![], acts: self.acts() };
        for x in b.acts.clone() {
            if self.w.gives(x) {
                b.n(Node::Gives(x.0, x.1));
            }
            if self.w.takes(x) {
                b.n(Node::Takes(x.0, x.1));
                // (all it takes it is trusted for, whether or not anything asks yet; what follows alike)
                for r in [Role::Read, Role::Write, Role::Admin] {
                    if self.w.leave(x) { b.n(Node::Ends(x.0, x.1, r)); }
                }
            }
        }
        for &c in self.v.held.keys() {
            for (p, piece) in self.w.parts(c).iter().enumerate() {
                let roles: &[Role] = match piece {
                    Piece::Grant { .. } => &[],
                    Piece::Content { needs } => std::slice::from_ref(needs),
                    Piece::Purge => &[Role::Write, Role::Admin],
                };
                for &r in roles {
                    for how in [Rivals::Own, Rivals::Any] {
                        b.n(Node::Counts(c, p, r, how));
                    }
                    b.n(Node::Pass(c, level(r), Need::Role(r)));
                }
            }
            if self.w.on(c).is_some() {
                for p in (0..self.w.parts(c).len()).map(Some).chain([None]) {
                    for (l, need) in self.asks(c, p) {
                        b.n(Node::Pass(c, l, need));
                    }
                }
                if self.w.words(c).is_some() {
                    let next: Vec<Id> = self.w.words(c).unwrap().1.iter().copied().filter(|&s| self.w.on(s).is_none() && self.v.held.contains_key(&s)).collect();
                    for s in next.into_iter().filter(|_| !self.w.off.answers) {
                        b.n(Node::Answers(s, self.w.on(c).unwrap(), Role::Write));
                        b.n(Node::Answers(s, self.w.on(c).unwrap(), Role::Admin));
                    }
                    for r in [Role::Sync, Role::Read, Role::Write, Role::Admin] {
                        b.n(Node::Pass(c, level(r), Need::Role(r)));
                        b.n(Node::Pass(c, Role::Write, Need::Flag(r)));
                    }
                    b.n(Node::Pass(c, Role::Admin, Need::Role(Role::Sync)));
                    b.n(Node::Word(c, false, (c, Class::Listed, Role::Admin)));
                }
            }
        }
        while let Some(n) = b.todo.pop() {
            b.fill(n);
        }
        let of = |l: &BTreeSet<(Id, usize)>| b.nodes.iter().filter(|n| taking(*n.0).is_some_and(|x| l.contains(&x))).map(|n| *n.1).collect::<BTreeSet<usize>>();
        let (trusted, picked) = (if trust { of(&self.v.trust) } else { BTreeSet::new() }, of(picks));
        let s = b.case.choose(&|x| trusted.contains(&x), &|x| picked.contains(&x));
        Read { nodes: b.nodes, case: b.case, s }
    }

    /// What it reads with nothing trusted (`open`), or as itself.
    pub fn verdicts(&self, open: bool) -> Verdicts {
        let r = self.settled(!open, &BTreeSet::new());
        let of = |n: Node| r.nodes.get(&n).map(|&i| (r.s.stands[i], r.s.open[i]));
        self.acts().into_iter().map(|x| (x, [of(Node::Gives(x.0, x.1)), of(Node::Takes(x.0, x.1))])).collect()
    }

    /// Per part of content, the roles it counts at, and whether it is its author's at the first of them that it is asked at.
    pub fn contents(&self) -> BTreeMap<(Id, usize), (BTreeSet<Role>, bool)> {
        let r = self.read();
        let mut out = BTreeMap::new();
        for (n, &i) in &r.nodes {
            if let Node::Counts(c, p, role, Rivals::Own) = *n {
                let mine = self.v.taken.contains(&c) || r.s.stands[r.nodes[&Node::Pass(c, level(role), Need::Role(role))]];
                let e = out.entry((c, p)).or_insert((BTreeSet::new(), false));
                e.1 |= mine;
                if r.s.stands[i] {
                    e.0.insert(role);
                }
            }
        }
        out
    }

    fn takings(&self, r: &Read, ok: impl Fn(usize) -> bool) -> BTreeSet<(Id, usize)> {
        r.nodes.iter().filter(|x| ok(*x.1)).filter_map(|(n, _)| taking(*n)).collect()
    }

    /// The trust set after a batch: the takings that stand.
    pub fn stood(&self) -> BTreeSet<(Id, usize)> {
        let r = self.read();
        self.takings(&r, |i| r.s.stands[i])
    }

    /// The open forks, each its takings.
    pub fn forks(&self) -> BTreeSet<BTreeSet<(Id, usize)>> {
        let r = self.read();
        r.s.loops.iter().map(|l| self.takings(&r, |i| l.contains(&i))).collect()
    }

    /// The trust a choice of taking `x` leaves (spec/validity.md §5.2).
    pub fn choose(&self, x: (Id, usize)) -> BTreeSet<(Id, usize)> {
        let r = self.read();
        // (all that a self-revoke takes)
        let all: BTreeSet<(Id, usize)> = [x].into_iter().chain((2..5).filter(|_| x.1 < 40).map(|r| (x.0, 40 + 10 * r + x.1))).collect();
        let of: Vec<usize> = r.nodes.iter().filter(|n| taking(*n.0).is_some_and(|x| all.contains(&x))).map(|n| *n.1).collect();
        let mut v = self.v.clone();
        if !r.s.loops.iter().any(|l| of.iter().any(|i| l.contains(i))) {
            for l in r.s.decided.iter().filter(|l| of.iter().any(|i| l.contains(i))) {
                self.takings(&r, |i| l.contains(&i)).iter().for_each(|t| { v.trust.remove(t); });
            }
        }
        let m = Model::new(self.w, &v);
        let r = m.settled(true, &all);
        m.takings(&r, |i| r.s.stands[i])
    }

    /// The levels that whose it is is asked at, any one enough, and what is needed of the grant: of a grant write by its part, or of a
    /// commit's words.
    fn asks(&self, c: Id, p: Option<usize>) -> Vec<(Role, Need)> {
        let Some(p) = p else { return vec![(Role::Write, Need::Role(Role::Write))] };
        let Some(g) = self.w.grant((c, p)) else { return vec![] };
        if self.w.gives((c, p)) {
            ways_of(g.1).into_iter().map(|(need, l, _)| (l, need)).collect()
        } else {
            vec![(Role::Admin, Need::Role(if self.w.leave((c, p)) { Role::Sync } else { Role::Admin }))]
        }
    }

    fn hidden_in(&self, r: &Read) -> Vec<(Id, Vec<(Role, Need)>)> {
        let mine = |c: Id, asks: &[(Role, Need)]| asks.iter().any(|&(l, need)| r.up(Node::Pass(c, l, need)));
        self.could.iter().map(|&(c, p)| (c, self.asks(c, p))).filter(|(c, asks)| !asks.is_empty() && !self.v.taken.contains(c) && !mine(*c, asks)).collect()
    }

    /// The role commits that could have applied and are not their authors' at a level an act or their words need.
    pub fn hidden(&self) -> Set {
        self.hidden_in(&self.read()).into_iter().map(|x| x.0).collect()
    }

    /// The commits on a thing that speak against a succession.
    fn answers(&self, s: Id, on: Tid) -> impl Iterator<Item = Id> + '_ {
        self.v.held.keys().copied().filter(move |&v| self.w.on(v) == Some(on) && self.w.words(v).is_some_and(|w| w.1.contains(&s)))
    }

    /// Whether succession `s` is answered on a thing, for what needs role `r` of a word.
    pub fn answered(&self, s: Id, on: Tid, r: Role) -> bool {
        self.read().up(Node::Answers(s, on, r))
    }

    /// Whether the question of what succession `s` hides on a thing is at an end there for who never read it (spec/actors.md §5.4): it is
    /// answered at admin by one whom nobody but the actor itself takes down where all that is hidden is read as authored (`other`).
    fn over(&self, s: Id, on: Tid, mine: &Read, other: &(Model, Read)) -> bool {
        self.answers(s, on).any(|v| {
            let word = Node::Word(v, false, (v, Class::Listed, Role::Admin));
            let by = |x: &(Id, usize)| self.w.on(x.0) == Some(on) && self.w.takes(*x) && self.w.commits[x.0].author != self.w.commits[s].author && self.w.grant(*x).unwrap().0 == self.w.commits[v].author;
            mine.up(word) && (self.w.off.camps || other.1.up(word) || !other.0.acts().iter().any(|x| by(x) && other.1.up(Node::Takes(x.0, x.1))))
        })
    }

    /// Those hidden that may matter: none that lacks a word against a succession of which that question is at an end.
    pub fn unspoken(&self) -> Set {
        let r = self.read();
        let hidden = self.hidden_in(&r);
        if hidden.is_empty() {
            return Set::new();
        }
        let mut v = self.v.clone();
        v.taken.extend(hidden.iter().map(|x| x.0));
        let m = Model::new(self.w, &v);
        let read = m.read();
        let other = (m, read);
        let lacks = |c: Id, l: Role, need: Need| {
            let u = &self.units[&self.w.commits[c].author];
            (0..u.ends.len()).filter_map(|e| Some((e, self.asked(c, e, l)?.0))).any(|(e, next)| {
                let n = &r.case.needs[r.nodes[&Node::At(c, e, l, need)]];
                next.iter().zip(n).any(|(&y, ways)| !ways.iter().any(|w| w.by.is_none_or(|g| r.s.stands[g]) && !w.cuts.iter().any(|x| r.s.stands[x.by] || r.s.open[x.by])) && self.over(u.sets[y].by.unwrap(), self.w.on(c).unwrap(), &r, &other))
            })
        };
        hidden.iter().filter(|(c, asks)| !asks.iter().all(|&(l, need)| lacks(*c, l, need))).map(|x| x.0).collect()
    }

    /// This node's sight with all that is hidden and may matter read as authored.
    pub fn shown(&self) -> Option<View> {
        let hidden = self.unspoken();
        (!hidden.is_empty()).then(|| {
            let mut v = self.v.clone();
            v.taken.extend(hidden);
            v
        })
    }

    /// The things on which that has other acts stand, or undecided.
    pub fn matters(&self) -> BTreeSet<Tid> {
        let Some(v) = self.shown() else { return BTreeSet::new() };
        let (a, b) = (self.verdicts(false), Model::new(self.w, &v).verdicts(false));
        let same = |x: &(Id, usize)| {
            let of = |v: &Verdicts| v.get(x).copied().unwrap_or_default().map(|a| a.filter(|a| a.0 || a.1));
            of(&a) == of(&b)
        };
        b.keys().chain(a.keys()).filter(|x| !same(x)).filter_map(|x| self.w.on(x.0)).collect()
    }

    /// The things on which an act is undecided.
    pub fn undecided(&self) -> BTreeSet<Tid> {
        self.verdicts(false).iter().filter(|x| x.1.iter().flatten().any(|a| a.1)).filter_map(|x| self.w.on(x.0.0)).collect()
    }

    // ---- sides (spec/validity.md §5.3) ----

    /// Per role, whether `g` gives it in the end on every side and whether it may on one, trusting nothing.
    pub fn sides(&self, gs: &[Grant]) -> BTreeMap<(Grant, Role), (bool, bool)> {
        let r = self.settled(false, &BTreeSet::new());
        let (n, s) = (r.nodes.len(), &r.s);
        let acts = self.acts();
        // the grants that undecided takings are on, surely given, that undecided takings rest on
        let mut on: BTreeMap<Grant, Vec<usize>> = BTreeMap::new();
        let mut used: BTreeSet<Grant> = BTreeSet::new();
        for &x in &acts {
            let Some(&i) = r.nodes.get(&Node::Takes(x.0, x.1)).filter(|&&i| s.open[i]) else { continue };
            let t = self.w.on(x.0).unwrap();
            on.entry((self.w.grant(x).unwrap().0, t)).or_default().push(i);
            if !self.w.leave(x) {
                used.insert((self.w.commits[x.0].author, t));
            }
        }
        for (n, _) in r.nodes.iter().filter(|x| s.open[*x.1]) {
            if let Node::Hides(c, t, _) = *n {
                used.insert((self.w.commits[c].author, t));
            }
        }
        let sure = |g: &Grant| self.w.record(g.0, g.1) || acts.iter().any(|&x| self.w.on(x.0) == Some(g.1) && self.w.grant(x).unwrap().0 == g.0 && self.w.gives(x) && s.stands[r.nodes[&Node::Gives(x.0, x.1)]]);
        let mut parts = vec![vec![Part { low: s.stands.clone(), high: (0..n).map(|i| s.stands[i] || s.open[i]).collect(), one: vec![] }]];
        parts.extend(on.iter().filter(|(g, _)| used.contains(g) && sure(g)).map(|(_, l)| [true, false].into_iter().filter_map(|t| r.case.given_that(s, l, t)).collect::<Vec<Part>>()));
        let mut out = BTreeMap::new();
        for &g in gs {
            for role in [Role::Sync, Role::Read, Role::Write, Role::Admin] {
                let of = |up: &dyn Fn(usize) -> bool, down: &dyn Fn(usize) -> bool, one: &[usize]| {
                    let on: Vec<(Id, usize)> = acts.iter().copied().filter(|&x| self.w.on(x.0) == Some(g.1) && self.w.grant(x).unwrap().0 == g.0).collect();
                    let free = |from: Option<(Id, usize)>| {
                        let cut = |x: (Id, usize)| self.w.takes(x) && self.w.grant(x).unwrap().1 < role && Some(x) != from && from.is_none_or(|f| (self.w.key(f.0), f.1) < (self.w.key(x.0), x.1));
                        let cuts: Vec<usize> = on.iter().copied().filter(|&x| cut(x)).map(|x| r.nodes[&Node::Takes(x.0, x.1)]).collect();
                        !cuts.iter().any(|&i| down(i)) && (one.is_empty() || !one.iter().all(|i| cuts.contains(i)))
                    };
                    self.w.record(g.0, g.1) && free(None) || on.iter().any(|&x| self.w.gives(x) && self.w.grant(x).unwrap().1 >= role && up(r.nodes[&Node::Gives(x.0, x.1)]) && free(Some(x)))
                };
                let whole = &parts[0][0];
                let sure = of(&|i| whole.low[i], &|i| whole.high[i], &[]);
                let may = parts.iter().all(|p| p.iter().any(|k| of(&|i| k.high[i], &|i| k.low[i], &k.one)));
                out.insert((g, role), (sure, may));
            }
        }
        out
    }
}

/// A taking as trust names it: that of a succession, by its thing and what it takes.
fn taking(n: Node) -> Option<(Id, usize)> {
    match n {
        Node::Takes(c, p) => Some((c, p)),
        Node::Ends(c, p, r) => Some((c, 40 + 10 * r as usize + p)),
        Node::Hides(s, t, need) => Some((s, hiding(t, need))),
        Node::Answers(s, t, r) => Some((s, 90 + r as usize + 100 * (1 + t as usize))),
        _ => None,
    }
}

/// Past every part.
pub fn hiding(t: Tid, need: Need) -> usize {
    let k = match need {
        Need::Role(r) => r as usize,
        Need::Flag(r) => 5 + r as usize,
        Need::Above(..) => 0,
    };
    100 * (1 + t as usize) + k
}
