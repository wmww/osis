//! Freed sets (spec/sync-compaction.md §1 freed links): a dropped body's links (its values' tree
//! roots and its pages) join a per-thing set, local only, before the body goes. Each link is a
//! verdict (`judge`, a table of stratum 5 over the rows, `FreedLinks::rows`), judged again as
//! what it reads moves, against the sources of its thing held now (bodies and live states, their
//! counted reach `tree_refs::Reaches`, counted first at the transaction's end): one a held source
//! reaches leaves the set, kept; one no held source reaches is freed: an interior node's links
//! join the set (a node is immutable, so a linked node's whole subtree stays linked and the walk
//! stops at shared nodes), its bytes go here, and a writer of the thing deletes it at every peer
//! holding an entry of it (`FreedLinks::freed`, what sync reads), until it leaves the set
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
//! Rows are in the class of the body that freed them (a memory commit's are memory rows, gone at a
//! restart as the pieces are).

use crate::engine::facts::{Fact, Facts};
use crate::engine::judge::Judge;
use crate::engine::reads::Reads;
use crate::engine::maps::{JMap, JSetMap};
use crate::engine::rec::rec;
use crate::engine::{Core, Engine, Indexes, State, Tx};
use crate::error::Result;
use osis_base::memo::Verdicts;
use osis_base::{Ak, BlobId, CommitId, Link, Tid};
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

/// One freed blob of a thing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Freed {
    pub tid: Tid,
    blob: BlobId,
    /// Each freed link to it, by what it opens (`large::opens`), with whether it is known to be a chunk (a level-1 node's
    /// child): judged without its bytes. Judged freed: the one it was walked by.
    ///
    /// Invariant: a link that opens nothing keeps none from going by another to the same blob.
    links: Vec<(Link, bool)>,
    /// Judged freed: walked, its bytes gone here, its key gone.
    judged: bool,
    memory: bool,
}

impl Freed {
    fn new(tid: Tid, link: Link, leaf: bool, memory: bool) -> Freed {
        Freed { tid, blob: link.blob, links: vec![(link, leaf)], judged: false, memory }
    }

    fn row(&self) -> (BlobId, Tid) {
        (self.blob, self.tid)
    }

    /// The piece salt every delete of it names, once judged freed.
    pub(crate) fn salt(&self) -> Option<[u8; 16]> {
        self.links.first().filter(|_| self.judged).map(|x| x.0.salt)
    }

    /// The link it goes by, and whether that is a chunk's: the one by which `bytes`, held, are a piece of the thing of `dedup`; of
    /// a blob not held, a chunk's.
    fn goes_by(&self, dedup: &osis_crypto::Secret32, bytes: Option<&[u8]>) -> Option<(Link, bool)> {
        self.links.iter().find(|(l, leaf)| bytes.map_or(*leaf, |b| piece_of(Some(dedup), b, l))).copied()
    }
}
rec!(Freed { tid, blob, links, judged, memory });

/// The freed links, by (blob, thing). By thing: the reach table's subjects (`tree_refs::settle`).
/// A link's blob key goes shredded with its row (spec/history.md §8: a dropped body's keys go).
pub struct FreedRows(());

impl Fact for FreedRows {
    const PREFIX: &'static [u8] = b"fl/";
    type Map = JMap<(BlobId, Tid), Arc<Freed>>;
    type By = JSetMap<Tid, BlobId>;
    const SHRED: bool = true;
    fn by((b, t): &(BlobId, Tid), _: &Arc<Freed>) -> Vec<(Tid, BlobId)> {
        vec![(*t, *b)]
    }
    fn memory(_: &Indexes, _: &(BlobId, Tid), f: &Arc<Freed>) -> Option<bool> {
        Some(f.memory)
    }
}

crate::engine::declare::indexes! {
/// The freed links of every thing.
pub struct FreedLinks {
    /// By (blob, thing): the freed table's subjects.
    rows: Facts<FreedRows>,
    /// Freed links walked, while their verdict says they are freed: what
    /// sync deletes. Kept by the freed table, loaded as the rows were left.
    freed: JMap<(BlobId, Tid), Arc<Freed>> = apart,
}
}

