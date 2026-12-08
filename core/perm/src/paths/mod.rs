//! The permission walk along stated paths (notes/perm-paths.md;
//! spec/permissions.md §1, §2, spec/validity.md §1, §2, spec/history.md §2): every grant-class part (a grant write)
//! is judged along the one path its commit states for its thing, in key order, each lowering
//! judged once; every delta is judged along its path by point queries on the walk, and a purge
//! request's right as a delta of
//! it needing each role its class needs, so whether a delta is purged is a reading too (§2). Not
//! yet called by the engine (A1 steps 2 and 3 wire it in).
//!
//! The input is plain structs, independent of the header's types; the output is per part
//! (`Status`, `Content`), per delta and copy (purged), per request (its right,
//! what it could hold), per grant (history, point queries, final values), the trusted writes left
//! void, the dispute set and, per update, `Changed`.

mod content;
mod path;
mod walk;

use crate::types::{Grant, Frontier, WriteId};
use osis_base::{Ak, CommitId, Holder, PurgeBy, Role, SignKey, Tid, Ts};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub use content::{Fact, FactClass, Holding, MemStore, NameKey, Pair, Store};
pub use walk::{Applied, Counts, History, Key, Way};
pub use path::Mint;

/// The grants a part signed by `key` as `signer` on `on` along `path` (hops `direct` marked) rests
/// on, its key hop first, as the walk reads them (spec/permissions.md §1.4 Hops); `holder` for an
/// grant write, `grant_class` for a grant-class part. None where its path is not well formed, and
/// none for a key lowering its own grant. `mint` holds each known record's holder: its mint
/// admin, or the key it holds.
#[allow(clippy::too_many_arguments)]
pub fn hops(mint: &(impl Mint + ?Sized), key: SignKey, signer: Tid, path: &[Tid], direct: osis_base::format::PathMarks, on: Tid, holder: Option<Holder>, grant_class: bool) -> Vec<(Holder, Tid)> {
    path::shape(mint, key, signer, path, direct, on, holder, grant_class).hops
}

/// A held commit's parts.
#[derive(Clone, Debug)]
pub struct Commit {
    pub id: CommitId,
    pub ts: Ts,
    /// The thing it is signed as.
    pub signer: Tid,
    /// The key that signed it: its key hop is (key, author) (spec/permissions.md §1.2).
    pub key: SignKey,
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
    /// A closing part (spec/permissions.md §1.5 Close): an un-making, or a request on `created.0`.
    pub fn closes(&self) -> bool {
        matches!(self, PartKind::Close | PartKind::Delta(Delta { class: DeltaClass::Purge { names: Names::Destroy }, .. }))
    }
}

/// A lowering's list (spec/validity.md §1.8 The list) by leaf: per thing, the commits its leaf names. An
/// entry in thing t's leaf names its commit's parts on t alone, so a reader holding t's leaf alone
/// reads it as a node holding every leaf (notes/reference-models.md, evidence 24). A single list
/// naming commits whole (A1's header field) is the leaf of every thing those commits write.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    leaves: BTreeMap<Tid, Frontier>,
    /// Commits named whole: every part of each, on whatever thing (a header's one frontier).
    whole: Frontier,
}

impl List {
    /// The list of entries (thing, commit).
    pub fn new(entries: impl IntoIterator<Item = (Tid, CommitId)>) -> List {
        let mut by: BTreeMap<Tid, BTreeSet<CommitId>> = BTreeMap::new();
        for (t, c) in entries {
            by.entry(t).or_default().insert(c);
        }
        List { leaves: by.into_iter().map(|(t, cs)| (t, Frontier::new(cs))).collect(), whole: Frontier::default() }
    }

    /// The list naming every part of each commit of `frontier`, on whatever thing.
    pub fn whole(frontier: Frontier) -> List {
        List { leaves: BTreeMap::new(), whole: frontier }
    }

    /// Whether it names `commit`'s parts on `on`: it names the commit whole, or its leaf of `on`
    /// lists it.
    pub fn names(&self, commit: &CommitId, on: &Tid) -> bool {
        self.whole.covers(commit) || self.leaves.get(on).is_some_and(|f| f.covers(commit))
    }

    /// Its entries: (thing, commit) per leaf entry, (none, commit) for a commit named whole.
    pub fn keys(&self) -> impl Iterator<Item = (Option<Tid>, CommitId)> + '_ {
        self.leaves.iter().flat_map(|(t, f)| f.commits().iter().map(|c| (Some(*t), *c))).chain(self.whole.commits().iter().map(|c| (None, *c)))
    }
}

