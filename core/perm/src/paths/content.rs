//! Content (spec/validity.md §2): a delta's validity, a point query on a reading of the acts (`Look`) and what names the
//! delta. Delta facts are read through the `Store` seam (notes/perm-paths.md, The delta-facts seam); in memory
//! stay only which commits are role commits. No verdict is stored.

use super::judge::{Asks, Class};
use super::look::Look;
use super::parts::{Key, Parts};
use super::path::shape;
use super::{Changed, Commit, Content, DeltaClass, PartKind, Right};
use crate::types::{Frontier, WriteId};
use osis_base::{Ak, CommitId, Actor, Role, Tid, Ts};
use osis_base::flat::{Map, SetMap};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;
use std::sync::Arc;

/// A grant: (actor, target).
pub type Pair = (Actor, Tid);

/// A held delta's facts: everything content reads of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    pub id: WriteId,
    pub ts: Ts,
    pub author: Tid,
    /// The start of its `ts` (spec/validity.md §2.1 Position).
    pub pos: Key,
    pub on: Tid,
    pub aspect: Ak,
    pub needs: Role,
    pub class: FactClass,
    /// Its path's grants (none where its members name a thing twice).
    pub hops: Vec<Pair>,
    /// Its members name no thing twice and its purge author index is within its path.
    pub well: bool,
}

