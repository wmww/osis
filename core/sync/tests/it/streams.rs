//! Streams alone (osis_sync::streams): two sides over real stores, each serving and pulling
//! over one connection whose frames go through the real codec; the shared set, the engine's
//! opening and the fabric scripted. One test per rule of spec/sync-streams.md §3-§5 it implements,
//! and costs at n and 10n.

use osis_base::format::TOMBSTONE_LIFETIME_MS;
use osis_base::{BlobId, Tid, Time};
use osis_sync::types::{Unit, UnitName};
use osis_base::memo::StampedSet;
use osis_blob::{Along, Class, Prefix, Stamp, Wrap};
use osis_crypto::{KeyActor, Secret32, SeededRng, WRAP_LEN};
use osis_engine::sync::Holding;
use osis_proto::limits::{REPLY_BUDGET, SMALL_REPLY, TOP_BIT};
use osis_proto::{Code, Event, Id, Msg, Pull};
use osis_store::{MemoryBackend, MemoryRoot, RecordId};
use osis_sync::opens::{LeftAt, Member, Moved, Positions, Reported};
use osis_sync::session::{Incoming, To};
use osis_sync::store::Source;
use osis_sync::streams::{Ctx, Ground, INLINE_LIMIT, Opening, Rank, Shared, Streams, Wire};
use osis_sync::types::{Ask, ConnId, Entry, Result, SourceClass};
use osis_sync::Store;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;

/// The one connection, as each side names it.
const C: ConnId = ConnId(1);

// ---- the scripted parts ----

