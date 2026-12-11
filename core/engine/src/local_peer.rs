//! `LocalPeer`: engines exchanging commits directly, with no units or peers. Each engine has its own `MemoryBackend`, `ManualClock` and
//! seeded rng; delivery is explicit and order is the caller's. `Package` is plaintext (a test of
//! what arrives regardless of keys), its parts noted opened under the receiver's newest current
//! read epoch of their thing as if sealed so (`Engine::note_delivered`); `SealedPackage` is what a
//! unit carries: each body sealed and wrapped under its things' read secrets as node-sync
//! places it, opened only with the read secrets the receiver holds.

use crate::engine::{Config, Engine};
use crate::error::Result;
use crate::events::Event;
use crate::{Ingested, Mutation};
use osis_base::{BlobId, Clock, CommitId, Link, ManualClock, Tid, Time};
use crate::engine::Kept;
use osis_commit::CommitBlob;
use osis_crypto::SeededRng;
use osis_store::{MemoryBackend, MemoryRoot};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

/// A commit as it travels: its plaintext blob and the blobs it references.
#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub id: CommitId,
    pub bytes: Vec<u8>,
    pub blobs: Vec<(BlobId, Vec<u8>)>,
}

/// A commit as units carry it (spec/sync-store.md §1-§3): its one sealed blob with a wrap under
/// each thing among its parts, and the blobs the commit references (already sealed
/// under link keys). Readers the sender holds no current read secret for get no wrap.
#[derive(Clone, Debug)]
pub struct SealedPackage {
    pub id: CommitId,
    pub entries: Vec<SealedEntry>,
    pub blobs: Vec<(BlobId, Vec<u8>)>,
}

