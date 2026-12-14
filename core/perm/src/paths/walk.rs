//! The walk itself (spec/validity.md §1; notes/write-path.md §1, W1 to W10): one walk
//! per component of the grants. The pass state is each grant's applied writes by key, each with the
//! grant's state just after it, so the state before any key is a point query and a restart is a
//! truncation: the checkpoint at every key. The walk's events (each lowering judged, with its
//! drops) are kept in the order given; an update replays its component from the earliest key it
//! touches, keeping the events given before any pass reached that key (`Walk::run`).
//!
//! The key hop (key, author) (spec/permissions.md §1.2) is a grant like any, first on every path; a
//! record holding a key gives it admin from the start as a mint admin's record grant does.
//! Components join through the grants a held part sets: a grant none sets stands at its record
//! value or none, so every commit resting on one author's key hop shares no component for it.

use super::path::shape;
use super::{Changed, Commit, Part, PartKind, Span, Status};
use crate::types::{Frontier, Grant, WriteId};
use osis_base::{CommitId, Holder, Role, Tid, Time, Ts};
use osis_base::flat::{Map, Set, SetMap};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound::{self, Excluded, Included, Unbounded};
use std::sync::Arc;

/// A grant (holder, target), interned.
type E = u32;
/// A part, by its place in `Walk::items`.
type Slot = u32;
/// A role; `None` is no role.
type Lvl = Option<Role>;
/// A grant's history: the applied writes, in key order.
pub type History = Vec<(Key, Option<Grant>)>;

const ADMIN: Lvl = Some(Role::Admin);
/// The two levels a cut is counted at (spec/validity.md §2.1: write, admin).
const LEVELS: [Role; 2] = [Role::Write, Role::Admin];

/// One applied write on a grant in the settled walk, with what it found there (content reads the
/// value and the grant as restored before it).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Applied {
    pub key: Key,
    pub value: Option<Grant>,
    /// The grant's value just before it (its last change, else the record value, else none).
    pub before: Option<Grant>,
    /// An explicit write (spec/permissions.md §2.3 Explicit): not a self-removal, a finalize or a may-grant grant.
    pub explicit: bool,
    /// What the grant as restored just before it gave (spec/validity.md §1.1).
    pub restored: Option<Role>,
}

impl Applied {
    /// A cut below `r` (spec/validity.md §2.1): an explicit write whose value gives below `r` at its `ts` and that
    /// takes the grant, as restored, from `r` or above.
    pub fn cuts(&self, r: Role) -> bool {
        self.explicit && self.restored >= Some(r) && alive(self.value.as_ref(), self.key.ts) < Some(r)
    }
}

/// An applied write in the pass: what it found, its part, and the grant as restored just after it.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Entry {
    a: Applied,
    slot: Slot,
    restored: Lvl,
    rgrant: Lvl,
}

/// A part's position in the walk (spec/validity.md §1.2): (`ts`, thing signed as, commit ID), then its
/// place in the commit's order.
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
}

/// Before every part.
const FIRST: Key = Key { ts: Ts::ZERO, author: Tid::from_bytes([0; 15]), commit: CommitId([0; 32]), part: 0 };

/// Work done, for the count tests (notes/perm-paths.md, Cost).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    /// Parts taken by a pass (each pass from where it started).
    pub steps: u64,
    /// Passes (a restart continues from its earliest drop, one pass each).
    pub passes: u64,
    /// Restarts: a commit whose lowerings applied with drops.
    pub restarts: u64,
    /// Setters read by void checks (`keeps`).
    pub setters: u64,
    /// Parts resting on a lowered grant looked at by audits and seeds.
    pub audited: u64,
    /// Components walked from scratch for their trust: a trust switch, a void trusted round.
    pub scratch: u64,
    /// Content (spec/validity.md §2): grant reads, namers, addenda and snapshots looked at by delta queries.
    pub content: u64,
    /// Addenda judged by `addenda_update`.
    pub addenda: u64,
    /// Parts and events moved by component merges.
    pub merged: u64,
}

impl Counts {
    fn zip(&self, o: &Counts, f: impl Fn(u64, u64) -> u64) -> Counts {
        Counts {
            steps: f(self.steps, o.steps),
            passes: f(self.passes, o.passes),
            restarts: f(self.restarts, o.restarts),
            setters: f(self.setters, o.setters),
            audited: f(self.audited, o.audited),
            scratch: f(self.scratch, o.scratch),
            content: f(self.content, o.content),
            addenda: f(self.addenda, o.addenda),
            merged: f(self.merged, o.merged),
        }
    }

    /// The work done since `earlier`.
    pub fn since(&self, earlier: &Counts) -> Counts {
        self.zip(earlier, |a, b| a - b)
    }

    pub(super) fn add(&mut self, o: &Counts) {
        *self = self.zip(o, |a, b| a + b);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Verdict {
    Applied,
    Void,
}

/// How a part applied in the pass (spec/validity.md §1.3).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum How {
    Admin,
    Flag,
    Finalize,
}

/// How the settled walk applies a grant write (spec/permissions.md §2.3, spec/validity.md §1.3).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Way {
    /// By admin along its path: an explicit write.
    Explicit,
    /// A self-removal.
    Leave,
    /// As a may-grant grant.
    MayGrant,
    /// As a finalize.
    Finalize,
    /// A closing part (spec/permissions.md §1.5 Close).
    Close,
}

/// What a part needs of one grant it rests on (spec/validity.md §1.4): a role there, or that the grant lets
/// its holder grant the role (each grant of a may-grant grant's path).
#[derive(Clone, Copy)]
enum Need {
    Role(Lvl),
    Flag(Lvl),
    /// A self-removal's at the grant it lowers: that the grant give, or let grant, more than
    /// its value leaves the holder.
    Above(Lvl, Lvl),
}

impl Need {
    fn met(self, role: Lvl, grants: Lvl) -> bool {
        match self {
            Need::Role(r) => role >= r,
            Need::Flag(r) => grants >= r,
            Need::Above(r, g) => role > r || grants > g,
        }
    }
}

/// The role a value gives at `ts`.
fn alive(v: Option<&Grant>, ts: Ts) -> Lvl {
    v.filter(|v| v.alive_at(Some(ts))).map(|v| v.role)
}

/// A value's may-grant flag.
fn flag(v: Option<&Grant>) -> bool {
    v.is_some_and(|v| v.may_grant)
}

/// What a value giving `role` lets its holder grant (spec/validity.md §1.1): its role at admin or with the flag.
fn grantable(role: Lvl, flag: bool) -> Lvl {
    if role == ADMIN || flag { role } else { None }
}

/// A grant-class part, with what the walk holds of it.
#[derive(Clone)]
struct Item {
    key: Key,
    id: WriteId,
    ts: Ts,
    author: Tid,
    on: Tid,
    /// The grant it sets.
    e: E,
    value: Option<Grant>,
    frontier: Option<Frontier>,
    /// Its path's grants; none where not `well`.
    hops: Vec<E>,
    /// Its members name no thing twice, its marks are valid and its commit sets no grant twice.
    well: bool,
    /// A self-removal: its path ends at the holder of the grant it sets.
    leave: bool,
    finalize: bool,
    /// A closing part (spec/permissions.md §1.5 Close): `e` is its thing's close (`GrantInfo::close`).
    close: bool,
    /// The closes of the holders of its hops (and of the grant a self-removal lowers): it rests
    /// on them, so it shares their component.
    under: Vec<E>,
    live: bool,
    verdict: Option<Verdict>,
    /// In D by a lowering's drops: that lowering.
    dropped: Option<Slot>,
    /// In D as a trusted write's seed.
    seeded: bool,
    /// A trusted write a walk of its component's settle failed: its seeds also take every
    /// self-removal of its grant it does not name (spec/validity.md §5.1 Seeds). Read only
    /// while it is trusted (an earlier settle's may linger once it is not).
    pressed: bool,
    /// How the pass applied it, where it did.
    how: Option<How>,
    /// The events whose pass applied it as it ended (`Event::ran`): with `how` and `before`,
    /// whether it gives (`Walk::gives`).
    ran: u32,
    /// Some pass of an earlier round or a void check of its component's last settle applied it
    /// (`Comp::before`); a first round kept in `Walk::plain` is read there.
    before: bool,
    /// Truncated and not yet taken again: how it applied before (`Walk::run` compares).
    was: Option<(How, Entry)>,
    pending: bool,
    /// A void verdict's inputs (spec/validity.md §1.4): the tick it was last judged or found
    /// unmoved at, and the grants its audit and `keeps` read. It is judged again only where
    /// one of them moved since (`GrantInfo::moved`).
    judged: u64,
    reads: Arc<[E]>,
}

impl Item {
    /// The item of a slot not in use.
    fn nil() -> Item {
        let none = Tid::from_bytes([0; 15]);
        Item { key: FIRST, id: WriteId(CommitId([0; 32]), 0), ts: Ts::ZERO, author: none, on: none, e: E::MAX, value: None, frontier: None, hops: vec![], well: false, leave: false, finalize: false, close: false, under: vec![], live: false, verdict: None, dropped: None, seeded: false, pressed: false, how: None, ran: 0, before: false, was: None, pending: false, judged: 0, reads: Arc::from([]) }
    }
    fn after(&self) -> Lvl {
        alive(self.value.as_ref(), self.ts)
    }
    fn after_grant(&self) -> Lvl {
        grantable(self.after(), flag(self.value.as_ref()))
    }
    /// A grant write giving below admin at its `ts`, no finalize (a self-removal included).
    fn lowering_shape(&self) -> bool {
        !self.close && !self.finalize && self.after() < ADMIN
    }
    /// A lowering (spec/validity.md §1.1).
    fn lowering(&self) -> bool {
        self.lowering_shape() && !self.leave
    }
    /// The role of a grant write that may apply as a may-grant grant (spec/permissions.md §2.3 May-grant grant): one adding a grant.
    fn flag_grant(&self) -> Lvl {
        (!self.leave && !self.finalize && !self.close).then(|| self.after()).flatten().and(self.value.map(|v| v.role))
    }
    /// The grants it rests on (spec/validity.md §1.1): its path's, and a self-removal's own; and the closes of its
    /// hops' holders, which no part lowers.
    fn rests(&self) -> impl Iterator<Item = E> + '_ {
        self.hops.iter().copied().chain(self.leave.then_some(self.e)).chain(self.under.iter().copied())
    }
    fn rests_on(&self, e: E) -> bool {
        self.rests().any(|h| h == e)
    }
    /// A self-removal's need at the grant it lowers (spec/validity.md §1.4): more than its value
    /// leaves the holder; a value with an `until` leaves nothing.
    fn leave_need(&self) -> Need {
        let v = self.value.filter(|v| v.until.is_none());
        let r = v.map(|v| v.role);
        Need::Above(r, grantable(r, flag(v.as_ref())))
    }
}

#[derive(Clone)]
struct GrantInfo {
    name: (Holder, Tid),
    record: bool,
    /// Thing t's close (spec/permissions.md §1.5 Close), named (t, t): its applied closing parts are its entries. No
    /// grant write sets it (one whose holder is its target is not well).
    close: bool,
    /// For a grant held by a thing: that thing's close.
    closer: Option<E>,
    /// Union-find over the grants: a root names its component.
    parent: E,
    /// The pass: its applied writes by key.
    hist: Map<Key, Entry>,
    /// The keys of its cuts below each of `LEVELS`.
    cuts: [Set<Key>; 2],
    /// The held parts setting it, and those resting on it.
    setters: Set<(Key, Slot)>,
    resting: Set<(Key, Slot)>,
    /// The tick its history, or the status of a part resting on it, last moved at.
    moved: u64,
}

