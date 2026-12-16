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
mod leaving;
mod links;
mod peers;
mod retained;
mod sides;
mod stated;
mod withheld;

/// A commit's parts on the keys of a thing, and what each eavesdropper found of them.
type Heard = (Tid, ct::Keys, ct::Secrets, Vec<osis_keys::Found>);

struct World {
    nodes: Vec<Peer>,
    /// Every commit made, oldest first.
    made: Vec<Package>,
    /// The entries sealed, by unit and entry, each by whoever could first.
    sealed: BTreeMap<(Unit, Entry), osis_engine::sync::Made>,
    rng: osis_crypto::SeededRng,
    /// Per node, what one who was it ever opens.
    ears: Vec<Ring>,
    /// The key parts made, by commit, with what each of those found of them.
    heard: BTreeMap<CommitId, Option<Heard>>,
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
        let mut w = World { ears: ears.collect(), heard: BTreeMap::new(), nodes, made: Vec::new(), sealed: BTreeMap::new(), rng: osis_crypto::SeededRng::from_u64(7), things: BTreeMap::new(), gone: BTreeSet::new() };
        w.tell();
        w
    }

    /// A copy of it as it stands.
    fn copy(&mut self) -> World {
        let nodes = osis_base::copying::copying(|| self.nodes.iter_mut().map(|p| p.copy().unwrap()).collect());
        World { nodes, made: self.made.clone(), sealed: self.sealed.clone(), rng: osis_crypto::SeededRng::from_u64(7), ears: self.ears.clone(), heard: self.heard.clone(), things: self.things.clone(), gone: self.gone.clone() }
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

    /// Node 0 grants each (on what, to whom, which), and then tells.
    fn given(&mut self, all: &[(&str, &str, Role)]) {
        all.iter().for_each(|(on, to, role)| self.grants_with(0, on, to, *role, History::All));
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
                self.says_what_ended(from, i);
            }
        }
        let e = &mut self.nodes[i].engine;
        e.close_pass(pass).unwrap();
        e.passes_in_flight(&BTreeSet::new()).unwrap();
        let left = e.left_closure();
        e.released(&left).unwrap();
    }

    /// Node `from` tells node `to` of the writes that ended its roles on what it holds (spec/sync-opens.md §6).
    fn says_what_ended(&mut self, from: usize, to: usize) {
        let e = &self.nodes[to].engine;
        let signed = [(e.identity().actor().id(), [vec![self.node(to)]].into())].into();
        let p = osis_engine::sync::Proven { signed, keyed: e.actors_read() };
        for t in self.things.values().filter(|t| e.closure_holds(t)).copied().collect::<Vec<_>>() {
            for (on, c) in self.nodes[from].engine.roles_ended(&t, &p) {
                let shown = self.nodes[from].engine.shown(Some(&on), &[c].into()).unwrap();
                self.nodes[to].engine.take_shown(&shown).unwrap();
            }
        }
    }

    /// Node `i` is gone for good once everyone has what was noted of its commits.
    fn leaves(&mut self, i: usize) {
        (0..self.nodes.len()).filter(|n| *n != i).for_each(|n| self.sync(n));
        self.gone.insert(i);
    }

    /// The units node `from` serves node `to`: each it holds that `to`'s role or its want gives it, and the
    /// logs `to` follows.
    fn shared(&mut self, from: usize, to: usize) -> Vec<Unit> {
        // itself, and each link's key actor it holds
        let e = &self.nodes[to].engine;
        let me: Vec<Actor> = [Actor::Thing(self.node(to))].into_iter().chain(e.core.link_actors.keys().map(|l| Actor::Key(*l))).collect();
        let gives = |a: &osis_engine::Engine, t: &Tid, role| me.iter().any(|m| a.some_reading_gives(t, m, role));
        let mut things: Vec<Tid> = self.things.values().copied().collect();
        things.extend((0..self.nodes.len()).map(|n| self.node(n)));
        let mut out = Vec::new();
        for t in things {
            let (a, b) = (&self.nodes[from].engine, &self.nodes[to].engine);
            if a.closure_reads(&t) && gives(a, &t, Read) {
                out.push(Unit::thing(t));
            } else if a.closure_reads(&t) && gives(a, &t, Sync) {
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
        let mut missing = self.nodes[to].engine.commit_parts_missing();
        for c in self.made.iter().map(|x| x.id).collect::<Vec<_>>() {
            if self.nodes[to].engine.header(&c).is_some() && missing.get(&c).is_none_or(BTreeSet::is_empty) {
                continue;
            }
            for e in self.nodes[from].engine.unit_entries(u, &c).unwrap() {
                let k = (*u, e.clone());
                if !self.sealed.contains_key(&k) {
                    let Some(m) = self.nodes[from].engine.seal_entry(u, &e, &[], &mut self.rng).unwrap() else { continue };
                    self.sealed.insert(k.clone(), m);
                }
                let m = &self.sealed[&k];
                let e2 = &mut self.nodes[to].engine;
                if e2.header(&c).is_some() && !missing.get(&c).is_some_and(|x| x.iter().any(|ai| e.parts.contains(ai))) {
                    continue;
                }
                assert!(!matches!(e2.open_entry(u, &m.wrap, &m.bytes).unwrap(), Opened::Bad), "{u:?} {e:?}");
                missing = e2.commit_parts_missing();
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

    /// The eavesdroppers open what they can: of every key part ever made, each once.
    fn listen(&mut self) {
        for pack in self.made.iter().filter(|p| !self.heard.contains_key(&p.id)).collect::<Vec<_>>() {
            let b = CommitBlob::decode(&pack.bytes).unwrap();
            let read = |ak: &str| b.parts.iter().find(|p| b.header.aspects[p.ai].ak.as_str() == ak).and_then(|p| part(&b, p.ai));
            let parts = read("keys.0").zip(read("secrets.0")).map(|(k, x)| {
                let t = b.header.aspects[0].tid;
                (t, ct::KEYS.decode(&k).unwrap(), ct::SECRETS.decode(&x).unwrap(), vec![osis_keys::Found::default(); self.ears.len()])
            });
            self.heard.insert(pack.id, parts);
        }
        let rests: BTreeMap<KeyId, [u8; 32]> = self.heard.values().flatten().flat_map(|(t, k, ..)| k.records.iter().map(|(id, r)| (*id, osis_keys::rest(t, r)))).collect();
        for (i, r) in self.ears.iter_mut().enumerate() {
            while self.heard.values_mut().flatten().any(|(t, k, x, f)| r.open(t, k, x, |id| rests.get(id).copied(), &mut f[i])) {}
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
    w.given(&[("t", "G1", Read), ("G1", "G2", Read), ("G2", "G3", Read), ("G3", "#1", Read), ("G3", "#2", Read), ("t", "#3", Write)]);
    w.given(&["G1", "G2", "G3", "t"].map(|on| (on, "#4", Admin)));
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
    let mut all = deep();
    all.removes(0, "G3", "#1");
    let made = all.note();
    let whole = all.made.len() - made;
    assert!(made > 2, "a removal three actors deep is one commit an actor at least");
    for stop in 1..=made {
        let mut w = all.copy();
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
    w.given(&[("X", "Y", Read), ("Y", "X", Read), ("X", "#1", Read), ("Y", "#2", Read), ("X", "#3", Admin), ("Y", "#3", Admin), ("t", "X", Read), ("t", "#3", Write)]);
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
    w.given(&[("X", "Y", Read), ("X", "#1", Read), ("X", "#3", Write), ("Y", "X", Write), ("Y", "#2", Read)]);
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

// spec/history.md §11: what a destroyed thing's roles and keys were stays with who held it, so one whose destruction
// falls is read and written on by what each node has, though nobody brings any of it again.
#[test]
fn a_destruction_that_falls_leaves_the_keys() {
    let mut w = World::new(4);
    w.make(&["t"]);
    w.given(&[("t", "#1", Admin), ("t", "#2", Write), ("t", "#3", Read)]);
    w.removes(0, "t", "#3");
    w.tell();
    let t = w.things["t"];
    let mut m = Mutation::new();
    m.purge(osis_commit::PurgeItem::Aspect { tid: t, ak: ct::CREATED.name() });
    let gone = w.nodes[1].engine.commit(m).unwrap().unwrap();
    let gone = w.nodes[1].engine.package(&gone).unwrap().unwrap();
    w.removes(0, "t", "#1");
    w.note();
    let removal: Vec<_> = w.made.iter().filter(|x| CommitBlob::decode(&x.bytes).unwrap().header.author == w.node(0)).cloned().collect();
    let held = |p: &mut Peer| {
        let roles: Vec<_> = p.engine.commit_ids().into_iter().filter(|c| p.engine.header(c).is_some_and(|h| h.kind == osis_commit::Kind::Role && h.aspects[0].tid == t)).collect();
        let parts = |c| { let b = CommitBlob::decode(&p.engine.package(c).unwrap().unwrap().bytes).unwrap(); b.parts.iter().map(|x| b.header.aspects[x.ai].ak.as_str().to_string()).filter(|a| ["roles.0", "keys.0"].contains(&a.as_str())).collect::<Vec<_>>() };
        roles.iter().map(parts).collect::<Vec<_>>()
    };
    let p = &mut w.nodes[2];
    let before = held(p);
    assert!(before.iter().flatten().any(|a| a == "keys.0"));
    p.receive(&gone).unwrap();
    assert!(p.engine.destroyed(&t));
    // its roster and keys are held still, its boxes not
    assert_eq!(held(p), before);
    removal.last().into_iter().for_each(|x| _ = p.receive(x).unwrap());
    assert!(!p.engine.destroyed(&t));
    let r = w.writes(2, "t", "on");
    assert!(r.is_ok(), "{r:?}");
}

// §7 Carried: a key made after a removal goes in no history at one made beside it, unheard, and boxed to the one removed.
#[test]
fn a_rotation_made_beside_a_removal() {
    for through in [false, true] {
        let mut w = World::new(5);
        w.make(&["G", "t"]);
        w.given(&[("G", "#1", Read), ("t", "G", Read), ("t", "#2", Write), ("t", "#3", Write), ("t", "#4", Read)]);
        let t = w.things["t"];
        let all = ["#2", "#3", "#4", "#0", "G"].map(|a| w.actor(a));
        w.removes(0, if through { "G" } else { "t" }, if through { "#1" } else { "G" });
        w.nodes[0].engine.passes_in_flight(&BTreeSet::new()).unwrap();
        w.nodes[3].engine.rotate_boxing_only(&t, &all).unwrap();
        let secret = w.writes(0, "t", "a secret").unwrap();
        // sealed before its writer hears of the other key
        w.note();
        w.sync(4);
        w.tell();
        assert!(!w.hears(1, &secret), "through G {through}");
        for i in [0, 2, 3, 4] {
            assert_eq!(w.reads(i, "t").as_deref(), Some("a secret"), "node {i}");
        }
        // nor once more keys came of it
        for (by, v) in [(2, "by two"), (3, "by three")] {
            let c = w.writes(by, "t", v).unwrap();
            w.tell();
            assert!(!w.hears(1, &c) && !w.hears(1, &secret));
            assert_eq!(w.reads(4, "t").as_deref(), Some(v));
        }
    }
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
fn role_commits_arriving_in_the_order_made() {
    arriving(1, 0);
}

#[test]
fn role_commits_arriving_last_first() {
    arriving(-1, -1);
}

#[test]
fn role_commits_arriving_by_strides() {
    arriving(5, 2);
}

/// Every `step`th from the `from`th on, round and round.
fn arriving(step: isize, from: isize) {
    let mut w = deep();
    w.removes(0, "G3", "#1");
    w.removes(4, "t", "G1");
    w.grants_with(4, "t", "G2", Read, History::All);
    let new = w.note();
    let late = w.made.split_off(w.made.len() - new);
    let mut left: Vec<usize> = (0..new).collect();
    let mut at = from;
    while !left.is_empty() {
        let i = left.remove(at.rem_euclid(left.len() as isize) as usize);
        at += if step > 0 { step - 1 } else { step };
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
    let two = || Some("two".to_string());
    assert_eq!(shown, [two(), None, two(), two(), two()]);
}

// spec/sync-judgement.md §2 Logs: through which actors, and for which things, a node may hand on a log.
#[test]
fn whom_a_log_is_named_for() {
    let mut w = World::new(4);
    w.make(&["M", "t", "u"]);
    w.given(&[("M", "#1", Write), ("M", "#2", Write), ("t", "M", Write), ("u", "M", Write), ("u", "#2", Write), ("t", "#3", Write), ("u", "#3", Write)]);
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
    w.given(&[("t", "#1", Admin), ("t", "#2", Write), ("t", "#3", Write)]);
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
    w.given(&[("M", "#1", Admin), ("M", "#2", Write), ("M", "#3", Write), ("M", "#4", Read), ("T", "M", Write)]);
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
    w.given(&[("t", "A", Read), ("t", "B", Write), ("B", "#2", Read)]);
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
    // past its time it is nobody's
    let mut late = w.nodes[1].copy().unwrap();
    late.clock.advance(2 * osis_base::format::MAX_DRIFT_MS);
    assert!(!matches!(late.engine.open_entry(u, &m.wrap, &m.bytes), Ok(Opened::Relayed(true))));
    for new in [true, false] {
        assert!(matches!(w.nodes[1].engine.open_entry(u, &m.wrap, &m.bytes).unwrap(), Opened::Relayed(x) if x == new));
    }
    assert!(matches!(w.nodes[2].engine.open_entry(u, &m.wrap, &m.bytes).unwrap(), Opened::Shut));
    assert!(w.nodes[0].engine.take_relays(&mut w.rng).unwrap().is_empty());
}

// spec/sync-judgement.md §1, spec/wire.md §5: parts that end apart go in entries of their own, each blob saying in the
// clear when it ends: a store that reads nothing lets go of each in time, and no blob holds what another's end takes.
#[test]
fn an_entry_for_each_end() {
    let mut w = World::new(3);
    w.make(&["t"]);
    w.given(&[("t", "#1", Read), ("t", "#2", Sync)]);
    let t = w.things["t"];
    let now = w.nodes[0].engine.wall().0;
    let mut m = Mutation::new();
    for (a, ends) in [("x:one.0", Some(1)), ("x:two.0", Some(2)), ("x:too.0", Some(2)), ("x:good.0", None)] {
        m.set(t, &ak(a), &s(a)).unwrap();
        if let Some(h) = ends {
            m.expires(t, &ak(a), osis_base::Time(now + h * 3_600_000)).unwrap();
        }
    }
    let c = w.nodes[0].engine.commit(m).unwrap().unwrap();
    for u in [Unit::thing(t), Unit::kept(t)] {
        let entries = w.nodes[0].engine.unit_entries(&u, &c).unwrap();
        assert_eq!(entries.len(), 3, "{entries:?}");
        for e in entries {
            let m = w.nodes[0].engine.seal_entry(&u, &e, &[], &mut w.rng).unwrap().unwrap();
            assert_eq!(osis_blob::clear_prefix(&m.bytes).unwrap().unwrap().expiry(), e.ends);
            let mut reader = w.nodes[1].copy().unwrap();
            assert!(!matches!(reader.engine.open_entry(&u, &m.wrap, &m.bytes).unwrap(), Opened::Bad | Opened::Shut));
            let has: BTreeSet<&str> = ["x:one.0", "x:two.0", "x:too.0", "x:good.0"].into_iter().filter(|a| reader.engine.get(&t, &ak(a)).unwrap().is_some()).collect();
            let want: BTreeSet<&str> = match e.ends.map(|x| (x.0 - now) / 3_600_000) { Some(1) => ["x:one.0"].into(), Some(_) => ["x:too.0", "x:two.0"].into(), None => ["x:good.0"].into() };
            assert_eq!(has, want, "{u:?}");
        }
    }
    w.nodes[0].clock.advance(90 * 60_000);
    w.nodes[0].tick().unwrap();
    let left = w.nodes[0].engine.unit_entries(&Unit::thing(t), &c).unwrap();
    assert!(left.iter().all(|e| e.ends != Some(osis_base::Time(now + 3_600_000))), "{left:?}");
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
    w.given(&[("M", "#1", Read), ("t", "M", Read), ("t", "#2", Write), ("t", "#3", Read)]);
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
    w.given(&[("t", "#1", Admin), ("t", "#2", Write), ("t", "#3", Read)]);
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
