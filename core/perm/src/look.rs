//! What a reading gives: the role timeline (spec/validity.md §1.6), and the clauses content shares with the acts
//! (§2.1, §2.5).

use crate::judge::{Asks, Read, Reading, Sight, Two, Verdict};
use crate::parts::{giving, levels, taking, Act, Dated, Item, Key, Lvl, Need, Parts, Slot, E, END, FIRST};
use crate::types::{signed_at, Grant, WriteId};
use crate::actors::Rivals;
use osis_base::{ActorId, CommitId, Role, SuccessionId, Tid};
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
    /// `May` of some of the sides alone (`Perm::parts`).
    Of(usize, usize),
}

/// What a grant gives at a point: none of the values gives what another does with may-grant as that has it, the highest first. Its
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
    fn e(&self, (actor, target): &(ActorId, Tid)) -> Option<E> {
        self.p.grant(actor, target)
    }

    /// Whether `grant` gives `r` just before `k`.
    pub fn has(&self, grant: &(ActorId, Tid), r: Role, k: Key) -> bool {
        self.e(grant).is_some_and(|e| self.r.has(self.p, self, e, Need::Role(r), k))
    }

    /// What `grant` gives, and what it gives with may-grant, in the end.
    pub fn last_role(&self, grant: &(ActorId, Tid)) -> (Lvl, Lvl) {
        let most = |need: fn(Role) -> Need| [Role::Admin, Role::Write, Role::Read, Role::Sync].into_iter().find(|&r| self.e(grant).is_some_and(|e| self.r.has(self.p, self, e, need(r), END)));
        (most(Need::Role), most(Need::Flag))
    }

    /// The parts on `grant` before `k` that say what it gives, in key order: a giving that helps, a taking that strikes.
    pub fn applied(self, grant: &(ActorId, Tid), k: Key) -> impl DoubleEndedIterator<Item = (Slot, &'a Item)> {
        let e = self.e(grant);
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
    pub fn last(self, grant: &(ActorId, Tid), k: Key) -> Option<&'a Item> {
        self.applied(grant, k).next_back().map(|x| x.1)
    }

    pub fn last_giving(self, grant: &(ActorId, Tid), k: Key) -> Option<&'a Item> {
        self.applied(grant, k).rev().find(|(s, it)| self.gives(*s, it)).map(|x| x.1)
    }

    /// Whether a self-revoke of `grant` applies with no lowering since.
    pub fn unanswered(self, grant: &(ActorId, Tid)) -> bool {
        self.applied(grant, END).rev().map(|x| x.1).find(|it| self.lowers(it) || it.leave).is_some_and(|it| it.leave)
    }

    /// Whether part `id` applies.
    pub fn applies(&self, id: &WriteId) -> bool {
        self.p.part(id).is_some_and(|(s, it)| it.acts(s).any(|a| self.helps(a)))
    }

    /// Asks `f` of this, words read as this side reads them: the node's own reading, as surely.
    fn hears<T>(&self, f: impl FnOnce(&Read<'_>) -> T) -> T {
        let (up, may) = (|a| self.r.verdict(a) == Verdict::Stands, |a| self.r.verdict(a) != Verdict::Falls);
        let two = Two::new(&up, &may, false, self.one);
        f(&if matches!(self.side, Side::May | Side::Of(..)) { two.may() } else { two.sure() })
    }

    /// Whether a word stands by which lowering `r` does not strike self-revoke `it`.
    pub fn said(&self, r: Slot, it: &Item) -> bool {
        self.hears(|s| self.r.said(self.p, s, r, &it.asks()))
    }

    /// Whether a later lowering of grant `e` strikes self-revoke `it`.
    pub fn struck(&self, e: E, it: &Item) -> bool {
        self.hears(|s| self.r.on(e, it.key.last(), END).any(|r| self.p.it(r).lowering() && self.strikes(taking(r)) && !self.r.said(self.p, s, r, &it.asks())))
    }

    /// The lowerings of grant `e` after `k` that stand and leave less than `need`, or whatever they leave (`any`).
    pub fn standing_since(&self, e: E, k: Key, need: Need, any: bool) -> Vec<Slot> {
        self.r.on(e, k, END).filter(|&s| self.p.it(s).lowering() && (any || !need.met(self.p.it(s).after())) && self.r.verdict(taking(s)) == Verdict::Stands).collect()
    }

    /// The parts whose words by which lowering `r` does not strike `x` stand.
    pub fn words(&self, r: Slot, x: &Asks<'_>) -> Vec<Slot> {
        self.hears(|s| self.r.speaking(self.p, r, x).filter(|&w| self.r.keeps(self.p, s, w, x)).collect())
    }

    /// The last lowering later than `it` that strikes it, for a grant it rests on.
    pub fn cut_by(self, it: &Item) -> Option<osis_base::CommitId> {
        let need = self.need_of(it, it.gives()?);
        let cut = |s: &Slot| {
            let x = self.p.it(*s);
            x.lowering() && !need.met(x.after()) && self.strikes(taking(*s)) && !self.said(*s, it)
        };
        self.r.on(it.by, it.key.last(), END).rev().find(cut).map(|s| self.p.it(s).id.0)
    }

    /// What `it`, which gives `r`, needs of its author's grant: as an admin's where that gave admin just before it.
    fn need_of(&self, it: &Item, r: Role) -> Need {
        if r == Role::Admin || self.r.has(self.p, self, it.by, Need::Role(Role::Admin), it.key.first()) { Need::Role(Role::Admin) } else { Need::Flag(r) }
    }

    /// Whether `it`, a giving, is by an actor that was an admin just before it.
    pub fn as_admin(&self, it: &Item) -> bool {
        it.gives().is_some_and(|r| self.need_of(it, r) == Need::Role(Role::Admin))
    }

    /// Whether `it` is a lowering that stands.
    pub fn lowers(&self, it: &Item) -> bool {
        it.lowering() && self.p.ids.get(&it.id).is_some_and(|&s| self.helps(taking(s)))
    }

    /// What `grant` gives after each part on it that applies, in key order.
    pub fn history(self, grant: &(ActorId, Tid)) -> Vec<(Key, Values)> {
        let mut now = self.record(grant);
        self.applied(grant, END)
            .map(|(s, it)| {
                self.after(&mut now, s, it);
                (it.key, now.clone())
            })
            .collect()
    }

    /// What `grant` gives just before `k`.
    pub fn values(self, grant: &(ActorId, Tid), k: Key) -> Values {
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
        let one: Vec<&Item> = self.one.iter().map(|&a| self.p.it(crate::parts::slot(a))).filter(|it| Some(it.e) == self.e(grant) && it.key < k).collect();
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

    fn record(&self, grant: &(ActorId, Tid)) -> Values {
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

    /// Whether what `x` asks for, at the start of `pos` by whoever has `grant`, has the role it needs there (spec/validity.md
    /// §2.1), by the words for it.
    pub fn upheld(&self, grant: &(ActorId, Tid), pos: Key, x: &Asks<'_>) -> bool {
        let need = Need::Role(x.role);
        let Some(e) = self.e(grant) else { return false };
        self.hears(|heard| {
            let cuts = self.r.on(e, pos, END).filter(|&s| self.p.it(s).lowering() && !need.met(self.p.it(s).after()));
            let cuts: Vec<Act> = cuts.filter(|&s| !self.r.said(self.p, heard, s, x)).map(taking).collect();
            !cuts.iter().any(|&a| self.strikes(a)) && self.r.given(self.p, self, e, need, pos, cuts)
        })
    }

    /// Whether a word for `x` against succession `c` stands, at level `l`.
    pub fn spoken(&self, c: &SuccessionId, x: &Asks<'_>, l: Role, need: Need) -> bool {
        self.hears(|h| self.r.spoken_of(self.p, c, x).any(|w| self.r.own_word(self.p, h, w, x, l, need)))
    }

    /// Whether hidden part `s` lacks a word against a succession against which an admin of its thing has spoken.
    pub fn passed_over(&self, s: Slot) -> bool {
        let it = self.p.it(s);
        let x = it.asks();
        self.asked_at(s).into_iter().all(|(level, need)| {
            let lacks = it.auth(level).lacks(it.received, |c| self.spoken(c, &x, level, need), |c| self.takes_by_date(c, &x, need));
            self.hears(|h| lacks.iter().any(|c| {
                let of: Vec<Slot> = self.p.vouched.range((CommitId::from(*c), CommitId([0; 32]))..).take_while(|x| x.0.0 == (*c).into()).flat_map(|x| x.1.into_iter().copied().collect::<Vec<_>>()).collect();
                of.into_iter().any(|w| self.p.it(w).on == it.on && self.r.keeps(self.p, h, w, &self.p.it(w).asks()))
            }))
        })
    }

    /// Whether held part `s` is its author's at some level one of its acts, or its words, need.
    pub fn is_mine(&self, s: Slot) -> bool {
        self.hears(|h| self.asked_at(s).into_iter().any(|(level, need)| self.r.mine(self.p, h, s, level, need)))
    }

    /// The levels at which whose part `s` is is asked, any one enough, each with what a succession's date needs to take it.
    fn asked_at(&self, s: Slot) -> Vec<(Role, Need)> {
        let it = self.p.it(s);
        if it.idle() {
            return vec![(Role::Write, Need::Role(Role::Write))];
        }
        self.p.grounds(if it.gives().is_some() { giving(s) } else { taking(s) }).map(|g| (g.level, g.dated)).collect()
    }

    /// Whether succession `c` takes what `x` asks for by its date, where that needed `need`.
    pub fn takes_by_date(&self, c: &SuccessionId, x: &Asks<'_>, need: Need) -> bool {
        self.hears(|h| self.r.takes_by_date(self.p, h, &x.author, Dated { by: *c, on: x.on, need }))
    }

    /// Whether self-revoke `it` is its author's.
    pub fn is_mine_at(&self, it: &Item) -> bool {
        self.p.ids.get(&it.id).is_some_and(|&s| self.is_mine(s))
    }

    /// Whether what `x` asks for, signed with `keys` and received at `received`, is its author's at the role it needs
    /// (spec/actors.md §4).
    pub fn authored(&self, x: &Asks<'_>, keys: &[osis_base::ActorKeyId], received: u64) -> bool {
        if x.names.first().is_some_and(|c| self.p.forced.contains(c)) {
            return true;
        }
        let rivals = match self.side {
            Side::Own => Rivals::Own,
            Side::May | Side::Of(..) => Rivals::Any,
            Side::Surely => Rivals::All,
        };
        let l = signed_at(x.role);
        let auth = self.p.actors.auth(&x.author, keys, l, rivals);
        self.hears(|s| self.r.authored(self.p, s, &auth, received, x, l, Need::Role(x.role)))
    }
}

/// `now` without what another value in it gives too, the highest first.
fn pruned(mut now: Values) -> Values {
    now.sort_by_key(|g| Reverse(levels(Some(g))));
    let mut most: Values = vec![];
    for g in now {
        let beside = |b: &Grant| b.role >= g.role && levels(Some(b)).1 >= levels(Some(&g)).1;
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
    Grant { role: g.role.min(v.role), may_grant: g.may_grant && v.may_grant, floor: g.floor }
}
