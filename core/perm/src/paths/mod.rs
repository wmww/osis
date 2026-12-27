//! Roles and content along stated paths (notes/perm-paths.md; spec/permissions.md §1, §2, spec/validity.md §1,
//! §2, §5): every grant-class part is judged by its reasons (`judge`), under a set of trusted takings; a delta is
//! judged along its path by a point query on that (`look`, `content`), and a purge request's right as a delta of it
//! needing each role (spec/history.md §2 Holding a role). Which deltas a request names is the engine's.
//!
//! The input is plain structs, independent of the header's types.

mod content;
mod could;
mod judge;
mod look;
mod parts;
pub(crate) mod path;

use crate::types::{Frontier, Grant, WriteId};
use judge::Reading;
pub use judge::Verdict;
use look::Look;
use osis_base::flat::Set;
use osis_base::{Actor, Ak, CommitId, KeyActorId, Role, Tid, Time, Ts};
use parts::{giving, slot, taking, Act, Item, Parts, E, END, FIRST};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

pub use content::{Fact, FactClass, MemStore, Pair, Store};
pub use look::{Side, Values};
pub use parts::Key;
pub use path::Mint;

/// The grants a part signed by `key` as `author` on `on` along `path` (hops `direct` marked) rests
/// on, its key hop first, as they are read here (spec/permissions.md §1.4 Hops); `actor` for an
/// grant write, `grant_class` for a grant-class part. None where its path is not well formed, and
/// none for a key lowering its own grant. `mint` holds each known record's actor: its mint
/// admin, or the key it holds.
#[allow(clippy::too_many_arguments)]
pub fn hops(mint: &(impl Mint + ?Sized), key: KeyActorId, author: Tid, path: &[Tid], direct: osis_base::format::PathMarks, on: Tid, actor: Option<Actor>, grant_class: bool) -> Vec<(Actor, Tid)> {
    path::shape(mint, key, author, path, direct, on, actor, grant_class).hops
}

/// A held commit's parts.
#[derive(Clone, Debug)]
pub struct Commit {
    pub id: CommitId,
    pub ts: Ts,
    /// The thing it is signed as.
    pub author: Tid,
    /// The key that signed it: its key hop is (key, author) (spec/permissions.md §1.2).
    pub key: KeyActorId,
    /// In the header's order: a part's index here is its `WriteId` index.
    pub parts: Vec<Part>,
}

/// One part: what it writes on `on`, along the path the commit states for `on`.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub on: Tid,
    /// [A1..Ak]: the things between the author and `on` (spec/permissions.md §1.4 Path).
    pub path: Vec<Tid>,
    /// The hops its path marks direct (spec/permissions.md §1.4 Path, Direct mark): bit j for the hop joining
    /// members j and j + 1 of [S, A1..Ak, on].
    pub direct: osis_base::format::PathMarks,
    pub kind: PartKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PartKind {
    Grant(GrantWrite),
    /// Any other delta, judged as content (spec/validity.md §2).
    Delta(Delta),
    /// An un-making of its thing (an `actor.0` part writing false): a closing part
    /// (spec/permissions.md §1.5 Close), as a destruction's delta is (`PartKind::closes`).
    Close,
    /// A part nothing is read of, keeping its place among the commit's parts (the caller's
    /// numbering): one judged elsewhere, or whose path is not known.
    None,
}

impl PartKind {
    /// A making of its thing (spec/permissions.md §1.5 Making and close): a role part writing its `actor.0` true.
    pub fn makes(&self) -> bool {
        matches!(self, PartKind::Delta(Delta { class: DeltaClass::RoleClass, aspect, .. }) if aspect.as_str() == "actor.0")
    }
    /// A closing part (spec/permissions.md §1.5 Close): an un-making, or a request on `created.0`.
    pub fn closes(&self) -> bool {
        matches!(self, PartKind::Close | PartKind::Delta(Delta { class: DeltaClass::Purge { destroy: true }, .. }))
    }
}

/// A write on `actor`'s grant (a thing's or a key's): a `roles.0` write.
#[derive(Clone, Debug, PartialEq)]
pub struct GrantWrite {
    pub actor: Actor,
    /// `None`: a removal.
    pub value: Option<Grant>,
    /// Its list, naming commits whole (spec/validity.md §1.1 Terms). A removal of another
    /// actor's grant with none that is no self-removal is a finalize.
    pub frontier: Option<Frontier>,
}

/// A delta judged as content (spec/validity.md §2).
#[derive(Clone, Debug, PartialEq)]
pub struct Delta {
    pub aspect: Ak,
    /// The role its aspect needs: write; admin for an admin-only aspect, `keys.0`,
    /// `secrets.0` and a snapshot carrying one (spec/validity.md §2.6, Snapshot).
    pub needs: Role,
    /// Its purge author: an index into its members [author, A1..Ak, the thing] (spec/history.md
    /// §2 Purge author); past them, bad input.
    pub purge_author: u32,
    pub class: DeltaClass,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DeltaClass {
    /// A content commit's delta.
    Plain,
    /// A role part judged like content (`secrets.0`, `keys.0`, `actor.0`, spec/validity.md §1.1).
    RoleClass,
    /// A snapshot's delta, carrying copies of these commits' writes on its thing and
    /// aspect; a list naming the snapshot names them (spec/validity.md §2.6 Copies). `own`: marked
    /// as its author's own cover (spec/validity.md §2.6 Own cover).
    Snapshot { carries: Frontier, own: bool },
    /// The `addenda.0` entries its delta creates (spec/validity.md §2.3 Addenda), each an addendum: per
    /// removal its key names, the list its value holds.
    Addendum { entries: BTreeMap<CommitId, Frontier> },
    /// A purge request on this part's thing (spec/history.md §8 Purge): an edit, judged as a delta
    /// along its path for its right. `destroy`: a request on `created.0`, a closing part
    /// (spec/history.md §11 Destruction).
    Purge { destroy: bool },
}

/// The right a purge request holds (spec/history.md §2 Holding a role): admin, and write, each judged as a
/// delta of it needing that role (a later cut below write that its list leaves out takes write
/// alone where a cut below admin listing it keeps admin). A destruction holds admin alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Right {
    pub admin: bool,
    pub write: bool,
}

