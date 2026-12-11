#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! Notifications (notes/notifications-design.md): fires of `notification~0` on the node thing,
//! by the node, kept as its setting says, coalesced per (kind, subject).

use crate::common::*;
use osis::core::{NOTIFICATION, NotificationKind as K, StoreReport};
use osis::internals::Internals as _;
use osis::internals::engine::events::notices::{FIRST_EDIT_MS, SUBJECTS};
use osis::{CommitFrom, CommitQuery, Osis, Tid, Value};

/// Every notification fire on `db`'s node thing with its edits: (fires, edits).
fn commits(db: &Osis) -> (usize, usize) {
    db.engine(|_| ());
    let node = db.node();
    let q = CommitQuery { from: CommitFrom::Oldest, ..Default::default() };
    let fires = db.at(node, NOTIFICATION).fired(&q).unwrap().commits;
    // a fire's versions list it too
    let versions: usize = fires.iter().map(|c| db.at(node, NOTIFICATION).versions(c.stamp.id, &q).unwrap().commits.len()).sum();
    (fires.len(), versions - fires.len())
}

/// A typed read of `t`'s string as an int: a `mismatch` noted.
fn mistyped_read(db: &Osis, t: Tid) {
    assert_eq!(db.at(t, untyped("t:x.0")).path(osis::p![]).get::<i64>().unwrap(), None);
}

// notes/notifications-design.md, Coalescing and the bound: a flood of k occurrences from s
// subjects is at most SUBJECTS reports and one overflow report per kind, each a fire and its
// edits at doubling intervals: the commits depend on neither k nor s, the counts are exact.
#[test]
fn a_flood_is_bounded_commits_with_exact_counts() {
    let c = clock();
    let db = osis::internals::create(cfg(0, osis::MemStore::new(), &c)).unwrap();
    let s = SUBJECTS + 4;
    let things: Vec<Tid> = (0..s).map(|_| db.commit_with(|w| {
        let t = w.create_held()?;
        w.at(t, untyped("t:x.0")).set(&Value::Str("not an int".into()))?;
        Ok(t)
    }).unwrap()).collect();
    let flood = |rounds: usize| {
        for _ in 0..rounds {
            for t in &things {
                mistyped_read(&db, *t);
            }
        }
    };
    flood(5);
    let mismatches = |db: &Osis| -> Vec<u64> { notified(db).into_iter().filter(|(k, _)| matches!(k, K::Mismatch(_))).map(|(_, n)| n).collect() };
    assert_eq!(mismatches(&db).len(), SUBJECTS + 1, "SUBJECTS reports and an overflow");
    assert_eq!(commits(&db), (SUBJECTS + 1, 0), "one fire each, whatever the flood");
    flood(20);
    assert_eq!(commits(&db), (SUBJECTS + 1, 0), "nothing more before the interval");
    // past it, one edit per report, carrying every occurrence
    c.advance(FIRST_EDIT_MS);
    assert_eq!(commits(&db), (SUBJECTS + 1, SUBJECTS + 1), "one edit each");
    assert_eq!(mismatches(&db).iter().sum::<u64>(), (25 * s) as u64, "every occurrence counted");
    // the interval doubled: past the first one again, nothing new
    c.advance(FIRST_EDIT_MS);
    flood(50);
    assert_eq!(commits(&db), (SUBJECTS + 1, SUBJECTS + 1));
}

// notes/notifications-design.md, Writing: a clean close writes every count not yet written,
// though its edit was not due yet
#[test]
fn a_clean_close_writes_the_last_counts() {
    let c = clock();
    let store = osis::MemStore::new();
    let db = osis::internals::create(cfg(0, store.clone(), &c)).unwrap();
    let t = db.commit_with(|w| {
        let t = w.create_held()?;
        w.at(t, untyped("t:x.0")).set(&Value::Str("x".into()))?;
        Ok(t)
    }).unwrap();
    for _ in 0..3 {
        mistyped_read(&db, t);
    }
    assert_eq!(db.close().unwrap(), osis::Close::Closed);
    let db = osis::internals::open(cfg(1, store, &c)).unwrap();
    let n: Vec<u64> = notified(&db).into_iter().filter(|(k, _)| matches!(k, K::Mismatch(_))).map(|(_, n)| n).collect();
    assert_eq!(n, vec![3]);
}

