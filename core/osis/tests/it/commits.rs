#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! What history shows of commits, and what a revert restores (notes/api.md Commits; spec/history.md
//! §14, spec/crdt.md §4.6).

use osis::internals::Internals as _;
use crate::common;
use common::*;
use osis::{MemStore, Osis, Scope, Value};

fn sync2(a: &Osis, b: &Osis) {
    deliver(a, b);
    deliver(b, a);
}

const DOC_SCHEMA: &str = "revision 1;\naspect x:doc.0: struct { name 0: string, tags 1: set<string>, extra 2: enum { none 0, some 1 (struct { notes 0: set<string> }) }, items 3: list<string> };\n";

fn field(id: u64) -> osis::Step {
    osis::Step::Field(id)
}

// spec/history.md §14 (read as it did just before that commit): undoing the first write into a spot that did not
// exist (a struct field's set, a set in an enum payload, a list) makes it absent again, so the
// read equals the read before; another's write into it already held when undoing stays.
#[test]
fn a_revert_is_exact() {
    let (a, b, _) = shared();
    for d in [&a, &b] {
        d.register_schema("doc.osis", DOC_SCHEMA).unwrap();
    }
    let doc = ak("x:doc.0");
    // accessible history: undo writes back what the undone write replaced, which no compaction may drop
    // first (spec/history.md §14)
    let t = a
        .commit_with(|w| {
            let t = w.create_held()?;
            w.at(t, osis::core::RETENTION).set(&crate::common::setting(&[("x:doc.0", crate::common::DAY)]))?;
            Ok(t)
        })
        .unwrap();
    a.commit_with(|w| {
        w.at(t, osis::DynamicAspectKey::untyped(doc.clone())).path(osis::Path(vec![field(0)])).set(&"n".to_string())?;
        w.at(t, osis::DynamicAspectKey::untyped(doc.clone())).path(osis::Path(vec![field(2)])).set(&Value::Enum(1, Some(Box::new(Value::Map(Default::default())))))
    })
    .unwrap();
    sync2(&a, &b);
    let before = a.at(t, osis::DynamicAspectKey::untyped(doc.clone())).get().unwrap();
    let spots: [(&str, osis::Path); 3] = [
        ("struct field set", osis::Path(vec![field(1)])),
        ("enum payload set", osis::Path(vec![field(2), osis::Step::Case(1), field(0)])),
        ("list", osis::Path(vec![field(3)])),
    ];
    let write = |d: &Osis, p: &osis::Path, item: &str| {
        let item = item.to_string();
        let key = d.aspect_key("x:doc.0").unwrap();
        commit_with(d, |w| if p.0.len() == 1 && p.0[0] == field(3) { w.at(t, key.clone()).path(p.clone()).splice(0..0, &vec![item]) } else { w.at(t, key.clone()).path::<osis::Value>(p.clone()).add(&item) })
    };
    for (name, p) in &spots {
        let x = write(&a, p, "x");
        assert_ne!(a.at(t, osis::DynamicAspectKey::untyped(doc.clone())).get().unwrap(), before, "{name}");
        revert(&a, x).unwrap();
        assert_eq!(a.at(t, osis::DynamicAspectKey::untyped(doc.clone())).get().unwrap(), before, "{name}");
        // seen: b's write is held when a undoes, so only a's write goes
        sync2(&a, &b);
        let y = write(&b, p, "y");
        sync2(&a, &b);
        let b_only = a.at(t, osis::DynamicAspectKey::untyped(doc.clone())).get().unwrap();
        let x = write(&a, p, "x");
        revert(&a, x).unwrap();
        assert_eq!(a.at(t, osis::DynamicAspectKey::untyped(doc.clone())).get().unwrap(), b_only, "{name}: b's held write stays");
        // back to the start for the next spot: b undoes its write (a's undone write's
        // tombstone carries no value, so it does not block the reset)
        sync2(&a, &b);
        revert(&b, y).unwrap();
        sync2(&a, &b);
        assert_eq!(a.at(t, osis::DynamicAspectKey::untyped(doc.clone())).get().unwrap(), before, "{name}");
    }
}

