//! Which acts stand (spec/validity.md §1.4, §1.5): each by its reasons, and the loops of what that leaves open.
//!
//! The open reading, nothing trusted, is kept as acts come and go. The node's own is worked out from it, where it leaves an
//! act undecided (`Reading::under`): whether trust stands in a loop reads the trust set and grounds outside the loop.
//!
//! Each settled act has a rank: what it was settled by has a lower one. So where a reason moves, an act whose
//! reasons of lower rank still settle it alike stays, and any other is opened, with the whole of a loop it was
//! settled in; what is open is settled again.
//!
//! Invariant: what stays settled has its reasons among what stays settled, in rank order, so it is as settling
//! everything afresh would have it (`tests/it/paths/live.rs`).

use super::parts::{giving, slot, taking, Act, Key, Need, Parts, Slot, ADMIN, E, END, FIRST};
use osis_base::flat::{Map, Set, SetMap};
use osis_base::Ts;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    Stands,
    Falls,
    Open,
}

/// How a question reads the acts: which help what is asked about (one that gives, or answers for it), and which
/// strike it.
pub(super) trait Sight {
    fn helps(&self, a: Act) -> bool;
    fn strikes(&self, a: Act) -> bool;
    /// Whether an act settled as fallen may be read otherwise.
    fn fallen(&self) -> bool {
        false
    }
    /// Whether `cuts`, takings that would each take something and are not known to stand, do for certain: they hold every
    /// one of some takings of which one stands.
    fn sure_of(&self, _cuts: &[Act]) -> bool {
        false
    }
}

struct By<H, K>(H, K, bool);

impl<H: Fn(Act) -> bool, K: Fn(Act) -> bool> Sight for By<H, K> {
    fn helps(&self, a: Act) -> bool {
        (self.0)(a)
    }
    fn strikes(&self, a: Act) -> bool {
        (self.1)(a)
    }
    fn fallen(&self) -> bool {
        self.2
    }
}

#[derive(Clone, Default)]
pub(super) struct Reading {
    /// Per settled act, whether it stands, and its rank.
    st: Map<Act, (bool, u64)>,
    pub open: Set<Act>,
    /// The undecided takings not known to stay so whatever loop they are in: one that neither falls by itself nor is
    /// trusted does not come to while acts are only opened.
    ask: Set<Act>,
    /// Per grant, the parts on it with an act that has not fallen.
    live: Map<(E, Key), Slot>,
    /// The loops worked out, each its acts and whether trust settled it.
    loops: Map<u64, (Arc<Vec<Act>>, bool)>,
    in_loop: SetMap<Act, u64>,
    rank: u64,
}

/// What a node adds to the rule (spec/validity.md §5): the takings it trusts, and those its user is choosing.
pub(super) struct Trust<'a> {
    pub trusts: &'a dyn Fn(Act) -> bool,
    pub picks: &'a dyn Fn(Act) -> bool,
}

/// Some of the sides of the forks held (spec/validity.md §5.3): the open reading with what surely stands and falls on each of
/// them settled, and takings of which one stands there (none: not known).
#[derive(Clone)]
pub(super) struct Part {
    pub r: Reading,
    pub one: Vec<Act>,
}

/// Which acts stand where only some strike, each asked once.
type Known = std::cell::RefCell<BTreeMap<Act, bool>>;

impl Reading {
    /// Act `a`'s verdict; `Falls` for one not held.
    pub fn verdict(&self, a: Act) -> Verdict {
        match self.st.get(&a) {
            Some((true, _)) => Verdict::Stands,
            None if self.open.contains(&a) => Verdict::Open,
            _ => Verdict::Falls,
        }
    }

