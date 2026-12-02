//! `evaluate`: the whole judgment of a held set, recomputed from scratch.

use crate::roles::{self, Hop, Timeline, World};
use crate::thing_history;
use crate::types::*;
use crdt_model::death::{self, covers, holds, keys, supersedes, winning};
use crdt_model::origins::Origins;
use crdt_model::writes::{writes, Name, Step};
use std::collections::{BTreeMap, BTreeSet};

/// A part: its commit and its index in the header's aspect list.
pub type PartRef = (CommitId, usize);
/// A delta by its commit, thing and aspect.
pub type DeltaRef = (CommitId, ThingId, Aspect);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum KeepWhy {
    /// It or its commit waits (spec/commits.md §4); spec/commits.md §5: kept until it joins.
    Pending,
    /// Role-class: fixed retention; the model drops none (ASSUMPTIONS.md).
    Role,
    /// In history (the thing's setting keeps it, `Outcome::out`), or before a purge request's
    /// floor: only purge or expiry act on it.
    Until,
    /// Live (not replaced) before its aspect's live bound (`Outcome::live_until`, spec/commits.md
    /// §5 Kept while live): only purge, expiry or invalidity act on it.
    Live,
    /// Nothing lets it go: uncovered, fixed retention, or a live delta held invalid.
    Plain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LeftoverWhy {
    /// Its commit's expiry passed (spec/commits.md §6).
    Expired,
    /// A purge request that holds the right names it (spec/commits.md §5 Purge).
    Purged,
    /// A waiting part a purge request names (spec/commits.md §5).
    PendingPurged,
    /// It carries a copy of a gone write (spec/crdt.md §4.7 Gone writes).
    Copy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DropWhy {
    /// Covered by a valid snapshot whose commit holds the right over it (spec/commits.md §5).
    Covered { by: CommitId },
    /// A waiting part past its expiry, or an unjoinable (parked) body expired or purged: it counts
    /// as never received (spec/commits.md §5, spec/versioning.md §2).
    Gone,
    /// Judged invalid, not the node's own (spec/permissions.md §6): missing from then on, so
    /// fetched again if it turns valid.
    Invalid,
    /// A signal body out of history (spec/commits.md §5 Signals): no state needs it and no
    /// history lists it, so a node may drop it, whole or leftover, and takes no copy of it again.
    PastBound,
    /// On a thing that does not exist here (no creation joined), or of a commit whose author
    /// record or whose thing's record chain the node lacks: not applied, kept waiting until
    /// known (notes/expiry-creation-design.md §3 Wait, don't judge).
    Unknown,
    /// On a destroyed thing (every creation of it joined is expired or purged): the node forgets the
    /// thing but its gone creations and `roles.0` (spec/commits.md §5 Destruction).
    Destroyed,
}

/// What the node does with a held body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fate {
    Keep(KeepWhy),
    /// Hold it with the gone writes removed (its leftover).
    Leftover(LeftoverWhy),
    /// It may drop it now (out of history and covered, or a signal's out of history).
    MayDrop(DropWhy),
    /// It must have dropped it by now (under purge on replace once a right holder covers it; gone
    /// and invalid parts).
    MustDrop(DropWhy),
    /// Its own writes are removed with no reason left (a purge that fell): it counts as
    /// never received and is fetched again (spec/permissions.md §6).
    NeverReceived,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Outcome {
    pub parked: BTreeSet<CommitId>,
    pub applied: BTreeSet<CommitId>,
    /// Validity of each part of an applied commit (role parts: whether the grant write applied).
    pub valid: BTreeMap<PartRef, bool>,
    /// Parts a purge request drops, with the request (lowest commit ID among those that do).
    pub purged: BTreeMap<PartRef, CommitId>,
    /// Deltas whose writes are gone (expired or purged): removed from every body (spec/crdt.md §4.7).
    pub gone: BTreeSet<DeltaRef>,
    /// What each aspect reads (spec/crdt.md §4.4), None absent.
    pub reads: BTreeMap<(ThingId, Aspect), Option<Value>>,
    /// Canonical state per aspect.
    pub states: BTreeMap<(ThingId, Aspect), Frag>,
    /// Per aspect, the bodies joined into its state, each without its gone writes
    /// (`snapshot_state` reads them).
    pub bodies: BTreeMap<(ThingId, Aspect), Vec<Frag>>,
    /// Fate of every held body.
    pub fates: BTreeMap<PartRef, Fate>,
    /// Held valid bodies holding a write the canonical state does not (replaced content).
    pub replaced: BTreeSet<PartRef>,
    /// Per replaced body: wall ms when it was replaced (spec/commits.md §5): per dead write, the
    /// earliest `ts` among the held valid writes superseding it (read from any other held valid
    /// body holding one, a vouched copy of an invalid delta's write by its own `ts` too); a body
    /// at its latest; a signal's at its own `ts`. History counts from it.
    /// None: nothing held supersedes a
    /// write of it (its content left the canonical state otherwise: a reset pruned it to an
    /// anchor, a copy without it).
    pub replaced_at: BTreeMap<PartRef, Option<u64>>,
    /// `history()`: per aspect, the replaced writes (stamp, carrying commit) of held valid bodies
    /// in history (`Outcome::in_history` at their replaced-at), not purged. A function of the held set.
    pub history: BTreeMap<(ThingId, Aspect), BTreeSet<(Stamp, CommitId)>>,
    /// Per thing, its held valid `retention^.0` bodies, ordered by the write each carries: the
    /// last is the current setting (spec/commits.md §5 The setting, In force).
    pub settings: BTreeMap<ThingId, Vec<(Key, Setting)>>,
    /// Per replaced body, the `ts` of the oldest dead write it is dated by (a fire: its own):
    /// what the current entry's `purge_before` is judged against.
    pub oldest_dead: BTreeMap<PartRef, u64>,
    /// Replaced value bodies under purge on replace by the current setting (`Outcome::purges`;
    /// never a signal's).
    pub under_purge: BTreeSet<PartRef>,
    /// Bodies under purge on replace that no valid snapshot holding the right covers, while `me`
    /// holds the right: the covering snapshot `me` owes in the transaction in which that comes to
    /// hold (`cover`). A node without the right owes none.
    pub owed: BTreeSet<PartRef>,
    /// Per aspect with an owed body, a path along which `me` holds the purge right over one
    /// (the first owed): what the cover it writes states (`cover`).
    pub cover_along: BTreeMap<(ThingId, Aspect), Path>,
    /// Per thing, a path `me` could state for it now that gives it write (none: no entry).
    pub my_paths: BTreeMap<ThingId, Path>,
    /// Bodies dropped as covered whose cover no longer stands (invalid or not held):
    /// never received, to be fetched again (spec/permissions.md §5.2).
    pub uncovered: BTreeSet<PartRef>,
    /// Every clock value after `now` at which the output may change with the held set unchanged
    /// (unparking, expiry, a body leaving history, a purge floor): between two of them, and after
    /// the last, it is constant.
    pub deadlines: BTreeSet<u64>,
    /// Values held that the node must not hold: `(body, carrying delta, write)`, the write by
    /// `death::key`.
    pub forbidden: BTreeSet<(PartRef, DeltaRef, Name)>,
    /// Things the node forgets: destroyed (`DropWhy::Destroyed`).
    pub destroyed: BTreeSet<ThingId>,
    /// Commits held of which the node holds nothing (every part it holds is `DropWhy::Unknown`, or
    /// its signer's or acting thing's record is unknown): thrown out whole, their IDs kept to fetch them again once a
    /// record comes (`act` removes them).
    pub revisit: BTreeSet<CommitId>,
    /// Commits void by overlapping session ranges (spec/commits.md §4) under the `Overlap` judged.
    pub void: BTreeSet<CommitId>,
    /// Validity of each part of an applied commit by every rule but its own commit's overlap
    /// (others' voids applied as the `Overlap` says).
    pub otherwise: BTreeMap<PartRef, bool>,
}

impl Outcome {
    /// The current setting's entry for `(t, a)`, as the greenfield judgment takes it: the newest
    /// held valid setting by the write it carries (spec/commits.md §5 In force), its entry
    /// governing `a` (purge on replace reading as no history on a signal), with the floor of `a`
    /// joined over every held valid setting (One way). `None`: no setting, or a fixed-retention
    /// aspect.
    fn current(&self, t: ThingId, a: Aspect) -> Option<thing_history::Setting> {
        if a.fixed() {
            return None;
        }
        let held = self.settings.get(&t)?;
        let (_, s) = held.last()?;
        let opt = s.entry_of(a).map_or(Opt::None, |e| e.history);
        let opt = if a.signal && opt == Opt::Purge { Opt::None } else { opt };
        let stamps: Vec<(u64, &Setting)> = held.iter().map(|(k, s)| (k.0, s)).collect();
        Some(thing_history::Setting { ts: 0, id: 0, opt, floor: Setting::joined_floor(&stamps, Some(a.name)) })
    }
    /// The moment a body of `(t, a)` replaced at wall ms `r`, its oldest dead write at `ts` `w`,
    /// leaves history by the current setting (spec/commits.md §5 The setting). `NEVER`:
    /// a fixed-retention aspect, or a setting keeping it for good.
    pub fn out(&self, t: ThingId, a: Aspect, r: u64, w: u64) -> u64 {
        if a.fixed() {
            return NEVER;
        }
        thing_history::out(self.current(t, a), thing_history::Rule::Floor, &thing_history::Body { ts: w, id: 0, fire: a.signal }, r)
    }
    /// Whether a body of `(t, a)` replaced at `r` (oldest dead write at `w`) is in history at
    /// `now`: it leaves later than replaced (one under no history or purge on replace never is,
    /// AMBIGUITIES 68), and not yet.
    pub fn in_history(&self, t: ThingId, a: Aspect, r: u64, w: u64, now: u64) -> bool {
        let o = self.out(t, a, r, w);
        o > r && now < o
    }
    /// Whether a body of `(t, a)` replaced at `r` (oldest dead write at `w`) is kept from a
    /// covered drop at `now`: in history, or, where the current setting keeps history for `a`,
    /// until the node's clock reaches `r` (spec/commits.md §5 Keep bounds); elsewhere nothing is
    /// dated and a covered body drops at once, whatever the thing's other aspects keep. Per part:
    /// `r` is the part's own replacement. Listing follows history.
    pub fn kept(&self, t: ThingId, a: Aspect, r: u64, w: u64, now: u64) -> bool {
        self.in_history(t, a, r, w, now) || now < r && self.aspect_keeps(t, a)
    }
    /// Whether the current setting of `t` keeps history for `a` (the entry governing it reads `keep`).
    pub fn aspect_keeps(&self, t: ThingId, a: Aspect) -> bool {
        self.current(t, a).is_some_and(|s| matches!(s.opt, Opt::Keep { .. }))
    }
    /// Whether part `i` of `c` is a live delta of spec/commits.md §5 Kept while live: held valid,
    /// not replaced, a content commit's (not a snapshot's; role-class parts are fixed retention),
    /// not a signal's.
    pub fn live_delta(&self, c: &Commit, i: usize) -> bool {
        c.kind == CommitKind::Content && !c.parts[i].aspect.signal && self.valid.get(&(c.id, i)) == Some(&true) && !self.replaced.contains(&(c.id, i))
    }
    /// Until when a live delta of `(t, a)` written at `ts` `w` (`live_delta`) is kept from a
    /// covered drop (spec/commits.md §5 Kept while live); 0: a cover drops it at once. `NEVER` for
    /// fixed retention.
    pub fn live_until(&self, t: ThingId, a: Aspect, w: u64) -> u64 {
        if a.fixed() {
            return NEVER;
        }
        thing_history::live_until(self.current(t, a), &thing_history::Body { ts: w, id: 0, fire: false })
    }
    /// Whether a value body of `(t, a)` replaced at `r`, its oldest dead write at `w`, is under
    /// purge on replace by the current setting: its entry purges on replace, or `w` is before its
    /// `purge_before` (spec/commits.md §5 One way).
    pub fn purges(&self, t: ThingId, a: Aspect, r: u64, w: u64) -> bool {
        thing_history::under_purge(self.current(t, a), thing_history::Rule::Floor, &thing_history::Body { ts: w, id: 0, fire: a.signal }, r)
    }
}

/// The record a part's creation mints, when it is one held.
pub fn creation(p: &Part) -> Option<RecordLink> {
    match &p.body {
        Body::Held(Delta::Created(l)) if p.aspect == Aspect::CREATED => Some(*l),
        _ => None,
    }
}

/// The records the node knows (spec/permissions.md §1: a record proves itself by its hash):
/// `Held::records`, and each held creation's whose commit is not parked and whose author and
/// mint admin records are known (a node holds no part whose author or chain record it lacks).
fn records(h: &Held, parked: &BTreeSet<CommitId>) -> World {
    let mut world = World::new(&h.records);
    loop {
        let more: Vec<(ThingId, RecordLink)> = h
            .commits
            .iter()
            .filter(|c| !parked.contains(&c.id) && world.known(c.signer))
            .flat_map(|c| c.parts.iter())
            .filter_map(|p| Some((p.thing, creation(p)?)))
            .filter(|(t, l)| !world.known(*t) && !matches!(l, RecordLink::Admin(a) if !world.known(*a)))
            .collect();
        if more.is_empty() {
            return world;
        }
        world.links.extend(more);
    }
}

fn body(p: &Part) -> Option<&Frag> {
    match &p.body {
        Body::Held(Delta::Writes(f)) => Some(f),
        _ => None,
    }
}

/// Which commit each write belongs to (spec/crdt.md §2.4, §4.7 Attribution): `Held::dots`, and
/// every other commit in commit form (`commit_source`).
pub struct Dots {
    ranged: BTreeMap<(ThingId, Aspect), Origins<CommitId>>,
    commits: Origins<CommitId>,
}

impl Dots {
    pub fn new(h: &Held) -> Dots {
        let mut ranged: BTreeMap<(ThingId, Aspect), Origins<CommitId>> = BTreeMap::new();
        for r in &h.dots {
            ranged.entry((r.thing, r.aspect)).or_default().add(r.source.clone(), r.lo, r.hi, r.commit);
        }
        let named: BTreeSet<CommitId> = h.dots.iter().map(|r| r.commit).collect();
        let mut commits = Origins::default();
        for c in h.commits.iter().filter(|c| !named.contains(&c.id)) {
            let Source::Commit(b) = commit_source(c.id) else { unreachable!() };
            commits.commit_form(b, c.id);
        }
        Dots { ranged, commits }
    }
    /// The commits `f` on `(t, a)` holds writes of.
    pub fn commits(&self, t: ThingId, a: Aspect, f: &Frag) -> BTreeSet<CommitId> {
        writes(f).iter().filter_map(|(n, _)| self.commit(t, a, &death::stamp(n).dot)).collect()
    }
    /// The commit a write under `d` on `(t, a)` belongs to.
    pub fn commit(&self, t: ThingId, a: Aspect, d: &Dot) -> Option<CommitId> {
        self.ranged.get(&(t, a)).and_then(|o| o.of(d)).or_else(|| self.commits.of(d)).copied()
    }
    /// `f` without the writes of the commits `drop` names (gone, spec/crdt.md §4.7).
    pub fn strip(&self, t: ThingId, a: Aspect, f: &Frag, drop: &dyn Fn(CommitId) -> bool) -> Frag {
        let mut f = f.clone();
        f.remove_gone(&|d| self.commit(t, a, d).is_some_and(|c| drop(c)));
        f
    }
    /// The writes of `f` of a commit `drop` names (gone, spec/crdt.md §4.7), by `death::key`, with it.
    pub fn writes_of(&self, t: ThingId, a: Aspect, f: &Frag, drop: &dyn Fn(CommitId) -> bool) -> Vec<(Name, CommitId)> {
        writes(f)
            .into_iter()
            .filter_map(|(n, _)| {
                let c = self.commit(t, a, &death::stamp(&n).dot)?;
                drop(c).then(|| (death::key(&n), c))
            })
            .collect()
    }
}

pub(crate) fn expired(c: &Commit, now: u64) -> bool {
    c.expires.is_some_and(|t| now >= t)
}

/// The items of request `q` naming part `p` of `c`.
fn names<'a>(q: &'a Commit, c: &'a Commit, p: &'a Part) -> impl Iterator<Item = &'a PurgeItem> {
    // an expiring request reaches only deltas expiring no later
    let reaches = c.ts < q.ts && !c.is_role() && q.expires.is_none_or(|e| c.expires.is_some_and(|x| x <= e));
    q.purge.iter().filter(move |it| {
        reaches
            && match **it {
                PurgeItem::Commit { commit, thing, aspect } => commit == c.id && p.thing == thing && p.aspect == aspect,
                PurgeItem::Aspect { thing, aspect } => p.thing == thing && p.aspect == aspect,
                PurgeItem::Author { thing, aspect, author } => p.thing == thing && p.aspect == aspect && c.author == author,
            }
    })
}

