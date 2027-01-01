//! Nodes that give each other every unit they share, sealed as a sync carries it. `World` speaks of nodes by number and of
//! things and actors by name: `#i` is node i's root where a thing is meant (`is`), and its actor where an actor is (`who`). `tell` gives everyone everything until nothing new is written: what a sync with everyone
//! comes to.

use super::ear::{Act, Ear};
use super::*;
use osis_base::{ActorId, CommitId, Strong, SuccessionId};
use osis_blob::ShareLink;
use osis_commit::{Record, RecordId, SignedSuccession};
use osis_crypto::ActingSecret;
use osis_engine::flows::Lowering;
use osis_engine::flows::grants::History;
use osis_engine::sync::{Entry, Opened, Unit, role_in};
use osis_engine::{Error, Mutation};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub struct World {
    pub nodes: Vec<Peer>,
    /// The entries sealed, by unit and entry, each by whoever could first.
    sealed: BTreeMap<(Unit, Entry), osis_engine::sync::Made>,
    rng: osis_crypto::SeededRng,
    pub things: BTreeMap<&'static str, Tid>,
    pub actors: BTreeMap<&'static str, ActorId>,
    /// The nodes that are gone, or away for now: they make and take nothing.
    pub away: BTreeSet<usize>,
    /// What each could open (`shut`).
    pub ear: Ear,
    /// The links each node ever held.
    links: BTreeMap<usize, Vec<ShareLink>>,
    /// How often all came to rest.
    rests: usize,
}

impl World {
    pub fn new(n: usize) -> World {
        let nodes: Vec<Peer> = (0..n as u64).map(|i| Peer::with(2_000 + i, T0, small_leaves()).unwrap()).collect();
        // for `found`, from the first thing told on
        nodes.iter().for_each(|p| p.backend.record_history());
        World { nodes, sealed: BTreeMap::new(), rng: osis_crypto::SeededRng::from_u64(7), things: BTreeMap::new(), actors: BTreeMap::new(), away: BTreeSet::new(), ear: Ear::default(), links: BTreeMap::new(), rests: 0 }
    }

    /// A copy of it as it stands.
    pub fn copy(&mut self) -> World {
        let nodes = osis_base::copying::copying(|| self.nodes.iter_mut().map(|p| p.copy().unwrap()).collect());
        World { nodes, sealed: self.sealed.clone(), rng: osis_crypto::SeededRng::from_u64(7), things: self.things.clone(), actors: self.actors.clone(), away: self.away.clone(), ear: self.ear.clone(), links: self.links.clone(), rests: self.rests }
    }

    /// The thing of this name, or `#i` for node i's root.
    pub fn is(&self, name: &str) -> Tid {
        match name.strip_prefix('#') {
            Some(i) => self.nodes[i.parse::<usize>().unwrap()].engine.root(),
            None => self.things[name],
        }
    }

    /// The actor of this name, or `#i` for node i's own.
    pub fn who(&self, name: &str) -> ActorId {
        match name.strip_prefix('#') {
            Some(i) => self.nodes[i.parse::<usize>().unwrap()].engine.node_actor(),
            None if name == "public" => ActorId::PUBLIC,
            None => self.actors[name],
        }
    }

    /// Every actor there is.
    pub fn everybody(&self) -> Vec<ActorId> {
        self.actors.values().copied().chain(self.nodes.iter().map(|p| p.engine.node_actor())).collect()
    }

    pub fn tick(&self) {
        self.nodes.iter().for_each(|p| p.clock.advance(1_000));
    }

    /// Node `by` makes thing `name`, minted with `admin`, which nodes `held` hold beside it.
    pub fn make(&mut self, by: usize, name: &'static str, admin: &str, held: &[usize]) {
        let a = self.who(admin);
        let me = self.nodes[by].engine.root();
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
        self.actors.insert(name, f);
        self.did(by, Act::Actor(f, a));
        self.tick();
    }

