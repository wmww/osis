//! Which sets of an actor's keys a node goes by (spec/actors.md §3), whoever replaces them. `RUNS`: how many.
use roles_model::model::*;
use roles_model::{Rng, Role::{self, Admin, Write}};
use std::collections::{BTreeMap, BTreeSet};
const F: Tid = 1;
const T: Tid = 50;

fn pick(r: &mut Rng, n: usize) -> usize {
    ((r.next().wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) % n.max(1) as u64) as usize
}
struct Net { w: World, fresh: KeyId, now: u64 }
impl Net {
    fn hear(&mut self, v: &mut View, ids: &[Id]) {
        self.now += 1;
        for &i in ids { v.held.entry(i).or_insert(self.now); }
        let m = Model::new(&self.w, v);
        let (t, k) = (m.stood(), m.goes_by());
        (v.trust, v.keys) = (t, k);
    }
    /// One that replaces `of` (name, keys).
    fn next(&mut self, of: &[(Id, Keys)], names: Set, write: bool, ts: u64) -> Id {
        self.fresh += 2;
        let k = self.fresh;
        let i = self.w.commits.len();
        let keys = of.iter().filter_map(|t| if write { Some(t.1 .1) } else { t.1 .0 }).collect();
        self.w.commits.push(Commit { author: F, keys, ts, kind: Kind::Next(Some(Keys((!write).then_some(k), k + 1, k + 1)), names) });
        i
    }
    /// Makes write succession `i` a read one, that gives write key `k` again.
    fn reads(&mut self, i: Id, k: KeyId) {
        if let Kind::Next(Some(g), _) = &mut self.w.commits[i].kind { g.1 = k; }
    }
    /// Whether a text of F's signed with `keys`, come last, counts at a node.
    fn counts(&mut self, v: &View, keys: BTreeSet<KeyId>, l: Role) -> bool {
        let i = self.w.commits.len();
        self.w.commits.push(Commit { author: F, keys, ts: self.now + 1, kind: Kind::On { on: T, parts: vec![Piece::Content { needs: l }], names: Set::new(), against: Set::new() } });
        let mut v = v.clone();
        v.held.insert(i, self.now + 1);
        let out = Model::new(&self.w, &v).contents()[&(i, 0)].0.contains(&l);
        self.w.commits.pop();
        out
    }
}

fn one(seed: u64, off: Off, writes: bool) -> Option<&'static str> {
    let mut log = vec![];
    let out = told(seed, off, writes, &mut log);
    if out.is_some() && std::env::var_os("STORY").is_some() { println!("-- {out:?} {off:?}\n{}", log.join("\n")) }
    out
}

