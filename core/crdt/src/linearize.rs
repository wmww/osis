//! Linearization of a sequence (spec/crdt.md §6): the anchor tree with cycles broken, traversed
//! depth-first from HEAD, then the `END` elements. A deterministic function of the state; never
//! recursive, and bounded: each element is demoted at most twice. Works on indices into the
//! dot-ordered records (anchors resolve by binary search), so a pass is a few linear sweeps and
//! one sort of each sibling list.
//!
//! A node is a record, a range record (`seq_span`) split only after elements that something
//! anchors at: inside a node each element is the only child of the one before (a creation
//! chain) or none has a position write (all on `END` in dot order), so the node places like its
//! elements, and its first element's edge has the smallest stamp of the chain (§6.2 picks the
//! same victim). A dot an anchor names that is no element in the state is a virtual node: on
//! `END` from the start, its children below it (§6.1).

use crate::seq::{Anchor, PosW, SeqElem, sib_key};
use crate::seq_span::{Elems, nth, piece};
use crate::stamp::{Dot, SourceKind, Stamp};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};

/// A record or a piece of a range record.
pub(crate) struct Node<'a> {
    pub dot: Cow<'a, Dot>,
    pub elem: Cow<'a, SeqElem>,
}

/// Placement by index: node `i < real` is the `i`-th record piece in dot order, the rest are
/// virtual anchors (dots named by anchors that are no element in the state, in dot order).
pub(crate) struct Placed<'a> {
    pub nodes: Vec<Node<'a>>,
    /// Placed real nodes in order.
    pub order: Vec<usize>,
    /// Chosen parent node per node.
    pub parent: Vec<Option<usize>>,
    /// Anchors of position writes that name no element: the virtual anchors (§6.1).
    pub waiting: HashSet<Dot>,
    /// Whether each real node's chosen edge names HEAD.
    pub head: Vec<bool>,
    /// Nodes on a cycle some demotion broke (§6.2).
    pub cyc: Vec<usize>,
    /// Each real node's candidate (§6.2): 0 `cur`, 1 `prev`, 2 `END`, which one without a position write has as 0.
    pub cand: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Edge {
    Head,
    Node(usize),
    End,
}

struct Graph<'a> {
    /// First dot and span per node.
    dots: Vec<&'a Dot>,
    spans: Vec<u64>,
    pos: Vec<&'a [PosW]>,
    real: usize,
    /// Candidate per element: 0 = `cur`, 1 = `prev`, 2 = `END` (§6.2).
    cand: Vec<u8>,
    edge: Vec<Edge>,
}

impl Graph<'_> {
    fn lookup(&self, x: &Dot) -> Option<usize> {
        let (real, virt) = self.dots.split_at(self.real);
        // the node at or before `x` holds it if `x` is in its span
        let i = real.partition_point(|d| *d <= x).checked_sub(1);
        let held = i.filter(|i| real.get(*i).zip(self.spans.get(*i)).is_some_and(|(d, n)| crate::seq_span::holds(d, *n, x)));
        held.or_else(|| virt.binary_search(&x).ok().map(|j| self.real + j))
    }
    fn compute(&self, i: usize) -> Edge {
        let c = self.cand.get(i).copied().unwrap_or(2);
        let Some((_, a, _)) = self.pos.get(i).and_then(|p| p.get(usize::from(c))) else { return Edge::End };
        match a {
            Anchor::Head => Edge::Head,
            // every anchor is a node, a virtual one included
            Anchor::Dot(x) => self.lookup(x).map_or(Edge::End, Edge::Node),
        }
    }
    /// `lookup` for an anchor of node `i`: typing anchors at the node just before in dot order.
    fn lookup_near(&self, x: &Dot, i: usize) -> Option<usize> {
        let held = |j: usize| j < self.real && self.dots.get(j).zip(self.spans.get(j)).is_some_and(|(d, n)| crate::seq_span::holds(d, *n, x));
        match i.checked_sub(1) {
            Some(j) if held(j) => Some(j),
            _ => self.lookup(x),
        }
    }
    fn parent(&self, i: usize) -> Option<usize> {
        match self.edge.get(i) {
            Some(Edge::Node(j)) => Some(*j),
            _ => None,
        }
    }
    /// Stamp of the chosen edge (`None` on `END`).
    fn stamp(&self, i: usize) -> Option<&Stamp> {
        let c = usize::from(self.cand.get(i).copied().unwrap_or(2));
        self.pos.get(i).and_then(|p| p.get(c)).map(|p| &p.0)
    }
    /// Sibling key of the chosen edge (`None` on `END`, §6.1).
    fn key(&self, i: usize) -> Option<&Stamp> {
        let c = usize::from(self.cand.get(i).copied().unwrap_or(2));
        self.pos.get(i).and_then(|p| p.get(c)).map(sib_key)
    }
    /// Demotes the element of `cycle` whose current edge has the smallest stamp (§6.2 step 2).
    fn demote(&mut self, cycle: &[usize]) -> Option<usize> {
        let v = *cycle.iter().min_by(|a, b| self.stamp(**a).cmp(&self.stamp(**b)).then_with(|| self.dots.get(**a).cmp(&self.dots.get(**b))))?;
        let has_prev = self.pos.get(v).is_some_and(|p| p.len() > 1);
        if let Some(c) = self.cand.get_mut(v) {
            *c = if *c == 0 && has_prev { 1 } else { 2 };
        }
        let e = self.compute(v);
        if let Some(x) = self.edge.get_mut(v) {
            *x = e;
        }
        Some(v)
    }
}

