//! Hostile acts over sync after each honest step (spec/actors.md, Properties; spec/sync-store.md, Properties): node 1, Mallory, was of node
//! 0's account A, whose actor is F, and is revoked while it meets nobody but node 4, a friend who is still in on T. What it goes on
//! doing as F with the keys it had reaches the others by the friend.

use crate::harness::*;
use osis_base::{BlobId, CommitId, Role, Tid};
use osis_blob::Unit;
use osis_engine::flows::Lowering;
use std::collections::BTreeSet;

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

/// A thing's room at a store in a fork of its writers' keys: node 0 and Mallory revoke each other, and the store hears of `first` (0 or
/// 1) before the other. Then node 0 writes, and Mallory fills the store.
struct Fork {
    w: World,
    t: Tid,
    f: osis_base::ActorId,
    /// Mallory's key of F for admin from before the revokes.
    old: osis_crypto::ActingKeys,
    n: usize,
    cap: u64,
    /// What the store had before, and what node 0 wrote since.
    had: BTreeSet<BlobId>,
    honest: BTreeSet<BlobId>,
}

/// The payload of what is written, and the room the store has beside what it had.
const FAT: usize = 25_000;
const ROOM: u64 = 13 * 40_000;

/// Nodes 0 and 1, Mallory, of an account whose actor F administers T; node 2, a friend of Mallory's, and node 3 keep T in blind stores.
fn room() -> (World, Tid) {
    let mut w = World::new(0);
    w.cap = WIDE_CAP;
    w.expect(|_, _| true);
    w.add_node();
    w.run();
    w.pair(0);
    w.add_node();
    w.add_node();
    w.run();
    for (i, j) in (0..4).flat_map(|i| (0..4).map(move |j| (i, j))).filter(|(i, j)| i != j) {
        w.discover(i, j);
    }
    let t = make(&mut w, 0);
    for i in [2, 3] {
        let a = w.node(i).account.unwrap().actor;
        w.told(0, t, a, &grant(Role::Sync)).unwrap();
        hold(&mut w, i, t);
    }
    // (they meet by what else they know of each other)
    for (i, j) in [(2, 3), (1, 2), (1, 3)] {
        let l = w.make_link(j, w.node(j).account.unwrap().profile, Role::Read);
        w.redeem(i, &l);
        w.run();
    }
    sets(&mut w, 0, t, "before");
    w.run();
    w.advance(60_000);
    (w, t)
}

