//! What the trees of a thing's held bodies and live states link: what a dropped body's chunk is
//! judged against (spec/sync-store.md §1, spec/sync-compaction.md §1: a blob goes only when
//! nothing held links it, by any body or state of its thing: a reused chunk or a snapshot's value
//! included).
//!
//! Kept by what moved, never walked whole (`Reach`, per thing: one over its live states, one over
//! its held bodies): a count per link (by what opens it: blob, hash, key) of the times it is
//! linked, from a source's roots and from the nodes counted (a node's links count while it does).
//! Each source's roots (the links its values hold) are a memo (`Core::tree_roots`), read again
//! only when its record, leftovers, header or state moved; a count first counts each source whose
//! roots moved since they were counted: the roots it linked and unlinked, and below them only the
//! nodes counted for the first time or no longer (a node is immutable, so an unchanged subtree's
//! count moves only at its top). So an edit costs its changed tree path and a memo hit per
//! source, whatever the value's size. A node not held when counted is `missing` until it is.
//!
//! The counted reaches are a stamped container (`Reaches`, in `State`), keyed by (thing, blob)
//! and by thing for its missing nodes: a verdict reads whether a held source of a thing links a
//! blob (`retention::freed`). The writer counts each thing a verdict follows at the transaction's
//! end (`settle`, a table over the things with freed links whose verdict is what the count is
//! counted from: each source's roots and the missing nodes held now), so a verdict reads a count
//! that agrees with the held sources.
//!
//! Debug builds compare every count with a fresh walk of every source (`walked_all`), which is
//! also the rare lost-access question's answer (`kept_refs_in`).

use super::Tx;
use super::blobs::TxBlobs;
use super::large::{Opens, Trees, below, links_in, opens, tree_blobs};
use osis_base::memo::{Memo, Stamps, Verdicts};
use crate::error::{Error, Result};
use osis_base::{Ak, BlobId, CommitId, Link, Tid};
use osis_crypto::Secret32;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

/// What a thing's trees are read from.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Source {
    State(Ak),
    Body(CommitId),
}

/// The roots of source `s` of thing `t`: the links its values hold.
fn roots_of(tx: &mut Tx<'_>, t: &Tid, s: &Source) -> Result<Vec<Link>> {
    let mut roots: Vec<Link> = Vec::new();
    match s {
        // a piece at a time, each read as the whole reads there (`Tx::each_piece`)
        Source::State(ak) => tx.reading(t, ak, None, |tx| {
            tx.each_piece(t, ak, true, &mut |f| {
                if let Some(v) = f.read() {
                    links_in(&v, &mut roots);
                }
                Ok(false)
            })
        })?,
        Source::Body(c) => {
            let Some(on) = tx.core.ix.commits.get(c).map(|m| m.view.aspects_on(t).filter(|ai| m.holds(*ai)).collect::<Vec<usize>>()) else { return Ok(roots) };
            osis_base::costs::count("tree refs: parts read", on.len() as u64);
            for ai in on {
                roots.extend(crate::retention::freed::part_links(tx, c, ai)?);
            }
        }
    }
    roots.sort_unstable_by_key(|l| l.blob);
    roots.dedup();
    // this crate's tests: the pieces' roots are the whole read's
    #[cfg(test)]
    if let Source::State(ak) = s {
        let mut whole = Vec::new();
        if let Some(v) = osis_base::costs::paused(|| tx.reading(t, ak, None, |tx| Ok(tx.state(t, ak)?.and_then(osis_crdt::Fragment::read))))? {
            links_in(&v, &mut whole);
        }
        whole.sort_unstable_by_key(|l| l.blob);
        whole.dedup();
        assert_eq!(roots, whole, "state roots by pieces vs whole");
    }
    Ok(roots)
}

/// The trees of source `s` of thing `t`, walked whole through the node and page blobs held.
fn trees_of(tx: &mut Tx<'_>, t: &Tid, s: &Source) -> Result<Trees> {
    let Some(dedup) = tx.core.dedup(t) else { return Ok(Trees::default()) };
    let roots = roots_of(tx, t, s)?;
    let mut out = Trees::default();
    tree_blobs(tx, &dedup, &roots, &mut out)?;
    osis_base::costs::count("tree refs: blobs read", out.blobs.len() as u64);
    Ok(out)
}

