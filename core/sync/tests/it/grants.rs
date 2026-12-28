//! Entering a granted thing over real connections (spec/sync-set.md §2):
//! the grantee holds the thing by a strong, syncs its unit and reads it.

use crate::harness::{World, contacts, grant, fixture_with};
use osis_base::{Ak, Role, Tid, Value};
use osis_crdt::{Op, PathOp};
use osis_engine::Mutation;
use osis_engine::sync::{Holding, Unit};
use osis_schema::core_types as ct;

fn ak() -> Ak {
    Ak::new("x:v.0").unwrap()
}

/// A thing node `i` mints with its account as admin, which holds it, with value `v`.
fn make(w: &mut World, i: usize, v: &str) -> Tid {
    make_as(w, i, v, false)
}

/// `make`, minted an actor: things may be minted with it as admin.
fn make_actor(w: &mut World, i: usize, v: &str) -> Tid {
    make_as(w, i, v, true)
}

fn make_as(w: &mut World, i: usize, v: &str, actor: bool) -> Tid {
    let v = v.to_owned();
    let d = w.node(i).account.unwrap();
    w.write(i, |e| {
        let mut m = Mutation::new();
        let t = if actor { e.new_actor_in(&mut m, d) } else { e.new_thing(&mut m, d) };
        m.set(t, &ak(), &Value::Str(v)).unwrap();
        m.op(d, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t)) }).unwrap();
        e.commit(m).unwrap();
        t
    })
}

/// Node 0 makes T and grants node 1's account read on it; run. Built once per process
/// (`fixture_with`).
fn granted() -> (World, Tid) {
    fixture_with("grants granted", || {
        let mut w = contacts();
        let t = make(&mut w, 0, "hi");
        let bob = w.node(1).account.unwrap();
        w.told(0, t, bob, &grant(Role::Read)).unwrap();
        w.run();
        (w, t)
    })
}

// spec/sync-set.md §2: Alice grants Bob read on T and tells him; Bob holds T by a strong
// in his account, syncs T's unit over real connections and reads T.
#[test]
fn a_granted_thing_held_by_a_strong_syncs() {
    let (mut w, t) = granted();
    root_strong(&mut w, 1, t, true);
    assert_eq!(w.engine(1).get(&t, &ak()).unwrap(), Some(Value::Str("hi".into())), "Bob reads T");
    assert!(w.engine(1).closure_holds(&t));
    let s = Unit::thing(t);
    assert_eq!(w.store(1).synced(&s), Some(Holding::Read), "T's own unit");
}

// notes/test-harnesses.md: after Bob holds Alice's grant, `describe_commit` names Alice's next write on T and its
// author, her node thing; `members_of` shows each node holding T's unit open to the other, and
// `view` Alice's roster, that write, her syncing and her open member of T; the settle round
// counters count that write's steps.
#[test]
fn debug_dumps_name_units_commits_and_rounds() {
    let (mut w, t) = granted();
    root_strong(&mut w, 1, t, true);
    let s = crate::harness::trace::short(&Unit::thing(t));
    osis_base::costs::take();
    let c = w.write(0, |e| {
        let mut m = Mutation::new();
        m.set(t, &ak(), &Value::Str("again".into())).unwrap();
        e.commit(m).unwrap().unwrap()
    });
    w.run();
    let costs: std::collections::BTreeMap<&str, u64> = osis_base::costs::take().into_iter().map(|(n, _, k)| (n, k)).collect();
    let of = |k: &str| costs.get(k).copied().unwrap_or(0);
    let (steps, rounds, most) = (of("settle steps"), of("settle rounds"), of("settle rounds most"));
    assert!(steps > 0 && rounds >= steps && most <= crate::harness::ROUND_CAP && of("settle follows moved") <= rounds, "{costs:?}");
    #[cfg(debug_assertions)]
    {
        let d = w.describe_commit(&c);
        assert!(d.contains("Content by ") && d.contains("by ") && d.contains(" (n0) (node thing)") && d.contains(&format!("{t} x:v.0")), "{d}");
        let m = w.members_of(&t);
        for (i, j) in [(0, 1), (1, 0)] {
            assert!(m.lines().any(|l| l.starts_with(&format!("n{i} ")) && l.contains(&format!(" n{j} {s}: Member {{"))), "n{i} holds T's unit open to n{j}: {m}");
        }
        let v = w.view(0, &t);
        assert!(v.contains(&format!("    {d}")) && v.contains("  roster (") && v.contains(&format!(" n1 {s}: Member")), "{v}");
    }
    let _ = c;
}

