#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! Watches (notes/listeners.md Principle, notes/committed-views.md): what one reads is what it listens to, whatever moves it; cost
//! counted, never timed, on nodes whose watches this thread calls (`Knobs::pump`).

use crate::common::*;
use crate::schemas::example;
use osis::internals::Internals as _;
use osis::internals::costs;
use osis::{Start, Error, Osis, Reads, Role, Scope, Tid, Value, Watch, p};
use osis::internals::MemStore;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn pumped_at(seed: u64, clock: &Arc<osis::internals::ManualClock>) -> Osis {
    let mut c = cfg(seed, MemStore::new(), clock);
    c.knobs.pump = true;
    osis::internals::create(c).unwrap()
}

fn pumped(seed: u64) -> Osis {
    pumped_at(seed, &clock())
}

/// A thing minted with the account's home as admin, in its unit: many of them add no units.
fn thing(db: &Osis) -> Tid {
    things(db, 1)[0]
}

/// `n` such things (`thing`), made in one commit.
fn things(db: &Osis, n: usize) -> Vec<Tid> {
    let mut w = db.write();
    let ts = (0..n).map(|_| w.create_held().unwrap()).collect();
    w.commit().unwrap();
    let _ = db.settle();
    ts
}

/// A watch that reads when the test says, and its calls since the last look (the first one not counted).
struct Told(Watch, Arc<AtomicUsize>);

fn told(db: &Osis) -> Told {
    let n = Arc::new(AtomicUsize::new(0));
    let m = n.clone();
    let w = db.watch(move |_| {
        m.fetch_add(1, Ordering::SeqCst);
    });
    db.settle().unwrap();
    n.store(0, Ordering::SeqCst);
    Told(w, n)
}

impl Told {
    fn read<R>(&self, f: impl Fn(&Reads) -> R) -> R {
        self.0.read(f)
    }
    fn calls(&self, db: &Osis) -> usize {
        db.settle().unwrap();
        self.1.swap(0, Ordering::SeqCst)
    }
}

fn count(cs: &[(&str, Duration, u64)], name: &str) -> u64 {
    cs.iter().find(|x| x.0 == name).map_or(0, |x| x.2)
}

fn set(db: &Osis, t: Tid, k: &str, v: i64) {
    db.commit_set(t, untyped(k), &Value::Int(v)).unwrap();
}

fn get(r: &Reads, t: Tid, k: &str) -> Option<Value> {
    r.at(t, untyped(k)).get().unwrap()
}

// notes/listeners.md Principle: a watch is called soon, on osis's thread and never inside `watch`, then when what it read reads
// otherwise, whoever wrote: here another node. An equal write, and a write elsewhere, calls nothing.
#[test]
fn a_watch_is_called_soon_and_then_as_its_answer_changes() {
    let (a, b) = (db(1), db(2));
    let t = thing(&a);
    deliver(&b, &a);
    a.set_role(t, b.actor(), full(Role::Read), Default::default()).unwrap();
    b.commit_with(|w| w.at(b.node_root(), osis::core::HOLDS).add(&osis::Strong(t))).unwrap();
    crate::common::told(&a, &b, t);
    deliver(&a, &b);
    let (_w, rx) = follow(&b, move |r| (std::thread::current().name().map(String::from), r.at(t, example::TITLE).get()));
    assert_eq!(recv(&rx), (Some("osis-dispatch".into()), Ok(None)));
    a.commit_set(t, example::TITLE, &"x".to_string()).unwrap();
    deliver(&a, &b);
    assert_eq!(recv(&rx).1, Ok(Some("x".to_string())));
    a.commit_set(t, example::TITLE, &"x".to_string()).unwrap();
    a.commit_set(t, untyped("t:b.0"), &Value::Int(1)).unwrap();
    deliver(&a, &b);
    b.settle().unwrap();
    assert!(rx.try_recv().is_err());
}

// notes/listeners.md Principle: one call for a reading, whatever of it moved and however often, until the next `read`; what the last
// `read` did not read is not listened to.
#[test]
fn a_watch_is_called_once_until_it_reads_again() {
    let db = pumped(0);
    let t = thing(&db);
    let w = told(&db);
    w.read(|r| (get(r, t, "t:a.0"), get(r, t, "t:b.0")));
    set(&db, t, "t:c.0", 1);
    assert_eq!(w.calls(&db), 0, "elsewhere");
    set(&db, t, "t:a.0", 1);
    set(&db, t, "t:b.0", 1);
    set(&db, t, "t:a.0", 2);
    assert_eq!(w.calls(&db), 1);
    set(&db, t, "t:a.0", 3);
    assert_eq!(w.calls(&db), 0, "called already");
    w.read(|r| get(r, t, "t:b.0"));
    set(&db, t, "t:a.0", 4);
    assert_eq!(w.calls(&db), 0, "not read last");
    set(&db, t, "t:b.0", 2);
    assert_eq!(w.calls(&db), 1);
    // a value that came back to what was read: the answer is the same
    w.read(|r| get(r, t, "t:b.0"));
    set(&db, t, "t:b.0", 3);
    set(&db, t, "t:b.0", 2);
    assert_eq!(w.calls(&db), 0);
}

