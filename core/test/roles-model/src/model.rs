//! A world of actors, things and commits, what a node holds of it, and how it reads that: worked out from nothing each
//! time, straight from the text. Whose a commit is: spec/actors.md §2 to §5. What stands: spec/validity.md §1. Content: §2.

use crate::case::{Case, Cut, Part, Settled, Way};
use crate::Role;
use std::collections::{BTreeMap, BTreeSet};

pub type Id = usize;
pub type Set = BTreeSet<Id>;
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
    /// A succession of its author: the keys it gives (none: closing), and the lower ones it names.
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
    /// Commits read as authored.
    pub taken: Set,
}

/// (ts, author, commit), and a point before all of a ts.
type Key = (u64, Tid, usize);

/// A set of an actor's keys.
#[derive(Clone, Debug)]
struct KeyedSet {
    by: Option<Id>,
    /// The lower successions the one that gave it names.
    names: Set,
    keys: Option<Keys>,
    lower: bool,
    of: BTreeSet<usize>,
}

/// How rivals are read: those the node goes by, every one asked for, or any one enough.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Rivals {
    Own,
    All,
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
    /// The sets come to.
    on: BTreeSet<usize>,
}

impl Unit {
    /// All that `x` comes of.
    fn above(&self, x: usize) -> BTreeSet<usize> {
        let mut out = BTreeSet::new();
        let mut todo: Vec<usize> = self.sets[x].of.iter().copied().collect();
        while let Some(y) = todo.pop() {
            if out.insert(y) {
                todo.extend(&self.sets[y].of);
            }
        }
        out
    }
    /// The whole sets that lower set `x` came of, but those another of them comes of; a whole one itself.
    fn whole_of(&self, x: usize) -> BTreeSet<usize> {
        if !self.sets[x].lower {
            return BTreeSet::from([x]);
        }
        let all: BTreeSet<usize> = self.sets[x].of.iter().flat_map(|&y| self.whole_of(y)).collect();
        all.iter().copied().filter(|&x| !all.iter().any(|&y| self.above(y).contains(&x))).collect()
    }
    /// Those that no other of them came of.
    fn last(&self, of: BTreeSet<usize>) -> BTreeSet<usize> {
        // (a lower set that came of rivals is over once each of these is replaced, by one: on the line of another it stands)
        let over = |y: usize, x: usize| {
            let mut all = self.above(y);
            if all.contains(&x) {
                return true;
            }
            all.insert(y);
            self.sets[x].lower && all.iter().any(|&w| !self.sets[w].lower && self.whole_of(x).is_subset(&self.above(w)))
        };
        of.iter().copied().filter(|&x| !of.iter().any(|&y| y != x && over(y, x))).collect()
    }
    /// The sets given by the whole, or lower, successions that replace `x`: a whole one takes the lower sets with it.
    fn after(&self, x: usize, lower: bool) -> Vec<usize> {
        let of = if lower { BTreeSet::from([x]) } else { self.whole_of(x) };
        (0..self.sets.len()).filter(|&y| self.sets[y].by.is_some() && self.sets[y].lower == lower && self.sets[y].of.intersection(&of).next().is_some()).collect()
    }
    fn came(&self, y: usize, x: usize) -> bool {
        self.came_at(y, x, Role::Write)
    }
    /// Whether `y` is `x` or came of it, the lower sets that a whole succession took with it counted; for admin, by whole
    /// successions alone.
    fn came_at(&self, y: usize, x: usize, l: Role) -> bool {
        let mut seen = BTreeSet::new();
        let mut todo = vec![x];
        while let Some(x) = todo.pop() {
            if x == y {
                return true;
            }
            if seen.insert(x) {
                if l < Role::Admin {
                    todo.extend(self.after(x, true));
                }
                todo.extend(self.after(x, false));
            }
        }
        false
    }
    /// The sets at the ends of the lines from `x`.
    fn ends(&self, x: usize) -> BTreeSet<usize> {
        let mut next = self.after(x, false);
        if self.sets[x].lower {
            next.extend(self.after(x, true));
        }
        if next.is_empty() { BTreeSet::from([x]) } else { next.into_iter().flat_map(|y| self.ends(y)).collect() }
    }
}

/// What asks for a word: a part, or a commit's own words (`None`).
type Who = (Id, Option<usize>);

