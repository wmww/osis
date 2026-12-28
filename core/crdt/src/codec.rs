//! Fragment, delta and snapshot encode/decode (spec/crdt.md §3.2, §3.3, §8).
//!
//! A writer encodes a fragment in one way, a function of the fragment alone (`encode_fragment`).
//! Decoding takes any form the grammar allows and checks the rules of §2.3 and §3.3: what a
//! collection holds is sorted and distinct (`Order`), and nothing is carried that its own
//! pruning drops (`prune_stable`).

use crate::error::Error;
use crate::fragment::{Bag, CaseWrite, Eid, Elem, Encoding, Entry, Enum, Fragment, Map, Meta, RegWrite, Register, Slots};
use crate::page::{PageError, PageParams, PageSink, PageSource, Paged};
use crate::page_view::View;
use crate::paging::Step;
use crate::seq;
use crate::stamp::{Dot, DotRange, Interner, Source, SourceKind, Stamp, max_opt};
use crate::wire::{Dec, Delta, DeltaCtx, DeltaKind, Enc, Facts, Frontiers, NONCE_LEN, Snapshot, Track, Walk, as_array, as_uint};
use osis_base::cbor::{Item, List, encode_into, head_len, LINK_LEN, put_array, put_bytes, put_link, put_map, put_uint};
use osis_base::format::{MAX_BLOB, MAX_OBJECT_DEPTH, MAX_VALUE_DEPTH};
use osis_base::{CanonicalBytes, Limits, Link, PageCutter, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const LIMITS: Limits = Limits::new(MAX_OBJECT_DEPTH, MAX_BLOB);

// ---- encode

/// `Opt(Fragment)`.
fn opt_frag(cx: &mut Enc, out: &mut Vec<u8>, f: Option<&Fragment>) -> Result<(), Error> {
    put_array(out, usize::from(f.is_some()));
    match f {
        Some(f) => encode_fragment(cx, out, f),
        None => Ok(()),
    }
}

/// An element array's (or field map's) head of `n` items.
fn put_head(out: &mut Vec<u8>, map: bool, n: usize) {
    if map { put_map(out, n) } else { put_array(out, n) }
}

/// `[Link*]`.
fn put_links(out: &mut Vec<u8>, links: &[Link]) {
    put_array(out, links.len());
    links.iter().for_each(|l| put_link(out, l));
}

/// `put_links(links).len()`.
fn links_len(links: &[Link]) -> usize {
    head_len(links.len() as u64).saturating_add(links.len().saturating_mul(LINK_LEN))
}

/// An element array (or, `map`, a struct's field map or an enum's payload map) as written (§8,
/// spec/wire.md §6), written element by element: itself while its plain encoding is at or below
/// the page target; past it, cut into pages as elements come (`PageCutter`; a field's key and
/// value bytes are one element, a page of fields a map), each page put through the sink as it
/// closes, its link going to the link levels (`Levels`); at the end the top level's `[Link+]`.
/// Holds the bytes of one page's elements (all of them while the array may still be plain) and
/// per link level at most a target's links or one open group. The collecting pass keeps nothing.
pub(crate) struct Pager {
    map: bool,
    keep: bool,
    params: PageParams,
    cutter: PageCutter,
    /// Elements not yet in a closed page, as written, then the one being written.
    buf: Vec<u8>,
    /// Where the element being written starts in `buf`.
    mark: usize,
    /// Elements held in `buf`, and while not paging where each starts.
    held: usize,
    starts: Vec<usize>,
    /// Elements and their encoded bytes so far: paged once the plain form passes the target.
    count: usize,
    size: usize,
    paging: bool,
    levels: Levels,
}

impl Pager {
    pub(crate) fn new(map: bool, params: PageParams) -> Pager {
        Pager {
            map,
            keep: true,
            params,
            cutter: PageCutter::new(params.cut),
            buf: Vec::new(),
            mark: 0,
            held: 0,
            starts: Vec::new(),
            count: 0,
            size: 0,
            paging: false,
            levels: Levels::default(),
        }
    }

    /// A pager for an array `cx` encodes.
    pub(crate) fn of(cx: &mut Enc, map: bool) -> Pager {
        let params = cx.sink().map_or_else(PageParams::wire, |p| p.params());
        let mut p = Pager::new(map, params);
        p.keep = !cx.collecting();
        p
    }

    /// Where the next element (a list element, or a field's key and value) is written; `end`
    /// closes it.
    pub(crate) fn out(&mut self) -> &mut Vec<u8> {
        &mut self.buf
    }

    /// Closes the element written since the last `end`.
    pub(crate) fn end(&mut self, mut sink: Option<&mut dyn PageSink>) -> Result<(), Error> {
        if !self.keep {
            self.buf.truncate(self.mark);
            return Ok(());
        }
        self.count += 1;
        self.size = self.size.saturating_add(self.buf.len().saturating_sub(self.mark));
        if self.paging {
            return self.feed(sink);
        }
        self.starts.push(self.mark);
        self.held += 1;
        self.mark = self.buf.len();
        if head_len(self.count as u64).saturating_add(self.size) <= self.params.target {
            return Ok(());
        }
        // paged (the plain form only grows): cut what is held, then go on as elements come
        self.paging = true;
        let (buf, starts) = (std::mem::take(&mut self.buf), std::mem::take(&mut self.starts));
        (self.held, self.mark) = (0, 0);
        for (i, s) in starts.iter().enumerate() {
            let e = starts.get(i + 1).copied().unwrap_or(buf.len());
            self.buf.extend_from_slice(buf.get(*s..e).unwrap_or_default());
            self.feed(re(&mut sink))?;
        }
        Ok(())
    }

    /// The element from `mark` to the end of `buf` to the cutter, while paging.
    fn feed(&mut self, sink: Option<&mut dyn PageSink>) -> Result<(), Error> {
        self.cutter.feed(self.buf.get(self.mark..).unwrap_or_default());
        self.held += 1;
        self.mark = self.buf.len();
        if self.cutter.end_element() { self.put_page(sink) } else { Ok(()) }
    }

    /// The held elements as an array or map.
    fn put_plain(&self, out: &mut Vec<u8>) {
        put_head(out, self.map, self.held);
        out.extend_from_slice(&self.buf);
    }

    fn put_page(&mut self, sink: Option<&mut dyn PageSink>) -> Result<(), Error> {
        let sink = sink.ok_or(Error::Mismatch("a paged array needs a page sink"))?;
        let mut page = Vec::with_capacity(head_len(self.held as u64) + self.buf.len());
        self.put_plain(&mut page);
        let link = sink.put(&page)?;
        self.levels.push(0, link, self.params, sink)?;
        self.buf.clear();
        (self.held, self.mark) = (0, 0);
        Ok(())
    }

    /// Writes the array as written (the collecting pass: an empty one).
    pub(crate) fn finish(mut self, mut sink: Option<&mut dyn PageSink>, out: &mut Vec<u8>) -> Result<(), Error> {
        if !self.paging {
            self.put_plain(out);
            return Ok(());
        }
        if self.held > 0 {
            self.put_page(re(&mut sink))?;
        }
        let sink = sink.ok_or(Error::Mismatch("a paged array needs a page sink"))?;
        self.levels.finish(self.params, sink, out)
    }
}

/// The link levels above a paged array's leaf pages (§8, spec/wire.md §6), built as links come.
/// Level 0 holds the leaf pages' links, level `k + 1` the links of level `k`'s link pages. A level
/// holds its links while their list fits the page target; past it, it groups them by the
/// node rule into link pages as groups close, each page's link going to the level above.
/// The first level that fits is the array's `[Link+]`. Memory: per level a target's links or one
/// open group (at most the fan-out); the depth grows as the array needs, about
/// log_fanout of its pages.
#[derive(Default)]
struct Levels(Vec<Level>);

#[derive(Default)]
struct Level {
    /// The level's links while it fits the target; once grouping, the open group's.
    links: Vec<Link>,
    /// `links_len(links) - head`, while not grouping.
    size: usize,
    grouping: bool,
}

impl Levels {
    /// A link at level `k`.
    fn push(&mut self, k: usize, link: Link, params: PageParams, sink: &mut dyn PageSink) -> Result<(), Error> {
        if self.0.len() <= k {
            self.0.resize_with(k + 1, Level::default);
        }
        let Some(lv) = self.0.get_mut(k) else { return Err(Error::Mismatch("link level")) };
        if lv.grouping {
            lv.links.push(link);
            return self.close(k, params, sink);
        }
        lv.size = lv.size.saturating_add(LINK_LEN);
        lv.links.push(link);
        // a list above the target holds two links or more at any sensible parameters; one link
        // stays a list whatever its size, so the levels end
        if head_len(lv.links.len() as u64).saturating_add(lv.size) <= params.target || lv.links.len() < 2 {
            return Ok(());
        }
        // grouped from here: the held links go into groups as they would have come
        lv.grouping = true;
        for l in std::mem::take(&mut lv.links) {
            let Some(lv) = self.0.get_mut(k) else { return Err(Error::Mismatch("link level")) };
            lv.links.push(l);
            self.close(k, params, sink)?;
        }
        Ok(())
    }

    /// Closes level `k`'s open group when the node rule ends it after its last link: a link
    /// whose hash starts with a zero byte, from the group's second, or the fan-out.
    fn close(&mut self, k: usize, params: PageParams, sink: &mut dyn PageSink) -> Result<(), Error> {
        let Some(lv) = self.0.get_mut(k) else { return Err(Error::Mismatch("link level")) };
        let n = lv.links.len();
        let zero = lv.links.last().is_some_and(|l| l.hash.first() == Some(&0));
        if (n >= 2 && zero) || n >= params.fanout { self.put_group(k, params, sink) } else { Ok(()) }
    }

    /// Level `k`'s open group as a link page, its link to level `k + 1`.
    fn put_group(&mut self, k: usize, params: PageParams, sink: &mut dyn PageSink) -> Result<(), Error> {
        let Some(lv) = self.0.get_mut(k) else { return Err(Error::Mismatch("link level")) };
        let mut page = Vec::with_capacity(links_len(&lv.links));
        put_links(&mut page, &lv.links);
        lv.links.clear();
        let link = sink.put(&page)?;
        self.push(k + 1, link, params, sink)
    }

    /// The last group of each grouping level, from the bottom, then the first level that fits.
    fn finish(mut self, params: PageParams, sink: &mut dyn PageSink, out: &mut Vec<u8>) -> Result<(), Error> {
        let mut k = 0;
        while let Some(lv) = self.0.get(k) {
            if !lv.grouping {
                put_links(out, &lv.links);
                return Ok(());
            }
            if !lv.links.is_empty() {
                self.put_group(k, params, sink)?;
            }
            k += 1;
        }
        Err(Error::Mismatch("a paged array with no links"))
    }
}

/// `sink` reborrowed.
fn re<'s>(sink: &'s mut Option<&mut dyn PageSink>) -> Option<&'s mut dyn PageSink> {
    match sink {
        Some(p) => Some(&mut **p),
        None => None,
    }
}