    pub fn grants(&mut self, by: usize, on: &str, to: &str, role: Role) {
        self.grants_with(by, on, to, &grant(role), History::All);
    }

    /// Node `by` grants without history.
    pub fn grants_anew(&mut self, by: usize, on: &str, to: &str, role: Role) {
        self.grants_with(by, on, to, &grant(role), History::None);
    }

    pub fn grants_with(&mut self, by: usize, on: &str, to: &str, g: &ct::Grant, history: History) {
        let (t, a) = (self.is(on), self.who(to));
        // what is shown is kept while a pass is under way
        let pass = self.nodes[by].engine.open_pass();
        self.show(by, a);
        self.nodes[by].engine.grant_with(&t, a, g, history).unwrap();
        self.nodes[by].engine.close_pass(pass).unwrap();
        self.did(by, if history == History::All { Act::Role(t, a, Some(g.role)) } else { Act::Anew(t, a, g.role) });
        self.tick();
    }

    /// Node 0 grants each (on what, to whom, which), and then tells.
    pub fn given(&mut self, all: &[(&str, &str, Role)]) {
        self.given_by(0, all);
    }

    pub fn given_by(&mut self, by: usize, all: &[(&str, &str, Role)]) {
        all.iter().for_each(|(on, to, role)| self.grants(by, on, to, *role));
        self.tell();
    }

    /// Node `by` did `act`: the ear takes that, and what it wrote.
    pub fn did(&mut self, by: usize, act: Act) -> usize {
        let n = self.ear.did(by, act);
        for c in self.note(by) {
            self.ear.said(c);
        }
        n
    }

    /// Node `i` has the seed of `link` from now on.
    pub fn has_link(&mut self, i: usize, link: &ShareLink) {
        self.links.entry(i).or_default().push(link.clone());
    }

    /// Whom node `i` proves, or ever could, and the keys that takes.
    fn proves(&self, i: usize) -> (BTreeSet<ActorId>, Vec<ActingSecret>) {
        let e = &self.nodes[i].engine;
        let links = self.links.get(&i).into_iter().flatten().map(|l| ShareLink::actor(&l.seed));
        std::iter::once((e.node_actor(), e.identity().key().clone())).chain(links.map(|(k, r)| (r.id(), k))).unzip()
    }

    /// Whether node `i` could open content commit `c`, by all that was ever made.
    pub fn opens(&self, i: usize, c: &CommitId) -> bool {
        self.ear.opens(&self.proves(i).1, c)
    }

    /// What `does` has node `by` write, told nobody.
    pub fn made_by(&mut self, by: usize, does: impl FnOnce(&mut World)) -> Vec<Package> {
        let had: BTreeSet<CommitId> = self.nodes[by].engine.commit_ids().into_iter().collect();
        does(self);
        self.note(by);
        let e = &mut self.nodes[by].engine;
        let mut new: Vec<_> = e.commit_ids().into_iter().filter(|c| !had.contains(c)).map(|c| (e.header(&c).unwrap().ts, c)).collect();
        new.sort();
        new.iter().map(|(_, c)| e.package(c).unwrap().unwrap()).collect()
    }

    /// Node `i` is handed `all`, one by one.
    pub fn hears(&mut self, i: usize, all: &[Package]) {
        for x in all {
            assert!(self.hears_some(i, std::slice::from_ref(x)));
        }
    }

    /// The same, some of which it may refuse; whether it took all.
    pub fn hears_some(&mut self, i: usize, all: &[Package]) -> bool {
        self.ear.told(i, &all.iter().map(|p| p.id).collect());
        let took = all.iter().filter(|x| self.nodes[i].receive(x).is_ok()).count();
        self.note(i);
        took == all.len()
    }

