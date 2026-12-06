//! This node's sides in admin disputes (spec/permissions.md §5.4; notes/forks-design.md),
//! durable in one local record (`records::SIDES`), given to the walk, which filters out what
//! they say does not exist (`osis_perm::Timeline::set_sides`). With the `osis` API the one home
//! of dispute types outside osis-perm (the coherence rule; tools/policy.py).
//!
//! Every dispute gets a side as soon as it is one (Sides): with R where this node made it (its
//! own) or where R is marked held first, else against. A held-first mark is set when an update
//! brings another party's seed of a lowering the reading before applied (other than as a
//! may-grant grant), whether or not it is a dispute yet. A side stays until chosen otherwise or
//! until R is forgotten (`forget_commit`: a side's owner is R) or, R let go and kept as evidence
//! (`keep_evidence`), until R's thing is released (`released`). Nothing outside this module keeps
//! a commit for a fork's sake.

use crate::engine::journal::{JMap, Journaled};
use crate::engine::{records, Core, Tx};
use crate::error::{Error, Result};
use crate::events::{Event, Origin};
use osis_base::{CommitId, Holder, Tid, Value};
use crate::engine::index::Rec;
use osis_perm::WriteId;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) mod names;

/// The side taken in one dispute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Side {
    /// With R (the author's removal): what R contests does not exist; else R does not.
    pub with: bool,
    /// Taken by `Engine::choose`, not by default.
    pub chosen: bool,
}

/// A dispute as the engine reports it (`Engine::disputes`, `Event::DisputeDetected`):
/// `author`'s grant write `op` of `commit`, lowering `holder` on `target`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisputeInfo {
    pub commit: CommitId,
    pub op: u32,
    /// A thing, or a key (a dispute over a key's grant, spec/permissions.md §2 Key grants).
    pub holder: Holder,
    pub target: Tid,
    pub author: Tid,
    /// The side recorded here (none only while detection is off: `Core::detect`).
    pub side: Option<Side>,
}

/// What is recorded of a lowering (R, holder).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rec2 {
    /// Held first: the side it gets once it is a dispute is with it.
    First,
    Side(Side),
}

/// What is recorded of (R, holder), with R's author and target, so a side lists while R is held
/// only as evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    rec: Rec2,
    author: Tid,
    target: Tid,
}

/// The sides and held-first marks per lowering (R, holder), the sided lowerings kept as evidence
/// (`evidence`), and the filtered role commits this node no longer holds with the marks their
/// rotations wrote (`gone`), journaled (`Engine::run` persists them when the transaction changed
/// any).
#[derive(Clone, Default)]
pub struct Sides {
    map: JMap<(WriteId, Holder), Entry>,
    /// The sided R this node let go, its commit and blobs kept in `records::EVIDENCE` rows
    /// (spec/permissions.md §5.4 What a node keeps): listed and offered as held R is, taken in
    /// again when a side is chosen.
    evidence: JMap<CommitId, ()>,
    /// Filtered while the sides stand, then forgotten (spec/permissions.md §5.4 Filter: a filtered
    /// commit counts while its side stands, held or not): what names one, or a mark it alone
    /// wrote, stays out. Only role commits are kept here: nothing names another commit.
    gone: JMap<CommitId, Vec<names::Mark>>,
    /// `gone` changed in an unindexing: the walk takes the sides at the next update (`settle`).
    due: bool,
}

