//! What this node syncs, and what it lets go (spec/sync-set.md §2 Wanted, §3; spec/keys.md §12).
//!
//! `leave` alone writes the units this node syncs into the store (`Store::set_holdings`): the engine's sync set
//! (per unit, `Engine::sync_held`: a thing that left the node closure is in it until released), the units of
//! things it wants that a peer named, and each unit that left those while it waits to stop. Every other module
//! follows that (crate::set), so a waiting unit stays shared, served, logged into, judged and counted as
//! before until it stops.
//!
//! **Principle:** nothing is let go before a pass of it over the sources connected now, begun after what made it
//! go, has ended (every source but those full or refusing caught up from a Pull sent after:
//! `Status::heard_since`; no recorded peer and no clock is waited for), as that pass may bring what undoes it;
//! at once with no source. Nor before an end of this node's own role went to every peer sharing the thing
//! (`Opens::passed_on`), or while an own self-removal there is not out. Three things go so, each judged by one
//! `Effects` key over stamped reads:
//!
//! - a **loss** of read on a thing (`Engine::lost`): its keys and content (`Engine::lose`). One an `until` alone
//!   made waits besides for this node's writes there to be held elsewhere, or its time;
//! - a thing that **left** the node closure (`Engine::left_closure`): released (`Engine::released`), its loss
//!   acted on before;
//! - a **unit** out of what this node syncs: its store's rows shredded. A wanted thing's goes at once, as does one
//!   whose thing was just released.
//!
//! **One step lets go of so much** (`Policy::let_go`): what is over stays due, and the node wakes again at once
//! (`next_wake`). So a landing does not grow with what a removal reaches. What stays is as what waits for its
//! pass: held, in the sync set, served, judged. Invariant: a thing is released in the step that shreds its
//! units, so no landing holds the one without the other, where the unit's entries would be fetched again.
//!
//! Nothing here is durable: the store's holdings are, with its rows, so a start judges again what a crash cut.

use crate::opens::Opens;
use crate::types::{FromEngine, Result, SourceClass, Unit, opens};
use osis_base::Tid;
use osis_base::memo::{Effects, Feed, Stamped};
use osis_engine::sync::{Holding, Lost};
use std::collections::{BTreeMap, BTreeSet};

/// `Policy::let_go` by default. A minor consequence: each costs
/// a few rows, a landing a few syncs of the disk. At 0 a step lets go of one thing, and many take as many landings;
/// at infinity one landing holds all a removal reaches, and a node stopped before its end each time never gets
/// there (notes/sync-leave.md, So much a step).
pub const LET_GO: u64 = 256;

/// What leave reads and does (the product's is `Live`; a test's a table). Reads are stamped.
pub trait Ground {
    /// The units whose holding is to be judged since the last call (the first: every one that may be held).
    fn held_added(&mut self) -> Result<Vec<Unit>>;
    /// How S is to be held: the engine's sync set, else wanted where a peer named it for that.
    fn held(&mut self, s: &Unit) -> Result<Option<Holding>>;
    /// S's entry in the units this node syncs (`Store::synced`).
    fn synced(&mut self, s: &Unit) -> Option<Holding>;
    fn set_synced(&mut self, s: &Unit, now: Option<Holding>) -> Result<()>;
    /// The units whose store holds rows (`Store::held_ids`) or that are listed synced.
    fn stored(&mut self) -> Result<BTreeSet<Unit>>;
    /// Whether S has a source now (`Status::sourced`).
    fn sourced(&mut self, s: &Unit) -> bool;
    /// A pass of S over the sources connected then, begun after pass place `since`, ended
    /// (`Status::heard_since`).
    fn passed(&mut self, s: &Unit, since: u64) -> bool;
    /// The pass place now (`Engine::pass_place`).
    fn place(&mut self) -> u64;
    /// Whether an own self-removal sync waits on has a body under S (`Engine::removal_waits_under`).
    fn removal_waits(&mut self, s: &Unit) -> bool;
    /// Whether the write that ended this node's role on T, if one did, went to every peer sharing T.
    fn passed_on(&mut self, t: &Tid) -> bool;
    /// The things this node held keys of at the start.
    fn keyed(&mut self) -> BTreeSet<Tid>;
    /// This node's loss of read on T, where it has one to act on (`Engine::lost`).
    fn lost(&mut self, t: &Tid) -> Result<Option<Lost>>;
    /// The clock reached `t`.
    fn reached(&mut self, t: osis_base::Time) -> bool;
    /// Whether this node's writes under S are held elsewhere, or no peer is to be waited for there.
    fn own_safe(&mut self, s: &Unit) -> Result<bool>;
    /// Acts on the losses of `ts`, and on what copies their ways keep no more (`Engine::lose`).
    fn lose(&mut self, ts: &[Tid]) -> Result<()>;
    /// Whether a kept copy hangs on nothing any more (`Engine::copies_due`).
    fn copies_due(&mut self) -> bool;
    /// The things that left the node closure since the last call (the first: every one not released yet).
    fn left_added(&mut self) -> Vec<Tid>;
    /// Whether T left the node closure and is not released yet.
    fn left(&mut self, t: &Tid) -> bool;
    /// The units synced that carry T.
    fn carrying(&mut self, t: &Tid) -> Result<BTreeSet<Unit>>;
    /// Releases `ts` (`Engine::released`: those still outside the node closure).
    fn release(&mut self, ts: &BTreeSet<Tid>) -> Result<()>;
    /// The entries S's store holds: what letting go of it costs.
    fn entries(&mut self, s: &Unit) -> Result<u64>;
    /// Shreds S's rows (`Store::shred`), the engine's notes of S's copies first (`Engine::shredding`).
    fn shred(&mut self, s: &Unit) -> Result<()>;
}

