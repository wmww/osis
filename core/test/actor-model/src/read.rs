//! What a node makes of one thing, from the commits it holds and its sides alone: so two with the same of both read alike.
//! The reasons are put as a `Case`, which settles them (spec/validity.md §1.4, §1.5) and knows nothing of grants or keys.
use crate::{Actor, Deputy, Id, Kind, Need, Role, Rule, Set, Thing, World};
use roles_model::case::{Case, Cut, Settled, Way};
use std::collections::{BTreeMap, BTreeSet};

/// A node's sides on one thing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Side {
    /// Of each author, the ends of its keys gone by, and the successions on the way there.
    pub ends: BTreeMap<Actor, (Set, Set)>,
    /// Of a commit that a succession asks about: kept as its author's, or left out. Neither: a fork that is open here.
    pub keeps: BTreeMap<(Id, Id), bool>,
    /// Authors that the node is behind: it knows who made each end, so several that it goes by are no fork to it.
    pub behind: BTreeSet<Actor>,
    /// The takings trusted: those that stood before.
    pub trust: BTreeSet<Node>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Node {
    /// It is its author's.
    Own(Id),
    /// c stands against succession s though nobody spoke for it; or s against c.
    Keeps(Id, Id),
    Spent(Id, Id),
    /// The actor's keys are those of this end, and of none that came with it.
    Goes(Actor, Id),
    Gives(Id),
    Takes(Id),
    /// An answer, for what takes this role to end.
    Ends(Id, Role),
    /// A name for a commit: who gives it has the role; or it is that of the commit's own author, which takes none.
    Says(Id, Id),
    Mine(Id, Id),
    /// What a grant gives to this commit, signed with other keys than its writer went by.
    To(Id, Id),
    /// A grant that stands as an admin's, not as a deputized one's.
    Admins(Id),
    /// An admin's grant since which its actor was not put out: so it says which are its keys.
    Knows(Id),
    Counts(Id),
}
impl Node {
    pub fn takes(self) -> bool { matches!(self, Node::Keeps(..) | Node::Spent(..) | Node::Goes(..) | Node::Takes(_) | Node::Ends(..)) }
}

pub struct Reading {
    pub nodes: BTreeMap<Node, usize>,
    pub s: Settled,
    /// Of each commit, the successions that ask about it.
    pub asks: BTreeMap<Id, Set>,
    roles: BTreeMap<Actor, Role>,
    /// The most that each may have, whichever way what is open here settles.
    pub most: BTreeMap<Actor, Role>,
    /// The least, likewise.
    pub least: BTreeMap<Actor, Role>,
}
impl Reading {
    pub fn up(&self, n: Node) -> bool { self.nodes.get(&n).is_some_and(|&i| self.s.stands[i]) }
    pub fn open(&self, n: Node) -> bool { self.nodes.get(&n).is_some_and(|&i| self.s.open[i]) }
    pub fn counts(&self, c: Id) -> bool { self.up(Node::Counts(c)) }
    /// Whether content shows: by itself, or as a snapshot that counts carries it.
    pub fn shows(&self, w: &World, c: Id) -> bool { self.counts(c) || self.asks.keys().any(|&x| matches!(&w.commits[x].kind, Kind::Snapshot(l) if l.contains(&c)) && self.counts(x)) }
    pub fn role(&self, a: Actor) -> Role { self.roles.get(&a).copied().unwrap_or(Role::None) }
    /// The most it may have: each open act read as helps it. So it may be more than any one side gives, and is never less.
    pub fn may_have(&self, a: Actor) -> Role { self.most.get(&a).copied().unwrap_or(Role::None) }
    pub fn may(&self, n: Node) -> bool { self.up(n) || self.open(n) }
    /// The actors with a role.
    pub fn held_by(&self) -> impl Iterator<Item = Actor> + '_ { self.roles.iter().filter(|x| *x.1 > Role::None).map(|x| *x.0) }
    /// A word for `c` against `x` stands.
    pub fn said(&self, w: &World, c: Id, x: Id) -> bool { self.nodes.keys().any(|&n| matches!(n, Node::Says(v, d) | Node::Mine(v, d) if d == c && self.up(n) && w.speaks(v, c, x))) }
    fn of(&self, l: &[usize]) -> Vec<Node> { self.nodes.iter().filter(|x| l.contains(x.1) && x.0.takes()).map(|x| *x.0).collect() }
    /// The forks left open, and those that what it trusts settled: the takings of each.
    pub fn loops(&self) -> Vec<Vec<Node>> { self.s.loops.iter().map(|l| self.of(l)).collect() }
    pub fn decided(&self) -> Vec<Vec<Node>> { self.s.decided.iter().map(|l| self.of(l)).collect() }
}

