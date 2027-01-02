//! People with a node each, things with actors, actors with roles on each other's things: what each node does by itself after
//! a revoke (spec/actors.md §5.5, §7, §8) and what that comes to. Keys are symbols, and a revoked party keeps all it ever
//! opened. What a node reads, says and goes by is osis-perm's; who seals what to whom is this file's.

#![allow(clippy::type_complexity)]

use crate::common::{delta, key, ms, act, sid, tid};
use osis_base::{ActorId, ActingKeyId, CommitId, Role, SuccessionId, Tid};
use osis_perm::{Commit, CommitList, Content, DeltaClass, Gives, Grant, GrantWrite, Keys, InnerAuthor, Moves, Part, PartKind, Perm, Side, Succession, WriteId};
use roles_model::Rng;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

pub const LEVELS: [Role; 3] = [Role::Admin, Role::Write, Role::Read];

/// The rules a control turns off.
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub words: bool,
    /// Only what was had in time is spoken for, whoever wrote it.
    pub by_author: bool,
    pub left_out: bool,
    /// A succession brings its causes with it.
    pub causes: bool,
    /// Whose set was made by who is out is due.
    pub inner_author: bool,
    /// Who made an end and is out hands it over.
    pub hands: bool,
    /// A succession puts out what it does not know to be made by one who is in.
    pub puts: bool,
    /// A leave carries a list.
    pub lists: bool,
    /// The other side of a fork replaces its own keys.
    pub sides: bool,
    /// Where the read key alone is due, an admin replaces that alone.
    pub least: bool,
    /// Whether keys are replaced at all.
    pub at_once: bool,
}

pub const RULES: Rules = Rules { words: true, by_author: true, left_out: true, causes: true, inner_author: true, hands: true, puts: true, lists: true, sides: true, least: true, at_once: true };

#[derive(Clone, Debug)]
struct Seal {
    key: ActingKeyId,
    to: ActorId,
    level: Role,
    by: BTreeSet<ActingKeyId>,
}

#[derive(Clone, Debug)]
enum Body {
    On(Commit),
    Next(Succession),
    /// Seals added on a thing.
    Seals,
}

#[derive(Clone, Debug)]
struct Rec {
    body: Body,
    /// The thing it is on; of a succession, the one behind its actor.
    on: Tid,
    who: usize,
    inner_author: Option<InnerAuthor>,
    level: Role,
    seals: Vec<Seal>,
    causes: Vec<usize>,
    /// Its number among the texts people wrote.
    text: Option<usize>,
}

#[derive(Clone)]
pub struct Node {
    pub perm: Perm,
    held: BTreeMap<usize, u64>,
    /// The successions taken with nothing of what is sealed in them.
    bare: BTreeSet<usize>,
    seals: BTreeMap<(ActingKeyId, ActorId), Seal>,
    opened: BTreeSet<ActingKeyId>,
    pub scope: BTreeSet<Tid>,
    /// The things whose record it holds: it comes with the founder's grants, or a thing would count as read before
    /// (issues/a-thing-counts-as-read-too-early.md).
    records: BTreeSet<Tid>,
    /// It owes nothing by what it has: set as it comes to rest, until it takes something or its scope moves.
    rests: bool,
    /// `Net::roles` and `Net::levels` as last worked out, until the same.
    roles: RefCell<BTreeMap<Tid, Rc<BTreeMap<ActorId, Role>>>>,
    levels: RefCell<Option<Rc<Levels>>>,
}

impl Node {
    /// What it holds or syncs moved.
    fn moved(&mut self) {
        self.rests = false;
        self.roles.take();
        self.levels.take();
    }

    /// The seals of key `k`.
    fn seals_of(&self, k: ActingKeyId) -> impl Iterator<Item = &Seal> {
        self.seals.range((k, ActorId::from_bytes([0; 32]))..).take_while(move |x| x.0.0 == k).map(|x| x.1)
    }
}

