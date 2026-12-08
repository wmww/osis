//! The trust store (notes/disputes.md, Detection and sides): this node's sides in admin disputes,
//! durable in one local record (`records::SIDES`), fed to the walk as its trust set. With the
//! `osis` API the one home of dispute types outside osis-perm (the coherence rule;
//! tools/policy.py).
//!
//! A side is recorded per dispute (R, holder) by default or by `Engine::choose`
//! (spec/validity.md §5.2 Sides): R trusted where this node made it (its own), or where an
//! update brought another party's seed of R while the reading before applied R (held first);
//! with no order between R and its seeds, nothing, the dispute only told. A recorded side stays
//! until chosen otherwise or until R is forgotten (`forget_commit`: a side's owner is R); a
//! trusted write the walk cannot apply is void there.

use crate::engine::maps::{JMap, Indexed};
use crate::engine::{records, Core, Tx};
use crate::error::{Error, Result};
use crate::events::{Event, Origin};
use osis_base::{CommitId, Holder, Tid, Value};
use crate::engine::index::Rec;
use osis_perm::WriteId;
use std::collections::{BTreeMap, BTreeSet};

/// The side taken in one dispute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Side {
    /// R (the author's removal) is trusted; else the walk's side (the holder's).
    pub trust: bool,
    /// Taken by `Engine::choose`, not by default.
    pub chosen: bool,
}

/// An open dispute as the engine reports it (`Engine::disputes`, `Event::DisputeDetected`):
/// `author`'s grant write `op` of `commit`, lowering `holder` on `target`, which held writes
/// `author` had not received void; trusting it turns that around.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisputeInfo {
    pub commit: CommitId,
    pub op: u32,
    /// A thing, or a key (a dispute over a key's grant, spec/permissions.md §2.4 Key grants).
    pub holder: Holder,
    pub target: Tid,
    pub author: Tid,
    /// The side taken here, if any (none: the walk's, nothing recorded).
    pub side: Option<Side>,
}

/// The sides recorded per admin dispute, an index (`Engine::run` persists them when the
/// transaction changed any). `None`: the dispute was told and no side is recorded (no order).
#[derive(Clone, Default)]
pub struct Sides {
    map: JMap<(WriteId, Holder), Option<Side>>,
}

impl Sides {
    pub(crate) fn decode(bytes: &[u8]) -> Result<Sides> {
        let bad = || Error::Corrupt("sides");
        let Some(Value::List(items)) = Value::from_bytes(bytes) else { return Err(bad()) };
        let mut map = JMap::default();
        for it in items {
            let Value::List(f) = it else { return Err(bad()) };
            match f.as_slice() {
                [Value::Bytes(c), Value::Int(op), holder @ Value::Bytes(_), Value::Int(flags)] => {
                    let commit = CommitId(c.as_slice().try_into().map_err(|_| bad())?);
                    let op = u32::try_from(*op).map_err(|_| bad())?;
                    let holder = <Holder as Rec>::from(holder).ok_or_else(bad)?;
                    let side = (flags & 4 == 0).then_some(Side { trust: flags & 1 == 1, chosen: flags & 2 == 2 });
                    map.insert((WriteId(commit, op), holder), side);
                }
                _ => return Err(bad()),
            }
        }
        map.commit();
        Ok(Sides { map })
    }

    fn encode(&self) -> Vec<u8> {
        let flags = |s: &Option<Side>| s.map_or(4, |s| i64::from(s.trust) | i64::from(s.chosen) << 1);
        let items: Vec<Value> = self.map.iter().map(|((w, m), s)| Value::List(vec![Value::Bytes(w.0 .0.to_vec()), Value::Int(i64::from(w.1)), m.to(), Value::Int(flags(s))])).collect();
        Value::List(items).to_bytes()
    }

    /// The trust set: the ops of the sides that trust R.
    pub(crate) fn trust(&self) -> BTreeSet<WriteId> {
        self.map.iter().filter(|(_, s)| s.is_some_and(|s| s.trust)).map(|(k, _)| k.0).collect()
    }

