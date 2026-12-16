//! What a commit needs held, found by walking what it links (spec/sync-streams.md §5, spec/sync-compaction.md §2 Holding;
//! spec/commits.md §4): a header list given by link needs its whole chunk tree; a part needs its
//! pages (followed: a page's links are pages or value roots) and, for the memory gate, its
//! large values' roots (not followed: their chunks are fetched once it applies, `Slot::Trees`). A held
//! blob is told apart by its shape: a tree node parses as one (`osis_commit::tree::parse_node`),
//! anything else a link reaches from a delta or page is a page. A hostile writer's blob of the
//! wrong shape only fails its own commit, which judges every link it resolves.
//!
//! A paged position's link pages are checked as they come by the one tree rule the decoders
//! apply (`osis_crdt::LinkTree`, spec/wire.md §6): a page that cannot lie in the canonical tree
//! stops the walk of that tree (nothing more of it is fetched; the commit's judging refuses it,
//! its decoder checking the held pages past any missing one). Invariant: fetch rounds for a
//! position are at most about log2 of the pages its author delivered, plus two, whatever the
//! tree's shape; positions nest at most `MAX_VALUE_DEPTH + 1` deep (deeper, no decoder accepts
//! the delta), and a tree node's children lie a level below it. Who writes the input: any writer
//! of a commit a node waits for.
//!
//! Blob waits (notes/sync-facade.md, Blob waits): each waiting slot keeps its walk's frontier
//! (`Indexes::walks`, memory only, put back by value with the indexes): the blobs it lacks, each
//! with where it lies, and the position trees they lie in; nothing of what it reached and holds
//! (that is the store's). Indexed by the blobs it lacks (`Indexes::lacked`), the walk table's
//! subjects: a blob's hold is a stamped read, so a blob held takes on only the walks lacking it,
//! from that blob (`advance`), at the next writer step's end, whatever transaction held it; a
//! commit is examined only when a slot of it lacks nothing. A walk goes once its commit keeps it
//! no more (the keeps table, `kept`). A pass (a walk's first, or an advance) reaches each blob
//! once; one pass does not know what an earlier one reached, which only a blob linked twice in
//! one delta could reach again: a page linked twice is refused by the decoders (`osis_crdt`
//! `fetch_page`), and a value's nodes reached again are a held check each.
//! Invariants: memory is O(the blobs a slot lacks), so W commits over one held tree keep W
//! frontiers, never W copies of the tree (who writes the input: any writer of commits a node keeps
//! pending); a fill of P pages, each linked once, costs O(P) walk steps and one checked decode per
//! part, whatever batching or order the node serving the pages picks (who drives it: any peer
//! serving them); a pass costs at most the held blobs it reaches, each once.

use crate::engine::judge::Judge;
use crate::engine::{Core, Engine, State, Tx};
use crate::error::Result;
use imbl::OrdMap;
use osis_base::memo::Verdicts;
use osis_base::{BlobId, CommitId, Link, LinkSite};
use osis_crdt::{LinkTree, TreePlace};
use osis_commit::CommitBlob;
use std::collections::{BTreeMap, BTreeSet};

/// Asked for by every change of `walks`, `lacked` and `walk_trees` (`maps::Sole`).
pub struct Walking(());

/// What a link is known to be before its blob is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    /// In a non-empty array of links only, in a delta or page: a paged position's page (spec/crdt.md §8), or a
    /// large value's root (a value holding links only reads alike).
    Page(Pos),
    /// Any other link in a delta or page: a large value's root, never a page; in a leaf page of
    /// this position's tree (`None`: in the delta).
    Lone(Option<usize>),
    /// A header list's tree node at this level (0: the root, any level): its whole tree is walked.
    Node(u64),
    /// A large value's tree node below its root, at this level. One held when first reached is
    /// taken as whole (it came with the tree that linked it before, whose walk fetched what lies
    /// below), so an edit reusing most of a value walks only the nodes it brings.
    Tree(u64),
    /// A chunk: never opened.
    Chunk,
}

/// Where a page link lies: its position's tree (an index into `Walk::shapes`), its place there,
/// and how many positions' trees it lies in (the delta's own: 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pos {
    tree: usize,
    place: TreePlace,
    nest: usize,
}