/// What a side did, in order: bodies opened and requests sent (shared by its `Table` and `Pipe`).
type Log = Rc<RefCell<Vec<(&'static str, u64)>>>;

/// The engine's part: what opened, and each blob's fill rank.
#[derive(Default)]
struct Table {
    opened: Vec<BlobId>,
    /// The same, each with the unit it opened under.
    opened_under: Vec<(Unit, BlobId)>,
    rank: BTreeMap<BlobId, Rank>,
    log: Log,
    /// Every body opens to a commit that pends here.
    pends: bool,
    /// Every body opens to a commit held here.
    held: bool,
    /// Bodies that opened to a pending commit and were not kept.
    unkept: Vec<BlobId>,
    /// Whether a relay-only blob opened is new here (none: it does not open).
    relay: Option<bool>,
    /// The next open under this unit fails (a store failure in the engine), once.
    fail_under: Option<Unit>,
    /// Record or list blobs counted here (opened before): `Ground::counted`.
    counted: std::collections::BTreeSet<BlobId>,
    /// Blobs that opened to what no entry keeps (`Opening::Taken`): `Ground::holds`.
    taken: std::collections::BTreeSet<BlobId>,
    /// Bodies held with no entry under any unit, by commit (`Ground::want`), and how many
    /// times one was asked for.
    bodies: BTreeMap<osis_base::CommitId, Vec<u8>>,
    asked: usize,
    /// The writers the roster here gives write, by `writer`: a stamp of another is taken by no store.
    writers: StampedSet<u8>,
    /// Set: the one `sealed` wrap a key held here opens.
    opens_by: Option<u8>,
    /// The pieces a commit waits for, and those it came to since the last look (`Ground::pieces_wanted`).
    pieces: BTreeSet<BlobId>,
    newly: Vec<BlobId>,
    /// Role commits refused until a write comes on one of these grants, and the grants written since the last look.
    lacks: BTreeMap<BlobId, BTreeSet<(osis_base::Actor, Tid)>>,
    grants: Vec<(osis_base::Actor, Tid)>,
    /// A role entry that is no commit reads as one of a later build.
    shut: bool,
    /// Role entries by which a writer's role ends as they open (`Ground::open`).
    ends: BTreeMap<BlobId, u8>,
}

impl Ground for Table {
    fn open(&mut self, s: &Unit, e: &Entry, _bytes: &[u8]) -> Result<Opening> {
        if self.fail_under == Some(*s) {
            self.fail_under = None;
            return Err(osis_sync::types::Error::Store(osis_store::Error::Corrupt("test: open fails")));
        }
        self.log.borrow_mut().push(("open", 0));
        self.opened.push(e.blob);
        self.opened_under.push((*s, e.blob));
        if let Some(w) = self.ends.get(&e.blob) {
            self.writers.remove(w);
        }
        if let Some(l) = self.lacks.get(&e.blob) {
            return Ok(Opening::Refused(l.clone()));
        }
        if self.pieces.contains(&e.blob) {
            self.taken.insert(e.blob);
            return Ok(Opening::Taken);
        }
        if e.role() && self.opens_by.is_some() {
            return Ok(if self.shut { Opening::NotOpen } else { Opening::Bad });
        }
        // a role commit is held, and stays as it came
        if e.role() {
            return Ok(Opening::Held);
        }
        Ok(match (self.pends, self.held) {
            (true, _) => Opening::Pends,
            (false, true) => Opening::Held,
            (false, false) => {
                self.taken.insert(e.blob);
                Opening::Taken
            }
        })
    }
    fn grants_written(&mut self, _f: &mut Option<osis_base::memo::Feed<(osis_base::Actor, Tid)>>) -> Vec<(osis_base::Actor, Tid)> {
        std::mem::take(&mut self.grants)
    }
    fn pieces_wanted(&mut self, _f: &mut Option<osis_base::memo::Feed<BlobId>>) -> Vec<BlobId> {
        std::mem::take(&mut self.newly)
    }
    fn holds(&mut self, b: &BlobId) -> bool {
        self.taken.contains(b)
    }
    fn stamp_taken(&mut self, s: &Unit, b: &BlobId, wrap: &Wrap, stamp: &Stamp) -> bool {
        let w = stamp.by.author.as_bytes()[0];
        self.writers.contains(&w) && stamp.verify(&writer(w).1.sign().verifying_key(), &s.name(), b, wrap).is_ok()
    }
    fn unkept(&mut self, _store: &Store, b: &BlobId) -> Result<()> {
        self.unkept.push(*b);
        Ok(())
    }
    fn rank(&mut self, _s: &Unit, b: &BlobId, w: &Wrap) -> Rank {
        if w.is_open() {
            return Rank::Role;
        }
        if let Some(x) = self.opens_by {
            return if *w == sealed(x) { Rank::Order(1) } else { Rank::Unopened };
        }
        self.rank.get(b).copied().unwrap_or(Rank::Unopened)
    }
    fn counted(&mut self, _s: &Unit, b: &BlobId) -> bool {
        self.counted.contains(b)
    }
    fn open_relay(&mut self, _s: &Unit, _e: &Entry, _bytes: &[u8]) -> Result<Option<bool>> {
        Ok(self.relay)
    }
    fn want(&mut self, _store: &Store, _s: &Unit, c: &osis_engine::sync::BodyId) -> Result<Option<osis_sync::streams::Given>> {
        self.asked += 1;
        Ok(self.bodies.get(&c.commit).map(|b| (b.clone(), sealed(7), None)))
    }
}

/// A frame on its way.
#[derive(Clone, Debug)]
enum Frame {
    Req(Id, Vec<u8>),
    Ans(Id, Vec<u8>),
    Push(Vec<u8>),
}

impl Frame {
    fn msg(&self) -> Msg {
        match self {
            Frame::Req(_, b) | Frame::Ans(_, b) | Frame::Push(b) => Msg::decode(b).unwrap(),
        }
    }
}

/// One side's sends.
#[derive(Default)]
struct Pipe {
    out: Vec<(ConnId, Frame)>,
    next: Id,
    /// Pushes refused (the push rule: no room).
    full: bool,
    /// The `max_reply` this side's Pulls ask, where a test sets one (pages of a few events).
    max_reply: Option<u64>,
    log: Log,
}

impl Wire for Pipe {
    fn request(&mut self, c: ConnId, mut m: Msg) -> Option<Id> {
        self.log.borrow_mut().push(("request", m.kind()));
        self.next += 1;
        let id = TOP_BIT | self.next;
        m.set_id(id);
        if let (Msg::Pull(p), Some(n)) = (&mut m, self.max_reply) {
            p.max_reply = n;
        }
        self.out.push((c, Frame::Req(id, m.encode())));
        Some(id)
    }
    fn answer(&mut self, c: ConnId, id: Id, mut m: Msg) {
        m.set_id(id);
        self.out.push((c, Frame::Ans(id, m.encode())));
    }
    fn push(&mut self, c: ConnId, m: Msg) -> bool {
        if self.full {
            return false;
        }
        self.out.push((c, Frame::Push(m.encode())));
        true
    }
}

/// The shared set as opens would hold it, and the reported positions it folds.
#[derive(Default)]
struct Open {
    members: BTreeMap<ConnId, BTreeMap<Unit, Member>>,
    record: Option<RecordId>,
    /// Connections whose peer has a record of its own (another source than `record`).
    records: BTreeMap<ConnId, RecordId>,
    positions: BTreeMap<ConnId, Positions>,
    /// Connections keeping no shared set yet (before a record or NoRecord).
    unagreed: BTreeSet<ConnId>,
    /// Sources nothing waits for.
    asides: BTreeSet<Source>,
}

static NONE: BTreeMap<Unit, Member> = BTreeMap::new();

impl Shared for Open {
    fn members(&self, c: ConnId) -> &BTreeMap<Unit, Member> {
        self.members.get(&c).unwrap_or(&NONE)
    }
    fn agreed(&self, c: ConnId) -> bool {
        !self.unagreed.contains(&c)
    }
    fn record(&self, c: ConnId) -> Option<RecordId> {
        self.records.get(&c).copied().or(self.record)
    }
    fn reported(&self, c: ConnId, s: &Unit) -> Option<osis_sync::types::Position> {
        self.members(c).get(s)?;
        self.positions.get(&c)?.get(s).map(|(p, _)| *p)
    }
    fn counts(&self, at: Source, _s: &Unit) -> bool {
        !self.asides.contains(&at)
    }
    fn gives(&self, c: ConnId, s: &Unit) -> bool {
        self.members(c).get(s).is_some_and(|m| m.own != SourceClass::Wanted)
    }
}

fn member() -> Member {
    Member { class: SourceClass::Reader, own: SourceClass::Reader }
}

struct Side {
    backend: MemoryBackend,
    root: MemoryRoot,
    store: Store,
    streams: Streams,
    table: Table,
    pipe: Pipe,
    open: Open,
    reported: Vec<Reported>,
    /// Reports opens folded.
    folded: usize,
    set: BTreeMap<Unit, Holding>,
    /// A step of it failed on its store (a planned `Fault`): it takes and sends nothing until
    /// restarted, as the driver closes every connection then.
    down: bool,
    /// A store fault is planned: only then may a step fail.
    faulty: bool,
}

impl Side {
    fn new(seed: u64) -> Side {
        let (backend, root) = (MemoryBackend::new(), MemoryRoot::new());
        let mut store = Store::open(Box::new(backend.clone()), Box::new(root.clone()), Box::new(SeededRng::from_u64(seed))).unwrap();
        let log = Log::default();
        let record = store.with_tx(|t| t.record_create([seed as u8; 32], &Tid::from_bytes([9; 15]))).unwrap();
        Side { backend, root, streams: Streams::new(store.clone()), store, table: Table { log: log.clone(), ..Table::default() }, pipe: Pipe { log, ..Pipe::default() }, open: Open { record: Some(record), ..Open::default() }, reported: Vec::new(), folded: 0, set: BTreeMap::new(), down: false, faulty: false }
    }

    /// Another peer record in this side's store.
    fn new_record(&mut self, r: u8) -> RecordId {
        self.store.with_tx(|t| t.record_create([r; 32], &Tid::from_bytes([9; 15]))).unwrap()
    }

    fn hold(&mut self, s: Unit, h: Holding) {
        self.set.insert(s, h);
        self.store.set_holdings(&[(s, Some(h))]).unwrap();
    }

    fn hold_all(&mut self) {
        self.store.set_holdings(&self.set.iter().map(|(s, h)| (*s, Some(*h))).collect::<Vec<_>>()).unwrap();
    }

    /// The store reopened over its device (a restart).
    fn restart(&mut self, seed: u64) {
        self.store = Store::open(Box::new(self.backend.clone()), Box::new(self.root.clone()), Box::new(SeededRng::from_u64(seed))).unwrap();
        self.hold_all();
        self.streams.set_store(self.store.clone());
    }

    /// A restart of the whole side: its store reopened and streams started from it, the
    /// connection gone (what opens kept of the shared set stays: a reconnect takes the record).
    fn restart_all(&mut self, seed: u64) {
        self.backend.faults().revive();
        self.down = false;
        self.faulty = false;
        self.restart(seed);
        self.streams = Streams::new(self.store.clone());
        self.pipe.out.clear();
        self.reported.clear();
        self.folded = 0;
        self.open.positions.clear();
    }

    fn with<T>(&mut self, now: u64, f: impl FnOnce(&mut Streams, &mut Ctx) -> T) -> T {
        let Side { store, streams, table, pipe, open, reported, folded, .. } = self;
        let mut ctx = Ctx { store, ground: table, wire: pipe, shared: &*open, now: Time(now), mono: osis_base::Mono(now), reported };
        let out = f(streams, &mut ctx);
        // opens folds the reports (and keeps them for the test to read)
        for r in reported.drain(*folded..).collect::<Vec<_>>() {
            open.positions.entry(r.conn()).or_default().take(r.clone());
            reported.push(r);
        }
        *folded = reported.len();
        out
    }

    fn join(&mut self, now: u64, s: Unit) {
        self.join_on(now, C, s);
    }

    fn join_on(&mut self, now: u64, c: ConnId, s: Unit) {
        self.join_as(now, c, s, member());
    }

    /// S a member on `c` as `m` says.
    fn join_as(&mut self, now: u64, c: ConnId, s: Unit, m: Member) {
        self.open.members.entry(c).or_default().insert(s, m);
        self.with(now, |st, ctx| st.member_moved(ctx, Moved::Joined(c, s)));
    }

    fn leave(&mut self, now: u64, s: Unit) {
        self.leave_as(now, s, false);
    }

    /// Member S leaves C as opens says (`forgot`: this node holds it no more).
    fn leave_as(&mut self, now: u64, s: Unit, forgot: bool) {
        if let Some(m) = self.open.members.get_mut(&C) {
            m.remove(&s);
        }
        if let Some(p) = self.open.positions.get_mut(&C) {
            p.forget(&s);
        }
        self.with(now, |st, ctx| st.member_moved(ctx, Moved::Left(C, s, LeftAt { src: osis_sync::store::Source::Conn(C), reported: None, forgot })));
    }

    /// Member S's reported position on C.
    fn reported_at(&self, s: Unit) -> Option<osis_sync::types::Position> {
        Shared::reported(&self.open, C, &s)
    }

    /// A durable entry of its own logged under a read S.
    fn log(&mut self, s: Unit, n: usize) -> BlobId {
        self.log_as(s, n, Class::Durable)
    }

    /// An entry of its own of `class` logged under a read S.
    fn log_as(&mut self, s: Unit, n: usize, class: Class) -> BlobId {
        let (b, bytes) = blob(n, class);
        let e = Entry { blob: b, wrap: sealed(n as u8), stamp: None, own: true, class, expires: None };
        assert_eq!(self.store.log(&s, e, Some(bytes)).unwrap(), Code::OK);
        b
    }

    fn src(&self) -> Source {
        self.open.record.map_or(Source::Conn(C), Source::Record)
    }

    /// A copy of its device, for `restore`.
    fn backup(&self) -> (MemoryBackend, MemoryRoot) {
        osis_base::copying::copying(|| (self.backend.test_copy(), self.root.test_copy()))
    }

    /// Its device replaced by `backup`, restarted whole.
    fn restore(&mut self, (backend, root): (MemoryBackend, MemoryRoot)) {
        self.backend = backend;
        self.root = root;
        self.restart_all(9);
    }
}

/// Two sides over one connection; `a` is the dialer only by name: both serve and pull.
struct Pair {
    a: Side,
    b: Side,
    now: u64,
    /// Frames held back instead of delivered (the fabric losing them), by a test's filter.
    held: Vec<(bool, Frame)>,
    /// Frames delivered, each way (`true`: a to b).
    seen: Vec<(bool, Msg)>,
}

impl Pair {
    fn new() -> Pair {
        Pair { a: Side::new(1), b: Side::new(2), now: 1_000, held: Vec::new(), seen: Vec::new() }
    }

    /// `a` logs one entry of `sid(1)`, which both read and share; run: the pair, S and the entry.
    fn read_one() -> (Pair, Unit, BlobId) {
        let mut p = Pair::new();
        let s = sid(1);
        let x = p.a.log(s, 100);
        p.shared_read(s);
        p.run();
        (p, s, x)
    }

    /// A pair keeping a unit in a blind store at both sides, writer 1 writing its thing.
    fn kept() -> (Pair, Unit) {
        let mut p = Pair::new();
        let k = Unit::kept(Tid::from_bytes([10; 15]));
        for side in [&mut p.a, &mut p.b] {
            side.hold(k, Holding::Kept);
            side.table.writers.insert(1);
        }
        (p, k)
    }

    /// A pair with each of `ids` read at both, a member both ways (`shared_read`).
    fn sharing(ids: &[Unit]) -> Pair {
        let mut p = Pair::new();
        for s in ids {
            p.shared_read(*s);
        }
        p
    }

    /// `b` keeping what it takes (`Table::held`) and holding an entry of S of its own, S shared
    /// read; not run.
    fn b_keeping(s: Unit) -> Pair {
        let mut p = Pair::new();
        p.b.table.held = true;
        p.b.log(s, 50);
        p.shared_read(s);
        p
    }

    /// S and T, `sid(1)` and `sid(2)`, shared (`sharing`), and an entry `a` logged of S taken;
    /// run: the pair, S and T.
    fn s_and_t() -> (Pair, Unit, Unit) {
        let (s, t) = (sid(1), sid(2));
        let mut p = Pair::sharing(&[s, t]);
        p.a.log(s, 100);
        p.run();
        (p, s, t)
    }

    /// S read at both, a member both ways.
    fn shared_read(&mut self, s: Unit) {
        self.a.hold(s, Holding::Read);
        self.b.hold(s, Holding::Read);
        self.join(s);
    }

    /// S a member both ways.
    fn join(&mut self, s: Unit) {
        self.a.join(self.now, s);
        self.b.join(self.now, s);
    }

    /// A reconnect: each side's connection takes its record again, its members kept.
    fn take_again(&mut self) {
        for side in [&mut self.a, &mut self.b] {
            let rec = side.open.record.unwrap();
            side.with(self.now, |st, ctx| st.member_moved(ctx, Moved::Taken(C, rec, false)));
        }
    }

    /// Delivers until nothing moves, settling both sides between deliveries; `drop` loses a frame
    /// (a to b when its flag is true).
    fn run_with(&mut self, mut drop: impl FnMut(bool, &Msg) -> bool) {
        self.run_on(&[C], |ab, _, m| drop(ab, m));
    }

    /// As `run_with`, over each of `conns` (each names the one connection at both sides).
    fn run_on(&mut self, conns: &[ConnId], mut drop: impl FnMut(bool, ConnId, &Msg) -> bool) {
        for _ in 0..10_000 {
            let now = self.now;
            for side in [&mut self.a, &mut self.b] {
                if side.down {
                    continue;
                }
                // a step fails on its store only where a fault was planned
                if let Err(e) = side.with(now, |s, c| s.tick(c)) {
                    assert!(side.faulty, "{e}");
                    side.down = true;
                }
                if side.down {
                    side.pipe.out.clear();
                }
            }
            let on = |out: &mut Vec<(ConnId, Frame)>| {
                let (here, rest): (Vec<_>, Vec<_>) = std::mem::take(out).into_iter().partition(|(c, _)| conns.contains(c));
                *out = rest;
                here
            };
            let mut q: VecDeque<(bool, ConnId, Frame)> = on(&mut self.a.pipe.out).into_iter().map(|(c, f)| (true, c, f)).chain(on(&mut self.b.pipe.out).into_iter().map(|(c, f)| (false, c, f))).collect();
            if q.is_empty() {
                return;
            }
            while let Some((ab, conn, f)) = q.pop_front() {
                let m = f.msg();
                if drop(ab, conn, &m) {
                    self.held.push((ab, f));
                    continue;
                }
                let to = if ab { &mut self.b } else { &mut self.a };
                if to.down {
                    continue;
                }
                self.seen.push((ab, m.clone()));
                let inc = match f {
                    Frame::Req(id, _) => Incoming::Request(id, m),
                    Frame::Ans(id, _) => Incoming::Reply(To::Streams, id, m),
                    Frame::Push(_) => Incoming::Push(m),
                };
                to.with(now, |s, c| s.message(c, conn, inc));
            }
        }
        panic!("streams did not settle");
    }

    fn run(&mut self) {
        self.run_with(|_, _| false);
    }

    /// Delivers the frames held back, in order.
    fn release(&mut self) {
        for (ab, f) in std::mem::take(&mut self.held) {
            let to = if ab { &mut self.b } else { &mut self.a };
            deliver(to, self.now, f);
        }
    }

    /// Messages of `kind` delivered from b to a (b's requests and pushes).
    fn sent_by_b(&self, kind: u64) -> Vec<&Msg> {
        self.seen.iter().filter(|(ab, m)| !*ab && m.kind() == kind).map(|(_, m)| m).collect()
    }

    fn sent_by_a(&self, kind: u64) -> Vec<&Msg> {
        self.seen.iter().filter(|(ab, m)| *ab && m.kind() == kind).map(|(_, m)| m).collect()
    }
}

fn sid(b: u8) -> Unit {
    Unit::thing(Tid::from_bytes([b; 15]))
}

/// A blob of `class` with `n` bytes of payload.
fn blob(n: usize, class: Class) -> (BlobId, Vec<u8>) {
    let mut rng = SeededRng::from_u64(n as u64 ^ 0x5eed);
    let p = Prefix::new([n as u8; 16], None).unwrap().with_class(class);
    let (_, bytes) = osis_blob::frame(&p, &vec![n as u8; n], &mut rng).unwrap();
    (osis_blob::blob_id(&bytes), bytes)
}

fn knows(side: &Side, from: Source, s: Unit, b: BlobId) -> bool {
    side.streams.knows(from, Some(C), &s, &b)
}

// spec/sync-opens.md §4 (shared set): a side keeping no shared set on a connection yet answers
// its shared-set requests 14 (spec/wire.md §11.2 Shared-set request ids: Pull, Fetch, Want).
#[test]
fn no_shared_set_yet_answers_pull_fetch_want_14() {
    let mut side = Side::new(1);
    let s = sid(1);
    side.hold(s, Holding::Read);
    side.open.members.entry(C).or_default().insert(s, member());
    side.open.unagreed.insert(C);
    let asks = [
        Msg::Pull(Box::new(Pull { id: TOP_BIT | 1, ..plain_pull(None, vec![(s, None)], 32_768) })),
        Msg::Fetch { id: TOP_BIT | 2, max_reply: 32_768, ids: vec![(s.name(), vec![BlobId([1; 32])])] },
        Msg::Want { id: TOP_BIT | 3, max_reply: 32_768, ids: vec![(s.name(), vec![osis_proto::WantId { commit: osis_base::CommitId([1; 32]), ends: None }])] },
    ];
    for m in asks {
        let (id, kind) = (m.id(), m.kind());
        side.with(0, |st, c| st.message(c, C, Incoming::Request(id, m)));
        let (_, f) = side.pipe.out.pop().unwrap();
        assert_eq!(f.msg(), Msg::Error { id, code: Code::DECLINED }, "kind {kind}");
    }
}

/// A server-level exchange: one Pull request into `side`, its answer.
fn pull_at(side: &mut Side, now: u64, p: Pull) -> osis_proto::PullReply {
    let id = TOP_BIT | 77;
    side.with(now, |s, c| s.message(c, C, Incoming::Request(id, Msg::Pull(Box::new(Pull { id, ..p })))));
    let (_, f) = side.pipe.out.pop().unwrap();
    match f.msg() {
        Msg::PullReply(r) => *r,
        m => panic!("not a PullReply: {m:?}"),
    }
}

fn plain_pull(cursor: Option<Vec<u8>>, joins: Vec<(Unit, Option<Vec<u8>>)>, max_reply: usize) -> Pull {
    let cur = |c: Option<Vec<u8>>| c.map(|c| osis_proto::Cursor::new(c).unwrap());
    Pull { id: 0, cursor: cur(cursor), joins: joins.into_iter().map(|(s, c)| (s.name(), cur(c))).collect(), inline_limit: 0, max_reply: max_reply as u64, follow: false, ephemeral: false, anchor: None }
}

fn added(r: &[(UnitName, Event)]) -> Vec<BlobId> {
    r.iter().filter_map(|(_, e)| if let Event::Added { blob_id, .. } = e { Some(*blob_id) } else { None }).collect()
}

// ---- kept in a blind store ----

/// Writer `n`: whom it signs as, and its key.
fn writer(n: u8) -> (Along, KeyActor) {
    let key = KeyActor::from_seed(&Secret32::from_bytes([n; 32]));
    (Along { author: Tid::from_bytes([n; 15]), key: Some(key.id()), path: Default::default() }, key)
}

fn sealed(n: u8) -> Wrap {
    Wrap::Sealed([n; WRAP_LEN])
}

/// `b` under `s` stamped by writer `w`, or (none) a role entry.
fn entry(s: &Unit, b: BlobId, w: Option<u8>) -> Entry {
    let wrap = if w.is_some() { sealed(3) } else { Wrap::Open([3; osis_crypto::OPEN_WRAP_LEN]) };
    let stamp = w.map(writer).map(|(by, key)| Stamp::sign(key.sign(), by.into(), &s.name(), &b, &wrap));
    Entry { blob: b, wrap, stamp, own: false, class: Class::Durable, expires: None }
}

impl Side {
    /// A fresh blob of `n` bytes in this side's store under `s`, stamped by writer 1, or (not `good`) by
    /// writer 2, to whom no roster here gives a role.
    fn stamped(&mut self, s: &Unit, n: usize, good: bool) -> BlobId {
        self.takes(s, n, Some(if good { 1 } else { 2 }))
    }

    fn takes(&mut self, s: &Unit, n: usize, w: Option<u8>) -> BlobId {
        let (b, bytes) = blob(n, Class::Durable);
        assert_eq!(self.store.take(s, &entry(s, b, w), bytes, &[]).unwrap(), Code::OK);
        b
    }
}

fn caps(policy: &[(&str, u64)]) -> osis_engine::sync::Caps {
    osis_engine::sync::Caps { policy: policy.iter().map(|(k, v)| (k.to_string(), *v)).collect(), ..Default::default() }
}

// ---- the tests ----

// spec/sync-streams.md §4 (Stream): a member is pulled by one stream: listed from the start, its
// bodies taken (inline while it has one source), then each later run pushed as a Stream; the
// requester knows what the source holds and is caught up.
#[test]
fn listed_then_pushed() {
    let mut p = Pair::new();
    let s = sid(1);
    let x: Vec<BlobId> = (0..3).map(|i| p.a.log(s, 100 + i)).collect();
    p.shared_read(s);
    p.run();
    for b in &x {
        assert!(knows(&p.b, p.b.src(), s, *b));
    }
    assert_eq!(p.b.table.opened.len(), 3, "inline bodies opened");
    assert!(p.b.streams.caught_up(C, &s));
    let y = p.a.log(s, 200);
    p.run();
    assert!(knows(&p.b, p.b.src(), s, y));
    let streams = p.sent_by_a(43);
    assert!(streams.iter().any(|m| matches!(m, Msg::Stream(st) if added(&st.events) == [y] && st.seq == 0 && st.cursor.is_some())));
    assert!(p.b.streams.caught_up(C, &s));
    assert!(p.b.streams.known().present(&s, &y));
}

// spec/sync-streams.md §4 (Stream: both sides pull): whoever dialed, each side pulls
// the other.
#[test]
fn both_sides_pull() {
    let mut p = Pair::new();
    let s = sid(1);
    let x = p.a.log(s, 100);
    let y = p.b.log(s, 101);
    p.shared_read(s);
    p.run();
    assert!(knows(&p.b, p.b.src(), s, x));
    assert!(knows(&p.a, p.a.src(), s, y));
    assert!(!p.sent_by_a(41).is_empty() && !p.sent_by_b(41).is_empty());
}

// spec/sync-streams.md §4 (Applying: a message applies as its rows, Reports), spec/sync-judgement.md
// §4 (What a source holds: a row per entry shown, its body fetched by its want): a body
// announced without bytes is a row once its message applies, the cursor stored and reported with
// it; S is not caught up there until the body is fetched.
#[test]
fn cursor_stored_with_the_rows_it_covers() {
    let mut p = Pair::new();
    let s = sid(1);
    let big = p.a.log(s, 40_000);
    p.shared_read(s);
    p.run_with(|ab, m| ab && m.kind() == 20);
    assert!(!p.b.streams.caught_up(C, &s), "a body to fetch keeps S busy");
    assert!(!p.sent_by_b(44).is_empty(), "the message applied as its rows");
    assert!(knows(&p.b, p.b.src(), s, big), "the row kept before its body");
    assert!(p.b.table.opened.is_empty());
    // the fetch answered: applied, stored, reported
    let held = std::mem::take(&mut p.held);
    for (_, f) in held {
        let m = f.msg();
        let Frame::Ans(id, _) = f else { continue };
        p.b.with(p.now, |st, c| st.message(c, C, Incoming::Reply(To::Streams, id, m)));
    }
    p.run();
    assert_eq!(p.b.table.opened, [big]);
    assert!(p.a.reported_at(s).is_some());
    assert!(p.b.streams.caught_up(C, &s));
}

// spec/sync-judgement.md §4 (Inputs first: a delete or a logging again at a source waits while
// its stream shows an entry this node wants and lacks): b is shown a body it wants and fetches;
// the source shows one wanted until the fetch brings it, and none after.
#[test]
fn a_source_shows_an_entry_wanted_until_it_is_held() {
    let mut p = Pair::new();
    let s = sid(1);
    let big = p.a.log(s, 40_000);
    p.shared_read(s);
    assert!(!p.b.streams.shows_wanted(p.b.src(), &s));
    p.run_with(|ab, m| ab && m.kind() == 20);
    assert!(knows(&p.b, p.b.src(), s, big));
    assert!(p.b.streams.shows_wanted(p.b.src(), &s), "a body to fetch is wanted");
    let held = std::mem::take(&mut p.held);
    for (_, f) in held {
        let m = f.msg();
        let Frame::Ans(id, _) = f else { continue };
        p.b.with(p.now, |st, c| st.message(c, C, Incoming::Reply(To::Streams, id, m)));
    }
    p.run();
    assert_eq!(p.b.table.opened, [big]);
    assert!(!p.b.streams.shows_wanted(p.b.src(), &s), "held: wanted no more");
}

// spec/sync-judgement.md §4 (Inputs first: waits while the source shows an entry it gives),
// hostile source: one showing a body it answers with none stalls no delete or logging again
// toward it; its rejoin shows the body again until answered again.
#[test]
fn a_source_answering_an_entry_none_shows_it_wanted_no_more() {
    let mut p = Pair::new();
    let s = sid(1);
    let big = p.a.log(s, 40_000);
    p.shared_read(s);
    p.run_with(|ab, m| ab && m.kind() == 20);
    assert!(p.b.streams.shows_wanted(p.b.src(), &s), "a body to fetch is wanted");
    let answers = std::mem::take(&mut p.held);
    let [(_, Frame::Ans(id, _))] = answers.as_slice() else { panic!("one Fetch answered, held: {answers:?}") };
    let items = vec![osis_proto::Fetched { blob_id: big, entry: None }];
    p.b.with(p.now, |st, c| st.message(c, C, Incoming::Reply(To::Streams, *id, Msg::FetchReply { id: *id, items })));
    assert!(knows(&p.b, p.b.src(), s, big), "still shown");
    assert!(!p.b.streams.shows_wanted(p.b.src(), &s), "answered none: no wait on it");
}

// spec/sync-streams.md §5 (First sync: it ends when nothing is left to fetch; a node that stopped
// part way goes on from what it listed, without listing again): b's listing of S from the start is
// read to its end with a body's fetch held back, and b restarts. The stored place means no listing
// again; S's first sync ends once the fetch after the restart brings the body. Fails with the end
// kept as a mark in memory (lost at the restart), or ended before the body comes.
#[test]
fn a_first_sync_stopped_after_its_listing_ends_once_its_bodies_come() {
    let mut p = Pair::new();
    let s = sid(1);
    let big = p.a.log(s, 40_000);
    p.shared_read(s);
    p.run_with(|ab, m| ab && m.kind() == 20);
    assert!(knows(&p.b, p.b.src(), s, big), "listed to its end");
    assert!(!p.b.store.first_synced(&s).unwrap(), "a body is still to fetch");
    p.held.clear();
    p.b.restart_all(7);
    p.a.streams.closed(C);
    let from = p.seen.len();
    p.join(s);
    p.run_with(|ab, m| ab && m.kind() == 20);
    assert!(p.seen[from..].iter().all(|(ab, m)| *ab || !matches!(m, Msg::Pull(q) if q.cursor.is_none())), "not listed again");
    assert!(!p.b.store.first_synced(&s).unwrap(), "the body is still to fetch");
    p.held.clear();
    p.a.streams.closed(C);
    p.b.streams.closed(C);
    p.join(s);
    p.run();
    assert_eq!(p.b.table.opened, [big], "fetched");
    assert!(p.b.store.first_synced(&s).unwrap(), "the first sync ended");
}

// spec/sync-streams.md §5 (First sync: it ends at the listing's end): b's whole listing of S
// comes in pages of inline entries, nothing to fetch; with its second page held back, S's first
// sync has not ended, and it ends once the rest is read. Fails with the first page's place
// (S at the stream in memory) taken as the listing's end.
#[test]
fn a_first_sync_waits_for_its_listings_last_page() {
    let mut p = Pair::new();
    let s = sid(1);
    for i in 0..50 {
        p.a.log(s, 2_000 + i);
    }
    p.b.pipe.max_reply = Some(SMALL_REPLY as u64);
    p.shared_read(s);
    let mut replies = 0;
    p.run_with(|ab, m| {
        if ab && m.kind() == 42 {
            replies += 1;
        }
        ab && m.kind() == 42 && replies > 1
    });
    assert!(!p.b.table.opened.is_empty() && p.b.table.opened.len() < 50, "a page applied, not all");
    assert!(!p.b.store.first_synced(&s).unwrap(), "the listing has pages left");
    p.release();
    p.run();
    assert_eq!(p.b.table.opened.len(), 50);
    assert!(p.b.store.first_synced(&s).unwrap(), "the first sync ended");
}

// spec/sync-streams.md §5 (First sync), notes/principles.md (work in proportion to what changes):
// n units shared read, each with a body b fetches; each unit's first sync is judged a bounded
// number of times however many units there are (at n and 10n), and each ends.
#[test]
fn a_first_sync_judges_each_unit_a_bounded_number_of_times() {
    let count = |n: usize| {
        let ids: Vec<Unit> = (1..=n as u8).map(sid).collect();
        let mut p = Pair::new();
        for (i, s) in ids.iter().enumerate() {
            p.a.log(*s, 40_000 + i);
        }
        osis_base::costs::take();
        for s in &ids {
            p.shared_read(*s);
        }
        p.run();
        assert!(ids.iter().all(|s| p.b.store.first_synced(s).unwrap()), "each first sync ended");
        osis_base::costs::take().iter().filter(|(name, _, _)| *name == "streams: first sync").map(|(_, _, c)| c).sum::<u64>()
    };
    let (small, large) = (count(3), count(30));
    println!("first sync judged {small} at 3, {large} at 30");
    assert!(small > 0 && large * 3 <= small * 30, "{small} at n, {large} at 10n");
}

// spec/sync-streams.md §4 (Pushes: seq), the storm-489005 scenario: a lost push is
// noticed by the next Stream's seq; the requester applies none after it, is not caught up, and
// reads again from its stored cursor, ephemeral entries listed again.
#[test]
fn lost_push_read_again_by_seq() {
    let s = sid(1);
    let mut p = Pair::sharing(&[s]);
    p.run();
    let x = p.a.log(s, 100);
    let mut lost = false;
    p.run_with(|ab, m| {
        let hit = ab && m.kind() == 43 && !lost;
        lost |= hit;
        hit
    });
    assert!(lost);
    assert!(!knows(&p.b, p.b.src(), s, x));
    // the next push has seq 1: a gap; while its Pull is out, not caught up
    let y = p.a.log(s, 101);
    let before = p.sent_by_b(41).len();
    p.run_with(|ab, m| !ab && m.kind() == 41);
    assert!(!p.b.streams.caught_up(C, &s), "a gap denies caught up");
    for (_, f) in std::mem::take(&mut p.held) {
        let Frame::Req(id, _) = f else { continue };
        let m = f.msg();
        p.seen.push((false, m.clone()));
        p.a.with(p.now, |st, c| st.message(c, C, Incoming::Request(id, m)));
    }
    p.run();
    let pulls = p.sent_by_b(41);
    assert_eq!(pulls.len(), before + 1, "read again");
    assert!(matches!(pulls.last().unwrap(), Msg::Pull(q) if q.ephemeral), "ephemeral listed again after a dropped push");
    assert!(knows(&p.b, p.b.src(), s, x) && knows(&p.b, p.b.src(), s, y));
    assert!(p.b.streams.caught_up(C, &s));
}

// spec/sync-streams.md §4 (Reading: filtered by the connection's shared set): a member the
// server no longer shares gets no later event.
#[test]
fn served_by_the_shared_set_now() {
    let (s, t) = (sid(1), sid(2));
    let mut p = Pair::sharing(&[s, t]);
    p.run();
    p.a.open.members.get_mut(&C).unwrap().remove(&s);
    let x = p.a.log(s, 100);
    let y = p.a.log(t, 101);
    p.run();
    assert!(!knows(&p.b, p.b.src(), s, x));
    assert!(knows(&p.b, p.b.src(), t, y));
    assert!(p.sent_by_a(43).iter().all(|m| matches!(m, Msg::Stream(st) if st.events.iter().all(|(x, _)| *x != s.name()))));
}

// spec/sync-streams.md §3 (Cursor: one naming no position of this history):
// a cursor from another store's log is no cursor: every member from the start, whole.
#[test]
fn a_cursor_of_another_history_lists_whole() {
    let mut a = Side::new(1);
    let mut other = Side::new(3);
    let s = sid(1);
    a.hold(s, Holding::Read);
    other.hold(s, Holding::Read);
    let x = a.log(s, 100);
    other.log(s, 101);
    let foreign = other.store.read_log(&std::collections::BTreeSet::from([s]), None, 10).unwrap().cursor;
    a.open.members.entry(C).or_default().insert(s, member());
    let r = pull_at(&mut a, 1, plain_pull(foreign, vec![], REPLY_BUDGET));
    assert!(r.whole && !r.trimmed);
    assert_eq!(added(&r.events), [x]);
    let own = r.cursor.unwrap().into_bytes();
    let r = pull_at(&mut a, 1, plain_pull(Some(own), vec![], REPLY_BUDGET));
    assert!(!r.whole && r.events.is_empty());
}

// spec/sync-streams.md §3 (Cursor: a restart keeps the incarnations before it): after
// a store restart, a cursor from before it resumes; no listing from the start.
#[test]
fn a_restart_honours_earlier_cursors() {
    let mut a = Side::new(1);
    let s = sid(1);
    a.hold(s, Holding::Read);
    a.log(s, 100);
    a.open.members.entry(C).or_default().insert(s, member());
    let c = pull_at(&mut a, 1, plain_pull(None, vec![], REPLY_BUDGET)).cursor.unwrap().into_bytes();
    a.restart(9);
    let y = a.log(s, 101);
    let r = pull_at(&mut a, 2, plain_pull(Some(c), vec![], REPLY_BUDGET));
    assert!(!r.whole);
    assert_eq!(added(&r.events), [y]);
}

// spec/wire.md §11.2 (Pull: whole), spec/sync-streams.md §3 (Node log: a listing from the start is
// the live set and recent deletions): a whole reply carries the deletion events the
// log holds, so a requester that knew the entry learns it left.
#[test]
fn a_whole_listing_carries_deletions() {
    let mut a = Side::new(1);
    let s = sid(1);
    a.hold(s, Holding::Read);
    let x = a.log(s, 100);
    a.store.drop_entry(&s, &x, Vec::new()).unwrap();
    a.open.members.entry(C).or_default().insert(s, member());
    let r = pull_at(&mut a, 1, plain_pull(None, vec![], REPLY_BUDGET));
    assert!(r.whole);
    assert!(r.events.contains(&(s.name(), Event::Deleted(x))));
}

// spec/sync-streams.md §4 (Applying: a listing never treats an absent entry as deleted, except
// one from the start read to its end): a trimmed whole listing
// replaces what the source holds as present, and leaves the requester's own store alone.
#[test]
fn absence_is_no_deletion_but_from_the_start() {
    let mut p = Pair::new();
    let s = sid(1);
    let x = p.a.log(s, 100);
    let own = p.b.log(s, 300);
    // b holds x too: what a's stream showed is no ground to drop it here
    assert_eq!(p.b.log(s, 100), x);
    p.shared_read(s);
    p.run();
    assert!(knows(&p.b, p.b.src(), s, x));
    // b goes away; a drops x and its deletion event leaves a's log: b's cursor is below the horizon
    p.b.leave(p.now, s);
    p.a.leave(p.now, s);
    p.a.store.drop_entry(&s, &x, Vec::new()).unwrap();
    p.a.log(s, 101);
    p.now += TOMBSTONE_LIFETIME_MS + 1;
    p.a.store.settle_at(Time(p.now)).unwrap();
    p.join(s);
    p.run();
    let replies: Vec<_> = p.sent_by_a(42).into_iter().filter_map(|m| if let Msg::PullReply(r) = m { Some(r.clone()) } else { None }).collect();
    assert!(replies.last().unwrap().trimmed);
    assert!(!knows(&p.b, p.b.src(), s, x), "a trimmed listing replaced what a holds");
    assert!(p.b.store.entry(&s, &own).unwrap().is_some(), "nothing of b's own store goes");
    assert!(p.b.store.entry(&s, &x).unwrap().is_some(), "not what the source showed and lost either");
}

// spec/sync-streams.md §4 (Joining: a member newly shared joins; Reports: a member opened on the
// connection has no reported position until a join names it): b's stream stands
// past S's entry (taken on another connection while S was not shared); on a new connection a opens
// S before b's first Pull, which crosses the open and does not name S. Its cursor names no position
// for S (failed: the first Pull's cursor stood for every member it did not join, past an entry b
// never received, so b never got that entry). Once b
// opens S too it joins, and S stands where that join is read to.
#[test]
fn a_first_pull_crossing_an_open_names_no_position_for_it() {
    const C2: ConnId = ConnId(2);
    let mut p = Pair::new();
    let (s, t) = (sid(1), sid(2));
    for x in [s, t] {
        p.a.hold(x, Holding::Read);
        p.b.hold(x, Holding::Read);
    }
    let x = p.a.log(s, 100);
    p.a.log(t, 200);
    p.join(t);
    p.run();
    assert!(!p.b.table.opened_under.contains(&(s, x)), "S not shared on C");
    p.a.open.positions.entry(C2).or_default().opened(s);
    p.a.join_on(p.now, C2, s);
    p.a.join_on(p.now, C2, t);
    p.b.join_on(p.now, C2, t);
    p.run_on(&[C2], |_, _, _| false);
    assert!(p.sent_by_b(41).iter().any(|m| matches!(m, Msg::Pull(pl) if pl.cursor.is_some())), "b's first Pull on C2 names its cursor");
    assert_eq!(Shared::reported(&p.a.open, C2, &s), None, "no position for S, unnamed");
    assert!(Shared::reported(&p.a.open, C2, &t).is_some(), "T's is the stream's");
    p.b.join_on(p.now, C2, s);
    p.run_on(&[C2], |_, _, _| false);
    assert!(p.b.table.opened_under.contains(&(s, x)), "b joined S and was served its entry");
    assert!(Shared::reported(&p.a.open, C2, &s).is_some(), "S's position, its join named");
}

// spec/sync-streams.md §4 (Joining: a join in pages keeps its own position), and
// spec/sync-streams.md §4 (Reports: a join's own until the message merging it is
// covered).
#[test]
fn a_join_in_pages_keeps_its_position() {
    let mut a = Side::new(1);
    let (s, t) = (sid(1), sid(2));
    a.hold(s, Holding::Read);
    a.hold(t, Holding::Read);
    for i in 0..300 {
        a.log(t, 1000 + i);
    }
    a.log(s, 100);
    a.open.members.entry(C).or_default().insert(s, member());
    let c = pull_at(&mut a, 1, plain_pull(None, vec![], REPLY_BUDGET)).cursor.unwrap().into_bytes();
    a.with(1, |st, cx| st.message(cx, C, Incoming::Push(Msg::Applied { cursor: osis_proto::Cursor::new(c.clone()).unwrap(), stored: true, anchor: None })));
    assert!(a.reported_at(s).is_some(), "the stream's position");
    a.open.members.get_mut(&C).unwrap().insert(t, member());
    let r = pull_at(&mut a, 1, plain_pull(Some(c.clone()), vec![(t, None)], SMALL_REPLY));
    let [(jt, Some(jc))] = r.joins.as_slice() else { panic!("the join is in pages: {:?}", r.joins) };
    assert_eq!(*jt, t.name());
    let first = added(&r.events).len();
    assert!(first > 0 && first < 300);
    assert_eq!(a.reported_at(t), None, "joined from the start: no position yet");
    let mut seen = first;
    let mut jc = jc.clone().into_bytes();
    let mut stream = r.cursor.unwrap().into_bytes();
    loop {
        let r = pull_at(&mut a, 1, plain_pull(Some(stream.clone()), vec![(t, Some(jc.clone()))], SMALL_REPLY));
        seen += added(&r.events).len();
        stream = r.cursor.unwrap().into_bytes();
        match r.joins.as_slice() {
            [(_, Some(c))] => jc = c.clone().into_bytes(),
            [] => break,
            j => panic!("{j:?}"),
        }
    }
    assert_eq!(seen, 300, "every event of the join, each once");
    assert_eq!(a.reported_at(t), None, "its own position until an Applied covers the merge");
    // merged: the member follows the stream once an Applied covers the merging reply
    a.with(1, |st, cx| st.message(cx, C, Incoming::Push(Msg::Applied { cursor: osis_proto::Cursor::new(stream.clone()).unwrap(), stored: true, anchor: None })));
    assert!(a.reported.contains(&Reported::Merged(C, t)));
    assert_eq!(a.reported_at(t), a.reported_at(s));
}

// spec/sync-streams.md §4 (Reports: a join's own until the message merging it is
// covered), spec/sync-streams.md §4 (Reports: an Applied covers its message and every earlier one):
// coverage is by message order, never by position. An Applied of a reply sent before the merging
// one, naming the very position the merge stood at, covers no merge (failed: a server took any
// Applied at or past the merge's position as covering it). A merging reply asking no report is
// covered by the next message that asks one.
#[test]
fn a_merge_is_covered_by_its_own_message_not_an_earlier_one() {
    let applied = |a: &mut Side, c: &[u8]| a.with(1, |st, cx| st.message(cx, C, Incoming::Push(Msg::Applied { cursor: osis_proto::Cursor::new(c.to_vec()).unwrap(), stored: true, anchor: None })));
    let mut a = Side::new(1);
    let (s, t, u) = (sid(1), sid(2), sid(3));
    for x in [s, t, u] {
        a.hold(x, Holding::Read);
    }
    a.log(t, 200);
    a.log(s, 100);
    a.open.members.entry(C).or_default().insert(s, member());
    let first = pull_at(&mut a, 1, plain_pull(None, vec![], REPLY_BUDGET));
    assert!(first.report);
    let c1 = first.cursor.unwrap().into_bytes();
    // T joins from the start while the first reply is not reported: the join reads to the log's
    // end, where the stream already stands, and merges
    a.open.members.get_mut(&C).unwrap().insert(t, member());
    let r = pull_at(&mut a, 1, plain_pull(Some(c1.clone()), vec![(t, None)], REPLY_BUDGET));
    assert!(r.joins.is_empty() && r.report, "merged, asking a report: {:?}", r.joins);
    let c2 = r.cursor.unwrap().into_bytes();
    applied(&mut a, &c1);
    assert!(a.reported_at(s).is_some(), "the stream's position");
    assert_eq!(a.reported_at(t), None, "an Applied of the earlier reply covers no merge");
    applied(&mut a, &c2);
    assert!(a.reported.contains(&Reported::Merged(C, t)));
    assert_eq!(a.reported_at(t), a.reported_at(s));
    // U, with nothing logged, joins with every message reported: the merging reply asks no report
    a.open.members.get_mut(&C).unwrap().insert(u, member());
    let r = pull_at(&mut a, 1, plain_pull(Some(c2.clone()), vec![(u, None)], REPLY_BUDGET));
    assert!(r.joins.is_empty() && !r.report, "merged, asking no report");
    let c3 = r.cursor.unwrap().into_bytes();
    applied(&mut a, &c2);
    applied(&mut a, &c3);
    assert_eq!(a.reported_at(u), None, "no Applied covers the reply yet");
    a.log(s, 101);
    let r = pull_at(&mut a, 1, plain_pull(Some(c3), vec![], REPLY_BUDGET));
    assert!(r.report);
    applied(&mut a, &r.cursor.unwrap().into_bytes());
    assert!(a.reported.contains(&Reported::Merged(C, u)), "the next message asking a report covers the merge");
}

// spec/sync-streams.md §4 (Applying: a whole reply covers the members its Pull went out for;
// Joining): T joins while b's first Pull, a whole listing of S alone, is out; the reply puts S at
// the stream, not T, whose join is still owed. That join's Pull is lost with the connection, and
// the reconnect joins T from the start: a's entry under T is listed.
#[test]
fn a_member_joined_while_a_whole_listing_is_out_joins_from_the_start() {
    let mut p = Pair::new();
    let (s, t) = (sid(1), sid(2));
    for side in [&mut p.a, &mut p.b] {
        side.hold(s, Holding::Read);
        side.hold(t, Holding::Read);
    }
    p.a.log(s, 100);
    let x = p.a.log(t, 200);
    p.shared_read(s);
    p.run_with(|ab, m| ab && matches!(m, Msg::PullReply(r) if r.whole));
    let (_, reply) = p.held.pop().expect("the whole reply held back");
    p.join(t);
    let Frame::Ans(id, _) = reply else { panic!("a reply") };
    p.b.with(p.now, |st, cx| st.message(cx, C, Incoming::Reply(To::Streams, id, reply.msg())));
    p.run_with(|ab, m| !ab && matches!(m, Msg::Pull(q) if q.joins.iter().any(|(j, _)| *j == t.name())));
    assert!(!knows(&p.b, p.b.src(), t, x), "T's join lost");
    p.a.streams.closed(C);
    p.b.streams.closed(C);
    for side in [&mut p.a, &mut p.b] {
        side.join(p.now, s);
        side.join(p.now, t);
    }
    p.run();
    assert!(knows(&p.b, p.b.src(), t, x), "T joined from the start after the reconnect");
}

// spec/sync-streams.md §4 (Joining: a join of a member the server does not share is answered so;
// one of a member still shared here is named again): b's join of T reaches a before b's statement
// naming T does, as when b's answer naming T was lost with a connection and a's restatement crossed
// b's first Pull. b names T again at once, with nothing from a; a, sharing T by then, merges it.
// Fails with the refused join dropped (T unjoined until the connection closes) or waiting on an
// event of a's.
#[test]
fn a_refused_join_of_a_member_is_named_again() {
    let mut p = Pair::new();
    let (s, t) = (sid(1), sid(2));
    // a log with a position: b's stream holds a cursor, so its join is a join (not a listing)
    p.a.log(s, 50);
    p.shared_read(s);
    p.run();
    p.a.hold(t, Holding::Read);
    p.b.hold(t, Holding::Read);
    let x = p.a.log(t, 100);
    p.b.join(p.now, t);
    // b's Pulls naming T after the first are held: what a shares meanwhile moves nothing of b's
    let mut named = 0;
    p.run_with(|ab, m| {
        let joins_t = !ab && matches!(m, Msg::Pull(q) if q.joins.iter().any(|(j, _)| *j == t.name()));
        named += joins_t as usize;
        joins_t && named > 1
    });
    assert!(!p.b.streams.caught_up(C, &t), "refused: not in the stream");
    assert_eq!(named, 2, "named again at once");
    // a has read b's statement: T is shared there before the join named again arrives
    p.a.join(p.now, t);
    p.release();
    p.run();
    assert!(p.b.streams.caught_up(C, &t) && knows(&p.b, p.b.src(), t, x), "merged: T caught up");
}

// spec/sync-streams.md §4 (Joining: named again once): a source refusing the join of a member
// again (one dropping b's statements) is not asked a third time on the connection. Fails with a
// join named again at every refusal (a Pull per refusal: the pair never settles).
#[test]
fn a_member_refused_twice_is_not_named_again() {
    let mut p = Pair::new();
    let (s, t) = (sid(1), sid(2));
    p.a.log(s, 50);
    p.shared_read(s);
    p.run();
    p.a.hold(t, Holding::Read);
    p.b.hold(t, Holding::Read);
    p.a.log(t, 100);
    p.b.join(p.now, t);
    p.run();
    let named = p.sent_by_b(41).iter().filter(|m| matches!(m, Msg::Pull(q) if q.joins.iter().any(|(j, _)| *j == t.name()))).count();
    assert_eq!(named, 2, "named again once");
    assert!(!p.b.streams.caught_up(C, &t), "not in the stream");
}

// spec/sync-opens.md §5 (Positions), spec/sync-judgement.md §4 (`known`): what a source
// showed of S lasts while S is a member there or its stop is kept. Closed keeping its stop, S
// keeps it and, opened again, rejoins from where it stood (not from the start); closed keeping
// nothing, it goes; a kept stop goes once its connection ends (at the next tick).
#[test]
fn what_a_source_showed_lasts_with_its_stop() {
    let (mut p, s, x) = Pair::read_one();
    let src = p.b.src();
    assert!(knows(&p.b, src, s, x));
    // kept: still known; opened again, it reads from where it stood
    p.b.leave_as(p.now, s, false);
    assert!(knows(&p.b, src, s, x), "kept with its stop");
    let y = p.a.log(s, 101);
    p.b.join(p.now, s);
    p.run();
    let last = p.sent_by_b(41).into_iter().last().unwrap();
    assert!(matches!(last, Msg::Pull(q) if matches!(q.joins.as_slice(), [(z, Some(_))] if *z == s.name())), "rejoined from where it stood");
    assert!(knows(&p.b, src, s, y));
    // nothing kept: it goes
    p.b.leave_as(p.now, s, true);
    assert!(!knows(&p.b, src, s, x) && !knows(&p.b, src, s, y), "closed keeping nothing");
    p.b.join_on(p.now, C, s);
    p.run();
    assert!(knows(&p.b, src, s, x), "listed again");
    // a kept stop goes with its connection, at the next tick
    p.b.leave_as(p.now, s, false);
    p.b.streams.closed(C);
    assert!(knows(&p.b, src, s, x));
    p.b.with(p.now, |st, ctx| st.tick(ctx)).unwrap();
    assert!(!knows(&p.b, src, s, x), "gone with the connection");
}

// spec/sync-opens.md §5 (Positions: a restart included): a stop kept when the node went
// down (no connection end handled) goes at its start, with what the source showed and the class
// it was listed under (row `o`).
#[test]
fn a_start_forgets_a_stop_a_crash_left() {
    let (mut p, s, x) = Pair::read_one();
    let src = p.b.src();
    let Source::Record(rid) = src else { panic!("a record source") };
    let listed = |side: &Side| side.store.with_read(|t| t.record_get_row(&rid, b'o', &s, b"")).unwrap().is_some();
    p.b.leave_as(p.now, s, false);
    assert!(knows(&p.b, src, s, x));
    assert!(listed(&p.b));
    p.b.restart_all(7);
    assert!(!knows(&p.b, src, s, x), "forgotten at the start");
    assert!(!listed(&p.b), "its listed class too");
}

// spec/sync-opens.md §5 (A record keeps),
// spec/sync-judgement.md §4 (Deletes: judged from `known` alone, connected or not): whether a
// source keeps S in a blind store, as it last joined S, lasts with what its stream showed: past its leaving
// and a restart, moved by a join in the other class, gone with what it showed.
#[test]
fn the_class_a_source_joined_lasts_with_what_it_showed() {
    let s = sid(1);
    let mut p = Pair::sharing(&[s]);
    let src = p.b.src();
    let join = |side: &mut Side, now: u64, class: SourceClass| {
        side.open.members.entry(C).or_default().insert(s, Member { class, own: SourceClass::Reader });
        side.with(now, |st, ctx| st.member_moved(ctx, Moved::Joined(C, s)));
    };
    assert!(!p.b.streams.known().kept(src, &s), "joined as a reader");
    p.b.leave(p.now, s);
    join(&mut p.b, p.now, SourceClass::Store);
    assert!(p.b.streams.known().kept(src, &s), "joined keeping S in a blind store");
    let rec = p.b.open.record.unwrap();
    p.b.with(p.now, |st, ctx| st.member_moved(ctx, Moved::Released(C, rec)));
    assert!(p.b.streams.known().kept(src, &s), "away");
    p.b.restart_all(7);
    assert!(p.b.streams.known().kept(src, &s), "after a restart");
    join(&mut p.b, p.now, SourceClass::Reader);
    assert!(!p.b.streams.known().kept(src, &s), "joined again as a reader");
    p.b.leave(p.now, s);
    join(&mut p.b, p.now, SourceClass::Store);
    p.b.leave_as(p.now, s, true);
    assert!(!p.b.streams.known().kept(src, &s), "gone with what it showed");
}

// spec/sync-opens.md §5 (Positions: dropped when either side's class of the unit changes): S pulled from a store
// while kept in one here, and joined again as another class here or there, is joined from the start, whether it
// left or its record was let go; under the classes it had, from where it stood.
#[test]
fn a_position_stands_under_its_classes_alone() {
    for (own, class) in [(true, false), (false, true), (false, false)] {
        for away in [false, true] {
            let mut p = Pair::new();
            let k = Unit::kept(Tid::from_bytes([10; 15]));
            for side in [&mut p.a, &mut p.b] {
                side.hold(k, Holding::Kept);
            }
            let m = |own, class| Member { class: if class { SourceClass::Reader } else { SourceClass::Store }, own: if own { SourceClass::Reader } else { SourceClass::Store } };
            p.a.stamped(&k, 3000, true);
            p.a.join(p.now, k);
            p.b.join_as(p.now, C, k, m(false, false));
            p.run();
            let rec = p.b.open.record.unwrap();
            match away {
                true => {
                    p.b.with(p.now, |st, cx| st.member_moved(cx, Moved::Released(C, rec)));
                    p.a.streams.closed(C);
                    p.a.join(p.now, k);
                }
                false => p.b.leave(p.now, k),
            }
            let pulls = p.sent_by_b(41).len();
            match away {
                true => {
                    p.b.open.members.entry(C).or_default().insert(k, m(own, class));
                    p.b.with(p.now, |st, cx| st.member_moved(cx, Moved::Taken(C, rec, false)));
                }
                false => p.b.join_as(p.now, C, k, m(own, class)),
            }
            p.run();
            let from_start = p.sent_by_b(41).iter().skip(pulls).any(|m| matches!(m, Msg::Pull(q) if q.joins.contains(&(k.name(), None)) || q.cursor.is_none()));
            assert_eq!(from_start, own || class, "own moved {own}, the source's {class}, away {away}");
        }
    }
}

// spec/sync-streams.md §4 (Applying: a Deleted says only that the source no longer holds the
// entry, never acted on as a delete).
#[test]
fn a_deletion_is_never_a_delete_here() {
    let (mut p, s, x) = Pair::read_one();
    let e = p.b.store.entry(&s, &x).unwrap();
    assert!(e.is_none());
    let mine = p.b.log(s, 100);
    assert_eq!(mine, x, "b holds the same blob of its own");
    p.a.store.drop_entry(&s, &x, Vec::new()).unwrap();
    p.run();
    assert!(!knows(&p.b, p.b.src(), s, x));
    assert!(p.b.store.entry(&s, &x).unwrap().is_some());
}

// spec/sync-streams.md §4 (Bodies: from one source at a time, `inline_limit` 0 with another
// source, the next source only when one fails).
#[test]
fn bodies_one_source_at_a_time() {
    let mut p = Pair::new();
    let s = sid(1);
    let x = p.a.log(s, 100);
    // a second source of S at b: a connection whose frames never go anywhere
    p.b.hold(s, Holding::Read);
    p.b.open.members.entry(ConnId(9)).or_default().insert(s, member());
    p.b.join_on(p.now, ConnId(9), s);
    p.shared_read(s);
    p.run();
    let pulls = p.sent_by_b(41);
    assert!(matches!(pulls.last().unwrap(), Msg::Pull(q) if q.inline_limit == 0));
    assert_eq!(p.b.table.opened, [x]);
    let fetches = p.b.pipe.out.iter().filter(|(c, f)| *c == ConnId(9) && f.msg().kind() == 19).count();
    assert_eq!(fetches, 0, "nothing asked of the other source");
    assert_eq!(p.sent_by_b(19).len(), 1);
}

// spec/sync-streams.md §4 (Bodies: a message in hand applies once every body it owes is settled,
// one no longer wanted, its unit no member here, among them, and a listing owes what it
// lists): a reply in hand owes y and w under s and z under t, z asked first (order 0). s leaves
// while z is out, its queued y and w dropped as no longer wanted; a drops y and s joins again from
// the start, its listing showing w alone. z's reply arrives: both messages apply, the connection caught up,
// and b fetches w. Fails with the drop leaving y owed (the reply waits on a body nothing asks for,
// the connection never caught up again), or with w's settle outliving the listing owing it again
// (w never fetched).
#[test]
fn a_body_dropped_from_the_queue_as_no_longer_wanted_is_settled() {
    let mut p = Pair::new();
    let (s, t) = (sid(1), sid(2));
    let (y, w, z) = (p.a.log(s, 40_001), p.a.log(s, 40_003), p.a.log(t, 40_002));
    p.b.table.rank = BTreeMap::from([(z, Rank::Order(0)), (y, Rank::Order(5)), (w, Rank::Order(5))]);
    p.shared_read(s);
    p.shared_read(t);
    p.run_with(|ab, m| ab && matches!(m, Msg::FetchReply { .. }));
    assert_eq!(p.held.len(), 1, "z's fetch reply held back");
    p.b.leave_as(p.now, s, true);
    p.run();
    p.a.store.drop_entry(&s, &y, Vec::new()).unwrap();
    p.b.join_on(p.now, C, s);
    p.run();
    p.release();
    p.run();
    assert!(p.b.streams.caught_up(C, &t), "the reply in hand applied");
    assert!(p.b.table.opened.contains(&w), "w, listed again, fetched");
}

// spec/sync-streams.md §4 (Bodies: only blob IDs its store lacks are fetched): a reader holding
// an entry it took before (kept as it came) fetches only the other body announced, and is caught
// up.
#[test]
fn a_body_taken_before_is_not_fetched_again() {
    let mut p = Pair::new();
    let s = sid(1);
    let (x, y) = (p.a.log(s, 40_001), p.a.log(s, 40_002));
    let e = p.a.store.entry(&s, &x).unwrap().unwrap();
    let bytes = p.a.store.kept_bytes(&x).unwrap();
    p.b.store.log(&s, Entry { own: false, ..e }, bytes).unwrap();
    p.shared_read(s);
    p.run();
    let fetched: Vec<BlobId> = p.sent_by_b(19).into_iter().flat_map(|m| if let Msg::Fetch { ids, .. } = m { ids.iter().flat_map(|(_, bs)| bs.clone()).collect::<Vec<_>>() } else { vec![] }).collect();
    assert_eq!(fetched, [y]);
    assert!(p.b.streams.caught_up(C, &s));
}

// spec/sync-streams.md §4 (Bodies: nor a record or list blob it counts), spec/sync-judgement.md
// §4 (`known`: what a source shows of one it counts is kept): b counts x (a record blob it opened
// and dropped, losing to another, spec/sync-judgement.md §2 Records), so a listing of x and y fetches y
// alone, keeps a's showing of x (x counts while a shows it) and is caught up.
#[test]
fn a_counted_record_blob_is_not_fetched_again() {
    let mut p = Pair::new();
    let s = sid(1);
    let (x, y) = (p.a.log(s, 40_001), p.a.log(s, 40_002));
    p.b.table.counted.insert(x);
    p.shared_read(s);
    p.run();
    let fetched: Vec<BlobId> = p.sent_by_b(19).into_iter().flat_map(|m| if let Msg::Fetch { ids, .. } = m { ids.iter().flat_map(|(_, bs)| bs.clone()).collect::<Vec<_>>() } else { vec![] }).collect();
    assert_eq!(fetched, [y], "x counted: not fetched");
    assert!(knows(&p.b, p.b.src(), s, x), "a's showing of x kept");
    assert!(p.b.streams.caught_up(C, &s));
}

// spec/wire.md §11.2 (Fetch: blob IDs grouped by unit, each a member of the connection's
// shared set, an ID of a unit it does not share there answered with none, items in request
// order): one Fetch asks bodies of several units; the source answers each ID under its own
// unit. Under u, which a holds and does not share with b, the blob a holds is answered as a
// made-up one is: none, telling nothing of what a holds there; so is w, held under t, asked under s.
#[test]
fn one_fetch_asks_the_bodies_of_several_sync_store() {
    let mut p = Pair::new();
    let (s, t, u) = (sid(1), sid(2), sid(3));
    let (x, y, z) = (p.a.log(s, 40_001), p.a.log(t, 40_002), p.a.log(u, 40_003));
    let (made_up, _) = blob(40_004, Class::Durable);
    let w = p.a.log(t, 40_005);
    p.shared_read(s);
    p.shared_read(t);
    p.run();
    let id = TOP_BIT | 99;
    let ask = Msg::Fetch { id, max_reply: REPLY_BUDGET as u64, ids: vec![(t.name(), vec![y]), (u.name(), vec![z, made_up]), (s.name(), vec![x, w])] };
    p.a.with(p.now, |st, c| st.message(c, C, Incoming::Request(id, ask)));
    let answer = p.a.pipe.out.iter().find_map(|(_, f)| match f {
        Frame::Ans(i, _) if *i == id => Some(f.msg()),
        _ => None,
    });
    let Some(Msg::FetchReply { items, .. }) = answer else { panic!("answered: {answer:?}") };
    let got: Vec<(BlobId, bool)> = items.iter().map(|f| (f.blob_id, f.entry.is_some())).collect();
    assert_eq!(got, [(y, true), (z, false), (made_up, false), (x, true), (w, false)], "u not shared, w not under s: none");
}

// spec/sync-streams.md §4 (Bodies: an entry whose blob's bytes it holds under another unit is
// taken with them): a reader holding a blob's bytes under another unit (a certificate copy is
// one blob wrapped under each unit needing it, spec/sync-judgement.md §1) takes the entry
// announced under S with them, under the source's wrap for S, and fetches nothing.
#[test]
fn a_body_held_under_another_unit_is_taken() {
    let mut p = Pair::new();
    let (s, other) = (sid(1), sid(2));
    let x = p.a.log(s, 40_001);
    let e = p.a.store.entry(&s, &x).unwrap().unwrap();
    let bytes = p.a.store.kept_bytes(&x).unwrap();
    p.b.hold(other, Holding::Read);
    p.b.store.log(&other, Entry { own: true, wrap: sealed(9), ..e }, bytes).unwrap();
    p.b.table.held = true;
    // a second source of S at b: bodies are announced without bytes
    p.b.hold(s, Holding::Read);
    p.b.open.members.entry(ConnId(9)).or_default().insert(s, member());
    p.b.join_on(p.now, ConnId(9), s);
    p.shared_read(s);
    p.run();
    let got = p.b.store.entry(&s, &x).unwrap().expect("the entry under S taken");
    assert_eq!(got.wrap, e.wrap, "under the source's wrap for S");
    assert!(p.sent_by_b(19).is_empty(), "nothing fetched");
    assert!(p.b.streams.caught_up(C, &s));
}

// spec/sync-streams.md §4 (Flow control: an entry announced without bytes is applied once its
// entry is taken under its unit; Reports): bytes that arrive under another unit settle the
// entry under S only once it is taken there, so a failure taking it stores no cursor past it and
// the source's stream offers it again after a restart.
#[test]
fn an_owed_body_settles_only_once_taken_under_its_unit() {
    let mut p = Pair::new();
    let (s, other) = (sid(1), sid(2));
    let x = p.a.log(s, 40_000);
    assert_eq!(p.a.log(other, 40_000), x);
    p.b.table.held = true;
    // the bytes come by other's Fetch (announced last, fetched first); taking x under S fails
    p.b.table.fail_under = Some(s);
    p.b.faulty = true;
    p.shared_read(s);
    p.shared_read(other);
    p.run();
    assert!(p.b.down, "taking x under S failed");
    assert!(p.b.store.entry(&s, &x).unwrap().is_none());
    p.b.restart_all(7);
    p.a.streams.closed(C);
    p.join(s);
    p.join(other);
    p.run();
    assert!(p.b.store.entry(&s, &x).unwrap().is_some(), "x under S is offered again and taken");
}

// spec/sync-judgement.md §4 (Asked by ID), spec/sync-streams.md §4 (Want), spec/wire.md §11.2
// (Want): a body held at a peer whose stream shows no entry of it is asked for by commit
// ID and taken as a fetched entry, recorded as no showing of the peer's; one the peer lacks is
// answered none and asked no more. Work is per body asked: one ask and one lookup at the peer per
// body, flat in the peer's history (h and 10h entries). Fails without the Want (a holder showing
// nothing is never reached).
#[test]
fn a_body_no_stream_shows_comes_when_asked_by_id() {
    let run = |h: usize, k: usize| {
        let mut p = Pair::new();
        let s = sid(1);
        for i in 0..h {
            p.a.log(s, 200 + i);
        }
        p.shared_read(s);
        p.run();
        p.b.table.held = true;
        let mut asked = Vec::new();
        for i in 0..k {
            let (b, bytes) = blob(50 + i, Class::Durable);
            let c = osis_base::CommitId([i as u8 + 1; 32]);
            p.a.table.bodies.insert(c, bytes);
            asked.push((c, b));
        }
        let lacking = osis_base::CommitId([0xee; 32]);
        let now = p.now;
        for (c, _) in &asked {
            p.b.with(now, |st, ctx| st.ask_in(ctx, C, s, Ask::Body(osis_engine::sync::BodyId::of(*c, None))));
        }
        p.b.with(now, |st, ctx| st.ask_in(ctx, C, s, Ask::Body(osis_engine::sync::BodyId::of(lacking, None))));
        p.run();
        for (_, b) in &asked {
            assert!(p.b.table.opened.contains(b), "a body asked for by ID taken");
            assert!(p.b.store.entry(&s, b).unwrap().is_some(), "kept as a fetched entry");
        }
        let src = p.a.src();
        assert!(!knows(&p.b, src, s, asked[0].1), "the answer is no showing of the peer's");
        (p.sent_by_b(47).len(), p.a.table.asked)
    };
    assert_eq!(run(10, 1), (2, 2), "one Want per ask, the peer looking up the IDs asked alone");
    assert_eq!(run(100, 1), (2, 2), "flat in the peer's history");
    assert_eq!(run(10, 10), (11, 11), "per body asked");
}

// spec/sync-streams.md §4 (Full): a node keeping S in a blind store refusing a pulled entry for room tells
// the peer `full` once, and once room grew says `full` false and pulls S again from the start. A
// restart while full changes nothing: the wait is durable, `full` is told again on the new
// connection, and room growing after it still pulls S anew.
#[test]
fn full_told_then_room_again() {
    for restart in [false, true] {
        let (mut p, k) = Pair::kept();
        let x = p.a.stamped(&k, 3000, true);
        let y = p.a.stamped(&k, 3001, true);
        p.b.store.set_caps(&caps(&[("bytes", 4000)]));
        p.join(k);
        p.run();
        assert!(p.a.streams.known().full(C, &k), "b told it is full");
        let fulls = |p: &Pair| p.sent_by_b(43).iter().filter(|m| matches!(m, Msg::Stream(st) if st.events.iter().any(|(_, e)| *e == Event::Full(true)))).count();
        assert_eq!(fulls(&p), 1);
        let taken = [x, y].iter().filter(|b| p.b.store.entry(&k, b).unwrap().is_some()).count();
        assert_eq!(taken, 1);
        if restart {
            p.b.restart_all(7);
            p.b.store.set_caps(&caps(&[("bytes", 4000)]));
            p.a.streams.closed(C);
            assert!(!p.a.streams.known().full(C, &k), "full lasts with its connection");
            p.join(k);
            p.run();
            assert!(p.a.streams.known().full(C, &k), "told again on the new connection");
            assert_eq!(fulls(&p), 2);
        }
        // room grows: b drops what it took
        let held = if p.b.store.entry(&k, &x).unwrap().is_some() { x } else { y };
        p.b.store.drop_entry(&k, &held, Vec::new()).unwrap();
        p.run();
        assert!(!p.a.streams.known().full(C, &k));
        assert!(matches!(p.sent_by_b(41).last().unwrap(), Msg::Pull(q) if q.joins == vec![(k.name(), None)]), "pulled again from the start");
        let refused = if held == x { y } else { x };
        assert!(p.b.store.entry(&k, &refused).unwrap().is_some(), "what it refused for room taken once room grew (restart: {restart})");
        // what status waits on (spec/sync-status.md §1): b not full, caught up both ways
        assert!(p.a.streams.caught_up(C, &k) && !p.b.store.waits_room(&k));
    }
}

// spec/sync-streams.md §4 (Full: a node stops being full for S when S stops being kept in a blind store
// there): S shredded while told full says `full` false on each connection still sharing it (here
// kept again at once, never leaving the connection), so no peer keeps it full.
#[test]
fn a_shredded_full_s_untells_full() {
    let (mut p, k) = Pair::kept();
    p.a.stamped(&k, 3000, true);
    p.a.stamped(&k, 3001, true);
    p.b.store.set_caps(&caps(&[("bytes", 4000)]));
    p.join(k);
    p.run();
    assert!(p.a.streams.known().full(C, &k));
    p.b.store.shred(&k).unwrap();
    p.b.store.set_caps(&caps(&[("bytes", 1_000_000)]));
    p.run();
    assert!(!p.b.store.waits_room(&k));
    assert!(!p.a.streams.known().full(C, &k), "full false told after the shred");
}

// spec/sync-streams.md §4 (Full: until a cap that refused has room for the least entry it
// refused): steps with nothing moving judge no room; a cap rise too small for the entry refused
// keeps S full and pulls nothing; one with room for it ends the wait and pulls S anew once.
#[test]
fn full_ends_only_with_room_for_what_it_refused() {
    let (mut p, k) = Pair::kept();
    let x = p.a.stamped(&k, 3000, true);
    let y = p.a.stamped(&k, 3001, true);
    let caps = |n: u64| caps(&[("bytes", n)]);
    p.b.store.set_caps(&caps(4000));
    p.join(k);
    p.run();
    assert!(p.a.streams.known().full(C, &k));
    let judged = || osis_base::costs::take().into_iter().filter(|(n, ..)| *n == "store: room judged").map(|(.., c)| c).sum::<u64>();
    let anew = |p: &Pair| p.sent_by_b(41).iter().filter(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(k.name(), None)])).count();
    let pulls = anew(&p);
    judged();
    for _ in 0..10 {
        p.b.with(p.now, |s, c| s.tick(c)).unwrap();
    }
    assert_eq!(judged(), 0, "nothing moved: no room judged");
    p.b.store.set_caps(&caps(4100));
    p.run();
    assert_eq!(judged(), 1, "the cap moved: judged once");
    assert!(p.a.streams.known().full(C, &k) && p.b.store.waits_room(&k), "too little room for what it refused");
    assert_eq!(anew(&p), pulls, "nothing pulled");
    p.b.store.set_caps(&caps(10_000));
    p.run();
    assert!(!p.a.streams.known().full(C, &k));
    assert_eq!(anew(&p), pulls + 1, "pulled anew once");
    assert!([x, y].iter().all(|b| p.b.store.entry(&k, b).unwrap().is_some()));
}

