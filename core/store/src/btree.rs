//! Tables: ordered byte maps as B+trees whose pages are units (notes/local-store.md,
//! Implementation). Pages split and merge by encoded size; interior entries carry the child's
//! first key exactly and its entry count (rank and position queries). Values above a quarter
//! page live in their own unit. A root keeps its slot for the table's life.
//!
//! `shred` on an operation applies to every unit it writes or deletes: the removed or replaced
//! bytes, and every copy of a removed key in the interior path, become unrecoverable at commit.
//! A page whose entries move to another slot (split, merge, root move or collapse) is always
//! rewritten or deleted shredded: otherwise its old versions would keep copies that a later
//! shred of the entry, now living in another slot, could not reach.

use crate::codec::{R, W};
use crate::{Error, KeyValue};
use std::sync::Arc;

pub(crate) trait Units {
    fn read(&mut self, slot: u64) -> Result<Option<Vec<u8>>, Error>;
    fn write(&mut self, slot: u64, data: Vec<u8>, shred: bool) -> Result<(), Error>;
    /// The table page unit `slot` holds: decoded once per write of the unit and kept beside its
    /// bytes, so a lookup decodes no page it has seen.
    fn page(&mut self, slot: u64) -> Result<Arc<Page>, Error>;
    /// The page of unit `slot` to change. Every operation writes back (`put_page`) or deletes
    /// each page it takes: until then the unit may read as gone (a transaction's own page).
    fn take_page(&mut self, slot: u64) -> Result<Page, Error> {
        Ok(Arc::unwrap_or_clone(self.page(slot)?))
    }
    /// Writes `page` as unit `slot`.
    fn put_page(&mut self, slot: u64, page: Page, shred: bool) -> Result<(), Error>;
    fn delete(&mut self, slot: u64, shred: bool);
    fn alloc(&mut self) -> Result<u64, Error>;
    fn page_max(&self) -> usize;
}

/// Entry bytes, shared: a transaction's copy of a page the pager caches copies pointers.
type Bytes = Arc<[u8]>;

#[derive(Clone)]
pub(crate) enum Val {
    Inline(Bytes),
    Overflow { slot: u64, len: u64 },
}

#[derive(Clone)]
pub(crate) struct LeafE {
    key: Bytes,
    val: Val,
}

#[derive(Clone)]
pub(crate) struct InnerE {
    key: Bytes,
    child: u64,
    count: u64,
}

/// A table page: a unit's bytes decoded (`Units::page`).
#[derive(Clone)]
pub(crate) enum Page {
    Leaf(Vec<LeafE>),
    Inner(Vec<InnerE>),
}

const HEADER: usize = 5;

fn leaf_size(e: &LeafE) -> usize {
    4 + e.key.len()
        + 1
        + match &e.val {
            Val::Inline(v) => 4 + v.len(),
            Val::Overflow { .. } => 16,
        }
}
fn inner_size(e: &InnerE) -> usize {
    4 + e.key.len() + 16
}

