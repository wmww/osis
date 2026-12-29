//! Acts and words that uphold and strike each other, and which of them stand (spec/validity.md §1.4, §1.5): by reasons, the
//! least set where they only hold each other up; then loop by loop, by trust or a user's choice. It knows nothing of grants.

use std::collections::BTreeSet;

/// Some of the sides: what stands on every one of them, what may on one, and takings one of which stands (none: not known).
pub struct Part {
    pub low: Vec<bool>,
    pub high: Vec<bool>,
    pub one: Vec<usize>,
}

/// A taking that shuts a way, unless one of the words `but` for what asks stands (spec/validity.md §1.7).
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    pub by: usize,
    pub but: Vec<usize>,
    /// Of a list's word: it strikes that only where one of these keeps the list's own lowering from it, as the word says
    /// nothing where that falls.
    pub with: Vec<usize>,
}

impl Cut {
    /// Whether it strikes where `strike` does and the words `said` holds stand.
    fn hits(&self, strike: &dyn Fn(usize) -> bool, said: &[bool]) -> bool {
        strike(self.by) && (self.with.is_empty() || self.with.iter().any(|&x| strike(x))) && !self.but.iter().any(|&x| said[x])
    }
}

/// One way a need is met: by a standing act (none: a record grant) while none of `cuts` strikes.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    pub by: Option<usize>,
    pub cuts: Vec<Cut>,
}

/// Acts and words by number. One stands iff each of its needs has a way; those that only hold each other up fall.
#[derive(Clone, Debug, Default)]
pub struct Case {
    pub needs: Vec<Vec<Vec<Way>>>,
    /// The acts that strike others: revokes, and leaves (their author's own later acts).
    pub strikes: Vec<bool>,
    /// The words of lists, asked for where their lowering stands, and the ways an act may stand: judged with what asks, they are no
    /// ground of their own.
    pub lists: BTreeSet<usize>,
    pub words: BTreeSet<usize>,
}

/// What is worked out by reasons alone: what surely stands, and what may.
struct Known {
    low: Vec<bool>,
    high: Vec<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settled {
    pub stands: Vec<bool>,
    /// The acts neither standing nor fallen, those resting on a loop among them.
    pub open: Vec<bool>,
    /// The loops nothing outside them settles, each its acts.
    pub loops: Vec<Vec<usize>>,
    /// Revokes fallen for taking their own ground.
    pub void: Vec<usize>,
    /// The loops trust settled.
    pub decided: Vec<Vec<usize>>,
    /// Times the acts were read through.
    pub reads: u64,
}

impl Case {
    /// What stands where exactly the acts `strike` holds strike. `fixed`: an act's settled word.
    fn stands(&self, strike: &dyn Fn(usize) -> bool, fixed: &[Option<bool>]) -> Vec<bool> {
        let mut out = vec![false; self.needs.len()];
        loop {
            let mut moved = false;
            for i in 0..out.len() {
                if !out[i] && fixed[i].unwrap_or_else(|| self.needs[i].iter().all(|n| n.iter().any(|w| w.by.is_none_or(|g| out[g]) && !w.cuts.iter().any(|c| c.hits(strike, &out))))) {
                    out[i] = true;
                    moved = true;
                }
            }
            if !moved {
                return out;
            }
        }
    }

    /// What stands where of the takings only those `strike` holds do.
    fn only(&self, strike: &dyn Fn(usize) -> bool) -> Vec<bool> {
        let (none, word) = (vec![None; self.needs.len()], |x| self.words.contains(&x));
        let words = self.stands(&|x| word(x) || strike(x), &none);
        self.stands(&|x| word(x) && words[x] || strike(x), &none)
    }