impl GrantInfo {
    fn nil() -> GrantInfo {
        let none = Tid::from_bytes([0; 15]);
        GrantInfo { name: (Holder::Thing(none), none), record: false, close: false, closer: None, parent: E::MAX, hist: Map::new(), cuts: Default::default(), setters: Set::new(), resting: Set::new(), moved: 0 }
    }
}

/// A lowering judged: its verdict is in its item; applied, its drops.
#[derive(Clone)]
struct Event {
    key: Key,
    slot: Slot,
    drops: Vec<Slot>,
    /// On the last event of a pass that ends: the parts it applied from its earliest drop on,
    /// which the next pass walks again. Every part some pass applies is in the settled walk or in
    /// one of these: a part before a pass's earliest drop stands as it was in the next pass.
    ran: Vec<Slot>,
}

/// One component: its parts in key order, the events given in order, its trusted writes walked
/// as trusted and those void, and the earliest key an update touched.
#[derive(Clone, Default)]
struct Comp {
    order: Map<Key, Slot>,
    events: imbl::Vector<Arc<Event>>,
    active: Set<Slot>,
    void: Set<Slot>,
    /// The parts some walk of its last settle other than the settled one applied: an earlier
    /// round's, a void check's (`Item::before`).
    before: Set<Slot>,
    dirty: Option<Key>,
    /// Its settle's first round (every trusted write, none pressed) is read from `Walk::plain`.
    plain: bool,
}

/// What an update changed, as first found: `Walk::changed` compares with what stands.
#[derive(Clone, Default)]
struct Journal {
    /// Each part's status, and whether it gives (`Walk::gives`), as first found.
    status: BTreeMap<WriteId, Option<(Status, bool)>>,
    hist: BTreeMap<(E, Key), Option<Entry>>,
    /// The things whose record `expires` changed: closed differently from the start.
    expired: BTreeSet<Tid>,
    finals: BTreeMap<E, Lvl>,
    firsts: BTreeMap<E, [Option<Key>; 2]>,
}

#[derive(Clone)]
pub(super) struct Walk {
    mint: Map<Tid, Holder>,
    single: bool,
    grants: Tab<GrantInfo>,
    /// Per thing, the grants it holds that are interned.
    held_by: SetMap<Tid, E>,
    /// Each thing's record `expires`: it closes there (spec/permissions.md §1.5 Close).
    expires: Map<Tid, Time>,
    /// The applied closing parts by key, each with its thing.
    closes: Set<(Key, Tid)>,
    grant_ids: Map<(Holder, Tid), E>,
    items: Tab<Item>,
    free: imbl::Vector<Slot>,
    freed: Vec<Slot>,
    ids: Map<WriteId, Slot>,
    commits: Map<CommitId, Arc<Vec<Slot>>>,
    comps: Map<E, Comp>,
    void: Set<WriteId>,
    journal: Journal,
    /// Counts the moves (`GrantInfo::moved`).
    tick: u64,
    /// Where a component's settle presses a trusted write in its first round: that round's walk,
    /// kept beside this one and given every input, so each settle walks both from what moved
    /// (`Comp::plain`). Its other components are walked only once one of them presses.
    plain: Option<Box<Walk>>,
    pub counts: Counts,
}

impl Walk {
    /// `single`: every grant in one component (a test mode: the walk by components must read
    /// exactly as it).
    pub(super) fn new(records: &BTreeMap<Tid, Holder>, single: bool) -> Walk {
        let mut w = Walk {
            mint: records.iter().map(|(t, h)| (*t, *h)).collect(),
            single,
            grants: Tab::new(GrantInfo::nil()),
            held_by: SetMap::default(),
            expires: Map::new(),
            closes: Set::new(),
            grant_ids: Map::new(),
            items: Tab::new(Item::nil()),
            free: imbl::Vector::new(),
            freed: vec![],
            ids: Map::new(),
            commits: Map::new(),
            comps: Map::new(),
            void: Set::new(),
            journal: Journal::default(),
            tick: 0,
            plain: None,
            counts: Counts::default(),
        };
        for (t, a) in records {
            w.intern((*a, *t));
        }
        w
    }

    fn intern(&mut self, name: (Holder, Tid)) -> E {
        if let Some(&e) = self.grant_ids.get(&name) {
            return e;
        }
        let close = name.0 == Holder::Thing(name.1);
        let closer = match name.0 {
            Holder::Thing(g) if !close => Some(self.intern((name.0, g))),
            _ => None,
        };
        let e = self.grants.len();
        self.grants.push(GrantInfo { name, record: self.mint.get(&name.1) == Some(&name.0), close, closer, parent: e, ..GrantInfo::nil() });
        self.grant_ids.insert(name, e);
        if let (Holder::Thing(g), false) = (name.0, close) {
            self.held_by.insert(g, e);
        }
        if self.single && e > 0 {
            self.union(0, e);
        }
        e
    }

    /// A record that came: `t`'s record holder (its mint admin, or the key it holds), its record
    /// grant in force from the start. A held part
    /// whose shape read `t`'s record chain without it is the caller's to give again.
    pub(super) fn add_record(&mut self, t: Tid, admin: Holder) {
        self.add_record_here(t, admin);
        self.mirror(|p| p.add_record_here(t, admin));
    }

    /// Gives `plain` what this walk was given, adding its work to this one's counts.
    fn mirror(&mut self, f: impl FnOnce(&mut Walk)) {
        let Some(p) = self.plain.as_mut() else { return };
        let before = p.counts;
        f(p);
        let d = p.counts.since(&before);
        self.counts.add(&d);
    }

    fn add_record_here(&mut self, t: Tid, admin: Holder) {
        self.mint.insert(t, admin);
        match self.grant_ids.get(&(admin, t)).copied() {
            Some(e) if !self.ed(e).record => {
                let fin = self.final_pair(e).0;
                self.journal.finals.entry(e).or_insert(fin);
                self.note_first(e);
                self.grants[e].record = true;
                self.join_resting(e, e);
                self.touch(e, FIRST);
            }
            Some(_) => {}
            None => {
                self.intern((admin, t));
            }
        }
    }

    /// A record that went: its record grant with it, from the start.
    pub(super) fn remove_record(&mut self, t: &Tid) {
        self.remove_record_here(t);
        self.mirror(|p| p.remove_record_here(t));
    }

    fn remove_record_here(&mut self, t: &Tid) {
        let Some(admin) = self.mint.remove(t) else { return };
        if let Some(e) = self.grant_ids.get(&(admin, *t)).copied().filter(|&e| self.ed(e).record) {
            let fin = self.final_pair(e).0;
            self.journal.finals.entry(e).or_insert(fin);
            self.note_first(e);
            self.grants[e].record = false;
            self.join_resting(e, e);
            self.touch(e, FIRST);
        }
    }

    /// The held commits with a grant-class part resting on (holder, target) (spec/validity.md §1.1 Rests on).
    pub(super) fn resting(&self, holder: &Holder, target: &Tid) -> BTreeSet<CommitId> {
        let Some(ed) = self.grant(holder, target) else { return BTreeSet::new() };
        ed.resting.iter().map(|&(_, s)| self.it(s).id.0).collect()
    }

    /// The held commits with a grant-class part setting or resting on (holder, target).
    pub(super) fn through(&self, holder: &Holder, target: &Tid) -> BTreeSet<CommitId> {
        let Some(ed) = self.grant(holder, target) else { return BTreeSet::new() };
        ed.setters.iter().chain(&ed.resting).map(|&(_, s)| self.it(s).id.0).collect()
    }

    fn grant(&self, holder: &Holder, target: &Tid) -> Option<&GrantInfo> {
        self.grant_ids.get(&(*holder, *target)).map(|&e| self.ed(e))
    }

    fn ed(&self, e: E) -> &GrantInfo {
        &self.grants[e]
    }

    fn it(&self, s: Slot) -> &Item {
        &self.items[s]
    }

    fn find(&self, mut e: E) -> E {
        while self.ed(e).parent != e {
            e = self.ed(e).parent;
        }
        e
    }

    /// Joins the components of `a` and `b`, the smaller into the larger. Its events go after the
    /// larger's: the two walked nothing of each other, so any order keeping each one's is a walk
    /// of both.
    fn union(&mut self, a: E, b: E) -> E {
        let (a, b) = (self.find(a), self.find(b));
        if a == b {
            return a;
        }
        let len = |c: Option<&Comp>| c.map_or(0, |c| c.order.len());
        let plain = |c: Option<&Comp>| c.is_some_and(|c| c.plain);
        let (ca, cb) = (self.comps.get(&a), self.comps.get(&b));
        if (plain(ca) && len(cb) > 0) || (plain(cb) && len(ca) > 0) {
            // walked apart in `plain`: the first round is read here again
            self.unplain(a);
            self.unplain(b);
        }
        let (big, small) = if len(self.comps.get(&a)) >= len(self.comps.get(&b)) { (a, b) } else { (b, a) };
        self.grants[small].parent = big;
        if let Some(s) = self.comps.remove(&small) {
            self.counts.merged += (s.order.len() + s.events.len()) as u64;
            let c = self.comps.entry(big).or_default();
            c.order.extend(s.order);
            c.events.append(s.events);
            c.active.extend(s.active);
            c.void.extend(s.void);
            c.before.extend(s.before);
            c.dirty = [c.dirty, s.dirty].into_iter().flatten().min();
            c.plain |= s.plain;
        }
        big
    }

    /// Joins `e`'s component and `root` with the components of the parts resting on `e`.
    fn join_resting(&mut self, e: E, root: E) -> E {
        let mut root = self.union(root, e);
        let resting: Vec<E> = self.ed(e).resting.iter().map(|&(_, s)| self.it(s).e).collect();
        for r in resting {
            root = self.union(root, r);
        }
        root
    }

    fn touch(&mut self, e: E, k: Key) {
        let c = self.find(e);
        let d = &mut self.comps.entry(c).or_default().dirty;
        *d = Some(d.map_or(k, |x| x.min(k)));
    }

    /// Part `s` moved within a run (applied otherwise than before, in D or out): its grant's
    /// history, and what an audit of each grant it rests on reads. Applying otherwise is seen as
    /// the pass takes it again; a drop at once, since a later part of the dropping commit reads
    /// the histories with it in them as passed over (`keeps`, `gone`) before the pass restarts.
    /// An input moving between runs (a part come or gone, seeds, records, `expires`) undoes
    /// every event at or after its key, so no void verdict reading it stands.
    fn moved(&mut self, s: Slot) {
        self.tick += 1;
        let es: Vec<E> = self.it(s).rests().chain([self.it(s).e]).collect();
        for e in es {
            self.grants[e].moved = self.tick;
        }
    }

