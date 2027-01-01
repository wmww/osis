//! The client port end to end (spec/wire.md §11.2 kinds 24-29, spec/sync-transport.md §6): thin
//! clients (`Osis::connect`) of nodes on one in-process test network (`internals::ManualNet`), one
//! manual clock. A call on the test network runs it until quiet.

use crate::common::Held as _;
use crate::common::{TestReads as _, TestWrites as _};
use crate::common::{Dir, ak, cfg, client_thing, clock, signal, typed, untyped};
use osis::internals::{ManualClock, ManualNet};
use osis::{ActorId, Aspect, Secret, Error, Login, Osis, Role, Tid, Value};
use osis::internals::Internals as _;
use std::sync::mpsc::{Receiver, channel};
use std::sync::Arc;

/// Node `seed` on `net`, listening.
fn node(net: &ManualNet, seed: u64, c: &Arc<ManualClock>) -> (Osis, osis::Address) {
    node_on(cfg(seed, osis::internals::MemStore::new(), c), net)
}

fn node_on(mut o: osis::internals::Opening, net: &ManualNet) -> (Osis, osis::Address) {
    o.knobs.net = Some(net.clone());
    let db = osis::internals::create(o).unwrap();
    let addr = db.listen(&["peer://127.0.0.1:1"]).unwrap().remove(0);
    (db, addr)
}

fn app(net: &ManualNet, c: &Arc<ManualClock>) -> osis::internals::Knobs {
    let mut a = osis::internals::Knobs::default();
    a.net = Some(net.clone());
    a.clock = Some(c.clone());
    a.seed = Some(900);
    a.pump = true;
    a
}

/// Polls `f` once: on the test network a connection is made within one poll.
fn ready<T>(f: impl std::future::Future<Output = T>) -> T {
    let mut f = std::pin::pin!(f);
    match f.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) {
        std::task::Poll::Ready(v) => v,
        std::task::Poll::Pending => panic!("not ready on the test network"),
    }
}

fn connect(net: &ManualNet, c: &Arc<ManualClock>, addr: &osis::Address, secret: &Secret) -> osis::Result<Osis> {
    ready(osis::internals::connect(&Login::Client { at: addr.clone(), secret: secret.clone() }, app(net, c)))
}

fn v() -> Aspect<Value> {
    untyped("x:v.0")
}

/// A node holding thing `t` (`x:v.0` = 5), a client registered, granted `role` on `t`, and the
/// client connected.
struct World {
    net: ManualNet,
    c: Arc<ManualClock>,
    a: Osis,
    addr: osis::Address,
    t: Tid,
    client: ActorId,
    secret: Secret,
    /// T's actor, and a thing minted with it, which holds what else is.
    actor: ActorId,
    home: Tid,
}

fn world(role: Option<Role>) -> World {
    world_of(role, false)
}

/// `pump`: the node's watches are called by this thread (`Knobs::pump`).
fn world_of(role: Option<Role>, pump: bool) -> World {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let mut o = cfg(1, osis::internals::MemStore::new(), &c);
    o.knobs.pump = pump;
    let (a, addr) = node_on(o, &net);
    let (t, actor) = crate::common::thing_and_actor(&a);
    let mut w = a.write();
    let home = w.create_held_with_admin(actor).unwrap();
    w.at(home, v()).set(&Value::Int(0)).unwrap();
    w.commit().unwrap();
    let mut w = a.write();
    w.at(t, v()).set(&Value::Int(5)).unwrap();
    w.commit().unwrap();
    let (client, secret) = crate::common::client(&a, a.node_root(), None).unwrap();
    if let Some(r) = role {
        a.set_role(t, client, crate::common::full(r), Default::default()).unwrap();
    }
    World { net, c, a, addr, t, client, secret, actor, home }
}

/// A watch of `t`'s `x:v.0`, and what it gave.
fn changes(db: &Osis, t: Tid) -> (osis::Watch, Receiver<osis::Result<Option<Value>>>) {
    crate::common::follow(db, move |r| r.at(t, v()).get())
}

// spec/sync-transport.md §6 (A client's roles): a thing the client's actor may not read answers every
// method as a thing the node does not know, writes included.
#[test]
fn a_hidden_thing_reads_as_unknown_through_a_thin_client() {
    let w = world(None);
    let cl = connect(&w.net, &w.c, &w.addr, &w.secret).unwrap();
    let never = Tid::from_bytes([9; 24]);
    for t in [w.t, never] {
        assert_eq!(cl.at(t, v()).get().unwrap(), None);
        assert!(!cl.has_content(t).unwrap());
        assert!(cl.aspects(t).unwrap().is_empty());
        let mut x = cl.write();
        x.at(t, v()).set(&Value::Int(1)).unwrap();
        assert_eq!(x.commit().unwrap_err(), Error::UnknownThing(t), "as never known");
    }
    assert_eq!(w.a.at(w.t, v()).get().unwrap(), Some(Value::Int(5)));
}

// notes/client-port.md §1 (Watches): of all a client's watch reads, its node reads again what something moved, and tells
// that alone.
#[test]
fn a_clients_watch_costs_its_node_what_moved_at_n_and_10n() {
    use osis::internals::costs;
    // counted from the start: a debug comparison (`memo::Kind`) owed before would be a read more
    costs::take();
    let cost = |n: usize| {
        let w = world_of(Some(Role::Read), true);
        let cl = connect(&w.net, &w.c, &w.addr, &w.secret).unwrap();
        let ks: Vec<String> = (0..n).map(|i| format!("x:k{i}.0")).collect();
        w.a.commit_with(|x| ks.iter().try_for_each(|k| x.at(w.t, untyped(k)).set(&Value::Int(0)))).unwrap();
        let (_w, rx) = crate::common::follow(&cl, move |r| ks.iter().map(|k| r.at(w.t, untyped(k)).get().unwrap()).collect::<Vec<_>>());
        cl.settle().unwrap();
        assert_eq!(rx.try_iter().last().unwrap().len(), n);
        costs::take();
        w.a.commit_set(w.t, untyped("x:k3.0"), &Value::Int(1)).unwrap();
        cl.settle().unwrap();
        let cs = costs::take();
        assert_eq!(rx.try_iter().map(|v| v[3].clone()).collect::<Vec<_>>(), [Some(Value::Int(1))]);
        ["port: row read", "port: notify"].map(|x| cs.iter().find(|c| c.0 == x).map_or(0, |c| c.2))
    };
    assert_eq!(cost(10), cost(100));
    assert_eq!(cost(10), [1, 1]);
}

// notes/client-port.md §1 (Watches): beside a busy writer all that one reading of a client's watch reads is of one moment, a
// row read for the first time with those told long ago.
#[test]
fn a_clients_reading_is_of_one_moment_beside_a_writer() {
    let w = world(Some(Role::Read));
    let cl = connect(&w.net, &w.c, &w.addr, &w.secret).unwrap();
    let put = |v: i64| w.a.commit_with(|x| ["x:a.0", "x:b.0", "x:c.0"].iter().try_for_each(|k| x.at(w.t, untyped(k)).set(&Value::Int(v)))).unwrap();
    put(0);
    std::thread::scope(|s| {
        // one write beside each reading: the test network runs until it is quiet
        let (go, writes) = channel::<i64>();
        s.spawn(move || writes.iter().for_each(&put));
        let watch = cl.watch(|_| {});
        let mut seen = std::collections::BTreeSet::new();
        for i in 0..200 {
            w.c.advance(1);
            go.send(i as i64 + 1).unwrap();
            // another of them is new each time
            let ks = ["x:a.0", "x:b.0", "x:c.0"].into_iter().cycle().skip(i % 3).take(2 - i % 2);
            let got = watch.read(|r| ks.clone().map(|k| r.at(w.t, untyped(k)).get()).collect::<osis::Result<Vec<_>>>()).unwrap();
            assert!(got.windows(2).all(|x| x[0] == x[1]), "{i}: {got:?}");
            seen.insert(got[0].clone());
        }
        drop(go);
        assert!(seen.len() > 2, "{seen:?}");
    });
}