// spec/sync-set.md §1, §2: a node paired to an account enters the account's profile, though the
// secrets its account's boxes give read the profile as derived from the account until the
// profile's key records arrive: it holds the profile and syncs its unit, across a restart.
#[test]
fn a_paired_node_enters_the_profile() {
    let mut w = crate::harness::siblings();
    let p = w.node(1).profile.unwrap();
    let s = Unit::thing(p);
    for restart in [false, true] {
        if restart {
            w.power_off(2);
            w.power_on(2);
            w.run();
        }
        assert!(w.engine(2).closure_holds(&p), "the paired node holds the profile (restart {restart})");
        assert_eq!(w.store(2).synced(&s), Some(Holding::Read), "and syncs its unit (restart {restart})");
    }
}

// spec/links.md §5 Redeeming a locator, spec/sync-store.md §5: a locator's redemption is durable, and the store is
// the truth after a crash. Alice grants Bob read on T and tells him; while Bob's node redeems the
// locator it loses power at one of its next durable writes (its strong among them) and restarts
// in place. It redeems on from what its store holds and reads T, whichever write the crash took.
#[test]
fn a_crash_while_redeeming_still_enters_the_thing() {
    let (mut base, t) = {
        let mut w = contacts();
        let t = make(&mut w, 0, "hi");
        give_bob(&mut w, t, Role::Read);
        w.run();
        let bob = w.node(1).account.unwrap();
        w.tell(0, t, bob);
        assert!(w.node(1).node.redeeming(&t) && !w.engine(1).closure_holds(&t), "redeeming");
        (w, t)
    };
    for n in 0..8 {
        let mut w = base.copy();
        w.disk_fault(1, n, crate::harness::DiskFault::Crash);
        w.run();
        assert_eq!(w.closes, 1, "crashed at write {n}");
        assert_eq!(w.engine(1).get(&t, &ak()).unwrap(), Some(Value::Str("hi".into())), "Bob reads T (crash at write {n})");
    }
}

/// Node 0 makes T and gives node 1's account `role` on it; node 1 holds it by a strong; run.
fn held(role: Role) -> (World, Tid) {
    let mut w = contacts();
    let t = make(&mut w, 0, "hi");
    let bob = w.node(1).account.unwrap();
    w.told(0, t, bob, &ct::Grant { role, may_grant: false, floor: None, keys: None }).unwrap();
    w.run();
    root_strong(&mut w, 1, t, true);
    (w, t)
}

/// Node `i` adds (`on`) or removes its account's strong to `t`; run.
fn root_strong(w: &mut World, i: usize, t: Tid, on: bool) {
    let d = w.node(i).account.unwrap();
    w.write(i, |e| {
        let mut m = Mutation::new();
        let v = Value::Strong(t);
        m.op(d, &ct::HOLDS, PathOp { path: vec![], op: if on { Op::Add(v) } else { Op::Remove(v) } }).unwrap();
        e.commit(m).unwrap();
    });
    w.run();
}

