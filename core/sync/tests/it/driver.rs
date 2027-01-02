//! The driver: whom a node dials and when, the names it looks for there, a node closed by a store
//! failure, and the one place outputs are applied (spec/sync-opens.md §1,
//! spec/sync-transport.md; the old sync's scenarios dial-bound, store-reopen, eph-sim-unlisted and
//! one-wake-last). World tests run the product's node; the dial rules alone
//! run on `Dials` with a table of dial peers.

use crate::harness::{Seen, World, contacts, two_nodes};
use osis_base::{ActorId, BlobId, Mono, Role, Tid, Time};
use osis_blob::{Address, Class, DialHint, Prefix, Unit};
use osis_store::Fault;
use osis_sync::driver::dials::{DISCOVERED_KEEP, Dials, Peers, State, Why};
use osis_sync::driver::{MAX_PEERS, REDIAL_MS};
use osis_sync::session::DIAL_TIMEOUT_MS;
use osis_sync::types::{ConnId, Entry, Input};
use osis_transport::Within;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

/// Dials node `i` made to node `j`'s key.
fn dials_to(w: &World, i: usize, j: usize) -> usize {
    let k = w.node(j).key.0;
    w.net.dials.iter().filter(|(f, _, t)| *f == i && *t == k).count()
}

fn connected(w: &World, i: usize, j: usize) -> bool {
    w.links_of(i).iter().any(|(_, t)| *t == j)
}

/// Dials node `i` made to node `j` that came up.
fn ups_to(w: &World, i: usize, j: usize) -> usize {
    w.net.ups.iter().filter(|u| **u == (i, j)).count()
}

/// `contacts` and node 2, a stranger to both.
fn stranger() -> World {
    crate::harness::fixture("contacts and a stranger", || {
        let mut w = contacts();
        w.add_node();
        w.run();
        w
    })
}

/// `stranger` with node 0 configured to dial node 2.
fn configured() -> World {
    dialing(stranger())
}

fn dialing(mut w: World) -> World {
    let (a, name) = (w.address(2), w.engine(2).names()[0].1);
    w.configure(0, |c| c.dial = vec![(Some(name), a)]);
    w
}

// spec/sync-opens.md §1 (where to dial; keep or close): a configured address is dialed and comes
// up; the two share nothing, so it closes, by its dialer (spec/sync-transport.md §5: the listener closes none for sharing nothing); the peer is
// not dialed again by time alone.
#[test]
fn a_configured_address_is_dialed_and_closes_sharing_nothing() {
    let mut w = configured();
    w.trace = true;
    w.run();
    assert_eq!((dials_to(&w, 0, 2), ups_to(&w, 0, 2)), (1, 1));
    assert!(!connected(&w, 0, 2) && !connected(&w, 2, 0), "closed sharing nothing");
    assert!(w.seen.iter().any(|s| matches!(s, Seen::Closed { node: 2, .. })) && !w.seen.iter().any(|s| matches!(s, Seen::Closed { node: 0, .. })), "the dialer closed it");
    assert_eq!(w.dials(0).state(&w.node(2).key.0), Some(State::Idle));
    w.advance(10 * REDIAL_MS);
    assert_eq!(dials_to(&w, 0, 2), 1, "quiet: dialed again only after a change");
}

// spec/sync-opens.md §1 (where to dial): a configured address given with a name is looked for by it, though nothing else
// names the key; whom it shows is known where a thing held here names that actor, as its proof stands there alone.
#[test]
fn a_configured_name_is_looked_for_at_its_address() {
    let mut w = two_nodes();
    let (_, name) = w.engine(1).names()[0];
    let a = w.address(1);
    w.configure(0, |c| c.dial = vec![(Some(name), a)]);
    w.run();
    assert_eq!(ups_to(&w, 0, 1), 1);
    assert_eq!(w.dials(0).state(&w.node(1).key.0), Some(State::Idle));
    assert_eq!(w.node(0).node.shown_by(&name), None, "a stranger");
    let mut w = contacts();
    let f = w.actor(1);
    let name = w.engine(1).names().into_iter().find(|x| x.0 == f).unwrap().1;
    assert_eq!(w.node(0).node.shown_by(&name), Some(f));
    // and after a restart, that one away
    w.power_off(1);
    w.power_off(0);
    w.power_on(0);
    assert_eq!(w.node(0).node.shown_by(&name), Some(f), "by the record");
}

// spec/sync-opens.md §1 (Redial: a quiet peer at once after a link or locator it starts
// redeeming): a quiet peer, its last dial just now, is dialed at once as the node starts
// redeeming a link.
#[test]
fn a_redemption_dials_a_quiet_peer_at_once() {
    let mut w = configured();
    w.run();
    assert!(!connected(&w, 0, 2), "quiet");
    let p = w.node(2).account.unwrap().profile;
    let link = w.make_link(2, p, Role::Read);
    w.redeem(0, &link);
    assert_eq!(dials_to(&w, 0, 2), 2);
}

// spec/sync-opens.md §1 (Redial: a link or locator it starts redeeming dials its sharer nodes at
// once): a sharer whose dial just failed is dialed at once as another redemption naming it starts.
#[test]
fn a_redemption_dials_its_sharer_at_once() {
    let mut d = Dials::default();
    d.hint(&[named(&addr(1))], T0);
    let (c, _) = d.dial(T0, MAX_PEERS).remove(0);
    d.ended(c, false, T0);
    d.changed(T0, false);
    assert!(d.dial(T0, MAX_PEERS).is_empty(), "waits out the pause");
    d.changed(T0, true);
    assert_eq!(d.dial(T0, MAX_PEERS).len(), 1);
}

// spec/sync-opens.md §1 (Redial, the same rule): a sharer being dialed as the redemption starts is
// dialed again at once when that dial fails, once; the next failure waits out the pause.
#[test]
fn a_redemption_outlives_the_dial_it_found_under_way() {
    let mut d = Dials::default();
    d.hint(&[named(&addr(1))], T0);
    let (c, _) = d.dial(T0, MAX_PEERS).remove(0);
    d.changed(T0, true);
    assert!(d.dial(T0, MAX_PEERS).is_empty(), "one dial at a time");
    d.ended(c, false, T0);
    let (c, _) = d.dial(T0, MAX_PEERS).remove(0);
    d.ended(c, false, T0);
    assert!(d.dial(T0, MAX_PEERS).is_empty(), "waits out the pause");
}

// spec/sync-opens.md §1 (own key): a node never dials its own key, whatever lists it.
#[test]
fn a_node_never_dials_its_own_key() {
    let mut w = two_nodes();
    let own = w.address(0);
    w.configure(0, |c| c.dial = vec![(None, own)]);
    w.discover(0, 0);
    w.run();
    assert_eq!(dials_to(&w, 0, 0), 0);
    assert!(w.dials(0).is_empty());
}

// spec/sync-transport.md §4 (whose it is; dialing): a node heard on the LAN is dialed there where its key is known, whichever
// came first, and a stranger heard never.
#[test]
fn who_is_known_is_dialed_on_the_lan() {
    let known = |w: &mut World| {
        let (key, name) = (w.node(2).key.0, w.engine(2).names()[0].1);
        w.configure(0, |c| c.dial = vec![(Some(name), Address { url: "peer://".into(), key })]);
    };
    for before in [false, true] {
        let mut w = stranger();
        if before {
            known(&mut w);
            w.run();
        }
        w.discover(0, 2);
        w.run();
        assert_eq!(ups_to(&w, 0, 2), usize::from(before));
        if !before {
            assert!(!w.net.dials.iter().any(|d| w.net.node_of(&d.2) == Some(2)), "a stranger is sent nothing");
            known(&mut w);
            w.run();
            assert_eq!(ups_to(&w, 0, 2), 1, "known since");
        }
    }
}

// spec/sync-transport.md §4 (dialing): who announces another's key keeps nobody from that one, though it comes up first each time
// and says that nobody sought is there.
#[test]
fn who_announces_anothers_key_holds_it_up_nowhere() {
    let mut d = Dials::default();
    let of = named(&addr(1));
    d.hint(&[DialHint { urls: vec!["peer://".into()], ..of.clone() }], T0);
    let tell = |d: &mut Dials, n: u32| d.heard(addr(n), crate::harness::said(&of.dialable, &addr(n).key), T0);
    tell(&mut d, 2);
    let (c, to) = d.dial(T0, MAX_PEERS).into_iter().find(|x| x.1 == addr(2)).expect("heard");
    assert_eq!(to, addr(2));
    d.up(c, T0);
    assert_eq!(d.seeks(c), Some(of.name));
    tell(&mut d, 3);
    d.ended(c, true, T0);
    // nor by sending the key of its listener from elsewhere
    d.heard(Address { url: "peer://10.9.9.9:9".into(), ..addr(3) }, crate::harness::said(&[0; 32], &[0; 32]), T0);
    let dialed: Vec<_> = d.dial(T0, MAX_PEERS).into_iter().map(|x| x.1).collect();
    assert!(dialed.contains(&addr(3)) && !dialed.contains(&addr(2)), "{dialed:?}");
}

