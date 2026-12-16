//! Units (spec/sync-judgement.md §1): which blobs go under which unit (closure,
//! entitlement), sections per thing, wraps, stamps and deposits, the keys a peer's head
//! calls for, certificate blobs. Synchronous functions over the `Engine`. What each unit carries
//! of a commit is `bodies`; the evidence its certificates rest on, `evidence`.

pub(crate) mod bodies;
pub(crate) mod certblobs;
pub(crate) mod certified;
pub mod evidence;
pub(crate) mod facts;
pub(crate) mod ground;
pub(crate) mod own;
pub(crate) mod pieces;
pub(crate) mod relay;
mod rows;
pub(crate) mod signing;
#[cfg(test)]
mod tests_facts;
pub(crate) mod heads;
mod blobs;
pub(crate) use blobs::{RoleKeyEpochs, encrypt_blocked_in};
mod certs;
pub(crate) mod claims;
pub(crate) use certs::{Excerpt, judged_valid};
pub(crate) mod opened;
pub(crate) mod unread;

pub use blobs::{Body, Cert, CertEpochs, HeadKeys, OpenedBlob, Sealed, fetch_order, frame_envelope};
pub use blobs::BodyCtx;
pub use certs::{Certs, Parts, Walk};
use osis_base::memo::{Cutoff, Memo, Stamped};
use osis_base::{CommitId, Tid};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

