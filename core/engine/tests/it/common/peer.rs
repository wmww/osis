//! One node: an engine with its own `MemoryBackend`, `ManualClock` and seeded rng, taking commits
//! as plaintext packages (`Package`) whose delivery and order are the caller's.

use osis_base::{Clock, CommitId, ManualClock, Time};
use osis_commit::CommitBlob;
use osis_crypto::SeededRng;
use osis_engine::engine::{Core, Package};
use osis_engine::events::Event;
use osis_engine::{Engine, Ingested, Mutation, Result};
use osis_store::{BlobArea, MemoryBackend, MemoryRoot, Store, StoreConfig};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

fn blob_rng(seed: u64) -> Box<SeededRng> {
    Box::new(SeededRng::from_u64(seed ^ 0xb10b))
}

/// The engine kept on `backend` and `root`.
pub fn open(backend: &MemoryBackend, root: &MemoryRoot, cfg: StoreConfig, clock: Arc<dyn Clock>, seed: u64) -> Result<Engine> {
    let [store, blobs] = Store::open_parts(Box::new(backend.clone()), Box::new(root.clone()), cfg)?;
    Engine::open(store, BlobArea::new(blobs, blob_rng(seed)), clock, Box::new(SeededRng::from_u64(seed)))
}

/// One node: an engine with its clock, store and root.
pub struct Peer {
    pub engine: Engine,
    pub clock: Arc<ManualClock>,
    pub backend: MemoryBackend,
    pub root: MemoryRoot,
    /// How its store is opened, at each restart too.
    cfg: StoreConfig,
    pub events: Receiver<Event>,
    /// Opens so far: mixed into each restart's rng seed, so no two opens of one store draw
    /// the same session nonce (spec/crdt.md §2.1) however a test seeds them.
    pub restarts: u64,
    /// What the engine threw out (`receive`), and the copies carrying a pending commit.
    pub discarded: Vec<Discarded>,
    /// The commits of every package `receive` was given: what its sources would list again on a
    /// pull from the start (a test's to deliver).
    pub given: BTreeSet<CommitId>,
    /// Every copy taken, by commit, as node-sync's store keeps its entries: opened again when the
    /// engine wants a commit it neither holds nor pends redelivered (`Engine::redeliver_feed`).
    pub entries: BTreeMap<CommitId, Vec<Discarded>>,
}

/// A package this peer's engine threw out, as peers keep it: fetched again as node-sync does
/// (`Peer::receive`).
#[derive(Clone)]
pub struct Discarded {
    pack: Package,
    /// Its bytes decoded, once.
    blob: Arc<CommitBlob>,
    /// A copy carrying a pending commit (or parts of an applied one), as node-sync keeps its
    /// entry: delivered again when the engine wants the commit redelivered (`Engine::redeliver_feed`), kept
    /// while the commit pends; after, kept as a copy of a part it misses, delivered again at a
    /// restart (`fetch_discarded`).
    carries: bool,
}

/// Whether `b` carries a part applied commit `id` misses.
fn misses(core: &Core, id: &CommitId, b: &CommitBlob) -> bool {
    core.ix.commits.get(id).is_some_and(|m| b.parts.iter().any(|p| m.missing(p.ai)))
}

impl Peer {
    /// Receives a package and stands in for node-sync's carriers and fetches: a carrier of what
    /// pends is ingested again when the engine names its commit, a copy of a missing part at a
    /// restart. The test's `Engine::ingest` is what
    /// node-sync calls; only the fetching is played here.
    pub fn receive(&mut self, pack: &Package) -> Result<Ingested> {
        // decoded once for the harness's own bookkeeping (the engine decodes what it ingests)
        let blob = CommitBlob::decode(&pack.bytes).ok().map(Arc::new);
        if let Some(b) = &blob {
            self.given.insert(b.id());
        }
        let r = self.engine.take_package(pack);
        // a broken engine invariant leaves the commit unreceived and fails node-sync's step: in a
        // test it fails at once, not as a read difference far from its cause (a caller dropping
        // the result would never see it)
        if let Err(osis_engine::Error::Corrupt(m)) = &r {
            panic!("receiving fails the node: engine invariant broken: {m}");
        }
        if let Some(b) = blob {
            self.note(pack, b, &r);
        }
        self.wake()?;
        r
    }

    /// Runs what is due (`Engine::tick`) and, as node-sync does after it, fetches again what
    /// the engine names (`wake`).
    pub fn tick(&mut self) -> Result<()> {
        self.engine.tick()?;
        self.wake()
    }

