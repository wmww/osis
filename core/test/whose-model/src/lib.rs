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
    /// A grant with may-grant: its actor may give others up to that role.
    May(Actor, Role),
    /// A lowering to a role, and its list.
    Lower(Actor, Role, Set),
    /// Names, and the succession it answers: from here on, on T, what else its actor's other keys signed counts for nothing.
    Vouch(Set, Option<Id>),
    Text,
    Purge,
    /// A succession: the sets it replaces.
    Next(Set),
    /// A write succession: new write keys beside the admin key of the same admin set.
    Write(Id),
}
#[derive(Clone, Debug)]
pub struct Commit {
    pub author: Actor,
    /// The key set it is signed with (a succession: with each it replaces).
    pub set: Id,
    pub ts: u64,
    pub kind: Kind,
    /// Other ends of its author's keys that signed it too.
    pub more: Set,
    /// Signed with the write key of its set.
    pub low: bool,
    /// The successions its writer went by and the lowerings it held, as it states.
    pub knows: Set,
}
impl Commit {
    pub fn new(author: Actor, set: Id, ts: u64, kind: Kind) -> Commit { Commit { author, set, ts, kind, more: Set::new(), low: false, knows: Set::new() } }
}
/// Mends of the note's rules (notes/studies/whose-commit.md, Attacked). None on: the rules as they stand there.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mend {
    /// A name speaks only against the changes of keys and the lowerings that its writer had heard of; and of two answers to successions made apart neither ends
    /// the other.
    pub heard: bool,
    /// Writers: who may vouches as soon as it hears of a change of keys, and not once something has fallen.
    pub soon: bool,
    /// Writers: an admin closes every leave by a lowering of its own.
    pub close: bool,
    /// A name needs what it takes to do the same oneself: may-grant names a grant by may-grant, and a write key names no admin's act.
    pub same: bool,
    /// Writers sign with a key of each end they go by.
    pub each: bool,
    /// Keys are sealed to nobody whose role hangs on a commit that not every end of its author's signed and no name keeps.
    pub sure: bool,
}
impl Mend { pub const ALL: Mend = Mend { heard: true, soon: true, close: true, same: true, each: true, sure: true }; }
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
    /// Writers: nobody finds keys due by itself; only who puts somebody out replaces them.
    pub due: bool,
}
#[derive(Clone, Debug, Default)]
pub struct World {
    pub mint: Actor,
    pub commits: Vec<Commit>,
    pub off: Off,
    pub mend: Mend,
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
    /// What it was given as it first read T.
    pub first: Set,
    /// Behind an actor: its successions made by who is out. Of rivals, such a one is passed over.
    pub out: Set,
    /// Behind this actor: it goes by all ends by who is in, and not by what came first.
    pub mine: Option<Actor>,
    /// Read as its author's, whatever else.
    pub own: Set,
}
/// What an answer ends: texts and the like, grants by may-grant, admins' acts, leaves. It needs the role that those needed: of a leave, any.
pub type Class = u8;
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Node {
    /// It is its author's.
    Own(Id),
    Gives(Id),
    Takes(Id),
    /// Vouch v's answer, for acts or for texts.
    Ends(Id, Class),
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
    match n { Node::Takes(c) => Some((c, 0)), Node::Ends(v, a) => Some((v, 1 + a)), _ => None }
}