/// spec/permissions.md §6: whether request `q` names part `i` of `c` by an item whose request
/// holds a right over it (an item on `created.0` is a destruction's).
fn purges(tl: &Timeline, q: &Commit, c: &Commit, i: usize) -> bool {
    let p = &c.parts[i];
    names(q, c, p).any(|it| {
        let (PurgeItem::Commit { aspect, .. } | PurgeItem::Aspect { aspect, .. } | PurgeItem::Author { aspect, .. }) = *it;
        tl.right(q.id, p.thing, aspect == Aspect::CREATED, (c.id, i))
    })
}

/// What applied and joined, and the role timeline over it.
struct Joined<'a> {
    live: Vec<&'a Commit>,
    applied: BTreeSet<CommitId>,
    /// Held parts that wait, of any commit (spec/commits.md §4).
    waiting: BTreeSet<PartRef>,
    /// Held parts the node does not hold (`DropWhy::Unknown`).
    thrown: BTreeSet<PartRef>,
    /// Commits thrown out whole (`Outcome::revisit`).
    revisit: BTreeSet<CommitId>,
    /// The applied commits as joined: their waiting and thrown parts count as not received.
    view: Vec<Commit>,
    tl: Timeline,
    /// Commits void for every judgment (`Overlap::Held`, `Overlap::Given`); none under `Valid`,
    /// whose voids no judgment reads.
    void: BTreeSet<CommitId>,
    /// The things each commit lists a key for that no held step places (`miskeyed`).
    miskeyed: BTreeSet<(CommitId, ThingId)>,
}

