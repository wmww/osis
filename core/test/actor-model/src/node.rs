//! What a node holds, which sides it comes to, and what it shows of them.
use crate::*;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// A node. What is kept here beside the commits is its own, and nobody else's.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub me: Actor,
    /// When each commit came: one number for all that came together.
    pub held: BTreeMap<Id, u64>,
    /// Came, and waits for what it names.
    pub waits: BTreeSet<Id>,
    /// When the node first had a role on a thing. Before, it has no side there, whatever it held.
    pub since: BTreeMap<Thing, u64>,
    /// When it came to go by a succession, for each thing.
    pub went: BTreeMap<(Thing, Id), u64>,
    /// What its user chose, or a default: of a commit and a succession that asks about it; and of an actor's ends.
    pub picked: BTreeMap<(Id, Id), bool>,
    pub end: BTreeMap<(Thing, Actor), Id>,
    /// Successions passed over behind their actor: made by who is out; and another side's.
    pub out: Set,
    pub aside: Set,
    pub trust: BTreeMap<Thing, BTreeSet<Node>>,
    /// The actors that it is behind.
    pub behind: BTreeSet<Actor>,
    /// How far its clock is ahead, and what it said as each commit came.
    pub clock: i64,
    pub by_clock: BTreeMap<Id, u64>,
    /// Of a thing that it has or had a role on, what its actors signed there that counted: it remembers this when it lets go of the thing.
    pub left: BTreeMap<Thing, Set>,
    pub now: Option<Rc<Now>>,
}
/// What it reads.
pub struct Now { pub things: Vec<Reading>, pub sides: Vec<Side>, /// Its actors, and up to which role it acts by each.
    pub mine: BTreeMap<Actor, Role>, pub pending: BTreeSet<Thing>,
    /// Each thing read with no side, where that is asked.
    free: Vec<std::cell::OnceCell<Reading>> }
impl std::fmt::Debug for Now { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "mine {:?} pending {:?}", self.mine, self.pending) } }
impl View {
    pub fn now(&self) -> &Now { self.now.as_ref().expect("heard something") }
    pub fn ids(&self) -> Set { self.held.keys().copied().collect() }
    pub fn role(&self, t: Thing) -> Role { self.now().role(t) }
    /// When a commit came, by its own clock.
    pub fn came(&self, c: Id) -> u64 { self.by_clock[&c] }
}
impl Now {
    /// A thing as it reads with no side but the keys gone by: what settles so needs none.
    pub fn free(&self, w: &World, v: &View, t: Thing) -> &Reading { self.free[t].get_or_init(|| w.read(t, &v.ids(), &Side { ends: self.sides[t].ends.clone(), behind: self.sides[t].behind.clone(), ..Side::default() }, &|_| false)) }
    pub fn role(&self, t: Thing) -> Role { role(&self.mine, &self.things[t]) }
}
fn role(mine: &BTreeMap<Actor, Role>, r: &Reading) -> Role { mine.iter().map(|(&a, &l)| l.min(r.role(a))).max().unwrap_or(Role::None) }
fn may_have(mine: &BTreeMap<Actor, Role>, r: &Reading) -> Role { mine.iter().map(|(&a, &l)| l.min(r.may_have(a))).max().unwrap_or(Role::None) }

/// A fork as a node shows it, with the commits that it keeps and leaves out, or has not settled.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fork { Commits(Actor, Id), Keys(Actor), Roles(Vec<Node>) }
#[derive(Clone, Debug, PartialEq)]
pub struct Entry { pub on: Thing, pub fork: Fork, pub kept: Set, pub out: Set, pub open: Set }
/// One way to settle a fork.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick { Commits(Set, Id, bool), End(Actor, Id), Taking(Node) }