/// An element array as written (§8, spec/wire.md §6): itself at or below the sink's page target,
/// else `[Link+]` to pages, grouped into levels of link pages until a level's list fits the
/// target (`Levels`). Pages are put
/// through the sink; `None` is fine only for an array that does not page.
pub fn page_array(mut pages: Option<&mut dyn PageSink>, items: &[Value]) -> Result<Vec<u8>, Error> {
    let mut p = Pager::new(false, pages.as_ref().map_or_else(PageParams::wire, |p| p.params()));
    for v in items {
        encode_into(v, p.out());
        p.end(re(&mut pages))?;
    }
    let mut out = Vec::new();
    p.finish(pages, &mut out)?;
    Ok(out)
}

/// A bag or set element `[Dot, R, Opt(Fragment)]`, with a value removal
/// `[Dot, R, Opt(Fragment), Stamp, Value, [Seen+]]`, `Seen := [Dot, n]` (§3.2).
pub(crate) fn encode_elem(cx: &mut Enc, out: &mut Vec<u8>, d: &Dot, e: &Elem) -> Result<(), Error> {
    put_array(out, if e.gone.is_some() { 6 } else { 3 });
    cx.dot(out, d);
    cx.opt_stamp(out, e.reset.as_ref());
    opt_frag(cx, out, e.frag.as_deref())?;
    if let Some(g) = &e.gone {
        cx.stamp(out, &g.stamp);
        encode_into(&g.value, out);
        put_array(out, g.seen.len());
        for r in &g.seen {
            put_array(out, 2);
            cx.dot(out, &r.first);
            put_uint(out, r.hi - r.first.ctr);
        }
    }
    Ok(())
}

/// The collection `f` being encoded, a page at a time: `f` itself, or where it is kept as pages
/// (`Paged`) its pages in element order (`f` then gives its head alone).
fn each_page(cx: &mut Enc, f: &Fragment, each: &mut dyn FnMut(&mut Enc, &Fragment) -> Result<(), Error>) -> Result<(), Error> {
    let Some(path) = cx.paged_here() else { return each(cx, f) };
    let n = cx.walk_pages()?.pages(&path)?;
    for i in 0..n {
        let page = cx.walk_pages()?.page(&path, i)?;
        if page.encoding() != f.encoding() {
            return Err(Error::Mismatch("a page of another encoding"));
        }
        let bytes = page.approx_bytes() as u64;
        cx.walk_pages()?.held += bytes;
        let r = each(cx, &page);
        cx.walk_pages()?.held -= bytes;
        r?;
    }
    Ok(())
}

/// A bag's or set's element array.
fn encode_elems(cx: &mut Enc, out: &mut Vec<u8>, f: &Fragment) -> Result<(), Error> {
    let mut p = Pager::of(cx, false);
    each_page(cx, f, &mut |cx, f| {
        let elems: &BTreeMap<Dot, Elem> = match f {
            Fragment::Bag(b) => &b.elems,
            Fragment::Set(s) => &s.elems,
            _ => return Err(Error::Mismatch("elements of a bag or set")),
        };
        for (d, e) in cx.sorted(elems) {
            encode_elem(cx, p.out(), d, e)?;
            p.end(cx.sink())?;
        }
        Ok(())
    })?;
    p.finish(cx.sink(), out)
}

/// A map entry record `[Dot, Ci?, R, Key?, Opt(Fragment)]`.
pub(crate) fn encode_entry(cx: &mut Enc, out: &mut Vec<u8>, id: &Eid, e: &Entry) -> Result<(), Error> {
    // the creation's commit, where a snapshot carries it (a writer's own creations
    // are implied, §3.2)
    let created = e.created.as_ref().filter(|c| !cx.is_own(c));
    put_array(out, 3 + usize::from(created.is_some()) + usize::from(id.key().is_some()));
    cx.dot(out, &id.dot);
    if let Some(c) = created {
        put_uint(out, cx.commit_of(c));
    }
    cx.opt_stamp(out, e.reset.as_ref());
    if let Some(k) = id.key() {
        encode_into(k, out);
    }
    cx.step(|| Step::Entry(id.clone()));
    let r = opt_frag(cx, out, e.frag.as_deref());
    cx.step_done();
    r
}

/// A struct field or enum payload `(id, Fragment)`; `step` names it in a path.
pub(crate) fn encode_field(cx: &mut Enc, out: &mut Vec<u8>, k: u64, f: &Fragment, step: fn(u64) -> Step) -> Result<(), Error> {
    put_uint(out, k);
    cx.step(|| step(k));
    let r = encode_fragment(cx, out, f);
    cx.step_done();
    r
}

/// A fragment's array head of `len` items, its encoding ID, `R` and `W`.
fn head(cx: &mut Enc, out: &mut Vec<u8>, enc: Encoding, meta: &Meta, len: usize) {
    put_array(out, len);
    put_uint(out, u64::from(enc.id()));
    cx.opt_stamp(out, meta.reset.as_ref());
    put_array(out, usize::from(meta.w.is_some()));
    if let Some(w) = &meta.w {
        cx.stamp(out, w);
    }
}

fn encode_children(cx: &mut Enc, out: &mut Vec<u8>, c: &BTreeMap<u64, Fragment>, step: fn(u64) -> Step) -> Result<(), Error> {
    let mut p = Pager::of(cx, true);
    for (k, f) in c {
        encode_field(cx, p.out(), *k, f, step)?;
        p.end(cx.sink())?;
    }
    p.finish(cx.sink(), out)
}

fn encode_register(cx: &mut Enc, out: &mut Vec<u8>, r: &Register) {
    put_array(out, 2 + 2 * usize::from(r.write.is_some()));
    put_uint(out, 0);
    cx.opt_stamp(out, r.reset.as_ref());
    if let Some(w) = &r.write {
        cx.stamp(out, &w.stamp);
        encode_into(&w.value, out);
    }
}

pub(crate) fn encode_fragment(cx: &mut Enc, out: &mut Vec<u8>, f: &Fragment) -> Result<(), Error> {
    let Some(at) = cx.track().map(|t| t.enter()) else { return encode_fragment_at(cx, out, f) };
    let r = encode_fragment_at(cx, out, f);
    if let Some(t) = cx.track() {
        t.leave(at);
    }
    r
}