impl FreedLinks {
    pub(crate) fn rows(&self) -> &Facts<FreedRows> {
        &self.rows
    }
    /// The links sync deletes.
    pub(crate) fn freed(&self) -> &JMap<(BlobId, Tid), Arc<Freed>> {
        &self.freed
    }
}

/// Removes row `k`, and from the set as sync deletes it.
fn remove_row(tx: &mut Tx<'_>, k: &(BlobId, Tid)) {
    if tx.core.ix.freed.rows.take(FreedRows(()), k).is_some() {
        tx.core.ix.freed.freed.remove(k);
    }
}

fn put(tx: &mut Tx<'_>, f: Arc<Freed>) {
    tx.core.ix.freed.rows.put(FreedRows(()), f.row(), f);
}

/// At an open: each walked row is in `FreedLinks::freed` as it was left; the table judges it again.
pub(crate) fn loaded(core: &mut Core) {
    let judged: Vec<_> = core.ix.freed.rows.iter().filter(|(_, f)| f.judged).map(|(k, f)| (*k, f.clone())).collect();
    core.ix.freed.freed.extend(judged);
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
    // (two links to one blob may not open alike: `large::opens`)
    out.sort_unstable_by_key(crate::engine::large::opens);
    out.dedup_by_key(|l| crate::engine::large::opens(l));
    Ok(out)
}

/// Part `ai` of `c` drops (or its delta goes, held on as its leftover): the links it holds join
/// its thing's freed set first, judged at the transaction's end.
pub(crate) fn free_part(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<()> {
    let Some(m) = tx.core.ix.commits.get(c).cloned() else { return Ok(()) };
    let Some(a) = m.header.aspects.get(ai) else { return Ok(()) };
    let (tid, memory) = (a.tid, m.view.memory);
    for link in part_links(tx, c, ai)? {
        add(tx, Freed::new(tid, link, false, memory));
    }
    Ok(())
}

/// Adds `f`, to the row of its blob where that is not judged freed already.
fn add(tx: &mut Tx<'_>, f: Freed) {
    let Some(mut row) = tx.core.ix.freed.rows.get(&f.row()).map(|r| (**r).clone()) else { return put(tx, Arc::new(f)) };
    let had = row.links.len();
    row.links.extend(f.links);
    let mut seen = BTreeSet::new();
    row.links.retain(|(l, leaf)| seen.insert((crate::engine::large::opens(l), *leaf)));
    if !row.judged && row.links.len() > had {
        put(tx, Arc::new(row));
    }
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

/// A new table, its subjects the keys of `FreedLinks::rows`.
pub(crate) fn table(rows: &JMap<(BlobId, Tid), Arc<Freed>>) -> Table {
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
    let Some(f) = st.ix.freed.rows.get(k).cloned() else { return Fate::Leaves };
    // Invariant: a thing's freed links go with its record (`lost`), so its dedup secret is held
    let Some(d) = st.dedup(t) else {
        debug_assert!(false, "a freed link of {t}, whose record is not held");
        return Fate::Leaves;
    };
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
        Ok(Some(bytes)) if f.goes_by(&d, Some(&bytes)).is_some() => Fate::Walk,
        Ok(Some(_)) => Fate::Leaves,
        // a chunk not held is judged without its bytes: what deletes it names this thing's piece
        // salt, which another thing's blob does not bear
        Ok(None) if f.goes_by(&d, None).is_some() => Fate::Walk,
        Ok(None) | Err(_) => Fate::Waits,
    }
}

/// Whether the held state agrees with fate `v` of row `k`: it is in the set as sync deletes it
/// (`FreedLinks::freed`) exactly while freed and walked.
fn agrees(st: &State, k: &(BlobId, Tid), v: &Fate) -> bool {
    let row = st.ix.freed.rows.get(k);
    let deleted = st.ix.freed.freed.contains_key(k);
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
        let mut out = crate::engine::tables::judged(tx, |c| &mut c.tables.freed, |tx, k| tx.core.ix.freed.rows.contains_key(k), |tx, k| judge(&mut Judge::of(tx), k), |tx, k, v| agrees(&tx.core.st, k, v));
        if tx.txn.is_memory() {
            out.retain(|(k, _)| tx.core.ix.freed.rows.get(k).is_some_and(|f| f.memory));
        }
        if out.is_empty() {
            return Ok(());
        }
        let rows = tx.core.ix.freed.rows.len() as u64;
        guard.round(out.len() as u64, || (rows + 2, format!("{rows} freed links")))?;
        for (k, v) in out {
            act(tx, &k, v)?;
        }
    }
}