// spec/crdt.md §2.2 (total order on stamps): commits order by hybrid time, then ID; notes/api.md Commits: commits of one millisecond keep their order: a moment's places hold them all, and paging by a commit's place loses none
#[test]
fn one_moment_many_commits_lose_none_api_commits() {
    let c = clock();
    let db = osis::internals::create(cfg(0, MemStore::new(), &c)).unwrap();
    typed_any(&db, &["t:x.0"]);
    let k = kept(&db, &ak("t:x.0"));
    let t = db.commit_with(|w| { let t = w.create_held()?; keep_all(w, t); Ok(t) }).unwrap();
    let made: Vec<_> = (0..5).map(|i| {
        let id = commit_with(&db, |w| w.at(t, k.clone()).set(&Value::Int(i)));
        db.history(&Scope::Commit(id), osis::Start::Newest, 1).unwrap().items.remove(0)
    }).collect();
    let at = made[0].time;
    assert!(made.iter().all(|m| m.time == at), "the clock did not move");
    assert_eq!(made.windows(2).filter(|w| w[0].place < w[1].place).count(), 4, "in the order written");
    let newest_first: Vec<_> = made.iter().rev().map(|m| m.id).collect();
    let ids = |from| db.history(&one(t, &k), from, 10).unwrap().items.into_iter().map(|e| e.id).collect::<Vec<_>>();
    assert_eq!(ids(osis::Start::Newest), newest_first);
    assert_eq!(ids(osis::Start::Before(osis::Place::at(osis::Time(at.0 + 1)))), newest_first, "the moment holds them all");
    assert_eq!(ids(osis::Start::Before(osis::Place::at(at))), vec![], "all before none of them");
    // one by one, by a commit's place, both ways
    let (mut seen, mut from) = (Vec::new(), osis::Start::Newest);
    while let Some(e) = db.history(&one(t, &k), from, 1).unwrap().items.pop() {
        seen.push(e.id);
        from = osis::Start::Before(e.place);
    }
    assert_eq!(seen, newest_first);
    let (mut seen, mut from) = (Vec::new(), osis::Start::After(osis::Place::at(at)));
    while let Some(e) = db.history(&one(t, &k), from, 1).unwrap().items.pop() {
        seen.push(e.id);
        from = osis::Start::After(e.place);
    }
    assert_eq!(seen, made.iter().map(|m| m.id).collect::<Vec<_>>());
}

// spec/history.md §13 (Listed parts), notes/api.md Commits: a purged part is listed while it would
// be unpurged: on an aspect keeping history for good, a purged expiring write lists as purged until
// its expiry and not after, a purged permanent one for good
#[test]
fn purged_part_lists_until_its_expiry() {
    let c = clock();
    let db = osis::internals::create(cfg(0, MemStore::new(), &c)).unwrap();
    typed_any(&db, &["t:x.0"]);
    let k = ak("t:x.0");
    let t = db.commit_with(|w| w.create_held()).unwrap();
    db.commit_with(|w| w.at(t, osis::core::RETENTION).set(&setting(&[("t:x.0", osis::History::Forever)]))).unwrap();
    let set = |v: i64, expires: bool| {
        let mut w = db.write();
        w.at(t, kept(&db, &k)).ends(expires.then_some(osis::Time(T0 + 60_000))).set(&Value::Int(v)).unwrap();
        w.commit().unwrap().unwrap()
    };
    let (lasting, brief) = (set(0, false), set(1, true));
    set(2, false);
    for id in [lasting, brief] {
        db.commit_with(|w| w.at(t, kept(&db, &k)).purge(osis::Purge::Commit(id))).unwrap();
    }
    let listed = |db: &Osis| {
        let h = db.history(&Scope::Aspects(vec![(t, k.clone())]), osis::Start::Newest, usize::MAX).unwrap().items;
        h.iter().filter(|e| [lasting, brief].contains(&e.id)).map(|e| (e.id, matches!(part(e, t, &k).body, osis::Body::Purged(_)))).collect::<Vec<_>>()
    };
    assert_eq!(listed(&db), [(brief, true), (lasting, true)]);
    c.advance(61_000);
    db.engine(|e| e.tick().unwrap());
    assert_eq!(listed(&db), [(lasting, true)], "the expired one leaves the listing");
    c.advance(400 * 86_400_000);
    db.engine(|e| e.tick().unwrap());
    assert_eq!(listed(&db), [(lasting, true)], "a permanent one's for good");
}

