#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! Watches, subscriptions, the dispatcher, diagnostics, two nodes (notes/api.md Watching,
//! Diagnostics, Footguns closed).
//! spec: none (API surface, notes/api.md).

use osis::internals::Internals as _;
use crate::common;
use common::*;
use osis::{DerivedFrom, MemStore, Origin, Osis, Role, Value};
use std::sync::mpsc::channel;
use std::sync::{Arc, Condvar, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;

use crate::schemas::example;

fn thing(db: &Osis) -> osis::Tid {
    let mut w = db.write();
    let t = w.create_held().unwrap();
    w.commit().unwrap();
    t
}

// notes/api.md Watching: on_change calls once with the value at registration through the
// dispatcher, then on every committed change (local changes included, after durability).
#[test]
fn on_change_initial_then_local() {
    let db = db(0);
    let k = ak("t:x.0");
    let t = thing(&db);
    db.commit_set(t, osis::DynamicAspectKey::untyped(k.clone()), &Value::Int(1)).unwrap();
    let (tx, rx) = channel();
    let _s = db.at(t, osis::DynamicAspectKey::untyped(k.clone())).on_change(move |_, c| tx.send(c).unwrap()).unwrap();
    // a write racing the initial call: initial still shows the value at registration
    db.commit_set(t, osis::DynamicAspectKey::untyped(k.clone()), &Value::Int(2)).unwrap();
    let c = recv(&rx);
    assert_eq!((c.origin, c.value), (Origin::Initial, Ok(Some(Value::Int(1)))));
    let c = recv(&rx);
    assert!(matches!(c.origin, Origin::Local(i) if i.author == db.author()));
    assert_eq!(c.value, Ok(Some(Value::Int(2))));
    // the initial call runs on the dispatcher thread like every later one
    let (tx, rx) = channel();
    let _s2 = db.at(t, osis::DynamicAspectKey::untyped(k)).on_change(move |_, _| tx.send(std::thread::current().name().map(String::from)).unwrap()).unwrap();
    assert_eq!(recv(&rx).as_deref(), Some("osis-dispatch"));
}

// notes/api.md Watching: `on_change` is taken atomically with the current value and wakes on the
// next change; forwarded to an async channel it runs on a plain executor (no runtime).
#[test]
fn watch_current_and_changed() {
    let db = db(0);
    let t = thing(&db);
    let w = watched(&db, t, example::TITLE).unwrap();
    assert_eq!(w.current().unwrap(), None);
    assert!(!w.try_changed());
    db.commit_set(t, example::TITLE, &"a".to_string()).unwrap();
    assert!(w.changed_timeout(Duration::from_secs(20)));
    assert_eq!(w.current().unwrap().as_deref(), Some("a"));
    // from async code: on_change forwarded to an async channel
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let _a = db.at(t, example::TITLE).on_change(move |_, c| tx.send(c.value.unwrap()).unwrap()).unwrap();
    assert_eq!(block_on(rx.recv()), Some(Some("a".to_string())), "the current value first");
    let db2 = db.clone();
    let h = std::thread::spawn(move || {
        db2.commit_set(t, example::TITLE, &"b".to_string()).unwrap();
    });
    assert_eq!(block_on(rx.recv()), Some(Some("b".to_string())));
    h.join().unwrap();
    assert!(w.changed_timeout(Duration::from_secs(20)));
    db.settle();
    assert_eq!(w.current().unwrap().as_deref(), Some("b"));
    // writing the same value changes nothing: no wake
    db.commit_set(t, example::TITLE, &"b".to_string()).unwrap();
    db.settle();
    assert!(!w.try_changed());
}

struct Park(Mutex<bool>, Condvar);
impl Wake for Park {
    fn wake(self: Arc<Self>) {
        *self.0.lock().unwrap() = true;
        self.1.notify_all();
    }
}

/// A minimal executor: polls, parks on a condvar until woken.
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let p = Arc::new(Park(Mutex::new(false), Condvar::new()));
    let waker = Waker::from(p.clone());
    let mut cx = Context::from_waker(&waker);
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        let mut g = p.0.lock().unwrap();
        while !*g {
            g = p.1.wait(g).unwrap();
        }
        *g = false;
    }
}

// notes/api.md Watching: dropping a Subscription unsubscribes; detach keeps it.
#[test]
fn subscription_raii_and_detach() {
    let db = db(0);
    let k = ak("t:x.0");
    let t = thing(&db);
    let (tx, rx) = channel();
    let tx2 = tx.clone();
    let s = db.at(t, osis::DynamicAspectKey::untyped(k.clone())).on_change(move |_, c| tx.send(("dropped", c.value)).unwrap()).unwrap();
    db.at(t, osis::DynamicAspectKey::untyped(k.clone())).on_change(move |_, c| tx2.send(("kept", c.value)).unwrap()).unwrap().detach();
    db.settle();
    let first: Vec<_> = rx.try_iter().map(|x| x.0).collect();
    assert_eq!(first.len(), 2, "{first:?}");
    drop(s);
    db.commit_set(t, osis::DynamicAspectKey::untyped(k.clone()), &Value::Int(1)).unwrap();
    db.settle();
    let after: Vec<_> = rx.try_iter().collect();
    assert_eq!(after, vec![("kept", Ok(Some(Value::Int(1))))]);
}

// notes/api.md Watching, Footguns closed: any API call works inside a callback (no callback
// under a lock); settle inside a callback returns at once.
#[test]
fn api_usable_from_callback() {
    let db = db(0);
    let (a, b) = (ak("t:a.0"), ak("t:b.0"));
    let t = thing(&db);
    let (tx, rx) = channel();
    let b2 = b.clone();
    let _s = db
        .at(t, osis::DynamicAspectKey::untyped(a.clone()))
        .on_change(move |db2, c| {
            if let Ok(Some(Value::Int(n))) = c.value {
                db2.commit_set(t, osis::DynamicAspectKey::untyped(b2.clone()), &Value::Int(n * 10)).unwrap();
                db2.settle();
                tx.send(db2.at(t, osis::DynamicAspectKey::untyped(b2.clone())).get().unwrap()).unwrap();
            }
        })
        .unwrap();
    db.commit_set(t, osis::DynamicAspectKey::untyped(a.clone()), &Value::Int(4)).unwrap();
    assert_eq!(recv(&rx), Some(Value::Int(40)));
}