impl World {
    // ---- Sides ----
    /// The ends of an actor's keys that a node goes by on a thing, and the successions on the way.
    pub fn goes(&self, v: &View, t: Thing, a: Actor) -> (Set, Set) { self.goes_by(v, t, a, false) }
    /// `strict`: behind the actor never by one of somebody out, also where there is no other. So whoever replaces keys goes on from the last end of somebody in.
    pub fn goes_by(&self, v: &View, t: Thing, a: Actor, strict: bool) -> (Set, Set) {
        // (before it has a side, nothing came first)
        let since = if self.on(Rule::Began) { v.since.get(&t).copied() } else { Some(0) };
        let when = |s: &Id| Some((*v.went.get(&(t, *s))?).max(since?));
        self.ends(a, &v.ids(), &|l| {
            // behind the actor: never another side's, and one by who is out only where there is no other
            let mut l: Vec<Id> = l.into_iter().filter(|s| !v.aside.contains(s)).collect();
            let good = |s: Id| self.leads_in(v, s);
            if strict || l.iter().any(|&s| good(s)) { l.retain(|&s| good(s)); }
            if let Some(&e) = v.end.get(&(t, a)) { let line = self.line([e]); if l.iter().any(|s| line.contains(s)) { l.retain(|s| line.contains(s)); } }
            // outside: what it went by first here; or else what came first
            if self.on(Rule::Before) && !v.behind.contains(&a) {
                let first = l.iter().filter_map(when).min();
                let heard = |s: &Id| since.map(|f| v.held[s].max(f));
                let came = l.iter().map(heard).min();
                l.retain(|s| if first.is_some() { when(s) == first } else { Some(heard(s)) == came });
            }
            l
        })
    }
    /// Whether a succession was made by who is in, or some that came of it.
    fn leads_in(&self, v: &View, s: Id) -> bool {
        !v.out.contains(&s) || v.held.keys().any(|&n| !v.aside.contains(&n) && matches!(&self.commits[n].kind, Kind::Next(l, _) if l.contains(&s)) && self.leads_in(v, n))
    }
    /// Its sides on a thing, at time `at`.
    pub fn side(&self, v: &View, t: Thing, at: u64) -> Side {
        let on: Vec<Id> = v.held.keys().copied().filter(|&c| self.commits[c].on == t && !self.is_next(c)).collect();
        let who: BTreeSet<Actor> = on.iter().flat_map(|&c| [Some(self.commits[c].author), if let Kind::Give(a, _) = self.commits[c].kind { Some(a) } else { None }]).flatten().chain([self.mint[t]]).collect();
        let ends: BTreeMap<Actor, (Set, Set)> = who.into_iter().map(|a| {
            let (e, way) = self.goes(v, t, a);
            let way = if self.on(Rule::Line) { way } else { v.held.keys().copied().filter(|&s| self.is_next(s) && self.commits[s].author == a).collect() };
            (a, (e, way))
        }).collect();
        // had before the succession: kept; come after it: left out; together, or before it had a role here: neither
        let when = |x: u64| v.since.get(&t).map(|&f| x.max(f));
        let mut keeps = BTreeMap::new();
        for &c in &on {
            for &s in &ends[&self.commits[c].author].1 {
                if !self.replaces(s, c) { continue; }
                let side = v.picked.get(&(c, s)).copied().or_else(|| {
                    let (c, s) = (when(v.held[&c])?, when(v.went.get(&(t, s)).copied().unwrap_or(at))?);
                    (self.on(Rule::Side) && c != s).then_some(c < s)
                }).or_else(|| {
                    // (signed with keys of another end, which the node does not go by: that fork is settled, and asks nothing of each commit)
                    let way = &ends[&self.commits[c].author].1;
                    self.line(self.commits[c].keys.iter().copied()).iter().any(|x| *x != FIRST && !way.contains(x)).then_some(false)
                });
                if let Some(side) = side { keeps.insert((c, s), side); }
            }
        }
        Side { ends, keeps, behind: v.behind.clone(), trust: v.trust.get(&t).cloned().unwrap_or_default() }
    }