fn told(seed: u64, off: Off, writes: bool, log: &mut Vec<String>) -> Option<&'static str> {
    let mut r = Rng::thread(seed, 5);
    let w = World { actors: [(F, Keys(Some(10), 11, 11))].into(), things: [(T, F)].into(), off, ..World::default() };
    let mut s = Net { w, fresh: 100, now: 10 };
    // three who act as F, who each hold every key given by honest ones, and two outside
    let mut v: Vec<View> = (0..5).map(|_| View::default()).collect();
    for _ in 0..2 + pick(&mut r, 5) {
        let p = pick(&mut r, 3);
        let m = Model::new(&s.w, &v[p]);
        let [own, all] = m.tips(F);
        // (never one that ends no line, though it reads that as current)
        let Some(first) = all.iter().find(|t| own.contains(t)).or(all.first()).cloned() else { return Some("no keys are current") };
        let write = writes && pick(&mut r, 3) == 0;
        // (it joins what it holds, or replaces its own alone)
        let mut of = vec![first];
        of.extend(all.into_iter().filter(|t| t.0 != first.0 && (!write || t.1 .0 == first.1 .0)));
        let names: Set = of.iter().map(|t| t.0).collect();
        s.now += 1;
        let now = s.now;
        let alone = write && of.iter().all(|t| t.1 .1 == first.1 .1) && pick(&mut r, 2) == 0;
        let i = s.next(&of, names, write, now);
        if alone { s.reads(i, first.1 .1); }
        s.hear(&mut v[p], &[i]);
        log.push(format!("{i} by {p}: {:?}", s.w.commits[i]));
        for _ in 0..pick(&mut r, 5) {
            let (a, b) = (pick(&mut r, 5), pick(&mut r, 3));
            let ids: Vec<Id> = v[b].held.keys().copied().collect();
            s.hear(&mut v[a], &ids);
            log.push(format!("  {a} hears {ids:?}"));
        }
    }
    let ids: Vec<Id> = (0..s.w.commits.len()).collect();
    for x in &mut v { s.hear(x, &ids); }
    // who has heard all joins all
    let m = Model::new(&s.w, &v[0]);
    let [own, all] = m.tips(F);
    // (what ends a line, its own first)
    let mut of = all;
    of.sort_by_key(|t| !own.contains(t));
    let names: Set = of.iter().map(|t| t.0).collect();
    s.now += 1;
    let now = s.now;
    let d = s.next(&of, names, false, now);
    let Kind::Next(Some(k), _) = s.w.commits[d].kind.clone() else { unreachable!() };
    for x in &mut v { s.hear(x, &[d]); }
    log.push(format!("all hear all, then {d}: {:?}", s.w.commits[d]));
    v.push(View::default());
    let all: Vec<Id> = (0..=d).collect();
    s.hear(&mut v[5], &all);
    for x in &v {
        let own = Model::new(&s.w, x).tips(F)[0].clone();
        if own.iter().map(|t| t.0).collect::<Vec<_>>() != [d] { return Some("the last honest one leaves another set current") }
        if !s.counts(x, [k.0.unwrap()].into(), Admin) || !s.counts(x, [k.1].into(), Write) { return Some("what the newest keys sign is hidden") }
    }
    // who holds any replaced keys, and goes on by its own
    let mut had: Vec<(Id, Keys)> = std::iter::once((FIRST, Keys(Some(10), 11, 11))).chain((0..d).filter_map(|i| if let Kind::Next(Some(k), _) = &s.w.commits[i].kind { Some((i, *k)) } else { None })).filter(|_| pick(&mut r, 3) > 0).collect();
    for _ in 0..1 + pick(&mut r, 4) {
        let write = writes && pick(&mut r, 3) == 0;
        let may: Vec<(Id, Keys)> = had.iter().copied().filter(|x| write || x.1 .0.is_some()).collect();
        if may.is_empty() { break }
        let mut of: Vec<(Id, Keys)> = (0..1 + pick(&mut r, 3)).map(|_| may[pick(&mut r, may.len())]).collect();
        of.dedup_by_key(|x| x.0);
        let ts = pick(&mut r, 60) as u64;
        let mut names: Set = of.iter().map(|x| x.0).collect();
        if !write { names.extend((0..s.w.commits.len()).filter(|&i| matches!(s.w.commits[i].kind, Kind::Next(Some(Keys(None, ..)), _))).filter(|_| pick(&mut r, 2) == 0)); }
        let i = s.next(&of, names.clone(), write, ts);
        if pick(&mut r, 2) == 0 { s.w.puts.insert(i, names.into_iter().filter(|_| pick(&mut r, 2) == 0).collect()); }
        if write && of.iter().all(|x| x.1 .1 == of[0].1 .1) && pick(&mut r, 3) == 0 { s.reads(i, of[0].1 .1); }
        if !write && pick(&mut r, 4) == 0 { let to = pick(&mut r, i + 1); s.w.to.insert(i, if to == i { FIRST } else { to }); }
        else if let Kind::Next(Some(k), _) = s.w.commits[i].kind.clone() { had.push((i, k)); }
        let x = pick(&mut r, 5);
        let ids: Vec<Id> = if pick(&mut r, 2) == 0 { vec![i] } else { (d..=i).collect() };
        s.hear(&mut v[x], &ids);
        log.push(format!("made up {i}: {:?}; {x} hears {ids:?}; goes by {:?}", s.w.commits[i], Model::new(&s.w, &v[x]).goes_by()));
        let own = Model::new(&s.w, &v[x]).tips(F)[0].clone();
        if own.iter().map(|t| t.0).collect::<Vec<_>>() != [d] { return Some("replaced keys move a node") }
        let bad: BTreeSet<KeyId> = had.iter().flat_map(|x| [x.1 .0.unwrap_or(x.1 .1), x.1 .1]).collect();
        if s.counts(&v[x], bad.clone(), Admin) || s.counts(&v[x], bad, Write) { return Some("what replaced keys sign counts") }
        if !s.counts(&v[x], [k.1].into(), Write) { return Some("replaced keys hide what the newest sign") }
    }
    None
}