// spec/permissions.md §2, spec/sync-set.md §2: a re-granted reader reads again; the node enters
// at its role as the role commits it holds show. Alice removes Bob from T (or lowers
// him to sync), then grants him read again and tells him; Bob, his strong kept, reads her next
// write: the role commits he holds give read again.
#[test]
fn a_reader_granted_again_reads_again() {
    for lowered in [false, true] {
        let (mut w, t) = held(Role::Read);
        w.expect_lost(1);
        let bob = w.node(1).account.unwrap();
        let new = lowered.then_some(grant(Role::Sync));
        w.write(0, |e| e.lower(&t, &osis_engine::flows::grants::Lowering { actor: bob.into(), new, retain: None })).unwrap();
        w.run();
        w.told(0, t, bob, &grant(Role::Read)).unwrap();
        w.run();
        w.write(0, |e| {
            let mut m = Mutation::new();
            m.set(t, &ak(), &Value::Str("again".into())).unwrap();
            e.commit(m).unwrap();
        });
        w.run();
        assert_eq!(w.engine(1).get(&t, &ak()).unwrap(), Some(Value::Str("again".into())), "lowered {lowered}: Bob reads again");
    }
}

// spec/sync-opens.md §4 Wanted: a grant needs no telling: Bob, holding T by a strong, wants it, and Alice's
// node names it to him by his role.
#[test]
fn a_grant_is_found_by_a_strong_alone() {
    let mut w = contacts();
    let t = make(&mut w, 0, "hi");
    give_bob(&mut w, t, Role::Read);
    w.run();
    assert_eq!(w.engine(1).role_on(&t), None, "Bob holds nothing of T");
    root_strong(&mut w, 1, t, true);
    assert_eq!(w.engine(1).get(&t, &ak()).unwrap(), Some(Value::Str("hi".into())), "Bob reads T");
}

// spec/sync-store.md Properties (a reader gets in at a store): Alice grants Bob read and tells him while Bob's
// node reaches only Carol's node, which keeps T in a blind store; Alice's node goes off. Bob's node names T
// wanted there, is served its kept unit by the roster the store holds, and reads T: no reader of T online.
#[test]
fn a_grantee_gets_in_at_a_store_with_no_reader_online() {
    let mut w = crate::harness::history::world_of(0, 3, 3);
    let t = make(&mut w, 0, "hi");
    let (carol, bob) = (w.node(1).account.unwrap(), w.node(2).account.unwrap());
    w.told(0, t, carol, &grant(Role::Sync)).unwrap();
    w.run();
    root_strong(&mut w, 1, t, true);
    root_strong(&mut w, 2, t, true);
    let s = Unit::kept(t);
    assert_eq!(w.store(1).synced(&s), Some(Holding::Kept), "Carol's node keeps T in a blind store");
    // the grant reaches Carol's store; Alice's node goes off as soon as Bob's holds the locator
    w.told(0, t, bob, &grant(Role::Read)).unwrap();
    while !w.node(2).node.redeeming(&t) || !w.engine(1).roster(&t).contains_key(&osis_base::Actor::Thing(bob)) {
        assert!(w.step_or_wake(), "the locator reaches Bob");
    }
    w.power_off(0);
    assert_eq!(w.engine(2).get(&t, &ak()).unwrap(), None, "Bob reads nothing of T yet");
    w.run();
    assert_eq!(w.engine(2).get(&t, &ak()).unwrap(), Some(Value::Str("hi".into())), "Bob reads T, got in at Carol's store");
}

