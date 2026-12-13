//! Forks over real connections (spec/validity.md §5.2 Sides): what a side chosen
//! makes valid reaches the node. Beside core/engine/tests/it/forks.rs, the other place outside
//! the API layer that names sides (tools/policy.py, the coherence rule).

use crate::harness::Step::*;
use crate::harness::history::{Gives, Holder, value_ak, world_of};
use crate::harness::{World, grant};
use osis_base::{Role, Tid, Value};
use osis_crdt::{Op, PathOp, PathSeg};
use osis_engine::Mutation;
use osis_engine::flows::Lowering;
use osis_schema::Codec;
use osis_schema::core_types as ct;
use std::collections::BTreeSet;

/// The grant writes engine `e` trusts (spec/validity.md §5.1 Trust set), read off its forks:
/// the harness's oracles compare nodes on one side only (`World::unreached_must_holds`).
pub(crate) fn trust_set(e: &osis_engine::Engine) -> BTreeSet<(osis_base::CommitId, u32, osis_base::Holder)> {
    e.forks(usize::MAX).0.into_iter().filter(|d| d.side.is_some_and(|s| s.trust)).map(|d| (d.commit, d.op, d.holder)).collect()
}

/// The things engine `e` reports a fork on: the pending quiet check counts an epoch of one as
/// excluded (`World::stuck_at_quiet`).
pub(crate) fn forked_things(e: &osis_engine::Engine) -> BTreeSet<Tid> {
    e.forks(usize::MAX).0.into_iter().map(|d| d.target).collect()
}

// spec/validity.md §5.2 A side is an answer (what the new reading makes valid and the node lacks
// is fetched like anything newly valid), spec/validity.md §4 What gives: admins a (node 0) and b
// (node 1) of T remove each other apart; reader c (node 2) holds b's removal first, so it stands
// on b's side. a then writes a value and floods T with role commits: on b's side they give c
// nothing, yet c holds each whole, and the value, under a's epoch, waits (excluded, §5.4). c
// takes a's side: over real connections, with nothing written since, it reads the value.
#[test]
fn switching_sides_fetches_what_the_new_side_makes_valid() {
    let mut w = world_of(0, 3, 3);
    w.cap = crate::harness::WIDE_CAP;
    w.expect(|_, k| matches!(k, osis_schema::core_types::NotificationKind::Fork(_)));
    let _ = crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Writes), Grant(0, 0, 2, Gives::Reads), Run], String::new());
    let t = w.history.things[0].0;
    let (a, b) = (w.node(0).account.unwrap(), w.node(1).account.unwrap());
    w.write(0, |e| e.grant(&t, &b, &grant(Role::Admin))).unwrap();
    let _ = crate::harness::play(&mut w, &[Run, Partition(0, 1), Partition(0, 2), Run], String::new());
    w.write(1, |e| e.lower(&t, &Lowering { holder: a, new: None, retain: None })).unwrap();
    w.write(0, |e| e.lower(&t, &Lowering { holder: b, new: None, retain: None })).unwrap();
    w.run();
    let x = Value::Str("a's".into());
    w.write(0, |e| {
        let mut m = Mutation::new();
        m.set(t, &value_ak(), &x).unwrap();
        e.commit(m).unwrap()
    });
    let admin = grant(Role::Admin);
    let flood: Vec<_> = (0..12u8)
        .map(|i| {
            w.write(0, |e| {
                let mut m = Mutation::new();
                m.op(t, &ct::ROLES, PathOp { path: vec![PathSeg::Key(Value::Weak(Tid::from_bytes([i; 15])))], op: Op::Put(admin.to_value()) }).unwrap();
                e.commit(m).unwrap().expect("a role commit")
            })
        })
        .collect();
    let _ = crate::harness::play(&mut w, &[Run, Heal, Run], String::new());
    let reads = |w: &mut World, i: usize| w.engine(i).get(&t, &value_ak()).unwrap();
    let held = |w: &mut World| flood.iter().filter(|f| w.engine(2).holds_commit(f)).count();
    assert_eq!(reads(&mut w, 0), Some(x.clone()), "a reads its own write");
    let roster = w.engine(2).roster(&t);
    assert!(!roster.contains_key(&a) && roster.contains_key(&b), "c on b's side");
    assert_ne!(reads(&mut w, 2), Some(x.clone()), "a's write excluded on b's side");
    assert_eq!(held(&mut w), flood.len(), "c holds a's flood whole, though it gives nothing");
    let (ds, _) = w.engine(2).forks(usize::MAX);
    assert_eq!(ds.len(), 1, "{ds:?}");
    let d = &ds[0];
    // a's side: trust a's removal of b, or not b's of a
    let trust = d.holder == osis_base::Holder::from(b);
    w.write(2, |e| e.choose(d.commit, d.op, d.holder, trust)).unwrap();
    let roster = w.engine(2).roster(&t);
    assert!(roster.contains_key(&a) && !roster.contains_key(&b), "c on a's side");
    w.run();
    assert_eq!(reads(&mut w, 2), Some(x), "a's write fetched");
}