impl World {
    /// The reading of thing `t` by who holds `held`. `picks`: takings that its user names, or that a default does.
    pub fn read(&self, t: Thing, held: &Set, side: &Side, picks: &dyn Fn(Node) -> bool) -> Reading {
        let mut b = self.build(t, held, side);
        b.case.outs = b.nodes.iter().filter(|(n, _)| matches!(n, Node::Keeps(c, s) if side.keeps.get(&(*c, *s)) == Some(&false))).map(|x| *x.1).collect();
        let by: BTreeMap<usize, Node> = b.nodes.iter().map(|(n, i)| (*i, *n)).collect();
        // (a side settles what is open without it, and nothing else)
        let trust = |n: Node| match n { Node::Keeps(c, s) => side.keeps.get(&(c, s)) == Some(&true), Node::Spent(c, s) => side.keeps.get(&(c, s)) == Some(&false), _ => side.trust.contains(&n) };
        let s = b.case.choose(&|i| trust(by[&i]), &|i| picks(by[&i]));
        let mut r = Reading { nodes: b.nodes, s, asks: b.asks, roles: BTreeMap::new(), most: BTreeMap::new(), least: BTreeMap::new() };
        let to: BTreeSet<Actor> = b.held.iter().filter_map(|&g| match self.commits[g].kind { Kind::Give(a, _) => Some(a), _ => None }).chain([b.mint]).collect();
        r.roles = to.iter().map(|&a| (a, self.role(a, b.mint, &b.held, side, &|n| r.up(n)))).collect();
        r.most = to.iter().map(|&a| (a, self.role(a, b.mint, &b.held, side, &|n| if matches!(n, Node::Takes(_)) { r.up(n) } else { r.may(n) }))).collect();
        r.least = to.iter().map(|&a| (a, self.role(a, b.mint, &b.held, side, &|n| if matches!(n, Node::Takes(_)) { r.may(n) } else { r.up(n) }))).collect();
        r
    }
    fn build<'a>(&'a self, t: Thing, held: &Set, side: &'a Side) -> Build<'a> {
        let held: Vec<Id> = held.iter().copied().filter(|&c| self.commits[c].on == t && !self.is_next(c)).collect();
        let asks = held.iter().map(|&c| (c, side.ends.get(&self.commits[c].author).map(|x| x.1.iter().copied().filter(|&s| self.replaces(s, c)).collect()).unwrap_or_default())).collect();
        let mut b = Build { w: self, mint: self.mint[t], held, side, asks, nodes: BTreeMap::new(), case: Case { sides_last: self.on(Rule::Last), ..Case::default() }, todo: vec![] };
        for c in b.held.clone() { b.n(Node::Counts(c)); if let Kind::Give(a, _) = self.commits[c].kind {
            b.n(Node::Admins(c));
            if !self.commits[c].against.is_empty() && !side.behind.contains(&a) && side.ends[&a].0.len() > 1 { for &e in &side.ends[&a].0 { b.n(Node::Goes(a, e)); } }
        } }
        while let Some(n) = b.todo.pop() { let needs = b.needs(n); let i = b.nodes[&n]; b.case.needs[i] = needs; }
        b
    }
    /// Whether an actor is given what was written before: by an admin's grant, since it last had no role.
    pub fn history(&self, t: Thing, r: &Reading, a: Actor) -> bool { a == self.mint[t] && self.since(r, a).is_none() || self.standing(r, a).any(|g| self.commits[g].history && r.up(Node::Admins(g))) }
    /// The grants to an actor that stand since it last had no role; and the lowering that left it none, if any.
    pub fn standing<'a>(&'a self, r: &'a Reading, a: Actor) -> impl Iterator<Item = Id> + 'a {
        let since = self.since(r, a);
        r.asks.keys().copied().filter(move |&g| matches!(self.commits[g].kind, Kind::Give(x, _) if x == a) && r.up(Node::Gives(g)) && Some(self.key(g)) > since)
    }
    fn since(&self, r: &Reading, a: Actor) -> Option<(u64, Id)> { r.asks.keys().filter(|&&t| matches!(self.commits[t].kind, Kind::Lower(x, Role::None) if x == a) && r.up(Node::Takes(t))).map(|&t| self.key(t)).max() }
    /// The commits that count in `r` and would not, were its takings to strike as they do there and each need met by what was met before it.
    pub fn grounds(&self, t: Thing, held: &Set, side: &Side, r: &Reading) -> Vec<Id> {
        let (b, mut up) = (self.build(t, held, side), BTreeSet::new());
        let by: BTreeMap<usize, Node> = b.nodes.iter().map(|(n, i)| (*i, *n)).collect();
        let on = |i: usize| r.up(by[&i]);
        // (what it trusts or its user chose stands in a fork that it shows, whatever strikes it)
        up.extend(r.decided().into_iter().flatten().filter(|&n| r.up(n)).filter_map(|n| b.nodes.get(&n)));
        loop {
            let l: Vec<usize> = (0..by.len()).filter(|i| !up.contains(i) && b.case.needs[*i].iter().all(|n| n.iter().any(|w| w.by.is_none_or(|g| up.contains(&g)) && !w.cuts.iter().any(|c| on(c.by) && !c.but.iter().any(|&x| on(x)))))).collect();
            if l.is_empty() { break; }
            up.extend(l);
        }
        b.held.iter().copied().filter(|&c| r.counts(c) && !up.contains(&b.nodes[&Node::Counts(c)])).collect()
    }
    /// What the grants give `a` at the end: the best that stands, as far as no later lowering leaves less.
    fn role(&self, a: Actor, mint: Actor, held: &[Id], side: &Side, up: &dyn Fn(Node) -> bool) -> Role {
        // (by an end that is gone by: where it came with others, by one that stands)
        let ends = side.ends.get(&a).map(|e| &e.0);
        let to = |g: Id| ends.is_none_or(|l| l.iter().any(|&e| self.is_to(g, &[e].into(), Role::Admin) && (l.len() == 1 || side.behind.contains(&a) || up(Node::Goes(a, e)))));
        let left = |k: Option<(u64, Id)>| held.iter().filter(|&&t| Some(self.key(t)) > k && up(Node::Takes(t))).filter_map(|&t| match self.commits[t].kind { Kind::Lower(x, l) if x == a => Some(l), _ => None }).min().unwrap_or(Role::Admin);
        let given = held.iter().filter(|&&g| up(Node::Gives(g)) && (self.commits[g].against.is_empty() || to(g))).filter_map(|&g| match self.commits[g].kind { Kind::Give(x, l) if x == a => Some(l.min(left(Some(self.key(g))))), _ => None }).max().unwrap_or(Role::None);
        if a == mint { given.max(left(None)) } else { given }
    }
}

