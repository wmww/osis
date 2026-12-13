//! Streams alone (osis_sync::streams): two sides over real stores, each serving and pulling
//! over one connection whose frames go through the real codec; the shared set, the engine's
//! opening and the fabric scripted. One test per rule of spec/sync-streams.md §3-§5 it implements,
//! each `SN_*` control of core/test/tla/net/NetStream.tla named on its test, and costs at n and
//! 10n.

use osis_base::format::TOMBSTONE_LIFETIME_MS;
use osis_base::{BlobId, Tid, Time};
use osis_sync::types::{Unit, UnitName};
use osis_crypto::{RoleKey, Secret32, SeededRng, WRAP_LEN, role_key};
use osis_engine::sync::{Holding, SyncSet};
use osis_blob::{Class, Prefix};
use osis_proto::limits::{REPLY_BUDGET, SMALL_REPLY, TOP_BIT};
use osis_proto::{Code, Event, Id, Msg, Pull};
use osis_store::{MemoryBackend, MemoryRoot, RecordId};
use osis_sync::opens::{LeftAt, Leaving, Member, Moved, Positions, Reported};
use osis_sync::session::{Incoming, To};
use osis_sync::read::Ask;
use osis_sync::store::Source;
use osis_sync::streams::{Ctx, Ground, INLINE_LIMIT, Opening, Rank, Shared, Streams, Wire};
use osis_sync::types::{ConnId, Credential, Entry, Result, SourceClass};
use osis_sync::Store;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;
use crate::harness::caps;
use crate::harness::sid::{Serve, Sid};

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
    /// What opening a relay-only blob gives (none: it does not open).
    relay: Option<osis_engine::sync::RelayOpened>,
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
    /// Role entries by this node's judgement (`Ground::role_entry`).
    role: std::collections::BTreeSet<BlobId>,
    /// Superseding entries of every epoch (`Ground::supersedes_epoch`).
    superseding: std::collections::BTreeSet<BlobId>,
    /// Entries whose wrap a held sync roles secret opens at a node keeping S in a blind store:
    /// role entries it takes on their own signature (`Ground::unread_opens`, `take_unread`).
    role_opens: std::collections::BTreeSet<BlobId>,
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
        Ok(match (self.pends, self.held) {
            (true, _) => Opening::Pends,
            (false, true) => Opening::Held,
            (false, false) => {
                self.taken.insert(e.blob);
                Opening::Taken
            }
        })
    }
    fn holds(&mut self, b: &BlobId) -> bool {
        self.taken.contains(b)
    }
    fn unread_opens(&mut self, _s: &Unit, b: &BlobId, _wrap: &[u8; WRAP_LEN]) -> bool {
        self.role_opens.contains(b)
    }
    fn take_unread(&mut self, _store: &Store, _s: &Unit, e: &Entry, _bytes: &[u8]) -> Result<Opening> {
        Ok(if self.role_opens.contains(&e.blob) { Opening::Held } else { Opening::NotOpen })
    }
    fn unkept(&mut self, _store: &Store, b: &BlobId) -> Result<()> {
        self.unkept.push(*b);
        Ok(())
    }
    fn rank(&mut self, _s: &Unit, b: &BlobId, _w: &[u8; WRAP_LEN]) -> Rank {
        self.rank.get(b).copied().unwrap_or(Rank::Unopened)
    }
    fn counted(&mut self, _s: &Unit, b: &BlobId) -> bool {
        self.counted.contains(b)
    }
    fn role_entry(&mut self, _s: &Unit, b: &BlobId) -> bool {
        self.role.contains(b)
    }
    fn supersedes_epoch(&mut self, _s: &Unit, _role: osis_base::Role, _e: &osis_crypto::Epoch, b: &BlobId) -> bool {
        self.superseding.contains(b)
    }
    fn open_relay(&mut self, _s: &Unit, _e: &Entry, _bytes: &[u8]) -> Result<osis_engine::sync::RelayOpened> {
        Ok(self.relay.unwrap_or(osis_engine::sync::RelayOpened::NotOpen))
    }
    fn want(&mut self, _store: &Store, _s: &Unit, c: &osis_base::CommitId) -> Result<Option<osis_sync::streams::Given>> {
        self.asked += 1;
        Ok(self.bodies.get(c).map(|b| (b.clone(), [7; WRAP_LEN], None)))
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
}

fn member() -> Member {
    Member { class: SourceClass::Reader, own: SourceClass::Reader, by: Some(Credential::SyncProof([0; 32])), outdated: None, via: Default::default() }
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
    set: SyncSet,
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
        let record = store.with_tx(|t| t.record_create([seed as u8; 32], &osis_store::Named::default())).unwrap();
        Side { backend, root, streams: Streams::new(store.clone()), store, table: Table { log: log.clone(), ..Table::default() }, pipe: Pipe { log, ..Pipe::default() }, open: Open { record: Some(record), ..Open::default() }, reported: Vec::new(), folded: 0, set: SyncSet::default(), down: false, faulty: false }
    }

    /// Another peer record in this side's store.
    fn new_record(&mut self, r: u8) -> RecordId {
        self.store.with_tx(|t| t.record_create([r; 32], &osis_store::Named::default())).unwrap()
    }

    fn hold(&mut self, s: Unit, h: Holding) {
        self.set.ids.insert(s, h);
        self.store.set_sync_set(&self.set).unwrap();
    }

    /// The store reopened over its device (a restart).
    fn restart(&mut self, seed: u64) {
        self.store = Store::open(Box::new(self.backend.clone()), Box::new(self.root.clone()), Box::new(SeededRng::from_u64(seed))).unwrap();
        self.store.set_sync_set(&self.set).unwrap();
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
        self.leave_as(now, s, Leaving::Kept);
    }

    /// Member S leaves C as opens says (`how`, spec/sync-opens.md §6 Positions).
    fn leave_as(&mut self, now: u64, s: Unit, how: Leaving) {
        if let Some(m) = self.open.members.get_mut(&C) {
            m.remove(&s);
        }
        if let Some(p) = self.open.positions.get_mut(&C) {
            p.forget(&s);
        }
        self.with(now, |st, ctx| st.member_moved(ctx, Moved::Left(C, s, LeftAt { src: osis_sync::store::Source::Conn(C), reported: None, outdated: false, how })));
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
        let e = Entry { blob: b, wrap: [n as u8; WRAP_LEN], stamp: None, deposited: false, own: true, role: false, class, expires: None };
        assert_eq!(self.store.log(&s, e, Some(bytes), false).unwrap(), Code::OK);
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

    /// A pair keeping `Sid::kept(10)` unread at both sides.
    fn kept() -> (Pair, Sid) {
        let mut p = Pair::new();
        let k = Sid::kept(10);
        k.keep(&mut p.a);
        k.keep(&mut p.b);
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
        Msg::Want { id: TOP_BIT | 3, max_reply: 32_768, ids: vec![(s.name(), vec![osis_base::CommitId([1; 32])])] },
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

// ---- kept in a blind store: a unit's steps and stamps ----

/// What a side does with a unit kept in a blind store.
trait OnSide {
    fn keep(&self, side: &mut Side);
    fn stamped(&self, side: &mut Side, n: usize, good: bool) -> BlobId;
    fn stamped_by(&self, side: &mut Side, n: usize, write: Secret32) -> BlobId;
}

impl OnSide for Sid {
    /// A side keeping this unit in a blind store, its root registered.
    fn keep(&self, side: &mut Side) {
        side.hold(self.id, Holding::Unread);
        side.store.serve(self.root());
    }

    /// A stamped entry of a fresh blob taken into `side`'s store.
    fn stamped(&self, side: &mut Side, n: usize, good: bool) -> BlobId {
        self.stamped_by(side, n, if good { self.write.clone() } else { Secret32::from_bytes([0xee; 32]) })
    }

    /// An entry of a fresh blob stamped by write secret `write`, in `side`'s store.
    fn stamped_by(&self, side: &mut Side, n: usize, write: Secret32) -> BlobId {
        let good = write.expose() == self.write.expose();
        let (b, bytes) = blob(n, Class::Durable);
        let w = [3u8; WRAP_LEN];
        let key = role_key(RoleKey::Write, &write);
        let stamp = osis_blob::sign_stamp(&key, &self.id.name(), &b, &w, false);
        let e = Entry { blob: b, wrap: w, stamp: Some(stamp), deposited: false, own: false, role: false, class: Class::Durable, expires: None };
        // a bad stamp is planted as a read S's own entry would be: the server serves what it holds
        if good {
            assert_eq!(side.store.take_stamped(&self.id, &e, bytes, &[]).unwrap(), Code::OK);
        } else {
            side.hold(self.id, Holding::Read);
            assert_eq!(side.store.log(&self.id, e, Some(bytes), false).unwrap(), Code::OK);
            side.hold(self.id, Holding::Unread);
        }
        b
    }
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

// spec/sync-streams.md §4 (Stream: both sides pull), SN_bothpull: whoever dialed, each side pulls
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
// §4 (What a source holds: a row per entry shown, its body fetched by its want), SN_cursor: a body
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

// spec/sync-streams.md §4 (Pushes: seq), the storm-489005 scenario, SN_rearm: a lost push is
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

// spec/sync-streams.md §4 (Reading: filtered by the connection's shared set), SN_gate: a member the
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

// spec/sync-streams.md §3 (Cursor: one naming no position of this history), SN_inc, SN_copies:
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

// spec/sync-streams.md §3 (Cursor: a restart keeps the incarnations before it), SN_history: after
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
// the live set and recent deletions), SN_listdels: a whole reply carries the deletion events the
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
// one from the start read to its end), SN_infer_lit, SN_infer_knew: a trimmed whole listing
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

// spec/sync-streams.md §4 (Joining: a join in pages keeps its own position), SN_joindur, and
// spec/sync-streams.md §4 (Reports: a join's own until the message merging it is
// covered), SN_lostolder.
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

// spec/sync-opens.md §6 (Positions), spec/sync-judgement.md §4 (`known`): what a source
// showed of S lasts while S is a member there or its stop is kept. Closed keeping its stop, S
// keeps it and, opened again, rejoins from where it stood (not from the start); closed keeping
// nothing, it goes; a kept stop goes once its connection ends (at the next tick).
#[test]
fn what_a_source_showed_lasts_with_its_stop() {
    let (mut p, s, x) = Pair::read_one();
    let src = p.b.src();
    assert!(knows(&p.b, src, s, x));
    // kept: still known; opened again, it reads from where it stood
    p.b.leave_as(p.now, s, Leaving::Kept);
    assert!(knows(&p.b, src, s, x), "kept with its stop");
    let y = p.a.log(s, 101);
    p.b.join(p.now, s);
    p.run();
    let last = p.sent_by_b(41).into_iter().last().unwrap();
    assert!(matches!(last, Msg::Pull(q) if matches!(q.joins.as_slice(), [(z, Some(_))] if *z == s.name())), "rejoined from where it stood");
    assert!(knows(&p.b, src, s, y));
    // nothing kept: it goes
    p.b.leave_as(p.now, s, Leaving::Forgot);
    assert!(!knows(&p.b, src, s, x) && !knows(&p.b, src, s, y), "closed keeping nothing");
    p.b.join_on(p.now, C, s);
    p.run();
    assert!(knows(&p.b, src, s, x), "listed again");
    // a kept stop goes with its connection, at the next tick
    p.b.leave_as(p.now, s, Leaving::Kept);
    p.b.streams.closed(C);
    assert!(knows(&p.b, src, s, x));
    p.b.with(p.now, |st, ctx| st.tick(ctx)).unwrap();
    assert!(!knows(&p.b, src, s, x), "gone with the connection");
}

// spec/sync-opens.md §6 (Positions: a restart included): a stop kept when the node went
// down (no connection end handled) goes at its start, with what the source showed and the class
// it was listed under (row `o`).
#[test]
fn a_start_forgets_a_stop_a_crash_left() {
    let (mut p, s, x) = Pair::read_one();
    let src = p.b.src();
    let Source::Record(rid) = src else { panic!("a record source") };
    let listed = |side: &Side| side.store.with_read(|t| t.record_get_row(&rid, b'o', &s, b"")).unwrap().is_some();
    p.b.leave_as(p.now, s, Leaving::Kept);
    assert!(knows(&p.b, src, s, x));
    assert!(listed(&p.b));
    p.b.restart_all(7);
    assert!(!knows(&p.b, src, s, x), "forgotten at the start");
    assert!(!listed(&p.b), "its listed class too");
}

// spec/sync-opens.md §3 (A record keeps),
// spec/sync-judgement.md §4 (Deletes: judged from `known` alone, connected or not): whether a
// source keeps S in a blind store, as it last joined S, lasts with what its stream showed: past its leaving
// and a restart, moved by a join in the other class, gone with what it showed.
#[test]
fn the_class_a_source_joined_lasts_with_what_it_showed() {
    let s = sid(1);
    let mut p = Pair::sharing(&[s]);
    let src = p.b.src();
    let join = |side: &mut Side, now: u64, class: SourceClass| {
        side.open.members.entry(C).or_default().insert(s, Member { class, own: SourceClass::Reader, by: Some(Credential::SyncProof([0; 32])), outdated: None, via: Default::default() });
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
    p.b.leave_as(p.now, s, Leaving::Forgot);
    assert!(!p.b.streams.known().kept(src, &s), "gone with what it showed");
}

/// S's classes at both sides move to `class` (b's own at a, a's of b), as opens moves them: S leaves
/// and joins again, its place kept (spec/sync-opens.md §4 Source). Whether b joined it from the
/// start.
fn reclass(p: &mut Pair, s: Unit, class: SourceClass) -> bool {
    p.b.leave(p.now, s);
    p.a.leave(p.now, s);
    let pulls = p.sent_by_b(41).len();
    p.a.join_as(p.now, C, s, Member { class, ..member() });
    p.b.join_as(p.now, C, s, Member { own: class, ..member() });
    p.run();
    p.sent_by_b(41).iter().skip(pulls).any(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(s.name(), None)]))
}

// spec/sync-opens.md §6 (Incarnations, Of the class: a class declared at one source rising from
// the stub class ends the listing there): b reads S, but a names it a stub there, so a serves it
// S's role entries alone. With b's class there a stub again, S joins from where it stood; risen to
// reader, from the start, and b takes what the stub listing left out. Fails with the position read
// as a stub kept at the rise, or ended at the join as a stub.
#[test]
fn a_position_listed_as_a_stub_ends_at_a_rise_to_reader() {
    let mut p = Pair::new();
    let s = sid(1);
    let x = p.a.log(s, 200);
    p.a.hold(s, Holding::Read);
    p.b.hold(s, Holding::Read);
    p.a.join_as(p.now, C, s, Member { class: SourceClass::Stub, ..member() });
    p.b.join_as(p.now, C, s, Member { own: SourceClass::Stub, ..member() });
    p.run();
    assert!(p.b.table.opened.is_empty(), "served as a stub");
    assert!(!reclass(&mut p, s, SourceClass::Stub), "a stub again: from where it stood");
    assert!(reclass(&mut p, s, SourceClass::Reader), "risen: from the start");
    assert_eq!(p.b.table.opened, [x], "took what the stub listing left out");
}

// spec/sync-opens.md §6 (Incarnations, Of the class): b reads S, served as a stub at a, and pulls
// S anew there (`pull_anew`, its copy judged again): that listing too is read as a stub, so a rise
// to reader lists S from the start. Fails with a pull anew listing under another class than the
// one S has at the source pulling it.
#[test]
fn a_pull_anew_as_a_stub_is_listed_as_one() {
    let mut p = Pair::new();
    let s = sid(1);
    let x = p.a.log(s, 200);
    p.a.hold(s, Holding::Read);
    p.b.hold(s, Holding::Read);
    p.a.join_as(p.now, C, s, Member { class: SourceClass::Stub, ..member() });
    p.b.join_as(p.now, C, s, Member { own: SourceClass::Stub, ..member() });
    p.run();
    p.b.store.set_unheld(&s, true).unwrap();
    p.run();
    let pulls = p.sent_by_b(41).len();
    p.b.store.set_unheld(&s, false).unwrap();
    p.run();
    assert!(p.sent_by_b(41).iter().skip(pulls).any(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(s.name(), None)])), "pulled anew");
    assert!(p.b.table.opened.is_empty(), "served as a stub");
    assert!(reclass(&mut p, s, SourceClass::Reader), "risen: from the start");
    assert_eq!(p.b.table.opened, [x]);
}