/// A wall clock jump of an hour.
const JUMP: i64 = 3_600_000;

// spec/sync-opens.md §1 (dial timeout), scenario dial-bound: a dial not up `DIAL_TIMEOUT_MS`
// after it started, whatever the route does, closes as failed and is dialed again; once the
// route answers, the redial connects. spec/sync-streams.md §1 (Waits): on time with the wall
// clock moved either way while the dial waits.
#[test]
fn a_silent_dial_times_out_and_redials() {
    for jump in [0, JUMP, -JUMP] {
        let mut w = stranger();
        w.net.hang.insert(2);
        let mut w = dialing(w);
        w.flush();
        assert_eq!(dials_to(&w, 0, 2), 1);
        w.skew(0, jump);
        w.advance(DIAL_TIMEOUT_MS - 1);
        assert_eq!(dials_to(&w, 0, 2), 1, "jump {jump}: still waiting");
        w.advance(1);
        assert_eq!(dials_to(&w, 0, 2), 2, "jump {jump}: timed out, dialed again (the pause since the last dial is over)");
        w.net.hang.clear();
        w.advance(DIAL_TIMEOUT_MS);
        assert_eq!(dials_to(&w, 0, 2), 3);
        w.run();
        assert_eq!(ups_to(&w, 0, 2), 1);
    }
}

// spec/sync-opens.md §1 (Redial: it dials it again `REDIAL_MS` after its last dial): the pause
// is the node's to keep whatever its wall clock does: with both nodes' clocks gone back an hour
// while each waits to redial the other, they connect within a pause of the heal, not an hour on.
#[test]
fn a_clock_gone_back_delays_no_redial() {
    let mut w = contacts();
    w.partition(0, 1);
    w.advance(REDIAL_MS + 5_000);
    assert!(dials_to(&w, 0, 1) > 0 && !connected(&w, 0, 1), "node 0 dialed node 1 and waits to again");
    for i in [0, 1] {
        w.skew(i, -3_600_000);
    }
    w.heal();
    w.advance(2 * REDIAL_MS);
    assert!(connected(&w, 0, 1), "connected within a pause of the heal");
}

/// spec/sync-streams.md §1 (Waits): a time a stamped value is judged by (an entry's expiry) is the
/// wall clock's: with node 0's gone back the entry expires that much later; gone forward past the
/// expiry, at its next step.
fn expires_by_the_wall_clock(jump: i64) {
    let mut w = two_nodes();
    w.run();
    let at = w.node_now(0).0 + 60_000;
    let mut st = w.node(0).store.clone();
    let (b, bytes) = blob(80, Class::Durable, at);
    assert_eq!(st.log(&SID, own(b, Class::Durable, at), Some(bytes)).unwrap(), osis_proto::Code::OK);
    w.write(0, |_| ());
    w.skew(0, jump);
    if jump < 0 {
        w.advance(60_000);
        assert!(st.entry(&SID, &b).unwrap().is_some(), "not yet by the wall clock");
        w.advance(jump.unsigned_abs());
        assert!(st.entry(&SID, &b).unwrap().is_none(), "expired once the wall clock reached it");
    } else {
        w.write(0, |_| ());
        assert!(st.entry(&SID, &b).unwrap().is_none(), "expired at the next step");
    }
}

#[test]
fn an_expiry_comes_at_the_next_step_after_the_clock_jumps_past_it() {
    expires_by_the_wall_clock(JUMP);
}

#[test]
fn an_expiry_comes_later_after_the_clock_goes_back() {
    expires_by_the_wall_clock(-JUMP);
}

// spec/sync-opens.md §1 (redial): a failed dial is dialed again `REDIAL_MS` after it, not sooner
// without a change; a new address for the peer is a change: dialed at once.
// spec/sync-streams.md §1 (Waits): on time with the wall clock moved either way while it waits.
#[test]
fn a_failed_dial_waits_one_pause() {
    for jump in [0, JUMP, -JUMP] {
        let mut w = stranger();
        w.power_off(2);
        let mut w = dialing(w);
        w.flush();
        assert_eq!(dials_to(&w, 0, 2), 1);
        assert_eq!(w.dials(0).state(&w.node(2).key.0), Some(State::Idle));
        w.skew(0, jump);
        w.advance(REDIAL_MS - 1);
        assert_eq!(dials_to(&w, 0, 2), 1, "jump {jump}: within the pause");
        w.advance(1);
        assert_eq!(dials_to(&w, 0, 2), 2, "jump {jump}: dialed again on time");
        let moved = Address { url: format!("{} 192.0.2.7:9", w.address(2).url), key: w.node(2).key.0 };
        w.configure(0, |c| c.dial = vec![(c.dial[0].0, moved)]);
        w.flush();
        assert_eq!(dials_to(&w, 0, 2), 3, "a new address: dialed at once");
        w.power_on(2);
        w.advance(REDIAL_MS);
        w.run();
        assert_eq!(ups_to(&w, 0, 2), 1);
    }
}

/// A blob of `class` expiring at `expiry`.
fn blob(n: usize, class: Class, expiry: u64) -> (BlobId, Vec<u8>) {
    let mut rng = osis_crypto::SeededRng::from_u64(n as u64);
    let p = Prefix::new([n as u8; 16], Some(Time(expiry))).unwrap().with_class(class);
    let (_, bytes) = osis_blob::frame(&p, &vec![n as u8; n], &mut rng).unwrap();
    (osis_blob::blob_id(&bytes), bytes)
}

fn own(b: BlobId, class: Class, expiry: u64) -> Entry {
    Entry { blob: b, wrap: osis_sync::types::Wrap::Sealed([1; osis_crypto::WRAP_LEN]), stamp: None, own: true, class, expires: Some(Time(expiry)) }
}

const SID: Unit = Unit::Thing(Tid::from_bytes([7; 24]));

// notes/sync-driver.md, Failures: a step whose durable write fails closes the node: every
// connection closes and nothing the step queued goes, no wake is asked, and an input after takes
// nothing (a connection coming up closes at once). Opened again, it does what failed.
#[test]
fn a_failed_write_closes_the_node() {
    use osis_sync::types::Out;
    let mut w = contacts();
    assert!(connected(&w, 0, 1));
    let t = w.now().0;
    let mut st = w.node(0).store.clone();
    let (d, dx) = blob(80, Class::Durable, t + 60_000);
    assert_eq!(st.log(&SID, own(d, Class::Durable, t + 60_000), Some(dx)).unwrap(), osis_proto::Code::OK);
    // the test wrote the store beside the node: a step takes up its wake
    w.write(0, |_| ());
    // the expiry's write fails, in a step stepped by hand
    w.store_faults(0).at(0, Fault::Fail);
    w.skew(0, 61_000);
    let conns: Vec<ConnId> = w.links_of(0).iter().map(|(c, _)| *c).collect();
    let out = w.node_mut(0).node.handle(Input::Tick);
    assert!(w.node_mut(0).node.engine().closed(), "closed");
    let mut want: Vec<Out> = conns.iter().map(|c| Out::Close(*c)).collect();
    want.push(Out::Wake(None));
    assert_eq!(out, want, "every connection closes, nothing sent, no wake");
    let up = Input::Up { conn: ConnId(999), peer: w.node(1).key, rank: 0, dialed: false, listener: w.node(0).key };
    assert_eq!(w.node_mut(0).node.handle(up), vec![Out::Close(ConnId(999)), Out::Wake(None)], "a connection coming up closes");
    assert_eq!(w.node_mut(0).node.handle(Input::Tick), vec![Out::Wake(None)], "nothing more");
    // opened again (a power loss: memory gone), it writes the expiry
    w.power_off(0);
    w.store_faults(0).revive();
    w.power_on(0);
    w.run();
    let st = w.node(0).store.clone();
    assert!(st.entry(&SID, &d).unwrap().is_none(), "expired after the open");
}

// spec/commits.md §4 (No local error from peer bytes): a received commit whose apply faults here
// every time (a broken invariant of this build, planted) is set aside, pending, and reported; the
// node's steps go on and it takes what comes after (else each step failed at that commit, and
// restarted, for good).
#[test]
fn a_commit_faulting_on_apply_is_set_aside_and_sync_goes_on() {
    use crate::harness::history::{three, value_ak};
    use osis_base::{Ak, Value};
    use osis_engine::{Mutation, Reason};
    use osis_schema::core_types::NotificationKind;
    let (mut w, t, _) = three(Role::Read, 1);
    w.expect(|_, k| k.kind == osis_schema::core_types::NotificationKind::Fault);
    let write = |w: &mut World, ak: Ak, v: &str| w.write(0, |e| {
        let mut m = Mutation::new();
        m.set(t, &ak, &Value::Str(v.into())).unwrap();
        e.commit(m).unwrap().unwrap()
    });
    let c = write(&mut w, value_ak(), "set aside");
    w.engine(2).core.faults.apply_fault = Some(c);
    write(&mut w, Ak::new("u:w.0").unwrap(), "after");
    w.run();
    assert_eq!(w.closes, 0, "no step failed");
    let e = w.engine(2);
    assert_eq!(e.get(&t, &Ak::new("u:w.0").unwrap()).unwrap(), Some(Value::Str("after".into())));
    assert_ne!(e.get(&t, &value_ak()).unwrap(), Some(Value::Str("set aside".into())));
    assert_eq!(e.pending().into_iter().find(|(x, _)| *x == c).map(|(_, r)| r), Some(Reason::Fault));
    let told = e.noted().iter().any(|(n, _)| n.kind == NotificationKind::Fault && n.commit == Some(c));
    assert!(told, "reported");
}