// notes/listeners.md Principle: all that one `read` reads is of one moment, and what was written meanwhile calls the watch. A `read`
// inside a `read` is part of it.
#[test]
fn one_reading_is_of_one_moment() {
    let db = pumped(0);
    let t = thing(&db);
    for k in ["t:a.0", "t:b.0"] {
        set(&db, t, k, 1);
    }
    let w = told(&db);
    let seen = w.read(|r| {
        let a = get(r, t, "t:a.0");
        db.commit_with(|x| {
            x.at(t, untyped("t:a.0")).set(&Value::Int(2))?;
            x.at(t, untyped("t:b.0")).set(&Value::Int(2))
        })
        .unwrap();
        (a, get(r, t, "t:b.0"), w.read(|r| get(r, t, "t:a.0")), get(&db, t, "t:b.0"))
    });
    let one = || Some(Value::Int(1));
    assert_eq!(seen, (one(), one(), one(), Some(Value::Int(2))), "the last is no read of the watch's");
    assert_eq!(w.calls(&db), 1);
    // the moment is that of the first read
    let b = w.read(|r| {
        set(&db, t, "t:b.0", 3);
        get(r, t, "t:b.0")
    });
    assert_eq!((b, w.calls(&db)), (Some(Value::Int(3)), 0));
    // what the last `read` inside it read is not all that is listened to
    w.read(|r| (get(r, t, "t:a.0"), w.read(|r| get(r, t, "t:b.0"))));
    set(&db, t, "t:a.0", 3);
    assert_eq!(w.calls(&db), 1);
}

// notes/listeners.md Principle: a call may write what it reads, inside `read` too, and settle and read as it likes: it is called
// again until what it read stands, and no more.
#[test]
fn a_call_that_writes_what_it_reads_ends() {
    for inside in [false, true] {
        let db = db(0);
        let t = thing(&db);
        let (tx, rx) = channel();
        let on = db.clone();
        let _w = db.watch(move |w| {
            let next = |v: Option<Value>| match v {
                Some(Value::Int(n)) if n >= 3 => None,
                Some(Value::Int(n)) => Some(n + 1),
                _ => Some(0),
            };
            let n = w.read(|r| {
                let n = next(get(r, t, "t:a.0"));
                if let Some(n) = n.filter(|_| inside) {
                    set(&on, t, "t:a.0", n);
                }
                n
            });
            if let Some(n) = n.filter(|_| !inside) {
                set(&on, t, "t:a.0", n);
            }
            on.settle().unwrap();
            tx.send(n).unwrap();
        });
        assert_eq!((0..5).map(|_| recv(&rx)).collect::<Vec<_>>(), [Some(0), Some(1), Some(2), Some(3), None], "inside {inside}");
        db.settle().unwrap();
        assert!(rx.try_recv().is_err());
    }
}

// notes/listeners.md Principle: a reading holds on to nothing erased since it began. It reads on where all it read reads the
// same now; where not its next read fails, and it runs again, the last run's answer being given. What it was given reads
// nothing once it ended.
#[test]
fn a_reading_lets_go_of_what_is_erased() {
    let db = pumped(0);
    let (t, o) = (thing(&db), thing(&db));
    let write = |x: Tid, v: i64| {
        set(&db, x, "t:a.0", v);
        osis::internals::views_held(&db)
    };
    let purge = |x: Tid| {
        db.commit_with(|w| w.at(x, untyped("t:a.0")).purge(osis::Purge::All)).unwrap();
        osis::internals::views_held(&db)
    };
    write(t, 1);
    write(o, 1);
    let w = told(&db);
    let runs = AtomicUsize::new(0);
    // of something else
    let got = w.read(|r| {
        runs.fetch_add(1, Ordering::SeqCst);
        let first = get(r, t, "t:a.0");
        (first, purge(o), get(r, o, "t:a.0"), osis::internals::views_held(&db))
    });
    assert_eq!((got, runs.swap(0, Ordering::SeqCst)), ((Some(Value::Int(1)), 0, None, 1), 1));
    // of what it read
    let (first, held, late) = w.read(|r| {
        let first = get(r, t, "t:a.0");
        let held = if runs.fetch_add(1, Ordering::SeqCst) == 0 { Some(purge(t)) } else { None };
        (first, held, r.at(t, untyped("t:a.0")).get())
    });
    assert_eq!((first, held, late, runs.swap(0, Ordering::SeqCst)), (None, None, Ok(None), 2));
    assert_eq!(w.calls(&db), 0, "what was given stands");
    let kept = w.read(|r| r.clone());
    assert!(matches!(kept.at(t, untyped("t:a.0")).get(), Err(Error::Invalid(_))));
}

// notes/committed-views.md, What listens: an end that only a followed answer turns on wakes the node, and osis's thread
// where no network does, though it sleeps already as the answer is read.
#[test]
fn an_end_only_a_watch_turns_on_is_told() {
    use osis::internals::reached;
    // (a wake the node has for itself comes later)
    let mut o = osis::internals::Opening::memory();
    o.knobs.seed = Some(5);
    let db = osis::internals::create(o).unwrap();
    let (tx, called) = channel();
    let w = db.watch(move |_| tx.send(()).unwrap());
    recv(&called);
    db.settle().unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    let end = osis::Time(now + 200);
    assert_eq!(w.read(|r| reached(r, end)), Ok(false));
    recv(&called);
    assert_eq!(w.read(|r| reached(r, end)), Ok(true));
}

