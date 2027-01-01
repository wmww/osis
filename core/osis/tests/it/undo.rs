//! Undo, redo and revert touch only accessible history (spec/history.md §14,
//! notes/listeners.md): whether an undo works, and what it writes, follows from the
//! history setting and the edit's age alone, durable and ephemeral alike, never from what a node
//! happens to hold.

use osis::internals::CommitRaw as _;
use osis::internals::Internals as _;
use crate::common::*;
use osis::{CommitKind, CommitQuery, DynamicAspectKey, NotUndoableReason, Error, MemStore, Osis, Scope, Value};

/// The aspects: `kept_thing` keeps `KEPT` a day, the others none, durable and ephemeral.
const SCHEMA: &str = "revision 1;
aspect app:k.0: int;
aspect app:n.0: int;
aspect app:l.0: list<int>;
aspect app:m.0: map<string, int>;
aspect app:km.0: map<string, int>;
ephemeral aspect app:ke+.0: int;
ephemeral aspect app:ne+.0: int;
";

const DAY: u64 = 86_400_000;

/// The aspects a `kept_thing`'s setting keeps a day.
const KEPT: [&str; 3] = ["app:k.0", "app:km.0", "app:ke+.0"];

/// A thing whose setting keeps `KEPT` a day.
fn kept_thing(db: &Osis) -> osis::Tid {
    thing_keeping(db, &KEPT.map(|a| (a, crate::common::DAY)))
}

fn setup(seed: u64) -> Osis {
    let db = osis::internals::create(cfg(seed, MemStore::new(), &clock())).unwrap();
    db.register_schema("undo.osis", SCHEMA).unwrap();
    db
}

fn key(db: &Osis, name: &str) -> DynamicAspectKey {
    db.aspect_key(name).unwrap()
}

fn int(n: i64) -> Option<Value> {
    Some(Value::Int(n))
}

fn gone(c: osis::CommitId) -> Error {
    Error::NotUndoable { commit: c, reason: NotUndoableReason::NotKept }
}

/// `t`'s `name` set to each of `vs` in turn, a commit each; the last commit.
fn sets(db: &Osis, t: osis::Tid, name: &str, vs: &[i64]) -> osis::CommitId {
    let k = key(db, name);
    let mut last = None;
    for v in vs {
        last = Some(commit_with(db, |w| w.at(t, k.clone()).set(&Value::Int(*v))).stamp.id);
    }
    last.unwrap()
}

// spec/history.md §14 (accessible history only), Tess's decision: on an aspect no setting keeps, no
// write is undone, a first set and an insert (which take nothing back) included: refused at once,
// its body held, by `undo_target`, `undo` and `revert` alike, nothing written; the same by
// `revert` from a second node holding the commits, and after a reopen; ephemeral writes alike.
#[test]
fn no_history_no_undo() {
    let c = clock();
    let store = MemStore::new();
    let db = osis::internals::create(cfg(1, store.clone(), &c)).unwrap();
    db.register_schema("undo.osis", SCHEMA).unwrap();
    let t = kept_thing(&db);
    let first = sets(&db, t, "app:n.0", &[1]);
    let insert = commit_with(&db, |w| w.at(t, key(&db, "app:l.0")).splice(0..0, &Value::List(vec![Value::Int(2)]))).stamp.id;
    for (x, a) in [(first, "app:n.0"), (insert, "app:l.0")] {
        assert!(db.engine(|e| e.body_not_dropped(&x.raw(), &t, &ak(a))), "{a}: held, not compacted");
        let scope = Scope::Aspects(vec![(t, ak(a))]);
        let marks = db.engine(|e| e.commit_ids().len());
        assert_eq!(db.undo_target(&scope), Err(gone(x)), "{a}");
        assert_eq!(db.undo(&scope), Err(gone(x)), "{a}");
        assert_eq!(db.revert(x), Err(gone(x)), "{a}");
        assert_eq!(db.engine(|e| e.commit_ids().len()), marks, "{a}: nothing written");
    }
    sets(&db, t, "app:k.0", &[1]);
    let newest = commit_with(&db, |w| w.at(t, key(&db, "app:m.0")).path(osis::p!["x"]).set(&Value::Int(1))).stamp.id;
    assert_eq!(db.undo(&Scope::Thing(t)), Err(gone(newest)), "nothing older is undone instead");
    let eph = sets(&db, t, "app:ne+.0", &[1]);
    assert_eq!(db.undo(&Scope::Aspects(vec![(t, ak("app:ne+.0"))])), Err(gone(eph)), "an ephemeral first write alike");
    assert_eq!(db.at(t, key(&db, "app:n.0")).get().unwrap(), int(1));
    assert_eq!(db.close().unwrap(), osis::Close::Closed);
    let db = osis::internals::open(cfg(2, store, &c)).unwrap();
    assert_eq!(db.undo(&Scope::Aspects(vec![(t, ak("app:n.0"))])), Err(gone(first)), "after a reopen");
    // a second node
    let (a, b, _) = shared();
    for n in [&a, &b] {
        n.register_schema("undo.osis", SCHEMA).unwrap();
    }
    let t = kept_thing(&a);
    let x = sets(&a, t, "app:n.0", &[1]);
    deliver(&a, &b);
    assert_eq!(b.at(t, key(&b, "app:n.0")).get().unwrap(), int(1), "b holds it");
    let scope = Scope::Aspects(vec![(t, ak("app:n.0"))]);
    assert_eq!(b.undo_target(&scope), Ok(None), "undo is its author's: b wrote nothing there");
    assert_eq!(b.revert(x), Err(gone(x)), "from a second node");
}

