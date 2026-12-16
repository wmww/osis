//! Who opens what, as rosters change (spec/keys.md): nodes that give each other every unit they share, sealed
//! as a sync carries it, and beside each an eavesdropper who gets all of it, keeps every key the node ever
//! opened, and opens what can be opened with them.
//!
//! `World` speaks of nodes by number and of things by name. `tell` gives everyone everything until nothing
//! new is written: what a sync with everyone comes to.

use crate::common::*;
use osis_base::{Actor, CommitId, KeyId, Role, Strong, Tid, Value};
use osis_commit::CommitBlob;
use osis_engine::flows::Lowering;
use osis_engine::flows::grants::History;
use osis_engine::peer::{Package, Peer};
use osis_engine::sync::{Entry, Opened, Unit};
use osis_engine::{Error, Mutation};
use osis_keys::Ring;
use osis_schema::RawKey;
use osis_schema::core_types as ct;
use std::collections::{BTreeMap, BTreeSet};

use Role::*;

mod finalize;
mod peers;

struct World {
    nodes: Vec<Peer>,
    /// Every commit made, oldest first.
    made: Vec<Package>,
    /// The entries sealed, by unit and entry, each by whoever could first.
    sealed: BTreeMap<(Unit, Entry), osis_engine::sync::Made>,
    rng: osis_crypto::SeededRng,
    /// Per node, what one who was it ever opens.
    ears: Vec<Ring>,
    things: BTreeMap<&'static str, Tid>,
    /// The nodes that are gone: they make and take nothing.
    gone: BTreeSet<usize>,
}

impl World {
    fn new(n: usize) -> World {
        let nodes = Nodes::new(n, 2).peers;
        let ears = nodes.iter().map(|p| {
            let mut r = Ring::default();
            r.act_as(p.engine.identity().actor().clone());
            r
        });
        let mut w = World { ears: ears.collect(), nodes, made: Vec::new(), sealed: BTreeMap::new(), rng: osis_crypto::SeededRng::from_u64(7), things: BTreeMap::new(), gone: BTreeSet::new() };
        w.tell();
        w
    }

    fn node(&self, i: usize) -> Tid {
        self.nodes[i].engine.tid()
    }