crate::engine::group::derived! {
/// What each unit carries, as derived.
pub(crate) struct Carried {
    /// `Engine::head_keys` per (thing, head): deriving them is some curve work.
    head_keys: Memo<(Tid, osis_blob::HeadId), crate::per_unit::HeadKeys> = "head keys: derive",
    /// `Engine::cert_epochs` per read thing: what a certificate blob is wrapped under
    /// walks every commit giving read epochs' evidence.
    cert_epochs: Memo<Tid, Arc<crate::per_unit::CertEpochs>> = "certificate epochs: read",
    /// `per_unit::Carried::role_key_epochs` per thing.
    role_key_epochs: Memo<Tid, Arc<crate::per_unit::RoleKeyEpochs>> = "role key epochs",
    /// `Engine::wrap_blocked` per (thing, walk), refreshed by `Engine::follow`.
    wrap_blocks: Cutoff<(Tid, crate::rotation::Walk, osis_base::Role), bool> = "wrap blocked",
    /// The per-thing facts every commit's bodies and their facts read (`memo::Cutoff`, refreshed
    /// first by `Engine::follow_thing_rows`), beside `State::thing_syncs`: whether a thing's keys
    /// open it (`opens_row`) and a thing's read floor (`read_floor_row`). Each body reads one row
    /// per thing, not the derivation's reads copied into every commit's.
    /// Each row goes with its thing (`unfollow_thing_rows`: the thing whose keys or floor it reads, or a thing its keys open).
    keys_opens: Cutoff<(Tid, Tid), bool> = "sync: keys open",
    read_floors: Cutoff<Tid, Option<crate::rotation::floors::ReadFloor>> = "sync: read floor",
    /// (opened thing, thing whose keys open it) of every `keys_opens` row: the rows a thing's leaving takes, found in
    /// O(those) (`unfollow_thing_rows`).
    opens_on: BTreeSet<(Tid, Tid)>,
    /// `Engine::holders_named` per commit: a stub's excerpt reads it for every grant commit it
    /// excerpts, and it decodes role parts.
    holders_named: Memo<CommitId, Arc<BTreeMap<usize, BTreeSet<Tid>>>> = "holders named: read",
    /// What a record's going brings per record (`Engine::record_certificates`): every
    /// certificate's records closure merges these, so a change derives the records it moved.
    record_certs: Memo<Tid, Arc<crate::per_unit::Certs>> = "certificates: a record's",
    /// `per_unit::opened::HeaderPass` per commit: what judges a wrap of its header that
    /// no wrap moves, so a commit on k things is judged once, not per unit.
    header_pass: Memo<CommitId, Arc<crate::per_unit::opened::HeaderPass>> = "header pass: read",
    unread_of: Memo<Tid, Arc<crate::per_unit::unread::Unread>> = "unread",
    /// `Engine::body_units` per commit, refreshed by `Engine::follow`.
    body_units: Cutoff<CommitId, Arc<BTreeSet<crate::sync::Unit>>> = "sync: body units",
    /// `Engine::unit_bodies` per (commit, unit), refreshed by `Engine::follow`:
    /// a reader of a commit's bodies under a unit (sync read's, `read_facts`) reads one row, not
    /// the reads of a derivation, and moves only when those bodies do, not when the commit comes
    /// to have a body under another unit (an account's certificates, copied under each unit).
    unit_bodies: Cutoff<(CommitId, crate::sync::Unit), Arc<crate::sync::UnitBodies>> = "sync: unit bodies",
    /// `Engine::read_facts` per (unit, commit), refreshed by
    /// `Engine::follow`: a body's judgement moves only when its facts do, not with every write on
    /// its aspects.
    read_facts: Cutoff<(crate::sync::Unit, crate::sync::BodyId), crate::sync::ReadFacts> = "sync: read facts",
    /// `Engine::held_fate` per commit, refreshed by `Engine::follow`.
    held_fates: Cutoff<CommitId, Option<crate::sync::HeldFate>> = "sync: held fate",
    /// `Engine::read_thing` per unit asked, refreshed by `follow` and
    /// before the memos reading it.
    read_things: Cutoff<crate::sync::Unit, Option<Tid>> = "sync: read things",
    /// `Engine::piece_below` per piece link: a node's links, decoded once while held.
    pieces_below: Memo<crate::sync::PieceLink, Option<Arc<Vec<crate::sync::PieceLink>>>> = "pieces: below",
    /// `Engine::piece_roots` per (commit, parts): a body's links, decoded once while held.
    piece_roots: Memo<(CommitId, crate::sync::PartSet), Arc<Vec<crate::sync::PieceLink>>> = "pieces: roots",
    /// What each read thing's certificates name, per (commit, unit) (`per_unit::certified`):
    /// `unit_bodies` reads one pair's row.
    certified: crate::per_unit::certified::Certified,
    /// The evidence derivation over the held set (`per_unit::evidence::kept`), which `certified` reads.
    evidence: crate::per_unit::evidence::kept::Kept,
    /// The records each read thing's units carry as certificates (`per_unit::certblobs`).
    cert_records: crate::per_unit::certblobs::CertRecords,
    /// `Engine::own_commits` per unit asked, followed per candidate (`per_unit::own`).
    own_commits: crate::per_unit::own::OwnCommits,
    /// Per unit, the heads Head answers gave, one per source that answered on a connection up
    /// now (spec/sync-store.md §6 Head: each answerer's word on its own head): step keys claims
    /// are computed at and found by beside this node's own. In memory only.
    heard: Stamped<Tid, Arc<Vec<osis_blob::WireHead>>>,
    /// Claim keys derived for the units of the sync set (`ClaimKeys`). In memory only.
    claim_keys: crate::sync::ClaimKeys,
    /// Openings of sections not yet written beside their commit (`per_unit::opened`): `ou/` rows
    /// by commit, written with its record (`Tx::put_commit`), read as rows until then; a commit
    /// never held (a relay-only one) is judged on them alone.
    openings: BTreeMap<CommitId, crate::per_unit::opened::Rows>,
}
}

impl Carried {
    /// The heads Head answers gave of `t`'s unit.
    pub(crate) fn heard(&self, t: &Tid) -> impl Iterator<Item = &osis_blob::WireHead> {
        self.heard.get(t).into_iter().flat_map(|hs| hs.iter())
    }
    /// What the walk of the thing of `s` read for its certificates.
    pub(crate) fn walk_under(&self, s: &crate::sync::Unit) -> Option<&Arc<Walk>> {
        self.certified.walk.get(s)
    }
    pub(crate) fn claim_keys(&mut self) -> &mut crate::sync::ClaimKeys {
        &mut self.claim_keys
    }
    /// Commit `c`'s openings not yet written beside it.
    pub(crate) fn openings(&self, c: &CommitId) -> opened::Rows {
        self.openings.get(c).cloned().unwrap_or_default()
    }
}

