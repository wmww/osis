//! Acts judged by their reasons (notes/studies/what-stands.md): a rule studied, not the
//! design. An act stands iff each grant it rests on was given by a standing act dated before it that no
//! standing later act strikes for it. What strikes an act: a write leaving that grant less than
//! the act needs, unless the write came later and names it; a leave or a close, only for acts dated
//! after it. What can be worked out so, in any order, is settled (`Case::settle`, the well-founded reading). What
//! is left goes round in loops: a removal that alone takes down its own ground falls; else the removals
//! trusted in the loop stand; else the loop is an open fork and its acts give nothing.
//!
//! An act is one grant-class part of a commit. One that gives and takes (a lowering that leaves a role, an
//! end) is two atoms: what it gives, for which a may-grant flag can be enough, and what it takes, for which
//! only admin is (`Built::word`). Trust is in the second alone.

use super::*;

/// How roles are judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Judging {
    /// The rule of this module.
    Loops,
    /// Control: a removal that takes its own ground is a loop like any, shown as a fork.
    SelfForks,
    /// Control: trust in a removal settles nothing.
    Untrusted,
    /// Variant: a removal also falls where, were it to stand, its author's leave would too and
    /// take its ground, so that a leave dated before one's own removal takes that back.
    Yields,
    /// Control: a may-grant grant stands only where its actor has no grant (spec/permissions.md §2.3).
    IfNone,
    /// Control: a commit's parts on one thing stand or fall together.
    Whole,
    /// Control: a thing holds roles only while a making of it stands, not from one that could have
    /// applied.
    MakingStands,
    /// Control: a removal strikes no leave that still finds something to leave.
    LeavesByNeed,
    /// The rule as spec/validity.md §1 states it: `Loops`, a may-grant grant standing only where its actor
    /// has no grant (`IfNone`), a grant below admin with no list only giving
    /// (`World::unlisted`), and content judged by the same sentence (`upheld`).
    Spec,
    /// Control: `Spec`, and a leave stands also where there is nothing to leave.
    IdleLeaves,
    /// Control: `Spec`, and what falls read either way stays an open fork.
    Shown,
    /// Control: `Spec`, and a word stands once given.
    WordsLast,
    /// Control: `Spec`, and every trusted removal of a loop stands, whatever strikes it.
    Forced,
}

