#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! Re-examination of pending commits (`apply/waits.rs`): what `reexamine` leaves out must wait
//! for the same reason as a full examination would say (spec/commits.md §4).

use crate::common;
use common::*;
use osis_commit::CommitBlob;
use osis_base::{Tid, Value, Time};
use osis_engine::local_peer::LocalPeer;
use osis_engine::{Ingested, Mutation, Reason};
use osis_schema::{PurgeBy};

fn only(bytes: &[u8], h: &osis_commit::Header, keep: impl Fn(Tid, &str) -> bool) -> Vec<u8> {
    let mut b = CommitBlob::decode(bytes).unwrap();
    b.parts.retain(|p| keep(h.aspects[p.ai].tid, h.aspects[p.ai].ak.as_str()));
    b.encode()
}

type Mutate = Box<dyn Fn(&mut Mutation, Tid)>;

/// A commit writing `GONE` (under purge-by `r`, when given) and, when `reg`, `REG`.
fn mixed(gone: &'static str, reg: Option<&'static str>, r: Option<PurgeBy>) -> Mutate {
    Box::new(move |m, t| {
        if let Some(r) = r {
            m.purge_by(t, &GONE, r).unwrap();
        }
        m.set(t, &GONE, &s(gone)).unwrap();
        if let Some(v) = reg {
            m.set(t, &REG, &s(v)).unwrap();
        }
    })
}

/// Purgeable by any writer (`GONE` is purged on replace by `test_setting`).
fn by_writer() -> Option<PurgeBy> {
    Some(PurgeBy::Writer)
}

fn reg_only(p: &osis_engine::local_peer::Package) -> Vec<u8> {
    let b = CommitBlob::decode(&p.bytes).unwrap();
    let h = b.header.clone();
    only(&p.bytes, &h, |_, a| a == "t:reg.0")
}

// spec/commits.md §4, spec/history.md §2: a commit whose author may not write, one part withheld under purge on replace,
// gains nothing by it: the part held applies invalid, as does a later write. No setting governs
// fixed retention: a role-class part is never under purge on replace.
#[test]
fn forged_purge_on_replace_class_gives_no_rights() {
    let mut lp = net(3, 0);
    let t = new_shared(&mut lp, 0);
    let w = lp.peers[2].engine.tid();
    set_grant(&mut lp.peers[0].engine, t, w, Some(grant(osis_base::Role::Write)), None);
    sync(&mut lp, 0, 1);
    sync(&mut lp, 0, 2);
    sync(&mut lp, 2, 1);
    // peer 1 knows of peer 2's removal, peer 2 does not: it writes a part it withholds under at
    // most 0 with a part on `REG`, then a later write on `GONE`, both invalid at peer 1
    lp.advance(10);
    set_grant(&mut lp.peers[0].engine, t, w, None, None);
    sync(&mut lp, 0, 1);
    lp.advance(10);
    let mut m = Mutation::new();
    mixed("forged", Some("forged"), by_writer())(&mut m, t);
    let forged = lp.peers[2].commit(m).unwrap().unwrap();
    let pk = package_for(&mut lp, 2, 1, forged);
    lp.advance(10);
    let mut m = Mutation::new();
    mixed("later", None, None)(&mut m, t);
    let later = lp.peers[2].commit(m).unwrap().unwrap();
    let pl = package_for(&mut lp, 2, 1, later);
    lp.peers[1].receive(&reg_only(&pk), Vec::new()).unwrap();
    lp.deliver(1, &pl).unwrap();
    lp.peers[1].reexamine().unwrap();
    let e = &mut lp.peers[1].engine;
    assert!(e.pending().is_empty(), "{:?}", e.pending());
    assert_eq!(e.get(&t, &ak("t:reg.0")).unwrap(), Some(s("new")), "the part stays invalid");
    assert_eq!(e.get(&t, &ak("t:gone.0")).unwrap(), None, "so does the later write");
    assert!(osis_commit::retention::fixed_purge_by("roles.0").is_some());
}

/// `n` peers; peer 0's new thing `t`, peer 1 granted write on it (`writer`), all synced: built
/// once per `n` (`LocalPeer::cached`).
fn one_writer(n: usize) -> (LocalPeer, Tid) {
    LocalPeer::cached(&format!("waits::one_writer/{n}"), || {
        let mut lp = net(n, 0);
        let t = new_thing(&mut lp, 0);
        share(&mut lp, 0, t);
        writer(&mut lp, t, 1);
        lp.sync_all().unwrap();
        (lp, t)
    })
}

/// Gives peer `to` of `lp` write on `t` and every commit of peer 0.
fn writer(lp: &mut LocalPeer, t: Tid, to: usize) {
    let w = lp.peers[to].engine.tid();
    set_grant(&mut lp.peers[0].engine, t, w, Some(grant(osis_base::Role::Write)), None);
    sync(lp, 0, to);
}

