//! Maps of sets and maps of maps as one persistent ordered map (`imbl`) keyed by `(key, inner
//! key)`: a clone costs a pointer copy, and a write copies one path of the tree however many
//! entries its key has, where a map whose values are sets or maps would copy a whole value
//! (notes/snapshot-reads-design.md, The engine's state). A key with no entry is absent. A key's
//! entries are a run of the map, found by a probe before or after all of them, so a lookup or range
//! by key needs no least or greatest inner key.

use imbl::{OrdMap, OrdSet};
use std::ops::{Bound, RangeBounds};

/// A probe among a flattened map's keys `(key, inner key)`: one entry, or the edge before or
/// after all of one key's.
struct Probe<'a, K, K2> {
    k: &'a K,
    at: At<'a, K2>,
}

enum At<'a, K2> {
    Below,
    Inner(&'a K2),
    Above,
}

impl<K: Ord, K2: Ord> equivalent::Equivalent<(K, K2)> for Probe<'_, K, K2> {
    fn equivalent(&self, e: &(K, K2)) -> bool {
        equivalent::Comparable::compare(self, e).is_eq()
    }
}

impl<K: Ord, K2: Ord> equivalent::Comparable<(K, K2)> for Probe<'_, K, K2> {
    fn compare(&self, e: &(K, K2)) -> std::cmp::Ordering {
        self.k.cmp(&e.0).then(match self.at {
            At::Below => std::cmp::Ordering::Less,
            At::Inner(k2) => k2.cmp(&e.1),
            At::Above => std::cmp::Ordering::Greater,
        })
    }
}

fn below<K, K2>(k: &K) -> Probe<'_, K, K2> {
    Probe { k, at: At::Below }
}

fn above<K, K2>(k: &K) -> Probe<'_, K, K2> {
    Probe { k, at: At::Above }
}

fn inner<'a, K, K2>(k: &'a K, k2: &'a K2) -> Probe<'a, K, K2> {
    Probe { k, at: At::Inner(k2) }
}

/// Two probes bounding a run of entries.
type Bounds<'a, K, K2> = (Bound<Probe<'a, K, K2>>, Bound<Probe<'a, K, K2>>);

/// The probes bounding the entries whose keys are in `r`.
fn key_bounds<'a, K, K2>(r: &'a impl RangeBounds<K>) -> Bounds<'a, K, K2> {
    let lo = match r.start_bound() {
        Bound::Included(k) => Bound::Excluded(below(k)),
        Bound::Excluded(k) => Bound::Excluded(above(k)),
        Bound::Unbounded => Bound::Unbounded,
    };
    let hi = match r.end_bound() {
        Bound::Included(k) => Bound::Excluded(above(k)),
        Bound::Excluded(k) => Bound::Excluded(below(k)),
        Bound::Unbounded => Bound::Unbounded,
    };
    (lo, hi)
}

type Flat<K, K2, V> = OrdMap<(K, K2), V>;
type Entries<'a, K, K2, V> = imbl::ordmap::RangedIter<'a, (K, K2), V, imbl::shared_ptr::DefaultSharedPtr>;

/// The entries of `map` between two probes.
fn entries<'a, K: Ord, K2: Ord, V>(map: &'a Flat<K, K2, V>, lo: Bound<Probe<'_, K, K2>>, hi: Bound<Probe<'_, K, K2>>) -> Entries<'a, K, K2, V> {
    map.range::<_, Probe<'_, K, K2>>((lo, hi))
}

/// One key's entries in a flattened map (`NestMap`, and `SetMap`'s `Members`), each inner key with
/// its value: a run of the flattened map, perhaps empty.
pub struct Inner<'a, K, K2, V> {
    map: &'a Flat<K, K2, V>,
    k: &'a K,
}

impl<K, K2, V> Clone for Inner<'_, K, K2, V> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<K, K2, V> Copy for Inner<'_, K, K2, V> {}

impl<K: Ord, K2: Ord + std::fmt::Debug, V: std::fmt::Debug> std::fmt::Debug for Inner<'_, K, K2, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

/// A key's entries, ascending by inner key (`Inner::iter`).
pub struct InnerIter<'a, K, K2, V>(Entries<'a, K, K2, V>);