fn encode_fragment_at(cx: &mut Enc, out: &mut Vec<u8>, f: &Fragment) -> Result<(), Error> {
    match f {
        Fragment::Register(r) => encode_register(cx, out, r),
        Fragment::Bag(Bag { meta, .. }) => {
            head(cx, out, f.encoding(), meta, 4);
            encode_elems(cx, out, f)?;
        }
        Fragment::Set(s) => {
            head(cx, out, Encoding::Set, &s.meta, 4);
            encode_elems(cx, out, f)?;
        }
        Fragment::Struct(s) => {
            head(cx, out, Encoding::Struct, &s.meta, 4);
            encode_children(cx, out, &s.fields, Step::Field)?;
        }
        Fragment::Enum(s) => {
            head(cx, out, Encoding::Enum, &s.meta, 5);
            put_array(out, usize::from(s.case.is_some()));
            if let Some(c) = &s.case {
                put_array(out, 2);
                cx.stamp(out, &c.stamp);
                put_uint(out, c.case);
            }
            encode_children(cx, out, &s.payloads, Step::Case)?;
        }
        Fragment::Map(m) => {
            head(cx, out, Encoding::Map, &m.meta, 4);
            let mut p = Pager::of(cx, false);
            each_page(cx, f, &mut |cx, f| {
                let Fragment::Map(m) = f else { return Err(Error::Mismatch("entries of a map")) };
                for (id, e) in cx.sorted_by(&m.entries, |id| &id.dot) {
                    encode_entry(cx, p.out(), id, e)?;
                    p.end(cx.sink())?;
                }
                Ok(())
            })?;
            p.finish(cx.sink(), out)?;
        }
        Fragment::Seq(s) => {
            head(cx, out, s.encoding(), &s.meta, 4);
            let mut p = Pager::of(cx, false);
            let mut runs = seq::Runs::new(s.text);
            each_page(cx, f, &mut |cx, f| {
                let Fragment::Seq(s) = f else { return Err(Error::Mismatch("records of a sequence")) };
                seq::encode_elems(&mut runs, s, cx, &mut p)
            })?;
            runs.close(cx)?;
            runs.flush(cx, &mut p)?;
            p.finish(cx.sink(), out)?;
        }
        Fragment::Slots(s) => {
            put_array(out, 3);
            put_uint(out, u64::from(Encoding::Slots.id()));
            put_array(out, usize::from(s.reg.is_some()));
            if let Some(r) = &s.reg {
                encode_register(cx, out, r);
            }
            put_array(out, s.slots.len());
            for f in s.slots.values() {
                encode_fragment(cx, out, f)?;
            }
        }
    }
    Ok(())
}

/// The collecting pass over `f`: `enc`'s tables, nothing written.
fn collect(enc: &mut Enc, f: &Fragment) -> Result<(), Error> {
    encode_fragment(enc, &mut Vec::new(), f)?;
    enc.finish_collecting();
    Ok(())
}

/// Tests: `sources_of` a whole state `f`.
#[cfg(test)]
pub(crate) fn whole_sources(f: &Fragment, cx: &DeltaCtx) -> Result<BTreeSet<Source>, Error> {
    let mut enc = Enc::new(cx, None);
    collect(&mut enc, f)?;
    Ok(enc.sources().cloned().collect())
}

/// The sources with a stamp, dot, anchor or sibling key in the state a stored paged state's
/// snapshot carries (`Paged`, read a page at a time), the own source aside: what that snapshot may list a frontier for (§8).
pub fn sources_of(st: Paged<'_>, cx: &DeltaCtx) -> Result<BTreeSet<Source>, Error> {
    let (view, skeleton) = View::new(st)?;
    let mut enc = Enc::new(cx, None);
    enc.walk = Some(Walk { view, track: Track::new() });
    collect(&mut enc, &skeleton)?;
    Ok(enc.sources().cloned().collect())
}

/// Encodes a delta (§3.2) against its header facts.
pub fn encode_delta(d: &Delta, cx: &DeltaCtx, pages: Option<&mut dyn PageSink>) -> Result<Vec<u8>, Error> {
    let mut enc = Enc::new(cx, pages);
    collect(&mut enc, &d.fragment)?;
    let mut out = Vec::new();
    put_array(&mut out, 4);
    put_bytes(&mut out, &d.nonce);
    enc.put_sources(&mut out)?;
    enc.put_commits(&mut out)?;
    encode_fragment(&mut enc, &mut out, &d.fragment)?;
    Ok(out)
}

/// Encodes a snapshot delta (§8). The caller removes the writes a snapshot does not carry
/// first (§4.7).
pub fn encode_snapshot(s: &Snapshot, cx: &DeltaCtx, pages: Option<&mut dyn PageSink>) -> Result<Vec<u8>, Error> {
    write_snapshot(cx, pages, &s.nonce, &s.fragment, None, (&s.frontiers, &s.absorbed, &s.facts))
}

/// `encode_snapshot` of a stored paged state (`Paged`) without the writes it names gone, read a
/// page at a time (`page_view`): the encoder holds the skeleton and a page per collection it is
/// inside, never the whole state; it reads every page twice (the collecting pass, then the real
/// one), and the pages holding each record that holds only paged content up to its first
/// element left.
pub fn encode_paged_snapshot(nonce: &[u8; NONCE_LEN], st: Paged<'_>, frontiers: &Frontiers, absorbed: &BTreeMap<osis_base::CommitId, osis_base::Tid>, facts: &Facts, cx: &DeltaCtx, pages: Option<&mut dyn PageSink>) -> Result<Vec<u8>, Error> {
    // the store's pages and the sink, each borrowed for this call alone: one lifetime fits both
    fn walk<'c>(p: &'c mut (dyn crate::PageWalk + '_)) -> &'c mut (dyn crate::PageWalk + 'c) {
        p
    }
    fn sink<'c>(p: &'c mut (dyn PageSink + '_)) -> &'c mut (dyn PageSink + 'c) {
        p
    }
    let st = Paged { skeleton: st.skeleton, paths: st.paths, pages: walk(st.pages), gone: st.gone };
    let (view, skeleton) = View::new(st)?;
    write_snapshot(cx, pages.map(sink), nonce, &skeleton, Some(view), (frontiers, absorbed, facts))
}

/// A snapshot's frontiers, absorbed commits and facts.
type Tail<'a> = (&'a Frontiers, &'a BTreeMap<osis_base::CommitId, osis_base::Tid>, &'a Facts);

/// `[nonce, Sources, Commits, Fragment, Frontiers, Absorbed, Facts]`, both passes by one `Enc`
/// over `skeleton` and, for a paged state, `view`'s pages.
fn write_snapshot<'p>(cx: &DeltaCtx, pages: Option<&'p mut dyn PageSink>, nonce: &[u8; NONCE_LEN], skeleton: &Fragment, view: Option<View<'p>>, (frontiers, absorbed, facts): Tail<'_>) -> Result<Vec<u8>, Error> {
    let mut enc = Enc::new(cx, pages);
    enc.walk = view.map(|view| Walk { view, track: Track::new() });
    collect(&mut enc, skeleton)?;
    enc.add_frontier_sessions(frontiers);
    let mut out = Vec::new();
    put_array(&mut out, 7);
    put_bytes(&mut out, nonce);
    enc.put_sources(&mut out)?;
    enc.put_commits(&mut out)?;
    encode_fragment(&mut enc, &mut out, skeleton)?;
    enc.put_frontiers(&mut out, frontiers)?;
    enc.put_absorbed(&mut out, absorbed)?;
    enc.put_facts(&mut out, facts, absorbed)?;
    Ok(out)
}

// ---- decode

fn opt_stamp_only<'a, T>(v: Item<'a>, f: impl FnOnce(Item<'a>) -> Result<T, Error>) -> Result<Option<T>, Error> {
    let a = as_array(v)?;
    match a.tuple() {
        _ if a.is_empty() => Ok(None),
        Some([x]) => f(x).map(Some),
        None => Err(Error::Malformed("expected Opt(X)")),
    }
}

/// A register value or map key at read depth `cx.depth` (§3.3): the value it reads as
/// nests at most `MAX_VALUE_DEPTH` deep counted from the aspect root.
fn check_value(cx: &Dec, v: &Value) -> Result<(), Error> {
    if MAX_VALUE_DEPTH.checked_sub(cx.depth).is_none_or(|room| v.deeper_than(room)) {
        return Err(Error::Malformed("value nests too deep"));
    }
    Ok(())
}

/// Read depth a fragment of encoding `e` adds above its children (§3.3): the array or
/// map a struct, map or list reads as; the tag and array of an enum or set (whose elements'
/// registers are its values).
fn head_depth(e: Option<Encoding>) -> usize {
    match e {
        Some(Encoding::Struct | Encoding::Map | Encoding::List) => 1,
        Some(Encoding::Enum | Encoding::Set) => 2,
        _ => 0,
    }
}

pub(crate) fn links(items: List) -> Result<Option<Vec<osis_base::Link>>, Error> {
    let n = items.iter().filter(|i| i.as_link().is_some()).count();
    if n == 0 {
        return Ok(None);
    }
    if n != items.len() {
        return Err(Error::Malformed("links mixed with elements"));
    }
    Ok(Some(items.iter().filter_map(Item::as_link).collect()))
}

/// Fetches a page, checked. Each blob is read once per delta, so expansion is bounded by the
/// distinct pages that exist.
fn fetch_page(cx: &mut Dec, link: &osis_base::Link) -> Result<CanonicalBytes, Error> {
    if !cx.links_seen.insert(link.blob) {
        return Err(Error::Malformed("a page linked twice"));
    }
    let src = cx.pages.as_mut().ok_or(Error::Page(PageError::Missing))?;
    let bytes = src.get(link)?;
    check_items(&bytes, src.params())?;
    Ok(CanonicalBytes::parse(bytes, &LIMITS)?)
}