// spec/commits.md §4 (Pending storage): 2, removed unknowingly, writes a paged part and a plain
// one; at 1 the plain part joins and the paged one waits for its pages in the stored copy. The
// removal coming drops the missing part as invalid: the copy brings nothing more, so it goes,
// and its pages are wanted no more (a walk goes with what keeps it).
#[test]
fn a_copy_whose_waiting_part_drops_as_invalid_goes() {
    let map: osis_base::ValueMap = (0..2000).map(|i| (Value::Str(format!("key {i:05}")), Value::Str("v".repeat(60)))).collect();
    let mut lp = net(3, 0);
    let t = new_shared(&mut lp, 0);
    let w = lp.peers[2].engine.tid();
    set_grant(&mut lp.peers[0].engine, t, w, Some(grant(osis_base::Role::Write)), None);
    sync(&mut lp, 0, 1);
    sync(&mut lp, 0, 2);
    lp.advance(10);
    set_grant(&mut lp.peers[0].engine, t, w, None, None);
    lp.advance(10);
    let mut m = Mutation::new();
    m.set(t, &REG, &s("forged")).unwrap();
    m.set(t, &BIG, &Value::Map(map)).unwrap();
    let id = lp.peers[2].commit(m).unwrap().unwrap();
    let pk = package_for(&mut lp, 2, 1, id);
    assert!(!pk.blobs.is_empty(), "paged");
    let e = &mut lp.peers[1].engine;
    assert_eq!(e.ingest(&pk.bytes, Vec::new()).unwrap(), Ingested::Applied(id));
    assert_eq!(e.pending(), vec![(id, Reason::WaitBlobs)]);
    assert!(pk.blobs.iter().any(|(b, _)| e.wants_blob(b)), "its pages wanted");
    sync(&mut lp, 0, 1);
    let e = &mut lp.peers[1].engine;
    assert_eq!(e.get(&t, &ak("t:reg.0")).unwrap(), Some(s("new")), "invalid now");
    assert!(e.pending().is_empty(), "{:?}", e.pending());
    assert!(e.blob_wants().unwrap().missing.is_empty(), "no page wanted");
}

// spec/sync-compaction.md §1, spec/crdt.md §4.8: an edit into an entry a removal or a `replace` of the map
// ended is hidden, not dead, until a compacting writer's sweep: then a snapshot carries neither its
// value nor the key, reads are unchanged, and its body goes under purge on replace while kept
// history keeps it.
#[test]
fn hidden_write_goes_at_compaction() {
    for (aspect, replace) in [(GONEMAP, false), (GONEMAP, true), (KEPTMAP, true)] {
        let k = aspect.name();
        let (mut lp, t) = one_writer(2);
        let op = |lp: &mut LocalPeer, i: usize, path: Vec<osis_crdt::PathSeg>, op: osis_crdt::Op| {
            let mut m = Mutation::new();
            m.op(t, &aspect, osis_crdt::PathOp { path, op }).unwrap();
            lp.peers[i].commit(m).unwrap().unwrap()
        };
        let key = || vec![osis_crdt::PathSeg::Key(s("SECRETKEY"))];
        op(&mut lp, 0, key(), osis_crdt::Op::Set(s("first")));
        lp.sync_all().unwrap();
        lp.advance(10);
        let after = if replace { Value::Map([(s("other"), s("x"))].into_iter().collect()) } else { Value::Map(Default::default()) };
        op(&mut lp, 0, vec![], if replace { osis_crdt::Op::Replace(after.clone()) } else { osis_crdt::Op::Remove(s("SECRETKEY")) });
        lp.advance(10);
        let edit = op(&mut lp, 1, key(), osis_crdt::Op::Set(s("HIDDENVAL")));
        // peer 0 holds the edit before peer 1 learns of the removal
        let pk = lp.peers[1].engine.package(&edit).unwrap().unwrap();
        lp.deliver(0, &pk).unwrap();
        let what = format!("{} replace {replace}", k.as_str());
        assert_eq!(lp.peers[0].engine.get(&t, &k).unwrap(), Some(after.clone()), "{what}");
        let carries = |lp: &mut LocalPeer, what: &[u8]| {
            let c = lp.peers[0].engine.snapshot(&t, &k).unwrap().unwrap();
            let pk = lp.peers[0].engine.package(&c).unwrap().unwrap();
            std::iter::once(&pk.bytes).chain(pk.blobs.iter().map(|(_, b)| b)).any(|b| b.windows(what.len()).any(|x| x == what))
        };
        assert!(!carries(&mut lp, b"HIDDENVAL"), "{what}: the value in a snapshot");
        assert!(!carries(&mut lp, b"SECRETKEY"), "{what}: the removed key in a snapshot");
        let kept = aspect.name() == KEPTMAP.name();
        assert_eq!(lp.peers[0].engine.body_not_dropped(&edit, &t, &k), kept, "{what}: the body covered, or kept as history");
        assert_eq!(lp.peers[0].engine.get(&t, &k).unwrap(), Some(after.clone()), "{what}");
        // the sweep is an ordinary commit: another holder reads and drops alike
        lp.sync_all().unwrap();
        assert_eq!(lp.peers[1].engine.body_not_dropped(&edit, &t, &k), kept, "{what}: the body at another holder");
        assert_eq!(lp.peers[1].engine.get(&t, &k).unwrap(), Some(after), "{what}");
    }
}