    /// Settles every act whose reasons are settled (`fixed`: those settled already).
    fn known(&self, fixed: &[Option<bool>], reads: &mut u64) -> Known {
        // `low` surely stands, `high` may: each round's striking is the other's last answer
        let mut low = vec![false; self.needs.len()];
        loop {
            let high = self.stands(&|r| low[r], fixed);
            let next = self.stands(&|r| high[r], fixed);
            *reads += 2;
            if next == low {
                return Known { low, high };
            }
            low = next;
        }
    }

    /// Of `of`, trusted takings of a loop, the greatest set that defends itself (spec/validity.md §1.5, 2): each stands
    /// where all strike but what the set and what stands already (`low`) take down. The more there are, the less
    /// strikes, so one that falls beside more falls beside fewer. `grounds`: the acts that may give.
    fn defends(&self, of: &[usize], low: &[bool], grounds: &[bool], fixed: &[Option<bool>]) -> Vec<usize> {
        let mut set = of.to_vec();
        loop {
            let left = self.stands(&|x| low[x] || set.contains(&x), fixed);
            let given: Vec<Option<bool>> = (0..left.len()).map(|x| fixed[x].or((!grounds[x]).then_some(false))).collect();
            let held = self.stands(&|x| left[x], &given);
            let was = set.len();
            set.retain(|&r| held[r]);
            if set.len() == was {
                return set;
            }
        }
    }

    /// Whether trust `all` is at rest in loop `l`, `of` its trusted takings: with those read as standing, every taking
    /// that stands in the loop, or strikes one of its acts or what gives to it, is trusted.
    fn rests(&self, l: &[usize], of: &[usize], all: &dyn Fn(usize) -> bool, fixed: &[Option<bool>]) -> bool {
        let mut f = fixed.to_vec();
        for &r in of {
            f[r] = Some(true);
        }
        let on = self.settle_from(f, &|_| false, &|_| false).stands;
        let (mut near, mut up) = (l.to_vec(), l.to_vec());
        let mut k = 0;
        while let Some(&a) = up.get(k) {
            k += 1;
            // (what is met by nobody's act, and struck by none that stands, stands by no word)
            let free = |w: &&Way| w.by.is_none() && w.cuts.iter().all(|c| !on[c.by] && c.but.is_empty());
            for w in self.needs[a].iter().flat_map(|n| n.iter().find(free).map_or(&n[..], std::slice::from_ref)) {
                near.extend(w.cuts.iter().filter(|c| !c.but.iter().any(|&x| on[x])).map(|c| c.by));
                for g in w.by.into_iter().chain(w.cuts.iter().flat_map(|c| c.but.iter().copied())) {
                    if !up.contains(&g) {
                        up.push(g);
                    }
                }
            }
        }
        near.iter().all(|&r| !on[r] || !self.strikes[r] || all(r))
    }

    pub fn settle(&self, trust: &dyn Fn(usize) -> bool) -> Settled {
        self.choose(trust, &|_| false)
    }

    /// `settle`, and where a loop would be an open fork the takings `picks` holds in it stand, whatever strikes them.
    pub fn choose(&self, trust: &dyn Fn(usize) -> bool, picks: &dyn Fn(usize) -> bool) -> Settled {
        self.settle_from(vec![None; self.needs.len()], trust, picks)
    }