    /// A commit's grant-class parts as items, in the commit's order (spec/validity.md §1.2): the parts on no
    /// hop of a path the commit states, then those on one; in each by thing, then holder.
    fn compile(&mut self, c: &Commit) -> Vec<Item> {
        let mut own: BTreeSet<(Holder, Tid)> = BTreeSet::new();
        let mut sets: BTreeSet<(Holder, Tid)> = BTreeSet::new();
        let mut twice = false;
        for p in c.parts.iter().filter(|p| !matches!(p.kind, PartKind::None)) {
            own.extend(shape(&self.mint, c.key, c.author, &p.path, p.direct, p.on, None, true).hops);
            if let PartKind::Grant(w) = &p.kind {
                twice |= !sets.insert((w.holder, p.on));
            }
        }
        // its closing parts after its grant writes on their thing
        let mut parts: Vec<(bool, Tid, bool, Holder, u32)> = vec![];
        for (n, p) in c.parts.iter().enumerate() {
            if let PartKind::Grant(w) = &p.kind {
                parts.push((own.contains(&(w.holder, p.on)), p.on, false, w.holder, n as u32));
            } else if p.kind.closes() {
                parts.push((false, p.on, true, Holder::Thing(p.on), n as u32));
            }
        }
        parts.sort();
        let mut out = vec![];
        for (place, (_, on, close, holder, n)) in parts.into_iter().enumerate() {
            let Some(p) = c.parts.get(n as usize) else { continue };
            let key = Key { ts: c.ts, author: c.author, commit: c.id, part: place as u32 };
            if close {
                let sh = shape(&self.mint, c.key, c.author, &p.path, p.direct, on, None, true);
                let well = sh.well && !twice;
                let hops: Vec<E> = if well { sh.hops.iter().map(|&h| self.intern(h)).collect() } else { vec![] };
                let under = self.under(&hops);
                let e = self.intern((holder, on));
                out.push(Item { key, id: WriteId(c.id, n), ts: c.ts, author: c.author, on, e, value: None, frontier: None, hops, well, close: true, under, live: true, ..Item::nil() });
                continue;
            }
            let Part { path, direct, kind: PartKind::Grant(w), .. } = p else { continue };
            let sh = shape(&self.mint, c.key, c.author, path, *direct, on, Some(holder), true);
            let well = sh.well && !twice;
            let hops: Vec<E> = if well { sh.hops.iter().map(|&h| self.intern(h)).collect() } else { vec![] };
            let e = self.intern((holder, on));
            // a self-removal reads the grant it lowers too, its holder's close included
            let under = self.under(&hops.iter().copied().chain(sh.leave.then_some(e)).collect::<Vec<E>>());
            out.push(Item {
                key,
                id: WriteId(c.id, n),
                ts: c.ts,
                author: c.author,
                on,
                e,
                value: w.value,
                frontier: w.frontier.clone(),
                hops,
                well,
                leave: sh.leave,
                // a removal (or its saying-retain form, `until` 0) of another holder's grant carrying no frontier, no self-removal (spec/permissions.md §2.2, §2.3 Finalize)
                finalize: w.value.is_none_or(|v| v.says_retain()) && w.frontier.is_none() && !sh.leave && holder != Holder::Thing(c.author),
                close: false,
                under,
                live: true,
                verdict: None,
                dropped: None,
                seeded: false,
                pressed: false,
                ..Item::nil()
            });
        }
        out
    }

    /// The closes of the holders of `hops`.
    fn under(&self, hops: &[E]) -> Vec<E> {
        let mut u: Vec<E> = hops.iter().filter_map(|&h| self.ed(h).closer).collect();
        u.sort_unstable();
        u.dedup();
        u
    }

    /// Takes in commits not held: their parts join their components, each dirty from its key.
    pub(super) fn take(&mut self, commits: &[Commit]) {
        self.take_here(commits);
        self.mirror(|p| p.take_here(commits));
    }

    fn take_here(&mut self, commits: &[Commit]) {
        for c in commits {
            let mut slots = vec![];
            let mut by_thing: BTreeMap<Tid, E> = BTreeMap::new();
            for it in self.compile(c) {
                let s = match self.free.pop_back() {
                    Some(s) => {
                        self.items[s] = it;
                        s
                    }
                    None => {
                        self.items.push(it);
                        self.items.len() - 1
                    }
                };
                let it = self.it(s).clone();
                self.journal.status.entry(it.id).or_insert(None);
                self.ids.insert(it.id, s);
                // a commit's parts on a thing fall together: one component, with the grants it
                // sets and the grants it rests on that a held part sets. A grant no held part sets
                // stands at its record value or none whatever else is held, so nothing is joined
                // through it (every commit signed as a thing rests on its key hop); its first
                // setter joins the parts resting on it.
                let first = self.ed(it.e).setters.is_empty();
                self.grants[it.e].setters.insert((it.key, s));
                for h in it.rests() {
                    self.grants[h].resting.insert((it.key, s));
                }
                let mut root = *by_thing.entry(it.on).or_insert(it.e);
                for h in it.rests().chain([it.e]).collect::<Vec<_>>() {
                    if !self.ed(h).setters.is_empty() {
                        root = self.union(root, h);
                    }
                }
                if first {
                    root = self.join_resting(it.e, root);
                }
                let root = self.find(root);
                self.comps.entry(root).or_default().order.insert(it.key, s);
                self.touch(it.e, it.key);
                slots.push(s);
            }
            self.seed_new(&slots);
            self.commits.insert(c.id, Arc::new(slots));
        }
    }

    /// Forgets held commits: their parts leave their components, each dirty from its key.
    pub(super) fn forget(&mut self, commits: &[CommitId]) {
        self.forget_here(commits);
        self.mirror(|p| p.forget_here(commits));
    }

    fn forget_here(&mut self, commits: &[CommitId]) {
        for c in commits {
            for s in self.commits.remove(c).map(Arc::unwrap_or_clone).unwrap_or_default() {
                let it = self.it(s).clone();
                self.note(s);
                self.ids.remove(&it.id);
                self.void.remove(&it.id);
                self.unapply(s);
                self.note_first(it.e);
                self.grants[it.e].setters.remove(&(it.key, s));
                for h in it.rests() {
                    self.grants[h].resting.remove(&(it.key, s));
                }
                let root = self.find(it.e);
                let c = self.comps.entry(root).or_default();
                // its place among the trusted writes stays until `settle` finds it gone
                c.order.remove(&it.key);
                c.before.remove(&s);
                self.touch(it.e, it.key);
                let dead = &mut self.items[s];
                dead.live = false;
                dead.before = false;
                dead.hops.clear();
                dead.frontier = None;
                self.freed.push(s);
            }
        }
    }

    pub(super) fn holds(&self, c: &CommitId) -> bool {
        self.commits.contains_key(c)
    }

    /// Starts an update: `changed` reports from here.
    pub(super) fn begin(&mut self) {
        self.journal = Journal::default();
        self.free.extend(self.freed.drain(..));
        self.mirror(|p| p.begin());
    }

    // ---- the journal ----

    fn note(&mut self, s: Slot) {
        let id = self.it(s).id;
        if !self.journal.status.contains_key(&id) {
            let st = Some((self.status_of(s), self.gives_of(s)));
            self.journal.status.insert(id, st);
        }
    }

    fn note_grant(&mut self, e: E, k: Key) {
        self.note_first(e);
        let fin = self.final_pair(e).0;
        self.journal.finals.entry(e).or_insert(fin);
        let old = self.ed(e).hist.get(&k).copied();
        self.journal.hist.entry((e, k)).or_insert(old);
    }

    /// Before `e`'s applied history or record changes.
    fn note_first(&mut self, e: E) {
        if !self.journal.firsts.contains_key(&e) {
            let was = self.firsts(e);
            self.journal.firsts.insert(e, was);
        }
    }

    /// Before thing `e`'s close changes: the final pair of every grant it holds.
    fn note_close(&mut self, e: E) {
        let Holder::Thing(g) = self.ed(e).name.0 else { return };
        for h in self.held_by.of(&g).iter().copied().collect::<Vec<_>>() {
            let fin = self.final_pair(h).0;
            self.journal.finals.entry(h).or_insert(fin);
        }
    }

    /// Takes part `s` out of the pass.
    fn unapply(&mut self, s: Slot) {
        let (e, k) = (self.it(s).e, self.it(s).key);
        if self.it(s).how.is_some() {
            if self.it(s).close {
                self.note_close(e);
                self.closes.remove(&(k, self.it(s).on));
            }
            self.note_grant(e, k);
            let ed = &mut self.grants[e];
            ed.hist.remove(&k);
            for c in &mut ed.cuts {
                c.remove(&k);
            }
            self.items[s].how = None;
        }
    }

    /// Puts part `s` in the pass, applied as `how`.
    fn apply(&mut self, s: Slot, how: How, en: Entry) {
        let (e, k) = (self.it(s).e, self.it(s).key);
        if self.it(s).close {
            self.note_close(e);
            self.closes.insert((k, self.it(s).on));
        }
        self.note_grant(e, k);
        let ed = &mut self.grants[e];
        for (c, r) in ed.cuts.iter_mut().zip(LEVELS) {
            if en.a.cuts(r) {
                c.insert(k);
            }
        }
        ed.hist.insert(k, en);
        self.items[s].how = Some(how);
    }

    /// The pass back to before `m` in component `c`: every part at or after it unapplied.
    fn truncate(&mut self, c: E, m: Key) {
        let later: Vec<Slot> = self.comps.get(&c).into_iter().flat_map(|c| c.order.range(m..).map(|x| *x.1)).collect();
        for s in later {
            self.note(s);
            if !self.it(s).pending {
                let was = self.outcome(s);
                let it = &mut self.items[s];
                it.was = was;
                it.pending = true;
            }
            self.unapply(s);
        }
    }

    /// How part `s` applies in the pass, with its entry.
    fn outcome(&self, s: Slot) -> Option<(How, Entry)> {
        let it = self.it(s);
        Some((it.how?, *self.ed(it.e).hist.get(&it.key)?))
    }

    /// What the update since `begin` changed.
    pub(super) fn changed(&mut self) -> Changed {
        let j = std::mem::take(&mut self.journal);
        let mut ch = Changed::default();
        for (id, was) in j.status {
            let now = self.ids.get(&id).map(|&s| (self.status_of(s), self.gives_of(s)));
            if now.is_some() && was != now {
                ch.parts.insert(id);
                if matches!(was, Some((Status::Applied | Status::MayGrant, _))) {
                    ch.was_applied.insert(id);
                }
            }
        }
        // per thing, the earliest key its close changed from: a closing part applied or not
        // there, or its record `expires` (from the start)
        let mut closed: BTreeMap<Tid, Key> = j.expired.iter().map(|&g| (g, FIRST)).collect();
        for ((e, k), was) in &j.hist {
            if let (true, Holder::Thing(g)) = (self.ed(*e).close, self.ed(*e).name.0)
                && was.is_some() != self.ed(*e).hist.contains_key(k)
            {
                ch.closes.insert(g);
                let at = closed.entry(g).or_insert(*k);
                *at = (*at).min(*k);
            }
        }
        // a grant that gives something before or after (a record grant, or one with a history)
        // changed from there; one giving nothing either way did not
        for (g, k) in closed {
            for &h in self.held_by.of(&g).iter() {
                let had = j.hist.range((h, FIRST)..(h + 1, FIRST)).any(|(_, w)| w.is_some());
                if self.ed(h).record || had || !self.ed(h).hist.is_empty() {
                    let at = ch.grants.entry(self.ed(h).name).or_insert(k);
                    *at = (*at).min(k);
                }
                // a cut after it reads the close (whether it took down a re-grant)
                if let Some(&last) = self.ed(h).cuts.iter().filter_map(|c| c.range(k..).next_back()).max() {
                    let at = ch.cuts.entry(self.ed(h).name).or_insert(last);
                    *at = (*at).max(last);
                }
            }
        }
        for ((e, k), was) in j.hist {
            if self.ed(e).close {
                continue;
            }
            let now = self.ed(e).hist.get(&k).copied();
            let name = self.ed(e).name;
            if was.map(|x| x.a.value) != now.map(|x| x.a.value) {
                let at = ch.grants.entry(name).or_insert(k);
                *at = (*at).min(k);
            }
            // a cut came or went, or what its grant gave just before it changed (whether it
            // took down a re-grant: spec/validity.md §2.1)
            let cut = |x: Option<Entry>| LEVELS.map(|r| x.is_some_and(|x| x.a.cuts(r)));
            if cut(was) != cut(now) || (cut(now).contains(&true) && was.map(|x| x.a.before) != now.map(|x| x.a.before)) {
                let at = ch.cuts.entry(name).or_insert(k);
                *at = (*at).max(k);
            }
        }
        for (e, was) in j.finals {
            if was != self.final_pair(e).0 {
                ch.regrant.insert(self.ed(e).name);
            }
        }
        for (e, was) in j.firsts {
            if was != self.firsts(e) {
                ch.regrant.insert(self.ed(e).name);
            }
        }
        ch
    }

