//! Forks over real connections (spec/validity.md §5): what a side chosen
//! makes valid reaches the node. Beside core/engine/tests/it/keys/sides.rs, the other place outside
//! the API layer that names sides (tools/policy.py, the coherence rule).

use crate::harness::Step::*;
use crate::harness::history::{Gives, Grantee, value_ak, world_of};
use crate::harness::{World, grant};
use crate::harness::bent::{hold, make};
use crate::hostile::gives;
use osis_base::{Ak, Role, Tid, Value};
use osis_engine::Mutation;
use osis_engine::flows::Lowering;

// spec/validity.md §5.2 Choosing (what the new reading makes valid and the node lacks
// is fetched like anything newly valid), spec/validity.md §4 Role commits: admins a (node 0) and b
// (node 1) of T revoke each other apart; reader c (node 2) holds b's revoke first, so it stands
// on b's side. a then writes a value and floods T with role commits. By b's side a has no role, so b and c share
// nothing of T with it (spec/sync-opens.md §3, §4) and hold what a shows them of its role (§6 Show) alone: as many each,
// whatever orders the two revokes. c takes a's side: over real connections, with nothing written since, it reads the
// value and holds the rest.
#[test]
fn switching_sides_fetches_what_the_new_side_makes_valid() {
    // the seed draws the parties' IDs, and so what orders their revokes
    let held = [0, 1].map(switches);
    assert!(held.iter().all(|h| h[0] == h[1]), "{held:?} of a's grants at b and c");
}

/// How many of a's later grants b and c hold before c takes a's side.
fn switches(seed: u64) -> [usize; 2] {
    let mut w = world_of(seed, 3, 3);
    w.cap = crate::harness::WIDE_CAP;
    w.expect(|_, k| matches!(k, osis_schema::core_types::NotificationKind::Fork(_)));
    crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Writes), Grant(0, 0, 2, Gives::Reads), Run]);
    let t = w.history.things[0].0;
    let (a, b) = (w.node(0).account.unwrap(), w.node(1).account.unwrap());
    w.write(0, |e| e.grant(&t, b, &grant(Role::Admin))).unwrap();
    crate::harness::play(&mut w, &[Run, Partition(0, 1), Partition(0, 2), Run]);
    w.write(1, |e| e.lower(&t, &Lowering { actor: a.into(), new: None, retain: None })).unwrap();
    w.write(0, |e| e.lower(&t, &Lowering { actor: b.into(), new: None, retain: None })).unwrap();
    w.run();
    let x = Value::Str("a's".into());
    w.write(0, |e| {
        let mut m = Mutation::new();
        m.set(t, &value_ak(), &x).unwrap();
        e.commit(m).unwrap().unwrap()
    });
    let admin = grant(Role::Admin);
    let mut flood = Vec::new();
    for _ in 0..12 {
        flood.push(w.write(0, |e| {
            let me = e.tid();
            let mut m = Mutation::new();
            let x = e.new_actor_in(&mut m, me);
            e.commit(m).unwrap();
            e.grant(&t, x, &admin).unwrap().commits.pop().unwrap()
        }));
    }
    crate::harness::play(&mut w, &[Run, Heal, Run]);
    let reads = |w: &mut World, i: usize| w.engine(i).get(&t, &value_ak()).unwrap();
    assert_eq!(reads(&mut w, 0), Some(x.clone()), "a reads its own write");
    let grants = w.engine(2).grants(&t);
    assert!(!grants.contains_key(&osis_base::Actor::Thing(a)) && grants.contains_key(&osis_base::Actor::Thing(b)), "c on b's side");
    assert_ne!(reads(&mut w, 2), Some(x.clone()), "a's write excluded on b's side");
    let holds = |w: &mut World, i: usize| flood.iter().filter(|c| w.engine(i).holds_commit(c)).count();
    let held = [1, 2].map(|i| holds(&mut w, i));
    takes_side(&mut w, 2, a);
    let grants = w.engine(2).grants(&t);
    assert!(grants.contains_key(&osis_base::Actor::Thing(a)) && !grants.contains_key(&osis_base::Actor::Thing(b)), "c on a's side");
    w.run();
    assert_eq!((reads(&mut w, 2), holds(&mut w, 2)), (Some(x), 12), "a's writes fetched");
    held
}

