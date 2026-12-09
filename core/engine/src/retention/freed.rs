//! Freed sets (spec/sync-compaction.md §1 freed links): a dropped body's links (its values' tree roots and
//! its pages) join a per-thing set, local only, before the body goes. Each link is judged when
//! its delete is sent, against the sources of its thing held then (bodies and live states,
//! `tree_refs`): one a held source reaches leaves the set, kept; one no held source reaches is
//! freed: an interior node's links join the set (a node is immutable, so a linked node's whole
//! subtree stays linked and the walk stops at shared nodes), node-sync drops its bytes here and
//! a writer of the thing deletes it at every peer holding an entry of it, then it leaves the set
//! (`Engine::freed_done`). A judgment needing a node blob not held waits for it (`wants`).
//!
//! A judged link keeps no key here: what it needs to delete (its blob ID) stays, so a dropped body's pieces are unopenable from the store at the end of the
//! drop's transaction (spec/sync-compaction.md §1 freed links), where every freed set that took links is
//! judged (`settle_due`). A link waiting for a node blob keeps its key until it is walked.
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

use crate::engine::records::{self, Rd, Wr};
use crate::engine::{Engine, Tx};
use crate::error::{Error, Result};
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
    /// Judged freed at least once: walked, its bytes gone here, kept out of the store.
    judged: bool,
    memory: bool,
}

impl Freed {
    fn new(tid: Tid, link: Link, leaf: bool, memory: bool) -> Freed {
        Freed { tid, link, leaf, judged: false, memory }
    }