// spec/sync-transport.md §6 (A client's roles): a write the client's actor may not make is code 3.
#[test]
fn a_reader_writes_nothing() {
    let w = world(Some(Role::Read));
    let cl = connect(&w.net, &w.c, &w.addr, &w.secret).unwrap();
    assert_eq!(cl.at(w.t, v()).get().unwrap(), Some(Value::Int(5)));
    let mut x = cl.write();
    x.at(w.t, v()).set(&Value::Int(6)).unwrap();
    assert!(matches!(x.commit(), Err(Error::Permission { thing: tid, .. }) if tid == w.t));
    assert_eq!(w.a.at(w.t, v()).get().unwrap(), Some(Value::Int(5)));
}

// notes/client-port.md §3: a client's actor goes with the client, so what it makes names a
// mint admin that stays; one minted with its own is `Invalid`.
#[test]
fn a_thin_client_creates_under_a_thing_it_writes_notes_client_port() {
    let w = world(Some(Role::Admin));
    let cl = connect(&w.net, &w.c, &w.addr, &w.secret).unwrap();
    let mut x = cl.write();
    x.create(cl.actor(), None).unwrap();
    assert!(matches!(x.commit(), Err(Error::Invalid(_))));
    let mut x = cl.write();
    let n = x.create(w.actor, None).unwrap();
    x.at(w.home, osis::core::HOLDS).add(&osis::Strong(n)).unwrap();
    x.at(n, v()).set(&Value::Int(1)).unwrap();
    x.commit().unwrap();
    assert_eq!(w.a.at(n, v()).get().unwrap(), Some(Value::Int(1)));
    assert_eq!(cl.at(n, v()).get().unwrap(), Some(Value::Int(1)));
}

// spec/wire.md §11.2 row 32 (A client's roles): a client leaves its own actor's role, and
// only that: another actor's is `Invalid`.
#[test]
fn a_thin_client_leaves_its_own_role() {
    let w = world(Some(Role::Read));
    let cl = connect(&w.net, &w.c, &w.addr, &w.secret).unwrap();
    assert_eq!(cl.at(w.t, v()).get().unwrap(), Some(Value::Int(5)));
    let node = w.a.actor();
    assert!(matches!(cl.set_role(w.t, node, None, Default::default()), Err(Error::Invalid(_))));
    assert!(matches!(cl.set_role(w.t, w.client, crate::common::full(Role::Admin), Default::default()), Err(Error::Invalid(_))), "it gives no role");
    cl.set_role(w.t, cl.actor(), None, Default::default()).unwrap();
    assert!(!w.a.grants(w.t).unwrap().contains_key(&w.client), "the grant ended");
    assert_eq!(cl.at(w.t, v()).get().unwrap(), None, "hidden from the client now");
    assert_eq!(w.a.at(w.t, v()).get().unwrap(), Some(Value::Int(5)));
}

// spec/wire.md §2 Protocol version 1 limits: a write through a node carries at most `MAX_WRITE_OPS`
// (1024) ops.
#[test]
fn a_write_through_a_node_is_bounded_notes_client_port() {
    let w = world(Some(Role::Write));
    let cl = connect(&w.net, &w.c, &w.addr, &w.secret).unwrap();
    let mut x = cl.write();
    for i in 0..1025 {
        x.at(w.t, v()).set(&Value::Int(i)).unwrap();
    }
    assert!(matches!(x.commit(), Err(Error::Invalid(_))));
    let mut x = cl.write();
    for i in 0..1024 {
        x.at(w.t, v()).set(&Value::Int(i)).unwrap();
    }
    x.commit().unwrap();
    assert_eq!(w.a.at(w.t, v()).get().unwrap(), Some(Value::Int(1023)));
}

// spec/sync-transport.md §6, notes/client-port.md §1: a watch at the node hears the value at
// once, then each change wherever made; once dropped it hears nothing and the node's
// goes too.
#[test]
fn a_watch_through_a_thin_client() {
    use osis::internals::Internals as _;
    let w = world(Some(Role::Write));
    let cl = connect(&w.net, &w.c, &w.addr, &w.secret).unwrap();
    let before = w.a.watches();
    let (sub, rx) = changes(&cl, w.t);
    cl.settle().unwrap();
    assert_eq!(rx.try_recv().unwrap(), Ok(Some(Value::Int(5))));
    crate::common::commit_with(&w.a, |x| x.at(w.t, v()).set(&Value::Int(6)));
    cl.settle().unwrap();
    assert_eq!(rx.try_recv().unwrap(), Ok(Some(Value::Int(6))));
    let mut x = cl.write();
    x.at(w.t, v()).set(&Value::Int(7)).unwrap();
    x.commit().unwrap();
    cl.settle().unwrap();
    assert_eq!(rx.try_recv().unwrap(), Ok(Some(Value::Int(7))));
    assert!(rx.try_recv().is_err(), "an unchanged value is not told again");
    assert_eq!(w.a.watches(), before + 1);
    drop(sub);
    w.net.run();
    assert_eq!(w.a.watches(), before, "ended at the node too");
    crate::common::commit_with(&w.a, |x| x.at(w.t, v()).set(&Value::Int(8)));
    cl.settle().unwrap();
    assert!(rx.try_recv().is_err());
}

// spec/sync-transport.md §6 (End of a client session): a client is shut out at once by either of two acts, each whole by
// itself: its thing destroyed, or its entry taken out. Every later call is refused, and its watches hear nothing more.
#[test]
fn a_client_taken_away_is_refused() {
    for destroyed in [true, false] {
        let w = world(Some(Role::Write));
        let cl = connect(&w.net, &w.c, &w.addr, &w.secret).unwrap();
        let (_sub, rx) = changes(&cl, w.t);
        cl.settle().unwrap();
        assert!(rx.try_recv().is_ok());
        w.c.advance(1);
        if destroyed {
            w.a.destroy(client_thing(&w.a, w.client)).unwrap();
        } else {
            w.a.commit_with(|x| x.at(w.a.node_root(), osis::core::CLIENTS).path::<osis::core::Client>(osis::p![w.client]).remove()).unwrap();
        }
        // no request in between: the Notify's own check ends it
        crate::common::commit_with(&w.a, |x| x.at(w.t, v()).set(&Value::Int(6)));
        w.a.settle().unwrap();
        w.net.run();
        assert_eq!(cl.settle(), Err(Error::Closed), "destroyed {destroyed}");
        assert!(rx.try_recv().is_err(), "an ended session hears nothing");
        assert_eq!(cl.at(w.t, v()).get(), Err(Error::Closed));
        assert!(matches!(connect(&w.net, &w.c, &w.addr, &w.secret), Err(Error::Invalid(_))));
    }
}

