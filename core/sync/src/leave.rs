//! Leaving the sync set and releasing what left the node closure (spec/sync-set.md §3), and the
//! units this node syncs.
//!
//! `leave` alone follows the engine's sync set (per unit, `Engine::sync_held`) and writes what
//! this node syncs into the store (`Store::set_holdings`): the sync set, and each unit that
//! left it while it waits to stop. Every other module follows that (crate::set), so a waiting
//! unit stays open, served, logged into, judged and counted as before until it stops.
//!
//! The rule, read or kept in a blind store alike, whatever made S leave: S that left waits for a pass of
//! it over the sources connected then, begun after it left (every source but those full or
//! refusing caught up from a Pull sent after: `Status::heard_since`; no recorded peer and no
//! clock is waited for), unless it has no source (no absent peer is waited for, but an own
//! self-removal with a body under S keeps S until sync is done waiting for it; what
//! made it leave may be undone by what that pass brings, such as a rotation's thing list arriving
//! after the rotation), then judges again: the node's keys must still let it hold S as it did
//! (`Engine::sync_holder`), else it stops at once (its secrets lost, a removal). Then it stops:
//! its thing is released (if read and still out of the node closure) and its store shredded. Synced again before then, it is kept as it was.
//!
//! A thing that left the node closure (`Engine::left_closure`) is released the same way: once
//! each unit that carried it when it left has had such a pass begun after, or has no
//! source; one that left the local part, at once. Its writes held nowhere else go with it.
//!
//! One derived value (`out`): the units out of the sync set that this node syncs or holds rows
//! of, one `Effects` key each. The first settle wants every one stored (a start, or a restart of
//! the modules: the store is the truth, what it syncs durable with its rows, so a stop a crash
//! cut is judged again), later ones each S the sync set loses. S has left only with an entry
//! (as synced, else as its keys hold it); rows of a unit it only deposits to (no key of it held)
//! never leave. This module keeps nothing durable of its own.

use osis_engine::sync::Holding;
use crate::types::FromEngine;
use crate::types::Unit;
use crate::types::Result;
use osis_base::memo::{Effects, Feed, Stamped};
use osis_base::Tid;
use std::collections::{BTreeMap, BTreeSet};

/// What leave reads and does (the product's is `Live`; a test's a table).
pub trait Ground {
    /// The units that entered the engine's sync set since `f`'s last read (its first: every
    /// one; `Engine::sync_held_added`; a superset is fine).
    fn held_added(&mut self, f: &mut Option<Feed<Unit>>) -> Result<Vec<Unit>>;
    /// S's entry of the engine's sync set (`Engine::sync_held`), read per unit.
    fn sync_held(&mut self, s: &Unit) -> Result<Option<Holding>>;
    /// S's entry in the units this node syncs (`Store::synced`).
    fn synced(&mut self, s: &Unit) -> Option<Holding>;
    /// Sets it (`Store::set_holdings`; `None`: not synced).
    fn set_synced(&mut self, s: &Unit, now: Option<Holding>) -> Result<()>;
    /// The units whose store holds rows (`Store::held_ids`) or that are listed synced.
    fn stored(&mut self) -> Result<BTreeSet<Unit>>;
    /// S's thing and how this node's keys let it hold S, whatever lists it (`Engine::sync_holder`).
    fn holder(&mut self, s: &Unit) -> Result<Option<Holding>>;
    /// Whether an own self-removal sync waits on has a body under S
    /// (`Engine::removal_waits_under`): S stops only once none does.
    fn removal_waits(&mut self, s: &Unit) -> Result<bool>;
    /// Whether S has a source now (`Status::sourced`): a pass with none ends at once.
    fn sourced(&mut self, s: &Unit) -> bool;
    /// Shreds S's rows (`Store::shred`), the engine's notes of S's copies first (`Engine::shredding`).
    fn shred(&mut self, s: &Unit) -> Result<()>;
    /// The pass place now (`Engine::pass_place`): when S left, in the order passes begin.
    fn pass_seq(&mut self) -> u64;
    /// A pass of S over the sources connected then, begun after pass place `since`, ended
    /// (`Status::heard_since`, spec/sync-set.md §3 Release).
    fn passed(&mut self, s: &Unit, since: u64) -> bool;
    /// The things that left the node closure and are not released yet, each with the sync units
    /// that held it when it left (`Engine::left_closure`), a stamped read.
    fn left(&mut self) -> Result<BTreeMap<Tid, BTreeSet<Unit>>>;
    /// The units this node syncs for sync unit `u` (`Engine::thing_sync`, read or unread).
    /// Releases `ts` (`Engine::released`: those still outside the node closure), then unlogs this
    /// node's own entries of the commits that went whole, under every unit naming their
    /// blobs: no judgement reaches a commit no longer held. O(the blobs of what went).
    fn release(&mut self, ts: &BTreeSet<Tid>) -> Result<()>;
}