// notes/listeners.md Principle: dropping a watch ends it: off osis's thread a call in flight ends first, and in its own call it is
// the last.
#[test]
fn a_dropped_watch_is_called_no_more() {
    let db = db(0);
    let t = thing(&db);
    let (entered, rx) = channel();
    let (go, wait) = channel::<()>();
    let done = Arc::new(AtomicUsize::new(0));
    let d = done.clone();
    let w = db.watch(move |w| {
        w.read(|r| get(r, t, "t:a.0"));
        entered.send(()).unwrap();
        let _ = wait.recv();
        d.fetch_add(1, Ordering::SeqCst);
    });
    recv(&rx);
    let h = std::thread::spawn(move || go.send(()).unwrap());
    drop(w);
    assert_eq!(done.load(Ordering::SeqCst), 1);
    h.join().unwrap();
    set(&db, t, "t:a.0", 2);
    db.settle().unwrap();
    assert_eq!(done.load(Ordering::SeqCst), 1);
    // a hearing as well
    let (entered, rx) = channel();
    let (go, wait) = channel::<()>();
    let d = done.clone();
    let h = db.on_fire(t, signal("t:ring+~0"), move |_| {
        entered.send(()).unwrap();
        let _ = wait.recv();
        d.fetch_add(1, Ordering::SeqCst);
    });
    db.commit_fire(t, signal("t:ring+~0"), &Value::Int(1)).unwrap();
    recv(&rx);
    let on = std::thread::spawn(move || go.send(()).unwrap());
    drop(h);
    assert_eq!(done.load(Ordering::SeqCst), 2);
    on.join().unwrap();
    let slot: Arc<Mutex<Option<Watch>>> = Arc::default();
    let (n, mine) = (Arc::new(AtomicUsize::new(0)), slot.clone());
    let m = n.clone();
    let mut held = slot.lock().unwrap();
    *held = Some(db.watch(move |w| {
        w.read(|r| get(r, t, "t:a.0"));
        m.fetch_add(1, Ordering::SeqCst);
        drop(mine.lock().unwrap().take());
    }));
    drop(held);
    db.settle().unwrap();
    set(&db, t, "t:a.0", 3);
    db.settle().unwrap();
    assert_eq!(n.load(Ordering::SeqCst), 1);
}

// notes/listeners.md Principle: a panicking call becomes a notification, and every watch lives on.
#[test]
fn a_panicking_call_is_a_notification() {
    let db = db(0);
    let t = thing(&db);
    let _p = db.watch(move |w| assert_eq!(w.read(|r| get(r, t, "t:a.0")), None));
    let (_w, rx) = follow(&db, move |r| get(r, t, "t:a.0"));
    db.settle().unwrap();
    set(&db, t, "t:a.0", 1);
    db.settle().unwrap();
    assert_eq!(rx.try_iter().last(), Some(Some(Value::Int(1))));
    assert_eq!(notified(&db).iter().map(|(n, c)| (n.kind, *c)).collect::<Vec<_>>(), vec![(osis::core::NotificationKind::Callback, 1)]);
}

// notes/committed-views.md, Time: with no network and no call made, a node acts on an end as it comes, and tells it.
#[test]
fn a_node_with_no_network_tells_an_end() {
    let mut o = osis::internals::Opening::memory();
    o.knobs.seed = Some(5);
    let db = osis::internals::create(o).unwrap();
    let t = thing(&db);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    db.commit_with(|w| w.at(t, untyped("t:a.0")).ends(Some(osis::Time(now + 300))).set(&Value::Int(1))).unwrap();
    let (_w, rx) = follow(&db, move |r| get(r, t, "t:a.0"));
    assert_eq!(recv(&rx), Some(Value::Int(1)));
    assert_eq!(recv(&rx), None);
    // one that the node itself does nothing at; on a busy machine it may pass before it is read, then a later one is made
    for ms in [900, 4_000, 16_000] {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
        db.make_link(t, Role::Read, db.node_root(), osis::LinkOpts { until: Some(osis::Time(now + ms)), single_use: false }).unwrap();
        let (tx, called) = channel();
        let w = db.watch(move |_| tx.send(()).unwrap());
        recv(&called);
        db.settle().unwrap();
        // read here, so that osis's thread sleeps already
        if w.read(|r| r.links().unwrap().len()) == 1 {
            recv(&called);
            assert_eq!(w.read(|r| r.links().unwrap().len()), 0);
            return;
        }
    }
    panic!("each end passed before it was read");
}

/// A node opened again over a store where `t:a.0` of the thing reads 1, so that a read of it reads the store.
fn reopened(c: impl Fn(MemStore) -> osis::internals::Opening) -> (Osis, Tid, osis::internals::Faults) {
    let faults = osis::internals::Faults::new();
    let store = osis::internals::faulty_store(faults.clone());
    let db = osis::internals::create(c(store.clone())).unwrap();
    let t = thing(&db);
    set(&db, t, "t:a.0", 1);
    db.close();
    (osis::internals::open(c(store)).unwrap(), t, faults)
}

// notes/local-store.md, Failed reads: a watch whose read failed is told so, and is called once it reads, though nothing steps
// the node meanwhile.
#[test]
fn a_watch_whose_read_failed_is_called_once_it_reads() {
    let (db, t, faults) = reopened(|store| {
        let mut o = osis::internals::Opening::new(osis::internals::Place::Memory(store), None);
        o.knobs.seed = Some(5);
        o
    });
    db.settle().unwrap();
    faults.fail_read(1, false);
    let (_w, rx) = follow(&db, move |r| r.at(t, untyped("t:a.0")).get());
    let first = recv(&rx);
    assert!(matches!(first, Err(Error::Storage(_))), "{first:?}");
    assert_eq!(recv(&rx), Ok(Some(Value::Int(1))));
}

// notes/local-store.md, Failed reads: a store that stays bad costs a watch one read a second, whatever steps the node, and no call.
#[test]
fn a_watch_on_a_store_that_stays_bad_does_not_spin() {
    let c = clock();
    let (db, t, faults) = reopened(|store| {
        let mut o = cfg(5, store, &c);
        o.knobs.pump = true;
        o
    });
    // what is read at which call is counted: no comparison (`memo::Kind`) reads it before
    osis::internals::costs::take();
    let w = told(&db);
    let read = |r: &Reads| [(); 2].map(|_| r.at(t, untyped("t:a.0")).get());
    faults.fail_read(1, true);
    assert!(w.read(read).iter().all(|r| matches!(r, Err(Error::Storage(_)))));
    let step = || {
        db.engine(|_| ());
        w.calls(&db)
    };
    faults.fail_read(1, true);
    assert_eq!([step(), step()], [0, 0]);
    assert_eq!(faults.fail_read(1, true), 0, "none is made before its time");
    c.advance(1_000);
    assert_eq!([step(), step()], [0, 0]);
    assert_eq!(faults.fail_read(0, false), 1);
    c.advance(1_000);
    assert_eq!(step(), 1);
    assert_eq!(w.read(read), [(); 2].map(|_| Ok(Some(Value::Int(1)))));
}