// notes/sync-driver.md (Failures: only a local fault
// fails a step): Carol's node keeps T in a blind store and takes a rotation's role entry as it
// comes on the stream. Each blob of the rotation refused as it is taken (planted, as a
// refusal of a peer's bytes: `Faults::open_fault`) is that entry's alone: her node stays open.
#[test]
fn a_refused_role_entry_at_a_blind_store_leaves_the_node_open() {
    let mut w = crate::harness::history::world_of(0, 2, 2);
    let t = make(&mut w, 0, "hi");
    let carol = w.node(1).account.unwrap();
    w.told(0, t, carol, &grant(Role::Sync)).unwrap();
    w.run();
    root_strong(&mut w, 1, t, true);
    let s = Unit::kept(t);
    assert_eq!(w.store(1).synced(&s), Some(Holding::Kept), "Carol's node keeps T in a blind store");
    let c = *w.write(0, |e| e.set_actor(&t, true)).unwrap().commits.first().expect("a rotation");
    w.engine(1).core.faults.open_fault = w.engine(0).commit_blobs(&c).unwrap().iter().copied().collect();
    assert!(!w.engine(1).core.faults.open_fault.is_empty(), "the rotation's blobs");
    while w.step_or_wake() {}
    assert_eq!(w.closes, 0, "no step failed");
    assert!(!w.engine(1).closed(), "Carol's node open");
    assert!(!w.engine(1).holds_commit(&c), "refused");
    w.power_off(1);
    w.power_on(1);
    w.run();
    assert!(w.engine(1).holds_commit(&c), "taken once nothing refuses it");
}

// spec/commits.md §4 (Unjudgeable: a part waits for each listed thing's record and those up its
// chain), spec/validity.md §3 Evidence of a commit: node 2 joins T by node 0's write link and
// writes on it, signed by its node thing along node, account, K. Node 1, a told grantee holding T
// and connected only to node 0, learns node 2's account from the record blob node 0 logs beside
// the write, and reads the write.
#[test]
fn a_link_joiners_write_reaches_another_reader() {
    let mut w = contacts();
    w.add_node();
    let t = make(&mut w, 0, "hi");
    let bob = w.node(1).account.unwrap();
    w.told(0, t, bob, &grant(Role::Write)).unwrap();
    w.run();
    root_strong(&mut w, 1, t, true);
    let link = w.make_link(0, t, Role::Write);
    w.redeem(2, &link);
    w.run();
    assert_eq!(w.redeem(2, &link), osis_sync::types::Waiting::Done, "node 2 joined");
    w.write(2, |e| {
        let mut m = Mutation::new();
        m.set(t, &ak(), &Value::Str("from 2".into())).unwrap();
        e.commit(m).unwrap();
    });
    w.run();
    for i in [0, 1] {
        assert_eq!(w.engine(i).get(&t, &ak()).unwrap(), Some(Value::Str("from 2".into())), "node {i} reads node 2's write");
    }
}

/// Node 0 removes node 1's account from `t`.
fn remove_bob(w: &mut World, t: Tid) {
    let bob = w.node(1).account.unwrap();
    w.write(0, |e| e.lower(&t, &osis_engine::flows::grants::Lowering { actor: bob.into(), new: None, retain: None })).unwrap();
}

/// Node 0 grants node 1's account `role` on `t`, telling nobody.
fn give_bob(w: &mut World, t: Tid, role: Role) {
    let bob = w.node(1).account.unwrap();
    w.write(0, |e| e.grant(&t, bob, &grant(role))).unwrap();
}

/// Run, then node 0 tells node 1 of `t` (its locator, which writes the strong once it reaches
/// `t`); run.
fn tell_bob(w: &mut World, t: Tid) {
    w.run();
    let bob = w.node(1).account.unwrap();
    w.tell(0, t, bob);
    w.run();
}

/// What node 1 holds of `t`'s unit.
fn bobs_holding(w: &mut World, t: Tid) -> Option<Holding> {
    [Unit::kept(t), Unit::thing(t)].iter().find_map(|u| w.store(1).synced(u))
}

// spec/keys.md §12 Lost, spec/sync-set.md §2: Alice grants Bob read on T, removes him and grants him sync, and
// tells him; Bob holds T by a strong: he keeps T in a blind store.
#[test]
fn a_reader_removed_then_granted_sync_keeps_it_in_a_blind_store() {
    let (mut w, t) = granted();
    w.expect_lost(1);
    remove_bob(&mut w, t);
    give_bob(&mut w, t, Role::Sync);
    tell_bob(&mut w, t);
    assert_eq!(bobs_holding(&mut w, t), Some(Holding::Kept), "Bob keeps T in a blind store");
}