impl At {
    /// The position tree a link lies in, for a page or a large value's root in a leaf page.
    fn tree(self) -> Option<usize> {
        match self {
            At::Page(p) => Some(p.tree),
            At::Lone(t) => t,
            _ => None,
        }
    }
}

/// A paged position's tree as walked so far.
#[derive(Clone, Debug, PartialEq)]
struct Shape {
    rule: LinkTree,
    /// A page it holds cannot lie in the canonical tree, or the tree whose leaf holds it is
    /// refused: nothing more of it is fetched.
    refused: bool,
    /// The tree whose leaf page holds this position (`None`: the delta's own).
    parent: Option<usize>,
    /// The blobs lacked in it (`missing`) and the trees kept in its leaves: kept while some.
    refs: usize,
}

/// One walk: where it stopped. Between passes it keeps only its frontier, so its memory follows
/// what it lacks, never what it reached. Its maps are persistent: a kept walk is copied whole by
/// a mark (`Core::mark`) for a pointer each.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Walk {
    /// Reached and not held: where the walk stopped.
    missing: OrdMap<BlobId, (Link, At)>,
    /// The paged positions' trees by number (numbered as reached, so a nested tree after the
    /// tree holding it): between passes those a lacked blob lies in, and the trees holding them.
    shapes: OrdMap<usize, Shape>,
    /// The next tree's number.
    trees_reached: usize,
    /// Trees whose `refs` fell to 0 in the running pass: dropped at its end (`prune`).
    idle: Vec<usize>,
    /// Whether value trees are walked below their roots (an applied memory commit's, whose
    /// chunks are fetched at once: spec/sync-compaction.md §2).
    trees: bool,
    /// Whether a large value's root standing alone is lacked (a memory commit's gate needs its
    /// roots; a durable part's decoders need none: spec/sync-streams.md §5, fetched lazily).
    lone: bool,
    /// Blobs `missing` gained (`true`) or lost since `Indexes::lacked` took them, in order.
    moved: Vec<(BlobId, bool)>,
}

impl Walk {
    fn new(trees: bool, lone: bool) -> Walk {
        Walk { trees, lone, ..Walk::default() }
    }

    /// Whether position tree `t` is refused.
    fn refused(&self, t: usize) -> bool {
        self.shapes.get(&t).is_some_and(|s| s.refused)
    }

    fn hold_tree(&mut self, t: usize) {
        if let Some(s) = self.shapes.get_mut(&t) {
            s.refs = s.refs.saturating_add(1);
        }
    }

    fn release_tree(&mut self, t: usize) {
        if let Some(s) = self.shapes.get_mut(&t) {
            s.refs = s.refs.saturating_sub(1);
            if s.refs == 0 {
                self.idle.push(t);
            }
        }
    }

    /// The end of a pass: trees nothing lacked lies in go, and with them their hold on the tree
    /// holding them. O(the trees released).
    fn prune(&mut self) {
        while let Some(t) = self.idle.pop() {
            if self.shapes.get(&t).is_some_and(|s| s.refs == 0)
                && let Some(p) = self.shapes.remove(&t).and_then(|s| s.parent)
            {
                self.release_tree(p);
            }
        }
    }

    /// Blobs reached and not held.
    pub fn missing(&self) -> impl Iterator<Item = &BlobId> {
        self.missing.keys()
    }

    fn lack(&mut self, link: Link, at: At) {
        if !self.missing.contains_key(&link.blob) {
            self.missing.insert(link.blob, (link, at));
            self.moved.push((link.blob, true));
            if let Some(t) = at.tree() {
                self.hold_tree(t);
            }
        }
    }

    fn unlack(&mut self, b: &BlobId) -> Option<(Link, At)> {
        let x = self.missing.remove(b)?;
        self.moved.push((*b, false));
        if let Some(t) = x.1.tree() {
            self.release_tree(t);
        }
        Some(x)
    }

    /// Entries a kept walk holds (tests: its memory, in links and trees).
    #[cfg(test)]
    fn entries(&self) -> usize {
        self.missing.len() + self.shapes.len()
    }
}

/// Where a kept walk lies in its commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Slot {
    /// Its header lists given by link, while they do not resolve.
    Header,
    /// Part `ai`'s pages and value roots, while it waits for them.
    Part(usize),
    /// Applied memory part `ai`'s value trees, until held whole (fetched at once).
    Trees(usize),
}