    // ---- trust ----

    /// Whether `j` is a seed of trusted write `r` by itself (spec/validity.md §5.1 Seeds): of another commit,
    /// ordered before it, resting on its hop, not named, its least need there not met; a
    /// self-removal of its grant only where `pressed` (a walk failed `r`: the settle's D alone,
    /// never a fork's seeds, §5.2).
    fn seeds_alone(&self, r: Slot, j: Slot, pressed: bool) -> bool {
        let (rt, jt) = (self.it(r), self.it(j));
        jt.key < rt.key && jt.id.0 != rt.id.0 && jt.rests_on(rt.e) && !self.listed(r, j) && if self.leave_of(j, rt.e) { pressed } else { !self.need(j, rt.e, true).met(rt.after(), rt.after_grant()) }
    }

    /// Whether `j` is a self-removal of grant `e`.
    fn leave_of(&self, j: Slot, e: E) -> bool {
        let jt = self.it(j);
        jt.leave && jt.e == e && !jt.hops.contains(&e)
    }

    /// Whether held lowering `r` is ordered after a self-removal of its grant it does not name:
    /// trusted and failing, it would take it as a seed.
    fn presses(&self, r: Slot) -> bool {
        let rt = self.it(r);
        self.ed(rt.e).resting.range(..(rt.key, 0)).any(|&(_, j)| self.leave_of(j, rt.e) && self.it(j).id.0 != rt.id.0 && !self.listed(r, j))
    }

    /// The seeds of `r` as a fork's (spec/validity.md §5.2): those by themselves, and with each
    /// the other parts of its commit on its thing ordered before `r`; never what a walk failing
    /// `r` adds, so a reading of them is the same whatever trust sets the walk went through.
    fn seeds_of(&mut self, r: Slot) -> BTreeSet<Slot> {
        self.seeds(r, false, false)
    }

    /// `seeds_of`, or with `signed` only the seeds its holder's grant let sign, each judged by
    /// itself, a part beside a seed in its commit too (spec/validity.md §5.4 Signed with
    /// authority): whose least need at `r`'s hop that hop met just
    /// before the seed's own key in the settled walk. A part signed where the hop never gave
    /// what it needs applies in no pass, so it makes no fork.
    ///
    /// Invariant: what applies in no pass moves no exclusion. The hop's value before a seed is
    /// set by the hop's setters, which never rest on it, so trusting `r` leaves it as is. Who
    /// writes the inputs: the seed's author (any holder below the hop) and the hop's setters.
    fn seeds(&mut self, r: Slot, signed: bool, pressed: bool) -> BTreeSet<Slot> {
        let rt = self.it(r).clone();
        let before: Vec<Slot> = self.ed(rt.e).resting.range(..(rt.key, 0)).map(|x| x.1).collect();
        self.counts.audited += before.len() as u64;
        let alone: Vec<Slot> = before.into_iter().filter(|&j| self.seeds_alone(r, j, pressed)).collect();
        let mut out: BTreeSet<Slot> = alone.iter().copied().collect();
        for j in alone {
            let jt = self.it(j);
            out.extend(self.commits.get(&jt.id.0).into_iter().flat_map(|v| v.iter()).copied().filter(|&x| self.it(x).on == jt.on && self.it(x).key < rt.key));
        }
        // each seed judged by itself, one beside a seed by itself too
        if signed {
            out.retain(|&j| {
                let jt = self.it(j);
                self.need(j, rt.e, true).met(self.at(rt.e, jt.key, jt.ts), self.lets(rt.e, jt.key, jt.ts))
            });
        }
        out
    }

    /// Seeds component `c` anew under its active trusted writes; it is walked from scratch.
    fn reseed(&mut self, c: E) {
        let Some(comp) = self.comps.get(&c) else { return };
        let (all, active): (Vec<Slot>, Vec<Slot>) = (comp.order.values().copied().collect(), comp.active.iter().copied().collect());
        let mut seeds = BTreeSet::new();
        for r in active {
            seeds.extend(self.seeds(r, false, self.it(r).pressed));
        }
        for s in all {
            let on = seeds.contains(&s);
            if self.it(s).seeded != on {
                self.note(s);
                self.items[s].seeded = on;
            }
        }
        self.touch(c, FIRST);
    }

    /// Seeds the new parts `slots` of one commit under the trusted writes active in their
    /// components.
    fn seed_new(&mut self, slots: &[Slot]) {
        for &j in slots {
            let active: Vec<Slot> = self.comps.get(&self.find(self.it(j).e)).into_iter().flat_map(|c| c.active.iter().copied()).filter(|&r| self.it(r).live).collect();
            self.counts.audited += active.len() as u64;
            for r in active {
                if !self.seeds_alone(r, j, self.it(r).pressed) {
                    continue;
                }
                let (on, rk) = (self.it(j).on, self.it(r).key);
                for &x in slots {
                    let xt = &mut self.items[x];
                    xt.seeded |= xt.on == on && xt.key < rk;
                }
            }
        }
    }

    /// Settles every component an update touched, and those holding a write of `switched` (added
    /// to or taken from `trust`), each as from scratch under the trust set (spec/validity.md §5.1
    /// Seeds): its held trusted writes walked as trusted, then the walk, the trusted writes it does
    /// not apply void (`void_of`), and the walk again without their seeds, until none fails. A
    /// component whose first round presses reads that round from `plain` (`Comp::plain`), so an
    /// update walks both from what moved.
    pub(super) fn settle(&mut self, trust: &Set<WriteId>, switched: &BTreeSet<WriteId>) {
        for id in switched {
            if let Some(&s) = self.ids.get(id) {
                self.touch(self.it(s).e, FIRST);
            }
        }
        let dirty: Vec<E> = self.comps.iter().filter(|(_, c)| c.dirty.is_some()).map(|(&e, _)| e).collect();
        let held: Vec<Slot> = trust.iter().filter_map(|id| self.ids.get(id).copied()).collect();
        for c in dirty {
            // read as from scratch: every held trusted write of it counts again
            let all: BTreeSet<Slot> = held.iter().copied().filter(|&s| self.find(self.it(s).e) == c).collect();
            let mut round = 0;
            let mut failing = vec![];
            if self.comps.get(&c).is_some_and(|x| x.plain) {
                let first = self.plain_round(c, &all, true);
                if first.is_empty() {
                    self.unplain(c);
                } else {
                    // the second round: the first's failing writes pressed
                    self.clear_settle(c);
                    let mut moved = false;
                    for &s in &all {
                        let on = first.contains(&s);
                        if self.it(s).pressed != on {
                            self.items[s].pressed = on;
                            moved = true;
                        }
                    }
                    if !self.set_active(c, all.iter().copied().collect()) && moved {
                        self.reseed(c);
                    }
                    self.run(c);
                    failing = self.failing(c);
                    round = 1;
                }
            }
            if round == 0 {
                failing = self.round_zero(c, &all);
            }
            while !failing.is_empty() {
                // a failing write first takes every self-removal of its grant it does not name
                let press: Vec<Slot> = failing.iter().copied().filter(|&s| !self.it(s).pressed).collect();
                if !press.is_empty() {
                    if round == 0 {
                        self.make_plain(c, &all);
                    } else {
                        self.mark_before(c);
                    }
                    for s in press {
                        self.items[s].pressed = true;
                    }
                    self.reseed(c);
                } else {
                    self.mark_before(c);
                    for s in self.void_of(c, failing) {
                        self.void.insert(self.it(s).id);
                        if let Some(comp) = self.comps.get_mut(&c) {
                            comp.void.insert(s);
                        }
                    }
                    // which writes fail is read again under the writes left
                    for &s in &all {
                        self.items[s].pressed = false;
                    }
                    let active: Set<Slot> = self.comps.get(&c).into_iter().flat_map(|comp| comp.active.iter().filter(|s| !comp.void.contains(*s)).copied()).collect();
                    self.set_active(c, active);
                }
                round += 1;
                self.run(c);
                failing = self.failing(c);
            }
        }
    }

    /// Component `c`'s first round (spec/validity.md §5.1 Seeds): every trusted write of `all`
    /// active, none pressed; its failing writes.
    fn round_zero(&mut self, c: E, all: &BTreeSet<Slot>) -> Vec<Slot> {
        self.clear_settle(c);
        // a write pressed by an earlier settle seeds its self-removals until reseeded
        let mut stale = false;
        for &s in all {
            if self.it(s).pressed {
                self.items[s].pressed = false;
                stale = true;
            }
        }
        if !self.set_active(c, all.iter().copied().collect()) && stale {
            self.reseed(c);
        }
        self.run(c);
        self.failing(c)
    }

    /// Clears what component `c`'s last settle marked: what earlier rounds applied, the writes void.
    fn clear_settle(&mut self, c: E) {
        let Some(comp) = self.comps.get_mut(&c) else { return };
        let before = std::mem::take(&mut comp.before);
        for s in std::mem::take(&mut comp.void) {
            let id = self.items[s].id;
            self.void.remove(&id);
        }
        for s in before {
            self.note(s);
            self.items[s].before = false;
        }
    }

    /// The active trusted writes of `c` its walk does not apply.
    fn failing(&self, c: E) -> Vec<Slot> {
        self.comps.get(&c).into_iter().flat_map(|c| c.active.iter().copied()).filter(|&s| self.it(s).how.is_none()).collect()
    }