/// `three(Role::Read, 1)` with a write at node 0 of `v` under `ak`: the commit.
fn write_at_0(w: &mut World, t: Tid, ak: &str, v: &str) -> osis_base::CommitId {
    use osis_base::{Ak, Value};
    w.write(0, |e| {
        let mut m = osis_engine::Mutation::new();
        m.set(t, &Ak::new(ak).unwrap(), &Value::Str(v.into())).unwrap();
        e.commit(m).unwrap().unwrap()
    })
}

/// Node 2's value of `ak` on `t`.
fn at_2(w: &mut World, t: Tid, ak: &str) -> Option<osis_base::Value> {
    w.engine(2).get(&t, &osis_base::Ak::new(ak).unwrap()).unwrap()
}

// notes/sync-driver.md, Failures: only a local fault fails a
// step. Bytes a peer sends that decode to no frame close that connection alone: the node stays
// open, and what is written after reaches it.
#[test]
fn a_malformed_frame_closes_its_connection_alone() {
    use crate::harness::history::three;
    let (mut w, t, _) = three(Role::Read, 1);
    let conns = w.links_of(2);
    let (conn, _) = conns[0];
    w.deliver(2, Input::Bytes { conn, bytes: vec![0xff; 64] });
    assert!(!w.links_of(2).iter().any(|(c, _)| *c == conn), "that connection closed");
    assert!(!w.engine(2).closed(), "the node open");
    assert!(conns[1..].iter().all(|c| w.links_of(2).contains(c)), "its other connections up");
    write_at_0(&mut w, t, "u:w.0", "after");
    w.run();
    assert_eq!(w.closes, 0, "no step failed");
    assert_eq!(at_2(&mut w, t, "u:w.0"), Some(osis_base::Value::Str("after".into())));
}

// notes/sync-driver.md, Failures: only a local fault fails a step. An entry whose
// opening the engine refuses with no store failure (planted, as a refusal of a peer's bytes) is
// left unopened: the node stays open and takes what comes after (else the step failed and
// closed the node, and every step after it, at each open).
#[test]
fn a_refused_entry_is_set_aside_and_sync_goes_on() {
    use crate::harness::history::three;
    let (mut w, t, _) = three(Role::Read, 1);
    let c = write_at_0(&mut w, t, "u:v.0", "refused");
    let blobs = w.engine(0).commit_blobs(&c).unwrap();
    w.engine(2).core.faults.open_fault = blobs.iter().copied().collect();
    write_at_0(&mut w, t, "u:w.0", "after");
    w.run();
    assert_eq!(w.closes, 0, "no step failed");
    assert_eq!(at_2(&mut w, t, "u:w.0"), Some(osis_base::Value::Str("after".into())));
    assert_ne!(at_2(&mut w, t, "u:v.0"), Some(osis_base::Value::Str("refused".into())), "the refused entry is not opened");
}

// a failed step sends nothing it queued (notes/sync-driver.md, Failures): here a listener's
// Hello, queued as the connection came up in a step whose store write failed, closing the node;
// the dialer sees a dropped connection, and its next dial, once the node opened again, comes up
// whole.
#[test]
fn a_failed_step_sends_nothing_it_queued() {
    let mut w = stranger();
    let t = w.now().0;
    let mut st = w.node(2).store.clone();
    let (d, dx) = blob(80, Class::Durable, t + 60_000);
    assert_eq!(st.log(&SID, own(d, Class::Durable, t + 60_000), Some(dx)).unwrap(), osis_proto::Code::OK);
    // node 2's clock past the expiry: its next step writes it, and that write fails
    w.skew(2, 61_000);
    w.store_faults(2).at(0, Fault::Fail);
    w.trace = true;
    let mut w = dialing(w);
    w.flush();
    let failed: Vec<_> = w.stepped.iter().filter(|(i, f, _)| *i == 2 && *f).collect();
    assert_eq!(failed.len(), 1, "{:?}", w.stepped);
    assert_eq!(failed[0].2, 0, "the failed step sent nothing");
    assert_eq!(w.closes, 1);
    w.run();
    let st = w.node(2).store.clone();
    assert!(st.entry(&SID, &d).unwrap().is_none(), "the write landed after the open");
    assert!(ups_to(&w, 0, 2) >= 1);
}

// ---- the dial rules alone, on `Dials` ----

/// Dial peers per unit, set by the test.
#[derive(Default)]
struct Table {
    peers: BTreeMap<Unit, Arc<Vec<DialHint>>>,
    due: Vec<Unit>,
}

impl Table {
    /// S's dial peers are found at `a`, each by a name of its own.
    fn set(&mut self, s: Unit, a: Vec<Address>) {
        self.peers.insert(s, Arc::new(a.iter().map(named).collect()));
        self.due.push(s);
    }
}

/// Whoever is found at `a`, by a name its key gives.
fn named(a: &Address) -> DialHint {
    let mut name = a.key;
    name[30] = 7;
    DialHint { name, dialable: a.key, urls: vec![a.url.clone()] }
}

impl Peers for Table {
    fn due(&mut self) -> Vec<Unit> {
        std::mem::take(&mut self.due)
    }
    fn peers(&mut self, s: &Unit) -> Arc<Vec<DialHint>> {
        self.peers.get(s).cloned().unwrap_or_default()
    }
}

fn addr(n: u32) -> Address {
    let mut key = [0u8; 32];
    key[..4].copy_from_slice(&n.to_be_bytes());
    key[31] = 1;
    Address { url: format!("peer://10.0.0.1:{}", n % 60_000 + 1), key }
}

const T0: Mono = Mono(1_000_000);

// spec/sync-opens.md §1 (where to dial): addresses are priorities: the dial peers of a unit it
// syncs first, then a link's, then configured; a reason withdrawn forgets the candidate.
#[test]
fn candidates_dial_by_priority() {
    let mut d = Dials::default();
    let mut t = Table::default();
    d.configure(&[(Some([1; 32]), addr(1))], T0);
    d.hint(&[named(&addr(2))], T0);
    t.set(SID, vec![addr(3)]);
    d.settle_peers(&mut t, T0);
    let order: Vec<[u8; 32]> = d.dial(T0, MAX_PEERS).into_iter().map(|(_, a)| a.key).collect();
    assert_eq!(order, [addr(3).key, addr(2).key, addr(1).key]);
    t.set(SID, vec![]);
    d.settle_peers(&mut t, T0);
    assert_eq!(d.state(&addr(3).key), Some(State::Dialing(ConnId(1))), "kept while its dial lasts");
    d.ended(ConnId(1), false, T0);
    assert_eq!(d.state(&addr(3).key), None, "no reason left: forgotten");
}

// spec/sync-transport.md §1 Whose addresses: what a dial list names is dialed at a global address alone, until a link its
// user redeems, its user or its own LAN gives that very address too
#[test]
fn an_address_others_list_is_dialed_within_the_global_ones() {
    let (mut d, mut t) = (Dials::default(), Table::default());
    let a = addr(1);
    t.set(SID, vec![a.clone()]);
    d.settle_peers(&mut t, T0);
    assert_eq!(d.within(&a), Within::Global, "a dial list");
    let other = "peer://10.0.0.9:1";
    d.hint(&[DialHint { name: [1; 32], dialable: a.key, urls: vec![other.into()] }], T0);
    d.configure(&[(None, Address { url: "peer://10.0.0.8:1".into(), ..a.clone() })], T0);
    assert_eq!(d.within(&a), Within::Global, "other addresses of the key");
    assert_eq!(d.within(&Address { url: other.into(), ..a.clone() }), Within::Private, "a link");
    d.configure(&[(None, a.clone())], T0);
    assert_eq!(d.within(&a), Within::Anywhere, "configured");
    d.configure(&[], T0);
    assert_eq!(d.within(&a), Within::Global);
    d.heard(a.clone(), crate::harness::said(&[0; 32], &[0; 32]), T0);
    assert_eq!(d.within(&a), Within::Anywhere, "heard on the LAN");
}

