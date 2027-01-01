//! The world (notes/test-design.md, The world): several real nodes through the public `osis` API on
//! one in-process network (`internals::ManualNet`) and one manual clock, a fault schedule, and a
//! log of what the world did, which the promise checks judge by. Deterministic: a world is a
//! function of its seed and the calls made on it.

pub mod check;
pub mod driver;
pub mod never_held;

use crate::common::TestReads as _;
use osis::internals::core_types::{NotificationKind as N, StoreReport};
use osis::internals::{Clock, Fault, Faults, ManualClock, ManualNet};
use osis::{ActorId, MemStore, Osis, Role, RoleOpts, Tid, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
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

/// `copying::cached`, or `build` itself under `OSIS_NODE_TRACE`: a copied node prints no trace.
fn cached<W: Send + 'static>(key: &str, build: impl FnOnce() -> W, copy: impl FnOnce(&mut W) -> W) -> W {
    if std::env::var_os("OSIS_NODE_TRACE").is_some() {
        return build();
    }
    osis::internals::base::copying::cached(key, build, copy)
}

/// One node: its store outlives the handle, so a restart opens it again.
pub struct Node {
    pub db: Option<Osis>,
    store: MemStore,
    /// The store's device, every durable write of the node's: a power loss fails them from then
    /// on (`run_failing`).
    faults: Faults,
    skew: Arc<AtomicI64>,
    seed: u64,
    /// Its place on the network now (a restart joins again).
    fab: usize,
    /// Its node root, which holds its roles.
    /// Its actor and its node root.
    pub party: ActorId,
    pub root: Tid,
    pub online: bool,
}

impl Node {
    pub fn fab_index(&self) -> usize {
        self.fab
    }
}

/// What the world did, as the checks read it: roles by grant, and every write's value.
#[derive(Clone, Default, Debug)]
pub struct Log {
    /// Each thing and the node that minted it (its admin, the only one changing its roles).
    pub things: Vec<(Tid, usize)>,
    /// Per thing, each node's role as its admin last set it.
    pub roles: BTreeMap<Tid, BTreeMap<usize, Role>>,
    /// Per thing, the nodes revoked from it or lowered to sync (none since granted read again).
    pub revoked: BTreeMap<Tid, BTreeSet<usize>>,
    /// Values written: (thing, aspect, value) -> the writing node.
    pub writes: BTreeMap<(Tid, usize, i64), usize>,
    /// Values a later write by a node reading them replaced or removed, that write standing: read
    /// by nobody.
    pub superseded: BTreeSet<(Tid, usize, i64)>,
    /// Writes and clears (thing, aspect, the value read before, whether a write, writer) not yet
    /// known to stand: one stands once a quiet passes with its writer still a writer (the admin
    /// then holds it, and a revoke keeps what the revoker received); one whose writer is revoked
    /// first may be undone (spec/validity.md §1.7 Words), so it supersedes nothing. Nor does one whose writer
    /// was told since that it lost access, more often than when it wrote (last, `losses`), as of a revoke whose
    /// new grant came after it, or that a write of its own fell: none comes back (spec/validity.md §2.3).
    pending: Vec<(Tid, usize, Option<i64>, bool, usize, u64)>,
    /// Aspects a standing write set: read as some value by every reader unless cleared.
    pub stood: BTreeSet<(Tid, usize)>,
    /// Aspects any node cleared, its clear standing or not.
    pub cleared: BTreeSet<(Tid, usize)>,
    /// Values written after a revoke from the thing by a node holding it then: the revoked never read them.
    pub after_revoke: BTreeMap<(Tid, usize, i64), BTreeSet<usize>>,
    /// Removals each node has received (by a quiet with it online, or its own).
    pub known: BTreeMap<usize, BTreeSet<(Tid, usize)>>,
    /// Contacts (i, j): node `j` can dial node `i` (`contact`).
    pub contacts: BTreeSet<(usize, usize)>,
    /// Locators redeemed (t, i, j): node `j` holds node `i`'s locator of `t` as an address of `i`
    /// while it holds a role on `t` (spec/links.md §5).
    pub handed: BTreeSet<(Tid, usize, usize)>,
    /// (t, i): node `i` holds `t` by a strong of its node root (minted, or a locator redeemed,
    /// until `unhold`): only these sync `t` (promise `closure-decides-sync`). A thing held through
    /// another thing's strong is not modeled.
    pub held: BTreeSet<(Tid, usize)>,
    /// Durable writes failed in a run, each closing its node (`run_failing`).
    pub failed_writes: usize,
    /// Forks (`fork`): per thing, the two admins that revoked each other, neither having seen
    /// the other's revoke. A forked thing's roles change no more.
    pub forks: BTreeMap<Tid, (usize, usize)>,
    /// Per forked thing, each node's side as the world chose it (`quiet`): the fork party whose
    /// revoke of the other counts there. Each party stands with itself.
    pub sides: BTreeMap<Tid, BTreeMap<usize, usize>>,
    /// Values written on a forked thing by a node on a side (a party, or a node put on one), and
    /// that side: read by no node on the other side.
    pub fork_writes: BTreeMap<(Tid, usize, i64), usize>,
    /// Per (forked thing, party), the nodes revoked from it whose revoke that party had not
    /// received when it revoked the other: dropped on its side (spec/validity.md §1.4),
    /// so they hold their roles there.
    pub void: BTreeMap<(Tid, usize), BTreeSet<usize>>,
    /// Per (forked thing, party), the readers the other party granted read whose grant that party
    /// had not received when it revoked the other: dropped on its side (spec/validity.md §1.4),
    /// so they read nothing there until it grants them read.
    pub dropped: BTreeMap<(Tid, usize), BTreeSet<usize>>,
    /// (thing, node): the node that last granted it its role, and that grant's number.
    pub granter: BTreeMap<(Tid, usize), (usize, u64)>,
    /// Grants each node has received (by a quiet reaching it on the thing), by number.
    pub heard: BTreeMap<usize, BTreeSet<u64>>,
    grants: u64,
    /// (forked thing, node): revoked or lowered to sync after the fork by the party named, on
    /// that party's side alone.
    pub side_revoked: BTreeMap<(Tid, usize), usize>,
    /// (forked thing, node): its role changed after the fork, on one side alone.
    pub fork_changed: BTreeSet<(Tid, usize)>,
    /// (forked thing, node): the party whose side the node's user chooses when it holds the
    /// fork pending (`quiet`), the one it heard first (the driver's `Step::Fork`).
    pub answers: BTreeMap<(Tid, usize), usize>,
    /// (thing, node): the highest role the node was ever given there. A role below it now is one
    /// lost, judged by `revoked_never_held`.
    pub peak: BTreeMap<(Tid, usize), Role>,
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
    /// Nodes back online or started again since the last quiet (`quiet`, `BACK_MS`).
    back: BTreeSet<usize>,
    /// Bytes were lost since the last quiet, or a loss is armed still (`lose`): a join or a
    /// catch-up may wait a redial more.
    lossy: bool,
    /// The parties offline, or closed by a failed write, at some time since the last quiet, as `may_strand` reads them.
    off: Arc<Mutex<BTreeSet<ActorId>>>,
    /// Holds armed (`hold`) until `release`.
    holds: Vec<osis::internals::Hold>,
}