impl Sides {
    pub(crate) fn decode(bytes: &[u8]) -> Result<Sides> {
        let bad = || Error::Corrupt("sides");
        let Some(Value::List(top)) = Value::from_bytes(bytes) else { return Err(bad()) };
        let [Value::List(items), Value::List(gone_items), Value::List(ev_items)] = top.as_slice() else { return Err(bad()) };
        let mut map = JMap::default();
        for it in items {
            let Value::List(f) = it else { return Err(bad()) };
            match f.as_slice() {
                [Value::Bytes(c), Value::Int(op), holder @ Value::Bytes(_), Value::Int(flags), Value::Bytes(a), Value::Bytes(t)] => {
                    let commit = CommitId(c.as_slice().try_into().map_err(|_| bad())?);
                    let op = u32::try_from(*op).map_err(|_| bad())?;
                    let holder = <Holder as Rec>::from(holder).ok_or_else(bad)?;
                    let tid = |b: &Vec<u8>| Ok::<Tid, Error>(Tid::from_bytes(b.as_slice().try_into().map_err(|_| bad())?));
                    let rec = if flags & 4 == 4 { Rec2::First } else { Rec2::Side(Side { with: flags & 1 == 1, chosen: flags & 2 == 2 }) };
                    map.insert((WriteId(commit, op), holder), Entry { rec, author: tid(a)?, target: tid(t)? });
                }
                _ => return Err(bad()),
            }
        }
        map.commit();
        let mut gone = JMap::default();
        for it in gone_items {
            let Value::List(f) = it else { return Err(bad()) };
            let [Value::Bytes(c), Value::List(ms)] = f.as_slice() else { return Err(bad()) };
            let c = CommitId(c.as_slice().try_into().map_err(|_| bad())?);
            let ms = ms.iter().map(|m| names::mark_from(m).ok_or_else(bad)).collect::<Result<Vec<_>>>()?;
            gone.insert(c, ms);
        }
        gone.commit();
        let mut evidence = JMap::default();
        for it in ev_items {
            let Value::Bytes(c) = it else { return Err(bad()) };
            evidence.insert(CommitId(c.as_slice().try_into().map_err(|_| bad())?), ());
        }
        evidence.commit();
        Ok(Sides { map, evidence, gone, due: false })
    }

    fn encode(&self) -> Vec<u8> {
        let flags = |r: &Rec2| match r {
            Rec2::First => 4,
            Rec2::Side(s) => i64::from(s.with) | i64::from(s.chosen) << 1,
        };
        let items: Vec<Value> = self.map.iter().map(|((w, m), e)| Value::List(vec![Value::Bytes(w.0 .0.to_vec()), Value::Int(i64::from(w.1)), m.to(), Value::Int(flags(&e.rec)), Value::Bytes(e.author.as_bytes().to_vec()), Value::Bytes(e.target.as_bytes().to_vec())])).collect();
        let ev: Vec<Value> = self.evidence.keys_held().map(|c| Value::Bytes(c.0.to_vec())).collect();
        let gone: Vec<Value> = self.gone.iter().map(|(c, ms)| Value::List(vec![Value::Bytes(c.0.to_vec()), Value::List(ms.iter().map(|m| names::mark_to(*m)).collect())])).collect();
        Value::List(vec![Value::List(items), Value::List(gone), Value::List(ev)]).to_bytes()
    }

    /// The sides as the walk takes them.
    pub(crate) fn walk_sides(&self) -> osis_perm::paths::Sides {
        let mut out = osis_perm::paths::Sides::default();
        for ((w, _), e) in self.map.iter() {
            match e.rec {
                Rec2::Side(Side { with: true, .. }) => out.with.insert(*w),
                Rec2::Side(Side { with: false, .. }) => out.against.insert(*w),
                Rec2::First => false,
            };
        }
        out.gone = self.gone.keys_held().copied().collect();
        out
    }

    /// The marks gone commit `c`'s rotation wrote (`None`: not gone).
    pub(crate) fn gone_marks(&self, c: &CommitId) -> Option<&[names::Mark]> {
        self.gone.get(c).map(Vec::as_slice)
    }

    /// The side recorded in dispute (R, holder).
    pub(crate) fn get(&self, op: WriteId, holder: Holder) -> Option<Side> {
        match self.map.get(&(op, holder)).map(|e| e.rec) {
            Some(Rec2::Side(s)) => Some(s),
            _ => None,
        }
    }

    fn first(&self, op: WriteId, holder: Holder) -> bool {
        self.map.get(&(op, holder)).is_some_and(|e| e.rec == Rec2::First)
    }

    /// Whether commit `c` holds the R of a side recorded here.
    fn sided(&self, c: &CommitId) -> bool {
        self.of(c).iter().any(|k| self.get(k.0, k.1).is_some())
    }