// spec/sync-opens.md §1 Where to dial, Redial: a key given at two addresses is dialed at both at once, so one that
// answers nothing, or one a writer made up for another's key, holds up no other. The first up serves: the other dial
// ends, and says nothing against its address.
#[test]
fn an_address_holds_up_no_other_of_its_key() {
    let (mut d, mut t) = (Dials::default(), Table::default());
    let honest = addr(1);
    let bogus = Address { url: "peer://10.0.0.0:1".into(), ..honest.clone() };
    t.set(SID, vec![bogus.clone(), honest.clone()]);
    d.settle_peers(&mut t, T0);
    let dials: BTreeMap<Address, ConnId> = d.dial(T0, MAX_PEERS).into_iter().map(|(c, a)| (a, c)).collect();
    assert_eq!(dials.keys().collect::<Vec<_>>(), [&bogus, &honest]);
    assert_eq!(d.dial(T0, MAX_PEERS), [], "one dial an address");
    let up = dials[&honest];
    assert_eq!(d.up(up, T0), [dials[&bogus]], "the others end");
    assert_eq!(d.dialed_conns(), [up]);
    d.ended(dials[&bogus], false, T0);
    assert_eq!((d.state(&honest.key), d.dial(T0, MAX_PEERS)), (Some(State::Up(up)), vec![]));
    d.ended(up, false, T0);
    let later = Mono(T0.0 + REDIAL_MS);
    d.tick(later);
    assert_eq!(d.dial(later, MAX_PEERS).into_iter().map(|x| x.1).collect::<Vec<_>>(), [honest.clone(), bogus.clone()], "first where it came up");
}

// spec/sync-opens.md §1 (Whom to dial; Redial): no key has a second dial before each due one has its first, so many
// addresses of one take no slot from another; and one address failing is dialed again while another is silent.
#[test]
fn each_due_key_is_dialed_before_any_is_twice() {
    let (mut d, mut t) = (Dials::default(), Table::default());
    let many: Vec<Address> = (1..4).map(|n| Address { url: format!("peer://10.0.0.{n}:1"), ..addr(1) }).collect();
    t.set(SID, many);
    d.settle_peers(&mut t, T0);
    d.configure(&[(Some([2; 32]), addr(2))], T0);
    let first = d.dial(T0, 2);
    assert_eq!(first.iter().map(|x| x.1.key).collect::<Vec<_>>(), [addr(1).key, addr(2).key]);
    d.ended(first[0].0, false, T0);
    assert_eq!(d.dial(T0, MAX_PEERS).len(), 2, "its other addresses");
    let later = Mono(T0.0 + REDIAL_MS);
    d.tick(later);
    assert_eq!(d.dial(later, MAX_PEERS).into_iter().map(|x| x.1).collect::<Vec<_>>(), [first[0].1.clone()]);
}

// spec/sync-opens.md §1 (Redial): with fewer slots than a key has addresses, all silent, each has its turn, however many a
// writer made up before the true one; one withdrawn and given again while it is dialed is dialed once.
#[test]
fn many_addresses_of_a_key_take_turns() {
    let (mut d, mut t) = (Dials::default(), Table::default());
    let many: Vec<Address> = (1..6).map(|n| Address { url: format!("peer://10.0.0.{n}:1"), ..addr(1) }).collect();
    for x in [many.clone(), vec![], many.clone()] {
        t.set(SID, x);
        d.settle_peers(&mut t, T0);
        d.dial(T0, 2);
    }
    let to: std::collections::BTreeSet<Address> = d.dialed_conns().into_iter().chain(d.dial(T0, MAX_PEERS).into_iter().map(|x| x.0)).filter_map(|c| d.dialed_to(c)).collect();
    assert_eq!((to.len(), d.dialed_conns().len()), (5, 5));
    let (mut d, mut dialed) = (Dials::default(), std::collections::BTreeSet::new());
    t.set(SID, many.clone());
    for n in 0..3 {
        let now = Mono(T0.0 + n * DIAL_TIMEOUT_MS);
        d.settle_peers(&mut t, now);
        d.tick(now);
        for (c, a) in d.dial(now, 2) {
            d.ended(c, false, Mono(now.0 + DIAL_TIMEOUT_MS));
            dialed.insert(a);
        }
    }
    assert_eq!(dialed.len(), many.len());
}

// spec/sync-opens.md §1 (Redial): each address of a key is tried again a pause after it failed itself: the node wakes for the first
#[test]
fn a_key_wakes_for_its_first_address_due() {
    let (mut d, mut t) = (Dials::default(), Table::default());
    t.set(SID, (1..3).map(|n| Address { url: format!("peer://10.0.0.{n}:1"), ..addr(1) }).collect());
    d.settle_peers(&mut t, T0);
    let mut to = Vec::new();
    for now in [T0, Mono(T0.0 + 10_000)] {
        d.tick(now);
        for (c, a) in d.dial(now, 1) {
            d.ended(c, false, now);
            to.push(a);
        }
    }
    assert!(to.len() == 2 && to[0] != to[1]);
    let at = d.next_wake().unwrap();
    assert!(at < Mono(T0.0 + 10_000 + REDIAL_MS), "{at:?}");
    d.tick(at);
    assert_eq!(d.dial(at, 1).into_iter().map(|x| x.1).collect::<Vec<_>>(), to[..1]);
}

// spec/sync-opens.md §1 (Redial): a key's further dials give way to a due key with none, its first never does, and one
// that gave way is no failed address.
#[test]
fn a_keys_further_dials_give_way_to_another_key() {
    let (mut d, mut t) = (Dials::default(), Table::default());
    t.set(SID, (1..4).map(|n| Address { url: format!("peer://10.0.0.{n}:1"), ..addr(1) }).collect());
    d.settle_peers(&mut t, T0);
    let all: Vec<ConnId> = d.dial(T0, 3).into_iter().map(|x| x.0).collect();
    assert_eq!((all.len(), d.yields(T0, 3)), (3, vec![]), "nobody else is due");
    d.configure(&(2..6).map(|n| (Some([n as u8; 32]), addr(n))).collect::<Vec<_>>(), T0);
    assert_eq!(d.yields(T0, 3), [all[2], all[1]], "not its first");
    let keys: Vec<[u8; 32]> = d.dial(T0, 3).into_iter().map(|x| x.1.key).collect();
    assert_eq!(keys, [addr(2).key, addr(3).key]);
    assert_eq!(d.yields(T0, 3), [], "each key has one");
    assert_eq!(d.dial(T0, MAX_PEERS).len(), 4, "the other keys and the two addresses that gave way");
}

// spec/sync-opens.md §1 (Redial): two dials of a key come up together: the second, ended as the first came, is closed and
// no session of this node's.
#[test]
fn a_dial_that_comes_up_as_it_ends_is_closed() {
    use osis_sync::Out;
    let mut a = real_node(1, [1; 32], vec![]);
    let mut b = real_node(2, [2; 32], vec![]);
    let root = b.engine().root();
    let urls = vec!["peer://10.0.0.1:1".to_string(), "peer://10.0.0.2:1".to_string()];
    let peers = vec![DialHint { name: b.engine().name_on(&root).unwrap(), dialable: [2; 32], urls }];
    let link = osis_blob::Link::Locator(b.engine().locator(&root, peers).unwrap());
    let me = a.engine().root();
    assert_eq!(a.redeem(&link, me).unwrap(), osis_sync::types::Waiting::Pending);
    let dials: Vec<ConnId> = a.handle(Input::Wrote).into_iter().filter_map(|o| if let Out::Dial(c, ..) = o { Some(c) } else { None }).collect();
    assert_eq!(dials.len(), 2);
    let key = osis_sync::NodeKey([2; 32]);
    let mut up = |conn| a.handle(Input::Up { conn, peer: key, rank: 0, dialed: true, listener: key });
    let closes = |out: &[Out]| out.iter().filter_map(|o| if let Out::Close(c) = o { Some(*c) } else { None }).collect::<Vec<_>>();
    assert_eq!(closes(&up(dials[0])), [dials[1]]);
    let late = up(dials[1]);
    assert_eq!(closes(&late), [dials[1]]);
    assert!(!late.iter().any(|o| matches!(o, Out::Send(..))), "no session");
    assert_eq!(a.connections(), 1);
}

// spec/sync-opens.md §1 (where to dial: addresses are priorities): a waiting candidate's best
// reason withdrawn, it waits at the priority of the reasons left.
#[test]
fn a_withdrawn_reason_moves_a_waiting_candidate() {
    let mut d = Dials::default();
    d.hint(&[named(&addr(1))], T0);
    d.offer(Why::Configured, Some(named(&addr(1)).name), addr(1), T0);
    d.offer(Why::Hint, Some(named(&addr(2)).name), addr(2), T0);
    d.hint(&[], T0);
    let first: Vec<[u8; 32]> = d.dial(T0, 1).into_iter().map(|(_, a)| a.key).collect();
    assert_eq!(first, [addr(2).key], "a hint before what is configured");
}

// spec/sync-opens.md §1 (Redial: it dials it again `REDIAL_MS` after its last dial): a dial
// ending exactly `REDIAL_MS` after it is due at once.
#[test]
fn a_dial_ending_a_pause_after_it_is_due_at_once() {
    let mut d = Dials::default();
    d.hint(&[named(&addr(1))], T0);
    let (c, _) = d.dial(T0, MAX_PEERS).remove(0);
    let at = Mono(T0.0 + REDIAL_MS);
    d.ended(c, false, at);
    assert_eq!(d.dial(at, MAX_PEERS).len(), 1);
}

