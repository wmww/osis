//! A node for tests: an engine with its own `MemoryBackend`, `ManualClock` and seeded rng, taking commits
//! as plaintext packages whose delivery and order are the caller's. A package says under which key each
//! content part would have come, so floors and spent keys read as they would after a unit's blob.

use crate::engine::{Config, Engine};
use crate::error::Result;
use crate::events::Event;
pub use crate::per_unit::opened::Under;
use crate::{Ingested, Mutation};
use osis_base::{BlobId, Clock, CommitId, Link, ManualClock, Time};
use osis_commit::CommitBlob;
use osis_crypto::SeededRng;
use osis_store::{MemoryBackend, MemoryRoot};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

/// A commit as it travels: its plaintext blob, the blobs it references, and the key each content part is
/// sealed under.
#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub id: CommitId,
    pub bytes: Vec<u8>,
    pub blobs: Vec<(BlobId, Vec<u8>)>,
    pub under: Under,
}

/// The blob area over `disk`, opened (or created) as a node opens its ciphertext store.
pub fn blob_area(disk: &(MemoryBackend, MemoryRoot), seed: u64) -> Result<Arc<dyn osis_store::Ciphertext>> {
    Ok(osis_store::BlobArea::open(Box::new(disk.0.clone()), Box::new(disk.1.clone()), Box::new(SeededRng::from_u64(seed ^ 0xb10b)))?)
}