// spec/sync-opens.md §6 (Incarnations, Of the class): b's class of S at a falls from reader to a
// stub: its listing goes on (a stub is served less), and what a logs meanwhile is not served it;
// once the class rises again b lists S from the start and takes it. Fails with the place kept as
// read by a reader across the fall (no listing at the rise), or listed again at the fall.
#[test]
fn a_class_falling_to_a_stub_and_rising_again_lists_at_the_rise() {
    let mut p = Pair::new();
    let s = sid(1);
    p.shared_read(s);
    p.run();
    assert!(!reclass(&mut p, s, SourceClass::Stub), "not listed again at the fall");
    let x = p.a.log(s, 200);
    p.run();
    assert!(p.b.table.opened.is_empty(), "served as a stub");
    assert!(reclass(&mut p, s, SourceClass::Reader), "listed from the start at the rise");
    assert_eq!(p.b.table.opened, [x]);
}

// spec/sync-opens.md §6 (Positions), spec/sync-judgement.md §6 (Stops): S that left keeping where
// it stood is pulled anew (kept again after its copy dropped) before it is shared again: the
// rejoin is from the start.
#[test]
fn a_pull_anew_while_away_rejoins_from_the_start() {
    let (mut p, k) = Pair::kept();
    let x = k.stamped(&mut p.a, 3000, true);
    p.join(k.id);
    p.run();
    p.b.leave_as(p.now, k.id, Leaving::Kept);
    p.b.store.set_unheld(&k.id, true).unwrap();
    p.run();
    p.b.store.set_unheld(&k.id, false).unwrap();
    p.run();
    let pulls = p.sent_by_b(41).len();
    p.b.join_on(p.now, C, k.id);
    p.run();
    assert!(p.sent_by_b(41).iter().skip(pulls).any(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(k.id.name(), None)])), "rejoined from the start");
    assert!(p.b.store.entry(&k.id, &x).unwrap().is_some(), "what it dropped held again");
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
    p.b.leave_as(p.now, s, Leaving::Forgot);
    p.run();
    p.a.store.drop_entry(&s, &y, Vec::new()).unwrap();
    p.b.join_on(p.now, C, s);
    p.run();
    p.release();
    p.run();
    assert!(p.b.streams.caught_up(C, &t), "the reply in hand applied");
    assert!(p.b.table.opened.contains(&w), "w, listed again, fetched");
}

// spec/sync-streams.md §4 (Fill order, §5 First sync: order 0 goes before anything else is asked;
// a node holding a keyset without history fetches no body it can never open).
#[test]
fn order_zero_first_never_not_fetched() {
    let mut p = Pair::new();
    let s = sid(1);
    let (z, h, n, u) = (p.a.log(s, 40_001), p.a.log(s, 40_002), p.a.log(s, 40_003), p.a.log(s, 40_004));
    p.b.table.rank = BTreeMap::from([(z, Rank::Order(0)), (h, Rank::Order(5)), (n, Rank::Never), (u, Rank::Unopened)]);
    p.shared_read(s);
    p.run();
    let fetches: Vec<Vec<BlobId>> = p.sent_by_b(19).into_iter().map(|m| if let Msg::Fetch { ids, .. } = m { ids.iter().flat_map(|(_, bs)| bs.clone()).collect() } else { vec![] }).collect();
    assert_eq!(fetches.first().unwrap(), &vec![z], "order 0 alone first");
    assert!(fetches.iter().flatten().all(|b| *b != n), "never opens: never fetched");
    let order: Vec<BlobId> = fetches.into_iter().flatten().collect();
    // an unstamped entry is deposited: one that does not open goes before the highest order
    assert_eq!(order, [z, u, h]);
    assert!(p.b.streams.caught_up(C, &s), "the body never fetched holds nothing up");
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
    p.b.store.log(&s, Entry { own: false, ..e }, bytes, false).unwrap();
    p.shared_read(s);
    p.run();
    let fetched: Vec<BlobId> = p.sent_by_b(19).into_iter().flat_map(|m| if let Msg::Fetch { ids, .. } = m { ids.iter().flat_map(|(_, bs)| bs.clone()).collect::<Vec<_>>() } else { vec![] }).collect();
    assert_eq!(fetched, [y]);
    assert!(p.b.streams.caught_up(C, &s));
}

// spec/sync-streams.md §4 (Bodies: nor a record or list blob it counts), spec/sync-judgement.md
// §4 (`known`: what a source shows of one it counts is kept): b counts x (a record blob it opened
// and dropped, losing to another, spec/sync-judgement.md §2 Logging certificates), so a listing of x and y fetches y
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
    p.b.store.log(&other, Entry { own: true, wrap: [9; WRAP_LEN], ..e }, bytes, false).unwrap();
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
            p.b.with(now, |st, ctx| st.ask_in(ctx, C, s, Ask::Body(*c)));
        }
        p.b.with(now, |st, ctx| st.ask_in(ctx, C, s, Ask::Body(lacking)));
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
        let x = k.stamped(&mut p.a, 3000, true);
        let y = k.stamped(&mut p.a, 3001, true);
        p.b.store.set_caps(&caps(&[("bytes", 4000)]));
        p.join(k.id);
        p.run();
        assert!(p.a.streams.known().full(C, &k.id), "b told it is full");
        let fulls = |p: &Pair| p.sent_by_b(43).iter().filter(|m| matches!(m, Msg::Stream(st) if st.events.iter().any(|(_, e)| *e == Event::Full(true)))).count();
        assert_eq!(fulls(&p), 1);
        let taken = [x, y].iter().filter(|b| p.b.store.entry(&k.id, b).unwrap().is_some()).count();
        assert_eq!(taken, 1);
        if restart {
            p.b.restart_all(7);
            p.b.store.set_caps(&caps(&[("bytes", 4000)]));
            p.a.streams.closed(C);
            assert!(!p.a.streams.known().full(C, &k.id), "full lasts with its connection");
            p.join(k.id);
            p.run();
            assert!(p.a.streams.known().full(C, &k.id), "told again on the new connection");
            assert_eq!(fulls(&p), 2);
        }
        // room grows: b drops what it took
        let held = if p.b.store.entry(&k.id, &x).unwrap().is_some() { x } else { y };
        p.b.store.drop_entry(&k.id, &held, Vec::new()).unwrap();
        p.run();
        assert!(!p.a.streams.known().full(C, &k.id));
        assert!(matches!(p.sent_by_b(41).last().unwrap(), Msg::Pull(q) if q.joins == vec![(k.id.name(), None)]), "pulled again from the start");
        let refused = if held == x { y } else { x };
        assert!(p.b.store.entry(&k.id, &refused).unwrap().is_some(), "what it refused for room taken once room grew (restart: {restart})");
        // what status waits on (spec/sync-status.md §1): b not full, caught up both ways
        assert!(p.a.streams.caught_up(C, &k.id) && !p.b.store.waits_room(&k.id));
    }
}