// spec/sync-opens.md §1 (whom to dial): `max_peers` counts connections sharing something and dials
// in flight; a connection up and sharing nothing frees its slot, one sharing holds it.
#[test]
fn max_peers_counts_sharing_connections() {
    let mut d = Dials::default();
    d.hint(&[named(&addr(1)), named(&addr(2)), named(&addr(3))], T0);
    let first = d.dial(T0, 1);
    assert_eq!(first.len(), 1);
    assert!(d.dial(T0, 1).is_empty(), "a dial in flight takes the slot");
    let c = first[0].0;
    d.up(c, T0);
    d.sharing(c, true);
    assert!(d.dial(T0, 1).is_empty(), "a sharing connection takes the slot");
    d.sharing(c, false);
    assert_eq!(d.dial(T0, 1).len(), 1, "sharing nothing: the slot is free");
}

// spec/sync-opens.md §1 (whom to dial): connections others made take no slot, whatever they share: strangers that
// dial in and name a thing this node wants leave it dialing whom it would.
#[test]
fn who_dials_in_takes_no_slot() {
    let mut d = Dials::default();
    for n in 1..=3 {
        d.sharing(ConnId(ConnId::ACCEPTED | n), true);
    }
    d.hint(&[named(&addr(1))], T0);
    assert_eq!(d.dial(T0, 1).len(), 1);
}

// spec/sync-opens.md §1 (redial; keep or close): a candidate not connected is due `REDIAL_MS`
// after its last dial; one whose connection closed sharing nothing only after a change, and
// still no sooner than `REDIAL_MS` after its last dial, so changes on every step dial it at most
// once per `REDIAL_MS`.
#[test]
fn a_quiet_candidate_waits_for_a_change() {
    let at = |ms: u64| Mono(T0.0 + ms);
    let mut d = Dials::default();
    d.hint(&[named(&addr(1)), named(&addr(2))], T0);
    let cs: Vec<ConnId> = d.dial(T0, MAX_PEERS).into_iter().map(|(c, _)| c).collect();
    d.ended(cs[0], false, at(10));
    d.up(cs[1], T0);
    d.ended(cs[1], true, at(10));
    d.tick(at(REDIAL_MS));
    let due: Vec<[u8; 32]> = d.dial(at(REDIAL_MS), MAX_PEERS).into_iter().map(|(_, a)| a.key).collect();
    assert_eq!(due, [addr(1).key], "the failed one by time; the quiet one waits");
    d.tick(at(10 * REDIAL_MS));
    assert!(d.dial(at(10 * REDIAL_MS), MAX_PEERS).is_empty() && d.next_wake().is_none());
    // a change: dialed at once (its last dial is long past)
    d.changed(at(10 * REDIAL_MS), false);
    let (c, a) = d.dial(at(10 * REDIAL_MS), MAX_PEERS).remove(0);
    assert_eq!(a.key, addr(2).key);
    d.up(c, at(10 * REDIAL_MS));
    d.ended(c, true, at(10 * REDIAL_MS + 5));
    // a change on every step: no sooner than `REDIAL_MS` after the last dial
    for ms in (10 * REDIAL_MS + 6..11 * REDIAL_MS).step_by(1000) {
        d.changed(at(ms), false);
        d.tick(at(ms));
        assert!(d.dial(at(ms), MAX_PEERS).is_empty(), "at {ms}");
    }
    d.tick(at(11 * REDIAL_MS));
    assert_eq!(d.dial(at(11 * REDIAL_MS), MAX_PEERS).len(), 1);
}

// spec/sync-opens.md §1 (whom to dial; redial): due dials go by priority, then the longest
// undialed first: silent candidates that time out together never keep the others from a slot.
#[test]
fn due_dials_take_turns() {
    let mut d = Dials::default();
    d.hint(&[named(&addr(1)), named(&addr(2)), named(&addr(3))], T0);
    let mut seen = Vec::new();
    let mut now = T0;
    for _ in 0..3 {
        let (c, a) = d.dial(now, 1).remove(0);
        seen.push(a.key);
        now = Mono(now.0 + DIAL_TIMEOUT_MS);
        d.ended(c, false, now);
        d.tick(now);
    }
    seen.sort();
    assert_eq!(seen, [addr(1).key, addr(2).key, addr(3).key], "each in turn");
}

// spec/sync-opens.md §1 (whom to dial): a name is looked for by every key it is known with until nobody is to be shown
// there any more, whichever connection met it, and again once somebody is.
#[test]
fn a_name_met_is_dialed_by_none_of_its_keys() {
    let later = |n: u64| Mono(T0.0 + n * REDIAL_MS);
    let mut d = Dials::default();
    let (a, b) = (named(&addr(1)), DialHint { name: named(&addr(1)).name, ..named(&addr(2)) });
    d.hint(&[a.clone(), b], T0);
    let (first, _) = d.dial(T0, 1).remove(0);
    d.up(first, T0);
    d.found(first, a.name, Some(ActorId::from_bytes([9; 32])), T0);
    d.cover(a.name, [].into(), T0);
    for n in 1..4 {
        d.changed(later(n), false);
        d.tick(later(n));
        assert_eq!(d.dial(later(n), MAX_PEERS), []);
    }
    // another actor is to be shown there: dialed beside the connection that is up
    d.cover(a.name, [Some(ActorId::from_bytes([8; 32]))].into(), later(4));
    assert_eq!(d.dial(later(4), MAX_PEERS).len(), 2);
}

// spec/sync-opens.md §1 (where to dial): an address with no name serves the names known with its key, and with none of these is
// not dialed.
#[test]
fn an_address_with_no_name_serves_the_names_known() {
    let mut d = Dials::default();
    let (bare, other) = (addr(1), addr(2));
    d.configure(&[(None, bare.clone())], T0);
    d.hint(&[named(&other)], T0);
    let dials: Vec<_> = d.dial(T0, MAX_PEERS).into_iter().map(|x| x.1).collect();
    assert_eq!(dials, std::slice::from_ref(&other), "nobody to look for at the first");
    let listed = Address { url: "peer://10.0.0.9:9".into(), ..bare.clone() };
    d.hint(&[named(&other), named(&listed)], T0);
    let dials = d.dial(T0, MAX_PEERS);
    assert_eq!(dials.iter().map(|x| x.1.clone()).collect::<BTreeSet<_>>(), [listed.clone(), bare].into());
    d.up(dials[0].0, T0);
    assert_eq!(d.seeks(dials[0].0), Some(named(&listed).name));
}

// spec/sync-opens.md §1 (where to dial): an address says where a key is, whoever gives it: each name of the key is looked
// for at each, and one found there and sharing nothing keeps the others from nothing.
#[test]
fn every_name_of_a_key_is_looked_for_at_each_of_its_addresses() {
    let mut d = Dials::default();
    let (n, f) = ([1; 32], [2; 32]);
    let quic = Address { url: "quic://10.0.0.2:4040".into(), key: addr(1).key };
    d.configure(&[(Some(n), quic.clone())], T0);
    let (c, _) = d.dial(T0, MAX_PEERS).remove(0);
    d.up(c, T0);
    d.found(c, n, None, T0);
    d.ended(c, true, T0);
    let unreachable = Address { url: "peer://".into(), ..quic.clone() };
    d.hint(&[DialHint { name: f, dialable: quic.key, urls: vec![unreachable.url] }], T0);
    let (c, to) = d.dial(T0, MAX_PEERS).remove(0);
    d.up(c, T0);
    assert!(to == quic && d.seeks(c) == Some(f), "at once, where the key came up: {to:?}");
    d.found(c, f, Some(ActorId::from_bytes([9; 32])), T0);
    d.cover(f, [].into(), T0);
    assert_eq!(d.dial(T0, MAX_PEERS), [], "nobody is looked for again");
}

// spec/sync-opens.md §1 (where to dial), §2 (Exchange 1): a connection looks for one name of its key, and another, whenever it
// came, is looked for at once as that ends.
#[test]
fn a_name_that_comes_while_its_key_is_dialed_waits_for_no_pause() {
    let quic = Address { url: "quic://10.0.0.2:4040".into(), key: addr(1).key };
    let of = |name| DialHint { name, dialable: quic.key, urls: vec!["peer://".into()] };
    for late in [false, true] {
        let mut d = Dials::default();
        d.configure(&[(Some([1; 32]), quic.clone())], T0);
        let (c, _) = d.dial(T0, MAX_PEERS).remove(0);
        let redeem = |d: &mut Dials| d.hint(&[of([2; 32])], T0);
        if !late {
            redeem(&mut d);
        }
        d.up(c, T0);
        if late {
            redeem(&mut d);
        }
        assert_eq!(d.seeks(c), Some([1; 32]), "late: {late}");
        d.found(c, [1; 32], None, T0);
        d.ended(c, true, T0);
        let (c, to) = d.dial(T0, MAX_PEERS).remove(0);
        d.up(c, T0);
        assert_eq!((to, d.seeks(c)), (quic.clone(), Some([2; 32])));
    }
}

