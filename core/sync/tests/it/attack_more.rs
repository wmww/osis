//! Hostile acts over sync after each honest step (spec/actors.md, Properties; spec/sync-store.md, Properties): node 1, Mallory, was of node
//! 0's account A, whose actor is F, and is revoked while it meets nobody but node 4, a friend who is still in on T. What it goes on
//! doing as F with the keys it had reaches the others by the friend.

use crate::harness::*;
use osis_base::{CommitId, Role, Tid};
use osis_blob::Unit;
use osis_engine::flows::Lowering;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    /// The control.
    Nothing,
    Write,
    /// Lets the friend in as admin.
    Raise,
    /// Revokes node 2.
    Revoke,
    /// Revokes node 0 from A: F gets new keys.
    Keys,
}

fn value(w: &mut World, i: usize, t: Tid) -> Option<String> {
    match w.engine(i).get(&t, &osis_base::Ak::new("x:v.0").unwrap()).unwrap() {
        Some(osis_base::Value::Str(x)) => Some(x.to_string()),
        _ => None,
    }
}

fn sets(w: &mut World, i: usize, t: Tid, v: &str) -> CommitId {
    let v = v.to_string();
    w.write(i, |e| {
        let mut m = osis_engine::Mutation::new();
        m.set(t, &osis_base::Ak::new("x:v.0").unwrap(), &osis_base::Value::Str(v)).unwrap();
        e.commit(m).unwrap().unwrap()
    })
}

fn lowers(w: &mut World, i: usize, t: Tid, actor: osis_base::ActorId) {
    w.write(i, |e| e.lower(&t, &Lowering { actor, new: None, retain: None })).unwrap();
}

fn stored(w: &mut World, by: usize, at: usize, t: Tid, c: &CommitId) -> bool {
    let blobs = w.engine(by).commit_blobs(c).unwrap_or_default();
    blobs.iter().any(|b| w.store(at).entry(&Unit::Kept(t), b).unwrap().is_some())
}

/// The same, or a snapshot no older.
fn carried(w: &mut World, by: usize, at: usize, t: Tid, c: &CommitId, from: osis_base::Time) -> bool {
    let covers: Vec<CommitId> = w.engine(by).commit_ids().into_iter().filter(|x| w.engine(by).header(x).is_some_and(|h| h.kind == osis_commit::Kind::Snapshot && h.ts.wall_ms() >= from && h.things().contains(&t))).collect();
    covers.iter().chain([c]).any(|x| stored(w, by, at, t, x))
}

/// The world before the revoke, T, and the actors of nodes 0, 2, 3, 4, 5.
fn before(friend: Role) -> (World, Tid) {
    let mut w = World::new(0);
    w.cap = WIDE_CAP;
    w.expect(|_, _| true);
    w.add_node();
    w.run();
    w.pair(0);
    w.run();
    for _ in 2..6 {
        w.add_node();
    }
    w.run();
    let l = w.make_link(0, w.node(0).account.unwrap().profile, Role::Read);
    for i in 2..6 {
        w.redeem(i, &l);
    }
    w.run();
    let t = make(&mut w, 0);
    for (i, r) in [(2, Role::Write), (3, Role::Sync), (4, friend)] {
        let a = w.node(i).account.unwrap().actor;
        w.told(0, t, a, &grant(r)).unwrap();
        w.run();
    }
    for i in 1..5 {
        if w.engine(i).role_on(&t).is_none() || !w.engine(i).closure_holds(&t) {
            hold(&mut w, i, t);
        }
        w.write(i, |e| e.publish_dial_on(&[t])).ok();
    }
    w.run();
    let c = sets(&mut w, 1, t, "by Mallory in time");
    w.run();
    w.advance(60_000);
    assert!(stored(&mut w, 1, 3, t, &c), "control: the store has it");
    for i in [0, 2, 4] {
        assert_eq!(value(&mut w, i, t).as_deref(), Some("by Mallory in time"), "control: node {i}");
    }
    (w, t)
}