/// A leaving S: its entry when it left, and the pass it waits for.
#[derive(Clone, Debug, PartialEq)]
struct Left {
    held: Holding,
    /// The pass place the pass of S must begin after.
    since: u64,
}

/// A unit out of the sync set: its judgement.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Wait {
    /// Nothing left: S is not this node's to leave (rows of another thing it deposits to, no entry
    /// and no holder), or this node has joined no account yet (pairing: its
    /// sync set is empty for want of one, not because anything left).
    #[default]
    Not,
    /// It left and waits for a pass begun after it left.
    Waiting,
    /// A pass of S since it left, or none with no source: it stops.
    Done,
    /// After that pass, this node's keys no longer hold S as they did: it stops at once.
    Lost,
}

#[derive(Clone)]
pub struct Leave {
    /// Per unit of the engine's sync set, its entry; one that leaves is followed no more.
    set: Effects<Unit, Option<Holding>>,
    set_feed: Option<Feed<Unit>>,
    /// The first settle is done: it wants every unit the store holds rows of or syncs, as a
    /// feed's first read lists everything; later ones, each unit that leaves the sync set.
    started: bool,
    /// Per unit out of the sync set that this node syncs or holds rows of, its judgement.
    out: Effects<Unit, Wait>,
    /// Per leaving S, its entry when it left and the pass place it waits for a pass begun
    /// after (`Engine::pass_place`): status runs it (`passes_wanted`), which the wait
    /// reads. Stamped: status follows it whole.
    leaving: Stamped<Unit, Left>,
    /// Per thing that left the node closure and waits to be released: the pass place it left
    /// at and the units that carried it then, each waiting for a pass begun after
    /// (status runs it, `passes_wanted`). Stamped: status follows it whole.
    releasing: Stamped<Tid, (u64, Vec<Unit>)>,
    /// Judgements of a unit out of the sync set made (tests: what a change costs).
    judged: u64,
}

impl Default for Leave {
    fn default() -> Leave {
        Leave { set: Effects::new("leave: sync set"), set_feed: None, started: false, out: Effects::new("leave: out of the sync set"), leaving: Stamped::default(), releasing: Stamped::default(), judged: 0 }
    }
}

impl std::fmt::Debug for Leave {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Leave").field("leaving", &self.leaving.iter().collect::<Vec<_>>()).finish_non_exhaustive()
    }
}