/// Makes row `k` agree with fate `v`.
fn act(tx: &mut Tx<'_>, k: &(BlobId, Tid), v: Fate) -> Result<()> {
    let Some(f) = tx.core.ix.freed.rows.get(k).cloned() else { return Ok(()) };
    match v {
        Fate::Leaves => remove_row(tx, k),
        Fate::Waits => drop(tx.core.ix.freed.freed.remove(k)),
        Fate::Freed => drop(tx.core.ix.freed.freed.insert(*k, f)),
        Fate::Walk => walk(tx, (*f).clone())?,
    }
    Ok(())
}

/// Walks freed link `f`: a node's links join the set, its bytes go here, and it keeps no key,
/// only its thing's piece salt (spec/sync-compaction.md §1: freed, the node keeps its blob ID).
fn walk(tx: &mut Tx<'_>, mut f: Freed) -> Result<()> {
    // counted: tests read how much a deletion walks in all
    osis_base::costs::count("freed: walked", 1);
    let t = f.tid;
    let Some(d) = tx.core.dedup(&t) else { return Ok(()) };
    let bytes = tx.blobs.get(&f.blob)?;
    let Some((mut link, leaf)) = f.goes_by(&d, bytes.as_deref()) else { return Ok(()) };
    if let Some(bytes) = bytes {
        if !leaf
            && let Some((leaf, links)) = crate::engine::large::kids_of(Some(&d), &crate::engine::large::opens(&link), &bytes)
        {
            for link in links {
                add(tx, Freed::new(t, link, leaf, f.memory));
            }
        }
        tx.blobs.release(&f.blob, f.memory)?;
    }
    f.judged = true;
    link.salt = osis_crypto::piece_salt(&d, &link.key);
    link.key = [0; 32];
    f.links = vec![(link, leaf)];
    let f = Arc::new(f);
    put(tx, f.clone());
    tx.core.ix.freed.freed.insert(f.row(), f);
    Ok(())
}

/// The forgotten parts of things this node lost read access to (`retention::forget`): their
/// freed sets go (a party revoked cannot delete), and of the pieces `roots` reach through held
/// node blobs, those no remaining source of their thing reaches and that are pieces of it by their
/// link (`piece_of`) are this node's to drop. The blobs to release.
/// `aspects`, `parts`: those forgotten, sources no more though still indexed meanwhile.
pub(crate) fn lost(tx: &mut Tx<'_>, things: &BTreeSet<Tid>, roots: BTreeMap<Tid, Vec<Link>>, aspects: &BTreeSet<(Tid, Ak)>, parts: &BTreeMap<CommitId, BTreeSet<usize>>) -> Result<BTreeSet<BlobId>> {
    for t in things {
        let blobs: Vec<BlobId> = tx.core.ix.freed.rows.by().of(t).into_iter().copied().collect();
        for b in blobs {
            remove_row(tx, &(b, *t));
        }
    }
    let mut out = BTreeSet::new();
    for (t, mut todo) in roots {
        let dedup = tx.core.dedup(&t);
        let mut seen = BTreeSet::new();
        while !todo.is_empty() {
            todo.retain(|l| seen.insert(crate::engine::large::opens(l)));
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
                remove_row(tx, &(*b, *t));
            }
            Ok(())
        })
    }
}
