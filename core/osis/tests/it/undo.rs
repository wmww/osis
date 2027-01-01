//! Reverting touches only accessible history (spec/history.md §14,
//! notes/listeners.md): whether a revert works, and what it writes, follows from the
//! history setting and the edit's age alone, durable and ephemeral alike, never from what a node
//! happens to hold.

use osis::internals::CommitRaw as _;
use osis::internals::Internals as _;
use crate::common::*;
use osis::{CommitId, DynamicAspectKey, Error, MemStore, Osis, Scope, Start, Value};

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

/// That `c` cannot be reverted, by a write that is made and by one dropped, and nothing was written for asking.
fn refused(db: &Osis, c: CommitId, why: &str) {
    let marks = db.engine(|e| e.commit_ids().len());
    assert_eq!(db.write().revert(c), Err(Error::NotUndoable), "{why}");
    assert_eq!(revert(db, c), Err(Error::NotUndoable), "{why}");
    assert_eq!(db.engine(|e| e.commit_ids().len()), marks, "{why}: nothing written");
}

/// `t`'s `name` set to each of `vs` in turn, a commit each; the last commit.
fn sets(db: &Osis, t: osis::Tid, name: &str, vs: &[i64]) -> osis::CommitId {
    let k = key(db, name);
    let mut last = None;
    for v in vs {
        last = Some(commit_with(db, |w| w.at(t, k.clone()).set(&Value::Int(*v))));
    }
    last.unwrap()
}

// spec/history.md §14 (accessible history only): on an aspect no setting keeps, no
// write is reverted, a first set and an insert (which take nothing back) included: refused at once,
// its body held, nothing written; the same from a second node holding the commits, and after a reopen; ephemeral writes alike.
#[test]
fn no_history_no_revert() {
    let c = clock();
    let store = MemStore::new();
    let db = osis::internals::create(cfg(1, store.clone(), &c)).unwrap();
    db.register_schema("undo.osis", SCHEMA).unwrap();
    let t = kept_thing(&db);
    let first = sets(&db, t, "app:n.0", &[1]);
    let insert = commit_with(&db, |w| w.at(t, key(&db, "app:l.0")).splice(0..0, &Value::List(vec![Value::Int(2)])));
    for (x, a) in [(first, "app:n.0"), (insert, "app:l.0")] {
        assert!(db.engine(|e| e.body_not_dropped(&x.raw(), &t, &ak(a))), "{a}: held, not compacted");
        refused(&db, x, a);
    }
    refused(&db, sets(&db, t, "app:ne+.0", &[1]), "an ephemeral first write alike");
    assert_eq!(db.at(t, key(&db, "app:n.0")).get().unwrap(), int(1));
    assert_eq!(db.close().unwrap(), osis::Close::Closed);
    let db = osis::internals::open(cfg(2, store, &c)).unwrap();
    refused(&db, first, "after a reopen");
    // a second node
    let (a, b, _) = shared();
    for n in [&a, &b] {
        n.register_schema("undo.osis", SCHEMA).unwrap();
    }
    let t = kept_thing(&a);
    let x = sets(&a, t, "app:n.0", &[1]);
    deliver(&a, &b);
    assert_eq!(b.at(t, key(&b, "app:n.0")).get().unwrap(), int(1), "b holds it");
    refused(&b, x, "from a second node");
}

// spec/history.md §14 (undo needs accessible history): with history kept the replaced value comes back
// from it: after a reopen, and from a second node that holds the commits; past the keep bound of the value it
// replaced (the reverted set itself in history while live) it is `NotUndoable` by age.
#[test]
fn a_register_with_history_reverts_anywhere() {
    let c = clock();
    let store = MemStore::new();
    let db = osis::internals::create(cfg(1, store.clone(), &c)).unwrap();
    db.register_schema("undo.osis", SCHEMA).unwrap();
    let t = kept_thing(&db);
    let last = sets(&db, t, "app:k.0", &[1, 2, 3]);
    assert_eq!(db.close().unwrap(), osis::Close::Closed);
    let db = osis::internals::open(cfg(2, store, &c)).unwrap();
    db.register_schema("undo.osis", SCHEMA).unwrap();
    revert(&db, last).unwrap();
    assert_eq!(db.at(t, key(&db, "app:k.0")).get().unwrap(), int(2), "after a reopen");
    // a second node
    let (a, b, c) = shared();
    for n in [&a, &b] {
        n.register_schema("undo.osis", SCHEMA).unwrap();
    }
    let t = kept_thing(&a);
    let x = sets(&a, t, "app:k.0", &[1, 2]);
    deliver(&a, &b);
    revert(&b, x).unwrap();
    assert_eq!(b.at(t, key(&b, "app:k.0")).get().unwrap(), int(1), "from a second node");
    deliver(&b, &a);
    assert_eq!(a.at(t, key(&a, "app:k.0")).get().unwrap(), int(1));
    // past the bound
    let last = sets(&a, t, "app:k.0", &[5]);
    c.advance(DAY + 1);
    refused(&a, last, "older than its keep bound");
}

