//! Random plays: honest people, long apart and some gone for good; and two who lie together, of whom one may still be in. These make things up at any
//! date, keep them back, and pick who hears what, when and in which order. Everything is asked after every step (check.rs).
//! Each play is of a few kinds of act, so that the same ones meet: old keys after a succession, admins who have not heard, answers and lowerings made apart.
use actor_model::{Role::*, *};
use std::collections::{BTreeMap, BTreeSet};

const PEOPLE: usize = 8;
const LIARS: [Person; 2] = [5, 6];
const NEW: Person = 7;

/// A, behind F: minted by 0, for 1, 2 and 5. T: for F, and 3, 4, 5, 6 by themselves. 7 comes new. In some, B behind G: minted by 1, for 2 and 5; then
/// A has G in it, and B F, or only one of these.
struct Play { g: Game, r: Rng, things: Vec<Thing>, owned: Vec<Actor>, hidden: Vec<Id>, gone: Set, away: Set, clocks: bool, often: [Vec<usize>; 2], lies: bool }
impl Play {
    fn new(seed: u64, off: &[Rule], lies: bool, levels: bool, nested: bool) -> Play {
        let mut r = Rng::thread(seed, 1);
        let mut g = Game::new(PEOPLE);
        g.w.off = off.to_vec();
        if lies { g.bad = LIARS.into(); }
        // in half of them clocks differ, and are set anew now and then
        let clocks = r.below(2) == 0;
        if clocks { for p in 0..NEW { g.views[p].clock = [0, 0, -25, 25][r.below(4)]; } }
        let roles: &[Role] = if levels { &[Read, Write, Admin, Admin] } else { &[Admin] };
        let a = g.thing(0);
        let f = g.actor(0, a);
        for p in [1, 2, 5] { if r.below(4) > 0 { let l = roles[r.below(roles.len())]; g.act(0, a, Kind::Give(p, l)); } }
        let (mut things, mut owned) = (vec![a], vec![f]);
        if nested {
            let b = g.thing(1);
            let h = g.actor(1, b);
            for p in [2, 5] { if r.below(4) > 0 { let l = roles[r.below(roles.len())]; g.act(1, b, Kind::Give(p, l)); } }
            let way = r.below(3);
            if way != 1 { let l = roles[r.below(roles.len())]; g.act(0, a, Kind::Give(h, l)); }
            if way != 0 { let l = roles[r.below(roles.len())]; g.act(1, b, Kind::Give(f, l)); }
            things.push(b);
            owned.push(h);
        }
        for _ in 0..2 { for p in 0..3 { g.tell(p, &[0, 1, 2, 5]); } }
        let mint = [f, 3, 5][r.below(3)];
        let t = g.thing(mint);
        things.insert(0, t);
        let by = if mint == f { 0 } else { mint };
        let many = r.below(2) == 0;
        for x in owned.iter().copied().chain([3, 4, 5, 6]) { if x != mint && r.below(4) > 0 { let role = if many { Admin } else { [Read, Write, Admin, Admin][r.below(4)] }; g.act(by, t, Kind::Give(x, role)); } }
        g.tell(by, &[0, 1, 2, 3, 4, 5, 6]);
        let often = [11, 11].map(|n| (0..n).flat_map(|k| vec![k; [0, 0, 1, 6][r.below(4)]]).chain([n - 1]).collect());
        let mut p = Play { g, r, things, owned, hidden: vec![], gone: Set::new(), away: Set::new(), clocks, often, lies };
        // in half of them one who lies is out from behind F from the start, which one other has heard
        if lies && p.r.below(2) == 0 && p.g.act(0, a, Kind::Lower(5, None)).is_some() { let q = p.r.below(5); let l = p.held(0); p.g.hear(q, &l); p.says(q); }
        p
    }
    fn one<T: Copy>(&mut self, l: &[T]) -> T { l[self.r.below(l.len())] }
    fn held(&self, p: Person) -> Vec<Id> { self.g.view(p).held.keys().copied().collect() }
    fn says(&mut self, p: Person) { self.g.says(p); }
    /// Somebody does something that they may.
    fn act(&mut self) {
        let p = self.r.below(NEW);
        if self.gone.contains(&p) { return; }
        let (t, f) = (self.things[0], self.one(&self.owned.clone()));
        let behind = { let i = 1 + self.r.below(self.things.len() - 1); self.things[i] };
        let k = { let l = self.often[0].clone(); self.one(&l) };
        match k {
            0 => { let (x, r) = (self.one(&[f, 3, 4, 5, 6, NEW]), self.one(&[Read, Write, Admin])); self.g.act(p, t, Kind::Give(x, r)); }
            1 => { let r = self.one(&[None, None, Read, Write]); self.g.act(p, t, Kind::Lower(f, r)); }
            2 => { let (x, r) = (self.one(&[3, 4, 5, 6]), self.one(&[None, None, Read, Write])); self.g.act(p, t, Kind::Lower(x, r)); }
            3 => { let (x, r) = (self.one(&[0, 1, 2, 5, 5]), self.one(&[None, None, Read, Write])); self.g.act(p, behind, Kind::Lower(x, r)); }
            4 => { let (x, r) = (self.one(&[0, 1, 2, 6]), self.one(&[Read, Write, Admin])); self.g.act(p, behind, Kind::Give(x, r)); }
            5 => { self.g.act(p, t, Kind::Purge); }
            6 => { let (x, r) = (self.one(&self.owned.clone()), self.one(&[None, Read, Write, Admin])); if Some(behind) != self.g.w.behind[x] { self.g.act(p, behind, if r == None { Kind::Lower(x, r) } else { Kind::Give(x, r) }); } }
            7 => { self.g.act_as(p, t, Kind::Lower(f, None), Some(f)); }
            8 | 9 => self.lets_in(),
            _ => { self.g.act(p, t, Kind::Text); }
        }
    }
    /// An admin lets somebody in who may let others in, or one of these does.
    fn lets_in(&mut self) {
        let (p, t, f) = (self.r.below(NEW), self.things[0], self.one(&self.owned.clone()));
        let (x, r, d) = (self.one(&[f, f, 4, 6, NEW]), self.one(&[Read, Write, Write]), self.one(&[Deputy::None, Deputy::Limited, Deputy::Viral]));
        if !self.gone.contains(&p) { self.g.lets_in(p, t, x, r, d); }
    }
    /// One who lies signs something by keys they have, and tells nobody yet.
    fn lie(&mut self) {
        let p = self.one(&LIARS);
        let w = &self.g.w;
        let ring = w.ring(p, self.g.view(p).held.keys().copied().chain(self.hidden.iter().copied()).collect::<Vec<_>>().into_iter());
        let keys: Vec<(Actor, Role, Id)> = ring.iter().filter(|x| x.1 >= Write).copied().collect();
        let (by, level, set) = self.one(&keys);
        let w = &self.g.w;
        let (t, f, at) = (self.things[0], self.owned[0], self.g.at);
        let ts = if self.r.below(2) == 0 { at } else { 1 + self.r.below(at as usize) as u64 };
        let all: Vec<Id> = (0..w.commits.len()).filter(|&c| !w.is_next(c) && w.commits[c].on == t).collect();
        let next: Vec<Id> = (0..w.commits.len()).filter(|&c| w.is_next(c)).collect();
        let mut names: Set = (0..self.r.below(4)).filter(|_| !all.is_empty()).map(|_| all[self.r.below(all.len())]).collect();
        names.extend(self.hidden.iter().copied().filter(|&c| !w.is_next(c) && w.commits[c].on == t));
        let who = self.one(&[f, 3, 4, 5, 6]);
        let k = { let l = self.often[1].clone(); self.one(&l) };
        let owned = self.owned.contains(&by);
        let kind = match k {
            0 | 1 => Kind::Give(who, Admin),
            2 => Kind::Lower(who, None),
            3 => Kind::Lower(by, None),
            4 => Kind::Vouch(Option::None),
            5 => Kind::Vouch(next.last().copied()),
            6 | 7 if owned => Kind::Next([set].into(), level),
            8 | 9 => Kind::Give(who, self.one(&[Read, Write])),
            _ => Kind::Text,
        };
        let deputy = self.one(&[Deputy::None, Deputy::Limited, Deputy::Viral]);
        let w = &self.g.w;
        let is = matches!(kind, Kind::Next(..));
        let (content, roles): (Set, Set) = if matches!(kind, Kind::Lower(..) | Kind::Vouch(_)) { names.into_iter().partition(|&c| w.is_content(c)) } else { Default::default() };
        let against: Set = if is { Set::new() } else { next.iter().copied().chain(all.iter().copied().filter(|&c| matches!(w.commits[c].kind, Kind::Lower(..)))).collect() };
        let on = if is { w.behind[by].unwrap() } else { t };
        let n = w.commits.len();
        let seals = if is { vec![Seal { of: by, set: n, role: level, had: level, to: p, ends: [FIRST].into() }] } else { vec![] };
        let c = self.g.push(Commit { on, author: by, keys: [set].into(), level, ts, kind, roles, content, against, path: if owned { vec![(p, [FIRST].into())] } else { vec![] }, seals, deputy, history: true, under: Option::None, tells: vec![], by: p });
        self.hidden.push(c);
    }
    /// One stays away for long, and then hears all at once; or has a clock set.
    fn pass_time(&mut self) {
        if self.r.below(12) == 0 { let x = self.r.below(5); if !self.away.remove(&x) { self.away.insert(x); } }
        if self.clocks && self.r.below(6) == 0 { let (x, c) = (self.r.below(5), self.one(&[0, -25, 25])); self.g.views[x].clock = c; }
    }
    /// Who hears what: all of somebody's, or a part, or the keys first; or what was kept back.
    fn tell(&mut self) {
        let (p, q) = (self.r.below(NEW), self.r.below(NEW));
        self.pass_time();
        if p == q || [p, q].iter().any(|x| self.gone.contains(x) || self.away.contains(x)) { return; }
        let mut l = self.held(p);
        if self.lies && self.r.below(2) == 0 {
            let h: Vec<Id> = self.hidden.iter().copied().filter(|_| self.r.below(2) == 0).filter(|c| !self.g.view(q).held.contains_key(c)).collect();
            if self.r.below(3) > 0 { self.g.hear_made_up(q, &h); self.says(q); return; }
            let n = self.r.below(3);
            l = l.into_iter().filter(|_| self.r.below(n + 1) > 0).chain(h).collect();
        }
        if self.r.below(3) == 0 {
            let (next, rest): (Vec<Id>, Vec<Id>) = l.iter().copied().partition(|&c| self.g.w.is_next(c));
            self.g.hear(q, &next);
            self.says(q);
            l = rest;
        }
        if self.lies && self.r.below(4) == 0 { for i in self.r.perm(l.len()) { self.g.hear(q, &[l[i]]); } } else { self.g.hear(q, &l); }
        self.says(q);
    }
}

