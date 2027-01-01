//! One thing T, actors whose keys are replaced, and how a node reads T (notes/studies/whose-commit.md). What upholds and strikes what is
//! settled by roles-model's `Case`, which knows nothing of grants or keys.
use roles_model::case::{Case, Cut, Settled, Way};
pub use roles_model::{Rng, Role};
use std::collections::{BTreeMap, BTreeSet};

pub mod play;

pub type Id = usize;
pub type Set = BTreeSet<Id>;
pub type Actor = u32;
/// An actor's first key set; any other goes by the succession that gave it.
pub const FIRST: Id = Id::MAX;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Give(Actor, Role),
    /// A lowering to a role, and its list.
    Lower(Actor, Role, Set),
    /// Names, and the succession it answers: from here on, on T, what else its actor's other keys signed counts for nothing.
    Vouch(Set, Option<Id>),
    Text,
    Purge,
    /// A succession: the sets it replaces.
    Next(Set),
}
#[derive(Clone, Debug)]
pub struct Commit {
    pub author: Actor,
    /// The key set it is signed with (a succession: with each it replaces).
    pub set: Id,
    pub ts: u64,
    pub kind: Kind,
}
/// Rules left out, each a planted fault.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Off {
    /// What a node had before the new keys says nothing: names alone.
    pub had: bool,
    /// What stood in the last reading is had, a vouched one too.
    pub stood: bool,
    /// An answer ends nothing.
    pub answers: bool,
    /// What comes by replaced keys after the new ones is taken as had.
    pub late: bool,
    /// What names an act that is not held does not wait for it.
    pub ahead: bool,
    /// Another admin answers for an actor too.
    pub anyone: bool,
    /// Nothing is trusted.
    pub trust: bool,
    /// Writers: an actor of which nothing by older keys is held answers nothing.
    pub idle: bool,
    /// Writers: what came after the date of the new keys is vouched for.
    pub dates: bool,
    /// Of rival successions, one had first is as any.
    pub first: bool,
}
#[derive(Clone, Debug, Default)]
pub struct World {
    pub mint: Actor,
    pub commits: Vec<Commit>,
    pub off: Off,
}
#[derive(Clone, Debug, Default)]
pub struct View {
    pub held: BTreeMap<Id, u64>,
    /// Waiting for an act or a succession they name.
    pub waits: Set,
    /// Had as their author's own: taken while the node went by the keys that signed them, or as it first read T.
    pub had: Set,
    /// The successions gone by.
    pub keys: Set,
    pub trust: BTreeSet<(Id, u8)>,
    /// What counted at the end of some batch.
    pub counted: Set,
    pub read: bool,
    /// Behind an actor: its successions made by who is out. Of rivals, such a one is passed over.
    pub out: Set,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Node {
    /// It is its author's.
    Own(Id),
    Gives(Id),
    Takes(Id),
    /// Vouch v's answer, for acts or for texts.
    Ends(Id, bool),
    /// v's name for c.
    Names(Id, Id),
    Counts(Id),
}
pub struct Read {
    pub nodes: BTreeMap<Node, usize>,
    pub s: Settled,
}
impl Read {
    pub fn up(&self, n: Node) -> bool { self.nodes.get(&n).is_some_and(|&i| self.s.stands[i]) }
    fn takings(&self, ok: impl Fn(usize) -> bool) -> BTreeSet<(Id, u8)> { self.nodes.iter().filter(|x| ok(*x.1)).filter_map(|x| taking(*x.0)).collect() }
    pub fn open(&self) -> Vec<Set> { self.s.loops.iter().map(|l| self.takings(|i| l.contains(&i)).into_iter().map(|x| x.0).collect()).collect() }
    /// The forks that trust settled.
    pub fn decided(&self) -> Vec<Set> { self.s.decided.iter().map(|l| self.takings(|i| l.contains(&i)).into_iter().map(|x| x.0).collect()).collect() }
}
fn taking(n: Node) -> Option<(Id, u8)> {
    match n { Node::Takes(c) => Some((c, 0)), Node::Ends(v, a) => Some((v, 1 + a as u8)), _ => None }
}

impl World {
    pub fn is_act(&self, c: Id) -> bool { self.commits[c].kind != Kind::Text }
    /// The role that it takes to do it, to speak for it, and to end it as its author.
    pub fn need(&self, c: Id) -> Role { if matches!(self.commits[c].kind, Kind::Give(..) | Kind::Lower(..)) { Role::Admin } else { Role::Write } }
    pub fn names(&self, c: Id) -> Option<&Set> { match &self.commits[c].kind { Kind::Lower(_, _, l) | Kind::Vouch(l, _) => Some(l), _ => None } }
    /// What it waits for: the keys that signed it, and the acts and successions it names.
    fn needs(&self, c: Id) -> Set {
        let l = self.names(c).into_iter().flatten().copied().filter(|&x| self.is_act(x));
        let l = l.chain((self.commits[c].set != FIRST).then_some(self.commits[c].set));
        match &self.commits[c].kind { Kind::Vouch(_, Some(s)) => l.chain([*s]).collect(), Kind::Next(of) => l.chain(of.iter().copied().filter(|&x| x != FIRST)).collect(), _ => l.collect() }
    }
    fn key(&self, c: Id) -> (u64, usize) { (self.commits[c].ts, c) }
    /// A set and all it came of.
    pub fn line(&self, s: Id) -> Set {
        let (mut out, mut todo) = (Set::new(), vec![s]);
        while let Some(s) = todo.pop() {
            if out.insert(s) && s != FIRST { if let Kind::Next(l) = &self.commits[s].kind { todo.extend(l); } }
        }
        out
    }
    /// The ends of an actor's keys that a node comes to, and the successions on the way.
    pub fn ends(&self, a: Actor, v: &View) -> (Set, Set) {
        let (mut ends, mut way, mut todo) = (Set::new(), Set::new(), vec![FIRST]);
        while let Some(s) = todo.pop() {
            let mut next: Vec<Id> = v.held.keys().copied().filter(|&n| self.commits[n].author == a && matches!(&self.commits[n].kind, Kind::Next(l) if l.contains(&s))).collect();
            if next.iter().any(|n| !v.out.contains(n)) { next.retain(|n| !v.out.contains(n)); }
            if !self.off.first && next.iter().any(|n| v.keys.contains(n)) { next.retain(|n| v.keys.contains(n)); }
            if next.is_empty() { ends.insert(s); }
            for n in next { if way.insert(n) { todo.push(n); } }
        }
        (ends, way)
    }
    pub fn actors(&self) -> BTreeSet<Actor> { self.commits.iter().map(|c| c.author).chain([self.mint]).collect() }