// notes/api.md Watching: watch_thing reports every aspect, first once per present aspect.
#[test]
fn watch_thing_all_aspects() {
    let db = db(0);
    let t = thing(&db);
    db.commit_set(t, untyped("t:a.0"), &Value::Int(1)).unwrap();
    let (tx, rx) = channel();
    let _s = db.on_thing_change(t, move |_, c| tx.send((c.ak.as_str().to_string(), c.origin == Origin::Initial, c.value)).unwrap()).unwrap();
    db.commit_set(t, untyped("t:b.0"), &Value::Int(2)).unwrap();
    db.settle();
    let all: Vec<_> = rx.try_iter().collect();
    let initial: std::collections::BTreeSet<&str> = all.iter().filter(|r| r.1).map(|r| r.0.as_str()).collect();
    let present = db.aspects(t).unwrap();
    assert_eq!(initial, present.iter().map(|a| a.as_str()).filter(|a| *a != "t:b.0").collect());
    assert!(initial.contains(&"t:a.0"));
    assert_eq!(all.iter().filter(|r| !r.1).cloned().collect::<Vec<_>>(), vec![("t:b.0".to_string(), false, Ok(Some(Value::Int(2))))]);
}

// spec/commits.md §6, notes/api.md Watching: an expiry changes a value without a commit;
// watches see it as Origin::Derived.
#[test]
fn derived_change_on_expiry() {
    let c = clock();
    let db = osis::internals::create(cfg(0, MemStore::new(), &c)).unwrap();
    let k = ak("t:x.0");
    let t = thing(&db);
    db.commit_set(t, untyped("t:kept.0"), &Value::Int(0)).unwrap();
    let mut w = db.write();
    w.expires(osis::Expiry::In(Duration::from_secs(5)));
    w.at(t, osis::DynamicAspectKey::untyped(k.clone())).set(&Value::Int(1)).unwrap();
    w.commit().unwrap();
    let (tx, rx) = channel();
    let _s = db.at(t, osis::DynamicAspectKey::untyped(k)).on_change(move |_, c| tx.send(c).unwrap()).unwrap();
    recv(&rx);
    c.advance(6_000);
    db.engine(|e| e.tick()).unwrap();
    let ch = recv(&rx);
    assert_eq!((ch.origin, ch.value), (Origin::Derived(DerivedFrom::Expired), Ok(None)));
}

// notes/api.md Diagnostics: bad input from a peer is a diagnostic, never an error the app
// must handle beyond the ingest call.
#[test]
fn diagnostics_reach_subscribers() {
    let db = db(0);
    let (tx, rx) = channel();
    let _s = db.on_diagnostic(move |_, d| tx.send(d).unwrap()).unwrap();
    let _ = db.engine(|e| e.ingest(&[0xff, 0x00, 0x01], Vec::new()));
    let d = recv(&rx);
    assert!(matches!(&d, osis::Diagnostic::Handled { detail, .. } if detail.starts_with("BadInput")), "{d:?}");
}

// notes/api.md Watching, Fixed directions: watches fire on remote writes: a commit made on
// node A and delivered to node B (engine-level delivery, as LocalPeer does) fires B's watch
// with Origin::Remote naming A.
#[test]
fn two_nodes_remote_watch() {
    let a = db(1);
    let b = db(2);
    let k = ak("t:x.0");
    let t = thing(&a);
    // b reads t
    deliver(&b, &a);
    crate::common::grant_shown(&a, t, b.author(), Role::Read, Default::default()).unwrap();
    { let mut w = b.write(); w.hold(b.node_root().unwrap(), t).unwrap(); w.commit().unwrap(); }
    crate::common::told(&a, &b, t);
    deliver(&a, &b);
    let (tx, rx) = channel();
    let _s = b.at(t, osis::DynamicAspectKey::untyped(k.clone())).on_change(move |_, c| tx.send(c).unwrap()).unwrap();
    let w = watched(&b, t, osis::DynamicAspectKey::untyped(k.clone())).unwrap();
    assert_eq!(recv(&rx).origin, Origin::Initial);
    let done = commit_with(&a, |w| w.at(t, osis::DynamicAspectKey::untyped(k.clone())).set(&Value::Int(9)));
    deliver(&a, &b);
    let c = recv(&rx);
    assert!(matches!(c.origin, Origin::Remote(i) if i.author == a.author() && i.id == done.stamp.id));
    assert_eq!(c.value, Ok(Some(Value::Int(9))));
    assert!(w.changed_timeout(Duration::from_secs(20)));
    assert_eq!(w.current().unwrap(), Some(Value::Int(9)));
}

