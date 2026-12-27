//! Acts judged by their reasons (notes/studies/removal-judgement.md): a rule studied, not the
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
    /// The design: the walk.
    Walk,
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
    /// Control: trust in a write that ends or lowers a grant holds up what it gives, too.
    TrustGives,
    /// Control: an end put on a grant strikes nothing.
    EndsIdle,
    /// Control: a thing holds roles only while a making of it stands, not from one that could have
    /// applied.
    MakingStands,
    /// Control: a removal strikes no leave that still finds something to leave.
    LeavesByNeed,
    /// The rule as spec/validity.md §1 states it: `Loops`, a may-grant grant standing only where its actor
    /// has no grant (`IfNone`), a finalize needing write alone, a grant below admin with no list only giving
    /// (`World::unlisted`), and content judged by the same sentence (`upheld`).
    Spec,
    /// Control: `Spec`, and a leave stands also where there is nothing to leave.
    IdleLeaves,
    /// Control: `Spec`, and every trusted removal of a loop stands, whatever strikes it.
    Forced,
}

impl Judging {
    fn if_none(self) -> bool {
        self == Judging::IfNone || self.spec()
    }
    pub(super) fn spec(self) -> bool {
        matches!(self, Judging::Spec | Judging::IdleLeaves | Judging::Forced)
    }
}

/// One way a need is met: by a standing act (none: a record grant) while none of `cuts` stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    pub by: Option<usize>,
    pub cuts: Vec<usize>,
}