    /// A node takes `ids` as one batch.
    pub fn hear(&self, v: &mut View, at: u64, ids: &[Id]) {
        let ends = |v: &View| -> BTreeMap<Actor, Set> { self.actors().into_iter().map(|a| (a, self.ends(a, v).0)).collect() };
        let was = ends(v);
        v.waits.extend(ids.iter().copied().filter(|i| !v.held.contains_key(i)));
        let mut new: Vec<Id> = vec![];
        while let Some(i) = v.waits.iter().copied().find(|&i| self.needs(i).iter().all(|x| v.held.contains_key(x) || self.off.ahead && self.commits[i].set != *x && !matches!(self.commits[*x].kind, Kind::Next(_)))) {
            v.waits.remove(&i);
            v.held.insert(i, at);
            new.push(i);
        }
        let is = ends(v);
        let by = |e: &BTreeMap<Actor, Set>, c: Id| e[&self.commits[c].author].contains(&self.commits[c].set);
        v.had.extend(new.iter().copied().filter(|&c| self.off.late || !v.read || by(&was, c) || by(&is, c)));
        v.read = true;
        let r = self.read(v);
        v.trust = if self.off.trust { BTreeSet::new() } else { r.takings(|i| r.s.stands[i]) };
        v.keys = self.actors().into_iter().flat_map(|a| self.ends(a, v).1).collect();
        if self.off.stood { v.had = v.held.keys().copied().filter(|&c| v.had.contains(&c) && !self.is_act(c) || r.up(Node::Counts(c))).collect(); }
        v.counted.extend(v.held.keys().filter(|&&c| r.up(Node::Counts(c))));
    }
    pub fn read(&self, v: &View) -> Read { self.read_as(v, true) }
    pub fn read_as(&self, v: &View, trust: bool) -> Read {
        let mut b = Build { w: self, v, nodes: BTreeMap::new(), case: Case::default(), todo: vec![] };
        for &c in v.held.keys() {
            b.n(Node::Counts(c));
            if matches!(self.commits[c].kind, Kind::Vouch(_, Some(s)) if v.held.contains_key(&s)) { b.n(Node::Ends(c, true)); b.n(Node::Ends(c, false)); }
        }
        while let Some(n) = b.todo.pop() { b.fill(n); }
        let of: BTreeSet<usize> = b.nodes.iter().filter(|x| trust && taking(*x.0).is_some_and(|t| v.trust.contains(&t))).map(|x| *x.1).collect();
        let s = b.case.settle(&|i| of.contains(&i));
        Read { nodes: b.nodes, s }
    }
    pub fn role(&self, v: &View, r: &Read, a: Actor) -> Role {
        let low = |k: (u64, usize)| v.held.keys().copied().filter(|&t| self.key(t) > k && r.up(Node::Takes(t))).filter_map(|t| match self.commits[t].kind { Kind::Lower(x, l, _) if x == a => Some(l), _ => None }).min().unwrap_or(Role::Admin);
        let first = if a == self.mint { low((0, 0)) } else { Role::None };
        v.held.keys().copied().filter_map(|g| match self.commits[g].kind { Kind::Give(x, l) if x == a && r.up(Node::Gives(g)) => Some(l.min(low(self.key(g)))), _ => None }).max().unwrap_or(Role::None).max(first)
    }
}

struct Build<'a> { w: &'a World, v: &'a View, nodes: BTreeMap<Node, usize>, case: Case, todo: Vec<Node> }
impl Build<'_> {
    fn n(&mut self, n: Node) -> usize {
        if let Some(&i) = self.nodes.get(&n) { return i; }
        let i = self.nodes.len();
        self.nodes.insert(n, i);
        self.case.needs.push(vec![]);
        self.case.strikes.push(taking(n).is_some());
        self.todo.push(n);
        i
    }
    fn by(&mut self, n: Node) -> Vec<Way> { vec![Way { by: Some(self.n(n)), cuts: vec![] }] }
    fn held(&self) -> Vec<Id> { self.v.held.keys().copied().collect() }
    fn speakers(&self, c: Id) -> Vec<Id> { self.held().into_iter().filter(|&v| v != c && self.w.names(v).is_some_and(|l| l.contains(&c))).collect() }
    /// Had, and not ended by an answer.
    fn had(&mut self, c: Id) -> Vec<Way> {
        let (w, com) = (self.w, &self.w.commits[c]);
        if w.off.had {
            return if w.ends(com.author, self.v).0.contains(&com.set) { vec![Way { by: None, cuts: vec![] }] } else { vec![] };
        }
        if !self.v.had.contains(&c) { return vec![]; }
        let mut cuts = vec![];
        for v in self.held() {
            let Kind::Vouch(ref l, Some(s)) = w.commits[v].kind else { continue };
            // (as a lowering's list: what it names it does not end)
            if l.contains(&c) || w.off.answers || v == c || !self.v.held.contains_key(&s) || w.commits[s].author != com.author || w.line(com.set).contains(&s) { continue; }
            cuts.push(Cut { by: self.n(Node::Ends(v, w.need(c) == Role::Admin)), but: vec![], with: vec![] });
        }
        vec![Way { by: None, cuts }]
    }
    /// The ways the author of `c` has `need` at it.
    fn has(&mut self, c: Id, need: Role) -> Vec<Way> {
        let (w, a, key) = (self.w, self.w.commits[c].author, self.w.key(c));
        let held = self.held();
        let mut out = vec![];
        let gives: Vec<Option<Id>> = (a == w.mint).then_some(None).into_iter().chain(held.iter().copied().filter(|&g| w.key(g) < key && matches!(w.commits[g].kind, Kind::Give(x, l) if x == a && l >= need)).map(Some)).collect();
        for g in gives {
            let mut cuts = vec![];
            for &t in &held {
                if t == c || !matches!(&w.commits[t].kind, Kind::Lower(x, l, n) if *x == a && *l < need && !(w.key(t) > key && n.contains(&c))) || g.is_some_and(|g| w.key(t) < w.key(g)) { continue; }
                let but = if w.key(t) < key { vec![] } else { self.speakers(c).into_iter().filter(|&v| w.key(v) > w.key(t)).map(|v| self.n(Node::Names(v, c))).collect() };
                cuts.push(Cut { by: self.n(Node::Takes(t)), but, with: vec![] });
            }
            out.push(Way { by: g.map(|g| self.n(Node::Gives(g))), cuts });
        }
        out
    }
    fn fill(&mut self, n: Node) {
        let w = self.w;
        let act = |k: &Kind| matches!(k, Kind::Give(..) | Kind::Lower(..));
        let needs = match n {
            Node::Own(c) => {
                let mut l = self.had(c);
                for v in self.speakers(c) { l.extend(self.by(Node::Names(v, c))); }
                vec![l]
            }
            Node::Gives(c) | Node::Takes(c) => vec![self.by(Node::Own(c)), self.has(c, Role::Admin)],
            Node::Ends(v, acts) => {
                let Kind::Vouch(_, Some(s)) = w.commits[v].kind else { unreachable!() };
                let own = w.commits[s].author == w.commits[v].author;
                if !own && !w.off.anyone { vec![vec![]] } else { vec![self.by(Node::Own(v)), self.has(v, if acts || !own { Role::Admin } else { Role::Write })] }
            }
            Node::Names(v, c) => {
                let list = matches!(w.commits[v].kind, Kind::Lower(..));
                let mut l = vec![self.by(Node::Own(v)), self.has(v, w.need(c))];
                if list { l.push(self.by(Node::Takes(v))); }
                l
            }
            Node::Counts(c) => match &w.commits[c].kind {
                Kind::Next(_) => vec![vec![]],
                Kind::Give(..) => vec![self.by(Node::Gives(c))],
                k if act(k) => vec![self.by(Node::Takes(c))],
                _ => vec![self.by(Node::Own(c)), self.has(c, Role::Write)],
            },
        };
        let i = self.nodes[&n];
        self.case.needs[i] = needs;
    }
}