// spec/overview.md (Commits: a commit holds at least 2 000 changes, of values of
// any size), notes/principles.md (Check scaling): the worst shape for the floor, one change on
// each of 2 000 different things (each its own secrets and framing), with one large value beside
// them (in blobs of its own, past `MAX_BLOB` itself), is one commit within `MAX_BLOB` that another
// node applies whole; and the work of making the things, writing that commit and applying it is
// linear in the things, every counted kind of it (engine phases and counts, perm's role walks,
// debug checks' walks included), counted at a tenth of the floor and at the floor.
#[ignore = "by hand: about 2 minutes, minting 2000 things, each a unit (issues/many-things-cost.md)"]
#[test]
fn changes_on_as_many_things() {
    // per kind summed over the three steps: which step does some work depends on size, not on a
    // per-step cost. The things are minted in four commits of n / 4 (at the floor 500 each), each
    // listing them in home: which make passes home's compaction trigger (a snapshot of its
    // holds.0, whose apply derives each listed thing's key at b) depends on the size, the
    // keys derived once per thing either way, and a superlinear step still shows in the sum.
    let total = |w: std::collections::BTreeMap<String, u64>| {
        let mut t = std::collections::BTreeMap::<String, u64>::new();
        for (k, n) in w {
            *t.entry(k.split_once(' ').map_or(k.clone(), |(_, kind)| kind.to_string())).or_default() += n;
        }
        t
    };
    let (small, big) = (total(commit_work(200)), total(commit_work(2_000)));
    // `linear` as notes/test-scale.md (Scale checks) has it: at 10n at most 15x + 15 the count at n
    let over: Vec<_> = big.iter().map(|(k, n)| (k, small.get(k).copied().unwrap_or(0), *n)).filter(|(_, s, b)| *b > 15 * s + 15).collect();
    assert!(over.is_empty(), "work at n and 10n (kind, n, 10n): {over:?}");
}

// spec/sync-set.md §2 (Cost), notes/principles.md (Check scaling): one commit on k things costs
// O(k) to write and to apply, every thing a unit of its own: each unit judges its own sections
// and its own header pass (`per_unit::opened::HeaderPass`), and read re-judges only the bodies
// that moved; and minting the things re-judges a seal kept out only where what it read moved
// (`retake: judged`). Counted at 16 and 160 things, sizes whose minting takes the same path.
#[test]
fn one_commit_on_n_things_costs_linear_work() {
    let pick = |w: std::collections::BTreeMap<String, u64>| -> std::collections::BTreeMap<String, u64> { w.into_iter().filter(|(k, _)| k.starts_with("write ") || k.starts_with("apply ") || k == "create retake: judged").collect() };
    let (small, big) = (pick(commit_work(16)), pick(commit_work(160)));
    let over: Vec<_> = big.iter().map(|(k, n)| (k, small.get(k).copied().unwrap_or(0), *n)).filter(|(_, s, b)| *b > 15 * s + 15).collect();
    assert!(over.is_empty(), "work at n and 10n (kind, n, 10n): {over:?}");
}

/// Per kind, the work of making `n` things (four commits, delivered), then of writing one
/// commit with a change on each of them beside one value past `MAX_BLOB`, and of applying it on
/// another node, which reads every value written.
fn commit_work(n: usize) -> std::collections::BTreeMap<String, u64> {
    use osis::internals::costs;
    let (a, b, _c) = shared();
    let mut work = std::collections::BTreeMap::new();
    let mut add = |side: &str, cs: Vec<(&'static str, std::time::Duration, u64)>| {
        for (k, _, n) in cs {
            work.insert(format!("{side} {k}"), n);
        }
    };
    let key = untyped("t:x.0");
    let big: Vec<u8> = (0..osis_base::format::MAX_BLOB + 1).map(|i| (i % 251) as u8).collect();
    // the large value's thing, made before the counts: its minting is the same at every n
    let large = a.commit_with(|w| w.create_held()).unwrap();
    costs::take();
    let mut things = Vec::new();
    while things.len() < n {
        let mut w = a.write();
        let k = (n - things.len()).min(n / 4);
        // plain: minted with the account as admin, whose keys they take
        things.extend((0..k).map(|_| w.create_held().unwrap()));
        w.commit().unwrap();
    }
    deliver(&a, &b);
    add("create", costs::take());
    let before: std::collections::BTreeSet<_> = a.engine(|e| e.commit_ids()).into_iter().collect();
    costs::take();
    let mut w = a.write();
    w.at(large, key.clone()).set(&osis::Value::Bytes(big.to_vec())).unwrap();
    for (i, t) in things.iter().enumerate() {
        w.at(*t, key.clone()).set(&Value::Int(i as i64)).unwrap();
    }
    w.commit().unwrap();
    add("write", costs::take());
    let new: Vec<_> = a.engine(|e| e.commit_ids()).into_iter().filter(|id| !before.contains(id)).collect();
    assert_eq!(new.len(), 1, "one commit");
    let pk = a.engine(|e| e.package(&new[0]).unwrap().unwrap());
    assert!(pk.bytes.len() <= osis_base::format::MAX_BLOB, "{} bytes", pk.bytes.len());
    costs::take();
    b.engine(|e| e.ingest(&pk.bytes, pk.blobs.clone()).unwrap());
    add("apply", costs::take());
    for (i, t) in things.iter().enumerate() {
        assert_eq!(b.at(*t, key.clone()).get().unwrap(), Some(Value::Int(i as i64)), "thing {i}");
    }
    assert_eq!(b.at(large, key).get().unwrap(), Some(Value::Bytes(big)));
    work
}