/// `recording`: the `sync.0` parts whose steps may place keys (`judge` takes out those judged
/// invalid).
fn join_held<'a>(h: &'a Held, parked: &BTreeSet<CommitId>, ov: &Overlap, dots: &Dots, recording: &BTreeSet<PartRef>) -> Joined<'a> {
    let world = records(h, parked);
    let mut live: Vec<&Commit> = h.commits.iter().filter(|c| !parked.contains(&c.id)).collect();
    live.sort_by_key(|c| c.id);
    // spec/commits.md §4 Apply: every held part that does not wait applies; nothing waits for a
    // part. Least fixpoint: what leads from an author to a thing, and which things exist, grow
    // with the applied parts.
    let mut applied: BTreeSet<CommitId> = BTreeSet::new();
    let mut waiting: BTreeSet<PartRef> = BTreeSet::new();
    let mut thrown: BTreeSet<PartRef> = BTreeSet::new();
    let mut keyed: BTreeSet<(CommitId, ThingId)> = BTreeSet::new();
    let held = |p: &Part| matches!(p.body, Body::Held(_) | Body::Parked | Body::Dropped(_));
    let view = loop {
        let out: BTreeSet<PartRef> = waiting.union(&thrown).copied().collect();
        let view: Vec<Commit> = live.iter().filter(|c| applied.contains(&c.id)).map(|c| without(c, &out)).collect();
        let grants = grant_writes(&view, &world);
        // a thing exists while a creation of it joins, or while it is known by its record alone,
        // no held commit listing a creation of it (spec/commits.md §5: a record is identity)
        let listed: BTreeSet<ThingId> = live.iter().flat_map(|c| c.parts.iter()).filter(|p| p.aspect == Aspect::CREATED).map(|p| p.thing).collect();
        let exists: BTreeSet<ThingId> = view.iter().flat_map(|c| c.parts.iter()).filter(|p| creation(p).is_some()).map(|p| p.thing).chain(world.links.keys().copied().filter(|t| !listed.contains(t))).collect();
        let parts = || live.iter().flat_map(|c| c.parts.iter().enumerate().map(move |(i, p)| (c, i, p))).filter(|(_, _, p)| held(p));
        // the steps the recording parts that join place, and the things each commit lists a key
        // for that none places
        let placed = StepKeys::of(&live, &applied, &out, recording);
        let miskeyed: BTreeSet<(CommitId, ThingId)> = live.iter().flat_map(|c| miskeyed(&world, &placed, c).into_iter().map(|t| (c.id, t))).collect();
        // a part the node cannot judge (spec/commits.md §4 Unjudgeable): not held. Among them a
        // part whose commit lists a key no held step places, judged again as steps arrive (a
        // creation hashes to its thing and needs no key)
        let t: BTreeSet<PartRef> = parts()
            .filter(|(c, i, p)| {
                unknown(&world, &exists, c, p) || (matches!(p.body, Body::Held(_)) && unreached(&grants, c, *i, &world)) || (p.aspect != Aspect::CREATED && miskeyed.contains(&(c.id, p.thing)))
            })
            .map(|(c, i, _)| (c.id, i))
            .collect();
        // parked parts wait; nothing else does
        let w: BTreeSet<PartRef> = parts()
            .filter(|(c, i, p)| !t.contains(&(c.id, *i)) && p.body == Body::Parked)
            .map(|(c, i, _)| (c.id, i))
            .collect();
        let a: BTreeSet<CommitId> = live.iter().filter(|c| applies(c, &t, &world)).map(|c| c.id).collect();
        if a == applied && w == waiting && t == thrown && miskeyed == keyed {
            break view;
        }
        applied = a;
        waiting = w;
        thrown = t;
        keyed = miskeyed;
    };
    // thrown out whole: nothing of it held but parts the node does not hold
    let revisit = live
        .iter()
        .filter(|c| !applied.contains(&c.id))
        .filter(|c| !judgeable(&world, c) || ((0..c.parts.len()).any(|i| thrown.contains(&(c.id, i))) && (0..c.parts.len()).all(|i| thrown.contains(&(c.id, i)) || !held(&c.parts[i]))))
        .map(|c| c.id)
        .collect();
    // overlap reads headers alone under `Held` (applied commits: what joining decides)
    let void = match ov {
        Overlap::Held => crate::overlap::void_among(h, &applied, |_, _| true),
        Overlap::Given(v) => v.clone(),
        Overlap::Valid => BTreeSet::new(),
    };
    // The judgment along stated paths over the joined commits; a void commit's addenda vouch for
    // nothing. A snapshot carries the commits its held body has writes of.
    let carries = |_: &Commit, p: &Part| body(p).map_or_else(BTreeSet::new, |f| dots.commits(p.thing, p.aspect, f));
    let tl = Timeline::judge(world, &roles::Joined { live: &live, view: &view, void: &void, carries: &carries, me: h.me });
    Joined { live, applied, waiting, thrown, revisit, view, tl, void, miskeyed: keyed }
}

/// Whether a fire of external signal `a` in `c` by a party holding no write is valid under
/// `h.external_fires`, `held` the thing's held valid settings by key (`Outcome::settings`).
fn enabled(h: &Held, held: &[(Key, Setting)], c: &Commit, a: Aspect) -> bool {
    let names = |s: &Setting| s.rules.iter().any(|r| r.0 == a.name);
    match h.external_fires {
        ExternalFires::Any => true,
        ExternalFires::Enabled => held.last().is_some_and(|(_, s)| names(s)),
        ExternalFires::AtKey => held.iter().rev().find(|(k, _)| *k < c.key()).is_some_and(|(_, s)| names(s)),
        ExternalFires::Arrival => {
            let at = |k: &Key| h.commits.iter().position(|x| x.id == k.2);
            held.iter().max_by_key(|(k, _)| at(k)).is_some_and(|(_, s)| names(s))
        }
    }
}

/// spec/sync-deposits.md §3 Promotion: a writer promotes a part only valid as it judges it (its
/// author held write, or it is a fire valid as an external fire): never an invalid one.
pub fn promotes(o: &Outcome, c: &Commit, i: usize) -> bool {
    o.applied.contains(&c.id) && o.valid.get(&(c.id, i)) == Some(&true)
}

/// spec/commits.md §4 Unjudgeable: a node holds no part while its thing's record, a record on
/// its thing's chain, or the record of a thing its stated path lists (or one up that thing's
/// chain) is unknown, nor one on a thing that does not exist (a creation's own thing is the one it
/// makes).
fn unknown(world: &World, exists: &BTreeSet<ThingId>, c: &Commit, p: &Part) -> bool {
    let whole = |t: ThingId| world.known(t) && world.chain_above(t).iter().all(|&o| world.known(o));
    if !judgeable(world, c) || !whole(p.thing) || c.paths.get(&p.thing).is_some_and(|x| !x.things.iter().all(|&t| whole(t))) {
        return true;
    }
    creation(p).is_none() && !exists.contains(&p.thing)
}

/// The steps placed on each thing (spec/crypto.md §7 Checked keys): those on a path from a
/// genesis step every step of which a recording part on the thing joined records, with the stamp
/// from which the whole path is recorded; per (thing, level, key) the earliest such stamp.
struct StepKeys {
    keys: BTreeMap<(ThingId, KeyLevel, KeyId), u64>,
}