struct Build<'a> { w: &'a World, mint: Actor, held: Vec<Id>, side: &'a Side, asks: BTreeMap<Id, Set>, nodes: BTreeMap<Node, usize>, case: Case, todo: Vec<Node> }
impl Build<'_> {
    fn n(&mut self, n: Node) -> usize {
        if let Some(&i) = self.nodes.get(&n) { return i; }
        let i = self.nodes.len();
        self.nodes.insert(n, i);
        self.case.needs.push(vec![]);
        self.case.strikes.push(n.takes());
        self.todo.push(n);
        i
    }
    fn by(&mut self, n: Node) -> Vec<Way> { vec![Way { by: Some(self.n(n)), cuts: vec![] }] }
    /// A way that stands until one of these does.
    fn unless(&mut self, l: Vec<Node>) -> Way { Way { by: None, cuts: l.into_iter().map(|n| Cut { by: self.n(n), but: vec![], with: vec![] }).collect() } }
    /// The names for `c` against `x`.
    fn words(&mut self, c: Id, x: Id) -> Vec<usize> {
        let w = self.w;
        let l: Vec<Id> = self.held.iter().copied().filter(|&v| w.speaks(v, c, x) && (w.is_next(x) || w.key(v) > w.key(x))).collect();
        l.into_iter().map(|v| self.n(if w.is_mine(v, c, x) { Node::Mine(v, c) } else { Node::Says(v, c) })).collect()
    }
    /// An end of its author's keys that `c` is signed by alone, where `s` is on the way to another that came with it.
    fn rival(&self, c: Id, s: Id) -> Option<Id> {
        let (w, com) = (self.w, &self.w.commits[c]);
        if self.side.behind.contains(&com.author) { return None; }
        let ends = &self.side.ends[&com.author].0;
        let (its, others): (Vec<Id>, Vec<Id>) = ends.iter().partition(|&&e| w.line([e]).contains(&s));
        if its.is_empty() { return None; }
        let (way, line) = (w.line(its.iter().copied()), w.line(com.keys.iter().copied()));
        others.iter().any(|&e| w.line([e]).iter().any(|x| line.contains(x) && !way.contains(x))).then(|| its[0])
    }
    /// The ways the author of `c` has `need` as `c` is made: who gave it that, and who took it since.
    fn has(&mut self, c: Id, need: Role) -> Vec<Way> { self.ways(c, (need, Deputy::None)) }
    /// The same of a grant that lets grant, too.
    fn ways(&mut self, c: Id, (need, deputy): Need) -> Vec<Way> {
        let meets = |x: Id, l: Role| l == Role::Admin || l >= need && self.w.commits[x].deputy >= deputy;
        let (w, a, key) = (self.w, self.w.commits[c].author, self.w.key(c));
        if need == Role::Admin && w.commits[c].level < Role::Admin { return vec![]; }
        let given: Vec<Option<Id>> = (a == self.mint).then_some(None).into_iter().chain(self.held.iter().copied().filter(|&g| w.key(g) < key && matches!(w.commits[g].kind, Kind::Give(x, l) if x == a && meets(g, l))).map(Some)).collect();
        let lowers: Vec<(Id, Role)> = self.held.iter().filter_map(|&t| match w.commits[t].kind { Kind::Lower(x, l) if x == a && t != c => Some((t, l)), _ => None }).collect();
        given.into_iter().map(|g| {
            let admin = g.is_none_or(|g| matches!(w.commits[g].kind, Kind::Give(_, Role::Admin)));
            let mut cuts = vec![];
            for &(t, l) in &lowers {
                let since = g.is_none_or(|g| w.key(t) > w.key(g));
                let later = w.key(t) > key;
                // (a leave by one who was no admin takes no other leave, and nothing that it gave)
                let idle = w.leaves(t) && (w.leaves(c) || deputy > Deputy::None) && !admin;
                // (nor does a lowering take what its own list names)
                if later && w.names(t, c) { continue; }
                if !since || idle || !(!meets(t, l) || later && w.leaves(c)) { continue; }
                let but = if later { self.words(c, t) } else { vec![] };
                cuts.push(Cut { by: self.n(Node::Takes(t)), but, with: vec![] });
            }
            Way { by: g.map(|g| self.n(if w.known_to(g, c).is_empty() { Node::Gives(g) } else { Node::To(g, c) })), cuts }
        }).collect()
    }
    /// What each node needs: of each of these, one way.
    fn needs(&mut self, n: Node) -> Vec<Vec<Way>> {
        let w = self.w;
        match n {
            // whose it is: against each succession that asks, by a name, or by its side of the fork
            Node::Own(c) => {
                let asks = self.asks[&c].clone();
                asks.into_iter().map(|s| {
                    let mut l: Vec<Way> = self.words(c, s).into_iter().map(|i| Way { by: Some(i), cuts: vec![] }).collect();
                    match self.rival(c, s) {
                        Some(e) => l.push(self.unless(vec![Node::Goes(w.commits[c].author, e)])),
                        None => l.extend(self.by(Node::Keeps(c, s))),
                    }
                    l
                }).collect()
            }
            Node::Keeps(c, s) => {
                let need = w.need_of(c, w.commits[c].author);
                let over = |v: Id| w.on(Rule::Answer) && v != c && !w.names(v, c) && w.answers(v).is_some_and(|(a, z)| a == w.commits[c].author && self.w.line([z]).contains(&s));
                let mut l: Vec<Node> = self.held.iter().copied().filter(|&v| over(v)).map(|v| Node::Ends(v, need)).collect();
                l.push(Node::Spent(c, s));
                vec![vec![self.unless(l)]]
            }
            Node::Spent(c, s) => vec![vec![self.unless(vec![Node::Keeps(c, s)])]],
            Node::Goes(a, e) => {
                let l = self.side.ends[&a].0.iter().filter(|&&x| x != e).map(|&x| Node::Goes(a, x)).collect();
                let mut way = self.unless(l);
                // (an admin who let it in by others says which are its keys, where none says so of these)
                let named: Vec<(Id, bool)> = self.held.iter().copied().filter(|&g| w.on(Rule::Known) && matches!(w.commits[g].kind, Kind::Give(x, _) if x == a) && w.commits[g].against.iter().any(|&s| w.commits[s].author == a)).map(|g| (g, w.is_to(g, &[e].into(), Role::Write))).collect();
                let but: Vec<usize> = named.iter().filter(|x| x.1).map(|x| self.n(Node::Knows(x.0))).collect();
                way.cuts.extend(named.iter().filter(|x| !x.1).map(|x| Cut { by: self.n(Node::Knows(x.0)), but: but.clone(), with: vec![] }).collect::<Vec<_>>());
                vec![vec![way]]
            }
            // (an admin's, or a deputized one's)
            Node::Gives(c) => {
                let mut l = self.has(c, Role::Admin);
                if let Some(need) = w.as_deputy(c).filter(|_| w.on(Rule::Deputy)) { l.extend(self.ways(c, need)); }
                vec![self.by(Node::Own(c)), l]
            }
            Node::Takes(c) => {
                let Kind::Lower(_, l) = w.commits[c].kind else { unreachable!() };
                if w.commits[c].level < Role::Admin { return vec![vec![]]; }
                let more = [Role::None, Role::Sync, Role::Read, Role::Write, Role::Admin].into_iter().find(|&x| x > l).unwrap_or(Role::Admin);
                vec![self.by(Node::Own(c)), self.has(c, if w.leaves(c) { more } else { Role::Admin })]
            }
            // (another admin's, where that is let: by its own role)
            Node::Ends(v, need) => {
                let own = w.answers(v).is_some_and(|(a, _)| a == w.commits[v].author);
                let rests = if !own { self.has(v, Role::Admin) } else if w.on(Rule::Rests) { self.has(v, need) } else { vec![self.unless(vec![])] };
                // (a leave takes the key for admin, and so does ending one)
                if need == Role::Sync && w.commits[v].level < Role::Admin { return vec![vec![]]; }
                vec![self.by(Node::Own(v)), rests]
            }
            Node::To(g, c) => {
                let words: Vec<Vec<Way>> = w.known_to(g, c).into_iter().map(|s| self.words(c, s).into_iter().map(|i| Way { by: Some(i), cuts: vec![] }).collect()).collect();
                [vec![self.by(Node::Gives(g))], words].concat()
            }
            Node::Admins(g) => vec![self.by(Node::Own(g)), self.has(g, Role::Admin)],
            Node::Knows(g) => {
                let Kind::Give(a, _) = w.commits[g].kind else { unreachable!() };
                let out = self.held.iter().copied().filter(|&x| matches!(w.commits[x].kind, Kind::Lower(y, Role::None) if y == a) && w.key(x) > w.key(g)).map(Node::Takes).collect();
                vec![self.by(Node::Admins(g)), vec![self.unless(out)]]
            }
            Node::Mine(v, _) => vec![self.by(Node::Own(v))],
            Node::Says(v, c) => {
                let mut l = vec![self.by(Node::Own(v)), self.has(v, w.need_of(c, w.commits[v].author))];
                if w.leaves(c) && w.commits[v].level < Role::Admin { l.push(vec![]); }
                if matches!(w.commits[v].kind, Kind::Lower(..)) { l.push(self.by(Node::Takes(v))); }
                l
            }
            Node::Counts(c) => match w.commits[c].kind {
                Kind::Give(..) => vec![self.by(Node::Gives(c))],
                Kind::Lower(..) => vec![self.by(Node::Takes(c))],
                _ => vec![self.by(Node::Own(c)), self.has(c, Role::Write)],
            },
        }
    }
}