// spec/sync-transport.md §6 (Auth): an entry counts only for the actor of the thing it names: one that names the node
// itself, or another's actor, lets nobody in.
#[test]
fn an_entry_for_an_actor_not_its_things_lets_nobody_in() {
    let w = world(Some(Role::Write));
    let entry = w.a.at(w.a.node_root(), osis::core::CLIENTS).get().unwrap().unwrap()[&w.client].clone();
    let secret = osis::Secret::random();
    let other = w.a.make_actor(w.t).unwrap();
    for (actor, in_) in [(w.a.actor(), false), (other, false), (w.client, true)] {
        let entry = osis::core::Client { secret_hash: secret.hash(), ..entry.clone() };
        w.a.commit_with(|x| x.at(w.a.node_root(), osis::core::CLIENTS).set(&[(actor, entry)].into())).unwrap();
        assert_eq!(connect(&w.net, &w.c, &w.addr, &secret).is_ok(), in_, "{actor}");
    }
}

// notes/client-port.md §1: what only the node may do takes admin on the node root, which a client has not.
#[test]
fn a_client_is_not_given_the_nodes_own_state() {
    let w = world(Some(Role::Admin));
    let cl = connect(&w.net, &w.c, &w.addr, &w.secret).unwrap();
    let root = cl.node_root();
    let u = |r: Result<(), Error>| assert_eq!(r, Err(Error::Permission { thing: root, needs: Role::Admin }));
    let t = w.t;
    u(cl.make_actor(t).map(drop));
    assert_eq!(cl.at(root, osis::core::CLIENTS).get(), Ok(None));
    assert!(matches!(cl.set_role(t, w.client, crate::common::full(Role::Read), Default::default()), Err(Error::Invalid(_))));
    // the node root is the node's alone (notes/notifications.md, Who reads them)
    assert!(cl.history(&osis::Scope::Aspects(vec![(root, osis::core::NOTIFICATION.name())]), osis::Start::Newest, usize::MAX).unwrap().items.is_empty());
    u(cl.make_link(t, Role::Read, root, Default::default()).map(drop));
    u(cl.links().map(drop));
    u(cl.forks().map(drop));
    u(cl.addresses().map(drop));
}

// notes/client-port.md §1: a string or blob of any size is read through a client as at the node, a piece at a time, from
// anywhere in it; one replaced meanwhile fails what is left of the reading, and one it may not read is none.
#[test]
fn a_client_streams_a_large_value() {
    use std::io::{Read, Seek, SeekFrom};
    let w = world(Some(Role::Write));
    let cl = connect(&w.net, &w.c, &w.addr, &w.secret).unwrap();
    let big: String = (0..3_000_000).map(|i| format!("{i:07}")).collect();
    for x in ["small", &big] {
        w.a.commit_with(|y| y.at(w.t, v()).set(&Value::Str(x.into()))).unwrap();
        let mut s = cl.at(w.t, v()).stream().unwrap().unwrap();
        assert_eq!(s.seek(SeekFrom::End(0)).unwrap(), x.len() as u64);
        s.rewind().unwrap();
        let mut all = String::new();
        s.read_to_string(&mut all).unwrap();
        assert!(all == x, "{} bytes read as {}", x.len(), all.len());
        let from = x.len() - 3;
        s.seek(SeekFrom::Start(from as u64)).unwrap();
        let mut end = String::new();
        s.read_to_string(&mut end).unwrap();
        assert_eq!(end, x[from..]);
    }
    let mut s = cl.at(w.t, v()).stream().unwrap().unwrap();
    w.a.commit_with(|y| y.at(w.t, v()).set(&Value::Int(1))).unwrap();
    assert!(s.read_to_string(&mut String::new()).is_err(), "replaced");
    assert!(matches!(cl.at(w.t, v()).stream(), Err(Error::Invalid(_))), "no string");
    let hidden = w.a.commit_with(|y| { let t = y.create_held()?; y.at(t, v()).set(&Value::Str("mine".into()))?; Ok(t) }).unwrap();
    assert!(cl.at(hidden, v()).stream().unwrap().is_none());
}

// ---- the node side, request by request ----

use osis::internals::proto::Msg;
use osis::internals::proto::api::{ApiCode, Outcome};

fn auth_as(secret: Option<&Secret>, session: u8) -> Msg {
    Msg::Auth { id: 1, secret: secret.map(|s| osis::internals::Secret32::from_bytes(crate::common::bytes(s))), session_id: [session; 16] }
}

/// A WRITE of nonce `nonce` setting `t`'s `x:v.0` to `n`.
fn write_call(nonce: u64, by: ActorId, t: Tid, n: i64) -> Msg {
    let op = Value::List(vec![Value::uint(2), Value::bytes(t.as_bytes()), Value::uint(0), Value::List(vec![Value::List(vec![]), Value::List(vec![Value::uint(0), Value::Int(n)])])]);
    let args = vec![Value::uint(nonce), Value::List(vec![Value::bytes(by.as_bytes())]), Value::List(vec![]), Value::List(vec![Value::List(vec![Value::Str("x:v.0".into()), Value::List(vec![])])]), Value::List(vec![op])];
    Msg::Call { id: 3, max_reply: 1 << 20, method: osis::internals::port_method::WRITE, args }
}

// spec/wire.md §11.2 (row 10): a write whose op is not of a listed form (a field missing or over,
// a case no API op has, a step into a set element) is refused whole as code 8, and writes nothing.
#[test]
fn a_malformed_write_is_refused() {
    let w = world(None);
    let u = Value::uint;
    let l = Value::List;
    let write = |nonce, ops: Vec<Value>| {
        let Msg::Call { id, max_reply, method, mut args } = write_call(nonce, w.a.actor(), w.t, 6) else { unreachable!() };
        let Value::List(good) = &mut args[4] else { unreachable!() };
        good.extend(ops);
        Msg::Call { id, max_reply, method, args }
    };
    let t = || Value::bytes(w.t.as_bytes());
    let path = |path: Vec<Value>, op: Vec<Value>| l(vec![u(2), t(), u(0), l(vec![l(path), l(op)])]);
    let run = |nonce, ops| osis::internals::port_answers(&w.a, nonce, true, vec![auth_as(None, 1), write(nonce, ops)]).remove(1);
    for (i, (what, op)) in [
        ("no op", l(vec![])),
        ("no such op", l(vec![u(10), t()])),
        ("an expiry of no form", l(vec![u(8), t(), u(0), l(vec![l(vec![u(2), u(5)])])])),
        ("a field over", l(vec![u(5), t(), u(0), u(0)])),
        ("a field missing", l(vec![u(5), t()])),
        ("a key index past u32", l(vec![u(5), t(), u(1 << 40)])),
        ("no such purge-by", l(vec![u(4), t(), u(0), u(9)])),
        ("no path op", path(vec![], vec![])),
        ("no such path op", path(vec![], vec![u(11), u(0)])),
        ("a path op's field missing", path(vec![], vec![u(8), u(0)])),
        ("a step into a set element", path(vec![l(vec![u(4), u(1)])], vec![u(0), u(1)])),
    ].into_iter().enumerate() {
        let got = run(i as u64 + 1, vec![op]);
        assert!(matches!(outcome(&got), Outcome::Err { code: ApiCode::INVALID, detail } if matches!(&detail[..], [Value::Str(m)] if m.starts_with("malformed"))), "{what}: {got:?}");
        assert_eq!(w.a.at(w.t, v()).get().unwrap(), Some(Value::Int(5)), "{what}");
    }
    // an aspect by a schema that is none, is not sent, or does not declare it
    let (s, other) = (osis::internals::schema::parse("t", "revision 1; aspect x:w.0: int;").unwrap().to_value(), Value::List(vec![u(0)]));
    for (i, (what, schemas, of)) in [("no schema", vec![u(1)], other.clone()), ("none sent", vec![], other.clone()), ("another's", vec![s], other)].into_iter().enumerate() {
        let Msg::Call { id, max_reply, method, mut args } = write_call(50 + i as u64, w.a.actor(), w.t, 6) else { unreachable!() };
        args[2] = l(schemas);
        args[3] = l(vec![l(vec![Value::Str("x:v.0".into()), of])]);
        let got = osis::internals::port_answers(&w.a, 50 + i as u64, true, vec![auth_as(None, 1), Msg::Call { id, max_reply, method, args }]).remove(1);
        assert!(matches!(outcome(&got), Outcome::Err { code: ApiCode::INVALID, .. }), "{what}: {got:?}");
        assert_eq!(w.a.at(w.t, v()).get().unwrap(), Some(Value::Int(5)), "{what}");
    }
    assert!(matches!(outcome(&run(100, vec![])), Outcome::Ok { .. }), "the write alone is taken");
    assert_eq!(w.a.at(w.t, v()).get().unwrap(), Some(Value::Int(6)));
}