// spec/permissions.md §2.1: Bob, granted sync on T, removed, granted read, removed and granted sync again,
// holding T by a strong and told, keeps T in a blind store. Every transaction of Bob's equals a fresh load of
// his store (`Engine::check_every_tx`), not only an input's end.
#[test]
fn one_granted_and_removed_in_turn_ends_as_the_last_grant_says() {
    let mut w = contacts();
    w.expect_lost(1);
    w.engine(1).check_every_tx(true);
    let t = make(&mut w, 0, "hi");
    for role in [Some(Role::Sync), None, Some(Role::Read), None, Some(Role::Sync)] {
        match role {
            Some(r) => give_bob(&mut w, t, r),
            None => remove_bob(&mut w, t),
        }
    }
    root_strong(&mut w, 1, t, true);
    tell_bob(&mut w, t);
    assert_eq!(bobs_holding(&mut w, t), Some(Holding::Kept), "Bob keeps T in a blind store");
}

// spec/sync-judgement.md §2 Records, Logs: Bob makes T1 in T0 and grants Alice read on T1; T1 holds T0 by a
// strong and the public reads T0. Alice judges T1's role commits by the records and the logs that come with
// it, and reads T1.
#[test]
fn a_grantee_judges_a_thing_minted_in_another() {
    let mut w = contacts();
    let t0 = make_actor(&mut w, 1, "t0");
    let t1 = w.write(1, |e| {
        let mut m = Mutation::new();
        let t = e.new_thing(&mut m, t0);
        m.set(t, &ak(), &Value::Str("t1".into())).unwrap();
        m.op(t0, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t)) }).unwrap();
        e.commit(m).unwrap();
        t
    });
    let alice = w.node(0).account.unwrap();
    w.told(1, t1, alice, &grant(Role::Read)).unwrap();
    w.write(0, |e| {
        let mut m = Mutation::new();
        m.op(alice, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t1)) }).unwrap();
        e.commit(m).unwrap();
    });
    w.write(1, |e| {
        let mut m = Mutation::new();
        m.op(t1, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t0)) }).unwrap();
        e.commit(m).unwrap();
    });
    w.write(1, |e| e.grant(&t0, Tid::PUBLIC, &grant(Role::Read))).unwrap();
    w.run();
    assert_eq!(w.engine(0).get(&t1, &ak()).unwrap(), Some(Value::Str("t1".into())), "Alice reads T1 by her grant");
}

// spec/links.md §5 (Redeeming: a locator reaches its target once the node holds a role on it
// by its grants as held): Alice grants Bob sync on T and tells him. His redemption
// reaches T by his sync grant: it writes his strong, and he keeps T in a blind store.
#[test]
fn a_told_sync_grantee_keeps_the_thing_in_a_blind_store() {
    let mut w = contacts();
    let t = make(&mut w, 0, "hi");
    give_bob(&mut w, t, Role::Sync);
    tell_bob(&mut w, t);
    let bob = w.node(1).account.unwrap();
    assert!(w.engine(1).get_typed(&bob, &ct::HOLDS).unwrap().unwrap_or_default().contains(&osis_base::Ref::Strong(osis_base::Strong(t))), "the redemption wrote the strong");
    assert_eq!(bobs_holding(&mut w, t), Some(Holding::Kept), "Bob keeps T in a blind store");
}

