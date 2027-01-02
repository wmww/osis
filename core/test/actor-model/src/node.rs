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
    /// When it last made a complete pass: what it wrote since, nobody can have answered.
    pub passed: u64,
    /// Came, and waits for what it names.
    pub waits: BTreeSet<Id>,
    /// When the node first had a role on a thing. Before, it has no side there, whatever it held.
    pub since: BTreeMap<Thing, u64>,
    /// When it came to go by a succession, for each thing.
    pub went: BTreeMap<(Thing, Id), u64>,
    /// What its user chose, or a default: of an act, whatever asks about it; and of an actor's ends.
    pub picked: BTreeMap<Id, bool>,
    pub end: BTreeMap<(Thing, Actor), Id>,
    /// What its user said of a thing.
    pub said: BTreeMap<Thing, Vec<Pick>>,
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
    free: Vec<std::cell::OnceCell<Reading>>,
    /// Each thing as it reads to who knows nothing but the commits, where that is asked.
    neutral: Vec<std::cell::OnceCell<Reading>>,
    /// What is due of each actor's keys (writer.rs).
    pub(crate) due: std::cell::OnceCell<BTreeMap<Actor, Vec<(Id, Role)>>> }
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
    /// A thing as it reads to who has no side and is behind none of its actors: what is open there is in question, for the same nodes or others, and this is the same for all.
    pub fn neutral(&self, w: &World, v: &View, t: Thing) -> &Reading { self.neutral[t].get_or_init(|| { let mut v = v.clone(); (v.out, v.aside, v.behind) = Default::default(); w.from_no_side(&v, t) }) }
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
pub enum Pick { Commits(Set, bool), End(Actor, Id), Taking(Node) }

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
                let side = v.picked.get(&c).copied().or_else(|| {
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
        self.path_in(com.author, &com.path, level, things, sides, mine, false)
    }
    /// Whether who made a succession is out here by a fork further in alone: they came by an actor that has the role, and it is in question who is behind that one.
    fn is_out_by_a_fork(&self, v: &View, now: &Now, s: Id) -> bool {
        let com = &self.commits[s];
        let Kind::Next(_, l) = com.kind else { return false };
        let Some((g, _)) = com.path.first() else { return false };
        // (by an end of its actor's keys that is not the one gone by, where the node cannot tell them apart)
        let rival = |g: Actor, keys: &Set| self.behind[g].is_some() && !now.mine.contains_key(&g) && !self.share(&self.goes_by(v, com.on, g, true).0, keys, l.max(Role::Write)) && self.share(&self.ends(g, &v.ids(), &|l| l).0, keys, l.max(Role::Write));
        now.things[com.on].role(*g) >= l.max(Role::Write) && com.path.iter().any(|(g, keys)| rival(*g, keys)) || now.things[com.on].role(*g) >= l.max(Role::Write) && com.path.iter().zip(com.path.iter().skip(1)).any(|((g, _), (x, _))| self.behind[*g].filter(|_| now.mine.contains_key(g)).is_some_and(|t| {
            let r = &now.things[t];
            r.loops().into_iter().chain(r.decided()).flatten().any(|n| matches!(n, Node::Takes(c) if r.up(n) && matches!(self.commits[c].kind, Kind::Lower(y, m) if y == *x && m < l.max(Role::Write))))
        }))
    }
    /// Whether nothing speaks against that but keys since replaced, of an actor that this node is not behind: those behind it can tell, and say so.
    fn may_be_in(&self, s: Id, now: &Now) -> bool { let Kind::Next(_, l) = self.commits[s].kind else { return false }; self.path_in(self.commits[s].author, &self.commits[s].path, l.max(Role::Write), &now.things, &now.sides, &now.mine, true) != Some(false) }
    /// Whether somebody who is in has said of a succession that who made it is.
    pub fn upheld(&self, v: &View, now: &Now, s: Id) -> bool {
        let t = self.commits[s].on;
        v.held.keys().any(|&c| { let com = &self.commits[c]; com.on == t && com.kind == Kind::Seal && com.roles.contains(&s) && now.things[t].counts(c) })
    }
    fn path_in(&self, a: Actor, path: &[Step], level: Role, things: &[Reading], sides: &[Side], mine: &BTreeMap<Actor, Role>, old: bool) -> Option<bool> {
        let t = self.behind[a].filter(|_| mine.contains_key(&a))?;
        let Some((g, keys)) = path.first() else { return Some(false) };
        if things[t].role(*g) < level { return Some(false); }
        let current = old || sides[t].ends.get(g).is_none_or(|e| self.share(&e.0, keys, level));
        Some(self.path_in(*g, &path[1..], level, things, sides, mine, old).unwrap_or(current))
    }

    // ---- Hearing ----
    fn forget_side(&self, v: &mut View, t: Thing) {
        v.trust.remove(&t);
        v.picked.retain(|&c, _| self.commits[c].on != t);
        v.end.retain(|k, _| k.0 != t);
    }
    /// A node takes `ids` as one batch, at time `at`. `whole`: it then holds all that there is of each thing, and of the keys of the actors on it.
    pub fn hear(&self, v: &mut View, at: u64, ids: &[Id], whole: bool) {
        v.waits.extend(ids.iter().copied().filter(|i| !v.held.contains_key(i)));
        while let Some(&i) = v.waits.iter().find(|&&i| self.waits(i).iter().all(|x| v.held.contains_key(x))) { v.waits.remove(&i); v.held.insert(i, at); v.by_clock.insert(i, at.saturating_add_signed(v.clock)); }
        self.settle(v, at, whole || !self.on(Rule::Began));
    }
    /// Its user says what stands of some of what it is asked: one answer of each question.
    pub fn choose(&self, v: &mut View, at: u64, t: Thing, l: &[Pick]) {
        for p in l {
            // (what they said of the same before goes)
            let fork: Vec<Pick> = self.forks(&v.now().things[t], &v.now().sides[t]).into_iter().find(|f| f.contains(p)).unwrap_or_default();
            let all = v.said.entry(t).or_default();
            all.retain(|x| x != p && !fork.contains(x));
            all.push(p.clone());
        }
        self.settle(v, at, true);
    }
    /// Until its side of a thing begins, a node goes by the commits, by what its own role hangs on in these, and by all that its user said: in whatever order they came or were said. Then it keeps what it has come to.
    fn settle(&self, v: &mut View, at: u64, whole: bool) {
        let had: Vec<bool> = (0..self.mint.len()).map(|t| v.now.as_ref().is_some_and(|n| t < n.things.len() && n.role(t) > Role::None)).collect();
        let n = self.mint.len();
        let nothing = BTreeMap::new();
        for t in (0..n).filter(|t| !v.since.contains_key(t)).collect::<Vec<_>>() { self.forget_side(v, t); }
        let mut now = self.go_round(v, at, &nothing, &|_| true);
        let mut picks: BTreeMap<Thing, BTreeSet<Node>> = BTreeMap::new();
        for t in 0..n {
            if !whole && !v.since.contains_key(&t) { continue; }
            self.default_side(v, &mut now, t, at);
            let said = v.said.get(&t).cloned().unwrap_or_default();
            if !said.is_empty() {
                let l: BTreeSet<Node> = said.iter().flat_map(|p| self.pick(v, t, p)).collect();
                (now.sides[t], now.things[t]) = self.try_side(v, t, at, &l);
                picks.insert(t, l);
            }
            let r = &now.things[t];
            v.trust.insert(t, r.nodes.keys().copied().filter(|&x| matches!(x, Node::Takes(_) | Node::Ends(..)) && r.up(x)).collect());
            for (_, way) in now.sides[t].ends.values() { for &s in way { v.went.entry((t, s)).or_insert(at); } }
        }
        let mut now = self.look(v, at, &picks, &|_| true);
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
    fn go_round(&self, v: &mut View, at: u64, picks: &BTreeMap<Thing, BTreeSet<Node>>, only: &dyn Fn(Thing) -> bool) -> Now {
        // (how often each came to be passed over, and to be another side's: false and true)
        let mut times: BTreeMap<(Id, bool), usize> = BTreeMap::new();
        let mut now = self.look(v, at, picks, only);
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
            now = self.look(v, at, picks, only);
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
        self.go_round(&mut v, at, &BTreeMap::new(), &|t| need.contains(&t))
    }
    /// All things as they read now, but those that are not asked for: none of these holds anything.
    pub fn look(&self, v: &View, at: u64, picks: &BTreeMap<Thing, BTreeSet<Node>>, only: &dyn Fn(Thing) -> bool) -> Now {
        let (held, nothing, n) = (v.ids(), Set::new(), self.mint.len());
        let sides: Vec<Side> = (0..n).map(|t| self.side(v, t, at)).collect();
        let things: Vec<Reading> = (0..n).map(|t| self.read(t, if only(t) { &held } else { &nothing }, &sides[t], &|x| picks.get(&t).is_some_and(|l| l.contains(&x)))).collect();
        let mut now = Now { things, sides, mine: BTreeMap::new(), pending: BTreeSet::new(), free: (0..n).map(|_| Default::default()).collect(), neutral: (0..n).map(|_| Default::default()).collect(), due: Default::default() };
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
        let ring = self.ring(v.me, v.held.keys().copied());
        for &s in v.held.keys().filter(|&&s| self.is_next(s)) {
            let com = &self.commits[s];
            let Some(is_in) = self.is_in(s, &now.things, &now.sides, &now.mine) else { continue };
            let is_in = is_in || self.on(Rule::Upheld) && self.may_be_in(s, now) && self.upheld(v, now, s);
            // (a join is whose the keys are that stay; whom they were given to since, it says itself)
            if let Some(k) = self.stays(s).filter(|_| is_in) {
                if aside.contains(&k) { aside.insert(s); continue; }
                let mut k = Some(k);
                while let Some(x) = k.filter(|&x| x != FIRST && (self.is_in(x, &now.things, &now.sides, &now.mine) != Some(false) || self.may_be_in(x, now) && self.upheld(v, now, x))) { k = self.stays(x); }
                if k.is_some_and(|x| x != FIRST) { out.insert(s); continue; }
            }
            let r = &now.things[com.on];
            let forked: BTreeSet<Node> = r.loops().into_iter().chain(r.decided()).flatten().collect();
            // (who made it knew of the lowering by which this one is out here)
            let knew = |x: Actor, l: Role| com.against.iter().any(|&t| (forked.contains(&Node::Takes(t)) || !self.on(Rule::Lasts)) && matches!(self.commits[t].kind, Kind::Lower(y, m) if y == x && m < l) && r.up(Node::Takes(t)));
            let theirs = if is_in { com.seals.iter().any(|x| r.role(x.to) < x.role && knew(x.to, x.role)) } else { com.path.first().is_some_and(|x| knew(x.0, com.level)) };
            if (theirs || !is_in && self.is_out_by_a_fork(v, now, s)) && self.on(Rule::Aside) { aside.insert(s); } else if !is_in || self.on(Rule::Kept) && self.kept_back(v, now, &ring, s) { out.insert(s); }
        }
        (out, aside)
    }

    /// Whether these keys do not open to this node though it is to have them, no reason is known, and it holds older ones to go on from.
    fn kept_back(&self, v: &View, now: &Now, ring: &Ring, s: Id) -> bool {
        let (f, t) = (self.commits[s].author, self.commits[s].on);
        let Some(&top) = now.mine.get(&f) else { return false };
        LEVELS.into_iter().filter(|&l| l <= top && !self.opens(ring, f, s, l)).any(|l| now.mine.iter().any(|(&g, &r)| g != f && r.min(now.things[t].role(g)) >= l && {
            // (who is in by an actor waits where the keys speak of it: these were not good, or are given together with others that are not its own)
            let k = self.says_of(s, l);
            let need = match self.commits.get(k).map(|c| &c.kind) { Some(Kind::Next(_, r)) => (*r).max(Role::Write), _ => return false };
            top >= need && self.line([k]).into_iter().any(|x| x != k && self.opens(ring, f, x, need)) && !(g != v.me && k != FIRST && self.commits[k].seals.iter().any(|x| x.to == g)) && !self.left_out(v, now, t, s, g, l)
        }))
    }
    /// Whether `g` has a role by each of these ends of its keys: a grant is to some of them, and who goes by another alone finds it without.
    fn granted_to_each(&self, v: &View, r: &Reading, t: Thing, g: Actor, l: Role, ends: &Set) -> bool {
        if g == self.mint[t] || self.behind[g].is_none() { return true; }
        let gives: Vec<Id> = v.held.keys().copied().filter(|&c| self.commits[c].on == t && matches!(self.commits[c].kind, Kind::Give(a, x) if a == g && x >= l) && r.up(Node::Gives(c))).collect();
        ends.iter().all(|&e| gives.iter().any(|&c| self.is_to(c, &[e].into())))
    }
    /// The ends of `g`'s keys that a seed of the actor of `t` goes to: to who is behind `g`, or whose user chose, those gone by. Anybody else goes by the newest grant to `g` that stands:
    /// those that it is to, where there are any.
    pub fn ends_to(&self, v: &View, now: &Now, t: Thing, g: Actor) -> Set {
        let mine = self.goes_by(v, t, g, true).0;
        if v.behind.contains(&g) || v.end.contains_key(&(t, g)) || !self.on(Rule::ToKeys) { return mine; }
        let give = v.held.keys().copied().filter(|&c| self.commits[c].on == t && matches!(self.commits[c].kind, Kind::Give(a, _) if a == g) && now.things[t].counts(c)).max_by_key(|&c| self.key(c));
        let to: Set = self.ends(g, &v.ids(), &|l| l).0.into_iter().filter(|&e| give.is_some_and(|c| self.is_to(c, &[e].into()))).collect();
        if to.is_empty() { mine } else if to.is_disjoint(&mine) { to } else { to.intersection(&mine).copied().collect() }
    }
    /// Whether the keys `e` of the actor of `t` are not to go to `g` at this level though it has the role: who made them left it out, and what that was for is not over.
    /// - Whether it has the role is in question: until that is settled for everybody.
    /// - Which keys are its own is in question, and who made these knew of others: until the fork behind `g` is settled. That is for who can tell its ends apart.
    /// - Its keys were not good, as far as who is not behind `g` can know: until it has others.
    pub fn left_out(&self, v: &View, now: &Now, t: Thing, e: Id, g: Actor, l: Role) -> bool {
        // (by the set that gave the key of this level: a later one of fewer levels says nothing of it)
        let e = self.says_of(e, l);
        if e == FIRST || !self.on(Rule::Left) { return false; }
        let com = &self.commits[e];
        let named: Vec<&Seal> = com.seals.iter().filter(|s| s.to == g).collect();
        if !named.iter().any(|s| s.role < l) { return false; }
        let n = now.neutral(self, v, t);
        if n.least.get(&g).is_none_or(|&r| r < l) || !self.granted_to_each(v, n, t, g, l, &self.goes_by(v, t, g, true).0) { return true; }
        // (for want of a role, by who knew of all the grants there are: they go by another end of its keys, which these are not to)
        let since = || v.held.keys().any(|&c| self.commits[c].on == t && self.key(c) > self.key(e) && matches!(self.commits[c].kind, Kind::Give(a, r) if a == g && r >= l) && now.things[t].counts(c));
        if named.iter().any(|s| s.had < l) && com.by != v.me && !since() && !self.granted_to_each(v, n, t, g, l, &self.ends(g, &v.ids(), &|l| l).0) { return true; }
        let Some(b) = self.behind[g] else { return false };
        let mine = self.ends_to(v, now, t, g);
        if !v.behind.contains(&g) {
            let given = v.held.keys().flat_map(|&c| &self.commits[c].seals).any(|s| (s.of, s.to) == (com.author, g) && self.key_of(s.set, l) == self.key_of(e, l) && s.role >= l && self.share(&s.ends, &mine, l));
            return !given && named.iter().any(|s| s.role < l && s.had >= l && self.share(&s.ends, &mine, l));
        }
        // (the first says its own ends of `g`'s, the rest others that it knew of; who has no side goes by both)
        let short: Vec<&Seal> = named.into_iter().filter(|s| s.role < l && s.had >= l).collect();
        let own = com.seals.iter().find(|s| s.to == g).map(|s| self.line(s.ends.iter().copied())).unwrap_or_default();
        mine.iter().any(|&m| {
            let line = self.line([m]);
            let on = |s: &Seal| s.ends.iter().all(|x| line.contains(x));
            short.iter().any(|s| on(s)) && com.seals.iter().filter(|s| s.to == g).any(|s| s.ends.iter().any(|&x| !line.contains(&x) && !self.line([x]).contains(&m)))
                || short.iter().any(|s| on(s) && !s.ends.iter().all(|x| own.contains(x)))
        }) && self.undecided(now.neutral(self, v, b))
    }
    /// A thing as it reads from no side at all, and by every end of an actor's keys: what is open there is open to somebody, and the rest is the same for all.
    pub fn from_no_side(&self, v: &View, t: Thing) -> Reading {
        let mut v = v.clone();
        v.since.remove(&t);
        self.forget_side(&mut v, t);
        self.try_side(&v, t, 0, &BTreeSet::new()).1
    }

    // ---- Forks ----
    /// The open forks of a thing that a role commit waits on, each with the ways to settle it.
    pub fn forks(&self, r: &Reading, side: &Side) -> Vec<Vec<Pick>> {
        if !self.undecided(r) { return vec![]; }
        let (mut asked, mut keys, mut rest): (BTreeMap<(Actor, Id), Set>, BTreeSet<Actor>, Vec<Vec<Pick>>) = Default::default();
        for l in r.loops() {
            for &n in &l { match n { Node::Keeps(c, s) if r.open(Node::Own(c)) => { asked.entry((self.commits[c].author, s)).or_default().insert(c); } Node::Goes(a, _) => { keys.insert(a); } _ => {} } }
            if l.iter().all(|n| matches!(n, Node::Takes(_) | Node::Ends(..))) { rest.push(l.into_iter().map(Pick::Taking).collect()); }
        }
        asked.retain(|_, l| l.iter().any(|&c| !self.is_content(c)));
        let open = keys.clone();
        let keys = keys.into_iter().map(|a| side.ends[&a].0.iter().map(|&e| Pick::End(a, e)).collect());
        // (which end is the actor's comes first: that may settle what it did)
        asked.retain(|(a, _), _| !open.contains(a));
        let asked: Vec<Set> = if self.on(Rule::Apart) { asked.into_values().flatten().filter(|&c| !self.is_content(c)).collect::<Set>().into_iter().map(|c| [c].into()).collect() } else { asked.into_values().collect() };
        keys.chain(asked.into_iter().map(|l| [true, false].map(|k| Pick::Commits(l.clone(), k)).to_vec())).chain(rest).collect()
    }
    fn pick(&self, v: &mut View, t: Thing, p: &Pick) -> BTreeSet<Node> {
        match p {
            Pick::Commits(l, k) => { 
                v.picked.extend(l.iter().map(|&c| (c, *k)));
                let next = |a: Actor| v.held.keys().copied().filter(move |&s| self.is_next(s) && self.commits[s].author == a);
                l.iter().flat_map(|&c| next(self.commits[c].author).map(move |s| if *k { Node::Keeps(c, s) } else { Node::Spent(c, s) })).collect()
            }
            Pick::End(a, e) => { v.end.insert((t, *a), *e); BTreeSet::new() }
            Pick::Taking(n) => [*n].into(),
        }
    }
    /// Who has a role on one side of an open fork only takes that side.
    fn default_side(&self, v: &mut View, now: &mut Now, t: Thing, at: u64) {
        let mut picks = BTreeSet::new();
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
