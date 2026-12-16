//! The trust store (notes/forks.md, Detection and sides): this node's sides in forks,
//! durable in one local record (`records::SIDES`), fed to the walk as its trust set. With the
//! `osis` API the one home of fork types outside osis-perm (the coherence rule;
//! tools/policy.py).
//!
//! A side is recorded per fork (R, holder) by default or by `Engine::choose`
//! (spec/validity.md §5.2 Sides): R trusted as this node makes it (its own), or where an
//! update brought another party's seed of R while the reading before applied R (held first);
//! with no order between R and its seeds, nothing, the fork only told. A recorded side stays
//! until chosen otherwise or until R is forgotten (`forget_commit`: a side's owner is R); a
//! trusted write the walk cannot apply is void there.

use crate::engine::maps::{JMap, Indexed};
use crate::engine::{records, Core, Tx};
use crate::error::{Error, Result};
use crate::events::Origin;
use osis_schema::core_types::{ForkFound, ForkSide};
use osis_base::{CommitId, Actor, Tid, Value, Weak};
use crate::engine::rec::Rec;
use osis_perm::WriteId;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use osis_blob::Head;
use osis_base::memo::Memo;

crate::engine::group::derived! {
shared
/// What the forks held give each thing.
pub(crate) struct Views {
    /// The forks held (`State::forks_held`).
    forks: Memo<(), Arc<Vec<crate::sides::Fork>>> = "forks",
    /// Per thing, the forks whose forked thing's reach holds it (`State::forks_reaching`).
    forks_of: Memo<Tid, Arc<Vec<crate::sides::Fork>>> = "forks of",
    /// Per list of forks, a walk per side of them (`State::side_walks`).
    side_walks: Memo<Arc<Vec<crate::sides::Fork>>, Arc<Vec<crate::sides::SideWalk>>> = "side walks",
    /// Per thing, the best role a side gives this node there (`State::side_role`).
    side_roles: Memo<Tid, Option<osis_base::Role>> = "side roles",
    /// The things this node holds pending (`State::fork_pending`).
    fork_pending: Memo<(), Arc<std::collections::BTreeSet<Tid>>> = "fork pending",
}
}

crate::engine::group::derived! {
/// What a fork's readings give.
pub(crate) struct Memos {
    /// `Engine::unit_head` per thing.
    unit_heads: Memo<Tid, Option<crate::sync::UnitHead>> = "unit heads",
    /// The view of every thing's readings (`Engine::readings`).
    readings: Memo<(), Arc<crate::sides::Readings>> = "readings",
}
}

/// The side taken in one fork.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Side {
    /// R (the author's removal) is trusted; else the walk's side (the holder's).
    pub trust: bool,
    /// Taken by `Engine::choose`, not by default.
    pub chosen: bool,
}

/// An open fork as the engine reports it (`Engine::forks`, the `fork` notification):
/// `author`'s grant write `op` of `commit`, lowering `holder` on `target`, which held writes
/// `author` had not received void; trusting it turns that around.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForkInfo {
    pub commit: CommitId,
    pub op: u32,
    /// A thing, or a key (a fork over a key's grant, spec/permissions.md §2.4 Key grants).
    pub holder: Actor,
    pub target: Tid,
    pub author: Tid,
    /// The side taken here, if any (none: the walk's, nothing recorded).
    pub side: Option<Side>,
}

/// The sides recorded per fork, an index (`Engine::run` persists them when the
/// transaction changed any). `None`: the fork was told and no side is recorded (no order).
#[derive(Clone, Default)]
pub struct Sides {
    map: JMap<(WriteId, Actor), Option<Side>>,
    /// The sides recorded before their fork was found (Its own at write, held first of no fork
    /// yet): told once it is. True once a seed of R was held: judged again at every update and
    /// choice (`tell_untold`).
    untold: JMap<(WriteId, Actor), bool>,
}

impl Sides {
    pub(crate) fn decode(bytes: &[u8]) -> Result<Sides> {
        let bad = || Error::Corrupt("sides");
        let Some(Value::List(items)) = Value::from_bytes(bytes) else { return Err(bad()) };
        let (mut map, mut untold) = (JMap::default(), JMap::default());
        for it in items {
            let Value::List(f) = it else { return Err(bad()) };
            match f.as_slice() {
                [Value::Bytes(c), Value::Int(op), holder @ Value::Bytes(_), Value::Int(flags)] => {
                    let commit = CommitId(c.as_slice().try_into().map_err(|_| bad())?);
                    let op = u32::try_from(*op).map_err(|_| bad())?;
                    let holder = <Actor as Rec>::from(holder).ok_or_else(bad)?;
                    let side = (flags & 4 == 0).then_some(Side { trust: flags & 1 == 1, chosen: flags & 2 == 2 });
                    map.insert((WriteId(commit, op), holder), side);
                    if flags & 8 != 0 {
                        untold.insert((WriteId(commit, op), holder), flags & 16 != 0);
                    }
                }
                _ => return Err(bad()),
            }
        }
        map.commit();
        untold.commit();
        Ok(Sides { map, untold })
    }

    fn encode(&self) -> Vec<u8> {
        let flags = |k: &(WriteId, Actor), s: &Option<Side>| s.map_or(4, |s| i64::from(s.trust) | i64::from(s.chosen) << 1) | i64::from(self.untold.contains_key(k)) << 3 | i64::from(self.untold.get(k) == Some(&true)) << 4;
        let items: Vec<Value> = self.map.iter().map(|(k @ (w, m), s)| Value::List(vec![Value::Bytes(w.0 .0.to_vec()), Value::Int(i64::from(w.1)), m.to(), Value::Int(flags(k, s))])).collect();
        Value::List(items).to_bytes()
    }

    /// The trust set: the ops of the sides that trust R.
    pub(crate) fn trust(&self) -> BTreeSet<WriteId> {
        self.map.iter().filter(|(_, s)| s.is_some_and(|s| s.trust)).map(|(k, _)| k.0).collect()
    }

    /// Whether a side recorded trusts `op`.
    fn trust_of(&self, op: &WriteId) -> bool {
        self.map.range((*op, Actor::Thing(Tid::from_bytes([0; osis_base::format::TID_LEN])))..).take_while(|(k, _)| k.0 == *op).any(|(_, s)| s.is_some_and(|s| s.trust))
    }

    /// The side recorded in fork (R, holder).
    pub(crate) fn get(&self, op: WriteId, holder: Actor) -> Option<Side> {
        self.map.get(&(op, holder)).copied().flatten()
    }

    /// Whether commit `c` holds the R of a fork told here.
    pub(crate) fn names(&self, c: &CommitId) -> bool {
        self.map.range(first_of(c)..).next().is_some_and(|(k, _)| k.0 .0 == *c)
    }

    /// Whether fork (R, holder) was told.
    fn told(&self, op: WriteId, holder: Actor) -> bool {
        self.map.contains_key(&(op, holder)) && !self.untold.contains_key(&(op, holder))
    }

    /// Records `side` in fork (`op`, `holder`); a side recorded in a fork not yet told stays
    /// untold until `tell`.
    fn set(&mut self, op: WriteId, holder: Actor, side: Option<Side>) {
        if side.is_some() && !self.map.contains_key(&(op, holder)) {
            self.untold.insert((op, holder), false);
        }
        self.map.insert((op, holder), side);
    }

    /// A seed of `op` is held: each untold side recorded in its forks is judged from now on.
    fn seeded(&mut self, op: WriteId) {
        let ks: Vec<(WriteId, Actor)> = self.untold.range((op, Actor::Thing(Tid::from_bytes([0; osis_base::format::TID_LEN])))..).take_while(|(k, _)| k.0 == op).filter(|(_, s)| !**s).map(|(k, _)| *k).collect();
        for k in ks {
            self.untold.insert(k, true);
        }
    }

    /// Fork (`op`, `holder`) is told.
    fn tell(&mut self, op: WriteId, holder: Actor) {
        self.untold.remove(&(op, holder));
        if !self.map.contains_key(&(op, holder)) {
            self.map.insert((op, holder), None);
        }
    }

    fn forget(&mut self, k: &(WriteId, Actor)) {
        self.map.remove(k);
        self.untold.remove(k);
    }
}

/// The least key of commit `c`'s forks.
fn first_of(c: &CommitId) -> (WriteId, Actor) {
    (WriteId(*c, 0), Actor::Thing(Tid::from_bytes([0; osis_base::format::TID_LEN])))
}

impl Sides {
    /// Whether the running transaction changed a side.
    fn changed(&self) -> bool {
        self.map.changed() || self.untold.changed()
    }
}

impl Indexed for Sides {
    fn commit(&mut self) {
        self.map.commit();
        self.untold.commit();
    }
    fn writes(&self) -> u64 {
        self.map.writes() + self.untold.writes()
    }
}

/// Records the sides the timeline update that reported `c` decides (spec/validity.md §5.2
/// Sides), feeds the trust set to the walk when one trusts, and tells each fork once (a `fork`
/// notification). Its own: each lowering a trust set may hold that this node made, trusted as it
/// is made (a choice), and R not trusted where one of R's seeds is its own. Held first: R
/// trusted where the update brought another party's seed of R and the reading before applied
/// R, other than as a may-grant grant. Else nothing is recorded (No order), and a later update
/// bringing a seed may still record it. The fork lowerings read the held grant writes, so a
/// commit leaving (`Changed::held`, no op new or moved) is judged again too.
pub(crate) fn after_update(core: &mut Core, c: &osis_perm::Changed) {
    if c.ops.is_empty() && c.held.is_empty() {
        return;
    }
    // the sides recorded trusted now, and whether a choice dropped one (the walk fed anew)
    let mut add = BTreeSet::new();
    let mut dropped = false;
    // Its own, recorded as it is made: each lowering a trust set may hold that the update
    // brought of this node's own making, a choice. Invariant: only `apply::apply_local` (a
    // commit this engine built) gives `Local`, kept in the commit's record; a copy of its commit
    // reaching it from outside is another party's.
    let own = |core: &Core, c: &CommitId| core.ix.commits.get(c).is_some_and(|m| m.origin == Origin::Local);
    let made: BTreeSet<CommitId> = c.fresh.iter().filter(|s| own(core, s)).copied().collect();
    if !made.is_empty() {
        for op in core.timelines().contested_of(&made) {
            // (one the reading applies as a may-grant grant is no explicit lowering)
            if core.timelines().way(&op) == Some(osis_perm::paths::Way::MayGrant) {
                continue;
            }
            let Some((_, holder, _)) = core.timelines().grant_op(&op) else { continue };
            dropped |= record(core, op, holder, Side { trust: true, chosen: false });
            core.judge_gives([op.0]);
            add.insert(op);
        }
        feed_with(core, dropped, &add);
    }
    // the recorded sides whose R may have become a fork (R and a seed of R): its own made now,
    // and each R a commit brought now seeds
    let fresh: BTreeSet<CommitId> = c.fresh.iter().copied().collect();
    let fresh_seeds = core.timelines().seeded_by(&fresh);
    let mut seeded = fresh_seeds.clone();
    seeded.extend(add.iter().copied());
    let first = held_first(core, c);
    // held first records R whether or not it is an open fork now: a seed void at its arrival
    // makes one later, with no seed fresh then
    let found_all = core.timelines_mut().aside().forks();
    for &op in first.iter().filter(|op| !found_all.contains(op)) {
        let Some((_, holder, _)) = core.timelines().grant_op(&op) else { continue };
        core.sides.set(op, holder, Some(Side { trust: true, chosen: false }));
        core.judge_gives([op.0]);
        add.insert(op);
    }
    for op in found_all.iter().copied() {
        let Some((_, holder, _)) = core.timelines().grant_op(&op) else { continue };
        if core.sides.get(op, holder).is_some() {
            continue;
        }
        let trust = first.contains(&op);
        // its own lowering among R's seeds: R cannot stand beside it, so the node is on the
        // holder's side (Its own)
        let against = !trust && core.timelines_mut().aside().seed_commits(&op).iter().any(|s| own(core, s));
        if trust || against {
            core.sides.set(op, holder, Some(Side { trust, chosen: false }));
            core.judge_gives([op.0]);
        }
        if trust {
            add.insert(op);
        }
    }
    let fed = !add.is_empty() || seeded.iter().any(|op| core.sides.trust_of(op));
    if fed {
        seeded.extend(add.iter().copied());
        feed_with(core, dropped, &seeded);
    }
    // each open fork told once; a recorded side, once a seed of R is held, is judged again at
    // every update (`tell_untold`): R a commit brought now seeds, or R recorded now whose seed
    // was held before it
    for op in seeded {
        if fresh_seeds.contains(&op) || !core.timelines_mut().aside().seed_commits(&op).is_empty() {
            core.sides.seeded(op);
        }
    }
    for op in found_all.iter().copied() {
        let Some((_, holder, _)) = core.timelines().grant_op(&op) else { continue };
        if !core.sides.told(op, holder) {
            tell(core, op, holder);
        }
    }
    let told = tell_untold(core);
    defeat(core, (!fed && !told).then_some(found_all));
}

