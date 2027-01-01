//! The node's own writes (spec/validity.md §5.1 Own writes): what it writes unasked (vouches,
//! what it owes of keys, purge-on-replace covers, owed re-snapshots, repairs of lost blobs) it writes on
//! the reading after an input, never on one partway through it. An input is a delivery's batch
//! (`Engine::begin_batch` to `Engine::end_batch`), else a writer step: an API call, a tick or an
//! ingest, its transactions past the outermost one (`Engine::in_step`, `step_end`) partway through it.
//!
//! Partway through an input (`Work::own_wait`) the verdicts are still judged; an act that would
//! write is left undone, its key left disagreeing with the held state, so what is owed is read
//! from the state at the input's end, not from a record of what moved. There `Engine::write_own`
//! runs a transaction whose end writes it, writes what is owed of keys (`keys::act::finish`), and makes
//! the repairs the input asked for (`Owed`), each judged then.

use super::{Core, Engine};
use crate::error::Result;
use osis_base::{BlobId, Tid};
use std::collections::BTreeSet;

/// What an input left for its end (`Engine::write_own`).
#[derive(Clone, Debug, Default)]
pub(crate) struct Owed {
    /// A transaction's end left an own write undone (`Core::writes_own`).
    pub(super) ends: bool,
    /// Lost blobs to repair, with the things to look for them among (`Engine::relink`): asked for partway through an input,
    /// or one that has to wait, tried at each input's end until nothing holds it up.
    pub(crate) relinks: BTreeSet<(BTreeSet<BlobId>, BTreeSet<Tid>)>,
    /// This node's dial entries are being written: the end of a step doing so writes none.
    dialing: bool,
}

impl Core {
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
        self.core.own_owed.dialing = owed.dialing;
        let mut repaired = false;
        for (lost, things) in &owed.relinks {
            match self.relink(lost, things) {
                Ok(c) => repaired |= c.is_some(),
                Err(e) if e.is_store() => return Err(e),
                // a refusal is that repair's alone
                _ => {}
            }
        }
        if owed.ends {
            self.run(|_| Ok(()))?;
        }
        // this node's dial entry goes on the things it names that came. One refused is told, and waits for a later
        // input's end: only a store failure fails this one
        if !owed.dialing {
            self.core.own_owed.dialing = true;
            let r = self.refresh_dial();
            self.core.own_owed.dialing = false;
            match r {
                Err(e) if e.is_store() => return Err(e),
                Err(e) => self.core.events.notify(crate::Note::uncommitted(Vec::new(), format!("dial entry: {e}")), self.core.mono),
                Ok(()) => {}
            }
        }
        let mut keys = crate::flows::Done::default();
        if crate::keys::act::may_be_due(&self.core) {
            // a step of its own would end with this again
            self.depth += 1;
            let r = self.run(|tx| {
                tx.core.work.own_wait = false;
                let mut done = crate::flows::Done::default();
                crate::keys::act::finish(tx, &mut done)?;
                Ok(done)
            });
            self.depth -= 1;
            keys = r?;
        }
        Ok(owed.ends || !keys.commits.is_empty() || repaired)
    }

    /// Own commits made partway through an input, ever: none unless a write goes around `own`
    /// (tests: the world's end checks).
    #[doc(hidden)]
    pub fn own_written_partway(&self) -> u64 {
        self.core.own_partway
    }
}
