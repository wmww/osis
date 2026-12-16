//! Hand-built cases of join, read, undo and paging rules (spec/crdt.md §5.6, §7, §8, §9, spec/history.md §14).

use crate::codec::{decode_snapshot, encode_snapshot};
use crate::fragment::{Bag, BagKind, Elem, Encoding, Fragment, Meta, RegWrite, Register, Slots};
use crate::ops::{Writer, create, diff};
use crate::page::{MemoryPages, PageParams, PageSink};
use crate::stamp::{CounterRange, Dot, Interner, Source, Stamp};
use crate::testutil::{TyView, joined, node, snapshot, ts};
use crate::undo::{Undone, undo};
use crate::view::{AnyView, View};
use crate::wire::{DeltaCtx, DeltaKind};
use crdt_model::ops::Ty;
use osis_base::{ChunkParams, Link, Value};
use std::borrow::Cow;
use std::collections::BTreeMap;

fn st(t: u64, n: u8, c: u64) -> Stamp {
    Stamp { ts: ts(t << 16), dot: Dot::new(node(n), c) }
}
fn reg(s: Stamp, v: i64) -> Register {
    Register { reset: None, write: Some(RegWrite { stamp: s, value: Value::Int(v) }) }
}

/// §7: a `Slots` that arrives without the register's embedding (a snapshot) is embedded on join,
/// whatever the receiver held.
#[test]
fn unembedded_slots_are_embedded() {
    let c = st(20, 2, 1);
    let counter = Fragment::Bag(Bag {
        kind: BagKind::Counter,
        meta: Meta::default(),
        elems: BTreeMap::from([(c.dot.clone(), Elem { reset: None, frag: Some(Box::new(Fragment::Register(reg(c.clone(), 3)))), gone: None })]),
    });
    let snap = Fragment::Slots(Slots { reg: Some(reg(st(10, 1, 1), 5)), slots: BTreeMap::from([(Encoding::Counter, counter)]) });
    let mut x = Fragment::default();
    x.join(snap.clone());
    let mut y = Fragment::Register(reg(st(5, 3, 1), 1));
    y.join(snap);
    assert_eq!(x.read(), Some(Value::Int(8)));
    assert_eq!(x, y);
}

/// A writer's view of `map<struct{1}, int>`: keys project by dropping fields other than 1.
#[derive(Clone, Copy)]
struct OldKeys(u8);
impl View for OldKeys {
    fn encoding(&self) -> Option<Encoding> {
        Some(if self.0 == 0 { Encoding::Map } else { Encoding::Register })
    }
    fn project<'a>(&self, v: &'a Value) -> Option<Cow<'a, Value>> {
        match (self.0, v) {
            (1, Value::Map(m)) => Some(Cow::Owned(Value::Map(m.iter().filter(|(k, _)| **k == Value::Int(1)).map(|(k, v)| (k.clone(), v.clone())).collect()))),
            _ => Some(Cow::Borrowed(v)),
        }
    }
    fn field(&self, _: u64) -> Option<Self> {
        None
    }
    fn field_default(&self, _: u64) -> Option<Value> {
        None
    }
    fn case(&self, _: u64) -> Option<Self> {
        None
    }
    fn element(&self) -> Option<Self> {
        Some(OldKeys(2))
    }
    fn key(&self) -> Option<Self> {
        Some(OldKeys(1))
    }
}

/// §5.6, §9: a diff through a view that projects keys writes the stored (immutable) key, into
/// every stored key the view merges.
#[test]
fn map_diff_keeps_stored_keys() {
    let key = |b: i64| Value::Map([(Value::Int(1), Value::Int(1)), (Value::Int(2), Value::Int(b))].into_iter().collect());
    let short = Value::Map([(Value::Int(1), Value::Int(1))].into_iter().collect());
    let node = node(1);
    let mut w = Writer::new(ts(1 << 16), node.clone(), 1);
    let base = Value::Map([(key(2), Value::Int(0)), (key(3), Value::Int(0))].into_iter().collect());
    let mut s = create(&mut w, &AnyView, &base).unwrap();
    let mut w2 = Writer::new(ts(2 << 16), node, 10);
    let d = diff(&mut w2, Some(&s), &OldKeys(0), &Value::Map([(short, Value::Int(7))].into_iter().collect())).unwrap().unwrap();
    let Fragment::Map(m) = &d else { panic!("map") };
    let keys: Vec<Option<Value>> = m.entries.keys().map(|id| id.key().cloned()).collect();
    assert_eq!(keys, vec![Some(key(2)), Some(key(3))]);
    s.join(d);
    assert_eq!(s.read(), Some(Value::Map([(key(2), Value::Int(7)), (key(3), Value::Int(7))].into_iter().collect())));
}

/// spec/history.md §14: redo (undo of an undo) of a counter contribution re-adds it.
#[test]
fn bag_redo() {
    let view = TyView(Ty::Counter);
    let node = node(1);
    let mut w = Writer::new(ts(10 << 16), node.clone(), 1);
    let s0 = create(&mut w, &view, &Value::Int(5)).unwrap();
    let mut wu = Writer::new(ts(20 << 16), node.clone(), 2);
    let u1 = undo(&mut wu, &Undone { delta: &s0, source: &node, range: CounterRange { lo: 1, hi: 2 } }, &s0, &Fragment::default(), &view).unwrap().unwrap();
    let s1 = joined(&s0, &u1);
    assert_eq!(s1.read(), None, "absent before (spec/history.md §14)");
    let mut wr = Writer::new(ts(30 << 16), node.clone(), 3);
    let redo = undo(&mut wr, &Undone { delta: &u1, source: &node, range: wu.range() }, &s1, &s0, &view).unwrap().unwrap();
    let s2 = joined(&s1, &redo);
    assert_eq!(s2.read(), Some(Value::Int(5)));
}

// ---- page expansion and paging shape (§8, spec/wire.md §6)

const SMALL: PageParams = PageParams { target: 2000, cut: ChunkParams { min: 128, max: 1024, mask_bits: 6 }, fanout: 8, ..PageParams::FORMAT };

fn scx() -> DeltaCtx {
    DeltaCtx { ts: ts(1 << 40), own: node(250), range: CounterRange::EMPTY, kind: DeltaKind::Snapshot }
}

