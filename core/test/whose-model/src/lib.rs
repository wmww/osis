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
    /// Names, and the succession it answers: what its author signed with older keys, and it does not name, ends.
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
    /// What its names are against: the successions and the lowerings its writer held.
    pub knows: Set,
}
impl Commit {
    pub fn new(author: Actor, set: Id, ts: u64, kind: Kind) -> Commit { Commit { author, set, ts, kind, more: Set::new(), low: false, knows: Set::new() } }
}
/// Rules left out, each a planted fault.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Off {
    /// A role commit by replaced keys that nobody spoke for falls.
    pub falls: bool,
    /// It counts.
    pub counts: bool,
    /// It counts where it was had, and nothing shows that.
    pub local: bool,
    /// Takings alone are in question; any other falls.
    pub takings: bool,
    /// An answer ends nothing.
    pub answers: bool,
    /// What names an act that is not held does not wait for it.
    pub ahead: bool,
    /// A name speaks against every change, heard of or not.
    pub heard: bool,
    /// A name asks for the role of an admin where the like takes may-grant, and not for the level of the key.
    pub level: bool,
    /// An actor names its own commits only where it has the role.
    pub own: bool,
    /// Who comes new takes no side from who let it in.
    pub guest: bool,
    /// Nothing is trusted.
    pub trust: bool,
    /// Of rival successions, one had first is as any.
    pub first: bool,
    /// Writers: with a key of one end alone.
    pub each: bool,
    /// Writers: another actor's commits only once they have fallen.
    pub late: bool,
    /// Writers: what came after the date of the change is vouched for.
    pub dates: bool,
    /// Writers: a succession of an actor that had no role here as it came is asked by its date too.
    pub relay: bool,
    /// Writers: nobody finds keys due by itself; only who puts somebody out replaces them.
    pub due: bool,
}
#[derive(Clone, Debug, Default)]
pub struct World {
    pub mint: Actor,
    pub commits: Vec<Commit>,
    /// Of each grant, the role commits that stood in its writer's reading.
    pub basis: BTreeMap<Id, Set>,
    pub off: Off,
}
#[derive(Clone, Debug, Default)]
pub struct View {
    /// As whom it reads T.
    pub me: Option<Actor>,
    pub held: BTreeMap<Id, u64>,
    /// Waiting for an act or a succession they name, or for the keys that signed them.
    pub waits: Set,
    /// Its side: the successions gone by; the takings trusted; and of each role commit whether it is its author's (8) or not (9).
    pub keys: Set,
    pub trust: BTreeSet<(Id, u8)>,
    /// What counted at the end of some batch.
    pub counted: Set,
    /// The successions whose author had no role on T as they came.
    pub idle: Set,
    /// Behind an actor: its successions made by who is out. Of rivals, such a one is passed over.
    pub out: Set,
    /// Behind this actor: it goes by all ends by who is in, and not by what came first.
    pub mine: Option<Actor>,
    /// Written by somebody in, as the actor path shows who is behind their author.
    pub own: Set,
    /// Steps after which it read otherwise than who holds the same and has no side, and no fork was shown.
    pub strays: usize,
}
/// What an answer ends: texts and the like, grants by may-grant, admins' acts, leaves. It needs the role that those needed: of a leave, any.
pub type Class = u8;
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Node {
    /// It is its author's.
    Own(Id),
    /// That c is its author's though succession s replaced what signed it, and that it is not: a fork until somebody speaks.
    Keeps(Id, Id),
    Spent(Id, Id),
    Gives(Id),
    Takes(Id),
    /// Vouch v's answer, for acts or for texts.
    Ends(Id, Class),
    /// v's name for c, by the role it takes to do the like; and by being the same author's, which says only whose c is.
    Names(Id, Id),
    Mine(Id, Id),
    Counts(Id),
}
pub struct Read {
    pub nodes: BTreeMap<Node, usize>,
    pub s: Settled,
    /// The commits in question of which the node has a side.
    pub sides: Set,
    /// What no side changes.
    pub idle: Set,
}
impl Read {
    pub fn up(&self, n: Node) -> bool { self.nodes.get(&n).is_some_and(|&i| self.s.stands[i]) }
    fn takings(&self, ok: impl Fn(usize) -> bool) -> BTreeSet<(Id, u8)> { self.nodes.iter().filter(|x| ok(*x.1)).filter_map(|x| taking(*x.0)).collect() }
    fn forks(&self, l: &[Vec<usize>], idle: &dyn Fn(Id) -> bool) -> Vec<Set> {
        l.iter().map(|l| self.takings(|i| l.contains(&i))).filter(|l| !l.iter().all(|x| x.1 >= 8 && idle(x.0))).map(|l| l.into_iter().map(|x| x.0).collect()).collect()
    }
    pub fn open(&self) -> Vec<Set> { self.forks(&self.s.loops, &|c| !self.s.open[self.nodes[&Node::Counts(c)]]) }
    /// The forks that its side settled.
    pub fn decided(&self) -> Vec<Set> { self.forks(&self.s.decided, &|c| self.idle.contains(&c)).into_iter().chain(self.sides.iter().filter(|c| !self.idle.contains(c)).map(|&c| [c].into())).collect() }
}
fn taking(n: Node) -> Option<(Id, u8)> {
    match n { Node::Takes(c) => Some((c, 0)), Node::Ends(v, a) => Some((v, 1 + a)), Node::Keeps(c, _) => Some((c, 8)), Node::Spent(c, _) => Some((c, 9)), _ => None }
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

    /// The successions that commit `c` is asked about: each that replaced keys which those that signed it are or came of, and they did not come of.
    pub fn asks(&self, v: &View, c: Id) -> Set {
        let com = &self.commits[c];
        let line: Set = self.sets(c).flat_map(|s| self.line(s)).collect();
        v.held.keys().copied().filter(|&s| self.commits[s].author == com.author && !line.contains(&s) && match &self.commits[s].kind { Kind::Next(l) => l.iter().any(|&x| line.contains(&self.of(x))), Kind::Write(x) => com.low && line.contains(x), _ => false }).collect()
    }
    /// Signed with a key of each end that the node goes by.
    fn passes(&self, v: &View, c: Id) -> bool {
        let com = &self.commits[c];
        let e = if com.low { self.write_ends(com.author, v) } else { self.ends(com.author, v) }.0;
        e.iter().all(|&e| self.sets(c).any(|s| s == e || !com.low && self.of(s) == self.of(e)))
    }
    fn role_commit(&self, c: Id) -> bool { !self.is_next(c) && !matches!(self.commits[c].kind, Kind::Text | Kind::Purge) }

    /// A node takes `ids` as one batch.
    pub fn hear(&self, v: &mut View, at: u64, ids: &[Id]) {
        v.waits.extend(ids.iter().copied().filter(|i| !v.held.contains_key(i)));
        let mut new = vec![];
        let r = self.read(v);
        let role: BTreeMap<Actor, Role> = self.actors().into_iter().map(|a| (a, self.role(v, &r, a))).collect();
        while let Some(i) = v.waits.iter().copied().find(|&i| self.needs(i).iter().all(|x| v.held.contains_key(x) || self.off.ahead && !self.sets(i).any(|s| s == *x) && !self.is_next(*x))) {
            v.waits.remove(&i);
            v.held.insert(i, at);
            new.push(i);
            if self.is_next(i) && role[&self.commits[i].author] == Role::None { v.idle.insert(i); }
        }
        // (what comes to who went by other keys already is on the other side; but behind the author what somebody in wrote is not)
        for &i in v.held.keys().filter(|&&i| self.role_commit(i)) {
            let asks = self.asks(v, i);
            if v.own.contains(&i) { v.trust.remove(&(i, 9)); v.trust.insert((i, 8)); } else if new.contains(&i) && asks.iter().any(|s| v.keys.contains(s)) && !self.passes(v, i) { v.trust.insert((i, 9)); }
        }
        if !self.off.guest { self.let_in(v); }
        let r = self.read(v);
        let was = std::mem::take(&mut v.trust);
        if !self.off.trust {
            v.trust = r.takings(|i| r.s.stands[i]).into_iter().filter(|x| x.1 < 8).collect();
            for &c in v.held.keys().filter(|&&c| self.role_commit(c)) {
                let l: Vec<(bool, bool)> = self.asks(v, c).into_iter().map(|s| r.nodes.get(&Node::Keeps(c, s)).map_or((false, false), |&i| (r.s.stands[i], r.s.open[i]))).collect();
                let side = if l.iter().any(|x| !x.0 && !x.1) { 9 } else if l.iter().all(|x| x.0) { 8 } else { continue };
                // (a name keeps it for as long as it stands, and gives no side)
                v.trust.insert((c, if was.contains(&(c, 9)) && side == 8 && !l.is_empty() { 9 } else { side }));
            }
        }
        v.keys = self.actors().into_iter().flat_map(|a| self.write_ends(a, v).1).collect();
        v.counted.extend(v.held.keys().filter(|&&c| r.up(Node::Counts(c))));
        v.strays += !self.converges(v) as usize;
    }
    /// Who has no side takes that of who let it in, as the basis of the grants to it has it: what each of them reaches stands, what none does not.
    fn let_in(&self, v: &mut View) {
        let Some(me) = v.me else { return };
        let r = self.read(v);
        let open: Set = r.nodes.iter().filter_map(|(n, &i)| match n { Node::Keeps(c, _) if r.s.open[i] => Some(*c), _ => None }).collect();
        let could = |g: Id| { let a = self.commits[g].author; a == self.mint || v.held.keys().any(|&x| self.key(x) < self.key(g) && matches!(self.commits[x].kind, Kind::Give(b, Role::Admin) | Kind::May(b, _) if b == a)) };
        let to: Vec<Id> = v.held.keys().copied().filter(|&g| matches!(self.commits[g].kind, Kind::Give(a, l) | Kind::May(a, l) if a == me && l >= Role::Read) && could(g)).collect();
        if to.is_empty() { return; }
        for c in open {
            let n = to.iter().filter(|&&d| d == c || self.basis.get(&d).is_some_and(|b| b.contains(&c))).count();
            if n == to.len() || n == 0 { v.trust.insert((c, if n > 0 { 8 } else { 9 })); }
        }
    }
    /// Whether the actors' keys are forked, by all that is held.
    pub fn rivals(&self, v: &View) -> bool { let n = View { held: v.held.clone(), ..View::default() }; self.actors().into_iter().any(|a| self.ends(a, &n).0.len() > 1 || self.write_ends(a, &n).0.len() > 1) }
    /// Where no fork is shown, who holds the same and has no side reads the same.
    pub fn converges(&self, v: &View) -> bool {
        let r = self.read(v);
        if !r.open().is_empty() || !r.decided().is_empty() || self.rivals(v) { return true; }
        let n = self.read(&View { held: v.held.clone(), ..View::default() });
        n.open().is_empty() && v.held.keys().all(|&c| r.up(Node::Counts(c)) == n.up(Node::Counts(c)))
    }
    /// A fork is shown: of T, or of an actor's keys.
    pub fn shown(&self, v: &View) -> bool { let r = self.read(v); !r.open().is_empty() || !r.decided().is_empty() || self.rivals(v) }
    pub fn read(&self, v: &View) -> Read {
        let s = self.read_on(v);
        let sides: Set = v.held.keys().copied().filter(|&c| self.role_commit(c) && !self.asks(v, c).is_empty() && self.side(v, c).is_some()).collect();
        let none = (!sides.is_empty() || !s.s.loops.is_empty() || !s.s.decided.is_empty()).then(|| self.read_on(&View { held: v.held.clone(), ..View::default() }));
        let idle = none.as_ref().map(|n| {
            let open = |x: Node| n.nodes.get(&x).is_some_and(|&i| n.s.open[i]);
            // (one that counts for nothing may still speak for another)
            let any = v.held.keys().any(|&c| open(Node::Counts(c)));
            v.held.keys().copied().filter(|&c| !open(Node::Counts(c)) && !(any && open(Node::Own(c)))).collect()
        }).unwrap_or_default();
        Read { sides, idle, ..s }
    }
    /// The node's side of a commit by replaced keys: that it is its author's, or not.
    fn side(&self, v: &View, c: Id) -> Option<bool> {
        if v.trust.contains(&(c, 8)) || self.passes(v, c) { Some(true) } else { v.trust.contains(&(c, 9)).then_some(false) }
    }
    fn read_on(&self, v: &View) -> Read {
        let asks = v.held.keys().map(|&c| (c, self.asks(v, c))).filter(|x| !x.1.is_empty()).map(|(c, l)| (c, (l, self.side(v, c), self.passes(v, c)))).collect();
        let mut b = Build { w: self, v, asks, nodes: BTreeMap::new(), case: Case::default(), todo: vec![] };
        for &c in v.held.keys() {
            b.n(Node::Counts(c));
            if matches!(self.commits[c].kind, Kind::Vouch(_, Some(s)) if v.held.contains_key(&s)) { for k in 0..4 { b.n(Node::Ends(c, k)); } }
        }
        while let Some(n) = b.todo.pop() { b.fill(n); }
        let of: BTreeSet<usize> = b.nodes.iter().filter(|x| taking(*x.0).is_some_and(|t| v.trust.contains(&t))).map(|x| *x.1).collect();
        let s = b.case.settle(&|i| of.contains(&i));
        Read { nodes: b.nodes, s, sides: Set::new(), idle: Set::new() }
    }
    pub fn role(&self, v: &View, r: &Read, a: Actor) -> Role {
        let low = |k: (u64, usize)| v.held.keys().copied().filter(|&t| self.key(t) > k && r.up(Node::Takes(t))).filter_map(|t| match self.commits[t].kind { Kind::Lower(x, l, _) if x == a => Some(l), _ => None }).min().unwrap_or(Role::Admin);
        let first = if a == self.mint { low((0, 0)) } else { Role::None };
        v.held.keys().copied().filter_map(|g| match self.commits[g].kind { Kind::Give(x, l) | Kind::May(x, l) if x == a && r.up(Node::Gives(g)) => Some(l.min(low(self.key(g)))), _ => None }).max().unwrap_or(Role::None).max(first)
    }
}