impl<'a, K: Ord, K2: Ord, V> Iterator for InnerIter<'a, K, K2, V> {
    type Item = (&'a K2, &'a V);
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|(k, v)| (&k.1, v))
    }
}

impl<K: Ord, K2: Ord, V> DoubleEndedIterator for InnerIter<'_, K, K2, V> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.0.next_back().map(|(k, v)| (&k.1, v))
    }
}

impl<'a, K: Ord, K2: Ord, V> Inner<'a, K, K2, V> {
    pub fn iter(&self) -> InnerIter<'a, K, K2, V> {
        InnerIter(entries(self.map, Bound::Excluded(below(self.k)), Bound::Excluded(above(self.k))))
    }
    pub fn keys(&self) -> impl DoubleEndedIterator<Item = &'a K2> + use<'a, K, K2, V> {
        self.iter().map(|(k2, _)| k2)
    }
    pub fn values(&self) -> impl DoubleEndedIterator<Item = &'a V> + use<'a, K, K2, V> {
        self.iter().map(|(_, v)| v)
    }
    pub fn is_empty(&self) -> bool {
        self.iter().next().is_none()
    }
    /// The count of entries: O(entries).
    pub fn len(&self) -> usize {
        self.iter().count()
    }
    pub fn get(&self, k2: &K2) -> Option<&'a V> {
        self.map.get(&inner(self.k, k2))
    }
    pub fn contains_key(&self, k2: &K2) -> bool {
        self.get(k2).is_some()
    }
    /// The entries with inner keys in `r`, ascending.
    pub fn range<R: RangeBounds<K2>>(&self, r: R) -> InnerIter<'a, K, K2, V> {
        let lo = match r.start_bound() {
            Bound::Included(k2) => Bound::Included(inner(self.k, k2)),
            Bound::Excluded(k2) => Bound::Excluded(inner(self.k, k2)),
            Bound::Unbounded => Bound::Excluded(below(self.k)),
        };
        let hi = match r.end_bound() {
            Bound::Included(k2) => Bound::Included(inner(self.k, k2)),
            Bound::Excluded(k2) => Bound::Excluded(inner(self.k, k2)),
            Bound::Unbounded => Bound::Excluded(above(self.k)),
        };
        InnerIter(entries(self.map, lo, hi))
    }
}

impl<'a, K: Ord, K2: Ord, V> IntoIterator for Inner<'a, K, K2, V> {
    type Item = (&'a K2, &'a V);
    type IntoIter = InnerIter<'a, K, K2, V>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// The entries of `k` in `map`, if any.
fn inner_of<'a, K: Ord, K2: Ord, V>(map: &'a Flat<K, K2, V>, k: &K) -> Option<Inner<'a, K, K2, V>> {
    let (e, _) = entries(map, Bound::Excluded(below(k)), Bound::Excluded(above(k))).next()?;
    Some(Inner { map, k: &e.0 })
}

/// Each key of a run of a flattened map with its entries, ascending: a seek per key.
pub struct Groups<'a, K, K2, V> {
    map: &'a Flat<K, K2, V>,
    /// The first entry of the next key.
    next: Option<&'a K>,
    /// The key of the run's last entry.
    last: Option<&'a K>,
}

impl<'a, K: Ord, K2: Ord, V> Groups<'a, K, K2, V> {
    fn new(map: &'a Flat<K, K2, V>, lo: Bound<Probe<'_, K, K2>>, hi: Bound<Probe<'_, K, K2>>) -> Self {
        let mut run = entries(map, lo, hi);
        let next = run.next().map(|e| &e.0.0);
        let last = run.next_back().map(|e| &e.0.0).or(next);
        Groups { map, next, last }
    }
}

impl<'a, K: Ord, K2: Ord, V> Iterator for Groups<'a, K, K2, V> {
    type Item = (&'a K, Inner<'a, K, K2, V>);
    fn next(&mut self) -> Option<Self::Item> {
        let k = self.next?;
        self.next = match self.last {
            Some(l) if l > k => entries(self.map, Bound::Excluded(above(k)), Bound::Unbounded).next().map(|e| &e.0.0),
            _ => None,
        };
        Some((k, Inner { map: self.map, k }))
    }
}

/// One key's members in a `SetMap`, perhaps none.
pub struct Members<'a, K, T>(Inner<'a, K, T, ()>);