// spec/sync-opens.md §1 (whom to dial): one found that is shown nobody yet, its keys not known, keeps its connection and no
// other name of the key: these are dialed at once, whether it closes or not, and it is dialed on no second one while it is up.
#[test]
fn one_found_and_shown_nobody_keeps_no_other_name_waiting() {
    let at = addr(1);
    let (known, link) = ([1; 32], [2; 32]);
    let mut d = Dials::default();
    d.configure(&[(Some(known), at.clone())], T0);
    let (c, _) = d.dial(T0, MAX_PEERS).remove(0);
    d.hint(&[DialHint { name: link, dialable: at.key, urls: vec![at.url.clone()] }], T0);
    d.changed(T0, true);
    d.up(c, T0);
    assert_eq!(d.seeks(c), Some(known));
    d.found(c, known, None, T0);
    let (other, _) = d.dial(T0, MAX_PEERS).remove(0);
    d.up(other, T0);
    assert_eq!(d.seeks(other), Some(link));
    d.found(other, link, Some(ActorId::from_bytes([9; 32])), T0);
    d.cover(link, [].into(), T0);
    let later = Mono(T0.0 + REDIAL_MS);
    d.tick(later);
    assert_eq!(d.dial(later, MAX_PEERS), [], "it is up");
    d.ended(c, false, later);
    assert_eq!(d.dial(later, MAX_PEERS).len(), 1, "looked for again");
}

// spec/sync-opens.md §1 (Redial): a link followed while its peer is being dialed waits for no pause where that dial comes up and is
// cut before the peer said who is there; one cut so again does
#[test]
fn a_link_whose_peers_connection_is_cut_unanswered_dials_at_once() {
    let mut d = Dials::default();
    let peer = named(&addr(1));
    d.hint(std::slice::from_ref(&peer), T0);
    let cut = |d: &mut Dials, redeemed: bool| {
        let (c, _) = d.dial(T0, MAX_PEERS).remove(0);
        if redeemed {
            d.changed(T0, true);
        }
        d.up(c, T0);
        assert_eq!(d.seeks(c), Some(peer.name));
        d.ended(c, false, T0);
    };
    cut(&mut d, true);
    cut(&mut d, false);
    assert_eq!(d.dial(T0, MAX_PEERS), [], "no second time");
}

// spec/sync-opens.md §1 (Redial): each actor is shown at a name once a pause: another that comes to be shown there, as one
// that joined does once the link's actor is done, goes at once.
#[test]
fn another_to_show_is_dialed_for_at_once() {
    let mut d = Dials::default();
    let [link, joined] = [1, 2].map(|n| ActorId::from_bytes([n; 32]));
    let at = named(&addr(1));
    d.hint(std::slice::from_ref(&at), T0);
    let show = |d: &mut Dials, own: ActorId| {
        let (c, _) = d.dial(T0, MAX_PEERS).pop().expect("due");
        d.up(c, T0);
        d.found(c, at.name, Some(own), T0);
        d.cover(at.name, [].into(), T0);
        d.ended(c, true, T0);
    };
    show(&mut d, link);
    d.cover(at.name, [Some(joined)].into(), T0);
    show(&mut d, joined);
    // the same one again: a peer that closes each is not dialed without a pause
    d.cover(at.name, [Some(joined)].into(), T0);
    d.changed(T0, false);
    assert_eq!(d.dial(T0, MAX_PEERS), []);
    let later = Mono(T0.0 + REDIAL_MS);
    d.tick(later);
    assert_eq!(d.dial(later, MAX_PEERS).len(), 1);
}

// spec/sync-opens.md §1 (Redial): a dial that fails says something of the address: whatever names are looked for there,
// one dial per pause.
#[test]
fn a_dead_address_is_dialed_once_a_pause_for_all_its_names() {
    let mut d = Dials::default();
    let hints: Vec<DialHint> = (0..5).map(|n| DialHint { name: [n; 32], ..named(&addr(1)) }).collect();
    d.hint(&hints, T0);
    for n in 0..3 {
        let now = Mono(T0.0 + n * REDIAL_MS);
        d.tick(now);
        let (c, _) = d.dial(now, MAX_PEERS).remove(0);
        d.ended(c, false, now);
        assert_eq!(d.dial(now, MAX_PEERS), []);
    }
}

// spec/sync-transport.md §4 (dialing): what a node remembers of its discoveries is bounded: past
// `DISCOVERED_KEEP` the oldest is forgotten.
#[test]
fn discoveries_kept_are_bounded() {
    for over in [0, 1] {
        let mut d = Dials::default();
        let of = named(&addr(0));
        d.heard(addr(1), crate::harness::said(&of.dialable, &addr(1).key), T0);
        (2..=DISCOVERED_KEEP as u32 + over).for_each(|i| d.heard(addr(i), crate::harness::said(&[0; 32], &[0; 32]), T0));
        d.hint(&[of], T0);
        assert_eq!(d.dial(T0, MAX_PEERS).into_iter().any(|x| x.1 == addr(1)), over == 0, "{over}");
    }
}

/// Work of `steps` steps with nothing due, and of one unit's peers moving, at `n`
/// candidates waiting.
fn work_at(n: u32) -> (u64, u64) {
    let mut d = Dials::default();
    let mut t = Table::default();
    let sid = |k: u32| {
        let mut b = [0u8; 24];
        b[..4].copy_from_slice(&k.to_be_bytes());
        Unit::Thing(Tid::from_bytes(b))
    };
    // two candidates per unit
    for k in 0..n / 2 {
        t.set(sid(k), vec![addr(2 * k), addr(2 * k + 1)]);
    }
    d.settle_peers(&mut t, T0);
    let conns: Vec<ConnId> = d.dial(T0, usize::MAX).into_iter().map(|(c, _)| c).collect();
    for c in conns {
        d.ended(c, false, T0);
    }
    let w0 = d.work().touched;
    for s in 1..100u64 {
        let now = Mono(T0.0 + s);
        d.settle_peers(&mut t, now);
        d.tick(now);
        assert!(d.dial(now, usize::MAX).is_empty());
    }
    let idle = d.work().touched - w0;
    let w1 = d.work().touched;
    t.set(sid(0), vec![addr(n + 1)]);
    d.settle_peers(&mut t, Mono(T0.0 + 100));
    (idle, d.work().touched - w1)
}

// spec/sync-opens.md §1 (whom to dial), counted at n and 10n: steps with nothing due touch no
// candidate; one unit's dial peers moving touches that unit's candidates only (the same at
// n and 10n).
#[test]
fn dial_work_follows_change() {
    let (idle_n, one_n) = work_at(400);
    let (idle_10n, one_10n) = work_at(4_000);
    assert_eq!((idle_n, idle_10n), (0, 0));
    assert!(one_n > 0 && one_10n == one_n, "one unit's change: {one_n} at n, {one_10n} at 10n");
}

#[derive(Default)]
struct Record(Vec<String>);

impl osis_sync::Links for Record {
    fn dial(&mut self, conn: ConnId, _: &Address, _: Within) {
        self.0.push(format!("dial {}", conn.0));
    }
    fn send(&mut self, conn: ConnId, _: &[u8]) {
        self.0.push(format!("send {}", conn.0));
    }
    fn close(&mut self, conn: ConnId) {
        self.0.push(format!("close {}", conn.0));
    }
    fn wake(&mut self, at: Option<osis_base::Mono>) {
        self.0.push(format!("wake {at:?}"));
    }
}

// Sync's one place of outputs, notes/sync-driver.md, The step: sends and dials leave
// in the order made, closes after them, then one wake, the last given (none given: the wake left
// as it was).
#[test]
fn apply_orders_closes_and_the_wake_last() {
    let a = Address { url: String::new(), key: [0; 32] };
    let mut r = Record::default();
    osis_sync::apply(vec![osis_sync::Out::Wake(Some(osis_base::Mono(9))), osis_sync::Out::Close(ConnId(1)), osis_sync::Out::Send(ConnId(2), vec![]), osis_sync::Out::Wake(Some(osis_base::Mono(4))), osis_sync::Out::Dial(ConnId(3), a.clone(), Within::Anywhere), osis_sync::Out::Send(ConnId(1), vec![])], &mut r);
    assert_eq!(r.0, ["send 2", "dial 3", "send 1", "close 1", "wake Some(Mono(4))"]);
    let mut r = Record::default();
    osis_sync::apply(vec![osis_sync::Out::Dial(ConnId(3), a, Within::Anywhere)], &mut r);
    assert_eq!(r.0, ["dial 3"]);
}

// ---- by hand: the product's links over real QUIC ----

