//! What a node would keep to have the rule of `loops` ready as acts arrive, on one thing with full admins and
//! leaves: checked against the rule read afresh, and counted.
//!
//! One act arrives. It is looked up against what stands: where it falls, nothing else moves
//! (`features::any`), and that is all. Else every act whose verdict now hangs on it is
//! opened, and those alone are settled, what stood before being trusted.

use super::*;
use std::collections::HashSet;

#[derive(Clone)]
struct Act {
    ts: u32,
    by: usize,
    to: usize,
    out: bool,
    names: HashSet<usize>,
}

type At = (u32, usize, usize);

#[derive(Default)]
struct Live {
    acts: Vec<Act>,
    /// Per act, whether it stands; none in or behind an open fork.
    on: Vec<Option<bool>>,
    /// The removals and leaves trusted: what stands, and what did and waits on an open fork.
    trust: Vec<bool>,
    /// Per person: the acts on their grant, and those they made.
    of: Vec<BTreeSet<At>>,
    made: Vec<BTreeSet<At>>,
    /// The loops settled by trust or by a removal falling alone: one
    /// that an opened act is in, or is read by, is opened whole.
    decided: Vec<Vec<usize>>,
    /// Acts and grants read.
    reads: u64,
}

impl Live {
    fn new(people: usize) -> Live {
        Live { of: vec![BTreeSet::new(); people], made: vec![BTreeSet::new(); people], ..Live::default() }
    }
    fn at(&self, i: usize) -> At {
        (self.acts[i].ts, self.acts[i].by, i)
    }
    fn leave(&self, i: usize) -> bool {
        self.acts[i].out && self.acts[i].by == self.acts[i].to
    }
    /// Act `i`'s verdict by `st`, none where it hangs on one `st` leaves open; `sees` is told each open act
    /// it hangs on. Of the acts giving its author the role the latest that stands decides, as fewest
    /// removals come after it. Person 0 is the founder.
    fn look(&mut self, i: usize, st: &dyn Fn(usize) -> Option<bool>, sees: &mut dyn FnMut(usize)) -> Option<bool> {
        let (me, at) = (self.acts[i].by, self.at(i));
        // the open removals seen so far, told once a grant they come after may stand
        let (mut sure, mut cuts) = (true, vec![]);
        for &(_, _, r) in self.of[me].range(at..) {
            self.reads += 1;
            if r == i || !self.acts[r].out || self.leave(r) || self.acts[r].names.contains(&i) {
                continue;
            }
            match st(r) {
                Some(true) => return Some(false),
                None => { cuts.push(r); sure = false }
                _ => {}
            }
        }
        let mut may = false;
        for &(_, _, g) in self.of[me].range(..at).rev() {
            self.reads += 1;
            match (self.acts[g].out, st(g)) {
                (true, Some(true)) => return if may { None } else { Some(false) },
                (true, None) => { cuts.push(g); sure = false }
                (false, Some(true)) => {
                    cuts.into_iter().for_each(sees);
                    return sure.then_some(true);
                }
                (false, None) => {
                    sees(g);
                    cuts.drain(..).for_each(&mut *sees);
                    may = true;
                }
                _ => {}
            }
        }
        if me == 0 {
            cuts.into_iter().for_each(sees);
            sure.then_some(true)
        } else if may { None } else { Some(false) }
    }
    /// The acts whose verdict may read `i`'s.
    /// Sorted.
    fn readers(&self, i: usize) -> Vec<usize> {
        let a = &self.acts[i];
        let after = self.made[a.to].range(self.at(i)..);
        let before = a.out && a.by != a.to;
        let mut out: Vec<usize> = after.chain(self.made[a.to].range(..self.at(i)).filter(|x| before && !a.names.contains(&x.2))).map(|x| x.2).filter(|&x| x != i).collect();
        out.sort_unstable();
        out
    }
    /// How many acts were opened.
    fn arrive(&mut self, a: Act) -> usize {
        let x = self.acts.len();
        self.acts.push(a);
        self.on.push(Some(false));
        self.trust.push(false);
        let at = self.at(x);
        self.of[self.acts[x].to].insert(at);
        self.made[self.acts[x].by].insert(at);
        let was = self.on.clone();
        if self.look(x, &|i| was[i], &mut |_| {}) == Some(false) {
            return 0;
        }
        let mut st = was;
        st[x] = None;
        // what an open fork holds up is looked at again too
        let (mut open, mut k) = ((0..=x).filter(|&i| st[i].is_none()).collect::<Vec<_>>(), 0);
        while k < open.len() {
            let readers = self.readers(open[k]);
            let near = |i: &usize| *i == open[k] || readers.binary_search(i).is_ok();
            let (hit, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.decided).into_iter().partition(|l: &Vec<usize>| l.iter().any(near));
            self.decided = rest;
            for i in hit.into_iter().flatten() {
                if st[i].take().is_some() {
                    open.push(i);
                }
            }
            for r in readers {
                self.reads += 1;
                // (one that fell for its own strike, or stands by trust alone, is no longer as its reasons say)
                if st[r].is_some() && self.look(r, &|i| st[i], &mut |_| {}) != st[r] {
                    st[r] = None;
                    open.push(r);
                }
            }
            k += 1;
        }
        let mut todo = open.clone();
        loop {
            while let Some(i) = todo.pop() {
                if st[i].is_none() {
                    st[i] = self.look(i, &|i| st[i], &mut |_| {});
                    if st[i].is_some() {
                        todo.extend(self.readers(i).into_iter().filter(|&r| st[r].is_none()));
                    }
                }
            }
            let left: Vec<usize> = open.iter().copied().filter(|&i| st[i].is_none()).collect();
            if left.is_empty() {
                break;
            }
            let mut moved = false;
            for l in self.ends(&left, &st) {
                // takes its own ground: falls. Else what stood before stands
                let own: Vec<usize> = l.iter().copied().filter(|&r| self.acts[r].out && self.takes_own(r, &st)).collect();
                let stood: Vec<usize> = l.iter().copied().filter(|&r| self.acts[r].out && self.trust[r]).collect();
                let (set, to) = if own.is_empty() { (stood, true) } else { (own, false) };
                moved |= !set.is_empty();
                if !set.is_empty() {
                    self.decided.push(l.clone());
                }
                for i in set {
                    st[i] = Some(to);
                    todo.extend(self.readers(i));
                }
            }
            if !moved {
                break;
            }
        }
        for &i in &open {
            self.on[i] = st[i];
            self.trust[i] = self.acts[i].out && st[i].unwrap_or(self.trust[i]);
        }
        open.len()
    }
    /// Whether `r` alone, beside what surely stands, takes its ground.
    fn takes_own(&mut self, r: usize, st: &[Option<bool>]) -> bool {
        // its ground, act by act back, with every other open removal idle
        let out: Vec<bool> = self.acts.iter().map(|a| a.out).collect();
        let (mut got, mut todo) = (BTreeMap::new(), vec![r]);
        while let Some(&i) = todo.last() {
            if got.contains_key(&i) {
                todo.pop();
                continue;
            }
            let mut need = vec![];
            let v = self.look(i, &|x| st[x].or(if out[x] { Some(x == r) } else { got.get(&x).copied() }), &mut |x| need.push(x));
            match v {
                Some(v) => {
                    got.insert(i, v);
                }
                None => todo.extend(need),
            }
        }
        !got[&r]
    }
    /// The loops among `left` that wait on nothing outside themselves.
    fn ends(&mut self, left: &[usize], st: &[Option<bool>]) -> Vec<Vec<usize>> {
        let mut to: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &i in left {
            let mut out = vec![];
            self.look(i, &|x| st[x], &mut |x| out.push(x));
            to.insert(i, out);
        }
        // Tarjan's, without recursion
        let (mut num, mut low, mut stack, mut done, mut out) = (BTreeMap::new(), BTreeMap::new(), vec![], BTreeSet::new(), vec![]);
        for &s in left {
            if num.contains_key(&s) {
                continue;
            }
            let mut call = vec![(s, 0)];
            while let Some((v, k)) = call.pop() {
                if k == 0 {
                    num.insert(v, num.len());
                    low.insert(v, num[&v]);
                    stack.push(v);
                } else {
                    let u = to[&v][k - 1];
                    if !done.contains(&u) {
                        low.insert(v, low[&v].min(low[&u]));
                    }
                }
                if let Some(&u) = to[&v].get(k) {
                    call.push((v, k + 1));
                    if !num.contains_key(&u) {
                        call.push((u, 0));
                    }
                } else if low[&v] == num[&v] {
                    let at = stack.iter().rposition(|&x| x == v).unwrap();
                    let part = stack.split_off(at);
                    done.extend(part.iter().copied());
                    if part.iter().all(|x| to[x].iter().all(|y| part.contains(y))) {
                        out.push(part);
                    }
                }
            }
        }
        out
    }
}