    /// A step with no work of its own (`Engine::reexamine`), then fetches again what it woke (`tick`).
    pub fn reexamine(&mut self) -> Result<()> {
        self.wake()
    }

    /// Keeps what node-sync would keep or fetch again: a carrier of a pending commit, or a copy of
    /// a held one with a part of these bytes missing. Any earlier copy of the same bytes goes
    /// (only decodable bytes are kept, so only those match).
    fn note(&mut self, pack: &Package, blob: Arc<CommitBlob>, r: &Result<Ingested>) {
        self.discarded.retain(|d| d.pack.bytes != pack.bytes);
        let Ok(i) = r else { return };
        let id = match i {
            // as never received: sync fetches it again once a grant it lacked comes (`sync::Lacks`)
            Ingested::Refused(x, _) => *x,
            Ingested::Applied(x) | Ingested::Duplicate(x) | Ingested::Pending(x, _) | Ingested::Parked(x) => *x,
        };
        let kept = self.entries.entry(id).or_default();
        if !kept.iter().any(|d| d.pack.bytes == pack.bytes) {
            kept.push(Discarded { pack: pack.clone(), blob: blob.clone(), carries: true });
        }
        if self.engine.core.ix.pending.contains_key(&id) {
            self.discarded.push(Discarded { pack: pack.clone(), blob, carries: true });
            return;
        }
        if !misses(&self.engine.core, &id, &blob) {
            return;
        }
        self.discarded.push(Discarded { pack: pack.clone(), blob, carries: false });
    }