impl<K, T> Clone for Members<'_, K, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<K, T> Copy for Members<'_, K, T> {}

impl<K: Ord, T: Ord + std::fmt::Debug> std::fmt::Debug for Members<'_, K, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

/// A key's members, ascending (`Members::iter`).
pub struct MemberIter<'a, K, T>(InnerIter<'a, K, T, ()>);

impl<'a, K: Ord, T: Ord> Iterator for MemberIter<'a, K, T> {
    type Item = &'a T;
    fn next(&mut self) -> Option<&'a T> {
        self.0.next().map(|(t, _)| t)
    }
}

impl<'a, K: Ord, T: Ord> DoubleEndedIterator for MemberIter<'a, K, T> {
    fn next_back(&mut self) -> Option<&'a T> {
        self.0.next_back().map(|(t, _)| t)
    }
}

impl<'a, K: Ord, T: Ord> Members<'a, K, T> {
    pub fn iter(&self) -> MemberIter<'a, K, T> {
        MemberIter(self.0.iter())
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// The count of members: O(members).
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn contains(&self, t: &T) -> bool {
        self.0.contains_key(t)
    }
    pub fn first(&self) -> Option<&'a T> {
        self.iter().next()
    }
    pub fn last(&self) -> Option<&'a T> {
        self.iter().next_back()
    }
    /// The members in `r`, ascending.
    pub fn range<R: RangeBounds<T>>(&self, r: R) -> MemberIter<'a, K, T> {
        MemberIter(self.0.range(r))
    }
}

impl<'a, K: Ord, T: Ord> IntoIterator for Members<'a, K, T> {
    type Item = &'a T;
    type IntoIter = MemberIter<'a, K, T>;
    fn into_iter(self) -> MemberIter<'a, K, T> {
        self.iter()
    }
}

/// Each key of a run of a `SetMap` with its members.
pub type SetGroups<'a, K, T> = std::iter::Map<Groups<'a, K, T, ()>, fn((&'a K, Inner<'a, K, T, ()>)) -> (&'a K, Members<'a, K, T>)>;

fn set_groups<'a, K: Ord, T: Ord>(g: Groups<'a, K, T, ()>) -> SetGroups<'a, K, T> {
    g.map(|(k, i)| (k, Members(i)))
}

/// A map of sets as one flattened set of `(key, member)`.
#[derive(Clone, PartialEq, Eq)]
pub struct SetMap<K: Ord + Clone, T: Ord + Clone> {
    set: Flat<K, T, ()>,
}

impl<K: Ord + Clone, T: Ord + Clone> Default for SetMap<K, T> {
    fn default() -> Self {
        SetMap { set: OrdMap::new() }
    }
}

impl<K: Ord + Clone + std::fmt::Debug, T: Ord + Clone + std::fmt::Debug> std::fmt::Debug for SetMap<K, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<K: Ord + Clone, T: Ord + Clone> SetMap<K, T> {
    /// Whether `k`'s set holds `t`.
    pub fn contains(&self, k: &K, t: &T) -> bool {
        self.set.contains_key(&inner(k, t))
    }
    /// The members of `k`, if any.
    pub fn get(&self, k: &K) -> Option<Members<'_, K, T>> {
        inner_of(&self.set, k).map(Members)
    }
    /// The members of `k`, none or some.
    pub fn of<'a>(&'a self, k: &'a K) -> Members<'a, K, T> {
        Members(Inner { map: &self.set, k })
    }
    /// Whether `k` has a member.
    pub fn contains_key(&self, k: &K) -> bool {
        inner_of(&self.set, k).is_some()
    }
    /// Adds `t` to `k`'s set; whether it was new.
    pub fn insert(&mut self, k: K, t: T) -> bool {
        self.set.insert((k, t), ()).is_none()
    }
    /// Takes `t` out of `k`'s set; whether it was in.
    pub fn remove(&mut self, k: &K, t: &T) -> bool {
        self.set.remove(&inner(k, t)).is_some()
    }
    /// Adds `t` to `k`'s set or takes it out.
    pub fn mark(&mut self, k: K, t: T, add: bool) -> bool {
        if add { self.insert(k, t) } else { self.remove(&k, &t) }
    }
    /// Takes out every member of `k`; those it had.
    pub fn remove_key(&mut self, k: &K) -> Vec<T> {
        let gone: Vec<T> = self.of(k).iter().cloned().collect();
        for t in &gone {
            self.set.remove(&inner(k, t));
        }
        gone
    }
    /// Each key with its members.
    pub fn iter(&self) -> SetGroups<'_, K, T> {
        set_groups(Groups::new(&self.set, Bound::Unbounded, Bound::Unbounded))
    }
    /// The keys with members.
    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.iter().map(|(k, _)| k)
    }
    /// Each key in `r` with its members.
    pub fn range<R: RangeBounds<K>>(&self, r: R) -> SetGroups<'_, K, T> {
        let (lo, hi) = key_bounds(&r);
        set_groups(Groups::new(&self.set, lo, hi))
    }
    /// Every (key, member), as a map to nothing.
    pub fn entries(&self) -> &OrdMap<(K, T), ()> {
        &self.set
    }
    pub fn is_empty(&self) -> bool {
        self.set.is_empty()
    }
    /// The count of (key, member) entries.
    pub fn len(&self) -> usize {
        self.set.len()
    }
}

