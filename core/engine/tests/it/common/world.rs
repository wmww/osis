//! Nodes that give each other every unit they share, sealed as a sync carries it. `World` speaks of nodes by number and of
//! things and actors by name. `tell` gives everyone everything until nothing new is written: what a sync with everyone
//! comes to.

use super::ear::{Act, Ear};
use super::*;
use osis_base::{CommitId, Strong};
use osis_engine::flows::Lowering;
use osis_engine::sync::{Entry, Opened, Unit, role_in};
use osis_engine::{Error, Mutation};
use osis_schema::RawKey;
use std::collections::{BTreeMap, BTreeSet};

pub struct World {
    pub nodes: Vec<Peer>,
    /// The entries sealed, by unit and entry, each by whoever could first.
    sealed: BTreeMap<(Unit, Entry), osis_engine::sync::Made>,
    rng: osis_crypto::SeededRng,
    pub things: BTreeMap<&'static str, Tid>,
    /// The nodes that are gone, or away for now: they make and take nothing.
    pub away: BTreeSet<usize>,
    /// What each could open (`shut`).
    pub ear: Ear,
}

impl World {
    pub fn new(n: usize) -> World {
        let nodes: Vec<Peer> = (0..n as u64).map(|i| Peer::with(2_000 + i, T0, small_leaves()).unwrap()).collect();
        // for `found`, from the first thing told on
        nodes.iter().for_each(|p| p.backend.record_history());
        World { nodes, sealed: BTreeMap::new(), rng: osis_crypto::SeededRng::from_u64(7), things: BTreeMap::new(), away: BTreeSet::new(), ear: Ear::default() }
    }

    /// The thing or actor of this name, or `#i` for node i's root.
    pub fn is(&self, name: &str) -> Tid {
        match name.strip_prefix('#') {
            Some(i) => self.nodes[i.parse::<usize>().unwrap()].engine.tid(),
            None => self.things[name],
        }
    }

    pub fn tick(&self) {
        self.nodes.iter().for_each(|p| p.clock.advance(1_000));
    }