const RESENT: u64 = 1 << 62;

fn outcome(m: &Msg) -> &Outcome {
    match m {
        Msg::Reply { outcome, .. } => outcome,
        m => panic!("not a reply: {m:?}"),
    }
}

fn unknown(m: &Msg) -> bool {
    matches!(outcome(m), Outcome::Err { code, .. } if *code == ApiCode::OUTCOME_UNKNOWN)
}

fn error_code(m: &Msg) -> Option<u64> {
    match m {
        Msg::Error { code, .. } => Some(code.0),
        _ => None,
    }
}

// spec/sync-transport.md §6 (Write nonces): a resend (bit 62) of a write
// the node remembers gets its first outcome and does not run again, on any connection of the
// session; a node holding nothing of the session answers resends code 12 and runs none until
// the session's next new write; a resend at or below the highest nonce run and not remembered
// is code 12; above it, it runs.
#[test]
fn write_nonces() {
    let w = world(None);
    let (a, t, me) = (&w.a, w.t, w.a.actor());
    let r = osis::internals::port_answers(a, 1, true, vec![auth_as(None, 1), write_call(1, me, t, 10), write_call(1 | RESENT, me, t, 11)]);
    assert!(matches!(outcome(&r[1]), Outcome::Ok { .. }));
    assert_eq!(r[1], r[2], "the first outcome, not run again");
    assert_eq!(a.at(t, v()).get().unwrap(), Some(Value::Int(10)));
    // the same session on a new connection
    let r = osis::internals::port_answers(a, 2, true, vec![auth_as(None, 1), write_call(1 | RESENT, me, t, 12)]);
    assert!(matches!(outcome(&r[1]), Outcome::Ok { .. }));
    assert_eq!(a.at(t, v()).get().unwrap(), Some(Value::Int(10)));
    // a session the node holds nothing of
    let r = osis::internals::port_answers(a, 3, true, vec![auth_as(None, 2), write_call(5 | RESENT, me, t, 13), write_call(6 | RESENT, me, t, 14), write_call(7, me, t, 15), write_call(6 | RESENT, me, t, 16), write_call(9 | RESENT, me, t, 17)]);
    assert!(unknown(&r[1]) && unknown(&r[2]), "{r:?}");
    assert!(matches!(outcome(&r[3]), Outcome::Ok { .. }));
    assert!(unknown(&r[4]), "at or below the highest run");
    assert!(matches!(outcome(&r[5]), Outcome::Ok { .. }), "above it: never received");
    assert_eq!(a.at(t, v()).get().unwrap(), Some(Value::Int(17)));
}

// spec/wire.md §11.2 (an ended session (below) counts toward neither): an ended session is no
// authenticated one, so it holds no place under `max_clients`; a client that can no longer
// authenticate (removed, or past its `until`) keeps no write outcomes at the node.
#[test]
fn ended_sessions_hold_nothing() {
    let w = world(Some(Role::Write));
    let until = osis::Time(crate::common::T0 + 60_000);
    let mut clients: Vec<(ActorId, Secret)> = (0..7).map(|_| crate::common::client(&w.a, w.a.node_root(), None).unwrap()).collect();
    clients.push(crate::common::client(&w.a, w.a.node_root(), Some(until)).unwrap());
    for (actor, _) in &clients {
        w.a.set_role(w.t, *actor, crate::common::full(Role::Write), Default::default()).unwrap();
    }
    let mut conn = 100;
    for (i, (actor, s)) in clients.iter().enumerate() {
        for k in 0..8u8 {
            conn += 1;
            let r = osis::internals::port_answers(&w.a, conn, false, vec![auth_as(Some(s), k), write_call(1, *actor, w.t, (i * 8) as i64 + k as i64)]);
            assert!(matches!(outcome(&r[1]), Outcome::Ok { .. }), "{r:?}");
        }
    }
    assert_eq!(osis::internals::port_held(&w.a), (64, 64));
    let late = crate::common::client(&w.a, w.a.node_root(), None).unwrap().1;
    let r = osis::internals::port_answers(&w.a, conn + 1, false, vec![auth_as(Some(&late), 1)]);
    assert_eq!(error_code(&r[0]), Some(4), "full");
    w.a.destroy(client_thing(&w.a, clients[0].0)).unwrap();
    w.c.advance(60_000);
    let r = osis::internals::port_answers(&w.a, conn + 2, false, vec![auth_as(Some(&late), 1)]);
    assert!(matches!(&r[0], Msg::Reply { .. }), "{r:?}");
    assert_eq!(osis::internals::port_held(&w.a), (49, 48), "the removed and the expired client's sessions and outcomes went");
}

// spec/sync-transport.md §6 (Auth): past `max_clients` (64) authenticated client sessions of all
// clients, Error 4.
#[test]
fn clients_together_are_bounded() {
    let w = world(None);
    let secrets: Vec<Secret> = (0..9).map(|_| crate::common::client(&w.a, w.a.node_root(), None).unwrap().1).collect();
    let mut conn = 100;
    for s in &secrets[..8] {
        for _ in 0..8 {
            conn += 1;
            let r = osis::internals::port_answers(&w.a, conn, false, vec![auth_as(Some(s), 1)]);
            assert!(matches!(&r[0], Msg::Reply { .. }), "{r:?}");
        }
    }
    let r = osis::internals::port_answers(&w.a, conn + 1, false, vec![auth_as(Some(&secrets[8]), 1)]);
    assert_eq!(error_code(&r[0]), Some(4));
}

// spec/wire.md §11.2 (Subscriptions): at most `MAX_SUBS` (4096) live subscriptions per
// connection, Error 4 past it; a Sub reusing a live subscription's id is Error 2
// (spec/wire.md §11.1).
#[test]
fn subscriptions_per_connection_are_bounded() {
    let w = world(None);
    let filter = Value::List(vec![Value::uint(0)]);
    let sub = |id: u32| Msg::Sub { id, max_reply: 1 << 16, filter: filter.clone() };
    let mut msgs = vec![auth_as(None, 1)];
    msgs.extend((1..=4096).map(sub));
    msgs.push(sub(1));
    msgs.push(sub(5000));
    let r = osis::internals::port_answers(&w.a, 1, true, msgs);
    assert!(r[1..=4096].iter().all(|m| matches!(outcome(m), Outcome::Ok { .. })));
    assert_eq!(error_code(&r[4097]), Some(2), "a live id reused");
    assert_eq!(error_code(&r[4098]), Some(4), "past the cap");
}