impl Slot {
    /// The slots a pending copy waits on (all but `Trees`).
    fn pending_of(c: CommitId) -> std::ops::Range<(CommitId, Slot)> {
        (c, Slot::Header)..(c, Slot::Trees(0))
    }

    /// Every slot of `c`.
    fn all_of(c: CommitId) -> std::ops::RangeInclusive<(CommitId, Slot)> {
        (c, Slot::Header)..=(c, Slot::Trees(usize::MAX))
    }
}

/// Slots a held blob was lacked by, with the blob, by commit.
pub(crate) type Arrived = BTreeMap<CommitId, BTreeSet<(Slot, BlobId)>>;

/// The table's place in the fixed order (`memo::Verdicts`).
pub(crate) const STRATUM: u8 = 2;

/// The walk table (`apply::Kept::walk_table`): whether each blob a kept walk lacks is held here. A
/// held one disagrees with the walks lacking it until they are taken on from it (`round`), at
/// each writer step's end (`Engine::settle_outside`), in whatever transaction held it.
pub(crate) type Table = Verdicts<BlobId, bool>;

/// A new walk table, its subjects the keys of `Indexes::lacked`.
pub(crate) fn table(lacked: &crate::engine::maps::JSetMap<BlobId, (CommitId, Slot)>) -> Table {
    Verdicts::new("walks", STRATUM, lacked.feed(), lacked.removals())
}

/// Whether blob `b` is held here: a stamped read of `b` alone. A read that fails counts as
/// held, so the walks taking it on meet the failure.
fn held(j: &mut Judge<'_, '_>, b: &BlobId) -> bool {
    // scale checks: judged only as its own hold moves
    osis_base::costs::count("walks: judged", 1);
    j.held_blob(b).unwrap_or(true)
}

/// The held blobs kept walks lack, judged where their holds moved (`memo::Verdicts::due`), with
/// the slots lacking each. One given and not taken on (a unit taken alone, a rollback) is given
/// again until no walk lacks it.
pub(crate) fn due(tx: &mut Tx<'_>) -> Arrived {
    let Some(mut t) = tx.core.applying.walk_table.take() else { return Arrived::default() };
    let due = t.due(tx, |tx, b| tx.core.ix.lacked.contains_key(b), |tx, b| held(&mut Judge::of(tx), b), |_, _, held| !*held);
    tx.core.applying.walk_table = Some(t);
    let mut out = Arrived::default();
    for b in due {
        for (c, s) in tx.core.ix.lacked.get(&b).into_iter().flatten() {
            out.entry(*c).or_default().insert((*s, b));
        }
    }
    out
}

/// Whether the walk table may give a blob (`memo::Verdicts::may_be_due`).
pub(crate) fn may_be_due(core: &Core) -> bool {
    core.applying.walk_table.as_ref().is_some_and(|t| t.may_be_due())
}

/// The keeps table (`Tables::walk_keeps`): whether each kept walk's commit keeps it.
pub(crate) type Keeps = Verdicts<(CommitId, Slot), bool>;

/// A new keeps table, its subjects the keys of `Indexes::walks`.
pub(crate) fn keeps(walks: &crate::engine::maps::JMap<(CommitId, Slot), Walk>) -> Keeps {
    Verdicts::new("walk keeps", STRATUM, walks.feed(), walks.removals())
}

/// Whether slot `s` of `c` keeps its walk: a pending slot while `c` pends and is not set aside
/// (an open examines that again), trees while `c` is an applied memory commit.
fn kept(st: &State, c: &CommitId, s: Slot) -> bool {
    match s {
        Slot::Trees(_) => st.ix.commits.get(c).is_some_and(|m| m.view.memory),
        _ => st.ix.pending.get(c).is_some_and(|r| *r != super::Reason::Fault),
    }
}

/// The transaction's end: the walks whose commit keeps them no more (`kept`) go.
pub(crate) fn settle(tx: &mut Tx<'_>) {
    let Some(mut t) = tx.core.tables.walk_keeps.take() else { return };
    if !t.may_be_due() {
        tx.core.tables.walk_keeps = Some(t);
        return;
    }
    let due = t.due(tx, |tx, k| tx.core.ix.walks.contains_key(k), |tx, k| kept(Judge::of(tx).st(), &k.0, k.1), |_, _, keep| *keep);
    tx.core.tables.walk_keeps = Some(t);
    for (c, s) in due {
        unkeep(tx.core, c, s);
    }
}