impl StepKeys {
    /// From the held bodies of parts in `recording` of `applied` commits, not `out` (waiting or
    /// thrown).
    fn of(live: &[&Commit], applied: &BTreeSet<CommitId>, out: &BTreeSet<PartRef>, recording: &BTreeSet<PartRef>) -> StepKeys {
        // per thing, each step with the earliest stamp recording it
        let mut recorded: BTreeMap<ThingId, BTreeMap<u64, (StepRec, u64)>> = BTreeMap::new();
        for c in live.iter().filter(|c| applied.contains(&c.id)) {
            for (i, p) in c.parts.iter().enumerate() {
                if !recording.contains(&(c.id, i)) || out.contains(&(c.id, i)) || !matches!(p.body, Body::Held(_)) {
                    continue;
                }
                for s in &p.keys.steps {
                    let e = recorded.entry(p.thing).or_default().entry(s.id).or_insert((*s, c.ts));
                    e.1 = e.1.min(c.ts);
                }
            }
        }
        let mut keys: BTreeMap<(ThingId, KeyLevel, KeyId), u64> = BTreeMap::new();
        for (t, steps) in &recorded {
            // from the genesis steps down: a step's path is recorded from the latest stamp on it
            let mut since: BTreeMap<u64, u64> = BTreeMap::new();
            let mut todo: Vec<(u64, u64)> = steps.values().filter(|(s, _)| s.parent.is_none()).map(|(s, ts)| (s.id, *ts)).collect();
            while let Some((id, at)) = todo.pop() {
                if since.get(&id).is_some_and(|x| *x <= at) {
                    continue;
                }
                since.insert(id, at);
                todo.extend(steps.values().filter(|(s, _)| s.parent == Some(id)).map(|(s, ts)| (s.id, at.max(*ts))));
            }
            for (id, at) in since {
                let s = steps[&id].0;
                for level in [KeyLevel::Admin, KeyLevel::Writer] {
                    let e = keys.entry((*t, level, s.bears(level))).or_insert(at);
                    *e = (*e).min(at);
                }
            }
        }
        StepKeys { keys }
    }

    /// Whether a step on `t` bears `key` at `level` with its path recorded before `ts`.
    fn places(&self, t: ThingId, level: KeyLevel, key: KeyId, ts: u64) -> bool {
        self.keys.get(&(t, level, key)).is_some_and(|at| *at < ts)
    }

    /// Whether a step on `t` is recorded before `ts`.
    fn any_before(&self, t: ThingId, ts: u64) -> bool {
        self.keys.iter().any(|((x, _, _), at)| *x == t && *at < ts)
    }
}

/// spec/crypto.md §7 Checked keys, spec/commits.md §4 Unjudgeable: the things for which `c` lists
/// a level-1 or level-3 key that is not right: for no thing on the record chain of the part's
/// thing (itself first) does a step bear it recorded before `c`. A thing whose record chain is not
/// known to a thing minted with a key is not judged (its parts are unjudgeable anyway); nor one
/// whose first steps `c` records (First steps).
fn miskeyed(world: &World, placed: &StepKeys, c: &Commit) -> BTreeSet<ThingId> {
    let mut out = BTreeSet::new();
    for p in c.parts.iter().filter(|p| !p.keys.listed.is_empty()) {
        let t = p.thing;
        if out.contains(&t) {
            continue;
        }
        let chain: Vec<ThingId> = std::iter::once(t).chain(world.chain_above(t)).collect();
        if !chain.last().is_some_and(|x| world.minted_with_key(*x)) || first_steps(world, placed, c, t, &chain) {
            continue;
        }
        if p.keys.listed.iter().any(|&(level, k)| !chain.iter().any(|&x| placed.places(x, level, k, c.ts))) {
            out.insert(t);
        }
    }
    out
}

/// spec/crypto.md §7 First steps: `c` is `t`'s minting by its record's key (it carries `t`'s
/// `created.0`, `t` is minted with a key and `c` is signed as `t`: no key grant is modelled), and
/// no step on `t`'s record chain is recorded before it.
fn first_steps(world: &World, placed: &StepKeys, c: &Commit, t: ThingId, chain: &[ThingId]) -> bool {
    c.signer == t && world.minted_with_key(t) && c.parts.iter().any(|p| p.thing == t && p.aspect == Aspect::CREATED) && !chain.iter().any(|&x| placed.any_before(x, c.ts))
}

/// spec/commits.md §4 Unjudgeable: a commit is unjudgeable while the record of the thing it is
/// signed as is unknown, or its key hop is not that record's key (no key grant is modelled).
fn judgeable(world: &World, c: &Commit) -> bool {
    world.minted_with_key(c.signer)
}

/// A grant write's place in the order a wait reads (spec/permissions.md §5.1 step 1): its key,
/// then its place among its commit's grant writes (on a grant its commit states or not, thing,
/// holder, index).
type Placed = (Key, (bool, ThingId, NodeId, usize));

/// Where a part sits in that order: a grant write at its place, any other part at the start of
/// its `ts`, before every grant write there (spec/permissions.md §5.2 Position).
enum At {
    Start(u64),
    Write(Placed),
}

impl At {
    fn of(c: &Commit, i: usize, world: &World) -> At {
        match &c.parts[i].body {
            Body::Held(Delta::Grant(e)) if c.is_role() => At::Write(placed(c, i, e.holder, &world.stated(c))),
            _ => At::Start(c.ts),
        }
    }
    /// Whether a grant write at `w` is ordered before it.
    fn after(&self, w: &Placed) -> bool {
        match self {
            At::Start(ts) => w.0.0 < *ts,
            At::Write(at) => w < at,
        }
    }
}

fn placed(c: &Commit, i: usize, holder: NodeId, stated: &BTreeSet<Hop>) -> Placed {
    let thing = c.parts[i].thing;
    (c.key(), (stated.contains(&(holder, thing)), thing, holder, i))
}

/// The grant writes of the held applied parts, grants and removals, of any validity, by the grant
/// each sets: a joined part is judgeable, so none is itself unjudgeable.
fn grant_writes(view: &[Commit], world: &World) -> BTreeMap<Hop, Vec<Placed>> {
    let mut out: BTreeMap<Hop, Vec<Placed>> = BTreeMap::new();
    for c in view.iter().filter(|c| c.is_role()) {
        let stated = world.stated(c);
        for (i, p) in c.parts.iter().enumerate() {
            if let Body::Held(Delta::Grant(e)) = &p.body {
                out.entry((e.holder, p.thing)).or_default().push(placed(c, i, e.holder, &stated));
            }
        }
    }
    out
}

/// spec/commits.md §4 Unjudgeable: a grant of the stated path of part `i` of `c` is neither a
/// record grant nor set by a held grant write ordered before the part. A fire of an external
/// signal reads none; a path that states no grants (a thing named twice, a bad mark) is judged as
/// it is.
fn unreached(grants: &BTreeMap<Hop, Vec<Placed>>, c: &Commit, i: usize, world: &World) -> bool {
    let p = &c.parts[i];
    let holder = match &p.body {
        Body::Held(Delta::Grant(e)) if c.is_role() => Some(e.holder),
        _ => None,
    };
    let empty = Path::default();
    let hops = world.hops(c.signer, c.paths.get(&p.thing).unwrap_or(&empty), p.thing, holder);
    let at = At::of(c, i, world);
    !p.aspect.external && hops.is_some_and(|hs| hs.iter().any(|&(e, record)| !record && !grants.get(&e).is_some_and(|ws| ws.iter().any(|w| at.after(w)))))
}

/// The commit as joined: its waiting and thrown parts count as not received.
fn without(c: &Commit, waiting: &BTreeSet<PartRef>) -> Commit {
    let mut c = c.clone();
    for (i, p) in c.parts.iter_mut().enumerate() {
        if waiting.contains(&(c.id, i)) {
            p.body = Body::Missing;
        }
    }
    c
}

/// spec/commits.md §4 Pending (drift is `parked`): the author's record known; nothing waits for a
/// part, so its parts' waits never hold the header. A commit holding only parts the node does not
/// hold is thrown out (`unknown`).
fn applies(c: &Commit, thrown: &BTreeSet<PartRef>, world: &World) -> bool {
    if !judgeable(world, c) {
        return false;
    }
    let held = |i: usize| matches!(c.parts[i].body, Body::Held(_) | Body::Parked | Body::Dropped(_)) && !thrown.contains(&(c.id, i));
    let any_thrown = (0..c.parts.len()).any(|i| thrown.contains(&(c.id, i)));
    !any_thrown || (0..c.parts.len()).any(held)
}

fn parked(h: &Held) -> BTreeSet<CommitId> {
    // Parking (spec/crdt.md §2.2): more than MAX_DRIFT ahead counts as not received.
    h.commits.iter().filter(|c| wall(c.ts) > h.now.saturating_add(MAX_DRIFT)).map(|c| c.id).collect()
}

/// The settled role timeline of a held set (its destroyed things forgotten).
pub fn timeline(h: &Held) -> Timeline {
    judged(h).1
}

/// Whether a destroyed thing keeps this part: its gone creations (headers) and `roles.0`, however
/// it was destroyed: the destruction is judged from them, and authority that passed through the
/// thing stands as its grant writes say (spec/commits.md §5 Destruction).
fn kept_when_destroyed(p: &Part) -> bool {
    p.aspect == Aspect::ROLES || p.aspect == Aspect::CREATED
}

/// `h` with every part on `things` counting as never received, but what a destruction keeps.
fn forget(h: &Held, things: &BTreeSet<ThingId>) -> Held {
    let mut n = h.clone();
    for p in n.commits.iter_mut().flat_map(|c| c.parts.iter_mut()).filter(|p| things.contains(&p.thing) && !kept_when_destroyed(p)) {
        p.body = Body::Missing;
        p.stripped.clear();
    }
    n
}