    /// Node 0 makes things: those named with a capital are actors.
    fn make(&mut self, names: &[&'static str]) {
        for n in names {
            let admin = self.node(0);
            let e = &mut self.nodes[0].engine;
            let mut m = Mutation::new();
            let t = if n.starts_with(char::is_uppercase) { e.new_actor_in(&mut m, admin) } else { e.new_thing(&mut m, admin) };
            e.commit(m).unwrap();
            self.things.insert(n, t);
            for (i, p) in self.nodes.iter_mut().enumerate() {
                if i > 0 {
                    p.engine.hold(Strong(t)).unwrap();
                }
            }
        }
        self.tell();
    }

    /// The actor `name` is: a thing's, or `#i` for node i's own thing.
    fn actor(&self, name: &str) -> Actor {
        match name.strip_prefix('#') {
            Some(i) => Actor::Thing(self.node(i.parse().unwrap())),
            None => Actor::Thing(self.things[name]),
        }
    }

    /// Node `by` grants, and tells.
    fn grants(&mut self, by: usize, on: &str, to: &str, role: Role) {
        self.grants_with(by, on, to, role, History::All);
        self.tell();
    }

    /// Node `by` grants, shown the records of whom, telling nobody yet.
    fn grants_with(&mut self, by: usize, on: &str, to: &str, role: Role, history: History) {
        let (t, a) = (self.things[on], self.actor(to));
        let pass = self.nodes[by].engine.open_pass();
        self.show(by, a.thing().unwrap());
        self.nodes[by].engine.grant_with(&t, a, &grant(role), history).unwrap();
        self.nodes[by].engine.close_pass(pass).unwrap();
        self.nodes.iter().for_each(|p| p.clock.advance(1_000));
    }

    /// Node `to` is shown actor `a`'s records by whoever holds it (spec/permissions.md §2.4).
    fn show(&mut self, to: usize, a: Tid) {
        for from in (0..self.nodes.len()).filter(|n| *n != to).collect::<Vec<_>>() {
            if self.nodes[from].engine.closure_holds(&a) && !self.nodes[to].engine.closure_holds(&a) {
                self.serve(from, to, &Unit::log(a));
            }
        }
    }

    /// Node `by` removes, telling nobody yet.
    fn removes(&mut self, by: usize, on: &str, who: &str) {
        let (t, a) = (self.things[on], self.actor(who));
        self.nodes[by].engine.lower(&t, &Lowering { actor: a, new: None, retain: None }).unwrap();
        self.nodes.iter().for_each(|p| p.clock.advance(1_000));
    }

    fn writes(&mut self, by: usize, on: &str, v: &str) -> Result<CommitId, Error> {
        let mut m = Mutation::new();
        m.set(self.things[on], &REG, &s(v)).unwrap();
        let r = self.nodes[by].engine.commit(m).map(Option::unwrap);
        self.nodes.iter().for_each(|p| p.clock.advance(1_000));
        r
    }

    fn reads(&mut self, i: usize, on: &str) -> Option<String> {
        match self.nodes[i].engine.get(&self.things[on], &REG.name()).unwrap() {
            Some(Value::Str(x)) => Some(x.to_string()),
            None => None,
            x => panic!("{x:?}"),
        }
    }

    /// Takes up what was made since. Oldest first at each node.
    fn note(&mut self) -> usize {
        let before = self.made.len();
        for (_, p) in self.nodes.iter_mut().enumerate().filter(|(i, _)| !self.gone.contains(i)) {
            let mut new: Vec<_> = p.engine.commit_ids().into_iter().filter(|c| !self.made.iter().any(|x| x.id == *c)).map(|c| (p.engine.header(&c).unwrap(), c)).collect();
            new.retain(|(h, _)| h.kind == osis_commit::Kind::Role || h.aspects.iter().all(|a| self.things.values().any(|t| *t == a.tid)));
            new.sort_by_key(|(h, _)| h.ts);
            for (_, c) in new {
                self.made.push(p.engine.package(&c).unwrap().unwrap());
            }
        }
        self.made.len() - before
    }

    /// Gives node `i` every entry of every unit it wants, reads or follows that another holds, in one pass, the
    /// commits in the order made.
    fn sync(&mut self, i: usize) {
        let pass = self.nodes[i].engine.open_pass();
        // what opens, and which units there are, turns on what came before
        for _ in 0..3 {
            for from in (0..self.nodes.len()).filter(|j| *j != i && !self.gone.contains(j)).collect::<Vec<_>>() {
                for u in self.shared(from, i) {
                    self.serve(from, i, &u);
                }
            }
        }
        self.nodes[i].engine.close_pass(pass).unwrap();
        self.nodes[i].engine.passes_in_flight(&BTreeSet::new()).unwrap();
    }

    /// Node `i` is gone for good once everyone has what was noted of its commits.
    fn leaves(&mut self, i: usize) {
        (0..self.nodes.len()).filter(|n| *n != i).for_each(|n| self.sync(n));
        self.gone.insert(i);
    }

    /// The units node `from` serves node `to`: each it holds that `to`'s role or its want gives it, and the
    /// logs `to` follows.
    fn shared(&mut self, from: usize, to: usize) -> Vec<Unit> {
        let me = Actor::Thing(self.node(to));
        let mut things: Vec<Tid> = self.things.values().copied().collect();
        things.extend((0..self.nodes.len()).map(|n| self.node(n)));
        let mut out = Vec::new();
        for t in things {
            let (a, b) = (&self.nodes[from].engine, &self.nodes[to].engine);
            if a.closure_reads(&t) && a.some_reading_gives(&t, &me, Read) {
                out.push(Unit::thing(t));
            } else if a.closure_reads(&t) && a.some_reading_gives(&t, &me, Sync) {
                out.push(Unit::kept(t));
            } else if b.follows_log(&t) && !b.closure_holds(&t) {
                out.push(Unit::log(t));
            }
        }
        out
    }

    fn serve(&mut self, from: usize, to: usize, u: &Unit) {
        let (open, _) = self.nodes[from].engine.unit_records(u).unwrap();
        let m = self.nodes[from].engine.seal_records(u, &open, true, &mut self.rng).unwrap().unwrap();
        self.nodes[to].engine.open_entry(u, &m.wrap, &m.bytes).unwrap();
        for c in self.made.iter().map(|x| x.id).collect::<Vec<_>>() {
            for e in self.nodes[from].engine.unit_entries(u, &c).unwrap() {
                let k = (*u, e.clone());
                if !self.sealed.contains_key(&k) {
                    let Some(m) = self.nodes[from].engine.seal_entry(u, &e, &[], &mut self.rng).unwrap() else { continue };
                    self.sealed.insert(k.clone(), m);
                }
                let m = &self.sealed[&k];
                let missing = self.nodes[to].engine.commit_parts_missing();
                let e2 = &mut self.nodes[to].engine;
                if e2.header(&c).is_some() && !missing.get(&c).is_some_and(|x| x.iter().any(|ai| e.parts.contains(ai))) {
                    continue;
                }
                assert!(!matches!(e2.open_entry(u, &m.wrap, &m.bytes).unwrap(), Opened::Bad), "{u:?} {e:?}");
            }
        }
    }

    /// Everyone gets everything until nothing new is written.
    fn tell(&mut self) {
        self.note();
        let mut was = Vec::new();
        for round in 0.. {
            assert!(round < 20, "they never come to rest");
            for i in (0..self.nodes.len()).filter(|i| !self.gone.contains(i)).collect::<Vec<_>>() {
                self.sync(i);
            }
            // a commit may have to go by way of another
            let held: Vec<_> = self.nodes.iter().map(|p| p.engine.commit_parts_missing()).collect();
            if self.note() == 0 && held == was {
                break;
            }
            was = held;
        }
        self.listen();
    }

    /// The eavesdroppers open what they can: of every key part ever made.
    fn listen(&mut self) {
        let mut parts = Vec::new();
        for pack in &self.made {
            let b = CommitBlob::decode(&pack.bytes).unwrap();
            let on = b.header.aspects.first().unwrap().tid;
            let read = |ak: &str| b.parts.iter().find(|p| b.header.aspects[p.ai].ak.as_str() == ak).and_then(|p| part(&b, p.ai));
            if let (Some(k), Some(x)) = (read("keys.0"), read("secrets.0")) {
                parts.push((on, ct::KEYS.decode(&k).unwrap(), ct::SECRETS.decode(&x).unwrap()));
            }
        }
        let rests: BTreeMap<KeyId, [u8; 32]> = parts.iter().flat_map(|(t, k, _)| k.records.iter().map(|(id, r)| (*id, osis_keys::rest(t, r)))).collect();
        for r in &mut self.ears {
            while parts.iter().any(|(t, k, x)| r.open(t, k, x, |id| rests.get(id).copied())) {}
        }
    }

    /// Whether one who was node `i` opens commit `c`'s content, by every key it ever came by.
    fn hears(&mut self, i: usize, c: &CommitId) -> bool {
        self.listen();
        let under = self.made.iter().find(|x| x.id == *c).expect("told").under.clone();
        assert!(!under.is_empty(), "nothing says which key it is under");
        under.iter().any(|(_, t, k)| {
            let mut r = self.ears[i].clone();
            for m in self.things.values().copied().chain(self.nodes.iter().map(|p| p.engine.tid())) {
                let bases: Vec<KeyId> = r.keys(&m).map(|x| *x.0).collect();
                for b in &bases {
                    r.derive(t, &m, b);
                }
            }
            r.holds(t, k)
        })
    }

    /// Whether node `i` opens commit `c` on `on` as any other holder seals it afresh now (spec/keys.md §10).
    fn is_passed(&mut self, i: usize, on: &str, c: &CommitId) -> bool {
        let t = self.things[on];
        let mut opened = false;
        for from in (0..self.nodes.len()).filter(|n| *n != i).collect::<Vec<_>>() {
            for u in [Unit::thing(t), Unit::kept(t)] {
                for e in self.nodes[from].engine.unit_entries(&u, c).unwrap() {
                    let Some(m) = self.nodes[from].engine.seal_entry(&u, &e, &[], &mut self.rng).unwrap() else { continue };
                    opened |= !matches!(self.nodes[i].engine.open_entry(&u, &m.wrap, &m.bytes).unwrap(), Opened::Shut);
                }
            }
        }
        opened
    }
}

/// What part `ai` of `b` reads as.
fn part(b: &CommitBlob, ai: usize) -> Option<Value> {
    let mut interner = osis_crdt::Interner::new();
    let id = b.id();
    osis_commit::read_part_whole(&b.header, &id, ai, osis_crdt::Checked::verified(&b.part(ai)?.delta), &mut interner, None).ok()?.fragment().read()
}

/// `t` is read by G1, that by G2, that by G3, which nodes 1 and 2 read; node 3 writes `t` by its own grant;
/// node 4 is an admin of every actor beside node 0.
fn deep() -> World {
    let mut w = World::new(5);
    w.make(&["G1", "G2", "G3", "t"]);
    for (on, to) in [("t", "G1"), ("G1", "G2"), ("G2", "G3"), ("G3", "#1"), ("G3", "#2")] {
        w.grants(0, on, to, Read);
    }
    w.grants(0, "t", "#3", Write);
    for on in ["G1", "G2", "G3", "t"] {
        w.grants(0, on, "#4", Admin);
    }
    w
}

// §Properties: nobody is locked out, at any depth; and the mint admin's own reader is none of them.
#[test]
fn who_reads_an_actor_reads_what_it_reads() {
    let mut w = deep();
    let c = w.writes(3, "t", "one").unwrap();
    w.tell();
    for i in 0..5 {
        assert_eq!(w.reads(i, "t").as_deref(), Some("one"), "node {i}");
        assert!(w.hears(i, &c), "node {i}");
    }
}

// §Properties, Removed readers stop: what is written once the removal and what follows from it are told is
// shut to the party removed, three actors deep; the rest read on.
#[test]
fn a_removal_three_actors_deep() {
    let mut w = deep();
    w.removes(0, "G3", "#1");
    w.tell();
    let c = w.writes(3, "t", "two").unwrap();
    w.tell();
    assert!(!w.hears(1, &c), "the one removed opens it");
    for i in [0, 2, 3, 4] {
        assert_eq!(w.reads(i, "t").as_deref(), Some("two"), "node {i}");
    }
    assert_eq!(w.reads(1, "t"), None, "lost is dropped");
}

// §5 When: the rotations a removal makes due are several commits. Its writer gone for good after any of them,
// the others who may write go on from what they hold.
#[test]
fn a_rotation_stopped_after_each_of_its_commits() {
    for stop in 1.. {
        let mut w = deep();
        w.removes(0, "G3", "#1");
        let made = w.note();
        let whole = w.made.len() - made;
        if stop > made {
            assert!(stop > 2, "a removal three actors deep is one commit an actor at least");
            break;
        }
        w.made.truncate(whole + stop);
        w.leaves(0);
        w.tell();
        let c = w.writes(3, "t", "two").unwrap();
        w.tell();
        assert!(!w.hears(1, &c), "stopped after {stop}: the one removed opens it");
        for i in [2, 3, 4] {
            assert_eq!(w.reads(i, "t").as_deref(), Some("two"), "stopped after {stop}: node {i}");
        }
    }
}

/// `X` and `Y` read each other: node 1 reads `X`, node 2 `Y`, node 3 writes both, `t` is read by `X`.
fn mutual() -> World {
    let mut w = World::new(4);
    w.make(&["X", "Y", "t"]);
    for (on, to, role) in [("X", "Y", Read), ("Y", "X", Read), ("X", "#1", Read), ("Y", "#2", Read), ("X", "#3", Admin), ("Y", "#3", Admin), ("t", "X", Read), ("t", "#3", Write)] {
        w.grants(0, on, to, role);
    }
    w
}

// §6 Left out: whichever of two things that read each other a party is removed from, it opens neither after,
// nor what they read, and whoever is left reads on by either.
#[test]
fn things_that_read_each_other() {
    for (from, who, gone, stays) in [("X", "#1", 1, 2), ("Y", "#2", 2, 1)] {
        let mut w = mutual();
        let c = w.writes(3, "t", "one").unwrap();
        w.tell();
        assert!(w.hears(1, &c) && w.hears(2, &c), "both read it by X or through Y");
        w.removes(0, from, who);
        w.tell();
        for on in ["X", "Y", "t"] {
            let c = w.writes(3, on, "two").unwrap();
            w.tell();
            assert!(!w.hears(gone, &c), "{who} removed from {from} opens {on}");
            assert_eq!(w.reads(stays, on).as_deref(), Some("two"), "{on} at node {stays}");
        }
    }
}

// §5: the same where one of the two is written only through the other.
#[test]
fn things_that_read_each_other_one_written_through_the_other() {
    let mut w = World::new(4);
    w.make(&["X", "Y"]);
    for (on, to, role) in [("X", "Y", Read), ("X", "#1", Read), ("X", "#3", Write), ("Y", "X", Write), ("Y", "#2", Read)] {
        w.grants(0, on, to, role);
    }
    w.removes(0, "X", "#1");
    w.note();
    w.leaves(0);
    w.tell();
    for on in ["X", "Y"] {
        let c = w.writes(3, on, "two").unwrap();
        w.tell();
        assert!(!w.hears(1, &c), "{on}");
        assert_eq!(w.reads(2, on).as_deref(), Some("two"), "{on}");
    }
}

// §8, §11: one granted without history reads what stands, and opens nothing written before; another granted
// with it later reads it all.
#[test]
fn a_grant_without_history() {
    let mut w = World::new(4);
    w.make(&["t"]);
    w.grants(0, "t", "#3", Write);
    let before = w.writes(3, "t", "one").unwrap();
    w.tell();
    w.grants_with(0, "t", "#1", Read, History::None);
    w.tell();
    assert_eq!(w.reads(1, "t").as_deref(), Some("one"), "it reads what stands");
    assert!(!w.hears(1, &before), "it opens the write");
    assert!(!w.is_passed(1, "t", &before), "it is handed the write under the new key");
    let after = w.writes(3, "t", "two").unwrap();
    w.tell();
    assert!(w.hears(1, &after));
    assert!(w.is_passed(1, "t", &after));
    assert_eq!(w.reads(1, "t").as_deref(), Some("two"));
    w.grants(0, "t", "#2", Read);
    assert!(w.hears(2, &before), "one granted with history reads from before");
    assert!(!w.hears(1, &before), "and gives the first nothing of it");
}

// §11: what the granter had not heard of is in no snapshot of its: another writer writes one that has it.
#[test]
fn a_write_made_beside_a_grant_without_history() {
    let mut w = World::new(4);
    w.make(&["t"]);
    w.grants(0, "t", "#3", Write);
    let beside = w.writes(3, "t", "beside").unwrap();
    w.grants_with(0, "t", "#1", Read, History::None);
    w.tell();
    assert!(!w.hears(1, &beside));
    assert!(!w.is_passed(1, "t", &beside));
    assert_eq!(w.reads(1, "t").as_deref(), Some("beside"));
}

// §8: the same of an actor, for what is minted with it and shared with nobody else. (What is boxed gives its
// whole history to whoever reads the actor: issues/simple-keys-build.md §6, Floors stop at one thing.)
#[test]
fn a_grant_without_history_on_a_mint_admin() {
    let mut w = World::new(2);
    w.make(&["M"]);
    let admin = w.things["M"];
    let e = &mut w.nodes[0].engine;
    let mut m = Mutation::new();
    let t = e.new_thing(&mut m, admin);
    m.set(t, &REG, &s("one")).unwrap();
    let before = e.commit(m).unwrap().unwrap();
    w.things.insert("t", t);
    w.nodes[1].engine.hold(Strong(t)).unwrap();
    w.tell();
    w.grants_with(0, "M", "#1", Read, History::None);
    w.tell();
    assert!(!w.hears(1, &before));
    assert_eq!(w.reads(1, "t").as_deref(), Some("one"));
    let after = w.writes(0, "t", "two").unwrap();
    w.tell();
    assert!(w.hears(1, &after));
}

// §4 Due, §Properties: a hostile writer makes a key that boxes nobody. The next writer to act replaces it, and
// the admins see who made it and remove it.
#[test]
fn a_hostile_writers_key_that_boxes_nobody() {
    let mut w = World::new(4);
    w.make(&["t"]);
    w.grants(0, "t", "#1", Read);
    w.grants(0, "t", "#2", Write);
    w.grants(0, "t", "#3", Write);
    let t = w.things["t"];
    let itself = [w.actor("#3")];
    w.nodes[3].engine.rotate_boxing_only(&t, &itself).unwrap();
    w.tell();
    let c = w.writes(2, "t", "two").unwrap();
    w.tell();
    for i in 0..4 {
        assert_eq!(w.reads(i, "t").as_deref(), Some("two"), "node {i}");
    }
    w.removes(0, "t", "#3");
    w.tell();
    assert!(w.hears(3, &c));
    let c = w.writes(2, "t", "three").unwrap();
    w.tell();
    assert!(!w.hears(3, &c));
    assert_eq!(w.reads(1, "t").as_deref(), Some("three"));
}

// §5, §10: a writer that cannot open a current key writes under one of its own; what is written meanwhile
// under either is read by all.
#[test]
fn a_writer_that_opens_no_current_key() {
    let mut w = World::new(4);
    w.make(&["t"]);
    w.grants(0, "t", "#1", Read);
    w.grants(0, "t", "#2", Write);
    w.grants(0, "t", "#3", Write);
    let t = w.things["t"];
    let all = ["#1", "#3"].map(|a| w.actor(a));
    // a pass that never ends: what it owes of boxes waits
    w.nodes[3].engine.open_pass();
    w.nodes[3].engine.rotate_boxing_only(&t, &all).unwrap();
    w.writes(3, "t", "by three").unwrap();
    // nobody who could box it has acted yet
    w.note();
    w.sync(2);
    assert_eq!(w.reads(2, "t"), None);
    w.writes(2, "t", "by two").unwrap();
    w.tell();
    for i in 0..4 {
        assert_eq!(w.reads(i, "t").as_deref(), Some("by two"), "node {i}");
    }
}

// spec/commits.md §2: role changes on several things are several commits, each whole without the others. In any
// order, and one at a time, they come to the same.
#[test]
fn role_commits_arriving_one_by_one() {
    let play = |w: &mut World| {
        w.removes(0, "G3", "#1");
        w.removes(4, "t", "G1");
        w.grants_with(4, "t", "G2", Read, History::All);
        w.note()
    };
    let mut want = None;
    for order in 0..6 {
        let mut w = deep();
        let new = play(&mut w);
        let late = w.made.split_off(w.made.len() - new);
        let mut order: Vec<usize> = (0..late.len()).map(|i| (i * [1, 1, 5, 7, 11, 13][order] + order) % late.len()).collect();
        let mut seen = BTreeSet::new();
        order.retain(|i| seen.insert(*i));
        order.extend((0..late.len()).filter(|i| !seen.contains(i)));
        for i in order {
            w.made.push(late[i].clone());
            for n in 1..4 {
                w.sync(n);
            }
        }
        w.tell();
        let c = w.writes(3, "t", "two").unwrap();
        w.tell();
        assert!(!w.hears(1, &c));
        let shown: Vec<Option<String>> = (0..5).map(|i| w.reads(i, "t")).collect();
        assert_eq!(&shown, want.get_or_insert(shown.clone()));
        assert_eq!(shown[2].as_deref(), Some("two"));
    }
}

// spec/sync-judgement.md §2 Logs: a follower told of an end and not of the grant it ends cannot tell what it
// ended. It seals nothing to that actor's keys until it can.
#[test]
fn a_log_lacking_the_grant_an_end_ends() {
    let mut w = World::new(4);
    w.make(&["M", "t"]);
    for (on, to, role) in [("t", "M", Read), ("t", "#3", Write)] {
        w.grants(0, on, to, role);
    }
    w.grants(0, "M", "#2", Read);
    let before = w.made.len();
    w.grants_with(0, "M", "#1", Read, History::All);
    w.removes(0, "M", "#1");
    w.note();
    // what it has of the grant is its header, as the log showed it before the end
    let late = w.made.split_off(before);
    let (grant, end) = (late[0].clone(), late[late.len() - 1].clone());
    let m = w.things["M"];
    let pass = w.nodes[3].engine.open_pass();
    let mut bare = grant.clone();
    let mut b = CommitBlob::decode(&grant.bytes).unwrap();
    b.parts.clear();
    bare.bytes = b.encode();
    w.nodes[3].receive(&bare).unwrap();
    assert!(!w.nodes[3].engine.closure_holds(&m) && w.nodes[3].engine.follows_log(&m));
    w.nodes[3].receive(&end).unwrap();
    w.nodes[3].engine.close_pass(pass).unwrap();
    assert!(w.writes(3, "t", "two").is_err(), "it seals to keys it cannot judge");
    w.made.extend(late);
    w.tell();
    let c = w.writes(3, "t", "two").unwrap();
    w.tell();
    assert!(!w.hears(1, &c) && w.hears(2, &c));
}

// spec/sync-judgement.md §2 Logs: through which actors, and for which things, a node may hand on a log.
#[test]
fn whom_a_log_is_named_for() {
    let mut w = World::new(4);
    w.make(&["M", "t", "u"]);
    for (on, to, role) in [("M", "#1", Write), ("M", "#2", Write), ("t", "M", Write), ("u", "M", Write), ("u", "#2", Write), ("t", "#3", Write), ("u", "#3", Write)] {
        w.grants(0, on, to, role);
    }
    let [m, t, u] = ["M", "t", "u"].map(|n| w.things[n]);
    let says = |w: &World, i: usize| w.nodes[i].engine.log_for(&m);
    assert_eq!(says(&w, 1), [t, u].into(), "it has both by M alone");
    assert_eq!(says(&w, 2), [t].into(), "u is granted to it apart from M");
    assert_eq!(says(&w, 3), [].into(), "a follower, told of it for nothing yet");
    w.nodes[3].engine.log_named(m, t).unwrap();
    assert_eq!(says(&w, 3), [t].into(), "for what a peer named it for, and no more");
}

/// Two admins of `t`, nodes 0 and 1, removed each other, neither knowing of the other's; nodes 2 and 3 write
/// it, 2 on the side of node 0 and 3 on that of node 1.
fn forked() -> World {
    let mut w = World::new(4);
    w.make(&["t"]);
    for (to, role) in [("#1", Admin), ("#2", Write), ("#3", Write)] {
        w.grants(0, "t", to, role);
    }
    let t = w.things["t"];
    for (by, who) in [(1, 0), (0, 1)] {
        let a = Actor::Thing(w.node(who));
        w.nodes[by].engine.lower(&t, &Lowering { actor: a, new: None, retain: None }).unwrap();
    }
    w.tell();
    for (i, with) in [(2, 0), (3, 1)] {
        w.sides(i, with);
    }
    w.tell();
    w
}

impl World {
    /// Node `i` takes the side of what node `with` wrote in every fork.
    fn sides(&mut self, i: usize, with: usize) {
        let with = self.node(with);
        assert!(!self.nodes[i].engine.forks(usize::MAX).0.is_empty(), "node {i} holds no fork");
        for _ in 0..4 {
            for d in self.nodes[i].engine.forks(usize::MAX).0 {
                if d.side.map(|s| s.trust) != Some(d.author == with) {
                    self.nodes[i].engine.choose(d.commit, d.op, d.holder, d.author == with).unwrap();
                }
            }
        }
    }
}

// §1 Counts: each side of a fork has its own current keys. Neither's remover opens what the other side writes,
// both sides come to rest, and one who switches reads the side it came to.
#[test]
fn each_side_of_a_fork_has_its_own_keys() {
    let mut w = forked();
    let (a, b) = (w.writes(2, "t", "by two").unwrap(), w.writes(3, "t", "by three").unwrap());
    w.tell();
    assert!(!w.hears(1, &a) && !w.hears(0, &b), "a party removed on a side opens what it writes");
    w.sides(3, 0);
    w.tell();
    assert_eq!(w.reads(3, "t"), w.reads(2, "t"));
    let c = w.writes(3, "t", "agreed").unwrap();
    w.tell();
    assert_eq!(w.reads(2, "t").as_deref(), Some("agreed"));
    assert!(!w.hears(1, &c));
}

// §1 Counts, at any height: the same of an actor the forked one reads, whose rotations wait for no write.
#[test]
fn each_side_of_a_fork_has_its_own_keys_above() {
    let mut w = World::new(5);
    w.make(&["M", "T"]);
    for (on, to, role) in [("M", "#1", Admin), ("M", "#2", Write), ("M", "#3", Write), ("M", "#4", Read), ("T", "M", Write)] {
        w.grants(0, on, to, role);
    }
    let m = w.things["M"];
    for (by, who) in [(1, 0), (0, 1)] {
        let a = Actor::Thing(w.node(who));
        w.nodes[by].engine.lower(&m, &Lowering { actor: a, new: None, retain: None }).unwrap();
    }
    w.tell();
    for (i, with) in [(2, 0), (3, 1), (4, 0)] {
        w.sides(i, with);
    }
    w.tell();
    let a = w.writes(2, "T", "by two").unwrap();
    w.writes(3, "T", "by three").unwrap();
    w.tell();
    assert!(!w.hears(1, &a), "removed from M on node 2's side");
    assert!(w.hears(4, &a));
    assert_eq!(w.reads(4, "T"), w.reads(2, "T"));
}

// spec/sync-judgement.md §1, §2 Inside a kept unit: a reader of `A` gets all it reads through `A` from `A`'s
// kept unit and the logs `A` reaches, as from a blind store, whose eyes open no content there.
#[test]
fn a_kept_unit_gives_its_readers_all_they_read() {
    let mut w = World::new(3);
    w.make(&["A", "B", "t"]);
    let [a, b, t] = ["A", "B", "t"].map(|n| w.things[n]);
    for (on, to, role) in [("t", "A", Read), ("t", "B", Write), ("B", "#2", Read)] {
        w.grants(0, on, to, role);
    }
    let mut m = Mutation::new();
    m.op(a, &ct::HOLDS, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Add(Value::Strong(t)) }).unwrap();
    w.nodes[0].engine.commit(m).unwrap();
    w.writes(0, "t", "one").unwrap();
    w.grants_with(0, "A", "#1", Read, History::All);
    w.note();
    let kept = Unit::kept(a);
    let logs = [w.node(0), w.node(1)].map(Unit::log);
    for _ in 0..4 {
        logs.iter().chain([&kept]).for_each(|u| w.serve(0, 1, u));
        let (_, sealed) = w.nodes[0].engine.unit_records(&kept).unwrap();
        assert!(sealed.iter().any(|r| r.tid() == b), "t names B, whom A reaches nowhere");
        let m = w.nodes[0].engine.seal_records(&kept, &sealed, false, &mut w.rng).unwrap().unwrap();
        w.nodes[1].engine.open_entry(&kept, &m.wrap, &m.bytes).unwrap();
        assert!(matches!(w.nodes[2].engine.open_entry(&kept, &m.wrap, &m.bytes).unwrap(), Opened::Shut), "no reader of A");
    }
    assert_eq!(w.reads(1, "t").as_deref(), Some("one"));
    for ((u, e), m) in &w.sealed {
        if *u == kept && !m.wrap.is_open() {
            assert!(matches!(w.nodes[2].engine.open_entry(u, &m.wrap, &m.bytes).unwrap(), Opened::Shut), "{e:?}");
        }
    }
}

