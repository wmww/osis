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
    /// Per side (its forks and assignment) and actor, the actor's keys as that side reads them (`State::keys_on`).
    side_keys: Memo<(Arc<Vec<crate::sides::Fork>>, Vec<bool>, Tid), Arc<osis_keys::ThingKeys>> = "side keys",
    /// Per thing, the best role a side gives this node there (`State::side_role`).
    side_roles: Memo<Tid, Option<osis_base::Role>> = "side roles",
    /// Per thing forks reach, the role commits on it that give on some side (`State::gives_on_sides`).
    gives_on_sides: Memo<Tid, Arc<BTreeSet<CommitId>>> = "gives on sides",
    /// The things this node holds pending (`State::fork_pending`).
    fork_pending: Memo<(), Arc<std::collections::BTreeSet<Tid>>> = "fork pending",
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
    /// The actor lowered: a thing or a key actor.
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

    pub(crate) fn encode(&self) -> Vec<u8> {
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
    tell_untold(core);
}

/// Tells fork (`op`, `holder`): recorded told, and a `fork` notification where shown.
fn tell(core: &mut Core, op: WriteId, holder: Actor) {
    let Some((author, _, target)) = core.timelines().grant_op(&op) else { return };
    let side = core.sides.get(op, holder);
    core.sides.tell(op, holder);
    core.judge_gives([op.0]);
    if core.shows_fork(&target) {
        let side = side.map(|s| if s.trust { ForkSide::Author } else { ForkSide::Removed });
        let n = crate::Note::fork(ForkFound { target: Weak(target), author: Weak(author), actor: holder, commit: op.0, op: op.1 as u64, side });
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
    for (k, _) in gone {
        core.sides.forget(&k);
    }
    if trusted {
        feed(core);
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
/// (spec/validity.md §5.2 A side is an answer): recorded, fed to the walk, and every judgement letting a part in judged again in this transaction (`apply::take_in`): a part
/// the side excludes waits, one it takes in joins, whatever came first.
pub(crate) fn choose_in(tx: &mut Tx<'_>, sides: &[(WriteId, Actor, bool)]) -> Result<()> {
    for (w, holder, trust) in sides {
        record(tx.core, *w, *holder, Side { trust: *trust, chosen: true });
    }
    tx.core.judge_gives(sides.iter().map(|s| s.0 .0));
    feed(tx.core);
    tell_untold(tx.core);
    crate::apply::take_in(tx)
}

/// Most sides a node keeping units in a blind store tries per update (notes/forks.md, Blind stores).
/// Resource bound against hostile input: a removed admin signing a backdated lowering per holder
/// makes 2^n sides. Past it the sides trusting the fewest forks are tried (`assignments`), and of a side not
/// tried nothing is known (`every_side_tried`): nothing is given by it, and nothing taken for it. 0: a store
/// serves its own reading alone; infinity: work exponential in the forks held.
const SIDES_MAX: usize = 64;

/// Whether `assignments` gives every one of `n` forks.
fn tried_whole(n: usize) -> bool {
    u32::try_from(n).ok().and_then(|n| 1usize.checked_shl(n)).is_some_and(|all| all <= SIDES_MAX)
}

/// One fork: a contested lowering R (its grant write and the holder it lowers) and the thing it
/// is on.
pub(crate) type Fork = (WriteId, Actor, Tid);

/// One side's walk: this node's timeline with the trust set of one assignment of trust to the
/// forks listed (`State::side_walks`). Read only through the memo that made it, which read the
/// whole timeline, so it holds exactly while that does.
#[derive(Clone)]
pub(crate) struct SideWalk {
    /// The forks listed.
    forks: Arc<Vec<Fork>>,
    /// The assignment: per fork listed, whether it is trusted.
    trust: Vec<bool>,
    pub(crate) tl: osis_perm::Timeline,
}

impl PartialEq for SideWalk {
    fn eq(&self, o: &SideWalk) -> bool {
        self.trust == o.trust
    }
}

impl std::fmt::Debug for SideWalk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SideWalk({:?})", self.trust)
    }
}

impl crate::engine::held::Walk for SideWalk {
    fn roles_now(&self, thing: &Tid, ts: osis_base::Ts) -> (Arc<BTreeMap<Actor, osis_base::Role>>, Option<osis_base::Time>) {
        self.tl.roles_on_now(thing, ts)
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
    /// (`SIDES_MAX`).
    pub(crate) fn forks_reaching(&self, a: &Tid) -> Arc<Vec<Fork>> {
        if self.forks_held().is_empty() {
            return Arc::default();
        }
        // the forks read inside, so the answer holds only while they do
        self.fork_views.forks_of.get(a, || Arc::new(self.forks_held().iter().filter(|f| self.ix.held.reach(&std::iter::once(f.2).collect()).contains(a)).copied().collect()))
    }

    /// Whether `is` of the timeline of a side of a fork that reaches `a`. With none nothing walks: a walk reads the
    /// timeline whole.
    pub(crate) fn any_side(&self, a: &Tid, is: impl Fn(&osis_perm::Timeline) -> bool) -> bool {
        let forks = self.forks_reaching(a);
        !forks.is_empty() && self.side_walks(&forks).iter().any(|w| is(&w.tl))
    }

    /// Whether this node holds `a` pending (spec/validity.md §5.2 Pending): an open fork on a thing
    /// it reads (`shows_fork`), with no side recorded here, reaches `a` (`pending_reach`), and
    /// `a` is no own thing (the node itself, read through nobody's role). It keeps `a` as one kept
    /// in a blind store (`closure::class_of`), writes nothing there
    /// (`write::check_role`, `State::node_role`) and the API reads nothing
    /// of it, until a side is recorded. Cost: a timeline copy and fork search per change of the
    /// timeline, only while a fork is held (as `forks_held`).
    pub fn fork_pending(&self, a: &Tid) -> bool {
        if self.forks_held().is_empty() || *a == self.tid() {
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
        let holds = |x: &Tid, y: &Tid| roles_on(self, self.timelines(), y).contains_key(&Actor::Thing(*x)) || self.side_walks(&self.forks_reaching(y)).iter().any(|w| roles_on(self, w, y).contains_key(&Actor::Thing(*x)));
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
    /// `m`'s keys as side `w` reads them, `read` of its walk, kept per side and `m` (`Views::side_keys`): the walk is
    /// read again through its memo, so the answer holds while that walk does.
    pub(crate) fn keys_of_side(&self, w: &SideWalk, m: &Tid, read: impl Fn(&SideWalk) -> Arc<osis_keys::ThingKeys>) -> Arc<osis_keys::ThingKeys> {
        self.fork_views.side_keys.get(&(w.forks.clone(), w.trust.clone(), *m), || {
            let walks = self.side_walks(&w.forks);
            walks.iter().find(|x| x.trust == w.trust).map(&read).unwrap_or_default()
        })
    }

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
                out.push(SideWalk { forks: forks.clone(), trust: a, tl });
            }
            Arc::new(out)
        })
    }

    /// Whether `side_walks` has every side of the forks reaching `a`. What holds of each side tried holds of every
    /// one only then.
    pub(crate) fn every_side_tried(&self, a: &Tid) -> bool {
        tried_whole(self.forks_reaching(a).len())
    }

    /// Whether some side of the forks reaching `a` may apply end `c` on it: one tried does, or not every one was.
    ///
    /// Invariant: an end is void for good only where each side was asked, or whoever makes forks enough has a key
    /// handed to one whom a side not asked removed.
    pub(crate) fn sides_stand(&self, a: &Tid, c: &CommitId) -> bool {
        if !self.every_side_tried(a) {
            return true;
        }
        let forks = self.forks_reaching(a);
        let Some(m) = self.ix.commits.get(c).filter(|_| !forks.is_empty()) else { return false };
        self.side_walks(&forks).iter().any(|w| self.ends_stand(Some(w), a, c, m))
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

/// The roles every thing holds on `g` on walk `w` now.
fn roles_on(core: &crate::engine::State, w: &impl crate::engine::held::Walk, g: &Tid) -> Arc<BTreeMap<Actor, osis_base::Role>> {
    core.time.at(|now| {
        let (r, until) = w.roles_now(g, crate::flows::ts_at(now));
        (r, until.map(|u| u.0))
    })
}

impl crate::engine::State {
    /// The roles a store answers by (spec/sync-store.md §3 Readings): whether some reading of `g`, this
    /// node's own or a side's of the forks reaching it, gives `who` at least `role` there.
    pub(crate) fn some_reading_gives(&self, g: &Tid, who: &Actor, role: osis_base::Role) -> bool {
        let gives = |r: Arc<BTreeMap<Actor, osis_base::Role>>| r.get(who).is_some_and(|x| *x >= role);
        gives(roles_on(self, self.timelines(), g)) || self.side_walks(&self.forks_reaching(g)).iter().any(|w| gives(roles_on(self, w, g)))
    }

    /// Whether held commit `c` gives anything held (`Meta::gives`; spec/validity.md §4 What gives), on
    /// some reading of the things it is on.
    pub(crate) fn gives(&self, c: &CommitId) -> bool {
        let Some(m) = self.ix.commits.get(c) else { return false };
        m.gives() || m.header.role.is_some() && m.view.aspects.first().is_some_and(|a| self.gives_on_sides(&a.tid).contains(c))
    }

    /// The role commits on `t` that give on a side of the forks reaching it: those with a grant write its walk
    /// applies, and what they name.
    ///
    /// Invariant: what gives is closed under what it names on every side, as in this node's own reading
    /// (`Core::judge_gives`): else who pulls it from here lacks a commit it names, and holds it pending for good.
    fn gives_on_sides(&self, t: &Tid) -> Arc<BTreeSet<CommitId>> {
        let forks = self.forks_reaching(t);
        if forks.is_empty() {
            return Arc::default();
        }
        self.fork_views.gives_on_sides.get(t, || {
            let walks = self.side_walks(&forks);
            let ops = |c: &CommitId| self.ix.held.grant_commit(c).map_or(0, |r| r.ops.len() as u32);
            let applied = |c: &CommitId| walks.iter().any(|w| (0..ops(c)).any(|i| w.tl.is_applied(&WriteId(*c, i))));
            let mut go: Vec<CommitId> = self.role_commits(t).map(|x| x.0).filter(applied).collect();
            let mut out = BTreeSet::new();
            while let Some(c) = go.pop() {
                if out.insert(c) {
                    go.extend(self.ix.commits.get(&c).into_iter().flat_map(|m| &m.view.names).copied());
                }
            }
            Arc::new(out)
        })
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

    /// `f` of this node's state, all of it undone after: the transaction rolls back, and what
    /// `apply::take_in` took from the waits and the held set's queues is put back.
    pub(crate) fn undone<T>(&mut self, f: impl FnOnce(&mut Tx<'_>) -> Result<T>) -> Result<T> {
        let pend = self.core.pend.clone();
        let drops = self.core.tables.drops.clone();
        let queues = self.core.ix.held.queues();
        let mut out = None;
        let r = self.run(|tx| {
            out = Some(f(tx));
            // rolled back
            Err::<(), _>(Error::Misuse("trial"))
        });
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
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec/validity.md §5.2 Sides of its forks: whether every side was tried is said as `assignments` tries them
    #[test]
    fn every_side_is_tried_or_said_not_to_be() {
        for n in [0, 1, 5, 6, 7, 8] {
            assert_eq!(tried_whole(n), assignments(n).len() == 1 << n, "{n} forks");
        }
        assert!(!tried_whole(usize::MAX));
    }
}