// spec/keys.md §10, spec/sync-judgement.md §4 Own store: admins a (node 0) and b (node 1) of T revoke each other
// apart; writer c (node 2), holding a's revoke alone, logs its own write x, made before the fork, afresh (its entry
// lost) under a's new key. It takes b's side: that key counts for nothing there, so x stands at c under one that
// does, logged by c again or by another, and its entry under a's leaves. Fails with an entry's wrap not judged.
#[test]
fn a_side_taken_logs_again_what_was_wrapped_under_the_other_sides_key() {
    let mut w = world_of(0, 3, 3);
    w.cap = crate::harness::WIDE_CAP;
    w.expect(|_, k| matches!(k, osis_schema::core_types::NotificationKind::Fork(_)));
    crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Writes), Grant(0, 0, 2, Gives::Writes), Run]);
    let t = w.history.things[0].0;
    let s = osis_engine::sync::Unit::thing(t);
    let (a, b) = (w.node(0).account.unwrap(), w.node(1).account.unwrap());
    w.write(0, |e| e.grant(&t, b, &grant(Role::Admin))).unwrap();
    let x = write_own(&mut w, 2, t, 0);
    crate::harness::play(&mut w, &[Run, Partition(0, 1), Partition(1, 2), Run]);
    w.write(1, |e| e.lower(&t, &Lowering { actor: a.into(), new: None, retain: None })).unwrap();
    w.write(0, |e| e.lower(&t, &Lowering { actor: b.into(), new: None, retain: None })).unwrap();
    // the revoke alone rotates nothing: the next write does
    write_own(&mut w, 0, t, 1);
    w.run();
    assert!(!w.engine(2).grants(&t).contains_key(&osis_base::Actor::Thing(b)), "c holds a's revoke of b");
    let entries = |w: &mut World| -> Vec<osis_sync::types::Entry> { w.store(2).entries(&s).unwrap().into_iter().filter(|e| e.own && w.engine(2).blob_commit(&e.blob) == Some(x)).collect() };
    // c's log of x lost: logged afresh under a's key
    let mut st = w.store(2).clone();
    for e in entries(&mut w) {
        st.unlog_entry(&s, &e.blob).unwrap();
    }
    w.write(2, |_| ());
    w.run();
    let under_a = entries(&mut w);
    assert!(!under_a.is_empty(), "c logs x again");
    crate::harness::play(&mut w, &[Heal, Run]);
    takes_side(&mut w, 2, b);
    w.run();
    assert!(!w.engine(2).grants(&t).contains_key(&osis_base::Actor::Thing(a)), "c on b's side");
    let now: Vec<_> = w.store(2).entries(&s).unwrap().into_iter().filter(|e| w.engine(2).blob_commit(&e.blob) == Some(x)).collect();
    assert!(!now.is_empty(), "x is logged at c");
    for e in &now {
        assert!(!under_a.iter().any(|o| o.blob == e.blob && o.wrap == e.wrap), "the entry of x under a's key stays");
        assert!(w.engine(2).wrap_for(&s, &e.blob, &e.wrap), "the entry of x under a wrap of b's side");
    }
}

/// Node `i`, holding one fork of two, chooses what keeps account `with`.
fn takes_side(w: &mut World, i: usize, with: Tid) {
    let (forks, _) = w.engine(i).forks(usize::MAX);
    assert_eq!(forks.iter().map(Vec::len).collect::<Vec<_>>(), [2], "{forks:?}");
    let d = forks[0].iter().find(|d| d.actor != Some(with.into())).unwrap();
    w.write(i, |e| e.choose(d.commit, d.actor)).unwrap();
}

/// Node `i` writes a value under its own key `n` of thing `t`: the commit.
fn write_own(w: &mut World, i: usize, t: Tid, n: usize) -> osis_base::CommitId {
    w.write(i, |e| {
        let mut m = Mutation::new();
        m.set(t, &osis_base::Ak::new(format!("u:n{i}.{n}")).unwrap(), &Value::Int(n as i64)).unwrap();
        e.commit(m).unwrap().expect("a commit")
    })
}