impl Leave {
    /// Follows the sync set into what this node syncs, and stops each unit that left it once
    /// a pass after it left ended, or at once with no source (spec/sync-set.md §3).
    /// Whether it acted.
    pub fn settle(&mut self, g: &mut impl Ground) -> Result<bool> {
        let mut acted = false;
        for s in g.held_added(&mut self.set_feed)? {
            self.set.want(s);
        }
        for s in self.set.due() {
            let Some((was, now)) = self.set.try_settle(&s, || g.sync_held(&s))? else { continue };
            match now {
                Some(h) => {
                    // synced again before it stopped: kept as it was
                    self.out.unwant(&s);
                    self.leaving.remove(&s);
                    if g.synced(&s).as_ref() != Some(&h) {
                        g.set_synced(&s, Some(h))?;
                        acted = true;
                    }
                }
                None => {
                    self.set.unwant(&s);
                    // only what was in the sync set left it: the feed also lists one that
                    // entered and left between two settles
                    if was.is_some() {
                        self.out.want(s);
                    }
                }
            }
        }
        if !self.started {
            // what this node held before its start (or a restart of the modules) and its sync set
            // does not: left while it was down, or waiting still
            for s in g.stored()? {
                if !self.set.wants(&s) {
                    self.out.want(s);
                }
            }
            self.started = true;
        }
        // the units that stop in this settle, and the things whose local copies go with them
        let mut stopped = Vec::new();
        let mut forget = BTreeSet::new();
        for s in self.out.due() {
            self.judged += 1;
            let leaving = &mut self.leaving;
            let Some((_, now)) = self.out.try_settle(&s, || judge(g, &s, leaving))? else { continue };
            let Some(Left { held: h, .. }) = self.leaving.get(&s).cloned() else { continue };
            match now {
                Wait::Not => {}
                Wait::Waiting => {
                    // held before the start, not synced yet: synced while it waits
                    if g.synced(&s).is_none() {
                        g.set_synced(&s, Some(h))?;
                        acted = true;
                    }
                }
                Wait::Done | Wait::Lost => {
                    if now == Wait::Done && h.opens() {
                        forget.insert(s.tid);
                    }
                    stopped.push(s);
                }
            }
        }
        // each thing that left the node closure, released once the pass in flight with its
        // connected sources of each unit that carried it ended (spec/sync-set.md §3)
        let left = g.left()?;
        for t in self.releasing.keys().copied().collect::<Vec<_>>() {
            if !left.contains_key(&t) {
                self.releasing.remove(&t);
            }
        }
        for (t, units) in left {
            let (since, ids) = match self.releasing.get(&t) {
                Some(x) => x.clone(),
                None => {
                    let x = (g.pass_seq(), units.into_iter().collect());
                    self.releasing.insert(t, x.clone());
                    x
                }
            };
            // and not while an own self-removal with a body under one of them waits
            // (spec/sync-set.md §3 Stopping). Invariant (convergence): a unit carrying an own
            // self-removal syncs, and the engine logs into it, until the removal is held
            // elsewhere or no peer is to be waited for there (`Engine::removal_waits_under`, the
            // engine's own word, never a peer's)
            let mut due = true;
            for s in &ids {
                due &= (!g.sourced(s) || g.passed(s, since)) && !g.removal_waits(s)?;
            }
            if due {
                forget.insert(t);
            }
        }
        // one release for every thing that goes, before the shreds, so a crash between finds the
        // rows at the next start and does both again
        if !forget.is_empty() {
            g.release(&forget)?;
            for t in &forget {
                self.releasing.remove(t);
            }
            acted = true;
        }
        for s in stopped {
            g.shred(&s)?;
            g.set_synced(&s, None)?;
            self.leaving.remove(&s);
            self.out.unwant(&s);
            acted = true;
        }
        Ok(acted)
    }

    /// Whether S left the sync set and waits to stop.
    pub fn waits(&self, s: &Unit) -> bool {
        self.leaving.contains_key(s)
    }

    /// Per leaving S, the pass place it left at: a pass begun after is wanted (status
    /// runs it). A stamped read, whole.
    pub fn passes_wanted(&self) -> BTreeMap<Unit, u64> {
        let mut out: BTreeMap<Unit, u64> = self.leaving.iter().map(|(s, l)| (*s, l.since)).collect();
        for (since, ids) in self.releasing.values() {
            for s in ids {
                let e = out.entry(*s).or_insert(*since);
                *e = (*e).max(*since);
            }
        }
        out
    }

    /// Tests only: the judgements of a unit out of the sync set made so far.
    #[doc(hidden)]
    pub fn judged(&self) -> u64 {
        self.judged
    }
}

/// S, out of the sync set: whether it left (its entry: as synced, else as this node's keys hold
/// it; neither, or no account joined yet: not), noting when it first did; then a pass since it
/// left, then its own keys.
fn judge(g: &mut impl Ground, s: &Unit, leaving: &mut Stamped<Unit, Left>) -> Result<Wait> {
    let holder = g.holder(s)?;
    let left = match leaving.get(s) {
        Some(x) => x.clone(),
        None => {
            let Some(held) = g.synced(s).or(holder) else { return Ok(Wait::Not) };
            let x = Left { held, since: g.pass_seq() };
            leaving.insert(*s, x.clone());
            x
        }
    };
    // a pass with no source ends at once: no absent peer is waited for, but an own self-removal
    // waits until it is out (spec/keys.md §15 Own self-removal)
    if g.sourced(s) && !g.passed(s, left.since) || g.removal_waits(s)? {
        return Ok(Wait::Waiting);
    }
    Ok(if holder.as_ref() == Some(&left.held) { Wait::Done } else { Wait::Lost })
}