/// The sealed blob with its wraps: per thing among the commit's parts, the wrap under
/// that thing's read secret (as a unit of it would carry it).
#[derive(Clone, Debug)]
pub struct SealedEntry {
    pub id: BlobId,
    pub blob: Vec<u8>,
    pub wraps: Vec<(osis_base::Tid, [u8; osis_crypto::WRAP_LEN])>,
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
    bytes: Vec<u8>,
    /// `bytes` decoded, once.
    blob: Arc<CommitBlob>,
    blobs: Vec<(BlobId, Vec<u8>)>,
    pub commit: CommitId,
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

/// The units a node syncs, each with how it holds it (`Engine::sync_set`): what sources send it
/// (`Engine::sent_parts`, `Engine::sent_records`).
pub type Synced = BTreeMap<crate::sync::Unit, crate::sync::Holding>;

/// `Synced` as a memo key.
type SyncedKey = Vec<(crate::sync::Unit, crate::sync::Holding)>;

/// The units node `e` syncs (`Synced`).
pub fn synced_by(e: &mut Engine) -> Result<Synced> {
    Ok(e.sync_set()?.ids.clone())
}

/// Node `to` is shown `from`'s node thing's public key record (`Engine::public_key_record`), as a
/// user shows a node it will grant (spec/permissions.md §2 Granting to a thing): its records,
/// then its copies. The harness's route for a node's keys before it holds a role on a thing the
/// other reads.
pub fn show_keys(from: &mut Engine, to: &mut Peer) -> Result<()> {
    let t = from.tid();
    show_thing(from, &t, to)
}

/// `show_keys` for thing `t`: `to` is shown `t`'s public key record as `from` holds it.
pub fn show_thing(from: &mut Engine, t: &Tid, to: &mut Peer) -> Result<()> {
    let certs = from.public_key_record(t)?;
    let records: Vec<osis_base::CreationRecord> = certs.records.iter().filter_map(|x| from.core.created(x).cloned()).collect();
    let mut pks = Vec::new();
    for (id, parts) in &certs.commits {
        pks.extend(from.package_of_parts(id, parts)?);
    }
    to.engine.learn_records(records)?;
    for pk in pks {
        to.receive(&pk.bytes, pk.blobs)?;
    }
    Ok(())
}

/// `from` answers what `to` wants (`Engine::wants`) as node-sync's Found does (spec/sync-opens.md
/// §4 Wanted): each wanted thing whose thing unit `from` syncs, read or as a stub, within an open
/// covering it in the stub class (`open_between`, a sharing point of `Engine::stub_covering`), else
/// where the public holds a role on it (`Engine::answers_head` with nothing proven) at its first
/// sharing point; with `from`'s record chain to that point, the point appended as node-sync's
/// `found` does. A thing found and wanted no more is found no more.
pub fn answer_wants(from: &mut Engine, to: &mut Engine) -> Result<()> {
    let wanted: Vec<Tid> = to.wanted_all().into_iter().filter(|t| to.wants(t)).collect();
    let found: Vec<Tid> = to.core.found.by.keys().copied().collect();
    for t in found {
        if !to.wants(&t) {
            to.set_found(t, None)?;
        }
    }
    for t in wanted {
        if to.core.found.by.get(&t).is_some() {
            continue;
        }
        let s = crate::sync::Unit::thing(t);
        if !from.sync_set()?.ids.get(&s).is_some_and(|h| *h != crate::sync::Holding::Unread) {
            continue;
        }
        let covering = from.stub_covering(&s)?;
        let mut open = None;
        for p in covering.iter() {
            if open_between(from, to, p)? {
                open = Some(*p);
                break;
            }
        }
        let mut chain = from.chain_to_point(&t);
        let first = chain.last().copied().unwrap_or(t);
        let Some(p) = open.or(from.answers_head(&s, &[])?.then_some(first)) else { continue };
        if p != t && !chain.contains(&p) {
            chain.push(p);
        }
        chain.retain(|x| *x != t);
        to.set_found(t, Some(chain))?;
    }
    Ok(())
}

/// Whether sharing point `p` is open between answerer `a` and asker `b` (spec/sync-opens.md §4
/// The rule), as a stand-in for the credentials each shows (the harness plays no sync epochs or
/// claim keys): `a` follows `p` and holds a role on it, the public's counting, by its view, and
/// by that view the public or some holder of a role on `p` that `b` acts for or reaches by its
/// own view holds one too; `b` follows a link or locator naming `p` (spec/links.md §5 Redeeming a
/// locator), or follows `p` and reaches it by its own view. `b` acts for its node and the link
/// keys it holds.
pub fn open_between(a: &mut Engine, b: &mut Engine, p: &Tid) -> Result<bool> {
    let follows = |e: &mut Engine| -> Result<bool> {
        let units = &e.sync_set()?.ids;
        Ok(units.contains_key(&crate::sync::Unit::thing(*p)) || units.contains_key(&crate::sync::Unit::kept(*p)))
    };
    let public = |e: &Engine| e.core.role_now(&Tid::PUBLIC, p).is_some();
    let x = a.tid();
    if !follows(a)? || !(public(a) || a.core.role_now(&x, p).is_some()) {
        return Ok(false);
    }
    let y = b.tid();
    let acts: Vec<Tid> = std::iter::once(y).chain(b.core.followed_links.all().values().flatten().copied()).collect();
    let reaches = |b: &Engine, h: &Tid| acts.iter().any(|m| m == h || b.core.role_now(m, h).is_some());
    let holders = a.core.timelines().roles_now(p, crate::flows::now_ts(&a.core)).0;
    if !public(a) && !holders.keys().any(|h| reaches(b, h)) {
        return Ok(false);
    }
    Ok(b.core.followed_links.link_of(p).is_some() || (follows(b)? && (public(b) || reaches(b, p))))
}

/// Adds the units `more` to `seen`, a unit held as a stub in one and not in the other held so
/// (it sends more); whether `seen` grew.
pub fn join(seen: &mut Synced, more: &Synced) -> bool {
    let mut grew = false;
    for (u, h) in more {
        let was = seen.get(u).copied();
        if was.is_none() || (was == Some(crate::sync::Holding::Stub) && *h != crate::sync::Holding::Stub) {
            seen.insert(*u, *h);
            grew = true;
        }
    }
    grew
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
    pub fn receive(&mut self, bytes: &[u8], blobs: Vec<(BlobId, Vec<u8>)>) -> Result<Ingested> {
        // decoded once for the harness's own bookkeeping (the engine decodes what it ingests)
        let blob = CommitBlob::decode(bytes).ok().map(Arc::new);
        if let Some(b) = &blob {
            self.engine.note_delivered(b);
            self.given.insert(b.id());
        }
        let r = self.engine.ingest(bytes, blobs.clone());
        // a broken engine invariant leaves the commit unreceived and fails node-sync's step: in a
        // test it fails at once, not as a read difference far from its cause (a caller dropping
        // the result would never see it)
        #[allow(clippy::panic)] // a test harness (tests, the simulator): fail loudly
        if let Err(crate::Error::Corrupt(m)) = &r {
            panic!("receiving fails the node: engine invariant broken: {m}");
        }
        if let Some(b) = blob {
            self.note(bytes, b, &blobs, &r);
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
    fn note(&mut self, bytes: &[u8], blob: Arc<CommitBlob>, blobs: &[(BlobId, Vec<u8>)], r: &Result<Ingested>) {
        self.discarded.retain(|d| d.bytes != bytes);
        let Ok(i) = r else { return };
        let id = match i {
            Ingested::Applied(x) | Ingested::Duplicate(x) | Ingested::Pending(x, _) | Ingested::Parked(x) => *x,
        };
        let kept = self.entries.entry(id).or_default();
        if !kept.iter().any(|d| d.bytes == bytes) {
            kept.push(Discarded { bytes: bytes.to_vec(), blob: blob.clone(), blobs: blobs.to_vec(), commit: id, carries: true });
        }
        if self.engine.core.ix.pending.contains_key(&id) {
            self.discarded.push(Discarded { bytes: bytes.to_vec(), blob, blobs: blobs.to_vec(), commit: id, carries: true });
            return;
        }
        if !misses(&self.engine.core, &id, &blob) {
            return;
        }
        self.discards += 1;
        self.discarded.push(Discarded { bytes: bytes.to_vec(), blob, blobs: blobs.to_vec(), commit: id, carries: false });
    }

    fn wake(&mut self) -> Result<()> {
        // each round ingests some of the entries held at the start (an entry kept is one of
        // those), again only after another's ingest moved the engine: at most every entry once
        // after each other's, (e + 1)^2 rounds. At 0 every redelivery panics; at infinity a wake
        // the engine keeps giving for an ingest that moves nothing hangs the test.
        let e = self.discarded.len() as u64;
        let mut guard = osis_base::loop_guard::LoopGuard::new("LocalPeer::wake (redelivering kept carriers and copies)");
        loop {
            self.engine.reexamine()?;
            self.pulled_anew.extend(self.engine.take_pulled_anew());
            let again: BTreeMap<CommitId, u64> = self.engine.redeliver_wanted().into_iter().collect();
            let core = &self.engine.core;
            // a commit named that is neither held nor pending (forgotten to pend again,
            // `apply::atomic::pend_again`): its entries open again, as node-sync's `reopen`
            for c in again.keys() {
                if !core.ix.commits.contains_key(c) && !core.ix.pending.contains_key(c) && !self.discarded.iter().any(|d| d.commit == *c) {
                    self.discarded.extend(self.entries.get(c).into_iter().flatten().cloned());
                }
            }
            // a carrier whose commit pends no more and is not named to deliver again is a copy of
            // a part the applied commit misses, delivered again at a restart, or goes
            self.discarded.retain_mut(|d| {
                if !d.carries || core.ix.pending.contains_key(&d.commit) || again.contains_key(&d.commit) {
                    return true;
                }
                d.carries = false;
                misses(core, &d.commit, &d.blob)
            });
            let due = |d: &Discarded| d.carries && again.contains_key(&d.commit);
            let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.discarded).into_iter().partition(|d| due(d));
            self.discarded = later;
            if now.is_empty() {
                for (c, n) in &again {
                    self.engine.redelivered(c, *n)?;
                }
                return Ok(());
            }
            let ingested: Vec<CommitId> = now.iter().map(|d| d.commit).collect();
            for d in now {
                self.redelivered += u64::from(d.carries);
                self.engine.note_delivered(&d.blob);
                let r = self.engine.ingest(&d.bytes, d.blobs.clone());
                self.note(&d.bytes, d.blob, &d.blobs, &r);
            }
            for (c, n) in &again {
                self.engine.redelivered(c, *n)?;
            }
            guard.round(ingested, || ((e + 1).pow(2), format!("{e} entries kept at the start")));
        }
    }

    /// This node keeps the nodes `who` (a contact, a peer it will grant): a strong to each in its
    /// node root's `holds.0`, so their records stay once received (spec/history.md §12 What a held
    /// thing needs; a strong to a thing it holds no role on enters nothing). One commit; none
    /// when it keeps each already. Whether it wrote.
    pub fn know(&mut self, who: &[osis_base::Tid]) -> Result<bool> {
        let root = self.engine.node_root().ok_or(crate::error::Error::Misuse("no node root"))?;
        let kept: BTreeSet<osis_base::Tid> = self.engine.references_from(&root)?.into_iter().filter(|r| r.kind == osis_base::RefKind::Strong && r.ak.as_str() == "holds.0").map(|r| r.target).collect();
        let mut m = Mutation::new();
        for t in who.iter().filter(|t| **t != self.engine.tid() && !kept.contains(*t)) {
            m.op(root, &osis_schema::core_types::HOLDS, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Add(osis_base::Value::Strong(*t)) })?;
        }
        let wrote = !m.is_empty();
        if wrote {
            self.commit(m)?;
        }
        Ok(wrote)
    }

    /// A fresh node at wall time `t`.
    pub fn new(seed: u64, t: Time) -> Result<Peer> {
        let clock = Arc::new(ManualClock::new(t));
        let (backend, root) = (MemoryBackend::new(), MemoryRoot::new());
        let blob_disk = (MemoryBackend::new(), MemoryRoot::new());
        let c: Arc<dyn Clock> = clock.clone();
        let mut engine = Engine::create(Box::new(backend.clone()), Box::new(root.clone()), blob_area(&blob_disk, seed)?, Config::default(), c, Box::new(SeededRng::from_u64(seed)))?;
        engine.take_pulled_anew();
        let events = engine.subscribe();
        Ok(Peer { engine, clock, backend, root, blob_disk, events, restarts: 0, discarded: Vec::new(), discards: 0, redelivered: 0, pulled_anew: BTreeSet::new(), given: BTreeSet::new(), entries: BTreeMap::new() })
    }

    /// Drops the engine and opens it again over the same durable state.
    pub fn restart(&mut self, seed: u64) -> Result<()> {
        self.restart_with(seed, Config::default())
    }

    /// `restart` under `cfg`.
    pub fn restart_with(&mut self, seed: u64, cfg: Config) -> Result<()> {
        let c: Arc<dyn Clock> = self.clock.clone();
        self.restarts += 1;
        let seed = seed.wrapping_add(self.restarts.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut engine = Engine::open(Box::new(self.backend.clone()), Box::new(self.root.clone()), blob_area(&self.blob_disk, seed)?, cfg, c, Box::new(SeededRng::from_u64(seed)))?;
        self.events = engine.subscribe();
        engine.take_pulled_anew();
        self.engine = engine;
        self.fetch_discarded()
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
        let mut engine = Engine::open(Box::new(backend.clone()), Box::new(root.clone()), blob_area(&blob_disk, seed)?, Config::default(), c, Box::new(SeededRng::from_u64(seed)))?;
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
            if let Err(e) = self.receive(&d.bytes, d.blobs)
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
        Ok(Some((Package { id: *id, bytes, blobs }, record)))
    }

    /// The parts of held commit `id` this node sends a node syncing `synced` (`LocalPeer::
    /// packages_under`): those its bodies under those units hold (`sync_bodies`: closure bodies
    /// and certificate copies, a header-only copy holding none), under a unit held as a stub only
    /// its role entries and its walk's copies (spec/sync-set.md §2 Stubs); `None` with none.
    pub fn sent_parts(&mut self, id: &CommitId, synced: &Synced) -> Result<Option<BTreeSet<usize>>> {
        let bodies = self.sync_bodies(id)?;
        let role = self.header(id).is_some_and(|h| h.kind.is_role()) || self.core.ix.commits.get(id).is_some_and(|m| m.view.purges);
        let mut parts: Option<BTreeSet<usize>> = None;
        for ((s, on), b) in bodies.iter() {
            let Some(held) = synced.get(s) else { continue };
            if *held != crate::sync::Holding::Stub {
                parts.get_or_insert_default().extend(b.parts.iter().copied());
                continue;
            }
            match on {
                Some(copy) if copy.walk => parts.get_or_insert_default().extend(b.parts.iter().copied()),
                Some(_) => {}
                // a role entry, or the role parts and creation records of another: what a stub
                // holder counts (`read_facts_now`)
                None => {
                    let h = self.header(id);
                    let counts = |ai: &usize| role || h.as_ref().and_then(|h| h.aspects.get(*ai)).is_some_and(|a| osis_schema::core_types::under_roles(a.ak.as_str()) || a.ak.as_str() == osis_schema::core_types::CREATED.as_str());
                    let p: BTreeSet<usize> = b.parts.iter().copied().filter(counts).collect();
                    if !p.is_empty() {
                        parts.get_or_insert_default().extend(p);
                    }
                }
            }
        }
        Ok(parts)
    }

    /// The raw creation records this node sends a node syncing `synced`, as record blobs
    /// (`certificate_records`; under a unit held as a stub, those its thing's walk reads).
    pub fn sent_records(&mut self, synced: &Synced) -> Result<Vec<osis_base::CreationRecord>> {
        let mut tids = BTreeSet::new();
        for (s, held) in synced {
            let carried = self.certificate_records(s)?;
            if *held == crate::sync::Holding::Stub {
                let walk = self.core.certified.walk.get(s).cloned();
                tids.extend(carried.iter().filter(|x| walk.as_ref().is_some_and(|w| w.records.contains(x))));
            } else {
                tids.extend(carried.iter().copied());
            }
        }
        Ok(tids.iter().filter_map(|x| self.core.created(x).cloned()).collect())
    }

    /// Held commit `id` holding its parts `parts` alone (`package`; a header alone for none).
    pub fn package_of_parts(&mut self, id: &CommitId, parts: &BTreeSet<usize>) -> Result<Option<Package>> {
        Ok(self.package_with_record(id)?.map(|(pk, b)| holding(&pk, &b, parts)))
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
        Ok(ids.into_iter().filter(|b| self.has_blob(b)).collect())
    }

    /// A held commit sealed as units carry it (`SealedPackage`): its blob framed with a fresh
    /// key (`seal`, one section per reader) and wrapped under `wrap_secret` of each reader,
    /// as node-sync places it; no wrap for a reader whose read role a known departure
    /// leaves uncovered (`LocalPeer::sealed` rotates first, as node-sync's `uncovered` does). `None`: not held, or a reader's current secret not held.
    pub fn seal_package(&mut self, id: &CommitId, rng: &mut dyn osis_crypto::CryptoRngCore) -> Result<Option<SealedPackage>> {
        let Some(pk) = self.package(id)? else { return Ok(None) };
        let Some(b) = self.body(id)? else { return Ok(None) };
        let Some(s) = self.seal(&b, osis_blob::Class::of_marker(self.header(id).and_then(|h| h.ephemeral)), &[], rng)? else { return Ok(None) };
        let mut wraps = Vec::new();
        for a in self.part_things(id) {
            if self.run(|tx| crate::rotation::blocked_roles_of(tx, &tx.core.tid(), &a, crate::rotation::Walk::Log))?.contains(&osis_base::Role::Read) {
                continue;
            }
            let Some(secret) = self.wrap_secret(&a, Some((id, &b.parts)))? else { continue };
            wraps.push((a, osis_crypto::wrap(&secret, &s.id, &s.key, b.order)?));
        }
        Ok(Some(SealedPackage { id: *id, entries: vec![SealedEntry { id: s.id, blob: s.blob, wraps }], blobs: pk.blobs }))
    }

    /// The things of a held commit's parts, distinct, in part order.
    pub fn part_things(&mut self, id: &CommitId) -> Vec<osis_base::Tid> {
        let Some(h) = self.header(id) else { return Vec::new() };
        let mut out = Vec::new();
        for a in &h.aspects {
            let r = a.tid;
            if !out.contains(&r) {
                out.push(r);
            }
        }
        out
    }

    /// Opens what it can of a sealed package with the read secrets held (`opening_secrets_of`,
    /// `unwrap_any`, `open_commit`, as node-sync opens a unit entry) and ingests what opened:
    /// the results, empty when nothing opened (no wrap opened, or no section), with the records
    /// taken from sections of things not held here (`OpenedBlob::records`, taken with the ingest
    /// as `open_entry` does) that were new.
    fn open_package_counted(&mut self, pk: &SealedPackage) -> Result<(Vec<Ingested>, usize)> {
        let mut out = Vec::new();
        let mut learned = 0;
        for e in &pk.entries {
            let Some(key) = e.wraps.iter().find_map(|(a, w)| osis_blob::unwrap_any(self.opening_secrets_of(a).iter(), &e.id, w).map(|x| x.1)) else { continue };
            let o = self.open_commit(&e.blob, &key)?;
            if o.commit.parts.is_empty() {
                learned += self.learn_records(o.records)?;
                continue;
            }
            learned += o.records.iter().filter(|r| self.core.created(&r.tid()).is_none()).count();
            out.push(self.ingest_carrying(&o.plaintext, pk.blobs.clone(), o.records)?);
        }
        Ok((out, learned))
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

/// Engines connected directly.
pub struct LocalPeer {
    pub peers: Vec<Peer>,
    /// Seals `SealedPackage`s (fresh blob keys and salts).
    pub rng: SeededRng,
    memo: SyncMemo,
}

/// What `sync_all` need not do again: each derivation kept while what it read stands.
#[derive(Clone)]
struct SyncMemo {
    /// No peer is told of its grants (`LocalPeer::hold_tells`).
    tells_held: bool,
    /// (receiver, target) of the locators a tell followed (`tell_peer`): let go as sync's
    /// redeemer lets go, once the target is held or no longer granted.
    told: BTreeSet<(usize, Tid)>,
    /// Per commit a sender holds: packaged whole, `None` where it sends none (`package_whole`),
    /// so a move of the sender's engine packages again only the commits whose reads it moved.
    packaged: Kept<CommitId, Option<Arc<Whole>>>,
    /// Per sender: `packaged` of every commit it holds, in (`ts`, ID) order (`whole_of`).
    whole: Kept<(), Arc<Vec<Arc<Whole>>>>,
    /// Per (units synced, commit) of a sender: its whole package holding the parts sent
    /// (`trim`), so a commit is trimmed once per change, not once per receiver.
    trimmed: Kept<(SyncedKey, CommitId), Option<Arc<Sent>>>,
    /// Per units synced of a sender: its packages under them (`sent_of`).
    sent: Kept<SyncedKey, Hashed>,
    /// (receiver, package hash): delivered and came back a duplicate.
    duplicate: HashSet<(usize, u64)>,
    /// Per package hash at a receiver: whether delivering it would bring nothing there
    /// (`apply::brings_nothing`).
    nothing: Kept<u64, bool>,
    /// (receiver, package hash): delivered, then dropped at the end of its pass (whole or some
    /// parts) on things outside the receiver's node closure, needed by nothing held there
    /// (`Engine::settle_needs`), with which of those things something needed then
    /// (`LocalPeer::needed`): offered again only once that moved, as a real node fetches only what
    /// its sync set carries. Without it every pass delivered other accounts' roots again, to
    /// drop them again at its end.
    dropped: HashMap<(usize, u64), BTreeSet<Tid>>,
    /// Per receiver: the packages delivered (not as duplicates) since its last pass end.
    in_pass: HashMap<usize, Vec<(u64, CommitId, Vec<Tid>)>>,
    /// Per thing of a receiver: whether anything held or pending there needs it
    /// (`retention::needed::needs`), asked by every sender.
    needed: Kept<Tid, bool>,
    /// The packages handed out trimmed as a sync sends them, by `shape`: `deliver` takes them in
    /// any order. Under the receiver `package_carried` trimmed for; under `None` those trimmed to
    /// units the test chose (`packages_under`, `trimmed`), for any receiver.
    handed: HashSet<(Option<usize>, u64)>,
}

impl Default for SyncMemo {
    fn default() -> Self {
        SyncMemo {
            tells_held: false,
            told: BTreeSet::new(),
            packaged: Kept::new("peer: package whole"),
            whole: Kept::new("peer: packages whole"),
            trimmed: Kept::new("peer: package trimmed"),
            sent: Kept::new("peer: packages sent"),
            duplicate: HashSet::new(),
            nothing: Kept::new("peer: brings nothing"),
            dropped: HashMap::new(),
            in_pass: HashMap::new(),
            needed: Kept::new("peer: needed"),
            handed: HashSet::new(),
        }
    }
}

/// A package as sent: with a hash of it and the things its commit is on.
type Sent = (Package, u64, Vec<Tid>);

/// A sender's packages (`Sent`).
type Hashed = Arc<Vec<Arc<Sent>>>;

/// A commit a sender holds, packaged whole (`Engine::package_with_record`): its record and the
/// package's hash beside it.
type Whole = (Sent, Arc<CommitBlob>);

/// Every commit engine `e` holds (applied), packaged whole, but those on its node root
/// alone (local: no unit carries them, spec/sync-set.md §1), in (`ts`, ID) order, with each
/// commit's record, hash and things: what `sent_of` trims.
fn whole_of(e: &mut Engine, m: &SyncMemo) -> Result<Arc<Vec<Arc<Whole>>>> {
    e.memo(&m.whole, &(), |e| {
        let mut out = Vec::new();
        for c in e.commit_ids() {
            out.extend(e.memo(&m.packaged, &c, |e| package_whole(e, &c))?);
        }
        Ok(Arc::new(out))
    })
}

/// Commit `c` packaged whole (`whole_of`).
fn package_whole(e: &mut Engine, c: &CommitId) -> Result<Option<Arc<Whole>>> {
    let root = e.node_root();
    if e.header(c).is_some_and(|h| h.aspects.iter().all(|a| Some(a.tid) == root)) {
        return Ok(None);
    }
    let Some((pk, b)) = e.package_with_record(c)? else { return Ok(None) };
    let n = hash_of(&pk);
    let on = b.header.aspects.iter().map(|a| a.tid).collect();
    Ok(Some(Arc::new(((pk, n, on), b))))
}

/// `e`'s packages under `synced`, hashed: each whole package (`whole_of`) holding the parts
/// sent (`Engine::sent_parts`, `trim`).
fn sent_of(e: &mut Engine, m: &SyncMemo, synced: &Synced) -> Result<Hashed> {
    let ids: SyncedKey = synced.iter().map(|(u, h)| (*u, *h)).collect();
    e.memo(&m.sent, &ids, |e| {
        let mut out = Vec::new();
        for w in whole_of(e, m)?.iter() {
            let c = w.0.0.id;
            out.extend(e.memo(&m.trimmed, &(ids.clone(), c), |e| trim(e, m, &c, synced))?);
        }
        Ok(Arc::new(out))
    })
}

/// Commit `c`'s whole package holding the parts `e` sends under `synced`; `None` where it sends
/// none.
fn trim(e: &mut Engine, m: &SyncMemo, c: &CommitId, synced: &Synced) -> Result<Option<Arc<Sent>>> {
    let Some(w) = e.memo(&m.packaged, c, |e| package_whole(e, c))? else { return Ok(None) };
    let ((pk, n, on), b) = &*w;
    let Some(parts) = e.sent_parts(c, synced)? else { return Ok(None) };
    if b.parts.iter().all(|x| parts.contains(&x.ai)) {
        return Ok(Some(Arc::new((pk.clone(), *n, on.clone()))));
    }
    let t = holding(pk, b, &parts);
    let h = hash_of(&t);
    Ok(Some(Arc::new((t, h, on.clone()))))
}

/// A hash of what a package delivers.
fn hash_of(pk: &Package) -> u64 {
    let mut h = DefaultHasher::new();
    (&pk.id, &pk.bytes, &pk.blobs).hash(&mut h);
    h.finish()
}

/// A hash of a package's commit and bytes (its blobs aside): what `SyncMemo::handed` keeps.
fn shape(pk: &Package) -> u64 {
    let mut h = DefaultHasher::new();
    (&pk.id, &pk.bytes).hash(&mut h);
    h.finish()
}

/// `pk` (whose commit is `b`) holding its parts `parts` alone: a header alone for none.
pub(crate) fn holding(pk: &Package, b: &CommitBlob, parts: &BTreeSet<usize>) -> Package {
    let mut out = pk.clone();
    if b.parts.iter().any(|p| !parts.contains(&p.ai)) {
        out.bytes = osis_commit::rewrite(b, |ai| !parts.contains(&ai)).encode();
    }
    out
}

/// An account as the account library arranges it (notes/accounts.md): no rule of core reads
/// it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Account {
    /// A: minted with the node thing as mint admin.
    pub thing: Tid,
    /// A's profile: minted with admin A; read by A's contacts.
    pub profile: Tid,
}

/// Makes an account on `e`, a node acting for none, as `osis-account`'s `Account::make` does, call
/// for call on the engine (an `osis::Write` commits as one `Engine::write`): one write minting A
/// (its mint admin the node) and its profile (its mint admin A), each with its keys, A held by the
/// node root and named its settings thing, the profile held by A; then the dial entries on A and
/// the profile (`Engine::publish_dial_on`). The realm's own aspects (schema/realm.osis), which no
/// core rule reads, are left out. libs/account's `harness_account_is_laid_out_as_the_librarys`
/// holds the two to one commit layout.
pub fn make_account(e: &mut Engine) -> Result<Account> {
    use osis_crdt::{Op, PathOp};
    use osis_schema::core_types as ct;
    let root = e.node_root().ok_or(crate::Error::Misuse("no node root"))?;
    let node = e.tid();
    let mut m = Mutation::new();
    let thing = m.create_actor(e.thing_record(node, None));
    let profile = m.create_actor(e.thing_record(thing, None));
    for (holder, t) in [(root, thing), (thing, profile)] {
        m.op(holder, &ct::HOLDS, PathOp { path: Vec::new(), op: Op::Add(osis_base::Value::Strong(t)) })?;
    }
    m.set(root, &ct::SETTINGS, &osis_base::Weak(thing))?;
    m.act_as(node);
    e.write(m)?;
    e.publish_dial_on(&[thing, profile])?;
    Ok(Account { thing, profile })
}

impl LocalPeer {
    /// `n` fresh nodes, each its own account, seeds derived from `seed`, all at wall time `t`,
    /// each keeping the others' accounts (`of`).
    pub fn new(n: usize, seed: u64, t: Time) -> Result<LocalPeer> {
        let peers = (0..n).map(|i| Peer::new(seed.wrapping_mul(1000).wrapping_add(i as u64), t)).collect::<Result<Vec<_>>>()?;
        LocalPeer::of(peers, seed)
    }

    /// `new` whose nodes each act for an account of their own (`make_account`), each a contact
    /// of every other: each account is granted read on the others' profiles and holds them, as a
    /// contact's redeemed link gives it: the peers and the accounts.
    #[allow(clippy::indexing_slicing)] // i, j < n
    pub fn accounts(n: usize, seed: u64, t: Time) -> Result<(LocalPeer, Vec<osis_base::Tid>)> {
        let mut lp = LocalPeer::new(n, seed, t)?;
        let mut accs = Vec::new();
        for p in lp.peers.iter_mut() {
            accs.push(make_account(&mut p.engine)?);
        }
        let ps: Vec<osis_base::Tid> = accs.iter().map(|a| a.thing).collect();
        // each keeps the others' accounts (`Peer::know`) and is shown their keys, as a contact's
        // link shows them
        for j in 0..n {
            let others: Vec<osis_base::Tid> = ps.iter().copied().filter(|t| *t != ps[j]).collect();
            lp.peers[j].know(&others)?;
            for t in &others {
                lp.show(t, j)?;
            }
        }
        lp.sync_all()?;
        let read = osis_schema::core_types::Grant { role: osis_base::Role::Read, until: None, may_grant: false, retain: false, floor: None };
        for (i, a) in accs.iter().enumerate() {
            for (j, b) in accs.iter().enumerate().filter(|(j, _)| *j != i) {
                lp.peers[i].engine.grant(&a.profile, &b.thing, &read)?;
                let mut m = Mutation::new();
                m.op(b.thing, &osis_schema::core_types::HOLDS, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Add(osis_base::Value::Strong(a.profile)) })?;
                lp.peers[j].commit(m)?;
            }
        }
        lp.sync_all()?;
        Ok((lp, ps))
    }

    /// `n` nodes of one account (notes/accounts.md): peer 0 makes it, each other is paired
    /// in at admin by peer 0 (`pair_into`), then all sync: the peers and the account.
    #[allow(clippy::indexing_slicing)] // peer 0 of n ≥ 1
    pub fn one_account(n: usize, seed: u64, t: Time) -> Result<(LocalPeer, Account)> {
        let mut peers = (0..n).map(|i| Peer::new(seed.wrapping_mul(1000).wrapping_add(i as u64), t)).collect::<Result<Vec<_>>>()?;
        let rest = peers.split_off(1);
        let mut lp = LocalPeer::apart(peers, seed);
        let acc = make_account(&mut lp.peers[0].engine)?;
        for mut p in rest {
            lp.pair_into(0, &mut p)?;
            lp.peers.push(p);
        }
        lp.sync_all()?;
        Ok((lp, acc))
    }

    /// Adds a fresh node (seeded `seed`) acting for an account of its own, as a contact's node:
    /// it and every other peer hold each other's accounts' commits and a strong to each account.
    /// Its index and account.
    #[allow(clippy::indexing_slicing)] // indices of the net
    pub fn add_account(&mut self, seed: u64) -> Result<(usize, Account)> {
        let t = self.peers.first().map_or(Time(0), |p| p.engine.wall());
        let mut p = Peer::new(seed, t)?;
        let acc = make_account(&mut p.engine)?;
        self.peers.push(p);
        let n = self.peers.len() - 1;
        let accounts: Vec<Option<osis_base::Tid>> = self.peers.iter_mut().map(|p| p.engine.settings_thing()).collect::<Result<_>>()?;
        let others: Vec<osis_base::Tid> = accounts.iter().take(n).flatten().copied().collect();
        self.peers[n].know(&others)?;
        for t in &others {
            self.show(t, n)?;
        }
        for i in 0..n {
            self.peers[i].know(&[acc.thing])?;
            self.show(&acc.thing, i)?;
        }
        self.sync_all()?;
        Ok((n, acc))
    }

    /// Pairs fresh node `p` into peer `by`'s account at admin (notes/accounts.md Pairing):
    /// `p` shows its node thing's public key record, `by` writes the grant and hands over A's
    /// locator, which `p` redeems (following A) as it takes the pairing. The account's things reach `p` by sync after.
    #[allow(clippy::indexing_slicing)] // test harness: a peer index past the net panics
    pub fn pair_into(&mut self, by: usize, p: &mut Peer) -> Result<osis_base::Tid> {
        let a = self.peers[by].engine.settings_thing()?.ok_or(crate::error::Error::Misuse("the pairer acts for no account"))?;
        let (node, keys) = (p.engine.tid(), p.engine.node_keys()?);
        self.peers[by].engine.pair(&a, &node, &keys, osis_base::Role::Admin)?;
        // `by` hands over A's locator, which `p` redeems for its node root
        let link = self.peers[by].engine.locator(&a, Vec::new())?.ok_or(crate::error::Error::Misuse("the account has no unit"))?;
        p.engine.follow_locator(&link)?;
        p.engine.take_pairing(&a)?;
        Ok(a)
    }

    /// `new` whose accounts have met no other: none keeps another's chain.
    pub fn new_apart(n: usize, seed: u64, t: Time) -> Result<LocalPeer> {
        let peers = (0..n).map(|i| Peer::new(seed.wrapping_mul(1000).wrapping_add(i as u64), t)).collect::<Result<Vec<_>>>()?;
        Ok(LocalPeer::apart(peers, seed))
    }

    /// Every peer keeps every other peer (`Peer::know`) and is told of what it is granted
    /// (`tell_grants`): whether any peer wrote.
    pub fn know_all(&mut self) -> Result<bool> {
        let all: Vec<osis_base::Tid> = self.peers.iter().map(|p| p.engine.tid()).collect();
        let mut wrote = false;
        for p in self.peers.iter_mut() {
            wrote |= p.know(&all)?;
        }
        Ok(self.tell_grants()? || wrote)
    }

    /// Peer `to` is shown peer `from`'s node thing's public key record (`show_keys`).
    pub fn show_keys(&mut self, from: usize, to: usize) -> Result<()> {
        let (lo, hi) = (from.min(to), from.max(to));
        let (x, y) = self.peers.split_at_mut(hi);
        let (Some(a), Some(b)) = (x.get_mut(lo), y.first_mut()) else { return Ok(()) };
        let (f, p) = if from < to { (a, b) } else { (b, a) };
        show_keys(&mut f.engine, p)
    }

    /// Peer `to` is shown `from`'s keys (`show_keys`) where it holds no record of `from`'s node:
    /// two peers syncing are shown each other's keys once.
    pub fn meet_keys(&mut self, from: usize, to: usize) -> Result<()> {
        let node = self.peers.get(from).map(|p| p.engine.tid());
        if node.is_some_and(|n| self.peers.get(to).is_some_and(|p| p.engine.core.created(&n).is_none())) {
            self.show_keys(from, to)?;
        }
        Ok(())
    }

    /// Peer `to` is shown thing `t`'s public key record (`show_thing`) by the first other peer
    /// holding `t`.
    pub fn show(&mut self, t: &Tid, to: usize) -> Result<()> {
        let Some(from) = (0..self.peers.len()).find(|j| *j != to && self.peers.get(*j).is_some_and(|p| p.engine.closure_holds(t))) else { return Ok(()) };
        let (lo, hi) = (from.min(to), from.max(to));
        let (x, y) = self.peers.split_at_mut(hi);
        let (Some(a), Some(b)) = (x.get_mut(lo), y.first_mut()) else { return Ok(()) };
        let (f, p) = if from < to { (a, b) } else { (b, a) };
        show_thing(&mut f.engine, t, p)
    }

    /// Node `p` is told of `t` by peer `by` (a grantee handed `by`'s locator of `t`): it follows
    /// the locator, so the units it syncs carry `t` (spec/links.md §5 Redeeming a locator).
    #[allow(clippy::panic, clippy::indexing_slicing)] // test harness: a peer index past the net panics
    pub fn tell(&mut self, by: usize, p: &mut Peer, t: Tid) {
        let link = self.peers[by].engine.locator(&t, Vec::new()).ok().flatten().unwrap_or_else(|| panic!("no locator of {t:?} at peer {by}"));
        p.engine.follow_locator(&link).unwrap_or_else(|e| panic!("follow {t:?}: {e}"));
    }

    /// Each peer is told of the grants made to it (`tell_peer`). Whether any peer wrote.
    pub fn tell_grants(&mut self) -> Result<bool> {
        let mut wrote = false;
        for j in 0..self.peers.len() {
            wrote |= self.tell_peer(j)?;
        }
        Ok(wrote)
    }

    /// Peer `j` is told of each grant another peer holds to its node thing or account on a thing
    /// its node closure does not hold, as a grantee is handed a locator (spec/permissions.md §2.5:
    /// core tells no grantee; the harness stands in for the telling): it follows the granter's
    /// locator of the thing and refers to it by a weak from its node root, holding its stub until
    /// it holds the thing (a strong). Whether it wrote.
    #[allow(clippy::indexing_slicing)] // indices of the net
    pub fn tell_peer(&mut self, j: usize) -> Result<bool> {
        let me = self.peers[j].engine.tid();
        let holders: Vec<Tid> = std::iter::once(me).chain(self.peers[j].engine.settings_thing()?).collect();
        let root = self.peers[j].engine.node_root().ok_or(crate::error::Error::Misuse("no node root"))?;
        let referred: BTreeSet<Tid> = self.peers[j].engine.references_from(&root)?.into_iter().filter(|r| r.ak.as_str() == "holds.0").map(|r| r.target).collect();
        let mut m = Mutation::new();
        let mut granted = BTreeSet::new();
        for i in (0..self.peers.len()).filter(|i| *i != j) {
            let e = &self.peers[i].engine;
            let due: BTreeSet<Tid> = holders.iter().flat_map(|h| e.grants_of(h)).filter(|t| !holders.contains(t) && !t.is_public() && e.core.created(t).is_some()).collect();
            for t in due {
                if self.peers[j].engine.closure_holds(&t) {
                    continue;
                }
                granted.insert(t);
                if let Some(link) = self.peers[i].engine.locator(&t, Vec::new())? {
                    // a link already followed for it (one being redeemed) stays as it is
                    if self.peers[j].engine.core.followed_links.get(&link.followed()).is_none() {
                        self.peers[j].engine.follow_locator(&link)?;
                        self.memo.told.insert((j, t));
                    }
                    if !referred.contains(&t) {
                        m.op(root, &osis_schema::core_types::HOLDS, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Add(osis_base::Value::Weak(t)) })?;
                    }
                }
            }
        }
        // a told locator whose target is held or granted no more is let go, as sync's redeemer
        // does (held, or given up at its follow time): it keeps its target meanwhile
        let gone: Vec<Tid> = self.memo.told.iter().filter(|(k, t)| *k == j && !granted.contains(t)).map(|(_, t)| *t).collect();
        for t in gone {
            self.memo.told.remove(&(j, t));
            self.peers[j].engine.unfollow_locator(&t);
        }
        let wrote = !m.is_empty();
        if wrote {
            self.peers[j].commit(m)?;
        }
        Ok(wrote)
    }

    /// `new(n, 0, t)`, a copy of the one built per test process (`cached`): a copy costs about
    /// a hundredth of building the nodes.
    #[allow(clippy::panic)] // test harness: a build that fails fails the test
    pub fn fresh(n: usize, t: Time) -> LocalPeer {
        LocalPeer::cached(&format!("LocalPeer::fresh/{n}/{}", t.0), || (LocalPeer::new(n, 0, t).unwrap_or_else(|e| panic!("{e}")), ())).0
    }

    /// Peers made elsewhere, each keeping the others' accounts (`know_all`; `sync` and
    /// `sync_all` introduce those made later); `seed` seeds the sealing rng.
    pub fn of(peers: Vec<Peer>, seed: u64) -> Result<LocalPeer> {
        let mut lp = LocalPeer::apart(peers, seed);
        lp.know_all()?;
        Ok(lp)
    }

    /// `of` whose peers keep no other's account.
    pub fn apart(peers: Vec<Peer>, seed: u64) -> LocalPeer {
        LocalPeer { peers, rng: SeededRng::from_u64(seed ^ 0x5ea1), memo: SyncMemo::default() }
    }

    /// An exact copy of every peer, the sealing rng and what `sync_all` keeps (`Peer::copy`).
    pub fn copy(&mut self) -> Result<LocalPeer> {
        osis_base::copying::copying(|| {
            let peers = self.peers.iter_mut().map(Peer::copy).collect::<Result<Vec<_>>>()?;
            Ok(LocalPeer { peers, rng: self.rng.test_copy(), memo: self.memo.clone() })
        })
    }

    /// A copy (`copy`) of the peers `build` makes, with what it returned: built once per test
    /// process per `key`, which names the build and every parameter it takes
    /// (`osis_base::copying::cached`).
    #[allow(clippy::panic)] // test harness: a copy that fails fails the test
    pub fn cached<T: Clone + Send + 'static>(key: &str, build: impl FnOnce() -> (LocalPeer, T)) -> (LocalPeer, T) {
        osis_base::copying::cached(key, build, |(lp, t)| (lp.copy().unwrap_or_else(|e| panic!("copy of {key}: {e}")), t.clone()))
    }