/// Takes `w`'s moves into `Indexes::lacked` under `(c, s)`.
fn index(core: &mut Core, c: CommitId, s: Slot, w: &mut Walk) {
    for (b, add) in w.moved.drain(..) {
        if add {
            core.applying.walks_newly.insert(b);
            core.ix.lacked.own(Walking(())).insert(b, (c, s));
        } else {
            core.ix.lacked.own(Walking(())).remove(&b, &(c, s));
        }
    }
}

/// `w` is slot `s` of `c`'s walk from now on: kept while it lacks a blob.
fn put(core: &mut Core, c: CommitId, s: Slot, mut w: Walk) {
    unkeep(core, c, s);
    if w.missing.is_empty() {
        return;
    }
    w.moved = w.missing.keys().map(|b| (*b, true)).collect();
    index(core, c, s, &mut w);
    core.ix.walks.own(Walking(())).insert((c, s), w);
}

/// Slot `s` of `c` keeps no walk (judged otherwise): its lacked blobs go with it. Whether it kept one.
pub(crate) fn unkeep(core: &mut Core, c: CommitId, s: Slot) -> bool {
    let Some(mut w) = core.ix.walks.own(Walking(())).remove(&(c, s)) else { return false };
    w.moved = w.missing.keys().map(|b| (*b, false)).collect();
    index(core, c, s, &mut w);
    true
}

/// Every walk of `c` goes, and its trees are asked no more (a fault taking them on).
pub(crate) fn forget(core: &mut Core, c: &CommitId) {
    let slots: Vec<Slot> = core.ix.walks.range(Slot::all_of(*c)).map(|(k, _)| k.1).collect();
    for s in slots {
        unkeep(core, *c, s);
    }
    core.ix.walk_trees.own(Walking(())).remove(c);
}

/// `c`'s header resolved: its pending slots other than parts `parts` go (parts no longer in
/// its pending copy).
pub(crate) fn keep_parts(core: &mut Core, c: &CommitId, parts: &BTreeSet<usize>) {
    let gone: Vec<Slot> = core.ix.walks.range(Slot::pending_of(*c)).filter_map(|(k, _)| if let Slot::Part(ai) = k.1 { (!parts.contains(&ai)).then_some(k.1) } else { Some(k.1) }).collect();
    for s in gone {
        unkeep(core, *c, s);
    }
}

/// Whether slot `s` of `c` keeps a walk: it lacks a blob, so judging it now cannot end its wait.
pub(crate) fn waits(st: &State, c: &CommitId, s: Slot) -> bool {
    st.ix.walks.contains_key(&(*c, s))
}

/// Whether `c`'s pending copy lacks a blob a walk of it reaches.
pub(crate) fn lacks(st: &State, c: &CommitId) -> bool {
    st.ix.walks.range(Slot::pending_of(*c)).next().is_some()
}

/// Memory commit `id` passed its gate: its value trees are walked at the next round.
pub(crate) fn trees_of(core: &mut Core, id: CommitId) {
    core.ix.walk_trees.own(Walking(())).insert(id);
}

/// Entries the kept walks hold (tests: walk memory, in links and trees).
#[cfg(test)]
pub(crate) fn kept_entries(st: &State) -> usize {
    st.ix.walks.values().map(Walk::entries).sum()
}

/// Takes `stack` as far as the held blobs go, into `w`: one pass, reaching each blob once (`seen`:
/// those it reached already), a blob `w` lacks not again. `on_page` sees each page reached (its
/// blob, its plaintext).
fn extend(tx: &mut Tx<'_>, w: &mut Walk, mut stack: Vec<(Link, At)>, mut seen: BTreeSet<BlobId>, on_page: &mut super::memory::PageVisit<'_>) -> Result<()> {
    while let Some((link, at)) = stack.pop() {
        if w.missing.contains_key(&link.blob) || !seen.insert(link.blob) {
            continue;
        }
        step(tx, w, link, at, false, &mut stack, on_page)?;
    }
    w.prune();
    Ok(())
}

