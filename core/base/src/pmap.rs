//! Persistent ordered maps and sets (notes/snapshot-reads-design.md, The engine's state): a
//! B+tree whose nodes are shared between clones, so a clone costs one pointer copy and a write
//! copies only the nodes on its path that another clone still shares (`Arc::make_mut`). At rest a
//! map holds what a `BTreeMap` does, plus a node header per few entries. Ordered iteration, so
//! anything derived from it is as deterministic as from a `BTreeMap`.

use std::borrow::Borrow;
use std::ops::{Bound, RangeBounds};
use std::sync::Arc;

/// Entries per leaf and children per branch, at most (a split halves a node past it). A write
/// under a clone copies one node per level, so this bounds the copy as much as the depth does.
const MAX: usize = 16;
/// A node other than the root holds at least this many (a removal below it merges or borrows).
const MIN: usize = MAX / 2;

#[derive(Clone)]
enum Node<K, V> {
    Leaf(Vec<(K, V)>),
    /// Separators and children: `keys[i]` is above every key of `kids[i]` and at most every key of
    /// `kids[i + 1]` (one key fewer than children).
    Branch(Vec<K>, Vec<Arc<Node<K, V>>>),
}

impl<K, V> Node<K, V> {
    fn size(&self) -> usize {
        match self {
            Node::Leaf(es) => es.len(),
            Node::Branch(_, kids) => kids.len(),
        }
    }
}

/// Bytes of nodes copied by writes under a clone, ever, process-wide (`copied`).
static COPIED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The bytes of nodes writes copied because a clone shared them, ever, process-wide: each copied
/// node's entries (or separators and child pointers), not what the entries' own clones allocate.
/// Measurements only (issues/memory-per-commit.md).
pub fn copied() -> u64 {
    COPIED.load(std::sync::atomic::Ordering::Relaxed)
}

/// The node to write in place, copied first if a clone shares it.
fn cow<K: Clone, V: Clone>(a: &mut Arc<Node<K, V>>) -> &mut Node<K, V> {
    if Arc::strong_count(a) > 1 {
        let bytes = match &**a {
            Node::Leaf(es) => es.len() * std::mem::size_of::<(K, V)>(),
            Node::Branch(keys, kids) => keys.len() * std::mem::size_of::<K>() + kids.len() * std::mem::size_of::<Arc<Node<K, V>>>(),
        };
        COPIED.fetch_add(bytes as u64, std::sync::atomic::Ordering::Relaxed);
    }
    Arc::make_mut(a)
}

/// The child of a branch whose keys `q` would be among.
fn child_for<K: Borrow<Q>, Q: Ord + ?Sized>(keys: &[K], q: &Q) -> usize {
    keys.partition_point(|k| k.borrow() <= q)
}

/// A persistent ordered map.
pub struct PMap<K, V> {
    root: Option<Arc<Node<K, V>>>,
    len: usize,
}

impl<K, V> Clone for PMap<K, V> {
    fn clone(&self) -> Self {
        PMap { root: self.root.clone(), len: self.len }
    }
}

impl<K, V> Default for PMap<K, V> {
    fn default() -> Self {
        PMap { root: None, len: 0 }
    }
}

impl<K, V> PMap<K, V> {
    pub fn new() -> Self {
        PMap::default()
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    /// Whether the two share their whole tree (equal then; unequal pointers may hold equal maps).
    pub fn ptr_eq(&self, other: &Self) -> bool {
        match (&self.root, &other.root) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
    pub fn iter(&self) -> Iter<'_, K, V> {
        let r = match self.root.as_deref() {
            Some(root) => Range { front: edge(root, true), back: edge(root, false), done: false },
            None => Range { front: Vec::new(), back: Vec::new(), done: true },
        };
        Iter { r, left: self.len }
    }
    pub fn keys(&self) -> Keys<'_, K, V> {
        Keys(self.iter())
    }
    pub fn values(&self) -> Values<'_, K, V> {
        Values(self.iter())
    }
    pub fn first_key_value(&self) -> Option<(&K, &V)> {
        self.iter().next()
    }
    pub fn last_key_value(&self) -> Option<(&K, &V)> {
        self.iter().next_back()
    }
}

