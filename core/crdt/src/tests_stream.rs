//! Streamed decode (spec/crdt.md §3.3, §8; `stream.rs`): a delta reads as if its pages stood in
//! place, wherever they are cut and whatever they hold; one page at a time in memory.

use crate::codec::{encode_delta, encode_snapshot};
use crate::page::{PageError, PageParams, PageSink, PageSource};
use crate::stamp::Interner;
use crate::stream::Piece;
use crate::testutil::{frag, hex, history_bulk, mapply, node, snapshot};
use crate::testutil::{snap_cx, writer_cx};
use crate::wire::{Delta, DeltaCtx, Frontiers, Snapshot};
use crate::{Fragment, decode_delta, decode_snapshot, stream_delta};
use crdt_model::ops::Ty;
use crdt_model::r#gen::kitchen_sink;
use crdt_model::stamp::Source as MSource;
use osis_base::{BlobId, ChunkParams, Link, Value};

/// Pages by blob ID, never hash-checked, so a mutated page reaches the decoder.
#[derive(Clone, Debug)]
struct Blobs {
    pages: Vec<Vec<u8>>,
    params: PageParams,
}

impl Blobs {
    fn new(params: PageParams) -> Blobs {
        Blobs { pages: Vec::new(), params }
    }
}

impl PageSink for Blobs {
    fn put(&mut self, p: &[u8]) -> Result<Link, PageError> {
        let mut blob = [0u8; 32];
        blob[..8].copy_from_slice(&(self.pages.len() as u64).to_le_bytes());
        self.pages.push(p.to_vec());
        Ok(Link { hash: osis_base::hash::hash(p), blob: BlobId(blob), suite: 1, key: [0; 32], salt: [0; 16] })
    }
    fn params(&self) -> PageParams {
        self.params
    }
}

impl PageSource for Blobs {
    fn get(&mut self, l: &Link) -> Result<Vec<u8>, PageError> {
        let i = u64::from_le_bytes(l.blob.0[..8].try_into().unwrap());
        self.pages.get(i as usize).cloned().ok_or(PageError::Missing)
    }
    fn params(&self) -> PageParams {
        self.params
    }
}

/// Small enough that most fragments page, some at three levels or more.
const TINY: PageParams = PageParams { target: 600, cut: ChunkParams { min: 48, max: 192, mask_bits: 4 }, fanout: 4, ..PageParams::FORMAT };
/// One input: a delta or snapshot root and its pages.
struct Input {
    root: Vec<u8>,
    pages: Option<Blobs>,
    cx: DeltaCtx,
    snapshot: bool,
}

impl Input {
    fn decode(&self) -> Result<Fragment, crate::Error> {
        let mut p = self.pages.clone();
        let src = p.as_mut().map(|p| p as &mut dyn PageSource);
        if self.snapshot { decode_snapshot(&self.root, &self.cx, &mut Interner::new(), src).map(|s| s.fragment) } else { decode_delta(&self.root, &self.cx, &mut Interner::new(), src).map(|d| d.fragment) }
    }

    /// The same input with every page's items in its link's place.
    fn inlined(&self) -> Input {
        let pages = self.pages.as_ref().unwrap();
        let root = osis_base::encode(&inline(osis_base::decode(&self.root, &osis_base::Limits::DEFAULT).unwrap(), pages));
        Input { root, pages: None, cx: self.cx.clone(), snapshot: self.snapshot }
    }

    /// Whether the input decodes: with its pages and with them in place alike, to one fragment.
    fn reads(&self) -> bool {
        let (paged, plain) = (self.decode(), self.inlined().decode());
        assert_eq!(paged.as_ref().ok(), plain.as_ref().ok(), "root {}: paged {:?}, in place {:?}", hex(&self.root), paged.as_ref().err(), plain.as_ref().err());
        paged.is_ok()
    }
}

