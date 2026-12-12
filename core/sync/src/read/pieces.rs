//! The pieces followed under each S (spec/sync-judgement.md §1): every piece the must-hold bodies
//! here link, one `Effects` key per (S, piece blob), each judged on its own (`judge::piece`). A
//! piece acts while something links it: a must-hold body (its roots) or an acting node one step
//! above. A node is immutable, so a body sharing most of its tree with one followed already
//! adds only its new nodes: a small edit to a large value judges the pieces it wrote, not its
//! tree. Keyed by blob, not link: an edit's new node may link a reused chunk by another link,
//! the same blob.
//!
//! A held piece nothing links any more stays followed, dormant (judged as it moves, acting on
//! nothing), until its blob is released here: a reader that holds an edit's body before its new
//! nodes drops the old tree and takes it up again as they arrive, without judging it again.
//! Bound: one key per held piece some must-hold body under S linked here; a restart follows only
//! what must-hold bodies link.

use super::judge::{Act, PieceJudged};
use crate::types::Unit;
use osis_base::memo::{Effects, Stamped, Verdicts};
use osis_base::{BlobId, CommitId};
use osis_engine::sync::BodyId;
use osis_engine::sync::PieceLink;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// What links a piece under S.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Linker {
    /// A must-hold body, and whether its pieces are repaired (an own body).
    Body { c: BodyId, repairs: bool },
    /// An acting node one step above.
    Node(BlobId),
}

/// One followed piece: the link it is walked by (the first that linked it), what links it (none:
/// dormant), and its last judgement.
#[derive(Clone, Debug, PartialEq)]
struct Linked {
    link: PieceLink,
    by: BTreeSet<Linker>,
    judged: Option<PieceJudged>,
}

impl Linked {
    /// What the piece calls for: an acting one's judgement's acts, a dormant one's none.
    fn calls(&self) -> BTreeSet<Act> {
        match &self.judged {
            Some(j) if !self.by.is_empty() => j.acts.clone(),
            _ => BTreeSet::new(),
        }
    }
    fn kids(&self) -> Arc<Vec<PieceLink>> {
        self.judged.as_ref().map(|j| j.kids.clone()).unwrap_or_default()
    }
    fn lost(&self) -> bool {
        self.judged.as_ref().is_some_and(|j| j.acts.iter().any(|a| matches!(a, Act::Repair(_))))
    }
}

pub(crate) type Key = (Unit, BlobId);

/// Acts of pieces, each by the piece it is of.
pub(crate) type PieceActs = Vec<(Key, Act)>;

/// Per own body, its lost pieces to repair in one commit.
pub(crate) type Repairs = BTreeMap<CommitId, BTreeSet<BlobId>>;

#[derive(Clone)]
pub(crate) struct Pieces {
    pub judged: Effects<Key, PieceJudged>,
    linked: Stamped<Key, Linked>,
    /// What each followed piece calls for (`Linked::calls`), judged as its row moves (judged,
    /// woken or gone dormant).
    calls: Verdicts<Key, BTreeSet<Act>>,
    /// The acts taken on each piece since it last woke: the held state `calls` is kept to.
    done: BTreeMap<Key, BTreeSet<Act>>,
    /// Lost pieces a linker joined since the last `acts`: repaired in the bodies over them.
    relinked: BTreeSet<Key>,
    /// Per own repair body linking pieces, the blobs it encrypted afresh: never repaired by way
    /// of it.
    fresh: BTreeMap<(Unit, BodyId), Arc<BTreeSet<BlobId>>>,
    /// Acts taken of pieces no longer followed since the last `acts`: called for no more.
    gone: Vec<(Key, Act)>,
}

impl Default for Pieces {
    fn default() -> Self {
        let linked = Stamped::named("read: pieces linked");
        let calls = Verdicts::new("read: pieces' acts", 0, linked.feed(), linked.removals());
        Pieces { judged: Effects::new("read: pieces"), linked, calls, done: BTreeMap::new(), relinked: BTreeSet::new(), fresh: BTreeMap::new(), gone: Vec::new() }
    }
}

impl Pieces {
    /// Body `c`'s links moved from `was` (roots, repairs) to `now`: what it links under S follows;
    /// `fresh`: what it encrypted afresh as a repair.
    pub fn body(&mut self, s: &Unit, c: &BodyId, was: (&[PieceLink], bool), now: (&[PieceLink], bool), fresh: &Arc<BTreeSet<BlobId>>) {
        if fresh.is_empty() || now.0.is_empty() {
            self.fresh.remove(&(*s, *c));
        } else {
            self.fresh.insert((*s, *c), fresh.clone());
        }
        if was == now {
            return;
        }
        let (old, new) = (Linker::Body { c: *c, repairs: was.1 }, Linker::Body { c: *c, repairs: now.1 });
        for p in now.0 {
            self.link(s, p, new);
        }
        let kept: BTreeSet<BlobId> = now.0.iter().map(PieceLink::blob).collect();
        for p in was.0 {
            if old != new || !kept.contains(&p.blob()) {
                self.unlink((*s, p.blob()), old);
            }
        }
    }

    /// How many pieces are followed, acting or dormant.
    pub fn followed(&self) -> usize {
        self.linked.len()
    }