/// A node over in-memory disks, on the system clock, configured to dial `dial`.
fn real_node(seed: u64, key: [u8; 32], dial: Vec<(Option<osis_sync::opens::Name>, Address)>) -> osis_sync::Node {
    use osis_crypto::SeededRng;
    use osis_store::{MemoryBackend, MemoryRoot};
    let clock: Arc<dyn osis_base::Clock> = Arc::new(osis_base::SystemClock);
    let [part, store] = osis_store::Store::create_parts(Box::new(MemoryBackend::new()), Box::new(MemoryRoot::new()), Default::default(), &mut SeededRng::from_u64(seed ^ 3)).unwrap();
    let store = osis_sync::Store::open(store, Box::new(SeededRng::from_u64(seed ^ 1))).unwrap();
    let engine = osis_engine::Engine::create(part, store.cipher(), clock, Box::new(SeededRng::from_u64(seed))).unwrap();
    let cfg = osis_sync::SyncConfig { key: Some(osis_sync::NodeKey(key)), dial, ..osis_sync::SyncConfig::default() };
    osis_sync::Node::open(engine, store, cfg, Box::new(SeededRng::from_u64(seed ^ 2)))
}

/// Node A, handed B's locator and told its address, dials B over `ta`/`tb` (B listening at `url`) through
/// `TransportLinks`: the dial comes up and B's session answers (Hello, proofs, opens).
async fn dial_up<T: osis_transport::Transport>(ta: T, tb: T, url: &str) {
    use osis_sync::driver::links::TransportLinks;
    use osis_transport::StaticSecret;
    let clock: Arc<dyn osis_base::Clock> = Arc::new(osis_base::SystemClock);
    let (sa, sb) = (StaticSecret::from_bytes([0xa1; 32]), StaticSecret::from_bytes([0xb2; 32]));
    let mut b = real_node(2, sb.public_key(), vec![]);
    let mut lb = TransportLinks::new(Arc::new(tb), clock.clone());
    let addr_b = lb.listen(osis_sync::Listening::Urls, &[url.to_string()], &sb).await.unwrap().remove(0);
    let mut a = real_node(1, sa.public_key(), vec![(None, addr_b.clone())]);
    let mut la = TransportLinks::new(Arc::new(ta), clock.clone());
    let root = b.engine().root();
    let peers = vec![DialHint { name: b.engine().name_on(&root).expect("it writes its node root"), dialable: addr_b.key, urls: vec![addr_b.url.clone()] }];
    let link = osis_blob::Link::Locator(b.engine().locator(&root, peers).expect("a locator"));
    let me = a.engine().root();
    assert_eq!(a.redeem(&link, me).unwrap(), osis_sync::types::Waiting::Pending);
    // B steps on its links as the osis handle's driver does (core/osis/src/net.rs `drive`)
    let served = tokio::spawn(async move {
        osis_sync::apply(b.handle(osis_sync::Input::Wrote), &mut lb);
        loop {
            let input = lb.next().await;
            let out = osis_transport::link::blocking(|| b.handle(input));
            osis_sync::apply(out, &mut lb);
        }
    });
    let first = a.handle(osis_sync::Input::Wrote);
    osis_sync::apply(first, &mut la);
    let up = async {
        let mut bytes = 0;
        loop {
            let input = la.next().await;
            bytes += usize::from(matches!(input, osis_sync::Input::Bytes { .. }));
            let out = osis_transport::link::blocking(|| a.handle(input));
            osis_sync::apply(out, &mut la);
            if a.connections() == 1 && bytes >= 3 {
                return;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(10), up).await.expect("the dial came up and was answered");
    served.abort();
}

// spec/sync-transport.md §5 (Key change: every listener moves to the new key): a listener set
// listened again at the port it holds, under a new key, finds the port free (its listeners are
// closed when `listen` returns), over real QUIC and `peer://` sockets on loopback; another set
// keeps its port meanwhile.
#[test]
fn a_listener_set_listens_again_at_its_own_port() {
    use osis_sync::Listening;
    use osis_transport::StaticSecret;
    async fn again<T: osis_transport::Transport>(new: impl Fn() -> T, url: &str) {
        let clock: Arc<dyn osis_base::Clock> = Arc::new(osis_base::SystemClock);
        let mut l = osis_sync::TransportLinks::new(Arc::new(new()), clock);
        let (s1, s2) = (StaticSecret::from_bytes([1; 32]), StaticSecret::from_bytes([2; 32]));
        let kept = l.listen(Listening::Dialable, &[url.to_string()], &s1).await.unwrap().remove(0);
        let a = l.listen(Listening::Urls, &[url.to_string()], &s1).await.unwrap().remove(0);
        for _ in 0..3 {
            let b = l.listen(Listening::Urls, std::slice::from_ref(&a.url), &s2).await.expect("the set's own port is free again").remove(0);
            assert_eq!(b.url, a.url);
        }
        assert!(osis_transport::listen_all(&new(), Vec::new(), std::slice::from_ref(&kept.url), &s1).await.is_err(), "the other set still holds its port");
    }
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    rt.block_on(async {
        again(osis_transport::Quic::new, "quic://127.0.0.1:0").await;
        again(|| osis_transport::P2p::new(osis_transport::QuicUdp::new()), "peer://127.0.0.1:0").await;
    });
}

// spec/sync-transport.md §5 (Key change: rotate_peer_address returns once every listener listens
// under the new key, keeping no listener on the old key): a listener set with a live accepted
// connection listens again at its own port, over real QUIC and `peer://` sockets on loopback: the
// listener keeps its socket; under the same key its session goes on, under a new key the session
// taken under the old one closes at both ends.
#[test]
fn a_listener_set_with_a_live_connection_listens_again() {
    use osis_sync::{Input, Listening};
    use osis_transport::StaticSecret;
    async fn again<T: osis_transport::Transport>(new: impl Fn() -> T, url: &str) {
        let clock: Arc<dyn osis_base::Clock> = Arc::new(osis_base::SystemClock);
        let mut l = osis_sync::TransportLinks::new(Arc::new(new()), clock);
        let (s1, s2) = (StaticSecret::from_bytes([1; 32]), StaticSecret::from_bytes([2; 32]));
        let a = l.listen(Listening::Urls, &[url.to_string()], &s1).await.unwrap().remove(0);
        let dialer = new();
        let c = osis_transport::link::dial(&dialer, &a, Within::Anywhere, Duration::from_secs(5)).await.unwrap();
        assert!(c.tx.send(b"hi".to_vec(), usize::MAX));
        let up = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if let Input::Up { conn, .. } = l.next().await {
                    return conn;
                }
            }
        });
        let conn = up.await.expect("the listener took the connection");
        let same = tokio::time::timeout(Duration::from_secs(5), l.listen(Listening::Urls, std::slice::from_ref(&a.url), &s1)).await.expect("relisten ends");
        assert_eq!(same.expect("the same key listens again").remove(0).key, a.key);
        // under the same key the session goes on
        assert!(c.tx.send(b"again".to_vec(), usize::MAX));
        let more = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if let Input::Bytes { bytes, .. } = l.next().await
                    && bytes.ends_with(b"again")
                {
                    return;
                }
            }
        });
        more.await.expect("the connection carries bytes after the relisten");
        let b = tokio::time::timeout(Duration::from_secs(5), l.listen(Listening::Urls, std::slice::from_ref(&a.url), &s2)).await.expect("relisten ends");
        let b = b.expect("the set's own port is free again with a connection up").remove(0);
        assert_eq!((b.url.as_str(), b.key), (a.url.as_str(), s2.public_key()));
        // the session taken under the old key closes here and at the dialer
        let closed = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if let Input::Closed { conn: c2 } = l.next().await
                    && c2 == conn
                {
                    return;
                }
            }
        });
        closed.await.expect("the old key's session is closed");
        let mut rx = c.rx;
        let end = tokio::time::timeout(Duration::from_secs(5), async {
            while rx.recv().await.is_some() {}
        });
        end.await.expect("the dialer's session ends");
        // a dial under the new key comes up, under the old one fails
        assert!(osis_transport::link::dial(&dialer, &b, Within::Anywhere, Duration::from_secs(5)).await.is_ok());
        assert!(osis_transport::link::dial(&dialer, &a, Within::Anywhere, Duration::from_secs(5)).await.is_err(), "nothing under the old key");
        drop(c.tx);
    }
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    rt.block_on(async {
        again(osis_transport::Quic::new, "quic://127.0.0.1:0").await;
        again(|| osis_transport::P2p::new(osis_transport::QuicUdp::new()), "peer://127.0.0.1:0").await;
    });
}

// spec/sync-transport.md §5 (Key change): a session taken under the old key that the node has not heard of yet as it changes
// the key is never served
#[test]
fn a_session_not_heard_of_before_a_key_change_is_not_served() {
    use osis_sync::{Input, Listening};
    use osis_transport::{StaticSecret, link};
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    rt.block_on(async {
        let w = Duration::from_secs(5);
        let mut l = osis_sync::TransportLinks::new(Arc::new(osis_transport::Quic::new()), Arc::new(osis_base::SystemClock));
        let (s1, s2) = (StaticSecret::from_bytes([1; 32]), StaticSecret::from_bytes([2; 32]));
        let a = l.listen(Listening::Urls, &["quic://127.0.0.1:0".to_string()], &s1).await.unwrap().remove(0);
        let dialer = osis_transport::Quic::new();
        let old = link::dial(&dialer, &a, Within::Anywhere, w).await.unwrap();
        assert!(old.tx.send(b"hi".to_vec(), usize::MAX));
        // the listener takes it meanwhile, and nobody asks the links for it
        tokio::time::sleep(Duration::from_millis(300)).await;
        let b = l.listen(Listening::Urls, std::slice::from_ref(&a.url), &s2).await.unwrap().remove(0);
        let new = link::dial(&dialer, &b, Within::Anywhere, w).await.unwrap();
        assert!(new.tx.send(b"hi".to_vec(), usize::MAX));
        let up = tokio::time::timeout(w, async {
            loop {
                if let Input::Up { listener, .. } = l.next().await {
                    return listener;
                }
            }
        });
        assert_eq!(up.await.expect("the new one is served").0, b.key);
    });
}