/// How long a join (`redeem`) may take, in simulated time (`ManualNet::drive`): deliveries take
/// none, so it is all waits on timers, and a join to a sharer it reaches waits on none.
const JOIN_MS: u64 = 0;
/// How long a node back (online again, or started again) may take to catch up on what it reads
/// (`common::synced`): its peers that dial it, or it them, find each other at the next redial,
/// `REDIAL_MS` after the last.
const BACK_MS: u64 = osis::internals::REDIAL_MS;

impl World {
    /// `n` nodes, each a contact of every other (`strangers`, then `contact` both ways for each
    /// pair): a copy of the one built once per process (`copy`).
    pub fn new(seed: u64, n: usize) -> World {
        let build = || {
            let mut w = World::strangers(seed, n);
            for i in 0..n {
                for j in (0..n).filter(|j| *j != i) {
                    w.contact(i, j).unwrap();
                }
            }
            w.run();
            w
        };
        cached(&format!("osis world {seed} {n}"), build, |w| w.copy())
    }

    /// `new(seed, n)` where node 0 has minted a thing and shared `roles[k]` on it with node
    /// `k + 1` (`share`), nothing run since: a copy of the one built once per process. The
    /// thing.
    pub fn sharing(seed: u64, n: usize, roles: &[Role]) -> (World, Tid) {
        let build = || {
            let mut w = World::new(seed, n);
            let t = w.mint(0).unwrap();
            for (k, r) in roles.iter().enumerate() {
                w.share(0, t, k + 1, *r).unwrap();
            }
            (w, t)
        };
        cached(&format!("osis world {seed} {n} sharing {roles:?}"), build, |(w, t)| (w.copy(), *t))
    }

    /// An exact copy sharing nothing with this world (notes/test-harnesses.md, Copied worlds): it
    /// goes on as this one would.
    pub fn copy(&self) -> World {
        let clock = Arc::new(self.clock.copy());
        osis::internals::base::copying::copying(|| {
            let net = self.net.test_copy(clock.clone());
            let nodes = self
                .nodes
                .iter()
                .map(|n| {
                    let skew = Arc::new(AtomicI64::new(n.skew.load(Ordering::Relaxed)));
                    let c: Arc<dyn Clock> = Arc::new(Skewed { base: clock.clone(), skew: skew.clone() });
                    let store = osis::internals::test_copy_store(&n.store);
                    let db = n.db.as_ref().map(|db| osis::internals::test_copy_node(db, &net, c).expect("node copy"));
                    Node { db, store, faults: n.faults.test_copy(), skew, seed: n.seed, fab: n.fab, party: n.party, root: n.root, online: n.online }
                })
                .collect();
            let w = World { clock, net, nodes, log: self.log.clone(), homes: self.homes.clone(), joined: self.joined, back: self.back.clone(), lossy: self.lossy, off: Arc::new(Mutex::new(self.off.lock().unwrap().clone())), holds: self.holds.clone() };
            (0..w.nodes.len()).for_each(|i| w.may_strand(i));
            w
        })
    }

    /// `n` nodes, each listening, each with a home it publishes where it is dialed on; no node a
    /// contact of another.
    pub fn strangers(seed: u64, n: usize) -> World {
        let clock = crate::common::clock();
        let net = ManualNet::new(clock.clone());
        let mut w = World { clock, net, nodes: Vec::new(), log: Log::default(), homes: Vec::new(), joined: 0, back: BTreeSet::new(), lossy: false, off: Arc::default(), holds: Vec::new() };
        for i in 0..n {
            w.join(osis::internals::base::testenv::seed_at(&[seed, i as u64]));
        }
        w
    }

    /// A new node from `seed`, listening, with a home it publishes where it is dialed on; a
    /// contact of no other node. Its index.
    pub fn join(&mut self, s: u64) -> usize {
        let faults = Faults::new();
        let store = osis::internals::faulty_store(faults.clone());
        let skew = Arc::new(AtomicI64::new(0));
        let db = self.start(self.nodes.len(), s, &store, &skew, true);
        let (party, root) = (db.node_actor(), db.node_root());
        self.nodes.push(Node { db: Some(db), store, faults, skew, seed: s, fab: self.joined - 1, party, root, online: true });
        let i = self.nodes.len() - 1;
        self.may_strand(i);
        let home = crate::common::TestWrites::commit_with(self.db(i), |x| {
            let t = x.create(self.party(i), None)?;
            x.at(self.root(i), osis::core::HOLDS).add(&osis::Strong(t))?;
            Ok(t)
        })
        .unwrap();
        self.db(i).publish_dial_on(&[home]).unwrap();
        self.homes.push(home);
        i
    }

    /// Node `j` becomes a contact of node `i`: `i` shares read on its home with `j`, so `j` can
    /// dial `i` (the home names where `i` is dialed). Outside the log's roles.
    pub fn contact(&mut self, i: usize, j: usize) -> osis::Result<()> {
        self.granting(i, self.homes[i], j, Role::Read, false)?;
        self.hand(i, self.homes[i], j)?;
        self.log.contacts.insert((i, j));
        Ok(())
    }

    /// Whether node `j` holding `t` is reached from `t`'s minting admin at quiet: a chain of
    /// nodes holding `t` (`held`) with a role on it from the admin to `j`, each pair linked: a contact one way or the other, or
    /// one holding the other's locator of a thing it still holds a role on (spec/sync-opens.md §1
    /// Where to dial).
    pub fn reached(&self, t: &Tid, j: usize) -> bool {
        let Some(&(_, admin)) = self.log.things.iter().find(|x| x.0 == *t) else { return false };
        self.reach(t, admin, j, |_| true)
    }

    /// Whether node `j`, on fork party `side`'s side of `t`, is reached from that party through
    /// nodes on that side and nodes keeping `t` in a blind store (`reached`): the other side's
    /// readers carry none of this side's writes, a store every side's (notes/forks.md,
    /// Blind stores).
    pub fn reached_on(&self, t: &Tid, j: usize, side: usize) -> bool {
        // a node lowered to sync on one side only keeps no store of the other's
        let store = |i: usize| self.log.roles.get(t).and_then(|r| r.get(&i)).is_some_and(|r| *r < Role::Read) && !self.log.side_revoked.contains_key(&(*t, i));
        let on = |i: usize| self.log.sides.get(t).and_then(|s| s.get(&i)) == Some(&side) || store(i);
        self.reach(t, side, j, on)
    }