// spec/wire.md §11.2 (A Reply whose message exceeds it is replaced by `[1, 5, max_reply]`): a reply exactly as long as its `max_reply` is sent; one
// byte shorter a bound, it is too large.
#[test]
fn a_reply_at_its_bound_is_sent() {
    let w = world(None);
    crate::common::commit_with(&w.a, |x| x.at(w.t, v()).set(&Value::Str("x".repeat(20_000))));
    let args = vec![Value::bytes(w.t.as_bytes()), Value::Str("x:v.0".into()), Value::List(vec![])];
    let sub = |max_reply: u64| osis::internals::port_answers(&w.a, 1, true, vec![auth_as(None, 1), Msg::Call { id: 1, max_reply, method: osis::internals::port_method::GET, args: args.clone() }]);
    let first = sub(1 << 16);
    assert!(matches!(outcome(&first[1]), Outcome::Ok { .. }));
    let n = first[1].encode().len() as u64;
    assert!(matches!(outcome(&sub(n)[1]), Outcome::Ok { .. }), "a reply of exactly max_reply bytes is sent");
    assert!(matches!(outcome(&sub(n - 1)[1]), Outcome::Err { code, .. } if *code == ApiCode::TOO_LARGE), "one byte past it is too large");
}

// spec/sync-transport.md §6 (Client session): a client's secret goes over a keyed
// transport only: `connect` refuses a socket address.
#[test]
fn a_secret_never_goes_to_a_socket() {
    let w = world(None);
    let sock: osis::Address = format!("unix:///tmp/x.sock#{}", w.addr.to_string().split('#').nth(1).unwrap()).parse().unwrap();
    assert!(matches!(connect(&w.net, &w.c, &sock, &w.secret), Err(Error::Invalid(_))));
}

// spec/sync-transport.md §6 (Client session), as notes/client-port.md Reconnect has it: a
// lost connection is `Network` to calls and to watches; once the node is back, a call dials
// again, and the watch hears the value again.
#[test]
fn a_lost_connection_comes_back() {
    let w = world(Some(Role::Write));
    let cl = connect(&w.net, &w.c, &w.addr, &w.secret).unwrap();
    let (_sub, rx) = changes(&cl, w.t);
    cl.settle().unwrap();
    assert_eq!(rx.try_recv().unwrap(), Ok(Some(Value::Int(5))));
    w.net.set_online(0, false);
    w.net.run();
    assert!(matches!(cl.settle(), Err(Error::Network(_))));
    assert!(matches!(rx.try_recv().unwrap(), Err(Error::Network(_))));
    assert!(matches!(cl.at(w.t, v()).get(), Err(Error::Network(_))));
    w.net.set_online(0, true);
    w.net.run();
    // the call finding it down dials again, failing at once; the next finds it up
    assert!(matches!(cl.at(w.t, v()).get(), Err(Error::Network(_))));
    w.net.run();
    assert_eq!(cl.at(w.t, v()).get().unwrap(), Some(Value::Int(5)));
    crate::common::commit_with(&w.a, |x| x.at(w.t, v()).set(&Value::Int(6)));
    cl.settle().unwrap();
    assert_eq!(rx.try_iter().last(), Some(Ok(Some(Value::Int(6)))));
}

// A secret goes nowhere but to a node elsewhere: never to a socket.
#[test]
fn a_secret_goes_to_no_socket() {
    let w = world(None);
    let mut at = w.addr.to_string();
    at.replace_range(..at.find('#').unwrap(), "unix:///nowhere.sock");
    let l = Login::Client { at: at.parse().unwrap(), secret: w.secret.clone() };
    assert!(matches!(ready(osis::internals::connect(&l, app(&w.net, &w.c))), Err(Error::Invalid(_))));
}

// spec/sync-transport.md §6 (Write nonces): a client session's write
// whose answer was lost is sent again, marked, once the connection is back, and the node
// answers it with its first outcome: it applied once.
#[test]
fn a_write_whose_answer_was_lost_applies_once() {
    let w = world(Some(Role::Write));
    let cl = connect(&w.net, &w.c, &w.addr, &w.secret).unwrap();
    crate::common::keep_day(&w.a, w.t, &["x:v.0"]);
    let listed = || w.a.history(&osis::Scope::Thing(w.t), osis::Start::Newest, usize::MAX).unwrap().items.into_iter().map(|c| c.id).collect::<Vec<_>>();
    let before = listed();
    w.net.lose_next_bytes_to(1);
    let mut x = cl.write();
    x.at(w.t, v()).set(&Value::Int(6)).unwrap();
    let made = x.commit().unwrap().unwrap();
    let after = listed();
    assert_eq!(after.iter().filter(|c| !before.contains(c)).collect::<Vec<_>>(), vec![&made], "applied once");
    assert_eq!(after[0], made);
}

// spec/sync-transport.md §6 (`unix:///path`), over the product's transports: a socket client
// of a node on its own runtime reads, writes and watches as the node itself, and a watch hears
// a change made at the node.
#[test]
fn a_socket_client_over_a_real_socket() {
    let dir = Dir::new("port-real-socket");
    let mut o = osis::internals::Opening::dir(dir.0.clone());
    o.net = Some(osis::internals::dialing(Vec::new()));
    o.knobs.no_listen = true;
    let a = osis::internals::create(o).unwrap();
    let t = a.commit_with(|x| {
        let t = x.create_held()?;
        x.at(t, v()).set(&Value::Int(5))?;
        Ok(t)
    })
    .unwrap();
    let cl = crate::common::block_on(Osis::connect(&Login::Store(dir.0.clone()))).unwrap();
    assert_eq!(cl.actor(), a.actor());
    assert_eq!(cl.at(t, v()).get().unwrap(), Some(Value::Int(5)));
    let (_sub, rx) = changes(&cl, t);
    assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap(), Ok(Some(Value::Int(5))));
    crate::common::commit_with(&a, |x| x.at(t, v()).set(&Value::Int(6)));
    assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap(), Ok(Some(Value::Int(6))));
    let mut x = cl.write();
    x.at(t, v()).set(&Value::Int(7)).unwrap();
    x.commit().unwrap();
    assert_eq!(a.at(t, v()).get().unwrap(), Some(Value::Int(7)));
    drop(cl);
}

/// The schema `every_op` writes by. No node knows it.
const OPS: &str = "aspect x:v.0: int; aspect x:m.0: map<string, any>; aspect x:o.0: string; aspect x:l.0: list<int>; aspect x:s.0: set<int>; aspect x:gone.0: int; aspect x:c.0: counter<int>;";

/// One write of every kind of op on `t` and on `n`, through `db`.
fn every_op(db: &Osis, t: Tid, n: Tid) {
    let k = |a: &str| typed(OPS, a);
    let mut x = db.write();
    x.at(n, k("x:v.0")).set(&Value::Int(1)).unwrap();
    x.at(t, k("x:m.0")).path(osis::p!["b"]).set(&Value::Int(2)).unwrap();
    x.at(t, k("x:o.0")).set(&Value::Str("o".into())).unwrap();
    x.at(t, k("x:l.0")).set(&Value::List(vec![Value::Int(1), Value::Int(2), Value::Int(3)])).unwrap();
    x.at(t, k("x:s.0")).add(&Value::Int(4)).unwrap();
    x.at(t, k("x:gone.0")).set(&Value::Int(0)).unwrap();
    x.at(t, k("x:c.0")).edit(&Value::Int(0), &Value::Int(1)).unwrap();
    x.commit().unwrap();
    let mut x = db.write();
    x.at(t, k("x:l.0")).splice(1..2, &Value::List(vec![Value::Int(9), Value::Int(8)])).unwrap();
    x.at(t, k("x:l.0")).move_range(0..1, 3).unwrap();
    x.at(t, k("x:m.0")).edit(&Value::Map(Default::default()), &Value::Map([(Value::Str("c".into()), Value::Bool(true))].into_iter().collect())).unwrap();
    x.at(t, k("x:gone.0")).remove().unwrap();
    // two edits of a counter both count, where whoever writes it knows it is one
    x.at(t, k("x:c.0")).edit(&Value::Int(0), &Value::Int(2)).unwrap();
    x.at(t, k("x:o.0")).purge_by(osis::PurgeBy::Admin).set(&Value::Str("p".into())).unwrap();
    x.commit().unwrap();
}