/// A write on `holder`'s grant: a `roles.0` write, or a `signers.0` write on a key's.
#[derive(Clone, Debug, PartialEq)]
pub struct GrantWrite {
    pub holder: Holder,
    /// `None`: a removal.
    pub value: Option<Grant>,
    /// A removal of another holder's grant with none that is no self-removal is a finalize.
    pub frontier: Option<Arc<List>>,
}

/// A delta judged as content (spec/validity.md §2).
#[derive(Clone, Debug, PartialEq)]
pub struct Delta {
    pub aspect: Ak,
    /// The role its aspect needs: write; admin for an admin-only aspect, `keys.0`,
    /// `secrets.0` and a snapshot carrying one (spec/validity.md §2.6, Compaction snapshot).
    pub needs: Role,
    /// Its purge author: an index into its members [author, A1..Ak, the thing] (spec/history.md
    /// §2 Purge author); past them, bad input.
    pub purge_author: u32,
    pub purge_by: PurgeBy,
    pub class: DeltaClass,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DeltaClass {
    /// A content commit's delta.
    Plain,
    /// A role-class delta judged like content (`secrets.0`, `keys.0`, `actor.0`, spec/validity.md §1.1).
    RoleClass,
    /// A compaction snapshot's delta, carrying copies of these commits' writes on its thing and
    /// aspect; a list naming the snapshot names them (spec/validity.md §2.6 Copies). `stated`: what it
    /// states of each carried commit (spec/crdt.md §8 `Facts`), read for a copy whose commit is not
    /// held (spec/history.md §8 Without the header); `own`: marked as its author's own cover (spec/validity.md §2.6 Own cover).
    Snapshot { carries: Frontier, stated: BTreeMap<CommitId, Stated>, own: bool },
    /// The `addenda.0` entries its delta creates (spec/validity.md §2.3 Addenda), each an addendum: per
    /// removal its key names, the list its value holds.
    Addendum { entries: BTreeMap<CommitId, Frontier> },
    /// A purge request on this part's thing (spec/history.md §8 Purge), naming deltas of its aspect (a
    /// destruction: of every aspect): an edit, judged as a delta along its path.
    Purge { names: Names },
}

/// What a purge request names on its thing (spec/history.md §8 Purge; spec/wire.md §4 field 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Names {
    /// The deltas of its aspect stamped before it whose purge author is exactly this thing.
    Author(Tid),
    /// Every delta of its aspect stamped before it.
    Aspect,
    /// This commit's delta of its aspect, stamped before it.
    Commit(CommitId),
    /// A destruction (a request on `created.0`): every delta of the thing, whatever its aspect and
    /// `ts`, by the `admin` right alone.
    Destroy,
}

/// What a snapshot states of a commit it carries (spec/crdt.md §8 `Facts`): its stamp, purge
/// author and purge-by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stated {
    pub ts: Ts,
    pub purge_author: Tid,
    pub purge_by: PurgeBy,
}

/// A purge request's description of what it names (its thing, aspect, selector and stamp): the
/// engine finds the deltas and copies it covers in its own index (`Scope::covers`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Scope {
    pub on: Tid,
    pub aspect: Ak,
    pub names: Names,
    pub ts: Ts,
}

impl Scope {
    /// Whether it names the delta (or copy) of `commit` on `on`'s `aspect` stamped `ts` with
    /// purge author `author` (spec/history.md §8 Purge: by author exactly that author's, by aspect every one, by
    /// commit that one, each stamped before it; a destruction every delta of the thing).
    pub fn covers(&self, on: &Tid, aspect: &Ak, ts: Ts, commit: &CommitId, author: Option<&Tid>) -> bool {
        *on == self.on
            && match &self.names {
                Names::Destroy => true,
                n => {
                    *aspect == self.aspect
                        && ts < self.ts
                        && match n {
                            Names::Author(a) => author == Some(a),
                            Names::Commit(c) => c == commit,
                            Names::Aspect | Names::Destroy => true,
                        }
                }
            }
    }
}

/// The right a purge request holds (spec/history.md §2 Holding a role): admin, and write, each judged as a
/// delta of it needing that role (a later cut below write that its list leaves out takes write
/// alone where a cut below admin listing it keeps admin). A destruction holds admin alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Right {
    pub admin: bool,
    pub write: bool,
}

impl Right {
    pub fn any(self) -> bool {
        self.admin || self.write
    }
}

/// What the settled walk did with a grant-class part.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Applied,
    /// Applied as a may-grant grant (spec/permissions.md §2.3).
    MayGrant,
    /// A lowering judged void: its drops would take its authority.
    Void,
    /// In D: put in question by a lowering, or a trusted write's seed.
    Dropped,
    /// Held, applying in no pass.
    Unapplied,
}