/// The records as nodes: a range record is split after each element some position write
/// anchors at, where a virtual `Derived` anchor sits between its elements in dot order, and
/// before each element anchored elsewhere than at the element before (`SeqElem::own_anchor`).
fn nodes(elems: &Elems) -> Vec<Node<'_>> {
    let mut targets: Vec<Dot> = Vec::new();
    if elems.values().any(|e| e.span > 1) {
        let own = elems.iter().filter(|(_, e)| e.each.as_ref().is_some_and(|x| x.at.is_some())).flat_map(|(_, e)| (1..e.span).filter_map(|i| e.own_anchor(i)));
        targets = elems.values().flat_map(|e| e.pos.iter()).map(|(_, a, _)| a.clone()).chain(own).filter_map(|a| if let Anchor::Dot(d) = a { Some(d) } else { None }).collect();
        targets.sort();
        targets.dedup();
    }
    let mut out = Vec::with_capacity(elems.len());
    for (d, e) in elems {
        if e.span == 1 {
            out.push(Node { dot: Cow::Borrowed(d), elem: Cow::Borrowed(e) });
            continue;
        }
        let last = nth(d, e.span - 1);
        let from = targets.partition_point(|t| t < d);
        // offsets where a node ends
        let mut ends: Vec<u64> = Vec::new();
        for t in targets.get(from..).unwrap_or_default().iter().take_while(|t| *t < &last) {
            // an element anchored at, or a virtual `Derived(S, c)` anchor (absent from the
            // state, so placed on END between `(S, c)` and `(S, c + 1)`, §6.1) after `(S, c)`
            let c = match t.src.kind() {
                SourceKind::Derived(u) if u.src == d.src => u.ctr,
                _ if t.src == d.src => t.ctr,
                _ => continue,
            };
            ends.push(c - d.ctr + 1);
        }
        if e.each.as_ref().is_some_and(|x| x.at.is_some()) {
            ends.extend((1..e.span).filter(|i| e.own_anchor(*i).is_some()));
            ends.sort_unstable();
        }
        let mut off = 0;
        for end in ends {
            if end <= off || end >= e.span {
                continue;
            }
            let (x, y) = piece(d, e, off, end - off);
            out.push(Node { dot: Cow::Owned(x), elem: Cow::Owned(y) });
            off = end;
        }
        if off == 0 {
            out.push(Node { dot: Cow::Borrowed(d), elem: Cow::Borrowed(e) });
        } else {
            let (x, y) = piece(d, e, off, e.span - off);
            out.push(Node { dot: Cow::Owned(x), elem: Cow::Owned(y) });
        }
    }
    out
}