fn story(friend: Role, act: Act, back: i64) {
    let what = format!("friend {friend:?}, {act:?}, back {back}");
    let (mut w, t) = fixture_with(&format!("attack_more {friend:?}"), || before(friend));
    let [a0, a2, a4, a5] = [0, 2, 4, 5].map(|i| w.node(i).account.unwrap());
    // Mallory meets the friend alone, and the friend nobody else
    for i in [0, 2, 3, 5] {
        w.partition(1, i);
        w.partition(4, i);
    }
    w.run();
    let root = w.engine(1).node_actor();
    lowers(&mut w, 0, a0.thing, root);
    w.run();
    sets(&mut w, 0, t, "after the revoke");
    w.run();
    w.advance(60_000);
    // what Mallory does, not having heard
    let had = w.engine(1).commit_ids();
    w.skew(1, -back);
    match act {
        Act::Nothing => {}
        Act::Write => drop(sets(&mut w, 1, t, "by Mallory late")),
        Act::Raise => drop(w.grants(1, t, a4.actor, &grant(Role::Admin)).unwrap()),
        Act::Revoke => lowers(&mut w, 1, t, a2.actor),
        Act::Keys => {
            let zero = w.engine(0).node_actor();
            lowers(&mut w, 1, a0.thing, zero);
        }
    }
    w.run();
    let made: Vec<CommitId> = w.engine(1).commit_ids().into_iter().filter(|c| !had.contains(c)).collect();
    let roles: Vec<CommitId> = made.into_iter().filter(|c| w.engine(1).header(c).is_some_and(|h| h.kind.is_role() && h.things().contains(&t))).collect();
    if act != Act::Nothing {
        sets(&mut w, 1, t, "by Mallory later");
    }
    w.run();
    w.advance(60_000);
    // the friend comes back, Mallory stays behind it
    for i in [0, 2, 3] {
        w.rejoin(4, i);
    }
    w.run();
    w.advance(120_000);
    // (what it did to roles came to all by the friend)
    assert!(!matches!(act, Act::Raise | Act::Revoke) || !roles.is_empty() && roles.iter().any(|c| w.engine(2).holds_commit(c)), "{what}: control: node 2 holds none of {roles:?}");
    let role = |w: &mut World, i: usize, a: osis_base::ActorId| w.engine(i).core.role_now(&a, &t);
    let check = |w: &mut World, step: &str, v: &str| {
        for i in [0, 2] {
            assert_eq!(value(w, i, t).as_deref(), Some(v), "{what}, {step}: node {i} reads");
            assert_eq!([a0.actor, a2.actor, a4.actor].map(|a| role(w, i, a)), [Some(Role::Admin), Some(Role::Write), Some(friend)], "{what}, {step}: node {i}, roles");
        }
    };
    check(&mut w, "the friend back", "after the revoke");
    // a write each, held by the store
    for (i, v) in [(2, "by two"), (0, "by zero")] {
        let from = w.node_now(i);
        let c = sets(&mut w, i, t, v);
        w.run();
        w.advance(60_000);
        check(&mut w, v, v);
        assert!(carried(&mut w, i, 3, t, &c, from), "{what}: the store has what node {i} wrote");
    }
    // one joins
    w.told(0, t, a5.actor, &grant(Role::Read)).unwrap();
    w.run();
    w.advance(60_000);
    check(&mut w, "one joined", "by zero");
    let (v5, pends, forks) = (value(&mut w, 5, t), w.engine(5).pending_on_a_fork(&t), w.engine(5).forks_held().len());
    println!("{what}: who joins reads {v5:?}, pends {pends}, forks {forks}; node 0 {}, node 2 {}", w.engine(0).forks_held().len(), w.engine(2).forks_held().len());
    assert!(v5.as_deref() == Some("by zero") || pends || forks > 0, "{what}: who joins reads {v5:?} and is asked nothing");
    // everybody hears everybody, Mallory too; new keys again
    w.heal();
    w.run();
    w.advance(120_000);
    check(&mut w, "Mallory back", "by zero");
    sets(&mut w, 0, t, "the last");
    w.run();
    w.advance(60_000);
    check(&mut w, "the last", "the last");
    // (what is new is not Mallory's to read, whoever else is told)
    assert_ne!(value(&mut w, 1, t).as_deref(), Some("the last"), "{what}: Mallory reads on");
    // it all ends
    let from = w.deliveries;
    w.advance(3_600_000);
    println!("{what}: {} steps in an hour of nothing", w.deliveries - from);
}