// spec/sync-streams.md §4 (Full: no longer full once a source's stream shows the deletion of an
// entry of S the node neither holds nor holds a tombstone of): with no room growing, a deletion
// of what it took keeps it full; the deletion of what it refused ends full, told false, and the
// pull anew finds nothing left to refuse. One entry larger than S's whole cap likewise: full
// while it exists at the source, never once it left.
#[test]
fn full_ends_once_what_it_refused_left_its_source() {
    for oversized in [false, true] {
        let (mut p, k) = Pair::kept();
        let x = p.a.stamped(&k, 3000, true);
        let y = p.a.stamped(&k, if oversized { 5000 } else { 3001 }, true);
        p.b.store.set_caps(&caps(&[("bytes", 4500)]));
        p.join(k);
        p.run();
        assert!(p.a.streams.known().full(C, &k) && p.b.store.waits_room(&k));
        let held = if p.b.store.entry(&k, &x).unwrap().is_some() { x } else { y };
        let refused = if held == x { y } else { x };
        assert!(!oversized || refused == y, "the oversized one refused");
        let fulls = |p: &Pair| p.sent_by_b(43).iter().filter(|m| matches!(m, Msg::Stream(st) if st.events.iter().any(|(_, e)| *e == Event::Full(true)))).count();
        let anew = |p: &Pair| p.sent_by_b(41).iter().filter(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(k.name(), None)])).count();
        let (told, pulls) = (fulls(&p), anew(&p));
        // a third entry, taken and then deleted at a: no room grows, nothing refused left
        let z = p.a.stamped(&k, 100, true);
        p.run();
        assert!(p.b.store.entry(&k, &z).unwrap().is_some());
        p.a.store.drop_entry(&k, &z, Vec::new()).unwrap();
        p.run();
        assert!(p.a.streams.known().full(C, &k) && p.b.store.waits_room(&k), "a deletion of what it holds ends nothing");
        assert_eq!(anew(&p), pulls);
        p.a.store.drop_entry(&k, &refused, Vec::new()).unwrap();
        p.run();
        assert!(!p.a.streams.known().full(C, &k) && !p.b.store.waits_room(&k), "what it refused left (oversized: {oversized})");
        assert_eq!(anew(&p), pulls + 1, "pulled anew once");
        assert_eq!(fulls(&p), told, "nothing refused again");
        assert!(p.b.store.entry(&k, &held).unwrap().is_some());
    }
}