/// What goes once its units had their pass: the pass place one must begin after, and the units.
type Going = (u64, BTreeSet<Unit>);

#[derive(Clone)]
pub struct Leave {
    /// Per unit that may be held, how it is to be; one that is not is followed no more.
    set: Effects<Unit, Option<Holding>>,
    started: bool,
    /// Per unit synced and to be held no more: whether it waits still.
    out: Effects<Unit, bool>,
    leaving: Stamped<Unit, u64>,
    /// Per thing this node reads or read, whether its loss is to be acted on now.
    lost: Effects<Tid, bool>,
    losing: Stamped<Tid, Going>,
    /// Per thing that left the node closure, whether it is to be released now.
    left: Effects<Tid, bool>,
    releasing: Stamped<Tid, Going>,
    copies: Effects<(), bool>,
    /// How much this step may let go of (`Policy::let_go`), what it did, and whether more is over that waits for the next.
    most: u64,
    gone: u64,
    more: bool,
    /// The units of the things released in this step: they stop in it.
    released: BTreeSet<Unit>,
    /// Judgements of a unit to be held no more (tests: what a change costs).
    judged: u64,
}

impl Default for Leave {
    fn default() -> Leave {
        let mut copies = Effects::new("leave: kept copies");
        copies.want(());
        Leave { set: Effects::new("leave: holdings"), started: false, out: Effects::new("leave: units to stop"), leaving: Stamped::default(), lost: Effects::new("leave: losses"), losing: Stamped::default(), left: Effects::new("leave: things that left"), releasing: Stamped::default(), copies, most: LET_GO, gone: 0, more: false, released: BTreeSet::new(), judged: 0 }
    }
}

impl std::fmt::Debug for Leave {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Leave").field("leaving", &self.leaving.iter().collect::<Vec<_>>()).field("losing", &self.losing.iter().collect::<Vec<_>>()).finish_non_exhaustive()
    }
}

/// Whether each of `units` had its pass since `since`, or has no source.
fn heard(g: &mut impl Ground, units: &BTreeSet<Unit>, since: u64) -> bool {
    units.iter().all(|s| !g.sourced(s) || g.passed(s, since))
}

impl Leave {
    /// A step begins: it may let go of `most` (`Policy::let_go`).
    pub fn begin(&mut self, most: u64) {
        (self.most, self.gone, self.more) = (most, 0, false);
        self.released.clear();
    }

    /// Whether more is over than the last step let go of: the node wakes at once.
    pub fn more(&self) -> bool {
        self.more
    }

    /// Whether this step may let go of another; none where not.
    fn room(&mut self) -> bool {
        let room = self.gone == 0 || self.gone < self.most;
        self.more |= !room;
        room
    }

    /// `t` goes, its units with it.
    fn goes(&mut self, g: &mut impl Ground, t: &Tid) -> Result<()> {
        self.gone += 1;
        for s in [Unit::thing(*t), Unit::kept(*t)] {
            if g.synced(&s).is_some() {
                self.gone = self.gone.saturating_add(g.entries(&s)?);
            }
        }
        Ok(())
    }