// spec/sync-streams.md §4 (Full: a node stops being full for S when S stops being kept in a blind store
// there): S shredded while told full says `full` false on each connection still sharing it (here
// kept again at once, never leaving the connection), so no peer keeps it full.
#[test]
fn a_shredded_full_s_untells_full() {
    let (mut p, k) = Pair::kept();
    k.stamped(&mut p.a, 3000, true);
    k.stamped(&mut p.a, 3001, true);
    p.b.store.set_caps(&caps(&[("bytes", 4000)]));
    p.join(k.id);
    p.run();
    assert!(p.a.streams.known().full(C, &k.id));
    p.b.store.shred(&k.id).unwrap();
    p.b.store.set_caps(&caps(&[("bytes", 1_000_000)]));
    p.b.store.serve(k.root());
    p.run();
    assert!(!p.b.store.waits_room(&k.id));
    assert!(!p.a.streams.known().full(C, &k.id), "full false told after the shred");
}

// spec/sync-streams.md §4 (Full: until a cap that refused has room for the least entry it
// refused): steps with nothing moving judge no room; a cap rise too small for the entry refused
// keeps S full and pulls nothing; one with room for it ends the wait and pulls S anew once.
#[test]
fn full_ends_only_with_room_for_what_it_refused() {
    let (mut p, k) = Pair::kept();
    let x = k.stamped(&mut p.a, 3000, true);
    let y = k.stamped(&mut p.a, 3001, true);
    let caps = |n: u64| caps(&[("bytes", n)]);
    p.b.store.set_caps(&caps(4000));
    p.join(k.id);
    p.run();
    assert!(p.a.streams.known().full(C, &k.id));
    let judged = || osis_base::costs::take().into_iter().filter(|(n, ..)| *n == "store: room judged").map(|(.., c)| c).sum::<u64>();
    let anew = |p: &Pair| p.sent_by_b(41).iter().filter(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(k.id.name(), None)])).count();
    let pulls = anew(&p);
    judged();
    for _ in 0..10 {
        p.b.with(p.now, |s, c| s.tick(c)).unwrap();
    }
    assert_eq!(judged(), 0, "nothing moved: no room judged");
    p.b.store.set_caps(&caps(4100));
    p.run();
    assert_eq!(judged(), 1, "the cap moved: judged once");
    assert!(p.a.streams.known().full(C, &k.id) && p.b.store.waits_room(&k.id), "too little room for what it refused");
    assert_eq!(anew(&p), pulls, "nothing pulled");
    p.b.store.set_caps(&caps(10_000));
    p.run();
    assert!(!p.a.streams.known().full(C, &k.id));
    assert_eq!(anew(&p), pulls + 1, "pulled anew once");
    assert!([x, y].iter().all(|b| p.b.store.entry(&k.id, b).unwrap().is_some()));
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
        let x = k.stamped(&mut p.a, 3000, true);
        let y = k.stamped(&mut p.a, if oversized { 5000 } else { 3001 }, true);
        p.b.store.set_caps(&caps(&[("bytes", 4500)]));
        p.join(k.id);
        p.run();
        assert!(p.a.streams.known().full(C, &k.id) && p.b.store.waits_room(&k.id));
        let held = if p.b.store.entry(&k.id, &x).unwrap().is_some() { x } else { y };
        let refused = if held == x { y } else { x };
        assert!(!oversized || refused == y, "the oversized one refused");
        let fulls = |p: &Pair| p.sent_by_b(43).iter().filter(|m| matches!(m, Msg::Stream(st) if st.events.iter().any(|(_, e)| *e == Event::Full(true)))).count();
        let anew = |p: &Pair| p.sent_by_b(41).iter().filter(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(k.id.name(), None)])).count();
        let (told, pulls) = (fulls(&p), anew(&p));
        // a third entry, taken and then deleted at a: no room grows, nothing refused left
        let z = k.stamped(&mut p.a, 100, true);
        p.run();
        assert!(p.b.store.entry(&k.id, &z).unwrap().is_some());
        p.a.store.drop_entry(&k.id, &z, Vec::new()).unwrap();
        p.run();
        assert!(p.a.streams.known().full(C, &k.id) && p.b.store.waits_room(&k.id), "a deletion of what it holds ends nothing");
        assert_eq!(anew(&p), pulls);
        p.a.store.drop_entry(&k.id, &refused, Vec::new()).unwrap();
        p.run();
        assert!(!p.a.streams.known().full(C, &k.id) && !p.b.store.waits_room(&k.id), "what it refused left (oversized: {oversized})");
        assert_eq!(anew(&p), pulls + 1, "pulled anew once");
        assert_eq!(fulls(&p), told, "nothing refused again");
        assert!(p.b.store.entry(&k.id, &held).unwrap().is_some());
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
        let x = k.stamped(&mut p.a, 3000, true);
        let y = k.stamped(&mut p.a, 3001, true);
        p.b.store.set_caps(&caps(&[("bytes", 4000)]));
        p.join(k.id);
        p.run();
        assert!(p.b.store.waits_room(&k.id));
        let refused = if p.b.store.entry(&k.id, &x).unwrap().is_some() { y } else { x };
        p.a.streams.closed(C);
        p.b.streams.closed(C);
        if deleted {
            p.a.store.drop_entry(&k.id, &refused, Vec::new()).unwrap();
        }
        p.join(k.id);
        p.run();
        assert_eq!(p.b.store.waits_room(&k.id), !deleted, "full only while what it refused is there (deleted: {deleted})");
        assert_eq!(p.a.streams.known().full(C, &k.id), !deleted);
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
        k.stamped(&mut p.a, 3000, true);
        k.stamped(&mut p.a, 3001, true);
        p.b.store.set_caps(&caps(&[("bytes", 4000)]));
        for (c, r) in [(D, 0xd), (E, 0xe)] {
            let (rb, ra) = (p.b.new_record(r), p.a.new_record(r + 0x10));
            p.b.open.records.insert(c, rb);
            p.a.open.records.insert(c, ra);
        }
        for c in [C, D, E] {
            p.a.join_on(p.now, c, k.id);
            p.b.join_on(p.now, c, k.id);
        }
        // per connection: b's pulls of S from the start and its fetches; a's last cursor on C
        let (pulls, fetches, cursor) = (RefCell::new(BTreeMap::<ConnId, usize>::new()), RefCell::new(BTreeMap::<ConnId, usize>::new()), RefCell::new(None));
        let mut count = |ab: bool, conn: ConnId, m: &Msg| {
            match m {
                Msg::Pull(q) if !ab && q.joins == vec![(k.id.name(), None)] => *pulls.borrow_mut().entry(conn).or_default() += 1,
                Msg::Fetch { .. } if !ab => *fetches.borrow_mut().entry(conn).or_default() += 1,
                Msg::PullReply(r) if ab && conn == C && r.cursor.is_some() => *cursor.borrow_mut() = r.cursor.clone(),
                Msg::Stream(st) if ab && conn == C && st.cursor.is_some() => *cursor.borrow_mut() = st.cursor.clone(),
                _ => {}
            }
            false
        };
        p.run_on(&[C, D, E], &mut count);
        assert!(p.b.store.waits_room(&k.id));
        assert_eq!(p.b.store.room_marks(&k.id).unwrap().len(), 3, "marked at every source");
        let (pulls0, fetches0) = (pulls.borrow().clone(), fetches.borrow().clone());
        for i in 0..n {
            let st = osis_proto::Stream { events: vec![(k.id.name(), Event::Deleted(BlobId([i as u8; 32])))], cursor: cursor.borrow().clone(), report: false, seq: 0 };
            p.b.with(p.now, |t, c| t.message(c, C, Incoming::Push(Msg::Stream(Box::new(st)))));
            p.run_on(&[C, D, E], &mut count);
            assert!(p.b.store.waits_room(&k.id), "full throughout");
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
    let x = k.stamped(&mut p.a, 3000, true);
    let y = k.stamped(&mut p.a, 3001, true);
    p.b.store.set_caps(&caps(&[("bytes", 4000)]));
    // two sources: bodies are fetched, not inline
    let (rb, ra) = (p.b.new_record(0xd), p.a.new_record(0x1d));
    p.b.open.records.insert(D, rb);
    p.a.open.records.insert(D, ra);
    for c in [C, D] {
        p.a.join_on(p.now, c, k.id);
        p.b.join_on(p.now, c, k.id);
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
    assert!(p.b.store.waits_room(&k.id));
    let refused = if p.b.store.entry(&k.id, &x).unwrap().is_some() { y } else { x };
    // a message in hand on C: the refused entry inline (refused again, settled) and one a lacks,
    // whose fetch's answer is held back
    let e = p.a.store.entry(&k.id, &refused).unwrap().unwrap();
    let bytes = p.a.store.kept_bytes(&refused).unwrap().unwrap();
    let lacked = BlobId([0x99; 32]);
    let events = vec![(k.id.name(), Event::Added { blob_id: refused, blob: Some(bytes), wrap: e.wrap, stamp: e.stamp }), (k.id.name(), Event::Added { blob_id: lacked, blob: None, wrap: e.wrap, stamp: e.stamp })];
    let st = osis_proto::Stream { events, cursor: cursor.borrow().clone(), report: false, seq: 0 };
    p.b.with(p.now, |t, c| t.message(c, C, Incoming::Push(Msg::Stream(Box::new(st)))));
    // room grows: S is pulled from the start at C (D silent), its listing names the refused entry
    p.b.store.set_caps(&caps(&[("bytes", 8000)]));
    let hold = |ab: bool, conn: ConnId, m: &Msg| conn == D || (ab && matches!(m, Msg::FetchReply { items, .. } if !items.iter().any(|f| f.blob_id == refused && f.entry.is_some())));
    p.run_on(&[C, D], hold);
    assert!(p.b.store.entry(&k.id, &refused).unwrap().is_some(), "fetched by the listing, taken");
    assert!(!p.b.store.waits_room(&k.id));
}

// spec/sync-streams.md §4 (Full: the room of the cap that refused): a node refusing an entry by
// the store's total is full for S until the total's room grows (here the cap rises; S's own usage
// never moves), across a restart.
#[test]
fn a_total_cap_refusal_ends_when_the_total_grows() {
    let (mut p, k) = Pair::kept();
    let total = |n: u64| caps(&[("total_bytes", n)]);
    p.b.store.set_caps(&total(3000));
    let x = k.stamped(&mut p.a, 3001, true);
    p.join(k.id);
    p.run();
    assert!(p.b.store.entry(&k.id, &x).unwrap().is_none(), "refused by the total");
    assert!(p.a.streams.known().full(C, &k.id));
    p.b.restart_all(7);
    p.b.store.set_caps(&total(3000));
    p.a.streams.closed(C);
    p.join(k.id);
    p.run();
    assert!(p.a.streams.known().full(C, &k.id), "still full after the restart");
    p.b.store.set_caps(&total(10_000));
    p.run();
    assert!(p.b.store.entry(&k.id, &x).unwrap().is_some(), "taken once the total's room grew");
    assert!(!p.a.streams.known().full(C, &k.id));
}

// spec/sync-judgement.md §6 (Stops: a restart between the drop and its regain changes nothing):
// a head move while S's copy is dropped pulls nothing and keeps the drop's mark, so after a
// restart S is still to be judged again, and judged back within its keys it is fetched anew.
#[test]
fn a_head_move_while_dropped_keeps_the_fetch_anew() {
    let (mut p, k) = Pair::kept();
    let x = k.stamped(&mut p.a, 3000, true);
    p.join(k.id);
    p.run();
    p.b.store.set_unheld(&k.id, true).unwrap();
    // a step under the same write key: x verifies under it
    let one = k.child(1, 10);
    p.b.store.serve(&one);
    p.run();
    assert!(p.b.store.entry(&k.id, &x).unwrap().is_none(), "dropped");
    p.b.restart_all(7);
    assert!(p.b.store.unheld(&k.id), "still to be judged again after the restart");
    p.a.streams.closed(C);
    p.join(k.id);
    p.b.store.set_unheld(&k.id, false).unwrap();
    p.run();
    assert!(p.b.store.entry(&k.id, &x).unwrap().is_some(), "fetched anew");
}

// spec/sync-judgement.md §6 (Stops: a box of its head's sync secret keeps S again, and it fetches
// S anew): a node keeping S in a blind store takes S, its head moves past its keys (its copy dropped), then
// back within them: it pulls S again from the start and holds what it dropped. Moving past its
// keys alone pulls nothing.
#[test]
fn kept_again_fetches_anew() {
    let (mut p, k) = Pair::kept();
    let x = k.stamped(&mut p.a, 3000, true);
    p.join(k.id);
    p.run();
    assert!(p.b.store.entry(&k.id, &x).unwrap().is_some());
    let pulls = p.sent_by_b(41).len();
    p.b.store.set_unheld(&k.id, true).unwrap();
    p.run();
    assert!(p.b.store.entry(&k.id, &x).unwrap().is_none(), "its copy dropped");
    assert!(!p.sent_by_b(41).iter().skip(pulls).any(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(k.id.name(), None)])), "nothing pulled while past its keys");
    p.b.store.set_unheld(&k.id, false).unwrap();
    p.run();
    assert!(p.sent_by_b(41).iter().skip(pulls).any(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(k.id.name(), None)])), "pulled again from the start");
    assert!(p.b.store.entry(&k.id, &x).unwrap().is_some(), "what it dropped held again");
}