    /// `c`'s first round, of the trusted writes `all`, walked in `plain`: its failing writes. With
    /// `note`, what moved there is noted here as it gave before (`gives_of` reads it).
    fn plain_round(&mut self, c: E, all: &BTreeSet<Slot>, note: bool) -> BTreeSet<Slot> {
        let ids: Vec<WriteId> = all.iter().map(|&s| self.it(s).id).collect();
        let Some(p) = self.plain.as_mut() else { return BTreeSet::new() };
        let before = p.counts;
        let (pc, pall) = (p.find(c), ids.iter().filter_map(|id| p.ids.get(id).copied()).collect());
        let failing: Vec<WriteId> = p.round_zero(pc, &pall).into_iter().map(|s| p.it(s).id).collect();
        let moved: Vec<(WriteId, bool)> = if note { p.journal.status.iter().map(|(id, was)| (*id, was.is_some_and(|w| w.1))).collect() } else { vec![] };
        let d = p.counts.since(&before);
        self.counts.add(&d);
        for (id, gave) in moved {
            let Some(&s) = self.ids.get(&id) else { continue };
            if self.find(self.it(s).e) == c && !self.journal.status.contains_key(&id) {
                let st = Some((self.status_of(s), self.own_gives(s) || gave));
                self.journal.status.insert(id, st);
            }
        }
        failing.iter().filter_map(|id| self.ids.get(id).copied()).collect()
    }

    /// Keeps `c`'s first round, just walked here, in `plain` from now on.
    fn make_plain(&mut self, c: E, all: &BTreeSet<Slot>) {
        if self.plain.is_some() {
            // its `c` stands as it was last walked there: walked on to this round
            self.plain_round(c, all, false);
        } else {
            let journal = std::mem::take(&mut self.journal);
            let p = self.clone();
            self.journal = journal;
            self.plain = Some(Box::new(p));
        }
        if let Some(comp) = self.comps.get_mut(&c) {
            comp.plain = true;
        }
    }

    /// Reads `c`'s first round here again; `plain` goes once no component reads it.
    fn unplain(&mut self, c: E) {
        let Some(comp) = self.comps.get(&c).filter(|x| x.plain) else { return };
        let slots: Vec<Slot> = comp.order.values().copied().collect();
        for s in slots {
            self.note(s);
        }
        if let Some(comp) = self.comps.get_mut(&c) {
            comp.plain = false;
        }
        if !self.comps.values().any(|x| x.plain) {
            self.plain = None;
        }
    }

    /// Of the trusted writes `failing` that component `c`'s walk does not apply, those it does not
    /// apply without the others' seeds either, or all of them where none is (spec/validity.md §5.1
    /// Seeds): a write failing only under another's seeds keeps its own. Leaves `c` active as it
    /// stood, walked again by the caller.
    fn void_of(&mut self, c: E, failing: Vec<Slot>) -> Vec<Slot> {
        let Some(base) = self.comps.get(&c).map(|comp| comp.active.clone()).filter(|_| failing.len() > 1) else { return failing };
        let mut gone = Vec::new();
        for &s in &failing {
            self.set_active(c, base.iter().copied().filter(|r| *r == s || !failing.contains(r)).collect());
            self.run(c);
            self.mark_before(c);
            if self.it(s).how.is_none() {
                gone.push(s);
            }
        }
        self.set_active(c, base);
        if gone.is_empty() { failing } else { gone }
    }

    /// Marks what some pass of component `c`'s walk as it stands applies as given by a walk
    /// other than the settled one (`Comp::before`): which trusted writes are void reads it.
    fn mark_before(&mut self, c: E) {
        let ran: Vec<Slot> = self.comps.get(&c).into_iter().flat_map(|c| c.order.values().copied()).filter(|&s| !self.it(s).before && self.gives_of(s)).collect();
        for s in ran {
            self.note(s);
            self.items[s].before = true;
            if let Some(comp) = self.comps.get_mut(&c) {
                comp.before.insert(s);
            }
        }
    }

    /// Walks component `c` under the trusted writes `active` from its next run; whether they
    /// changed (and so it reseeded).
    fn set_active(&mut self, c: E, active: Set<Slot>) -> bool {
        let Some(comp) = self.comps.get_mut(&c).filter(|comp| comp.active != active) else { return false };
        comp.active = active;
        self.counts.scratch += 1;
        self.reseed(c);
        true
    }

    pub(super) fn void_trusted(&self) -> &Set<WriteId> {
        &self.void
    }

    // ---- the pass ----

    /// The grant `e` just before `k`: its value (`None`: never set), and the grant as restored, in
    /// what it gives and lets grant.
    fn state(&self, e: E, k: Key) -> (Option<Option<Grant>>, Lvl, Lvl) {
        let ed = self.ed(e);
        match ed.hist.range(..k).next_back() {
            Some((_, en)) => (Some(en.a.value), en.restored, en.rgrant),
            None if ed.record => (Some(Some(Grant::new(Role::Admin))), ADMIN, ADMIN),
            None => (None, None, None),
        }
    }

    fn value(&self, e: E, k: Key) -> Option<Grant> {
        self.state(e, k).0.flatten()
    }

    /// What `e` gives just before `k`, read at `ts`.
    fn at(&self, e: E, k: Key, ts: Ts) -> Lvl {
        if self.shut(e, k, ts) {
            return None;
        }
        alive(self.value(e, k).as_ref(), ts)
    }

    /// What `e` lets its holder grant just before `k`, read at `ts`.
    fn lets(&self, e: E, k: Key, ts: Ts) -> Lvl {
        if self.shut(e, k, ts) {
            return None;
        }
        let v = self.value(e, k);
        grantable(alive(v.as_ref(), ts), flag(v.as_ref()))
    }

    /// Whether `e`'s holder is closed for a part at `ts` just before `k` (spec/permissions.md §1.5 Close): a closing part
    /// of it applied before `k`, stamped before `ts`. Invariant: a grant held by a closed thing
    /// gives nothing to a part stamped after the close, whatever is written on it.
    fn shut(&self, e: E, k: Key, ts: Ts) -> bool {
        self.ed(e).closer.is_some_and(|c| self.ed(c).hist.range(..k).next().is_some_and(|(ck, _)| ck.ts < ts) || self.expiry(c).is_some_and(|x| ts.wall_ms() >= x))
    }

    /// Whether `e`'s holder is closed at all in the settled walk.
    fn closed(&self, e: E) -> bool {
        self.ed(e).closer.is_some_and(|c| !self.ed(c).hist.is_empty() || self.expiry(c).is_some())
    }

    /// Whether thing `g` is closed by an applied closing part for a part at `ts` just before
    /// `key` (or by its record's `expires` there), or (`None`) by a closing part at all.
    pub(super) fn closed_thing(&self, g: &Tid, at: Option<(&Key, Ts)>) -> bool {
        let parts = self.grant_ids.get(&(Holder::Thing(*g), *g)).map(|&c| &self.ed(c).hist);
        match at {
            None => parts.is_some_and(|h| !h.is_empty()),
            Some((k, ts)) => parts.is_some_and(|h| h.range(..*k).next().is_some_and(|(ck, _)| ck.ts < ts)) || self.expires.get(g).is_some_and(|&x| ts.wall_ms() >= x),
        }
    }

    /// `closed_thing` by closing parts alone.
    pub(super) fn closed_by_part(&self, g: &Tid, at: Option<(&Key, Ts)>) -> bool {
        let Some(h) = self.grant_ids.get(&(Holder::Thing(*g), *g)).map(|&c| &self.ed(c).hist) else { return false };
        match at {
            None => !h.is_empty(),
            Some((k, ts)) => h.range(..*k).next().is_some_and(|(ck, _)| ck.ts < ts),
        }
    }

    /// The things an applied closing part stamped at `ts` or later closes, each with the targets
    /// of the grants it holds: O(those closing parts and their grants).
    pub(super) fn closed_from(&self, ts: Ts) -> Vec<(Tid, Vec<Tid>)> {
        let things: BTreeSet<Tid> = self.closes.range((Key::start(ts), Tid::from_bytes([0; 15]))..).map(|x| x.1).collect();
        things.into_iter().map(|g| (g, self.held_by.of(&g).iter().map(|&e| self.ed(e).name.1).collect())).collect()
    }

    /// The `expires` of the thing whose close `c` is.
    fn expiry(&self, c: E) -> Option<Time> {
        let Holder::Thing(g) = self.ed(c).name.0 else { return None };
        self.expires.get(&g).copied()
    }

    /// Thing `t`'s record `expires` (`None`: none): it closes there, every grant it holds
    /// changed from the start.
    pub(super) fn set_expires(&mut self, t: Tid, at: Option<Time>) {
        self.set_expires_here(t, at);
        self.mirror(|p| p.set_expires_here(t, at));
    }

    fn set_expires_here(&mut self, t: Tid, at: Option<Time>) {
        if self.expires.get(&t).copied() == at {
            return;
        }
        for h in self.held_by.of(&t).iter().copied().collect::<Vec<_>>() {
            let fin = self.final_pair(h).0;
            self.journal.finals.entry(h).or_insert(fin);
            // a grant no held part sets joins nothing: the parts resting on it are walked again
            let resting: Vec<E> = self.ed(h).resting.iter().map(|&(_, s)| self.it(s).e).collect();
            for e in resting.into_iter().chain([h]) {
                self.touch(e, FIRST);
            }
        }
        self.journal.expired.insert(t);
        match at {
            Some(x) => self.expires.insert(t, x),
            None => self.expires.remove(&t),
        };
    }

    /// `r`'s list names `j`: it names `j`'s commit (spec/validity.md §1.1 Terms).
    fn listed(&self, r: Slot, j: Slot) -> bool {
        let jt = self.it(j);
        self.it(r).frontier.as_ref().is_some_and(|f| f.covers(&jt.id.0))
    }

    /// What `j` needs of grant `e` it rests on (spec/validity.md §1.4): admin; a may-grant grant (`as_flag`:
    /// applied as one, or not applied and one that may) its role as what the grant lets grant; a
    /// finalize write; a self-removal, of the grant it lowers, more than it leaves the holder.
    fn need(&self, j: Slot, e: E, as_flag: bool) -> Need {
        let jt = self.it(j);
        if jt.leave && jt.e == e && !jt.hops.contains(&e) {
            return jt.leave_need();
        }
        match jt.flag_grant().filter(|_| as_flag) {
            Some(r) => Need::Flag(Some(r)),
            None if jt.finalize => Need::Role(Some(Role::Write)),
            None => Need::Role(ADMIN),
        }
    }

    /// Whether `it`'s path gives admin just before its key.
    fn admin(&self, it: &Item) -> bool {
        it.hops.iter().all(|&h| self.at(h, it.key, it.ts) == ADMIN)
    }

    /// Whether `it`'s path gives may-grant at its role just before its key (spec/permissions.md §2.3 Path's may-grant): every hop, the
    /// key hop among them, lets its holder grant the role. Invariant: a hop that gives the role
    /// but neither admin nor the flag gives no may-grant through it, wherever it sits on the path.
    fn may_grant(&self, it: &Item) -> bool {
        let Some(r) = it.flag_grant() else { return false };
        !it.hops.is_empty() && it.hops.iter().all(|&h| self.lets(h, it.key, it.ts) >= Some(r))
    }