    /// Whether it acted.
    pub fn settle(&mut self, g: &mut impl Ground) -> Result<bool> {
        let mut acted = self.hold(g)?;
        acted |= self.lose(g)?;
        acted |= self.release(g)?;
        acted |= self.stop(g)?;
        Ok(acted)
    }

    /// Follows how each unit is to be held into what this node syncs.
    fn hold(&mut self, g: &mut impl Ground) -> Result<bool> {
        let mut acted = false;
        for s in g.held_added()? {
            self.set.want(s);
        }
        for s in self.set.due() {
            let Some((was, now)) = self.set.try_settle(&s, || g.held(&s))? else { continue };
            let Some(h) = now else {
                self.set.unwant(&s);
                // the feed also lists one that came and went between two settles
                if was.flatten().is_some() {
                    self.out.want(s);
                }
                continue;
            };
            // to be held again before it stopped: kept as it was
            self.out.unwant(&s);
            self.leaving.remove(&s);
            if s.kind != osis_blob::UnitKind::Permissions {
                self.lost.want(s.tid);
            }
            if g.synced(&s) != Some(h) {
                g.set_synced(&s, Some(h))?;
                acted = true;
            }
        }
        if !std::mem::replace(&mut self.started, true) {
            // what this node held before its start and is not to: left while it was down, or waiting still
            for s in g.stored()? {
                if !self.set.wants(&s) {
                    self.out.want(s);
                }
            }
            for t in g.keyed() {
                self.lost.want(t);
            }
        }
        Ok(acted)
    }

    /// Acts on each loss whose wait is over, and on the copies.
    fn lose(&mut self, g: &mut impl Ground) -> Result<bool> {
        let mut due = Vec::new();
        for t in self.lost.due() {
            if !self.room() {
                break;
            }
            let losing = &mut self.losing;
            match self.lost.try_settle(&t, || loss_due(g, &t, losing))? {
                Some((_, true)) => {
                    self.goes(g, &t)?;
                    due.push(t);
                }
                Some((_, false)) if !self.losing.contains_key(&t) && ![Unit::thing(t), Unit::kept(t)].iter().any(|s| self.set.wants(s)) => self.lost.unwant(&t),
                _ => {}
            }
        }
        let copies = !self.copies.due().is_empty() && self.copies.settle(&(), || g.copies_due()).is_some_and(|x| x.1);
        if due.is_empty() && !copies {
            return Ok(false);
        }
        g.lose(&due)?;
        for t in &due {
            self.losing.remove(t);
            // judged on what is held now
            self.lost.unwant(t);
            if [Unit::thing(*t), Unit::kept(*t)].iter().any(|s| self.set.wants(s)) {
                self.lost.want(*t);
            }
        }
        Ok(true)
    }

    /// Releases each thing that left the node closure, once its wait is over.
    fn release(&mut self, g: &mut impl Ground) -> Result<bool> {
        for t in g.left_added() {
            self.left.want(t);
        }
        let mut go = BTreeSet::new();
        for t in self.left.due() {
            if !self.room() {
                break;
            }
            let releasing = &mut self.releasing;
            match self.left.try_settle(&t, || release_due(g, &t, releasing))? {
                Some((_, true)) => {
                    self.goes(g, &t)?;
                    go.insert(t);
                    // its units had their pass: they stop as they leave
                    let units = self.releasing.get(&t).map(|x| x.1.clone()).unwrap_or_default();
                    for s in units.into_iter().filter(|s| s.tid == t) {
                        self.leaving.insert(s, 0);
                        self.released.insert(s);
                    }
                }
                _ if !self.releasing.contains_key(&t) => self.left.unwant(&t),
                _ => {}
            }
        }
        if go.is_empty() {
            return Ok(false);
        }
        g.release(&go)?;
        for t in &go {
            self.releasing.remove(t);
            self.left.unwant(t);
        }
        Ok(true)
    }

    /// Stops each unit to be held no more, once its wait is over.
    fn stop(&mut self, g: &mut impl Ground) -> Result<bool> {
        let mut acted = false;
        for s in self.out.due() {
            // a released thing's was counted with it
            let counted = self.released.contains(&s);
            if !counted && !self.room() {
                continue;
            }
            self.judged += 1;
            let leaving = &mut self.leaving;
            let settled = self.out.try_settle(&s, || {
                let since = match leaving.get(&s) {
                    Some(x) => *x,
                    None => {
                        let at = if g.synced(&s) == Some(Holding::Wanted) { 0 } else { g.place() };
                        leaving.insert(s, at);
                        at
                    }
                };
                Ok::<_, crate::types::Error>(since > 0 && g.sourced(&s) && !g.passed(&s, since) || g.removal_waits(&s))
            })?;
            let Some((_, waits)) = settled else { continue };
            if !waits {
                if !counted {
                    self.gone = self.gone.saturating_add(1 + g.entries(&s)?);
                }
                g.shred(&s)?;
                g.set_synced(&s, None)?;
                self.leaving.remove(&s);
                self.out.unwant(&s);
                acted = true;
            }
        }
        Ok(acted)
    }

