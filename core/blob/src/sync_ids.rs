//! `sync.0` (spec/sync-ids.md §4, spec/data-model.md §9): the aspect types are osis-schema's
//! (`StepRecord`, `SyncSteps`); this module converts records to verified steps and back.

use crate::step::{Step, StepId};
use crate::Error;
use osis_base::SyncId;
use osis_crypto::{Signature, VerifyingKey};
pub use osis_schema::core_types::{SYNC, StepRecord, SyncSteps};
use std::collections::BTreeMap;

/// A step record of a step, with no endorsement.
pub fn step_record(step: &Step) -> StepRecord {
    StepRecord { step: step.to_bytes(), endorsements: BTreeMap::new() }
}

/// Parses a record's canonical step bytes.
pub fn parse_record(r: &StepRecord) -> Result<Step, Error> {
    Step::parse(&r.step)
}

/// The steps a thing's `sync.0` records, by ID: each record whose bytes parse as a step of sync
/// ID `sync_id` (the thing's tid) under its own ID. Any other record is no step of it and is
/// ignored (spec/sync-ids.md §4).
pub fn sync_steps(sync_id: &SyncId, records: &SyncSteps) -> BTreeMap<StepId, Step> {
    records.iter().filter_map(|(id, r)| parse_record(r).ok().filter(|s| s.id().0 == *id && s.sync_id == *sync_id).map(|s| (StepId(*id), s))).collect()
}

/// The endorsements the records carry that verify (spec/sync-ids.md §4, §6 Register): by
/// endorsed step, the endorsing delete keys with their signatures. Others are ignored.
pub fn sync_endorsements(records: &SyncSteps, steps: &BTreeMap<StepId, Step>) -> BTreeMap<StepId, BTreeMap<[u8; 32], Signature>> {
    let mut out = BTreeMap::new();
    for (id, r) in records {
        let Some(step) = steps.get(&StepId(*id)) else { continue };
        let ok: BTreeMap<[u8; 32], Signature> = r
            .endorsements
            .iter()
            .filter(|(k, sig)| VerifyingKey::from_slice(*k).is_ok_and(|vk| step.endorsed_by(&vk, &Signature(**sig))))
            .map(|(k, sig)| (*k, Signature(*sig)))
            .collect();
        if !ok.is_empty() {
            out.insert(StepId(*id), ok);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::step::register;
    use crate::step::tests::{ID, Secrets};
    use osis_schema::Codec;

    // spec/sync-ids.md §4, spec/data-model.md §9: `sync.0` holds steps by ID; records round trip
    // through the aspect's value; a record under another key than its step's ID, of another sync
    // ID, or not a step is ignored, and the others still read.
    #[test]
    fn records() {
        let g = Secrets::new(10);
        let s0 = g.root();
        let s1 = register(&s0, &g.delete(), s0.keys, [1; 32]).unwrap();
        let s2 = register(&s0, &g.delete(), s0.keys, [2; 32]).unwrap();
        let rec: SyncSteps = [&s0, &s1, &s2].iter().map(|s| (s.id().0, step_record(s))).collect();
        assert_eq!(SyncSteps::from_value(&rec.to_value()).unwrap(), rec);
        assert_eq!(sync_steps(&ID, &rec).len(), 3);
        let mut other = s0.clone();
        other.sync_id = SyncId([6; 15]);
        let mut bad = rec;
        bad.insert([0; 32], step_record(&s1));
        bad.insert(other.id().0, step_record(&other));
        bad.insert([9; 32], StepRecord { step: vec![1, 2, 3], endorsements: BTreeMap::new() });
        assert_eq!(sync_steps(&ID, &bad).into_keys().collect::<std::collections::BTreeSet<_>>(), [s0.id(), s1.id(), s2.id()].into());
    }
}