    /// `cached` for a world holding peers beside state that is not `Clone` (a property's run):
    /// `copy` copies it whole, its peers by `copy`.
    #[cfg(test)]
    pub(crate) fn cached_world<W: Send + 'static>(key: &str, build: impl FnOnce() -> W, copy: impl FnOnce(&mut W) -> W) -> W {
        osis_base::copying::cached(key, build, copy)
    }

    /// Every other peer holding no role on `t` is granted read on it through the flow by peer
    /// `admin`, an admin of it, and holds it (`hold`): each enters `t` by its strong, at its next
    /// sync.
    #[allow(clippy::panic, clippy::indexing_slicing)] // test harness: a grant that fails fails the test (and a peer index past the net)
    pub fn share(&mut self, admin: usize, t: Tid) {
        for j in (0..self.peers.len()).filter(|j| *j != admin) {
            let who = self.peers[j].engine.tid();
            if self.peers[admin].engine.key_role(&t, &who).is_none() {
                let grant = osis_schema::core_types::Grant { role: osis_base::Role::Read, until: None, may_grant: false, retain: false, floor: None };
                self.peers[admin].engine.grant(&t, &who, &grant).unwrap_or_else(|e| panic!("grant {t:?}: {e}"));
            }
        }
        self.hold(t);
    }

    /// A fresh node with an account of its own (`Peer::new` at peer `admin`'s time, seeded
    /// `seed`, `make_account`) whose account holds `t` and is granted read on it by peer
    /// `admin` through the flow, given the grant's commits alone: it keeps what it is then given
    /// of `t` in any order, as content waits until `t` enters its node closure (spec/commits.md §4
    /// Outside the node closure). Peer `admin` holds the account's keys, given its commits, and
    /// tells it of the grant (`tell_apart`).
    #[allow(clippy::panic, clippy::indexing_slicing)] // test harness: a setup that fails fails the test (and a peer index past the net)
    pub fn fresh_reader(&mut self, admin: usize, t: Tid, seed: u64) -> Peer {
        let mut p = Peer::new(seed, self.peers[admin].engine.wall()).unwrap_or_else(|e| panic!("fresh node: {e}"));
        let acc = make_account(&mut p.engine).unwrap_or_else(|e| panic!("account: {e}"));
        self.take_from(&mut p, admin).unwrap_or_else(|e| panic!("deliver: {e}"));
        show_thing(&mut p.engine, &acc.thing, &mut self.peers[admin]).unwrap_or_else(|e| panic!("show: {e}"));
        let mut m = Mutation::new();
        m.op(acc.thing, &osis_schema::core_types::HOLDS, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Add(osis_base::Value::Strong(t)) }).unwrap_or_else(|e| panic!("hold {t:?}: {e}"));
        p.commit(m).unwrap_or_else(|e| panic!("hold {t:?}: {e}"));
        let who = acc.thing;
        let grant = osis_schema::core_types::Grant { role: osis_base::Role::Read, until: None, may_grant: false, retain: false, floor: None };
        let done = self.peers[admin].engine.grant(&t, &who, &grant).unwrap_or_else(|e| panic!("grant {t:?}: {e}"));
        for c in &done.commits {
            if let Some(pk) = self.peers[admin].engine.package(c).unwrap_or_else(|e| panic!("package: {e}")) {
                p.receive(&pk.bytes, pk.blobs.clone()).unwrap_or_else(|e| panic!("grant to the reader: {e}"));
            }
        }
        self.tell_apart(admin, &mut p).unwrap_or_else(|e| panic!("tell: {e}"));
        p
    }

    /// Peer `i` keeps node `f` (`Peer::know`), given `f`'s commits (`take_from`).
    pub fn meet(&mut self, i: usize, f: &mut Peer) -> Result<()> {
        for _ in 0..2 {
            if let Some(p) = self.peers.get_mut(i) {
                p.know(&[f.engine.tid()])?;
            }
            self.take_from(f, i)?;
        }
        Ok(())
    }

    /// Peer `to` is shown `f`'s keys (`show_keys`: `f`, a node apart, meets it), then takes what
    /// `f` sends it in a sync: each of `f`'s commits holding the parts `f` sends a node syncing
    /// what `to` syncs (`Engine::sent_parts`).
    pub fn take_from(&mut self, f: &mut Peer, to: usize) -> Result<()> {
        if let Some(p) = self.peers.get_mut(to) {
            show_keys(&mut f.engine, p)?;
        }
        let synced = self.synced(to)?;
        for id in f.engine.commit_ids() {
            let Some(parts) = f.engine.sent_parts(&id, &synced)? else { continue };
            if let Some(pk) = f.engine.package_of_parts(&id, &parts)? {
                self.deliver_any(to, &pk)?;
            }
        }
        Ok(())
    }

    /// Peer `i` grants `holder` `grant` on `t` by the flow; where `holder` is no peer's node
    /// thing, a peer writing `holder` refers it to `t` (`refer`): a grant to a plain thing tells
    /// nobody, so its readers find `t` by that reference.
    #[allow(clippy::panic)] // test harness: a grant that fails fails the test
    pub fn grant_through(&mut self, i: usize, t: osis_base::Tid, holder: osis_base::Tid, grant: &osis_schema::core_types::Grant) -> crate::flows::Done {
        let Some(p) = self.peers.get_mut(i) else { panic!("no peer {i}") };
        // only an actor is granted a role (spec/permissions.md §2.5): made one here where this
        // peer may (a node thing is one already)
        if holder != osis_base::Tid::PUBLIC {
            let _ = p.engine.set_actor(&holder, true);
        }
        let done = p.engine.grant(&t, &holder, grant).unwrap_or_else(|e| panic!("grant {t:?}: {e}"));
        if holder != osis_base::Tid::PUBLIC && !self.peers.iter().any(|p| p.engine.tid() == holder) {
            let writer = self.peers.iter_mut().position(|p| p.engine.role_on(&holder).is_ok_and(|r| r >= Some(osis_base::Role::Write)));
            if let Some(j) = writer {
                self.refer(j, holder, t);
            }
        }
        done
    }

    /// Peer `i`, a writer of `h`, adds a strong from `h` to `t`: `h`'s sync unit carries `t`, so a
    /// node reading `h` holds `t` through it (interim (notes/representation.md Build order): was
    /// First entry: a grant to a plain holder tells nobody). A reference finds nothing alone (a
    /// want is answered only within an open, spec/sync-opens.md §4 Wanted), so peer `i` is told
    /// `t` too (`told`); `h`'s other readers find it from `i` within an open of `h`.
    #[allow(clippy::panic)] // test harness: a write that fails fails the test
    pub fn refer(&mut self, i: usize, h: osis_base::Tid, t: osis_base::Tid) {
        let mut m = Mutation::new();
        let op = osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Add(osis_base::Value::Strong(t)) };
        m.op(h, &osis_schema::core_types::HOLDS, op).unwrap_or_else(|e| panic!("refer {t:?}: {e}"));
        let Some(p) = self.peers.get_mut(i) else { panic!("no peer {i}") };
        p.commit(m).unwrap_or_else(|e| panic!("refer {t:?}: {e}"));
        self.told(i, t);
    }

    /// Peer `j` is told of `t` by the first other peer holding it (a user handed its locator): it
    /// follows the locator unless it holds `t` or already follows a link of it (spec/links.md §5
    /// Redeeming a locator).
    #[allow(clippy::panic, clippy::indexing_slicing)] // test harness: a peer index past the net panics
    pub fn told(&mut self, j: usize, t: Tid) {
        if self.peers[j].engine.closure_holds(&t) && self.peers[j].engine.core.created(&t).is_some() {
            return;
        }
        let Some(by) = (0..self.peers.len()).find(|i| *i != j && self.peers[*i].engine.closure_holds(&t) && self.peers[*i].engine.core.created(&t).is_some()) else { return };
        let link = self.peers[by].engine.locator(&t, Vec::new()).ok().flatten().unwrap_or_else(|| panic!("no locator of {t:?} at peer {by}"));
        if self.peers[j].engine.core.followed_links.get(&link.followed()).is_none() {
            self.peers[j].engine.follow_locator(&link).unwrap_or_else(|e| panic!("follow {t:?}: {e}"));
        }
    }

    /// Every peer not holding `t` holds it from its node root (`hold_at`).
    pub fn hold(&mut self, t: Tid) {
        for i in 0..self.peers.len() {
            self.hold_at(i, t);
        }
    }

    /// Peer `i` holds `t` from its node root (`Engine::hold`) unless its node closure does: a
    /// node keeps what it receives only while something it holds needs it, so a peer a test
    /// shares a thing with holds it, as a real node takes only what it holds.
    #[allow(clippy::panic)] // test harness: a hold that fails fails the test
    pub fn hold_at(&mut self, i: usize, t: Tid) {
        if let Some(p) = self.peers.get_mut(i).filter(|p| !p.engine.closure_holds(&t)) {
            p.engine.hold(osis_base::Strong(t)).unwrap_or_else(|e| panic!("hold {t:?}: {e}"));
        }
    }

    pub fn peer(&mut self, i: usize) -> Option<&mut Peer> {
        self.peers.get_mut(i)
    }

    /// The IDs of the commits `from` holds (applied) but those on its node root alone: what its
    /// syncs may send (`packages_for`).
    pub fn commit_ids(&self, from: usize) -> BTreeSet<CommitId> {
        let Some(p) = self.peers.get(from) else { return BTreeSet::new() };
        let root = p.engine.node_root();
        p.engine.commit_ids().into_iter().filter(|id| !p.engine.header(id).is_some_and(|h| h.aspects.iter().all(|a| Some(a.tid) == root))).collect()
    }

    /// What `from` sends a node syncing `t`'s units (as `from` holds them) alone:
    /// `packages_under` them.
    pub fn packages_of(&mut self, from: usize, t: &Tid) -> Result<Vec<Package>> {
        let Some(p) = self.peers.get_mut(from) else { return Ok(Vec::new()) };
        let synced: Synced = p.engine.carrying(t)?.into_iter().map(|u| (u, crate::sync::Holding::Read)).collect();
        self.packages_under(from, &synced)
    }

    /// What `from` sends peer `to` in a sync: `packages_under` the units `to` syncs.
    pub fn packages_for(&mut self, from: usize, to: usize) -> Result<Vec<Package>> {
        let synced = self.synced(to)?;
        self.packages_under(from, &synced)
    }

    /// What `from` sends peer `to` once `to` syncs what a sync from `from` brings it to sync (its
    /// sync set after `sync`, on a copy of the world: a grant or rotation it takes moves its sync
    /// IDs): `packages_under` those, for a test handing them over in its own order (record
    /// blobs: `send_records`).
    pub fn packages_to(&mut self, from: usize, to: usize) -> Result<Vec<Package>> {
        let mut c = self.copy()?;
        c.sync(from, to)?;
        let synced = c.synced(to)?;
        self.packages_under(from, &synced)
    }

    /// `packages_to` for `to`, a node apart from this net, told of `from`'s grants first
    /// (`tell_apart`): what `from` sends it once it syncs what those packages bring it to sync
    /// (found on a copy of it, handed them again while its sync set grows). `to` has its wants
    /// answered and takes the record blobs `from` sends under those units (`serve_apart`).
    pub fn packages_to_peer(&mut self, from: usize, to: &mut Peer) -> Result<Vec<Package>> {
        self.tell_apart(from, to)?;
        let mut c = to.copy()?;
        let mut seen = Synced::new();
        loop {
            self.serve_apart(from, &mut c)?;
            let synced = synced_by(&mut c.engine)?;
            if !join(&mut seen, &synced) && !seen.is_empty() {
                self.serve_apart(from, to)?;
                if let Some(e) = self.peers.get_mut(from).map(|p| &mut p.engine) {
                    to.engine.learn_records(e.sent_records(&seen)?)?;
                }
                return self.packages_under(from, &seen);
            }
            for p in self.packages_under(from, &seen)?.iter() {
                let _ = c.receive(&p.bytes, p.blobs.clone());
            }
        }
    }

    /// Commit `id` as `from` sends it to peer `to`, `to`'s sync set as it stands
    /// (`packages_under` for that commit alone); `None` where it sends none.
    pub fn package_carried(&mut self, from: usize, to: usize, id: &CommitId) -> Result<Option<Package>> {
        let synced = self.synced(to)?;
        let Some(e) = self.peers.get_mut(from).map(|p| &mut p.engine) else { return Ok(None) };
        let out = match e.sent_parts(id, &synced)? {
            Some(parts) => e.package_of_parts(id, &parts)?,
            None => None,
        };
        self.memo.handed.extend(out.iter().map(|pk| (Some(to), shape(pk))));
        Ok(out)
    }

    /// The units peer `i` syncs (`synced_by`), told of its grants (`tell_unless_held`) and its
    /// wants answered by every other peer first (`answer_wants`): what peers send it.
    pub fn synced(&mut self, i: usize) -> Result<Synced> {
        self.tell_unless_held(i)?;
        for j in (0..self.peers.len()).filter(|j| *j != i) {
            self.answer_wants(j, i)?;
        }
        match self.peers.get_mut(i) {
            Some(p) => synced_by(&mut p.engine),
            None => Ok(Synced::new()),
        }
    }

    /// What `from` sends a node syncing the units `synced`, in `packages` order: each held
    /// commit holding the parts its bodies there hold as `from` sees them (`Engine::sent_parts`,
    /// the rule node-sync's bodies and certificates follow, spec/sync-judgement.md §1-§2); a commit
    /// with none is not sent. Record blobs go apart (`send_records`).
    pub fn packages_under(&mut self, from: usize, synced: &Synced) -> Result<Vec<Package>> {
        let out: Vec<Package> = self.packages_hashed(from, synced)?.iter().map(|s| s.0.clone()).collect();
        self.memo.handed.extend(out.iter().map(|pk| (None, shape(pk))));
        Ok(out)
    }

    /// `pk`, a commit peer `from` holds, holding only the parts it sends a node syncing `synced`
    /// (`Engine::sent_parts`; a header alone where it sends none): a package made earlier, trimmed
    /// as `from` sees it now. As it was where `from` holds no such commit.
    pub fn trimmed(&mut self, from: usize, pk: &Package, synced: &Synced) -> Result<Package> {
        let Some(p) = self.peers.get_mut(from) else { return Ok(pk.clone()) };
        if p.engine.header(&pk.id).is_none() {
            return Ok(pk.clone());
        }
        let parts = p.engine.sent_parts(&pk.id, synced)?.unwrap_or_default();
        let out = holding(pk, &CommitBlob::decode(&pk.bytes)?, &parts);
        self.memo.handed.insert((None, shape(&out)));
        Ok(out)
    }

    /// Delivers to `to` the commits of `from`'s certificates for `t` (`Engine::certificates`),
    /// each holding the parts they name (its excerpt, spec/sync-judgement.md §2 Copies; a header alone
    /// for a header the certificates name alone): what `t`'s unit carries beside its bodies
    /// but its record blobs and mintings. A test handing `to` a
    /// commit on `t` by hand sends this first: a pass end drops what nothing held needs, so a
    /// thing is judged only with its certificates delivered again, as a sync of `t` brings it.
    #[cfg(test)]
    pub(crate) fn send_certificates(&mut self, from: usize, to: usize, t: &Tid) -> Result<()> {
        let Some(p) = self.peers.get_mut(from) else { return Ok(()) };
        let certs = p.engine.certificates(&crate::sync::Unit::thing(*t))?;
        let mut excerpts: BTreeMap<CommitId, BTreeSet<usize>> = certs.commits.clone();
        for id in &certs.headers {
            excerpts.entry(*id).or_default();
        }
        let mut pks = Vec::new();
        for (id, parts) in &excerpts {
            pks.extend(p.engine.package_of_parts(id, parts)?);
        }
        for pk in pks {
            self.deliver(to, &pk)?;
        }
        Ok(())
    }

    /// Peer `i`, an admin of thing `t`, makes `t` an actor: its keysets carry KEM keys from then on
    /// (spec/keys.md §1 Actors, Published KEM keys). A holder other peers seal to, so its user
    /// shows it to every other peer's (`show_thing`): a node grants to a thing only holding its
    /// keys (spec/permissions.md §2 Granting to a thing).
    #[allow(clippy::panic, clippy::indexing_slicing)] // test harness: a setup that fails fails the test
    pub fn sealable(&mut self, i: usize, t: Tid) {
        self.peers[i].engine.set_actor(&t, true).unwrap_or_else(|e| panic!("{t:?} an actor: {e}"));
        for j in (0..self.peers.len()).filter(|j| *j != i) {
            let (lo, hi) = (i.min(j), i.max(j));
            let (x, y) = self.peers.split_at_mut(hi);
            let (a, b) = (&mut x[lo], &mut y[0]);
            let (f, p) = if i < j { (a, b) } else { (b, a) };
            show_thing(&mut f.engine, &t, p).unwrap_or_else(|e| panic!("show {t:?}: {e}"));
        }
    }

    /// Tells peer `to` of its grants (`tell_peer`), unless tells are held (`hold_tells`).
    pub fn tell_unless_held(&mut self, to: usize) -> Result<()> {
        if !self.memo.tells_held && to < self.peers.len() {
            self.tell_peer(to)?;
        }
        Ok(())
    }

    /// Holds every tell back (`on`) or lets them pass again: a test of what a node does with a
    /// grant's commit before it is told of the grant.
    pub fn hold_tells(&mut self, on: bool) {
        self.memo.tells_held = on;
    }

    /// Tells `p`, a peer outside the net, of what `from` granted it: `from`'s locators, followed.
    pub fn tell_apart(&mut self, from: usize, p: &mut Peer) -> Result<()> {
        let holders: Vec<Tid> = std::iter::once(p.engine.tid()).chain(p.engine.settings_thing()?).collect();
        let e = &mut self.peers.get_mut(from).ok_or(crate::error::Error::Misuse("no such peer"))?.engine;
        let due: BTreeSet<Tid> = holders.iter().flat_map(|h| e.grants_of(h)).filter(|t| !holders.contains(t) && !t.is_public() && e.core.created(t).is_some()).collect();
        for t in due {
            if let Some(link) = e.locator(&t, Vec::new())?
                && p.engine.core.followed_links.get(&link.followed()).is_none()
            {
                p.engine.follow_locator(&link)?;
            }
        }
        Ok(())
    }

    /// Delivers one package to peer `to`, after it is told of its grants (`tell_unless_held`).
    /// What it then counts missing waits for `fetch`, as node-sync's ask is a round of its own.
    /// In debug builds it fails unless the package was handed out trimmed (`SyncMemo::handed`) or
    /// another peer holding the commit sends all its parts to a node syncing what `to` syncs
    /// (`carried`): a delivery no sync makes is `deliver_any`'s.
    #[track_caller]
    pub fn deliver(&mut self, to: usize, pk: &Package) -> Result<Ingested> {
        self.tell_unless_held(to)?;
        #[allow(clippy::panic)] // a test harness: a delivery no sync makes fails the test
        if cfg!(debug_assertions) && let Some(why) = osis_base::costs::paused(|| self.carried(to, pk))? {
            panic!("deliver: no peer sends {:?} as given to peer {to} (a sync trims it: `package_carried`; on purpose: `deliver_any`): {why}", pk.id);
        }
        self.deliver_any(to, pk)
    }

    /// `None` where some peer but `to` holding `pk`'s commit sends every part `pk` holds to a
    /// node syncing what `to` syncs (`Engine::sent_parts`); else the parts given and those each
    /// holder sends.
    fn carried(&mut self, to: usize, pk: &Package) -> Result<Option<String>> {
        let s = shape(pk);
        if self.memo.handed.contains(&(Some(to), s)) || self.memo.handed.contains(&(None, s)) {
            return Ok(None);
        }
        let Ok(b) = CommitBlob::decode(&pk.bytes) else { return Ok(Some("undecodable".into())) };
        let given: BTreeSet<usize> = b.parts.iter().map(|p| p.ai).collect();
        let synced = self.synced(to)?;
        let mut sent_by = Vec::new();
        for from in (0..self.peers.len()).filter(|j| *j != to) {
            let Some(e) = self.peers.get_mut(from).map(|p| &mut p.engine) else { continue };
            if e.header(&pk.id).is_none() {
                continue;
            }
            let sent = e.sent_parts(&pk.id, &synced)?.unwrap_or_default();
            if given.is_subset(&sent) {
                return Ok(None);
            }
            sent_by.push((from, sent));
        }
        Ok(Some(format!("parts {given:?}, sent by holders {sent_by:?}")))
    }

    /// `deliver` unchecked: a package no sync sends as it is (a forged or hand-built commit,
    /// content outside the receiver's node closure on purpose), or one already trimmed as sent.
    pub fn deliver_any(&mut self, to: usize, pk: &Package) -> Result<Ingested> {
        self.tell_unless_held(to)?;
        match self.peers.get_mut(to) {
            Some(p) => p.receive(&pk.bytes, pk.blobs.clone()),
            None => Ok(Ingested::Duplicate(pk.id)),
        }
    }

    /// `from` answers what `to` wants (`answer_wants`).
    fn answer_wants(&mut self, from: usize, to: usize) -> Result<()> {
        let (lo, hi) = (from.min(to), from.max(to));
        let (x, y) = self.peers.split_at_mut(hi);
        let (Some(a), Some(b)) = (x.get_mut(lo), y.first_mut()) else { return Ok(()) };
        let (f, p) = if from < to { (a, b) } else { (b, a) };
        answer_wants(&mut f.engine, &mut p.engine)
    }

    /// `to` takes the record blobs `from` logs under the units `synced` (`Engine::sent_records`);
    /// whether a record was new there.
    pub fn send_records(&mut self, from: usize, to: usize, synced: &Synced) -> Result<bool> {
        let Some(e) = self.peers.get_mut(from).map(|p| &mut p.engine) else { return Ok(false) };
        let records = e.sent_records(synced)?;
        let Some(p) = self.peers.get_mut(to) else { return Ok(false) };
        if records.is_empty() {
            return Ok(false);
        }
        let n = p.engine.learn_records(records)?;
        p.wake()?;
        Ok(n > 0)
    }

    /// `p`, a node apart, has its wants answered by `from` (`answer_wants`), then takes the
    /// record blobs `from` logs under the units it syncs (`send_records`).
    pub fn serve_apart(&mut self, from: usize, p: &mut Peer) -> Result<()> {
        let Some(e) = self.peers.get_mut(from).map(|p| &mut p.engine) else { return Ok(()) };
        answer_wants(e, &mut p.engine)?;
        let synced = synced_by(&mut p.engine)?;
        let records = e.sent_records(&synced)?;
        if !records.is_empty() {
            p.engine.learn_records(records)?;
            p.wake()?;
        }
        Ok(())
    }

    /// Peer `to` fetches what it counts missing, as node-sync asks each source reading a unit
    /// carrying it (spec/sync-judgement.md §4 Asked by ID; a source's row showing the entry
    /// brings an unanswered one): each held commit with a part missing, from every other peer
    /// sending such a part under the units `to` syncs (`Engine::sent_parts`), again while that
    /// moves what counts missing: what a test calls where a node's next round would ask (after
    /// a delivery, a side chosen, an entry let go). `sync` brings the same from its sender.
    pub fn fetch(&mut self, to: usize) -> Result<()> {
        let synced = self.synced(to)?;
        for from in (0..self.peers.len()).filter(|j| *j != to) {
            self.send_records(from, to, &synced)?;
        }
        let Some(p) = self.peers.get_mut(to) else { return Ok(()) };
        let mut want = p.engine.parts_counting_missing();
        let mut guard = osis_base::loop_guard::LoopGuard::new("LocalPeer::fetch (what counts missing)");
        // each round fills a missing part or ends; a part counts missing again only as what
        // decides it moves, at most once per commit held per round
        while !want.is_empty() {
            let synced = self.synced(to)?;
            for (c, parts) in &want {
                for from in (0..self.peers.len()).filter(|j| *j != to) {
                    let Some(e) = self.peers.get_mut(from).map(|p| &mut p.engine) else { continue };
                    let Some(sent) = e.sent_parts(c, &synced)? else { continue };
                    if sent.is_disjoint(parts) {
                        continue;
                    }
                    let Some(pk) = e.package_of_parts(c, &sent)? else { continue };
                    let Some(p) = self.peers.get_mut(to) else { return Ok(()) };
                    let _ = p.receive(&pk.bytes, pk.blobs)?;
                    if !p.engine.core.ix.commits.get(c).is_some_and(|m| m.missing_parts().any(|ai| parts.contains(&ai))) {
                        break;
                    }
                }
            }
            let Some(p) = self.peers.get_mut(to) else { return Ok(()) };
            let now = p.engine.parts_counting_missing();
            if now == want {
                return Ok(());
            }
            let n = p.engine.core.ix.commits.len() as u64;
            guard.round(now.keys().copied().collect::<Vec<_>>(), || (n + 2, format!("{n} commits held")));
            want = now;
        }
        Ok(())
    }

    /// Peer `i`'s role duty as sync's `Life` runs it: for each held thing whose
    /// `Engine::role_duty_due` is true, `Engine::ensure_rotated`. The rotations it wrote.
    pub fn role_duties(&mut self, i: usize) -> Result<Vec<CommitId>> {
        let Some(p) = self.peers.get_mut(i) else { return Ok(Vec::new()) };
        let mut out = Vec::new();
        for a in p.engine.held_things() {
            if p.engine.role_duty_due(&a)? {
                out.extend(p.engine.ensure_rotated(&a)?.0.commits);
            }
        }
        Ok(out)
    }

    /// Commits `from` holds, sealed (`Engine::seal_package`) as they stand: the harness makes no
    /// rotation (sync's role duty does: `role_duties`, which a test calls where a node's step
    /// would run it).
    pub fn sealed(&mut self, from: usize, ids: &[CommitId]) -> Result<Vec<SealedPackage>> {
        let Some(p) = self.peers.get_mut(from) else { return Ok(Vec::new()) };
        let mut out = Vec::new();
        for id in ids {
            if let Some(pk) = p.engine.seal_package(id, &mut self.rng)? {
                out.push(pk);
            }
        }
        Ok(out)
    }

    /// Delivers sealed packages to `to`, all again while a pass applies or learns anything (a
    /// secret one carries opens another; a thing one brings in opens its sections in another, as
    /// the sync store opens a parked entry again, spec/sync-judgement.md §1 Sealed sections); the
    /// IDs of those none of whose bodies opened.
    pub fn deliver_sealed(&mut self, to: usize, pks: &[SealedPackage]) -> Result<Vec<CommitId>> {
        self.tell_unless_held(to)?;
        let Some(p) = self.peers.get_mut(to) else { return Ok(pks.iter().map(|x| x.id).collect()) };
        loop {
            let mut moved = false;
            let mut left = Vec::new();
            for pk in pks {
                let (got, learned) = p.engine.open_package_counted(pk)?;
                moved |= learned > 0 || got.iter().any(|i| matches!(i, Ingested::Applied(_)));
                if got.is_empty() {
                    left.push(pk.id);
                }
            }
            if !moved {
                return Ok(left);
            }
        }
    }

    /// Every peer keeps every other's account (`know_all`), then sends everything `from` holds to
    /// `to` (in `ts` order), but what `to` already took as a duplicate that changed nothing and
    /// still holds whole (`Engine::holds_whole`); a pass, so `to` settles its needs after
    /// (`Engine::settle_needs`).
    pub fn sync(&mut self, from: usize, to: usize) -> Result<()> {
        self.know_all()?;
        self.sync_changed(from, to)?;
        // the pass ended: what it brought that `to` needs nothing of goes
        self.upkeep(to)
    }

    /// `packages_under(from, synced)`, hashed (`sent_of`).
    fn packages_hashed(&mut self, from: usize, synced: &Synced) -> Result<Hashed> {
        let Some(p) = self.peers.get_mut(from) else { return Ok(Arc::default()) };
        sent_of(&mut p.engine, &self.memo, synced)
    }

    /// `sync`; whether any delivery was more than a duplicate. `to` is shown `from`'s keys where
    /// it holds no record of `from`'s node (`show_keys`), and `from` sends what the units
    /// `to` syncs carry (`packages_for`), again under those `to` came to sync meanwhile (a grant
    /// bringing a thing in: its units join in the pass). A package `to` dropped at an earlier
    /// pass end goes only once which of its things `to` needs moved since.
    fn sync_changed(&mut self, from: usize, to: usize) -> Result<bool> {
        self.tell_unless_held(to)?;
        self.meet_keys(from, to)?;
        osis_base::testenv::checkpoint();
        let mut changed = false;
        let mut seen = Synced::new();
        // each round after the first runs once `to` syncs a unit not synced before (or no more
        // as a stub alone): at most two per unit it comes to sync
        loop {
            let synced = self.synced(to)?;
            if !join(&mut seen, &synced) && changed {
                return Ok(changed);
            }
            if !self.sync_under(from, to, &synced)? {
                return Ok(changed);
            }
            changed = true;
        }
    }

    /// One round of `sync_changed`, to a node syncing `synced`. A package `to` dropped at an
    /// earlier pass end goes only once which of its things `to` needs moved since, checked again
    /// after the rest (what arrived may need it: a thing whose record awaits its parent's).
    fn sync_under(&mut self, from: usize, to: usize, synced: &Synced) -> Result<bool> {
        let mut changed = self.send_records(from, to, synced)?;
        let pks = self.packages_hashed(from, synced)?;
        let dropped: Vec<&Sent> = pks.iter().map(|pk| &**pk).filter(|pk| self.memo.dropped.contains_key(&(to, pk.1))).collect();
        let still = self.still_dropped(to, &dropped)?;
        let mut held_back = Vec::new();
        for pk in pks.iter().map(|pk| &**pk) {
            if still.contains(&pk.1) {
                held_back.push(pk);
            } else {
                changed |= self.offer(to, pk)?;
            }
        }
        loop {
            let still = self.still_dropped(to, &held_back)?;
            let (later, now): (Vec<&Sent>, Vec<&Sent>) = held_back.into_iter().partition(|pk| still.contains(&pk.1));
            if now.is_empty() {
                return Ok(changed);
            }
            for pk in now {
                changed |= self.offer(to, pk)?;
            }
            held_back = later;
        }
    }

    /// The hashes of those of `pks` that `to` dropped at a pass end and whose things it needs as
    /// it did then, none of them in its node closure or awaited since (one entering it is fetched again,
    /// spec/sync-judgement.md §4 Dropped bodies).
    fn still_dropped(&mut self, to: usize, pks: &[&Sent]) -> Result<HashSet<u64>> {
        if pks.is_empty() {
            return Ok(HashSet::new());
        }
        let needed = self.needed(to, pks.iter().flat_map(|pk| pk.2.iter()))?;
        let Some(p) = self.peers.get_mut(to) else { return Ok(HashSet::new()) };
        let dropped = &self.memo.dropped;
        // one of its things awaited there goes again: what awaits a record learns it from the
        // record blob a pass fetches first (spec/commits.md §4 Records)
        Ok(pks.iter().filter(|pk| dropped.get(&(to, pk.1)).is_some_and(|was| pk.2.iter().all(|t| needed.contains(t) == was.contains(t) && !p.engine.closure_holds(t) && !crate::apply::awaits_record(&p.engine.core, t)))).map(|pk| pk.1).collect())
    }

    /// Which of `on` anything held or pending at `to` needs (`retention::needed::needs`): a
    /// package on them `to` dropped at a pass end is wanted no more than then while that stands.
    fn needed<'a>(&mut self, to: usize, on: impl IntoIterator<Item = &'a Tid>) -> Result<BTreeSet<Tid>> {
        let on: BTreeSet<Tid> = on.into_iter().copied().collect();
        let Some(p) = self.peers.get_mut(to) else { return Ok(BTreeSet::new()) };
        let mut out = BTreeSet::new();
        for t in on {
            if p.engine.memo(&self.memo.needed, &t, |e| e.read(|tx| Ok(!crate::retention::needed::needs(&mut crate::engine::judge::Judge::of(tx), &t)?.is_empty())))? {
                out.insert(t);
            }
        }
        Ok(out)
    }

    /// Delivers `pk` to `to` but where it came back a duplicate there and would bring nothing
    /// there still; whether it changed anything.
    fn offer(&mut self, to: usize, (pk, hash, on): &Sent) -> Result<bool> {
        let key = (to, *hash);
        // once a duplicate there, never sent again while it would bring nothing: what a sync
        // sends is what the receiver lacks (a body-less part may come back late)
        if self.memo.duplicate.contains(&key) && self.brings_nothing(to, pk, *hash)? {
            return Ok(false);
        }
        let dup = matches!(self.deliver_any(to, pk)?, Ingested::Duplicate(_));
        if dup {
            self.memo.duplicate.insert(key);
        } else {
            self.memo.dropped.remove(&key);
            self.memo.in_pass.entry(to).or_default().push((*hash, pk.id, on.clone()));
        }
        Ok(!dup)
    }

    /// Whether delivering `pk` (hashed `hash`) to `to` would bring nothing there.
    fn brings_nothing(&mut self, to: usize, pk: &Package, hash: u64) -> Result<bool> {
        let Some(p) = self.peers.get_mut(to) else { return Ok(false) };
        let blobs: Vec<BlobId> = pk.blobs.iter().map(|b| b.0).collect();
        p.engine.memo(&self.memo.nothing, &hash, |e| match CommitBlob::decode(&pk.bytes) {
            Ok(b) => e.read(|tx| crate::apply::brings_nothing(tx, &b, &blobs)),
            Err(_) => Ok(false),
        })
    }

    /// Peer `to`'s pass ended (`Engine::settle_needs`): what it delivered that `to` dropped, on
    /// things outside its node closure, is noted (`SyncMemo::dropped`).
    fn upkeep(&mut self, to: usize) -> Result<()> {
        let Some(p) = self.peers.get_mut(to) else { return Ok(()) };
        p.engine.settle_needs()?;
        let gone: Vec<(u64, Vec<Tid>)> = self.memo.in_pass.remove(&to).unwrap_or_default().into_iter().filter(|(_, id, on)| !p.engine.core.ix.pending.contains_key(id) && !p.engine.holds_whole(id) && !on.iter().any(|t| p.engine.closure_holds(t))).map(|(h, _, on)| (h, on)).collect();
        let needed = self.needed(to, gone.iter().flat_map(|(_, on)| on.iter()))?;
        for (hash, on) in gone {
            self.memo.dropped.insert((to, hash), on.into_iter().filter(|t| needed.contains(t)).collect());
        }
        Ok(())
    }

    /// Every peer keeps every other's account (`know_all`), then syncs every ordered pair until a
    /// round changes nothing (at most `n` rounds), then every peer settles its needs
    /// (`Engine::settle_needs`). A round in which every delivery was a duplicate is a fixpoint:
    /// the next would deliver the same packages to the same states.
    pub fn sync_all(&mut self) -> Result<()> {
        let n = self.peers.len();
        for _ in 0..n.max(1) + 1 {
            let mut changed = self.know_all()?;
            for a in 0..n {
                for b in 0..n {
                    if a != b {
                        changed |= self.sync_changed(a, b)?;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        self.settle_needs()
    }

    /// Every peer's passes ended (`Engine::settle_needs`): what they brought that nothing held
    /// needs goes.
    pub fn settle_needs(&mut self) -> Result<()> {
        for i in 0..self.peers.len() {
            self.upkeep(i)?;
        }
        Ok(())
    }

    /// Advances every clock by `ms`.
    pub fn advance(&mut self, ms: u64) {
        for p in &self.peers {
            p.clock.advance(ms);
        }
    }

    /// Every clock moves on by `ms` at each wall reading from now on (`ManualClock::ticking`).
    pub fn ticking(&mut self, ms: u64) {
        for p in &self.peers {
            p.clock.ticking(ms);
        }
    }
}

/// An account's pairing and removal as osis-account arranges them (notes/accounts.md), on
/// the engine, for the harnesses: the library makes the same writes through the `osis` API.
impl Engine {
    /// What a new node shows the pairing node: its node thing's public key record.
    pub fn node_keys(&mut self) -> Result<osis_blob::Certificates> {
        let me = self.core.tid();
        self.holder_keys(&me)
    }

    /// Pairs node thing `node`, shown by `keys` (`node_keys`), into account `a` at `role`: its
    /// grant on A. `Permission` unless this node holds admin on A; `BadInput` unless `keys` show
    /// `node`'s keys. What the new node is handed besides is A's locator (`locator`).
    pub fn pair(&mut self, a: &Tid, node: &Tid, keys: &osis_blob::Certificates, role: osis_base::Role) -> Result<crate::flows::Done> {
        let me = self.core.tid();
        if self.core.role_now(&me, a) != Some(osis_base::Role::Admin) {
            return Err(crate::error::Error::Permission { tid: *a, needs: osis_base::Role::Admin });
        }
        let grant = osis_schema::core_types::Grant { role, until: None, may_grant: false, retain: false, floor: None };
        // the keys and the grant naming their thing are judged together, once the call returns
        let p = self.open_pass();
        let r = self.take_holder_keys(node, keys, None).and_then(|_| self.current_keys(node)).and_then(|k| match k.is_empty() {
            true => Err(crate::error::Error::BadInput("pairing: the keys shown are not the node's")),
            false => self.grant(a, node, &grant),
        });
        self.close_pass(p)?;
        r
    }

    /// Grants `holder`, whose keys were shown by hand (`holder_keys` at its node), `grant` on
    /// `t`, as `osis::Osis::grant_keys` does: the keys and the grant naming their thing are
    /// taken inside one pass, judged together once it returns (spec/history.md §12 Judged at
    /// the end of the pass).
    pub fn grant_shown(&mut self, t: &Tid, holder: &Tid, keys: &osis_blob::Certificates, grant: &osis_schema::core_types::Grant) -> Result<crate::flows::Done> {
        let p = self.open_pass();
        let r = self.take_holder_keys(holder, keys, None).and_then(|_| self.grant(t, holder, grant));
        self.close_pass(p)?;
        r
    }

    /// Holds account `a` by a strong from the node root and names it in `settings^.0`: the new
    /// node's half of pairing beside redeeming A's locator, by which it reaches A.
    pub fn take_pairing(&mut self, a: &Tid) -> Result<crate::flows::Done> {
        let root = self.core.node_root.ok_or(crate::error::Error::Misuse("no node root"))?;
        let mut done = crate::flows::Done::default();
        let mut m = Mutation::new();
        m.op(root, &osis_schema::core_types::HOLDS, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Add(osis_base::Value::Strong(*a)) })?;
        m.set(root, &osis_schema::core_types::SETTINGS, &osis_base::Weak(*a))?;
        done.add(self.commit(m)?);
        Ok(done)
    }

    /// Removes node thing `node` from account `a`: the removal of its grant with A's rotation,
    /// saying erase unless `retain`; then its `dial.0` entries on A and on each of `also` (A's
    /// profile) and its `caps^.0` entry on A. `Permission` unless this node holds admin on A.
    pub fn remove_node(&mut self, a: &Tid, node: &Tid, retain: bool, also: &[Tid]) -> Result<crate::flows::Done> {
        use osis_schema::core_types as ct;
        let me = self.core.tid();
        if self.core.role_now(&me, a) != Some(osis_base::Role::Admin) {
            return Err(crate::error::Error::Permission { tid: *a, needs: osis_base::Role::Admin });
        }
        let mut done = self.lower(a, &crate::flows::Lowering { holder: *node, new: None, retain: Some(retain) })?;
        let key = osis_base::Value::Weak(*node);
        let mut m = Mutation::new();
        for t in std::iter::once(*a).chain(also.iter().copied()) {
            if self.role_on(&t)? >= Some(osis_base::Role::Write) && self.get_typed(&t, &ct::DIAL)?.unwrap_or_default().contains_key(&osis_base::Weak(*node)) {
                m.op(t, &ct::DIAL, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Remove(key.clone()) })?;
            }
        }
        if self.get_typed(a, &ct::CAPS)?.unwrap_or_default().contains_key(&osis_base::Weak(*node)) {
            m.op(*a, &ct::CAPS, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Remove(key) })?;
        }
        if !m.is_empty() {
            done.add(self.commit(m)?);
        }
        Ok(done)
    }
}
