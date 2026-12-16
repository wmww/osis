//! What the design of keys and opens has to give between whole nodes (spec/keys.md, spec/sync-opens.md,
//! spec/sync-store.md Properties): who reads what as rosters change, with stores between, forks and links.

use crate::harness::history::{Gives, Holder, check, reads, world_of};
use crate::harness::script::*;
use crate::harness::{World, play};
use osis_base::{Role, Tid, Value};
use osis_engine::sync::{Holding, Unit};

fn thing(w: &World, k: usize) -> Tid {
    w.history.things[k].0
}

/// Each of `on` reads thing `k` as node `by` does, a value among it.
fn all_read(w: &mut World, k: usize, by: usize, on: &[usize]) {
    let t = thing(w, k);
    let want = reads(w.engine(by), &t);
    assert!(want.value.is_some(), "node {by} reads thing {k}");
    for &i in on {
        assert_eq!(reads(w.engine(i), &t), want, "node {i} reads thing {k} as node {by}");
    }
}

/// Node `i` holds nothing of thing `k`: no value, no unit, no entry, no key.
fn forgot(w: &mut World, k: usize, i: usize) {
    let t = thing(w, k);
    assert_eq!(reads(w.engine(i), &t).value, None::<Value>, "node {i} reads thing {k}");
    for u in [Unit::thing(t), Unit::kept(t)] {
        assert_eq!(w.store(i).synced(&u), None, "node {i} syncs {u:?}");
        assert!(w.store(i).entries(&u).unwrap().is_empty(), "node {i} keeps entries of {u:?}");
    }
    assert!(!w.engine(i).keyed_things().contains(&t), "node {i} holds keys of thing {k}");
}

// spec/sync-set.md §2, spec/keys.md §4: a thing shared is read and written at both ends, whoever is told of it
// by a locator.
#[test]
fn a_shared_thing_is_read_and_written_both_ways() {
    let mut w = world_of(0, 2, 2);
    play(&mut w, &[New(0), Grant(0, 0, 1, Writes), Run]);
    all_read(&mut w, 0, 0, &[1]);
    play(&mut w, &[Write(1, 0), Run]);
    all_read(&mut w, 0, 1, &[0]);
    check(&mut w);
}

// spec/keys.md §12 Lost, spec/sync-opens.md §6: one removed forgets the thing whole, reads nothing written
// since, and stays so however often it meets those who stay.
#[test]
fn one_removed_forgets_once_and_for_good() {
    let mut w = world_of(0, 2, 2);
    play(&mut w, &[New(0), Grant(0, 0, 1, Writes), Run, Remove(0, 0, Holder::Node(1)), Run]);
    forgot(&mut w, 0, 1);
    play(&mut w, &[Write(0, 0), Run, Cut(0, 1), Run, PowerOff(1), Write(0, 0), PowerOn(1), Run]);
    forgot(&mut w, 0, 1);
    check(&mut w);
}

// spec/links.md §2: one removed comes back by a link, and reads what was written while it was out.
#[test]
fn one_removed_rejoins_by_a_link() {
    let mut w = world_of(0, 2, 2);
    play(&mut w, &[New(0), Grant(0, 0, 1, Reads), Run, Remove(0, 0, Holder::Node(1)), Run, Write(0, 0), Run]);
    forgot(&mut w, 0, 1);
    let t = thing(&w, 0);
    let l = w.make_link(0, t, Role::Write);
    w.redeem(1, &l);
    w.run();
    all_read(&mut w, 0, 0, &[1]);
    play(&mut w, &[Write(1, 0), Run]);
    all_read(&mut w, 0, 1, &[0]);
    check(&mut w);
}

// spec/keys.md Properties (Removed readers stop), spec/sync-judgement.md §2 Logs: node 2 leaves node 1's account,
// which reads node 0's thing. The removal is written on the account alone; it reaches node 0 by the account's
// log, so what node 0 writes after it the removed node does not read, and those who stay do.
#[test]
fn a_removal_inside_an_account_reaches_what_it_reads() {
    let mut w = world_of(0, 2, 3);
    // node 1 is of account 1, node 2 paired to account 0
    play(&mut w, &[New(1), Grant(1, 0, 0, Reads), Run]);
    all_read(&mut w, 0, 1, &[0, 2]);
    play(&mut w, &[Unpair(0, 2), Run, Write(1, 0), Run]);
    all_read(&mut w, 0, 1, &[0]);
    forgot(&mut w, 0, 2);
    let t = thing(&w, 0);
    let p = osis_engine::sync::Proven { keyed: [(w.node(0).account.unwrap(), [0; 32])].into(), ..Default::default() };
    assert_eq!(w.engine(1).peer_role(&t, &p), Some(Role::Read), "the account reads it still");
    check(&mut w);
}