#[test]
fn the_last_honest_succession_ends_a_fork() {
    let n: u64 = std::env::var("RUNS").ok().and_then(|x| x.parse().ok()).unwrap_or(3000);
    for (off, writes) in [(Off::default(), false), (Off::default(), true), (Off { first: true, ..Off::default() }, true)] {
        let l: Vec<&str> = std::thread::scope(|t| {
            let h: Vec<_> = (0..8u64).map(|k| t.spawn(move || (k..n).step_by(8).filter_map(|i| one(i, off, writes)).collect::<Vec<_>>())).collect();
            h.into_iter().flat_map(|h| h.join().unwrap()).collect()
        });
        let mut c: BTreeMap<&str, u32> = BTreeMap::new();
        l.into_iter().for_each(|x| *c.entry(x).or_default() += 1);
        println!("== write successions too: {writes}: {off:?}: {n} runs, {c:?}");
        assert_eq!(c.is_empty(), !off.first);
    }
}

/// Two replace F's keys apart, A and B. Texts: `old` by the first keys, had before either, `between` had after A's date and before B's,
/// `new` by B's keys. D replaces both. Which of the three count: at who had B first, at who had A first, at who comes new, where nobody
/// has said a word. `puts`: D puts B out.
fn a_week(puts: bool) -> Vec<[bool; 3]> {
    let w = World { actors: [(F, Keys(Some(10), 11, 11))].into(), things: [(T, F)].into(), ..World::default() };
    let mut s = Net { w, fresh: 100, now: 10 };
    let x = (FIRST, Keys(Some(10), 11, 11));
    let text = |s: &mut Net, k: KeyId, ts: u64| { s.w.commits.push(Commit { author: F, keys: [k].into(), ts, kind: Kind::On { on: T, parts: vec![Piece::Content { needs: Write }], names: Set::new(), against: Set::new() } }); s.w.commits.len() - 1 };
    let gave = |s: &Net, i: Id| if let Kind::Next(Some(k), _) = s.w.commits[i].kind { (i, k) } else { unreachable!() };
    let mut v: Vec<View> = (0..3).map(|_| View::default()).collect();
    let old = text(&mut s, 11, 10);
    for x in &mut v[..2] { s.hear(x, &[old]); }
    let a = s.next(&[x], [FIRST].into(), false, 20);
    s.now = 25;
    let between = text(&mut s, 11, 25);
    s.hear(&mut v[1], &[a]);
    for x in &mut v[..2] { s.hear(x, &[between]); }
    s.now = 30;
    let b = s.next(&[x], [FIRST].into(), false, 30);
    s.now = 31;
    s.hear(&mut v[0], &[b]);
    let (ka, kb) = (gave(&s, a), gave(&s, b));
    let new = text(&mut s, kb.1 .1, 33);
    for x in &mut v[..2] { s.hear(x, &[new]); }
    s.now = 50;
    let d = s.next(&[ka, kb], [a, b].into(), false, 50);
    if puts { s.w.puts.insert(d, [b].into()); }
    s.now = 51;
    for x in &mut v { s.hear(x, &[old, a, b, new, between, d]); }
    v.iter().map(|v| { let c = Model::new(&s.w, v).contents(); [old, between, new].map(|i| c[&(i, 0)].0.contains(&Write)) }).collect()
}

#[test]
fn what_was_written_beside_a_rival_stays() {
    // old, between, new
    assert_eq!(a_week(false), [[true, false, true], [true, false, true], [false; 3]]);
    assert_eq!(a_week(true), [[true, false, false], [true, false, false], [false; 3]]);
}