// spec/sync-judgement.md §6 (Read and unread move: a node raised to read pulls S anew), a
// restart between the raise and the pull changing nothing: the raise is marked durably, so the
// restarted node (its modules alone, or its store too) pulls S from the start at its reconnect
// rather than from its stored place, and once it has, a further restart pulls from the stored
// place again.
#[test]
fn a_raise_to_read_fetches_anew_after_a_restart() {
    let (mut p, k) = Pair::kept();
    k.stamped(&mut p.a, 3000, true);
    p.join(k.id);
    p.run();
    let reconnect = |p: &mut Pair, seed: u64| {
        if seed == 0 {
            p.b.streams = Streams::new(p.b.store.clone());
        } else {
            p.b.restart_all(seed);
        }
        p.a.streams.closed(C);
        p.join(k.id);
        let pulls = p.sent_by_b(41).len();
        p.run();
        p.sent_by_b(41).iter().skip(pulls).any(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(k.id.name(), None)]))
    };
    assert!(!reconnect(&mut p, 7), "kept in a blind store: pulled from its stored place");
    p.b.hold(k.id, Holding::Read);
    assert!(reconnect(&mut p, 8), "raised, restarted before the pull: pulled from the start");
    assert!(!reconnect(&mut p, 9), "pulled anew once: from its stored place again");
    p.b.hold(k.id, Holding::Unread);
    p.b.hold(k.id, Holding::Read);
    assert!(reconnect(&mut p, 0), "raised, its modules restarted before the pull: from the start");
    assert!(!reconnect(&mut p, 10), "from its stored place again");
}

// spec/sync-streams.md §4 (Refused): an entry refused for anything but room is told with its code;
// the peer keeps the refusal, and counts code 6 as deleted there.
#[test]
fn refusals_told_and_kept() {
    let (mut p, k) = Pair::kept();
    let bad = k.stamped(&mut p.a, 500, false);
    let good = k.stamped(&mut p.a, 501, true);
    p.b.store.drop_entry(&k.id, &good, Vec::new()).unwrap();
    p.join(k.id);
    p.run();
    let src = p.a.src();
    assert_eq!(p.a.streams.known().refusal(src, &k.id, &bad), Some(Code::REFUSED));
    assert!(p.sent_by_b(43).iter().any(|m| matches!(m, Msg::Stream(st) if st.cursor.is_none() && st.events.contains(&(k.id.name(), Event::Refused(good, Code::TOMBSTONED))))));
    assert!(!p.a.streams.known().knows(src, &k.id, &good), "6 counts as deleted there");
}

// spec/sync-streams.md §4 (Refused: the refusal stands until the entry is offered again, the
// refusing node's stream shows it present, or the head it names moves), a refusing node being
// the peer's only source: each ground going ends the refusal, and the peer is then caught up
// with it (status waits on it again: spec/sync-status.md §1).
#[test]
fn a_refusal_ends_with_its_ground() {
    let refused = |p: &Pair, k: &Sid| p.a.streams.known().refusing(p.a.src(), &k.id);
    // the head b's stream names moves (b's own pull anew held back: it would refuse again)
    let (mut p, k) = Pair::kept();
    k.stamped(&mut p.a, 500, false);
    p.join(k.id);
    p.run();
    assert!(refused(&p, &k), "refused under its head");
    let one = k.child(1, 0xf0);
    p.b.store.serve(&one);
    p.run_with(|ab, m| !ab && m.kind() == 41);
    assert!(!refused(&p, &k), "b's head moved");
    assert!(p.a.streams.caught_up(C, &k.id));
    // the entry offered again: it leaves the peer (its deletion served)
    let mut p = Pair::new();
    k.keep(&mut p.a);
    k.keep(&mut p.b);
    let x = k.stamped(&mut p.a, 500, false);
    p.join(k.id);
    p.run();
    assert!(refused(&p, &k));
    p.a.store.drop_entry(&k.id, &x, Vec::new()).unwrap();
    p.run();
    assert!(!refused(&p, &k), "offered again: its deletion");
    assert!(p.a.streams.caught_up(C, &k.id));
    // b's stream shows it present (a refusal arriving after b took it)
    let mut p = Pair::new();
    k.keep(&mut p.a);
    k.keep(&mut p.b);
    let y = k.stamped(&mut p.a, 501, true);
    p.join(k.id);
    p.run();
    let st = osis_proto::Stream { events: vec![(k.id.name(), Event::Refused(y, Code::REFUSED))], cursor: None, report: false, seq: 0 };
    p.a.with(p.now, |t, c| t.message(c, C, Incoming::Push(Msg::Stream(Box::new(st)))));
    assert!(refused(&p, &k));
    p.a.leave_as(p.now, k.id, Leaving::Forgot);
    p.a.join_on(p.now, C, k.id);
    p.run();
    assert!(!refused(&p, &k), "b's stream shows it present");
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
            let w = [3u8; WRAP_LEN];
            let stamp = osis_blob::sign_stamp(&role_key(RoleKey::Write, &k.write), &k.id.name(), &b, &w, false);
            let e = Entry { blob: b, wrap: w, stamp: Some(stamp), deposited: false, own: false, role: false, class, expires: Some(Time(exp)) };
            assert_eq!(p.a.store.take_stamped(&k.id, &e, bytes, &[]).unwrap(), Code::OK);
            p.b.store.settle_at(Time(exp)).unwrap();
            p.join(k.id);
            p.run();
            assert_eq!(p.a.streams.known().refusal(p.a.src(), &k.id, &b), Some(Code::EXPIRED), "{class:?}");
            if restart {
                p.a.restart_all(7);
                p.b.streams.closed(C);
            }
            if !restart || class == Class::Durable {
                p.a.store.settle_at(Time(exp)).unwrap();
            }
            assert!(p.a.store.entry(&k.id, &b).unwrap().is_none(), "gone from a");
            if restart {
                p.join(k.id);
            }
            p.run();
            assert!(!p.a.streams.known().refusing(p.a.src(), &k.id), "the entry left a ({class:?}, restart: {restart})");
            assert!(p.a.streams.caught_up(C, &k.id));
        }
    }
}

// spec/sync-streams.md §4 (Refused), spec/sync-judgement.md §4 (What a source holds: a row's want
// judged again as its inputs move): a node keeping S in a blind store refuses an entry stamped under no key
// of its head, keeping its row; once its head moves the row's want turns take and the entry is
// fetched, with no pull from the start. A restart between the head move and the fetch changes
// nothing (the row is durable).
#[test]
fn a_moved_head_shows_a_refused_entry_again() {
    let (mut p, k) = Pair::kept();
    let x = k.stamped(&mut p.a, 500, false);
    p.join(k.id);
    p.run();
    let held = |p: &Pair, b: &BlobId| p.b.store.entry(&k.id, b).unwrap().is_some();
    let anew = |p: &Pair, from: usize| p.sent_by_b(41).iter().skip(from).filter(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(k.id.name(), None)])).count();
    assert!(!held(&p, &x), "refused under its head");
    assert_eq!(p.a.streams.known().refusal(p.a.src(), &k.id, &x), Some(Code::REFUSED));
    let pulls = p.sent_by_b(41).len();
    let one = k.child(1, 0xee);
    p.b.store.serve(&one);
    p.run();
    assert!(held(&p, &x), "taken once its head moved");
    assert_eq!(anew(&p, pulls), 0, "fetched by its row's want, not pulled again from the start");
    // refused under the new head, then a head move and a restart before the pull
    let y = k.stamped_by(&mut p.a, 501, Secret32::from_bytes([0xf0; 32]));
    p.run();
    assert!(!held(&p, &y));
    let two = k.child(2, 0xf0);
    p.b.store.serve(&two);
    p.b.restart_all(7);
    p.a.streams.closed(C);
    p.join(k.id);
    p.run();
    assert!(held(&p, &y), "taken after the restart");
    let pulls = p.sent_by_b(41).len();
    let three = k.child(3, 0xf1);
    p.b.store.serve(&three);
    p.run();
    assert_eq!(anew(&p, pulls), 0, "a head move pulls nothing from the start");
}

// spec/sync-judgement.md §4 (Rows, Wants): a node keeping S in a blind store judges no body, so
// its engine knowing a refused entry's blob (a role entry it took under S's thing unit) leaves
// the row's want to S's head: the entry is taken once the head moves (world seed 948405899507:
// the store learned the blob as a stub before its head moved, wanted nothing and never kept
// the entry). `known_late`: the blob comes to be known after the row is announced (the want
// judged again), else before it is shown (the row written announced).
fn a_known_blob_refused_in_a_blind_store(known_late: bool) {
    let (mut p, k) = Pair::kept();
    let x = k.stamped(&mut p.a, 500, false);
    if !known_late {
        p.b.table.taken.insert(x);
    }
    p.join(k.id);
    p.run();
    let held = |p: &Pair| p.b.store.entry(&k.id, &x).unwrap().is_some();
    assert!(!held(&p), "refused under its head");
    p.b.table.taken.insert(x);
    p.b.store.serve(&k.child(1, 0xee));
    p.run();
    assert!(held(&p), "taken once its head moved (known late: {known_late})");
}

#[test]
fn a_blob_known_after_its_row_leaves_a_blind_stores_want_to_its_head() {
    a_known_blob_refused_in_a_blind_store(true);
}

