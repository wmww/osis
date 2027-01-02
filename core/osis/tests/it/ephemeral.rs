//! Local ephemeral aspects (notes/ephemeral.md): in memory, no durable commit, no store write;
//! restart forgets; roles as for durable writes; expiry in memory; signal aspects.

use osis::internals::CommitRaw as _;
use osis::internals::Internals as _;
use crate::common::*;
use osis::{Error, Osis, Role, Value};
use osis::internals::MemStore;
use std::sync::mpsc::channel;
use std::time::Duration;

const SCHEMA: &str = "\
type win = struct { title 0: string, notes 1: list<string> };\n\
ephemeral aspect win:state+.0: win;\n\
expires(5s) ephemeral aspect win:typing+.0: bool;\n\
expires(30s) ephemeral aspect win:cursor+.0: map<weak, int>;\n\
ephemeral signal win:ring+~0: string;\n\
aspect win:saved.0: string;\n";

fn setup(seed: u64) -> (Osis, std::sync::Arc<osis::internals::ManualClock>) {
    let c = clock();
    let db = osis::internals::create(cfg(seed, MemStore::new(), &c)).unwrap();
    (db, c)
}

/// The held commits: a commit that fails leaves none (its transaction rolls back; the engine
/// generation moves with the rollback, so it is no mark).
fn durable_marks(db: &Osis) -> usize {
    db.engine(|e| e.commit_ids().len())
}

fn field(id: u64) -> osis::Path {
    osis::Path(vec![osis::Step::Field(id)])
}

// notes/ephemeral.md Model, Local engine: ephemeral aspects (typed, with path ops) are written,
// read and watched with no durable commit and no store write. spec/data-model.md §2
#[test]
fn write_and_watch_without_commit() {
    let (db, _c) = setup(0);
    let state = typed(SCHEMA, "win:state+.0");
    let made = commit_with(&db, |w| w.create_held().map(drop));
    let win = db.engine(|e| e.header(&made.raw())).unwrap().aspects.iter().find(|a| a.ak.as_str() == "created.0").unwrap().tid;
    assert!(!db.engine(|e| e.holds_memory(&made.raw())), "a new thing is durable");
    let before = durable_marks(&db);
    let mut w = db.write();
    w.at(win, state.clone()).set(&Value::Map([(Value::Int(0), s("draft")), (Value::Int(1), Value::List(vec![s("a")]))].into())).unwrap();
    let done = w.commit().unwrap().unwrap();
    assert!(db.engine(|e| e.holds_memory(&done.raw())), "an ephemeral commit, in memory");
    assert_eq!(durable_marks(&db), before, "no commit, no store write");
    assert!(db.has_content(win).unwrap());
    assert_eq!(db.role(win).unwrap(), Some(Role::Admin));
    assert_eq!(db.at(win, state.clone()).path::<String>(field(0)).get().unwrap().as_deref(), Some("draft"));
    let key = state.clone();
    let (_w, rx) = follow(&db, move |r| r.at(win, key.clone()).path::<Vec<String>>(field(1)).get().unwrap());
    assert_eq!(recv(&rx).map(|l| l.len()), Some(1));
    // a path op on the list inside the value
    let mut w = db.write();
    w.at(win, state.clone()).path(field(1)).splice(1..1, &vec![s("b")]).unwrap();
    w.commit().unwrap().unwrap();
    assert_eq!(db.at(win, state.clone()).path::<Vec<String>>(field(1)).get().unwrap(), Some(vec!["a".to_string(), "b".to_string()]));
    assert_eq!(recv(&rx).map(|l| l.len()), Some(2));
    assert_eq!(db.aspects(win).unwrap(), vec![osis::Ak::new("created.0").unwrap(), osis::Ak::new("win:state+.0").unwrap()]);
    // an ephemeral aspect of a durable thing
    let cur = ak("app:selection+.0");
    db.commit_set(db.node_root(), crate::common::of(&cur), &Value::Int(7)).unwrap();
    assert_eq!(db.at(db.node_root(), crate::common::of(&cur)).get().unwrap(), Some(Value::Int(7)));
    assert_eq!(durable_marks(&db), before);
    assert!(db.aspects(db.node_root()).unwrap().contains(&ak("app:selection+.0")));
}

