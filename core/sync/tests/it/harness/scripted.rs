//! Opens between scripted peers (notes/sync-test-harness.md, hostile peers are scripted nodes):
//! honest sides run the product's `Opens` over a table of what they hold (`Table`, the
//! `opens::holds::Holds` seam) and a recording connection (`Pipe`, the `opens::Wire` seam); a
//! hostile side is a test script that reads what an honest side sent and sends any message it can
//! build with real keys and real crypto (`Adv`). Until the session and the engine's sync facade
//! are built, this is where opens' rules run end to end.

use osis_base::Tid;
use osis_crypto::kdf::{beacon, sync_proof};
use osis_crypto::{RoleKey, NodeRng, Secret32, SeededRng, SigningSecret, role_key, role_key_seed};
use osis_blob::StepId;
use osis_proto::{Code, DepositItem, Flow, Id, Msg, SharedItem};
use osis_sync::opens::cred::{Bind, Shown, Tested};
use osis_sync::opens::holds::{Creds, Holds};
use osis_sync::opens::{Ctx, Moved, Opens, Reported, Wire};
use osis_sync::session::{Incoming, Proven};
use osis_store::{MemoryBackend, MemoryRoot};
use osis_sync::Store;
use osis_sync::types::{ConnId, Credential, Cursor, Holding, Position, Unit};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// One unit's keys at one step: what its sync secret derives.
#[derive(Clone)]
pub struct StepKeys {
    pub id: StepId,
    pub sync: SigningSecret,
    pub proof: [u8; 32],
}