/// `v` with each list of links to `pages` replaced by what those pages hold.
fn inline(v: Value, pages: &Blobs) -> Value {
    match v {
        Value::List(l) if !l.is_empty() && l.iter().all(|x| matches!(x, Value::Link(_))) => {
            let parts = l.iter().map(|x| {
                let Value::Link(l) = x else { panic!("a link") };
                let page = pages.clone().get(l).unwrap();
                inline(osis_base::decode(&page, &osis_base::Limits::DEFAULT).unwrap(), pages)
            });
            parts.reduce(|a, b| match (a, b) {
                (Value::List(a), Value::List(b)) => Value::List([a, b].concat()),
                (Value::Map(a), Value::Map(b)) => Value::Map(a.into_iter().chain(b).collect()),
                x => panic!("pages of two shapes: {x:?}"),
            }).unwrap()
        }
        Value::List(l) => Value::List(l.into_iter().map(|x| inline(x, pages)).collect()),
        Value::Map(m) => Value::Map(m.into_iter().map(|(k, x)| (k, inline(x, pages))).collect()),
        v => v,
    }
}

/// The encodings of a random history: each commit's delta and the joined state's snapshot,
/// paged at `TINY`.
fn inputs(seed: u64, types: &[Ty]) -> Vec<Input> {
    let mut r = crate::testutil::fixed(2 * seed + 1);
    // writers start with large writes, so those and the states page
    let sources = (1..=3).map(|n| MSource::session(n, 0)).collect();
    let commits = history_bulk(&mut r, types, sources, 12);
    let mut out = Vec::new();
    let mut state = None;
    for c in &commits {
        let cx = writer_cx(&c.w);
        let mut pages = Blobs::new(TINY);
        let d = Delta { nonce: [7; 16], fragment: frag(&c.delta) };
        if let Ok(root) = encode_delta(&d, &cx, Some(&mut pages)) {
            out.push(Input { root, pages: Some(pages), cx, snapshot: false });
        }
        mapply(&mut state, c.delta.clone());
    }
    if let Some(st) = &state {
        let s = Snapshot { nonce: [3; 16], ..snapshot(&frag(st)) };
        let mut pages = Blobs::new(TINY);
        if let Ok(root) = encode_snapshot(&s, &snap_cx(), Some(&mut pages)) {
            out.push(Input { root, pages: Some(pages), cx: snap_cx(), snapshot: true });
        }
    }
    out
}

/// Per case: one text, one list of structs (all writers on one type, so the root is no
/// `Slots` and its sequence streams), or every encoding nested next to a register and a text.
fn types(k: u64) -> Vec<Ty> {
    let inner = Ty::Struct([(1, Ty::Register), (2, Ty::Set(Box::new(Ty::Register)))].into_iter().collect());
    match k % 3 {
        0 => vec![Ty::Text],
        1 => vec![Ty::List(Box::new(inner))],
        // the kitchen sink writer last: a root register write before it would reset it
        _ => vec![Ty::Register, Ty::Text, kitchen_sink()],
    }
}

/// §3.3, §8: a page's items moved to another page, repeated, dropped or swapped across a seam read
/// as the same items do with every page in place: a run moved over a seam reads, an element out of
/// order or on both sides of one is bad input.
#[test]
fn pages_read_as_their_items_in_place() {
    let (mut read, mut refused) = (0, 0);
    for seed in 0..6 {
        for i in inputs(seed, &types(seed)) {
            assert!(i.reads());
            let Some(p) = &i.pages else { continue };
            for k in 1..p.pages.len() {
                let (Some((false, a)), Some((false, b))) = (page_items(&p.pages[k - 1]), page_items(&p.pages[k])) else { continue };
                let mut try_with = |a: Vec<Value>, b: Vec<Value>| {
                    let mut q = p.clone();
                    (q.pages[k - 1], q.pages[k]) = (page_bytes(false, a), page_bytes(false, b));
                    let ok = Input { root: i.root.clone(), pages: Some(q), cx: i.cx.clone(), snapshot: i.snapshot }.reads();
                    if ok { read += 1 } else { refused += 1 }
                };
                let last = a.len() - 1;
                try_with([a.clone(), vec![b[0].clone()]].concat(), b.clone());
                let (mut x, mut y) = (a.clone(), b.clone());
                std::mem::swap(&mut x[last], &mut y[0]);
                try_with(x, y);
                if b.len() > 1 {
                    try_with([a.clone(), vec![b[0].clone()]].concat(), b[1..].to_vec());
                    try_with(a.clone(), b[1..].to_vec());
                }
            }
        }
    }
    assert!(read > 40 && refused > 40, "{read} read, {refused} refused");
}