// spec/history.md §14, notes/ephemeral.md Undo: ephemeral writes are reverted as durable ones are, from the
// history the thing's setting keeps for their aspect in memory; each write and revert is an ephemeral commit, listed like any, and
// nothing reaches the store.
#[test]
fn an_ephemeral_write_is_reverted_from_accessible_history() {
    let db = setup(5);
    let t = kept_thing(&db);
    let marks = || db.engine(|e| (e.commit_ids().len(), e.committed()));
    let before = marks();
    let (one, two) = (sets(&db, t, "app:ke+.0", &[1]), sets(&db, t, "app:ke+.0", &[2]));
    let scope = Scope::Aspects(vec![(t, ak("app:ke+.0"))]);
    let get = || db.at(t, key(&db, "app:ke+.0")).get().unwrap();
    let all = || db.history(&scope, Start::Newest, 9).unwrap().items.iter().map(|c| (c.id, c.reverts, c.in_effect)).collect::<Vec<_>>();
    assert_eq!(all(), [(two, None, true), (one, None, true)]);
    assert!(db.engine(|x| x.holds_memory(&one.raw())));
    let u = revert(&db, two).unwrap();
    assert_eq!(get(), int(1));
    assert_eq!(all(), [(u, Some(two), true), (two, None, false), (one, None, true)]);
    let r = revert(&db, u).unwrap();
    assert_eq!(get(), int(2), "a revert reverted");
    assert_eq!(all()[..3], [(r, Some(u), true), (u, Some(two), false), (two, None, true)]);
    assert_eq!(marks(), before, "no durable commit, no store write");
    // another node's commit is not known here
    let other = setup(6);
    let x = kept_thing(&other);
    let oid = sets(&other, x, "app:ke+.0", &[1]);
    assert!(matches!(db.write().revert(oid), Err(Error::Invalid(_))));
}

// notes/api-design.md, statement 4: a revert is a commit of its own, whatever order it is asked for in.
#[test]
fn a_revert_shares_no_write() {
    let db = setup(7);
    let t = kept_thing(&db);
    let x = sets(&db, t, "app:k.0", &[1, 2]);
    let set = |w: &mut osis::Write<'_>| w.at(t, key(&db, "app:n.0")).set(&Value::Int(1));
    for first in [true, false] {
        let mut w = db.write();
        if first {
            set(&mut w).unwrap();
        }
        w.revert(x).unwrap();
        if !first {
            set(&mut w).unwrap();
        }
        assert!(matches!(w.commit(), Err(Error::Invalid(_))));
    }
    assert_eq!(db.at(t, key(&db, "app:k.0")).get().unwrap(), int(2));
}

// spec/history.md §14: a memory part dropped here (an expiring write superseded by its author's
// next one vanishes and is forgotten, spec/sync-compaction.md §2) still counts as a part the reverted
// write may have replaced (its aspect's forgotten mark): two expiring sets keeping no history, then a setting keeping the aspect (the second
// set now in history while live): reverting it is `NotUndoable`, never the field emptied.
#[test]
fn a_revert_over_a_superseded_ephemeral_part_is_refused() {
    let db = osis::internals::create(cfg(0, MemStore::new(), &clock())).unwrap();
    db.register_schema("x.osis", "revision 1;\nexpires(1h) ephemeral aspect app:xe+.0: int;").unwrap();
    let t = kept_thing(&db);
    let first = sets(&db, t, "app:xe+.0", &[1]);
    let last = sets(&db, t, "app:xe+.0", &[2]);
    assert!(db.engine(|e| !e.memory_commits().contains(&first.raw())), "the first set dropped and forgotten");
    keep_day(&db, t, &["app:xe+.0"]);
    refused(&db, last, "what it replaced is not told");
    assert_eq!(db.at(t, key(&db, "app:xe+.0")).get().unwrap(), int(2), "nothing written");
}
