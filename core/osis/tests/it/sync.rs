//! The osis API over the new sync: status, waits, listening, links and grants' keys,
//! and the client port's node side; nodes on one in-process test network
//! (`internals::ManualNet`) with one manual clock, or with no network at all.

use osis::internals::{AddressParts as _, Internals as _};
use crate::common::TestReads as _;
use crate::common::{Held as _, TestWrites as _};
use crate::common::{cfg, clock, db};
use osis::internals::proto::Msg;
use osis::internals::proto::api::{ApiCode, Outcome};
use osis::internals::{ManualClock, ManualNet};
use osis::internals::core_types::NotificationKind as N;
use osis::{Error, LinkOpts, Osis, Role, Value};
use osis::internals::MemStore;
use std::sync::Arc;

/// Node `seed` on `net`, at `clock`.
fn on(net: &ManualNet, seed: u64, clock: &Arc<ManualClock>) -> Osis {
    let mut c = cfg(seed, MemStore::new(), clock);
    c.knobs.net = Some(net.clone());
    osis::internals::create(c).unwrap()
}

// spec/sync-transport.md §5 (One key): a node listens under its one key; with no network it
// cannot.
#[test]
fn listening_needs_a_network() {
    let db = db(4);
    assert!(matches!(db.listen(&["quic://127.0.0.1:4040"]), Err(Error::Network(_))));
    assert_eq!(db.addresses(), Ok(vec![]));
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 5, &c);
    let url = "peer://127.0.0.1:1";
    let addrs = a.listen(&[url]).unwrap();
    assert_eq!((addrs.len(), &addrs), (1, &a.addresses().unwrap()));
    assert_eq!(addrs[0].url(), url);
    // it says the node's key and a name of it, and reads back from its text; one without a name too
    let text = addrs[0].to_string();
    assert_eq!(text.parse::<osis::Address>().unwrap(), addrs[0]);
    let (bare, name) = text.rsplit_once('.').unwrap();
    let unnamed: osis::Address = bare.parse().unwrap();
    assert_eq!((unnamed.key(), unnamed == addrs[0]), (addrs[0].key(), false));
    assert!(format!("{bare}.{}", &name[1..]).parse::<osis::Address>().is_err());
    // a new key: a new address, the old one dialed no more
    a.rotate_peer_address().unwrap();
    let again = a.addresses().unwrap();
    assert_eq!(again[0].url(), url);
    assert_ne!(again[0].key(), addrs[0].key());
}

// spec/sync-transport.md §3 (each time it starts listening), §5 (key change), spec/sync-set.md §1
// (dial list: each node keeping its own entry, on the things it chooses): naming a thing publishes
// the node's entry there at once, listening publishes it under its key, its global addresses only;
// a new key replaces its entry.
#[test]
fn listening_publishes_where_the_node_is_dialed() {
    use osis::internals::Internals;
    use osis::internals::schema::core_types as ct;
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 9, &c);
    let (t, u) = a.commit_with(|w| Ok((w.create_held()?, w.create_held()?))).unwrap();
    crate::common::dialed_on(&a, &[t]);
    let key = a.listen(&["peer://203.0.113.5:4040", "peer://127.0.0.1:1"]).unwrap()[0].key();
    let list = |t| a.engine(|e| e.get_typed(&t, &ct::DIAL).unwrap()).unwrap_or_default();
    assert_eq!(list(t), [(a.engine(|e| e.name_on(&t)).unwrap(), ct::Dial { key: key.to_vec(), urls: vec!["peer://203.0.113.5:4040".to_string()] })].into(), "global addresses only");
    assert!(list(u).is_empty(), "a thing not named");
    crate::common::dialed_on(&a, &[t, u]);
    assert_eq!(list(u), list(t), "named after the listen: published at once");
    a.rotate_peer_address().unwrap();
    for t in [t, u] {
        let list = list(t);
        assert_eq!(list.len(), 1);
        assert!(list.values().all(|d| d.key != key.to_vec()), "the old key's entry replaced");
    }
}

