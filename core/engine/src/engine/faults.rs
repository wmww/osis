//! What tests plant in an engine (`Faults`), as one field of `Core`: rules broken, work made to
//! fail, switches and counts. Nothing sets any of it in a product.

#[cfg(test)]
use super::Step;
use crate::sync::Unit;
use osis_base::{Ak, BlobId, CommitId, Tid};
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
    /// Opening these blobs as entries (`Engine::open_entry`,
    /// `take_unread_entry`) refuses every time, with no store failure: a refusal of a peer's
    /// bytes.
    pub open_fault: BTreeSet<BlobId>,
    /// A trial switch to another side (`Engine::trial_sides`) faults
    /// once the switch ran, every time.
    pub trial_fault: bool,
    /// The list bound, instead of `MAX_LIST_BYTES` (`Engine::list_bound`): what `receipt::fit` fits a
    /// frontier to and each listing is cut to; a thing list, written inline only, fits the smaller
    /// of it and `CHUNK_THRESHOLD`.
    pub list_bound: Option<usize>,
    /// Entries per claim page this node writes (spec/wire.md §5 Claim pages), instead
    /// of `CLAIM_PAGE` (`Engine::set_claim_page`).
    pub claim_page: Option<usize>,
    /// The units pulled anew (`flows::pull_anew`) since a test peer last took them
    /// (`Engine::take_pulled_anew`; `None`: nothing kept).
    pub pulled_anew: Option<BTreeSet<Unit>>,
    /// Aspect rebuilds run (`apply::rebuild`): what a validity change costs.
    pub rebuilds: u64,
    /// After each per-entry `secrets.0` ingestion, check that ingesting the whole state
    /// learns nothing more (`apply::atomic::observe_secrets_keys`).
    #[cfg(test)]
    pub(crate) check_ingest: bool,
    /// Apply every part decoded whole through the pre-streaming join (`apply::oracle`),
    /// the differential's oracle.
    #[cfg(test)]
    pub(crate) whole_apply: bool,
    /// The streamed apply fails after this many more pieces (`apply::atomic::each_piece`).
    #[cfg(test)]
    pub(crate) piece_fault: Option<usize>,
    /// Steps of a kind fail (`Tx::step`).
    #[cfg(test)]
    pub(crate) step_fault: Option<StepFault>,
    /// A transaction doing this work (`EndFault`) faults at its end, every time, outside
    /// any step (as end work or a round's shared part erring would).
    #[cfg(test)]
    pub(crate) end_fault: Option<EndFault>,
    /// This transaction did `end_fault`'s work (set where it does, read at its end).
    #[cfg(test)]
    pub(crate) end_fault_due: bool,
    /// The facts this node's snapshots state, over the true ones (`snapshot::facts_of`).
    #[cfg(test)]
    pub(crate) lie_facts: Option<osis_crdt::Facts>,
    /// This node's snapshots of this aspect fail with a local error of their own
    /// (`Engine::snapshot`), as one it cannot encode would.
    #[cfg(test)]
    pub(crate) snapshot_fault: Option<(Tid, Ak)>,
    /// The original's floor this node's edits claim, over the true one (`commit_in`).
    #[cfg(test)]
    pub(crate) lie_floor: Option<u64>,
    /// Boxes this node's next grant writes beside its grantee's (`flows::grants`): a
    /// hostile granter's junk.
    #[cfg(test)]
    pub(crate) junk_boxes: Option<osis_keys::SecretsWrite>,
    /// This node's `secrets.0` snapshots key every epoch, verified or not
    /// (`apply::keys::vouched_only`): a hostile snapshot writer.
    #[cfg(test)]
    pub(crate) vouch_all: bool,
    /// Byte strings this node's snapshot deltas have swapped, each `(from, to)`, before
    /// hashing: a hostile snapshot writer forging what its copies name.
    #[cfg(test)]
    pub(crate) snap_swap: Vec<(Vec<u8>, Vec<u8>)>,
}

impl Faults {
    /// What a reload keeps: no fault.
    pub(super) fn reloaded(&self) -> Faults {
        Faults {
            skip_writer_rules: self.skip_writer_rules,
            #[cfg(test)]
            check_ingest: self.check_ingest,
            #[cfg(test)]
            whole_apply: self.whole_apply,
            ..Faults::default()
        }
    }
}

/// After `skip` more steps of kind `site` run, every later one fails (`BadInput`), before
/// it runs or, `after`, once it ran in full.
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct StepFault {
    pub site: Step,
    pub after: bool,
    pub skip: u32,
}

/// The work that faults (`Faults::end_fault`), at the end of its transaction unless said.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EndFault {
    /// Examining this commit (`apply::ingest_blob`), or acting on its part's bounds
    /// (`retention::drops`).
    Commit(CommitId),
    /// Learning this thing's record (`apply::learn_records_in`).
    Record(Tid),
    /// A writer step's end (`Engine::step_end`), once its acts ran: work of no unit.
    StepEnd,
}