    /// The link followed piece `k` is walked by (`None`: not followed; a key dropped while due is
    /// not judged).
    pub fn link_of(&self, k: &Key) -> Option<PieceLink> {
        self.linked.get(k).map(|e| e.link)
    }

    /// A settled piece: an acting one's kids follow what lies below it; a dormant one no longer
    /// held is dropped.
    pub fn settled(&mut self, k: &Key, now: PieceJudged) {
        let Some(mut e) = self.linked.get(k).cloned() else { return };
        let was = e.kids();
        let held = now.held;
        e.judged = Some(now);
        self.linked.update_fed(*k, |_| Some(e.clone()));
        if e.by.is_empty() {
            if !held {
                self.forget(k);
            }
            return;
        }
        let kids = e.kids();
        if was == kids {
            return;
        }
        let by = Linker::Node(k.1);
        for p in kids.iter() {
            self.link(&k.0, p, by);
        }
        let kept: BTreeSet<BlobId> = kids.iter().map(PieceLink::blob).collect();
        for p in was.iter().filter(|p| !kept.contains(&p.blob())) {
            self.unlink((k.0, p.blob()), by);
        }
    }

    /// `by` links piece `p` under S: followed from now on; a dormant one wakes, and what lies below
    /// it with it.
    fn link(&mut self, s: &Unit, p: &PieceLink, by: Linker) {
        let mut todo = vec![(*p, by)];
        while let Some((p, by)) = todo.pop() {
            let k = (*s, p.blob());
            let mut e = self.linked.get(&k).cloned().unwrap_or_else(|| Linked { link: p, by: BTreeSet::new(), judged: None });
            if e.judged.is_none() && e.by.is_empty() {
                self.judged.want(k);
            }
            let woke = e.by.is_empty();
            if !e.by.insert(by) {
                continue;
            }
            if e.lost() {
                self.relinked.insert(k);
            }
            if woke {
                todo.extend(e.kids().iter().map(|kid| (*kid, Linker::Node(k.1))));
            }
            self.linked.update_fed(k, |_| Some(e));
        }
    }

    /// `by` no longer links `k`: a piece nothing links goes dormant (dropped if not held), and so,
    /// in turn, what lies below it.
    fn unlink(&mut self, k: Key, by: Linker) {
        let mut todo = vec![(k, by)];
        while let Some((k, by)) = todo.pop() {
            let Some(mut e) = self.linked.get(&k).cloned() else { continue };
            if !e.by.remove(&by) {
                continue;
            }
            let dormant = e.by.is_empty();
            let held = e.judged.as_ref().is_some_and(|j| j.held);
            if dormant {
                todo.extend(e.kids().iter().map(|p| ((k.0, p.blob()), Linker::Node(k.1))));
            }
            self.linked.update_fed(k, |_| Some(e));
            if dormant && !held {
                self.forget(&k);
            }
        }
    }

    /// Piece `k` is followed no more: the acts taken on it are called for no more.
    fn forget(&mut self, k: &Key) {
        self.linked.remove_fed(k);
        self.gone.extend(self.done.remove(k).into_iter().flatten().map(|a| (*k, a)));
        self.judged.unwant(k);
    }

    /// What the pieces newly call for (an acting piece's acts not taken since it woke) and no
    /// longer call for (`calls` against `done`), with the pieces of each own body over a lost
    /// one to repair (spec/sync-store.md §1 Repair: a body's pieces in one commit; again when a
    /// body comes to link one already lost).
    pub fn acts(&mut self) -> (PieceActs, PieceActs, Repairs) {
        let mut out = Vec::new();
        let mut gone = std::mem::take(&mut self.gone);
        let mut lost = std::mem::take(&mut self.relinked);
        let mut cx = (&self.linked, &self.done);
        let empty = BTreeSet::new();
        let due = self.calls.due(&mut cx, |(l, _), k| l.contains_key(k), |(l, _), k| l.get(k).map(Linked::calls).unwrap_or_default(), |(_, d), k, v| d.get(k).unwrap_or(&empty) == v);
        for k in due {
            let Some(now) = self.calls.verdict(&k) else { continue };
            let done = self.done.remove(&k).unwrap_or_default();
            for a in now.difference(&done) {
                match a {
                    Act::Repair(_) => drop(lost.insert(k)),
                    a => out.push((k, a.clone())),
                }
            }
            gone.extend(done.difference(&now).map(|a| (k, a.clone())));
            if !now.is_empty() {
                self.done.insert(k, now);
            }
        }
        (out, gone, self.repairs(&lost))
    }

    /// The pieces of `lost` to repair, per own body over them, but a repair's over what it
    /// encrypted afresh.
    fn repairs(&self, lost: &BTreeSet<Key>) -> Repairs {
        let mut out = Repairs::new();
        for k in lost {
            let mut seen = BTreeSet::new();
            let mut todo = vec![*k];
            while let Some(at) = todo.pop() {
                if !seen.insert(at) {
                    continue;
                }
                for by in self.linked.get(&at).map(|e| &e.by).into_iter().flatten() {
                    match by {
                        Linker::Body { c, repairs: true } if !self.fresh.get(&(at.0, *c)).is_some_and(|f| f.contains(&k.1)) => drop(out.entry(c.commit).or_default().insert(k.1)),
                        Linker::Body { .. } => {}
                        Linker::Node(b) => todo.push((at.0, *b)),
                    }
                }
            }
        }
        out
    }
}