// spec/sync-store.md §3 (every side's readings), §4 (a delete holds on every side its entry's stamp does): admins a
// (node 0) and b (node 1) of T revoke each other apart; node 3 is a's account's second node, node 4 b's. Each
// side's members then reach one another only through node 2, which keeps T in a blind store and comes to hold both
// revokes in an order drawn per seed. Drawn too: whether a side revokes the store's account once the store holds the
// fork, and which side's reader is cut off while its side rotates three times. Each side writes and rotates at
// random throughout. Each reader of a side keeping the store's account holds every write its side made after the
// fork and none of the other's; a delete b signs of every entry takes none of a's side's where that side keeps the
// store's account. Fails with the store judging by its own reading alone, or dropping a key spent on that alone.
// Every history starts from one fork (`fork`), built once per process.
// Seeds: OSIS_SYNC_START, OSIS_SYNC_SEEDS (default 0..4; 0..40 under OSIS_FULL=1).
#[test]
#[ignore = "property"]
fn a_store_serves_every_side_of_a_fork_plain() {
    let seeds = osis_base::testenv::Seeds::from_env("OSIS_SYNC_START", "OSIS_SYNC_SEEDS", osis_base::testenv::large(0..40));
    seeds.run("a_store_serves_every_side_of_a_fork_plain", |s| format!("OSIS_SYNC_START={s} OSIS_SYNC_SEEDS=1"), fork_store);
}

/// Admin node `i` rotates T (thing 0) once: it gives a fresh actor read and revokes it.
fn rotate_once(w: &mut World, i: usize) {
    let k = w.history.things.len();
    crate::harness::play(w, &[New(i), Rotate(i, k), Give(i, 0, Grantee::Thing(k), Gives::Reads), Revoke(i, 0, Grantee::Thing(k)), Run]);
}

/// The fork every history of `a_store_serves_every_side_of_a_fork_plain` starts from, built once
/// per process: admins a (node 0) and b (node 1) of T (thing 0), store node 2 holding T to sync,
/// nodes 3 and 4 a second node of a's account and of b's; every pair apart, a and b revoke each
/// other. T, a and b.
fn fork() -> (World, (Tid, Tid, Tid)) {
    let mut w = world_of(0, 3, 5);
    w.cap = crate::harness::WIDE_CAP;
    w.expect(|_, k| matches!(k, osis_schema::core_types::NotificationKind::Fork(_)));
    crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Writes), Grant(0, 0, 2, Gives::Syncs), Run]);
    let t = w.history.things[0].0;
    let (a, b) = (w.node(0).account.unwrap(), w.node(1).account.unwrap());
    w.write(0, |e| e.grant(&t, b, &grant(Role::Admin))).unwrap();
    w.run();
    // each side apart, the store with neither
    for (x, y) in [(0, 1), (0, 4), (1, 3), (3, 4), (0, 2), (1, 2), (2, 3), (2, 4)] {
        w.partition(x, y);
    }
    w.run();
    w.write(1, |e| e.lower(&t, &Lowering { actor: a.into(), new: None, retain: None })).unwrap();
    w.write(0, |e| e.lower(&t, &Lowering { actor: b.into(), new: None, retain: None })).unwrap();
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
    // the store's own side: the revoke it holds first (both at once: the walk's, taken as a's)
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
    // the store holds the fork: one side revokes the store's account
    if let Some(c) = cut {
        for m in [0, 1, 3, 4] {
            w.rejoin(m, 2);
        }
        w.run();
        let account = w.node(2).account.unwrap();
        w.write(c, |e| e.lower(&t, &Lowering { actor: account.into(), new: None, retain: None })).unwrap();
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
    crate::harness::play(&mut w, &[Advance(3_600_000), Run]);
    act(&mut w, &mut made, &mut draw);
    w.run();
    // a member with no side takes its account's (spec/validity.md §5.4)
    for (reader, party) in [(3, a), (4, b)] {
        if w.engine(reader).pending_on_a_fork(&t) {
            takes_side(&mut w, reader, party);
        }
    }
    w.run();
    for (side, reader, other) in [(0, 3, 4), (1, 4, 3)] {
        for c in &made[side] {
            assert!(cut == Some(side) || w.engine(reader).holds_commit(c) && !w.engine(reader).pends(c), "seed {seed}: node {reader} holds its side's write {c:?} (cut {cut:?}, behind {behind}, first {first})");
            assert!(!w.engine(other).holds_commit(c), "seed {seed}: node {other} holds none of the other side's writes");
        }
    }
    // b's side not served there where it revoked the store's account
    let Some(by) = w.engine(1).signs_as(&t) else { panic!("seed {seed}: b writes T on its side") };
    let entries = w.store(2).entries(&s).unwrap();
    let items: Vec<osis_blob::DeleteItem> = entries.iter().map(|e| osis_blob::DeleteItem::sign(&by.key, (*by.by).clone(), &s.name(), &[0; 32], e.blob, None, &mut osis_crypto::SeededRng::from_u64(0)).unwrap()).collect();
    let mut st = w.store(2).clone();
    let e = w.engine(2);
    st.take_delete(&s, &items, &mut |d, stamp| e.deletes(&t, &d.by, stamp.map(|x| &*x.by))).unwrap();
    // a's side revoked the store's account: not served there, its entries protected by no side
    if cut == Some(0) {
        return;
    }
    for e in entries {
        if w.engine(0).blob_commit(&e.blob).is_some_and(|c| made[0].contains(&c)) {
            assert!(w.store(2).entry(&s, &e.blob).unwrap().is_some(), "seed {seed}: b deletes none of a's side's writes");
        }
    }
}