/// One reached link: missing, or opened and followed as far as `w` follows. `arrived`: it was
/// missing when reached. Bytes it cannot follow (not opening under the link, a page not one CBOR
/// value, a node of the wrong level, a page `LinkTree` refuses) end that branch: the commit's
/// judging refuses them.
fn step(tx: &mut Tx<'_>, w: &mut Walk, link: Link, at: At, arrived: bool, stack: &mut Vec<(Link, At)>, on_page: &mut super::memory::PageVisit<'_>) -> Result<()> {
    if let At::Page(p) = at
        && w.shapes.get(&p.tree).is_none_or(|s| s.refused)
    {
        return Ok(());
    }
    if at == At::Chunk || matches!(at, At::Tree(_)) && !arrived {
        if !tx.blobs.held(&link.blob)? {
            w.lack(link, at);
        }
        return Ok(());
    }
    if let At::Lone(t) = at
        && (!w.lone || t.is_some_and(|t| w.refused(t)))
    {
        return Ok(());
    }
    let Some(blob) = tx.blobs.get(&link.blob)? else {
        w.lack(link, at);
        return Ok(());
    };
    osis_base::costs::count("reach: blobs opened", 1);
    let Ok((_, pt)) = osis_blob::open(&blob, &osis_crypto::Secret32::from_bytes(link.key)) else { return Ok(()) };
    if let Ok((level, kids)) = osis_blob::tree::parse_node(&pt) {
        match at {
            // a level-k node links level k - 1 nodes (spec/wire.md §6): no other is followed
            At::Node(want) | At::Tree(want) if want != 0 && want != level => return Ok(()),
            // a large value's root: its tree is walked only for `trees`
            At::Page(_) | At::Lone(_) if !w.trees => return Ok(()),
            _ => {}
        }
        let below = match (level <= 1, at) {
            (true, _) => At::Chunk,
            (false, At::Node(_)) => At::Node(level - 1),
            (false, _) => At::Tree(level - 1),
        };
        stack.extend(kids.into_iter().map(|(l, _)| (l, below)));
        return Ok(());
    }
    let At::Page(p) = at else { return Ok(()) };
    on_page(&blob, &pt)?;
    let mut sites = Vec::new();
    if sites_of(&pt, &mut sites).is_err() {
        return Ok(());
    }
    let Some(shape) = w.shapes.get_mut(&p.tree) else { return Ok(()) };
    let fits = match sites.as_slice() {
        [LinkSite::List { links, top: true }] => shape.rule.link_page(p.place, links).map(|()| {
            let n = links.len();
            stack.extend(links.iter().enumerate().map(|(i, l)| (*l, At::Page(Pos { place: TreePlace::of(Some(p.place), i, n), ..p }))));
        }),
        _ => shape.rule.leaf(p.place).map(|()| push_sites(w, sites, p.nest + 1, Some(p.tree), stack)),
    };
    if fits.is_err() {
        refuse(w, p.tree);
    }
    Ok(())
}
/// The links in `bytes` (a delta or page), each with where it sits.
fn sites_of(bytes: &[u8], out: &mut Vec<LinkSite>) -> std::result::Result<(), osis_base::DecodeError> {
    let limits = osis_base::Limits::new(osis_base::format::MAX_OBJECT_DEPTH, bytes.len());
    osis_base::visit_link_sites(bytes, &limits, &mut |s| out.push(s))
}

/// The links of a delta (`nest` 1) or of a leaf page lying in `nest - 1` positions' trees, to
/// walk: each list a position's tree of its own (a value's links alike), unless nested deeper
/// than any delta a decoder accepts (each paged position holding another adds a read level,
/// spec/crdt.md §3.3 rule 7).
fn push_sites(w: &mut Walk, sites: Vec<LinkSite>, nest: usize, parent: Option<usize>, stack: &mut Vec<(Link, At)>) {
    for s in sites {
        match s {
            LinkSite::Lone(l) => stack.push((l, At::Lone(parent))),
            LinkSite::List { .. } if nest > osis_base::format::MAX_VALUE_DEPTH + 1 => {}
            LinkSite::List { links, .. } => {
                let tree = w.trees_reached;
                w.trees_reached = tree.saturating_add(1);
                w.shapes.insert(tree, Shape { rule: LinkTree::new(osis_crdt::PageParams::wire()), refused: false, parent, refs: 0 });
                if let Some(p) = parent {
                    w.hold_tree(p);
                }
                w.idle.push(tree);
                let n = links.len();
                stack.extend(links.into_iter().enumerate().map(|(i, l)| (l, At::Page(Pos { tree, place: TreePlace::of(None, i, n), nest }))));
            }
        }
    }
}

