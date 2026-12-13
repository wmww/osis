//! Content (spec/validity.md §2): a delta's validity derived at read from the walk's per-grant state,
//! its first points and what names the delta (notes/perm-paths.md, Content by point query).
//! Delta facts are read through the `Store` seam the engine backs with its store index
//! (notes/perm-paths.md, The delta-facts seam); in memory stay only role commits' facts and the
//! frontiers naming commits. Addenda validity is the one stored verdict, judged again for those
//! an update reached (notes/perm-paths.md, Addenda, by reach); a purge request's right is a point
//! query, as a delta's validity.

use super::path::shape;
use super::walk::{Counts, Key, Walk};
use super::{By, Changed, Commit, Content, DeltaClass, PartKind, Right, Status};
use crate::types::{Frontier, WriteId};
use osis_base::{Ak, CommitId, Holder, Role, Tid, Ts};
use osis_base::flat::{Map, Set, SetMap};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;
use std::sync::Arc;

/// A grant: (holder, target).
pub type Pair = (Holder, Tid);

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
    /// Its entries: per removal, the list.
    Addendum(BTreeMap<CommitId, Frontier>),
    /// A purge request; a destruction where true.
    Purge(bool),
}

impl FactClass {
    /// An addendum's listed commits, over all its entries (one listed by two, twice).
    fn listed(&self) -> impl Iterator<Item = &CommitId> {
        let entries = match self {
            FactClass::Addendum(es) => Some(es.values()),
            _ => None,
        };
        entries.into_iter().flatten().flat_map(|l| l.commits())
    }
}

/// The delta facts content reads, by point lookups (notes/perm-paths.md, The delta-facts seam):
/// `MemStore` keeps them in memory, the engine's timelines too. Its indexes follow
/// `put` and `remove`; the stored addenda verdicts are its too.
pub trait Store {
    /// Holds delta `f`: a snapshot's with the commits it carries.
    fn put(&mut self, f: Fact, carries: &[CommitId]);
    fn remove(&mut self, id: &WriteId) -> Option<Fact>;
    fn get(&self, id: &WriteId) -> Option<Fact>;
    /// The deltas of commit `c` (on thing `on`).
    fn of_commit(&self, c: &CommitId, on: Option<&Tid>) -> Vec<WriteId>;
    /// The addenda whose list holds `c`.
    fn listing(&self, c: &CommitId) -> Vec<WriteId>;
    /// The snapshots carrying `c`.
    fn carrying(&self, c: &CommitId) -> Vec<WriteId>;
    /// The commits snapshot `s` carries.
    fn carried(&self, s: &WriteId) -> Vec<CommitId>;
    /// Sets whether snapshot `s` carries `c`.
    fn carry(&mut self, s: &WriteId, c: CommitId, on: bool);
    /// The own covers signed by `author`.
    fn own_covers(&self, author: &Tid) -> Vec<WriteId>;
    /// The addenda with grant `e` on their path, positioned within (`from`, `to`).
    fn addenda_through(&self, e: &Pair, from: Bound<Key>, to: Bound<Key>) -> Vec<WriteId>;
    /// Every delta with grant `e` on its path, positioned within (`from`, `to`): the index that
    /// turns `Changed` into the deltas to judge again.
    fn through(&self, e: &Pair, from: Bound<Key>, to: Bound<Key>) -> Vec<WriteId>;
    fn valid_addendum(&self, id: &WriteId) -> bool;
    fn set_valid_addendum(&mut self, id: &WriteId, valid: bool);
    /// Every delta held (full readings: tests, forks).
    fn all(&self) -> Vec<WriteId>;
}