// spec/sync-set.md §1 (dial list), spec/sync.md §2 (work in proportion to change): a pass end
// writes the node's entry on each named thing that lacks it, judged again only when what decides
// that moves, so one that brought nothing reads no dial list (failed with every pass end reading
// the node's and each named thing's list).
#[test]
fn a_pass_end_bringing_nothing_reads_no_dial_list() {
    use osis::internals::Internals;
    use osis::internals::costs;
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 9, &c);
    let t = a.commit_with(|w| w.create_held()).unwrap();
    crate::common::dialed_on(&a, &[t]);
    a.listen(&["peer://203.0.113.5:4040"]).unwrap();
    let reads = || {
        costs::take();
        a.engine(|e| {
            let p = e.open_pass();
            e.close_pass(p).unwrap()
        });
        costs::take().iter().filter(|x| x.0 == "read").map(|x| x.2).sum::<u64>()
    };
    reads();
    assert_eq!(reads(), 0, "reads at a pass end that brought nothing");
}

// spec/sync-opens.md §1 (where to dial), §2 (Node name): an address as a node gives it out names it, so it is dialed and the
// connection comes up at both ends; once it shares nothing it closes. One without the name is not dialed while no name is known
// to look for there; as a link to that node gives one, it is.
#[test]
fn a_dial_address_is_dialed() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let b = on(&net, 6, &c);
    let addr = b.listen(&["peer://127.0.0.1:1"]).unwrap().remove(0);
    let dialing = |seed: u64, a: osis::Address| {
        let mut o = cfg(seed, MemStore::new(), &c);
        o.knobs.net = Some(net.clone());
        o.net = Some(osis::internals::dialing(vec![a]));
        osis::internals::create(o).unwrap()
    };
    let a = dialing(7, addr.clone());
    net.run();
    assert_eq!((net.ups(0), net.ups(1)), (1, 1), "up at both ends");
    assert_eq!((a.status(a.node_root()).unwrap().connected, b.status(b.node_root()).unwrap().connected), (false, false), "closed sharing nothing");
    let bare: osis::Address = addr.to_string().rsplit_once('.').unwrap().0.parse().unwrap();
    let a = dialing(8, bare);
    net.run();
    assert_eq!(net.ups(2), 0, "no name known");
    let t = b.commit_with(|w| w.create_held()).unwrap();
    let link = b.make_link(t, Role::Write, b.node_root(), LinkOpts::default()).unwrap();
    assert_eq!(drive(&net, a.redeem(&link, a.node_root())).unwrap(), t);
    net.run();
    assert_eq!((a.status(a.node_root()).unwrap().connected, b.status(b.node_root()).unwrap().connected), (true, true));
}

// spec/sync-transport.md §6 (A client's roles), notes/client-port.md §3 (Status): a client's status of everything is of what it
// reads, so it does not tell that the node meets somebody over a thing hidden from it.
#[test]
fn a_clients_status_counts_nothing_hidden_from_it() {
    use osis::internals::Internals as _;
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 62, &c);
    a.listen(&["peer://127.0.0.1:1"]).unwrap();
    let b = on(&net, 63, &c);
    let (hidden, read) = a.commit_with(|w| Ok((w.create_held()?, w.create_held()?))).unwrap();
    let (client, _) = crate::common::client(&a, a.node_root(), None).unwrap();
    a.set_role(read, client, crate::common::full(Role::Read), Default::default()).unwrap();
    let link = a.make_link(hidden, Role::Read, a.node_root(), LinkOpts::default()).unwrap();
    assert_eq!(drive(&net, b.redeem(&link, b.node_root())).unwrap(), hidden);
    net.run();
    let connected = |client: Option<osis::ActorId>| match client {
        Some(x) => a.acting_as(x).status(a.node_root()),
        None => a.status(a.node_root()),
    }.unwrap().connected;
    assert!(connected(None));
    assert!(!connected(Some(client)));
    a.set_role(hidden, client, crate::common::full(Role::Read), Default::default()).unwrap();
    net.run();
    assert!(connected(Some(client)), "now it reads it");
}

// spec/sync-set.md §2 (Not held): a write of a strong to a thing nothing here carries is no
// error; it is reported at once, naming both. A strong to a held thing is not.
#[test]
fn a_strong_nothing_carries_is_reported() {
    let db = db(1);
    let (x, held) = {
        let mut w = db.write();
        let x = w.create_held().unwrap();
        let held = w.create_held().unwrap();
        w.commit().unwrap();
        (x, held)
    };
    let never = osis::Tid::from_bytes([7; 24]);
    let mut w = db.write();
    w.at(x, osis::core::HOLDS).add(&osis::Strong(never)).unwrap();
    w.at(x, osis::core::HOLDS).add(&osis::Strong(held)).unwrap();
    w.commit().unwrap().unwrap();
    let told: Vec<_> = crate::common::notified(&db).into_iter().filter_map(|(k, _)| (k.kind == osis::core::NotificationKind::NotHeld).then(|| k.things.iter().map(|t| t.0).collect::<Vec<_>>())).collect();
    assert_eq!(told, vec![vec![x, never]]);
}