    fn wake(&mut self) -> Result<()> {
        // each round ingests some of the entries held at the start (an entry kept is one of
        // those), again only after another's ingest moved the engine: at most every entry once
        // after each other's, (e + 1)^2 rounds. At 0 every redelivery panics; at infinity a wake
        // the engine keeps giving for an ingest that moves nothing hangs the test.
        let e = self.discarded.len() as u64;
        let mut guard = osis_base::loop_guard::LoopGuard::new("Peer::wake (redelivering kept carriers and copies)");
        loop {
            self.engine.reexamine()?;
            let again: BTreeMap<CommitId, u64> = self.engine.redeliver_wanted().into_iter().collect();
            let core = &self.engine.core;
            // a commit named that is neither held nor pending (forgotten to pend again,
            // `apply::atomic::pend_again`): its entries open again, as node-sync's `reopen`
            for c in again.keys() {
                if !core.ix.commits.contains_key(c) && !core.ix.pending.contains_key(c) && !self.discarded.iter().any(|d| d.pack.id == *c) {
                    self.discarded.extend(self.entries.get(c).into_iter().flatten().cloned());
                }
            }
            // a carrier whose commit pends no more and is not named to deliver again is a copy of
            // a part the applied commit misses, delivered again at a restart, or goes
            self.discarded.retain_mut(|d| {
                if !d.carries || core.ix.pending.contains_key(&d.pack.id) || again.contains_key(&d.pack.id) {
                    return true;
                }
                d.carries = false;
                misses(core, &d.pack.id, &d.blob)
            });
            let due = |d: &Discarded| d.carries && again.contains_key(&d.pack.id);
            let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.discarded).into_iter().partition(|d| due(d));
            self.discarded = later;
            if now.is_empty() {
                for (c, n) in &again {
                    self.engine.redelivered(c, *n)?;
                }
                return Ok(());
            }
            let ingested: Vec<CommitId> = now.iter().map(|d| d.pack.id).collect();
            for d in now {
                let r = self.engine.take_package(&d.pack);
                self.note(&d.pack, d.blob, &r);
            }
            for (c, n) in &again {
                self.engine.redelivered(c, *n)?;
            }
            guard.round(ingested, || ((e + 1).pow(2), format!("{e} entries kept at the start")))?;
        }
    }

    /// A fresh node at wall time `t`.
    pub fn new(seed: u64, t: Time) -> Result<Peer> {
        Peer::with(seed, t, StoreConfig::default())
    }

    /// `new` with its store under `cfg`, which its restarts keep. Its backend and root share one
    /// plan of faults (`MemoryBackend::faults`).
    pub fn with(seed: u64, t: Time, cfg: StoreConfig) -> Result<Peer> {
        let clock = Arc::new(ManualClock::new(t));
        let faults = osis_store::Faults::new();
        let (backend, root) = (MemoryBackend::with_faults(faults.clone()), MemoryRoot::with_faults(faults));
        let c: Arc<dyn Clock> = clock.clone();
        let mut rng = SeededRng::from_u64(seed);
        let [store, blobs] = Store::create_parts(Box::new(backend.clone()), Box::new(root.clone()), cfg, &mut rng)?;
        let mut engine = Engine::create(store, BlobArea::new(blobs, blob_rng(seed)), c, Box::new(rng))?;
        let events = engine.subscribe();
        Ok(Peer { engine, clock, backend, root, cfg, events, restarts: 0, discarded: Vec::new(), given: BTreeSet::new(), entries: BTreeMap::new() })
    }

    /// Drops the engine and opens it again over the same durable state.
    pub fn restart(&mut self, seed: u64) -> Result<()> {
        self.restart_with(seed, self.cfg)
    }

    /// `restart`, its store under `cfg` from then on.
    pub fn restart_with(&mut self, seed: u64, cfg: StoreConfig) -> Result<()> {
        self.reopen(seed, cfg)?;
        self.fetch_discarded()
    }

    /// The engine alone dropped and opened again, as it was configured: nothing is given it.
    pub fn reopen_alone(&mut self, seed: u64) -> Result<()> {
        self.reopen(seed, self.cfg)
    }

    fn reopen(&mut self, seed: u64, cfg: StoreConfig) -> Result<()> {
        self.cfg = cfg;
        let c: Arc<dyn Clock> = self.clock.clone();
        self.restarts += 1;
        let seed = seed.wrapping_add(self.restarts.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut engine = open(&self.backend, &self.root, cfg, c, seed)?;
        self.events = engine.subscribe();
        self.engine = engine;
        Ok(())
    }

    /// An independent copy of this node as it is now, opened over a copy of its durable state on
    /// a clock of its own: one setup, then several paths from it.
    pub fn fork(&self, seed: u64) -> Result<Peer> {
        let clock = Arc::new(ManualClock::new(self.clock.now_wall_ms()));
        clock.ticking(self.clock.tick());
        let (backend, root) = (self.backend.copy(), self.root.copy());
        let c: Arc<dyn Clock> = clock.clone();
        let seed = seed.wrapping_add((self.restarts + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut engine = open(&backend, &root, self.cfg, c, seed)?;
        let events = engine.subscribe();
        let mut p = Peer { engine, clock, backend, root, cfg: self.cfg, events, restarts: self.restarts + 1, discarded: self.discarded.clone(), given: self.given.clone(), entries: self.entries.clone() };
        p.fetch_discarded()?;
        Ok(p)
    }

    /// An exact copy of this node as it stands (`Engine::test_copy`), on a clock of its own at
    /// the same time: it goes on exactly as this one would. Its event receiver holds the events
    /// this one's had not read (`&mut`: this one's receiver is replaced by one holding them
    /// too). Inside a world copy (`osis_base::copying`) with the peers it is copied beside.
    pub fn copy(&mut self) -> Result<Peer> {
        osis_base::copying::copying(|| {
            let clock = Arc::new(ManualClock::new(self.clock.now_wall_ms()));
            clock.ticking(self.clock.tick());
            let c: Arc<dyn Clock> = clock.clone();
            let mut engine = self.engine.test_copy(c)?;
            let pending: Vec<Event> = self.events.try_iter().collect();
            self.events = self.engine.test_subscribe_with(pending.clone());
            let events = engine.test_subscribe_with(pending);
            let (backend, root) = (self.backend.test_copy(), self.root.test_copy());
            Ok(Peer { engine, clock, backend, root, cfg: self.cfg, events, restarts: self.restarts, discarded: self.discarded.clone(), given: self.given.clone(), entries: self.entries.clone() })
        })
    }

    /// What node-sync does at a start: every awaiting entry is fetched again.
    pub fn fetch_discarded(&mut self) -> Result<()> {
        for d in std::mem::take(&mut self.discarded) {
            // a copy refused (bad input, parked) is refused again, as node-sync's fetch takes it
            if let Err(e) = self.receive(&d.pack)
                && osis_base::Classified::class(&e) == osis_base::ErrorClass::Local
            {
                return Err(e);
            }
        }
        Ok(())
    }

    pub fn drain_events(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }

    pub fn commit(&mut self, m: Mutation) -> Result<Option<CommitId>> {
        self.engine.commit(m)
    }
}