    fn key(&self) -> Vec<u8> {
        key(&self.link.blob, &self.tid)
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

/// The `FREED_OF` row of `key(b, t)`.
fn key_of(b: &BlobId, t: &Tid) -> Vec<u8> {
    [records::FREED_OF, t.as_bytes(), &b.0].concat()
}

/// Removes row `(b, t)`, shredded, with its index entries.
fn remove_row(tx: &mut Tx<'_>, b: &BlobId, t: &Tid) -> Result<()> {
    tx.txn.remove_local(&key(b, t), Shred::Yes)?;
    tx.txn.remove_local(&key_of(b, t), Shred::Yes)?;
    tx.core.ix.freed.remove(&(*b, *t));
    Ok(())
}

/// A row a link's blob key may have been committed in (one waiting for a node blob) is
/// overwritten and removed shredded (spec/history.md §8: a dropped body's keys go).
/// A judged row is indexed (`Indexes::freed`): sync deletes it wherever an entry of it is.
fn put(tx: &mut Tx<'_>, f: &Freed) -> Result<()> {
    tx.in_class(f.memory, |tx| {
        tx.txn.put_local(&f.key(), &f.encode(), Shred::Yes)?;
        Ok(tx.txn.put_local(&key_of(&f.link.blob, &f.tid), &[], Shred::Yes)?)
    })?;
    if f.judged {
        tx.core.ix.freed.insert((f.link.blob, f.tid), Arc::new(f.clone()));
    }
    Ok(())
}

fn remove(tx: &mut Tx<'_>, f: &Freed) -> Result<()> {
    remove_row(tx, &f.link.blob, &f.tid)
}

/// Loads the judged rows into `Indexes::freed` (an open or reload).
pub(crate) fn load(tx: &mut Tx<'_>) -> Result<()> {
    for f in rows(tx, records::FREED)? {
        if f.judged {
            tx.core.ix.freed.insert((f.link.blob, f.tid), Arc::new(f));
        }
    }
    Ok(())
}

fn rows(tx: &mut Tx<'_>, prefix: &[u8]) -> Result<Vec<Freed>> {
    let out = tx.scan_rows(prefix, |k, v| Freed::decode(&[prefix.get(records::FREED.len()..).unwrap_or_default(), k].concat(), &v))?;
    Ok(out)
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
/// its thing's freed set first, to be judged at the transaction's end. A link already in the set
/// stays as it is, judged again then too (the source dropping may be what it waited for).
pub(crate) fn free_part(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<()> {
    let Some(m) = tx.core.ix.commits.get(c).cloned() else { return Ok(()) };
    let Some(a) = m.header.aspects.get(ai) else { return Ok(()) };
    let (tid, memory) = (a.tid, m.view.memory);
    for link in part_links(tx, c, ai)? {
        let blob = link.blob;
        add(tx, Freed::new(tid, link, false, memory))?;
        tx.core.freed_due.insert((tid, blob));
    }
    Ok(())
}

/// Adds `f` unless its piece is in the set already. Whether it was added.
fn add(tx: &mut Tx<'_>, f: Freed) -> Result<bool> {
    if tx.txn.get_local(&f.key())?.is_some() {
        return Ok(false);
    }
    put(tx, &f)?;
    Ok(true)
}

/// What a judgment of some freed rows found (`Engine::judge_freed`).
#[derive(Clone, Debug, Default)]
pub struct Judgment {
    /// Freed: to delete wherever an entry of it is.
    pub freed: Vec<Freed>,
    /// Those of `freed` judged freed for the first time (walked, their keys gone) or judged again
    /// as their wait ended: their bytes go here and their entries are judged again (a row judged
    /// outside its unit's pass is deleted by that unit's next pass).
    pub fresh: BTreeSet<BlobId>,
}

/// The rows added this transaction, and the waiting rows of their things (a source dropped may
/// be what they waited for), judged at its end: a judged one keeps no key. What it freed is
/// handed to node-sync (`Engine::freed_feed`), waiting rows judged freed again included: no pass
/// may have them in scope.
pub(crate) fn settle_due(tx: &mut Tx<'_>) -> Result<()> {
    let mut due = std::mem::take(&mut tx.core.freed_due);
    let things: BTreeSet<Tid> = due.iter().map(|x| x.0).collect();
    due.extend(tx.core.freed_waits.values().flatten().filter(|(t, _)| things.contains(t)));
    let mut fs = Vec::new();
    for (t, b) in due {
        fs.extend(rows(tx, &key(&b, &t))?);
    }
    judge(tx, fs)?;
    Ok(())
}

/// Judges freed rows `fs` (the module doc): those a held source of their thing reaches leave
/// the set; the rest are freed, a node's links joining the set and judged in turn; one needing a
/// node blob not held waits for it (`Core::freed_waits`). Costs the rows given and the walk of
/// the nodes they free, plus a memo hit per source of each thing.
fn judge(tx: &mut Tx<'_>, fs: Vec<Freed>) -> Result<Judgment> {
    // counted: tests read how much a deletion judges in all
    osis_base::costs::count("freed: rows judged", fs.len() as u64);
    let mut by_thing: BTreeMap<Tid, Vec<Freed>> = BTreeMap::new();
    for f in fs {
        by_thing.entry(f.tid).or_default().push(f);
    }
    let mut out = Judgment::default();
    for (t, mut fs) in by_thing {
        // no dedup secret: nothing is a piece of the thing by any link
        let Some(d) = tx.core.dedup(&t) else {
            for f in &fs {
                remove(tx, f)?;
            }
            continue;
        };
        loop {
            let blobs: BTreeSet<BlobId> = fs.iter().map(|f| f.link.blob).collect();
            let refs = crate::engine::tree_refs::tree_refs_in(tx, &t, &blobs)?;
            // what a held source links below a node not held is unknown: every link waits
            if !refs.missing.is_empty() {
                for m in refs.missing {
                    tx.core.freed_waits.entry(m).or_default().extend(blobs.iter().map(|b| (t, *b)));
                }
                break;
            }
            let mut kids = Vec::new();
            for mut f in std::mem::take(&mut fs) {
                if refs.blobs.contains(&f.link.blob) {
                    remove(tx, &f)?;
                    continue;
                }
                if !f.judged {
                    match tx.blobs.get(&f.link.blob)? {
                        Some(bytes) => {
                            if !piece_of(Some(&d), &bytes, &f.link) {
                                remove(tx, &f)?;
                                continue;
                            }
                            if !f.leaf
                                && let Some((leaf, links)) = crate::engine::large::kids_of(Some(&d), &crate::engine::large::opens(&f.link), &bytes)
                            {
                                kids.extend(links.into_iter().map(|link| Freed::new(t, link, leaf, f.memory)));
                            }
                            // its bytes go here (spec/sync-compaction.md §1: freed, the node keeps
                            // its blob ID, no key)
                            if tx.blobs.held(&f.link.blob)? {
                                tx.blobs.release(&f.link.blob, f.memory)?;
                            }
                        }
                        // a chunk not held is judged without its bytes: what deletes it names
                        // this thing's piece salt (below), which another thing's blob does not bear
                        None if f.leaf => {}
                        None => {
                            tx.core.freed_waits.entry(f.link.blob).or_default().insert((t, f.link.blob));
                            continue;
                        }
                    }
                    f.judged = true;
                    f.link.salt = osis_crypto::piece_salt(&d, &f.link.key);
                    f.link.key = [0; 32];
                    put(tx, &f)?;
                    out.fresh.insert(f.link.blob);
                }
                out.freed.push(f);
            }
            for k in kids {
                if add(tx, k.clone())? {
                    fs.push(k);
                }
            }
            if fs.is_empty() {
                break;
            }
        }
    }
    Ok(out)
}

/// The rows of `blobs`, and those waiting for a node blob held now (judged again as it came),
/// judged (`judge`). The waits it woke.
fn judge_blobs(tx: &mut Tx<'_>, blobs: &BTreeSet<BlobId>) -> Result<(Judgment, Vec<BlobId>)> {
    let mut fs = Vec::new();
    let mut seen = BTreeSet::new();
    for b in blobs {
        for f in rows(tx, &[records::FREED, &b.0].concat())? {
            seen.insert((f.tid, f.link.blob));
            fs.push(f);
        }
    }
    let waits: Vec<BlobId> = tx.core.freed_waits.keys().copied().collect();
    let (mut woke, mut woken) = (Vec::new(), BTreeSet::new());
    for w in waits {
        if !tx.blobs.held(&w)? {
            continue;
        }
        woke.push(w);
        for (t, b) in tx.core.freed_waits.get(&w).cloned().unwrap_or_default() {
            if seen.insert((t, b)) {
                woken.insert(b);
                fs.extend(rows(tx, &key(&b, &t))?);
            }
        }
    }
    let mut j = judge(tx, fs)?;
    // a woken row may be another unit's: its entries are judged again (`Judgment::fresh`)
    let again: Vec<BlobId> = j.freed.iter().map(|f| f.link.blob).filter(|b| woken.contains(b)).collect();
    j.fresh.extend(again);
    Ok((j, woke))
}

/// The forgotten parts of things this node lost read access to (`retention::forget`): their
/// freed sets go (a party removed cannot delete), and of the pieces `roots` reach through held
/// node blobs, those no remaining source of their thing reaches and that are pieces of it by their
/// link (`piece_of`) are this node's to drop. The blobs to release.
/// `aspects`, `parts`: those forgotten, sources no more though still indexed meanwhile.
pub(crate) fn lost(tx: &mut Tx<'_>, things: &BTreeSet<Tid>, roots: BTreeMap<Tid, Vec<Link>>, aspects: &BTreeSet<(Tid, Ak)>, parts: &BTreeMap<CommitId, BTreeSet<usize>>) -> Result<BTreeSet<BlobId>> {
    // the rows of `things` alone, found by thing
    for t in things {
        let blobs = tx.scan_rows(&[records::FREED_OF, t.as_bytes()].concat(), |k, _| Ok(BlobId(Rd::new(k).arr()?)))?;
        for b in blobs {
            remove_row(tx, &b, t)?;
        }
    }
    // their waits go too: nothing is fetched for a thing lost
    tx.core.freed_waits.retain(|_, s| {
        s.retain(|(t, _)| !things.contains(t));
        !s.is_empty()
    });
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
    /// Judges the freed rows of `blobs` now, and those waiting for a node blob held now
    /// (`retention::freed`): what to delete, and which of it to release here.
    pub fn judge_freed(&mut self, blobs: &BTreeSet<BlobId>) -> Result<Judgment> {
        let (j, woke) = self.run(|tx| judge_blobs(tx, blobs))?;
        for w in woke {
            self.core.freed_waits.remove(&w);
        }
        Ok(j)
    }

    /// The node blobs freed-set judgments wait for (`Core::freed_waits`): to fetch.
    pub fn freed_wants(&self) -> impl Iterator<Item = &BlobId> + '_ {
        self.core.freed_waits.keys()
    }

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

    /// Tests: whether blob `b` was judged freed here, under any thing.
    #[cfg(test)]
    pub(crate) fn is_freed(&mut self, b: &BlobId) -> Result<bool> {
        let prefix = [records::FREED, &b.0].concat();
        self.read(|tx| Ok(rows(tx, &prefix)?.iter().any(|f| f.judged)))
    }

    /// Every freed link held.
    #[cfg(test)]
    pub(crate) fn freed_links(&mut self) -> Result<Vec<Freed>> {
        self.read(|tx| rows(tx, records::FREED))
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

    /// Judges every freed row (`Engine::judge_freed` of every blob in the set).
    fn judge_all(e: &mut Engine) -> Judgment {
        let all: BTreeSet<BlobId> = e.freed_links().unwrap().iter().map(|f| f.link.blob).collect();
        e.judge_freed(&all).unwrap()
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
        let j = judge_all(e);
        let want: BTreeSet<BlobId> = trees[0].iter().filter(|b| !trees[1].contains(b) && !trees[2].contains(b)).copied().collect();
        assert!(!want.is_empty() && want.len() < trees[0].len(), "an edit leaves some pieces, shares the rest");
        assert_eq!(j.freed.iter().map(|f| f.link.blob).collect::<BTreeSet<_>>(), want, "freed: the dropped body's pieces nothing held links");
        // judged in the drop's transaction: no key of a freed piece stays (spec/history.md §8 Dropping a body)
        assert!(e.freed_links().unwrap().iter().all(|f| f.judged && f.link.key == [0; 32]), "freed links keep no key");
        assert_eq!(e.freed_wants().count(), 0);
        assert!(want.iter().all(|b| e.is_freed(b).unwrap()), "freed as judged (`Engine::freed`)");
        assert!(j.freed.iter().all(|f| f.tid == t), "freed on its thing");
        // judged again: the same set
        assert_eq!(judge_all(e).freed.len(), want.len());
        for b in &want {
            assert!(e.is_freed(b).unwrap());
        }
        let done: Vec<(Tid, BlobId)> = want.iter().map(|b| (t, *b)).collect();
        e.freed_done(&done).unwrap();
        assert!(e.freed_links().unwrap().is_empty());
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
            e.core.tree_reach.clear();
            let chunks = tree(e, &t, &cs[2]).len();
            e.tree_refs(&t, &BTreeSet::new()).unwrap();
            let (links, bytes) = e.core.tree_reach[&t].approx_bytes();
            assert!(links >= chunks, "every chunk counted");
            bytes / links
        };
        for n in [4 << 20, 8 << 20] {
            let b = per_chunk(n);
            assert!(b <= 400, "{b} B per counted link at {n} value bytes");
        }
    }

    // spec/sync-compaction.md §1 freed links (a judgment needs every node blob of the held sources'
    // trees): a held body's tree node not held blocks its thing's judgments, which ask for it;
    // once it is held, the next judgment of anything judges them.
    #[test]
    fn a_held_sources_missing_node_waits() {
        let (mut lp, t, a, cs) = three_replaces();
        let e = &mut lp.peers[0].engine;
        let root = e.run(|tx| part_links(tx, &cs[1], 0)).unwrap()[0];
        let bytes = e.blob(&root.blob).unwrap().unwrap();
        e.run(|tx| tx.blobs.release(&root.blob, false)).unwrap();
        e.drop_body(&cs[0], &t, &a).unwrap();
        let j = judge_all(e);
        assert!(j.freed.is_empty(), "nothing judged while a held tree is unknown");
        assert!(e.freed_wants().any(|b| *b == root.blob), "the node is asked for");
        assert!(e.freed_links().unwrap().iter().all(|f| !f.judged && f.link.key != [0; 32]), "a waiting link keeps its key");
        e.put_blobs(vec![(root.blob, bytes)]).unwrap();
        let j = e.judge_freed(&BTreeSet::new()).unwrap();
        assert!(!j.freed.is_empty() && j.fresh.len() == j.freed.len(), "judged once the node came");
        assert_eq!(e.freed_wants().count(), 0);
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
        e.core.tree_reach.clear();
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

    // spec/sync-compaction.md §1 freed links: a link judged freed whose next judgment waits for a held
    // source's node (a co-writer's new tree not fetched yet) is handed on again once the node
    // comes, as one judged anew: its entries are judged again under their own unit, whichever
    // pass woke it, so its delete at peers is not stranded.
    #[test]
    fn a_judged_link_woken_from_a_wait_is_handed_on() {
        let (mut lp, t, a, cs) = three_replaces();
        let e = &mut lp.peers[0].engine;
        e.drop_body(&cs[0], &t, &a).unwrap();
        let freed: BTreeSet<BlobId> = judge_all(e).freed.iter().map(|f| f.link.blob).collect();
        assert!(!freed.is_empty());
        let root = e.run(|tx| part_links(tx, &cs[1], 0)).unwrap()[0];
        let bytes = e.blob(&root.blob).unwrap().unwrap();
        e.run(|tx| tx.blobs.release(&root.blob, false)).unwrap();
        // a held source's node released (only a test does so): its counted trees are read anew
        e.core.tree_reach.clear();
        assert!(judge_all(e).freed.is_empty(), "judged links wait while a held tree is unknown");
        e.put_blobs(vec![(root.blob, bytes)]).unwrap();
        let j = e.judge_freed(&BTreeSet::new()).unwrap();
        let got: BTreeSet<BlobId> = j.freed.iter().map(|f| f.link.blob).collect();
        assert_eq!(got, freed, "judged again once the node came");
        assert_eq!(j.fresh, freed, "handed on so their units judge them again");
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
        let j = judge_all(e);
        assert!(j.freed.is_empty(), "nothing of t2 freed under t1");
        assert!(e.freed_links().unwrap().is_empty(), "the link leaves the set");
        assert!(live.iter().all(|b| e.has_blob(b)), "t2's tree held");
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
        let j = judge_all(e);
        assert!(j.freed.iter().any(|f| f.link.blob == id), "t1's node freed");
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
        e.core.tree_reach.clear();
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
            e.freed_links().unwrap().len()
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
        assert!(tree1.iter().chain(&tree2).all(|b| lp.peers[1].engine.has_blob(b)), "peer 1 holds both trees");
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
        (tree1.iter().filter(|b| e.has_blob(b)).count(), tree2.iter().all(|b| e.has_blob(b)))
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
