//! The osis API over the new sync: status, waits, listening, links and grants' keys,
//! `keep_alive`, and the client port's node side; nodes on one in-process test network
//! (`internals::ManualNet`) with one manual clock, or with no network at all.

use crate::common::{Held as _, TestWrites as _};
use crate::common::{cfg, clock, db};
use osis::internals::proto::Msg;
use osis::internals::proto::api::{ApiCode, Outcome};
use osis::internals::{ManualClock, ManualNet};
use osis::internals::core_types::NotificationKind as N;
use osis::{Error, LinkOpts, MemStore, Osis, Role, Value};
use std::sync::Arc;

/// Node `seed` on `net`, at `clock`.
fn on(net: &ManualNet, seed: u64, clock: &Arc<ManualClock>) -> Osis {
    let mut c = cfg(seed, MemStore::new(), clock);
    c.app.internals.net = Some(net.clone());
    osis::internals::create(c).unwrap()
}

// spec/sync-transport.md §5 (One key): a node listens under its one key; with no network it
// cannot.
#[test]
fn listening_needs_a_network() {
    let db = db(4);
    let url: osis::Url = "quic://127.0.0.1:4040".parse().unwrap();
    assert!(matches!(db.listen(&[url]), Err(Error::Network(_))));
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 5, &c);
    let url: osis::Url = "peer://127.0.0.1:1".parse().unwrap();
    let addrs = a.listen(std::slice::from_ref(&url)).unwrap();
    assert_eq!(addrs.len(), 1);
    assert_eq!(addrs[0].url(), url);
    // a new key: a new address, the old one dialed no more
    a.rotate_peer_address().unwrap();
    let again = a.listen(&[url]).unwrap();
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
    a.publish_dial_on(&[t]).unwrap();
    let key = a.listen(&["peer://203.0.113.5:4040".parse().unwrap(), "peer://127.0.0.1:1".parse().unwrap()]).unwrap()[0].key();
    let list = |t| a.engine(|e| e.get_typed(&t, &ct::DIAL).unwrap()).unwrap_or_default();
    assert_eq!(list(t), [(osis::Weak(a.node()), ct::Dial { key: key.to_vec(), urls: vec!["peer://203.0.113.5:4040".to_string()] })].into(), "global addresses only");
    assert!(list(u).is_empty(), "a thing not named");
    a.publish_dial_on(&[t, u]).unwrap();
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
    a.publish_dial_on(&[t]).unwrap();
    a.listen(&["peer://203.0.113.5:4040".parse().unwrap()]).unwrap();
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

// spec/sync-opens.md §1 (where to dial): a configured address is dialed; the connection comes up
// at both ends, and once it shares nothing it closes.
#[test]
fn a_dial_address_is_dialed() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let b = on(&net, 6, &c);
    let addr = b.listen(&["peer://127.0.0.1:1".parse().unwrap()]).unwrap().remove(0);
    let mut o = cfg(7, MemStore::new(), &c);
    o.app.internals.net = Some(net.clone());
    o.cfg.dial = vec![addr];
    let a = osis::internals::create(o).unwrap();
    net.run();
    assert_eq!((net.ups(0), net.ups(1)), (1, 1), "up at both ends");
    assert_eq!(a.status().unwrap().connected, 0, "closed sharing nothing");
    assert_eq!(b.status().unwrap().connected, 0);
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
    let never = osis::Tid::from_bytes([7; 15]);
    let mut w = db.write();
    w.hold(x, never).unwrap();
    w.hold(x, held).unwrap();
    w.commit().unwrap().unwrap();
    let told: Vec<_> = crate::common::notified(&db).into_iter().filter_map(|(k, _)| match k {
        osis::core::NotificationKind::NotHeld(x) => Some((x.thing.0, x.target.0)),
        _ => None,
    }).collect();
    assert_eq!(told, vec![(x, never)]);
}

// spec/sync-status.md §3: a wait on a thing that never arrives runs on, and status lists
// nothing for it meanwhile.
#[test]
fn a_wait_on_a_thing_never_arrived_runs_on_unlisted() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 6, &c);
    let never = osis::Tid::from_bytes([7; 15]);
    let mut f = std::pin::pin!(a.wait_synced(osis::SyncScope::Thing(never)));
    for _ in 0..3 {
        assert!(f.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending());
        net.run();
        c.advance(60_000);
    }
    assert!(!a.status().unwrap().things.contains_key(&never));
}