    // ---- Who is in ----
    /// Whether, by these readings, who wrote `c` still has the role behind its author that it took; none: its author has nothing behind it, or that is not read.
    pub fn is_in(&self, c: Id, things: &[Reading], sides: &[Side], mine: &BTreeMap<Actor, Role>) -> Option<bool> {
        let com = &self.commits[c];
        let level = match com.kind { Kind::Next(_, l) => l.max(Role::Write), _ => com.level };
        self.path_in(com.author, &com.path, level, things, sides, mine)
    }
    fn path_in(&self, a: Actor, path: &[Step], level: Role, things: &[Reading], sides: &[Side], mine: &BTreeMap<Actor, Role>) -> Option<bool> {
        let t = self.behind[a].filter(|_| mine.contains_key(&a))?;
        let Some((g, keys)) = path.first() else { return Some(false) };
        if things[t].role(*g) < level { return Some(false); }
        let current = sides[t].ends.get(g).is_none_or(|e| self.share(&e.0, keys, level));
        Some(self.path_in(*g, &path[1..], level, things, sides, mine).unwrap_or(current))
    }

    // ---- Hearing ----
    /// A node takes `ids` as one batch, at time `at`. `whole`: it then holds all that there is of each thing, and of the keys of the actors on it.
    pub fn hear(&self, v: &mut View, at: u64, ids: &[Id], whole: bool) {
        v.waits.extend(ids.iter().copied().filter(|i| !v.held.contains_key(i)));
        while let Some(&i) = v.waits.iter().find(|&&i| self.waits(i).iter().all(|x| v.held.contains_key(x))) { v.waits.remove(&i); v.held.insert(i, at); v.by_clock.insert(i, at.saturating_add_signed(v.clock)); }
        self.settle_with(v, at, 0, BTreeSet::new(), whole || !self.on(Rule::Began));
    }
    /// Its user says what stands of some of what it is asked.
    pub fn choose(&self, v: &mut View, at: u64, t: Thing, l: &[Pick]) { let picks = l.iter().flat_map(|p| self.pick(v, t, p)).collect(); self.settle_with(v, at, t, picks, true); }
    fn settle_with(&self, v: &mut View, at: u64, on: Thing, picks: BTreeSet<Node>, whole: bool) {
        let had: Vec<bool> = (0..self.mint.len()).map(|t| v.now.as_ref().is_some_and(|n| t < n.things.len() && n.role(t) > Role::None)).collect();
        let n = self.mint.len();
        let mut now = self.go_round(v, at, on, &picks, &|_| true);
        for t in 0..n {
            if !whole && !v.since.contains_key(&t) { continue; }
            self.default_side(v, &mut now, t, at, if t == on { picks.clone() } else { BTreeSet::new() });
            let r = &now.things[t];
            v.trust.insert(t, r.nodes.keys().copied().filter(|&x| matches!(x, Node::Takes(_) | Node::Ends(..)) && r.up(x)).collect());
            for (_, way) in now.sides[t].ends.values() { for &s in way { v.went.entry((t, s)).or_insert(at); } }
        }
        let mut now = self.look(v, at, 0, &BTreeSet::new(), &|_| true);
        for t in 0..n { let on = now.role(t) > Role::None;
            if whole && on && !now.pending.contains(&t) { v.since.entry(t).or_insert(at); }
            // (also what put it out)
            if on || had[t] { let l = v.held.keys().copied().filter(|&c| self.commits[c].on == t && !self.is_next(c) && !self.is_content(c) && now.mine.contains_key(&self.commits[c].author) && now.things[t].counts(c)).collect(); v.left.insert(t, l); }
        }
        // (the role that made it a reader gives it its sides from now on)
        now.pending.retain(|&t| now.things[t].nodes.len() > 0);
        v.now = Some(Rc::new(now));
    }
    /// Who is in behind an actor may turn on the keys gone by, and these on who is in: so it goes round until nothing moves, and a succession passed
    /// over a second time stays so. `only`: the things it reads.
    fn go_round(&self, v: &mut View, at: u64, on: Thing, picks: &BTreeSet<Node>, only: &dyn Fn(Thing) -> bool) -> Now {
        // (how often each came to be passed over, and to be another side's: false and true)
        let mut times: BTreeMap<(Id, bool), usize> = BTreeMap::new();
        let mut now = self.look(v, at, on, picks, only);
        loop {
            let (mut out, mut aside) = self.passed(v, &now);
            for (l, was, kind) in [(&mut out, &v.out, false), (&mut aside, &v.aside, true)] {
                for &s in l.difference(was) { *times.entry((s, kind)).or_default() += 1; }
                l.extend(times.iter().filter(|x| x.0.1 == kind && *x.1 > 1).map(|x| x.0.0));
            }
            let out: Set = out.difference(&aside).copied().collect();
            let behind: BTreeSet<Actor> = now.mine.keys().copied().filter(|&a| self.behind[a].is_some()).collect();
            if (&out, &aside, &behind) == (&v.out, &v.aside, &v.behind) { return now; }
            (v.out, v.aside, v.behind) = (out, aside, behind);
            now = self.look(v, at, on, picks, only);
        }
    }
    /// A thing read by itself: with it only the things behind the actors on it, those behind the actors on these, and so on. `kept`: from what was
    /// found before of who made each succession; else from nothing.
    pub fn read_alone(&self, v: &View, t: Thing, at: u64, kept: bool) -> Now {
        let (mut need, mut todo) = (BTreeSet::new(), vec![t]);
        while let Some(t) = todo.pop() {
            if !need.insert(t) || !self.on(Rule::Deep) { continue; }
            let on = v.held.keys().map(|&c| &self.commits[c]).filter(|c| c.on == t && !matches!(c.kind, Kind::Next(..)));
            todo.extend(on.flat_map(|c| [Some(c.author), if let Kind::Give(a, _) = c.kind { Some(a) } else { None }]).flatten().chain([self.mint[t]]).filter_map(|a| self.behind[a]));
        }
        let mut v = v.clone();
        if !kept { (v.out, v.aside, v.behind) = Default::default(); }
        self.go_round(&mut v, at, 0, &BTreeSet::new(), &|t| need.contains(&t))
    }
    /// All things as they read now, but those that are not asked for: none of these holds anything.
    pub fn look(&self, v: &View, at: u64, on: Thing, picks: &BTreeSet<Node>, only: &dyn Fn(Thing) -> bool) -> Now {
        let (held, nothing, n) = (v.ids(), Set::new(), self.mint.len());
        let sides: Vec<Side> = (0..n).map(|t| self.side(v, t, at)).collect();
        let things: Vec<Reading> = (0..n).map(|t| self.read(t, if only(t) { &held } else { &nothing }, &sides[t], &|x| t == on && picks.contains(&x))).collect();
        let mut now = Now { things, sides, mine: BTreeMap::new(), pending: BTreeSet::new(), free: (0..n).map(|_| Default::default()).collect() };
        self.find_mine(v.me, &mut now);
        now
    }
    fn find_mine(&self, me: Actor, now: &mut Now) {
        now.mine = [(me, Role::Admin)].into();
        loop {
            let more: Vec<(Actor, Role)> = (0..self.behind.len()).filter_map(|a| Some((a, now.role(self.behind[a]?)))).filter(|x| x.1 >= Role::Read && now.mine.get(&x.0) != Some(&x.1)).collect();
            if more.is_empty() { break; }
            now.mine.extend(more);
        }
        now.pending = (0..now.things.len()).filter(|&t| self.undecided(&now.things[t])).collect();
    }
    /// Whether somebody's role hangs on what is open.
    pub fn undecided(&self, r: &Reading) -> bool { r.least != r.most }
    /// The successions passed over behind their actor: made by who is out; and another side's: who made it, or somebody it is sealed to, is out here by a
    /// lowering in a fork, and it was made in knowledge of that.
    fn passed(&self, v: &View, now: &Now) -> (Set, Set) {
        let (mut out, mut aside) = (Set::new(), Set::new());
        for &s in v.held.keys().filter(|&&s| self.is_next(s)) {
            let com = &self.commits[s];
            let Some(is_in) = self.is_in(s, &now.things, &now.sides, &now.mine) else { continue };
            let r = &now.things[com.on];
            let forked: BTreeSet<Node> = r.loops().into_iter().chain(r.decided()).flatten().collect();
            // (who made it knew of the lowering by which this one is out here)
            let knew = |x: Actor| com.against.iter().any(|&t| (forked.contains(&Node::Takes(t)) || !self.on(Rule::Lasts)) && matches!(self.commits[t].kind, Kind::Lower(y, _) if y == x) && r.up(Node::Takes(t)));
            let theirs = if is_in { com.seals.iter().any(|x| r.role(x.to) < x.role && knew(x.to)) } else { com.path.first().is_some_and(|x| knew(x.0)) };
            if theirs && self.on(Rule::Aside) { aside.insert(s); } else if !is_in { out.insert(s); }
        }
        (out, aside)
    }

