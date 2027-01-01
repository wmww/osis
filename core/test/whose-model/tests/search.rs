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
const ON: Off = Off { had: false, stood: false, answers: false, late: false, ahead: false, anyone: false, trust: false, idle: false, dates: false, first: false, due: false };
/// As `ON`, but Ben does not replace F's keys by himself once he hears that Mallory is out.
const ONE: Off = Off { due: true, ..ON };

struct Game { p: Play, r: Rng, hidden: Vec<Id> }
impl Game {
    fn new(seed: u64, off: Off, mend: Mend) -> Game {
        let mut r = Rng::thread(seed, 3);
        let mint = [F, O, M][r.below(3)];
        let people = [F, F, O, R, F, M, D].into_iter().map(|actor| Person { actor, v: View::default(), secrets: [FIRST].into(), out: Default::default() }).collect();
        let p = Play { w: World { mint, off, mend, ..World::default() }, at: 10, people, by: vec![], to: BTreeMap::new(), gone: Default::default() };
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
                let l = self.p.keeps(i, who, false, &|_| true);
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
            let l = self.p.keeps(i, who, false, &|_| true);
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
            if is { sets.push((a, c)); }
            out.push(c);
        }
        out
    }
}
/// By hand, MEND: the letters of those that are on (h, s, c, m, e, u).
fn mend() -> Mend {
    let Ok(l) = std::env::var("MEND") else { return Mend::default() };
    let on = |c: char| l.contains(c);
    Mend { heard: on('h'), soon: on('s'), close: on('c'), same: on('m'), each: on('e'), sure: on('u') }
}
type Seen = (BTreeMap<Actor, Role>, Set);
fn seen(g: &Game, v: &View, of: usize, late: &Set) -> Seen {
    let r = g.p.w.read(v);
    ([F, O, R, M, D].map(|a| (a, g.p.w.role(v, &r, a))).into(), (0..of).filter(|&c| !late.contains(&c) && !matches!(g.p.w.commits[c].kind, Kind::Next(_) | Kind::Vouch(..)) && r.up(Node::Counts(c))).collect())
}
#[derive(Debug, Default, PartialEq)]
struct Tally { runs: usize, restless: usize, unclean: usize, apart: usize, newcomer: usize, newfork: usize, moved: usize, forks: usize, later: usize, hers: usize, newjunk: usize, healed: usize, window: [usize; 4], first: Option<String> }
fn run(seed: u64, off: Off, mend: Mend, t: &mut Tally) {
    let mut g = Game::new(seed, off, mend);
    t.runs += 1;
    let steps = 4 + g.r.below(10);
    let note = |t: &mut Tally, s: &str| { if t.first.is_none() { t.first = Some(format!("{seed}: {s}")); } };
    if !g.first(steps) { t.restless += 1; note(t, "restless"); return; }
    if !g.clean() { t.unclean += 1; return; }
    let n = g.p.w.commits.len();
    // (a text named while she was in may come out: notes/studies/whose-commit.md, Named ahead)
    let late: Set = g.hidden.iter().copied().filter(|&c| g.p.w.commits[c].kind == Kind::Text).collect();
    let base = HONEST.map(|i| seen(&g, &g.p.people[i].v, n, &late));
    if base.iter().any(|b| *b != base[0]) { t.apart += 1; note(t, "apart"); if std::env::var_os("TRACE").is_some() { g.dump(); for i in HONEST { let v = &g.p.people[i].v; println!("{:?} had {:?} keys {:?}", base[i], v.had, v.keys); } } return; }
    let all: Vec<Id> = g.p.people[0].v.held.keys().copied().collect();
    let mut new = View::default();
    g.p.w.hear(&mut new, g.p.at, &all);
    let forks = |w: &World, v: &View, from: usize| w.read(v).open().iter().chain(&w.read(v).decided()).any(|l| l.iter().any(|&c| c >= from));
    if !g.p.w.read(&new).open().is_empty() { t.newfork += 1; } else if seen(&g, &new, n, &late) != base[0] { t.newcomer += 1; note(t, "newcomer"); }
    // made up now, or kept from before
    let junk = g.junk();
    let hers: Set = junk.iter().copied().collect();
    // (a fork of T, or of an actor's keys where the node goes by an end of hers)
    let forked = |w: &World, v: &View| { let r = w.read(v); [F, O].iter().any(|&a| w.ends(a, v).0.iter().any(|e| hers.contains(e))) || r.open().iter().chain(&r.decided()).any(|l| l.iter().any(|c| hers.contains(c))) };
    let _ = forks;
    for i in HONEST {
        g.p.at += 1;
        let order = g.r.perm(junk.len());
        for k in order { g.p.hear(i, &[junk[k]]); }
        let v = &g.p.people[i].v;
        let r = g.p.w.read(v);
        if junk.iter().any(|&c| !matches!(g.p.w.commits[c].kind, Kind::Next(_)) && r.up(Node::Counts(c)) && g.p.w.is_act(c)) { if std::env::var_os("TRACE").is_some() { g.dump(); println!("{i} hers {hers:?} held {:?} decided {:?}", v.held, r.decided()); } t.hers += 1; note(t, "hers counts"); return; }
        if !r.open().is_empty() { t.forks += 1; return; }
        if seen(&g, v, n, &late) != base[i] { if forked(&g.p.w, v) { t.forks += 1; } else { t.moved += 1; note(t, "moved"); if std::env::var_os("TRACE").is_some() { g.dump(); println!("{i}: {:?}\nwas {:?} hers {hers:?} held {:?}", seen(&g, v, n, &late), base[i], v.held); } } return; }
    }
    let mut v = new.clone();
    g.p.w.hear(&mut v, g.p.at, &junk);
    let _ = v;
    let mut v = View::default();
    let mut both = all.clone();
    both.extend(&junk);
    g.p.w.hear(&mut v, g.p.at, &both);
    if seen(&g, &v, n, &late) != base[0] && !forked(&g.p.w, &v) && g.p.w.read(&new).open().is_empty() && seen(&g, &new, n, &late) == base[0] { t.newjunk += 1; note(t, "newcomer and hers"); if std::env::var_os("TRACE").is_some() { g.dump(); println!("{:?}\nwas {:?} hers {hers:?}", seen(&g, &v, n, &late), base[0]); } }
    // a later change of keys, and all speak
    let ann = g.p.set(0);
    if let Some(s) = ann {
        g.p.at += 1;
        g.renew(0, s);
        if !g.p.settle(&HONEST) { t.restless += 1; note(t, "restless later"); if std::env::var_os("TRACE").is_some() { g.dump(); } return; }
        for i in HONEST { if seen(&g, &g.p.people[i].v, n, &late) != base[i] && !forked(&g.p.w, &g.p.people[i].v) { t.later += 1; note(t, "later"); if std::env::var_os("TRACE").is_some() { g.dump(); println!("{i}: {:?}\nwas {:?}", seen(&g, &g.p.people[i].v, n, &late), base[i]); } return; } }
        let mut v = View::default();
        let ids: Vec<Id> = g.p.people[0].v.held.keys().copied().chain(junk.iter().copied()).collect();
        g.p.w.hear(&mut v, g.p.at, &ids);
        // (two honest answers made apart may be an open fork to who comes new: shown)
        if seen(&g, &v, n, &late) != base[0] && !forked(&g.p.w, &v) && g.p.w.read(&v).open().is_empty() { t.healed += 1; note(t, "newcomer last"); if std::env::var_os("TRACE").is_some() { g.dump(); println!("{:?}\nwas {:?} hers {hers:?}", seen(&g, &v, n, &late), base[0]); } }
    }
}
/// Mallory is put out at Ann's node alone; who hears what, and when, of that and of what she makes up is hers to pick. Then all hear all.
/// Runs; those with a fork; where something of hers counts, or she or D has a role, unshown; where two nodes differ, unshown.
fn window(seed: u64, off: Off, mend: Mend, t: &mut Tally) {
    let mut g = Game::new(seed, off, mend);
    let steps = 4 + g.r.below(10);
    if !g.first_of(steps) { return; }
    for x in &mut g.p.people { x.out.extend([4, 5]); }
    g.p.at += 1;
    let made = g.p.w.commits.len();
    let Some(s) = g.p.set(0) else { return };
    g.renew(0, s);
    for who in [M, D] {
        let v = g.p.people[0].v.clone();
        if g.p.w.role(&v, &g.p.w.read(&v), who) == None { continue; }
        if g.p.my_role(0) != Admin { return; }
        g.p.at += 1;
        let (l, s) = (g.p.keeps(0, who, false, &|_| true), g.p.set(0).unwrap());
        let c = g.p.add(0, s, g.p.at, Kind::Lower(who, None, l));
        g.p.hear(0, &[c]);
    }
    let honest: Vec<Id> = (made..g.p.w.commits.len()).collect();
    let late: Set = g.hidden.iter().copied().filter(|&c| g.p.w.commits[c].kind == Kind::Text).collect();
    let junk = g.junk();
    let both: Vec<Id> = honest.iter().chain(&junk).copied().collect();
    for i in HONEST {
        for k in g.r.perm(both.len()) { g.p.at += 1; g.p.hear(i, &[both[k]]); if g.r.below(4) == 0 { g.p.says(i); } }
    }
    let rest = g.p.settle(&HONEST);
    t.window[0] += 1;
    let all: Vec<whose_model::Read> = HONEST.iter().map(|&i| g.p.w.read(&g.p.people[i].v)).collect();
    let keys = |v: &View| [F, O, M, D].iter().any(|&a| g.p.w.ends(a, &View { keys: Set::new(), out: Set::new(), ..v.clone() }).0.iter().any(|e| junk.contains(e) && a != M && a != D));
    if HONEST.iter().any(|&i| keys(&g.p.people[i].v)) { t.window[1] += 1; return; }
    if all.iter().any(|r| !r.open().is_empty() || r.decided().iter().any(|l| l.iter().any(|c| junk.contains(c)))) { t.window[1] += 1; return; }
    let sees = HONEST.map(|i| seen(&g, &g.p.people[i].v, g.p.w.commits.len(), &late));
    // (D may be in by what she gave while she was in and somebody in had: then it may do as it likes)
    if sees.iter().all(|s| s.0[&D] != None) && made > 0 && (0..made).any(|c| !junk.contains(&c) && sees[0].1.contains(&c) && matches!(g.p.w.commits[c].kind, Kind::Give(D, _))) { return; }
    // (at a node on her side of a fork of before she is in; that she or D leaves takes nothing from anybody)
    let hers = sees.iter().zip(&all).any(|(s, r)| r.decided().is_empty() && (s.0[&M] != None || junk.iter().any(|&c| !g.p.w.leaves(c) && s.1.contains(&c))));
    let apart = sees.iter().any(|s| *s != sees[0]) && all.iter().all(|r| r.decided().is_empty());
    if hers || apart || !rest {
        t.window[if hers { 2 } else { 3 }] += 1;
        if t.first.is_none() { t.first = Some(format!("{seed}: window")); }
        if std::env::var_os("TRACE").is_some() { g.dump(); println!("hers {junk:?} honest {honest:?} rest {rest}"); for i in HONEST { println!("{i} {:?} had {:?}", sees[i], g.p.people[i].v.had); } }
    }
}
const HEARD: Mend = Mend { heard: true, soon: true, close: false, same: false, each: false, sure: false };
fn all(off: Off, mend: Mend, runs: u64) -> Tally {
    let n = 12;
    let l: Vec<Tally> = std::thread::scope(|x| (0..n).map(|k| x.spawn(move || { let mut t = Tally::default(); for s in (k..runs).step_by(n as usize) { let was = (t.newjunk, t.healed, t.window, t.newfork, t.apart + t.later); run(s, off, mend, &mut t); if t.newfork != was.3 && std::env::var_os("LIST").is_some() { println!("newfork {s}"); } window(s, off, mend, &mut t); if std::env::var_os("LIST").is_some() && (was.0, was.1) != (t.newjunk, t.healed) { println!("new {s}"); } if std::env::var_os("LIST").is_some() && (was.4 != t.apart + t.later) { println!("apart/later {s}"); } if std::env::var_os("LIST").is_some() && was.2[2..] != t.window[2..] { println!("window {s}"); } } t })).collect::<Vec<_>>().into_iter().map(|h| h.join().unwrap()).collect());
    l.into_iter().fold(Tally::default(), |a, b| Tally { runs: a.runs + b.runs, restless: a.restless + b.restless, unclean: a.unclean + b.unclean, apart: a.apart + b.apart, newcomer: a.newcomer + b.newcomer, newfork: a.newfork + b.newfork, moved: a.moved + b.moved, forks: a.forks + b.forks, later: a.later + b.later, hers: a.hers + b.hers, newjunk: a.newjunk + b.newjunk, healed: a.healed + b.healed, window: [0, 1, 2, 3].map(|i| a.window[i] + b.window[i]), first: a.first.or(b.first) })
}
const CONTROLS: [(&str, Off); 8] = [
    ("stood", Off { stood: true, ..ON }),
    ("had", Off { had: true, ..ON }), ("answers", Off { answers: true, ..ON }), ("ahead", Off { ahead: true, ..ON }), ("anyone", Off { anyone: true, ..ON }),
    ("trust", Off { trust: true, ..ON }), ("idle", Off { idle: true, ..ON }), ("dates", Off { dates: true, ..ON }),
];
impl Tally {
    fn faults(&self) -> usize { self.restless + self.apart + self.newcomer + self.moved + self.later + self.hers + self.newjunk + self.window[2] + self.window[3] }
}
#[test]
fn whoever_is_out_changes_nothing_unshown() {
    let t = all(ONE, Mend::default(), 400);
    assert!(t.faults() == 0 && t.window[0] > 240 && t.window[1] < t.window[0] / 3 && t.unclean < 40, "{t:?}");
    // where two replace the keys apart, a name speaks against a change that its writer had not heard of, unless it is asked what it is against
    let (was, t) = (all(ON, Mend::default(), 100), all(ON, HEARD, 400));
    assert!(was.window[2] > 0 && t.faults() == 0, "{was:?} {t:?}");
}
/// RUNS (20,000) of the rules, and as many of each with a rule left out (ONLY: of that one): those fail. "trust" shows in forks at who had read T.
#[test]
#[ignore = "a large search, by hand"]
fn large() {
    let n = std::env::var("RUNS").ok().and_then(|x| x.parse().ok()).unwrap_or(20_000);
    if std::env::var_os("ONE").is_none() {
    let t = all(ON, HEARD, n);
    println!("two apart, mended: {t:?}");
    // (left: a revoke of F by an admin who had not heard of its new keys takes F's answer with it, and nobody else may give one)
    assert!(t.faults() * 500 < t.runs);
    }
    let t = all(ONE, mend(), n);
    println!("{t:?}");
    for (name, off) in CONTROLS {
        if std::env::var("ONLY").is_ok_and(|x| x != name) { continue; }
        let c = all(Off { due: true, ..off }, mend(), n);
        println!("{name}: {c:?}");
        assert!(c.faults() > 0 || name == "trust" && c.forks > t.forks, "{name}");
    }
    assert_eq!(t.faults(), 0);
}
#[test]
#[ignore = "by hand: SEED, one run and its commits"]
fn one() {
    let seed: u64 = std::env::var("SEED").unwrap().parse().unwrap();
    let mut g = Game::new(seed, ONE, mend());
    let steps = 4 + g.r.below(10);
    println!("first: {}", g.first(steps));
    let mut t = Tally::default();
    run(seed, ONE, mend(), &mut t); window(seed, ONE, mend(), &mut t);
    println!("{t:?}");
    println!("mint {}", g.p.w.mint);
    for (i, c) in g.p.w.commits.iter().enumerate().take(50) { println!("{i} by {} {c:?}", g.p.by[i]); }
}
