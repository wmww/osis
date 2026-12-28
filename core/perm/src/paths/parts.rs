//! The grant-class parts held, as acts on interned grants (spec/validity.md §1.1, §1.3): what each part gives and
//! takes, what it rests on and needs there, and what lists and vouches name. Which stand is `judge`'s.

use super::judge::{Asks, Class};
use super::path::shape;
use super::{Commit, Delta, DeltaClass, Part, PartKind};
use crate::types::{Frontier, Grant, WriteId};
use osis_base::flat::{Map, Set, SetMap};
use osis_base::{Actor, CommitId, Role, Tid, Time, Ts};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A grant (actor, target), interned.
pub(super) type E = u32;
/// A part, by its place in `Parts::items`.
pub(super) type Slot = u32;
/// A role; `None` is no role.
pub(super) type Lvl = Option<Role>;
/// An act: what part `act / 2` gives or, where odd, what it takes.
pub(super) type Act = u32;

pub(super) const ADMIN: Lvl = Some(Role::Admin);

pub(super) fn slot(a: Act) -> Slot {
    a / 2
}
pub(super) fn giving(s: Slot) -> Act {
    s * 2
}
pub(super) fn taking(s: Slot) -> Act {
    s * 2 + 1
}

/// A part's key (spec/validity.md §1.2), then its place in its commit, which orders nothing.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Key {
    pub ts: Ts,
    pub author: Tid,
    pub commit: CommitId,
    pub part: u32,
}

impl Key {
    /// The start of `ts` (spec/validity.md §2.1 Position): before every part at that `ts`.
    pub fn start(ts: Ts) -> Key {
        Key { ts, author: Tid::from_bytes([0; 15]), commit: CommitId([0; 32]), part: 0 }
    }
    /// Before every part of its commit.
    pub(super) fn first(self) -> Key {
        Key { part: 0, ..self }
    }
    /// After every part of its commit.
    pub(super) fn last(self) -> Key {
        Key { part: u32::MAX, ..self }
    }
}

/// Before every part.
pub(super) const FIRST: Key = Key { ts: Ts::ZERO, author: Tid::from_bytes([0; 15]), commit: CommitId([0; 32]), part: 0 };
/// After every part.
pub(super) const END: Key = Key { ts: Ts::MAX, author: Tid::from_bytes([0xff; 15]), commit: CommitId([0xff; 32]), part: u32::MAX };

/// What an act needs of one grant it rests on (spec/validity.md §1.3).
#[derive(Clone, Copy, Debug)]
pub(super) enum Need {
    /// That it give a role.
    Role(Role),
    /// That it let grant one.
    Lets(Role),
    /// That it give or let grant more than this (a self-removal's, of the grant it lowers).
    Above(Lvl, Lvl),
}

impl Need {
    /// A self-removal's need of the grant it lowers to `v`.
    pub(super) fn left(v: Option<&Grant>) -> Need {
        let (role, lets) = levels(v);
        Need::Above(role, lets)
    }
    pub(super) fn met(self, (role, lets): (Lvl, Lvl)) -> bool {
        match self {
            Need::Role(r) => role >= Some(r),
            Need::Lets(r) => lets >= Some(r),
            Need::Above(r, g) => role > r || lets > g,
        }
    }
}

/// What a value gives and lets grant.
pub(super) fn levels(v: Option<&Grant>) -> (Lvl, Lvl) {
    (v.map(|v| v.role), v.filter(|v| v.lets_grant()).map(|v| v.role))
}

/// A grant-class part, a making or a vouch.
#[derive(Clone)]
pub(super) struct Item {
    pub key: Key,
    pub id: WriteId,
    pub author: Tid,
    pub on: Tid,
    /// The grant it is on; of any other part, its thing's close (`GrantInfo::closer`).
    pub e: E,
    pub value: Option<Grant>,
    /// A lowering's list, or a vouch's.
    pub list: Option<Frontier>,
    /// Of a vouch, the commit whose lowerings it speaks against. It has no act, and its key is the start of its `ts`.
    pub vouch: Option<CommitId>,
    /// Its path's grants; none where not `well`.
    pub hops: Vec<E>,
    /// Its members name no thing twice, its marks are valid and its commit sets no grant twice.
    pub well: bool,
    /// A self-removal.
    pub leave: bool,
    pub close: bool,
    /// A making: no act, held here for what could have applied and for when its thing is an actor from.
    pub make: bool,
    /// The closes of the actors of the grants it rests on.
    pub under: Vec<E>,
    /// It could have applied (`could`): else it is read as not held.
    pub could: bool,
}