// spec/permissions.md §2 (until), notes/api.md Watching: a grant's `until` passing changes the
// roster with no commit (a reader cannot finalize it); a watcher there hears it then (the node
// wakes at the `until`), and a watched roster no `until` ends meanwhile is neither called nor
// read again, nor one no longer watched.
#[test]
fn an_until_passing_tells_a_roster_watcher_spec_permissions_2() {
    let c = clock();
    let net = osis::internals::ManualNet::new(c.clone());
    let mut o = cfg(3, MemStore::new(), &c);
    o.app.internals.net = Some(net.clone());
    let carol = osis::internals::create(o).unwrap();
    let (alice, bob) = (osis::internals::create(cfg(1, MemStore::new(), &c)).unwrap(), osis::internals::create(cfg(2, MemStore::new(), &c)).unwrap());
    deliver(&bob, &alice);
    deliver(&carol, &alice);
    let (g, h, k) = (thing(&alice), thing(&alice), thing(&alice));
    let until = |ms| osis::GrantOpts { until: Some(osis::Time(T0 + ms)), ..Default::default() };
    crate::common::grant_shown(&alice, g, bob.author(), osis::Role::Read, until(60_000)).unwrap();
    crate::common::grant_shown(&alice, k, bob.author(), osis::Role::Read, until(120_000)).unwrap();
    for t in [g, h, k] {
        crate::common::grant_shown(&alice, t, carol.author(), osis::Role::Read, osis::GrantOpts::default()).unwrap();
    }
    crate::common::grant_shown(&alice, h, bob.author(), osis::Role::Read, osis::GrantOpts::default()).unwrap();
    deliver(&alice, &carol);
    for t in [g, h, k] {
        { let mut w = carol.write(); w.hold(carol.node_root().unwrap(), t).unwrap(); w.commit().unwrap(); }
        crate::common::told(&alice, &carol, t);
    }
    deliver(&alice, &carol);
    let (tx, rx) = channel();
    let mut subs: Vec<_> = [g, h, k]
        .into_iter()
        .map(|t| {
            let tx = tx.clone();
            carol.on_grants_change(t, move |_, r| tx.send((t, r.unwrap())).unwrap()).unwrap()
        })
        .collect();
    carol.settle();
    let first: Vec<_> = rx.try_iter().collect();
    assert_eq!(first.len(), 3, "{first:?}");
    assert!(first.iter().all(|(_, r)| r.contains_key(&bob.author())));
    osis::internals::costs::take();
    net.advance(30_000);
    carol.settle();
    assert_eq!(rx.try_iter().count(), 0, "nothing ended yet");
    let read = |cs: &[(&str, Duration, u64)]| cs.iter().find(|x| x.0 == "watch: follows").map_or(0, |x| x.2);
    assert_eq!(read(&osis::internals::costs::take()), 0, "no watched roster read again");
    net.advance(60_000);
    carol.settle();
    let told: Vec<_> = rx.try_iter().collect();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].0, g);
    assert!(!told[0].1.contains_key(&bob.author()));
    assert_eq!(read(&osis::internals::costs::take()), 1, "the one roster the until ended");
    drop(subs.pop());
    net.advance(60_000);
    carol.settle();
    assert_eq!((rx.try_iter().count(), read(&osis::internals::costs::take())), (0, 0), "unwatched");
    drop(subs);
}

/// Blocks the dispatcher inside a call on `t`'s `k` until the returned sender fires; the count
/// is of the calls that returned.
fn block_dispatcher(db: &Osis, t: osis::Tid, k: &osis::Ak) -> (osis::Subscription, std::sync::mpsc::Sender<()>, Arc<Mutex<usize>>) {
    let (go_tx, go_rx) = channel::<()>();
    let (in_tx, in_rx) = channel();
    let go_rx = Mutex::new(go_rx);
    let done = Arc::new(Mutex::new(0));
    let d2 = done.clone();
    let s = db
        .at(t, osis::DynamicAspectKey::untyped(k.clone()))
        .on_change(move |_, c| {
            if c.origin != Origin::Initial {
                in_tx.send(()).unwrap();
                go_rx.lock().unwrap().recv().unwrap();
                *d2.lock().unwrap() += 1;
            }
        })
        .unwrap();
    db.settle();
    db.commit_set(t, osis::DynamicAspectKey::untyped(k.clone()), &Value::Int(1)).unwrap();
    recv(&in_rx);
    (s, go_tx, done)
}

// notes/api.md Watching: a call that folds several queued commits in carries the newest
// one's source, and the later events are not delivered again.
#[test]
fn coalesced_call_carries_newest_source() {
    let db = db(0);
    let k = ak("t:x.0");
    let t = thing(&db);
    let (tx, rx) = channel();
    let _s = db.at(t, osis::DynamicAspectKey::untyped(k.clone())).on_change(move |_, c| tx.send(c).unwrap()).unwrap();
    db.settle();
    assert_eq!(recv(&rx).origin, Origin::Initial);
    let (_gate, go, _) = block_dispatcher(&db, thing(&db), &ak("t:gate.0"));
    db.commit_set(t, osis::DynamicAspectKey::untyped(k.clone()), &Value::Int(1)).unwrap();
    let last = commit_with(&db, |w| w.at(t, osis::DynamicAspectKey::untyped(k.clone())).set(&Value::Int(2)));
    go.send(()).unwrap();
    db.settle();
    let calls: Vec<_> = rx.try_iter().collect();
    assert_eq!(calls.len(), 1);
    assert!(matches!(calls[0].origin, Origin::Local(i) if i.id == last.stamp.id));
    assert_eq!(calls[0].value, Ok(Some(Value::Int(2))));
}

// notes/api.md Watching: an error (TooLarge) is delivered for every change, never coalesced
// away as "unchanged".
#[test]
fn errors_not_coalesced() {
    let c = clock();
    let mut cf = cfg(0, MemStore::new(), &c);
    cf.app.read_limit = 1000;
    let db = osis::internals::create(cf).unwrap();
    let k = ak("t:big.0");
    let t = thing(&db);
    let (tx, rx) = channel();
    let _s = db.at(t, osis::DynamicAspectKey::untyped(k.clone())).on_change(move |_, c| tx.send(c.value).unwrap()).unwrap();
    let w = watched(&db, t, osis::DynamicAspectKey::untyped(k.clone())).unwrap();
    for i in 0..2u8 {
        db.commit_set(t, osis::DynamicAspectKey::untyped(k.clone()), &Value::Bytes(vec![i; 2000])).unwrap();
        db.settle();
    }
    let errs: Vec<_> = rx.try_iter().filter(|v| matches!(v, Err(osis::Error::TooLarge { limit: 1000 }))).collect();
    assert_eq!(errs.len(), 2);
    assert!(w.try_changed());
    assert!(matches!(w.current(), Err(osis::Error::TooLarge { limit: 1000 })));
}