// spec/sync-streams.md §4 (Full: no longer full once a source lists S from the start other than
// for a pull anew of this node's): a source that is a connection (no record) lists S whole at
// each connection; what it refused deleted there while apart shows only as a deletion inside
// that listing, yet full ends with it. A listing that still holds the refused entry ends full
// and refuses it again, full once more.
#[test]
fn a_listing_from_the_start_shows_what_it_refused_left() {
    for deleted in [false, true] {
        let (mut p, k) = Pair::kept();
        p.b.open.record = None;
        let x = p.a.stamped(&k, 3000, true);
        let y = p.a.stamped(&k, 3001, true);
        p.b.store.set_caps(&caps(&[("bytes", 4000)]));
        p.join(k);
        p.run();
        assert!(p.b.store.waits_room(&k));
        let refused = if p.b.store.entry(&k, &x).unwrap().is_some() { y } else { x };
        p.a.streams.closed(C);
        p.b.streams.closed(C);
        if deleted {
            p.a.store.drop_entry(&k, &refused, Vec::new()).unwrap();
        }
        p.join(k);
        p.run();
        assert_eq!(p.b.store.waits_room(&k), !deleted, "full only while what it refused is there (deleted: {deleted})");
        assert_eq!(p.a.streams.known().full(C, &k), !deleted);
    }
}

// spec/sync-streams.md §4 (Full: per source), cost, hostile: with S full at three sources, each
// deletion of an entry it never held shown on one source's stream (made up: that source lies)
// pulls S from the start at that source alone and refetches what it refused there: n deletions,
// n listings and n fetches at that source, none at the others, S full throughout.
#[test]
fn a_sign_at_one_source_pulls_anew_there_alone() {
    const D: ConnId = ConnId(2);
    const E: ConnId = ConnId(3);
    for n in [1usize, 10] {
        let (mut p, k) = Pair::kept();
        p.a.stamped(&k, 3000, true);
        p.a.stamped(&k, 3001, true);
        p.b.store.set_caps(&caps(&[("bytes", 4000)]));
        for (c, r) in [(D, 0xd), (E, 0xe)] {
            let (rb, ra) = (p.b.new_record(r), p.a.new_record(r + 0x10));
            p.b.open.records.insert(c, rb);
            p.a.open.records.insert(c, ra);
        }
        for c in [C, D, E] {
            p.a.join_on(p.now, c, k);
            p.b.join_on(p.now, c, k);
        }
        // per connection: b's pulls of S from the start and its fetches; a's last cursor on C
        let (pulls, fetches, cursor) = (RefCell::new(BTreeMap::<ConnId, usize>::new()), RefCell::new(BTreeMap::<ConnId, usize>::new()), RefCell::new(None));
        let mut count = |ab: bool, conn: ConnId, m: &Msg| {
            match m {
                Msg::Pull(q) if !ab && q.joins == vec![(k.name(), None)] => *pulls.borrow_mut().entry(conn).or_default() += 1,
                Msg::Fetch { .. } if !ab => *fetches.borrow_mut().entry(conn).or_default() += 1,
                Msg::PullReply(r) if ab && conn == C && r.cursor.is_some() => *cursor.borrow_mut() = r.cursor.clone(),
                Msg::Stream(st) if ab && conn == C && st.cursor.is_some() => *cursor.borrow_mut() = st.cursor.clone(),
                _ => {}
            }
            false
        };
        p.run_on(&[C, D, E], &mut count);
        assert!(p.b.store.waits_room(&k));
        assert_eq!(p.b.store.room_marks(&k).unwrap().len(), 3, "marked at every source");
        let (pulls0, fetches0) = (pulls.borrow().clone(), fetches.borrow().clone());
        for i in 0..n {
            let st = osis_proto::Stream { events: vec![(k.name(), Event::Deleted(BlobId([i as u8; 32])))], cursor: cursor.borrow().clone(), report: false, seq: 0 };
            p.b.with(p.now, |t, c| t.message(c, C, Incoming::Push(Msg::Stream(Box::new(st)))));
            p.run_on(&[C, D, E], &mut count);
            assert!(p.b.store.waits_room(&k), "full throughout");
        }
        let more = |now: &BTreeMap<ConnId, usize>, then: &BTreeMap<ConnId, usize>, c: ConnId| now.get(&c).unwrap_or(&0) - then.get(&c).unwrap_or(&0);
        let (pulls, fetches) = (pulls.borrow().clone(), fetches.borrow().clone());
        assert_eq!([C, D, E].map(|c| more(&pulls, &pulls0, c)), [n, 0, 0], "listings anew (n: {n})");
        assert_eq!([C, D, E].map(|c| more(&fetches, &fetches0, c)), [n, 0, 0], "fetches (n: {n})");
    }
}

// spec/sync-streams.md §4 (Full: S is pulled again from the start from each source whose mark is
// owed): a refused entry this connection settled while a message is still in hand is judged
// again by the listing from the start, not counted settled: room grown, it is fetched and taken.
#[test]
fn a_listing_from_the_start_judges_again_what_a_message_in_hand_refused() {
    const D: ConnId = ConnId(2);
    let (mut p, k) = Pair::kept();
    let x = p.a.stamped(&k, 3000, true);
    let y = p.a.stamped(&k, 3001, true);
    p.b.store.set_caps(&caps(&[("bytes", 4000)]));
    // two sources: bodies are fetched, not inline
    let (rb, ra) = (p.b.new_record(0xd), p.a.new_record(0x1d));
    p.b.open.records.insert(D, rb);
    p.a.open.records.insert(D, ra);
    for c in [C, D] {
        p.a.join_on(p.now, c, k);
        p.b.join_on(p.now, c, k);
    }
    let cursor = RefCell::new(None);
    p.run_on(&[C, D], |ab, conn, m| {
        match m {
            Msg::PullReply(r) if ab && conn == C && r.cursor.is_some() => *cursor.borrow_mut() = r.cursor.clone(),
            Msg::Stream(st) if ab && conn == C && st.cursor.is_some() => *cursor.borrow_mut() = st.cursor.clone(),
            _ => {}
        }
        false
    });
    assert!(p.b.store.waits_room(&k));
    let refused = if p.b.store.entry(&k, &x).unwrap().is_some() { y } else { x };
    // a message in hand on C: the refused entry inline (refused again, settled) and one a lacks,
    // whose fetch's answer is held back
    let e = p.a.store.entry(&k, &refused).unwrap().unwrap();
    let bytes = p.a.store.kept_bytes(&refused).unwrap().unwrap();
    let lacked = BlobId([0x99; 32]);
    let events = vec![(k.name(), Event::Added { blob_id: refused, blob: Some(bytes), wrap: e.wrap, stamp: e.stamp.clone() }), (k.name(), Event::Added { blob_id: lacked, blob: None, wrap: e.wrap, stamp: e.stamp })];
    let st = osis_proto::Stream { events, cursor: cursor.borrow().clone(), report: false, seq: 0 };
    p.b.with(p.now, |t, c| t.message(c, C, Incoming::Push(Msg::Stream(Box::new(st)))));
    // room grows: S is pulled from the start at C (D silent), its listing names the refused entry
    p.b.store.set_caps(&caps(&[("bytes", 8000)]));
    let hold = |ab: bool, conn: ConnId, m: &Msg| conn == D || (ab && matches!(m, Msg::FetchReply { items, .. } if !items.iter().any(|f| f.blob_id == refused && f.entry.is_some())));
    p.run_on(&[C, D], hold);
    assert!(p.b.store.entry(&k, &refused).unwrap().is_some(), "fetched by the listing, taken");
    assert!(!p.b.store.waits_room(&k));
}

// spec/sync-streams.md §4 (Full: the room of the cap that refused): a node refusing an entry by
// the store's total is full for S until the total's room grows (here the cap rises; S's own usage
// never moves), across a restart.
#[test]
fn a_total_cap_refusal_ends_when_the_total_grows() {
    let (mut p, k) = Pair::kept();
    let total = |n: u64| caps(&[("total_bytes", n)]);
    p.b.store.set_caps(&total(3000));
    let x = p.a.stamped(&k, 3001, true);
    p.join(k);
    p.run();
    assert!(p.b.store.entry(&k, &x).unwrap().is_none(), "refused by the total");
    assert!(p.a.streams.known().full(C, &k));
    p.b.restart_all(7);
    p.b.store.set_caps(&total(3000));
    p.a.streams.closed(C);
    p.join(k);
    p.run();
    assert!(p.a.streams.known().full(C, &k), "still full after the restart");
    p.b.store.set_caps(&total(10_000));
    p.run();
    assert!(p.b.store.entry(&k, &x).unwrap().is_some(), "taken once the total's room grew");
    assert!(!p.a.streams.known().full(C, &k));
}

// spec/sync-judgement.md §6 (Raised to read: a node raised to read pulls S anew), a
// restart between the raise and the pull changing nothing: the raise is marked durably, so the
// restarted node (its modules alone, or its store too) pulls S from the start at its reconnect
// rather than from its stored place, and once it has, a further restart pulls from the stored
// place again.
#[test]
fn a_raise_to_read_fetches_anew_after_a_restart() {
    let (mut p, k) = Pair::kept();
    p.a.stamped(&k, 3000, true);
    p.join(k);
    p.run();
    let reconnect = |p: &mut Pair, seed: u64| {
        if seed == 0 {
            p.b.streams = Streams::new(p.b.store.clone());
        } else {
            p.b.restart_all(seed);
        }
        p.a.streams.closed(C);
        p.join(k);
        let pulls = p.sent_by_b(41).len();
        p.run();
        p.sent_by_b(41).iter().skip(pulls).any(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(k.name(), None)]))
    };
    assert!(!reconnect(&mut p, 7), "kept in a blind store: pulled from its stored place");
    p.b.hold(k, Holding::Read);
    assert!(reconnect(&mut p, 8), "raised, restarted before the pull: pulled from the start");
    assert!(!reconnect(&mut p, 9), "pulled anew once: from its stored place again");
    p.b.hold(k, Holding::Kept);
    p.b.hold(k, Holding::Read);
    assert!(reconnect(&mut p, 0), "raised, its modules restarted before the pull: from the start");
    assert!(!reconnect(&mut p, 10), "from its stored place again");
}

// spec/sync-streams.md §4 (Refused): an entry refused for anything but room is told with its code;
// the peer keeps the refusal, and counts code 6 as deleted there.
#[test]
fn refusals_told_and_kept() {
    let (mut p, k) = Pair::kept();
    let bad = p.a.stamped(&k, 500, false);
    let good = p.a.stamped(&k, 501, true);
    p.b.store.drop_entry(&k, &good, Vec::new()).unwrap();
    p.join(k);
    p.run();
    let src = p.a.src();
    assert_eq!(p.a.streams.known().refusal(src, &k, &bad), Some(Code::NO_STAMP));
    assert!(p.sent_by_b(43).iter().any(|m| matches!(m, Msg::Stream(st) if st.cursor.is_none() && st.events.contains(&(k.name(), Event::Refused(good, Code::TOMBSTONED))))));
    assert!(!p.a.streams.known().knows(src, &k, &good), "6 counts as deleted there");
}

// spec/sync-streams.md §4 (Refused: one ends when its entry leaves the receiver): an entry leaving the peer with no event served (its expiry,
// spec/wire.md §11.2; an ephemeral entry's restart) ends the refusal, durable or ephemeral, across
// a restart. Here b's clock is past the entry's expiry (7) before a's is.
#[test]
fn a_refusal_ends_when_its_entry_leaves_unannounced() {
    for class in [Class::Durable, Class::Ephemeral] {
        for restart in [false, true] {
            let (mut p, k) = Pair::kept();
            let exp = 50_000;
            let pre = Prefix::new([9; 16], Some(Time(exp))).unwrap().with_class(class);
            let (_, bytes) = osis_blob::frame(&pre, &[9; 300], &mut SeededRng::from_u64(9)).unwrap();
            let b = osis_blob::blob_id(&bytes);
            let e = Entry { class, expires: Some(Time(exp)), ..entry(&k, b, Some(1)) };
            assert_eq!(p.a.store.take(&k, &e, bytes, &[]).unwrap(), Code::OK);
            p.b.store.settle_at(Time(exp)).unwrap();
            p.join(k);
            p.run();
            assert_eq!(p.a.streams.known().refusal(p.a.src(), &k, &b), Some(Code::EXPIRED), "{class:?}");
            if restart {
                p.a.restart_all(7);
                p.b.streams.closed(C);
            }
            if !restart || class == Class::Durable {
                p.a.store.settle_at(Time(exp)).unwrap();
            }
            assert!(p.a.store.entry(&k, &b).unwrap().is_none(), "gone from a");
            if restart {
                p.join(k);
            }
            p.run();
            assert!(!p.a.streams.known().refusing(p.a.src(), &k), "the entry left a ({class:?}, restart: {restart})");
            assert!(p.a.streams.caught_up(C, &k));
        }
    }
}


// spec/sync-streams.md §4 (with its live ephemeral entries listed): at the first Pull and with every join: the
// memory part goes with its bytes; known through the connection alone, gone with it.
#[test]
fn ephemeral_listed_and_gone_with_the_connection() {
    let mut p = Pair::new();
    let s = sid(1);
    p.a.hold(s, Holding::Read);
    // a log naming a position: ephemeral entries go only in a message with a cursor
    p.a.log(s, 100);
    let (e, bytes) = blob(120, Class::Ephemeral);
    let entry = Entry { blob: e, wrap: sealed(7), stamp: None, own: true, class: Class::Ephemeral, expires: None };
    assert_eq!(p.a.store.log(&s, entry, Some(bytes)).unwrap(), Code::OK);
    p.b.hold(s, Holding::Read);
    p.join(s);
    p.run();
    assert!(p.b.streams.knows(Source::Conn(C), None, &s, &e));
    assert!(!p.b.streams.knows(p.b.src(), None, &s, &e), "not under the record");
    p.b.streams.closed(C);
    assert!(!p.b.streams.knows(Source::Conn(C), None, &s, &e));
}

// spec/sync-streams.md §4 (Bodies: the rest of an answered Fetch is asked before what came is
// taken): a reply holding only a prefix leaves the rest asked, so S is not caught up until the
// rest comes.
#[test]
fn the_rest_of_a_fetch_is_asked_before_applying() {
    let mut p = Pair::new();
    let s = sid(1);
    let x: Vec<BlobId> = (0..3).map(|i| p.a.log(s, 40_000 + i)).collect();
    p.shared_read(s);
    p.run_with(|ab, m| ab && m.kind() == 20);
    let held = std::mem::take(&mut p.held);
    let [(_, Frame::Ans(id, bytes))] = held.as_slice() else { panic!("one FetchReply held: {held:?}") };
    let Msg::FetchReply { items, .. } = Msg::decode(bytes).unwrap() else { panic!() };
    assert_eq!(items.len(), 3, "one Fetch of the three");
    // the server answers a prefix: the first body alone
    p.b.table.log.borrow_mut().clear();
    let first = vec![items[0].clone()];
    p.b.with(p.now, |st, c| st.message(c, C, Incoming::Reply(To::Streams, *id, Msg::FetchReply { id: *id, items: first })));
    assert_eq!(p.b.table.opened, [items[0].blob_id]);
    assert_eq!(p.b.table.log.borrow().as_slice(), [("request", 19), ("open", 0)], "the rest asked, then the first applied");
    let rest: Vec<BlobId> = p.b.pipe.out.iter().filter_map(|(_, f)| if let Msg::Fetch { ids, .. } = f.msg() { Some(ids.into_iter().flat_map(|(_, bs)| bs)) } else { None }).flatten().collect();
    assert_eq!(rest.len(), 2);
    assert!(!p.b.streams.caught_up(C, &s), "a partial fill is not caught up");
    p.run();
    assert!(x.iter().all(|b| p.b.table.opened.contains(b)));
    assert!(p.b.streams.caught_up(C, &s));
}

// spec/sync-streams.md §4 (Bodies: from one source at a time, the next source sharing the unit
// only when one fails): a source that lists a body and answers its Fetch with none hands it to the
// next source, which alone is asked then.
#[test]
fn the_next_source_takes_over_when_one_fails() {
    const D: ConnId = ConnId(2);
    let mut p = Pair::new();
    let s = sid(1);
    let x = p.a.log(s, 40_000);
    p.a.hold(s, Holding::Read);
    p.b.hold(s, Holding::Read);
    // two sources at b: a's peer record on C, another on D (a serves both)
    let (rb, ra) = (p.b.new_record(0xd), p.a.new_record(0xe));
    p.b.open.records.insert(D, rb);
    p.a.open.records.insert(D, ra);
    for c in [C, D] {
        p.a.join_on(p.now, c, s);
        p.b.join_on(p.now, c, s);
    }
    // the first source asked answers with nothing (it refuses: a lying listing)
    let mut liar = None;
    p.run_on(&[C, D], |ab, conn, m| {
        if ab && m.kind() == 20 && liar.is_none_or(|l| l == conn) {
            liar = Some(conn);
            return true;
        }
        false
    });
    let liar = liar.expect("a fetch was answered");
    let other = if liar == C { D } else { C };
    assert_eq!(p.sent_by_b(19).len(), 1, "one source asked");
    assert!(p.b.table.opened.is_empty());
    let Some((_, Frame::Ans(id, _))) = p.held.pop() else { panic!() };
    p.b.with(p.now, |st, c| st.message(c, liar, Incoming::Reply(To::Streams, id, Msg::FetchReply { id, items: Vec::new() })));
    p.b.with(p.now, |st, c| st.tick(c).unwrap());
    let asked: Vec<ConnId> = p.b.pipe.out.iter().filter(|(_, f)| f.msg().kind() == 19).map(|(c, _)| *c).collect();
    assert_eq!(asked, [other], "the next source asked, at the next settle");
    p.run_on(&[C, D], |_, _, _| false);
    assert_eq!(p.b.table.opened, [x], "taken once, from the other source");
    assert!(p.b.streams.caught_up(C, &s) && p.b.streams.caught_up(D, &s));
}

/// Two sources C and D showing b (as `h`) entry x, too large to go inline: `liar` shows it under another wrap and
/// stamp, `lie`, and is heard first; or, `given`, gives it so when asked; or, `alone`, is asked before the other is
/// heard. Run to quiet.
fn shown_falsely(h: Holding, liar: ConnId, lie: (Wrap, Option<Stamp>), at: Lies) -> (Pair, Unit, BlobId) {
    const D: ConnId = ConnId(2);
    let mut p = Pair::new();
    let k = Unit::kept(Tid::from_bytes([10; 15]));
    p.a.hold(k, Holding::Kept);
    p.b.hold(k, h);
    p.b.table.held = true;
    p.b.table.opens_by = Some(3);
    p.a.table.writers.insert(1);
    p.b.table.writers.insert(1);
    let x = p.a.stamped(&k, 40_000, true);
    let (rb, ra) = (p.b.new_record(0xd), p.a.new_record(0xe));
    p.b.open.records.insert(D, rb);
    p.a.open.records.insert(D, ra);
    for c in [C, D] {
        p.a.join_on(p.now, c, k);
        p.b.join_on(p.now, c, k);
    }
    let mut from = Vec::new();
    p.run_on(&[C, D], |ab, conn, m| {
        let shows = ab && m.kind() == 42;
        if shows {
            from.push(conn);
        }
        shows
    });
    let mut replies: Vec<_> = from.into_iter().zip(std::mem::take(&mut p.held)).collect();
    replies.sort_by_key(|(c, _)| *c != liar);
    assert_eq!(replies.len(), 2);
    // what the liar is asked for, it gives as it lies
    let gives = |p: &mut Pair| {
        p.run_on(&[C, D], |ab, _, m| ab && m.kind() == 20);
        let (_, f) = p.held.pop().expect("asked");
        let (Frame::Ans(id, _), Msg::FetchReply { mut items, .. }) = (f.clone(), f.msg()) else { panic!() };
        if let Some((_, wrap, stamp)) = &mut items[0].entry {
            (*wrap, *stamp) = lie.clone();
        }
        p.b.with(p.now, |st, c| st.message(c, liar, Incoming::Reply(To::Streams, id, Msg::FetchReply { id, items })));
    };
    for (c, (_, f)) in replies {
        if at == Lies::Alone && c != liar {
            gives(&mut p);
            assert_eq!(p.b.store.entry(&k, &x).unwrap().map(|e| e.wrap), Some(lie.0), "taken as the liar gave it");
        }
        let Frame::Ans(id, _) = f else { panic!() };
        let Msg::PullReply(mut r) = f.msg() else { panic!() };
        for (_, e) in &mut r.events {
            if let (true, Event::Added { wrap, stamp, .. }) = (c == liar && at != Lies::Given, e) {
                (*wrap, *stamp) = lie.clone();
            }
        }
        p.b.with(p.now, |st, x| st.message(x, c, Incoming::Reply(To::Streams, id, Msg::PullReply(r))));
        p.b.with(p.now, |st, x| st.tick(x).unwrap());
    }
    if at == Lies::Given {
        gives(&mut p);
    }
    p.run_on(&[C, D], |_, _, _| false);
    (p, k, x)
}

/// When a lying source lies (`shown_falsely`).
#[derive(Clone, Copy, PartialEq)]
enum Lies {
    Shown,
    Given,
    Alone,
}

// spec/sync-judgement.md §4 Wants, spec/sync-store.md §4: a want is judged by each source's showing for itself. One
// showing a writer's entry under a stamp no store takes, or under another wrap, keeps it from nobody another source
// gives it to.
#[test]
fn a_false_stamp_of_one_source_hides_no_entry_another_gives() {
    let k = Unit::kept(Tid::from_bytes([10; 15]));
    let (b, _) = blob(40_000, Class::Durable);
    let junk = entry(&k, b, Some(2));
    for liar in [C, ConnId(2)] {
        let (p, k, x) = shown_falsely(Holding::Kept, liar, (junk.wrap, junk.stamp.clone()), Lies::Shown);
        assert!(held(&p.b, k).contains(&x), "liar {liar:?}");
        // shown open, as a role entry it is not
        let (p, k, x) = shown_falsely(Holding::Kept, liar, (Wrap::Open([3; osis_crypto::OPEN_WRAP_LEN]), None), Lies::Shown);
        assert!(held(&p.b, k).contains(&x), "shown open, liar {liar:?}");
    }
    // shown as it is and given otherwise: the first source is asked
    let (p, k, x) = shown_falsely(Holding::Kept, C, (junk.wrap, junk.stamp), Lies::Given);
    assert!(held(&p.b, k).contains(&x), "given falsely");
}

// promise: peer-word-bounded
// spec/sync-opens.md §4 Answering: an entry that a stranger shows and never gives is asked of another source as soon as
// that shows it, however late; and of that one alone where both have shown it by when it may be taken.
#[test]
fn a_stranger_that_gives_nothing_delays_no_fetch() {
    const D: ConnId = ConnId(2);
    for late in [true, false] {
        let (mut p, k) = Pair::kept();
        let x = p.a.stamped(&k, 40_000, true);
        let (rb, ra) = (p.b.new_record(0xd), p.a.new_record(0xe));
        p.b.open.records.insert(D, rb);
        p.a.open.records.insert(D, ra);
        // the stranger is on C
        p.b.open.asides.insert(p.b.src());
        for c in [C, D] {
            p.a.join_on(p.now, c, k);
            p.b.join_on(p.now, c, k);
        }
        let mut asked = Vec::new();
        let mut run = |p: &mut Pair, on: &[ConnId]| p.run_on(on, |ab, c, m| {
            if !ab && matches!(m, Msg::Fetch { .. }) {
                asked.push(c);
            }
            ab && c == C && matches!(m, Msg::FetchReply { .. })
        });
        if late {
            run(&mut p, &[C]);
        } else {
            p.b.table.writers.remove(&1);
            run(&mut p, &[C, D]);
            p.b.table.writers.insert(1);
        }
        run(&mut p, &[C, D]);
        assert_eq!(asked, if late { vec![C, D] } else { vec![D] }, "the other late: {late}");
        assert!(holds(&p, k, x), "no time passed");
    }
}

// spec/sync-streams.md §4 Bodies: an ask past its time holds back no other source, and wakes the node for that once:
// a source that keeps the connection up and answers no Fetch had it step without end.
#[test]
fn an_unanswered_fetch_wakes_once() {
    let mut p = Pair::sharing(&[sid(1)]);
    p.a.log(sid(1), 40_000);
    let fetch_reply = |_: bool, m: &Msg| matches!(m, Msg::FetchReply { .. });
    p.run_with(fetch_reply);
    assert!(!p.held.is_empty(), "asked for");
    let at = p.b.streams.next_wake().unwrap();
    p.now = at.0;
    p.run_with(fetch_reply);
    assert!(p.b.streams.next_wake().is_none_or(|next| next > at), "woken again at {at:?}");
}

// spec/sync-store.md §6 Wraps of one blob: a reader takes an entry under a wrap that opens, whichever source showed
// one that does not, and whenever.
#[test]
fn a_false_wrap_of_one_source_shuts_no_reader_out() {
    for (liar, at) in [(C, Lies::Shown), (ConnId(2), Lies::Shown), (C, Lies::Given), (C, Lies::Alone), (ConnId(2), Lies::Alone)] {
        let (p, k, x) = shown_falsely(Holding::Read, liar, (sealed(9), None), at);
        assert_eq!(p.b.store.entry(&k, &x).unwrap().map(|e| e.wrap), Some(sealed(3)), "liar {liar:?}");
    }
}