    fn settle_from(&self, mut fixed: Vec<Option<bool>>, trust: &dyn Fn(usize) -> bool, picks: &dyn Fn(usize) -> bool) -> Settled {
        let n = self.needs.len();
        let (mut void, mut decided, mut reads) = (vec![], vec![], 0);
        let trusted = |r: usize| self.strikes[r] && trust(r);
        // what the trusted takings take down gives nothing to them (a condition is no giver)
        let asked: BTreeSet<usize> = self.needs.iter().flatten().flatten().flat_map(|w| w.cuts.iter().map(|c| c.by)).filter(|&x| !self.strikes[x]).chain(self.lists.iter().copied()).collect();
        let up = self.only(&trusted);
        let grounds = |low: &[bool]| (0..n).map(|x| up[x] || low[x] || self.strikes[x] || asked.contains(&x)).collect::<Vec<bool>>();
        loop {
            let Known { low, high } = self.known(&fixed, &mut reads);
            let open: Vec<bool> = (0..n).map(|i| high[i] && !low[i]).collect();
            let loops = self.loops(&low, &high, &open);
            let mut moved = false;
            for l in &loops {
                let strikes: Vec<usize> = l.iter().copied().filter(|&r| self.strikes[r]).collect();
                if strikes.is_empty() {
                    // nobody could choose in it: each stands just where it falls
                    l.iter().filter(|x| !self.words.contains(x)).for_each(|&x| fixed[x] = Some(false));
                    moved = true;
                    continue;
                }
                // taken by its own strike alone
                let mut taken: Vec<usize> = strikes.iter().copied().filter(|&r| !self.stands(&|x| low[x] || x == r, &fixed)[r]).collect();
                let of: Vec<usize> = strikes.iter().copied().filter(|&r| trusted(r)).collect();
                let mut stand = if !taken.is_empty() || of.is_empty() {
                    vec![]
                } else if self.rests(l, &of, &trusted, &fixed) {
                    of
                } else {
                    self.defends(&of, &low, &grounds(&low), &fixed)
                };
                if taken.is_empty() && stand.is_empty() {
                    taken = strikes.iter().copied().filter(|&r| self.falls_either_way(r, &fixed, &mut reads)).collect();
                }
                if taken.is_empty() && stand.is_empty() {
                    stand = strikes.iter().copied().filter(|&r| picks(r)).collect();
                }
                if !stand.is_empty() {
                    for r in stand {
                        fixed[r] = Some(true);
                    }
                    decided.push(l.clone());
                    moved = true;
                    continue;
                }
                for &r in &taken {
                    fixed[r] = Some(false);
                    moved = true;
                }
                void.extend(taken);
            }
            if !moved {
                return Settled { stands: low, open, loops, void, decided, reads };
            }
        }
    }

    /// Whether taking `r` falls by settling both read as standing and read as fallen: no side can hold it.
    fn falls_either_way(&self, r: usize, fixed: &[Option<bool>], reads: &mut u64) -> bool {
        [true, false].into_iter().all(|v| {
            let mut f = fixed.to_vec();
            f[r] = Some(v);
            let Known { low, high } = self.known(&f, reads);
            !self.needs[r].iter().all(|n| n.iter().any(|w| w.by.is_none_or(|g| high[g]) && !w.cuts.iter().any(|c| c.hits(&|x| low[x], &high))))
        })
    }