#[test]
fn a_blob_known_before_it_is_shown_leaves_a_blind_stores_row_announced() {
    a_known_blob_refused_in_a_blind_store(false);
}

// spec/sync-judgement.md §4 (Wants): a node keeping S in a blind store takes a stamped entry only
// under its head, its bytes held already (under another unit) or not: refused under its head, the
// entry is taken once the head moves (world seed 525033211391: the bytes held, the want took
// at once, was refused, and was never judged again, so the writer's wait never ended).
#[test]
fn a_refused_entry_whose_bytes_a_blind_store_holds_is_taken_once_its_head_moves() {
    let (mut p, k) = Pair::kept();
    let x = k.stamped(&mut p.a, 500, false);
    let other = sid(1);
    p.b.hold(other, Holding::Read);
    assert_eq!(p.b.log(other, 500), x, "b holds its bytes under another unit");
    p.join(k.id);
    p.run();
    let held = |p: &Pair| p.b.store.entry(&k.id, &x).unwrap().is_some();
    assert!(!held(&p), "refused under its head");
    p.b.store.serve(&k.child(1, 0xee));
    p.run();
    assert!(held(&p), "taken once its head moved");
}

// spec/sync-store.md §6 (Role entries: a node keeping S in a blind store takes a role entry it
// opens on its own signature, stamped or not): a stamped role entry the store opens, its stamp
// under a key its head lacks and too large to inline, is fetched and kept. Fails if the want
// reads the stamp alone (it wants nothing, though the take would keep it).
#[test]
fn a_blind_store_fetches_a_role_entry_it_opens_whatever_its_stamp() {
    let (mut p, k) = Pair::kept();
    let x = k.stamped(&mut p.a, INLINE_LIMIT as usize + 1, false);
    p.b.table.role_opens.insert(x);
    p.join(k.id);
    p.run();
    assert!(p.b.store.entry(&k.id, &x).unwrap().is_some_and(|e| e.role), "kept as a role entry");
}

// spec/sync-streams.md §4 (Refused), §3 (Durability): n peers each told a code 1 refusal, none
// connected now and their records out of memory: a head move pulls S anew at each from its
// record's rows and holds no place in memory after (a place lasts while its record is in memory),
// at n and 10n.
fn places_after_head_moves(n: u8) -> usize {
    let (mut p, k) = Pair::kept();
    k.stamped(&mut p.a, 500, false);
    for i in 0..n {
        let rec = p.b.new_record(100 + i);
        p.b.open.record = Some(rec);
        p.join(k.id);
        p.run();
        p.a.streams.closed(C);
        p.b.streams.closed(C);
        p.b.streams.record_left(rec);
    }
    assert_eq!(p.b.streams.places(), 0);
    for h in 1..4u64 {
        p.b.store.serve(&k.child(h, 0xe0 + h as u8));
        p.run();
    }
    p.b.streams.places()
}

#[test]
fn a_head_move_holds_no_place_of_an_unconnected_peer() {
    assert_eq!(places_after_head_moves(3), 0);
    assert_eq!(places_after_head_moves(30), 0);
}

// spec/sync-streams.md §4 (Refused): only a code 1 refusal turns on the refusing node's head: a
// tombstone refusal (6) told, its head moving pulls nothing from the start.
#[test]
fn a_moved_head_pulls_nothing_anew_over_a_tombstone_refusal() {
    let (mut p, k) = Pair::kept();
    let gone = k.stamped(&mut p.a, 501, true);
    p.b.store.drop_entry(&k.id, &gone, Vec::new()).unwrap();
    p.join(k.id);
    p.run();
    assert!(p.sent_by_b(43).iter().any(|m| matches!(m, Msg::Stream(st) if st.events.contains(&(k.id.name(), Event::Refused(gone, Code::TOMBSTONED))))));
    let pulls = p.sent_by_b(41).len();
    let one = k.child(1, 0xee);
    p.b.store.serve(&one);
    p.run();
    let anew = p.sent_by_b(41).iter().skip(pulls).filter(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(k.id.name(), None)])).count();
    assert_eq!(anew, 0, "a tombstone refusal is no reason to pull S again");
}

// spec/sync-streams.md §4 (Refused), spec/sync-judgement.md §4: an entry shown again is taken
// unjudged only as held (its wrap and stamp); the same stamp under another wrap is judged and
// refused, and the held entry stays as it was.
#[test]
fn a_held_stamp_under_another_wrap_is_judged() {
    let mut p = Pair::new();
    let k = Sid::kept(10);
    k.keep(&mut p.b);
    let b = k.stamped(&mut p.b, 502, true);
    let held = p.b.store.entry(&k.id, &b).unwrap().unwrap();
    let (_, bytes) = blob(502, Class::Durable);
    let same = Entry { blob: b, wrap: held.wrap, stamp: held.stamp, deposited: false, own: false, role: false, class: Class::Durable, expires: None };
    assert_eq!(p.b.store.take_stamped(&k.id, &same, bytes.clone(), &[]).unwrap(), Code::OK, "as held: taken");
    let other = Entry { wrap: [4u8; WRAP_LEN], ..same };
    assert_eq!(p.b.store.take_stamped(&k.id, &other, bytes, &[]).unwrap(), Code::REFUSED, "another wrap: its stamp is judged");
    assert_eq!(p.b.store.entry(&k.id, &b).unwrap().unwrap().wrap, held.wrap);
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
    let entry = Entry { blob: e, wrap: [7; WRAP_LEN], stamp: None, deposited: false, own: true, role: false, class: Class::Ephemeral, expires: None };
    assert_eq!(p.a.store.log(&s, entry, Some(bytes), false).unwrap(), Code::OK);
    p.b.hold(s, Holding::Read);
    p.join(s);
    p.run();
    assert!(p.b.streams.knows(Source::Conn(C), None, &s, &e));
    assert!(!p.b.streams.knows(p.b.src(), None, &s, &e), "not under the record");
    p.b.streams.closed(C);
    assert!(!p.b.streams.knows(Source::Conn(C), None, &s, &e));
}

/// Member S of side `a` outdated (`true`) or whole again, as opens would say (spec/sync-opens.md §6).
fn set_outdated(p: &mut Pair, s: Unit, outdated: bool) {
    let at = outdated.then(|| osis_sync::opens::Outdated { at: vec![(osis_base::Role::Sync, osis_crypto::Epoch::new(1, [1; 32]).unwrap())], claims: Vec::new(), mark: [0; 32] });
    p.a.open.members.get_mut(&C).unwrap().get_mut(&s).unwrap().outdated = at;
    p.a.with(p.now, |st, c| st.member_moved(c, Moved::Outdated(C, s)));
}

// spec/sync-opens.md §6, spec/sync-streams.md §4 (Outdated members) (a reader filling newest first):
// an outdated member is served its epoch's superseding entries alone, judged per entry: content a logged
// before the rotation (as a reader filling newest first does) is not served, though it sits below
// the rotation in a's log; and the change is told by an event 5 in a Stream asking a report
// (failed under the position ceiling: everything up to the rotation's position went).
#[test]
fn an_outdated_member_is_served_its_superseding_entries_alone() {
    let mut p = Pair::new();
    let s = sid(1);
    p.a.log(s, 100);
    p.shared_read(s);
    p.run();
    // logged after b's removal but before its rotation, and before a judged b outdated
    let after = p.a.log(s, 101);
    let rotation = p.a.log(s, 102);
    p.a.table.superseding.insert(rotation);
    set_outdated(&mut p, s, true);
    p.run();
    assert!(knows(&p.b, p.b.src(), s, rotation), "the rotation superseding b's epoch is served");
    assert!(!knows(&p.b, p.b.src(), s, after), "content below the rotation in a's log is not");
    assert!(p.sent_by_a(43).iter().any(|m| matches!(m, Msg::Stream(st) if st.events.iter().any(|(_, e)| matches!(e, Event::Outdated(true))) && st.report && st.cursor.is_some())));
    let late = p.a.log(s, 103);
    p.run();
    assert!(!knows(&p.b, p.b.src(), s, late), "nothing logged later but the superseding entries of its epoch");
}

// spec/sync-streams.md §4 (Outdated members: a requester's position stands where it stood, whatever
// later messages carry, and it joins again from there once whole), NetMember MN_caphold and
// MN_caprejoin: b stands at S while a logs past it; whole again, b joins S again from where it
// stood and takes what was logged meanwhile, though its stream moved on (failed while b's place
// followed the stream: the entries passed over were skipped for good).
#[test]
fn an_outdated_member_stands_and_goes_on_from_there() {
    let (mut p, s, t) = Pair::s_and_t();
    set_outdated(&mut p, s, true);
    let late = p.a.log(s, 101);
    let rotation = p.a.log(s, 103);
    p.a.table.superseding.insert(rotation);
    // T's traffic moves b's stream past S's late entry
    p.a.log(t, 102);
    p.run();
    assert!(!knows(&p.b, p.b.src(), s, late), "nothing but the superseding entries of its epoch");
    assert!(knows(&p.b, p.b.src(), s, rotation), "the superseding entries of its epoch, whatever its position");
    assert!(p.b.streams.caught_up(C, &t));
    // spec/sync-status.md §1: outdated, a serves it nothing more (failed while only a
    // member at the stream counted: a pass waiting on a source serving it outdated never ended)
    assert!(p.b.streams.caught_up(C, &s), "outdated is caught up");
    set_outdated(&mut p, s, false);
    p.run();
    assert!(p.sent_by_b(41).iter().any(|m| matches!(m, Msg::Pull(q) if matches!(q.joins.as_slice(), [(z, Some(_))] if *z == s.name()))), "joined again from where it stood");
    assert!(knows(&p.b, p.b.src(), s, late), "what was logged while outdated, taken once whole");
}

// spec/sync-streams.md §4 (Outdated members: told in a reply), NetMember MN_capfirst: S joins outdated
// while b's stream is past its late entry; the reply merging b's join tells it, so b stands at
// its join's start and, whole again, joins again and takes the late entry (failed while a merged
// join untold followed the stream past the entry).
#[test]
fn a_join_merged_while_outdated_is_told_it() {
    let (s, t) = (sid(1), sid(2));
    let mut p = Pair::sharing(&[t]);
    p.a.hold(s, Holding::Read);
    p.b.hold(s, Holding::Read);
    p.a.log(s, 100);
    let late = p.a.log(s, 101);
    p.a.log(t, 102);
    p.run();
    p.a.join(p.now, s);
    set_outdated(&mut p, s, true);
    p.b.join(p.now, s);
    p.run();
    assert!(!knows(&p.b, p.b.src(), s, late), "nothing but the superseding entries of its epoch");
    assert!(p.sent_by_a(42).iter().any(|m| matches!(m, Msg::PullReply(r) if r.events.iter().any(|(n, e)| *n == s.name() && matches!(e, Event::Outdated(true))))), "the reply tells it");
    set_outdated(&mut p, s, false);
    p.run();
    assert!(knows(&p.b, p.b.src(), s, late), "what it was not served, taken once whole");
}

