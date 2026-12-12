//! Freed sets (spec/sync-compaction.md §1 freed links): a dropped body's links (its values' tree
//! roots and its pages) join a per-thing set, local only, before the body goes. Each link is a
//! verdict (`judge`, a table of stratum 5 over the rows, `Indexes::freed_rows`), judged again as
//! what it reads moves, against the sources of its thing held now (bodies and live states, their
//! counted reach `tree_refs::Reaches`, counted first at the transaction's end): one a held source
//! reaches leaves the set, kept; one no held source reaches is freed: an interior node's links
//! join the set (a node is immutable, so a linked node's whole subtree stays linked and the walk
//! stops at shared nodes), its bytes go here, and a writer of the thing deletes it at every peer
//! holding an entry of it (`Indexes::freed`, what sync reads), until it leaves the set
//! (`Engine::freed_done`). A judgement needing a node blob not held (one of a held source's tree,
//! or a freed node's own) waits until it is: its hold is a read of the verdict.
//!
//! A link judged freed keeps no key here: what it needs to delete (its blob ID) stays, so a
//! dropped body's pieces are unopenable from the store at the end of the drop's transaction
//! (spec/sync-compaction.md §1 freed links), where the table acts. A link waiting for a node
//! blob keeps its key until it is walked.
//!
//! A held blob is checked against its link first: one that does not open under the link's key, or
//! whose prefix salt is not the piece salt of this thing's dedup secret and that key, is no piece
//! of this thing by this link (a link to another thing's piece), so its bytes stay and it is not
//! walked or deleted (`piece_of`). A chunk not held is judged without its bytes: a judged row
//! keeps, as its link's salt, the piece salt its thing gives it, which every delete of it names,
//! so a store deletes only a blob bearing it, and bytes held later that do not bear it end the
//! row (`Engine::freed_link`).
//!
//! Rows: `fl/` + blob ID + tid, in the class of the body that freed them (a memory commit's are
//! memory rows, gone at a restart as the pieces are).

use crate::engine::judge::Judge;
use crate::engine::records::{self, Rd, Wr};
use crate::engine::{Engine, State, Tx};
use crate::error::{Error, Result};
use osis_base::memo::Verdicts;
use osis_base::{Ak, BlobId, CommitId, Link, Tid, Value};
use osis_store::Shred;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Whether blob `bytes` is a piece of the thing whose dedup secret is `dedup` by `link`: it opens
/// under the link's key and its prefix salt is the piece salt of that secret and key
/// (spec/crypto.md §5). Else (a link to another thing's piece, or no secret known) it is no piece
/// of the thing by that link (spec/sync-compaction.md §1 Freed links).
// Invariant: a node drops a blob through a thing's freed link only when the blob is that
// thing's piece. The salt is fixed by the blob's writer, under the dedup secret of the thing it
// framed the blob for, and the blob ID covers it: a writer of t1 linking t2's blob, however it
// forges the link (content hash, salt), cannot make the blob's salt t1's.
fn piece_of(dedup: Option<&osis_crypto::Secret32>, bytes: &[u8], link: &Link) -> bool {
    let Some(d) = dedup else { return false };
    osis_blob::open(bytes, &osis_crypto::Secret32::from_bytes(link.key)).is_ok_and(|(p, _)| *p.salt() == osis_crypto::piece_salt(d, &link.key))
}

/// One freed link of a thing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Freed {
    pub tid: Tid,
    pub link: Link,
    /// Known to be a chunk (a level-1 node's child): judged without its bytes.
    leaf: bool,
    /// Judged freed: walked, its bytes gone here, its key gone.
    judged: bool,
    memory: bool,
}

impl Freed {
    fn new(tid: Tid, link: Link, leaf: bool, memory: bool) -> Freed {
        Freed { tid, link, leaf, judged: false, memory }
    }

    fn row(&self) -> (BlobId, Tid) {
        (self.link.blob, self.tid)
    }

    fn encode(&self) -> Vec<u8> {
        let flags = u8::from(self.leaf) | u8::from(self.judged) << 1 | u8::from(self.memory) << 2;
        Wr::new().u8(flags).raw(&osis_base::encode(&Value::Link(Box::new(self.link)))).take()
    }

    fn decode(k: &[u8], v: &[u8]) -> Result<Freed> {
        let mut r = Rd::new(k);
        let _blob: [u8; 32] = r.arr()?;
        let tid = r.tid()?;
        let mut r = Rd::new(v);
        let flags = r.u8()?;
        let rest = r.rest();
        let Ok(Value::Link(link)) = osis_base::decode(rest, &osis_base::Limits::new(8, rest.len())) else { return Err(Error::Corrupt("freed link")) };
        Ok(Freed { tid, link: *link, leaf: flags & 1 != 0, judged: flags & 2 != 0, memory: flags & 4 != 0 })
    }
}

fn key(b: &BlobId, t: &Tid) -> Vec<u8> {
    [records::FREED, &b.0, t.as_bytes()].concat()
}

/// Removes row `(b, t)`, shredded, with its index entries.
fn remove_row(tx: &mut Tx<'_>, b: &BlobId, t: &Tid) -> Result<()> {
    let Some(f) = tx.core.ix.freed_rows.remove(&(*b, *t)) else { return Ok(()) };
    tx.in_class(f.memory, |tx| Ok(tx.txn.remove_local(&key(b, t), Shred::Yes)?))?;
    tx.core.ix.freed_on.remove(t, b);
    tx.core.ix.freed.remove(&(*b, *t));
    Ok(())
}