    /// The sides where some of the undecided takings `on`, all those on one grant, stands (`taken`), or those where none does:
    /// what surely stands on each of them, and what falls (spec/validity.md §5.3). None where there is no such side. A
    /// taking may stand by trust alone, whatever strikes it: only of two that strike each other does one surely fall.
    pub fn given_that(&self, s: &Settled, on: &[usize], taken: bool) -> Option<Part> {
        let n = self.needs.len();
        let (mut up, mut down) = (s.stands.clone(), (0..n).map(|a| !s.stands[a] && !s.open[a]).collect::<Vec<bool>>());
        // (one that a word may answer shuts nothing for certain)
        let shuts = |c: &Cut| !c.but.iter().any(|&x| s.stands[x] || s.open[x]);
        let live = |w: &&Way| w.by.is_none_or(|g| s.stands[g] || s.open[g]) && !w.cuts.iter().any(|c| shuts(c) && s.stands[c.by]);
        let strikes = |x: usize, y: usize| self.needs[y].iter().any(|n| n.iter().filter(live).all(|w| w.cuts.iter().any(|c| c.by == x && shuts(c))));
        let may = |x: usize| s.stands[x] || s.open[x];
        // one that may strike what it comes from, but where a word surely answers, may fall for that alone
        let counts = |c: &&Cut| may(c.by) && !c.but.iter().any(|&x| s.stands[x]) && (c.with.is_empty() || c.with.iter().any(|&x| may(x)));
        let own = |t: usize| {
            let (mut from, mut k) = (vec![t], 0);
            while let Some(&a) = from.get(k) {
                k += 1;
                for w in self.needs[a].iter().flatten().filter(live) {
                    if w.cuts.iter().filter(counts).any(|c| c.by == t) {
                        return true;
                    }
                    for g in w.by.into_iter().chain(w.cuts.iter().filter(counts).flat_map(|c| c.but.iter().copied())) {
                        // (what stands on every side falls for nothing, and what falls on every one holds nothing up)
                        if s.open[g] && !from.contains(&g) {
                            from.push(g);
                        }
                    }
                }
            }
            false
        };
        // of each of these, one stands
        let mut some: Vec<Vec<usize>> = if taken { vec![on.to_vec()] } else { vec![] };
        if !taken {
            on.iter().for_each(|&x| down[x] = true);
        }
        loop {
            let mut moved = false;
            for a in (0..n).filter(|&a| s.open[a]) {
                if !down[a] && self.strikes[a] && some.iter().any(|l| l.iter().all(|&x| x != a && strikes(x, a) && strikes(a, x))) {
                    (down[a], moved) = (true, true);
                }
                if !down[a] && !self.strikes[a] && (some.iter().any(|l| l.iter().all(|&x| strikes(x, a))) || self.needs[a].iter().any(|n| n.iter().all(|w| w.by.is_some_and(|g| down[g]) || w.cuts.iter().any(|c| up[c.by] && c.but.iter().all(|&x| down[x]))))) {
                    (down[a], moved) = (true, true);
                }
                if !up[a] && self.needs[a].iter().all(|n| n.iter().any(|w| w.by.is_none_or(|g| up[g]) && w.cuts.iter().all(|c| down[c.by] || c.but.iter().any(|&x| up[x])))) && !(self.strikes[a] && own(a)) {
                    (up[a], moved) = (true, true);
                    some.push(vec![a]);
                }
                if up[a] && down[a] {
                    return None;
                }
            }
            if taken && on.iter().all(|&x| down[x]) {
                return None;
            }
            if !moved {
                return Some(Part { low: up, high: down.iter().map(|d| !d).collect(), one: if taken { on.to_vec() } else { vec![] } });
            }
        }
    }

    /// The strongly connected parts of the open acts that rest on no open act outside them.
    fn loops(&self, low: &[bool], high: &[bool], open: &[bool]) -> Vec<Vec<usize>> {
        let n = open.len();
        let reads = |i: usize| -> Vec<usize> {
            let mut out = vec![];
            for w in self.needs[i].iter().flatten() {
                // (a way already shut says nothing)
                if w.by.is_some_and(|g| !high[g]) || w.cuts.iter().any(|c| c.hits(&|x| low[x], high)) {
                    continue;
                }
                let cuts = w.cuts.iter().filter(|c| c.hits(&|x| high[x], low)).flat_map(|c| c.but.iter().chain(&c.with).copied().chain([c.by]));
                out.extend(w.by.into_iter().chain(cuts).filter(|&x| open[x]));
            }
            out
        };
        let reach: Vec<Vec<bool>> = (0..n).map(|i| {
            let mut seen = vec![false; n];
            let mut todo = if open[i] { reads(i) } else { vec![] };
            while let Some(x) = todo.pop() {
                if !std::mem::replace(&mut seen[x], true) {
                    todo.extend(reads(x));
                }
            }
            seen
        }).collect();
        let mut out = vec![];
        for i in (0..n).filter(|&i| open[i]) {
            let all: Vec<usize> = (0..n).filter(|&j| reach[i][j]).collect();
            if all.iter().all(|&j| reach[j][i]) && all.first() == Some(&i) {
                out.push(all);
            }
        }
        out
    }
}

