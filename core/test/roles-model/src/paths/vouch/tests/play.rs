//! Honest admins of a team A and of a thing D it administers, some not syncing D, who grant, lower, remove, leave, close
//! nothing, write, sync and take back removals, each node writing lists and vouches by the writers' rule; everyone then
//! hears all. After that removed ones make up acts and words of any date, the honest go on, and so again.

use super::*;
use small::{control, differ, show};

/// The writers' rule, and its controls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Manner {
    pub vouches: bool,
    /// Vouches for all it can or, where its own role would go with that, for no taking. Off: leaves out what takes its role.
    pub whole: bool,
    /// Leaves out what takes the removal's own ground, which is a fork to be shown. Off: vouches for it too.
    pub beside: bool,
}

pub const MANNER: Manner = Manner { vouches: true, whole: true, beside: true };

const PEOPLE: usize = 6;

struct Node {
    held: Set,
    trust: Set,
    got: BTreeMap<Id, u32>,
    syncs_d: bool,
}

struct Play {
    f: Facts,
    nodes: Vec<Node>,
    now: u32,
    how: How,
    manner: Manner,
    /// (removal, voucher, thing): the vouches written.
    wrote: BTreeMap<(Id, Thing, Thing), u32>,
    named: u64,
    commits: u64,
}

const LATE: Key = (u32::MAX, 0, 0);

