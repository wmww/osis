//! What a reading gives: the role timeline (spec/validity.md §1.6), and the clauses content shares with the acts
//! (§2.1, §2.5).

use super::judge::{Asks, Reading, Sight, Two, Verdict};
use super::parts::{giving, taking, Act, Item, Key, Lvl, Need, Parts, Slot, E, END, FIRST};
use crate::types::{Grant, WriteId};
use osis_base::{Actor, Role, Tid, Ts};
use std::cmp::Reverse;

/// How a question reads the undecided acts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    /// As nothing: the node's own reading.
    Own,
    /// Each as helps what is asked: whether it may hold on some side (spec/validity.md §5.3).
    May,
    /// Each as hinders it: whether it holds on every side.
    Surely,
    /// `May` of some of the sides alone (`Paths::parts`).
    Of(usize, usize),
}

/// What a grant gives at a point: none of the values gives and lets grant what another does, the highest first. Its
/// `floor` is that of the last giving (spec/validity.md §1.6).
pub type Values = Vec<Grant>;

/// A reading, asked one way.
#[derive(Clone, Copy)]
pub(super) struct Look<'a> {
    pub p: &'a Parts,
    pub r: &'a Reading,
    pub side: Side,
    /// Undecided takings of which one stands (none: not known).
    pub one: &'a [Act],
}

impl Sight for Look<'_> {
    fn helps(&self, a: Act) -> bool {
        match self.r.verdict(a) {
            Verdict::Stands => true,
            Verdict::Open => matches!(self.side, Side::May | Side::Of(..)),
            Verdict::Falls => false,
        }
    }
    fn strikes(&self, a: Act) -> bool {
        match self.r.verdict(a) {
            Verdict::Stands => true,
            Verdict::Open => self.side == Side::Surely,
            Verdict::Falls => false,
        }
    }
    fn sure_of(&self, cuts: &[Act]) -> bool {
        !self.one.is_empty() && self.one.iter().all(|a| cuts.contains(a))
    }
}

impl<'a> Look<'a> {
    fn e(&self, (actor, target): &(Actor, Tid)) -> Option<E> {
        self.p.grant(actor, target)
    }

    /// Whether `grant` gives `r` just before `k`.
    pub fn has(&self, grant: &(Actor, Tid), r: Role, k: Key) -> bool {
        self.e(grant).is_some_and(|e| self.r.has(self.p, self, e, Need::Role(r), k))
    }

    /// What `grant` gives, and lets grant, in the end.
    pub fn last_role(&self, grant: &(Actor, Tid)) -> (Lvl, Lvl) {
        let most = |need: fn(Role) -> Need| [Role::Admin, Role::Write, Role::Read].into_iter().find(|&r| self.e(grant).is_some_and(|e| self.r.has(self.p, self, e, need(r), END)));
        (most(Need::Role), most(Need::Lets))
    }

    /// The parts on `grant` before `k` that say what it gives, in key order: a giving that helps, a taking that strikes.
    pub fn applied(self, grant: &(Actor, Tid), k: Key) -> impl DoubleEndedIterator<Item = (Slot, &'a Item)> {
        let e = self.e(grant).filter(|&e| !self.p.ed(e).close);
        e.into_iter().flat_map(move |e| self.r.on(e, FIRST, k)).map(move |s| (s, self.p.it(s))).filter(move |(s, it)| self.gives(*s, it) || self.takes(*s, it))
    }

    fn gives(&self, s: Slot, it: &Item) -> bool {
        it.gives().is_some() && self.helps(giving(s))
    }

    /// Whether it leaves less of what its grant gave.
    fn takes(&self, s: Slot, it: &Item) -> bool {
        it.takes() && self.strikes(taking(s))
    }

