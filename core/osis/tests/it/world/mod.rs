//! The world (notes/test-design.md, The world): several real nodes through the public `osis` API on
//! one in-process network (`internals::ManualNet`) and one manual clock, a fault schedule, and a
//! log of what the world did, which the promise checks judge by. Deterministic: a world is a
//! function of its seed and the calls made on it.

pub mod check;
pub mod driver;

use osis::internals::{Clock, Fault, Faults, ManualClock, ManualNet};
use osis::{GrantOpts, MemStore, Osis, Role, SetRoleOpts, Tid, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

/// The aspects the world writes: untyped, a register each.
pub const ASPECTS: [&str; 2] = ["w:a.0", "w:b.0"];

pub fn key(k: usize) -> osis::DynamicAspectKey {
    crate::common::untyped(ASPECTS[k])
}

/// A node's wall clock: the world's, `skew` ms off (its monotonic clock is the world's).
struct Skewed {
    base: Arc<ManualClock>,
    skew: Arc<AtomicI64>,
}

impl Clock for Skewed {
    fn now_wall_ms(&self) -> osis::Time {
        osis::Time(self.base.now_wall_ms().0.saturating_add_signed(self.skew.load(Ordering::Relaxed)))
    }
    fn mono(&self) -> osis::internals::base::Mono {
        self.base.mono()
    }
}

/// One node: its store outlives the handle, so a restart opens it again.
pub struct Node {
    pub db: Option<Osis>,
    store: MemStore,
    /// The store's device: a power loss fails its durable writes from then on.
    faults: Faults,
    skew: Arc<AtomicI64>,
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
    /// Per thing, the nodes removed from it or lowered to sync (none since granted read again).
    pub removed: BTreeMap<Tid, BTreeSet<usize>>,
    /// Values written: (thing, aspect, value) -> the writing node.
    pub writes: BTreeMap<(Tid, usize, i64), usize>,
    /// Values a later write by a node reading them replaced or removed, that write standing: read
    /// by no holder.
    pub superseded: BTreeSet<(Tid, usize, i64)>,
    /// Writes and clears (thing, aspect, the value read before, whether a write, writer) not yet
    /// known to stand: one stands once a quiet passes with its writer still a writer (the admin
    /// then holds it, and a removal keeps what the remover received); one whose writer is removed
    /// first may be undone (spec/validity.md §2.3 Addenda), so it supersedes nothing.
    pending: Vec<(Tid, usize, Option<i64>, bool, usize)>,
    /// Aspects a standing write set: read as some value by every reader unless cleared.
    pub stood: BTreeSet<(Tid, usize)>,
    /// Aspects any node cleared, its clear standing or not.
    pub cleared: BTreeSet<(Tid, usize)>,
    /// Values written after a removal from the thing by a node holding it then: the removed never read them.
    pub after_removal: BTreeMap<(Tid, usize, i64), BTreeSet<usize>>,
    /// Removals each node has received (by a quiet with it online, or its own).
    pub known: BTreeMap<usize, BTreeSet<(Tid, usize)>>,
    /// Contacts (i, j): node `j` can dial node `i` (`contact`).
    pub contacts: BTreeSet<(usize, usize)>,
    /// Locators redeemed (t, i, j): node `j` holds node `i`'s locator of `t` as an address of `i`
    /// while it holds a role on `t` (spec/links.md §5).
    pub handed: BTreeSet<(Tid, usize, usize)>,
    /// Nodes granted a role on a thing again after a removal from it.
    // Interim (issues/regranted-locator-unanswered.md): such a node may fail to redeem a locator,
    // or redeem it and still not reach its granter.
    pub regranted: BTreeSet<(Tid, usize)>,
    /// Durable writes failed in a run (`run_failing`).
    pub failed_writes: usize,
    next: i64,
}

pub struct World {
    pub clock: Arc<ManualClock>,
    pub net: ManualNet,
    pub nodes: Vec<Node>,
    pub log: Log,
    /// Each node's home, which every other node reads (`new`): outside the log.
    pub homes: Vec<Tid>,
    joined: usize,
}

impl World {
    /// `n` nodes, each a contact of every other (`strangers`, then `contact` both ways for each
    /// pair).
    pub fn new(seed: u64, n: usize) -> World {
        let mut w = World::strangers(seed, n);
        for i in 0..n {
            for j in (0..n).filter(|j| *j != i) {
                w.contact(i, j).unwrap();
            }
        }
        w.run();
        w
    }

    /// `n` nodes, each listening, each with a home it publishes where it is dialed on; no node a
    /// contact of another.
    pub fn strangers(seed: u64, n: usize) -> World {
        let clock = crate::common::clock();
        let net = ManualNet::new(clock.clone());
        let mut w = World { clock, net, nodes: Vec::new(), log: Log::default(), homes: Vec::new(), joined: 0 };
        for i in 0..n {
            let s = osis::internals::base::testenv::seed_at(&[seed, i as u64]);
            let faults = Faults::new();
            let store = osis::internals::faulty_store(faults.clone());
            let skew = Arc::new(AtomicI64::new(0));
            let db = w.start(s, &store, &skew, true);
            let party = db.node();
            w.nodes.push(Node { db: Some(db), store, faults, skew, seed: s, fab: w.joined - 1, party, online: true });
        }
        for i in 0..n {
            let home = crate::common::TestWrites::commit_with(w.db(i), |x| {
                let t = x.create(w.party(i), None)?;
                x.hold(w.party(i), t)?;
                Ok(t)
            })
            .unwrap();
            w.db(i).publish_dial_on(&[home]).unwrap();
            w.homes.push(home);
        }
        w
    }

    /// Node `j` becomes a contact of node `i`: `i` shares read on its home with `j`, so `j` can
    /// dial `i` (the home names where `i` is dialed). Outside the log's roles.
    pub fn contact(&mut self, i: usize, j: usize) -> osis::Result<()> {
        let keys = self.db(j).keys(self.party(j))?;
        self.db(i).grant_keys(self.homes[i], &keys, Role::Read, GrantOpts::default())?;
        self.hand(i, self.homes[i], j)?;
        self.log.contacts.insert((i, j));
        Ok(())
    }

    /// Whether node `j` holding `t` is reached from `t`'s minting admin at quiet: a chain of
    /// holders of `t` from the admin to `j`, each pair linked: a contact one way or the other, or
    /// one holding the other's locator of a thing it still holds a role on (spec/sync-opens.md §1
    /// Where to dial).
    pub fn reached(&self, t: &Tid, j: usize) -> bool {
        self.reached_by(t, j, true)
    }

    /// `reached`, by contacts alone unless `locators`.
    pub fn reached_by(&self, t: &Tid, j: usize, locators: bool) -> bool {
        let Some(&(_, admin)) = self.log.things.iter().find(|x| x.0 == *t) else { return false };
        let holders: BTreeSet<usize> = self.log.roles.get(t).into_iter().flatten().map(|(i, _)| *i).collect();
        let holds = |u: &Tid, g: usize| self.log.roles.get(u).is_some_and(|r| r.contains_key(&g));
        let told = |a: usize, b: usize, locators: bool| self.log.contacts.contains(&(a, b)) || locators && self.log.handed.iter().any(|(u, i, g)| (*i, *g) == (a, b) && holds(u, b));
        // Interim (issues/regranted-locator-unanswered.md): a node granted `t` again after a
        // removal may reach no holder of it by a locator
        let linked = |a: usize, b: usize| {
            let locators = locators && ![a, b].iter().any(|x| self.log.regranted.contains(&(*t, *x)));
            told(a, b, locators) || told(b, a, locators)
        };
        let (mut seen, mut todo) = (BTreeSet::from([admin]), vec![admin]);
        while let Some(a) = todo.pop() {
            for &b in &holders {
                if !seen.contains(&b) && linked(a, b) {
                    seen.insert(b);
                    todo.push(b);
                }
            }
        }
        seen.contains(&j)
    }

    fn start(&mut self, seed: u64, store: &MemStore, skew: &Arc<AtomicI64>, create: bool) -> Osis {
        let mut c = crate::common::cfg(seed, store.clone(), &self.clock);
        c.app.internals.clock = Some(Arc::new(Skewed { base: self.clock.clone(), skew: skew.clone() }));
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

    /// Every node back online and delivered until quiet: each node reached on a thing (`reached`)
    /// then holds its removals.
    pub fn quiet(&mut self) {
        for i in 0..self.nodes.len() {
            self.online(i, true);
        }
        self.run();
        // a second round: what one node's settle wrote reaches the others
        self.run();
        let mut waiting = Vec::new();
        for (t, k, before, set, i) in std::mem::take(&mut self.log.pending) {
            if !self.reached(&t, i) {
                // the admin may not hold it yet
                waiting.push((t, k, before, set, i));
            } else if self.log.roles.get(&t).and_then(|r| r.get(&i)).is_some_and(|r| *r >= Role::Write) {
                if let Some(b) = before {
                    self.log.superseded.insert((t, k, b));
                }
                if set {
                    self.log.stood.insert((t, k));
                }
            }
        }
        self.log.pending = waiting;
        // each node reached on a thing then holds its removals
        let all: Vec<(Tid, usize)> = self.log.removed.iter().flat_map(|(t, s)| s.iter().map(|j| (*t, *j))).collect();
        for i in 0..self.nodes.len() {
            let got: Vec<(Tid, usize)> = all.iter().copied().filter(|(t, _)| self.reached(t, i)).collect();
            self.log.known.entry(i).or_default().extend(got);
        }
    }

    pub fn online(&mut self, i: usize, on: bool) {
        self.nodes[i].online = on;
        self.net.set_online(self.nodes[i].fab, on);
    }

    /// Node `i` stops (its connections cut, both ends told) and opens its store again.
    pub fn restart(&mut self, i: usize) {
        self.reopen(i, false);
    }

    /// Node `i` loses power: its connections end, no durable write reaches its device from then
    /// on, and it starts again on what its store held (memory gone, nothing closed cleanly).
    // Interim (issues/failing-device-keeps-syncing.md): only between calls and network runs, so no
    // call fails after its effect and no node runs on a dead device.
    pub fn power_loss(&mut self, i: usize) {
        self.reopen(i, true);
    }

    fn reopen(&mut self, i: usize, power_lost: bool) {
        self.net.set_online(self.nodes[i].fab, false);
        let db = self.nodes[i].db.take().expect("node is up");
        if power_lost {
            self.nodes[i].faults.at(0, Fault::Crash);
            drop(db);
            self.nodes[i].faults.revive();
        } else {
            assert!(matches!(db.close().unwrap(), osis::Close::Closed), "node {i} still open elsewhere");
        }
        let (seed, store, skew) = (self.nodes[i].seed, self.nodes[i].store.clone(), self.nodes[i].skew.clone());
        let db = self.start(seed ^ self.joined as u64, &store, &skew, false);
        self.nodes[i].db = Some(db);
        self.nodes[i].fab = self.joined - 1;
        if !self.nodes[i].online {
            self.net.set_online(self.nodes[i].fab, false);
        }
    }

    /// Delivers until quiet with node `i`'s `n`-th durable write from now failing without
    /// effect, the device up (later writes work); the plan goes after the run, used or not.
    // Interim (issues/failing-device-keeps-syncing.md): only within a network run, so no call
    // fails after its effect.
    pub fn run_failing(&mut self, i: usize, n: u64) {
        self.nodes[i].faults.at(n, Fault::Fail);
        self.run();
        self.log.failed_writes += usize::from(self.nodes[i].faults.take_failed());
        self.nodes[i].faults.revive();
    }

    /// Node `i`'s wall clock `ms` off the world's from now on (a restart keeps it).
    pub fn skew(&mut self, i: usize, ms: i64) {
        self.nodes[i].skew.store(ms, Ordering::Relaxed);
    }

    /// Node `i` mints a thing it holds and administers.
    pub fn mint(&mut self, i: usize) -> osis::Result<Tid> {
        let me = self.party(i);
        let t = crate::common::TestWrites::commit_with(self.db(i), |w| {
            let t = w.create(me, None)?;
            w.hold(me, t)?;
            Ok(t)
        })?;
        self.log.things.push((t, i));
        self.log.roles.entry(t).or_default().insert(i, Role::Admin);
        Ok(t)
    }

    /// Admin node `i` grants node `j` `role` on `t` (`grant`) and hands it a locator (`hand`).
    pub fn share(&mut self, i: usize, t: Tid, j: usize, role: Role) -> osis::Result<()> {
        self.grant(i, t, j, role, GrantOpts::default())?;
        self.hand(i, t, j)
    }

    /// Node `i` grants node `j` `role` on `t` with `o`, sealing to `j`'s keys as `j` shows them:
    /// no peer needed. The log takes the role once the grant returns: a locator `j` fails to
    /// redeem leaves it granted.
    pub fn grant(&mut self, i: usize, t: Tid, j: usize, role: Role, o: GrantOpts) -> osis::Result<()> {
        let keys = self.db(j).keys(self.party(j))?;
        self.db(i).grant_keys(t, &keys, role, o)?;
        self.log.roles.entry(t).or_default().insert(j, role);
        if self.log.removed.entry(t).or_default().remove(&j) {
            self.log.regranted.insert((t, j));
        }
        // granted again: what came between is its to read (`Reads::Kept`)
        for (x, gone) in self.log.after_removal.iter_mut() {
            if x.0 == t {
                gone.remove(&j);
            }
        }
        for known in self.log.known.values_mut() {
            known.remove(&(t, j));
        }
        Ok(())
    }

    /// Node `i` hands node `j` a locator of `t`, which `j` redeems: `j` then holds `t`.
    pub fn hand(&mut self, i: usize, t: Tid, j: usize) -> osis::Result<()> {
        let link = self.db(i).locator(t)?;
        let joiner = self.party(j);
        let db = self.db(j).clone();
        let mut f = std::pin::pin!(db.redeem(&link, joiner));
        for _ in 0..20 {
            if let std::task::Poll::Ready(r) = f.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) {
                match r {
                    Ok(_) => self.log.handed.insert((t, i, j)),
                    Err(_) => self.log.handed.remove(&(t, i, j)),
                };
                return r.map(drop);
            }
            self.run();
        }
        panic!("redeem by node {j} of {t} did not resolve");
    }

    /// Admin node `i` removes node `j` from `t`.
    pub fn remove(&mut self, i: usize, t: Tid, j: usize) -> osis::Result<()> {
        self.lower(i, t, j, None)
    }

    /// Admin node `i` takes read on `t` from node `j`, which keeps `to` (none, or sync: it then
    /// keeps receiving what it no longer reads).
    pub fn lower(&mut self, i: usize, t: Tid, j: usize, to: Option<Role>) -> osis::Result<()> {
        assert!(to.is_none_or(|r| r < Role::Read));
        self.db(i).set_role(t, self.party(j), to, SetRoleOpts::default())?;
        match to {
            Some(r) => self.log.roles.entry(t).or_default().insert(j, r),
            None => self.log.roles.entry(t).or_default().remove(&j),
        };
        self.log.removed.entry(t).or_default().insert(j);
        self.log.pending.retain(|p| (p.0, p.4) != (t, j));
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
        // logged before the call: a value read must be one the world wrote, whatever the call answered
        self.log.writes.insert((t, k, v), i);
        crate::common::TestWrites::commit_with(self.db(i), |w| w.at(t, key(k)).set(&Value::Int(v)))?;
        self.wrote(i, t, k, v, before);
        Ok(v)
    }

    /// Node `i` removes aspect `k` of `t`; the value it read there is superseded.
    pub fn clear(&mut self, i: usize, t: Tid, k: usize) -> osis::Result<()> {
        let before = self.read(i, t, k);
        self.log.cleared.insert((t, k));
        crate::common::TestWrites::commit_with(self.db(i), |w| w.at(t, key(k)).remove())?;
        self.replaced(i, t, k, before, false);
        Ok(())
    }

    /// Node `i`'s write (`set`) or clear at aspect `k` of `t` replaced `before`: pending until it
    /// stands. A write the log gives no role for (made before its writer heard of its removal) may
    /// stand or not.
    fn replaced(&mut self, i: usize, t: Tid, k: usize, before: Option<i64>, set: bool) {
        let writer = self.log.roles.get(&t).and_then(|r| r.get(&i)).is_some_and(|r| *r >= Role::Write);
        if writer {
            self.log.pending.push((t, k, before, set, i));
        }
    }

    fn wrote(&mut self, i: usize, t: Tid, k: usize, v: i64, before: Option<i64>) {
        self.replaced(i, t, k, before, true);
        let gone: BTreeSet<usize> = self.log.known.get(&i).into_iter().flatten().filter(|(x, _)| *x == t).map(|(_, j)| *j).collect();
        if !gone.is_empty() {
            self.log.after_removal.insert((t, k, v), gone);
        }
    }
}