    /// The keys recorded of commit `c`'s lowerings.
    fn of(&self, c: &CommitId) -> Vec<(WriteId, Holder)> {
        self.map.range(first_of(c)..).take_while(|(k, _)| k.0 .0 == *c).map(|(k, _)| *k).collect()
    }

    fn set(&mut self, op: WriteId, holder: Holder, author: Tid, target: Tid, side: Side) {
        self.map.insert((op, holder), Entry { rec: Rec2::Side(side), author, target });
    }

    /// The journals' lengths (`Core::rollback_to`).
    pub(crate) fn journaled(&self) -> usize {
        self.map.journaled() + self.evidence.journaled() + self.gone.journaled()
    }

    /// Whether the running transaction changed a side.
    fn changed(&self) -> bool {
        self.map.changed() || self.evidence.changed() || self.gone.changed()
    }

    fn is_empty(&self) -> bool {
        self.map.is_empty() && self.gone.keys_held().next().is_none()
    }
}

/// The least key of commit `c`'s disputes.
fn first_of(c: &CommitId) -> (WriteId, Holder) {
    (WriteId(*c, 0), Holder::Thing(Tid::from_bytes([0; osis_base::format::TID_LEN])))
}

impl Journaled for Sides {
    type Mark = [usize; 3];
    fn commit(&mut self) {
        self.map.commit();
        self.evidence.commit();
        self.gone.commit();
    }
    fn mark(&mut self) -> [usize; 3] {
        [self.map.mark(), self.evidence.mark(), self.gone.mark()]
    }
    fn rollback_to(&mut self, m: [usize; 3]) {
        self.map.rollback_to(m[0]);
        self.evidence.rollback_to(m[1]);
        self.gone.rollback_to(m[2]);
    }
    #[cfg(test)]
    fn contents(&self) -> String {
        format!("{}{}{}", self.map.contents(), self.evidence.contents(), self.gone.contents())
    }
}

/// Runs `f` on the walk with this node's held set beside it.
fn on_walk<T>(core: &mut Core, f: impl FnOnce(&mut osis_perm::Timeline, &Core) -> T) -> T {
    core.on_walk(|tl, h| f(tl.aside(), h))
}

/// After the timeline update that reported `c` (spec/permissions.md §5.4 Sides): marks the
/// lowerings held first, then gives every dispute a side (its own, held first, else against)
/// and reports each once (`Event::DisputeDetected`); recording one may open another, so it runs
/// until none is open.
pub(crate) fn after_update(core: &mut Core, c: &osis_perm::Changed) {
    if c.ops.is_empty() {
        return;
    }
    let cands = on_walk(core, |t, h| t.candidates(h));
    for op in cands {
        let Some((author, holder, target)) = core.timelines().grant_op(&op) else { continue };
        if !core.sides.map.contains_key(&(op, holder)) && held_first(core, c, op) {
            core.sides.map.insert((op, holder), Entry { rec: Rec2::First, author, target });
        }
    }
    for _ in 0..64 {
        let found = on_walk(core, |t, h| t.disputes(h));
        if found.is_empty() {
            break;
        }
        for op in found {
            let Some((author, holder, target)) = core.timelines().grant_op(&op) else { continue };
            // Invariant: only `apply::apply_local` (a commit this engine built) gives `Local`, and
            // it is kept in the commit's record, so a reopened node reads its own alike; a copy of
            // its commit reaching it from outside is another party's (Its own).
            let own = core.ix.commits.get(&op.0).is_some_and(|m| m.origin == Origin::Local);
            let with = own || core.sides.first(op, holder);
            core.sides.set(op, holder, author, target, Side { with, chosen: false });
            core.events.queue(Event::DisputeDetected { commit: op.0, op: op.1, holder, target, author, with });
        }
        feed(core);
    }
}

/// Held first (spec/permissions.md §5.4 Sides): the update `c` brought a commit of another party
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
    let seeds = on_walk(core, |t, _| t.seed_commits(&op));
    seeds.iter().any(|s| c.fresh.contains(s) && core.ix.commits.get(s).is_some_and(|m| m.origin == Origin::Remote))
}

