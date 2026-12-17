//! What a unit carries of each held commit and what its judgement reads, as rows a follower reads
//! (`memo::Cutoff`): each moves only as its answer does, all are brought up to date together
//! (`Engine::follow_rows`), and each is let go by whoever asked for it.

use super::units::{Bodies, BodyId, Entry};
use crate::closure::evidence::By;
use crate::engine::Engine;
use crate::error::Result;
use crate::sync::{BodyFacts, HeldFate, Holding, Unit, UnitKind};
use osis_base::memo::Cutoff;
use osis_base::{CommitId, Tid};
use std::collections::BTreeSet;
use std::sync::Arc;

crate::engine::group::derived! {
pub(crate) struct Rows {
    /// `Engine::body_units` per commit.
    units: Cutoff<CommitId, Arc<BTreeSet<Unit>>> = "units: of a commit",
    /// `Engine::unit_bodies` per commit and unit.
    bodies: Cutoff<(CommitId, Unit), Bodies> = "units: bodies",
    /// `Engine::body_facts` per unit and body.
    facts: Cutoff<(Unit, BodyId), BodyFacts> = "units: facts",
    /// `Engine::held_fate` per commit.
    fates: Cutoff<CommitId, Option<HeldFate>> = "units: fates",
}
}

impl Engine {
    /// Brings every row up to date, those a later one reads first.
    pub(crate) fn follow_rows(&mut self) -> Result<()> {
        self.follow_kept()?;
        Cutoff::refresh_in(self, |e| &e.core.units.rows.units, |e, c| e.body_units_now(c))?;
        Cutoff::refresh_in(self, |e| &e.core.units.rows.bodies, |e, (c, u)| e.unit_bodies_now(u, c))?;
        Cutoff::refresh_in(self, |e| &e.core.units.rows.facts, |e, (u, b)| e.body_facts_now(u, b))?;
        Cutoff::refresh_in(self, |e| &e.core.units.rows.fates, |e, c| e.held_fate_now(c))?;
        Ok(())
    }

    /// The reads the rows hold per followed key, by container, for what a held commit keeps
    /// (issues/memory-per-commit.md).
    pub fn unit_rows_reads(&self) -> Vec<osis_base::memo::HeldReads> {
        let r = &self.core.units.rows;
        [r.units.held_reads(), r.bodies.held_reads(), r.facts.held_reads(), r.fates.held_reads()].into_iter().flatten().collect()
    }

    /// The units held here under which commit `c` has an entry.
    pub fn body_units(&mut self, c: &CommitId) -> Result<Arc<BTreeSet<Unit>>> {
        self.follow_units();
        self.follow_kept()?;
        Cutoff::get_in(self, |e| &e.core.units.rows.units, c, |e, c| e.body_units_now(c))
    }

    fn body_units_now(&mut self, c: &CommitId) -> Result<Arc<BTreeSet<Unit>>> {
        let Some((things, role)) = self.core.ix.commits.get(c).map(|m| (m.header.things(), m.view.kind.is_role())) else { return Ok(Arc::default()) };
        let mut out = BTreeSet::new();
        if role {
            for (t, by) in self.core.st.shown_at(c) {
                let kinds = |k: UnitKind| by == By::Role || k != UnitKind::Log;
                out.extend(self.core.st.holdings(&t).into_iter().map(|x| x.0).filter(|u| kinds(u.kind)));
                if By::READERS.contains(&by) {
                    out.extend(self.kept_over(&t).into_iter().filter(|x| x.1).map(|x| x.0));
                }
            }
        }
        for x in if role { self.core.st.rings_of(c) } else { BTreeSet::new() } {
            out.extend(self.core.st.holdings(&x).into_iter().map(|x| x.0).filter(|u| u.kind != UnitKind::Log));
        }
        for t in things {
            let st = &self.core.st;
            out.extend(st.holdings(&t).into_iter().map(|x| x.0).filter(|u| u.kind != UnitKind::Log || role || crate::retention::destroy::judged_destroyed(st, &t, c)));
            out.extend(self.kept_over(&t).into_iter().filter(|(_, whole)| role || *whole).map(|x| x.0));
        }
        Ok(Arc::new(out))
    }

    /// The entries commit `c` has under held unit `u`: none under one not held.
    pub fn unit_bodies(&mut self, u: &Unit, c: &CommitId) -> Result<Bodies> {
        self.follow_units();
        self.follow_kept()?;
        Cutoff::get_in(self, |e| &e.core.units.rows.bodies, &(*c, *u), |e, (c, u)| e.unit_bodies_now(u, c))
    }

    fn unit_bodies_now(&mut self, u: &Unit, c: &CommitId) -> Result<Bodies> {
        match self.core.st.holdings(&u.tid).into_iter().find(|x| x.0 == *u) {
            Some((_, h)) => self.bodies_as(u, if h == Holding::Kept { h } else { Holding::Read }, c),
            None => Ok(Bodies::default()),
        }
    }

    /// Entry `b` under `u`, where `u` carries it.
    pub fn unit_body(&mut self, u: &Unit, b: &BodyId) -> Result<Option<Entry>> {
        Ok(self.unit_bodies(u, &b.commit)?.get(b).cloned())
    }

    /// What the judgement of `b` under `u` reads (`BodyFacts`).
    pub fn body_facts(&mut self, u: &Unit, b: &BodyId) -> Result<BodyFacts> {
        Cutoff::get_in(self, |e| &e.core.units.rows.facts, &(*u, *b), |e, (u, b)| e.body_facts_now(u, b))
    }

    /// `b`'s judgement under `u` went idle.
    pub fn unfollow_facts(&mut self, u: &Unit, b: &BodyId) {
        self.core.units.rows.facts.unfollow(&(*u, *b));
    }

    /// What forgetting and covers make of commit `c`: none once it is not held.
    pub fn held_fate(&mut self, c: &CommitId) -> Result<Option<HeldFate>> {
        Cutoff::get_in(self, |e| &e.core.units.rows.fates, c, |e, c| e.held_fate_now(c))
    }

    /// Commit `c` is followed no more.
    pub fn unfollow_commit(&mut self, c: &CommitId) {
        let r = &self.core.units.rows;
        r.fates.unfollow(c);
        r.units.unfollow(c);
        r.bodies.unfollow_from(&(*c, Unit::thing(Tid::from_bytes([0; 15]))), |k| k.0 == *c);
    }

    fn held_fate_now(&mut self, c: &CommitId) -> Result<Option<HeldFate>> {
        if !self.core.ix.commits.contains_key(c) {
            return Ok(None);
        }
        if self.forgettable(c)? {
            return Ok(Some(HeldFate { forgettable: true, drops: Arc::default() }));
        }
        // judged on what peers wrote: a refusal drops nothing until what it read moves
        let drops = match self.covered_drops(c) {
            Ok(d) => d,
            Err(e) if e.is_store() => return Err(e),
            Err(e) => {
                crate::apply::tell_fault(&mut self.core, Some(*c), Vec::new(), &e);
                Vec::new()
            }
        };
        Ok(Some(HeldFate { forgettable: false, drops: Arc::new(drops) }))
    }
}