/// A delta's verdict (spec/validity.md §2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Content {
    Valid(By),
    /// Not valid, but shown by a valid snapshot's copy (spec/validity.md §2.6 Copies).
    Copied,
    Invalid,
}

/// Why a delta is valid, the first that holds in the spec's order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum By {
    /// Its path gives the role just before it and no cut of it follows.
    Held,
    /// A cut's list names it.
    Listed,
    /// A valid addendum vouches for it.
    Vouched,
    /// Its path is re-granted.
    Regranted,
    /// An own cover whose writer's applied lowering lists it (spec/validity.md §2.6 Own cover).
    OwnCover,
}

/// What an update changed. A delta's verdict can change only where: it is in `parts` (new), an
/// grant of its path is in `grants` at a key before its position, in `cuts` at a key at or after
/// it, or in `regrant`, its commit is in `named`, or an addendum in `parts` names it; and
/// between `Content::Copied` and `Content::Invalid` alone where its commit is in `carried`.
/// Whether a delta or copy is purged changes only where it is new, a `purges` scope covers it,
/// or (a copy) a snapshot carrying it changed its verdict.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changed {
    /// Grant-class parts whose status changed, every new part, addenda whose validity changed.
    pub parts: BTreeSet<WriteId>,
    /// Per grant (holder, target), the earliest key from which its history changed.
    pub grants: BTreeMap<(Holder, Tid), Key>,
    /// Per grant, the latest key of a cut added or removed.
    pub cuts: BTreeMap<(Holder, Tid), Key>,
    /// Edges whose final role or first point (spec/validity.md §2.5 Re-grant) changed.
    pub regrant: BTreeSet<(Holder, Tid)>,
    /// Commits whose namers changed: listed by a frontier or an addendum that went or was read
    /// further, carried by a snapshot a held list names that came, went or changed what it
    /// carries; an own cover a lowering of its author lists whose status changed.
    pub named: BTreeSet<CommitId>,
    /// Commits, none in `named`, that a snapshot no held list names came or went carrying: a
    /// list alone reads what a snapshot carries for validity (spec/validity.md §2.6 Copies),
    /// so each can only have turned a copy or stopped being one. A reader holding a copy
    /// invalid judges none of them again.
    pub carried: BTreeSet<CommitId>,
    /// What the requests whose right changed, arrived holding one or went name (spec/history.md §2): a
    /// description, never a list of deltas.
    pub purges: BTreeSet<Scope>,
    /// Of `parts`, the grant-class parts the walk applied before the update.
    pub was_applied: BTreeSet<WriteId>,
    /// Things whose close by a closing part moved (spec/permissions.md §1.5 Close).
    pub closes: BTreeSet<Tid>,
}

impl Changed {
    /// Adds what a second update of one reading changed to the first's (`Timeline::update`
    /// reads the sum: `Paths::reached` goes through each grant's `grants` and `cuts` keys).
    pub fn add(&mut self, o: Changed) {
        let had = self.parts.clone();
        self.parts.extend(o.parts);
        for (e, k) in o.grants {
            let at = self.grants.entry(e).or_insert(k);
            *at = (*at).min(k);
        }
        for (e, k) in o.cuts {
            let at = self.cuts.entry(e).or_insert(k);
            *at = (*at).max(k);
        }
        self.regrant.extend(o.regrant);
        self.named.extend(o.named);
        self.carried.extend(o.carried);
        self.carried.retain(|c| !self.named.contains(c));
        self.purges.extend(o.purges);
        self.closes.extend(o.closes);
        // applied before the first update: the second's reading before is the first's after
        self.was_applied.extend(o.was_applied.into_iter().filter(|p| !had.contains(p)));
    }
}

/// The walk over a held set of commits, under a trust set, reading delta facts through `S`.
#[derive(Clone)]
pub struct Paths<S: Store = MemStore> {
    /// The walk, the timeline.
    timeline: walk::Walk,
    trust: osis_base::flat::Set<WriteId>,
    facts: content::Facts<S>,
}

impl Paths<MemStore> {
    /// An empty held set over `records` (each thing to its record's holder: its mint admin or its key) and `trust`, delta facts in memory.
    pub fn new(records: &BTreeMap<Tid, Holder>, trust: BTreeSet<WriteId>) -> Paths {
        Paths::with_store(records, trust, MemStore::default())
    }

    /// As `new`, every part walked in one component. A test mode: the walk by components must
    /// read exactly as this (notes/perm-paths.md, Components).
    pub fn single(records: &BTreeMap<Tid, Holder>, trust: BTreeSet<WriteId>) -> Paths {
        let mut p = Paths::new(records, trust);
        p.timeline = walk::Walk::new(records, true);
        p
    }