/// A page's links when it is a link page.
fn page_links(page: &CanonicalBytes) -> Result<Option<Vec<osis_base::Link>>, Error> {
    page.item().as_list().map_or(Ok(None), links)
}

/// Where a leaf page lies in its position's link tree (§8): the index of the link taken at each
/// level on the way down, the root list's first. Leaves ascend in this order; a link page's place
/// is a prefix of its leaves'.
pub type PageAt = Vec<usize>;

/// Where a link lies in a paged position's link tree (spec/wire.md §6): its depth (the root
/// list's links are at 1), whether it is on the tree's last path (the last link of every list
/// above it), and whether every list above it, its own included, holds one link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreePlace {
    depth: usize,
    last: bool,
    sole: bool,
}

impl TreePlace {
    /// Link `i` of a list of `n` links: the root list (`above` `None`) or a link page at `above`.
    pub fn of(above: Option<TreePlace>, i: usize, n: usize) -> TreePlace {
        let (depth, last, sole) = above.map_or((0, true, true), |p| (p.depth, p.last, p.sole));
        TreePlace { depth: depth + 1, last: last && i + 1 == n, sole: sole && n == 1 }
    }
}

/// What a paged position's link tree must be (spec/wire.md §6), checked a page at a time as pages
/// come, in any order: by the decoders (`walk_tree`) and by sync's walk of what a commit links
/// (osis-engine `apply::reach`), so both refuse the same pages.
///
/// Invariant: every link page but the last of its level holds two links or more, a level of one
/// page is the root list's, and every leaf lies at one depth. A tree whose pages all pass
/// therefore has about 2^(k-2) pages or more at depth k: a walk taking a level per round reaches
/// depth k only after the author delivered that many pages (rounds at most about log2 of the
/// pages delivered, plus two), whatever its shape. Who writes the input: any writer (a commit's
/// pages), or a holder relaying them.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkTree {
    fanout: usize,
    /// The depth every leaf lies at, once a leaf is seen.
    leaves_at: Option<usize>,
    /// The deepest link page seen (0: none).
    deepest_link: usize,
}

impl LinkTree {
    pub fn new(params: PageParams) -> LinkTree {
        LinkTree { fanout: params.fanout, leaves_at: None, deepest_link: 0 }
    }

    /// A link page of `n` links at `at`. Bad input: above the fan-out, at or below a leaf's depth,
    /// one link alone in a page that is not its level's last, or on a level of one page.
    pub fn link_page(&mut self, at: TreePlace, n: usize) -> Result<(), Error> {
        if n > self.fanout {
            return Err(Error::Malformed("link page above the fan-out"));
        }
        if self.leaves_at.is_some_and(|d| d <= at.depth) {
            return Err(Error::Malformed("leaf pages at different depths"));
        }
        if n < 2 && (!at.last || at.sole) {
            return Err(Error::Malformed("link page of one link"));
        }
        self.deepest_link = self.deepest_link.max(at.depth);
        Ok(())
    }

    /// A leaf page at `at`. Bad input: leaves at two depths, a leaf at or above a link page's depth.
    pub fn leaf(&mut self, at: TreePlace) -> Result<(), Error> {
        if self.leaves_at.is_some_and(|d| d != at.depth) || at.depth <= self.deepest_link {
            return Err(Error::Malformed("leaf pages at different depths"));
        }
        self.leaves_at = Some(at.depth);
        Ok(())
    }
}

/// Walks the link tree under a paged position's root list `top` (§8, spec/wire.md §6) depth
/// first, in leaf order, handing each leaf page to `on` as it is fetched. Each link is offered to `want` with its place before it is fetched; one it declines is
/// not fetched, nor anything below it. Bad input: any page `LinkTree` refuses. Bounded by the
/// input: each page is fetched once (`fetch_page`: a blob linked twice is bad input, so no
/// cycle), and memory is the link lists on the way down, a page's worth per level reached, every
/// level a page the author delivered.
///
/// Checking (`Dec::checking`), a missing page, its own or one of a position nested in a leaf
/// (`on` ending missing), does not end the walk: it goes on through the held pages, `on` no
/// longer called, and ends missing only if none of them is refused. So a tree a
/// walk refused for a page it holds (sync's, which then fetches nothing more of it) is refused
/// here whatever else is missing: the verdict grows with the held set, never waits on a page
/// no walk fetches.
pub(crate) fn walk_tree(cx: &mut Dec, top: Vec<osis_base::Link>, want: &dyn Fn(&[usize]) -> bool, on: &mut dyn FnMut(&mut Dec, CanonicalBytes, PageAt) -> Result<(), Error>) -> Result<(), Error> {
    let mut tree = LinkTree::new(cx.pages.as_ref().map_or_else(PageParams::wire, |p| p.params()));
    // each level's links, the index of the next one to take, and the place of the link page
    // holding them (`None`: the root list)
    let mut stack: Vec<(Vec<Link>, usize, Option<TreePlace>)> = vec![(top, 0, None)];
    let mut missing = false;
    while let Some((links, next, above)) = stack.last_mut() {
        let Some(l) = links.get(*next).copied() else {
            stack.pop();
            continue;
        };
        let place = TreePlace::of(*above, *next, links.len());
        *next += 1;
        let at: PageAt = stack.iter().map(|(_, i, _)| i.saturating_sub(1)).collect();
        if !want(&at) {
            continue;
        }
        let page = match fetch_page(cx, &l) {
            Err(Error::Page(PageError::Missing)) if cx.checking => {
                missing = true;
                continue;
            }
            r => r?,
        };
        match page_links(&page)? {
            Some(inner) => {
                tree.link_page(place, inner.len())?;
                stack.push((inner, 0, Some(place)));
            }
            None => {
                tree.leaf(place)?;
                if !missing {
                    match on(cx, page, at) {
                        // a page missing in a position nested in this leaf: missing alike, this
                        // tree's held pages still checked
                        Err(Error::Page(PageError::Missing)) if cx.checking => missing = true,
                        r => r?,
                    }
                }
            }
        }
    }
    if missing {
        return Err(Error::Page(PageError::Missing));
    }
    Ok(())
}

/// A leaf page (§8): a non-empty map of fields, or a non-empty array of elements, entries or runs.
fn leaf_ok(fields: bool, page: Item) -> Result<(), Error> {
    match (fields, page.as_map()) {
        (true, Some(m)) if !m.is_empty() => Ok(()),
        (true, Some(_)) => Err(Error::Malformed("empty page")),
        (true, None) => Err(Error::Malformed("page is not a map")),
        (false, _) if page.as_list().is_some_and(|l| !l.is_empty()) => Ok(()),
        (false, _) => Err(Error::Malformed("page is not a non-empty array")),
    }
}

/// How far a collection's items are read (§3.3 Order): each comes after the last, across pages
/// too, so all are distinct.
#[derive(Default)]
pub(crate) struct Order {
    /// The last element's dot, or entry's dot and key, or the last dot of the last run.
    last: Option<Eid>,
    /// The last field.
    field: Option<u64>,
}

impl Order {
    pub(crate) fn next(&mut self, cx: &Dec, id: Eid) -> Result<(), Error> {
        if self.last.as_ref().is_some_and(|l| cx.dot_order(&l.dot, &id.dot).then_with(|| l.key.cmp(&id.key)).is_ge()) {
            return Err(Error::Malformed("not in order"));
        }
        self.last = Some(id);
        Ok(())
    }

    /// The item read last goes on to `d`: a run's last dot.
    pub(crate) fn reaches(&mut self, d: Dot) {
        self.last = Some(Eid::erased(d));
    }

    fn field(&mut self, k: u64) -> Result<(), Error> {
        if self.field.is_some_and(|l| l >= k) {
            return Err(Error::Malformed("fields out of order across pages"));
        }
        self.field = Some(k);
        Ok(())
    }
}

/// The elements, entries or fields of collection `f` (empty) written at `v`: inline, or paged (§8).
fn decode_position(cx: &mut Dec, f: &mut Fragment, v: Item) -> Result<(), Error> {
    let mut order = Order::default();
    match page_list(matches!(f, Fragment::Struct(_) | Fragment::Enum(_)), v)? {
        None => decode_items(cx, f, v, &mut order),
        Some(top) => walk_tree(cx, top, &|_| true, &mut |cx, page, _| decode_page(cx, f, page.item(), &mut order)),
    }
}

/// The links of a paged array (`fields`: a field map) written at `v`; `None`: it is inline.
fn page_list(fields: bool, v: Item) -> Result<Option<Vec<Link>>, Error> {
    match v.as_list() {
        _ if fields && v.as_map().is_some() => Ok(None),
        Some(items) if fields => links(items)?.map(Some).ok_or(Error::Malformed("expected a map or links")),
        None if fields => Err(Error::Malformed("expected a map")),
        _ => links(as_array(v)?),
    }
}

/// One leaf page of collection `f`'s items into `f`.
pub(crate) fn decode_page(cx: &mut Dec, f: &mut Fragment, page: Item, order: &mut Order) -> Result<(), Error> {
    leaf_ok(matches!(f, Fragment::Struct(_) | Fragment::Enum(_)), page)?;
    decode_items(cx, f, page, order)
}

