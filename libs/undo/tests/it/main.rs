//! Undo and redo at the osis API (notes/undo.md): the last act first, remembered or from history, and never an older one.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use osis::core::{HOLDS, RETENTION, RetentionEntry, RetentionSetting};
use osis::internals::ManualClock;
use osis::{Ak, CommitId, DynamicAspectKey, Error, History, MemStore, Osis, Store, Strong, Tid, Time, Value};
use osis_undo::{On, Undo};
use std::sync::Arc;
use std::time::Duration;

const DAY: u64 = 86_400_000;

/// A node over `store`, its clock at the time, as the crate tells what history still has by it.
fn node(store: &MemStore, open: bool) -> (Osis, Arc<ManualClock>) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    let clock = Arc::new(ManualClock::new(Time(now)));
    let mut o = osis::internals::Opening::at(Store::Memory(store.clone()));
    o.app.internals.clock = Some(clock.clone());
    (if open { osis::internals::open(o) } else { osis::internals::create(o) }.unwrap(), clock)
}

fn ak(k: &str) -> Ak {
    Ak::new(k).unwrap()
}

fn key(k: &str) -> DynamicAspectKey {
    DynamicAspectKey::untyped(ak(k))
}

fn day() -> RetentionEntry {
    RetentionEntry { history: Some(History::AfterReplaced(Duration::from_millis(DAY))), ..Default::default() }
}

/// A thing that keeps every aspect a day, but `t:none.0` and `none`.
fn thing(db: &Osis, u: &Undo, none: &[&str]) -> Tid {
    let mut w = u.write(db);
    let t = w.create(db.author(), None).unwrap();
    let rules = none.iter().map(|k| (ak(k), RetentionEntry::default())).collect();
    w.at(t, RETENTION).set(&RetentionSetting { rules, default: Some(day()), ..Default::default() }).unwrap();
    w.at(db.node_root(), HOLDS).add(&Strong(t)).unwrap();
    w.commit().unwrap();
    t
}

fn set(db: &Osis, u: &Undo, t: Tid, k: &str, v: i64) -> CommitId {
    let mut w = u.write(db);
    w.at(t, key(k)).set(&Value::Int(v)).unwrap();
    w.commit().unwrap().unwrap()
}

fn get(db: &Osis, t: Tid, k: &str) -> Option<i64> {
    db.at(t, key(k)).get().unwrap().map(|v| if let Value::Int(n) = v { n } else { panic!("{v:?}") })
}

/// Undo and redo walk back and forth over what was done on one aspect, the same where it is remembered as where only history
/// tells it; the making of the thing is never taken back.
#[test]
fn undo_and_redo_walk_the_acts() {
    for remembered in [true, false] {
        let (db, _) = node(&MemStore::new(), false);
        let first = Undo::default();
        let t = thing(&db, &first, &[]);
        set(&db, &first, t, "t:x.0", 1);
        set(&db, &first, t, "t:x.0", 2);
        // where it is not remembered, each step is by an app begun anew
        let u = || if remembered { first.clone() } else { Undo::default() };
        for on in [On::Aspect(t, ak("t:x.0")), On::Thing(t)] {
            let step = |redo: bool| if redo { u().redo(&db, &on) } else { u().undo(&db, &on) }.unwrap().map(|_| get(&db, t, "t:x.0"));
            assert_eq!(step(true), None, "nothing undone yet");
            let walk = [(false, Some(1)), (true, Some(2)), (false, Some(1)), (false, None), (true, Some(1)), (true, Some(2)), (false, Some(1)), (false, None)];
            for (redo, now) in walk {
                assert_eq!(step(redo), Some(now), "{on:?}, redo {redo}, remembered {remembered}");
            }
            assert!(!u().can_undo(&db, &db, &on).unwrap());
            assert_eq!(step(false), None, "the thing stays");
            assert!(!db.aspects(t).unwrap().is_empty());
            step(true);
            step(true);
            assert_eq!(step(true), None);
        }
        // a new act ends redo
        u().undo(&db, &On::Thing(t)).unwrap().unwrap();
        set(&db, &u(), t, "t:y.0", 5);
        assert_eq!(u().redo(&db, &On::Thing(t)), Ok(None), "remembered {remembered}");
        assert!(u().redo(&db, &On::Aspect(t, ak("t:x.0"))).unwrap().is_some(), "another aspect's act is none here");
    }
}

/// The last act was on an aspect that keeps no history: Undo of the thing is refused and takes back no older one, whether
/// the act is remembered or only its thing's setting tells that one may be hidden. On an aspect that is kept it goes on.
#[test]
fn an_act_without_history_hides_no_older_one() {
    let (db, _) = node(&MemStore::new(), false);
    let u = Undo::default();
    let t = thing(&db, &u, &["t:none.0"]);
    set(&db, &u, t, "t:x.0", 1);
    assert_eq!(Undo::default().undo(&db, &On::Thing(t)), Err(Error::NotUndoable), "one may be hidden");
    assert!(u.can_undo(&db, &db, &On::Thing(t)).unwrap(), "remembered: none is");
    set(&db, &u, t, "t:none.0", 1);
    for u in [&u, &Undo::default()] {
        assert_eq!(u.undo(&db, &On::Thing(t)), Err(Error::NotUndoable));
        assert_eq!(u.can_undo(&db, &db, &On::Thing(t)), Err(Error::NotUndoable));
    }
    assert_eq!((get(&db, t, "t:x.0"), get(&db, t, "t:none.0")), (Some(1), Some(1)));
    assert!(Undo::default().undo(&db, &On::Aspect(t, ak("t:x.0"))).unwrap().is_some());
}