// spec/sync-status.md §3: a wait on a thing that never arrives runs on, and status knows
// nothing of it meanwhile.
#[test]
fn a_wait_on_a_thing_never_arrived_runs_on_unlisted() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 6, &c);
    let never = osis::Tid::from_bytes([7; 24]);
    let mut f = std::pin::pin!(crate::common::synced(&a, never));
    for _ in 0..3 {
        assert!(f.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending());
        net.run();
        c.advance(60_000);
    }
    assert_eq!(a.status(never), Err(Error::UnknownThing(never)));
}

// Where a node is to listen is judged before anything is made: no scheme, no address, this user's own socket.
#[test]
fn nowhere_to_listen_makes_no_node() {
    let d = crate::common::Dir::new("nowhere");
    for url in ["127.0.0.1:4040", "quic://", "quic://a b", "quic://x#y", "unix:///tmp/x.sock"] {
        let net = osis::Net { listen: vec![url.into()], dial: vec![], lan: false };
        assert!(matches!(Osis::create(d.0.join("a"), Some(net)), Err(Error::Invalid(m)) if m.contains(url)), "{url}");
    }
    assert!(!d.0.join("a").exists());
}

// spec/wire.md §10 (the target tid): a link names its target, K and the sharer node's dialable key; it
// gives read or above.
#[test]
fn a_link_names_its_target_and_this_node() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 10, &c);
    let addr = a.listen(&["peer://127.0.0.1:1"]).unwrap().remove(0);
    let mut w = a.write();
    let t = w.create_held().unwrap();
    w.commit().unwrap();
    let l = a.make_link(t, Role::Read, a.node_root(), LinkOpts::default()).unwrap();
    assert_eq!(l.target(), t);
    let text = l.to_string();
    let parsed = osis::internals::blob::ShareLink::from_text(&text).unwrap();
    assert_eq!(parsed.peers.first().map(|p| p.dialable), Some(addr.key()));
    assert!(a.links().unwrap().contains(&l));
    assert!(matches!(a.make_link(t, Role::Sync, a.node_root(), LinkOpts::default()), Err(Error::Invalid(_))));
}

// ---- the client port (spec/wire.md §11.2 kinds 24-29, spec/sync-transport.md §6) ----

fn auth(secret: Option<[u8; 32]>) -> Msg {
    Msg::Auth { id: 1, secret: secret.map(osis::internals::Secret32::from_bytes), session_id: [7; 16] }
}

fn get(t: osis::Tid, ak: &str) -> Msg {
    Msg::Call { id: 2, max_reply: 65_536, method: osis::internals::port_method::GET, args: vec![Value::bytes(t.as_bytes()), Value::Str(ak.into()), Value::List(Vec::new())] }
}

fn ok_reply(m: &Msg) -> bool {
    matches!(m, Msg::Reply { outcome: Outcome::Ok { .. }, .. })
}

fn refused(m: &Msg) -> bool {
    matches!(m, Msg::Error { code, .. } if code.0 == 1)
}

/// A node with a thing `t` holding `x:v.0` = 5, and a client registered with no grant.
fn port_node() -> (Osis, osis::Tid, osis::ActorId, [u8; 32]) {
    let db = db(20);
    let mut w = db.write();
    let t = w.create_held().unwrap();
    w.at(t, crate::common::untyped("x:v.0")).set(&Value::Int(5)).unwrap();
    w.commit().unwrap();
    let (client, secret) = crate::common::client(&db, db.node_root(), None).unwrap();
    (db, t, client, crate::common::bytes(&secret))
}

// spec/sync-transport.md §6 (Auth): a main session on the unix transport sends no secret, and then
// reads as the node itself.
#[test]
fn a_main_session_authenticates_without_a_secret() {
    let (db, t, _, _) = port_node();
    let r = osis::internals::port_answers(&db, 1, true, vec![auth(None), get(t, "x:v.0")]);
    assert!(ok_reply(&r[0]), "{r:?}");
    assert!(matches!(&r[1], Msg::Reply { outcome: Outcome::Ok { value: Value::List(v) }, .. } if v == &vec![Value::Int(5)]), "{r:?}");
}