// notes/api.md Watching: a panicking callback becomes a diagnostic; the dispatcher lives on.
#[test]
fn panicking_callback_is_a_diagnostic() {
    let db = db(0);
    let k = ak("t:x.0");
    let t = thing(&db);
    let (dtx, drx) = channel();
    let _d = db.on_diagnostic(move |_, d| dtx.send(d).unwrap()).unwrap();
    let _p = db.at(t, osis::DynamicAspectKey::untyped(k.clone())).on_change(|_, c| assert_eq!(c.origin, Origin::Initial)).unwrap();
    let (tx, rx) = channel();
    let _s = db.at(t, osis::DynamicAspectKey::untyped(k.clone())).on_change(move |_, c| tx.send(c.value).unwrap()).unwrap();
    db.commit_set(t, osis::DynamicAspectKey::untyped(k.clone()), &Value::Int(1)).unwrap();
    assert!(matches!(recv(&drx), osis::Diagnostic::Callback { .. }));
    db.settle();
    assert_eq!(rx.try_iter().last(), Some(Ok(Some(Value::Int(1)))));
}

// notes/api.md Watching: dropping a Subscription off the dispatcher waits for a call in
// flight; no call runs after drop returns.
#[test]
fn drop_waits_for_call_in_flight() {
    let db = db(0);
    let (k, t) = (ak("t:x.0"), thing(&db));
    let (s, go_tx, done) = block_dispatcher(&db, t, &k);
    let h = std::thread::spawn(move || go_tx.send(()).unwrap());
    drop(s);
    assert_eq!(*done.lock().unwrap(), 1);
    h.join().unwrap();
    db.commit_set(t, osis::DynamicAspectKey::untyped(k.clone()), &Value::Int(2)).unwrap();
    db.settle();
    assert_eq!(*done.lock().unwrap(), 1);
}

// notes/api.md Typed reads: a watch and an `on_change` of a typed key read a stored value of
// another type as absent (the untyped value stays readable).
#[test]
fn mistyped_value_watches_absent() {
    let db = db(0);
    let t = thing(&db);
    db.commit_set(t, example::TITLE, &"a".to_string()).unwrap();
    let w = watched(&db, t, example::TITLE).unwrap();
    let (tx, rx) = channel();
    let _s = db.at(t, example::TITLE).on_change(move |_, c| tx.send(c.value).unwrap()).unwrap();
    assert_eq!(recv(&rx), Ok(Some("a".to_string())));
    db.commit_set(t, untyped("note:title.0"), &Value::Int(3)).unwrap();
    assert_eq!(recv(&rx), Ok(None));
    db.settle();
    assert!(w.try_changed());
    assert_eq!(w.current(), Ok(None));
    db.commit_set(t, example::TITLE, &"b".to_string()).unwrap();
    assert_eq!(recv(&rx), Ok(Some("b".to_string())));
}

// notes/api.md Watching: with `Dispatcher::Pump` callbacks run only inside `settle`, on the
// calling thread, in order; the wake callback fires once per commit of due callbacks, outside the
// node lock; inside a callback `settle` returns at once, `close` fails, a write's callback
// runs in the same pump, and a subscription dropped there stops.
#[test]
fn pump_dispatcher_runs_callbacks_in_settle() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let wakes = Arc::new(AtomicUsize::new(0));
    let mut c = cfg(0, MemStore::new(), &clock());
    let w2 = wakes.clone();
    // the wake runs after the node lock is released: calling the node there is safe
    let weak: Arc<std::sync::OnceLock<osis::WeakOsis>> = Arc::default();
    let weak2 = weak.clone();
    c.app.dispatch = osis::Dispatcher::Pump(Arc::new(move || {
        w2.fetch_add(1, Ordering::SeqCst);
        if let Some(db) = weak2.get().and_then(|w| w.upgrade()) {
            let _ = db.has_content(db.author());
        }
    }));
    let db = osis::internals::create(c).unwrap();
    weak.set(db.downgrade()).unwrap();
    db.settle();
    let k = ak("t:x.0");
    let t = thing(&db);
    db.settle();
    let base = wakes.load(Ordering::SeqCst);
    let calls = Arc::new(Mutex::new(Vec::new()));
    let me = std::thread::current().id();
    let c2 = calls.clone();
    let k2 = k.clone();
    let _s = db
        .at(t, osis::DynamicAspectKey::untyped(k.clone()))
        .on_change(move |db, c| {
            db.settle();
            assert!(db.clone().close().is_err());
            if c.value == Ok(Some(Value::Int(1))) {
                db.commit_set(t, osis::DynamicAspectKey::untyped(k2.clone()), &Value::Int(2)).unwrap();
            }
            c2.lock().unwrap().push((std::thread::current().id(), c.value.unwrap()));
        })
        .unwrap();
    db.commit_set(t, osis::DynamicAspectKey::untyped(k.clone()), &Value::Int(1)).unwrap();
    assert!(calls.lock().unwrap().is_empty(), "nothing runs before settle");
    assert_eq!(wakes.load(Ordering::SeqCst), base + 1, "one wake for the batch");
    db.settle();
    assert_eq!(*calls.lock().unwrap(), vec![(me, None), (me, Some(Value::Int(1))), (me, Some(Value::Int(2)))], "on this thread, in order");
    db.settle();
    assert_eq!(calls.lock().unwrap().len(), 3);
    // a subscription dropped inside a callback stops
    let n = Arc::new(Mutex::new(0));
    let slot: Arc<Mutex<Option<osis::Subscription>>> = Arc::new(Mutex::new(None));
    let (n2, slot2) = (n.clone(), slot.clone());
    let s = db
        .at(t, osis::DynamicAspectKey::untyped(k.clone()))
        .on_change(move |_, _| {
            *n2.lock().unwrap() += 1;
            drop(slot2.lock().unwrap().take());
        })
        .unwrap();
    *slot.lock().unwrap() = Some(s);
    db.settle();
    db.commit_set(t, osis::DynamicAspectKey::untyped(k.clone()), &Value::Int(3)).unwrap();
    db.settle();
    assert_eq!(*n.lock().unwrap(), 1);
    // another thread's settle pumps too
    let db2 = db.clone();
    db.commit_set(t, osis::DynamicAspectKey::untyped(k.clone()), &Value::Int(4)).unwrap();
    let other = std::thread::spawn(move || {
        db2.settle();
        std::thread::current().id()
    });
    let id = other.join().unwrap();
    assert_eq!(calls.lock().unwrap().last(), Some(&(id, Some(Value::Int(4)))));
}

