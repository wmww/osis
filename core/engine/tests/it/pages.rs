//! A delta whose collections are linked as pages (spec/crdt.md §8, spec/wire.md §6): one forged in each way its
//! writer could is judged alike however its pages come, and costs its author's bytes.

use crate::common::*;
use osis_base::{BlobId, ChunkParams, Classified, ErrorClass, Link, LinkSite, Tid, Time, Ts, Value};
use osis_blob::{BlobWriter, Class, Framing, MemoryBlobs};
use osis_crdt::{AnyView, Dot, Fragment, PageParams, PageSink, Session, Source, Writer};
use osis_engine::Reason;
use osis_schema::core_types as ct;
use std::collections::BTreeSet;

/// Pages of a few entries, three links to a link page. Set once the nodes are made, as an actor's record
/// is larger.
const SMALL: PageParams = PageParams { target: 1_000, cut: ChunkParams { min: 32, max: 160, mask_bits: 5 }, fanout: 3, ..PageParams::FORMAT };

/// A writer and a reader of its thing, and the thing, under small pages: bound first, they go last.
fn two() -> (osis_crdt::TestPages, Vec<Peer>, Tid) {
    let mut nodes = Nodes::new(2, 11).peers;
    let who = [0, 1].map(|i| nodes[i].engine.node_actor());
    let mut m = osis_engine::Mutation::new();
    let t = nodes[0].engine.new_thing(&mut m, who[0]);
    nodes[0].commit(m).unwrap();
    nodes[0].engine.grant(&t, who[1], &grant(osis_base::Role::Read)).unwrap();
    nodes[1].engine.hold(osis_base::Strong(t)).unwrap();
    for x in on(&mut nodes[0], &t) {
        nodes[1].receive(&x).unwrap();
    }
    nodes[1].engine.passes_in_flight(&BTreeSet::new()).unwrap();
    nodes.iter().for_each(|p| p.clock.advance(1_000));
    (PageParams::set_test(Some(SMALL)), nodes, t)
}

type Put<'a> = &'a mut dyn FnMut(&[Link]) -> Link;

/// A snapshot of one map, and what its writer does to it.
struct Forged {
    entries: i64,
    /// A write more, of another writer.
    and: fn(Ts) -> Fragment,
    framing: fn(&mut Framing),
    /// Each page's plaintext, by its place among them.
    page: fn(usize, &mut Vec<u8>),
    link: fn(&mut Link),
    /// The map's root list, from the true one.
    root: fn(Put, Vec<Link>) -> Vec<Link>,
    aspect: &'static str,
}

const HONEST: Forged = Forged { entries: 120, and: |_| Fragment::default(), framing: |_| (), page: |_, _| (), link: |_| (), root: |_, l| l, aspect: "t:big.0" };

struct Sink<'a> {
    inner: BlobWriter<'a>,
    f: &'a Forged,
    n: usize,
}

impl PageSink for Sink<'_> {
    fn put(&mut self, plain: &[u8]) -> Result<Link, osis_crdt::PageError> {
        let mut p = plain.to_vec();
        (self.f.page)(self.n, &mut p);
        self.n += 1;
        let mut l = self.inner.put(&p)?;
        (self.f.link)(&mut l);
        Ok(l)
    }
    fn params(&self) -> PageParams {
        PageParams::wire()
    }
}

/// A source that sorts by `x` among the others.
fn source(x: u8) -> Source {
    Source::session(Session { author: osis_base::ActorId::from_bytes([x; 32]), nonce: [x; osis_crdt::SESSION_NONCE_LEN] })
}

fn writer(ts: Ts, x: u8) -> Writer {
    Writer::new(ts, source(x), 1 << 40)
}

fn map(entries: i64) -> Value {
    Value::Map((0..entries).map(|i| (s(&format!("k{i:04}")), s(&format!("value {i:08}")))).collect())
}

fn one_more(ts: Ts, x: u8) -> Fragment {
    osis_crdt::create(&mut writer(ts, x), &AnyView, &Value::Map([(s("late"), s("late"))].into())).unwrap()
}