// spec/sync-transport.md §6 (Auth): any other Auth is Error 1: no secret on a keyed transport, a secret
// on the unix transport, a secret matching no entry, a second Auth of a client session;
// and a Call before an Auth answered by Reply is Error 1.
#[test]
fn other_auths_and_calls_before_auth_are_refused() {
    let (db, t, _, secret) = port_node();
    assert!(refused(&osis::internals::port_answers(&db, 1, false, vec![get(t, "x:v.0")])[0]));
    assert!(refused(&osis::internals::port_answers(&db, 2, false, vec![auth(None)])[0]));
    assert!(refused(&osis::internals::port_answers(&db, 3, true, vec![auth(Some(secret))])[0]));
    assert!(refused(&osis::internals::port_answers(&db, 4, false, vec![auth(Some([1; 32]))])[0]));
    let r = osis::internals::port_answers(&db, 5, false, vec![auth(Some(secret)), auth(Some(secret))]);
    assert!(ok_reply(&r[0]) && refused(&r[1]), "{r:?}");
}

// spec/sync-transport.md §6 (A client's roles): a thing the client's actor may not read answers as a
// thing the node does not know (a GET of an unknown tid reads absent); an unknown method is
// one it may not call.
#[test]
fn a_clients_thing_reads_only_what_it_may() {
    let (db, t, client, secret) = port_node();
    let unknown = osis::Tid::from_bytes([3; 24]);
    let r = osis::internals::port_answers(&db, 1, false, vec![auth(Some(secret)), get(t, "x:v.0"), get(unknown, "x:v.0"), Msg::Call { id: 3, max_reply: 4096, method: 999, args: vec![] }]);
    assert!(ok_reply(&r[0]));
    assert_eq!(r[1], r[2], "as unknown");
    assert!(matches!(&r[3], Msg::Reply { outcome: Outcome::Err { code, .. }, .. } if *code == ApiCode::PERMISSION), "{r:?}");
    db.set_role(t, client, crate::common::full(Role::Read), Default::default()).unwrap();
    let r = osis::internals::port_answers(&db, 1, false, vec![get(t, "x:v.0")]);
    assert!(matches!(&r[0], Msg::Reply { outcome: Outcome::Ok { value: Value::List(v) }, .. } if v == &vec![Value::Int(5)]), "granted: {r:?}");
}

// spec/sync-transport.md §6 (Auth): past `MAX_CONNS_PER_CLIENT` authenticated sessions of one client,
// Error 4.
#[test]
fn a_client_has_a_bounded_number_of_sessions() {
    let (db, _, _, secret) = port_node();
    let max = osis::internals::proto::limits::MAX_CONNS_PER_CLIENT as u64;
    for c in 0..max {
        assert!(ok_reply(&osis::internals::port_answers(&db, c, false, vec![auth(Some(secret))])[0]));
    }
    assert!(matches!(&osis::internals::port_answers(&db, max, false, vec![auth(Some(secret))])[0], Msg::Error { code, .. } if code.0 == 4));
}

// ---- two nodes syncing (spec/sync.md): each waits on the engine facade (branch sync-facade) ----

/// Drives `f` on `net` until it resolves (at most 20 rounds of `run`).
fn drive<T>(net: &ManualNet, f: impl std::future::Future<Output = T>) -> T {
    let mut f = std::pin::pin!(f);
    for _ in 0..20 {
        if let std::task::Poll::Ready(r) = f.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) {
            return r;
        }
        net.run();
    }
    panic!("did not resolve");
}

// spec/links.md §2 (First contact: a node may stop following a link after a time of its
// choosing), notes/api-design.md (a wait sure never to finish fails): with the sharer away the
// whole follow time, `redeem` fails `Network` at it, and nothing is held.
#[test]
fn a_redeem_whose_sharer_never_answers_fails_at_the_follow_time() {
    use osis::internals::FOLLOW_LINK_MS;
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 44, &c);
    a.listen(&["peer://127.0.0.1:1"]).unwrap();
    let b = on(&net, 45, &c);
    let mut w = a.write();
    let t = w.create_held().unwrap();
    w.commit().unwrap();
    let link = a.make_link(t, Role::Read, a.node_root(), LinkOpts::default()).unwrap();
    net.set_online(0, false);
    let mut f = std::pin::pin!(b.redeem(&link, b.node_root()));
    let mut poll = || f.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop()));
    assert!(poll().is_pending());
    net.advance(FOLLOW_LINK_MS - 60_000);
    assert!(poll().is_pending(), "waits within the follow time");
    net.advance(120_000);
    assert!(matches!(poll(), std::task::Poll::Ready(Err(Error::Network(_)))), "fails once given up");
    assert!(!matches!(b.role(t), Ok(Some(_))), "joined nothing");
}