/// An act, a word or a step of whose a commit is, as `Case` numbers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Node {
    /// What a part gives, and what it takes.
    Gives(Id, usize),
    Takes(Id, usize),
    /// What succession s hides on a thing by its date alone, of what needed this of its actor's grant there.
    Hides(Id, Tid, Need),
    /// `Takes` of one that takes nothing: an admin's word for a giving; and that a grant gives something, and nothing, to it.
    Idle(Id, usize),
    Has(Id, usize),
    Free(Id, usize),
    /// Commit w's word, as a list of its lowerings' or its own.
    Word(Id, bool, Of),
    /// Commit x is its author's at the level: from set y on. Asked of a self-revoke, or of any other part, and by what that
    /// needs of the grant.
    Pass(Id, usize, Role, Rivals, bool, Need),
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
    /// A lowering (spec/validity.md §1.1).
    fn lowers(&self, x: (Id, usize)) -> bool {
        !self.leave(x) && self.grant(x).is_some_and(|g| g.1 < Role::Admin && g.3.is_some())
    }
    pub fn takes(&self, x: (Id, usize)) -> bool {
        self.leave(x) || self.lowers(x)
    }
    pub fn gives(&self, x: (Id, usize)) -> bool {
        !self.leave(x) && self.grant(x).is_some_and(|g| g.1 > Role::None)
    }
}

/// What a value gives, and lets grant.
fn value(role: Role, flag: bool) -> (Role, Role) {
    (role, if role == Role::Admin || flag { role } else { Role::None })
}

/// What an act asks of its author's grant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Need {
    Role(Role),
    Lets(Role),
    Above(Role, Role),
}

impl Need {
    fn met(self, (role, lets): (Role, Role)) -> bool {
        match self {
            Need::Role(r) => role >= r,
            Need::Lets(r) => lets >= r,
            Need::Above(r, g) => role > r || lets > g,
        }
    }
}