    /// The ear takes the commits node `i` has that nobody had before: those it made.
    fn note(&mut self, i: usize) -> Vec<CommitId> {
        let new: Vec<_> = self.nodes[i].engine.commit_ids().into_iter().filter(|c| !self.ear.has(c)).collect();
        for c in &new {
            let pack = self.nodes[i].engine.package(c).unwrap().unwrap();
            self.ear.made(i, osis_commit::CommitBlob::decode(&pack.bytes).unwrap());
            self.ear.pages.0.extend(pack.blobs);
        }
        for r in self.nodes[i].engine.actor_records().into_iter().filter(|r| !self.ear.knows_record(r)).collect::<Vec<_>>() {
            self.ear.shown(self.nodes[i].engine.record(&r).unwrap().unwrap());
        }
        new
    }

    /// Holds each node to what it may open of all that was ever made (`Ear::wrong`).
    pub fn shut(&self) {
        for i in 0..self.nodes.len() {
            let (who, keys) = self.proves(i);
            // (its own it wrote)
            let wrong: Vec<_> = self.ear.wrong(&who, &keys).into_iter().filter(|x| x.1 != i).collect();
            let name = |t: &Tid| self.things.iter().find(|x| x.1 == t).map(|x| *x.0);
            let wrong: Vec<_> = wrong.iter().map(|(c, by, t)| (c, by, name(t))).collect();
            assert!(wrong.is_empty(), "node {i} opens what it has no role to read, each (commit, writer, thing): {wrong:?}");
        }
    }

    /// Node `to` is shown the key unit of `a` by whoever holds it.
    pub fn show(&mut self, to: usize, a: ActorId) {
        for from in (0..self.nodes.len()).filter(|n| *n != to) {
            if !self.nodes[to].engine.grantable(&a) && self.nodes[from].engine.grantable(&a) {
                // a record nothing names yet is learned by who asked for it
                let record = self.nodes[from].engine.core.actor(&a).unwrap().clone();
                self.nodes[to].engine.learn_records(vec![Record::Actor(record)]).unwrap();
                self.serve(from, to, &Unit::Keys(a));
            }
        }
        assert!(self.nodes[to].engine.grantable(&a), "nobody shows {a:?}");
    }

    pub fn revokes(&mut self, by: usize, on: &str, who: &str) -> Result<(), Error> {
        self.revokes_saying(by, on, who, None)
    }

    /// The same, saying whether a copy may stay.
    pub fn revokes_saying(&mut self, by: usize, on: &str, who: &str, retain: Option<bool>) -> Result<(), Error> {
        let (t, a) = (self.is(on), self.who(who));
        let r = self.nodes[by].engine.lower(&t, &Lowering { actor: a, new: None, retain }).map(drop);
        if r.is_ok() {
            self.did(by, Act::Role(t, a, None));
        }
        self.tick();
        r
    }

    pub fn lowers(&mut self, by: usize, on: &str, who: &str, role: Role) -> Result<(), Error> {
        let (t, a) = (self.is(on), self.who(who));
        self.nodes[by].engine.lower(&t, &Lowering { actor: a, new: Some(grant(role)), retain: None })?;
        self.did(by, Act::Role(t, a, Some(role)));
        self.tick();
        Ok(())
    }

    /// Two nodes, neither hearing the other, each revoke an actor on `on`: a fork, on which each is on its own side. What each wrote.
    pub fn crosses(&mut self, on: &str, [(a, ends_b), (b, ends_a)]: [(usize, &str); 2]) -> [Vec<Package>; 2] {
        let t = self.is(on);
        let made = [(a, ends_b, b), (b, ends_a, a)].map(|(by, who, other)| self.made_by(by, |w| {
            let who = w.who(who);
            w.nodes[by].engine.lower(&t, &Lowering { actor: who, new: None, retain: None }).unwrap();
            let n = w.did(by, Act::Role(t, who, None));
            w.ear.falls.entry(other).or_default().insert(n);
        }));
        self.tick();
        made
    }