/// Every source of thing `t`: each aspect with a state or a held commit, each commit held on it
/// unless `states` (the states alone).
fn sources(tx: &mut Tx<'_>, t: &Tid, states: bool) -> Result<BTreeSet<Source>> {
    let mut out: BTreeSet<Source> = tx.state_aks(t)?.into_iter().map(Source::State).collect();
    for ((_, ak), cs) in tx.core.aspects_of(t) {
        out.insert(Source::State(ak.clone()));
        if !states {
            out.extend(cs.iter().map(|(_, c)| Source::Body(*c)));
        }
    }
    Ok(out)
}

/// What one counted link's read found.
#[derive(Clone, Debug, Default)]
enum Read {
    /// Not read: every link to it counted is a chunk's (a level-1 node's child).
    #[default]
    No,
    /// What opens the links it holds, with whether they are chunks (none for a chunk, or bytes
    /// that are not the node or page its link names).
    Kids(Vec<(Opens, bool)>),
    /// Not held.
    Missing,
}

/// One counted link, keyed by what opens it (`large::Opens`): two links to one blob that differ
/// there are counted apart (one may open what the other cannot). It keeps no `Link`: what opens
/// it is all a read needs, so a chunk (never read) costs its key and counts alone.
#[derive(Clone, Debug)]
struct Counted {
    /// Times counted.
    refs: u64,
    /// Those not as a chunk: it is read while one is.
    inner: u64,
    read: Read,
}

/// A key of `Reaches`' stamps.
#[derive(Hash)]
enum At {
    /// Whether a counted source of the thing links the blob.
    Link(Tid, BlobId),
    /// Whether the thing is counted, and the node blobs its count lacks.
    Missing(Tid),
}

/// Where a count writes what it moves: the stamps of thing `t`'s keys.
struct Stamping<'a> {
    stamps: &'a Stamps,
    t: Tid,
}

impl Stamping<'_> {
    fn link(&self, b: &BlobId) {
        self.stamps.wrote(&At::Link(self.t, *b), true);
    }

    fn missing(&self) {
        self.stamps.wrote(&At::Missing(self.t), true);
    }
}

/// The trees under the roots of some sources of a thing, counted (the module doc).
#[derive(Clone, Debug, Default)]
pub(crate) struct Reach {
    /// The roots counted, by source.
    roots: HashMap<Source, Arc<Vec<Link>>>,
    /// Every link counted (by blob first: `links_to`).
    links: BTreeMap<Opens, Counted>,
    /// The counted links read while not held.
    missing: BTreeSet<Opens>,
}

/// A thing's two reaches: its live states', its held bodies'.
#[derive(Clone, Debug, Default)]
pub(crate) struct ThingReach {
    states: Reach,
    bodies: Reach,
    /// What the last count of both was counted from (`From`, its `came` empty), if one was.
    from: Option<From>,
}