// spec/sync-opens.md §1 (where to dial), notes/api-design.md (explicit where a wrong default is
// silent): configured dial candidates with no runtime would never be reached.
#[test]
fn dial_without_a_network_is_invalid_notes_api() {
    let mut o = cfg(8, MemStore::new(), &clock());
    o.cfg.dial = vec![format!("peer://127.0.0.1:1#{}", osis_key()).parse().unwrap()];
    assert!(matches!(osis::internals::create(o), Err(Error::Invalid(_))));
}

/// A well-formed node key in the address text form, of no node.
fn osis_key() -> String {
    let a = osis::internals::blob::address_to_text(&osis::internals::blob::Address { url: String::new(), key: [9; 32] });
    a.rsplit('#').next().unwrap().to_string()
}

// spec/wire.md §10 (the target tid): a link names its target, K and the sharer node's dialable key; it
// gives read or above.
#[test]
fn a_link_names_its_target_and_this_node() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 10, &c);
    let addr = a.listen(&["peer://127.0.0.1:1".parse().unwrap()]).unwrap().remove(0);
    let mut w = a.write();
    let t = w.create_held().unwrap();
    w.commit().unwrap();
    let l = a.make_link(t, Role::Read, a.node(), LinkOpts::default()).unwrap();
    assert_eq!(l.target().unwrap(), t);
    let text = l.to_string();
    let parsed = osis::internals::blob::ShareLink::from_text(&text).unwrap();
    assert_eq!(parsed.peers.first().map(|p| p.dialable), Some(addr.key()));
    assert!(a.links().unwrap().iter().any(|x| x.target == t && x.role == Role::Read));
    assert!(matches!(a.make_link(t, Role::Sync, a.node(), LinkOpts::default()), Err(Error::Invalid(_))));
}

// spec/history.md §9 (expiry), spec/sync-compaction.md §2 (: a value that lives while its author is there):
// `keep_alive` renews an ephemeral value with a default expiry; any other key is refused.
#[test]
fn keep_alive_needs_an_ephemeral_key_and_a_runtime_notes_ephemeral() {
    let db = db(13);
    let mut w = db.write();
    let t = w.create_held().unwrap();
    w.commit().unwrap();
    assert!(matches!(db.at(t, osis::core::NAME).keep_alive(&"x".to_string()), Err(Error::Invalid(_))));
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
fn port_node() -> (Osis, osis::Tid, osis::Tid, [u8; 32]) {
    let db = db(20);
    let mut w = db.write();
    let t = w.create_held().unwrap();
    w.at(t, osis::DynamicAspectKey::untyped(crate::common::ak("x:v.0"))).set(&Value::Int(5)).unwrap();
    w.commit().unwrap();
    let (client, secret) = db.add_client(db.node(), None).unwrap();
    (db, t, client, *secret.expose())
}

// spec/sync-transport.md §6 (Auth): a main session on the unix transport sends no secret, and then
// reads as the node itself.
#[test]
fn a_main_session_authenticates_without_a_secret() {
    let (db, t, _, _) = port_node();
    let r = osis::internals::port_answers(&db, 1, true, vec![auth(None), get(t, "x:v.0")]);
    assert!(ok_reply(&r[0]), "{r:?}");
    assert!(matches!(&r[1], Msg::Reply { outcome: Outcome::Ok { value: Value::List(v) }, .. } if v == &vec![Value::uint(0), Value::List(vec![Value::Int(5)])]), "{r:?}");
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

// spec/sync-transport.md §6 (A client's roles): a thing the client's thing may not read answers as a
// thing the node does not know (a GET of an unknown tid reads absent); an unknown method is
// `[1, 11, text]`.
#[test]
fn a_clients_thing_reads_only_what_it_may() {
    let (db, t, client, secret) = port_node();
    let unknown = osis::Tid::from_bytes([3; 15]);
    let r = osis::internals::port_answers(&db, 1, false, vec![auth(Some(secret)), get(t, "x:v.0"), get(unknown, "x:v.0"), Msg::Call { id: 3, max_reply: 4096, method: 999, args: vec![] }]);
    assert!(ok_reply(&r[0]));
    assert_eq!(r[1], r[2], "as unknown");
    assert!(matches!(&r[3], Msg::Reply { outcome: Outcome::Err { code, .. }, .. } if *code == ApiCode::UNSUPPORTED), "{r:?}");
    db.grant(t, client, Role::Read, osis::GrantOpts::default()).unwrap();
    let r = osis::internals::port_answers(&db, 1, false, vec![get(t, "x:v.0")]);
    assert!(matches!(&r[0], Msg::Reply { outcome: Outcome::Ok { value: Value::List(v) }, .. } if v == &vec![Value::uint(0), Value::List(vec![Value::Int(5)])]), "granted: {r:?}");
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
    a.listen(&["peer://127.0.0.1:1".parse().unwrap()]).unwrap();
    let b = on(&net, 45, &c);
    let mut w = a.write();
    let t = w.create_held().unwrap();
    w.commit().unwrap();
    let link = a.make_link(t, Role::Read, a.node(), LinkOpts::default()).unwrap();
    net.set_online(0, false);
    let mut f = std::pin::pin!(b.redeem(&link, b.node()));
    let mut poll = || f.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop()));
    assert!(poll().is_pending());
    net.advance(FOLLOW_LINK_MS - 60_000);
    assert!(poll().is_pending(), "waits within the follow time");
    net.advance(120_000);
    assert!(matches!(poll(), std::task::Poll::Ready(Err(Error::Network(_)))), "fails once given up");
    assert!(!matches!(b.role_on(t), Ok(Some(_))), "joined nothing");
}

