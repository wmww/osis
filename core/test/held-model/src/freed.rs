//! Deleting a large value's pieces by link (spec/sync-compaction.md §1 Freed links): a node
//! dropping a body records the body's links in a durable per-thing **freed set** and, link by
//! link, judges each against the sources of its thing it still holds (bodies and live states): a
//! piece one of them reaches stays; a held piece not salted as the thing's (spec/crypto.md §5
//! piece salt: fixed by its framer, so no link forges it) is no piece of the thing by that link
//! and leaves the set untouched; an unreached interior node is walked (its bytes held or fetched)
//! and its links join the set; an unreached piece is dropped here and deleted at every peer's
//! entry of the thing's units the node writes. A chunk not held is judged without its bytes: its
//! delete names the thing's piece salt, and a store removes only an entry whose blob bears it. A
//! judgment needing a node blob nobody serves waits.
//!
//! Brute force and small: every judgment recomputes reach from the truth of the trees, which the
//! node may use only once it holds every node blob on the way (else it fetches or waits).
//! Independent of the engine; written from the design, not the code.

use crate::gen::Rng;
use std::collections::{BTreeMap, BTreeSet};

pub type Thing = u8;
pub type Unit = u8;
pub type Pid = usize;

/// A blob: framed (salted) as a piece of `thing`; an interior node links `kids` (a chunk links
/// nothing).
#[derive(Clone, Debug)]
pub struct Piece {
    pub thing: Thing,
    pub kids: Vec<Link>,
}

/// A link: the piece it names (whatever its writer claims besides, the piece's salt decides).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Link {
    pub piece: Pid,
}

/// A body or a live state of a thing: the links it holds (value roots, pages).
#[derive(Clone, Debug)]
pub struct Source {
    pub thing: Thing,
    pub links: Vec<Link>,
}

#[derive(Clone, Debug, Default)]
pub struct NodeState {
    /// Sources held (indices into `World::sources`).
    pub held: BTreeSet<usize>,
    /// Blobs whose bytes the node holds.
    pub blobs: BTreeSet<Pid>,
    /// Units the node writes.
    pub unit_tids: BTreeSet<Unit>,
    /// The freed set: (thing, link) still to judge or delete.
    pub freed: BTreeSet<(Thing, Link)>,
}

/// A piece dropped here or deleted at a peer through a freed link of `thing` by `node`:
/// `unit_tid` none for its bytes dropped here; `checked` whether the node held its bytes.
#[derive(Clone, Debug)]
pub struct Deleted {
    pub node: usize,
    pub unit_tid: Option<Unit>,
    pub piece: Pid,
    pub thing: Thing,
    pub checked: bool,
}

#[derive(Clone, Debug, Default)]
pub struct World {
    pub pieces: Vec<Piece>,
    pub sources: Vec<Source>,
    /// The units of each thing.
    pub unit_tids: BTreeMap<Thing, Vec<Unit>>,
    /// Live entries at peers (unit, piece).
    pub entries: BTreeSet<(Unit, Pid)>,
    pub nodes: Vec<NodeState>,
    pub deleted: Vec<Deleted>,
}

/// What one step of a node's freed set did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// A piece a held source of its thing reaches, or a held blob no piece of the thing: leaves
    /// the set, kept.
    Kept,
    /// Walked (interior links joined the set), dropped and deleted where the node could.
    Done,
    /// Waits for a node blob nobody serves.
    Waits,
}

impl World {
    /// The pieces `links` reach, following interior nodes by the truth of the trees.
    pub fn reach(&self, links: impl IntoIterator<Item = Pid>) -> BTreeSet<Pid> {
        let mut out = BTreeSet::new();
        let mut todo: Vec<Pid> = links.into_iter().collect();
        while let Some(p) = todo.pop() {
            if out.insert(p) {
                todo.extend(self.pieces[p].kids.iter().map(|l| l.piece));
            }
        }
        out
    }

    /// The pieces the held sources of `thing` at node `n` reach.
    pub fn held_reach(&self, n: usize, thing: Thing) -> BTreeSet<Pid> {
        let roots = self.nodes[n].held.iter().filter(|s| self.sources[**s].thing == thing).flat_map(|s| self.sources[*s].links.iter().map(|l| l.piece));
        self.reach(roots)
    }

    /// Whether node `n` may read interior node `p`: it holds it, or fetches it (a peer's entry of
    /// one of its units, or another node holding it).
    fn fetch(&mut self, n: usize, p: Pid) -> bool {
        if self.nodes[n].blobs.contains(&p) {
            return true;
        }
        let at_store = self.entries.iter().any(|(g, q)| *q == p && self.nodes[n].unit_tids.contains(g));
        let at_peer = self.nodes.iter().enumerate().any(|(m, s)| m != n && s.blobs.contains(&p));
        if at_store || at_peer {
            self.nodes[n].blobs.insert(p);
        }
        at_store || at_peer
    }

    /// Node `n` drops held source `s`: its links join the freed set first (durable), then the
    /// body goes.
    pub fn drop_source(&mut self, n: usize, s: usize) {
        let src = self.sources[s].clone();
        for l in src.links {
            self.nodes[n].freed.insert((src.thing, l));
        }
        self.nodes[n].held.remove(&s);
    }