/// Bob's account (nodes 1 and 3) reads Alice's T; Carol (node 2) keeps T in a blind store and is the
/// only node Alice (node 0) meets. Alice took Bob's and Carol's keys shown by hand, so nothing
/// she reads carries Bob's keys but T. Built once per process: the world, T, Bob, node 3.
fn reader_account() -> (World, (Tid, Tid, usize)) {
    fixture_with("grants reader account", || {
        let mut w = World::new(0);
        for _ in 0..3 {
            w.add_node();
        }
        let n3 = w.pair(1);
        w.run();
        let (bob, carol) = (w.node(1).account.unwrap(), w.node(2).account.unwrap());
        let t = make(&mut w, 0, "hi");
        for (h, role) in [(bob, Role::Read), (carol, Role::Sync)] {
            w.grants(0, t, h, &grant(role)).unwrap();
        }
        w.run();
        w.tell(0, t, bob);
        w.tell(0, t, carol);
        for i in [1, 2] {
            root_strong(&mut w, i, t, true);
        }
        w.discover(1, 2);
        w.discover(2, 1);
        w.run();
        assert_eq!(w.engine(n3).get(&t, &ak()).unwrap(), Some(Value::Str("hi".into())), "Bob's second node reads T");
        w.partition(0, 1);
        w.partition(0, n3);
        (w, (t, bob, n3))
    })
}

fn set(w: &mut World, i: usize, t: Tid, v: &str) {
    w.write(i, |e| {
        let mut m = Mutation::new();
        m.set(t, &ak(), &Value::Str(v.into())).unwrap();
        e.commit(m).unwrap();
    });
}

/// The keys of `t` node `i` opens.
fn keys(w: &mut World, i: usize, t: &Tid) -> std::collections::BTreeSet<osis_base::KeyId> {
    w.engine(i).unit_keys(t)
}

// spec/keys.md §5 (When: a removal and its rotation are one role commit),
// spec/sync-judgement.md §2 Permissions units: Bob's node 1 removes node 3 from Bob's account. The removal
// makes Bob's new key, which reaches T's holders in its permissions unit; Alice, meeting only Carol's store, takes it
// with the removal, rotates T before she writes and boxes Bob at his new key: Bob reads
// what she writes, node 3 holds none of T's keys since, and Bob is never stranded.
#[test]
fn a_removal_from_a_reader_reaches_the_writer_with_its_new_keyset() {
    let (mut w, (t, bob, n3)) = reader_account();
    w.expect_lost(3);
    let before = keys(&mut w, 0, &t);
    let node3 = w.engine(n3).tid();
    let removal = *w.write(1, |e| e.lower(&bob, &osis_engine::flows::Lowering { actor: node3.into(), new: None, retain: None })).unwrap().commits.first().unwrap();
    for i in [0, 1, 2] {
        w.partition(i, n3);
    }
    w.run();
    assert!(w.engine(0).header(&removal).is_some(), "Alice holds the removal, Bob's new keyset");
    set(&mut w, 0, t, "after");
    w.run();
    assert_eq!(w.engine(1).get(&t, &ak()).unwrap(), Some(Value::Str("after".into())), "Bob reads what came after");
    let new: std::collections::BTreeSet<_> = keys(&mut w, 0, &t).difference(&before).copied().collect();
    assert!(!new.is_empty(), "Alice rotated T");
    assert!(keys(&mut w, n3, &t).is_disjoint(&new), "node 3 opens nothing new");
    assert!(w.engine(1).stranded(&t).is_none(), "Bob is not stranded");
}

