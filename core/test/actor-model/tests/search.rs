//! Random plays: honest people, long apart and some gone for good; and two who lie together, of whom one may still be in. These make things up at any
//! date, keep them back, and pick who hears what, when and in which order. Everything is asked after every step (check.rs).
use actor_model::{Role::*, *};
use std::collections::BTreeMap;

const PEOPLE: usize = 8;
/// Behind F at first, as it is drawn: 0 to 2, and 5. By themselves: 3, 4, and 6 who lies too. 7 comes new.
const LIARS: [Person; 2] = [5, 6];
const NEW: Person = 7;

struct Play { g: Game, r: Rng, a: Thing, f: Actor, t: Thing, hidden: Vec<Id>, gone: Set,
    /// How often each kind of act comes, of somebody honest and of a liar: each play is of a few of them.
    often: [Vec<usize>; 2] }
impl Play {
    fn new(seed: u64, off: &[Rule], lies: bool) -> Play {
        let mut r = Rng::thread(seed, 1);
        let mut g = Game::new(PEOPLE);
        g.w.off = off.to_vec();
        if lies { g.bad = LIARS.into(); }
        let a = g.thing(0);
        let f = g.actor(0, a);
        for p in [1, 2, 5] { if r.below(4) > 0 { g.act(0, a, Kind::Give(p, Admin)); } }
        g.tell(0, &[1, 2, 5]);
        let mint = [f, 3, 5][r.below(3)];
        let t = g.thing(mint);
        let by = if mint == f { 0 } else { mint };
        for x in [f, 3, 4, 5, 6] { if x != mint && r.below(4) > 0 { let role = [Read, Write, Admin, Admin][r.below(4)]; g.act(by, t, Kind::Give(x, role)); } }
        g.tell(by, &[0, 1, 2, 3, 4, 5, 6]);
        let often = [10, 8].map(|n| (0..n).flat_map(|k| vec![k; [0, 1, 1, 5][r.below(4)]]).chain([n - 1]).collect());
        let mut p = Play { g, r, a, f, t, hidden: vec![], gone: Set::new(), often };
        // in half of them one who lies is out from behind F from the start, which few have heard
        if lies && p.r.below(2) == 0 && p.g.act(0, a, Kind::Lower(5, None)).is_some() { let q = p.r.below(5); let l: Vec<Id> = p.g.view(0).held.keys().copied().collect(); p.g.hear(q, &l); p.g.says(q); }
        p
    }
    fn one<T: Copy>(&mut self, l: &[T]) -> T { l[self.r.below(l.len())] }
    /// Somebody does something that they may.
    fn act(&mut self) {
        let p = self.r.below(NEW);
        if self.gone.contains(&p) { return; }
        let (a, t, f) = (self.a, self.t, self.f);
        let k = { let l = self.often[0].clone(); self.one(&l) };
        match k {
            0 | 1 => { let (x, r) = (self.one(&[f, 3, 4, 5, 6, NEW]), self.one(&[Read, Write, Admin])); self.g.act(p, t, Kind::Give(x, r)); }
            2 | 3 => { let (x, r) = (self.one(&[f, 3, 4, 5, 6]), self.one(&[None, None, Read, Write])); self.g.act(p, t, Kind::Lower(x, r)); }
            4 | 5 => { let x = self.one(&[0, 1, 2, 5, 5]); self.g.act(p, a, Kind::Lower(x, None)); }
            6 => { let x = self.one(&[0, 1, 2, 6]); self.g.act(p, a, Kind::Give(x, Admin)); }
            7 => { let k = self.one(&[0, 1]); self.g.act(p, t, if k == 0 { Kind::Purge } else { Kind::Text }); }
            _ => { self.g.act(p, t, Kind::Text); }
        }
    }
    /// One who lies signs something by keys they have, and tells nobody yet.
    fn lie(&mut self) {
        let p = self.one(&LIARS);
        let ring = self.g.w.ring(p, self.g.view(p).held.keys().copied());
        let keys: Vec<(Actor, Id)> = ring.iter().filter(|x| *x.1 == Admin).map(|x| *x.0).chain(self.hidden.iter().filter(|&&c| self.g.w.is_next(c)).map(|&c| (self.f, c))).collect();
        let (by, set) = self.one(&keys);
        let (t, f, at) = (self.t, self.f, self.g.at);
        let ts = if self.r.below(2) == 0 { at } else { 1 + self.r.below(at as usize) as u64 };
        let all: Vec<Id> = (0..self.g.w.commits.len()).filter(|&c| !self.g.w.is_next(c) && self.g.w.commits[c].on == t).collect();
        let next: Vec<Id> = (0..self.g.w.commits.len()).filter(|&c| self.g.w.is_next(c)).collect();
        let mut names: Set = (0..self.r.below(4)).filter(|_| !all.is_empty()).map(|_| all[self.r.below(all.len())]).collect();
        names.extend(self.hidden.iter().copied().filter(|&c| !self.g.w.is_next(c)));
        let who = self.one(&[f, 3, 4, 5, 6]);
        let k = { let l = self.often[1].clone(); self.one(&l) };
        let kind = match k {
            0 | 1 => Kind::Give(who, Admin),
            2 | 3 => Kind::Lower(who, None),
            4 => Kind::Vouch(Option::None),
            5 => Kind::Vouch(next.last().copied()),
            6 if by == f => Kind::Next([set].into(), Admin),
            _ => Kind::Text,
        };
        let is = matches!(kind, Kind::Next(..));
        let w = &self.g.w;
        let (content, roles): (Set, Set) = if matches!(kind, Kind::Lower(..) | Kind::Vouch(_)) { names.into_iter().partition(|&c| w.is_content(c)) } else { Default::default() };
        let against = next.iter().copied().chain(all.iter().copied().filter(|&c| matches!(w.commits[c].kind, Kind::Lower(..)))).collect();
        let on = if is { self.a } else { t };
        let n = w.commits.len();
        let seals = if is { vec![Seal { of: f, set: n, role: Admin, to: p, ends: [FIRST].into() }] } else { vec![] };
        let c = self.g.push(Commit { on, author: by, keys: [set].into(), level: Admin, ts, kind, roles, content, against, path: if by == f { vec![(p, [FIRST].into())] } else { vec![] }, seals, by: p });
        self.hidden.push(c);
    }
    /// Who hears what: all of somebody's, or a part, or the keys first; or what was kept back.
    fn tell(&mut self, lies: bool) {
        let (p, q) = (self.r.below(NEW), self.r.below(NEW));
        if p == q || self.gone.contains(&p) || self.gone.contains(&q) { return; }
        let mut l: Vec<Id> = self.g.view(p).held.keys().copied().collect();
        if lies && self.r.below(2) == 0 { let n = self.r.below(3); l = if n == 0 { vec![] } else { l.into_iter().filter(|_| self.r.below(n + 1) > 0).collect() }; l.extend(self.hidden.iter().copied().filter(|_| self.r.below(2) == 0).collect::<Vec<_>>()); }
        if self.r.below(3) == 0 {
            let (next, rest): (Vec<Id>, Vec<Id>) = l.iter().copied().partition(|&c| self.g.w.is_next(c));
            self.g.hear(q, &next);
            self.g.says(q);
            l = rest;
        }
        if lies && self.r.below(4) == 0 { for i in self.r.perm(l.len()) { self.g.hear(q, &[l[i]]); } } else { self.g.hear(q, &l); }
        self.g.says(q);
    }
}