// spec/sync-compaction.md §1 (sweep): a creation is dead when a held valid snapshot's `Frontiers` reach its delta: a
// node that never received the entry's creation, holding a snapshot past it and an edit into it,
// sweeps the edit; without the snapshot it keeps it (the creation may arrive).
#[test]
fn sweep_by_a_snapshots_frontier() {
    let k = GONEMAP.name();
    for with_snapshot in [false, true] {
        let (mut lp, t) = one_writer(3);
        writer(&mut lp, t, 2);
        lp.sync_all().unwrap();
        let op = |lp: &mut LocalPeer, i: usize, path: Vec<osis_crdt::PathSeg>, op: osis_crdt::Op| {
            let mut m = Mutation::new();
            m.op(t, &GONEMAP, osis_crdt::PathOp { path, op }).unwrap();
            lp.peers[i].commit(m).unwrap().unwrap()
        };
        let key = || vec![osis_crdt::PathSeg::Key(s("SECRETKEY"))];
        // peer 0's entry reaches peer 1 only
        let put = op(&mut lp, 0, key(), osis_crdt::Op::Set(s("first")));
        let pk = lp.peers[0].engine.package(&put).unwrap().unwrap();
        lp.deliver(1, &pk).unwrap();
        lp.advance(10);
        let after = Value::Map([(s("other"), s("x"))].into_iter().collect());
        let over = op(&mut lp, 0, vec![], osis_crdt::Op::Replace(after.clone()));
        lp.advance(10);
        let edit = op(&mut lp, 1, key(), osis_crdt::Op::Set(s("HIDDENVAL")));
        let snap = lp.peers[0].engine.snapshot(&t, &k).unwrap().unwrap();
        let what = format!("snapshot {with_snapshot}");
        let deliver = |lp: &mut LocalPeer, from: usize, c: &osis_base::CommitId| {
            let pk = lp.peers[from].engine.package(c).unwrap().unwrap();
            lp.deliver(2, &pk).unwrap();
        };
        if with_snapshot {
            deliver(&mut lp, 0, &snap);
        } else {
            deliver(&mut lp, 0, &over);
        }
        deliver(&mut lp, 1, &edit);
        let e = &mut lp.peers[2].engine;
        assert!(!e.body_not_dropped(&put, &t, &k), "{what}: the creation's body never here");
        assert_eq!(e.get(&t, &k).unwrap(), Some(after.clone()), "{what}");
        let n = e.commit_ids().len();
        let mine = e.snapshot(&t, &k).unwrap().unwrap();
        assert_eq!(e.commit_ids().len(), n + 1 + usize::from(with_snapshot), "{what}: a sweep only past the snapshot");
        assert_eq!(e.get(&t, &k).unwrap(), Some(after.clone()), "{what}");
        let pk = e.package(&mine).unwrap().unwrap();
        let carries = std::iter::once(&pk.bytes).chain(pk.blobs.iter().map(|(_, b)| b)).any(|b| b.windows(9).any(|x| x == b"HIDDENVAL"));
        assert_eq!(carries, !with_snapshot, "{what}: the hidden value in the snapshot");
    }
}

// spec/sync-compaction.md §1: a sweep's lookups are per hidden record (the creating delta of each record
// lacking its creation), none for live ones; its walk is the state's, as the snapshot's.
#[test]
fn sweep_counts_hidden_records() {
    let k = ak("t:big.0");
    let counts = |n: usize| {
        let (mut lp, t) = one_writer(2);
        let keys: Vec<Value> = (0..n).map(|i| s(&format!("k{i}"))).collect();
        let mut m = Mutation::new();
        for key in &keys {
            m.op(t, &BIG, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(key.clone())], op: osis_crdt::Op::Set(s("a")) }).unwrap();
        }
        lp.peers[0].commit(m).unwrap().unwrap();
        lp.sync_all().unwrap();
        lp.advance(10);
        let mut m = Mutation::new();
        m.op(t, &BIG, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Replace(Value::Map(keys.iter().map(|k| (k.clone(), s("live"))).collect())) }).unwrap();
        lp.peers[0].commit(m).unwrap().unwrap();
        lp.advance(10);
        let mut m = Mutation::new();
        for key in &keys {
            m.op(t, &BIG, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(key.clone())], op: osis_crdt::Op::Set(s("b")) }).unwrap();
        }
        let edit = lp.peers[1].commit(m).unwrap().unwrap();
        let pk = lp.peers[1].engine.package(&edit).unwrap().unwrap();
        lp.deliver(0, &pk).unwrap();
        let want = lp.peers[0].engine.get(&t, &k).unwrap();
        let commits = lp.peers[0].engine.commit_ids().len();
        osis_base::costs::take();
        lp.peers[0].engine.snapshot(&t, &k).unwrap().unwrap();
        let looked = osis_base::costs::take().iter().find(|x| x.0 == "sweep: reflected").map_or(0, |x| x.2);
        assert_eq!(lp.peers[0].engine.commit_ids().len(), commits + 2, "a sweep and the snapshot");
        assert_eq!(lp.peers[0].engine.get(&t, &k).unwrap(), want);
        // again: n live entries, nothing hidden
        osis_base::costs::take();
        lp.advance(10);
        lp.peers[0].engine.snapshot(&t, &k).unwrap().unwrap();
        let again = osis_base::costs::take().iter().find(|x| x.0 == "sweep: reflected").map_or(0, |x| x.2);
        (looked, again)
    };
    // twice per hidden record: the probe whether to sweep, then the sweep's commit
    assert_eq!(counts(20), (40, 0));
    assert_eq!(counts(200), (400, 0));
}