/// After a rollback restored the sides: the walk's follow them (the stale flags the rollback
/// clears; validity flags are restored with the commits).
pub(crate) fn restored(core: &mut Core) {
    let sides = core.sides.walk_sides();
    core.on_walk(|tl, h| tl.change(|t| t.set_sides(h, sides)));
}

/// Gives the recorded sides to the walk; the things whose validity may have changed wait for
/// `rejudge_all` as after any timeline change.
fn feed(core: &mut Core) {
    let sides = core.sides.walk_sides();
    let changed = core.on_walk(|tl, h| tl.change(|t| t.set_sides(h, sides)));
    core.timelines_changed(changed);
}

/// Commit `c` is forgotten: unless kept as evidence (`keep`), the sides and marks recorded of its
/// lowerings go with it (a side's owner is its removal R; a node holding R again judges its side
/// as one that never held it),
/// and with a side the gone commits (`Sides::gone`: the filter is read again from what is held).
/// A filtered role commit stays out as gone, with the marks its rotation wrote. Runs before its
/// names leave (`names::unindex`).
pub(crate) fn forget_commit(core: &mut Core, c: &CommitId, role: bool) {
    if core.sides.evidence.contains_key(c) {
        return;
    }
    let gone = core.sides.of(c);
    let sided = gone.iter().any(|k| core.sides.get(k.0, k.1).is_some());
    for k in gone {
        core.sides.map.remove(&k);
    }
    if sided {
        core.sides.gone.retain(|_, _| false);
        core.sides.due = true;
    } else if role && core.filtered_raw().contains(c) {
        let marks = core.ix.names.get(c).into_iter().flatten().filter_map(|n| if let names::Name::Writes(m) = n { Some(*m) } else { None }).collect();
        core.sides.gone.insert(*c, marks);
        core.sides.due = true;
    }
}

/// After the walk took an update: the sides an unindexing changed (`forget_commit`).
pub(crate) fn settle(core: &mut Core) {
    if std::mem::take(&mut core.sides.due) {
        feed(core);
    }
}

/// Writes the record when the running transaction changed the sides; none once none is left.
pub(crate) fn persist(tx: &mut Tx<'_>) -> Result<()> {
    if !tx.core.sides.changed() {
        return Ok(());
    }
    if tx.core.sides.is_empty() {
        tx.txn.remove_local(records::SIDES, osis_store::Shred::No)?;
    } else {
        let bytes = tx.core.sides.encode();
        tx.txn.put_local(records::SIDES, &bytes, osis_store::Shred::No)?;
    }
    Ok(())
}

/// Reads the record at open and gives the walk its sides before anything is evaluated.
pub(crate) fn load(tx: &mut Tx<'_>) -> Result<()> {
    if let Some(b) = tx.txn.get_local(records::SIDES)? {
        tx.core.sides = Sides::decode(&b)?;
        let sides = tx.core.sides.walk_sides();
        if sides != osis_perm::paths::Sides::default() {
            tx.core.on_walk(|tl, h| tl.change(|t| t.set_sides(h, sides)));
        }
    }
    Ok(())
}

fn evidence_key(c: &CommitId) -> Vec<u8> {
    [records::EVIDENCE, &c.0[..]].concat()
}

/// Before held commit `c` is let go (`Engine::release_entry`): where it holds the R of a recorded
/// side, its commit and blobs are kept as evidence, and its sides stay (spec/permissions.md §5.4
/// What a node keeps). Nothing else keeps a commit that does not exist.
pub(crate) fn keep_evidence(e: &mut crate::engine::Engine, c: &CommitId) -> Result<()> {
    if !e.core.sides.sided(c) || e.core.sides.evidence.contains_key(c) {
        return Ok(());
    }
    let Some((pk, _)) = e.package_with_record(c)? else { return Ok(()) };
    let blobs: Vec<Value> = pk.blobs.iter().map(|(b, x)| Value::List(vec![Value::Bytes(b.0.to_vec()), Value::Bytes(x.clone())])).collect();
    let bytes = Value::List(vec![Value::Bytes(pk.bytes), Value::List(blobs)]).to_bytes();
    let c = *c;
    e.run(|tx| {
        tx.txn.put_local(&evidence_key(&c), &bytes, osis_store::Shred::No)?;
        tx.core.sides.evidence.insert(c, ());
        Ok(())
    })
}