impl Play {
    fn read(&self, n: usize) -> Reading {
        read(&self.f, self.how, &self.nodes[n].held, &self.nodes[n].trust)
    }
    /// The best role of `n` on `on` and a path giving it.
    fn role(&self, r: &Reading, n: usize, on: Thing) -> (Role, Vec<Thing>) {
        let who = n as Thing;
        let paths: &[&[Thing]] = if on == A { &[&[]] } else { &[&[A], &[]] };
        let k = (self.now, 0, 0);
        paths.iter().map(|p| (r.along(&self.f, who, p, on, k), p.to_vec())).max_by_key(|x| x.0).unwrap()
    }
    fn made(&mut self, n: usize, i: Id) {
        self.nodes[n].held.insert(i);
        self.nodes[n].got.insert(i, self.now);
        let r = self.read(n);
        self.nodes[n].trust = r.trust(&self.f);
    }
    /// What a lowering of `e` asks after, of what `had` holds: what rests on it, and what that names.
    fn asked(&self, e: Grant, had: &dyn Fn(Id) -> bool) -> Vec<Id> {
        let w = &self.f.w;
        let mine: Vec<Id> = (0..w.commits.len()).filter(|&i| had(i) && (w.rests(i).contains(&e) || (w.leave(i) && w.sets(i) == Some(e)))).collect();
        let named: Vec<Id> = mine.iter().filter_map(|&i| list_of(w, i)).flat_map(|l| l.iter().copied()).filter(|&i| had(i)).collect();
        mine.into_iter().chain(named).collect::<BTreeSet<Id>>().into_iter().collect()
    }
    /// Whether `i` stands in `r`, a vouch by any word of it.
    fn stands(&self, r: &Reading, i: Id) -> bool {
        r.any(i) || (on_removal(&self.f.w, i).is_some() && r.words.iter().any(|x| x.0 == i))
    }
    /// Whether `i` takes one of the grants `hops`, or closes its actor, with no standing giving on it since (spec/validity.md §1.8).
    fn against(&self, r: &Reading, i: Id, hops: &[Grant]) -> bool {
        let w = &self.f.w;
        let since = |e: Grant| r.on.keys().any(|&g| w.sets(g) == Some(e) && !w.leave(g) && left(w, g).0 == Role::Admin && r.gives(g) && w.key(g) > w.key(i));
        takes(w, i) && w.grant_class(i) && (w.sets(i).is_some_and(|e| hops.contains(&e) && !since(e)) || w.closes(i).is_some_and(|t| hops.iter().any(|e| e.0 == t)))
    }
    fn lower(&mut self, n: usize, who: Thing, on: Thing, kind: Kind) -> bool {
        let was = self.read(n);
        let (role, path) = self.role(&was, n, on);
        if role != Role::Admin {
            return false;
        }
        let i = self.f.w.push(n as Thing, self.now, &path, on, kind);
        if self.f.w.leave(i) || !self.f.w.well(i) {
            return false;
        }
        let hops = self.f.w.rests(i).to_vec();
        let all: Vec<Id> = self.asked((who, on), &|x| x != i && self.nodes[n].held.contains(&x)).into_iter().filter(|&x| self.stands(&was, x) && !self.against(&was, x, &hops)).collect();
        self.f.w.edit(i, |k| k.listing(list(&all)));
        self.made(n, i);
        true
    }
    fn grant(&mut self, n: usize, on: Thing, kind: Kind, role: Role) -> bool {
        let r = self.read(n);
        let (had, path) = self.role(&r, n, on);
        if had < role {
            return false;
        }
        let i = self.f.w.push(n as Thing, self.now, &path, on, kind);
        self.made(n, i);
        true
    }
    /// `n` takes what `from` holds, then vouches for what falls and it had in time.
    fn take(&mut self, n: usize, from: &Set) {
        let new: Vec<Id> = from.iter().copied().filter(|i| !self.nodes[n].held.contains(i) && (self.nodes[n].syncs_d || self.f.w.commits[*i].on == A)).collect();
        for i in new {
            self.nodes[n].held.insert(i);
            self.nodes[n].got.insert(i, self.now);
        }
        let r = self.read(n);
        self.nodes[n].trust = r.trust(&self.f);
        self.vouch(n);
    }
    /// Whether `x` stands at `n`'s node, and the removals `rs` with it, by its word for `x` alone against each.
    fn saves(&self, n: usize, rs: &Set, x: Id) -> bool {
        let on = self.f.w.commits[x].on;
        let (_, path) = self.role(&self.read(n), n, on);
        let (mut g, mut held) = (self.f.clone(), self.nodes[n].held.clone());
        held.extend(rs.iter().map(|&r| g.vouch(n as Thing, self.now + 1, &path, on, r, &[x])));
        let then = read(&g, self.how, &held, &self.nodes[n].trust);
        then.any(x) && rs.iter().all(|&r| then.takes(r))
    }
    /// The later lowerings that alone take `x` down in `r`: none where it stands, or falls for another reason too.
    fn felled(&self, r: &Reading, x: Id) -> Option<Set> {
        let w = &self.f.w;
        if self.f.backs.iter().any(|&b| r.any(b) && on_removal(w, b).is_some_and(|o| w.cid(o) == w.cid(x))) {
            return None;
        }
        let (mut all, need) = (Set::new(), if is_content(w, x) { Role::Write } else { Role::Admin });
        for &e in w.rests(x) {
            let word = |c: Id| names(w, c, x) && r.words.contains(&(c, x));
            let on = |c: Id| w.sets(c) == Some(e) && takes(w, c) && r.takes(c) && w.cid(c) != w.cid(x) && left(w, c).0 < need;
            let since = |g: Option<Id>| r.on.keys().copied().filter(|&c| on(c) && g.is_none_or(|g| w.key(c) > w.key(g))).collect::<Vec<Id>>();
            let givers = r.on.keys().copied().filter(|&g| w.sets(g) == Some(e) && !w.leave(g) && r.gives(g) && w.key(g) < key(w, x) && left(w, g).0 >= need).map(Some);
            let answered = |c: Id| word(c) || r.words.iter().any(|&(v, y)| y == x && on_removal(w, v).is_some_and(|o| w.cid(o) == w.cid(c)));
            let one = givers.chain(w.is_record(e).then_some(None)).find_map(|g| {
                let cuts = since(g);
                cuts.iter().all(|&c| w.key(c) > key(w, x)).then(|| cuts.into_iter().filter(|&c| removal(w, c) && !answered(c)).collect::<Set>())
            })?;
            all.extend(one.iter().copied());
        }
        // (one that names it was removed too, and what took its word is asked apart)
        if all.iter().any(|&c| names(w, c, x)) {
            return None;
        }
        (!all.is_empty()).then_some(all)
    }
    /// What `n` would vouch for on `on`, per removal, and the path: what it had in time of what a standing removal strikes and
    /// nobody keeps, as far as that then stands with all its words given at once. None where its words would not stand.
    fn owed(&self, n: usize, on: Thing) -> Option<(Vec<Thing>, BTreeMap<Id, Vec<Id>>)> {
        let (w, me) = (&self.f.w, &self.nodes[n]);
        let now = self.read(n);
        let (role, path) = self.role(&now, n, on);
        if role < Role::Write {
            return None;
        }
        let mut keep: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
        for r in me.held.iter().copied().filter(|&r| removal(w, r) && now.takes(r)) {
            let in_time = |i: Id| me.got.get(&i).is_some_and(|&g| g <= w.commits[r].ts && g < me.got[&r]);
            let said = |x: Id| names(w, r, x) || now.words.iter().any(|&(v, y)| y == x && on_removal(w, v).is_some_and(|o| w.cid(o) == w.cid(r)));
            let own = w.rests(r).to_vec();
            let l: Vec<Id> = self.asked(w.sets(r).unwrap(), &|x| x != r && in_time(x) && key(w, x) < w.key(r)).into_iter().filter(|&x| w.commits[x].on == on && !said(x) && (role == Role::Admin || is_content(w, x)) && !(self.manner.beside && self.against(&now, x, &own))).collect();
            if !l.is_empty() {
                keep.insert(r, l);
            }
        }
        let mine: Vec<Grant> = std::iter::once(n as Thing).chain(path.iter().copied()).chain([on]).collect::<Vec<_>>().windows(2).map(|p| (p[0], p[1])).collect();
        if self.manner.whole && keep.values().flatten().any(|&x| self.against(&now, x, &mine)) {
            keep.values_mut().for_each(|l| l.retain(|&x| is_content(w, x) || !takes(w, x)));
            keep.retain(|_, l| !l.is_empty());
        }
        while !keep.is_empty() {
            let (mut g, mut held) = (self.f.clone(), me.held.clone());
            let vs: Vec<(Id, Id)> = keep.iter().map(|(&r, l)| (r, g.vouch(n as Thing, self.now, &path, on, r, l))).collect();
            held.extend(vs.iter().map(|x| x.1));
            let then = read(&g, self.how, &held, &me.trust);
            let voice = vs.iter().any(|&(_, v)| then.words.iter().any(|x| x.0 == v));
            let taking = keep.values().flatten().any(|&x| !is_content(w, x) && takes(w, x));
            if !voice || (self.manner == MANNER && taking && keep.keys().any(|&r| !then.takes(r))) {
                // what takes is left out: all of it, or its own role would hang on which (the control: what takes its own role)
                let hops = g.w.rests(vs[0].1).to_vec();
                let was: usize = keep.values().map(Vec::len).sum();
                keep.values_mut().for_each(|l| l.retain(|&x| if self.manner.whole { is_content(w, x) || !takes(w, x) } else { !self.against(&now, x, &hops) }));
                keep.retain(|_, l| !l.is_empty());
                if was == keep.values().map(Vec::len).sum::<usize>() {
                    return None;
                }
                continue;
            }
            let was = keep.clone();
            for (&r, l) in keep.iter_mut() {
                // (a word that names a removal names what that one keeps, or takes it away)
                l.retain(|&x| self.stands(&then, x) && (!self.manner.beside || then.takes(r)));
            }
            keep.retain(|_, l| !l.is_empty());
            if keep == was {
                let gains = (0..w.commits.len()).any(|y| self.stands(&then, y) && !self.stands(&now, y));
                return gains.then_some((path, keep));
            }
        }
        None
    }
    fn vouch(&mut self, n: usize) {
        for on in [A, D] {
            if !self.manner.vouches || (on == D && !self.nodes[n].syncs_d) {
                continue;
            }
            if let Some((path, keep)) = self.owed(n, on) {
                self.now += 1;
                self.commits += 1;
                for (r, l) in keep {
                    let v = self.f.vouch(n as Thing, self.now, &path, on, r, &l);
                    *self.wrote.entry((r, n as Thing, on)).or_default() += 1;
                    self.named += l.len() as u64;
                    self.nodes[n].held.insert(v);
                    self.nodes[n].got.insert(v, self.now);
                }
                let r = self.read(n);
                self.nodes[n].trust = r.trust(&self.f);
            }
        }
    }
    fn step(&mut self, rng: &mut Rng) {
        self.now += 1;
        let n = 1 + rng.below(PEOPLE - 1);
        let on = if self.nodes[n].syncs_d && rng.below(2) == 0 { D } else { A };
        let who = 1 + rng.below(PEOPLE + 1) as Thing;
        match rng.below(20) {
            0..=4 => {
                let role = [Admin, Admin, Write, Read][rng.below(4)];
                let mut k = Kind::set(who, role);
                if rng.below(6) == 0 { k = k.may_grant(); }
                let below = role < Admin;
                let had = self.read(n).role(&self.f, (who, on), LATE);
                // (a raise alone: a write that is to take anything carries a list)
                if had == Role::None && who != n as Thing && self.grant(n, on, k, if below { role } else { Admin }) {
                    let i = self.f.w.commits.len() - 1;
                    self.f.w.unlisted.insert(i);
                    let r = self.read(n);
                    self.nodes[n].trust = r.trust(&self.f);
                }
            }
            5..=7 => { self.grant(n, on, Kind::Content, Write); }
            8..=11 if who != n as Thing => {
                if self.read(n).role(&self.f, (who, on), LATE) > Role::None {
                    let k = Kind::set(who, if rng.below(4) == 0 { Write } else { Out });
                    self.lower(n, who, on, k);
                }
            }
            12 => {
                if self.read(n).role(&self.f, (n as Thing, on), LATE) > Role::None && rng.below(2) == 0 {
                    let i = self.f.w.push(n as Thing, self.now, &[], on, Kind::set(n as Thing, Out));
                    self.made(n, i);
                }
            }
            13 => {
                // takes back a removal of its own, in good standing or in a fork
                let now = self.read(n);
                let mine: Vec<Id> = self.nodes[n].held.iter().copied().filter(|&r| removal(&self.f.w, r) && self.f.w.commits[r].author == n as Thing && now.on.get(&r).is_some_and(|x| x[1].0 || x[1].1)).collect();
                if !mine.is_empty() {
                    let r = mine[rng.below(mine.len())];
                    let (path, on) = (self.f.w.commits[r].path.clone(), self.f.w.commits[r].on);
                    let x = self.f.withdraw(n as Thing, self.now, &path, on, r);
                    self.made(n, x);
                }
            }
            _ => {
                let m = 1 + rng.below(PEOPLE - 1);
                let from = self.nodes[m].held.clone();
                self.take(n, &from);
            }
        }
        // one with an open fork is asked
        for _ in 0..4 {
            let Some(l) = self.read(n).forks.into_iter().find(|l| !l.is_empty()) else { break };
            self.nodes[n].trust = choose(&self.f, self.how, &self.nodes[n].held, &self.nodes[n].trust, l[rng.below(l.len())]);
        }
    }
    /// Everyone hears all, and vouches until none owes more. Whether that came to an end.
    fn hear(&mut self) -> bool {
        for _ in 0..12 {
            let was = self.f.w.commits.len();
            self.now += 1;
            for n in 1..PEOPLE {
                let all = self.f.all();
                self.take(n, &all);
            }
            if was == self.f.w.commits.len() {
                return true;
            }
        }
        false
    }
}