/// The items of collection `f` written at `page` (inline, or a leaf page) into `f`.
fn decode_items(cx: &mut Dec, f: &mut Fragment, page: Item, order: &mut Order) -> Result<(), Error> {
    match f {
        Fragment::Bag(b) => decode_elem_items(cx, as_array(page)?, false, &mut b.elems, order),
        Fragment::Set(x) => decode_elem_items(cx, as_array(page)?, true, &mut x.elems, order),
        Fragment::Map(m) => decode_entries(cx, as_array(page)?, m, order),
        Fragment::Seq(s) => seq::decode_elems(s, as_array(page)?, cx, order),
        Fragment::Struct(x) => decode_fields(cx, page, Step::Field, &mut x.fields, order),
        Fragment::Enum(x) => decode_fields(cx, page, Step::Case, &mut x.payloads, order),
        Fragment::Register(_) | Fragment::Slots(_) => Err(Error::Malformed("not a collection")),
    }
}

impl Dec<'_> {
    /// Paged collections left for streaming so far (`defer`).
    fn deferred(&self) -> usize {
        self.streaming.as_ref().map_or(0, |(_, found)| found.len())
    }
}

/// §3.3: a fragment carries no write its own resets, or `e` (the effective reset above
/// it), prune, nor a text flag write its own creation beats (§4.2): a delta is a state fragment,
/// prune-stable like any state. Checked on a copy, by the write copies it carries
/// (`Fragment::carried`), not by equality: what prune drops that is no write is judged by the
/// rules for it (a record carrying no write, `Slots` form). Returns the pruned form, which is what
/// the delta holds (`stream::Whole::done`).
pub(crate) fn prune_stable(f: &Fragment, e: Option<&Stamp>) -> Result<Fragment, Error> {
    if !embedded_under_reset(f, e.cloned()) {
        return Err(Error::Malformed("an embedded char without its register write's reset"));
    }
    let mut p = f.clone();
    p.prune(e, &mut crate::Changes::new());
    if p.carried() == f.carried() { Ok(p) } else { Err(Error::Malformed("carries a write its own pruning drops")) }
}

fn decode_meta(cx: &mut Dec, r: Item, w: Item) -> Result<Meta, Error> {
    Ok(Meta { reset: cx.opt_level_stamp(r)?, w: cx.opt_level_stamp(w)? })
}

/// Bag or set elements into `out`; a set's value removals too (§3.2).
fn decode_elem_items(cx: &mut Dec, items: List, set: bool, out: &mut BTreeMap<Dot, Elem>, order: &mut Order) -> Result<(), Error> {
    for e in items {
        let a = as_array(e)?;
        let (d, r, f, gone) = match (a.tuple(), a.tuple()) {
            (Some([d, r, f]), _) => (d, r, f, None),
            (_, Some([d, r, f, g, v, seen])) => (d, r, f, Some((g, v, seen))),
            _ => return Err(Error::Malformed("element")),
        };
        let dot = cx.dot(d)?;
        order.next(cx, Eid::erased(dot.clone()))?;
        let reset = cx.opt_level_stamp(r)?;
        // a value removal: a set's, naming a reference and at least one part, its parts ascending and
        // apart (§3.3)
        let gone = match gone {
            Some((g, v, seen)) => {
                let stamp = cx.level_stamp(g)?;
                let value = v.to_value()?;
                if !set || !value.is_reference() {
                    return Err(Error::Malformed("value removal"));
                }
                let mut out: Vec<DotRange> = Vec::new();
                for x in as_array(seen)? {
                    let Some([first, n]) = as_array(x)?.tuple() else { return Err(Error::Malformed("value removal part")) };
                    let first = cx.dot(first)?;
                    let hi = match as_uint(n)? {
                        0 => None,
                        n => first.ctr.checked_add(n),
                    };
                    let Some(hi) = hi else { return Err(Error::Malformed("value removal part")) };
                    if out.last().is_some_and(|l| first <= l.first || (l.first.src == first.src && first.ctr <= l.hi)) {
                        return Err(Error::Malformed("value removal parts not ascending and apart"));
                    }
                    out.push(DotRange { first, hi });
                }
                if out.is_empty() {
                    return Err(Error::Malformed("value removal without a part"));
                }
                Some(crate::fragment::Removal { stamp, value, seen: out })
            }
            None => None,
        };
        let frag = opt_stamp_only(f, |x| cx.fragment(x))?.map(Box::new);
        // a set or bag element's value is one register (§3.2), written only by the element's
        // creation, so by its dot's source (§3.3)
        match frag.as_deref() {
            None | Some(Fragment::Register(Register { write: None, .. })) => {}
            Some(Fragment::Register(Register { write: Some(w), .. })) if w.stamp.dot.src == dot.src => {}
            Some(Fragment::Register(_)) => return Err(Error::Malformed("set or bag element value written by another source")),
            Some(_) => return Err(Error::Malformed("set or bag element not a register")),
        }
        if reset.is_none() && gone.is_none() && frag.as_deref().is_none_or(Fragment::is_empty) {
            return Err(Error::Malformed("record without a write"));
        }
        out.insert(dot, Elem { reset, frag, gone });
    }
    Ok(())
}

/// The fields of one field map or page of one into `out`.
fn decode_fields(cx: &mut Dec, page: Item, step: fn(u64) -> Step, out: &mut BTreeMap<u64, Fragment>, order: &mut Order) -> Result<(), Error> {
    let Some(mut m) = page.as_map() else { return Err(Error::Malformed("page is not a map")) };
    while let (Some(k), Some(f)) = (m.next(), m.next()) {
        let k = as_uint(k)?;
        order.field(k)?;
        cx.step(|| step(k));
        let f = cx.fragment(f);
        cx.step_done();
        out.insert(k, f?);
    }
    Ok(())
}

/// Map entry records into `m`.
fn decode_entries(cx: &mut Dec, items: List, m: &mut Map, order: &mut Order) -> Result<(), Error> {
    for e in items {
        // `[Dot, Ci?, R, Key?, Opt(Fragment)]`: a `Ci` is an int, an `R` an array
        let mut rest = as_array(e)?;
        let d = rest.next().ok_or(Error::Malformed("entry"))?;
        let ci = if rest.first().is_some_and(Item::is_int) { rest.next() } else { None };
        let (r, key, f) = match (rest.tuple(), rest.tuple()) {
            (Some([r, f]), _) => (r, None, f),
            (_, Some([r, k, f])) => (r, Some(k), f),
            _ => return Err(Error::Malformed("entry")),
        };
        let key = key.map(Item::to_value).transpose()?;
        let id = Eid::new(cx.dot(d)?, key.clone());
        order.next(cx, id.clone())?;
        let dot = &id.dot;
        let reset = cx.opt_level_stamp(r)?;
        cx.step(|| Step::Entry(id.clone()));
        let paged = cx.deferred();
        let frag = opt_stamp_only(f, |x| cx.fragment(x));
        // content left to its pages carries writes (a page is non-empty, its records hold some)
        let paged = cx.deferred() > paged;
        cx.step_done();
        let frag = frag?.map(Box::new);
        if let Some(k) = &key {
            check_value(cx, k)?;
        }
        // the creation: carried by a snapshot; implied in a writer's delta for an
        // entry created here (own dot in the range)
        let created = match ci {
            Some(_) if cx.kind() == DeltaKind::Writer => return Err(Error::Malformed("creation commit in a writer's delta")),
            Some(ci) => {
                let c = cx.stamp(ci)?;
                if c.dot.src != dot.src {
                    return Err(Error::Malformed("creation commit of another source"));
                }
                Some(Stamp::new(c.ts, dot.src.clone(), dot.ctr))
            }
            None if cx.kind() == DeltaKind::Writer && frag.is_some() && dot.src == *cx.own() && cx.range().contains(dot.ctr) => Some(Stamp::new(cx.ts(), dot.src.clone(), dot.ctr)),
            None => None,
        };
        if reset.is_none() && created.is_none() && !paged && frag.as_deref().is_none_or(Fragment::is_empty) {
            return Err(Error::Malformed("record without a write"));
        }
        // a dot's keyless record holds its removal alone: every other write carries the key (§5.6)
        if key.is_none() && (created.is_some() || paged || frag.is_some()) {
            return Err(Error::Malformed("keyless record holding more than a removal"));
        }
        m.index_id(&id);
        m.entries.insert(id, Entry { reset, frag, created });
    }
    Ok(())
}

/// While a root is decoded for streaming, a paged collection reached through steps is left
/// undecoded (true) and recorded with its link list (`stream`).
fn defer(cx: &mut Dec, v: Item, enc: Encoding) -> Result<bool, Error> {
    let depth = cx.depth;
    let Some((t, found)) = cx.streaming.as_mut().filter(|(t, _)| t.on) else { return Ok(false) };
    let Some(items) = v.as_list() else { return Ok(false) };
    if links(items)?.is_none() {
        return Ok(false);
    }
    let order = found.len();
    found.insert(t.path.clone(), crate::stream::Deferred { top: v.bytes().to_vec(), enc, depth, order });
    Ok(true)
}