    /// Walks component `c` again from its dirty key (`Comp::dirty`). The events given before any
    /// pass reached that key stand: the passes that gave them read nothing at or after it. Every
    /// later event is undone (its verdict, its drops), and the pass goes on from the earliest key
    /// those and the update touch: before it the pass is as the walk from scratch has it there.
    fn run(&mut self, c: E) {
        let Some(comp) = self.comps.get_mut(&c) else { return };
        let Some(from) = comp.dirty.take() else { return };
        let keep = comp.events.iter().position(|ev| ev.key >= from).unwrap_or(comp.events.len());
        let undone = comp.events.split_off(keep);
        let mut at = from;
        for ev in undone {
            for &s in &ev.ran {
                if self.it(s).live {
                    self.note(s);
                    self.items[s].ran -= 1;
                }
            }
            for s in ev.drops.iter().copied().chain([ev.slot]) {
                if !self.it(s).live {
                    continue;
                }
                self.note(s);
                self.moved(s);
                let it = &mut self.items[s];
                if s == ev.slot {
                    it.verdict = None;
                } else {
                    it.dropped = None;
                }
                at = at.min(it.key);
            }
        }
        self.truncate(c, at);
        loop {
            self.counts.passes += 1;
            // the commit taking effect, and the drops its parts made in this pass
            let mut cur: Option<CommitId> = None;
            let mut cdrops: Vec<Slot> = vec![];
            let mut next = Included(at);
            while let Some((&k, &s)) = self.comps.get(&c).and_then(|c| c.order.range((next, Unbounded)).next()) {
                if cur != Some(k.commit) {
                    if !cdrops.is_empty() {
                        break;
                    }
                    cur = Some(k.commit);
                }
                next = Excluded(k);
                self.step(c, s, &mut cdrops);
                if self.it(s).pending {
                    let now = self.outcome(s);
                    let it = &mut self.items[s];
                    it.pending = false;
                    if it.was.take() != now {
                        self.moved(s);
                    }
                }
            }
            // the pass ends once a commit whose lowerings dropped has taken effect; the next
            // goes on from the earliest drop
            let Some(first) = cdrops.iter().map(|&s| self.it(s).key).min() else { return };
            self.counts.restarts += 1;
            let ran: Vec<Slot> = self.comps.get(&c).into_iter().flat_map(|c| c.order.range(first..).map(|x| *x.1)).filter(|&s| self.it(s).how.is_some()).collect();
            for &s in &ran {
                self.note(s);
                self.items[s].ran += 1;
            }
            if let Some(ev) = self.comps.get_mut(&c).and_then(|c| c.events.back_mut()) {
                Arc::make_mut(ev).ran = ran;
            }
            self.truncate(c, first);
            at = first;
        }
    }

    /// Takes part `s` in the pass (spec/validity.md §1.3, §1.4).
    fn step(&mut self, c: E, s: Slot, cdrops: &mut Vec<Slot>) {
        self.counts.steps += 1;
        crate::count::walked(1);
        let it = self.it(s).clone();
        if it.dropped.is_some() || it.seeded {
            return;
        }
        let (old, stored, stored_grant) = self.state(it.e, it.key);
        let old = old.flatten();
        let (cur, cur_grant) = (alive(old.as_ref(), it.ts), grantable(alive(old.as_ref(), it.ts), flag(old.as_ref())));
        let (restored, rgrant) = (stored.max(cur), stored_grant.max(cur_grant));
        let (after, after_grant) = (it.after(), it.after_grant());
        // an applied verdict is final; a void one is judged again by a later pass (spec/validity.md §1.4)
        let verdict = it.verdict.filter(|v| it.lowering() && *v == Verdict::Applied);
        let how = match verdict {
            // applied for good where it lowers; where it would raise the grant as restored it
            // applies only as any write does
            Some(_) => {
                if (after > restored || after_grant > rgrant) && !self.admin(&it) {
                    return;
                }
                How::Admin
            }
            None if !it.well => return,
            // a closing part applies by admin on its thing and closes it (spec/permissions.md §1.5 Close)
            None if it.close => {
                if !self.admin(&it) {
                    return;
                }
                let a = Applied { key: it.key, value: None, before: None, explicit: false, restored: None };
                self.apply(s, How::Admin, Entry { a, slot: s, restored: None, rgrant: None });
                return;
            }
            None if it.finalize => {
                // it ends a grant past its `until`, by a writer holding at least the grant's role
                let Some(g) = old.filter(|g| g.until.is_some() && !g.alive_at(Some(it.ts))) else { return };
                if it.hops.iter().any(|&h| self.at(h, it.key, it.ts) < Some(g.role.max(Role::Write))) {
                    return;
                }
                How::Finalize
            }
            None if self.admin(&it) => How::Admin,
            None => {
                if cur.is_some() || !self.may_grant(&it) {
                    return;
                }
                How::Flag
            }
        };
        // a self-removal only lowers, and only where the grant gives more than it leaves
        // (spec/permissions.md §2.3 Self-removal)
        if it.leave && (it.value.is_some_and(|n| !old.is_some_and(|o| leaves(&n, &o))) || !it.leave_need().met(self.at(it.e, it.key, it.ts), self.lets(it.e, it.key, it.ts))) {
            return;
        }
        let explicit = how == How::Admin && !it.leave;
        let mut drops = vec![];
        if verdict.is_none() && explicit && (restored > after || rgrant > after_grant) {
            // Void again where nothing its judgment read moved since. Invariant: a void verdict
            // reads h's history and the statuses of the parts resting on h (the audit), and the
            // histories `keeps` reads with which of their entries are gone; within a run each
            // moving bumps a grant in `reads` (`moved`), and an input moving between runs undoes
            // every event at or after its key, this one's among them where it could read it.
            if it.verdict == Some(Verdict::Void) && !it.reads.is_empty() && it.reads.iter().all(|&e| self.ed(e).moved <= it.judged) {
                self.items[s].judged = self.tick;
                return;
            }
            let q = self.audit(s, restored, rgrant);
            let gone: BTreeSet<Slot> = q.iter().chain(cdrops.iter()).copied().collect();
            let mut reads = vec![it.e];
            let kept = self.keeps(s, &gone, &mut reads);
            if !kept {
                reads.sort_unstable();
                reads.dedup();
                let lt = &mut self.items[s];
                lt.judged = self.tick;
                lt.reads = Arc::from(reads);
                if it.verdict == Some(Verdict::Void) {
                    return;
                }
            }
            self.note(s);
            self.items[s].verdict = Some(if kept { Verdict::Applied } else { Verdict::Void });
            if kept {
                drops = q;
            }
            if let Some(comp) = self.comps.get_mut(&c) {
                comp.events.push_back(Arc::new(Event { key: it.key, slot: s, drops: drops.clone(), ran: vec![] }));
            }
            if !kept {
                return;
            }
        }
        // the grant as restored reads each value with its `until` disregarded
        let raw = it.value.map(|v| v.role);
        let raw_grant = grantable(raw, flag(it.value.as_ref()));
        let (new, new_grant) = match how {
            How::Admin if explicit => (raw, raw_grant),
            How::Flag => (stored.max(raw), stored_grant.max(raw_grant)),
            _ => (stored, stored_grant),
        };
        let a = Applied { key: it.key, value: it.value, before: old, explicit, restored };
        self.apply(s, how, Entry { a, slot: s, restored: new, rgrant: new_grant });
        for j in drops {
            self.note(j);
            self.moved(j);
            self.items[j].dropped = Some(s);
            cdrops.push(j);
        }
    }

    /// The drops of lowering `l`, taking its grant down from `restored` and `rgrant` (spec/validity.md §1.4
    /// Judging a lowering): the held parts of other commits ordered before it, resting on its grant, not in D,
    /// not named, whose need there the grant as restored met and its value does not, and
    /// every self-removal of its grant whatever it needs (only a list keeps a leave before a
    /// lowering, so none undoes what the list keeps); and with each the other parts of its
    /// commit on its thing.
    fn audit(&mut self, l: Slot, restored: Lvl, rgrant: Lvl) -> Vec<Slot> {
        let lt = self.it(l).clone();
        let before: Vec<Slot> = self.ed(lt.e).resting.range(..(lt.key, 0)).map(|x| x.1).collect();
        self.counts.audited += before.len() as u64;
        let droppable = |w: &Walk, j: Slot| {
            let jt = w.it(j);
            jt.dropped.is_none() && !jt.seeded && jt.id.0 != lt.id.0
        };
        let alone: Vec<Slot> = before
            .into_iter()
            .filter(|&j| {
                let jt = self.it(j);
                let n = self.need(j, lt.e, jt.how.is_none_or(|h| h == How::Flag));
                let leave = self.leave_of(j, lt.e);
                droppable(self, j) && !self.listed(l, j) && (leave || (n.met(restored, rgrant) && !n.met(lt.after(), lt.after_grant())))
            })
            .collect();
        let mut q: BTreeSet<Slot> = alone.iter().copied().collect();
        for j in alone {
            let jt = self.it(j);
            q.extend(self.commits.get(&jt.id.0).into_iter().flat_map(|v| v.iter()).copied().filter(|&x| self.it(x).on == jt.on && droppable(self, x)));
        }
        q.into_iter().collect()
    }

    /// Whether lowering `l` keeps its authority once `gone` is dropped (spec/validity.md §1.5): every grant
    /// of its path keeps admin, read back along the parts the pass applied on it, latest first,
    /// passing over `gone`, self-removals still giving admin and grants that do not keep in turn.
    /// Each part's own check is made once; no later part is read and nothing is walked again.
    /// `read` takes every grant whose history it reads.
    fn keeps(&mut self, l: Slot, gone: &BTreeSet<Slot>, read: &mut Vec<E>) -> bool {
        let mut memo: BTreeMap<Slot, bool> = BTreeMap::new();
        // per applied part passed over for good (gone, or a grant that does not keep): the
        // earliest part passed over in one run with it, so a later scan reads the run once
        let mut skip: BTreeMap<(E, Key), Key> = BTreeMap::new();
        // the part checked, the hop of it being read, and where on that hop's history
        let mut stack: Vec<(Slot, usize, Bound<Key>)> = vec![(l, 0, Excluded(self.it(l).key))];
        while let Some(&(w, hop, from)) = stack.last() {
            let (key, ts) = (self.it(w).key, self.it(w).ts);
            let Some(&e) = self.it(w).hops.get(hop) else {
                memo.insert(w, true);
                stack.pop();
                continue;
            };
            read.push(e);
            let mut upper = from;
            let mut passed: Vec<Key> = vec![];
            // whether the hop keeps admin, or the part whose own check comes first
            let decided = loop {
                let Some((k, en)) = self.ed(e).hist.range((Unbounded, upper)).next_back().map(|(k, en)| (*k, *en)) else { break Ok(self.ed(e).record) };
                self.counts.setters += 1;
                let admin = alive(en.a.value.as_ref(), ts) == ADMIN;
                let jt = self.it(en.slot);
                upper = Excluded(skip.get(&(e, k)).copied().unwrap_or(k));
                if gone.contains(&en.slot) || memo.get(&en.slot) == Some(&false) {
                    passed.push(k);
                    continue;
                }
                if jt.leave && admin {
                    passed.clear();
                    continue;
                }
                if jt.leave {
                    break Ok(false);
                }
                match memo.get(&en.slot) {
                    Some(true) => break Ok(admin),
                    _ if jt.lowering_shape() => break Ok(admin),
                    _ => break Err((en.slot, k)),
                }
            };
            if let Some(&to) = passed.last() {
                skip.extend(passed.into_iter().map(|k| ((e, k), to)));
            }
            let Some(top) = stack.last_mut() else { break };
            match decided {
                Ok(true) => *top = (w, hop + 1, Excluded(key)),
                Ok(false) => {
                    memo.insert(w, false);
                    stack.pop();
                }
                Err((j, k)) => {
                    top.2 = Included(k);
                    stack.push((j, 0, Excluded(self.it(j).key)));
                }
            }
        }
        memo.get(&l).copied().unwrap_or(false)
    }