/// A snapshot whose root set's element array is `elems`: hand-built bytes. Its one other
/// commit (index 1: source 1 at wall 5, its frontier 0) stamps the elements' resets.
fn snapshot_with(elems: Value) -> Vec<u8> {
    let l = Value::List;
    let source = Value::Bytes([[0; 14].as_slice(), &[1], &[0; 16]].concat());
    let commits = l(vec![l(vec![Value::Int(1), Value::Int(5), Value::Int(0), Value::Int(1)])]);
    let frontiers = l(vec![l(vec![Value::Int(1), Value::Int(0)])]);
    let facts = crate::testutil::narrowest_facts(&commits);
    osis_base::encode(&l(vec![Value::Bytes(vec![0; 16]), l(vec![source]), commits, l(vec![Value::Int(6), l(vec![]), l(vec![]), elems]), frontiers, l(vec![]), facts]))
}

fn rejects(bytes: &[u8], pages: &mut MemoryPages, why: &str) {
    let e = decode_snapshot(bytes, &scx(), &mut Interner::new(), Some(pages)).unwrap_err();
    assert!(e.to_string().contains(why), "{e}");
}

/// A set element record of the snapshotter's own source holding only its reset.
fn element(i: i64) -> Value {
    Value::List(vec![Value::Int(i), Value::List(vec![Value::Int(1)]), Value::List(vec![])])
}

#[test]
fn paging_rejections() {
    let mut pages = MemoryPages::with_params(SMALL);
    let page = pages.put(&osis_base::encode(&Value::List(vec![element(1)]))).unwrap();
    // a paged array below the threshold
    rejects(&snapshot_with(Value::List(vec![Value::link(page)])), &mut pages, "not canonical");
    // links mixed with elements
    rejects(&snapshot_with(Value::List(vec![Value::link(page), element(2)])), &mut pages, "mixed");
    // one page linked twice
    rejects(&snapshot_with(Value::List(vec![Value::link(page), Value::link(page)])), &mut pages, "twice");
    // link pages where the array would not page: a level of one link page of one link
    let inner = pages.put(&osis_base::encode(&Value::List(vec![Value::link(page)]))).unwrap();
    let outer = pages.put(&osis_base::encode(&Value::List(vec![Value::link(inner)]))).unwrap();
    rejects(&snapshot_with(Value::List(vec![Value::link(outer)])), &mut pages, "one link page of one link");
    // a link page of two leaves where the array would not page (the tree rule allows it)
    let p2 = pages.put(&osis_base::encode(&Value::List(vec![element(3)]))).unwrap();
    let two = pages.put(&osis_base::encode(&Value::List(vec![Value::link(page), Value::link(p2)]))).unwrap();
    rejects(&snapshot_with(Value::List(vec![Value::link(two)])), &mut pages, "not canonical");
    // a link page above the fan-out
    let many: Vec<Link> = (0..9).map(|i| pages.put(&osis_base::encode(&Value::List(vec![element(10 + i)]))).unwrap()).collect();
    let wide = pages.put(&osis_base::encode(&Value::List(many.into_iter().map(Value::link).collect()))).unwrap();
    rejects(&snapshot_with(Value::List(vec![Value::link(wide)])), &mut pages, "fan-out");
}

/// Counts the pages a decode fetches.
struct Counting<'p> {
    inner: &'p mut MemoryPages,
    fetched: usize,
}

impl crate::page::PageSource for Counting<'_> {
    fn get(&mut self, l: &Link) -> Result<Vec<u8>, crate::PageError> {
        self.fetched += 1;
        self.inner.get(l)
    }
    fn params(&self) -> PageParams {
        crate::page::PageSource::params(&*self.inner)
    }
}

/// §8, spec/wire.md §6, §12: a link tree decodes within what its author delivered, each hostile
/// shape refused at the first page the tree rule (`LinkTree`) cannot place: a chain of
/// single-link link pages 10,000 deep at its first page (a level of one page of one link), a
/// leaf beside a link page either way round at the second depth met, a link page of one link
/// before its level's last at that page, a page reached twice (a diamond) at the second link to
/// it, a right spine of single-link pages under a full left page at the left page's leaves.
#[test]
fn hostile_link_trees_are_bounded_by_their_pages() {
    let mut pages = MemoryPages::with_params(SMALL);
    let leaf = |pages: &mut MemoryPages, i: i64| pages.put(&osis_base::encode(&Value::List(vec![element(i)]))).unwrap();
    let link_page = |pages: &mut MemoryPages, ls: &[Link]| pages.put(&osis_base::encode(&Value::List(ls.iter().copied().map(Value::link).collect()))).unwrap();
    let decode = |root: Value, pages: &mut MemoryPages| {
        let mut c = Counting { inner: pages, fetched: 0 };
        let e = decode_snapshot(&snapshot_with(root), &scx(), &mut Interner::new(), Some(&mut c)).unwrap_err();
        (e.to_string(), c.fetched)
    };
    // a chain 10,000 deep over one leaf
    let mut top = leaf(&mut pages, 1);
    for _ in 0..10_000 {
        top = link_page(&mut pages, &[top]);
    }
    let (e, fetched) = decode(Value::List(vec![Value::link(top)]), &mut pages);
    assert!(e.contains("one link page of one link") && fetched == 1, "{e}, {fetched}");
    // a leaf beside a link page, either way round
    let (a, b, c) = (leaf(&mut pages, 2), leaf(&mut pages, 3), leaf(&mut pages, 4));
    let lp = link_page(&mut pages, &[b]);
    let (e, fetched) = decode(Value::List(vec![Value::link(a), Value::link(lp)]), &mut pages);
    assert!(e.contains("different depths") && fetched == 2, "{e}, {fetched}");
    let lp2 = link_page(&mut pages, &[c]);
    let a2 = leaf(&mut pages, 5);
    let (e, fetched) = decode(Value::List(vec![Value::link(lp2), Value::link(a2)]), &mut pages);
    assert!(e.contains("not closed by the tree-node rule") && fetched == 1, "{e}, {fetched}");
    // full groups (the fan-out, 8) over leaves, none closing early by hash
    let mut n = 100;
    let mut full = |pages: &mut MemoryPages| -> Vec<Link> {
        let mut out = Vec::new();
        while out.len() < 8 {
            let l = leaf(pages, n);
            n += 1;
            if out.is_empty() || l.hash[0] != 0 {
                out.push(l);
            }
        }
        out
    };
    // a diamond: two link pages naming one leaf
    let mut g = full(&mut pages);
    let (l1, l2) = (link_page(&mut pages, &g), link_page(&mut pages, &[g.pop().unwrap()]));
    let (e, fetched) = decode(Value::List(vec![Value::link(l1), Value::link(l2)]), &mut pages);
    assert!(e.contains("twice") && fetched == 10, "{e}, {fetched}");
    // a right spine: a full left page, then single-link pages down the last path; refused at the
    // spine's first page lying at the left page's leaves' depth
    let lefts = full(&mut pages);
    let left = link_page(&mut pages, &lefts);
    let mut spine = leaf(&mut pages, 1000);
    for _ in 0..50 {
        spine = link_page(&mut pages, &[spine]);
    }
    let (e, fetched) = decode(Value::List(vec![Value::link(left), Value::link(spine)]), &mut pages);
    assert!(e.contains("different depths") && fetched == 11, "{e}, {fetched}");
}