    /// The settled walk of `commits` from scratch.
    pub fn evaluate(records: &BTreeMap<Tid, Holder>, trust: BTreeSet<WriteId>, commits: &[Commit]) -> Paths {
        let mut p = Paths::new(records, trust);
        p.add(commits);
        p
    }
}

impl<S: Store> Paths<S> {
    /// An empty held set over `records` and `trust`, delta facts kept in `store`.
    pub fn with_store(records: &BTreeMap<Tid, Holder>, trust: BTreeSet<WriteId>, store: S) -> Paths<S> {
        Paths {
            timeline: walk::Walk::new(records, false),
            trust: trust.into_iter().collect(),
            facts: content::Facts::new(records, store),
        }
    }

    /// The delta facts store.
    pub fn store(&self) -> &S {
        &self.facts.store
    }

    /// Adds held commits (a commit already held is ignored) and settles again.
    pub fn add(&mut self, commits: &[Commit]) -> Changed {
        let fresh = self.fresh(commits);
        if fresh.is_empty() {
            return Changed::default();
        }
        self.begin();
        let taken = self.take(&fresh);
        self.timeline.settle(&self.trust, &BTreeSet::new());
        self.finish(taken)
    }

    /// Forgets held commits (a commit not held is ignored): the reading is the walk without them
    /// (notes/perm-paths.md, Forget and update).
    pub fn forget(&mut self, ids: &[CommitId]) -> Changed {
        let held: Vec<CommitId> = ids.iter().filter(|c| self.holds(c)).copied().collect::<BTreeSet<_>>().into_iter().collect();
        if held.is_empty() {
            return Changed::default();
        }
        self.begin();
        let gone = self.let_go(&held);
        self.timeline.settle(&self.trust, &BTreeSet::new());
        self.finish(gone)
    }

    /// One update of everything that moved: the records that came (thing, its record's holder) and went
    /// (a held part whose hops read one is the caller's to give again: `through`), the
    /// commits no longer held, and the commits held now, each added or, where held already,
    /// replaced by the version given (a chunked frontier's leaf arriving: the same commit, its
    /// frontier read further; every part of a commit given is reported as new); then, per commit of `carriers`, the held
    /// snapshots carrying it are those given (none for one that went): a snapshot's reading lists
    /// the commits it carries among those held when it is read, and a carried commit that comes
    /// or goes later moves that list by itself alone.
    pub fn sync(&mut self, records: &[(Tid, Holder)], records_gone: &[Tid], gone: &[CommitId], commits: &[Commit], carriers: &BTreeMap<CommitId, Vec<WriteId>>) -> Changed {
        let mut seen = BTreeSet::new();
        let given: Vec<&Commit> = commits.iter().filter(|c| seen.insert(c.id)).collect();
        self.begin();
        for (t, a) in records {
            self.timeline.add_record(*t, *a);
            self.facts.add_record(*t, *a);
        }
        for t in records_gone {
            self.timeline.remove_record(t);
            self.facts.remove_record(t);
        }
        let held: Vec<CommitId> = given.iter().map(|c| c.id).chain(gone.iter().copied()).filter(|c| self.holds(c)).collect::<BTreeSet<_>>().into_iter().collect();
        let mut taken = self.let_go(&held);
        let t = self.take(&given);
        // a list read further names more with the walk unchanged: what it names is reported
        for c in &given {
            for p in &c.parts {
                if let PartKind::Grant(GrantWrite { frontier: Some(f), .. }) = &p.kind {
                    taken.listed.extend(f.keys().map(|(_, c)| c));
                }
            }
        }
        taken.listed.extend(t.listed);
        taken.deltas.extend(t.deltas);
        taken.addenda.extend(t.addenda);
        taken.snapshots.extend(t.snapshots);
        for (c, by) in carriers {
            let moved = self.facts.set_carriers(c, by);
            taken.snapshots.extend(moved.into_iter().map(|(s, on)| (s, on, vec![*c])));
        }
        self.timeline.settle(&self.trust, &BTreeSet::new());
        self.finish(taken)
    }

    /// Sets each thing's record `expires` (`None`: none): a thing closes there
    /// (spec/permissions.md §1.5 Close).
    pub fn expiries(&mut self, expires: &[(Tid, Option<osis_base::Time>)]) -> Changed {
        self.begin();
        for (t, at) in expires {
            self.timeline.set_expires(*t, *at);
        }
        self.timeline.settle(&self.trust, &BTreeSet::new());
        self.finish(content::Taken::default())
    }

    /// Replaces the trust set and settles the components whose trusted writes changed.
    pub fn set_trust(&mut self, trust: BTreeSet<WriteId>) -> Changed {
        let changed: BTreeSet<WriteId> = self.trust.iter().filter(|w| !trust.contains(*w)).chain(trust.iter().filter(|w| !self.trust.contains(*w))).copied().collect();
        self.trust = trust.into_iter().collect();
        self.begin();
        self.timeline.settle(&self.trust, &changed);
        self.finish(content::Taken::default())
    }