/// Acts by number; no act rests on itself through its sources alone. An act stands iff each of
/// its needs has a way.
#[derive(Clone, Debug, Default)]
pub struct Case {
    pub needs: Vec<Vec<Vec<Way>>>,
    /// The acts that strike others: removals, and leaves (their author's own later acts).
    pub strikes: Vec<bool>,
    /// Who made each act.
    pub author: Vec<Thing>,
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
                if !out[i] && fixed[i].unwrap_or_else(|| self.needs[i].iter().all(|n| n.iter().any(|w| w.by.is_none_or(|g| out[g]) && !w.cuts.iter().any(|&r| strike(r))))) {
                    out[i] = true;
                    moved = true;
                }
            }
            if !moved {
                return out;
            }
        }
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
                near.extend(&w.cuts);
                up.extend(w.by.filter(|g| !up.contains(g)));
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
        let asked: BTreeSet<usize> = self.needs.iter().flatten().flatten().flat_map(|w| w.cuts.iter().copied()).filter(|&x| !self.strikes[x]).collect();
        let up = self.stands(&trusted, &vec![None; n]);
        let grounds = |low: &[bool]| (0..n).map(|x| up[x] || low[x] || self.strikes[x] || asked.contains(&x)).collect::<Vec<bool>>();
        loop {
            let Known { low, high } = self.known(&fixed, &mut reads);
            let open: Vec<bool> = (0..n).map(|i| high[i] && !low[i]).collect();
            let loops = self.loops(&low, &high, &open);
            let mut moved = false;
            for l in &loops {
                let strikes: Vec<usize> = l.iter().copied().filter(|&r| self.strikes[r]).collect();
                // taken by its own strike alone
                let mut taken: Vec<usize> = strikes.iter().copied().filter(|&r| how != Judging::SelfForks && !self.stands(&|x| low[x] || x == r, &fixed)[r]).collect();
                let of: Vec<usize> = strikes.iter().copied().filter(|&r| trusted(r)).collect();
                let mut stand = match how {
                    _ if !taken.is_empty() || of.is_empty() => vec![],
                    // (the variants beside `Spec` are of before trust had to defend itself)
                    _ if !matches!(how, Judging::Spec | Judging::IdleLeaves) => of,
                    _ if self.rests(l, &of, &trusted, &fixed, how) => of,
                    _ => self.defends(&of, &low, &grounds(&low), &fixed),
                };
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

    /// The sides where some of the undecided takings `on`, all those on one grant, stands (`taken`), or those where none does:
    /// what surely stands on each of them, and what falls (spec/validity.md §5.3). None where there is no such side. A
    /// taking may stand by trust alone, whatever strikes it: only of two that strike each other does one surely fall.
    fn given_that(&self, s: &Settled, on: &[usize], taken: bool) -> Option<Part> {
        let n = self.needs.len();
        let (mut up, mut down) = (s.stands.clone(), (0..n).map(|a| !s.stands[a] && !s.open[a]).collect::<Vec<bool>>());
        let live = |w: &&Way| w.by.is_none_or(|g| s.stands[g] || s.open[g]) && !w.cuts.iter().any(|&c| s.stands[c]);
        let strikes = |x: usize, y: usize| self.needs[y].iter().any(|n| n.iter().filter(live).all(|w| w.cuts.contains(&x)));
        // one that strikes what it comes from may fall for that alone
        let own = |t: usize| {
            let (mut from, mut k) = (vec![t], 0);
            while let Some(&a) = from.get(k) {
                k += 1;
                for w in self.needs[a].iter().flatten().filter(live) {
                    if w.cuts.contains(&t) {
                        return true;
                    }
                    from.extend(w.by.filter(|g| !from.contains(g)));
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
                if !down[a] && !self.strikes[a] && (some.iter().any(|l| l.iter().all(|&x| strikes(x, a))) || self.needs[a].iter().any(|n| n.iter().all(|w| w.by.is_some_and(|g| down[g]) || w.cuts.iter().any(|&c| up[c])))) {
                    (down[a], moved) = (true, true);
                }
                if !up[a] && self.needs[a].iter().all(|n| n.iter().any(|w| w.by.is_none_or(|g| up[g]) && w.cuts.iter().all(|&c| down[c]))) && !(self.strikes[a] && own(a)) {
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
                if w.by.is_some_and(|g| !high[g]) || w.cuts.iter().any(|&r| low[r]) {
                    continue;
                }
                out.extend(w.by.into_iter().chain(w.cuts.iter().copied()).filter(|&x| open[x]));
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
        let of = |k: &Part| ask(&Acts { w, ids: &self.b.ids, gives: &|x| k.high[self.b.act[self.at(x)]], takes: &|x| k.low[self.b.word[self.at(x)]], answers: &|x| k.high[self.b.word[self.at(x)]], one: &|x| k.one.contains(&self.b.word[self.at(x)]) });
        self.parts.iter().map(|p| p.iter().map(of).reduce(|a, b| a.union(&b).copied().collect()).unwrap_or_default()).reduce(|a, b| a.intersection(&b).copied().collect()).unwrap()
    }
    /// What holds on every side.
    fn surely(&self, w: &World, ask: &dyn Fn(&Acts) -> Set) -> Set {
        let k = &self.parts[0][0];
        ask(&Acts { w, ids: &self.b.ids, gives: &|x| k.low[self.b.act[self.at(x)]], takes: &|x| k.high[self.b.word[self.at(x)]], answers: &|x| k.low[self.b.word[self.at(x)]], one: &|_| false })
    }
}

/// Whether every grant of `path` gives `r` at `pos` surely, and whether they all may on some side, trusting nothing.
pub fn some_side(w: &World, s: &Sides, path: &[Grant], pos: Key, r: Role) -> (bool, bool) {
    let along = |a: &Acts| if path.iter().all(|&e| a.has(e, pos, Some(pos.0), r, false, &|_| false)) { Set::from([0]) } else { Set::new() };
    (!s.surely(w, &along).is_empty(), !s.may(w, &along).is_empty())
}

/// The sides of what `held` holds.
pub fn sides_of(w: &World, rules: &Rules, held: &Set) -> Sides {
    Sides::of(w, rules, held)
}

/// A removal, a leave, a close, or a write putting an end: what can strike an act.
pub fn takes(w: &World, i: Id) -> bool {
    if only_gives(w, i) {
        return false;
    }
    let end = matches!(w.commits[i].kind, Kind::Grant { until: Some(_), finalize: false, .. });
    w.lowers(i).is_some() || end || w.closes(i).is_some()
}

/// A grant write of a role below admin in a commit with no list: it takes nothing.
fn only_gives(w: &World, i: Id) -> bool {
    w.unlisted.contains(&i) && w.lowers(i).is_some() && !w.leave(i)
}

/// What a write leaves its grant to an act dated `ts`: read at the later of the two dates, so a
/// write is what it was when made, and an end it carries counts once passed.
fn leaves_at(w: &World, r: Id, ts: u32) -> (Role, Role) {
    match &w.commits[r].kind {
        Kind::Grant { role, until, may_grant, .. } => {
            let a = alive((*role, *until), ts.max(w.commits[r].ts));
            (a, grantable(a, *may_grant))
        }
        _ => (Role::None, Role::None),
    }
}

pub fn case_of(w: &World, rules: &Rules, v: &View) -> Built {
    let mut ids = order(w, &v.held);
    ids.retain(|&i| w.well(i));
    // a signed act has its act's place on the grant it sets, and gives from its own date
    ids.sort_by_key(|&i| (w.key(w.act(i)), i));
    let how = rules.judging;
    let could = signed::could(w, &v.held, signed::Could::Rule);
    if how.spec() {
        // what could not have applied is as never received (spec/validity.md §1.8)
        ids.retain(|i| could.contains(i));
    }
    let place = |i: Id| w.key(w.act(i));
    let mut names: Vec<(Id, Thing, Id)> = vec![];
    let act: Vec<usize> = ids.iter().map(|&i| {
        let apart = if how == Judging::Whole { 0 } else { i };
        let k = (w.cid(i), w.commits[i].on, apart);
        names.iter().position(|x| *x == k).unwrap_or_else(|| { names.push(k); names.len() - 1 })
    }).collect();
    // a write that both gives and takes is two atoms: what it gives, which below admin a flag is enough
    // for, and what it takes, an admin's word, which is what trust is in
    let flagged = |i: Id| flag_grant(w, i).is_some_and(|r| r < Role::Admin);
    let two = |i: Id| flagged(i) || (how != Judging::TrustGives && takes(w, i) && matches!(w.commits[i].kind, Kind::Grant { role, .. } if role > Role::None));
    let mut twin = BTreeMap::new();
    for (k, &i) in ids.iter().enumerate() {
        if two(i) {
            let next = names.len() + twin.len();
            twin.entry(act[k]).or_insert(next);
        }
    }
    let word: Vec<usize> = ids.iter().zip(&act).map(|(&i, a)| if two(i) { twin[a] } else { *a }).collect();
    let n = names.len() + twin.len();
    let removal = |i: Id| w.lowers(i).is_some() && !w.leave(i) && !only_gives(w, i);
    let nothing = |i: Id| matches!(w.commits[i].kind, Kind::Grant { finalize: true, .. });
    // the ways act `i` (judged as commit `as_`, dated `key`) has grant `e`
    let ways = |i: Id, as_: Id, e: Grant, key: Key, flag: bool| -> Vec<Way> {
        let n = need(w, rules, as_, e, flag);
        let leaves = w.leave(i) && w.sets(i) == Some(e);
        let signed = w.commits[i].signed.as_ref();
        let own = signed.is_none() || as_ != i;
        let met = |r: Id| { let (a, g) = leaves_at(w, r, key.0); n.met(a, g) };
        let cut = |g: Option<Id>, r: Id| -> bool {
            if w.closes(r) == Some(e.0) && rules.close != Close::Off {
                return w.commits[r].ts < key.0 && !(rules.close == Close::NotFinal && g.is_some_and(|g| place(g) > place(r)));
            }
            if w.sets(r) != Some(e) || nothing(r) || only_gives(w, r) || w.cid(r) == w.cid(i) || Some(r) == g || w.act(r) == w.act(i) || g.is_some_and(|g| place(r) <= place(g)) {
                return false;
            }
            if how == Judging::EndsIdle && w.lowers(r).is_none() {
                return false;
            }
            let answered = signed.is_some() && own && answers_removal(w, rules, i, r);
            if place(r) < key {
                return !met(r) && !answered;
            }
            // a leave asks after nothing before it; what is no removal took nothing then
            let asked = leaves && how != Judging::LeavesByNeed && rules.leave_by_list;
            if !removal(r) || (!asked && met(r)) {
                return false;
            }
            match signed {
                None => !w.in_frontier(r, i),
                Some(s) if own => !w.in_frontier(r, s.of) && !answered,
                Some(s) => {
                    let (act, vouch) = (w.in_frontier(r, s.of), w.in_frontier(r, s.by));
                    !match rules.signed {
                        Some(signed::How::Planted) => vouch,
                        Some(signed::How::ActNamed) => act,
                        _ => act && vouch,
                    }
                }
            }
        };
        if rules.close != Close::Off && w.expires.get(&e.0).is_some_and(|&x| key.0 >= x) {
            return vec![];
        }
        // a thing holds nothing before its making
        if !w.made(e.0, key, ids.iter().copied().filter(|i| could.contains(i))) {
            return vec![];
        }
        let from = |g: Option<Id>| {
            let mut cuts: Vec<usize> = ids.iter().enumerate().filter(|(_, &r)| cut(g, r)).map(|(k, _)| word[k]).collect();
            cuts.dedup();
            Way { by: g.map(|g| act[ids.iter().position(|&x| x == g).unwrap()]), cuts }
        };
        let gives = |g: &Id| w.sets(*g) == Some(e) && !w.leave(*g) && !nothing(*g) && place(*g) < key && w.act(*g) != w.act(i) && (w.cid(*g), w.commits[*g].on) != (w.cid(i), w.commits[i].on) && met(*g) && (leaves || w.commits[*g].ts <= key.0);
        (w.is_record(e) && n.met(Role::Admin, Role::Admin)).then(|| from(None)).into_iter().chain(ids.iter().copied().filter(gives).map(|g| from(Some(g)))).collect()
    };
    let mut case = Case { needs: vec![vec![]; n], strikes: vec![false; n], author: vec![0; n] };
    for (k, &i) in ids.iter().enumerate() {
        let common = |out: &mut Vec<Vec<Way>>| {
            if let Some(s) = &w.commits[i].signed {
                out.extend(w.rests(s.of).iter().map(|&e| ways(i, s.of, e, place(i), false)));
            }
            if how == Judging::IdleLeaves && w.leave(i) {
                let cuts = ids.iter().enumerate().filter(|(_, &r)| w.sets(r) == w.sets(i) && removal(r) && w.key(r) > w.key(i) && w.cid(r) != w.cid(i) && !w.in_frontier(r, i)).map(|(k, _)| word[k]).collect();
                out.push(vec![Way { by: None, cuts }]);
            } else if w.leave(i) && !w.rests(i).contains(&w.sets(i).unwrap()) {
                out.push(ways(i, i, w.sets(i).unwrap(), w.key(i), false));
            }
            if rules.signed.is_some_and(|h| h != signed::How::Planted) {
                let cuts: Vec<usize> = ids.iter().enumerate().filter(|(_, &r)| removal(r) && r != i && place(i) < place(r) && w.act(r) != w.act(i) && withheld(w, r, i)).map(|(k, _)| word[k]).collect();
                if !cuts.is_empty() {
                    out.push(vec![Way { by: None, cuts }]);
                }
            }
        };
        for (atom, flag) in [(act[k], flagged(i))].into_iter().chain(twin.get(&act[k]).map(|&t| (t, false))) {
            case.needs[atom].extend(rest_of(w, rules, i).iter().map(|&e| ways(i, i, e, w.key(i), flag)));
            common(&mut case.needs[atom]);
            if how == Judging::MakingStands {
                for &e in rest_of(w, rules, i) {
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
    if how.if_none() {
        // it has a grant where a write giving it one stands and nothing standing took that since
        for (k, &i) in ids.iter().enumerate().filter(|(_, &i)| flagged(i)) {
            let probe = |g: Option<Id>| {
                let at = w.commits[i].ts;
                let after = |r: Id| (w.closes(r) == w.sets(i).map(|e| e.0) && w.commits[r].ts < at) || w.sets(r) == w.sets(i) && !nothing(r) && !only_gives(w, r) && w.key(r) < w.key(i) && g.is_none_or(|g| w.key(g) < w.key(r)) && leaves_at(w, r, at).0 == Role::None;
                Way { by: g.map(|g| act[ids.iter().position(|&x| x == g).unwrap()]), cuts: ids.iter().enumerate().filter(|(_, &r)| after(r)).map(|(k, _)| word[k]).collect() }
            };
            let e = w.sets(i).unwrap();
            // (what a thing not made yet, or closed, holds gives nothing)
            let holds = w.made(e.0, w.key(i), ids.iter().copied()) && !w.expires.get(&e.0).is_some_and(|&x| w.commits[i].ts >= x);
            let gives: Vec<Way> = (holds && w.is_record(e)).then(|| probe(None)).into_iter().chain(ids.iter().copied().filter(|&g| holds && w.sets(g) == Some(e) && !w.leave(g) && w.key(g) < w.key(i) && w.cid(g) != w.cid(i) && leaves_at(w, g, w.commits[i].ts).0 > Role::None).map(|g| probe(Some(g)))).collect();
            case.needs.push(vec![gives]);
            case.strikes.push(false);
            case.author.push(0);
            let has = case.needs.len() - 1;
            // (an admin's own word asks after none)
            let free = case.needs.len();
            case.needs.push(vec![vec![Way { by: None, cuts: vec![has] }, Way { by: Some(word[k]), cuts: vec![] }]]);
            case.strikes.push(false);
            case.author.push(0);
            case.needs[act[k]].push(vec![Way { by: Some(free), cuts: vec![] }]);
        }
    }
    Built { ids, act, word, case }
}

pub fn settled(w: &World, rules: &Rules, v: &View) -> (Built, Settled) {
    let b = case_of(w, rules, v);
    let trusted: BTreeSet<usize> = b.ids.iter().zip(&b.word).filter(|(i, _)| v.trust.contains(i)).map(|x| *x.1).collect();
    let s = b.case.settle(&|k| trusted.contains(&k), rules.judging);
    (b, s)
}

/// The reading as a pass that applies what stands, for the rules that read one.
pub(super) fn as_walk(w: &World, rules: &Rules, v: &View) -> Walk {
    let (b, s) = settled(w, rules, v);
    let mut p = Pass { records: w.record_hops(), close: rules.close, ..Pass::default() };
    if rules.close != Close::Off {
        p.closed = w.expires.iter().map(|(&t, &x)| (t, (x, (x, 0, 0)))).collect();
    }
    for &e in &p.records {
        p.state.insert(e, (Role::Admin, None));
        p.restored.insert(e, Role::Admin);
        p.rgrant.insert(e, Role::Admin);
    }
    let mut on: Vec<(Id, bool)> = b.ids.iter().enumerate().filter(|(k, _)| s.stands[b.act[*k]] || s.stands[b.word[*k]]).map(|(k, &i)| (i, s.stands[b.word[k]])).collect();
    // trusted to take, and giving nothing
    let spec = rules.judging.spec();
    if spec {
        let of = |x: &[usize]| b.ids.iter().zip(x).filter(|(_, &k)| s.stands[k]).map(|x| *x.0).collect::<Set>();
        let mut st = Standing { gives: of(&b.act).into_iter().filter(|&i| gives(w, i)).map(|i| (i, w.key(i))).collect(), takes: of(&b.word).into_iter().filter(|&i| takes(w, i)).collect(), ids: b.ids.clone(), ..Standing::default() };
        st.first = first_points(w, &st);
        st.records = p.records.clone();
        let on: BTreeSet<Grant> = b.ids.iter().filter_map(|&i| w.sets(i)).chain(p.records.iter().copied()).collect();
        st.on = on.iter().map(|&e| (e, b.ids.iter().copied().filter(|&i| w.sets(i) == Some(e) || w.closes(i) == Some(e.0) || w.makes(i) == Some(e.0)).collect())).collect();
        st.finals = on.into_iter().map(|e| (e, st.role(w, e, (u32::MAX, 0, 0), None))).collect();
        p.stand = Some(st);
    }
    // whether a grant may give a role just before a finalize, undecided acts read for it
    let at = |x: Id| b.ids.iter().position(|&i| i == x).unwrap();
    let may = |e: Grant, pos: Key, ts: u32| {
        let gives = |x: Id| s.stands[b.act[at(x)]] || s.open[b.act[at(x)]];
        Acts { w, ids: &b.ids, gives: &gives, takes: &|x| s.stands[b.word[at(x)]], answers: &|_| false, one: &|_| false }.has(e, pos, Some(ts), Role::Read, false, &|_| false)
    };
    let bare: Set = b.ids.iter().enumerate().filter(|(k, _)| !s.stands[b.act[*k]]).map(|x| *x.1).collect();
    // one that gives from a later date gives nothing past a later act on its grant
    let place = |i: Id| w.key(w.act(i));
    let past = |i: Id| on.iter().any(|&(x, _)| w.sets(x) == w.sets(i) && place(i) < place(x) && w.key(x) < w.key(i));
    let late: Set = on.iter().map(|x| x.0).filter(|&i| past(i)).collect();
    on.sort_by_key(|&(i, _)| w.key(i));
    for (i, word) in on {
        let c = &w.commits[i];
        if let Some(g) = w.closes(i).filter(|_| rules.close != Close::Off) {
            let at = (c.ts + 1, w.key(i));
            let x = p.closed.entry(g).or_insert(at);
            *x = (*x).min(at);
        }
        let Kind::Grant { role, until, may_grant, finalize, .. } = &c.kind else {
            p.applied.push(i);
            continue;
        };
        let (e, ts) = (w.sets(i).unwrap(), c.ts);
        let old = p.state.get(&e).copied().unwrap_or((Role::None, None));
        // one that only takes leaves no more than there was
        let less = spec && (bare.contains(&i) || w.leave(i));
        let role = if less { (*role).min(old.0) } else if bare.contains(&i) { Role::None } else { *role };
        let until = if less && role == Role::None { None } else if less { old.1.into_iter().chain(*until).min() } else { *until };
        let may_grant = *may_grant && (!less || p.flag.get(&e).copied().unwrap_or(false) || old.0 == Role::Admin);
        let (role, until, may_grant) = (&role, &until, &may_grant);
        if *finalize {
            // it says that a grant ended, and gives and strikes nothing
            let ended = if spec { !may(e, w.key(i), ts) } else { old.0 > Role::None && old.1.is_some_and(|u| u <= ts) };
            let old = if spec { (Role::Write, None) } else { old };
            let has = |h: Grant| if spec { role_at_ts(w, &p, h, w.key(i), ts) } else { p.at(h, ts) };
            if !ended || rest_of(w, rules, i).iter().any(|&h| has(h) < old.0.max(Role::Write)) {
                continue;
            }
        }
        p.applied.push(i);
        if late.contains(&i) {
            continue;
        }
        let leave = w.leave(i);
        let explicit = !leave && word && !finalize;
        let was = (p.at(e, ts), p.grantable_at(e, ts));
        let (restored, rgrant) = (p.restored.get(&e).copied().unwrap_or(Role::None).max(was.0), p.rgrant.get(&e).copied().unwrap_or(Role::None).max(was.1));
        let after = alive((*role, *until), ts);
        if !word {
            // by a flag: it takes nothing from what the grant gives already
            p.by_flag.insert(i);
            if after <= was.0 && grantable(after, *may_grant) <= was.1 {
                continue;
            }
        }
        let before = if explicit { restored } else { was.0 };
        p.state.insert(e, (*role, *until));
        p.flag.insert(e, *may_grant);
        if explicit {
            p.restored.insert(e, *role);
            p.rgrant.insert(e, grantable(*role, *may_grant));
        } else if !word {
            p.restored.insert(e, restored.max(*role));
            p.rgrant.insert(e, rgrant.max(grantable(*role, *may_grant)));
        }
        p.hist.entry(e).or_default().push((w.key(i), (*role, *until)));
        if after < before {
            p.lows.push(Low { id: i, explicit, grant: e, before, after });
        }
    }
    let ever = p.applied.iter().copied().collect();
    let voided = b.ids.iter().enumerate().filter(|(k, _)| s.void.contains(&b.word[*k])).map(|x| *x.1).collect();
    Walk { pass: p, dropped: Set::new(), self_taken: Set::new(), dropper: BTreeMap::new(), voided, ever, rounds: 0, passes: s.reads, walked: 0, checked: 0 }
}

/// What stands, by what is known (`sure`), or by what may be on some side: there an undecided act gives and does
/// not take, and with `sure` the other way round.
struct Acts<'a> {
    w: &'a World,
    ids: &'a [Id],
    gives: &'a dyn Fn(Id) -> bool,
    takes: &'a dyn Fn(Id) -> bool,
    /// The removals that stand where one helps content: it answers an earlier one.
    answers: &'a dyn Fn(Id) -> bool,
    /// Removals of which one stands, whichever: they strike what they all would. (None: not so.)
    one: &'a dyn Fn(Id) -> bool,
}

impl Acts<'_> {
    /// Whether grant `e` gives `r` to a part at `pos` stamped `ts` (none: read with every `until` as run out):
    /// a standing write before it gives `r`, or it is a record grant, and nothing standing takes it below
    /// since. What is ordered after the part takes where it is a removal, `answered` saying which do not.
    fn has(&self, e: Grant, pos: Key, ts: Option<u32>, r: Role, later: bool, answered: &dyn Fn(Id) -> bool) -> bool {
        let w = self.w;
        let value = |x: Id| match &w.commits[x].kind {
            Kind::Grant { role, until, .. } => ts.map_or(if until.is_some() { Role::None } else { *role }, |t| alive((*role, *until), t.max(w.commits[x].ts))),
            _ => Role::None,
        };
        if !w.made(e.0, pos, self.ids.iter().copied()) {
            return false;
        }
        let finalize = |x: Id| matches!(w.commits[x].kind, Kind::Grant { finalize: true, .. });
        let on = |x: &Id| w.sets(*x) == Some(e) && !finalize(*x);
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

    /// Whether a content part at `pos` stamped `ts` along `hops` has role `r`, `names` saying which removals'
    /// lists, or addenda against them, name it. A later removal that names it also answers for
    /// the earlier ones of its grant where that gave `r`, with no end, just before it.
    fn upheld(&self, hops: &[Grant], pos: Key, ts: u32, r: Role, names: &dyn Fn(Id) -> bool) -> bool {
        let w = self.w;
        let named = |x: Id| w.key(x) > pos && names(x);
        hops.iter().all(|&e| {
            let last = self.ids.iter().copied().filter(|&x| w.sets(x) == Some(e) && w.lowers(x).is_some() && !w.leave(x) && takes(w, x) && (self.answers)(x) && leaves_at(w, x, w.commits[x].ts).0 < r && named(x) && self.has(e, w.key(x), None, r, false, &|_| false)).map(|x| w.key(x)).max();
            self.has(e, pos, Some(ts), r, true, &|x| named(x) || last.is_some_and(|k| w.key(x) < k))
        })
    }
}

/// Whether end `i` stands for the keys that rest on it (spec/commits.md §2 Basis): it does, or it is a leave that
/// falls only for finding nothing to leave.
pub fn end_stands(w: &World, rules: &Rules, v: &View, i: Id) -> bool {
    let p = as_walk(w, rules, v).pass;
    let st = p.stand.as_ref().expect("a pass of this rule");
    let named = |r: Id| w.key(r) > w.key(i) && w.in_frontier(r, i);
    // (what gives nothing has an idle act here besides, which is no word)
    let bare = w.leave(i) || matches!(w.commits[i].kind, Kind::Grant { role, until, finalize: false, .. } if alive((role, until), w.commits[i].ts) == Role::None);
    p.applied.contains(&i) && (!bare || st.takes.contains(&i))
        || (w.leave(i)
            && upheld(w, &p, w.rests(i), w.key(i), w.commits[i].ts, Role::Admin, &named)
            && !st.takes.iter().any(|&r| w.sets(r) == w.sets(i) && w.lowers(r).is_some() && !w.leave(r) && w.key(r) > w.key(i) && !w.in_frontier(r, i)))
}

/// Whether grant write `i` gives a role.
fn gives(w: &World, i: Id) -> bool {
    !w.leave(i) && matches!(w.commits[i].kind, Kind::Grant { role, until, finalize: false, .. } if alive((role, until), w.commits[i].ts) > Role::None)
}

/// What stands in a reading.
#[derive(Clone, Default)]
pub(super) struct Standing {
    ids: Vec<Id>,
    gives: BTreeMap<Id, Key>,
    takes: Set,
    records: BTreeSet<Grant>,
    /// Per grant its standing givings, each its role and key.
    first: BTreeMap<Grant, Vec<(Role, Key)>>,
    /// Per grant the parts on it, and those closing the thing that holds it.
    on: BTreeMap<Grant, Vec<Id>>,
    /// Per grant what it gives in the end, every `until` counted as removed.
    pub finals: BTreeMap<Grant, Role>,
}

fn first_points(w: &World, st: &Standing) -> BTreeMap<Grant, Vec<(Role, Key)>> {
    let mut out: BTreeMap<Grant, Vec<(Role, Key)>> = BTreeMap::new();
    for (&i, &k) in &st.gives {
        if let Kind::Grant { role, .. } = &w.commits[i].kind {
            out.entry(w.sets(i).unwrap()).or_default().push((*role, k));
        }
    }
    out
}

impl Standing {
    /// The role grant `e` gives at `pos` to a part stamped `ts` (none: every `until` as removed).
    pub fn role(&self, w: &World, e: Grant, pos: Key, ts: Option<u32>) -> Role {
        // (a grant nothing is on: its thing may be closed still)
        let ids = self.on.get(&e).unwrap_or(&self.ids);
        let acts = Acts { w, ids, gives: &|x| self.gives.contains_key(&x), takes: &|x| self.takes.contains(&x), answers: &|_| false, one: &|_| false };
        [Role::Admin, Role::Write, Role::Read].into_iter().find(|&r| acts.has(e, pos, ts, r, false, &|_| false)).unwrap_or(Role::None)
    }
    /// The first point of grant `e` for role `r`.
    pub fn first(&self, e: Grant, r: Role) -> Option<Key> {
        if self.records.contains(&e) {
            return Some((0, 0, 0));
        }
        self.first.get(&e)?.iter().filter(|x| x.0 >= r).map(|x| x.1).min()
    }
}

/// `Acts::upheld` in the settled reading a pass was made from.
pub(super) fn upheld(w: &World, p: &Pass, hops: &[Grant], pos: Key, ts: u32, r: Role, names: &dyn Fn(Id) -> bool) -> bool {
    let a = p.stand.as_ref().expect("a pass of this rule");
    Acts { w, ids: &a.ids, gives: &|x| a.gives.contains_key(&x), takes: &|x| a.takes.contains(&x), answers: &|x| a.takes.contains(&x), one: &|_| false }.upheld(hops, pos, ts, r, names)
}

/// Plain content and addenda judged by the same sentence as acts, needing write: what stands, and what may on
/// some side of an open fork. Two clauses are content's own: an addendum answers a removal, and a path granted
/// again counts from its first point (spec/validity.md §2.2, §2.4).
pub fn content_of(w: &World, rules: &Rules, v: &View) -> (Set, Set) {
    let read = |acts: &Acts, vouch: &Set| -> Set {
        let first = |e: Grant, pos: Key| w.is_record(e) || acts.ids.iter().any(|&g| w.sets(g) == Some(e) && self::gives(w, g) && (acts.gives)(g) && matches!(w.commits[g].kind, Kind::Grant { role, .. } if role >= Role::Write) && w.key(g) < pos);
        let again = |hops: &[Grant], pos: Key| hops.iter().all(|&e| acts.has(e, (u32::MAX, 0, 0), None, Role::Write, false, &|_| false) && first(e, pos));
        v.held.iter().copied().filter(|&x| w.well(x) && matches!(w.commits[x].kind, Kind::Content | Kind::Addendum { .. })).filter(|&x| {
            let pos = w.pos(x);
            let names = |r: Id| w.in_frontier(r, x) || (matches!(w.commits[x].kind, Kind::Content) && vouch.iter().any(|&a| matches!(&w.commits[a].kind, Kind::Addendum { removal, list }
                if w.commits[a].on == w.commits[x].on && w.commits[a].author != w.commits[x].author && list.iter().any(|&c| w.names(c, x)) && w.cid(*removal) == w.cid(r) && w.key(r) < w.pos(a))));
            let hops = rest_of(w, rules, x);
            acts.upheld(hops, pos, w.commits[x].ts, Role::Write, &names) || again(hops, pos)
        }).collect()
    };
    // (an addendum's writer's path gives write just before it)
    let gave = |acts: &Acts, a: Id| matches!(w.commits[a].kind, Kind::Addendum { .. }) && rest_of(w, rules, a).iter().all(|&e| acts.has(e, w.pos(a), Some(w.commits[a].ts), Role::Write, false, &|_| false));
    let all = |acts: &Acts| read(acts, &read(acts, &Set::new()).iter().copied().filter(|&a| gave(acts, a)).collect());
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
pub type Words = BTreeMap<Id, [(bool, bool); 2]>;

pub fn verdicts(w: &World, rules: &Rules, v: &View) -> Words {
    let (b, s) = settled(w, rules, v);
    let on: Words = b.ids.iter().enumerate().map(|(k, &i)| (i, [b.act[k], b.word[k]].map(|a| (s.stands[a], s.open[a])))).collect();
    // a finalize stands or falls by its condition too (spec/validity.md §1.5), which no act of the case reads: whether its grant
    // gives a role just before it, as undecided acts would have it, or would not
    let gives = |i: Id, may: bool| {
        let is = |x: (bool, bool), may: bool| x.0 || may && x.1;
        Acts { w, ids: &b.ids, gives: &|x| is(on[&x][0], may), takes: &|x| is(on[&x][1], !may), answers: &|_| false, one: &|_| false }.has(w.sets(i).unwrap(), w.key(i), Some(w.commits[i].ts), Role::Read, false, &|_| false)
    };
    on.iter().map(|(&i, &x)| (i, match w.commits[i].kind {
        Kind::Grant { finalize: true, .. } => {
            let stands = x[0].0 && !gives(i, true);
            [(stands, !stands && (x[0].0 || x[0].1) && !gives(i, false)); 2]
        }
        _ => x,
    })).collect()
}

/// Whether part `i` is an end (spec/commits.md §2 Basis).
fn is_end(w: &World, i: Id) -> bool {
    (w.lowers(i).is_some() && !only_gives(w, i)) || w.leave(i) || w.closes(i).is_some() || matches!(w.commits[i].kind, Kind::Grant { finalize: true, .. })
}

/// When what a write gives to one dated `at` ends, where that is admin.
fn admin_until(w: &World, x: Id, at: u32) -> Option<u32> {
    match w.commits[x].kind {
        Kind::Grant { role: Role::Admin, until, finalize: false, .. } => Some(until.unwrap_or(u32::MAX)).filter(|&u| u > at),
        _ => None,
    }
}

/// The takings from grant `e` that would strike a removal dated `at` resting on it, or end its author's admin sooner,
/// of those `may` leave out: `on` what stands of them in the writer's reading.
fn against(w: &World, e: Grant, at: u32, on: &Words, may: &Set) -> Set {
    let mut writes: Vec<Id> = on.keys().copied().filter(|&x| w.sets(x) == Some(e) && !matches!(w.commits[x].kind, Kind::Grant { finalize: true, .. })).collect();
    writes.sort_by_key(|&x| w.key(x));
    let mut until = w.is_record(e).then_some(u32::MAX);
    let (mut out, mut since) = (Set::new(), vec![]);
    for x in writes {
        let (took, given) = (takes(w, x) && on[&x][1].0, gives(w, x) && on[&x][0].0);
        match admin_until(w, x, at) {
            Some(u) if took || given => {
                // (one that holds an end too is named: the basis may reach it)
                if took && may.contains(&w.cid(x)) && until.is_some_and(|had| u < had) && !w.part_ids(w.cid(x)).any(|i| is_end(w, i)) {
                    out.insert(w.cid(x));
                    continue;
                }
                until = match (took, given) {
                    (true, true) => Some(u),
                    (true, false) => until.map(|had| had.min(u)),
                    _ => until.max(Some(u)),
                };
                if given {
                    since.clear();
                }
            }
            _ if took => {
                until = None;
                since.push(w.cid(x));
            }
            _ => {}
        }
    }
    // and a close of its actor
    since.extend(on.iter().filter(|(x, a)| w.closes(**x) == Some(e.0) && a[1].0).map(|(x, _)| w.cid(*x)));
    out.extend(since.into_iter().filter(|c| may.contains(c)));
    out
}

/// Which of the commits `all` a lowering dated `at` resting on `hops` leaves out of its list, its writer reading `v`
/// (spec/validity.md §1.8).
pub fn left_out(w: &World, rules: &Rules, v: &View, hops: &[Grant], at: u32, all: &Set) -> Set {
    let on = verdicts(w, rules, v);
    // (a part has an idle act here for each of the two it does not hold)
    let acts_there = |i: Id, x: &[(bool, bool); 2]| match &w.commits[i].kind {
        Kind::Grant { role, until, .. } if w.leave(i) || alive((*role, *until), w.commits[i].ts) == Role::None => !(only_gives(w, i)) && (x[1].0 || x[1].1),
        _ => x.iter().any(|a| a.0 || a.1),
    };
    let fell = |c: Id| {
        let acts: Vec<Id> = w.part_ids(c).filter(|&i| w.grant_class(i) && !matches!(w.commits[i].kind, Kind::Make)).collect();
        !acts.is_empty() && acts.iter().all(|i| !on.get(i).is_some_and(|x| acts_there(*i, x)) && !(on.contains_key(i) && w.leave(*i) && end_stands(w, rules, v, *i)))
    };
    let mut out: Set = all.iter().copied().filter(|&c| fell(c)).collect();
    hops.iter().for_each(|&e| out.extend(against(w, e, at, &on, all)));
    out
}

/// The loops trust settled, each its takings.
pub fn settled_loops(w: &World, rules: &Rules, v: &View) -> Vec<Vec<Id>> {
    let (b, s) = settled(w, rules, v);
    s.decided.iter().map(|l| strikers(w, &b, |k| l.contains(&k))).collect()
}

/// The role each of `of`, a grant and a point, gives there.
pub fn roles_at(w: &World, rules: &Rules, v: &View, of: &[(Grant, Key)]) -> Vec<Role> {
    let p = as_walk(w, rules, v).pass;
    of.iter().map(|&(e, k)| role_at(w, &p, e, k)).collect()
}

pub mod worlds;

#[cfg(test)]
mod tests;
