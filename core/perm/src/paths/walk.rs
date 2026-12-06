//! The walk itself (spec/permissions.md §5.1; notes/write-path.md §1, W1 to W10): one walk
//! per component of the grants. The pass state is each grant's applied writes by key, each with the
//! grant's state just after it, so the state before any key is a point query and a restart is a
//! truncation: the checkpoint at every key. The walk's events (each lowering judged, with its
//! drops) are kept in the order given; an update replays its component from the earliest key it
//! touches, keeping the events given before any pass reached that key (`Walk::run`).
//!
//! The key hop (key, signer) (spec/permissions.md §1) is a grant like any, first on every path; a
//! record holding a key gives it admin from the start as a mint admin's record grant does.
//! Components join through the grants a held part sets: a grant none sets stands at its record
//! value or none, so every commit resting on one signer's key hop shares no component for it.

use super::path::shape;
use super::{Changed, Commit, List, Part, PartKind, Status};
use crate::types::{Grant, WriteId};
use osis_base::{CommitId, Holder, Role, Tid, Ts};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound::{Excluded, Included, Unbounded};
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

/// What a value gives, or lets grant, in the pass (§5.1): none < sync < read < write < admin,
/// admin ordered by rank, a senior rank above a junior one (§1 Rank).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
struct Pow {
    role: Lvl,
    /// `u32::MAX - rank` for admin, else 0.
    senior: u32,
}

impl Pow {
    const NONE: Pow = Pow { role: None, senior: 0 };
    fn of(role: Lvl, rank: u32) -> Pow {
        if role == ADMIN { Pow { role, senior: u32::MAX - rank } } else { Pow { role, senior: 0 } }
    }
    fn admin(rank: u32) -> Pow {
        Pow::of(ADMIN, rank)
    }
    /// The least value giving `r`: admin at the most junior rank.
    fn least(r: Role) -> Pow {
        Pow::of(Some(r), u32::MAX)
    }
    fn is_admin(self) -> bool {
        self.role == ADMIN
    }
    fn rank(self) -> Option<u32> {
        self.is_admin().then(|| u32::MAX - self.senior)
    }
}

/// Admin at any rank: the least admin value.
const ANY_ADMIN: Pow = Pow { role: ADMIN, senior: 0 };
/// The two levels a cut is counted at (spec/permissions.md §5.2: write, admin).
const LEVELS: [Role; 2] = [Role::Write, Role::Admin];

/// One applied write on a grant in the settled walk, with what it found there (content reads the
/// value and the grant as restored before it).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Applied {
    pub key: Key,
    pub value: Option<Grant>,
    /// The grant's value just before it (its last change, else the record value, else none).
    pub before: Option<Grant>,
    /// An explicit write (§2): not a self-removal, a finalize or a may-grant grant.
    pub explicit: bool,
    /// What the grant as restored just before it gave (§5.1).
    pub restored: Option<Role>,
}

impl Applied {
    /// A cut below `r` (§5.2): an explicit write whose value gives below `r` at its `ts` and that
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
    restored: Pow,
    rgrant: Pow,
}

/// A part's position in the walk (§5.1 step 1): (`ts`, thing signed as, commit ID), then its
/// place in the commit's order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Key {
    pub ts: Ts,
    pub signer: Tid,
    pub commit: CommitId,
    pub part: u32,
}

impl Key {
    /// The start of `ts` (§5.2 Position): before every part at that `ts`.
    pub fn start(ts: Ts) -> Key {
        Key { ts, signer: Tid::from_bytes([0; 15]), commit: CommitId([0; 32]), part: 0 }
    }
}

/// Before every part.
const FIRST: Key = Key { ts: Ts::ZERO, signer: Tid::from_bytes([0; 15]), commit: CommitId([0; 32]), part: 0 };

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
    /// Content (§5.2): grant reads, namers, addenda and snapshots looked at by delta queries.
    pub content: u64,
    /// Addenda judged and entries read by the addenda fixpoint.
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

/// How a part applied in the pass (§5.1 step 2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum How {
    Admin,
    Flag,
    Finalize,
}

/// How the settled walk applies a grant write (§2, §5.1 step 2).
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
}

/// What a part needs of one grant it rests on (§5.1 step 3): a value there, that the grant lets
/// its holder grant the role (each grant of a may-grant grant's path), or both (a part the pass
/// has not applied: the grant as restored).
#[derive(Clone, Copy)]
enum Need {
    Role(Pow),
    Flag(Pow),
    Both(Pow, Pow),
}

