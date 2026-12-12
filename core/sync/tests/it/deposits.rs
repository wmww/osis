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

/// A kept unit: deposits go to the sources keeping its thing in a blind store.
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
    let p = Prefix::new(Prefix::random_salt(&mut rng), expiry.map(Time)).unwrap();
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
        self.store.set_sync_set(&SyncSet { ids: ids.iter().copied().collect(), ..SyncSet::default() }).unwrap();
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
        self.net.members.insert((c, s), Member { class, own: SourceClass::Reader, by: Some(Credential::SyncProof([0; 32])), outdated: None, via: Default::default() });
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
        assert_eq!(self.store.log(&s, e, Some(bytes), false).unwrap(), Code::OK);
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
        Msg::Shared { id: 0, items: vec![SharedItem::code(code)], at: None }
    }
}

// spec/sync-deposits.md §1 (sending): one unanswered Deposit item per connection; the next goes when
// it is answered.
#[test]
fn one_deposit_item_unanswered_per_connection() {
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
fn refused_for_now_backs_off() {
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
fn a_deposit_that_may_land_keeps_its_connection() {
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
fn refused_waits_for_filter_or_new_key() {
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
// source keeping S in a blind store until it answers, signed by S's deposit key, never to a reader (readers
// pull it); scenario eph-revert-reads: a body only a reader holds, deposited by it, reaches a node
// keeping S in a blind store.
#[test]
fn own_deposit_offered_to_store_sources_only() {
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
fn an_entry_offered_on_a_connection_goes_there_alone() {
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
    assert_eq!(t.offers.offered(), 0, "taken on its one connection, or that connection ended: nothing kept");
}

// spec/sync-deposits.md §1 (Sending: to each source of S keeping S in a blind store),
// spec/sync-opens.md §6 (Outdated member: served only the superseding entries of its epoch):
// a store whose member of S is outdated (its role ended while away, say) takes no deposit of S;
// whole again, it does.
#[test]
fn an_outdated_store_takes_no_offer() {
    let mut t = T::new();
    let s = unit_tid(1);
    t.hold(&[(s, Holding::Read)]);
    let b = t.deposit(s, 1, Target::Stores);
    t.connect(conn(2));
    let m = Member { class: SourceClass::Store, own: SourceClass::Reader, by: None, outdated: Some(osis_sync::opens::Outdated::default()), via: Default::default() };
    t.net.members.insert((conn(2), s), m);
    t.offers.joined(conn(2), &s, &t.net);
    t.settle();
    assert!(t.deposits_sent().is_empty(), "outdated: nothing goes");
    t.join(conn(2), s, SourceClass::Store);
    assert_eq!(t.deposits_sent().iter().map(|x| (x.0, x.3)).collect::<Vec<_>>(), vec![(conn(2), b)], "whole again: it goes");
}

// spec/sync-deposits.md §1 (sending: signed by S's deposit key): an own deposit of a unit whose
// deposit key is not held here is moot: nothing goes, and nothing of it is kept.
#[test]
fn an_offer_with_no_deposit_key_held_is_let_go() {
    let mut t = T::new();
    let s = unit_tid(1);
    t.hold(&[(s, Holding::Read)]);
    t.deposit(s, 1, Target::Stores);
    t.keys.remove(&s);
    t.store_peer(conn(2), s);
    assert!(t.deposits_sent().is_empty(), "never sent");
    assert_eq!(t.offers.offered(), 0);
}

/// A blob as a promoter judges it: the parts it opened and checked, its other sections by
/// their bytes (one byte each, as a digest).
fn opened(parts: &[usize], sealed: &[u8]) -> Judged {
    Judged { parts: parts.iter().copied().collect(), sealed: sealed.iter().map(|b| [*b; 32]).collect() }
}

// spec/sync-deposits.md §2 (promotion; by its bytes alone), spec/sync-deposits.md Junk sections (promotes
// one more deposit of the commit by its bytes alone): a deposit adds a delta by a part S must hold
// that no stamped entry of the commit holds, or, while none stands so, by sealed bytes no stamped
// entry holds. A forger stamping junk where B's section goes (it cannot open B), then depositing
// variants, gets one promoted beside it; the genuine deposit then waits until a writer that opens
// B judges it by its part 1.
#[test]
fn adds_delta_by_parts_then_bytes() {
    let need: BTreeSet<usize> = [0, 1].into();
    let part0 = [opened(&[0], &[])];
    assert!(adds_delta(&need, &opened(&[0], &[]), &[]), "the first copy");
    assert!(!adds_delta(&need, &opened(&[0], &[]), &part0), "a second copy of part 0");
    assert!(!adds_delta(&need, &opened(&[0, 2], &[]), &part0), "part 2 is no part S must hold");
    assert!(adds_delta(&need, &opened(&[0, 1], &[]), &part0), "part 1 not held stamped");
    let forgery = opened(&[0], &[9]);
    assert!(adds_delta(&need, &opened(&[0], &[1]), std::slice::from_ref(&forgery)), "the genuine deposit, by bytes");
    assert!(!adds_delta(&need, &opened(&[0], &[9]), std::slice::from_ref(&forgery)), "byte-identical to the stamped one");
    assert!(!adds_delta(&need, &opened(&[0], &[]), std::slice::from_ref(&forgery)), "nothing unopened: a copy of part 0");
    // a stamped entry holding no needed part (a certificate copy) takes no bytes-only slot
    assert!(adds_delta(&need, &opened(&[0], &[1]), &[forgery.clone(), opened(&[5], &[])]), "a certificate copy shuts nothing out");
    let mut stamped = vec![forgery];
    for v in 101..=110u8 {
        if adds_delta(&need, &opened(&[0], &[v]), &stamped) {
            stamped.push(opened(&[0], &[v]));
        }
    }
    assert_eq!(stamped.len(), 2, "one bytes-only promotion while it stands");
    assert!(!adds_delta(&need, &opened(&[0], &[1]), &stamped), "the genuine deposit waits");
    assert!(adds_delta(&need, &opened(&[0, 1], &[]), &stamped), "at a writer opening B: it adds part 1");
}

// spec/sync-deposits.md §2 (promotion), §1 (what a node must log under S and cannot stamp, it
// deposits), spec/sync-store.md §6 (a stamped entry of a deposited entry's blob ID replaces it):
// node 0 (admin) rotates S's write secret leaving node 2 (a writer) out, and goes off; node 2,
// standing at the new head with no write key for it, writes: its entry goes to node 1 (keeping S
// unread) deposited. Node 0 comes back beside node 1 alone: it takes the deposit and promotes it
// (stamped in its store under the new head), and node 1 takes the stamped entry in place of the
// deposit (what readers pull). spec/sync-deposits.md §2 Clearing deposits: junk deposits past
// the bounds in node 0's store, expiring after the deposit, are cleared, never the one it
// opened as a commit it promotes.
#[test]
#[ignore = "issues/writer-deposit-shape.md"]
fn a_writer_promotes_a_deposit() {
    use crate::harness::history::{Gives, three, value_ak};
    use osis_base::format::DEPOSITS_WAITING;
    use osis_base::{Role, Value};
    use osis_engine::Mutation;
    let (mut w, t, s) = three(Gives::Writes, 1);
    // node 1 keeps the thing in a blind store: the nodes share its kept unit
    let s = Unit::kept(s);
    assert_eq!(w.engine(1).sync_holder(&s).unwrap(), Some(Holding::Unread));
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
    let junk: Vec<BlobId> = (0..DEPOSITS_WAITING as u64 + 8)
        .map(|i| {
            let (b, bytes) = blob(i, 8, Some(u64::MAX / 2));
            let e = Entry { blob: b, wrap: [0; osis_crypto::WRAP_LEN], stamp: None, deposited: true, own: false, role: false, class: Class::Durable, expires: Some(Time(u64::MAX / 2)) };
            w.store(0).clone().log(&s, e, Some(bytes), false).unwrap();
            b
        })
        .collect();
    w.power_on(0);
    w.run();
    let kept = junk.iter().filter(|b| w.store(0).entry(&s, b).unwrap().is_some()).count();
    assert!(kept <= DEPOSITS_WAITING, "node 0 clears junk past the bound: {kept} kept");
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
        st.log(&s, e, bytes, false).unwrap();
    }
    assert_eq!(promotion(&mut w), Promotion::Yes, "the evidence under S again"
);
}

// spec/sync-deposits.md §2 Clearing deposits (a writer of S keeps at most `DEPOSITS_WAITING` of
// the deposits it can do nothing with): node 2 reads T, junk deposits past the bound under T's
// unit in its store, and clears none; granted write, it clears them to the bound, though no
// deposit moved.
#[test]
fn a_reader_granted_write_clears_deposits_past_the_bound() {
    use crate::harness::history::{Gives, three};
    use osis_base::format::DEPOSITS_WAITING;
    let (mut w, t, _) = three(Gives::Reads, 1);
    let s = Unit::thing(t);
    w.power_off(2);
    let junk: Vec<BlobId> = (0..DEPOSITS_WAITING as u64 + 8)
        .map(|i| {
            let (b, bytes) = blob(i, 8, Some(u64::MAX / 2));
            let e = Entry { blob: b, wrap: [0; osis_crypto::WRAP_LEN], stamp: None, deposited: true, own: false, role: false, class: Class::Durable, expires: Some(Time(u64::MAX / 2)) };
            w.store(2).clone().log(&s, e, Some(bytes), false).unwrap();
            b
        })
        .collect();
    w.power_on(2);
    w.run();
    let held = |w: &crate::harness::World| junk.iter().filter(|b| w.store(2).entry(&s, b).unwrap().is_some()).count();
    assert_eq!(held(&w), junk.len(), "a reader clears none");
    eprintln!("DBG GRANT {s:?}");
    let a2 = w.node(2).account.unwrap();
    w.told(0, t, a2, &crate::harness::grant(osis_base::Role::Write)).unwrap();
    w.run();
    assert!(held(&w) <= DEPOSITS_WAITING, "a writer clears past the bound: {} held", held(&w));
}

/// On `history::shared(n)`, a deposit logged under the first thing's unit at node 2 (which reads
/// every thing): the clearing judgements it moves.
fn clearing_judged(n: usize) -> u64 {
    let mut w = crate::harness::history::shared(n);
    let s = Unit::thing(w.history.things[0].0);
    w.run();
    osis_base::costs::take();
    let (b, bytes) = blob(1, 8, Some(u64::MAX / 2));
    let e = Entry { blob: b, wrap: [0; osis_crypto::WRAP_LEN], stamp: None, deposited: true, own: false, role: false, class: Class::Durable, expires: Some(Time(u64::MAX / 2)) };
    w.store(2).clone().log(&s, e, Some(bytes), false).unwrap();
    w.deliver(2, osis_sync::types::Input::Tick);
    w.run();
    osis_base::costs::take().into_iter().filter(|(k, ..)| *k == "deposits: clearing").map(|(.., n)| n).sum()
}

// spec/sync-deposits.md §2 Clearing deposits, held.rs: a deposit arriving under S judges S's
// clearing alone, at n and 10n things read.
#[test]
fn a_deposit_judges_its_units_clearing_alone() {
    let (small, large) = (clearing_judged(1), clearing_judged(10));
    assert!(small > 0 && small == large, "{small} at n, {large} at 10n");
}

// spec/sync-deposits.md §2 Clearing deposits: a reader flooding a store with deposits nobody can
// act on (junk with no expiry or one far off, a blob past the byte bound) leaves at most
// `DEPOSITS_WAITING` entries and `DEPOSITS_WAITING_BYTES` bytes, whatever the flood's size: those
// with no expiry go first, then earliest to expire; under the bounds nothing goes.
#[test]
fn a_deposit_flood_leaves_the_bounds() {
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

// spec/sync-deposits.md §1 (Sending: to each source of S keeping S in a blind store until that source takes
// it there, on each connection), spec/sync-opens.md §3 (Statements: stated before anything else of
// the shared set): an own deposit goes on a connection of the record only once it runs the
// shared set there; unanswered as its connection ends, it goes on the next; taken (answered 0), it goes
// again on the next connection all the same until it is moot (stamped): the store that took it
// may have lost it since (a restart, S shredded and synced again), and nothing it shows says so.
// Refused for now, it is backed off on that connection, and goes at once on the next.
#[test]
fn an_offer_goes_once_agreed_on_each_connection_until_moot() {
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
fn a_peer_never_answering_holds_nothing_across_reconnects() {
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

// spec/sync-store.md §3 (Head: concurrent epochs, every head epoch counts), §6 (A store moves): two admin
// nodes of one account (0 and 2), apart, each rotate T's sync secret, so node 1 (another
// account's sync grantee keeping S in a blind store) stands on node 0's epoch, which node 2's head lacks;
// node 2 then removes node 1 on its own concurrent epoch. Healed, the readers judge one head, and node 1,
// served the removal, holds nothing of S.
#[test]
fn a_store_on_a_concurrent_epoch_is_moved_past_its_removal() {
    use osis_base::Role;

    let (mut w, (t, s)) = sibling_world();

    w.expect_lost(1);
    let head = |w: &mut crate::harness::World, i: usize| w.engine(i).unit_head(&t).unwrap().unwrap().head.id();
    w.write(0, |e| e.rotate_leaving_out(&t, &[Role::Sync], &[]).unwrap().expect("a rotation"));
    w.run();
    let a = head(&mut w, 0);
    assert_eq!(w.store(1).head(&s).unwrap().map(|h| h.id()), Some(a), "node 1 is moved to node 0's head");
    w.write(2, |e| e.rotate_leaving_out(&t, &[Role::Sync], &[]).unwrap().expect("a rotation"));
    w.run();
    assert_ne!(head(&mut w, 2), a, "node 2 rotated to a concurrent epoch of its own");
    let removal = osis_engine::flows::grants::Lowering { holder: w.node(1).account.unwrap(), new: None, retain: None };
    w.write(2, |e| e.lower(&t, &removal).unwrap());
    w.run();
    w.heal();
    w.run();
    assert_eq!(head(&mut w, 0), head(&mut w, 2), "the readers judge one head");
    let _ = crate::harness::play(&mut w, &[crate::harness::script::Write(2, 0), crate::harness::script::Run], String::new());
    assert!(w.store(1).entries(&s).unwrap().is_empty(), "removed, node 1 holds nothing of S");
}

/// The concurrent epochs setup: node 2 has made thing t (unit S) and node 1's account holds sync
/// on it, told, node 1 keeping S in a blind store; then nodes 0 and 1 are apart from node 2. Built once per
/// process (`fixture_with`).
fn sibling_world() -> (crate::harness::World, (osis_base::Tid, Unit)) {
    use crate::harness::history::world_of;
    use crate::harness::script::{Grant, New, Run, Strong, Syncs, Write};
    crate::harness::fixture_with("deposits concurrent epochs", || {
        let mut w = world_of(0, 2, 3);
        let _ = crate::harness::play(&mut w, &[New(2), Run, Strong(1, None, 0), Write(2, 0), Grant(0, 0, 1, Syncs), Run], String::new());
        let t = w.history.things[0].0;
        let s = Unit::kept(t);
        assert_eq!(w.engine(1).sync_holder(&s).unwrap(), Some(Holding::Unread), "node 1 keeps S in a blind store");
        assert!(!w.store(1).entries(&s).unwrap().is_empty(), "and holds its entries");
        w.partition(0, 2);
        w.partition(1, 2);
        w.flush();
        (w, (t, s))
    })
}

// spec/sync-opens.md §6 (outdated: its `until` at a reader), (notes/representation.md; interim: a step
// waits on the rotations of the epochs it registers): node 0 removes node 1's sync grant and
// rotates the mint admin's admin secret (moving S's derived one) before it steps, so one step registers both and the admin rotation is
// logged past the removal. Node 1, outdated there, is still served what that step waits on: it
// judges its removal and holds nothing of S.
#[test]
fn a_removed_store_is_moved_past_a_step_rotating_more_than_its_removal() {
    let (mut w, (t, s)) = sibling_world();
    w.expect_lost(1);
    let removal = osis_engine::flows::grants::Lowering { holder: w.node(1).account.unwrap(), new: None, retain: None };
    w.write(0, |e| {
        e.lower(&t, &removal).unwrap();
        let m = e.mint_admin(&t).unwrap();
        e.rotate_leaving_out(&m, &[osis_base::Role::Admin], &[]).unwrap().expect("an admin rotation");
    });
    w.run();
    assert!(w.store(1).entries(&s).unwrap().is_empty(), "removed, node 1 holds nothing of S");
}

// spec/sync-store.md §3 (Head: a rotation commit moves the head at each node that applies it,
// a rotation whose keyset part loses validity stops counting), §6: node 0 makes T and gives node
// 2's account admin and node 1's sync (node 1 keeps S in a blind store). Apart from node 0, node 2 rotates
// sync twice, the second time after node 0 removed it. Joined to node 1 alone, which holds the
// removal, node 2's second rotation counts there for nothing: node 1 stays on node 0's head.
// Without the removal (the control), node 1 is moved to node 2's head.
#[ignore = "by hand: passes; 23 s alone, over a default test's limit (notes/time-limits.md)"]
#[test]
fn a_removed_admins_rotation_moves_no_store_holding_the_removal() {
    use crate::harness::history::world_of;
    use crate::harness::script::{Grant, New, Run, Syncs, Write, Writes};
    use osis_base::Role;
    for removed in [true, false] {
        let mut w = world_of(0, 3, 3);
        let _ = crate::harness::play(&mut w, &[New(0), Run, Write(0, 0), Grant(0, 0, 1, Syncs), Grant(0, 0, 2, Writes), Run], String::new());
        let t = w.history.things[0].0;
        let s = Unit::kept(t);
        let c = w.node(2).account.unwrap();
        w.write(0, |e| e.grant(&t, &c, &crate::harness::grant(Role::Admin))).unwrap();
        w.run();
        assert_eq!(w.engine(1).sync_holder(&s).unwrap(), Some(Holding::Unread), "node 1 keeps S in a blind store");
        w.partition(0, 2);
        w.partition(1, 2);
        w.flush();
        // node 2 rotates once while still admin
        w.write(2, |e| e.rotate_leaving_out(&t, &[Role::Sync], &[]).unwrap().expect("a rotation"));
        w.run();
        if removed {
            w.write(0, |e| e.lower(&t, &osis_engine::flows::grants::Lowering { holder: c, new: None, retain: None })).unwrap();
        }
        w.run();
        let ours = Some(w.engine(0).unit_head(&t).unwrap().unwrap().head.id());
        assert_eq!(w.store(1).head(&s).unwrap().map(|h| h.id()), ours, "node 1 on node 0's head");
        // node 2, unaware, rotates again
        w.write(2, |e| e.rotate_leaving_out(&t, &[Role::Sync], &[]).unwrap().expect("a rotation"));
        w.run();
        let theirs = Some(w.engine(2).unit_head(&t).unwrap().unwrap().head.id());
        assert_ne!(theirs, ours);
        w.rejoin(1, 2);
        w.run();
        let head = w.store(1).head(&s).unwrap().map(|h| h.id());
        if removed {
            assert_eq!(head, ours, "a removed admin's rotation moves no store holding the removal");
        } else {
            assert_eq!(head, theirs, "control: an admin's rotations move the store");
        }
    }
}

// spec/sync-store.md §6 (Role entries: taken on their own
// signature): nodes 1 and 2 hold sync on node 0's T (both keep S in a blind store). Node 2 off, node 0 steps
// S; node 1 is moved. The one reader off, node 2 back: node 1 moves it to the new step (fails where a source serves an older-step store nothing recording
// the later steps, or a store takes role entries on a stamp alone).
#[test]
fn a_store_behind_is_moved_by_another_store_with_no_reader_online() {
    use crate::harness::history::world_of;
    use crate::harness::script::{Grant, New, Run, Syncs, Write};
    use osis_base::Role;
    let mut w = world_of(0, 3, 3);
    let _ = crate::harness::play(&mut w, &[New(0), Run, Write(0, 0), Grant(0, 0, 1, Syncs), Grant(0, 0, 2, Syncs), Run], String::new());
    let t = w.history.things[0].0;
    let s = Unit::kept(t);
    for i in [1, 2] {
        assert_eq!(w.engine(i).sync_holder(&s).unwrap(), Some(Holding::Unread), "node {i} keeps S in a blind store");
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

// spec/validity.md §4 What gives, spec/sync-judgement.md §3 may-hold, §4 Own store: node 1 reads
// node 0's T; node 2 is T's admin. Split from both, node 0 removes node 2; node 2, unaware, floods
// T with role commits, which node 1 takes as valid. Node 1 then takes the removal: no side there
// applies them (no fork), so they give it nothing; it holds each whole, the entries it pulled
// stay as they came, and it keeps no own entry of them. Fails where a reader forgets a role
// commit giving nothing.
#[test]
fn a_flood_of_role_commits_no_side_applies_is_held_whole_and_unlogged_at_a_reader() {
    use crate::harness::history::world_of;
    use crate::harness::script::{Grant, New, Reads, Run, Write, Writes};
    use osis_base::{Role, Value};
    use osis_crdt::{Op, PathOp, PathSeg};
    use osis_schema::Codec;
    use osis_schema::core_types as ct;
    let mut w = world_of(0, 3, 3);
    w.cap = crate::harness::WIDE_CAP;
    let _ = crate::harness::play(&mut w, &[New(0), Run, Write(0, 0), Grant(0, 0, 1, Reads), Grant(0, 0, 2, Writes), Run], String::new());
    let t = w.history.things[0].0;
    let s = Unit::thing(t);
    let c = w.node(2).account.unwrap();
    w.write(0, |e| e.grant(&t, &c, &crate::harness::grant(Role::Admin))).unwrap();
    w.run();
    assert_eq!(w.engine(1).sync_holder(&s).unwrap(), Some(Holding::Read), "node 1 reads T");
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
    let own = |w: &crate::harness::World| blobs.iter().filter(|bs| bs.iter().any(|b| w.store(1).entry(&s, b).unwrap().is_some_and(|e| e.own))).count();
    assert!(flood.iter().all(|c| w.engine(1).gives(c).unwrap()) && kept(&w) == flood.len(), "node 1 holds them valid");
    w.power_off(2);
    w.rejoin(0, 1);
    w.run();
    assert!(!w.engine(1).roster(&t).contains_key(&c), "node 1 holds the removal");
    let e = w.engine(1);
    let held = flood.iter().filter(|c| e.core.ix.commits.get(c).is_some_and(|m| (0..m.parts()).all(|ai| m.holds(ai)))).count();
    assert!(flood.iter().all(|c| !w.engine(1).gives(c).unwrap()), "they give node 1 nothing");
    assert_eq!(held, flood.len(), "node 1 holds each whole");
    assert_eq!(kept(&w), flood.len(), "the entries it pulled stay as they came");
    assert_eq!(own(&w), 0, "no own entry of them left");
}

// spec/sync-judgement.md §4 Giving a body (a reader's entries go as deposits wherever a stamp it
// holds is not under the source's head): node 0 writes an ephemeral value, read by node 2 and
// kept in a blind store by node 1; node 0 rotates the mint admin's write secret (S's derived one moves, S steps) and goes off, with node 2
// apart from node 1 or beside it (it sees the head move), and node 1 restarts, losing the entry.
// Node 2 meets node 1 again: its copy, stamped under the superseded write key, goes there as a
// deposit.
#[test]
fn a_reader_deposits_its_copy_under_a_superseded_stamp() {
    use crate::harness::history::{Gives, three};
    use osis_base::{Ak, Role, Value};
    use osis_engine::Mutation;
    for apart in [true, false] {
        let (mut w, t, s) = three(Gives::Reads, 1);
        // node 1 keeps the thing in a blind store: the nodes share its kept unit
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
        w.write(0, |e| e.rotate_leaving_out(&e.mint_admin(&t).unwrap(), &[Role::Write], &[])).unwrap().expect("a rotation");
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
