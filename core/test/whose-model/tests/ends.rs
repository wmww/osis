//! Who replaces an actor's keys, and that it comes to rest: people behind one actor F, a fork there over who is in, successions made apart,
//! and one put out on every side who made an end or can open one.
use std::collections::BTreeSet;
use whose_model::Rng;
type Who = BTreeSet<usize>;
/// 0 and 4 put each other out; 3 is put out on both sides, or nobody else is; 1 and 2 are in on both.
const N: usize = 5;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Rule {
    /// As in the note.
    Plain,
    /// An end made by who is out is only passed over.
    Pass,
    /// One meant for somebody out here is replaced too.
    Meant,
    /// One made by who is in is left alone, whoever opens it.
    Author,
}
/// `knew`: whom its author had heard to be put out by somebody, which it tells those behind F.
#[derive(Clone, Debug)]
struct Next { by: usize, of: BTreeSet<usize>, to: Who, knew: Who }
#[derive(Clone)]
struct Node { held: BTreeSet<usize>, is_in: Who, knows: Who }
struct World { all: Vec<Next>, nodes: Vec<Node>, rule: Rule }
impl World {
    fn in_(&self, n: usize, s: usize) -> bool { self.nodes[n].is_in.contains(&self.all[s].by) }
    /// Another side's: who made it is in, and had heard that one it seals to is out.
    fn theirs(&self, n: usize, s: usize) -> bool { self.rule != Rule::Meant && self.in_(n, s) && self.all[s].to.iter().any(|p| !self.nodes[n].is_in.contains(p) && self.all[s].knew.contains(p)) }
    fn good(&self, n: usize, s: usize) -> bool { self.in_(n, s) && !self.theirs(n, s) }
    /// The ends node `n` goes by; and those made by who is out that nothing it goes by replaced.
    fn ends(&self, n: usize) -> [BTreeSet<usize>; 2] {
        let h = &self.nodes[n].held;
        let over = |s: usize| h.iter().any(|&y| self.all[y].of.contains(&s) && self.good(n, y));
        [h.iter().copied().filter(|&s| self.good(n, s) && !over(s)).collect(), h.iter().copied().filter(|&s| !self.in_(n, s) && !over(s)).collect()]
    }
    fn open(&self, n: usize, s: usize) -> bool { self.all[s].to.iter().any(|p| !self.nodes[n].is_in.contains(p)) }
    fn tend(&mut self, n: usize) -> bool {
        if !self.nodes[n].is_in.contains(&n) { return false; }
        let can = |l: &BTreeSet<usize>| -> BTreeSet<usize> { l.iter().copied().filter(|&s| self.all[s].to.contains(&n)).collect() };
        let [good, bad] = self.ends(n);
        let (mut of, bad) = (can(&good), if self.rule == Rule::Pass { BTreeSet::new() } else { can(&bad) });
        let open = self.rule != Rule::Author && of.iter().any(|&s| self.open(n, s));
        let joins = of.len() > 1 && of.last().is_some_and(|&s| self.all[s].by == n);
        if !open && !joins && bad.is_empty() { return false; }
        of.extend(bad);
        let x = &self.nodes[n];
        self.all.push(Next { by: n, of, to: x.is_in.clone(), knew: x.knows.clone() });
        let s = self.all.len() - 1;
        self.nodes[n].held.insert(s);
        true
    }
}
/// (It never rests; a last end, that an outsider may go by, was made by or opens to one out on every side, though one in could replace it.)
fn run(seed: u64, rule: Rule, dump: bool) -> (bool, bool) {
    let mut r = Rng::thread(seed, 5);
    let all: Who = (0..N).collect();
    let mut w = World { all: vec![Next { by: 1, of: BTreeSet::new(), to: all.clone(), knew: Who::new() }], nodes: (0..N).map(|_| Node { held: [0].into(), is_in: all.clone(), knows: Who::new() }).collect(), rule };
    let (fork, dave) = (r.below(3) > 0, r.below(3) > 0);
    // who is out at the last, by the side a node is on: 4's, or 0's
    let outs: Vec<Who> = (0..N).map(|n| {
        let hers = fork && (n == 4 || n != 0 && r.below(2) == 0);
        [Some(if hers { 0 } else { 4 }), dave.then_some(3)].into_iter().flatten().collect()
    }).collect();
    for _ in 0..r.below(12) {
        let n = r.below(N);
        match r.below(3) {
            0 => { let m = r.below(N); let l = w.nodes[m].held.clone(); w.nodes[n].held.extend(l); }
            // one revoke it hears of, or makes
            1 => if let Some(&p) = outs[n].iter().nth(r.below(2)) { if p != n { w.nodes[n].is_in.remove(&p); w.nodes[n].knows.insert(p); } w.tend(n); },
            // a change of keys for a reason of its own
            _ => { let [g, _] = w.ends(n); let of: BTreeSet<usize> = g.into_iter().filter(|&s| w.all[s].to.contains(&n)).collect(); if !of.is_empty() && w.nodes[n].is_in.contains(&n) { let x = w.nodes[n].clone(); w.all.push(Next { by: n, of, to: x.is_in, knew: x.knows }); let s = w.all.len() - 1; w.nodes[n].held.insert(s); } }
        }
    }
    let known: Who = outs.iter().flatten().copied().collect();
    for n in 0..N { w.nodes[n].is_in = all.iter().copied().filter(|p| !outs[n].contains(p)).collect(); w.nodes[n].knows = known.clone(); }
    let mut rest = false;
    for _ in 0..30 {
        let l: BTreeSet<usize> = w.nodes.iter().flat_map(|x| x.held.iter().copied()).collect();
        let mut moved = false;
        for n in r.perm(N) { w.nodes[n].held.extend(&l); moved |= w.tend(n); }
        if !moved { rest = true; break; }
    }
    let gone: Who = all.iter().copied().filter(|p| outs.iter().all(|o| o.contains(p))).collect();
    let left = (0..w.all.len()).filter(|&s| !w.all.iter().any(|y| y.of.contains(&s))).any(|s| (gone.contains(&w.all[s].by) || w.all[s].to.iter().any(|p| gone.contains(p))) && w.all[s].to.iter().any(|&p| w.nodes[p].is_in.contains(&p) && !gone.contains(&p)));
    if dump { println!("outs {outs:?} rest {rest} left {left}"); for (i, x) in w.all.iter().enumerate() { println!("{i} {x:?}"); } }
    (!rest, left)
}
fn count(rule: Rule, n: u64) -> (usize, usize, Option<u64>) { (0..n).map(|s| (s, run(s, rule, false))).fold((0, 0, None), |a, (s, x)| (a.0 + x.0 as usize, a.1 + x.1 as usize, a.2.or((x.0 || x.1).then_some(s)))) }
#[test]
fn keys_come_to_rest_and_no_end_is_left_to_one_out() {
    assert_eq!(count(Rule::Plain, 1_000), (0, 0, None));
    let [pass, meant, author] = [Rule::Pass, Rule::Meant, Rule::Author].map(|r| count(r, 100));
    assert!(pass.1 > 0 && meant.0 > 0 && author.1 > 0, "{pass:?} {meant:?} {author:?}");
}
#[test]
#[ignore = "a large search, by hand"]
fn large() { assert_eq!(count(Rule::Plain, 20_000), (0, 0, None)); }
#[test]
#[ignore = "by hand: SEED, one run"]
fn one() { run(std::env::var("SEED").unwrap().parse().unwrap(), Rule::Plain, true); }