// notes/api.md Errors: a redeem that storage fails says so. `Invalid` would call the link ended, and one that works be thrown away.
#[test]
fn a_redeem_failing_in_storage_does_not_call_the_link_ended() {
    use osis::internals::{Fault, Faults};
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 64, &c);
    a.listen(&["peer://127.0.0.1:1"]).unwrap();
    let t = a.commit_with(|w| w.create_held()).unwrap();
    let link = a.make_link(t, Role::Read, a.node_root(), LinkOpts::default()).unwrap();
    let faults = Faults::new();
    let mut o = crate::common::cfg(65, osis::internals::faulty_store(faults.clone()), &c);
    o.knobs.net = Some(net.clone());
    let b = osis::internals::create(o).unwrap();
    faults.at(0, Fault::Fail);
    let r = drive(&net, b.redeem(&link, b.node_root()));
    assert!(matches!(r, Err(Error::Storage(_))), "{r:?}");
    assert_eq!(drive(&net, b.redeem(&link, b.node_root())), Err(Error::Closed));
}

// spec/links.md §4 (Ending revoke; the seed thing goes): an ended link is listed no more and
// ending it again changes nothing; its joiner keeps its role until set_role revokes it.
#[test]
fn an_ended_links_joiner_stays_until_revoked() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 46, &c);
    a.listen(&["peer://127.0.0.1:1"]).unwrap();
    let b = on(&net, 47, &c);
    let mut w = a.write();
    let t = w.create_held().unwrap();
    w.commit().unwrap();
    let link = a.make_link(t, Role::Read, a.node_root(), LinkOpts::default()).unwrap();
    assert_eq!(drive(&net, b.redeem(&link, b.node_root())).unwrap(), t);
    let id = a.links().unwrap().into_iter().find(|l| l.target() == t).unwrap().actor().unwrap();
    a.set_role(t, id, None, Default::default()).unwrap();
    assert!(a.links().unwrap().is_empty(), "ended");
    a.set_role(t, id, None, Default::default()).unwrap();
    let joiner = b.actor();
    let joined = |a: &Osis| a.grants(t).unwrap().contains_key(&joiner);
    assert!(joined(&a), "the joiner keeps its role");
    a.set_role(t, joiner, None, osis::RoleOpts::default()).unwrap();
    assert!(!joined(&a), "revoked");
}

// spec/links.md §3 (Lowering a joiner): whoever joined by a link that works still is put out with it, whatever role an admin
// gave it since: else it comes back by the text it kept.
#[test]
fn a_joiner_given_another_role_since_is_revoked_with_its_link() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 48, &c);
    a.listen(&["peer://127.0.0.1:1"]).unwrap();
    let b = on(&net, 49, &c);
    let t = a.commit_with(|w| w.create_held()).unwrap();
    let link = |r| a.make_link(t, r, a.node_root(), LinkOpts::default()).unwrap();
    let (joined, other) = (link(Role::Write), link(Role::Read));
    assert_eq!(drive(&net, b.redeem(&joined, b.node_root())).unwrap(), t);
    net.run();
    a.set_role(t, b.actor(), crate::common::full(Role::Read), Default::default()).unwrap();
    net.expect(|_, k| k.kind == osis::internals::core_types::NotificationKind::LostAccess);
    a.set_role(t, b.actor(), None, Default::default()).unwrap();
    let left: Vec<_> = a.links().unwrap().iter().filter(|l| l.target() == t).map(|l| l.actor()).collect();
    assert_eq!(left, [other.actor()], "one it never joined by goes on");
    net.run();
    assert!(!a.grants(t).unwrap().contains_key(&b.actor()));
}