impl<K: Ord, V> PMap<K, V> {
    fn raw_range<Q: Ord + ?Sized>(&self, lo: Bound<&Q>, hi: Bound<&Q>) -> Range<'_, K, V>
    where
        K: Borrow<Q>,
    {
        let Some(root) = self.root.as_deref() else { return Range { front: Vec::new(), back: Vec::new(), done: true } };
        let front = seek(root, lo, true);
        let back = seek(root, hi, false);
        let done = match (at(&front), at(&back)) {
            (Some(a), Some(b)) => a.0.borrow() > b.0.borrow(),
            _ => true,
        };
        Range { front, back, done }
    }
    pub fn get<Q: Ord + ?Sized>(&self, q: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        self.get_key_value(q).map(|(_, v)| v)
    }
    pub fn get_key_value<Q: Ord + ?Sized>(&self, q: &Q) -> Option<(&K, &V)>
    where
        K: Borrow<Q>,
    {
        let mut n = self.root.as_deref()?;
        loop {
            match n {
                Node::Leaf(es) => {
                    let i = es.binary_search_by(|(k, _)| k.borrow().cmp(q)).ok()?;
                    return es.get(i).map(|(k, v)| (k, v));
                }
                Node::Branch(keys, kids) => n = kids.get(child_for(keys, q))?,
            }
        }
    }
    pub fn contains_key<Q: Ord + ?Sized>(&self, q: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.get(q).is_some()
    }
    /// The entries with keys in `r`, ascending.
    pub fn range<Q: Ord + ?Sized, R: RangeBounds<Q>>(&self, r: R) -> Range<'_, K, V>
    where
        K: Borrow<Q>,
    {
        self.raw_range(r.start_bound(), r.end_bound())
    }
}

