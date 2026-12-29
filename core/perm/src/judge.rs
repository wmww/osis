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
//! everything afresh would have it (`tests/it/live.rs`).

use crate::parts::{giving, slot, taking, Act, Dated, Ground, Item, Key, Need, Parts, Slot, Who, E, END, FIRST, RECORD};
use osis_base::flat::{Map, Set, SetMap};
use crate::auth::{Auth, Says};
use osis_base::{ActorId, CommitId, Role, SuccessionId, Tid, Ts};
use std::cell::RefCell;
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

/// A `Sight` that words are asked of.
pub(super) trait Hears: Sight {
    /// Whether vouch `v` may speak for what `x` is.
    fn heeds(&self, _v: Slot, _x: &Asks<'_>) -> bool {
        true
    }
    /// How the words of what may strike a list's own lowering are read: as a strike is. None: each stands.
    fn other(&self) -> Option<Box<dyn Hears + '_>>;
    /// The words answered so far, or an act the same two questions would be asked of again for each lowering.
    fn told(&self) -> &Told;
}

/// What is asked of a part once: whether its word for a commit stands, by its writer's role there, and whether it is its
/// author's at a level.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Asked {
    Word(Slot, CommitId, Role),
    Mine(Slot, Role, Need),
}

pub(super) type Told = RefCell<BTreeMap<Asked, bool>>;

/// A set of acts: those that help, or those that strike.
type Acts<'a> = &'a dyn Fn(Act) -> bool;

/// Whether a vouch may speak for what asks.
type Heeds<'a> = &'a dyn Fn(Slot, &Asks<'_>) -> bool;

/// Acts that stand, and acts that may: what helps on the one side strikes on the other.
pub(super) struct Two<'a> {
    up: Acts<'a>,
    may: Acts<'a>,
    all: bool,
    one: &'a [Act],
    /// Of what is read as may be, and as surely.
    told: (Told, Told),
}

/// `Two` read as helps what is asked (`.1`), or as hinders it.
pub(super) struct Read<'a>(&'a Two<'a>, bool);

impl<'a> Two<'a> {
    pub fn new(up: Acts<'a>, may: Acts<'a>, all: bool, one: &'a [Act]) -> Two<'a> {
        Two { up, may, all, one, told: Default::default() }
    }
    pub fn sure(&'a self) -> Read<'a> {
        Read(self, false)
    }
    pub fn may(&'a self) -> Read<'a> {
        Read(self, true)
    }
}

impl Sight for Read<'_> {
    fn helps(&self, a: Act) -> bool {
        if self.1 { (self.0.may)(a) } else { (self.0.up)(a) }
    }
    fn strikes(&self, a: Act) -> bool {
        if self.1 { (self.0.up)(a) } else { (self.0.may)(a) }
    }
    fn fallen(&self) -> bool {
        self.0.all
    }
    fn sure_of(&self, cuts: &[Act]) -> bool {
        self.1 && !self.0.one.is_empty() && self.0.one.iter().all(|a| cuts.contains(a))
    }
}

impl Hears for Read<'_> {
    fn other(&self) -> Option<Box<dyn Hears + '_>> {
        Some(Box::new(Read(self.0, !self.1)))
    }
    fn told(&self) -> &Told {
        if self.1 { &self.0.told.0 } else { &self.0.told.1 }
    }
}

/// Acts read each its own way, the rest as `other` says.
struct By<'a> {
    helps: Acts<'a>,
    strikes: Acts<'a>,
    heeds: Option<Heeds<'a>>,
    other: Option<&'a dyn Hears>,
    told: Told,
}

impl Sight for By<'_> {
    fn helps(&self, a: Act) -> bool {
        (self.helps)(a)
    }
    fn strikes(&self, a: Act) -> bool {
        (self.strikes)(a)
    }
    fn fallen(&self) -> bool {
        true
    }
}

impl Hears for By<'_> {
    fn heeds(&self, v: Slot, x: &Asks<'_>) -> bool {
        self.heeds.is_none_or(|f| f(v, x))
    }
    fn other(&self) -> Option<Box<dyn Hears + '_>> {
        self.other.map(|o| Box::new(o) as Box<dyn Hears + '_>)
    }
    fn told(&self) -> &Told {
        &self.told
    }
}

impl Sight for &dyn Hears {
    fn helps(&self, a: Act) -> bool {
        (**self).helps(a)
    }
    fn strikes(&self, a: Act) -> bool {
        (**self).strikes(a)
    }
    fn fallen(&self) -> bool {
        (**self).fallen()
    }
    fn sure_of(&self, cuts: &[Act]) -> bool {
        (**self).sure_of(cuts)
    }
}

impl Hears for &dyn Hears {
    fn heeds(&self, v: Slot, x: &Asks<'_>) -> bool {
        (**self).heeds(v, x)
    }
    fn other(&self) -> Option<Box<dyn Hears + '_>> {
        (**self).other()
    }
    fn told(&self) -> &Told {
        (**self).told()
    }
}

/// What a word is asked for (spec/validity.md §1.7).
pub(super) struct Asks<'a> {
    /// The commits by which a list names it: its own, first, and those of the snapshots carrying it.
    pub names: &'a [CommitId],
    pub on: Tid,
    pub role: Role,
    pub class: Class,
    /// Whose it is and its date, for a word against a succession.
    pub author: ActorId,
    pub ts: Ts,
    /// With what role on its thing another actor may speak for it against one.
    pub other: Role,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Class {
    /// An act or a purge request: each word falls to a later lowering of its writer against which none stands for the same.
    Asked,
    /// Other content: a list's word is for good, a vouch's falls with the vouch.
    Kept,
    /// Words or a snapshot, for which no vouch speaks against a lowering.
    Listed,
}

#[derive(Clone, Default)]
pub(super) struct Reading {
    /// Per settled act, whether it stands, and its rank.
    st: Map<Act, (bool, u64)>,
    pub open: Set<Act>,
    /// Per grant, the parts on it with an act that has not fallen.
    live: Map<(E, Key), Slot>,
    /// The loops worked out, each its acts and what settled it.
    loops: Map<u64, (Arc<Vec<Act>>, Rule)>,
    in_loop: SetMap<Act, u64>,
    rank: u64,
}

/// What settled a loop (spec/validity.md §1.5): takings in it that fall by themselves, those trusted or chosen, or those that
/// fall read either way.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rule {
    Own,
    Trust,
    Either,
}

/// Undecided acts that all wait on each other, and none on another; and per act, those that wait on it.
struct Loop {
    acts: Vec<Act>,
    waits: BTreeSet<(Act, Act)>,
}