// spec/sync-compaction.md §1: a sweep comes once for an edit hidden in a removed entry of text and not at all
// for the removal alone: a compaction does not write forever.
#[test]
fn sweep_of_removed_text_entry_ends() {
    let k = ak("t:docs.0");
    let (mut lp, t) = one_writer(2);
    let key = || vec![osis_crdt::PathSeg::Key(s("k"))];
    let op = |lp: &mut LocalPeer, i: usize, path: Vec<osis_crdt::PathSeg>, op: osis_crdt::Op| {
        let mut m = Mutation::new();
        m.op(t, &DOCS, osis_crdt::PathOp { path, op }).unwrap();
        lp.peers[i].commit(m).unwrap().unwrap();
    };
    op(&mut lp, 0, key(), osis_crdt::Op::Set(s("hello")));
    lp.sync_all().unwrap();
    lp.advance(10);
    let grew = |lp: &mut LocalPeer, i: usize| {
        let n = lp.peers[i].engine.commit_ids().len();
        lp.peers[i].engine.snapshot(&t, &k).unwrap().unwrap();
        lp.peers[i].engine.commit_ids().len() - n
    };
    op(&mut lp, 0, vec![], osis_crdt::Op::Remove(s("k")));
    assert_eq!(grew(&mut lp, 0), 1, "the removal alone: the snapshot, no sweep");
    lp.advance(10);
    op(&mut lp, 1, key(), osis_crdt::Op::Set(s("hello there")));
    lp.sync_all().unwrap();
    lp.advance(10);
    assert_eq!(grew(&mut lp, 0), 2, "a sweep and the snapshot");
    lp.sync_all().unwrap();
    for i in [0, 1, 0] {
        lp.advance(10);
        assert_eq!(grew(&mut lp, i), 1, "swept: the snapshot alone");
    }
}

// spec/sync-compaction.md §1: a record merely lacking its creation is no hidden one: a snapshot before the
// creation arrives leaves it, and the entry reads with the edit in it once it does.
#[test]
fn partial_receipt_survives_compaction() {
    let k = ak("t:big.0");
    let mut lp = net(3, 0);
    let t = new_thing(&mut lp, 0);
    writer(&mut lp, t, 1);
    writer(&mut lp, t, 2);
    lp.sync_all().unwrap();
    let mut m = Mutation::new();
    m.op(t, &BIG, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(s("k"))], op: osis_crdt::Op::Set(s("first")) }).unwrap();
    let put = lp.peers[0].commit(m).unwrap().unwrap();
    sync(&mut lp, 0, 1);
    lp.advance(10);
    let mut m = Mutation::new();
    m.op(t, &BIG, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(s("k"))], op: osis_crdt::Op::Set(s("edited")) }).unwrap();
    let edit = lp.peers[1].commit(m).unwrap().unwrap();
    let pk = lp.peers[1].engine.package(&edit).unwrap().unwrap();
    lp.deliver(2, &pk).unwrap();
    assert_eq!(lp.peers[2].engine.get(&t, &k).unwrap(), Some(Value::Map(Default::default())));
    let before = lp.peers[2].engine.commit_ids().len();
    lp.peers[2].engine.snapshot(&t, &k).unwrap().unwrap();
    assert_eq!(lp.peers[2].engine.commit_ids().len(), before + 1, "the snapshot alone, no sweep");
    let pk = lp.peers[0].engine.package(&put).unwrap().unwrap();
    lp.deliver(2, &pk).unwrap();
    assert_eq!(lp.peers[2].engine.get(&t, &k).unwrap(), Some(Value::Map([(s("k"), s("edited"))].into_iter().collect())));
}


// spec/crdt.md §4.2, §5.6: a removed or reset text entry's records go with their writes, so a
// snapshot never carries the removed key (a removal, a map `replace`, `remove_aspect`).
#[test]
fn removed_text_entry_key_goes() {
    for reset in [None, Some(osis_crdt::Op::Replace(Value::Map(Default::default()))), Some(osis_crdt::Op::RemoveAspect)] {
        let k = ak("t:docs.0");
        let mut lp = net(1, 0);
        let t = new_thing(&mut lp, 0);
        let mut m = Mutation::new();
        m.op(t, &DOCS, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(s("SECRETKEY"))], op: osis_crdt::Op::Set(s("hello")) }).unwrap();
        lp.peers[0].commit(m).unwrap().unwrap();
        lp.advance(10);
        let mut m = Mutation::new();
        let op = reset.clone().unwrap_or_else(|| osis_crdt::Op::Remove(s("SECRETKEY")));
        m.op(t, &DOCS, osis_crdt::PathOp { path: vec![], op }).unwrap();
        lp.peers[0].commit(m).unwrap().unwrap();
        let c = lp.peers[0].engine.snapshot(&t, &k).unwrap().unwrap();
        let pk = lp.peers[0].engine.package(&c).unwrap().unwrap();
        assert!(!std::iter::once(&pk.bytes).chain(pk.blobs.iter().map(|(_, b)| b)).any(|b| b.windows(9).any(|x| x == b"SECRETKEY")), "{reset:?}");
    }
}


