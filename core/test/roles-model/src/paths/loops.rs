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

    pub fn settle(&self, trust: &dyn Fn(usize) -> bool, how: Judging) -> Settled {
        let n = self.needs.len();
        let mut fixed = vec![None; n];
        let (mut void, mut decided, mut reads) = (vec![], vec![], 0);
        let trusted = |r: usize| self.strikes[r] && how != Judging::Untrusted && trust(r);
        loop {
            let Known { low, high } = self.known(&fixed, &mut reads);
            let open: Vec<bool> = (0..n).map(|i| high[i] && !low[i]).collect();
            let loops = self.loops(&low, &high, &open);
            let mut moved = false;
            for l in &loops {
                let strikes: Vec<usize> = l.iter().copied().filter(|&r| self.strikes[r]).collect();
                // taken by its own strike alone
                let mut taken: Vec<usize> = strikes.iter().copied().filter(|&r| how != Judging::SelfForks && !self.stands(&|x| low[x] || x == r, &fixed)[r]).collect();
                if taken.is_empty() && strikes.iter().any(|&r| trusted(r)) {
                    for &r in strikes.iter().filter(|&&r| trusted(r)) {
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

/// A removal, a leave, a close, or a write putting an end: what can strike an act.
fn takes(w: &World, i: Id) -> bool {
    let end = matches!(w.commits[i].kind, Kind::Grant { until: Some(_), finalize: false, .. });
    w.lowers(i).is_some() || end || w.closes(i).is_some()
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
    let removal = |i: Id| w.lowers(i).is_some() && !w.leave(i);
    let could = signed::could(w, &v.held, signed::Could::Rule);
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
            if w.sets(r) != Some(e) || nothing(r) || w.cid(r) == w.cid(i) || Some(r) == g || w.act(r) == w.act(i) || g.is_some_and(|g| place(r) <= place(g)) {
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
        let makings: Vec<usize> = ids.iter().enumerate().filter(|(_, &m)| matches!(w.commits[m].kind, Kind::Make) && w.commits[m].on == e.0).map(|x| x.0).collect();
        if !makings.is_empty() && !makings.iter().any(|&k| could.contains(&ids[k]) && w.key(ids[k]) < key) {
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
            if w.leave(i) && !w.rests(i).contains(&w.sets(i).unwrap()) {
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
    if how == Judging::IfNone {
        // it has a grant where a write giving it one stands and nothing standing took that since
        for (k, &i) in ids.iter().enumerate().filter(|(_, &i)| flagged(i)) {
            let probe = |g: Option<Id>| {
                let at = w.commits[i].ts;
                let after = |r: Id| w.sets(r) == w.sets(i) && !nothing(r) && w.key(r) < w.key(i) && g.is_none_or(|g| w.key(g) < w.key(r)) && leaves_at(w, r, at).0 == Role::None;
                Way { by: g.map(|g| act[ids.iter().position(|&x| x == g).unwrap()]), cuts: ids.iter().enumerate().filter(|(_, &r)| after(r)).map(|(k, _)| word[k]).collect() }
            };
            let e = w.sets(i).unwrap();
            let gives: Vec<Way> = w.is_record(e).then(|| probe(None)).into_iter().chain(ids.iter().copied().filter(|&g| w.sets(g) == Some(e) && !w.leave(g) && w.key(g) < w.key(i) && w.cid(g) != w.cid(i) && leaves_at(w, g, w.commits[i].ts).0 > Role::None).map(|g| probe(Some(g)))).collect();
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
        let role = if bare.contains(&i) { &Role::None } else { role };
        let (e, ts) = (w.sets(i).unwrap(), c.ts);
        let old = p.state.get(&e).copied().unwrap_or((Role::None, None));
        if *finalize {
            // it says that a grant ended, and gives and strikes nothing
            let ended = old.0 > Role::None && old.1.is_some_and(|u| u <= ts);
            if !ended || rest_of(w, rules, i).iter().any(|&h| p.at(h, ts) < old.0.max(Role::Write)) {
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

/// Plain content and addenda judged by the same sentence as acts, needing write: what stands, and what may on
/// some side of an open fork. Two clauses are content's own: an addendum answers a removal, and a path granted
/// again counts from its first point (spec/validity.md §2.3, §2.5).
pub fn content_of(w: &World, rules: &Rules, v: &View) -> (Set, Set) {
    let (b, s) = settled(w, rules, v);
    let p = as_walk(w, rules, v).pass;
    let read = |sure: bool, vouch: &Set| -> Set {
        // a giver stands and a striker does not, by what is known (`sure`), or by what may be
        let gives = |k: usize| s.stands[b.act[k]] || (!sure && s.open[b.act[k]]);
        let strikes = |k: usize| s.stands[b.word[k]] || (sure && s.open[b.word[k]]);
        v.held.iter().copied().filter(|&x| w.well(x) && matches!(w.commits[x].kind, Kind::Content | Kind::Addendum { .. })).filter(|&x| {
            let (pos, ts) = (w.pos(x), w.commits[x].ts);
            let answered = |r: Id| w.in_frontier(r, x) || (matches!(w.commits[x].kind, Kind::Content) && vouch.iter().any(|&a| matches!(&w.commits[a].kind, Kind::Addendum { removal, list }
                if w.commits[a].on == w.commits[x].on && w.commits[a].author != w.commits[x].author && list.iter().any(|&c| w.names(c, x)) && w.cid(*removal) == w.cid(r) && w.key(r) > pos && w.key(r) < w.pos(a))));
            let hops = rest_of(w, rules, x);
            let stands = hops.iter().all(|&e| {
                let free = |g: Option<Id>| !b.ids.iter().enumerate().any(|(k, &r)| {
                    if !strikes(k) || Some(r) == g {
                        return false;
                    }
                    if w.closes(r) == Some(e.0) {
                        return w.commits[r].ts < ts;
                    }
                    let finalize = matches!(w.commits[r].kind, Kind::Grant { finalize: true, .. });
                    let after = w.key(r) > pos;
                    w.sets(r) == Some(e) && !finalize && g.is_none_or(|g| w.key(g) < w.key(r)) && leaves_at(w, r, ts).0 < Role::Write && !(after && (w.leave(r) || w.lowers(r).is_none())) && !answered(r)
                });
                (w.is_record(e) && free(None)) || b.ids.iter().enumerate().any(|(k, &g)| gives(k) && w.sets(g) == Some(e) && !w.leave(g) && w.key(g) < pos && leaves_at(w, g, ts).0 >= Role::Write && free(Some(g)))
            });
            stands || regranted(&p, hops, pos, Role::Write)
        }).collect()
    };
    let addenda = |s: Set| -> Set { s.iter().copied().filter(|&a| matches!(w.commits[a].kind, Kind::Addendum { .. })).collect() };
    let (low, high) = (read(true, &Set::new()), read(false, &Set::new()));
    (read(true, &addenda(low)), read(false, &addenda(high)))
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

/// What a node trusts once it has read `v`: with what stands, what it trusted that waits on an open
/// loop. One that fell is trusted no more, or it would stand again in a later loop beside what took it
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
            return strikers(w, &b, |k| s.stands[k] || (s.open[k] && trusted(k))).into_iter().collect();
        }
        v.trust.retain(|i| !taken.contains(i));
    }
}

/// A user's choice of `r`: what trust had settled in its loop is asked again, and answered by `r`.
pub fn choose_loop(w: &World, rules: &Rules, v: &View, r: Id) -> View {
    let (b, s) = settled(w, rules, v);
    let at = b.word[b.ids.iter().position(|&i| i == r).unwrap()];
    let mut out = v.clone();
    for l in s.decided.iter().filter(|l| l.contains(&at)) {
        for i in strikers(w, &b, |k| l.contains(&k)) {
            out.trust.remove(&i);
        }
    }
    out.trust.insert(r);
    out
}

#[cfg(test)]
mod tests;