/// Position tree `tree` cannot be the canonical one: nothing more of it, nor of the positions
/// nested in its leaves, is fetched. The decoders refuse it whatever is missing in it or below
/// it (`osis_crdt` `walk_tree`), so what the walk lacks after is one set whatever order its
/// pages came in.
fn refuse(w: &mut Walk, tree: usize) {
    if let Some(s) = w.shapes.get_mut(&tree) {
        s.refused = true;
    }
    // a nested tree comes after the tree holding it
    let after: Vec<usize> = w.shapes.range(tree + 1..).map(|(t, _)| *t).collect();
    for i in after {
        let below = w.shapes.get(&i).and_then(|s| s.parent).is_some_and(|p| w.refused(p));
        if let Some(s) = w.shapes.get_mut(&i).filter(|_| below) {
            s.refused = true;
        }
    }
    let gone: Vec<BlobId> = w.missing.iter().filter(|(_, (_, at))| matches!(at, At::Page(Pos { tree: t, .. }) | At::Lone(Some(t)) if w.refused(*t))).map(|(b, _)| *b).collect();
    for b in gone {
        w.unlack(&b);
    }
}

/// The walk of `blob`'s header lists given by link: their whole trees.
fn header_walk(tx: &mut Tx<'_>, blob: &CommitBlob) -> Result<Walk> {
    let mut w = Walk::new(false, false);
    let stack = osis_commit::ListField::ALL.into_iter().filter_map(|f| blob.header.links.get(f).copied()).map(|l| (l, At::Node(0))).collect();
    extend(tx, &mut w, stack, BTreeSet::new(), &mut |_, _| Ok(()))?;
    Ok(w)
}

/// The walk of `deltas`' links: pages followed, value roots standing alone with `lone` (below
/// them too with `trees`). A delta that is not one CBOR value links nothing (its commit's
/// judging refuses it).
pub(crate) fn walk_deltas(tx: &mut Tx<'_>, deltas: &[&[u8]], trees: bool, lone: bool, on_page: &mut super::memory::PageVisit<'_>) -> Result<Walk> {
    let mut w = Walk::new(trees, lone);
    let mut stack = Vec::new();
    for d in deltas {
        let mut sites = Vec::new();
        if sites_of(d, &mut sites).is_ok() {
            push_sites(&mut w, sites, 1, None, &mut stack);
        }
    }
    extend(tx, &mut w, stack, BTreeSet::new(), on_page)?;
    Ok(w)
}

/// Pending commit `id`'s header lists did not resolve (`blob`): their walk kept until they may.
/// One pass over the list nodes held.
pub(crate) fn wait_header(tx: &mut Tx<'_>, id: &CommitId, blob: &CommitBlob) -> Result<()> {
    let w = header_walk(tx, blob)?;
    debug_assert!(w.missing().next().is_some(), "header lists of {id:?} missing a blob no walk reaches");
    put(tx.core, *id, Slot::Header, w);
    Ok(())
}

/// Part `ai` of pending commit `id` (`delta`) waits for its pages (and, of a `memory` commit, its
/// values' roots): its walk kept until it lacks nothing. One pass over the pages held.
pub(crate) fn wait_part(tx: &mut Tx<'_>, id: &CommitId, ai: usize, delta: &[u8], memory: bool) -> Result<()> {
    let w = walk_deltas(tx, &[delta], false, memory, &mut |_, _| Ok(()))?;
    put(tx.core, *id, Slot::Part(ai), w);
    Ok(())
}

/// `wait_part` of a part its judging found missing a page: its walk must lack one, or nothing
/// would wake it (the walk and the decoders apply one tree rule, notes/decode-bounds.md).
pub(crate) fn judged_waiting(tx: &mut Tx<'_>, id: &CommitId, ai: usize, delta: &[u8], memory: bool) -> Result<()> {
    wait_part(tx, id, ai, delta, memory)?;
    debug_assert!(waits(&tx.core.st, id, Slot::Part(ai)), "part {ai} of {id:?} judged missing a page its walk does not lack");
    Ok(())
}