fn act(ts: u32, by: usize, to: usize, out: bool, names: impl IntoIterator<Item = usize>) -> Act {
    Act { ts, by, to, out, names: names.into_iter().collect() }
}

fn settled_on(w: &World, v: &View) -> BTreeSet<Id> {
    let (b, s) = settled(w, &LOOPS, v);
    b.ids.iter().enumerate().filter(|(k, _)| s.stands[b.act[*k]]).map(|x| *x.1).collect()
}

/// Act by act the kept state is the rule read afresh, under the trust the node is left with.
fn agrees(from: u64, n: u64) -> (u64, u64, u64) {
    let (mut opened, mut loops, mut apart) = (0, 0, 0);
    for seed in from..from + n {
        let mut rng = Rng::thread(0x11fe, seed as usize);
        let people = 3 + rng.below(3);
        let mut l = Live::new(people);
        let mut w = World::new(&[(1, A)]);
        for k in 0..4 + rng.below(12) {
            let (by, to) = (rng.below(people), rng.below(people));
            let out = by == to || rng.below(2) == 0;
            let ts = if k < 3 { 1 } else { 2 + rng.below(20) as u32 };
            let (by, to, out) = if k < 3 && k + 1 < people { (0, k + 1, false) } else { (by, to, out) };
            let some = rng.below(3);
            let names: Vec<usize> = if out && by != to { (0..k).filter(|&i| l.acts[i].by == to && (some > 0 || rng.below(2) == 0)).collect() } else { vec![] };
            w.grant(by as Thing + 1, ts, &[], A, to as Thing + 1, if out { Out } else { Admin }, &names);
            let before: Set = (0..k).filter(|&i| l.trust[i]).collect();
            opened += l.arrive(act(ts, by, to, out, names)) as u64;
            // (a leave by somebody who never had a grant could not have applied: it is not held)
            let could = signed::could(&w, &(0..=k).collect(), signed::Could::Rule);
            let kept: BTreeSet<Id> = (0..=k).filter(|&i| l.on[i] == Some(true) && could.contains(&i)).collect();
            let v = View { trust: (0..=k).filter(|&i| l.trust[i]).collect(), ..View::all(&w) };
            let (b, s) = settled(&w, &LOOPS, &v);
            loops += s.decided.len() as u64;
            let fresh: BTreeSet<Id> = b.ids.iter().enumerate().filter(|(k, _)| s.stands[b.act[*k]]).map(|x| *x.1).collect();
            assert_eq!(fresh, kept, "seed {seed} act {k} trust {:?} open {} {:?}", v.trust, s.loops.len(), l.acts.iter().map(|a| (a.ts, a.by, a.to, a.out, &a.names)).collect::<Vec<_>>());
            // where every trusted loop is asked at once, trust in what stood can also hold up what the new act takes
            let anew = settled_on(&w, &View { trust: before.clone(), ..View::all(&w) });
            if fresh != anew && std::env::var("SHOW").is_ok() && apart < 6 {
                println!("seed {seed} act {k}: before {before:?} kept {fresh:?} anew {anew:?}\n  {:?}", l.acts.iter().map(|a| (a.ts, a.by, a.to, a.out, &a.names)).collect::<Vec<_>>());
            }
            apart += u64::from(fresh != anew);
        }
    }
    (opened, loops, apart)
}