impl World {
    pub fn is_act(&self, c: Id) -> bool { self.commits[c].kind != Kind::Text }
    /// The role that it takes to do it, to speak for it, and to end it as its author.
    pub fn need(&self, c: Id) -> Role { if matches!(self.commits[c].kind, Kind::Give(..) | Kind::May(..) | Kind::Lower(..)) { Role::Admin } else { Role::Write } }
    pub fn class(&self, c: Id) -> Class { match self.commits[c].kind { _ if self.leaves(c) => 3, Kind::Give(_, l) | Kind::May(_, l) if l < Role::Admin => 1, _ if self.need(c) == Role::Admin => 2, _ => 0 } }
    pub fn is_next(&self, c: Id) -> bool { matches!(self.commits[c].kind, Kind::Next(_) | Kind::Write(_)) }
    pub fn sets(&self, c: Id) -> impl Iterator<Item = Id> + '_ { self.commits[c].more.iter().copied().chain([self.commits[c].set]) }
    /// Whether the writer of `v` had heard of succession `s`.
    pub fn speaks(&self, v: Id, s: Id) -> bool { self.commits[v].knows.iter().any(|&k| self.line(k).contains(&s)) }
    /// Whether `c` answers a succession made apart from `s`: of two such answers neither ends the other.
    fn apart(&self, c: Id, s: Id) -> bool { matches!(self.commits[c].kind, Kind::Vouch(_, Some(z)) if self.commits[z].author == self.commits[c].author && self.after(c, z) && !self.line(s).contains(&z)) }
    /// A leave: its author's own grant lowered.
    pub fn leaves(&self, c: Id) -> bool { matches!(self.commits[c].kind, Kind::Lower(a, ..) if a == self.commits[c].author) }
    /// The admin set that a set is of.
    pub fn of(&self, mut s: Id) -> Id { while s != FIRST { match self.commits[s].kind { Kind::Write(x) => s = x, _ => break } } s }
    /// Whether `c` is signed with keys of succession `s` or of one that came of it.
    pub fn after(&self, c: Id, s: Id) -> bool { self.sets(c).any(|x| self.line(x).contains(&s)) }
    pub fn names(&self, c: Id) -> Option<&Set> { match &self.commits[c].kind { Kind::Lower(_, _, l) | Kind::Vouch(l, _) => Some(l), _ => None } }
    /// What it waits for: the keys that signed it, and the acts and successions it names.
    fn needs(&self, c: Id) -> Set {
        let l = self.names(c).into_iter().flatten().copied().filter(|&x| self.is_act(x));
        let l = l.chain(self.sets(c).filter(|&x| x != FIRST));
        match &self.commits[c].kind { Kind::Vouch(_, Some(s)) => l.chain([*s]).collect(), Kind::Next(of) => l.chain(of.iter().copied().filter(|&x| x != FIRST)).collect(), Kind::Write(s) => l.chain((*s != FIRST).then_some(*s)).collect(), _ => l.collect() }
    }
    fn key(&self, c: Id) -> (u64, usize) { (self.commits[c].ts, c) }
    /// A set and all it came of.
    pub fn line(&self, s: Id) -> Set {
        let (mut out, mut todo) = (Set::new(), vec![s]);
        while let Some(s) = todo.pop() {
            if out.insert(s) && s != FIRST { match &self.commits[s].kind { Kind::Next(l) => todo.extend(l), Kind::Write(x) => todo.push(*x), _ => {} } }
        }
        out
    }
    /// The ends of an actor's keys that a node comes to, and the successions on the way.
    pub fn ends(&self, a: Actor, v: &View) -> (Set, Set) { self.ends_from(a, v, vec![FIRST], false) }
    /// The ends of its write keys: of each end, by the write successions in it.
    pub fn write_ends(&self, a: Actor, v: &View) -> (Set, Set) { let (e, w) = self.ends(a, v); let (x, y) = self.ends_from(a, v, e.into_iter().collect(), true); (x, &w | &y) }
    fn ends_from(&self, a: Actor, v: &View, mut todo: Vec<Id>, write: bool) -> (Set, Set) {
        let (mut ends, mut way) = (Set::new(), Set::new());
        while let Some(s) = todo.pop() {
            let mut next: Vec<Id> = v.held.keys().copied().filter(|&n| self.commits[n].author == a && match &self.commits[n].kind { Kind::Next(l) => !write && l.iter().any(|&x| self.of(x) == s), Kind::Write(x) => write && *x == s, _ => false }).collect();
            if next.iter().any(|n| !v.out.contains(n)) { next.retain(|n| !v.out.contains(n)); }
            if !self.off.first && v.mine != Some(a) && next.iter().any(|n| v.keys.contains(n)) { next.retain(|n| v.keys.contains(n)); }
            if next.is_empty() { ends.insert(s); }
            for n in next { if way.insert(n) { todo.push(n); } }
        }
        (ends, way)
    }
    pub fn actors(&self) -> BTreeSet<Actor> { self.commits.iter().map(|c| c.author).chain([self.mint]).collect() }