// notes/api.md Reading: a stored value of another type reads absent to a watch as to `get`, and again once it is one.
#[test]
fn a_mistyped_value_reads_absent() {
    let db = pumped(0);
    let t = thing(&db);
    let (_w, rx) = follow(&db, move |r| r.at(t, example::TITLE).get());
    let now = || {
        db.settle().unwrap();
        rx.try_iter().last()
    };
    db.commit_set(t, example::TITLE, &"a".to_string()).unwrap();
    assert_eq!(now(), Some(Ok(Some("a".to_string()))));
    set(&db, t, "note:title.0", 3);
    assert_eq!(now(), Some(Ok(None)));
    assert!(notified(&db).iter().any(|(k, _)| k.kind == osis::core::NotificationKind::Mismatch));
    db.commit_set(t, example::TITLE, &"b".to_string()).unwrap();
    assert_eq!(now(), Some(Ok(Some("b".to_string()))));
}

// notes/committed-views.md, What listens: of a commit beside any number of watches, work is in proportion to the reads that
// something in it moved.
#[test]
fn a_commit_costs_the_reads_it_moves_at_n_and_10n() {
    // counted from the start: a debug comparison (`memo::Kind`) owed before would be a read more
    costs::take();
    let cost = |others: usize| {
        let db = pumped(0);
        let t = thing(&db);
        let ws: Vec<Told> = things(&db, others).into_iter().enumerate().map(|(i, o)| {
            let w = told(&db);
            w.read(|r| match i % 4 {
                0 => drop(get(r, o, "t:a.0")),
                1 => drop(r.aspects(o).unwrap()),
                2 => drop(r.history(&Scope::Thing(o), Start::Newest, 8).unwrap()),
                _ => drop(r.at(o, osis::core::GRANTS).get().unwrap()),
            });
            w
        }).collect();
        let mine = told(&db);
        mine.read(|r| get(r, t, "t:a.0"));
        costs::take();
        set(&db, t, "t:a.0", 1);
        assert_eq!(mine.calls(&db), 1);
        let cs = costs::take();
        assert!(ws.iter().all(|w| w.calls(&db) == 0));
        (count(&cs, "watch: value read"), count(&cs, "watch: dispatched"))
    };
    let few = cost(40);
    assert_eq!((few, few.1), (cost(400), 1));
}

// notes/committed-views.md, What listens: a read at a position listens there alone, and loads its pages only, however large
// the value.
#[test]
fn a_position_reads_and_hears_itself() {
    let db = pumped(0);
    let pad = "x".repeat(100);
    let loads = |n: usize| {
        let t = thing(&db);
        let big = Value::Map((0..n).map(|i| (Value::Str(format!("k{i}")), Value::Str(format!("{i}{pad}")))).collect());
        db.commit_set(t, untyped("t:m.0"), &big).unwrap();
        let put = |k: &str, v: i64| db.commit_with(|w| w.at(t, untyped("t:m.0")).path(p![k]).set(&Value::Int(v))).unwrap();
        // a second body first: the compaction trigger weighs the aspect then (reading its whole
        // state, spec/sync-compaction.md §1 trigger), not in the measured step
        put("k2", 0);
        let load = |whole: bool, v: i64| {
            let w = told(&db);
            w.read(|r| if whole { drop(get(r, t, "t:m.0")) } else { drop(r.at(t, untyped("t:m.0")).path::<Value>(p!["k1"]).get().unwrap()) });
            if !whole {
                put("k3", v);
                assert_eq!(w.calls(&db), 0, "the entry beside it");
            }
            put("k1", v);
            costs::take();
            assert_eq!(w.calls(&db), 1);
            count(&costs::take(), "state page load")
        };
        (load(false, 0), load(true, 1))
    };
    let ((small, whole_small), (large, whole_large)) = (loads(500), loads(5000));
    // 500 entries fit unpaged; 5000 take about 76 pages
    assert!(whole_large > 10 * whole_small.max(1), "the counter sees a whole read: {whole_small} -> {whole_large}");
    assert!(large <= small + 1, "a path read loads its pages only: {small} -> {large}");
}

// spec/history.md §8, §9: an expiry and a purge change a value with no new write to it: each calls the watch of the position
// it changed, and not the one beside it.
#[test]
fn an_expiry_and_a_purge_are_told_where_they_change_something() {
    let c = clock();
    let db = pumped_at(0, &c);
    let t = thing(&db);
    let m = || untyped("t:m.0");
    db.commit_with(|w| w.at(t, m()).path(p!["b"]).set(&Value::Int(1))).unwrap();
    db.commit_with(|w| w.at(t, m()).ends(Some(osis::Time(T0 + 5_000))).path(p!["a"]).set(&Value::Int(1))).unwrap();
    let cid = commit_with(&db, |w| w.at(t, m()).path(p!["c"]).set(&Value::Int(1)));
    let ws: Vec<Told> = ["a", "b", "c"].into_iter().map(|k| {
        let w = told(&db);
        assert_eq!(w.read(|r| r.at(t, m()).path::<i64>(p![k]).get().unwrap()), Some(1));
        w
    }).collect();
    let calls = || ws.iter().map(|w| w.calls(&db)).collect::<Vec<_>>();
    c.advance(6_000);
    db.engine(|e| e.tick()).unwrap();
    assert_eq!(calls(), [1, 0, 0]);
    db.commit_with(|w| w.at(t, m()).purge(osis::Purge::Commit(cid))).unwrap();
    assert_eq!(calls(), [0, 0, 1]);
}