    /// The side recorded in dispute (R, holder).
    pub(crate) fn get(&self, op: WriteId, holder: Holder) -> Option<Side> {
        self.map.get(&(op, holder)).copied().flatten()
    }

    /// Whether commit `c` holds the R of a dispute told here.
    pub(crate) fn names(&self, c: &CommitId) -> bool {
        self.map.range(first_of(c)..).next().is_some_and(|(k, _)| k.0 .0 == *c)
    }

    /// Whether dispute (R, holder) was told.
    fn told(&self, op: WriteId, holder: Holder) -> bool {
        self.map.contains_key(&(op, holder))
    }

    fn set(&mut self, op: WriteId, holder: Holder, side: Option<Side>) {
        self.map.insert((op, holder), side);
    }
}

/// The least key of commit `c`'s disputes.
fn first_of(c: &CommitId) -> (WriteId, Holder) {
    (WriteId(*c, 0), Holder::Thing(Tid::from_bytes([0; osis_base::format::TID_LEN])))
}

impl Sides {
    /// Whether the running transaction changed a side.
    fn changed(&self) -> bool {
        self.map.changed()
    }
}

impl Indexed for Sides {
    fn commit(&mut self) {
        self.map.commit();
    }
    fn writes(&self) -> u64 {
        self.map.writes()
    }
}

/// Records the default side of every dispute held after the timeline update that reported `c`
/// that has no side recorded (spec/validity.md §5.2 Sides), feeds the trust set to the walk
/// when one trusts, and reports each dispute once (`Event::DisputeDetected`). R is trusted when
/// this node made it (Its own: decided at the first update where trusting it matters, which
/// reads as recording it when made), or when the update brought another party's seed of R and
/// the reading before applied R, other than as a may-grant grant (Held first); else nothing is
/// recorded (No order), and a later update bringing a seed may still record it.
/// The fork lowerings read the held grant writes, so a commit leaving (`Changed::held`, no op
/// new or moved) is judged again too.
pub(crate) fn after_update(core: &mut Core, c: &osis_perm::Changed) {
    if c.ops.is_empty() && c.held.is_empty() {
        return;
    }
    let found_all = core.timelines_mut().aside().disputes();
    let found = found_all.clone();
    let mut trusts = false;
    for op in found {
        let Some((author, holder, target)) = core.timelines().grant_op(&op) else { continue };
        if core.sides.get(op, holder).is_some() {
            continue;
        }
        // Invariant: only `apply::apply_local` (a commit this engine built) gives `Local`, and it
        // is kept in the commit's record, so a reopened node reads its own alike; a copy of
        // its commit reaching it from outside is another party's (Its own). Read lazily, it
        // stands for a record made when R was made only while nothing drops an unchosen record
        // ("cannot stand beside", not read: notes/perm-paths.md); once that is built, record own
        // lowerings at commit instead.
        let own = core.ix.commits.get(&op.0).is_some_and(|m| m.origin == Origin::Local);
        let trust = own || held_first(core, c, op);
        let told = core.sides.told(op, holder);
        if trust || !told {
            core.sides.set(op, holder, trust.then_some(Side { trust, chosen: false }));
            core.judge_gives([op.0]);
        }
        trusts |= trust;
        if !told {
            core.events.queue(Event::DisputeDetected { commit: op.0, op: op.1, holder, target, author, trust });
        }
    }
    if trusts {
        feed(core);
    }
    defeat(core, (!trusts).then_some(found_all));
}

/// Held first (spec/validity.md §5.2 Sides): the update `c` brought a commit of another party
/// that is a seed of R (`op`), held before as R was, and the reading before applied R other than
/// as a may-grant grant.
fn held_first(core: &mut Core, c: &osis_perm::Changed, op: WriteId) -> bool {
    if c.fresh.contains(&op.0) || core.timelines().way(&op) == Some(osis_perm::paths::Way::MayGrant) {
        return false;
    }
    let was = if c.ops.contains(&op) { c.was_applied.contains(&op) } else { core.timelines().is_applied(&op) };
    if !was {
        return false;
    }
    let seeds = core.timelines_mut().aside().seed_commits(&op);
    seeds.iter().any(|s| c.fresh.contains(s) && core.ix.commits.get(s).is_some_and(|m| m.origin == Origin::Remote))
}

