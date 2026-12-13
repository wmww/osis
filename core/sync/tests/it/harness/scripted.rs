//! Opens between scripted peers (notes/sync-test-harness.md, hostile peers are scripted nodes):
//! honest sides run the product's `Opens` over a table of what they hold (`Table`, the
//! `opens::holds::Holds` seam) and a recording connection (`Pipe`, the `opens::Wire` seam); a
//! hostile side is a test script that reads what an honest side sent and sends any message it can
//! build with real keys and real crypto (`Adv`). Until the session and the engine's sync facade
//! are built, this is where opens' rules run end to end.

use osis_base::Tid;
use osis_blob::Unit;
use osis_crypto::kdf::{beacon, sync_proof};
use osis_crypto::{RoleKey, NodeRng, Secret32, SeededRng, SigningSecret, role_key, role_key_seed};
use osis_blob::HeadId;
use osis_proto::{Code, DepositItem, Flow, Id, Msg, SharedItem};
use osis_sync::opens::cred::{Bind, Shown, Tested};
use osis_sync::opens::holds::{Creds, Due, Holds, Naming};
use osis_sync::opens::{Ctx, Moved, Opens, Reported, Wire};
use osis_sync::session::{Incoming, Proven};
use osis_store::{MemoryBackend, MemoryRoot};
use osis_sync::Store;
use osis_sync::types::{ConnId, Credential, Holding, Position};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// One unit's keys at one head: what its sync secret derives.
#[derive(Clone)]
pub struct StepKeys {
    pub id: HeadId,
    pub sync: SigningSecret,
    pub proof: [u8; 32],
    /// The read proof of the read epoch of this head.
    pub read: [u8; 32],
}

