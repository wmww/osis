//! Undo and redo at the osis API (notes/undo.md): the last act first, remembered or from history, and never an older one.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use osis::core::{HOLDS, History, RETENTION, RetentionEntry, RetentionSetting};
use osis::internals::ManualClock;
use osis::{Ak, CommitId, Error, Osis, Scope, Strong, Tid, Time, Value};
use osis::internals::MemStore;
use osis_undo::Undo;
use std::sync::Arc;
use std::time::Duration;

const DAY: u64 = 86_400_000;

/// A node over `store`.
fn node(store: &MemStore, open: bool) -> (Osis, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::new(Time(1_800_000_000_000)));
    let mut o = osis::internals::Opening::new(osis::internals::Place::Memory(store.clone()), None);
    o.knobs.clock = Some(clock.clone());
    (if open { osis::internals::open(o) } else { osis::internals::create(o) }.unwrap(), clock)
}

fn ak(k: &str) -> Ak {
    Ak::new(k).unwrap()
}

fn key(k: &str) -> osis::Aspect<Value> {
    osis::internals::untyped(k)
}

fn day() -> RetentionEntry {
    RetentionEntry { history: Some(History::AfterReplaced(Duration::from_millis(DAY))), ..Default::default() }
}

/// A thing that keeps every aspect a day, but `t:none.0` and `none`.
fn thing(db: &Osis, u: &Undo, none: &[&str]) -> Tid {
    let mut w = u.write(db);
    let t = w.create(db.actor(), None).unwrap();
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

fn one(t: Tid, k: &str) -> Scope {
    Scope::Aspects(vec![(t, ak(k))])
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
        for on in [one(t, "t:x.0"), Scope::Thing(t)] {
            let step = |redo: bool| if redo { u().redo(&db, &on) } else { u().undo(&db, &on) }.unwrap().map(|_| get(&db, t, "t:x.0"));
            assert_eq!(step(true), None, "nothing undone yet");
            let walk = [(false, Some(1)), (true, Some(2)), (false, Some(1)), (false, None), (true, Some(1)), (true, Some(2)), (false, Some(1)), (false, None)];
            for (redo, now) in walk {
                assert_eq!(step(redo), Some(now), "{on:?}, redo {redo}, remembered {remembered}");
            }
            assert_eq!(u().next(&db, &db, &on, false), Ok(None));
            assert_eq!(step(false), None, "the thing stays");
            assert!(!db.aspects(t).unwrap().is_empty());
            step(true);
            step(true);
            assert_eq!(step(true), None);
        }
        // a new act ends redo
        u().undo(&db, &Scope::Thing(t)).unwrap().unwrap();
        set(&db, &u(), t, "t:y.0", 5);
        assert_eq!(u().redo(&db, &Scope::Thing(t)), Ok(None), "remembered {remembered}");
        assert!(u().redo(&db, &one(t, "t:x.0")).unwrap().is_some(), "another aspect's act is none here");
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
    assert_eq!(Undo::default().undo(&db, &Scope::Thing(t)), Err(Error::NotUndoable), "one may be hidden");
    assert!(u.next(&db, &db, &Scope::Thing(t), false).unwrap().is_some(), "remembered: none is");
    set(&db, &u, t, "t:none.0", 1);
    for u in [&u, &Undo::default()] {
        assert_eq!(u.undo(&db, &Scope::Thing(t)), Err(Error::NotUndoable));
        assert_eq!(u.next(&db, &db, &Scope::Thing(t), false), Err(Error::NotUndoable));
    }
    assert_eq!((get(&db, t, "t:x.0"), get(&db, t, "t:none.0")), (Some(1), Some(1)));
    assert!(Undo::default().undo(&db, &one(t, "t:x.0")).unwrap().is_some());
}

/// A client of `db` that may write `t`.
fn other(db: &Osis, t: Tid) -> Osis {
    use osis::internals::Internals as _;
    let (client, _) = osis::internals::client(db, db.node_root(), None).unwrap();
    db.set_role(t, client, Some(osis::Grant { role: osis::Role::Write, may_grant: false, history: true }), Default::default()).unwrap();
    db.acting_as(client)
}

/// An act somebody else wrote over, gone from history since, hides no older one: what took its place tells. By no clock: one
/// that was to go at once is found out too. What somebody else wrote where nothing was hides nothing.
#[test]
fn an_act_gone_from_history_is_not_passed_over() {
    for at_once in [false, true] {
        let (db, clock) = node(&MemStore::new(), false);
        let (u, v) = (Undo::default(), Undo::default());
        let t = thing(&db, &u, &[]);
        let them = other(&db, t);
        // x is kept for good, so that the older act could be taken back
        let mut w = db.write();
        let forever = RetentionEntry { history: Some(History::Forever), ..Default::default() };
        w.at(t, RETENTION).set(&RetentionSetting { rules: [(ak("t:x.0"), forever), (ak("t:z.0"), forever)].into(), default: Some(day()), ..Default::default() }).unwrap();
        w.commit().unwrap();
        set(&db, &u, t, "t:x.0", 1);
        set(&them, &v, t, "t:z.0", 1);
        let undo = || Undo::default().next(&db, &db, &Scope::Thing(t), false);
        assert!(undo().unwrap().is_some(), "nothing of theirs took the place of anything");
        let mut w = u.write(&db);
        w.at(t, key("t:y.0")).purge_on_replace(at_once).set(&Value::Int(2)).unwrap();
        let last = w.commit().unwrap();
        assert_eq!(undo(), Ok(last), "at once {at_once}: {:?}", db.history(&one(t, "t:y.0"), osis::Start::Newest, 9));
        set(&them, &v, t, "t:y.0", 3);
        if !at_once {
            clock.advance(2 * DAY);
            db.status(t).unwrap();
        }
        assert_eq!(db.history(&one(t, "t:y.0"), osis::Start::Newest, 9).unwrap().items.len(), 1, "the act is gone");
        assert_eq!(undo(), Err(Error::NotUndoable), "at once {at_once}");
        assert_eq!(Undo::default().undo(&db, &Scope::Thing(t)), Err(Error::NotUndoable));
        assert_eq!(get(&db, t, "t:x.0"), Some(1));
        assert!(Undo::default().undo(&db, &one(t, "t:x.0")).unwrap().is_some(), "nobody else wrote there");
    }
}

/// An act older than the thing's setting may hide one that was never kept. Of one aspect history says all.
#[test]
fn an_act_older_than_the_setting_is_not_taken_for_the_last() {
    let (db, clock) = node(&MemStore::new(), false);
    let u = Undo::default();
    let t = thing(&db, &u, &[]);
    set(&db, &u, t, "t:x.0", 1);
    let mut w = db.write();
    w.at(t, RETENTION).set(&RetentionSetting { default: Some(RetentionEntry { history: Some(History::Forever), ..Default::default() }), ..Default::default() }).unwrap();
    clock.advance(1);
    w.commit().unwrap();
    assert_eq!(Undo::default().undo(&db, &Scope::Thing(t)), Err(Error::NotUndoable), "the setting is newer");
    assert!(Undo::default().undo(&db, &one(t, "t:x.0")).unwrap().is_some());
}

/// Taking back what somebody else wrote is an act as any, and no undo: Undo takes it back, and redo makes none of it.
#[test]
fn a_revert_of_anothers_commit_is_an_act() {
    let (db, _) = node(&MemStore::new(), false);
    let u = Undo::default();
    let t = thing(&db, &u, &[]);
    let them = other(&db, t);
    set(&db, &u, t, "t:x.0", 1);
    let theirs = set(&them, &Undo::default(), t, "t:y.0", 2);
    let mut w = db.write();
    w.revert(theirs).unwrap();
    w.commit().unwrap();
    assert_eq!(get(&db, t, "t:y.0"), None);
    let on = Scope::Thing(t);
    assert_eq!(Undo::default().redo(&db, &on), Ok(None));
    assert!(Undo::default().undo(&db, &on).unwrap().is_some());
    assert_eq!((get(&db, t, "t:x.0"), get(&db, t, "t:y.0")), (Some(1), Some(2)));
    assert!(Undo::default().redo(&db, &on).unwrap().is_some());
    assert_eq!((get(&db, t, "t:x.0"), get(&db, t, "t:y.0")), (Some(1), None));
}

/// Of several aspects, on different things, the last act on any is taken back.
#[test]
fn undo_over_several_aspects() {
    let (db, _) = node(&MemStore::new(), false);
    for remembered in [true, false] {
        let u = Undo::default();
        let (a, b) = (thing(&db, &u, &[]), thing(&db, &u, &[]));
        set(&db, &u, a, "t:x.0", 1);
        set(&db, &u, b, "t:x.0", 2);
        set(&db, &u, b, "t:y.0", 3);
        let u = if remembered { u } else { Undo::default() };
        let on = Scope::Aspects(vec![(a, ak("t:x.0")), (b, ak("t:x.0"))]);
        let now = || (get(&db, a, "t:x.0"), get(&db, b, "t:x.0"), get(&db, b, "t:y.0"));
        u.undo(&db, &on).unwrap().unwrap();
        assert_eq!(now(), (Some(1), None, Some(3)));
        u.undo(&db, &on).unwrap().unwrap();
        assert_eq!(now(), (None, None, Some(3)));
        u.redo(&db, &on).unwrap().unwrap();
        assert_eq!(now(), (Some(1), None, Some(3)));
    }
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
    db.close();
    let (db, _) = node(&store, true);
    let u = Undo::default();
    set(&db, &u, t, "t:y.0", 7);
    let on = Scope::Thing(t);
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
        let _ = tx.send(w.read(|r| u2.next(&db2, r, &Scope::Thing(t), false).map(|c| c.is_some())));
    });
    let last = || {
        db.settle().unwrap();
        rx.try_iter().last()
    };
    assert_eq!(last(), Some(Ok(false)));
    set(&db, &u, t, "t:x.0", 1);
    assert_eq!(last(), Some(Ok(true)));
    u.undo(&db, &Scope::Thing(t)).unwrap();
    assert_eq!(last(), Some(Ok(false)));
}