/// Tells fork (`op`, `holder`): recorded told, and a `fork` notification where shown.
fn tell(core: &mut Core, op: WriteId, holder: Actor) {
    let Some((author, _, target)) = core.timelines().grant_op(&op) else { return };
    let side = core.sides.get(op, holder);
    core.sides.tell(op, holder);
    core.judge_gives([op.0]);
    if core.shows_fork(&target) {
        let side = side.map(|s| if s.trust { ForkSide::Author } else { ForkSide::Removed });
        let n = crate::Note::fork(ForkFound { target: Weak(target), author: Weak(author), holder, commit: op.0, op: op.1 as u64, side });
        core.events.notify(n, core.mono);
    }
}

/// Tells the recorded sides trusting R, untold, a seed of R held, that decide the reading
/// together (spec/validity.md §5.2 Sides decide together; `Timeline::deciding`) or whose
/// counter-removal's choice would change it (§5.2 The counter-removal is a side;
/// `Timeline::countered`). Judged over the whole state after every update and choice, never
/// only where a seed of R came, and never one side against the others still trusted: two sides
/// taking one seed, or each enough alone, would hide each other. Whether it told any.
///
/// Invariant: an untold side is inert both ways: trusting none of them reads the same, and so
/// does choosing a counter-removal of one. So a node taking the walk's side in every fork told
/// reads its walk alone, whatever order brought its commits (spec/validity.md §5.1), and no
/// counter-removal that would apply chosen is hidden by a side it leaves untold. Cost: one switch
/// to learn the untold seeded sides decide nothing together, else per round a switch per such
/// side; and per such side a switch per counter-removal. A side whose seed never came is not read.
fn tell_untold(core: &mut Core) -> bool {
    let pending: BTreeMap<WriteId, Actor> = core.sides.untold.iter().filter(|(k, seeded)| **seeded && core.sides.get(k.0, k.1).is_some_and(|s| s.trust)).map(|(k, _)| (k.0, k.1)).collect();
    if pending.is_empty() {
        return false;
    }
    let ops: BTreeSet<WriteId> = pending.keys().copied().collect();
    let mut told = core.timelines_mut().aside().deciding(&ops);
    let rest: Vec<WriteId> = ops.difference(&told).copied().collect();
    for op in rest {
        if core.timelines_mut().aside().countered(&op) {
            told.insert(op);
        }
    }
    for (&op, &holder) in pending.iter().filter(|(op, _)| told.contains(op)) {
        tell(core, op, holder);
    }
    !told.is_empty()
}

/// Held first (spec/validity.md §5.2 Sides): the lowerings R the update `c` makes trusted.
/// Each is seeded by a commit of another party `c` brought, has no side recorded, no recorded
/// side's lowering cannot stand beside it, it was held before the update's batch, and the
/// reading before applied it other than as a may-grant grant. Seeds are read over what the
/// node now holds. Cost: `Timeline::seeded_by` over the remote commits `c` brought, then a
/// lookup per recorded side for each lowering they seed.
fn held_first(core: &mut Core, c: &osis_perm::Changed) -> BTreeSet<WriteId> {
    let fresh: BTreeSet<CommitId> = c.fresh.iter().filter(|s| core.ix.commits.get(s).is_some_and(|m| m.origin == Origin::Remote)).copied().collect();
    if fresh.is_empty() {
        return BTreeSet::new();
    }
    let recorded: BTreeSet<WriteId> = core.sides.map.iter().filter(|(_, s)| s.is_some()).map(|(k, _)| k.0).collect();
    let mut out = BTreeSet::new();
    for op in core.timelines().seeded_by(&fresh) {
        let Some((_, holder, _)) = core.timelines().grant_op(&op) else { continue };
        // R taken in this batch, in an earlier update of the walk: held after the same reading
        // as the seed, no order (No order, no side)
        if core.sides.get(op, holder).is_some() || c.fresh.contains(&op.0) || core.took.contains(&op.0) || core.timelines().way(&op) == Some(osis_perm::paths::Way::MayGrant) {
            continue;
        }
        let was = if c.ops.contains(&op) { c.was_applied.contains(&op) } else { core.timelines().is_applied(&op) };
        if was && core.timelines_mut().aside().cannot_stand_beside(&op).is_disjoint(&recorded) {
            out.insert(op);
        }
    }
    out
}

/// The ID a lowering not yet written stands under in a trial walk (`own_spans`).
const TRIAL: CommitId = CommitId([0xff; 32]);

impl Core {
    /// The spans of lowering `r`'s writes (`Timeline::span`) in this node's walk over what it
    /// holds with `r` added (under `TRIAL`, its own ID unread), trusted beside its trust set as
    /// its own (spec/validity.md §5.2 Its own): what the writers' rule reads before `r` is
    /// written (`Engine::writers_list`).
    pub(crate) fn own_spans(&self, mut r: osis_perm::RoleCommit) -> Vec<osis_perm::paths::Span> {
        own_spans(self, {
            r.id = TRIAL;
            r
        })
    }
}

impl Core {
    /// The path giving `r`'s author admin on the target of its writes at `r.ts` in its own walk
    /// trusting `r` (spec/validity.md §5.2 Its own): read where the seeds `r` would take are
    /// gone, as the walk's first pass trusting it reads (spec/validity.md §5.1). What a lowering
    /// by an admin its own reading has lowered (its own removal not yet answered: a
    /// counter-removal) states; `r`'s own path is not read. `None`: no such path.
    pub(crate) fn trusting_path(&self, mut r: osis_perm::RoleCommit) -> Option<crate::engine::write::Found> {
        r.id = TRIAL;
        let target = r.ops.first()?.target;
        let (author, ts) = (r.author, r.ts);
        let (mut trial, writes) = with_trusted(self, r);
        let seeds: BTreeSet<CommitId> = writes.iter().flat_map(|w| trial.seed_commits(w)).collect();
        struct Without<'a> {
            core: &'a Core,
            seeds: &'a BTreeSet<CommitId>,
        }
        impl osis_perm::HeldSet for Without<'_> {
            fn created(&self, t: &Tid) -> Option<osis_base::CreationRecord> {
                osis_perm::HeldSet::created(self.core, t)
            }
            fn signed_as(&self, author: &Tid) -> Vec<CommitId> {
                osis_perm::HeldSet::signed_as(self.core, author).into_iter().filter(|c| !self.seeds.contains(c)).collect()
            }
            fn commit(&self, id: &CommitId) -> Option<osis_perm::Held> {
                if self.seeds.contains(id) { None } else { osis_perm::HeldSet::commit(self.core, id) }
            }
        }
        let mut tl: osis_perm::Timeline = (**self.timelines()).clone();
        tl.update(&Without { core: self, seeds: &seeds }, &seeds, &BTreeSet::new());
        let (ways, _) = tl.ways_now(&target, osis_perm::Need::Role(osis_base::Role::Admin), ts);
        ways.path(tl.records(), &author)
    }
}

/// A copy of `core`'s timeline holding `r` (its ID unread elsewhere), its writes trusted beside
/// the trust set as its own: the timeline and those writes.
fn with_trusted(core: &Core, r: osis_perm::RoleCommit) -> (osis_perm::Timeline, Vec<osis_perm::WriteId>) {
    struct With<'a> {
        core: &'a Core,
        r: osis_perm::Held,
    }
    impl osis_perm::HeldSet for With<'_> {
        fn created(&self, t: &Tid) -> Option<osis_base::CreationRecord> {
            osis_perm::HeldSet::created(self.core, t)
        }
        fn signed_as(&self, author: &Tid) -> Vec<CommitId> {
            let mut out = osis_perm::HeldSet::signed_as(self.core, author);
            if *author == self.r.author {
                out.push(self.r.id);
            }
            out
        }
        fn commit(&self, id: &CommitId) -> Option<osis_perm::Held> {
            if *id == self.r.id { Some(self.r.clone()) } else { osis_perm::HeldSet::commit(self.core, id) }
        }
    }
    let writes: Vec<osis_perm::WriteId> = (0..r.ops.len()).map(|k| osis_perm::WriteId(r.id, k as u32)).collect();
    let held = osis_perm::Held { id: r.id, ts: r.ts, author: r.author, key: r.key, parts: Vec::new(), role: Some(std::sync::Arc::new(r)), carriers: Vec::new() };
    let mut tl: osis_perm::Timeline = (**core.timelines()).clone();
    let mut trust = tl.trust();
    trust.extend(writes.iter().copied());
    tl.set_trust(&trust);
    tl.update(&With { core, r: held }, &std::iter::once(TRIAL).collect(), &BTreeSet::new());
    (tl, writes)
}

fn own_spans(core: &Core, r: osis_perm::RoleCommit) -> Vec<osis_perm::paths::Span> {
    let (tl, writes) = with_trusted(core, r);
    writes.iter().map(|w| tl.span(w)).collect()
}


/// Records this node's fork lowerings and what its reading defeats of them (spec/validity.md
/// §5.4, `Indexes::forks`, `Indexes::defeated`): the commits of the fork lowerings of its forks
/// (its open forks, `forks` or else found afresh, and those its trust set decides), and those
/// the settled walk does not apply. Read after the walk settles and never by it (the
/// coherence rule's walk output; notes/forks.md).
pub(crate) fn defeat(core: &mut Core, forks: Option<BTreeSet<WriteId>>) {
    // no fork told, and no trusted write that may decide one fed to the walk (its own nobody
    // contests is not)
    let quiet = core.sides.map.iter().all(|(k, _)| core.sides.untold.contains_key(k)) && core.timelines().trusted().is_empty();
    let (f, d): (BTreeSet<CommitId>, BTreeSet<CommitId>) = if quiet && forks.as_ref().is_none_or(BTreeSet::is_empty) {
        // nothing defeated (every open fork found is told at once)
        Default::default()
    } else {
        let forks = match forks {
            Some(d) => d,
            None => core.timelines_mut().aside().forks(),
        };
        let (f, d) = core.timelines_mut().aside().fork_lowerings(&forks);
        (f.into_iter().map(|w| w.0).collect(), d.into_iter().map(|w| w.0).collect())
    };
    let same = |set: &crate::engine::maps::JSet<CommitId>, to: &BTreeSet<CommitId>| set.len() == to.len() && to.iter().all(|c| set.contains(c));
    if same(&core.st.ix.defeated, &d) && same(&core.st.ix.forks, &f) {
        return;
    }
    for (set, to) in [(&mut core.st.ix.defeated, d), (&mut core.st.ix.forks, f)] {
        let gone: Vec<CommitId> = set.iter().filter(|c| !to.contains(*c)).copied().collect();
        for c in gone {
            set.remove(&c);
        }
        set.extend(to);
    }
    core.touch();
}