    /// `reached_on`, through nodes on that side alone (no blind store).
    pub fn reached_on_sided(&self, t: &Tid, j: usize, side: usize) -> bool {
        self.reach(t, side, j, |i| self.log.sides.get(t).and_then(|s| s.get(&i)) == Some(&side))
    }

    /// Whether `j` is reached on `t` from node `admin` through the actors `through` takes.
    fn reach(&self, t: &Tid, admin: usize, j: usize, through: impl Fn(usize) -> bool) -> bool {
        // a fork's parties hold the thing still, each on its own side
        let parties = self.log.forks.get(t).map(|(a, b)| [*a, *b]).into_iter().flatten();
        let actors: BTreeSet<usize> = self.log.roles.get(t).into_iter().flatten().map(|(i, _)| *i).chain(parties).filter(|i| self.log.held.contains(&(*t, *i)) && through(*i)).collect();
        let holds = |u: &Tid, g: usize| self.log.roles.get(u).is_some_and(|r| r.contains_key(&g));
        let told = |a: usize, b: usize| self.log.contacts.contains(&(a, b)) || self.log.handed.iter().any(|(u, i, g)| (*i, *g) == (a, b) && holds(u, b));
        let linked = |a: usize, b: usize| told(a, b) || told(b, a);
        let (mut seen, mut todo) = (BTreeSet::from([admin]), vec![admin]);
        while let Some(a) = todo.pop() {
            for &b in &actors {
                if !seen.contains(&b) && linked(a, b) {
                    seen.insert(b);
                    todo.push(b);
                }
            }
        }
        seen.contains(&j)
    }

    fn start(&mut self, i: usize, seed: u64, store: &MemStore, skew: &Arc<AtomicI64>, create: bool) -> Osis {
        let mut c = crate::common::cfg(seed, store.clone(), &self.clock);
        // a trace's lines headed by the node's index, which a restart keeps (its seed does not)
        #[cfg(debug_assertions)]
        let traced = c.app.internals.trace.take().map(|(only, _)| {
            let sink: osis::internals::TraceSink = Arc::new(move |l: &str| eprintln!("n{i} {l}"));
            c.app.internals.trace = Some((only, sink));
        });
        c.app.internals.clock = Some(Arc::new(Skewed { base: self.clock.clone(), skew: skew.clone() }));
        c.app.internals.net = Some(self.net.clone());
        let db = if create { osis::internals::create(c) } else { osis::internals::open(c) }.unwrap();
        #[cfg(debug_assertions)]
        if traced.is_some() {
            eprintln!("n{i} is node root {} (seed {seed})", db.node_root());
        }
        self.joined += 1;
        // a global address: only those go in a dial entry (spec/sync-transport.md §3)
        db.listen(&[format!("peer://203.0.113.{}:4040", self.joined).parse().unwrap()]).unwrap();
        db
    }

    pub fn db(&self, i: usize) -> &Osis {
        self.nodes[i].db.as_ref().expect("node is up")
    }

    /// Node `i`'s actor.
    pub fn party(&self, i: usize) -> ActorId {
        self.nodes[i].party
    }

    pub fn root(&self, i: usize) -> Tid {
        self.nodes[i].root
    }

    /// From now on node `i` may notify of a kind `f` takes (`ManualNet::expect`): what the world
    /// did provokes it. Every other notification fails the run.
    pub fn expect(&self, i: usize, f: impl Fn(&N) -> bool + Send + Sync + 'static) {
        let p = self.root(i);
        self.net.expect(move |n, k| n == p && f(k));
    }

    /// Delivers until quiet with every node as it is (online or not). What a hold holds back
    /// (`hold`) comes once nothing else is due at this instant, before the clock moves: after
    /// every other message, before a held link times out.
    pub fn run(&mut self) {
        self.release_at_idle();
        self.net.run();
        for n in &self.nodes {
            if let Some(db) = &n.db {
                db.settle().unwrap();
            }
        }
    }

    /// Every node back online and delivered until quiet: each node reached on a thing (`reached`)
    /// then holds its revokes.
    pub fn quiet(&mut self) {
        self.release_at_idle();
        for i in 0..self.nodes.len() {
            self.online(i, true);
        }
        // each node back catches up within its bound on each unforked thing it reads, reached
        for i in std::mem::take(&mut self.back) {
            let Some(db) = self.nodes[i].db.clone() else { continue };
            let things: Vec<Tid> = self.log.roles.keys().copied().filter(|t| !self.log.forks.contains_key(t) && self.readers(t).contains(&i) && self.reached(t, i)).collect();
            for t in things {
                let ms = self.net.drive(crate::common::synced(&db, t)).1;
                let bound = BACK_MS + if self.lossy { osis::internals::REDIAL_MS } else { 0 };
                assert!(ms <= bound, "node {i}, back, caught up on {t} in {ms} ms, past {bound}");
            }
        }
        // a loss armed and not yet met (nothing went to the node) still cuts its next bytes
        self.lossy = self.net.loss_armed();
        self.run();
        // a second round: what one node's settle wrote reaches the others
        self.run();
        self.off.lock().unwrap().clear();
        let mut waiting = Vec::new();
        for (t, k, before, set, i, losses) in std::mem::take(&mut self.log.pending) {
            if !self.reached(&t, i) {
                // the admin may not hold it yet
                waiting.push((t, k, before, set, i, losses));
            } else if self.log.roles.get(&t).and_then(|r| r.get(&i)).is_some_and(|r| *r >= Role::Write) && self.losses(i, t) == losses {
                if let Some(b) = before {
                    self.log.superseded.insert((t, k, b));
                }
                if set {
                    self.log.stood.insert((t, k));
                }
            }
        }
        self.log.pending = waiting;
        self.choose_sides();
        // each node reached on a thing then holds its revokes; of one made on a fork's side,
        // each node on that side reached there
        let all: Vec<(Tid, usize)> = self.log.revoked.iter().flat_map(|(t, s)| s.iter().map(|j| (*t, *j))).collect();
        for i in 0..self.nodes.len() {
            let got: Vec<(Tid, usize)> = all
                .iter()
                .copied()
                .filter(|(t, j)| match self.log.side_revoked.get(&(*t, *j)) {
                    Some(&p) => self.log.sides[t].get(&i) == Some(&p) && self.reached_on(t, i, p),
                    None => self.reached(t, i),
                })
                .collect();
            self.log.known.entry(i).or_default().extend(got);
            let heard: Vec<u64> = self.log.granter.iter().filter(|((t, _), _)| !self.log.forks.contains_key(t) && self.reached(t, i)).map(|(_, g)| g.1).collect();
            self.log.heard.entry(i).or_default().extend(heard);
        }
    }