    /// A peer named S for a thing wanted here: held from now on, before anything joins it. `hold` follows it.
    pub fn named(&self, store: &mut crate::store::Store, s: &Unit) -> Result<()> {
        match store.synced(s) {
            None => store.set_holdings(&[(*s, Some(Holding::Wanted))]),
            Some(_) => Ok(()),
        }
    }

    /// Whether S is to be held no more and waits to stop.
    pub fn waits(&self, s: &Unit) -> bool {
        self.leaving.contains_key(s)
    }

    /// Per S something waits to go for, the pass place a pass must begin after (status runs it). A stamped
    /// read, whole.
    pub fn passes_wanted(&self) -> BTreeMap<Unit, u64> {
        let mut out: BTreeMap<Unit, u64> = self.leaving.iter().filter(|x| *x.1 > 0).map(|(s, at)| (*s, *at)).collect();
        for (since, units) in self.releasing.values().chain(self.losing.values()) {
            for s in units {
                let e = out.entry(*s).or_insert(*since);
                *e = (*e).max(*since);
            }
        }
        out
    }

    /// Tests only: the judgements of a unit to be held no more made so far.
    #[doc(hidden)]
    pub fn judged(&self) -> u64 {
        self.judged
    }
}

/// Whether T's loss is to be acted on now (spec/keys.md §12), noting when one was first found.
fn loss_due(g: &mut impl Ground, t: &Tid, losing: &mut Stamped<Tid, Going>) -> Result<bool> {
    let Some(loss) = g.lost(t)? else {
        losing.remove(t);
        return Ok(false);
    };
    if loss == Lost::Leaving {
        losing.remove(t);
        return Ok(false);
    }
    let (since, units) = match losing.get(t) {
        Some(x) => x.clone(),
        None => {
            let units = [Unit::thing(*t), Unit::kept(*t)].into_iter().filter(|s| g.synced(s).is_some()).collect();
            let x: Going = (g.place(), units);
            losing.insert(*t, x.clone());
            x
        }
    };
    if !heard(g, &units, since) || !g.passed_on(t) {
        return Ok(false);
    }
    let Lost::Timed(until) = loss else { return Ok(true) };
    if g.reached(until) {
        return Ok(true);
    }
    for s in &units {
        if !g.own_safe(s)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether T, which left the node closure, is to be released now, noting when it was first found to have left.
fn release_due(g: &mut impl Ground, t: &Tid, releasing: &mut Stamped<Tid, Going>) -> Result<bool> {
    if !g.left(t) {
        releasing.remove(t);
        return Ok(false);
    }
    let (since, units) = match releasing.get(t) {
        Some(x) => x.clone(),
        None => {
            let x: Going = (g.place(), g.carrying(t)?);
            releasing.insert(*t, x.clone());
            x
        }
    };
    // Invariant (convergence): a unit carrying an own self-removal syncs until the removal is held
    // elsewhere or no peer is to be waited for there: the engine's own word, never a peer's
    // one whose loss waits still goes with it (`lose`)
    Ok(heard(g, &units, since) && g.passed_on(t) && !units.iter().any(|s| g.removal_waits(s)) && g.lost(t)?.is_none())
}

/// The cursors of `Live`.
#[derive(Clone, Default)]
pub struct Feeds {
    set: Option<Feed<Unit>>,
    shared: Option<Feed<(Unit, crate::store::Source)>>,
    left: Option<Feed<Tid>>,
}

impl std::fmt::Debug for Feeds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Feeds")
    }
}

/// The product's ground: the engine's facade, the store, opens and status.
pub struct Live<'a, 'b> {
    pub cx: &'a mut crate::types::Cx<'b>,
    pub opens: &'a Opens,
    pub status: &'a crate::status::Status,
    pub feeds: &'a mut Feeds,
}

