//! Blobs of commits as this node opened or sealed them (`bodies`), the key each part came under
//! (`opened`), what a body links (`pieces`), the marks a body's judgement moves by (`ground`), what a unit
//! carries of a commit (`units`, followed as `rows`), what judges it (`facts`), and this node's own (`own`).

pub(crate) mod bodies;
pub(crate) mod facts;
pub(crate) mod ground;
pub(crate) mod opened;
pub(crate) mod own;
pub(crate) mod pieces;
pub(crate) mod rows;
pub(crate) mod units;

use osis_base::CommitId;
use osis_base::memo::Memo;
use std::collections::BTreeMap;
use std::sync::Arc;

crate::engine::declare::derived! {
/// What each unit carries, as derived.
pub(crate) struct Carried {
    /// `Engine::piece_below` per piece link: a node's links, decoded once while held.
    pieces_below: Memo<crate::sync::PieceLink, Option<Arc<Vec<crate::sync::PieceLink>>>> = "pieces: below",
    /// `Engine::piece_roots` per (commit, parts): a body's links, decoded once while held.
    piece_roots: Memo<(CommitId, crate::sync::PartSet), Arc<Vec<crate::sync::PieceLink>>> = "pieces: roots",
    /// What each unit carries of each commit followed.
    pub(crate) rows: rows::Rows,
    /// `Engine::own_commits`, followed by what moved.
    pub(crate) own_commits: own::OwnCommits,
    /// What the parts of commits on their way in came under (`opened`).
    openings: BTreeMap<CommitId, opened::Under>,
}
}

/// A wrap's fetch order (spec/crypto.md §4 Order): 0 for a commit others are judged by or a purge
/// request, else the commit's `ts`.
pub fn fetch_order(h: &osis_commit::Header) -> u64 {
    let first = h.kind.is_role() || !h.purge.is_empty() || h.aspects.iter().any(|a| matches!(a.ak.as_str(), "created.0" | "retention^.0"));
    if first { 0 } else { h.ts.to_u64().max(1) }
}

impl Carried {
    /// What the parts of commit `c` come under, until its ingest.
    pub(crate) fn came_under(&mut self, c: CommitId, under: opened::Under) {
        self.openings.entry(c).or_default().extend(under);
    }
}