// spec/crypto.md §4 Who wraps under what, spec/sync-judgement.md §4 Own store: admins a (node 0)
// and b (node 1) of T remove each other apart; writer c (node 2), holding a's removal alone,
// logs its own write x, made before the fork, afresh (its entry lost) under a's new epoch. It
// takes b's side: that epoch is no wrap for T there (b's side holds none of its secrets), so c
// logs x again under a wrap of b's side and its entry under a's epoch leaves. Fails with an
// entry's wrap not judged (it is stamped in place under b's side's head, and no reader on b's side
// opens c's log of x: world seeds 953788512289, 29738303640).
#[test]
fn a_side_taken_logs_again_what_was_wrapped_under_the_other_sides_epoch() {
    let mut w = world_of(0, 3, 3);
    w.cap = crate::harness::WIDE_CAP;
    w.expect(|_, k| matches!(k, osis_schema::core_types::NotificationKind::Fork(_)));
    let _ = crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Writes), Grant(0, 0, 2, Gives::Writes), Run], String::new());
    let t = w.history.things[0].0;
    let s = osis_engine::sync::Unit::thing(t);
    let (a, b) = (w.node(0).account.unwrap(), w.node(1).account.unwrap());
    w.write(0, |e| e.grant(&t, &b, &grant(Role::Admin))).unwrap();
    let x = write_own(&mut w, 2, t, 0);
    let _ = crate::harness::play(&mut w, &[Run, Partition(0, 1), Partition(1, 2), Run], String::new());
    w.write(1, |e| e.lower(&t, &Lowering { holder: a, new: None, retain: None })).unwrap();
    w.write(0, |e| e.lower(&t, &Lowering { holder: b, new: None, retain: None })).unwrap();
    w.run();
    assert!(!w.engine(2).roster(&t).contains_key(&b), "c holds a's removal of b");
    let entries = |w: &mut World| -> Vec<osis_sync::types::Entry> { w.store(2).entries(&s).unwrap().into_iter().filter(|e| e.own && w.engine(2).blob_commit(&e.blob) == Some(x)).collect() };
    // c's log of x lost: logged afresh under a's epoch
    let mut st = w.store(2).clone();
    for e in entries(&mut w) {
        st.unlog_entry(&s, &e.blob).unwrap();
    }
    w.write(2, |_| ());
    w.run();
    let under_a = entries(&mut w);
    assert!(!under_a.is_empty(), "c logs x again");
    let _ = crate::harness::play(&mut w, &[Heal, Run], String::new());
    let (ds, _) = w.engine(2).forks(usize::MAX);
    assert_eq!(ds.len(), 1, "{ds:?}");
    let d = &ds[0];
    // b's side: trust b's removal of a, or not a's of b
    let trust = d.holder == osis_base::Holder::from(a);
    w.write(2, |e| e.choose(d.commit, d.op, d.holder, trust)).unwrap();
    w.run();
    assert!(!w.engine(2).roster(&t).contains_key(&a), "c on b's side");
    let now = entries(&mut w);
    assert!(!now.is_empty(), "c logs x");
    for e in &now {
        assert!(!under_a.iter().any(|o| o.blob == e.blob && o.wrap == e.wrap), "c's log of x under a's epoch stays");
        assert!(w.engine(2).wrap_for(&s, &e.blob, &e.wrap).unwrap(), "c's log of x under a wrap of b's side");
    }
}

/// Node `i` writes a value under its own key `n` of thing `t`: the commit.
fn write_own(w: &mut World, i: usize, t: Tid, n: usize) -> osis_base::CommitId {
    w.write(i, |e| {
        let mut m = Mutation::new();
        m.set(t, &osis_base::Ak::new(format!("u:n{i}.{n}")).unwrap(), &Value::Int(n as i64)).unwrap();
        e.commit(m).unwrap().expect("a commit")
    })
}