/// What a node holds at quiet (no arrival or release left to judge) of the things outside its
/// node closure, every thing not in `closure` (spec/commits.md §5 What a held thing needs): its
/// certificates alone, never content, whether or not it was ever in the node closure. `h` with
/// every content part on such a thing counting as never received: all but its creation and its
/// role commits' parts (role-class: `roles.0`, and the `sync.0` steps place keys by; `retention^.0`
/// is content).
pub fn at_quiet(h: &Held, closure: &BTreeSet<ThingId>) -> Held {
    let mut n = h.clone();
    for c in n.commits.iter_mut() {
        let role = c.is_role();
        for p in c.parts.iter_mut() {
            let certificate = role || [Aspect::CREATED, Aspect::ROLES].contains(&p.aspect);
            if closure.contains(&p.thing) || certificate || !matches!(p.body, Body::Held(_) | Body::Parked) {
                continue;
            }
            p.body = Body::Missing;
            p.stripped.clear();
        }
    }
    n
}

/// The held set as judged once its destroyed things are forgotten, with its judgment. What a destruction
/// keeps (`kept_when_destroyed`) still counts, so a purge's right reads the same before and after.
fn forgotten(h: &Held, ov: &Overlap) -> (Held, Outcome, Timeline) {
    let mut gone: BTreeSet<ThingId> = BTreeSet::new();
    loop {
        let hv = forget(h, &gone);
        let (mut o, tl) = judge(&hv, ov);
        if o.destroyed.is_subset(&gone) {
            o.destroyed = gone;
            return (hv, o, tl);
        }
        gone.extend(o.destroyed);
    }
}

pub fn evaluate(h: &Held) -> Outcome {
    judged(h).0
}

/// `evaluate` under overlap rule `ov` (`evaluate` judges by `Overlap::Held`).
pub fn evaluate_with(h: &Held, ov: &Overlap) -> Outcome {
    judged_with(h, ov).0
}

/// `evaluate` and `timeline` of one held set, judged once.
pub fn judged(h: &Held) -> (Outcome, Timeline) {
    judged_with(h, &Overlap::Held)
}

/// `judged` under overlap rule `ov`.
pub fn judged_with(h: &Held, ov: &Overlap) -> (Outcome, Timeline) {
    let (_, mut o, tl) = forgotten(h, ov);
    for c in &h.commits {
        for (i, p) in c.parts.iter().enumerate() {
            if o.destroyed.contains(&p.thing) && matches!(p.body, Body::Held(_) | Body::Parked) && !kept_when_destroyed(p) {
                o.fates.insert((c.id, i), Fate::MustDrop(DropWhy::Destroyed));
            }
        }
    }
    (o, tl)
}

/// Validity of part `i` of applied commit `c` by its authority, before any overlap: a record
/// needs none (spec/permissions.md §1); a grant write, whether it applied; any other part (a role
/// commit's `sync.0` among them), whether its delta is valid; no validity depends on a setting
/// but an external fire's (`judge`).
fn part_valid(tl: &Timeline, c: &Commit, i: usize) -> bool {
    match &c.parts[i].body {
        _ if c.parts[i].aspect == Aspect::CREATED => true,
        Body::Held(Delta::Grant(_)) if c.is_role() => tl.applied_part(c.id, i),
        _ if c.is_role() && c.parts[i].aspect == Aspect::ROLES => tl.applied_part(c.id, i),
        _ => tl.valid_part(c.id, i),
    }
}