/// A leaf page's items: an array's elements, or a field map's entries as pairs.
fn page_items(b: &[u8]) -> Option<(bool, Vec<Value>)> {
    use Value as V;
    match osis_base::decode(b, &osis_base::Limits::DEFAULT).ok()? {
        V::List(a) if !a.iter().any(|x| matches!(x, V::Link(_))) => Some((false, a)),
        V::Map(m) => Some((true, m.into_iter().map(|(k, v)| V::List(vec![k, v])).collect())),
        _ => None,
    }
}

fn page_bytes(map: bool, items: Vec<Value>) -> Vec<u8> {
    use Value as V;
    if !map {
        return osis_base::encode(&V::List(items));
    }
    let pairs = items.into_iter().filter_map(|x| match x {
        V::List(mut kv) if kv.len() == 2 => {
            let v = kv.pop()?;
            Some((kv.pop()?, v))
        }
        _ => None,
    });
    osis_base::encode(&V::Map(pairs.collect()))
}

/// Peak resident set (KiB) since the last `reset_peak` (Linux `VmHWM`).
fn peak_kib() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    s.lines().find_map(|l| l.strip_prefix("VmHWM:")).and_then(|v| v.split_whitespace().next()?.parse().ok()).unwrap_or(0)
}

fn rss_kib() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    s.lines().find_map(|l| l.strip_prefix("VmRSS:")).and_then(|v| v.split_whitespace().next()?.parse().ok()).unwrap_or(0)
}

/// Memory of one decode step (a child process per step, so no step reuses another's freed
/// memory): `OSIS_STREAM_PHASE=<phase>:<delta|snapshot>:<dir>` with the inputs
/// `stream_memory_big_map` wrote there.
fn stream_memory_child(arg: &str) {
    let mut parts = arg.splitn(3, ':');
    let (phase, name, dir) = (parts.next().unwrap(), parts.next().unwrap(), parts.next().unwrap());
    let read = |n: &str| std::fs::read(format!("{dir}/{n}")).unwrap();
    let range: Vec<u64> = String::from_utf8(read("range")).unwrap().split(' ').map(|x| x.parse().unwrap()).collect();
    let n: usize = String::from_utf8(read("pages")).unwrap().parse().unwrap();
    let mut pages = Blobs::new(PageParams::FORMAT);
    pages.pages = (0..n).map(|k| read(&format!("p{k}"))).collect();
    let node = node(1);
    let snapshot = name == "snapshot";
    let cx = if snapshot { snap_cx() } else { DeltaCtx { ts: crate::testutil::ts(1 << 20), own: node, range: crate::CounterRange { lo: range[0], hi: range[1] }, kind: crate::DeltaKind::Writer } };
    if phase == "encode" {
        // the delta re-made, then encoded
        let (d, cx, _map) = big_map();
        let delta = Delta { nonce: [0; 16], fragment: d };
        let mut sink = Blobs::new(PageParams::FORMAT);
        let _ = std::fs::write("/proc/self/clear_refs", "5");
        let start = rss_kib();
        assert_eq!(encode_delta(&delta, &cx, Some(&mut sink)).unwrap(), read("delta"));
        println!("MEM {phase} delta: peak {} KiB above start", peak_kib().saturating_sub(start));
        return;
    }
    let root = read(name);
    let src = Some(&mut pages as &mut dyn PageSource);
    let mut interner = Interner::new();
    let _ = std::fs::write("/proc/self/clear_refs", "5");
    let start = rss_kib();
    let mut piece_max = 0usize;
    let mut each = |x: Piece| {
        let f = match &x {
            Piece::Skeleton(f) | Piece::Page { fragment: f, .. } => f,
        };
        piece_max = piece_max.max(f.approx_bytes());
        Ok(())
    };
    let ok = match (phase, snapshot) {
        ("whole", false) => decode_delta(&root, &cx, &mut interner, src).is_ok(),
        ("whole", true) => decode_snapshot(&root, &cx, &mut interner, src).is_ok(),
        _ => stream_delta(&root, &cx, &mut interner, src, &mut each).is_ok(),
    };
    assert!(ok, "{phase} {name}");
    println!("MEM {phase} {name}: peak {} KiB above start; largest piece's approx_bytes {} KB", peak_kib().saturating_sub(start), piece_max / 1000);
}