    /// The parts on `e` from `from` to before `to`, but those fallen, in key order.
    pub fn on(&self, e: E, from: Key, to: Key) -> impl DoubleEndedIterator<Item = Slot> + '_ {
        self.live.range((e, from)..(e, to)).map(|x| *x.1).inspect(|_| crate::count::walked(1))
    }

    /// `on`, as `s` reads it.
    fn seen<'a>(&'a self, p: &'a Parts, s: &impl Sight, e: E, from: Key, to: Key) -> impl DoubleEndedIterator<Item = Slot> + 'a {
        let all = s.fallen().then(|| p.ed(e).on.range((from, 0)..(to, 0)).map(|x| x.1).inspect(|_| crate::count::walked(1)));
        let live = (!s.fallen()).then(|| self.on(e, from, to));
        all.into_iter().flatten().chain(live.into_iter().flatten())
    }

    /// Whether what `e` gives just before `k`, read at `ts` (`None`: with every `until` counted as removed), meets `need`
    /// (spec/validity.md §1.4 Given, Strikes, Close, Making).
    pub fn has(&self, p: &Parts, s: &impl Sight, e: E, need: Need, k: Key, ts: Option<Ts>) -> bool {
        self.acting(p, s, e, k) && self.given(p, s, e, need, FIRST, k, ts, self.closers(p, e, k).collect())
    }

    /// Whether `e`'s actor holds roles just before `k`: made one, and not closed.
    pub fn acting(&self, p: &Parts, s: &impl Sight, e: E, k: Key) -> bool {
        let shut = |c: E| self.seen(p, s, c, FIRST, Key::start(k.ts)).any(|x| s.strikes(taking(x)));
        p.acting(e, k) && !p.ed(e).closer.is_some_and(shut)
    }

    #[allow(clippy::too_many_arguments)]
    /// `has` of `e`'s writes alone, those that take below `from` disregarded. `cuts`: undecided takings that would take from what
    /// asks besides.
    pub fn given(&self, p: &Parts, s: &impl Sight, e: E, need: Need, from: Key, k: Key, ts: Option<Ts>, mut cuts: Vec<Act>) -> bool {
        for x in self.seen(p, s, e, FIRST, k).rev() {
            let it = p.it(x);
            let met = need.met(super::parts::at(it.value.as_ref(), ts));
            if met && it.gives().is_some() && s.helps(giving(x)) {
                return !s.sure_of(&cuts);
            }
            if !met && it.takes() && it.key >= from {
                if s.strikes(taking(x)) {
                    return false;
                }
                cuts.push(taking(x));
            }
        }
        p.ed(e).record && need.met((ADMIN, ADMIN)) && !s.sure_of(&cuts)
    }

    /// The undecided closes of `e`'s actor before `k`.
    pub fn closers<'a>(&'a self, p: &'a Parts, e: E, k: Key) -> impl Iterator<Item = Act> + 'a {
        p.ed(e).closer.into_iter().flat_map(move |c| self.on(c, FIRST, Key::start(k.ts))).map(taking).filter(|&a| self.verdict(a) == Verdict::Open)
    }

    /// Per grant act `a` rests on, the ways it may be given: each by whom (none: a record grant), and the undecided takings that
    /// would shut it.
    fn ways(&self, p: &Parts, a: Act) -> Vec<Vec<(Option<Act>, Vec<Act>)>> {
        p.needs(a).map(|(e, need)| self.ways_on(p, a, e, need)).collect()
    }

    fn ways_on(&self, p: &Parts, a: Act, e: E, need: Need) -> Vec<(Option<Act>, Vec<Act>)> {
        let it = p.it(slot(a));
        let (k, ts, sure) = (it.key.first(), Some(it.ts()), By(|_| false, |x| self.verdict(x) == Verdict::Stands, false));
        let mut out = vec![];
        let mut cuts: Vec<Act> = self.later(p, &sure, a, e, need).collect();
        if !self.acting(p, &sure, e, k) || cuts.iter().any(|&x| sure.strikes(x)) {
            return out;
        }
        cuts.retain(|&x| self.verdict(x) == Verdict::Open);
        cuts.extend(self.closers(p, e, k));
        for x in self.on(e, FIRST, k).rev() {
            let it = p.it(x);
            let met = need.met(super::parts::at(it.value.as_ref(), ts));
            if met && it.gives().is_some() && self.verdict(giving(x)) != Verdict::Falls {
                out.push((Some(giving(x)), cuts.clone()));
            }
            if !met && it.takes() {
                match self.verdict(taking(x)) {
                    Verdict::Stands => return out,
                    Verdict::Open => cuts.push(taking(x)),
                    Verdict::Falls => {}
                }
            }
        }
        if p.ed(e).record && need.met((ADMIN, ADMIN)) {
            out.push((None, cuts));
        }
        out
    }

    /// The grants by which this, the open reading, tells sides apart, each with the undecided takings on it: one that surely was
    /// given, and that an undecided taking rests on. So a removed admin adds none, whomever they let in or take from.
    fn contested(&self, p: &Parts) -> BTreeMap<E, Vec<Act>> {
        let mut out: BTreeMap<E, Vec<Act>> = BTreeMap::new();
        let takings = || self.open.iter().copied().filter(|&a| strikes(p, a));
        let used: BTreeSet<E> = takings().flat_map(|a| p.needs(a).map(|x| x.0).filter(move |&e| !p.it(slot(a)).leave || p.it(slot(a)).hops.contains(&e))).flat_map(|e| [e].into_iter().chain(p.ed(e).closer)).collect();
        let sure = |e: E| p.ed(e).record || p.ed(e).close || self.on(e, FIRST, END).any(|x| p.it(x).gives().is_some() && self.verdict(giving(x)) == Verdict::Stands);
        for a in takings().filter(|&a| used.contains(&p.it(slot(a)).e)) {
            out.entry(p.it(slot(a)).e).or_default().push(a);
        }
        out.retain(|&e, _| sure(e));
        out
    }

    /// The sides told apart by each contested grant: those where one of the takings on it stands, and those where none does
    /// (spec/validity.md §5.3). A side is in one of each two. Cost: per contested grant, what is undecided and hangs on it.
    pub fn parts(&self, p: &Parts) -> Vec<Vec<Part>> {
        let two = |on: &Vec<Act>| [true, false].into_iter().filter_map(|taken| self.given_that(p, on, taken)).collect();
        self.contested(p).values().map(two).collect()
    }

    /// What surely stands, and what falls, on every side where one of the undecided takings `on` stands (`taken`), or none does.
    /// None: there is no such side. A taking may stand by trust alone, whatever strikes it: only of two that strike each other
    /// does one surely fall.
    fn given_that(&self, p: &Parts, on: &[Act], taken: bool) -> Option<Part> {
        let mut r = self.clone();
        // whether `x` shuts every way by which `a` may be given something it rests on
        let struck = |x: Act, a: Act| self.ways(p, a).iter().any(|n| n.iter().all(|w| w.1.contains(&x)));
        // one that strikes what it comes from may fall for that alone
        let own = |t: Act| {
            let (mut seen, mut todo) = (BTreeSet::new(), vec![t]);
            while let Some(a) = todo.pop() {
                if !seen.insert(a) {
                    continue;
                }
                for (g, cuts) in self.ways(p, a).into_iter().flatten() {
                    if cuts.contains(&t) {
                        return true;
                    }
                    todo.extend(g);
                }
                todo.extend((a == giving(slot(a)) && p.it(slot(a)).by_flag()).then_some(taking(slot(a))));
            }
            false
        };
        let mut todo: BTreeSet<Act> = on.iter().flat_map(|&a| p.readers(a)).chain(on.iter().copied()).collect();
        // of each of these one stands: which falls by that alone is asked once
        let mut some: Vec<Vec<Act>> = vec![];
        if taken {
            some.push(on.to_vec());
        } else {
            on.iter().for_each(|&a| r.settle(p, a, false));
        }
        let (mut up, mut down): (BTreeSet<Act>, BTreeSet<Act>) = (BTreeSet::new(), if taken { BTreeSet::new() } else { on.iter().copied().collect() });
        loop {
            while let Some(l) = some.pop() {
                let Some(&x) = l.first() else { continue };
                let each = |a: Act| l.iter().all(|&x| x != a && struck(x, a));
                let against: BTreeSet<Act> = self.ways(p, x).into_iter().flatten().flat_map(|w| w.1).filter(|&a| strikes(p, a) && each(a) && l.iter().all(|&x| struck(a, x))).collect();
                let given: Vec<Act> = p.readers(x).into_iter().filter(|&a| self.open.contains(&a) && !strikes(p, a) && each(a)).collect();
                for a in against.into_iter().chain(given).filter(|a| !down.contains(a)).collect::<Vec<_>>() {
                    down.insert(a);
                    r.settle(p, a, false);
                    todo.extend(p.readers(a));
                    todo.insert(a);
                }
            }
            let Some(a) = todo.pop_first() else { break };
            if !self.open.contains(&a) {
                continue;
            }
            let v = r.judge(p, a, u64::MAX);
            if v == Verdict::Stands && !up.contains(&a) && !(strikes(p, a) && own(a)) {
                up.insert(a);
                if !down.contains(&a) {
                    r.settle(p, a, true);
                }
                some.push(vec![a]);
                todo.extend(p.readers(a));
            } else if v == Verdict::Falls && !strikes(p, a) && down.insert(a) {
                r.settle(p, a, false);
                todo.extend(p.readers(a));
            }
            if up.intersection(&down).next().is_some() {
                return None;
            }
        }
        (!on.iter().all(|a| down.contains(a)) || !taken).then(|| Part { r, one: if taken { on.to_vec() } else { vec![] } })
    }

    /// The lowerings on `e` after `k` that would strike what needs `need` there and that `named` does not answer for.
    fn later<'a>(&'a self, p: &'a Parts, s: &impl Sight, a: Act, e: E, need: Need) -> impl Iterator<Item = Act> + 'a {
        let it = p.it(slot(a));
        // (a leave not named undoes nothing its remover named, whatever the lowering leaves)
        let any = it.leave && it.e == e;
        self.seen(p, s, e, it.key.last(), END).filter(move |&x| p.it(x).lowering() && (any || !need.met(p.it(x).after())) && !p.it(x).names(&it.id.0)).map(taking)
    }

    /// Whether `a` stands as `s` reads the acts; `against` reads them the other way, for a condition.
    fn holds(&self, p: &Parts, a: Act, s: &impl Sight, against: &impl Sight) -> bool {
        let it = p.it(slot(a));
        let (k, ts) = (it.key.first(), Some(it.ts()));
        p.needs(a).all(|(e, need)| self.has(p, s, e, need, k, ts) && !self.later(p, s, a, e, need).any(|x| s.strikes(x))) && {
            let bare = || !self.has(p, against, it.e, Need::Role(osis_base::Role::Read), k, ts);
            match a == giving(slot(a)) {
                true if it.finalize => bare(),
                true if it.by_flag() => s.helps(taking(slot(a))) || bare(),
                _ => true,
            }
        }
    }

    /// `a`'s verdict by its reasons, each act of rank `below` or more read as open.
    fn judge(&self, p: &Parts, a: Act, below: u64) -> Verdict {
        let is = |x: Act, up: bool| self.st.get(&x).is_some_and(|&(on, r)| on == up && r < below);
        // (one not held is on no grant, so none asks about it)
        let all = below < u64::MAX;
        let (sure, may) = (By(|x| is(x, true), |x| !is(x, false), all), By(|x| !is(x, false), |x| is(x, true), all));
        if self.holds(p, a, &sure, &may) {
            Verdict::Stands
        } else if self.holds(p, a, &may, &sure) {
            Verdict::Open
        } else {
            Verdict::Falls
        }
    }

    /// The undecided acts `a` waits on (spec/validity.md §1.5).
    fn waits(&self, p: &Parts, a: Act) -> BTreeSet<Act> {
        let it = p.it(slot(a));
        let (mut out, live) = (BTreeSet::new(), By(|_| false, |_| false, false));
        for (e, need) in p.needs(a) {
            if self.waits_on(p, it.key, e, need, &mut out) {
                out.extend(self.later(p, &live, a, e, need).filter(|x| self.open.contains(x)));
            }
        }
        // a condition: that its own lowering stands, or the grant gives nothing
        let word = self.verdict(taking(slot(a)));
        if a == giving(slot(a)) && (it.finalize || it.by_flag()) && word != Verdict::Stands {
            let (sure, may) = (By(|x| self.verdict(x) == Verdict::Stands, |x| self.verdict(x) != Verdict::Falls, false), By(|x| self.verdict(x) != Verdict::Falls, |x| self.verdict(x) == Verdict::Stands, false));
            let read = Need::Role(osis_base::Role::Read);
            let (k, ts) = (it.key.first(), Some(it.ts()));
            if self.has(p, &may, it.e, read, k, ts) {
                out.extend((word == Verdict::Open).then_some(taking(slot(a))));
                if !self.has(p, &sure, it.e, read, k, ts) {
                    self.waits_on(p, it.key, it.e, read, &mut out);
                }
            }
        }
        out
    }

    /// The undecided acts that decide whether `e` meets `need` just before `key`'s commit, into `out`; whether it may.
    fn waits_on(&self, p: &Parts, key: Key, e: E, need: Need, out: &mut BTreeSet<Act>) -> bool {
        let (k, ts) = (key.first(), Some(key.ts));
        if !p.acting(e, k) {
            return false;
        }
        let (mut may, mut cuts) = (false, vec![]);
        for x in p.ed(e).closer.into_iter().flat_map(|c| self.on(c, FIRST, Key::start(key.ts))) {
            match self.verdict(taking(x)) {
                Verdict::Stands => return false,
                Verdict::Open => cuts.push(taking(x)),
                Verdict::Falls => {}
            }
        }
        let mut give = |g: Option<Act>, cuts: &mut Vec<Act>| {
            may = true;
            out.extend(cuts.drain(..).chain(g));
        };
        for x in self.on(e, FIRST, k).rev() {
            let it = p.it(x);
            let met = need.met(super::parts::at(it.value.as_ref(), ts));
            if met && it.gives().is_some() {
                match self.verdict(giving(x)) {
                    Verdict::Stands => give(None, &mut cuts),
                    Verdict::Open => give(Some(giving(x)), &mut cuts),
                    Verdict::Falls => {}
                }
            }
            if !met && it.takes() {
                match self.verdict(taking(x)) {
                    Verdict::Stands => return may,
                    Verdict::Open => cuts.push(taking(x)),
                    Verdict::Falls => {}
                }
            }
        }
        if p.ed(e).record && need.met((ADMIN, ADMIN)) {
            give(None, &mut cuts);
        }
        may
    }

    /// Whether undecided taking `r` falls even with no other undecided act striking or failing a condition (spec/validity.md
    /// §1.5, 1).
    fn takes_own(&self, p: &Parts, r: Act) -> bool {
        !self.standing(p, r, &Known::default(), &|a| self.settled(a), &|x| x == r || self.verdict(x) == Verdict::Stands, None)
    }

    /// `a`'s settled verdict.
    fn settled(&self, a: Act) -> Option<bool> {
        match self.verdict(a) {
            Verdict::Open => None,
            v => Some(v == Verdict::Stands),
        }
    }

    /// Whether `a` stands where exactly the takings `strikes` holds strike and `fixed` acts are read so: its grounds are read
    /// back, as givers are earlier. `gives`: whether a grant may give a role, for a condition (none: no condition fails).
    fn standing(&self, p: &Parts, a: Act, known: &Known, fixed: &dyn Fn(Act) -> Option<bool>, strikes: &dyn Fn(Act) -> bool, gives: Option<&dyn Fn(Act) -> bool>) -> bool {
        let mut todo = vec![a];
        while let Some(&a) = todo.last() {
            if known.borrow().contains_key(&a) {
                todo.pop();
                continue;
            }
            // the givers met, not worked out yet
            let ask = std::cell::RefCell::new(vec![]);
            let helps = |x: Act| {
                fixed(x).or_else(|| known.borrow().get(&x).copied()).unwrap_or_else(|| {
                    ask.borrow_mut().push(x);
                    false
                })
            };
            let s = By(helps, strikes, true);
            let it = p.it(slot(a));
            let holds = p.needs(a).all(|(e, need)| self.has(p, &s, e, need, it.key.first(), Some(it.ts())) && !self.later(p, &s, a, e, need).any(|x| s.strikes(x)))
                && gives.is_none_or(|gives| a != giving(slot(a)) || !it.by_flag() || s.helps(taking(slot(a))) || !gives(a));
            let ask = ask.into_inner();
            if holds || ask.is_empty() {
                known.borrow_mut().insert(a, holds);
                todo.pop();
            } else {
                todo.extend(ask);
            }
        }
        known.borrow().get(&a) == Some(&true)
    }

    /// The trusted takings of loop `l` that stand (spec/validity.md §1.5, 2): all, where trust is at rest there, else the greatest
    /// set that defends itself.
    fn trusted(&self, p: &Parts, l: &[Act], trust: &Trust<'_>) -> Vec<Act> {
        let trusts = |a: Act| strikes(p, a) && (trust.trusts)(a);
        let mut set: Vec<Act> = l.iter().copied().filter(|&a| trusts(a)).collect();
        if set.is_empty() || self.at_rest(p, l, &set, &trusts) {
            return set;
        }
        // what the trusted takings take down gives them nothing
        let up = Known::default();
        let ground = |x: Act| self.verdict(x) == Verdict::Stands || x == taking(slot(x)) || self.standing(p, x, &up, &|_| None, &trusts, None);
        loop {
            // what is left standing by the set alone, and what stands where all that strikes
            let (left, held) = (Known::default(), Known::default());
            let mine = |x: Act| set.contains(&x) || self.verdict(x) == Verdict::Stands;
            let leaves = |x: Act| self.settled(x).unwrap_or_else(|| self.standing(p, x, &left, &|a| self.settled(a), &mine, None));
            let gives = |a: Act| {
                let it = p.it(slot(a));
                self.has(p, &By(leaves, mine, true), it.e, Need::Role(osis_base::Role::Read), it.key.first(), Some(it.ts()))
            };
            let fixed = |x: Act| self.settled(x).or_else(|| (!ground(x)).then_some(false));
            let keep: Vec<Act> = set.iter().copied().filter(|&a| self.standing(p, a, &held, &fixed, &leaves, Some(&gives))).collect();
            if keep.len() == set.len() {
                return keep;
            }
            set = keep;
        }
    }

    /// Whether, with loop `l`'s trusted takings `set` read as standing, every taking that stands in it, or strikes one of its acts
    /// or what gives to it, is trusted.
    fn at_rest(&self, p: &Parts, l: &[Act], set: &[Act], trusts: &dyn Fn(Act) -> bool) -> bool {
        let mut on = self.clone();
        for &a in set {
            on.settle(p, a, true);
        }
        let near: BTreeSet<Act> = set.iter().flat_map(|&a| p.readers(a)).filter(|x| on.open.contains(x)).collect();
        let none = |_: Act| false;
        on.work_out(p, &[], near, &Trust { trusts: &none, picks: &none });
        let new = |x: Act| strikes(p, x) && on.verdict(x) == Verdict::Stands && !trusts(x);
        let (mut seen, mut todo): (BTreeSet<Act>, Vec<Act>) = (l.iter().copied().collect(), l.to_vec());
        if l.iter().any(|&x| new(x)) {
            return false;
        }
        while let Some(a) = todo.pop() {
            let it = p.it(slot(a));
            let (k, ts) = (it.key.first(), Some(it.ts()));
            // (its own lowering is an admin's word for it)
            let mut up: Vec<Act> = if it.by_flag() && a == giving(slot(a)) { vec![taking(slot(a))] } else { vec![] };
            for (e, need) in p.needs(a).filter(|x| p.acting(x.0, k)) {
                let mut given = p.ed(e).record && need.met((ADMIN, ADMIN));
                for (_, x) in p.ed(e).on.range((FIRST, 0)..(k, 0)) {
                    let met = need.met(super::parts::at(p.it(*x).value.as_ref(), ts));
                    if met && p.it(*x).gives().is_some() {
                        given = true;
                        up.push(giving(*x));
                    } else if !met && given && new(taking(*x)) {
                        return false;
                    }
                }
                let shut = || p.ed(e).closer.into_iter().flat_map(|c| on.on(c, FIRST, Key::start(it.ts()))).any(|x| new(taking(x)));
                if given && (shut() || on.later(p, &By(|_| false, |_| false, false), a, e, need).any(new)) {
                    return false;
                }
            }
            todo.extend(up.into_iter().filter(|&x| seen.insert(x)));
        }
        true
    }

    // ---- keeping it ----

    fn settle(&mut self, p: &Parts, a: Act, stands: bool) {
        self.open.remove(&a);
        self.ask.remove(&a);
        self.st.insert(a, (stands, self.rank));
        self.rank += 1;
        self.follow_live(p, a);
    }

    fn put_open(&mut self, p: &Parts, a: Act) {
        self.open.insert(a);
        if strikes(p, a) {
            self.ask.insert(a);
        }
        self.follow_live(p, a);
    }

    /// Whether `a`'s part is among those on its grant with an act that has not fallen.
    fn follow_live(&mut self, p: &Parts, a: Act) {
        let it = p.it(slot(a));
        if it.acts(slot(a)).any(|x| self.verdict(x) != Verdict::Falls) {
            self.live.insert((it.e, it.key), slot(a));
        } else {
            self.live.remove(&(it.e, it.key));
        }
    }

    /// Opens `a`, with every act of a loop it was settled in, into `opened`.
    fn reopen(&mut self, p: &Parts, a: Act, opened: &mut Vec<Act>) {
        let mut todo = vec![a];
        while let Some(a) = todo.pop() {
            for l in self.in_loop.remove_key(&a) {
                for &x in self.loops.remove(&l).iter().flat_map(|l| l.0.iter()) {
                    self.in_loop.remove(&x, &l);
                    todo.push(x);
                }
            }
            if self.st.remove(&a).is_some() {
                self.put_open(p, a);
                opened.push(a);
            }
        }
    }

    /// Takes in what `p.due` says moved, nothing trusted. The acts it opened or settled.
    pub fn update(&mut self, p: &Parts) -> BTreeSet<Act> {
        let due = &p.due;
        let mut opened = vec![];
        for (a, (e, k)) in &due.gone {
            self.reopen(p, *a, &mut opened);
            self.st.remove(a);
            self.open.remove(a);
            self.ask.remove(a);
            self.live.remove(&(*e, *k));
        }
        for &a in &due.new {
            self.put_open(p, a);
        }
        opened.extend(&due.new);
        // open acts whose reasons moved but by an act opened: they may settle now
        let mut touched: BTreeSet<Act> = BTreeSet::new();
        for &a in &due.moved {
            self.look_again(p, a, &mut opened);
            touched.insert(a);
        }
        let mut k = 0;
        while let Some(&a) = opened.get(k) {
            k += 1;
            if self.open.contains(&a) {
                for x in p.readers(a) {
                    self.look_again(p, x, &mut opened);
                }
            }
        }
        let mut out: BTreeSet<Act> = opened.iter().copied().collect();
        let none = |_: Act| false;
        out.extend(self.work_out(p, &opened, touched, &Trust { trusts: &none, picks: &none }));
        out.extend(due.gone.keys());
        out
    }

    /// Takes in new acts `new` where that moves no act held: each settles by its reasons, and either none held reads one, or
    /// each falls and this is a reading `at_rest`, whose trusted takings are those that stand in it
    /// (notes/studies/removal-judgement.md, Why it holds). Without this a removed admin has all that hangs on whomever
    /// they strike read again at each act anybody makes. False: not so, and nothing is taken in.
    pub fn takes_in(&mut self, p: &Parts, new: &BTreeSet<Act>, at_rest: bool) -> bool {
        let mut next = self.clone();
        for &a in new {
            next.put_open(p, a);
        }
        next.work(p, new.clone());
        let apart = || new.iter().all(|&a| p.readers(a).is_subset(new));
        let all = |v: &dyn Fn(Verdict) -> bool| new.iter().all(|&a| v(next.verdict(a)));
        let ok = all(&|v| v != Verdict::Open) && (at_rest && all(&|v| v == Verdict::Falls) || apart());
        if ok {
            *self = next;
        }
        ok
    }

    /// Opens settled act `a` where its reasons of lower rank no longer settle it so.
    fn look_again(&mut self, p: &Parts, a: Act, opened: &mut Vec<Act>) {
        let Some(&(on, rank)) = self.st.get(&a) else { return };
        let v = if on { Verdict::Stands } else { Verdict::Falls };
        if self.in_loop.contains_key(&a) || self.judge(p, a, rank) != v {
            self.reopen(p, a, opened);
        }
    }

    /// Settles by their reasons `todo` and what follows. The open acts that read one it settled.
    ///
    /// In rounds: what reads many acts settled at once is judged once for all of them. Else each of k removals that
    /// fall has all that hangs on whom they strike judged again, beside the rest of the k.
    fn work(&mut self, p: &Parts, mut todo: BTreeSet<Act>) -> BTreeSet<Act> {
        let (mut near, mut round) = (BTreeSet::new(), BTreeSet::new());
        loop {
            if round.is_empty() {
                round = std::mem::take(&mut todo);
            }
            let Some(a) = round.pop_first() else { break };
            if !self.open.contains(&a) {
                continue;
            }
            let v = self.judge(p, a, u64::MAX);
            if v == Verdict::Open {
                continue;
            }
            self.settle(p, a, v == Verdict::Stands);
            for x in p.readers(a) {
                if self.open.contains(&x) {
                    near.insert(x);
                    todo.insert(x);
                }
            }
        }
        near
    }

    /// Settles what is open by its reasons, then loop by loop (spec/validity.md §1.5), from what was `opened` and the
    /// open acts `touched`: a loop comes to be worked out only where one of its acts was touched, or with an act opened
    /// it holds a taking that falls by itself or is trusted. The acts it settled.
    fn work_out(&mut self, p: &Parts, opened: &[Act], mut touched: BTreeSet<Act>, trust: &Trust<'_>) -> BTreeSet<Act> {
        let mut out = BTreeSet::new();
        let was = self.open.clone();
        let mut todo: BTreeSet<Act> = opened.iter().copied().chain(touched.iter().copied()).collect();
        let mut first = true;
        loop {
            touched.extend(self.work(p, std::mem::take(&mut todo)));
            let mut roots: BTreeSet<Act> = std::mem::take(&mut touched);
            if std::mem::take(&mut first) {
                for a in self.ask.iter().copied().collect::<Vec<_>>() {
                    if (trust.trusts)(a) || (trust.picks)(a) || self.takes_own(p, a) {
                        roots.insert(a);
                    } else {
                        self.ask.remove(&a);
                    }
                }
            }
            roots.retain(|a| self.open.contains(a));
            for l in self.bottoms(p, &roots) {
                let strikes = || l.iter().copied().filter(|&a| strikes(p, a));
                let mut to = false;
                let mut set: Vec<Act> = strikes().filter(|&r| self.takes_own(p, r)).collect();
                if set.is_empty() {
                    to = true;
                    set = self.trusted(p, &l, trust);
                }
                if set.is_empty() {
                    set = strikes().filter(|&r| (trust.picks)(r)).collect();
                }
                if set.is_empty() {
                    continue;
                }
                let id = self.rank;
                for &a in &l {
                    self.in_loop.insert(a, id);
                }
                self.loops.insert(id, (Arc::new(l), to));
                for a in set {
                    self.settle(p, a, to);
                    let near: Vec<Act> = p.readers(a).into_iter().filter(|x| self.open.contains(x)).collect();
                    todo.extend(near.iter().copied());
                    touched.extend(near);
                }
            }
            if todo.is_empty() {
                out.extend(was.iter().filter(|a| !self.open.contains(*a)));
                if !out.is_empty() {
                    self.ask = self.open.iter().copied().filter(|&a| strikes(p, a)).collect();
                }
                return out;
            }
        }
    }

    /// The loops reached from `roots` that wait on nothing outside themselves (Tarjan's, without recursion).
    fn bottoms(&self, p: &Parts, roots: &BTreeSet<Act>) -> Vec<Vec<Act>> {
        struct Node {
            num: usize,
            low: usize,
            to: Vec<Act>,
            next: usize,
            /// Its loop is known.
            done: bool,
        }
        let mut seen: BTreeMap<Act, Node> = BTreeMap::new();
        let (mut stack, mut out): (Vec<Act>, _) = (vec![], vec![]);
        for &r in roots {
            let mut call = vec![r];
            while let Some(&v) = call.last() {
                let n = seen.len();
                let node = seen.entry(v).or_insert_with(|| {
                    stack.push(v);
                    Node { num: n, low: n, to: self.waits(p, v).into_iter().collect(), next: 0, done: false }
                });
                if node.done {
                    call.pop();
                    continue;
                }
                if let Some(&u) = node.to.get(node.next) {
                    match seen.get(&u).map(|x| (x.low, x.done)) {
                        None => call.push(u),
                        Some((low, done)) => {
                            if let Some(node) = seen.get_mut(&v) {
                                node.next += 1;
                                node.low = if done { node.low } else { node.low.min(low) };
                            }
                        }
                    }
                    continue;
                }
                call.pop();
                if node.low == node.num {
                    let at = stack.iter().rposition(|&x| x == v).unwrap_or(0);
                    let l: BTreeSet<Act> = stack.split_off(at).into_iter().collect();
                    let shut = l.iter().filter_map(|x| seen.get(x)).all(|n| n.to.iter().all(|y| l.contains(y)));
                    for x in &l {
                        if let Some(n) = seen.get_mut(x) {
                            n.done = true;
                        }
                    }
                    if shut {
                        out.push(l.into_iter().collect());
                    }
                }
            }
        }
        out
    }

    /// This, an open reading, settled on under `trust` from what is undecided in it: that reading, and the loops
    /// trust settled (spec/validity.md §5.1).
    pub fn under(&self, p: &Parts, trust: &Trust<'_>) -> (Reading, Vec<Vec<Act>>) {
        let mut own = self.clone();
        let all: Vec<Act> = self.open.iter().copied().collect();
        own.ask = all.iter().copied().filter(|&a| strikes(p, a)).collect();
        own.work_out(p, &all, BTreeSet::new(), trust);
        let decided = own.loops.iter().filter(|(id, l)| l.1 && !self.loops.contains_key(*id)).map(|x| x.1 .0.to_vec()).collect();
        (own, decided)
    }

    /// The open forks (spec/validity.md §1.5, 3), each its takings.
    pub fn forks(&self, p: &Parts) -> Vec<Vec<Act>> {
        let roots = self.open.iter().copied().collect();
        self.bottoms(p, &roots)
    }

}

/// Whether `a` is a taking.
fn strikes(p: &Parts, a: Act) -> bool {
    a == taking(slot(a)) && p.it(slot(a)).takes()
}