    /// Node `by` makes thing `name`, minted with `admin`, which nodes `held` hold beside it.
    pub fn make(&mut self, by: usize, name: &'static str, admin: &str, held: &[usize]) {
        let a = self.is(admin);
        let me = self.nodes[by].engine.tid();
        let mut m = Mutation::new();
        let t = self.nodes[by].engine.thing_record(a, None);
        let t = m.create(t);
        m.op(me, &ct::HOLDS, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Add(Value::Strong(t)) }).unwrap();
        self.nodes[by].engine.commit(m).unwrap();
        self.things.insert(name, t);
        self.did(by, Act::Thing(t, a));
        held.iter().filter(|i| **i != by).for_each(|i| self.nodes[*i].engine.hold(Strong(t)).unwrap());
        self.tick();
    }

    /// Node `by` gives thing `of` an actor, `name`.
    pub fn actor(&mut self, by: usize, name: &'static str, of: &str) {
        let a = self.is(of);
        let f = self.nodes[by].engine.make_actor(&a).unwrap().0;
        self.things.insert(name, f);
        self.did(by, Act::Actor(f, a));
        self.tick();
    }

    pub fn grants(&mut self, by: usize, on: &str, to: &str, role: Role) {
        let (t, a) = (self.is(on), self.is(to));
        // what is shown is kept while a pass is under way
        let pass = self.nodes[by].engine.open_pass();
        self.show(by, a);
        self.nodes[by].engine.grant(&t, a, &grant(role)).unwrap();
        self.nodes[by].engine.close_pass(pass).unwrap();
        self.did(by, Act::Role(t, a, Some(role)));
        self.tick();
    }

    /// Node `by` did `act`: the ear takes that, and what it wrote.
    pub fn did(&mut self, by: usize, act: Act) {
        self.ear.did(by, act);
        self.note(by);
    }

    /// The ear takes the commits node `i` has that nobody had before: those it made.
    fn note(&mut self, i: usize) {
        for c in self.nodes[i].engine.commit_ids().into_iter().filter(|c| !self.ear.has(c)).collect::<Vec<_>>() {
            let pack = self.nodes[i].engine.package(&c).unwrap().unwrap();
            self.ear.made(i, osis_commit::CommitBlob::decode(&pack.bytes).unwrap());
        }
    }

    /// Holds each node to what it may open of all that was ever made (`Ear::wrong`).
    pub fn shut(&self) {
        for (i, p) in self.nodes.iter().enumerate() {
            // (its own it wrote)
            let wrong: Vec<_> = self.ear.wrong(&p.engine.tid(), p.engine.identity().key()).into_iter().filter(|x| x.1 != i).collect();
            assert!(wrong.is_empty(), "node {i} opens what it has no role to read, each (commit, writer, thing): {wrong:?}");
        }
    }

    /// Node `to` is shown the key unit of `a` by whoever holds it.
    pub fn show(&mut self, to: usize, a: Tid) {
        for from in (0..self.nodes.len()).filter(|n| *n != to) {
            if !self.nodes[to].engine.grantable(&a) && self.nodes[from].engine.grantable(&a) {
                // a record nothing names yet is learned by who asked for it
                let record = self.nodes[from].engine.core.created(&a).unwrap().clone();
                self.nodes[to].engine.learn_records(vec![record]).unwrap();
                self.serve(from, to, &Unit::keys(a));
            }
        }
        assert!(self.nodes[to].engine.grantable(&a), "nobody shows {a:?}");
    }

    pub fn revokes(&mut self, by: usize, on: &str, who: &str) -> Result<(), Error> {
        let (t, a) = (self.is(on), self.is(who));
        let r = self.nodes[by].engine.lower(&t, &Lowering { actor: a, new: None, retain: None }).map(drop);
        if r.is_ok() {
            self.did(by, Act::Role(t, a, None));
        }
        self.tick();
        r
    }

    pub fn writes(&mut self, by: usize, on: &str, v: &str) -> Result<CommitId, Error> {
        let mut m = Mutation::new();
        m.set(self.is(on), &REG, &s(v)).unwrap();
        let r = self.nodes[by].engine.commit(m).map(Option::unwrap);
        self.note(by);
        self.tick();
        r
    }

    pub fn reads(&mut self, i: usize, on: &str) -> Option<String> {
        let t = self.is(on);
        match self.nodes[i].engine.get(&t, &REG.name()).unwrap() {
            Some(Value::Str(x)) => Some(x.to_string()),
            None => None,
            x => panic!("{x:?}"),
        }
    }

    pub fn role(&self, i: usize, on: &str) -> Option<Role> {
        self.nodes[i].engine.node_role(&self.is(on))
    }

    /// The units node `from` serves node `to`: each it holds that a role of `to`'s actors gives, and the key units both sync.
    fn shared(&self, from: usize, to: usize) -> Vec<Unit> {
        let (a, b) = (&self.nodes[from].engine, &self.nodes[to].engine);
        let all: BTreeSet<Tid> = self.things.values().copied().chain(self.nodes.iter().map(|p| p.engine.tid())).collect();
        // in one connection a side is one actor: here `to` tries each it has
        let sides: Vec<_> = b.names().iter().flat_map(|(peer, _)| a.names().into_iter().map(|(own, _)| a.common(&own, peer)).collect::<Vec<_>>()).collect();
        let mut out: Vec<Unit> = all.iter().filter(|t| a.syncs_keys(t) && b.syncs_keys(t)).map(|t| Unit::keys(*t)).collect();
        for t in all.iter().filter(|t| a.closure_holds(t)) {
            let served = a.served(t);
            match sides.iter().filter_map(|x| role_in(&x.1, &served)).max() {
                Some(Role::Sync) => out.push(Unit::kept(*t)),
                Some(_) if a.closure_reads(t) => out.push(Unit::thing(*t)),
                _ => {}
            }
        }
        out
    }

    /// Node `from` gives node `to` all it holds of `u`, oldest first. Whether any of it was new.
    pub fn serve(&mut self, from: usize, to: usize, u: &Unit) -> bool {
        let mut any = false;
        let (open, _) = self.nodes[from].engine.unit_records(u).unwrap();
        for r in open.iter().filter(|r| self.nodes[to].engine.core.created(&r.tid()).is_none()).collect::<Vec<_>>() {
            let Some(m) = self.nodes[from].engine.seal_record(u, r, true, false, &mut self.rng).unwrap() else { continue };
            self.nodes[to].engine.open_entry(u, &m.wrap, &m.bytes).unwrap();
            any = true;
        }
        let mut ids: Vec<_> = self.nodes[from].engine.commit_ids().into_iter().filter_map(|c| Some((self.nodes[from].engine.header(&c)?.ts, c))).collect();
        ids.sort();
        for (_, c) in ids {
            let whole = |w: &World| w.nodes[to].engine.header(&c).is_some() && w.nodes[to].engine.commit_parts_missing().get(&c).is_none_or(BTreeSet::is_empty);
            if whole(self) {
                continue;
            }
            for e in self.nodes[from].engine.unit_entries(u, &c).unwrap() {
                let k = (*u, e.clone());
                if !self.sealed.contains_key(&k) {
                    let Some(m) = self.nodes[from].engine.seal_entry(u, &e, &[], &mut self.rng).unwrap() else { continue };
                    self.ear.hears(m.id, &m.wrap, &m.bytes);
                    self.sealed.insert(k.clone(), m);
                }
                let m = &self.sealed[&k];
                let had = self.nodes[to].engine.header(&c).is_some();
                let r = self.nodes[to].engine.open_entry(u, &m.wrap, &m.bytes).unwrap();
                assert!(!matches!(r, Opened::Bad), "{u:?} {e:?}");
                any |= !had && self.nodes[to].engine.header(&c).is_some();
            }
        }
        any | self.pages(from, to)
    }

    /// Gives node `to` the pages and chunks it waits for that node `from` holds.
    fn pages(&mut self, from: usize, to: usize) -> bool {
        let wants = self.nodes[to].engine.blob_wants().unwrap();
        let ids: Vec<_> = wants.missing.into_iter().collect();
        let got: Vec<_> = ids.into_iter().filter_map(|b| Some((b, self.nodes[from].engine.blob(&b).unwrap()?))).collect();
        let any = !got.is_empty();
        self.nodes[to].engine.put_blobs(got).unwrap();
        any
    }

    /// Gives node `i` all that the others hold for it, in one complete pass.
    pub fn sync(&mut self, i: usize) {
        self.note(i);
        self.ear.heard(i, &(0..self.nodes.len()).filter(|j| *j != i && !self.away.contains(j)).collect());
        let pass = self.nodes[i].engine.open_pass();
        // what opens, and which units there are, turns on what came before
        loop {
            let mut any = false;
            for from in (0..self.nodes.len()).filter(|j| *j != i && !self.away.contains(j)).collect::<Vec<_>>() {
                for u in self.shared(from, i) {
                    any |= self.serve(from, i, &u);
                }
            }
            if !any {
                break;
            }
        }
        let all: Vec<Tid> = self.things.values().copied().chain(self.nodes.iter().map(|p| p.engine.tid())).collect();
        let e = &mut self.nodes[i].engine;
        for u in all.into_iter().flat_map(|t| [Unit::thing(t), Unit::kept(t), Unit::keys(t)]) {
            e.note_complete_pass(&u, pass).unwrap();
        }
        e.close_pass(pass).unwrap();
        e.passes_in_flight(&BTreeSet::new()).unwrap();
        e.role_duties().unwrap();
        let left = e.left_closure();
        e.released(&left).unwrap();
        self.note(i);
    }

    fn held(&self) -> BTreeSet<CommitId> {
        self.nodes.iter().flat_map(|p| p.engine.commit_ids()).collect()
    }

    /// Everyone gets everything until nothing new is written; how many rounds that took.
    pub fn tell(&mut self) -> usize {
        for round in 1.. {
            assert!(round < 20, "they never come to rest");
            let was = (self.held(), self.nodes.iter().map(|p| p.engine.commit_ids().len()).sum::<usize>());
            for i in (0..self.nodes.len()).filter(|i| !self.away.contains(i)).collect::<Vec<_>>() {
                self.sync(i);
            }
            self.tick();
            if was == (self.held(), self.nodes.iter().map(|p| p.engine.commit_ids().len()).sum()) {
                return round;
            }
        }
        unreachable!()
    }

    /// Which of `names` stand anywhere in what whoever has node `i`'s device recovers: every row, blob and blob's plaintext.
    pub fn found<'a>(&mut self, i: usize, names: &[(&'a str, Vec<u8>)]) -> BTreeSet<&'a str> {
        let all = plaintexts(&mut self.nodes[i]);
        names.iter().filter(|(_, b)| all.iter().any(|p| contains(p, b))).map(|x| x.0).collect()
    }
}