/// §8, spec/wire.md §6: a full check (`Dec::checking`) refuses a tree for a held page the rule
/// cannot place even with a page before it missing, so a commit sync stopped fetching (its walk
/// refused that tree) is refused, not left waiting for pages nobody fetches; a decode-only read
/// stops at the missing page.
#[test]
fn a_refused_page_past_a_missing_one_refuses_the_tree() {
    let mut pages = MemoryPages::with_params(SMALL);
    let missing = MemoryPages::with_params(SMALL).put(&osis_base::encode(&Value::List(vec![element(1)]))).unwrap();
    let a = pages.put(&osis_base::encode(&Value::List(vec![element(2)]))).unwrap();
    let one = pages.put(&osis_base::encode(&Value::List(vec![Value::link(a)]))).unwrap();
    let b = pages.put(&osis_base::encode(&Value::List(vec![element(3)]))).unwrap();
    let root = snapshot_with(Value::List(vec![Value::link(missing), Value::link(one), Value::link(b)]));
    rejects(&root, &mut pages, "not closed by the tree-node rule");
    let only_missing = snapshot_with(Value::List(vec![Value::link(missing), Value::link(b)]));
    let e = decode_snapshot(&only_missing, &scx(), &mut Interner::new(), Some(&mut pages)).unwrap_err();
    assert!(matches!(e, crate::Error::Page(crate::PageError::Missing)), "{e}");
    let e = crate::stream_checked(crate::Checked::verified(&root), &scx(), &mut Interner::new(), Some(&mut pages), &mut |_| Ok(())).unwrap_err();
    assert!(matches!(e, crate::Error::Page(crate::PageError::Missing)), "decode-only: {e}");
}

/// A valid paged snapshot still decodes after the expansion limits.
#[test]
fn paging_limits_accept_valid() {
    let mut s = Fragment::default();
    for i in 0..400u64 {
        let mut w = Writer::new(ts(1 << 16), node(1), 1 + i);
        s.join(create(&mut w, &AnyView, &Value::Set([Value::Str(format!("item {i}"))].into_iter().collect())).unwrap());
    }
    let mut pages = MemoryPages::with_params(SMALL);
    let snap = snapshot(&s);
    let bytes = encode_snapshot(&snap, &scx(), Some(&mut pages)).unwrap();
    assert_eq!(decode_snapshot(&bytes, &scx(), &mut Interner::new(), Some(&mut pages)).unwrap().fragment, s);
}

/// spec/history.md §14 (read as it did just before that commit): undo steps back through repeated writes of one register:
/// once the second write is undone the register reads the first value again, so undoing the
/// first writes the value before it; redo steps forward again. Another writer's value in
/// between stops the chain (the register no longer reads what the first write wrote).
#[test]
fn register_undo_chain() {
    let view = TyView(Ty::Register);
    let me = node(1);
    let write = |t: u64, n: u8, lo: u64, v: i64| {
        let mut w = Writer::new(ts(t << 16), node(n), lo);
        let f = create(&mut w, &view, &Value::Int(v)).unwrap();
        (f, w.range())
    };
    // undo of `d` (written in `range` by `src`) against `cur`, with the pre-commit `before`
    let undo_of = |t: u64, lo: u64, d: &Fragment, src: &Source, range: CounterRange, cur: &Fragment, before: &Fragment| {
        let mut w = Writer::new(ts(t << 16), me.clone(), lo);
        undo(&mut w, &Undone { delta: d, source: src, range }, cur, before, &view).unwrap()
    };
    let (c0, _) = write(5, 1, 1, 0);
    let (c1, r1) = write(10, 1, 2, 1);
    let (c2, r2) = write(20, 1, 3, 2);
    let mut s = c0.clone();
    let s0 = s.clone();
    s.join(c1.clone());
    let s1 = s.clone();
    s.join(c2.clone());
    let s2 = s.clone();
    let u2 = undo_of(30, 4, &c2, &me, r2, &s, &s1).unwrap();
    s.join(u2.clone());
    assert_eq!(s.read(), Some(Value::Int(1)));
    let s3 = s.clone();
    let u1 = undo_of(40, 5, &c1, &me, r1, &s, &s0).unwrap();
    s.join(u1.clone());
    assert_eq!(s.read(), Some(Value::Int(0)));
    // redo: undo of the undo of the first write (it wins), then of the second's (chained)
    let ru1 = undo_of(50, 6, &u1, &me, CounterRange { lo: 5, hi: 6 }, &s, &s3).unwrap();
    s.join(ru1.clone());
    assert_eq!(s.read(), Some(Value::Int(1)));
    let ru2 = undo_of(60, 7, &u2, &me, CounterRange { lo: 4, hi: 5 }, &s, &s2).unwrap();
    s.join(ru2);
    assert_eq!(s.read(), Some(Value::Int(2)));
    // another writer's 5 between the two writes: undoing the second restores 5, and the first
    // one's undo then writes nothing
    let (b, _) = write(15, 2, 1, 5);
    let mut s = c0;
    s.join(c1.clone());
    s.join(b);
    let sb = s.clone();
    s.join(c2.clone());
    let u2 = undo_of(30, 4, &c2, &me, r2, &s, &sb).unwrap();
    s.join(u2.clone());
    assert_eq!(s.read(), Some(Value::Int(5)));
    assert_eq!(undo_of(40, 5, &c1, &me, r1, &s, &s0), None);
}