// spec/keys.md §5 (When: a self-removal carries no rotation, so the next node that may rotate makes
// it), spec/sync-judgement.md §2 Permissions units: node 3 leaves Bob's account itself, meeting only node 1.
// Node 1 rotates Bob's account, and its permissions unit brings the new key; Alice takes it and rotates T: Bob
// reads what she writes, under a key node 3 never held, and is never stranded.
#[test]
fn a_self_removal_from_a_reader_reaches_the_writer_as_its_new_keyset() {
    let (mut w, (t, bob, n3)) = reader_account();
    w.expect_lost(3);
    let before = keys(&mut w, 0, &t);
    w.partition(2, n3);
    let node3 = w.engine(n3).tid();
    w.write(n3, |e| e.lower(&bob, &osis_engine::flows::Lowering { actor: node3.into(), new: None, retain: None })).unwrap();
    w.run();
    w.partition(1, n3);
    w.run();
    set(&mut w, 0, t, "after");
    w.run();
    assert_eq!(w.engine(1).get(&t, &ak()).unwrap(), Some(Value::Str("after".into())), "Bob reads what came after");
    let new: std::collections::BTreeSet<_> = keys(&mut w, 0, &t).difference(&before).copied().collect();
    assert!(!new.is_empty(), "Alice rotated T");
    assert!(keys(&mut w, n3, &t).is_disjoint(&new), "node 3 opens nothing new");
    assert!(w.engine(1).stranded(&t).is_none(), "Bob is not stranded");
}

// spec/keys.md §6 Left out: writer Bob rotates T's keys boxing Alice and himself, not Carol. Alice, a writer too,
// sees by the header who is left out and boxes Carol, who reads what is written then.
#[test]
fn one_left_out_of_a_rotation_is_boxed_by_another() {
    let mut w = crate::harness::history::world_of(0, 3, 3);
    w.expect_stranded(2);
    let t = make(&mut w, 0, "hi");
    let [alice, bob, carol] = [0, 1, 2].map(|i| w.node(i).account.unwrap());
    w.told(0, t, bob, &grant(Role::Write)).unwrap();
    w.told(0, t, carol, &grant(Role::Read)).unwrap();
    w.run();
    for i in [1, 2] {
        root_strong(&mut w, i, t, true);
    }
    let before = keys(&mut w, 1, &t);
    w.write(1, |e| e.rotate_boxing_only(&t, &[alice.into(), bob.into()])).unwrap();
    w.run();
    set(&mut w, 1, t, "after");
    w.run();
    assert_ne!(keys(&mut w, 0, &t), before, "Alice holds Bob's key");
    set(&mut w, 0, t, "then");
    w.run();
    assert_eq!(w.engine(2).get(&t, &ak()).unwrap(), Some(Value::Str("then".into())), "Carol reads on");
    assert!(w.engine(2).stranded(&t).is_none());
}

// spec/sync-opens.md §2 Proof, §6 Show: a store acting by a path proves its key actor alone, and what gives it
// the path comes by the actor's permissions unit. Alice grants Bob sync on M, admin of T; Carol, a reader of T, hears of it
// from nobody but Bob, and then gives him what she writes on T.
#[test]
fn a_store_shows_the_path_its_peer_had_not_heard_of() {
    let mut w = crate::harness::history::world_of(0, 3, 3);
    let m = make_actor(&mut w, 0, "m");
    let alice = w.node(0).account.unwrap();
    let t = w.write(0, |e| {
        let mut b = Mutation::new();
        let t = e.new_thing(&mut b, m);
        b.set(t, &ak(), &Value::Str("hi".into())).unwrap();
        b.op(alice, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t)) }).unwrap();
        e.commit(b).unwrap();
        t
    });
    let (bob, carol) = (w.node(1).account.unwrap(), w.node(2).account.unwrap());
    w.told(0, t, carol, &grant(Role::Write)).unwrap();
    w.run();
    root_strong(&mut w, 2, t, true);
    w.partition(0, 2);
    w.partition(1, 2);
    w.told(0, m, bob, &grant(Role::Sync)).unwrap();
    w.run();
    root_strong(&mut w, 1, t, true);
    let s = Unit::kept(t);
    assert_eq!(w.store(1).synced(&s), Some(Holding::Kept), "Bob keeps T in a blind store, by M");
    assert!(!w.engine(2).roster(&m).contains_key(&osis_base::Actor::Thing(bob)), "Carol has not heard");
    w.power_off(0);
    let c = w.write(2, |e| {
        let mut b = Mutation::new();
        b.set(t, &ak(), &Value::Str("carol's".into())).unwrap();
        e.commit(b).unwrap().unwrap()
    });
    w.rejoin(1, 2);
    w.run();
    let blobs = w.engine(2).commit_blobs(&c).unwrap();
    assert!(blobs.iter().any(|b| w.store(1).entry(&s, b).unwrap().is_some()), "Bob's store has her write");
}