// spec/links.md §3 (Lowering a joiner): what an admin takes from a joiner no link gives back. Lowered to what its link gives, it
// keeps the link working; below that, the link ends, and the text it kept lets in nobody. Another joiner stays as it was.
#[test]
fn a_joiner_lowered_below_its_link_ends_it() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 56, &c);
    a.listen(&["peer://127.0.0.1:1"]).unwrap();
    let (b, other) = (on(&net, 57, &c), on(&net, 58, &c));
    let t = a.commit_with(|w| w.create_held()).unwrap();
    let link = a.make_link(t, Role::Write, a.node_root(), LinkOpts::default()).unwrap();
    for x in [&b, &other] {
        assert_eq!(drive(&net, x.redeem(&link, x.node_root())).unwrap(), t);
    }
    net.run();
    let to = |r| a.set_role(t, b.actor(), crate::common::full(r), Default::default()).unwrap();
    to(Role::Admin);
    to(Role::Write);
    assert_eq!(a.links().unwrap(), std::slice::from_ref(&link), "it has what the link gives");
    to(Role::Read);
    assert!(a.links().unwrap().is_empty(), "ended");
    net.run();
    assert_eq!(b.role(t).unwrap(), Some(Role::Read));
    assert_eq!(other.role(t).unwrap(), Some(Role::Write), "another joiner stays");
    // it leaves, and tries the text it kept
    b.set_role(t, b.actor(), None, Default::default()).unwrap();
    net.run();
    assert!(matches!(drive(&net, b.redeem(&link, b.node_root())), Err(Error::Invalid(_))));
    net.run();
    assert!(!a.grants(t).unwrap().contains_key(&b.actor()));
}

// spec/links.md §3 (Lowering a joiner): one that joined by two links loses those that give more than is left to it, and keeps the
// other. Of two admins apart, where one that holds the link lowers it and the other revokes it, the link ends all the same.
#[test]
fn a_joiner_lowered_comes_back_no_higher() {
    use osis::internals::core_types::NotificationKind;
    for apart in [None, Some([Some(Role::Read), None]), Some([None, Some(Role::Read)])] {
        let c = clock();
        let net = ManualNet::new(c.clone());
        let a = on(&net, 66, &c);
        a.listen(&["peer://127.0.0.1:1"]).unwrap();
        let (b, admin) = (on(&net, 67, &c), on(&net, 68, &c));
        let t = a.commit_with(|w| w.create_held()).unwrap();
        let [write, all] = [Role::Write, Role::Admin].map(|r| a.make_link(t, r, a.node_root(), LinkOpts::default()).unwrap());
        drive(&net, b.redeem(&write, b.node_root())).unwrap();
        drive(&net, admin.redeem(&all, admin.node_root())).unwrap();
        net.run();
        net.expect(|_, k| k.kind == NotificationKind::LostAccess);
        let to = |x: &Osis, r: Option<Role>| x.set_role(t, b.actor(), r.and_then(crate::common::full), Default::default()).unwrap();
        let (kept, left) = match apart {
            None => {
                drive(&net, b.redeem(&all, b.node_root())).unwrap();
                net.run();
                assert_eq!(a.grants(t).unwrap()[&b.actor()].role, Role::Admin);
                to(&a, Some(Role::Write));
                (all, write)
            }
            Some([mine, theirs]) => {
                net.set_online(2, false);
                to(&a, mine);
                to(&admin, theirs);
                net.set_online(2, true);
                (write, all)
            }
        };
        net.run();
        assert_eq!(a.links().unwrap(), [left], "{apart:?}");
        if b.role(t).is_ok_and(|r| r.is_some()) {
            b.set_role(t, b.actor(), None, Default::default()).unwrap();
        }
        net.run();
        let r = drive(&net, b.redeem(&kept, b.node_root()));
        assert!(matches!(r, Err(Error::Invalid(_))), "{apart:?}: {r:?}");
        net.run();
        for x in [&a, &admin] {
            // (of a revoke and a later lowering not knowing of it, the lowering holds)
            let has = x.grants(t).unwrap().get(&b.actor()).map(|g| g.role);
            assert!(has <= Some(Role::Read), "{apart:?}: {has:?}");
        }
    }
}