/// The product's ground: the engine's facade, the store and status.
pub struct Live<'a, 'b> {
    pub cx: &'a mut crate::types::Cx<'b>,
    pub status: &'a crate::status::Status,
}

impl Ground for Live<'_, '_> {
    fn held_added(&mut self, f: &mut Option<Feed<Unit>>) -> Result<Vec<Unit>> {
        self.cx.engine.sync_held_added(f).local()
    }
    fn sync_held(&mut self, s: &Unit) -> Result<Option<Holding>> {
        self.cx.engine.sync_held(s).local()
    }
    fn synced(&mut self, s: &Unit) -> Option<Holding> {
        self.cx.store.synced(s)
    }
    fn set_synced(&mut self, s: &Unit, now: Option<Holding>) -> Result<()> {
        // read to a stub: it holds what a node only ever following it as a stub does, its
        // role entries (spec/sync-set.md §2 Stubs); the rest leaves with no tombstone
        if now == Some(Holding::Stub) && self.cx.store.synced(s) == Some(Holding::Read) {
            for e in self.cx.store.entries(s)? {
                if !e.role && !self.cx.engine.role_entry(s, &e.blob) {
                    self.cx.store.unlog_entry(s, &e.blob)?;
                }
            }
        }
        self.cx.store.set_holdings(&[(*s, now)])
    }
    fn stored(&mut self) -> Result<BTreeSet<Unit>> {
        let mut ids = self.cx.store.held_ids()?;
        ids.extend(self.cx.store.syncs().into_keys());
        Ok(ids)
    }
    fn holder(&mut self, s: &Unit) -> Result<Option<Holding>> {
        self.cx.engine.sync_holder(s).local()
    }
    fn removal_waits(&mut self, s: &Unit) -> Result<bool> {
        self.cx.engine.removal_waits_under(s).local()
    }
    fn sourced(&mut self, s: &Unit) -> bool {
        self.status.sourced(s)
    }
    fn shred(&mut self, s: &Unit) -> Result<()> {
        let alone = self.cx.store.alone_under(s)?;
        self.cx.engine.shredding(s, &alone).local()?;
        self.cx.store.shred(s)
    }
    fn pass_seq(&mut self) -> u64 {
        self.cx.engine.pass_place()
    }
    fn passed(&mut self, s: &Unit, since: u64) -> bool {
        self.status.heard_since(s, since)
    }
    fn left(&mut self) -> Result<BTreeMap<Tid, BTreeSet<Unit>>> {
        let left = self.cx.engine.left_closure();
        Ok(left.into_iter().map(|t| (t, [Unit::thing(t), Unit::kept(t)].into_iter().filter(|u| self.cx.store.synced(u).is_some()).collect())).collect())
    }
    /// `Engine::released`: the store's own entries of what it forgets go with it.
    fn release(&mut self, ts: &BTreeSet<Tid>) -> Result<()> {
        self.cx.engine.released(ts).local()
    }
}

/// Each body of this node's own commits with an entry under read S is held elsewhere: one of its
/// entries there (those ending as it does) recorded so (`Store::elsewhere`, status's durable mark, spec/sync-status.md §2).
/// Stamped reads.
pub(crate) fn own_elsewhere(engine: &mut osis_engine::Engine, store: &crate::store::Store, s: &Unit) -> Result<bool> {
    for c in engine.own_commits(s).local()?.iter() {
        let mut held = std::collections::BTreeMap::new();
        for b in engine.commit_blobs(c).local()?.iter() {
            if store.entry(s, b)?.is_some() {
                *held.entry(engine.blob_of(b).and_then(|o| o.ends)).or_insert(false) |= store.elsewhere(s, b)?;
            }
        }
        if held.values().any(|h| !h) {
            return Ok(false);
        }
    }
    Ok(true)
}