fn decode_register(cx: &mut Dec, mut a: List, may_reset: bool) -> Result<Register, Error> {
    let (Some(_), Some(r)) = (a.next(), a.next()) else { return Err(Error::Malformed("register")) };
    let reset = cx.opt_level_stamp(r)?;
    if reset.is_some() && !may_reset {
        return Err(Error::Malformed("nested register with a reset"));
    }
    let write = match (a.is_empty(), a.tuple()) {
        (true, _) => None,
        (_, Some([s, v])) => {
            let v = v.to_value()?;
            check_value(cx, &v)?;
            Some(RegWrite { stamp: cx.level_stamp(s)?, value: v })
        }
        _ => return Err(Error::Malformed("register arity")),
    };
    Ok(Register { reset, write })
}

/// Decodes a fragment; `may_reset` where a register may carry a reset (root, a `Slots` slot).
pub(crate) fn decode_fragment(cx: &mut Dec, v: Item, may_reset: bool) -> Result<Fragment, Error> {
    // read depth counts across pages too (a page's fragments may hold paged arrays), so every
    // page level adds one; within a blob the CBOR depth bounds the recursion
    let up = head_depth(v.as_list().and_then(List::first).and_then(Item::as_uint).and_then(Encoding::from_id));
    if cx.depth + up > MAX_VALUE_DEPTH {
        return Err(Error::Malformed("fragment reads deeper than MAX_VALUE_DEPTH"));
    }
    cx.depth += up;
    let at = cx.streaming.as_mut().map(|(t, _)| t.enter());
    let r = decode_fragment_at(cx, v, may_reset);
    if let (Some(at), Some((t, _))) = (at, cx.streaming.as_mut()) {
        t.leave(at);
    }
    cx.depth -= up;
    let f = r?;
    if !derived_ok(&f) {
        return Err(Error::Malformed("write with a Derived stamp"));
    }
    Ok(f)
}

/// §3.3, §7: a text's embedded char created at `(ts, Derived(d), i)` is a copy of register
/// write `(ts, d)`'s embedding, which carries the reset that write implies: the effective reset
/// over it (`e` above `f`, the greatest reset on the way down, a `Slots` position's register
/// write included) is at least `(ts, d)`. So a copy prunes what the register write does, in a
/// join as in the held writes (§4.8 When).
fn embedded_under_reset(f: &Fragment, e: Option<Stamp>) -> bool {
    let under = |m: &Meta| max_opt(e.clone(), m.reset.clone());
    match f {
        Fragment::Register(_) | Fragment::Bag(_) | Fragment::Set(_) => true,
        Fragment::Struct(crate::fragment::Struct { meta, fields: m }) | Fragment::Enum(Enum { meta, payloads: m, .. }) => {
            let e = under(meta);
            m.values().all(|y| embedded_under_reset(y, e.clone()))
        }
        Fragment::Map(x) => {
            let e = under(&x.meta);
            x.entries.values().all(|en| en.frag.as_deref().is_none_or(|y| embedded_under_reset(y, max_opt(e.clone(), en.reset.clone()))))
        }
        Fragment::Seq(x) => {
            let e = under(&x.meta);
            x.elems().iter().all(|(d, el)| {
                let copy = el.created.as_ref().filter(|_| x.text && d.src.is_derived()).map(|(c, _)| Stamp { ts: c.ts, dot: d.origin().clone() });
                let nested = match &el.content {
                    crate::seq::SeqContent::Frag(y) => embedded_under_reset(y, max_opt(e.clone(), el.reset())),
                    _ => true,
                };
                nested && copy.is_none_or(|s| e.as_ref().is_some_and(|e| *e >= s))
            })
        }
        Fragment::Slots(x) => {
            let e = max_opt(max_opt(e, f.reset()), x.reg.as_ref().and_then(|r| r.write.as_ref()).map(|w| w.stamp.clone()));
            x.slots.values().all(|y| embedded_under_reset(y, e.clone()))
        }
    }
}

/// §3.3: only a text element's creation (and that creation as a position write) carries
/// a `Derived` stamp, and no position or flag write on an element of `Derived(d)` is stamped
/// with dot `d` (a dot is one write, §2.1: the register write's, whose embedding creates the
/// element, §7); checks the writes of `f`'s own level (nested fragments check their own).
pub(crate) fn derived_ok(f: &Fragment) -> bool {
    let ok = |s: Option<&Stamp>| !s.is_some_and(|s| s.dot.src.is_derived());
    let meta = |m: &Meta| ok(m.reset.as_ref()) && ok(m.w.as_ref());
    match f {
        Fragment::Register(r) => ok(r.reset.as_ref()) && ok(r.write.as_ref().map(|w| &w.stamp)),
        Fragment::Bag(Bag { meta: m, elems, .. }) => meta(m) && elems.values().all(|e| ok(e.reset.as_ref())),
        Fragment::Set(s) => meta(&s.meta) && s.elems.values().all(|e| ok(e.reset.as_ref()) && ok(e.gone.as_ref().map(|g| &g.stamp))),
        Fragment::Struct(x) => meta(&x.meta),
        Fragment::Enum(x) => meta(&x.meta) && ok(x.case.as_ref().map(|c| &c.stamp)),
        Fragment::Map(x) => meta(&x.meta) && x.entries.values().all(|e| ok(e.reset.as_ref()) && ok(e.created.as_ref())),
        Fragment::Seq(x) => {
            meta(&x.meta)
                && x.elems().iter().all(|(d, e)| {
                    let created = e.created.as_ref().map(|c| &c.0);
                    let theirs = |s: &Stamp| d.src.is_derived() && s.dot == *d.origin();
                    ok(e.deleted.as_ref().map(|d| &d.0)) && !e.deleted.as_ref().is_some_and(|f| theirs(&f.0)) && (x.text || ok(created)) && e.pos.iter().all(|(p, _, _)| (ok(Some(p)) || Some(p) == created) && !theirs(p))
                })
        }
        Fragment::Slots(_) => true,
    }
}

/// Collection `f` (empty) with `meta`, its items at `v` decoded or left for streaming (`defer`).
fn collection(cx: &mut Dec, mut f: Fragment, meta: Meta, v: Item) -> Result<Fragment, Error> {
    if let Some(m) = f.meta_mut() {
        *m = meta;
    }
    if !defer(cx, v, f.encoding())? {
        decode_position(cx, &mut f, v)?;
    }
    Ok(f)
}

fn decode_fragment_at(cx: &mut Dec, v: Item, may_reset: bool) -> Result<Fragment, Error> {
    let a = as_array(v)?;
    let id = as_uint(a.first().ok_or(Error::Malformed("empty fragment"))?)?;
    let enc = Encoding::from_id(id).ok_or(Error::UnknownEncoding(id))?;
    const ARITY: Error = Error::Malformed("fragment arity");
    Ok(match enc {
        Encoding::Register => Fragment::Register(decode_register(cx, a, may_reset)?),
        Encoding::Counter | Encoding::Max | Encoding::Min | Encoding::Set | Encoding::Struct | Encoding::Map | Encoding::List | Encoding::Text => {
            let Some([_, r, w, c]) = a.tuple() else { return Err(ARITY) };
            let f = Fragment::empty(enc).ok_or(Error::Malformed("bag"))?;
            let meta = decode_meta(cx, r, w)?;
            collection(cx, f, meta, c)?
        }
        Encoding::Enum => {
            let Some([_, r, w, k, c]) = a.tuple() else { return Err(ARITY) };
            let meta = decode_meta(cx, r, w)?;
            let case = opt_stamp_only(k, |c| {
                let c = as_array(c)?;
                match c.tuple() {
                    Some([s, id]) => Ok(CaseWrite { stamp: cx.level_stamp(s)?, case: as_uint(id)? }),
                    _ => Err(Error::Malformed("case")),
                }
            })?;
            collection(cx, Fragment::Enum(Enum { case, ..Enum::default() }), meta, c)?
        }
        Encoding::Slots => {
            let Some([_, reg, ms]) = a.tuple() else { return Err(ARITY) };
            if cx.kind() == DeltaKind::Writer {
                return Err(Error::Malformed("slots in a writer's delta"));
            }
            let reg = opt_stamp_only(reg, |r| match decode_fragment(cx, r, true)? {
                Fragment::Register(r) => Ok(r),
                _ => Err(Error::Malformed("slots: first slot is not a register")),
            })?;
            let mut slots = BTreeMap::new();
            let mut last: Option<Encoding> = None;
            for m in as_array(ms)? {
                let f = decode_fragment(cx, m, true)?;
                let e = f.encoding();
                if matches!(e, Encoding::Register | Encoding::Slots) || last.is_some_and(|l| e <= l) {
                    return Err(Error::Malformed("slots: unsorted, repeated or nested slots"));
                }
                last = Some(e);
                slots.insert(e, f);
            }
            if usize::from(reg.is_some()) + slots.len() < 2 {
                return Err(Error::Malformed("slots with fewer than two slots"));
            }
            // §7 Canonical form (§3.3): pruning changes nothing the wire carries (every
            // slot holds the register's embedding, none is empty or adds nothing to it, nothing
            // lies below the position's one reset; the chars of deleted embedded elements the
            // embedding restores are never carried, §3.2), so readers of an unjoined fragment
            // see what a join would; the pruned form is returned, so those chars are held again
            // as at a node that joined the register
            let pruned = crate::state::prune_slots(reg.clone(), slots.clone(), None, &mut crate::Changes::new());
            let mut carried = pruned.clone();
            carried.drop_deleted_chars();
            if carried != Fragment::Slots(Slots { reg, slots }) {
                return Err(Error::Malformed("slots not canonical: pruning changes it"));
            }
            pruned
        }
    })
}