    /// Admins `a` and `b` of `t`, cut off, revoke each other: neither has seen the other's
    /// revoke, so `t` forks (spec/validity.md §5).
    pub fn fork(&mut self, t: Tid, a: usize, b: usize) -> osis::Result<()> {
        self.online(a, false);
        self.online(b, false);
        // a revoke (or lowering) of the other party's that a party still reads as a reader: its
        // own revoke of that party does not list it, so its side drops it (`void`); a grant by
        // the other party it has not received neither, so its side drops that too (`dropped`). One it has received may
        // give no role there yet, the grantee's key unit not here yet: its revoke
        // lists that one, and its side keeps it
        let writes = |w: &World, p: usize, j: usize| -> BTreeSet<_> {
            let who = w.party(j);
            osis::internals::with_engine(w.db(p), |e| e.core.ix.held.grants_on(&t).flat_map(|g| g.ops.iter().filter(|(_, o)| o.actor == who).map(|(i, o)| format!("{:?} {i} {:?}", g.id, o.value)).collect::<Vec<_>>()).collect())
        };
        let mut drops = Vec::new();
        for (p, q) in [(a, b), (b, a)] {
            let actors: BTreeSet<ActorId> = self.db(p).grants(t)?.into_iter().filter(|(_, g)| g.role >= Role::Read).map(|(a, _)| a).collect();
            let unheard: BTreeSet<usize> = self.log.revoked.get(&t).into_iter().flatten().copied().filter(|j| actors.contains(&self.party(*j))).collect();
            let unseen: BTreeSet<usize> = self.readers(&t).into_iter().filter(|j| ![a, b].contains(j) && !actors.contains(&self.party(*j)) && self.log.granter.get(&(t, *j)).is_some_and(|g| g.0 == q) && !writes(self, q, *j).is_subset(&writes(self, p, *j))).collect();
            // read off the party's own grants: one the log has it receiving cannot be void or unseen
            let known = self.log.known.get(&p);
            assert!(unheard.iter().all(|j| !known.is_some_and(|k| k.contains(&(t, *j)))), "node {p} holds a revoke from {t} of {unheard:?} yet reads it an actor");
            let heard = self.log.heard.get(&p);
            assert!(unseen.iter().all(|j| !heard.is_some_and(|h| h.contains(&self.log.granter[&(t, *j)].1))), "node {p} received the grants on {t} of {unseen:?} yet reads them no actors");
            // a reader on the party's side whose keys it lacks its rotation seals nothing to it, until a
            // re-seal (spec/keys.md §6); on its side only it holds that key, so the reader may stay stranded
            // by its rotation until the party is back
            for j in self.readers(&t).into_iter().filter(|j| ![a, b].contains(j) && !unseen.contains(j)) {
                if !osis::internals::with_engine(self.db(p), |e| e.grantable(&self.party(j))) {
                    let by = self.party(p);
                    self.expect(j, move |k| matches!(k, N::Stranded(x) if x.thing.0 == t && !x.by.is_empty() && x.by.iter().all(|b| *b == by)));
                }
            }
            drops.push((p, unheard, unseen));
        }
        for i in 0..self.nodes.len() {
            self.expect(i, move |k| matches!(k, N::Fork(f) if f.thing.0 == t));
        }
        self.remove(a, t, b)?;
        self.remove(b, t, a)?;
        for (p, unheard, unseen) in drops {
            // a reader dropped on that side lost read there, and is told so
            for &j in &unseen {
                self.revoked_from(j, t);
            }
            self.log.void.insert((t, p), unheard);
            self.log.dropped.insert((t, p), unseen);
        }
        self.log.forks.insert(t, (a, b));
        self.log.sides.insert(t, BTreeMap::from([(a, a), (b, b)]));
        Ok(())
    }

    /// Each reader of a forked thing that holds its fork and has no side yet is logged on the
    /// side it took by default, or, holding it pending, takes the side its user answers
    /// (`Log::answers`; a switch is the driver's `Step::Switch`).
    fn choose_sides(&mut self) {
        let forks: Vec<(Tid, (usize, usize))> = self.log.forks.iter().map(|(t, x)| (*t, *x)).collect();
        for (t, (a, b)) in forks {
            for j in self.readers(&t) {
                if self.log.sides[&t].contains_key(&j) || self.nodes[j].db.is_none() {
                    continue;
                }
                if let Some(side) = self.side_of(j, t, a, b) {
                    self.log.sides.get_mut(&t).unwrap().insert(j, side);
                } else if let Some(&side) = self.log.answers.get(&(t, j)).filter(|_| self.pending(j, t)) {
                    self.choose_side(j, t, side);
                }
            }
        }
    }

    /// The fork party of `t` (`a` or `b`) whose revoke counts at node `j`, as `j` lists the fork
    /// (none: it holds no such fork, or holds it pending).
    fn side_of(&self, j: usize, t: Tid, a: usize, b: usize) -> Option<usize> {
        let (pa, pb) = (self.party(a), self.party(b));
        let (forks, _) = self.db(j).forks().ok()?;
        let of = |x: ActorId, y: ActorId| forks.iter().flatten().any(|f| f.thing == Some(t) && f.author == x && f.took == osis::Took::Role(y) && f.stands);
        [(a, of(pa, pb)), (b, of(pb, pa))].into_iter().find(|x| x.1).map(|x| x.0)
    }

    /// Node `j` takes fork party `side`'s side of `t`'s fork (`choose_side`) and re-reads.
    pub fn choose_side(&mut self, j: usize, t: Tid, side: usize) {
        let (a, b) = self.log.forks[&t];
        let (forks, _) = self.db(j).forks().unwrap();
        let other = self.party(if side == a { b } else { a });
        let f = forks.into_iter().flatten().find(|f| f.thing == Some(t) && f.author == self.party(side) && f.took == osis::Took::Role(other)).expect("a revoke of the fork");
        self.db(j).choose_side(f.commit, f.took).unwrap();
        assert_eq!(self.side_of(j, t, a, b), Some(side));
        self.log.sides.get_mut(&t).unwrap().insert(j, side);
        // who reaches nobody on the side it takes has no key of it, and is told so
        if !self.reached_on(&t, j, side) {
            self.expect(j, move |k| matches!(k, N::Stranded(x) if x.thing.0 == t));
        }
        self.run();
    }

    pub fn online(&mut self, i: usize, on: bool) {
        if on && !self.nodes[i].online && self.nodes[i].db.is_some() {
            self.back.insert(i);
        }
        self.nodes[i].online = on;
        let p = self.party(i);
        if !on {
            self.off.lock().unwrap().insert(p);
        }
        self.net.set_online(self.nodes[i].fab, on);
    }

