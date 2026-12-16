//! What a unit carries of each commit, as rows a follower reads (`memo::Cutoff`), each moving only
//! when its answer does: brought up to date together (`Engine::follow_units`) and let go by
//! whoever asked for them.

use crate::engine::Engine;
use crate::error::Result;
use crate::sync::{BodyId, HeldFate, ReadFacts, Unit};
use osis_base::memo::Cutoff;
use osis_base::{CommitId, Tid};
use std::sync::Arc;

impl super::Carried {
    /// Unit `s` is read no more: what it was asked by goes.
    pub(crate) fn unfollow_unit(&mut self, s: &Unit) {
        self.own_commits.unfollow(s);
        self.read_things.unfollow(s);
    }
}

impl Engine {
    /// Brings every row up to date, those a later one reads first: whether any moved.
    pub(crate) fn follow_units(&mut self) -> Result<bool> {
        let moved = Cutoff::refresh_in(self, |e| &e.core.units.wrap_blocks, |e, (a, walk, role)| e.wrap_blocked_read(a, *walk, *role))?;
        let moved = self.follow_cert_records()? | moved;
        self.follow_kept_scopes()?;
        let moved = Cutoff::refresh_in(self, |e| &e.core.units.body_units, |e, c| e.body_units_read(c))? | moved;
        let moved = Cutoff::refresh_in(self, |e| &e.core.units.unit_bodies, |e, (c, s)| e.unit_bodies_read(s, c))? | moved;
        // a body's facts read every value above
        let moved = Cutoff::refresh_in(self, |e| &e.core.units.read_facts, |e, (s, c)| e.read_facts_now(s, c))? | moved;
        Ok(Cutoff::refresh_in(self, |e| &e.core.units.held_fates, |e, c| e.held_fate_now(c))? | moved)
    }

    /// Brings the thing read under each unit asked (`read_thing`) up to date: whether any moved.
    pub(crate) fn follow_read_units(&mut self) -> Result<bool> {
        Cutoff::refresh_in(self, |e| &e.core.units.read_things, |e, s| e.read_thing_now(s))
    }

    /// The reads the per-commit and per-body rows (`per_unit::Carried::body_units`, `unit_bodies`,
    /// `read_facts`, `held_fates`) hold, for counts of what following a held commit costs
    /// (issues/memory-per-commit.md).
    pub fn sync_reads_held(&self) -> usize {
        let c = &self.core.units;
        c.body_units.reads_held() + c.unit_bodies.reads_held() + c.read_facts.reads_held() + c.held_fates.reads_held()
    }

    /// `sync_reads_held`'s reads per followed key, by container (`Effects::held_reads`), for
    /// by-hand probes of what a held commit keeps.
    pub fn sync_held_reads(&self) -> Vec<osis_base::memo::HeldReads> {
        let c = &self.core.units;
        [c.body_units.held_reads(), c.unit_bodies.held_reads(), c.read_facts.held_reads(), c.held_fates.held_reads()].into_iter().flatten().collect()
    }

    /// What `read` judges `c`'s body under `s` on beside `BodyFacts` (`ReadFacts`). Kept per
    /// (unit, commit) from its first ask (`per_unit::Carried::read_facts`, a `memo::Cutoff`, refreshed by
    /// `follow`): a reader moves only when the facts do; `unfollow_facts` lets a key go.
    pub fn read_facts(&mut self, s: &Unit, c: &BodyId) -> Result<ReadFacts> {
        Cutoff::get_in(self, |e| &e.core.units.read_facts, &(*s, *c), |e, (s, c)| e.read_facts_now(s, c))
    }

    /// Stops keeping `c`'s facts under `s` (`read_facts`): its judgement went idle.
    pub fn unfollow_facts(&mut self, s: &Unit, c: &BodyId) {
        self.core.units.read_facts.unfollow(&(*s, *c));
    }

    /// What forgetting and covers make of commit `c` (`HeldFate`): `None` once it is not held.
    /// Kept per commit from its first ask (`per_unit::Carried::held_fates`, a `memo::Cutoff`, refreshed by
    /// `follow`), so a reader moves only when the fate does; `unfollow_fate` lets a key go.
    pub fn held_fate(&mut self, c: &CommitId) -> Result<Option<HeldFate>> {
        Cutoff::get_in(self, |e| &e.core.units.held_fates, c, |e, c| e.held_fate_now(c))
    }

    /// Stops keeping `c`'s fate (`held_fate`) and bodies (`body_units`, `unit_bodies`): it left
    /// read.
    pub fn unfollow_fate(&mut self, c: &CommitId) {
        self.core.units.held_fates.unfollow(c);
        self.core.units.body_units.unfollow(c);
        self.core.units.unit_bodies.unfollow_from(&(*c, Unit::thing(Tid::from_bytes([0; 15]))), |k| k.0 == *c);
    }

    /// `held_fate` derived anew.
    fn held_fate_now(&mut self, c: &CommitId) -> Result<Option<HeldFate>> {
        if !self.core.ix.commits.contains_key(c) {
            return Ok(None);
        }
        let forgettable = self.forgettable(c)?;
        // the cover judged on what peers wrote: refusing but for the store, `c` drops nothing
        // until what it read moves (told)
        let drops = match forgettable {
            true => Vec::new(),
            false => match self.covered_drops(c) {
                Ok(d) => d,
                Err(e) if e.is_store() => return Err(e),
                Err(e) => {
                    crate::apply::tell_fault(&mut self.core, Some(*c), Vec::new(), &e);
                    Vec::new()
                }
            },
        };
        Ok(Some(HeldFate { forgettable, drops: Arc::new(drops) }))
    }
}