impl<K: Ord + Clone, V: Clone> PMap<K, V> {
    /// The value of `q`, to change in place (its path copied where shared).
    pub fn get_mut<Q: Ord + ?Sized>(&mut self, q: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
    {
        // a miss copies nothing
        if !self.contains_key(q) {
            return None;
        }
        let mut n = cow(self.root.as_mut()?);
        loop {
            match n {
                Node::Leaf(es) => {
                    let i = es.binary_search_by(|(k, _)| k.borrow().cmp(q)).ok()?;
                    return es.get_mut(i).map(|(_, v)| v);
                }
                Node::Branch(keys, kids) => {
                    let i = child_for(keys, q);
                    n = cow(kids.get_mut(i)?);
                }
            }
        }
    }
    /// The value of `k`, inserted from `f` if absent, to change in place.
    pub fn get_or_insert_with(&mut self, k: K, f: impl FnOnce() -> V) -> &mut V {
        if !self.contains_key(&k) {
            self.insert(k.clone(), f());
        }
        match self.get_mut(&k) {
            Some(v) => v,
            None => unreachable!("inserted above"),
        }
    }
    pub fn insert(&mut self, k: K, v: V) -> Option<V> {
        let Some(root) = self.root.as_mut() else {
            self.root = Some(Arc::new(Node::Leaf(vec![(k, v)])));
            self.len = 1;
            return None;
        };
        let (old, split) = insert_in(cow(root), k, v);
        if let Some((sep, right)) = split
            && let Some(left) = self.root.take()
        {
            self.root = Some(Arc::new(Node::Branch(vec![sep], vec![left, right])));
        }
        if old.is_none() {
            self.len += 1;
        }
        old
    }
    pub fn remove<Q: Ord + ?Sized>(&mut self, q: &Q) -> Option<V>
    where
        K: Borrow<Q>,
    {
        // a miss copies nothing
        if !self.contains_key(q) {
            return None;
        }
        let root = cow(self.root.as_mut()?);
        let old = remove_in(root, q);
        let shrink = match root {
            Node::Leaf(es) if es.is_empty() => Some(None),
            Node::Branch(_, kids) if kids.len() == 1 => Some(kids.pop()),
            _ => None,
        };
        if let Some(r) = shrink {
            self.root = r;
        }
        if old.is_some() {
            self.len -= 1;
        }
        old
    }
    /// Keeps the entries `f` accepts.
    pub fn retain(&mut self, mut f: impl FnMut(&K, &V) -> bool) {
        let gone: Vec<K> = self.iter().filter(|(k, v)| !f(k, v)).map(|(k, _)| k.clone()).collect();
        for k in gone {
            self.remove(&k);
        }
    }
}

/// A node split off to the right of the one written, with the separator before it.
type Split<K, V> = Option<(K, Arc<Node<K, V>>)>;

fn insert_in<K: Ord + Clone, V: Clone>(n: &mut Node<K, V>, k: K, v: V) -> (Option<V>, Split<K, V>) {
    match n {
        Node::Leaf(es) => match es.binary_search_by(|(x, _)| x.cmp(&k)) {
            Ok(i) => (es.get_mut(i).map(|e| std::mem::replace(&mut e.1, v)), None),
            Err(i) => {
                es.insert(i, (k, v));
                if es.len() <= MAX {
                    return (None, None);
                }
                let right = es.split_off(es.len() / 2);
                let sep = right.first().map(|e| e.0.clone());
                (None, sep.map(|s| (s, Arc::new(Node::Leaf(right)))))
            }
        },
        Node::Branch(keys, kids) => {
            let i = child_for(keys, &k);
            let Some(child) = kids.get_mut(i) else { return (None, None) };
            let (old, split) = insert_in(cow(child), k, v);
            if let Some((sep, right)) = split {
                keys.insert(i, sep);
                kids.insert(i + 1, right);
                if kids.len() > MAX {
                    let mid = kids.len() / 2;
                    let right_kids = kids.split_off(mid);
                    let right_keys = keys.split_off(mid);
                    // the separator between the halves goes up
                    if let Some(up) = keys.pop() {
                        return (old, Some((up, Arc::new(Node::Branch(right_keys, right_kids)))));
                    }
                }
            }
            (old, None)
        }
    }
}

fn remove_in<K: Ord + Clone + Borrow<Q>, V: Clone, Q: Ord + ?Sized>(n: &mut Node<K, V>, q: &Q) -> Option<V> {
    match n {
        Node::Leaf(es) => {
            let i = es.binary_search_by(|(k, _)| k.borrow().cmp(q)).ok()?;
            Some(es.remove(i).1)
        }
        Node::Branch(keys, kids) => {
            let i = child_for(keys, q);
            let child = cow(kids.get_mut(i)?);
            let old = remove_in(child, q);
            if child.size() < MIN {
                rebalance(keys, kids, i);
            }
            old
        }
    }
}

/// Child `i` of a branch fell below `MIN`: it borrows from a sibling holding more, else merges
/// with one.
fn rebalance<K: Ord + Clone, V: Clone>(keys: &mut Vec<K>, kids: &mut Vec<Arc<Node<K, V>>>, i: usize) {
    let size = |kids: &Vec<Arc<Node<K, V>>>, j: usize| kids.get(j).map_or(0, |c| c.size());
    if i > 0 && size(kids, i - 1) > MIN {
        let (l, r) = kids.split_at_mut(i);
        let (Some(left), Some(child), Some(sep)) = (l.last_mut(), r.first_mut(), keys.get_mut(i - 1)) else { return };
        match (cow(left), cow(child)) {
            (Node::Leaf(le), Node::Leaf(ce)) => {
                if let Some(e) = le.pop() {
                    *sep = e.0.clone();
                    ce.insert(0, e);
                }
            }
            (Node::Branch(lk, lc), Node::Branch(ck, cc)) => {
                if let (Some(k), Some(c)) = (lk.pop(), lc.pop()) {
                    ck.insert(0, std::mem::replace(sep, k));
                    cc.insert(0, c);
                }
            }
            _ => {}
        }
        return;
    }
    if size(kids, i + 1) > MIN {
        let (l, r) = kids.split_at_mut(i + 1);
        let (Some(child), Some(right), Some(sep)) = (l.last_mut(), r.first_mut(), keys.get_mut(i)) else { return };
        match (cow(child), cow(right)) {
            (Node::Leaf(ce), Node::Leaf(re)) => {
                if !re.is_empty() {
                    ce.push(re.remove(0));
                    if let Some(f) = re.first() {
                        *sep = f.0.clone();
                    }
                }
            }
            (Node::Branch(ck, cc), Node::Branch(rk, rc)) if !rk.is_empty() && !rc.is_empty() => {
                ck.push(std::mem::replace(sep, rk.remove(0)));
                cc.push(rc.remove(0));
            }
            _ => {}
        }
        return;
    }
    // merge child j + 1 into child j
    let j = if i > 0 { i - 1 } else { i };
    if j + 1 >= kids.len() {
        return;
    }
    let sep = keys.remove(j);
    let gone = Arc::unwrap_or_clone(kids.remove(j + 1));
    let Some(into) = kids.get_mut(j) else { return };
    match (cow(into), gone) {
        (Node::Leaf(ie), Node::Leaf(ge)) => ie.extend(ge),
        (Node::Branch(ik, ic), Node::Branch(gk, gc)) => {
            ik.push(sep);
            ik.extend(gk);
            ic.extend(gc);
        }
        _ => {}
    }
}

/// A cursor: the path from the root to an entry, each node with the index taken in it.
type Path<'a, K, V> = Vec<(&'a Node<K, V>, usize)>;