/// One node: an engine with its clock, store and root.
pub struct Peer {
    pub engine: Engine,
    pub clock: Arc<ManualClock>,
    pub backend: MemoryBackend,
    pub root: MemoryRoot,
    /// The blob area's backend and root (`osis_store::BlobArea`).
    pub blob_disk: (MemoryBackend, MemoryRoot),
    pub events: Receiver<Event>,
    /// Opens so far: mixed into each restart's rng seed, so no two opens of one store draw
    /// the same session nonce (spec/crdt.md §2.1) however a test seeds them.
    pub restarts: u64,
    /// What the engine threw out (`receive`), and the copies carrying a pending commit.
    pub discarded: Vec<Discarded>,
    /// How many packages the engine threw out so far.
    pub discards: u64,
    /// How many carriers of a commit named for redelivery were ingested again.
    pub redelivered: u64,
    /// The units the engine pulled anew (`Engine::take_pulled_anew`) since a test took them: what
    /// node-sync would fetch again from them is the test's to deliver.
    pub pulled_anew: BTreeSet<crate::sync::Unit>,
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

impl Discarded {
    /// Whether this is a pending commit's carrier, not a copy of a missing part.
    pub fn carries(&self) -> bool {
        self.carries
    }
}

/// Whether `b` carries a part applied commit `id` misses.
fn misses(core: &crate::engine::Core, id: &CommitId, b: &CommitBlob) -> bool {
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
        #[allow(clippy::panic)] // a test harness (tests, the simulator): fail loudly
        if let Err(crate::Error::Corrupt(m)) = &r {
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
        self.discards += 1;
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
            self.pulled_anew.extend(self.engine.take_pulled_anew());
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
                self.redelivered += u64::from(d.carries);
                let r = self.engine.take_package(&d.pack);
                self.note(&d.pack, d.blob, &r);
            }
            for (c, n) in &again {
                self.engine.redelivered(c, *n)?;
            }
            guard.round(ingested, || ((e + 1).pow(2), format!("{e} entries kept at the start")))?;
        }
    }

    /// This node keeps the nodes `who` (a contact, a peer it will grant): a strong to each in its
    /// node thing's `holds.0`, so their records stay once received (spec/history.md §12 What a held
    /// thing needs; a strong to a thing it holds no role on enters nothing). One commit; none
    /// when it keeps each already. Whether it wrote.
    pub fn know(&mut self, who: &[osis_base::Tid]) -> Result<bool> {
        let n = self.engine.tid();
        let kept: BTreeSet<osis_base::Tid> = self.engine.references_from(&n)?.into_iter().filter(|r| r.kind == osis_base::RefKind::Strong && r.ak.as_str() == "holds.0").map(|r| r.target).collect();
        let mut m = Mutation::new();
        for t in who.iter().filter(|t| **t != self.engine.tid() && !kept.contains(*t)) {
            m.op(n, &osis_schema::core_types::HOLDS, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Add(osis_base::Value::Strong(*t)) })?;
        }
        let wrote = !m.is_empty();
        if wrote {
            self.commit(m)?;
        }
        Ok(wrote)
    }

    /// A fresh node at wall time `t`.
    pub fn new(seed: u64, t: Time) -> Result<Peer> {
        Peer::with(seed, t, Config::default())
    }

    /// `new` under `cfg`, which its restarts keep. Its disks share one plan of faults
    /// (`MemoryBackend::faults`).
    pub fn with(seed: u64, t: Time, cfg: Config) -> Result<Peer> {
        let clock = Arc::new(ManualClock::new(t));
        let faults = osis_store::Faults::new();
        let disk = || (MemoryBackend::with_faults(faults.clone()), MemoryRoot::with_faults(faults.clone()));
        let ((backend, root), blob_disk) = (disk(), disk());
        let c: Arc<dyn Clock> = clock.clone();
        let mut engine = Engine::create(Box::new(backend.clone()), Box::new(root.clone()), blob_area(&blob_disk, seed)?, cfg, c, Box::new(SeededRng::from_u64(seed)))?;
        engine.take_pulled_anew();
        let events = engine.subscribe();
        Ok(Peer { engine, clock, backend, root, blob_disk, events, restarts: 0, discarded: Vec::new(), discards: 0, redelivered: 0, pulled_anew: BTreeSet::new(), given: BTreeSet::new(), entries: BTreeMap::new() })
    }

    /// Drops the engine and opens it again over the same durable state.
    pub fn restart(&mut self, seed: u64) -> Result<()> {
        self.restart_with(seed, self.engine.cfg.clone())
    }

    /// `restart` under `cfg`.
    pub fn restart_with(&mut self, seed: u64, cfg: Config) -> Result<()> {
        self.reopen(seed, cfg)?;
        self.fetch_discarded()
    }

    /// The engine alone dropped and opened again, as it was configured: nothing is given it.
    pub fn reopen_alone(&mut self, seed: u64) -> Result<()> {
        self.reopen(seed, self.engine.cfg.clone())
    }

    fn reopen(&mut self, seed: u64, cfg: Config) -> Result<()> {
        let c: Arc<dyn Clock> = self.clock.clone();
        self.restarts += 1;
        let seed = seed.wrapping_add(self.restarts.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut engine = Engine::open(Box::new(self.backend.clone()), Box::new(self.root.clone()), blob_area(&self.blob_disk, seed)?, cfg, c, Box::new(SeededRng::from_u64(seed)))?;
        self.events = engine.subscribe();
        engine.take_pulled_anew();
        self.engine = engine;
        Ok(())
    }

    /// An independent copy of this node as it is now, opened over a copy of its durable state on
    /// a clock of its own: one setup, then several paths from it.
    pub fn fork(&self, seed: u64) -> Result<Peer> {
        let clock = Arc::new(ManualClock::new(self.clock.now_wall_ms()));
        clock.ticking(self.clock.tick());
        let (backend, root) = (self.backend.copy(), self.root.copy());
        let blob_disk = (self.blob_disk.0.copy(), self.blob_disk.1.copy());
        let c: Arc<dyn Clock> = clock.clone();
        let seed = seed.wrapping_add((self.restarts + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut engine = Engine::open(Box::new(backend.clone()), Box::new(root.clone()), blob_area(&blob_disk, seed)?, self.engine.cfg.clone(), c, Box::new(SeededRng::from_u64(seed)))?;
        let events = engine.subscribe();
        engine.take_pulled_anew();
        let mut p = Peer { engine, clock, backend, root, blob_disk, events, restarts: self.restarts + 1, discarded: self.discarded.clone(), discards: self.discards, redelivered: self.redelivered, pulled_anew: self.pulled_anew.clone(), given: self.given.clone(), entries: self.entries.clone() };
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
            let blob_disk = (self.blob_disk.0.test_copy(), self.blob_disk.1.test_copy());
            Ok(Peer { engine, clock, backend, root, blob_disk, events, restarts: self.restarts, discarded: self.discarded.clone(), discards: self.discards, redelivered: self.redelivered, pulled_anew: self.pulled_anew.clone(), given: self.given.clone(), entries: self.entries.clone() })
        })
    }

    /// What node-sync does at a start: every awaiting entry is fetched again.
    pub fn fetch_discarded(&mut self) -> Result<()> {
        self.engine.take_pulled_anew();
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

impl Engine {
    /// Takes a package as a unit's blob brings it.
    pub fn take_package(&mut self, pack: &Package) -> Result<Ingested> {
        self.note_under(pack);
        self.ingest(&pack.bytes, pack.blobs.clone())
    }

    /// Notes what the parts of `pack` came under, for the ingest that follows.
    pub fn note_under(&mut self, pack: &Package) {
        if !pack.under.is_empty() {
            self.core.units.came_under(pack.id, pack.under.clone());
        }
    }

    /// A held commit with every blob it references that this node holds (pages, chunks and
    /// tree nodes its deltas link, header-list trees), for relaying.
    pub fn package(&mut self, id: &CommitId) -> Result<Option<Package>> {
        Ok(self.package_with_record(id)?.map(|x| x.0))
    }

    /// `package`, with its commit decoded (the record cache's; a pending copy's bytes decoded).
    pub fn package_with_record(&mut self, id: &CommitId) -> Result<Option<(Package, Arc<CommitBlob>)>> {
        // a held record decoded once (the record cache), not encoded and decoded again
        let held = {
            let id = *id;
            self.read(|tx| match tx.get_commit(&id)? {
                Some(b) => Ok(Some((b.encode(), Some(b)))),
                None => Ok(tx.txn.get_pending(&id)?.map(|p| (p.bytes, None))),
            })?
        };
        let Some((bytes, record)) = held else { return Ok(None) };
        let record = match record {
            Some(b) => b,
            None => Arc::new(CommitBlob::decode(&bytes)?),
        };
        let mut ids: BTreeSet<BlobId> = self.body_links_of(&record)?.blobs;
        ids.extend(self.header_list_blobs(id)?);
        let mut blobs = Vec::new();
        for b in ids {
            if let Some(x) = self.blob(&b)? {
                blobs.push((b, x));
            }
        }
        Ok(Some((Package { id: *id, bytes, blobs, under: self.core.ix.opened_under.get(id).cloned().unwrap_or_default() }, record)))
    }

    /// The blobs of a held commit's linked header lists that this node holds.
    pub fn header_list_blobs(&mut self, id: &CommitId) -> Result<BTreeSet<BlobId>> {
        let mut ids = BTreeSet::new();
        if let Some(h) = self.header(id) {
            let links: Vec<Link> = osis_commit::ListField::ALL.iter().filter_map(|f| h.links.get(*f).copied()).collect();
            for l in links {
                self.tree_blobs(&l, &h, &mut ids)?;
            }
        }
        let mut out = BTreeSet::new();
        for b in ids {
            if self.holds_blob(&b)? {
                out.insert(b);
            }
        }
        Ok(out)
    }

    /// The blobs of linked list `root` of header `h` this node holds (keyed by `h`'s
    /// `list_secret`).
    pub(crate) fn tree_blobs(&mut self, root: &Link, h: &osis_commit::Header, out: &mut BTreeSet<BlobId>) -> Result<()> {
        struct Rec<'e> {
            e: &'e mut Engine,
            seen: Vec<BlobId>,
        }
        impl osis_commit::BlobSource for Rec<'_> {
            fn get(&mut self, link: &Link) -> std::result::Result<Vec<u8>, osis_commit::Error> {
                self.seen.push(link.blob);
                let blob = self.e.blob(&link.blob).map_err(|_| osis_commit::Error::Missing)?.ok_or(osis_commit::Error::Missing)?;
                let (_, pt) = osis_blob::open(&blob, &osis_crypto::Secret32::from_bytes(link.key)).map_err(|_| osis_commit::Error::Corrupt)?;
                Ok(pt)
            }
        }
        let Some(dedup) = self.core.dedup(&h.author) else { return Ok(()) };
        let key = h.list_secret(&dedup);
        let mut r = Rec { e: self, seen: Vec::new() };
        let _ = osis_commit::read_list(root, &key, &mut r, osis_commit::MAX_LIST_BYTES);
        out.extend(r.seen);
        Ok(())
    }
}
