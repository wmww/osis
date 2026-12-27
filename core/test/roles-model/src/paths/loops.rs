//! Acts judged by their reasons (notes/studies/removal-judgement.md): a rule studied, not the
//! design. An act stands iff, for each grant it rests on, some earlier standing act gave that
//! grant and no standing removal dated after that act strikes it: a removal strikes what it does
//! not name. What can be worked out so, in any order, is settled (`Case::settle`, the
//! well-founded reading). What is left goes round in loops: a removal that alone takes down its
//! own ground falls; else the removals trusted in the loop stand; else the loop is an open fork
//! and its acts give nothing.
//!
//! Admin and lower roles, leaves, paths and `signed` acts; no may-grant grants, timed grants,
//! closes, or commits of several parts.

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

    pub fn settle(&self, trust: &dyn Fn(usize) -> bool, how: Judging) -> Settled {
        let n = self.needs.len();
        let mut fixed = vec![None; n];
        let (mut void, mut reads) = (vec![], 0);
        loop {
            // `low` surely stands, `high` may: each round's striking is the other's last answer
            let mut low = vec![false; n];
            let mut high;
            loop {
                high = self.stands(&|r| low[r], &fixed);
                let next = self.stands(&|r| high[r], &fixed);
                reads += 2;
                if next == low {
                    break;
                }
                low = next;
            }
            let open: Vec<bool> = (0..n).map(|i| high[i] && !low[i]).collect();
            let loops = self.loops(&low, &high, &open);
            let mut moved = false;
            for l in &loops {
                let taken: Vec<usize> = l.iter().copied().filter(|&r| self.strikes[r] && how != Judging::SelfForks && !self.stands(&|x| low[x] || x == r, &fixed)[r]).collect();
                if !taken.is_empty() {
                    for &r in &taken {
                        fixed[r] = Some(false);
                    }
                    void.extend(taken);
                    moved = true;
                    continue;
                }
                for &r in l.iter().filter(|&&r| self.strikes[r] && how != Judging::Untrusted && trust(r)) {
                    fixed[r] = Some(true);
                    moved = true;
                }
            }
            if !moved {
                return Settled { stands: low, open, loops, void, reads };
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

/// The acts held in `v`, in order, and the case they make.
pub fn case_of(w: &World, rules: &Rules, v: &View) -> (Vec<Id>, Case) {
    let mut ids = order(w, &v.held);
    ids.retain(|&i| w.well(i) && w.sets(i).is_some());
    // a signed act has its act's place on the grant it sets, and gives from its own date
    ids.sort_by_key(|&i| (w.key(w.act(i)), i));
    let place = |i: Id| w.key(w.act(i));
    let removal = |i: Id| w.lowers(i).is_some() && !w.leave(i);
    let met = |n: Need, i: Id, ts: u32| match &w.commits[i].kind {
        Kind::Grant { role, until, may_grant, .. } => {
            let a = alive((*role, *until), ts);
            n.met(a, grantable(a, *may_grant))
        }
        _ => false,
    };
    // the ways act `i` (judged as commit `as_`, dated `key`) has grant `e`
    let ways = |i: Id, as_: Id, e: Grant, key: Key| -> Vec<Way> {
        let n = need(w, rules, as_, e, false);
        let leaves = w.leave(i) && w.sets(i) == Some(e);
        let signed = w.commits[i].signed.as_ref();
        let own = signed.is_none() || as_ != i;
        let cut = |g: Option<Id>, r: Id| -> bool {
            if r == i || Some(r) == g || w.sets(r) != Some(e) || w.act(r) == w.act(i) || w.lowers(r).is_none() || g.is_some_and(|g| place(r) <= place(g)) {
                return false;
            }
            let answered = signed.is_some() && own && answers_removal(w, rules, i, r);
            if place(r) < key {
                return !met(n, r, key.0) && !answered;
            }
            // a leave asks after nothing before it
            if w.leave(r) || (!leaves && met(n, r, key.0)) {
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
        let from = |g: Option<Id>| Way { by: g.map(|g| ids.iter().position(|&x| x == g).unwrap()), cuts: ids.iter().enumerate().filter(|(_, &r)| cut(g, r)).map(|(k, _)| k).collect() };
        let gives = |g: &Id| w.sets(*g) == Some(e) && !w.leave(*g) && place(*g) < key && w.act(*g) != w.act(i) && met(n, *g, key.0) && (leaves || w.commits[*g].ts <= key.0);
        w.is_record(e).then(|| from(None)).into_iter().chain(ids.iter().copied().filter(gives).map(|g| from(Some(g)))).collect()
    };
    let needs = ids.iter().map(|&i| {
        let mut out: Vec<Vec<Way>> = w.rests(i).iter().map(|&e| ways(i, i, e, w.key(i))).collect();
        if let Some(s) = &w.commits[i].signed {
            out.extend(w.rests(s.of).iter().map(|&e| ways(i, s.of, e, place(i))));
        }
        if w.leave(i) && !w.rests(i).contains(&w.sets(i).unwrap()) {
            out.push(ways(i, i, w.sets(i).unwrap(), w.key(i)));
        }
        if rules.signed.is_some_and(|h| h != signed::How::Planted) {
            let cuts: Vec<usize> = ids.iter().enumerate().filter(|(_, &r)| removal(r) && r != i && place(i) < place(r) && w.act(r) != w.act(i) && withheld(w, r, i)).map(|(k, _)| k).collect();
            if !cuts.is_empty() {
                out.push(vec![Way { by: None, cuts }]);
            }
        }
        out
    }).collect();
    let strikes = ids.iter().map(|&i| w.lowers(i).is_some()).collect();
    (ids, Case { needs, strikes })
}

pub fn settled(w: &World, rules: &Rules, v: &View) -> (Vec<Id>, Settled) {
    let (ids, case) = case_of(w, rules, v);
    let s = case.settle(&|k| v.trust.contains(&ids[k]), rules.judging);
    (ids, s)
}

/// The reading as a pass that applies what stands, for the rules that read one.
pub(super) fn as_walk(w: &World, rules: &Rules, v: &View) -> Walk {
    let (ids, s) = settled(w, rules, v);
    let mut p = Pass { records: w.record_hops(), close: rules.close, ..Pass::default() };
    for &e in &p.records {
        p.state.insert(e, (Role::Admin, None));
        p.restored.insert(e, Role::Admin);
    }
    let mut on: Vec<Id> = ids.iter().enumerate().filter(|(k, _)| s.stands[*k]).map(|(_, &i)| i).collect();
    // one that gives from a later date gives nothing past a later act on its grant
    let place = |i: Id| w.key(w.act(i));
    let past = |i: Id| on.iter().any(|&x| w.sets(x) == w.sets(i) && place(i) < place(x) && w.key(x) < w.key(i));
    let late: Set = on.iter().copied().filter(|&i| past(i)).collect();
    on.sort_by_key(|&i| w.key(i));
    for i in on {
        p.applied.push(i);
        let Kind::Grant { role, until, may_grant, .. } = &w.commits[i].kind else { continue };
        if late.contains(&i) {
            continue;
        }
        let (e, ts, explicit) = (w.sets(i).unwrap(), w.commits[i].ts, !w.leave(i));
        let restored = p.restored.get(&e).copied().unwrap_or(Role::None);
        let before = if explicit { restored } else { p.at(e, ts) };
        let after = alive((*role, *until), ts);
        p.state.insert(e, (*role, *until));
        p.flag.insert(e, *may_grant);
        if explicit {
            p.restored.insert(e, *role);
        }
        p.hist.entry(e).or_default().push((w.key(i), (*role, *until)));
        if after < before {
            p.lows.push(Low { id: i, explicit, grant: e, before, after });
        }
    }
    let ever = p.applied.iter().copied().collect();
    Walk { pass: p, dropped: Set::new(), self_taken: Set::new(), dropper: BTreeMap::new(), voided: s.void.iter().map(|&k| ids[k]).collect(), ever, rounds: 0, passes: s.reads, walked: 0, checked: 0 }
}

/// The open forks: each open loop's removals and leaves, any of which a user may trust.
pub fn open_loops(w: &World, rules: &Rules, v: &View) -> Vec<Vec<Id>> {
    let (ids, s) = settled(w, rules, v);
    s.loops.iter().map(|l| l.iter().map(|&k| ids[k]).filter(|&i| w.lowers(i).is_some()).collect()).collect()
}

#[cfg(test)]
mod tests;