// spec/sync-streams.md §4 (Bodies: what a Fetch answered with nothing counts as not held at that
// source until it announces the entry again), spec/wire.md §11.2 (Fetch: blob IDs grouped by sync
// ID): one Fetch asks z under s3 and x under s1 (two messages in hand); the source answers none of
// x and leaves z for later. x stays failed under s1 there when the same blob is announced under s2
// and taken there while both messages are in hand, so s1's message applies once s3's does.
#[test]
fn a_failed_body_stays_failed_when_announced_under_another_unit() {
    let mut p = Pair::new();
    let (s1, s2, s3) = (sid(1), sid(2), sid(3));
    // b joins s3 first: its listing, owing z, is in hand before s1's, owing x
    let z = p.a.log(s3, 40_001);
    let x = p.a.log(s1, 40_000);
    for s in [s3, s1, s2] {
        p.shared_read(s);
    }
    p.run_with(|ab, m| ab && m.kind() == 20);
    let answers = std::mem::take(&mut p.held);
    let [(_, Frame::Ans(id, _))] = answers.as_slice() else { panic!("one Fetch answered, held: {answers:?}") };
    let Msg::FetchReply { items, .. } = answers[0].1.msg() else { panic!() };
    let got: Vec<BlobId> = items.iter().map(|f| f.blob_id).collect();
    assert!(got.contains(&z) && got.contains(&x), "z under s3 and x under s1 in one Fetch: {got:?}");
    // a answers x with none and leaves z out: z is asked again, its answer held
    let items = vec![osis_proto::Fetched { blob_id: x, entry: None }];
    p.b.with(p.now, |st, c| st.message(c, C, Incoming::Reply(To::Streams, *id, Msg::FetchReply { id: *id, items })));
    // then announces x under s2; b fetches it there, the answer held too
    assert_eq!(p.a.log(s2, 40_000), x);
    p.run_with(|ab, m| ab && m.kind() == 20);
    let mut answers = std::mem::take(&mut p.held);
    let has = |f: &Frame, b: BlobId| matches!(f.msg(), Msg::FetchReply { items, .. } if items.iter().any(|i| i.blob_id == b && i.entry.is_some()));
    answers.sort_by_key(|(_, f)| !has(f, x));
    assert!(answers.len() == 2 && has(&answers[0].1, x) && has(&answers[1].1, z), "x's answer under s2, then z's");
    // x taken under s2 while z's message, and s1's behind it, are in hand
    for (_, f) in answers {
        let Frame::Ans(id, _) = f else { panic!() };
        let m = f.msg();
        p.b.with(p.now, |st, c| st.message(c, C, Incoming::Reply(To::Streams, id, m)));
    }
    p.run();
    assert!(held(&p.b, s2).contains(&x), "x taken under s2");
    assert!(!held(&p.b, s1).contains(&x), "x not given under s1");
    assert!(p.b.streams.caught_up(C, &s1), "x failed at a under s1: its message applied");
}

// spec/sync-streams.md §4 (Bodies: what a Fetch answered with nothing is not asked there again
// until announced again; Refused), hostile source: one listing bodies it refuses to give, and
// telling refusals of entries this side never held, leaves nothing kept here once its messages
// are applied.
#[test]
fn a_lying_source_leaves_nothing_held() {
    let mut p = Pair::new();
    let s = sid(1);
    let x: Vec<BlobId> = (0..5).map(|i| p.a.log(s, 40_000 + i)).collect();
    p.shared_read(s);
    // a refuses every Fetch: answered with none
    p.run_with(|ab, m| ab && m.kind() == 20);
    for (_, f) in std::mem::take(&mut p.held) {
        let Frame::Ans(id, _) = f else { continue };
        p.b.with(p.now, |st, c| st.message(c, C, Incoming::Reply(To::Streams, id, Msg::FetchReply { id, items: Vec::new() })));
    }
    p.run_with(|ab, m| ab && m.kind() == 20);
    assert!(p.held.is_empty(), "not asked there again");
    assert!(p.b.table.opened.is_empty());
    assert!(p.b.streams.caught_up(C, &s), "its messages applied");
    assert!(x.iter().all(|b| knows(&p.b, p.b.src(), s, *b)), "a row per entry shown, judged again as its inputs move");
    assert_eq!(p.b.streams.holding(C), x.len(), "each answered none kept until shown again");
    // refusals of entries b never held: nothing kept
    let junk: Vec<(UnitName, Event)> = (0..50u8).map(|i| (s.name(), Event::Refused(BlobId([i; 32]), Code::REFUSED))).collect();
    let st = osis_proto::Stream { events: junk, cursor: None, report: false, seq: 0 };
    p.b.with(p.now, |t, c| t.message(c, C, Incoming::Push(Msg::Stream(Box::new(st)))));
    let src = p.b.src();
    assert!((0..50u8).all(|i| p.b.streams.known().refusal(src, &s, &BlobId([i; 32])).is_none()));
}

// spec/sync-judgement.md §4 (What a source holds: a row per entry shown while it shows it),
// hostile source: one listing n or 10n bodies it never gives, then deleting and refusing them as
// tombstoned, leaves this side's state the same size: no presence, no deletion seen, no row more
// in either part (a connection's source rows are the memory part's).
#[test]
fn a_source_listing_what_it_never_gives_grows_nothing() {
    let flood = |n: usize| {
        let mut p = Pair::new();
        let s = sid(1);
        let x: Vec<BlobId> = (0..n).map(|i| p.a.log(s, 40_000 + i)).collect();
        p.shared_read(s);
        // a answers every Fetch with none
        p.run_with(|ab, m| ab && m.kind() == 20);
        while !p.held.is_empty() {
            for (_, f) in std::mem::take(&mut p.held) {
                let Frame::Ans(id, _) = f else { continue };
                p.b.with(p.now, |st, c| st.message(c, C, Incoming::Reply(To::Streams, id, Msg::FetchReply { id, items: Vec::new() })));
            }
            p.run_with(|ab, m| ab && m.kind() == 20);
        }
        for b in &x {
            p.a.store.drop_entry(&s, b, Vec::new()).unwrap();
        }
        p.run();
        let refusals: Vec<(UnitName, Event)> = x.iter().map(|b| (s.name(), Event::Refused(*b, Code::TOMBSTONED))).collect();
        let st = osis_proto::Stream { events: refusals, cursor: None, report: false, seq: 0 };
        p.b.with(p.now, |t, c| t.message(c, C, Incoming::Push(Msg::Stream(Box::new(st)))));
        p.run();
        let src = p.b.src();
        assert!(p.b.streams.caught_up(C, &s));
        assert!(x.iter().all(|b| !knows(&p.b, src, s, *b) && !p.b.store.seen_deleted(src, &s, b).unwrap()));
        assert!(p.b.table.opened.is_empty());
        (p.b.streams.known().list(src, &s).unwrap().len(), p.b.backend.dump().len(), p.b.store.memory_held())
    };
    let (small, large) = (flood(4), flood(40));
    assert_eq!(small.0, 0);
    assert_eq!(small, large, "presence rows, then every row of b's store, then what its memory part holds");
}

// spec/sync-streams.md §4 (Bodies: no body inline that the requester's stream showed present):
// a body b took inline from a, and logged, goes back to a without its bytes.
#[test]
fn a_body_is_not_sent_back_to_the_peer_that_showed_it() {
    let mut p = Pair::new();
    let s = sid(1);
    p.b.table.held = true;
    let x = p.a.log(s, 100);
    p.shared_read(s);
    p.run();
    assert!(p.b.store.entry(&s, &x).unwrap().is_some(), "kept as it came");
    assert!(knows(&p.a, p.a.src(), s, x), "b's stream shows it to a");
    let inlined = |m: &&Msg| {
        let evs = match m {
            Msg::PullReply(r) => &r.events,
            Msg::Stream(st) => &st.events,
            _ => return false,
        };
        evs.iter().any(|(_, e)| matches!(e, Event::Added { blob_id, blob: Some(_), .. } if *blob_id == x))
    };
    assert!(p.sent_by_a(42).iter().chain(p.sent_by_a(43).iter()).any(inlined), "a sent it inline");
    assert!(!p.sent_by_b(42).iter().chain(p.sent_by_b(43).iter()).any(inlined), "b never sends it back inline");
}

// spec/sync-streams.md §4 Bodies: a blob the requester holds under one
// unit goes inline under no other: its entry there is taken with the bytes held.
#[test]
fn a_blob_held_under_one_unit_goes_inline_under_no_other() {
    let (s1, s2) = (sid(1), sid(2));
    let mut p = Pair::sharing(&[s1, s2]);
    p.b.table.held = true;
    let x = p.a.log(s1, 100);
    p.run();
    assert_eq!(p.a.log(s2, 100), x, "one blob under both");
    p.run();
    assert!(p.b.store.entry(&s2, &x).unwrap().is_some(), "taken under the second");
    let inline = |m: &Msg| {
        let evs = match m {
            Msg::PullReply(r) => &r.events,
            Msg::Stream(st) => &st.events,
            _ => return 0,
        };
        evs.iter().filter(|(_, e)| matches!(e, Event::Added { blob_id, blob: Some(_), .. } if *blob_id == x)).count()
    };
    assert_eq!(p.seen.iter().filter(|(ab, _)| *ab).map(|(_, m)| inline(m)).sum::<usize>(), 1, "its bytes cross once");
}

/// The events of `m` (a reply or a push) adding blob `x`, and whether each carried its bytes.
fn adds_of(m: &Msg, x: BlobId) -> Vec<(UnitName, bool, Wrap)> {
    let evs = match m {
        Msg::PullReply(r) => &r.events,
        Msg::Stream(st) => &st.events,
        _ => return Vec::new(),
    };
    evs.iter().filter_map(|(s, e)| match e {
        Event::Added { blob_id, blob, wrap, .. } if *blob_id == x => Some((*s, blob.is_some(), *wrap)),
        _ => None,
    }).collect()
}

// spec/sync-streams.md §4 (Bodies): bytes are shared between units, wraps are not: the entry
// taken under the second unit with the bytes held under the first keeps its own wrap.
#[test]
fn a_blob_taken_with_bytes_held_elsewhere_keeps_its_own_wrap() {
    let (s1, s2) = (sid(1), sid(2));
    let mut p = Pair::sharing(&[s1, s2]);
    p.b.table.held = true;
    let x = p.a.log(s1, 100);
    p.run();
    let (_, bytes) = blob(100, Class::Durable);
    let e = Entry { blob: x, wrap: sealed(7), stamp: None, own: true, class: Class::Durable, expires: None };
    assert_eq!(p.a.store.log(&s2, e, Some(bytes)).unwrap(), Code::OK);
    p.run();
    assert!(p.seen.iter().filter(|(ab, _)| *ab).flat_map(|(_, m)| adds_of(m, x)).any(|(s, inl, _)| s == s2.name() && !inl), "announced under S2 without its bytes");
    assert_eq!(p.b.store.entry(&s1, &x).unwrap().unwrap().wrap, sealed(100));
    assert_eq!(p.b.store.entry(&s2, &x).unwrap().unwrap().wrap, sealed(7), "S2's wrap, not S1's");
}

// spec/sync-streams.md §4 (Bodies): the requester's copy gone by the time an entry of the blob
// arrives without bytes (a's view of b's stream still shows it): b fetches it, nothing lost.
#[test]
fn a_blob_dropped_under_one_unit_before_another_announces_it_is_fetched() {
    let (s1, s2) = (sid(1), sid(2));
    let mut p = Pair::sharing(&[s1, s2]);
    p.b.table.held = true;
    let x = p.a.log(s1, 100);
    p.run();
    assert!(knows(&p.a, p.a.src(), s1, x), "b's stream shows it to a");
    p.b.store.drop_entry(&s1, &x, Vec::new()).unwrap();
    assert!(p.b.store.blob_len(&x).unwrap().is_none(), "b holds no bytes of it");
    p.a.log(s2, 100);
    p.run();
    assert!(p.seen.iter().filter(|(ab, _)| *ab).flat_map(|(_, m)| adds_of(m, x)).any(|(s, inl, _)| s == s2.name() && !inl), "announced under S2 without its bytes");
    assert!(p.b.store.entry(&s2, &x).unwrap().is_some(), "fetched under S2");
    assert!(p.b.store.blob_len(&x).unwrap().is_some());
}

// spec/sync-streams.md §4 Bodies: bytes sent inline in a message lost with its connection were not
// sent there: the next connection sends them inline again.
#[test]
fn a_blob_inlined_in_a_lost_message_goes_inline_on_the_next_connection() {
    let (s1, s2) = (sid(1), sid(2));
    let mut p = Pair::sharing(&[s1, s2]);
    p.b.table.held = true;
    p.run();
    let x = p.a.log(s1, 100);
    p.run_with(|ab, m| ab && !adds_of(m, x).is_empty());
    p.a.log(s2, 100);
    p.run_with(|ab, m| ab && !adds_of(m, x).is_empty());
    let lost: Vec<_> = p.held.drain(..).flat_map(|(_, f)| adds_of(&f.msg(), x)).collect();
    assert_eq!(lost.iter().map(|(s, inl, _)| (*s, *inl)).collect::<Vec<_>>(), [(s1.name(), true), (s2.name(), false)], "inline once, then not, both lost");
    p.a.streams.closed(C);
    p.b.streams.closed(C);
    let n = p.seen.len();
    p.join(s1);
    p.join(s2);
    p.run();
    assert!(p.seen[n..].iter().filter(|(ab, _)| *ab).flat_map(|(_, m)| adds_of(m, x)).any(|(_, inl, _)| inl), "inline again on the new connection");
    assert!(p.b.store.entry(&s1, &x).unwrap().is_some() && p.b.store.entry(&s2, &x).unwrap().is_some());
}

// spec/sync-streams.md §4 (Costs): a push costs the events since the cursor, whatever the log
// holds: one new event read at n and at 10n entries.
#[test]
fn push_work_follows_the_events_not_the_log() {
    let served = |n: usize| {
        let mut p = Pair::new();
        let s = sid(1);
        for i in 0..n {
            p.a.log(s, 100 + i);
        }
        p.shared_read(s);
        p.run();
        let before = p.a.streams.work().served;
        p.a.log(s, 100_000);
        p.run();
        p.a.streams.work().served - before
    };
    assert_eq!(served(20), served(200));
    assert_eq!(served(20), 1);
}

// spec/sync.md §2 (Work in proportion to change), spec/sync-streams.md §4 (Pushes): an ephemeral
// write pushes the memory part of the unit it moved alone: as many members listed at n as at
// 10n members shared.
#[test]
fn an_ephemeral_push_lists_only_what_moved() {
    let listed = |n: u8| {
        let mut p = Pair::new();
        for i in 1..=n {
            p.shared_read(sid(i));
        }
        // a push's cursor needs a position in the log
        p.a.log(sid(1), 100);
        p.run();
        let before = p.a.streams.work().members;
        p.a.log_as(sid(1), 120, Class::Ephemeral);
        p.run();
        assert!(p.b.streams.knows(Source::Conn(C), None, &sid(1), &blob(120, Class::Ephemeral).0), "pushed");
        p.a.streams.work().members - before
    };
    assert_eq!(listed(5), listed(50));
}

// spec/sync-streams.md §4 (Reports: no Applied while a listing from the start is under way),
// spec/sync-status.md §1 (caught up): T, joined from the start, leaves the shared set before the
// reply listing it is applied; its listing ends with it, so b reports a's later push of S applied
// and a holds b caught up on S. Control: T kept, its listing read to its end.
#[test]
fn a_member_gone_mid_listing_holds_back_no_applied() {
    for gone in [true, false] {
        let (s, t) = (sid(1), sid(2));
        let mut p = Pair::sharing(&[s]);
        p.a.log(s, 100);
        p.run();
        p.a.hold(t, Holding::Read);
        p.b.hold(t, Holding::Read);
        p.a.log(t, 200);
        p.join(t);
        // a's reply listing T held back
        p.run_with(|ab, m| ab && matches!(m, Msg::PullReply(r) if r.events.iter().any(|(x, _)| *x == t.name())));
        assert!(!p.held.is_empty(), "the listing's reply held back");
        if gone {
            p.a.leave(p.now, t);
            p.b.leave(p.now, t);
        }
        p.release();
        p.run();
        p.a.log(s, 101);
        p.run();
        assert!(p.a.streams.caught_up(C, &s), "b reported a's push of S applied (T gone: {gone})");
    }
}

// spec/sync-status.md §1 (caught up): a source is caught up once this side applied its stream to
// the end and it reported every message served to it applied: an Applied lost on the way denies
// it until a later one covers it.
#[test]
fn caught_up_needs_the_peers_applied() {
    let s = sid(1);
    let mut p = Pair::sharing(&[s]);
    p.run();
    assert!(p.a.streams.caught_up(C, &s) && p.b.streams.caught_up(C, &s));
    p.a.log(s, 100);
    // b's Applied to a is lost: b applied a's push, a does not know it
    p.run_with(|ab, m| !ab && m.kind() == 44);
    assert!(p.b.streams.caught_up(C, &s), "b read a's stream to its end");
    assert!(!p.a.streams.caught_up(C, &s), "a served b a message b never reported applied");
    p.b.log(s, 101);
    p.a.log(s, 102);
    p.run();
    assert!(p.a.streams.caught_up(C, &s), "a later Applied covers it");
}

// spec/sync-status.md §1 (caught up: another unit's traffic on the connection
// moves nothing of S's): a push of T not reported applied leaves S caught up at the server, and
// at the requester one of T in hand awaiting its body leaves S caught up there.
#[test]
fn another_units_traffic_leaves_s_caught_up() {
    let (s, t) = (sid(1), sid(2));
    let mut p = Pair::sharing(&[s, t]);
    p.run();
    // a's push of t is applied at b, b's Applied lost
    p.a.log(t, 100);
    p.run_with(|ab, m| !ab && m.kind() == 44);
    assert!(!p.a.streams.caught_up(C, &t), "t's push is not reported applied");
    assert!(p.a.streams.caught_up(C, &s), "s is caught up whatever t's traffic");
    // a large entry of t comes by Fetch: b holds a's push in hand while the answer is lost
    p.a.log(t, 20_000);
    p.run_with(|ab, m| ab && m.kind() == 20);
    assert!(!p.b.streams.caught_up(C, &t), "t's push in hand awaiting its body");
    assert!(p.b.streams.caught_up(C, &s), "s is caught up whatever t's traffic");
}

/// The cursor of a's last message to b carrying one (a PullReply or a Stream).
fn last_cursor_from_a(p: &Pair) -> Vec<u8> {
    p.seen.iter().rev().filter(|(ab, _)| *ab).find_map(|(_, m)| match m {
        Msg::PullReply(r) => r.cursor.clone(),
        Msg::Stream(st) => st.cursor.clone(),
        _ => None,
    }).unwrap().into_bytes()
}

// spec/sync-status.md §1 (no join of S by the source is left in pages): a join of S the server left
// in pages keeps S from caught up there, whatever the stream part says.
#[test]
fn a_join_left_in_pages_keeps_s_busy() {
    let mut p = Pair::new();
    let s = sid(1);
    for i in 0..300 {
        p.a.log(s, 1000 + i);
    }
    p.shared_read(s);
    p.run();
    assert!(p.a.streams.caught_up(C, &s));
    // b joins S again from the start, its reply asked small: the join is left in pages
    let c = last_cursor_from_a(&p);
    let r = pull_at(&mut p.a, p.now, Pull { follow: true, ..plain_pull(Some(c), vec![(s, None)], SMALL_REPLY) });
    assert!(!r.more && matches!(r.joins.as_slice(), [(_, Some(_))]), "the stream at its end, the join in pages");
    assert!(!p.a.streams.caught_up(C, &s), "S's join is left in pages");
}

// spec/sync-status.md §1 (every ephemeral event of S in its memory part listed): an ephemeral
// write not yet pushed (no room) keeps S from caught up.
#[test]
fn an_ephemeral_write_not_listed_keeps_s_busy() {
    let s = sid(1);
    let mut p = Pair::sharing(&[s]);
    p.a.log(s, 100);
    p.run();
    assert!(p.a.streams.caught_up(C, &s));
    p.a.log_as(s, 120, Class::Ephemeral);
    p.a.pipe.full = true;
    p.a.with(p.now, |st, c| st.tick(c).unwrap());
    assert!(!p.a.streams.caught_up(C, &s), "S's ephemeral write is not pushed");
}

// spec/sync-status.md §1 (every message carrying an event of S served to the source is reported
// applied), spec/sync-streams.md §4 (Reports: an Applied's `stored`, and a message with a cursor
// asks a report while one served is not reported applied with `stored`): b reports a's first reply
// with `stored` false (T's join from the start under way, so its cursor is not stored); the next
// reply asks a report though it carries no event, and its Applied reports the position b stored.
#[test]
fn a_later_report_covers_what_was_served() {
    let (p, s, _) = Pair::s_and_t();
    let replies = p.sent_by_a(42);
    assert!(matches!(replies.first(), Some(Msg::PullReply(r)) if r.report && !r.events.is_empty()));
    assert!(matches!(replies.last(), Some(Msg::PullReply(r)) if r.report && r.events.is_empty()), "the join's reply asks a report: a stored one is owed");
    let stored: Vec<bool> = p.sent_by_b(44).iter().map(|m| matches!(m, Msg::Applied { stored: true, .. })).collect();
    assert_eq!(stored, [false, true], "b answered both, the last with its cursor stored");
    assert!(p.a.reported_at(s).is_some(), "the position b stored is reported");
    assert!(p.a.streams.caught_up(C, &s));
}

// spec/sync-status.md §1 (caught up: a member that joined after the source's first Pull waits for
// a reply reading it for the source): a member joined after the source's last Pull was answered
// is not caught up until the source's join of it is answered, though the stream is followed.
#[test]
fn a_member_joined_after_the_pull_waits_for_its_join() {
    let mut p = Pair::new();
    let (s, t) = (sid(1), sid(2));
    p.a.hold(s, Holding::Read);
    p.b.hold(s, Holding::Read);
    let e = p.a.log(s, 100);
    p.shared_read(t);
    p.run();
    p.join(s);
    // b's Pull joining S is on its way
    p.run_with(|ab, m| !ab && m.kind() == 41);
    assert!(!held(&p.b, s).contains(&e), "b has not pulled S");
    assert!(!p.a.streams.caught_up(C, &s), "a says b caught up on S, yet b lacks {e:?}");
    p.release();
    p.run();
    assert!(held(&p.b, s).contains(&e));
    assert!(p.a.streams.caught_up(C, &s), "the join answered and applied");
}

// spec/sync-streams.md §4 (Joining: a connection that takes a record pulls its members from
// where the record holds them, with no join for a member at the stream's cursor), spec/sync-status.md
// §1 (caught up: S joined after the source's first Pull waits for a reply reading it): b's record holds S at
// the stream, but S is not a member when the record is taken (the first Pull covers T alone) and
// opens after it. S's place is no longer the stream's: b joins S from where it stood, takes what a
// logged meanwhile, and a counts it caught up.
#[test]
fn a_member_at_the_stream_opened_after_the_first_pull_joins() {
    let (mut p, s, t) = Pair::s_and_t();
    let rec = p.b.open.record.unwrap();
    p.b.open.members.remove(&C);
    p.b.with(p.now, |st, ctx| st.member_moved(ctx, Moved::Released(C, rec)));
    p.a.open.members.remove(&C);
    p.a.streams.closed(C);
    let away = p.a.log(s, 101);
    // taken again with T alone a member; its first Pull answered
    p.a.join(p.now, t);
    p.b.open.members.entry(C).or_default().insert(t, member());
    p.b.with(p.now, |st, ctx| st.member_moved(ctx, Moved::Taken(C, rec, false)));
    p.run();
    p.a.log(t, 102);
    p.run();
    // S opens on the connection
    p.join(s);
    p.run();
    assert!(held(&p.b, s).contains(&away), "b takes what a logged of S meanwhile");
    assert!(p.a.streams.caught_up(C, &s), "a reads S for b: caught up");
    assert!(p.b.streams.caught_up(C, &s));
}

// spec/sync-streams.md §4 (Reports: a server sends no message asking a report while
// `REPORT_WINDOW` it sent are not reported applied, and an Applied reports applied the message
// it names and every one before it), spec/sync-status.md §1: b's Applieds are held back while a logs
// more than the window of entries; a pushes the window and waits. Once they arrive, in order, a
// pushes the rest and counts b caught up (failed: a pushed on and forgot the oldest cursors).
#[test]
fn pushes_wait_while_the_report_window_is_full() {
    let s = sid(1);
    let mut p = Pair::sharing(&[s]);
    p.b.table.held = true;
    p.run();
    let window = osis_proto::limits::REPORT_WINDOW;
    let pushes = p.sent_by_a(43).len();
    let xs: Vec<BlobId> = (0..window + 10).map(|i| {
        let x = p.a.log(s, 100 + i);
        p.run_with(|ab, m| !ab && m.kind() == 44);
        x
    }).collect();
    assert_eq!(p.sent_by_a(43).len() - pushes, window, "a pushes the window and waits");
    assert!(!p.a.streams.caught_up(C, &s));
    p.release();
    p.run();
    assert!(xs.iter().all(|x| p.b.store.entry(&s, x).unwrap().is_some()));
    assert!(p.a.streams.caught_up(C, &s), "the rest pushed and reported");
}

// spec/sync-streams.md §4 (Reports: a server seals each message's cursor afresh), notes/principles.md
// (fast by construction): sealing a message's cursor afresh and reading the Applied naming it
// cost the server as many store rows per message at n and 10n messages served.
#[test]
fn a_fresh_cursor_per_message_costs_the_same_at_n_and_10n() {
    let per_message = |n: usize| {
        let s = sid(1);
        let mut p = Pair::sharing(&[s]);
        p.run();
        osis_base::costs::take();
        let before = p.sent_by_a(43).len();
        for i in 0..n {
            p.a.log(s, 100 + i);
            p.run();
        }
        let rows: u64 = osis_base::costs::take().into_iter().filter(|(k, ..)| *k == "store rows read <- streams" || *k == "store rows read").map(|(.., v)| v).sum();
        assert_eq!(p.sent_by_a(43).len() - before, n, "one push per entry");
        assert!(p.a.streams.caught_up(C, &s));
        rows as f64 / n as f64
    };
    // a fixed row or two per run amortized: compared per message, rounded up
    let (small, large) = (per_message(5), per_message(50));
    assert!(large.ceil() <= small.ceil(), "store rows per message: {small} at n, {large} at 10n");
}

// spec/sync-status.md §1 (every message carrying an event of S served to the source is reported
// applied): a push carrying only an ephemeral entry of S, at the log position the source already
// reported, counts as applied only by the Applied answering it.
#[test]
fn an_ephemeral_push_waits_for_its_applied() {
    let s = sid(1);
    let mut p = Pair::sharing(&[s]);
    p.a.log(s, 100);
    p.run();
    assert!(p.a.streams.caught_up(C, &s));
    let e = p.a.log_as(s, 120, Class::Ephemeral);
    // the push is on its way
    p.run_with(|ab, m| ab && m.kind() == 43);
    assert!(!held(&p.b, s).contains(&e));
    assert!(!p.a.streams.caught_up(C, &s), "a says b caught up on S, yet b lacks {e:?}");
    p.release();
    p.run();
    assert!(held(&p.b, s).contains(&e));
    assert!(p.a.streams.caught_up(C, &s), "the push applied and reported");
}