/// The judgment of a held set with no thing forgotten, and its role timeline;
/// `Outcome::destroyed` is the things it destroys.
fn judge(h: &Held, ov: &Overlap) -> (Outcome, Timeline) {
    let now = h.now;
    let by_id: BTreeMap<CommitId, &Commit> = h.commits.iter().map(|c| (c.id, c)).collect();
    let mut o = Outcome::default();
    o.parked = parked(h);
    let dots = Dots::new(h);
    // spec/crypto.md §7 Checked keys: steps are placed by valid `sync.0` writes alone. Every
    // recording part may place at first; one that joins and is judged invalid is taken out and
    // the held set joined again, until every recording part that joins is valid.
    let mut recording: BTreeSet<PartRef> = h.commits.iter().flat_map(|c| c.parts.iter().enumerate().filter(|(_, p)| !p.keys.steps.is_empty()).map(|(i, _)| (c.id, i))).collect();
    let Joined { live, applied, waiting, thrown, revisit, view, tl, void, miskeyed } = loop {
        let j = join_held(h, &o.parked, ov, &dots, &recording);
        let fell: Vec<PartRef> = recording
            .iter()
            .filter(|r| j.applied.contains(&r.0) && !j.waiting.contains(r) && !j.thrown.contains(r))
            .filter(|r| j.live.iter().find(|c| c.id == r.0).is_some_and(|c| !part_valid(&j.tl, c, r.1) || j.void.contains(&c.id)))
            .copied()
            .collect();
        if fell.is_empty() {
            break j;
        }
        for r in fell {
            recording.remove(&r);
        }
    };
    o.revisit = revisit;
    o.applied = applied.clone();
    let is_applied = |c: &Commit| applied.contains(&c.id);

    // Validity of every part of an applied commit.
    for c in live.iter().filter(|c| is_applied(c)) {
        for (i, p) in c.parts.iter().enumerate() {
            // a part whose commit lists a key no held step places is not judged meanwhile, held
            // or not (spec/commits.md §4 Unjudgeable)
            let v = part_valid(&tl, c, i) && (p.aspect == Aspect::CREATED || !miskeyed.contains(&(c.id, p.thing)));
            o.otherwise.insert((c.id, i), v);
            o.valid.insert((c.id, i), v && (p.aspect == Aspect::CREATED || !void.contains(&c.id)));
        }
    }

    // Purge (spec/commits.md §5, spec/permissions.md §6): an applied request drops the named
    // joined or missing deltas of applied commits and marks waiting parts gone. A snapshot
    // has no writes of its own: a request naming it takes nothing.
    let mut pending_purged: BTreeSet<PartRef> = BTreeSet::new();
    for q in live.iter().filter(|q| !q.purge.is_empty() && is_applied(q) && !void.contains(&q.id)) {
        for c in live.iter().filter(|c| c.kind != CommitKind::Snapshot) {
            for i in 0..c.parts.len() {
                // a part the node does not hold is judged once fetched again
                if thrown.contains(&(c.id, i)) || !purges(&tl, q, c, i) {
                    continue;
                }
                if is_applied(c) && !waiting.contains(&(c.id, i)) {
                    let e = o.purged.entry((c.id, i)).or_insert(q.id);
                    *e = (*e).min(q.id);
                } else {
                    pending_purged.insert((c.id, i));
                }
            }
        }
    }

    // Gone deltas: expired, or purged.
    for c in &live {
        for (i, p) in c.parts.iter().enumerate() {
            let purged = o.purged.contains_key(&(c.id, i)) || pending_purged.contains(&(c.id, i));
            if c.kind != CommitKind::Snapshot && (expired(c, now) || purged) {
                o.gone.insert((c.id, p.thing, p.aspect));
            }
        }
    }
    // The settings (spec/commits.md §5 The setting): every held valid `retention^.0` body of an
    // applied commit not gone (not expired, not purged), a snapshot's by the write it carries
    for c in view.iter() {
        for (i, p) in c.parts.iter().enumerate() {
            if let Body::Held(Delta::Retention(x)) = &p.body {
                if p.aspect == Aspect::RETENTION && o.valid.get(&(c.id, i)) == Some(&true) && !o.gone.contains(&(c.id, p.thing, p.aspect)) {
                    let key = (x.written.unwrap_or(c.ts), c.signer, c.id);
                    o.settings.entry(p.thing).or_default().push((key, x.clone()));
                }
            }
        }
    }
    for v in o.settings.values_mut() {
        v.sort();
    }
    // An external fire its author's authority does not make valid (a party holding no write on
    // the thing) is valid as the rule says (spec/permissions.md §5.2 External fires); settings
    // never read fires, so judging them first is exact. It is so judged whatever its stated path
    // gives (its key hop is its signer's record's key: `judgeable`).
    for c in live.iter().filter(|c| is_applied(c) && c.kind == CommitKind::Content) {
        for (i, p) in c.parts.iter().enumerate().filter(|(_, p)| p.aspect.external) {
            if o.otherwise[&(c.id, i)] {
                continue;
            }
            let held = o.settings.get(&p.thing).map_or(&[][..], |v| &v[..]);
            let v = enabled(h, held, c, p.aspect);
            o.otherwise.insert((c.id, i), v);
            o.valid.insert((c.id, i), v && !void.contains(&c.id));
        }
    }
    // S3's rule, the last layer: overlap among deltas valid by every other rule; nothing above
    // read it (`Overlap::Valid`)
    o.void = match ov {
        Overlap::Valid => crate::overlap::void_among(h, &applied, |c, i| o.otherwise.get(&(c, i)) == Some(&true)),
        _ => void,
    };
    for (&(c, i), v) in o.valid.iter_mut() {
        if o.void.contains(&c) && by_id[&c].parts[i].aspect != Aspect::CREATED {
            *v = false;
        }
    }
    let delta_valid: BTreeMap<DeltaRef, bool> = live
        .iter()
        .filter(|c| is_applied(c) && c.kind == CommitKind::Content)
        .flat_map(|c| c.parts.iter().enumerate().map(|(i, p)| ((c.id, p.thing, p.aspect), o.valid[&(c.id, i)])))
        .collect();

    // destroyed: every creation joined of the thing is gone (notes/expiry-creation-design.md §3)
    let joined = || view.iter().flat_map(|c| c.parts.iter().map(move |p| (c, p))).filter(|(_, p)| creation(p).is_some());
    o.destroyed = joined().map(|(_, p)| p.thing).filter(|&t| joined().filter(|(_, p)| p.thing == t).all(|(c, p)| o.gone.contains(&(c.id, t, p.aspect)))).collect();
    let gone_m = o.gone.clone();
    let valid_m = o.valid.clone();
    let is_gone = |c: CommitId, t: ThingId, a: Aspect| gone_m.contains(&(c, t, a));

    // A content body held without its own writes (`Part::stripped`) with no reason (gone for a
    // purge that fell) counts as never received (spec/permissions.md §6). One this node stripped of
    // another delta's writes stays held.
    let never_received = |c: &Commit, p: &Part| -> bool { c.kind == CommitKind::Content && !is_gone(c.id, p.thing, p.aspect) && body(p).is_some() && p.stripped.contains(&c.id) };

    // Snapshot validity and contribution.
    let snap_ok = |c: &Commit, i: usize| valid_m.get(&(c.id, i)) == Some(&true);

    // Build each aspect's state: the join of the valid held bodies, invalid deltas un-merged
    // (spec/crdt.md §4.6: only their own writes go; a valid snapshot's copies stay), gone
    // deltas stripped (spec/crdt.md §4.7). `bodies`: what each held body contributes.
    let mut aspects: BTreeSet<(ThingId, Aspect)> = BTreeSet::new();
    for c in &live {
        for p in &c.parts {
            if !c.is_role() && body(p).is_some() {
                aspects.insert((p.thing, p.aspect));
            }
        }
    }
    let mut contrib: BTreeMap<(ThingId, Aspect), Vec<(CommitId, Frag)>> = BTreeMap::new();
    for &(t, a) in &aspects {
        // a signal has no current value: nothing of it joins (spec/data-model.md §2)
        if a.signal {
            o.reads.insert((t, a), None);
            o.states.insert((t, a), Frag::empty(0));
            continue;
        }
        let mut snaps: Vec<(CommitId, Frag)> = Vec::new();
        let mut own: Vec<(CommitId, Frag)> = Vec::new();
        for c in &view {
            for (i, p) in c.parts.iter().enumerate() {
                if p.thing != t || p.aspect != a {
                    continue;
                }
                let Some(f) = body(p) else { continue };
                match c.kind {
                    // an expiring snapshot ends whole at its expiry (spec/crdt.md §4.7)
                    CommitKind::Snapshot if snap_ok(c, i) && !never_received(c, p) && !expired(c, now) => snaps.push((c.id, f.clone())),
                    CommitKind::Content if !never_received(c, p) => own.push((c.id, f.clone())),
                    _ => {}
                }
            }
        }
        let invalid = |d: &Dot| dots.commit(t, a, d).is_some_and(|c| delta_valid.get(&(c, t, a)) == Some(&false));
        let mut bodies = Vec::new();
        for (id, mut f) in own {
            f.unmerge(&invalid);
            bodies.push((id, f));
        }
        bodies.extend(snaps);
        let bodies: Vec<(CommitId, Frag)> = bodies.into_iter().map(|(id, f)| (id, dots.strip(t, a, &f, &|c| is_gone(c, t, a)))).collect();
        let st = join(bodies.iter().map(|x| x.1.clone()));
        o.bodies.insert((t, a), bodies.iter().map(|x| x.1.clone()).collect());
        o.reads.insert((t, a), st.read());
        o.states.insert((t, a), st);
        contrib.insert((t, a), bodies);
    }

    // Replaced bodies (spec/commits.md §5 Bodies and deaths): a held valid body holding a write
    // dead in the state (not held there, or held there and not winning, spec/crdt.md §4.8),
    // joining into the state leaving it unchanged (the write is dead, not un-merged). Only writes
    // lasting at least as long as the body's own supersede it (spec/crdt.md §4.8): a body is
    // judged against the state of those alone: what the cover ending with it carries
    // (`snapshot_state`).
    let expiry: BTreeMap<CommitId, u64> = h.commits.iter().filter_map(|k| k.expires.map(|e| (k.id, e))).collect();
    for c in view.iter().filter(|c| !c.is_role()) {
        for (i, p) in c.parts.iter().enumerate() {
            let Some(f) = body(p) else { continue };
            let (t, a) = (p.thing, p.aspect);
            // a signal write is replaced the moment it is written (spec/commits.md §5 Signals):
            // history from its own `ts` under the entry governing its AK
            if a.signal {
                if c.kind != CommitKind::Content || valid_m.get(&(c.id, i)) != Some(&true) || never_received(c, p) {
                    continue;
                }
                o.replaced.insert((c.id, i));
                o.replaced_at.insert((c.id, i), Some(wall(c.ts)));
                o.oldest_dead.insert((c.id, i), c.ts);
                if o.in_history(t, a, wall(c.ts), c.ts, now) && !o.purged.contains_key(&(c.id, i)) {
                    o.history.entry((t, a)).or_default().extend(writes(f).iter().map(|(n, _)| (death::stamp(n).clone(), c.id)));
                }
                continue;
            }
            let Some(bodies) = contrib.get(&(t, a)) else { continue };
            if valid_m.get(&(c.id, i)) != Some(&true) || never_received(c, p) {
                continue;
            }
            let lasts = c.expires.unwrap_or(NEVER);
            let shorter = |x: CommitId| is_gone(x, t, a) || expiry.get(&x).is_some_and(|&e| e < lasts);
            let b = dots.strip(t, a, f, &|x| is_gone(x, t, a));
            let bodies: Vec<(CommitId, Frag)> = bodies.iter().map(|(id, bf)| (*id, dots.strip(t, a, bf, &shorter))).collect();
            let st = join(bodies.iter().map(|x| x.1.clone()));
            // a write it holds that is dead in the state: not held there, or winning in the body
            // and held there but not winning (spec/crdt.md §4.8: a text element's creation under
            // a winning delete or pruned by a reset while its element's record stays for a later
            // flag, a position write beaten by a move)
            let (held, won, wins) = (keys(&st), winning(&st), winning(&b));
            let gone: Vec<(Name, Frag)> = writes(&b).into_iter().filter(|(n, _)| !holds(&held, n) || wins.contains(&death::key(n)) && !won.contains(&death::key(n))).collect();
            if gone.is_empty() || !covers(&st, &b) {
                continue;
            }
            o.replaced.insert((c.id, i));
            // per gone write, the earliest `ts` among the held valid writes superseding it, read
            // from any other held valid body holding one (spec/crdt.md §4.8; its own commit, or a
            // snapshot carrying it, a valid snapshot's copy of a write whose own delta is held
            // invalid included: each by its own `ts`); none held: the superseder's own `ts`. A text
            // element's creation dies only by a delete stamped after the latest undelete of the
            // element held. A body counts from the latest of its writes' deaths (its
            // replacement), a snapshot's leaving out those a held valid snapshot stamped later
            // carries as a winning write (that one keeps it)
            let died = |w: &Frag| -> Option<u64> {
                let ws = winning(w);
                let name = ws.iter().next();
                let at = name.map(|n| death::stamp(n).clone());
                // the element of a text creation, and the latest undelete held there: a flag
                // write at the element that does not supersede the creation
                let creation = name.is_some_and(|n| matches!(n.last(), Some(Step::Created(_))));
                let elem = name.filter(|_| creation).map(|n| n[..n.len() - 1].to_vec());
                let undeleted = elem.as_ref().and_then(|e| {
                    bodies.iter().flat_map(|(_, bf)| writes(bf)).filter(|(n, x)| matches!(n.last(), Some(Step::Flag(_))) && death::key(n)[..n.len() - 1] == e[..] && !supersedes(x, w)).map(|(n, _)| death::stamp(&n).clone()).max()
                });
                let mut first: Option<u64> = None;
                let mut own_ts: Option<u64> = None;
                for (b_id, bf) in &bodies {
                    for (n, x) in writes(bf) {
                        if at.as_ref().is_some_and(|s| death::stamp(&n) < s) || !supersedes(&x, w) {
                            continue;
                        }
                        if matches!(n.last(), Some(Step::Flag(_))) && undeleted.as_ref().is_some_and(|u| death::stamp(&n) <= u) {
                            continue;
                        }
                        let wt = wall(death::stamp(&n).ts);
                        own_ts = Some(own_ts.map_or(wt, |x| x.min(wt)));
                        if *b_id != c.id {
                            first = Some(first.map_or(wt, |x| x.min(wt)));
                        }
                    }
                }
                first.or(own_ts)
            };
            let carried_later = |n: &Name| {
                view.iter().any(|s| {
                    s.kind == CommitKind::Snapshot
                        && s.ts > c.ts
                        && s.parts.iter().enumerate().any(|(j, q)| snap_ok(s, j) && q.thing == t && q.aspect == a && !never_received(s, q) && body(q).is_some_and(|sf| winning(sf).contains(&death::key(n))))
                })
            };
            let dating: Vec<&(Name, Frag)> = gone.iter().filter(|(n, _)| c.kind != CommitKind::Snapshot || !carried_later(n)).collect();
            let at = dating.iter().filter_map(|(_, w)| died(w)).max();
            let w = dating.iter().map(|(n, _)| death::stamp(n).ts).min().unwrap_or(c.ts);
            o.replaced_at.insert((c.id, i), at);
            o.oldest_dead.insert((c.id, i), w);
            // under purge on replace by the current setting; history() while it keeps it (nothing
            // dates a body nothing held supersedes: not history)
            if at.is_some_and(|r| o.purges(t, a, r, w)) {
                o.under_purge.insert((c.id, i));
            }
            if at.is_some_and(|r| o.in_history(t, a, r, w, now)) && !o.purged.contains_key(&(c.id, i)) {
                o.history.entry((t, a)).or_default().extend(gone.iter().map(|(n, _)| (death::stamp(n).clone(), c.id)));
            }
        }
    }

    // Fates.
    let mut fates = BTreeMap::new();
    for c in by_id.values() {
        for (i, p) in c.parts.iter().enumerate() {
            if matches!(p.body, Body::Held(_) | Body::Parked) {
                let (f, owed) = if thrown.contains(&(c.id, i)) { (Fate::MustDrop(DropWhy::Unknown), false) } else { fate(c, i, p, &o, &live, &tl, h.me, &pending_purged, &waiting, now, &never_received, &is_gone, &dots) };
                fates.insert((c.id, i), f);
                if owed {
                    o.owed.insert((c.id, i));
                    // the path the cover `me` owes states: one holding the right over the body
                    if let Some(path) = tl.my_right(p.thing, (c.id, i)) {
                        o.cover_along.entry((p.thing, p.aspect)).or_insert(path);
                    }
                }
            }
        }
    }
    o.fates = fates;
    o.my_paths = tl.writes_along();

    // A dropped body whose cover no longer stands counts as never received.
    let stands = |by: CommitId, t: ThingId, a: Aspect| -> bool {
        by_id.get(&by).is_some_and(|s| {
            s.kind == CommitKind::Snapshot
                && o.applied.contains(&s.id)
                && s.parts.iter().enumerate().any(|(j, q)| {
                    q.thing == t && q.aspect == a && matches!(q.body, Body::Held(_) | Body::Dropped(_)) && o.valid.get(&(s.id, j)) == Some(&true)
                })
        })
    };
    for c in &h.commits {
        for (i, p) in c.parts.iter().enumerate() {
            if let Body::Dropped(by) = p.body {
                if !stands(by, p.thing, p.aspect) {
                    o.uncovered.insert((c.id, i));
                }
            }
        }
    }

    // Timing: every clock value past `now` at which the output may change (drift, expiry,
    // keep-until).
    for c in &h.commits {
        if o.parked.contains(&c.id) {
            o.deadlines.insert(wall(c.ts) - MAX_DRIFT);
        }
        o.deadlines.extend(c.expires);
        o.deadlines.insert(kept_until(c));
        for (i, p) in c.parts.iter().enumerate() {
            if let Some(Some(r)) = o.replaced_at.get(&(c.id, i)) {
                o.deadlines.insert(o.out(p.thing, p.aspect, *r, o.oldest_dead.get(&(c.id, i)).copied().unwrap_or(c.ts)));
            }
            // a signal's keep bound (`signal_kept`), whatever its validity: an invalid fire of
            // `me`'s own stays until it
            if p.aspect.signal {
                o.deadlines.insert(o.out(p.thing, p.aspect, wall(c.ts), c.ts));
            }
            // a live delta's live bound
            if o.live_delta(c, i) {
                o.deadlines.insert(o.live_until(p.thing, p.aspect, c.ts));
            }
        }
    }
    o.deadlines.retain(|&t| t > now && t != NEVER);

    // Forbidden writes: any write of a gone delta still held.
    for c in &h.commits {
        for (i, p) in c.parts.iter().enumerate() {
            // a waiting body is stripped of others' values only when its commit applies; one the
            // node does not hold goes
            if matches!(o.fates.get(&(c.id, i)), Some(Fate::Keep(KeepWhy::Pending) | Fate::MustDrop(DropWhy::Unknown))) {
                continue;
            }
            let Some(f) = body(p) else { continue };
            for (n, own) in dots.writes_of(p.thing, p.aspect, f, &|x| o.gone.contains(&(x, p.thing, p.aspect))) {
                o.forbidden.insert(((c.id, i), (own, p.thing, p.aspect), n));
            }
        }
    }
    (o, tl)
}

