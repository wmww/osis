//! Random plays: honest people and Mallory while she is in; she is put out; then she makes things up and picks who hears what when.
use std::collections::BTreeMap;
use whose_model::play::*;
use whose_model::{Role::*, *};
const F: Actor = 1;
const O: Actor = 2;
const R: Actor = 3;
const M: Actor = 4;
const D: Actor = 5;
/// Ann and Ben behind F, Olga and Rita by themselves, Mallory behind F (as person 4) and by herself (5), somebody new (6).
const HONEST: [usize; 4] = [0, 1, 2, 3];
const ON: Off = Off { falls: false, counts: false, local: false, takings: false, answers: false, ahead: false, heard: false, level: false, own: false, guest: false, trust: false, first: false, each: false, late: false, dates: false, relay: false, due: false };

struct Game { p: Play, r: Rng, hidden: Vec<Id> }
impl Game {
    fn new(seed: u64, off: Off) -> Game {
        let mut r = Rng::thread(seed, 3);
        let mint = [F, O, M][r.below(3)];
        let people = [F, F, O, R, F, M, D].into_iter().map(|actor| Person { actor, v: View { me: Some(actor), ..View::default() }, secrets: [FIRST].into(), out: Default::default() }).collect();
        let p = Play { w: World { mint, off, ..World::default() }, at: 10, people, by: vec![], to: BTreeMap::new(), gone: Default::default() };
        Game { p, r, hidden: vec![] }
    }
    fn one<T: Copy>(&mut self, l: &[T]) -> T { l[self.r.below(l.len())] }
    fn some(&mut self, l: &[Id], n: usize) -> Set { (0..self.r.below(n + 1)).filter_map(|_| (!l.is_empty()).then(|| l[self.r.below(l.len())])).collect() }
    /// One act that person `i` may do by its own reading; Mallory (4, 5) may keep it to herself and names what she kept.
    fn act(&mut self, i: usize) {
        self.p.at += 1;
        let bad = i == 4 || i == 5;
        let (role, Some(set)) = (self.p.my_role(i), self.p.set(i)) else { return };
        if role < Write { return; }
        let who = self.one(&[F, O, R, M, D]);
        let me = self.p.people[i].actor;
        let mut kind = match self.r.below(8) {
            0..=2 if role == Admin && who != me && who != D => Kind::Give(who, self.r_role()),
            3 if role == Admin && who != me => {
                let l = self.p.keeps(i, who, &|_| true);
                Kind::Lower(who, Role::None, l)
            }
            4 if bad && role == Admin => Kind::Give(D, Admin),
            5 if !bad && me != R => return self.renew(i, set),
            6 => Kind::Purge,
            _ => Kind::Text,
        };
        if bad && self.r.below(2) == 0 {
            let l: Set = self.hidden.iter().copied().collect();
            kind = match kind { Kind::Lower(a, b, mut n) => { n.extend(&l); Kind::Lower(a, b, n) } Kind::Text if !l.is_empty() => Kind::Vouch(l, Option::None), k => k };
        }
        let c = self.p.add(i, set, self.p.at, kind);
        if bad && self.r.below(3) == 0 { self.hidden.push(c); return; }
        self.p.hear(i, &[c]);
        if bad { self.tell(i); }
    }
    fn r_role(&mut self) -> Role { self.one(&[Write, Admin, Admin]) }
    /// Person `i` replaces its actor's keys, for who is behind it and in, and answers at once.
    fn renew(&mut self, i: usize, set: Id) {
        let me = self.p.people[i].actor;
        let ends: Set = self.p.w.ends(me, &self.p.people[i].v).0.into_iter().filter(|s| self.p.people[i].secrets.contains(s)).chain([set]).collect();
        let n = self.p.renew(i, set, ends);
        self.p.hear(i, &[n]);
        self.p.says(i);
    }
    /// Somebody hears some or all of what `i` has.
    fn tell(&mut self, i: usize) {
        self.p.at += 1;
        let j = self.r.below(6);
        let all: Vec<Id> = self.p.people[i].v.held.keys().copied().collect();
        self.p.hear(j, &all);
        if j < 4 { self.p.says(j); }
    }
    /// Honest people and Mallory; then she is put out of both, and all in hear all.
    fn first_of(&mut self, steps: usize) -> bool {
        for i in 0..6 { self.p.hear(i, &[]); }
        // the founder lets the others in
        let i = match self.p.w.mint { F => 0, O => 2, _ => 5 };
        for who in [F, O, M, R] {
            if who != self.p.w.mint && self.r.below(4) > 0 {
                let role = self.r_role();
                self.p.at += 1;
                let c = self.p.add(i, FIRST, self.p.at, Kind::Give(who, role));
                for j in 0..6 { self.p.hear(j, &[c]); }
            }
        }
        for _ in 0..steps {
            let i = self.r.below(6);
            self.act(i);
            if self.r.below(2) == 0 { self.tell(i); }
        }
        if !self.p.settle(&HONEST) { return false; }
        true
    }
    fn first(&mut self, steps: usize) -> bool {
        if !self.first_of(steps) { return false; }
        // whoever is an admin revokes Mallory, and D where it is in; Ann replaces F's keys
        for x in &mut self.p.people { x.out.extend([4, 5]); }
        self.p.at += 1;
        if let Some(s) = self.p.set(0) { self.renew(0, s); }
        if !self.p.settle(&HONEST) { return false; }
        for who in [M, D] {
            let v = self.p.people[0].v.clone();
            if self.p.w.role(&v, &self.p.w.read(&v), who) == None { continue; }
            let Some(i) = HONEST.into_iter().find(|&i| self.p.my_role(i) == Admin) else { return true };
            self.p.at += 1;
            let l = self.p.keeps(i, who, &|_| true);
            let s = self.p.set(i).unwrap();
            let c = self.p.add(i, s, self.p.at, Kind::Lower(who, None, l));
            self.p.hear(i, &[c]);
            if !self.p.settle(&HONEST) { return false; }
        }
        true
    }
    fn dump(&self) {
        println!("== mint {}, hers held by 0: {:?}", self.p.w.mint, self.p.people[0].v.held);
        for (i, c) in self.p.w.commits.iter().enumerate() { println!("{i} by {} {c:?}", self.p.by[i]); }
    }
    fn clean(&self) -> bool {
        HONEST.into_iter().all(|i| { let v = &self.p.people[i].v; let r = self.p.w.read(v); r.open().is_empty() && self.p.w.role(v, &r, M) == None && self.p.w.role(v, &r, D) == None })
    }
    /// What she makes up: as F by the keys she had, as herself, as D; of any date; a few.
    fn junk(&mut self) -> Vec<Id> {
        let mut out = std::mem::take(&mut self.hidden);
        let mut sets: Vec<(Actor, Id)> = vec![(F, FIRST), (M, FIRST), (D, FIRST)];
        for _ in 0..1 + self.r.below(5) {
            let (a, set) = self.one(&sets);
            let ts = 1 + self.r.below(self.p.at as usize + 3) as u64;
            let all: Vec<Id> = (0..self.p.w.commits.len()).collect();
            let who = self.one(&[F, O, M, M, D]);
            let mine: Vec<Id> = out.clone();
            let mut l = self.some(&all, 3);
            l.extend(self.some(&mine, 3));
            let next: Vec<Id> = all.iter().copied().filter(|&c| matches!(self.p.w.commits[c].kind, Kind::Next(_))).collect();
            let kind = match self.r.below(7) {
                0 | 1 => Kind::Give(who, Admin),
                2 => Kind::Lower(who, None, l),
                3 | 4 => Kind::Vouch(l, if next.is_empty() || self.r.below(3) == 0 { Option::None } else { Some(self.one(&next)) }),
                5 => Kind::Next([set].into()),
                _ => Kind::Text,
            };
            let is = matches!(kind, Kind::Next(_));
            let c = self.p.sign(5, a, set, ts, kind);
            self.p.w.commits[c].knows = (0..c).filter(|&x| self.p.w.is_next(x) || matches!(self.p.w.commits[x].kind, Kind::Lower(..))).collect();
            if matches!(self.p.w.commits[c].kind, Kind::Give(..)) { let b = self.some(&all, 6).into_iter().chain(out.iter().copied()).filter(|&x| self.p.w.is_act(x)).collect(); self.p.w.basis.insert(c, b); }
            if is { sets.push((a, c)); }
            out.push(c);
        }
        out
    }
}
type Seen = (BTreeMap<Actor, Role>, Set);
fn seen(g: &Game, v: &View, of: usize, late: &Set) -> Seen {
    let r = g.p.w.read(v);
    ([F, O, R, M, D].map(|a| (a, g.p.w.role(v, &r, a))).into(), (0..of).filter(|&c| !late.contains(&c) && !matches!(g.p.w.commits[c].kind, Kind::Next(_) | Kind::Vouch(..)) && r.up(Node::Counts(c))).collect())
}
/// What came of some plays. Faults: a stray (two nodes that hold the same read otherwise, and nothing shows it), one that never rests, one where
/// honest people who heard all read otherwise, or something of hers counts, or takes anything, and nothing shows it.
#[derive(Debug, Default, PartialEq, Clone)]
struct Tally {
    runs: usize, strays: usize, restless: usize, apart: usize, hers: usize, moved: usize, guest: usize,
    /// Plays in which somebody is asked (a fork open there), and a side shown: of honest people alone, and with what she made up; and who comes new.
    asked: [usize; 2], sided: [usize; 2], new: [usize; 2],
    still: usize, seeds: Vec<(char, u64)>,
}
impl Tally {
    fn faults(&self) -> usize { self.strays + self.restless + self.apart + self.hers + self.moved + self.guest }
    fn add(mut self, b: Tally) -> Tally {
        for (a, b) in [(&mut self.runs, b.runs), (&mut self.strays, b.strays), (&mut self.restless, b.restless), (&mut self.apart, b.apart), (&mut self.hers, b.hers), (&mut self.moved, b.moved), (&mut self.guest, b.guest), (&mut self.still, b.still)] { *a += b; }
        for i in 0..2 { self.asked[i] += b.asked[i]; self.sided[i] += b.sided[i]; self.new[i] += b.new[i]; }
        self.seeds.extend(b.seeds);
        self
    }
}
fn trace() -> bool { std::env::var_os("TRACE").is_some() }
/// `amid`: what she makes up comes amid the news that she is out, in an order of hers; else after all in have settled that.
fn run(seed: u64, off: Off, amid: bool, t: &mut Tally) {
    let mut g = Game::new(seed, off);
    let steps = 4 + g.r.below(10);
    t.runs += 1;
    let fault = |g: &Game, t: &mut Tally, k: char| { t.seeds.push((k, seed)); if trace() { println!("fault {k}"); g.dump(); for i in HONEST { let v = &g.p.people[i].v; println!("{i} {:?} held {:?} keys {:?} trust {:?} shown {}", seen(g, v, g.p.w.commits.len(), &Set::new()), v.held, v.keys, v.trust, g.p.w.shown(v)); } } };
    let strays = |g: &Game| g.p.people.iter().map(|x| x.v.strays).sum::<usize>();
    let ok = if amid { g.first_of(steps) } else { g.first(steps) };
    if !ok { t.restless += 1; fault(&g, t, 'r'); return; }
    let mut honest: Vec<Id> = vec![];
    if amid {
        for x in &mut g.p.people { x.out.extend([4, 5]); }
        g.p.at += 1;
        let made = g.p.w.commits.len();
        let Some(s) = g.p.set(0) else { return };
        g.renew(0, s);
        for who in [M, D] {
            let v = g.p.people[0].v.clone();
            if g.p.w.role(&v, &g.p.w.read(&v), who) == None { continue; }
            if g.p.my_role(0) != Admin { t.still += 1; return; }
            g.p.at += 1;
            let (l, s) = (g.p.keeps(0, who, &|_| true), g.p.set(0).unwrap());
            let c = g.p.add(0, s, g.p.at, Kind::Lower(who, None, l));
            g.p.hear(0, &[c]);
        }
        honest = (made..g.p.w.commits.len()).collect();
    } else if !g.clean() { t.still += 1; return; }
    let n = g.p.w.commits.len();
    // (a text named while she was in may come out: notes/studies/whose-commit.md, Named ahead)
    let late: Set = g.hidden.iter().copied().filter(|&c| g.p.w.commits[c].kind == Kind::Text).collect();
    let base = HONEST.map(|i| seen(&g, &g.p.people[i].v, n, &late));
    let open = |g: &Game, v: &View| !g.p.w.read(v).open().is_empty();
    let all: Vec<Id> = g.p.people[0].v.held.keys().copied().collect();
    let guest = [R, O].into_iter().find(|a| base[0].0[a] != None);
    let fresh = |g: &Game, ids: &[Id]| { let mut v = View { me: guest, ..View::default() }; g.p.w.hear(&mut v, g.p.at, ids); v };
    if !amid {
        let shown = HONEST.map(|i| g.p.w.shown(&g.p.people[i].v));
        t.asked[0] += HONEST.iter().any(|&i| open(&g, &g.p.people[i].v)) as usize;
        t.sided[0] += shown.contains(&true) as usize;
        if !shown.contains(&true) && base.iter().any(|b| *b != base[0]) { t.apart += 1; fault(&g, t, 'a'); return; }
        let new = fresh(&g, &all);
        t.new[0] += open(&g, &new) as usize;
        if !g.p.w.shown(&new) && !shown[0] && seen(&g, &new, n, &late) != base[0] { t.guest += 1; fault(&g, t, 'n'); }
    }
    let junk = g.junk();
    let hers = |g: &Game, v: &View| { let r = g.p.w.read(v); junk.iter().any(|&c| !g.p.w.is_next(c) && !g.p.w.leaves(c) && g.p.w.is_act(c) && r.up(Node::Counts(c))) };
    let both: Vec<Id> = honest.iter().chain(&junk).copied().collect();
    for i in HONEST {
        for k in g.r.perm(both.len()) { g.p.at += 1; g.p.hear(i, &[both[k]]); if amid && g.r.below(4) == 0 { g.p.says(i); } }
        if amid { continue; }
        let v = &g.p.people[i].v;
        if g.p.w.shown(v) { continue; }
        if hers(&g, v) { t.hers += 1; fault(&g, t, 'h'); return; }
        // (texts are out of view until somebody names them)
        let acts = |s: Seen| (s.0, s.1.into_iter().filter(|&c| !matches!(g.p.w.commits[c].kind, Kind::Text | Kind::Purge)).collect::<Set>());
        if acts(seen(&g, v, n, &late)) != acts(base[i].clone()) { t.moved += 1; fault(&g, t, 'm'); return; }
    }
    if !amid { g.p.at += 1; if let Some(s) = g.p.set(0) { g.renew(0, s); } }
    let rest = g.p.settle(&HONEST);
    t.strays += strays(&g);
    if strays(&g) > 0 { fault(&g, t, 's'); }
    if !rest { t.restless += 1; fault(&g, t, 'r'); return; }
    let views = HONEST.map(|i| g.p.people[i].v.clone());
    let shown = views.iter().map(|v| g.p.w.shown(v)).collect::<Vec<_>>();
    t.asked[1] += views.iter().any(|v| open(&g, v)) as usize;
    t.sided[1] += shown.contains(&true) as usize;
    let sees = HONEST.map(|i| seen(&g, &views[i], g.p.w.commits.len(), &late));
    let held: Vec<Id> = views[0].held.keys().copied().chain(junk.iter().copied()).collect();
    let new = fresh(&g, &held);
    t.new[1] += open(&g, &new) as usize;
    // (D may be in by what she gave while she was in and somebody in had: then it may do as it likes)
    if sees.iter().any(|s| s.0[&D] != None) && (0..n).any(|c| !junk.contains(&c) && sees[0].1.contains(&c) && matches!(g.p.w.commits[c].kind, Kind::Give(D, _))) { t.still += 1; return; }
    // (a leave of hers, by a list of her choosing, is as any admin's: notes/studies/what-stands.md)
    if junk.iter().any(|&c| g.p.w.leaves(c) && g.p.w.read(&views[0]).up(Node::Counts(c))) { t.still += 1; return; }
    if (0..4).any(|i| !shown[i] && (hers(&g, &views[i]) || sees[i].0[&M] != None)) { t.hers += 1; fault(&g, t, 'h'); return; }
    if !shown.contains(&true) && sees.iter().any(|s| *s != sees[0]) { t.apart += 1; fault(&g, t, 'a'); return; }
    if !g.p.w.shown(&new) && !shown[0] && seen(&g, &new, g.p.w.commits.len(), &late) != sees[0] { t.guest += 1; fault(&g, t, 'n'); }
}
fn all(off: Off, runs: u64) -> Tally {
    let n = 8;
    let l: Vec<Tally> = std::thread::scope(|x| (0..n).map(|k| x.spawn(move || { let mut t = Tally::default(); for s in (k..runs).step_by(n as usize) { run(s, off, false, &mut t); run(s, off, true, &mut t); } t })).collect::<Vec<_>>().into_iter().map(|h| h.join().unwrap()).collect());
    l.into_iter().fold(Tally::default(), Tally::add)
}
const CONTROLS: [(&str, Off); 15] = [
    ("falls", Off { falls: true, ..ON }), ("counts", Off { counts: true, ..ON }), ("local", Off { local: true, ..ON }), ("takings", Off { takings: true, ..ON }), ("answers", Off { answers: true, ..ON }),
    ("ahead", Off { ahead: true, ..ON }), ("heard", Off { heard: true, ..ON }), ("level", Off { level: true, ..ON }), ("own", Off { own: true, ..ON }), ("guest", Off { guest: true, ..ON }),
    ("trust", Off { trust: true, ..ON }), ("first", Off { first: true, ..ON }), ("each", Off { each: true, ..ON }), ("late", Off { late: true, ..ON }), ("dates", Off { dates: true, ..ON }),
];
/// What is shown or asked is told apart from a fault, so a quiet run says no more than that nothing was unshown.
#[test]
fn nothing_is_read_otherwise_unshown() {
    let t = all(ON, 12);
    assert!(t.faults() == 0 && t.asked[0] + t.new[0] == 0 && t.still < 8, "{t:?}");
    for (off, n) in [(Off { local: true, ..ON }, 2), (Off { heard: true, ..ON }, 32), (Off { dates: true, ..ON }, 8)] {
        let t = all(off, n);
        assert!(t.faults() > 0, "{off:?} {t:?}");
    }
}
#[test]
#[ignore = "a large search, by hand: RUNS plays of each kind; ONLY: with one rule left out"]
fn large() {
    let n = std::env::var("RUNS").ok().and_then(|x| x.parse().ok()).unwrap_or(10_000);
    let only = std::env::var("ONLY").ok();
    for (name, off) in std::iter::once(("the rules", ON)).chain(CONTROLS) {
        if only.as_deref().is_some_and(|x| x != name) { continue; }
        let mut t = all(off, n);
        let faults = t.faults();
        t.seeds.truncate(12);
        println!("{name}: {faults} faults, {t:?}");
    }
}
#[test]
#[ignore = "by hand: SEED, and AMID; TRACE"]
fn one() {
    let mut t = Tally::default();
    run(std::env::var("SEED").unwrap().parse().unwrap(), ON, std::env::var_os("AMID").is_some(), &mut t);
    println!("{t:?}");
}