// spec/links.md §2 Redeem: a share link's redeem returns once its join is written: at no message
// before, and at once then, with the link's role.
#[test]
fn a_redeem_returns_once_joined() {
    use osis::internals::Internals as _;
    use std::task::{Context, Waker};
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 52, &c);
    a.listen(&["peer://127.0.0.1:1"]).unwrap();
    let b = on(&net, 53, &c);
    let mut w = a.write();
    let t = w.create_held().unwrap();
    w.commit().unwrap();
    let link = a.make_link(t, Role::Write, a.node_root(), LinkOpts::default()).unwrap();
    let mut f = std::pin::pin!(b.redeem(&link, b.node_root()));
    let mut poll = || f.as_mut().poll(&mut Context::from_waker(Waker::noop()));
    assert!(poll().is_pending());
    let mut steps = 0;
    while b.engine(|e| !e.grants(&t).contains_key(&b.actor())) {
        assert!(poll().is_pending(), "not joined");
        assert!(net.step(), "never joined");
        steps += 1;
    }
    assert!(steps > 1);
    assert!(matches!(poll(), std::task::Poll::Ready(Ok(x)) if x == t));
    assert_eq!(b.role(t).unwrap(), Some(Role::Write));
}

// spec/permissions.md §1.2, §2 (the public), spec/wire.md §10 (locator): a grant to the public lets every party read: a client's actor of the node
// granted nothing, and a stranger node by a locator, which a private thing has none of. The
// public may hold any role: with write the stranger writes as it. Revoking its grant makes the thing private again.
#[test]
fn the_publics_grant_round_trip() {
    use osis::ActorId;
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 48, &c);
    a.listen(&["peer://127.0.0.1:1"]).unwrap();
    let b = on(&net, 49, &c);
    let mut w = a.write();
    let t = w.create_held().unwrap();
    w.at(t, osis::core::NAME).set(&"open".to_string()).unwrap();
    w.commit().unwrap();
    let (client, _) = crate::common::client(&a, a.node_root(), None).unwrap();
    let client = osis::internals::Internals::acting_as(&a, client);
    assert_eq!(client.at(t, osis::core::NAME).get().unwrap(), None, "a client granted nothing");
    a.set_role(t, ActorId::PUBLIC, crate::common::full(Role::Read), Default::default()).unwrap();
    assert!(a.grants(t).unwrap()[&ActorId::PUBLIC].role == Role::Read);
    assert_eq!(client.at(t, osis::core::NAME).get().unwrap().as_deref(), Some("open"), "every party reads it");
    let link = a.locator(t).unwrap();
    assert_eq!(link.target(), t);
    assert_eq!(drive(&net, b.redeem(&link, b.node_root())).unwrap(), t);
    net.run();
    assert_eq!(b.at(t, osis::core::NAME).get().unwrap().as_deref(), Some("open"), "a stranger reads it by the link");
    a.set_role(t, ActorId::PUBLIC, crate::common::full(Role::Write), Default::default()).unwrap();
    net.run();
    let mut w = b.write();
    w.at(t, osis::core::NAME).set(&"anybody's".to_string()).unwrap();
    w.commit().unwrap();
    net.run();
    assert_eq!(a.at(t, osis::core::NAME).get().unwrap().as_deref(), Some("anybody's"), "a stranger writes it");
    a.set_role(t, ActorId::PUBLIC, None, osis::RoleOpts::default()).unwrap();
    assert!(!a.grants(t).unwrap().contains_key(&ActorId::PUBLIC));
    assert_eq!(client.at(t, osis::core::NAME).get().unwrap(), None, "private again");
}

/// `db` grants the node `to`, a stranger, `role` on `t` (`internals::introduced`).
fn grant_stranger(db: &Osis, t: osis::Tid, to: &Osis, role: Role) {
    osis::internals::introduced(to, to.actor(), db, || db.set_role(t, to.actor(), crate::common::full(role), Default::default())).unwrap().unwrap();
}

// spec/links.md §5 Redeeming a locator: a reader revoked and granted again reaches the thing by a
// locator again. B's node root still holds T by the strong its first redeem wrote; its role there
// went with its revoke, so T is outside its node closure until it learns its grant again.
#[test]
fn a_reader_revoked_and_granted_again_redeems_a_locator() {
    use osis::RoleOpts;
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 54, &c);
    a.listen(&["peer://203.0.113.1:4040"]).unwrap();
    let b = on(&net, 55, &c);
    b.listen(&["peer://203.0.113.2:4040"]).unwrap();
    let mut w = a.write();
    let t = w.create(a.actor(), None).unwrap();
    w.at(a.node_root(), osis::core::HOLDS).add(&osis::Strong(t)).unwrap();
    w.at(t, osis::core::NAME).set(&"v".to_string()).unwrap();
    w.commit().unwrap();
    crate::common::dialed_on(&a, &[t]);
    grant_stranger(&a, t, &b, Role::Read);
    assert_eq!(drive(&net, b.redeem(&a.locator(t).unwrap(), b.node_root())).unwrap(), t);
    net.run();
    let bn = b.node_root();
    net.expect(move |n, k| n == bn && k.about(N::LostAccess, t));
    a.set_role(t, b.actor(), None, RoleOpts::default()).unwrap();
    net.run();
    assert_eq!(b.role(t).unwrap(), None, "revoked");
    grant_stranger(&a, t, &b, Role::Read);
    assert_eq!(drive(&net, b.redeem(&a.locator(t).unwrap(), b.node_root())).unwrap(), t);
    net.run();
    assert_eq!(b.at(t, osis::core::NAME).get().unwrap(), Some("v".to_string()));
}