// notes/listeners.md Principle, spec/sync-status.md §3: how a thing syncs, or everything, is read and listened to as anything else:
// told as it changes, in a reading of one moment with the rest. A thing not here is an error until it comes.
#[test]
fn how_things_sync_is_watched() {
    use osis::SyncState::*;
    let c = clock();
    let net = osis::internals::ManualNet::new(c.clone());
    let on = |seed: u64| {
        let mut o = cfg(seed, MemStore::new(), &c);
        o.knobs.net = Some(net.clone());
        o.knobs.pump = true;
        osis::internals::create(o).unwrap()
    };
    let (a, b) = (on(1), on(2));
    a.listen(&["peer://127.0.0.1:1"]).unwrap();
    let t = thing(&a);
    let (wa, wb) = (told(&a), told(&b));
    let all = a.node_root();
    let at_a = || wa.read(|r| (r.status(t).unwrap().state, r.status(all).unwrap().state, get(r, t, "t:a.0")));
    assert_eq!(at_a(), (Synced, Synced, None), "nobody else may hold it");
    assert_eq!(wb.read(|r| r.status(t)), Err(Error::UnknownThing(t)));
    let link = a.make_link(t, Role::Read, a.node_root(), Default::default()).unwrap();
    assert_eq!(net.drive(b.redeem(&link, b.node_root())).0.unwrap(), t);
    net.run();
    assert_eq!(wb.calls(&b), 1);
    assert_eq!(wb.read(|r| r.status(t).unwrap().state), Synced);
    assert_eq!((wa.calls(&a), at_a()), (1, (Synced, Synced, None)));
    net.set_online(1, false);
    net.run();
    assert_eq!((wa.calls(&a), at_a()), (1, (NotConnected, NotConnected, None)));
    // what nothing reads of it any more is kept up no more
    wa.read(|r| get(r, t, "t:a.0"));
    net.set_online(1, true);
    net.run();
    assert_eq!(wa.calls(&a), 0);
}

// notes/committed-views.md, In osis: how everything syncs is followed by what moved, whatever else is here; so is each thing's.
#[test]
fn watching_how_things_sync_costs_what_moved_at_n_and_10n() {
    let cost = |n: usize| {
        let c = clock();
        let net = osis::internals::ManualNet::new(c.clone());
        let on = |seed: u64| {
            let mut o = cfg(seed, MemStore::new(), &c);
            o.knobs.net = Some(net.clone());
            o.knobs.pump = true;
            osis::internals::create(o).unwrap()
        };
        let (a, b) = (on(1), on(2));
        a.listen(&["peer://127.0.0.1:1"]).unwrap();
        let t = thing(&a);
        let link = a.make_link(t, Role::Write, a.node_root(), Default::default()).unwrap();
        net.drive(b.redeem(&link, b.node_root())).0.unwrap();
        let ts = things(&a, n);
        net.run();
        let w = told(&a);
        w.read(|r| {
            r.status(a.node_root()).unwrap();
            ts.iter().for_each(|t| drop(r.status(*t).unwrap()));
        });
        a.settle().unwrap();
        // (what a first write of it sets up is no part of what one costs)
        set(&b, t, "t:a.0", 1);
        net.run();
        costs::take();
        set(&b, t, "t:a.0", 2);
        net.run();
        let cs = costs::take();
        assert_eq!(w.calls(&a), 0, "synced before and after");
        ["status: units of everything", "status: things", "watch: value read"].map(|x| count(&cs, x))
    };
    let few = cost(10);
    assert_eq!(few, cost(100));
    assert!(few[0] > 0, "looked at: {few:?}");
}

// spec/links.md §1: the links listed, and whether an actor is known, are read and listened to as anything else; a link's end
// comes with no commit.
#[test]
fn links_and_who_is_known_are_watched() {
    let c = clock();
    let db = pumped_at(0, &c);
    let other = crate::common::db(9);
    let t = thing(&db);
    let (links, known) = (told(&db), told(&db));
    let listed = || links.read(|r| r.links().unwrap().len());
    assert_eq!(listed(), 0);
    assert!(!known.read(|r| r.knows(other.actor()).unwrap()));
    db.make_link(t, Role::Read, db.node_root(), osis::LinkOpts { until: Some(osis::Time(T0 + 5_000)), single_use: false }).unwrap();
    assert_eq!((links.calls(&db), known.calls(&db), listed()), (1, 0, 1));
    osis::internals::meet(&db, &other, other.actor()).unwrap();
    assert_eq!((known.calls(&db), known.read(|r| r.knows(other.actor()).unwrap())), (1, true));
    links.calls(&db);
    listed();
    c.advance(6_000);
    db.engine(|e| e.tick()).unwrap();
    assert_eq!((links.calls(&db), listed()), (1, 0), "it ended");
}