fn run(seed: u64, off: &[Rule], lies: bool, steps: usize) -> Play {
    let mut p = Play::new(seed, off, lies);
    for _ in 0..steps {
        match p.r.below(if lies { 4 } else { 2 }) { 0 => p.act(), 1 | 2 => p.tell(lies), _ => p.lie() }
        if p.r.below(30) == 0 { let x = p.r.below(5); p.gone.insert(x); }
        p.g.check();
        if !p.g.faults.is_empty() { return p; }
    }
    let l: Vec<Person> = p.g.honest().into_iter().filter(|x| !p.gone.contains(x) && *x != NEW).collect();
    if lies { for &q in &l { let h = p.hidden.clone(); for i in p.r.perm(h.len()) { p.g.hear(q, &[h[i]]); } } }
    p.g.rest(&l);
    if let Some(&q) = l.first() { let all: Vec<Id> = p.g.view(q).held.keys().copied().collect(); p.g.hear(NEW, &all); p.g.check(); }
    p
}
fn many(off: &[Rule], lies: bool, from: u64, n: u64) -> BTreeMap<String, Vec<u64>> {
    let k = 8;
    let l: Vec<Vec<(String, u64)>> = std::thread::scope(|x| (0..k).map(|i| x.spawn(move || {
        (from + i as u64..from + n).step_by(k).filter_map(|s| {
            let r = std::panic::catch_unwind(|| run(s, off, lies, 6 + (s % 14) as usize).g.faults.first().cloned());
            match r { Ok(f) => f.map(|f| (f.split(':').next().unwrap().to_string(), s)), Err(_) => Some(("panic".into(), s)) }
        }).collect()
    })).collect::<Vec<_>>().into_iter().map(|h| h.join().unwrap()).collect());
    let mut out: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    for (k, s) in l.into_iter().flatten() { out.entry(k).or_default().push(s); }
    for l in out.values_mut() { l.sort_by_key(|s| (s % 14, *s)); }
    out
}
const RULES: [Rule; 24] = [Rule::Line, Rule::Before, Rule::Level, Rule::Side, Rule::Shown, Rule::Guard, Rule::Over, Rule::Immune, Rule::Against, Rule::InTime, Rule::Inner, Rule::Wait,
    Rule::Answer, Rule::Alone, Rule::Rests, Rule::Had, Rule::Chain, Rule::Newcomer, Rule::Aside, Rule::Lasts, Rule::Replace, Rule::Pending, Rule::LeadsBack, Rule::Each];