/// §4.1 copy order, §5.6: copies of one map entry creation with differing keys, and of one text
/// creation with differing chars, join alike in both orders: the greater key (a map write's key
/// is its own value, compared first, so equal payloads show one key), the greater char; a forged
/// copy of another's write inside a snapshot (ephemeral security review M3) the greater value.
#[test]
fn same_stamp_copies_converge() {
    let src = node(3);
    let mk = |v: Value| create(&mut Writer::new(ts(1 << 16), src.clone(), 1), &AnyView, &v).unwrap();
    let m = |k: i64| Value::Map([(Value::Int(k), Value::Int(9))].into_iter().collect());
    // `a` joined with `b`, and `b` with `a`
    let orders = |a: Fragment, b: Fragment| (joined(&a, &b), joined(&b, &a));
    for (a, b, want) in [
        // one write under two keys: its copy carrying the greater key
        (mk(m(1)), mk(m(2)), Some(Value::Map([(Value::Int(2), Value::Int(9))].into_iter().collect()))),
        (mk(Value::Str("alice".into())), mk(Value::Str("forged".into())), Some(Value::Str("forged".into()))),
    ] {
        let (x, y) = orders(a, b);
        assert_eq!(x, y);
        assert_eq!(x.read(), want);
    }
    // links as keys: equal as `Value`s (by hash), copies by their bytes
    let link = |b: u8| Value::link(Link { hash: [9; 32], blob: osis_base::BlobId([b; 32]), suite: 1, key: [b; 32], salt: [0; 16] });
    let (a, b) = (mk(Value::Map([(link(1), Value::Int(9))].into_iter().collect())), mk(Value::Map([(link(2), Value::Int(9))].into_iter().collect())));
    let (x, y) = orders(a, b);
    let bytes = |f: &Fragment| osis_base::cbor::encode(&f.read().unwrap());
    assert_eq!(bytes(&x), bytes(&y), "link keys join by bytes");
    let t = |s: &str| create(&mut Writer::new(ts(1 << 16), src.clone(), 1), &TyView(Ty::Text), &Value::Str(s.into())).unwrap();
    let (a, b) = (t("abc"), t("xb"));
    let (x, y) = orders(a, b);
    assert_eq!(x, y);
    assert_eq!(x.read(), Some(Value::Str("xbc".into())), "per element: the greater char");
}

/// spec/validity.md §4 A delta's writes count while it is valid, spec/crdt.md §7: an un-merge at a `Slots` position whose register is older than
/// a map slot's entry creation keeps that creation for the join (the slot is not judged below
/// the register's embedding while it holds a creation another body's content needs).
#[test]
fn slots_unmerge_keeps_slot_creation() {
    use crate::fragment::{Entry, Map};
    let (a, b) = (st(2, 1, 1), st(3, 2, 1));
    let k = Value::Str("k".into());
    let inner = |created: Option<Stamp>| {
        let e = Entry { reset: None, frag: Some(Box::new(Fragment::Register(reg(b.clone(), 7)))), created };
        Fragment::Map(Map::new(Meta::default(), BTreeMap::from([(crate::fragment::Eid::new(a.dot.clone(), Some(k.clone())), e)])))
    };
    let mut full = Fragment::default();
    full.join(Fragment::Slots(Slots { reg: Some(reg(st(1, 3, 1), 5)), slots: BTreeMap::from([(Encoding::Map, inner(Some(a.clone())))]) }));
    assert!(matches!(full, Fragment::Slots(_)), "{full:?}");
    let bdelta = inner(None);
    let mut stripped = full.clone();
    stripped.remove_writes(&|d| d.src == b.dot.src);
    assert!(matches!(&stripped, Fragment::Slots(s) if s.slots.contains_key(&Encoding::Map)), "{stripped:?}");
    let mut un = stripped.clone();
    un.remove_writes(&|d| d.src == node(4));
    assert_eq!(un, stripped, "nothing of the fourth author");
    for (name, x) in [("stripped", stripped), ("stripped, un-merged", un)] {
        let y = joined(&bdelta, &x);
        assert_eq!(y, full, "{name}");
    }
}

/// §5.7 Join and Live, §4.1: copies of one text creation under other `ts` (a forged copy) beside
/// an undelete carrying another char. The undelete's char rides its flag write and is what the
/// undeleted element shows, the creation's goes with the greater creation, so every order reads
/// alike: the undelete's 'y', whatever creation char is held; a reset that prunes the lesser
/// creation first changes nothing.
#[test]
fn forged_creation_ts_undelete_char() {
    use crate::seq::{Anchor, Seq, SeqContent, SeqElem};
    let d = Dot::new(node(5), 1);
    let s1 = Stamp { ts: ts(1 << 16), dot: d.clone() };
    let s2 = Stamp { ts: ts(2 << 16), dot: d.clone() };
    let mk = |e: SeqElem| Fragment::Seq(Seq::new(true, Meta::default(), BTreeMap::from([(d.clone(), e)])));
    let made = |s: &Stamp, c: Option<char>| mk(SeqElem { created: Some((s.clone(), Anchor::Head)), content: c.map_or(SeqContent::None, SeqContent::Char), pos: vec![(s.clone(), Anchor::Head, None)], ..SeqElem::bare() });
    let (a, c) = (made(&s1, Some('x')), made(&s2, Some('w')));
    let b = mk(SeqElem { undel: Some('y'), deleted: Some((st(3, 9, 1), false)), ..SeqElem::bare() });
    all_orders(&[a.clone(), b.clone(), c.clone()], Some(Value::Str("y".into())));
    all_orders(&[a.clone(), c.clone()], Some(Value::Str("w".into())));
    // a reset between the two creations prunes the lesser one and nothing else
    let mut reset = Fragment::Seq(Seq::empty(true));
    if let Fragment::Seq(s) = &mut reset {
        s.meta.reset = Some(Stamp { ts: ts(1 << 16 | 1), dot: Dot::new(node(7), 1) });
    }
    all_orders(&[a.clone(), b.clone(), c.clone(), reset], Some(Value::Str("y".into())));
    // no creation char held: the same
    all_orders(&[made(&s2, None), b.clone()], Some(Value::Str("y".into())));
    // the undelete's char alone is nothing (text content lives and dies with the creation)
    all_orders(&[b], Some(Value::Str("".into())));
}