// spec/sync-compaction.md §2 Relay-only commits: an ephemeral signal opens for the thing's readers, fires once,
// and is nobody else's.
#[test]
fn an_ephemeral_signal_is_its_readers() {
    let mut w = World::new(3);
    w.make(&["t"]);
    w.grants(0, "t", "#1", Read);
    let mut m = Mutation::new();
    m.set(w.things["t"], &ak("t:ping+~0"), &s("hello")).unwrap();
    w.nodes[0].engine.write(m).unwrap();
    let sent = w.nodes[0].engine.take_relays(&mut w.rng).unwrap();
    let [(_, under)] = sent.as_slice() else { panic!("{sent:?}") };
    let [(u, m)] = under.as_slice() else { panic!("{under:?}") };
    for new in [true, false] {
        assert!(matches!(w.nodes[1].engine.open_entry(u, &m.wrap, &m.bytes).unwrap(), Opened::Relayed(x) if x == new));
    }
    assert!(matches!(w.nodes[2].engine.open_entry(u, &m.wrap, &m.bytes).unwrap(), Opened::Shut));
    assert!(w.nodes[0].engine.take_relays(&mut w.rng).unwrap().is_empty());
}

/// What a hostile party writes of the keys of one thing.
#[derive(Default)]
struct Forged {
    keys: ct::Keys,
    secrets: ct::Secrets,
}