/// A delta's verdict (spec/validity.md §2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Content {
    Valid,
    /// Not valid, but shown by a valid snapshot's copy (spec/validity.md §2.6 Copies).
    Copied,
    Invalid,
}

/// The forks a node lists (spec/validity.md §5.2), each its takings: those open, and those its trust settled.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Forks {
    pub open: Vec<BTreeSet<WriteId>>,
    pub settled: Vec<BTreeSet<WriteId>>,
}

/// What an update changed in the node's own reading. A delta's verdict can change only where: it is in `parts` (new), a
/// grant of its path is in `grants` at a key before its position, in `cuts` at a key at or after it, or in
/// `regrant`, its commit is in `named`, or an addendum so reached names it; and between `Content::Copied` and
/// `Content::Invalid` alone where its commit is in `carried`. A request's right changes only there too.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changed {
    /// The new parts, and the grant-class parts that came to apply or no more.
    pub parts: BTreeSet<WriteId>,
    /// Per grant (actor, target), the earliest key from which what it gives may have changed.
    pub grants: BTreeMap<(Actor, Tid), Key>,
    /// Per grant, the latest key of a lowering that came or went, or before which what it gives may have changed
    /// (whether it took down a re-grant, spec/validity.md §2.1).
    pub cuts: BTreeMap<(Actor, Tid), Key>,
    /// Grants whose role in the end or first point (spec/validity.md §2.5 Re-grant) changed.
    pub regrant: BTreeSet<(Actor, Tid)>,
    /// Commits whose namers changed: listed by a list or an addendum that went or was read
    /// further, carried by a snapshot a held list names that came, went or changed what it
    /// carries; an own cover a lowering of its author lists that came to stand or no more.
    pub named: BTreeSet<CommitId>,
    /// Commits, none in `named`, that a snapshot no held list names came or went carrying: a
    /// list alone reads what a snapshot carries for validity (spec/validity.md §2.6 Copies),
    /// so each can only have turned a copy or stopped being one. A reader holding a copy
    /// invalid judges none of them again.
    pub carried: BTreeSet<CommitId>,
    /// Of `parts`, the grant-class parts that applied before the update.
    pub was_applied: BTreeSet<WriteId>,
    /// Things whose making, or close by a closing part, moved (spec/permissions.md §1.5).
    pub closes: BTreeSet<Tid>,
    /// The grants a write of which came or went as one that could have applied (`Paths::could`).
    pub could: BTreeSet<(Actor, Tid)>,
}

/// The held commits, judged under a trust set, reading delta facts through `S`.
#[derive(Clone)]
pub struct Paths<S: Store = MemStore> {
    parts: Parts,
    /// The reading with nothing trusted (spec/validity.md §5.3), and the node's own where that leaves an act
    /// undecided: else they are one.
    open: Reading,
    own: Option<Reading>,
    /// What tells the sides apart, worked out when first asked (`Reading::parts`).
    parted: std::sync::OnceLock<Arc<Vec<Vec<judge::Part>>>>,
    /// The open forks of the node's own reading, worked out once while no act moves (`open_forks`).
    forked: Arc<OnceLock<Vec<BTreeSet<WriteId>>>>,
    /// The trust set (spec/validity.md §5.1): takings, held or not yet.
    trust: Set<WriteId>,
    /// The takings whose verdict and trust differ: they stand untrusted, or are trusted and fell.
    loose: BTreeSet<WriteId>,
    /// What a node held is given again (`resume`): what stands with nothing trusted counts as trusted.
    resuming: bool,
    facts: content::Facts<S>,
}

impl Paths<MemStore> {
    /// An empty held set over `records` (each thing to its record's actor: its mint admin or its key) and `trust`, delta facts in memory.
    pub fn new(records: &BTreeMap<Tid, Actor>, trust: BTreeSet<WriteId>) -> Paths {
        Paths::with_store(records, trust, MemStore::default())
    }

    /// The reading of `commits` from scratch.
    pub fn evaluate(records: &BTreeMap<Tid, Actor>, trust: BTreeSet<WriteId>, commits: &[Commit]) -> Paths {
        let mut p = Paths::new(records, trust);
        p.add(commits);
        p
    }
}

/// One update of everything that moved.
#[derive(Clone, Copy, Default)]
pub struct Moves<'a> {
    /// The things whose record came, with its actor, or went.
    pub records: &'a [(Tid, Option<Actor>)],
    /// The `expires` of a record that came or went: its thing closes there (spec/permissions.md §1.5 Close).
    pub expires: &'a [(Tid, Option<Time>)],
    /// The commits no longer held, and those held now: each added or, where held already, replaced by the version
    /// given. A held part whose hops read a record that came or went is the caller's to give again (`Paths::through`).
    pub gone: &'a [CommitId],
    pub commits: &'a [Commit],
}

impl<S: Store> Paths<S> {
    /// An empty held set over `records` and `trust`, delta facts kept in `store`.
    pub fn with_store(records: &BTreeMap<Tid, Actor>, trust: BTreeSet<WriteId>, store: S) -> Paths<S> {
        Paths { parts: Parts::new(records), open: Reading::default(), own: None, parted: Default::default(), forked: Arc::default(), trust: trust.into_iter().collect(), loose: BTreeSet::new(), resuming: false, facts: content::Facts::new(records, store) }
    }