// notes/listeners.md Principle, spec/sync-transport.md §6 (A client's roles): a watch on a handle acting as a thing's client tells
// what that one reads and nothing else: of a thing it may not read, nothing.
#[test]
fn a_watch_reads_as_its_handle() {
    let db = pumped(0);
    let (seen, hid) = (thing(&db), thing(&db));
    let (client, _) = crate::common::client(&db, db.node_root(), None).unwrap();
    let (other, _) = crate::common::client(&db, db.node_root(), None).unwrap();
    db.set_role(seen, client, full(Role::Read), Default::default()).unwrap();
    for t in [seen, hid] {
        keep_day(&db, t, &["t:x.0"]);
    }
    let a = db.acting_as(client);
    type What = fn(&Reads, Tid) -> String;
    let all: [What; 5] = [
        |r, t| format!("{:?}", r.at(t, untyped("t:x.0")).get()),
        |r, t| format!("{:?}", r.at(t, untyped("t:x.0")).path::<Value>(osis::Path::root()).get()),
        |r, t| format!("{:?}", r.aspects(t)),
        |r, t| format!("{:?}", r.at(t, osis::core::GRANTS).get()),
        |r, t| format!("{:?}", r.history(&Scope::Thing(t), Start::Newest, 9).map(|p| p.items)),
    ];
    let ws: Vec<(Tid, What, Told)> = [seen, hid].into_iter().flat_map(|t| all.map(|f| (t, f))).map(|(t, f)| {
        let w = told(&a);
        w.read(|r| f(r, t));
        (t, f, w)
    }).collect();
    for t in [seen, hid] {
        set(&db, t, "t:x.0", 7);
        db.set_role(t, other, full(Role::Read), Default::default()).unwrap();
    }
    for (i, (t, f, w)) in ws.iter().enumerate() {
        assert_eq!(w.calls(&db), usize::from(*t == seen), "{i}");
        assert_eq!(w.read(|r| f(r, *t)), f(&a, *t));
        assert!(*t == seen || f(&a, *t) != f(&db, *t), "the node reads it otherwise: the case is reached");
    }
}

// `role_on` has no address of its own: it hears every change of grants and keys, and tells on a
// changed answer only.
#[test]
fn role_on_hears_roles_and_compares() {
    let (a, b, _) = shared();
    let t = a.commit_with(|w| w.create_held()).unwrap();
    let w = told(&b);
    assert_eq!(w.read(|r| r.role(t).unwrap()), None);
    a.commit_set(t, untyped("t:a.0"), &Value::Int(1)).unwrap();
    deliver(&a, &b);
    assert_eq!(w.calls(&b), 1, "the thing's roles arrived");
    assert!(w.read(|r| r.role(t).unwrap()).is_some());
    let other = a.commit_with(|w| w.create_held()).unwrap();
    deliver(&a, &b);
    b.settle().unwrap();
    let _ = other;
    assert_eq!(w.calls(&b), 0, "another thing's grants: the answer here is unchanged");
}

// spec/actors.md §9, notes/listeners.md Principle: an actor that expires ends the roles held through it with no
// commit; a watch of `role_on` or `actors` hears it then (the node wakes at that time), with nothing before it.
#[test]
fn an_actor_expiring_ends_the_roles_read_through_it() {
    let c = clock();
    let net = osis::internals::ManualNet::new(c.clone());
    // the hold is written before bob holds g's record: told not held at once (spec/sync-set.md
    // §2 Not held); the role gone: the node lost access
    net.expect(|_, k| [osis::internals::core_types::NotificationKind::NotHeld, osis::internals::core_types::NotificationKind::LostAccess].contains(&k.kind));
    let mut o = cfg(2, MemStore::new(), &c);
    o.knobs.pump = true;
    o.knobs.net = Some(net.clone());
    let bob = osis::internals::create(o).unwrap();
    let alice = osis::internals::create(cfg(1, MemStore::new(), &c)).unwrap();
    deliver(&bob, &alice);
    let g = thing(&alice);
    let (brief, actor) = crate::common::expiring_actor(&alice, 60_000);
    alice.set_role(brief, bob.actor(), crate::common::full(Role::Read), Default::default()).unwrap();
    alice.set_role(g, actor, crate::common::full(Role::Read), Default::default()).unwrap();
    { let mut w = bob.write(); w.at(bob.node_root(), osis::core::HOLDS).add(&osis::Strong(g)).unwrap(); w.commit().unwrap(); }
    deliver(&alice, &bob);
    crate::common::told(&alice, &bob, g);
    { let mut w = bob.write(); w.at(bob.node_root(), osis::core::HOLDS).add(&osis::Strong(brief)).unwrap(); w.commit().unwrap(); }
    crate::common::told(&alice, &bob, brief);
    deliver(&alice, &bob);
    let (roles, actors) = (told(&bob), told(&bob));
    assert_eq!(roles.read(|r| r.role(g).unwrap()), Some(Role::Read));
    assert!(actors.read(|r| r.actors(brief).unwrap()).contains(&actor));
    net.advance(30_000);
    assert_eq!((roles.calls(&bob), actors.calls(&bob)), (0, 0), "nothing ended yet");
    net.advance(60_000);
    assert_eq!((roles.calls(&bob), actors.calls(&bob)), (1, 1), "it expired");
    assert_eq!(roles.read(|r| r.role(g).unwrap()), None);
    assert!(actors.read(|r| r.actors(brief).unwrap()).is_empty());
}

// notes/engine-refs.md: a page of backlinks hears a reference to its thing appear, and
// nothing of a reference to another.
#[test]
fn backlinks_hear_their_thing() {
    let db = pumped(14);
    let (a, x, y) = (thing(&db), thing(&db), thing(&db));
    let w = told(&db);
    assert!(w.read(|r| r.backlinks(x, None, None, usize::MAX).unwrap()).items.iter().all(|b| b.thing == crate::common::home(&db)), "the account's strong alone");
    db.commit_with(|w| w.at(a, untyped("t:a.0")).set(&Value::Weak(y))).unwrap();
    assert_eq!(w.calls(&db), 0);
    db.commit_with(|w| w.at(a, untyped("t:b.0")).set(&Value::Weak(x))).unwrap();
    assert_eq!(w.calls(&db), 1);
}