fn after(ts: Ts) -> Ts {
    Ts::make(Time(ts.wall_ms().0 + 1_000), 0).unwrap()
}

/// A removal naming its key, which only `roles.0`'s are.
fn keyed_removal(ts: Ts, x: u8) -> Fragment {
    osis_crdt::reset_entries(&writer(ts, x).keyed_removals(true), &[(Dot::new(source(x), 5), s("none"))])
}

/// The links of the first list of them in `delta`.
fn root_of(delta: &[u8]) -> Vec<Link> {
    let mut top = Vec::new();
    osis_base::visit_link_sites(delta, &osis_base::Limits::DEFAULT, &mut |x| {
        if let (LinkSite::List { links, .. }, true) = (x, top.is_empty()) {
            top = links;
        }
    })
    .unwrap();
    top
}

fn list(l: &[Link]) -> Vec<u8> {
    osis_base::encode(&Value::List(l.iter().map(|x| Value::link(*x)).collect()))
}

impl Forged {
    fn by(&self, p: &mut Peer, t: Tid) -> Package {
        use osis_commit::{AspectWrite, CommitBuilder, Form, Kind, writer_ctx};
        let (ts, author) = (Ts::make(p.engine.wall(), 0).unwrap(), p.engine.node_actor());
        let nonce = p.engine.get_typed(&t, &ct::CREATED).unwrap().unwrap().nonce;
        let memory = ak(self.aspect).ephemeral();
        let mut framing = Framing { dedup: osis_crypto::dedup_secret(&nonce), expiry: None, class: if memory { Class::Ephemeral } else { Class::Durable } };
        (self.framing)(&mut framing);
        let mut fragment = osis_crdt::create(&mut writer(ts, 0x80), &AnyView, &map(self.entries)).unwrap();
        fragment.join((self.and)(ts));
        let snap = osis_crdt::Snapshot { absorbed: Default::default(), facts: Default::default(), nonce: [7; 16], fragment, frontiers: Default::default() };
        let (mut blobs, mut rng) = (MemoryBlobs::default(), osis_crypto::SeededRng::from_u64(self.aspect.len() as u64));
        let mut sink = Sink { inner: BlobWriter::new(&framing, &mut blobs, &mut rng), f: self, n: 0 };
        let mut delta = osis_crdt::encode_snapshot(&snap, &writer_ctx(Form::Commit, Kind::Snapshot, ts, author, 0, 0), Some(&mut sink)).unwrap();
        let old = root_of(&delta);
        let new = (self.root)(&mut |l| sink.inner.put(&list(l)).unwrap(), old.clone());
        let at = delta.windows(list(&old).len()).position(|x| x == list(&old)).expect("paged");
        delta.splice(at..at + list(&old).len(), list(&new));
        let mut w = AspectWrite::new(t, ak(self.aspect), 0, 0, delta);
        w.purge_by = osis_commit::retention::SNAPSHOT_PURGE_BY;
        let mut cb = CommitBuilder::new(Kind::Snapshot, ts, Form::Commit);
        cb.aspects.push(w);
        cb.ephemeral = memory.then_some(osis_commit::EphClass::Plain);
        let c = sign(p, cb);
        let mut blobs: Vec<_> = blobs.0.into_iter().collect();
        blobs.sort();
        Package { id: c.id(), bytes: c.encode(), blobs, under: Default::default() }
    }
}

/// How a commit's pages come.
#[derive(Clone, Copy, Debug)]
enum Come {
    /// With it.
    With,
    /// After it, all that is asked for at a time.
    Asked,
    /// One of those at a time, the first or the last.
    One { last: bool },
    /// Before it, but one that comes last.
    Held,
    /// `One`, the node opened again halfway.
    Opened,
}

const COME: [Come; 6] = [Come::With, Come::Asked, Come::One { last: false }, Come::One { last: true }, Come::Held, Come::Opened];

fn put(p: &mut Peer, blobs: Vec<(BlobId, Vec<u8>)>) {
    if let Err(e) = p.engine.put_blobs(blobs) {
        assert_ne!(e.class(), ErrorClass::Local, "{e}");
    }
}