/// The entry a path points at.
fn at<'a, K, V>(p: &Path<'a, K, V>) -> Option<&'a (K, V)> {
    match p.last() {
        Some((Node::Leaf(es), i)) => es.get(*i),
        _ => None,
    }
}

/// The path to the first entry at or past `b` (`low`), or the last at or before it; empty if none.
fn seek<'a, K: Borrow<Q>, V, Q: Ord + ?Sized>(root: &'a Node<K, V>, b: Bound<&Q>, low: bool) -> Path<'a, K, V> {
    let mut p = Vec::new();
    let mut n = root;
    loop {
        match n {
            Node::Branch(keys, kids) => {
                let i = match b {
                    Bound::Unbounded if low => 0,
                    Bound::Unbounded => kids.len().saturating_sub(1),
                    Bound::Included(q) => child_for(keys, q),
                    Bound::Excluded(q) if low => child_for(keys, q),
                    Bound::Excluded(q) => keys.partition_point(|k| k.borrow() < q),
                };
                let Some(c) = kids.get(i) else { return Vec::new() };
                p.push((n, i));
                n = c;
            }
            Node::Leaf(es) => {
                // the count of entries before the bound's place
                let before = match b {
                    Bound::Unbounded if low => 0,
                    Bound::Unbounded => es.len(),
                    Bound::Included(q) if low => es.partition_point(|e| e.0.borrow() < q),
                    Bound::Excluded(q) if low => es.partition_point(|e| e.0.borrow() <= q),
                    Bound::Included(q) => es.partition_point(|e| e.0.borrow() <= q),
                    Bound::Excluded(q) => es.partition_point(|e| e.0.borrow() < q),
                };
                if low {
                    if before < es.len() {
                        p.push((n, before));
                    } else {
                        p.push((n, es.len().saturating_sub(1)));
                        step(&mut p, true);
                    }
                } else if before > 0 {
                    p.push((n, before - 1));
                } else {
                    p.push((n, 0));
                    step(&mut p, false);
                }
                return p;
            }
        }
    }
}