/// A map of maps as one flattened map keyed by `(key, inner key)`.
#[derive(Clone, PartialEq, Eq)]
pub struct NestMap<K: Ord + Clone, K2: Ord + Clone, V: Clone> {
    map: Flat<K, K2, V>,
}

impl<K: Ord + Clone, K2: Ord + Clone, V: Clone> Default for NestMap<K, K2, V> {
    fn default() -> Self {
        NestMap { map: OrdMap::new() }
    }
}

impl<K: Ord + Clone + std::fmt::Debug, K2: Ord + Clone + std::fmt::Debug, V: Clone + std::fmt::Debug> std::fmt::Debug for NestMap<K, K2, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.map.fmt(f)
    }
}

impl<K: Ord + Clone, K2: Ord + Clone, V: Clone> NestMap<K, K2, V> {
    /// The entries of `k`, if any.
    pub fn get(&self, k: &K) -> Option<Inner<'_, K, K2, V>> {
        inner_of(&self.map, k)
    }
    /// The entries of `k`, none or some.
    pub fn of<'a>(&'a self, k: &'a K) -> Inner<'a, K, K2, V> {
        Inner { map: &self.map, k }
    }
    /// The value of `(k, k2)`.
    pub fn get2(&self, k: &K, k2: &K2) -> Option<&V> {
        self.map.get(&inner(k, k2))
    }
    /// The value of `(k, k2)` to change in place.
    pub fn get_mut(&mut self, k: &K, k2: &K2) -> Option<&mut V> {
        self.map.get_mut(&inner(k, k2))
    }
    /// Whether `k` has an entry.
    pub fn contains_key(&self, k: &K) -> bool {
        inner_of(&self.map, k).is_some()
    }
    pub fn insert(&mut self, k: K, k2: K2, v: V) -> Option<V> {
        self.map.insert((k, k2), v)
    }
    pub fn remove(&mut self, k: &K, k2: &K2) -> Option<V> {
        self.map.remove(&inner(k, k2))
    }
    /// Takes out every entry of `k`; whether it had one.
    pub fn remove_key(&mut self, k: &K) -> bool {
        let gone: Vec<K2> = self.of(k).keys().cloned().collect();
        for k2 in &gone {
            self.map.remove(&inner(k, k2));
        }
        !gone.is_empty()
    }
    /// Each key with its entries.
    pub fn iter(&self) -> Groups<'_, K, K2, V> {
        Groups::new(&self.map, Bound::Unbounded, Bound::Unbounded)
    }
    /// Each key in `r` with its entries.
    pub fn range<R: RangeBounds<K>>(&self, r: R) -> Groups<'_, K, K2, V> {
        let (lo, hi) = key_bounds(&r);
        Groups::new(&self.map, lo, hi)
    }
    /// Every entry by `(key, inner key)`.
    pub fn entries(&self) -> &OrdMap<(K, K2), V> {
        &self.map
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// An ordered set and map whose clone is a pointer copy (`imbl`), for state kept beside its past
/// versions.
pub type Set<T> = OrdSet<T>;
pub type Map<K, V> = OrdMap<K, V>;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    // spec: none (internal: notes/snapshot-reads-design.md, The engine's state). A flattened set
    // map and nested map read as a `BTreeMap` of sets and of maps written alike: per key (`get`,
    // `of`, `contains`, a member range), by key range and whole, with keys past one node's worth
    // of entries so runs cross nodes.
    #[test]
    fn flattened_maps_read_as_maps_of_sets() {
        use std::ops::Bound::{Excluded, Included, Unbounded};
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n) as u8
        };
        let mut s: SetMap<u8, u8> = SetMap::default();
        let mut n: NestMap<u8, u8, u8> = NestMap::default();
        let mut rs: BTreeMap<u8, BTreeSet<u8>> = BTreeMap::new();
        let mut rn: BTreeMap<u8, BTreeMap<u8, u8>> = BTreeMap::new();
        let bound = |b: u8, k: u8| match b {
            0 => Unbounded,
            1 => Included(k),
            _ => Excluded(k),
        };
        let empty = |lo: Bound<u8>, hi: Bound<u8>| matches!((lo, hi), (Included(a) | Excluded(a), Included(b) | Excluded(b)) if a > b || (a == b && (matches!(lo, Excluded(_)) || matches!(hi, Excluded(_)))));
        for _ in 0..3000 {
            let (k, t, v) = (next(12), next(40), next(255));
            if next(3) == 0 {
                let had = rs.get_mut(&k).is_some_and(|x| x.remove(&t));
                rs.retain(|_, x| !x.is_empty());
                assert_eq!(s.remove(&k, &t), had);
                let old = rn.get_mut(&k).and_then(|x| x.remove(&t));
                rn.retain(|_, x| !x.is_empty());
                assert_eq!(n.remove(&k, &t), old);
            } else {
                assert_eq!(s.insert(k, t), rs.entry(k).or_default().insert(t));
                assert_eq!(n.insert(k, t, v), rn.entry(k).or_default().insert(t, v));
            }
            let k = next(13);
            let want: Vec<u8> = rs.get(&k).into_iter().flatten().copied().collect();
            assert_eq!(s.get(&k).map(|m| m.iter().copied().collect::<Vec<_>>()), rs.contains_key(&k).then(|| want.clone()));
            assert_eq!(s.of(&k).iter().rev().copied().collect::<Vec<_>>(), want.iter().rev().copied().collect::<Vec<_>>());
            assert_eq!(s.contains(&k, &t), want.contains(&t));
            let (lo, hi) = (bound(next(3), next(40)), bound(next(3), next(40)));
            if !empty(lo, hi) {
                let got: Vec<u8> = s.of(&k).range((lo, hi)).copied().collect();
                assert_eq!(got, rs.get(&k).map(|x| x.range((lo, hi)).copied().collect::<Vec<_>>()).unwrap_or_default());
                let got: Vec<(u8, u8)> = n.get(&k).map(|m| m.range((lo, hi)).map(|(a, b)| (*a, *b)).collect()).unwrap_or_default();
                assert_eq!(got, rn.get(&k).map(|x| x.range((lo, hi)).map(|(a, b)| (*a, *b)).collect::<Vec<_>>()).unwrap_or_default());
            }
            let (lo, hi) = (bound(next(3), next(13)), bound(next(3), next(13)));
            if !empty(lo, hi) {
                let got: Vec<(u8, Vec<u8>)> = s.range((lo, hi)).map(|(k, m)| (*k, m.iter().copied().collect())).collect();
                assert_eq!(got, rs.range((lo, hi)).map(|(k, x)| (*k, x.iter().copied().collect())).collect::<Vec<_>>());
                let got: Vec<(u8, Vec<(u8, u8)>)> = n.range((lo, hi)).map(|(k, m)| (*k, m.iter().map(|(a, b)| (*a, *b)).collect())).collect();
                assert_eq!(got, rn.range((lo, hi)).map(|(k, x)| (*k, x.iter().map(|(a, b)| (*a, *b)).collect())).collect::<Vec<_>>());
            }
        }
        assert_eq!(s.keys().copied().collect::<Vec<_>>(), rs.keys().copied().collect::<Vec<_>>());
        assert_eq!(n.iter().map(|(k, m)| (*k, m.len())).collect::<Vec<_>>(), rn.iter().map(|(k, m)| (*k, m.len())).collect::<Vec<_>>());
        assert!(s.len() > 2 * 16, "runs cross nodes");
    }
}