// notes/ephemeral.md Restarts and lost access: on a `Dir` store, reopening forgets every
// ephemeral aspect; durable data is intact. spec/sync-compaction.md §2 (ephemeral state
// lives in memory)
// spec/data-model.md §1
#[test]
fn restart_forgets_ephemeral() {
    let dir = std::env::temp_dir().join(format!("osis-eph-{}-{:?}", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
    let _ = std::fs::remove_dir_all(&dir);
    let c = clock();
    let at = |seed: u64| {
        let mut x = osis::internals::Opening::dir(dir.clone());
        x.knobs.seed = Some(seed);
        x.knobs.clock = Some(c.clone());
        x
    };
    let db = osis::internals::create(at(1)).unwrap();
    let draft = ak("app:draft+.0");
    let (d, e) = db
        .commit_with(|w| {
            let d = w.create_held()?;
            w.at(d, untyped("app:kept.0")).set(&Value::Int(1))?;
            let e = w.create_held()?;
            Ok((d, e))
        })
        .unwrap();
    db.commit_with(|w| {
        w.at(d, crate::common::of(&draft)).set(&Value::Int(2))?;
        w.at(e, crate::common::of(&draft)).set(&Value::Int(3))
    })
    .unwrap();
    assert_eq!(db.at(e, crate::common::of(&draft)).get().unwrap(), Some(Value::Int(3)));
    db.close();
    let db = osis::internals::open(at(2)).unwrap();
    assert!(!db.has_content(e).unwrap());
    assert_eq!(db.at(e, crate::common::of(&draft)).get().unwrap(), None);
    assert_eq!(db.at(d, untyped("app:kept.0")).get().unwrap(), Some(Value::Int(1)));
    assert_eq!(db.at(d, crate::common::of(&draft)).get().unwrap(), None);
    db.close();
    let _ = std::fs::remove_dir_all(&dir);
}

// notes/ephemeral.md Roles: a node with no write on a thing can neither mint one with it as admin
// nor write ephemeral data on it; a new thing's role is its mint admin's. spec/permissions.md §1.3 Mint admin
#[test]
fn rights_through_mint_admin() {
    let (a, _c) = setup(3);
    let (b, _c2) = setup(4);
    let (t, actor) = thing_and_actor(&a);
    let mut w = a.write();
    w.at(t, untyped("app:kept.0")).set(&Value::Int(1)).unwrap();
    w.commit().unwrap();
    // b keeps t, so its record stays (spec/history.md §12 What a held thing needs)
    b.commit_with(|w| w.at(b.node_root(), osis::core::HOLDS).add(&osis::Strong(t))).unwrap();
    deliver(&a, &b);
    assert_eq!(b.role(t).unwrap(), None);
    let before = durable_marks(&b);
    // a thing minted with another's actor as admin
    assert_eq!(b.commit_with(|w| w.create_held_with_admin(actor)), Err(Error::Invalid(format!("this handle may not act as {actor}, or not so far: that takes a role on the thing whose actor it is"))));
    // ephemeral data on another's durable thing
    let mut w = b.write();
    w.at(t, untyped("app:cursor+.0")).set(&Value::Int(1)).unwrap();
    assert_eq!(w.commit(), Err(Error::Permission { thing: t, needs: Role::Write }));
    assert_eq!(b.at(t, untyped("app:cursor+.0")).get().unwrap(), None);
    assert_eq!(durable_marks(&b), before);
    // one minted with t's actor: admin through t
    let y = a.commit_with(|w| w.create_held_with_admin(actor)).unwrap();
    assert_eq!(a.role(y).unwrap(), a.role(t).unwrap());
    assert!(!b.has_content(y).unwrap());
}

// notes/ephemeral.md Expiry: an expiring ephemeral write (explicit, or the key's default) goes
// at T in memory, without a commit; watches see `Derived(Expiry)`. spec/crdt.md §4.7
#[test]
fn ephemeral_expiry() {
    let (db, c) = setup(0);
    let typing = typed(SCHEMA, "win:typing+.0");
    let note = ak("app:note+.0");
    let t = db.commit_with(|w| w.create_held()).unwrap();
    let mut w = db.write();
    w.at(t, typing.clone()).set(&Value::Bool(true)).unwrap();
    w.commit().unwrap();
    let mut w = db.write();
    w.at(t, crate::common::of(&note)).ends(Some(osis::Time(T0 + 60_000))).set(&s("bye")).unwrap();
    w.commit().unwrap();
    let before = durable_marks(&db);
    let key = typing.clone();
    let (_w, rx) = follow(&db, move |r| r.at(t, key.clone()).get());
    assert_eq!(recv(&rx), Ok(Some(Value::Bool(true))));
    assert_eq!(db.engine(|e| e.clock_next().map(|t| t.0)), Some(T0 + 5_000));
    c.advance(4_000);
    db.engine(|e| e.tick().unwrap());
    assert_eq!(db.at(t, typing.clone()).get().unwrap(), Some(Value::Bool(true)));
    c.advance(2_000);
    db.engine(|e| e.tick().unwrap());
    assert_eq!(recv(&rx), Ok(None));
    assert_eq!(db.at(t, crate::common::of(&note)).get().unwrap(), Some(s("bye")));
    // a later write of the same aspect is not touched by the old class
    let mut w = db.write();
    w.at(t, typing.clone()).ends(Some(osis::Time(T0 + 30_000))).set(&Value::Bool(true)).unwrap();
    w.commit().unwrap();
    assert_eq!(db.at(t, typing).get().unwrap(), Some(Value::Bool(true)));
    c.advance(60_000);
    db.engine(|e| e.tick().unwrap());
    assert_eq!(db.at(t, crate::common::of(&note)).get().unwrap(), None);
    assert_eq!(durable_marks(&db), before);
    let mut w = db.write();
    w.at(t, untyped("app:x+.0")).ends(Some(osis::Time(T0))).set(&Value::Int(1)).unwrap();
    assert!(matches!(w.commit(), Err(Error::Invalid(_))));
}

// spec/history.md §9, §3 Defaults of a write, spec/crdt.md §2.1: one ephemeral write of an aspect the
// thing's setting ends after a time and one that lasts: each ends alone, and both are written again.
#[test]
fn an_ephemeral_write_of_two_ends() {
    let (db, c) = setup(0);
    let (brief, stays) = (|| untyped("app:brief+.0"), || untyped("app:stays+.0"));
    let t = db.commit_with(|w| w.create_held()).unwrap();
    let ends = osis::core::RetentionEntry { expires: Some(Duration::from_secs(5)), ..Default::default() };
    db.commit_with(|w| w.at(t, osis::core::RETENTION).set(&osis::core::RetentionSetting { rules: [(ak("app:brief+.0"), ends)].into(), ..Default::default() })).unwrap();
    for n in [1, 2] {
        db.commit_with(|w| {
            w.at(t, brief()).set(&Value::Int(n))?;
            w.at(t, stays()).set(&Value::Int(n))
        })
        .unwrap();
        assert_eq!((db.at(t, brief()).get().unwrap(), db.at(t, stays()).get().unwrap()), (Some(Value::Int(n)), Some(Value::Int(n))));
        c.advance(6_000);
        db.engine(|e| e.tick().unwrap());
        assert_eq!((db.at(t, brief()).get().unwrap(), db.at(t, stays()).get().unwrap()), (None, Some(Value::Int(n))));
    }
}

// spec/data-model.md §2 (signal), spec/sync-compaction.md §2: each fire of an ephemeral signal reaches the
// aspect's history listener once, as it was fired, and nothing else: no page shows it (nobody holds
// it), reads and value watches stay absent; any other op is Invalid
#[test]
fn ephemeral_signal_fires_reach_history_listener_once() {
    let (db, _c) = setup(0);
    let ring = typed_signal(SCHEMA, "win:ring+~0");
    let mut w = db.write();
    let t = w.create_held().unwrap();
    w.commit().unwrap();
    let (_w, rx) = follow(&db, move |r| r.aspects(t));
    recv(&rx).unwrap();
    let (htx, hrx) = channel();
    let _h = db.on_fire(t, ring.clone(), move |c| htx.send(c.unwrap()).unwrap());
    let before = durable_marks(&db);
    let mut ids = Vec::new();
    for _ in 0..2 {
        let mut w = db.write();
        w.at(t, ring.clone()).fire(&s("ding")).unwrap();
        ids.push(w.commit().unwrap().unwrap());
    }
    for id in &ids {
        let c = recv(&hrx);
        assert_eq!(c.id, *id);
        let p = c.at(t, ring.clone()).unwrap();
        assert_eq!(c.author, db.actor());
        assert_eq!(p.body, osis::Body::Value(Some(s("ding"))));
    }
    db.settle().unwrap();
    assert!(hrx.try_recv().is_err(), "once each");
    assert!(rx.try_recv().is_err(), "a watch hears nothing");
    assert!(db.history(&one(t, &ring.clone()), osis::Start::Newest, 10).unwrap().items.is_empty(), "nobody holds it");
    assert!(!db.aspects(t).unwrap().contains(&ak("win:ring+~0")));
    assert_eq!(durable_marks(&db), before);
}

// spec/data-model.md §2, spec/history.md §7 Signals: a signal without `+` reads absent and each
// write is a commit kept in history (the thing's setting keeps it), heard through `on_fire`, and seen by a watch of the history
// or of what the thing has; a revert writes nothing back for it
#[test]
fn signal_without_ephemeral_is_history() {
    let (db, _c) = setup(0);
    let log = typed_signal("signal app:log~0: string;", "app:log~0");
    let t = db.commit_with(|w| { let t = w.create_held()?; keep_all(w, t); Ok(t) }).unwrap();
    let (name, mine) = (log.name(), log.clone());
    let (_w, rx) = follow(&db, move |r| r.at(t, untyped("app:other.0")).get());
    assert_eq!(recv(&rx), Ok(None));
    let has = || db.aspects(t).unwrap().contains(&name);
    assert!(!has());
    let (htx, hrx) = channel();
    let key = mine;
    let _h = db.on_fire(t, log.clone(), move |c| htx.send(c.unwrap().at(t, key.clone()).unwrap().body).unwrap());
    db.commit_fire(t, log.clone(), &s("hi")).unwrap();
    db.commit_fire(t, log.clone(), &s("yo")).unwrap();
    assert_eq!(recv(&hrx), osis::Body::Value(Some(s("hi"))));
    assert_eq!(recv(&hrx), osis::Body::Value(Some(s("yo"))));
    db.settle().unwrap();
    assert!(hrx.try_recv().is_err(), "once each");
    assert!(rx.try_recv().is_err(), "a watch of something else sees nothing");
    assert!(has());
    let got = db.history(&one(t, &log.clone()), osis::Start::Oldest, 10).unwrap();
    let bodies: Vec<_> = got.items.iter().map(|c| c.at(t, log.clone()).unwrap().body).collect();
    assert_eq!(bodies, vec![osis::Body::Value(Some(s("hi"))), osis::Body::Value(Some(s("yo")))]);
    assert!(db.history(&osis::Scope::Thing(t), osis::Start::Newest, usize::MAX).unwrap().items.iter().all(|c| c.id != got.items[0].id), "a fire is no edit of the thing");
    assert_eq!(db.write().revert(got.items[0].id), Err(Error::NotUndoable));
}

// notes/api.md Commits: a signal is fired once in a write, and a purge of its whole history takes its fires (it has no value
// to remove)
#[test]
fn a_signal_is_fired_once_in_a_write_and_purged_whole() {
    let (db, _c) = setup(0);
    let log = signal("app:log~0");
    let t = db.commit_with(|w| { let t = w.create_held()?; keep_all(w, t); Ok(t) }).unwrap();
    let mut w = db.write();
    w.at(t, log.clone()).fire(&s("x")).unwrap();
    w.at(t, log.clone()).fire(&s("y")).unwrap();
    assert!(matches!(w.commit(), Err(Error::Invalid(m)) if m.contains("once")));
    let of = osis::Scope::Aspects(vec![(t, log.name())]);
    let fires = || db.history(&of, osis::Start::Newest, usize::MAX).unwrap().items;
    assert!(fires().is_empty(), "nothing fired");
    db.commit_fire(t, log.clone(), &s("f")).unwrap();
    assert_eq!(fires().len(), 1);
    db.commit_with(|w| w.at(t, log.clone()).purge(osis::Purge::All)).unwrap();
    assert!(fires().iter().all(|c| !matches!(c.at(t, log.clone()).map(|p| p.body), Some(osis::Body::Value(_)))), "{:?}", fires());
}

// spec/crdt.md §9: a set holds until its own write ends, by writing again what would end sooner and nothing else
#[test]
fn a_set_lasts_as_long_as_its_write() {
    let (db, c) = setup(0);
    const ALL: &str = "type en = enum { a 0, b 1 (string) };\ntype kv = struct { n 0: counter<int>, t 1: text, m 2: map<string, text>, s 3: set<int>, l 4: list<int>, e 5: en };\naspect k:all.0: kv;\n";
    let t = db.commit_with(|w| w.create_held()).unwrap();
    let key = || typed(ALL, "k:all.0");
    let txt = |x: &str| Value::Str(x.into());
    let all = |b: &str| {
        Value::Map([(0, Value::Int(3)), (1, txt(b)), (2, Value::Map([(txt("x"), txt(b))].into())), (3, Value::Set([Value::Int(1), Value::Int(2)].into())), (4, Value::List(vec![Value::Int(7)])), (5, Value::Enum(1, Some(Box::new(txt(b)))))].map(|(k, v)| (Value::Int(k), v)).into())
    };
    let set = |v: &Value, ends: Option<u64>| {
        let mut w = db.write();
        let at = w.at(t, key());
        match ends {
            Some(d) => at.ends(Some(osis::Time(osis_base::Clock::now_wall_ms(&*c).0 + d))).set(v),
            None => at.set(v),
        }
        .unwrap();
        w.commit().unwrap().is_some()
    };
    let read = || db.at(t, key()).get().unwrap();
    // half of it lasts, and the rest would end
    assert!(set(&all("half"), None));
    assert!(set(&all("half more"), Some(10_000)));
    // the same value, lasting longer: what ends is written again, and after it nothing is left to write
    assert!(set(&all("half more"), Some(20_000)));
    assert!(!set(&all("half more"), Some(20_000)));
    assert!(!set(&all("half more"), Some(5_000)));
    c.advance(15_000);
    assert_eq!(read(), Some(all("half more")));
    assert!(set(&all("half more"), None));
    assert!(!set(&all("half more"), None));
    c.advance(60_000);
    assert_eq!(read(), Some(all("half more")));
}

// spec/crdt.md §9 View: a `set` that writes again what would end before it leaves an element its schema does not know where it
// is. Half of the text beside it is by a write that ends.
#[test]
fn a_set_beside_a_text_that_ends_leaves_what_it_cannot_read() {
    let (db, c) = setup(0);
    let key = |cases: &str| typed(&format!("type en = enum {{ {cases} }};\ntype kv = struct {{ t 1: text, s 3: set<en> }};\naspect k:all.0: kv;\n"), "k:all.0");
    let (old, new) = (|| key("a 0"), || key("a 0, b 1"));
    let t = db.commit_with(|w| w.create_held()).unwrap();
    let all = |x: &str, s: &[u64]| Value::Map([(Value::Int(1), Value::Str(x.into())), (Value::Int(3), Value::Set(s.iter().map(|n| Value::Enum(*n, None)).collect()))].into());
    db.commit_with(|w| w.at(t, new()).set(&all("half", &[0, 1]))).unwrap();
    let ends = osis::Time(osis_base::Clock::now_wall_ms(&*c).0 + 10_000);
    db.commit_with(|w| w.at(t, old()).ends(Some(ends)).set(&all("half more", &[0]))).unwrap();
    assert_eq!(db.at(t, new()).get().unwrap(), Some(all("half more", &[0, 1])));
    db.commit_with(|w| w.at(t, old()).set(&all("half more", &[0]))).unwrap();
    assert_eq!(db.at(t, new()).get().unwrap(), Some(all("half more", &[0, 1])));
}

// The same of an enum whose case is by a write that ends, and what it holds is not.
#[test]
fn a_set_of_a_case_that_ends_leaves_what_it_cannot_read_in_it() {
    let (db, c) = setup(0);
    let key = |cases: &str| typed(&format!("type en = enum {{ {cases} }};\ntype in = struct {{ s 1: set<en> }};\ntype ch = enum {{ of 0 (in) }};\naspect k:all.0: ch;\n"), "k:all.0");
    let (old, new) = (|| key("a 0"), || key("a 0, b 1"));
    let t = db.commit_with(|w| w.create_held()).unwrap();
    let all = |s: &[u64]| Value::Enum(0, Some(Box::new(Value::Map([(Value::Int(1), Value::Set(s.iter().map(|n| Value::Enum(*n, None)).collect()))].into()))));
    let ends = osis::Time(osis_base::Clock::now_wall_ms(&*c).0 + 10_000);
    db.commit_with(|w| w.at(t, old()).ends(Some(ends)).set(&all(&[0]))).unwrap();
    db.commit_with(|w| w.at(t, new()).path::<Value>(osis::Path(vec![osis::Step::Case(0), osis::Step::Field(1)])).add(&Value::Enum(1, None))).unwrap();
    db.commit_with(|w| w.at(t, old()).set(&all(&[0]))).unwrap();
    assert_eq!(db.at(t, new()).get().unwrap(), Some(all(&[0, 1])));
    c.advance(60_000);
    assert_eq!(db.at(t, new()).get().unwrap(), Some(all(&[0, 1])));
}

// spec/crdt.md §9: an empty value set again over one that ends stays when that is gone.
#[test]
fn an_empty_value_set_again_lasts() {
    let (db, c) = setup(0);
    let t = db.commit_with(|w| w.create_held()).unwrap();
    let on = || untyped("t:a.0");
    for v in [Value::Set([].into()), Value::Map([].into()), Value::List(vec![])] {
        let ends = osis::Time(osis_base::Clock::now_wall_ms(&*c).0 + 10_000);
        db.commit_with(|w| w.at(t, on()).ends(Some(ends)).set(&v)).unwrap();
        db.commit_with(|w| w.at(t, on()).set(&v)).unwrap();
        c.advance(60_000);
        assert_eq!(db.at(t, on()).get().unwrap(), Some(v));
        db.commit_with(|w| w.at(t, on()).remove()).unwrap();
    }
}