/// Every one that goes wrong is said.
fn all(act: Act) {
    let mut wrong = vec![];
    for friend in [Role::Read, Role::Write] {
        for back in [0, 120_000] {
            if let Err(e) = std::panic::catch_unwind(|| story(friend, act, back)) {
                wrong.push(e.downcast_ref::<String>().cloned().unwrap_or_default().chars().take(900).collect::<String>());
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
#[ignore = "by hand"]
fn one_revoked_goes_on_writing_by_a_friend() {
    all(Act::Write);
}

#[test]
#[ignore = "by hand"]
fn one_revoked_goes_on_granting_by_a_friend() {
    all(Act::Raise);
}

#[test]
#[ignore = "by hand"]
fn one_revoked_goes_on_revoking_by_a_friend() {
    all(Act::Revoke);
}

#[test]
#[ignore = "by hand"]
fn one_revoked_replaces_keys_by_a_friend() {
    all(Act::Keys);
}

// spec/sync-store.md Properties, A revoked writer stops: Mallory, revoked from A, has given F rival keys. Node 0 goes on, revokes another
// node and so replaces F's keys once more. Whether the store, which takes no side, takes from Mallory still what it writes then
#[test]
#[ignore = "issues/a-rival-of-keys-lives-on-at-a-store.md"]
fn a_rival_of_replaced_keys_ends_at_a_store() {
    let (mut w, t) = fixture_with(&format!("attack_more {:?}", Role::Read), || before(Role::Read));
    let a0 = w.node(0).account.unwrap();
    // Mallory finds the store by its profile
    let l = w.make_link(3, w.node(3).account.unwrap().profile, Role::Read);
    w.redeem(1, &l);
    w.run();
    assert!(w.links_of(1).iter().any(|x| x.1 == 3), "control: Mallory meets the store");
    for i in [0, 2, 3, 5] {
        w.partition(1, i);
        w.partition(4, i);
    }
    w.run();
    let (zero, one) = (w.engine(0).node_actor(), w.engine(1).node_actor());
    lowers(&mut w, 0, a0.thing, one);
    lowers(&mut w, 1, a0.thing, zero);
    w.run();
    w.heal();
    w.run();
    w.advance(120_000);
    let takes = |w: &mut World, when: &str| {
        let c = sets(w, 1, t, &format!("junk {when}"));
        w.run();
        w.advance(120_000);
        // (or anything else of its that node 0 never took)
        let all = w.engine(1).commit_ids();
        let own: Vec<CommitId> = all.into_iter().filter(|x| !w.engine(1).header(x).unwrap().kind.is_role() && !w.engine(0).holds_commit(x)).collect();
        let got = own.iter().any(|x| stored(w, 1, 3, t, x));
        println!("Mallory's node {} meets {:?}, its own {}, among them the text {}", 1, w.links_of(1).iter().map(|x| x.1).collect::<Vec<_>>(), own.len(), own.contains(&c));
        println!("{when}: the store takes Mallory's {got}; forks at the store {}, at node 0 {}, at node 2 {}", w.engine(3).forks_held().len(), w.engine(0).forks_held().len(), w.engine(2).forks_held().len());
        got
    };
    takes(&mut w, "while the fork is new");
    for n in 0..2 {
        let j = w.pair(0);
        w.run();
        let root = w.engine(j).node_actor();
        lowers(&mut w, 0, a0.thing, root);
        w.run();
        w.advance(120_000);
        let took = takes(&mut w, &format!("after {} more successions", n + 1));
        if n == 1 {
            assert!(!took, "Mallory writes at the store for good");
        }
    }
}

#[test]
#[ignore = "by hand"]
fn control_nothing_is_done() {
    all(Act::Nothing);
}