impl Reach {
    /// Counts the roots of `now` (every source of its kind, through `Core::tree_roots`) where they
    /// moved since counted (the old roots down, the new up: `count` sums them, so the roots kept
    /// move nothing), then reads the missing nodes held now.
    fn update(&mut self, tx: &mut Tx<'_>, at: &Stamping<'_>, dedup: Option<&Secret32>, now: BTreeSet<Source>) -> Result<()> {
        // a thing with no dedup secret has no trees here (`trees_of`)
        let now = if dedup.is_some() { now } else { BTreeSet::new() };
        let mut moved: Vec<(Opens, bool, i64)> = Vec::new();
        let gone: Vec<Source> = self.roots.keys().filter(|s| !now.contains(s)).cloned().collect();
        for s in gone {
            if let Some(old) = self.roots.remove(&s) {
                moved.extend(old.iter().map(|l| (opens(l), false, -1)));
            }
        }
        for s in now {
            let k = (at.t, s);
            let new = Memo::get_in(tx, |tx| &tx.core.tree_roots, &k, |tx| roots_of(tx, &k.0, &k.1).map(Arc::new))?;
            if let Some(old) = self.roots.get(&k.1) {
                if Arc::ptr_eq(old, &new) {
                    continue;
                }
                moved.extend(old.iter().map(|l| (opens(l), false, -1)));
            }
            moved.extend(new.iter().map(|l| (opens(l), false, 1)));
            self.roots.insert(k.1, new);
        }
        if let Some(d) = dedup {
            self.count(tx, at, d, moved)?;
            // a node a read lacked, held now
            let mut kids = Vec::new();
            for o in self.missing.clone() {
                if !tx.blobs.held(&o.0)? {
                    continue;
                }
                let Some(c) = self.links.get_mut(&o) else { continue };
                c.read = read(tx, d, &o)?;
                if let Read::Kids(k) = &c.read {
                    kids.extend(k.iter().map(|(k, chunk)| (*k, *chunk, 1)));
                    self.missing.remove(&o);
                    at.missing();
                }
            }
            self.count(tx, at, d, kids)?;
        } else {
            for o in std::mem::take(&mut self.links).keys() {
                at.link(&o.0);
            }
            if !std::mem::take(&mut self.missing).is_empty() {
                at.missing();
            }
        }
        Ok(())
    }