/// Memory commit `id` (`blob`, its header resolved): whether a part of it lacks a blob, each
/// such part's walk kept.
pub(crate) fn wait_parts(tx: &mut Tx<'_>, id: &CommitId, blob: &CommitBlob) -> Result<bool> {
    for p in &blob.parts {
        wait_part(tx, id, p.ai, &p.delta, true)?;
    }
    Ok(lacks(&tx.core.st, id))
}

/// Applied memory commit `id`'s value trees: walked, each part's kept until held whole.
fn wait_trees(tx: &mut Tx<'_>, id: &CommitId) -> Result<()> {
    if !tx.core.ix.commits.get(id).is_some_and(|m| m.view.memory) {
        return Ok(());
    }
    let Some(blob) = tx.get_commit(id)? else { return Ok(()) };
    for p in &blob.parts {
        let w = walk_deltas(tx, &[&p.delta], true, true, &mut |_, _| Ok(()))?;
        put(tx.core, *id, Slot::Trees(p.ai), w);
    }
    Ok(())
}

/// Takes the walks of `c`'s pending copy on from the held blobs they lack, before it is judged:
/// a commit judged in the transaction that held what it lacked sees it there, the walk table
/// taking it on at the step's end only for other commits. O(what its walks lack).
pub(crate) fn take_on(tx: &mut Tx<'_>, c: &CommitId) -> Result<()> {
    let lacked: Vec<(Slot, BlobId)> = tx.core.ix.walks.range(Slot::pending_of(*c)).flat_map(|(k, w)| w.missing.keys().map(move |b| (k.1, *b))).collect();
    let mut arrived = BTreeSet::new();
    for (s, b) in lacked {
        if tx.blobs.held(&b)? {
            arrived.insert((s, b));
        }
    }
    if !arrived.is_empty() {
        advance(tx, c, &arrived)?;
    }
    Ok(())
}

/// Takes `c`'s walks on from the held blobs they lacked (`arrived`, the walk table's): O(those
/// blobs' links and the held blobs below them), never a pass over what each walk held before.
/// Whether a slot of its pending copy came to lack nothing (it may be judged now). A slot
/// lacking nothing goes.
fn advance(tx: &mut Tx<'_>, c: &CommitId, arrived: &BTreeSet<(Slot, BlobId)>) -> Result<bool> {
    let mut ready = false;
    let slots: BTreeSet<Slot> = arrived.iter().map(|x| x.0).collect();
    for s in slots {
        let Some(mut w) = tx.core.ix.walks.own(Walking(())).remove(&(*c, s)) else { continue };
        osis_base::costs::count("reach: walks advanced", 1);
        let mut stack = Vec::new();
        let mut seen = BTreeSet::new();
        for (_, b) in arrived.range((s, BlobId([0; 32]))..=(s, BlobId([0xff; 32]))) {
            if let Some((link, at)) = w.unlack(b) {
                seen.insert(*b);
                step(tx, &mut w, link, at, true, &mut stack, &mut |_, _| Ok(()))?;
            }
        }
        extend(tx, &mut w, stack, seen, &mut |_, _| Ok(()))?;
        index(tx.core, *c, s, &mut w);
        match w.missing.is_empty() {
            true => ready |= !matches!(s, Slot::Trees(_)),
            false => drop(tx.core.ix.walks.own(Walking(())).insert((*c, s), w)),
        }
    }
    Ok(ready)
}

/// A `settle_outside` round's start: the walks the held blobs they lacked reached (`due`)
/// taken on, the trees of the memory commits admitted (`trees`, `Indexes::walk_trees`) walked.
/// The pending commits to examine: a slot of theirs lacks nothing, or they are admitted and
/// pend still.
pub(crate) fn round(tx: &mut Tx<'_>, arrived: &Arrived, trees: &BTreeSet<CommitId>) -> Result<BTreeSet<CommitId>> {
    let mut out = BTreeSet::new();
    for (c, blobs) in arrived {
        if advance(tx, c, blobs)? {
            out.insert(*c);
        }
    }
    for &c in trees {
        tx.core.ix.walk_trees.own(Walking(())).remove(&c);
        match tx.core.ix.pending.contains_key(&c) {
            true => drop(out.insert(c)),
            false => wait_trees(tx, &c)?,
        }
    }
    out.retain(|c| tx.core.ix.pending.contains_key(c));
    Ok(out)
}