// notes/client-port.md, Wire: a write's ops cross the port as they were recorded, with what of the writer's schema they
// need: the same ops through a thin client and on the node
// itself read alike, on the node and through the client.
#[test]
fn every_op_reads_alike_through_a_thin_client_notes_client_port() {
    let w = world(Some(Role::Admin));
    let (here, n_here, n_there) = w.a.commit_with(|x| {
        Ok((x.create_held()?, x.create_held()?, x.create_held()?))
    })
    .unwrap();
    w.a.set_role(n_there, w.client, crate::common::full(Role::Admin), Default::default()).unwrap();
    let cl = connect(&w.net, &w.c, &w.addr, &w.secret).unwrap();
    every_op(&w.a, here, n_here);
    every_op(&cl, w.t, n_there);
    for a in ["x:m.0", "x:o.0", "x:l.0", "x:s.0", "x:gone.0", "x:c.0"] {
        let k = crate::common::untyped(a);
        let local = w.a.at(here, k.clone()).get().unwrap();
        assert_eq!(w.a.at(w.t, k.clone()).get().unwrap(), local, "{a}");
        assert_eq!(cl.at(w.t, k).get().unwrap(), local, "{a} through the client");
    }
    assert_eq!(w.a.at(n_there, v()).get().unwrap(), w.a.at(n_here, v()).get().unwrap());
    assert_eq!(cl.at(w.t, typed(OPS, "x:c.0")).get().unwrap(), Some(Value::Int(3)));
}

// spec/sync-transport.md §6 (Write nonces), notes/client-port.md Writes: a node keeps the last
// `WRITE_NONCES` (64) outcomes of a session, and per identity as many sessions as its
// connection cap (the node's: `max_clients`, 64), least recently used going; a resend of
// what it forgot is code 12, never run again.
#[test]
fn write_outcomes_are_bounded() {
    let w = world(None);
    let (a, t, me) = (&w.a, w.t, w.a.actor());
    let mut msgs = vec![auth_as(None, 1)];
    msgs.extend((1..=65).map(|n| write_call(n, me, t, n as i64)));
    msgs.push(write_call(2 | RESENT, me, t, 0));
    msgs.push(write_call(1 | RESENT, me, t, 0));
    let r = osis::internals::port_answers(a, 1, true, msgs);
    assert!(matches!(outcome(&r[66]), Outcome::Ok { .. }), "the 64th last is kept");
    assert!(unknown(&r[67]), "the 65th last is not");
    // 64 more sessions: the first, least recently used, goes
    for s in 2..=65u8 {
        let r = osis::internals::port_answers(a, u64::from(s), true, vec![auth_as(None, s), write_call(1, me, t, 100 + i64::from(s))]);
        assert!(matches!(outcome(&r[1]), Outcome::Ok { .. }));
    }
    let r = osis::internals::port_answers(a, 100, true, vec![auth_as(None, 1), write_call(65 | RESENT, me, t, 0), write_call(1 | RESENT, me, t, 0)]);
    assert!(unknown(&r[1]), "session 1 forgotten");
    let r = osis::internals::port_answers(a, 101, true, vec![auth_as(None, 65), write_call(1 | RESENT, me, t, 0)]);
    assert!(matches!(outcome(&r[1]), Outcome::Ok { .. }), "session 65 kept");
    assert_eq!(a.at(t, v()).get().unwrap(), Some(Value::Int(165)), "no resend ran");
}

// ---- sharing, stamps, status and their watches through a connection ----

// notes/client-port.md §3 (A revert), spec/sync-transport.md §6 (Write nonces): a
// revert through a thin client is its actor's, a write like any; one that cannot be made is refused as at the node.
#[test]
fn a_revert_through_a_thin_client() {
    let w = world(Some(Role::Write));
    let cl = connect(&w.net, &w.c, &w.addr, &w.secret).unwrap();
    crate::common::keep_day(&w.a, w.t, &["x:v.0"]);
    // what an undo restores was written under history
    for n in [4, 5] {
        w.a.commit_with(|x| x.at(w.t, v()).set(&Value::Int(n))).unwrap();
    }
    let mut x = cl.write();
    x.at(w.t, v()).set(&Value::Int(6)).unwrap();
    let made = x.commit().unwrap().unwrap();
    let undone = crate::common::revert(&cl, made).unwrap();
    assert_eq!(cl.at(w.t, v()).get().unwrap(), Some(Value::Int(5)));
    let c = crate::common::commit(&w.a, undone).unwrap();
    assert_eq!((c.author, c.reverts), (w.client, Some(made)));
    assert_eq!(crate::common::commit(&cl, undone).map(|c| c.reverts), Some(c.reverts));
    crate::common::revert(&cl, undone).unwrap();
    assert_eq!(w.a.at(w.t, v()).get().unwrap(), Some(Value::Int(6)));
    w.a.commit_with(|x| x.at(w.t, v()).set(&Value::Int(7))).unwrap();
    assert_eq!(cl.write().revert(made), Err(osis::Error::NotUndoable), "overwritten since");
}

/// The Notifies this thread's thin clients heard since the last `costs::take`.
fn notifies() -> u64 {
    osis::internals::costs::take().into_iter().find(|(k, ..)| *k == "port: notify").map_or(0, |(.., n)| n)
}

// notes/client-port.md §1 (Watches), spec/sync-transport.md §6 (A client's roles): a watch through a thin client, whatever it
// reads, hears each change of that; one of a thing the client's actor may not read hears what one of a never-known thing
// hears: nothing on the wire when the thing changes.
#[test]
fn a_hidden_thing_notifies_nothing() {
    let w = world(None);
    let mut x = w.a.write();
    let seen = x.create_held().unwrap();
    x.at(seen, v()).set(&Value::Int(1)).unwrap();
    x.commit().unwrap();
    w.a.set_role(seen, w.client, crate::common::full(Role::Read), Default::default()).unwrap();
    let cl = connect(&w.net, &w.c, &w.addr, &w.secret).unwrap();
    let never = Tid::from_bytes([9; 24]);
    let all = |t: Tid| crate::common::follow(&cl, move |r| (r.at(t, v()).get(), r.aspects(t).map(|a| a.len()), r.at(t, osis::core::GRANTS).get()));
    let ((_a, hidden), (_b, unknown), (_c, read)) = (all(w.t), all(never), all(seen));
    cl.settle().unwrap();
    for rx in [&hidden, &unknown] {
        assert_eq!(rx.try_recv().unwrap(), (Ok(None), Ok(0), Ok(None)));
    }
    assert!(read.try_recv().is_ok());
    osis::internals::costs::take();
    for n in 6..9 {
        crate::common::commit_with(&w.a, |x| {
            x.at(w.t, v()).set(&Value::Int(n))?;
            x.at(seen, v()).set(&Value::Int(n))
        });
        cl.settle().unwrap();
        assert_eq!(read.try_recv().unwrap().0, Ok(Some(Value::Int(n))));
    }
    let other = crate::common::client(&w.a, w.a.node_root(), None).unwrap().0;
    w.a.set_role(w.t, other, crate::common::full(Role::Read), Default::default()).unwrap();
    w.a.set_role(seen, other, crate::common::full(Role::Read), Default::default()).unwrap();
    cl.settle().unwrap();
    assert_eq!(read.try_recv().unwrap().2, Ok(Some(w.a.grants(seen).unwrap())));
    assert!(hidden.try_recv().is_err() && unknown.try_recv().is_err());
    assert_eq!(notifies(), 4, "one per change of the thing it reads, none of the hidden one");
}