    /// Node `i` may be told it is stranded where it was cut off, or one who made the key it lacks was: a peer
    /// passing a revoke on shows it without its seals, and they come from who holds the key
    /// (spec/sync-status.md §4).
    fn may_strand(&self, i: usize) {
        let (me, off) = (self.party(i), self.off.clone());
        self.expect(i, move |k| {
            let off = off.lock().unwrap();
            matches!(k, N::Stranded(x) if off.contains(&me) || x.by.iter().any(|b| off.contains(b)))
        });
    }

    /// Node `i` stops (its connections cut, both ends told) and opens its store again.
    pub fn restart(&mut self, i: usize) {
        self.reopen(i, false);
    }

    /// Node `i` loses power now: its connections end, no durable write reaches its device from
    /// then on, and it starts again on what its store held (memory gone, nothing closed cleanly).
    pub fn power_loss(&mut self, i: usize) {
        self.reopen(i, true);
    }

    fn reopen(&mut self, i: usize, power_lost: bool) {
        if self.nodes[i].online {
            self.back.insert(i);
        }
        self.net.set_online(self.nodes[i].fab, false);
        let db = self.nodes[i].db.take().expect("node is up");
        if power_lost {
            self.expect(i, |k| matches!(k, N::Store(x) if x.reason == StoreReport::Unclosed));
            // the node ends with the device down, so nothing of it is written after the crash
            self.nodes[i].faults.at(0, Fault::Crash);
            assert!(matches!(db.close().unwrap(), osis::Close::Closed), "node {i} still open elsewhere");
            self.nodes[i].faults.revive();
            osis::internals::power_cut(&self.nodes[i].store);
        } else {
            assert!(matches!(db.close().unwrap(), osis::Close::Closed), "node {i} still open elsewhere");
        }
        let (seed, store, skew) = (self.nodes[i].seed, self.nodes[i].store.clone(), self.nodes[i].skew.clone());
        let db = self.start(i, seed ^ self.joined as u64, &store, &skew, false);
        self.nodes[i].db = Some(db);
        self.nodes[i].fab = self.joined - 1;
        if !self.nodes[i].online {
            self.net.set_online(self.nodes[i].fab, false);
        }
    }

    /// Delivers until quiet with node `i`'s device failing at its `n`-th durable write from now
    /// (`fault`), in the middle of whatever exchange it is in. The failed write closes the node
    /// (its connections drop, it does nothing more) and the run goes on without it; after the run
    /// it starts again on what its store holds: after a power cut where the device lost power
    /// (`Crash`) or a sync failed (`Unsynced`: the write is lost with the power), as a restart
    /// where a write failed with the device up (`Fail`). A crash the run did not reach comes
    /// after it, between steps; another plan goes. Calls fail on a device only in focused tests
    /// (osis `api::a_write_failing_in_storage_answers_its_outcome_and_closes_the_node`): the log
    /// cannot judge a call whose outcome is unknown.
    pub fn run_failing(&mut self, i: usize, n: u64, fault: Fault) {
        self.nodes[i].faults.at(n, fault);
        // closed by the failed write, it is as one offline for the rest of the run
        self.off.lock().unwrap().insert(self.party(i));
        self.run();
        let fired = self.nodes[i].faults.writes() > n;
        self.nodes[i].faults.revive();
        if fired {
            // the failed write ended the session without closing it
            self.expect(i, |k| matches!(k, N::Store(x) if x.reason == StoreReport::Unclosed));
            self.log.failed_writes += 1;
            let r = self.db(i).at(self.homes[i], key(0)).get();
            assert_eq!(r, Err(osis::Error::Closed), "node {i}: a failed durable write ({fault:?}) closes the node");
        }
        match fault {
            Fault::Fail if fired => self.restart(i),
            Fault::Fail | Fault::Unsynced if !fired => {}
            _ => self.power_loss(i),
        }
    }

    /// Holds back node `i`'s messages, on each connection from its first of kind `kind` (where
    /// `t` is given and the message names units, one naming `t`'s) on, until `release`, a run's
    /// first instant ending (`run`) or a quiet (`ManualNet::hold`): a slow link, every other
    /// connection going on.
    pub fn hold(&mut self, i: usize, kind: u64, t: Option<Tid>) {
        use osis::internals::engine::sync::Unit;
        let from = self.nodes[i].fab;
        let names = t.map(|t| [Unit::Thing(t).name(), Unit::Kept(t).name()]);
        let h = self.net.hold(move |s| s.from == from && s.msg.kind() == kind && names.is_none_or(|n| units_of(s.msg).is_none_or(|us| us.iter().any(|u| n.contains(u)))));
        self.holds.push(h);
    }

    /// Delivers what is due at this instant, then what every hold held back (`hold`): before
    /// the clock moves, so a held link does not time out.
    pub fn release_at_idle(&mut self) {
        if !self.holds.is_empty() {
            while self.net.step() {}
            self.release();
        }
    }

    /// Delivers what every hold held back (`hold`), and disarms them.
    pub fn release(&mut self) {
        for h in std::mem::take(&mut self.holds) {
            self.net.release(h);
        }
    }

    /// The next bytes delivered to node `i` are lost, their connection cut.
    pub fn lose(&mut self, i: usize) {
        self.lossy = true;
        self.net.lose_next_bytes_to(self.nodes[i].fab);
    }

    /// Node `i`'s wall clock `ms` off the world's from now on (a restart keeps it).
    pub fn skew(&mut self, i: usize, ms: i64) {
        self.nodes[i].skew.store(ms, Ordering::Relaxed);
        // a clock this far from a peer's is told (spec/sync-transport.md, clock offset)
        for j in 0..self.nodes.len() {
            if self.nodes[j].skew.load(Ordering::Relaxed).abs_diff(ms) > osis::internals::proto::OFFSET_REPORT_MS {
                for x in [i, j] {
                    self.expect(x, |k| matches!(k, N::ClockSkew));
                }
            }
        }
    }

    /// Node `i` mints a thing it holds and administers.
    pub fn mint(&mut self, i: usize) -> osis::Result<Tid> {
        let (me, root) = (self.party(i), self.root(i));
        let t = crate::common::TestWrites::commit_with(self.db(i), |w| {
            let t = w.create(me, None)?;
            w.at(root, osis::core::HOLDS).add(&osis::Strong(t))?;
            Ok(t)
        })?;
        self.log.things.push((t, i));
        self.log.roles.entry(t).or_default().insert(i, Role::Admin);
        self.log.peak.insert((t, i), Role::Admin);
        self.log.held.insert((t, i));
        Ok(t)
    }