    /// How many parties of forks node `i` told its user of.
    pub fn told_forks(&self, i: usize) -> u64 {
        let fork = |k: &ct::NotificationKind| matches!(k, ct::NotificationKind::Fork(_) | ct::NotificationKind::KeyFork(_));
        self.nodes[i].engine.noted().iter().filter(|(n, _)| fork(&n.kind)).map(|x| x.1).sum()
    }

    /// The last act falls, for whoever wrote it was revoked before.
    pub fn falls_for_all(&mut self) {
        let last = self.ear.acts() - 1;
        (0..self.nodes.len()).for_each(|i| _ = self.ear.falls.entry(i).or_default().insert(last));
    }

    /// Node `i` takes the side of node `with` in every fork it holds.
    pub fn sides(&mut self, i: usize, with: usize) {
        let falls = self.ear.falls.get(&with).cloned().unwrap_or_default();
        self.ear.falls.insert(i, falls);
        assert!(!self.nodes[i].engine.forks_held().is_empty(), "node {i} holds no fork");
        let stands: BTreeSet<_> = self.nodes[with].engine.forks_held().into_iter().flatten().filter(|t| t.stands).map(|t| (t.commit, t.actor)).collect();
        for t in self.nodes[i].engine.forks_held().into_iter().flatten().filter(|t| !t.stands && stands.contains(&(t.commit, t.actor))) {
            self.nodes[i].engine.choose(t.commit, t.actor).unwrap();
        }
        self.tick();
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

    /// The sides on which node `from` meets node `to`: in one connection a side is one actor, here `to` tries each it has.
    fn meets(&self, from: usize, to: usize) -> Vec<std::sync::Arc<(osis_engine::sync::Roles, osis_engine::sync::Roles)>> {
        let (a, b) = (&self.nodes[from].engine, &self.nodes[to].engine);
        b.names().iter().flat_map(|(peer, _)| a.names().into_iter().map(|(own, _)| a.common(&own, peer)).collect::<Vec<_>>()).collect()
    }

    /// Node `from` tells node `to` of the writes that ended its roles on what it holds (spec/sync-opens.md §6).
    fn says_what_ended(&mut self, from: usize, to: usize) {
        for t in self.things.values().filter(|t| self.nodes[to].engine.closure_holds(t)).copied().collect::<Vec<_>>() {
            let ended: BTreeSet<CommitId> = self.meets(from, to).iter().flat_map(|x| self.nodes[from].engine.roles_ended(&t, &x.1)).collect();
            if !ended.is_empty() {
                let shown = self.nodes[from].engine.shown(&ended).unwrap();
                self.nodes[to].engine.take_shown(&shown).unwrap();
            }
        }
    }

    /// Every thing there is, the node roots too.
    fn places(&self) -> BTreeSet<Tid> {
        self.things.values().copied().chain(self.nodes.iter().map(|p| p.engine.root())).collect()
    }

    /// The units node `from` serves node `to`: each it holds that a role of `to`'s actors gives, and the key units both sync.
    fn shared(&self, from: usize, to: usize) -> Vec<Unit> {
        let (a, b) = (&self.nodes[from].engine, &self.nodes[to].engine);
        let all = self.places();
        let sides = self.meets(from, to);
        let mut out: Vec<Unit> = self.everybody().into_iter().filter(|f| a.syncs_keys(f) && b.syncs_keys(f)).map(Unit::Keys).collect();
        for t in all.iter().filter(|t| a.closure_holds(t)) {
            let served = a.served(t);
            match sides.iter().filter_map(|x| role_in(&x.1, &served)).max() {
                Some(Role::Sync) => out.push(Unit::Kept(*t)),
                Some(_) if a.closure_reads(t) => out.push(Unit::Thing(*t)),
                _ => {}
            }
        }
        out
    }

    /// A store has entry `e` of `u` as `m`: whoever comes to serve it hands that on.
    pub fn stores(&mut self, u: &Unit, e: Entry, m: osis_engine::sync::Made) {
        self.sealed.insert((*u, e), m);
    }

    /// Node `from` gives node `to` all it holds of `u`, oldest first. Whether any of it was new.
    pub fn serve(&mut self, from: usize, to: usize, u: &Unit) -> bool {
        let mut any = false;
        let has = |w: &mut World, i: usize| { let (a, b) = w.nodes[i].engine.unit_records(u).unwrap(); a.into_iter().map(|r| (r, true)).chain(b.into_iter().map(|r| (r, false))).collect::<BTreeSet<(RecordId, bool)>>() };
        for (r, open) in &has(self, from) - &has(self, to) {
            let Some(m) = self.nodes[from].engine.seal_record(u, &r, open, false, &mut self.rng).unwrap() else { continue };
            let got = self.nodes[to].engine.open_entry(u, &m.wrap, &m.bytes).unwrap();
            assert!(!matches!(got, Opened::Bad), "{u:?} {r:?}");
            any |= has(self, to).contains(&(r, open));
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
                self.says_what_ended(from, i);
            }
            if !any {
                break;
            }
        }
        let units: Vec<Unit> = self.places().into_iter().flat_map(|t| [Unit::Thing(t), Unit::Kept(t)]).chain(self.everybody().into_iter().map(Unit::Keys)).collect();
        let e = &mut self.nodes[i].engine;
        for u in units {
            e.note_complete_pass(&u, pass).unwrap();
        }
        e.close_pass(pass).unwrap();
        e.passes_in_flight(&BTreeSet::new()).unwrap();
        e.role_duties().unwrap();
        let left = e.left_closure();
        e.released(&left).unwrap();
        self.note(i);
    }