// spec/sync-store.md Properties, spec/sync-judgement.md §4 (Giving a body): two readers who never meet read each
// other's writes by a blind store between them, which reads nothing.
#[test]
fn a_blind_store_carries_between_readers_who_never_meet() {
    let mut w = world_of(0, 3, 3);
    play(&mut w, &[New(0), Grant(0, 0, 1, Syncs), Grant(0, 0, 2, Writes), Run, Partition(0, 2), Write(0, 0), Run]);
    let t = thing(&w, 0);
    assert_eq!(w.store(1).synced(&Unit::kept(t)), Some(Holding::Kept));
    assert_eq!(reads(w.engine(1), &t).value, None, "the store reads nothing");
    all_read(&mut w, 0, 0, &[2]);
    play(&mut w, &[Write(2, 0), Run]);
    all_read(&mut w, 0, 2, &[0]);
    // and one that comes to read it by the store alone reads it whole
    play(&mut w, &[PowerOff(0), Run, Write(2, 0), Run, Partition(1, 2), PowerOn(0), Run]);
    all_read(&mut w, 0, 2, &[0]);
}

// spec/sync-opens.md Properties (A member is never locked out for long): node 2, of the account, misses its keys'
// rotation; behind, it is served by nobody who holds the new ones until it hears, and then reads on.
#[test]
fn a_member_that_is_behind_catches_up() {
    let mut w = world_of(0, 2, 4);
    // nodes 0 and 2 of account 0, 1 and 3 of account 1; node 3 is removed while 1's thing reads account 1
    play(&mut w, &[New(0), Grant(0, 0, 1, Writes), Run, PowerOff(2)]);
    play(&mut w, &[New(0), Run]);
    let (a, b) = (w.node(0).account.unwrap(), w.node(1).account.unwrap());
    assert_ne!(a, b);
    play(&mut w, &[PowerOff(1), Write(0, 0), Run, PowerOff(0), PowerOn(1), PowerOn(2), Write(1, 0), Run, PowerOn(0), Run]);
    all_read(&mut w, 0, 0, &[1, 2, 3]);
    play(&mut w, &[PowerOff(1), Unpair(0, 2), Run, Write(0, 0), Run, PowerOn(1), Run]);
    all_read(&mut w, 0, 0, &[1, 3]);
    check(&mut w);
}

// spec/sync-store.md §3 (Stores serve every side): two admins remove each other while a blind store stands
// between; each reads on what its own side writes, by the store, and neither what the other writes since.
#[test]
fn a_fork_with_a_blind_store_goes_on_at_each_side() {
    use osis_schema::core_types::NotificationKind as N;
    let mut w = world_of(0, 3, 3);
    let admin = crate::harness::grant(Role::Admin);
    play(&mut w, &[New(0), Grant(0, 0, 1, Syncs), Run]);
    let t = thing(&w, 0);
    let a = [0, 1, 2].map(|i| w.node(i).account.unwrap());
    w.told(0, t, a[2], &admin).unwrap();
    play(&mut w, &[Strong(2, None, 0), Run, Partition(0, 2), Partition(0, 1), Partition(1, 2)]);
    w.expect(|_, k| matches!(k, N::Fork(_) | N::LostAccess(_) | N::OwnWriteInvalid(_)));
    play(&mut w, &[Remove(0, 0, Holder::Node(2)), Remove(2, 0, Holder::Node(0)), Write(0, 0), Write(2, 0)]);
    let vals = [0, 2].map(|i| reads(w.engine(i), &t).value.unwrap());
    play(&mut w, &[Heal, Run]);
    for (i, v) in [0, 2].into_iter().zip(&vals) {
        assert_eq!(reads(w.engine(i), &t).value.as_ref(), Some(v), "node {i} reads its own side");
    }
    assert_eq!(w.store(1).synced(&Unit::kept(t)), Some(Holding::Kept), "the store keeps it for both");
    let _ = Gives::Reads;
}