/// Records this node's fork lowerings and what its reading defeats of them (spec/validity.md
/// §5.4, `Indexes::forks`, `Indexes::defeated`): the commits of the fork lowerings of its fights
/// (each recorded trusted write with a seed, each dispute: `disputes`, else found afresh), and
/// those the settled walk does not apply. Read after the walk settles and never by it (the
/// coherence rule's walk output; notes/disputes.md).
pub(crate) fn defeat(core: &mut Core, disputes: Option<BTreeSet<WriteId>>) {
    let trust = core.sides.trust();
    let (f, d): (BTreeSet<CommitId>, BTreeSet<CommitId>) = if core.sides.map.is_empty() && disputes.as_ref().is_none_or(BTreeSet::is_empty) {
        // no fight recorded or told: nothing defeated (every dispute found is told at once)
        Default::default()
    } else {
        let disputes = match disputes {
            Some(d) => d,
            None => core.timelines_mut().aside().disputes(),
        };
        let (f, d) = core.timelines_mut().aside().forks(&trust, &disputes);
        (f.into_iter().map(|w| w.0).collect(), d.into_iter().map(|w| w.0).collect())
    };
    let same = |set: &crate::engine::maps::JSet<CommitId>, to: &BTreeSet<CommitId>| set.len() == to.len() && to.iter().all(|c| set.contains(c));
    if same(&core.ix.defeated, &d) && same(&core.ix.forks, &f) {
        return;
    }
    for (set, to) in [(&mut core.ix.defeated, d), (&mut core.ix.forks, f)] {
        let gone: Vec<CommitId> = set.iter().filter(|c| !to.contains(*c)).copied().collect();
        for c in gone {
            set.remove(&c);
        }
        set.extend(to);
    }
    core.touch();
}

/// Feeds the recorded sides to the walk as its trust set; the things whose validity may have
/// changed wait for `rejudge_all` as after any timeline change.
fn feed(core: &mut Core) {
    let trust = core.sides.trust();
    let changed = core.timelines_mut().change(|t| t.set_trust(&trust));
    core.timelines_changed(changed);
}

