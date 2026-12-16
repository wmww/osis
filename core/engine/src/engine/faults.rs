//! What tests plant in an engine (`Faults`), as one field of `Core`: rules broken, work made to
//! fail, switches and counts. Nothing sets any of it in a product.

use crate::sync::Unit;
use osis_base::{Ak, CommitId, Tid};
use std::collections::{BTreeMap, BTreeSet};

/// The module doc.
#[derive(Clone, Default)]
pub struct Faults {
    /// Let local commits break the writer-side role rules (to test receivers).
    pub skip_writer_rules: bool,
    /// This node answers no removal with addenda (an oracle checking that reads are a function of
    /// the received commits: `Engine::write_addenda`).
    pub no_addenda: bool,
    /// Aspects whose deltas `Engine::commit_forged` replaces by bytes that do not decode.
    pub forge_bad: BTreeSet<(Tid, Ak)>,
    /// Each commit built past the writer's rules, as sent, by ID (`Engine::take_forged`): one
    /// transaction may build more than the commit asked for (a writer's compaction after it).
    pub forged: BTreeMap<CommitId, Vec<u8>>,
    /// Applying this received commit faults every time, once it ran in
    /// full (`apply::ingest_blob`).
    pub apply_fault: Option<CommitId>,
    /// Opening these blobs as entries (`Engine::open_entry`) refuses every time, with no store failure: a
    /// refusal of a peer's bytes.
    pub open_fault: BTreeSet<osis_base::BlobId>,
    /// The step so many from now (`Tx::step`, from 0) fails by a fault of this node, before it runs or once
    /// it ran in full (`true`); `steps` has those run.
    pub step_fault: Option<(usize, bool)>,
    pub steps: Vec<super::Step>,
    /// Actors whose role commits a harness showed this node, as their user would
    /// (spec/permissions.md §2.4 Granting to a thing).
    pub shown: BTreeSet<Tid>,
    /// The list bound, instead of `MAX_LIST_BYTES` (`Engine::list_bound`): what `receipt::fit` fits a
    /// frontier to and each listing is cut to; a thing list, written inline only, fits the smaller
    /// of it and `CHUNK_THRESHOLD`.
    pub list_bound: Option<usize>,
    /// The units pulled anew (`flows::pull_anew`) since a test peer last took them
    /// (`Engine::take_pulled_anew`; `None`: nothing kept).
    pub pulled_anew: Option<BTreeSet<Unit>>,
    /// Aspect rebuilds run (`apply::rebuild`): what a validity change costs.
    pub rebuilds: u64,
}

impl Faults {
    /// What a reload keeps: no fault.
    pub(super) fn reloaded(&self) -> Faults {
        Faults {
            skip_writer_rules: self.skip_writer_rules,
            ..Faults::default()
        }
    }
}
