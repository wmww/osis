//! Which leaf pages of a streamed part hold a fragment's positions (`PageIndex`), so a read of
//! the part at those positions (`Fragment::positions_at`) fetches only them (`stream_checked`).
//!
//! A paged collection's leaves ascend by element (spec/crdt.md §3.3 Order): a dot for a sequence,
//! set, bag or map (a map's records by dot, a dot's records possibly straddling pages), a field
//! ID for a struct. So the leaves' first elements, found once, name the leaves holding any
//! position. Where leaves do not ascend by dot (a commit-form delta's own source goes first on the
//! wire, wherever its commit ID sorts), or `positions_at` takes a collection whole (below a map
//! entry, an enum, a kind the two do not share), every leaf is named.

use crate::fragment::{Bag, Encoding, Enum, Fragment, Set, Struct};
use crate::paging::Step;
use crate::seq_span::nth;
use crate::stamp::Dot;
use crate::codec::PageAt;
use crate::stream::Piece;
use std::collections::{BTreeMap, BTreeSet};

/// A leaf's first element.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum First {
    Dot(Dot),
    Field(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Leaf {
    at: PageAt,
    first: First,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Leaves {
    enc: Option<Encoding>,
    /// The leaves do not ascend, or one has no element: every leaf is named.
    all: bool,
    /// In wire order.
    leaves: Vec<Leaf>,
    /// The greatest element of the last leaf, while leaves are added.
    last: Option<First>,
}

/// The leaves of a streamed part's paged positions, by path, each with its first element:
/// built from every piece of one stream (`add`). Memory: one entry per leaf.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageIndex {
    paths: BTreeMap<Vec<Step>, Leaves>,
}

/// The leaves a read at a fragment's positions fetches (`PageIndex::wanted`), by path: `None`
/// every leaf of it; a path not listed, none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wanted(BTreeMap<Vec<Step>, Option<BTreeSet<PageAt>>>);

impl Wanted {
    /// Whether the page at `at` of the collection at `path` is fetched: a leaf named, or a link
    /// page above one (its place a prefix of the leaf's).
    pub fn wants(&self, path: &[Step], at: &[usize]) -> bool {
        match self.0.get(path) {
            None => false,
            Some(None) => true,
            Some(Some(set)) => set.range(at.to_vec()..).next().is_some_and(|x| x.starts_with(at)),
        }
    }
}

/// What `positions_at` takes of the collection at a path.
enum Reach<'f> {
    None,
    All,
    /// The body's fragment there, narrowed by element.
    At(&'f Fragment),
}

impl PageIndex {
    /// Notes a piece of the stream (a skeleton notes nothing).
    pub fn add(&mut self, p: &Piece) {
        let Piece::Page { path, at, fragment } = p else { return };
        let inner = path.iter().try_fold(fragment, |f, s| f.step(s));
        let l = self.paths.entry(path.clone()).or_default();
        l.enc = l.enc.or(inner.map(Fragment::encoding));
        match inner.and_then(ends) {
            Some((first, last)) => {
                l.all |= l.last.as_ref().is_some_and(|x| first < *x);
                l.last = Some(last);
                l.leaves.push(Leaf { at: at.clone(), first });
            }
            None => l.all = true,
        }
    }

    /// Whether the part has no paged collection: it streams as its skeleton alone.
    pub fn unpaged(&self) -> bool {
        self.paths.is_empty()
    }

    /// About the bytes held (`Fragment::approx_bytes`'s measure).
    pub fn approx_bytes(&self) -> usize {
        self.paths.iter().map(|(p, l)| size_of::<Leaves>() + p.len() * size_of::<Step>() + l.leaves.iter().map(|x| size_of::<Leaf>() + x.at.len() * size_of::<usize>()).sum::<usize>()).sum()
    }

    /// The leaves holding what `positions_at(body)` takes of the part.
    pub fn wanted(&self, body: &Fragment) -> Wanted {
        let mut out = BTreeMap::new();
        for (path, l) in &self.paths {
            match reach(body, path) {
                Reach::None => {}
                Reach::All => drop(out.insert(path.clone(), None)),
                Reach::At(b) => drop(out.insert(path.clone(), l.holding(b))),
            }
        }
        Wanted(out)
    }
}

impl PageIndex {
    /// Its stored form: a node keeps a paged part's index beside the part, so a read at
    /// positions in a later session streams no page to find its pages.
    pub fn to_bytes(&self) -> Vec<u8> {
        use crate::held::{put_dot, put_u64};
        let mut out = Vec::new();
        put_u64(&mut out, self.paths.len() as u64);
        for (path, l) in &self.paths {
            put_u64(&mut out, path.len() as u64);
            for s in path {
                match s {
                    Step::Field(n) => {
                        out.push(0);
                        put_u64(&mut out, *n);
                    }
                    Step::Case(n) => {
                        out.push(1);
                        put_u64(&mut out, *n);
                    }
                    Step::Entry(e) => {
                        out.push(2);
                        put_dot(&mut out, &e.dot);
                        match &e.key {
                            None => out.push(0),
                            Some(k) => {
                                out.push(1);
                                osis_base::cbor::encode_into(&k.0, &mut out);
                            }
                        }
                    }
                }
            }
            out.push(l.enc.map_or(0xff, Encoding::id));
            out.push(u8::from(l.all));
            put_u64(&mut out, l.leaves.len() as u64);
            for x in &l.leaves {
                put_u64(&mut out, x.at.len() as u64);
                x.at.iter().for_each(|i| put_u64(&mut out, *i as u64));
                match &x.first {
                    First::Dot(d) => {
                        out.push(0);
                        put_dot(&mut out, d);
                    }
                    First::Field(n) => {
                        out.push(1);
                        put_u64(&mut out, *n);
                    }
                }
            }
        }
        out
    }

    /// `to_bytes` read back.
    pub fn from_bytes(b: &[u8]) -> Result<PageIndex, crate::held::Corrupt> {
        use crate::held::{Corrupt, Rd};
        let bad = Corrupt("page index row");
        let mut r = Rd(b);
        let mut paths = BTreeMap::new();
        for _ in 0..r.u64()? {
            let mut path = Vec::new();
            for _ in 0..r.u64()? {
                path.push(match r.u8()? {
                    0 => Step::Field(r.u64()?),
                    1 => Step::Case(r.u64()?),
                    2 => {
                        let dot = r.dot()?;
                        let key = match r.u8()? {
                            0 => None,
                            _ => Some(r.value()?),
                        };
                        Step::Entry(crate::fragment::Eid::new(dot, key))
                    }
                    _ => return Err(bad),
                });
            }
            let enc = match r.u8()? {
                0xff => None,
                id => Some(Encoding::from_id(u64::from(id)).ok_or(bad)?),
            };
            let all = r.u8()? != 0;
            let mut leaves = Vec::new();
            for _ in 0..r.u64()? {
                let mut at = Vec::new();
                for _ in 0..r.u64()? {
                    at.push(r.u64()? as usize);
                }
                let first = match r.u8()? {
                    0 => First::Dot(r.dot()?),
                    _ => First::Field(r.u64()?),
                };
                leaves.push(Leaf { at, first });
            }
            paths.insert(path, Leaves { enc, all, leaves, last: None });
        }
        r.end()?;
        Ok(PageIndex { paths })
    }
}

impl Leaves {
    /// The leaves holding the records `positions_at(b)` takes here; `None`: every leaf.
    fn holding(&self, b: &Fragment) -> Option<BTreeSet<PageAt>> {
        if self.all {
            return None;
        }
        // the leaves holding an element of `lo..=hi`: the last starting at or before `lo` (below it
        // where its element may straddle leaves) through the last starting at or before `hi`
        let mut out = BTreeSet::new();
        let mut take = |lo: First, hi: First, straddles: bool| {
            let from = self.leaves.partition_point(|x| if straddles { x.first < lo } else { x.first <= lo }).saturating_sub(1);
            let to = self.leaves.partition_point(|x| x.first <= hi);
            out.extend(self.leaves.get(from..to).into_iter().flatten().map(|x| x.at.clone()));
        };
        let dot = |d: &Dot| First::Dot(d.clone());
        match (self.enc?, b) {
            (e, Fragment::Seq(d)) if d.encoding() == e => d.elems().iter().for_each(|(k, r)| take(dot(k), dot(&nth(k, r.span.saturating_sub(1))), false)),
            // every record of a dot the body holds
            (Encoding::Map, Fragment::Map(d)) => d.entries.keys().for_each(|k| take(dot(&k.dot), dot(&k.dot), true)),
            (Encoding::Set, Fragment::Set(Set { elems, .. })) => elems.keys().for_each(|k| take(dot(k), dot(k), false)),
            (e, Fragment::Bag(x)) if x.kind.encoding() == e => x.elems.keys().for_each(|k| take(dot(k), dot(k), false)),
            (Encoding::Struct, Fragment::Struct(x)) => x.fields.keys().for_each(|k| take(First::Field(*k), First::Field(*k), false)),
            _ => return None,
        }
        Some(out)
    }
}

/// What `positions_at(body)` takes of the collection at `path`: narrowed through struct fields;
/// a map's records of a dot the body holds whole; anything else whole.
fn reach<'f>(body: &'f Fragment, path: &[Step]) -> Reach<'f> {
    let mut f = body;
    for s in path {
        match (s, f) {
            (Step::Field(id), Fragment::Struct(x)) => match x.fields.get(id) {
                Some(n) => f = n,
                None => return Reach::None,
            },
            (Step::Entry(id), Fragment::Map(m)) => return if m.of_dot(&id.dot).next().is_some() { Reach::All } else { Reach::None },
            _ => return Reach::All,
        }
    }
    Reach::At(f)
}