/// What a client of the node wrote is the client's to undo and not the node's, and the other way round.
#[test]
fn a_clients_acts_are_its_own() {
    use osis::internals::Internals as _;
    let (db, _) = node(&MemStore::new(), false);
    let t = thing(&db, &Undo::default(), &[]);
    let (client, _) = osis::internals::client(&db, db.node_root(), None).unwrap();
    db.set_role(t, client, Some(osis::Grant { role: osis::Role::Write, may_grant: false, history: true }), Default::default()).unwrap();
    let cl = db.acting_as(client);
    let on = one(t, "t:x.0");
    set(&db, &Undo::default(), t, "t:x.0", 1);
    assert_eq!(Undo::default().undo(&cl, &on), Ok(None));
    set(&cl, &Undo::default(), t, "t:x.0", 2);
    assert_eq!(Undo::default().undo(&db, &on), Err(Error::NotUndoable), "its own, written over, and not the client's");
    assert!(Undo::default().undo(&cl, &on).unwrap().is_some());
    assert_eq!(get(&db, t, "t:x.0"), Some(1));
}

/// A write whose outcome nobody knows may be the last act: nothing older is taken back in its place, until the user did something there again.
#[test]
fn a_write_of_unknown_outcome_is_not_passed_over() {
    use osis::internals::{Fault, Faults};
    let faults = Faults::new();
    let store = osis::internals::faulty_store(faults.clone());
    let (db, _) = node(&store, false);
    let u = Undo::default();
    let t = thing(&db, &u, &[]);
    set(&db, &u, t, "t:x.0", 1);
    set(&db, &u, t, "t:y.0", 1);
    let mut n = 0;
    // the first durable write of a commit that leaves it unknown
    let db = loop {
        faults.at(n, Fault::Unsynced);
        let mut w = u.write(&db);
        w.at(t, key("t:x.0")).set(&Value::Int(2)).unwrap();
        let r = w.commit();
        faults.revive();
        if r == Err(Error::OutcomeUnknown) {
            db.close();
            break node(&store, true).0;
        }
        assert!(r.is_ok(), "{r:?}");
        n += 1;
    };
    assert_eq!(u.undo(&db, &one(t, "t:x.0")), Err(Error::NotUndoable));
    assert_eq!(u.redo(&db, &one(t, "t:x.0")), Err(Error::NotUndoable));
    assert!(u.undo(&db, &one(t, "t:y.0")).unwrap().is_some(), "it was not on that one");
    set(&db, &u, t, "t:x.0", 3);
    assert!(u.undo(&db, &one(t, "t:x.0")).unwrap().is_some());
    assert_eq!(u.undo(&db, &one(t, "t:x.0")), Err(Error::NotUndoable), "then it is the last again");
}