impl StepKeys {
    /// Step `n` of a unit, its sync secret drawn from `seed` and `n`.
    pub fn new(seed: u8, n: u8) -> StepKeys {
        let secret = Secret32::from_bytes([seed ^ 0x5a, n, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
        let s = role_key_seed(RoleKey::Sync, &secret);
        StepKeys { id: StepId([seed.wrapping_add(n); 32]), sync: role_key(RoleKey::Sync, &secret), proof: sync_proof(&s) }
    }

    pub fn pk(&self) -> [u8; 32] {
        self.sync.verifying_key().to_bytes()
    }
}

/// What a node reading S at head `step` holds, the sync secrets of `older` steps too: it shows and
/// tests the sync proof of each (spec/sync-opens.md §4 Admissible).
pub fn reader(step: &StepKeys, older: &[StepKeys]) -> Creds {
    let mut c = Creds { reads: true, ..Creds::default() };
    for st in std::iter::once(step).chain(older) {
        c.shows.push(Shown::Proof(st.proof, st.pk()));
        c.tests.push(Tested::Proof(st.proof, st.pk()));
    }
    c.step = Some(step.sync.clone());
    c.head = Some(step.pk());
    c
}

/// What a node keeping S unread at head `head` holds: the product's own (`Creds::kept_unread`).
pub fn store(head: &StepKeys) -> Creds {
    store_with(head, &[])
}

/// `store` holding the sync secrets of `older` steps of its path too.
pub fn store_with(head: &StepKeys, older: &[&StepKeys]) -> Creds {
    let keys = std::iter::once(head).chain(older.iter().copied()).map(|st| (st.sync.clone(), Secret32::from_bytes(st.proof))).collect();
    Creds::kept_unread(&osis_sync::unread::UnreadCredentials { step: Some(head.id), keys, head: Some(head.pk()), claims: Vec::new() }, &[])
}

/// What a node keeping S unread holds before any step is registered there, granted the sync
/// secrets of `steps` (newest first): the product's own, with no head.
pub fn store_no_head(steps: &[&StepKeys]) -> Creds {
    let keys = steps.iter().map(|st| (st.sync.clone(), Secret32::from_bytes(st.proof))).collect();
    Creds::kept_unread(&osis_sync::unread::UnreadCredentials { step: None, keys, head: None, claims: Vec::new() }, &[])
}

/// S's one unit in a scripted world: a kept unit of independent thing S (`Table`).
pub fn unit(s: &Tid) -> Unit {
    Unit::kept(*s)
}

/// An honest side's view of what it holds (the `Holds` seam), set by the test: per independent
/// thing S its credentials, and its one unit (`unit`), held read where S is read.
pub struct Table {
    pub rng: SeededRng,
    pub creds: BTreeMap<Tid, Arc<Creds>>,
    /// How S's unit is held where not as its credentials say (`set_as`).
    held: BTreeMap<Tid, Holding>,
    due: BTreeSet<Tid>,
    pub until: Position,
    /// The paths Head answers gave (`Holds::hear_path`).
    pub heard: BTreeMap<Tid, Vec<osis_blob::Step>>,
    /// The units whose Head every peer is answered (`Holds::answers_head`).
    pub heads_answered: BTreeSet<Tid>,
    /// What the store answers a Deposit item it is handed (`Holds::deposit`).
    pub deposited: Code,
    /// Units held under another independent thing's credentials, by tid: that thing is their
    /// head and its opens cover them (`under`).
    beneath: BTreeMap<Tid, Tid>,
}

impl Table {
    pub fn new(seed: u64) -> Table {
        Table { rng: SeededRng::from_u64(seed), creds: BTreeMap::new(), held: BTreeMap::new(), due: BTreeSet::new(), until: 100, heard: BTreeMap::new(), heads_answered: BTreeSet::new(), deposited: Code::DECLINED, beneath: BTreeMap::new() }
    }

    /// X's unit is held as H's units are, H its head, H's opens covering it.
    pub fn under(&mut self, x: Tid, h: Tid) {
        self.beneath.insert(x, h);
        self.due.insert(h);
    }

    /// S's credentials are now `c` (none: S left the sync set).
    pub fn set(&mut self, s: Tid, c: Option<Creds>) {
        self.held.remove(&s);
        match c {
            Some(c) => self.creds.insert(s, Arc::new(c)),
            None => self.creds.remove(&s),
        };
        self.due.insert(s);
    }

    /// S's credentials are now `c`, its unit held as `h`.
    pub fn set_as(&mut self, s: Tid, c: Creds, h: Holding) {
        self.set(s, Some(c));
        self.held.insert(s, h);
    }

    /// Every unit held comes due again (a restart: the memos start over).
    pub fn redue(&mut self) {
        self.due.extend(self.creds.keys().copied());
    }
}

impl Holds for Table {
    fn rng(&mut self) -> &mut dyn NodeRng {
        &mut self.rng
    }
    fn due(&mut self) -> (Vec<Tid>, Vec<Unit>) {
        let due: Vec<Tid> = std::mem::take(&mut self.due).into_iter().collect();
        let units = due.iter().chain(self.beneath.iter().filter(|(_, h)| due.contains(h)).map(|(x, _)| x)).map(unit).collect();
        (due, units)
    }
    fn creds(&mut self, s: &Tid) -> Option<Arc<Creds>> {
        self.creds.get(s).cloned()
    }
    fn holding(&mut self, s: &Unit) -> Option<Holding> {
        let t = self.beneath.get(&s.tid).copied().unwrap_or(s.tid);
        let c = self.creds.get(&t).filter(|_| *s == unit(&s.tid))?;
        Some(self.held.get(&t).copied().unwrap_or(if c.reads { Holding::Read } else { Holding::Unread }))
    }
    fn syncs(&mut self) -> Vec<(Unit, Holding)> {
        let keys: Vec<Tid> = self.creds.keys().chain(self.beneath.keys()).copied().collect();
        keys.iter().filter_map(|s| self.holding(&unit(s)).map(|h| (unit(s), h))).collect()
    }
    fn head_of(&mut self, s: &Unit) -> Tid {
        self.beneath.get(&s.tid).copied().unwrap_or(s.tid)
    }
    fn covers(&mut self, h: &Tid, x: &Tid, _level: osis_proto::Level) -> bool {
        h == x || self.beneath.get(x) == Some(h)
    }
    fn wanted(&mut self) -> Vec<Tid> {
        Vec::new()
    }
    fn hear_wanted_chain(&mut self, _x: &Tid, _chain: &[Tid]) {}
    fn chain_to_head(&mut self, _x: &Tid) -> Vec<Tid> {
        Vec::new()
    }
    fn is_wanted(&mut self, _x: &Tid) -> bool {
        false
    }
    fn path(&mut self, _h: &Tid) -> Option<Arc<osis_engine::sync::Path>> {
        None
    }
    fn named(&mut self, proven: &Proven) -> osis_store::Named {
        proven.named.clone()
    }
    fn until(&mut self, _s: &Tid, _by: &Credential) -> Position {
        self.until
    }
    fn cursor_at(&mut self, pos: Position) -> Option<Cursor> {
        Some(pos.to_be_bytes().to_vec())
    }
    fn deposit(&mut self, _src: osis_sync::store::Source, _item: &DepositItem) -> Code {
        self.deposited
    }
    fn hear_path(&mut self, s: &Tid, steps: Vec<osis_blob::Step>) {
        self.heard.insert(*s, steps);
    }
    fn answers_head(&mut self, s: &Tid, _proven: &Proven) -> bool {
        self.heads_answered.contains(s)
    }
}

/// An honest side's connections: what it sent, per connection, in order.
#[derive(Default)]
pub struct Pipe {
    pub binds: BTreeMap<ConnId, (Bind, Proven)>,
    pub sent: Vec<(ConnId, Msg)>,
    pub closed: Vec<(ConnId, &'static str)>,
    next: u32,
}

impl Wire for Pipe {
    fn bind(&self, c: ConnId) -> Option<(Bind, Proven)> {
        self.binds.get(&c).cloned()
    }
    fn request(&mut self, c: ConnId, mut m: Msg) -> Id {
        let id = if m.kind() == 40 {
            osis_proto::limits::NO_RECORD_ID
        } else {
            self.next += 1;
            self.next | osis_proto::limits::TOP_BIT
        };
        m.set_id(id);
        self.sent.push((c, m));
        id
    }
    fn answer(&mut self, c: ConnId, to: Id, mut m: Msg) {
        m.set_id(to);
        self.sent.push((c, m));
    }
    fn push(&mut self, c: ConnId, m: Msg) {
        self.sent.push((c, m));
    }
    fn close(&mut self, c: ConnId, why: &'static str) {
        self.closed.push((c, why));
    }
}

/// An honest side: the product's opens over its table and connections.
pub struct Side {
    pub opens: Opens,
    /// Where its records live (`Opens::flush` at the end of each step).
    pub store: Store,
    pub device: (MemoryBackend, MemoryRoot),
    pub table: Table,
    pub pipe: Pipe,
    pub moved: Vec<Moved>,
    pub mono: osis_base::Mono,
}

impl Side {
    pub fn new(seed: u64) -> Side {
        let (backend, root) = (MemoryBackend::new(), MemoryRoot::new());
        let store = Store::open(Box::new(backend.clone()), Box::new(root.clone()), Box::new(SeededRng::from_u64(seed))).unwrap();
        Side { opens: Opens::default(), store, device: (backend, root), table: Table::new(seed), pipe: Pipe::default(), moved: Vec::new(), mono: osis_base::Mono(1_000) }
    }

    /// The store syncs what the table holds: a peer's unit IDs map back to it (`Store::unit_of`).
    fn sync_held(&mut self) {
        let syncs = self.store.syncs();
        let held: BTreeSet<Unit> = self.table.syncs().into_iter().map(|(s, _)| s).collect();
        let mut moved: Vec<(Unit, Option<Holding>)> = syncs.keys().filter(|s| !held.contains(s)).map(|s| (*s, None)).collect();
        for (s, h) in self.table.syncs() {
            if syncs.get(&s) != Some(&h) {
                moved.push((s, Some(h)));
            }
        }
        if !moved.is_empty() {
            self.store.set_holdings(&moved).unwrap();
        }
    }

    /// Settles (the driver's settle round for opens).
    pub fn settle(&mut self) {
        self.sync_held();
        let mut ctx = Ctx { holds: &mut self.table, wire: &mut self.pipe, store: &mut self.store, mono: self.mono };
        self.opens.tick(&mut ctx, &mut self.moved);
        self.flush();
    }

    /// The end of the node's step: opens writes its records (and evicts past its budget).
    pub fn flush(&mut self) -> Vec<osis_sync::types::RecordId> {
        self.opens.flush(&mut self.store).unwrap()
    }

    /// A restart: the store reopened over its device, opens started from it, every connection
    /// gone.
    pub fn restart(&mut self) {
        self.store = Store::open(Box::new(self.device.0.clone()), Box::new(self.device.1.clone()), Box::new(SeededRng::from_u64(99))).unwrap();
        self.opens = Opens::default();
        self.pipe = Pipe::default();
        self.moved.clear();
        self.table.redue();
        self.settle();
    }

    /// Takes one message and settles, then loses power before the step's end: opens' records of
    /// that step are not written (what the store took in the step stays), nothing it sent goes,
    /// and it restarts.
    pub fn crash_taking(&mut self, conn: ConnId, m: Incoming) {
        self.sync_held();
        let mut ctx = Ctx { holds: &mut self.table, wire: &mut self.pipe, store: &mut self.store, mono: self.mono };
        self.opens.message(&mut ctx, conn, m, &mut self.moved);
        self.opens.tick(&mut ctx, &mut self.moved);
        self.restart();
    }

    /// Takes one message, then settles.
    pub fn take(&mut self, conn: ConnId, m: Incoming) {
        self.sync_held();
        let mut ctx = Ctx { holds: &mut self.table, wire: &mut self.pipe, store: &mut self.store, mono: self.mono };
        self.opens.message(&mut ctx, conn, m, &mut self.moved);
        self.settle();
    }

    /// The peer reported position `pos` for S (streams' word).
    pub fn reported(&mut self, conn: ConnId, s: Tid, pos: Position) {
        let mut ctx = Ctx { holds: &mut self.table, wire: &mut self.pipe, store: &mut self.store, mono: self.mono };
        self.opens.reported(&mut ctx, Reported::Member(conn, unit(&s), Some((pos, pos.to_be_bytes().to_vec()))), &mut self.moved);
        self.settle();
    }

    /// The peer joined S from the start and the join merged: S follows the peer's stream.
    pub fn join_merged(&mut self, conn: ConnId, s: Tid) {
        let mut ctx = Ctx { holds: &mut self.table, wire: &mut self.pipe, store: &mut self.store, mono: self.mono };
        self.opens.reported(&mut ctx, Reported::Member(conn, unit(&s), None), &mut self.moved);
        self.opens.reported(&mut ctx, Reported::Merged(conn, unit(&s)), &mut self.moved);
        self.settle();
    }

    /// The peer's stream stands at `pos` (an Applied): every member at the stream stands there.
    pub fn reported_stream(&mut self, conn: ConnId, pos: Position) {
        let mut ctx = Ctx { holds: &mut self.table, wire: &mut self.pipe, store: &mut self.store, mono: self.mono };
        self.opens.reported(&mut ctx, Reported::Stream(conn, pos, pos.to_be_bytes().to_vec()), &mut self.moved);
        self.settle();
    }

    pub fn closed(&mut self, conn: ConnId) {
        self.opens.closed(conn, &mut self.moved);
        self.flush();
    }

    /// What it sent since the last call.
    pub fn sent(&mut self) -> Vec<(ConnId, Msg)> {
        std::mem::take(&mut self.pipe.sent)
    }

    pub fn open(&self, conn: ConnId, s: &Tid) -> bool {
        self.opens.members(conn).contains_key(&unit(s))
    }
}

/// How a received message reaches opens, by its flow (spec/wire.md §11.1), through its wire
/// bytes: one the wire refuses (a shape the spec forbids) fails the test.
pub fn incoming(m: Msg) -> Incoming {
    let m = Msg::decode(&m.encode()).unwrap_or_else(|e| panic!("{m:?} does not decode: {e:?}"));
    match m.flow() {
        Flow::Request => Incoming::Request(m.id(), m),
        Flow::Reply => Incoming::Reply(osis_sync::session::To::Opens, m.id(), m),
        Flow::Push => Incoming::Push(m),
    }
}

/// Node `n`'s node thing's creation record.
fn account_record(n: u8) -> osis_base::CreationRecord {
    osis_base::CreationRecord::with_key(osis_base::SignKey([n; 32]), [n; 32])
}

/// Node `n`, proved.
pub fn account(n: u8) -> Proven {
    Proven { named: named(n), ..Proven::default() }
}

/// What a record of a peer proving `account(n)` names: node `n`'s claim, no path.
pub fn named(n: u8) -> osis_store::Named {
    osis_store::Named { claims: vec![osis_store::Claim { thing: tid(n), key: [n; 32], path: Vec::new() }] }
}

/// Node `n`'s tid.
pub fn tid(n: u8) -> Tid {
    account_record(n).tid()
}

/// One connection between two honest sides: `a` dialed `b`. Each gets the other's proofs.
pub struct Pair {
    pub a: Side,
    pub b: Side,
    pub ca: ConnId,
    pub cb: ConnId,
    /// Messages delivered (a storm guard).
    pub delivered: u64,
    /// Every message delivered: whether `a` sent it, and the message.
    pub log: Vec<(bool, Msg)>,
}

pub const KEY_B: [u8; 32] = [0x4b; 32];

/// The binds of a connection `a` dialed, a direct one (rank 1): `a`'s and `b`'s.
pub fn binds(ch_a: [u8; 32], ch_b: [u8; 32], key_b: [u8; 32]) -> (Bind, Bind) {
    binds_at(ch_a, ch_b, key_b, 1)
}

/// The binds of a connection `a` dialed at route rank `rank`.
pub fn binds_at(ch_a: [u8; 32], ch_b: [u8; 32], key_b: [u8; 32], rank: u8) -> (Bind, Bind) {
    (Bind { dialer: true, own_challenge: ch_a, peer_challenge: ch_b, listener_key: key_b, rank }, Bind { dialer: false, own_challenge: ch_b, peer_challenge: ch_a, listener_key: key_b, rank })
}

impl Pair {
    /// `a` dials `b` on connection `n`; `pa` is what `a` proved to `b`, `pb` what `b` proved to `a`.
    pub fn new(a: Side, b: Side, pa: Proven, pb: Proven) -> Pair {
        let mut p = Pair { a, b, ca: ConnId(1), cb: ConnId(ConnId::ACCEPTED | 1), delivered: 0, log: Vec::new() };
        p.connect(1, pa, pb);
        p
    }

    /// A new connection `n`, `a` dialing `b` (the earlier one closed).
    pub fn connect(&mut self, n: u64, pa: Proven, pb: Proven) {
        self.ca = ConnId(n);
        self.cb = ConnId(ConnId::ACCEPTED | n);
        let (ba, bb) = binds([0xa1 ^ n as u8; 32], [0xb2 ^ n as u8; 32], KEY_B);
        self.a.pipe.binds.insert(self.ca, (ba, pb));
        self.b.pipe.binds.insert(self.cb, (bb, pa));
        self.b.take(self.cb, Incoming::Proved);
        self.a.take(self.ca, Incoming::Proved);
    }

    /// Delivers every message both ways until none flows.
    pub fn run(&mut self) {
        loop {
            let (fa, fb) = (self.a.sent(), self.b.sent());
            if fa.is_empty() && fb.is_empty() {
                return;
            }
            for (c, m) in fa {
                if c == self.ca {
                    self.delivered += 1;
                    self.log.push((true, m.clone()));
                    self.b.take(self.cb, incoming(m));
                }
            }
            for (c, m) in fb {
                if c == self.cb {
                    self.delivered += 1;
                    self.log.push((false, m.clone()));
                    self.a.take(self.ca, incoming(m));
                }
            }
            assert!(self.delivered < 2_000, "opens storm");
        }
    }

    /// Both settle (a change of what they hold), then messages flow.
    pub fn settle(&mut self) {
        self.a.settle();
        self.b.settle();
        self.run();
    }

    pub fn close(&mut self) {
        self.a.closed(self.ca);
        self.b.closed(self.cb);
        self.a.sent();
        self.b.sent();
    }
}

/// The hostile side of one connection to an honest side: it sees what the honest side sent and
/// sends what it builds. `bind` is its own view of the connection.
pub struct Adv {
    pub bind: Bind,
    /// The honest side's connection.
    pub peer: ConnId,
    next: u32,
}

impl Adv {
    /// Adv dialed by honest `h` (`h` dialed), or dialing it; `ch_adv` its Hello challenge (it
    /// may copy the honest side's).
    pub fn connect(h: &mut Side, h_dialed: bool, ch_h: [u8; 32], ch_adv: [u8; 32], adv_proves: Proven) -> Adv {
        let key = [0x77; 32];
        let (hb, ab) = if h_dialed {
            let (x, y) = binds(ch_h, ch_adv, key);
            (x, y)
        } else {
            let (x, y) = binds(ch_adv, ch_h, key);
            (y, x)
        };
        let peer = if h_dialed { ConnId(9) } else { ConnId(ConnId::ACCEPTED | 9) };
        h.pipe.binds.insert(peer, (hb, adv_proves));
        h.take(peer, Incoming::Proved);
        Adv { bind: ab, peer, next: 0 }
    }

    pub fn id(&mut self) -> Id {
        self.next += 1;
        self.next | osis_proto::limits::TOP_BIT
    }

    /// Sends `m` to the honest side.
    pub fn send(&mut self, h: &mut Side, m: Msg) {
        h.take(self.peer, incoming(m));
    }

    /// Adv's Hit on match value `m` of S, as it would compute it (with the honest side's pair key
    /// unknown to it unless it holds the record: `r`).
    pub fn hit(&self, m: &[u8; 32], s: &Tid, r: &[u8; 32]) -> [u8; 32] {
        self.bind.hit(m, s, &beacon(m, s.as_bytes(), r))
    }
}

/// The pair key of a connection that keeps no record (spec/sync-opens.md §3).
pub fn unkept_r(b: &Bind) -> [u8; 32] {
    let (d, l) = if b.dialer { (b.own_challenge, b.peer_challenge) } else { (b.peer_challenge, b.own_challenge) };
    *osis_crypto::kdf::pair_key(&d, &l).expose()
}

/// The Shared answering request `id` among `sent`.
pub fn shared(sent: &[(ConnId, Msg)], id: Id) -> Option<Vec<SharedItem>> {
    sent.iter().find_map(|(_, m)| match m {
        Msg::Shared { id: i, items } if *i == id => Some(items.clone()),
        _ => None,
    })
}

/// Every message of a kind among `sent`.
pub fn of_kind(sent: &[(ConnId, Msg)], kind: u64) -> Vec<Msg> {
    sent.iter().filter(|(_, m)| m.kind() == kind).map(|(_, m)| m.clone()).collect()
}

impl Adv {
    /// Adv dials honest `h` and keeps no record (NoRecord): the set runs under the connection's
    /// own pair key, which Adv computes too. What `h` sent so far is returned.
    pub fn dials(h: &mut Side, proves: Proven, ch_adv: [u8; 32]) -> (Adv, Vec<(ConnId, Msg)>) {
        let mut a = Adv::connect(h, false, [0xc3; 32], ch_adv, proves);
        let id = osis_proto::limits::NO_RECORD_ID;
        a.send(h, Msg::NoRecord { id });
        let sent = h.sent();
        (a, sent)
    }

    /// The pair key of this connection (it keeps no record).
    pub fn r(&self) -> [u8; 32] {
        unkept_r(&self.bind)
    }

    /// Sends a whole filter showing match values `ms` of S.
    pub fn filter(&mut self, h: &mut Side, ms: &[[u8; 32]], s: &Tid) {
        let r = self.r();
        let bs: Vec<[u8; 32]> = ms.iter().map(|m| beacon(m, s.as_bytes(), &r)).collect();
        let f = osis_proto::filter::filter_width(bs.len());
        let mut v: Vec<u64> = bs.iter().map(|b| osis_proto::filter::beacon_value(b, f)).collect();
        v.sort_unstable();
        let gcs = osis_proto::filter::encode_gcs(&v, 0);
        let id = self.id();
        self.send(h, Msg::Beacons { id, generation: 1, base: None, f, lo: 0, hi: 1 << f, gcs, more: false });
    }

    /// Sends an Offer of `items`; the honest side's answers.
    pub fn offer(&mut self, h: &mut Side, items: Vec<osis_proto::OfferItem>) -> Vec<SharedItem> {
        let id = self.id();
        self.send(h, Msg::Offer { id, items });
        let sent = h.sent();
        shared(&sent, id).expect("an Offer is answered")
    }

    /// Names S's unit within the open of S with `class` (a Units push, spec/sync-opens.md §4
    /// Finding units), as a side does at its opening.
    pub fn name(&mut self, h: &mut Side, s: &Tid, class: osis_proto::SourceClass) {
        let unit = osis_proto::UnitItem { unit: osis_sync::types::unit_id(&unit(s)), class: Some(class), wanted: false, chain: Vec::new() };
        self.send(h, Msg::Units { tid: *s, kind: osis_proto::UnitsKind::Name, units: vec![unit], more: false });
    }

    /// Adv's Hit on match value `m` of S on this connection.
    pub fn hit_on(&self, m: &[u8; 32], s: &Tid) -> [u8; 32] {
        self.hit(m, s, &self.r())
    }

    /// The tag Adv answers a Hit on `m` with (computable by anyone holding `m`).
    pub fn tag_on(&self, m: &[u8; 32], s: &Tid) -> [u8; 32] {
        self.bind.tag(m, s, &beacon(m, s.as_bytes(), &self.r()))
    }
}

/// The values of every Beacons page among `sent`, with the last page's width.
pub fn filter_values(sent: &[(ConnId, Msg)]) -> (Vec<u64>, u8, Option<u64>) {
    let mut out = (Vec::new(), 0, None);
    for (_, m) in sent {
        if let Msg::Beacons { f, lo, hi, gcs, base, .. } = m {
            out.0.extend(osis_proto::filter::decode_gcs(gcs, *lo, *hi).unwrap());
            out.1 = *f;
            out.2 = *base;
        }
    }
    out
}
