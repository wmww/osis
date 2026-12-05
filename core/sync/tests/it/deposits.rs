//! Deposits (osis_sync::deposits): each rule's decision over plain values (`adds_delta`,
//! `to_clear`), and Deposit items out (`Offers`) over a real store and a `Net` that records what
//! is sent. One test per rule of spec/sync-deposits.md it implements.

use osis_base::memo::{Stamped, StampedSet};
use osis_base::{BlobId, Tid, Time};
use osis_blob::Unit;
use osis_crypto::{RoleKey, Secret32, SeededRng, SigningSecret, role_key};
use osis_engine::sync::{Holding, SyncSet};
use osis_blob::{Class, Prefix};
use osis_proto::{Code, Msg, OfferItem, SharedItem};
use osis_store::{MemoryBackend, MemoryRoot};
use osis_sync::Result;
use osis_sync::deposits::{Judge, Net, Offers, Judged, Promotion, Target, adds_delta};
use osis_sync::opens::Member;
use osis_sync::session::RequestId;
use osis_sync::store::Source;
use osis_sync::types::{ConnId, Credential, Entry, SourceClass};
use osis_sync::Store;
use std::collections::{BTreeMap, BTreeSet};

const T0: u64 = 1_000_000;
const THING: Tid = Tid::from_bytes([0x51; 15]);

/// A kept unit: deposits go to the sources keeping its thing unread.
fn unit_tid(i: u32) -> Unit {
    let mut b = [1u8; 15];
    b[..4].copy_from_slice(&i.to_le_bytes());
    Unit::kept(Tid::from_bytes(b))
}

fn conn(i: u64) -> ConnId {
    ConnId(i)
}

/// The deposit key of a unit whose sync secret is `n`'s.
fn deposit_key(n: u8) -> SigningSecret {
    role_key(RoleKey::Deposit, &Secret32::from_bytes([0xd0 ^ n; 32]))
}

/// A blob of `n` payload bytes with prefix expiry `expiry` (`tag` makes it distinct).
fn blob(tag: u64, n: usize, expiry: Option<u64>) -> (BlobId, Vec<u8>) {
    let mut rng = SeededRng::from_u64(tag ^ 0x5eed);
    let p = Prefix::new(Prefix::random_salt(&mut rng), expiry.map(Time), vec![]).unwrap();
    let (_, bytes) = osis_blob::frame(&p, &vec![tag as u8; n], &mut rng).unwrap();
    (osis_blob::blob_id(&bytes), bytes)
}

/// Peers as deposits sees them, and what it sent.
#[derive(Default)]
struct FakeNet {
    members: Stamped<(ConnId, Unit), Member>,
    generation: BTreeMap<ConnId, u64>,
    /// The kept record each connection holds (else the connection is its own source).
    rec: BTreeMap<ConnId, osis_sync::types::RecordId>,
    /// Connections whose digests agreed.
    agreed: StampedSet<ConnId>,
    next: RequestId,
    requests: Vec<(ConnId, RequestId, Msg)>,
    answers: Vec<(ConnId, RequestId, Msg)>,
}

impl FakeNet {
    fn conn_of(&self, src: Source) -> Option<ConnId> {
        match src {
            Source::Conn(c) => Some(c),
            Source::Record(r) => self.rec.iter().find(|(_, x)| **x == r).map(|(c, _)| *c),
        }
    }
}

impl Net for FakeNet {
    fn member(&self, conn: ConnId, s: &Unit) -> Option<Member> {
        self.members.get(&(conn, *s)).cloned()
    }
    fn agreed_on(&self, src: Source) -> Option<ConnId> {
        self.conn_of(src).filter(|c| self.agreed.contains(c))
    }
    fn members(&self, _: ConnId) -> Vec<(Unit, SourceClass)> {
        Vec::new()
    }
    fn filter_generation(&self, conn: ConnId) -> u64 {
        self.generation.get(&conn).copied().unwrap_or(0)
    }
    fn source(&self, conn: ConnId) -> Source {
        self.rec.get(&conn).map_or(Source::Conn(conn), |r| Source::Record(*r))
    }
    fn request(&mut self, conn: ConnId, m: Msg) -> Option<RequestId> {
        self.next += 1;
        self.requests.push((conn, self.next, m));
        Some(self.next)
    }
    fn answer(&mut self, conn: ConnId, id: RequestId, m: Msg) {
        self.answers.push((conn, id, m));
    }
}

/// Deposit items out over a real store: each S's deposit key from `keys` (its sync secret's number, a
/// stamped value as the engine's reads are).
struct T {
    net: FakeNet,
    store: Store,
    offers: Offers,
    keys: Stamped<Unit, u8>,
    now: u64,
}

struct FakeJudge<'a> {
    keys: &'a Stamped<Unit, u8>,
}

impl Judge for FakeJudge<'_> {
    fn deposit_key(&mut self, s: &Unit) -> Result<Option<SigningSecret>> {
        Ok(self.keys.get(s).map(|n| deposit_key(*n)))
    }
    fn head_deposit_key(&mut self, s: &Unit, _: &osis_sync::types::SrcHead) -> Result<Option<SigningSecret>> {
        self.deposit_key(s)
    }
    fn role_entry(&mut self, _: &Unit, _: &BlobId) -> bool {
        false
    }
}

impl T {
    fn new() -> T {
        let store = Store::open(Box::new(MemoryBackend::new()), Box::new(MemoryRoot::new()), Box::new(SeededRng::from_u64(7))).unwrap();
        T { net: FakeNet::default(), store, offers: Offers::default(), keys: Stamped::default(), now: T0 }
    }

    fn settle(&mut self) {
        let mut judge = FakeJudge { keys: &self.keys };
        for _ in 0..100 {
            if !self.offers.settle(osis_base::Mono(self.now), &self.store, &mut self.net, &mut judge).unwrap() {
                return;
            }
        }
        panic!("offers settle did not end");
    }

    fn advance(&mut self, ms: u64) {
        self.now += ms;
        self.settle();
    }

    fn hold(&mut self, ids: &[(Unit, Holding)]) {
        self.store.set_sync_set(&SyncSet { ids: ids.iter().map(|(s, h)| (*s, ([THING].into(), *h))).collect(), ..SyncSet::default() }).unwrap();
    }

    /// `c` proved, its digests agreed at once.
    fn connect(&mut self, c: ConnId) {
        self.net.agreed.insert(c);
        self.offers.connected(c);
        self.settle();
    }

    /// `c` connected, joining `s` as a store source.
    fn store_peer(&mut self, c: ConnId, s: Unit) {
        self.connect(c);
        self.join(c, s, SourceClass::Store);
    }

    /// `c` takes kept record `r`, its digests not agreed yet.
    fn take(&mut self, c: ConnId, r: osis_sync::types::RecordId) {
        self.net.rec.insert(c, r);
        self.offers.connected(c);
        self.offers.record_moved(c);
        self.settle();
    }

    fn agree(&mut self, c: ConnId) {
        self.net.agreed.insert(c);
        self.settle();
    }

    /// `c` takes kept record `r`, joins `s` as a store source and agrees.
    fn reconnect(&mut self, c: ConnId, r: osis_sync::types::RecordId, s: Unit) {
        self.take(c, r);
        self.join(c, s, SourceClass::Store);
        self.agree(c);
    }

    /// `c` ends, its record let go.
    fn close(&mut self, c: ConnId) {
        self.offers.closed(c);
        self.net.rec.remove(&c);
        self.net.agreed.remove(&c);
        self.settle();
    }

    fn join(&mut self, c: ConnId, s: Unit, class: SourceClass) {
        self.net.members.insert((c, s), Member { class, own: SourceClass::Reader, by: Credential::SyncProof([0; 32]), until: None });
        self.offers.joined(c, &s, &self.net);
        self.settle();
    }

    fn reply(&mut self, c: ConnId, id: RequestId, m: Msg) {
        self.offers.answered(osis_base::Mono(self.now), c, id, &m);
        self.settle();
    }