/// §5.7 Join, §3.3 rule 5: of two creations of one dot under other `ts` (a forged copy) the
/// greater wins whole and the lesser is no position write, so a cycle through the element breaks
/// alike at a node holding both and at one bootstrapped from a snapshot (which carries one).
#[test]
fn forged_creation_ts_snapshot_round_trip() {
    use crate::seq::{Anchor, Seq, SeqContent, SeqElem};
    let n = |c: u64| Dot::new(node(5), c);
    let (x, y, z) = (n(1), n(2), n(3));
    let mk = |s: &Stamp, a: Anchor, c: char| SeqElem { created: Some((s.clone(), a.clone())), content: SeqContent::Char(c), pos: vec![(s.clone(), a, None)], ..SeqElem::bare() };
    let at = |t: u64, d: &Dot| Stamp { ts: ts(t << 16), dot: d.clone() };
    // x created after y (t7) and, a forged copy, at HEAD (t5); y created at HEAD (t3), moved
    // after x (t9); z at HEAD (t4)
    let xe = mk(&at(7, &x), Anchor::Dot(y.clone()), 'x');
    let mut ye = mk(&at(3, &y), Anchor::Head, 'y');
    ye.pos.insert(0, (st(9, 6, 1), Anchor::Dot(x.clone()), None));
    let lesser = Fragment::Seq(Seq::new(true, Meta::default(), BTreeMap::from([(x.clone(), mk(&at(5, &x), Anchor::Head, 'x'))])));
    let mut f = Fragment::Seq(Seq::new(true, Meta::default(), BTreeMap::from([(x, xe), (y, ye), (z.clone(), mk(&at(4, &z), Anchor::Head, 'z'))])));
    f.join(lesser.clone());
    // the cycle x -> y -> x demotes x (t7 < t9) to END, not to the dropped lesser creation's HEAD
    assert_eq!(f.read(), Some(Value::Str("zxy".into())));
    let cx = DeltaCtx { ts: ts(1 << 40), own: node(9), range: CounterRange::EMPTY, kind: DeltaKind::Snapshot };
    let snap = snapshot(&f);
    let bytes = encode_snapshot(&snap, &cx, None).unwrap();
    let back = decode_snapshot(&bytes, &cx, &mut Interner::new(), None).unwrap().fragment;
    assert_eq!(back, f, "the snapshot carries the state");
    let mut again = back;
    again.join(lesser);
    assert_eq!(again, f, "the lesser creation arriving again changes nothing");
}

/// A map entry record: its creation stamp (the dot), key, reset and value.
type Rec = (Stamp, Option<Value>, Option<Stamp>, Option<i64>);

/// Records of map entries `(dot, key)`: a creation (value `v`) or a removal (`reset`).
fn entry_map(recs: Vec<Rec>) -> Fragment {
    use crate::fragment::{Eid, Entry, Map};
    let entries = recs
        .into_iter()
        .map(|(d, k, reset, v)| {
            let frag = v.map(|v| Box::new(Fragment::Register(reg(d.clone(), v))));
            let created = frag.as_ref().map(|_| d.clone());
            (Eid::new(d.dot, k), Entry { reset, frag, created })
        })
        .collect();
    Fragment::Map(Map::new(Meta::default(), entries))
}

/// Every join order of `parts` gives the same state, read as `want`.
fn all_orders(parts: &[Fragment], want: Option<Value>) {
    let mut first: Option<Fragment> = None;
    let n = parts.len();
    let mut idx: Vec<usize> = (0..n).collect();
    // Heap's algorithm over the join orders
    let mut c = vec![0; n];
    let mut check = |idx: &[usize]| {
        let mut s = Fragment::default();
        for i in idx {
            s.join(parts[*i].clone());
        }
        assert_eq!(s.read(), want, "order {idx:?}");
        match &first {
            None => first = Some(s),
            Some(f) => assert_eq!(&s, f, "order {idx:?}"),
        }
    };
    check(&idx);
    let mut i = 0;
    while i < n {
        if c[i] < i {
            if i % 2 == 0 { idx.swap(0, i) } else { idx.swap(c[i], i) }
            check(&idx);
            c[i] += 1;
            i = 0;
        } else {
            c[i] = 0;
            i += 1;
        }
    }
}

/// §5.6: the records of a dot are one entry: a removal reaches every record of its dot, whichever
/// key it carries, also when it arrives first (the tombstone keeps its key); a dot created under two
/// keys with two values (an equivocating writer) is one write: its greater copy shows (§4.1), and a
/// removal of either key removes it.
#[test]
fn map_removal_reaches_its_dot() {
    let (a, b) = (Value::Str("a".into()), Value::Str("b".into()));
    let map = |kv: &[(&Value, i64)]| Some(Value::Map(kv.iter().map(|(k, v)| ((*k).clone(), Value::Int(*v))).collect()));
    let c = st(1, 1, 1);
    let rm = st(2, 2, 1);
    let created = entry_map(vec![(c.clone(), Some(a.clone()), None, Some(7))]);
    // another key: removed too
    all_orders(&[created.clone(), entry_map(vec![(c.clone(), Some(b.clone()), Some(rm.clone()), None)])], map(&[]));
    // its key: removed, in either order
    all_orders(&[created.clone(), entry_map(vec![(c.clone(), Some(a.clone()), Some(rm.clone()), None)])], map(&[]));
    // the tombstone keeps its key
    let mut t = entry_map(vec![(c.clone(), Some(a.clone()), Some(rm.clone()), None)]);
    t.join(created.clone());
    let Fragment::Map(m) = &t else { panic!("map") };
    assert_eq!(m.entries().map(|(_, r, k, f)| (r.cloned(), k.cloned(), f.is_some())).collect::<Vec<_>>(), vec![(Some(rm.clone()), Some(a.clone()), false)]);
    // one dot, two keys: one write, the greater copy shows; a removal of either removes it
    let other = entry_map(vec![(c.clone(), Some(b.clone()), None, Some(8))]);
    all_orders(&[created.clone(), other.clone()], map(&[(&b, 8)]));
    all_orders(&[created, other, entry_map(vec![(c, Some(a), Some(rm), None)])], map(&[]));
}