/// `Store` in memory.
#[derive(Clone, Default)]
pub struct MemStore {
    facts: Map<WriteId, Arc<Fact>>,
    by_commit_on: SetMap<(CommitId, Tid), WriteId>,
    listing: SetMap<CommitId, WriteId>,
    carrying: SetMap<CommitId, WriteId>,
    /// `carrying` by snapshot: one entry each way per (snapshot, commit it carries).
    carried: SetMap<WriteId, CommitId>,
    own: SetMap<Tid, WriteId>,
    addenda_on: SetMap<Pair, (Key, WriteId)>,
    through: SetMap<Pair, (Key, WriteId)>,
    valid: Set<WriteId>,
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
    /// Every index entry `f` has: (commit, thing), what it lists, its addenda grants, an own
    /// cover's author (what a snapshot carries follows `carry`).
    fn index(&mut self, f: &Fact, add: bool) {
        set(&mut self.by_commit_on, (f.commit(), f.on), f.id, add);
        for e in &f.hops {
            set(&mut self.through, *e, (f.pos, f.id), add);
        }
        match &f.class {
            FactClass::Addendum(_) => {
                for x in f.class.listed() {
                    set(&mut self.listing, *x, f.id, add);
                }
                for e in &f.hops {
                    set(&mut self.addenda_on, *e, (f.pos, f.id), add);
                }
            }
            FactClass::Snapshot { own } => {
                if *own {
                    set(&mut self.own, f.author, f.id, add);
                }
            }
            FactClass::Plain | FactClass::Role | FactClass::Purge(_) => {}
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
        self.valid.remove(id);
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
    fn listing(&self, c: &CommitId) -> Vec<WriteId> {
        self.listing.get(c).into_iter().flatten().copied().collect()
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
    fn addenda_through(&self, e: &Pair, from: Bound<Key>, to: Bound<Key>) -> Vec<WriteId> {
        in_range(&self.addenda_on, e, from, to)
    }
    fn through(&self, e: &Pair, from: Bound<Key>, to: Bound<Key>) -> Vec<WriteId> {
        in_range(&self.through, e, from, to)
    }
    fn valid_addendum(&self, id: &WriteId) -> bool {
        self.valid.contains(id)
    }
    fn set_valid_addendum(&mut self, id: &WriteId, valid: bool) {
        if valid {
            self.valid.insert(*id);
        } else {
            self.valid.remove(id);
        }
    }
    fn all(&self) -> Vec<WriteId> {
        self.facts.keys().copied().collect()
    }
}

/// What a held role commit is, for the addenda rule and own covers (content commits are the
/// store's alone).
#[derive(Clone)]
pub(super) struct CommitFacts {
    author: Tid,
    /// Its grant writes' frontiers.
    lists: Vec<(WriteId, Frontier)>,
}

#[derive(Clone)]
pub(super) struct Facts<S> {
    mint: Map<Tid, Holder>,
    /// The held role commits (a commit with a role-class part).
    commits: Map<CommitId, Arc<CommitFacts>>,
    /// Per commit, the frontiers (grant writes) naming it.
    named: SetMap<CommitId, WriteId>,
    pub store: S,
    pub counts: Counts,
}

impl<S: Store> Facts<S> {
    pub(super) fn new(records: &BTreeMap<Tid, Holder>, store: S) -> Facts<S> {
        Facts { mint: records.iter().map(|(t, h)| (*t, *h)).collect(), commits: Map::new(), named: SetMap::default(), store, counts: Counts::default() }
    }

    /// The grant writes whose list names commit `c`.
    fn named(&self, c: &CommitId) -> impl Iterator<Item = WriteId> + '_ {
        self.named.get(c).into_iter().flatten().copied()
    }

    /// A record that came: `t`'s record holder.
    pub(super) fn add_record(&mut self, t: Tid, admin: Holder) {
        self.mint.insert(t, admin);
    }

    /// A record that went.
    pub(super) fn remove_record(&mut self, t: &Tid) {
        self.mint.remove(t);
    }

    fn record(&self, e: Pair) -> bool {
        self.mint.get(&e.1) == Some(&e.0)
    }

    /// Whether commit `c` is held here (as a role commit, or by its deltas).
    pub(super) fn holds(&self, c: &CommitId) -> bool {
        self.commits.contains_key(c) || !self.store.of_commit(c, None).is_empty()
    }

    /// Entries kept in memory: role commits, the frontiers' names.
    pub(super) fn footprint(&self) -> u64 {
        (self.commits.len() + self.named.len()) as u64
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
            DeltaClass::Addendum { entries } => FactClass::Addendum(entries.clone()),
            DeltaClass::Purge { destroy } => FactClass::Purge(*destroy),
        };
        Fact { id, ts: c.ts, author: c.author, pos: Key::start(c.ts), on: p.on, aspect: d.aspect.clone(), needs: d.needs, class, hops: sh.hops, well: sh.well && purge_author }
    }

    /// The right part `ix` of `c`, a purge request, holds over the held set, held or not (`None`
    /// where it is no request).
    pub(super) fn judge_right(&self, tl: &Walk, c: &Commit, ix: u32, counts: &mut Counts) -> Option<Right> {
        let p = c.parts.get(usize::try_from(ix).ok()?)?;
        let PartKind::Delta(d) = &p.kind else { return None };
        let f = self.fact(c, WriteId(c.id, ix), p, d);
        matches!(f.class, FactClass::Purge(_)).then(|| self.right_fact(tl, &f, counts))
    }

    /// The verdict part `ix` of `c` has as a delta of the held set, held or not (a point query,
    /// as `content`; `None` where it is no delta). One not held is named by what is held, and
    /// an addendum's own vouching reads the held addenda's stored verdicts.
    pub(super) fn judge(&self, tl: &Walk, c: &Commit, ix: u32, counts: &mut Counts) -> Option<Content> {
        let p = c.parts.get(usize::try_from(ix).ok()?)?;
        let PartKind::Delta(d) = &p.kind else { return None };
        let f = self.fact(c, WriteId(c.id, ix), p, d);
        Some(match self.valid(tl, &f, counts) {
            Some(b) => Content::Valid(b),
            None if self.copied(tl, &f, counts) => Content::Copied,
            None => Content::Invalid,
        })
    }

    /// Takes in new commits (the walks took their grant-class parts). Returns the new deltas, the
    /// snapshots with what each carries, and the addenda that arrived.
    pub(super) fn take(&mut self, commits: &[&Commit]) -> Taken {
        let mut out = Taken::default();
        for c in commits {
            let mut cf = CommitFacts { author: c.author, lists: vec![] };
            let mut role = false;
            let mut facts = vec![];
            for (ix, p) in (0u32..).zip(c.parts.iter()) {
                let id = WriteId(c.id, ix);
                match &p.kind {
                    PartKind::Grant(ew) => {
                        role = true;
                        if let Some(f) = &ew.frontier {
                            cf.lists.push((id, f.clone()));
                        }
                    }
                    PartKind::Delta(d) => {
                        let f = self.fact(c, id, p, d);
                        role |= matches!(f.class, FactClass::Role);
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
            // an addendum written by a role commit is no addendum: it names nothing
            for (f, carries) in facts {
                if !role && matches!(f.class, FactClass::Addendum(..)) {
                    out.addenda.push(f.id);
                }
                self.store.put(f, carries.commits());
            }
            if role {
                for (id, f) in &cf.lists {
                    for x in f.commits() {
                        self.named.insert(*x, *id);
                    }
                }
                self.commits.insert(c.id, Arc::new(cf));
            }
        }
        out
    }

    /// Forgets held commits: each delta leaves the store (no verdict was stored but an
    /// addendum's); a frontier or an addendum forgotten changes what names the commits it
    /// listed, which `listed` reports, a snapshot those it carried (`snapshots`). Work: per
    /// delta its path and lists.
    pub(super) fn forget(&mut self, commits: &[CommitId]) -> Taken {
        let mut out = Taken::default();
        for c in commits {
            if let Some(cf) = self.commits.remove(c) {
                for (id, f) in &cf.lists {
                    for x in f.commits() {
                        self.named.remove(x, id);
                        out.listed.insert(*x);
                    }
                }
            }
            for id in self.store.of_commit(c, None) {
                let carried = self.store.carried(&id);
                let Some(f) = self.store.remove(&id) else { continue };
                match &f.class {
                    FactClass::Addendum(_) => out.listed.extend(f.class.listed()),
                    FactClass::Snapshot { .. } => out.snapshots.push((*c, carried)),
                    _ => {}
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

    /// Whether a held list names commit `c`: a frontier or an addendum.
    pub(super) fn in_a_list(&self, c: &CommitId) -> bool {
        self.named(c).next().is_some() || !self.addenda_listing(c).is_empty()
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

    /// Whether `f` is an addendum: one of a content commit.
    fn is_addendum(&self, f: &Fact) -> bool {
        matches!(f.class, FactClass::Addendum(..)) && !self.commits.contains_key(&f.commit())
    }

    /// The addenda listing commit `c`.
    fn addenda_listing(&self, c: &CommitId) -> Vec<WriteId> {
        self.store.listing(c).into_iter().filter(|a| !self.commits.contains_key(&a.0)).collect()
    }

    /// The namers of delta `d`: the frontiers and addenda listing its commit, or a snapshot of
    /// its thing and aspect carrying it.
    fn namers(&self, d: &Fact, counts: &mut Counts) -> Vec<Namer> {
        let mut out = vec![];
        for c in self.named_as(d, counts) {
            out.extend(self.named(&c).map(Namer::Write));
            out.extend(self.addenda_listing(&c).into_iter().map(Namer::Addendum));
        }
        counts.content += out.len() as u64;
        out
    }

    /// The commits a list names `d` by: its own, and those of the snapshots on its thing and
    /// aspect carrying it (spec/validity.md §2.6 Copies).
    fn named_as(&self, d: &Fact, counts: &mut Counts) -> Vec<CommitId> {
        let mut commits = vec![d.commit()];
        for s in self.carriers(&d.commit()) {
            counts.content += 1;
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

    /// Whether `id` is an applied cut, below `r`, of a grant of `hops`: that grant and its key.
    fn cut_on(tl: &Walk, id: &WriteId, r: Role, hops: &[Pair]) -> Option<(Pair, Key)> {
        tl.applied_write(id).filter(|(e, a)| a.cuts(r) && hops.contains(e)).map(|(e, a)| (e, a.key))
    }

    /// (a): every hop gives `r` just before the delta's position and no cut of its path below
    /// `r` is ordered at or after it.
    fn holds_role(&self, tl: &Walk, d: &Fact, r: Role, counts: &mut Counts) -> bool {
        d.hops.iter().all(|&(h, t)| {
            counts.content += 1;
            tl.role_before(&h, &t, &d.pos) >= Some(r) && tl.last_cut(&h, &t, r).is_none_or(|k| k < d.pos)
        })
    }

    /// The grant writes answering `d` (spec/validity.md §2.1 Content): those whose frontier names its commit,
    /// and with `addenda` the removal parts a valid addendum naming it vouches against. Each answers its own cut, and where it took down a re-grant its hop's earlier cuts (`upheld`).
    fn answered(&self, tl: &Walk, d: &Fact, addenda: bool, counts: &mut Counts) -> BTreeSet<WriteId> {
        let mut out = BTreeSet::new();
        for n in self.namers(d, counts) {
            match n {
                Namer::Write(id) => {
                    out.insert(id);
                }
                Namer::Addendum(a) if addenda && self.store.valid_addendum(&a) => {
                    if let Some(ad) = self.store.get(&a) {
                        out.extend(self.vouches(tl, &ad, d, counts));
                    }
                }
                Namer::Addendum(_) => {}
            }
        }
        out
    }

    /// Whether `d` is upheld for `r` against every cut of its path below `r` (spec/validity.md §2.1 Content):
    /// per hop, every cut ordered at or after it (read: as `holds_role`) is answered, and the hop
    /// gives `r` just before it, or its last write before it is an answered cut that the hop gave
    /// `r` just before, read at `d`'s `ts`. A cut is answered by its own answer or by a later
    /// cut of its hop answering `d` that took down a re-grant: valid as if the cuts answering it
    /// had not cut it, the others standing.
    fn upheld(tl: &Walk, d: &Fact, r: Role, answered: &BTreeSet<WriteId>, counts: &mut Counts) -> bool {
        d.hops.iter().all(|&(h, t)| {
            counts.content += 1;
            let later = tl.cuts_from(&h, &t, r, &d.pos);
            counts.content += later.len() as u64;
            // the last answered cut that took down a re-grant (the hop gave `r` untimed just before
            // it) answers every cut of the hop before it: its remover read `d` re-granted
            let regrant = |c: &WriteId| {
                tl.applied_write(c).is_some_and(|(_, a)| a.before.is_some_and(|v| v.role >= r && v.until.is_none()) && !tl.shut_before(&h, &t, &a.key, a.key.ts))
            };
            let Some(last) = later.iter().rposition(|c| answered.contains(c) && regrant(c)) else {
                return later.iter().all(|c| answered.contains(c)) && Self::gave(tl, d, r, |id| answered.contains(id), (h, t));
            };
            later.iter().skip(last).all(|c| answered.contains(c)) && Self::gave(tl, d, r, |_| true, (h, t))
        })
    }

    /// Whether hop `e` of `d` gave `r` just before it, or its last write before it is a cut
    /// `answered` that the hop gave `r` just before, read at `d`'s `ts` (`upheld`).
    fn gave(tl: &Walk, d: &Fact, r: Role, answered: impl Fn(&WriteId) -> bool, (h, t): Pair) -> bool {
        tl.role_before(&h, &t, &d.pos) >= Some(r) || (!tl.shut_before(&h, &t, &d.pos, d.pos.ts) && tl.last_before(&h, &t, &d.pos).is_some_and(|(id, a)| a.cuts(r) && answered(&id) && a.before.filter(|v| v.alive_at(Some(d.pos.ts))).map(|v| v.role) >= Some(r)))
    }

    /// (b): it is upheld against every cut of its path below `r`, each answered by its own
    /// frontier.
    fn listed(&self, tl: &Walk, d: &Fact, r: Role, counts: &mut Counts) -> bool {
        let answered = self.answered(tl, d, false, counts);
        !answered.is_empty() && Self::upheld(tl, d, r, &answered, counts)
    }

    /// Whether the delta is plain content, which alone an addendum may vouch for (spec/validity.md
    /// §2.3): a plain delta of a content commit carrying no purge request; no addendum.
    fn vouchable(&self, d: &Fact) -> bool {
        matches!(d.class, FactClass::Plain)
            && !self.commits.contains_key(&d.commit())
            && !self.store.of_commit(&d.commit(), None).iter().any(|id| self.store.get(id).is_some_and(|f| matches!(f.class, FactClass::Purge(_))))
    }

    /// The cuts of `d`'s path addendum `a` (assumed valid) vouches against for `d` (spec/validity.md §2.3
    /// Addenda): its removal's parts cutting the path below what `d` needs, ordered after `d` and
    /// before `a`, where its other conditions hold.
    fn vouches(&self, tl: &Walk, a: &Fact, d: &Fact, counts: &mut Counts) -> Vec<WriteId> {
        let FactClass::Addendum(entries) = &a.class else { return vec![] };
        if a.on != d.on || a.author == d.author || !self.vouchable(d) || !d.well {
            return vec![];
        }
        let need = d.needs.max(Role::Write);
        let path = a.hops.iter().all(|(h, t)| {
            counts.content += 1;
            tl.role_before(h, t, &a.pos) >= Some(need)
        });
        if !path {
            return vec![];
        }
        // each entry naming `d`, against its own removal
        let named = self.named_as(d, counts);
        let removals = entries.iter().filter(|(_, l)| named.iter().any(|c| l.commits().binary_search(c).is_ok())).map(|(r, _)| r);
        removals.flat_map(|r| tl.parts_of(r)).filter(|id| Self::cut_on(tl, id, d.needs, &d.hops).is_some_and(|(_, k)| k >= d.pos && k < a.pos)).collect()
    }

    /// (d): its path is re-granted for `r` and it is positioned after the latest of each grant's
    /// first applied write giving `r` (a record grant: from the start).
    fn regranted(&self, tl: &Walk, d: &Fact, r: Role, counts: &mut Counts) -> bool {
        let mut bound: Option<Key> = None;
        for &(h, t) in &d.hops {
            counts.content += 1;
            if tl.final_of(&h, &t) < Some(r) {
                return false;
            }
            if !self.record((h, t)) {
                let Some(k) = tl.first_point(&h, &t, r) else { return false };
                bound = Some(bound.map_or(k, |b| b.max(k)));
            }
        }
        bound.is_none_or(|b| d.pos > b)
    }

    /// An own cover (spec/validity.md §2.6 Own cover): its path gave the role it needs just before its
    /// position, and an explicit lowering the timeline applies, signed by its author, ordered at
    /// or after it, lists it.
    fn own_cover(&self, tl: &Walk, d: &Fact, counts: &mut Counts) -> bool {
        let FactClass::Snapshot { own: true, .. } = d.class else { return false };
        let gave = d.hops.iter().all(|(h, t)| {
            counts.content += 1;
            tl.role_before(h, t, &d.pos) >= Some(d.needs)
        });
        gave && self.named(&d.commit()).any(|w| {
            let w = &w;
            counts.content += 1;
            tl.applied_write(w).is_some_and(|(_, a)| a.explicit && a.key.author == d.author && a.key >= d.pos && a.value.filter(|v| v.alive_at(Some(a.key.ts))).map(|v| v.role) < Some(Role::Admin))
        })
    }

    /// Valid by (a), (b) or (d), an own cover by its removal, addenda aside.
    fn base(&self, tl: &Walk, d: &Fact, counts: &mut Counts) -> Option<By> {
        if !d.well {
            None
        } else if self.holds_role(tl, d, d.needs, counts) {
            Some(By::Held)
        } else if self.listed(tl, d, d.needs, counts) {
            Some(By::Listed)
        } else if self.regranted(tl, d, d.needs, counts) {
            Some(By::Regranted)
        } else if self.own_cover(tl, d, counts) {
            Some(By::OwnCover)
        } else {
            None
        }
    }

    /// Valid, and by what (spec/validity.md §2: held, listed, vouched for by a valid addendum, re-granted).
    fn valid(&self, tl: &Walk, d: &Fact, counts: &mut Counts) -> Option<By> {
        match self.base(tl, d, counts) {
            Some(By::Regranted) | None if self.vouched(tl, d, counts) => Some(By::Vouched),
            b => b,
        }
    }

    /// It is upheld against every cut of its path, each answered by its own list or by a valid
    /// addendum vouching against it.
    fn vouched(&self, tl: &Walk, d: &Fact, counts: &mut Counts) -> bool {
        if !self.vouchable(d) {
            return false;
        }
        let lists = self.answered(tl, d, false, counts);
        let answered = self.answered(tl, d, true, counts);
        answered.len() > lists.len() && Self::upheld(tl, d, d.needs, &answered, counts)
    }

    pub(super) fn content(&self, tl: &Walk, id: &WriteId, counts: &mut Counts) -> Option<Content> {
        let d = self.store.get(id)?;
        Some(match self.valid(tl, &d, counts) {
            Some(b) => Content::Valid(b),
            None if self.copied(tl, &d, counts) => Content::Copied,
            None => Content::Invalid,
        })
    }

    /// The held snapshots carrying held commit `c`: none for a role commit, which no snapshot
    /// carries (spec/validity.md §2.6 Copies: role commits are never compacted).
    fn carriers(&self, c: &CommitId) -> Vec<WriteId> {
        if self.commits.contains_key(c) { vec![] } else { self.store.carrying(c) }
    }

    /// Carried by a valid snapshot of its thing and aspect.
    fn copied(&self, tl: &Walk, d: &Fact, counts: &mut Counts) -> bool {
        self.carriers(&d.commit()).iter().any(|s| {
            counts.content += 1;
            self.store.get(s).is_some_and(|sd| sd.on == d.on && sd.aspect == d.aspect && sd.commit() != d.commit() && self.valid(tl, &sd, counts).is_some())
        })
    }

    /// A held delta's hops and position.
    pub(super) fn rests(&self, id: &WriteId) -> Option<(Vec<Pair>, Key)> {
        self.store.get(id).map(|d| (d.hops, d.pos))
    }

    /// What names a held delta: the addenda listing its commit (or a snapshot carrying it), the
    /// snapshots of its thing and aspect carrying it.
    pub(super) fn naming(&self, id: &WriteId) -> Vec<WriteId> {
        let Some(d) = self.store.get(id) else { return vec![] };
        let mut out: Vec<WriteId> = vec![];
        for n in self.namers(&d, &mut Counts::default()) {
            if let Namer::Addendum(a) = n {
                out.push(a);
            }
        }
        out.extend(self.carriers(&d.commit()).into_iter().filter(|s| self.store.get(s).is_some_and(|sd| sd.on == d.on && sd.aspect == d.aspect)));
        out
    }

    pub(super) fn ids(&self) -> Vec<WriteId> {
        self.store.all()
    }

    /// Commits a valid snapshot carries that no valid held delta of its thing and aspect is.
    pub(super) fn copies(&self, tl: &Walk, counts: &mut Counts) -> BTreeSet<CommitId> {
        let mut out = BTreeSet::new();
        for id in self.store.all() {
            let Some(s) = self.store.get(&id) else { continue };
            let FactClass::Snapshot { .. } = &s.class else { continue };
            if self.valid(tl, &s, counts).is_none() {
                continue;
            }
            for c in self.store.carried(&id).iter().filter(|c| !self.commits.contains_key(*c)) {
                let valid_held = self.store.of_commit(c, Some(&s.on)).iter().filter_map(|n| self.store.get(n)).any(|d| d.aspect == s.aspect && self.valid(tl, &d, counts).is_some());
                if !valid_held && *c != s.commit() {
                    out.insert(*c);
                }
            }
        }
        out
    }

    // ---- a purge request's right (spec/history.md §2 Holding a role), by point query ----

    /// Whether request `q` holds role `r` (spec/history.md §2 Holding a role): exactly where a delta of it
    /// needing `r` would be valid by (a), (b) or (d), no addendum vouching; a destruction alike.
    fn holds_right(&self, tl: &Walk, q: &Fact, r: Role, counts: &mut Counts) -> bool {
        q.well && (self.holds_role(tl, q, r, counts) || self.listed(tl, q, r, counts) || self.regranted(tl, q, r, counts))
    }

    /// The right request `q` holds: admin, and write; a destruction, a closing part, holds the
    /// `admin` right alone, where the walk applies it (spec/history.md §11 Destruction).
    fn right_fact(&self, tl: &Walk, q: &Fact, counts: &mut Counts) -> Right {
        let FactClass::Purge(destroy) = q.class else { return Right::default() };
        if destroy {
            // one the walk does not hold (a writer's check of its own): its path gives admin before it
            let admin = match tl.status(&q.id) {
                Some(s) => s == Status::Applied,
                None => q.well && self.holds_role(tl, q, Role::Admin, counts),
            };
            return Right { admin, write: false };
        }
        Right { admin: self.holds_right(tl, q, Role::Admin, counts), write: self.holds_right(tl, q, Role::Write, counts) }
    }

    /// A held request's right, judged now (a point query along its path).
    pub(super) fn right_of(&self, tl: &Walk, id: &WriteId, counts: &mut Counts) -> Option<Right> {
        let q = self.store.get(id).filter(|q| matches!(q.class, FactClass::Purge(_)))?;
        Some(self.right_fact(tl, &q, counts))
    }

    /// The own covers that a lowering among `parts` (whose status changed) lists, by its author:
    /// such a cover's validity reads that lowering (spec/validity.md §2.6 Own cover).
    pub(super) fn own_listed(&self, parts: &BTreeSet<WriteId>) -> BTreeSet<CommitId> {
        let mut out = BTreeSet::new();
        for id in parts {
            let Some(cf) = self.commits.get(&id.0).filter(|cf| cf.lists.iter().any(|(w, _)| w == id)) else { continue };
            for s in self.store.own_covers(&cf.author) {
                if self.store.get(&s).is_some() && self.named(&s.0).any(|n| n == *id) {
                    out.insert(s.0);
                }
            }
        }
        out
    }

    // ---- addenda, by reach ----

    /// Judges again the addenda an update reached (notes/perm-paths.md, Addenda, by reach): those
    /// `ch` reaches as it reaches any delta (a grant of its path in `grants` before its position,
    /// in `cuts` at or after it, in `regrant`; its commit in `named`) and those `fresh`. No
    /// addendum vouches for an addendum (spec/validity.md §2.3), so each is judged by (a), (b), (d)
    /// or as an own cover alone. The addenda whose validity changed.
    pub(super) fn addenda_update(&mut self, tl: &Walk, ch: &Changed, fresh: &[WriteId]) -> BTreeSet<WriteId> {
        let mut counts = Counts::default();
        let mut f: BTreeSet<WriteId> = fresh.iter().copied().collect();
        for (e, k) in &ch.grants {
            f.extend(self.store.addenda_through(e, Bound::Excluded(*k), Bound::Unbounded));
        }
        for (e, k) in &ch.cuts {
            f.extend(self.store.addenda_through(e, Bound::Unbounded, Bound::Included(*k)));
        }
        for e in &ch.regrant {
            f.extend(self.store.addenda_through(e, Bound::Unbounded, Bound::Unbounded));
        }
        for c in &ch.named {
            f.extend(self.store.of_commit(c, None).into_iter().filter(|id| self.store.get(id).is_some_and(|x| self.is_addendum(&x))));
        }
        let mut out = BTreeSet::new();
        for a in f {
            counts.addenda += 1;
            let Some(d) = self.store.get(&a).filter(|d| self.is_addendum(d)) else { continue };
            let now = self.base(tl, &d, &mut counts).is_some();
            if now != self.store.valid_addendum(&a) {
                self.store.set_valid_addendum(&a, now);
                out.insert(a);
            }
        }
        self.counts.add(&counts);
        out
    }

    /// The deltas `ch` reaches whose validity may have moved (a hop in `grants` before its
    /// position, in `cuts` at or after it, in `regrant`; its commit in `named`; reported in
    /// `parts`), and those an addendum reported names: an addendum is the one namer validity
    /// reads (a snapshot moves copies alone).
    pub(super) fn reached(&self, ch: &Changed) -> BTreeSet<WriteId> {
        let mut out: BTreeSet<WriteId> = BTreeSet::new();
        for (e, k) in &ch.grants {
            out.extend(self.store.through(e, Bound::Excluded(*k), Bound::Unbounded));
        }
        for (e, k) in &ch.cuts {
            out.extend(self.store.through(e, Bound::Unbounded, Bound::Included(*k)));
        }
        for e in &ch.regrant {
            out.extend(self.store.through(e, Bound::Unbounded, Bound::Unbounded));
        }
        for c in &ch.named {
            out.extend(self.store.of_commit(c, None));
        }
        for id in &ch.parts {
            let Some(f) = self.store.get(id) else { continue };
            out.insert(*id);
            for c in f.class.listed() {
                out.extend(self.targets(c, f.on));
            }
        }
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

/// Who names a commit in a list.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Namer {
    Write(WriteId),
    Addendum(WriteId),
}

/// What `Facts::take` found, or `Facts::forget` let go.
#[derive(Default)]
pub(super) struct Taken {
    pub deltas: Vec<WriteId>,
    /// Commits whose namers changed: listed by an addendum or a frontier that went or was read
    /// further.
    pub listed: BTreeSet<CommitId>,
    /// The snapshots taken or forgotten, and those that came to carry a commit or stopped, each
    /// with the commits concerned.
    pub snapshots: Vec<(CommitId, Vec<CommitId>)>,
    /// The new addenda.
    pub addenda: Vec<WriteId>,
}