    /// A node takes `ids` as one batch.
    pub fn hear(&self, v: &mut View, at: u64, ids: &[Id]) {
        let ends = |v: &View| -> BTreeMap<Actor, [Set; 2]> { self.actors().into_iter().map(|a| (a, [self.ends(a, v).0, self.write_ends(a, v).0])).collect() };
        let was = ends(v);
        v.waits.extend(ids.iter().copied().filter(|i| !v.held.contains_key(i)));
        let mut new: Vec<Id> = vec![];
        while let Some(i) = v.waits.iter().copied().find(|&i| self.needs(i).iter().all(|x| v.held.contains_key(x) || self.off.ahead && !self.sets(i).any(|s| s == *x) && !self.is_next(*x))) {
            v.waits.remove(&i);
            v.held.insert(i, at);
            new.push(i);
        }
        let is = ends(v);
        let by = |e: &BTreeMap<Actor, [Set; 2]>, c: Id| { let (e, low) = (&e[&self.commits[c].author], self.commits[c].low); self.sets(c).any(|s| if low { e[1].contains(&s) } else { e[0].contains(&self.of(s)) }) };
        v.had.extend(new.iter().copied().filter(|&c| self.off.late || !v.read || by(&was, c) || by(&is, c)));
        if !v.read { v.first = new.iter().copied().collect(); }
        v.read = true;
        let r = self.read(v);
        v.trust = if self.off.trust { BTreeSet::new() } else { r.takings(|i| r.s.stands[i]) };
        v.keys = self.actors().into_iter().flat_map(|a| self.write_ends(a, v).1).collect();
        if self.off.stood { v.had = v.held.keys().copied().filter(|&c| v.had.contains(&c) && !self.is_act(c) || r.up(Node::Counts(c))).collect(); }
        v.counted.extend(v.held.keys().filter(|&&c| r.up(Node::Counts(c))));
    }
    pub fn read(&self, v: &View) -> Read { self.read_as(v, true, false) }
    /// `sure`: what not every end of its author's signed is its author's by names alone.
    pub fn read_as(&self, v: &View, trust: bool, sure: bool) -> Read {
        let mut b = Build { w: self, v, sure, nodes: BTreeMap::new(), case: Case::default(), todo: vec![] };
        for &c in v.held.keys() {
            b.n(Node::Counts(c));
            if matches!(self.commits[c].kind, Kind::Vouch(_, Some(s)) if v.held.contains_key(&s)) { for k in 0..4 { b.n(Node::Ends(c, k)); } }
        }
        while let Some(n) = b.todo.pop() { b.fill(n); }
        let of: BTreeSet<usize> = b.nodes.iter().filter(|x| trust && taking(*x.0).is_some_and(|t| v.trust.contains(&t))).map(|x| *x.1).collect();
        let s = b.case.settle(&|i| of.contains(&i));
        Read { nodes: b.nodes, s }
    }
    pub fn role(&self, v: &View, r: &Read, a: Actor) -> Role {
        let low = |k: (u64, usize)| v.held.keys().copied().filter(|&t| self.key(t) > k && r.up(Node::Takes(t))).filter_map(|t| match self.commits[t].kind { Kind::Lower(x, l, _) if x == a => Some(l), _ => None }).min().unwrap_or(Role::Admin);
        let first = if a == self.mint { low((0, 0)) } else { Role::None };
        v.held.keys().copied().filter_map(|g| match self.commits[g].kind { Kind::Give(x, l) | Kind::May(x, l) if x == a && r.up(Node::Gives(g)) => Some(l.min(low(self.key(g)))), _ => None }).max().unwrap_or(Role::None).max(first)
    }
    /// Whether a node seals the thing's key to actor `a` (rule 8).
    pub fn seals(&self, v: &View, a: Actor) -> bool {
        let r = self.read(v);
        if self.role(v, &r, a) < Role::Read { return false; }
        if self.mend.sure { return self.role(v, &self.read_as(v, true, true), a) >= Role::Read; }
        // (as written: a grant signed with replaced keys that nothing names)
        let named = |g: Id| v.held.keys().any(|&x| x != g && r.up(Node::Names(x, g)));
        let old = |g: Id| !self.sets(g).any(|s| self.ends(self.commits[g].author, v).0.contains(&self.of(s)));
        a == self.mint || v.held.keys().any(|&g| matches!(self.commits[g].kind, Kind::Give(x, l) | Kind::May(x, l) if x == a && l >= Role::Read) && r.up(Node::Gives(g)) && (!old(g) || named(g)))
    }
}