impl Item {
    fn nil() -> Item {
        let none = Tid::from_bytes([0; 15]);
        Item { key: FIRST, id: WriteId(CommitId([0; 32]), 0), author: none, on: none, e: E::MAX, value: None, list: None, vouch: None, hops: vec![], well: false, leave: false, close: false, make: false, under: vec![], could: false }
    }
    pub fn ts(&self) -> Ts {
        self.key.ts
    }
    /// Whether it is no grant-class part.
    pub fn idle(&self) -> bool {
        self.make || self.vouch.is_some()
    }
    /// What its value gives and lets grant.
    pub fn after(&self) -> (Lvl, Lvl) {
        levels(self.value.as_ref())
    }
    /// The role it gives, where it holds a giving.
    pub fn gives(&self) -> Lvl {
        if self.idle() || self.close || self.leave { None } else { self.after().0 }
    }
    /// A lowering (spec/validity.md §1.1).
    pub fn lowering(&self) -> bool {
        !(self.idle() || self.close || self.leave) && self.list.is_some() && self.after().0 < ADMIN
    }
    /// Whether it holds a taking.
    pub fn takes(&self) -> bool {
        self.close || self.leave || self.lowering()
    }
    /// Whether its giving stands only by an admin's word or where the grant gives nothing (a may-grant grant).
    pub fn by_flag(&self) -> bool {
        self.gives().is_some_and(|r| r < Role::Admin)
    }
    /// Its acts. A giving below admin with no list has one more, which takes nothing: an act needing admin in its
    /// place (spec/validity.md §1.3).
    pub fn acts(&self, s: Slot) -> impl Iterator<Item = Act> + use<> {
        let on = self.well && self.could && !self.idle();
        let g = on && self.gives().is_some();
        let t = on && (self.takes() || self.by_flag());
        g.then_some(giving(s)).into_iter().chain(t.then_some(taking(s)))
    }
    /// The grants it rests on, and the closes of their actors.
    fn rests(&self) -> impl Iterator<Item = E> + '_ {
        self.hops.iter().copied().chain(self.own()).chain(self.under.iter().copied())
    }
    /// The grant a self-removal lowers, where no hop.
    fn own(&self) -> Option<E> {
        (self.leave && !self.hops.contains(&self.e)).then_some(self.e)
    }
    pub fn names(&self, c: &CommitId) -> bool {
        self.list.as_ref().is_some_and(|l| l.covers(c))
    }
    /// What a word for its acts is asked for.
    pub fn asks(&self) -> Asks<'_> {
        Asks { names: std::slice::from_ref(&self.id.0), on: self.on, role: Role::Admin, class: Class::Asked }
    }
    /// Whether it gives words (spec/validity.md §1.7): a lowering with a list, or a vouch.
    pub fn speaks(&self) -> bool {
        self.lowering() || self.vouch.is_some()
    }
}

#[derive(Clone)]
pub(super) struct GrantInfo {
    pub name: (Actor, Tid),
    pub record: bool,
    /// Thing t's close (spec/permissions.md §1.5 Close), named (t, t): its closing parts are on it. No grant
    /// write is (one whose actor is its target is not well).
    pub close: bool,
    /// For a grant held by a thing, but the public: that thing's close.
    pub closer: Option<E>,
    /// The held parts on it, and those resting on it.
    pub on: Set<(Key, Slot)>,
    pub resting: Set<(Key, Slot)>,
    /// Those on it that could have applied and put a value; of a thing's close, its makings that could have.
    pub could: Set<(Key, Slot)>,
    /// The held makings resting on it.
    pub makes: Set<(Key, Slot)>,
}