// spec/history.md §14 (undo needs accessible history): with history kept the replaced value comes back
// from it: after a reopen, and by `revert` from a second node that holds the commits (undo is
// its author's: the other node's writes are not its to undo); past the keep bound of the value it
// replaced (the undone set itself in history while live) it is `NotUndoable` by age.
#[test]
fn register_with_history_undoes_anywhere() {
    let c = clock();
    let store = MemStore::new();
    let db = osis::internals::create(cfg(1, store.clone(), &c)).unwrap();
    db.register_schema("undo.osis", SCHEMA).unwrap();
    let t = kept_thing(&db);
    sets(&db, t, "app:k.0", &[1, 2, 3]);
    assert_eq!(db.close().unwrap(), osis::Close::Closed);
    let db = osis::internals::open(cfg(2, store, &c)).unwrap();
    db.register_schema("undo.osis", SCHEMA).unwrap();
    let scope = Scope::Aspects(vec![(t, ak("app:k.0"))]);
    db.undo(&scope).unwrap().unwrap();
    assert_eq!(db.at(t, key(&db, "app:k.0")).get().unwrap(), int(2), "after a reopen");
    // a second node
    let (a, b, c) = shared();
    for n in [&a, &b] {
        n.register_schema("undo.osis", SCHEMA).unwrap();
    }
    let t = kept_thing(&a);
    let x = sets(&a, t, "app:k.0", &[1, 2]);
    deliver(&a, &b);
    assert_eq!(b.undo_target(&scope_of(t)), Ok(None), "b wrote nothing there");
    b.revert(x).unwrap();
    assert_eq!(b.at(t, key(&b, "app:k.0")).get().unwrap(), int(1), "from a second node");
    deliver(&b, &a);
    assert_eq!(a.at(t, key(&a, "app:k.0")).get().unwrap(), int(1));
    // past the bound
    let last = sets(&a, t, "app:k.0", &[5]);
    c.advance(DAY + 1);
    assert_eq!(a.undo(&scope_of(t)), Err(gone(last)), "older than its keep bound");
}

fn scope_of(t: osis::Tid) -> Scope {
    Scope::Aspects(vec![(t, ak("app:k.0"))])
}