// ---- Scenes: what the rules are about, each with other people, in any order ----
impl Play {
    /// Some of those here, each or not.
    fn some(&mut self, l: &[Person]) -> Vec<Person> { l.iter().copied().filter(|p| !self.gone.contains(p) && !self.away.contains(p) && self.r.below(2) == 0).collect() }
    fn give_out(&mut self, l: &[Id], to: &[Person]) { for &q in to { self.g.hear(q, l); self.says(q); } }
    /// A liar signs as F by the first keys, or as themselves; at any date or now.
    fn forged(&mut self, a: Actor, k: Kind, old: bool) -> Id {
        let p = if a == 6 { 6 } else { 5 };
        let (t, f) = (self.things[0], self.owned[0]);
        let ts = if old { 1 + self.r.below(self.g.at as usize) as u64 } else { self.g.at };
        let w = &self.g.w;
        let against = (0..w.commits.len()).filter(|&c| w.is_next(c) || matches!(w.commits[c].kind, Kind::Lower(..))).collect();
        let c = self.g.push(Commit { on: t, author: a, keys: [FIRST].into(), level: Admin, ts, kind: k, roles: Set::new(), content: Set::new(), against, path: if a == f { vec![(p, [FIRST].into())] } else { vec![] }, seals: vec![], deputy: Deputy::None, history: true, under: Option::None, tells: vec![], by: p });
        self.hidden.push(c);
        c
    }
    /// Two things with roles on each other, or one on the other: who is out changes on both, apart, and some hear of some.
    fn scene_behind(&mut self) {
        let on = [1, 2].map(|i| (self.things[i], self.owned[i - 1]));
        let (p, i) = (self.one(&[0, 1, 2]), self.r.below(2));
        if self.gone.contains(&p) { return; }
        let ((x, _), (_, h)) = (on[i], on[1 - i]);
        let was = self.g.w.commits.len();
        match self.r.below(4) {
            0 | 1 => { let q = self.one(&[0, 1, 2, 5]); let r = self.one(&[None, None, Read]); self.g.act(p, x, Kind::Lower(q, r)); }
            2 => { let r = self.one(&[Read, Write, Admin]); self.g.act(p, x, Kind::Give(h, r)); }
            _ => { let q = self.one(&[1, 2, 5]); self.g.act(p, x, Kind::Give(q, Admin)); }
        }
        // (all of it, or the role commit alone, as if its author had been lost before it replaced any keys)
        let to = self.some(&[0, 1, 2, 5]);
        let l = if self.r.below(2) == 0 && was < self.g.w.commits.len() { vec![was] } else { self.held(p) };
        self.give_out(&l, &to);
    }
    /// Who may let others in, and F put out, or gone by itself, and let in anew; and what they make up after.
    fn scene_out(&mut self) {
        let (t, f, all) = (self.things[0], self.owned[0], [0, 1, 2, 3, 4]);
        let who = self.one(&[3, 4]);
        match self.r.below(if self.lies { 5 } else { 3 }) {
            0 => self.lets_in(),
            1 => { let p = self.one(&[0, 1, 2]); if !self.gone.contains(&p) { if let Some(c) = self.g.act_as(p, t, Kind::Lower(f, None), Some(f)) { let to = self.some(&all); self.give_out(&[c], &to); } } }
            2 => if !self.gone.contains(&who) { for k in [Kind::Lower(f, None), Kind::Give(f, Admin)] { self.g.act_as(who, t, k, Some(who)); } let (l, to) = (self.held(who), self.some(&all)); self.give_out(&l, &to); }
            // one who lies leaves, and lets somebody in later
            3 => {
                if !self.gone.contains(&who) && self.g.role(who, t, 6) == None { self.g.lets_in(who, t, 6, Write, Deputy::Viral); let (l, to) = (self.held(who), self.some(&all)); self.give_out(&l, &to); self.g.at += 2; }
                let c = self.forged(6, Kind::Lower(6, None), false); let to = self.some(&all); self.give_out(&[c], &to); self.g.at += 3; let c = self.forged(6, Kind::Give(NEW, Write), false); self.g.w.commits[c].level = Write; self.give_out(&[c], &to); }
            _ => if self.has_first() { let c = self.forged(f, Kind::Lower(f, None), false); let to = self.some(&all); self.give_out(&[c], &to); }
        }
    }
    /// Whether 5 has F's first keys.
    fn has_first(&self) -> bool { let w = &self.g.w; w.opens(&w.ring(5, 0..w.commits.len()), self.owned[0], FIRST, Admin) }
    fn scene(&mut self) {
        self.pass_time();
        if self.r.below(8) == 0 { return self.scene_out(); }
        let (t, a, f) = (self.things[0], self.things[1], self.owned[0]);
        if self.things.len() > 2 && self.r.below(2) == 0 { return self.scene_behind(); }
        let all: [Person; 5] = [0, 1, 2, 3, 4];
        let p = self.one(&[0, 1, 2]);
        let who = self.one(&[3, 4]);
        let here = |s: &Self, p: Person| !s.gone.contains(&p);
        match self.r.below(if self.lies && self.has_first() { 13 } else { 7 }) {
            // somebody behind F puts another out, and some hear
            0 | 1 => if here(self, p) { let x = if self.lies { 5 } else { self.one(&[2, 5]) }; self.g.act(p, a, Kind::Lower(x, None)); let (l, to) = (self.held(p), self.some(&all)); self.give_out(&l, &to); }
            // F lets somebody in, puts out one of them, or writes; and some hear
            2 => if here(self, p) { let k = { let x = self.one(&[3, 4, 6, NEW]); self.one(&[0, 1, 2, 3]).min(3).pipe(|n| match n { 0 => Kind::Give(x, Admin), 1 => Kind::Lower(x, None), _ => Kind::Text }) }; if let Some(c) = self.g.act_as(p, t, k, Some(f)) { let to = self.some(&all); self.give_out(&[c], &to); } }
            // an admin lowers F, or a liar, and some hear
            3 => if here(self, who) { let (x, r) = (self.one(&[f, f, 6]), self.one(&[None, Read, Write])); if let Some(c) = self.g.act_as(who, t, Kind::Lower(x, r), Some(who)) { let to = self.some(&all); self.give_out(&[c], &to); } }
            // somebody compacts
            4 => if here(self, who) { self.g.compact(who, t); }
            // somebody meets all
            5 => if here(self, p) { let l: Vec<Id> = all.iter().filter(|q| here(self, **q)).flat_map(|&q| self.held(q)).collect::<Set>().into_iter().collect(); self.give_out(&l, &[p]); }
            6 => { let x = self.one(&all); if self.r.below(2) == 0 { self.gone.insert(x); } else { let l = self.held(x); let to = self.some(&all); self.give_out(&l, &to); } }
            // by F's old keys: shown to some at once
            7 | 8 => { let k = { let x = self.one(&[3, 6, 6]); match self.r.below(4) { 0 | 1 => Kind::Give(x, Admin), 2 => Kind::Lower(x, None), _ => Kind::Text } }; let old = self.r.below(3) == 0; let c = self.forged(f, k, old); let to = self.some(&all); for &q in &to { self.g.hear_made_up(q, &[c]); self.says(q); } }
            // something of F's is kept back, and one who is in by themselves names it
            9 => { let c = self.forged(f, Kind::Give(6, Admin), false); let w = self.forged(6, Kind::Vouch(Option::None), false); self.g.w.commits[w].roles.insert(c); let l = self.held(0); self.g.hear(6, &l); let to = self.some(&all); for &q in &to { self.g.hear(q, &[w]); self.says(q); } }
            // F's keys are replaced by who was behind it, by a date before all or now
            10 => { let (n, ts) = (self.g.w.commits.len(), if self.r.below(2) == 0 { 1 } else { self.g.at }); let z = self.g.push(Commit { on: a, author: f, keys: [FIRST].into(), level: Admin, ts, kind: Kind::Next([FIRST].into(), Admin), roles: Set::new(), content: Set::new(), against: Set::new(), path: vec![(5, [FIRST].into())], seals: vec![Seal { of: f, set: n, role: Admin, had: Admin, to: 5, ends: [FIRST].into() }], deputy: Deputy::None, history: true, under: Option::None, tells: vec![], by: 5 }); self.hidden.push(z); let to = self.some(&all); for &q in &to { self.g.hear_made_up(q, &[z]); self.says(q); } }
            // what F wrote late comes to one who has not heard, and then the keys, and that one compacts
            11 => if here(self, who) { let c = self.forged(f, Kind::Text, false); self.g.hear(who, &[c]); let l = self.held(p); self.give_out(&l, &[who]); self.g.compact(who, t); }
            // two admins put each other out, neither having heard, and a third who is out revokes one of them
            _ => { let c = self.forged(6, Kind::Lower(4, None), true); let l = [self.g.act_as(3, t, Kind::Lower(4, None), Some(3)), self.g.act_as(4, t, Kind::Lower(3, None), Some(4))]; let l: Vec<Id> = l.into_iter().flatten().chain([c]).collect(); let to = self.some(&all); self.give_out(&l, &to); }
        }
    }
}
trait Pipe: Sized { fn pipe<T>(self, f: impl FnOnce(Self) -> T) -> T { f(self) } }
impl Pipe for i32 {}