impl Judging {
    fn if_none(self) -> bool {
        self == Judging::IfNone || self.spec()
    }
    fn spec(self) -> bool {
        matches!(self, Judging::Spec | Judging::IdleLeaves | Judging::Forced | Judging::Shown | Judging::WordsLast)
    }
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
    fn of(by: usize) -> Cut {
        Cut { by, but: vec![], with: vec![] }
    }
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
    /// The acts that strike others: removals, and leaves (their author's own later acts).
    pub strikes: Vec<bool>,
    /// Who made each act.
    pub author: Vec<Thing>,
    /// The words of lists: asked for where their lowering stands, they rest on no grant of their own.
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
    /// Removals fallen for taking their own ground.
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
    fn rests(&self, l: &[usize], of: &[usize], all: &dyn Fn(usize) -> bool, fixed: &[Option<bool>], how: Judging) -> bool {
        let mut f = fixed.to_vec();
        for &r in of {
            f[r] = Some(true);
        }
        let on = self.settle_from(f, &|_| false, &|_| false, how).stands;
        let (mut near, mut up) = (l.to_vec(), l.to_vec());
        let mut k = 0;
        while let Some(&a) = up.get(k) {
            k += 1;
            for w in self.needs[a].iter().flatten() {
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

    pub fn settle(&self, trust: &dyn Fn(usize) -> bool, how: Judging) -> Settled {
        self.choose(trust, &|_| false, how)
    }

    /// `settle`, and where a loop would be an open fork the takings `picks` holds in it stand, whatever strikes them.
    pub fn choose(&self, trust: &dyn Fn(usize) -> bool, picks: &dyn Fn(usize) -> bool, how: Judging) -> Settled {
        self.settle_from(vec![None; self.needs.len()], trust, picks, how)
    }

    fn settle_from(&self, mut fixed: Vec<Option<bool>>, trust: &dyn Fn(usize) -> bool, picks: &dyn Fn(usize) -> bool, how: Judging) -> Settled {
        let n = self.needs.len();
        let (mut void, mut decided, mut reads) = (vec![], vec![], 0);
        let trusted = |r: usize| self.strikes[r] && how != Judging::Untrusted && trust(r);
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
                if strikes.is_empty() && how.spec() {
                    // nobody could choose in it: each stands just where it falls
                    l.iter().filter(|x| !self.words.contains(x)).for_each(|&x| fixed[x] = Some(false));
                    moved = true;
                    continue;
                }
                // taken by its own strike alone
                let mut taken: Vec<usize> = strikes.iter().copied().filter(|&r| how != Judging::SelfForks && !self.stands(&|x| low[x] || x == r, &fixed)[r]).collect();
                let of: Vec<usize> = strikes.iter().copied().filter(|&r| trusted(r)).collect();
                let mut stand = match how {
                    _ if !taken.is_empty() || of.is_empty() => vec![],
                    // (the variants beside `Spec` are of before trust had to defend itself)
                    _ if !matches!(how, Judging::Spec | Judging::IdleLeaves | Judging::Shown | Judging::WordsLast) => of,
                    _ if self.rests(l, &of, &trusted, &fixed, how) => of,
                    _ => self.defends(&of, &low, &grounds(&low), &fixed),
                };
                if taken.is_empty() && stand.is_empty() && how.spec() && how != Judging::Shown {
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
                // taken back by its author: were it to stand, another act of its author's would
                // too, and take its ground
                if taken.is_empty() && how == Judging::Yields {
                    taken = strikes.iter().copied().filter(|&r| {
                        let mine: Vec<usize> = strikes.iter().copied().filter(|&x| x != r && self.author[x] == self.author[r]).collect();
                        if mine.is_empty() {
                            return false;
                        }
                        let mut f = fixed.clone();
                        f[r] = Some(true);
                        let then = self.known(&f, &mut reads).low;
                        !self.stands(&|x| low[x] || (then[x] && mine.contains(&x)), &fixed)[r]
                    }).collect();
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
    fn given_that(&self, s: &Settled, on: &[usize], taken: bool) -> Option<Part> {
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
                        if !from.contains(&g) {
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

/// The grant-class parts a node holds and the case their acts make.
pub struct Built {
    pub ids: Vec<Id>,
    /// Per part, its act.
    pub act: Vec<usize>,
    /// Per part, what it takes (the act itself where it gives nothing).
    pub word: Vec<usize>,
    pub case: Case,
    pub words: Words,
}

/// The words held (spec/validity.md §1.7), each by who gives it (a lowering with a list, or a vouch), the part it is for and
/// the role that needs. A vouch's words for content are one, named by itself.
#[derive(Clone, Default)]
pub struct Words {
    at: BTreeMap<(Id, Id, Role), usize>,
   vouches: Vec<Id>,
}

impl Words {
    /// The words by which lowering `r` does not strike `x`, which needs `role`. None: its list names content `x`.
    fn against(&self, w: &World, r: Id, x: Id, role: Role) -> Option<Vec<usize>> {
        let lasts = !w.grant_class(x) && !matches!(w.commits[x].kind, Kind::Purge { .. });
        if lasts && w.in_frontier(r, x) {
            return None;
        }
        let vouches = matches!(w.commits[x].kind, Kind::Cover { .. } | Kind::Vouch { .. });
        let by = self.vouches.iter().filter(|_| !vouches).filter(|&&v| speaks(w, v, r, x)).map(|&v| self.at[&(v, if lasts { v } else { x }, role)]);
        Some(self.at.get(&(r, x, role)).copied().into_iter().chain(by).collect())
    }
    /// Whether one of them stands, `on` saying which do.
    fn said(&self, w: &World, on: &dyn Fn(usize) -> bool, r: Id, x: Id, role: Role) -> bool {
        self.against(w, r, x, role).is_none_or(|v| v.into_iter().any(on))
    }
}

/// Whether vouch `v` names `x` against lowering `r`, for its own thing.
fn speaks(w: &World, v: Id, r: Id, x: Id) -> bool {
    matches!(&w.commits[v].kind, Kind::Vouch { removal, list } if w.cid(*removal) == w.cid(r) && list.iter().any(|&c| w.names(c, x))) && w.commits[v].on == w.commits[x].on && w.pos(v) > w.key(r)
}

/// Some of the sides: what stands on every one of them, what may on one, and takings one of which stands (none: not known).
struct Part {
    low: Vec<bool>,
    high: Vec<bool>,
    one: Vec<usize>,
}

/// What stands on every side, and what may on one.
pub struct Sides {
    b: Built,
    /// Per grant that surely was given, that undecided takings are on and that others rest on, the sides where one of them stands, and the others.
    /// First, all sides at once.
    parts: Vec<Vec<Part>>,
}

impl Sides {
    fn of(w: &World, rules: &Rules, held: &Set) -> Sides {
        let (b, s) = settled(w, rules, &View { held: held.clone(), trust: Set::new() });
        let mut on: BTreeMap<Grant, Vec<usize>> = BTreeMap::new();
        for (k, &i) in b.ids.iter().enumerate().filter(|(k, &i)| takes(w, i) && s.open[b.word[*k]]) {
            on.entry(w.sets(i).or(w.closes(i).map(|g| (g, g))).unwrap()).or_default().push(b.word[k]);
        }
        // (what nobody undecided took by moves no other's: a removed admin may take from everybody)
        let used: BTreeSet<Grant> = b.ids.iter().enumerate().filter(|(k, &i)| takes(w, i) && s.open[b.word[*k]]).flat_map(|(_, &i)| w.rests(i).iter().flat_map(|&e| [e, (e.0, e.0)])).collect();
        let sure = |e: Grant| w.is_record(e) || e.0 == e.1 || b.ids.iter().enumerate().any(|(k, &i)| w.sets(i) == Some(e) && gives(w, i) && s.stands[b.act[k]]);
        let all = vec![Part { low: s.stands.clone(), high: (0..s.open.len()).map(|a| s.stands[a] || s.open[a]).collect(), one: vec![] }];
        let parts: Vec<Vec<Part>> = on.iter().filter(|x| sure(*x.0) && used.contains(x.0)).map(|x| [true, false].into_iter().filter_map(|t| b.case.given_that(&s, x.1, t)).collect()).collect();
        Sides { parts: std::iter::once(all).chain(parts).collect(), b }
    }
    fn at(&self, x: Id) -> usize {
        self.b.ids.iter().position(|&i| i == x).unwrap()
    }
    /// What holds on some side as far as this tells: of each grant, on those where it was taken or on those where not.
    /// `ask` is told how to read the acts.
    fn may(&self, w: &World, ask: &dyn Fn(&Acts) -> Set) -> Set {
        let of = |k: &Part| ask(&Acts { w, ids: &self.b.ids, gives: &|x| k.high[self.b.act[self.at(x)]], takes: &|x| k.low[self.b.word[self.at(x)]], said: &|r, x| self.b.words.said(w, &|a| k.high[a], r, x, Role::Write), one: &|x| k.one.contains(&self.b.word[self.at(x)]) });
        self.parts.iter().map(|p| p.iter().map(of).reduce(|a, b| a.union(&b).copied().collect()).unwrap_or_default()).reduce(|a, b| a.intersection(&b).copied().collect()).unwrap()
    }
    /// What holds on every side.
    fn surely(&self, w: &World, ask: &dyn Fn(&Acts) -> Set) -> Set {
        let k = &self.parts[0][0];
        ask(&Acts { w, ids: &self.b.ids, gives: &|x| k.low[self.b.act[self.at(x)]], takes: &|x| k.high[self.b.word[self.at(x)]], said: &|r, x| self.b.words.said(w, &|a| k.low[a], r, x, Role::Write), one: &|_| false })
    }
}

/// Whether every grant of `path` gives `r` at `pos` surely, and whether they all may on some side, trusting nothing.
pub fn some_side(w: &World, s: &Sides, path: &[Grant], pos: Key, r: Role) -> (bool, bool) {
    let along = |a: &Acts| if path.iter().all(|&e| a.has(e, pos, r, false, &|_| false)) { Set::from([0]) } else { Set::new() };
    (!s.surely(w, &along).is_empty(), !s.may(w, &along).is_empty())
}

/// The sides of what `held` holds.
pub fn sides_of(w: &World, rules: &Rules, held: &Set) -> Sides {
    Sides::of(w, rules, held)
}

/// A removal, a leave or a close: what can strike an act.
pub fn takes(w: &World, i: Id) -> bool {
    !only_gives(w, i) && (w.lowers(i).is_some() || w.closes(i).is_some())
}

/// A grant write of a role below admin in a commit with no list: it takes nothing.
fn only_gives(w: &World, i: Id) -> bool {
    w.unlisted.contains(&i) && w.lowers(i).is_some() && !w.leave(i)
}

/// What a write leaves its grant.
fn leaves_at(w: &World, r: Id) -> (Role, Role) {
    match &w.commits[r].kind {
        Kind::Grant { role, may_grant, .. } => {
            (*role, grantable(*role, *may_grant))
        }
        _ => (Role::None, Role::None),
    }
}

/// The commits of `held` that could have applied (spec/validity.md §1.9): each hop of their path was given what they
/// need by some write before them that could have.
pub fn could(w: &World, held: &Set) -> Set {
    use Role::{Admin, None as Gone};
    // per grant, the (role, what it lets grant) of its writes so far
    let mut gives: BTreeMap<Grant, Vec<(Role, Role)>> = BTreeMap::new();
    let mut out = Set::new();
    for i in order(w, held) {
        let c = &w.commits[i];
        let had = |e: Grant| w.is_record(e).then_some((Admin, Admin)).into_iter().chain(gives.get(&e).into_iter().flatten().copied()).collect::<Vec<_>>();
        let hops = w.rests(i);
        // (a thing holds nothing before a making of it that could have applied)
        let made = |e: Grant| w.made(e.0, w.key(i), out.iter().copied());
        let all = |ok: &dyn Fn((Role, Role)) -> bool| hops.iter().all(|&e| made(e) && had(e).into_iter().any(ok));
        let e = w.sets(i);
        let value = match &c.kind {
            Kind::Grant { role, may_grant, .. } => (*role, grantable(*role, *may_grant)),
            _ => (Gone, Gone),
        };
        let mut ok = w.well(i)
            && (all(&|(r, _)| r == Admin) || flag_grant(w, i).is_some_and(|r| all(&|(_, g)| g >= r) && true));
        if w.leave(i) {
            ok &= made(e.unwrap()) && had(e.unwrap()).into_iter().any(|(r, g)| r > value.0 || g > value.1);
        }
        if ok {
            out.insert(i);
            if let Some(e) = e.filter(|_| value.0 > Gone) {
                gives.entry(e).or_default().push(value);
            }
        }
    }
    out
}

pub fn case_of(w: &World, rules: &Rules, v: &View) -> Built {
    let mut ids = order(w, &v.held);
    ids.retain(|&i| w.well(i));
    let how = rules.judging;
    let could = could(w, &v.held);
    if how.spec() {
        // what could not have applied is as never received (spec/validity.md §1.8)
        ids.retain(|i| could.contains(i));
    }
    let spoken: Vec<Id> = v.held.iter().copied().filter(|&i| how.spec() && w.well(i)).collect();
    let mut words = Words { vouches: spoken.iter().copied().filter(|&i| matches!(w.commits[i].kind, Kind::Vouch { .. })).collect(), ..Words::default() };
    let mut names: Vec<(Id, Thing, Id)> = vec![];
    let act: Vec<usize> = ids.iter().map(|&i| {
        let apart = if how == Judging::Whole { 0 } else { i };
        let k = (w.cid(i), w.commits[i].on, apart);
        names.iter().position(|x| *x == k).unwrap_or_else(|| { names.push(k); names.len() - 1 })
    }).collect();
    // a write that both gives and takes is two atoms: what it gives, which below admin a flag is enough
    // for, and what it takes, an admin's word, which is what trust is in
    let flagged = |i: Id| flag_grant(w, i).is_some_and(|r| r < Role::Admin);
    let two = |i: Id| flagged(i) || (takes(w, i) && matches!(w.commits[i].kind, Kind::Grant { role, .. } if role > Role::None));
    let mut twin = BTreeMap::new();
    for (k, &i) in ids.iter().enumerate() {
        if two(i) {
            let next = names.len() + twin.len();
            twin.entry(act[k]).or_insert(next);
        }
    }
    let word: Vec<usize> = ids.iter().zip(&act).map(|(&i, a)| if two(i) { twin[a] } else { *a }).collect();
    let mut n = names.len() + twin.len();
    let removal = |i: Id| w.lowers(i).is_some() && !w.leave(i) && !only_gives(w, i);
    let mut word_of = |c: Id, x: Id, role: Role| {
        words.at.entry((c, x, role)).or_insert_with(|| { n += 1; n - 1 });
    };
    for &x in &spoken {
        let roles: &[Role] = if w.grant_class(x) { &[Role::Admin] } else if matches!(w.commits[x].kind, Kind::Purge { .. }) { &[Role::Admin, Role::Write] } else { &[] };
        for &role in roles {
            ids.iter().copied().filter(|&r| removal(r) && w.in_frontier(r, x)).for_each(|r| word_of(r, x, role));
            spoken.iter().copied().filter(|&v| v != x && matches!(&w.commits[v].kind, Kind::Vouch { removal, .. } if speaks(w, v, *removal, x))).for_each(|v| word_of(v, x, role));
        }
        if matches!(w.commits[x].kind, Kind::Vouch { .. }) {
            word_of(x, x, Role::Write);
        }
    }
    let lists: BTreeSet<usize> = words.at.iter().filter(|x| w.grant_class(x.0.0)).map(|x| *x.1).collect();
    // the ways act `i` has grant `e`; those of a word of `i`'s for `of`, which needs a role
    let ways = |i: Id, e: Grant, key: Key, flag: bool, of: Option<(Id, Role)>| -> Vec<Way> {
        let list = of.is_some() && w.grant_class(i);
        let n = of.map_or_else(|| need(w, i, e, flag), |x| Need::Role(x.1));
        let leaves = w.leave(i) && w.sets(i) == Some(e);
        let met = |r: Id| { let (a, g) = leaves_at(w, r); n.met(a, g) };
        let cut = |g: Option<Id>, r: Id| -> bool {
            if w.closes(r) == Some(e.0) && rules.close != Close::Off {
                return w.commits[r].ts < key.0 && !(rules.close == Close::NotFinal && g.is_some_and(|g| w.key(g) > w.key(r)));
            }
            if w.sets(r) != Some(e) || only_gives(w, r) || w.cid(r) == w.cid(i) || Some(r) == g || g.is_some_and(|g| w.key(r) <= w.key(g)) {
                return false;
            }
            if w.key(r) < key {
                return !met(r);
            }
            // a leave asks after nothing before it; what is no removal took nothing then
            // (what a list names is answered by its word)
            let asked = leaves && how != Judging::LeavesByNeed;
            removal(r) && (asked || !met(r)) && (how.spec() || !w.in_frontier(r, i))
        };
        if rules.close != Close::Off && w.expires.get(&e.0).is_some_and(|&x| key.0 >= x) {
            return vec![];
        }
        // a thing holds nothing before its making
        if !w.made(e.0, key, ids.iter().copied().filter(|i| could.contains(i))) {
            return vec![];
        }
        let from = |g: Option<Id>| {
            let asked = |r: Id| if !how.spec() || w.key(r) < key { Some(vec![]) } else { let (x, role) = of.unwrap_or((i, Role::Admin)); words.against(w, r, x, role) };
            // (a list speaks where its lowering stands: what strikes that asks after no word of it)
            let moot = |r: Id| list && (w.key(r) < key || words.against(w, r, i, Role::Admin).unwrap_or_default().is_empty());
            let with = |r: Id| if list { words.against(w, r, i, Role::Admin).unwrap_or_default() } else { vec![] };
            let mut cuts: Vec<Cut> = ids.iter().enumerate().filter(|(_, &r)| cut(g, r) && !moot(r)).filter_map(|(k, &r)| Some(Cut { by: word[k], but: asked(r)?, with: with(r) })).collect();
            cuts.dedup();
            Way { by: g.map(|g| act[ids.iter().position(|&x| x == g).unwrap()]), cuts }
        };
        let gives = |g: &Id| w.sets(*g) == Some(e) && !w.leave(*g) && w.key(*g) < key && (w.cid(*g), w.commits[*g].on) != (w.cid(i), w.commits[i].on) && met(*g) && (leaves || w.commits[*g].ts <= key.0);
        if list {
            return vec![from(None)];
        }
        (w.is_record(e) && n.met(Role::Admin, Role::Admin)).then(|| from(None)).into_iter().chain(ids.iter().copied().filter(gives).map(|g| from(Some(g)))).collect()
    };
    let mut case = Case { needs: vec![vec![]; n], strikes: vec![false; n], author: vec![0; n], lists, words: words.at.values().copied().collect() };
    for (k, &i) in ids.iter().enumerate() {
        let common = |out: &mut Vec<Vec<Way>>| {
            if how == Judging::IdleLeaves && w.leave(i) {
                let cuts = ids.iter().enumerate().filter(|(_, &r)| w.sets(r) == w.sets(i) && removal(r) && w.key(r) > w.key(i) && w.cid(r) != w.cid(i) && !w.in_frontier(r, i)).map(|(k, _)| Cut::of(word[k])).collect();
                out.push(vec![Way { by: None, cuts }]);
            } else if w.leave(i) && !w.rests(i).contains(&w.sets(i).unwrap()) {
                out.push(ways(i, w.sets(i).unwrap(), w.key(i), false, None));
            }
        };
        for (atom, flag) in [(act[k], flagged(i))].into_iter().chain(twin.get(&act[k]).map(|&t| (t, false))) {
            case.needs[atom].extend(w.rests(i).iter().map(|&e| ways(i, e, w.key(i), flag, None)));
            common(&mut case.needs[atom]);
            if how == Judging::MakingStands {
                for &e in w.rests(i) {
                    let made: Vec<Way> = ids.iter().enumerate().filter(|(_, &m)| matches!(w.commits[m].kind, Kind::Make) && w.commits[m].on == e.0 && w.key(m) < w.key(i)).map(|(k, _)| Way { by: Some(act[k]), cuts: vec![] }).collect();
                    if !made.is_empty() {
                        case.needs[atom].push(made);
                    }
                }
            }
            case.author[atom] = w.commits[i].author;
        }
        case.strikes[word[k]] |= takes(w, i);
    }
    for (&(c, x, role), &a) in &words.at {
        let of = Some((x, role));
        if how == Judging::WordsLast {
            continue;
        }
        case.needs[a] = w.rests(c).iter().map(|&e| ways(c, e, if w.grant_class(c) { w.key(c) } else { w.pos(c) }, false, of)).collect();
        case.author[a] = w.commits[c].author;
    }
    if how.if_none() {
        // it has a grant where a write giving it one stands and nothing standing took that since
        for (k, &i) in ids.iter().enumerate().filter(|(_, &i)| flagged(i)) {
            let probe = |g: Option<Id>| {
                let at = w.commits[i].ts;
                let after = |r: Id| (w.closes(r) == w.sets(i).map(|e| e.0) && w.commits[r].ts < at) || w.sets(r) == w.sets(i) && !only_gives(w, r) && w.key(r) < w.key(i) && g.is_none_or(|g| w.key(g) < w.key(r)) && leaves_at(w, r).0 == Role::None;
                Way { by: g.map(|g| act[ids.iter().position(|&x| x == g).unwrap()]), cuts: ids.iter().enumerate().filter(|(_, &r)| after(r)).map(|(k, _)| Cut::of(word[k])).collect() }
            };
            let e = w.sets(i).unwrap();
            // (what a thing not made yet, or closed, holds gives nothing)
            let holds = w.made(e.0, w.key(i), ids.iter().copied()) && !w.expires.get(&e.0).is_some_and(|&x| w.commits[i].ts >= x);
            let gives: Vec<Way> = (holds && w.is_record(e)).then(|| probe(None)).into_iter().chain(ids.iter().copied().filter(|&g| holds && w.sets(g) == Some(e) && !w.leave(g) && w.key(g) < w.key(i) && w.cid(g) != w.cid(i) && leaves_at(w, g).0 > Role::None).map(|g| probe(Some(g)))).collect();
            case.needs.push(vec![gives]);
            case.strikes.push(false);
            case.author.push(0);
            let has = case.needs.len() - 1;
            // (an admin's own word asks after none)
            let free = case.needs.len();
            case.needs.push(vec![vec![Way { by: None, cuts: vec![Cut::of(has)] }, Way { by: Some(word[k]), cuts: vec![] }]]);
            case.strikes.push(false);
            case.author.push(0);
            case.needs[act[k]].push(vec![Way { by: Some(free), cuts: vec![] }]);
        }
    }
    Built { ids, act, word, case, words }
}

pub fn settled(w: &World, rules: &Rules, v: &View) -> (Built, Settled) {
    let b = case_of(w, rules, v);
    let trusted: BTreeSet<usize> = b.ids.iter().zip(&b.word).filter(|(i, _)| v.trust.contains(i)).map(|x| *x.1).collect();
    let s = b.case.settle(&|k| trusted.contains(&k), rules.judging);
    (b, s)
}

/// The reading as a pass that applies what stands, for the rules that read one.
/// What stands in `v`.
pub fn standing(w: &World, rules: &Rules, v: &View) -> Standing {
    let (b, s) = settled(w, rules, v);
    let of = |x: &[usize]| b.ids.iter().zip(x).filter(|(_, &k)| s.stands[k]).map(|x| *x.0).collect::<Set>();
    let (act, word) = (of(&b.act), of(&b.word));
    let mut st = Standing {
        gives: act.iter().copied().filter(|&i| gives(w, i)).map(|i| (i, w.key(i))).collect(),
        takes: word.iter().copied().filter(|&i| takes(w, i)).collect(),
        applied: act.union(&word).copied().collect(),
        word,
        ids: b.ids.clone(),
        said: b.words.at.values().copied().filter(|&a| s.stands[a]).collect(),
        words: b.words.clone(),
        records: w.record_hops(),
        ..Standing::default()
    };
    let on: BTreeSet<Grant> = b.ids.iter().filter_map(|&i| w.sets(i)).chain(st.records.iter().copied()).collect();
    st.on = on.iter().map(|&e| (e, b.ids.iter().copied().filter(|&i| w.sets(i) == Some(e) || w.closes(i) == Some(e.0) || w.makes(i) == Some(e.0)).collect())).collect();
    st.finals = on.into_iter().map(|e| (e, st.role(w, e, (u32::MAX, 0, 0)))).collect();
    st
}

struct Acts<'a> {
    w: &'a World,
    ids: &'a [Id],
    gives: &'a dyn Fn(Id) -> bool,
    takes: &'a dyn Fn(Id) -> bool,
    /// Whether a word for content the second names keeps it from the first.
    said: &'a dyn Fn(Id, Id) -> bool,
    /// Removals of which one stands, whichever: they strike what they all would. (None: not so.)
    one: &'a dyn Fn(Id) -> bool,
}

impl Acts<'_> {
    /// Whether grant `e` gives `r` to a part at `pos`:
    /// a standing write before it gives `r`, or it is a record grant, and nothing standing takes it below
    /// since. What is ordered after the part takes where it is a removal, `answered` saying which do not.
    fn has(&self, e: Grant, pos: Key, r: Role, later: bool, answered: &dyn Fn(Id) -> bool) -> bool {
        let w = self.w;
        let value = |x: Id| match &w.commits[x].kind {
            Kind::Grant { role, .. } => *role,
            _ => Role::None,
        };
        if !w.made(e.0, pos, self.ids.iter().copied()) {
            return false;
        }
        let on = |x: &Id| w.sets(*x) == Some(e);
        if w.expires.get(&e.0).is_some_and(|&x| pos.0 >= x) {
            return false;
        }
        let one = self.ids.iter().any(|&x| (self.one)(x));
        let free = |g: Option<Id>| {
            let cut = |x: Id| {
                let after = w.key(x) > pos;
                (w.closes(x) == Some(e.0) && w.commits[x].ts < pos.0)
                    || on(&x) && takes(w, x) && Some(x) != g && w.key(x) != pos && g.is_none_or(|g| w.key(g) < w.key(x)) && value(x) < r && !(after && (!later || w.leave(x) || w.lowers(x).is_none())) && !(later && answered(x))
            };
            !self.ids.iter().any(|&x| cut(x) && (self.takes)(x)) && !(one && self.ids.iter().all(|&x| !(self.one)(x) || cut(x)))
        };
        (w.is_record(e) && free(None)) || self.ids.iter().any(|&g| on(&g) && (self.gives)(g) && gives(w, g) && w.key(g) < pos && value(g) >= r && free(Some(g)))
    }

    /// Whether a content part at `pos` along `hops` has role `r`, `names` saying against which removals a word for it stands.
    fn upheld(&self, hops: &[Grant], pos: Key, r: Role, names: &dyn Fn(Id) -> bool) -> bool {
        let w = self.w;
        let named = |x: Id| w.key(x) > pos && names(x);
        hops.iter().all(|&e| {
            self.has(e, pos, r, true, &named)
        })
    }
}

/// Whether end `i` stands for the keys that rest on it (spec/commits.md §2 Basis): it does, or it is a leave that
/// falls only for finding nothing to leave.
pub fn end_stands(w: &World, rules: &Rules, v: &View, i: Id) -> bool {
    let st = &standing(w, rules, v);
    let named = |r: Id| w.key(r) > w.key(i) && said(w, st, r, i, Role::Admin);
    // (what gives nothing has an idle act here besides, which is no word)
    let bare = w.leave(i) || matches!(w.commits[i].kind, Kind::Grant { role, .. } if role == Role::None);
    st.applied.contains(&i) && (!bare || st.takes.contains(&i))
        || (w.leave(i)
            && upheld(w, st, w.rests(i), w.key(i), Role::Admin, &named)
            && !st.takes.iter().any(|&r| w.sets(r) == w.sets(i) && w.lowers(r).is_some() && !w.leave(r) && w.key(r) > w.key(i) && !said(w, st, r, i, Role::Admin)))
}

/// Whether grant write `i` gives a role.
fn gives(w: &World, i: Id) -> bool {
    !w.leave(i) && matches!(w.commits[i].kind, Kind::Grant { role, .. } if role > Role::None)
}

/// What stands in a reading.
#[derive(Clone, Default)]
pub struct Standing {
    ids: Vec<Id>,
    /// The parts standing by what they give or by what they take, and those by the latter.
    pub applied: Set,
    pub word: Set,
    /// The words, and those that stand.
    words: Words,
    said: BTreeSet<usize>,
    gives: BTreeMap<Id, Key>,
    takes: Set,
    records: BTreeSet<Grant>,
    /// Per grant the parts on it, and those closing the thing that holds it.
    on: BTreeMap<Grant, Vec<Id>>,
    /// Per grant what it gives in the end.
    pub finals: BTreeMap<Grant, Role>,
}

impl Standing {
    /// The role grant `e` gives at `pos`.
    pub fn role(&self, w: &World, e: Grant, pos: Key) -> Role {
        // (a grant nothing is on: its thing may be closed still)
        let ids = self.on.get(&e).unwrap_or(&self.ids);
        let acts = Acts { w, ids, gives: &|x| self.gives.contains_key(&x), takes: &|x| self.takes.contains(&x), said: &|_, _| false, one: &|_| false };
        [Role::Admin, Role::Write, Role::Read].into_iter().find(|&r| acts.has(e, pos, r, false, &|_| false)).unwrap_or(Role::None)
    }
}

/// `Acts::upheld` of what stands.
pub(super) fn upheld(w: &World, a: &Standing, hops: &[Grant], pos: Key, r: Role, names: &dyn Fn(Id) -> bool) -> bool {
    Acts { w, ids: &a.ids, gives: &|x| a.gives.contains_key(&x), takes: &|x| a.takes.contains(&x), said: &|_, _| false, one: &|_| false }.upheld(hops, pos, r, names)
}

/// Whether a word stands by which lowering `r` does not strike `x`, needing `role`.
pub(super) fn said(w: &World, st: &Standing, r: Id, x: Id, role: Role) -> bool {
    st.words.said(w, &|k| st.said.contains(&k), r, x, role)
}

/// Plain content and vouches judged by the same sentence as acts, needing write: what stands, and what may on
/// some side of an open fork.
pub fn content_of(w: &World, rules: &Rules, v: &View) -> (Set, Set) {
    let all = |acts: &Acts| -> Set {
        v.held.iter().copied().filter(|&x| w.well(x) && matches!(w.commits[x].kind, Kind::Content | Kind::Vouch { .. })).filter(|&x| {
            let pos = w.pos(x);
            let names = |r: Id| (acts.said)(r, x);
            let hops = w.rests(x);
            acts.upheld(hops, pos, Role::Write, &names)
        }).collect()
    };
    if !v.trust.is_empty() {
        // a node's own reading: an undecided act is read as helps, and as hinders
        let (b, s) = settled(w, rules, v);
        let part = Part { low: s.stands.clone(), high: (0..s.open.len()).map(|a| s.stands[a] || s.open[a]).collect(), one: vec![] };
        let s = Sides { b, parts: vec![vec![part]] };
        return (s.surely(w, &all), s.may(w, &all));
    }
    let s = Sides::of(w, rules, &v.held);
    (s.surely(w, &all), s.may(w, &all))
}

/// The open forks: each open loop's removals, leaves, ends and closes, any of which a user may
/// trust.
pub fn open_loops(w: &World, rules: &Rules, v: &View) -> Vec<Vec<Id>> {
    let (b, s) = settled(w, rules, v);
    s.loops.iter().map(|l| strikers(w, &b, |k| l.contains(&k))).collect()
}

fn strikers(w: &World, b: &Built, of: impl Fn(usize) -> bool) -> Vec<Id> {
    b.ids.iter().enumerate().filter(|(k, &i)| of(b.word[*k]) && takes(w, i)).map(|x| *x.1).collect()
}

/// What a node trusts once it has read `v`: the takings that stand. One that fell is trusted no more, or it would stand again in a later loop beside what took it
/// down; nor is one its own author took back by an act that stands.
pub fn stood(w: &World, rules: &Rules, v: &View) -> Set {
    let mut v = v.clone();
    loop {
        let (b, s) = settled(w, rules, &v);
        let trusted = |k: usize| b.ids.iter().zip(&b.word).any(|(i, &x)| x == k && v.trust.contains(i));
        let c = &b.case;
        let own = |k: usize, x: usize| x != k && s.stands[x] && c.strikes[x] && c.author[x] == c.author[k];
        let back = |k: usize| rules.judging == Judging::Yields && trusted(k) && s.stands[k] && !c.stands(&|x| own(k, x), &vec![None; c.needs.len()])[k];
        let taken: Set = strikers(w, &b, back).into_iter().collect();
        if taken.is_empty() {
            return strikers(w, &b, |k| s.stands[k]).into_iter().collect();
        }
        v.trust.retain(|i| !taken.contains(i));
    }
}

/// A user's choice of `r`: `v` with the trust it leaves, the takings that stand with it. In an open loop no trust is
/// withdrawn: one that took back an answer given before would ask that again, and the two questions could take turns
/// for ever. Else what trust had settled in its loop is asked again, and answered by `r`.
pub fn choose_loop(w: &World, rules: &Rules, v: &View, r: Id) -> View {
    let (b, s) = settled(w, rules, v);
    let at = b.word[b.ids.iter().position(|&i| i == r).unwrap()];
    let mut out = v.clone();
    let open = s.loops.iter().any(|l| l.contains(&at));
    for l in s.decided.iter().filter(|l| !open && l.contains(&at)) {
        for i in strikers(w, &b, |k| l.contains(&k)) {
            out.trust.remove(&i);
        }
    }
    let trust: BTreeSet<usize> = b.ids.iter().zip(&b.word).filter(|(i, _)| out.trust.contains(i)).map(|x| *x.1).collect();
    let s = b.case.choose(&|k| trust.contains(&k), &|k| k == at, rules.judging);
    out.trust = strikers(w, &b, |k| s.stands[k]).into_iter().collect();
    out
}

/// What a part's two acts are read as: what it gives and what it takes, each whether it stands and whether it is
/// undecided.
pub type Verdicts = BTreeMap<Id, [(bool, bool); 2]>;

pub fn verdicts(w: &World, rules: &Rules, v: &View) -> Verdicts {
    let (b, s) = settled(w, rules, v);
    b.ids.iter().enumerate().map(|(k, &i)| (i, [b.act[k], b.word[k]].map(|a| (s.stands[a], s.open[a])))).collect()
}

/// Whether part `i` is an end (spec/commits.md §2 Basis).
#[cfg(test)]
fn is_end(w: &World, i: Id) -> bool {
    (w.lowers(i).is_some() && !only_gives(w, i)) || w.leave(i) || w.closes(i).is_some()
}

/// The takings from grant `e` that would strike a removal resting on it, of those `may` leave out: `on` what stands of them in the writer's reading.
fn against(w: &World, e: Grant, on: &Verdicts, may: &Set) -> Set {
    let mut writes: Vec<Id> = on.keys().copied().filter(|&x| w.sets(x) == Some(e)).collect();
    writes.sort_by_key(|&x| w.key(x));
    let mut since = vec![];
    for x in writes {
        let (took, given) = (takes(w, x) && on[&x][1].0, gives(w, x) && on[&x][0].0);
        if given && matches!(w.commits[x].kind, Kind::Grant { role: Role::Admin, .. }) {
            since.clear();
        } else if took {
            since.push(w.cid(x));
        }
    }
    // and a close of its actor
    since.extend(on.iter().filter(|(x, a)| w.closes(**x) == Some(e.0) && a[1].0).map(|(x, _)| w.cid(*x)));
    since.into_iter().filter(|c| may.contains(c)).collect()
}

/// Which of the commits `all` a lowering resting on `hops` leaves out of its list, its writer reading `v`
/// (spec/validity.md §1.8).
pub fn left_out(w: &World, rules: &Rules, v: &View, hops: &[Grant], all: &Set) -> Set {
    let on = verdicts(w, rules, v);
    // (a part has an idle act here for each of the two it does not hold)
    let acts_there = |i: Id, x: &[(bool, bool); 2]| match &w.commits[i].kind {
        Kind::Grant { role, .. } if w.leave(i) || *role == Role::None => !(only_gives(w, i)) && (x[1].0 || x[1].1),
        _ => x.iter().any(|a| a.0 || a.1),
    };
    let fell = |c: Id| {
        let acts: Vec<Id> = w.part_ids(c).filter(|&i| w.grant_class(i) && !matches!(w.commits[i].kind, Kind::Make)).collect();
        !acts.is_empty() && acts.iter().all(|i| !on.get(i).is_some_and(|x| acts_there(*i, x)) && !(on.contains_key(i) && w.leave(*i) && end_stands(w, rules, v, *i)))
    };
    let mut out: Set = all.iter().copied().filter(|&c| fell(c)).collect();
    hops.iter().for_each(|&e| out.extend(against(w, e, &on, all)));
    out
}

/// Whether each of `new`, acts and vouches of `held`, falls where every other part is read as `on`.
pub fn falls_by(w: &World, rules: &Rules, held: &Set, on: &Verdicts, new: &Set) -> bool {
    let b = case_of(w, rules, &View { held: held.clone(), trust: Set::new() });
    let mut fixed = vec![None; b.case.needs.len()];
    for (k, &i) in b.ids.iter().enumerate().filter(|x| !new.contains(x.1)) {
        if let Some([gives, takes]) = on.get(&i) {
            fixed[b.word[k]] = Some(takes.0);
            fixed[b.act[k]] = Some(gives.0);
        }
    }
    let high = b.case.known(&fixed, &mut 0).high;
    b.none_of(new, &|a| high[a])
}

/// Whether `trust` alone takes each of `new` down.
pub fn taken_by(w: &World, rules: &Rules, held: &Set, trust: &Set, new: &Set) -> bool {
    let b = case_of(w, rules, &View { held: held.clone(), trust: Set::new() });
    let trusted: BTreeSet<usize> = b.ids.iter().zip(&b.word).filter(|(i, _)| trust.contains(i)).map(|x| *x.1).collect();
    let up = b.case.only(&|a| trusted.contains(&a));
    b.none_of(new, &|a| up[a])
}

impl Built {
    /// Whether `on` holds no act of the parts `new` and no word they give.
    fn none_of(&self, new: &Set, on: &dyn Fn(usize) -> bool) -> bool {
        !self.ids.iter().enumerate().any(|(k, i)| new.contains(i) && (on(self.act[k]) || on(self.word[k]))) && !self.words.at.iter().any(|(k, &a)| new.contains(&k.0) && on(a))
    }
}

/// The words that stand, each by who gives it and the part it is for.
pub fn words(w: &World, rules: &Rules, v: &View) -> BTreeSet<(Id, Id)> {
    let (b, s) = settled(w, rules, v);
    b.words.at.iter().filter(|x| s.stands[*x.1]).map(|x| (x.0.0, x.0.1)).collect()
}

/// The loops trust settled, each its takings, but one that reads alike with nothing trusted: it is over for everybody.
pub fn settled_loops(w: &World, rules: &Rules, v: &View) -> Vec<Vec<Id>> {
    let (b, s) = settled(w, rules, v);
    let open = b.case.settle(&|_| false, rules.judging);
    s.decided.iter().filter(|l| l.iter().any(|&a| (s.stands[a], s.open[a]) != (open.stands[a], open.open[a]))).map(|l| strikers(w, &b, |k| l.contains(&k))).collect()
}

/// The role each of `of`, a grant and a point, gives there.
pub fn roles_at(w: &World, rules: &Rules, v: &View, of: &[(Grant, Key)]) -> Vec<Role> {
    let st = standing(w, rules, v);
    of.iter().map(|&(e, k)| st.role(w, e, k)).collect()
}

pub mod worlds;

#[cfg(test)]
mod tests;
