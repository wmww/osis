//! The compaction trigger (spec/sync-compaction.md §1 trigger), one for durable and ephemeral aspects: a
//! node that may write a content aspect writes a snapshot of it once the bodies it holds of it
//! that the snapshot would drop, two at least, cost more than `FACTOR` times the snapshot. What a
//! body costs is what dropping it frees, what holders and peers pay for it: its deltas' bytes,
//! the pages they link, the tree blobs its values link that no live state links (`body_bytes`,
//! `freed_under`), `PART_OVERHEAD` per part (`apply::memory::part_weight`, what a holder
//! spends per part) and `ENTRY_CHARGE`. Bodies kept by history (a replaced one in history, a live one
//! kept while live, spec/history.md §3) are not counted: no snapshot drops them; nor are bodies a
//! held snapshot already covers (`covered_already`): they drop without a new one.

use crate::apply::memory::{each_page, part_weight};
use crate::engine::{Engine, Tx};
use crate::error::{Error, Result};
use osis_base::{Ak, BlobId, CommitId, Link, Tid, Ts};
use osis_commit::{CommitBlob, Form, Header};
use std::collections::{BTreeMap, BTreeSet};

/// A node compacts an aspect once the bodies held of it a snapshot would drop cost more than
/// this many times the snapshot (spec/sync-compaction.md §1 trigger). Performance switch between correct
/// strategies: 0 compacts whenever two bodies are held (at every write), infinity never (live
/// bodies pile up: a map's every key written apart keeps its own body, an ephemeral aspect's
/// pile up to the caps of the node and its peers, past which entries are refused). Snapshots cost O(1) per
/// byte written, amortized, for any value above 1; a peer's cap of this many times the sum of the
/// aspects' snapshots holds every ephemeral entry.
pub const FACTOR: usize = 2;

/// Bytes charged per held commit besides its parts (`part_weight`) when a node weighs the bodies
/// it holds against their snapshot: about a peer's per-entry and log record overhead plus the
/// commit header. Performance switch: 0 lets small writes pile up as entries whose overhead
/// dwarfs their bytes (a peer's cap fills with overhead the trigger never sees), infinity
/// compacts at every write.
pub const ENTRY_CHARGE: usize = 1024;

/// Whether the trigger compacts `ak`: an aspect ever compacted (`snapshot::compacted`) of
/// ordinary retention (content or the thing's setting) or role-class (`keys.0`, `secrets.0`,
/// by an admin, their replaced bodies past `ROLE_KEEP`), not `purge.0`.
pub(crate) fn compactable(ak: &Ak) -> bool {
    let a = ak.as_str();
    super::snapshot::compacted(ak) && (osis_schema::core_types::is_role_class(a) || osis_commit::retention::fixed_purge_by(a).is_none())
}

/// The trigger's state per aspect, in memory. An aspect is weighed (its bodies read) only once
/// what it may hold (`Est::held`: the cost found when last weighed plus every body counted
/// since) passes `FACTOR` times the snapshot cost last found, so the work of weighing is O(1)
/// per byte written, amortized; a change that may let bodies count without a write (a validity
/// flip, an expiry) asks for a weighing (`weigh`). Bodies held behind a gap in their
/// session count once a held body or snapshot passes it (`Est::stops`, `Trigger::gap_passed`).
/// What turns without a write (this node coming to may write it, a live bound passing) is the
/// trigger table's (`judge`, `settle`).
#[derive(Clone, Debug, Default)]
pub struct Trigger {
    est: BTreeMap<(Tid, Ak), Est>,
    /// Aspects whose `est` grew, or asked to be weighed, since the last step.
    due: BTreeSet<(Tid, Ak)>,
    /// Aspects weighed at the next step whatever their `est`.
    forced: BTreeSet<(Tid, Ak)>,
    /// Each aspect's trigger verdict as last acted on (`settle`).
    found: BTreeMap<(Tid, Ak), Judged>,
    /// Whether this process read when the trigger last acted on a bound passing
    /// (`records::TRIGGER`): the open's first durable settle reads it, to count what passed
    /// while the node was down.
    resumed: bool,
}

/// What the trigger knows of an aspect (`Trigger::est`).
#[derive(Clone, Debug, Default)]
struct Est {
    /// The held cost found when last weighed (0 after a snapshot) plus the cost of every body
    /// counted since.
    held: usize,
    /// The snapshot cost found then.
    snapshot: usize,
    /// Per session source with bodies held behind a gap when last weighed: the first counter its
    /// frontier walk did not pass (`snapshot::walk_source`; a missing or invalid body, or
    /// counters not held). A body behind it counts for nothing (no snapshot drops it) until a
    /// held body or snapshot passes the gap (`Trigger::gap_passed`), which counts every body the walk
    /// then passes: O(the bodies that start to count), so a gap that stays costs writes nothing
    /// and one closed bit by bit costs each body once.
    stops: Stops,
}

impl Trigger {
    /// Notes the bodies of applied commit `blob` (`id`, header `h`): each part on a compactable
    /// aspect is held (`part_held`).
    pub(crate) fn applied(tx: &mut Tx<'_>, id: &CommitId, h: &Header, blob: &CommitBlob) -> Result<()> {
        for ai in 0..h.aspects.len() {
            // a body written below a grant without history's floor owes the state it carries (spec/keys.md §17 Passing on)
            crate::rotation::floors::late_part(tx, id, h, ai)?;
            Trigger::part_held(tx, id, h, blob, ai)?;
        }
        Ok(())
    }

    /// Part `ai` of commit `id` (header `h`, blob `blob`) is held from now on, applied or late:
    /// what its aspect may hold grows by its cost (`counts`). A snapshot adds nothing of its own:
    /// only writes make one stale, and only what they add makes the trigger weigh (so two
    /// writers never compact each other's snapshots in turn); but its frontier may pass a gap
    /// bodies were held behind, and a body may fill one: those bodies count then (`gap_passed`). A
    /// body behind a gap counts for nothing.
    pub(crate) fn part_held(tx: &mut Tx<'_>, id: &CommitId, h: &Header, blob: &CommitBlob, ai: usize) -> Result<()> {
        let Some(a) = h.aspects.get(ai) else { return Ok(()) };
        if !compactable(&a.ak) {
            return Ok(());
        }
        let k = (a.tid, a.ak.clone());
        if h.kind.is_compaction() {
            return Trigger::snapshot_held(tx, id, &k);
        }
        if !h.kind.has_own_writes() {
            return Ok(());
        }
        if let Some(crate::engine::Owned::Range { src, lo, hi }) = crate::engine::Owned::of(h, id, ai)
            && let Some(stop) = tx.core.compaction.est.get(&k).and_then(|e| e.stops.get(&src)).copied()
        {
            // it fills the gap (holds its first counter), or may pass it as a durable own whole
            // replace: the walk goes on from the gap (a replace passes it only as the first
            // range held past it, as in the writer's walk)
            let fills = lo <= stop && stop < hi || lo > stop && !a.ak.ephemeral() && super::snapshot::own_replace(tx.core, id, &k.0, &k.1);
            if fills {
                return Trigger::gap_passed(tx, &k, &src, stop, lo.min(stop), Some((id, blob)));
            }
            if lo > stop {
                return Ok(());
            }
        }
        Trigger::held_counts(tx, id, &k, blob, ai)
    }

    /// Snapshot `s` on `k` is held: each source whose gap its frontier passes counts the bodies
    /// held behind it (`gap_passed`).
    fn snapshot_held(tx: &mut Tx<'_>, s: &CommitId, k: &(Tid, Ak)) -> Result<()> {
        let Some(stops) = tx.core.compaction.est.get(k).map(|e| e.stops.clone()).filter(|x| !x.is_empty()) else { return Ok(()) };
        if !super::snapshot::claims(tx.core, s, &k.0, &k.1) {
            return Ok(());
        }
        let Some(fr) = tx.core.held_snapshots(k).find(|x| x.1 == *s).map(|x| x.2.clone()) else { return Ok(()) };
        for (src, stop) in stops {
            let f = fr.of(&src);
            if f >= stop {
                Trigger::gap_passed(tx, k, &src, f.saturating_add(1), stop, None)?;
            }
        }
        Ok(())
    }