impl Fork {
    fn new(first: usize) -> Fork {
        let (mut w, t) = fixture_with("room in a fork", room);
        let a0 = w.node(0).account.unwrap();
        let mut ear = ear::Ear::default();
        for c in w.engine(1).commit_ids() {
            let p = w.engine(1).package(&c).unwrap().unwrap();
            ear.made(1, osis_commit::CommitBlob::decode(&p.bytes).unwrap());
            ear.pages.0.extend(p.blobs);
        }
        for r in w.engine(1).actor_records() {
            ear.shown(w.engine(1).record(&r).unwrap().unwrap());
        }
        let admin = w.engine(1).core.actor(&a0.actor).unwrap().keys.at(Role::Admin).id();
        let own = w.engine(1).identity().key().clone();
        let old = ear.secrets(&own).into_iter().find(|s| s.id() == admin).unwrap();
        let old = osis_crypto::ActingKeys::new(a0.actor, [old]).unwrap();
        // the two sides, each with nobody of the other
        let sides = [vec![0], vec![1, 2]];
        for (i, j) in sides[0].iter().flat_map(|i| sides[1].iter().map(move |j| (*i, *j))) {
            w.partition(i, j);
        }
        for i in &sides[1 - first] {
            w.partition(*i, 3);
        }
        w.run();
        let (zero, one) = (w.engine(0).node_actor(), w.engine(1).node_actor());
        lowers(&mut w, 0, a0.thing, one);
        lowers(&mut w, 1, a0.thing, zero);
        w.run();
        w.advance(60_000);
        w.heal();
        w.run();
        w.advance(120_000);
        assert_eq!(w.engine(3).forks_held().len(), 1, "control: the store holds the fork");
        let mut x = Fork { w, t, f: a0.actor, old, n: 0, cap: 0, had: BTreeSet::new(), honest: BTreeSet::new() };
        x.had = x.stored();
        let caps = osis_engine::sync::Caps { policy: [("bytes".to_string(), x.used() + ROOM)].into(), ..Default::default() };
        x.w.store(3).clone().set_caps(&caps);
        x.cap = x.used() + ROOM;
        x
    }
    fn stored(&mut self) -> BTreeSet<BlobId> {
        self.w.store(3).entries(&Unit::Kept(self.t)).unwrap().into_iter().filter(|e| !e.role()).map(|e| e.blob).collect()
    }
    fn used(&self) -> u64 {
        self.w.store(3).usage(&Unit::Kept(self.t)).unwrap().0.bytes
    }
    /// Node `i` writes `n` values, each on an aspect of its own.
    fn writes(&mut self, i: usize, n: usize) {
        for _ in 0..n {
            self.n += 1;
            let (t, ak, v) = (self.t, osis_base::Ak::new(format!("x:n{}.0", self.n)).unwrap(), format!("{:0w$}", self.n, w = FAT));
            let c = self.w.write(i, |e| {
                let mut m = osis_engine::Mutation::new();
                m.set(t, &ak, &osis_base::Value::Str(v)).unwrap();
                e.commit(m).unwrap().unwrap()
            });
            self.w.run();
            if i == 0 {
                assert!(stored(&mut self.w, 0, 3, t, &c), "the store takes what node 0 writes");
                self.honest.extend(self.w.engine(0).commit_blobs(&c).unwrap().iter());
            }
        }
        self.w.advance(60_000);
        self.stands(&format!("node {i} wrote {n}"));
    }
    /// `by` stamps `n` blobs of nothing, given to the store.
    fn junk(&mut self, by: &osis_crypto::ActingKeys, n: usize) {
        let (unit, mut rng) = (Unit::Kept(self.t), osis_crypto::SeededRng::from_u64(self.n as u64));
        for _ in 0..n {
            self.n += 1;
            let (_, bytes) = osis_blob::frame(&osis_blob::Prefix::new([0; 16], None).unwrap(), &vec![0; FAT], &mut rng).unwrap();
            let (blob, wrap) = (osis_blob::blob_id(&bytes), osis_blob::Wrap::Sealed([7; osis_crypto::WRAP_LEN]));
            let stamp = osis_blob::Stamp::sign(by, &unit.name(), &blob, &wrap, &mut rng).unwrap();
            let mut store = self.w.store(3).clone();
            let e = self.w.engine(3);
            assert!(e.stamp_taken(&unit, &blob, &wrap, &stamp), "control: the store takes its stamp");
            store.take(&unit, &osis_sync::types::Entry { blob, wrap, stamp: Some(stamp), own: false, class: osis_blob::Class::Durable, expires: None }, bytes, &*e).unwrap();
        }
    }
    /// The store has all it had, and all node 0 wrote since, and is within its caps.
    fn stands(&mut self, when: &str) {
        let now = self.stored();
        let used = self.used();
        assert!(self.had.is_subset(&now), "{when}: the store let go of {} from before", self.had.difference(&now).count());
        assert!(self.honest.is_subset(&now), "{when}: the store let go of {} of node 0's {}", self.honest.difference(&now).count(), self.honest.len());
        assert!(used <= self.cap, "{when}: {used} used");
    }
    fn mallorys(&mut self) -> usize {
        let now = self.stored();
        now.difference(&self.had).filter(|b| !self.honest.contains(b)).count()
    }
}