    /// One step of node `n` on freed link `(thing, l)`.
    pub fn step(&mut self, n: usize, thing: Thing, l: &Link) -> Step {
        // the reach of the held sources needs every interior node on the way
        let roots: Vec<Pid> = self.nodes[n].held.iter().filter(|s| self.sources[**s].thing == thing).flat_map(|s| self.sources[*s].links.iter().map(|l| l.piece)).collect();
        for p in self.reach(roots) {
            if !self.pieces[p].kids.is_empty() && !self.fetch(n, p) {
                return Step::Waits;
            }
        }
        if self.held_reach(n, thing).contains(&l.piece) {
            self.nodes[n].freed.remove(&(thing, l.clone()));
            return Step::Kept;
        }
        let kids = self.pieces[l.piece].kids.clone();
        if !kids.is_empty() && !self.fetch(n, l.piece) {
            return Step::Waits;
        }
        let checked = self.nodes[n].blobs.contains(&l.piece);
        // a held blob is used only as a piece of the thing by its salt
        if checked && self.pieces[l.piece].thing != thing {
            self.nodes[n].freed.remove(&(thing, l.clone()));
            return Step::Kept;
        }
        for k in kids {
            self.nodes[n].freed.insert((thing, k));
        }
        if self.nodes[n].blobs.remove(&l.piece) {
            self.deleted.push(Deleted { node: n, unit_tid: None, piece: l.piece, thing, checked });
        }
        // a delete names the piece salt of `thing` and the link's key: a store removes an entry
        // only when its blob bears it, i.e. is a piece of `thing` (checked or not here)
        let unit_tids = self.unit_tids.get(&thing).cloned().unwrap_or_default();
        for g in unit_tids {
            if self.nodes[n].unit_tids.contains(&g) && self.pieces[l.piece].thing == thing && self.entries.remove(&(g, l.piece)) {
                self.deleted.push(Deleted { node: n, unit_tid: Some(g), piece: l.piece, thing, checked });
            }
        }
        self.nodes[n].freed.remove(&(thing, l.clone()));
        Step::Done
    }

    /// Runs every node's freed set in a random interleaving until nothing moves.
    pub fn settle(&mut self, rng: &mut Rng) {
        loop {
            let mut work: Vec<(usize, Thing, Link)> = self.nodes.iter().enumerate().flat_map(|(n, s)| s.freed.iter().map(move |(t, l)| (n, *t, l.clone()))).collect();
            rng.shuffle(&mut work);
            let mut moved = false;
            for (n, t, l) in work {
                if self.nodes[n].freed.contains(&(t, l.clone())) && self.step(n, t, &l) != Step::Waits {
                    moved = true;
                }
            }
            if !moved {
                return;
            }
        }
    }
}

/// Generates a world: two things (units 1 and 2 for thing 1, unit 1 for thing 2), values as
/// trees of depth up to two reusing earlier pieces of their thing, hostile writers linking the
/// other thing's pieces, and nodes holding a subset of the sources, of the blobs and of the units.
pub fn world(seed: u64) -> (World, Rng) {
    let mut rng = Rng::new(seed);
    let mut w = World::default();
    w.unit_tids.insert(1, vec![1, 2]);
    w.unit_tids.insert(2, vec![1]);
    let mut known: BTreeMap<Thing, Vec<Link>> = BTreeMap::new();
    let n_values = 2 + rng.below(4) as usize;
    for _ in 0..n_values {
        let thing: Thing = 1 + rng.below(2) as Thing;
        let hostile = rng.chance(15);
        let mut roots = Vec::new();
        for _ in 0..1 + rng.below(2) {
            let root = value(&mut w, &mut rng, hostile, thing, &known, 2);
            roots.push(root);
        }
        // a hostile writer links a piece of the other thing it reads
        if hostile {
            let other = if thing == 1 { 2 } else { 1 };
            if let Some(l) = known.get(&other).and_then(|ls| (!ls.is_empty()).then(|| ls[rng.below(ls.len() as u64) as usize].clone())) {
                for g in w.unit_tids[&thing].clone() {
                    w.entries.insert((g, l.piece));
                }
                roots.push(l);
            }
        }
        for r in &roots {
            let mut todo = vec![r.clone()];
            while let Some(l) = todo.pop() {
                known.entry(thing).or_default().push(l.clone());
                todo.extend(w.pieces[l.piece].kids.clone());
            }
        }
        w.sources.push(Source { thing, links: roots });
    }
    for _ in 0..2 + rng.below(2) {
        let mut s = NodeState::default();
        for i in 0..w.sources.len() {
            if rng.chance(60) {
                s.held.insert(i);
            }
        }
        for p in w.reach(s.held.iter().flat_map(|i| w.sources[*i].links.iter().map(|l| l.piece)).collect::<Vec<_>>()) {
            if rng.chance(80) {
                s.blobs.insert(p);
            }
        }
        for g in [1, 2] {
            if rng.chance(75) {
                s.unit_tids.insert(g);
            }
        }
        w.nodes.push(s);
    }
    (w, rng)
}

/// A value tree of up to `depth` levels on `thing`: each child reuses a known piece of the thing
/// (a hostile writer: any piece it knows, the other thing's among them) half the time, else is new.
fn value(w: &mut World, rng: &mut Rng, hostile: bool, thing: Thing, known: &BTreeMap<Thing, Vec<Link>>, depth: u32) -> Link {
    if let Some(ls) = known.get(&thing) {
        let fits: Vec<&Link> = ls.iter().filter(|l| hostile || w.pieces[l.piece].thing == thing).collect();
        if !fits.is_empty() && rng.chance(40) {
            return fits[rng.below(fits.len() as u64) as usize].clone();
        }
    }
    let kids = if depth > 0 && rng.chance(60) { (0..1 + rng.below(3)).map(|_| value(w, rng, hostile, thing, known, depth - 1)).collect() } else { Vec::new() };
    let id = w.pieces.len();
    w.pieces.push(Piece { thing, kids });
    for g in w.unit_tids[&thing].clone() {
        w.entries.insert((g, id));
    }
    Link { piece: id }
}