/// A writer's delta creating a 10^5-key map, its context, and the map value (an encode step
/// keeps it: freed, its memory would hide the encoder's peak).
fn big_map() -> (Fragment, DeltaCtx, Value) {
    let node = node(1);
    let map = Value::Map((0..100_000).map(|i| (Value::Str(format!("key {i}")), Value::Int(i))).collect());
    let mut w = crate::Writer::new(crate::testutil::ts(1 << 20), node.clone(), 1);
    let d = crate::create(&mut w, &crate::testutil::TyView(Ty::Map(Box::new(Ty::Register), Box::new(Ty::Register))), &map).unwrap();
    (d, DeltaCtx { ts: crate::testutil::ts(1 << 20), own: node, range: w.range(), kind: crate::DeltaKind::Writer }, map)
}

/// Memory per decode step of a 10^5-key map, as a writer's delta and as a snapshot (by hand,
/// run alone): the whole decode holds the whole map; the stream holds one page; and of
/// encoding the delta, which holds a page (`MEM` lines, with `--nocapture`; peaks above the delta
/// itself).
#[test]
#[ignore = "by hand: memory, run alone"]
fn stream_memory_big_map() {
    if let Ok(arg) = std::env::var("OSIS_STREAM_PHASE") {
        return stream_memory_child(&arg);
    }
    let dir = std::env::temp_dir().join(format!("osis-stream-mem-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (d, cx, _) = big_map();
    let mut pages = Blobs::new(PageParams::FORMAT);
    let delta = encode_delta(&Delta { nonce: [0; 16], fragment: d.clone() }, &cx, Some(&mut pages)).unwrap();
    let snap = encode_snapshot(&snapshot(&d), &snap_cx(), Some(&mut pages)).unwrap();
    let largest = pages.pages.iter().map(Vec::len).max().unwrap_or(0);
    println!("MEM inputs: delta {} B, snapshot {} B, {} pages, largest {} B", delta.len(), snap.len(), pages.pages.len(), largest);
    std::fs::write(dir.join("delta"), &delta).unwrap();
    std::fs::write(dir.join("snapshot"), &snap).unwrap();
    std::fs::write(dir.join("range"), format!("{} {}", cx.range.lo, cx.range.hi)).unwrap();
    std::fs::write(dir.join("pages"), pages.pages.len().to_string()).unwrap();
    for (k, p) in pages.pages.iter().enumerate() {
        std::fs::write(dir.join(format!("p{k}")), p).unwrap();
    }
    let mut peaks = std::collections::BTreeMap::new();
    let steps = ["stream", "whole"].into_iter().flat_map(|p| [(p, "delta"), (p, "snapshot")]);
    for (phase, name) in steps.chain([("encode", "delta")]) {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "tests_stream::stream_memory_big_map", "--nocapture"])
            .env("OSIS_STREAM_PHASE", format!("{phase}:{name}:{}", dir.display()))
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{phase}: {text}{}", String::from_utf8_lossy(&out.stderr));
        for l in text.lines().filter(|l| l.starts_with("MEM")) {
            println!("{l}");
            let kib: u64 = l.split("peak ").nth(1).and_then(|x| x.split(' ').next()).and_then(|x| x.parse().ok()).unwrap();
            peaks.insert((phase, name), kib);
        }
    }
    // the stream holds a page, the whole decode the map: several times more
    for name in ["delta", "snapshot"] {
        assert!(peaks[&("stream", name)] * 3 < peaks[&("whole", name)], "{peaks:?}");
    }
    // the encoder's output (its pages, kept by the sink) is most of its peak: it is held to that
    // output and a few pages beyond it
    let out_kib = (pages.pages.iter().map(Vec::len).sum::<usize>() + delta.len()) as u64 / 1024;
    let slack = 4 * osis_base::format::CHUNK_MAX as u64 / 1024;
    assert!(peaks[&("encode", "delta")] <= out_kib + slack, "output {out_kib} KiB: {peaks:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// §3.3, §5.6: the records of one map dot prune each other across a page seam (the
/// key-erased record's reset above the keyed record's content): the stream refuses
/// them however the pages cut, and accepts the reset below the content; for each, some filler count puts a seam between the two records.
#[test]
fn map_dot_prunes_across_pages() {
    use crate::fragment::{Eid, Entry, Map, Meta, RegWrite, Register};
    use crate::stamp::{Dot, Stamp};
    let node = node(1);
    let st = |t: u64, c: u64| Stamp::new(crate::testutil::ts(t << 16), node.clone(), c);
    let reg = |s: Stamp| Box::new(Fragment::Register(Register { reset: None, write: Some(RegWrite { stamp: s, value: Value::Int(1) }) }));
    let (mut straddled, mut seen) = ([0, 0], 0);
    for n in 20..32u64 {
        for reset_t in [6, 4] {
            let mut entries: std::collections::BTreeMap<Eid, Entry> = (1..=n).map(|k| (Eid::new(Dot::new(node.clone(), k), Some(Value::Str(format!("filler entry number {k} of the map")))), Entry { reset: None, frag: Some(reg(st(5, k))), created: Some(st(5, k)) })).collect();
            let x = Dot::new(node.clone(), n + 1);
            entries.insert(Eid::erased(x.clone()), Entry { reset: Some(st(reset_t, 1)), frag: None, created: None });
            entries.insert(Eid::new(x.clone(), Some(Value::Str("k".into()))), Entry { reset: None, frag: Some(reg(st(5, n + 1))), created: Some(st(5, n + 1)) });
            let s = Snapshot { absorbed: Default::default(), facts: Default::default(), nonce: [0; 16], fragment: Fragment::Map(Map::new(Meta::default(), entries.into())), frontiers: Frontiers::default() };
            let mut pages = Blobs::new(TINY);
            let bytes = encode_snapshot(&s, &snap_cx(), Some(&mut pages)).unwrap();
            let streamed = decode_snapshot(&bytes, &snap_cx(), &mut Interner::new(), Some(&mut pages.clone())).is_ok();
            assert_eq!(streamed, reset_t == 4, "{n} fillers, reset at {reset_t}");
            // a seam between the two records: one page ends with the dot's first record
            let firsts: Vec<_> = pages.pages.iter().filter_map(|p| page_items(p)).filter_map(|(_, a)| a.first().cloned()).collect();
            seen += usize::from(!pages.pages.is_empty());
            straddled[usize::from(reset_t == 4)] += usize::from(firsts.iter().any(|f| matches!(f, Value::List(e) if e.first() == Some(&Value::List(vec![Value::Int(1), Value::Int((n + 1) as i64)])) && e.len() == 5)));
        }
    }
    assert!(seen == 24 && straddled.iter().all(|&x| x > 0), "paged {seen}, straddled {straddled:?}");
}

/// §3.3, §5.6: a reset in any record of a map dot reaches what the dot's other records hold, in a page as in place.
#[test]
fn a_keyed_records_reset_reaches_a_page_of_another() {
    use crate::fragment::{Eid, Elem, Entry, Map, RegWrite, Register, Set};
    use crate::stamp::{Dot, Stamp};
    let node = node(1);
    let st = |t: u64, c: u64| Stamp::new(crate::testutil::ts(t << 16), node.clone(), c);
    let elem = |k: u64| (Dot::new(node.clone(), k), Elem::of_frag(Fragment::Register(Register { reset: None, write: Some(RegWrite { stamp: st(5, k), value: Value::Str(format!("element number {k} of the set")) }) })));
    for (n, paged) in [(2, false), (40, true)] {
        for reset_t in [6, 4] {
            let (x, key) = (Dot::new(node.clone(), 100), |k: i64| Some(Value::Int(k)));
            let set = Fragment::Set(Set::new(Default::default(), (1..=n).map(elem).collect()));
            let entries = [(Eid::new(x.clone(), key(0)), Entry { reset: None, frag: Some(Box::new(set)), created: None }), (Eid::new(x, key(1)), Entry::tomb(&st(reset_t, 50)))].into();
            let mut pages = Blobs::new(TINY);
            let bytes = encode_snapshot(&snapshot(&Fragment::Map(Map::new(Default::default(), entries))), &snap_cx(), Some(&mut pages)).unwrap();
            assert_eq!(!pages.pages.is_empty(), paged);
            let read = decode_snapshot(&bytes, &snap_cx(), &mut Interner::new(), Some(&mut pages)).is_ok();
            assert_eq!(read, reset_t == 4, "{n} elements, reset at {reset_t}");
        }
    }
}