/// Peer 1 holding `n` commits of peer 2's on peer 2's thing, each `ts` ahead past `MAX_DRIFT`
/// (pending for drift); the examinations an unrelated arrival costs, those its `ts` coming
/// within reach costs, and the pending left.
fn drift_work(n: usize) -> (u64, u64, usize) {
    let mut lp = net(3, 0);
    let t = new_shared(&mut lp, 0);
    sync(&mut lp, 0, 1);
    let t2 = new_shared(&mut lp, 2);
    sync(&mut lp, 2, 1);
    lp.peers[2].clock.advance(3 * osis_base::format::MAX_DRIFT_MS);
    for i in 0..n {
        let mut m = Mutation::new();
        m.set(t2, &REG, &s(&format!("v{i}"))).unwrap();
        let c = lp.peers[2].commit(m).unwrap().unwrap();
        let pk = lp.peers[2].engine.package(&c).unwrap().unwrap();
        assert!(matches!(lp.deliver(1, &pk).unwrap(), Ingested::Pending(_, Reason::Drift)));
    }
    let e0 = lp.peers[1].engine.examined();
    let mut m = Mutation::new();
    m.set(t, &REG, &s("unrelated")).unwrap();
    let c = lp.peers[0].commit(m).unwrap().unwrap();
    let pk = lp.peers[0].engine.package(&c).unwrap().unwrap();
    assert!(matches!(lp.deliver(1, &pk).unwrap(), Ingested::Applied(_)));
    let e1 = lp.peers[1].engine.examined();
    // its wake: the first `ts` within reach
    let at = lp.peers[1].engine.clock_next().expect("a wake for the drift").0;
    assert!(at <= lp.peers[2].engine.wall().0, "{at}");
    lp.peers[1].clock.advance(3 * osis_base::format::MAX_DRIFT_MS);
    lp.peers[1].tick().unwrap();
    (e1 - e0, lp.peers[1].engine.examined() - e1, lp.peers[1].engine.pending().len())
}

// spec/commits.md §4 (Unjudgeable: examined again when what it awaits arrives), notes/test-scale.md
// Scale; notes/sync-facade.md (Pending: one parking place keyed by the missing thing): a commit
// pending for its `ts` is examined by no arrival but the clock reaching it, so n and 10n of them
// cost an unrelated arrival nothing, and each is examined once when its time comes.
#[test]
fn pending_commits_wake_only_for_what_they_await() {
    for n in [3, 30] {
        let (unrelated, due, left) = drift_work(n);
        assert_eq!(unrelated, 0, "an unrelated arrival examines none of {n}");
        assert_eq!(due as usize, n, "each of {n} examined once when its time comes");
        assert_eq!(left, 0, "all applied");
    }
}

// spec/commits.md §4 (its `ts` is more than `MAX_DRIFT` ahead: pending until the clock reaches
// it), spec/history.md §9 (`expires: T`: at T every value-carrying write dies): the memo clock's
// next wake is the earliest of every kind, a pending `ts` and an expiry either side of it.
#[test]
fn the_next_wake_is_the_earliest_of_every_kind() {
    let mut lp = net(3, 0);
    let mine = new_shared(&mut lp, 1);
    let t2 = new_shared(&mut lp, 2);
    sync(&mut lp, 2, 1);
    lp.peers[2].clock.advance(3 * osis_base::format::MAX_DRIFT_MS);
    let mut m = Mutation::new();
    m.set(t2, &REG, &s("ahead")).unwrap();
    let c = lp.peers[2].commit(m).unwrap().unwrap();
    let pk = lp.peers[2].engine.package(&c).unwrap().unwrap();
    assert!(matches!(lp.deliver(1, &pk).unwrap(), Ingested::Pending(_, Reason::Drift)));
    let drift = lp.peers[1].engine.clock_next().expect("a wake for the drift").0;
    let now = lp.peers[1].engine.wall().0;
    let mut expire = |at: u64| {
        let mut m = Mutation::new();
        m.set(mine, &REG, &s(&at.to_string())).unwrap();
        m.expires_all(Time(at));
        lp.peers[1].commit(m).unwrap().unwrap();
        lp.peers[1].engine.clock_next().map(|t| t.0)
    };
    assert_eq!(expire(drift + 1_000), Some(drift), "an expiry after the drift wake");
    assert!(now + 1_000 < drift);
    assert_eq!(expire(now + 1_000), Some(now + 1_000), "an expiry before it");
}

/// Peer 1 holding `n` commits of each of two strangers (peers 2 and 3, never met), pending for
/// their authors' records: the examinations learning peer 2's records costs, and how many still
/// await a record after (peer 2's then wait for its thing, which peer 1 does not read, to enter).
fn record_work(n: usize) -> (u64, usize) {
    let mut lp = net(4, 0);
    let mut recs = Vec::new();
    for k in [2, 3] {
        let t = new_thing(&mut lp, k);
        for i in 0..n {
            let mut m = Mutation::new();
            m.set(t, &REG, &s(&format!("v{i}"))).unwrap();
            let c = lp.peers[k].commit(m).unwrap().unwrap();
            let pk = lp.peers[k].engine.package(&c).unwrap().unwrap();
            // whole: no unit peer 1 syncs carries a stranger's writes
            let r = lp.deliver_any(1, &pk).unwrap();
            assert!(matches!(r, Ingested::Pending(_, Reason::MissingChain(_) | Reason::UnknownCreated(_))), "{r:?}");
        }
        let me = lp.peers[k].engine.tid();
        recs.push([me, lp.peers[k].engine.tid(), t].iter().filter_map(|x| lp.peers[k].engine.core.created(x).cloned()).collect::<Vec<_>>());
    }
    let e0 = lp.peers[1].engine.examined();
    lp.peers[1].engine.learn_records(recs.swap_remove(0)).unwrap();
    let pending = lp.peers[1].engine.pending();
    assert!(pending.iter().filter(|(_, r)| matches!(r, Reason::Outside(_))).count() <= n, "{pending:?}");
    (lp.peers[1].engine.examined() - e0, pending.iter().filter(|(_, r)| !matches!(r, Reason::Outside(_))).count())
}