    // ---- readings ----

    fn status_of(&self, s: Slot) -> Status {
        let it = self.it(s);
        debug_assert!(it.live, "a read reaches a removed part");
        match it.how {
            Some(How::Flag) => Status::MayGrant,
            Some(_) => Status::Applied,
            None if it.dropped.is_some() || it.seeded => Status::Dropped,
            None if it.verdict == Some(Verdict::Void) => Status::Void,
            None => Status::Unapplied,
        }
    }

    pub(super) fn status(&self, id: &WriteId) -> Option<Status> {
        self.ids.get(id).map(|&s| self.status_of(s))
    }

    fn gives_of(&self, s: Slot) -> bool {
        let it = self.it(s);
        debug_assert!(it.live, "a read reaches a removed part");
        self.own_gives(s) || (self.plain.as_ref().is_some_and(|p| self.comps.get(&self.find(it.e)).is_some_and(|c| c.plain) && p.gives(&it.id)))
    }

    /// `gives_of` short of the first round `plain` walks.
    fn own_gives(&self, s: Slot) -> bool {
        let it = self.it(s);
        it.how.is_some() || it.ran > 0 || it.before
    }

    /// Whether some pass of a walk the reading reads applies held part `id`: the settled walk,
    /// an earlier round's or a void check's (spec/validity.md §4 What gives). Invariant: walking
    /// without every commit of which no part gives moves no walk: a part no pass applies sets
    /// no hop, so no verdict or drop reads it, and its own drop keeps out only what never
    /// applies (roles-model `forget_moves`).
    pub(super) fn gives(&self, id: &WriteId) -> bool {
        self.ids.get(id).is_some_and(|&s| self.gives_of(s))
    }

    pub(super) fn statuses(&self) -> BTreeMap<WriteId, Status> {
        self.ids.iter().map(|(&id, &s)| (id, self.status_of(s))).collect()
    }

    /// Grant write `id`'s span (notes/write-path.md §1 L3): `Nothing` where the settled walk does
    /// not apply it; else the earliest `ts` at or after its own at which a hop of its stated path
    /// stops giving admin (an `until` passing, a later write setting it below, its holder
    /// closed); else `Never`. O(the writes on its hops).
    pub(super) fn span(&self, id: &WriteId) -> Span {
        let Some(&s) = self.ids.get(id) else { return Span::Nothing };
        if self.status_of(s) != Status::Applied {
            return Span::Nothing;
        }
        let it = self.it(s);
        let from = it.ts;
        let mut first: Option<Ts> = None;
        for &e in &it.hops {
            let ed = self.ed(e);
            let mut points: Vec<Ts> = std::iter::once(from)
                .chain(ed.hist.iter().flat_map(|(k, en)| [Some(k.ts), en.a.value.and_then(|v| v.until).and_then(|u| Ts::make(u, 0))]).flatten())
                .filter(|t| *t >= from)
                .collect();
            points.sort_unstable();
            // what the hop gives at `t`, every write stamped by then applied
            let gives = |t: Ts| Ts::from_u64(t.to_u64() + 1).map_or(ADMIN, |n| self.at(e, Key::start(n), t));
            if let Some(t) = points.into_iter().find(|&t| gives(t) < ADMIN) {
                first = Some(first.map_or(t, |f| f.min(t)));
            }
        }
        first.map_or(Span::Never, Span::At)
    }

    pub(super) fn key_of(&self, id: &WriteId) -> Option<Key> {
        self.ids.get(id).map(|&s| self.it(s).key)
    }

