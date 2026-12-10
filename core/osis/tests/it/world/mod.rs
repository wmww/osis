//! The world (notes/test-design.md, The world): several real nodes through the public `osis` API on
//! one in-process network (`internals::ManualNet`) and one manual clock, a fault schedule, and a
//! log of what the world did, which the promise checks judge by. Deterministic: a world is a
//! function of its seed and the calls made on it.

pub mod check;
pub mod driver;

use osis::internals::{ManualClock, ManualNet};
use osis::{GrantOpts, MemStore, Osis, Role, SetRoleOpts, Tid, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The aspects the world writes: untyped, a register each.
pub const ASPECTS: [&str; 2] = ["w:a.0", "w:b.0"];

pub fn key(k: usize) -> osis::DynamicAspectKey {
    crate::common::untyped(ASPECTS[k])
}

/// One node: its store outlives the handle, so a restart opens it again.
pub struct Node {
    pub db: Option<Osis>,
    store: MemStore,
    seed: u64,
    /// Its place on the network now (a restart joins again).
    fab: usize,
    /// Its node thing, which holds its roles.
    pub party: Tid,
    pub online: bool,
}

impl Node {
    pub fn fab_index(&self) -> usize {
        self.fab
    }
}

/// What the world did, as the checks read it: roles by grant, and every write's value.
#[derive(Default, Debug)]
pub struct Log {
    /// Each thing and the node that minted it (its admin, the only one changing its roles).
    pub things: Vec<(Tid, usize)>,
    /// Per thing, each node's role as its admin last set it.
    pub roles: BTreeMap<Tid, BTreeMap<usize, Role>>,
    /// Per thing, the nodes removed from it (none since granted again).
    pub removed: BTreeMap<Tid, BTreeSet<usize>>,
    /// Values written: (thing, aspect, value) -> the writing node.
    pub writes: BTreeMap<(Tid, usize, i64), usize>,
    /// Values a later write by a node reading them replaced or removed, that write standing: read
    /// by no holder.
    pub superseded: BTreeSet<(Tid, usize, i64)>,
    /// Writes (thing, aspect, the value it replaced, writer) not yet known to stand: one stands once
    /// a quiet passes with its writer still a writer (the admin then holds it, and a removal keeps
    /// what the remover received); one whose writer is removed first may be undone (spec/validity.md
    /// §2.3 Addenda), so it supersedes nothing.
    pending: Vec<(Tid, usize, i64, usize)>,
    /// Values written after a removal from the thing by a node holding it then: the removed never read them.
    pub after_removal: BTreeMap<(Tid, usize, i64), BTreeSet<usize>>,
    /// Removals each node has received (by a quiet with it online, or its own).
    pub known: BTreeMap<usize, BTreeSet<(Tid, usize)>>,
    next: i64,
}

pub struct World {
    pub clock: Arc<ManualClock>,
    pub net: ManualNet,
    pub nodes: Vec<Node>,
    pub log: Log,
    joined: usize,
}

impl World {
    /// `n` nodes, each listening, none sharing anything yet.
    pub fn new(seed: u64, n: usize) -> World {
        let clock = crate::common::clock();
        let net = ManualNet::new(clock.clone());
        let mut w = World { clock, net, nodes: Vec::new(), log: Log::default(), joined: 0 };
        for i in 0..n {
            let s = osis::internals::base::testenv::seed_at(&[seed, i as u64]);
            let store = MemStore::new();
            let db = w.start(s, &store, true);
            let party = db.node();
            w.nodes.push(Node { db: Some(db), store, seed: s, fab: w.joined - 1, party, online: true });
        }
        w
    }

    fn start(&mut self, seed: u64, store: &MemStore, create: bool) -> Osis {
        let mut c = crate::common::cfg(seed, store.clone(), &self.clock);
        c.app.internals.net = Some(self.net.clone());
        let db = if create { osis::internals::create(c) } else { osis::internals::open(c) }.unwrap();
        self.joined += 1;
        // a global address: only those go in a dial entry (spec/sync-transport.md §3)
        db.listen(&[format!("peer://203.0.113.{}:4040", self.joined).parse().unwrap()]).unwrap();
        db
    }

    pub fn db(&self, i: usize) -> &Osis {
        self.nodes[i].db.as_ref().expect("node is up")
    }

    pub fn party(&self, i: usize) -> Tid {
        self.nodes[i].party
    }

    /// Delivers until quiet with every node as it is (online or not).
    pub fn run(&self) {
        self.net.run();
        for n in &self.nodes {
            if let Some(db) = &n.db {
                db.settle();
            }
        }
    }

    /// Every node back online and delivered until quiet: each node then holds every removal.
    pub fn quiet(&mut self) {
        for i in 0..self.nodes.len() {
            self.online(i, true);
        }
        self.run();
        // a second round: what one node's settle wrote reaches the others
        self.run();
        for (t, k, b, i) in std::mem::take(&mut self.log.pending) {
            if self.log.roles.get(&t).and_then(|r| r.get(&i)).is_some_and(|r| *r >= Role::Write) {
                self.log.superseded.insert((t, k, b));
            }
        }
        let all: BTreeSet<(Tid, usize)> = self.log.removed.iter().flat_map(|(t, s)| s.iter().map(|j| (*t, *j))).collect();
        for i in 0..self.nodes.len() {
            self.log.known.insert(i, all.clone());
        }
    }

    pub fn online(&mut self, i: usize, on: bool) {
        self.nodes[i].online = on;
        self.net.set_online(self.nodes[i].fab, on);
    }

    /// Node `i` stops (its connections cut, both ends told) and opens its store again.
    pub fn restart(&mut self, i: usize) {
        self.net.set_online(self.nodes[i].fab, false);
        let db = self.nodes[i].db.take().expect("node is up");
        assert!(matches!(db.close().unwrap(), osis::Close::Closed), "node {i} still open elsewhere");
        let (seed, store) = (self.nodes[i].seed, self.nodes[i].store.clone());
        let db = self.start(seed ^ self.joined as u64, &store, false);
        self.nodes[i].db = Some(db);
        self.nodes[i].fab = self.joined - 1;
        if !self.nodes[i].online {
            self.net.set_online(self.nodes[i].fab, false);
        }
    }

    /// Node `i` mints a thing it holds and administers, and publishes where it is dialed there.
    pub fn mint(&mut self, i: usize) -> Tid {
        let db = self.db(i);
        let mut w = db.write();
        let t = w.create(db.node(), None).unwrap();
        w.hold(db.node(), t).unwrap();
        w.commit().unwrap();
        self.log.things.push((t, i));
        self.log.roles.entry(t).or_default().insert(i, Role::Admin);
        let mine: Vec<Tid> = self.log.things.iter().filter(|(_, m)| *m == i).map(|(t, _)| *t).collect();
        self.db(i).publish_dial_on(&mine).unwrap();
        t
    }

    /// Admin node `i` grants node `j` `role` on `t` (sealing to `j`'s keys as `j` shows them),
    /// and hands `j` a locator, which `j` redeems: `j` then holds `t`.
    pub fn share(&mut self, i: usize, t: Tid, j: usize, role: Role) -> osis::Result<()> {
        let keys = self.db(j).keys(self.party(j))?;
        self.db(i).grant_keys(t, &keys, role, GrantOpts::default())?;
        self.log.roles.entry(t).or_default().insert(j, role);
        self.log.removed.entry(t).or_default().remove(&j);
        // granted again: what came between is its to read (`Reads::Kept`)
        for (x, gone) in self.log.after_removal.iter_mut() {
            if x.0 == t {
                gone.remove(&j);
            }
        }
        for known in self.log.known.values_mut() {
            known.remove(&(t, j));
        }
        let link = self.db(i).locator(t)?;
        let joiner = self.party(j);
        let mut f = std::pin::pin!(self.db(j).redeem(&link, joiner));
        for _ in 0..20 {
            if let std::task::Poll::Ready(r) = f.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) {
                return r.map(drop);
            }
            self.run();
        }
        panic!("redeem by node {j} of {t} did not resolve");
    }

    /// Admin node `i` removes node `j` from `t`.
    pub fn remove(&mut self, i: usize, t: Tid, j: usize) -> osis::Result<()> {
        self.db(i).set_role(t, self.party(j), None, SetRoleOpts::default())?;
        self.log.roles.entry(t).or_default().remove(&j);
        self.log.removed.entry(t).or_default().insert(j);
        self.log.pending.retain(|p| (p.0, p.3) != (t, j));
        self.log.known.entry(i).or_default().insert((t, j));
        Ok(())
    }

    /// What node `i` reads at aspect `k` of `t` (an Int value the world wrote, or nothing).
    pub fn read(&self, i: usize, t: Tid, k: usize) -> Option<i64> {
        match self.db(i).at(t, key(k)).get() {
            Ok(Some(Value::Int(v))) => Some(v),
            Ok(None) | Err(osis::Error::UnknownThing { .. } | osis::Error::Permission { .. }) => None,
            other => panic!("node {i} reads {other:?} at {t} {}", ASPECTS[k]),
        }
    }

    /// Node `i` writes a fresh value at aspect `k` of `t`; the value it replaces, if it read one,
    /// is superseded.
    pub fn write(&mut self, i: usize, t: Tid, k: usize) -> osis::Result<i64> {
        self.log.next += 1;
        let v = self.log.next;
        let before = self.read(i, t, k);
        crate::common::TestWrites::commit_with(self.db(i), |w| w.at(t, key(k)).set(&Value::Int(v)))?;
        self.wrote(i, t, k, v, before);
        Ok(v)
    }

    /// Node `i` removes aspect `k` of `t`; the value it read there is superseded.
    pub fn clear(&mut self, i: usize, t: Tid, k: usize) -> osis::Result<()> {
        let before = self.read(i, t, k);
        crate::common::TestWrites::commit_with(self.db(i), |w| w.at(t, key(k)).remove())?;
        self.replaced(i, t, k, before);
        Ok(())
    }

    /// Node `i`'s write at aspect `k` of `t` replaced `before`: pending until it stands. A write the
    /// log gives no role for (made before its writer heard of its removal) may stand or not.
    fn replaced(&mut self, i: usize, t: Tid, k: usize, before: Option<i64>) {
        let writer = self.log.roles.get(&t).and_then(|r| r.get(&i)).is_some_and(|r| *r >= Role::Write);
        if let (Some(b), true) = (before, writer) {
            self.log.pending.push((t, k, b, i));
        }
    }

    fn wrote(&mut self, i: usize, t: Tid, k: usize, v: i64, before: Option<i64>) {
        self.log.writes.insert((t, k, v), i);
        self.replaced(i, t, k, before);
        let gone: BTreeSet<usize> = self.log.known.get(&i).into_iter().flatten().filter(|(x, _)| *x == t).map(|(_, j)| *j).collect();
        if !gone.is_empty() {
            self.log.after_removal.insert((t, k, v), gone);
        }
    }
}