/// How many of `made` each world has, and what it checks.
pub fn play(from: u64, n: u64, how: How, manner: Manner) -> Findings<String> {
    crate::family_on_every_core(n as usize, 1, |i, t: &mut Findings<String>| {
        let seed = from + i as u64;
        let mut rng = Rng::thread(0x91a7, seed as usize);
        let mut w = World::new(&[(1, A), (A, D)]);
        for p in 2..=4 {
            w.grant(1, 1, &[], A, p, Admin, &[]);
        }
        w.grant(1, 1, &[A], D, 5, Admin, &[]);
        let start: Set = (0..w.commits.len()).collect();
        let nodes = (0..PEOPLE).map(|p| Node { held: start.clone(), trust: Set::new(), got: start.iter().map(|&i| (i, 1)).collect(), syncs_d: p != 1 && p != 2 }).collect();
        let mut p = Play { f: Facts { w, backs: Set::new() }, nodes, now: 1, how, manner, wrote: BTreeMap::new(), named: 0, commits: 0 };
        t.worlds += 1;
        let mut made = Set::new();
        let none = Set::new();
        for round in 0..3 {
            for _ in 0..12 + rng.below(16) {
                p.step(&mut rng);
            }
            if !p.hear() {
                t.failed(vec!["vouching without end: ".into()], &format!("seed {seed}\n{}", show(&p.f)));
                return;
            }
            t.count("rounds", 1);
            let all = p.f.all();
            let end = read(&p.f, how, &all, &none);
            // the same asked without the writers' rule: an act that one who is an admin yet had, before each removal it falls
            // to was made and heard of
            if end.forks.is_empty() {
                for x in (start.len()..p.f.w.commits.len()).filter(|&x| !made.contains(&x) && p.f.w.well(x) && (p.f.w.grant_class(x) || is_content(&p.f.w, x)) && !p.f.w.leave(x) && !end.any(x)) {
                    let Some(rs) = p.felled(&end, x) else { continue };
                    let on = p.f.w.commits[x].on;
                    let had = |m: usize, r: Id| { let g = &p.nodes[m].got; g.get(&x).is_some_and(|&a| a <= p.f.w.commits[r].ts && g.get(&r).is_some_and(|&b| a < b)) };
                    for m in (1..PEOPLE).filter(|&m| (on == A || p.nodes[m].syncs_d) && p.role(&end, m, on).0 == Role::Admin && rs.iter().all(|&r| had(m, r))) {
                        if !p.nodes[m].syncs_d || !differ(&end, &p.read(m), &Set::new(), false).is_empty() {
                            t.count("lost, had by one who reads otherwise", 1);
                        } else if !p.saves(m, &rs, x) {
                            t.count("lost, taking the ground of a removal or a voucher", 1);
                        } else if takes(&p.f.w, x) && rs.iter().any(|&r| p.asked(p.f.w.sets(r).unwrap(), &|y| y != x && had(m, r)).iter().any(|&y| takes(&p.f.w, y))) {
                            // (what takes is vouched for all at once, or not at all)
                            t.count("lost, a taking had with others that take", 1);
                        } else if p.f.w.commits[x].author == m as Thing {
                            // (one let in again, whose word for its own acts holds a removal that takes what let it in)
                            t.count("lost, its writer's own, let in again", 1);
                        } else {
                            t.failed(vec!["lost: ".into()], &format!("seed {seed} {x} had by {m}, falls to {rs:?}\n{}", show(&p.f)));
                        }
                    }
                    t.count("acts nobody left in had", !(1..PEOPLE).any(|m| p.role(&end, m, on).0 == Role::Admin && rs.iter().all(|&r| had(m, r))) as u64);
                }
            }
            // forks between honest ones: some two in it had removed each other, along a ring
            if round == 0 {
                t.count("removals", (0..p.f.w.commits.len()).filter(|&r| removal(&p.f.w, r)).count() as u64);
                t.count("removals answered", p.wrote.values().map(|&x| x as u64).sum());
                t.count("vouching commits", p.commits);
                t.count("commits named by vouches", p.named);
                t.count("withdrawals", p.f.backs.len() as u64);
                let most = p.wrote.values().copied().max().unwrap_or(0);
                t.count("most of one admin on one removal and thing: over 1", (most > 1) as u64);
                t.count("most of one admin on one removal and thing: over 2", (most > 2) as u64);
                t.count("open forks after round 1", end.forks.len() as u64);
                for l in &end.forks {
                    let cuts = |a: Id, b: Id| p.f.w.sets(a).is_some_and(|e| e.0 == p.f.w.commits[b].author && p.f.w.commits[a].author != p.f.w.commits[b].author);
                    let (mut seen, mut todo, first) = (Set::new(), vec![], l.clone());
                    let ring = first.iter().any(|&a| {
                        seen.clear();
                        todo.push(a);
                        while let Some(x) = todo.pop() {
                            for &y in l.iter().filter(|&&y| cuts(x, y)) {
                                if y == a {
                                    todo.clear();
                                    return true;
                                }
                                if seen.insert(y) {
                                    todo.push(y);
                                }
                            }
                        }
                        false
                    });
                    if !ring {
                        t.count("open forks where no removals of a ring are", 1);
                        if manner != MANNER || t.get("shown one") == 0 {
                            t.count("shown one", 1);
                            if std::env::var("SHOW").is_ok() {
                                println!("fork without a ring: seed {seed} {l:?}\n{}", show(&p.f));
                            }
                        }
                    }
                }
            }
            // now removed ones make things up
            let holder = (1..PEOPLE).filter(|&m| p.nodes[m].syncs_d && p.read(m).forks.is_empty()).find(|&m| {
                let r = p.read(m);
                p.role(&r, m, D).0 == Admin
            });
            let Some(m) = holder else { return };
            for _ in 0..1 + rng.below(6) {
                let (mut g, old) = (p.f.clone(), p.f.w.commits.len());
                let (who, ts) = (1 + rng.below(PEOPLE) as Thing, 2 + rng.below(p.now as usize) as u32);
                let to = 1 + rng.below(PEOPLE) as Thing;
                let (on, path): (Thing, &[Thing]) = [(A, &[][..]), (D, &[A][..]), (D, &[][..])][rng.below(3)];
                let some = rng.below(3);
                let l: Vec<Id> = p.asked((to, on), &|_| true).into_iter().filter(|_| rng.below(3) < some).collect();
                match rng.below(6) {
                    0 | 1 => { g.w.grant(who, ts, path, on, to, Out, &l); }
                    2 => { g.w.grant(who, ts, path, on, to, Admin, &[]); }
                    3 => { g.w.grant(who, ts, &[], on, who, Out, &[]); }
                    k => {
                        let rs: Vec<Id> = (0..old).filter(|&r| removal(&p.f.w, r)).collect();
                        if rs.is_empty() { continue }
                        let r = rs[rng.below(rs.len())];
                        let c = p.f.w.commits[r].clone();
                        let ts = c.ts + 1 + rng.below(6) as u32;
                        if k == 4 {
                            g.withdraw(c.author, ts, &c.path, c.on, r);
                        } else {
                            let l: Vec<Id> = p.asked(p.f.w.sets(r).unwrap(), &|_| true);
                            g.vouch(who, ts, path, on, r, &l);
                        }
                    }
                }
                let new: Set = (old..g.w.commits.len()).collect();
                let held: Set = p.nodes[m].held.union(&new).copied().collect();
                let on = p.read(m);
                if !falls_by(&g, how, &held, &on, &new) || !taken_by(&g, how, &held, &p.nodes[m].trust, &new) {
                    continue;
                }
                p.f = g;
                made.extend(new.iter().copied());
                t.count("made up", 1);
                let now = read(&p.f, how, &held, &p.nodes[m].trust);
                if !now.forks.is_empty() || !differ(&on, &now, &made, false).is_empty() {
                    t.failed(vec!["made up: ".into()], &format!("seed {seed} new {new:?} trust {:?}\n{}", p.nodes[m].trust, show(&p.f)));
                    return;
                }
                let now_all = p.now + 1;
                p.now = now_all;
                // some hear it at once, others with the rest
                p.nodes[m].held = held;
                new.iter().for_each(|&i| { p.nodes[m].got.insert(i, now_all); });
            }
            // the same without them
            if p.nodes[m].held.iter().any(|i| made.contains(i)) {
                let (held, trust) = (p.nodes[m].held.clone(), p.nodes[m].trust.clone());
                let rest: Set = held.iter().copied().filter(|i| !made.contains(i)).collect();
                let without = read(&p.f, how, &rest, &trust);
                if falls_by(&p.f, how, &held, &without, &made) && taken_by(&p.f, how, &held, &trust, &made) {
                    let with = read(&p.f, how, &held, &trust);
                    t.count("compared", 1);
                    if with.forks.is_empty() && !differ(&without, &with, &made, false).is_empty() {
                        t.failed(vec!["moved: ".into()], &format!("seed {seed} made up {made:?} moved {:?} trust {trust:?}\n{}", differ(&without, &with, &made, false), show(&p.f)));
                    }
                }
            }
        }
    })
}