impl<'a> Model<'a> {
    pub fn new(w: &'a World, v: &'a View) -> Model<'a> {
        let mut m = Model { w, v, units: BTreeMap::new(), could: BTreeSet::new() };
        for (&f, &k) in &w.actors {
            let u = m.unit(f, k);
            m.units.insert(f, u);
        }
        m.could = m.could_all();
        m
    }

    // ---- spec/actors.md §2, §3 ----

    fn unit(&self, f: Tid, first: Keys) -> Unit {
        let mut u = Unit { sets: vec![KeyedSet { by: None, names: Set::new(), keys: Some(first), lower: false, of: BTreeSet::new() }], on: BTreeSet::new() };
        let mut left: Vec<Id> = self.v.held.keys().copied().filter(|&c| self.w.commits[c].author == f && matches!(self.w.commits[c].kind, Kind::Next(..))).collect();
        loop {
            // those signed with keys known by now, all at once
            let known = |k: KeyId| u.sets.iter().any(|s| s.keys.is_some_and(|b| b.level(k) > Role::None));
            let (now, later): (Vec<Id>, Vec<Id>) = left.iter().partition(|&&c| self.w.commits[c].keys.iter().all(|&k| known(k)));
            if now.is_empty() {
                break;
            }
            left = later;
            let mut new = vec![];
            for c in now {
                let Kind::Next(keys, names) = &self.w.commits[c].kind else { continue };
                let lower = keys.is_some_and(|k| k.0.is_none());
                let of_key = |k: KeyId| (0..u.sets.len()).filter(|&x| u.sets[x].keys.is_some_and(|b| if lower { b.1 == k } else { b.0 == Some(k) })).collect::<BTreeSet<_>>();
                let ofs: Vec<BTreeSet<usize>> = self.w.commits[c].keys.iter().map(|&k| of_key(k)).collect();
                let of: BTreeSet<usize> = ofs.iter().flatten().copied().collect();
                let above: BTreeSet<usize> = of.iter().flat_map(|&x| u.above(x)).chain(of.iter().copied()).collect();
                let had = |k: KeyId| above.iter().any(|&x| u.sets[x].keys.is_some_and(|b| b.level(k) > Role::None));
                if ofs.iter().any(|x| x.is_empty()) || keys.is_some_and(|k| k.0.into_iter().chain([k.1, k.2]).any(had)) {
                    continue;
                }
                new.push(KeyedSet { by: Some(c), names: if lower { Set::new() } else { names.clone() }, keys: *keys, lower, of: u.last(of) });
            }
            u.sets.extend(new);
        }
        // a key given twice stands in several sets: what it signs replaces each, but one that came of what it gives, or that
        // another of them came of
        for y in 1..u.sets.len() {
            let (c, lower) = (u.sets[y].by.unwrap(), u.sets[y].lower);
            for x in 0..u.sets.len() {
                let signed = u.sets[x].keys.is_some_and(|b| self.w.commits[c].keys.iter().any(|&k| if lower { b.1 == k } else { b.0 == Some(k) }));
                if signed && x != y && !u.came(y, x) && !u.came(x, y) {
                    u.sets[y].of.insert(x);
                }
            }
        }
        let mut todo = vec![0];
        while let Some(x) = todo.pop() {
            if u.on.insert(x) {
                todo.extend(self.pick(&u, x, true).into_iter().chain(self.pick(&u, x, false)));
            }
        }
        u
    }

    /// Of the rivals that replace `x`, those the node goes by. (Of a lower set, the whole ones are picked where they replace
    /// the whole one.)
    fn pick(&self, u: &Unit, x: usize, lower: bool) -> Vec<usize> {
        if u.sets[x].lower && !lower {
            return vec![];
        }
        let all = u.after(x, lower);
        let some = |l: Vec<usize>, ok: &dyn Fn(Id) -> bool| {
            let k: Vec<usize> = l.iter().copied().filter(|&y| ok(u.sets[y].by.unwrap())).collect();
            if k.is_empty() { l } else { k }
        };
        some(some(all, &|s| !self.v.out.contains(&s)), &|s| self.v.keys.contains(&s))
    }

    /// The successions gone by.
    pub fn goes_by(&self) -> Set {
        self.units.values().flat_map(|u| u.on.iter().filter_map(|&x| u.sets[x].by)).collect()
    }

    /// The forks of keys: the rivals of one set that have not come together.
    pub fn key_forks(&self) -> BTreeSet<Set> {
        let mut out = BTreeSet::new();
        for u in self.units.values() {
            for (&x, lower) in u.on.iter().flat_map(|x| [(x, true), (x, false)]) {
                if u.sets[x].lower && !lower {
                    continue;
                }
                let l = u.after(x, lower);
                // (by the keys they end with)
                let ends = |y: usize| -> BTreeSet<Option<Keys>> { u.ends(y).into_iter().map(|e| u.sets[e].keys).collect() };
                if l.len() > 1 && l.iter().any(|&y| ends(y) != ends(l[0])) {
                    out.insert(l.iter().map(|&y| u.sets[y].by.unwrap()).collect());
                }
            }
        }
        out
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
            let (need, level) = match x.1 {
                None => (Need::Role(Role::Write), Role::Write),
                Some(p) => match &self.w.parts(c)[p] {
                    Piece::Grant { actor, .. } if *actor == on || self.w.actors.contains_key(&on) || self.twice(c) => continue,
                    Piece::Grant { role, flag, .. } if self.w.leave((c, p)) => (Need::Above(*role, value(*role, *flag).1), Role::Admin),
                    Piece::Grant { role: Role::None, .. } => (Need::Role(Role::Admin), Role::Admin),
                    Piece::Grant { role, .. } => (Need::Lets(*role), *role),
                    Piece::Content { needs } => (Need::Role(*needs), *needs),
                    Piece::Purge => (Need::Role(Role::Write), Role::Write),
                },
            };
            let given = self.w.record(a, on) && need.met((Role::Admin, Role::Admin))
                || out.iter().any(|&(g, p)| p.is_some_and(|p| self.w.on(g) == Some(on) && self.w.key(g) < k && self.w.grant((g, p)).is_some_and(|v| v.0 == a && v.1 > Role::None && need.met(value(v.1, v.2)))));
            if given && (self.v.taken.contains(&c) || self.ever(c) >= level) {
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

/// How a commit may get past a succession: it came in time; it is of what that gave, or after; a word.
enum Asked {
    InTime,
    /// By receipt alone: unless the succession's date takes it.
    Late(Node),
    Next,
    Word(Node),
}

impl Model<'_> {
    /// What each succession that replaces set `x` asks of commit `c` at level `l`, by the set it gave (spec/actors.md §4.2):
    /// none where it is no commit of that set's, or of what came of it.
    fn asked_by(&self, c: Id, x: usize, l: Role, how: Rivals, leave: bool, need: Need) -> Option<Vec<(usize, Vec<Asked>)>> {
        let com = &self.w.commits[c];
        let u = self.units.get(&com.author)?;
        let of = |x: usize| u.sets[x].keys.is_some_and(|k| k.best(&com.keys) >= l);
        let mine: Vec<usize> = (0..u.sets.len()).filter(|&y| of(y)).collect();
        if !mine.iter().any(|&y| u.came_at(y, x, l)) {
            return None;
        }
        let goes = |y: &usize| how != OWN || u.on.contains(y);
        let mut next: Vec<(bool, usize)> = u.after(x, false).into_iter().filter(goes).map(|y| (false, y)).collect();
        if l < Role::Admin && u.sets[x].keys.is_none_or(|k| k.best(&com.keys) < Role::Admin) {
            // under whole successions of all it came of, only the lower ones these name are asked about
            let over: Vec<Vec<usize>> = u.whole_of(x).into_iter().filter(|f| goes(f)).map(|f| u.after(f, false).into_iter().filter(goes).collect()).collect();
            let asked = |y: &usize| over.iter().any(|w| w.is_empty()) || over.iter().flatten().any(|&w| u.sets[w].names.contains(&u.sets[*y].by.unwrap()));
            next.extend(u.after(x, true).into_iter().filter(goes).filter(asked).map(|y| (true, y)));
        }
        if next.is_empty() {
            return of(x).then(Vec::new);
        }
        Some(next.into_iter().map(|(lower, y)| {
            let s = u.sets[y].by.unwrap();
            let own = of(x) || !lower && mine.iter().any(|&z| u.sets[z].lower && u.whole_of(z).intersection(&u.whole_of(x)).next().is_some());
            let got = self.v.held[&c];
            let mut ways = vec![];
            if own && got <= self.w.commits[s].ts && got < self.v.held[&s] {
                ways.push(Asked::InTime);
            } else if own && got < self.v.held[&s] {
                ways.push(Asked::Late(Node::Hides(s, self.w.on(c).unwrap(), need)));
            }
            if mine.iter().any(|&z| u.came_at(z, y, l)) {
                ways.push(Asked::Next);
            } else {
                for v in self.speakers(s, c) {
                    if self.w.commits[v].author == com.author {
                        ways.push(Asked::Word(Node::Own(v, c, l, need, None)));
                    } else if !leave {
                        ways.push(Asked::Word(Node::Own(v, c, l, need, Some(self.role_for(c, l)))));
                    }
                }
            }
            (y, ways)
        }).collect())
    }

    fn asked(&self, c: Id, x: usize, l: Role, leave: bool, need: Need) -> Vec<(usize, Vec<Asked>)> {
        self.asked_by(c, x, l, OWN, leave, need).unwrap_or_default()
    }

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

use Rivals::{Any as ANY, Own as OWN};

impl Build<'_> {
    fn n(&mut self, n: Node) -> usize {
        if let Some(&i) = self.nodes.get(&n) {
            return i;
        }
        let i = self.nodes.len();
        self.nodes.insert(n, i);
        self.case.needs.push(vec![]);
        self.case.strikes.push(matches!(n, Node::Takes(..) | Node::Hides(..)));
        if matches!(n, Node::Word(..) | Node::Pass(..) | Node::Own(..)) {
            self.case.words.insert(i);
        }
        if matches!(n, Node::Word(_, true, _)) {
            self.case.lists.insert(i);
        }
        self.todo.push(n);
        i
    }

    fn takes(&mut self, x: (Id, usize)) -> usize {
        self.n(if self.m.w.takes(x) { Node::Takes(x.0, x.1) } else { Node::Idle(x.0, x.1) })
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
                if w.key(r.0) < key {
                    if !list && !need.met(val(r)) {
                        cuts.push(Cut { by: self.n(Node::Takes(r.0, r.1)), but: vec![], with: vec![] });
                    }
                    continue;
                }
                if !w.lowers(r) || !leaves && need.met(val(r)) {
                    continue;
                }
                let with = if list { self.against(r, (x.0, Class::Asked, Role::Admin)).unwrap() } else { vec![] };
                if list && with.is_empty() {
                    continue;
                }
                let Some(but) = self.against(r, of.unwrap_or((x.0, Class::Asked, Role::Admin))) else { continue };
                cuts.push(Cut { by: self.n(Node::Takes(r.0, r.1)), but, with });
            }
            Way { by: g.map(|g| self.n(Node::Gives(g.0, g.1))), cuts }
        };
        if list {
            return vec![from(None)];
        }
        let mut out = vec![];
        if w.record(a, on) && need.met((Role::Admin, Role::Admin)) {
            out.push(from(None));
        }
        out.extend(acts.iter().filter(|&&g| w.gives(g) && w.key(g.0) < key && g.0 != x.0 && need.met(val(g))).map(|&g| from(Some(g))).collect::<Vec<_>>());
        out
    }

    fn sure(&mut self, n: Node) -> Vec<Way> {
        vec![Way { by: Some(self.n(n)), cuts: vec![] }]
    }

    /// Whose commit `c` is at level `l`, asked of set `x` (spec/actors.md §4.2). None: it is.
    fn pass(&mut self, c: Id, x: usize, l: Role, how: Rivals, leave: bool, need: Need) -> Vec<Vec<Way>> {
        let m = self.m;
        let Some(asked) = m.asked_by(c, x, l, how, leave, need) else { return vec![vec![]] };
        let mut out: Vec<(bool, Vec<Way>)> = vec![];
        for (y, ways) in asked {
            let lower = m.units[&m.w.commits[c].author].sets[y].lower;
            let ways: Vec<Way> = ways.into_iter().map(|a| match a {
                Asked::InTime => Way { by: None, cuts: vec![] },
                Asked::Late(n) => Way { by: None, cuts: vec![Cut { by: self.n(n), but: vec![], with: vec![] }] },
                Asked::Next => Way { by: Some(self.n(Node::Pass(c, y, l, how, leave, need))), cuts: vec![] },
                Asked::Word(n) => Way { by: Some(self.n(n)), cuts: vec![] },
            }).collect();
            match out.iter_mut().find(|o| how == ANY && o.0 == lower) {
                Some(o) => o.1.extend(ways),
                None => out.push((lower, ways)),
            }
        }
        out.into_iter().map(|x| x.1).collect()
    }

    fn mine(&mut self, c: Id, l: Role, how: Rivals, leave: bool, need: Need) -> Vec<Vec<Way>> {
        if self.m.v.taken.contains(&c) {
            return vec![];
        }
        vec![self.sure(Node::Pass(c, 0, l, how, leave, need))]
    }

    fn fill(&mut self, n: Node) {
        let w = self.m.w;
        let admin = Need::Role(Role::Admin);
        let needs = match n {
            Node::Gives(c, p) => {
                let (_, role, ..) = w.grant((c, p)).unwrap();
                let mut out = self.mine(c, role, OWN, false, Need::Lets(role));
                out.push(self.ways((c, Some(p)), w.on(c).unwrap(), w.key(c), Need::Lets(role), None, false));
                if role < Role::Admin {
                    // by an admin's word, or where the grant gives nothing
                    let word = self.takes((c, p));
                    let free = self.n(Node::Free(c, p));
                    out.push(vec![Way { by: Some(word), cuts: vec![] }, Way { by: Some(free), cuts: vec![] }]);
                }
                out
            }
            Node::Takes(c, p) | Node::Idle(c, p) => {
                let g = w.grant((c, p)).unwrap();
                let need = if w.leave((c, p)) { Need::Above(g.1, value(g.1, g.2).1) } else { admin };
                let mut out = self.mine(c, Role::Admin, OWN, w.leave((c, p)), if w.leave((c, p)) { Need::Role(Role::Sync) } else { need });
                out.push(self.ways((c, Some(p)), w.on(c).unwrap(), w.key(c), need, None, false));
                out
            }
            Node::Free(c, p) => {
                let has = self.n(Node::Has(c, p));
                vec![vec![Way { by: None, cuts: vec![Cut { by: has, but: vec![], with: vec![] }] }]]
            }
            Node::Has(c, p) => {
                // what (actor, thing) gives just before it
                let (actor, on, k) = (w.grant((c, p)).unwrap().0, w.on(c).unwrap(), w.key(c));
                let acts: Vec<(Id, usize)> = self.acts.iter().copied().filter(|&g| w.on(g.0) == Some(on) && w.grant(g).unwrap().0 == actor && w.key(g.0) < k).collect();
                let mut from = |g: Option<(Id, usize)>| {
                    let after = acts.iter().filter(|&&r| w.takes(r) && w.grant(r).unwrap().1 == Role::None && Some(r) != g && g.is_none_or(|g| w.key(g.0) < w.key(r.0)));
                    let cuts = after.map(|r| Cut { by: self.n(Node::Takes(r.0, r.1)), but: vec![], with: vec![] }).collect();
                    Way { by: g.map(|g| self.n(Node::Gives(g.0, g.1))), cuts }
                };
                let mut out = vec![];
                if w.record(actor, on) {
                    out.push(from(None));
                }
                out.extend(acts.iter().filter(|&&g| w.gives(g)).map(|&g| from(Some(g))).collect::<Vec<_>>());
                vec![out]
            }
            Node::Word(v, list, of) => {
                let on = w.on(v).unwrap();
                if list {
                    vec![self.ways((v, Some(0)), on, w.key(v), Need::Role(of.2), Some(of), true)]
                } else {
                    let mut out = self.mine(v, of.2, OWN, false, Need::Role(of.2));
                    out.push(self.ways((v, None), on, (w.commits[v].ts, 0, 0), Need::Role(of.2), Some(of), false));
                    out
                }
            }
            Node::Hides(s, on, need) => vec![self.ways((s, None), on, w.key(s), need, None, false)],
            Node::Pass(c, x, l, how, leave, need) => self.pass(c, x, l, how, leave, need),
            Node::Own(v, x, l, need, other) => match other {
                None => self.mine(v, l, OWN, false, need),
                Some(role) => {
                    // as the word of a vouch against a lowering, for what it names
                    let content = w.parts(x).iter().any(|p| matches!(p, Piece::Content { .. }));
                    vec![self.sure(Node::Word(v, false, if content { (v, Class::Listed, role.max(l)) } else { (x, Class::Asked, role.max(l)) }))]
                }
            },
            Node::Counts(c, p, r, how) => {
                let class = if matches!(w.parts(c)[p], Piece::Purge) { Class::Asked } else { Class::Kept };
                let mut out = vec![self.ways((c, Some(p)), w.on(c).unwrap(), (w.commits[c].ts, 0, 0), Need::Role(r), Some((c, class, r)), false)];
                out.extend(self.mine(c, r, how, false, Need::Role(r)));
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
            b.takes(x);
        }
        for &c in self.v.held.keys() {
            for (p, piece) in self.w.parts(c).iter().enumerate() {
                let roles: &[Role] = match piece {
                    Piece::Grant { .. } => &[],
                    Piece::Content { needs } => std::slice::from_ref(needs),
                    Piece::Purge => &[Role::Write, Role::Admin],
                };
                for &r in roles {
                    for how in [Rivals::Own, Rivals::All, Rivals::Any] {
                        b.n(Node::Counts(c, p, r, how));
                    }
                    b.n(Node::Pass(c, 0, r, OWN, false, Need::Role(r)));
                }
            }
            if self.w.on(c).is_some() {
                for p in (0..self.w.parts(c).len()).map(Some).chain([None]) {
                    if let Some((l, leave, need)) = self.asks(c, p) {
                        b.n(Node::Pass(c, 0, l, OWN, leave, need));
                    }
                }
                if self.w.words(c).is_some() {
                    // (what a succession takes of it by its date it takes, and is trusted for, whether or not anything asks yet)
                    for l in [Role::Read, Role::Write, Role::Admin] {
                        b.n(Node::Pass(c, 0, l, OWN, false, Need::Role(l)));
                        b.n(Node::Pass(c, 0, l, OWN, false, Need::Lets(l)));
                    }
                    b.n(Node::Pass(c, 0, Role::Admin, OWN, false, Need::Role(Role::Sync)));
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
                let mine = self.v.taken.contains(&c) || r.s.stands[r.nodes[&Node::Pass(c, 0, role, OWN, false, Need::Role(role))]];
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
        let i = *r.nodes.iter().find(|n| taking(*n.0) == Some(x)).unwrap().1;
        let mut v = self.v.clone();
        if !r.s.loops.iter().any(|l| l.contains(&i)) {
            for l in r.s.decided.iter().filter(|l| l.contains(&i)) {
                self.takings(&r, |i| l.contains(&i)).iter().for_each(|t| { v.trust.remove(t); });
            }
        }
        let m = Model::new(self.w, &v);
        let r = m.settled(true, &BTreeSet::from([x]));
        m.takings(&r, |i| r.s.stands[i])
    }

    /// The level that whose it is is asked at, whether as of a self-revoke, and what is needed of the grant: of a grant write by
    /// its part, or of a commit's words.
    fn asks(&self, c: Id, p: Option<usize>) -> Option<(Role, bool, Need)> {
        let Some(p) = p else { return Some((Role::Write, false, Need::Role(Role::Write))) };
        let g = self.w.grant((c, p))?;
        Some(if self.w.gives((c, p)) {
            (g.1.max(Role::Read), false, Need::Lets(g.1))
        } else if self.w.leave((c, p)) {
            (Role::Admin, true, Need::Role(Role::Sync))
        } else {
            (Role::Admin, false, Need::Role(Role::Admin))
        })
    }

    /// The role commits that could have applied and are not their authors' at a level an act or their words need.
    pub fn hidden(&self) -> Set {
        let r = self.read();
        self.could.iter().filter(|&&(c, p)| self.asks(c, p).is_some_and(|(l, leave, need)| {
            !self.v.taken.contains(&c) && !r.s.stands[r.nodes[&Node::Pass(c, 0, l, OWN, leave, need)]]
        })).map(|x| x.0).collect()
    }

    /// Those that may matter: none that lacks a word against a succession where an admin of its thing has spoken against that.
    pub fn unspoken(&self) -> Set {
        let r = self.read();
        let up = |n: Node| r.s.stands[r.nodes[&n]];
        // where admins of a thing have spoken: (the thing, the succession)
        let mut spoken: BTreeSet<(Tid, Id)> = BTreeSet::new();
        for &v in self.v.held.keys() {
            if let Some((names, against)) = self.w.words(v).filter(|_| up(Node::Word(v, false, (v, Class::Listed, Role::Admin)))) {
                spoken.extend(against.iter().filter(|_| !names.is_empty()).map(|&s| (self.w.on(v).unwrap(), s)));
            }
        }
        let over = |c: Id, l: Role, leave: bool, need: Need| {
            let on = self.w.on(c).unwrap();
            let u = &self.units[&self.w.commits[c].author];
            let (mut todo, mut seen) = (vec![0], BTreeSet::new());
            while let Some(x) = todo.pop() {
                if !seen.insert(x) {
                    continue;
                }
                // each succession asked of it there, that nothing answers
                for (y, ways) in self.asked(c, x, l, leave, need) {
                    if ways.iter().any(|w| matches!(w, Asked::InTime) || matches!(w, Asked::Late(n) if r.nodes.get(n).is_none_or(|&i| !r.s.stands[i] && !r.s.open[i]))) {
                        continue;
                    }
                    if ways.iter().any(|w| matches!(w, Asked::Next)) {
                        todo.push(y);
                    } else if !ways.iter().any(|w| matches!(w, Asked::Word(n) if up(*n))) && spoken.contains(&(on, u.sets[y].by.unwrap())) {
                        return true;
                    }
                }
            }
            false
        };
        self.could.iter().filter(|&&(c, p)| {
            let Some((l, leave, need)) = self.asks(c, p) else { return false };
            !self.v.taken.contains(&c) && !up(Node::Pass(c, 0, l, OWN, leave, need)) && !over(c, l, leave, need)
        }).map(|x| x.0).collect()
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
        Node::Hides(s, t, need) => Some((s, hiding(t, need))),
        _ => None,
    }
}

/// Past every part.
pub fn hiding(t: Tid, need: Need) -> usize {
    let k = match need {
        Need::Role(r) => r as usize,
        Need::Lets(r) => 5 + r as usize,
        Need::Above(..) => 0,
    };
    100 * (1 + t as usize) + k
}