/// A leaf's first and last elements.
fn ends(f: &Fragment) -> Option<(First, First)> {
    let dots = |a: Option<&Dot>, b: Option<Dot>| Some((First::Dot(a?.clone()), First::Dot(b?)));
    match f {
        Fragment::Seq(s) => dots(s.elems().keys().next(), s.elems().iter().next_back().map(|(k, r)| nth(k, r.span.saturating_sub(1)))),
        Fragment::Set(Set { elems, .. }) | Fragment::Bag(Bag { elems, .. }) => dots(elems.keys().next(), elems.keys().next_back().cloned()),
        Fragment::Map(m) => dots(m.entries.keys().next().map(|e| &e.dot), m.entries.keys().next_back().map(|e| e.dot.clone())),
        Fragment::Struct(Struct { fields, .. }) | Fragment::Enum(Enum { payloads: fields, .. }) => Some((First::Field(*fields.keys().next()?), First::Field(*fields.keys().next_back()?))),
        Fragment::Register(_) | Fragment::Slots(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stamp::Source;

    // spec/crdt.md §3.3 Order: a commit-form delta's own source sorts first on the wire, wherever
    // its commit ID sorts, so its pages do not ascend by dot: every element is still read from a
    // page the index names.
    #[test]
    fn a_commit_form_deltas_pages_are_found() {
        use crate::fragment::Elem;
        use crate::stamp::{CounterRange, Interner, Stamp};
        use osis_base::{ChunkParams, CommitId};
        let source = |n: u8| Source::commit(CommitId([n; 32]));
        let at = crate::testutil::ts(5 << 16);
        let params = crate::PageParams { target: 400, cut: ChunkParams { min: 64, max: 256, mask_bits: 5 }, fanout: 8, ..crate::PageParams::FORMAT };
        for own in [0u8, 9] {
            let (own, other) = (source(own), source(5));
            let stamp = Stamp::new(at, own.clone(), 1);
            let made = |c| Elem::of_frag(crate::ops::create(&mut crate::Writer::new(at, own.clone(), 1), &crate::AnyView, &osis_base::Value::Int(c)).unwrap());
            let elems: BTreeMap<Dot, Elem> = (1..60).map(|c| (Dot::new(own.clone(), c), made(c as i64))).chain((1..60).map(|c| (Dot::new(other.clone(), c), Elem::tomb(&stamp)))).collect();
            let cx = crate::DeltaCtx { ts: at, own, range: CounterRange { lo: 1, hi: 60 }, kind: crate::DeltaKind::Writer };
            let mut pages = crate::MemoryPages::with_params(params);
            let d = crate::Delta { nonce: [0; 16], fragment: Fragment::Set(Set::new(Default::default(), elems.clone().into())) };
            let bytes = crate::encode_delta(&d, &cx, Some(&mut pages)).unwrap();
            let mut ix = PageIndex::default();
            crate::stream_delta(&bytes, &cx, &mut Interner::new(), Some(&mut pages), &mut |p| {
                ix.add(&p);
                Ok(())
            })
            .unwrap();
            for (k, e) in &elems {
                let want = ix.wanted(&Fragment::Set(Set::new(Default::default(), [(k.clone(), e.clone())].into())));
                let mut found = false;
                crate::stream_checked(crate::Checked::verified(&bytes), &cx, &mut Interner::new(), Some(&mut pages), Some(&|p, a| want.wants(p, a)), &mut |p| {
                    if let Piece::Page { fragment: Fragment::Set(s), .. } = p {
                        found |= s.elems.contains_key(k);
                    }
                    Ok(())
                })
                .unwrap();
                assert!(found, "{k:?}");
            }
        }
    }
}