impl World {
    /// The newest current key of `on`, by what node 0 holds.
    fn current(&mut self, on: &str) -> KeyId {
        self.listen();
        let t = self.things[on];
        let mut best: Option<(u64, KeyId)> = None;
        let mut old = BTreeSet::new();
        for pack in &self.made {
            let b = CommitBlob::decode(&pack.bytes).unwrap();
            let Some(r) = b.header.role.as_ref().filter(|_| b.header.aspects[0].tid == t) else { continue };
            old.extend(r.supersedes.iter().copied());
            for p in b.parts.iter().filter(|p| b.header.aspects[p.ai].ak.as_str() == "keys.0") {
                let k = ct::KEYS.decode(&part(&b, p.ai).unwrap()).unwrap();
                best = best.into_iter().chain(k.records.iter().map(|(id, r)| (r.n, *id))).max();
            }
        }
        best.filter(|b| !old.contains(&b.1)).expect("a current key").1
    }

    /// Node `by` signs `f` on `on`, whatever the rules of a writer.
    fn forges(&mut self, by: usize, on: &str, f: Forged) -> CommitId {
        use osis_crdt::{Op, PathOp, PathSeg};
        use osis_schema::Codec;
        let t = self.things[on];
        let mut m = Mutation::new();
        let put = |field: u64, k: Value, v: Value| PathOp { path: vec![PathSeg::Field(field), PathSeg::Key(k)], op: Op::Put(v) };
        for (k, r) in &f.keys.records {
            m.op(t, &ct::KEYS, put(0, k.to_value(), r.to_value())).unwrap();
        }
        for (k, to) in &f.keys.sealed_to {
            m.op(t, &ct::KEYS, put(1, k.to_value(), to.to_value())).unwrap();
        }
        for (k, c) in &f.keys.carries {
            m.op(t, &ct::KEYS, put(2, k.to_value(), c.to_value())).unwrap();
        }
        for (k, b) in &f.secrets.boxes {
            m.op(t, &ct::SECRETS, put(0, k.to_value(), b.clone())).unwrap();
        }
        for (k, h) in &f.secrets.history {
            m.op(t, &ct::SECRETS, put(1, k.to_value(), h.to_value())).unwrap();
        }
        let c = self.nodes[by].engine.commit_hostile(m).unwrap().unwrap();
        self.nodes.iter().for_each(|p| p.clock.advance(1_000));
        c
    }

