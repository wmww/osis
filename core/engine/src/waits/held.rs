//! What waits for sync's word (spec/sync-status.md §1-§3): own self-revokes, until they are out
//! (spec/keys.md §12), and complete passes, the last noted per unit.
//!
//! Passes and role arrivals are ordered by one count, the pass place (`Core::place`): a role commit
//! applied from elsewhere takes the next place, and so does each pass begun (`Engine::begin_pass`). A
//! pass counts for what arrived at place `n` only when it began above `n`, whatever the clock reads.

use crate::sync::Unit;
use crate::engine::facts::Fact;
use crate::engine::maps::{JMap, JSet};
use crate::engine::{Engine, Indexes, Tx};
use crate::error::Result;
use osis_base::{ActorId, Tid, CommitId, Role};
use std::collections::BTreeSet;
use std::sync::Arc;

/// The self-revokes sync waits on.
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
    // a place says how many passes and arrivals came before, and moves with each
    const SHRED: bool = false;
}

/// Per unit, the place the newest role commit on its thing, or succession of its actor, arrived at from elsewhere.
pub struct Arrivals(());

impl Fact for Arrivals {
    const PREFIX: &'static [u8] = b"ra/";
    type Map = JMap<Unit, u64>;
    type By = ();
    // a place says how many passes and arrivals came before, and moves with each
    const SHRED: bool = false;
}

/// Per target and actor of a link that is to be ended (spec/links.md §4), the place this node first judged it so at:
/// it waits for a pass begun after that, so later arrivals never hold it off.
pub struct EndFrom(());

impl Fact for EndFrom {
    const PREFIX: &'static [u8] = b"jc/";
    type Map = JMap<(Tid, ActorId), u64>;
    type By = ();
    // a place says how many passes and arrivals came before, and moves with each
    const SHRED: bool = false;
}

/// The role aspects whose commits from elsewhere a complete pass must follow.
const ROLE_ASPECTS: [&str; 5] = ["roles.0", "secrets.0", "keys.0", "actor.0", "seeds.0"];

/// The highest pass place stored: places go on from it (an open or reload).
pub(crate) fn last_place(ix: &Indexes) -> u64 {
    let places = ix.passes.values().chain(ix.role_arrivals.values()).chain(ix.end_from.values()).copied();
    let asked = ix.asks.values().map(|a| a.at);
    places.chain(asked).chain(ix.resnapshots_owed.values().filter_map(|o| o.after)).max().unwrap_or(0)
}

/// Role commit `h`, applied from elsewhere in this transaction (or late parts of it), arrived: its thing
/// gets the next pass place, where its record is held.
pub(crate) fn note_arrival(tx: &mut Tx<'_>, h: &osis_commit::Header) {
    let on = h.aspects.iter().filter(|a| ROLE_ASPECTS.contains(&a.ak.as_str())).map(|a| a.tid).find(|t| tx.core.created(t).is_some());
    if let Some(t) = on {
        arrived(tx, Unit::Thing(t));
    }
}

/// What a pass of `u` must follow came from elsewhere.
pub(crate) fn arrived(tx: &mut Tx<'_>, u: Unit) {
    tx.core.place += 1;
    let at = tx.core.place;
    tx.core.ix.role_arrivals.put(Arrivals(()), u, at);
}

/// Thing `a` is forgotten: its role arrival and ground mark go with it.
pub(crate) fn forget_thing(tx: &mut Tx<'_>, a: &Tid) {
    crate::per_unit::ground::forget_thing(tx, a);
    tx.core.ix.role_arrivals.take(Arrivals(()), &Unit::Thing(*a));
}

/// Role commit `c` was applied in this transaction: it waits to be out where it is a self-revoke of an
/// actor this node acts as, at every node of an account alike. One by which that actor gives way in a fork applies at no
/// node that takes the other side, and waits as any.
pub(crate) fn wait_if_own(tx: &mut Tx<'_>, c: &CommitId) {
    if !tx.core.ix.held_wait.contains(c) && own_self_revoke(&tx.core.st, c) {
        tx.core.ix.held_wait.put(Waiting(()), *c, ());
    }
}