impl Loop {
    fn near(&self, a: Act) -> impl Iterator<Item = Act> + '_ {
        self.waits.range((a, 0)..=(a, Act::MAX)).map(|x| x.1)
    }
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
type Known = RefCell<BTreeMap<Act, bool>>;

/// How acts are read to say which stand (`Reading::standing`): `fixed` ones so, the takings `strikes` holds striking.
/// `heeds`, `other`: as `Sight`'s.
struct Where<'a> {
    fixed: &'a dyn Fn(Act) -> Option<bool>,
    strikes: Acts<'a>,
    heeds: Option<Heeds<'a>>,
    other: Option<&'a dyn Hears>,
}

/// What may stand or fall with others: an act, in one of its ways (`Ground::adds`); the word of a part for one (its part) against a lowering; and one by which a
/// part is its author's, which another actor's role on the thing upholds as the first, and the same actor's does not need.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Node {
    Act(Act, bool),
    Word(Slot, Slot),
    Own(Slot, Role, Need),
}

/// How a node may be given one grant it rests on, none of it shut for certain: the undecided lowerings since that would strike
/// it, then the grant's givings from the last on (none: its record), each with the undecided takings after it and before the one
/// listed before. No giving: it is not given.
#[derive(Default)]
struct Ways {
    later: Vec<Act>,
    given: Vec<(Vec<Act>, Option<Act>)>,
}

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
    fn seen<'a>(&'a self, p: &'a Parts, s: &(impl Sight + ?Sized), e: E, from: Key, to: Key) -> impl DoubleEndedIterator<Item = Slot> + 'a {
        let all = s.fallen().then(|| p.ed(e).on.range((from, 0)..(to, 0)).map(|x| x.1).inspect(|_| crate::count::walked(1)));
        let live = (!s.fallen()).then(|| self.on(e, from, to));
        all.into_iter().flatten().chain(live.into_iter().flatten())
    }

    /// Whether what `e` gives just before `k` meets `need` (spec/validity.md §1.4 Given, Strikes), for `who`.
    pub fn has(&self, p: &Parts, s: &(impl Sight + ?Sized), e: E, need: Need, k: Key, who: Who<'_>) -> bool {
        self.given(p, s, e, need, k, who, vec![])
    }

    #[allow(clippy::too_many_arguments)]
    /// `has`; `cuts`: undecided takings that would take from what asks besides.
    pub fn given(&self, p: &Parts, s: &(impl Sight + ?Sized), e: E, need: Need, k: Key, who: Who<'_>, mut cuts: Vec<Act>) -> bool {
        for x in self.seen(p, s, e, FIRST, k).rev() {
            let it = p.it(x);
            if need.met(it.after()) {
                if it.gives().is_some() && s.helps(giving(x)) {
                    return !s.sure_of(&cuts);
                }
            } else if let Some(a) = ends(it, x, need, who) {
                if s.strikes(a) {
                    return false;
                }
                cuts.push(a);
            }
        }
        p.ed(e).record && need.met(RECORD) && !s.sure_of(&cuts)
    }

    /// The acts settled as standing, and those not fallen.
    fn up(&self) -> impl Fn(Act) -> bool + '_ {
        |a| self.verdict(a) == Verdict::Stands
    }
    fn may(&self) -> impl Fn(Act) -> bool + '_ {
        |a| self.verdict(a) != Verdict::Falls
    }

    /// The grant `n` rests on, with what it needs there.
    fn rests(&self, p: &Parts, n: Node) -> Option<(E, Need)> {
        match n {
            Node::Act(a, _) if p.it(slot(a)).answer() => None,
            Node::Act(a, adds) => Some((p.it(slot(a)).by, ground(p, a, adds)?.need)),
            Node::Word(w, _) => Some((p.it(w).by, Need::Role(Role::Admin))),
            Node::Own(..) => None,
        }
    }

    /// How `n` may be given `e`. `s`: these verdicts read as surely, and as may be.
    fn ways(&self, p: &Parts, s: &Two<'_>, n: Node, e: E, need: Need) -> Ways {
        let (w, x) = match n {
            Node::Act(a, _) => (slot(a), slot(a)),
            Node::Word(w, x) => (w, x),
            Node::Own(..) => return Ways::default(),
        };
        let (it, x) = (p.it(w), p.it(x).asks());
        let (k, sure, may) = (it.key.first(), s.sure(), s.may());
        let list = matches!(n, Node::Word(..)) && !it.idle();
        let mut out = Ways::default();
        for r in self.later(p, &may, it, e, need, matches!(n, Node::Act(..))).filter(|&r| may.helps(r)) {
            if list && !self.said(p, &may, slot(r), &it.asks()) || self.said(p, &sure, slot(r), &x) {
                continue;
            }
            if self.verdict(r) == Verdict::Stands && !self.said(p, &may, slot(r), &x) && (!list || self.said(p, &sure, slot(r), &it.asks())) {
                return Ways::default();
            }
            out.later.push(r);
        }
        if list {
            out.given.push((vec![], None));
            return out;
        }
        out.given = self.givings(p, e, need, k, it.who());
        out
    }

    /// `Ways::given`, of what gives `e` before `k`.
    fn givings(&self, p: &Parts, e: E, need: Need, k: Key, who: Who<'_>) -> Vec<(Vec<Act>, Option<Act>)> {
        let mut out = vec![];
        let mut cuts: Vec<Act> = vec![];
        for x in self.on(e, FIRST, k).rev() {
            let it = p.it(x);
            let met = need.met(it.after());
            if met && it.gives().is_some() && self.verdict(giving(x)) != Verdict::Falls {
                out.push((std::mem::take(&mut cuts), Some(giving(x))));
            }
            if let Some(a) = ends(it, x, need, who).filter(|_| !met) {
                match self.verdict(a) {
                    Verdict::Stands => return out,
                    Verdict::Open => cuts.push(a),
                    Verdict::Falls => {}
                }
            }
        }
        if p.ed(e).record && need.met(RECORD) {
            out.push((cuts, None));
        }
        out
    }

    /// The words by which lowering `r` may not strike act `x`, but those that fall for certain.
    fn words(&self, p: &Parts, s: &Two<'_>, r: Act, x: Slot) -> Vec<Node> {
        let (it, may) = (p.it(x), s.may());
        self.speaking(p, slot(r), &it.asks()).filter(|&w| self.keeps(p, &may, w, &it.asks())).map(|w| Node::Word(w, x)).collect()
    }

    /// What `n`'s being its author's may hang on: the words for it, each with what it hangs on in turn.
    fn signing(&self, p: &Parts, s: &Two<'_>, n: Node) -> Vec<Node> {
        if let Node::Act(a, _) = n && p.it(slot(a)).answer() {
            let may = s.may();
            return self.answers(p, slot(a)).filter(|&w| self.keeps(p, &may, w, &p.it(w).asks())).map(|w| Node::Word(w, w)).collect();
        }
        let (w, l) = match n {
            Node::Act(a, adds) => (slot(a), level(p, a, adds)),
            Node::Word(w, _) if p.it(w).idle() => (w, Role::Admin),
            Node::Word(..) => return vec![],
            Node::Own(w, l, _) => (w, l),
        };
        let it = p.it(w);
        let need = self.dated_need(p, n);
        if self.mine(p, &s.sure(), w, l, need) {
            return vec![];
        }
        let x = it.asks();
        let words = it.auth(l).asks().into_iter().flat_map(|c| self.spoken_of(p, &c, &x).map(|v| (c, v)).collect::<Vec<_>>());
        words.filter(|(c, v)| self.own_word(p, &s.may(), *v, c, &x, l, need)).flat_map(|(_, v)| if p.it(v).author == x.author { vec![Node::Own(v, l, need)] } else { vec![Node::Word(v, w)] }).collect()
    }

    /// The words by which answer `a` may stand.
    fn answers<'a>(&self, p: &'a Parts, a: Slot) -> impl Iterator<Item = Slot> + use<'a> {
        let it = p.it(a);
        let of: Vec<Slot> = it.dated.map(|d| p.against.of(&(d.by, d.on)).iter().copied().collect()).unwrap_or_default();
        of.into_iter().inspect(|_| crate::count::walked(1))
    }

    /// What the date of a succession needs to take what makes `n` its author's.
    fn dated_need(&self, p: &Parts, n: Node) -> Need {
        match n {
            Node::Act(a, adds) => ground(p, a, adds).map_or(Need::Role(Role::Admin), |g| g.dated),
            Node::Word(..) => Need::Role(Role::Admin),
            Node::Own(_, _, need) => need,
        }
    }

    /// The takings by a succession's date, and the answers, that may make `n` its author's no more.
    fn dates(&self, p: &Parts, n: Node) -> Vec<Act> {
        let (w, l) = match n {
            Node::Act(a, adds) => (slot(a), level(p, a, adds)),
            Node::Word(w, _) if p.it(w).against.is_some() => (w, Role::Admin),
            Node::Word(..) => return vec![],
            Node::Own(w, l, _) => (w, l),
        };
        let (it, need) = (p.it(w), self.dated_need(p, n));
        let all = it.auth(l).dated(it.received).into_iter().map(|by| (by, need)).chain(it.auth(l).before(it.received).into_iter().map(|by| (by, Need::Words)));
        all.filter_map(|(by, need)| p.dated.get(&Dated { by, on: it.on, need })).filter(|&&x| p.it(x).could).map(|&x| taking(x)).collect()
    }

    /// Those of `dates` that `n`'s being its author's still hangs on: none where it surely is, by other keys or a word.
    fn waits_dates(&self, p: &Parts, s: &Two<'_>, n: Node) -> Vec<Act> {
        let (w, l) = match n {
            Node::Act(a, adds) => (slot(a), level(p, a, adds)),
            Node::Word(w, _) => (w, Role::Admin),
            Node::Own(w, l, _) => (w, l),
        };
        let all = self.dates(p, n);
        if all.is_empty() || self.mine(p, &s.sure(), w, l, self.dated_need(p, n)) { vec![] } else { all }
    }

    /// The grants by which this, the open reading, tells sides apart, each with the undecided takings on it: one that surely was
    /// given, and that an undecided taking rests on. So a revoked admin adds none, whomever they let in or take from.
    fn contested(&self, p: &Parts) -> BTreeMap<E, Vec<Act>> {
        let mut out: BTreeMap<E, Vec<Act>> = BTreeMap::new();
        let takings = || self.open.iter().copied().filter(|&a| strikes(p, a));
        let used: BTreeSet<E> = takings().filter(|&a| !p.it(slot(a)).leave && !p.it(slot(a)).answer()).map(|a| p.it(slot(a)).by).collect();
        let sure = |e: E| p.ed(e).record || self.on(e, FIRST, END).any(|x| p.it(x).gives().is_some() && self.verdict(giving(x)) == Verdict::Stands);
        for a in takings().filter(|&a| a == taking(slot(a)) && used.contains(&p.it(slot(a)).e)) {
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
        let (up, may) = (self.up(), self.may());
        let s = &Two::new(&up, &may, false, &[]);
        let ways = |n: Node| self.rests(p, n).into_iter().map(move |(e, need)| self.ways(p, s, n, e, need));
        // the ways an act may stand on some side
        let nodes = |a: Act| p.grounds(a).filter(move |g| self.holds_by(p, a, g, s, true)).map(move |g| Node::Act(a, g.adds));
        // whether `x` shuts every way by which `a`, standing as `n` says, may be given something it rests on
        let struck = |x: Act, a: Act, n: Node| ways(n).any(|w| w.given.first().is_none_or(|g| g.0.contains(&x)) || w.later.contains(&x) && self.words(p, s, x, slot(a)).is_empty());
        // one that strikes what it comes from may fall for that alone
        let own = |t: Act| {
            let (mut seen, mut todo) = (BTreeSet::new(), nodes(t).collect::<Vec<Node>>());
            while let Some(n) = todo.pop() {
                if !seen.insert(n) {
                    continue;
                }
                todo.extend(self.signing(p, s, n));
                if self.waits_dates(p, s, n).contains(&t) {
                    return true;
                }
                let x = match n {
                    Node::Act(a, _) => slot(a),
                    Node::Word(_, x) | Node::Own(x, ..) => x,
                };
                for w in ways(n).filter(|w| !w.given.is_empty()) {
                    if w.later.iter().chain(w.given.iter().flat_map(|g| &g.0)).any(|&c| c == t) {
                        return true;
                    }
                    todo.extend(w.later.iter().flat_map(|&c| self.words(p, s, c, x)));
                    // (what stands on every side falls for nothing)
                    todo.extend(w.given.iter().filter_map(|g| g.1).filter(|&g| self.verdict(g) != Verdict::Stands).flat_map(nodes));
                }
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
        // the ways that one of those shuts whichever it is: an act falls once each of its ways does
        let mut shut: BTreeSet<Node> = BTreeSet::new();
        loop {
            while let Some(l) = some.pop() {
                let Some(&x) = l.first() else { continue };
                let each = |a: Act, n: Node| l.iter().all(|&x| x != a && struck(x, a, n));
                let every = |a: Act, ok: &dyn Fn(Node) -> bool| nodes(a).all(ok);
                let against: BTreeSet<Act> = nodes(x).flat_map(&ways).flat_map(|w| w.later.into_iter().chain(w.given.into_iter().flat_map(|g| g.0))).filter(|&a| strikes(p, a) && every(a, &|n| each(a, n)) && l.iter().all(|&x| every(x, &|n| struck(a, x, n)))).collect();
                for a in against.into_iter().filter(|a| !down.contains(a)).collect::<Vec<_>>() {
                    down.insert(a);
                    r.settle(p, a, false);
                    todo.extend(p.readers(a));
                    todo.insert(a);
                }
                for a in p.readers(x).into_iter().filter(|&a| self.open.contains(&a) && !strikes(p, a)) {
                    for n in nodes(a).filter(|&n| each(a, n)) {
                        shut.insert(n);
                        todo.insert(a);
                    }
                }
            }
            let Some(a) = todo.pop_first() else { break };
            if !self.open.contains(&a) {
                continue;
            }
            let read = [r.up_in(p, a, &shut, true), r.up_in(p, a, &shut, false)];
            let v = match read {
                // (by a way that is shut)
                [true, _] => return None,
                [_, false] => Verdict::Falls,
                _ => r.judge(p, a, u64::MAX),
            };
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

    /// Whether act `a` surely stands in one of the ways `shut` holds (`is`), or may in another.
    fn up_in(&self, p: &Parts, a: Act, shut: &BTreeSet<Node>, is: bool) -> bool {
        let (up, may) = (self.up(), self.may());
        let s = Two::new(&up, &may, false, &[]);
        p.grounds(a).filter(|g| shut.contains(&Node::Act(a, g.adds)) == is).any(|g| self.holds_by(p, a, &g, &s, !is))
    }

    /// The lowerings on `e` later than `it` that would strike what needs `need` there, but for a word. `own`: `it` itself asks.
    fn later<'a>(&'a self, p: &'a Parts, s: &(impl Sight + ?Sized), it: &'a Item, e: E, need: Need, own: bool) -> impl Iterator<Item = Act> + 'a {
        // (what a self-revoke asks for is taken by any, whatever that leaves, but by one with its list)
        let any = own && it.leave && it.e == e;
        self.seen(p, s, e, it.key.last(), END).filter(move |&x| p.it(x).lowering() && p.it(x).id.0 != it.id.0 && (any && !(p.it(x).leave && p.it(x).list == it.list) || !any && !need.met(p.it(x).after()))).map(|x| takes_acts(p, x))
    }

    /// Whether a later lowering on `e` strikes what `x` asks for, which `it` holds and needs `need` there.
    pub fn struck(&self, p: &Parts, s: &(impl Hears + ?Sized), it: &Item, e: E, need: Need) -> bool {
        self.later(p, s, it, e, need, true).any(|r| s.strikes(r) && !self.said(p, s, slot(r), &it.asks()))
    }

    /// The parts that speak for `x` against lowering `r` (spec/validity.md §1.7): it, where its list names it, and vouches.
    pub fn speaking<'a>(&self, p: &'a Parts, r: Slot, x: &'a Asks<'_>) -> impl Iterator<Item = Slot> + 'a {
        let it = p.it(r);
        let vouches = x.names.iter().filter(|_| x.class != Class::Listed).flat_map(move |c| p.vouched.of(&(it.id.0, *c)).iter().copied().collect::<Vec<_>>());
        let vouches = vouches.inspect(|_| crate::count::walked(1)).filter(move |&v| p.it(v).on == x.on && it.key < p.it(v).key);
        x.names.iter().any(|c| it.names(c)).then_some(r).into_iter().chain(vouches)
    }

    /// Whether a word stands by which lowering `r` does not strike `x`.
    pub fn said(&self, p: &Parts, s: &(impl Hears + ?Sized), r: Slot, x: &Asks<'_>) -> bool {
        self.speaking(p, r, x).any(|w| self.keeps(p, s, w, x))
    }

    /// Whether the word of `w` for `x` stands: its writer had what `x` needs, and no lowering since struck that but one against
    /// which a word for `x` stands. A list speaks where its lowering stands, so what strikes that asks after no word of it.
    pub fn keeps(&self, p: &Parts, s: &(impl Hears + ?Sized), w: Slot, x: &Asks<'_>) -> bool {
        let it = p.it(w);
        let list = !it.idle();
        if list && x.class != Class::Asked {
            return true;
        }
        if !list && !s.heeds(w, x) {
            return false;
        }
        let own;
        let x = if x.class == Class::Kept {
            own = Asks { names: std::slice::from_ref(&it.id.0), class: Class::Listed, ..*x };
            &own
        } else {
            x
        };
        let Some(c) = x.names.first() else { return false };
        let at = Asked::Word(w, *c, x.role);
        if let Some(&v) = s.told().borrow().get(&at) {
            return v;
        }
        let need = Need::Role(x.role);
        // whether lowering `r` takes the list's own with it but for a word
        let with = |r: Act| !list || {
            let own = it.asks();
            match s.other() {
                Some(o) => self.said(p, &*o, slot(r), &own),
                None => self.speaking(p, slot(r), &own).next().is_some(),
            }
        };
        // (names go by hash, so none speaks for itself; else what is asked again on the way does not hold)
        s.told().borrow_mut().insert(at, false);
        let v = (list || self.mine(p, s, w, x.role, Need::Role(x.role)) && self.has(p, s, it.by, need, it.key.first(), it.who())) && !self.later(p, s, it, it.by, need, false).any(|r| s.strikes(r) && with(r) && !self.said(p, s, slot(r), x));
        s.told().borrow_mut().insert(at, v);
        v
    }

    /// The words that name `x` against succession `c`.
    pub fn spoken_of<'a>(&self, p: &'a Parts, c: &SuccessionId, x: &Asks<'a>) -> impl Iterator<Item = Slot> + use<'a> {
        let on = x.on;
        let of: Vec<Slot> = x.names.first().map(|n| p.vouched.of(&((*c).into(), *n)).iter().copied().collect()).unwrap_or_default();
        of.into_iter().inspect(|_| crate::count::walked(1)).filter(move |&w| p.it(w).on == on)
    }

    /// Whether word `w` against succession `c` stands for `x` at level `l` (spec/actors.md §5.2).
    ///
    /// Invariant (security): whoever writes a thing, the public maybe, lends an actor's name to nothing made up by replaced keys after they
    /// were: that takes an admin, who may let in anybody as it is.
    /// `need`: by what a succession's date takes that, and so its author's own word for it.
    #[allow(clippy::too_many_arguments)]
    pub fn own_word(&self, p: &Parts, s: &(impl Hears + ?Sized), w: Slot, c: &SuccessionId, x: &Asks<'_>, l: Role, need: Need) -> bool {
        if p.it(w).author == x.author {
            return self.mine(p, s, w, l, need);
        }
        let before = p.actors.succession(c).is_some_and(|s| x.ts < s.ts);
        self.keeps(p, s, w, &Asks { role: if before { x.other.max(l) } else { Role::Admin }, class: if x.class == Class::Listed { Class::Asked } else { x.class }, ..*x })
    }

    /// Whether held part `w` is its author's at level `l` (spec/actors.md §4.2), a succession's date taking it by `need`.
    pub fn mine(&self, p: &Parts, s: &(impl Hears + ?Sized), w: Slot, l: Role, need: Need) -> bool {
        let it = p.it(w);
        let at = Asked::Mine(w, l, need);
        if let Some(&v) = s.told().borrow().get(&at) {
            return v;
        }
        s.told().borrow_mut().insert(at, false);
        let v = self.authored(p, s, it.auth(l), it.received, &it.asks(), l, need);
        s.told().borrow_mut().insert(at, v);
        v
    }

    /// Those it does not get past.
    pub fn lacks(&self, p: &Parts, s: &(impl Hears + ?Sized), w: Slot, l: Role, need: Need) -> BTreeSet<SuccessionId> {
        let it = p.it(w);
        it.auth(l).lacks(it.received, &mut Asking { r: self, p, s, x: &it.asks(), l, need })
    }

    /// Whether what `x` asks for is its author's at level `l`, by `auth`, the words for it and what may take it by its date.
    #[allow(clippy::too_many_arguments)]
    pub fn authored(&self, p: &Parts, s: &(impl Hears + ?Sized), auth: &Auth, received: u64, x: &Asks<'_>, l: Role, need: Need) -> bool {
        auth.holds(received, &mut Asking { r: self, p, s, x, l, need })
    }

    /// Whether succession `c` is answered on `on` for what needs `role` of a word (spec/actors.md §5.3), read as what strikes.
    pub fn is_answered(&self, p: &Parts, s: &(impl Hears + ?Sized), c: &SuccessionId, on: Tid, role: Role) -> bool {
        if let Some(&x) = p.dated.get(&Dated { by: *c, on, need: Need::Words }) && p.it(x).could && s.strikes(taking(x)) {
            return true;
        }
        let at = (*c, on);
        let of = p.against.of(&at);
        if p.deaf || of.is_empty() || role == Role::Admin && p.dated.contains_key(&Dated { by: *c, on, need: Need::Words }) {
            return false;
        }
        // (for content alone, which nothing rests on)
        let f = p.actors.succession(c).map(|c| c.actor);
        let by = |s: &dyn Hears| of.iter().any(|&w| {
            let as_role = |role: Role| self.keeps(p, s, w, &Asks { role, ..p.it(w).asks() });
            as_role(Role::Admin) || role < Role::Admin && Some(p.it(w).author) == f && as_role(role)
        });
        s.other().is_none_or(|o| by(&*o))
    }

    /// Whether succession `d.by` of `f` takes `d` by its date (spec/actors.md §4.2), read as what strikes.
    pub fn takes_by_date(&self, p: &Parts, s: &(impl Hears + ?Sized), f: &ActorId, d: Dated) -> bool {
        if let Some(&x) = p.dated.get(&d) {
            return s.strikes(taking(x));
        }
        // (asked for content alone, which nothing rests on, it is no act that is kept)
        let Some((e, it)) = p.grant(f, &d.on).and_then(|e| Some((e, p.as_dated(d, *f, e)?))) else { return false };
        let holds = |s: &dyn Hears| self.has(p, s, e, d.need, it.key.first(), it.who()) && !self.struck(p, &s, &it, e, d.need);
        s.other().is_none_or(|o| holds(&*o))
    }

    /// Whether `a` stands as `s` reads the acts, surely or as may be.
    fn holds(&self, p: &Parts, a: Act, s: &Two<'_>, may: bool) -> bool {
        p.grounds(a).any(|g| self.holds_by(p, a, &g, s, may))
    }

    /// The same, in the way `g`.
    fn holds_by(&self, p: &Parts, a: Act, g: &Ground, s: &Two<'_>, may: bool) -> bool {
        self.rests_on(p, &Read(s, may), slot(a), g)
    }

    /// Whether self-revoke `r` strikes what its author did that needed `role`, but for a word.
    pub fn holds_for(&self, p: &Parts, s: &(impl Hears + ?Sized), r: Slot, role: Role) -> bool {
        let (it, need) = (p.it(r), Need::Role(role));
        self.mine(p, s, r, Role::Admin, Need::Role(Role::Sync)) && self.has(p, s, it.by, need, it.key.first(), it.who()) && !self.struck(p, s, it, it.by, need)
    }

    /// Whether part `x` is its author's, whose grant gives what `g` needs and gives it still; or an answer that a word upholds.
    fn rests_on(&self, p: &Parts, s: &impl Hears, x: Slot, g: &Ground) -> bool {
        let it = p.it(x);
        if it.answer() {
            return self.answers(p, x).any(|w| self.keeps(p, s, w, &p.it(w).asks()));
        }
        self.mine(p, s, x, g.level, g.dated) && self.has(p, s, it.by, g.need, it.key.first(), it.who()) && !self.struck(p, s, it, it.by, g.need)
    }

    /// `a`'s verdict by its reasons, each act of rank `below` or more read as open.
    fn judge(&self, p: &Parts, a: Act, below: u64) -> Verdict {
        let is = |x: Act, up: bool| self.st.get(&x).is_some_and(|&(on, r)| on == up && r < below);
        // (one not held is on no grant, so none asks about it)
        let (up, may) = (|x| is(x, true), |x| !is(x, false));
        let s = Two::new(&up, &may, below < u64::MAX, &[]);
        if self.holds(p, a, &s, false) {
            Verdict::Stands
        } else if self.holds(p, a, &s, true) {
            Verdict::Open
        } else {
            Verdict::Falls
        }
    }

    /// The undecided acts `a` waits on (spec/validity.md §1.5).
    fn waits(&self, p: &Parts, a: Act) -> BTreeSet<Act> {
        let (up, may) = (self.up(), self.may());
        let s = &Two::new(&up, &may, false, &[]);
        let nodes: Vec<Node> = p.grounds(a).filter(|g| self.holds_by(p, a, g, s, true)).map(|g| Node::Act(a, g.adds)).collect();
        let (mut out, mut seen, mut todo) = (BTreeSet::new(), BTreeSet::new(), nodes);
        while let Some(n) = todo.pop() {
            if !seen.insert(n) {
                continue;
            }
            todo.extend(self.signing(p, s, n));
            out.extend(self.waits_dates(p, s, n));
            for w in self.rests(p, n).into_iter().map(|(e, need)| self.ways(p, s, n, e, need)).filter(|w| !w.given.is_empty()) {
                for &c in &w.later {
                    match n {
                        Node::Act(a, _) => todo.extend(self.words(p, s, c, slot(a))),
                        Node::Word(l, x) => {
                            todo.extend(self.words(p, s, c, x));
                            todo.extend((!p.it(l).idle()).then(|| self.words(p, s, c, l)).into_iter().flatten());
                        }
                        Node::Own(..) => {}
                    }
                }
                out.extend(w.later);
                w.given.into_iter().for_each(|(cuts, g)| out.extend(cuts.into_iter().chain(g)));
            }
        }
        out.retain(|x| self.open.contains(x));
        out
    }

    /// Whether undecided taking `r` falls even with no other undecided act striking (spec/validity.md
    /// §1.5, 1).
    fn takes_own(&self, p: &Parts, r: Act) -> bool {
        let (up, may) = (self.up(), self.may());
        let s = Two::new(&up, &may, false, &[]);
        !self.standing(p, r, &Known::default(), &Where { fixed: &|a| self.settled(a), strikes: &|x| x == r || up(x), heeds: None, other: Some(&s.sure()) })
    }

    /// Whether undecided taking `r` of loop `l` falls by settling both read as standing and read as fallen (spec/validity.md
    /// §1.5, 3). What it waits on is in the loop, so nothing else is settled.
    fn falls_either_way(&self, p: &Parts, l: &Loop, r: Act) -> bool {
        [true, false].into_iter().all(|v| {
            let mut on = self.clone();
            on.settle(p, r, v);
            on.work(p, l.near(r).collect(), &|a| l.near(a).collect(), &|on| on.judge(p, r, u64::MAX) == Verdict::Stands);
            on.judge(p, r, u64::MAX) == Verdict::Falls
        })
    }

    /// `a`'s settled verdict.
    fn settled(&self, a: Act) -> Option<bool> {
        match self.verdict(a) {
            Verdict::Open => None,
            v => Some(v == Verdict::Stands),
        }
    }

    /// Whether `a` stands read as `w` says. Acts that only hold each other up do not: a vouch is later than the act it is for.
    fn standing(&self, p: &Parts, a: Act, known: &Known, w: &Where<'_>) -> bool {
        // per act asked for, those it may help; and those that stand
        let (mut asked, mut up): (BTreeMap<Act, BTreeSet<Act>>, BTreeSet<Act>) = (BTreeMap::from([(a, BTreeSet::new())]), BTreeSet::new());
        let mut todo = vec![a];
        if let Some(&v) = known.borrow().get(&a) {
            return v;
        }
        while let Some(x) = todo.pop() {
            if up.contains(&a) {
                break;
            }
            if up.contains(&x) {
                continue;
            }
            // the givers met, not known to stand
            let ask = RefCell::new(vec![]);
            let holds = {
                let helps = |y: Act| {
                    (w.fixed)(y).or_else(|| known.borrow().get(&y).copied()).unwrap_or_else(|| {
                        up.contains(&y) || {
                            ask.borrow_mut().push(y);
                            false
                        }
                    })
                };
                let s = By { helps: &helps, strikes: w.strikes, heeds: w.heeds, other: w.other, told: Told::default() };
                p.grounds(x).any(|g| self.rests_on(p, &s, slot(x), &g))
            };
            if holds {
                up.insert(x);
                todo.extend(asked.get(&x).into_iter().flatten());
                continue;
            }
            for y in ask.into_inner() {
                let on = asked.entry(y).or_insert_with(|| {
                    todo.push(y);
                    BTreeSet::new()
                });
                on.insert(x);
            }
        }
        let stands = up.contains(&a);
        known.borrow_mut().extend(asked.into_keys().map(|x| (x, up.contains(&x))).filter(|x| x.1 || !stands));
        stands
    }

    /// The trusted takings of loop `l` that stand (spec/validity.md §1.5, 2): all, where trust is at rest there, else the greatest
    /// set that defends itself.
    fn trusted(&self, p: &Parts, l: &[Act], trust: &Trust<'_>) -> Vec<Act> {
        let trusts = |a: Act| strikes(p, a) && (trust.trusts)(a);
        let mut set: Vec<Act> = l.iter().copied().filter(|&a| trusts(a)).collect();
        if set.is_empty() || self.at_rest(p, l, &set, &trusts) {
            return set;
        }
        let (sure, may) = (self.up(), self.may());
        let s = Two::new(&sure, &may, false, &[]);
        let sure = s.sure();
        // what the trusted takings take down gives them nothing, by an act or a vouch
        let none = |_: Act| None;
        let (words, up) = (Known::default(), Known::default());
        let first = |x: Act| self.standing(p, x, &words, &Where { fixed: &none, strikes: &trusts, heeds: None, other: None });
        let first = By { helps: &first, strikes: &trusts, heeds: None, other: None, told: Told::default() };
        let left_up = |x: Act| self.standing(p, x, &up, &Where { fixed: &none, strikes: &trusts, heeds: None, other: Some(&first) });
        let alone = By { helps: &left_up, strikes: &trusts, heeds: None, other: Some(&first), told: Told::default() };
        let ground = |x: Act| self.verdict(x) == Verdict::Stands || strikes(p, x) || left_up(x);
        let heeds = |v: Slot, x: &Asks<'_>| self.keeps(p, &sure, v, x) || self.keeps(p, &alone, v, x);
        loop {
            // what is left standing by the set alone, and what stands where all that strikes
            let (left, held) = (Known::default(), Known::default());
            let mine = |x: Act| set.contains(&x) || self.verdict(x) == Verdict::Stands;
            let settled = |x: Act| self.settled(x);
            let leaves = |x: Act| self.settled(x).unwrap_or_else(|| self.standing(p, x, &left, &Where { fixed: &settled, strikes: &mine, heeds: None, other: Some(&sure) }));
            let beside = By { helps: &leaves, strikes: &mine, heeds: None, other: Some(&sure), told: Told::default() };
            let fixed = |x: Act| self.settled(x).or_else(|| (!ground(x)).then_some(false));
            let keep: Vec<Act> = set.iter().copied().filter(|&a| self.standing(p, a, &held, &Where { fixed: &fixed, strikes: &leaves, heeds: Some(&heeds), other: Some(&beside) })).collect();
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
        let nodes = |a: Act| p.grounds(a).map(move |g| Node::Act(a, g.adds));
        let mut todo: Vec<Node> = l.iter().copied().flat_map(nodes).collect();
        let mut seen: BTreeSet<Node> = todo.iter().copied().collect();
        if l.iter().any(|&x| new(x)) {
            return false;
        }
        let (up, may) = (on.up(), on.may());
        let s = Two::new(&up, &may, true, &[]);
        while let Some(n) = todo.pop() {
            if self.dates(p, n).into_iter().any(new) {
                return false;
            }
            // (what came in time, and nothing takes that, stands by no word)
            if !on.in_time(p, n) {
                todo.extend(on.signing(p, &Two::new(&none, &may, true, &[]), n).into_iter().filter(|&y| seen.insert(y)));
            }
            let (w, x, act) = match n {
                Node::Act(a, _) => (slot(a), slot(a), true),
                Node::Word(w, x) => (w, x, false),
                Node::Own(..) => continue,
            };
            let (it, asks) = (p.it(w), p.it(x).asks());
            let (k, list, who) = (it.key.first(), !act && !it.idle(), it.who());
            let mut from: Vec<Node> = vec![];
            'rest: {
                let Some((e, need)) = self.rests(p, n) else { break 'rest };
                let mut given = list || p.ed(e).record && need.met(RECORD);
                for (_, y) in p.ed(e).on.range((FIRST, 0)..(k, 0)).filter(|x| !list && p.it(x.1).could) {
                    let met = need.met(p.it(*y).after());
                    if met && p.it(*y).gives().is_some() {
                        given = true;
                        from.extend(nodes(giving(*y)));
                    } else if !met && given && ends(p.it(*y), *y, need, who).is_some_and(new) {
                        return false;
                    }
                }
                if !given {
                    break 'rest;
                }
                for r in on.later(p, &s.sure(), it, e, need, act) {
                    if list && self.speaking(p, slot(r), &it.asks()).next().is_none() {
                        continue;
                    }
                    if new(r) && !on.said(p, &s.sure(), slot(r), &asks) {
                        return false;
                    }
                    from.extend(self.speaking(p, slot(r), &asks).map(|w| Node::Word(w, x)));
                }
            }
            todo.extend(from.into_iter().filter(|&y| seen.insert(y)));
        }
        true
    }

    /// Whether `n` is its author's by when it came, no act that stands taking that.
    fn in_time(&self, p: &Parts, n: Node) -> bool {
        let (w, l) = match n {
            Node::Act(a, _) if p.it(slot(a)).answer() => return false,
            Node::Act(a, adds) => (slot(a), level(p, a, adds)),
            Node::Word(w, _) => (w, Role::Admin),
            Node::Own(w, l, _) => (w, l),
        };
        let it = p.it(w);
        it.auth(l).asks().is_subset(&it.auth(l).before(it.received)) && !self.dates(p, n).into_iter().any(|a| self.verdict(a) == Verdict::Stands)
    }

    // ---- keeping it ----

    fn settle(&mut self, p: &Parts, a: Act, stands: bool) {
        self.open.remove(&a);
        self.st.insert(a, (stands, self.rank));
        self.rank += 1;
        self.follow_live(p, a);
    }

    fn put_open(&mut self, p: &Parts, a: Act) {
        self.open.insert(a);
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
        self.spread(p, &mut opened);
        let mut out: BTreeSet<Act> = opened.iter().copied().collect();
        let none = |_: Act| false;
        out.extend(self.work_out(p, &opened, touched, &Trust { trusts: &none, picks: &none }));
        out.extend(due.gone.keys());
        out
    }

    /// Opens every act whose reasons of lower rank no longer settle it so, as those `opened` hold came open.
    fn spread(&mut self, p: &Parts, opened: &mut Vec<Act>) {
        let mut k = 0;
        while let Some(&a) = opened.get(k) {
            k += 1;
            if self.open.contains(&a) {
                for x in p.readers(a) {
                    self.look_again(p, x, opened);
                }
            }
        }
    }

    /// Takes in new acts `new` where that moves no act held: each settles by its reasons, and either none held reads one, or
    /// each falls and this is a reading `at_rest`, whose trusted takings are those that stand in it
    /// (notes/studies/what-stands.md, Why it holds). Without this a revoked admin has all that hangs on whomever
    /// they strike read again at each act anybody makes. False: not so, and nothing is taken in.
    pub fn takes_in(&mut self, p: &Parts, new: &BTreeSet<Act>, at_rest: bool) -> bool {
        let mut next = self.clone();
        for &a in new {
            next.put_open(p, a);
        }
        next.work(p, new.clone(), &|a| p.readers(a), &|_| false);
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

    /// Settles by their reasons `todo` and what follows, those that only hold each other up as fallen. The open acts that read
    /// one it settled. `readers`: what may move with an act; `done`: whether to stop.
    ///
    /// In rounds: what reads many acts settled at once is judged once for all of them. Else each of k revokes that
    /// fall has all that hangs on whom they strike judged again, beside the rest of the k.
    fn work(&mut self, p: &Parts, mut todo: BTreeSet<Act>, readers: &dyn Fn(Act) -> BTreeSet<Act>, done: &dyn Fn(&Reading) -> bool) -> BTreeSet<Act> {
        let (mut near, mut round, mut left) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        loop {
            if round.is_empty() {
                round = std::mem::take(&mut todo);
            }
            let settled = match round.pop_first() {
                Some(a) if self.open.contains(&a) => match self.judge(p, a, u64::MAX) {
                    Verdict::Open => {
                        left.insert(a);
                        continue;
                    }
                    v => vec![(a, v == Verdict::Stands)],
                },
                Some(_) => continue,
                None => self.unfounded(p, &std::mem::take(&mut left)).into_iter().map(|a| (a, false)).collect(),
            };
            if settled.is_empty() {
                return near;
            }
            for (a, stands) in settled {
                self.settle(p, a, stands);
                if done(self) {
                    return near;
                }
                for x in readers(a) {
                    if self.open.contains(&x) {
                        near.insert(x);
                        todo.insert(x);
                    }
                }
            }
        }
    }

    /// The open acts that `of`, or what they rest on, hold up with nothing else under them.
    fn unfounded(&self, p: &Parts, of: &BTreeSet<Act>) -> Vec<Act> {
        let (up, may) = (self.up(), self.may());
        let s = Two::new(&up, &may, false, &[]);
        let sure = s.sure();
        let known = Known::default();
        for &a in of.iter().filter(|a| self.open.contains(*a)) {
            self.standing(p, a, &known, &Where { fixed: &|a| self.settled(a), strikes: &up, heeds: None, other: Some(&sure) });
        }
        known.into_inner().into_iter().filter(|x| !x.1).map(|x| x.0).collect()
    }

    /// Settles what is open by its reasons, then loop by loop (spec/validity.md §1.5), from what was `opened` and the
    /// open acts `touched`: a loop reads otherwise only where one of its acts was, or reads one that was. The acts it settled.
    fn work_out(&mut self, p: &Parts, opened: &[Act], mut touched: BTreeSet<Act>, trust: &Trust<'_>) -> BTreeSet<Act> {
        let mut out = BTreeSet::new();
        let was = self.open.clone();
        let mut todo: BTreeSet<Act> = opened.iter().copied().chain(touched.iter().copied()).collect();
        touched.extend(opened);
        loop {
            touched.extend(self.work(p, std::mem::take(&mut todo), &|a| p.readers(a), &|_| false));
            let mut roots: BTreeSet<Act> = std::mem::take(&mut touched);
            roots.retain(|a| self.open.contains(a));
            for found in self.bottoms(p, &roots) {
                let l = &found.acts;
                if !l.iter().any(|a| roots.contains(a)) {
                    continue;
                }
                let strikes = || l.iter().copied().filter(|&a| strikes(p, a));
                let mut by = Rule::Own;
                let mut set: Vec<Act> = strikes().filter(|&r| self.takes_own(p, r)).collect();
                if strikes().next().is_none() {
                    // nobody could choose in it: each stands just where it falls
                    set = l.clone();
                }
                if set.is_empty() {
                    by = Rule::Trust;
                    set = self.trusted(p, l, trust);
                }
                if set.is_empty() {
                    by = Rule::Either;
                    set = strikes().filter(|&r| self.falls_either_way(p, &found, r)).collect();
                }
                if set.is_empty() {
                    by = Rule::Trust;
                    set = strikes().filter(|&r| (trust.picks)(r)).collect();
                }
                if set.is_empty() {
                    continue;
                }
                let id = self.rank;
                for &a in l {
                    self.in_loop.insert(a, id);
                }
                self.loops.insert(id, (Arc::new(found.acts), by));
                for a in set {
                    self.settle(p, a, by == Rule::Trust);
                    let near: Vec<Act> = p.readers(a).into_iter().filter(|x| self.open.contains(x)).collect();
                    todo.extend(near.iter().copied());
                    touched.extend(near);
                }
            }
            if todo.is_empty() {
                out.extend(was.iter().filter(|a| !self.open.contains(*a)));
                return out;
            }
        }
    }

    /// The loops reached from `roots` that wait on nothing outside themselves (Tarjan's, without recursion).
    fn bottoms(&self, p: &Parts, roots: &BTreeSet<Act>) -> Vec<Loop> {
        struct Node {
            num: usize,
            low: usize,
            to: Vec<Act>,
            next: usize,
            /// Its loop is known.
            done: bool,
        }
        let mut seen: BTreeMap<Act, Node> = BTreeMap::new();
        let (mut stack, mut out): (Vec<Act>, Vec<Loop>) = (vec![], vec![]);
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
                        let waits = l.iter().filter_map(|&x| Some((x, seen.get(&x)?))).flat_map(|(x, n)| n.to.iter().map(move |&y| (y, x))).collect();
                        out.push(Loop { acts: l.into_iter().collect(), waits });
                    }
                }
            }
        }
        out
    }

    /// This, an open reading, with all open that `trust` may settle otherwise: what is undecided in it, and what hangs on a loop
    /// whose takings fell read either way though one is trusted, as trust is asked before that (spec/validity.md §1.5).
    pub fn doubted(&self, p: &Parts, trust: &Trust<'_>) -> Reading {
        let mut own = self.clone();
        let mut opened = vec![];
        for l in self.loops.values().filter(|l| l.1 == Rule::Either && l.0.iter().any(|&a| strikes(p, a) && (trust.trusts)(a))) {
            l.0.iter().for_each(|&a| own.reopen(p, a, &mut opened));
        }
        own.spread(p, &mut opened);
        own
    }

    /// This, `doubted`, settled on under `trust` (spec/validity.md §5.1): that reading, and the loops trust settled.
    pub fn under(mut self, p: &Parts, trust: &Trust<'_>) -> (Reading, Vec<Vec<Act>>) {
        let was = self.loops.clone();
        let all: Vec<Act> = self.open.iter().copied().collect();
        self.work_out(p, &all, BTreeSet::new(), trust);
        let decided = self.loops.iter().filter(|(id, l)| l.1 == Rule::Trust && !was.contains_key(*id)).map(|x| x.1 .0.to_vec()).collect();
        (self, decided)
    }

    /// The open forks (spec/validity.md §1.5, 3), each its takings.
    pub fn forks(&self, p: &Parts) -> Vec<Vec<Act>> {
        let roots = self.open.iter().copied().collect();
        self.bottoms(p, &roots).into_iter().map(|l| l.acts).collect()
    }

}

