//! What waits for sync's word (spec/sync-status.md §1-§3): own self-removals, until they are out
//! (spec/keys.md §12), and complete passes, the last noted per unit.
//!
//! Passes and role arrivals are ordered by one count, the pass place (`Core::place`): a role commit
//! applied from elsewhere takes the next place, and so does each pass begun (`Engine::begin_pass`). A
//! pass counts for what arrived at place `n` only when it began above `n`, whatever the clock reads.

use crate::sync::Unit;
use crate::sync::UnitKind;
use crate::engine::facts::Fact;
use crate::engine::maps::{JMap, JSet};
use crate::engine::{Engine, Indexes, Tx};
use crate::error::Result;
use osis_base::{Actor, CommitId, Role, Tid};
use std::collections::BTreeSet;
use std::sync::Arc;

/// The self-removals sync waits on.
pub struct Waiting(());

impl Fact for Waiting {
    const PREFIX: &'static [u8] = b"hw/";
    type Map = JSet<CommitId>;
    type By = ();
}

/// Per unit, the place the last complete pass of it noted began at.
pub struct Passes(());

impl Fact for Passes {
    const PREFIX: &'static [u8] = b"cp/";
    type Map = JMap<Unit, u64>;
    type By = ();
}

/// Per thing, the place the newest role commit on it applied from elsewhere arrived at.
pub struct Arrivals(());

impl Fact for Arrivals {
    const PREFIX: &'static [u8] = b"ra/";
    type Map = JMap<Tid, u64>;
    type By = ();
}

/// Per link's thing K owed a finalization (spec/links.md §4), the place this node first judged it so at:
/// it waits for a pass begun after that, so later arrivals never hold it off.
pub struct FinalizeFrom(());

impl Fact for FinalizeFrom {
    const PREFIX: &'static [u8] = b"jc/";
    type Map = JMap<Tid, u64>;
    type By = ();
}

/// The role aspects whose commits from elsewhere a complete pass must follow.
const ROLE_ASPECTS: [&str; 3] = ["roles.0", "secrets.0", "keys.0"];

/// The highest pass place stored: places go on from it (an open or reload).
pub(crate) fn last_place(ix: &Indexes) -> u64 {
    let places = ix.passes.values().chain(ix.role_arrivals.values()).chain(ix.finalize_from.values()).copied();
    let asked = ix.asks.values().map(|a| a.at);
    places.chain(asked).chain(ix.resnapshots_owed.values().filter_map(|o| o.after)).max().unwrap_or(0)
}

/// Role commit `h`, applied from elsewhere in this transaction (or late parts of it), arrived: its thing
/// gets the next pass place, where its record is held.
pub(crate) fn note_arrival(tx: &mut Tx<'_>, h: &osis_commit::Header) {
    let on = h.aspects.iter().filter(|a| ROLE_ASPECTS.contains(&a.ak.as_str())).map(|a| a.tid).find(|t| tx.core.created(t).is_some());
    let Some(t) = on else { return };
    tx.core.place += 1;
    let at = tx.core.place;
    tx.core.ix.role_arrivals.put(Arrivals(()), t, at);
}

/// Thing `a` is forgotten: its role arrival and ground mark go with it.
pub(crate) fn forget_thing(tx: &mut Tx<'_>, a: &Tid) {
    crate::per_unit::ground::forget_thing(tx, a);
    tx.core.ix.role_arrivals.take(Arrivals(()), a);
}

/// Role commit `c` was applied in this transaction: it waits to be out where it is a self-removal of an
/// actor this node acts through, at every node of an account alike.
pub(crate) fn wait_if_own(tx: &mut Tx<'_>, c: &CommitId) {
    if !tx.core.ix.held_wait.contains(c) && own_self_removal(&tx.core.st, c) {
        tx.core.ix.held_wait.put(Waiting(()), *c, ());
    }
}

fn own_self_removal(st: &crate::engine::State, c: &CommitId) -> bool {
    self_removes(st, c, |a, _| st.has(a))
}

/// Whether commit `c` holds an applied self-removal below read of an actor and thing `of` is true of.
pub(crate) fn self_removes(st: &crate::engine::State, c: &CommitId, of: impl Fn(&Actor, &Tid) -> bool) -> bool {
    let (Some(m), Some(rc)) = (st.ix.commits.get(c), st.ix.held.grant_commit(c)) else { return false };
    let tl = st.timelines().verdicts(c);
    (0u32..).zip(&rc.ops).any(|(i, op)| {
        // its path ends at the actor whose grant it lowers
        let ends_at = crate::apply::validity::stated(&m.header, &m.view, &op.target).map(|(along, ..)| along.last().copied().unwrap_or(m.header.author));
        let of_itself = match op.actor {
            Actor::Thing(t) => ends_at == Some(t) && op.target != t,
            Actor::Key(k) => op.target == m.header.author && crate::apply::validity::signing_key(st, &m.view) == k,
        };
        let gone = op.grant.is_none_or(|g| g.role < Role::Read);
        of_itself && gone && of(&op.actor, &op.target) && tl.is_applied(&osis_perm::WriteId(*c, i))
    })
}

impl Engine {
    /// The self-removals sync waits on (spec/sync-status.md §2).
    pub fn waiting_removals(&self) -> Arc<BTreeSet<CommitId>> {
        Arc::new(self.core.ix.held_wait.iter().copied().collect())
    }

    /// Whether a self-removal this node waits on has a body under `s` (spec/sync-set.md §3 Stopping).
    pub fn removal_waits_under(&self, s: &Unit) -> bool {
        self.judged(|st| st.ix.held_wait.iter().filter_map(|c| st.ix.held.grant_commit(c)).any(|rc| rc.ops.iter().any(|op| op.target == s.tid)))
    }