/// How a play goes: with liars, with levels of keys, with two things behind each other's actors.
#[derive(Clone, Copy, Debug)]
struct How { lies: bool, levels: bool, nested: bool, scenes: bool }
fn run(seed: u64, off: &[Rule], h: How) -> Play {
    let mut p = Play::new(seed, off, h.lies, h.levels, h.nested);
    let steps = env("STEPS", 6 + seed % 14) as usize;
    p.g.check();
    for _ in 0..steps {
        if !p.g.faults.is_empty() { return p; }
        if h.scenes { p.scene(); } else { match p.r.below(if h.lies { 4 } else { 2 }) { 0 => p.act(), 1 | 2 => p.tell(), _ => p.lie() } }
        if std::env::var_os("WATCH").is_some() { let c = env("WATCH", 0) as usize; for q in 0..7 { if p.g.view(q).held.contains_key(&c) { let r = &p.g.view(q).now().things[p.g.w.commits[c].on]; println!("step at {}: {q} counts {c} {} {:?}", p.g.at, r.counts(c), r.nodes.keys().filter(|n| matches!(n, Node::Keeps(x, _) | Node::Spent(x, _) | Node::Says(_, x) if *x == c)).map(|&n| (n, r.up(n), r.open(n))).collect::<Vec<_>>()); } } }
        if p.r.below(30) == 0 { let x = p.r.below(5); p.gone.insert(x); }
        p.g.check();
    }
    if !p.g.faults.is_empty() { return p; }
    let l: Vec<Person> = p.g.honest().into_iter().filter(|x| !p.gone.contains(x) && *x != NEW).collect();
    if h.lies { for &q in &l { let h = p.hidden.clone(); for i in p.r.perm(h.len()) { if !p.g.view(q).held.contains_key(&h[i]) { p.g.hear_made_up(q, &[h[i]]); } } } }
    p.g.rest(&l);
    if !p.g.faults.is_empty() { return p; }
    if let Some(&q) = l.first() {
        let all = p.held(q);
        p.g.hear(NEW, &all);
        p.g.check();
        // (honest people alone, and nobody put anybody out who did the like: who comes new, with a role, is asked nothing)
        let t = p.things[0];
        let forked = (0..PEOPLE).any(|x| (0..p.g.w.mint.len()).any(|t| !p.g.view(x).held.is_empty() && p.g.w.entries(p.g.view(x), t).iter().any(|e| !matches!(e.fork, Fork::Commits(..)))));
        if !h.lies && !forked && p.g.view(NEW).now().pending.contains(&t) && l.iter().all(|&x| !p.g.view(x).now().pending.contains(&t)) { let side: BTreeSet<Role> = l.iter().map(|&x| p.g.role(x, t, NEW)).collect(); if side.len() == 1 && !side.contains(&None) { p.g.faults.push("asked: who comes new".into()); } }
    }
    p.g.check_live(&l);
    for &q in l.iter().take(1) { let mut h = p.held(q); let o = p.r.perm(h.len()); h = o.into_iter().map(|i| h[i]).collect(); let n = 1 + h.len() / 3; let parts: Vec<Vec<Id>> = h.chunks(n).map(|x| x.to_vec()).collect(); let me = p.one(&[3, 4, NEW]); p.g.check_anew(q, me, &parts); }
    p
}
type Found = BTreeMap<String, Vec<u64>>;
fn many(off: &[Rule], h: How, from: u64, n: u64) -> Found {
    let k = 8;
    let l: Vec<Vec<(String, u64)>> = std::thread::scope(|x| (0..k).map(|i| x.spawn(move || {
        (from + i as u64..from + n).step_by(k).filter_map(|s| {
            let r = std::panic::catch_unwind(|| run(s, off, h).g.faults.first().cloned());
            match r { Ok(f) => f.map(|f| (f.split(':').next().unwrap().to_string(), s)), Err(_) => Some(("panic".into(), s)) }
        }).collect()
    })).collect::<Vec<_>>().into_iter().map(|h| h.join().unwrap()).collect());
    let mut out = Found::new();
    for (k, s) in l.into_iter().flatten() { out.entry(k).or_default().push(s); }
    for l in out.values_mut() { l.sort_by_key(|s| (s % 14, *s)); }
    out
}
fn env(k: &str, or: u64) -> u64 { std::env::var(k).ok().and_then(|x| x.parse().ok()).unwrap_or(or) }
/// The kinds of play, as `KINDS` picks them: a letter each.
fn kinds() -> Vec<(char, How)> {
    let h = |lies, levels, nested| How { lies, levels, nested, scenes: false };
    let s = |lies, nested| How { lies, levels: nested, nested, scenes: true };
    let all = [('h', h(false, false, false)), ('l', h(true, false, false)), ('v', h(false, true, false)), ('w', h(true, true, false)), ('n', h(false, true, true)), ('m', h(true, true, true)), ('r', s(false, false)), ('s', s(true, false)), ('t', s(false, true)), ('u', s(true, true))];
    let only = std::env::var("KINDS").unwrap_or("hlvwnmrstu".into());
    all.into_iter().filter(|x| only.contains(x.0)).collect()
}
fn show(l: Found) -> String { l.into_iter().map(|(k, l)| format!("{k} {} {:?}", l.len(), &l[..l.len().min(4)])).collect::<Vec<_>>().join(", ") }