impl Ground for Live<'_, '_> {
    fn held_added(&mut self) -> Result<Vec<Unit>> {
        let mut out = self.cx.engine.sync_held_added(&mut self.feeds.set).local()?;
        match &mut self.feeds.shared {
            Some(f) => out.extend(f.added().into_iter().map(|x| x.0)),
            None => {
                self.feeds.shared = Some(self.opens.sources_feed());
                out.extend(self.opens.shared());
            }
        }
        Ok(out)
    }
    fn held(&mut self, s: &Unit) -> Result<Option<Holding>> {
        if let Some(h) = self.cx.engine.sync_held(s).local()? {
            return Ok(Some(h));
        }
        let wanted = self.opens.sources_of(s).into_iter().any(|at| self.opens.member_at(at, s).is_some_and(|m| m.own == SourceClass::Wanted));
        Ok(wanted.then_some(Holding::Wanted))
    }
    fn synced(&mut self, s: &Unit) -> Option<Holding> {
        self.cx.store.synced(s)
    }
    fn set_synced(&mut self, s: &Unit, now: Option<Holding>) -> Result<()> {
        self.cx.store.set_holdings(&[(*s, now)])
    }
    fn stored(&mut self) -> Result<BTreeSet<Unit>> {
        let mut ids = self.cx.store.held_ids()?;
        ids.extend(self.cx.store.syncs().into_keys());
        Ok(ids)
    }
    fn sourced(&mut self, s: &Unit) -> bool {
        self.status.sourced(s)
    }
    fn passed(&mut self, s: &Unit, since: u64) -> bool {
        self.status.heard_since(s, since)
    }
    fn place(&mut self) -> u64 {
        self.cx.engine.pass_place()
    }
    fn removal_waits(&mut self, s: &Unit) -> bool {
        self.cx.engine.removal_waits_under(s)
    }
    fn passed_on(&mut self, t: &Tid) -> bool {
        self.cx.engine.own_role_ended(t).is_none_or(|w| self.opens.passed_on(t, w))
    }
    fn keyed(&mut self) -> BTreeSet<Tid> {
        self.cx.engine.keyed_things()
    }
    fn lost(&mut self, t: &Tid) -> Result<Option<Lost>> {
        self.cx.engine.lost(t).local()
    }
    fn reached(&mut self, t: osis_base::Time) -> bool {
        self.cx.engine.reached(t)
    }
    fn own_safe(&mut self, s: &Unit) -> Result<bool> {
        Ok(!self.opens.waited(s, |_, _| false) || own_elsewhere(self.cx.engine, self.cx.store, s)?)
    }
    fn lose(&mut self, ts: &[Tid]) -> Result<()> {
        self.cx.engine.lose(ts).local().map(drop)
    }
    fn copies_due(&mut self) -> bool {
        self.cx.engine.copies_due()
    }
    fn left_added(&mut self) -> Vec<Tid> {
        self.cx.engine.left_added(&mut self.feeds.left)
    }
    fn left(&mut self, t: &Tid) -> bool {
        self.cx.engine.has_left(t)
    }
    fn carrying(&mut self, t: &Tid) -> Result<BTreeSet<Unit>> {
        let mut units = self.cx.engine.carrying(t).local()?;
        units.retain(|u| self.cx.store.synced(u).is_some());
        Ok(units)
    }
    fn release(&mut self, ts: &BTreeSet<Tid>) -> Result<()> {
        self.cx.engine.released(ts).local()
    }
    fn entries(&mut self, s: &Unit) -> Result<u64> {
        let (d, m) = self.cx.store.usage(s)?;
        Ok(d.entries + m.entries)
    }
    fn shred(&mut self, s: &Unit) -> Result<()> {
        let alone = self.cx.store.alone_under(s)?;
        self.cx.engine.shredding(&alone).local()?;
        self.cx.store.shred(s)
    }
}

/// Each body of this node's own commits with an entry under S is held elsewhere: one of its
/// entries there (those ending as it does) recorded so (`Store::elsewhere`, status's durable mark, spec/sync-status.md §2).
/// Stamped reads.
fn own_elsewhere(engine: &mut osis_engine::Engine, store: &crate::store::Store, s: &Unit) -> Result<bool> {
    if !store.holding(s).is_some_and(|h| opens(h) || h == Holding::Kept) {
        return Ok(true);
    }
    for c in engine.own_commits(s).local()?.iter() {
        let mut held = BTreeMap::new();
        for b in engine.commit_blobs(c).local()?.iter() {
            if store.entry(s, b)?.is_some() {
                *held.entry(engine.blob_body(b)).or_insert(false) |= store.elsewhere(s, b)?;
            }
        }
        if held.values().any(|h| !h) {
            return Ok(false);
        }
    }
    Ok(true)
}