// spec/links.md §4 (Sharer's removal; the seed thing goes): an ended link is listed no more and
// ending it again changes nothing; its joiner keeps its role until set_role removes it,
// through the link's thing.
#[test]
fn an_ended_links_joiner_stays_until_removed() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 46, &c);
    a.listen(&["peer://127.0.0.1:1".parse().unwrap()]).unwrap();
    let b = on(&net, 47, &c);
    let mut w = a.write();
    let t = w.create_held().unwrap();
    w.commit().unwrap();
    let link = a.make_link(t, Role::Read, a.node(), LinkOpts::default()).unwrap();
    assert_eq!(drive(&net, b.redeem(&link, b.node())).unwrap(), t);
    let id = a.links().unwrap().into_iter().find(|l| l.target == t).unwrap().id;
    a.end_link(id).unwrap();
    assert!(a.links().unwrap().is_empty(), "ended");
    a.end_link(id).unwrap();
    // the joiner: b's node thing, as it named (spec/links.md §2 Redeem)
    let joiner = b.node();
    let joined = |a: &Osis| a.actors(t).unwrap().into_iter().any(|h| h.actor == joiner);
    assert!(joined(&a), "the joiner keeps its role");
    a.set_role(t, joiner, None, osis::SetRoleOpts::default()).unwrap();
    assert!(!joined(&a), "removed");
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
    a.listen(&["peer://127.0.0.1:1".parse().unwrap()]).unwrap();
    let b = on(&net, 53, &c);
    let mut w = a.write();
    let t = w.create_held().unwrap();
    w.commit().unwrap();
    let link = a.make_link(t, Role::Write, a.node(), LinkOpts::default()).unwrap();
    let k = a.links().unwrap().into_iter().find(|l| l.target == t).unwrap().id.thing();
    let mut f = std::pin::pin!(b.redeem(&link, b.node()));
    let mut poll = || f.as_mut().poll(&mut Context::from_waker(Waker::noop()));
    assert!(poll().is_pending());
    let mut steps = 0;
    while !b.engine(|e| e.joined_link(&k)) {
        assert!(poll().is_pending(), "not joined");
        assert!(net.step(), "never joined");
        steps += 1;
    }
    assert!(steps > 1);
    assert!(matches!(poll(), std::task::Poll::Ready(Ok(x)) if x == t));
    assert_eq!(b.role_on(t).unwrap(), Some(Role::Write));
}