#[test]
fn nothing_goes_wrong_unshown() {
    let all = kinds();
    let of = |k: char| all.iter().find(|x| x.0 == k).unwrap().1;
    for (k, n) in [('r', 16), ('s', 12), ('w', 16), ('n', 8)] { let t = many(&[], of(k), 0, n); assert!(t.is_empty(), "{k} {t:?}"); }
    // (from where some are found: each play costs)
    for (r, k, fault, from) in [(Rule::Shown, 's', "alike", 0), (Rule::InTime, 's', "out", 16), (Rule::Answer, 'r', "ended", 24), (Rule::Apart, 's', "choice", 8), (Rule::Began, 's', "order", 0)] { let t = many(&[r], of(k), from, 6); assert!(t.contains_key(fault), "{r:?} {t:?}"); }
}
#[test]
#[ignore = "by hand: RUNS plays of each of KINDS"]
fn large() { for (k, h) in kinds() { println!("{k} {h:?}: {}", show(many(&[], h, env("FROM", 0), env("RUNS", 2000)))); } }
#[test]
#[ignore = "by hand: what RUNS plays of each of KINDS find with each rule left out; ONLY: one"]
fn controls() {
    let only = std::env::var("ONLY").ok();
    for r in RULES { if only.as_ref().is_some_and(|x| *x != format!("{r:?}")) { continue; } println!("{r:?}: {}", kinds().into_iter().map(|(k, h)| format!("{k} [{}]", show(many(&[r], h, 0, env("RUNS", 500))))).collect::<Vec<_>>().join(" ")); }
}
#[test]
#[ignore = "by hand: one play, SEED, KINDS, and ONLY: a rule to leave out"]
fn one() { let off: Vec<Rule> = RULES.into_iter().filter(|r| std::env::var("ONLY").is_ok_and(|x| x == format!("{r:?}"))).collect(); let p = run(env("SEED", 0), &off, kinds()[0].1); p.g.dump(); println!("gone {:?} hidden {:?}", p.gone, p.hidden); }
#[test]
#[ignore = "by hand: what node WHO of a play makes of T: SEED, KINDS, ONLY"]
fn nodes() {
    let off: Vec<Rule> = RULES.into_iter().filter(|r| std::env::var("ONLY").is_ok_and(|x| x == format!("{r:?}"))).collect();
    let p = run(env("SEED", 0), &off, kinds()[0].1);
    let (v, t) = (p.g.view(env("WHO", 0) as usize), p.things[0]);
    let (side, free) = (&v.now().sides[t], v.now().free(&p.g.w, v, t));
    println!("keeps {:?}\ntrust {:?}\nends {:?}", side.keeps, side.trust, side.ends);
    for (n, r) in [("with its sides", &v.now().things[t]), ("with none", free)] { println!("{n}: loops {:?} decided {:?}", r.loops(), r.decided()); for k in r.nodes.keys() { println!("   {k:?} {}", if r.up(*k) { "up" } else if r.open(*k) { "open" } else { "-" }); } }
}
/// What somebody new comes to who answers all that they are asked, each question alike, in an order of its own: the roles on T, and what they said.
fn answered(g: &Game, t: Thing, l: &[Id], me: Actor, seed: u64, order: u64) -> (Vec<Role>, Vec<Pick>, bool) {
    let mut v = View { me, ..View::default() };
    let w = &g.w;
    let mut at = g.at + 1;
    w.hear(&mut v, at, l, true);
    let mut said: Vec<Pick> = vec![];
    let mut r = Rng::thread(order, 7);
    // (what one thinks of an act, whatever asks about it; of ends and of takings that put each other out, which one prefers)
    let likes = |x: Id, s: u64| Rng::thread(seed * 1000 + x as u64 % 997, s as usize).below(1000);
    for _ in 0..60 {
        let f = w.forks(&v.now().things[t], &v.now().sides[t]);
        if f.is_empty() { break; }
        let best = |f: &Vec<Pick>| f.iter().max_by_key(|k| match k { Pick::Commits(l, k) => (*k == (likes(*l.first().unwrap(), 1) < 500)) as usize, Pick::End(_, e) => likes(*e, 2), Pick::Taking(Node::Takes(c) | Node::Ends(c, _)) => likes(*c, 3), _ => 0 }).unwrap().clone();
        // (what one has said already is not said again)
        let f: Vec<Pick> = f.iter().map(best).filter(|k| !said.contains(k)).collect();
        if f.is_empty() { break; }
        let k = f[r.below(f.len())].clone();
        at += 1;
        w.choose(&mut v, at, t, &[k.clone()]);
        if w.forks(&v.now().things[t], &v.now().sides[t]).iter().any(|f| f.contains(&k)) { println!("NOTHING as {me} seed {seed} order {order}: {k:?} is asked again, after {said:?}"); }
        said.push(k);
    }
    let n = v.now();
    if env("SHOW", 0) == 1 { println!("order {order}: {said:?}\n  picked {:?}\n  trust {:?}\n  counts {:?}", v.picked, v.trust.get(&t), l.iter().filter(|&&c| w.commits[c].on == t && n.things[t].counts(c)).collect::<Vec<_>>()); }
    ((0..w.behind.len()).map(|a| n.things[t].role(a)).collect(), said, n.pending.contains(&t))
}
/// The same answers in another order, each as it is asked: what comes of them, where all could be given.
fn again(g: &Game, t: Thing, l: &[Id], me: Actor, said: &[Pick], order: u64) -> Option<(Vec<Role>, bool)> {
    let mut v = View { me, ..View::default() };
    let (w, mut at, mut r, mut left) = (&g.w, g.at + 1, Rng::thread(order, 11), said.to_vec());
    w.hear(&mut v, at, l, true);
    while !left.is_empty() {
        let f: Vec<Pick> = w.forks(&v.now().things[t], &v.now().sides[t]).into_iter().flatten().collect();
        let can: Vec<usize> = (0..left.len()).filter(|&i| f.contains(&left[i])).collect();
        if can.is_empty() { return Option::None; }
        let k = left.remove(can[r.below(can.len())]);
        at += 1;
        w.choose(&mut v, at, t, &[k]);
    }
    if env("SHOW", 0) == 1 { println!("again {order}: picked {:?} trust {:?}", v.picked, v.trust.get(&t)); }
    Some(((0..w.behind.len()).map(|a| v.now().things[t].role(a)).collect(), v.now().pending.contains(&t)))
}
/// Two who start from the same and give the same answers read the same, in whatever order they were asked.
#[test]
fn the_order_of_answers_says_nothing() {
    for s in 24..34 {
        let p = run(s, &[], How { lies: true, levels: false, nested: false, scenes: true });
        let (t, l) = (p.things[0], p.held(1));
        for me in [3, NEW] { let (r, said, open) = answered(&p.g, t, &l, me, 2, 0); for o in 0..3 { assert!(again(&p.g, t, &l, me, &said, o).is_none_or(|x| x == (r.clone(), open)), "{s} as {me}: {said:?}"); } }
    }
}
#[test]
#[ignore = "by hand: whether who is new comes to the same whatever the order of their answers: RUNS, FROM, KINDS"]
fn orders() {
    for (k, h) in kinds() { for s in env("FROM", 0)..env("FROM", 0) + env("RUNS", 50) {
        let p = run(s, &[], h);
        let t = p.things[0];
        let Some(&q) = p.g.honest().iter().find(|x| !p.gone.contains(x) && **x != NEW) else { continue };
        let l = p.held(q);
        for me in [3, 4, NEW] { for seed in env("LIKE", 0)..env("LIKE", 0) + env("LIKES", 4) {
            let one = answered(&p.g, t, &l, me, seed, 0);
            for o in 0..env("ORDERS", 5) { if let Some(x) = again(&p.g, t, &l, me, &one.1, o) { if (&x.0, x.1) != (&one.0, one.2) { println!("SAME {k} {s} as {me} likes {seed}: order {o} gives {:?} {}, and 0 {:?} {}: {:?}", x.0, x.1, one.0, one.2, one.1); break; } } }
            if env("SAME", 0) == 1 { continue; }
            let all: Vec<_> = (0..env("ORDERS", 5)).map(|o| answered(&p.g, t, &l, me, seed, o)).collect();
            for (o, x) in all.iter().enumerate() { if x.0 != all[0].0 || x.2 != all[0].2 {
                let same = |a: &[Pick], b: &[Pick]| a.iter().all(|x| b.contains(x)) && b.iter().all(|x| a.contains(x));
                println!("{k} {s} as {me} likes {seed}: order {o} gives {:?} {}, and 0 {:?} {}; same answers: {}", x.0, x.2, all[0].0, all[0].2, same(&x.1, &all[0].1)); break;
            } }
        } }
    } }
}