fn own_self_revoke(st: &crate::engine::State, c: &CommitId) -> bool {
    self_revokes(st, c, |a, _| st.has(a)) || st.ix.held.grants(c).is_some_and(|rc| st.has(&rc.author) && st.left(&rc.on, &rc.author).any(|x| x == *c))
}

/// Whether commit `c` holds an applied self-revoke below read of an actor and thing `of` is true of.
pub(crate) fn self_revokes(st: &crate::engine::State, c: &CommitId, of: impl Fn(&ActorId, &Tid) -> bool) -> bool {
    let Some(rc) = st.ix.held.grants(c) else { return false };
    let below = |v: Option<osis_perm::Grant>| v.is_none_or(|g| g.role < Role::Read);
    rc.ops.iter().any(|(i, op)| op.actor == rc.author && below(op.value) && of(&op.actor, &rc.on) && st.perm().verdicts(c).applies(&osis_perm::WriteId(*c, *i)) == Some(true))
}

impl Engine {
    /// The self-revokes sync waits on (spec/sync-status.md §2).
    pub fn waiting_revokes(&self) -> Arc<BTreeSet<CommitId>> {
        Arc::new(self.core.ix.held_wait.iter().copied().collect())
    }

    /// The thing self-revoke `c`, which this node waits on, is on.
    pub fn self_revoke_on(&self, c: &CommitId) -> Option<Tid> {
        self.judged(|st| st.ix.held_wait.contains(c).then(|| st.ix.held.grants(c)).flatten().map(|rc| rc.on))
    }

    /// Whether a self-revoke this node waits on has a body under `s` (spec/sync-set.md §3 Stopping).
    pub fn revoke_waits_under(&self, s: &Unit) -> bool {
        self.judged(|st| st.ix.held_wait.iter().filter_map(|c| st.ix.held.grants(c)).any(|rc| Some(rc.on) == s.tid()))
    }

    /// `c` is out (spec/keys.md §12 By its own self-revoke): held elsewhere, or no peer is to be waited
    /// for. What it lost is lost now (`Engine::lost`).
    pub fn revoke_done(&mut self, c: &CommitId) -> Result<()> {
        let c = *c;
        if !self.core.ix.held_wait.contains(&c) {
            return Ok(());
        }
        self.run(|tx| {
            tx.core.ix.held_wait.take(Waiting(()), &c);
            Ok(())
        })
    }