// spec/permissions.md §1.2, §2 (the public), spec/wire.md §10 (locator): a grant to the public lets every party read: a client's thing of the node
// granted nothing, and a stranger node by a locator, which a private thing has none of. The
// public holds read at most, and removing its grant makes the thing private again.
#[test]
fn the_publics_grant_round_trip() {
    use osis::{GrantOpts, ActorKind, Tid};
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 48, &c);
    a.listen(&["peer://127.0.0.1:1".parse().unwrap()]).unwrap();
    let b = on(&net, 49, &c);
    let mut w = a.write();
    let t = w.create_held().unwrap();
    w.at(t, osis::core::NAME).set(&"open".to_string()).unwrap();
    w.commit().unwrap();
    let (client, _) = a.add_client(a.node(), None).unwrap();
    let client = osis::internals::Internals::acting_as(&a, client);
    assert_eq!(client.at(t, osis::core::NAME).get().unwrap(), None, "a client granted nothing");
    assert!(matches!(a.grant(t, Tid::PUBLIC, Role::Write, GrantOpts::default()), Err(Error::Invalid(_))), "read at most");
    assert!(matches!(a.grant(t, Tid::PUBLIC, Role::Read, GrantOpts { may_grant: true, ..GrantOpts::default() }), Err(Error::Invalid(_))));
    a.grant(t, Tid::PUBLIC, Role::Read, GrantOpts::default()).unwrap();
    assert!(a.actors(t).unwrap().iter().any(|h| h.actor == Tid::PUBLIC && h.kind == ActorKind::Public && h.role == Role::Read));
    assert_eq!(client.at(t, osis::core::NAME).get().unwrap().as_deref(), Some("open"), "every party reads it");
    let link = a.locator(t).unwrap();
    assert_eq!(link.target().unwrap(), t);
    assert_eq!(drive(&net, b.redeem(&link, b.node())).unwrap(), t);
    assert_eq!(b.at(t, osis::core::NAME).get().unwrap().as_deref(), Some("open"), "a stranger reads it by the link");
    a.set_role(t, Tid::PUBLIC, None, osis::SetRoleOpts::default()).unwrap();
    assert!(!a.grants(t).unwrap().contains_key(&osis::Actor::PUBLIC));
    assert_eq!(client.at(t, osis::core::NAME).get().unwrap(), None, "private again");
}

/// `db` grants the node `to`, a stranger, `role` on `t` (`internals::introduced`).
fn grant_stranger(db: &Osis, t: osis::Tid, to: &Osis, role: Role) {
    osis::internals::introduced(to, to.node(), db, || db.grant(t, to.node(), role, Default::default())).unwrap().unwrap();
}

// spec/links.md §5 Redeeming a locator, spec/sync-set.md §2: B reads S by a locator; H, an actor on S's
// roster, is followed there, and gives B no role, granted read on it, until B holds it: redeeming
// H's locator makes B's node thing hold H.
#[test]
fn a_locator_of_a_followed_actor_is_held_by_its_joiner() {
    use osis::GrantOpts;
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 52, &c);
    a.listen(&["peer://127.0.0.1:1".parse().unwrap()]).unwrap();
    let b = on(&net, 53, &c);
    let mut w = a.write();
    let s = w.create_held().unwrap();
    let h = w.create_actor(a.node()).unwrap();
    w.hold(a.node(), h).unwrap();
    w.commit().unwrap();
    for t in [s, h] {
        grant_stranger(&a, t, &b, Role::Read);
    }
    a.grant(s, h, Role::Read, GrantOpts::default()).unwrap();
    let root = b.node();
    assert_eq!(drive(&net, b.redeem(&a.locator(s).unwrap(), root)).unwrap(), s);
    net.run();
    assert_eq!(b.role_on(h).unwrap(), None, "followed, not held");
    assert!(!b.holds(root, h).unwrap());
    assert_eq!(drive(&net, b.redeem(&a.locator(h).unwrap(), root)).unwrap(), h);
    net.run();
    assert!(b.holds(root, h).unwrap(), "the joiner holds H");
    assert_eq!(b.role_on(h).unwrap(), Some(Role::Read));
}