// notes/notifications-design.md, Failed store: a failed durable write closes the node and
// writes nothing; the next open tells that the last session ended without closing. A clean
// close leaves nothing to tell.
#[test]
fn a_session_ended_without_closing_is_told_at_the_next_open() {
    use osis::internals::{Fault, Faults};
    let unclosed = |db: &Osis| notified(db).iter().filter(|(k, _)| matches!(k, K::Store(x) if x.reason == StoreReport::Unclosed)).count();
    let faults = Faults::new();
    let store = osis::internals::faulty_store(faults.clone());
    let c = clock();
    let db = osis::internals::create(cfg(0, store.clone(), &c)).unwrap();
    let t = db.commit_with(|w| w.create_held()).unwrap();
    assert_eq!(db.close().unwrap(), osis::Close::Closed);
    let db = osis::internals::open(cfg(1, store.clone(), &c)).unwrap();
    assert_eq!(unclosed(&db), 0, "closed cleanly");
    faults.at(0, Fault::Fail);
    assert!(db.commit_set(t, untyped("t:x.0"), &Value::Int(1)).is_err());
    faults.revive();
    assert_eq!(db.close().unwrap(), osis::Close::Closed);
    osis::internals::power_cut(&store);
    let db = osis::internals::open(cfg(2, store, &c)).unwrap();
    assert_eq!(unclosed(&db), 1, "the failed session told");
}

// notes/notifications-design.md, Writing: the node thing keeps its notifications as its
// setting says, written at first start; a setting keeping none turns them off (a writer writes
// no fire its setting would not keep, spec/history.md §7).
#[test]
fn the_node_things_setting_keeps_notifications_or_turns_them_off() {
    let db = db(0);
    let node = db.node();
    let set = db.at(node, osis::core::RETENTION).get().unwrap().unwrap();
    assert!(set.rules.get(&NOTIFICATION.name()).and_then(|e| e.history).is_some(), "kept from the first start");
    let t = db.commit_with(|w| {
        let t = w.create_held()?;
        w.at(t, untyped("t:x.0")).set(&Value::Str("x".into()))?;
        Ok(t)
    }).unwrap();
    mistyped_read(&db, t);
    let told = |db: &Osis, x: Tid| notified(db).iter().any(|(k, _)| matches!(k, K::Mismatch(m) if m.thing.0 == x));
    assert!(told(&db, t));
    db.commit_with(|w| w.at(node, osis::core::RETENTION).set(&Default::default())).unwrap();
    let t2 = db.commit_with(|w| {
        let t = w.create_held()?;
        w.at(t, untyped("t:x.0")).set(&Value::Str("x".into()))?;
        Ok(t)
    }).unwrap();
    mistyped_read(&db, t2);
    assert!(!told(&db, t2), "none written");
}

// notes/notifications-design.md, Kinds: a kind another build writes and this one does not know
// (a thin client of a newer node reads the node's fires with its own build's key) reads with
// `kind: None`, its message, details and count still read. A node never stores one: a core
// aspect holds only what its build's core type takes.
#[test]
fn an_unknown_kind_still_reads_as_text() {
    use osis::internals::schema::RawKey as _;
    let raw = Value::Map(osis::internals::base::ValueMap::from([
        (Value::Int(0), Value::Enum(9_999, Some(Box::new(Value::Map(Default::default()))))),
        (Value::Int(1), Value::Str("something new happened".into())),
        (Value::Int(2), Value::Str("the details".into())),
        (Value::Int(3), Value::Int(2)),
        (Value::Int(4), Value::Int(1)),
        (Value::Int(5), Value::Int(2)),
    ]));
    let n = NOTIFICATION.decode(&raw).unwrap();
    assert_eq!((n.kind, n.message.as_str(), n.details.as_str(), n.count), (None, "something new happened", "the details", 2));
    let db = db(0);
    let node = db.node();
    assert!(db.commit_with(|w| w.at(node, untyped("notification~0")).fire(&raw)).is_err(), "not stored");
}