// spec/commits.md §4 (Unjudgeable), notes/sync-facade.md (Pending): a record arriving examines
// only the commits parked under it, never those awaiting another.
#[test]
fn a_record_examines_only_what_awaits_it() {
    for n in [3, 30] {
        let (examined, left) = record_work(n);
        assert!(examined as usize >= n && examined as usize <= 2 * n, "{examined} examinations for {n} awaiting the record, {n} awaiting another");
        assert_eq!(left, n, "those of the other stranger still pend");
    }
}

/// Peer 0 writes one commit on its `x` and on peer 1's `y` (0 a writer there by a grant); peer 2
/// (a reader of `y`) holds all but `x`'s creation, the grant and the commit, then the commit: what it pends for
/// there, then whether 2 reads 0's write on `y` once the grant came. `x`'s tid drawn below `y`'s
/// or above it, so either part may be examined first.
fn record_and_reach(x_below: bool) -> (Reason, Tid, Option<Value>) {
    use osis_base::Role;
    use osis_schema::core_types::Grant;
    let mut lp = net(3, 0);
    let a = lp.peers[0].engine.tid();
    sync(&mut lp, 0, 1);
    let y = new_thing(&mut lp, 1);
    // 2 reads y
    let r = lp.peers[2].engine.tid();
    lp.peers[1].engine.grant(&y, &r, &Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None }).unwrap();
    sync(&mut lp, 1, 0);
    let grant = *lp.peers[1].engine.grant(&y, &a, &Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None }).unwrap().commits.last().unwrap();
    let grant = package_for(&mut lp, 1, 2, grant);
    sync(&mut lp, 1, 0);
    // 2 reads x too: else no unit it syncs carries the commit's part on x
    let x = loop {
        let admin = lp.peers[0].engine.tid();
        let mut m = Mutation::new();
        let x = lp.peers[0].engine.new_thing(&mut m, admin);
        if (x < y) == x_below {
            m.set(x, &REG, &s("new")).unwrap();
            m.set(x, &osis_schema::core_types::RETENTION, &test_setting()).unwrap();
            lp.peers[0].commit(m).unwrap();
            lp.hold(x);
            break x;
        }
    };
    // x's minting: 2 syncs no unit of x yet
    let xc = minting_of(&mut lp, 0, x);
    // 2 is told of its grant on y (`tell_unless_held`)
    lp.tell_unless_held(2).unwrap();
    lp.hold_tells(true);
    lp.peers[0].engine.grant(&x, &r, &Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None }).unwrap();
    let mut m = Mutation::new();
    m.set(y, &REG, &s("y")).unwrap();
    m.set(x, &REG, &s("x")).unwrap();
    let c = lp.peers[0].commit(m).unwrap().unwrap();
    let held_back = [grant.id, xc.id, c];
    // what 1 and 0 send 2, again while what it syncs grows; x's units among them, as 2
    // syncs once it holds x's record (held back here)
    let xs: osis_engine::local_peer::Synced = lp.peers[0].engine.unit_head(&x).unwrap().map(|_| (osis_engine::sync::Unit::thing(x), osis_engine::sync::Holding::Read)).into_iter().collect();
    let mut seen = xs.clone();
    let mut pks: Vec<_> = Vec::new();
    loop {
        let synced = lp.synced(2).unwrap();
        if !osis_engine::local_peer::join(&mut seen, &synced) && !pks.is_empty() {
            break;
        }
        pks = [1, 0].into_iter().flat_map(|i| lp.packages_under(i, &seen).unwrap()).collect();
        for p in pks.iter().filter(|p| !held_back.contains(&p.id)) {
            lp.deliver(2, p).unwrap();
        }
    }
    let cp = pks.iter().find(|p| p.id == c).unwrap();
    let Ingested::Pending(_, r) = lp.deliver(2, cp).unwrap() else { panic!("pends") };
    lp.hold_tells(false);
    lp.deliver(2, &grant).unwrap();
    (r, x, lp.peers[2].engine.get(&y, &ak("t:reg.0")).unwrap())
}

// spec/commits.md §4 (Unjudgeable; Judged again): a commit thrown out whole, one part awaiting
// its thing's record and another a reach, is examined again when the reach comes, whichever its
// first reason names: the reachable part applies, the other waits for its record.
#[test]
fn a_reach_wakes_a_commit_awaiting_a_record_too() {
    let mut firsts = std::collections::BTreeSet::new();
    for x_below in [false, true] {
        let (r, x, got) = record_and_reach(x_below);
        firsts.insert(matches!(r, Reason::UnknownCreated(t) if t == x));
        assert_eq!(got, Some(s("y")), "x below y {x_below}, first {r:?}: the grant lets y's part apply");
    }
    assert!(firsts.contains(&true), "a first reason naming x's record was reached: {firsts:?}");
}