/// What waiting commits need (`Engine::blob_wants`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wants {
    /// Reached and not held: to fetch.
    pub missing: BTreeSet<BlobId>,
}

impl Engine {
    /// The blobs commits here wait for (spec/sync-streams.md §5, spec/sync-compaction.md §2 Holding): of each pending commit waiting
    /// for blobs, its header lists' trees while they do not resolve, then its waiting parts'
    /// pages and large values' roots; of each memory commit from others applied here, its value
    /// trees (fetched at once: they are held in memory at peers). The whole set: O(its size).
    pub fn blob_wants(&mut self) -> Result<Wants> {
        Ok(Wants { missing: self.core.ix.lacked.keys().copied().collect() })
    }

    /// The blobs commits here came to wait for since the last call and still do: what a holder
    /// of blobs outside the engine's store (sync's own store) looks up once, so a blob it took
    /// before any walk named it (a chunk arriving ahead of the node above it) is handed over when
    /// the walk reaches it. O(the blobs newly wanted).
    pub fn take_wanted(&mut self) -> Vec<BlobId> {
        let core = &mut self.core;
        std::mem::take(&mut core.applying.walks_newly).into_iter().filter(|b| core.st.ix.lacked.contains_key(b)).collect()
    }

    /// Whether a commit here waits for blob `b` (`blob_wants`, one blob: O(log)).
    pub fn wants_blob(&self, b: &BlobId) -> bool {
        self.core.ix.lacked.contains_key(b)
    }
}

/// Tests: each kept walk of a pending copy lacks exactly what a walk derived afresh from its
/// stored copy and the blobs held now lacks, so what a walk lacks is a function of its commit
/// and the blobs held, whatever order they came in (an open derives it afresh); and every kept
/// walk keeps only its frontier: the trees a lacked blob lies in, and those holding them.
#[cfg(test)]
pub(crate) fn assert_derived_afresh(e: &mut Engine) {
    for ((c, s), w) in e.core.ix.walks.iter() {
        let mut refs: BTreeMap<usize, usize> = BTreeMap::new();
        for t in w.missing.values().filter_map(|x| x.1.tree()).chain(w.shapes.values().filter_map(|x| x.parent)) {
            *refs.entry(t).or_default() += 1;
        }
        let kept: BTreeMap<usize, usize> = w.shapes.iter().map(|(t, x)| (*t, x.refs)).collect();
        assert_eq!(kept, refs, "{c:?} {s:?}: trees kept, trees a lacked blob lies in or under");
    }
    let kept: Vec<((CommitId, Slot), BTreeSet<BlobId>)> = e.core.ix.walks.iter().filter(|(k, _)| !matches!(k.1, Slot::Trees(_))).map(|(k, w)| (*k, w.missing.keys().copied().collect())).collect();
    osis_base::costs::paused(|| {
        osis_base::memo::unrecorded(|| {
            e.read(|tx| {
                for ((c, s), kept) in &kept {
                    let p = tx.txn.get_pending(c)?.unwrap_or_else(|| panic!("a walk kept for {c:?} {s:?}, no stored copy"));
                    let blob = CommitBlob::decode_stored(&p.bytes).unwrap_or_else(|e| panic!("{c:?}: {e}"));
                    let again = match s {
                        Slot::Part(ai) => {
                            let d = blob.part(*ai).unwrap_or_else(|| panic!("{c:?} keeps a walk for {s:?}, not in its pending copy"));
                            walk_deltas(tx, &[&d.delta], false, blob.header.ephemeral.is_some(), &mut |_, _| Ok(()))?
                        }
                        _ => header_walk(tx, &blob)?,
                    };
                    let again: BTreeSet<BlobId> = again.missing.keys().copied().collect();
                    assert_eq!(&again, kept, "{c:?} {s:?}: kept, derived afresh");
                }
                Ok(())
            })
        })
    })
    .unwrap();
}