    /// Admin node `i` grants node `j` `role` on `t` (`grant`) and hands it a locator (`hand`).
    pub fn share(&mut self, i: usize, t: Tid, j: usize, role: Role) -> osis::Result<()> {
        self.grant(i, t, j, role, false)?;
        self.hand(i, t, j)
    }

    /// `grant`'s call, node `i` knowing node `j` as a stranger `j` is introduced.
    pub fn granting(&self, i: usize, t: Tid, j: usize, role: Role, may_grant: bool) -> osis::Result<()> {
        let j_ = self.party(j);
        // a lower role is `lower`'s, which the log tells apart
        if self.db(i).grants(t)?.get(&j_).is_some_and(|g| role < g.role) {
            return Err(osis::Error::Invalid("a lower role".into()));
        }
        osis::internals::introduced(self.db(j), j_, self.db(i), || self.db(i).set_role(t, j_, Some(osis::Grant { role, may_grant, history: true }), Default::default()))?
    }

    /// Node `i` grants node `j` `role` on `t`: no peer needed. The log takes the role once the grant returns: a locator `j` fails to
    /// redeem leaves it granted.
    pub fn grant(&mut self, i: usize, t: Tid, j: usize, role: Role, may_grant: bool) -> osis::Result<()> {
        self.granting(i, t, j, role, may_grant)?;
        self.given(i, t, j, role);
        self.log.revoked.entry(t).or_default().remove(&j);
        // granted again: what came between is its to read
        for (x, gone) in self.log.after_revoke.iter_mut() {
            if x.0 == t {
                gone.remove(&j);
            }
        }
        for known in self.log.known.values_mut() {
            known.remove(&(t, j));
        }
        Ok(())
    }

    /// Node `i` gives node `j` `role` on `t`, by the log.
    fn given(&mut self, i: usize, t: Tid, j: usize, role: Role) {
        self.log.roles.entry(t).or_default().insert(j, role);
        self.log.grants += 1;
        self.log.granter.insert((t, j), (i, self.log.grants));
        let peak = self.log.peak.entry((t, j)).or_insert(role);
        *peak = role.max(*peak);
    }

    /// Admin node `i` grants node `j` `role` on `t` by a share link `j` redeems (spec/links.md §2):
    /// `j`'s actor is granted `role` on `t` by it.
    pub fn link(&mut self, i: usize, t: Tid, j: usize, role: Role) -> osis::Result<()> {
        let link = self.db(i).make_link(t, role, self.root(i), osis::LinkOpts::default())?;
        self.redeem(&link, t, i, j)?;
        // spec/links.md §2 Redeem: returned once joined
        assert!(osis::internals::with_engine(self.db(j), |e| e.grants(&t).contains_key(&self.party(j))), "node {j} redeemed node {i}'s link to {t} unjoined");
        self.given(i, t, j, role);
        self.log.revoked.entry(t).or_default().remove(&j);
        Ok(())
    }

    /// Node `i` hands node `j` a locator of `t`, which `j` redeems: `j` then holds `t`.
    pub fn hand(&mut self, i: usize, t: Tid, j: usize) -> osis::Result<()> {
        let link = self.db(i).locator(t)?;
        self.redeem(&link, t, i, j)
    }

    /// Node `j` redeems `link`, from node `i`, of `t`, every hold released first: a join's time
    /// (`JOIN_MS`) is judged on links that deliver.
    fn redeem(&mut self, link: &osis::Link, t: Tid, i: usize, j: usize) -> osis::Result<()> {
        self.release_at_idle();
        let root = self.root(j);
        let db = self.db(j).clone();
        let (r, ms) = self.net.drive(db.redeem(link, root));
        let bound = JOIN_MS + if self.lossy { osis::internals::REDIAL_MS } else { 0 };
        assert!(ms <= bound, "node {j} joined {t} by node {i}'s locator in {ms} ms, past {bound}");
        match r {
            Ok(_) => self.log.handed.insert((t, i, j)) | self.log.held.insert((t, j)),
            Err(_) => self.log.handed.remove(&(t, i, j)),
        };
        r.map(drop)
    }

    /// Node `i` drops its node root's strong to `t`: it holds `t` no more, whatever its role.
    pub fn unhold(&mut self, i: usize, t: Tid) -> osis::Result<()> {
        let root = self.root(i);
        crate::common::TestWrites::commit_with(self.db(i), |x| x.at(root, osis::core::HOLDS).path::<osis::Strong>(osis::Path::root().elem(&osis::Strong(t))).remove())?;
        self.log.held.remove(&(t, i));
        Ok(())
    }

    /// Admin node `i` revokes node `j` from `t`.
    pub fn remove(&mut self, i: usize, t: Tid, j: usize) -> osis::Result<()> {
        self.lower(i, t, j, None)
    }

    /// Node `j` loses read on `t` (a lowering, or a chain giving it read gone): it is told so,
    /// of its writes there the lowering left out, which fall, and, left with no role, that a
    /// strong of its own names a thing it no longer holds.
    pub fn revoked_from(&self, j: usize, t: Tid) {
        self.expect(j, move |k| matches!(k, N::LostAccess(x) if x.thing.0 == t) || matches!(k, N::OwnWriteInvalid(x) if x.things.iter().any(|w| w.0 == t)));
        self.expect(j, move |k| matches!(k, N::NotHeld(x) if x.target.0 == t));
    }

    /// Node `j` leaves `t`: its actor's grant there ends (a self-revoke).
    pub fn leave(&mut self, j: usize, t: Tid) -> osis::Result<()> {
        self.db(j).set_role(t, self.party(j), None, RoleOpts::default())?;
        self.log.roles.entry(t).or_default().remove(&j);
        self.log.revoked.entry(t).or_default().insert(j);
        self.log.pending.retain(|p| (p.0, p.4) != (t, j));
        self.log.known.entry(j).or_default().insert((t, j));
        Ok(())
    }

    /// Admin node `i` takes read on `t` from node `j`, which keeps `to` (none, or sync: it then
    /// keeps receiving what it no longer reads).
    pub fn lower(&mut self, i: usize, t: Tid, j: usize, to: Option<Role>) -> osis::Result<()> {
        assert!(to.is_none_or(|r| r < Role::Read));
        self.revoked_from(j, t);
        let j_ = self.party(j);
        let cur = self.db(i).grants(t)?.get(&j_).copied();
        let grant = to.and_then(|role| Some(osis::Grant { role, ..cur.or(crate::common::full(role))? }));
        self.db(i).set_role(t, j_, grant, RoleOpts::default())?;
        match to {
            Some(r) => self.log.roles.entry(t).or_default().insert(j, r),
            None => self.log.roles.entry(t).or_default().remove(&j),
        };
        self.log.revoked.entry(t).or_default().insert(j);
        self.log.pending.retain(|p| (p.0, p.4) != (t, j));
        self.log.known.entry(i).or_default().insert((t, j));
        // `j` passes its end on, and the seals of the key that follows it lacks: a reader that `i` reached through `j` alone is stranded
        // in truth
        let forked = self.log.forks.contains_key(&t);
        let by = self.party(i);
        for k in self.readers(&t) {
            let on = |x: usize| !forked || self.log.sides[&t].get(&x) == Some(&i);
            if k != i && on(k) && !self.reach(&t, i, k, on) {
                self.expect(k, move |n| matches!(n, N::Stranded(x) if x.thing.0 == t && x.by == [by].into()));
            }
        }
        Ok(())
    }