    /// A complete pass of `s` begun at place `began` (`begin_pass`) ended (spec/sync-status.md §1): kept durably, the
    /// last one alone per unit, while this node reads `s`.
    pub fn note_complete_pass(&mut self, s: &Unit, began: u64) -> Result<()> {
        let s = *s;
        let reads = self.judged(|st| match s {
            Unit::Keys(f) => st.syncs_keys(&f),
            Unit::Thing(t) | Unit::Kept(t) => st.holdings(&t).iter().any(|(u, h)| *u == s && *h != crate::sync::Holding::Kept),
        });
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
    /// commit on its thing that came from elsewhere, an ask for a part missing there, a link
    /// to be ended. One pass of every unit read is always wanted (spec/sync-status.md §3).
    pub fn pass_wanted(&self, s: &Unit) -> Option<u64> {
        self.judged(|st| {
            let since = match s {
                Unit::Thing(a) | Unit::Kept(a) => {
                    let ends = st.ix.end_from.iter().filter(|(k, _)| k.0 == *a).map(|x| *x.1).max();
                    [crate::waits::missing::wanted_since(st, a), ends, Some(st.keys_arrival(a))].into_iter().flatten().fold(0, u64::max)
                }
                // after what came of each thing whose keys wait for it too (`State::complete_pass`)
                Unit::Keys(f) => st.named_by(f).filter(|t| st.ix.closure.reads_now(t)).map(|t| st.keys_arrival(&t)).fold(st.role_arrival(s).unwrap_or(0), u64::max),
            };
            st.ix.passes.get(s).is_none_or(|b| *b <= since).then_some(since)
        })
    }

    /// The link of actor `l` to `target` is to be ended or not (`owed`): the place it was first judged so at.
    pub(crate) fn end_from(&mut self, target: Tid, l: ActorId, owed: bool) -> Result<u64> {
        let k = (target, l);
        match (self.core.ix.end_from.get(&k).copied(), owed) {
            (Some(at), true) => Ok(at),
            (None, false) => Ok(0),
            (None, true) => {
                let at = self.core.place;
                self.run(|tx| {
                    tx.core.ix.end_from.put(EndFrom(()), k, at);
                    Ok(at)
                })
            }
            (Some(_), false) => self.run(|tx| {
                tx.core.ix.end_from.take(EndFrom(()), &k);
                Ok(0)
            }),
        }
    }

    /// Begins a complete pass: the next pass place, one count with the role commits' arrivals
    /// from elsewhere, so a pass begun at place `p` counts for a want at `since` only when
    /// `p > since`.
    pub fn begin_pass(&mut self) -> u64 {
        self.core.place += 1;
        self.core.place
    }
}

impl crate::engine::State {
    /// The self-revokes held of `a` on `t` below read since it was last given a role there, whether or not they apply.
    pub(crate) fn left<'a>(&'a self, t: &'a Tid, a: &'a ActorId) -> impl Iterator<Item = CommitId> + 'a {
        let perm = self.perm().on(t);
        let since = perm.last_giving(a, t, None).and_then(|x| perm.key(&x.0));
        let below = |v: Option<osis_perm::Grant>| v.is_none_or(|g| g.role < Role::Read);
        self.ix.held.grants_on(t).filter(move |c| c.author == *a && c.ops.iter().any(|(i, o)| o.actor == *a && below(o.value) && perm.key(&osis_perm::WriteId(c.id, *i)) > since)).map(|c| c.id)
    }

    /// The place the newest role commit or succession of `u` arrived at from elsewhere.
    pub(crate) fn role_arrival(&self, u: &Unit) -> Option<u64> {
        self.ix.role_arrivals.get(u).copied()
    }

    /// The place the newest role commit that came from elsewhere arrived at on `t`, or as a succession of an actor whose keys
    /// what is owed there reads (0: none).
    fn keys_arrival(&self, t: &Tid) -> u64 {
        self.names(t).into_iter().map(Unit::Keys).chain([Unit::Thing(*t)]).filter_map(|x| self.role_arrival(&x)).max().unwrap_or(0)
    }

    /// The unit this node reads `t`'s role commits under.
    fn read_under(&self, t: &Tid) -> Option<Unit> {
        self.holdings(t).into_iter().find(|(u, _)| !u.is_kept()).map(|x| x.0)
    }

    /// Whether `t`'s role commits are read here under some unit.
    pub(crate) fn reads_under(&self, t: &Tid) -> bool {
        self.read_under(t).is_some()
    }

    /// Whether `t` is read here, and a complete pass of each unit of its own it is read under began after place
    /// `since`: its kept unit too, where this node holds that as a reader, as a blind store may be its one source.
    pub(crate) fn thing_passed_after(&self, t: &Tid, since: u64) -> bool {
        let passed = |u: &Unit| self.ix.passes.get(u).is_some_and(|b| *b > since);
        self.read_under(t).is_some_and(|u| passed(&u)) && (!self.kept_at_readers.contains(t) || passed(&Unit::Kept(*t)))
    }

    /// Whether a complete pass of `t`, and one of the key unit of each actor it names, ended since
    /// the newest role commit on `t`, or succession of one of these, came from elsewhere.
    pub(crate) fn complete_pass(&self, t: &Tid) -> bool {
        let since = self.keys_arrival(t);
        self.thing_passed_after(t, since) && self.names(t).into_iter().all(|m| self.ix.passes.get(&Unit::Keys(m)).is_some_and(|b| *b > since))
    }
}