// notes/forks-principle.md (The store), notes/forks-store.md (One view; At a store),
// spec/sync-store.md §3 Head, §6 Delete: admins a (node 0) and b (node 1) of T remove each other
// apart; node 3, another node of a's account, holds a's removal first (held first), and node 4,
// of b's, b's, the earlier (no order: pending until it takes b's side, as its user would, before
// the end). Then each side's members reach one another only through store node 2, which
// keeps T's unit in a blind store and comes to hold both removals in an order drawn per seed (both at once,
// or either side first). Drawn per seed too: once the store holds the fork, one side removes the
// store's holder (none, the side the store holds first, or the other), and one side's reader
// is cut from the store while its side rotates three times. Each side writes and rotates at
// random, before and after the store joins. Each reader of a side keeping the store's holder
// holds every write of its side made after the fork (served through the store: opened there by
// its own side's head, its stamps taken under it, caught up from three rotations behind) and none
// of the other side's (no key crosses); then b, removed on a's side, signs a Delete of every entry
// the store holds with its own head write key: where a's side keeps the store's holder, every
// entry of a's side's writes after the fork stays. Fails with the store judging by its own reading alone (a side's stamps refused, its
// reader not served), with a Delete taken under any head write key (b deletes a's side's writes),
// with an open of the head by one head sync key alone (a side's members served outdated), with a
// reader behind its side's head left behind: its outdated open served only the store's own
// superseding entries, served out by the store's own roles, or the peer's proofs judged without
// their copies; or with the store dropping its sync secrets once its own side removes its holder
// though the other keeps it. Every history starts from one fork (`fork`), built once per process.
// Seeds: OSIS_SYNC_START, OSIS_SYNC_SEEDS (default 0..4; 0..40 under OSIS_FULL=1).
#[test]
#[ignore = "property"]
fn a_store_serves_every_side_of_a_fork_plain() {
    let seeds = osis_base::testenv::Seeds::from_env("OSIS_SYNC_START", "OSIS_SYNC_SEEDS", osis_base::testenv::large(0..40));
    seeds.run("a_store_serves_every_side_of_a_fork_plain", |s| format!("OSIS_SYNC_START={s} OSIS_SYNC_SEEDS=1"), fork_store);
}

// notes/sync-driver.md, Failures (security: no peer's data closes a node): a store whose trial
// of a side refuses (`Core::trial_fault`) sets T aside, its head established by none, and stays
// open. Fails with the trial's refusal an error of the reads judging T's head (`Engine::unit_head`):
// a sync step fails and closes the store.
#[test]
fn a_refused_trial_sets_its_thing_aside_and_the_store_stays_open() {
    let (mut w, (t, _, _)) = crate::harness::fixture_with("forks::fork", fork);
    w.expect(|_, k| matches!(k, osis_schema::core_types::NotificationKind::Store(_)));
    w.engine(2).core.trial_fault = true;
    for m in [0, 1] {
        w.rejoin(m, 2);
    }
    w.run();
    assert!(!w.engine(2).closed(), "the store stays open");
    assert!(w.engine(2).unit_head(&t).unwrap().is_some_and(|o| !o.established), "T set aside");
}

/// Admin node `i` rotates T (thing 0) once: it gives a fresh actor read and removes it.
fn rotate_once(w: &mut World, i: usize) {
    let k = w.history.things.len();
    let _ = crate::harness::play(w, &[New(i), Rotate(i, k), Give(i, 0, Holder::Thing(k), Gives::Reads), Remove(i, 0, Holder::Thing(k)), Run], String::new());
}

/// The fork every history of `a_store_serves_every_side_of_a_fork_plain` starts from, built once
/// per process: admins a (node 0) and b (node 1) of T (thing 0), store node 2 holding T to sync,
/// nodes 3 and 4 a second node of a's account and of b's; every pair apart, a and b remove each
/// other. T, a and b.
fn fork() -> (World, (Tid, Tid, Tid)) {
    let mut w = world_of(0, 3, 5);
    w.cap = crate::harness::WIDE_CAP;
    w.expect(|_, k| matches!(k, osis_schema::core_types::NotificationKind::Fork(_)));
    let _ = crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Writes), Grant(0, 0, 2, Gives::Syncs), Run], String::new());
    let t = w.history.things[0].0;
    let (a, b) = (w.node(0).account.unwrap(), w.node(1).account.unwrap());
    w.write(0, |e| e.grant(&t, &b, &grant(Role::Admin))).unwrap();
    w.run();
    // each side apart, the store with neither
    for (x, y) in [(0, 1), (0, 4), (1, 3), (3, 4), (0, 2), (1, 2), (2, 3), (2, 4)] {
        w.partition(x, y);
    }
    w.run();
    w.write(1, |e| e.lower(&t, &Lowering { holder: a, new: None, retain: None })).unwrap();
    w.write(0, |e| e.lower(&t, &Lowering { holder: b, new: None, retain: None })).unwrap();
    w.run();
    (w, (t, a, b))
}