    /// What node `i` holds, for tracing a seed by hand: each held commit (`Engine::describe_commit`),
    /// each pending one with its reason, and per thing of the log whether it is pending on a fork
    /// there, how each unit of it stands (`internals::unit_status`), and its keys.
    pub fn dump(&self, i: usize) -> String {
        use std::fmt::Write;
        let things: Vec<Tid> = self.log.things.iter().map(|(t, _)| *t).collect();
        let pending = things.iter().map(|t| (*t, self.pending(i, *t))).collect::<Vec<_>>();
        let status = osis::internals::unit_status(self.db(i));
        osis::internals::with_engine(self.db(i), |e| {
            let mut out = format!("node {i}:\n");
            for c in e.commit_ids() {
                let _ = writeln!(out, "  {}", e.describe_commit(&c).unwrap_or_else(|| format!("{c:?}")));
            }
            for (c, why) in e.pending() {
                let _ = writeln!(out, "  pending {c:?}: {why:?}");
            }
            for (t, fork) in pending {
                let _ = writeln!(out, "  thing {t}{}", if fork { ", pending on a fork" } else { "" });
                for (s, st) in status.iter().filter(|(s, _)| s.tid() == Some(t)) {
                    let _ = writeln!(out, "    {s:?}: {st:?}");
                }
                let (current, opens, due, missing) = e.keys_stand(&t);
                let _ = writeln!(out, "    opens {opens} of {current} current keys, {}{missing} seals to add", if due { "owes a rotation, " } else { "" });
            }
            out
        })
    }

    /// The data keys of `t` node `i` holds now, current or not, which open content (not its
    /// roles secrets, which open role entries: a test-only probe of state).
    pub fn data_keys(&self, i: usize, t: Tid) -> Vec<osis::internals::Secret32> {
        osis::internals::with_engine(self.db(i), |e| e.secrets_held(&t)).reads
    }

    /// The entries node `i` holds under `t`'s units (its own, and its blind stores' bag), and of
    /// them those whose sealed wrap one of `secrets` opens (a test-only probe of state, never of a
    /// hostile reader's acts).
    pub fn opened_by(&self, i: usize, t: Tid, secrets: &[osis::internals::Secret32]) -> (BTreeSet<osis::internals::base::BlobId>, BTreeSet<osis::internals::base::BlobId>) {
        use osis::internals::engine::sync::Unit;
        let held: Vec<_> = [Unit::Thing(t), Unit::Kept(t)].iter().flat_map(|s| osis::internals::held_entries(self.db(i), s).unwrap()).collect();
        // a role entry goes in the clear to every node holding the unit: no key opens it
        let opened = held.iter().filter(|(b, w)| !w.is_open() && osis::internals::blob::unwrap_any(secrets, b, w).is_some()).map(|(b, _)| *b).collect();
        (held.into_iter().map(|(b, _)| b).collect(), opened)
    }

    /// Node `i`'s store records every row and blob it is given from now on (`forensic`).
    pub fn record(&self, i: usize) {
        osis::internals::record_history(&self.nodes[i].store);
    }

    /// The plaintexts an attacker holding node `i`'s device recovers (`internals::forensic`): what
    /// its store was given since `record`, opened with what the device yields now.
    pub fn forensic(&self, i: usize) -> Vec<Vec<u8>> {
        osis::internals::forensic(self.db(i), &self.nodes[i].store).unwrap().into_iter().map(|r| r.plain).collect()
    }

    /// What node `i` reads at aspect `k` of `t` (an Int value the world wrote, or nothing: one
    /// pending on a fork there reads nothing).
    pub fn read(&self, i: usize, t: Tid, k: usize) -> Option<i64> {
        match self.db(i).at(t, key(k)).get() {
            Ok(Some(Value::Int(v))) => Some(v),
            Ok(None) | Err(osis::Error::UnknownThing { .. } | osis::Error::Permission { .. } | osis::Error::Pending { .. }) => None,
            other => panic!("node {i} reads {other:?} at {t} {}", ASPECTS[k]),
        }
    }

    /// Whether node `i` holds `t` pending on a fork (spec/validity.md §5.4).
    pub fn pending(&self, i: usize, t: Tid) -> bool {
        matches!(self.db(i).role_on(t), Err(osis::Error::Pending { .. }))
    }

    /// Node `i` writes a fresh value at aspect `k` of `t`; the value it replaces, if it read one,
    /// is superseded.
    pub fn write(&mut self, i: usize, t: Tid, k: usize) -> osis::Result<i64> {
        Ok(self.write_all(i, &[(t, k)])?[0])
    }

    /// Node `i` writes a fresh value at each of `at` (aspect `k` of `t`), in one commit.
    pub fn write_all(&mut self, i: usize, at: &[(Tid, usize)]) -> osis::Result<Vec<i64>> {
        let mut parts = Vec::new();
        for &(t, k) in at {
            self.log.next += 1;
            let v = self.log.next;
            // logged before the call: a value read must be one the world wrote, whatever the call answered
            self.log.writes.insert((t, k, v), i);
            parts.push((t, k, v, self.read(i, t, k)));
        }
        crate::common::TestWrites::commit_with(self.db(i), |w| parts.iter().try_for_each(|&(t, k, v, _)| w.at(t, key(k)).set(&Value::Int(v))))?;
        for &(t, k, v, before) in &parts {
            self.wrote(i, t, k, v, before);
        }
        Ok(parts.iter().map(|p| p.2).collect())
    }

    /// Node `i` removes aspect `k` of `t`; the value it read there is superseded.
    pub fn clear(&mut self, i: usize, t: Tid, k: usize) -> osis::Result<()> {
        let before = self.read(i, t, k);
        self.log.cleared.insert((t, k));
        crate::common::TestWrites::commit_with(self.db(i), |w| w.at(t, key(k)).remove())?;
        self.replaced(i, t, k, before, false);
        Ok(())
    }

    /// How often node `i` was told it lost access to `t`, or that a write of its own there fell.
    fn losses(&self, i: usize, t: Tid) -> u64 {
        crate::common::notified(self.db(i)).into_iter().filter(|(k, _)| matches!(k, N::LostAccess(x) if x.thing.0 == t) || matches!(k, N::OwnWriteInvalid(x) if x.things.iter().any(|w| w.0 == t))).map(|x| x.1).sum()
    }