// spec/sync-streams.md §4 (Reports: a server seals each message's cursor afresh, so a cursor
// names one message, and an Applied reports the message whose cursor it names), spec/sync-status.md
// §1 (caught up): an Applied naming a message of an earlier connection (the same connection ID, the same log
// position) reports nothing on this one: a push of S whose own Applied is held back keeps S busy.
#[test]
fn an_applied_of_an_earlier_connection_reports_nothing() {
    let s = sid(1);
    let mut p = Pair::sharing(&[s]);
    p.a.log(s, 100);
    p.run();
    // the connection ends and comes back; a logs an ephemeral entry (no log position moves)
    p.a.streams.closed(C);
    p.b.streams.closed(C);
    p.join(s);
    p.run();
    let Some(Msg::Applied { cursor: old, stored: true, anchor: None }) = p.sent_by_b(44).last().map(|m| (*m).clone()) else { panic!("b reported") };
    let at = p.a.store.position(old.as_bytes()).unwrap();
    assert!(p.a.streams.caught_up(C, &s));
    // a reconnect again: the last Applied is of the connection before
    p.a.streams.closed(C);
    p.b.streams.closed(C);
    p.join(s);
    p.run_with(|ab, m| !ab && m.kind() == 44);
    let e = p.a.log_as(s, 120, Class::Ephemeral);
    p.run_with(|ab, m| !ab && m.kind() == 44);
    assert!(held(&p.b, s).contains(&e));
    assert_eq!(p.a.store.position(old.as_bytes()).unwrap(), at, "the old cursor names the stream's position");
    p.a.with(p.now, |st, c| st.message(c, C, Incoming::Push(Msg::Applied { cursor: old, stored: true, anchor: None })));
    assert!(!p.a.streams.caught_up(C, &s), "an Applied of an earlier connection reported this one's push");
    p.release();
    p.run();
    assert!(p.a.streams.caught_up(C, &s), "its own Applied reports it");
}

// spec/sync-status.md §1 (caught up: S, joined after the source's first Pull, waits for a reply
// reading it for the source): S leaves and opens again on one connection while a push of S is unreported;
// a never says b caught up on S while b lacks what the push carried, and does once quiet.
#[test]
fn a_member_left_and_rejoined_with_a_push_unreported() {
    let (mut p, s, _) = Pair::s_and_t();
    let x = p.a.log(s, 40_000);
    // b's Applieds and a's answers to Fetches held back: the push of x waits in b's hand
    p.run_with(|ab, m| (!ab && m.kind() == 44) || (ab && m.kind() == 20));
    p.a.leave(p.now, s);
    p.b.leave(p.now, s);
    p.join(s);
    let mut lacking_said = false;
    // b's join of S held back too
    p.run_with(|ab, m| (!ab && matches!(m.kind(), 41 | 44)) || (ab && m.kind() == 20));
    lacking_said |= p.a.streams.caught_up(C, &s) && !held(&p.b, s).contains(&x);
    p.release();
    p.run();
    lacking_said |= p.a.streams.caught_up(C, &s) && !held(&p.b, s).contains(&x);
    assert!(!lacking_said, "a said b caught up on S while b lacked {x:?}");
    assert!(held(&p.b, s).contains(&x));
    assert!(p.a.streams.caught_up(C, &s) && p.b.streams.caught_up(C, &s));
}

// spec/sync-streams.md §4 (Reports), spec/sync-status.md §1 (caught up): a requester whose every message
// carries only ephemeral entries (no log position moves on either side) is caught up both ways
// once quiet.
#[test]
fn ephemeral_only_traffic_both_ways_reaches_caught_up() {
    let s = sid(1);
    let mut p = Pair::sharing(&[s]);
    p.a.log(s, 100);
    p.b.log(s, 200);
    p.run();
    for i in 0..5 {
        let (x, y) = (p.a.log_as(s, 120 + i, Class::Ephemeral), p.b.log_as(s, 220 + i, Class::Ephemeral));
        p.run();
        assert!(held(&p.b, s).contains(&x) && held(&p.a, s).contains(&y));
        assert!(p.a.streams.caught_up(C, &s) && p.b.streams.caught_up(C, &s), "round {i}");
    }
}

// spec/sync-streams.md §4 Ephemeral (ephemeral entries count against `max_reply`; what does not fit follows
// in later replies or Streams), spec/sync-status.md §1: a listing cut by a reply's budget follows
// in Streams, and S is not caught up until it has.
#[test]
fn an_ephemeral_listing_cut_by_a_reply_follows() {
    let s = sid(1);
    let mut p = Pair::sharing(&[s]);
    p.a.log(s, 100);
    p.run();
    let all: std::collections::BTreeSet<BlobId> = (0..4).map(|i| p.a.log_as(s, 6000 + i, Class::Ephemeral)).collect();
    let r = pull_at(&mut p.a, p.now, Pull { follow: true, ephemeral: true, ..plain_pull(None, vec![], SMALL_REPLY) });
    assert!(!r.more);
    let mut got: std::collections::BTreeSet<BlobId> = added(&r.events).into_iter().filter(|b| all.contains(b)).collect();
    assert!(got.len() < all.len(), "the reply's budget cuts the listing");
    for _ in 0..4 {
        p.a.with(p.now, |st, c| st.tick(c).unwrap());
        for (_, f) in p.a.pipe.out.drain(..) {
            if let Msg::Stream(st) = f.msg() {
                got.extend(added(&st.events).into_iter().filter(|b| all.contains(b)));
            }
        }
        // b reports nothing here: S stays busy whatever was sent
        assert!(!p.a.streams.caught_up(C, &s), "a says b caught up on S, yet b applied none of the listing");
    }
    assert_eq!(got, all, "the rest follows in Streams");
}

// spec/sync-status.md §1 (complete pass): a pass asks a fresh Pull (`pull_again`), and caught up
// says which Pull it rests on (its place, `pull_seq`): one from before the pass counts for
// nothing, whatever the clock reads.
#[test]
fn caught_since_moves_with_a_fresh_pull() {
    let s = sid(1);
    let mut p = Pair::sharing(&[s]);
    p.run();
    let t0 = p.b.streams.caught_since(C, &s).unwrap();
    let pulls = p.sent_by_b(41).len();
    let before = p.b.streams.pull_seq();
    let now = p.now;
    p.b.with(now, |st, cx| st.again(cx, C));
    p.run();
    assert_eq!(p.sent_by_b(41).len(), pulls + 1, "one fresh Pull");
    let t1 = p.b.streams.caught_since(C, &s).unwrap();
    assert!(t1 > t0 && t1 > before, "the fresh Pull's place, in the same millisecond");
}

/// The durable entries of S a side holds (the ground truth caught up speaks of): its own logged,
/// and those the engine took (a reader's engine logs what it keeps itself).
fn held(side: &Side, s: Unit) -> std::collections::BTreeSet<BlobId> {
    side.store.entries(&s).unwrap().into_iter().map(|e| e.blob).chain(side.table.opened_under.iter().filter(|(x, _)| *x == s).map(|(_, b)| *b)).collect()
}

fn deliver(to: &mut Side, now: u64, f: Frame) {
    let m = f.msg();
    let inc = match f {
        Frame::Req(id, _) => Incoming::Request(id, m),
        Frame::Ans(id, _) => Incoming::Reply(To::Streams, id, m),
        Frame::Push(_) => Incoming::Push(m),
    };
    to.with(now, |st, c| st.message(c, C, inc));
}

// spec/sync-streams.md §4 (Applying: a listing from the start replaces what the source holds as
// present, trimmed or not, once read to its end): a source restored
// from before an entry answers the stored cursor (naming no position of its history) from the
// start, a whole listing not marked trimmed, in pages; a connection
// lost after the first page stores no cursor of the listing, so the next connection lists from
// the start again, to its end, and the entry the source lost is no longer known there.
#[test]
fn a_listing_cut_short_is_read_again_from_the_start() {
    let mut p = Pair::new();
    let s = sid(1);
    let x = p.a.log(s, 100);
    let y = p.a.log(s, 101);
    p.shared_read(s);
    p.run();
    assert!(knows(&p.b, p.b.src(), s, y));
    let mut a = Side::new(5);
    a.log(s, 100);
    // bodies inline (each under `INLINE_LIMIT`) past one reply's budget: two pages
    for i in 0..650 {
        a.log(s, 15_000 + i);
    }
    a.open.record = p.a.open.record;
    p.a = a;
    p.b.streams.closed(C);
    p.shared_read(s);
    p.seen.clear();
    // the connection is lost after the listing's first page
    let mut replies = 0;
    p.run_with(|ab, m| {
        if ab && matches!(m, Msg::PullReply(_)) {
            replies += 1;
        }
        replies > 1
    });
    let first: Vec<_> = p.sent_by_a(42).into_iter().filter_map(|m| if let Msg::PullReply(r) = m { Some(r.clone()) } else { None }).collect();
    assert!(matches!(first.as_slice(), [r] if r.whole && !r.trimmed && r.more), "{:?}", first.iter().map(|r| (r.whole, r.trimmed, r.more, r.events.len())).collect::<Vec<_>>());
    assert!(!knows(&p.b, p.b.src(), s, y), "a reply from the start ends what the old log showed");
    p.held.clear();
    p.a.streams.closed(C);
    p.b.streams.closed(C);
    p.shared_read(s);
    p.seen.clear();
    p.run();
    let again: Vec<_> = p.sent_by_a(42).into_iter().filter_map(|m| if let Msg::PullReply(r) = m { Some(r.clone()) } else { None }).collect();
    assert!(again.first().is_some_and(|r| r.whole), "read from the start again: {:?}", again.first().map(|r| (r.whole, r.more)));
    assert!(knows(&p.b, p.b.src(), s, x));
    assert!(!knows(&p.b, p.b.src(), s, y), "the listing read to its end is the source's live set");
    assert!(!p.b.streams.known().present(&s, &y));
}

// spec/sync-streams.md §4 (Applying; Joining: a join from the start is S's listing): a join of S
// from the start read to its end replaces what the source holds of S as present.
#[test]
fn a_join_from_the_start_replaces_presence() {
    let mut p = Pair::new();
    let (s, t) = (sid(1), sid(2));
    let x = p.a.log(s, 100);
    let y = p.a.log(s, 101);
    p.shared_read(s);
    p.shared_read(t);
    p.run();
    assert!(knows(&p.b, p.b.src(), s, y));
    // S leaves both sides, b keeping nothing of where it stood; a drops y and its deletion event
    // leaves the log, while the stream (T at it) reads on past the deletion horizon
    p.b.leave_as(p.now, s, true);
    p.a.leave(p.now, s);
    p.a.store.drop_entry(&s, &y, Vec::new()).unwrap();
    p.now += TOMBSTONE_LIFETIME_MS + 1;
    p.a.store.settle_at(Time(p.now)).unwrap();
    p.a.log(t, 102);
    p.run();
    // shared again: b rejoins S from the start
    p.a.join(p.now, s);
    p.b.join_on(p.now, C, s);
    p.seen.clear();
    p.run();
    assert!(p.sent_by_a(42).iter().all(|m| matches!(m, Msg::PullReply(r) if !r.whole)), "a join, not a whole listing");
    assert!(knows(&p.b, p.b.src(), s, x));
    assert!(!knows(&p.b, p.b.src(), s, y), "S's listing from the start is its live set there");
}

// spec/sync-streams.md §4 (Reports: a server counts what it sent held once an Applied reports it
// and nothing told it not held, and is served no Added of it back): an entry b takes from a is counted held at a from b's Applied, and b's
// stream never carries it back, at n and 10n; what b does not keep it tells, and a counts it not.
#[test]
fn an_entry_taken_is_counted_held_and_never_streamed_back() {
    let back = |n: usize, keep: bool| {
        let mut p = Pair::new();
        p.b.table.held = keep;
        let s = sid(1);
        p.shared_read(s);
        p.run();
        p.seen.clear();
        let xs: Vec<BlobId> = (0..n).map(|i| p.a.log(s, 100 + i)).collect();
        p.run();
        for x in &xs {
            assert_eq!(p.b.store.entry(&s, x).unwrap().is_some(), keep);
            assert_eq!(knows(&p.a, p.a.src(), s, *x), keep, "a counts b holding it exactly when b keeps it");
        }
        let echoed = p.seen.iter().filter(|(ab, m)| !*ab && matches!(m, Msg::PullReply(_) | Msg::Stream(_))).flat_map(|(_, m)| match m {
            Msg::PullReply(r) => r.events.clone(),
            Msg::Stream(st) => st.events.clone(),
            _ => Vec::new(),
        });
        echoed.filter(|(_, e)| matches!(e, Event::Added { .. })).count()
    };
    assert_eq!((back(3, true), back(30, true)), (0, 0), "nothing streamed back");
    assert_eq!((back(3, false), back(30, false)), (0, 0), "nothing streamed back");
}

// spec/sync-streams.md §4 (Reports: an Applied's anchor, a Pull naming one of no position of the
// server's history answered from the start): b takes x
// from a, and a counts it held there from b's Applied; b's store is restored from a backup taken
// before, its record kept, a's cursor of b's log still naming a position there (b's stream
// carried nothing since). a's first Pull names the anchor b gave, which the restored history
// lacks: b answers from the start, and its listing read to its end leaves x counted held there
// no more. a's replies to b are lost meanwhile, so b does not take x again.
#[test]
fn a_restored_store_is_not_counted_holding_what_it_took_after_the_backup() {
    let s = sid(1);
    let mut p = Pair::b_keeping(s);
    p.run();
    let backup = p.b.backup();
    let x = p.a.log(s, 100);
    p.run();
    assert!(p.b.store.entry(&s, &x).unwrap().is_some() && knows(&p.a, p.a.src(), s, x), "b took x and a counts it");
    p.b.restore(backup);
    p.a.streams.closed(C);
    assert!(p.b.store.entry(&s, &x).unwrap().is_none(), "the restored store lacks x");
    p.take_again();
    p.seen.clear();
    p.run_with(|ab, m| ab && matches!(m, Msg::PullReply(_) | Msg::Stream(_)));
    let pulls = p.sent_by_a(41);
    assert!(matches!(pulls.first(), Some(Msg::Pull(q)) if q.anchor.is_some()), "a's first Pull names the anchor: {pulls:?}");
    assert!(p.sent_by_b(42).first().is_some_and(|m| matches!(m, Msg::PullReply(r) if r.whole && !r.trimmed)), "answered from the start");
    assert!(!knows(&p.a, p.a.src(), s, x), "not counted held at the restored store");
}

// spec/sync-opens.md §5 (Positions: a position kept only against the history it was taken in),
// as above, with a second unit L whose y b took; on the reconnect L leaves
// a's stream before the reply from the start comes, which covers no L. L keeps nothing of where it
// stood at b: a counts b holding y no more and, shared again, L joins from the start (failed:
// L rejoined from its kept position, a position of b's restored log too, listing nothing and
// counting y held there).
#[test]
fn a_member_that_left_keeps_nothing_past_a_reply_from_the_start() {
    let mut p = Pair::new();
    p.b.table.held = true;
    let (s, l) = (sid(1), sid(2));
    p.b.log(s, 50);
    p.shared_read(s);
    p.shared_read(l);
    p.run();
    let backup = p.b.backup();
    let y = p.a.log(l, 100);
    p.run();
    assert!(p.b.store.entry(&l, &y).unwrap().is_some() && knows(&p.a, p.a.src(), l, y), "b took y and a counts it");
    p.b.restore(backup);
    p.a.streams.closed(C);
    p.take_again();
    p.a.leave(p.now, l);
    p.seen.clear();
    p.run_with(|ab, m| ab && matches!(m, Msg::PullReply(_) | Msg::Stream(_)));
    assert!(p.sent_by_b(42).first().is_some_and(|m| matches!(m, Msg::PullReply(r) if r.whole)), "answered from the start");
    assert!(!knows(&p.a, p.a.src(), l, y), "y not counted held at the restored store");
    p.a.join(p.now, l);
    p.run_with(|ab, m| ab && matches!(m, Msg::PullReply(_) | Msg::Stream(_)));
    let last = p.sent_by_a(41).into_iter().last().unwrap();
    assert!(matches!(last, Msg::Pull(q) if q.joins.iter().any(|(z, c)| *z == l.name() && c.is_none())), "L joins from the start: {last:?}");
}

// spec/sync-streams.md §4 (Reports: a newer anchor waits until a reply on the connection checked
// the one held): b takes x and y from a, a drops y, and b is restored
// from before both. The restored b pulls first and takes x again, and z new (inline, held as its
// message applies): its Applied's anchor, a position of the restored history, comes before any
// reply checked the one a holds, so it waits; a's Pull names the held one, b answers from the
// start, and y is counted held there no more.
#[test]
fn a_newer_anchor_waits_for_the_held_one_to_be_checked() {
    let s = sid(1);
    let mut p = Pair::b_keeping(s);
    p.run();
    let backup = p.b.backup();
    let x = p.a.log(s, 100);
    let y = p.a.log(s, 101);
    p.run();
    assert!(knows(&p.a, p.a.src(), s, x) && knows(&p.a, p.a.src(), s, y));
    p.a.store.drop_entry(&s, &y, Vec::new()).unwrap();
    p.run();
    assert!(knows(&p.a, p.a.src(), s, y), "a's drop leaves what b holds");
    p.b.restore(backup);
    p.a.streams.closed(C);
    p.a.log(s, 102);
    // b's connection first: it pulls a and takes x again before a pulls
    let rec = p.b.open.record.unwrap();
    p.b.with(p.now, |st, ctx| st.member_moved(ctx, Moved::Taken(C, rec, false)));
    p.seen.clear();
    p.run();
    assert!(p.b.store.entry(&s, &x).unwrap().is_some() && p.sent_by_b(44).iter().any(|m| matches!(m, Msg::Applied { anchor: Some(_), .. })), "b took x again and sent an anchor");
    let rec = p.a.open.record.unwrap();
    p.a.with(p.now, |st, ctx| st.member_moved(ctx, Moved::Taken(C, rec, false)));
    p.run();
    assert!(p.sent_by_b(42).iter().any(|m| matches!(m, Msg::PullReply(r) if r.whole)), "a's Pull named the held anchor: answered from the start");
    assert!(knows(&p.a, p.a.src(), s, x), "x held there again");
    assert!(!knows(&p.a, p.a.src(), s, y), "y counted held at the restored store no more");
    // the check made the waiting anchor the held one (a reconnect lists nothing again)
    p.a.streams.closed(C);
    p.b.streams.closed(C);
    p.take_again();
    p.seen.clear();
    p.run();
    assert!(p.sent_by_b(42).iter().all(|m| matches!(m, Msg::PullReply(r) if !r.whole)), "a reconnect is no listing from the start");
}

// spec/sync-streams.md §4 (Anchor: a newer anchor waits, with the counts its Applieds make, for a
// reply on its connection to check the one held, and ends with that connection):
// b takes x from a (the anchor a holds). On the next connection b takes y with a's
// replies lost, so y's count waits with b's newer anchor; that connection drops and b is restored
// from between the two. The next Pull names x's anchor, which the restored store has: a counts b
// holding x and not y, which it lacks (failed: the waiting anchor was kept and promoted there).
#[test]
fn a_count_waiting_on_an_unchecked_anchor_ends_with_its_connection() {
    let s = sid(1);
    let mut p = Pair::b_keeping(s);
    let x = p.a.log(s, 100);
    p.run();
    assert!(knows(&p.a, p.a.src(), s, x), "a counts b holding x");
    let backup = p.b.backup();
    p.a.streams.closed(C);
    p.b.streams.closed(C);
    let y = p.a.log(s, 101);
    p.take_again();
    p.run_with(|ab, m| !ab && matches!(m, Msg::PullReply(_) | Msg::Stream(_)));
    p.held.clear();
    assert!(p.b.store.entry(&s, &y).unwrap().is_some(), "b took y");
    p.a.streams.closed(C);
    p.b.restore(backup);
    assert!(p.b.store.entry(&s, &y).unwrap().is_none(), "the restored store lacks y");
    p.take_again();
    p.seen.clear();
    p.run_with(|ab, m| ab && matches!(m, Msg::PullReply(_) | Msg::Stream(_)));
    p.held.clear();
    assert!(p.sent_by_b(42).iter().all(|m| matches!(m, Msg::PullReply(r) if !r.whole)) && !p.sent_by_b(42).is_empty(), "a's Pull named x's anchor, which the restored store has");
    assert!(knows(&p.a, p.a.src(), s, x), "x counted on the anchor checked");
    assert!(!knows(&p.a, p.a.src(), s, y), "y's count ended with its connection");
}

// spec/sync-streams.md §4 (Anchor: an Applied counting any entry carries one): a and b each log x
// under a wrap of their own; a keeps its own, so holds b's send of x not as sent, and b counts
// it held from a's Applied, which carries a's anchor (failed: sent only for an entry held as
// sent, so that count stood on none).
#[test]
fn an_applied_counting_an_entry_held_otherwise_carries_the_anchor() {
    let mut p = Pair::new();
    p.b.table.held = true;
    let s = sid(1);
    let (x, bytes) = blob(100, Class::Durable);
    for (side, w) in [(&mut p.a, 1u8), (&mut p.b, 2u8)] {
        side.hold(s, Holding::Read);
        let e = Entry { blob: x, wrap: sealed(w), stamp: None, own: true, class: Class::Durable, expires: None };
        assert_eq!(side.store.log(&s, e, Some(bytes.clone())).unwrap(), Code::OK);
    }
    p.join(s);
    p.run();
    let carries = |m: &Msg| match m {
        Msg::PullReply(r) => r.events.iter().any(|(_, e)| matches!(e, Event::Added { blob_id, .. } if *blob_id == x)),
        Msg::Stream(st) => st.events.iter().any(|(_, e)| matches!(e, Event::Added { blob_id, .. } if *blob_id == x)),
        _ => false,
    };
    // each side sent x and the other reported it: whichever holds it not as sent (a keeps its own
    // wrap) still anchors its Applied
    for from_a in [true, false] {
        let i = p.seen.iter().position(|(ab, m)| *ab == from_a && carries(m)).expect("x sent");
        let applied = p.seen[i..].iter().find_map(|(ab, m)| match m {
            Msg::Applied { anchor, .. } if *ab != from_a => Some(anchor.is_some()),
            _ => None,
        });
        assert_eq!(applied, Some(true), "the Applied reporting x carries its anchor (sent by a: {from_a})");
    }
    assert_eq!(p.a.store.entry(&s, &x).unwrap().map(|e| e.wrap), Some(sealed(1)), "a holds x not as b sent it");
    assert!(knows(&p.b, p.b.src(), s, x), "b counts a holding x");
}

// spec/sync-streams.md §4 (Sends counted: a count stands on the anchor its Applied carries): an
// Applied reporting x with no anchor counts nothing at a, though b took x (failed: counted on
// no position of b's log, so a restore of b went unseen).
#[test]
fn an_applied_with_no_anchor_counts_nothing() {
    let s = sid(1);
    let mut p = Pair::b_keeping(s);
    p.run();
    let x = p.a.log(s, 100);
    p.run_with(|ab, m| !ab && m.kind() == 44);
    let mut stripped = 0;
    for (_, f) in std::mem::take(&mut p.held) {
        let Msg::Applied { cursor, stored, anchor } = f.msg() else { continue };
        stripped += usize::from(anchor.is_some());
        p.a.with(p.now, |st, c| st.message(c, C, Incoming::Push(Msg::Applied { cursor, stored, anchor: None })));
    }
    p.run();
    assert!(stripped > 0 && p.b.store.entry(&s, &x).unwrap().is_some(), "b took x and anchored its Applied");
    assert!(!knows(&p.a, p.a.src(), s, x), "no anchor, no count");
}

// spec/sync-streams.md §4 (Reports: a Pull ends the reports of the Streams the server sent after
// its cursor; Pushes: a Stream after one not applied is not applied): a push lost on the way puts
// b in a gap; its next Pull reads both entries again. a counts b holding exactly what b holds,
// and b keeps nothing for what it passed over.
#[test]
fn a_gap_is_counted_from_the_reply_that_reads_it_again() {
    for keep in [true, false] {
        let mut p = Pair::new();
        p.b.table.held = keep;
        let s = sid(1);
        p.shared_read(s);
        p.run();
        let x = p.a.log(s, 100);
        let mut lost = false;
        p.run_with(|ab, m| {
            let drop = ab && !lost && matches!(m, Msg::Stream(st) if st.cursor.is_some());
            lost |= drop;
            drop
        });
        p.held.clear();
        let y = p.a.log(s, 101);
        p.run();
        assert!(lost, "a pushed x");
        assert!(p.b.streams.caught_up(C, &s));
        for e in [x, y] {
            let held = p.b.store.entry(&s, &e).unwrap().is_some();
            assert_eq!(knows(&p.a, p.a.src(), s, e), held, "a counts b holding it exactly when b holds it (keep {keep})");
        }
        assert_eq!([x, y].iter().all(|e| p.b.store.entry(&s, e).unwrap().is_some()), keep, "b keeps them exactly when its table holds them");
        assert_eq!(p.b.streams.holding(C), 0, "nothing kept for the gap");
    }
}

// spec/sync-streams.md §4 (Reports: a server keeps every message an Applied may name, and a
// listing's pages are reported applied as they apply): b's first sync of
// S is a listing from the start of far more pages than `REPORT_WINDOW`; a counts b holding every
// entry b took (failed: a kept only the newest pages' cursors and counted their sends alone,
// while b counted them all and never streamed them back).
#[test]
fn a_long_listing_is_counted_held_whole() {
    let s = sid(1);
    let mut p = Pair::new();
    p.b.table.held = true;
    // about 7 KB inline each: two to a page of `SMALL_REPLY`
    let xs: Vec<BlobId> = (0..300).map(|i| p.a.log(s, 7000 + i)).collect();
    p.b.pipe.max_reply = Some(SMALL_REPLY as u64);
    p.shared_read(s);
    // a follows b's stream before b pulls
    p.run_with(|ab, m| !ab && m.kind() == 41);
    // b's pushes of what it takes are lost and a's Pull reading them again waits: what b took
    // reaches a by b's Applieds, and b streams back nothing they counted
    p.release();
    p.run_with(|ab, m| (!ab && matches!(m, Msg::Stream(st) if st.cursor.is_some())) || (ab && m.kind() == 41));
    p.held.retain(|(ab, _)| *ab);
    p.release();
    p.run();
    let pages = p.sent_by_a(42).len();
    assert!(pages > 2 * osis_proto::limits::REPORT_WINDOW, "{pages} pages");
    assert!(xs.iter().all(|x| p.b.store.entry(&s, x).unwrap().is_some()));
    let uncounted = xs.iter().filter(|x| !knows(&p.a, p.a.src(), s, **x)).count();
    assert_eq!(uncounted, 0, "a counts b holding every entry it took");
}