// spec/commits.md §4 (Judged again: the clock reaching its expiry): a commit awaiting a record
// whose expiry passes is examined then, once; past it the clock wakes it no more, so no timer is
// due for good.
#[test]
fn an_expiry_passed_while_pending_sets_no_timer() {
    let mut lp = net(2, 0);
    // 1 reads t, its record away
    let t = new_shared(&mut lp, 0);
    let mut m = Mutation::new();
    m.set(t, &REG, &s("brief")).unwrap();
    let at = lp.peers[0].engine.wall().0 + 3_600_000;
    m.expires(t, &REG, Time(at)).unwrap();
    let c = lp.peers[0].commit(m).unwrap().unwrap();
    let pk = packages_to(&mut lp, 0, 1).into_iter().find(|p| p.id == c).unwrap();
    // nor has its grant's fire come
    lp.hold_tells(true);
    assert!(matches!(lp.deliver(1, &pk).unwrap(), Ingested::Pending(..)));
    assert!(lp.peers[1].engine.clock_next().is_some_and(|x| x.0 <= at), "a wake at its expiry");
    lp.peers[1].clock.advance(2 * 3_600_000);
    lp.peers[1].tick().unwrap();
    let now = lp.peers[1].engine.wall().0;
    assert!(lp.peers[1].engine.clock_next().is_none_or(|x| x.0 > now) && !lp.peers[1].engine.timers_due(), "nothing due once it passed");
}

/// Peer `i`'s commit minting `t`, whole, as `t`'s thing unit carries it.
fn minting_of(lp: &mut LocalPeer, i: usize, t: Tid) -> osis_engine::local_peer::Package {
    let e = &mut lp.peers[i].engine;
    let c = e.commit_ids().into_iter().find(|c| e.header(c).is_some_and(|h| h.aspects.iter().any(|a| a.tid == t && a.ak.as_str() == "created.0"))).unwrap();
    e.package(&c).unwrap().unwrap()
}

/// Peer 1, a node of peer 0's account, holds U; peer 0 makes X and commits C writing U and X:
/// U, X, C, C's package (whole: U's and X's thing units carry it) and X's minting, none given
/// to peer 1, which holds the commits giving X its keysets, waiting for X's record. Built once
/// (`LocalPeer::cached`).
fn record_away() -> (LocalPeer, (Tid, Tid, osis_base::CommitId, osis_engine::local_peer::Package, osis_engine::local_peer::Package)) {
    LocalPeer::cached("waits::record_away", || {
        let mut lp = net_one(2);
        let u = new_shared(&mut lp, 0);
        sync(&mut lp, 0, 1);
        let x = new_shared(&mut lp, 0);
        let xc = minting_of(&mut lp, 0, x);
        for pk in packages_for(&mut lp, 0, 1) {
            if lp.peers[0].engine.writes_keyset(&x, &pk.id) {
                assert!(matches!(lp.peers[1].engine.ingest(&pk.bytes, Vec::new()).unwrap(), Ingested::Pending(..)), "X's steps wait for its record");
            }
        }
        let mut m = Mutation::new();
        m.set(u, &REG, &s("u")).unwrap();
        m.set(x, &REG, &s("x")).unwrap();
        let c = lp.peers[0].commit(m).unwrap().unwrap();
        let cp = lp.peers[0].engine.package(&c).unwrap().unwrap();
        (lp, (u, x, c, cp, xc))
    })
}

// spec/commits.md §4 (Unjudgeable; Judged again): an applied commit with parts on two things
// whose records are away: each part joins when its own record comes, whichever comes first.
#[test]
fn each_waiting_part_joins_at_its_own_record() {
    for first in [0, 1] {
        let mut lp = net_one(2); // 1 a node of 0's account
        let u = new_thing(&mut lp, 0);
        sync(&mut lp, 0, 1);
        let mut made = Vec::new();
        for _ in 0..2 {
            let t = new_thing(&mut lp, 0);
            let pk = minting_of(&mut lp, 0, t);
            made.push((t, pk));
        }
        let mut m = Mutation::new();
        m.set(u, &REG, &s("u")).unwrap();
        for (t, _) in &made {
            m.set(*t, &REG, &s("c")).unwrap();
        }
        let c = lp.peers[0].commit(m).unwrap().unwrap();
        let cp = lp.peers[0].engine.package(&c).unwrap().unwrap();
        let e = &mut lp.peers[1].engine;
        assert_eq!(e.ingest(&cp.bytes, Vec::new()).unwrap(), Ingested::Applied(c));
        let (t, pk) = &made[first];
        e.ingest(&pk.bytes, Vec::new()).unwrap();
        assert_eq!(e.get(t, &ak("t:reg.0")).unwrap(), Some(s("c")), "{first}: its part joins, the other still away");
    }
}