    /// Every secret one who was node `i` finds in the history entries it opens, checked or not.
    fn finds(&mut self, i: usize) -> Vec<osis_crypto::Secret32> {
        self.listen();
        let mut out = Vec::new();
        for pack in &self.made {
            let b = CommitBlob::decode(&pack.bytes).unwrap();
            let on = b.header.aspects[0].tid;
            let read = |ak: &str| b.parts.iter().find(|p| b.header.aspects[p.ai].ak.as_str() == ak).and_then(|p| part(&b, p.ai));
            let (Some(k), Some(x)) = (read("keys.0"), read("secrets.0")) else { continue };
            let (k, x) = (ct::KEYS.decode(&k).unwrap(), ct::SECRETS.decode(&x).unwrap());
            for (at, h) in &x.history {
                let Some(key) = self.ears[i].key(&on, at) else { continue };
                let n = k.carries.get(at).map_or(0, BTreeSet::len) + h.roles.len();
                out.extend(osis_crypto::open_history(&on, at, key.secret(), &h.nonce, n, &h.boxed).into_iter().flatten().map(|x| x.1));
            }
        }
        out
    }
}

// §7: a history entry holds keys of its own thing alone. A hostile writer of `t` names in one the key of an
// actor that reads `t`, which it sees in the boxes: the next rotation hands it nothing of that actor.
#[test]
fn a_history_naming_another_things_key() {
    let mut w = World::new(4);
    w.make(&["M", "t"]);
    for (on, to, role) in [("M", "#1", Read), ("t", "M", Read), ("t", "#2", Write), ("t", "#3", Read)] {
        w.grants(0, on, to, role);
    }
    let (of_m, at) = (w.current("M"), w.current("t"));
    let mut f = Forged::default();
    f.keys.carries.insert(at, [of_m].into());
    f.secrets.history.insert(at, ct::HistoryBox { nonce: [0; 16], roles: BTreeSet::new(), boxed: vec![0; 80] });
    w.forges(2, "t", f);
    w.tell();
    w.removes(0, "t", "#3");
    w.tell();
    let secret = w.ears[0].key(&w.things["M"], &of_m).expect("node 0 reads M").secret().clone();
    assert!(!w.ears[2].holds(&w.things["M"], &of_m));
    assert!(!w.finds(2).contains(&secret), "a writer of t is handed M's key");
}