/// Act `a`'s way to stand as a may-grant grant (`adds`), or the other.
fn ground(p: &Parts, a: Act, adds: bool) -> Option<Ground> {
    p.grounds(a).find(|g| g.adds == adds)
}
fn level(p: &Parts, a: Act, adds: bool) -> Role {
    ground(p, a, adds).map_or(Role::Admin, |g| g.level)
}

/// Whether `a` is a taking.
pub(super) fn strikes(p: &Parts, a: Act) -> bool {
    let it = p.it(slot(a));
    it.takes() && (a == taking(slot(a)) || it.leave)
}

/// What lowering `x` strikes acts and words by.
pub(super) fn takes_acts(p: &Parts, x: Slot) -> Act {
    if p.it(x).leave { giving(x) } else { taking(x) }
}

/// The act by which earlier part `it` (`x`) ends what its grant gave, for what needs `need` (spec/validity.md §1.4): what needs may-grant, and
/// another self-revoke, a self-revoke ends only where the grant gave admin, and what its list names, or has the same list, it does not.
fn ends(it: &Item, x: Slot, need: Need, who: Who<'_>) -> Option<Act> {
    if !it.takes() || it.leave && (who.commit.is_some_and(|c| it.names(c)) || who.leaves.is_some_and(|l| it.list.as_ref() == Some(l))) {
        return None;
    }
    Some(if it.leave && (who.leaves.is_some() || matches!(need, Need::Flag(_))) { giving(x) } else { taking(x) })
}

/// What is said of what `x` asks for, as `Auth::holds` asks it.
struct Asking<'a, 'b, S: Hears + ?Sized> {
    r: &'a Reading,
    p: &'a Parts,
    s: &'a S,
    x: &'a Asks<'b>,
    l: Role,
    need: Need,
}

impl<S: Hears + ?Sized> Says for Asking<'_, '_, S> {
    fn word(&mut self, c: &SuccessionId) -> bool {
        self.r.spoken_of(self.p, c, self.x).any(|w| self.r.own_word(self.p, self.s, w, c, self.x, self.l, self.need))
    }
    fn takes(&mut self, c: &SuccessionId) -> bool {
        self.r.takes_by_date(self.p, self.s, &self.x.author, Dated { by: *c, on: self.x.on, need: self.need })
    }
    fn answered(&mut self, c: &SuccessionId) -> bool {
        self.r.is_answered(self.p, self.s, c, self.x.on, self.x.other.max(self.l))
    }
}
