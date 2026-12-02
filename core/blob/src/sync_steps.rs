//! `sync.0` (spec/sync-store.md §4, spec/data-model.md §9): the aspect types are osis-schema's
//! (`StepRecord`, `SyncSteps`); this module converts records to verified steps and back.

use crate::step::{Step, StepId};
use crate::Error;
use osis_base::Tid;
pub use osis_schema::core_types::{SYNC, StepRecord, SyncSteps};
use std::collections::BTreeMap;

/// A step record of a step.
pub fn step_record(step: &Step) -> StepRecord {
    StepRecord { step: step.to_bytes() }
}

/// Parses a record's canonical step bytes.
pub fn parse_record(r: &StepRecord) -> Result<Step, Error> {
    Step::parse(&r.step)
}

/// The steps a thing's `sync.0` records, by ID: each record whose bytes parse as a step of sync
/// ID `unit_tid` (the thing's tid) under its own ID. Any other record is no step of it and is
/// ignored (spec/sync-store.md §4).
pub fn sync_steps(unit_tid: &Tid, records: &SyncSteps) -> BTreeMap<StepId, Step> {
    records.iter().filter_map(|(id, r)| parse_record(r).ok().filter(|s| s.id().0 == *id && s.unit_tid == *unit_tid).map(|s| (StepId(*id), s))).collect()
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::step::tests::{ID, Secrets};
    use osis_schema::Codec;

    // spec/sync-store.md §4, spec/data-model.md §9: `sync.0` holds steps by ID; records round trip
    // through the aspect's value; a record under another key than its step's ID, of another sync
    // ID, or not a step is ignored, and the others still read.
    #[test]
    fn records() {
        let g = Secrets::new(10);
        let s0 = g.root();
        let s1 = Step::child(&s0, s0.keys, [1; 32]);
        let s2 = Step::child(&s0, s0.keys, [2; 32]);
        let rec: SyncSteps = [&s0, &s1, &s2].iter().map(|s| (s.id().0, step_record(s))).collect();
        assert_eq!(SyncSteps::from_value(&rec.to_value()).unwrap(), rec);
        assert_eq!(sync_steps(&ID, &rec).len(), 3);
        let mut other = s0.clone();
        other.unit_tid = Tid::from_bytes([6; 15]);
        let mut bad = rec;
        bad.insert([0; 32], step_record(&s1));
        bad.insert(other.id().0, step_record(&other));
        bad.insert([9; 32], StepRecord { step: vec![1, 2, 3] });
        assert_eq!(sync_steps(&ID, &bad).into_keys().collect::<std::collections::BTreeSet<_>>(), [s0.id(), s1.id(), s2.id()].into());
    }
}