/// What history no longer tells is not guessed: an act older than what a thing keeps may hide a newer one that was
/// replaced and is gone, and one older than the thing's setting one that was never kept.
#[test]
fn an_act_past_what_is_kept_is_not_taken_for_the_last() {
    let store = MemStore::new();
    let (db, clock) = node(&store, false);
    let u = Undo::default();
    let t = thing(&db, &u, &[]);
    // as if two days ago: the store's clock runs on, this crate's does not
    set(&db, &u, t, "t:x.0", 1);
    let mut w = db.write();
    w.at(t, RETENTION).set(&RetentionSetting { default: Some(RetentionEntry { history: Some(History::AfterReplaced(Duration::from_secs(1))), ..Default::default() }), ..Default::default() }).unwrap();
    clock.advance(1);
    w.commit().unwrap();
    assert_eq!(Undo::default().undo(&db, &On::Thing(t)), Err(Error::NotUndoable), "the setting is newer");
    assert!(Undo::default().can_undo(&db, &db, &On::Aspect(t, ak("t:x.0"))).unwrap(), "of one aspect it says all");
    std::thread::sleep(Duration::from_millis(1_100));
    assert_eq!(Undo::default().undo(&db, &On::Aspect(t, ak("t:x.0"))), Err(Error::NotUndoable), "older than what is kept");
    assert_eq!(get(&db, t, "t:x.0"), Some(1));
    assert!(u.undo(&db, &On::Aspect(t, ak("t:x.0"))).unwrap().is_some(), "remembered: it is the last");
}

/// An app begun again undoes what it did before, and not what somebody else did since.
#[test]
fn undo_goes_on_after_a_restart() {
    let store = MemStore::new();
    let (db, _) = node(&store, false);
    let u = Undo::default();
    let t = thing(&db, &u, &[]);
    for v in [1, 2] {
        set(&db, &u, t, "t:x.0", v);
    }
    assert_eq!(db.close().unwrap(), osis::Close::Closed);
    let (db, _) = node(&store, true);
    let u = Undo::default();
    set(&db, &u, t, "t:y.0", 7);
    let on = On::Thing(t);
    let all: Vec<_> = (0..4).map(|_| u.undo(&db, &on).unwrap().map(|_| (get(&db, t, "t:x.0"), get(&db, t, "t:y.0")))).collect();
    assert_eq!(all, [Some((Some(2), None)), Some((Some(1), None)), Some((None, None)), None]);
}

/// A watch of `can_undo` is called as the answer changes, and finds the act its commit was.
#[test]
fn can_undo_is_watched() {
    let (db, _) = node(&MemStore::new(), false);
    let u = Undo::default();
    let t = thing(&db, &u, &[]);
    let (tx, rx) = std::sync::mpsc::channel();
    let (db2, u2) = (db.clone(), u.clone());
    let _w = db.watch(move |w| {
        let _ = tx.send(w.read(|r| u2.can_undo(&db2, r, &On::Thing(t))));
    });
    let last = || {
        db.settle().unwrap();
        rx.try_iter().last()
    };
    assert_eq!(last(), Some(Ok(false)));
    set(&db, &u, t, "t:x.0", 1);
    assert_eq!(last(), Some(Ok(true)));
    u.undo(&db, &On::Thing(t)).unwrap();
    assert_eq!(last(), Some(Ok(false)));
}

/// What a client of the node wrote is the client's to undo and not the node's, and the other way round.
#[test]
fn a_clients_acts_are_its_own() {
    use osis::internals::Internals as _;
    let (db, _) = node(&MemStore::new(), false);
    let t = thing(&db, &Undo::default(), &[]);
    let (client, _) = db.add_client(db.node_root(), None).unwrap();
    db.set_role(t, client, Some(osis::Grant { role: osis::Role::Write, may_grant: false, history: true }), Default::default()).unwrap();
    let cl = db.acting_as(client);
    let on = On::Aspect(t, ak("t:x.0"));
    set(&db, &Undo::default(), t, "t:x.0", 1);
    assert_eq!(Undo::default().undo(&cl, &on), Ok(None));
    set(&cl, &Undo::default(), t, "t:x.0", 2);
    assert_eq!(Undo::default().undo(&db, &on), Err(Error::NotUndoable), "its own, written over, and not the client's");
    assert!(Undo::default().undo(&cl, &on).unwrap().is_some());
    assert_eq!(get(&db, t, "t:x.0"), Some(1));
}