// spec/history.md §14, notes/ephemeral.md Undo: ephemeral writes undo as durable ones do, from the
// history the thing's setting keeps for their aspect in memory: a replace undoes and redoes where it keeps it, is
// `NotUndoable` without; each write and revert is an ephemeral commit, listed like any, and
// nothing reaches the store.
#[test]
fn ephemeral_undo_from_accessible_history() {
    let db = setup(5);
    let t = kept_thing(&db);
    let marks = || db.engine(|e| (e.commit_ids().len(), e.committed()));
    let before = marks();
    sets(&db, t, "app:ke+.0", &[1, 2]);
    let plain = sets(&db, t, "app:ne+.0", &[1, 2]);
    let scope = Scope::Aspects(vec![(t, ak("app:ke+.0"))]);
    let get = || db.at(t, key(&db, "app:ke+.0")).get().unwrap();
    let all = db.writes(&scope, &CommitQuery::default()).unwrap().commits;
    assert_eq!(all.len(), 2, "two writes");
    assert!(all.iter().all(|e| e.kind == CommitKind::Content && e.in_effect && db.engine(|x| x.holds_memory(&e.stamp.id.raw()))));
    let u = db.undo(&scope).unwrap().unwrap();
    assert_eq!(get(), int(1));
    let found = db.writes(&scope, &CommitQuery { kinds: vec![CommitKind::Revert], ..Default::default() }).unwrap().commits;
    assert_eq!(found[0].reverts, Some(all[0].stamp.id));
    assert_eq!(found.iter().map(|e| (e.stamp.id, e.kind)).collect::<Vec<_>>(), vec![(u.stamp.id, CommitKind::Revert)]);
    db.undo(&scope).unwrap().unwrap();
    assert_eq!(get(), None, "absent before the first write");
    assert_eq!(db.undo(&scope).unwrap(), None);
    db.redo(&scope).unwrap().unwrap();
    db.redo(&scope).unwrap().unwrap();
    assert_eq!(get(), int(2));
    // a new change clears redo
    db.undo(&scope).unwrap().unwrap();
    sets(&db, t, "app:ke+.0", &[5]);
    assert_eq!(db.redo(&scope).unwrap(), None);
    assert_eq!(db.undo(&Scope::Aspects(vec![(t, ak("app:ne+.0"))])), Err(gone(plain)), "no history kept");
    assert_eq!(marks(), before, "no durable commit, no store write");
    // another node's commit is not known here
    let other = setup(6);
    let x = kept_thing(&other);
    let oid = sets(&other, x, "app:ke+.0", &[1]);
    assert!(matches!(db.revert(oid), Err(Error::Invalid(_))));
}

// spec/history.md §14: a memory part dropped here (an expiring write superseded by its author's
// next one vanishes and is forgotten, spec/sync-compaction.md §2) still counts as a part the undone
// write may have replaced (its aspect's forgotten mark): two expiring sets keeping no history, then a setting keeping the aspect (the second
// set now in history while live): undoing it is `NotUndoable`, never the field emptied.
#[test]
fn undo_over_a_superseded_ephemeral_part_not_undoable() {
    let db = osis::internals::create(cfg(0, MemStore::new(), &clock())).unwrap();
    db.register_schema("x.osis", "revision 1;\nexpires(1h) ephemeral aspect app:xe+.0: int;").unwrap();
    let t = kept_thing(&db);
    let first = sets(&db, t, "app:xe+.0", &[1]);
    let last = sets(&db, t, "app:xe+.0", &[2]);
    assert!(db.engine(|e| !e.memory_commits().contains(&first.raw())), "the first set dropped and forgotten");
    keep_day(&db, t, &["app:xe+.0"]);
    let scope = Scope::Aspects(vec![(t, ak("app:xe+.0"))]);
    assert_eq!(db.undo_target(&scope), Err(gone(last)));
    assert_eq!(db.undo(&scope), Err(gone(last)));
    assert_eq!(db.at(t, key(&db, "app:xe+.0")).get().unwrap(), int(2), "nothing written");
}

// notes/listeners.md, Undo touches only accessible history: a snapshot this node wrote of its own accord is no act to undo,
// and asking for one never fails for it.
#[test]
fn a_snapshot_is_no_act_to_undo() {
    let (a, b, _) = shared();
    let t = a.commit_with(|w| w.create_held()).unwrap();
    a.commit_set(t, untyped("t:a.0"), &Value::Int(1)).unwrap();
    told(&a, &b, t);
    deliver(&a, &b);
    b.engine(|e| e.snapshot(&t, &ak("t:a.0"))).unwrap().unwrap();
    assert_eq!(b.undo_target(&Scope::Thing(t)), Ok(None));
}