// spec/sync-store.md §5 Sides. Mallory, once admin behind F, goes on by keys it made up, which no honest succession replaces at a store.
// Whatever it fills the store with, by its node over sync, by any number of sets made of the old keys, or by another it let in, the
// store keeps what it had and what the honest side writes, and takes more of that; whichever of the two it heard of first.
#[test]
fn a_rival_of_replaced_keys_pushes_nobody_out() {
    for first in [0, 1] {
        let mut x = Fork::new(first);
        x.writes(0, 1);
        x.writes(1, 18);
        let fat = x.mallorys();
        assert!((6..18).contains(&fat), "control: Mallory fills the room, {fat} of 18");
        x.writes(0, 1);
        // many sets
        let of = osis_base::SuccessionId::first(&x.f);
        let mut rng = osis_crypto::SeededRng::from_u64(9);
        let ts = osis_base::Ts::make(x.w.node_now(1), 0).unwrap();
        for _ in 0..6 {
            let k = osis_crypto::ActorSecret::from_seed(&osis_crypto::Secret32::random(&mut rng));
            let gives = osis_base::Gives::Whole(osis_base::LevelKeys::one(k.key().clone()));
            let s = osis_commit::SignedSuccession::make(&x.old, [of], [], gives, ts, None, &mut rng).unwrap().0;
            x.w.write(1, |e| e.learn_records(vec![osis_commit::Record::Succession(std::sync::Arc::new(s))])).unwrap();
            x.w.run();
            x.junk(&osis_crypto::ActingKeys::new(x.f, [k]).unwrap(), 3);
            x.stands("a set more");
        }
        // another it lets in
        let a2 = x.w.node(2).account.unwrap().actor;
        let t = x.t;
        x.w.grants(1, t, a2, &grant(Role::Write)).unwrap();
        x.w.run();
        // (a store that heard of the honest side first goes by it, and takes nothing by a grant of Mallory's)
        if first == 1 {
            let own = make(&mut x.w, 2);
            let by = x.w.engine(2).signs_on(&own, None).unwrap();
            assert_eq!(by.by().actor, a2);
            x.junk(&by, 15);
            x.stands("one let in");
        }
        x.writes(0, 1);
    }
}

#[test]
#[ignore = "by hand"]
fn control_nothing_is_done() {
    all(Act::Nothing);
}

// spec/actors.md Properties, Had in time stays, over sync, nobody hostile: node 1 wrote on T as F what reached node 2 alone, and is then revoked from A by
// node 0, that never had it. Node 4, an admin of T, hears of that and says a word for what it had of node 1. Node 2 then meets node `first` alone
fn had_by_one(first: usize) -> [Option<String>; 3] {
    let (mut w, t) = fixture_with("attack_more Admin", || before(Role::Admin));
    let a0 = w.node(0).account.unwrap();
    for i in [0, 3, 4, 5] {
        w.partition(1, i);
        w.partition(2, i);
    }
    w.run();
    sets(&mut w, 1, t, "had by node 2 alone");
    w.run();
    w.advance(5_000);
    assert_eq!([2, 4].map(|i| value(&mut w, i, t)), [Some("had by node 2 alone".into()), Some("by Mallory in time".into())], "control");
    w.partition(1, 2);
    w.run();
    let root = w.engine(1).node_actor();
    let words = |w: &mut World| w.engine(4).commit_ids().into_iter().filter(|c| w.engine(4).header(c).is_some_and(|h| h.role.as_ref().is_some_and(|r| !r.against.is_empty()))).count();
    let had = words(&mut w);
    lowers(&mut w, 0, a0.thing, root);
    w.run();
    w.advance(60_000);
    assert!(words(&mut w) > had, "control: node 4 holds a word on it");
    w.rejoin(2, first);
    w.run();
    w.advance(60_000);
    for i in [0, 3, 4, 5] {
        w.rejoin(2, i);
    }
    w.run();
    w.advance(120_000);
    [0, 2, 4].map(|i| value(&mut w, i, t))
}

#[test]
#[ignore = "a fault: an answer that comes before its succession keeps who had a text in time from saying so (spec/actors.md §5.5)"]
fn what_one_had_in_time_stays_whomever_it_meets_first() {
    let all = [0, 4].map(had_by_one);
    assert!(all.iter().flatten().all(|x| x.as_deref() == Some("had by node 2 alone")), "nodes 0, 2, 4, node 2 meeting 0 first, 4 first: {all:?}");
}