/// Places the elements of a sequence (§6), by index.
pub(crate) fn place_idx(elems: &Elems) -> Placed<'_> {
    let nodes = nodes(elems);
    let held = |d: &Dot| crate::seq_span::find(elems, d).is_some();
    // anchors naming a dot that is no element in the state are virtual anchors on END (§6.1)
    let mut virt: Vec<Dot> = nodes
        .iter()
        .flat_map(|n| n.elem.pos.iter())
        .filter_map(|(_, a, _)| match a {
            Anchor::Dot(d) if !held(d) => Some(d.clone()),
            _ => None,
        })
        .collect();
    virt.sort();
    virt.dedup();
    let real = nodes.len();
    let n = real + virt.len();
    let mut g = Graph { dots: Vec::with_capacity(n), spans: Vec::with_capacity(real), pos: Vec::with_capacity(n), real, cand: vec![0; n], edge: Vec::new() };
    for x in &nodes {
        g.dots.push(&x.dot);
        g.spans.push(x.elem.span);
        g.pos.push(&x.elem.pos);
    }
    for d in &virt {
        g.dots.push(d);
        g.pos.push(&[]);
    }
    // first edges (`cur`, §6.2 step 1)
    g.edge = Vec::with_capacity(n);
    for i in 0..n {
        let edge = match g.pos.get(i).and_then(|p| p.first()) {
            None => Edge::End,
            Some((_, Anchor::Head, _)) => Edge::Head,
            Some((_, Anchor::Dot(x), _)) => g.lookup_near(x, i).map_or(Edge::End, Edge::Node),
        };
        g.edge.push(edge);
    }
    let cyc = break_cycles(&mut g);
    let (order, parent) = traverse(&g);
    let head = g.edge.iter().take(real).map(|e| *e == Edge::Head).collect();
    g.cand.truncate(real);
    let cand = std::mem::take(&mut g.cand);
    drop(g);
    Placed {
        nodes,
        order,
        parent,
        waiting: virt.into_iter().collect(),
        head,
        cyc,
        cand,
    }
}

/// The position write each of `dots` is placed by (§6.2), of those not on `END`.
pub(crate) fn chosen(elems: &Elems, dots: &std::collections::BTreeSet<&Dot>) -> BTreeMap<Dot, PosW> {
    let p = place_idx(elems);
    p.nodes.iter().zip(&p.cand).filter(|(n, _)| dots.contains(&*n.dot)).filter_map(|(n, c)| Some((n.dot.clone().into_owned(), n.elem.pos.get(usize::from(*c))?.clone()))).collect()
}

/// Places the elements of a sequence (§6), by dot.
#[cfg(test)]
pub(crate) fn place(elems: &Elems, text: bool) -> crate::seq_lin::Placement {
    crate::seq_lin::Placement::of(&place_idx(elems), text)
}

/// The dots of the nodes whose `cur` the cycle breaking demoted (§6.2 step 2).
#[cfg(fuzzing)]
pub(crate) fn demoted(elems: &Elems) -> Vec<Dot> {
    let p = place_idx(elems);
    p.nodes.iter().zip(&p.cand).filter(|(_, c)| **c != 0).map(|(n, _)| n.dot.clone().into_owned()).collect()
}