#[test]
fn kept_as_read_afresh_plain() {
    let (opened, loops, _apart) = agrees(0, 2_000);
    assert!(opened > 0 && loops > 0);
}

#[test]
#[ignore = "by hand"]
fn kept_as_read_afresh() {
    println!("{:?}", agrees(1 << 20, 400_000));
}

/// What one more act costs beside `n` honest ones: a team that grows as a tree, one in ten removed again
/// by who added them, naming all they had. By hand: `N`.
#[test]
#[ignore = "by hand"]
fn cost_of_one_more() {
    let n = crate::env_u64("N").unwrap_or(10_000) as usize;
    let mut rng = Rng::thread(7, 7);
    let mut l = Live::new(n + 2);
    let (mut adder, mut in_): (Vec<usize>, Vec<usize>) = (vec![0; n + 2], vec![0]);
    let (mut next, mut t, mut gone) = (1, 1, vec![]);
    while l.acts.len() < n {
        t += 1;
        if rng.below(10) == 0 && in_.len() > 9 {
            let who = in_.swap_remove(1 + rng.below(in_.len() - 1));
            let had: Vec<usize> = l.made[who].iter().map(|x| x.2).collect();
            // the founder removes, as who added them may be gone
            l.arrive(act(t, 0, who, true, had));
            gone.push(who);
        } else {
            let by = in_[rng.below(in_.len())];
            adder[next] = by;
            l.arrive(act(t, by, next, false, []));
            in_.push(next);
            next += 1;
        }
    }
    let tried = |l: &mut Live, what: &str, a: Act| {
        l.reads = 0;
        let was = l.on.clone();
        let s = std::time::Instant::now();
        let open = l.arrive(a);
        let moved = was.iter().zip(&l.on).filter(|(a, b)| a != b).count();
        println!("{what}: opened {open}, moved {moved}, reads {}, {:?}", l.reads, s.elapsed());
    };
    println!("{} acts, {} in, {} removed", l.acts.len(), in_.len(), gone.len());
    let busy = *in_[1..].iter().max_by_key(|&&p| l.made[p].len()).unwrap();
    tried(&mut l, "a grant", act(t + 1, in_[5], n + 1, false, []));
    let had: Vec<usize> = l.made[busy].iter().map(|x| x.2).collect();
    println!("the busiest made {}", had.len());
    tried(&mut l, "a removal naming all", act(t + 2, 0, busy, true, had.clone()));
    tried(&mut l, "a second one naming nothing", act(t + 3, in_[2], busy, true, []));
    let m = gone[0];
    tried(&mut l, "a removed one's removal of the founder, dated back", act(2, m, 0, true, []));
    tried(&mut l, "a removed one's removal of the founder, dated on", act(t + 4, m, 0, true, []));
    // an admin still in, who names only what lets them act
    let h = in_[9];
    let mut ground = vec![];
    let mut p = h;
    while p != 0 {
        ground.push(l.of[p].iter().find(|x| !l.acts[x.2].out).unwrap().2);
        p = adder[p];
    }
    tried(&mut l, "an admin's removal of the founder naming only their own ground", act(t + 5, h, 0, true, ground.clone()));
    let last = l.acts.len() - 1;
    let all: Vec<usize> = l.made[h].iter().map(|x| x.2).filter(|&i| i != last).collect();
    tried(&mut l, "the founder's removal of them, a loop", act(t + 6, 0, h, true, all));
    tried(&mut l, "a grant by who is left", act(t + 7, h, n + 1, false, []));
    println!("held in settled loops: {}", l.decided.iter().map(Vec::len).sum::<usize>());
}