/// The path to the first entry (`low`) or the last.
fn edge<K, V>(root: &Node<K, V>, low: bool) -> Path<'_, K, V> {
    let mut p = Vec::new();
    let mut n = root;
    loop {
        let i = if low { 0 } else { n.size().saturating_sub(1) };
        p.push((n, i));
        match n {
            Node::Branch(_, kids) => match kids.get(i) {
                Some(c) => n = c,
                None => return Vec::new(),
            },
            Node::Leaf(_) => return p,
        }
    }
}

/// Moves a path to the next entry (`fwd`) or the previous one; empties it past the end.
fn step<K, V>(p: &mut Path<'_, K, V>, fwd: bool) {
    // up to the first node with a sibling that way
    loop {
        let Some((n, i)) = p.pop() else { return };
        let len = n.size();
        let next = if fwd { (i + 1 < len).then_some(i + 1) } else { i.checked_sub(1) };
        if let Some(j) = next {
            p.push((n, j));
            break;
        }
    }
    // down to the nearest leaf entry
    loop {
        let Some(&(n, i)) = p.last() else { return };
        let Node::Branch(_, kids) = n else { return };
        let Some(c) = kids.get(i) else { return };
        let j = if fwd { 0 } else { c.size().saturating_sub(1) };
        p.push((c, j));
    }
}

/// The entries of a map in a range of keys, ascending (or descending, from the back).
pub struct Range<'a, K, V> {
    front: Path<'a, K, V>,
    back: Path<'a, K, V>,
    done: bool,
}

impl<K, V> Range<'_, K, V> {
    /// Whether the two ends point at one entry.
    fn met(&self) -> bool {
        match (self.front.last(), self.back.last()) {
            (Some((a, i)), Some((b, j))) => std::ptr::eq(*a, *b) && i == j,
            _ => true,
        }
    }
}

impl<'a, K, V> Iterator for Range<'a, K, V> {
    type Item = (&'a K, &'a V);
    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let e = at(&self.front)?;
        if self.met() {
            self.done = true;
        } else {
            step(&mut self.front, true);
        }
        Some((&e.0, &e.1))
    }
}

impl<K, V> DoubleEndedIterator for Range<'_, K, V> {
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let e = at(&self.back)?;
        if self.met() {
            self.done = true;
        } else {
            step(&mut self.back, false);
        }
        Some((&e.0, &e.1))
    }
}

impl<K, V> std::iter::FusedIterator for Range<'_, K, V> {}

/// A map's entries, ascending.
pub struct Iter<'a, K, V> {
    r: Range<'a, K, V>,
    left: usize,
}

impl<'a, K, V> Iterator for Iter<'a, K, V> {
    type Item = (&'a K, &'a V);
    fn next(&mut self) -> Option<Self::Item> {
        let e = self.r.next()?;
        self.left = self.left.saturating_sub(1);
        Some(e)
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.left, Some(self.left))
    }
}

impl<K, V> DoubleEndedIterator for Iter<'_, K, V> {
    fn next_back(&mut self) -> Option<Self::Item> {
        let e = self.r.next_back()?;
        self.left = self.left.saturating_sub(1);
        Some(e)
    }
}

impl<K, V> ExactSizeIterator for Iter<'_, K, V> {}
impl<K, V> std::iter::FusedIterator for Iter<'_, K, V> {}

pub struct Keys<'a, K, V>(Iter<'a, K, V>);

impl<'a, K, V> Iterator for Keys<'a, K, V> {
    type Item = &'a K;
    fn next(&mut self) -> Option<&'a K> {
        self.0.next().map(|e| e.0)
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}

impl<K, V> DoubleEndedIterator for Keys<'_, K, V> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.0.next_back().map(|e| e.0)
    }
}

impl<K, V> ExactSizeIterator for Keys<'_, K, V> {}

pub struct Values<'a, K, V>(Iter<'a, K, V>);