impl StepKeys {
    /// Head `n` of a unit, its sync secret drawn from `seed` and `n`.
    pub fn new(seed: u8, n: u8) -> StepKeys {
        let secret = Secret32::from_bytes([seed ^ 0x5a, n, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
        let s = role_key_seed(RoleKey::Sync, &secret);
        let read = Secret32::from_bytes([seed ^ 0xa5, n, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2]);
        StepKeys { id: HeadId([seed.wrapping_add(n); 32]), sync: role_key(RoleKey::Sync, &secret), proof: sync_proof(&s), read: osis_crypto::kdf::read_proof(&read) }
    }

    pub fn pk(&self) -> [u8; 32] {
        self.sync.verifying_key().to_bytes()
    }
}

/// What a node reading S at head `step` holds, the secrets of `older` steps too: it shows and
/// tests the read proof and the sync proof of each, read proofs first, newest first (spec/sync-opens.md
/// §4 Admissible).
pub fn reader(step: &StepKeys, older: &[StepKeys]) -> Creds {
    let mut c = Creds { holding: Some(Holding::Read), read_head: vec![step.read], ..Creds::default() };
    for st in std::iter::once(step).chain(older) {
        c.shows.push(Shown::Read(st.read));
        c.tests.push(Tested::Read(st.read));
    }
    for st in std::iter::once(step).chain(older) {
        c.shows.push(Shown::Proof(st.proof, st.pk()));
        c.tests.push(Tested::Proof(st.proof, st.pk()));
    }
    c.step = Some(step.sync.clone());
    c.head = Some(step.pk());
    c
}

/// What a node keeping S in a blind store at head `head` holds: the product's own (`Creds::in_blind_store`).
pub fn store(head: &StepKeys) -> Creds {
    store_with(head, &[])
}

/// `store` holding the sync secrets of `older` steps of its path too.
pub fn store_with(head: &StepKeys, older: &[&StepKeys]) -> Creds {
    let keys = std::iter::once(head).chain(older.iter().copied()).map(|st| (st.sync.clone(), Secret32::from_bytes(st.proof))).collect();
    Creds::in_blind_store(&osis_sync::unread::UnreadCredentials { step: Some(head.id), keys, head: vec![head.pk()], claims: Vec::new() }, &[])
}

/// What a node keeping S in a blind store holds before any step is registered there, granted the sync
/// secrets of `steps` (newest first): the product's own, with no head.
pub fn store_no_head(steps: &[&StepKeys]) -> Creds {
    let keys = steps.iter().map(|st| (st.sync.clone(), Secret32::from_bytes(st.proof))).collect();
    Creds::in_blind_store(&osis_sync::unread::UnreadCredentials { step: None, keys, head: Vec::new(), claims: Vec::new() }, &[])
}

/// An honest side's view of what it holds (the `Holds` seam), set by the test.
pub struct Table {
    pub rng: SeededRng,
    pub creds: BTreeMap<Unit, Arc<Creds>>,
    due: BTreeSet<Unit>,
    /// Sharing points set apart from units (`set_point`), and the units they cover
    /// (`set_unit`); a unit set by `set` is its own thing's sharing point alone.
    pub points: BTreeMap<Tid, Arc<Creds>>,
    pub units: BTreeMap<Unit, Naming>,
    due_points: BTreeSet<Tid>,
    /// The epoch number of each credential's key (a sync key, a read proof, a claim's bound sync
    /// key) as held here (`Holds::outdated`); none: no epoch known.
    pub epochs: BTreeMap<[u8; 32], u8>,
    /// The heads Head answers gave (`Holds::hear_heads`).
    pub heard: BTreeMap<Unit, Vec<osis_blob::WireHead>>,
    /// What a unit's credentials become while a head of it is heard (as the engine computes its
    /// claim keys at a heard head), and what they go back to once none is (`heard_as`).
    pub at_heard: BTreeMap<Unit, (Creds, Creds)>,
    /// The units whose Head every peer is answered (`Holds::answers_head`).
    pub heads_answered: BTreeSet<Unit>,
    /// What the store answers a Deposit item it is handed (`Holds::deposit`).
    pub deposited: Code,
    /// The things this side wants (`Holds::wanted_moved`), and those opens was told of since it
    /// started (none: not asked yet).
    pub wanted: BTreeSet<Tid>,
    told_wanted: Option<BTreeSet<Tid>>,
    /// What peers found of wanted things, as opens set it (`Holds::set_found`).
    pub found: BTreeMap<Tid, Vec<Tid>>,
    /// Each thing's record chain up to its first sharing point (`Holds::chain`; none: the thing
    /// is one).
    pub chains: BTreeMap<Tid, Vec<Tid>>,
    /// Sharing points whose roster gives no peer a role (`Holds::holds_role`: every peer removed).
    pub removed: BTreeSet<Tid>,
    /// Per sharing point, what decides its superseding entries (`Holds::outdated`).
    pub marks: BTreeMap<Tid, [u8; 32]>,
}

impl Table {
    pub fn new(seed: u64) -> Table {
        Table { rng: SeededRng::from_u64(seed), creds: BTreeMap::new(), due: BTreeSet::new(), points: BTreeMap::new(), units: BTreeMap::new(), due_points: BTreeSet::new(), epochs: BTreeMap::new(), heard: BTreeMap::new(), at_heard: BTreeMap::new(), heads_answered: BTreeSet::new(), deposited: Code::DECLINED, wanted: BTreeSet::new(), told_wanted: None, found: BTreeMap::new(), chains: BTreeMap::new(), removed: BTreeSet::new(), marks: BTreeMap::new() }
    }

    /// S's credentials are now `c` (none: S left the sync set).
    pub fn set(&mut self, s: Unit, c: Option<Creds>) {
        match c {
            Some(c) => self.creds.insert(s, Arc::new(c)),
            None => self.creds.remove(&s),
        };
        self.due.insert(s);
    }

    /// Sharing point P's credentials are now `c` (none: P is followed no more).
    pub fn set_point(&mut self, p: Tid, c: Option<Creds>) {
        match c {
            Some(c) => self.points.insert(p, Arc::new(c)),
            None => self.points.remove(&p),
        };
        self.due_points.insert(p);
    }

    /// S is now held as `holding`, covered by each of `covering` at its role, for a stub peer by
    /// those at sync or above (none: S left the sync set).
    pub fn set_unit(&mut self, s: Unit, now: Option<(Holding, &[(Tid, osis_base::Role)])>) {
        match now {
            Some((holding, covering)) => self.units.insert(s, naming(holding, covering.iter().copied().collect())),
            None => self.units.remove(&s),
        };
        self.due.insert(s);
    }

    /// S's credentials are `with` while a head of it is heard, and `without` once none is.
    pub fn heard_as(&mut self, s: Unit, with: Creds, without: Creds) {
        self.at_heard.insert(s, (with, without));
    }

    /// Head of S is answered from now on (the public comes to hold a role on its thing).
    pub fn answer_head(&mut self, s: Unit) {
        self.heads_answered.insert(s);
        self.due.insert(s);
    }

    /// Held S is covered for a stub peer by `p` too (its thing holds sync or above on a thing `p`
    /// covers).
    pub fn cover_stub(&mut self, s: Unit, p: Tid) {
        let n = self.units.get_mut(&s).expect("S held");
        Arc::make_mut(&mut n.stub_covering).insert(p);
        self.due.insert(s);
    }

    /// Every unit held comes due again (a restart: the memos start over, and what was found,
    /// held in memory alone, is set again from the store).
    pub fn redue(&mut self) {
        self.told_wanted = None;
        self.found.clear();
        self.due.extend(self.creds.keys().copied());
        self.due.extend(self.units.keys().copied());
        self.due_points.extend(self.points.keys().copied());
    }

    /// The store's sync set as the table holds it.
    fn holdings(&self) -> BTreeMap<Unit, Holding> {
        let mut out: BTreeMap<Unit, Holding> = self.creds.iter().filter_map(|(s, c)| Some((*s, c.holding?))).collect();
        out.extend(self.units.iter().map(|(s, n)| (*s, n.holding)));
        out
    }
}

/// A unit's naming as `covering` gives it: covered for a stub peer by those at sync or above.
fn naming(holding: Holding, covering: BTreeMap<Tid, osis_base::Role>) -> Naming {
    let stub_covering = Arc::new(covering.keys().copied().collect());
    Naming { holding, covering: Arc::new(covering), stub_covering, public: false, point: false }
}

impl Holds for Table {
    fn rng(&mut self) -> &mut dyn NodeRng {
        &mut self.rng
    }
    fn due(&mut self) -> Due {
        let units: Vec<Unit> = std::mem::take(&mut self.due).into_iter().collect();
        let mut points: BTreeSet<Tid> = std::mem::take(&mut self.due_points);
        points.extend(units.iter().filter(|s| self.creds.contains_key(s) || !self.units.contains_key(s)).map(|s| s.tid));
        Due { points: points.into_iter().collect(), units }
    }
    // a unit set by `set` is its own thing's sharing point, covering itself alone
    fn creds(&mut self, p: &Tid) -> Option<Arc<Creds>> {
        if let Some(c) = self.points.get(p) {
            return Some(c.clone());
        }
        self.creds.iter().find(|(s, _)| s.tid == *p).map(|(_, c)| c.clone())
    }
    fn naming(&mut self, s: &Unit) -> Option<Naming> {
        let n = match self.units.get(s) {
            Some(n) => n.clone(),
            None => naming(self.creds.get(s)?.holding?, BTreeMap::from([(s.tid, osis_base::Role::Admin)])),
        };
        // the public holds a role on S's thing where Head of it is answered
        let public = s.kind == osis_blob::UnitKind::Thing && self.heads_answered.iter().any(|x| x.tid == s.tid);
        Some(Naming { public, ..n })
    }
    fn named(&mut self, proven: &Proven) -> osis_store::Named {
        proven.named.clone()
    }
    fn outdated(&mut self, p: &Tid, by: &Credential, bound: Option<[u8; 32]>) -> osis_sync::opens::CredEpoch {
        let (role, key) = match by {
            Credential::SyncProof(k) => (osis_base::Role::Sync, Some(*k)),
            Credential::ReadProof(m) => (osis_base::Role::Read, Some(*m)),
            Credential::ClaimKey(_) => (osis_base::Role::Sync, bound),
        };
        let at = key.and_then(|k| self.epochs.get(&k)).map(|n| (role, osis_crypto::Epoch::new(u64::from(*n), [*n; 32]).unwrap()));
        osis_sync::opens::CredEpoch { at, mark: at.and(self.marks.get(p).copied()).unwrap_or_default() }
    }
    fn deposit(&mut self, _item: &DepositItem) -> Code {
        self.deposited
    }
    fn hear_heads(&mut self, p: &Tid, heads: Vec<osis_blob::WireHead>) {
        let s = Unit::thing(*p);
        if let Some((with, without)) = self.at_heard.get(&s).cloned() {
            self.set(s, Some(if heads.is_empty() { without } else { with }));
        }
        self.heard.insert(s, heads);
    }
    fn answers_head(&mut self, p: &Tid, _proven: &Proven) -> bool {
        self.heads_answered.iter().any(|s| s.tid == *p)
    }
    fn holds_role(&mut self, p: &Tid, _proven: &Proven) -> bool {
        !self.removed.contains(p)
    }
    fn wanted_moved(&mut self) -> Vec<(Tid, bool)> {
        let told = self.told_wanted.take().unwrap_or_default();
        let mut out: Vec<(Tid, bool)> = self.wanted.difference(&told).map(|t| (*t, true)).collect();
        out.extend(told.difference(&self.wanted).map(|t| (*t, false)));
        self.told_wanted = Some(self.wanted.clone());
        out
    }
    fn chain(&mut self, t: &Tid) -> Vec<Tid> {
        self.chains.get(t).cloned().unwrap_or_default()
    }
    fn set_found(&mut self, t: Tid, chain: Option<Vec<Tid>>) {
        match chain {
            Some(c) => self.found.insert(t, c),
            None => self.found.remove(&t),
        };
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

/// A backup of a `Side` (`Side::backup`).
pub struct Backup {
    device: (MemoryBackend, MemoryRoot),
    creds: BTreeMap<Unit, Arc<Creds>>,
    points: BTreeMap<Tid, Arc<Creds>>,
    units: BTreeMap<Unit, Naming>,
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

    /// S's credentials are now `c` (`Table::set`), settled.
    pub fn set(&mut self, s: Unit, c: Option<Creds>) {
        self.table.set(s, c);
        self.settle();
    }

    /// Settles (the driver's settle round for opens): the store syncs what the table holds.
    pub fn settle(&mut self) {
        let want = self.table.holdings();
        let have: BTreeMap<Unit, Holding> = self.store.syncs();
        let moved: Vec<(Unit, Option<Holding>)> = have.keys().chain(want.keys()).filter(|s| have.get(s) != want.get(s)).map(|s| (*s, want.get(s).copied())).collect();
        self.stop(&moved);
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

    /// A backup of the node as it stands (`restore`): its device and what it holds.
    pub fn backup(&self) -> Backup {
        Backup { device: (self.device.0.copy(), self.device.1.copy()), creds: self.table.creds.clone(), points: self.table.points.clone(), units: self.table.units.clone() }
    }

    /// Restored from backup `b` and restarted, then holding what it held before the restore
    /// again: a restore brings back the whole node, so what the table holds past the backup is a
    /// change made after it (the store's notes of what it follows are of the backup's holdings).
    pub fn restore(&mut self, b: &Backup) {
        self.device = (b.device.0.copy(), b.device.1.copy());
        let now = (std::mem::replace(&mut self.table.creds, b.creds.clone()), std::mem::replace(&mut self.table.points, b.points.clone()), std::mem::replace(&mut self.table.units, b.units.clone()));
        self.restart();
        let t = &mut self.table;
        let was = (std::mem::replace(&mut t.creds, now.0), std::mem::replace(&mut t.points, now.1), std::mem::replace(&mut t.units, now.2));
        t.due.extend(was.0.into_keys().chain(was.2.into_keys()));
        t.due_points.extend(was.1.into_keys());
        t.redue();
        self.settle();
    }

    /// Takes one message and settles, then loses power before the step's end: opens' records of
    /// that step are not written (what the store took in the step stays), nothing it sent goes,
    /// and it restarts.
    pub fn crash_taking(&mut self, conn: ConnId, m: Incoming) {
        let mut ctx = Ctx { holds: &mut self.table, wire: &mut self.pipe, store: &mut self.store, mono: self.mono };
        self.opens.message(&mut ctx, conn, m, &mut self.moved);
        self.opens.tick(&mut ctx, &mut self.moved);
        self.restart();
    }

    /// Settles, then loses power before the step's end (`crash_taking`).
    pub fn crash_settling(&mut self) {
        let moved: Vec<(Unit, Option<Holding>)> = {
            let (want, have) = (self.table.holdings(), self.store.syncs());
            have.keys().chain(want.keys()).filter(|s| have.get(s) != want.get(s)).map(|s| (*s, want.get(s).copied())).collect()
        };
        self.stop(&moved);
        let mut ctx = Ctx { holds: &mut self.table, wire: &mut self.pipe, store: &mut self.store, mono: self.mono };
        self.opens.tick(&mut ctx, &mut self.moved);
        self.restart();
    }

    /// The store syncs what `moved` says, as the product's leave does it (`Leave::settle`): a unit
    /// that stops is shredded, then listed synced no more.
    fn stop(&mut self, moved: &[(Unit, Option<Holding>)]) {
        for (s, _) in moved.iter().filter(|(_, h)| h.is_none()) {
            self.store.shred(s).unwrap();
        }
        if !moved.is_empty() {
            self.store.set_holdings(moved).unwrap();
        }
    }

    /// Takes one message, then settles.
    pub fn take(&mut self, conn: ConnId, m: Incoming) {
        let mut ctx = Ctx { holds: &mut self.table, wire: &mut self.pipe, store: &mut self.store, mono: self.mono };
        self.opens.message(&mut ctx, conn, m, &mut self.moved);
        self.settle();
    }

    /// The peer reported position `pos` for S (streams' word).
    pub fn reported(&mut self, conn: ConnId, s: Unit, pos: Position) {
        self.opens.reported(Reported::Member(conn, s, Some((pos, pos.to_be_bytes().to_vec()))));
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

    pub fn open(&self, conn: ConnId, s: &Unit) -> bool {
        self.opens.members(conn).contains_key(s)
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
    /// What the honest side sent that `offer` read past: `find` answers its pages.
    skipped: Vec<(ConnId, Msg)>,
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
        Adv { bind: ab, peer, next: 0, skipped: Vec::new() }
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
    pub fn hit(&self, m: &[u8; 32], s: &Unit, r: &[u8; 32]) -> [u8; 32] {
        self.bind.hit(m, &s.tid, &beacon(m, s.tid.as_bytes(), r))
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
        Msg::Shared { id: i, items, .. } if *i == id => Some(items.clone()),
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
    pub fn filter(&mut self, h: &mut Side, ms: &[[u8; 32]], s: &Unit) {
        let r = self.r();
        let bs: Vec<[u8; 32]> = ms.iter().map(|m| beacon(m, s.tid.as_bytes(), &r)).collect();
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
        let answer = shared(&sent, id).expect("an Offer is answered");
        self.skipped.extend(sent);
        answer
    }

    /// Adv finds the units of its open of P with honest `h` (spec/sync-opens.md §4 Listing): a
    /// size at a round past any `h` began and past anything `h` may name, so `h` lists; each of
    /// `h`'s pages there answered sharing every unit at `class`.
    pub fn find(&mut self, h: &mut Side, p: Tid, class: osis_sync::types::SourceClass) {
        self.find_naming(h, p, Some(class));
    }

    /// `find`, Adv naming each unit `h` names at `class` (none: it names none of them).
    pub fn find_naming(&mut self, h: &mut Side, p: Tid, class: Option<osis_sync::types::SourceClass>) {
        self.next += 1;
        let round = 1000 + u64::from(self.next);
        // Adv states its open of P (spec/sync-opens.md §3 Statements), then its size
        self.send(h, Msg::Units { tid: p, kind: osis_proto::UnitsKind::Open, n: 1, round: 0, units: Vec::new(), more: false, at: None });
        self.send(h, Msg::Units { tid: p, kind: osis_proto::UnitsKind::Size, n: u64::MAX, round, units: Vec::new(), more: false, at: None });
        let mut sent = std::mem::take(&mut self.skipped);
        sent.extend(h.sent());
        for (_, m) in sent {
            match m {
                Msg::Units { tid, kind: osis_proto::UnitsKind::List | osis_proto::UnitsKind::Name, units, .. } if tid == p => {
                    let units = units.into_iter().filter_map(|(u, _)| Some((u, Some(class?)))).collect();
                    self.send(h, Msg::Units { tid: p, kind: osis_proto::UnitsKind::Answer, n: 0, round: 0, units, more: false, at: None });
                }
                Msg::Units { tid, kind: osis_proto::UnitsKind::Open, .. } if tid == p => {
                    self.send(h, Msg::Units { tid: p, kind: osis_proto::UnitsKind::Answer, n: 0, round: 0, units: Vec::new(), more: false, at: None });
                }
                _ => {}
            }
        }
    }

    /// Adv's Hit on match value `m` of S on this connection.
    pub fn hit_on(&self, m: &[u8; 32], s: &Unit) -> [u8; 32] {
        self.hit(m, s, &self.r())
    }

    /// The tag Adv answers a Hit on `m` with (computable by anyone holding `m`).
    pub fn tag_on(&self, m: &[u8; 32], s: &Unit) -> [u8; 32] {
        self.bind.tag(m, &s.tid, &beacon(m, s.tid.as_bytes(), &self.r()))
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