// spec/links.md §5 Redeeming a locator: a reader removed and granted again reaches the thing by a
// locator again. B's node thing still holds T by the strong its first redeem wrote; its role there
// went with its removal, so T is outside its node closure until it learns its grant again.
#[test]
fn a_reader_removed_and_granted_again_redeems_a_locator() {
    use osis::SetRoleOpts;
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 54, &c);
    a.listen(&["peer://203.0.113.1:4040".parse().unwrap()]).unwrap();
    let b = on(&net, 55, &c);
    b.listen(&["peer://203.0.113.2:4040".parse().unwrap()]).unwrap();
    let mut w = a.write();
    let t = w.create(a.node(), None).unwrap();
    w.hold(a.node(), t).unwrap();
    w.at(t, osis::core::NAME).set(&"v".to_string()).unwrap();
    w.commit().unwrap();
    a.publish_dial_on(&[t]).unwrap();
    grant_stranger(&a, t, &b, Role::Read);
    assert_eq!(drive(&net, b.redeem(&a.locator(t).unwrap(), b.node())).unwrap(), t);
    net.run();
    let bn = b.node();
    net.expect(move |n, k| n == bn && matches!(k, N::LostAccess(x) if x.thing.0 == t));
    a.set_role(t, b.node(), None, SetRoleOpts::default()).unwrap();
    net.run();
    assert_eq!(b.role_on(t).unwrap(), None, "removed");
    grant_stranger(&a, t, &b, Role::Read);
    assert_eq!(drive(&net, b.redeem(&a.locator(t).unwrap(), b.node())).unwrap(), t);
    net.run();
    assert_eq!(b.at(t, osis::core::NAME).get().unwrap(), Some("v".to_string()));
}

// spec/permissions.md §2.4, spec/sync-judgement.md §2 Permissions units, spec/links.md §2 Redeem: an actor is known wherever a thing it holds a role on is
// read, and a joiner holds a role on K. A stranger is no grantee (`UnknownThing`); B redeeming A's link makes B's node an actor of K,
// which A administers, so A grants it; once B leaves K and the target, A reads nothing B holds a
// role on and refuses a grant to it, until B joins by another link, which `wait_known` waits for.
#[test]
fn a_grant_needs_an_actor_known_here() {
    use osis::{GrantOpts, SetRoleOpts};
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 50, &c);
    a.listen(&["peer://127.0.0.1:1".parse().unwrap()]).unwrap();
    let b = on(&net, 51, &c);
    let held = |db: &Osis| {
        let mut w = db.write();
        let t = w.create_held().unwrap();
        w.commit().unwrap();
        t
    };
    let (p, t, u) = (held(&a), held(&a), held(&a));
    let bn = b.node();
    assert!(matches!(a.grant(t, bn, Role::Read, GrantOpts::default()), Err(Error::UnknownThing { .. })), "a stranger");
    let link = a.make_link(p, Role::Read, a.node(), LinkOpts::default()).unwrap();
    assert_eq!(drive(&net, b.redeem(&link, bn)).unwrap(), p);
    net.run();
    a.grant(t, bn, Role::Read, GrantOpts::default()).unwrap();
    let k = a.links().unwrap().into_iter().find(|l| l.target == p).expect("the link").id.thing();
    // t's removal
    net.expect(move |n, k| n == bn && matches!(k, N::LostAccess(x) if x.thing.0 == t));
    for x in [k, p] {
        b.leave(bn, x, SetRoleOpts::default()).unwrap();
    }
    b.set_role(t, bn, None, SetRoleOpts::default()).ok();
    net.run();
    a.set_role(t, bn, None, SetRoleOpts::default()).unwrap();
    net.run();
    assert!(matches!(a.grant(u, bn, Role::Read, GrantOpts::default()), Err(Error::UnknownThing { .. })), "nothing tells A of B");
    let known = std::cell::Cell::new(false);
    let mut wait = std::pin::pin!(async { known.set(a.wait_known(bn).await.is_ok()) });
    let poll = |w: std::pin::Pin<&mut _>| std::future::Future::poll(w, &mut std::task::Context::from_waker(std::task::Waker::noop())).is_ready();
    assert!(!poll(wait.as_mut()), "unknown yet");
    let link = a.make_link(p, Role::Read, a.node(), LinkOpts::default()).unwrap();
    assert_eq!(drive(&net, b.redeem(&link, bn)).unwrap(), p);
    net.run();
    assert!(poll(wait.as_mut()) && known.get());
    a.grant(u, bn, Role::Read, GrantOpts::default()).unwrap();
}