// notes/engine-refs.md: a page of one aspect's backlinks reads that aspect's alone and
// hears nothing of a reference to its thing on another aspect.
#[test]
fn backlinks_of_an_aspect_hear_that_aspect() {
    let db = pumped(15);
    let (a, x) = (thing(&db), thing(&db));
    let on = ak("t:b.0");
    let w = told(&db);
    assert!(w.read(|r| r.backlinks(x, Some(&on), None, usize::MAX).unwrap()).items.is_empty());
    db.commit_with(|w| w.at(a, untyped("t:a.0")).set(&Value::Weak(x))).unwrap();
    assert_eq!(w.calls(&db), 0, "another aspect's reference");
    assert!(db.backlinks(x, Some(&on), None, usize::MAX).unwrap().items.is_empty());
    db.commit_with(|w| w.at(a, untyped("t:b.0")).set(&Value::Weak(x))).unwrap();
    assert_eq!(w.calls(&db), 1);
    let page = db.backlinks(x, Some(&on), None, usize::MAX).unwrap();
    assert_eq!(page.items.iter().map(|b| (b.thing, b.aspect.as_str())).collect::<Vec<_>>(), vec![(a, "t:b.0")]);
    assert_eq!(db.backlinks(x, None, None, usize::MAX).unwrap().items.iter().filter(|b| b.thing == a).count(), 2, "every aspect's");
}

// notes/committed-views.md: a watch's read waits for no writer, and what a writer did meanwhile, which the read does not
// show, is told
#[test]
fn a_read_beside_a_writer_misses_nothing() {
    let db = pumped(0);
    let t = thing(&db);
    set(&db, t, "t:a.0", 1);
    let w = told(&db);
    db.engine(|e| {
        let mut m = osis_engine::Mutation::new();
        m.set(t, &untyped("t:a.0"), &Value::Int(2)).unwrap();
        e.write(m).unwrap();
        let got = std::thread::scope(|s| s.spawn(|| w.read(|r| get(r, t, "t:a.0"))).join().unwrap());
        assert_eq!(got, Some(Value::Int(1)), "as the writer last left it");
    });
    assert_eq!(w.calls(&db), 1);
    assert_eq!(w.read(|r| get(r, t, "t:a.0")), Some(Value::Int(2)));
    assert_eq!(w.calls(&db), 0);
}

// notes/committed-views.md, Time: a read past an end the writer has not acted on waits until it has
#[test]
fn a_read_past_an_end_waits_for_a_busy_writer() {
    let c = clock();
    let db = pumped_at(0, &c);
    let t = thing(&db);
    db.commit_with(|w| w.at(t, untyped("t:a.0")).ends(Some(osis::Time(T0 + 1000))).set(&Value::Int(1))).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::scope(|s| {
        let read = db.engine(|_| {
            c.advance(2000);
            let read = s.spawn(|| {
                tx.send(()).unwrap();
                db.at(t, untyped("t:a.0")).get().unwrap()
            });
            rx.recv().unwrap();
            // time for a read that does not wait to answer
            std::thread::sleep(Duration::from_millis(50));
            read
        });
        assert_eq!(read.join().unwrap(), None);
    });
}

// spec/history.md §13 listing: a page hears a commit it lists (and none elsewhere).
#[test]
fn a_page_of_commits_hears_the_address() {
    let db = pumped(0);
    let (a, b) = (thing(&db), thing(&db));
    keep_day(&db, a, &["t:a.0"]);
    db.settle().unwrap();
    let w = told(&db);
    w.read(|r| r.history(&Scope::Thing(a), Start::Newest, 8).unwrap());
    set(&db, b, "t:a.0", 1);
    assert_eq!(w.calls(&db), 0);
    set(&db, a, "t:a.0", 1);
    assert_eq!(w.calls(&db), 1);
}

// the history of one commit hears that commit alone: another write at its
// address leaves it be, a purge of it is heard (a quote moves with its message only).
#[test]
fn a_commit_read_hears_its_commit_alone() {
    let db = pumped(0);
    let t = thing(&db);
    keep_day(&db, t, &["t:k.0"]);
    let k = crate::common::of(&ak("t:k.0"));
    let c = commit_with(&db, |w| w.at(t, k.clone()).set(&Value::Int(1)));
    db.settle().unwrap();
    let w = told(&db);
    assert!(w.read(|r| commit(r, c).is_some()));
    db.commit_set(t, k.clone(), &Value::Int(2)).unwrap();
    assert_eq!(w.calls(&db), 0, "another commit there");
    db.commit_with(|w| w.at(t, k.clone()).purge(osis::Purge::Commit(c))).unwrap();
    assert_eq!(w.calls(&db), 1, "it, purged");
}

// A reading that reads one address twice is what a harness finds through `read_counts`; each is one read.
#[test]
fn read_counts_say_what_a_reading_read_twice() {
    let db = pumped(0);
    let t = thing(&db);
    let w = told(&db);
    costs::take();
    w.read(|r| (get(r, t, "t:a.0"), get(r, t, "t:a.0"), get(r, t, "t:b.0")));
    assert_eq!(count(&costs::take(), "read: engine"), 3);
    let by = |k: &str| osis::internals::read_counts(&w.0).into_iter().find(|(a, _)| a.contains(k)).map(|x| x.1);
    assert_eq!((by("t:a.0"), by("t:b.0")), (Some(2), Some(1)));
    w.read(|r| get(r, t, "t:a.0"));
    assert_eq!((by("t:a.0"), by("t:b.0")), (Some(1), None));
}