/// What an update moved, for `Reading::update`.
#[derive(Clone, Default)]
pub(super) struct Due {
    /// The parts to read again as could have applied, and the grants whose writes came or went as such.
    pub could: BTreeSet<(Key, Slot)>,
    pub coulds: BTreeSet<E>,
    /// The acts that came, those that went, and those whose reasons moved otherwise.
    pub new: BTreeSet<Act>,
    pub gone: BTreeMap<Act, (E, Key)>,
    pub moved: BTreeSet<Act>,
    /// The things whose making or record `expires` moved, and the grants whose record did, each with the earliest
    /// key it reads otherwise from.
    pub things: BTreeMap<Tid, Key>,
    pub records: BTreeSet<E>,
}

/// The parts held. Persistent: a clone is a pointer copy.
#[derive(Clone)]
pub(super) struct Parts {
    pub mint: Map<Tid, Actor>,
    pub grants: Tab<GrantInfo>,
    /// Per thing, the grants it holds that are interned.
    pub held_by: SetMap<Tid, E>,
    /// Each thing's record `expires`: it closes there (spec/permissions.md §1.5 Close).
    pub expires: Map<Tid, Time>,
    /// The first making of each thing that has one that could have applied, by key.
    pub firsts_made: Set<(Key, Tid)>,
    /// The held closing parts.
    pub closes: Set<(Key, Slot)>,
    pub grant_ids: Map<(Actor, Tid), E>,
    pub items: Tab<Item>,
    free: imbl::Vector<Slot>,
    freed: Vec<Slot>,
    pub ids: Map<WriteId, Slot>,
    pub commits: Map<CommitId, Arc<Vec<Slot>>>,
    /// Per commit, the held parts whose list names it; and per lowering's commit and commit named, the vouches.
    pub named: SetMap<CommitId, Slot>,
    pub vouched: SetMap<(CommitId, CommitId), Slot>,
    /// The held commits whose words are asked for as other words fall: with a grant-class part or a purge request.
    asking: Set<CommitId>,
    /// Those each part that speaks names.
    speaks: SetMap<Slot, CommitId>,
    pub due: Due,
}

impl Parts {
    pub fn new(records: &BTreeMap<Tid, Actor>) -> Parts {
        let nil = GrantInfo { name: (Actor::Thing(Tid::from_bytes([0; 15])), Tid::from_bytes([0; 15])), record: false, close: false, closer: None, on: Set::new(), resting: Set::new(), could: Set::new(), makes: Set::new() };
        let mut w = Parts { mint: records.iter().map(|(t, h)| (*t, *h)).collect(), grants: Tab::new(nil), held_by: SetMap::default(), expires: Map::new(), firsts_made: Set::new(), closes: Set::new(), grant_ids: Map::new(), items: Tab::new(Item::nil()), free: imbl::Vector::new(), freed: vec![], ids: Map::new(), commits: Map::new(), named: SetMap::default(), vouched: SetMap::default(), asking: Set::new(), speaks: SetMap::default(), due: Due::default() };
        for (t, a) in records {
            w.intern((*a, *t));
        }
        w
    }

    pub fn intern(&mut self, name: (Actor, Tid)) -> E {
        if let Some(&e) = self.grant_ids.get(&name) {
            return e;
        }
        let close = name.0 == Actor::Thing(name.1);
        let closer = match name.0 {
            Actor::Thing(g) if !close && !g.is_public() => Some(self.intern((name.0, g))),
            _ => None,
        };
        let e = self.grants.len();
        let record = self.mint.get(&name.1) == Some(&name.0);
        self.grants.push(GrantInfo { name, record, close, closer, ..self.grants.nil.clone() });
        self.grant_ids.insert(name, e);
        if let (Actor::Thing(g), false) = (name.0, close) {
            self.held_by.insert(g, e);
        }
        e
    }

    /// Starts an update.
    pub fn begin(&mut self) {
        self.due = Due::default();
        self.free.extend(self.freed.drain(..));
    }

    /// Thing `t`'s record actor (its mint admin, or the key it holds) came, or its record went (`None`). A held
    /// part whose shape reads `t`'s record chain is the caller's to give again.
    pub fn set_record(&mut self, t: Tid, actor: Option<Actor>) {
        let was = self.mint.get(&t).copied();
        if was == actor {
            return;
        }
        match actor {
            Some(a) => self.mint.insert(t, a),
            None => self.mint.remove(&t),
        };
        for a in was.into_iter().chain(actor) {
            let e = self.intern((a, t));
            self.grants[e].record = actor == Some(a);
            self.due.records.insert(e);
            self.due_on(e);
            self.move_resting(e, FIRST);
        }
    }