    /// Adds held commits (a commit already held is ignored).
    pub fn add(&mut self, commits: &[Commit]) -> Changed {
        let fresh: Vec<Commit> = commits.iter().filter(|c| !self.holds(&c.id)).cloned().collect();
        self.sync(&Moves { commits: &fresh, ..Moves::default() }, &BTreeMap::new())
    }

    /// Forgets held commits (a commit not held is ignored).
    pub fn forget(&mut self, ids: &[CommitId]) -> Changed {
        self.sync(&Moves { gone: ids, ..Moves::default() }, &BTreeMap::new())
    }

    /// Takes in `m`. Then, per commit of `carriers`, the held snapshots carrying it are those given (none for one
    /// that went): a snapshot's reading lists the commits it carries among those held when it is read, and a carried
    /// commit that comes or goes later moves that list by itself alone.
    pub fn sync(&mut self, m: &Moves<'_>, carriers: &BTreeMap<CommitId, Vec<WriteId>>) -> Changed {
        let mut seen = BTreeSet::new();
        let given: Vec<&Commit> = m.commits.iter().filter(|c| seen.insert(c.id)).collect();
        let was = (self.parts.clone(), self.reading().clone());
        self.parts.begin();
        for (t, a) in m.records {
            self.parts.set_record(*t, *a);
            self.facts.set_record(*t, *a);
        }
        for (t, at) in m.expires {
            self.parts.set_expires(*t, *at);
        }
        let held: BTreeSet<CommitId> = given.iter().map(|c| c.id).chain(m.gone.iter().copied()).filter(|c| self.holds(c)).collect();
        let held: Vec<CommitId> = held.into_iter().collect();
        self.parts.forget(&held);
        let mut taken = self.facts.forget(&held);
        self.parts.take(&given);
        let t = self.facts.take(&given);
        // a list given names what it names, whether or not a reading moved: reported
        for p in given.iter().flat_map(|c| &c.parts) {
            if let PartKind::Grant(GrantWrite { frontier: Some(f), .. }) = &p.kind {
                taken.listed.extend(f.commits().iter().copied());
            }
        }
        (taken.role, taken.deltas) = (t.role, t.deltas);
        taken.listed.extend(t.listed);
        taken.snapshots.extend(t.snapshots);
        for (c, by) in carriers {
            let moved = self.facts.set_carriers(c, by);
            taken.snapshots.extend(moved.into_iter().map(|s| (s, vec![*c])));
        }
        self.parts.settle_could();
        let moved = self.judge();
        self.finish(&was.0, &was.1, moved, taken)
    }

    /// Brings the readings to the parts held: the acts whose verdict may have moved in the node's own.
    fn judge(&mut self) -> BTreeSet<Act> {
        let p = &self.parts;
        if !(p.due.new.is_empty() && p.due.moved.is_empty() && p.due.gone.is_empty()) {
            self.forked = Arc::default();
        }
        let before = self.open.clone();
        self.parted = Default::default();
        let mut moved = self.open.update(p);
        if self.open.open.is_empty() {
            self.own = None;
        } else {
            let due = &p.due;
            let mut own = self.own.clone().unwrap_or_else(|| before.clone());
            let new = due.gone.is_empty() && due.moved.is_subset(&due.new);
            let rests = self.loose.is_empty() && !due.new.iter().any(|&a| self.trust.contains(&p.it(slot(a)).id));
            if !(new && own.takes_in(p, &due.new, rests)) {
                own = self.settled().0;
            }
            self.own = Some(own);
        }
        // (what is undecided in the open reading may be read otherwise by the node's own)
        moved.extend(before.open.iter().chain(self.open.open.iter()));
        moved
    }

    /// The node's own reading.
    fn reading(&self) -> &Reading {
        self.own.as_ref().unwrap_or(&self.open)
    }