// spec/sync-streams.md §4 (Sends counted: a requester tells 14 only where it told no refusal
// since its last Applied, and the server leaves uncounted what it told): b keeps S in a blind store and
// holds a's push of y in hand awaiting its body; a sends x under a bad stamp, which b refuses
// (code 9) as it comes. y's body comes and both pushes apply before one Applied: b tells nothing
// more of x (failed: b forgot its refusal at y's apply, and told x not held, 14, at x's).
#[test]
fn a_refusal_told_before_an_earlier_apply_stands_for_the_report() {
    let (mut p, k) = Pair::kept();
    p.join(k);
    p.run();
    let y = p.a.stamped(&k, 40_000, true);
    // b's Fetch of y is held back: the push of y stays in hand
    p.run_with(|ab, m| !ab && m.kind() == 19);
    let x = p.a.stamped(&k, 500, false);
    p.run_with(|ab, m| !ab && m.kind() == 19);
    assert!(p.b.store.entry(&k, &y).unwrap().is_none(), "y's push is in hand");
    p.release();
    p.run();
    assert!(p.b.store.entry(&k, &y).unwrap().is_some());
    let told: Vec<Code> = p.sent_by_b(43).iter().flat_map(|m| match m {
        Msg::Stream(st) if st.cursor.is_none() => st.events.iter().filter_map(|(_, e)| match e {
            Event::Refused(b, c) if *b == x => Some(*c),
            _ => None,
        }).collect(),
        _ => Vec::new(),
    }).collect();
    assert_eq!(told, [Code::NO_STAMP], "b refused x once, and told nothing more of it");
}

// hostile requester: one pulling on and never reporting is answered `REPORT_WINDOW` replies
// asking a report, then refused (spec/sync-streams.md §4 Reports: no message asking a report past
// the window), however long it goes on.
#[test]
fn a_requester_never_reporting_is_refused_past_the_window() {
    let s = sid(1);
    let mut p = Pair::sharing(&[s]);
    p.a.log(s, 100);
    let window = osis_proto::limits::REPORT_WINDOW;
    let mut cursor = None;
    let mut answered = Vec::new();
    for i in 0..window + 3 {
        let id = TOP_BIT | (1000 + i as u32);
        let pull = Pull { id, ..plain_pull(cursor.clone(), Vec::new(), REPLY_BUDGET) };
        p.a.with(p.now, |st, c| st.message(c, C, Incoming::Request(id, Msg::Pull(Box::new(pull)))));
        let answer = p.a.pipe.out.drain(..).find_map(|(_, f)| match f {
            Frame::Ans(x, _) if x == id => Some(f.msg()),
            _ => None,
        });
        match answer {
            Some(Msg::PullReply(r)) => {
                assert!(r.report);
                cursor = r.cursor.map(osis_proto::Cursor::into_bytes);
                answered.push(true);
            }
            Some(Msg::Error { code, .. }) => {
                assert_eq!(code, Code::DECLINED);
                answered.push(false);
            }
            m => panic!("{m:?}"),
        }
    }
    assert!(answered[..window].iter().all(|x| *x), "the window answered");
    assert!(answered[window..].iter().all(|x| !*x), "refused past it");
}

// spec/sync-streams.md §4 (Flow control: a stream owing an Applied not sent yet applies no
// message): b's pushes find no room, so the Applied for x waits; a's push of y stays in hand
// until it goes, so what b reports at once stays what one step applied (failed: y applied
// behind it, the next Applied covering both).
#[test]
fn nothing_applies_while_an_applied_waits() {
    let s = sid(1);
    let mut p = Pair::sharing(&[s]);
    p.b.table.held = true;
    p.run();
    p.b.pipe.full = true;
    let x = p.a.log(s, 100);
    p.run();
    let y = p.a.log(s, 101);
    p.run();
    // what a's stream shows of a is recorded as each message applies
    assert!(knows(&p.b, p.b.src(), s, x), "x's push applied");
    assert!(!knows(&p.b, p.b.src(), s, y), "y's push waits for x's Applied");
    p.b.pipe.full = false;
    p.run();
    assert!(knows(&p.b, p.b.src(), s, y));
    assert!(knows(&p.a, p.a.src(), s, x) && knows(&p.a, p.a.src(), s, y));
    assert!(p.a.streams.caught_up(C, &s));
}

// hostile requester: refusals told of entries a never sent it grow nothing at a, the same at 2
// floods as at 20 (what an Applied is judged against is only what a sent).
#[test]
fn refusals_of_entries_never_sent_grow_nothing() {
    let flood = |n: u8| {
        let s = sid(1);
        let mut p = Pair::sharing(&[s]);
        p.a.log(s, 100);
        p.run();
        for k in 0..n {
            let events = (0..20u8).map(|i| (s.name(), Event::Refused(junk_id(k, i), Code::DECLINED))).collect();
            let st = osis_proto::Stream { events, cursor: None, report: false, seq: 0 };
            p.a.with(p.now, |t, c| t.message(c, C, Incoming::Push(Msg::Stream(Box::new(st)))));
        }
        p.a.streams.holding(C)
    };
    assert_eq!(flood(2), flood(20));
}

// hostile source: Streams b passes over in a gap, each with made-up IDs, leave it holding the same
// at 2 as at 20 (failed: each one's entries were kept for the next Applied to report).
#[test]
fn streams_passed_over_grow_nothing() {
    let flood = |n: u8| {
        let s = sid(1);
        let mut p = Pair::sharing(&[s]);
        p.run();
        for k in 0..n {
            let events = (0..20u8).map(|i| (s.name(), Event::Added { blob_id: junk_id(k, i), blob: None, wrap: sealed(1), stamp: None })).collect();
            let st = osis_proto::Stream { events, cursor: Some(osis_proto::Cursor::new(vec![k; 8]).unwrap()), report: true, seq: 1000 + u64::from(k) };
            p.b.with(p.now, |t, c| t.message(c, C, Incoming::Push(Msg::Stream(Box::new(st)))));
        }
        p.b.streams.holding(C)
    };
    assert_eq!(flood(2), flood(20));
}

/// A made-up blob ID, distinct per `(k, i)`.
fn junk_id(k: u8, i: u8) -> BlobId {
    let mut id = [0xcc; 32];
    id[0] = k;
    id[1] = i;
    BlobId(id)
}

// spec/sync-streams.md §3 (Durability: the records and the cursors stored in them are durable):
// a requester restarted (streams started from its store) reconnecting to its source pulls from
// its stored cursor: no listing from the start, and what the source showed is still known.
#[test]
fn a_restart_pulls_from_the_stored_cursor() {
    let (mut p, s, x) = Pair::read_one();
    p.b.restart_all(7);
    p.a.streams.closed(C);
    assert!(knows(&p.b, p.b.src(), s, x), "known is durable");
    let y = p.a.log(s, 101);
    p.take_again();
    p.seen.clear();
    p.run();
    let pulls = p.sent_by_b(41);
    assert!(pulls.iter().all(|m| matches!(m, Msg::Pull(q) if q.cursor.is_some() && q.joins.is_empty())), "{pulls:?}");
    assert!(p.sent_by_a(42).iter().all(|m| matches!(m, Msg::PullReply(r) if !r.whole)));
    assert!(knows(&p.b, p.b.src(), s, y));
}

/// Two sides keeping `k` in a blind store, synced; then `a` takes two more entries (one too large to come
/// inline) and `b`'s store meets `fault` at its durable write `crash` while pulling them; `b`
/// restarts and reconnects. Whether the fault was met before the pull ended.
fn fault_while_pulling(fault: osis_store::Fault, crash: u64) -> bool {
    let (mut p, k) = Pair::kept();
    let w = p.a.stamped(&k, 100, true);
    p.join(k);
    p.run();
    assert!(p.b.store.entry(&k, &w).unwrap().is_some());
    let x = p.a.stamped(&k, 200, true);
    let y = p.a.stamped(&k, INLINE_LIMIT as usize + 1000, true);
    p.b.backend.faults().at(crash, fault);
    p.b.faulty = true;
    p.run();
    let reached = p.b.backend.faults().crashed() || p.b.backend.faults().take_failed();
    p.b.restart_all(8);
    p.a.streams.closed(C);
    p.join(k);
    p.seen.clear();
    p.run();
    assert!(!p.b.down);
    let whole = p.sent_by_a(42).iter().any(|m| matches!(m, Msg::PullReply(r) if r.whole));
    assert!(!whole, "crash at write {crash}: the reconnect read from the start");
    for b in [w, x, y] {
        assert!(p.b.store.entry(&k, &b).unwrap().is_some(), "crash at write {crash}: an entry is lost");
        assert!(knows(&p.b, p.b.src(), k, b), "crash at write {crash}: presence is lost");
    }
    reached
}

// spec/sync-streams.md §3 (Durability: a cursor is stored only with what it covers applied) and
// §4 (Reports): a restart at every durable write between a pull and its Applied loses nothing,
// and the reconnect reads from the stored cursor, never from the start; so does one write
// failing alone (later ones work: a body not taken is no body applied).
#[test]
fn a_restart_at_any_write_of_a_pull_loses_nothing() {
    for fault in [osis_store::Fault::Crash, osis_store::Fault::Fail] {
        let mut n = 0;
        while fault_while_pulling(fault, n) {
            n += 1;
            assert!(n < 100, "the pull ends");
        }
        assert!(n > 2, "the pull wrote: {n}");
    }
}

/// Both sides read `n` units with an entry each and are synced; `b` restarts and both take
/// their records again over a new connection, every member kept. The bytes and the Pulls of the reconnect's streams.
fn restart_reconnect_streams(n: u8) -> (usize, usize, u64) {
    let mut p = Pair::new();
    for i in 1..=n {
        p.a.log(sid(i), 100 + i as usize);
        p.shared_read(sid(i));
    }
    p.run();
    p.b.restart_all(7);
    p.a.streams.closed(C);
    p.take_again();
    p.seen.clear();
    let before = p.a.store.committed() + p.b.store.committed();
    p.run();
    let bytes = p.seen.iter().map(|(_, m)| m.encode().len()).sum();
    let pulls = p.seen.iter().filter(|(_, m)| m.kind() == 41).count();
    (bytes, pulls, p.a.store.committed() + p.b.store.committed() - before)
}

// spec/sync-streams.md §4 (Costs: an idle reconnect costs a few round trips, and bytes that do
// not grow with the number of units shared), after a restart: opens' reconnect (Resume,
// Digest, an empty filter generation; tests/it/opens.rs) and the streams' (a Pull each way from
// the stored cursors, a cursor write each side and no member row), at n and 10n shared units
// (but for the widths of the integers they name). The session's Hello and proofs cost the same
// whatever is shared.
#[test]
fn a_reconnect_after_a_restart_costs_the_same_at_10n() {
    let at = |n| {
        let (streams, pulls, commits) = restart_reconnect_streams(n);
        assert!(pulls <= 2, "at n = {n}: {pulls} Pulls");
        // a fresh cursor each reply (never the one given: equal bytes would tell the requester
        // the server's log did not move), so each side stores its cursor once
        assert!(commits <= 2, "at n = {n}: {commits} store commits");
        crate::opens::restart_reconnect_bytes(n) + streams
    };
    let (small, large) = (at(10), at(100));
    assert!(large <= small + 32, "{small} bytes at n, {large} at 10n");
}

// ---- relay-only entries ----

/// A side holding unit `x` as `h` as a member on C and on
/// a second connection D, quiet.
fn relay_side(x: &Unit, h: Holding) -> (Side, ConnId) {
    let mut a = Side::new(1);
    let d = ConnId(2);
    a.hold(*x, h);
    a.table.writers.insert(1);
    a.join_on(1_000, C, *x);
    a.join_on(1_000, d, *x);
    a.pipe.out.clear();
    (a, d)
}

/// A relay-only blob of `x` expiring at `expiry`, stamped by writer `stamp` (none: unstamped), as a Stream with no cursor.
fn relay_stream(x: &Unit, n: usize, expiry: u64, stamp: Option<u8>) -> (BlobId, Msg) {
    let mut rng = SeededRng::from_u64(n as u64);
    let p = Prefix::new([n as u8; 16], Some(Time(expiry))).unwrap().with_class(Class::Relay);
    let (_, bytes) = osis_blob::frame(&p, &vec![n as u8; n], &mut rng).unwrap();
    let b = osis_blob::blob_id(&bytes);
    let wrap = sealed(0);
    let stamp = stamp.map(writer).map(|(by, key)| Stamp::sign(key.sign(), by.into(), &x.name(), &b, &wrap));
    let ev = Event::Added { blob_id: b, blob: Some(bytes), wrap, stamp };
    (b, Msg::Stream(Box::new(osis_proto::Stream { events: vec![(x.name(), ev)], cursor: None, report: false, seq: 0 })))
}

/// The pushes of relay-only entry `b` a side sent on `c`.
fn relayed(side: &Side, c: ConnId, b: BlobId) -> usize {
    side.pipe.out.iter().filter(|(x, f)| *x == c && matches!(f.msg(), Msg::Stream(st) if st.cursor.is_none() && st.events.iter().any(|(_, e)| matches!(e, Event::Added { blob_id, .. } if *blob_id == b)))).count()
}

// spec/sync-store.md §6 (Taken once), spec/sync-streams.md §4 (Relay-only entries): a node keeping
// S unread passes a relay-only entry on to every other peer sharing S, never back to the one it
// came from, and drops a repeat; one past its expiry it drops.
#[test]
fn a_relay_only_entry_is_passed_on_once_to_the_other_peers() {
    let x = Unit::kept(Tid::from_bytes([0x60; 15]));
    let (mut a, d) = relay_side(&x, Holding::Kept);
    let (b, st) = relay_stream(&x, 40, 61_000, Some(1));
    for _ in 0..2 {
        a.with(1_000, |y, c| y.message(c, C, Incoming::Push(st.clone())));
    }
    assert_eq!(relayed(&a, d, b), 1, "passed on once");
    assert_eq!(relayed(&a, C, b), 0, "never back to its source");
    let (late, st) = relay_stream(&x, 41, 1_000, Some(1));
    a.with(1_000, |y, c| y.message(c, C, Incoming::Push(st)));
    assert_eq!(relayed(&a, d, late), 0, "at its expiry: dropped");
}

// spec/sync-store.md §6 (Relay-only): a node keeping S in a blind store passes on only a relay-only entry
// with a stamp it would take, so only S's writers make it pass anything on: one
// unstamped or stamped by another goes no further; a writer's does.
#[test]
fn a_node_keeping_s_in_a_blind_store_passes_on_only_a_writers_relay() {
    let x = Unit::kept(Tid::from_bytes([0x60; 15]));
    for (n, stamp, passed) in [(40, None, 0), (41, Some(2), 0), (42, Some(1), 1)] {
        let (mut a, d) = relay_side(&x, Holding::Kept);
        let (b, st) = relay_stream(&x, n, 61_000, stamp);
        a.with(1_000, |y, c| y.message(c, C, Incoming::Push(st)));
        assert_eq!(relayed(&a, d, b), passed, "blob {n}");
    }
}

// spec/sync-store.md §6 (Taken once): a relay-only blob one source gives so that it does not open, as under a false
// wrap, was not taken: another source giving it as it is has it delivered and passed on.
#[test]
fn a_relay_given_falsely_shuts_out_no_other_source() {
    let x = sid(0x60);
    let (mut a, d) = relay_side(&x, Holding::Read);
    let (b, st) = relay_stream(&x, 40, 61_000, Some(1));
    for (opens, from, on) in [(None, C, d), (Some(true), d, C)] {
        a.table.relay = opens;
        a.with(1_000, |y, c| y.message(c, from, Incoming::Push(st.clone())));
        assert_eq!(relayed(&a, on, b), usize::from(opens.is_some()), "{opens:?}");
    }
}

// spec/sync-compaction.md §2 (Passing on): a node that reads S passes on a relay-only entry only
// when it verified it new; one delivered before, or that does not open, goes no further.
#[test]
fn a_reader_passes_on_only_a_verified_new_relay_only_entry() {
    let x = sid(0x60);
    for (opened, n, passed) in [(Some(true), 40, 1), (Some(false), 41, 0), (None, 42, 0)] {
        let (mut a, d) = relay_side(&x, Holding::Read);
        a.table.relay = opened;
        let (b, st) = relay_stream(&x, n, 61_000, Some(1));
        a.with(1_000, |y, c| y.message(c, C, Incoming::Push(st)));
        assert_eq!(relayed(&a, d, b), passed, "{opened:?}");
    }
}

// spec/sync-streams.md §4 (Joining: a connection that takes a record pulls its members from where
// the record holds them), notes/growth.md (no per-session growth): a record let go and taken again,
// its member at the stream, moves no stored position: its side commits only the new connection's
// reply (the stream's cursor), no row of the member.
#[test]
fn a_rejoin_from_where_it_stood_writes_no_place() {
    let mut p = Pair::new();
    let s = sid(1);
    p.a.log(s, 100);
    p.shared_read(s);
    p.run();
    let rec = p.b.open.record.unwrap();
    let before = p.b.store.committed();
    p.b.with(p.now, |st, ctx| st.member_moved(ctx, Moved::Released(C, rec)));
    p.a.streams.closed(C);
    p.a.join(p.now, s);
    p.b.with(p.now, |st, ctx| st.member_moved(ctx, Moved::Taken(C, rec, false)));
    p.run();
    assert_eq!(p.b.store.committed(), before + 1, "commits for a release and a take from where S stood");
}

// spec/sync-streams.md §4 (Joining): a member that left at the stream's cursor, still
// stored as at it, is stored at that cursor once the stream moves on without it: after a restart
// it rejoins from there and takes what came since.
#[test]
fn a_member_left_at_the_stream_rejoins_from_there_after_the_cursor_moved() {
    let mut p = Pair::new();
    let (s1, s2) = (sid(1), sid(2));
    p.a.log(s1, 100);
    p.a.log(s2, 101);
    p.shared_read(s1);
    p.shared_read(s2);
    p.run();
    p.b.leave(p.now, s1);
    p.run();
    let z = p.a.log(s1, 102);
    p.a.log(s2, 103);
    p.now += 1_000;
    p.run();
    assert!(!knows(&p.b, p.b.src(), s1, z), "not pulled while left");
    p.b.restart_all(9);
    p.b.join(p.now, s2);
    p.b.join(p.now, s1);
    p.run();
    assert!(knows(&p.b, p.b.src(), s1, z), "rejoined from where it stood, not from the moved cursor");
}

// spec/sync-streams.md §4 (Joining: a connection that takes a record pulls its members from where
// the record holds them, with no join for one that left the stream at its cursor): t left with
// the connection at the cursor, s earlier, before entries of s the stream passed while s was
// away; on the next connection t is pulled with no join, s joins from where it stopped and gets
// what was logged meanwhile.
#[test]
fn only_a_member_stopped_at_the_cursor_rejoins_with_no_join() {
    let (mut p, s, t) = Pair::s_and_t();
    p.a.leave(p.now, s);
    p.b.leave(p.now, s);
    let away = p.a.log(s, 101);
    p.a.log(t, 102);
    p.run();
    for x in [&mut p.a, &mut p.b] {
        x.leave(p.now, t);
        x.streams.closed(C);
    }
    let pulls = p.sent_by_b(41).len();
    p.join(s);
    p.join(t);
    p.run();
    let first = p.sent_by_b(41).into_iter().nth(pulls).unwrap();
    assert!(matches!(first, Msg::Pull(q) if q.joins.len() == 1 && q.joins[0].0 == s.name() && q.joins[0].1.is_some()), "s joins from where it stopped, t with no join: {first:?}");
    let src = p.b.src();
    assert!(knows(&p.b, src, s, away), "what s missed while away");
}


// spec/sync-streams.md §4 (Joining), spec/sync-judgement.md §6 (Raised to read): S raised
// to read while its source is away, its record's place held in memory: the record's next take
// joins S from the start there.
#[test]
fn a_pull_anew_while_away_reaches_the_place_held() {
    let (mut p, k) = Pair::kept();
    let x = p.a.stamped(&k, 3000, true);
    p.join(k);
    p.run();
    let rec = p.b.open.record.unwrap();
    p.a.streams.closed(C);
    p.b.streams.closed(C);
    assert_eq!(p.b.streams.places(), 1, "the record's place stays with it");
    p.b.hold(k, Holding::Read);
    p.b.with(p.now, |st, ctx| st.tick(ctx)).unwrap();
    let pulls = p.sent_by_b(41).len();
    p.a.join(p.now, k);
    p.b.with(p.now, |st, ctx| st.member_moved(ctx, Moved::Taken(C, rec, false)));
    p.run();
    assert!(p.sent_by_b(41).iter().skip(pulls).any(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(k.name(), None)])), "joined from the start");
    assert!(p.b.store.entry(&k, &x).unwrap().is_some());
}

// spec/sync-streams.md §4 (Joining: no reply applied after a member left moves where it stood,
// nor a pull of it from the start since): the reply to b's join of S arrives after S left again
// and was raised to read (pulled anew there); S's next join is from the start, so what b refused
// kept in a blind store is shown again.
#[test]
fn a_reply_after_its_member_left_moves_nothing_of_it() {
    let (mut p, k, _) = reply_held_past_a_leave();
    p.release();
    let pulls = p.sent_by_b(41).len();
    p.b.join_on(p.now, C, k);
    p.run();
    assert!(p.sent_by_b(41).iter().skip(pulls).any(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(k.name(), None)])), "joined from the start");
}

// spec/sync-status.md §1 (caught up: on the connection S is open on, this node's last Pull there
// answered with `more` false): a record
// taken again, its place saying every member at the stream, is caught up on the new connection
// only once that connection's first Pull is answered.
#[test]
fn a_taken_record_is_caught_up_only_once_answered() {
    let s = sid(1);
    let mut p = Pair::sharing(&[s]);
    p.run();
    assert!(p.b.streams.caught_up(C, &s));
    let rec = p.b.open.record.unwrap();
    p.a.streams.closed(C);
    p.b.streams.closed(C);
    p.a.join(p.now, s);
    p.b.with(p.now, |st, ctx| st.member_moved(ctx, Moved::Taken(C, rec, false)));
    p.b.with(p.now, |st, ctx| st.tick(ctx)).unwrap();
    assert!(!p.b.streams.caught_up(C, &s), "nothing answered on this connection yet");
    p.run();
    assert!(p.b.streams.caught_up(C, &s));
}

// spec/sync-opens.md §1 (one connection per pair: the loser lets its record go), spec/sync-streams.md
// §3 (Durability: the cursor covers what was applied): a push arriving on a connection after it
// released its record moves nothing of the record's place: the record's next connection pulls
// what that push carried.
#[test]
fn a_push_after_the_release_moves_no_cursor() {
    let s = sid(1);
    let mut p = Pair::sharing(&[s]);
    p.run();
    let x = p.a.log(s, 100);
    p.run_with(|ab, m| ab && m.kind() == 43);
    assert!(!p.held.is_empty(), "a's push of x held back");
    let rec = p.b.open.record.unwrap();
    // b's connection loses its pair: released, a's push still on the way
    p.b.open.members.remove(&C);
    p.b.with(p.now, |st, ctx| st.member_moved(ctx, Moved::Released(C, rec)));
    for (_, f) in std::mem::take(&mut p.held) {
        let m = f.msg();
        p.b.with(p.now, |st, ctx| st.message(ctx, C, Incoming::Push(m)));
    }
    p.a.streams.closed(C);
    p.b.streams.closed(C);
    assert!(!knows(&p.b, p.b.src(), s, x));
    // the record taken again
    p.a.join(p.now, s);
    p.b.open.members.entry(C).or_default().insert(s, member());
    p.b.with(p.now, |st, ctx| st.member_moved(ctx, Moved::Taken(C, rec, false)));
    p.run();
    assert!(knows(&p.b, p.b.src(), s, x), "pulled from where the record stood");
}

// spec/sync-opens.md §5 (Positions: a stop kept lasts the connection it closed on): S
// closed keeping its stop, its connection ends and its record is taken again with S opened on
// the new connection before the next tick: the stop the old connection kept going at that tick
// leaves S's place on the new one as it stands.
#[test]
fn a_stop_reopened_before_its_tick_stays() {
    let (mut p, s, x) = Pair::read_one();
    let rec = p.b.open.record.unwrap();
    p.b.leave_as(p.now, s, false);
    p.a.streams.closed(C);
    p.b.streams.closed(C);
    p.b.with(p.now, |st, ctx| st.member_moved(ctx, Moved::Taken(C, rec, false)));
    p.a.join(p.now, s);
    p.b.join(p.now, s);
    p.b.with(p.now, |st, ctx| st.tick(ctx)).unwrap();
    assert!(knows(&p.b, p.b.src(), s, x), "what the source showed of S stays");
    p.run();
    assert!(p.b.streams.caught_up(C, &s));
}

// spec/sync-opens.md §6 (whether or not a connection holds the record),
// spec/sync-set.md §3 (Stopping: shreds S's entries in its store): S closed for a record no connection
// holds (`Moved::Gone`), or shredded and held again while its source is away, goes from the
// record's place held in memory (with what its source showed, for the close): at the record's
// next take S joins from the start.
#[test]
fn a_member_gone_or_shredded_while_away_joins_anew() {
    for shred in [false, true] {
        let (mut p, s, x) = Pair::read_one();
        let rec = p.b.open.record.unwrap();
        p.a.streams.closed(C);
        p.b.streams.closed(C);
        if shred {
            p.b.store.shred(&s).unwrap();
            p.b.hold(s, Holding::Read);
        } else {
            p.b.open.members.remove(&C);
            p.b.with(p.now, |st, ctx| st.member_moved(ctx, Moved::Gone(rec, s)));
            assert!(!knows(&p.b, p.b.src(), s, x), "what it showed goes with the member");
            p.b.open.members.entry(C).or_default().insert(s, member());
        }
        let pulls = p.sent_by_b(41).len();
        p.a.join(p.now, s);
        p.b.with(p.now, |st, ctx| st.member_moved(ctx, Moved::Taken(C, rec, false)));
        p.run();
        assert!(p.sent_by_b(41).iter().skip(pulls).any(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(s.name(), None)])), "joined from the start (shred {shred})");
        assert!(knows(&p.b, p.b.src(), s, x), "shred {shred}");
    }
}