// spec/versioning.md §2: a commit from a newer format version waits here as parked, and the app
// hears so once (`Diagnostic::Parked`, naming the commit): an update may read it. Receiving it again
// tells nothing new.
#[test]
fn a_parked_commit_is_told_once_spec_versioning_2() {
    use osis::internals::schema::osis_base::{self as base, Value as V};
    let (a, b) = (db(1), db(2));
    let t = thing(&a);
    deliver(&a, &b);
    a.commit_set(t, untyped("t:x.0"), &Value::Int(1)).unwrap();
    let known = b.engine(|e| e.commit_ids());
    let pk = a.engine(|e| e.commit_ids().into_iter().filter(|id| !known.contains(id)).find_map(|id| e.package(&id).unwrap())).unwrap();
    // the same commit as a newer format version would write it
    let mut v = base::decode(&pk.bytes, &base::Limits::DEFAULT).unwrap();
    if let V::List(items) = &mut v
        && let Some(V::List(h)) = items.first_mut()
    {
        h[0] = V::Int(2);
    }
    let bytes = base::encode(&v);
    let (tx, diags) = channel();
    let _d = b.on_diagnostic(move |_, d| {
        if matches!(d, osis::Diagnostic::Parked { .. }) {
            tx.send(d).unwrap();
        }
    }).unwrap();
    let r = b.engine(|e| e.ingest(&bytes, pk.blobs.clone()).unwrap());
    let osis::internals::engine::Ingested::Parked(id) = r else { panic!("{r:?}") };
    assert!(matches!(recv(&diags), osis::Diagnostic::Parked { commit: Some(c), .. } if c == osis::CommitId::from(id)));
    b.engine(|e| e.ingest(&bytes, pk.blobs.clone()).unwrap());
    b.engine(|e| e.reexamine().unwrap());
    b.settle();
    assert!(diags.try_recv().is_err(), "told once");
}

// Path listeners (notes/listener-design.md, step 5): a path listener is called exactly when the
// value at its path differs after a transaction, from any cause.

fn map(kv: &[(&str, i64)]) -> Value {
    Value::Map(kv.iter().map(|(k, v)| (Value::Str((*k).into()), Value::Int(*v))).collect())
}

/// What a path listener heard: each value with its origin.
type Heard = std::sync::mpsc::Receiver<(osis::Result<Option<Value>>, Origin)>;

/// A listener at `path` of `t`'s `k`, and what it heard.
fn at_path(db: &Osis, t: osis::Tid, k: &str, path: osis::Path) -> (osis::Subscription, Heard) {
    let (tx, rx) = channel();
    let s = db.at(t, untyped(k)).path(path).on_change::<Value>(move |_, c| tx.send((c.value, c.origin)).unwrap()).unwrap();
    (s, rx)
}

/// The values heard since the last call.
fn heard(db: &Osis, rx: &Heard) -> Vec<osis::Result<Option<Value>>> {
    db.settle();
    rx.try_iter().map(|x| x.0).collect()
}

// notes/listener-design.md (step 5), notes/api.md Typed reads: a value that does not read as the
// listener's type reads `None` (a `Mismatch` diagnostic), as `get` reads it; a path the schema
// does not have fails `Type` at registration.
#[test]
fn path_listener_mismatch_reads_none() {
    let db = db(0);
    let t = thing(&db);
    db.commit_set(t, untyped("t:m.0"), &map(&[("a", 1)])).unwrap();
    let (diag, dx) = channel();
    let _d = db.on_diagnostic(move |_, d| { let _ = diag.send(d); }).unwrap();
    let (tx, rx) = channel();
    let _s = db.at(t, untyped("t:m.0")).path(osis::p!["a"]).on_change::<i64>(move |_, c| tx.send(c.value).unwrap()).unwrap();
    assert_eq!(recv(&rx), Ok(Some(1)));
    db.commit_with(|w| w.at(t, untyped("t:m.0")).path(osis::p!["a"]).set(&Value::Str("x".into()))).unwrap();
    assert_eq!(recv(&rx), Ok(None));
    assert_eq!(db.at(t, untyped("t:m.0")).path(osis::p!["a"]).get::<i64>().unwrap(), None, "as get reads it");
    db.settle();
    assert!(dx.try_iter().any(|d| matches!(d, osis::Diagnostic::Mismatch { .. })));
    // `note:title.0` is a string: no position inside it
    assert!(matches!(db.at(t, example::TITLE).path(osis::Path(vec![osis::Step::Index(0)])).on_change::<Value>(|_, _| {}), Err(osis::Error::Type { .. })));
}