/// `p` receives `pk`, its own device failing nothing.
fn take(p: &mut Peer, pk: &Package) {
    _ = p.receive(pk).inspect_err(|e| assert_eq!(e.class(), ErrorClass::BadInput, "{e}"));
}

/// The pages `p` asks for, those of `pk`.
fn asked(p: &mut Peer, pk: &Package) -> Vec<(BlobId, Vec<u8>)> {
    let wants = p.engine.blob_wants().unwrap().missing;
    pk.blobs.iter().filter(|b| wants.contains(&b.0)).cloned().collect()
}

/// Gives `p` the commit, its pages as `come`: how many rounds of asking it took, and the pages given.
fn give(p: &mut Peer, pk: &Package, come: Come) -> (usize, usize) {
    let bare = Package { blobs: Vec::new(), ..pk.clone() };
    let mut pages = 0;
    match come {
        Come::With => {
            take(p, pk);
            return (0, pk.blobs.len());
        }
        Come::Held => {
            let (last, rest) = pk.blobs.split_last().unwrap();
            put(p, rest.to_vec());
            take(p, &bare);
            put(p, vec![last.clone()]);
        }
        _ => take(p, &bare),
    }
    for round in 0.. {
        assert!(round < 2_000, "it asks for ever");
        let mut now = asked(p, pk);
        if now.is_empty() {
            return (round, pages);
        }
        match come {
            Come::One { last: true } => now = now.split_off(now.len() - 1),
            Come::One { .. } | Come::Opened => now.truncate(1),
            _ => {}
        }
        pages += now.len();
        put(p, now);
        if matches!(come, Come::Opened) && round == 3 {
            p.restart(1).unwrap();
        }
    }
    unreachable!()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ends {
    Reads,
    /// Bad input: nothing of it reads or waits.
    Bad,
    /// Of a later build: it waits for one.
    Parked,
}

/// The first register's encoding in a page becomes one of a later build.
fn of_a_later_build(p: &mut Vec<u8>) {
    fn walk(v: &mut Value) -> bool {
        match v {
            Value::List(x) if x.len() >= 2 && x[0] == Value::Int(0) => {
                x[0] = Value::Int(99);
                true
            }
            Value::List(x) => x.iter_mut().any(walk),
            Value::Map(m) => {
                let mut all: Vec<(Value, Value)> = std::mem::take(m).into_iter().collect();
                let hit = all.iter_mut().any(|x| walk(&mut x.1));
                *m = all.into_iter().collect();
                hit
            }
            _ => false,
        }
    }
    let mut v = osis_base::decode(p, &osis_base::Limits::new(64, p.len())).unwrap();
    assert!(walk(&mut v), "no register in the page");
    *p = osis_base::encode(&v);
}

const FORGED: &[(&str, Forged, Ends)] = &[
    ("as it should be", HONEST, Ends::Reads),
    ("links bearing another salt", Forged { link: |l| l.salt[0] ^= 1, ..HONEST }, Ends::Bad),
    ("links bearing another hash", Forged { link: |l| l.hash[0] ^= 1, ..HONEST }, Ends::Bad),
    ("links bearing another key", Forged { link: |l| l.key[0] ^= 1, ..HONEST }, Ends::Bad),
    ("pages that expire", Forged { framing: |f| f.expiry = Some(Time(u64::MAX >> 2)), ..HONEST }, Ends::Bad),
    ("ephemeral pages", Forged { framing: |f| f.class = Class::Ephemeral, ..HONEST }, Ends::Bad),
    ("a write stamped after the commit, on the first page", Forged { and: |ts| one_more(after(ts), 1), ..HONEST }, Ends::Bad),
    ("on the last", Forged { and: |ts| one_more(after(ts), 0xfe), ..HONEST }, Ends::Bad),
    ("a removal naming its key", Forged { and: |ts| keyed_removal(ts, 0xfe), ..HONEST }, Ends::Bad),
    ("a page of no value", Forged { page: |i, p| if i == 2 { p.truncate(p.len() - 1) }, ..HONEST }, Ends::Bad),
    ("a page of a later build", Forged { page: |i, p| if i == 2 { of_a_later_build(p) }, ..HONEST }, Ends::Parked),
    ("its links in another order", Forged { root: |_, mut l| { l.reverse(); l }, ..HONEST }, Ends::Bad),
    ("a page linked twice", Forged { root: |_, mut l| { let last = l.len() - 1; l[last] = l[0]; l }, ..HONEST }, Ends::Bad),
    ("a page left out of a link page", Forged { root: |_, mut l| { l.remove(1); l }, ..HONEST }, Ends::Reads),
    ("a chain of link pages of one link", Forged { root: |put, l| { let mut x = put(&l); for _ in 0..300 { x = put(&[x]); } vec![x] }, ..HONEST }, Ends::Bad),
    ("such a chain beside true ones", Forged { root: |put, l| { let mut x = put(&l[1..]); for _ in 0..50 { x = put(&[x]); } vec![l[0], x] }, ..HONEST }, Ends::Bad),
    ("a link page of one link inside another", Forged { root: |put, l| { let (y, z) = (put(&l[1..2]), put(&l[2..])); vec![l[0], put(&[y, z])] }, ..HONEST }, Ends::Bad),
];

// spec/wire.md §6, spec/commits.md §4: what a forged tree of pages comes to is the same whole or page by page, in
// any order, over an open; a refused one is fetched no further (a tree is cut by content, its nonces included, so
// two of one shape differ by a few pages).
#[test]
fn a_forged_tree_of_pages_is_judged_alike_however_it_comes() {
    let (_small, mut nodes, t) = two();
    let mut wrong = Vec::new();
    let honest = HONEST.by(&mut nodes[0], t);
    for (what, f, want) in FORGED {
        let pk = f.by(&mut nodes[0], t);
        assert!(pk.blobs.len() > 8, "{what}: {} pages", pk.blobs.len());
        let mut first = None;
        for come in COME {
            let mut p = nodes[1].copy().unwrap();
            let (rounds, pages) = give(&mut p, &pk, come);
            let read = p.engine.get(&t, &ak(f.aspect)).unwrap();
            let waits = p.engine.pending().into_iter().find(|x| x.0 == pk.id).map(|x| x.1);
            let ended = match (&read, &waits) {
                (Some(_), None) => Ends::Reads,
                (None, None) => Ends::Bad,
                (None, Some(Reason::Parked)) => Ends::Parked,
                x => panic!("{what}, {come:?}: {x:?}"),
            };
            if ended != *want {
                wrong.push(format!("{what}, {come:?}: {ended:?}"));
            }
            if what == &"as it should be" {
                assert_eq!(read, Some(map(f.entries)), "{come:?}");
            }
            if read != *first.get_or_insert(read.clone()) {
                wrong.push(format!("{what}, {come:?}: reads otherwise"));
            }
            if !asked(&mut p, &pk).is_empty() {
                wrong.push(format!("{what}, {come:?}: it still asks"));
            }
            if matches!(come, Come::Asked) && (rounds > 8 || pages > honest.blobs.len() + 10) {
                wrong.push(format!("{what}: {rounds} rounds, {pages} pages of {}", pk.blobs.len()));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

// spec/commits.md §4, spec/sync.md §2: each page of a commit that waits is read so many times however the pages
// come, the commit examined once; a blob nobody waits for costs nothing; and commits lacking one page each of the
// same held tree keep what they lack alone.
#[test]
fn waiting_for_pages_costs_the_pages() {
    let (_small, mut nodes, t) = two();
    let costs = |f: &mut dyn FnMut()| {
        osis_base::costs::take();
        f();
        let all = osis_base::costs::take();
        ["pages read", "reach: blobs opened", "examine", "examine: signature"].map(|k| all.iter().find(|c| c.0 == k).map_or(0, |c| c.2))
    };
    for entries in [60, 600] {
        let pk = Forged { entries, ..HONEST }.by(&mut nodes[0], t);
        nodes[0].clock.advance(1);
        let other = Forged { entries, aspect: "t:keptmap.0", ..HONEST }.by(&mut nodes[0], t);
        nodes.iter().for_each(|p| p.clock.advance(1_000));
        for come in [Come::Asked, Come::One { last: false }, Come::One { last: true }] {
            let mut p = nodes[1].copy().unwrap();
            take(&mut p, &Package { blobs: Vec::new(), ..other.clone() });
            let mut pages = 0;
            let [read, opened, examined, signed] = costs(&mut || pages = give(&mut p, &pk, come).1 as u64);
            assert_eq!(p.engine.get(&t, &ak(HONEST.aspect)).unwrap(), Some(map(entries)));
            assert!(read <= 3 * pages && opened <= pages + 2 && examined <= 2 && signed <= 2, "{entries}, {come:?}: {pages} pages: read {read}, opened {opened}, examined {examined}, {signed} signatures");
            assert_eq!(costs(&mut || put(&mut p, vec![nodes_blob()])), [0; 4], "a blob nobody waits for");
            let left = asked(&mut p, &other).len();
            assert!(left > 0 && left < 20, "the other still asks, for {left}");
        }
    }
}

/// A blob nothing links.
fn nodes_blob() -> (BlobId, Vec<u8>) {
    let prefix = osis_blob::Prefix::new([3; 16], None).unwrap();
    let b = osis_blob::frame(&prefix, b"unrelated", &mut osis_crypto::SeededRng::from_u64(3)).unwrap().1;
    (osis_blob::blob_id(&b), b)
}

// spec/sync-streams.md §5: a part waits for its pages, and for nothing of the large values they hold.
#[test]
fn a_part_waits_for_its_pages_and_no_large_value() {
    let (_small, mut nodes, t) = two();
    let long = s(&"long ".repeat(200_000));
    let mut m = osis_engine::Mutation::new();
    let all = (0..60).map(|i| (s(&format!("k{i:04}")), if i == 30 { long.clone() } else { s(&format!("value {i:08}")) })).collect();
    m.set(t, &BIG, &Value::Map(all)).unwrap();
    let c = nodes[0].commit(m).unwrap().unwrap();
    let pk = nodes[0].engine.package(&c).unwrap().unwrap();
    let p = &mut nodes[1];
    let (_, pages) = give(p, &pk, Come::Asked);
    assert!(pages > 4 && pages < pk.blobs.len(), "{pages} of {}", pk.blobs.len());
    assert!(p.engine.pending().is_empty());
    let at = |i: i64| [osis_crdt::PathSeg::Key(s(&format!("k{i:04}")))];
    assert_eq!(p.engine.get_at(&t, &BIG.name(), &at(29)).unwrap(), Some(s("value 00000029")));
    assert!(p.engine.get_full(&t, &BIG.name()).is_err(), "a value not held whole");
    put(p, pk.blobs.clone());
    let Some(Value::Map(v)) = p.engine.get_full(&t, &BIG.name()).unwrap() else { panic!() };
    assert_eq!(v.get(&s("k0030")), Some(&long));
}

// spec/sync-compaction.md §2 Holding: an ephemeral commit of another is kept waiting only once its signature
// checks, and then applies as its pages come; a page of too many items is refused before it is read.
#[test]
fn an_ephemeral_commit_waits_for_its_pages_once_signed() {
    let (_small, mut nodes, t) = two();
    let pk = Forged { aspect: "t:emap+.0", ..HONEST }.by(&mut nodes[0], t);
    let e = &mut nodes[1].engine;
    let mut forged = osis_commit::CommitBlob::decode(&pk.bytes).unwrap();
    forged.sigs = osis_commit::Sigs::signed(&pk.id, &osis_crypto::ActingSecrets::new(forged.header.author(), [osis_crypto::ActingSecret::from_seed(&osis_crypto::Secret32::from_bytes([5; 32]))]).unwrap(), forged.sigs.inner_author.clone(), &mut osis_crypto::SeededRng::from_u64(0)).unwrap();
    assert_eq!(e.ingest_memory(&forged.encode()).unwrap_err().class(), ErrorClass::BadInput);
    assert!(!e.pends(&pk.id));
    assert_eq!(e.ingest_memory(&pk.bytes).unwrap(), osis_engine::Ingested::Pending(pk.id, Reason::WaitBlobs));
    put(&mut nodes[1], pk.blobs.clone());
    nodes[1].reexamine().unwrap();
    let e = &mut nodes[1].engine;
    assert!(e.holds_memory(&pk.id) && !e.pends(&pk.id));
    assert_eq!(e.get(&t, &ak("t:emap+.0")).unwrap(), Some(map(HONEST.entries)));
}

// spec/commits.md §4: commits linking the same pages are each woken by them.
#[test]
fn pages_two_commits_link() {
    let (_small, mut nodes, t) = two();
    let both = ["t:big.0", "t:map.0"].map(|aspect| Forged { aspect, ..HONEST }.by(&mut nodes[0], t));
    assert_eq!(both[0].blobs, both[1].blobs);
    take(&mut nodes[1], &Package { blobs: Vec::new(), ..both[1].clone() });
    give(&mut nodes[1], &both[0], Come::One { last: true });
    for a in ["t:big.0", "t:map.0"] {
        assert_eq!(nodes[1].engine.get_at(&t, &ak(a), &[osis_crdt::PathSeg::Key(s("k0007"))]).unwrap(), Some(s("value 00000007")), "{a}");
    }
}

// spec/commits.md §4: the device failing at any write of a page that comes loses no wait: opened again, the node
// asks for what it still lacks.
#[test]
fn a_fill_goes_on_past_failed_writes() {
    let (_small, mut nodes, t) = two();
    let pk = Forged { entries: 60, ..HONEST }.by(&mut nodes[0], t);
    let p = &mut nodes[1];
    take(p, &Package { blobs: Vec::new(), ..pk.clone() });
    for page in 0.. {
        let mut now = asked(p, &pk);
        if now.is_empty() {
            break;
        }
        now.truncate(1);
        let f = p.backend.faults().clone();
        f.at(page / 2 % 3, if page % 4 < 2 { osis_store::Fault::Fail } else { osis_store::Fault::Crash });
        _ = p.engine.put_blobs(now);
        f.revive();
        p.backend.power_cut();
        p.root.power_cut();
        p.restart(page).unwrap();
        // what failed comes again
        let now = asked(p, &pk).into_iter().take(1).collect();
        put(p, now);
    }
    assert_eq!(p.engine.get(&t, &ak(HONEST.aspect)).unwrap(), Some(map(60)));
}

// notes/local-store.md, Failed reads: a page that fails to read as its commit is taken is no page not held. The commit does not come to wait
// for a blob that is here, and is taken when it comes again.
#[test]
fn a_page_that_fails_to_read_is_not_waited_for() {
    use osis_engine::Ingested;
    let (_small, mut nodes, t) = two();
    let mut m = osis_engine::Mutation::new();
    m.set(t, &BIG, &Value::Map((0..30).map(|i| (s(&format!("key {i:04}")), s(&"x".repeat(60)))).collect())).unwrap();
    let c = nodes[0].commit(m).unwrap().unwrap();
    let pk = nodes[0].engine.package(&c).unwrap().unwrap();
    assert!(pk.blobs.len() > 2, "no pages");
    nodes[1].engine.put_blobs(pk.blobs).unwrap();
    nodes[1].restart(3).unwrap();
    let p = &mut nodes[1];
    let f = p.backend.faults().clone();
    for n in 1.. {
        f.fail_read(n, false);
        match p.engine.ingest(&pk.bytes, Vec::new()) {
            Err(e) => assert!(e.is_store(), "read {n}: {e:?}"),
            Ok(r) => {
                assert!(matches!(r, Ingested::Applied(_)) && f.fail_read(0, false) < n && n > 2, "read {n}: {r:?}");
                break;
            }
        }
    }
}