/// Takes evidence `c` in again (`Engine::choose`); its row goes once it is held.
fn take_in_evidence(e: &mut crate::engine::Engine, c: &CommitId) -> Result<()> {
    let bad = || Error::Corrupt("evidence");
    let key = evidence_key(c);
    let Some(row) = e.read(|tx| Ok(tx.txn.get_local(&key)?.map(|r| r.to_vec())))? else { return Err(bad()) };
    let Some(Value::List(f)) = Value::from_bytes(&row) else { return Err(bad()) };
    let [Value::Bytes(bytes), Value::List(bl)] = f.as_slice() else { return Err(bad()) };
    let mut blobs = Vec::new();
    for b in bl {
        let Value::List(x) = b else { return Err(bad()) };
        let [Value::Bytes(id), Value::Bytes(data)] = x.as_slice() else { return Err(bad()) };
        blobs.push((osis_base::BlobId(id.as_slice().try_into().map_err(|_| bad())?), data.clone()));
    }
    e.ingest(bytes, blobs)?;
    if e.core.ix.commits.contains_key(c) {
        let c = *c;
        e.run(|tx| {
            tx.txn.remove_local(&evidence_key(&c), osis_store::Shred::No)?;
            tx.core.sides.evidence.remove(&c);
            Ok(())
        })?;
    }
    Ok(())
}

/// Things `ts` are released: the sides whose R is kept only as evidence and whose target is one
/// of them go, with the evidence (spec/permissions.md §5.4 Sides: the record goes with R's thing).
pub(crate) fn released(tx: &mut Tx<'_>, ts: &BTreeSet<Tid>) -> Result<()> {
    let ev: Vec<CommitId> = tx.core.sides.evidence.keys_held().copied().collect();
    for c in ev {
        let keys = tx.core.sides.of(&c);
        let gone: Vec<(WriteId, Holder)> = keys.iter().filter(|k| tx.core.sides.map.get(*k).is_some_and(|e| ts.contains(&e.target))).copied().collect();
        if gone.is_empty() {
            continue;
        }
        for k in &gone {
            tx.core.sides.map.remove(k);
        }
        if !tx.core.sides.sided(&c) {
            for k in tx.core.sides.of(&c) {
                tx.core.sides.map.remove(&k);
            }
            tx.core.sides.evidence.remove(&c);
            tx.txn.remove_local(&evidence_key(&c), osis_store::Shred::No)?;
        }
        tx.core.sides.gone.retain(|_, _| false);
        tx.core.sides.due = true;
    }
    Ok(())
}

impl crate::engine::Engine {
    /// The disputes this node knows: every side recorded (its R held or kept as evidence), and
    /// those with none (only while detection is off), at most `max` of them listed: (disputes, those
    /// left out). Reads a copy of the walk.
    pub fn disputes(&self, max: usize) -> (Vec<DisputeInfo>, usize) {
        let mut out: BTreeMap<(WriteId, Holder), DisputeInfo> = BTreeMap::new();
        let mut tl: osis_perm::Timeline = (**self.core.timelines()).clone();
        let open = tl.disputes(&self.core);
        let left = open.len().saturating_sub(max);
        for op in open.into_iter().take(max) {
            let Some((author, holder, target)) = tl.grant_op(&op) else { continue };
            out.insert((op, holder), DisputeInfo { commit: op.0, op: op.1, holder, target, author, side: None });
        }
        for ((op, holder), e) in self.core.sides.map.iter() {
            let Rec2::Side(side) = e.rec else { continue };
            out.insert((*op, *holder), DisputeInfo { commit: op.0, op: op.1, holder: *holder, target: e.target, author: e.author, side: Some(side) });
        }
        (out.into_values().collect(), left)
    }