/// Records `side` in fork (`w`, `holder`). Choosing R (`side.trust`) drops the record of every
/// lowering that cannot stand beside it (spec/validity.md §5.2 A side is an answer), whatever
/// side it took.
/// Whether a recorded side was dropped.
fn record(core: &mut Core, w: WriteId, holder: Actor, side: Side) -> bool {
    let mut gone = Vec::new();
    if side.trust {
        let against = core.timelines_mut().aside().cannot_stand_beside(&w);
        gone = core.sides.map.iter().filter(|(k, s)| s.is_some() && against.contains(&k.0)).map(|(k, _)| *k).collect();
        // told still, no side
        for &(l, h) in &gone {
            core.sides.set(l, h, None);
        }
    }
    core.sides.set(w, holder, Some(side));
    !gone.is_empty()
}

/// Feeds the recorded sides to the walk as its trust set: each trusted write whose trust may
/// change the walk (`Timeline::trust_matters`; one that may not reads alike either way, so the
/// walk pays nothing for a node's own lowerings nobody contests). The things whose validity may
/// have changed wait for `rejudge_all` as after any timeline change.
fn feed(core: &mut Core) {
    let trust: BTreeSet<WriteId> = core.sides.trust().into_iter().filter(|op| core.timelines_mut().aside().trust_matters(op)).collect();
    let changed = core.timelines_mut().change(|t| t.set_trust(&trust));
    core.timelines_changed(changed);
}

/// `feed` after recording: anew where a side was `dropped`, else adding to the walk's trust set
/// those of `ops` recorded trusted whose trust may now matter (a seed brought makes it so).
fn feed_with(core: &mut Core, dropped: bool, ops: &BTreeSet<WriteId>) {
    if dropped {
        return feed(core);
    }
    let mut trust = core.timelines().trusted();
    let before = trust.len();
    for op in ops {
        if core.sides.trust_of(op) && core.timelines_mut().aside().trust_matters(op) {
            trust.insert(*op);
        }
    }
    if trust.len() > before {
        let changed = core.timelines_mut().change(|t| t.set_trust(&trust));
        core.timelines_changed(changed);
    }
}

/// Commit `c` is forgotten: the sides recorded in its forks go with it (a side's owner is its
/// removal R; a node holding R again judges its side as one that never held it).
pub(crate) fn forget_commit(core: &mut Core, c: &CommitId) {
    let gone: Vec<((WriteId, Actor), bool)> = core.sides.map.range(first_of(c)..).take_while(|(k, _)| k.0 .0 == *c).map(|(k, s)| (*k, s.is_some_and(|s| s.trust))).collect();
    let trusted = gone.iter().any(|(_, t)| *t);
    let any = !gone.is_empty();
    for (k, _) in gone {
        core.sides.forget(&k);
    }
    if trusted {
        feed(core);
    }
    if any {
        defeat(core, None);
    }
}

/// Writes the record when the running transaction changed the sides; none once no side is left.
pub(crate) fn persist(tx: &mut Tx<'_>) -> Result<()> {
    if !tx.core.sides.changed() {
        return Ok(());
    }
    if tx.core.sides.map.is_empty() {
        tx.txn.remove_local(records::SIDES, osis_store::Shred::No)?;
    } else {
        let bytes = tx.core.sides.encode();
        tx.txn.put_local(records::SIDES, &bytes, osis_store::Shred::No)?;
    }
    Ok(())
}

/// Takes side `trust` in fork (`w`, `holder`), for each one given, as one input move
/// (spec/validity.md §5.2 A side is an answer): recorded, fed to the walk, the defeated set read
/// again, and every judgement letting a part in judged again in this transaction (`apply::take_in`): a part
/// the side excludes waits, one it takes in joins, whatever came first.
pub(crate) fn choose_in(tx: &mut Tx<'_>, sides: &[(WriteId, Actor, bool)]) -> Result<()> {
    for (w, holder, trust) in sides {
        record(tx.core, *w, *holder, Side { trust: *trust, chosen: true });
    }
    tx.core.judge_gives(sides.iter().map(|s| s.0 .0));
    feed(tx.core);
    tell_untold(tx.core);
    defeat(tx.core, None);
    crate::apply::take_in(tx)
}

/// Most sides a node keeping units in a blind store tries per update (notes/forks-principle.md, The store).
/// Resource bound against hostile input: a removed admin signing a backdated lowering per holder
/// makes 2^n sides. Past it the sides trusting the fewest forks are tried and the rest are not
/// served (`assignments`). 0: a store serves its own reading alone; infinity: work exponential in
/// the forks held.
const SIDES_MAX: usize = 64;

/// The view every judgement of a unit kept in a blind store reads (notes/forks-store.md, One view):
/// each thing's **readings**. A thing read here, or kept in a blind store with no fork reaching it, has
/// one, this node's own, and is not listed. One kept in a blind store in the reach of forks it holds is
/// listed with each side's reading that gives this node's things sync there, distinct, or with its
/// own alone where none does (a store that lost access on every side, judged as with no fork
/// until its drop).
///
/// Two layers, each with one source (the layering rule): what depends on the walk alone (roles)
/// is read on a walk per side (`SideWalk`, `State::side_walks`), kept per trust assignment and
/// readable anywhere, in a transaction too (`State::side_role`, read by `rotation::role_here`);
/// what depends on exclusion (heads, keys taken in, lineage, gives) comes from one trial switch
/// per side (`Engine::trial_sides`). Both run over the same sides: the trust assignments of the
/// forks reaching the thing (`State::forks_reaching`). Every question is asked of all of a
/// thing's readings at once (`Engine::unit_head`, `Engine::store_deletes`), so
/// no path judges a listed thing by one reading.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Readings {
    things: BTreeMap<Tid, Vec<Reading>>,
    /// The things whose trial refused (`Engine::trial_sides`): set aside, judged by no reading
    /// until what the trial read moves.
    refused: BTreeSet<Tid>,
}

/// How a thing stands in `Readings`.
enum Listed<'a> {
    /// Not listed: judged by this node's own reading.
    No,
    /// Listed, a trial of it refused: set aside (`Readings::refused`).
    Refused,
    /// Listed with these readings.
    Readings(&'a [Reading]),
}

/// One side's reading of a thing kept in a blind store: its head, what it takes of what admits an entry
/// (spec/sync-store.md §6 Delete: the keys of the epochs it takes in, `heads::taken_keys`, and the
/// role-entry commits on the thing that give there) and its epoch lineage (spec/sync-opens.md §6
/// Outdated), from its trial; every thing's effective role on the thing, from its walk.
#[derive(Clone, Debug, PartialEq)]
struct Reading {
    head: Head,
    keys: BTreeSet<[u8; 32]>,
    gives: BTreeSet<CommitId>,
    lineage: crate::closure::set::Lineage,
    roles: Arc<BTreeMap<Tid, osis_base::Role>>,
}

/// What admitted an entry, as a side's judgement reads it: a key, a held role-entry commit, or
/// neither (a record blob, which proves itself and names no epoch: taken by every side).
pub(crate) enum Admits {
    Key([u8; 32]),
    Commit(CommitId),
    Record,
}

impl Readings {
    /// How `g` is listed (more than its own reading may judge it).
    fn of(&self, g: &Tid) -> Listed<'_> {
        match self.things.get(g) {
            Some(rs) => Listed::Readings(rs),
            None if self.refused.contains(g) => Listed::Refused,
            None => Listed::No,
        }
    }

    /// Whether `g` is listed: kept in a blind store in the reach of a fork held here.
    pub(crate) fn lists(&self, g: &Tid) -> bool {
        self.things.contains_key(g) || self.refused.contains(g)
    }

    /// Whether a trial of `g` refused: nothing acts on its head (`Engine::unit_head`).
    pub(crate) fn refuses(&self, g: &Tid) -> bool {
        self.refused.contains(g)
    }

    /// `g`'s head judged by its readings (spec/sync-store.md §3 Head): every reading's head
    /// epochs. `own`, the head of this node's own reading, where `g` is not listed or refused (a
    /// head established by none, `Engine::unit_head`).
    pub(crate) fn head(&self, g: &Tid, own: Head) -> Head {
        let Listed::Readings(rs) = self.of(g) else { return own };
        let sync = rs.iter().flat_map(|r| r.head.sync.iter().cloned()).collect();
        let write = rs.iter().flat_map(|r| r.head.write.iter().copied()).collect();
        Head::new(*g, sync, write)
    }

    /// Whether a Delete of an entry of `g` admitted by `by`, signed under head write key `key`,
    /// is taken (spec/sync-store.md §6 Delete): some reading takes the entry and has `key` at its
    /// head, or none takes it. Invariant (notes/forks-principle.md, The store): a side deletes
    /// only what it takes, so a party removed on one side deletes nothing only the other takes.
    /// With one reading, any head write key: the store verified `key` is one.
    /// Refused, none is taken.
    pub(crate) fn deletes(&self, g: &Tid, key: &osis_crypto::VerifyingKey, by: &Admits) -> bool {
        let rs = match self.of(g) {
            Listed::No => return true,
            Listed::Refused => return false,
            Listed::Readings(rs) => rs,
        };
        let takes = |r: &Reading| match by {
            Admits::Key(k) => r.keys.contains(k),
            Admits::Commit(c) => r.gives.contains(c),
            Admits::Record => true,
        };
        rs.iter().any(|r| r.head.write.contains(key) && takes(r)) || !rs.iter().any(takes)
    }
}

/// One fork: a contested lowering R (its grant write and the holder it lowers) and the thing it
/// is on.
pub(crate) type Fork = (WriteId, Actor, Tid);

/// One side's walk: this node's timeline with the trust set of one assignment of trust to the
/// forks listed (`State::side_walks`). Read only through the memo that made it, which read the
/// whole timeline, so it holds exactly while that does.
#[derive(Clone)]
pub(crate) struct SideWalk {
    /// The assignment: per fork listed, whether it is trusted.
    trust: Vec<bool>,
    tl: osis_perm::Timeline,
    keyless: Arc<BTreeSet<(Tid, Tid)>>,
}

impl PartialEq for SideWalk {
    fn eq(&self, o: &SideWalk) -> bool {
        self.trust == o.trust && self.keyless == o.keyless
    }
}

impl std::fmt::Debug for SideWalk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SideWalk({:?})", self.trust)
    }
}

impl crate::engine::held::Walk for SideWalk {
    fn roles_now(&self, thing: &Tid, ts: osis_base::Ts) -> (Arc<BTreeMap<Tid, osis_base::Role>>, Option<osis_base::Time>) {
        self.tl.roles_on_now(thing, ts)
    }
    fn roles_on(&self, thing: &Tid, at: osis_perm::At, skip: &BTreeSet<(Tid, Tid)>) -> Arc<BTreeMap<Tid, osis_base::Role>> {
        Arc::new(self.tl.roles_on_without(thing, at, skip))
    }
    fn keyless(&self) -> Arc<BTreeSet<(Tid, Tid)>> {
        self.keyless.clone()
    }
}

/// The trust assignments tried over `n` forks: each trusting some of them, those trusting
/// fewest first, at most `SIDES_MAX`.
fn assignments(n: usize) -> Vec<Vec<bool>> {
    let mut out = Vec::new();
    for k in 0..=n {
        subsets(n, k, 0, &mut Vec::new(), &mut out);
    }
    out
}

/// Pushes to `out` each assignment trusting `chosen` and `k - chosen.len()` more forks from
/// `from` on, in order, while `out` holds fewer than `SIDES_MAX`.
fn subsets(n: usize, k: usize, from: usize, chosen: &mut Vec<usize>, out: &mut Vec<Vec<bool>>) {
    if out.len() >= SIDES_MAX {
        return;
    }
    if chosen.len() == k {
        out.push((0..n).map(|i| chosen.contains(&i)).collect());
        return;
    }
    for i in from..n {
        chosen.push(i);
        subsets(n, k, i + 1, chosen, out);
        chosen.pop();
    }
}