/// The wall ms before which a commit's bodies are must-hold at every node whatever the settings:
/// a purge request's floor `wall(ts) + ROLE_KEEP` for a commit carrying one (spec/commits.md §5
/// Purge), else 0. History counts from the held set and the settings (`Outcome::out`).
pub fn kept_until(c: &Commit) -> u64 {
    if c.purge.is_empty() { 0 } else { wall(c.ts).saturating_add(ROLE_KEEP) }
}

/// Whether a signal body is kept: in history from its own `ts` (spec/commits.md §5 Signals), or
/// before its commit's purge floor.
pub fn signal_kept(o: &Outcome, c: &Commit, p: &Part, now: u64) -> bool {
    now < kept_until(c) || o.in_history(p.thing, p.aspect, wall(c.ts), c.ts, now)
}

/// A body's fate, and whether `me` owes it a covering snapshot (`Outcome::owed`).
#[allow(clippy::too_many_arguments)]
fn fate(
    c: &Commit,
    i: usize,
    p: &Part,
    o: &Outcome,
    live: &[&Commit],
    tl: &Timeline,
    me: NodeId,
    pending_purged: &BTreeSet<PartRef>,
    waiting: &BTreeSet<PartRef>,
    now: u64,
    never_received: &dyn Fn(&Commit, &Part) -> bool,
    is_gone: &dyn Fn(CommitId, ThingId, Aspect) -> bool,
    dots: &Dots,
) -> (Fate, bool) {
    let pr = (c.id, i);
    if c.is_role() {
        return (Fate::Keep(KeepWhy::Role), false);
    }
    let waits = !o.applied.contains(&c.id) || waiting.contains(&pr);
    // a waiting part past its expiry goes (spec/commits.md §5); an unjoinable body cannot be
    // stripped, so a purge or expiry drops it whole (spec/versioning.md §2)
    if (waits && expired(c, now)) || (p.body == Body::Parked && (expired(c, now) || o.purged.contains_key(&pr) || pending_purged.contains(&pr))) {
        return (Fate::MustDrop(DropWhy::Gone), false);
    }
    let (t, a) = (p.thing, p.aspect);
    let copy = body(p).is_some_and(|f| !dots.writes_of(t, a, f, &|x| is_gone(x, t, a)).is_empty());
    if !waits && p.body != Body::Parked && o.valid.get(&pr) == Some(&false) && c.signer != me {
        return (Fate::MustDrop(DropWhy::Invalid), false);
    }
    if waits || p.body == Body::Parked {
        if pending_purged.contains(&pr) {
            return (Fate::Leftover(LeftoverWhy::PendingPurged), false);
        }
        // a waiting body keeps its body, copies of gone writes included, until its commit
        // applies (spec/commits.md §5, spec/crdt.md §4.7 Gone writes)
        return (Fate::Keep(KeepWhy::Pending), false);
    }
    // a signal body is never covered (no state to snapshot): kept until its keep bound, then it
    // may go, whole or as an expired or purged leftover (spec/commits.md §5 Signals)
    if p.aspect.signal && !signal_kept(o, c, p, now) {
        return (Fate::MayDrop(DropWhy::PastBound), false);
    }
    // an expiring snapshot's body goes whole at its expiry (spec/crdt.md §8)
    if expired(c, now) && c.kind == CommitKind::Snapshot {
        return (Fate::MustDrop(DropWhy::Gone), false);
    }
    if expired(c, now) {
        return (Fate::Leftover(LeftoverWhy::Expired), false);
    }
    if o.purged.contains_key(&pr) {
        return (Fate::Leftover(LeftoverWhy::Purged), false);
    }
    if never_received(c, p) {
        return (Fate::NeverReceived, false);
    }
    if p.aspect.signal {
        return (Fate::Keep(KeepWhy::Until), false);
    }
    // A body carrying a copy of a gone write is held as its leftover, and is a body
    // like a whole one for its mode and covering (spec/commits.md §5 Dropping a body).
    let ws = body(p).map_or_else(|| Frag::empty(0), |f| dots.strip(t, a, f, &|x| is_gone(x, t, a)));
    let keep = |why| if copy { Fate::Leftover(LeftoverWhy::Copy) } else { Fate::Keep(why) };
    if now < kept_until(c) {
        return (keep(KeepWhy::Until), false);
    }
    // fixed retention is never out of history
    if p.aspect.fixed() {
        return (keep(KeepWhy::Plain), false);
    }
    // Covers: a valid snapshot ending no earlier than the body (spec/commits.md §5 Covered: a
    // lasting one any body, one expiring at T a body expiring by T) whose part on the aspect
    // covers the body by the join; a snapshot body only by one stamped later, or at the same `ts`
    // by one with a lower commit ID (covered-equal, spec/sync-compaction.md §1); another node's
    // own cover never (only its writer drops a held body under it, spec/commits.md §5 Covered).
    // Each with whether its commit holds the purge right over the body.
    let outlasts = |s: &Commit| s.expires.unwrap_or(NEVER) >= c.expires.unwrap_or(NEVER) && !expired(s, now);
    let covering: Vec<(CommitId, bool)> = live
        .iter()
        .filter(|s| s.kind == CommitKind::Snapshot && s.id != c.id && o.applied.contains(&s.id) && outlasts(s) && !(c.kind == CommitKind::Snapshot && (c.ts, s.id) > (s.ts, c.id)) && (!s.own_cover || s.signer == me))
        .filter(|s| {
            s.parts.iter().enumerate().any(|(j, q)| {
                q.thing == t && q.aspect == a && o.valid.get(&(s.id, j)) == Some(&true) && !never_received(s, q) && body(q).is_some_and(|sw| covers(sw, &ws))
            })
        })
        .map(|s| (s.id, s.parts.iter().enumerate().any(|(j, q)| q.thing == t && q.aspect == a && tl.part_right((s.id, j), pr))))
        .collect();
    let by_right = covering.iter().find(|x| x.1).map(|x| x.0);
    let by_any = by_right.or(covering.first().map(|x| x.0));
    let right = tl.my_right(t, pr).is_some();
    // spec/commits.md §5 The setting: in history, kept (compaction may not drop it); under purge on
    // replace, gone at every node once a right holder covers it and the clock reaches its
    // replacement, owed by a right holder until then; out of history, any valid writer's cover
    // drops it (Tess's decision 4, notes/engine-retention-history.md). A live delta (held valid,
    // not replaced) is kept to its aspect's live bound, then drops under any cover as a replaced
    // one out of history (spec/commits.md §5 Kept while live; its author's own covers only is
    // node-sync's rule, spec/sync-compaction.md §1 own bodies, AMBIGUITIES 70). A live delta held invalid
    // (the author's own, kept by spec/permissions.md §6) is no live delta of that rule.
    if c.kind != CommitKind::Snapshot && !o.replaced.contains(&pr) && o.valid.get(&pr) != Some(&true) {
        return (keep(KeepWhy::Plain), false);
    }
    if o.live_delta(c, i) && now < o.live_until(t, a, c.ts) {
        return (keep(KeepWhy::Live), false);
    }
    let kept = o.replaced_at.get(&pr).copied().flatten().is_some_and(|r| o.kept(t, a, r, o.oldest_dead.get(&pr).copied().unwrap_or(c.ts), now));
    let under = o.under_purge.contains(&pr);
    let owes = under && by_right.is_none() && right;
    match (by_right, by_any) {
        (Some(by), _) if under && !kept => (Fate::MustDrop(DropWhy::Covered { by }), false),
        (_, Some(_)) if kept => (keep(KeepWhy::Until), false),
        (_, Some(by)) => (Fate::MayDrop(DropWhy::Covered { by }), owes),
        (_, None) => (keep(KeepWhy::Plain), owes),
    }
}