    /// `c` is out (spec/keys.md §12 By its own self-removal): held elsewhere, or no peer is to be waited
    /// for. What it lost is lost now (`Engine::lost`).
    pub fn removal_done(&mut self, c: &CommitId) -> Result<()> {
        let c = *c;
        if !self.core.ix.held_wait.contains(&c) {
            return Ok(());
        }
        self.run(|tx| {
            tx.core.ix.held_wait.take(Waiting(()), &c);
            Ok(())
        })
    }

    /// A complete pass of `s` begun at place `began` ended (spec/sync-status.md §1): kept durably, the
    /// last one alone per unit, while this node reads `s`.
    pub(crate) fn note_complete_pass_now(&mut self, s: &Unit, began: u64) -> Result<()> {
        let s = *s;
        let reads = self.judged(|st| st.holdings(&s.tid).iter().any(|(u, h)| *u == s && *h != crate::sync::Holding::Kept));
        if !reads || self.core.ix.passes.get(&s).is_some_and(|b| *b >= began) {
            return Ok(());
        }
        self.run(|tx| {
            tx.core.ix.passes.put(Passes(()), s, began);
            Ok(())
        })
    }

    /// `s` is synced here no more: its pass goes, so that one read again wants a pass of its own.
    pub fn forget_pass(&mut self, s: &Unit) -> Result<()> {
        if !self.core.ix.passes.contains_key(s) {
            return Ok(());
        }
        let s = *s;
        self.run(|tx| {
            tx.core.ix.passes.take(Passes(()), &s);
            Ok(())
        })
    }

    /// The place a complete pass of `s` must begin after, while some rule waits on one: the newest role
    /// commit on its thing that came from elsewhere, an ask for a part missing there, a link's
    /// finalization owed. One pass of every unit read is always wanted (spec/sync-status.md §3).
    pub fn pass_wanted(&self, s: &Unit) -> Option<u64> {
        self.judged(|st| {
            let a = s.tid;
            let own = (s.kind != UnitKind::Permissions).then(|| [crate::waits::missing::wanted_since(st, &a), st.ix.finalize_from.get(&a).copied()]).into_iter().flatten().flatten();
            // and of an actor's unit, after what came of each thing whose keys wait for it (`State::complete_pass`)
            let on = st.ix.held.named_on(a).copied().filter(|_| s.kind == UnitKind::Permissions).filter(|t| st.ix.closure.reads_now(t) && st.reaches(t).contains(&a));
            let since = own.chain(st.role_arrival(&a)).chain(on.filter_map(|t| st.role_arrival(&t))).fold(0, u64::max);
            st.ix.passes.get(s).is_none_or(|b| *b <= since).then_some(since)
        })
    }

    /// The finalization of link's thing `k` is owed or not (`owed`): the place it was first judged so at.
    pub(crate) fn finalize_from(&mut self, k: Tid, owed: bool) -> Result<u64> {
        match (self.core.ix.finalize_from.get(&k).copied(), owed) {
            (Some(at), true) => Ok(at),
            (None, false) => Ok(0),
            (None, true) => {
                let at = self.core.place;
                self.run(|tx| {
                    tx.core.ix.finalize_from.put(FinalizeFrom(()), k, at);
                    Ok(at)
                })
            }
            (Some(_), false) => self.run(|tx| {
                tx.core.ix.finalize_from.take(FinalizeFrom(()), &k);
                Ok(0)
            }),
        }
    }

    /// Begins a complete pass: the next pass place.
    pub(crate) fn begin_pass_now(&mut self) -> u64 {
        self.core.place += 1;
        self.core.place
    }

    /// spec/sync-status.md §3 History complete for `t`: a complete pass of its thing unit noted.
    pub fn history_complete(&self, t: &Tid) -> bool {
        self.core.ix.passes.contains_key(&Unit::thing(*t))
    }
}

impl crate::engine::State {
    /// The place the newest role commit on `t` applied here from elsewhere arrived at.
    pub(crate) fn role_arrival(&self, t: &Tid) -> Option<u64> {
        self.ix.role_arrivals.get(t).copied()
    }

    /// The unit this node reads `t`'s role commits under.
    fn read_under(&self, t: &Tid) -> Option<Unit> {
        self.holdings(t).into_iter().find(|(u, _)| u.kind != UnitKind::Kept).map(|x| x.0)
    }

    /// Whether `t`'s role commits are read here under some unit.
    pub(crate) fn reads_under(&self, t: &Tid) -> bool {
        self.read_under(t).is_some()
    }

    /// Whether `t` is read here, and a complete pass of each unit of its own it is read under began after place
    /// `since`: its kept unit too, where this node holds that as a reader, as a blind store may be its one source.
    pub(crate) fn thing_passed_after(&self, t: &Tid, since: u64) -> bool {
        let passed = |u: &Unit| self.ix.passes.get(u).is_some_and(|b| *b > since);
        self.read_under(t).is_some_and(|u| passed(&u)) && (!self.kept_at_readers.contains(t) || passed(&Unit::kept(*t)))
    }

    /// Whether a complete pass of `t`, and one of the permissions unit of each actor it reaches in one step, ended since
    /// the newest role commit on `t` came from elsewhere: what its boxes name and is not held then is nowhere, and an
    /// actor whose making is not held then has none (spec/keys.md §4 Due).
    pub(crate) fn complete_pass(&self, t: &Tid) -> bool {
        let since = self.role_arrival(t).unwrap_or(0);
        self.thing_passed_after(t, since) && self.reaches(t).into_iter().all(|m| self.ix.passes.get(&Unit::permissions(m)).is_some_and(|b| *b > since))
    }
}