// spec/sync-streams.md §3 (Node log: a unit's incarnation at a source), §4 (Applying: a began
// event): a source that stops holding S, shreds it and holds it again while its peer is away logs
// no deletion of what it held; the peer resuming from its stored cursor reads S's began event and
// pulls S from the start there, its listing replacing what it counted the source holding.
#[test]
fn a_source_holding_s_again_is_pulled_from_the_start() {
    let (mut p, s, x) = Pair::read_one();
    assert!(knows(&p.b, p.b.src(), s, x));
    let rec = p.b.open.record.unwrap();
    p.a.streams.closed(C);
    p.b.streams.closed(C);
    p.a.set.remove(&s);
    p.a.store.set_holdings(&[(s, None)]).unwrap();
    p.a.store.shred(&s).unwrap();
    p.a.hold(s, Holding::Read);
    let y = p.a.log(s, 101);
    let pulls = p.sent_by_b(41).len();
    p.a.join(p.now, s);
    p.b.with(p.now, |st, ctx| st.member_moved(ctx, Moved::Taken(C, rec, false)));
    p.run();
    assert!(p.sent_by_b(41).iter().skip(pulls).any(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(s.name(), None)])), "S pulled from the start at the source");
    assert!(knows(&p.b, p.b.src(), s, y));
    assert!(!knows(&p.b, p.b.src(), s, x), "the old incarnation's entry is not counted held there");
}

// spec/sync-opens.md §5 (Positions: a began event ends S's log at the source, and what it
// showed goes with it): as above, the join from the start held back: the old incarnation's entry
// is counted held there no more at once, the new one's from the same message is. Fails with what
// the old log showed kept until the join's listing ends.
#[test]
fn a_began_event_drops_what_the_old_log_showed() {
    let (mut p, s, x) = Pair::read_one();
    let rec = p.b.open.record.unwrap();
    p.a.streams.closed(C);
    p.b.streams.closed(C);
    p.a.set.remove(&s);
    p.a.store.set_holdings(&[(s, None)]).unwrap();
    p.a.store.shred(&s).unwrap();
    p.a.hold(s, Holding::Read);
    let y = p.a.log(s, 101);
    p.a.join(p.now, s);
    p.b.with(p.now, |st, ctx| st.member_moved(ctx, Moved::Taken(C, rec, false)));
    let mut replies = 0;
    p.run_with(|ab, m| {
        if ab && matches!(m, Msg::PullReply(_)) {
            replies += 1;
        }
        replies > 1
    });
    assert!(p.sent_by_b(41).iter().any(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(s.name(), None)])), "joined from the start");
    assert!(!p.held.is_empty(), "the join's reply held back");
    assert!(!knows(&p.b, p.b.src(), s, x), "the old log's entry goes with it");
    assert!(knows(&p.b, p.b.src(), s, y), "the new log's stays");
}

// spec/sync-opens.md §5 (Positions: of S's log at the source: a began event read outside a
// listing of S from the start), spec/sync-streams.md §4 (Applying): a began event within a
// listing of S from the start moves nothing, so a source sending one there (it never should)
// gets no pull of S from the start again.
#[test]
fn a_began_event_in_a_listing_from_the_start_pulls_nothing_again() {
    let s = sid(1);
    let mut p = Pair::new();
    let x = p.a.log(s, 100);
    p.shared_read(s);
    p.run_with(|ab, m| ab && m.kind() == 42);
    let from_start = |p: &Pair| p.sent_by_b(41).iter().filter(|m| matches!(m, Msg::Pull(q) if q.cursor.is_none() || q.joins.contains(&(s.name(), None)))).count();
    let pulls = from_start(&p);
    let held = std::mem::take(&mut p.held);
    assert!(!held.is_empty(), "the listing held back");
    for (_, f) in held {
        let (Frame::Ans(id, _), Msg::PullReply(mut r)) = (f.clone(), f.msg()) else { panic!("a PullReply: {f:?}") };
        r.events.insert(0, (s.name(), Event::Began));
        p.b.with(p.now, |st, c| st.message(c, C, Incoming::Reply(To::Streams, id, Msg::PullReply(r))));
    }
    p.run();
    assert!(knows(&p.b, p.b.src(), s, x));
    assert_eq!(from_start(&p), pulls, "S pulled from the start again");
}

/// b keeps S in a blind store and joins it from where it stopped (a leave and a join), the join's reply
/// held back; S leaves again and is raised to read (pulled anew there). The pair, S and where the
/// held-back join said S stopped.
fn reply_held_past_a_leave() -> (Pair, Unit, Vec<u8>) {
    let (mut p, k) = Pair::kept();
    p.a.stamped(&k, 3000, true);
    p.join(k);
    p.run();
    p.b.leave(p.now, k);
    p.b.join(p.now, k);
    p.run_with(|ab, m| ab && m.kind() == 42);
    assert_eq!(p.held.len(), 1, "the join's reply held back");
    let Some(Msg::Pull(q)) = p.sent_by_b(41).last().copied() else { panic!("b's join") };
    let [(_, Some(stopped))] = q.joins.as_slice() else { panic!("joined from where it stopped: {q:?}") };
    let stopped = stopped.clone().into_bytes();
    p.b.leave(p.now, k);
    p.b.hold(k, Holding::Read);
    p.b.with(p.now, |st, ctx| st.tick(ctx)).unwrap();
    (p, k, stopped)
}

// spec/sync-streams.md §4 (Joining: no reply applied after a member left moves where it stood, nor
// a join of it after it was shared again): as above, but S is shared again (a join from the
// start) before the old join's reply lands, and leaves again before the new join's reply; S's
// next join is from the start.
#[test]
fn a_reply_after_its_member_opened_again_moves_nothing_of_it() {
    let (mut p, k, _) = reply_held_past_a_leave();
    p.b.join(p.now, k);
    p.release();
    p.run_with(|ab, m| ab && m.kind() == 42);
    assert!(matches!(p.sent_by_b(41).last(), Some(Msg::Pull(q)) if q.joins == vec![(k.name(), None)]), "opened again: joined from the start");
    p.b.leave(p.now, k);
    p.release();
    let pulls = p.sent_by_b(41).len();
    p.b.join_on(p.now, C, k);
    p.run();
    assert!(p.sent_by_b(41).iter().skip(pulls).any(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(k.name(), None)])), "joined from the start");
}

// spec/sync-streams.md §1 (Stall: what the peer owes), §4 (Pushes; Reports): what `a`'s stream
// waits on `b` for. With a member shared and no Pull of `b`'s come, its first Pull; with its
// Applied lost, a report of each message asking one (by the oldest's number); neither once `b`
// pulled to the end and reported.
#[test]
fn what_a_peer_owes_a_stream() {
    let mut p = Pair::new();
    let s = sid(1);
    p.a.log(s, 100);
    p.shared_read(s);
    let owed = |p: &Pair| p.a.streams.owed(&p.a.open, C);
    assert_eq!(owed(&p), (None, Some(0)), "a member shared, no Pull yet");
    p.run_with(|ab, m| !ab && matches!(m, Msg::Applied { .. }));
    assert!(matches!(owed(&p), (Some(_), None)), "pulled to the end, its report lost: {:?}", owed(&p));
    p.held.clear();
    p.a.log(s, 101);
    p.run();
    assert_eq!(owed(&p), (None, None), "pulled to the end and reported");
    // b joins S again from the start, its reply asked small: followed, but its join is left in
    // pages, so its next Pull is owed
    for i in 0..300 {
        p.a.log(s, 1000 + i);
    }
    p.run();
    let c = last_cursor_from_a(&p);
    let r = pull_at(&mut p.a, p.now, Pull { follow: true, ..plain_pull(Some(c), vec![(s, None)], SMALL_REPLY) });
    assert!(!r.more && matches!(r.joins.as_slice(), [(_, Some(_))]), "the stream at its end, the join in pages");
    assert!(matches!(owed(&p), (_, Some(_))), "a join left to read on owes a Pull: {:?}", owed(&p));
}

// spec/sync-streams.md principle (a lost or replayed message costs a re-read, never a wrong view),
// spec/wire.md §11.1 (replies carry it): b's first Pull is answered with a
// whole listing naming x; a drops x and b learns it. That reply delivered again, with no Pull of b
// out, is ignored: a is not counted holding x again.
#[test]
fn a_reply_delivered_again_is_ignored() {
    let (mut p, s, x) = Pair::read_one();
    let (id, first) = p.seen.iter().find_map(|(ab, m)| match m {
        Msg::PullReply(r) if *ab && r.whole => Some((m.id(), m.clone())),
        _ => None,
    }).unwrap();
    p.a.store.drop_entry(&s, &x, Vec::new()).unwrap();
    p.run();
    assert!(!knows(&p.b, p.b.src(), s, x), "b learned x left a");
    deliver(&mut p.b, p.now, Frame::Ans(id, first.encode()));
    p.run();
    assert!(!knows(&p.b, p.b.src(), s, x), "the old reply moved nothing");
}

// spec/sync-streams.md §4 (Sends counted: the requester tells each entry the messages it reports
// carried that it does not hold, before the Applied), spec/sync-status.md §2 (By a source's
// report): b applies a push announcing x as its row while x's fetch is held back and reports it
// applied with y, which came inline; b tells x not held (14) before that Applied, so a counts b
// holding y and never x, the body
// b lacks (else a could count its own commit held elsewhere and drop its only copy). Once b takes
// x, its stream shows it and a counts it held there.
#[test]
fn a_row_reported_applied_is_told_not_held() {
    let s = sid(1);
    let mut p = Pair::sharing(&[s]);
    p.b.table.held = true;
    p.run();
    // y comes inline, so the Applied carries an anchor and counts what it does not tell
    let y = p.a.log(s, 100);
    let x = p.a.log(s, 40_000);
    // a's answer to b's Fetch of x is held back
    p.run_with(|ab, m| ab && m.kind() == 20);
    assert!(knows(&p.b, p.b.src(), s, x) && !held(&p.b, s).contains(&x), "b keeps x's row, not its body");
    assert!(held(&p.b, s).contains(&y));
    assert!(!p.sent_by_b(44).is_empty(), "b reported the push applied");
    assert!(knows(&p.a, p.a.src(), s, y), "the Applied counts y");
    assert!(!knows(&p.a, p.a.src(), s, x), "a counts b holding x, which b lacks");
    let order: Vec<(bool, bool)> = p.seen.iter().filter(|(ab, _)| !*ab).map(|(_, m)| (matches!(m, Msg::Applied { .. }), matches!(m, Msg::Stream(st) if st.events.iter().any(|(_, e)| matches!(e, Event::Refused(b, c) if *b == x && *c == Code::DECLINED))))).filter(|(a, t)| *a || *t).collect();
    let told = order.iter().position(|(_, t)| *t).expect("x told not held");
    let applied = order.iter().rposition(|(a, _)| *a).expect("an Applied went");
    assert!(told < applied, "told before the Applied reporting it: {order:?}");
    p.release();
    p.run();
    assert!(held(&p.b, s).contains(&x));
    assert!(knows(&p.a, p.a.src(), s, x), "counted once b holds it");
}

// spec/sync-streams.md §4 (Fill order; §5 First sync): role entries before anything else is asked, then order 0
// before the rest, then the highest order first, then what does not open.
#[test]
fn bodies_are_asked_in_fill_order() {
    let mut p = Pair::new();
    let s = sid(1);
    let (z, h, l, u) = (p.a.log(s, 40_001), p.a.log(s, 40_002), p.a.log(s, 40_003), p.a.log(s, 40_004));
    let (role, bytes) = blob(40_005, Class::Durable);
    assert_eq!(p.a.store.log(&s, entry(&s, role, None), Some(bytes)).unwrap(), Code::OK);
    p.b.table.rank = BTreeMap::from([(z, Rank::Order(0)), (h, Rank::Order(5)), (l, Rank::Order(4)), (u, Rank::Unopened)]);
    p.shared_read(s);
    let mut answered = 0;
    p.run_with(|ab, m| {
        answered += usize::from(ab && m.kind() == 20);
        // the first Fetch is out alone
        ab && m.kind() == 20 && answered == 1
    });
    let fetches = |p: &Pair| -> Vec<Vec<BlobId>> { p.sent_by_b(19).into_iter().map(|m| if let Msg::Fetch { ids, .. } = m { ids.iter().flat_map(|(_, bs)| bs.clone()).collect() } else { vec![] }).collect() };
    assert_eq!(fetches(&p), [vec![role]], "nothing else asked while role entries are out");
    p.release();
    p.run();
    assert_eq!(fetches(&p).concat(), [role, z, h, l, u]);
}

// ---- stamps at a store (spec/sync-store.md §3-§4; the rules of the model StoreStamps) ----

/// What `b` holds of `k`.
fn holds(p: &Pair, k: Unit, b: BlobId) -> bool {
    p.b.store.entry(&k, &b).unwrap().is_some()
}

// Judged by the roster held now: a stamp of one the roster gives no write is refused and told, its row kept,
// and the entry taken once the roster gives it, its bytes held under another unit or not
#[test]
fn a_stamp_refused_is_taken_once_the_roster_gives_write() {
    for elsewhere in [false, true] {
        let (mut p, k) = Pair::kept();
        let x = p.a.stamped(&k, 500, false);
        if elsewhere {
            let other = sid(1);
            p.b.hold(other, Holding::Read);
            assert_eq!(p.b.log(other, 500), x, "b holds its bytes under another unit");
        }
        p.join(k);
        p.run();
        assert!(!holds(&p, k, x));
        assert_eq!(p.a.streams.known().refusal(p.a.src(), &k, &x), Some(Code::NO_STAMP), "told");
        p.b.table.writers.insert(2);
        p.run();
        assert!(holds(&p, k, x), "taken, its bytes held elsewhere: {elsewhere}");
        assert!(!p.a.streams.known().refusing(p.a.src(), &k), "its stream shows it");
    }
}

// Roles first: what a source shows of the roster is here before a stamp is judged, so one of a writer whose
// removal the source holds is never taken, whichever the source logged first, listed or pushed, by one page or
// many. Taken once, a stamp stays good.
#[test]
fn a_removed_writers_stamp_is_taken_by_no_store_shown_the_removal() {
    for case in 0..32 {
        let [role_first, pushed, pages, inline, role_inline] = [1, 2, 4, 8, 16].map(|b| case & b != 0);
        let (mut p, k) = Pair::kept();
        p.b.table.writers.insert(2);
        let earlier = p.a.stamped(&k, 90, false);
        if pushed {
            p.join(k);
            p.run();
        }
        if pages {
            p.b.pipe.max_reply = Some(SMALL_REPLY as u64);
            for n in 0..60 {
                p.a.stamped(&k, 2000 + n, true);
            }
        }
        let size = |inline: bool| if inline { 500 } else { INLINE_LIMIT as usize + 500 };
        let mut stamp = BlobId([0; 32]);
        for role in [role_first, !role_first] {
            match role {
                true => drop(p.b.table.ends.insert(p.a.takes(&k, size(role_inline) + 1, None), 2)),
                false => stamp = p.a.stamped(&k, size(inline), false),
            }
        }
        p.join(k);
        p.run();
        assert!(!holds(&p, k, stamp), "role first {role_first}, pushed {pushed}, pages {pages}, inline {inline}, its role entry {role_inline}");
        assert_eq!(holds(&p, k, earlier), pushed, "what was taken stays");
        assert_eq!(p.a.streams.known().refusal(p.a.src(), &k, &stamp), Some(Code::NO_STAMP));
    }
}

// ... and a source that shows a role entry it never gives holds no stamp back for good
#[test]
fn a_role_entry_never_given_holds_back_no_stamp() {
    let (mut p, k) = Pair::kept();
    let size = INLINE_LIMIT as usize + 500;
    let role = p.a.takes(&k, size, None);
    let x = p.a.stamped(&k, 500, true);
    p.join(k);
    p.run_with(|ab, m| ab && m.kind() == 20);
    assert!(!holds(&p, k, x), "waits for the role entry asked");
    let (_, Frame::Ans(id, _)) = p.held.remove(0) else { panic!("the Fetch's answer") };
    p.held.clear();
    let items = vec![osis_proto::Fetched { blob_id: role, entry: None }];
    p.b.with(p.now, |st, c| st.message(c, C, Incoming::Reply(To::Streams, id, Msg::FetchReply { id, items })));
    p.run();
    assert!(holds(&p, k, x));
}

// spec/sync-judgement.md §4 (What a source holds: each row's want judged again when what it reads moves): an
// entry shown before its source went, and judged again while no source was up, is fetched once one is. Fails
// where who shares the unit is read and not followed.
#[test]
fn an_entry_judged_with_no_source_up_is_fetched_once_one_is() {
    let (mut p, k) = Pair::kept();
    let x = p.a.stamped(&k, INLINE_LIMIT as usize + 500, true);
    p.join(k);
    p.run_with(|ab, m| ab && m.kind() == 20);
    assert!(knows(&p.b, p.b.src(), k, x) && !holds(&p, k, x), "shown, its fetch unanswered");
    p.held.clear();
    for side in [&mut p.a, &mut p.b] {
        side.streams.closed(C);
    }
    // what its stamp is judged by moves, and stands as it did
    p.b.table.writers.remove(&1);
    p.b.table.writers.insert(1);
    p.b.with(p.now, |s, c| s.tick(c)).unwrap();
    p.take_again();
    p.run();
    assert!(holds(&p, k, x));
}

// spec/sync-status.md §1 (Sources and caught up): S is busy while a body of it is asked for: a source is caught up on S only once it
// answered what it was asked for by commit ID, so no pass ends before.
#[test]
fn a_body_asked_by_id_keeps_s_busy_until_answered() {
    let (mut p, s, _) = Pair::read_one();
    assert!(p.b.streams.caught_up(C, &s));
    let id = osis_engine::sync::BodyId::of(osis_base::CommitId([7; 32]), None);
    p.b.with(p.now, |st, ctx| st.ask_in(ctx, C, s, Ask::Body(id)));
    p.run_with(|ab, m| ab && matches!(m, Msg::Wanted { .. }));
    assert!(!p.b.streams.caught_up(C, &s), "asked and not answered");
    p.release();
    p.run();
    assert!(p.b.streams.caught_up(C, &s));
}

// promise: peer-word-bounded
// spec/sync-store.md §3 Taken on their own signature: a role commit no part of which could have applied is not held, and
// its source told so; it is asked for again once a write comes on a grant it lacked, and at no other write,
// and holds nothing up meanwhile.
#[test]
fn a_refused_role_commit_is_wanted_again_by_its_grants_alone() {
    let of = |n: u8| (osis_base::Actor::Thing(Tid::from_bytes([n; 15])), Tid::from_bytes([9; 15]));
    for h in [Holding::Kept, Holding::Open, Holding::Read] {
        let (mut p, k) = (Pair::new(), Unit::kept(Tid::from_bytes([10; 15])));
        p.a.hold(k, Holding::Kept);
        p.b.hold(k, h);
        let x = p.a.takes(&k, 40_000, None);
        p.b.table.lacks.insert(x, [of(1), of(2)].into());
        p.join(k);
        p.run();
        let asked = |p: &Pair| p.sent_by_b(19).len();
        assert_eq!((asked(&p), holds(&p, k, x)), (1, false), "held {h:?}");
        p.b.table.grants.push(of(3));
        p.run();
        assert_eq!(asked(&p), 1, "another grant, held {h:?}");
        assert!(!p.b.streams.shows_wanted(p.b.src(), &k), "nothing said to its source waits for it, held {h:?}");
        // the last of what it lacked
        p.b.table.lacks.remove(&x);
        p.b.table.grants.push(of(2));
        p.run();
        assert_eq!((asked(&p), holds(&p, k, x)), (2, true), "held {h:?}");
    }
}

// spec/sync-store.md §3 Taken on their own signature: a piece of a role commit that came before the commit opened to
// nothing, and is asked for again once the commit waits for it, at a reader and at a store.
#[test]
fn a_piece_that_came_before_its_role_commit_is_asked_for_again() {
    for (h, shut) in [(Holding::Kept, false), (Holding::Kept, true), (Holding::Open, false)] {
        let (mut p, k) = (Pair::new(), Unit::kept(Tid::from_bytes([10; 15])));
        p.a.hold(k, Holding::Kept);
        p.b.hold(k, h);
        (p.b.table.opens_by, p.b.table.shut) = (Some(3), shut);
        let x = p.a.takes(&k, 40_000, None);
        p.join(k);
        p.run();
        assert_eq!((p.sent_by_b(19).len(), holds(&p, k, x)), (1, false), "asked for once, and no good");
        p.run();
        assert_eq!(p.sent_by_b(19).len(), 1);
        p.b.table.pieces.insert(x);
        p.b.table.newly.push(x);
        p.run();
        assert_eq!(p.sent_by_b(19).len(), 2);
        assert!(p.b.table.taken.contains(&x), "held {h:?}, shut {shut}");
    }
}

// A stamp a store takes goes on an entry held with none, or in place of one no store takes now, and replaces no
// other (spec/sync-streams.md §4 Applying), at a reader and a store
#[test]
fn a_new_stamp_replaces_only_one_no_store_takes() {
    for (held, sent, kept) in [(None, 1, Some(1)), (None, 2, None), (Some(2), 1, Some(1)), (Some(1), 3, Some(1)), (Some(1), 2, Some(1))] {
        let mut p = Pair::new();
        let s = sid(1);
        for side in [&mut p.a, &mut p.b] {
            side.hold(s, Holding::Read);
            side.table.writers.insert(1);
            side.table.writers.insert(3);
        }
        let (b, bytes) = blob(500, Class::Durable);
        let of = |w: Option<u8>| Entry { stamp: w.and_then(|w| entry(&s, b, Some(w)).stamp), ..entry(&s, b, Some(1)) };
        assert_eq!(p.a.store.log(&s, of(Some(sent)), Some(bytes.clone())).unwrap(), Code::OK);
        assert_eq!(p.b.store.log(&s, of(held), Some(bytes)).unwrap(), Code::OK);
        p.join(s);
        p.run();
        assert_eq!(p.b.store.entry(&s, &b).unwrap().unwrap().stamp, of(kept).stamp, "held by {held:?}, sent {sent}");
    }
}

// spec/sync-judgement.md §4 (What a source holds: each row's want judged again when what it reads moves),
// notes/principles.md (work in proportion to what changes): b refuses n entries of a writer its roster lacks,
// keeping their rows. The roster giving it write judges each of the n wants once; held, they are judged no more.
#[test]
fn a_roster_move_judges_the_wants_it_moves_alone() {
    let count = |n: usize| {
        let (mut p, k) = Pair::kept();
        let x: Vec<BlobId> = (0..n).map(|i| p.a.stamped(&k, 500 + i, false)).collect();
        p.join(k);
        p.run();
        assert!(x.iter().all(|b| knows(&p.b, p.b.src(), k, *b) && !holds(&p, k, *b)));
        let judged = |p: &mut Pair, w: u8| {
            osis_base::costs::take();
            p.b.table.writers.insert(w);
            p.run();
            osis_base::costs::take().iter().filter(|(name, _, _)| *name == "streams: wants").map(|(_, _, c)| c).sum::<u64>()
        };
        let moved = judged(&mut p, 2);
        assert!(x.iter().all(|b| holds(&p, k, *b)), "each taken once the roster moved");
        (moved, judged(&mut p, 3))
    };
    assert_eq!(count(3), (3, 0));
    assert_eq!(count(30), (30, 0));
}

// spec/sync-opens.md §4 Wanted: one that wants a thing is served its roster alone, and is the rest's once it
// holds the thing
#[test]
fn a_wanter_is_served_the_roster_alone() {
    let (mut p, k) = Pair::kept();
    let (role, x) = (p.a.takes(&k, 400, None), p.a.stamped(&k, 500, true));
    p.b.hold(k, Holding::Wanted);
    let (as_server, as_wanter) = (Member { class: SourceClass::Wanted, own: SourceClass::Store }, Member { class: SourceClass::Store, own: SourceClass::Wanted });
    p.a.join_as(p.now, C, k, as_server);
    p.b.join_as(p.now, C, k, as_wanter);
    p.run();
    assert!(holds(&p, k, role) && !holds(&p, k, x));
    assert!(!knows(&p.b, p.b.src(), k, x), "not even shown");
    for side in [&mut p.a, &mut p.b] {
        side.leave(p.now, k);
        side.hold(k, Holding::Kept);
    }
    let m = Member { class: SourceClass::Store, own: SourceClass::Store };
    p.a.join_as(p.now, C, k, m);
    p.b.join_as(p.now, C, k, m);
    p.run();
    assert!(holds(&p, k, x));
}

// spec/sync-opens.md §4 Wanted: one that wants a thing serves nothing of it, listed or pushed, to a peer that says it
// holds it and that no roster here gives a role (`Shared::gives`)
#[test]
fn a_wanter_serves_nothing_of_what_it_wants() {
    let (mut p, k) = Pair::kept();
    let role = p.a.takes(&k, 400, None);
    p.a.hold(k, Holding::Wanted);
    p.a.join_as(p.now, C, k, Member { class: SourceClass::Store, own: SourceClass::Wanted });
    p.b.join_as(p.now, C, k, Member { class: SourceClass::Wanted, own: SourceClass::Store });
    let y = p.b.takes(&k, 401, None);
    p.run();
    let pushed = p.a.takes(&k, 402, None);
    p.run();
    assert!(p.a.store.entry(&k, &y).unwrap().is_some(), "it pulls what it wants");
    for b in [role, pushed] {
        assert!(!holds(&p, k, b) && !knows(&p.b, p.b.src(), k, b));
    }
    p.a.store.unlog_entry(&k, &pushed).unwrap();
    p.run();
    let told = |e: &(UnitName, Event)| matches!(e.1, Event::Deleted(_));
    assert!(!p.seen.iter().any(|(ab, m)| *ab && match m {
        Msg::Stream(s) => s.events.iter().any(told),
        Msg::PullReply(r) => r.events.iter().any(told),
        _ => false,
    }), "nor what went of it");
}

// spec/sync-opens.md §2: nothing is pushed on a connection whose peer owes a proof, and what was held back goes
// once it answers
#[test]
fn nothing_is_pushed_to_a_peer_that_owes_a_proof() {
    let (mut p, s, _) = Pair::read_one();
    p.a.open.unagreed.insert(C);
    let y = p.a.log(s, 200);
    let e = p.a.log_as(s, 201, Class::Ephemeral);
    let sent = p.seen.len();
    p.run();
    assert_eq!(p.seen.len(), sent);
    p.a.open.unagreed.remove(&C);
    p.run();
    assert!(knows(&p.b, p.b.src(), s, y) && knows(&p.b, p.b.src(), s, e));
}