// spec/sync-streams.md §4 (Outdated members: standing, a member is still joined from where it
// stands), NetMember MN_outdatedjoin: S joins while b's Pull joining U is out, and a tells S outdated
// before b's join of S goes; b still joins S from where it stands and takes the rotation, logged
// below b's stream cursor (failed while a member told outdated dropped its join: a removed node
// that reconnected was never served its removal).
#[test]
fn a_member_told_outdated_before_its_join_is_joined() {
    let (s, t, u) = (sid(1), sid(2), sid(3));
    let mut p = Pair::sharing(&[t]);
    for x in [s, u] {
        p.a.hold(x, Holding::Read);
        p.b.hold(x, Holding::Read);
    }
    let rotation = p.a.log(s, 100);
    p.a.table.superseding.insert(rotation);
    p.a.log(t, 101);
    p.run();
    p.join(u);
    p.run_with(|ab, m| !ab && m.kind() == 41);
    p.join(s);
    set_outdated(&mut p, s, true);
    p.run_with(|ab, m| !ab && m.kind() == 41);
    assert!(p.sent_by_a(43).iter().any(|m| matches!(m, Msg::Stream(st) if st.events.iter().any(|(n, e)| *n == s.name() && matches!(e, Event::Outdated(true))))), "told before b's join of S");
    p.release();
    p.run();
    assert!(knows(&p.b, p.b.src(), s, rotation), "the rotation superseding its epoch, below b's cursor");
    assert!(p.b.streams.caught_up(C, &s));
}

// spec/commits.md §4 (Pending storage: a showing carries a pending copy only from a source
// serving its unit whole), spec/sync-opens.md §6 (Positions), spec/sync-streams.md §4 (Outdated
// members): what a source showed stands still, its deletions untold, while S is outdated there
// or after S left it (keeping its stop), until S joins there served whole (`Store::shown_whole`,
// the carrier's read). Told outdated then left, it still stands still (failed while a leave
// cleared the outdated mark); joined again outdated, too.
#[test]
fn a_sources_rows_stand_still_from_a_leave_or_outdated_until_joined_whole() {
    let (mut p, s, x) = Pair::read_one();
    let whole = |p: &Pair| p.b.store.shown_whole(&x).unwrap();
    assert!(whole(&p));
    p.b.leave_as(p.now, s, Leaving::Kept);
    assert!(knows(&p.b, p.b.src(), s, x) && !whole(&p), "left: kept, standing still");
    p.b.join(p.now, s);
    p.run();
    assert!(whole(&p), "joined served whole");
    set_outdated(&mut p, s, true);
    p.run();
    assert!(!whole(&p), "outdated");
    p.a.leave_as(p.now, s, Leaving::Kept);
    p.b.leave_as(p.now, s, Leaving::Kept);
    assert!(knows(&p.b, p.b.src(), s, x) && !whole(&p), "outdated, then left");
    p.join(s);
    set_outdated(&mut p, s, true);
    p.run();
    assert!(!whole(&p), "joined again while outdated");
    set_outdated(&mut p, s, false);
    p.run();
    assert!(whole(&p), "whole again");
}

// spec/sync-streams.md §4 (Outdated members: told outdated again when what it is served widens, b joins
// again from where it stands), NetMember MN_widenrejoin: an entry a pushed past b while it was
// not b's (a re-seal boxing b's holder, logged before b proved its claim key) becomes b's; a
// tells S outdated again and b takes it by joining again from where it stands, its stored position
// standing still (failed while a told outdated again was taken as nothing new).
#[test]
fn an_outdated_member_served_more_joins_again() {
    let (mut p, s, t) = Pair::s_and_t();
    set_outdated(&mut p, s, true);
    let boxing = p.a.log(s, 101);
    let late = p.a.log(s, 102);
    p.a.log(t, 103);
    p.run();
    assert!(!knows(&p.b, p.b.src(), s, boxing), "not b's yet");
    p.a.table.superseding.insert(boxing);
    set_outdated(&mut p, s, true);
    p.run();
    assert!(knows(&p.b, p.b.src(), s, boxing), "b's now, below b's cursor");
    assert!(!knows(&p.b, p.b.src(), s, late));
    // the join's reply moved nothing of where S stands, though T's traffic moves b's stream on:
    // after a restart, whole, b joins S from where it stood
    p.a.log(t, 104);
    p.run();
    p.b.restart_all(7);
    p.a.streams.closed(C);
    p.join(s);
    p.join(t);
    p.run();
    assert!(knows(&p.b, p.b.src(), s, late), "whole again, b joins from where it stood");
}

// spec/sync-streams.md §4 (Bodies: what a Fetch answered with nothing is asked there again once
// the entry is announced again or its member is told an event 5; Outdated members): a lists x to b,
// then ends b's member before b's Fetch of x arrives, so a answers it with nothing; whole again,
// b asks x again and takes it, though b stands past its announcement (failed: x was never asked
// again, and a differential history stormed, b's node lacking a grant x carried).
#[test]
fn a_fetch_an_outdated_member_was_refused_is_asked_again_once_whole() {
    let mut p = Pair::new();
    let s = sid(1);
    let x = p.a.log(s, 40_000);
    p.shared_read(s);
    // b's Fetch of x held back while a ends b's member
    p.run_with(|ab, m| !ab && m.kind() == 19);
    assert_eq!(p.held.len(), 1, "b's Fetch held");
    set_outdated(&mut p, s, true);
    p.release();
    p.run();
    assert!(!p.b.table.opened.contains(&x), "an outdated member is not served x");
    set_outdated(&mut p, s, false);
    p.run();
    assert!(p.b.table.opened.contains(&x), "whole again, b takes x");
}

// spec/sync-streams.md §4 (Bodies: what a Fetch answered with nothing is asked there again once
// its member joins the connection again): as above, but b's member leaves while outdated and joins
// again whole, b rejoining from where it stood, past x's announcement.
#[test]
fn a_fetch_an_outdated_member_was_refused_is_asked_again_once_it_rejoins() {
    let mut p = Pair::new();
    let s = sid(1);
    let x = p.a.log(s, 40_000);
    p.shared_read(s);
    p.run_with(|ab, m| !ab && m.kind() == 19);
    assert_eq!(p.held.len(), 1, "b's Fetch held");
    set_outdated(&mut p, s, true);
    p.release();
    p.run();
    assert!(!p.b.table.opened.contains(&x), "an outdated member is not served x");
    p.a.leave(p.now, s);
    p.b.leave(p.now, s);
    p.run();
    p.join(s);
    p.run();
    assert!(p.b.table.opened.contains(&x), "joined again whole, b takes x");
}

// spec/sync-opens.md §6 (Served out: an outdated open closes once its member was served everything
// it is served and the peer applied it), NetMember MN_donewait: a reports outdated S served out only
// once b applied the rotation superseding its epoch, and not while b tells it holds none of it; told
// outdated again (what it serves widened, an entry below b's cursor now its), not again while b's
// join from where it stands is held back, only once it merged (failed while served out ignored
// the join due: the open closed before b took the entry).
#[test]
fn an_outdated_member_is_served_out_once_applied() {
    let (s, t) = (sid(1), sid(2));
    for keeps in [false, true] {
        let mut p = Pair::sharing(&[s, t]);
        if keeps {
            p.b.table.held = true;
        }
        p.a.log(s, 100);
        p.run();
        let served = |p: &Pair| p.a.reported.iter().filter(|r| matches!(r, Reported::Served(_, x, _) if *x == s)).count();
        let rotation = p.a.log(s, 101);
        p.a.table.superseding.insert(rotation);
        set_outdated(&mut p, s, true);
        assert_eq!(served(&p), 0, "not before it was told and served");
        p.run();
        assert!(knows(&p.b, p.b.src(), s, rotation));
        if !keeps {
            assert_eq!(served(&p), 0, "b told it does not hold the rotation");
            continue;
        }
        assert_eq!(served(&p), 1, "once b applied the superseding entries of its epoch");
        let boxing = p.a.log(s, 102);
        p.a.log(t, 103);
        p.run();
        p.a.table.superseding.insert(boxing);
        set_outdated(&mut p, s, true);
        p.run_with(|ab, m| !ab && matches!(m, Msg::Pull(q) if !q.joins.is_empty()));
        assert!(!knows(&p.b, p.b.src(), s, boxing));
        assert_eq!(served(&p), 1, "told outdated again: not while b's join is due");
        p.release();
        p.run();
        assert!(knows(&p.b, p.b.src(), s, boxing));
        assert_eq!(served(&p), 2, "once the join merged");
    }
}

// spec/sync-opens.md §6 (`served`: a join is due after the peer told an entry served it as not
// held): b, reported served out, then tells a holds none of the rotation: a takes the report back
// (failed while opens was told nothing: its open closed before the join due merged).
#[test]
fn a_served_out_member_told_an_entry_not_held_is_taken_back() {
    let (s, t) = (sid(1), sid(2));
    let mut p = Pair::sharing(&[s, t]);
    p.b.table.held = true;
    let rotation = p.a.log(s, 101);
    p.a.table.superseding.insert(rotation);
    p.run();
    set_outdated(&mut p, s, true);
    p.run();
    assert!(p.a.reported.iter().any(|r| matches!(r, Reported::Served(_, x, _) if *x == s)), "served out");
    let st = osis_proto::Stream { events: vec![(s.name(), Event::Refused(rotation, Code::DECLINED))], cursor: None, report: false, seq: 0 };
    p.a.with(p.now, |t, c| t.message(c, C, Incoming::Push(Msg::Stream(Box::new(st)))));
    assert!(p.a.reported.contains(&Reported::Unserved(C, s)), "taken back: {:?}", p.a.reported);
}