/// §5.7, §3.3 rule 7: a text char is the creation's payload (an undelete's rides its `FlagW`), so
/// a run carrying `Content` chars without a `Creation` is rejected, and a record holding one in
/// memory joins as if it held none: folded into a held creation it would read by arrival order.
#[test]
fn creationless_text_char() {
    use crate::seq::{Anchor, Seq, SeqContent, SeqElem};
    let d = Dot::new(node(5), 1);
    let s1 = Stamp { ts: ts(1 << 16), dot: d.clone() };
    let mk = |e: SeqElem| Fragment::Seq(Seq::new(true, Meta::default(), BTreeMap::from([(d.clone(), e)])));
    let made = mk(SeqElem { created: Some((s1.clone(), Anchor::Head)), content: SeqContent::Char('a'), pos: vec![(s1.clone(), Anchor::Head, None)], ..SeqElem::bare() });
    let bad = mk(SeqElem { content: SeqContent::Char('z'), pos: vec![(st(2, 9, 1), Anchor::Head, None)], ..SeqElem::bare() });
    let cx = DeltaCtx { ts: ts(1 << 40), own: node(9), range: CounterRange::EMPTY, kind: DeltaKind::Snapshot };
    let snap = snapshot(&bad);
    let bytes = encode_snapshot(&snap, &cx, None).unwrap();
    assert!(decode_snapshot(&bytes, &cx, &mut Interner::new(), None).is_err());
    all_orders(&[made, bad], Some(Value::Str("a".into())));
}

/// §5.7: a text element's char is one register over its creation and its flag writes, so a flag
/// stamped below the creation (forged: a delete names an element its writer holds) loses to it.
/// A node holding the bodies and one booted from a snapshot taken before a reset that prunes the
/// flag but not the creation read alike, whichever chars they dropped (§5.7 State). The honest
/// order (the delete above the creation) reads as before: deleted, its char never carried.
#[test]
fn text_flag_below_creation_loses() {
    use crate::seq::{Anchor, Seq, SeqContent, SeqElem};
    let text = |reset: Option<Stamp>, elems: Vec<(Dot, SeqElem)>| Fragment::Seq(Seq::new(true, Meta { reset, ..Meta::default() }, elems.into_iter().collect()));
    let check = |c: Stamp, del: Stamp, r: Stamp, want: &str| {
        let d = c.dot.clone();
        let created = text(None, vec![(d.clone(), SeqElem { created: Some((c.clone(), Anchor::Head)), content: SeqContent::Char('a'), pos: vec![(c.clone(), Anchor::Head, None)], ..SeqElem::bare() })]);
        let deleted = text(None, vec![(d, SeqElem { deleted: Some((del, true)), ..SeqElem::bare() })]);
        let reset = text(Some(r), vec![]);
        let want = Some(Value::Str(want.into()));
        all_orders(&[created.clone(), deleted.clone(), reset.clone()], want.clone());
        // a node that held the bodies, its local chars dropped, and one booted from a snapshot of them
        let mut held = joined(&created, &deleted);
        let snap = snapshot(&held);
        let bytes = encode_snapshot(&snap, &scx(), None).unwrap();
        let mut booted = decode_snapshot(&bytes, &scx(), &mut Interner::new(), None).unwrap().fragment;
        held.drop_local_chars();
        for f in [&mut held, &mut booted] {
            f.join(reset.clone());
            assert_eq!(f.read(), want, "{f:?}");
        }
    };
    // forged: the delete below the creation, the reset between them
    check(st(5, 1, 1), st(2, 9, 1), st(3, 8, 1), "a");
    // honest: the delete above the creation; a reset between them prunes the creation
    check(st(5, 1, 1), st(7, 9, 1), st(6, 8, 1), "");
    check(st(2, 1, 1), st(5, 9, 1), st(3, 8, 1), "");
    // a tie (the delta stamp of the commit whose first creation it is): the flag wins
    check(st(5, 1, 1), st(5, 1, 1), st(3, 8, 1), "");
}

/// A keyed record of `d` carrying `f` and no creation: a write into another's entry (§5.6).
fn nested_rec(d: Dot, k: &Value, f: Fragment) -> Fragment {
    use crate::fragment::{Eid, Entry, Map};
    Fragment::Map(Map::new(Meta::default(), BTreeMap::from([(Eid::new(d, Some(k.clone())), Entry { reset: None, frag: Some(Box::new(f)), created: None })])))
}

/// §5.6 Live, §1 (removal is final): a nested write newer than the
/// entry's removal never shows the entry again, in any order; the stale writer reads its edit
/// until the removal arrives and then converges; a new entry (a fresh dot) shows the key again.
/// A record whose creation is not held (a write into an entry before its creation arrives, or a
/// key under a dot nothing created, kept alive by a `W` alone)
/// shows nothing.
#[test]
fn removed_entry_hides_newer_write() {
    let k = Value::Str("k".into());
    let c = st(1, 1, 1);
    let rm = st(3, 2, 1);
    let w = st(5, 3, 1);
    let map = |kv: &[(&Value, i64)]| Some(Value::Map(kv.iter().map(|(k, v)| ((*k).clone(), Value::Int(*v))).collect()));
    let created = entry_map(vec![(c.clone(), Some(k.clone()), None, Some(7))]);
    let removal = entry_map(vec![(c.clone(), None, Some(rm.clone()), None)]);
    let edit = nested_rec(c.dot.clone(), &k, Fragment::Register(reg(w.clone(), 9)));
    all_orders(&[created.clone(), removal.clone(), edit.clone()], map(&[]));
    // the stale writer
    let mut s = joined(&created, &edit);
    assert_eq!(s.read(), map(&[(&k, 9)]), "read until the removal arrives");
    s.join(removal.clone());
    assert_eq!(s.read(), map(&[]));
    assert!(s.present(), "the map stays present (the removal is a write inside it)");
    // a fresh entry shows the key again, whatever else is held
    let again = entry_map(vec![(st(6, 4, 1), Some(k.clone()), None, Some(8))]);
    all_orders(&[created, removal, edit.clone(), again], map(&[(&k, 8)]));
    // no creation held: nothing shows
    all_orders(&[edit], map(&[]));
    let w_only = Fragment::Struct(crate::fragment::Struct { meta: Meta { reset: None, w: Some(w) }, fields: BTreeMap::new() });
    all_orders(&[nested_rec(Dot::new(node(9), 1), &Value::Str("secret".into()), w_only)], map(&[]));
}