/// Writes row `f`: a row a link's blob key may have been committed in (one waiting for a node
/// blob) is overwritten and removed shredded (spec/history.md §8: a dropped body's keys go).
fn put(tx: &mut Tx<'_>, f: Freed) -> Result<()> {
    tx.in_class(f.memory, |tx| Ok(tx.txn.put_local(&key(&f.link.blob, &f.tid), &f.encode(), Shred::Yes)?))?;
    tx.core.ix.freed_on.insert(f.tid, f.link.blob);
    tx.core.ix.freed_rows.insert(f.row(), Arc::new(f));
    Ok(())
}

/// Loads the rows into `Indexes::freed_rows` (an open or reload), each walked one into
/// `Indexes::freed` as it was left: the table judges each again.
pub(crate) fn load(tx: &mut Tx<'_>) -> Result<()> {
    let rows = tx.scan_rows(records::FREED, |k, v| Freed::decode(k, &v))?;
    for f in rows {
        let f = Arc::new(f);
        if f.judged {
            tx.core.ix.freed.insert(f.row(), f.clone());
        }
        tx.core.ix.freed_on.insert(f.tid, f.link.blob);
        tx.core.ix.freed_rows.insert(f.row(), f);
    }
    Ok(())
}

/// The links part `ai` of held commit `c` holds: its delta's tree roots and pages, or, held as its
/// leftover, the leftover's values' roots.
pub(crate) fn part_links(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<Vec<Link>> {
    let Some(m) = tx.core.ix.commits.get(c) else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    if m.stripped(ai) {
        let Some((t, ak)) = m.header.aspects.get(ai).map(|a| (a.tid, a.ak.clone())) else { return Ok(out) };
        if let Some(l) = super::leftover::get(tx, &t, &ak, c, ai)? {
            l.fragment.values(&mut |v| crate::engine::large::links_in(v, &mut out));
        }
    } else if let Some(blob) = tx.commit_for_parts(c, &|x| x == ai)?
        && let Some(p) = blob.part(ai)
    {
        out = crate::engine::large::delta_roots(&p.delta);
    }
    out.sort_unstable_by_key(|l| l.blob);
    out.dedup_by_key(|l| l.blob);
    Ok(out)
}

/// Part `ai` of `c` drops (or its delta goes, held on as its leftover): the links it holds join
/// its thing's freed set first, judged at the transaction's end. A link already in the set stays
/// as it is.
pub(crate) fn free_part(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<()> {
    let Some(m) = tx.core.ix.commits.get(c).cloned() else { return Ok(()) };
    let Some(a) = m.header.aspects.get(ai) else { return Ok(()) };
    let (tid, memory) = (a.tid, m.view.memory);
    for link in part_links(tx, c, ai)? {
        add(tx, Freed::new(tid, link, false, memory))?;
    }
    Ok(())
}

/// Adds `f` unless its piece is in the set already.
fn add(tx: &mut Tx<'_>, f: Freed) -> Result<()> {
    if tx.core.ix.freed_rows.contains_key(&f.row()) {
        return Ok(());
    }
    put(tx, f)
}

/// What a freed link's verdict says of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fate {
    /// A held source of its thing reaches it, or it is no piece of its thing by its link: it
    /// leaves the set.
    Leaves,
    /// Its judgement needs a node blob not held: a held source's tree is not whole here (or not
    /// counted yet), or it is a node not held. Not deleted meanwhile.
    Waits,
    /// Freed and not walked yet: walked now.
    Walk,
    /// Freed, walked: deleted wherever an entry of it is.
    Freed,
}

/// The table's place in the fixed order (`memo::Verdicts`): after the reach table, whose counts
/// it reads (`tree_refs::STRATUM`).
pub(crate) const STRATUM: u8 = 5;

/// The freed table (`Tables::freed`): each freed link's fate.
pub(crate) type Table = Verdicts<(BlobId, Tid), Fate>;

/// A new table, its subjects the keys of `Indexes::freed_rows`.
pub(crate) fn table(rows: &crate::engine::maps::JMap<(BlobId, Tid), Arc<Freed>>) -> Table {
    Verdicts::new("freed", STRATUM, rows.feed(), rows.removals())
}

/// The fate of freed link `k` (the module doc), from its row, its thing's counted reach
/// (`tree_refs::Reaches`, counted at the transaction's end before this table judges) and the
/// held blob it names.
fn judge(j: &mut Judge<'_, '_>, k: &(BlobId, Tid)) -> Fate {
    // scale checks: judged only as what it reads moves
    osis_base::costs::count("freed: judged", 1);
    let st = j.st();
    let (b, t) = k;
    let Some(f) = st.ix.freed_rows.get(k).cloned() else { return Fate::Leaves };
    // no dedup secret: nothing is a piece of the thing by any link
    let Some(d) = st.dedup(t) else { return Fate::Leaves };
    // what a held source links below a node not held is unknown: every link of the thing waits
    if st.reach.missing(t).is_none_or(|m| !m.is_empty()) {
        return Fate::Waits;
    }
    if st.reach.links(t, b) {
        return Fate::Leaves;
    }
    if f.judged {
        return Fate::Freed;
    }
    match j.blob(b) {
        Ok(Some(bytes)) if piece_of(Some(&d), &bytes, &f.link) => Fate::Walk,
        Ok(Some(_)) => Fate::Leaves,
        // a chunk not held is judged without its bytes: what deletes it names this thing's piece
        // salt, which another thing's blob does not bear
        Ok(None) if f.leaf => Fate::Walk,
        Ok(None) | Err(_) => Fate::Waits,
    }
}

/// Whether the held state agrees with fate `v` of row `k`: it is in the set as sync deletes it
/// (`Indexes::freed`) exactly while freed and walked.
fn agrees(st: &State, k: &(BlobId, Tid), v: &Fate) -> bool {
    let row = st.ix.freed_rows.get(k);
    let deleted = st.ix.freed.contains_key(k);
    match v {
        Fate::Leaves => row.is_none(),
        Fate::Waits => !deleted,
        Fate::Walk => false,
        Fate::Freed => row.is_some_and(|f| f.judged) && deleted,
    }
}

/// Acts on every freed link whose fate the held state disagrees with: the counts first
/// (`tree_refs::settle`), then the rows, until no fate is due (a walk's links join the set and
/// are judged in turn). Costs the rows judged and the walk of the nodes they free, plus the
/// counts' moves.
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<()> {
    crate::engine::tree_refs::settle(tx)?;
    let mut guard = osis_base::loop_guard::LoopGuard::new("retention::freed::settle (the links a walk adds)");
    loop {
        let Some(mut t) = tx.core.tables.freed.take() else { return Ok(()) };
        if !t.may_be_due() {
            tx.core.tables.freed = Some(t);
            return Ok(());
        }
        let keys = t.due(tx, |tx, k| tx.core.ix.freed_rows.contains_key(k), |tx, k| judge(&mut Judge::of(tx), k), |tx, k, v| agrees(&tx.core.st, k, v));
        let memory_only = tx.txn.is_memory();
        let out: Vec<((BlobId, Tid), Fate)> = keys.into_iter().filter(|k| !memory_only || tx.core.ix.freed_rows.get(k).is_some_and(|f| f.memory)).filter_map(|k| t.verdict(&k).map(|v| (k, v))).collect();
        tx.core.tables.freed = Some(t);
        if out.is_empty() {
            return Ok(());
        }
        let rows = tx.core.ix.freed_rows.len() as u64;
        guard.round(out.len() as u64, || (rows + 2, format!("{rows} freed links")));
        for (k, v) in out {
            act(tx, &k, v)?;
        }
    }
}

/// Makes row `k` agree with fate `v`.
fn act(tx: &mut Tx<'_>, k: &(BlobId, Tid), v: Fate) -> Result<()> {
    let Some(f) = tx.core.ix.freed_rows.get(k).cloned() else { return Ok(()) };
    match v {
        Fate::Leaves => remove_row(tx, &k.0, &k.1),
        Fate::Waits => {
            tx.core.ix.freed.remove(k);
            Ok(())
        }
        Fate::Freed => {
            tx.core.ix.freed.insert(*k, f);
            Ok(())
        }
        Fate::Walk => walk(tx, (*f).clone()),
    }
}

/// Walks freed link `f`: a node's links join the set, its bytes go here, and it keeps no key,
/// only its thing's piece salt (spec/sync-compaction.md §1: freed, the node keeps its blob ID).
fn walk(tx: &mut Tx<'_>, mut f: Freed) -> Result<()> {
    // counted: tests read how much a deletion walks in all
    osis_base::costs::count("freed: walked", 1);
    let t = f.tid;
    let Some(d) = tx.core.dedup(&t) else { return Ok(()) };
    if let Some(bytes) = tx.blobs.get(&f.link.blob)? {
        if !f.leaf
            && let Some((leaf, links)) = crate::engine::large::kids_of(Some(&d), &crate::engine::large::opens(&f.link), &bytes)
        {
            for link in links {
                add(tx, Freed::new(t, link, leaf, f.memory))?;
            }
        }
        tx.blobs.release(&f.link.blob, f.memory)?;
    }
    f.judged = true;
    f.link.salt = osis_crypto::piece_salt(&d, &f.link.key);
    f.link.key = [0; 32];
    let k = f.row();
    let f = Arc::new(f);
    put(tx, (*f).clone())?;
    tx.core.ix.freed.insert(k, f);
    Ok(())
}

/// The forgotten parts of things this node lost read access to (`retention::forget`): their
/// freed sets go (a party removed cannot delete), and of the pieces `roots` reach through held
/// node blobs, those no remaining source of their thing reaches and that are pieces of it by their
/// link (`piece_of`) are this node's to drop. The blobs to release.
/// `aspects`, `parts`: those forgotten, sources no more though still indexed meanwhile.
pub(crate) fn lost(tx: &mut Tx<'_>, things: &BTreeSet<Tid>, roots: BTreeMap<Tid, Vec<Link>>, aspects: &BTreeSet<(Tid, Ak)>, parts: &BTreeMap<CommitId, BTreeSet<usize>>) -> Result<BTreeSet<BlobId>> {
    for t in things {
        let blobs: Vec<BlobId> = tx.core.ix.freed_on.of(t).into_iter().copied().collect();
        for b in blobs {
            remove_row(tx, &b, t)?;
        }
    }
    let mut out = BTreeSet::new();
    for (t, mut todo) in roots {
        let dedup = tx.core.dedup(&t);
        let mut seen = BTreeSet::new();
        while !todo.is_empty() {
            todo.retain(|l| seen.insert(l.blob));
            let blobs: BTreeSet<BlobId> = todo.iter().map(|l| l.blob).collect();
            let refs = kept_refs(tx, &t, &blobs, aspects, parts)?;
            let mut next = Vec::new();
            for l in std::mem::take(&mut todo) {
                if refs.blobs.contains(&l.blob) || !refs.missing.is_empty() {
                    continue;
                }
                let Some(bytes) = tx.blobs.get(&l.blob)? else { continue };
                if !piece_of(dedup.as_ref(), &bytes, &l) {
                    continue;
                }
                if let Some((_, kids)) = crate::engine::large::kids_of(dedup.as_ref(), &crate::engine::large::opens(&l), &bytes) {
                    next.extend(kids);
                }
                out.insert(l.blob);
            }
            todo = next;
        }
    }
    Ok(out)
}

/// What the sources of `t` a lost-access forget keeps link among `blobs` (`tree_refs`): every
/// source but the forgotten `aspects`' states and the bodies all of whose held parts on `t` are
/// among the forgotten `parts` (still indexed while the forget runs).
pub(crate) fn kept_refs(tx: &mut Tx<'_>, t: &Tid, blobs: &BTreeSet<BlobId>, aspects: &BTreeSet<(Tid, Ak)>, parts: &BTreeMap<CommitId, BTreeSet<usize>>) -> Result<crate::engine::large::Trees> {
    use crate::engine::tree_refs::{Source, kept_refs_in, sources_of};
    let t = *t;
    let srcs = sources_of(tx, &t)?;
    let core = &*tx.core;
    let body_gone = |c: &CommitId| core.ix.commits.get(c).is_none_or(|m| m.view.aspects_on(&t).filter(|ai| m.holds(*ai)).all(|ai| parts.get(c).is_some_and(|w| w.contains(&ai))));
    let skip: BTreeSet<Source> = srcs
        .into_iter()
        .filter(|s| match s {
            Source::State(ak) => aspects.contains(&(t, ak.clone())),
            Source::Body(c) => body_gone(c),
        })
        .collect();
    kept_refs_in(tx, &t, blobs, &|s| skip.contains(s))
}

impl Engine {
    /// Freed links gone from every unit entry known here: they leave the set.
    pub fn freed_done(&mut self, done: &[(Tid, BlobId)]) -> Result<()> {
        if done.is_empty() {
            return Ok(());
        }
        self.run(|tx| {
            for (t, b) in done {
                remove_row(tx, b, t)?;
            }
            Ok(())
        })
    }

    /// Every freed link held (tests).
    #[cfg(test)]
    pub(crate) fn freed_links(&self) -> Vec<Freed> {
        self.core.ix.freed_rows.values().map(|f| (**f).clone()).collect()
    }

    /// The freed links sync deletes (tests: `Indexes::freed`).
    #[cfg(test)]
    pub(crate) fn freed_now(&self) -> BTreeSet<BlobId> {
        self.core.ix.freed.keys().map(|k| k.0).collect()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::Mutation;
    use crate::local_peer::LocalPeer;
    use osis_base::Ak;

    /// A peer holding thing `t`'s 1 MiB value written by three own replaces, each an edit
    /// reusing most of the last tree, so the first is covered by the two after it (droppable).
    fn three_replaces() -> (LocalPeer, Tid, Ak, Vec<CommitId>) {
        replaces_of(1 << 20)
    }

    /// `three_replaces` of a value of `n` bytes.
    fn replaces_of(n: usize) -> (LocalPeer, Tid, Ak, Vec<CommitId>) {
        let mut lp = LocalPeer::fresh(1, osis_base::Time(1_700_000_000_000));
        let me = lp.peers[0].engine.tid();
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, me);
        lp.peers[0].commit(m).unwrap();
        lp.hold(t);
        let a = Ak::new("x:b.0").unwrap();
        let mut x = vec![0u8; n];
        osis_crypto::RngCore::fill_bytes(&mut osis_crypto::SeededRng::from_u64(1), &mut x);
        let mut cs = Vec::new();
        for i in 0..3 {
            lp.advance(1000);
            x.splice(1000 * (i + 1)..1000 * (i + 1), [i as u8; 50]);
            let mut m = Mutation::new();
            m.set(t, &a, &Value::Bytes(x.clone())).unwrap();
            cs.push(lp.peers[0].commit(m).unwrap().unwrap());
        }
        (lp, t, a, cs)
    }

    /// A transaction that changes nothing: its end settles what moved outside one.
    fn settle(e: &mut Engine) {
        e.run(|_| Ok(())).unwrap();
    }

    /// The blobs part 0 of `c` reaches (its value's tree).
    fn tree(e: &mut Engine, t: &Tid, c: &CommitId) -> BTreeSet<BlobId> {
        let t = *t;
        e.run(|tx| {
            let roots = part_links(tx, c, 0)?;
            let dedup = tx.core.dedup(&t).unwrap();
            let mut out = crate::engine::large::Trees::default();
            crate::engine::large::tree_blobs(tx, &dedup, &roots, &mut out)?;
            assert!(out.missing.is_empty());
            Ok(out.blobs)
        })
        .unwrap()
    }

    // spec/sync-compaction.md §1 freed links: a dropped body's pieces no held source of its thing links
    // are freed (the walk follows its unshared nodes and stops at shared ones); none a held
    // body or the live state links is; and each is judged in the drop's transaction, its key gone.
    #[test]
    fn dropped_body_frees_exactly_its_unlinked_pieces() {
        let (mut lp, t, a, cs) = three_replaces();
        let e = &mut lp.peers[0].engine;
        let trees: Vec<BTreeSet<BlobId>> = cs.iter().map(|c| tree(e, &t, c)).collect();
        e.drop_body(&cs[0], &t, &a).unwrap();
        let want: BTreeSet<BlobId> = trees[0].iter().filter(|b| !trees[1].contains(b) && !trees[2].contains(b)).copied().collect();
        assert!(!want.is_empty() && want.len() < trees[0].len(), "an edit leaves some pieces, shares the rest");
        assert_eq!(e.freed_now(), want, "freed: the dropped body's pieces nothing held links");
        // judged in the drop's transaction: no key of a freed piece stays (spec/history.md §8 Dropping a body)
        assert!(e.freed_links().iter().all(|f| f.judged && f.link.key == [0; 32] && f.tid == t), "freed links on their thing keep no key");
        assert!(want.iter().all(|b| !e.holds_blob(b).unwrap()), "their bytes went");
        let done: Vec<(Tid, BlobId)> = want.iter().map(|b| (t, *b)).collect();
        e.freed_done(&done).unwrap();
        assert!(e.freed_links().is_empty());
        // a snapshot is a source by its links too (its frontiers are no values)
        let s1 = e.snapshot(&t, &a).unwrap().unwrap();
        assert_eq!(e.run(|tx| part_links(tx, &s1, 0)).unwrap().len(), 1, "a snapshot links its value's root");
    }

    // notes/decode-bounds.md (what a node holds is a small multiple of what it was sent): the
    // counted reach of a thing's trees keeps, per counted link, what opens it and its counts, and
    // per node read what opens its links: no `Link` (about 210 B) per entry, at any value size
    // (about 360 B per counted link here, 800 with a `Link` in each).
    #[test]
    fn a_counted_reach_holds_little_per_chunk() {
        let per_chunk = |n: usize| {
            let (mut lp, t, _, cs) = replaces_of(n);
            let e = &mut lp.peers[0].engine;
            e.core.reach.forget_all();
            let chunks = tree(e, &t, &cs[2]).len();
            e.tree_refs(&t, &BTreeSet::new()).unwrap();
            let (links, bytes) = e.core.reach.of(&t).unwrap().approx_bytes();
            assert!(links >= chunks, "every chunk counted");
            bytes / links
        };
        for n in [4 << 20, 8 << 20] {
            let b = per_chunk(n);
            assert!(b <= 400, "{b} B per counted link at {n} value bytes");
        }
    }

    // spec/sync-compaction.md §1 freed links (a judgment needs every node blob of the held sources'
    // trees): a held body's tree node not held blocks its thing's judgments; the transaction
    // that holds it judges them.
    #[test]
    fn a_held_sources_missing_node_waits() {
        let (mut lp, t, a, cs) = three_replaces();
        let e = &mut lp.peers[0].engine;
        let root = e.run(|tx| part_links(tx, &cs[1], 0)).unwrap()[0];
        let bytes = e.blob(&root.blob).unwrap().unwrap();
        e.run(|tx| tx.blobs.release(&root.blob, false)).unwrap();
        // a held source's node released (only a test does so): its counted trees are read anew
        e.core.reach.forget_all();
        e.drop_body(&cs[0], &t, &a).unwrap();
        assert!(e.freed_now().is_empty(), "nothing freed while a held tree is unknown");
        assert!(e.core.reach.missing(&t).unwrap().contains(&root.blob), "the node is missing");
        assert!(e.freed_links().iter().all(|f| !f.judged && f.link.key != [0; 32]), "a waiting link keeps its key");
        e.put_blobs(vec![(root.blob, bytes)]).unwrap();
        assert!(!e.freed_now().is_empty() && e.freed_links().iter().all(|f| f.judged), "judged once the node came");
    }

    // spec/sync-compaction.md §1 freed links (a held source's node not held blocks judgments until held): a
    // step, then a transaction, that held such a node, counted the tree under it and failed
    // leaves it missing: what was counted from the node goes with it.
    #[test]
    fn a_failed_step_forgets_what_it_counted_below_a_node_it_held() {
        let (mut lp, t, _, cs) = three_replaces();
        let e = &mut lp.peers[0].engine;
        let root = e.run(|tx| part_links(tx, &cs[1], 0)).unwrap()[0];
        let bytes = e.blob(&root.blob).unwrap().unwrap();
        e.run(|tx| tx.blobs.release(&root.blob, false)).unwrap();
        // a held source's node released (only a test does so): its counted trees are read anew
        e.core.reach.forget_all();
        let ask = BTreeSet::from([root.blob]);
        assert!(e.tree_refs(&t, &ask).unwrap().missing.contains(&root.blob), "not held: missing");
        let held_and_asked = |tx: &mut crate::engine::Tx<'_>| -> Result<()> {
            tx.store_blobs(vec![(root.blob, bytes.clone())])?;
            assert!(crate::engine::tree_refs::tree_refs_in(tx, &t, &ask)?.missing.is_empty(), "held: read");
            Err(crate::error::Error::BadInput("failed (tests)"))
        };
        e.run(|tx| {
            assert!(tx.step(crate::engine::Step::Part, held_and_asked).is_err());
            Ok(())
        })
        .unwrap();
        assert!(e.tree_refs(&t, &ask).unwrap().missing.contains(&root.blob), "a failed step's read went");
        assert!(e.run(held_and_asked).is_err());
        assert!(e.tree_refs(&t, &ask).unwrap().missing.contains(&root.blob), "a failed transaction's read went");
    }

    // spec/sync-compaction.md §1 freed links: a link judged freed whose judgment waits for a held
    // source's node (a co-writer's new tree not fetched yet) is not deleted meanwhile, and is
    // handed on again once the node comes (`Engine::freed_feed`), so its delete at peers is not
    // stranded.
    #[test]
    fn a_judged_link_waits_and_is_handed_on_again() {
        let (mut lp, t, a, cs) = three_replaces();
        let e = &mut lp.peers[0].engine;
        e.drop_body(&cs[0], &t, &a).unwrap();
        let freed = e.freed_now();
        assert!(!freed.is_empty());
        let root = e.run(|tx| part_links(tx, &cs[1], 0)).unwrap()[0];
        let bytes = e.blob(&root.blob).unwrap().unwrap();
        e.run(|tx| tx.blobs.release(&root.blob, false)).unwrap();
        // a held source's node released (only a test does so): its counted trees are read anew
        e.core.reach.forget_all();
        settle(e);
        assert!(e.freed_now().is_empty(), "judged links wait while a held tree is unknown");
        let mut feed = e.freed_feed();
        e.put_blobs(vec![(root.blob, bytes)]).unwrap();
        assert_eq!(e.freed_now(), freed, "judged again once the node came");
        let fed: BTreeSet<BlobId> = feed.added().into_iter().map(|k| k.0).collect();
        assert_eq!(fed, freed, "handed on so their units judge them again");
    }

    // spec/sync-compaction.md §1 freed links (one a held source's tree reaches leaves the set,
    // kept): a link judged freed that a body held later links again leaves the set, not deleted
    // at peers.
    #[test]
    fn a_freed_link_a_held_body_links_again_leaves() {
        let (mut lp, t, a, cs) = three_replaces();
        let e = &mut lp.peers[0].engine;
        let root = e.run(|tx| part_links(tx, &cs[0], 0)).unwrap()[0];
        let bytes: Vec<(BlobId, Vec<u8>)> = tree(e, &t, &cs[0]).into_iter().map(|b| (b, e.blob(&b).unwrap().unwrap())).collect();
        e.drop_body(&cs[0], &t, &a).unwrap();
        assert!(!e.freed_now().is_empty());
        // the dropped body's root linked again by a value of another aspect, its tree fetched again
        lp.advance(1000);
        let mut m = Mutation::new();
        m.set(t, &Ak::new("x:c.0").unwrap(), &Value::Link(Box::new(root))).unwrap();
        lp.peers[0].commit(m).unwrap();
        let e = &mut lp.peers[0].engine;
        assert!(e.freed_now().is_empty(), "nothing deleted while the linked tree is not held");
        e.put_blobs(bytes).unwrap();
        assert!(e.freed_now().is_empty() && e.freed_links().is_empty(), "every freed link left the set");
    }

    // notes/principles.md (check scaling), notes/engine-verdicts.md (a verdict judged only as
    // what it reads moves): with n freed links held, an edit of their thing on another aspect
    // judges the thing's count once and no freed link, at n and 10n.
    #[test]
    fn an_edit_beside_freed_links_judges_none() {
        let work = |n: usize| {
            let (mut lp, t, a, cs) = replaces_of(n);
            let e = &mut lp.peers[0].engine;
            e.drop_body(&cs[0], &t, &a).unwrap();
            assert!(!e.freed_now().is_empty());
            lp.advance(1000);
            osis_base::costs::take();
            let mut m = Mutation::new();
            m.set(t, &Ak::new("x:c.0").unwrap(), &Value::Int(1)).unwrap();
            lp.peers[0].commit(m).unwrap();
            let costs = osis_base::costs::take();
            let c = |k: &str| costs.iter().filter(|x| x.0 == k).map(|x| x.2).sum::<u64>();
            (lp.peers[0].engine.freed_links().len(), c("tree refs: things judged"), c("freed: judged"))
        };
        let ((rows, things, judged), (rows10, things10, judged10)) = (work(256 << 10), work(2560 << 10));
        assert!(rows > 0 && rows10 > 0, "freed links held");
        assert_eq!((things, judged), (1, 0), "at n");
        assert_eq!((things10, judged10), (1, 0), "at 10n");
    }

    /// A writer of t1 who reads t2 sets a t1 value to `forge(t2's value link, t1's dedup secret,
    /// t2's root plaintext)`, then replaces it twice and drops that body: asserts nothing of t2
    /// is freed, released or deleted, and t1's link kept nothing of t2 alive.
    fn copy_into_t1(forge: impl Fn(&Link, &osis_crypto::Secret32, &[u8]) -> Link) {
        let (mut lp, t2, a, _) = three_replaces();
        let e = &mut lp.peers[0].engine;
        let me = e.tid();
        let mut m = Mutation::new();
        let t1 = e.new_thing(&mut m, me);
        lp.peers[0].commit(m).unwrap();
        let e = &mut lp.peers[0].engine;
        let Some(Value::Link(l)) = e.get(&t2, &a).unwrap() else { panic!("t2 holds a large value") };
        let d1 = e.run(|tx| Ok(tx.core.dedup(&t1).unwrap())).unwrap();
        let (_, pt) = osis_blob::open(&e.blob(&l.blob).unwrap().unwrap(), &osis_crypto::Secret32::from_bytes(l.key)).unwrap();
        let l = forge(&l, &d1, &pt);
        let live = e.live_trees(&t2).unwrap().blobs;
        let mut cs = Vec::new();
        for v in [Value::Link(Box::new(l)), Value::Int(1), Value::Int(2)] {
            lp.advance(1000);
            let mut m = Mutation::new();
            m.set(t1, &a, &v).unwrap();
            cs.push(lp.peers[0].commit(m).unwrap().unwrap());
        }
        let e = &mut lp.peers[0].engine;
        assert_eq!(e.run(|tx| part_links(tx, &cs[0], 0)).unwrap(), vec![l], "t1's body links t2's root");
        e.drop_body(&cs[0], &t1, &a).unwrap();
        assert!(e.freed_now().is_empty(), "nothing of t2 freed under t1");
        assert!(e.freed_links().is_empty(), "the link leaves the set");
        assert!(live.iter().all(|b| e.holds_blob(b).unwrap()), "t2's tree held");
    }

    // spec/sync-compaction.md §1 freed links, spec/crypto.md §5 piece salt (a link is judged
    // under its own thing; a held blob not salted as that thing's is no piece of it): t2's link
    // copied verbatim
    #[test]
    fn a_link_copied_from_another_thing_frees_nothing() {
        copy_into_t1(|l, _, _| *l);
    }

    // spec/crypto.md §5 piece salt: t2's root linked with its content hash and salt forged under
    // t1's dedup secret, so the link checks as t1's by everything it carries; the blob's own salt
    // still marks it t2's
    #[test]
    fn a_link_forged_as_this_things_frees_nothing_of_another() {
        copy_into_t1(|l, d1, pt| {
            let (level, kids) = osis_blob::tree::parse_node(pt).unwrap();
            Link { hash: osis_blob::tree::node_hash(d1, level, &kids), salt: osis_crypto::piece_salt(d1, &l.key), ..*l }
        });
    }

    /// A writer of t1 who reads t2 frames a t1 tree node over the chunks of a level-1 node of
    /// t2's tree and writes it as a t1 value, then replaces it twice; a node holding that node
    /// but not the chunks drops that body and judges its links. The node, t1, and each chunk
    /// with its bytes.
    fn framed_over_unheld_chunks() -> (LocalPeer, Tid, Vec<(BlobId, Vec<u8>)>) {
        let (mut lp, t2, a, _) = three_replaces();
        let e = &mut lp.peers[0].engine;
        let me = e.tid();
        let mut m = Mutation::new();
        let t1 = e.new_thing(&mut m, me);
        lp.peers[0].commit(m).unwrap();
        let e = &mut lp.peers[0].engine;
        let Some(Value::Link(mut l)) = e.get(&t2, &a).unwrap() else { panic!("t2 holds a large value") };
        let kids = loop {
            let (_, pt) = osis_blob::open(&e.blob(&l.blob).unwrap().unwrap(), &osis_crypto::Secret32::from_bytes(l.key)).unwrap();
            let (level, kids) = osis_blob::tree::parse_node(&pt).unwrap();
            if level == 1 {
                break kids;
            }
            *l = kids[0].0;
        };
        let d1 = e.run(|tx| Ok(tx.core.dedup(&t1).unwrap())).unwrap();
        let key = osis_crypto::BlobKey::fresh(&mut osis_crypto::SeededRng::from_u64(9));
        let salt = osis_crypto::piece_salt(&d1, key.secret().expose());
        let prefix = osis_blob::Prefix::new(salt, None).unwrap();
        let (key, blob) = osis_blob::frame_under(key, &prefix, &osis_blob::tree::node_plaintext(1, &kids).unwrap()).unwrap();
        let id = osis_blob::blob_id(&blob);
        e.put_blobs(vec![(id, blob)]).unwrap();
        let forged = Link { hash: osis_blob::tree::node_hash(&d1, 1, &kids), blob: id, suite: osis_crypto::SUITE_1, key: *key.expose(), salt };
        let mut cs = Vec::new();
        for v in [Value::Link(Box::new(forged)), Value::Int(1), Value::Int(2)] {
            lp.advance(1000);
            let mut m = Mutation::new();
            m.set(t1, &a, &v).unwrap();
            cs.push(lp.peers[0].commit(m).unwrap().unwrap());
        }
        let e = &mut lp.peers[0].engine;
        let chunks: Vec<(BlobId, Vec<u8>)> = kids.iter().map(|(l, _)| (l.blob, e.blob(&l.blob).unwrap().unwrap())).collect();
        // not fetched here yet (only a test releases a live tree's pieces)
        e.run(|tx| {
            for (b, _) in &chunks {
                tx.blobs.release(b, false)?;
            }
            Ok(())
        })
        .unwrap();
        e.drop_body(&cs[0], &t1, &a).unwrap();
        assert!(e.freed_now().contains(&id), "t1's node freed");
        (lp, t1, chunks)
    }

    // spec/sync-compaction.md §1 freed links, spec/sync-store.md §6 Delete (a freed link's delete
    // names its thing's piece salt, taken only for a blob bearing it): a chunk not held is judged
    // freed without its bytes, and what deletes it names t1's piece salt, which t2's chunk does
    // not bear, however t1's node linked it
    #[test]
    fn an_unheld_chunk_of_another_thing_is_deleted_by_this_things_salt() {
        let (mut lp, t1, chunks) = framed_over_unheld_chunks();
        let e = &mut lp.peers[0].engine;
        for (b, bytes) in &chunks {
            let f = e.freed_link(b, &t1).unwrap().expect("judged freed without its bytes");
            assert_ne!(osis_blob::prefix_salt(bytes), Some(f.link.salt), "deleted by t1's piece salt, which t2's chunk does not bear");
        }
        // t2's live tree whole again for the index checks
        e.put_blobs(chunks).unwrap();
    }

    // spec/sync-compaction.md §1 freed links (a held blob not the thing's piece by its salt:
    // nothing goes through the link): the chunks' bytes held after the judgment deny the rows
    #[test]
    fn bytes_held_after_the_judgment_deny_another_things_piece() {
        let (mut lp, t1, chunks) = framed_over_unheld_chunks();
        let e = &mut lp.peers[0].engine;
        e.put_blobs(chunks.clone()).unwrap();
        for (b, _) in &chunks {
            assert!(e.freed_link(b, &t1).unwrap().is_none(), "t2's chunk held: no freed link of t1");
        }
    }

    // spec/sync-compaction.md §1 freed links (a piece goes once no held source of its thing links it): a
    // value of the thing links a live tree's root blob by a wrong key. The tree stays linked
    // whichever link to that blob is counted first (here the wrong one: its aspect sorts first,
    // counted afresh as at open).
    #[test]
    fn a_wrong_key_link_to_a_live_node_keeps_its_tree() {
        let (mut lp, t, a, _) = three_replaces();
        let e = &mut lp.peers[0].engine;
        let Some(Value::Link(l)) = e.get(&t, &a).unwrap() else { panic!("t holds a large value") };
        let tree = e.live_trees(&t).unwrap().blobs;
        assert!(tree.len() > 2, "a tree of nodes and chunks");
        let mut wrong = *l;
        wrong.key = [7; 32];
        let mut m = Mutation::new();
        m.set(t, &Ak::new("x:a.0").unwrap(), &Value::Link(Box::new(wrong))).unwrap();
        lp.peers[0].commit(m).unwrap();
        let e = &mut lp.peers[0].engine;
        e.core.reach.forget_all();
        assert_eq!(e.tree_refs(&t, &tree).unwrap().blobs, tree, "the live tree stays linked");
    }

    // spec/sync-compaction.md §1 freed links (the walk stops at shared nodes), notes/principles.md (check
    // scaling): dropping an edited version of a value frees what the edit replaced, flat in the
    // value's size; the freed set holds no more.
    #[test]
    fn an_edits_drop_frees_flat_in_value_size() {
        let freed = |n: usize| {
            let (mut lp, t, a, cs) = replaces_of(n);
            let e = &mut lp.peers[0].engine;
            e.drop_body(&cs[0], &t, &a).unwrap();
            e.freed_links().len()
        };
        let (small, big) = (freed(256 << 10), freed(2560 << 10));
        assert!(small > 0, "an edit frees some pieces");
        assert!(big <= small + 4, "freed links of an edit: {small} at n, {big} at 10n");
    }

    /// Peer 0 writes thing `t1` (and `t2`) and grants peer 1 read on both; `t2` holds a 1 MiB
    /// value, and `t1` holds `t1_value(t2's link)`. Then peer 1 is removed from `t1` and drops
    /// what it lost. How many blobs of `t1`'s tree peer 1 still holds, and whether it holds all
    /// of `t2`'s.
    fn lose_t1(t1_value: impl Fn(&Link) -> Value) -> (usize, bool) {
        use crate::flows::Lowering;
        use osis_base::Role;
        use osis_schema::core_types::Grant;
        let mut lp = LocalPeer::fresh(2, osis_base::Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (me, v) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid());
        let mut m = Mutation::new();
        let t1 = lp.peers[0].engine.new_thing(&mut m, me);
        let t2 = lp.peers[0].engine.new_thing(&mut m, me);
        lp.peers[0].commit(m).unwrap();
        lp.hold(t2);
        let read = Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None };
        for t in [t1, t2] {
            lp.hold(t);
            lp.peers[0].engine.grant(&t, &v, &read).unwrap();
        }
        lp.sync_all().unwrap();
        let a = Ak::new("x:b.0").unwrap();
        let mut x = vec![0u8; 1 << 20];
        osis_crypto::RngCore::fill_bytes(&mut osis_crypto::SeededRng::from_u64(1), &mut x);
        let mut m = Mutation::new();
        m.set(t2, &a, &Value::Bytes(x.clone())).unwrap();
        lp.peers[0].commit(m).unwrap();
        let Some(Value::Link(l2)) = lp.peers[0].engine.get(&t2, &a).unwrap() else { panic!("t2 holds a large value") };
        lp.advance(1000);
        let mut m = Mutation::new();
        m.set(t1, &a, &t1_value(&l2)).unwrap();
        lp.peers[0].commit(m).unwrap();
        lp.sync_all().unwrap();
        let tree1 = lp.peers[0].engine.live_trees(&t1).unwrap().blobs;
        let tree2 = lp.peers[0].engine.live_trees(&t2).unwrap().blobs;
        assert!(tree1.iter().chain(&tree2).all(|b| lp.peers[1].engine.holds_blob(b).unwrap()), "peer 1 holds both trees");
        lp.advance(1000);
        let removal = lp.peers[0].engine.lower(&t1, &Lowering { holder: v, new: None, retain: None }).unwrap().commits;
        for c in removal {
            let pk = lp.peers[0].engine.package(&c).unwrap().unwrap();
            lp.deliver(1, &pk).unwrap();
        }
        let e = &mut lp.peers[1].engine;
        e.role_duties().unwrap();
        assert_eq!(e.get(&t1, &a).unwrap(), None, "peer 1 forgot t1");
        assert_eq!(e.get_full(&t2, &a).unwrap(), Some(Value::Bytes(x)), "peer 1 reads t2");
        (tree1.iter().filter(|b| e.holds_blob(b).unwrap()).count(), tree2.iter().all(|b| e.holds_blob(b).unwrap()))
    }

    // spec/keys.md §15 Lost access, spec/sync-compaction.md §1 freed links (lost access drops the pieces the
    // forgotten parts reach that no remaining source links), with no node-sync: a reader removed
    // from t1 drops t1's own tree
    #[test]
    fn lost_access_drops_the_things_tree() {
        let mut y = vec![0u8; 1 << 20];
        osis_crypto::RngCore::fill_bytes(&mut osis_crypto::SeededRng::from_u64(2), &mut y);
        let (t1, t2) = lose_t1(|_| Value::Bytes(y.clone()));
        assert_eq!(t1, 0, "t1's tree dropped");
        assert!(t2, "t2's tree kept");
    }

    // spec/sync-compaction.md §1 freed links (a piece goes only by a link of its thing),
    // spec/crypto.md §5 piece salt, with no node-sync: t1's value is t2's link copied verbatim; a reader removed from t1
    // drops nothing of t2, though no source of t1 links it any more
    #[test]
    fn lost_access_keeps_another_things_piece_it_linked() {
        let (_, t2) = lose_t1(|l| Value::Link(Box::new(*l)));
        assert!(t2, "t2's tree kept whole");
    }
}
