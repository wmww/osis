//! Honest people only, long apart, some of them gone for good: do those left come to one reading, and is anybody sealed a key who was put out?
use std::collections::{BTreeMap, BTreeSet};
use whose_model::play::*;
use whose_model::{Role::*, *};
const F: Actor = 1;
const O: Actor = 2;
const R: Actor = 3;
const Z: Actor = 4;
/// Ann and Ben behind F, Olga and Rita by themselves. Z and F lose and get roles; Z writes nothing.
const N: usize = 4;
#[derive(Clone, Copy, PartialEq, Debug)]
enum Gone { Nobody, Behind, Ann }
#[derive(Debug, Default, Clone, PartialEq)]
struct Tally { runs: usize, forks: usize, restless: usize, apart: usize, newcomer: usize, sealed: usize, seeds: Vec<u64> }
struct Game { p: Play, r: Rng }
impl Game {
    fn give(&mut self, i: usize, k: Kind) {
        self.p.at += 1;
        let Some(set) = self.p.set(i) else { return };
        let c = self.p.add(i, set, self.p.at, k);
        self.p.hear(i, &[c]);
    }
    fn act(&mut self, i: usize, leaves: bool) {
        self.p.at += 1;
        let (role, me) = (self.p.my_role(i), self.p.people[i].actor);
        if role < Write { return; }
        let who = [F, O, R, Z][self.r.below(4)];
        let may = self.p.people[i].v.held.keys().any(|&g| matches!(self.p.w.commits[g].kind, Kind::May(a, _) if a == me));
        let list = |p: &Play, a| p.keeps(i, a, false, &|_| true);
        let k = match self.r.below(9) {
            0 | 1 if who != me && role == Admin => Kind::Give(who, [Write, Admin][self.r.below(2)]),
            2 if who != me && role == Admin => Kind::May(who, Write),
            0..=2 if who != me && may => Kind::Give(who, Write),
            3 | 4 if who != me && role == Admin => Kind::Lower(who, None, list(&self.p, who)),
            5 if leaves && self.r.below(3) == 0 => Kind::Lower(me, None, list(&self.p, me)),
            6 | 7 if me == F => {
                let Some(set) = self.p.set(i) else { return };
                let of = self.p.w.ends(me, &self.p.people[i].v).0;
                let n = self.p.renew(i, set, of);
                self.p.hear(i, &[n]);
                let k = Kind::Vouch(self.p.keeps(i, me, true, &|z| z != n), Some(n));
                self.give(i, k);
                return;
            }
            _ => Kind::Text,
        };
        self.give(i, k);
    }
}
type Seen = (BTreeMap<Actor, Role>, Set);
fn seen(w: &World, v: &View, of: usize) -> Seen {
    let r = w.read(v);
    ([F, O, R, Z].map(|a| (a, w.role(v, &r, a))).into(), (0..of).filter(|&c| !w.is_next(c) && !matches!(w.commits[c].kind, Kind::Vouch(..)) && r.up(Node::Counts(c))).collect())
}
fn run(seed: u64, mend: Mend, gone: Gone, leaves: bool, t: &mut Tally) {
    let mut r = Rng::thread(seed, 7);
    let people = [F, F, O, R].into_iter().map(|actor| Person { actor, v: View::default(), secrets: [FIRST].into(), out: BTreeSet::new() }).collect();
    let mint = [F, O][r.below(2)];
    let p = Play { w: World { mint, mend, ..World::default() }, at: 10, people, by: vec![], to: BTreeMap::new(), gone: BTreeSet::new() };
    let mut g = Game { p, r };
    for i in 0..N { g.p.hear(i, &[]); }
    for who in [F, O, R] { if who != mint {
        g.p.at += 1;
        let k = if g.r.below(4) == 0 { Kind::May(who, Write) } else { Kind::Give(who, [Write, Admin][g.r.below(2)]) };
        let c = g.p.add(if mint == F { 0 } else { 2 }, FIRST, g.p.at, k);
        for i in 0..N { g.p.hear(i, &[c]); }
    } }
    for _ in 0..3 + g.r.below(7) {
        let i = g.r.below(N);
        g.act(i, leaves);
        if g.r.below(2) == 0 { let j = g.r.below(N); let l: Vec<Id> = g.p.people[i].v.held.keys().copied().collect(); g.p.catches_up(j, &l); }
    }
    // (who reads at the end holds what those gone wrote: somebody had it from them)
    let n = g.p.w.commits.len();
    let ids: Vec<Id> = (0..n).collect();
    let left: Vec<usize> = match gone { Gone::Nobody => vec![0, 1, 2, 3], Gone::Behind => vec![2, 3], Gone::Ann => vec![1, 2, 3] };
    for &i in &left { g.p.at += 1; g.p.catches_up(i, &ids); }
    t.runs += 1;
    // what all would come to, were nobody gone
    let mut whole = g.p.clone();
    for i in 0..N { whole.at += 1; whole.catches_up(i, &ids); }
    whole.settle(&[0, 1, 2, 3]);
    if !g.p.settle(&left) { t.restless += 1; t.seeds.push(seed); return; }
    let mut new = View::default();
    let held: Vec<Id> = g.p.people[left[0]].v.held.keys().copied().collect();
    g.p.w.hear(&mut new, g.p.at, &held);
    let views: Vec<&View> = left.iter().map(|&i| &g.p.people[i].v).chain([&new]).collect();
    if views.iter().any(|v| { let r = g.p.w.read(v); !r.open().is_empty() || !r.decided().is_empty() }) { t.forks += 1; return; }
    let sees: Vec<Seen> = views.iter().map(|v| seen(&g.p.w, v, n)).collect();
    let k = left.len();
    // whoever would have no role then is sealed a key now
    let end = seen(&whole.w, &whole.people[2].v, n).0;
    let bad = [O, R, Z].iter().any(|a| end[a] == None && views.iter().any(|v| g.p.w.seals(v, *a)));
    let apart = sees[..k].iter().any(|s| *s != sees[0]);
    t.sealed += bad as usize;
    t.apart += apart as usize;
    t.newcomer += (!apart && sees[k] != sees[0]) as usize;
    if bad || apart || sees[k] != sees[0] { t.seeds.push(seed); }
    if std::env::var_os("TRACE").is_some() {
        for (i, c) in g.p.w.commits.iter().enumerate() { println!("{i} by {} {c:?}", g.p.by[i]); }
        for (s, v) in sees.iter().zip(&views) { println!("{s:?} held {:?} keys {:?}", v.held, v.keys); }
    }
}
fn all(mend: Mend, gone: Gone, leaves: bool, runs: u64) -> Tally {
    let mut t = Tally::default();
    for s in 0..runs { run(s, mend, gone, leaves, &mut t); }
    t
}
#[test]
fn who_is_left_comes_to_one_reading() {
    let m = Mend::default();
    // who may grant names its own grants, or those who had them and those who had not stay apart
    let (was, same) = (all(m, Gone::Nobody, false, 300), all(Mend { same: true, ..m }, Gone::Nobody, false, 300));
    assert!(was.apart > 0 && same.apart + same.newcomer + same.restless == 0, "{was:?} {same:?}");
    // the one who would join two ends is gone: a key of each end, or a fork stays
    let (was, each) = (all(m, Gone::Ann, false, 300), all(Mend { each: true, ..m }, Gone::Ann, false, 300));
    assert!(was.forks > 2 * each.forks, "{was:?} {each:?}");
}
#[test]
#[ignore = "by hand"]
fn table() {
    let n = std::env::var("RUNS").ok().and_then(|x| x.parse().ok()).unwrap_or(2_000);
    let m = Mend::default();
    for gone in [Gone::Nobody, Gone::Behind, Gone::Ann] { for leaves in [false, true] {
        for (name, mend) in [("as written", m), ("soon", Mend { soon: true, ..m }), ("same", Mend { same: true, ..m }), ("close", Mend { close: true, ..m }), ("each", Mend { each: true, ..m }), ("heard", Mend { heard: true, ..m }), ("all", Mend::ALL)] {
            let mut t = all(mend, gone, leaves, n);
            t.seeds.truncate(6);
            println!("{gone:?} leaves {leaves} {name}: {t:?}");
        }
    } }
}
#[test]
#[ignore = "by hand: SEED, one run"]
fn one() {
    let gone = match std::env::var("GONE").as_deref() { Ok("behind") => Gone::Behind, Ok("ann") => Gone::Ann, _ => Gone::Nobody };
    let mut t = Tally::default();
    run(std::env::var("SEED").unwrap().parse().unwrap(), if std::env::var_os("ALL").is_some() { Mend::ALL } else { Mend::default() }, gone, std::env::var_os("LEAVES").is_some(), &mut t);
    println!("{t:?}");
}