/// Commit `c` is forgotten: the sides recorded in its disputes go with it (a side's owner is its
/// removal R; a node holding R again judges its side as one that never held it).
pub(crate) fn forget_commit(core: &mut Core, c: &CommitId) {
    let gone: Vec<((WriteId, Holder), bool)> = core.sides.map.range(first_of(c)..).take_while(|(k, _)| k.0 .0 == *c).map(|(k, s)| (*k, s.is_some_and(|s| s.trust))).collect();
    let trusted = gone.iter().any(|(_, t)| *t);
    let any = !gone.is_empty();
    for (k, _) in gone {
        core.sides.map.remove(&k);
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

/// Takes side `trust` in dispute (`w`, `holder`) as one input move (spec/validity.md §5.2 A side
/// is an answer): recorded, fed to the walk, the defeated set read again, and every standing
/// judgement re-judged in this transaction (`apply::take_in`): a part the side excludes waits, one
/// it takes in joins, whatever came first. What gives on the disputed thing's reach moves
/// (`Core::roles_moved`): a role commit refused there may give on this side, though no held
/// grant write moved.
pub(crate) fn choose_in(tx: &mut Tx<'_>, w: WriteId, holder: Holder, trust: bool) -> Result<()> {
    tx.core.sides.set(w, holder, Some(Side { trust, chosen: true }));
    tx.core.judge_gives([w.0]);
    feed(tx.core);
    defeat(tx.core, None);
    // the trust set is an input of whether a role commit not held here would give, whatever the
    // walk over what is held does: what gives on the disputed thing's reach moved
    if let Some(target) = tx.core.timelines().grant_op(&w).map(|x| x.2) {
        let reach = tx.core.ix.held.reach(&std::iter::once(target).collect());
        tx.core.roles_moved(&reach);
    }
    crate::apply::take_in(tx)
}

/// Reads the record at open and gives the walk its trust set before anything is evaluated.
pub(crate) fn load(tx: &mut Tx<'_>) -> Result<()> {
    if let Some(b) = tx.txn.get_local(records::SIDES)? {
        tx.core.sides = Sides::decode(&b)?;
        let trust = tx.core.sides.trust();
        if !trust.is_empty() {
            tx.core.timelines_mut().change(|t| t.set_trust(&trust));
        }
    }
    Ok(())
}

impl crate::engine::Engine {
    /// The disputes this node knows: the open ones (trusting a removal closes its dispute: the
    /// walk then applies it), and every side recorded whose removal is still held, each with the
    /// side taken here; at most `max` open ones are listed: (disputes, those left out). Reads a
    /// copy of the timeline (each candidate's trust is switched on and back).
    pub fn disputes(&self, max: usize) -> (Vec<DisputeInfo>, usize) {
        let mut out: BTreeMap<(WriteId, Holder), DisputeInfo> = BTreeMap::new();
        let mut tl: osis_perm::Timeline = (**self.core.timelines()).clone();
        let open = tl.disputes();
        let left = open.len().saturating_sub(max);
        for op in open.into_iter().take(max) {
            let Some((author, holder, target)) = tl.grant_op(&op) else { continue };
            out.insert((op, holder), DisputeInfo { commit: op.0, op: op.1, holder, target, author, side: self.core.sides.get(op, holder) });
        }
        for ((op, holder), side) in self.core.sides.map.iter() {
            if out.contains_key(&(*op, *holder)) {
                continue;
            }
            if let Some((author, h, target)) = tl.grant_op(op).filter(|x| x.1 == *holder) {
                out.insert((*op, *holder), DisputeInfo { commit: op.0, op: op.1, holder: h, target, author, side: *side });
            }
        }
        (out.into_values().collect(), left)
    }

    /// Takes a side in the dispute over grant write `op` of `commit` lowering `holder`: trust
    /// it (the author's side) or not (the walk's). Stays until chosen again or R is forgotten.
    /// One input move (`choose_in`): the transaction leaves the node reading the side chosen.
    /// `UnknownCommit` when no held grant write is that.
    pub fn choose(&mut self, commit: CommitId, op: u32, holder: Holder, trust: bool) -> Result<()> {
        let w = self.dispute_op(commit, op, holder)?;
        self.run(|tx| choose_in(tx, w, holder, trust))
    }

    /// `f` of this node's state with a side taken as `choose` takes it, all of it undone after:
    /// a trial switch, reading another side's state (notes/forks-principle.md piece 5). Invariant:
    /// nothing of the trial stays (the transaction rolls back, and what `apply::take_in` took
    /// from the waits and the held set's queues is put back), so a trial changes no reading.
    #[cfg_attr(not(test), expect(dead_code, reason = "fork piece 5 reads other sides' heads through it"))]
    pub(crate) fn trial_side<T>(&mut self, commit: CommitId, op: u32, holder: Holder, trust: bool, f: impl FnOnce(&mut Tx<'_>) -> T) -> Result<T> {
        let w = self.dispute_op(commit, op, holder)?;
        let waits = self.core.waits.clone();
        let queues = self.core.ix.held.queues();
        let mut out = None;
        let r = self.run(|tx| {
            choose_in(tx, w, holder, trust)?;
            out = Some(f(tx));
            // rolled back
            Err::<(), _>(Error::Misuse("trial"))
        });
        self.core.waits = waits;
        self.core.ix.held.requeue(queues);
        match (out, r) {
            (Some(v), _) => Ok(v),
            (None, Err(e)) => Err(e),
            (None, Ok(())) => Err(Error::Misuse("trial")),
        }
    }

    /// Grant write `op` of `commit`, if it lowers `holder`.
    fn dispute_op(&self, commit: CommitId, op: u32, holder: Holder) -> Result<WriteId> {
        let w = WriteId(commit, op);
        match self.core.timelines().grant_op(&w) {
            Some((_, h, _)) if h == holder => Ok(w),
            _ => Err(Error::UnknownCommit(commit)),
        }
    }
    /// Takes a side, `trust` or not, in the dispute listed `n`th (wrapping), as a user choosing
    /// it would (engine tests switching at random); false where none is listed.
    #[cfg(test)]
    pub(crate) fn choose_listed(&mut self, n: u64, trust: bool) -> bool {
        let (ds, _) = self.disputes(usize::MAX);
        let Some(d) = (!ds.is_empty()).then(|| &ds[(n % ds.len() as u64) as usize]) else { return false };
        self.choose(d.commit, d.op, d.holder, trust).unwrap_or_else(|e| panic!("choose: {e:?}"));
        true
    }
    /// Takes the side trusting lowering `c` (engine tests switching sides of a fight): the walk's
    /// side first in every dispute listed, then trust in the dispute over `c` if one is listed
    /// (none: the walk applies `c` with nothing trusted).
    #[cfg(test)]
    pub(crate) fn side_with(&mut self, c: CommitId) {
        let (ds, _) = self.disputes(usize::MAX);
        if !ds.iter().any(|d| d.commit == c) {
            for d in &ds {
                self.choose(d.commit, d.op, d.holder, false).unwrap_or_else(|e| panic!("choose: {e:?}"));
            }
        }
        if let Some((op, holder)) = self.dispute_of(c) {
            self.choose(c, op, holder, true).unwrap_or_else(|e| panic!("choose: {e:?}"));
        }
    }
    /// The grant write and holder of the dispute listed over commit `c`.
    #[cfg(test)]
    pub(crate) fn dispute_of(&self, c: CommitId) -> Option<(u32, Holder)> {
        self.disputes(usize::MAX).0.into_iter().find(|d| d.commit == c).map(|d| (d.op, d.holder))
    }
    /// The side recorded in the dispute listed over commit `c`.
    #[cfg(test)]
    pub(crate) fn side_of(&self, c: CommitId) -> Option<Side> {
        self.disputes(usize::MAX).0.into_iter().find(|d| d.commit == c).and_then(|d| d.side)
    }
    /// Takes a side, `trust` or not, in every dispute listed.
    #[cfg(test)]
    pub(crate) fn choose_every(&mut self, trust: bool) {
        let (ds, _) = self.disputes(usize::MAX);
        for d in ds {
            self.choose(d.commit, d.op, d.holder, trust).unwrap_or_else(|e| panic!("choose: {e:?}"));
        }
    }
    /// Takes the walk's side in every dispute held where this node trusts the author, as a user
    /// choosing it would (engine tests settling under the walk). How many sides changed.
    #[cfg(test)]
    pub(crate) fn take_walk_sides(&mut self) -> usize {
        let (ds, _) = self.disputes(usize::MAX);
        let trusted: Vec<DisputeInfo> = ds.into_iter().filter(|d| d.side.is_some_and(|s| s.trust)).collect();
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
    use osis_base::{Role, Tid};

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
    // before H's: it records nothing, the dispute told with no side, and reads the walk's side.
    // As roles-model `a_remover_sides_with_its_own_removal`.
    #[test]
    fn a_remover_sides_with_its_own_counter_removal() {
        let (mut lp, g, tids) = removed_h();
        assert!(!lp.peers[1].engine.roster(&g).contains_key(&tids[1]), "H removed at H");
        lp.advance(1_000);
        // the writer's check refuses a removed admin's lowering: written past it
        let mut m = crate::Mutation::new();
        lp.peers[1].engine.run(|tx| crate::flows::grants::removal(tx, &mut m, g, tids[2])).unwrap();
        m.frontier(osis_perm::Frontier::new(Vec::<osis_base::CommitId>::new()));
        m.unchecked();
        lp.peers[1].engine.core.skip_writer_rules = true;
        lp.peers[1].commit(m).unwrap().unwrap();
        lp.peers[1].engine.core.skip_writer_rules = false;
        let e = &mut lp.peers[1].engine;
        let r = e.roster(&g);
        assert!(r.contains_key(&tids[1]) && !r.contains_key(&tids[2]), "H sides with its own removal: {r:?}");
        let (ds, _) = e.disputes(64);
        assert!(ds.iter().any(|d| d.author == tids[1] && d.side.is_some_and(|s| s.trust)), "{ds:?}");
        lp.sync_all().unwrap();
        let r = lp.peers[0].engine.roster(&g);
        assert!(!r.contains_key(&tids[1]) && r.contains_key(&tids[2]), "peer 0: the walk's side: {r:?}");
        let (ds, _) = lp.peers[0].engine.disputes(64);
        assert!(ds.iter().any(|d| d.author == tids[1] && d.side.is_none()), "no order, no side: {ds:?}");
    }

    // spec/validity.md §4 What gives: what a node keeps is the least set closed under
    // what its kept grant writes are read through. A session writer can reset an entry of its own
    // it has yet to write, so two of its role commits can each read through the other's entry
    // (stood in for here by their index rows). Kept while one is the contested write of a
    // dispute, neither keeps the other once that ends. Fails where a commit gives while a reader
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
            lp.peers[1].engine.core.skip_writer_rules = true;
            cs.push(lp.peers[1].commit(m).unwrap().unwrap());
            lp.peers[1].engine.core.skip_writer_rules = false;
        }
        lp.sync_all().unwrap();
        let [a, b] = cs[..] else { panic!("two grants: {cs:?}") };
        let e = &mut lp.peers[0].engine;
        assert!(!e.gives(&a) && !e.gives(&b), "neither applies at peer 0");
        let w = osis_perm::WriteId(a, 0);
        e.run(|tx| {
            for (y, x) in [(a, b), (b, a)] {
                tx.core.ix.reads_from.insert(y, x);
                tx.core.ix.read_by.insert(x, y);
            }
            tx.core.sides.set(w, osis_base::Holder::Thing(tids[1]), None);
            tx.core.judge_gives([a]);
            Ok(())
        })
        .unwrap();
        assert!(e.gives(&a) && e.gives(&b), "a told, b read through by a");
        e.run(|tx| {
            tx.core.sides.map.remove(&(w, osis_base::Holder::Thing(tids[1])));
            tx.core.judge_gives([a]);
            Ok(())
        })
        .unwrap();
        assert!(!e.gives(&a) && !e.gives(&b), "nothing outside the pair gives");
        e.run(|tx| {
            for (y, x) in [(a, b), (b, a)] {
                tx.core.ix.reads_from.remove(&y, &x);
                tx.core.ix.read_by.remove(&x, &y);
            }
            Ok(())
        })
        .unwrap();
    }

    // spec/validity.md §5.4 Fork lowerings: a part signed with no authority applies in no pass,
    // so it joins no fight. H and X read g, then administer it. H removes X (L); X, not having
    // seen L, removes H later (R). Peer 0 holds R first, then L: R is recorded and fights L.
    // H then signs a removal of X stamped while it only read g, its list empty: a lowering
    // ordered before R of a hop R rests on, applied by no pass. Peer 0 defeats L alone. Fails
    // where every held lowering that cannot stand beside a fight joins it.
    #[test]
    fn junk_signed_with_no_authority_joins_no_fight() {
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
        lp.peers[1].engine.core.skip_writer_rules = true;
        let junk = lp.peers[1].commit(m).unwrap().unwrap();
        lp.peers[1].engine.core.skip_writer_rules = false;
        let pk = lp.peers[1].engine.package(&junk).unwrap().unwrap();
        lp.deliver(0, &pk).unwrap();
        let e = &mut lp.peers[0].engine;
        assert!(e.core.ix.commits.contains_key(&junk) && !e.gives(&junk), "the junk is held and applies in no pass");
        assert!(e.disputes(64).0.iter().any(|d| d.author == tids[2] && d.side.is_some_and(|s| s.trust)), "R is recorded");
        let defeated: std::collections::BTreeSet<osis_base::CommitId> = e.core.ix.defeated.iter().copied().collect();
        assert_eq!(defeated, l.iter().copied().collect(), "L alone is defeated");
    }
}