// spec/sync-transport.md §2: a node that goes, its runtime with it, tells its peers, those it dialed and those that dialed
// it, over real QUIC and `peer://` sockets on loopback: none waits out the idle timeout.
#[test]
fn a_node_that_goes_tells_its_peers() {
    use osis_sync::{Input, Links, Listening, TransportLinks};
    use osis_transport::{StaticSecret, link};
    fn goes<T: osis_transport::Transport>(new: impl Fn() -> T, url: &str) {
        let own = || tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        // one thread: the node's tasks run only while it is waited for, so a close left to them is never sent
        let (peer, node) = (own(), tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap());
        let clock: Arc<dyn osis_base::Clock> = Arc::new(osis_base::SystemClock);
        let (s1, s2) = (StaticSecret::from_bytes([1; 32]), StaticSecret::from_bytes([2; 32]));
        let w = Duration::from_secs(5);
        let (out, mut took) = tokio::sync::mpsc::channel(1);
        let at = peer.block_on(async {
            let l = osis_transport::listen_all(&new(), Vec::new(), &[url.to_string()], &s1).await.unwrap().remove(0);
            let at = osis_transport::Listener::address(&l);
            tokio::spawn(link::serve(l, w, w, out));
            at
        });
        let mut links = node.block_on(async { TransportLinks::new(Arc::new(new()), clock) });
        let here = node.block_on(links.listen(Listening::Urls, &[url.to_string()], &s2)).unwrap().remove(0);
        let dialer = new();
        let dialed = peer.spawn(async move {
            let l = link::dial(&dialer, &here, Within::Anywhere, w).await.unwrap();
            assert!(l.tx.send(b"hi".to_vec(), usize::MAX));
            l
        });
        let (dialed, served) = node.block_on(async {
            links.dial(ConnId(1), &at, Within::Anywhere);
            let mut up = 0;
            while up < 2 {
                if let Input::Up { conn, .. } = links.next().await {
                    links.send(conn, b"hi");
                    up += 1;
                }
            }
            // (a session is the peer's once its first bytes came, which this node's tasks send)
            (dialed.await.unwrap(), took.recv().await.unwrap())
        });
        node.block_on(links.shutdown());
        node.shutdown_background();
        for mut l in [dialed, served] {
            let ended = peer.block_on(async { tokio::time::timeout(w, async { while l.rx.recv().await.is_some() {} }).await });
            assert!(ended.is_ok(), "told at once");
        }
    }
    goes(osis_transport::Quic::new, "quic://127.0.0.1:0");
    goes(|| osis_transport::P2p::new(osis_transport::QuicUdp::new()), "peer://127.0.0.1:0");
}

/// A transport whose listeners never end what they close, as one with a peer that holds its connection's end up.
struct Stuck;

impl osis_transport::Transport for Stuck {
    type Conn = <osis_transport::Quic as osis_transport::Transport>::Conn;
    type Listener = Stuck;
    async fn dial_within(&self, _: &Address, _: Within) -> Result<Self::Conn, osis_transport::Error> {
        Err(osis_transport::Error::Closed)
    }
    async fn listen(&self, _: osis_transport::ListenConfig) -> Result<Stuck, osis_transport::Error> {
        Ok(Stuck)
    }
}

impl osis_transport::Listener for Stuck {
    type Conn = <Stuck as osis_transport::Transport>::Conn;
    async fn accept(&mut self) -> Result<Self::Conn, osis_transport::Error> {
        std::future::pending().await
    }
    fn address(&self) -> Address {
        addr(1)
    }
    async fn relisten(&mut self, _: &osis_transport::ListenConfig) -> Result<bool, osis_transport::Error> {
        Ok(false)
    }
    fn close(&self) {}
    async fn shutdown(&self) {
        std::future::pending().await
    }
}

// notes/sync-driver.md (Links): no peer holds up a node that closes.
#[test]
fn a_close_waits_on_no_peer_for_ever() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let mut links = osis_sync::TransportLinks::new(Arc::new(Stuck), Arc::new(osis_base::SystemClock));
        links.listen(osis_sync::Listening::Urls, &[String::new()], &osis_transport::StaticSecret::from_bytes([1; 32])).await.unwrap();
        tokio::time::timeout(Duration::from_secs(60), links.shutdown()).await.expect("it ends");
    });
}

// spec/sync-transport.md §1 (address), §2 (QUIC v1): a configured address is dialed through the
// product's `TransportLinks` over loopback QUIC; the dial comes up and the peer's session answers.
#[test]
fn quic_loopback_smoke() {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    rt.block_on(dial_up(osis_transport::Quic::new(), osis_transport::Quic::new(), "quic://127.0.0.1:0"));
}

// spec/sync-opens.md §1 (where to dial: addresses are priorities, never a filter; Redial): a
// node with one slot, a peer known at a dial list's address and a configured one, dials the first, and when that
// dial fails the configured one at once; it stays at an address that came up.
#[test]
fn a_failed_address_gives_way_to_the_next() {
    let mut d = Dials::default();
    let mut t = Table::default();
    let stale = addr(1);
    let configured = Address { url: "quic://10.0.0.2:4040".into(), key: stale.key };
    t.set(SID, vec![stale.clone()]);
    d.settle_peers(&mut t, T0);
    d.configure(&[(None, configured.clone())], T0);
    let urls = |v: Vec<(ConnId, Address)>| v.into_iter().map(|(c, a)| (c, a.url)).collect::<Vec<_>>();
    let first = urls(d.dial(T0, 1));
    assert_eq!(first.iter().map(|(_, u)| u.as_str()).collect::<Vec<_>>(), [stale.url.as_str()]);
    d.ended(first[0].0, false, T0);
    let second = urls(d.dial(T0, 1));
    assert_eq!(second.iter().map(|(_, u)| u.as_str()).collect::<Vec<_>>(), [configured.url.as_str()], "at once");
    d.up(second[0].0, T0);
    d.ended(second[0].0, false, T0);
    assert!(d.dial(T0, 1).is_empty(), "a connection that ended waits a pause");
    let later = Mono(T0.0 + REDIAL_MS);
    d.tick(later);
    assert_eq!(urls(d.dial(later, 1)).iter().map(|(_, u)| u.as_str()).collect::<Vec<_>>(), [configured.url.as_str()], "an address that came up stays");
}

// spec/sync-opens.md §1 (Redial): a node known at several dead addresses, one of them by many
// units, is dialed with one slot at each distinct address once a turn (not once per reason), its best reason's
// first, the others at once after each failure, then nothing until `REDIAL_MS` after the turn's
// last dial: published addresses add no dials past one per address per pause.
#[test]
fn dead_addresses_take_turns_at_the_redial_pace() {
    let mut d = Dials::default();
    let mut t = Table::default();
    let synced = addr(1);
    let hint = Address { url: "quic://10.0.0.3:4040".into(), key: synced.key };
    let configured = Address { url: "quic://10.0.0.2:4040".into(), key: synced.key };
    for i in 0..50u8 {
        t.set(Unit::Thing(Tid::from_bytes([i; 24])), vec![synced.clone()]);
    }
    d.settle_peers(&mut t, T0);
    d.hint(&[named(&hint)], T0);
    d.configure(&[(None, configured.clone())], T0);
    let mut turns = Vec::new();
    let mut now = T0;
    for _ in 0..2 {
        let mut turn = Vec::new();
        while let Some((conn, a)) = d.dial(now, 1).pop() {
            assert!(turn.len() < 3, "a turn dials each address once: {turn:?}");
            turn.push(a.url);
            d.ended(conn, false, now);
        }
        let quiet = Mono(now.0 + REDIAL_MS - 1);
        d.tick(quiet);
        assert!(d.dial(quiet, 1).is_empty(), "no dial before the pause ends");
        now = Mono(now.0 + REDIAL_MS);
        d.tick(now);
        turns.push(turn);
    }
    assert_eq!(turns[0][0], synced.url, "the best reason's address first");
    let mut seen = turns[0].clone();
    seen.sort();
    let mut all = vec![synced.url.clone(), hint.url.clone(), configured.url.clone()];
    all.sort();
    assert_eq!(seen, all, "each distinct address once a turn");
    assert_eq!(turns[1], turns[0], "then again in the same order");
}
