//! The node's own writes (spec/validity.md §5.2 No order, no side): what it writes unasked
//! (addenda and the rotations they need, purge-on-replace covers, owed re-snapshots, a complete
//! pass's upkeep, the re-seals a stranded report asks for, repairs of lost blobs, the rotation
//! duty of the forks it holds) it writes on the reading after an
//! input, never on one partway through it. An input is a delivery's batch (`Engine::begin_batch`
//! to `Engine::end_batch`), else a writer step: an API call, a tick or an ingest, its
//! transactions past the outermost one (`Engine::in_step`, `step_end`) partway through it.
//!
//! Partway through an input (`Work::own_wait`) the verdicts are still judged; an act that would
//! write is left undone, its key left disagreeing with the held state, so what is owed is read
//! from the state at the input's end, not from a record of what moved. There `Engine::write_own`
//! runs a transaction whose end writes it, and the upkeeps, re-seals and repairs the input asked
//! for (`Owed`), each judged then.

use super::{Core, Engine};
use crate::error::Result;
use osis_base::{BlobId, Tid};
use std::collections::BTreeSet;

/// What an input left for its end (`Engine::write_own`).
#[derive(Clone, Debug, Default)]
pub(crate) struct Owed {
    /// A transaction's end left an own write undone (`Core::writes_own`).
    ends: bool,
    /// Things a complete pass made due an upkeep (`Engine::upkeep`).
    pub(crate) upkeep: BTreeSet<Tid>,
    /// Things a stranded report asked re-seals on (`Engine::take_stranded`).
    pub(crate) reseals: BTreeSet<Tid>,
    /// Lost blobs to repair, with the things to look for them among (`Engine::relink`).
    pub(crate) relinks: Vec<(BTreeSet<BlobId>, BTreeSet<Tid>)>,
}

impl Core {
    /// The things whose rotation duty this node owes now (`Engine::write_duty`): of the forked
    /// things and those they reach (whose rotations carry a fork lowering), each where a role it
    /// may rotate has a current epoch naming no side of a fork its rotation carries, as its
    /// reading takes it. O(the forks held, and per thing reached its current epochs' lists).
    pub(crate) fn duty_due(&self) -> Vec<Tid> {
        let me = self.tid();
        let forked: BTreeSet<Tid> = self.forks_held().iter().map(|f| f.2).collect();
        self.ix
            .held
            .reach(&forked)
            .into_iter()
            .filter(|t| {
                let may = crate::rotation::may_rotate(self, &me, t);
                let Some(ep) = self.epochs(t).filter(|_| !may.is_empty()) else { return false };
                may.iter().any(|r| ep.role(*r).current().iter().any(|e| !crate::rotation::members::fork_unnamed(self, t, *r, e).is_empty()))
            })
            .collect()
    }

    /// Whether the running transaction's end may write what this node owes of its own: not
    /// partway through an input (`own_wait`). Where it may not and `owed`, the input's end
    /// runs a transaction for it.
    pub(crate) fn writes_own(&mut self, owed: bool) -> bool {
        if self.work.own_wait && owed {
            self.own_owed.ends = true;
        }
        !self.work.own_wait
    }
}

impl Engine {
    /// Partway through an input: in a delivery's batch or inside a writer step.
    pub(crate) fn partway(&self) -> bool {
        self.core.batch || self.depth > 0
    }

    /// An input's end: what its steps left (`Owed`) written on the reading it leaves, each
    /// judged now. Whether anything ran. Nothing partway through an input.
    pub(crate) fn write_own(&mut self) -> Result<bool> {
        if self.partway() {
            return Ok(false);
        }
        let owed = std::mem::take(&mut self.core.own_owed);
        // a refusal is that write's alone (the thing's next upkeep tries it again); a store
        // failure is the node's
        let alone = |r: Result<crate::flows::Done>| match r {
            Err(e) if e.is_store() => Err(e),
            _ => Ok(()),
        };
        for a in &owed.reseals {
            alone(self.reseal_asked(a))?;
        }
        for a in &owed.upkeep {
            alone(self.upkeep(a))?;
        }
        for (lost, things) in &owed.relinks {
            match self.relink(lost, things) {
                Err(e) if e.is_store() => return Err(e),
                _ => {}
            }
        }
        if owed.ends {
            self.run(|_| Ok(()))?;
        }
        let duty = self.write_duty()?;
        Ok(owed.ends || duty || !owed.upkeep.is_empty() || !owed.reseals.is_empty() || !owed.relinks.is_empty())
    }

    /// The rotation duty (`rotation::departures::fork_duty`), due from held state: each forked
    /// thing on which this node may rotate a role whose current epoch names no side of a fork as
    /// its reading takes it (`rotation::members::fork_unnamed`) is rotated (`ensure_rotated`).
    /// A refusal is that thing's alone and is tried again at the next input's end; the steps the
    /// rotations run end with no duty of their own, so a rotation that cannot be made (no read
    /// secret to wrap under) loops nowhere. Whether a rotation was made. Nothing while no fork
    /// is held.
    fn write_duty(&mut self) -> Result<bool> {
        if self.in_duty || self.core.forks_held().is_empty() {
            return Ok(false);
        }
        let due = self.core.duty_due();
        if due.is_empty() {
            return Ok(false);
        }
        self.in_duty = true;
        let mut wrote = false;
        let mut out = Ok(());
        for t in due {
            match self.ensure_rotated(&t) {
                Ok((done, _)) => wrote |= !done.commits.is_empty(),
                Err(e) if e.is_store() => {
                    out = Err(e);
                    break;
                }
                Err(_) => {}
            }
        }
        self.in_duty = false;
        out.map(|()| wrote)
    }

    /// Own commits made partway through an input, ever: none unless a write goes around `own`
    /// (tests: the world's end checks).
    #[doc(hidden)]
    pub fn own_written_partway(&self) -> u64 {
        self.core.own_partway
    }
}