impl Need {
    fn met(self, role: Pow, grants: Pow) -> bool {
        match self {
            Need::Role(r) => role >= r,
            Need::Flag(r) => grants >= r,
            Need::Both(r, g) => role >= r && grants >= g,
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

/// What a value giving `role` lets its holder grant (§5.1): its role at admin or with the flag.
fn grantable(role: Lvl, flag: bool) -> Lvl {
    if role == ADMIN || flag { role } else { None }
}

/// What a value gives at `ts`, its rank counted.
fn pow(v: Option<&Grant>, ts: Ts) -> Pow {
    v.filter(|v| v.alive_at(Some(ts))).map_or(Pow::NONE, |v| Pow::of(Some(v.role), v.rank))
}

/// What a value gives with its `until` disregarded (the grant as restored reads so).
fn raw(v: Option<&Grant>) -> Pow {
    v.map_or(Pow::NONE, |v| Pow::of(Some(v.role), v.rank))
}

/// What a value giving `p` lets its holder grant.
fn lets_pow(p: Pow, flag: bool) -> Pow {
    if p.is_admin() || flag { p } else { Pow::NONE }
}

/// `n` lowers `o` (§2 Self-removal), as values in the pass.
fn lowers_pow(n: Pow, o: Pow) -> bool {
    n <= o
}

/// A grant-class part, with what the walk holds of it.
#[derive(Clone)]
struct Item {
    key: Key,
    id: WriteId,
    ts: Ts,
    on: Tid,
    /// The grant it sets.
    e: E,
    value: Option<Grant>,
    frontier: Option<Arc<List>>,
    /// Its path's grants; none where not `well`.
    hops: Vec<E>,
    /// Its members name no thing twice, its marks are valid and its commit sets no grant twice.
    well: bool,
    /// A self-removal: its path ends at the holder of the grant it sets.
    leave: bool,
    finalize: bool,
    live: bool,
    verdict: Option<Verdict>,
    /// In D by a lowering's drops: that lowering.
    dropped: Option<Slot>,
    /// How the pass applied it, where it did.
    how: Option<How>,
    /// Applied by admin in the pass: what it needs of its path's last grant (an explicit write:
    /// admin at the most junior rank still letting it apply) and, a self-removal, of the grant it
    /// lowers (the value it lowered) (§5.1 step 3).
    need_last: Pow,
    need_own: Pow,
    /// Made by right in the walk as it stands before its key (§5.2 Re-grant).
    by_right: bool,
}

impl Item {
    /// The item of a slot not in use.
    fn nil() -> Item {
        let none = Tid::from_bytes([0; 15]);
        Item { key: FIRST, id: WriteId(CommitId([0; 32]), 0), ts: Ts::ZERO, on: none, e: E::MAX, value: None, frontier: None, hops: vec![], well: false, leave: false, finalize: false, live: false, verdict: None, dropped: None, how: None, need_last: ANY_ADMIN, need_own: ANY_ADMIN, by_right: false }
    }
    fn after(&self) -> Pow {
        pow(self.value.as_ref(), self.ts)
    }
    fn after_grant(&self) -> Pow {
        lets_pow(self.after(), flag(self.value.as_ref()))
    }
    /// A grant write giving below admin at its `ts`, no finalize (a self-removal included).
    fn lowering_shape(&self) -> bool {
        !self.finalize && !self.after().is_admin()
    }
    /// Where its commit's parts are judged: just before the commit (§5.1 step 2).
    fn pre(&self) -> Key {
        Key { part: 0, ..self.key }
    }
    /// The role of a grant write that may apply as a may-grant grant (§2): one adding a grant.
    fn flag_grant(&self) -> Lvl {
        (!self.leave && !self.finalize).then(|| self.after().role).flatten().and(self.value.map(|v| v.role))
    }
    /// The grants it rests on (§5.1): its path's, and a self-removal's own.
    fn rests(&self) -> impl Iterator<Item = E> + '_ {
        self.hops.iter().copied().chain(self.leave.then_some(self.e))
    }
}

#[derive(Clone)]
struct GrantInfo {
    name: (Holder, Tid),
    record: bool,
    /// Union-find over the grants: a root names its component.
    parent: E,
    /// The pass: its applied writes by key.
    hist: BTreeMap<Key, Entry>,
    /// The keys of its cuts below each of `LEVELS`.
    cuts: [BTreeSet<Key>; 2],
    /// The held parts setting it, and those resting on it.
    setters: BTreeSet<(Key, Slot)>,
    resting: BTreeSet<(Key, Slot)>,
}

impl GrantInfo {
    fn nil() -> GrantInfo {
        let none = Tid::from_bytes([0; 15]);
        GrantInfo { name: (Holder::Thing(none), none), record: false, parent: E::MAX, hist: BTreeMap::new(), cuts: Default::default(), setters: BTreeSet::new(), resting: BTreeSet::new() }
    }
}

/// A lowering judged: its verdict is in its item; applied, its drops.
#[derive(Clone)]
struct Event {
    key: Key,
    slot: Slot,
    drops: Vec<Slot>,
}

/// One component: its parts in key order, the events given in order, and the earliest key an
/// update touched.
#[derive(Clone, Default)]
struct Comp {
    order: BTreeMap<Key, Slot>,
    events: Vec<Event>,
    dirty: Option<Key>,
}

/// What an update changed, as first found: `Walk::changed` compares with what stands.
#[derive(Clone, Default)]
struct Journal {
    status: BTreeMap<WriteId, Option<Status>>,
    hist: BTreeMap<(E, Key), Option<Entry>>,
    finals: BTreeMap<E, Lvl>,
    firsts: BTreeMap<E, [Option<Key>; 2]>,
}

#[derive(Clone)]
pub(super) struct Walk {
    mint: BTreeMap<Tid, Holder>,
    single: bool,
    grants: Tab<GrantInfo>,
    grant_ids: BTreeMap<(Holder, Tid), E>,
    items: Tab<Item>,
    free: Vec<Slot>,
    freed: Vec<Slot>,
    ids: BTreeMap<WriteId, Slot>,
    commits: BTreeMap<CommitId, Vec<Slot>>,
    comps: BTreeMap<E, Comp>,
    journal: Journal,
    pub counts: Counts,
}

impl Walk {
    /// `single`: every grant in one component (a test mode: the walk by components must read
    /// exactly as it).
    pub(super) fn new(records: &BTreeMap<Tid, Holder>, single: bool) -> Walk {
        let mut w = Walk {
            mint: records.clone(),
            single,
            grants: Tab::new(GrantInfo::nil()),
            grant_ids: BTreeMap::new(),
            items: Tab::new(Item::nil()),
            free: vec![],
            freed: vec![],
            ids: BTreeMap::new(),
            commits: BTreeMap::new(),
            comps: BTreeMap::new(),
            journal: Journal::default(),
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
        let e = self.grants.len();
        self.grants.push(GrantInfo { name, record: self.mint.get(&name.1) == Some(&name.0), parent: e, ..GrantInfo::nil() });
        self.grant_ids.insert(name, e);
        if self.single && e > 0 {
            self.union(0, e);
        }
        e
    }

    /// A record that came: `t`'s record holder (its mint admin, or the key it holds), its record
    /// grant in force from the start. A held part
    /// whose shape read `t`'s record chain without it is the caller's to give again.
    pub(super) fn add_record(&mut self, t: Tid, admin: Holder) {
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

    /// The held commits with a grant-class part resting on (holder, target) (§5.1 Rests on).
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
        let (big, small) = if len(self.comps.get(&a)) >= len(self.comps.get(&b)) { (a, b) } else { (b, a) };
        self.grants[small].parent = big;
        if let Some(s) = self.comps.remove(&small) {
            self.counts.merged += (s.order.len() + s.events.len()) as u64;
            let c = self.comps.entry(big).or_default();
            c.order.extend(s.order);
            c.events.extend(s.events);
            c.dirty = [c.dirty, s.dirty].into_iter().flatten().min();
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

    /// A commit's grant-class parts as items, in the commit's order (§5.1 step 1): the parts on no
    /// hop of a path the commit states, then those on one; in each by thing, then holder.
    fn compile(&mut self, c: &Commit) -> Vec<Item> {
        let mut own: BTreeSet<(Holder, Tid)> = BTreeSet::new();
        let mut sets: BTreeSet<(Holder, Tid)> = BTreeSet::new();
        let mut twice = false;
        for p in c.parts.iter().filter(|p| !matches!(p.kind, PartKind::None)) {
            own.extend(shape(&self.mint, c.key, c.signer, &p.path, p.direct, p.on, None, true).hops);
            if let PartKind::Grant(w) = &p.kind {
                twice |= !sets.insert((w.holder, p.on));
            }
        }
        let mut parts: Vec<(bool, Tid, Holder, u32)> = vec![];
        for (n, p) in c.parts.iter().enumerate() {
            if let PartKind::Grant(w) = &p.kind {
                parts.push((own.contains(&(w.holder, p.on)), p.on, w.holder, n as u32));
            }
        }
        parts.sort();
        let mut out = vec![];
        for (place, (_, on, holder, n)) in parts.into_iter().enumerate() {
            let Some(Part { path, direct, kind: PartKind::Grant(w), .. }) = c.parts.get(n as usize) else { continue };
            let sh = shape(&self.mint, c.key, c.signer, path, *direct, on, Some(holder), true);
            let well = sh.well && !twice;
            let hops = if well { sh.hops.iter().map(|&h| self.intern(h)).collect() } else { vec![] };
            out.push(Item {
                key: Key { ts: c.ts, signer: c.signer, commit: c.id, part: place as u32 },
                id: WriteId(c.id, n),
                ts: c.ts,
                on,
                e: self.intern((holder, on)),
                value: w.value,
                frontier: w.frontier.clone(),
                hops,
                well,
                leave: sh.leave,
                // a removal of another holder's grant carrying no frontier, no self-removal (§2)
                finalize: w.value.is_none() && w.frontier.is_none() && !sh.leave && holder != Holder::Thing(c.signer),
                live: true,
                verdict: None,
                dropped: None,
                how: None,
                need_last: ANY_ADMIN,
                need_own: ANY_ADMIN,
                by_right: false,
            });
        }
        out
    }

    /// Takes in commits not held: their parts join their components, each dirty from its key.
    pub(super) fn take(&mut self, commits: &[Commit]) {
        for c in commits {
            let mut slots = vec![];
            let mut by_thing: BTreeMap<Tid, E> = BTreeMap::new();
            for it in self.compile(c) {
                let s = match self.free.pop() {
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
            self.commits.insert(c.id, slots);
        }
    }

    /// Forgets held commits: their parts leave their components, each dirty from its key.
    pub(super) fn forget(&mut self, commits: &[CommitId]) {
        for c in commits {
            for s in self.commits.remove(c).unwrap_or_default() {
                let it = self.it(s).clone();
                self.note(s);
                self.ids.remove(&it.id);
                self.unapply(s);
                self.note_first(it.e);
                self.grants[it.e].setters.remove(&(it.key, s));
                for h in it.rests() {
                    self.grants[h].resting.remove(&(it.key, s));
                }
                let root = self.find(it.e);
                let c = self.comps.entry(root).or_default();
                c.order.remove(&it.key);
                self.touch(it.e, it.key);
                let dead = &mut self.items[s];
                dead.live = false;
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
        self.free.append(&mut self.freed);
    }

    // ---- the journal ----

    fn note(&mut self, s: Slot) {
        let id = self.it(s).id;
        if !self.journal.status.contains_key(&id) {
            let st = self.status_of(s);
            self.journal.status.insert(id, st);
        }
    }

    fn note_grant(&mut self, e: E, k: Key) {
        let fin = self.final_pair(e).0;
        self.journal.finals.entry(e).or_insert(fin);
        let old = self.ed(e).hist.get(&k).copied();
        self.journal.hist.entry((e, k)).or_insert(old);
    }

    /// Before a part setting `e` is made by right otherwise, or goes.
    fn note_first(&mut self, e: E) {
        if !self.journal.firsts.contains_key(&e) {
            let was = self.firsts(e);
            self.journal.firsts.insert(e, was);
        }
    }

    /// Takes part `s` out of the pass.
    fn unapply(&mut self, s: Slot) {
        let (e, k) = (self.it(s).e, self.it(s).key);
        if self.it(s).how.is_some() {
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
            self.unapply(s);
        }
    }

    /// What the update since `begin` changed.
    pub(super) fn changed(&mut self) -> Changed {
        let j = std::mem::take(&mut self.journal);
        let mut ch = Changed::default();
        for (id, was) in j.status {
            let now = self.ids.get(&id).and_then(|&s| self.status_of(s));
            if now.is_some() && was != now {
                ch.parts.insert(id);
                if matches!(was, Some(Status::Applied | Status::MayGrant)) {
                    ch.was_applied.insert(id);
                }
            }
        }
        for ((e, k), was) in j.hist {
            let now = self.ed(e).hist.get(&k).copied();
            let name = self.ed(e).name;
            if was.map(|x| x.a.value) != now.map(|x| x.a.value) {
                let at = ch.grants.entry(name).or_insert(k);
                *at = (*at).min(k);
            }
            if LEVELS.iter().any(|&r| was.is_some_and(|x| x.a.cuts(r)) != now.is_some_and(|x| x.a.cuts(r))) {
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

    /// Settles every component an update touched.
    pub(super) fn settle(&mut self) {
        let dirty: Vec<E> = self.comps.iter().filter(|(_, c)| c.dirty.is_some()).map(|(&e, _)| e).collect();
        for c in dirty {
            self.run(c);
        }
    }

    // ---- the pass ----

    /// The grant `e` just before `k`: its value (`None`: never set), and the grant as restored, in
    /// what it gives and lets grant.
    fn state(&self, e: E, k: Key) -> (Option<Option<Grant>>, Pow, Pow) {
        let ed = self.ed(e);
        match ed.hist.range(..k).next_back() {
            Some((_, en)) => (Some(en.a.value), en.restored, en.rgrant),
            None if ed.record => (Some(Some(Grant::admin(0))), Pow::admin(0), Pow::admin(0)),
            None => (None, Pow::NONE, Pow::NONE),
        }
    }

    fn value(&self, e: E, k: Key) -> Option<Grant> {
        self.state(e, k).0.flatten()
    }

    /// What `e` gives just before `k`, read at `ts`.
    fn at(&self, e: E, k: Key, ts: Ts) -> Pow {
        pow(self.value(e, k).as_ref(), ts)
    }

    /// What `e` lets its holder grant just before `k`, read at `ts`.
    fn lets(&self, e: E, k: Key, ts: Ts) -> Pow {
        let v = self.value(e, k);
        lets_pow(pow(v.as_ref(), ts), flag(v.as_ref()))
    }

    /// `r`'s list names `j`: its leaf of `j`'s thing lists `j`'s commit.
    fn listed(&self, r: Slot, j: Slot) -> bool {
        let jt = self.it(j);
        self.it(r).frontier.as_ref().is_some_and(|f| f.names(&jt.id.0, &jt.on))
    }

    /// What `j` needs of grant `e` it rests on (§5.1 step 3), as the pass applied it: an explicit
    /// write admin at the most junior rank still letting it apply on its path's last grant, else
    /// admin; a self-removal the value it lowered on the grant it lowers; a may-grant grant its
    /// role as what the grant lets grant; a finalize write. Not applied: the grant as restored.
    fn need(&self, j: Slot, e: E, restored: Pow, rgrant: Pow) -> Need {
        let jt = self.it(j);
        match jt.how {
            None => Need::Both(restored, rgrant),
            Some(How::Flag) => Need::Flag(jt.flag_grant().map_or(Pow::NONE, Pow::least)),
            Some(How::Finalize) => Need::Role(Pow::least(Role::Write)),
            Some(How::Admin) if jt.leave && jt.e == e => Need::Role(jt.need_own),
            Some(How::Admin) if !jt.leave && jt.hops.last() == Some(&e) => Need::Role(jt.need_last),
            Some(How::Admin) => Need::Role(ANY_ADMIN),
        }
    }

    /// Whether `it`'s path gives admin just before its commit.
    fn admin(&self, it: &Item) -> bool {
        it.hops.iter().all(|&h| self.at(h, it.pre(), it.ts).is_admin())
    }

    /// `it`'s rank (§1 Rank): its path's last grant's, where its path gives admin just before its
    /// commit.
    fn rank_of(&self, it: &Item) -> Option<u32> {
        if !self.admin(it) {
            return None;
        }
        self.at(*it.hops.last()?, it.pre(), it.ts).rank()
    }

    /// §2 Rank for an explicit write were its grant's value `old` just before its commit: its rank
    /// outranks the grant's, and an admin value it writes is at its rank or junior.
    fn ranked(&self, it: &Item, old: Option<&Grant>) -> bool {
        let Some(ar) = self.rank_of(it) else { return false };
        pow(old, it.ts).rank().is_none_or(|hr| ar < hr) && it.value.and_then(|v| v.admin_rank()).is_none_or(|r| r >= ar)
    }

    /// Whether `it` outranks the holder of the grant it writes, just before its commit (a holder
    /// below admin has no rank; a part whose path gives no admin outranks no admin) (§5.1 step 2,
    /// an applied verdict).
    fn outranks_holder(&self, it: &Item) -> bool {
        let ar = self.rank_of(it);
        self.at(it.e, it.pre(), it.ts).rank().is_none_or(|hr| ar.is_some_and(|a| a < hr))
    }

    /// `it`'s reach (§5.1 step 3): admin one rank junior to its own; none where it has no rank.
    fn reach(&self, it: &Item) -> Option<Pow> {
        self.rank_of(it).map(|ar| Pow::admin(ar.saturating_add(1)))
    }

    /// Whether `it`'s path gives may-grant at its role just before its commit (§2): every hop,
    /// the key hop among them, lets its holder grant the role. Invariant: a hop that gives the
    /// role but neither admin nor the flag gives no may-grant through it, wherever it sits on the
    /// path.
    fn may_grant(&self, it: &Item) -> bool {
        let Some(r) = it.flag_grant() else { return false };
        !it.hops.is_empty() && it.hops.iter().all(|&h| self.lets(h, it.pre(), it.ts) >= Pow::least(r))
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
            for s in ev.drops.into_iter().chain([ev.slot]) {
                if !self.it(s).live {
                    continue;
                }
                self.note(s);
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
            }
            // the pass ends once a commit whose lowerings dropped has taken effect; the next
            // goes on from the earliest drop
            let Some(first) = cdrops.iter().map(|&s| self.it(s).key).min() else { return };
            self.counts.restarts += 1;
            self.truncate(c, first);
            at = first;
        }
    }

    /// Takes part `s` in the pass (§5.1 steps 2 and 3).
    fn step(&mut self, c: E, s: Slot, cdrops: &mut Vec<Slot>) {
        self.counts.steps += 1;
        crate::count::walked(1);
        let it = self.it(s).clone();
        let (old, stored, stored_grant) = self.state(it.e, it.key);
        let old = old.flatten();
        let admin = it.well && self.admin(&it);
        let by_admin = admin && (it.leave || self.ranked(&it, old.as_ref()));
        let by_right = it.well && !it.leave && !it.finalize && if admin { by_admin } else { self.may_grant(&it) };
        if by_right != it.by_right {
            self.note_first(it.e);
            self.items[s].by_right = by_right;
        }
        if it.dropped.is_some() {
            return;
        }
        let cur = pow(old.as_ref(), it.ts);
        let cur_grant = lets_pow(cur, flag(old.as_ref()));
        let (restored, rgrant) = (stored.max(cur), stored_grant.max(cur_grant));
        let (after, after_grant) = (it.after(), it.after_grant());
        let would_raise = after > restored || after_grant > rgrant;
        let how = match it.verdict {
            Some(Verdict::Void) => return,
            // applied for good where it lowers, but never on a holder outranking it; where it
            // would raise the grant as restored it applies only as any write does
            Some(Verdict::Applied) => {
                if !(by_admin || !would_raise && self.outranks_holder(&it)) {
                    return;
                }
                How::Admin
            }
            None if !it.well => return,
            None if it.finalize => {
                // it ends a grant past its `until`, by a writer holding at least the grant's role
                let Some(g) = old.filter(|g| g.until.is_some() && !g.alive_at(Some(it.ts))) else { return };
                if it.hops.iter().any(|&h| self.at(h, it.pre(), it.ts) < Pow::least(g.role.max(Role::Write))) {
                    return;
                }
                How::Finalize
            }
            None if admin => {
                if !by_admin {
                    return;
                }
                How::Admin
            }
            None => {
                if cur.role.is_some() || !self.may_grant(&it) {
                    return;
                }
                How::Flag
            }
        };
        // a self-removal only lowers (§2)
        if it.leave && it.value.is_some_and(|n| !old.is_some_and(|o| leaves(&n, &o))) {
            return;
        }
        let explicit = how == How::Admin && !it.leave;
        let mut drops = vec![];
        if it.verdict.is_none() && explicit && (restored > after || rgrant > after_grant) {
            let q = self.audit(s, restored, rgrant);
            let gone: BTreeSet<Slot> = q.iter().chain(cdrops.iter()).copied().collect();
            let kept = self.keeps(s, &gone);
            self.note(s);
            self.items[s].verdict = Some(if kept { Verdict::Applied } else { Verdict::Void });
            if kept {
                drops = q;
            }
            if let Some(comp) = self.comps.get_mut(&c) {
                comp.events.push(Event { key: it.key, slot: s, drops: drops.clone() });
            }
            if !kept {
                return;
            }
        }
        // the grant as restored reads each value with its `until` disregarded; an explicit write
        // restores it only within its reach, what it could not judge left for a senior's lowering
        let raw_v = raw(it.value.as_ref());
        let raw_grant = lets_pow(raw_v, flag(it.value.as_ref()));
        let (new, new_grant) = match how {
            How::Admin if explicit => {
                if self.reach(&it).is_none_or(|r| restored <= r) {
                    (raw_v, raw_grant)
                } else {
                    (restored, rgrant)
                }
            }
            How::Flag => (stored.max(raw_v), stored_grant.max(raw_grant)),
            _ => (stored, stored_grant),
        };
        if how == How::Admin {
            // what it needs, should a later lowering judge it (§5.1 step 3)
            let mut nr = u32::MAX;
            if let Some(hr) = cur.rank() {
                nr = nr.min(hr.saturating_sub(1));
            }
            if let Some(r) = it.value.and_then(|v| v.admin_rank()) {
                nr = nr.min(r);
            }
            let x = &mut self.items[s];
            x.need_last = Pow::admin(nr);
            x.need_own = cur;
        }
        let a = Applied { key: it.key, value: it.value, before: old, explicit, restored: restored.role };
        self.apply(s, how, Entry { a, slot: s, restored: new, rgrant: new_grant });
        for j in drops {
            self.note(j);
            self.items[j].dropped = Some(s);
            cdrops.push(j);
        }
    }

    /// The drops of lowering `l`, taking its grant down from `restored` and `rgrant` (§5.1 step
    /// 3): the held parts of other commits ordered before it, resting on its grant, not in D, not
    /// void, not named, whose need there the grant as restored, read within `l`'s reach, met and
    /// its value does not; and with each the other parts of its commit on its thing.
    fn audit(&mut self, l: Slot, restored: Pow, rgrant: Pow) -> Vec<Slot> {
        let lt = self.it(l).clone();
        // no list puts in question what its author could not have touched
        let (rv, rg) = match self.reach(&lt) {
            Some(r) => (restored.min(r), rgrant.min(r)),
            None => (restored, rgrant),
        };
        let before: Vec<Slot> = self.ed(lt.e).resting.range(..(lt.key, 0)).map(|x| x.1).collect();
        self.counts.audited += before.len() as u64;
        let droppable = |w: &Walk, j: Slot| {
            let jt = w.it(j);
            jt.dropped.is_none() && jt.verdict != Some(Verdict::Void) && jt.id.0 != lt.id.0
        };
        let alone: Vec<Slot> = before
            .into_iter()
            .filter(|&j| {
                let n = self.need(j, lt.e, restored, rgrant);
                droppable(self, j) && !self.listed(l, j) && n.met(rv, rg) && !n.met(lt.after(), lt.after_grant())
            })
            .collect();
        let mut q: BTreeSet<Slot> = alone.iter().copied().collect();
        for j in alone {
            let jt = self.it(j);
            q.extend(self.commits.get(&jt.id.0).into_iter().flatten().copied().filter(|&x| self.it(x).on == jt.on && droppable(self, x)));
        }
        q.into_iter().collect()
    }

    /// Whether lowering `l` keeps its authority once `gone` is dropped (§5.1 step 4): every grant
    /// of its path keeps a value giving admin, and its rank still holds against the value the
    /// grant it writes keeps, each value read back along the parts the pass applied on that
    /// grant, latest first, passing over `gone` and grants that do not keep in turn. Each part's
    /// own check is made once.
    fn keeps(&mut self, l: Slot, gone: &BTreeSet<Slot>) -> bool {
        let mut memo: BTreeMap<Slot, bool> = BTreeMap::new();
        let mut stack: Vec<Slot> = vec![l];
        while let Some(&w) = stack.last() {
            match self.keeps_one(w, gone, &memo) {
                Ok(k) => {
                    memo.insert(w, k);
                    stack.pop();
                }
                Err(j) => stack.push(j),
            }
        }
        memo.get(&l).copied().unwrap_or(false)
    }

    /// `keeps` of `w`, or the first part whose own check it reads and `memo` lacks.
    fn keeps_one(&mut self, w: Slot, gone: &BTreeSet<Slot>, memo: &BTreeMap<Slot, bool>) -> Result<bool, Slot> {
        let it = self.it(w).clone();
        let mut last = None;
        for &e in &it.hops {
            let v = self.kept(e, it.key, it.ts, gone, memo)?;
            if !v.is_admin() {
                return Ok(false);
            }
            last = v.rank();
        }
        if it.leave || it.finalize {
            return Ok(true);
        }
        let Some(ar) = last else { return Ok(true) };
        let held = self.kept(it.e, it.key, it.ts, gone, memo)?;
        Ok(held.rank().is_none_or(|hr| ar < hr) && it.value.and_then(|v| v.admin_rank()).is_none_or(|r| r >= ar))
    }

    /// The value grant `e` keeps before `k`, read at `ts` (§5.1 step 4), or the first part whose
    /// own check it reads and `memo` lacks.
    fn kept(&mut self, e: E, k: Key, ts: Ts, gone: &BTreeSet<Slot>, memo: &BTreeMap<Slot, bool>) -> Result<Pow, Slot> {
        // the self-removals met on the way down, latest first
        let mut leaves: Vec<Pow> = vec![];
        let mut upper = Excluded(k);
        let found = loop {
            let Some((key, en)) = self.ed(e).hist.range((Unbounded, upper)).next_back().map(|(k, en)| (*k, *en)) else {
                break if self.ed(e).record { Pow::admin(0) } else { Pow::NONE };
            };
            self.counts.setters += 1;
            upper = Excluded(key);
            if gone.contains(&en.slot) || memo.get(&en.slot) == Some(&false) {
                continue;
            }
            let v = pow(en.a.value.as_ref(), ts);
            let jt = self.it(en.slot);
            if jt.leave {
                leaves.push(v);
                continue;
            }
            if jt.lowering_shape() || jt.verdict == Some(Verdict::Applied) || memo.get(&en.slot) == Some(&true) {
                break v;
            }
            return Err(en.slot);
        };
        // a self-removal stands where it lowers what it found
        Ok(leaves.into_iter().rev().fold(found, |below, v| if lowers_pow(v, below) { v } else { below }))
    }

    // ---- readings ----

    fn status_of(&self, s: Slot) -> Option<Status> {
        let it = self.it(s);
        Some(match it.how {
            _ if !it.live => return None,
            Some(How::Flag) => Status::MayGrant,
            Some(_) => Status::Applied,
            None if it.dropped.is_some() => Status::Dropped,
            None if it.verdict == Some(Verdict::Void) => Status::Void,
            None => Status::Unapplied,
        })
    }

    pub(super) fn status(&self, id: &WriteId) -> Option<Status> {
        self.ids.get(id).and_then(|&s| self.status_of(s))
    }

    pub(super) fn statuses(&self) -> BTreeMap<WriteId, Status> {
        self.ids.iter().filter_map(|(&id, &s)| Some((id, self.status_of(s)?))).collect()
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

    pub(super) fn writes(&self, holder: &Holder, target: &Tid) -> Vec<Applied> {
        self.entries(holder, target).map(|en| en.a).collect()
    }

    /// Every grant with an applied write, and every record grant, with its history.
    pub(super) fn histories(&self) -> BTreeMap<(Holder, Tid), History> {
        self.grants.iter().filter(|e| e.record || !e.hist.is_empty()).map(|e| (e.name, e.hist.values().map(|en| (en.a.key, en.a.value)).collect())).collect()
    }

    pub(super) fn value_before(&self, holder: &Holder, target: &Tid, key: &Key) -> Option<Grant> {
        self.grant_ids.get(&(*holder, *target)).and_then(|&e| self.value(e, *key))
    }

    pub(super) fn role_before(&self, holder: &Holder, target: &Tid, key: &Key) -> Lvl {
        alive(self.value_before(holder, target, key).as_ref(), key.ts)
    }

    fn cuts(&self, holder: &Holder, target: &Tid, r: Role) -> Option<&BTreeSet<Key>> {
        self.grant(holder, target).and_then(|e| e.cuts.get(LEVELS.iter().position(|&l| l == r)?))
    }

    /// The key of the last cut of the grant below `r` (write or admin).
    pub(super) fn last_cut(&self, holder: &Holder, target: &Tid, r: Role) -> Option<Key> {
        self.cuts(holder, target, r)?.last().copied()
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
    /// as the settled walk has it (§5.1 step 2; a lowering's judging is not run: a dropped or void
    /// part applies nowhere).
    pub(super) fn would_apply(&self, id: &WriteId, old: Option<Grant>) -> bool {
        let Some(it) = self.ids.get(id).map(|&s| self.it(s)) else { return false };
        if !it.live || !it.well || it.dropped.is_some() || it.verdict == Some(Verdict::Void) {
            return false;
        }
        let by = if it.finalize {
            old.filter(|g| g.until.is_some() && !g.alive_at(Some(it.ts))).is_some_and(|g| it.hops.iter().all(|&h| self.at(h, it.pre(), it.ts) >= Pow::least(g.role.max(Role::Write))))
        } else if self.admin(it) {
            it.leave || self.ranked(it, old.as_ref())
        } else {
            alive(old.as_ref(), it.ts).is_none() && self.may_grant(it)
        };
        by && !(it.leave && it.value.is_some_and(|n| !old.is_some_and(|o| leaves(&n, &o))))
    }

    /// The lowering whose drops hold part `id` (`None`: not dropped).
    pub(super) fn dropped_by(&self, id: &WriteId) -> Option<WriteId> {
        let it = self.it(*self.ids.get(id)?);
        it.dropped.filter(|_| it.live).map(|d| self.it(d).id)
    }

    /// How the settled walk applies part `id` (`None`: held, not applied; not held).
    pub(super) fn way(&self, id: &WriteId) -> Option<Way> {
        let it = self.it(*self.ids.get(id)?);
        Some(match it.how? {
            How::Admin if it.leave => Way::Leave,
            How::Admin => Way::Explicit,
            How::Flag => Way::MayGrant,
            How::Finalize => Way::Finalize,
        })
    }

    /// The grant as restored after every applied write (§5.1): what it gives and lets grant.
    pub(super) fn restored(&self, holder: &Holder, target: &Tid) -> (Lvl, Lvl) {
        let Some(ed) = self.grant(holder, target) else { return (None, None) };
        match ed.hist.values().next_back() {
            Some(en) => (en.restored.role, en.rgrant.role),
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
        self.commits.get(commit).into_iter().flatten().map(|&s| self.it(s).id).collect()
    }

    /// What `e` gives and lets grant in the end, every `until` counted removed.
    fn final_pair(&self, e: E) -> (Lvl, Lvl) {
        let ed = self.ed(e);
        let last = ed.hist.values().next_back().map_or(ed.record.then(|| Grant::new(Role::Admin)), |en| en.a.value);
        let v = last.filter(|v| v.until.is_none());
        (v.map(|v| v.role), grantable(v.map(|v| v.role), flag(v.as_ref())))
    }

    /// The final role of each grant the settled walk set (and each record grant), and what it lets
    /// grant.
    pub(super) fn finals(&self) -> BTreeMap<(Holder, Tid), (Lvl, Lvl)> {
        (0..self.grants.len()).filter(|&e| self.ed(e).record || !self.ed(e).hist.is_empty()).map(|e| (self.ed(e).name, self.final_pair(e))).collect()
    }

    pub(super) fn final_of(&self, holder: &Holder, target: &Tid) -> Lvl {
        self.grant_ids.get(&(*holder, *target)).and_then(|&e| self.final_pair(e).0)
    }

    /// The grant `e`'s first points for write and admin (§5.2 Re-grant): the key of the first held part
    /// setting it at the role or above (`until` disregarded) made by right; a record grant's is
    /// the start.
    fn firsts(&self, e: E) -> [Option<Key>; 2] {
        let ed = self.ed(e);
        LEVELS.map(|r| if ed.record { Some(FIRST) } else { ed.setters.iter().map(|&(_, s)| self.it(s)).find(|it| it.by_right && it.value.is_some_and(|v| v.role >= r)).map(|it| it.key) })
    }

    /// The grant's first point for `r` (write or admin).
    pub(super) fn first_by_right(&self, holder: &Holder, target: &Tid, r: Role) -> Option<Key> {
        let e = *self.grant_ids.get(&(*holder, *target))?;
        self.firsts(e).into_iter().zip(LEVELS).find(|x| x.1 == r)?.0
    }

    /// Per grant with one, its first points for write and for admin.
    pub(super) fn first_points(&self) -> BTreeMap<(Holder, Tid), [Option<Key>; 2]> {
        (0..self.grants.len()).map(|e| (self.ed(e).name, self.firsts(e))).filter(|(_, p)| p.iter().any(Option::is_some)).collect()
    }

    /// Entries kept in memory: parts, grants, applied writes, events.
    pub(super) fn footprint(&self) -> u64 {
        let comps: usize = self.comps.values().map(|c| c.events.len()).sum();
        let grants: usize = self.grants.iter().map(|e| e.hist.len()).sum();
        (self.ids.len() + self.grants.len() as usize + grants + comps) as u64
    }
}

/// `n` lowers `o` in every component (§2 Self-removal): no role, rank, may-grant flag or `until`
/// above it, no `floor` below it.
fn leaves(n: &Grant, o: &Grant) -> bool {
    crate::types::lowers(Some(n), Some(o))
}

/// A table indexed by `u32`, reading its nil element past its end: no index panics.
#[derive(Clone)]
struct Tab<V> {
    rows: Vec<V>,
    nil: V,
}

impl<V> Tab<V> {
    fn new(nil: V) -> Tab<V> {
        Tab { rows: vec![], nil }
    }
    fn len(&self) -> u32 {
        self.rows.len() as u32
    }
    fn push(&mut self, x: V) {
        self.rows.push(x);
    }
    fn iter(&self) -> std::slice::Iter<'_, V> {
        self.rows.iter()
    }
}

impl<V> std::ops::Index<u32> for Tab<V> {
    type Output = V;
    fn index(&self, i: u32) -> &V {
        self.rows.get(i as usize).unwrap_or(&self.nil)
    }
}

impl<V> std::ops::IndexMut<u32> for Tab<V> {
    fn index_mut(&mut self, i: u32) -> &mut V {
        self.rows.get_mut(i as usize).unwrap_or(&mut self.nil)
    }
}