impl Page {
    pub(crate) fn size(&self) -> usize {
        HEADER
            + match self {
                Page::Leaf(es) => es.iter().map(leaf_size).sum::<usize>(),
                Page::Inner(es) => es.iter().map(inner_size).sum::<usize>(),
            }
    }
    fn count(&self) -> u64 {
        match self {
            Page::Leaf(es) => es.len() as u64,
            Page::Inner(es) => es.iter().fold(0u64, |a, e| a.saturating_add(e.count)),
        }
    }
    fn first_key(&self) -> Bytes {
        match self {
            Page::Leaf(es) => es.first().map(|e| e.key.clone()),
            Page::Inner(es) => es.first().map(|e| e.key.clone()),
        }
        .unwrap_or_else(|| Arc::from([]))
    }
    fn len(&self) -> usize {
        match self {
            Page::Leaf(es) => es.len(),
            Page::Inner(es) => es.len(),
        }
    }
    fn is_empty(&self) -> bool {
        match self {
            Page::Leaf(es) => es.is_empty(),
            Page::Inner(es) => es.is_empty(),
        }
    }
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut w = W(Vec::with_capacity(self.size()));
        match self {
            Page::Leaf(es) => {
                w.u8(0).u32(es.len() as u32);
                for e in es {
                    w.bytes(&e.key);
                    match &e.val {
                        Val::Inline(v) => w.u8(0).bytes(v),
                        Val::Overflow { slot, len } => w.u8(1).u64(*slot).u64(*len),
                    };
                }
            }
            Page::Inner(es) => {
                w.u8(1).u32(es.len() as u32);
                for e in es {
                    w.bytes(&e.key).u64(e.child).u64(e.count);
                }
            }
        }
        debug_assert_eq!(w.0.len(), self.size());
        w.take()
    }
    pub(crate) fn decode(b: &[u8]) -> Result<Page, Error> {
        let mut r = R::new(b);
        let kind = r.u8()?;
        let n = r.u32()?;
        let page = match kind {
            0 => {
                let mut es = Vec::new();
                for _ in 0..n {
                    let key = r.bytes()?.into();
                    let val = match r.u8()? {
                        0 => Val::Inline(r.bytes()?.into()),
                        1 => Val::Overflow { slot: r.u64()?, len: r.u64()? },
                        _ => return Err(Error::Corrupt("table page")),
                    };
                    es.push(LeafE { key, val });
                }
                Page::Leaf(es)
            }
            1 => {
                let mut es = Vec::new();
                for _ in 0..n {
                    es.push(InnerE { key: r.bytes()?.into(), child: r.u64()?, count: r.u64()? });
                }
                Page::Inner(es)
            }
            _ => return Err(Error::Corrupt("table page")),
        };
        r.end()?;
        Ok(page)
    }
}


/// A leaf entry's value as a page holds it: inline, or the slot of the unit holding it.
pub(crate) type LeafValue = Result<Vec<u8>, u64>;