    /// Whether an end is another side's: who made it, and whomever it is sealed to, is in on some side of the forks behind its actor.
    pub fn of_a_side(&self, v: &View, now: &Now, s: Id) -> bool {
        let (com, r) = (&self.commits[s], &now.things[self.commits[s].on]);
        let has = |x: Actor, l: Role| r.role(x) >= l || self.on_some_side(v, com.on, &|r| r.role(x) >= l);
        com.path.first().is_some_and(|x| has(x.0, Role::Write)) && com.seals.iter().all(|x| has(x.to, x.role))
    }
    /// A thing as it reads from no side at all, and by every end of an actor's keys: what is open there is open to somebody, and the rest is the same for all.
    pub fn from_no_side(&self, v: &View, t: Thing) -> Reading {
        let mut v = v.clone();
        v.since.remove(&t);
        v.trust.remove(&t);
        v.picked.retain(|k, _| self.commits[k.0].on != t);
        v.end.retain(|k, _| k.0 != t);
        self.try_side(&v, t, 0, &BTreeSet::new()).1
    }

    /// Whether some way to settle all of the forks of a thing gives this, each way gone through. For `Only` alone, and to go with it: the rest asks what may stand (`from_no_side`). It takes the acts
    /// that one succession asks about together, else there are too many ways; and where its bound is reached it says yes.
    pub fn on_some_side(&self, v: &View, t: Thing, is: &dyn Fn(&Reading) -> bool) -> bool {
        let mut v = v.clone();
        v.since.remove(&t);
        v.trust.remove(&t);
        v.picked.retain(|k, _| self.commits[k.0].on != t);
        let mut w = self.clone();
        w.off.push(Rule::Apart);
        w.on_some(&v, t, v.held.values().max().copied().unwrap_or(0), &BTreeSet::new(), &mut 48, is)
    }
    fn on_some(&self, v: &View, t: Thing, at: u64, picks: &BTreeSet<Node>, left: &mut usize, is: &dyn Fn(&Reading) -> bool) -> bool {
        if *left == 0 { return true; }
        *left -= 1;
        let (side, r) = self.try_side(v, t, at, picks);
        let forks = self.forks(&r, &side);
        if forks.is_empty() { return is(&r); }
        forks[0].iter().any(|p| { let (mut v, mut n) = (v.clone(), picks.clone()); n.extend(self.pick(&mut v, t, p)); self.on_some(&v, t, at, &n, left, is) })
    }