// notes/listener-design.md (step 5): N listeners on N entries and one write: one call, one read
// per listener (`watch: value read`) and none for listeners elsewhere, each reading only its entry: the pages a listener's
// read loads stay flat as the map grows tenfold, where a whole-aspect watch's grow with it.
#[test]
fn path_listeners_one_write_one_call_n_reads() {
    use osis::internals::costs;
    let mut c = cfg(0, MemStore::new(), &clock());
    c.app.dispatch = osis::Dispatcher::Pump(Arc::new(|| {}));
    let db = osis::internals::create(c).unwrap();
    let t = thing(&db);
    let pad = "x".repeat(100);
    let big = |n: usize| Value::Map((0..n).map(|i| (Value::Str(format!("k{i}")), Value::Str(format!("{i}{pad}")))).collect());
    db.commit_set(t, untyped("t:m.0"), &big(20)).unwrap();
    let calls = Arc::new(Mutex::new(0usize));
    let subs: Vec<_> = (0..20)
        .map(|i| {
            let calls = calls.clone();
            db.at(t, untyped("t:m.0")).path(osis::p![format!("k{i}").as_str()]).on_change::<Value>(move |_, _| *calls.lock().unwrap() += 1).unwrap()
        })
        .collect();
    // listeners on another aspect of the thing and on the same aspect of another thing: no read
    let t2 = thing(&db);
    db.commit_set(t2, untyped("t:m.0"), &big(20)).unwrap();
    db.commit_set(t, untyped("t:o.0"), &big(20)).unwrap();
    let others: Vec<_> = [(t, "t:o.0"), (t2, "t:m.0")].into_iter().map(|(x, k)| db.at(x, untyped(k)).path(osis::p!["k3"]).on_change::<Value>(|_, _| {}).unwrap()).collect();
    db.settle();
    *calls.lock().unwrap() = 0;
    db.commit_with(|w| w.at(t, untyped("t:m.0")).path(osis::p!["k3"]).set(&Value::Int(0))).unwrap();
    costs::take();
    db.settle();
    let n = |cs: &[(&str, Duration, u64)], name: &str| cs.iter().find(|x| x.0 == name).map_or(0, |x| x.2);
    let cs = costs::take();
    assert_eq!(*calls.lock().unwrap(), 1, "one call");
    assert_eq!(n(&cs, "watch: value read"), 20, "one read per listener: {cs:?}");
    drop((subs, others));
    // the pages a read loads, at n and 10n entries: one path listener, then one whole-aspect
    // watch, on one map
    let loads = |n_entries: usize| {
        let t = thing(&db);
        db.commit_set(t, untyped("t:m.0"), &big(n_entries)).unwrap();
        // a second body first: the compaction trigger weighs the aspect then (reading its whole
        // state, spec/sync-compaction.md §1 trigger), not in the measured step
        db.commit_with(|w| w.at(t, untyped("t:m.0")).path(osis::p!["k2"]).set(&Value::Int(0))).unwrap();
        let load = |whole: bool, v: i64| {
            let _s = if whole {
                db.at(t, untyped("t:m.0")).on_change(|_, _| {}).unwrap()
            } else {
                db.at(t, untyped("t:m.0")).path(osis::p!["k1"]).on_change::<Value>(|_, _| {}).unwrap()
            };
            db.settle();
            db.commit_with(|w| w.at(t, untyped("t:m.0")).path(osis::p!["k1"]).set(&Value::Int(v))).unwrap();
            costs::take();
            db.settle();
            let cs = costs::take();
            assert_eq!(n(&cs, "watch: value read"), 1);
            n(&cs, "state page load")
        };
        (load(false, 0), load(true, 1))
    };
    let ((small, whole_small), (large, whole_large)) = (loads(500), loads(5000));
    // 500 entries fit unpaged; 5000 take about 76 pages
    assert!(whole_large > 10 * whole_small.max(1), "the counter sees a whole read: {whole_small} -> {whole_large}");
    assert!(large <= small + 1, "a path read loads its pages only: {small} -> {large}");
}

// notes/listener-design.md (step 5), spec/commits.md §5, §6: an expiry and a purge change a value
// with no new write to it: each calls the listener at the path it changed, and not the one beside
// it.
#[test]
fn path_listener_hears_an_expiry_and_a_purge() {
    let c = clock();
    let db = osis::internals::create(cfg(0, MemStore::new(), &c)).unwrap();
    let t = thing(&db);
    let m = || untyped("t:m.0");
    db.commit_with(|w| w.at(t, m()).path(osis::p!["b"]).set(&Value::Int(1))).unwrap();
    let mut w = db.write();
    w.expires(osis::Expiry::In(Duration::from_secs(5)));
    w.at(t, m()).path(osis::p!["a"]).set(&Value::Int(1)).unwrap();
    w.commit().unwrap();
    db.commit_with(|w| w.at(t, m()).path(osis::p!["c"]).set(&Value::Int(1))).unwrap();
    let cid = db.at(t, m()).writes(&osis::CommitQuery { from: osis::CommitFrom::Newest, limit: Some(1), ..Default::default() }).unwrap().commits[0].stamp.id;
    let (_a, a) = at_path(&db, t, "t:m.0", osis::p!["a"]);
    let (_b, b) = at_path(&db, t, "t:m.0", osis::p!["b"]);
    let (_c, cc) = at_path(&db, t, "t:m.0", osis::p!["c"]);
    db.settle();
    for rx in [&a, &b, &cc] {
        assert_eq!(rx.try_iter().map(|x| x.0).collect::<Vec<_>>(), vec![Ok(Some(Value::Int(1)))]);
    }
    c.advance(6_000);
    db.engine(|e| e.tick()).unwrap();
    db.settle();
    assert_eq!(a.try_iter().collect::<Vec<_>>(), vec![(Ok(None), Origin::Derived(DerivedFrom::Expired))]);
    assert!(heard(&db, &b).is_empty() && heard(&db, &cc).is_empty(), "the entries beside it");
    db.commit_with(|w| w.at(t, m()).purge(osis::Purge::Commit(cid))).unwrap();
    assert_eq!(heard(&db, &cc), vec![Ok(None)], "the purged write's entry");
    assert!(heard(&db, &a).is_empty() && heard(&db, &b).is_empty(), "the entries beside it");
}