// spec/permissions.md §2.4, spec/links.md §2 Redeem: an actor is known where a thing it has a role on is
// read. A stranger is no grantee (`UnknownActor`); B redeeming A's link gets a role on its target, which `knows` tells
// of, and A grants it another.
#[test]
fn a_grant_needs_an_actor_known_here() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 50, &c);
    a.listen(&["peer://127.0.0.1:1"]).unwrap();
    let b = on(&net, 51, &c);
    let (p, t) = a.commit_with(|w| Ok((w.create_held()?, w.create_held()?))).unwrap();
    let bn = b.actor();
    assert!(matches!(a.set_role(t, bn, crate::common::full(Role::Read), Default::default()), Err(Error::UnknownActor(actor)) if actor == bn), "a stranger");
    assert_eq!(a.knows(bn), Ok(false));
    let link = a.make_link(p, Role::Read, a.node_root(), LinkOpts::default()).unwrap();
    assert_eq!(drive(&net, b.redeem(&link, b.node_root())).unwrap(), p);
    net.run();
    assert_eq!(a.knows(bn), Ok(true));
    a.set_role(t, bn, crate::common::full(Role::Read), Default::default()).unwrap();
}

// spec/links.md §2 Redeem: a link is joined unless its joiner has what it gives already. B reads T as everyone does:
// a write link gives B write, and redeeming it again, or a link giving no more, is done at once.
#[test]
fn a_link_giving_more_than_the_joiner_has_is_joined() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 60, &c);
    a.listen(&["peer://127.0.0.1:1"]).unwrap();
    let b = on(&net, 61, &c);
    let t = a.commit_with(|w| w.create_held()).unwrap();
    a.set_role(t, osis::ActorId::PUBLIC, crate::common::full(Role::Read), Default::default()).unwrap();
    assert_eq!(drive(&net, b.redeem(&a.locator(t).unwrap(), b.node_root())).unwrap(), t);
    net.run();
    assert_eq!(b.role(t).unwrap(), Some(Role::Read));
    let link = |r| a.make_link(t, r, a.node_root(), LinkOpts::default()).unwrap();
    let (write, read) = (link(Role::Write), link(Role::Read));
    assert_eq!(drive(&net, b.redeem(&write, b.node_root())).unwrap(), t);
    assert_eq!(b.role(t).unwrap(), Some(Role::Write));
    net.run();
    net.set_online(0, false);
    for l in [&write, &read] {
        let mut f = std::pin::pin!(b.redeem(l, b.node_root()));
        assert!(matches!(f.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())), std::task::Poll::Ready(Ok(x)) if x == t), "nothing to join");
    }
}

// spec/links.md §1 Single use: the link's own grant ends with the join, and its joiner's stands: the sharer knows it and
// may grant it another.
#[test]
fn a_single_use_joiner_is_known_to_the_sharer() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 50, &c);
    a.listen(&["peer://127.0.0.1:1"]).unwrap();
    let b = on(&net, 51, &c);
    let (p, t) = (a.commit_with(|w| w.create_held()).unwrap(), a.commit_with(|w| w.create_held()).unwrap());
    let bn = b.actor();
    let link = a.make_link(p, Role::Read, a.node_root(), LinkOpts { until: None, single_use: true }).unwrap();
    assert_eq!(drive(&net, b.redeem(&link, b.node_root())).unwrap(), p);
    drive(&net, crate::common::when(&a, |r| r.knows(bn).unwrap()));
    a.set_role(t, bn, crate::common::full(Role::Read), Default::default()).unwrap();
}