/// §3.2, §5.6, §4.3: a record may hold its creation alone: it goes on the wire as
/// `[Dot, Ci, R, key, []]`, paged or not, stays through a join and a prune, counts toward `written`
/// and reads as nothing. Its content rejoining finds the entry live.
#[test]
fn lone_creation_on_the_wire() {
    let k = |i: u64| Value::Str(format!("key{i:05}"));
    let shells = |n: u64| {
        use crate::fragment::{Eid, Entry, Map};
        let rec = |i| (Eid::new(st(1, 1, i).dot, Some(k(i))), Entry { reset: None, frag: None, created: Some(st(1, 1, i)) });
        Fragment::Map(Map::new(Meta::default(), (1..=n).map(rec).collect()))
    };
    let shell = shells(1);
    assert_eq!(shell.read(), Some(Value::Map(Default::default())));
    assert!(shell.written().is_some() && shell.present(), "the creation is a write inside the map");
    let snap = |fragment: Fragment| snapshot(&fragment);
    let bytes = encode_snapshot(&snap(shell.clone()), &scx(), None).unwrap();
    assert_eq!(decode_snapshot(&bytes, &scx(), &mut Interner::new(), None).unwrap().fragment, shell);
    let many = shells(600);
    let mut pages = MemoryPages::with_params(SMALL);
    let bytes = encode_snapshot(&snap(many.clone()), &scx(), Some(&mut pages)).unwrap();
    assert!(pages.len() > 1, "paged");
    assert_eq!(decode_snapshot(&bytes, &scx(), &mut Interner::new(), Some(&mut pages)).unwrap().fragment, many);
    let mut joined = joined(&shell, &shell);
    assert_eq!(joined, shell);
    joined.join(nested_rec(st(1, 1, 1).dot, &k(1), Fragment::Register(reg(st(2, 2, 1), 9))));
    assert_eq!(joined.read(), Some(Value::Map([(k(1), Value::Int(9))].into())), "the content rejoined");
}

/// §5.7 Live, §4.7: X types "a" (lasting), Z deletes it, Y undeletes it expiring: past Y's `T`
/// the delete wins again, at a node holding X's body (the creation's char) and one bootstrapped
/// from a snapshot taken after the delete (a deleted char is never on the wire) alike.
#[test]
fn expired_undelete_hides_alike() {
    use crate::seq::{Anchor, Seq, SeqContent, SeqElem};
    let (x, y, z) = (node(1), node(2), node(3));
    let c = Stamp { ts: ts(1), dot: Dot::new(x, 1) };
    let el = |created: bool, deleted: Option<(Stamp, bool)>, undel: Option<char>| SeqElem {
        created: created.then(|| (c.clone(), Anchor::Head)),
        content: if created { SeqContent::Char('a') } else { SeqContent::None },
        pos: if created { vec![(c.clone(), Anchor::Head, None)] } else { vec![] },
        deleted,
        undel,
        span: 1,
        each: None,
    };
    let one = |e: SeqElem| Fragment::Seq(Seq::new(true, Meta::default(), [(c.dot.clone(), e)].into()));
    let dx = one(el(true, None, None));
    let dz = one(el(false, Some((Stamp { ts: ts(2), dot: Dot::new(z, 1) }, true)), None));
    let dy = one(el(false, Some((Stamp { ts: ts(3), dot: Dot::new(y.clone(), 1) }, false)), Some('a')));
    let deleted = joined(&dx, &dz);
    let snap = snapshot(&deleted);
    let bytes = encode_snapshot(&snap, &crate::testutil::snap_cx(), None).unwrap();
    let booted = decode_snapshot(&bytes, &crate::testutil::snap_cx(), &mut Interner::new(), None).unwrap().fragment;
    let past = |f: Fragment| {
        assert_eq!(joined(&f, &dy).read(), Some(Value::Str("a".into())));
        let mut gone = dy.clone();
        gone.remove_gone(&|d| d.src == y);
        joined(&f, &gone).read()
    };
    assert_eq!(past(deleted), Some(Value::Str(String::new())));
    assert_eq!(past(booted), Some(Value::Str(String::new())));
}

// ---- root tables (§3.2, §8)

/// A snapshot of a set whose `n` elements each carry a write by a commit of their own: half
/// commit-form commits (each its own `Sources` entry, `Absorbed` with its author, a `Facts`
/// entry naming a purge author), half one session's commits (`Commits` entries), and `n`
/// frontier-only sessions (`Sources` and `Frontiers` entries). The shape any writer reaches by
/// writing `n` commits whose writes survive in one aspect.
fn many_commits(n: u64) -> crate::Snapshot {
    use crate::fragment::{Elem, Meta, Set};
    use osis_base::{CommitId, PurgeBy, Tid};
    let tid = |k: u64, tag: u8| {
        let mut b = [tag; 15];
        b[..8].copy_from_slice(&k.to_be_bytes());
        Tid::from_bytes(b)
    };
    let mut elems = BTreeMap::new();
    let mut s = snapshot(&Fragment::default());
    let one = node(1);
    for k in 0..n {
        let id = CommitId(osis_base::hash::hash(&k.to_le_bytes()));
        let c = Source::commit(id);
        s.absorbed.insert(id, tid(k, 2));
        for (src, ts_, ctr) in [(c, (5_000 + k) << 16, 1), (one.clone(), (100 + k) << 16, k + 1)] {
            let st = Stamp { ts: ts(ts_), dot: Dot::new(src.clone(), ctr) };
            let reg = reg(st.clone(), i64::try_from(ts_).unwrap());
            elems.insert(st.dot.clone(), Elem { reset: None, frag: Some(Box::new(Fragment::Register(reg))), gone: None });
            s.facts.insert((st.ts, src), crate::Fact::new(PurgeBy::AuthorOrAdmin, tid(k, 3), true));
        }
        let only = Source::session(crate::Session { node: tid(k, 4), nonce: [9; crate::SESSION_NONCE_LEN] });
        s.frontiers.insert(&only, k + 1);
    }
    s.frontiers.insert(&one, n);
    s.fragment = Fragment::Set(Set { meta: Meta::default(), elems });
    s
}