    /// Counts `links` (each with whether it is a chunk, and by how much), and below them what that
    /// changes, a level at a time: a link first counted as no chunk is read and its links counted
    /// up, one no longer counted so has them counted down. A level's changes are summed per link
    /// first, so the links a new node shares with the one it replaced move no count.
    fn count(&mut self, tx: &mut Tx<'_>, at: &Stamping<'_>, dedup: &Secret32, links: Vec<(Opens, bool, i64)>) -> Result<()> {
        let mut level = links;
        while !level.is_empty() {
            // per link: (times counted, those not as a chunk)
            let mut sums: BTreeMap<Opens, (i64, i64)> = BTreeMap::new();
            for (o, chunk, n) in level.drain(..) {
                let x = sums.entry(o).or_default();
                x.0 += n;
                x.1 += if chunk { 0 } else { n };
            }
            for (o, (refs, inner)) in sums {
                if refs == 0 && inner == 0 {
                    continue;
                }
                osis_base::costs::count("tree refs: links counted", 1);
                if !self.links.contains_key(&o) && !self.links_to(&o.0) {
                    at.link(&o.0);
                }
                let c = self.links.entry(o).or_insert_with(|| Counted { refs: 0, inner: 0, read: Read::No });
                let was = c.inner;
                let moved = |x: u64, n: i64| x.checked_add_signed(n).ok_or(Error::Corrupt("tree refs: a link counted down below zero"));
                (c.refs, c.inner) = (moved(c.refs, refs)?, moved(c.inner, inner)?);
                if was == 0 && c.inner > 0 {
                    c.read = read(tx, dedup, &o)?;
                    match &c.read {
                        Read::Kids(k) => level.extend(k.iter().map(|(k, chunk)| (*k, *chunk, 1))),
                        Read::Missing => {
                            self.missing.insert(o);
                            at.missing();
                        }
                        Read::No => {}
                    }
                } else if was > 0 && c.inner == 0 {
                    match std::mem::take(&mut c.read) {
                        Read::Kids(k) => level.extend(k.into_iter().map(|(k, chunk)| (k, chunk, -1))),
                        Read::Missing => {
                            self.missing.remove(&o);
                            at.missing();
                        }
                        Read::No => {}
                    }
                }
                if c.refs == 0 {
                    self.links.remove(&o);
                    if !self.links_to(&o.0) {
                        at.link(&o.0);
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether a counted link names blob `b`.
    fn links_to(&self, b: &BlobId) -> bool {
        self.links.range((*b, [0; 32], [0; 32])..=(*b, [u8::MAX; 32], [u8::MAX; 32])).next().is_some()
    }

    /// About the heap it holds (tests): per counted link its key and entry and, for a node read,
    /// what opens its links; per source its roots. Tree nodes and box headers not counted.
    #[cfg(test)]
    fn approx_bytes(&self) -> usize {
        use std::mem::size_of;
        let kids = |c: &Counted| if let Read::Kids(k) = &c.read { k.capacity() * size_of::<(Opens, bool)>() } else { 0 };
        let links: usize = self.links.values().map(|c| size_of::<Opens>() + size_of::<Counted>() + kids(c)).sum();
        let roots: usize = self.roots.values().map(|r| size_of::<Source>() + r.capacity() * size_of::<Link>()).sum();
        links + roots + self.missing.len() * size_of::<Opens>()
    }
}

impl ThingReach {
    /// The links counted in both reaches, and about the heap they hold (`Reach::approx_bytes`).
    #[cfg(test)]
    pub(crate) fn approx_bytes(&self) -> (usize, usize) {
        (self.states.links.len() + self.bodies.links.len(), self.states.approx_bytes() + self.bodies.approx_bytes())
    }
}

/// The counted reaches of things (the module doc): a stamped container in `State`. A thing is
/// counted from its first count until a failed step or transaction that counted it, or its
/// record going, drops its count (`forget`). A clone shares each thing's count until one side
/// counts it again.
#[derive(Clone)]
pub(crate) struct Reaches {
    things: imbl::HashMap<Tid, Arc<ThingReach>>,
    stamps: Stamps,
}

impl Default for Reaches {
    fn default() -> Self {
        Reaches { things: imbl::HashMap::new(), stamps: Stamps::named("tree reach").restored() }
    }
}

impl Reaches {
    /// The node blobs the counted trees of `t` lack: none means a held source's tree is whole
    /// here. `None`: `t` is not counted.
    pub(crate) fn missing(&self, t: &Tid) -> Option<BTreeSet<BlobId>> {
        self.stamps.read(&At::Missing(*t));
        let r = self.things.get(t)?;
        Some(r.states.missing.iter().chain(&r.bodies.missing).map(|o| o.0).collect())
    }

    /// Whether a counted source of `t` links blob `b` (false while `t` is not counted).
    pub(crate) fn links(&self, t: &Tid, b: &BlobId) -> bool {
        self.stamps.read(&At::Link(*t, *b));
        self.things.get(t).is_some_and(|r| r.states.links_to(b) || r.bodies.links_to(b))
    }

    /// Drops `t`'s count: it is counted afresh.
    pub(crate) fn forget(&mut self, t: &Tid) {
        if let Some(r) = self.things.remove(t) {
            let at = Stamping { stamps: &self.stamps, t: *t };
            at.missing();
            for o in r.states.links.keys().chain(r.bodies.links.keys()) {
                at.link(&o.0);
            }
        }
    }

    /// Drops every count (tests: a count read afresh, as at open).
    #[cfg(test)]
    pub(crate) fn forget_all(&mut self) {
        for t in self.things.keys().copied().collect::<Vec<_>>() {
            self.forget(&t);
        }
    }

    /// `t`'s count (tests).
    #[cfg(test)]
    pub(crate) fn of(&self, t: &Tid) -> Option<&ThingReach> {
        self.things.get(t).map(|r| &**r)
    }
}

/// The blob of the link `o` opens, read one step down (`large::below`).
fn read(tx: &mut Tx<'_>, dedup: &Secret32, o: &Opens) -> Result<Read> {
    osis_base::costs::count("tree refs: blobs read", 1);
    let mut blobs = TxBlobs::new(&mut tx.blobs, tx.txn.is_memory());
    match below(&mut blobs, dedup, o) {
        Ok(Some((chunks, kids))) => Ok(Read::Kids(kids.iter().map(|k| (opens(k), chunks)).collect())),
        Ok(None) => Ok(Read::Kids(Vec::new())),
        Err(Error::Data(osis_commit::Error::Missing)) => Ok(Read::Missing),
        Err(e) => Err(e),
    }
}

/// What thing `t`'s count is counted from: whether it has a dedup secret, each source's roots
/// (`Core::tree_roots`), and the missing nodes of its count held now (`came`). The reach table's
/// verdict: the count agrees with it while it was counted from it and nothing missing came.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct From {
    dedup: bool,
    roots: Vec<(Source, Arc<Vec<Link>>)>,
    came: Vec<BlobId>,
}

/// `From` of thing `t`, as held now.
fn from(tx: &mut Tx<'_>, t: &Tid) -> Result<From> {
    osis_base::costs::count("tree refs: things judged", 1);
    let dedup = tx.core.dedup(t).is_some();
    let mut roots = Vec::new();
    if dedup {
        for s in sources(tx, t, false)? {
            let k = (*t, s);
            let r = Memo::get_in(tx, |tx| &tx.core.tree_roots, &k, |tx| roots_of(tx, &k.0, &k.1).map(Arc::new))?;
            roots.push((k.1, r));
        }
    }
    let mut came = Vec::new();
    for b in tx.core.reach.missing(t).unwrap_or_default() {
        if tx.blobs.held(&b)? {
            came.push(b);
        }
    }
    Ok(From { dedup, roots, came })
}

/// The table's place in the fixed order (`memo::Verdicts`): before the freed table, which reads
/// the counts (`retention::freed::STRATUM`).
pub(crate) const STRATUM: u8 = 5;

/// The reach table (`Tables::reach`): what each thing a freed link names is counted from.
pub(crate) type Table = Verdicts<Tid, std::result::Result<From, String>>;

/// A new table, its subjects the things with freed links (`Indexes::freed_rows` by thing).
pub(crate) fn table(on: &super::maps::JSetMap<Tid, BlobId>) -> Table {
    Verdicts::new("tree reach", STRATUM, on.feed(), on.removals())
}

/// Counts every thing the table finds counted from other than what it holds now (the module
/// doc). The writer's settle: its verdict reads through the transaction (the roots memo), and
/// what it moves is stamped for the verdicts reading the counts.
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<()> {
    let Some(mut table) = tx.core.tables.reach.take() else { return Ok(()) };
    if !table.may_be_due() {
        tx.core.tables.reach = Some(table);
        return Ok(());
    }
    let due = table.due(
        tx,
        |tx, t| tx.core.ix.freed_rows.by().contains_key(t),
        |tx, t| from(tx, t).map_err(|e| e.to_string()),
        |tx, t, v| v.as_ref().is_ok_and(|v| v.came.is_empty() && tx.core.reach.things.get(t).and_then(|r| r.from.as_ref()) == Some(v)),
    );
    let out: Vec<(Tid, std::result::Result<From, String>)> = due.into_iter().filter_map(|t| table.verdict(&t).map(|v| (t, v))).collect();
    tx.core.tables.reach = Some(table);
    for (t, v) in out {
        let mut v = v.map_err(|_| Error::Corrupt("tree reach: what a count is counted from"))?;
        counted(tx, &t, false, |_| ())?;
        v.came.clear();
        if let Some(r) = tx.core.reach.things.get_mut(&t) {
            Arc::make_mut(r).from = Some(v);
        }
    }
    Ok(())
}

/// The blobs among `blobs` the live states of `t` link, and the node blobs their trees lack: what a drop of every body linking the rest
/// would leave linked (the compaction trigger's weighing, `retention::compact`).
pub(crate) fn state_refs_in(tx: &mut Tx<'_>, t: &Tid, blobs: &BTreeSet<BlobId>) -> Result<Trees> {
    counted(tx, t, true, |rs| Trees { blobs: blobs.iter().filter(|b| rs.iter().any(|x| x.links_to(b))).copied().collect(), missing: whole(rs).missing })
}

/// The blobs among `blobs` the sources of `t` but those `gone` names link (lost access: the forgotten
/// aspects' states and bodies, still indexed while the forget runs, `retention::freed::lost`):
/// a rare question, answered by a fresh walk.
pub(crate) fn kept_refs_in(tx: &mut Tx<'_>, t: &Tid, blobs: &BTreeSet<BlobId>, gone: &dyn Fn(&Source) -> bool) -> Result<Trees> {
    let all = walked_all(tx, t, false, gone)?;
    Ok(Trees { blobs: blobs.intersection(&all.blobs).copied().collect(), missing: all.missing })
}

/// Every source of thing `t`, states and bodies.
pub(crate) fn sources_of(tx: &mut Tx<'_>, t: &Tid) -> Result<BTreeSet<Source>> {
    sources(tx, t, false)
}

/// Every blob a fresh walk of the sources of `t` (the states alone if `states`) but those `gone`
/// names reaches, and the node blobs they lack.
fn walked_all(tx: &mut Tx<'_>, t: &Tid, states: bool, gone: &dyn Fn(&Source) -> bool) -> Result<Trees> {
    let mut out = Trees::default();
    for s in sources(tx, t, states)?.into_iter().filter(|s| !gone(s)) {
        let x = trees_of(tx, t, &s)?;
        out.blobs.extend(x.blobs);
        out.missing.extend(x.missing);
    }
    Ok(out)
}

/// Every blob the trees of `t`'s live states link, and the node blobs they lack
/// (`Engine::live_trees`).
pub(crate) fn live_trees_in(tx: &mut Tx<'_>, t: &Tid) -> Result<Trees> {
    counted(tx, t, true, whole)
}

/// Every blob counted in `rs`, and the node blobs not held.
fn whole(rs: &[&Reach]) -> Trees {
    let mut all = Trees::default();
    for x in rs {
        all.blobs.extend(x.links.keys().map(|o| o.0));
        all.missing.extend(x.missing.iter().map(|o| o.0));
    }
    all
}

/// What `answer` makes of the reaches of `t`'s sources (its live states alone if `states`),
/// counted up to now.
fn counted<T>(tx: &mut Tx<'_>, t: &Tid, states: bool, answer: impl FnOnce(&[&Reach]) -> T) -> Result<T> {
    let t = *t;
    let (st, bodies): (BTreeSet<Source>, BTreeSet<Source>) = sources(tx, &t, states)?.into_iter().partition(|s| matches!(s, Source::State(_)));
    let dedup = tx.core.dedup(&t);
    // taken out while it is counted: a failure drops it (stamped, `forget_reach_since`), counted
    // afresh next time
    let fresh = !tx.core.reach.things.contains_key(&t);
    let mut r = tx.core.reach.things.remove(&t).map(Arc::unwrap_or_clone).unwrap_or_default();
    tx.core.work.counted.push_back(t);
    let stamps = tx.core.reach.stamps.clone();
    let at = Stamping { stamps: &stamps, t };
    if fresh {
        at.missing();
    }
    r.states.update(tx, &at, dedup.as_ref(), st)?;
    if !states {
        r.bodies.update(tx, &at, dedup.as_ref(), bodies)?;
    }
    let asked: Vec<&Reach> = [Some(&r.states), (!states).then_some(&r.bodies)].into_iter().flatten().collect();
    let out = answer(&asked);
    // debug builds, at every count: what is counted differs from a fresh walk (any blob, not only
    // those asked: a count gone wrong shows at once) leaves a linked chunk unprotected
    #[cfg(debug_assertions)]
    let counted = whole(&asked);
    tx.core.reach.things.insert(t, Arc::new(r));
    #[cfg(debug_assertions)]
    {
        let fresh = osis_base::costs::paused(|| osis_base::memo::unrecorded(|| walked_all(tx, &t, states, &|_| false)))?;
        assert_eq!(counted, fresh, "tree refs of {t:?} counted apart from a fresh walk");
    }
    Ok(out)
}

/// The blobs among `blobs` that a tree of `t`'s live states or of a body held on it links
/// (deltas, snapshots, leftovers), and the node blobs those trees link and this node does not
/// hold (`missing`: what lies below them is unknown until they are fetched), counted now (tests).
#[cfg(test)]
pub(crate) fn tree_refs_in(tx: &mut Tx<'_>, t: &Tid, blobs: &BTreeSet<BlobId>) -> Result<Trees> {
    counted(tx, t, false, |rs| Trees { blobs: blobs.iter().filter(|b| rs.iter().any(|x| x.links_to(b))).copied().collect(), missing: whole(rs).missing })
}

impl super::Engine {
    /// `tree_refs_in` in a transaction of its own (tests).
    #[cfg(test)]
    pub(crate) fn tree_refs(&mut self, tid: &Tid, blobs: &BTreeSet<BlobId>) -> Result<Trees> {
        self.run(|tx| tree_refs_in(tx, tid, blobs))
    }
}