    /// What there is anywhere, and how much of it all hold together: commits, successions and what these tell.
    fn held(&self) -> (BTreeSet<CommitId>, BTreeSet<RecordId>, usize) {
        let commits: Vec<CommitId> = self.nodes.iter().flat_map(|p| p.engine.commit_ids()).collect();
        let records: Vec<RecordId> = self.nodes.iter().flat_map(|p| p.engine.actor_records()).collect();
        let n = commits.len() + records.len();
        (commits.into_iter().collect(), records.into_iter().collect(), n)
    }

    /// What node `i` holds of `f`'s key unit.
    pub fn records(&mut self, i: usize, f: &str) -> Vec<Record> {
        let f = self.who(f);
        self.nodes[i].engine.key_unit_shown(&f).unwrap().records
    }

    /// The successions of `f` that node `i` holds, oldest first.
    pub fn successions(&mut self, i: usize, f: &str) -> Vec<Arc<SignedSuccession>> {
        let mut out: Vec<_> = self.records(i, f).into_iter().filter_map(|r| if let Record::Succession(s) = r { Some(s) } else { None }).collect();
        out.sort_by_key(|s| s.body.ts);
        out
    }

    /// Those of which node `i` holds what they tell.
    pub fn told_of(&mut self, i: usize, f: &str) -> BTreeSet<SuccessionId> {
        self.records(i, f).into_iter().filter_map(|r| if let Record::Told(s, _) = r { Some(s) } else { None }).collect()
    }

    /// Everyone gets everything until nothing new is written; how many rounds that took.
    pub fn tell(&mut self) -> usize {
        for round in 1.. {
            assert!(round < 20, "they never come to rest");
            let was = self.held();
            for i in (0..self.nodes.len()).filter(|i| !self.away.contains(i)).collect::<Vec<_>>() {
                self.sync(i);
            }
            self.tick();
            if was == self.held() {
                // one of them opened again is as it was, another each time; but one that follows a link, which sync holds for it
                self.rests += 1;
                let here: Vec<usize> = (0..self.nodes.len()).filter(|i| !self.away.contains(i)).collect();
                if let Some(i) = here.get(self.rests % here.len().max(1)).filter(|i| self.nodes[**i].engine.core.link_actors.is_empty()) {
                    osis_base::costs::paused(|| reopened(&mut self.nodes[*i].copy().unwrap(), 5));
                }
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
