//! The structure for removing a strong cheaply (spec/sync-set.md §2 Cost): a spanning tree of
//! one node's held set, with the counts in notes/reference-models.md (held-model strong_tree).
//! Tests: tests/it/spec_strong_tree.rs.
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub type T = usize;
pub type Set = BTreeSet<T>;

pub const ROOT: T = 0;

/// The plan's structure for one node's held set: each held thing but the root records one strong
/// towards the root (`parent`), a spanning tree of the held set; removing a tree edge marks the
/// target's subtree, re-attaches each member a held referrer outside it still reaches and what
/// those reach, and drops the rest. `work` counts edges examined and tree steps.
#[derive(Clone, Debug, Default)]
pub struct Tree {
    pub out: BTreeMap<T, Set>,
    pub inn: BTreeMap<T, Set>,
    pub parent: BTreeMap<T, T>,
    pub children: BTreeMap<T, Set>,
    pub held: Set,
    pub work: u64,
    /// Mutation: no re-attach step (a tree edge's target with no referrer outside its subtree
    /// drops the whole subtree).
    pub naive: bool,
    /// Before marking the subtree, try the target's other referrers by walking each one's parent
    /// chain (cost: depth); off, a removed tree edge always marks the subtree (cost: its size).
    pub ancestor_step: bool,
}

impl Tree {
    pub fn new(naive: bool, ancestor_step: bool) -> Tree {
        Tree { held: Set::from([ROOT]), naive, ancestor_step, ..Tree::default() }
    }
    fn set_parent(&mut self, x: T, p: T) {
        if let Some(old) = self.parent.insert(x, p) {
            self.children.get_mut(&old).unwrap().remove(&x);
        }
        self.children.entry(p).or_default().insert(x);
        self.held.insert(x);
    }
    fn reach_from(&mut self, x: T) {
        let mut q = VecDeque::from([x]);
        while let Some(x) = q.pop_front() {
            for y in self.out.get(&x).cloned().unwrap_or_default() {
                self.work += 1;
                if !self.held.contains(&y) {
                    self.set_parent(y, x);
                    q.push_back(y);
                }
            }
        }
    }
    pub fn add(&mut self, u: T, v: T) {
        self.work += 1;
        if !self.out.entry(u).or_default().insert(v) {
            return;
        }
        self.inn.entry(v).or_default().insert(u);
        if self.held.contains(&u) && !self.held.contains(&v) {
            self.set_parent(v, u);
            self.reach_from(v);
        }
    }
    /// Whether `w`'s parent chain meets `v` (detached) before the root.
    fn below(&mut self, mut w: T, v: T) -> bool {
        loop {
            self.work += 1;
            if w == v {
                return true;
            }
            if w == ROOT {
                return false;
            }
            w = self.parent[&w];
        }
    }
    pub fn remove(&mut self, u: T, v: T) {
        self.work += 1;
        if !self.out.get_mut(&u).is_some_and(|s| s.remove(&v)) {
            return;
        }
        self.inn.get_mut(&v).unwrap().remove(&u);
        if self.parent.get(&v) != Some(&u) {
            return;
        }
        self.parent.remove(&v);
        self.children.get_mut(&u).unwrap().remove(&v);
        if self.ancestor_step {
            for w in self.inn[&v].clone() {
                self.work += 1;
                if self.held.contains(&w) && !self.below(w, v) {
                    self.set_parent(v, w);
                    return;
                }
            }
        }
        // The subtree hanging off v.
        let mut sub = Set::from([v]);
        let mut stack = vec![v];
        while let Some(x) = stack.pop() {
            for c in self.children.get(&x).cloned().unwrap_or_default() {
                self.work += 1;
                if sub.insert(c) {
                    stack.push(c);
                }
            }
        }
        let mut rest = sub.clone();
        if !self.naive {
            // Re-attach: members with a held referrer outside, then what they reach inside.
            let mut q = VecDeque::new();
            for &x in &sub {
                for &w in self.inn.get(&x).into_iter().flatten() {
                    self.work += 1;
                    if self.held.contains(&w) && !sub.contains(&w) {
                        q.push_back((x, w));
                        break;
                    }
                }
            }
            for &(x, _) in &q {
                rest.remove(&x);
            }
            while let Some((x, w)) = q.pop_front() {
                self.set_parent(x, w);
                for y in self.out.get(&x).cloned().unwrap_or_default() {
                    self.work += 1;
                    if rest.remove(&y) {
                        q.push_back((y, x));
                    }
                }
            }
        }
        for x in rest {
            self.held.remove(&x);
            if let Some(p) = self.parent.remove(&x) {
                if let Some(ch) = self.children.get_mut(&p) {
                    ch.remove(&x);
                }
            }
            self.children.remove(&x);
        }
    }
    /// From-scratch reachability, the oracle.
    pub fn reach(&self) -> Set {
        let mut seen = Set::from([ROOT]);
        let mut stack = vec![ROOT];
        while let Some(x) = stack.pop() {
            for &y in self.out.get(&x).into_iter().flatten() {
                if seen.insert(y) {
                    stack.push(y);
                }
            }
        }
        seen
    }
    /// The tree is a spanning tree of `held`: each held thing's parent is held, the parent's
    /// strong to it is present, and its chain ends at the root.
    pub fn consistent(&self) -> bool {
        self.held.iter().all(|&x| {
            let mut y = x;
            for _ in 0..=self.held.len() {
                if y == ROOT {
                    return true;
                }
                let Some(&p) = self.parent.get(&y) else { return false };
                if !self.held.contains(&p) || !self.out.get(&p).is_some_and(|s| s.contains(&y)) {
                    return false;
                }
                y = p;
            }
            false
        }) && self.parent.keys().all(|x| self.held.contains(x))
    }
}