    fn entries(&self, holder: &Holder, target: &Tid) -> impl DoubleEndedIterator<Item = &Entry> + '_ {
        self.grant(holder, target).into_iter().flat_map(|e| e.hist.values())
    }

    pub(super) fn history(&self, holder: &Holder, target: &Tid) -> History {
        self.entries(holder, target).map(|en| (en.a.key, en.a.value)).collect()
    }

    pub(super) fn writes_at(&self, holder: &Holder, target: &Tid, ts: Ts) -> bool {
        self.grant(holder, target).is_some_and(|e| e.hist.range(Key::start(ts)..).next().is_some_and(|(k, _)| k.ts == ts))
    }

    pub(super) fn writes(&self, holder: &Holder, target: &Tid) -> Vec<Applied> {
        self.entries(holder, target).map(|en| en.a).collect()
    }

    /// The keys of the applied closing parts, per thing they close.
    pub(super) fn closings(&self) -> BTreeMap<Tid, BTreeSet<Key>> {
        let mut out: BTreeMap<Tid, BTreeSet<Key>> = BTreeMap::new();
        for &(k, g) in &self.closes {
            out.entry(g).or_default().insert(k);
        }
        out
    }

    /// Every grant with an applied write, and every record grant, with its history.
    pub(super) fn histories(&self) -> BTreeMap<(Holder, Tid), History> {
        self.grants.iter().filter(|e| !e.close && (e.record || !e.hist.is_empty())).map(|e| (e.name, e.hist.values().map(|en| (en.a.key, en.a.value)).collect())).collect()
    }

    pub(super) fn value_before(&self, holder: &Holder, target: &Tid, key: &Key) -> Option<Grant> {
        self.grant_ids.get(&(*holder, *target)).and_then(|&e| self.value(e, *key))
    }

    pub(super) fn role_before(&self, holder: &Holder, target: &Tid, key: &Key) -> Lvl {
        self.grant_ids.get(&(*holder, *target)).and_then(|&e| self.at(e, *key, key.ts))
    }

    /// Whether the grant's holder is closed for a part at `ts` just before `key` (spec/permissions.md §1.5 Close).
    pub(super) fn shut_before(&self, holder: &Holder, target: &Tid, key: &Key, ts: Ts) -> bool {
        self.grant_ids.get(&(*holder, *target)).is_some_and(|&e| self.shut(e, *key, ts))
    }

    fn cuts(&self, holder: &Holder, target: &Tid, r: Role) -> Option<&Set<Key>> {
        self.grant(holder, target).and_then(|e| e.cuts.get(LEVELS.iter().position(|&l| l == r)?))
    }

    /// The key of the last cut of the grant below `r` (write or admin).
    pub(super) fn last_cut(&self, holder: &Holder, target: &Tid, r: Role) -> Option<Key> {
        self.cuts(holder, target, r)?.get_max().copied()
    }

    /// The cuts of the grant below `r` at or after `from`.
    pub(super) fn cuts_from(&self, holder: &Holder, target: &Tid, r: Role, from: &Key) -> Vec<WriteId> {
        let Some(e) = self.grant(holder, target) else { return vec![] };
        self.cuts(holder, target, r).into_iter().flat_map(|c| c.range(*from..)).filter_map(|k| e.hist.get(k)).map(|en| self.it(en.slot).id).collect()
    }

    /// The last applied write on the grant before `key`.
    pub(super) fn last_before(&self, holder: &Holder, target: &Tid, key: &Key) -> Option<(WriteId, Applied)> {
        self.grant(holder, target)?.hist.range(..*key).next_back().map(|(_, en)| (self.it(en.slot).id, en.a))
    }

    /// Whether held part `id` would apply at its key were its grant's value `old` there, the rest
    /// as the settled walk has it (spec/validity.md §1.3; a lowering's judging is not run: a dropped or void
    /// part applies nowhere).
    pub(super) fn would_apply(&self, id: &WriteId, old: Option<Grant>) -> bool {
        let Some(it) = self.ids.get(id).map(|&s| self.it(s)) else { return false };
        if !it.well || it.dropped.is_some() || it.seeded || it.verdict == Some(Verdict::Void) {
            return false;
        }
        let by = if it.finalize {
            old.filter(|g| g.until.is_some() && !g.alive_at(Some(it.ts))).is_some_and(|g| it.hops.iter().all(|&h| self.at(h, it.key, it.ts) >= Some(g.role.max(Role::Write))))
        } else {
            self.admin(it) || alive(old.as_ref(), it.ts).is_none() && self.may_grant(it)
        };
        let cur = alive(old.as_ref(), it.ts);
        by && !(it.leave && (it.value.is_some_and(|n| !old.is_some_and(|o| leaves(&n, &o))) || !it.leave_need().met(cur, grantable(cur, flag(old.as_ref())))))
    }

    /// The lowering whose drops hold part `id` (`None`: not dropped, or a trusted write's seed).
    pub(super) fn dropped_by(&self, id: &WriteId) -> Option<WriteId> {
        let it = self.it(*self.ids.get(id)?);
        it.dropped.map(|d| self.it(d).id)
    }

    /// How the settled walk applies part `id` (`None`: held, not applied; not held).
    pub(super) fn way(&self, id: &WriteId) -> Option<Way> {
        let it = self.it(*self.ids.get(id)?);
        Some(match it.how? {
            How::Admin if it.leave => Way::Leave,
            How::Admin if it.close => Way::Close,
            How::Admin => Way::Explicit,
            How::Flag => Way::MayGrant,
            How::Finalize => Way::Finalize,
        })
    }

    /// The grant as restored after every applied write (spec/validity.md §1.1): what it gives and lets grant.
    pub(super) fn restored(&self, holder: &Holder, target: &Tid) -> (Lvl, Lvl) {
        let Some(ed) = self.grant(holder, target) else { return (None, None) };
        match ed.hist.values().next_back() {
            Some(en) => (en.restored, en.rgrant),
            None if ed.record => (ADMIN, ADMIN),
            None => (None, None),
        }
    }

    /// The last applied write on the grant.
    pub(super) fn last(&self, holder: &Holder, target: &Tid) -> Option<(WriteId, Applied)> {
        self.grant(holder, target)?.hist.values().next_back().map(|en| (self.it(en.slot).id, en.a))
    }

    /// Applied part `id`: its grant and what it found.
    pub(super) fn applied_write(&self, id: &WriteId) -> Option<((Holder, Tid), Applied)> {
        let it = self.it(*self.ids.get(id)?);
        let ed = self.ed(it.e);
        ed.hist.get(&it.key).map(|en| (ed.name, en.a))
    }

    /// The held grant-class parts of `commit`.
    pub(super) fn parts_of(&self, commit: &CommitId) -> Vec<WriteId> {
        self.commits.get(commit).into_iter().flat_map(|v| v.iter()).map(|&s| self.it(s).id).collect()
    }

    /// What `e` gives and lets grant in the end, every `until` counted removed.
    fn final_pair(&self, e: E) -> (Lvl, Lvl) {
        if self.closed(e) || self.ed(e).close {
            return (None, None);
        }
        let ed = self.ed(e);
        let last = ed.hist.values().next_back().map_or(ed.record.then(|| Grant::new(Role::Admin)), |en| en.a.value);
        let v = last.filter(|v| v.until.is_none());
        (v.map(|v| v.role), grantable(v.map(|v| v.role), flag(v.as_ref())))
    }

    /// The final role of each grant the settled walk set (and each record grant), and what it lets
    /// grant.
    pub(super) fn finals(&self) -> BTreeMap<(Holder, Tid), (Lvl, Lvl)> {
        (0..self.grants.len()).filter(|&e| !self.ed(e).close && (self.ed(e).record || !self.ed(e).hist.is_empty())).map(|e| (self.ed(e).name, self.final_pair(e))).collect()
    }

    pub(super) fn final_of(&self, holder: &Holder, target: &Tid) -> Lvl {
        self.grant_ids.get(&(*holder, *target)).and_then(|&e| self.final_pair(e).0)
    }

    /// The grant `e`'s first points for write and admin (spec/validity.md §2.5 Re-grant): the key
    /// of the first part the settled walk applies setting it at the role or above (`until`
    /// disregarded); a record grant's is the start.
    fn firsts(&self, e: E) -> [Option<Key>; 2] {
        let ed = self.ed(e);
        LEVELS.map(|r| if ed.record { Some(FIRST) } else { ed.hist.iter().find(|(_, en)| en.a.value.is_some_and(|v| v.role >= r)).map(|(k, _)| *k) })
    }

    /// The grant's first point for `r` (write or admin).
    pub(super) fn first_point(&self, holder: &Holder, target: &Tid, r: Role) -> Option<Key> {
        let e = *self.grant_ids.get(&(*holder, *target))?;
        self.firsts(e).into_iter().zip(LEVELS).find(|x| x.1 == r)?.0
    }

    /// Per grant with one, its first points for write and for admin.
    pub(super) fn first_points(&self) -> BTreeMap<(Holder, Tid), [Option<Key>; 2]> {
        (0..self.grants.len()).map(|e| (self.ed(e).name, self.firsts(e))).filter(|(_, p)| p.iter().any(Option::is_some)).collect()
    }

    /// The fork candidates (spec/validity.md §5.1 Trust set): the held lowerings of another holder's grant,
    /// not in `trust`, not dropped by a trusted write, that have a seed; each with whether its
    /// drops include another lowering of another holder's grant (a reach-back candidate).
    pub(super) fn candidates(&mut self, trust: &Set<WriteId>) -> Vec<(WriteId, bool)> {
        let slots: Vec<Slot> = self.ids.values().copied().collect();
        let contested = |w: &Self, s: Slot| w.contested(s);
        let back: BTreeSet<Slot> = slots.iter().filter(|&&s| contested(self, s)).filter_map(|&s| self.it(s).dropped).collect();
        let mut out = vec![];
        for s in slots {
            let it = self.it(s);
            let by_trusted = it.seeded || it.dropped.is_some_and(|d| trust.contains(&self.it(d).id));
            let id = it.id;
            // (one the walk does not apply would fail trusted, its seeds taking its grant's unnamed leaves)
            let failing = self.it(s).how.is_none() && self.presses(s);
            if contested(self, s) && !trust.contains(&id) && !by_trusted && (failing || !self.seeds_of(s).is_empty()) {
                out.push((id, back.contains(&s)));
            }
        }
        out
    }

    /// A lowering of another holder's grant (no self-removal): what may make a fork.
    fn contested(&self, s: Slot) -> bool {
        let it = self.it(s);
        it.lowering() && self.ed(it.e).name.0 != Holder::Thing(it.author)
    }

    /// The held lowerings of another holder's grant that a part of one of `commits` seeds
    /// (spec/validity.md §5.1 Seeds, read for §5.2 Held first). Cost: per part of `commits`, the
    /// held writes setting a grant it rests on ordered after it.
    pub(super) fn seeded_by(&self, commits: &BTreeSet<CommitId>) -> BTreeSet<WriteId> {
        let mut out = BTreeSet::new();
        for c in commits {
            for &j in self.commits.get(c).into_iter().flat_map(|v| v.iter()) {
                let jt = self.it(j);
                for h in jt.rests() {
                    for &(_, r) in self.ed(h).setters.range((jt.key, 0)..) {
                        if self.it(r).live && self.contested(r) && self.seeds_alone(r, j, false) {
                            out.insert(self.it(r).id);
                        }
                    }
                }
            }
        }
        out
    }

    /// The held lowerings that cannot stand beside held lowering `r` of another holder's grant
    /// (spec/validity.md §5.2): those `r`'s seeds take, those whose seeds take `r`, and those
    /// ordered before `r` lowering a hop `r` rests on. Only lowerings of a hop `r` or a part of
    /// its commit on its thing rests on can be any but the first, so the cost is `r`'s seeds
    /// and, per setter of those hops, its seeds. None where `r` is no held lowering of another
    /// holder's grant.
    pub(super) fn cannot_stand_beside(&mut self, r: &WriteId) -> Option<BTreeSet<WriteId>> {
        let &r = self.ids.get(r)?;
        if !self.contested(r) {
            return None;
        }
        let mut out: BTreeSet<Slot> = self.seeds_of(r).into_iter().filter(|&l| self.it(l).lowering()).collect();
        let rt = self.it(r).clone();
        // `r` is a seed of `l` only as, or beside, a part of its commit on its thing resting
        // on `l`'s hop
        let parts: Vec<Slot> = self.commits.get(&rt.id.0).into_iter().flat_map(|v| v.iter()).copied().filter(|&x| self.it(x).on == rt.on).collect();
        let mut hops = BTreeSet::new();
        for x in parts {
            hops.extend(self.it(x).rests());
        }
        for h in hops {
            let setters: Vec<Slot> = self.ed(h).setters.iter().map(|x| x.1).collect();
            for l in setters {
                if l == r || out.contains(&l) || !self.it(l).lowering() {
                    continue;
                }
                let before = self.it(l).key < rt.key && rt.rests_on(h);
                if before || self.seeds_of(l).contains(&r) {
                    out.insert(l);
                }
            }
        }
        out.remove(&r);
        Some(out.into_iter().map(|l| self.it(l).id).collect())
    }

    /// Held write `id` may be an open fork with some trust set (spec/validity.md §5.3): a
    /// lowering of another holder's grant with a seed, or failing were it trusted (`candidates`
    /// but for what the trust set drops).
    pub(super) fn may_fork(&mut self, id: &WriteId) -> bool {
        let Some(&s) = self.ids.get(id) else { return false };
        // failing were it trusted: not applied, or trusted and applied only once pressed
        let fails = self.it(s).how.is_none() || self.it(s).pressed;
        self.contested(s) && ((fails && self.presses(s)) || !self.seeds_of(s).is_empty())
    }

    /// Trusting held write `id` may change the walk (spec/validity.md §5.1): it has a seed, or
    /// failing it would take a self-removal it presses. One that may not reads alike trusted or
    /// not: its D is empty, and failing it takes nothing.
    pub(super) fn trust_matters(&mut self, id: &WriteId) -> bool {
        let Some(&s) = self.ids.get(id) else { return false };
        self.presses(s) || !self.seeds_of(s).is_empty()
    }

    /// The parts of `commits` that are lowerings of another holder's grant carrying a frontier:
    /// what a trust set may hold (spec/validity.md §5.1).
    pub(super) fn contested_of(&self, commits: &BTreeSet<CommitId>) -> BTreeSet<WriteId> {
        commits.iter().flat_map(|c| self.commits.get(c).into_iter().flat_map(|v| v.iter())).copied().filter(|&s| self.contested(s) && self.it(s).frontier.is_some()).map(|s| self.it(s).id).collect()
    }

    /// The seeds of held part `id` were it trusted (spec/validity.md §5.1 Seeds) that a trust set
    /// may hold: its counter-removals (§5.2 The counter-removal is a side).
    pub(super) fn seed_lowerings(&mut self, id: &WriteId) -> Vec<WriteId> {
        let Some(&r) = self.ids.get(id) else { return Vec::new() };
        self.seeds_of(r).into_iter().filter(|&j| self.contested(j) && self.it(j).frontier.is_some()).map(|j| self.it(j).id).collect()
    }

    /// The commits of the seeds of held part `id` were it trusted (spec/validity.md §5.1 Seeds).
    pub(super) fn seed_commits(&mut self, id: &WriteId) -> BTreeSet<CommitId> {
        let Some(&r) = self.ids.get(id) else { return BTreeSet::new() };
        self.seeds_of(r).into_iter().map(|j| self.it(j).id.0).collect()
    }

    /// The fork lowerings of forks `forks` (spec/validity.md §5.4): each fork, its seeds
    /// signed with authority that lower (`seeds`), and every held lowering whose path gave
    /// admin at its key that cannot stand beside it (§5.2): one whose seeds take it, or one
    /// ordered before it that lowers a hop it rests on. Only lowerings on the hops a fork rests
    /// on can take it, so a fork costs its seeds and those lowerings' seeds.
    ///
    /// Invariant: a part applying in no pass moves no exclusion, so a removed party's parts
    /// signed with no authority (charged, kept by nobody) neither make a fork nor join one.
    pub(super) fn fork_lowerings(&mut self, forks: &BTreeSet<WriteId>) -> BTreeSet<WriteId> {
        let mut out = BTreeSet::new();
        for id in forks {
            let Some(&r) = self.ids.get(id) else { continue };
            if !self.it(r).lowering() {
                continue;
            }
            out.insert(*id);
            for j in self.seeds(r, true, false) {
                if self.it(j).lowering() {
                    out.insert(self.it(j).id);
                }
            }
            let key = self.it(r).key;
            let hops: Vec<E> = self.it(r).rests().collect();
            for h in hops {
                let setters: Vec<(Key, Slot)> = self.ed(h).setters.iter().copied().collect();
                for (k, l) in setters {
                    // signed where its path gave no admin, it applies in no pass: no fork
                    if l == r || !self.it(l).lowering() || out.contains(&self.it(l).id) || !self.admin(self.it(l)) {
                        continue;
                    }
                    if k < key || self.seeds_of(l).contains(&r) {
                        out.insert(self.it(l).id);
                    }
                }
            }
        }
        out
    }

    /// Entries kept in memory: parts, grants, applied writes, events.
    pub(super) fn footprint(&self) -> u64 {
        let comps: usize = self.comps.values().map(|c| c.events.len()).sum();
        let grants: usize = self.grants.iter().map(|e| e.hist.len()).sum();
        (self.ids.len() + self.grants.len() as usize + grants + comps) as u64
    }
}

/// `n` lowers `o` in every component (spec/permissions.md §2.3 Self-removal): no role, may-grant flag or `until` above
/// it, no `floor` below it.
fn leaves(n: &Grant, o: &Grant) -> bool {
    let until = match (n.until, o.until) {
        (_, None) => true,
        (None, Some(_)) => false,
        (Some(a), Some(b)) => a <= b,
    };
    n.role <= o.role && (!flag(Some(n)) || flag(Some(o))) && until && n.floor.unwrap_or(0) >= o.floor.unwrap_or(0)
}

/// A table indexed by `u32`, reading its nil element past its end: no index panics. Persistent
/// (`imbl::Vector`, each row behind an `Arc`): a clone is a pointer copy, and a write copies one
/// path of the tree and the row written.
#[derive(Clone)]
struct Tab<V: Clone> {
    rows: imbl::Vector<Arc<V>>,
    nil: V,
}

impl<V: Clone> Tab<V> {
    fn new(nil: V) -> Tab<V> {
        Tab { rows: imbl::Vector::new(), nil }
    }
    fn len(&self) -> u32 {
        self.rows.len() as u32
    }
    fn push(&mut self, x: V) {
        self.rows.push_back(Arc::new(x));
    }
    fn iter(&self) -> impl Iterator<Item = &V> {
        self.rows.iter().map(|x| &**x)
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