// notes/client-port.md §1 (Watches): through a client too, all that one reading reads is of one moment, whatever is written at
// the node between two of its reads; what the node told once is read again with no request.
#[test]
fn a_reading_through_a_thin_client_is_of_one_moment() {
    use osis::internals::Internals as _;
    let w = world(Some(Role::Write));
    let cl = connect(&w.net, &w.c, &w.addr, &w.secret).unwrap();
    let u = untyped("x:u.0");
    let both = |n: i64| crate::common::commit_with(&w.a, |x| {
        x.at(w.t, v()).set(&Value::Int(n))?;
        x.at(w.t, untyped("x:u.0")).set(&Value::Int(n))
    });
    both(1);
    let wa = cl.watch(|_| ());
    let runs = std::cell::Cell::new(0);
    let read = |between: bool| wa.read(|r| {
        let a = r.at(w.t, v()).get().unwrap();
        runs.set(runs.get() + 1);
        if between && runs.get() == 1 {
            both(2);
        }
        (a, r.at(w.t, u.clone()).get().unwrap())
    });
    let two = || Some(Value::Int(2));
    assert_eq!((read(true), runs.get()), ((two(), two()), 2), "run again at a later moment");
    let before = {
        w.net.set_online(0, false);
        assert_eq!(read(false), (two(), two()), "nothing asked");
        w.net.set_online(0, true);
        w.a.watches()
    };
    w.net.run();
    let _ = cl.at(w.t, v()).get();
    w.net.run();
    assert_eq!(read(false), (two(), two()));
    wa.read(|r| r.at(w.t, v()).get().unwrap());
    w.net.run();
    both(3);
    cl.settle().unwrap();
    assert_eq!(w.a.watches(), before - 1, "the node reads what the client does");
}

// ---- the API's rows that are one call each (notes/client-port.md §2) ----

/// A node on a store directory, at `net`'s `peer://` address and on its own socket, and a client
/// of it over the socket (the node itself, as the CLI beside `osis serve`).
fn daemon(net: &ManualNet, c: &Arc<ManualClock>, seed: u64, name: &str) -> (Dir, Osis, Osis) {
    let dir = Dir::new(name);
    let mut o = osis::internals::Opening::dir(dir.0.clone());
    o.knobs.seed = Some(seed);
    o.knobs.clock = Some(c.clone());
    o.knobs.net = Some(net.clone());
    let a = osis::internals::create(o).unwrap();
    let sock = osis::internals::socket_url(&dir.0).unwrap();
    a.listen(&["peer://127.0.0.1:1", &sock]).unwrap();
    let cl = ready(osis::internals::connect(&Login::Store(dir.0.clone()), app(net, c))).unwrap();
    (dir, a, cl)
}

fn log() -> osis::Signal<Value> {
    signal("x:log~0")
}

fn text(x: &str) -> Value {
    Value::Str(x.into())
}

/// A thing keeping its signal's fires and `x:v.0`'s writes for good: `x:v.0` set twice, the
/// signal fired twice and its first fire replaced; the first fire's id.
fn history(db: &Osis) -> (Tid, osis::CommitId) {
    let keep = crate::common::setting(&[("x:log~0", osis::core::History::Forever), ("x:v.0", osis::core::History::Forever)]);
    let t = db
        .commit_with(|w| {
            let t = w.create_held()?;
            w.at(t, osis::core::RETENTION).set(&keep)?;
            w.at(t, v()).set(&Value::Int(1))?;
            Ok(t)
        })
        .unwrap();
    crate::common::commit_with(db, |w| w.at(t, v()).set(&Value::Int(2)));
    let o = crate::common::commit_with(db, |w| w.at(t, log()).fire(&text("one")));
    crate::common::commit_with(db, |w| w.at(t, log()).fire(&text("other")));
    crate::common::commit_with(db, |w| w.at(t, log()).replace(o, &text("two")).map(drop));
    (t, o)
}

// notes/client-port.md §2: a page through a connection is cut to what one Reply carries,
// saying `more`; read on from its last commit, the pages together are the node's.
#[test]
fn a_listing_page_fits_a_reply_notes_client_port() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let (_dir, a, cl) = daemon(&net, &c, 1, "port-page");
    let (t, _) = history(&a);
    // past one Reply's bound (`REPLY_BUDGET`) in all, and the bodies a node reads for one page
    // (up to that bound, then one more) too
    let big = "x".repeat(3 << 20);
    for i in 0..4 {
        crate::common::commit_with(&a, |w| w.at(t, v()).set(&text(&format!("{i}{big}"))));
    }
    let all = |db: &Osis| {
        let (mut got, mut from, mut pages) = (Vec::new(), osis::Start::Newest, 0);
        loop {
            let p = db.history(&crate::common::one(t, &v()), from, usize::MAX).unwrap();
            pages += 1;
            got.extend(p.items.iter().map(|c| c.id));
            match p.items.last() {
                Some(l) if p.more => from = osis::Start::Before(l.place),
                _ => return (got, pages),
            }
        }
    };
    let (here, one) = all(&a);
    let (there, several) = all(&cl);
    assert_eq!(there, here);
    assert_eq!(one, 1);
    assert!(several > 1, "{several} pages");
}

/// What a hearing heard since the last call, as (id, the part's body on `t`'s `k`).
fn events(db: &Osis, rx: &Receiver<osis::Commit>, t: Tid, k: &str) -> Vec<(osis::CommitId, osis::Body<Value>)> {
    db.settle().unwrap();
    rx.try_iter().map(|c| (c.id, crate::common::part(&c, t, &ak(k)).body)).collect()
}

// notes/client-port.md §2 (Commits): `on_fire` through a socket client hears each
// fire made at the node, as the node's own does; one dropped hears no more.
#[test]
fn fires_through_a_socket_notes_client_port() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let (_dir, a, cl) = daemon(&net, &c, 1, "port-listen");
    let (t, _) = history(&a);
    let ((txf, fires), (txh, here)) = (channel(), channel());
    let f = cl.on_fire(t, log(), move |c| txf.send(c.unwrap()).unwrap());
    let _h = a.on_fire(t, log(), move |c| txh.send(c.unwrap()).unwrap());
    // (another's fires are heard once the node was asked)
    cl.settle().unwrap();
    let fired = crate::common::commit_with(&a, |w| w.at(t, log()).fire(&text("new")));
    crate::common::commit_with(&cl, |w| w.at(t, v()).set(&Value::Int(3)));
    let heard = events(&cl, &fires, t, "x:log~0");
    assert_eq!(heard, vec![(fired, osis::Body::Value(Some(text("new"))))]);
    assert_eq!(heard, events(&a, &here, t, "x:log~0"));
    drop(f);
    crate::common::commit_with(&a, |w| w.at(t, log()).fire(&text("later")));
    assert_eq!(events(&cl, &fires, t, "x:log~0"), vec![]);
}

// notes/client-port.md §2 (The row that waits): dropping a wait's future ends it at the node, as
// dropping it locally does.
#[test]
fn a_dropped_wait_ends_at_the_node_notes_client_port() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let (_dir, a, cl) = daemon(&net, &c, 1, "port-drop-wait");
    // a link whose node is away: its redeem runs on
    let (b, _) = node(&net, 2, &c);
    let t = b.commit_with(|w| w.create_held()).unwrap();
    let link = b.make_link(t, Role::Read, b.node_root(), Default::default()).unwrap();
    net.set_online(2, false);
    {
        let mut f = std::pin::pin!(cl.redeem(&link, cl.node_root()));
        assert!(f.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending(), "nobody answers");
        assert_eq!(osis::internals::port_waits(&a), 1);
    }
    net.run();
    assert_eq!(osis::internals::port_waits(&a), 0);
}

