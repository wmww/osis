//! What tests plant in an engine (`Faults`), as one field of `Core`: rules broken, work made to
//! fail, and switches. Nothing sets any of it in a product, where it stays empty.

use osis_base::CommitId;
use std::collections::{BTreeMap, BTreeSet};

/// What tests planted (the module doc).
#[derive(Clone, Default)]
pub struct Faults {
    /// Let local commits break the writer-side role rules (to test receivers).
    pub skip_writer_rules: bool,
    /// Each commit built past the writer's rules, as sent, by ID (`Engine::take_forged`): one
    /// transaction may build more than the commit asked for (a writer's compaction after it).
    pub forged: BTreeMap<CommitId, Vec<u8>>,
    /// Applying this received commit faults every time, once it ran in
    /// full (`apply::ingest_blob`).
    pub apply_fault: Option<CommitId>,
    /// Opening these blobs as entries (`Engine::open_entry`) refuses every time, with no store failure: a
    /// refusal of a peer's bytes.
    pub open_fault: BTreeSet<osis_base::BlobId>,
    /// The steps run (`Tx::step`), while a test has them listed.
    pub steps: Option<Steps>,
    /// The list bound, instead of `MAX_LIST_BYTES`: what `receipt::fit` fits a
    /// list to and each listing is cut to; a thing list, written inline only, fits the smaller
    /// of it and `CHUNK_THRESHOLD`.
    pub list_bound: Option<usize>,
}

/// The steps run since a test set it, and which of them (from 0) fails by a fault of this node: before it runs, or once
/// it ran in full (`true`).
#[derive(Clone, Default)]
pub struct Steps {
    pub run: Vec<super::Step>,
    pub fault: Option<(usize, bool)>,
}

impl Faults {
    /// Step `site` runs: whether it is to fail, and then once it ran (`true`).
    pub(super) fn step(&mut self, site: super::Step) -> Option<bool> {
        let s = self.steps.as_mut()?;
        s.run.push(site);
        s.fault.filter(|f| f.0 + 1 == s.run.len()).map(|f| f.1)
    }
}