impl<'a, K, V> Iterator for Values<'a, K, V> {
    type Item = &'a V;
    fn next(&mut self) -> Option<&'a V> {
        self.0.next().map(|e| e.1)
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}

impl<K, V> DoubleEndedIterator for Values<'_, K, V> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.0.next_back().map(|e| e.1)
    }
}

impl<K, V> ExactSizeIterator for Values<'_, K, V> {}

impl<'a, K, V> IntoIterator for &'a PMap<K, V> {
    type Item = (&'a K, &'a V);
    type IntoIter = Iter<'a, K, V>;
    fn into_iter(self) -> Iter<'a, K, V> {
        self.iter()
    }
}

/// The entries, cloned out (the nodes may be shared).
impl<K: Clone, V: Clone> IntoIterator for PMap<K, V> {
    type Item = (K, V);
    type IntoIter = std::vec::IntoIter<(K, V)>;
    fn into_iter(self) -> std::vec::IntoIter<(K, V)> {
        self.iter().map(|(k, v)| (k.clone(), v.clone())).collect::<Vec<_>>().into_iter()
    }
}

impl<K: Ord + Clone, V: Clone> FromIterator<(K, V)> for PMap<K, V> {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(it: I) -> Self {
        let mut m = PMap::new();
        m.extend(it);
        m
    }
}

impl<K: Ord + Clone, V: Clone> Extend<(K, V)> for PMap<K, V> {
    fn extend<I: IntoIterator<Item = (K, V)>>(&mut self, it: I) {
        for (k, v) in it {
            self.insert(k, v);
        }
    }
}

impl<K: PartialEq, V: PartialEq> PartialEq for PMap<K, V> {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len && (self.ptr_eq(other) || self.iter().eq(other.iter()))
    }
}

impl<K: Eq, V: Eq> Eq for PMap<K, V> {}

impl<K: std::fmt::Debug, V: std::fmt::Debug> std::fmt::Debug for PMap<K, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

/// A persistent ordered set (`PMap` with no values).
pub struct PSet<T>(PMap<T, ()>);

impl<T> Clone for PSet<T> {
    fn clone(&self) -> Self {
        PSet(self.0.clone())
    }
}

impl<T> Default for PSet<T> {
    fn default() -> Self {
        PSet(PMap::default())
    }
}

impl<T> PSet<T> {
    pub fn new() -> Self {
        PSet::default()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn ptr_eq(&self, other: &Self) -> bool {
        self.0.ptr_eq(&other.0)
    }
    pub fn iter(&self) -> Keys<'_, T, ()> {
        self.0.keys()
    }
    pub fn first(&self) -> Option<&T> {
        self.0.first_key_value().map(|e| e.0)
    }
    pub fn last(&self) -> Option<&T> {
        self.0.last_key_value().map(|e| e.0)
    }
}

impl<T: Ord> PSet<T> {
    pub fn contains<Q: Ord + ?Sized>(&self, q: &Q) -> bool
    where
        T: Borrow<Q>,
    {
        self.0.contains_key(q)
    }
    pub fn get<Q: Ord + ?Sized>(&self, q: &Q) -> Option<&T>
    where
        T: Borrow<Q>,
    {
        self.0.get_key_value(q).map(|e| e.0)
    }
    pub fn range<Q: Ord + ?Sized, R: RangeBounds<Q>>(&self, r: R) -> SetRange<'_, T>
    where
        T: Borrow<Q>,
    {
        SetRange(self.0.range(r))
    }
}

impl<T: Ord + Clone> PSet<T> {
    /// Whether `t` was absent.
    pub fn insert(&mut self, t: T) -> bool {
        if self.0.contains_key(&t) {
            return false;
        }
        self.0.insert(t, ());
        true
    }
    /// Whether `t` was present.
    pub fn remove<Q: Ord + ?Sized>(&mut self, q: &Q) -> bool
    where
        T: Borrow<Q>,
    {
        self.0.remove(q).is_some()
    }
    pub fn retain(&mut self, mut f: impl FnMut(&T) -> bool) {
        self.0.retain(|t, _| f(t));
    }
}