pub(crate) fn nonce(v: Item) -> Result<[u8; NONCE_LEN], Error> {
    v.as_array().ok_or(Error::Malformed("nonce"))
}

/// Items `MAX_PAGE_ITEMS` counts in one value spanning `bytes` (§8): one per CBOR head (a tag and
/// its content apart), one more per byte of a text string; by heads alone, at most `bytes.len()`.
pub fn page_items(bytes: &[u8]) -> Result<usize, Error> {
    let mut n = 0usize;
    osis_base::visit_items(bytes, &LIMITS, &mut |_, major, arg| {
        let text = if major == osis_base::cbor::MAJOR_TEXT { usize::try_from(arg).unwrap_or(usize::MAX) } else { 0 };
        n = n.saturating_add(1).saturating_add(text);
    })?;
    Ok(n)
}

/// Bad input when a page or root counts more than `params.max_items` (§8), checked before
/// anything is decoded. The count never exceeds the bytes, so smaller blobs skip it.
pub(crate) fn check_items(bytes: &[u8], params: PageParams) -> Result<(), Error> {
    if bytes.len() > params.max_items && page_items(bytes)? > params.max_items {
        return Err(Error::Malformed("page or root above MAX_PAGE_ITEMS items"));
    }
    Ok(())
}

/// Decodes a delta (§3.2) against its header facts. The whole
/// fragment, pages joined in (`stream_delta` checks and yields it page by page).
pub fn decode_delta<'a>(bytes: &[u8], cx: &DeltaCtx, interner: &'a mut Interner, pages: Option<&'a mut dyn PageSource>) -> Result<Delta, Error> {
    let mut whole = crate::stream::Whole::default();
    let head = crate::stream::stream(bytes, cx, interner, pages, false, true, None, &mut |p| whole.add(p))?;
    Ok(Delta { nonce: head.nonce, fragment: whole.done() })
}

/// Decodes a snapshot delta (§8). The whole fragment, as
/// `decode_delta`.
pub fn decode_snapshot<'a>(bytes: &[u8], cx: &DeltaCtx, interner: &'a mut Interner, pages: Option<&'a mut dyn PageSource>) -> Result<Snapshot, Error> {
    let mut whole = crate::stream::Whole::default();
    let head = crate::stream::stream(bytes, cx, interner, pages, true, true, None, &mut |p| whole.add(p))?;
    Ok(Snapshot { nonce: head.nonce, fragment: whole.done(), frontiers: head.frontiers, absorbed: head.absorbed, facts: head.facts })
}

/// The entries of a root table (§3.2 `Sources`, `Commits`; §8 `Frontiers`, `Absorbed`,
/// `Facts`) written at `v`, in order, to `each`: inline, or paged like an element array (§8).
/// Memory: a page, and what `each` keeps.
fn table(cx: &mut Dec, v: Item, each: &mut dyn FnMut(&mut Dec, Item) -> Result<(), Error>) -> Result<(), Error> {
    match page_list(false, v)? {
        None => as_array(v)?.into_iter().try_for_each(|i| each(cx, i)),
        Some(top) => walk_tree(cx, top, &|_| true, &mut |cx, p, _| {
            leaf_ok(false, p.item())?;
            as_array(p.item())?.into_iter().try_for_each(|i| each(cx, i))
        }),
    }
}

/// `[nonce, Sources, Commits]` of a delta or snapshot root into `dec`.
pub(crate) fn root_tables(dec: &mut Dec, sources: Item, commits: Item) -> Result<(), Error> {
    table(dec, sources, &mut |d, i| d.add_source(i))?;
    let mut last = None;
    table(dec, commits, &mut |d, i| d.add_commit(i, &mut last))
}

/// A snapshot's `Frontiers`, `Absorbed` and `Facts` (§8): one frontier entry per `Session`
/// source of the table, in table order, 0 included (a source with no write in the fragment has
/// none, so an absent source is one the snapshot holds nothing of); one fact per `Commits` entry.
pub(crate) fn snapshot_tail(dec: &mut Dec, fr: Item, ab: Item, fa: Item) -> Result<(Frontiers, BTreeMap<osis_base::CommitId, osis_base::Tid>, crate::wire::Facts), Error> {
    let mut frontiers = Frontiers::default();
    // the table index after the last session source an entry named
    let mut at = 0usize;
    let next_session = |d: &Dec, from: usize| d.sources().skip(from).position(|s| matches!(s.kind(), SourceKind::Session(_))).map(|k| from + k);
    table(dec, fr, &mut |d, e| {
        let Some([i, c]) = as_array(e)?.tuple() else { return Err(Error::Malformed("frontier")) };
        let src = d.src(i)?;
        let want = next_session(d, at);
        if want.and_then(|k| d.sources().nth(k)) != Some(&src) {
            return Err(Error::Malformed("frontier entries not the fragment's session sources in order"));
        }
        at = want.map_or(at, |k| k + 1);
        frontiers.insert(&src, as_uint(c)?);
        Ok(())
    })?;
    if next_session(dec, at).is_some() {
        return Err(Error::Malformed("a session source of the fragment without a frontier entry"));
    }
    let mut absorbed = BTreeMap::new();
    table(dec, ab, &mut |_, e| {
        let Some([c, a]) = as_array(e)?.tuple() else { return Err(Error::Malformed("absorbed commit")) };
        let (Some(c), Some(a)) = (c.as_bytes(), a.as_tid()) else { return Err(Error::Malformed("absorbed commit")) };
        let c = <[u8; 32]>::try_from(c).map_err(|_| Error::Malformed("absorbed commit ID"))?;
        if absorbed.insert(osis_base::CommitId(c), a).is_some() {
            return Err(Error::Malformed("absorbed commit repeated"));
        }
        Ok(())
    })?;
    let mut facts = crate::wire::Facts::new();
    let mut k = 0usize;
    table(dec, fa, &mut |d, f| {
        d.add_fact(k, f, &absorbed, &mut facts)?;
        k += 1;
        Ok(())
    })?;
    if k != dec.commit_count() {
        return Err(Error::Malformed("facts not one per commit entry"));
    }
    Ok((frontiers, absorbed, facts))
}

#[cfg(test)]
mod tests_levels {
    use super::*;

    /// Links by count, each hash from a counter (a zero first byte one time in 256).
    struct Sink(u64);

    impl PageSink for Sink {
        fn put(&mut self, _: &[u8]) -> Result<Link, PageError> {
            self.0 += 1;
            let hash = osis_base::hash::hash(&self.0.to_le_bytes());
            Ok(Link { hash, blob: osis_base::BlobId(hash), suite: 1, key: [0; 32], salt: [0; 16] })
        }
    }

    /// spec/wire.md §6, notes/decode-bounds.md: the link levels hold at most a target's links or
    /// one open group per level, whatever the array's size: at 10^3, 10^4 and 10^5 leaf pages
    /// (4, 5 and 6 page levels at these parameters, leaves included) the most held is the levels
    /// times the larger of the two, and the levels grow by one per tenfold.
    #[test]
    fn link_levels_hold_a_page_per_level() {
        let params = PageParams { target: 1500, fanout: 8, ..PageParams::FORMAT };
        let per_level = params.fanout.max(params.target / 100);
        let mut depths = Vec::new();
        for n in [1_000u64, 10_000, 100_000] {
            let mut sink = Sink(0);
            let mut levels = Levels::default();
            let mut most = 0;
            for _ in 0..n {
                let l = sink.put(&[]).unwrap();
                levels.push(0, l, params, &mut sink).unwrap();
                most = most.max(levels.0.iter().map(|x| x.links.len()).sum::<usize>());
            }
            let depth = levels.0.len();
            assert!(most <= depth * per_level, "n = {n}: {most} links held at {depth} levels");
            let mut out = Vec::new();
            levels.finish(params, &mut sink, &mut out).unwrap();
            assert!(out.len() <= params.target);
            depths.push(depth);
        }
        assert_eq!(depths, [4, 5, 6], "a level per tenfold");
    }