    /// Thing `t`'s record `expires` (`None`: none).
    pub fn set_expires(&mut self, t: Tid, at: Option<Time>) {
        if self.expires.get(&t).copied() == at {
            return;
        }
        match at {
            Some(x) => self.expires.insert(t, x),
            None => self.expires.remove(&t),
        };
        self.thing_moved(t, FIRST);
    }

    /// The grants `t` holds give otherwise from `k` on.
    pub fn thing_moved(&mut self, t: Tid, k: Key) {
        let at = self.due.things.entry(t).or_insert(k);
        *at = (*at).min(k);
        for h in self.held_by.of(&t).iter().copied().collect::<Vec<_>>() {
            self.move_resting(h, k);
        }
    }

    /// The acts reading what `e` gives from `k` on are judged again.
    fn move_resting(&mut self, e: E, k: Key) {
        let acts: Vec<Act> = self.reading_grant(e, k).collect();
        self.due.moved.extend(acts);
    }

    /// The acts reading what grant `e` gives after `k`: those resting on it, those a vouch resting on it speaks for, and the
    /// conditions of the may-grant grants on it.
    pub fn reading_grant(&self, e: E, k: Key) -> impl Iterator<Item = Act> + '_ {
        let ed = self.ed(e);
        let on = ed.on.range((k, 0)..).filter(|x| self.it(x.1).by_flag()).map(|x| giving(x.1));
        let vouched = ed.resting.range((k, 0)..).filter(|x| self.it(x.1).vouch.is_some()).flat_map(|x| self.spoken_for(x.1));
        ed.resting.range((k, 0)..).flat_map(|x| self.it(x.1).acts(x.1)).chain(on).chain(vouched)
    }

    /// The commits whose words from part `w`, or from a list that rests on such words, are asked for as others fall.
    pub fn spoken(&self, w: Slot) -> BTreeSet<CommitId> {
        let (mut out, mut todo) = (BTreeSet::new(), vec![w]);
        while let Some(w) = todo.pop() {
            for c in self.speaks.of(&w) {
                if out.insert(*c) {
                    todo.extend(self.commits.get(c).into_iter().flat_map(|v| v.iter()).filter(|&&s| self.it(s).lowering()));
                }
            }
        }
        crate::count::walked(out.len() as u64);
        out
    }

    /// The acts among them.
    fn spoken_for(&self, w: Slot) -> impl Iterator<Item = Act> + '_ {
        self.spoken(w).into_iter().flat_map(|c| self.commits.get(&c).into_iter().flat_map(|v| v.iter())).flat_map(|&s| self.it(s).acts(s))
    }

    pub fn grant(&self, actor: &Actor, target: &Tid) -> Option<E> {
        self.grant_ids.get(&(*actor, *target)).copied()
    }
    pub fn ed(&self, e: E) -> &GrantInfo {
        &self.grants[e]
    }
    pub fn it(&self, s: Slot) -> &Item {
        &self.items[s]
    }
    pub fn part(&self, id: &WriteId) -> Option<(Slot, &Item)> {
        self.ids.get(id).map(|&s| (s, self.it(s)))
    }

    /// The held commits with a grant-class part or a vouch resting on (actor, target).
    pub fn resting(&self, actor: &Actor, target: &Tid) -> BTreeSet<CommitId> {
        self.grant(actor, target).into_iter().flat_map(|e| self.ed(e).resting.iter()).map(|x| self.it(x.1).id.0).collect()
    }

    /// The held commits with a grant-class part on or resting on (actor, target).
    pub fn through(&self, actor: &Actor, target: &Tid) -> BTreeSet<CommitId> {
        self.grant(actor, target).map(|e| self.ed(e)).into_iter().flat_map(|e| e.on.iter().chain(&e.resting).chain(&e.makes)).map(|x| self.it(x.1).id.0).collect()
    }

    /// A commit's grant-class parts, makings and vouches as items.
    fn compile(&mut self, c: &Commit) -> Vec<Item> {
        let mut sets: BTreeSet<(Actor, Tid)> = BTreeSet::new();
        let twice = c.parts.iter().any(|p| matches!(&p.kind, PartKind::Grant(w) if !sets.insert((w.actor, p.on))));
        let mut out = vec![];
        for (n, p) in (0u32..).zip(&c.parts) {
            let Part { on, path, direct, kind } = p;
            let (close, make) = (kind.closes(), kind.makes());
            let (grant, vouch) = match kind {
                PartKind::Grant(w) => (Some(w), None),
                PartKind::Delta(Delta { class: DeltaClass::Vouch { of, list }, .. }) => (None, Some((*of, list))),
                _ if close || make => (None, None),
                _ => continue,
            };
            let sh = shape(&self.mint, c.key, c.author, path, *direct, *on, grant.map(|w| w.actor), vouch.is_none());
            let well = sh.well && (make || !twice);
            let hops: Vec<E> = if well { sh.hops.iter().map(|&h| self.intern(h)).collect() } else { vec![] };
            let e = self.intern((grant.map_or(Actor::Thing(*on), |w| w.actor), *on));
            let mut under: Vec<E> = hops.iter().copied().chain(sh.leave.then_some(e)).filter_map(|h| self.ed(h).closer).collect();
            under.sort_unstable();
            under.dedup();
            out.push(Item {
                key: if vouch.is_some() { Key { part: n, ..Key::start(c.ts) } } else { Key { ts: c.ts, author: c.author, commit: c.id, part: n } },
                id: WriteId(c.id, n),
                author: c.author,
                on: *on,
                e,
                value: grant.and_then(|w| w.value),
                list: vouch.map(|v| v.1).or(grant.and_then(|w| w.frontier.as_ref())).cloned(),
                vouch: vouch.map(|v| v.0),
                hops,
                well,
                leave: sh.leave,
                close,
                make,
                under,
                could: false,
            });
        }
        out
    }

    /// Takes in commits not held.
    pub fn take(&mut self, commits: &[&Commit]) {
        for c in commits {
            let mut slots = vec![];
            if c.parts.iter().any(|p| matches!(p.kind, PartKind::Grant(_) | PartKind::Delta(Delta { class: DeltaClass::Purge { .. }, .. })) || p.kind.closes()) {
                self.asking.insert(c.id);
                for s in self.named.of(&c.id).iter().copied().collect::<Vec<_>>() {
                    self.speaks.insert(s, c.id);
                }
            }
            for it in self.compile(c) {
                let s = match self.free.pop_back() {
                    Some(s) => s,
                    None => {
                        self.items.push(self.items.nil.clone());
                        self.items.len() - 1
                    }
                };
                self.index(&it, s, true);
                self.items[s] = it;
                self.move_vouched(s);
                slots.push(s);
            }
            self.commits.insert(c.id, Arc::new(slots));
        }
    }

    fn index(&mut self, it: &Item, s: Slot, on: bool) {
        use crate::types::mark;
        let k = (it.key, s);
        if on {
            self.ids.insert(it.id, s);
            self.due.could.insert(k);
        } else {
            self.ids.remove(&it.id);
            self.due.could.remove(&k);
        }
        for h in it.rests() {
            let ed = &mut self.grants[h];
            mark(if it.make { &mut ed.makes } else { &mut ed.resting }, k, on);
        }
        if it.close {
            mark(&mut self.closes, k, on);
        }
        if !it.idle() {
            mark(&mut self.grants[it.e].on, k, on);
        }
        for c in it.list.iter().flat_map(|l| l.commits()) {
            self.named.mark(*c, s, on);
            if let Some(r) = it.vouch {
                self.vouched.mark((r, *c), s, on);
            }
            if !on || self.asking.contains(c) {
                self.speaks.mark(s, *c, on);
            }
        }
    }

    /// Forgets held commits.
    pub fn forget(&mut self, commits: &[CommitId]) {
        for c in commits {
            for &s in self.commits.remove(c).iter().flat_map(|v| v.iter()) {
                self.set_could(s, false);
                self.move_vouched(s);
                let it = std::mem::replace(&mut self.items[s], Item::nil());
                self.index(&it, s, false);
                self.freed.push(s);
            }
            self.asking.remove(c);
            for s in self.named.of(c).iter().copied().collect::<Vec<_>>() {
                self.speaks.remove(&s, c);
            }
        }
    }

    /// Vouch `s` came or goes: the acts it speaks for are judged again.
    fn move_vouched(&mut self, s: Slot) {
        if self.it(s).vouch.is_some() {
            let acts: Vec<Act> = self.spoken_for(s).collect();
            self.due.moved.extend(acts);
        }
    }

    /// Whether `e`'s actor is one just before `k`: it has a making before, and its record has
    /// not expired. Invariant: a grant held by a thing never made an actor gives nothing at whoever holds the
    /// thing, as at who does not.
    pub fn acting(&self, e: E, k: Key) -> bool {
        self.ed(e).closer.is_none_or(|c| self.made_at(c).is_some_and(|m| m < k) && self.expiry(c).is_none_or(|x| k.ts.wall_ms() < x))
    }

    /// The key of the first making that could have applied of the thing whose close `c` is.
    pub fn made_at(&self, c: E) -> Option<Key> {
        self.ed(c).could.get_min().map(|x| x.0)
    }

    pub fn made(&self, g: &Tid) -> Option<Key> {
        self.grant(&Actor::Thing(*g), g).and_then(|c| self.made_at(c))
    }

    /// The `expires` of the thing whose close `c` is.
    fn expiry(&self, c: E) -> Option<Time> {
        self.ed(c).name.0.thing().and_then(|g| self.expires.get(&g).copied())
    }

    /// The grants act `a` rests on, each with what it needs there (spec/validity.md §1.3).
    pub fn needs(&self, a: Act) -> impl Iterator<Item = (E, Need)> + '_ {
        let it = self.it(slot(a));
        let need = match it.gives() {
            Some(r) if a == giving(slot(a)) => Need::Lets(r),
            _ => Need::Role(Role::Admin),
        };
        it.hops.iter().map(move |&h| (h, need)).chain(it.own().map(|e| (e, Need::left(it.value.as_ref()))))
    }

    /// The acts whose judging reads act `a`.
    pub fn readers(&self, a: Act) -> BTreeSet<Act> {
        let s = slot(a);
        let it = self.it(s);
        let mut out = BTreeSet::new();
        if a == taking(s) {
            if it.by_flag() {
                out.insert(giving(s));
            }
            if it.close {
                let after = Key { part: u32::MAX, commit: CommitId([0xff; 32]), author: Tid::from_bytes([0xff; 15]), ts: it.ts() };
                out.extend(self.held_by.of(&it.on).iter().flat_map(|&h| self.reading_grant(h, after)));
                return out;
            }
            if !it.takes() {
                return out;
            }
            if it.lowering() {
                // those it may strike, and those kept by a word it may strike
                for x in self.ed(it.e).resting.range(..(it.key.first(), 0)) {
                    out.extend(self.it(x.1).acts(x.1));
                    if self.it(x.1).speaks() {
                        out.extend(self.spoken_for(x.1));
                    }
                }
            }
        }
        out.extend(self.reading_grant(it.e, it.key.last()));
        out
    }
}

/// A table indexed by `u32`, reading its nil element past its end: no index panics. Persistent
/// (`imbl::Vector`, each row behind an `Arc`): a clone is a pointer copy, and a write copies one
/// path of the tree and the row written.
#[derive(Clone)]
pub(super) struct Tab<V: Clone> {
    rows: imbl::Vector<Arc<V>>,
    nil: V,
}

impl<V: Clone> Tab<V> {
    fn new(nil: V) -> Tab<V> {
        Tab { rows: imbl::Vector::new(), nil }
    }
    pub fn len(&self) -> u32 {
        self.rows.len() as u32
    }
    fn push(&mut self, x: V) {
        self.rows.push_back(Arc::new(x));
    }
}

impl<V: Clone> std::ops::Index<u32> for Tab<V> {
    type Output = V;
    fn index(&self, i: u32) -> &V {
        self.rows.get(i as usize).map_or(&self.nil, |x| &**x)
    }
}

impl<V: Clone> std::ops::IndexMut<u32> for Tab<V> {
    fn index_mut(&mut self, i: u32) -> &mut V {
        match self.rows.get_mut(i as usize) {
            Some(x) => Arc::make_mut(x),
            None => &mut self.nil,
        }
    }
}