// notes/local-store.md Failed writes: a failed sync at any write of a purging commit, then a write
// elsewhere, which reads the store again in place. A commit answered `Err` that landed after all
// reaches the watches on what it changed with no restart: a value watch, a thing watch and a
// commit listener hear it, and what a watch last heard is what reads now.
#[test]
fn a_commit_found_landed_after_a_failed_sync_reaches_watches() {
    let k = "t:reg.0";
    let s = |x: &str| Value::Str(x.into());
    let mut landed = 0;
    for n in 0.. {
        let faults = osis::internals::Faults::new();
        let db = osis::internals::create(cfg(0, osis::internals::faulty_store(faults.clone()), &clock())).unwrap();
        let t = thing(&db);
        db.commit_set(t, untyped(k), &s("one")).unwrap();
        db.commit_set(t, untyped(k), &s("secret")).unwrap();
        let secret = db.at(t, untyped(k)).writes(&osis::CommitQuery { from: osis::CommitFrom::Newest, limit: Some(1), ..Default::default() }).unwrap().commits[0].stamp.id;
        let (_v, value) = at_path(&db, t, k, osis::p![]);
        let (tx, things) = channel();
        let _t = db
            .on_thing_change(t, move |_, c| {
                if c.ak == ak(k) {
                    tx.send(c.value).unwrap();
                }
            })
            .unwrap();
        let (tx, commits) = channel();
        let _c = db.at(t, untyped(k)).on_write(move |_, e| tx.send(e).unwrap()).unwrap();
        db.settle();
        let _ = (value.try_iter().count(), things.try_iter().count(), commits.try_iter().count());
        faults.at(n, osis::internals::Fault::Unsynced);
        let r = db.commit_with(|w| {
            w.at(t, untyped(k)).set(&s("public"))?;
            w.at(t, untyped(k)).purge(osis::Purge::Commit(secret))
        });
        if faults.writes() <= n {
            assert!(r.is_ok());
            break;
        }
        thing(&db);
        db.settle();
        let now = db.at(t, untyped(k)).get().unwrap();
        let (heard, origins): (Vec<_>, Vec<_>) = value.try_iter().map(|x| (x.0.unwrap(), x.1)).unzip();
        let thing_heard: Vec<_> = things.try_iter().map(|x| x.unwrap()).collect();
        let commits_heard = commits.try_iter().count();
        if r.is_ok() || now == Some(s("public")) {
            landed += usize::from(r.is_err());
            assert_eq!(heard.last(), Some(&now), "write {n}: the value watch");
            if r.is_err() {
                assert_eq!(origins.last(), Some(&osis::Origin::Derived(osis::DerivedFrom::Recovered)), "write {n}");
            }
            assert_eq!(thing_heard.last(), Some(&now), "write {n}: the thing watch");
            assert!(commits_heard > 0, "write {n}: the commit listener");
        } else {
            assert_eq!(now, Some(s("secret")), "write {n}");
            assert!(heard.is_empty() && thing_heard.is_empty(), "write {n}: nothing changed: {heard:?} {thing_heard:?}");
        }
    }
    assert!(landed > 0, "some write's failed sync leaves a landed commit answered Err");
}