// notes/client-port.md §2, notes/notifications.md (Who reads them): a main session listening
// on the node root's notifications through a socket hears the node's (here: a callback of the
// node's that panicked), by the commit listener filter like any fire.
#[test]
fn notifications_through_a_socket_notes_client_port() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let (_dir, a, cl) = daemon(&net, &c, 1, "port-diag");
    let (tx, rx) = channel();
    let node = cl.node_root();
    let _d = cl.on_fire(node, osis::core::NOTIFICATION, move |c| tx.send(c).unwrap());
    cl.settle().unwrap();
    let t = a.commit_with(|w| w.create_held()).unwrap();
    let _p = a.watch(move |w| assert!(w.read(|r| r.at(t, v()).get()) != Ok(Some(Value::Int(9))), "a call that panics"));
    crate::common::commit_with(&a, |w| w.at(t, v()).set(&Value::Int(9)));
    a.settle().unwrap();
    cl.settle().unwrap();
    let got: Vec<_> = rx.try_iter().filter_map(|c| match c.unwrap().at(node, osis::core::NOTIFICATION)?.body {
        osis::Body::Value(n) => n?.kind,
        _ => None,
    }).collect();
    assert!(got.contains(&osis::core::NotificationKind::Callback), "{got:?}");
}

// spec/sync-set.md §1 (Node root): a main session acts as its node, so it holds and lets go of
// things by its node root.
#[test]
fn a_main_session_holds_by_its_node_root() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let (_dir, a, cl) = daemon(&net, &c, 1, "port-root");
    let root = cl.node_root();
    assert_eq!(root, a.node_root(), "the node's thing");
    let t = a.commit_with(|w| w.create_held()).unwrap();
    for hold in [true, false] {
        let mut w = cl.write();
        if hold { w.at(root, osis::core::HOLDS).add(&osis::Strong(t)).unwrap() } else { w.at(root, osis::core::HOLDS).path::<osis::Strong>(osis::Path::root().elem(&osis::Strong(t))).remove().unwrap() }
        w.commit().unwrap();
        assert_eq!(a.holds(root, t).unwrap(), hold, "held {hold}");
    }
}

// notes/client-port.md §0 (a main session is the node), spec/wire.md §11.2: through its socket
// a main session makes every call that does not need its own process to be the node, each
// answered as the node answers it in process: backlinks, holds, links, forks and how things sync, and a watch of them, sharing,
// keys, clients, the node's addresses.
#[test]
fn a_main_session_makes_the_nodes_calls() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let (_dir, a, cl) = daemon(&net, &c, 1, "port-main");
    let (t, u) = a.commit_with(|w| Ok((w.create_held()?, w.create_held()?))).unwrap();
    let (_b, pages) = crate::common::follow(&cl, move |r| (r.backlinks(t, None, None, usize::MAX).unwrap(), r.links().unwrap(), r.forks().unwrap(), r.status(t).unwrap()));
    cl.settle().unwrap();
    assert_eq!(pages.try_recv().unwrap(), (a.backlinks(t, None, None, usize::MAX).unwrap(), a.links().unwrap(), a.forks().unwrap(), a.status(t).unwrap()), "as they read now");
    a.commit_with(|w| w.at(u, osis::core::HOLDS).add(&osis::Strong(t))).unwrap();
    cl.settle().unwrap();
    let page = a.backlinks(t, None, None, usize::MAX).unwrap();
    assert!(page.items.iter().any(|b| b.thing == u), "{page:?}");
    assert_eq!(cl.backlinks(t, None, None, usize::MAX).unwrap(), page);
    assert_eq!(pages.try_recv().unwrap().0, page, "and on a change");
    assert!(cl.holds(u, t).unwrap());
    assert!(!cl.status(cl.node_root()).unwrap().connected, "a client is no node");
    // an actor known here: a client's
    let (x, secret) = crate::common::client(&cl, cl.node_root(), None).unwrap();
    let clients = |d: &Osis| d.at(d.node_root(), osis::core::CLIENTS).get().unwrap().unwrap();
    assert_eq!((clients(&cl), clients(&a)[&x].secret_hash), (clients(&a), secret.hash()));
    cl.set_role(t, x, crate::common::full(Role::Read), Default::default()).unwrap();
    assert_eq!(a.grants(t).unwrap()[&x].role, Role::Read);
    cl.set_role(t, x, None, osis::RoleOpts::default()).unwrap();
    assert!(!a.grants(t).unwrap().contains_key(&x));
    cl.make_link(t, Role::Read, a.node_root(), Default::default()).unwrap();
    let links = cl.links().unwrap();
    assert_eq!((links.len(), &links), (1, &a.links().unwrap()));
    cl.set_role(t, links[0].actor().unwrap(), None, Default::default()).unwrap();
    assert!(a.links().unwrap().is_empty());
    assert_eq!(cl.forks().unwrap(), a.forks().unwrap());
    cl.commit_with(|w| w.at(cl.node_root(), osis::core::DIAL_ON).set(&[osis::Weak(t)].into())).unwrap();
    cl.destroy(client_thing(&a, x)).unwrap();
    // the socket keeps no key: the session goes on with the node's new one
    let key = a.locator(t).unwrap();
    cl.rotate_peer_address().unwrap();
    assert_ne!(a.locator(t).unwrap(), key);
    assert_eq!(cl.locator(t).unwrap(), a.locator(t).unwrap());
}

// spec/sync-transport.md §6 (A client's roles), notes/client-port.md §3: a client's actor's backlinks
// list only sources it may read, whoever may read the target.
#[test]
fn a_clients_backlinks_list_what_it_reads() {
    let w = world(Some(Role::Read));
    let (seen, hidden) = w.a.commit_with(|x| Ok((x.create_held()?, x.create_held()?))).unwrap();
    w.a.commit_with(|x| {
        x.at(seen, osis::core::HOLDS).add(&osis::Strong(w.t))?;
        x.at(hidden, osis::core::HOLDS).add(&osis::Strong(w.t))
    })
    .unwrap();
    w.a.set_role(seen, w.client, crate::common::full(Role::Read), Default::default()).unwrap();
    let cl = connect(&w.net, &w.c, &w.addr, &w.secret).unwrap();
    let all: Vec<Tid> = w.a.backlinks(w.t, None, None, usize::MAX).unwrap().items.iter().map(|b| b.thing).collect();
    assert!(all.contains(&seen) && all.contains(&hidden), "the node reads both");
    // at most as many as asked for, each page after the last
    let mut one_by_one: Vec<osis::Backlink> = Vec::new();
    for i in 1..=all.len() {
        let p = w.a.backlinks(w.t, None, one_by_one.last(), 1).unwrap();
        assert_eq!((p.items.len(), p.more), (1, i < all.len()));
        one_by_one.extend(p.items);
    }
    assert_eq!(one_by_one.iter().map(|b| b.thing).collect::<Vec<_>>(), all);
    let got: Vec<Tid> = cl.backlinks(w.t, None, None, usize::MAX).unwrap().items.iter().map(|b| b.thing).collect();
    assert_eq!(got, [seen]);
    assert!(cl.holds(seen, w.t).unwrap());
    assert!(!cl.holds(hidden, w.t).unwrap(), "a hidden thing holds nothing");
}