impl crate::engine::State {
    /// The forks held: each fork listed (`forks`: open, or with a side recorded). None
    /// where no fork was ever told (every open one found is told at once, `after_update`).
    pub(crate) fn forks_held(&self) -> Arc<Vec<Fork>> {
        if self.sides.map.iter().all(|(k, _)| self.sides.untold.contains_key(k)) {
            return Arc::default();
        }
        self.fork_views.forks.get(&(), || Arc::new(self.forks(usize::MAX).0.into_iter().map(|d| (WriteId(d.commit, d.op), d.holder, d.target)).collect()))
    }

    /// The forks whose forked thing's reach holds `a`: the sides `a` is judged by are the
    /// assignments of trust to these alone, so forks on unrelated things add, never multiply
    /// (notes/forks-store.md, `SIDES_MAX`).
    pub(crate) fn forks_reaching(&self, a: &Tid) -> Arc<Vec<Fork>> {
        if self.forks_held().is_empty() {
            return Arc::default();
        }
        // the forks read inside, so the answer holds only while they do
        self.fork_views.forks_of.get(a, || Arc::new(self.forks_held().iter().filter(|f| self.ix.held.reach(&std::iter::once(f.2).collect()).contains(a)).copied().collect()))
    }

    /// Whether this node holds `a` pending (spec/validity.md §5.2 Pending): an open fork on a thing
    /// it reads (`shows_fork`), with no side recorded here, reaches `a` (`pending_reach`), and
    /// `a` is no own thing (the node itself, read through nobody's role). It keeps `a` as one kept
    /// in a blind store (`closure::class_of`, `readings_now`), writes nothing there
    /// (`write::check_role`, `may_rotate`, `run_upkeep`, `node_role`) and the API reads nothing
    /// of it, until a side is recorded. Cost: a timeline copy and fork search per change of the
    /// timeline, only while a fork is held (as `forks_held`).
    pub fn fork_pending(&self, a: &Tid) -> bool {
        if self.forks_held().is_empty() || self.is_own(a) {
            return false;
        }
        self.fork_views.fork_pending.get(&(), || {
            // open: a fork no longer open (a trusted write drops its R) asks nothing of the user
            let open = (**self.timelines()).clone().forks();
            let undecided: BTreeSet<Tid> = self.forks_held().iter().filter(|(w, h, t)| open.contains(w) && self.sides.get(*w, *h).is_none() && self.shows_fork(t)).map(|f| f.2).collect();
            Arc::new(if undecided.is_empty() { BTreeSet::new() } else { self.pending_reach(&undecided) })
        }).contains(a)
    }

    /// `from` and each thing a thing so reached holds a role on now, in this node's reading or on
    /// a side of the forks reaching it (spec/validity.md §5.2 Pending): `Held::reach` stepping
    /// only along roles held, so a naming removed on every side, or never valid, reaches nothing.
    /// The steps read the rosters they cross, so the memo holding it moves with them.
    fn pending_reach(&self, from: &BTreeSet<Tid>) -> BTreeSet<Tid> {
        let holds = |x: &Tid, y: &Tid| roles_on(self, self.timelines(), y).contains_key(x) || self.side_walks(&self.forks_reaching(y)).iter().any(|w| roles_on(self, w, y).contains_key(x));
        let mut out = BTreeSet::new();
        let mut stack: Vec<Tid> = from.iter().copied().collect();
        while let Some(x) = stack.pop() {
            if !out.insert(x) {
                continue;
            }
            let next: Vec<Tid> = self.ix.held.mint_admin_of(&x).chain(self.ix.held.named_on(&x)).copied().collect();
            stack.extend(next.into_iter().filter(|y| !out.contains(y) && holds(&x, y)));
        }
        out
    }

    /// Whether this node shows a fork on `target` (the `fork` notification, `osis::forks`) and,
    /// with no side, holds it pending: where its roles give it `target` to read on its own reading
    /// or on a side of the forks reaching it (`side_role`; a node keeping `target` in a blind store
    /// takes no side). Another's roster is not its to show.
    pub fn shows_fork(&self, target: &Tid) -> bool {
        self.role_here_in(self.timelines(), target).max(self.side_role(target)) >= Some(osis_base::Role::Read)
    }

    /// A walk per side of `forks` (layer 1 of the view, `Readings`): per assignment of trust
    /// (`assignments`), this node's timeline with its recorded sides and that assignment as its
    /// trust set, skipping one whose trusted writes the walk does not all apply (they cannot stand
    /// beside one another: a subset of them reads it). Cost: a timeline copy and walk per side,
    /// once per change of the timeline, only under forks.
    pub(crate) fn side_walks(&self, forks: &Arc<Vec<Fork>>) -> Arc<Vec<SideWalk>> {
        self.fork_views.side_walks.get(forks, || {
            let base: osis_perm::Timeline = (**self.timelines()).clone();
            let mut out = Vec::new();
            // the trust set fed to the walk (`feed`)
            let fed = base.trusted();
            for a in assignments(forks.len()) {
                // the trust set `choose_in` of this assignment feeds the walk
                let mut trust = fed.clone();
                for ((w, _, _), t) in forks.iter().zip(&a) {
                    if *t {
                        trust.insert(*w);
                    } else {
                        trust.remove(w);
                    }
                }
                let mut tl = base.clone();
                tl.set_trust(&trust);
                if forks.iter().zip(&a).any(|((w, _, _), t)| *t && !tl.is_applied(w)) {
                    continue;
                }
                out.push(SideWalk { trust: a, tl });
            }
            Arc::new(out)
        })
    }

    /// Whether some side of the forks reaching `a` applies end `c` on it.
    pub(crate) fn sides_stand(&self, a: &Tid, c: &CommitId) -> bool {
        let forks = self.forks_reaching(a);
        !forks.is_empty() && self.side_walks(&forks).iter().any(|w| w.tl.end(c, &[]) == Some(true))
    }

    /// The best role a side of the forks reaching `a` gives this node there (`State::role_here_in` on each
    /// side's walk); none where no fork reaches `a`.
    pub(crate) fn side_role(&self, a: &Tid) -> Option<osis_base::Role> {
        let forks = self.forks_reaching(a);
        if forks.is_empty() {
            return None;
        }
        self.fork_views.side_roles.get(a, || self.side_walks(&forks).iter().filter_map(|w| self.role_here_in(w, a)).max())
    }
}

/// One side's trial reading of the things in a blind store (`unread`), per thing (layer 2).
type Trial = BTreeMap<Tid, (Head, BTreeSet<[u8; 32]>, BTreeSet<CommitId>, crate::closure::set::Lineage)>;

fn trial_reading(tx: &mut Tx<'_>, unread: &[Tid]) -> Result<Trial> {
    let mut out = BTreeMap::new();
    for g in unread {
        let lineage = tx.core.epochs(g).map(|ep| crate::closure::set::Lineage::of(&ep)).unwrap_or_default();
        let head = crate::per_unit::heads::head_of(tx, g)?;
        let keys = crate::per_unit::heads::taken_keys(tx, g)?;
        out.insert(*g, (head, keys, role_entries_giving(tx.core, g), lineage));
    }
    Ok(out)
}

/// The held commits with a delta on `g` whose entries are role entries (a role commit or one
/// carrying a purge request, `Engine::role_commit`) and that give here. O(the held commits on
/// `g`), read only under a fork reaching a thing kept in a blind store.
fn role_entries_giving(core: &Core, g: &Tid) -> BTreeSet<CommitId> {
    let (lo, hi) = (Tid::from_bytes([0; osis_base::format::TID_LEN]), Tid::from_bytes([0xff; osis_base::format::TID_LEN]));
    core.ix
        .by_thing
        .range((*g, lo)..=(*g, hi))
        .flat_map(|(_, cs)| cs.iter().copied().collect::<Vec<_>>())
        .filter(|c| core.ix.commits.get(c).is_some_and(|m| (m.header.kind.is_role() || m.view.purges) && m.gives()))
        .collect()
}

/// The roles every thing holds on `g` on walk `w` now.
fn roles_on(core: &crate::engine::State, w: &impl crate::engine::held::Walk, g: &Tid) -> Arc<BTreeMap<Tid, osis_base::Role>> {
    core.time.at(|now| {
        let (r, until) = w.roles_now(g, crate::flows::ts_at(now));
        (r, until.map(|u| u.0))
    })
}