    /// A gap of session `src` on `k` is passed: its frontier walk goes on from `next` (its first
    /// counter not reflected now) through the held ranges starting at `from` on
    /// (`snapshot::walk_source`, the writer's own walk). Each body it passes counts
    /// (`held_counts`; `filler`, the one passing it, by its blob in hand), and the source's stop
    /// moves to where the walk stops, if it does. O(the bodies passed).
    fn gap_passed(tx: &mut Tx<'_>, k: &(Tid, Ak), src: &osis_crdt::Source, next: u64, from: u64, filler: Option<(&CommitId, &CommitBlob)>) -> Result<()> {
        let mut passed = Vec::new();
        let (stop, stopped) = {
            let core = &*tx.core;
            let valid_on = |c: &CommitId| super::snapshot::claims(core, c, &k.0, &k.1);
            let ranges = core.ix.ranges.get(&(k.0, k.1.clone(), src.clone())).into_iter().flat_map(|r| r.range((from, CommitId([0; 32]))..));
            let resets = |c: &CommitId| !k.1.ephemeral() && super::snapshot::own_replace(core, c, &k.0, &k.1);
            super::snapshot::walk_source(&valid_on, &resets, ranges, next, u64::MAX, &mut |c| passed.push(c))
        };
        if let Some(e) = tx.core.compaction.est.get_mut(k) {
            if stopped {
                e.stops.insert(src.clone(), stop);
            } else {
                e.stops.remove(src);
            }
        }
        for c in passed {
            let Some(ai) = tx.core.ix.commits.get(&c).and_then(|m| m.aspect(&k.0, &k.1)) else { continue };
            match filler {
                Some((f, b)) if *f == c => Trigger::held_counts(tx, &c, k, b, ai)?,
                _ => {
                    if let Some(b) = tx.get_commit(&c)? {
                        Trigger::held_counts(tx, &c, k, &b, ai)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// `counts` for a held part, unless its setting keeps it while live (spec/history.md §3 Kept
    /// while live) and it is in history, as the weighing looks at it (`droppable`): no
    /// snapshot's to drop, it counts once it leaves history (`leaving::left`) or the live bound
    /// passes (the trigger table, `settle`). A role-class body whose bound passed since the table
    /// last acted on its aspect is the table's to count. One passed by a gap may have left
    /// already, uncounted then (`Est::stops`).
    fn held_counts(tx: &mut Tx<'_>, c: &CommitId, k: &(Tid, Ak), blob: &CommitBlob, ai: usize) -> Result<()> {
        if uncounted(tx, c, k, ai) {
            return Ok(());
        }
        Trigger::counts(tx, c, &k.0, &k.1, blob, ai)
    }

    /// Part `ai` of `blob` (commit `c`) on `(tid, ak)` may count for the trigger from now on
    /// (applied, or out of history): what `(tid, ak)` may hold grows by its deltas' cost; by
    /// nothing where no cover drops it (`retention::drops_as_covered`: a purge's leftover), as
    /// the weighing counts it. Its tree blobs a drop frees are those the joins since unlinked,
    /// counted as they unlink them (`unlinked`). A snapshot (out of history) counts no deltas,
    /// as the weighing (`Candidate::body`); a body behind a gap of its session (`Est::stops`)
    /// nothing.
    pub(crate) fn counts(tx: &mut Tx<'_>, c: &CommitId, tid: &Tid, ak: &Ak, blob: &CommitBlob, ai: usize) -> Result<()> {
        let now = tx.now().0;
        if !compactable(ak) || tx.core.ix.commits.get(c).is_some_and(|m| !super::drops_as_covered(tx.core, c, m, ai, now)) {
            return Ok(());
        }
        let k = (*tid, ak.clone());
        if let Some(crate::engine::Owned::Range { src, lo, .. }) = crate::engine::Owned::of(&blob.header, c, ai)
            && tx.core.compaction.est.get(&k).and_then(|e| e.stops.get(&src)).is_some_and(|stop| lo > *stop)
        {
            return Ok(());
        }
        if blob.header.kind.is_compaction() {
            return Ok(());
        }
        let w = body_bytes(tx, blob, ai)?;
        tx.core.compaction.add((*tid, ak.clone()), part_weight(w.bytes).saturating_add(ENTRY_CHARGE));
        Ok(())
    }

    fn add(&mut self, k: (Tid, Ak), cost: usize) {
        let e = self.est.entry(k.clone()).or_default();
        e.held = e.held.saturating_add(cost);
        self.due.insert(k);
    }

    /// A join on `(tid, ak)` turned the large values its reach linked from `before` to `after`
    /// (`roots`): what `(tid, ak)` may hold grows by the bytes of the trees it unlinked that the
    /// new ones do not link (an edit's replaced chunks, a large value set to a small one's whole
    /// tree), which a drop of the bodies linking them frees (`unlinked_len`).
    pub(crate) fn unlinked(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, before: &BTreeMap<BlobId, Link>, after: &BTreeMap<BlobId, Link>) -> Result<()> {
        let gone: Vec<Link> = before.values().filter(|l| !after.contains_key(&l.blob)).copied().collect();
        if gone.is_empty() {
            return Ok(());
        }
        let new: Vec<Link> = after.values().filter(|l| !before.contains_key(&l.blob)).copied().collect();
        let len = unlinked_len(tx, &gone, &new)?;
        if len > 0 {
            tx.core.compaction.add((*tid, ak.clone()), usize::try_from(len).unwrap_or(usize::MAX));
        }
        Ok(())
    }

    /// `k` was due at a node that may not write it: its estimate stays at least due, so it is
    /// weighed once a step finds it due again (`settle`: once this node may write it).
    fn owe(&mut self, k: (Tid, Ak)) {
        let e = self.est.entry(k).or_default();
        e.held = e.held.max(FACTOR.saturating_mul(e.snapshot).saturating_add(1));
    }

    /// Aspect `k`'s weighing or snapshot failed (its own data, `Engine::compactions`): it is
    /// weighed again once what it may hold passes `FACTOR` times its estimate now (or when asked,
    /// `weigh`), not at its next body. Each try reads its bodies and encodes its state, so tries
    /// cost about what the bodies since brought (a geometric series), never a state encode per
    /// body; a failure that the state's growth cures is tried again within that.
    fn failed(&mut self, k: &(Tid, Ak)) {
        let e = self.est.entry(k.clone()).or_default();
        e.snapshot = e.snapshot.max(e.held).max(1);
    }

    /// `k` is weighed at the next step whatever its estimate.
    pub(crate) fn weigh(&mut self, k: (Tid, Ak)) {
        if compactable(&k.1) {
            self.forced.insert(k.clone());
            self.due.insert(k);
        }
    }
}

/// The large values state `st` links at delta `d`'s reach, by root (`Trigger::unlinked`); none
/// where `ak` is not compactable.
pub(crate) fn roots(ak: &Ak, st: &osis_crdt::Fragment, d: &osis_crdt::Fragment) -> BTreeMap<BlobId, Link> {
    let mut v = Vec::new();
    if compactable(ak) {
        st.reach(d).values(&mut |x| crate::engine::large::links_in(x, &mut v));
    }
    v.into_iter().map(|l| (l.blob, l)).collect()
}

/// One node of a tree as `unlinked_len` walks it: its link, its level (0 a chunk, or a node not
/// held, walked no further) and the plaintext length its parent states under it.
type Walked = (Link, u64, u64);

/// A tree node's level and links with their lengths.
type Node = (u64, Vec<(Link, u64)>);

/// A held tree node (`Node`); `None` when not held or no node (a chunk). Unchecked against its
/// content hash: the trigger's estimate.
fn node_at(tx: &mut Tx<'_>, link: &Link) -> Result<Option<Node>> {
    let Some(blob) = tx.blobs.get(&link.blob)? else { return Ok(None) };
    let Ok((_, pt)) = osis_blob::open(&blob, &osis_crypto::Secret32::from_bytes(link.key)) else { return Ok(None) };
    Ok(osis_blob::tree::parse_node(&pt).ok())
}

/// A root as `unlinked_len` starts from it: its level and the length its node states.
fn rooted(tx: &mut Tx<'_>, l: &Link) -> Result<Walked> {
    Ok(match node_at(tx, l)? {
        Some((level, kids)) => (*l, level, kids.iter().fold(0u64, |a, (_, n)| a.saturating_add(*n))),
        None => (*l, 0, 0),
    })
}

/// The plaintext bytes under the trees `gone` that the trees `kept` do not hold, by the lengths
/// their nodes state. Both are walked down from their roots, level by level, the higher first,
/// only where they differ: a blob both reach holds the same subtree (a node is immutable), so an
/// edit's walk costs its changed nodes and their links, whatever the value's size; with nothing
/// kept, the roots' lengths alone. Each side reads a blob once, and a node only at the level its
/// parent gives it (else it counts as a chunk of its length), so a hostile tree costs no more
/// than its blobs.
fn unlinked_len(tx: &mut Tx<'_>, gone: &[Link], kept: &[Link]) -> Result<u64> {
    let mut a: Vec<Walked> = gone.iter().map(|l| rooted(tx, l)).collect::<Result<_>>()?;
    let mut b: Vec<Walked> = kept.iter().map(|l| rooted(tx, l)).collect::<Result<_>>()?;
    let (mut seen_a, mut seen_b) = (BTreeSet::new(), BTreeSet::new());
    loop {
        a.retain(|x| seen_a.insert(x.0.blob));
        b.retain(|x| seen_b.insert(x.0.blob));
        a.retain(|x| !seen_b.contains(&x.0.blob));
        b.retain(|x| !seen_a.contains(&x.0.blob));
        let top = a.iter().chain(&b).map(|x| x.1).max().unwrap_or(0);
        if a.is_empty() || b.is_empty() || top == 0 {
            return Ok(a.iter().fold(0u64, |s, x| s.saturating_add(x.2)));
        }
        for side in [&mut a, &mut b] {
            let mut next = Vec::with_capacity(side.len());
            for x in std::mem::take(side) {
                if x.1 < top {
                    next.push(x);
                    continue;
                }
                // a node not held, or not at its level, is walked no further: as a chunk
                match node_at(tx, &x.0)? {
                    Some((level, kids)) if level == x.1 => next.extend(kids.into_iter().map(|(l, n)| (l, level - 1, n))),
                    _ => next.push((x.0, 0, x.2)),
                }
            }
            *side = next;
        }
    }
}

/// What part `ai` of a body weighs before its trees (`body_bytes`).
struct Weighed {
    /// Its deltas' bytes and the pages held here they link.
    bytes: usize,
    /// Those pages.
    pages: BTreeSet<BlobId>,
}

/// What part `ai` of `blob` weighs: its deltas and the pages held here they link
/// (`apply::memory::each_page`), either class. A delta that is not one CBOR value weighs its
/// bytes.
fn body_bytes(tx: &mut Tx<'_>, blob: &CommitBlob, ai: usize) -> Result<Weighed> {
    let mut sum = 0usize;
    let mut pages = BTreeSet::new();
    if let Some(p) = blob.part(ai) {
        sum = sum.saturating_add(p.delta.len());
        let r = each_page(tx, &p.delta, &mut |b, _| {
            sum = sum.saturating_add(b.len());
            pages.insert(osis_blob::blob_id(b));
            Ok(())
        });
        match r {
            Ok(()) | Err(Error::BadInput(_)) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(Weighed { bytes: sum, pages })
}

/// The blobs under part `ai` of commit `c` (its values' trees, through its pages and held nodes)
/// that no live state of `tid` links, none in `seen` (a blob two bodies link is freed once), not
/// `pages`: what a drop of the part frees of its trees (spec/sync-compaction.md §1). The walk stops at a
/// blob a live state links (a node is immutable: its subtree is linked too), so it costs what it
/// frees and the nodes above it. `None` while a live tree is not all held (as
/// `retention::freed` judges, nothing is freed then).
fn freed_under(tx: &mut Tx<'_>, tid: &Tid, c: &CommitId, ai: usize, pages: &BTreeSet<BlobId>, seen: &mut BTreeSet<BlobId>) -> Result<Option<Vec<BlobId>>> {
    let Some(dedup) = tx.core.dedup(tid) else { return Ok(Some(Vec::new())) };
    let mut level: Vec<(Link, bool)> = super::freed::part_links(tx, c, ai)?.into_iter().map(|l| (l, false)).collect();
    let mut out = Vec::new();
    while !level.is_empty() {
        level.retain(|(l, _)| seen.insert(l.blob));
        let ids: BTreeSet<BlobId> = level.iter().map(|(l, _)| l.blob).collect();
        let linked = crate::engine::tree_refs::state_refs_in(tx, tid, &ids)?;
        if !linked.missing.is_empty() {
            return Ok(None);
        }
        let mut next = Vec::new();
        for (l, leaf) in std::mem::take(&mut level) {
            if linked.blobs.contains(&l.blob) {
                continue;
            }
            if !pages.contains(&l.blob) {
                out.push(l.blob);
            }
            if leaf {
                continue;
            }
            if let Some(b) = tx.blobs.get(&l.blob)?
                && let Some((chunks, kids)) = crate::engine::large::kids_of(Some(&dedup), &crate::engine::large::opens(&l), &b)
            {
                next.extend(kids.into_iter().map(|k| (k, chunks)));
            }
        }
        level = next;
    }
    Ok(Some(out))
}

/// The bytes of the blobs among `blobs` held here, by length (none read).
fn held_bytes<'b>(tx: &mut Tx<'_>, blobs: impl Iterator<Item = &'b BlobId>) -> Result<usize> {
    let mut sum = 0usize;
    let mut n = 0u64;
    for b in blobs {
        n += 1;
        if tx.blobs.held(b)? {
            sum = sum.saturating_add(tx.blobs.len(b)?.map_or(0, |l| usize::try_from(l).unwrap_or(usize::MAX)));
        }
    }
    // counted: tests read that the trigger's work per write is flat in a value's size
    osis_base::costs::count("compact: tree blobs sized", n);
    Ok(sum)
}

/// The bodies held of `(tid, ak)` a snapshot written now would cover and drop, with their part
/// and its cost: those a cover drops (`retention::drops_as_covered`, the drop's own judgment: a
/// purge's leftover stays), whose writes the snapshot claims (its frontier walk passes them or
/// `Absorbed` lists them: `snapshot::claims`, the writer's own judgment; not one behind an
/// invalid or missing body of its session), and not ones with an expiry, which no snapshot
/// covers. Counted otherwise, a body no snapshot drops would fire the trigger at every step.
/// A leftover counts as a part with no delta bytes. Also,
/// per session source with a body held behind a gap its walk did not pass, where it stopped
/// (`Est::stops`). Whether each is past its keep bound is the caller's (`Load::of`). Where
/// the setting keeps live bodies, only bodies out of history are looked at
/// (`droppable`): kept ones are neither read nor walked past, so a weighing costs what it may
/// drop, not the kept history.
fn candidates(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, me: Tid) -> Result<(Vec<Candidate>, Stops)> {
    let memory = ak.ephemeral();
    let now = tx.now().0;
    let pool = droppable(tx, tid, ak);
    // (commit, part, judged by ID, a snapshot)
    let ids: Vec<(CommitId, usize, bool, bool)> = pool
        .into_iter()
        .filter_map(|c| {
            let m = tx.core.ix.commits.get(&c)?;
            let ai = m.aspect(tid, ak).filter(|ai| m.holds(*ai) && m.valid_at(*ai) && super::drops_as_covered(tx.core, &c, m, *ai, now))?;
            m.header.aspects.get(ai).filter(|_| m.header.expires.is_none())?;
            Some((c, ai, super::snapshot::by_id(m.header.kind, m.header.form), m.view.kind.is_compaction()))
        })
        .collect();
    // counted: tests read how many bodies the trigger weighs
    osis_base::costs::count("compact: bodies weighed", ids.len() as u64);
    // per session source of a candidate, the last counter to walk to
    let mut upto: BTreeMap<osis_crdt::Source, u64> = BTreeMap::new();
    for (c, ai, by_id, snapshot) in &ids {
        if *by_id || *snapshot {
            continue;
        }
        if let Some(crate::engine::Owned::Range { src, lo, .. }) = tx.core.ix.commits.get(c).and_then(|m| crate::engine::Owned::of(&m.header, c, *ai)) {
            let e = upto.entry(src).or_insert(lo);
            *e = (*e).max(lo);
        }
    }
    let valid_on = |c: &CommitId| super::snapshot::claims(tx.core, c, tid, ak);
    let (frontiers, reflected) = super::snapshot::frontiers_upto(tx, tid, ak, memory, &valid_on, Some(&upto));
    let mut stops = Stops::new();
    // (commit, part, its weight, a snapshot)
    let mut weighed = Vec::new();
    for (c, ai, by_id, snapshot) in ids {
        // a snapshot is no body the trigger counts: each author keeps its own ephemeral one until
        // its next (spec/sync-compaction.md §2), so two authors' would make each compact the other's forever.
        // But the tree blobs it links that no live state links go with it when the new snapshot
        // covers it (durable; ephemeral, the author's own): the bulk of a large value's replaced
        // tree, linked by the snapshot that last carried it
        if snapshot && memory && tx.core.ix.commits.get(&c).is_none_or(|m| m.header.author != me) {
            continue;
        }
        if !snapshot && !by_id && !reflected.contains(&c) {
            if let Some(crate::engine::Owned::Range { src, .. }) = tx.core.ix.commits.get(&c).and_then(|m| crate::engine::Owned::of(&m.header, &c, ai)) {
                let stop = frontiers.of(&src).saturating_add(1);
                stops.insert(src, stop);
            }
            continue;
        }
        if !snapshot && !memory && covered_already(tx, &c, tid, ak)? {
            continue;
        }
        let Some(blob) = tx.get_commit(&c)? else { continue };
        weighed.push((c, ai, body_bytes(tx, &blob, ai)?, snapshot));
    }
    // the tree blobs a drop frees: those no live state of the thing links (the tree memo,
    // `tree_refs::state_refs_in`), none while a tree is not all held (as `retention::freed` judges)
    let mut seen = BTreeSet::new();
    let mut trees = Vec::with_capacity(weighed.len());
    for (c, ai, w, _) in &weighed {
        trees.push(freed_under(tx, tid, c, *ai, &w.pages, &mut seen)?);
    }
    let all = trees.iter().all(Option::is_some);
    let mut out = Vec::new();
    for ((c, ai, w, snapshot), mine) in weighed.into_iter().zip(trees) {
        let mine = mine.filter(|_| all).unwrap_or_default();
        let tree = held_bytes(tx, mine.iter())?;
        let cost = if snapshot { tree } else { part_weight(w.bytes.saturating_add(tree)).saturating_add(ENTRY_CHARGE) };
        if cost > 0 {
            out.push(Candidate { c, ai, cost, body: !snapshot });
        }
    }
    Ok((out, stops))
}

/// Whether a held valid snapshot of `(tid, ak)` already drops durable body `c` as its cover
/// (node-sync's covered drops, the compaction agreement: `bounds::valid_snapshot_held`,
/// `retention::own_kept_under`, `snapshot::drops_under`), so that it goes whether or not this
/// node writes one: a new snapshot frees nothing by it, and counting it would make the trigger
/// turn on whether a redundant body (a stale copy, a lagging holder's) passed through before
/// its drop. A live own body under another node's snapshot stays (spec/sync-compaction.md §1 own bodies),
/// so it counts.
fn covered_already(tx: &mut Tx<'_>, c: &CommitId, tid: &Tid, ak: &Ak) -> Result<bool> {
    let snaps: Vec<CommitId> = tx.core.held_snapshots(&(*tid, ak.clone())).map(|x| x.1).filter(|s| super::bounds::valid_snapshot_held(tx.core, s, tid, ak)).collect();
    for s in snaps {
        if !super::own_kept_under(tx, &s, c, tid, ak)? && super::snapshot::drops_under(tx, &s, c, tid, ak)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Per session source, the first counter its frontier walk did not pass (`Est::stops`).
type Stops = BTreeMap<osis_crdt::Source, u64>;

/// What a snapshot written now would drop of one held body (`candidates`).
struct Candidate {
    c: CommitId,
    ai: usize,
    /// What the drop frees.
    cost: usize,
    /// A body the trigger counts (not a snapshot: only its replaced tree blobs count).
    body: bool,
}

/// The held bodies of `(tid, ak)` a snapshot may drop now. Where its setting keeps live bodies
/// (spec/history.md §3 Kept while live), a body is kept while live or in history, so only the
/// replaced ones out of history (`leaving` rows up to the cursor) may go; elsewhere, and on a
/// role-class aspect (each body kept `ROLE_KEEP` from its own `ts`), every held body (history
/// then keeps only under a setting that changed, or a purge floor: `Load::of` reads the keep
/// bounds).
fn droppable(tx: &Tx<'_>, tid: &Tid, ak: &Ak) -> BTreeSet<CommitId> {
    let key = (*tid, ak.clone());
    let ix = &tx.core.ix;
    if osis_commit::retention::role_kept(ak.as_str()) || super::history::of(tx.core, tid, ak).live_until(Ts::MAX) <= tx.now().0 {
        return ix.by_aspect.get(&key).into_iter().flatten().map(|(_, c)| *c).collect();
    }
    let mut out = BTreeSet::new();
    // the rows narrow what is weighed, never what goes: a row is a schedule, maybe late or set on
    // a live part (a kill's row on a snapshot carrying none of the dead writes), and every drop
    // judges its body's keep bound from the held set (`part_keep`: node-sync's covered drops,
    // `memory::drop_covered`), as `Load::of` does for what counts; a late row only delays a snapshot
    if let Some(Some(last)) = ix.leave_from.get(&key).copied() {
        out.extend(ix.leaving.get(&key).into_iter().flat_map(|s| s.range(..=last)).map(|p| p.1));
    }
    for o in ix.gone.get(&key).into_iter().flatten() {
        match o {
            crate::engine::Owned::Commit(c) => {
                out.insert(*c);
            }
            crate::engine::Owned::Range { src, lo, .. } => {
                let r = ix.ranges.get(&(*tid, ak.clone(), src.clone()));
                out.extend(r.into_iter().flat_map(|m| m.range((*lo, CommitId([0; 32]))..)).take_while(|((l, _), _)| l == lo).map(|((_, c), _)| *c));
            }
            crate::engine::Owned::Dots { src, ctrs } => {
                let Some(r) = ix.ranges.get(&(*tid, ak.clone(), src.clone())) else { continue };
                for ctr in ctrs {
                    // the range holding the counter
                    out.extend(r.range(..=(*ctr, CommitId([0xff; 32]))).next_back().filter(|(_, hi)| *ctr < **hi).map(|((_, c), _)| *c));
                }
            }
        }
    }
    out
}

/// What a snapshot of `(tid, ak)` would cost as a held body: its state (without the expiring
/// writes) encoded and paged as written, its root and pages weighed as a part (as `body_bytes`
/// weighs a held one) plus `ENTRY_CHARGE`, the pages counted, not kept. `None`: no state.
fn snapshot_cost(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, me: Tid) -> Result<Option<usize>> {
    let Some(st) = super::snapshot_state(tx, tid, ak, None)? else { return Ok(None) };
    let cx = osis_commit::writer_ctx(Form::Commit, osis_commit::Kind::ContentSnapshot, osis_base::Ts::default(), me, 0, 0);
    let mut pages = Counted(0);
    let encoded = st.walk(&mut tx.txn, tid, ak, |p| osis_crdt::encode_paged_snapshot(&[0; osis_crdt::NONCE_LEN], p, &osis_crdt::Frontiers::default(), &BTreeMap::new(), &Default::default(), &cx, Some(&mut pages)));
    let bytes = match encoded {
        Ok(b) => b.len().saturating_add(pages.0),
        // encoding fails only on a malformed fragment: counted as nothing
        Err(Error::Crdt(_)) => 0,
        Err(e) => return Err(e),
    };
    Ok(Some(part_weight(bytes).saturating_add(ENTRY_CHARGE)))
}

/// A page sink keeping nothing: the bytes of the pages put (`snapshot_cost`).
struct Counted(usize);

impl osis_crdt::PageSink for Counted {
    fn put(&mut self, plaintext: &[u8]) -> std::result::Result<Link, osis_crdt::PageError> {
        self.0 = self.0.saturating_add(plaintext.len());
        let hash = osis_base::hash::hash(plaintext);
        Ok(Link { hash, blob: BlobId(hash), suite: 1, key: [0; 32], salt: [0; 16] })
    }
}

/// An aspect's load at this node (`Engine::compaction_load`): what the bodies held of it a
/// snapshot would drop cost (`held`), what the snapshot would (`snapshot`), the costliest body and
/// how many.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Load {
    pub tid: Tid,
    pub ak: Ak,
    pub held: usize,
    pub snapshot: usize,
    pub largest: usize,
    pub bodies: usize,
}

impl Load {
    /// What the bodies held of `(tid, ak)` a snapshot written now would drop cost (`candidates`
    /// past their keep-at-least bound, a live one kept while live included, read from the
    /// per-commit memo: one judgment per commit), and what the snapshot would, in the class of
    /// its aspect, with where its sources' walks stopped short of held bodies (`Est::stops`).
    /// `None`: no state.
    fn of(e: &mut Engine, tid: &Tid, ak: &Ak, me: Tid) -> Result<Option<(Load, Stops)>> {
        let class = |tx: &mut Tx<'_>| {
            if ak.ephemeral() {
                tx.set_memory();
            }
        };
        let (cands, stops) = e.run(|tx| {
            class(tx);
            candidates(tx, tid, ak, me)
        })?;
        let (mut held, mut largest, mut bodies) = (0usize, 0usize, 0usize);
        for Candidate { c, ai, cost, body } in cands {
            let keep = e.part_keeps(&c)?.get(ai).copied().unwrap_or(0);
            if !e.core.ix.commits.get(&c).is_some_and(|m| super::bounds::cover_due(&e.core, &c, m, ai, keep)) {
                continue;
            }
            held = held.saturating_add(cost);
            if body {
                largest = largest.max(cost);
                bodies += 1;
            }
        }
        let Some(snapshot) = e.run(|tx| {
            class(tx);
            snapshot_cost(tx, tid, ak, me)
        })?
        else {
            return Ok(None);
        };
        Ok(Some((Load { tid: *tid, ak: ak.clone(), held, snapshot, largest, bodies }, stops)))
    }
}

/// Whether this node may write a snapshot of `k` now (`snapshot::may_snapshot`). Where it may not,
/// `k` is owed a weighing (`Trigger::owe`), which the trigger table gives once it may (`settle`):
/// what it waits for arriving (`Later`: it waits in `Indexes::cover_waiting`,
/// `replace::wake_covers`) or a role rising.
fn owe_unwritable(tx: &mut Tx<'_>, k: &(Tid, Ak)) -> Result<bool> {
    use crate::engine::write::MayWrite;
    let may = super::snapshot::may_snapshot(tx, &k.0, &k.1, k.1.ephemeral(), tx.core.peek_ts())?;
    if may == MayWrite::Later {
        super::replace::await_cover(tx.core, &k.0, &k.1);
    }
    if may != MayWrite::Yes {
        tx.core.compaction.owe(k.clone());
    }
    Ok(may == MayWrite::Yes)
}

/// What the trigger table judges of a compactable aspect (`judge`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Judged {
    /// This node may write a snapshot of it now, as far as its role, its thing
    /// (`snapshot::may_snapshot_held`) and `Indexes::cover_waiting` tell.
    may: bool,
    /// The next live bound of its bodies to pass (wall ms; spec/history.md §3 Kept while live):
    /// the setting's `keep` until T alone, or a role-class body's `ROLE_KEEP` from its own `ts`,
    /// the earliest not passed; `NEVER` kept for good, 0 none.
    live: u64,
}

/// The trigger table's place in the fixed order (`memo::Verdicts`): it reads
/// `Indexes::cover_waiting`, which the may-write table (5) writes; no table reads its acts.
const STRATUM: u8 = super::replace::STRATUM;

/// The trigger table (`Tables::trigger`): what turns an aspect due without a write.
pub(crate) type Table = osis_base::memo::Verdicts<(Tid, Ak), Option<Judged>>;

/// A new table, its subjects the aspects of `Indexes::by_aspect`.
pub(crate) fn table(by_aspect: &crate::engine::maps::JSetMap<(Tid, Ak), (Ts, CommitId)>) -> Table {
    osis_base::memo::Verdicts::new("trigger", STRATUM, by_aspect.feed(), by_aspect.removals())
}

/// The trigger verdict of aspect `k` (`Judged`; `None`: not compactable), `skip` the writer-rule
/// test switch (`Core::skip_writer_rules`). Reads no body: the role and the thing's state, the
/// setting timeline and, for a role-class aspect, where the clock stands among its bodies by
/// `ts` (`Indexes::by_aspect`, read per aspect).
fn judge(st: &crate::engine::State, k: &(Tid, Ak), skip: bool) -> Option<Judged> {
    let (tid, ak) = (&k.0, &k.1);
    if !compactable(ak) {
        return None;
    }
    // scale checks: judged only as what it reads moves
    osis_base::costs::count("trigger: judged", 1);
    let may = !st.ix.cover_waiting.contains(k) && super::snapshot::may_snapshot_held(st, tid, ak, ak.ephemeral(), skip);
    let live = match osis_commit::retention::role_kept(ak.as_str()) {
        true => st.time.at(|now| {
            let b = st.ix.by_aspect.get(k).and_then(|s| s.range((first_live(now), CommitId([0; 32]))..).next().map(|x| role_bound(x.0)));
            (b.unwrap_or(0), b)
        }),
        false => match super::history::of(st, tid, ak).live_until(Ts::MAX) {
            t if t == super::history::NEVER || t == 0 => t,
            t if st.time.reached(t) => 0,
            t => t,
        },
    };
    Some(Judged { may, live })
}

/// A role-class body's live bound: `ROLE_KEEP` from its `ts` (`history::Kept::live_until`).
fn role_bound(ts: Ts) -> u64 {
    ts.wall_ms().0.saturating_add(osis_base::format::ROLE_KEEP_MS)
}

/// The least `ts` whose role bound (`role_bound`) is past wall ms `now`.
fn first_live(now: u64) -> Ts {
    now.saturating_add(1).checked_sub(osis_base::format::ROLE_KEEP_MS).and_then(|w| Ts::make(osis_base::Time(w), 0)).unwrap_or(Ts::ZERO)
}

/// Whether part `ai` of `c` on `k` is not the trigger's to count now (`Trigger::held_counts`):
/// kept while live and in history (not out of it, not gone), its live bound ahead, or a
/// role-class body whose bound the trigger table passes when it next acts (`settle` counts it).
fn uncounted(tx: &Tx<'_>, c: &CommitId, k: &(Tid, Ak), ai: usize) -> bool {
    if super::leaving::out_of_history(tx.core, c, &k.0, &k.1) || super::is_gone(tx.core, c, ai) {
        return false;
    }
    let written = tx.core.ix.commits.get(c).map_or(Ts::ZERO, |m| m.view.ts);
    let live = super::history::of(tx.core, &k.0, &k.1).live_until(written);
    let passing = osis_commit::retention::role_kept(k.1.as_str()) && tx.core.compaction.found.get(k).is_some_and(|f| f.live != 0 && f.live <= live);
    live > tx.now().0 || passing
}

/// Acts on every aspect whose trigger verdict moved since acted on (`act`). A memory transaction
/// acts on ephemeral aspects only: the rest are given again at the next.
///
/// What was acted on (`Trigger::found`) is memory, kept by a rollback as the estimates are
/// (`Core::rollback_classes`), not restored: an act only asks for work (a weighing, a body
/// counted, an estimate made due), so an act a rollback undid the inputs of leaves extra work,
/// never lost work, and the verdict judged again afterwards is acted on from what was found.
/// When it last acted on a durable aspect's bound passing is durable (`records::TRIGGER`), so
/// the open's first durable settle counts the bounds that passed after it, while the node was
/// down (`act`); a rollback leaves it earlier, which counts a bound again at most.
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<()> {
    let Some(mut t) = tx.core.tables.trigger.take() else { return Ok(()) };
    if !t.may_be_due() {
        tx.core.tables.trigger = Some(t);
        return Ok(());
    }
    let skip = tx.core.skip_writer_rules;
    // an aspect no longer held is no subject: what the trigger keeps of it goes
    let present = |tx: &mut Tx<'_>, k: &(Tid, Ak)| {
        let held = tx.core.ix.by_aspect.contains_key(k);
        if !held {
            tx.core.compaction.found.remove(k);
            tx.core.compaction.est.remove(k);
        }
        held
    };
    let keys = t.due(tx, present, |tx, k| judge(crate::engine::judge::Judge::of(tx).st(), k, skip), |tx, k, v| tx.core.compaction.found.get(k) == v.as_ref());
    let memory_only = tx.txn.is_memory();
    let due: Vec<((Tid, Ak), Option<Judged>)> = keys.into_iter().filter(|k| !memory_only || k.1.ephemeral()).filter_map(|k| t.verdict(&k).map(|v| (k, v))).collect();
    tx.core.tables.trigger = Some(t);
    let now = tx.now().0;
    let resumed = match memory_only || tx.core.compaction.resumed {
        true => None,
        false => {
            tx.core.compaction.resumed = true;
            let at = tx.txn.get_local(crate::engine::records::TRIGGER)?.and_then(|b| <[u8; 8]>::try_from(b.as_slice()).ok()).map_or(0, u64::from_be_bytes);
            // written by a clock since set back: the bounds after now count again (at most twice),
            // else none passing while down before the clock is back there would
            if at > now {
                tx.txn.put_local(crate::engine::records::TRIGGER, &now.to_be_bytes(), osis_store::Shred::No)?;
            }
            Some(at.min(now))
        }
    };
    let mut passed = false;
    for (k, v) in due {
        passed |= act(tx, &k, v, resumed)? && !k.1.ephemeral();
    }
    if passed && !memory_only {
        tx.txn.put_local(crate::engine::records::TRIGGER, &now.to_be_bytes(), osis_store::Shred::No)?;
    }
    Ok(())
}

/// The act on aspect `k` for verdict `v`, from what was last acted on: first judged (an open, an
/// aspect new here), an aspect of two bodies or more this node may not write and holds no
/// estimate of is owed a weighing (`Trigger::owe`: the estimates went with the last process,
/// and what it may not write it could not keep within `FACTOR`), and at an open (`resumed`: when
/// the trigger last acted on a bound passing) one it may write counts the bounds that passed
/// since, which no process saw pass; come to may write, it is due (through its estimate: weighed
/// only if owed one or grown past it); a live bound passed, what it kept counts: a setting's
/// (one bound for every body) by a weighing, a role-class aspect's (one per body) by each body
/// whose bound passed (`count_passed`, O(those bodies)). Whether a bound passed.
fn act(tx: &mut Tx<'_>, k: &(Tid, Ak), v: Option<Judged>, resumed: Option<u64>) -> Result<bool> {
    let Some(v) = v else {
        tx.core.compaction.found.remove(k);
        return Ok(false);
    };
    let now = tx.now().0;
    let Some(f) = tx.core.compaction.found.insert(k.clone(), v) else {
        if !v.may {
            let two = tx.core.ix.by_aspect.get(k).is_some_and(|s| s.iter().nth(1).is_some());
            if two && !tx.core.compaction.est.contains_key(k) {
                tx.core.compaction.owe(k.clone());
            }
            return Ok(false);
        }
        let Some(after) = resumed.filter(|t| *t < now) else { return Ok(false) };
        if osis_commit::retention::role_kept(k.1.as_str()) {
            return count_passed(tx, k, after, now);
        }
        let bound = super::history::of(tx.core, &k.0, &k.1).live_until(Ts::MAX);
        if bound == super::history::NEVER || bound <= after || bound > now {
            return Ok(false);
        }
        tx.core.compaction.weigh(k.clone());
        return Ok(true);
    };
    if v.may && !f.may {
        tx.core.compaction.due.insert(k.clone());
    }
    if f.live == v.live || f.live == 0 {
        return Ok(false);
    }
    if !osis_commit::retention::role_kept(k.1.as_str()) {
        if v.live < f.live {
            tx.core.compaction.weigh(k.clone());
        }
        return Ok(f.live <= now);
    }
    if f.live > now {
        return Ok(false);
    }
    count_passed(tx, k, f.live - 1, now)
}

/// Counts each body of role-class aspect `k` whose live bound lies after `after` and at or before
/// `now` (`Trigger::counts`), unless out of history or gone; whether any bound passed.
fn count_passed(tx: &mut Tx<'_>, k: &(Tid, Ak), after: u64, now: u64) -> Result<bool> {
    let (tid, ak) = (&k.0, &k.1);
    let passed: Vec<CommitId> = tx.core.ix.by_aspect.get(k).into_iter().flat_map(|s| s.range((first_live(after), CommitId([0; 32]))..(first_live(now), CommitId([0; 32])))).map(|x| x.1).collect();
    let any = !passed.is_empty();
    tx.in_class(ak.ephemeral(), |tx| {
        for c in passed {
            let Some(ai) = tx.core.ix.commits.get(&c).and_then(|m| m.aspect(tid, ak)) else { continue };
            if super::leaving::out_of_history(tx.core, &c, tid, ak) || super::is_gone(tx.core, &c, ai) {
                continue;
            }
            if let Some(b) = tx.get_commit(&c)? {
                Trigger::counts(tx, &c, tid, ak, &b, ai)?;
            }
        }
        Ok(())
    })?;
    Ok(any)
}

impl Engine {
    /// The compaction trigger (spec/sync-compaction.md §1 trigger), at each step: every aspect due whose
    /// estimate passes `FACTOR` times its last snapshot cost (or asked to be weighed) is weighed,
    /// and where the bodies a snapshot would drop, two at least, cost more than `FACTOR` times
    /// it, this node writes the snapshot if it may write the aspect (`snapshot`). Returns the
    /// snapshots written, by aspect: an ephemeral one's covered bodies are dropped as it applies
    /// (`retention::memory::drop_covered`), a durable one's by node-sync.
    pub fn compactions(&mut self) -> Result<Vec<(Tid, Ak, CommitId)>> {
        // own writes: partway through an input the due aspects wait (`engine::own`)
        if self.partway() {
            return Ok(Vec::new());
        }
        let mut due = std::mem::take(&mut self.core.compaction.due);
        let forced = std::mem::take(&mut self.core.compaction.forced);
        let mut out = Vec::new();
        while let Some(k) = due.pop_first() {
            match self.weigh_due(&k, forced.contains(&k), &mut out) {
                Ok(()) => {}
                // a failed store, however the error came back (a store or blob write that failed
                // closed the node, `Engine::closed`): the step fails, which closes the node
                Err(e) if matches!(e, Error::Store(_)) || self.closed() => return Err(e),
                // a snapshot this node cannot write (its own data, not its store) costs that aspect
                // its compaction alone: it is weighed again once its estimate grows `FACTOR`-fold
                // (`Trigger::failed`), and the step goes on to the others. Failing the step would
                // fail every step (the driver closes its connections) for as long as the aspect
                // stays so. Reported.
                Err(e) => {
                    osis_base::costs::count("compact: snapshots failed", 1);
                    self.core.compaction.failed(&k);
                    let n = crate::Note::uncommitted(vec![k.0], format!("compaction snapshot of {}: {e}", k.1.as_str()));
                    self.core.events.notify(n, self.core.mono);
                }
            }
        }
        Ok(out)
    }

    /// `compactions` of due aspect `k` (`forced`: weighed whatever its estimate), a snapshot
    /// written going to `out`.
    fn weigh_due(&mut self, k: &(Tid, Ak), forced: bool, out: &mut Vec<(Tid, Ak, CommitId)>) -> Result<()> {
        let (est, last) = self.core.compaction.est.get(k).map_or((0, 0), |e| (e.held, e.snapshot));
        if !forced && est <= FACTOR.saturating_mul(last) {
            return Ok(());
        }
        let (tid, ak) = k.clone();
        // an aspect of one body or none has nothing to compact: weighed again at its next write
        if self.core.created(&tid).is_none() || self.core.ix.by_aspect.get(k).is_none_or(|s| s.iter().nth(1).is_none()) {
            self.core.compaction.est.remove(k);
            return Ok(());
        }
        // a node that may not write the aspect leaves compaction to one that may, and owes
        // the weighing for when it may (`owe_unwritable`)
        if !self.run(|tx| owe_unwritable(tx, k))? {
            return Ok(());
        }
        let me = self.core.tid();
        // counted: tests read how often the trigger weighs and fires per write
        osis_base::costs::count("compact: aspects weighed", 1);
        let Some((l, stops)) = Load::of(self, &tid, &ak, me)? else {
            self.core.compaction.est.remove(k);
            return Ok(());
        };
        let mut held = l.held;
        if l.bodies >= 2 && l.held > FACTOR.saturating_mul(l.snapshot) {
            match self.snapshot(&tid, &ak) {
                Ok(Some(c)) => {
                    osis_base::costs::count("compact: snapshots written", 1);
                    out.push((tid, ak.clone(), c));
                    held = 0;
                }
                Ok(None) | Err(Error::Permission { .. }) => {}
                Err(e) => return Err(e),
            }
        }
        // an aspect of one body or none weighs again at its next write (O(1)): nothing kept
        if self.core.ix.by_aspect.get(k).is_none_or(|s| s.iter().nth(1).is_none()) {
            self.core.compaction.est.remove(k);
        } else {
            self.core.compaction.est.insert(k.clone(), Est { held, snapshot: l.snapshot, stops });
        }
        Ok(())
    }

    /// Tests: snapshots every ephemeral aspect held here with a body a snapshot may cover, now.
    #[cfg(test)]
    pub(crate) fn compact_memory_now(&mut self) -> Result<Vec<CommitId>> {
        let aspects: Vec<(Tid, Ak)> = self.core.ix.by_aspect.iter().filter(|(k, s)| k.1.ephemeral() && s.iter().any(|(_, c)| self.holds_memory(c))).map(|(k, _)| k.clone()).collect();
        let mut out = Vec::new();
        for (tid, ak) in aspects {
            if self.core.created(&tid).is_none() || !compactable(&ak) {
                continue;
            }
            let me = self.core.tid();
            let Some((l, _)) = Load::of(self, &tid, &ak, me)? else { continue };
            if l.bodies == 0 {
                continue;
            }
            match self.snapshot(&tid, &ak) {
                Ok(Some(c)) => out.push(c),
                Ok(None) | Err(Error::Permission { .. }) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(out)
    }

    /// Per compactable aspect held here, its load (tests, diagnostics: at a writer within
    /// `FACTOR` times the snapshot plus one body once the trigger ran).
    #[cfg(test)]
    pub(crate) fn compaction_load(&mut self) -> Result<Vec<Load>> {
        let aspects: Vec<(Tid, Ak)> = self.core.ix.by_aspect.keys().filter(|k| compactable(&k.1)).cloned().collect();
        let mut out = Vec::new();
        for (tid, ak) in aspects {
            if self.core.created(&tid).is_none() {
                continue;
            }
            let me = self.core.tid();
            if let Some((l, _)) = Load::of(self, &tid, &ak, me)? {
                out.push(l);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::local_peer::LocalPeer;
    use crate::Mutation;
    use osis_base::Value;

    /// Sets key `k` of thing `t`'s ephemeral `x:m+.0` to `v`.
    fn put(e: &mut Engine, t: Tid, k: &str, v: &str) -> CommitId {
        let mut m = Mutation::new();
        m.op(t, &Ak::new("x:m+.0").unwrap(), osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(Value::Str(k.into()))], op: osis_crdt::Op::Set(Value::Str(v.into())) }).unwrap();
        e.commit_in_memory(m).unwrap().unwrap()
    }

    /// `e` takes memory-class commit `b` as a pulled entry brings it (`Engine::note_delivered`).
    fn take(e: &mut Engine, b: &[u8]) {
        e.note_delivered(&osis_commit::CommitBlob::decode(b).unwrap());
        e.ingest_memory(b).unwrap();
    }

    fn gap_load(e: &mut Engine) -> Load {
        e.compaction_load().unwrap().into_iter().find(|l| l.ak.as_str() == "x:m+.0").unwrap()
    }

    /// The trigger's step at `e`: (aspects weighed, snapshots written).
    fn step(e: &mut Engine) -> (u64, u64) {
        osis_base::costs::take();
        e.compactions().unwrap();
        let c = osis_base::costs::take();
        let get = |k: &str| c.iter().find(|x| x.0 == k).map_or(0, |x| x.2);
        (get("compact: aspects weighed"), get("compact: snapshots written"))
    }

    /// A writer of ephemeral `x:m+.0` with its own session's bodies back after a restart, each
    /// setting key `k` to a new value: `n` bodies, a first snapshot of the first when `snap`,
    /// under history setting `keep` when given. Returns the peer and the packed snapshot (if
    /// any) and bodies, in order, none ingested.
    fn restarted(n: usize, snap: bool, keep: Option<osis_schema::History>) -> (LocalPeer, Option<Vec<u8>>, Vec<Vec<u8>>) {
        let mut lp = LocalPeer::fresh(1, osis_base::Time(1_700_000_000_000));
        let p = &mut lp.peers[0];
        let me = p.engine.tid();
        let mut m = Mutation::new();
        let t = p.engine.new_thing(&mut m, me);
        if let Some(h) = keep {
            use osis_schema::core_types as ct;
            m.set(t, &ct::RETENTION, &ct::RetentionSetting::of(Ak::new("x:m+.0").unwrap(), h)).unwrap();
        }
        p.commit(m).unwrap();
        let mut s = None;
        if snap {
            put(&mut p.engine, t, "k0", "v");
            let c = p.engine.compact_memory_now().unwrap();
            assert_eq!(c.len(), 1, "the first body covered");
            s = Some(p.engine.package(&c[0]).unwrap().unwrap().bytes);
        }
        let ids: Vec<CommitId> = (0..n).map(|i| put(&mut p.engine, t, "k", &format!("v{i}"))).collect();
        let bodies = ids.iter().map(|c| p.engine.package(c).unwrap().unwrap().bytes).collect();
        p.restart(7).unwrap();
        (lp, s, bodies)
    }

    // spec/sync-compaction.md §1 (trigger): bodies held behind a gap in their session no frontier passes
    // (the author restarted: its first body went with the snapshot that covered it) count for
    // nothing, and writes behind the gap weigh nothing; once the snapshot that reaches the gap
    // arrives, though it adds nothing of its own and no write follows, they count and the writer
    // compacts them, so what it holds stays within `FACTOR` times a snapshot and one body.
    #[test]
    fn bodies_behind_a_gap_count_once_a_snapshot_passes_it() {
        let (mut lp, snap, bodies) = restarted(8, true, None);
        let e = &mut lp.peers[0].engine;
        let mut weighed = 0;
        for (i, b) in bodies.iter().enumerate() {
            take(e, b);
            let (w, s) = step(e);
            assert_eq!(s, 0, "no frontier passes the gap");
            // the first two weigh (one body is nothing to compact; then the gap is found)
            if i >= 2 {
                weighed += w;
            }
        }
        assert_eq!(weighed, 0, "bodies behind a known gap weigh nothing");
        assert_eq!(gap_load(e).bodies, 0, "nothing counts behind the gap");
        take(e, &snap.unwrap());
        let l = gap_load(e);
        assert!(l.bodies == 8 && l.held > FACTOR * l.snapshot + l.largest, "the eight count now: {l:?}");
        assert_eq!(step(e), (1, 1), "weighed and compacted at the next step");
        let l = gap_load(e);
        assert!(l.held <= FACTOR * l.snapshot + l.largest, "{l:?}");
    }

    // spec/validity.md §5.2 Own writes: the trigger writes nothing partway through an input; what
    // the batch's bodies made due is weighed and compacted at the first step after it.
    #[test]
    fn the_trigger_waits_for_the_batch_end() {
        let (mut lp, _, bodies) = restarted(3, false, None);
        let e = &mut lp.peers[0].engine;
        e.begin_batch();
        for b in &bodies {
            take(e, b);
        }
        assert_eq!(step(e), (0, 0), "nothing partway through the batch");
        e.end_batch().unwrap();
        assert_eq!(step(e), (1, 1), "weighed and compacted after it");
    }

    // spec/sync-compaction.md §1 (trigger): a gap closed by its missing body is noticed as it arrives: the
    // bodies held behind it count then and are compacted at the next step. With a body missing
    // at every other counter, filling the gaps one by one counts each body once: the trigger
    // weighs about once per snapshot's worth of bodies passed, not at each fill, at n and 10n.
    #[test]
    fn a_gap_filled_by_its_body_counts_what_it_passes() {
        let (mut lp, _, bodies) = restarted(3, false, None);
        let e = &mut lp.peers[0].engine;
        for b in &bodies[1..] {
            take(e, b);
            e.compactions().unwrap();
        }
        assert_eq!(gap_load(e).bodies, 0, "behind the gap");
        take(e, &bodies[0]);
        assert_eq!(step(e), (1, 1), "the gap filled: weighed and compacted at the next step");
        for n in [10, 100] {
            let (mut lp, _, bodies) = restarted(2 * n, false, None);
            let e = &mut lp.peers[0].engine;
            for b in bodies.iter().skip(1).step_by(2) {
                take(e, b);
                e.compactions().unwrap();
            }
            let (mut weighed, mut written) = (0, 0);
            for b in bodies.iter().step_by(2) {
                take(e, b);
                let (w, s) = step(e);
                (weighed, written) = (weighed + w, written + s);
            }
            let l = gap_load(e);
            assert!(l.held <= FACTOR * l.snapshot + l.largest, "n={n}: {l:?}");
            assert!(written >= 1 && weighed <= n as u64 / 2, "n={n}: {weighed} weighings, {written} snapshots over {n} fills");
        }
    }

    // spec/sync-compaction.md §1 (trigger): bodies a held valid snapshot already drops as its
    // cover weigh nothing (`covered_already`): they go whether or not this node writes one. Peer 1
    // holds peer 0's three writes, then peer 0's snapshot of them, node-sync not dropping them yet.
    #[test]
    fn bodies_a_held_snapshot_covers_weigh_nothing() {
        use osis_schema::core_types as ct;
        let x = Ak::new("x:m.0").unwrap();
        let mut lp = LocalPeer::fresh(2, osis_base::Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (a, r) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid());
        let (t, _) = lp.peers[0].engine.create_with_admin(&a).unwrap();
        lp.hold(t);
        lp.peers[0].engine.grant(&t, &r, &ct::Grant { role: osis_base::Role::Write, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        lp.sync_all().unwrap();
        let send = |lp: &mut LocalPeer, c: &CommitId| {
            let pk = lp.peers[0].engine.package(c).unwrap().unwrap();
            lp.deliver(1, &pk).unwrap();
        };
        for i in 0..3 {
            lp.advance(10);
            let mut m = Mutation::new();
            m.set(t, &x, &Value::Int(i)).unwrap();
            let c = lp.peers[0].commit(m).unwrap().unwrap();
            send(&mut lp, &c);
        }
        let bodies = |lp: &mut LocalPeer| lp.peers[1].engine.compaction_load().unwrap().into_iter().find(|l| l.tid == t && l.ak == x).map_or(0, |l| l.bodies);
        assert_eq!(bodies(&mut lp), 3, "no snapshot held: each counts");
        lp.advance(10);
        let s = lp.peers[0].engine.snapshot(&t, &x).unwrap().unwrap();
        send(&mut lp, &s);
        assert_eq!(bodies(&mut lp), 0, "the held snapshot drops them all");
    }

    // spec/sync-compaction.md §1 (trigger): a snapshot this node cannot write (a local error of
    // its own, not its store's) costs that aspect alone: the step weighs and compacts the aspects
    // after it and does not fail, the failure is counted (`compact: snapshots failed`), and the failing one
    // is weighed again once what it holds doubles (`Trigger::failed`), not per body: n bodies
    // after the failure cost about log2 n weighings (each a state encode), at n and 10n; once
    // it may write, it compacts at the next weighing
    #[test]
    fn a_failing_snapshot_leaves_the_other_aspects_compacted() {
        let (x, y) = (Ak::new("x:m.0").unwrap(), Ak::new("y:m.0").unwrap());
        let mut lp = LocalPeer::fresh(1, osis_base::Time(1_700_000_000_000));
        let p = &mut lp.peers[0];
        let me = p.engine.tid();
        let mut m = Mutation::new();
        let t = p.engine.new_thing(&mut m, me);
        m.set(t, &x, &Value::Map(Default::default())).unwrap();
        m.set(t, &y, &Value::Map(Default::default())).unwrap();
        p.commit(m).unwrap();
        let fill = |p: &mut crate::local_peer::Peer, ak: &Ak, i: usize| {
            let mut m = Mutation::new();
            m.op(t, ak, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(Value::Str("k".into()))], op: osis_crdt::Op::Set(Value::Str(format!("v{i}"))) }).unwrap();
            p.commit(m).unwrap();
        };
        for i in 0..2 * FACTOR + 2 {
            fill(p, &x, i);
            fill(p, &y, i);
        }
        // x is weighed first
        p.engine.core.snapshot_fault = Some((t, x.clone()));
        osis_base::costs::take();
        // T's (the peer's node thing may be due too)
        let done = p.engine.compactions().unwrap().into_iter().filter(|c| c.0 == t).map(|c| c.1).collect::<Vec<_>>();
        let failed = osis_base::costs::take().iter().find(|c| c.0 == "compact: snapshots failed").map_or(0, |c| c.2);
        assert_eq!(done, std::slice::from_ref(&y), "y compacted, the step not failed");
        assert_eq!(failed, 1);
        let reported: Vec<_> = p.engine.noted().into_iter().filter_map(|(n, _)| match n.kind {
            osis_schema::core_types::NotificationKind::Uncommitted(x) => Some((x.things, n.details)),
            _ => None,
        }).collect();
        assert!(reported.len() == 1 && reported[0].0 == crate::events::notices::weaks([t]) && reported[0].1.contains("x:m.0"), "reported to the app: {reported:?}");
        assert!(p.engine.compactions().unwrap().is_empty(), "nothing due until x's next body");
        let weighed = |p: &mut crate::local_peer::Peer, bodies: usize| {
            osis_base::costs::take();
            for i in 0..bodies {
                fill(p, &x, i);
                assert!(p.engine.compactions().unwrap().is_empty(), "x still fails");
            }
            osis_base::costs::take().iter().find(|c| c.0 == "compact: aspects weighed").map_or(0, |c| c.2)
        };
        let (n, ten) = (weighed(p, 20), weighed(p, 200));
        assert!((1..=6).contains(&n) && (1..=6).contains(&ten), "weighings per doubling, not per body: {n} at 20 bodies, {ten} at 200 after");
        // the failure mark is memory only: after a restart x is weighed at its first body (and,
        // failing again, not at the next)
        p.restart(1).unwrap();
        p.engine.core.snapshot_fault = Some((t, x.clone()));
        assert_eq!(weighed(p, 1), 1, "weighed at the first body after a restart");
        assert_eq!(weighed(p, 1), 0, "then not at the next");
        p.engine.core.snapshot_fault = None;
        let mut tries = 0;
        let done = loop {
            fill(p, &x, tries);
            tries += 1;
            let done = p.engine.compactions().unwrap();
            if !done.is_empty() || tries > 400 {
                break done;
            }
        };
        assert_eq!(done.into_iter().map(|c| c.1).collect::<Vec<_>>(), [x], "x compacts at its next weighing ({tries} bodies)");
    }

    // spec/sync-compaction.md §1 (trigger): where the setting keeps live bodies, those that left history
    // behind a gap count once their missing body fills it, as they would had they left after.
    #[test]
    fn out_of_history_bodies_behind_a_gap_count_once_it_fills() {
        let (mut lp, _, bodies) = restarted(12, false, Some(osis_schema::History::Keep { until: None, after: Some(2_000) }));
        for b in &bodies[1..] {
            take(&mut lp.peers[0].engine, b);
        }
        lp.advance(3_000);
        lp.peers[0].tick().unwrap();
        let e = &mut lp.peers[0].engine;
        e.compactions().unwrap();
        assert_eq!(gap_load(e).bodies, 0, "behind the gap");
        take(e, &bodies[0]);
        assert_eq!(step(e), (1, 1), "the replaced bodies count once the gap fills");
    }

    // spec/sync-compaction.md §1 (trigger): two writers exchanging bodies and snapshots, with a third
    // writer's session held behind a gap at both (its first body withheld) and growing: the
    // held-back bodies weigh nothing (no snapshot passes the gap), so the two weigh and compact
    // alike with the third writing nothing or five bodies a round, each about once per own
    // write (no snapshot sets the other off), at n and 4n rounds.
    #[test]
    fn two_writers_with_a_gap_held_open_weigh_per_write() {
        use osis_base::Role;
        use osis_schema::core_types as ct;
        let run = |rounds: usize, held_back: usize| {
            let mut lp = LocalPeer::fresh(3, osis_base::Time(1_700_000_000_000));
            lp.sync_all().unwrap();
            let [a, b, x] = [0, 1, 2].map(|i| lp.peers[i].engine.tid());
            let (t, _) = lp.peers[0].engine.create_with_admin(&a).unwrap();
            lp.hold(t);
            for w in [b, x] {
                lp.peers[0].engine.grant(&t, &w, &ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None }).unwrap();
            }
            lp.sync_all().unwrap();
            put(&mut lp.peers[2].engine, t, "x", "withheld");
            let (mut weighed, mut written) = (0u64, 0u64);
            let mut out: [Vec<Vec<u8>>; 2] = [Vec::new(), Vec::new()];
            for i in 0..rounds {
                lp.advance(10);
                let xs: Vec<Vec<u8>> = (0..held_back)
                    .map(|j| {
                        let c = put(&mut lp.peers[2].engine, t, "x", &format!("v{i}.{j}"));
                        lp.peers[2].engine.package(&c).unwrap().unwrap().bytes
                    })
                    .collect();
                for n in (0..2).filter(|_| i % 4 == 0) {
                    let c = put(&mut lp.peers[n].engine, t, &format!("k{n}"), &format!("v{i}"));
                    out[n].push(lp.peers[n].engine.package(&c).unwrap().unwrap().bytes);
                }
                for (n, p) in lp.peers[..2].iter_mut().enumerate() {
                    for bytes in std::mem::take(&mut out[1 - n]).iter().chain(&xs) {
                        take(&mut p.engine, bytes);
                    }
                }
                for (p, o) in lp.peers[..2].iter_mut().zip(&mut out) {
                    osis_base::costs::take();
                    let snaps = p.engine.compactions().unwrap();
                    let c = osis_base::costs::take();
                    weighed += c.iter().find(|x| x.0 == "compact: aspects weighed").map_or(0, |x| x.2);
                    // t's: a node's own roots' snapshots (its hold of t) are its own
                    let snaps: Vec<_> = snaps.into_iter().filter(|(x, _, _)| *x == t).collect();
                    written += snaps.len() as u64;
                    for (_, _, s) in snaps {
                        o.push(p.engine.package(&s).unwrap().unwrap().bytes);
                    }
                }
            }
            (weighed, written)
        };
        for rounds in [25, 100] {
            let (quiet, busy) = (run(rounds, 0), run(rounds, 5));
            println!("{rounds} rounds (weighed, written): third writer quiet {quiet:?}, five held-back bodies a round {busy:?}");
            assert!(busy.0 <= quiet.0 + 4 && busy.1 <= quiet.1 + 2, "{rounds} rounds: the held-back bodies weighed: {quiet:?} against {busy:?}");
            // a few weighs more: the account's `holds.0` and the node thing's, which hold `t`
            assert!(busy.0 <= rounds as u64 / 2 + 7, "{rounds} rounds: {busy:?}");
        }
    }

    // spec/validity.md §2, spec/sync-compaction.md §2 (dropping covered bodies), random churn seed 913562400022 shrunk:
    // a snapshot whose writer held a body behind a gap in its session carries the body's writes
    // past its own frontier. A node holding the body judges it covered by the join, as a node
    // that dropped it under a cover that snapshot covers judges by its chain of covers; judged
    // uncovered by the frontier, the body's author placed it again at every pass for the others
    // to delete.
    #[test]
    fn held_memory_body_past_a_snapshot_frontier_judged_by_the_join() {
        use osis_base::Role;
        use osis_schema::core_types as ct;
        let mut lp = LocalPeer::fresh(2, osis_base::Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let [a, b] = [0, 1].map(|i| lp.peers[i].engine.tid());
        let (t, _) = lp.peers[0].engine.create_with_admin(&a).unwrap();
        lp.hold(t);
        lp.peers[0].engine.grant(&t, &b, &ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        lp.sync_all().unwrap();
        let ak = Ak::new("x:m+.0").unwrap();
        let w: Vec<CommitId> = ["k1", "k2", "k3"].iter().map(|k| put(&mut lp.peers[0].engine, t, k, "v")).collect();
        // b holds the first and the third: a gap at the second
        for c in [w[0], w[2]] {
            let bytes = lp.peers[0].engine.package(&c).unwrap().unwrap().bytes;
            take(&mut lp.peers[1].engine, &bytes);
        }
        let s = lp.peers[1].engine.snapshot(&t, &ak).unwrap().unwrap();
        let bytes = lp.peers[1].engine.package(&s).unwrap().unwrap().bytes;
        take(&mut lp.peers[0].engine, &bytes);
        let e = &mut lp.peers[0].engine;
        assert_eq!(e.covered(&s, &w[2], &t, &ak).unwrap(), Some(true), "its writes are in the snapshot");
        assert_eq!(e.covered(&s, &w[1], &t, &ak).unwrap(), Some(false), "the gap's are not");
    }

    /// A thing whose durable aspect `x:big.0` holds a chunked value of `n` × 64 KiB and whose
    /// ephemeral aspect `x:cur+.0` holds that value's link: (peer, thing, the tree's blobs).
    fn linked(n: usize) -> (LocalPeer, Tid, usize) {
        let mut lp = LocalPeer::fresh(1, osis_base::Time(1_700_000_000_000));
        let me = lp.peers[0].engine.tid();
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, me);
        lp.peers[0].commit(m).unwrap();
        lp.hold(t);
        let big = Ak::new("x:big.0").unwrap();
        let mut m = Mutation::new();
        m.set(t, &big, &Value::Bytes((0..n * 65536).map(|i| (i * 7 % 251) as u8).collect())).unwrap();
        lp.peers[0].commit(m).unwrap();
        let e = &mut lp.peers[0].engine;
        let link = e.state(&t, &big).unwrap().and_then(|f| f.read()).unwrap();
        assert!(matches!(link, Value::Link(_)), "chunked");
        let tree = e.live_trees(&t).unwrap().blobs.len();
        let mut m = Mutation::new();
        m.set(t, &Ak::new("x:cur+.0").unwrap(), &link).unwrap();
        e.commit_in_memory(m).unwrap().unwrap();
        (lp, t, tree)
    }

    /// What a snapshot of `(t, ak)` is weighed as here (`snapshot_cost`).
    fn cost(lp: &mut LocalPeer, t: Tid, ak: &str) -> usize {
        let ak = Ak::new(ak).unwrap();
        let e = &mut lp.peers[0].engine;
        let me = e.core.tid();
        e.run(|tx| {
            if ak.ephemeral() {
                tx.set_memory();
            }
            Ok(snapshot_cost(tx, &t, &ak, me)?.unwrap())
        })
        .unwrap()
    }

    // spec/sync-compaction.md §1 (trigger): a snapshot costs its encoded state, a large value its root link
    // alone (it lists none of its tree): durable or ephemeral, the same at n and 10n chunks.
    #[test]
    fn a_snapshot_costs_its_values_roots_alone() {
        let mut at = Vec::new();
        for n in [3, 30] {
            let (mut lp, t, tree) = linked(n);
            assert!(tree >= 2 + n / 10, "{n}: the tree has its chunks and a node ({tree})");
            at.push((cost(&mut lp, t, "x:big.0"), cost(&mut lp, t, "x:cur+.0")));
        }
        assert_eq!(at[0], at[1], "the same at 3 and 30 chunks");
    }

    // spec/history.md §3 (Kept while live), spec/sync-compaction.md §1 (trigger): live bodies a
    // setting keeps until T count for nothing before then, and once the clock passes T the
    // aspect is weighed with no write between (the trigger table's live bound, `settle`), once;
    // and so when T passed while the node was down (`records::TRIGGER`), also after an open by a
    // clock behind when the trigger last acted (`ahead`)
    #[test]
    fn live_bodies_kept_until_a_time_count_once_it_passes() {
        use osis_schema::core_types as ct;
        let x = Ak::new("x:m.0").unwrap();
        let start = 1_700_000_000_000;
        for (down, ahead) in [(false, false), (true, false), (true, true)] {
            let mut lp = LocalPeer::fresh(1, osis_base::Time(start));
            let me = lp.peers[0].engine.tid();
            let mut m = Mutation::new();
            let t = lp.peers[0].engine.new_thing(&mut m, me);
            m.set(t, &ct::RETENTION, &ct::RetentionSetting::of(x.clone(), osis_schema::History::Keep { until: Some(start + 3_600_000), after: None })).unwrap();
            lp.peers[0].commit(m).unwrap();
            for i in 0..8 {
                lp.advance(10);
                let mut m = Mutation::new();
                m.op(t, &x, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(Value::Str(format!("k{i}")))], op: osis_crdt::Op::Set(Value::Int(1)) }).unwrap();
                lp.peers[0].commit(m).unwrap();
            }
            let of_t = |cs: Vec<(Tid, Ak, CommitId)>| cs.into_iter().filter(|c| c.0 == t && c.1 == x).count();
            assert_eq!(of_t(lp.peers[0].engine.compactions().unwrap()), 0, "kept while live");
            if ahead {
                let later = (start + 100 * 3_600_000u64).to_be_bytes();
                lp.peers[0].engine.run(|tx| Ok(tx.txn.put_local(crate::engine::records::TRIGGER, &later, osis_store::Shred::No)?)).unwrap();
                lp.peers[0].restart(2).unwrap();
            }
            lp.advance(3_600_000);
            if down {
                lp.peers[0].restart(3).unwrap();
            } else {
                lp.peers[0].tick().unwrap();
            }
            assert_eq!(of_t(lp.peers[0].engine.compactions().unwrap()), 1, "down {down} ahead {ahead}: weighed once the bound passed");
            assert_eq!(of_t(lp.peers[0].engine.compactions().unwrap()), 0);
            if down {
                lp.peers[0].restart(4).unwrap();
                assert_eq!(step(&mut lp.peers[0].engine).0, 0, "a bound counted is not counted again at the next open");
            }
        }
    }

    /// An admin granting three readers `ROLE_KEEP / 4` apart, then the clock moved to each
    /// granted body's live bound in turn, the node ticking there (or, `down` at the last,
    /// restarting instead): the trigger's estimate of the role-class aspect each moved, before
    /// the first and after each.
    fn role_bounds_passed(down: bool) -> Vec<usize> {
        use osis_base::format::ROLE_KEEP_MS;
        let mut lp = LocalPeer::fresh(4, osis_base::Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let ids: Vec<Tid> = lp.peers.iter().map(|p| p.engine.tid()).collect();
        let (t, _) = lp.peers[0].engine.create_with_admin(&ids[0]).unwrap();
        lp.hold(t);
        let grant = osis_schema::core_types::Grant { role: osis_base::Role::Read, until: None, may_grant: false, retain: false, floor: None };
        for b in &ids[1..] {
            lp.advance(ROLE_KEEP_MS / 4);
            lp.peers[0].engine.grant(&t, b, &grant).unwrap();
        }
        let e = &mut lp.peers[0].engine;
        let role: Vec<(Ak, Vec<Ts>)> = e.core.ix.by_aspect.iter().filter(|(k, _)| k.0 == t && compactable(&k.1) && osis_commit::retention::role_kept(k.1.as_str())).map(|(k, s)| (k.1.clone(), s.iter().map(|x| x.0).collect())).collect();
        let (ak, ts) = role.iter().max_by_key(|(_, ts)| ts.len()).cloned().unwrap();
        assert!(ts.len() >= 3, "{role:?}");
        let k = (t, ak.clone());
        let held = |e: &Engine| e.core.compaction.est.get(&k).map_or(0, |x| x.held);
        let mut was = vec![held(e)];
        for (i, w) in ts.iter().enumerate() {
            let at = w.wall_ms().0 + ROLE_KEEP_MS;
            let now = lp.peers[0].engine.wall().0;
            lp.advance(at.saturating_sub(now));
            match down && i + 1 == ts.len() {
                true => lp.peers[0].restart(3).unwrap(),
                false => lp.peers[0].tick().unwrap(),
            }
            was.push(held(&lp.peers[0].engine));
        }
        lp.peers[0].tick().unwrap();
        assert_eq!(held(&lp.peers[0].engine), *was.last().unwrap(), "down {down}: counted once");
        if down {
            lp.peers[0].restart(4).unwrap();
            was.push(held(&lp.peers[0].engine));
        }
        was
    }

    // spec/history.md §3 (Kept while live: a live role-class delta is kept `ROLE_KEEP` from its own `ts`),
    // spec/sync-compaction.md §1 (trigger): a body counts once its own bound passes, with no
    // write between (the trigger table's earliest bound, `settle`), and once (the first, the
    // minting's, the keys keep: it counts for nothing); a bound passed while the node was down
    // counts at the open (`records::TRIGGER`), and those passed before it not again
    #[test]
    fn role_class_bodies_count_as_each_bound_passes() {
        let was = role_bounds_passed(false);
        assert_eq!(was[0], 0, "none counted while live");
        assert!(was.windows(2).skip(2).all(|w| w[1] > w[0]) && was[2] > 0, "each granted body counts at its own bound: {was:?}");
        let down = role_bounds_passed(true);
        let n = was.len();
        assert_eq!(down[n - 1], was[n - 1] - was[n - 2], "the open counts the body whose bound passed while down, alone: {was:?} {down:?}");
        assert_eq!(down[n], 0, "and the next open none: {down:?}");
    }

    // spec/sync-compaction.md §1 (trigger): a writer whose held bodies of an aspect passed the trigger while
    // it could not write (lowered to reader) compacts them once its write is granted again, with
    // no write of the aspect between, and so after a restart in between. The grant weighs only
    // the aspect owed: another aspect of the thing, weighed while Bob could write, weighs nothing
    // (after the restart it is owed too: an open owes every aspect of a thing it may not write).
    #[test]
    fn writer_compacts_once_it_may_write_again() {
        use osis_base::Role;
        use osis_schema::core_types as ct;
        for restart in [false, true] {
            let mut lp = LocalPeer::fresh(2, osis_base::Time(1_700_000_000_000));
            lp.sync_all().unwrap();
            let [a, b] = [0, 1].map(|i| lp.peers[i].engine.tid());
            let (t, _) = lp.peers[0].engine.create_with_admin(&a).unwrap();
            lp.hold(t);
            let grant = |role| ct::Grant { role, until: None, may_grant: false, retain: false, floor: None };
            lp.peers[0].engine.grant(&t, &b, &grant(Role::Write)).unwrap();
            lp.sync_all().unwrap();
            let (m_ak, n_ak) = (Ak::new("x:m.0").unwrap(), Ak::new("x:n.0").unwrap());
            let set = |lp: &mut LocalPeer, ak: &Ak, k: &str| {
                lp.advance(10);
                let mut m = Mutation::new();
                m.op(t, ak, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(Value::Str(k.into()))], op: osis_crdt::Op::Set(Value::Int(1)) }).unwrap();
                lp.peers[1].commit(m).unwrap().unwrap();
            };
            set(&mut lp, &n_ak, "k0");
            set(&mut lp, &n_ak, "k1");
            lp.peers[1].engine.compactions().unwrap();
            for i in 0..8 {
                set(&mut lp, &m_ak, &format!("k{i}"));
            }
            lp.sync_all().unwrap();
            lp.advance(10);
            lp.peers[0].engine.lower(&t, &crate::flows::Lowering { holder: b, new: Some(grant(Role::Read)), retain: None }).unwrap();
            lp.sync_all().unwrap();
            let l = lp.peers[1].engine.compaction_load().unwrap().into_iter().find(|l| l.ak == m_ak).unwrap();
            assert!(l.bodies >= 8 && l.held > FACTOR * l.snapshot + l.largest, "over the trigger: {l:?}");
            let e = &mut lp.peers[1].engine;
            assert!(e.compactions().unwrap().is_empty(), "a reader writes no snapshot");
            assert!(e.compactions().unwrap().is_empty());
            if restart {
                lp.peers[1].restart(3).unwrap();
                assert!(lp.peers[1].engine.compactions().unwrap().is_empty(), "still a reader");
            }
            lp.advance(10);
            lp.peers[0].engine.grant(&t, &b, &grant(Role::Write)).unwrap();
            lp.sync_all().unwrap();
            let e = &mut lp.peers[1].engine;
            osis_base::costs::take();
            let snaps = e.compactions().unwrap();
            let c = osis_base::costs::take();
            let weighed = c.iter().find(|x| x.0 == "compact: aspects weighed").map_or(0, |x| x.2);
            assert_eq!(snaps.iter().map(|x| (x.0, x.1.clone())).collect::<Vec<_>>(), vec![(t, m_ak.clone())], "restart {restart}: compacted once it may write");
            assert_eq!(weighed, if restart { 2 } else { 1 }, "restart {restart}: only the owed aspects weighed");
            assert!(e.compactions().unwrap().is_empty(), "restart {restart}: owed once");
        }
    }

    /// Writer Bob writes one body on each of `n` aspects of a thing and eight on `x:m.0`, is
    /// lowered to reader (`x:m.0` owed a weighing) and granted write again: (aspects weighed,
    /// trigger verdicts judged) by the grant's step.
    fn regranted(n: usize) -> (u64, u64) {
        use osis_base::Role;
        use osis_schema::core_types as ct;
        let mut lp = LocalPeer::fresh(2, osis_base::Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let [a, b] = [0, 1].map(|i| lp.peers[i].engine.tid());
        let (t, _) = lp.peers[0].engine.create_with_admin(&a).unwrap();
        lp.hold(t);
        let grant = |role| ct::Grant { role, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &b, &grant(Role::Write)).unwrap();
        lp.sync_all().unwrap();
        let mut m = Mutation::new();
        for i in 0..n {
            m.set(t, &Ak::new(format!("x:n{i}.0")).unwrap(), &Value::Int(1)).unwrap();
        }
        lp.peers[1].commit(m).unwrap().unwrap();
        for i in 0..8 {
            lp.advance(10);
            let mut m = Mutation::new();
            m.op(t, &Ak::new("x:m.0").unwrap(), osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(Value::Str(format!("k{i}")))], op: osis_crdt::Op::Set(Value::Int(1)) }).unwrap();
            lp.peers[1].commit(m).unwrap().unwrap();
        }
        lp.sync_all().unwrap();
        lp.advance(10);
        lp.peers[0].engine.lower(&t, &crate::flows::Lowering { holder: b, new: Some(grant(Role::Read)), retain: None }).unwrap();
        lp.sync_all().unwrap();
        assert!(lp.peers[1].engine.compactions().unwrap().is_empty(), "a reader writes no snapshot");
        lp.advance(10);
        lp.peers[0].engine.grant(&t, &b, &grant(Role::Write)).unwrap();
        osis_base::costs::take();
        lp.sync_all().unwrap();
        let snaps = lp.peers[1].engine.compactions().unwrap();
        let c = osis_base::costs::take();
        let get = |k: &str| c.iter().find(|x| x.0 == k).map_or(0, |x| x.2);
        assert_eq!(snaps.len(), 1, "the owed aspect compacted: {snaps:?}");
        (get("compact: aspects weighed"), get("trigger: judged"))
    }

    // spec/sync-compaction.md §1 (trigger), notes/principles.md (Check scaling): write granted
    // again on a thing of 3 or 30 other aspects weighs only the aspect owed a weighing; the
    // trigger table judges each aspect of the thing once (the role it reads moved), no body read
    #[test]
    fn a_regrant_weighs_only_the_owed_aspect_at_any_count() {
        let (w3, j3) = regranted(3);
        let (w30, j30) = regranted(30);
        assert_eq!((w3, w30), (1, 1), "weighed");
        assert!(j30 > j3 && j30 <= j3 + 27 * 4, "judged: {j3} at 3, {j30} at 30");
    }
}