// spec/sync-opens.md §6 (`served`: a join is due after the peer told an entry served it as not
// held, until a join from where it stands merged): the reply that merges b's join of outdated S
// also serves it the rotation; b applies it holding none of the rotation yet, tells so and
// reports the reply applied. That merge is of a join answered before b's word: S is not served
// out by it (failed: the open closed, b's Fetch of the rotation was answered none, and a removed
// writer granted again never took its removal), only once a join read after it merged.
#[test]
fn a_join_answered_before_an_entry_was_told_not_held_serves_nothing_out() {
    let (s, t) = (sid(1), sid(2));
    let mut p = Pair::sharing(&[t]);
    p.a.hold(s, Holding::Read);
    p.b.hold(s, Holding::Read);
    let rotation = p.a.log(s, 100);
    p.a.table.superseding.insert(rotation);
    p.a.log(t, 101);
    p.run();
    let served = |p: &Pair| p.a.reported.iter().filter(|r| matches!(r, Reported::Served(_, x, _) if *x == s)).count();
    p.a.join(p.now, s);
    set_outdated(&mut p, s, true);
    p.b.join(p.now, s);
    p.run();
    assert!(p.sent_by_a(42).iter().any(|m| matches!(m, Msg::PullReply(r) if r.events.iter().any(|(n, e)| *n == s.name() && matches!(e, Event::Outdated(true))) && r.events.iter().any(|(n, e)| *n == s.name() && matches!(e, Event::Added { blob_id, .. } if *blob_id == rotation)))), "the reply merging b's join tells it and serves the rotation");
    assert!(p.sent_by_b(43).iter().any(|m| matches!(m, Msg::Stream(st) if st.events.iter().any(|(n, e)| *n == s.name() && matches!(e, Event::Refused(x, Code::DECLINED) if *x == rotation)))), "b told it holds none of it");
    assert_eq!(served(&p), 0, "the join merged was answered before b's word");
    // b keeps what it takes now; told outdated again, it joins again, and that join's merge counts
    p.b.table.held = true;
    set_outdated(&mut p, s, true);
    p.run();
    assert_eq!(served(&p), 1, "once a join read after b's word merged");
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
fn adds_of(m: &Msg, x: BlobId) -> Vec<(UnitName, bool, [u8; WRAP_LEN])> {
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
    let e = Entry { blob: x, wrap: [7; WRAP_LEN], stamp: None, deposited: false, own: true, role: false, class: Class::Durable, expires: None };
    assert_eq!(p.a.store.log(&s2, e, Some(bytes), false).unwrap(), Code::OK);
    p.run();
    assert!(p.seen.iter().filter(|(ab, _)| *ab).flat_map(|(_, m)| adds_of(m, x)).any(|(s, inl, _)| s == s2.name() && !inl), "announced under S2 without its bytes");
    assert_eq!(p.b.store.entry(&s1, &x).unwrap().unwrap().wrap, [100; WRAP_LEN]);
    assert_eq!(p.b.store.entry(&s2, &x).unwrap().unwrap().wrap, [7; WRAP_LEN], "S2's wrap, not S1's");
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

// spec/sync-status.md §1 (every event of S this node logged after the follow cursor is pushed): a
// member made whole again makes the events it was not served the peer's to be pushed, so S is
// busy before they are, though the log was read past them while it was outdated.
#[test]
fn whole_again_makes_s_busy() {
    let (mut p, s, t) = Pair::s_and_t();
    set_outdated(&mut p, s, true);
    p.run();
    // an entry S is not served, and a push of T finding no room: the follow cursor stays before both
    p.a.log(s, 101);
    p.a.log(t, 102);
    p.a.pipe.full = true;
    p.a.with(p.now, |st, c| st.tick(c).unwrap());
    assert!(p.a.streams.caught_up(C, &s), "nothing of S is b's to be pushed");
    p.a.open.members.get_mut(&C).unwrap().get_mut(&s).unwrap().outdated = None;
    p.a.with(p.now, |st, c| st.member_moved(c, Moved::Outdated(C, s)));
    assert!(!p.a.streams.caught_up(C, &s), "S's entry it was not served is not pushed");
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
// present, trimmed or not, once read to its end), NetStream S_pres/SN_pres: a source restored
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
    p.b.leave_as(p.now, s, Leaving::Forgot);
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
// and nothing told it not held, and is served no Added of it back), NetStream S_echo: an entry b takes from a is counted held at a from b's Applied, and b's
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
// server's history answered from the start), NetStream S_echorestore / SN_echoanchor: b takes x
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

// spec/sync-opens.md §6 (Positions: a position kept only against the history it was taken in),
// NetStream SN_leftvoid: as above, with a second unit L whose y b took; on the reconnect L leaves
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
// the one held), NetStream SN_echocheck: b takes x and y from a, a drops y, and b is restored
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
    // the check made the waiting anchor the held one (SN_history: a reconnect lists nothing again)
    p.a.streams.closed(C);
    p.b.streams.closed(C);
    p.take_again();
    p.seen.clear();
    p.run();
    assert!(p.sent_by_b(42).iter().all(|m| matches!(m, Msg::PullReply(r) if !r.whole)), "a reconnect is no listing from the start");
}

// spec/sync-streams.md §4 (Anchor: a newer anchor waits, with the counts its Applieds make, for a
// reply on its connection to check the one held, and ends with that connection), NetStream
// SN_echowait: b takes x from a (the anchor a holds). On the next connection b takes y with a's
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
        let e = Entry { blob: x, wrap: [w; WRAP_LEN], stamp: None, deposited: false, own: true, role: false, class: Class::Durable, expires: None };
        assert_eq!(side.store.log(&s, e, Some(bytes.clone()), false).unwrap(), Code::OK);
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
    assert_eq!(p.a.store.entry(&s, &x).unwrap().map(|e| e.wrap), Some([1; WRAP_LEN]), "a holds x not as b sent it");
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
// listing's pages are reported applied as they apply), NetStream SN_reportwin: b's first sync of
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
// (code 1) as it comes. y's body comes and both pushes apply before one Applied: b tells nothing
// more of x (failed: b forgot its refusal at y's apply, and told x not held, 14, at x's).
#[test]
fn a_refusal_told_before_an_earlier_apply_stands_for_the_report() {
    let (mut p, k) = Pair::kept();
    p.join(k.id);
    p.run();
    let y = k.stamped(&mut p.a, 40_000, true);
    // b's Fetch of y is held back: the push of y stays in hand
    p.run_with(|ab, m| !ab && m.kind() == 19);
    let x = k.stamped(&mut p.a, 500, false);
    p.run_with(|ab, m| !ab && m.kind() == 19);
    assert!(p.b.store.entry(&k.id, &y).unwrap().is_none(), "y's push is in hand");
    p.release();
    p.run();
    assert!(p.b.store.entry(&k.id, &y).unwrap().is_some());
    let told: Vec<Code> = p.sent_by_b(43).iter().flat_map(|m| match m {
        Msg::Stream(st) if st.cursor.is_none() => st.events.iter().filter_map(|(_, e)| match e {
            Event::Refused(b, c) if *b == x => Some(*c),
            _ => None,
        }).collect(),
        _ => Vec::new(),
    }).collect();
    assert_eq!(told, [Code::REFUSED], "b refused x once, and told nothing more of it");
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
            let events = (0..20u8).map(|i| (s.name(), Event::Added { blob_id: junk_id(k, i), blob: None, wrap: [1; WRAP_LEN], stamp: None })).collect();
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
    let w = k.stamped(&mut p.a, 100, true);
    p.join(k.id);
    p.run();
    assert!(p.b.store.entry(&k.id, &w).unwrap().is_some());
    let x = k.stamped(&mut p.a, 200, true);
    let y = k.stamped(&mut p.a, INLINE_LIMIT as usize + 1000, true);
    p.b.backend.faults().at(crash, fault);
    p.b.faulty = true;
    p.run();
    let reached = p.b.backend.faults().crashed() || p.b.backend.faults().take_failed();
    p.b.restart_all(8);
    p.a.streams.closed(C);
    p.join(k.id);
    p.seen.clear();
    p.run();
    assert!(!p.b.down);
    let whole = p.sent_by_a(42).iter().any(|m| matches!(m, Msg::PullReply(r) if r.whole));
    assert!(!whole, "crash at write {crash}: the reconnect read from the start");
    for b in [w, x, y] {
        assert!(p.b.store.entry(&k.id, &b).unwrap().is_some(), "crash at write {crash}: an entry is lost");
        assert!(knows(&p.b, p.b.src(), k.id, b), "crash at write {crash}: presence is lost");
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

/// A side holding unit `x` as `h` (kept in a blind store: its root registered) as a member on C and on
/// a second connection D, quiet.
fn relay_side(x: &Sid, h: Holding) -> (Side, ConnId) {
    let mut a = Side::new(1);
    let d = ConnId(2);
    match h {
        Holding::Unread => x.keep(&mut a),
        _ => a.hold(x.id, h),
    }
    a.join_on(1_000, C, x.id);
    a.join_on(1_000, d, x.id);
    a.pipe.out.clear();
    (a, d)
}

/// A relay-only blob of `x` expiring at `expiry`, stamped under write secret `stamp` (none:
/// unstamped), as a Stream with no cursor.
fn relay_stream(x: &Sid, n: usize, expiry: u64, stamp: Option<&Secret32>) -> (BlobId, Msg) {
    let mut rng = SeededRng::from_u64(n as u64);
    let p = Prefix::new([n as u8; 16], Some(Time(expiry))).unwrap().with_class(Class::Relay);
    let (_, bytes) = osis_blob::frame(&p, &vec![n as u8; n], &mut rng).unwrap();
    let b = osis_blob::blob_id(&bytes);
    let wrap = [0; WRAP_LEN];
    let stamp = stamp.map(|w| osis_blob::sign_stamp(&role_key(RoleKey::Write, w), &x.id.name(), &b, &wrap, false));
    let ev = Event::Added { blob_id: b, blob: Some(bytes), wrap, stamp };
    (b, Msg::Stream(Box::new(osis_proto::Stream { events: vec![(x.id.name(), ev)], cursor: None, report: false, seq: 0 })))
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
    let x = Sid::kept(0x60);
    let (mut a, d) = relay_side(&x, Holding::Unread);
    let (b, st) = relay_stream(&x, 40, 61_000, Some(&x.write));
    for _ in 0..2 {
        a.with(1_000, |y, c| y.message(c, C, Incoming::Push(st.clone())));
    }
    assert_eq!(relayed(&a, d, b), 1, "passed on once");
    assert_eq!(relayed(&a, C, b), 0, "never back to its source");
    let (late, st) = relay_stream(&x, 41, 1_000, Some(&x.write));
    a.with(1_000, |y, c| y.message(c, C, Incoming::Push(st)));
    assert_eq!(relayed(&a, d, late), 0, "at its expiry: dropped");
}

// spec/sync-store.md §6 (Relay-only): a node keeping S in a blind store passes on only a relay-only entry
// stamped under its head's write key, so only S's writers make it pass anything on: one
// unstamped or stamped under another key goes no further; a writer's does.
#[test]
fn a_node_keeping_s_in_a_blind_store_passes_on_only_a_writers_relay() {
    let x = Sid::kept(0x60);
    let other = Secret32::from_bytes([0xee; 32]);
    for (n, stamp, passed) in [(40, None, 0), (41, Some(&other), 0), (42, Some(&x.write), 1)] {
        let (mut a, d) = relay_side(&x, Holding::Unread);
        let (b, st) = relay_stream(&x, n, 61_000, stamp);
        a.with(1_000, |y, c| y.message(c, C, Incoming::Push(st)));
        assert_eq!(relayed(&a, d, b), passed, "blob {n}");
    }
}

// spec/sync-compaction.md §2 (Passing on): a node that reads S passes on a relay-only entry only
// when it verified it new; one delivered before, or that does not open, goes no further.
#[test]
fn a_reader_passes_on_only_a_verified_new_relay_only_entry() {
    use osis_engine::sync::RelayOpened;
    let x = Sid::new(0x60);
    for (opened, n, passed) in [(RelayOpened::New, 40, 1), (RelayOpened::Old, 41, 0), (RelayOpened::Bad, 42, 0)] {
        let (mut a, d) = relay_side(&x, Holding::Read);
        a.table.relay = Some(opened);
        let (b, st) = relay_stream(&x, n, 61_000, Some(&x.write));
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

// spec/sync-streams.md §4 (Joining), SN_cursor: a member that left at the stream's cursor, still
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


// spec/sync-streams.md §4 (Joining), spec/sync-judgement.md §6 (Read and unread move): S raised
// to read while its source is away, its record's place held in memory: the record's next take
// joins S from the start there.
#[test]
fn a_pull_anew_while_away_reaches_the_place_held() {
    let (mut p, k) = Pair::kept();
    let x = k.stamped(&mut p.a, 3000, true);
    p.join(k.id);
    p.run();
    let rec = p.b.open.record.unwrap();
    p.a.streams.closed(C);
    p.b.streams.closed(C);
    assert_eq!(p.b.streams.places(), 1, "the record's place stays with it");
    p.b.hold(k.id, Holding::Read);
    p.b.with(p.now, |st, ctx| st.tick(ctx)).unwrap();
    let pulls = p.sent_by_b(41).len();
    p.a.join(p.now, k.id);
    p.b.with(p.now, |st, ctx| st.member_moved(ctx, Moved::Taken(C, rec, false)));
    p.run();
    assert!(p.sent_by_b(41).iter().skip(pulls).any(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(k.id.name(), None)])), "joined from the start");
    assert!(p.b.store.entry(&k.id, &x).unwrap().is_some());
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
    p.b.join_on(p.now, C, k.id);
    p.run();
    assert!(p.sent_by_b(41).iter().skip(pulls).any(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(k.id.name(), None)])), "joined from the start");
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

// spec/sync-opens.md §6 (Positions: a stop kept lasts the connection it closed on): S
// closed keeping its stop, its connection ends and its record is taken again with S opened on
// the new connection before the next tick: the stop the old connection kept going at that tick
// leaves S's place on the new one as it stands.
#[test]
fn a_stop_reopened_before_its_tick_stays() {
    let (mut p, s, x) = Pair::read_one();
    let rec = p.b.open.record.unwrap();
    p.b.leave_as(p.now, s, Leaving::Kept);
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
    p.a.set.ids.remove(&s);
    p.a.store.set_sync_set(&p.a.set).unwrap();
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

// spec/sync-opens.md §6 (Incarnations: a began event ends S's log at the source, and what it
// showed goes with it): as above, the join from the start held back: the old incarnation's entry
// is counted held there no more at once, the new one's from the same message is. Fails with what
// the old log showed kept until the join's listing ends.
#[test]
fn a_began_event_drops_what_the_old_log_showed() {
    let (mut p, s, x) = Pair::read_one();
    let rec = p.b.open.record.unwrap();
    p.a.streams.closed(C);
    p.b.streams.closed(C);
    p.a.set.ids.remove(&s);
    p.a.store.set_sync_set(&p.a.set).unwrap();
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

// spec/sync-opens.md §6 (Incarnations: of S's log at the source: a began event read outside a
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
fn reply_held_past_a_leave() -> (Pair, Sid, Vec<u8>) {
    let (mut p, k) = Pair::kept();
    k.stamped(&mut p.a, 3000, true);
    p.join(k.id);
    p.run();
    p.b.leave(p.now, k.id);
    p.b.join(p.now, k.id);
    p.run_with(|ab, m| ab && m.kind() == 42);
    assert_eq!(p.held.len(), 1, "the join's reply held back");
    let Some(Msg::Pull(q)) = p.sent_by_b(41).last().copied() else { panic!("b's join") };
    let [(_, Some(stopped))] = q.joins.as_slice() else { panic!("joined from where it stopped: {q:?}") };
    let stopped = stopped.clone().into_bytes();
    p.b.leave(p.now, k.id);
    p.b.hold(k.id, Holding::Read);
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
    p.b.join(p.now, k.id);
    p.release();
    p.run_with(|ab, m| ab && m.kind() == 42);
    assert!(matches!(p.sent_by_b(41).last(), Some(Msg::Pull(q)) if q.joins == vec![(k.id.name(), None)]), "opened again: joined from the start");
    p.b.leave(p.now, k.id);
    p.release();
    let pulls = p.sent_by_b(41).len();
    p.b.join_on(p.now, C, k.id);
    p.run();
    assert!(p.sent_by_b(41).iter().skip(pulls).any(|m| matches!(m, Msg::Pull(q) if q.joins == vec![(k.id.name(), None)])), "joined from the start");
}

// spec/sync-streams.md §4 (Outdated members: standing, a member keeps a join under way and lists
// nothing): b's join of S from the start is in pages when a tells S outdated; b's next Pulls go on
// with that join from its cursor and take the rotation superseding its epoch, and what b counted a
// holding before stays counted (failed while a member told outdated dropped its join under way: b
// joined S again from the start, a listing of what an outdated member is served, which took a's
// entries of S out of what b counted it holding).
#[test]
fn a_join_in_pages_when_told_outdated_goes_on() {
    let (s, t) = (sid(1), sid(2));
    let mut p = Pair::sharing(&[t]);
    p.a.hold(s, Holding::Read);
    p.b.hold(s, Holding::Read);
    // about 7 KB inline each: two to a page of `SMALL_REPLY`
    let xs: Vec<BlobId> = (0..6).map(|i| p.a.log(s, 7000 + i)).collect();
    let rotation = p.a.log(s, 100);
    p.a.table.superseding.insert(rotation);
    p.run();
    p.b.pipe.max_reply = Some(SMALL_REPLY as u64);
    p.join(s);
    // b's second Pull, going on with the join, waits
    let mut pulls = 0;
    p.run_with(|ab, m| {
        pulls += usize::from(!ab && m.kind() == 41);
        !ab && m.kind() == 41 && pulls > 1
    });
    let counted: Vec<BlobId> = xs.iter().copied().filter(|x| knows(&p.b, p.b.src(), s, *x)).collect();
    assert!(!counted.is_empty() && counted.len() < xs.len(), "the join is in pages");
    // T's traffic fills the replies before S's join is read
    for i in 0..400 {
        p.a.log(t, 200 + i);
    }
    set_outdated(&mut p, s, true);
    p.release();
    p.seen.clear();
    p.run();
    assert!(!p.sent_by_b(41).iter().any(|m| matches!(m, Msg::Pull(q) if q.joins.iter().any(|(z, c)| *z == s.name() && c.is_none()))), "no join of S from the start");
    assert!(knows(&p.b, p.b.src(), s, rotation), "the rotation, served the join under way");
    assert!(counted.iter().all(|x| knows(&p.b, p.b.src(), s, *x)), "what b counted a holding stays counted");
    assert!(p.b.streams.caught_up(C, &s));
}


// spec/sync-streams.md §4 (Outdated members: a join of a standing member moves nothing of where it
// stands): b's join of S from where it stopped is in pages when a tells S outdated, and goes on in
// pages over the superseding entries of its epoch; restarted before that join ends, whole, b joins S
// from where it stood and takes the entries it was not served (failed while a reply answering
// the join moved S's stored place: b joined from where the join had read to, skipping them).
#[test]
fn a_standing_members_join_moves_not_its_place() {
    let (mut p, s, t) = Pair::s_and_t();
    p.b.leave(p.now, s);
    p.a.leave(p.now, s);
    p.run();
    // about 7 KB inline each: two to a page of `SMALL_REPLY`
    let xs: Vec<BlobId> = (0..6).map(|i| p.a.log(s, 7000 + i)).collect();
    let ends: Vec<BlobId> = (0..6).map(|i| p.a.log(s, 7100 + i)).collect();
    p.a.table.superseding.extend(ends.iter().copied());
    p.run();
    p.b.pipe.max_reply = Some(SMALL_REPLY as u64);
    p.join(s);
    // b's second Pull, going on with the join, waits while a judges S outdated; its fourth, still
    // reading what ends S's epoch, waits for the restart
    let mut pulls = 0;
    p.run_with(|ab, m| {
        pulls += usize::from(!ab && m.kind() == 41);
        !ab && m.kind() == 41 && pulls > 1
    });
    set_outdated(&mut p, s, true);
    p.release();
    p.run_with(|ab, m| {
        pulls += usize::from(!ab && m.kind() == 41);
        !ab && m.kind() == 41 && pulls > 3
    });
    assert!(ends.iter().any(|x| knows(&p.b, p.b.src(), s, *x)), "the superseding entries of its epoch");
    assert!(!ends.iter().all(|x| knows(&p.b, p.b.src(), s, *x)), "the join is under way");
    assert!(!xs.iter().all(|x| knows(&p.b, p.b.src(), s, *x)), "not all served before b stood");
    p.held.clear();
    p.b.restart_all(7);
    p.a.streams.closed(C);
    set_outdated(&mut p, s, false);
    p.join(s);
    p.join(t);
    p.run();
    assert!(xs.iter().chain(&ends).all(|x| knows(&p.b, p.b.src(), s, *x)), "whole again, b joins from where it stood");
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

// spec/sync-judgement.md §4 (What a source holds: each row's want judged again when what it reads
// moves), notes/principles.md (work in proportion to what changes): b keeps S in a blind store and refuses n
// entries stamped under a key its head does not bear, keeping their rows. Its head moving to that
// key judges each of the n wants once (each turns take); the same n entries held, a later head
// move judges none (their wants are followed no more), at n and 10n.
#[test]
fn a_head_move_judges_the_wants_it_moves_alone() {
    let count = |n: usize| {
        let (mut p, k) = Pair::kept();
        let x: Vec<BlobId> = (0..n).map(|i| k.stamped(&mut p.a, 500 + i, false)).collect();
        p.join(k.id);
        p.run();
        assert!(x.iter().all(|b| knows(&p.b, p.b.src(), k.id, *b) && p.b.store.entry(&k.id, b).unwrap().is_none()));
        let judged = |p: &mut Pair, head| {
            osis_base::costs::take();
            p.b.store.serve(&head);
            p.run();
            osis_base::costs::take().iter().filter(|(name, _, _)| *name == "streams: wants").map(|(_, _, c)| c).sum::<u64>()
        };
        let moved = judged(&mut p, k.child(1, 0xee));
        assert!(x.iter().all(|b| p.b.store.entry(&k.id, b).unwrap().is_some()), "each taken once its head moved");
        let again = judged(&mut p, k.child(2, 0xf0));
        (moved, again)
    };
    assert_eq!(count(3), (3, 0));
    assert_eq!(count(30), (30, 0));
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

/// Node `i` writes ephemeral `k` = `v` on `t`, expiring in a day (a `Put` for "zero", else a
/// set into its entry): its commit.
fn eph_sets(w: &mut crate::harness::World, i: usize, t: Tid, v: &str) -> osis_base::CommitId {
    use osis_base::Value;
    w.advance(10);
    w.write(i, |e| {
        let ak = osis_base::Ak::new("u:e+.0").unwrap();
        let v = Value::Str(v.into());
        let op = if v == Value::Str("zero".into()) { osis_crdt::Op::Put(v) } else { osis_crdt::Op::Set(v) };
        let mut m = osis_engine::Mutation::new();
        m.op(t, &ak, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(Value::Str("k".into()))], op }).unwrap();
        m.expires(t, &ak, Time(e.wall().0 + 86_400_000)).unwrap();
        e.write(m).unwrap().unwrap().id
    })
}

/// What node `i` reads of `t`'s `u:e+.0`.
fn eph_read(w: &mut crate::harness::World, i: usize, t: Tid) -> Option<osis_base::Value> {
    w.engine(i).get(&t, &osis_base::Ak::new("u:e+.0").unwrap()).unwrap()
}

// spec/sync-compaction.md §2 Superseded parts, §1 A snapshot turning invalid (a Pull with
// `ephemeral`): Bob (node 2, a writer) makes ephemeral `k` and sets it to "one"; apart from
// Alice (node 0) he sets it to "two", dropping "one" and forgetting it, while the blind store
// (node 1) keeps both. Alice, not holding "two", lowers him to reader and meets the store,
// which passes the lowering on to Bob on his stream as it stands: "two" is invalid at both,
// and Bob takes "one" again from the store's listing, since his held "two" falling asks his
// streams for their live ephemeral entries again, his tombstones of them lifted.
#[test]
fn a_superseder_falling_asks_again_for_what_it_superseded() {
    use crate::harness::history::{Gives, Holder, three};
    use crate::harness::{Step, step};
    let (mut w, t, _) = three(Gives::Writes, 1);
    eph_sets(&mut w, 2, t, "zero");
    eph_sets(&mut w, 2, t, "one");
    w.run();
    w.partition(0, 1);
    w.partition(0, 2);
    eph_sets(&mut w, 2, t, "two");
    w.run();
    assert_eq!(w.engine(2).memory_commits().len(), 2, "Bob forgot \"one\"");
    step(&mut w, &Step::Lower(0, 0, Holder::Node(2), Gives::Reads));
    w.run();
    w.rejoin(0, 1);
    w.run();
    let one = Some(osis_base::Value::Map(osis_base::ValueMap::from_iter([(osis_base::Value::Str("k".into()), osis_base::Value::Str("one".into()))])));
    for i in [0, 2] {
        assert_eq!(eph_read(&mut w, i, t), one, "node {i}");
    }
}