#[test]
#[ignore = "property"]
fn honest_admins_keep_what_they_had_plain() {
    let t = play(0, 1_500, RULE, MANNER);
    t.print("play");
    assert!(t.failures == 0 && t.get("vouching commits") > 40 && t.get("made up") > 500, "{t:#?}");
}

/// By hand: `FROM WORLDS HOW MANNER`.
#[test]
#[ignore = "by hand"]
fn honest_admins_keep_what_they_had() {
    let e = |k: &str, d: u64| crate::env_u64(k).unwrap_or(d);
    let how = control(&std::env::var("HOW").unwrap_or_default());
    let manner = match std::env::var("MANNER").unwrap_or_default().as_str() {
        "none" => Manner { vouches: false, ..MANNER },
        "part" => Manner { whole: false, ..MANNER },
        "ground" => Manner { beside: false, ..MANNER },
        _ => MANNER,
    };
    let t = play(e("FROM", 0), e("WORLDS", 20_000), how, manner);
    t.print(&format!("{how:?} {manner:?}"));
    for (what, w) in &t.fail {
        println!("{what}\n{w}");
    }
}

/// The nodes of `f`'s people, who hold what `start` holds; each then hears the rest one by one as a test says.
fn hands(f: Facts, start: usize) -> Play {
    let all: Set = (0..start).collect();
    let nodes = (0..PEOPLE + 1).map(|_| Node { held: all.clone(), trust: Set::new(), got: all.iter().map(|&i| (i, 1)).collect(), syncs_d: true }).collect();
    Play { f, nodes, now: 1, how: RULE, manner: MANNER, wrote: BTreeMap::new(), named: 0, commits: 0 }
}

/// What the node of `who` writes unasked as it hears `heard`, each at its date, by the writers' rule.
pub fn unasked(f: Facts, start: usize, who: Thing, heard: &[(u32, Id)]) -> (Facts, usize) {
    let mut p = hands(f, start);
    for &(at, i) in heard {
        p.now = at;
        p.take(who as usize, &Set::from([i]));
    }
    (p.f, p.commits as usize)
}