#[test]
#[ignore = "by hand: what RUNS plays find with each rule left out"]
fn controls() {
    for r in RULES { let n = env("RUNS", 1000); let l = [false, true].map(|lies| many(&[r], lies, 0, n).into_iter().map(|(k, l)| format!("{k} {} ({})", l.len(), l[0])).collect::<Vec<_>>().join(", ")); println!("{r:?}: honest [{}] lies [{}]", l[0], l[1]); }
}
fn env(k: &str, or: u64) -> u64 { std::env::var(k).ok().and_then(|x| x.parse().ok()).unwrap_or(or) }
/// (Known faults that larger runs meet: README.md.)
#[test]
fn nothing_goes_wrong_unshown() {
    for lies in [false, true] { let t = many(&[], lies, 0, 100); assert!(t.is_empty(), "{t:?}"); }
    for (r, lies, kind) in [(Rule::Shown, true, "alike"), (Rule::InTime, true, "out")] { let t = many(&[r], lies, 0, 100); assert!(t.contains_key(kind), "{r:?} {t:?}"); }
}
#[test]
#[ignore = "by hand: RUNS plays each, honest and with liars"]
fn large() {
    for lies in [false, true] { let t = many(&[], lies, env("FROM", 0), env("RUNS", 2000)); println!("lies {lies}:"); for (k, l) in t { println!("  {k}: {} {:?}", l.len(), &l[..l.len().min(8)]); } }
}
#[test]
#[ignore = "by hand: one play, SEED, LIES"]
fn one() { let s = env("SEED", 0); let p = run(s, &[], env("LIES", 1) > 0, 6 + (s % 14) as usize); p.g.dump(); println!("gone {:?} hidden {:?}", p.gone, p.hidden); }
#[test]
#[ignore = "by hand: what two nodes of a play make of T: SEED, WHO"]
fn nodes() {
    let s = env("SEED", 0); let p = run(s, &[], env("LIES", 1) > 0, 6 + (s % 14) as usize);
    let (v, t) = (p.g.view(env("WHO", 0) as usize), p.t);
    let side = &v.now().sides[t];
    println!("keeps {:?}\ntrust {:?}\nends {:?}", side.keeps, side.trust, side.ends);
    let free = p.g.w.read(t, &v.ids(), &Side { ends: side.ends.clone(), ..Side::default() }, &|_| false);
    for (n, r) in [("with its sides", &v.now().things[t]), ("with none", &free)] { println!("{n}: loops {:?} decided {:?}", r.loops(), r.decided()); for k in r.nodes.keys() { println!("   {k:?} {}", if r.up(*k) { "up" } else if r.open(*k) { "open" } else { "-" }); } }
}