#[cfg(test)]
thread_local! {
    /// Walk steps `break_cycles` took on this thread (tests).
    static WALKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Walk steps `break_cycles` took on this thread since the last call; resets (tests).
#[cfg(test)]
pub(crate) fn walk_probe() -> usize {
    WALKED.with(|w| w.replace(0))
}

/// Demotes edges until the parent graph is acyclic (§6.2). Cycles are vertex-disjoint and each
/// demotion is forced, so any walk may demote the cycle it finds. A node whose parent path ends at
/// HEAD or END is on no cycle and only nodes on a cycle change edges, so that mark
/// persists; within a round every node is walked once. Later rounds start from the victims, the
/// only nodes whose new edge can close a cycle. Returns the nodes of every cycle broken.
fn break_cycles(g: &mut Graph) -> Vec<usize> {
    let n = g.dots.len();
    let mut term = vec![false; n];
    let mut mark = vec![0usize; n];
    let mut at = vec![0usize; n];
    let mut path: Vec<usize> = Vec::new();
    let mut starts: Vec<usize> = (0..n).collect();
    let mut round = 0usize;
    let mut on_cycles = Vec::new();
    while !starts.is_empty() {
        round += 1;
        let mut victims = Vec::new();
        for s in std::mem::take(&mut starts) {
            path.clear();
            let mut cur = s;
            let reached = loop {
                if term.get(cur) != Some(&false) {
                    break true;
                }
                if mark.get(cur) == Some(&round) {
                    // seen this round: on this walk it closes a cycle, else an earlier walk settled it
                    let k = at.get(cur).copied().unwrap_or(usize::MAX);
                    if path.get(k) == Some(&cur) {
                        let cyc: Vec<usize> = path.get(k..).map(<[usize]>::to_vec).unwrap_or_default();
                        if let Some(v) = g.demote(&cyc) {
                            victims.push(v);
                        }
                        on_cycles.extend(cyc);
                    }
                    break false;
                }
                if let Some(m) = mark.get_mut(cur) {
                    *m = round;
                }
                if let Some(a) = at.get_mut(cur) {
                    *a = path.len();
                }
                path.push(cur);
                #[cfg(test)]
                WALKED.with(|w| w.set(w.get() + 1));
                match g.parent(cur) {
                    Some(p) => cur = p,
                    None => break true,
                }
            };
            if reached {
                for i in &path {
                    if let Some(t) = term.get_mut(*i) {
                        *t = true;
                    }
                }
            }
        }
        starts = victims;
    }
    on_cycles
}


/// Depth-first from HEAD (children greatest stamp first), then the `END` elements by dot with
/// their subtrees (§6.1, §6.2 step 3). Returns the placed real nodes and every node's parent.
fn traverse(g: &Graph) -> (Vec<usize>, Vec<Option<usize>>) {
    let n = g.dots.len();
    // children lists in one array (HEAD is slot n, END slot n + 1)
    let slot = |e: Edge| match e {
        Edge::Node(j) => j,
        Edge::Head => n,
        Edge::End => n + 1,
    };
    let mut start = vec![0usize; n + 3];
    for e in &g.edge {
        if let Some(s) = start.get_mut(slot(*e) + 1) {
            *s += 1;
        }
    }
    for k in 1..start.len() {
        let prev = start.get(k - 1).copied().unwrap_or(0);
        if let Some(s) = start.get_mut(k) {
            *s += prev;
        }
    }
    let mut fill = start.clone();
    let mut kids = vec![0usize; start.last().copied().unwrap_or(0)];
    for (i, e) in g.edge.iter().enumerate() {
        if let Some(f) = fill.get_mut(slot(*e)) {
            if let Some(k) = kids.get_mut(*f) {
                *k = i;
            }
            *f += 1;
        }
    }
    let range = |s: usize| start.get(s).copied().unwrap_or(0)..start.get(s + 1).copied().unwrap_or(0);
    for s in 0..=n {
        if let Some(c) = kids.get_mut(range(s)).filter(|c| c.len() > 1) {
            c.sort_by(|a, b| g.key(*b).cmp(&g.key(*a)).then_with(|| g.dots.get(*a).cmp(&g.dots.get(*b))));
        }
    }
    // END elements by dot ascending: node indices are already in dot order per part
    if let Some(c) = kids.get_mut(range(n + 1)) {
        c.sort_by(|a, b| g.dots.get(*a).cmp(&g.dots.get(*b)));
    }
    let mut stack: Vec<usize> = kids.get(range(n + 1)).unwrap_or_default().iter().rev().copied().collect();
    stack.extend(kids.get(range(n)).unwrap_or_default().iter().rev());
    let mut done = vec![false; n];
    let mut order = Vec::with_capacity(g.real);
    while let Some(i) = stack.pop() {
        match done.get_mut(i) {
            Some(d) if !*d => *d = true,
            _ => continue,
        }
        if i < g.real {
            order.push(i);
        }
        stack.extend(kids.get(range(i)).unwrap_or_default().iter().rev());
    }
    let parent = (0..n).map(|i| g.parent(i)).collect();
    (order, parent)
}