/// The covering snapshot `me` writes for an aspect from its whole state (spec/commits.md §2), its
/// purge-by `writer`, ending at `ends` (`None`: lasting): what a writer owes for an `owed` body
/// ending then (`owed_covers`), or writes to compact. It carries `snapshot_state`.
pub fn cover(h: &Held, o: &Outcome, thing: ThingId, aspect: Aspect, ends: Option<u64>, id: CommitId, ts: u64) -> Commit {
    let f = snapshot_state(h, o, thing, aspect, ends);
    let part = Part { thing, aspect, purge_by: PurgeBy::Writer, body: Body::Held(Delta::Writes(f)), stripped: Default::default(), replaces: None, keys: Default::default() };
    // along a path holding the right over what it owes there, else one giving `me` write
    let path = o.cover_along.get(&(thing, aspect)).or(o.my_paths.get(&thing)).cloned().unwrap_or_default();
    Commit { id, signer: h.me, author: h.me, paths: [(thing, path)].into(), ts, expires: ends, kind: CommitKind::Snapshot, parts: vec![part], purge: vec![], frontier: None, undoes: None, own_cover: false, boxes: vec![] }
}

/// The covers `me` owes (`Outcome::owed`): per aspect, one ending when each owed body ends (a
/// cover lasts as long as what it covers, spec/commits.md §5 Purge on replace).
pub fn owed_covers(h: &Held, o: &Outcome) -> BTreeSet<(ThingId, Aspect, Option<u64>)> {
    o.owed
        .iter()
        .filter_map(|&(c, i)| {
            let c = h.commits.iter().find(|x| x.id == c)?;
            let p = &c.parts[i];
            Some((p.thing, p.aspect, c.expires))
        })
        .collect()
}

/// What a snapshot of an aspect ending at `ends` carries: the state as it reads just before then
/// (spec/crdt.md §8 Values): the join of the bodies, each without the writes ending sooner, so
/// with every write only those superseded; lasting (`None`), without every write with an end.
/// It is the state a write ending then dies in (spec/crdt.md §4.8).
pub fn snapshot_state(h: &Held, o: &Outcome, thing: ThingId, aspect: Aspect, ends: Option<u64>) -> Frag {
    let dots = Dots::new(h);
    let sooner = |c: CommitId| h.commits.iter().any(|k| k.id == c && k.expires.is_some_and(|e| ends.is_none_or(|t| e < t)));
    join(o.bodies.get(&(thing, aspect)).into_iter().flatten().map(|f| dots.strip(thing, aspect, f, &sooner)))
}

/// The join of fragments, pruned (spec/crdt.md §4.1, §7); nothing is the empty register.
pub fn join(fs: impl IntoIterator<Item = Frag>) -> Frag {
    let mut out = Frag::empty(0);
    for f in fs {
        out.join(f);
    }
    out
}

/// Carries out the fates: strips leftovers, drops bodies that must go, makes the uncovered and
/// the never received missing, throws out the commits to revisit, and also drops the one `may`
/// names. The result is what the node holds next.
pub fn act(h: &Held, o: &Outcome, may: Option<PartRef>) -> Held {
    let dots = Dots::new(h);
    let mut n = h.clone();
    n.commits.retain(|c| !o.revisit.contains(&c.id));
    for c in &mut n.commits {
        for (i, p) in c.parts.iter_mut().enumerate() {
            if o.uncovered.contains(&(c.id, i)) {
                p.body = Body::Missing;
                p.stripped.clear();
                continue;
            }
            let Some(&f) = o.fates.get(&(c.id, i)) else { continue };
            let (t, a) = (p.thing, p.aspect);
            match f {
                // a body that stays held holds no gone write (spec/crdt.md §4.7), whatever else
                // its fate says
                Fate::Leftover(_) | Fate::Keep(_) | Fate::MayDrop(_) if f != Fate::Keep(KeepWhy::Pending) && may != Some((c.id, i)) => {
                    if let Body::Held(Delta::Writes(f)) = &mut p.body {
                        let drop = |x: CommitId| o.gone.contains(&(x, t, a));
                        p.stripped.extend(dots.writes_of(t, a, f, &drop).into_iter().map(|x| x.1));
                        *f = dots.strip(t, a, f, &drop);
                    }
                }
                Fate::MustDrop(DropWhy::Gone | DropWhy::Invalid | DropWhy::Unknown | DropWhy::Destroyed) | Fate::NeverReceived => {
                    p.body = Body::Missing;
                    p.stripped.clear();
                }
                Fate::MustDrop(DropWhy::Covered { by }) => p.body = Body::Dropped(by),
                Fate::MayDrop(DropWhy::Covered { by }) if may == Some((c.id, i)) => p.body = Body::Dropped(by),
                Fate::MayDrop(DropWhy::PastBound) if may == Some((c.id, i)) => {
                    p.body = Body::Missing;
                    p.stripped.clear();
                }
                _ => {}
            }
        }
    }
    n
}