impl Fact {
    pub fn commit(&self) -> CommitId {
        self.id.0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum FactClass {
    Plain,
    Role,
    /// Whether it is its author's own cover. The commits it carries are the store's
    /// (`Store::carried`).
    Snapshot { own: bool },
    /// Its commit's list.
    Vouch(Frontier),
    /// A purge request; a destruction where true.
    Purge(bool),
}

/// The delta facts content reads, by point lookups (notes/perm-paths.md, The delta-facts seam):
/// `MemStore` keeps them in memory, the engine's timelines too. Its indexes follow
/// `put` and `remove`.
pub trait Store {
    /// Holds delta `f`: a snapshot's with the commits it carries.
    fn put(&mut self, f: Fact, carries: &[CommitId]);
    fn remove(&mut self, id: &WriteId) -> Option<Fact>;
    fn get(&self, id: &WriteId) -> Option<Fact>;
    /// The deltas of commit `c` (on thing `on`).
    fn of_commit(&self, c: &CommitId, on: Option<&Tid>) -> Vec<WriteId>;
    /// The snapshots carrying `c`.
    fn carrying(&self, c: &CommitId) -> Vec<WriteId>;
    /// The commits snapshot `s` carries.
    fn carried(&self, s: &WriteId) -> Vec<CommitId>;
    /// Sets whether snapshot `s` carries `c`.
    fn carry(&mut self, s: &WriteId, c: CommitId, on: bool);
    /// The own covers signed by `author`.
    fn own_covers(&self, author: &Tid) -> Vec<WriteId>;
    /// Every delta with grant `e` on its path, positioned within (`from`, `to`): the index that
    /// turns `Changed` into the deltas to judge again.
    fn through(&self, e: &Pair, from: Bound<Key>, to: Bound<Key>) -> Vec<WriteId>;
    /// Every delta held (full readings: tests, forks).
    fn all(&self) -> Vec<WriteId>;
}

/// `Store` in memory.
#[derive(Clone, Default)]
pub struct MemStore {
    facts: Map<WriteId, Arc<Fact>>,
    by_commit_on: SetMap<(CommitId, Tid), WriteId>,
    carrying: SetMap<CommitId, WriteId>,
    /// `carrying` by snapshot: one entry each way per (snapshot, commit it carries).
    carried: SetMap<WriteId, CommitId>,
    own: SetMap<Tid, WriteId>,
    through: SetMap<Pair, (Key, WriteId)>,
}

/// The entries of `m[e]` positioned within (`from`, `to`).
fn in_range(m: &SetMap<Pair, (Key, WriteId)>, e: &Pair, from: Bound<Key>, to: Bound<Key>) -> Vec<WriteId> {
    let lo = WriteId(CommitId([0; 32]), 0);
    let hi = WriteId(CommitId([u8::MAX; 32]), u32::MAX);
    let from = match from {
        Bound::Included(k) => Bound::Included((k, lo)),
        Bound::Excluded(k) => Bound::Excluded((k, hi)),
        Bound::Unbounded => Bound::Unbounded,
    };
    let to = match to {
        Bound::Included(k) => Bound::Included((k, hi)),
        Bound::Excluded(k) => Bound::Excluded((k, lo)),
        Bound::Unbounded => Bound::Unbounded,
    };
    m.get(e).into_iter().flat_map(|s| s.range((from, to))).map(|x| x.1).collect()
}

impl MemStore {
    /// Every index entry `f` has: (commit, thing), its grants, an own cover's author (what a snapshot carries follows `carry`).
    fn index(&mut self, f: &Fact, add: bool) {
        set(&mut self.by_commit_on, (f.commit(), f.on), f.id, add);
        for e in &f.hops {
            set(&mut self.through, *e, (f.pos, f.id), add);
        }
        if let FactClass::Snapshot { own: true } = &f.class {
            set(&mut self.own, f.author, f.id, add);
        }
    }
}

/// Adds `v` to `m[k]`, or takes it out.
fn set<K: Ord + Clone, V: Ord + Clone>(m: &mut SetMap<K, V>, k: K, v: V, add: bool) {
    m.mark(k, v, add);
}

impl Store for MemStore {
    fn put(&mut self, f: Fact, carries: &[CommitId]) {
        self.index(&f, true);
        for c in carries {
            self.carry(&f.id, *c, true);
        }
        self.facts.insert(f.id, Arc::new(f));
    }
    fn remove(&mut self, id: &WriteId) -> Option<Fact> {
        let f = self.facts.remove(id)?;
        self.index(&f, false);
        for c in self.carried.remove_key(id) {
            set(&mut self.carrying, c, *id, false);
        }
        Some(Arc::unwrap_or_clone(f))
    }
    fn get(&self, id: &WriteId) -> Option<Fact> {
        self.facts.get(id).map(|f| (**f).clone())
    }
    fn of_commit(&self, c: &CommitId, on: Option<&Tid>) -> Vec<WriteId> {
        match on {
            Some(on) => self.by_commit_on.get(&(*c, *on)).into_iter().flatten().copied().collect(),
            None => self.by_commit_on.range((*c, Tid::from_bytes([0; 15]))..).take_while(|(k, _)| k.0 == *c).flat_map(|(_, v)| v.into_iter().copied()).collect(),
        }
    }
    fn carrying(&self, c: &CommitId) -> Vec<WriteId> {
        self.carrying.get(c).into_iter().flatten().copied().collect()
    }
    fn carried(&self, s: &WriteId) -> Vec<CommitId> {
        self.carried.get(s).into_iter().flatten().copied().collect()
    }
    fn carry(&mut self, s: &WriteId, c: CommitId, on: bool) {
        set(&mut self.carrying, c, *s, on);
        set(&mut self.carried, *s, c, on);
    }
    fn own_covers(&self, author: &Tid) -> Vec<WriteId> {
        self.own.get(author).into_iter().flatten().copied().collect()
    }
    fn through(&self, e: &Pair, from: Bound<Key>, to: Bound<Key>) -> Vec<WriteId> {
        in_range(&self.through, e, from, to)
    }
    fn all(&self) -> Vec<WriteId> {
        self.facts.keys().copied().collect()
    }
}

#[derive(Clone)]
pub(super) struct Facts<S> {
    mint: Map<Tid, Actor>,
    /// The held role commits (a commit with a role part).
    commits: osis_base::flat::Set<CommitId>,
    pub store: S,
}

impl<S: Store> Facts<S> {
    pub(super) fn new(records: &BTreeMap<Tid, Actor>, store: S) -> Facts<S> {
        Facts { mint: records.iter().map(|(t, h)| (*t, *h)).collect(), commits: osis_base::flat::Set::new(), store }
    }

    /// Thing `t`'s record actor (`None`: its record went).
    pub(super) fn set_record(&mut self, t: Tid, actor: Option<Actor>) {
        match actor {
            Some(a) => self.mint.insert(t, a),
            None => self.mint.remove(&t),
        };
    }

    /// The commits of the deltas along grant `e`.
    pub(super) fn along(&self, e: &Pair) -> impl Iterator<Item = CommitId> + use<S> {
        self.store.through(e, Bound::Unbounded, Bound::Unbounded).into_iter().map(|w| w.0)
    }

    /// Whether commit `c` is held here (as a role commit, or by its deltas).
    pub(super) fn holds(&self, c: &CommitId) -> bool {
        self.commits.contains(c) || !self.store.of_commit(c, None).is_empty()
    }

    /// Entries kept in memory: role commits.
    pub(super) fn footprint(&self) -> u64 {
        self.commits.len() as u64
    }

    /// The facts of delta `d`, part `p` of commit `c`, under ID `id`.
    fn fact(&self, c: &Commit, id: WriteId, p: &crate::paths::Part, d: &crate::paths::Delta) -> Fact {
        let sh = shape(&self.mint, c.key, c.author, &p.path, p.direct, p.on, None, false);
        // a member of its path [author, A1..Ak, the thing written] (spec/history.md §2 Purge author)
        let purge_author = usize::try_from(d.purge_author).is_ok_and(|i| i <= p.path.len() + 1);
        let class = match &d.class {
            DeltaClass::Plain => FactClass::Plain,
            DeltaClass::RoleClass => FactClass::Role,
            DeltaClass::Snapshot { own, .. } => FactClass::Snapshot { own: *own },
            DeltaClass::Vouch { list, .. } => FactClass::Vouch(list.clone()),
            DeltaClass::Purge { destroy } => FactClass::Purge(*destroy),
        };
        Fact { id, ts: c.ts, author: c.author, pos: Key::start(c.ts), on: p.on, aspect: d.aspect.clone(), needs: d.needs, class, hops: sh.hops, well: sh.well && purge_author }
    }

    /// The right part `ix` of `c`, a purge request, holds over the held set, held or not (`None`
    /// where it is no request).
    pub(super) fn judge_right(&self, tl: &Look<'_>, c: &Commit, ix: u32) -> Option<Right> {
        let p = c.parts.get(usize::try_from(ix).ok()?)?;
        let PartKind::Delta(d) = &p.kind else { return None };
        let f = self.fact(c, WriteId(c.id, ix), p, d);
        matches!(f.class, FactClass::Purge(_)).then(|| self.right_fact(tl, &f))
    }

    /// The verdict part `ix` of `c` has as a delta of the held set, held or not (a point query,
    /// as `content`; `None` where it is no delta). One not held is named by what is held.
    pub(super) fn judge(&self, tl: &Look<'_>, c: &Commit, ix: u32) -> Option<Content> {
        let p = c.parts.get(usize::try_from(ix).ok()?)?;
        let PartKind::Delta(d) = &p.kind else { return None };
        let f = self.fact(c, WriteId(c.id, ix), p, d);
        Some(self.verdict(tl, &f))
    }

    /// Takes in new commits (the walks took their grant-class parts). Returns the new deltas, what their lists name, and the
    /// snapshots with what each carries.
    pub(super) fn take(&mut self, commits: &[&Commit]) -> Taken {
        let mut out = Taken::default();
        for c in commits {
            let mut role = false;
            let mut facts = vec![];
            for (ix, p) in (0u32..).zip(c.parts.iter()) {
                let id = WriteId(c.id, ix);
                match &p.kind {
                    PartKind::Grant(ew) => {
                        role = true;
                        out.listed.extend(ew.frontier.iter().flat_map(|f| f.commits()));
                    }
                    PartKind::Delta(d) => {
                        let f = self.fact(c, id, p, d);
                        role |= matches!(f.class, FactClass::Role | FactClass::Vouch(_));
                        if let FactClass::Vouch(l) = &f.class {
                            out.listed.extend(l.commits());
                        }
                        let carries = match &d.class {
                            DeltaClass::Snapshot { carries, .. } => carries.clone(),
                            _ => Frontier::default(),
                        };
                        if matches!(f.class, FactClass::Snapshot { .. }) {
                            out.snapshots.push((c.id, carries.commits().to_vec()));
                        }
                        facts.push((f, carries));
                        out.deltas.push(id);
                    }
                    PartKind::Close => role = true,
                    PartKind::None => {}
                }
            }
            for (f, carries) in facts {
                self.store.put(f, carries.commits());
            }
            if role {
                out.role.push(c.id);
                self.commits.insert(c.id);
            }
        }
        out
    }

    /// Forgets held commits, `lists` those of their lowerings: a list forgotten changes what names the commits it held, which
    /// `listed` reports, a snapshot those it carried (`snapshots`). Work: per delta its path and lists.
    pub(super) fn forget(&mut self, commits: &[CommitId], lists: BTreeSet<CommitId>) -> Taken {
        let mut out = Taken { listed: lists, ..Taken::default() };
        for c in commits {
            self.commits.remove(c);
            for id in self.store.of_commit(c, None) {
                let carried = self.store.carried(&id);
                let Some(f) = self.store.remove(&id) else { continue };
                if let FactClass::Snapshot { .. } = &f.class {
                    out.snapshots.push((*c, carried));
                }
            }
        }
        out
    }

    /// What the held snapshots of commits `cs` carry (a list naming one names those).
    pub(super) fn carried_by(&self, cs: &BTreeSet<CommitId>) -> BTreeSet<CommitId> {
        let mut out = BTreeSet::new();
        for c in cs {
            for id in self.store.of_commit(c, None) {
                out.extend(self.store.carried(&id));
            }
        }
        out
    }

    /// The held snapshots that carry commit `c` and are not of `by`, or are of `by` and do not
    /// carry it.
    pub(super) fn carriers_moved(&self, c: &CommitId, by: &[WriteId]) -> Vec<WriteId> {
        let snapshot = |s: &WriteId| self.store.get(s).is_some_and(|f| matches!(f.class, FactClass::Snapshot { .. }));
        let want: BTreeSet<WriteId> = by.iter().filter(|s| snapshot(s)).copied().collect();
        let now: BTreeSet<WriteId> = self.store.carrying(c).into_iter().collect();
        now.symmetric_difference(&want).filter(|s| snapshot(s)).copied().collect()
    }

    /// Brings the held snapshots carrying commit `c` to those of `by` held as snapshots. Returns
    /// the commit of each snapshot that carries `c` or stopped carrying it by this.
    pub(super) fn set_carriers(&mut self, c: &CommitId, by: &[WriteId]) -> Vec<CommitId> {
        let moved = self.carriers_moved(c, by);
        for s in &moved {
            self.store.carry(s, *c, by.contains(s));
        }
        moved.into_iter().map(|s| s.0).collect()
    }

    /// Whether `c`, a commit with no grant write, is held exactly as given: its deltas' facts, and
    /// what its snapshots carry (with no grant write, what is kept of a role commit is a function
    /// of those).
    pub(super) fn reads(&self, c: &Commit) -> bool {
        let mut deltas = 0;
        for (ix, p) in (0u32..).zip(c.parts.iter()) {
            let PartKind::Delta(d) = &p.kind else { continue };
            let id = WriteId(c.id, ix);
            deltas += 1;
            if self.store.get(&id) != Some(self.fact(c, id, p, d)) {
                return false;
            }
            if let DeltaClass::Snapshot { carries, .. } = &d.class
                && self.store.carried(&id) != carries.commits()
            {
                return false;
            }
        }
        self.store.of_commit(&c.id, None).len() == deltas
    }

    // ---- judging a delta ----

    /// The commits a list names `d` by: its own, and those of the snapshots on its thing and
    /// aspect carrying it (spec/validity.md §2.4 Copies).
    pub(super) fn named_as(&self, d: &Fact) -> Vec<CommitId> {
        let mut commits = vec![d.commit()];
        for s in self.carriers(&d.commit()) {
            if let Some(sd) = self.store.get(&s)
                && sd.on == d.on
                && sd.aspect == d.aspect
                && sd.commit() != d.commit()
            {
                commits.push(sd.commit());
            }
        }
        commits
    }

    /// An own cover (spec/validity.md §2.4 Own cover): its path gave the role it needs just before its
    /// position, and a lowering that stands, signed as its author and not earlier, lists it.
    fn own_cover(&self, tl: &Look<'_>, d: &Fact) -> bool {
        matches!(d.class, FactClass::Snapshot { own: true })
            && d.hops.iter().all(|h| tl.has(h, d.needs, d.pos))
            && tl.p.named.of(&d.commit()).iter().map(|&s| tl.p.it(s)).any(|it| it.author == d.author && it.key >= d.pos && tl.lowers(it))
    }

    /// Valid for `r` by its path (spec/validity.md §2.1, §2.3).
    pub(super) fn by_path(&self, tl: &Look<'_>, d: &Fact, r: Role) -> bool {
        let class = match d.class {
            FactClass::Purge(_) => Class::Asked,
            FactClass::Plain | FactClass::Role => Class::Kept,
            FactClass::Snapshot { .. } | FactClass::Vouch(_) => Class::Listed,
        };
        d.well && (tl.upheld(&d.hops, d.pos, &Asks { names: &self.named_as(d), on: d.on, role: r, class }))
    }

    /// Whether `d` is valid (spec/validity.md §2).
    fn valid(&self, tl: &Look<'_>, d: &Fact) -> bool {
        self.by_path(tl, d, d.needs) || d.well && self.own_cover(tl, d)
    }

    fn verdict(&self, tl: &Look<'_>, d: &Fact) -> Content {
        if self.valid(tl, d) {
            Content::Valid
        } else if self.copied(tl, d) {
            Content::Copied
        } else {
            Content::Invalid
        }
    }

    pub(super) fn content(&self, tl: &Look<'_>, id: &WriteId) -> Option<Content> {
        Some(self.verdict(tl, &self.store.get(id)?))
    }

    /// The held snapshots carrying held commit `c`: none for a role commit, which no snapshot
    /// carries (spec/validity.md §2.4 Copies: role commits are never compacted).
    fn carriers(&self, c: &CommitId) -> Vec<WriteId> {
        if self.commits.contains(c) { vec![] } else { self.store.carrying(c) }
    }

    /// Carried by a valid snapshot of its thing and aspect.
    fn copied(&self, tl: &Look<'_>, d: &Fact) -> bool {
        self.carriers(&d.commit()).iter().any(|s| {
            self.store.get(s).is_some_and(|sd| sd.on == d.on && sd.aspect == d.aspect && sd.commit() != d.commit() && self.valid(tl, &sd))
        })
    }

    /// A held delta's hops and position.
    pub(super) fn rests(&self, id: &WriteId) -> Option<(Vec<Pair>, Key)> {
        self.store.get(id).map(|d| (d.hops, d.pos))
    }

    pub(super) fn ids(&self) -> Vec<WriteId> {
        self.store.all()
    }

    /// Commits a valid snapshot carries that no valid held delta of its thing and aspect is.
    pub(super) fn copies(&self, tl: &Look<'_>) -> BTreeSet<CommitId> {
        let mut out = BTreeSet::new();
        for id in self.store.all() {
            let Some(s) = self.store.get(&id) else { continue };
            let FactClass::Snapshot { .. } = &s.class else { continue };
            if !self.valid(tl, &s) {
                continue;
            }
            for c in self.store.carried(&id).iter().filter(|c| !self.commits.contains(*c)) {
                let valid_held = self.store.of_commit(c, Some(&s.on)).iter().filter_map(|n| self.store.get(n)).any(|d| d.aspect == s.aspect && self.valid(tl, &d));
                if !valid_held && *c != s.commit() {
                    out.insert(*c);
                }
            }
        }
        out
    }

    // ---- a purge request's right (spec/history.md §2 Holding a role), by point query ----

    /// The right request `q` holds: admin, and write, each as a delta of it needing that role is valid; a
    /// destruction, a closing part, admin alone, where it stands (spec/history.md §11 Destruction).
    fn right_fact(&self, tl: &Look<'_>, q: &Fact) -> Right {
        match q.class {
            FactClass::Purge(true) => {
                // one not held (a writer's check of its own): its path gives admin before it
                let admin = if tl.p.part(&q.id).is_some() { tl.applies(&q.id) } else { q.well && tl.upheld(&q.hops, q.pos, &Asks { names: &[], on: q.on, role: Role::Admin, class: Class::Asked }) };
                Right { admin, write: false }
            }
            FactClass::Purge(false) => Right { admin: self.by_path(tl, q, Role::Admin), write: self.by_path(tl, q, Role::Write) },
            _ => Right::default(),
        }
    }

    /// A held request's right, judged now (a point query along its path).
    pub(super) fn right_of(&self, tl: &Look<'_>, id: &WriteId) -> Option<Right> {
        let q = self.store.get(id).filter(|q| matches!(q.class, FactClass::Purge(_)))?;
        Some(self.right_fact(tl, &q))
    }

    /// The own covers that a lowering among `parts` (whose status changed) lists, by its author:
    /// such a cover's validity reads that lowering (spec/validity.md §2.4 Own cover).
    pub(super) fn own_listed(&self, p: &Parts, parts: &BTreeSet<WriteId>) -> BTreeSet<CommitId> {
        let mut out = BTreeSet::new();
        for (_, it) in parts.iter().filter_map(|id| p.part(id)).filter(|x| x.1.list.is_some()) {
            out.extend(self.store.own_covers(&it.author).into_iter().map(|w| w.0).filter(|c| it.names(c)));
        }
        out
    }

    /// The deltas `ch` reaches (`Changed`), and those a vouch among them names.
    pub(super) fn reached(&self, ch: &Changed) -> BTreeSet<WriteId> {
        let mut out: BTreeSet<WriteId> = ch.parts.iter().filter(|id| self.store.get(id).is_some()).copied().collect();
        for (e, k) in &ch.grants {
            out.extend(self.store.through(e, Bound::Excluded(*k), Bound::Unbounded));
        }
        for (e, k) in &ch.cuts {
            out.extend(self.store.through(e, Bound::Unbounded, Bound::Included(*k)));
        }
        for c in &ch.named {
            out.extend(self.store.of_commit(c, None));
        }
        let lists = out.iter().filter_map(|id| self.store.get(id)).filter_map(|f| if let FactClass::Vouch(l) = f.class { Some((l, f.on)) } else { None });
        let listed: Vec<WriteId> = lists.flat_map(|(l, on)| l.commits().iter().flat_map(|c| self.targets(c, on)).collect::<Vec<_>>()).collect();
        out.extend(listed);
        out
    }

    /// The held deltas on `on` a list entry `c` names: `c`'s own, and where `c` is a snapshot of
    /// `on`, those of its thing and aspect it carries.
    fn targets(&self, c: &CommitId, on: Tid) -> Vec<WriteId> {
        let own = self.store.of_commit(c, Some(&on));
        let mut out = own.clone();
        for s in own {
            let Some(sf) = self.store.get(&s) else { continue };
            let FactClass::Snapshot { .. } = &sf.class else { continue };
            for x in &self.store.carried(&s) {
                out.extend(self.store.of_commit(x, Some(&on)).into_iter().filter(|n| self.store.get(n).is_some_and(|d| d.aspect == sf.aspect)));
            }
        }
        out
    }
}

/// What `Facts::take` found, or `Facts::forget` let go.
#[derive(Default)]
pub(super) struct Taken {
    /// The role commits taken.
    pub role: Vec<CommitId>,
    pub deltas: Vec<WriteId>,
    /// Commits named by a list that came or went.
    pub listed: BTreeSet<CommitId>,
    /// The snapshots taken or forgotten, and those that came to carry a commit or stopped, each
    /// with the commits concerned.
    pub snapshots: Vec<(CommitId, Vec<CommitId>)>,
}