    // ---- Forks ----
    /// The open forks of a thing that a role commit waits on, each with the ways to settle it.
    pub fn forks(&self, r: &Reading, side: &Side) -> Vec<Vec<Pick>> {
        if !self.undecided(r) { return vec![]; }
        let (mut asked, mut keys, mut rest): (BTreeMap<(Actor, Id), Set>, BTreeSet<Actor>, Vec<Vec<Pick>>) = Default::default();
        for l in r.loops() {
            for &n in &l { match n { Node::Keeps(c, s) => { asked.entry((self.commits[c].author, s)).or_default().insert(c); } Node::Goes(a, _) => { keys.insert(a); } _ => {} } }
            if l.iter().all(|n| matches!(n, Node::Takes(_) | Node::Ends(..))) { rest.push(l.into_iter().map(Pick::Taking).collect()); }
        }
        asked.retain(|_, l| l.iter().any(|&c| !self.is_content(c)));
        let keys = keys.into_iter().map(|a| side.ends[&a].0.iter().map(|&e| Pick::End(a, e)).collect());
        let asked = asked.into_iter().flat_map(|((_, s), l)| if self.on(Rule::Apart) { l.into_iter().filter(|&c| !self.is_content(c)).map(|c| (Set::from([c]), s)).collect() } else { vec![(l, s)] });
        keys.chain(asked.map(|(l, s)| [true, false].map(|k| Pick::Commits(l.clone(), s, k)).to_vec())).chain(rest).collect()
    }
    fn pick(&self, v: &mut View, t: Thing, p: &Pick) -> BTreeSet<Node> {
        match p {
            Pick::Commits(l, s, k) => { for &c in l { v.picked.insert((c, *s), *k); } l.iter().map(|&c| if *k { Node::Keeps(c, *s) } else { Node::Spent(c, *s) }).collect() }
            Pick::End(a, e) => { v.end.insert((t, *a), *e); BTreeSet::new() }
            Pick::Taking(n) => [*n].into(),
        }
    }
    /// Who has a role on one side of an open fork only takes that side.
    fn default_side(&self, v: &mut View, now: &mut Now, t: Thing, at: u64, mut picks: BTreeSet<Node>) {
        if !self.on(Rule::Newcomer) { return; }
        'again: loop {
            // (with a role whatever stands, or with none, no act decides that)
            let r = &now.things[t];
            if may_have(&now.mine, r) == Role::None || now.mine.keys().any(|a| r.least.get(a).is_some_and(|&l| l > Role::None)) { break; }
            for f in self.forks(&now.things[t], &now.sides[t]) {
                let can: Vec<&Pick> = f.iter().filter(|p| { let (mut v, mut n) = (v.clone(), picks.clone()); n.extend(self.pick(&mut v, t, p)); may_have(&now.mine, &self.try_side(&v, t, at, &n).1) > Role::None }).collect();
                if let [p] = can[..] {
                    let was = (picks.len(), v.picked.len(), v.end.len());
                    picks.extend(self.pick(v, t, p));
                    (now.sides[t], now.things[t]) = self.try_side(v, t, at, &picks);
                    if was == (picks.len(), v.picked.len(), v.end.len()) { continue; }
                    continue 'again;
                }
            }
            break;
        }
    }
    pub fn try_side(&self, v: &View, t: Thing, at: u64, picks: &BTreeSet<Node>) -> (Side, Reading) {
        let side = self.side(v, t, at);
        let r = self.read(t, &v.ids(), &side, &|x| picks.contains(&x));
        (side, r)
    }

    // ---- What it shows ----
    /// The forks of a thing, with the commits that it keeps and that it leaves out.
    pub fn entries(&self, v: &View, t: Thing) -> Vec<Entry> {
        let (r, side) = (&v.now().things[t], &v.now().sides[t]);
        // what no side is needed for is no fork: so it asks by a reading that has none
        let free = v.now().free(self, v, t);
        let mut all: BTreeMap<Fork, Entry> = BTreeMap::new();
        let mut add = |fork: Fork, c: Option<Id>, kept: Option<bool>| {
            let e = all.entry(fork.clone()).or_insert(Entry { on: t, fork, kept: Set::new(), out: Set::new(), open: Set::new() });
            if let Some(c) = c { match kept { Some(true) => &mut e.kept, Some(false) => &mut e.out, None => &mut e.open }.insert(c); }
        };
        if self.on(Rule::Shown) {
            for (&c, l) in &r.asks { for &s in l {
                let n = Node::Keeps(c, s);
                if !free.open(n) || free.said(self, c, s) { continue; }
                add(Fork::Commits(self.commits[c].author, s), Some(c), if r.open(n) { None } else { Some(r.up(n)) });
            } }
        }
        // (a fork of keys is of all ends held, also those not gone by; and one on the thing behind an actor shows here where that has the node go by others)
        for &a in side.ends.keys() {
            let all = self.ends(a, &v.ids(), &|l| l).0;
            if all.len() > 1 || all != side.ends[&a].0 { add(Fork::Keys(a), None, None); }
        }
        for (l, open) in r.loops().into_iter().map(|l| (l, true)).chain(r.decided().into_iter().map(|l| (l, false))) {
            let takes: Vec<Node> = l.iter().copied().filter(|n| matches!(n, Node::Takes(_) | Node::Ends(..))).collect();
            for &n in &takes { let (Node::Takes(c) | Node::Ends(c, _)) = n else { continue }; add(Fork::Roles(takes.clone()), Some(c), (!open).then(|| r.up(n))); }
        }
        all.into_values().collect()
    }
}