/// A key record of `on` by one who made `key`, and its ID.
fn record(t: &Tid, key: &osis_crypto::ReadKey, n: u64) -> (KeyId, ct::KeyRecord) {
    let r = ct::KeyRecord { suite: 1, n, check: key.check(t), kem: ct::KemKey::X25519MlKem768(key.actor_key().as_bytes().to_vec()), floor: 0, base: None };
    (osis_keys::key_id(t, &r), r)
}

// §4, §8: a grant's floor is its writer's word. One above every key's leaves nothing due for ever.
#[test]
fn a_grant_with_a_floor_above_every_key() {
    let mut w = World::new(4);
    w.make(&["t"]);
    w.grants(0, "t", "#1", Admin);
    w.grants(0, "t", "#2", Write);
    let g = ct::Grant { floor: Some(1 << 40), ..grant(Read) };
    let (t, a) = (w.things["t"], w.actor("#3"));
    let pass = w.nodes[1].engine.open_pass();
    w.show(1, a.thing().unwrap());
    w.nodes[1].engine.grant(&t, a, &g).unwrap();
    w.nodes[1].engine.close_pass(pass).unwrap();
    w.tell();
    let before = w.made.len();
    w.writes(2, "t", "two").unwrap();
    w.tell();
    assert!(w.made.len() - before < 5, "{} commits", w.made.len() - before);
    assert_eq!(w.reads(0, "t").as_deref(), Some("two"));
}