// notes/api.md Watching (a callback reads as its subscriber), spec/wire.md §11.2 (A client's
// roles): every local watch taken on a handle acting as a thing tells what that thing
// reads and nothing else. Invariant: after the node writes a thing the client may not read and
// changes its roster, no watch on it tells anything past its first call (absent, no grants).
// Differential: each watch's last word equals the acting handle's own read, which on the hidden
// thing differs from the node's. Inputs: the node writes and grants; the client's roles come
// from the node's grants only.
#[test]
fn a_watch_reads_as_its_acting_subscriber() {
    let db = db(0);
    let k = untyped("t:x.0");
    let (seen, hid) = (thing(&db), thing(&db));
    let (client, _) = db.add_client(db.node(), None).unwrap();
    let (other, _) = db.add_client(db.node(), None).unwrap();
    db.grant(seen, client, Role::Read, osis::GrantOpts::default()).unwrap();
    let a = db.acting_as(client);
    type Told = Arc<Mutex<Vec<String>>>;
    let log = |t: &Told, s: String| t.lock().unwrap().push(s);
    let mut subs = Vec::new();
    let mut watches: Vec<(osis::Tid, &str, Told)> = Vec::new();
    let set_fired = Arc::new(Mutex::new(0usize));
    let f2 = set_fired.clone();
    let set = osis::ReadSet::new(move |_| *f2.lock().unwrap() += 1);
    for t in [seen, hid] {
        let (v, p, th, g, c): (Told, Told, Told, Told, Told) = Default::default();
        let x = v.clone();
        subs.push(a.at(t, k.clone()).on_change(move |_, ch| log(&x, format!("{:?}", ch.value))).unwrap());
        let x = p.clone();
        subs.push(a.at(t, k.clone()).path(osis::Path::root()).on_change::<Value>(move |_, ch| log(&x, format!("{:?}", ch.value))).unwrap());
        let x = th.clone();
        subs.push(a.on_thing_change(t, move |_, ch| log(&x, format!("{} {:?}", ch.ak, ch.value))).unwrap());
        let x = g.clone();
        subs.push(a.on_grants_change(t, move |_, gs| log(&x, format!("{gs:?}"))).unwrap());
        let x = c.clone();
        subs.push(a.on_write(&osis::Scope::Thing(t), move |_, e| log(&x, format!("{e:?}"))).unwrap());
        watches.extend([(t, "value", v), (t, "path", p), (t, "thing", th), (t, "grants", g), (t, "writes", c)]);
        // tracked reads: a value and a roster
        a.tracking(&set).at(t, k.clone()).get().unwrap();
        a.tracking(&set).grants(t).unwrap();
    }
    db.settle();
    *set_fired.lock().unwrap() = 0;
    let before: Vec<usize> = watches.iter().map(|(_, _, t)| t.lock().unwrap().len()).collect();
    for t in [seen, hid] {
        db.commit_set(t, k.clone(), &Value::Int(7)).unwrap();
        db.grant(t, other, Role::Read, osis::GrantOpts::default()).unwrap();
    }
    db.settle();
    // the node reads the hidden thing otherwise than the client: the case is reached
    assert_ne!(db.at(hid, k.clone()).get().unwrap(), a.at(hid, k.clone()).get().unwrap());
    assert_ne!(db.grants(hid).unwrap(), a.grants(hid).unwrap());
    let mut bad = Vec::new();
    for ((t, what, told), n) in watches.iter().zip(before) {
        let told = told.lock().unwrap();
        if *t == hid {
            if told.len() != n {
                bad.push(format!("{what} on a thing the client may not read told {:?}", &told[n..]));
            }
            continue;
        }
        assert!(told.len() > n, "{what} on a thing it reads told nothing");
        let name = format!("{} ", ak("t:x.0"));
        let last = if *what == "thing" { told.iter().rev().find(|l| l.starts_with(&name)).unwrap() } else { told.last().unwrap() };
        let direct = match *what {
            "value" | "path" => format!("{:?}", Ok::<_, osis::Error>(a.at(*t, k.clone()).get().unwrap())),
            "thing" => format!("{name}{:?}", Ok::<_, osis::Error>(a.at(*t, k.clone()).get().unwrap())),
            "grants" => format!("{:?}", Ok::<_, osis::Error>(a.grants(*t).unwrap())),
            _ => continue,
        };
        if *last != direct {
            bad.push(format!("{what}: told {last}, the acting handle reads {direct}"));
        }
    }
    // the readable thing moved the set; with only the hidden thing moving it stays still
    assert!(*set_fired.lock().unwrap() > 0);
    set.sweep();
    a.tracking(&set).at(hid, k.clone()).get().unwrap();
    a.tracking(&set).grants(hid).unwrap();
    db.settle();
    *set_fired.lock().unwrap() = 0;
    db.commit_set(hid, k.clone(), &Value::Int(8)).unwrap();
    db.grant(hid, other, Role::Write, osis::GrantOpts::default()).unwrap();
    db.settle();
    if *set_fired.lock().unwrap() != 0 {
        bad.push("a tracked read of a hidden thing moved".into());
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

// notes/api.md Watching (a callback reads as its subscriber; a followed roster per thing and
// reader), spec/permissions.md §2 (until): an `until` that ends only an
// acting thing's way to a thing (its read on `grp`, a holder of the thing, at a node that
// reads both but administers neither, so no commit on either follows) is told to that
// client's grants watch at its time. Invariant: the node's own watch hears nothing (its view did
// not move). Differential: the client's last word equals its handle's read, which then differs
// from the node's. Inputs: alice grants the thing and `grp`; bob's clock passes.
#[test]
fn an_until_ending_a_clients_way_in_tells_its_roster_watch() {
    let c = clock();
    let net = osis::internals::ManualNet::new(c.clone());
    let mut o = cfg(2, MemStore::new(), &c);
    o.app.internals.net = Some(net.clone());
    let bob = osis::internals::create(o).unwrap();
    let alice = osis::internals::create(cfg(1, MemStore::new(), &c)).unwrap();
    let (client, _) = bob.add_client(bob.node(), None).unwrap();
    // the client a reader of a thing of bob's, so its read keysets carry KEM keys (spec/crypto.md
    // §3): alice may grant it
    bob.grant(thing(&bob), client, Role::Read, Default::default()).unwrap();
    { let mut w = alice.write(); w.hold(alice.node_root().unwrap(), client).unwrap(); w.commit().unwrap(); }
    deliver(&bob, &alice);
    crate::common::told(&bob, &alice, client);
    let (grp, t) = (thing(&alice), thing(&alice));
    crate::common::grant_shown(&alice, grp, client, Role::Read, osis::GrantOpts { until: Some(osis::Time(T0 + 60_000)), ..Default::default() }).unwrap();
    // bob reads both itself: the node's view stays
    for x in [grp, t] {
        crate::common::grant_shown(&alice, x, bob.author(), Role::Read, osis::GrantOpts::default()).unwrap();
    }
    alice.set_actor(grp, true).unwrap();
    alice.grant(t, grp, Role::Read, osis::GrantOpts::default()).unwrap();
    deliver(&alice, &bob);
    for x in [grp, t] {
        { let mut w = bob.write(); w.hold(bob.node_root().unwrap(), x).unwrap(); w.commit().unwrap(); }
        crate::common::told(&alice, &bob, x);
    }
    deliver(&alice, &bob);
    let a = bob.acting_as(client);
    assert!(a.grants(t).unwrap().contains_key(&grp), "the client reads t's roster through grp");
    let (atx, arx) = channel();
    let (ntx, nrx) = channel();
    let _s = (a.on_grants_change(t, move |_, g| atx.send(g.unwrap()).unwrap()).unwrap(), bob.on_grants_change(t, move |_, g| ntx.send(g.unwrap()).unwrap()).unwrap());
    bob.settle();
    assert_eq!((arx.try_iter().count(), nrx.try_iter().count()), (1, 1));
    net.advance(90_000);
    bob.settle();
    assert!(a.grants(t).unwrap().is_empty() && !bob.grants(t).unwrap().is_empty(), "the case is reached");
    assert_eq!(arx.try_iter().last(), Some(a.grants(t).unwrap()), "the client's watch heard the roster hidden");
    assert_eq!(nrx.try_iter().count(), 0, "the node's view did not move");
}

// notes/api.md Watching (`on_thing_change`): an aspect the subscriber heard is told going absent,
// whether removed or no longer readable to its acting thing; one it never heard is not told
// absent. Inputs: the node writes and grants.
#[test]
fn a_thing_watch_tells_an_aspect_it_heard_going_absent() {
    let db = db(0);
    let (k, k2) = (untyped("t:x.0"), untyped("t:y.0"));
    let (t, u) = (thing(&db), thing(&db));
    let (client, _) = db.add_client(db.node(), None).unwrap();
    for x in [t, u] {
        db.grant(x, client, Role::Read, osis::GrantOpts::default()).unwrap();
        db.commit_set(x, k.clone(), &Value::Int(1)).unwrap();
    }
    let a = db.acting_as(client);
    let told: Arc<Mutex<Vec<(osis::Tid, String, bool)>>> = Default::default();
    let mut subs = Vec::new();
    for x in [t, u] {
        let l = told.clone();
        subs.push(a.on_thing_change(x, move |_, ch| l.lock().unwrap().push((x, ch.ak.to_string(), matches!(ch.value, Ok(None))))).unwrap());
    }
    db.settle();
    told.lock().unwrap().clear();
    // t: removed; u: the client's access ends, then the node writes again
    db.commit_with(|w| w.at(t, k.clone()).remove()).unwrap();
    db.set_role(u, client, None, osis::SetRoleOpts::default()).unwrap();
    db.commit_set(u, k.clone(), &Value::Int(2)).unwrap();
    db.commit_set(u, k2.clone(), &Value::Int(3)).unwrap();
    db.settle();
    let told = told.lock().unwrap().clone();
    let x = ak("t:x.0").to_string();
    assert!(told.contains(&(t, x.clone(), true)), "a removal is told: {told:?}");
    assert!(told.contains(&(u, x.clone(), true)), "a lost one is told absent: {told:?}");
    assert!(told.iter().all(|(_, _, absent)| *absent), "nothing it may not read is told: {told:?}");
    let y = ak("t:y.0").to_string();
    assert!(!told.iter().any(|(_, a, _)| *a == y), "one never heard is not told absent: {told:?}");
}