// spec/sync-judgement.md §2 Permissions units: the fork of an actor that never acted, over streams. N, whose admins 1
// and 2 revoked each other, reads M; 0 and 3 write M and each heard one of them. 4 writes T by itself and syncs M's and
// N's units: it comes to hold the fork of N, no keys of M but its side's, and all come to rest.
#[test]
fn a_fork_inside_an_unused_actor_reaches_who_holds_neither() {
    let mut w = World::new(0);
    w.cap = crate::harness::WIDE_CAP;
    w.expect(|_, k| matches!(k, osis_schema::core_types::NotificationKind::Fork(_)));
    for _ in 0..5 {
        w.add_node();
    }
    w.run();
    for (i, j) in (0..5).flat_map(|i| (0..5).map(move |j| (i, j))).filter(|(i, j)| i != j) {
        w.discover(i, j);
    }
    w.run();
    let n = make(&mut w, 0, true);
    let m = make(&mut w, 0, true);
    w.run();
    gives(&mut w, 0, n, 1, Role::Admin);
    gives(&mut w, 0, n, 2, Role::Admin);
    gives(&mut w, 0, m, 3, Role::Write);
    w.told(0, m, n, &grant(Role::Read)).unwrap();
    let t = w.write(0, |e| {
        let mut b = Mutation::new();
        let t = e.new_thing(&mut b, m);
        b.set(t, &Ak::new("x:v.0").unwrap(), &Value::Str("v".into())).unwrap();
        e.commit(b).unwrap();
        t
    });
    hold(&mut w, 0, t);
    gives(&mut w, 0, t, 4, Role::Write);
    w.run();
    for (i, x) in [(1, n), (2, n), (3, m), (4, t)] {
        hold(&mut w, i, x);
    }
    w.run();
    let named = |w: &mut World| w.engine(4).core.ix.held.actors_of(&m).any(|a| *a == osis_base::Actor::Thing(n));
    assert!(named(&mut w));
    for (by, gone, others) in [(1, 2, [2, 3, 4]), (2, 1, [0, 1, 4])] {
        others.iter().for_each(|i| w.power_off(*i));
        let a = w.node(gone).account.unwrap();
        w.write(by, |e| e.lower(&n, &Lowering { actor: a.into(), new: None, retain: None })).unwrap();
        w.run();
        others.iter().for_each(|i| w.power_on(*i));
        // the second goes off before it hears
        if by == 1 {
            [0, 1, 4].iter().for_each(|i| w.power_off(*i));
        }
    }
    w.run();
    assert!(!w.engine(4).forks_held().is_empty());
}