    /// An own deposit of `tag` under S, offered to `target`.
    fn deposit(&mut self, s: Unit, tag: u64, target: Target) -> BlobId {
        if !self.keys.contains_key(&s) {
            self.keys.insert(s, s.tid.as_bytes()[0]);
        }
        let expires = T0 + osis_base::format::ROLE_KEEP_MS;
        let (b, bytes) = blob(tag, 64, Some(expires));
        // an own deposit, or (on given connections) an entry stamped under another step
        let on = matches!(target, Target::On(_));
        let e = Entry { blob: b, wrap: [5; 57], stamp: on.then_some(osis_crypto::Signature([7; 64])), deposited: !on, own: true, role: false, class: Class::Durable, expires: Some(Time(expires)) };
        assert_eq!(self.store.log(&s, e, Some(bytes), None).unwrap(), Code::OK);
        self.offers.add(s, b, target);
        self.settle();
        b
    }

    /// The Deposit items sent so far: (connection, request, unit, blob).
    fn deposits_sent(&self) -> Vec<(ConnId, RequestId, osis_blob::UnitName, BlobId)> {
        self.net
            .requests
            .iter()
            .filter_map(|(c, id, m)| match m {
                Msg::Offer { items, .. } => match items.as_slice() {
                    [OfferItem::Deposit(d)] => Some((*c, *id, d.unit, osis_blob::blob_id(&d.blob))),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }

    fn shared(code: Code) -> Msg {
        Msg::Shared { id: 0, items: vec![SharedItem::code(code)] }
    }
}

// spec/sync-deposits.md §1 (sending): one unanswered Deposit item per connection; the next goes when
// it is answered.
#[test]
fn one_deposit_item_unanswered_per_connection_spec_sync_deposits_1() {
    let mut t = T::new();
    t.hold(&[(unit_tid(100), Holding::Read)]);
    for i in 0..3 {
        t.deposit(unit_tid(100), i, Target::Stores);
    }
    t.store_peer(conn(2), unit_tid(100));
    assert_eq!(t.deposits_sent().len(), 1);
    let (c, id, ..) = t.deposits_sent()[0];
    t.reply(c, id, T::shared(Code::OK));
    assert_eq!(t.deposits_sent().len(), 2);
}

// spec/sync-deposits.md §1 (refused for now): 4, 5 or 12 is no answer: the item is offered again
// after a back-off, never at once; one taken at that peer ends the back-off of the others of
// its unit there.
#[test]
fn refused_for_now_backs_off_spec_sync_deposits_1() {
    let mut t = T::new();
    t.hold(&[(unit_tid(100), Holding::Read)]);
    for i in 0..2 {
        t.deposit(unit_tid(100), i, Target::Stores);
    }
    t.store_peer(conn(2), unit_tid(100));
    let (c, id, s, first) = t.deposits_sent()[0];
    t.reply(c, id, T::shared(Code::DEPOSIT_BUDGET_FULL));
    let (_, id2, _, second) = t.deposits_sent()[1];
    assert!(second != first);
    t.reply(c, id2, T::shared(Code::RATE_LIMITED));
    assert_eq!(t.deposits_sent().len(), 2, "both backed off");
    t.advance(osis_sync::deposits::backoff_ms(0));
    let again = t.deposits_sent();
    assert_eq!(again.len(), 3, "the first again after its back-off");
    assert_eq!((again[2].2, again[2].3), (s, first));
    t.reply(c, again[2].1, T::shared(Code::OK));
    let last = t.deposits_sent();
    assert_eq!(last.len(), 4, "taken: the other's back-off ended at once");
    assert_eq!(last[3].3, second);
}

// spec/sync-opens.md §1 (Keep or close: a deposit to it may land): while one is out or backed
// off for now the connection is kept; one taken, or refused (14) until the next filter, keeps
// nothing.
#[test]
fn a_deposit_that_may_land_keeps_its_connection_spec_sync_opens_1() {
    for (code, may) in [(Code::RATE_LIMITED, true), (Code::DECLINED, false), (Code::OK, false)] {
        let mut t = T::new();
        t.hold(&[(unit_tid(100), Holding::Read)]);
        t.deposit(unit_tid(100), 1, Target::Stores);
        assert!(!t.offers.may_land(conn(2)), "not connected");
        t.store_peer(conn(2), unit_tid(100));
        let (c, id, ..) = t.deposits_sent()[0];
        assert!(t.offers.may_land(c), "out");
        t.reply(c, id, T::shared(code));
        assert_eq!(t.offers.may_land(c), may, "answered {code:?}");
    }
}

// spec/sync-deposits.md §1 (14): a refused item is sent again where signing again changes the
// signature (the deposit key moved), else not on that connection until the receiver's next
// filter arrives.
#[test]
fn refused_waits_for_filter_or_new_key_spec_sync_deposits_1() {
    let mut t = T::new();
    t.hold(&[(unit_tid(100), Holding::Read)]);
    t.deposit(unit_tid(100), 1, Target::Stores);
    t.store_peer(conn(2), unit_tid(100));
    let (c, id, ..) = t.deposits_sent()[0];
    t.reply(c, id, T::shared(Code::DECLINED));
    t.advance(60 * 60 * 1000);
    assert_eq!(t.deposits_sent().len(), 1, "not again on that connection");
    t.net.generation.insert(c, 1);
    t.settle();
    let sent = t.deposits_sent();
    assert_eq!(sent.len(), 2, "again at the next filter");
    t.reply(c, sent[1].1, T::shared(Code::DECLINED));
    t.keys.insert(unit_tid(100), 42);
    t.settle();
    assert_eq!(t.deposits_sent().len(), 3, "again at once under a new deposit key");
}

// spec/sync-deposits.md §1 (sending): an own deposit under a unit this node reads goes to each
// source keeping S unread until it answers, signed by S's deposit key, never to a reader (readers
// pull it); scenario eph-revert-reads: a body only a reader holds, deposited by it, reaches a node
// keeping S unread.
#[test]
fn own_deposit_offered_to_store_sources_only_spec_sync_deposits_1() {
    let mut t = T::new();
    let s = unit_tid(1);
    t.hold(&[(s, Holding::Read)]);
    t.connect(conn(1));
    t.join(conn(1), s, SourceClass::Reader);
    t.store_peer(conn(2), s);
    let b = t.deposit(s, 1, Target::Stores);
    let sent = t.deposits_sent();
    assert_eq!(sent.iter().map(|x| (x.0, x.3)).collect::<Vec<_>>(), vec![(conn(2), b)]);
    let Msg::Offer { items, .. } = &t.net.requests[0].2 else { panic!() };
    let [OfferItem::Deposit(d)] = items.as_slice() else { panic!() };
    let head = deposit_key(s.tid.as_bytes()[0]).verifying_key();
    assert!(osis_blob::verify_deposit(&head, &d.unit, &b, &d.wrap, &d.sig).is_ok());
    t.reply(conn(2), sent[0].1, T::shared(Code::OK));
    assert_eq!(t.deposits_sent().len(), 1, "answered: done there");
}

// spec/sync-deposits.md §1 (sending: an entry given to a source as a Deposit item of itself, on
// that source's connections while owed), spec/sync-store.md §6 (Taking a stamped entry: a stamp
// under a superseded write key goes as a deposit): a stamped entry offered on one connection
// goes there alone, signed with the step's deposit key, stays through a refusal for now, and is
// done there once taken; a connection ending lets it go.
#[test]
fn an_entry_offered_on_a_connection_goes_there_alone_spec_sync_deposits_1() {
    let mut t = T::new();
    let s = unit_tid(1);
    t.hold(&[(s, Holding::Read)]);
    for c in [conn(1), conn(2)] {
        t.store_peer(c, s);
    }
    let head: osis_sync::types::SrcHead = Default::default();
    let b = t.deposit(s, 1, Target::On([(conn(2), head.clone())].into()));
    let sent = t.deposits_sent();
    assert_eq!(sent.iter().map(|x| (x.0, x.3)).collect::<Vec<_>>(), vec![(conn(2), b)], "on its connection alone");
    t.reply(conn(2), sent[0].1, T::shared(Code::DEPOSIT_BUDGET_FULL));
    t.advance(osis_sync::deposits::BACKOFF_MIN_MS);
    let sent = t.deposits_sent();
    assert_eq!(sent.len(), 2, "again past the back-off");
    t.reply(conn(2), sent[1].1, T::shared(Code::OK));
    t.advance(osis_sync::deposits::BACKOFF_MAX_MS);
    assert_eq!(t.deposits_sent().len(), 2, "taken: done there");
    // offered again on a connection that then ends: gone with it
    let b2 = t.deposit(s, 2, Target::On([(conn(1), head)].into()));
    assert_eq!(t.deposits_sent().last().map(|x| (x.0, x.3)), Some((conn(1), b2)));
    t.offers.closed(conn(1));
    t.store_peer(conn(1), s);
    assert_eq!(t.deposits_sent().len(), 3, "not again on a new connection: read offers it again there");
}

/// A blob as a promoter judges it: the parts it opened and checked, its other sections by
/// their bytes (one byte each, as a digest).
fn opened(parts: &[usize], sealed: &[u8]) -> Judged {
    Judged { parts: parts.iter().copied().collect(), sealed: sealed.iter().map(|b| [*b; 32]).collect() }
}

// spec/sync-deposits.md §2 (by its bytes alone): a writer that cannot open B's section holds a
// stamped forgery of the commit (its checked part 0, junk where B's section goes); the genuine
// deposit holds the same checked part and B's section by bytes it does not hold stamped, so it is
// no duplicate and is promoted beside the forgery; one byte-identical to a stamped entry's is not.
#[test]
fn genuine_deposit_promoted_beside_stamped_forgery_spec_sync_deposits_2() {
    let need: BTreeSet<usize> = [0, 1].into();
    let forgery = opened(&[0], &[9]);
    assert!(adds_delta(&need, &opened(&[0], &[1]), std::slice::from_ref(&forgery)), "the genuine deposit");
    assert!(!adds_delta(&need, &opened(&[0], &[9]), std::slice::from_ref(&forgery)), "byte-identical to the stamped one");
    assert!(!adds_delta(&need, &opened(&[0], &[]), std::slice::from_ref(&forgery)), "nothing unopened: a copy of part 0");
    // a stamped entry holding no needed part (a certificate copy) takes no bytes-only slot
    let copy = opened(&[5], &[]);
    assert!(adds_delta(&need, &opened(&[0], &[1]), &[forgery.clone(), copy]), "a certificate copy beside the forgery shuts nothing out");
}

// spec/sync-hostile.md §2 (promotes one more deposit of the commit by its bytes alone): a forger depositing N variants of a commit
// (each with other junk) gets at most one promoted beside the stamped entries while one stands;
// the rest stay deposits. A writer that opens B judges the genuine deposit by its part 1, which
// no stamped variant holds, and promotes it: the slot starves it only until such a writer acts.
#[test]
fn forger_variants_hold_one_slot_until_an_opener_promotes_spec_sync_hostile_2() {
    let need: BTreeSet<usize> = [0, 1].into();
    // as a writer that cannot open B judges them: the forgery stamped first, one variant
    // promoted, every later one (the genuine deposit too) waits
    let mut stamped = vec![opened(&[0], &[100])];
    let mut promoted = 0;
    for v in 101..=110u8 {
        if adds_delta(&need, &opened(&[0], &[v]), &stamped) {
            stamped.push(opened(&[0], &[v]));
            promoted += 1;
        }
    }
    assert_eq!(promoted, 1, "one bytes-only promotion while it stands");
    assert!(!adds_delta(&need, &opened(&[0], &[1]), &stamped), "the genuine deposit waits");
    // a writer of S that opens B: the forged sections do not open under B's secrets (junk), the
    // genuine one opens and checks
    let at_opener = [opened(&[0], &[100]), opened(&[0], &[101])];
    assert!(adds_delta(&need, &opened(&[0, 1], &[]), &at_opener), "the genuine deposit adds part 1");
}

// spec/sync-deposits.md §2 (promotion): one stamped copy per delta, however many encryptions are
// deposited: a deposit adds a delta only by a part S must hold that no stamped entry of the
// commit holds.
#[test]
fn one_stamped_copy_per_delta_spec_sync_deposits_2() {
    let need: BTreeSet<usize> = [0, 1].into();
    let stamped = [opened(&[0], &[])];
    assert!(!adds_delta(&need, &opened(&[0], &[]), &stamped), "a second copy of part 0");
    assert!(!adds_delta(&need, &opened(&[0, 2], &[]), &stamped), "part 2 is no part S must hold");
    assert!(adds_delta(&need, &opened(&[0, 1], &[]), &stamped), "part 1 not held stamped");
    assert!(adds_delta(&need, &opened(&[0], &[]), &[]), "the first copy");
}

// spec/sync-deposits.md §2 (promotion), §1 (what a node must log under S and cannot stamp, it
// deposits), spec/sync-store.md §6 (a stamped entry of a deposited entry's blob ID replaces it):
// node 0 (admin) rotates S's write secret leaving node 2 (a writer) out, and goes off; node 2,
// standing at the new head with no write key for it, writes: its entry goes to node 1 (keeping S
// unread) deposited. Node 0 comes back beside node 1 alone: it takes the deposit and promotes it
// (stamped in its store under the new head), and node 1 takes the stamped entry in place of the
// deposit (what readers pull).
#[ignore = "step 3 piece 1 (notes/dependence-proposal.md Build order): a contact link's redeem stays pending (its join is never held at a source of K's unit)"]
#[test]
fn a_writer_promotes_a_deposit_spec_sync_deposits_2() {
    use crate::harness::history::{Gives, three, value_ak};
    use osis_base::{Role, Value};
    use osis_engine::Mutation;
    let (mut w, t, s) = three(Gives::Writes, 1);
    // node 1 keeps the thing unread: the nodes share its kept unit
    let s = Unit::kept(s);
    assert_eq!(w.engine(1).sync_holder(&s).unwrap(), Some(([t].into(), Holding::Unread)));
    w.power_off(2);
    let a2 = w.node(2).account.unwrap();
    w.write(0, |e| e.rotate_leaving_out(&t, &[Role::Write], &[a2])).unwrap().expect("a rotation");
    w.run();
    let head = w.store(1).head(&s).unwrap().map(|h| h.id());
    w.power_off(0);
    w.power_on(2);
    w.run();
    assert_eq!(w.store(2).head(&s).unwrap().map(|h| h.id()), head, "node 2 stands at the new head");
    let c = w.write(2, |e| {
        let mut m = Mutation::new();
        m.set(t, &value_ak(), &Value::Int(7)).unwrap();
        e.commit(m).unwrap().unwrap()
    });
    w.run();
    let blobs: Vec<BlobId> = w.engine(2).commit_blobs(&c).unwrap().iter().copied().collect();
    let entry = |w: &crate::harness::World, i: usize| blobs.iter().find_map(|b| w.store(i).entry(&s, b).unwrap());
    assert!(entry(&w, 1).is_some_and(|e| e.deposited), "deposited at node 1: {:?}", entry(&w, 1));
    w.power_off(2);
    w.power_on(0);
    w.run();
    assert!(w.engine(0).holds_commit(&c), "node 0 took it from the deposit");
    assert!(entry(&w, 0).is_some_and(|e| e.stamp.is_some() && !e.deposited), "node 0 promoted it: {:?}", entry(&w, 0));
    assert!(entry(&w, 1).is_some_and(|e| e.stamp.is_some() && !e.deposited), "node 1 holds it stamped: {:?}", entry(&w, 1));
    // the commit's evidence under S decides (`deposits::promotion`): with node 0's entries of an
    // evidence commit S carries gone, the entry waits; logged again, it is promoted
    let b = blobs.iter().copied().find(|b| w.store(0).entry(&s, b).unwrap().is_some()).expect("node 0's entry");
    let mut st = w.store(0).clone();
    let promotion = |w: &mut crate::harness::World| {
        let st = w.store(0).clone();
        osis_sync::deposits::promotion(w.engine(0), &st, &s, &c, &b).unwrap()
    };
    assert_eq!(promotion(&mut w), Promotion::Yes);
    let osis_engine::sync::Promote::Yes { evidence: ev } = w.engine(0).promotable(&s, &c).unwrap() else { panic!("promotable") };
    let cc = *ev.commits.keys().find(|x| w.engine(0).sync_bodies(x).unwrap().keys().any(|k| k.0 == s)).expect("an evidence commit S carries");
    let mut gone = Vec::new();
    for x in w.engine(0).commit_blobs(&cc).unwrap().iter() {
        if let Some(e) = st.entry(&s, x).unwrap() {
            gone.push((e, w.bytes(0, x)));
            st.unlog_entry(&s, x).unwrap();
        }
    }
    assert!(!gone.is_empty());
    assert_eq!(promotion(&mut w), Promotion::Wait, "the evidence is not under S");
    for (e, bytes) in gone {
        st.log(&s, e, bytes, None).unwrap();
    }
    assert_eq!(promotion(&mut w), Promotion::Yes, "the evidence under S again"
);
}

/// Node 1 (keeping S unread) goes away from both others, back once, and away again. With
/// `removed`, node 0 removes node 1 from the thing, and node 2 hears of it. Then node 2 (a writer
/// left out of S's next rotation, standing at its head) writes with node 0 off: its entry is
/// deposited, owed to the sources keeping S unread. The Deposit items node 2 sends as node 1 is
/// back (node 2 withholds its entries from every stream, so nothing promotes the deposit). The
/// setup up to node 1 away again is built once per process (`fixture_with`).
fn deposit_items_to_a_peer_back(removed: bool) -> u64 {
    use crate::harness::history::{Gives, three, value_ak};
    use osis_base::{Role, Value};
    use osis_engine::Mutation;
    let (mut w, (t, s)) = crate::harness::fixture_with("deposits away and back", || {
        let (mut w, t, s) = three(Gives::Writes, 1);
        // node 1 keeps the thing unread: the nodes share its kept unit
        let s = Unit::kept(s);
        w.cap = crate::harness::WIDE_CAP;
        w.partition(0, 1);
        w.partition(1, 2);
        w.advance(1000);
        w.rejoin(0, 1);
        w.rejoin(1, 2);
        w.advance(30_000);
        w.partition(0, 1);
        w.partition(1, 2);
        (w, (t, s))
    });
    if removed {
        let _ = crate::harness::play(&mut w, &[crate::harness::Step::Remove(0, 0, crate::harness::history::Holder::Node(1))], String::new());
        w.run();
    }
    let a2 = w.node(2).account.unwrap();
    w.power_off(2);
    w.write(0, |e| e.rotate_leaving_out(&t, &[Role::Write], &[a2])).unwrap().expect("a rotation");
    w.run();
    w.power_on(2);
    w.run();
    assert_eq!(w.store(2).head(&s).unwrap().map(|h| h.id()), w.store(0).head(&s).unwrap().map(|h| h.id()), "node 2 stands at the new head");
    w.lie(2, Some(crate::harness::lies::Lie::Withhold));
    w.power_off(0);
    let c = w.write(2, |e| {
        let mut m = Mutation::new();
        m.set(t, &value_ak(), &Value::Int(7)).unwrap();
        e.commit(m).unwrap().unwrap()
    });
    w.run();
    let blobs: Vec<BlobId> = w.engine(2).commit_blobs(&c).unwrap().iter().copied().collect();
    assert!(blobs.iter().any(|b| w.store(2).entry(&s, b).unwrap().is_some_and(|e| e.deposited)), "deposited");
    osis_base::costs::take();
    w.rejoin(1, 2);
    w.advance(30_000);
    assert!(w.links_of(2).iter().any(|(_, j)| *j == 1), "they met again");
    osis_base::costs::take().into_iter().filter(|(k, ..)| *k == "deposits: deposit item sent").map(|(.., n)| n).sum()
}

// spec/sync-deposits.md §1 (Sending: to each source of S keeping S unread), spec/sync-opens.md §6
// (ended: judged in the step that applies the change, whether connected or not): a deposit owed to a
// node keeping S unread goes there as it is back; written after that node's role ended while it
// was away, it goes nowhere.
#[ignore = "step 3 piece 1 (notes/dependence-proposal.md Build order): a contact link's redeem stays pending (its join is never held at a source of K's unit)"]
#[test]
fn a_deposit_after_a_removal_while_away_goes_nowhere_spec_sync_deposits_1() {
    assert!(deposit_items_to_a_peer_back(false) >= 1, "owed: it goes as the peer is back");
    assert_eq!(deposit_items_to_a_peer_back(true), 0, "removed while away: nothing goes");
}

// spec/sync-deposits.md §2 Clearing deposits: a reader flooding a store with deposits nobody can
// act on (junk with no expiry or one far off, a blob past the byte bound) leaves at most
// `DEPOSITS_WAITING` entries and `DEPOSITS_WAITING_BYTES` bytes, whatever the flood's size: those
// with no expiry go first, then earliest to expire; under the bounds nothing goes.
#[test]
fn a_deposit_flood_leaves_the_bounds_spec_sync_deposits_2() {
    use osis_base::format::{DEPOSITS_WAITING, DEPOSITS_WAITING_BYTES};
    let blob_of = |i: usize| {
        let mut b = [0u8; 32];
        b[..8].copy_from_slice(&(i as u64).to_be_bytes());
        BlobId(b)
    };
    let entry = |i: usize, expires: Option<u64>| Entry { blob: blob_of(i), wrap: [0; osis_crypto::WRAP_LEN], stamp: None, deposited: true, own: false, role: false, class: Class::Durable, expires: expires.map(Time) };
    let under: Vec<(Entry, u64)> = (0..DEPOSITS_WAITING).map(|i| (entry(i, None), 1)).collect();
    assert!(osis_sync::deposits::to_clear(under).is_empty(), "under the bounds nothing goes");
    for flood in [DEPOSITS_WAITING + 1, 10 * DEPOSITS_WAITING] {
        // every third has no expiry; one blob alone past the byte bound, the first to expire
        let mut idle: Vec<(Entry, u64)> = (0..flood).map(|i| (entry(i, (i % 3 != 0).then_some(T0 + i as u64)), 1_000)).collect();
        idle.push((entry(flood, Some(T0)), DEPOSITS_WAITING_BYTES as u64 + 1));
        let gone: BTreeSet<BlobId> = osis_sync::deposits::to_clear(idle.clone()).into_iter().collect();
        let kept: Vec<&(Entry, u64)> = idle.iter().filter(|(e, _)| !gone.contains(&e.blob)).collect();
        assert!(kept.len() <= DEPOSITS_WAITING, "{flood}: {} kept", kept.len());
        assert!(kept.iter().map(|(_, n)| *n).sum::<u64>() <= DEPOSITS_WAITING_BYTES as u64, "{flood}: bytes kept");
        let latest_gone = idle.iter().filter(|(e, _)| gone.contains(&e.blob)).filter_map(|(e, _)| e.expires).max();
        assert!(kept.iter().all(|(e, _)| e.expires.is_some() && e.expires >= latest_gone), "{flood}: no expiry first, then earliest");
    }
}

// spec/sync-deposits.md §1 (Sending: to each source of S keeping S unread until that source takes
// it there, on each connection), spec/sync-opens.md §3 (Agreement: nothing of S before the
// digests agree): an own deposit goes on a connection of the record only once its digests agreed
// there; unanswered as its connection ends, it goes on the next; taken (answered 0), it goes
// again on the next connection all the same until it is moot (stamped): the store that took it
// may have lost it since (a restart, S shredded and synced again), and nothing it shows says so.
// Refused for now, it is backed off on that connection, and goes at once on the next.
#[test]
fn an_offer_goes_once_agreed_on_each_connection_until_moot_spec_sync_deposits_1() {
    let mut t = T::new();
    let s = unit_tid(1);
    let r = [7; 16];
    let sent_of = |t: &T, from: usize| t.deposits_sent().iter().skip(from).map(|x| (x.0, x.3)).collect::<Vec<_>>();
    t.hold(&[(s, Holding::Read)]);
    t.take(conn(1), r);
    t.join(conn(1), s, SourceClass::Store);
    let b = t.deposit(s, 1, Target::Stores);
    assert!(t.deposits_sent().is_empty(), "taken, the digests not agreed: nothing goes");
    t.agree(conn(1));
    assert_eq!(sent_of(&t, 0), vec![(conn(1), b)], "agreed: it goes");
    // unanswered as the connection ends: carried out on the next
    t.close(conn(1));
    t.reconnect(conn(2), r, s);
    assert_eq!(sent_of(&t, 1), vec![(conn(2), b)], "carried out on the next connection");
    let id = t.deposits_sent()[1].1;
    t.reply(conn(2), id, T::shared(Code::OK));
    assert_eq!(t.deposits_sent().len(), 2, "taken: done on that connection");
    // the store may lose it while away: offered again on its next connection
    t.close(conn(2));
    t.reconnect(conn(3), r, s);
    assert_eq!(sent_of(&t, 2), vec![(conn(3), b)], "taken before: offered again at a reconnect until moot");
    let id = t.deposits_sent()[2].1;
    t.reply(conn(3), id, T::shared(Code::OK));
    // refused for now: backed off on that connection, again at once on the next
    let b2 = t.deposit(s, 2, Target::Stores);
    assert_eq!(sent_of(&t, 3), vec![(conn(3), b2)]);
    let id = t.deposits_sent()[3].1;
    t.reply(conn(3), id, T::shared(Code::DEPOSIT_BUDGET_FULL));
    assert_eq!(t.deposits_sent().len(), 4, "backed off there");
    // stamped: moot, offered nowhere again
    t.offers.remove(&s, &b);
    t.close(conn(3));
    t.reconnect(conn(4), r, s);
    assert_eq!(sent_of(&t, 4), vec![(conn(4), b2)], "refused: offered again on the next connection; the moot one not");
}

// spec/sync-deposits.md §1 (one unanswered Deposit item per connection), spec/sync.md §2 (work in
// proportion to change): a peer that never answers costs one item out per connection and holds
// nothing across its reconnects: at n and 10n own deposits alike.
#[test]
fn a_peer_never_answering_holds_nothing_across_reconnects_spec_sync_deposits_1() {
    for n in [3u64, 30] {
        let mut t = T::new();
        let s = unit_tid(1);
        t.hold(&[(s, Holding::Read)]);
        for i in 0..n {
            t.deposit(s, 1 + i, Target::Stores);
        }
        for c in 1..10 {
            t.reconnect(conn(c), [7; 16], s);
            t.close(conn(c));
            assert_eq!(t.offers.held(), 0, "nothing kept of a connection gone");
        }
        assert_eq!(t.deposits_sent().len(), 9, "one item out per connection");
    }
}

// spec/sync-store.md §6 (A store moves), notes/dependence-proposal.md; interim (a step counts): two admin nodes of one account (0
// and 2), apart, each rotate S's sync secret and step S, so the store of a sync grantee of another
// account (node 1, keeping S unread, boxed by both) stands on a sibling (A) the recorded path
// does not take; node 2's later step (C, removing node 1) lists past the other sibling (B) only.
// Healed, node 1 judges the removal from the role entries it holds and holds nothing of S.
#[ignore = "step 3 piece 1 (notes/dependence-proposal.md Build order): a contact link's redeem stays pending (its join is never held at a source of K's unit)"]
#[test]
fn a_store_on_a_losing_sibling_step_is_moved_on_spec_sync_store_6() {
    use osis_base::Role;

    let (mut w, (t, s)) = sibling_world();
    // node 0 rotates sync and steps (A): node 1 is moved to A
    w.write(0, |e| e.rotate_leaving_out(&t, &[Role::Sync], &[]).unwrap().expect("a rotation"));
    w.run();
    let a = w.store(1).head(&s).unwrap().map(|h| h.id());
    assert_eq!(a, w.store(0).head(&s).unwrap().map(|h| h.id()), "node 1 is moved to node 0's step");
    // node 2, apart, rotates sync too: it steps a sibling (B)
    w.write(2, |e| e.rotate_leaving_out(&t, &[Role::Sync], &[]).unwrap().expect("a rotation"));
    w.run();
    let b = w.store(2).head(&s).unwrap().map(|h| h.id());
    assert!(b.is_some() && b != a, "node 2 stepped a sibling");
    // node 2 removes node 1 (C, a child of B)
    let removal = osis_engine::flows::grants::Lowering { holder: w.node(1).account.unwrap(), new: None, retain: None };
    w.write(2, |e| e.lower(&t, &removal).unwrap());
    w.run();
    w.heal();
    w.run();
    let head = w.store(0).head(&s).unwrap().map(|h| h.id());
    assert_eq!(head, w.store(2).head(&s).unwrap().map(|h| h.id()), "the readers record one head");
    assert_ne!(head, b, "past B");
    let _ = crate::harness::play(&mut w, &[crate::harness::script::Write(2, 0), crate::harness::script::Run], String::new());
    assert!(w.store(1).entries(&s).unwrap().is_empty(), "removed, node 1 holds nothing of S");
}

/// The losing-sibling setup: node 2 has made thing t (unit S) and node 1's account holds sync
/// on it, told, node 1 keeping S unread; then nodes 0 and 1 are apart from node 2. Built once per
/// process (`fixture_with`).
fn sibling_world() -> (crate::harness::World, (osis_base::Tid, Unit)) {
    use crate::harness::history::world_of;
    use crate::harness::script::{Grant, New, Run, Strong, Syncs, Write};
    crate::harness::fixture_with("deposits losing sibling", || {
        let mut w = world_of(0, 2, 3);
        let _ = crate::harness::play(&mut w, &[New(2), Run, Strong(1, None, 0), Write(2, 0), Grant(0, 0, 1, Syncs), Run], String::new());
        let t = w.history.things[0].0;
        let s = Unit::kept(w.engine(0).unit_tid_of(&t).unwrap().unwrap());
        assert_eq!(w.engine(1).sync_holder(&s).unwrap().map(|x| x.1), Some(Holding::Unread), "node 1 keeps S unread");
        assert!(!w.store(1).entries(&s).unwrap().is_empty(), "and holds its entries");
        w.partition(0, 2);
        w.partition(1, 2);
        w.flush();
        (w, (t, s))
    })
}

// spec/sync-opens.md §6 (ended: its `until` at a reader), (notes/dependence-proposal.md; interim: a step
// waits on the rotations of the epochs it registers): node 0 removes node 1's sync grant and
// rotates the admin secret before it steps, so one step registers both and the admin rotation is
// logged past the removal. Node 1, ended there, is still served what that step waits on: it
// judges its removal and holds nothing of S.
#[ignore = "step 3 piece 1 (notes/dependence-proposal.md Build order): a contact link's redeem stays pending (its join is never held at a source of K's unit)"]
#[test]
fn a_removed_store_is_moved_past_a_step_rotating_more_than_its_removal_spec_sync_opens_6() {
    let (mut w, (t, s)) = sibling_world();
    let removal = osis_engine::flows::grants::Lowering { holder: w.node(1).account.unwrap(), new: None, retain: None };
    w.write(0, |e| {
        e.lower(&t, &removal).unwrap();
        e.rotate_leaving_out(&t, &[osis_base::Role::Admin], &[]).unwrap().expect("an admin rotation");
    });
    w.run();
    assert!(w.store(1).entries(&s).unwrap().is_empty(), "removed, node 1 holds nothing of S");
}

// notes/dependence-proposal.md; interim (a step counts by a valid `sync.0` write recording it), spec/sync-store.md §6: node 0
// makes T and gives node 2's account admin and node 1's sync (node 1 keeps S unread). Apart from
// node 0, node 2 steps S twice (rotating sync), the second time after node 0 removed it. Joined
// to node 1 alone, which holds the removal, node 2's steps count there for nothing: node 1 stays
// on node 0's head. Without the removal (the control), node 1 is moved to node 2's deeper step.
#[ignore = "step 3 piece 1 (notes/dependence-proposal.md Build order): a contact link's redeem stays pending (its join is never held at a source of K's unit)"]
#[test]
fn a_removed_admins_step_moves_no_store_holding_the_removal_spec_sync_store_6() {
    use crate::harness::history::world_of;
    use crate::harness::script::{Grant, New, Run, Syncs, Write, Writes};
    use osis_base::Role;
    for removed in [true, false] {
        let mut w = world_of(0, 3, 3);
        let _ = crate::harness::play(&mut w, &[New(0), Run, Write(0, 0), Grant(0, 0, 1, Syncs), Grant(0, 0, 2, Writes), Run], String::new());
        let t = w.history.things[0].0;
        let s = Unit::kept(w.engine(0).unit_tid_of(&t).unwrap().unwrap());
        let c = w.node(2).account.unwrap();
        w.write(0, |e| e.grant(&t, &c, &crate::harness::grant(Role::Admin))).unwrap();
        w.run();
        assert_eq!(w.engine(1).sync_holder(&s).unwrap().map(|x| x.1), Some(Holding::Unread), "node 1 keeps S unread");
        w.partition(0, 2);
        w.partition(1, 2);
        w.flush();
        // node 2 steps once while still admin
        w.write(2, |e| e.rotate_leaving_out(&t, &[Role::Sync], &[]).unwrap().expect("a rotation"));
        w.run();
        if removed {
            w.write(0, |e| e.lower(&t, &osis_engine::flows::grants::Lowering { holder: c, new: None, retain: None })).unwrap();
        }
        w.run();
        let ours = w.store(0).head(&s).unwrap().map(|h| h.id());
        assert_eq!(w.store(1).head(&s).unwrap().map(|h| h.id()), ours, "node 1 on node 0's head");
        // node 2, unaware, steps again: two deeper than the head node 1 shares with node 0
        w.write(2, |e| e.rotate_leaving_out(&t, &[Role::Sync], &[]).unwrap().expect("a rotation"));
        w.run();
        let theirs = w.store(2).head(&s).unwrap().map(|h| h.id());
        assert_ne!(theirs, ours);
        w.rejoin(1, 2);
        w.run();
        let head = w.store(1).head(&s).unwrap().map(|h| h.id());
        if removed {
            assert_eq!(head, ours, "a removed admin's steps move no store holding the removal");
        } else {
            assert_eq!(head, theirs, "control: an admin's deeper step moves the store");
        }
    }
}

// spec/sync-store.md §6 (Role entries: taken on their own
// signature): nodes 1 and 2 hold sync on node 0's T (both keep S unread). Node 2 off, node 0 steps
// S; node 1 is moved. The one reader off, node 2 back: node 1 moves it to the new step (fails where a source serves an older-step store nothing recording
// the later steps, or a store takes role entries on a stamp alone).
#[ignore = "step 3 piece 1 (notes/dependence-proposal.md Build order): a contact link's redeem stays pending (its join is never held at a source of K's unit)"]
#[test]
fn a_store_behind_is_moved_by_another_store_with_no_reader_online_spec_sync_store_6() {
    use crate::harness::history::world_of;
    use crate::harness::script::{Grant, New, Run, Syncs, Write};
    use osis_base::Role;
    let mut w = world_of(0, 3, 3);
    let _ = crate::harness::play(&mut w, &[New(0), Run, Write(0, 0), Grant(0, 0, 1, Syncs), Grant(0, 0, 2, Syncs), Run], String::new());
    let t = w.history.things[0].0;
    let s = Unit::kept(w.engine(0).unit_tid_of(&t).unwrap().unwrap());
    for i in [1, 2] {
        assert_eq!(w.engine(i).sync_holder(&s).unwrap().map(|x| x.1), Some(Holding::Unread), "node {i} keeps S unread");
    }
    let before = w.store(0).head(&s).unwrap().map(|h| h.id());
    assert_eq!(w.store(2).head(&s).unwrap().map(|h| h.id()), before);
    w.power_off(2);
    w.write(0, |e| e.rotate_leaving_out(&t, &[Role::Sync], &[]).unwrap().expect("a rotation"));
    w.run();
    let after = w.store(0).head(&s).unwrap().map(|h| h.id());
    assert_ne!(after, before, "node 0 stepped");
    assert_eq!(w.store(1).head(&s).unwrap().map(|h| h.id()), after, "node 1 moved");
    w.power_off(0);
    w.power_on(2);
    w.run();
    assert_eq!(w.store(2).head(&s).unwrap().map(|h| h.id()), after, "node 2 moved by node 1");
}

// spec/sync-store.md §5 (Peer budget: a commit known only for parts dropped as invalid gives
// nothing held), §6 (Role entries), spec/permissions.md §6 (Invalid deltas): node 0 makes T,
// gives nodes 1 and 3 sync (each keeps S unread) and node 2's account admin. Split {0, 1} from
// {2, 3}: node 0 removes node 2, and node 2, unaware, writes role commits on T that node 3 takes
// as valid. With nodes 0 and 2 off, node 3 meets node 1, which holds the removal: node 1 judges
// them invalid (node 2's stamps are under a write key the removal superseded), so they fill node
// 3's peer budget there alone, and what node 1 does not keep it does not hold. Node 3, taking the
// removal, charges them to node 2 once node 2's stamps vouch under its head no more. Fails where
// a store takes a role entry on its own signature whatever its validity, or keeps one that stopped
// giving anything held on a stamp the head moved past.
#[ignore = "step 3 piece 1 (notes/dependence-proposal.md Build order): a contact link's redeem stays pending (its join is never held at a source of K's unit)"]
#[test]
fn invalid_role_entries_fill_only_their_bringers_budget_at_a_store_spec_sync_store_5() {
    use crate::harness::history::world_of;
    use crate::harness::script::{Grant, New, Run, Syncs, Write, Writes};
    use osis_base::{Role, Value, Weak};
    use osis_crdt::{Op, PathOp, PathSeg};
    use osis_schema::Codec;
    use osis_schema::core_types as ct;
    const BUDGET: u64 = 4_000;
    let mut w = world_of(0, 4, 4);
    w.cap = crate::harness::WIDE_CAP;
    let _ = crate::harness::play(&mut w, &[New(0), Run, Write(0, 0), Grant(0, 0, 1, Syncs), Grant(0, 0, 3, Syncs), Grant(0, 0, 2, Writes), Run], String::new());
    let t = w.history.things[0].0;
    let s = Unit::kept(w.engine(0).unit_tid_of(&t).unwrap().unwrap());
    let c = w.node(2).account.unwrap();
    w.write(0, |e| e.grant(&t, &c, &crate::harness::grant(Role::Admin))).unwrap();
    // the stores' peer budget, by each one's entry in its account's `caps^.0`
    for i in [1, 3] {
        let (a, n) = (w.node(i).account.unwrap(), w.engine(i).tid());
        w.write(i, |e| {
            let caps = ct::Caps { policy: [("peer_bytes".to_string(), BUDGET)].into(), things: Default::default() };
            let mut m = osis_engine::Mutation::new();
            m.op(a, &ct::CAPS, PathOp { path: vec![PathSeg::Key(Weak(n).to_value())], op: Op::Set(caps.to_value()) }).unwrap();
            e.commit(m).unwrap();
        });
    }
    w.run();
    for i in [1, 3] {
        assert_eq!(w.engine(i).sync_holder(&s).unwrap().map(|x| x.1), Some(Holding::Unread), "node {i} keeps S unread");
    }
    for (a, b) in [(0, 2), (0, 3), (1, 2), (1, 3)] {
        w.partition(a, b);
    }
    w.flush();
    w.write(0, |e| e.lower(&t, &osis_engine::flows::grants::Lowering { holder: c, new: None, retain: None })).unwrap();
    w.run();
    assert!(!w.engine(1).roster(&t).contains_key(&c), "node 1 holds the removal");
    w.advance(1000);
    let size = |w: &crate::harness::World, i: usize, of: &[BlobId]| -> u64 { of.iter().filter(|b| w.store(i).entry(&s, b).unwrap().is_some()).map(|b| w.store(i).blob_len(b).unwrap().unwrap_or(0)).sum() };
    let held: BTreeSet<BlobId> = w.store(3).entries(&s).unwrap().into_iter().map(|e| e.blob).collect();
    let admin = crate::harness::grant(Role::Admin);
    let mut written = Vec::new();
    for i in 0..4 {
        written.push(w.write(2, |e| {
            let mut m = osis_engine::Mutation::new();
            m.op(t, &ct::ROLES, PathOp { path: vec![PathSeg::Key(Value::Weak(Tid::from_bytes([i; 15])))], op: Op::Put(admin.to_value()) }).unwrap();
            e.commit(m).unwrap().expect("a role commit")
        }));
    }
    w.run();
    let theirs: Vec<BlobId> = w.store(3).entries(&s).unwrap().into_iter().map(|e| e.blob).filter(|b| !held.contains(b)).collect();
    assert!(size(&w, 3, &theirs) > 2 * BUDGET, "node 3 holds node 2's role commits");
    assert!(written.iter().all(|c| w.engine(3).gives(c)), "node 3 holds them valid");
    w.power_off(0);
    w.power_off(2);
    w.rejoin(1, 3);
    w.run();
    assert!(!w.engine(3).roster(&t).contains_key(&c), "node 3 holds the removal");
    let at1 = size(&w, 1, &theirs);
    assert!(at1 <= BUDGET, "node 1 keeps node 2's invalid role commits within node 3's budget: {at1} bytes");
    let unkept: Vec<BlobId> = theirs.iter().copied().filter(|b| w.store(1).entry(&s, b).unwrap().is_none()).collect();
    let held = unkept.iter().filter(|b| w.engine(1).blob_commit(b).is_some_and(|c| w.engine(1).holds_commit(&c))).count();
    assert_eq!(held, 0, "node 1 holds no commit of an entry it does not keep");
    // node 3 took them valid on node 2's stamps, which vouch under no head past the removal
    let at3 = size(&w, 3, &theirs);
    assert!(at3 <= BUDGET, "node 3 keeps node 2's role commits, invalid now, within node 2's budget: {at3} bytes");
    // its own entries of them (a deposit under S, a certificate copy under its account's unit)
    // went with their giving: what it holds of them is what a peer entry under S keeps
    let kept = written.iter().filter(|c| w.engine(2).commit_blobs(c).unwrap().iter().any(|b| w.store(3).entry(&s, b).unwrap().is_some_and(|e| !e.own))).count();
    let held = written.iter().filter(|c| w.engine(3).holds_commit(c)).count();
    assert_eq!(held, kept, "node 3 holds no commit of node 2's that only its own entries kept");
}

// spec/sync-store.md §6 (Taking a stamped entry: a stamp counts while its step counts), §3 (Steps: a
// step whose recording write loses validity stops counting): node 0 makes T, gives node 1 sync (it
// keeps S unread) and node 2's account admin. Apart from node 0, node 2 steps S, node 1 moves to
// that step and takes node 2's data entries stamped under it, past node 1's peer budget. Node 0
// removes node 2; with node 2 off, node 1 meets node 0 and takes the removal: node 2's step stops
// counting there, so its stamps are charged to node 2, kept within its budget. Without the
// removal (the control) node 2's step stays node 1's head and every entry stays.
#[ignore = "step 3 piece 1 (notes/dependence-proposal.md Build order): a contact link's redeem stays pending (its join is never held at a source of K's unit)"]
#[test]
fn stamps_under_a_step_that_stopped_counting_are_charged_at_a_store_spec_sync_store_6() {
    use crate::harness::history::world_of;
    use crate::harness::script::{Grant, New, Run, Syncs, Write, Writes};
    use osis_base::{Role, Value, Weak};
    use osis_crdt::{Op, PathOp, PathSeg};
    use osis_schema::Codec;
    use osis_schema::core_types as ct;
    const BUDGET: u64 = 4_000;
    for removed in [false, true] {
        let mut w = world_of(0, 3, 3);
        w.cap = crate::harness::WIDE_CAP;
        let _ = crate::harness::play(&mut w, &[New(0), Run, Write(0, 0), Grant(0, 0, 1, Syncs), Grant(0, 0, 2, Writes), Run], String::new());
        let t = w.history.things[0].0;
        let s = Unit::kept(w.engine(0).unit_tid_of(&t).unwrap().unwrap());
        let c = w.node(2).account.unwrap();
        w.write(0, |e| e.grant(&t, &c, &crate::harness::grant(Role::Admin))).unwrap();
        let (a, n) = (w.node(1).account.unwrap(), w.engine(1).tid());
        w.write(1, |e| {
            let caps = ct::Caps { policy: [("peer_bytes".to_string(), BUDGET)].into(), things: Default::default() };
            let mut m = osis_engine::Mutation::new();
            m.op(a, &ct::CAPS, PathOp { path: vec![PathSeg::Key(Weak(n).to_value())], op: Op::Set(caps.to_value()) }).unwrap();
            e.commit(m).unwrap();
        });
        w.run();
        assert_eq!(w.engine(1).sync_holder(&s).unwrap().map(|x| x.1), Some(Holding::Unread), "node 1 keeps S unread");
        w.partition(0, 1);
        w.partition(0, 2);
        w.flush();
        let ours = w.store(0).head(&s).unwrap().map(|h| h.id());
        w.write(2, |e| e.rotate_leaving_out(&t, &[Role::Sync], &[]).unwrap().expect("a rotation"));
        w.run();
        let theirs = w.store(2).head(&s).unwrap().map(|h| h.id());
        assert_ne!(theirs, ours, "node 2 stepped");
        assert_eq!(w.store(1).head(&s).unwrap().map(|h| h.id()), theirs, "node 1 moved to node 2's step");
        let held: BTreeSet<BlobId> = w.store(1).entries(&s).unwrap().into_iter().map(|e| e.blob).collect();
        for i in 0..8 {
            w.write(2, |e| {
                let mut m = osis_engine::Mutation::new();
                m.set(t, &osis_base::Ak::new(format!("u:v{i}.0")).unwrap(), &Value::Str("x".repeat(1500))).unwrap();
                e.commit(m).unwrap().expect("a commit")
            });
            w.run();
        }
        let new: Vec<_> = w.store(1).entries(&s).unwrap().into_iter().filter(|e| !held.contains(&e.blob)).collect();
        assert!(new.iter().all(|e| e.stamp.is_some() && !e.own), "node 1 holds node 2's entries stamped");
        let size = |w: &crate::harness::World| -> u64 { new.iter().filter(|e| w.store(1).entry(&s, &e.blob).unwrap().is_some()).map(|e| w.store(1).blob_len(&e.blob).unwrap().unwrap_or(0)).sum() };
        assert!(size(&w) > 2 * BUDGET, "node 1 holds node 2's entries past its budget: vouched");
        if removed {
            w.write(0, |e| e.lower(&t, &osis_engine::flows::grants::Lowering { holder: c, new: None, retain: None })).unwrap();
            w.run();
        }
        w.power_off(2);
        w.rejoin(0, 1);
        w.run();
        let head = w.store(1).head(&s).unwrap().map(|h| h.id());
        let at1 = size(&w);
        if removed {
            assert!(!w.engine(1).roster(&t).contains_key(&c), "node 1 holds the removal");
            assert_ne!(head, theirs, "node 2's step counts no more at node 1");
            assert!(at1 <= BUDGET, "node 1 keeps node 2's entries, their step counting no more, within node 2's budget: {at1} bytes");
        } else {
            assert_eq!(head, theirs, "control: node 2's step stays node 1's head");
            assert!(at1 > 2 * BUDGET, "control: node 1 keeps node 2's entries: {at1} bytes");
        }
    }
}

// spec/permissions.md §5.1 Sides (a node keeps only what it judges valid on its own side),
// spec/sync-store.md §5 Peer budget: node 1 reads node 0's T; node 2 is T's admin. Split from both,
// node 0 removes node 2; node 2, unaware, floods T with role commits, which node 1 takes as valid.
// Node 1 then takes the removal: no side there applies them (no dispute), so they give it nothing
// and fill node 2's budget there alone, and node 1 holds no commit of an entry it does not keep.
// Fails where a reader keeps every role commit it opened whatever its validity, or keeps its own
// entries of one that stopped giving anything.
#[ignore = "step 3 piece 1 (notes/dependence-proposal.md Build order): a contact link's redeem stays pending (its join is never held at a source of K's unit)"]
#[test]
fn a_flood_of_role_commits_no_side_applies_fills_only_its_bringers_budget_at_a_reader_spec_permissions_5_1() {
    use crate::harness::history::world_of;
    use crate::harness::script::{Grant, New, Reads, Run, Write, Writes};
    use osis_base::{Role, Value, Weak};
    use osis_crdt::{Op, PathOp, PathSeg};
    use osis_schema::Codec;
    use osis_schema::core_types as ct;
    const BUDGET: u64 = 4_000;
    let mut w = world_of(0, 3, 3);
    w.cap = crate::harness::WIDE_CAP;
    let _ = crate::harness::play(&mut w, &[New(0), Run, Write(0, 0), Grant(0, 0, 1, Reads), Grant(0, 0, 2, Writes), Run], String::new());
    let t = w.history.things[0].0;
    let s = Unit::thing(w.engine(0).unit_tid_of(&t).unwrap().unwrap());
    let c = w.node(2).account.unwrap();
    w.write(0, |e| e.grant(&t, &c, &crate::harness::grant(Role::Admin))).unwrap();
    let (a, n) = (w.node(1).account.unwrap(), w.engine(1).tid());
    w.write(1, |e| {
        let caps = ct::Caps { policy: [("peer_bytes".to_string(), BUDGET)].into(), things: Default::default() };
        let mut m = osis_engine::Mutation::new();
        m.op(a, &ct::CAPS, PathOp { path: vec![PathSeg::Key(Weak(n).to_value())], op: Op::Set(caps.to_value()) }).unwrap();
        e.commit(m).unwrap();
    });
    w.run();
    assert_eq!(w.engine(1).sync_holder(&s).unwrap().map(|x| x.1), Some(Holding::Read), "node 1 reads T");
    for (x, y) in [(0, 1), (0, 2)] {
        w.partition(x, y);
    }
    w.flush();
    w.write(0, |e| e.lower(&t, &osis_engine::flows::grants::Lowering { holder: c, new: None, retain: None })).unwrap();
    w.run();
    w.advance(1000);
    let admin = crate::harness::grant(Role::Admin);
    let mut flood = Vec::new();
    for i in 0..12u8 {
        flood.push(w.write(2, |e| {
            let mut m = osis_engine::Mutation::new();
            m.op(t, &ct::ROLES, PathOp { path: vec![PathSeg::Key(Value::Weak(Tid::from_bytes([i; 15])))], op: Op::Put(admin.to_value()) }).unwrap();
            e.commit(m).unwrap().expect("a role commit")
        }));
    }
    w.run();
    let blobs: Vec<Vec<BlobId>> = flood.iter().map(|c| w.engine(2).commit_blobs(c).unwrap().to_vec()).collect();
    let kept = |w: &crate::harness::World| blobs.iter().filter(|bs| bs.iter().any(|b| w.store(1).entry(&s, b).unwrap().is_some())).count();
    assert!(flood.iter().all(|c| w.engine(1).gives(c)) && kept(&w) == flood.len(), "node 1 holds them valid");
    w.power_off(2);
    w.rejoin(0, 1);
    w.run();
    assert!(!w.engine(1).roster(&t).contains_key(&c), "node 1 holds the removal");
    let (kept, held) = (kept(&w), flood.iter().filter(|c| w.engine(1).holds_commit(c)).count());
    assert!(flood.iter().all(|c| !w.engine(1).gives(c)), "they give node 1 nothing");
    assert!(kept < flood.len(), "node 1 keeps them within node 2's budget: {kept} of {}", flood.len());
    assert_eq!(held, kept, "node 1 holds no commit of an entry it does not keep");
}

// spec/sync-judgement.md §3 Giving a body (a reader's entries go as deposits wherever a stamp it
// holds is not under the source's head): node 0 writes an ephemeral value, read by node 2 and
// kept unread by node 1; node 0 rotates S's write secret (S steps) and goes off, with node 2
// apart from node 1 or beside it (it sees the head move), and node 1 restarts, losing the entry.
// Node 2 meets node 1 again: its copy, stamped under the superseded write key, goes there as a
// deposit.
#[ignore = "step 3 piece 1 (notes/dependence-proposal.md Build order): a contact link's redeem stays pending (its join is never held at a source of K's unit)"]
#[test]
fn a_reader_deposits_its_copy_under_a_superseded_stamp_spec_sync_judgement_3() {
    use crate::harness::history::{Gives, three};
    use osis_base::{Ak, Role, Value};
    use osis_engine::Mutation;
    for apart in [true, false] {
        let (mut w, t, s) = three(Gives::Reads, 1);
        // node 1 keeps the thing unread: the nodes share its kept unit
        let s = Unit::kept(s);
        let ak = Ak::new("u:e+.0").unwrap();
        let c = w.write(0, |e| {
            let mut m = Mutation::new();
            m.set(t, &ak, &Value::Int(7)).unwrap();
            e.write(m).unwrap().unwrap().id
        });
        w.run();
        let blobs: Vec<BlobId> = w.engine(0).commit_blobs(&c).unwrap().iter().copied().collect();
        let entry = |w: &crate::harness::World, i: usize| blobs.iter().find_map(|b| w.store(i).entry(&s, b).unwrap());
        assert!(entry(&w, 2).is_some_and(|e| e.stamp.is_some()), "node 2 holds it stamped");
        assert!(entry(&w, 1).is_some(), "node 1 holds it");
        w.partition(0, 2);
        if apart {
            w.partition(1, 2);
        }
        let before = w.store(1).head(&s).unwrap().map(|h| h.id());
        w.write(0, |e| e.rotate_leaving_out(&t, &[Role::Write], &[])).unwrap().expect("a rotation");
        w.run();
        let head = w.store(1).head(&s).unwrap().map(|h| h.id());
        assert_ne!(head, before, "node 1 moved to the new head");
        if !apart {
            assert_eq!(w.store(2).head(&s).unwrap().map(|h| h.id()), head, "node 2 saw the move");
        }
        w.power_off(0);
        w.partition(1, 2);
        w.power_off(1);
        w.power_on(1);
        w.run();
        assert!(entry(&w, 1).is_none(), "lost at the restart");
        w.rejoin(1, 2);
        w.run();
        assert!(entry(&w, 1).is_some_and(|e| e.deposited), "apart {apart}: node 2 deposited its copy: {:?}", entry(&w, 1));
    }
}