    /// The last part on `grant` before `k` that applies: the grant write in force (spec/validity.md §1.6).
    pub fn last(self, grant: &(Actor, Tid), k: Key) -> Option<&'a Item> {
        self.applied(grant, k).next_back().map(|x| x.1)
    }

    pub fn last_giving(self, grant: &(Actor, Tid), k: Key) -> Option<&'a Item> {
        self.applied(grant, k).rev().find(|(s, it)| self.gives(*s, it)).map(|x| x.1)
    }

    /// Whether a self-removal of `grant` applies with no lowering since.
    pub fn unanswered(self, grant: &(Actor, Tid)) -> bool {
        self.applied(grant, END).rev().map(|x| x.1).find(|it| self.lowers(it) || it.leave).is_some_and(|it| it.leave)
    }

    /// Whether part `id` applies.
    pub fn applies(&self, id: &WriteId) -> bool {
        self.p.part(id).is_some_and(|(s, it)| it.acts(s).any(|a| self.helps(a) && (a == giving(s) || it.takes())))
    }

    /// Asks `f` of this, words read as this side reads them: the node's own reading, as surely.
    fn hears<T>(&self, f: impl FnOnce(&dyn Fn(Slot, &Asks<'_>) -> bool) -> T) -> T {
        let (up, may) = (|a| self.r.verdict(a) == Verdict::Stands, |a| self.r.verdict(a) != Verdict::Falls);
        let two = Two::new(&up, &may, false, self.one);
        let s = if matches!(self.side, Side::May | Side::Of(..)) { two.may() } else { two.sure() };
        f(&|r, x| self.r.said(self.p, &s, r, x))
    }

    /// Whether a word stands by which lowering `r` does not strike self-removal `it`.
    pub fn said(&self, r: Slot, it: &Item) -> bool {
        self.hears(|said| said(r, &it.asks()))
    }

    /// Whether a later lowering of grant `e` strikes self-removal `it`.
    pub fn struck(&self, e: E, it: &Item) -> bool {
        self.hears(|said| self.r.on(e, it.key.last(), END).any(|s| self.p.it(s).lowering() && self.strikes(taking(s)) && !said(s, &it.asks())))
    }

    /// The lowerings of grant `e` after `k` that stand and leave less than `need`, or whatever they leave (`any`).
    pub fn standing_since(&self, e: E, k: Key, need: Need, any: bool) -> Vec<Slot> {
        self.r.on(e, k, END).filter(|&s| self.p.it(s).lowering() && (any || !need.met(self.p.it(s).after())) && self.r.verdict(taking(s)) == Verdict::Stands).collect()
    }

    /// The parts whose words by which lowering `r` does not strike `x` stand.
    pub fn words(&self, r: Slot, x: &Asks<'_>) -> Vec<Slot> {
        let (up, may) = (|a| self.r.verdict(a) == Verdict::Stands, |a| self.r.verdict(a) != Verdict::Falls);
        self.r.speaking(self.p, r, x).filter(|&w| self.r.keeps(self.p, &Two::new(&up, &may, false, &[]).sure(), w, x)).collect()
    }

    /// The last lowering later than `it` that strikes it, for a grant it rests on.
    pub fn cut_by(self, it: &Item) -> Option<osis_base::CommitId> {
        let need = Need::Role(it.gives()?);
        let cut = |s: &Slot| {
            let x = self.p.it(*s);
            x.lowering() && !need.met(x.after()) && self.strikes(taking(*s)) && !self.said(*s, it)
        };
        it.hops.iter().flat_map(|&e| self.r.on(e, it.key.last(), END).rev().find(cut)).map(|s| self.p.it(s)).max_by_key(|x| x.key).map(|x| x.id.0)
    }

    /// Whether `it` is a lowering that stands.
    pub fn lowers(&self, it: &Item) -> bool {
        it.lowering() && self.p.ids.get(&it.id).is_some_and(|&s| self.helps(taking(s)))
    }

    /// What `grant` gives after each part on it that applies, in key order; the closes and makings of its actor aside.
    pub fn history(self, grant: &(Actor, Tid)) -> Vec<(Key, Values)> {
        let mut now = self.record(grant);
        self.applied(grant, END)
            .map(|(s, it)| {
                self.after(&mut now, s, it);
                (it.key, now.clone())
            })
            .collect()
    }

    /// What `grant` gives just before `k`, the closes and makings of its actor aside.
    pub fn values(self, grant: &(Actor, Tid), k: Key) -> Values {
        // from the last that left nothing
        let (mut on, mut now) = (vec![], self.record(grant));
        for (s, it) in self.applied(grant, k).rev() {
            if it.value.is_none() {
                now.clear();
                break;
            }
            on.push((s, it));
        }
        // one of some takings stands: past them all, what one of them leaves
        let one: Vec<&Item> = self.one.iter().map(|&a| self.p.it(super::parts::slot(a))).filter(|it| Some(it.e) == self.e(grant) && it.key < k).collect();
        let first = one.iter().map(|it| it.key).min().filter(|_| one.len() == self.one.len());
        let past = |now: &Values| pruned(now.iter().flat_map(|g| one.iter().map(|it| it.value.map(|v| less(g, &v)))).flatten().collect());
        let mut taken = first.is_none();
        for (s, it) in on.into_iter().rev() {
            if !taken && first.is_some_and(|k| k <= it.key) {
                (now, taken) = (past(&now), true);
            }
            self.after(&mut now, s, it);
        }
        if taken { now } else { past(&now) }
    }

    fn record(&self, grant: &(Actor, Tid)) -> Values {
        self.e(grant).filter(|&e| self.p.ed(e).record).map(|_| Grant::new(Role::Admin)).into_iter().collect()
    }

    /// Takes `now`, what a grant gives, past part `s`.
    fn after(&self, now: &mut Values, s: Slot, it: &Item) {
        if self.takes(s, it) {
            let v = it.value;
            *now = now.iter().filter_map(|g| v.map(|v| less(g, &v))).collect();
        }
        if let Some(v) = it.value.filter(|_| self.gives(s, it)) {
            now.push(v);
            for g in now.iter_mut() {
                g.floor = v.floor;
            }
        }
        *now = pruned(std::mem::take(now));
    }

    /// Whether a part at the start of `pos` along `hops` holds the role `x` needs (spec/validity.md §2.1), by the words for `x`.
    pub fn upheld(&self, hops: &[(Actor, Tid)], pos: Key, x: &Asks<'_>) -> bool {
        let need = Need::Role(x.role);
        self.hears(|said| {
            hops.iter().all(|h| {
                let Some(e) = self.e(h) else { return false };
                let cuts: Vec<(Slot, bool)> = self.r.on(e, pos, END).map(|s| (s, self.p.it(s))).filter(|(_, it)| it.lowering() && !need.met(it.after())).map(|(s, _)| (s, said(s, x))).collect();
                let mut cuts: Vec<Act> = cuts.iter().filter(|x| !x.1).map(|x| taking(x.0)).collect();
                if !self.r.acting(self.p, self, e, pos) || cuts.iter().any(|&a| self.strikes(a)) {
                    return false;
                }
                cuts.extend(self.r.closers(self.p, e, pos));
                self.r.given(self.p, self, e, need, pos, cuts)
            })
        })
    }

    /// Whether a closing part closes thing `g`, for a part of `ts` where given.
    pub fn closed(&self, g: &Tid, ts: Option<Ts>) -> bool {
        self.p.grant(&Actor::Thing(*g), g).is_some_and(|c| {
            let on: Vec<Act> = self.r.on(c, FIRST, ts.map_or(END, Key::start)).map(taking).collect();
            on.iter().any(|&a| self.strikes(a)) || self.sure_of(&on)
        })
    }

    /// The closing parts on thing `g` that strike.
    pub fn closers(self, g: &Tid) -> impl Iterator<Item = WriteId> + 'a {
        let c = self.p.grant(&Actor::Thing(*g), g);
        c.into_iter().flat_map(move |c| self.r.on(c, FIRST, END)).filter(move |x| self.strikes(taking(*x))).map(move |x| self.p.it(x).id)
    }
}

/// `now` without what another value in it gives too, the highest first.
fn pruned(mut now: Values) -> Values {
    now.sort_by_key(|g| Reverse((g.role, g.lets_grant())));
    let mut most: Values = vec![];
    for g in now {
        let beside = |b: &Grant| b.role >= g.role && b.lets_grant() >= g.lets_grant();
        if !most.iter().any(beside) {
            most.push(g);
        }
    }
    most
}

/// What `a` or `b` gives, and what both do.
pub(super) fn either(mut a: Values, b: Values) -> Values {
    a.extend(b);
    pruned(a)
}

pub(super) fn both(a: &Values, b: &Values) -> Values {
    pruned(a.iter().flat_map(|g| b.iter().map(|v| less(g, v))).collect())
}

/// What `g` gives still, past a taking that leaves `v`.
fn less(g: &Grant, v: &Grant) -> Grant {
    let role = g.role.min(v.role);
    Grant { role, may_grant: g.lets_grant() && v.lets_grant() && role < Role::Admin, floor: g.floor }
}