/// A leaf page's entries, if `plain` decodes as one. Forensic tests only.
pub(crate) fn forensic_leaf(plain: &[u8]) -> Vec<(Vec<u8>, LeafValue)> {
    match Page::decode(plain) {
        Ok(Page::Leaf(es)) => es
            .into_iter()
            .map(|e| {
                let v = match e.val {
                    Val::Inline(v) => Ok(v.to_vec()),
                    Val::Overflow { slot, .. } => Err(slot),
                };
                (e.key.to_vec(), v)
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn resolve(u: &mut dyn Units, v: &Val) -> Result<Vec<u8>, Error> {
    match v {
        Val::Inline(b) => Ok(b.to_vec()),
        Val::Overflow { slot, .. } => u.read(*slot)?.ok_or(Error::Corrupt("overflow value missing")),
    }
}

fn free_val(u: &mut dyn Units, v: &Val, shred: bool) {
    if let Val::Overflow { slot, .. } = v {
        u.delete(*slot, shred);
    }
}

/// Index of the child whose key range holds `key`.
fn child_index(es: &[InnerE], key: &[u8]) -> usize {
    es.partition_point(|e| &e.key[..] <= key).saturating_sub(1)
}

/// Splits entries in two at the byte midpoint (both halves non-empty when `es.len() >= 2`).
fn halves<T>(mut es: Vec<T>, size: impl Fn(&T) -> usize) -> (Vec<T>, Vec<T>) {
    let total: usize = es.iter().map(&size).sum();
    let mut acc = 0;
    let mut at = es.len().saturating_sub(1);
    for (i, e) in es.iter().enumerate() {
        acc += size(e);
        if acc * 2 >= total {
            at = i + 1;
            break;
        }
    }
    let at = at.clamp(1, es.len().saturating_sub(1).max(1));
    let right = es.split_off(at.min(es.len()));
    (es, right)
}

fn split(p: Page) -> (Page, Page) {
    match p {
        Page::Leaf(es) => {
            let (a, b) = halves(es, leaf_size);
            (Page::Leaf(a), Page::Leaf(b))
        }
        Page::Inner(es) => {
            let (a, b) = halves(es, inner_size);
            (Page::Inner(a), Page::Inner(b))
        }
    }
}

fn entry(p: &Page, slot: u64) -> InnerE {
    InnerE { key: p.first_key(), child: slot, count: p.count() }
}

/// An empty table's root page.
pub(crate) fn empty_page() -> Vec<u8> {
    Page::Leaf(Vec::new()).encode()
}

/// Creates an empty table; returns its root slot.
pub(crate) fn create(u: &mut dyn Units) -> Result<u64, Error> {
    let slot = u.alloc()?;
    u.put_page(slot, Page::Leaf(Vec::new()), false)?;
    Ok(slot)
}

fn check_key(u: &dyn Units, key: &[u8]) -> Result<(), Error> {
    if key.len() > u.page_max() / 4 { Err(Error::Misuse("table key too long")) } else { Ok(()) }
}

pub(crate) fn get(u: &mut dyn Units, root: u64, key: &[u8]) -> Result<Option<Vec<u8>>, Error> {
    find(u, root, key)?.map(|v| resolve(u, &v)).transpose()
}

fn find(u: &mut dyn Units, root: u64, key: &[u8]) -> Result<Option<Val>, Error> {
    let mut slot = root;
    loop {
        match &*u.page(slot)? {
            Page::Inner(es) => slot = es.get(child_index(es, key)).ok_or(Error::Corrupt("empty interior page"))?.child,
            Page::Leaf(es) => {
                return Ok(match es.binary_search_by(|e| e.key[..].cmp(key)) {
                    Ok(i) => es.get(i).map(|e| e.val.clone()),
                    Err(_) => None,
                });
            }
        }
    }
}

/// Inserts or replaces; true if the key was new. A large value replacing a large value keeps
/// its unit, and a large value replaced by a small one goes shredded, so a later shred of the
/// key reaches every earlier version of its value, as for values inline in their page.
pub(crate) fn put(u: &mut dyn Units, root: u64, key: &[u8], val: Vec<u8>, shred: bool) -> Result<bool, Error> {
    check_key(u, key)?;
    let val = if val.len() > u.page_max() / 4 {
        let slot = match find(u, root, key)? {
            Some(Val::Overflow { slot, .. }) => slot,
            _ => u.alloc()?,
        };
        let len = val.len() as u64;
        u.write(slot, val, shred)?;
        Val::Overflow { slot, len }
    } else {
        Val::Inline(val.into())
    };
    let (added, pieces) = insert(u, root, key, val, shred)?;
    grow(u, root, pieces, shred)?;
    Ok(added)
}

/// Puts a root split into `pieces` (the first at `root`) under new levels until one page holds
/// them, keeping the root's slot: each level moves the root's page out.
fn grow(u: &mut dyn Units, root: u64, mut pieces: Vec<InnerE>, shred: bool) -> Result<(), Error> {
    while pieces.len() > 1 {
        let first = u.take_page(root)?;
        let moved = u.alloc()?;
        u.put_page(moved, first, shred)?;
        if let Some(e) = pieces.first_mut() {
            e.child = moved;
        }
        pieces = fit(u, root, Page::Inner(pieces), true)?;
    }
    Ok(())
}

/// Returns whether the key was new and this node's entries after the op (itself, then new
/// right siblings). A page is rewritten only when its content changes: an interior page whose
/// child kept its first key and count (a value replaced in place) stays as it is.
fn insert(u: &mut dyn Units, slot: u64, key: &[u8], val: Val, shred: bool) -> Result<(bool, Vec<InnerE>), Error> {
    let current = u.page(slot)?;
    if let Page::Inner(es) = &*current {
        let i = child_index(es, key);
        let old = es.get(i).ok_or(Error::Corrupt("empty interior page"))?.clone();
        let (added, pieces) = insert(u, old.child, key, val, shred)?;
        if let [e] = pieces.as_slice()
            && e.child == old.child
            && e.count == old.count
            && e.key == old.key
        {
            return Ok((added, vec![entry(&current, slot)]));
        }
        drop(current);
        let mut page = u.take_page(slot)?;
        if let Page::Inner(es) = &mut page {
            es.splice(i..=i, pieces);
        }
        return fit(u, slot, page, shred).map(|es| (added, es));
    }
    drop(current);
    let mut page = u.take_page(slot)?;
    let Page::Leaf(es) = &mut page else { return Err(Error::Corrupt("table page changed kind")) };
    let added = match es.binary_search_by(|e| e.key[..].cmp(key)) {
        Ok(i) => {
            if let Some(e) = es.get_mut(i) {
                let old = std::mem::replace(&mut e.val, val);
                if let (Val::Overflow { slot: a, .. }, Val::Overflow { slot: b, .. }) = (&old, &e.val) {
                    if a != b {
                        free_val(u, &old, shred);
                    }
                } else {
                    free_val(u, &old, true);
                }
            }
            false
        }
        Err(i) => {
            es.insert(i, LeafE { key: key.into(), val });
            true
        }
    };
    fit(u, slot, page, shred).map(|es| (added, es))
}

/// Writes changed page `page` back as unit `slot`, split if it outgrew a page; its entries
/// (itself, then new right siblings).
fn fit(u: &mut dyn Units, slot: u64, page: Page, shred: bool) -> Result<Vec<InnerE>, Error> {
    let mut ps = pieces(u.page_max(), page).into_iter();
    let Some(first) = ps.next() else { return Err(Error::Corrupt("table page split to nothing")) };
    let mut es = vec![entry(&first, slot)];
    if ps.len() == 0 {
        u.put_page(slot, first, shred)?;
        return Ok(es);
    }
    u.put_page(slot, first, true)?;
    for p in ps {
        let right = u.alloc()?;
        es.push(entry(&p, right));
        u.put_page(right, p, shred)?;
    }
    Ok(es)
}

/// `page` as pages within `max`, halved until each fits: a page can outgrow its budget by more
/// than one half holds (a large entry landing beside many small ones). Each entry fits alone
/// (keys and inline values at most a quarter page).
fn pieces(max: usize, page: Page) -> Vec<Page> {
    if page.size() <= max || page.len() < 2 {
        return vec![page];
    }
    let (a, b) = split(page);
    let mut out = pieces(max, a);
    out.extend(pieces(max, b));
    out
}

/// Removes `key`; true if it was present.
pub(crate) fn remove(u: &mut dyn Units, root: u64, key: &[u8], shred: bool) -> Result<bool, Error> {
    match del(u, root, key, shred)? {
        None => return Ok(false),
        Some(p) if p.empty => u.put_page(root, Page::Leaf(Vec::new()), shred)?,
        Some(p) => grow(u, root, p.entries, shred)?,
    }
    // Collapse a root with one child into the root's slot.
    loop {
        let child = match &*u.page(root)? {
            Page::Inner(es) if es.len() == 1 => es.first().map(|e| e.child).ok_or(Error::Corrupt("empty interior page"))?,
            _ => return Ok(true),
        };
        let page = u.take_page(child)?;
        u.put_page(root, page, true)?;
        u.delete(child, true);
    }
}

/// A node's page after a removal below it: whether it is empty, its size, its entries (more
/// than one if a longer first key below outgrew it).
struct After {
    empty: bool,
    size: usize,
    entries: Vec<InnerE>,
}

/// Removes `key` below `slot`; `None` if absent, else the node's page after the op (already
/// saved, split if it outgrew a page, unless empty). A page is taken only once the key is found below it: every page taken
/// is written back or deleted (`Units::take_page`).
fn del(u: &mut dyn Units, slot: u64, key: &[u8], shred: bool) -> Result<Option<After>, Error> {
    // the leaf entry's index, or the child's and what removing below it left
    let found = match &*u.page(slot)? {
        Page::Leaf(es) => match es.binary_search_by(|e| e.key[..].cmp(key)) {
            Ok(i) => Ok(i),
            Err(_) => return Ok(None),
        },
        Page::Inner(es) => {
            let i = child_index(es, key);
            Err((i, es.get(i).ok_or(Error::Corrupt("empty interior page"))?.child))
        }
    };
    let below = match found {
        Ok(_) => None,
        Err((_, child_slot)) => match del(u, child_slot, key, shred)? {
            Some(child) => Some(child),
            None => return Ok(None),
        },
    };
    let mut page = u.take_page(slot)?;
    match (&mut page, found, below) {
        (Page::Leaf(es), Ok(i), None) => {
            let e = es.remove(i);
            free_val(u, &e.val, shred);
        }
        (Page::Inner(es), Err((i, child_slot)), Some(child)) => {
            if child.empty {
                es.remove(i);
                u.delete(child_slot, shred);
            } else {
                let whole = child.entries.len() == 1;
                es.splice(i..=i, child.entries);
                if whole && child.size < u.page_max() / 4 && es.len() > 1 {
                    let (l, r) = if i + 1 < es.len() { (i, i + 1) } else { (i - 1, i) };
                    rebalance(u, es, l, r, shred)?;
                }
            }
        }
        _ => return Err(Error::Corrupt("table page changed under a removal")),
    }
    if page.is_empty() {
        return Ok(Some(After { empty: true, size: 0, entries: Vec::new() }));
    }
    let size = page.size();
    Ok(Some(After { empty: false, size, entries: fit(u, slot, page, shred)? }))
}

/// Merges siblings `l` and `l + 1` or, if too big for one page, splits them evenly.
fn rebalance(u: &mut dyn Units, es: &mut Vec<InnerE>, l: usize, r: usize, shred: bool) -> Result<(), Error> {
    let (ls, rs) = match (es.get(l), es.get(r)) {
        (Some(a), Some(b)) => (a.child, b.child),
        _ => return Err(Error::Corrupt("rebalance")),
    };
    let merged = match (u.take_page(ls)?, u.take_page(rs)?) {
        (Page::Leaf(mut a), Page::Leaf(b)) => {
            a.extend(b);
            Page::Leaf(a)
        }
        (Page::Inner(mut a), Page::Inner(b)) => {
            a.extend(b);
            Page::Inner(a)
        }
        _ => return Err(Error::Corrupt("uneven table")),
    };
    let ps = pieces(u.page_max(), merged);
    // merged: the left page keeps its entries and gains the right's, deleted
    let merged = ps.len() == 1;
    if merged {
        u.delete(rs, true);
    }
    let mut new = Vec::with_capacity(ps.len());
    for (i, p) in ps.into_iter().enumerate() {
        let slot = match i {
            0 => ls,
            1 => rs,
            _ => u.alloc()?,
        };
        new.push(entry(&p, slot));
        u.put_page(slot, p, shred || !merged)?;
    }
    es.splice(l..=r, new);
    Ok(())
}

/// Up to `limit` entries with `start <= key` and `key < end` (`None`: unbounded), ascending or
/// (`rev`) descending.
pub(crate) fn range(u: &mut dyn Units, root: u64, start: &[u8], end: Option<&[u8]>, limit: usize, rev: bool) -> Result<Vec<KeyValue>, Error> {
    let mut out = Vec::new();
    collect(u, root, start, end, limit, rev, true, &mut out)?;
    Ok(out)
}

/// `range`'s keys alone, ascending, each with an empty value: no value is read or copied.
pub(crate) fn keys(u: &mut dyn Units, root: u64, start: &[u8], end: Option<&[u8]>, limit: usize) -> Result<Vec<KeyValue>, Error> {
    let mut out = Vec::new();
    collect(u, root, start, end, limit, false, false, &mut out)?;
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn collect(u: &mut dyn Units, slot: u64, start: &[u8], end: Option<&[u8]>, limit: usize, rev: bool, values: bool, out: &mut Vec<KeyValue>) -> Result<(), Error> {
    // the entries (a leaf's) or children (an inner page's, each holding its first key) in range
    fn within<'a, T>(es: &'a [T], key: impl Fn(&T) -> &[u8], lo: usize, end: Option<&[u8]>, rev: bool) -> impl Iterator<Item = &'a T> {
        let hi = end.map_or(es.len(), |end| es.partition_point(|e| key(e) < end)).max(lo);
        let es = es.get(lo..hi).unwrap_or_default();
        let n = es.len();
        (0..n).filter_map(move |i| es.get(if rev { n - 1 - i } else { i }))
    }
    match &*u.page(slot)? {
        Page::Leaf(es) => {
            for e in within(es, |e| &e.key[..], es.partition_point(|e| &e.key[..] < start), end, rev) {
                if out.len() >= limit {
                    break;
                }
                out.push((e.key.to_vec(), if values { resolve(u, &e.val)? } else { Vec::new() }));
            }
        }
        Page::Inner(es) => {
            for e in within(es, |e| &e.key[..], child_index(es, start), end, rev) {
                if out.len() >= limit {
                    break;
                }
                collect(u, e.child, start, end, limit, rev, values, out)?;
            }
        }
    }
    Ok(())
}

/// Entries in the table.
pub(crate) fn len(u: &mut dyn Units, root: u64) -> Result<u64, Error> {
    Ok(u.page(root)?.count())
}

/// Number of keys below `key`.
pub(crate) fn rank(u: &mut dyn Units, root: u64, key: &[u8]) -> Result<u64, Error> {
    let mut slot = root;
    let mut acc = 0u64;
    loop {
        match &*u.page(slot)? {
            Page::Leaf(es) => return Ok(acc.saturating_add(es.partition_point(|e| &e.key[..] < key) as u64)),
            Page::Inner(es) => {
                let i = child_index(es, key);
                acc = es.iter().take(i).fold(acc, |a, e| a.saturating_add(e.count));
                slot = es.get(i).ok_or(Error::Corrupt("empty interior page"))?.child;
            }
        }
    }
}

/// The entry at position `i` (0-based) in key order.
pub(crate) fn nth(u: &mut dyn Units, root: u64, mut i: u64) -> Result<Option<KeyValue>, Error> {
    let mut slot = root;
    loop {
        match &*u.page(slot)? {
            Page::Leaf(es) => {
                let Some(e) = usize::try_from(i).ok().and_then(|i| es.get(i)) else { return Ok(None) };
                return Ok(Some((e.key.to_vec(), resolve(u, &e.val)?)));
            }
            Page::Inner(es) => {
                let mut next = None;
                for e in es {
                    if i < e.count {
                        next = Some(e.child);
                        break;
                    }
                    i -= e.count;
                }
                let Some(n) = next else { return Ok(None) };
                slot = n;
            }
        }
    }
}

/// Deletes every unit of the table, its root included.
pub(crate) fn drop_all(u: &mut dyn Units, root: u64, shred: bool) -> Result<(), Error> {
    match &*u.page(root)? {
        Page::Leaf(es) => es.iter().for_each(|e| free_val(u, &e.val, shred)),
        Page::Inner(es) => {
            for e in es {
                drop_all(u, e.child, shred)?;
            }
        }
    }
    u.delete(root, shred);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::{BTreeMap, HashMap};

    /// Units in a map, for testing the tree alone.
    #[derive(Default)]
    struct Mem {
        units: HashMap<u64, Vec<u8>>,
        next: u64,
        max: usize,
        shredded: Vec<u64>,
    }

    impl Units for Mem {
        fn read(&mut self, slot: u64) -> Result<Option<Vec<u8>>, Error> {
            Ok(self.units.get(&slot).cloned())
        }
        fn write(&mut self, slot: u64, data: Vec<u8>, shred: bool) -> Result<(), Error> {
            if shred {
                self.shredded.push(slot);
            }
            self.units.insert(slot, data);
            Ok(())
        }
        fn delete(&mut self, slot: u64, shred: bool) {
            if shred {
                self.shredded.push(slot);
            }
            self.units.remove(&slot);
        }
        fn page(&mut self, slot: u64) -> Result<Arc<Page>, Error> {
            Page::decode(self.units.get(&slot).ok_or(Error::Corrupt("table page missing"))?).map(Arc::new)
        }
        fn put_page(&mut self, slot: u64, page: Page, shred: bool) -> Result<(), Error> {
            assert!(page.size() <= self.max, "page {} > {}", page.size(), self.max);
            self.write(slot, page.encode(), shred)
        }
        fn alloc(&mut self) -> Result<u64, Error> {
            self.next += 1;
            Ok(self.next)
        }
        fn page_max(&self) -> usize {
            self.max
        }
    }

    fn check(u: &mut Mem, root: u64, model: &BTreeMap<Vec<u8>, Vec<u8>>) {
        let all = range(u, root, b"", None, usize::MAX, false).unwrap();
        let want: Vec<_> = model.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        assert_eq!(all, want);
        assert_eq!(len(u, root).unwrap(), model.len() as u64);
        // Every page within budget; no orphan units.
        let mut reachable = 0;
        let mut stack = vec![root];
        while let Some(s) = stack.pop() {
            reachable += 1;
            let p = u.page(s).unwrap();
            assert!(p.size() <= u.max, "page {} > {}", p.size(), u.max);
            match &*p {
                Page::Inner(es) => {
                    for e in es {
                        assert_eq!(u.page(e.child).unwrap().first_key(), e.key, "separator is the child's first key");
                        assert_eq!(u.page(e.child).unwrap().count(), e.count);
                        stack.push(e.child);
                    }
                }
                Page::Leaf(es) => reachable += es.iter().filter(|e| matches!(e.val, Val::Overflow { .. })).count(),
            }
        }
        assert_eq!(reachable, u.units.len(), "orphan units");
    }

    proptest! {
        // spec/crdt.md §8: large states page; notes/local-store.md, Units: pages plus an index
        // match a map model, keys of every length up to the bound (a quarter page).
        #[test]
        fn matches_model(ops in proptest::collection::vec((any::<bool>(), 0u16..300, 0usize..80), 1..400)) {
            let mut u = Mem { max: 256, ..Mem::default() };
            let root = create(&mut u).unwrap();
            let mut model = BTreeMap::new();
            for (ins, k, vlen) in ops {
                let mut key = format!("key{k:05}").into_bytes();
                key.resize(8 + usize::from(k) * 37 % 57, b'.');
                if ins {
                    let v = vec![k as u8; vlen];
                    assert_eq!(put(&mut u, root, &key, v.clone(), false).unwrap(), model.insert(key, v).is_none());
                } else {
                    assert_eq!(remove(&mut u, root, &key, false).unwrap(), model.remove(&key).is_some());
                }
            }
            check(&mut u, root, &model);
            for (i, (k, _)) in model.iter().enumerate() {
                prop_assert_eq!(rank(&mut u, root, k).unwrap(), i as u64);
                prop_assert_eq!(nth(&mut u, root, i as u64).unwrap().map(|e| e.0), Some(k.clone()));
                prop_assert_eq!(get(&mut u, root, k).unwrap(), model.get(k).cloned());
            }
            prop_assert_eq!(nth(&mut u, root, model.len() as u64).unwrap(), None);
            let mid = b"key00150".as_slice();
            let want: Vec<_> = model.range(mid.to_vec()..b"key00200".to_vec()).take(7).map(|(k, v)| (k.clone(), v.clone())).collect();
            prop_assert_eq!(range(&mut u, root, mid, Some(b"key00200"), 7, false).unwrap(), want);
            drop_all(&mut u, root, false).unwrap();
            prop_assert!(u.units.is_empty());
        }
    }

    // spec/crdt.md §8: large states page; notes/local-store.md, Units: a million-key map write rewrites one page plus its index path.
    #[test]
    fn edit_touches_path_only() {
        let mut u = Mem { max: 1024, ..Mem::default() };
        let root = create(&mut u).unwrap();
        let mut model = BTreeMap::new();
        for k in 0..5000u32 {
            put(&mut u, root, &k.to_be_bytes(), vec![1; 20], false).unwrap();
            model.insert(k.to_be_bytes().to_vec(), vec![1; 20]);
        }
        check(&mut u, root, &model);
        let before = u.units.clone();
        u.shredded.clear();
        remove(&mut u, root, &1234u32.to_be_bytes(), true).unwrap();
        let changed = u.units.iter().filter(|(s, v)| before.get(s) != Some(v)).count();
        let mut depth = 0;
        let mut s = root;
        while let Page::Inner(es) = &*u.page(s).unwrap() {
            depth += 1;
            s = es[0].child;
        }
        assert!(changed <= depth + 2, "changed {changed} pages at depth {depth}");
        assert!(!u.shredded.is_empty() && u.shredded.len() <= 2 * (depth + 2));
    }

    // spec/history.md §8 Dropping a body: a removed key leaves no copy in the interior path.
    #[test]
    fn removed_key_leaves_no_separator() {
        let mut u = Mem { max: 256, ..Mem::default() };
        let root = create(&mut u).unwrap();
        for k in 0..200u32 {
            put(&mut u, root, format!("k{k:04}").as_bytes(), vec![0; 10], false).unwrap();
        }
        for k in (0..200u32).step_by(3) {
            let key = format!("k{k:04}");
            remove(&mut u, root, key.as_bytes(), true).unwrap();
            assert!(u.units.values().all(|p| !p.windows(key.len()).any(|w| w == key.as_bytes())), "{key}");
        }
    }

    // spec/crdt.md §8: large states page; notes/local-store.md, Units: a table emptied and refilled stays consistent.
    #[test]
    fn empty_and_refill() {
        let mut u = Mem { max: 256, ..Mem::default() };
        let root = create(&mut u).unwrap();
        for round in 0..3 {
            let mut model = BTreeMap::new();
            for k in 0..100u32 {
                put(&mut u, root, &k.to_be_bytes(), vec![round; 9], false).unwrap();
                model.insert(k.to_be_bytes().to_vec(), vec![round; 9]);
            }
            check(&mut u, root, &model);
            for k in 0..100u32 {
                assert!(remove(&mut u, root, &k.to_be_bytes(), round == 1).unwrap());
            }
            check(&mut u, root, &BTreeMap::new());
        }
    }

    // spec/crdt.md §8: large states page; notes/local-store.md, Tables: every page within `page_max`, even when a large entry lands
    // beside many small ones (one halving leaves the large one's half over budget).
    #[test]
    fn a_large_entry_beside_small_ones_splits_within_budget() {
        let mut u = Mem { max: 256, ..Mem::default() };
        let root = create(&mut u).unwrap();
        let mut model = BTreeMap::new();
        // 14 entries of 10 B, then one of 137 B sorting after the 13th
        for k in (0..13u8).chain([200]) {
            put(&mut u, root, &[k], vec![], false).unwrap();
            model.insert(vec![k], vec![]);
        }
        let big = vec![100u8; 64];
        put(&mut u, root, &big, vec![1; 64], false).unwrap();
        model.insert(big, vec![1; 64]);
        check(&mut u, root, &model);
    }

    // spec/crdt.md §8: large states page; notes/local-store.md, Tables: every page within
    // `page_max` after a removal too, where a child's next first key, longer than the one
    // removed, grows its parent's separator.
    #[test]
    fn a_longer_separator_after_a_removal_splits_within_budget() {
        let mut u = Mem { max: 256, ..Mem::default() };
        let root = create(&mut u).unwrap();
        let mut model = BTreeMap::new();
        // short keys with a long one after each: a removed short first key leaves a long one
        let key = |i: u8| if i.is_multiple_of(2) { vec![i] } else { vec![i; 64] };
        for i in 0..200 {
            put(&mut u, root, &key(i), vec![], false).unwrap();
            model.insert(key(i), vec![]);
        }
        for i in (0..200).step_by(2) {
            remove(&mut u, root, &key(i), false).unwrap();
            model.remove(&key(i));
        }
        check(&mut u, root, &model);
    }

    // spec/crdt.md §8: large states page; notes/local-store.md, Tables: a page splits only past `page_max`.
    #[test]
    fn a_page_of_exactly_page_max_stays_whole() {
        let mut u = Mem { max: 256, ..Mem::default() };
        let root = create(&mut u).unwrap();
        // 5 B of header, four entries of 10 B plus their values: 211 value bytes
        for (k, n) in [53, 53, 53, 52].into_iter().enumerate() {
            put(&mut u, root, &[k as u8], vec![0; n], false).unwrap();
        }
        assert_eq!(u.page(root).unwrap().size(), 256);
        assert_eq!(u.units.len(), 1);
    }

    // spec/crdt.md §8: large states page; notes/local-store.md, Units: values above a quarter page live in their own unit.
    #[test]
    fn overflow_values() {
        let mut u = Mem { max: 256, ..Mem::default() };
        let root = create(&mut u).unwrap();
        // at most a quarter page inline, past it a unit of its own
        put(&mut u, root, b"big", vec![7; 64], false).unwrap();
        assert_eq!(u.units.len(), 1);
        put(&mut u, root, b"big", vec![7; 65], false).unwrap();
        assert_eq!(u.units.len(), 2);
        put(&mut u, root, b"big", vec![7; 10_000], false).unwrap();
        assert_eq!(u.units.len(), 2);
        assert_eq!(get(&mut u, root, b"big").unwrap(), Some(vec![7; 10_000]));
        put(&mut u, root, b"big", vec![8; 3], false).unwrap();
        assert_eq!(u.units.len(), 1);
        assert!(matches!(put(&mut u, root, &[0; 65], vec![], false), Err(Error::Misuse(_))));
    }
}