    fn fresh<'a>(&self, commits: &'a [Commit]) -> Vec<&'a Commit> {
        let mut seen = BTreeSet::new();
        commits.iter().filter(|c| !self.holds(&c.id) && seen.insert(c.id)).collect()
    }

    /// Whether `c` is read exactly as given already (a commit with a grant-class part reads as
    /// changed), and `carriers` are the held snapshots carrying it:
    /// giving it again would change nothing.
    pub fn reads(&self, c: &Commit, carriers: &[WriteId]) -> bool {
        // closing parts carry no list, so the walk reads them as given once it holds them
        let closes = c.parts.iter().filter(|p| p.kind.closes()).count();
        self.timeline.parts_of(&c.id).len() == closes && !c.parts.iter().any(|p| matches!(p.kind, PartKind::Grant(_))) && self.facts.reads(c) && self.facts.carriers_moved(&c.id, carriers).is_empty()
    }

    /// Whether commit `c` is held: by its grant-class parts, its role facts or its deltas.
    pub fn holds(&self, c: &CommitId) -> bool {
        self.timeline.holds(c) || self.facts.holds(c)
    }

    fn begin(&mut self) {
        self.timeline.begin();
    }

    fn take(&mut self, fresh: &[&Commit]) -> content::Taken {
        let owned: Vec<Commit> = fresh.iter().map(|c| (*c).clone()).collect();
        self.timeline.take(&owned);
        self.facts.take(fresh)
    }

    /// Forgets `held` from the walks and the facts.
    fn let_go(&mut self, held: &[CommitId]) -> content::Taken {
        self.timeline.forget(held);
        self.facts.forget(held)
    }

    /// `Changed` from the timeline's journal, the addenda and what arrived or went.
    fn finish(&mut self, taken: content::Taken) -> Changed {
        let mut ch = self.timeline.changed();
        // a list naming a snapshot names what it carries: of a list that went or was read
        // further, and of a snapshot that came, went or changed while a list names it (one held,
        // or one that went with it)
        let through = self.facts.carried_by(&taken.listed);
        for (s, on, carried) in taken.snapshots {
            let listed = taken.listed.contains(&s) || self.facts.in_a_list(&s, &on);
            if listed { &mut ch.named } else { &mut ch.carried }.extend(carried);
        }
        ch.named.extend(taken.listed);
        ch.named.extend(through);
        let own = self.facts.own_listed(&ch.parts);
        ch.named.extend(own);
        ch.carried.retain(|c| !ch.named.contains(c));
        let addenda = self.facts.addenda_update(&self.timeline, &ch, &taken.addenda);
        ch.parts.extend(addenda);
        let purges = self.facts.rights_update(&self.timeline, &ch, &taken.deltas);
        ch.purges.extend(purges);
        ch.purges.extend(taken.scopes);
        ch.parts.extend(taken.deltas);
        ch
    }

    pub fn status(&self, id: &WriteId) -> Option<Status> {
        self.timeline.status(id)
    }

    /// Whether some pass of the settled walk applies held part `id` (`Walk::gives`).
    pub fn gives(&self, id: &WriteId) -> bool {
        self.timeline.gives(id)
    }

    /// Applied part `id`: its grant and what it found there.
    pub fn applied(&self, id: &WriteId) -> Option<((Holder, Tid), Applied)> {
        self.timeline.applied_write(id)
    }

    /// The last applied write on (holder, target) before `key`.
    pub fn last_before(&self, holder: &Holder, target: &Tid, key: &Key) -> Option<(WriteId, Applied)> {
        self.timeline.last_before(holder, target, key)
    }

    /// Whether held grant-class part `id` would apply at its key were its grant's value `old`
    /// there, the rest as the settled walk has it.
    pub fn would_apply(&self, id: &WriteId, old: Option<Grant>) -> bool {
        self.timeline.would_apply(id, old)
    }

    /// The lowering whose drops hold grant-class part `id`.
    pub fn dropped_by(&self, id: &WriteId) -> Option<WriteId> {
        self.timeline.dropped_by(id)
    }

    /// How the settled walk applies grant-class part `id` (`None`: not applied, not held).
    pub fn way(&self, id: &WriteId) -> Option<Way> {
        self.timeline.way(id)
    }

    /// The commits of the seeds held part `id` would have were it trusted (spec/validity.md
    /// §5.1 Seeds), over the settled walk.
    pub fn seed_commits(&mut self, id: &WriteId) -> BTreeSet<CommitId> {
        self.timeline.seed_commits(id)
    }

    /// The fork lowerings given the node's fight candidates `fights` (spec/validity.md §5.4;
    /// each with whether it is a fight only with a signed seed: a recorded side): each fight and
    /// every held lowering that cannot stand beside one; and of them the defeated, those the
    /// settled walk does not apply. Exclusion and Stale read them; nothing they decide feeds
    /// the walk.
    pub fn forks(&mut self, fights: &[(WriteId, bool)]) -> (BTreeSet<WriteId>, BTreeSet<WriteId>) {
        let f = self.timeline.fork_lowerings(fights);
        let d = f.iter().filter(|w| !matches!(self.timeline.status(w), Some(Status::Applied | Status::MayGrant))).copied().collect();
        (f, d)
    }

    /// (holder, target) as restored after every applied write (spec/validity.md §1.1): what
    /// it gives and what it lets grant.
    pub fn restored(&self, holder: &Holder, target: &Tid) -> (Option<Role>, Option<Role>) {
        self.timeline.restored(holder, target)
    }

    /// The last applied write on (holder, target).
    pub fn last(&self, holder: &Holder, target: &Tid) -> Option<(WriteId, Applied)> {
        self.timeline.last(holder, target)
    }

    /// The held deltas whose verdict `ch` may have moved (`Changed`): those through a grant it
    /// names within the keys it names, and those it names.
    pub fn reached(&self, ch: &Changed) -> BTreeSet<WriteId> {
        self.facts.reached(ch)
    }

    /// The held commits resting on (holder, target) (spec/validity.md §1.7 Frontier): those
    /// with a grant-class part resting on it or a delta stated along it.
    pub fn resting(&self, holder: &Holder, target: &Tid) -> BTreeSet<CommitId> {
        let mut out = self.timeline.resting(holder, target);
        out.extend(self.facts.store.through(&(*holder, *target), std::ops::Bound::Unbounded, std::ops::Bound::Unbounded).into_iter().map(|w| w.0));
        out
    }

    /// The held commits with a part resting on or setting (holder, target), or a delta along it.
    pub fn through(&self, holder: &Holder, target: &Tid) -> BTreeSet<CommitId> {
        let mut out = self.timeline.through(holder, target);
        out.extend(self.facts.store.through(&(*holder, *target), std::ops::Bound::Unbounded, std::ops::Bound::Unbounded).into_iter().map(|w| w.0));
        out
    }

    /// The trust set.
    pub fn trust(&self) -> &osis_base::flat::Set<WriteId> {
        &self.trust
    }

    /// Every held grant-class part's status.
    pub fn statuses(&self) -> BTreeMap<WriteId, Status> {
        self.timeline.statuses()
    }

    /// A held delta's verdict: a point query along its path (notes/perm-paths.md).
    pub fn content(&self, id: &WriteId) -> Option<Content> {
        self.facts.content(&self.timeline, id, &mut Counts::default())
    }

    /// The verdict part `ix` of `c` has as a delta over what is held, whether `c` is held or not
    /// (`None`: no delta): the same point query as `content`.
    pub fn judge(&self, c: &Commit, ix: u32) -> Option<Content> {
        self.facts.judge(&self.timeline, c, ix, &mut Counts::default())
    }


    /// The right part `ix` of `c`, a purge request, holds over what is held, whether `c` is held
    /// or not (`None`: no request): the same point query as `right`.
    pub fn judge_right(&self, c: &Commit, ix: u32) -> Option<Right> {
        self.facts.judge_right(&self.timeline, c, ix, &mut Counts::default())
    }

    /// `content`, counting its work into `counts`.
    pub fn content_counted(&self, id: &WriteId, counts: &mut Counts) -> Option<Content> {
        self.facts.content(&self.timeline, id, counts)
    }

    /// Every held delta's verdict.
    pub fn contents(&self) -> BTreeMap<WriteId, Content> {
        let mut c = Counts::default();
        self.facts.ids().into_iter().filter_map(|id| Some((id, self.facts.content(&self.timeline, &id, &mut c)?))).collect()
    }

    /// Commits a valid snapshot carries that no valid held delta of its thing and aspect is: shown
    /// by the snapshot's copy alone (spec/validity.md §2.6 Copies).
    pub fn copies(&self) -> BTreeSet<CommitId> {
        self.facts.copies(&self.timeline, &mut Counts::default())
    }

    /// Held plain deltas a request holds a right over (spec/history.md §2): a full reading of `is_purged`.
    pub fn purged(&self) -> BTreeSet<WriteId> {
        let mut c = Counts::default();
        self.facts.ids().into_iter().filter(|id| self.facts.purged(id, &mut c)).collect()
    }

    /// Whether a request holds a right over held delta `id` (spec/history.md §2): a point query over the
    /// requests that name it and hold a right (by its thing, aspect, purge author, commit, stamp).
    pub fn is_purged(&self, id: &WriteId) -> bool {
        self.facts.purged(id, &mut Counts::default())
    }

    /// `is_purged`, counting its work into `counts`.
    pub fn is_purged_counted(&self, id: &WriteId, counts: &mut Counts) -> bool {
        self.facts.purged(id, counts)
    }

    /// The copies (`copies`) of commits not held on the snapshot's thing and aspect that a request
    /// holds a right over, judged by what every valid held snapshot carrying them states (spec/history.md
    /// §8 Copies).
    pub fn purged_copies(&self) -> BTreeSet<CommitId> {
        self.facts.purged_copies(&self.timeline, &mut Counts::default())
    }

    /// The right a held purge request holds (spec/history.md §2 Holding a role): a point query along its
    /// path, as a delta's validity.
    pub fn right(&self, id: &WriteId) -> Option<Right> {
        self.facts.right_of(&self.timeline, id, &mut Counts::default())
    }

    /// Whether held request `id` could hold role `r` (spec/history.md §2 Could hold the
    /// right): every grant of its path a record grant or set at `r` or above by some held grant
    /// write, whatever that write's validity. What a node that cannot judge acts on.
    pub fn could_give(&self, id: &WriteId, r: Role) -> Option<bool> {
        self.facts.could_give(id, r)
    }

    /// Whether held request `id` could hold the right over a delta of `purge_by` whose purge
    /// author is `author` (spec/history.md §2 Could hold the right): admin on every grant,
    /// or write where the class allows a writer (`writer`; `author_or_admin` where its path holds
    /// the author). A destruction: admin.
    pub fn could_hold(&self, id: &WriteId, purge_by: PurgeBy, author: Option<&Tid>) -> Option<bool> {
        self.facts.could_hold(id, purge_by, author)
    }

    /// Per grant with one, its first points for write and for admin (spec/validity.md §2.5
    /// Re-grant): the key of its first held write giving the role made by right.
    pub fn first_points(&self) -> BTreeMap<(Holder, Tid), [Option<Key>; 2]> {
        self.timeline.first_points()
    }

    /// A held delta's path grants and position (the start of its `ts`): where the engine indexes
    /// it to turn `Changed` into the deltas to judge again.
    pub fn rests(&self, id: &WriteId) -> Option<(Vec<(Holder, Tid)>, Key)> {
        self.facts.rests(id)
    }

    /// What names a held delta: addenda listing it, snapshots carrying it. A delta's verdict
    /// follows theirs (`Changed`); its purge follows `Changed::purges`.
    pub fn naming(&self, id: &WriteId) -> Vec<WriteId> {
        self.facts.naming(id)
    }

    /// The part's key (spec/validity.md §1.2).
    pub fn key(&self, id: &WriteId) -> Option<Key> {
        self.timeline.key_of(id)
    }

    /// The applied writes on (holder, target) in key order.
    pub fn history(&self, holder: &Holder, target: &Tid) -> History {
        self.timeline.history(holder, target)
    }

    /// The applied writes on (holder, target) with what each found there.
    pub fn writes(&self, holder: &Holder, target: &Tid) -> Vec<Applied> {
        self.timeline.writes(holder, target)
    }

    /// Every grant with an applied write, and every record grant, with its history (empty for a
    /// record grant nothing wrote).
    pub fn histories(&self) -> BTreeMap<(Holder, Tid), History> {
        self.timeline.histories()
    }

    /// The value of (holder, target) just before `key`: the last applied write before it, else
    /// the record grant's admin, else none.
    pub fn value_before(&self, holder: &Holder, target: &Tid, key: &Key) -> Option<Grant> {
        self.timeline.value_before(holder, target, key)
    }

    /// Whether `holder` is closed (spec/permissions.md §1.5 Close) for a part at `ts` just before
    /// `key` (by a closing part or its record's `expires`), or (`None`) by a closing part the
    /// settled walk applies: then every grant it holds gives nothing.
    pub fn closed(&self, holder: &Tid, at: Option<(&Key, Ts)>) -> bool {
        self.timeline.closed_thing(holder, at)
    }

    /// `closed` by closing parts alone, its record's `expires` aside.
    pub fn closed_by_part(&self, holder: &Tid, at: Option<(&Key, Ts)>) -> bool {
        self.timeline.closed_by_part(holder, at)
    }

    /// The things a closing part stamped at `ts` or later closes in the settled walk, each with
    /// the targets of the grants it holds.
    pub fn closed_from(&self, ts: Ts) -> Vec<(Tid, Vec<Tid>)> {
        self.timeline.closed_from(ts)
    }

    /// The final role of each grant the settled walk set (and each record grant), every `until`
    /// counted removed, and what it lets grant.
    pub fn finals(&self) -> BTreeMap<(Holder, Tid), (Option<Role>, Option<Role>)> {
        self.timeline.finals()
    }

    /// Trusted writes the timeline does not apply (void: their seeds lost).
    pub fn void_trusted(&self) -> BTreeSet<WriteId> {
        self.timeline.void_trusted().iter().copied().collect()
    }


    /// The held lowerings whose trust would change what applies, which deltas are valid or the
    /// final roles (spec/validity.md §5.1 Trust set, dispute; `Candidates::Explicit`): per candidate the
    /// trust switched on and back in place, each an update of the candidate's component, the
    /// readings compared only where the switch's `Changed` reaches (notes/perm-paths.md, Trust
    /// per component); and, where two or more candidates' drops each include another candidate's
    /// lowering, each of those switched off and back with the others trusted (two that undo
    /// masking lowerings change nothing alone). The reading after equals the reading before.
    pub fn disputes(&mut self) -> BTreeSet<WriteId> {
        self.disputes_counted(&mut Counts::default())
    }

    /// `disputes`, counting into `counts` the work of the switches' walks and of the verdicts
    /// compared.
    pub fn disputes_counted(&mut self, counts: &mut Counts) -> BTreeSet<WriteId> {
        let mut out = BTreeSet::new();
        let cands = self.timeline.candidates(&self.trust);
        let base = self.counts();
        let held: BTreeSet<WriteId> = self.trust.iter().copied().collect();
        // a candidate applied as a may-grant grant where trusted is none
        let mut flagged = BTreeSet::new();
        for &(id, _) in &cands {
            let mut trust = held.clone();
            trust.insert(id);
            let (by_flag, differs) = self.switch(trust, id, counts);
            if by_flag {
                flagged.insert(id);
            } else if differs {
                out.insert(id);
            }
        }
        let back: BTreeSet<WriteId> = cands.iter().filter(|c| c.1).map(|c| c.0).collect();
        if back.len() > 1 {
            let all: BTreeSet<WriteId> = held.union(&back).copied().collect();
            self.set_trust(all.clone());
            for &id in back.iter().filter(|id| !out.contains(id) && !flagged.contains(id)).collect::<Vec<_>>() {
                let mut others = all.clone();
                others.remove(&id);
                if let (false, true) = self.switch(others, id, counts) {
                    out.insert(id);
                }
            }
            self.set_trust(held);
        }
        counts.add(&self.counts().since(&base));
        out
    }

    /// Switches the trust set from the current one to `trust` and back, `id` trusted on one side
    /// alone: whether `id` applies as a may-grant grant where trusted, and whether the reading
    /// differs where the switch reaches.
    fn switch(&mut self, trust: BTreeSet<WriteId>, id: WriteId, counts: &mut Counts) -> (bool, bool) {
        let held: BTreeSet<WriteId> = self.trust.iter().copied().collect();
        let ch = self.set_trust(trust);
        let reached = self.facts.reached(&ch);
        let there = self.probe(&ch, &reached, counts);
        let flag_there = self.status(&id) == Some(Status::MayGrant);
        self.set_trust(held);
        let flag_here = self.status(&id) == Some(Status::MayGrant);
        let by_flag = if self.trust.contains(&id) { flag_here } else { flag_there };
        (by_flag, self.probe(&ch, &reached, counts) != there)
    }

    /// What a dispute compares, read only where `ch` reaches: whether each part it reports
    /// applies, the final role of each grant it reports, whether each delta `reached` is valid.
    fn probe(&self, ch: &Changed, reached: &BTreeSet<WriteId>, counts: &mut Counts) -> (Vec<bool>, Vec<Option<Role>>, Vec<bool>) {
        let applied = ch.parts.iter().map(|id| matches!(self.status(id), Some(Status::Applied | Status::MayGrant))).collect();
        let finals = ch.regrant.iter().map(|(h, e)| self.timeline.final_of(h, e)).collect();
        let valid = reached.iter().map(|id| matches!(self.content_counted(id, counts), Some(Content::Valid(_)))).collect();
        (applied, finals, valid)
    }

    /// Entries the walk keeps in memory (parts, grants, events, histories,
    /// readers): grant-class state alone (notes/perm-paths.md, The delta-facts seam).
    pub fn footprint(&self) -> u64 {
        self.timeline.footprint() + self.facts.footprint()
    }

    /// Work done since construction: the walk and the addenda.
    pub fn counts(&self) -> Counts {
        let mut c = self.timeline.counts;
        c.add(&self.facts.counts);
        c
    }
}