    /// Takes a side in the dispute over grant write `op` of `commit` lowering `holder`: with it
    /// (the author's side) or against. Stays until chosen again or R is forgotten; the held-first
    /// marks of the lowerings whose seeds take R or that R's seeds take go (the choice answers
    /// their fight). What the side makes newly exist is fetched like anything newly valid: the
    /// units this node holds of the disputed thing's reach (`Held::reach`: a side changes
    /// nothing outside it) are pulled anew; R kept as evidence is taken in again first.
    /// `UnknownCommit` when no held or recorded grant write is that.
    pub fn choose(&mut self, commit: CommitId, op: u32, holder: Holder, with: bool) -> Result<()> {
        let w = WriteId(commit, op);
        if self.core.sides.evidence.contains_key(&commit) && !self.core.ix.commits.contains_key(&commit) {
            take_in_evidence(self, &commit)?;
        }
        let held = self.core.ix.held.held_commit(&commit).and_then(|c| c.ops.get(op as usize).filter(|o| o.holder == holder).map(|o| (c.signer, o.target)));
        let Some((author, target)) = held.or_else(|| self.core.sides.map.get(&(w, holder)).map(|e| (e.author, e.target))) else {
            return Err(Error::UnknownCommit(commit));
        };
        self.run(|tx| {
            let marks: Vec<(WriteId, Holder)> = tx.core.sides.map.iter().filter(|(_, e)| e.rec == Rec2::First).map(|(k, _)| *k).collect();
            if !marks.is_empty() {
                let mine = on_walk(tx.core, |t, _| t.seed_commits(&w));
                for (l, h) in marks {
                    let theirs = on_walk(tx.core, |t, _| t.seed_commits(&l));
                    if mine.contains(&l.0) || theirs.contains(&commit) {
                        tx.core.sides.map.remove(&(l, h));
                    }
                }
            }
            tx.core.sides.set(w, holder, author, target, Side { with, chosen: true });
            // the filter is read again from what is held: what is gone stays out no longer
            tx.core.sides.gone.retain(|_, _| false);
            feed(tx.core);
            crate::apply::atomic::rejudged(tx, true)?;
            for t in tx.core.ix.held.reach(&std::iter::once(target).collect::<BTreeSet<_>>()) {
                crate::flows::pull_anew(tx, &t)?;
            }
            Ok(())
        })
    }