// spec/wire.md §7, spec/crypto.md §1: nothing is sealed to an invalid key. A record of `M` with one is refused,
// or no thing above could rotate.
#[test]
fn an_actors_key_that_nothing_seals_to() {
    let mut w = World::new(2);
    w.make(&["M"]);
    w.grants(0, "M", "#1", Write);
    let m = w.things["M"];
    let (_, mut rec) = record(&m, &osis_crypto::ReadKey::new(osis_crypto::Secret32::from_bytes([5; 32])), 1);
    rec.kem = ct::KemKey::X25519MlKem768(vec![0xff; 1216]);
    let mut f = Forged::default();
    f.keys.records.insert(osis_keys::key_id(&m, &rec), rec);
    let c = w.forges(1, "M", f);
    let mut pack = w.nodes[1].engine.package(&c).unwrap().unwrap();
    pack.bytes = w.nodes[1].engine.take_forged(&c).unwrap_or(pack.bytes);
    assert!(w.nodes[0].receive(&pack).is_err());
}

// spec/keys.md §4: the same of a key actor's, which its grant holds: it is boxed nowhere, and the rest goes on.
#[test]
fn a_key_actor_that_nothing_seals_to() {
    let mut w = World::new(4);
    w.make(&["t"]);
    for (to, role) in [("#1", Admin), ("#2", Write), ("#3", Read)] {
        w.grants(0, "t", to, role);
    }
    let keys = osis_base::ActorKeys::new([7; 32], [0xff; osis_base::KEM_KEY_LEN]);
    let t = w.things["t"];
    let mut m = Mutation::new();
    let g = ct::Grant { keys: Some(keys.clone()), ..grant(Read) };
    use osis_schema::Codec;
    m.op(t, &ct::ROLES, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(Actor::Key(keys.id()).to_value())], op: osis_crdt::Op::Put(g.to_value()) }).unwrap();
    w.nodes[1].engine.commit_hostile(m).unwrap().unwrap();
    w.tell();
    w.removes(0, "t", "#3");
    w.tell();
    let c = w.writes(2, "t", "two").unwrap();
    w.tell();
    assert!(!w.hears(3, &c));
    assert_eq!(w.reads(0, "t").as_deref(), Some("two"));
}