    /// spec/wire.md §6, the grind: a writer who knows the dedup secret can make every link hash
    /// begin with a zero byte, closing every group at two links. At the format's sizes the tree
    /// is then binary below a root list of a target's links: link levels about log2(leaves /
    /// root links), so a point read or a sync's page discovery takes that many link pages more
    /// (at 2^16 leaf pages, 1 GiB at least, 8), and link pages number about the leaves (each a
    /// few hundred bytes against a leaf page's 16 KiB at least).
    #[test]
    fn a_grinding_writer_gets_a_binary_tree() {
        let params = PageParams::FORMAT;
        let one = links_len(&[Sink(0).put(&[]).unwrap()]) - head_len(1);
        let root = params.target / one;
        for n in [1usize << 10, 1 << 16] {
            let mut sink = Biased { zero: 1.0, ..Biased::default() };
            let mut levels = Levels::default();
            for i in 0..n as u64 {
                let l = sink.put(&i.to_le_bytes()).unwrap();
                levels.push(0, l, params, &mut sink).unwrap();
            }
            let mut out = Vec::new();
            levels.finish(params, &mut sink, &mut out).unwrap();
            let link_pages = sink.pages.len() - n;
            let depth = link_depth(&out, &sink);
            let bound = (n as f64 / root as f64).log2().ceil() as usize + 1;
            assert!(depth <= bound && depth + 1 >= bound && link_pages < n, "n = {n}: {depth} link levels (bound {bound}), {link_pages} link pages");
        }
    }

    /// The link levels under root list `out` in `sink`: link pages followed down from the
    /// root's first link.
    fn link_depth(out: &[u8], sink: &Biased) -> usize {
        let first = |b: &[u8]| match osis_base::decode(b, &osis_base::Limits::DEFAULT) {
            Ok(Value::List(items)) => items.first().and_then(|x| if let Value::Link(l) = x { Some(**l) } else { None }),
            _ => None,
        };
        let (mut at, mut d) = (first(out), 0);
        while let Some(p) = at.and_then(|l| sink.by.get(&l.hash)) {
            match first(p) {
                Some(l) => (at, d) = (Some(l), d + 1),
                None => break,
            }
        }
        d
    }

    /// Content-addressed links whose hash begins with a zero byte for about one plaintext in
    /// `1 / zero` (the node rule's cut), so groups close by hash as often as by count.
    #[derive(Default)]
    struct Biased {
        zero: f64,
        pages: Vec<Vec<u8>>,
        by: std::collections::HashMap<[u8; 32], Vec<u8>>,
    }

    impl PageSink for Biased {
        fn put(&mut self, p: &[u8]) -> Result<Link, PageError> {
            self.pages.push(p.to_vec());
            let mut hash = osis_base::hash::hash(p);
            hash[0] = if f64::from(hash[1]) < self.zero * 256.0 { 0 } else { 1 };
            self.by.insert(hash, p.to_vec());
            Ok(Link { hash, blob: osis_base::BlobId(hash), suite: 1, key: [0; 32], salt: [0; 16] })
        }
    }

    /// The pages under root list `out` in `sink`: each page's place, its links if a link page,
    /// and the index of the link page holding it (`None`: the root list).
    fn tree_pages(out: &[u8], sink: &Biased) -> Vec<(TreePlace, Option<Vec<Link>>, Option<usize>)> {
        let links = |b: &[u8]| match osis_base::decode(b, &osis_base::Limits::DEFAULT) {
            Ok(Value::List(items)) => items.iter().map(|x| if let Value::Link(l) = x { Some(**l) } else { None }).collect::<Option<Vec<Link>>>(),
            _ => None,
        };
        let top = links(out).unwrap();
        let mut todo: Vec<(Link, TreePlace, Option<usize>)> = top.iter().enumerate().map(|(i, l)| (*l, TreePlace::of(None, i, top.len()), None)).collect();
        let mut pages = Vec::new();
        while let Some((l, at, up)) = todo.pop() {
            let inner = links(&sink.by[&l.hash]);
            if let Some(inner) = &inner {
                todo.extend(inner.iter().enumerate().map(|(i, x)| (*x, TreePlace::of(Some(at), i, inner.len()), Some(pages.len()))));
            }
            pages.push((at, inner, up));
        }
        pages
    }

    /// spec/wire.md §6, page by page: no tree the encoder builds is ever refused, whatever order
    /// its pages arrive in and whichever of them a reader holds (a page is placed once the link
    /// page naming it is held, as sync's walk and the decoder meet it): fan-outs 2, 3, 4 and 7,
    /// groups closing by hash and by count, trees to 6 levels or more, random arrival orders, some
    /// held whole and some with random subtrees never delivered.
    #[test]
    fn honest_trees_pass_in_any_order_and_subset() {
        let one = links_len(&[Sink(0).put(&[]).unwrap()]) - head_len(1);
        let mut r = crdt_model::r#gen::Rng(7);
        let (mut deepest, mut partial) = (0, 0);
        for zero in [0.0, 0.5, 1.0] {
            for fanout in [2, 3, 4, 7] {
                for fit in [0, 1, 3] {
                    let params = PageParams { target: head_len(fit as u64) + fit * one, fanout, ..PageParams::FORMAT };
                    for n in (1..=12).chain([40, 100, 257, 600]) {
                        let mut sink = Biased { zero, ..Biased::default() };
                        let mut levels = Levels::default();
                        for i in 0..n as u64 {
                            let l = sink.put(&i.to_le_bytes()).unwrap();
                            levels.push(0, l, params, &mut sink).unwrap();
                        }
                        let mut out = Vec::new();
                        levels.finish(params, &mut sink, &mut out).unwrap();
                        let pages = tree_pages(&out, &sink);
                        deepest = deepest.max(pages.iter().map(|p| p.0.depth).max().unwrap_or(0));
                        let mut below = vec![Vec::new(); pages.len()];
                        for (j, p) in pages.iter().enumerate() {
                            if let Some(i) = p.2 {
                                below[i].push(j);
                            }
                        }
                        for trial in 0..6 {
                            // half the trials hold everything; the others drop each page with
                            // its subtree one time in five
                            let whole = trial % 2 == 0;
                            let mut tree = LinkTree::new(params);
                            let mut ready: Vec<usize> = (0..pages.len()).filter(|i| pages[*i].2.is_none()).collect();
                            let mut placed = 0;
                            while !ready.is_empty() {
                                let i = ready.swap_remove(r.below(ready.len()));
                                if !whole && r.chance(1, 5) {
                                    continue;
                                }
                                let (at, inner, _) = &pages[i];
                                let got = match inner {
                                    Some(ls) => tree.link_page(*at, ls.len()),
                                    None => tree.leaf(*at),
                                };
                                if let Err(e) = got {
                                    panic!("zero {zero}, fanout {fanout}, fit {fit}, n {n}, trial {trial}: page at {at:?} refused: {e}");
                                }
                                placed += 1;
                                ready.extend(&below[i]);
                            }
                            if whole {
                                assert_eq!(placed, pages.len());
                            } else if placed < pages.len() {
                                partial += 1;
                            }
                        }
                    }
                }
            }
        }
        assert!(deepest >= 6 && partial > 100, "deep trees: {deepest} levels; partial holdings: {partial}");
    }

    /// spec/wire.md §6: each clause of `LinkTree` at its bound, accepted on one side and refused
    /// one step past it (fan-out 4).
    #[test]
    fn link_tree_clauses_at_their_bounds() {
        let params = PageParams { fanout: 4, ..PageParams::FORMAT };
        let fresh = || LinkTree::new(params);
        // the root list's first of two links: not last, not sole; its last: last
        let (inner, last) = (TreePlace::of(None, 0, 2), TreePlace::of(None, 1, 2));
        let sole = TreePlace::of(None, 0, 1);
        let ok = |at, n| fresh().link_page(at, n).is_ok();
        assert!(ok(last, 4) && !ok(last, 5), "fan-out");
        assert!(ok(inner, 2) && !ok(inner, 1) && ok(last, 1), "one link in the last page of a level alone");
        assert!(ok(sole, 2) && !ok(sole, 1), "one link on a level of one page");
        assert!(!ok(TreePlace::of(Some(sole), 0, 1), 1) && ok(TreePlace::of(Some(last), 0, 1), 1), "alone below a sole path");
        // leaves at one depth, below every link page, in either order
        let (d1, d2, d3) = (last, TreePlace::of(Some(last), 0, 1), TreePlace::of(Some(TreePlace::of(Some(last), 0, 1)), 0, 1));
        let mut t = fresh();
        assert!(t.link_page(d1, 1).is_ok() && t.leaf(d2).is_ok() && t.leaf(d2).is_ok() && t.leaf(d3).is_err(), "leaves at two depths");
        let mut t = fresh();
        assert!(t.leaf(d3).is_ok() && t.leaf(d2).is_err(), "a shallower leaf after a deeper one");
        let mut t = fresh();
        assert!(t.leaf(d2).is_ok() && t.link_page(d1, 1).is_ok() && t.link_page(d2, 1).is_err(), "a link page at a leaf's depth");
        let mut t = fresh();
        assert!(t.link_page(d2, 1).is_ok() && t.leaf(d2).is_err() && t.leaf(d3).is_ok(), "a leaf at a link page's depth");
    }
}