thread_local! {
    /// Debug builds: inside the view's own derivation (`Engine::readings`, `Engine::unit_head`),
    /// where a single reading of a listed thing is what is being read.
    static IN_VIEW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `f` as the view's own derivation, where reading one reading of a listed thing is allowed
/// (`refuse_one_reading`).
pub(crate) fn in_view<T>(f: impl FnOnce() -> T) -> T {
    let was = IN_VIEW.with(|v| v.replace(true));
    let out = f();
    IN_VIEW.with(|v| v.set(was));
    out
}

impl Core {
    /// Debug builds: panics where `g` is listed in the view (`Readings`, as last derived and still
    /// holding) and this is no derivation of the view: an accessor of this node's own reading of
    /// a thing kept in a blind store under a fork, which only the view may read (notes/forks-store.md,
    /// One view).
    pub(crate) fn refuse_one_reading(&self, g: &Tid) {
        if cfg!(debug_assertions) && !IN_VIEW.with(std::cell::Cell::get) {
            let listed = self.views.readings.held(&()).is_some_and(|(r, _)| r.lists(g));
            assert!(!listed, "{g} is kept in a blind store under a fork: judged by the view's readings, never by one (notes/forks-store.md, One view)");
        }
    }
}

impl crate::engine::Engine {
    /// Whether a Delete of entry `by` of a unit of `g` kept in a blind store here, signed under head write
    /// key `key` (verified by the store), is taken (`Readings::deletes`): an entry taken on its
    /// own signature is admitted by its commit, where it is a held role-entry commit.
    pub fn store_deletes(&mut self, g: &Tid, key: &osis_crypto::VerifyingKey, by: crate::sync::Admitted) -> Result<bool> {
        let by = match by {
            crate::sync::Admitted::Key(k) => Admits::Key(k),
            crate::sync::Admitted::Blob(b) => match self.blob_commit(&b) {
                Some(c) if self.role_commit(&c) => Admits::Commit(c),
                _ => Admits::Record,
            },
        };
        Ok(self.readings()?.deletes(g, key, &by))
    }

    /// `g`'s head here judged by its readings (`Readings::head`, spec/sync-store.md §3 Head):
    /// established by none where a trial of it refused (`Readings::refused`). Derived once per
    /// write of what it reads (`sides::Memos::unit_heads`), a destroyed thing's too.
    pub fn unit_head(&mut self, g: &Tid) -> Result<Option<crate::sync::UnitHead>> {
        osis_base::memo::Memo::get_in(self, |e| &e.core.views.unit_heads, g, |e| {
            let Some(o) = in_view(|| e.read(|tx| crate::per_unit::heads::unit_head_now(tx, g)))? else { return Ok(None) };
            let readings = e.readings()?;
            Ok(Some(crate::sync::UnitHead { head: Arc::new(readings.head(g, (*o.head).clone())), established: o.established && !readings.refuses(g) }))
        })
    }

    /// The view (`Readings`), derived once per write of what its walks and trials read
    /// (`sides::Memos::readings`).
    pub(crate) fn readings(&mut self) -> Result<Arc<Readings>> {
        osis_base::memo::Memo::get_in(self, |e| &e.core.views.readings, &(), |e| in_view(|| e.readings_now()).map(Arc::new))
    }

    /// `holder`'s role on `g` by `g`'s readings: the highest any gives it (spec/sync-opens.md §4
    /// What a request is answered, §6 Served out); none where a trial of it refused.
    pub(crate) fn view_role(&mut self, g: &Tid, holder: &Tid) -> Result<Option<osis_base::Role>> {
        Ok(match self.readings()?.of(g) {
            Listed::Readings(rs) => rs.iter().filter_map(|r| r.roles.get(holder).copied()).max(),
            Listed::Refused => None,
            Listed::No => self.core.role_now(holder, g),
        })
    }

    /// `g`'s epoch lineage in each of its readings (spec/sync-opens.md §6: an outdated open is
    /// served its epoch's superseding entries in every reading).
    pub(crate) fn view_lineages(&mut self, g: &Tid) -> Result<Vec<crate::closure::set::Lineage>> {
        Ok(match self.readings()?.of(g) {
            Listed::Readings(rs) => rs.iter().map(|r| r.lineage.clone()).collect(),
            Listed::Refused => Vec::new(),
            Listed::No => self.core.epochs(g).map(|ep| crate::closure::set::Lineage::of(&ep)).into_iter().collect(),
        })
    }

    /// Whether held commit `c` gives anything held (`Meta::gives`; spec/validity.md §4 What
    /// gives), by the readings of the things it has role entries on: where one is listed, on some
    /// reading of it (one whose trial refused has none).
    pub fn gives(&mut self, c: &CommitId) -> Result<bool> {
        let Some(m) = self.core.ix.commits.get(c) else { return Ok(false) };
        let things: Vec<Tid> = m.view.aspects.iter().map(|a| a.tid).collect();
        let readings = self.readings()?;
        if !things.iter().any(|t| readings.lists(t)) {
            return Ok(self.core.ix.commits.get(c).is_some_and(|m| m.gives()));
        }
        Ok(things.iter().any(|t| matches!(readings.of(t), Listed::Readings(rs) if rs.iter().any(|r| r.gives.contains(c)))))
    }

    /// `readings` derived anew: per thing kept in a blind store that forks reach, grouped by the forks
    /// reaching it (`State::forks_reaching`), a trial per side of them that the side's walk does
    /// not skip (`State::side_walks`); per thing, the readings of the sides whose walk gives this
    /// node's things sync there (`rotation::role_here_in`), distinct, else its own reading alone.
    /// Cost: a trial per side per group, only where a fork reaches a thing kept in a blind store.
    fn readings_now(&mut self) -> Result<Readings> {
        if self.core.forks_held().is_empty() {
            return Ok(Readings::default());
        }
        let mut groups: BTreeMap<Arc<Vec<Fork>>, Vec<Tid>> = BTreeMap::new();
        let held: Vec<Tid> = self.core.ix.secrets.keys().copied().filter(|g| self.core.holds_sync_alone(g) || self.core.fork_pending(g)).collect();
        for g in held {
            let forks = self.core.forks_reaching(&g);
            if !forks.is_empty() {
                groups.entry(forks).or_default().push(g);
            }
        }
        let mut out = Readings::default();
        for (forks, unread) in groups {
            let own = self.read(|tx| trial_reading(tx, &unread))?;
            let walks = self.core.side_walks(&forks);
            let mut per: BTreeMap<Tid, Vec<Reading>> = BTreeMap::new();
            for w in walks.iter() {
                let served: Vec<Tid> = unread.iter().filter(|g| crate::rotation::role_here_in(&self.core, w, g) >= Some(osis_base::Role::Sync)).copied().collect();
                if served.is_empty() {
                    continue;
                }
                let trial: Vec<(WriteId, Actor, bool)> = forks.iter().zip(&w.trust).map(|((op, h, _), t)| (*op, *h, *t)).collect();
                // a trial refusing sets its things aside, each judged by no reading
                let Some(r) = self.trial_sides(&trial, |tx| trial_reading(tx, &served))? else {
                    out.refused.extend(served);
                    continue;
                };
                for (g, (head, keys, gives, lineage)) in r {
                    let roles = roles_on(&self.core, w, &g);
                    let x = Reading { head, keys, gives, lineage, roles };
                    let rs = per.entry(g).or_default();
                    if !rs.contains(&x) {
                        rs.push(x);
                    }
                }
            }
            for g in unread.iter().filter(|g| !out.refused.contains(g)) {
                let rs = per.remove(g).unwrap_or_default();
                let rs = match rs.is_empty() {
                    false => rs,
                    true => {
                        let (head, keys, gives, lineage) = own.get(g).cloned().ok_or(Error::Misuse("own reading"))?;
                        vec![Reading { head, keys, gives, lineage, roles: roles_on(&self.core, self.core.timelines(), g) }]
                    }
                };
                out.things.insert(*g, rs);
            }
        }
        Ok(out)
    }
}

impl crate::engine::State {
    /// `Engine::forks`.
    pub(crate) fn forks(&self, max: usize) -> (Vec<ForkInfo>, usize) {
        let mut out: BTreeMap<(WriteId, Actor), ForkInfo> = BTreeMap::new();
        let mut tl: osis_perm::Timeline = (**self.timelines()).clone();
        let open = tl.forks();
        let left = open.len().saturating_sub(max);
        for op in open.into_iter().take(max) {
            let Some((author, holder, target)) = tl.grant_op(&op) else { continue };
            out.insert((op, holder), ForkInfo { commit: op.0, op: op.1, holder, target, author, side: self.sides.get(op, holder) });
        }
        for ((op, holder), side) in self.sides.map.iter() {
            // (a side recorded in no fork yet is no fork)
            if out.contains_key(&(*op, *holder)) || self.sides.untold.contains_key(&(*op, *holder)) {
                continue;
            }
            if let Some((author, h, target)) = tl.grant_op(op).filter(|x| x.1 == *holder) {
                out.insert((*op, *holder), ForkInfo { commit: op.0, op: op.1, holder: h, target, author, side: *side });
            }
        }
        (out.into_values().collect(), left)
    }
}

/// Reads the record at open and gives the walk its trust set before anything is evaluated.
pub(crate) fn load(tx: &mut Tx<'_>) -> Result<()> {
    if let Some(b) = tx.txn.get_local(records::SIDES)? {
        tx.core.sides = Sides::decode(&b)?;
        // (every trusted write: before anything is held, none can be judged inert)
        let trust = tx.core.sides.trust();
        if !trust.is_empty() {
            tx.core.timelines_mut().change(|t| t.set_trust(&trust));
        }
    }
    Ok(())
}

impl crate::engine::Engine {
    /// The forks this node knows: the open ones (trusting a removal closes its fork: the
    /// walk then applies it), and every side recorded whose removal is still held, each with the
    /// side taken here; at most `max` open ones are listed: (forks, those left out). Reads a
    /// copy of the timeline (each candidate's trust is switched on and back).
    pub fn forks(&self, max: usize) -> (Vec<ForkInfo>, usize) {
        self.core.forks(max)
    }

    /// Takes a side in the fork over grant write `op` of `commit` lowering `holder`: trust
    /// it (the author's side) or not (the walk's). Stays until chosen again or R is forgotten.
    /// One input move (`choose_in`): the transaction leaves the node reading the side chosen.
    /// `UnknownCommit` when no held grant write is that.
    pub fn choose(&mut self, commit: CommitId, op: u32, holder: Actor, trust: bool) -> Result<()> {
        let w = self.fork_op(commit, op, holder)?;
        self.run(|tx| choose_in(tx, &[(w, holder, trust)]))
    }

    /// `f` of this node's state with the sides `sides` taken as `choose` takes them, all of it
    /// undone after: a trial switch, reading another side's state (notes/forks-principle.md, The
    /// store). Invariant: nothing of the trial stays (the transaction rolls back, and what
    /// `apply::take_in` took from the waits and the held set's queues is put back), so a trial
    /// changes no reading.
    ///
    /// A trial re-takes what peers wrote under another side, outside any unit's transaction:
    /// its refusal (any error but the store's, in the switch or in `f`) is no fault of the
    /// caller's but the trial's, told and `None`, so no peer's data makes a read that trials
    /// fail (notes/sync-driver.md, Failures). Invariant (security): `Err` is a store failure.
    pub(crate) fn trial_sides<T>(&mut self, sides: &[(WriteId, Actor, bool)], f: impl FnOnce(&mut Tx<'_>) -> Result<T>) -> Result<Option<T>> {
        let planted = self.core.faults.trial_fault;
        let r = self.undone(|tx| {
            choose_in(tx, sides)?;
            if planted {
                return Err(Error::Corrupt("a trial's fault (planted)"));
            }
            f(tx)
        });
        match r {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.is_store() => Err(e),
            Err(e) => {
                let things = sides.iter().filter_map(|(w, _, _)| self.core.timelines().grant_op(w).map(|x| x.2)).collect();
                crate::apply::tell_fault(&mut self.core, None, things, &e);
                Ok(None)
            }
        }
    }

    /// `f` of this node's state, all of it undone after: the transaction rolls back, and what
    /// `apply::take_in` took from the waits and the held set's queues is put back.
    pub(crate) fn undone<T>(&mut self, f: impl FnOnce(&mut Tx<'_>) -> Result<T>) -> Result<T> {
        let waits = self.core.waits.clone();
        let pend = self.core.pend.clone();
        let drops = self.core.tables.drops.clone();
        let queues = self.core.ix.held.queues();
        let mut out = None;
        let r = self.run(|tx| {
            out = Some(f(tx));
            // rolled back
            Err::<(), _>(Error::Misuse("trial"))
        });
        self.core.waits = waits;
        self.core.pend = pend;
        self.core.tables.drops = drops;
        self.core.ix.held.requeue(queues);
        match (out, r) {
            (Some(v), Err(e)) if !e.is_store() => v,
            // it never ran, or a read it made failed
            (_, r) => r.and(Err(Error::Misuse("trial"))),
        }
    }

    /// Grant write `op` of `commit`, if it lowers `holder`.
    fn fork_op(&self, commit: CommitId, op: u32, holder: Actor) -> Result<WriteId> {
        let w = WriteId(commit, op);
        match self.core.timelines().grant_op(&w) {
            Some((_, h, _)) if h == holder => Ok(w),
            _ => Err(Error::UnknownCommit(commit)),
        }
    }
    /// Takes the side trusting lowering `c` (engine tests switching sides of a fork): the walk's
    /// side first in every fork listed, then trust in the fork over `c` if one is listed
    /// (none: the walk applies `c` with nothing trusted).
    #[cfg(test)]
    pub(crate) fn side_with(&mut self, c: CommitId) {
        let (ds, _) = self.forks(usize::MAX);
        if !ds.iter().any(|d| d.commit == c) {
            for d in &ds {
                self.choose(d.commit, d.op, d.holder, false).unwrap_or_else(|e| panic!("choose: {e:?}"));
            }
        }
        if let Some((op, holder)) = self.fork_of(c) {
            self.choose(c, op, holder, true).unwrap_or_else(|e| panic!("choose: {e:?}"));
        }
    }
    /// The grant write and holder of the fork listed over commit `c`.
    #[cfg(test)]
    pub(crate) fn fork_of(&self, c: CommitId) -> Option<(u32, Actor)> {
        self.forks(usize::MAX).0.into_iter().find(|d| d.commit == c).map(|d| (d.op, d.holder))
    }
    /// The side recorded in the fork listed over commit `c`.
    #[cfg(test)]
    pub(crate) fn side_of(&self, c: CommitId) -> Option<Side> {
        self.forks(usize::MAX).0.into_iter().find(|d| d.commit == c).and_then(|d| d.side)
    }
    /// Takes the walk's side in every fork held where this node trusts the author or has no side
    /// (pending), as a user choosing it would (engine tests settling under the walk). How many
    /// sides changed.
    #[cfg(test)]
    pub(crate) fn take_walk_sides(&mut self) -> usize {
        let (ds, _) = self.forks(usize::MAX);
        let trusted: Vec<ForkInfo> = ds.into_iter().filter(|d| d.side.is_none_or(|s| s.trust)).collect();
        for d in &trusted {
            self.choose(d.commit, d.op, d.holder, false).unwrap_or_else(|e| panic!("choose: {e:?}"));
        }
        trusted.len()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use crate::flows::Lowering;
    use crate::local_peer::LocalPeer;
    use crate::rotation::tests::{grant, synced, target_thing};
    use osis_base::{Actor, Role, Tid};

    // notes/forks-principle.md, The store (`SIDES_MAX`, a resource bound): the sides a store
    // tries are every assignment of trust to its forks, those trusting fewest first, distinct;
    // past the bound the side trusting none and each trusting one fork are still tried.
    #[test]
    fn the_sides_tried_trust_fewest_first_up_to_the_bound() {
        let three = super::assignments(3);
        assert_eq!(three.len(), 8);
        assert!(three.windows(2).all(|w| w[0].iter().filter(|x| **x).count() <= w[1].iter().filter(|x| **x).count()));
        assert_eq!(three.iter().collect::<std::collections::BTreeSet<_>>().len(), 8, "distinct");
        let many = super::assignments(20);
        assert_eq!(many.len(), super::SIDES_MAX);
        assert!(many[..21].iter().all(|a| a.iter().filter(|x| **x).count() <= 1), "none, then each fork alone");
    }

    // spec/sync-store.md §6 Delete (one side has the signing key at its head and takes the
    // entry); notes/forks-principle.md, The store: sides a and b of g, each with its own head
    // write key. A Delete under a's key takes an entry admitted by a key a takes or by a role
    // commit giving on a, never one only b takes; an entry no side takes, or a record blob, goes
    // under either key. Failed with an unstamped entry (a deposit, a role entry) taken by every
    // side.
    #[test]
    fn a_side_deletes_what_it_takes() {
        use super::{Admits, Reading, Readings};
        use osis_crypto::{RoleKey, role_key};
        let key = |n: u8| role_key(RoleKey::Write, &osis_crypto::Secret32::random(&mut osis_crypto::SeededRng::from_u64(u64::from(n)))).verifying_key();
        let g = Tid::from_bytes([7; osis_base::format::TID_LEN]);
        let (ka, kb) = (key(1), key(2));
        let (ca, cb, none) = (osis_base::CommitId([1; 32]), osis_base::CommitId([2; 32]), osis_base::CommitId([3; 32]));
        let side = |k: osis_crypto::VerifyingKey, c: osis_base::CommitId| Reading { head: osis_blob::Head::new(g, Vec::new(), vec![k]), keys: [k.to_bytes()].into(), gives: [c].into(), lineage: Default::default(), roles: Default::default() };
        let mut sides = Readings::default();
        sides.things.insert(g, vec![side(ka, ca), side(kb, cb)]);
        assert!(sides.deletes(&g, &ka, &Admits::Key(ka.to_bytes())) && sides.deletes(&g, &ka, &Admits::Commit(ca)), "what a takes");
        assert!(!sides.deletes(&g, &ka, &Admits::Key(kb.to_bytes())), "a key only b takes");
        assert!(!sides.deletes(&g, &ka, &Admits::Commit(cb)), "a role commit giving only on b");
        assert!(sides.deletes(&g, &ka, &Admits::Commit(none)) && sides.deletes(&g, &kb, &Admits::Key([9; 32])), "what no side takes");
        assert!(sides.deletes(&g, &kb, &Admits::Record), "a record blob");
        assert!(Readings::default().deletes(&g, &ka, &Admits::Key(kb.to_bytes())), "no fork: any head key");
    }

    /// Peer `h` removes `x` from `g`, its list leaving out what came before (a fork's other
    /// side): the writer's check refuses a removed admin's lowering, so it is written past it.
    /// Peer `h`, removed, removes `x` (spec/validity.md §1.8: its list leaves out `x`'s removal of
    /// it): a counter-removal.
    fn counter_removal(lp: &mut LocalPeer, h: usize, g: Tid, x: Tid) {
        lp.peers[h].engine.lower(&g, &Lowering { holder: x, new: None, retain: None }).unwrap();
    }

    /// Admins H (peer 1) and X (peer 2) of g (peer 0's); X removes H, every peer holding it.
    fn removed_h() -> (LocalPeer, Tid, Vec<Tid>) {
        let mut lp = synced(3);
        let tids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
        let g = target_thing(&mut lp, 0);
        for i in [1, 2] {
            lp.peers[0].engine.grant(&g, &tids[i], &grant(Role::Admin)).unwrap();
        }
        lp.sync_all().unwrap();
        lp.advance(1_000);
        lp.peers[2].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
        lp.sync_all().unwrap();
        (lp, g, tids)
    }

    // spec/validity.md §5.2 Sides (Its own; No order): H, holding X's removal of it, writes its
    // counter-removal of X, its list leaving X's removal out (The list). H records its own
    // lowering trusted, so its seeds take X's removal and H stands. Peer 0 held X's removal
    // before H's: it records nothing, the fork told with no side, and reads the walk's side.
    // As roles-model `a_remover_sides_with_its_own_removal`.
    #[test]
    fn a_remover_sides_with_its_own_counter_removal() {
        let (mut lp, g, tids) = removed_h();
        assert!(!lp.peers[1].engine.roster(&g).contains_key(&tids[1]), "H removed at H");
        lp.advance(1_000);
        counter_removal(&mut lp, 1, g, tids[2]);
        let e = &mut lp.peers[1].engine;
        let r = e.roster(&g);
        assert!(r.contains_key(&tids[1]) && !r.contains_key(&tids[2]), "H sides with its own removal: {r:?}");
        let (ds, _) = e.forks(64);
        assert!(ds.iter().any(|d| d.author == tids[1] && d.side.is_some_and(|s| s.trust)), "{ds:?}");
        lp.sync_all().unwrap();
        let r = lp.peers[0].engine.roster(&g);
        assert!(!r.contains_key(&tids[1]) && r.contains_key(&tids[2]), "peer 0: the walk's side: {r:?}");
        let (ds, _) = lp.peers[0].engine.forks(64);
        assert!(ds.iter().any(|d| d.author == tids[1] && d.side.is_none()), "no order, no side: {ds:?}");
    }

    // spec/validity.md §1.8, spec/keys.md §13 A removal's rotation: H, removed by X (L, its
    // rotation leaving H out), removes X with `lower`, judged in its own walk trusting the
    // removal: one commit stating H's admin path and carrying g's read rotation, made from the
    // epochs H's side reads. Its epoch is H's newest; X holds no secret of it, peer 0 does once
    // on H's side.
    // Fails where the writer judges H by its reading alone (refused), or rotates by it.
    #[test]
    fn a_removed_admins_counter_removal_carries_its_rotation() {
        let (mut lp, g, tids) = removed_h();
        lp.advance(1_000);
        let done = lp.peers[1].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
        let [c] = done.commits[..] else { panic!("one commit: {:?}", done.commits) };
        let e = &mut lp.peers[1].engine;
        let m = e.core.ix.commits.get(&c).unwrap();
        let wrote = |ak: &str| m.view.aspects.iter().any(|a| a.tid == g && a.ak.as_str() == ak);
        assert!(wrote("roles.0") && wrote("keys.0"), "the removal carries the rotation");
        assert!(e.gives(&c).unwrap(), "applies at H");
        let e = &lp.peers[1].engine;
        let read = |lp: &LocalPeer, i: usize| lp.peers[i].engine.epochs(&g).unwrap().role(Role::Read).clone();
        let new = read(&lp, 1).newest().unwrap();
        assert!(e.core.ix.epoch_intro.get(&(g, Role::Read, new)).is_some_and(|i| i.commit == c), "H's newest read epoch is the removal's");
        lp.sync_all().unwrap();
        let d = lp.peers[0].engine.forks(64).0.remove(0);
        lp.peers[0].engine.choose(d.commit, d.op, d.holder, true).unwrap();
        assert!(read(&lp, 0).secret(&new).is_some(), "peer 0, on H's side, boxed");
        assert!(read(&lp, 2).secret(&new).is_none(), "X left out");
    }

    // spec/validity.md §5.2 The counter-removal is a side: X's removal of H (L) and H's
    // counter-removal R, whose seeds take L, are one fork, listed once at every node as R's: at
    // H (its own, trusted), at X (L its own among R's seeds: the holder's side) and at peer 0
    // (no order). H choosing the holder's side reads L applied, as X does; still one fork.
    #[test]
    fn the_counter_removal_is_the_holder_side_of_one_fork() {
        let (mut lp, g, tids) = removed_h();
        lp.advance(1_000);
        counter_removal(&mut lp, 1, g, tids[2]);
        lp.sync_all().unwrap();
        let listed = |lp: &LocalPeer, i: usize| lp.peers[i].engine.forks(64).0.into_iter().map(|d| (d.author, d.holder, d.side.map(|s| s.trust))).collect::<Vec<_>>();
        let r = |side| vec![(tids[1], Actor::Thing(tids[2]), side)];
        assert_eq!((listed(&lp, 0), listed(&lp, 1), listed(&lp, 2)), (r(None), r(Some(true)), r(Some(false))));
        let d = lp.peers[1].engine.forks(64).0.remove(0);
        lp.peers[1].engine.choose(d.commit, d.op, d.holder, false).unwrap();
        for i in [1, 2] {
            let r = lp.peers[i].engine.roster(&g);
            assert!(!r.contains_key(&tids[1]) && r.contains_key(&tids[2]), "peer {i}: L applies: {r:?}");
        }
        assert_eq!(listed(&lp, 1), r(Some(false)));
    }

    // spec/validity.md §5.2 Its own: H records its removal of X (R) trusted as it makes it,
    // with no fork yet; it is no fork to list. X's removal of H (L), made earlier without seeing
    // R, then arrives: a seed of R, so H stands, and the fork is told then, trusted. Fails where
    // its own is recorded only once found as a fork (nothing trusted before L arrives).
    #[test]
    fn a_node_records_its_own_lowering_as_it_makes_it() {
        let mut lp = synced(3);
        let tids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
        let g = target_thing(&mut lp, 0);
        for i in [1, 2] {
            lp.peers[0].engine.grant(&g, &tids[i], &grant(Role::Admin)).unwrap();
        }
        lp.sync_all().unwrap();
        lp.advance(1_000);
        let l = lp.peers[2].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap().commits;
        lp.advance(1_000);
        let r = lp.peers[1].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap().commits;
        let e = &mut lp.peers[1].engine;
        assert!(e.core.sides.trust().iter().any(|op| r.contains(&op.0)), "recorded as made");
        assert!(e.forks(64).0.is_empty(), "no fork to list");
        for c in &l {
            let pk = lp.peers[2].engine.package(c).unwrap().unwrap();
            lp.deliver(1, &pk).unwrap();
        }
        let e = &mut lp.peers[1].engine;
        assert!(e.roster(&g).contains_key(&tids[1]), "H stands");
        let ds = e.forks(64).0;
        assert!(ds.iter().any(|d| r.contains(&d.commit) && d.side.is_some_and(|s| s.trust)), "told, trusted: {ds:?}");
    }

    // spec/validity.md §5.2 A side is an answer: choosing L drops the record of every lowering
    // that cannot stand beside L. H, trusting its own counter-removal R, chooses X's removal of
    // it (L): R's side goes (told still, no side) and H reads itself removed. Fails where a
    // choice adds to the trust set alone (both trusted: R voids L).
    #[test]
    fn choosing_a_lowering_drops_the_side_that_cannot_stand_beside_it() {
        let mut lp = synced(3);
        let tids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
        let g = target_thing(&mut lp, 0);
        for i in [1, 2] {
            lp.peers[0].engine.grant(&g, &tids[i], &grant(Role::Admin)).unwrap();
        }
        lp.sync_all().unwrap();
        lp.advance(1_000);
        let l = lp.peers[2].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap().commits;
        lp.sync_all().unwrap();
        lp.advance(1_000);
        counter_removal(&mut lp, 1, g, tids[2]);
        let e = &mut lp.peers[1].engine;
        assert!(e.roster(&g).contains_key(&tids[1]), "H stands on its own side");
        e.choose(l[0], 0, Actor::Thing(tids[1]), true).unwrap();
        let ds = e.forks(64).0;
        assert!(ds.iter().any(|d| d.author == tids[1] && d.side.is_none()), "R's side dropped: {ds:?}");
        let r = e.roster(&g);
        assert!(!r.contains_key(&tids[1]) && r.contains_key(&tids[2]), "L's side: {r:?}");
    }

    // spec/validity.md §5.2 Pending: as `a_remover_sides_with_its_own_counter_removal`, with
    // peer 3 keeping g in a blind store. Peer 0, a reader holding X's removal before H's, has no
    // side: it holds g pending, kept as in a blind store, and its writes there fail `Pending`.
    // Peer 3, with no side either, keeps g as before: a blind store is never pending. Choosing a
    // side ends it.
    #[test]
    fn a_reader_with_no_side_holds_the_thing_pending_and_a_store_does_not() {
        let mut lp = synced(4);
        let tids: Vec<Tid> = (0..4).map(|i| lp.peers[i].engine.tid()).collect();
        let g = target_thing(&mut lp, 0);
        for (i, r) in [(1, Role::Admin), (2, Role::Admin), (3, Role::Sync)] {
            lp.peers[0].engine.grant(&g, &tids[i], &grant(r)).unwrap();
        }
        lp.sync_all().unwrap();
        lp.advance(1_000);
        lp.peers[2].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
        lp.sync_all().unwrap();
        lp.advance(1_000);
        counter_removal(&mut lp, 1, g, tids[2]);
        lp.sync_all().unwrap();
        let no_side = |e: &crate::engine::Engine| e.forks(64).0.iter().any(|d| d.target == g && d.side.is_none());
        let e = &mut lp.peers[0].engine;
        assert!(no_side(e) && e.core.fork_pending(&g), "peer 0 holds g pending");
        assert!(e.in_blind_store(&g), "kept as in a blind store");
        assert!(matches!(e.lower(&g, &Lowering { holder: tids[3], new: None, retain: None }), Err(crate::Error::Pending(t)) if t == g), "it writes nothing there");
        let e = &lp.peers[3].engine;
        assert!(no_side(e) && !e.core.fork_pending(&g), "peer 3, a blind store, is not pending");
        let d = lp.peers[0].engine.forks(64).0.into_iter().find(|d| d.target == g).unwrap();
        lp.peers[0].engine.choose(d.commit, d.op, d.holder, false).unwrap();
        lp.sync_all().unwrap();
        let e = &lp.peers[0].engine;
        assert!(!e.core.fork_pending(&g) && !e.in_blind_store(&g), "a side chosen: read again");
    }

    // spec/validity.md §5.2 Pending (the node writes nothing there), §2.3 Addenda: admins H
    // (peer 1) and X (peer 2) of g remove each other, so peer 0 holds g pending. Then X removes
    // writer W (peer 3) without W's write, which peer 0 received first: peer 0 would owe an
    // addendum to that removal, but pending it owes nothing there and reports no failed write
    // (it notified `Uncommitted`: world seed 422175430570); a side trusting X's removals owes
    // it again, and the addendum is written.
    #[test]
    fn a_node_pending_on_a_fork_owes_no_addenda_there() {
        let mut lp = synced(4);
        let tids: Vec<Tid> = (0..4).map(|i| lp.peers[i].engine.tid()).collect();
        let g = target_thing(&mut lp, 0);
        for (i, r) in [(1, Role::Admin), (2, Role::Admin), (3, Role::Write)] {
            lp.peers[0].engine.grant(&g, &tids[i], &grant(r)).unwrap();
        }
        lp.sync_all().unwrap();
        lp.advance(1_000);
        let mut m = crate::Mutation::new();
        m.set(g, &osis_base::Ak::new("x:e.0").unwrap(), &osis_base::Value::Int(7)).unwrap();
        lp.peers[3].commit(m).unwrap().unwrap();
        lp.sync(3, 0).unwrap();
        lp.advance(1_000);
        lp.peers[2].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
        lp.sync(2, 1).unwrap();
        lp.sync(2, 0).unwrap();
        lp.advance(1_000);
        counter_removal(&mut lp, 1, g, tids[2]);
        lp.sync(1, 0).unwrap();
        lp.sync(1, 2).unwrap();
        lp.advance(1_000);
        assert!(lp.peers[0].engine.core.fork_pending(&g), "peer 0 holds g pending");
        lp.peers[2].engine.lower(&g, &Lowering { holder: tids[3], new: None, retain: None }).unwrap();
        lp.advance(1_000);
        lp.sync(2, 0).unwrap();
        let e = &mut lp.peers[0].engine;
        assert!(e.core.fork_pending(&g), "peer 0 holds g pending");
        let reported: Vec<_> = e.noted().into_iter().filter(|(n, _)| matches!(n.kind, osis_schema::core_types::NotificationKind::Uncommitted(_))).collect();
        assert!(reported.is_empty(), "nothing owed fails: {reported:?}");
        let addenda = |e: &crate::engine::Engine| e.core.ix.addenda.keys().filter(|(t, c)| *t == g && e.core.ix.commits.get(c).is_some_and(|m| m.view.author == tids[0])).count();
        assert_eq!(addenda(e), 0, "none written while pending");
        let d = e.forks(64).0.into_iter().find(|d| d.target == g).unwrap();
        // trust X's removal of H, or not H's of X
        let trust = d.holder == osis_base::Actor::from(tids[1]);
        e.choose(d.commit, d.op, d.holder, trust).unwrap();
        assert!(!e.core.fork_pending(&g) && !e.roster(&g).contains_key(&tids[1]), "X's side");
        assert_eq!(addenda(e), 1, "the addendum written once a side is chosen");
    }

    // notes/forks-store.md (`SIDES_MAX`): the forks reaching a thing follow the forks
    // held. Admin pairs (1, 2) and (3, 4) of g each remove each other; peer 0 reads g's forks
    // after the first fork and again after the second. Fails with the forks read outside the
    // memo of those reaching g: the first answer kept.
    #[test]
    fn the_forks_reaching_a_thing_follow_the_forks_held() {
        let mut lp = synced(5);
        let tids: Vec<Tid> = (0..5).map(|i| lp.peers[i].engine.tid()).collect();
        let g = target_thing(&mut lp, 0);
        for h in &tids[1..5] {
            lp.peers[0].engine.grant(&g, h, &grant(Role::Admin)).unwrap();
        }
        lp.sync_all().unwrap();
        let fork = |lp: &mut LocalPeer, x: usize, h: usize| {
            lp.advance(1_000);
            lp.peers[x].engine.lower(&g, &Lowering { holder: tids[h], new: None, retain: None }).unwrap();
            lp.advance(1_000);
            counter_removal(lp, h, g, tids[x]);
            lp.sync_all().unwrap();
            lp.peers[0].engine.core.forks_reaching(&g).len()
        };
        let one = fork(&mut lp, 2, 1);
        assert!(one >= 1, "the first fork reaches g");
        let both = fork(&mut lp, 4, 3);
        assert_eq!(both, lp.peers[0].engine.core.forks_held().len(), "every fork held reaches g");
        assert!(both > one, "the second fork reaches g too");
    }

    // spec/sync-store.md §3 Readings, spec/sync-judgement.md §3 may-hold: a store under a fork
    // judges whether a role commit gives by the sides that keep it as a holder, never by its own
    // reading alone. H and X remove each other; store peer 3 holds X's removal first, so its own
    // reading is X's side; X then removes the store, so H's side alone serves it there. A role
    // commit of H's after that is must-hold under g's unit at the store, not idle. Fails with
    // the judgement reading the store's own reading (`Meta::gives`).
    #[test]
    fn a_store_judges_a_role_commit_by_the_sides_it_serves() {
        let mut lp = synced(4);
        let tids: Vec<Tid> = (0..4).map(|i| lp.peers[i].engine.tid()).collect();
        let g = target_thing(&mut lp, 0);
        for (i, r) in [(1, Role::Admin), (2, Role::Admin), (3, Role::Sync)] {
            lp.peers[0].engine.grant(&g, &tids[i], &grant(r)).unwrap();
        }
        lp.sync_all().unwrap();
        lp.advance(1_000);
        lp.peers[2].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
        lp.sync_all().unwrap();
        lp.advance(1_000);
        counter_removal(&mut lp, 1, g, tids[2]);
        lp.sync_all().unwrap();
        lp.advance(1_000);
        lp.peers[2].engine.lower(&g, &Lowering { holder: tids[3], new: None, retain: None }).unwrap();
        lp.sync_all().unwrap();
        lp.advance(1_000);
        let c = lp.peers[1].engine.lower(&g, &Lowering { holder: tids[0], new: None, retain: None }).unwrap().commits[0];
        lp.sync_all().unwrap();
        let e = &mut lp.peers[3].engine;
        assert!(e.core.ix.commits.get(&c).is_some_and(|m| !m.gives()) && e.gives(&c).unwrap(), "gives on H's side alone");
        let f = e.body_facts(&crate::sync::Unit::thing(g), &crate::sync::BodyId { commit: c, ends: None, on: None }).unwrap();
        assert!(f.required && !f.idle, "must-hold at the store: {f:?}");
    }

    // notes/forks-store.md (One view): a node's role for keys is its own reading's, raised
    // to sync where some side gives it more, never above; but on a thing pending, the best any
    // side gives (spec/validity.md §5.2 Pending: judged by its sides). H and X remove each
    // other; peer 3, a reader of g, reads X's side (no order) and X then removes it. On H's side
    // X's removal of peer 3 is void and peer 3 still reads g: pending, peer 3 holds g at read;
    // once it takes the walk's side, at sync, not read. Fails with `role_here` on the own reading
    // alone (none), or a side's role taken whole (read) on a thing not pending, or capped
    // (sync) on one pending.
    #[test]
    fn a_node_removed_on_its_own_side_keeps_sync_where_another_side_keeps_it() {
        let mut lp = synced(4);
        let tids: Vec<Tid> = (0..4).map(|i| lp.peers[i].engine.tid()).collect();
        let g = target_thing(&mut lp, 0);
        for (i, r) in [(1, Role::Admin), (2, Role::Admin), (3, Role::Read)] {
            lp.peers[0].engine.grant(&g, &tids[i], &grant(r)).unwrap();
        }
        lp.sync_all().unwrap();
        lp.advance(1_000);
        lp.peers[2].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
        lp.sync_all().unwrap();
        lp.advance(1_000);
        counter_removal(&mut lp, 1, g, tids[2]);
        lp.sync_all().unwrap();
        assert_eq!(crate::rotation::role_here(&lp.peers[3].engine.core, &g), Some(Role::Read), "peer 3 reads g on X's side");
        lp.advance(1_000);
        lp.peers[2].engine.lower(&g, &Lowering { holder: tids[3], new: None, retain: None }).unwrap();
        lp.sync_all().unwrap();
        let e = &mut lp.peers[3].engine;
        assert!(e.core.fork_pending(&g), "g is pending at peer 3");
        assert_eq!(e.core.side_role(&g), Some(Role::Read), "H's side keeps peer 3 a reader");
        assert_eq!(crate::rotation::role_here(&e.core, &g), Some(Role::Read), "pending, judged by H's side: read");
        for d in e.forks(usize::MAX).0 {
            e.choose(d.commit, d.op, d.holder, false).unwrap();
        }
        assert!(!e.core.fork_pending(&g) && crate::rotation::role_here_in(&e.core, e.core.timelines(), &g).is_none(), "the walk's side: peer 3 removed");
        assert_eq!(crate::rotation::role_here(&e.core, &g), Some(Role::Sync), "sync by H's side, never read");
    }

    // spec/validity.md §4 What gives: what a node keeps is the least set closed under
    // what its kept grant writes are read through. A session writer can reset an entry of its own
    // it has yet to write, so two of its role commits can each read through the other's entry
    // (stood in for here by their index rows). Kept while one is the contested write of a
    // fork, neither keeps the other once that ends. Fails where a commit gives while a reader
    // gives, judged one at a time.
    #[test]
    fn reads_naming_each_other_keep_nothing_of_themselves() {
        let (mut lp, g, tids) = removed_h();
        // removed, H grants two things of its own anyway (no boxes): peer 0 applies neither
        lp.advance(1_000);
        let mut cs = Vec::new();
        for _ in 0..2 {
            let x = target_thing(&mut lp, 1);
            let mut m = crate::Mutation::new();
            crate::flows::put_grant(&mut m, g, x, &grant(Role::Read)).unwrap();
            m.unchecked();
            lp.peers[1].engine.core.faults.skip_writer_rules = true;
            cs.push(lp.peers[1].commit(m).unwrap().unwrap());
            lp.peers[1].engine.core.faults.skip_writer_rules = false;
        }
        lp.sync_all().unwrap();
        let [a, b] = cs[..] else { panic!("two grants: {cs:?}") };
        let e = &mut lp.peers[0].engine;
        assert!(!e.gives(&a).unwrap() && !e.gives(&b).unwrap(), "neither applies at peer 0");
        let w = osis_perm::WriteId(a, 0);
        e.run(|tx| {
            for (y, x) in [(a, b), (b, a)] {
                tx.core.ix.reads_from.insert(y, x);
                tx.core.ix.read_by.insert(x, y);
            }
            tx.core.sides.set(w, osis_base::Actor::Thing(tids[1]), None);
            tx.core.judge_gives([a]);
            Ok(())
        })
        .unwrap();
        assert!(e.gives(&a).unwrap() && e.gives(&b).unwrap(), "a told, b read through by a");
        e.run(|tx| {
            tx.core.sides.map.remove(&(w, osis_base::Actor::Thing(tids[1])));
            tx.core.judge_gives([a]);
            Ok(())
        })
        .unwrap();
        assert!(!e.gives(&a).unwrap() && !e.gives(&b).unwrap(), "nothing outside the pair gives");
        e.run(|tx| {
            for (y, x) in [(a, b), (b, a)] {
                tx.core.ix.reads_from.remove(&y, &x);
                tx.core.ix.read_by.remove(&x, &y);
            }
            Ok(())
        })
        .unwrap();
    }

    // spec/validity.md §5.2 Held first, fork or not: admins H, X and Y of g. Y removes X (L);
    // X, not having seen L, removes H (S); H, holding L, removes X (R), its list leaving S out.
    // Peer 0 holds L and R, then S: S is a seed of R, void there through L, so trusting R changes
    // nothing and R is no fork. Peer 0 records R trusted all the same (a seed void now may apply
    // after another change, with no seed fresh then), and lists nothing. Fails where held first
    // is judged only over the update's forks.
    #[test]
    fn held_first_records_a_lowering_whose_seed_comes_void() {
        let mut lp = synced(4);
        let tids: Vec<Tid> = (0..4).map(|i| lp.peers[i].engine.tid()).collect();
        let g = target_thing(&mut lp, 0);
        for i in [1, 2, 3] {
            lp.peers[0].engine.grant(&g, &tids[i], &grant(Role::Admin)).unwrap();
        }
        lp.sync_all().unwrap();
        let send = |lp: &mut LocalPeer, from: usize, cs: &[osis_base::CommitId], to: &[usize]| {
            for c in cs {
                let pk = lp.peers[from].engine.package(c).unwrap().unwrap();
                for &t in to {
                    lp.deliver(t, &pk).unwrap();
                }
            }
        };
        lp.advance(1_000);
        let l = lp.peers[3].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap().commits;
        send(&mut lp, 3, &l, &[0, 1]);
        lp.advance(1_000);
        let s = lp.peers[2].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap().commits;
        lp.advance(1_000);
        let r = lp.peers[1].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap().commits;
        send(&mut lp, 1, &r, &[0]);
        let e = &mut lp.peers[0].engine;
        assert!(e.forks(64).0.is_empty(), "no fork before S");
        send(&mut lp, 2, &s, &[0]);
        let e = &mut lp.peers[0].engine;
        assert!(s.iter().all(|c| e.core.ix.commits.contains_key(c) && !e.gives(c).unwrap()), "S held, void");
        assert!(!e.core.timelines_mut().aside().forks().iter().any(|w| r.contains(&w.0)), "R is no open fork");
        assert!(e.core.sides.trust().iter().any(|op| r.contains(&op.0)), "R recorded trusted");
        assert!(e.forks(64).0.is_empty(), "no fork to list while its trust changes nothing");
    }

    /// Peer `i` commits what `f` puts in a mutation stamped `ms` before now, past its writer's
    /// rules (a party writing with no authority, or backdating).
    fn forged(lp: &mut LocalPeer, i: usize, ms: u64, f: impl FnOnce(&crate::engine::Tx<'_>, &mut crate::Mutation) -> crate::Result<()>) -> osis_base::CommitId {
        let mut m = crate::Mutation::new();
        lp.peers[i].engine.run(|tx| f(tx, &mut m)).unwrap();
        m.ts = Some(osis_base::Ts::make(osis_base::Time(lp.peers[i].engine.wall().0 - ms), 0).unwrap());
        m.unchecked();
        lp.peers[i].engine.core.faults.skip_writer_rules = true;
        let c = lp.peers[i].commit(m).unwrap().unwrap();
        lp.peers[i].engine.core.faults.skip_writer_rules = false;
        c
    }

    // spec/validity.md §5.2 Held first, a recorded side keeps the other side of its fork
    // unrecorded (roles-model `a_recorded_side_keeps_the_other_side_of_its_fork_unrecorded`). H
    // and X administer g, B (peer 3) reads it. H removes X (R); X, not having seen R, lowers H to
    // write (D). B holds D, then R, a seed of D: it records D, whose seeds take R. X then
    // backdates its own leave before R, so D applies nowhere and B's walk applies R, and a grant
    // of B's stamped between, a seed of R. B records nothing for R: D cannot stand beside it.
    // Fails where held first reads no recorded side.
    #[test]
    fn a_recorded_side_keeps_the_other_side_of_its_fork_unrecorded() {
        let mut lp = synced(4);
        let tids: Vec<Tid> = (0..4).map(|i| lp.peers[i].engine.tid()).collect();
        let g = target_thing(&mut lp, 0);
        for i in [1, 2] {
            lp.peers[0].engine.grant(&g, &tids[i], &grant(Role::Admin)).unwrap();
        }
        lp.peers[0].engine.grant(&g, &tids[3], &grant(Role::Read)).unwrap();
        lp.sync_all().unwrap();
        lp.advance(10_000);
        let send = |lp: &mut LocalPeer, from: usize, cs: &[osis_base::CommitId]| {
            for c in cs {
                let pk = lp.peers[from].engine.package(c).unwrap().unwrap();
                lp.deliver(3, &pk).unwrap();
            }
        };
        let r = lp.peers[1].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap().commits;
        lp.advance(1_000);
        let d = lp.peers[2].engine.lower(&g, &Lowering { holder: tids[1], new: Some(grant(Role::Write)), retain: None }).unwrap().commits;
        send(&mut lp, 2, &d);
        send(&mut lp, 1, &r);
        let e = &mut lp.peers[3].engine;
        assert!(e.forks(64).0.iter().any(|f| d.contains(&f.commit) && f.side.is_some_and(|s| s.trust)), "D recorded");
        let leave = forged(&mut lp, 2, 7_000, |tx, m| crate::flows::grants::removal(tx, m, g, tids[2]));
        send(&mut lp, 2, &[leave]);
        let e = &mut lp.peers[3].engine;
        assert!(r.iter().any(|c| e.gives(c).unwrap()), "R applies at B");
        let b = tids[3];
        let s = forged(&mut lp, 2, 5_000, |tx, m| {
            crate::flows::grants::reset_current(tx, m, g, b)?;
            crate::flows::put_grant(m, g, b, &grant(Role::Write))
        });
        send(&mut lp, 2, &[s]);
        let e = &mut lp.peers[3].engine;
        assert!(e.core.ix.commits.contains_key(&s), "S held");
        let ds = e.forks(64).0;
        assert!(!ds.iter().any(|f| r.contains(&f.commit) && f.side.is_some_and(|s| s.trust)), "R not recorded: {ds:?}");
    }
    // spec/validity.md §5.4 Fork lowerings: a part signed with no authority applies in no pass,
    // so it joins no fork. H and X read g, then administer it. H removes X (L); X, not having
    // seen L, removes H later (R). Peer 0 holds R first, then L: R is recorded and forks L.
    // H then signs a removal of X stamped while it only read g, its list empty: a lowering
    // ordered before R of a hop R rests on, applied by no pass. Peer 0 defeats L alone. Fails
    // where every held lowering that cannot stand beside a fork joins it.
    #[test]
    fn junk_signed_with_no_authority_joins_no_fork() {
        let mut lp = synced(3);
        let tids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
        let g = target_thing(&mut lp, 0);
        for i in [1, 2] {
            lp.peers[0].engine.grant(&g, &tids[i], &grant(Role::Read)).unwrap();
        }
        lp.sync_all().unwrap();
        lp.advance(10_000);
        for i in [1, 2] {
            lp.peers[0].engine.grant(&g, &tids[i], &grant(Role::Admin)).unwrap();
        }
        lp.sync_all().unwrap();
        lp.advance(1_000);
        let l = lp.peers[1].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap().commits;
        lp.advance(1_000);
        let r = lp.peers[2].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap().commits;
        for c in &r {
            let pk = lp.peers[2].engine.package(c).unwrap().unwrap();
            lp.deliver(0, &pk).unwrap();
        }
        for c in &l {
            let pk = lp.peers[1].engine.package(c).unwrap().unwrap();
            lp.deliver(0, &pk).unwrap();
        }
        let mut m = crate::Mutation::new();
        lp.peers[1].engine.run(|tx| crate::flows::grants::removal(tx, &mut m, g, tids[2])).unwrap();
        m.frontier(osis_perm::Frontier::new(Vec::<osis_base::CommitId>::new()));
        m.ts = Some(osis_base::Ts::make(osis_base::Time(crate::rotation::tests::T0.0 + 5_000), 0).unwrap());
        m.unchecked();
        lp.peers[1].engine.core.faults.skip_writer_rules = true;
        let junk = lp.peers[1].commit(m).unwrap().unwrap();
        lp.peers[1].engine.core.faults.skip_writer_rules = false;
        let pk = lp.peers[1].engine.package(&junk).unwrap().unwrap();
        lp.deliver(0, &pk).unwrap();
        let e = &mut lp.peers[0].engine;
        assert!(e.core.ix.commits.contains_key(&junk) && !e.gives(&junk).unwrap(), "the junk is held and applies in no pass");
        assert!(e.forks(64).0.iter().any(|d| d.author == tids[2] && d.side.is_some_and(|s| s.trust)), "R is recorded");
        let defeated: std::collections::BTreeSet<osis_base::CommitId> = e.core.ix.defeated.iter().copied().collect();
        assert_eq!(defeated, l.iter().copied().collect(), "L alone is defeated");
    }

    // notes/local-store.md, Failed reads: a trial gives the failure of a read made in it, not
    // what its code made of the failure.
    #[test]
    fn a_trial_over_a_failed_read_fails() {
        let mut lp = synced(1);
        let p = &mut lp.peers[0];
        p.blob_disk.0.faults().fail_read(1, false);
        let r = p.engine.undone(|tx| Ok(tx.blobs.get(&osis_base::BlobId([7; 32])).is_ok()));
        assert!(matches!(r, Err(crate::Error::Store(_))), "{r:?}");
        assert!(p.engine.undone(|tx| Ok(tx.blobs.get(&osis_base::BlobId([7; 32])).is_ok())).unwrap());
    }

    // spec/sync-compaction.md §2 Superseded parts: peers are asked again for what fell, never for
    // what fell in a trial alone.
    #[test]
    fn what_falls_in_a_trial_asks_no_peer() {
        let mut lp = synced(1);
        let e = &mut lp.peers[0].engine;
        let (t, ak) = (e.tid(), osis_base::Ak::new("x:v.0").unwrap());
        let mut feed = e.fell_feed();
        let fall = |tx: &mut crate::engine::Tx<'_>| {
            crate::retention::memory::fell(tx, &t, &ak);
            Ok(())
        };
        e.undone(fall).unwrap();
        assert_eq!(feed.added(), []);
        e.run(fall).unwrap();
        assert_eq!(feed.added(), [t]);
    }
}