/// §3.2, §8: a snapshot's root tables page like element arrays, so its root blob is bounded
/// whatever the commits it names: with 2,000 commits (the shape `many_commits` builds), every
/// table is paged and the root stays within a page target per table and the fragment's link
/// list, while the snapshot unpaged is over 100 targets. It decodes back to itself, checked,
/// streamed, decode-only and read at no position (the covering read: tables whole, no leaf).
/// Who writes the input: any writer of a snapshot of an aspect it may write; its pages come
/// from whichever holder serves them.
#[test]
fn root_tables_page_and_the_root_stays_bounded() {
    let s = many_commits(1000);
    let mut pages = MemoryPages::with_params(SMALL);
    let root = encode_snapshot(&s, &scx(), Some(&mut pages)).unwrap();
    let Value::List(items) = osis_base::decode(&root, &osis_base::Limits::DEFAULT).unwrap() else { panic!() };
    let paged = |v: &Value| matches!(v, Value::List(ls) if ls.iter().all(|l| matches!(l, Value::Link(_))));
    assert!(root.len() <= 6 * SMALL.target + 64, "root {} bytes", root.len());
    for (i, what) in [(1, "Sources"), (2, "Commits"), (4, "Frontiers"), (5, "Absorbed"), (6, "Facts")] {
        assert!(paged(&items[i]), "{what} paged");
    }
    let back = decode_snapshot(&root, &scx(), &mut Interner::new(), Some(&mut pages)).unwrap();
    assert_eq!((&back.frontiers, &back.absorbed, &back.facts), (&s.frontiers, &s.absorbed, &s.facts));
    assert_eq!(back.fragment, s.fragment);
    let head = |h: crate::Head| (h.frontiers, h.absorbed, h.facts);
    let streamed = crate::stream_snapshot(&root, &scx(), &mut Interner::new(), Some(&mut pages), &mut |_| Ok(())).unwrap();
    assert_eq!(head(streamed), (s.frontiers.clone(), s.absorbed.clone(), s.facts.clone()), "streamed");
    let (h, f) = crate::decode_checked(crate::Checked::verified(&root), &scx(), &mut Interner::new(), Some(&mut pages)).unwrap();
    assert_eq!((head(h), f), ((s.frontiers.clone(), s.absorbed.clone(), s.facts.clone()), s.fragment.clone()), "decode-only");
    let none = crate::stream_checked_some(crate::Checked::verified(&root), &scx(), &mut Interner::new(), Some(&mut pages), &|_, _| false, &mut |_| Ok(())).unwrap();
    assert_eq!(head(none), (s.frontiers.clone(), s.absorbed.clone(), s.facts.clone()), "read at no position");
}

/// §8 Absorbed: sorted by commit ID, each once: a table out of order, or naming one twice, is bad
/// input, decoded or streamed.
#[test]
fn absorbed_sorted_each_once() {
    let root = encode_snapshot(&many_commits(2), &scx(), None).unwrap();
    let Value::List(items) = osis_base::decode(&root, &osis_base::Limits::DEFAULT).unwrap() else { panic!() };
    let Value::List(absorbed) = &items[5] else { panic!() };
    assert_eq!(absorbed.len(), 2);
    let with = |a: Vec<Value>| {
        let mut x = items.clone();
        x[5] = Value::List(a);
        osis_base::encode(&Value::List(x))
    };
    let reversed = with(absorbed.iter().rev().cloned().collect());
    let twice = with([absorbed.clone(), vec![absorbed[1].clone()]].concat());
    for (bytes, why) in [(reversed, "not canonical"), (twice, "absorbed commit repeated")] {
        let e = decode_snapshot(&bytes, &scx(), &mut Interner::new(), None).unwrap_err();
        assert!(e.to_string().contains(why), "{e}");
        let e = crate::stream_snapshot(&bytes, &scx(), &mut Interner::new(), None, &mut |_| Ok(())).unwrap_err();
        assert!(e.to_string().contains(why), "streamed: {e}");
    }
}

/// §8 Facts: under `author_or_admin` a fact naming no purge author means the commit's author, so
/// one of a commit-form commit `Absorbed` does not list is bad input.
#[test]
fn a_fact_of_a_commit_with_no_author_names_its_purge_author() {
    let mut s = many_commits(1);
    for ((_, src), f) in &mut s.facts {
        if let crate::SourceKind::Commit(c) = src.kind() {
            *f = crate::Fact::new(osis_base::PurgeBy::AuthorOrAdmin, s.absorbed[c], false);
        }
    }
    let root = encode_snapshot(&s, &scx(), None).unwrap();
    assert_eq!(decode_snapshot(&root, &scx(), &mut Interner::new(), None).unwrap().facts, s.facts);
    let Value::List(mut items) = osis_base::decode(&root, &osis_base::Limits::DEFAULT).unwrap() else { panic!() };
    items[5] = Value::List(vec![]);
    let e = decode_snapshot(&osis_base::encode(&Value::List(items)), &scx(), &mut Interner::new(), None).unwrap_err();
    assert!(e.to_string().contains("fact naming no purge author"), "{e}");
}

/// §8, spec/wire.md §6: a root table pages by the rule element arrays do: one paged below the
/// target, or one of its pages linked again by another table, is bad input.
#[test]
fn root_table_paging_rejections() {
    let mut pages = MemoryPages::with_params(SMALL);
    let plain = snapshot_with(Value::List(vec![element(1)]));
    decode_snapshot(&plain, &scx(), &mut Interner::new(), Some(&mut pages)).unwrap();
    let Value::List(mut items) = osis_base::decode(&plain, &osis_base::Limits::DEFAULT).unwrap() else { panic!() };
    let page = pages.put(&osis_base::encode(&items[1])).unwrap();
    items[1] = Value::List(vec![Value::link(page)]);
    rejects(&osis_base::encode(&Value::List(items.clone())), &mut pages, "not canonical");
    items[2] = Value::List(vec![Value::link(page)]);
    rejects(&osis_base::encode(&Value::List(items)), &mut pages, "twice");
}

/// spec/data-model.md §6: a value that must be chunked counts in a slot beside a register too.
#[test]
fn a_large_value_in_a_slot_is_unchunked() {
    use crate::fragment::{Eid, Entry, Map};
    let big = Value::Str("x".repeat(osis_base::format::CHUNK_THRESHOLD));
    let (a, b) = (st(2, 1, 1), st(3, 2, 1));
    let e = Entry { reset: None, frag: Some(Box::new(Fragment::Register(Register { reset: None, write: Some(RegWrite { stamp: b, value: big }) }))), created: None };
    let map = Fragment::Map(Map::new(Meta::default(), BTreeMap::from([(Eid::new(a.dot.clone(), Some(Value::Str("k".into()))), e)])));
    assert!(map.holds_unchunked());
    assert!(Fragment::Slots(Slots { reg: Some(reg(st(1, 3, 1), 5)), slots: BTreeMap::from([(Encoding::Map, map)]) }).holds_unchunked());
}