    /// Node `i`'s write (`set`) or clear at aspect `k` of `t` replaced `before`: pending until it
    /// stands. A write the log gives no role for (made before its writer heard of its revoke) may
    /// stand or not.
    fn replaced(&mut self, i: usize, t: Tid, k: usize, before: Option<i64>, set: bool) {
        let writer = self.log.roles.get(&t).and_then(|r| r.get(&i)).is_some_and(|r| *r >= Role::Write);
        if writer {
            self.log.pending.push((t, k, before, set, i, self.losses(i, t)));
        } else {
            self.expect(i, move |k| matches!(k, N::OwnWriteInvalid(x) if x.things.iter().any(|w| w.0 == t)));
        }
    }

    fn wrote(&mut self, i: usize, t: Tid, k: usize, v: i64, before: Option<i64>) {
        self.replaced(i, t, k, before, true);
        let fork = self.log.forks.get(&t).copied();
        // a write on a side (a party's, or a node's put on one) is read on that side alone; one
        // by a node on no side yet may be under a key both sides share
        if let Some(side) = self.log.sides.get(&t).and_then(|s| s.get(&i)) {
            self.log.fork_writes.insert((t, k, v), *side);
        }
        // a fork party reads a third node's write as that node's side has it: judged by side
        let party = |j: usize| fork.is_some_and(|(a, b)| (j == a || j == b) && j != i);
        let mut gone: BTreeSet<usize> = self.log.known.get(&i).into_iter().flatten().filter(|(x, _)| *x == t).map(|(_, j)| *j).collect();
        if fork.is_some_and(|(a, b)| i != a && i != b) {
            gone.retain(|j| !party(*j));
        }
        // a fork party knows the other's revoke of it, and reads its own writes on its side
        gone.remove(&i);
        // a revoke the writer's side dropped
        if let Some(side) = self.log.sides.get(&t).and_then(|s| s.get(&i)) {
            gone.retain(|j| !self.log.void.get(&(t, *side)).is_some_and(|v| v.contains(j)));
        }
        if !gone.is_empty() {
            self.log.after_revoke.insert((t, k, v), gone);
        }
    }
}

// notes/api.md Errors (`InUse`): a copied world's node holds its copied store as the original
// holds its own, so a second open of it fails until the node closes.
#[test]
fn a_copied_node_holds_its_store() {
    let mut w = World::new(28, 1);
    let open = |w: &World| osis::internals::open(crate::common::cfg(9, w.nodes[0].store.clone(), &w.clock)).map(drop);
    assert_eq!(open(&w).unwrap_err(), osis::Error::InUse);
    let db = w.nodes[0].db.take().unwrap();
    assert_eq!(db.close().unwrap(), osis::Close::Closed);
    open(&w).unwrap();
}

/// The units a message names (`World::hold`), `None` for a kind naming none.
fn units_of(m: &osis::internals::proto::Msg) -> Option<Vec<osis::internals::blob::UnitName>> {
    use osis::internals::proto::Msg;
    Some(match m {
        Msg::Stream(x) => x.events.iter().map(|e| e.0).collect(),
        Msg::PullReply(x) => x.events.iter().map(|e| e.0).chain(x.joins.iter().map(|j| j.0)).collect(),
        Msg::Pull(x) => x.joins.iter().map(|j| j.0).collect(),
        Msg::Fetch { ids, .. } => ids.iter().map(|x| x.0).collect(),
        Msg::Want { ids, .. } => ids.iter().map(|x| x.0).collect(),
        Msg::Delete { unit, .. } => vec![*unit],
        Msg::Units { units, .. } => units.iter().map(|u| u.unit).collect(),
        _ => return None,
    })
}

// The hold (`World::hold`, `ManualNet::hold`): a message held back reaches its receiver only once
// released, while the network goes on.
#[test]
fn a_held_message_arrives_once_released() {
    let (mut w, t) = World::sharing(28, 2, &[Role::Write]);
    w.quiet();
    w.hold(0, 43, Some(t));
    let v = w.write(0, t, 0).unwrap();
    while w.net.step() {}
    assert!(w.net.held() > 0, "the write's push is held");
    assert_eq!(w.read(1, t, 0), None);
    w.release();
    while w.net.step() {}
    assert_eq!(w.read(1, t, 0), Some(v));
    w.quiet();
    w.check();
}

/// What a world shows of itself: per node, the plaintexts its store was given since `record` (as
/// a set: the attack's order is its own), what it reads, its notifications and status, its
/// connections up; the clock.
fn shown(w: &World, t: Tid) -> String {
    let mut s = format!("{:?}\n", w.clock.mono());
    for i in 0..w.nodes.len() {
        let db = w.db(i);
        let given: BTreeSet<Vec<u8>> = w.forensic(i).into_iter().collect();
        s += &format!("{i}: {given:?} {:?} {:?}\n{:?}\n{:?}\n", w.read(i, t, 0), w.read(i, t, 1), crate::common::notified(db), (db.status(t), db.status(db.node_root())));
        s += &format!("{}\n", w.net.ups(w.nodes[i].fab));
    }
    s
}

// notes/test-harnesses.md (Copied worlds): a world copied mid-exchange, built fresh, goes on as it
// does through writes, a revoke (a rotation, a lost access told), a blind store, a node away and
// back, the clock past every redial, a restart and a power loss, and a write after the restart.
#[test]
fn a_copied_world_goes_on_as_its_original() {
    let mut a = World::strangers(28, 3);
    for i in 0..3 {
        for j in (0..3).filter(|j| *j != i) {
            a.contact(i, j).unwrap();
        }
    }
    for _ in 0..20 {
        a.net.step();
    }
    let t = a.mint(0).unwrap();
    a.share(0, t, 1, Role::Write).unwrap();
    a.share(0, t, 2, Role::Read).unwrap();
    a.write(0, t, 0).unwrap();
    let mut b = a.copy();
    let play = |w: &mut World| {
        for i in 0..3 {
            w.record(i);
        }
        w.run();
        w.write(1, t, 1).unwrap();
        w.online(2, false);
        w.write(0, t, 0).unwrap();
        w.remove(0, t, 1).unwrap();
        w.run();
        w.net.advance(3 * osis::internals::REDIAL_MS);
        w.lower(0, t, 2, Some(Role::Sync)).unwrap();
        w.quiet();
        w.restart(0);
        w.power_loss(2);
        w.write(0, t, 1).unwrap();
        w.quiet();
        shown(w, t)
    };
    assert_eq!(play(&mut a), play(&mut b), "the copy goes on as its original");
}