    fn look(&self) -> Look<'_> {
        Look { p: &self.parts, r: self.reading(), side: Side::Own, one: &[] }
    }

    /// The reading asked as `side`.
    fn on(&self, side: Side) -> Look<'_> {
        match side {
            Side::Own => self.look(),
            Side::Of(i, j) if let Some(x) = self.parted().get(i).and_then(|v| v.get(j)) => Look { p: &self.parts, r: &x.r, side, one: &x.one },
            _ => Look { p: &self.parts, r: &self.open, side: if side == Side::Surely { side } else { Side::May }, one: &[] },
        }
    }

    fn parted(&self) -> &[Vec<judge::Part>] {
        self.parted.get_or_init(|| Arc::new(self.open.parts(&self.parts)))
    }

    /// What may be on some side (spec/validity.md §5.3): every side is in one of each of these. So what a question needs
    /// together, a whole path, must hold of one of each. Another `side` is itself alone.
    pub fn parts(&self, side: Side) -> Vec<Vec<Side>> {
        let of = |(i, v): (usize, &Vec<judge::Part>)| (0..v.len()).map(|j| Side::Of(i, j)).collect::<Vec<_>>();
        if side == Side::May { std::iter::once(vec![Side::Of(usize::MAX, 0)]).chain(self.parted().iter().enumerate().map(of).filter(|v| !v.is_empty())).collect() } else { vec![vec![side]] }
    }

    /// Whether `ask` holds, asked as `side`.
    fn holds_as(&self, side: Side, ask: impl Fn(&Look<'_>) -> bool) -> bool {
        self.parts(side).iter().all(|v| v.iter().any(|&s| ask(&self.on(s))))
    }

    /// What moved from (`parts`, `was`), `acts` those whose verdict may have.
    fn finish(&mut self, parts: &Parts, was: &Reading, acts: BTreeSet<Act>, taken: content::Taken) -> Changed {
        let due = std::mem::take(&mut self.parts.due);
        let mut ch = Changed { could: due.coulds.iter().map(|&e| self.parts.ed(e).name).collect(), ..Changed::default() };
        let (old, new) = (Look { p: parts, r: was, side: Side::Own, one: &[] }, self.look());
        // per grant, the earliest key it changed from, and the latest of a lowering that came or went
        let (mut from, mut cuts): (BTreeMap<E, Key>, BTreeMap<E, Key>) = (BTreeMap::new(), BTreeMap::new());
        let mut things = due.things;
        // (a slot may have gone and another come: each by what held it then)
        let ids: BTreeSet<WriteId> = acts.iter().flat_map(|&a| [parts.it(slot(a)).id, self.parts.it(slot(a)).id]).collect();
        let mut loose = vec![];
        for id in ids {
            let part = |l: &Look<'_>| l.p.part(&id).map(|(s, it)| (it.clone(), [giving(s), taking(s)].map(|a| l.r.verdict(a) == Verdict::Stands), l.applies(&id)));
            let (o, n) = (part(&old), part(&new));
            if let Some((it, [_, on], _)) = n.as_ref().filter(|x| x.0.takes()) {
                loose.push((id, *on != self.trust.contains(&it.id)));
            } else {
                loose.push((id, self.trust.contains(&id)));
            }
            let (Some((it, stood, applied)), moved) = (o.as_ref().or(n.as_ref()), o.as_ref().map(|x| x.1) != n.as_ref().map(|x| x.1)) else { continue };
            if n.is_some() && (o.is_none() || moved) {
                ch.parts.insert(id);
                if o.is_some() && *applied {
                    ch.was_applied.insert(id);
                }
            }
            let stands = n.as_ref().is_some_and(|x| x.1.contains(&true));
            if !moved || !(stands || o.is_some() && stood.contains(&true)) {
                continue;
            }
            if it.close {
                let at = things.entry(it.on).or_insert(it.key);
                *at = (*at).min(it.key);
                continue;
            }
            let at = from.entry(it.e).or_insert(it.key);
            *at = (*at).min(it.key);
            if it.lowering() {
                let at = cuts.entry(it.e).or_insert(it.key);
                *at = (*at).max(it.key);
            }
        }
        for c in &taken.role {
            ch.parts.extend(self.parts.commits.get(c).into_iter().flat_map(|v| v.iter()).map(|&s| self.parts.it(s)).filter(|it| !it.make).map(|it| it.id));
        }
        for (&g, k) in &things {
            ch.closes.insert(g);
            for &h in self.parts.held_by.of(&g).iter().filter(|&&h| self.parts.ed(h).record || !self.parts.ed(h).on.is_empty()) {
                let at = from.entry(h).or_insert(*k);
                *at = (*at).min(*k);
            }
        }
        for &e in &due.records {
            from.insert(e, FIRST);
        }
        for (e, k) in from {
            let name = self.parts.ed(e).name;
            ch.grants.insert(name, k);
            let last = [&old, &new].into_iter().filter_map(|l| l.r.on(e, k, END).rev().map(|s| l.p.it(s)).find(|it| it.lowering()).map(|it| it.key)).chain(cuts.get(&e).copied()).max();
            ch.cuts.extend(last.map(|k| (name, k)));
            let ends = |l: &Look<'_>| (l.last_role(&name), [Role::Write, Role::Admin].map(|r| l.first(&name, r)));
            if ends(&old) != ends(&new) {
                ch.regrant.insert(name);
            }
        }
        for (id, on) in loose {
            if on { self.loose.insert(id) } else { self.loose.remove(&id) };
        }
        // a list naming a snapshot names what it carries: of a list that went or was read
        // further, and of a snapshot that came, went or changed while a list names it (one held,
        // or one that went with it)
        let through = self.facts.carried_by(&taken.listed);
        for (s, carried) in taken.snapshots {
            let listed = taken.listed.contains(&s) || self.facts.in_a_list(&s);
            if listed { &mut ch.named } else { &mut ch.carried }.extend(carried);
        }
        ch.named.extend(taken.listed);
        ch.named.extend(through);
        let own = self.facts.own_listed(&ch.parts);
        ch.named.extend(own);
        ch.carried.retain(|c| !ch.named.contains(c));
        ch.parts.extend(taken.deltas);
        ch
    }

    // ---- trust (spec/validity.md §5.1, §5.2) ----

    /// The trust set.
    pub fn trust(&self) -> &Set<WriteId> {
        &self.trust
    }

    /// Of the trust set, what an undecided act of the open reading holds: all else stands by itself, so this is what
    /// a node keeps across restarts.
    pub fn answers(&self) -> BTreeSet<WriteId> {
        self.open.open.iter().filter(|&&a| a == taking(slot(a))).map(|&a| self.parts.it(slot(a)).id).filter(|w| self.trust.contains(w)).collect()
    }

    /// Trusts `answers`, what a node kept (`answers`): it is given what it held next, up to the end of a batch, and all
    /// that stands there with nothing trusted was trusted too.
    pub fn resume(&mut self, answers: BTreeSet<WriteId>) {
        self.trust = answers.into_iter().collect();
        self.resuming = true;
    }

    /// Whether what a node held is still being given again.
    pub fn resuming(&self) -> bool {
        self.resuming
    }

    /// Whether an act is undecided with nothing trusted: else every reading is one.
    pub fn unsettled(&self) -> bool {
        !self.open.open.is_empty()
    }

    /// Whether the takings that stand are the trust set, so that the end of a batch moves nothing.
    pub fn trusts_what_stands(&self) -> bool {
        !self.resuming && self.loose.is_empty()
    }

    /// The end of a batch: the trust set becomes the takings that stand.
    pub fn trust_what_stands(&mut self) {
        self.resuming = false;
        for w in std::mem::take(&mut self.loose) {
            if word(&self.parts, self.reading(), &w) == Verdict::Stands {
                self.trust.insert(w);
            } else {
                self.trust.remove(&w);
            }
        }
    }

    /// Replaces the trust set.
    pub fn set_trust(&mut self, trust: BTreeSet<WriteId>) -> Changed {
        let turned: Vec<WriteId> = trust.iter().filter(|w| !self.trust.contains(*w)).chain(self.trust.iter().filter(|w| !trust.contains(*w))).copied().collect();
        self.trust = trust.into_iter().collect();
        self.forked = Arc::default();
        self.parts.begin();
        let was = self.reading().clone();
        let mut moved: BTreeSet<Act> = self.open.open.iter().copied().collect();
        self.own = (!moved.is_empty()).then(|| self.settled().0);
        moved.extend(turned.iter().filter_map(|w| self.parts.ids.get(w)).map(|&s| taking(s)));
        let parts = self.parts.clone();
        self.finish(&parts, &was, moved, content::Taken::default())
    }

    /// The node's own reading worked out from the open one, and the loops its trust settled.
    fn settled(&self) -> (Reading, Vec<Vec<Act>>) {
        self.settled_by(&|w| self.trust.contains(w) || self.resuming && word(&self.parts, &self.open, w) == Verdict::Stands, &|_| false)
    }

    /// `settled`, trusting what `trusts` holds and choosing what `picks` does.
    fn settled_by(&self, trusts: &dyn Fn(&WriteId) -> bool, picks: &dyn Fn(&WriteId) -> bool) -> (Reading, Vec<Vec<Act>>) {
        let id = |a: Act| self.parts.it(slot(a)).id;
        self.open.under(&self.parts, &judge::Trust { trusts: &|a| trusts(&id(a)), picks: &|a| picks(&id(a)) })
    }

    /// The forks held. Cost: what is undecided in the open reading.
    pub fn forks(&self) -> Forks {
        if self.open.open.is_empty() {
            return Forks::default();
        }
        Forks { open: self.open_forks().to_vec(), settled: self.settled().1.into_iter().map(|l| self.takings_in(l)).collect() }
    }

    /// The open ones of `forks`. Cost: what is undecided in the node's own reading, once until an act moves.
    pub fn open_forks(&self) -> &[BTreeSet<WriteId>] {
        self.forked.get_or_init(|| self.reading().forks(&self.parts).into_iter().map(|l| self.takings_in(l)).collect())
    }

    fn takings_in(&self, l: Vec<Act>) -> BTreeSet<WriteId> {
        l.into_iter().filter(|&a| a == taking(slot(a))).map(|a| self.parts.it(slot(a))).filter(|it| it.takes()).map(|it| it.id).collect()
    }

    /// The trust set choosing the takings `picks`, all as one choice, leaves: the takings that stand with them
    /// (spec/validity.md §5.2 Choosing).
    pub fn choosing(&self, picks: &BTreeSet<WriteId>) -> BTreeSet<WriteId> {
        let forks = self.forks();
        let mut trust: BTreeSet<WriteId> = self.trust.iter().copied().collect();
        for w in picks.iter().filter(|w| !forks.open.iter().any(|f| f.contains(w))) {
            for f in forks.settled.iter().filter(|f| f.contains(w)) {
                trust.retain(|t| !f.contains(t));
            }
        }
        let own = self.settled_by(&|w| trust.contains(w), &|w| picks.contains(w)).0;
        self.parts.ids.values().map(|&s| (s, self.parts.it(s))).filter(|(s, it)| it.takes() && own.verdict(taking(*s)) == Verdict::Stands).map(|x| x.1.id).collect()
    }

    /// Whether an act of a grant-class part of `on`'s things is undecided in the node's own reading, per thing.
    pub fn undecided(&self) -> BTreeSet<Tid> {
        // (the second act of a giving that only gives is none of the rule's: `Item::acts`)
        self.reading().open.iter().map(|&a| (a, self.parts.it(slot(a)))).filter(|(a, it)| *a == giving(slot(*a)) || it.takes()).map(|x| x.1.on).collect()
    }

    // ---- readings ----

    /// Whether `c` is read exactly as given already (a commit with a grant-class part reads as
    /// changed), and `carriers` are the held snapshots carrying it:
    /// giving it again would change nothing.
    pub fn reads(&self, c: &Commit, carriers: &[WriteId]) -> bool {
        // makings and closing parts carry no list, so they are read as given once held
        let own = c.parts.iter().filter(|p| p.kind.closes() || p.kind.makes()).count();
        self.parts.commits.get(&c.id).map_or(0, |v| v.len()) == own && !c.parts.iter().any(|p| matches!(p.kind, PartKind::Grant(_))) && self.facts.reads(c) && self.facts.carriers_moved(&c.id, carriers).is_empty()
    }

    /// Whether commit `c` is held: by its grant-class parts, its role facts or its deltas.
    pub fn holds(&self, c: &CommitId) -> bool {
        self.parts.commits.contains_key(c) || self.facts.holds(c)
    }

    /// Whether held grant-class part `id` applies: an act of it stands (spec/validity.md §1.6). None for one not held.
    pub fn applies(&self, id: &WriteId) -> Option<bool> {
        self.parts.part(id).filter(|x| !x.1.make).map(|_| self.look().applies(id))
    }

    /// Whether taking `id` stands; none for a part that takes nothing.
    pub fn taken(&self, id: &WriteId) -> Option<bool> {
        self.parts.part(id).filter(|x| x.1.takes()).map(|x| self.reading().verdict(taking(x.0)) == Verdict::Stands)
    }

    /// Whether `id` is a lowering that stands and leaves less than `role` (spec/validity.md §2.1 Cut) of a grant that
    /// once gave it.
    pub fn cuts(&self, id: &WriteId, role: Role) -> bool {
        let l = self.look();
        self.parts.part(id).is_some_and(|(_, it)| l.lowers(it) && it.after().0 < Some(role) && l.first(&self.parts.ed(it.e).name, role).is_some_and(|k| k < it.key))
    }

    /// The last lowering that strikes grant write `id` from after it.
    pub fn cut_by(&self, id: &WriteId) -> Option<CommitId> {
        self.look().cut_by(self.parts.part(id)?.1)
    }

    /// Whether giving `id` stands as an admin's word, not a may-grant's (spec/validity.md §1.3).
    pub fn by_admin(&self, id: &WriteId) -> bool {
        self.parts.part(id).is_some_and(|(s, it)| !it.by_flag() || self.reading().verdict(taking(s)) == Verdict::Stands)
    }

    /// The grant-class parts of held commit `c`.
    fn acts_of(&self, c: &CommitId) -> impl Iterator<Item = (parts::Slot, &Item)> {
        self.parts.commits.get(c).into_iter().flat_map(|v| v.iter()).map(|&s| (s, self.parts.it(s))).filter(|(_, it)| !it.make)
    }

    /// The takings of held commit `c`.
    pub fn takings(&self, c: &CommitId) -> BTreeSet<WriteId> {
        self.acts_of(c).filter(|(_, it)| it.takes()).map(|(_, it)| it.id).collect()
    }

    /// Which of the commits `list` a lowering stamped `at` resting on `hops` leaves out (spec/validity.md §1.8): those
    /// whose acts all fell, and those that would strike it or end sooner what its path rests on.
    /// Invariant: no end that stands in the node's reading is left out where the lowering has its path there, or the
    /// lowering would fell what its own basis rests on, and the key it makes would not count (spec/commits.md §2).
    pub fn unlisted(&self, list: &BTreeSet<CommitId>, hops: &[(Actor, Tid)], at: Ts) -> BTreeSet<CommitId> {
        let fell = |s, it: &Item| it.acts(s).all(|a| self.reading().verdict(a) == Verdict::Falls) && !(it.leave && self.end_stands(&it.id, Side::Own));
        let mut out: BTreeSet<CommitId> = list.iter().filter(|c| self.acts_of(c).next().is_some() && self.acts_of(c).all(|(s, it)| fell(s, it))).copied().collect();
        hops.iter().for_each(|h| self.against(h, at, list, &mut out));
        out
    }

    /// Adds to `out` those of `list` that hold a standing taking on `hop` that would strike a lowering stamped `at`, no
    /// giving after it giving admin then, or that ends sooner what the hop gave (but one that holds an end too: the
    /// lowering's basis may reach it).
    fn against(&self, hop: &(Actor, Tid), at: Ts, list: &BTreeSet<CommitId>, out: &mut BTreeSet<CommitId>) {
        use judge::Sight;
        let own = self.on(Side::Own);
        // until when it gives admin (`None`: it does not), and what took that since
        let mut until = own.values(hop, parts::FIRST).first().map(|_| osis_base::Time(u64::MAX));
        let mut since: Vec<CommitId> = vec![];
        for (s, it) in own.writes(hop) {
            let took = it.takes() && own.helps(parts::taking(s));
            let admin = parts::at(it.value.as_ref(), Some(at.max(it.ts()))).0 == parts::ADMIN;
            let gives = it.gives().is_some() && own.helps(parts::giving(s));
            if admin && (took || gives) {
                let ends = it.value.and_then(|v| v.until).unwrap_or(osis_base::Time(u64::MAX));
                if took && until.is_some_and(|had| ends < had) && list.contains(&it.id.0) && !self.acts_of(&it.id.0).any(|(_, x)| x.end()) {
                    out.insert(it.id.0);
                    continue;
                }
                until = match (took, gives) {
                    (true, true) => Some(ends),
                    (true, false) => until.map(|had| had.min(ends)),
                    _ => until.max(Some(ends)),
                };
                if gives {
                    since.clear();
                }
            } else if took {
                until = None;
                since.push(it.id.0);
            }
        }
        let closes = |c: &CommitId| self.acts_of(c).any(|(s, it)| it.close && hop.0 == Actor::Thing(it.on) && own.helps(parts::taking(s)));
        out.extend(since.into_iter().filter(|c| list.contains(c)).chain(list.iter().filter(|c| closes(c)).copied()));
    }

    /// `applies`, read as `side`.
    pub fn applies_as(&self, id: &WriteId, side: Side) -> bool {
        self.on(side).applies(id)
    }

    /// Per held grant-class part that could have applied, how what it gives and what it takes is read: in the node's own
    /// reading, or with nothing trusted (`open`).
    pub fn verdicts(&self, open: bool) -> BTreeMap<WriteId, [Option<Verdict>; 2]> {
        let r = if open { &self.open } else { self.reading() };
        let of = |&s: &parts::Slot| {
            let it = self.parts.it(s);
            let on = |a: Act| it.acts(s).any(|x| x == a).then(|| r.verdict(a));
            (it.id, [on(giving(s)), on(taking(s)).filter(|_| it.takes())])
        };
        self.parts.ids.values().filter(|&&s| !self.parts.it(s).make).map(of).filter(|x| self.could(&x.0)).collect()
    }

    /// Whether end `id` stands for keys (spec/commits.md §2 Basis), read as `side`: it applies, or is a self-removal
    /// that falls only for finding nothing to lower.
    pub fn end_stands(&self, id: &WriteId, side: Side) -> bool {
        let l = self.on(side);
        let Some((_, it)) = self.parts.part(id) else { return false };
        // its path, and no lowering of its grant that does not name it: read as an act's needs are
        let idle = || it.leave && it.well && it.could && {
            let name = |&e: &E| self.parts.ed(e).name;
            let hops: Vec<(Actor, Tid)> = it.hops.iter().map(name).collect();
            let later = |x: &Item| x.key.first() > it.key.first() && x.lowering();
            // (a commit's own parts say nothing to each other)
            let path = hops.iter().all(|h| l.has(h, Role::Admin, it.key.first(), Some(it.ts())) && !l.struck(h, it, |x| later(x)));
            path && !l.struck(&name(&it.e), it, later)
        };
        l.applies(id) || idle()
    }

    /// Whether held grant-class part `id` could have applied (spec/validity.md §1.9).
    pub fn could(&self, id: &WriteId) -> bool {
        self.parts.could(id)
    }

    /// Whether some part of role commit `c`, held or not, could have applied: whether a node takes it
    /// (spec/sync-store.md §3). Else the grants that lack a write for one to: it is judged again once one comes there.
    pub fn takes(&self, c: &Commit, carried: &BTreeMap<Tid, Actor>) -> Result<(), BTreeSet<(Actor, Tid)>> {
        self.parts.takes(c, carried)
    }

    /// Whether held part `id` makes its commit an end (spec/commits.md §2 Basis): a lowering, a self-removal, a
    /// finalize or a closing part.
    pub fn end(&self, id: &WriteId) -> bool {
        self.parts.part(id).is_some_and(|(_, it)| it.end())
    }

    /// The last part on (actor, target) that applies, before `k` where given: its ID, and the value it writes.
    pub fn last(&self, actor: &Actor, target: &Tid, k: Option<&Key>) -> Option<(WriteId, Option<Grant>)> {
        self.look().last(&(*actor, *target), k.copied().unwrap_or(END)).map(|it| (it.id, it.value))
    }

    /// The last giving on (actor, target) that stands, before `k` where given: its part and value.
    pub fn last_giving(&self, actor: &Actor, target: &Tid, k: Option<&Key>) -> Option<(WriteId, Grant)> {
        self.look().last_giving(&(*actor, *target), k.copied().unwrap_or(END)).and_then(|it| Some((it.id, it.value?)))
    }

    /// Whether a self-removal or a finalize of (actor, target) applies with no lowering since.
    pub fn unanswered(&self, actor: &Actor, target: &Tid) -> bool {
        self.look().unanswered(&(*actor, *target))
    }

    /// Closing part `id`: its author and the thing it closes.
    pub fn closes(&self, id: &WriteId) -> Option<(Tid, Tid)> {
        self.parts.part(id).filter(|x| x.1.close).map(|x| (x.1.author, x.1.on))
    }

    /// The things a standing closing part stamped at `ts` or later closes, each with the targets of the grants it holds.
    pub fn closed_from(&self, ts: Ts) -> Vec<(Tid, Vec<Tid>)> {
        let later: BTreeSet<Tid> = self.parts.closes.range((Key::start(ts), 0)..).map(|x| self.parts.it(x.1)).filter(|it| self.look().applies(&it.id)).map(|it| it.on).collect();
        later.into_iter().map(|g| (g, self.targets(&g))).collect()
    }

    /// Whether part `id` is a finalize.
    pub fn finalize(&self, id: &WriteId) -> bool {
        self.parts.part(id).is_some_and(|x| x.1.finalize)
    }

    /// The held deltas whose verdict `ch` may have moved (`Changed`).
    pub fn reached(&self, ch: &Changed) -> BTreeSet<WriteId> {
        self.facts.reached(ch)
    }

    /// The held commits resting on (actor, target) (spec/validity.md §1.7 List): those
    /// with a grant-class part resting on it or a delta stated along it.
    pub fn resting(&self, actor: &Actor, target: &Tid) -> BTreeSet<CommitId> {
        let mut out = self.parts.resting(actor, target);
        out.extend(self.facts.along(&(*actor, *target)));
        out
    }

    /// The held commits with a delta along (actor, target).
    pub fn along(&self, actor: &Actor, target: &Tid) -> BTreeSet<CommitId> {
        self.facts.along(&(*actor, *target)).collect()
    }

    /// The held commits with a part on or resting on (actor, target), or a delta along it.
    pub fn through(&self, actor: &Actor, target: &Tid) -> BTreeSet<CommitId> {
        let mut out = self.parts.through(actor, target);
        out.extend(self.facts.along(&(*actor, *target)));
        out
    }

    /// A held delta's verdict: a point query along its path.
    pub fn content(&self, id: &WriteId) -> Option<Content> {
        self.facts.content(&self.look(), id)
    }

    /// The verdict part `ix` of `c` has as a delta over what is held, read as `side`, whether `c` is held or not
    /// (`None`: no delta).
    pub fn judge_as(&self, c: &Commit, ix: u32, side: Side) -> Option<Content> {
        let of: Vec<Vec<Option<Content>>> = self.parts(side).iter().map(|v| v.iter().map(|&s| self.facts.judge(&self.on(s), c, ix)).collect()).collect();
        // (valid where it is on one of each)
        let best = |v: &Vec<Option<Content>>| v.iter().copied().find(|c| *c == Some(Content::Valid)).or(v.first().copied()).flatten();
        of.iter().map(best).find(|c| *c != Some(Content::Valid)).unwrap_or(Some(Content::Valid))
    }

    /// The right part `ix` of `c`, a purge request, holds over what is held, whether `c` is held
    /// or not (`None`: no request): the same point query as `right`.
    pub fn judge_right(&self, c: &Commit, ix: u32) -> Option<Right> {
        self.facts.judge_right(&self.look(), c, ix)
    }

    /// Every held delta's verdict.
    pub fn contents(&self) -> BTreeMap<WriteId, Content> {
        self.facts.ids().into_iter().filter_map(|id| Some((id, self.content(&id)?))).collect()
    }

    /// Commits a valid snapshot carries that no valid held delta of its thing and aspect is: shown
    /// by the snapshot's copy alone (spec/validity.md §2.6 Copies).
    pub fn copies(&self) -> BTreeSet<CommitId> {
        self.facts.copies(&self.look())
    }

    /// The right a held purge request holds (spec/history.md §2 Holding a role).
    pub fn right(&self, id: &WriteId) -> Option<Right> {
        self.facts.right_of(&self.look(), id)
    }

    /// A held delta's path grants and position (the start of its `ts`).
    pub fn rests(&self, id: &WriteId) -> Option<(Vec<(Actor, Tid)>, Key)> {
        self.facts.rests(id)
    }

    /// The part's key (spec/validity.md §1.2).
    pub fn key(&self, id: &WriteId) -> Option<Key> {
        self.parts.part(id).map(|x| x.1.key)
    }

    /// What (actor, target) gives after each part on it that applies, in key order: it starts from its record grant,
    /// if one. The closes and makings of its actor aside.
    pub fn history(&self, actor: &Actor, target: &Tid) -> Vec<(Key, Values)> {
        self.look().history(&(*actor, *target))
    }

    /// What (actor, target) gives just before `key` (`None`: in the end), read as `side`, the closes and makings of its
    /// actor aside.
    pub fn values(&self, actor: &Actor, target: &Tid, key: Option<&Key>, side: Side) -> Values {
        let of = |s: &Side| self.on(*s).values(&(*actor, *target), key.copied().unwrap_or(END));
        self.parts(side).iter().map(|v| v.iter().map(of).reduce(look::either).unwrap_or_default()).reduce(|a, b| look::both(&a, &b)).unwrap_or_default()
    }

    /// Whether `actor` is closed by a closing part that stands, for a part of `ts` where given.
    pub fn closed(&self, actor: &Tid, ts: Option<Ts>, side: Side) -> bool {
        self.on(side).closed(actor, ts)
    }

    /// The closing parts that stand on `actor`, in this node's own reading.
    pub fn closers(&self, actor: &Tid) -> impl Iterator<Item = WriteId> + '_ {
        self.look().closers(actor)
    }

    /// Whether thing `g` has a held making that could have applied (spec/permissions.md §1.5), before `key` where given:
    /// without one, every grant it holds gives nothing.
    pub fn made(&self, g: &Tid, key: Option<&Key>) -> bool {
        self.parts.made(g).is_some_and(|k| key.is_none_or(|x| k < *x))
    }

    /// The things with their first making at `key` or later, each with the targets of the grants it holds.
    pub fn made_from(&self, key: &Key) -> Vec<(Tid, Vec<Tid>)> {
        self.parts.firsts_made.range((*key, Tid::from_bytes([0; 15]))..).map(|(_, g)| (*g, self.targets(g))).collect()
    }

    fn targets(&self, g: &Tid) -> Vec<Tid> {
        self.parts.held_by.of(g).iter().map(|&e| self.parts.ed(e).name.1).collect()
    }

    /// The grants what gives may differ from side to side: those with an undecided act of the open reading on them, and those
    /// held by a thing with one on its close.
    pub fn unsure(&self) -> BTreeSet<(Actor, Tid)> {
        let on: BTreeSet<E> = self.open.open.iter().map(|&a| self.parts.it(slot(a)).e).collect();
        let held = |e: E| self.parts.ed(e).name.0.thing().filter(|_| self.parts.ed(e).close).into_iter().flat_map(|g| self.parts.held_by.of(&g).iter().copied().collect::<Vec<_>>());
        on.iter().flat_map(|&e| held(e)).chain(on.iter().copied().filter(|&e| !self.parts.ed(e).close)).map(|e| self.parts.ed(e).name).collect()
    }

    /// The role (actor, target) gives just before `key` read as `side`, its actor's makings and closes counted.
    pub fn role_before(&self, actor: &Actor, target: &Tid, key: &Key, side: Side) -> Option<Role> {
        [Role::Admin, Role::Write, Role::Read].into_iter().find(|&r| self.gave_along(&[(*actor, *target)], r, key, side))
    }

    /// Whether every one of `hops` gives `r` just before `key`, read as `side`: all on one side.
    pub fn gave_along(&self, hops: &[(Actor, Tid)], r: Role, key: &Key, side: Side) -> bool {
        self.holds_as(side, |l| hops.iter().all(|h| l.has(h, r, *key, Some(key.ts))))
    }

    /// The role (actor, target) gives in the end, every `until` counted removed, and what it lets grant.
    pub fn last_role(&self, actor: &Actor, target: &Tid) -> (Option<Role>, Option<Role>) {
        self.look().last_role(&(*actor, *target))
    }

    /// Entries kept in memory for the acts: grant-class state alone (notes/perm-paths.md, The delta-facts seam).
    pub fn footprint(&self) -> u64 {
        (self.parts.ids.len() + self.parts.grants.len() as usize) as u64 + self.facts.footprint()
    }
}

/// The verdict of taking `w` in `r`; `Falls` for one not held.
fn word(p: &Parts, r: &Reading, w: &WriteId) -> Verdict {
    p.part(w).filter(|x| x.1.takes()).map_or(Verdict::Falls, |x| r.verdict(taking(x.0)))
}