/// A set's members in a range, ascending.
pub struct SetRange<'a, T>(Range<'a, T, ()>);

impl<'a, T> Iterator for SetRange<'a, T> {
    type Item = &'a T;
    fn next(&mut self) -> Option<&'a T> {
        self.0.next().map(|e| e.0)
    }
}

impl<T> DoubleEndedIterator for SetRange<'_, T> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.0.next_back().map(|e| e.0)
    }
}

impl<'a, T> IntoIterator for &'a PSet<T> {
    type Item = &'a T;
    type IntoIter = Keys<'a, T, ()>;
    fn into_iter(self) -> Keys<'a, T, ()> {
        self.iter()
    }
}

/// The members, cloned out (the nodes may be shared).
impl<T: Clone> IntoIterator for PSet<T> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;
    fn into_iter(self) -> std::vec::IntoIter<T> {
        self.iter().cloned().collect::<Vec<T>>().into_iter()
    }
}

impl<T: Ord + Clone> FromIterator<T> for PSet<T> {
    fn from_iter<I: IntoIterator<Item = T>>(it: I) -> Self {
        let mut s = PSet::new();
        s.extend(it);
        s
    }
}

impl<T: Ord + Clone> Extend<T> for PSet<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, it: I) {
        for t in it {
            self.insert(t);
        }
    }
}

impl<T: PartialEq> PartialEq for PSet<T> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<T: Eq> Eq for PSet<T> {}