    /// Takes the side against every lowering this node sides with, as a user choosing it would
    /// (engine tests settling under the plain walk). How many sides changed.
    #[cfg(test)]
    pub(crate) fn take_walk_sides(&mut self) -> usize {
        let (ds, _) = self.disputes(usize::MAX);
        let with: Vec<DisputeInfo> = ds.into_iter().filter(|d| d.side.is_some_and(|s| s.with)).collect();
        for d in &with {
            self.choose(d.commit, d.op, d.holder, false).unwrap_or_else(|e| panic!("choose: {e:?}"));
        }
        with.len()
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

    // spec/permissions.md §5.4 Sides (Its own; Otherwise against): H, holding X's removal of it,
    // writes its counter-removal of X, its list leaving X's removal out (The list). H sides with
    // its own lowering, so X's removal, which it contests, does not exist there and H stands.
    // Peer 0 held X's removal before H's, which applies nowhere there: it sides against H's.
    // As roles-model `a_remover_sides_with_its_own_removal`.
    #[test]
    fn a_remover_sides_with_its_own_counter_removal_spec_permissions_5_1() {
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
        assert!(ds.iter().any(|d| d.author == tids[1] && d.side.is_some_and(|s| s.with)), "{ds:?}");
        lp.sync_all().unwrap();
        let r = lp.peers[0].engine.roster(&g);
        assert!(!r.contains_key(&tids[1]) && r.contains_key(&tids[2]), "peer 0: the walk's side: {r:?}");
        let (ds, _) = lp.peers[0].engine.disputes(64);
        assert!(ds.iter().any(|d| d.author == tids[1] && d.side.is_some_and(|s| !s.with && !s.chosen)), "no order: against: {ds:?}");
    }

    // spec/permissions.md §5.4 What a node keeps: what a node keeps is the least set closed under
    // what its kept grant writes are read through. A session writer can reset an entry of its own
    // it has yet to write, so two of its role commits can each read through the other's entry
    // (stood in for here by their index rows). Both marked as giving, neither keeps the other
    // once judged. Fails where a commit gives while a reader gives, judged one at a time.
    #[test]
    fn reads_naming_each_other_keep_nothing_of_themselves_spec_permissions_5_1() {
        let (mut lp, g, _) = removed_h();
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
        e.run(|tx| {
            for (y, x) in [(a, b), (b, a)] {
                tx.core.ix.reads_from.insert(y, x);
                tx.core.ix.read_by.insert(x, y);
                tx.core.ix.commits.update(&y, |m| m.set_grants_give(true));
            }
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

    /// Peer `from` sends peer `to` commits `ids`, as units carry them.
    fn send(lp: &mut LocalPeer, from: usize, to: usize, ids: &std::collections::BTreeSet<osis_base::CommitId>) {
        for id in ids {
            let synced = lp.synced(to).unwrap();
            let Some(parts) = lp.peers[from].engine.sent_parts(id, &synced).unwrap() else { continue };
            let pk = lp.peers[from].engine.package_of_parts(id, &parts).unwrap().unwrap();
            lp.deliver(to, &pk).unwrap();
        }
    }

    // spec/permissions.md §5.4 Filter (a mark goes only with every commit writing it): admins H
    // (peer 1) and X (peer 2) of g, its read epoch x0 random, remove each other unseen. Peer 0
    // holds X's removal first: it sides against H's. H then writes x0's keyset again (public, so
    // anyone can), carrying its removal: that commit does not exist at peer 0, but x0 stays,
    // its own rotation commit existing, and with it X's removal, whose keyset lists x0. Fails
    // where one filtered commit writing a mark takes out what names it.
    #[test]
    fn a_filtered_rewrite_of_an_honest_epoch_takes_nothing_with_it_spec_permissions_5_4() {
        let mut lp = synced(3);
        let tids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
        let g = target_thing(&mut lp, 0);
        for i in [1, 2] {
            lp.peers[0].engine.grant(&g, &tids[i], &grant(Role::Admin)).unwrap();
        }
        crate::rotation::tests::rotate_random(&mut lp, 0, g, &[Role::Read].into());
        lp.sync_all().unwrap();
        let x0 = lp.peers[0].engine.get_typed(&g, &osis_schema::core_types::KEYS).unwrap().unwrap().read.unwrap();
        lp.advance(1_000);
        let ids = |lp: &LocalPeer, i: usize| lp.commit_ids(i);
        lp.peers[2].clock.advance(5_000);
        let before = ids(&lp, 2);
        lp.peers[2].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
        let w: std::collections::BTreeSet<_> = ids(&lp, 2).difference(&before).copied().collect();
        let before = ids(&lp, 1);
        lp.peers[1].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
        let r: std::collections::BTreeSet<_> = ids(&lp, 1).difference(&before).copied().collect();
        send(&mut lp, 2, 0, &w);
        send(&mut lp, 1, 0, &r);
        let stands = |lp: &LocalPeer| {
            let roster = lp.peers[0].engine.roster(&g);
            (roster.contains_key(&tids[1]), roster.contains_key(&tids[2]))
        };
        assert_eq!(stands(&lp), (false, true), "X's side at peer 0");
        let mut forged = x0.clone();
        forged.lowerings = r.clone();
        let mut m = crate::Mutation::new();
        m.op(g, &osis_schema::core_types::KEYS, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Field(osis_keys::aspects::keyset_field(Role::Read))], op: osis_crdt::Op::Replace(osis_schema::Codec::to_value(&Some(forged))) }).unwrap();
        m.unchecked();
        lp.peers[1].engine.core.skip_writer_rules = true;
        let z = lp.peers[1].commit(m).unwrap().unwrap();
        lp.peers[1].engine.core.skip_writer_rules = false;
        send(&mut lp, 1, 0, &[z].into());
        assert!(lp.peers[0].engine.core.ix.names.get(&z).is_some_and(|n| n.contains(&super::names::Name::Writes(super::names::Mark::Epoch(g, osis_keys::aspects::from_schema(&x0.epoch).unwrap())))), "the re-write is held, writing x0");
        assert_eq!(stands(&lp), (false, true), "X's removal still exists");
    }
}