type Asked = BTreeMap<Id, (Set, Option<bool>, bool)>;
struct Build<'a> { w: &'a World, v: &'a View, asks: Asked, nodes: BTreeMap<Node, usize>, case: Case, todo: Vec<Node> }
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
    /// The ways `c` is its author's against succession `s`.
    fn against(&mut self, c: Id, s: Id) -> Vec<Way> {
        let (w, (_, side, passes)) = (self.w, self.asks[&c].clone());
        let mut l = vec![];
        for x in self.speakers(c) { if w.off.heard || w.speaks(x, s) { l.extend(self.by(Node::Names(x, c))); if w.commits[x].author == w.commits[c].author && !w.off.own { l.extend(self.by(Node::Mine(x, c))); } } }
        if !w.role_commit(c) {
            if passes { l.push(Way { by: None, cuts: vec![] }); }
        } else if !w.off.falls && !(w.off.takings && !matches!(w.commits[c].kind, Kind::Lower(..))) && !(w.off.local && side != Some(true)) {
            l.extend(self.by(Node::Keeps(c, s)));
        }
        l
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
                let but = if w.key(t) < key { vec![] } else { self.speakers(c).into_iter().filter(|&v| w.key(v) > w.key(t) && (w.off.heard || w.commits[v].knows.contains(&t))).map(|v| self.n(Node::Names(v, c))).collect() };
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
            Node::Own(c) => {
                let l = self.asks.get(&c).map(|x| x.0.clone()).unwrap_or_default();
                l.into_iter().map(|s| self.against(c, s)).collect()
            }
            Node::Keeps(c, s) => {
                let side = self.asks[&c].1;
                if side == Some(false) && !w.off.counts { return self.set(n, vec![vec![]]); }
                // (an answer that knew of s ends what older keys signed and it does not name)
                let ends = self.held().into_iter().filter(|&v| matches!(&w.commits[v].kind, Kind::Vouch(l, Some(z)) if !w.off.answers && v != c && !l.contains(&c) && self.v.held.contains_key(z) && w.commits[*z].author == w.commits[c].author && w.speaks(v, s) && w.sets(c).all(|x| x != *z && w.line(*z).contains(&x))));
                let mut cuts: Vec<Cut> = ends.map(|v| Cut { by: self.n(Node::Ends(v, w.class(c))), but: vec![], with: vec![] }).collect();
                if side.is_none() && !w.off.counts { cuts.push(Cut { by: self.n(Node::Spent(c, s)), but: vec![], with: vec![] }); }
                vec![vec![Way { by: None, cuts }]]
            }
            Node::Spent(c, s) => vec![vec![Way { by: None, cuts: vec![Cut { by: self.n(Node::Keeps(c, s)), but: vec![], with: vec![] }] }]],
            Node::Takes(c) if w.leaves(c) => vec![self.by(Node::Own(c)), self.has(c, Role::Sync, false)],
            Node::Gives(c) | Node::Takes(c) => vec![self.by(Node::Own(c)), self.can(c, w.class(c))],
            // (by its author, or an admin)
            Node::Ends(v, k) => {
                let Kind::Vouch(_, Some(s)) = w.commits[v].kind else { unreachable!() };
                let own = w.commits[s].author == w.commits[v].author;
                // (that a leave is not its own it says by its keys alone: with the leave it has no role)
                if own && k == 3 { vec![self.by(Node::Own(v))] } else { vec![self.by(Node::Own(v)), self.can(v, if own { k } else { 2 })] }
            }
            Node::Names(v, c) => {
                let ways = if w.off.level { self.ways(v, w.need(c), false) } else { self.can(v, w.class(c).min(2)) };
                let mut l = vec![self.by(Node::Own(v)), ways];
                if matches!(w.commits[v].kind, Kind::Lower(..)) { l.push(self.by(Node::Takes(v))); }
                l
            }
            Node::Mine(v, c) => {
                let mut l = vec![self.by(Node::Own(v))];
                if matches!(w.commits[v].kind, Kind::Lower(..)) { l.push(self.by(Node::Takes(v))); }
                if w.commits[v].low && !w.commits[c].low && w.class(c) > 1 && !w.off.level { l.push(vec![]); }
                l
            }
            Node::Counts(c) => match &w.commits[c].kind {
                Kind::Next(_) | Kind::Write(_) => vec![vec![]],
                Kind::Give(..) | Kind::May(..) => vec![self.by(Node::Gives(c))],
                Kind::Lower(..) => vec![self.by(Node::Takes(c))],
                _ => vec![self.by(Node::Own(c)), self.has(c, Role::Write, false)],
            },
        };
        self.set(n, needs);
    }
    fn set(&mut self, n: Node, needs: Vec<Vec<Way>>) { let i = self.nodes[&n]; self.case.needs[i] = needs; }
}