// spec/commits.md §4 (Unjudgeable; Judged again), notes/sync-facade.md Blob waits: a
// commit with a paged part whose pages are away and a part whose thing's record is away: the
// record coming joins its part without decoding the paged part again (its walk still lacks
// pages: none of its held pages read), and the pages coming join theirs. Fails with the paged
// part decoded at each examination.
#[test]
fn a_record_joins_its_part_beside_a_part_waiting_for_pages() {
    let map: osis_base::ValueMap = (0..2000).map(|i| (Value::Str(format!("key {i:05}")), Value::Str("v".repeat(60)))).collect();
    let mut lp = net_one(2); // 1 a node of 0's account
    let u = new_thing(&mut lp, 0);
    sync(&mut lp, 0, 1);
    let t = new_thing(&mut lp, 0);
    let tc = minting_of(&mut lp, 0, t);
    let mut m = Mutation::new();
    m.set(u, &BIG, &Value::Map(map.clone())).unwrap();
    m.set(t, &REG, &s("t")).unwrap();
    let c = lp.peers[0].commit(m).unwrap().unwrap();
    let cp = lp.peers[0].engine.package(&c).unwrap().unwrap();
    assert!(!cp.blobs.is_empty(), "paged");
    let e = &mut lp.peers[1].engine;
    e.ingest(&cp.bytes, Vec::new()).unwrap();
    assert!(e.pending().iter().any(|x| x.0 == c), "its parts wait");
    // half the pages its walk asks for: some held, more wanted
    let held: std::collections::BTreeMap<_, _> = cp.blobs.iter().cloned().collect();
    let mut give: Vec<_> = e.blob_wants().unwrap().missing.iter().filter_map(|b| held.get(b).map(|x| (*b, x.clone()))).collect();
    give.truncate(give.len() / 2);
    assert!(!give.is_empty());
    e.put_blobs(give).unwrap();
    assert!(e.blob_wants().unwrap().missing.iter().any(|b| held.contains_key(b)), "more pages wanted");
    osis_base::costs::take();
    e.ingest(&tc.bytes, Vec::new()).unwrap();
    let costs = osis_base::costs::take();
    let read = costs.iter().find(|x| x.0 == "pages read").map_or(0, |x| x.2);
    assert_eq!(e.get(&t, &ak("t:reg.0")).unwrap(), Some(s("t")), "the record's part joins");
    assert_eq!(e.get_typed(&u, &BIG).unwrap(), None, "the paged part still waits");
    assert_eq!(read, 0, "the paged part not decoded again");
    e.put_blobs(cp.blobs.clone()).unwrap();
    assert_eq!(e.get_typed(&u, &BIG).unwrap(), Some(Value::Map(map)));
    assert!(e.pending().is_empty(), "{:?}", e.pending());
}

// spec/commits.md §4 (Pending storage): the waiting part is kept only while a carrier is; with
// its last carrier gone it counts as never received, and a copy brings it again.
#[test]
fn an_applied_commits_waiting_part_goes_with_its_carrier() {
    let (mut lp, (_, x, c, cp, xc)) = record_away();
    let e = &mut lp.peers[1].engine;
    e.ingest(&cp.bytes, Vec::new()).unwrap();
    assert!(e.release_entry(&c).unwrap());
    e.ingest(&xc.bytes, Vec::new()).unwrap();
    assert_eq!(e.get(&x, &ak("t:reg.0")).unwrap(), Some(s("new")), "never received");
    e.ingest(&cp.bytes, Vec::new()).unwrap();
    assert_eq!(e.get(&x, &ak("t:reg.0")).unwrap(), Some(s("x")), "a copy brings it");
    assert!(e.pending().is_empty(), "{:?}", e.pending());
}

// spec/commits.md §4 (Unjudgeable: every arrival that applies examines again what waits for
// it; a node applies in one storage transaction): one failed write (the device stays up) at any
// write of the arrival letting a pending commit be judged closes the node; opened again, that
// commit is judged as an open judges every pending commit: at the next tick, or when a copy comes again
#[test]
fn a_failed_write_in_a_waking_arrival_leaves_the_wait_due() {
    for again in [true, false] {
        for n in 0.. {
            let mut lp = net(3, 0);
            let t = new_thing(&mut lp, 0);
            let (w, r) = (lp.peers[1].engine.tid(), lp.peers[2].engine.tid());
            set_grant(&mut lp.peers[0].engine, t, r, Some(grant(osis_base::Role::Read)), None);
            sync(&mut lp, 0, 2);
            let g = set_grant(&mut lp.peers[0].engine, t, w, Some(grant(osis_base::Role::Write)), None);
            sync(&mut lp, 0, 1);
            let mut m = Mutation::new();
            m.set(t, &REG, &s("written")).unwrap();
            let c = lp.peers[1].commit(m).unwrap().unwrap();
            let cp = lp.peers[1].engine.package(&c).unwrap().unwrap();
            let gp = lp.peers[0].engine.package(&g).unwrap().unwrap();
            // the writer's grant not held: its write waits
            let got = lp.peers[2].engine.ingest(&cp.bytes, cp.blobs.clone()).unwrap();
            assert_eq!(got, Ingested::Pending(c, Reason::MissingChain(w)));
            let p = &mut lp.peers[2];
            p.backend.faults().at(n, osis_store::Fault::Fail);
            let res = p.engine.ingest(&gp.bytes, gp.blobs.clone());
            if p.backend.faults().writes() <= n {
                assert_eq!(res.unwrap(), Ingested::Applied(g));
                assert!(n >= 2, "the grant and the write's wake are two transactions: {n}");
                break;
            }
            p.backend.faults().revive();
            // the failed write closed the node: it opens again
            assert!(p.engine.closed(), "write {n}");
            p.restart(n).unwrap();
            let e = &mut p.engine;
            // the grant again, as a peer gives what failed (a duplicate where it landed)
            e.ingest(&gp.bytes, gp.blobs.clone()).unwrap();
            if again {
                e.ingest(&cp.bytes, cp.blobs.clone()).unwrap();
            } else {
                e.tick().unwrap();
            }
            assert!(e.pending().is_empty(), "write {n} (copy again: {again}): {:?}", e.pending());
            assert_eq!(e.get(&t, &ak("t:reg.0")).unwrap(), Some(s("written")), "write {n}");
        }
    }
}