impl<T: std::fmt::Debug> std::fmt::Debug for PSet<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;
    use proptest::prelude::*;
    use std::collections::BTreeMap;

    fn check<K: Ord + Clone + std::fmt::Debug, V: Clone + PartialEq + std::fmt::Debug>(m: &PMap<K, V>, b: &BTreeMap<K, V>) {
        assert_eq!(m.len(), b.len());
        assert!(m.iter().map(|(k, v)| (k.clone(), v.clone())).eq(b.iter().map(|(k, v)| (k.clone(), v.clone()))));
        assert!(m.iter().rev().map(|(k, _)| k.clone()).eq(b.keys().rev().cloned()));
    }

    /// Every node but the root holds `MIN..=MAX`, separators divide, depth is even.
    fn shape<K: Ord, V>(n: &Node<K, V>, root: bool, lo: Option<&K>, hi: Option<&K>) -> usize {
        assert!(n.size() <= MAX && (root || n.size() >= MIN), "node size {}", n.size());
        match n {
            Node::Leaf(es) => {
                assert!(es.windows(2).all(|w| w[0].0 < w[1].0));
                assert!(es.iter().all(|e| lo.is_none_or(|l| e.0 >= *l) && hi.is_none_or(|h| e.0 < *h)));
                1
            }
            Node::Branch(keys, kids) => {
                assert_eq!(keys.len() + 1, kids.len());
                let depths: Vec<usize> = kids.iter().enumerate().map(|(i, c)| shape(c, false, if i == 0 { lo } else { keys.get(i - 1) }, keys.get(i).or(hi))).collect();
                assert!(depths.windows(2).all(|w| w[0] == w[1]));
                depths[0] + 1
            }
        }
    }

    proptest! {
        // spec: none (internal: notes/snapshot-reads-design.md). A map and every clone of it
        // behave as `BTreeMap`s written apart: inserts, removes, in-place changes and ranges agree,
        // and a clone kept from before a write still reads as it did.
        #[test]
        fn agrees_with_btreemap(ops in prop::collection::vec((0u8..4, 0u16..400, 0u16..400), 1..1500)) {
            let (mut m, mut b) = (PMap::new(), BTreeMap::new());
            let mut kept: Vec<(PMap<u16, u16>, BTreeMap<u16, u16>)> = Vec::new();
            for (op, k, v) in ops {
                match op {
                    0 => assert_eq!(m.insert(k, v), b.insert(k, v)),
                    1 => assert_eq!(m.remove(&k), b.remove(&k)),
                    2 => {
                        if let Some(x) = m.get_mut(&k) { *x = v; }
                        if let Some(x) = b.get_mut(&k) { *x = v; }
                    }
                    _ => {
                        let (lo, hi) = (k.min(v), k.max(v));
                        assert!(m.range(lo..hi).map(|e| *e.0).eq(b.range(lo..hi).map(|e| *e.0)));
                        assert!(m.range(lo..=hi).rev().map(|e| *e.0).eq(b.range(lo..=hi).rev().map(|e| *e.0)));
                        assert!(m.range((Bound::Excluded(lo), Bound::Included(hi))).map(|e| *e.0).eq(b.range((Bound::Excluded(lo), Bound::Included(hi))).map(|e| *e.0)));
                        assert!(m.range(..hi).map(|e| *e.0).eq(b.range(..hi).map(|e| *e.0)));
                        let mut r = m.range(lo..);
                        let mut s = b.range(lo..);
                        // both ends meeting in the middle
                        loop {
                            let (x, y) = (r.next(), s.next());
                            assert_eq!(x, y);
                            let (x, y) = (r.next_back(), s.next_back());
                            assert_eq!(x, y);
                            if x.is_none() { break; }
                        }
                        kept.push((m.clone(), b.clone()));
                    }
                }
                assert_eq!(m.get(&k), b.get(&k));
            }
            check(&m, &b);
            if let Some(r) = &m.root { shape(r, true, None, None); }
            for (m, b) in &kept {
                check(m, b);
            }
        }
    }

    // spec: none (internal). Removals from a tree three levels deep (so branches borrow and
    // merge, not only leaves), in an order mixing both ends and the middle, keep every node in
    // bounds and the entries those of a `BTreeMap`, while a clone from before reads as it did.
    #[test]
    fn removals_rebalance_branches() {
        let n: u32 = (MAX * MAX * 2) as u32;
        let mut m: PMap<u32, u32> = (0..n).map(|i| (i.wrapping_mul(7919) % n, i)).collect();
        let mut b: BTreeMap<u32, u32> = m.iter().map(|(k, v)| (*k, *v)).collect();
        assert_eq!(shape(m.root.as_deref().unwrap(), true, None, None), 3);
        let old = (m.clone(), b.clone());
        for i in 0..n {
            let k = i.wrapping_mul(104_729) % n;
            assert_eq!(m.remove(&k), b.remove(&k));
            if let Some(r) = m.root.as_deref() {
                shape(r, true, None, None);
            }
            if i % 64 == 0 {
                check(&m, &b);
            }
        }
        assert!(m.is_empty() && m.root.is_none());
        check(&old.0, &old.1);
    }

    // spec: none (internal). A write under a clone copies its path alone: the untouched nodes stay
    // shared, and a write with no clone alive copies nothing.
    #[test]
    fn a_write_copies_its_path_alone() {
        let mut m: PMap<u32, u32> = (0..10_000).map(|i| (i, i)).collect();
        let c = m.clone();
        m.insert(5, 0);
        let (Some(Node::Branch(_, a)), Some(Node::Branch(_, b))) = (m.root.as_deref(), c.root.as_deref()) else { panic!("a branch root") };
        let shared = a.iter().zip(b).filter(|(x, y)| Arc::ptr_eq(x, y)).count();
        assert_eq!(shared, a.len() - 1, "one child copied");
        assert_eq!(c.get(&5), Some(&5));
        drop(c);
        let before = Arc::as_ptr(m.root.as_ref().unwrap());
        m.insert(6, 0);
        assert_eq!(before, Arc::as_ptr(m.root.as_ref().unwrap()), "unshared: written in place");
    }
}