// spec/sync-judgement.md §2 Permissions units: an actor on a held thing's roster is synced by its permissions unit, not held; status lists
// only what this node holds.
#[test]
fn status_lists_no_actor_not_held() {
    let (a, b, c) = crate::common::shared();
    let n = osis::internals::create(cfg(9, MemStore::new(), &c)).unwrap();
    crate::common::deliver(&n, &a);
    let g = crate::common::home(&a);
    a.grant(g, n.node(), Role::Write, Default::default()).unwrap();
    a.commit_with(|w| w.unhold(g, n.author())).unwrap();
    let listed: Vec<_> = a.status().unwrap().things.into_keys().collect();
    assert!(listed.contains(&g));
    assert!(!listed.contains(&n.node()) && !listed.contains(&b.node()), "{listed:?}");
}

// spec/links.md §2 Redeem: a link is joined unless its joiner has what it gives already. B reads T as everyone does:
// a write link gives B write, and redeeming it again, or a link giving no more, is done at once.
#[test]
fn a_link_giving_more_than_the_joiner_has_is_joined() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 60, &c);
    a.listen(&["peer://127.0.0.1:1".parse().unwrap()]).unwrap();
    let b = on(&net, 61, &c);
    let t = a.commit_with(|w| w.create_held()).unwrap();
    a.grant(t, osis::Actor::PUBLIC, Role::Read, Default::default()).unwrap();
    assert_eq!(drive(&net, b.redeem(&a.locator(t).unwrap(), b.node())).unwrap(), t);
    net.run();
    assert_eq!(b.role_on(t).unwrap(), Some(Role::Read));
    let link = |r| a.make_link(t, r, a.node(), LinkOpts::default()).unwrap();
    let (write, read) = (link(Role::Write), link(Role::Read));
    assert_eq!(drive(&net, b.redeem(&write, b.node())).unwrap(), t);
    assert_eq!(b.role_on(t).unwrap(), Some(Role::Write));
    net.run();
    net.set_online(0, false);
    for l in [&write, &read] {
        let mut f = std::pin::pin!(b.redeem(l, b.node()));
        assert!(matches!(f.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())), std::task::Poll::Ready(Ok(x)) if x == t), "nothing to join");
    }
}

// `ActorKind::Unknown`: an actor whose creation is not here is never taken for another kind, at any
// message of B's first sync of T.
#[test]
fn an_actors_kind_is_not_guessed() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 62, &c);
    a.listen(&["peer://127.0.0.1:1".parse().unwrap()]).unwrap();
    let (b, other) = (on(&net, 63, &c), on(&net, 64, &c));
    let t = a.commit_with(|w| w.create_held()).unwrap();
    for x in [&b, &other] {
        grant_stranger(&a, t, x, Role::Read);
    }
    let l = a.locator(t).unwrap();
    let mut f = std::pin::pin!(b.redeem(&l, b.node()));
    let mut kinds = Vec::new();
    let mut done = false;
    for _ in 0..500 {
        done = done || f.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_ready();
        kinds.extend(b.actors(t).unwrap().into_iter().filter(|x| x.actor == other.node()).map(|x| x.kind));
        if !net.step() {
            break;
        }
    }
    kinds.dedup();
    assert!(done && !kinds.is_empty());
    assert!(kinds.iter().all(|k| matches!(k, osis::ActorKind::Unknown | osis::ActorKind::Node)), "{kinds:?}");
}

// spec/sync-opens.md §6 Show: a joiner of a single-use link holds K by its node thing alone once L leaves, and the
// sharer has none of that thing's log, so K is refused it. Its Show carries what makes its node thing an actor and
// its keys, so the sharer follows that log, takes its key proof and knows it: it may grant it.
#[test]
fn a_single_use_joiner_is_known_to_the_sharer() {
    use osis::GrantOpts;
    let c = clock();
    let net = ManualNet::new(c.clone());
    let a = on(&net, 50, &c);
    a.listen(&["peer://127.0.0.1:1".parse().unwrap()]).unwrap();
    let b = on(&net, 51, &c);
    let (p, t) = (a.commit_with(|w| w.create_held()).unwrap(), a.commit_with(|w| w.create_held()).unwrap());
    let bn = b.node();
    let link = a.make_link(p, Role::Read, a.node(), LinkOpts { until: None, single_use: true }).unwrap();
    assert_eq!(drive(&net, b.redeem(&link, bn)).unwrap(), p);
    drive(&net, a.wait_known(bn)).unwrap();
    a.grant(t, bn, Role::Read, GrantOpts::default()).unwrap();
}
