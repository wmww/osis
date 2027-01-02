//! The linked blobs of a body (spec/sync-judgement.md §1: the chunk, tree-node and page blobs its
//! deltas link and the chunk trees of its header lists given by link go under every unit the
//! body does, as the same blobs, open where the body is a role entry, else with a filler wrap), one step at a time: a body's roots
//! (`Engine::piece_roots`), then what lies one step below each held node (`Engine::piece_below`).
//! A node is immutable (content-addressed), so what lies below it is a memo over whether it is
//! held alone: a body sharing most of its tree with another reads only its new nodes.

use crate::sync::{PartSet, Unit, Wrap};
use crate::engine::Engine;
use crate::error::Result;
use osis_base::memo::Memo;
use osis_base::{BlobId, CommitId, Link, Role, Tid};
use osis_crypto::Secret32;
use std::sync::Arc;

/// One link to a piece: the link, the thing whose dedup secret checks its content hash (none: a
/// header list's tree, checked by its commit), whether it is known to be a chunk, and the thing whose role commit
/// links it, where one does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PieceLink {
    link: Link,
    thing: Option<Tid>,
    leaf: bool,
    role: Option<Tid>,
}

impl PieceLink {
    pub fn new(link: Link, thing: Option<Tid>, leaf: bool) -> PieceLink {
        PieceLink { link, thing, leaf, role: None }
    }

    /// Its blob's key in the clear, where it goes under `u` with a role entry (spec/sync-store.md §2 Wraps).
    pub fn open_wrap(&self, u: &Unit) -> Option<Wrap> {
        let open = self.role.is_some_and(|t| Some(t) == u.tid());
        open.then(|| Wrap::Open(osis_crypto::open_wrap(&Secret32::from_bytes(self.link.key), 0)))
    }

    pub fn blob(&self) -> BlobId {
        self.link.blob
    }
}

impl Engine {
    /// The links of the body of held commit `c` made of `parts`, through the memo.
    pub fn piece_roots(&mut self, c: &CommitId, parts: &PartSet) -> Result<Arc<Vec<PieceLink>>> {
        let k = (*c, parts.clone());
        Memo::get_in(self, |e| &e.core.units.piece_roots, &k, |e| e.piece_roots_read(&k.0, &k.1).map(Arc::new))
    }

    fn piece_roots_read(&mut self, c: &CommitId, parts: &PartSet) -> Result<Vec<PieceLink>> {
        let c = *c;
        let parts = parts.clone();
        self.read(|tx| {
            let Some(m) = tx.core.ix.commits.get(&c) else { return Ok(Vec::new()) };
            let held: Vec<(usize, Tid)> = parts.iter().copied().filter(|ai| m.holds(*ai)).filter_map(|ai| Some((ai, m.header.aspects.get(ai)?.tid))).collect();
            let mut out: Vec<PieceLink> = osis_commit::ListField::ALL.into_iter().filter_map(|f| m.header.links.get(f).copied()).map(|l| PieceLink::new(l, None, false)).collect();
            let role = m.header.role.is_some().then(|| m.header.aspects.first().map(|a| a.tid)).flatten();
            for (ai, t) in held {
                out.extend(crate::retention::freed::part_links(tx, &c, ai)?.into_iter().map(|l| PieceLink::new(l, Some(t), false)));
            }
            out.iter_mut().for_each(|p| p.role = role);
            out.sort_unstable();
            out.dedup();
            Ok(out)
        })
    }

    /// The role by which this node may write a value linking `p` again (`relink`): none where it may not now.
    pub fn repairs(&self, p: &PieceLink) -> Option<Role> {
        p.thing.and_then(|t| self.judged(|st| st.writes_as(&t)))
    }

    /// What lies one step below piece `p` (`Engine::piece_below`), through the memo.
    pub fn piece_below(&mut self, p: &PieceLink) -> Result<Option<Arc<Vec<PieceLink>>>> {
        Memo::get_in(self, |e| &e.core.units.pieces_below, p, |e| e.piece_below_read(p))
    }

    fn piece_below_read(&mut self, p: &PieceLink) -> Result<Option<Arc<Vec<PieceLink>>>> {
        let p = *p;
        self.read(|tx| {
            if !tx.blobs.held(&p.link.blob)? {
                return Ok(None);
            }
            if p.leaf {
                return Ok(Some(Arc::default()));
            }
            let Some(bytes) = tx.blobs.get(&p.link.blob)? else { return Ok(Some(Arc::default())) };
            osis_base::costs::count("pieces: nodes decoded", 1);
            let dedup = p.thing.and_then(|t| tx.core.dedup(&t));
            let kids = match crate::engine::large::kids_of(dedup.as_ref(), &crate::engine::large::opens(&p.link), &bytes) {
                Some((leaf, kids)) => kids.into_iter().map(|k| PieceLink { role: p.role, ..PieceLink::new(k, p.thing, leaf) }).collect(),
                None => Vec::new(),
            };
            Ok(Some(Arc::new(kids)))
        })
    }
}