struct Build<'a> { w: &'a World, v: &'a View, sure: bool, nodes: BTreeMap<Node, usize>, case: Case, todo: Vec<Node> }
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
        if self.sure && !(if com.low { w.write_ends(com.author, self.v) } else { w.ends(com.author, self.v) }).0.iter().all(|&e| w.sets(c).any(|s| s == e || !com.low && w.of(s) == w.of(e))) { return vec![]; }
        let mut cuts = vec![];
        for v in self.held() {
            let Kind::Vouch(ref l, Some(s)) = w.commits[v].kind else { continue };
            // (as a lowering's list: what it names it does not end)
            if l.contains(&c) || w.off.answers || v == c || !self.v.held.contains_key(&s) || w.commits[s].author != com.author || w.after(c, s) || !com.low && matches!(w.commits[s].kind, Kind::Write(_)) { continue; }
            cuts.push(Cut { by: self.n(Node::Ends(v, w.class(c))), but: vec![], with: vec![] });
        }
        vec![Way { by: None, cuts }]
    }
    /// The ways the author of `c` has `need` at it; `may`: with may-grant.
    fn has(&mut self, c: Id, need: Role, may: bool) -> Vec<Way> { if self.w.commits[c].low && need == Role::Admin { vec![] } else { self.ways(c, need, may) } }
    /// As `has`, by whatever key.
    fn ways(&mut self, c: Id, need: Role, may: bool) -> Vec<Way> {
        let (w, a, key) = (self.w, self.w.commits[c].author, self.w.key(c));
        let held = self.held();
        let mut out = vec![];
        let gives: Vec<Option<Id>> = (a == w.mint && !may).then_some(None).into_iter().chain(held.iter().copied().filter(|&g| w.key(g) < key && match w.commits[g].kind { Kind::Give(x, l) => x == a && l >= need && !may, Kind::May(x, l) => x == a && l >= need, _ => false }).map(Some)).collect();
        for g in gives {
            let admin = g.is_none_or(|g| matches!(w.commits[g].kind, Kind::Give(_, Role::Admin)));
            let mut cuts = vec![];
            for &t in &held {
                let Kind::Lower(x, l, n) = &w.commits[t].kind else { continue };
                // (a leave by one who was no admin takes nothing that one gave, and no other leave)
                let own = w.leaves(t) && !admin && (may || w.leaves(c));
                if t == c || own || *x != a || !(*l < need || may || w.leaves(c)) || w.key(t) > key && n.contains(&c) || g.is_some_and(|g| w.key(t) < w.key(g)) { continue; }
                let but = if w.key(t) < key { vec![] } else { self.speakers(c).into_iter().filter(|&v| w.key(v) > w.key(t) && (!w.mend.heard || w.commits[v].knows.contains(&t))).map(|v| self.n(Node::Names(v, c))).collect() };
                cuts.push(Cut { by: self.n(Node::Takes(t)), but, with: vec![] });
            }
            out.push(Way { by: g.map(|g| self.n(Node::Gives(g))), cuts });
        }
        out
    }
    /// The ways the author of `c` may do what is of class `k`.
    fn can(&mut self, c: Id, k: Class) -> Vec<Way> {
        let mut l = self.has(c, [Role::Write, Role::Admin, Role::Admin, Role::Sync][k as usize], false);
        if k == 1 { l.extend(self.has(c, Role::Read, true)); }
        l
    }
    fn fill(&mut self, n: Node) {
        let w = self.w;
        let needs = match n {
            Node::Own(c) if self.v.own.contains(&c) => vec![],
            // asked about each change by itself: it came in time for it, and no answer to that ended it, or a name speaks against that
            Node::Own(c) if w.mend.heard => {
                let (com, v) = (&w.commits[c], self.v);
                let ends = if com.low { w.write_ends(com.author, v) } else { w.ends(com.author, v) }.0;
                let asks: Set = ends.into_iter().flat_map(|e| w.line(e)).filter(|&s| s != FIRST && !w.after(c, s) && (com.low || !matches!(w.commits[s].kind, Kind::Write(_)))).collect();
                let (says, held) = (self.speakers(c), self.held());
                asks.into_iter().map(|s| {
                    let mut l: Vec<Way> = says.iter().filter(|&&x| w.speaks(x, s)).flat_map(|&x| self.by(Node::Names(x, c))).collect();
                    if !self.sure && !w.off.had && (v.first.contains(&c) || v.held[&c] <= v.held[&s]) {
                        let ends = held.iter().filter(|&&x| !w.off.answers && matches!(&w.commits[x].kind, Kind::Vouch(n, Some(z)) if *z == s && !n.contains(&c)) && !w.apart(c, s));
                        let cuts = ends.map(|&x| Cut { by: self.n(Node::Ends(x, w.class(c))), but: vec![], with: vec![] }).collect();
                        l.push(Way { by: None, cuts });
                    }
                    l
                }).collect()
            }
            Node::Own(c) => {
                let mut l = self.had(c);
                for v in self.speakers(c) { l.extend(self.by(Node::Names(v, c))); }
                vec![l]
            }
            Node::Takes(c) if w.leaves(c) => vec![self.by(Node::Own(c)), self.has(c, Role::Sync, false)],
            Node::Gives(c) | Node::Takes(c) => vec![self.by(Node::Own(c)), self.can(c, w.class(c))],
            Node::Ends(v, k) => {
                let Kind::Vouch(_, Some(s)) = w.commits[v].kind else { unreachable!() };
                let own = w.commits[s].author == w.commits[v].author;
                if !own && !w.off.anyone { vec![vec![]] } else { vec![self.by(Node::Own(v)), self.can(v, if own { k } else { 2 })] }
            }
            Node::Names(v, c) => {
                let list = matches!(w.commits[v].kind, Kind::Lower(..));
                // (as written the level of the key that signed the name is not asked)
                let ways = if w.mend.same { self.can(v, w.class(c).min(2)) } else { self.ways(v, w.need(c), false) };
                let mut l = vec![self.by(Node::Own(v)), ways];
                if list { l.push(self.by(Node::Takes(v))); }
                l
            }
            Node::Counts(c) => match &w.commits[c].kind {
                Kind::Next(_) | Kind::Write(_) => vec![vec![]],
                Kind::Give(..) | Kind::May(..) => vec![self.by(Node::Gives(c))],
                Kind::Lower(..) => vec![self.by(Node::Takes(c))],
                _ => vec![self.by(Node::Own(c)), self.has(c, Role::Write, false)],
            },
        };
        let i = self.nodes[&n];
        self.case.needs[i] = needs;
    }
}