/// One history of `a_store_serves_every_side_of_a_fork_plain`, drawn by `seed`.
fn fork_store(seed: u64) {
    let mut rng = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut draw = |n: u64| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng % n
    };
    let (mut w, (t, a, b)) = crate::harness::fixture_with("forks::fork", fork);
    let s = osis_blob::Unit::kept(t);
    let first = draw(3);
    // the store's own side: the removal it holds first (both at once: the walk's, taken as a's)
    let own = if first == 2 { 0 } else { first as usize };
    let cut = match draw(3) {
        0 => None,
        1 => Some(own),
        _ => Some(1 - own),
    };
    let mut made: [Vec<osis_base::CommitId>; 2] = [Vec::new(), Vec::new()];
    let act = |w: &mut World, made: &mut [Vec<osis_base::CommitId>; 2], draw: &mut dyn FnMut(u64) -> u64| {
        for _ in 0..1 + draw(3) {
            let side = draw(2) as usize;
            if draw(4) == 0 {
                rotate_once(w, side);
            } else {
                let n = made[side].len();
                made[side].push(write_own(w, side, t, n));
            }
        }
    };
    act(&mut w, &mut made, &mut draw);
    w.run();
    // each side's members only through the store, which joins in the order drawn
    for (x, y) in [(0, 3), (1, 4)] {
        w.partition(x, y);
    }
    for (side, members) in [(0, [0, 3]), (1, [1, 4])] {
        if first == 2 || first == side as u64 {
            members.iter().for_each(|m| w.rejoin(*m, 2));
        }
    }
    w.run();
    act(&mut w, &mut made, &mut draw);
    // the store holds the fork: one side removes the store's holder
    if let Some(c) = cut {
        for m in [0, 1, 3, 4] {
            w.rejoin(m, 2);
        }
        w.run();
        let holder = w.node(2).account.unwrap();
        w.write(c, |e| e.lower(&t, &Lowering { holder, new: None, retain: None })).unwrap();
        w.run();
    }
    // a side's reader three rotations behind its head
    let behind = draw(2) as usize;
    w.partition(3 + behind, 2);
    w.rejoin(behind, 2);
    for _ in 0..3 {
        rotate_once(&mut w, behind);
    }
    let n = made[behind].len();
    made[behind].push(write_own(&mut w, behind, t, n));
    w.run();
    for m in [0, 1, 3, 4] {
        w.rejoin(m, 2);
    }
    // past every dial's backoff from the partitions
    let _ = crate::harness::play(&mut w, &[Advance(3_600_000), Run], String::new());
    act(&mut w, &mut made, &mut draw);
    w.run();
    // a member with no side takes its account's (spec/validity.md §5.2 Pending)
    for (reader, party) in [(3, a), (4, b)] {
        let (ds, _) = w.engine(reader).forks(64);
        for d in ds.into_iter().filter(|d| d.target == t && d.side.is_none()) {
            w.engine(reader).choose(d.commit, d.op, d.holder, d.author == party).unwrap();
        }
    }
    w.run();
    for (side, reader, other) in [(0, 3, 4), (1, 4, 3)] {
        for c in &made[side] {
            assert!(cut == Some(side) || w.engine(reader).holds_commit(c) && !w.engine(reader).pends(c), "seed {seed}: node {reader} holds its side's write {c:?} (cut {cut:?}, behind {behind}, first {first})");
            assert!(!w.engine(other).holds_commit(c), "seed {seed}: node {other} holds none of the other side's writes");
        }
    }
    let head = w.store(2).head(&s).unwrap().expect("node 2 keeps S");
    // b's side not served there where it removed the store's holder
    let Some(key) = w.engine(1).head_keys(&t, &head).unwrap().write else {
        assert_eq!(cut, Some(1), "seed {seed}: b holds a head write key");
        return;
    };
    let entries = w.store(2).entries(&s).unwrap();
    let items: Vec<osis_blob::DeleteItem> = entries.iter().map(|e| osis_blob::DeleteItem::sign(&key, &s.name(), e.blob, None)).collect();
    let mut st = w.store(2).clone();
    let e = w.engine(2);
    st.take_delete(&s, &items, crate::store::OPEN, &mut |k, a| Ok(e.store_deletes(&t, k, a).unwrap())).unwrap();
    // a's side removed the store's holder: not served there, its entries protected by no side
    if cut == Some(0) {
        return;
    }
    for e in entries {
        if w.engine(0).blob_commit(&e.blob).is_some_and(|c| made[0].contains(&c)) {
            assert!(w.store(2).entry(&s, &e.blob).unwrap().is_some(), "seed {seed}: b deletes none of a's side's writes");
        }
    }
}