// a watch of `role_on` or `actors` reads again only when what it read
// moved. At n and 10n things read, a grant on another thing reads none of them
// again.
#[test]
fn role_reads_follow_their_thing_at_n_and_10n() {
    let other = db(9);
    let cost = |n: usize| {
        let a = pumped(0);
        // the delivery's pass ends as it returns: what it brought that nothing needs (the other's
        // profile) goes before the measure
        deliver(&other, &a);
        let ts: Vec<Tid> = (0..n).map(|_| thing(&a)).collect();
        let x = thing(&a);
        let w = told(&a);
        w.read(|r| for t in &ts {
            assert_eq!(r.role(*t).unwrap(), Some(Role::Admin));
            assert!(r.actors(*t).unwrap().is_empty());
        });
        a.settle().unwrap();
        costs::take();
        a.set_role(x, other.actor(), crate::common::full(Role::Read), Default::default()).unwrap();
        a.settle().unwrap();
        let cs = costs::take();
        assert_eq!(w.calls(&a), 0, "their answers stand");
        (count(&cs, "watch: dispatched"), count(&cs, "watch: follows"))
    };
    assert_eq!(cost(10), cost(100));
}

// notes/notifications.md, Who reads them: malformed data from a peer is a `refused`
// notification, heard by an ordinary `on_fire` on the node root, never an error the app must
// handle beyond the ingest call.
#[test]
fn a_malformed_commit_is_a_refused_notification() {
    let db = db(0);
    let (tx, rx) = channel();
    let node = db.node_root();
    let _s = db.on_fire(node, osis::core::NOTIFICATION, move |c| tx.send(c).unwrap());
    let _ = db.engine(|e| e.ingest(&[0xff, 0x00, 0x01], Vec::new()));
    let c = recv(&rx).unwrap();
    let osis::Body::Value(Some(n)) = c.at(node, osis::core::NOTIFICATION).unwrap().body else { panic!("held") };
    assert!(n.kind == Some(osis::core::NotificationKind::Refused) && n.message.contains("malformed"), "{n:?}");
    assert_eq!((n.count, c.author), (1, db.actor()), "fired by the node");
}

// promise: nothing-discarded
// spec/versioning.md §2: a commit from a newer format version waits here as parked, and the app
// hears so once (a `parked` notification, naming the commit): an update may read it. Receiving it again
// tells nothing new.
#[test]
fn a_parked_commit_is_told_once() {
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
    let r = b.engine(|e| e.ingest(&bytes, pk.blobs.clone()).unwrap());
    let osis::internals::engine::Ingested::Parked(id) = r else { panic!("{r:?}") };
    b.engine(|e| e.ingest(&bytes, pk.blobs.clone()).unwrap());
    b.engine(|e| e.reexamine().unwrap());
    let parked: Vec<_> = notified(&b).into_iter().filter_map(|(k, n)| (k.kind == osis::core::NotificationKind::Parked).then_some((k.commit, n))).collect();
    assert_eq!(parked, vec![(Some(id), 1)], "told once");
}

// notes/listeners.md Principle (a watch reads as its handle), spec/actors.md §9: an expiry that ends only an
// acting thing's way to a thing (through `brief` and `grp`, an actor on the thing, at a node that
// reads both but administers neither, so no commit on either follows) is told to that
// client's grants watch at its time. Invariant: the node's own watch hears nothing (its view did
// not move). Differential: the client's last word equals its handle's read, which then differs
// from the node's. Inputs: alice grants the thing and `grp`; bob's clock passes.
#[test]
fn an_expiry_ending_a_clients_way_in_tells_its_grants_watch() {
    let c = clock();
    let net = osis::internals::ManualNet::new(c.clone());
    // its strongs are written before it holds what they name
    net.expect(|_, k| k.kind == osis::internals::core_types::NotificationKind::NotHeld);
    let mut o = cfg(2, MemStore::new(), &c);
    o.knobs.net = Some(net.clone());
    let bob = osis::internals::create(o).unwrap();
    let alice = osis::internals::create(cfg(1, MemStore::new(), &c)).unwrap();
    let (client, _) = crate::common::client(&bob, bob.node_root(), None).unwrap();
    osis::internals::meet(&alice, &bob, client).unwrap();
    deliver(&bob, &alice);
    let (grp, t) = (thing(&alice), thing(&alice));
    let (brief, as_brief) = crate::common::expiring_actor(&alice, 60_000);
    // bob reads both itself: the node's view stays
    for x in [grp, t] {
        alice.set_role(x, bob.actor(), crate::common::full(Role::Read), Default::default()).unwrap();
    }
    let as_grp = alice.make_actor(grp).unwrap();
    alice.set_role(brief, client, crate::common::full(Role::Read), Default::default()).unwrap();
    alice.set_role(grp, as_brief, crate::common::full(Role::Read), Default::default()).unwrap();
    alice.set_role(t, as_grp, crate::common::full(Role::Read), Default::default()).unwrap();
    deliver(&alice, &bob);
    for x in [brief, grp, t] {
        { let mut w = bob.write(); w.at(bob.node_root(), osis::core::HOLDS).add(&osis::Strong(x)).unwrap(); w.commit().unwrap(); }
        crate::common::told(&alice, &bob, x);
    }
    deliver(&alice, &bob);
    let a = bob.acting_as(client);
    assert!(a.grants(t).unwrap().contains_key(&as_grp), "the client reads t's grants through brief and grp");
    let ((_a, arx), (_n, nrx)) = (follow(&a, move |r| r.at(t, osis::core::GRANTS).get().unwrap().unwrap_or_default()), follow(&bob, move |r| r.at(t, osis::core::GRANTS).get()));
    bob.settle().unwrap();
    assert_eq!((arx.try_iter().count(), nrx.try_iter().count()), (1, 1));
    net.advance(90_000);
    bob.settle().unwrap();
    assert!(a.grants(t).unwrap().is_empty() && !bob.grants(t).unwrap().is_empty(), "the case is reached");
    assert_eq!(arx.try_iter().last(), Some(a.grants(t).unwrap()), "the client's watch heard the grants hidden");
    assert_eq!(nrx.try_iter().count(), 0, "the node's view did not move");
}