// spec/permissions.md §2.1: a removal of an entry nobody ever made. One about to be removed signs it, so that
// nobody could tell what an end ended: the rotation of its removal is made all the same.
#[test]
fn a_removal_of_what_never_was() {
    for on in ["t", "M"] {
        let mut w = World::new(4);
        w.make(&["M", "t"]);
        for (on, to, role) in [("M", "#1", Admin), ("M", "#2", Read), ("t", "M", Read), ("t", "#1", Admin), ("t", "#3", Write)] {
            w.grants(0, on, to, role);
        }
        let (t, two) = (w.things[on], w.actor("#2"));
        let c = w.nodes[1].engine.remove_nowhere(&t, &two).unwrap().unwrap();
        w.tell();
        // its own copy keeps no part of it
        let bytes = w.nodes[1].engine.take_forged(&c).unwrap();
        w.made.iter_mut().find(|x| x.id == c).unwrap().bytes = bytes;
        for i in [0, 2, 3] {
            let p = w.made.iter().find(|x| x.id == c).unwrap().clone();
            w.nodes[i].receive(&p).unwrap();
            assert!(w.nodes[i].engine.unresolved(&c), "{on}: node {i}");
        }
        w.tell();
        w.removes(0, "t", "#1");
        w.removes(0, "M", "#1");
        w.tell();
        let c = w.writes(3, "t", "two").unwrap();
        w.tell();
        assert!(!w.hears(1, &c), "{on}");
        assert_eq!(w.reads(2, "t").as_deref(), Some("two"), "{on}");
    }
}

// §2 Freezing, §8: a grant without history on a thing still derived makes one key that counts at once.
#[test]
fn a_grant_without_history_on_a_derived_thing() {
    let mut w = World::new(3);
    w.make(&["t"]);
    let before = w.writes(0, "t", "one").unwrap();
    w.tell();
    let was = w.made.len();
    w.grants_with(0, "t", "#1", Read, History::None);
    w.tell();
    assert!(!w.hears(1, &before));
    assert_eq!(w.reads(1, "t").as_deref(), Some("one"));
    let roles = w.made[was..].iter().filter(|p| CommitBlob::decode(&p.bytes).unwrap().header.role.is_some()).count();
    assert_eq!(roles, 1, "one role commit");
}

impl World {
    /// Every node but `by` is given the header alone of a role commit `by` signs on `on`.
    fn withholds(&mut self, by: usize, on: &str) {
        let (t, a) = (self.things[on], self.actor("#2"));
        let c = self.nodes[by].engine.remove_nowhere(&t, &a).unwrap().unwrap();
        self.nodes.iter().for_each(|p| p.clock.advance(1_000));
        let mut pack = self.nodes[by].engine.package(&c).unwrap().unwrap();
        let mut b = CommitBlob::decode(&pack.bytes).unwrap();
        b.parts.clear();
        pack.bytes = b.encode();
        self.gone.insert(by);
        for i in (0..self.nodes.len()).filter(|i| *i != by).collect::<Vec<_>>() {
            self.nodes[i].receive(&pack).unwrap();
            assert!(self.nodes[i].engine.header(&c).is_some(), "node {i}");
        }
    }
}

// spec/commits.md §2, §4: a commit whose grant writes are kept back may say anything its path lets it. One whose
// path gives nothing says nothing: a party removed stops no writer by it.
#[test]
fn a_removed_party_keeps_back_what_it_signs() {
    let mut w = World::new(4);
    w.make(&["t"]);
    for (to, role) in [("#1", Admin), ("#2", Read), ("#3", Write)] {
        w.grants(0, "t", to, role);
    }
    w.removes(0, "t", "#1");
    w.tell();
    w.withholds(1, "t");
    w.removes(0, "t", "#2");
    w.tell();
    let c = w.writes(3, "t", "two").unwrap();
    w.tell();
    assert!(!w.hears(2, &c));
}