/// Who has a role on what: things, each with whether it has an actor, and its grants to people and things.
#[derive(Clone, Debug)]
pub struct Plan {
    pub people: usize,
    pub things: Vec<(bool, Vec<(Who, Role)>)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Who {
    P(usize),
    /// The actor of thing n.
    A(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ev {
    Revoke(usize, usize, Who),
    Lower(usize, usize, Who),
    /// One, or an actor it acts as, gives up what it has on a thing.
    Leave(usize, usize),
    Grant(usize, usize, Who, Role),
    Write(usize, usize),
    Sync(usize, usize),
}

#[derive(Clone)]
pub struct Net {
    pub plan: Plan,
    pub rules: Rules,
    all: Vec<Rec>,
    pub nodes: Vec<Node>,
    pub now: u64,
    keys: u32,
    texts: usize,
}

pub struct Levels {
    pub acts: BTreeMap<ActorId, Role>,
    pub on: BTreeMap<Tid, Role>,
}

pub fn person(p: usize) -> ActorId {
    act(1 + p as u32)
}
pub fn thing(n: usize) -> Tid {
    tid(100 + n as u32)
}
pub fn actor(n: usize) -> ActorId {
    act(200 + n as u32)
}
fn who(w: Who) -> ActorId {
    match w {
        Who::P(p) => person(p),
        Who::A(n) => actor(n),
    }
}
fn cid(i: usize) -> CommitId {
    crate::common::cid(i)
}
fn at(k: &Keys, l: Role) -> Option<ActingKeyId> {
    match l {
        Role::Admin => k.admin,
        Role::Write => Some(k.write),
        _ => Some(k.read),
    }
}

/// A node by itself never comes to rest.
#[derive(Debug)]
pub struct NoRest(pub String);

impl Net {
    pub fn new(plan: &Plan, rules: Rules) -> Net {
        let first = |n: usize| { let k = 1000 * (100 + n as u32); Keys { admin: Some(key(k)), write: key(k + 1), read: key(k + 2) } };
        let own = |p: usize| key(1000 * (1 + p as u32));
        let mut actors: Vec<(ActorId, Option<Keys>)> = (0..plan.people).map(|p| (person(p), Some(Keys::one(own(p))))).collect();
        actors.extend(plan.things.iter().enumerate().filter(|x| x.1.0).map(|(n, _)| (actor(n), Some(first(n)))));
        // (a thing's founder is its first admin)
        let mut perm = Perm::default();
        perm.sync(&Moves { actors: &actors, ..Moves::default() }, &BTreeMap::new());
        let mut net = Net { plan: plan.clone(), rules, all: vec![], nodes: vec![], now: 1, keys: 0, texts: 0 };
        for p in 0..plan.people {
            net.nodes.push(Node { perm: perm.clone(), held: BTreeMap::new(), bare: BTreeSet::new(), seals: BTreeMap::new(), opened: BTreeSet::from([own(p)]), scope: net.under(Who::P(p)), records: BTreeSet::new(), rests: false, roles: RefCell::default(), levels: RefCell::default() });
        }
        for (n, (has, grants)) in plan.things.iter().enumerate() {
            let mint = who(grants[0].0);
            let by = match grants[0].0 {
                Who::P(p) => own(p),
                Who::A(m) => at(&first(m), Role::Admin).unwrap(),
            };
            let parts = grants[1..].iter().map(|&(w, r)| Part { on: thing(n), kind: PartKind::Grant(GrantWrite { actor: who(w), value: Some(Grant::new(r)), list: None }) }).collect();
            let of = |w: Who, l: Role| match w {
                Who::P(p) => own(p),
                Who::A(m) => at(&first(m), l).unwrap(),
            };
            let seals = grants.iter().flat_map(|&(w, r)| LEVELS.into_iter().filter(move |&l| *has && r >= l).map(move |l| (w, l))).map(|(w, l)| Seal { key: at(&first(n), l).unwrap(), to: who(w), level: l, by: [of(w, l)].into() }).collect();
            let id = cid(net.all.len());
            let c = Commit { id, ts: ms(1), received: 1, author: mint, signed: vec![by], word: None, parts };
            net.all.push(Rec { body: Body::On(c), on: thing(n), who: usize::MAX, inner_author: None, level: Role::Admin, seals, causes: vec![], text: None });
        }
        for p in 0..plan.people {
            let mine = (0..net.all.len()).filter(|&i| net.nodes[p].scope.contains(&net.all[i].on)).collect();
            net.take(p, mine);
        }
        net.now = 10;
        net
    }

    /// The things `w` has a role on by the plan, and through actors.
    fn under(&self, w: Who) -> BTreeSet<Tid> {
        let (mut out, mut todo) = (BTreeSet::new(), vec![w]);
        while let Some(w) = todo.pop() {
            for (n, (_, g)) in self.plan.things.iter().enumerate() {
                if g.iter().any(|x| x.0 == w) && out.insert(thing(n)) {
                    todo.push(Who::A(n));
                }
            }
        }
        out
    }

    /// The thing behind actor `f`, where it has one.
    fn behind(&self, f: &ActorId) -> Option<Tid> {
        (0..self.plan.things.len()).find(|&n| actor(n) == *f).map(thing)
    }
    fn actor_of(&self, x: &Tid) -> Option<ActorId> {
        (0..self.plan.things.len()).find(|&n| thing(n) == *x && self.plan.things[n].0).map(actor)
    }

    /// What node `p` opens of who made something.
    fn seen(&self, p: usize, m: &Option<InnerAuthor>) -> Option<InnerAuthor> {
        let m = m.as_ref().filter(|m| self.nodes[p].scope.contains(&m.thing))?;
        Some(InnerAuthor { inner: self.seen(p, &m.inner.clone().map(|x| *x)).map(Box::new), ..m.clone() })
    }

    /// Node `p` takes commits `new` in one batch.
    fn take(&mut self, p: usize, mut new: Vec<usize>) -> bool {
        let mut k = 0;
        while let Some(&i) = new.get(k) {
            k += 1;
            // a succession brings what it was made for
            if matches!(self.all[i].body, Body::Next(_)) && self.rules.causes && self.nodes[p].scope.contains(&self.all[i].on) {
                new.extend(self.all[i].causes.clone());
            }
        }
        let inside = |i: &usize| self.nodes[p].scope.contains(&self.all[*i].on);
        let new: BTreeSet<usize> = new.into_iter().filter(|i| !self.nodes[p].held.contains_key(i) || self.nodes[p].bare.contains(i) && inside(i)).collect();
        if new.is_empty() {
            return false;
        }
        let (mut commits, mut successions) = (vec![], vec![]);
        for &i in &new {
            match &self.all[i].body {
                Body::On(c) => commits.push(Commit { received: self.now, ..c.clone() }),
                Body::Next(s) => successions.push(Succession { received: self.nodes[p].held.get(&i).copied().unwrap_or(self.now), inner_author: self.seen(p, &self.all[i].inner_author), ..s.clone() }),
                Body::Seals => {}
            }
        }
        let seals: Vec<Seal> = new.iter().filter(|&&i| self.nodes[p].scope.contains(&self.all[i].on)).flat_map(|&i| self.all[i].seals.clone()).collect();
        let bare: BTreeSet<usize> = new.iter().copied().filter(|&i| matches!(self.all[i].body, Body::Next(_)) && !self.nodes[p].scope.contains(&self.all[i].on)).collect();
        let records: Vec<(Tid, Option<ActorId>)> = (0..self.plan.things.len()).filter(|&n| !self.nodes[p].records.contains(&thing(n)) && new.contains(&n)).map(|n| (thing(n), Some(who(self.plan.things[n].1[0].0)))).collect();
        let n = &mut self.nodes[p];
        n.moved();
        n.records.extend(records.iter().map(|r| r.0));
        n.bare.retain(|i| !new.contains(i));
        n.bare.extend(bare);
        for i in new {
            n.held.entry(i).or_insert(self.now);
        }
        n.perm.sync(&Moves { records: &records, commits: &commits, successions: &successions, ..Moves::default() }, &BTreeMap::new());
        n.perm.end_batch();
        for s in seals {
            n.seals.insert((s.key, s.to), s);
        }
        loop {
            let more: Vec<ActingKeyId> = n.seals.values().filter(|s| !n.opened.contains(&s.key) && s.by.iter().all(|k| n.opened.contains(k))).map(|s| s.key).collect();
            if more.is_empty() {
                return true;
            }
            n.opened.extend(more);
        }
    }

    /// `p` takes what `q` holds of what it syncs, and every succession.
    pub fn hear(&mut self, p: usize, q: usize) -> bool {
        let (a, b) = (&self.nodes[p], &self.nodes[q]);
        let more = |i: &usize| a.bare.contains(i) && !b.bare.contains(i) && a.scope.contains(&self.all[*i].on);
        let new: Vec<usize> = b.held.keys().copied().filter(|&i| (!a.held.contains_key(&i) || more(&i)) && (matches!(self.all[i].body, Body::Next(_)) || self.nodes[p].scope.contains(&self.all[i].on))).collect();
        // (each at a ms of its own, as one that had read a thing before had what was there in time)
        self.now += u64::from(!new.is_empty());
        self.take(p, new)
    }

    /// What node `p` may act as, and with what role on the things it syncs.
    pub fn levels(&self, p: usize) -> Rc<Levels> {
        if let Some(l) = &*self.nodes[p].levels.borrow() {
            return l.clone();
        }
        let mut lev = Levels { acts: BTreeMap::from([(person(p), Role::Admin)]), on: BTreeMap::new() };
        loop {
            let mut moved = false;
            for x in &self.nodes[p].scope {
                let best = self.roles(p, x).iter().filter_map(|(h, &r)| lev.acts.get(h).map(|&l| r.min(l))).max();
                if best > lev.on.get(x).copied() {
                    lev.on.insert(*x, best.unwrap());
                    moved = true;
                }
                if let Some(f) = self.actor_of(x).filter(|f| best > lev.acts.get(f).copied()) {
                    lev.acts.insert(f, best.unwrap());
                    moved = true;
                }
            }
            if !moved {
                let lev = Rc::new(lev);
                self.nodes[p].levels.replace(Some(lev.clone()));
                return lev;
            }
        }
    }

    pub fn roles(&self, p: usize, x: &Tid) -> Rc<BTreeMap<ActorId, Role>> {
        let n = &self.nodes[p];
        n.roles.borrow_mut().entry(*x).or_insert_with(|| Rc::new(n.perm.grants(x, Side::Own).into_iter().filter_map(|(a, v)| Some((a, v.first()?.role))).collect())).clone()
    }

    /// The keys with which `p` signs as `f` at `l`: of each current set those it holds, if that covers what it goes by.
    fn signs(&self, p: usize, f: &ActorId, l: Role) -> Option<Vec<ActingKeyId>> {
        let n = &self.nodes[p];
        let of = |all: bool| n.perm.actors().ends(f, all).iter().filter_map(|e| at(&e.1, l)).collect::<BTreeSet<_>>();
        let own = of(false);
        if own.is_empty() || !own.is_subset(&n.opened) {
            return None;
        }
        Some(of(true).intersection(&n.opened).copied().collect())
    }

    /// The actors through which `p` may write on `x` at `l`, itself first, each with what it signs with and who that is.
    fn ways(&self, p: usize, x: &Tid, l: Role) -> Vec<(ActorId, Vec<ActingKeyId>, Option<InnerAuthor>)> {
        let lev = self.levels(p);
        self.ways_by(p, x, l, &lev, &mut BTreeSet::new())
    }

    fn ways_by(&self, p: usize, x: &Tid, l: Role, lev: &Levels, on: &mut BTreeSet<Tid>) -> Vec<(ActorId, Vec<ActingKeyId>, Option<InnerAuthor>)> {
        let mut out = vec![];
        for (&h, &r) in &*self.roles(p, x) {
            if r < l || lev.acts.get(&h) < Some(&l) {
                continue;
            }
            let Some(keys) = self.signs(p, &h, l) else { continue };
            let Some(y) = self.behind(&h) else {
                out.push((h, keys, None));
                continue;
            };
            if on.insert(y) {
                if let Some((g, signed, inner)) = self.ways_by(p, &y, l, lev, on).into_iter().next() {
                    out.push((h, keys, Some(InnerAuthor { thing: y, actor: g, signed, inner: inner.map(Box::new) })));
                }
                on.remove(&y);
            }
        }
        out.sort_by_key(|x| x.0 != person(p));
        out
    }

    fn push(&mut self, p: usize, r: Rec) -> usize {
        self.all.push(r);
        let i = self.all.len() - 1;
        self.take(p, vec![i]);
        i
    }

    /// `p` writes on `x` by a way.
    fn write_by(&mut self, p: usize, x: Tid, l: Role, (author, signed, inner_author): (ActorId, Vec<ActingKeyId>, Option<InnerAuthor>), of: impl FnOnce(Commit) -> Commit) -> usize {
        self.now += 1;
        let c = of(Commit { id: cid(self.all.len()), ts: ms(self.now), received: self.now, author, signed, word: None, parts: vec![] });
        self.push(p, Rec { body: Body::On(c), on: x, who: p, inner_author, level: l, seals: vec![], causes: vec![], text: None })
    }

    // ---- what a node does by itself ----

    /// The words `p` has to say. Whether it said any.
    fn words(&mut self, p: usize) -> bool {
        let lev = self.levels(p);
        for x in self.nodes[p].scope.clone() {
            let l = match lev.on.get(&x) {
                Some(&l) if l >= Role::Write => l,
                _ => continue,
            };
            let of: BTreeSet<CommitId> = self.nodes[p].held.keys().filter(|&&i| self.all[i].on == x && matches!(self.all[i].body, Body::On(_))).map(|&i| cid(i)).collect();
            for l in [l, Role::Write] {
                for w in self.ways(p, &x, l) {
                    let by = Commit { id: cid(self.all.len()), ts: ms(self.now + 1), received: self.now + 1, author: w.0, signed: w.1.clone(), word: None, parts: vec![] };
                    let is_in = |c: &CommitId| {
                        let r = &self.all[crate::common::uncid(c)];
                        self.rules.by_author && (r.who == p || self.seen(p, &r.inner_author).is_some_and(|m| self.nodes[p].perm.is_in(&m, r.level)))
                    };
                    let say = self.nodes[p].perm.owed(&by, &x, &of, &is_in);
                    // (all of them: one may stand only by another)
                    let any = !say.is_empty();
                    for word in say {
                        self.write_by(p, x, l, w.clone(), |c| Commit { word: Some(word), ..c });
                    }
                    if any {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// All keys of `f` that some line ends with at `l`.
    fn current(&self, p: usize, f: &ActorId, l: Role) -> BTreeSet<ActingKeyId> {
        self.nodes[p].perm.actors().ends(f, true).iter().filter_map(|e| at(&e.1, l)).collect()
    }

    /// Whether a current key of `f` leads back, by the seals `p` holds, to a key `old` holds.
    fn leads(&self, p: usize, f: &ActorId, old: &BTreeSet<ActingKeyId>) -> bool {
        // (of any level: an admin succession replaces them all)
        let (mut seen, mut todo) = (BTreeSet::new(), LEVELS.iter().flat_map(|&l| self.current(p, f, l)).collect::<Vec<_>>());
        while let Some(k) = todo.pop() {
            if old.contains(&k) {
                return true;
            }
            if seen.insert(k) {
                todo.extend(self.nodes[p].seals_of(k).flat_map(|s| s.by.iter().copied()));
            }
        }
        false
    }

    /// The keys of `f` that are current no more.
    fn old(&self, p: usize, f: &ActorId) -> BTreeSet<ActingKeyId> {
        let mut out: BTreeSet<ActingKeyId> = self.nodes[p].held.keys().filter_map(|&i| if let Body::Next(s) = &self.all[i].body { Some(s) } else { None }).filter(|s| s.actor == *f).flat_map(|s| if let Gives::Keys(k) = s.gives { k.admin.into_iter().chain([k.write, k.read]).collect::<Vec<_>>() } else { vec![] }).collect();
        let n = (0..self.plan.things.len()).find(|&n| actor(n) == *f).unwrap() as u32;
        out.extend((0..3).map(|i| key(1000 * (100 + n) + i)));
        for l in LEVELS {
            for k in self.current(p, f, l) {
                out.remove(&k);
            }
        }
        out
    }

    /// Whether key `k` of `f`, of level `l`, is due at `p` (spec/actors.md §8).
    fn due(&self, p: usize, x: &Tid, f: &ActorId, l: Role, k: ActingKeyId, lev: &Levels) -> bool {
        let n = &self.nodes[p];
        let roles = self.roles(p, x);
        let amiss = |s: &Seal| roles.get(&s.to) < Some(&l) || !s.by.is_subset(&self.current(p, &s.to, l));
        if n.seals_of(k).any(amiss) {
            return true;
        }
        if self.rules.inner_author && !n.perm.actors().ends(f, true).iter().any(|e| at(&e.1, l) == Some(k) && self.made_in(p, f, &e.0)) {
            return true;
        }
        // one that should have it cannot, from p's own hands
        !n.opened.contains(&k) && lev.on.get(x) >= Some(&l) && !self.left(p, x, f, l)
    }

    /// Whether `p` knows set `s` of `f`, and the admin set it is of, to be made by people who are in.
    fn made_in(&self, p: usize, f: &ActorId, s: &SuccessionId) -> bool {
        let is_in = |s: &SuccessionId| *s == SuccessionId::first(f) || {
            let r = &self.all[crate::common::uncid(&(*s).into())];
            self.seen(p, &r.inner_author).is_some_and(|m| self.nodes[p].perm.is_in(&m, r.level))
        };
        is_in(s) && self.nodes[p].perm.actors().admin_set(f, s).is_some_and(|w| is_in(&w))
    }

    /// The ends of `f`'s keys, but for those of the other side of a fork: those `p` does not come to that are due by what is so here, but not
    /// on every side.
    fn tended(&self, p: usize, x: &Tid, f: &ActorId) -> Vec<(SuccessionId, Keys)> {
        let (n, roles) = (&self.nodes[p], self.roles(p, x));
        let actors = n.perm.actors();
        let own: BTreeSet<SuccessionId> = actors.ends(f, false).iter().map(|e| e.0).collect();
        let may = |g: &ActorId, l: Role| n.perm.grants(x, Side::May).get(g).and_then(|v| v.first()).map(|g| g.role) >= Some(l);
        let lacks = |k: ActingKeyId, l: Role| n.seals_of(k).any(|s| s.level == l && roles.get(&s.to) < Some(&l) && may(&s.to, l));
        let out = |s: &SuccessionId| *s != SuccessionId::first(f) && {
            let r = &self.all[crate::common::uncid(&(*s).into())];
            self.seen(p, &r.inner_author).is_some_and(|m| !n.perm.is_in(&m, r.level) && n.perm.may_be_in(&m, r.level))
        };
        let beside = |e: &(SuccessionId, Keys)| out(&e.0) || actors.admin_set(f, &e.0).is_some_and(|w| out(&w)) || LEVELS.into_iter().any(|l| at(&e.1, l).is_some_and(|k| lacks(k, l)));
        actors.ends(f, true).into_iter().filter(|e| !self.rules.sides || own.contains(&e.0) || !beside(e)).collect()
    }

    /// Whether everyone through whom `p` has the role on `x` is left out of `f`'s keys now.
    fn left(&self, p: usize, x: &Tid, f: &ActorId, l: Role) -> bool {
        let lev = self.levels(p);
        let old = self.old(p, f);
        self.roles(p, x).iter().filter(|(h, r)| **r >= l && lev.acts.get(h) >= Some(&l)).all(|(h, _)| self.rules.left_out && self.leads(p, h, &old))
    }

    /// `p` replaces the keys of one actor that are due (spec/actors.md §8). Whether it did.
    fn replace(&mut self, p: usize) -> bool {
        if !self.rules.at_once {
            return false;
        }
        let lev = self.levels(p);
        // each with the sets it names, and whether it replaces the read key alone
        let mut due: Vec<(Tid, ActorId, Role, Vec<(SuccessionId, Keys)>, bool)> = vec![];
        for x in &self.nodes[p].scope {
            let Some(f) = self.actor_of(x) else { continue };
            let Some(&mine) = lev.on.get(x).filter(|&&l| l >= Role::Write) else { continue };
            let (n, all) = (&self.nodes[p], self.tended(p, x, &f));
            let holds = |k: &Keys, l| at(k, l).is_some_and(|k| n.opened.contains(&k));
            let bad = |of: &[(SuccessionId, Keys)], l: Role| of.iter().any(|e| at(&e.1, l).is_some_and(|k| self.due(p, x, &f, l, k, &lev)));
            let held: Vec<_> = all.iter().filter(|e| holds(&e.1, Role::Admin)).cloned().collect();
            // of several admin sets by people who are in, or write sets of one, who made the latest
            let base = |s: &SuccessionId| n.perm.actors().admin_set(&f, s).unwrap();
            let last = |of: BTreeSet<SuccessionId>| {
                let of: Vec<usize> = of.into_iter().filter(|s| *s != SuccessionId::first(&f) && self.made_in(p, &f, s)).map(|s| crate::common::uncid(&s.into())).collect();
                of.len() > 1 && of.iter().max().is_some_and(|&i| self.all[i].who == p)
            };
            if mine == Role::Admin && !held.is_empty() {
                let bases: BTreeSet<SuccessionId> = held.iter().map(|e| base(&e.0)).collect();
                let more = last(if bases.len() > 1 { bases } else { held.iter().map(|e| e.0).collect() });
                let read = self.rules.least && held.len() == 1 && !more && !bad(&held, Role::Admin) && !bad(&held, Role::Write) && holds(&held[0].1, Role::Write);
                if more || LEVELS.into_iter().any(|l| bad(&held, l)) {
                    due.push((*x, f, if read { Role::Write } else { Role::Admin }, held, read));
                }
                continue;
            }
            // each admin set by one who is in, by itself
            for b in all.iter().map(|e| base(&e.0)).collect::<BTreeSet<_>>().into_iter().filter(|b| self.made_in(p, &f, b)) {
                let of: Vec<_> = all.iter().filter(|e| base(&e.0) == b && holds(&e.1, Role::Write)).cloned().collect();
                let more = last(of.iter().map(|e| e.0).collect());
                if more || bad(&of, Role::Write) || bad(&of, Role::Read) {
                    let read = !more && !bad(&of, Role::Write) && of.len() == 1;
                    due.push((*x, f, Role::Write, of, read));
                }
            }
        }
        // an actor behind another first
        let above = |x: &Tid, y: &Tid| self.actor_of(x).is_some_and(|f| self.roles(p, y).contains_key(&f));
        let Some((x, f, l, of, read)) = due.iter().find(|a| !due.iter().any(|b| a.0 != b.0 && above(&b.0, &a.0))).or(due.first()).cloned() else { return false };
        let Some(way) = self.ways(p, &x, l).into_iter().next() else { return false };
        let signed: Vec<ActingKeyId> = of.iter().filter_map(|e| at(&e.1, l)).collect::<BTreeSet<_>>().into_iter().collect();
        let own: BTreeSet<SuccessionId> = self.nodes[p].perm.actors().ends(&f, false).iter().map(|e| e.0).collect();
        // (its own current one, or the only one it could go on from, stays)
        let mut out: Vec<SuccessionId> = if self.rules.puts { of.iter().map(|e| e.0).filter(|s| !self.made_in(p, &f, s)).collect() } else { vec![] };
        if out.len() == of.len() {
            let stays = of.iter().map(|e| e.0).find(|s| own.contains(s)).unwrap_or(of[0].0);
            out.retain(|s| *s != stays);
        }
        self.now += 1;
        let mut new = || { self.keys += 1; key(1_000_000 + self.keys) };
        let keys = Keys { admin: (l == Role::Admin).then(&mut new), write: if read { signed[0] } else { new() }, read: new() };
        let mut old = self.old(p, &f);
        for m in LEVELS {
            old.extend(self.current(p, &f, m).into_iter().filter(|_| m < l || l == Role::Admin || m == l && !read));
        }
        let mut seals = self.seals(p, &x, &keys, &old);
        seals.retain(|s| !read || s.key != keys.write);
        let causes = self.nodes[p].held.keys().copied().filter(|&i| self.all[i].on == x && matches!(self.all[i].body, Body::On(_))).collect();
        let s = Succession { id: sid(self.all.len()), actor: f, ts: ms(self.now), received: self.now, signed, gives: Gives::Keys(keys), names: of.iter().map(|e| e.0).collect(), puts_out: out, inner_author: None };
        let inner_author = Some(InnerAuthor { thing: x, actor: way.0, signed: way.1, inner: way.2.map(Box::new) });
        self.push(p, Rec { body: Body::Next(s), on: x, who: p, inner_author, level: l, seals, causes, text: None });
        let n = &mut self.nodes[p];
        n.opened.extend(keys.admin.into_iter().chain([keys.write, keys.read]));
        true
    }

    /// The seals of `keys` that the grants on `x` ask for, but to those left out, whose keys lead back to one of `old`.
    fn seals(&self, p: usize, x: &Tid, keys: &Keys, old: &BTreeSet<ActingKeyId>) -> Vec<Seal> {
        let mut out = vec![];
        for (&h, &r) in &*self.roles(p, x) {
            for l in LEVELS.into_iter().filter(|&l| r >= l) {
                let Some(k) = at(keys, l) else { continue };
                let by: BTreeSet<ActingKeyId> = self.nodes[p].perm.actors().ends(&h, false).iter().filter_map(|e| at(&e.1, l)).collect();
                if !by.is_empty() && !(self.rules.left_out && self.leads(p, &h, old)) {
                    out.push(Seal { key: k, to: h, level: l, by });
                }
            }
        }
        out
    }

    /// `p` adds the seals that are asked for and lacking.
    fn seal(&mut self, p: usize) -> bool {
        let lev = self.levels(p);
        for x in self.nodes[p].scope.clone() {
            let Some(f) = self.actor_of(&x) else { continue };
            if lev.on.get(&x) < Some(&Role::Read) {
                continue;
            }
            let old = self.old(p, &f);
            let mut add = vec![];
            for l in LEVELS {
                for (_, k) in self.nodes[p].perm.actors().ends(&f, !self.rules.sides) {
                    let Some(id) = at(&k, l).filter(|k| self.nodes[p].opened.contains(k)) else { continue };
                    if self.due(p, &x, &f, l, id, &lev) {
                        continue;
                    }
                    add.extend(self.seals(p, &x, &k, &old).into_iter().filter(|s| s.level == l && !self.nodes[p].seals.contains_key(&(s.key, s.to))));
                }
            }
            if !add.is_empty() {
                self.now += 1;
                self.push(p, Rec { body: Body::Seals, on: x, who: p, inner_author: None, level: Role::Read, seals: add, causes: vec![], text: None });
                return true;
            }
        }
        false
    }

    /// `p`, not in any more, hands an end it made over to the one of those still in (spec/actors.md §8). Whether it did.
    fn hand_over(&mut self, p: usize) -> bool {
        if !self.rules.hands {
            return false;
        }
        for f in self.nodes[p].scope.iter().filter_map(|x| self.actor_of(x)) {
            let n = &self.nodes[p];
            let all = n.perm.actors().ends(&f, true);
            let first = SuccessionId::first(&f);
            let mine = all.iter().find(|e| e.0 != first && self.all[crate::common::uncid(&e.0.into())].who == p && !self.made_in(p, &f, &e.0) && e.1.admin.is_some_and(|k| n.opened.contains(&k)));
            let rest: Vec<SuccessionId> = all.iter().map(|e| e.0).filter(|s| *s != first && self.made_in(p, &f, s)).collect();
            let (Some((i, k)), [to]) = (mine, &rest[..]) else { continue };
            // (one of the same admin set leads back there: that one is replaced)
            if n.perm.actors().admin_set(&f, i) == n.perm.actors().admin_set(&f, to) {
                continue;
            }
            let s = Succession { id: sid(self.all.len()), actor: f, ts: ms(self.now + 1), received: self.now + 1, signed: vec![k.admin.unwrap()], gives: Gives::To(*to), names: vec![*i], puts_out: vec![], inner_author: None };
            let on = self.behind(&f).unwrap();
            self.now += 1;
            self.push(p, Rec { body: Body::Next(s), on, who: p, inner_author: None, level: Role::Admin, seals: vec![], causes: vec![], text: None });
            return true;
        }
        false
    }

    /// `p` does one thing it owes: words, then keys, then seals.
    pub fn owed(&mut self, p: usize) -> bool {
        self.rules.words && self.words(p) || self.hand_over(p) || self.replace(p) || self.seal(p)
    }

    /// `p` does all it owes.
    pub fn alone(&mut self, p: usize) -> Result<bool, NoRest> {
        if self.nodes[p].rests {
            return Ok(false);
        }
        for k in 0..60 {
            if !self.owed(p) {
                self.nodes[p].rests = true;
                return Ok(k > 0);
            }
        }
        Err(NoRest("a node by itself never comes to rest".into()))
    }

    // ---- what people do ----

    /// False where it cannot be, or changes nothing.
    pub fn act(&mut self, e: Ev) -> Result<bool, NoRest> {
        self.now += 1;
        match e {
            Ev::Sync(p, q) => {
                let a = self.hear(p, q);
                let b = self.hear(q, p);
                self.alone(p)?;
                self.alone(q)?;
                return Ok(a || b);
            }
            Ev::Write(p, x) => {
                let x = thing(x);
                if !self.nodes[p].scope.contains(&x) {
                    return Ok(false);
                }
                let Some(w) = self.ways(p, &x, Role::Write).into_iter().next() else { return Ok(false) };
                let i = self.write_by(p, x, Role::Write, w, |c| Commit { parts: vec![Part { on: x, kind: PartKind::Delta(delta(Role::Write, DeltaClass::Plain)) }], ..c });
                self.all[i].text = Some(self.texts);
                self.texts += 1;
            }
            Ev::Grant(p, n, h, r) => {
                let x = thing(n);
                if !self.nodes[p].scope.contains(&x) || h == Who::A(n) || h == Who::P(p) || self.roles(p, &x).get(&who(h)) >= Some(&r) {
                    return Ok(false);
                }
                let Some(w) = self.ways(p, &x, Role::Admin).into_iter().next() else { return Ok(false) };
                self.write_by(p, x, Role::Admin, w, |c| Commit { parts: vec![Part { on: x, kind: PartKind::Grant(GrantWrite { actor: who(h), value: Some(Grant::new(r)), list: None }) }], ..c });
                self.plan.things[n].1.push((h, r));
                for q in 0..self.nodes.len() {
                    self.nodes[q].scope = self.under(Who::P(q));
                    self.nodes[q].moved();
                }
            }
            Ev::Leave(p, n) => {
                let x = thing(n);
                if !self.nodes[p].scope.contains(&x) {
                    return Ok(false);
                }
                let lev = self.levels(p);
                let Some(w) = self.ways(p, &x, Role::Sync).into_iter().filter(|w| lev.acts.get(&w.0) == Some(&Role::Admin)).find_map(|w| Some((w.0, self.signs(p, &w.0, Role::Admin)?, w.2))) else { return Ok(false) };
                let h = w.0;
                // (nobody could replace the keys of an actor whose thing has no admin left)
                if !self.roles(p, &x).iter().any(|(a, r)| *a != h && *r == Role::Admin) {
                    return Ok(false);
                }
                let list = if self.rules.lists { self.list(p, &h, &x, &(h, x)) } else { CommitList::default() };
                self.write_by(p, x, Role::Admin, w, |c| Commit { parts: vec![Part { on: x, kind: PartKind::Grant(GrantWrite { actor: h, value: None, list: Some(list) }) }], ..c });
            }
            Ev::Revoke(p, n, h) | Ev::Lower(p, n, h) => {
                let x = thing(n);
                let to = if matches!(e, Ev::Lower(..)) { Some(Role::Read) } else { None };
                if !self.nodes[p].scope.contains(&x) || h == Who::P(p) || self.roles(p, &x).get(&who(h)).copied() <= to {
                    return Ok(false);
                }
                // (by a way that this leaves)
                let Some(w) = self.ways(p, &x, Role::Admin).into_iter().find(|w| w.0 != who(h)) else { return Ok(false) };
                let list = self.list(p, &who(h), &x, &(w.0, x));
                self.write_by(p, x, Role::Admin, w, |c| Commit { parts: vec![Part { on: x, kind: PartKind::Grant(GrantWrite { actor: who(h), value: to.map(Grant::new), list: Some(list) }) }], ..c });
            }
        }
        let p = match e {
            Ev::Sync(p, _) | Ev::Write(p, _) | Ev::Grant(p, ..) | Ev::Revoke(p, ..) | Ev::Lower(p, ..) | Ev::Leave(p, _) => p,
        };
        self.alone(p)?;
        Ok(true)
    }

    /// The list of a lowering of (`h`, `x`) by the actor of `by` (spec/validity.md §1.7, §1.8).
    fn list(&self, p: usize, h: &ActorId, x: &Tid, by: &(ActorId, Tid)) -> CommitList {
        let perm = &self.nodes[p].perm;
        let mut all = perm.resting(h, x);
        let named: Vec<CommitId> = all.iter().filter_map(|c| if let Body::On(c) = &self.all[crate::common::uncid(c)].body { Some(c) } else { None }).flat_map(|c| c.parts.iter().filter_map(|p| if let PartKind::Grant(g) = &p.kind { g.list.as_ref() } else { None }).flat_map(|l| l.commits().to_vec()).collect::<Vec<_>>()).filter(|c| perm.holds(c)).collect();
        all.extend(named);
        let out = perm.unlisted(&all, by, by.0 == *h);
        CommitList::new(all.into_iter().filter(|c| !out.contains(c)))
    }

    /// All in `live` exchange all, and act: at once, or in turn, each hearing the rest first. The rounds it took to rest.
    pub fn settle(&mut self, live: &[usize], at_once: bool, rng: &mut Rng) -> Result<usize, NoRest> {
        for round in 0..14 {
            self.now += 1;
            self.exchange(live);
            self.now += 1;
            let mut did = false;
            let order: Vec<usize> = rng.perm(live.len()).into_iter().map(|k| live[k]).collect();
            for p in order {
                if !at_once {
                    while live.iter().any(|&q| q != p && self.hear(p, q)) {}
                }
                did |= self.alone(p)?;
            }
            if !did {
                return Ok(round);
            }
        }
        Err(NoRest(format!("never comes to rest, all acting {}", if at_once { "at once" } else { "in turn" })))
    }

    pub fn exchange(&mut self, live: &[usize]) {
        loop {
            let mut did = false;
            for &p in live {
                for &q in live {
                    did |= p != q && self.hear(p, q);
                }
            }
            if !did {
                return;
            }
        }
    }

    // ---- hostile acts ----

    /// `p` makes up something with keys it holds of some actor, at some date, and shows it to `to` alone. `leaves`: also that it leaves.
    pub fn make_up(&mut self, p: usize, leaves: bool, to: usize, rng: &mut Rng) -> usize {
        self.now += 1;
        let of: Vec<(usize, (SuccessionId, Keys))> = (0..self.plan.things.len()).filter(|&n| self.plan.things[n].0).flat_map(|n| self.sets(n).into_iter().map(move |k| (n, k))).filter(|(_, (_, k))| k.admin.is_some_and(|a| self.nodes[p].opened.contains(&a)) || self.nodes[p].opened.contains(&k.write)).collect();
        let ts = ms(if rng.below(2) == 0 { 2 + rng.below(self.now as usize) as u64 } else { self.now });
        let id = cid(self.all.len());
        // as itself, or as an actor it once was behind
        let (f, (set, k), on) = if of.is_empty() || rng.below(3) == 0 { (person(p), (SuccessionId::first(&person(p)), Keys::one(key(1000 * (1 + p as u32)))), None) } else { let (n, k) = of[rng.below(of.len())]; (actor(n), k, Some(n)) };
        let top = k.admin.filter(|a| self.nodes[p].opened.contains(a));
        let inner_author = on.map(|n| InnerAuthor { thing: thing(n), actor: person(p), signed: vec![key(1000 * (1 + p as u32))], inner: None });
        // (a person has nothing behind it: its keys are not replaced, spec/actors.md §2)
        if let Some(n) = on.filter(|_| rng.below(4) < 2) {
            let mut new = || { self.keys += 1; key(1_000_000 + self.keys) };
            let keys = Keys { admin: top.map(|_| new()), write: new(), read: new() };
            self.nodes[p].opened.extend(keys.admin.into_iter().chain([keys.write, keys.read]));
            self.nodes[p].moved();
            let s = Succession { id: SuccessionId(id.0), actor: f, ts, received: self.now, signed: vec![top.unwrap_or(k.write)], gives: Gives::Keys(keys), names: vec![set], puts_out: vec![], inner_author: None };
            self.all.push(Rec { body: Body::Next(s), on: thing(n), who: p, inner_author, level: top.map_or(Role::Write, |_| Role::Admin), seals: vec![], causes: vec![], text: None });
        } else {
            let n = rng.below(self.plan.things.len());
            let x = thing(n);
            let people = self.nodes.len();
            let level = if top.is_some() { Role::Admin } else { Role::Write };
            let any: Vec<CommitId> = (0..self.all.len()).filter(|&i| self.all[i].on == x && matches!(self.all[i].body, Body::On(_))).map(cid).collect();
            let some = |rng: &mut Rng| CommitList::new(any.iter().copied().filter(|_| rng.below(2) == 0));
            let kind = match rng.below(6) {
                0 | 1 => PartKind::Grant(GrantWrite { actor: person(rng.below(people)), value: Some(Grant::new(Role::Admin)), list: None }),
                2 | 3 => PartKind::Grant(GrantWrite { actor: person(rng.below(people)), value: None, list: Some(some(rng)) }),
                _ => PartKind::Delta(delta(Role::Write, DeltaClass::Plain)),
            };
            let kind = if !leaves && matches!(&kind, PartKind::Grant(g) if g.actor == person(p)) { PartKind::Delta(delta(Role::Write, DeltaClass::Plain)) } else { kind };
            // now and then with words for its friends' made-up acts, against whatever took them
            let word = (rng.below(3) == 0).then(|| osis_perm::Word { on: x, names: some(rng), against: (0..self.all.len()).filter(|&i| matches!(self.all[i].body, Body::Next(_)) || self.all[i].on == x).map(cid).collect() });
            let c = Commit { id, ts, received: self.now, author: f, signed: vec![top.unwrap_or(k.write)], word, parts: vec![Part { on: x, kind }] };
            self.all.push(Rec { body: Body::On(c), on: x, who: p, inner_author, level, seals: vec![], causes: vec![], text: None });
        }
        let i = self.all.len() - 1;
        if matches!(self.all[i].body, Body::Next(_)) || self.nodes[to].scope.contains(&self.all[i].on) {
            self.take(to, vec![i]);
        }
        i
    }

    /// Every set of keys that the actor of thing `n` was ever given, by name.
    fn sets(&self, n: usize) -> Vec<(SuccessionId, Keys)> {
        let (f, k) = (actor(n), 1000 * (100 + n as u32));
        let first = Keys { admin: Some(key(k)), write: key(k + 1), read: key(k + 2) };
        let next = self.all.iter().filter_map(|r| if let Body::Next(s) = &r.body { Some(s) } else { None }).filter(|s| s.actor == f).filter_map(|s| if let Gives::Keys(k) = s.gives { Some((s.id, k)) } else { None });
        std::iter::once((SuccessionId::first(&f), first)).chain(next).collect()
    }

    // ---- what is wanted ----

    /// The revokes held by `live` that stand at who has heard all, each with whom it took and from what.
    pub fn is_fork(&self, live: &[usize]) -> bool {
        live.iter().any(|&p| !self.nodes[p].perm.unsure().is_empty())
    }

    /// What is wanted and is not so once `live` have heard all.
    pub fn wrong(&self, live: &[usize]) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let lev: Vec<Rc<Levels>> = (0..self.nodes.len()).map(|p| self.levels(p)).collect();
        for (n, (has, _)) in self.plan.things.iter().enumerate() {
            let x = thing(n);
            let inn = |l: Role| live.iter().copied().filter(|&p| lev[p].on.get(&x) >= Some(&l)).collect::<Vec<_>>();
            let readers = inn(Role::Read);
            let admins = inn(Role::Admin);
            if admins.windows(2).any(|w| self.roles(w[0], &x) != self.roles(w[1], &x)) {
                out.insert("two admins judge the roles apart".into());
            }
            // (one who may say nothing of what it alone had in time)
            if admins.first().is_some_and(|&a| readers.iter().any(|&p| self.roles(p, &x) != self.roles(a, &x))) {
                out.insert("(kept) one below admin reads the roles otherwise".into());
            }
            if !has {
                continue;
            }
            let f = actor(n);
            // who judges it: whoever syncs a thing it has a role on, or is behind it
            let judges: Vec<usize> = live.iter().copied().filter(|&p| lev[p].on.contains_key(&x) || self.nodes[p].scope.iter().any(|y| lev[p].on.contains_key(y) && self.roles(p, y).contains_key(&f))).collect();
            // one that had a rival first which somebody out made is in a fork by a revoked admin, for its user to end
            let astray = |j: usize| {
                let own = self.nodes[j].perm.actors().ends(&f, false);
                let ins = self.reaches(live, &x, Role::Write);
                !self.nodes[j].perm.forks().keys.is_empty() && self.all.iter().any(|r| matches!(&r.body, Body::Next(s) if s.actor == f && matches!(s.gives, Gives::Keys(k) if own.iter().any(|o| o.1.write == k.write))) && !ins.contains(&person(r.who)))
            };
            let left: Vec<usize> = judges.iter().copied().filter(|&j| astray(j)).collect();
            if !left.is_empty() {
                out.insert("(kept) one goes by a rival that somebody out made".into());
            }
            let judges: Vec<usize> = judges.into_iter().filter(|j| !left.contains(j)).collect();
            for l in LEVELS {
                let who = inn(l);
                // (who revoked all others and replaced the keys left, or lost what made that stand: nobody still in holds the key of an end)
                let lost = |p: usize| {
                    let ends = self.nodes[p].perm.actors().ends(&f, true);
                    !ends.iter().any(|e| self.made_in(p, &f, &e.0)) && !admins.iter().any(|&q| ends.iter().any(|e| at(&e.1, Role::Admin).is_some_and(|k| self.nodes[q].opened.contains(&k))))
                };
                if who.first().is_some_and(|&p| lost(p)) {
                    out.insert("(kept) an actor whose keys only one who is out has".into());
                    continue;
                }
                for &p in &who {
                    let Some(keys) = self.signs(p, &f, l) else {
                        out.insert(format!("one still in is locked out at {l:?}"));
                        continue;
                    };
                    for &j in &judges {
                        if !self.nodes[j].perm.actors().is_by_keys(&f, &keys, l) {
                            out.insert("a judge does not take one still in".into());
                        }
                    }
                }
                if who.is_empty() {
                    continue;
                }
                // whoever was revoked, by any of the living who is in
                let ins: BTreeSet<ActorId> = self.reaches(live, &x, l);
                for q in (0..self.nodes.len()).filter(|&q| !ins.contains(&person(q))) {
                    let keys: Vec<ActingKeyId> = self.nodes[q].opened.iter().copied().collect();
                    for &j in &judges {
                        if self.nodes[j].perm.actors().is_by_keys(&f, &keys, l) {
                            out.insert("a judge still takes one revoked".into());
                        }
                    }
                }
            }
        }
        out
    }

    /// The people with the role `l` on `x` through whatever.
    fn reaches(&self, live: &[usize], x: &Tid, l: Role) -> BTreeSet<ActorId> {
        let (mut out, mut seen, mut todo) = (BTreeSet::new(), BTreeSet::new(), vec![*x]);
        while let Some(x) = todo.pop() {
            if !seen.insert(x) {
                continue;
            }
            // (as one who reads it sees, one gone where nobody else does)
            let Some(p) = live.iter().copied().chain(0..self.nodes.len()).find(|&p| self.nodes[p].scope.contains(&x) && self.levels(p).on.contains_key(&x)) else { continue };
            for (&h, _) in self.roles(p, &x).iter().filter(|y| *y.1 >= l) {
                match self.behind(&h) {
                    Some(y) => todo.push(y),
                    None => { out.insert(h); }
                }
            }
        }
        out
    }

    /// Whether the author of text `i` has write there as `p` reads it, whoever wrote as it.
    pub fn author_in(&self, p: usize, i: usize) -> bool {
        let Body::On(c) = &self.all[i].body else { return false };
        // (one let in again has nothing back from before: spec/validity.md §2.3)
        let had = self.nodes[p].perm.history(&c.author, &self.all[i].on);
        self.roles(p, &self.all[i].on).get(&c.author) >= Some(&Role::Write) && had.iter().all(|h| h.1.first().map(|g| g.role) >= Some(Role::Write))
    }

    /// Of what people wrote as content: per one, who, on what, and at which of `live` that read it it does not count.
    pub fn written(&self, live: &[usize]) -> Vec<(usize, usize, Tid, Vec<usize>, Vec<usize>)> {
        let mut out = vec![];
        for (i, r) in self.all.iter().enumerate() {
            let Body::On(c) = &r.body else { continue };
            if !c.parts.iter().any(|p| matches!(p.kind, PartKind::Delta(_))) {
                continue;
            }
            let at = |ok: bool| live.iter().copied().filter(|&p| self.nodes[p].held.contains_key(&i) && self.levels(p).on.contains_key(&r.on) && (self.nodes[p].perm.content(&WriteId(c.id, 0)) == Some(Content::Valid)) == ok).collect::<Vec<_>>();
            out.push((i, r.who, r.on, at(true), at(false)));
        }
        out
    }

    /// Whether `p` has write on `x` at the end.
    pub fn still(&self, live: &[usize], p: usize, x: &Tid) -> bool {
        self.reaches(live, x, Role::Write).contains(&person(p))
    }

    /// What node `p` reads: the roles on each thing it has one on, and whether each text it holds counts, by its number among
    /// those people wrote.
    pub fn reading(&self, p: usize) -> (BTreeMap<Tid, BTreeMap<ActorId, Role>>, BTreeMap<usize, bool>) {
        let lev = self.levels(p);
        let roles = self.nodes[p].scope.iter().filter(|x| lev.on.contains_key(x)).map(|x| (*x, (*self.roles(p, x)).clone())).collect();
        let texts = self.nodes[p].held.keys().filter_map(|&i| if let Body::On(c) = &self.all[i].body { Some((self.all[i].text?, c.id, self.all[i].on)) } else { None }).filter(|t| lev.on.contains_key(&t.2)).map(|(n, id, _)| (n, self.nodes[p].perm.content(&WriteId(id, 0)) == Some(Content::Valid))).collect();
        (roles, texts)
    }

    /// Whether some fork of keys waits for `p`, who made the latest admin set.
    pub fn waits_for(&self, live: &[usize], p: usize) -> bool {
        live.iter().flat_map(|&q| self.nodes[q].perm.forks().keys).any(|k| k.rivals.iter().max().is_some_and(|s| self.all[crate::common::uncid(&(*s).into())].who == p))
    }

    /// Who wrote text number `n`.
    pub fn text_by(&self, n: usize) -> usize {
        self.all.iter().find(|r| r.text == Some(n)).unwrap().who
    }

    pub fn text_on(&self, n: usize) -> Tid {
        self.all.iter().find(|r| r.text == Some(n)).unwrap().on
    }

    /// Whether `p` is an admin of thing `n` as it reads it.
    pub fn is_admin(&self, p: usize, n: usize) -> bool {
        self.levels(p).on.get(&thing(n)) == Some(&Role::Admin)
    }

    /// Whether a thing is pending at `p`, on a fork of grants or a hidden role commit that matters.
    pub fn open_at(&self, p: usize) -> bool {
        !self.nodes[p].perm.pending().is_empty()
    }

    /// Whether what a hostile party made up counts at `p`.
    pub fn made_up_counts(&self, p: usize, i: usize) -> bool {
        let Body::On(c) = &self.all[i].body else { return false };
        self.levels(p).on.contains_key(&self.all[i].on) && (0..c.parts.len() as u32).any(|k| { let id = WriteId(c.id, k); self.nodes[p].perm.content(&id) == Some(Content::Valid) || self.nodes[p].perm.applies(&id) == Some(true) })
    }

    /// Whether a thing with an actor has nobody of `live` left as an admin.
    pub fn adminless(&self, live: &[usize]) -> bool {
        (0..self.plan.things.len()).any(|n| self.plan.things[n].0 && !live.iter().any(|&p| self.levels(p).on.get(&thing(n)) == Some(&Role::Admin)))
    }

    /// Whether `bad` has a role here on what commit `i` of `b` is on, as `p` reads it with nothing made up: who revoked it had that role by a grant
    /// that `p` heard of too late, and only the revoker itself speaks for that.
    pub fn still_in_at(&self, p: usize, bad: usize, i: usize, b: &Net) -> bool {
        self.roles(p, &b.all[i].on).contains_key(&person(bad))
    }

    pub fn successions(&self) -> usize {
        self.all.iter().filter(|r| matches!(r.body, Body::Next(_))).count()
    }
    pub fn by_admins(&self) -> usize {
        self.all.iter().filter(|r| matches!(r.body, Body::Next(_)) && r.level == Role::Admin).count()
    }
    /// Whether `p` has a role on thing `n` through anything.
    pub fn still_any(&self, live: &[usize], p: usize, n: usize) -> bool {
        self.reaches(live, &thing(n), Role::Sync).contains(&person(p))
    }

    pub fn commits(&self) -> usize {
        self.all.len()
    }

    pub fn story(&self) -> String {
        self.all.iter().enumerate().filter(|x| x.0 < 26 || x.0 + 14 > self.all.len()).map(|(i, r)| match &r.body {
            Body::On(c) => format!("  {i}: P{} on {:?} as {:?} keys {:?} at {}: {:?} {:?}\n", r.who as isize, short(r.on.as_bytes()), short(c.author.as_bytes()), c.signed.iter().map(ks).collect::<Vec<_>>(), c.ts.wall_ms().0, c.parts.iter().map(|p| match &p.kind { PartKind::Grant(g) => format!("{:?}: {:?} list {:?}", short(g.actor.as_bytes()), g.value.map(|v| v.role), g.list.as_ref().map(|l| l.commits().iter().map(crate::common::uncid).collect::<Vec<_>>())), _ => "text".into() }).collect::<Vec<_>>(), c.word.as_ref().map(|w| (w.names.commits().iter().map(crate::common::uncid).collect::<Vec<_>>(), w.against.iter().map(crate::common::uncid).collect::<Vec<_>>()))),
            Body::Next(s) => format!("  {i}: P{} next of {:?} signed {:?} at {} names {:?} but {:?} gives {:?} seals {:?}\n", r.who as isize, short(s.actor.as_bytes()), s.signed.iter().map(ks).collect::<Vec<_>>(), s.ts.wall_ms().0, s.names.iter().map(nm).collect::<Vec<_>>(), s.puts_out.iter().map(nm).collect::<Vec<_>>(), match s.gives { Gives::Keys(k) => LEVELS.iter().filter_map(|&l| at(&k, l)).map(|k| ks(&k)).collect::<Vec<_>>(), _ => vec![] }, r.seals.iter().map(|s| (ks(&s.key), short(s.to.as_bytes()))).collect::<Vec<_>>()),
            Body::Seals => format!("  {i}: P{} seals {:?}\n", r.who, r.seals.iter().map(|s| (ks(&s.key), short(s.to.as_bytes()))).collect::<Vec<_>>()),
        }).collect()
    }
}

fn short(id: &[u8]) -> u32 {
    u32::from_be_bytes(id[..4].try_into().unwrap())
}
fn ks(k: &ActingKeyId) -> u32 {
    u32::from_be_bytes(k.0[..4].try_into().unwrap())
}
/// A set by the number of its succession; the first: -1.
fn nm(s: &SuccessionId) -> i64 {
    if s.0[8..].iter().all(|b| *b == 0) { crate::common::uncid(&(*s).into()) as i64 } else { -1 }
}