/// Node 0 mints thing D and `deep` teams, the first granted write on D, each next one write on the one
/// before, and node `bob`'s account write on the last; run. D and the teams.
fn through_teams(w: &mut World, bob: usize, deep: usize) -> (Tid, Vec<Tid>) {
    let d = make(w, 0, "hi");
    let teams: Vec<Tid> = (0..deep).map(|_| make_actor(w, 0, "team")).collect();
    let mut on = d;
    for g in &teams {
        w.write(0, |e| e.grant(&on, *g, &grant(Role::Write))).unwrap();
        on = *g;
    }
    let account = w.node(bob).account.unwrap();
    w.grants(0, on, account, &grant(Role::Write)).unwrap();
    w.run();
    (d, teams)
}

/// Node `bob` holds `d` by a strong in its node thing. Once `d`'s grant to the first team is there, waiting for what it names of
/// the team, `from` is cut off from it until every
/// pass under way ended, so the teams it names are asked for in a later pass; run. Whether it writes `d`.
fn gets_with_a_gap(w: &mut World, bob: usize, from: usize, d: Tid, teams: &[Tid]) -> bool {
    let n = w.engine(bob).tid();
    w.write(bob, |e| {
        let mut m = Mutation::new();
        m.op(n, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(d)) }).unwrap();
        e.commit(m).unwrap();
    });
    let g = teams[0];
    while !w.engine(bob).core.ix.pend_to.get(&g).is_some_and(|x| x.iter().any(|x| x.0 == d)) {
        assert!(w.step_or_wake(), "D's grant reaches node {bob}");
    }
    w.partition(from, bob);
    w.run();
    w.heal();
    w.run();
    w.engine(bob).role_on(&d) == Some(Role::Write)
}

// spec/sync-set.md §2 (an actor with a role on a wanted thing is wanted): Bob's node holds D, which Alice granted team G,
// on which Bob writes; nothing else is shared between them. D's grant comes in one pass and G's role commits, which it
// names, in a later one: Bob's node asks for them by the grant that waits, and they show it its role on D. Through two teams (G on D, G1 on G) the same.
#[test]
fn a_member_through_a_team_gets_its_thing() {
    for deep in [1, 2] {
        let mut w = World::new(0);
        w.add_node();
        w.add_node();
        w.discover(0, 1);
        w.discover(1, 0);
        w.run();
        let (d, teams) = through_teams(&mut w, 1, deep);
        assert!(gets_with_a_gap(&mut w, 1, 0, d, &teams), "{deep} deep: Bob writes D");
    }
}

// spec/sync-store.md Properties (a reader gets in at a store): the same with Alice's node off, Bob's node meeting
// Carol's alone, which keeps D and G in a blind store.
#[test]
fn a_member_through_a_team_gets_its_thing_at_a_store() {
    let mut w = crate::harness::history::world_of(0, 3, 3);
    let (d, teams) = through_teams(&mut w, 2, 1);
    let carol = w.node(1).account.unwrap();
    for t in [d, teams[0]] {
        w.told(0, t, carol, &grant(Role::Sync)).unwrap();
        w.run();
        root_strong(&mut w, 1, t, true);
        assert_eq!(w.store(1).synced(&Unit::kept(t)), Some(Holding::Kept), "Carol's node keeps it in a blind store");
    }
    w.power_off(0);
    assert!(gets_with_a_gap(&mut w, 2, 1, d, &teams), "Bob writes D");
}
