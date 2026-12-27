//! The store per unit (spec/sync-store.md §5-§6, spec/sync-streams.md §3, spec/sync-judgement.md §5 stand
//! state).
//!
//! One store of ciphertext per node for every unit it holds, read and kept in a blind store alike:
//! entries (wrap or filler, stamp), tombstones, blob bytes once per node,
//! the node log with its per-unit index, usage against the caps,
//! and the rows a source's record keeps of what this node logged again
//! there. Ephemeral entries, their tombstones and bytes live in a
//! second store kept in memory (`Inner::ram`), with the same rows and the same rules
//! (`entries`), beside the memory part of the log (`memory`). It is the engine's ciphertext door
//! (`osis_store::CipherStore`, `cipher`): `Store` is a cheap handle over one locked store, held by
//! the engine's door and by `Cx`; the engine locks it only inside its own transactions, sync only
//! between engine calls, so one step never holds both.
//!
//! Every operation is one transaction of the underlying store, so a crash keeps all of its rows
//! or none (an entry and its log event, a removal and its tombstone). Every row change stamps
//! (osis-store `Stamping`; the memory log and feeds their own `Stamps`), so memos may read it. Expiry,
//! tombstone ends and the caps giving way run in `settle`. It decrypts
//! nothing and judges no stamp and no peer: every secret and roster lives above it. It learns which units the node
//! holds, and how, from the engine's sync set, and its caps from the engine's `caps^.0`.

mod cipher;
mod entries;
mod memory;
pub(crate) mod rows;
pub(crate) mod source;
mod follow;

pub use follow::Follow;
pub use follow::blob_bytes;
#[allow(unused_imports)]
pub(crate) use follow::{open_entry, pends};
pub use rows::{Source, Tombstone, Usage};

/// The members a log read serves.
pub trait Members {
    fn has(&self, s: &Unit) -> bool;
    fn is_empty(&self) -> bool;
}

impl Members for BTreeSet<Unit> {
    fn has(&self, s: &Unit) -> bool {
        self.contains(s)
    }
    fn is_empty(&self) -> bool {
        BTreeSet::is_empty(self)
    }
}

use crate::types::{Cursor, Entry, Position, RecordId, Result};
use crate::types::Unit;
use entries::Removal;
use memory::Memory;
use osis_base::format::{MAX_BLOB, TOMBSTONE_LIFETIME_MS};
use osis_base::memo::{Clock, Effects};
use osis_base::{BlobId, Time};
use osis_engine::sync::{Caps, Holding};
use osis_blob::{Class, DeleteItem, Prefix, Stamp};
use osis_proto::Code;
use osis_store::{Ciphertext, LogRead, NodeEvent, Shred, Suspended, Transaction};
use rows::EntryRow;
use osis_store::{R, W};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

/// Bytes an entry counts toward the caps beside its blob, in memory as durably: its row, index
/// rows and log record. Minor consequence: the caps are approximate by this much per entry (0:
/// rows count nothing; infinity: no entry fits).
pub(crate) const ENTRY_OVERHEAD: u64 = 256;
/// Bytes a tombstone counts toward the caps (minor consequence, as `ENTRY_OVERHEAD`).
pub(crate) const TOMB_OVERHEAD: u64 = 128;
/// Rows a sweep or a give-way pass reads at a time (performance switch: each settle round does
/// at most this much per kind and says it acted while more is due).
const PAGE: usize = 256;

/// The record row tags this module owns: a source's stand of "logged again once", and the
/// deletes seen there (spec/sync-judgement.md §5).
use rows::tag::{ROOM_AT, SEEN, STAND};

/// The local policy the caps apply (`caps^.0`, spec/data-model.md §9; spec/sync-store.md §5-§6):
/// every value a resource bound against peers filling this node's store. Each is read from
/// `caps^.0`'s `policy` under its field name; per-thing caps replace `entries` and `bytes`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    /// Entries of one unit kept in a blind store (0: it takes no entry but role entries; infinity: disk).
    pub entries: u64,
    /// Bytes of one unit kept in a blind store: blobs, entry and tombstone overheads.
    pub bytes: u64,
    /// Bytes of every unit kept in a blind store; past it the one using most gives way.
    pub total_bytes: u64,
    /// Ephemeral bytes held in memory per unit kept in a blind store, and in total.
    pub memory_bytes: u64,
    pub memory_total: u64,
}

impl Default for Policy {
    fn default() -> Policy {
        const MIB: u64 = 1024 * 1024;
        Policy {
            entries: 1 << 20,
            bytes: 1024 * MIB,
            total_bytes: 8 * 1024 * MIB,
            memory_bytes: 16 * MIB,
            memory_total: 256 * MIB,
        }
    }
}

impl Policy {
    /// The policy `caps^.0` states, defaults where it names nothing.
    pub fn from_caps(caps: &Caps) -> Policy {
        let d = Policy::default();
        let get = |k: &str, v: u64| caps.policy.get(k).copied().unwrap_or(v);
        Policy {
            entries: get("entries", d.entries),
            bytes: get("bytes", d.bytes),
            total_bytes: get("total_bytes", d.total_bytes),
            memory_bytes: get("memory_bytes", d.memory_bytes),
            memory_total: get("memory_total", d.memory_total),
        }
    }
}

/// A source's stand of "logged again once" for one body (spec/sync-judgement.md §5): the
/// encryption logged again and the ground it was logged at: the body's ground
/// mark (`Engine::body_ground_mark`). Kept in the source's record,
/// durably, until `at` is `TOMBSTONE_LIFETIME` old; toward a peer with no record, in memory
/// while the connection lasts and no longer than that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stand {
    pub at: Time,
    pub logged: BlobId,
    pub ground: u64,
}

impl Stand {
    fn encode(&self) -> Vec<u8> {
        W::new().u64(self.at.0).raw(&self.logged.0).u64(self.ground).take()
    }
    fn decode(v: &[u8]) -> Result<Stand> {
        let mut r = R::new(v);
        Ok(Stand { at: Time(r.u64()?), logged: BlobId(r.array()?), ground: r.u64()? })
    }
}

/// What the operations of one transaction see and change beside its rows.
pub(crate) struct Env<'a> {
    pub now: Time,
    pub holdings: &'a BTreeMap<Unit, Holding>,
    pub caps: &'a Caps,
    pub policy: &'a Policy,
    pub mem: &'a mut Memory,
    /// Bytes used by every unit kept in a blind store; `None` until counted.
    pub total: Option<Total>,
}

/// The usage of every unit kept in a blind store (`Env::total`): its bytes, and of those the bytes no
/// give-way frees.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Total {
    pub bytes: u64,
    pub fixed: u64,
}

impl Total {
    pub(crate) fn add(&mut self, u: &Usage, sign: bool) {
        let op = |x: &mut u64, n: u64| *x = if sign { x.saturating_add(n) } else { x.saturating_sub(n) };
        op(&mut self.bytes, u.bytes);
        op(&mut self.fixed, u.fixed());
    }
}

/// Whether S moving from `was` to `now` moves the class this node syncs it as while held
/// (spec/sync-opens.md §5 Positions): a position counts only under the class it
/// was read under, so S is pulled from the start at every source.
fn class_moved(was: Option<&Holding>, now: Option<&Holding>) -> bool {
    matches!((was, now), (Some(a), Some(b)) if a != b)
}

impl Env<'_> {
    pub(crate) fn holding(&self, s: &Unit) -> Option<Holding> {
        self.holdings.get(s).copied()
    }

    /// The caps of S: its thing's own, else the policy's.
    fn caps_of(&self, s: &Unit) -> (u64, u64) {
        let policy = (self.policy.entries, self.policy.bytes);
        if !self.holdings.contains_key(s) {
            return policy;
        }
        self.caps.things.get(&s.tid).map_or(policy, |c| (c.entries, c.bytes))
    }

    fn total(&mut self, t: &mut Transaction<'_>) -> Result<u64> {
        Ok(self.totals(t)?.bytes)
    }

    fn totals(&mut self, t: &mut Transaction<'_>) -> Result<Total> {
        if let Some(n) = self.total {
            return Ok(n);
        }
        let mut n = Total::default();
        for (s, h) in self.holdings {
            if *h == Holding::Kept {
                n.add(&entries::usage(t, s)?, true);
            }
        }
        self.total = Some(n);
        Ok(n)
    }
}

/// The store's state behind its lock.
pub(crate) struct Inner {
    store: osis_store::Store,
    /// The memory part's rows: ephemeral entries, their tombstones and bytes, the engine's memory
    /// holds. A store over memory whose transactions run in memory mode (rows in its overlay,
    /// never written to its backend), lost at a restart. Not the durable store's own overlay: the
    /// engine's transaction, suspended between its calls, may hold no memory rows, and that
    /// store's node log and records write durably in memory mode too.
    ram: osis_store::Store,
    rng: Box<dyn osis_crypto::NodeRng>,
    /// The engine's transaction, open between its blob calls.
    open: Option<Suspended>,
    now: Time,
    holdings: BTreeMap<Unit, Holding>,
    /// The units of `holdings` by their names on the wire (spec/wire.md §8): a peer naming one
    /// this node does not sync is answered as for a unit not held.
    names: BTreeMap<crate::types::UnitName, Unit>,
    caps: Caps,
    policy: Policy,
    mem: Memory,
    total: Option<Total>,
    /// The units kept in a blind store that are full (spec/sync-streams.md §4 Full): per cap that
    /// refused, what it refused (rows `R/`, loaded at open).
    room: BTreeMap<(Unit, Cap), Refused>,
    /// Each key of `room` followed: whether the cap now has room for that least entry, every
    /// entry it refused expired, or S is no longer kept in a blind store; due only once what that reads
    /// moves (`room_fits`).
    room_fx: Effects<(Unit, Cap), bool>,
    /// The full units ended since the last `room_grew` by their last room mark going
    /// (`unmark`): their rows went then, `room_grew` reports them.
    room_gone: BTreeSet<Unit>,
    /// `now` as read by `room_fits` (an expiry it waits for is a wake, `next_wake`).
    clock: Clock,
    /// A step failed where its caller could not return the failure (`types::OrFail`): no write
    /// commits from then on, and the node is closed (`Store::closed`).
    failed: bool,
}

/// What a cap refused of a unit kept in a blind store (spec/sync-streams.md §4 Full, row `R/`): the
/// bytes the least entry it refused needs under it, and the latest expiry of one (`u64::MAX`:
/// one has none).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Refused {
    need: u64,
    expires: u64,
}

impl Inner {
    /// S kept in a blind store refused an entry needing `need` bytes under `cap` for room, expiring at
    /// `expires`, whose place passes it at each of `from`: S is full, durably, keeping the least
    /// need and the latest expiry that cap refused (`Store::room_grew`), and each of `from` with
    /// no room mark of S gets one standing (an owed one stays owed: its pull from the start shows
    /// the entry again), a record's in the same transaction (a connection's in the memory part).
    fn wait_room(&mut self, s: &Unit, cap: Cap, need: u64, expires: Option<Time>, from: &[Source]) -> Result<()> {
        let expires = expires.map_or(u64::MAX, |t| t.0);
        let r = match self.room.get(&(*s, cap)) {
            Some(r) => Refused { need: r.need.min(need), expires: r.expires.max(expires) },
            None => Refused { need, expires },
        };
        let moved = self.room.get(&(*s, cap)) != Some(&r);
        let mut new = Vec::new();
        for src in from {
            if self.mark(s, *src)?.is_none() {
                new.push(*src);
            }
        }
        if !moved && new.is_empty() {
            return Ok(());
        }
        self.write(|t, _| {
            if moved {
                t.put_local(&room_key(s, cap), &[r.need.to_be_bytes(), r.expires.to_be_bytes()].concat(), Shred::No)?;
            }
            Ok(set_marks(t, s, &new, Some(rows::ROOM_STANDS))?)
        })?;
        self.write_in(true, |t, _| Ok(set_marks(t, s, &new, Some(rows::ROOM_STANDS))?))?;
        if moved {
            self.room.insert((*s, cap), r);
            self.mem.stamps.wrote(&RoomNeed(s, cap), true);
            self.room_fx.want((*s, cap));
        }
        Ok(())
    }

    /// Whether S is full (rows `R/`).
    fn full(&self, s: &Unit) -> bool {
        self.room.range((*s, Cap::Own)..=(*s, Cap::MemoryTotal)).next().is_some()
    }

    /// In one transaction: `f`, then the room marks of S at each of `srcs` go; S full with no
    /// room mark left (none passed what it refused) is full no longer, its `R/` rows going in it
    /// too (spec/sync-streams.md §4 Full), reported at the next `room_grew`. O(S's room marks
    /// read: one).
    fn unmark(&mut self, s: &Unit, srcs: &[Source], f: impl FnOnce(&mut Transaction<'_>) -> std::result::Result<(), osis_store::Error>) -> Result<()> {
        let conns_left = self.read_in(true, |t, _| Ok(source::with_row(t, s, ROOM_AT, b"", usize::MAX)?.iter().any(|c| !srcs.contains(c))))?;
        let full = self.full(s);
        let ended = self.write(|t, _| {
            f(t)?;
            set_marks(t, s, srcs, None)?;
            let ended = full && !conns_left && !source::any_row(t, s, ROOM_AT, b"")?;
            if ended {
                remove_room_rows(t, s)?;
            }
            Ok(ended)
        })?;
        self.write_in(true, |t, _| Ok(set_marks(t, s, srcs, None)?))?;
        if ended {
            self.forget_room(s);
            self.room_gone.insert(*s);
        }
        Ok(())
    }

    /// `src`'s room mark of S (in the source's own part, `source::home`): whether owed; none
    /// where it has none.
    fn mark(&mut self, s: &Unit, src: Source) -> Result<Option<bool>> {
        self.read_in(source::home(src), |t, _| Ok(source::get(t, src, ROOM_AT, s, b"")?.map(|v| v == [rows::ROOM_OWED])))
    }

    /// S full under no cap, in memory (its `R/` rows go with `remove_room_rows`).
    fn forget_room(&mut self, s: &Unit) {
        let keys: Vec<(Unit, Cap)> = self.room.range((*s, Cap::Own)..=(*s, Cap::MemoryTotal)).map(|(k, _)| *k).collect();
        for k in &keys {
            self.room.remove(k);
            self.room_fx.unwant(k);
        }
    }

    /// Runs `f` in a transaction of its own of the durable store, or of the memory part's
    /// (`memory`), and commits it; nothing of it stays on an error, but what it fed or logged in
    /// memory.
    fn write_in<T>(&mut self, memory: bool, f: impl FnOnce(&mut Transaction<'_>, &mut Env<'_>) -> Result<T>) -> Result<T> {
        debug_assert!(memory || self.open.is_none(), "sync wrote inside the engine's transaction");
        self.tx(memory, true, f)
    }

    /// Runs `f` over a transaction of either part that writes nothing (dropped).
    fn read_in<T>(&mut self, memory: bool, f: impl FnOnce(&mut Transaction<'_>, &mut Env<'_>) -> Result<T>) -> Result<T> {
        self.tx(memory, false, f)
    }

    fn tx<T>(&mut self, memory: bool, commit: bool, f: impl FnOnce(&mut Transaction<'_>, &mut Env<'_>) -> Result<T>) -> Result<T> {
        if commit && self.failed {
            return Err(osis_store::Error::Broken.into());
        }
        let Inner { store, ram, rng, now, holdings, caps, policy, mem, total, .. } = self;
        let mut env = Env { now: *now, holdings, caps, policy, mem, total: *total };
        let mut t = if memory { ram.transaction(&mut **rng)? } else { store.transaction(&mut **rng)? };
        t.set_memory(memory);
        
        f(&mut t, &mut env).and_then(|r| {
            if commit {
                t.commit()?;
                *total = env.total;
            }
            Ok(r)
        })
    }

    fn write<T>(&mut self, f: impl FnOnce(&mut Transaction<'_>, &mut Env<'_>) -> Result<T>) -> Result<T> {
        self.write_in(false, f)
    }

    fn read<T>(&mut self, f: impl FnOnce(&mut Transaction<'_>, &mut Env<'_>) -> Result<T>) -> Result<T> {
        self.read_in(false, f)
    }

    /// Entry `b` of S, with whether the memory part holds it.
    fn find(&mut self, s: &Unit, b: &BlobId) -> Result<Option<(bool, EntryRow)>> {
        for memory in [true, false] {
            if let Some(r) = self.read_in(memory, |t, _| entries::get(t, s, b))? {
                return Ok(Some((memory, r)));
            }
        }
        Ok(None)
    }

    /// `f` over each part, the durable store's first, and what each gave.
    fn each<T>(&mut self, mut f: impl FnMut(&mut Transaction<'_>, &mut Env<'_>) -> Result<T>) -> Result<[T; 2]> {
        Ok([self.read_in(false, &mut f)?, self.read_in(true, &mut f)?])
    }

    fn holding(&self, s: &Unit) -> Option<Holding> {
        self.mem.syncs.read(s);
        self.holdings.get(s).copied()
    }
}

/// What a blob's bytes say of it, or the code refusing them.
fn check_blob(bytes: &[u8], b: &BlobId) -> std::result::Result<(Class, Option<Time>), Code> {
    if bytes.len() > MAX_BLOB {
        return Err(Code::TOO_LARGE);
    }
    if osis_blob::blob_id(bytes) != *b {
        return Err(Code::MALFORMED);
    }
    match Prefix::parse(bytes) {
        Ok(p) => Ok((p.class(), p.expiry())),
        // a framing this build does not know: parked, no expiry, no commitments
        Err(osis_blob::Error::UnknownFraming(_)) => Ok((Class::Durable, None)),
        Err(_) => Err(Code::MALFORMED),
    }
}

/// A blob of `class` expiring at `expires` as a store keeps one now, or the code refusing it: a
/// relay-only blob is never held (14), an expired one never taken (7).
fn kept((class, expires): (Class, Option<Time>), now: Time) -> std::result::Result<(Class, Option<Time>), Code> {
    match class {
        Class::Relay => Err(Code::DECLINED),
        _ if expired(expires, now) => Err(Code::EXPIRED),
        _ => Ok((class, expires)),
    }
}

fn expired(at: Option<Time>, now: Time) -> bool {
    at.is_some_and(|t| t.0 <= now.0)
}

/// One node's store.
#[derive(Clone)]
pub struct Store(Arc<Mutex<Inner>>);

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Store")
    }
}

impl Store {
    /// A store over `store`, a part of the file the node's engine is in
    /// (`osis_store::Store::create_parts`).
    pub fn open(store: osis_store::Store, mut rng: Box<dyn osis_crypto::NodeRng>) -> Result<Store> {
        let ram = osis_store::Store::create(Box::new(osis_store::MemoryBackend::new()), Box::new(osis_store::MemoryRoot::new()), osis_store::StoreConfig::default(), &mut *rng)?;
        let mut inner = Inner { store, ram, rng, open: None, now: Time(0), holdings: BTreeMap::new(), names: BTreeMap::new(), caps: Caps::default(), policy: Policy::default(), mem: Memory::default(), total: None, room: BTreeMap::new(), room_fx: Effects::new(ROOM_JUDGED), room_gone: BTreeSet::new(), clock: Clock::default(), failed: false };
        // what it synced before the start (`set_holdings`): `leave` judges each again
        for (k, v) in inner.read(|t, _| Ok(t.scan_local(rows::SYNCS, b"", usize::MAX)?))? {
            let s = rows::tail_sync(&k)?;
            inner.holdings.insert(s, rows::holding_of(&v)?);
            inner.names.insert(s.name(), s);
        }
        // a full S whose room marks were all connections' (in memory) is full no longer
        let room = inner.read(|t, _| room_rows(t))?;
        inner.room = inner.write(|t, _| {
            let mut kept = BTreeMap::new();
            for (k, r) in room {
                if !source::any_row(t, &k.0, ROOM_AT, b"")? {
                    t.remove_local(&room_key(&k.0, k.1), Shred::No)?;
                } else {
                    kept.insert(k, r);
                }
            }
            Ok(kept)
        })?;
        for k in inner.room.keys() {
            inner.room_fx.want(*k);
        }
        Ok(Store(Arc::new(Mutex::new(inner))))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether a durable write failed (`osis_store::Store::closed`), or a step did (`fail`): the
    /// node is closed.
    pub fn closed(&self) -> bool {
        let l = self.lock();
        l.failed || l.store.closed()
    }

    /// A step failed where its caller could not return the failure (`types::OrFail`): no write
    /// commits from now on (`closed`).
    pub(crate) fn fail(&self) {
        self.lock().failed = true;
    }

    /// Transactions of the durable part since the open that changed anything.
    pub fn committed(&self) -> u64 {
        self.lock().store.committed()
    }

    /// The engine's ciphertext door (its `Engine::create`/`open` argument).
    pub fn cipher(&self) -> Arc<dyn Ciphertext> {
        self.0.clone()
    }

    /// Runs `f` in a transaction of the node's store, committed: the door through which the
    /// modules owning other rows of it (peer records: opens, streams; the held-set log) write them,
    /// each beside what makes it true. Not inside an engine call.
    pub fn with_tx<T>(&mut self, f: impl FnOnce(&mut Transaction<'_>) -> std::result::Result<T, osis_store::Error>) -> Result<T> {
        self.lock().write(|t, _| Ok(f(t)?))
    }

    /// Runs `f` over a transaction of the node's store that writes nothing: the door through
    /// which the modules owning other rows of it read them. Not inside an engine call.
    pub fn with_read<T>(&self, f: impl FnOnce(&mut Transaction<'_>) -> std::result::Result<T, osis_store::Error>) -> Result<T> {
        self.lock().read(|t, _| Ok(f(t)?))
    }

    /// `with_tx` in either part (`memory`): the memory part's for a source's memory rows
    /// (`source`).
    pub(crate) fn with_tx_in<T>(&mut self, memory: bool, f: impl FnOnce(&mut Transaction<'_>) -> std::result::Result<T, osis_store::Error>) -> Result<T> {
        self.lock().write_in(memory, |t, _| Ok(f(t)?))
    }

    /// `with_read` in either part (`memory`).
    pub(crate) fn with_read_in<T>(&self, memory: bool, f: impl FnOnce(&mut Transaction<'_>) -> std::result::Result<T, osis_store::Error>) -> Result<T> {
        self.lock().read_in(memory, |t, _| Ok(f(t)?))
    }

    // Holdings and caps

    /// The units this node syncs (spec/sync-set.md §3: the sync set, and each unit that
    /// left it while it waits to stop; `leave` writes them, durably: `h/`): those whose entry moved, each with its
    /// holding now (`None`: no longer synced). A unit moving
    /// between read and kept in a blind store is counted again in the total the caps bound (spec/sync-store.md §5
    /// Caps); only the units whose entry moved stamp. One whose class moved (`class_moved`) is
    /// fetched anew (spec/sync-opens.md §5 Positions), marked durably (`N/`) until
    /// streams moved every source's place of S back to the start (`reset_anew`), so a restart
    /// between still fetches it (`anew_feed`).
    pub fn set_holdings(&mut self, moved: &[(Unit, Option<Holding>)]) -> Result<()> {
        let mut g = self.lock();
        let kept = |h: Option<&Holding>| h == Some(&Holding::Kept);
        let anew: Vec<Unit> = moved.iter().filter(|(s, now)| class_moved(g.holdings.get(s), now.as_ref())).map(|(s, _)| *s).collect();
        let rows: Vec<(Unit, Option<Holding>)> = moved.iter().filter(|(s, now)| g.holdings.get(s) != now.as_ref()).copied().collect();
        if !anew.is_empty() || !rows.is_empty() {
            g.write(|t, _| {
                // S's first sync starts anew, a listing of what it holds now
                for s in &anew {
                    t.put_local(&rows::anew_key(s), rows::ANEW_WHOLE, Shred::No)?;
                    t.remove_local(&rows::first_key(s), Shred::No)?;
                }
                for (s, now) in &rows {
                    match now {
                        Some(h) => {
                            // S's log here starts an incarnation unless one stands (it left and
                            // is held again before its shred): a source's incarnation
                            // (spec/sync-streams.md §3)
                            t.log_began(*s)?;
                            t.put_local(&rows::syncs_key(s), &[rows::holding_byte(*h)], Shred::No)?
                        }
                        None => t.remove_local(&rows::syncs_key(s), Shred::No).map(drop)?,
                    }
                }
                Ok(())
            })?;
        }
        let mut recount = Vec::new();
        for (s, now) in moved {
            let was = g.holdings.get(s).copied();
            if was == *now {
                continue;
            }
            if kept(was.as_ref()) != kept(now.as_ref()) {
                recount.push((*s, kept(now.as_ref())));
            }
            g.mem.syncs.wrote_added(s, true, true);
            // its class moved: what its sources showed it was shown under the old one (raised,
            // what it refused kept in a blind store they show no more), so S is
            // pulled anew (`anew_feed`)
            if class_moved(was.as_ref(), now.as_ref()) {
                g.mem.anew.wrote_added(s, true, true);
            }
            match now {
                Some(h) => {
                    g.names.insert(s.name(), *s);
                    g.holdings.insert(*s, *h)
                }
                None => {
                    g.names.remove(&s.name());
                    g.holdings.remove(s)
                }
            };
        }
        if !recount.is_empty() {
            g.mem.stamps.wrote(&KEPT_FIXED, true);
        }
        if let Some(total) = g.total
            && !recount.is_empty()
        {
            let counted = g.read(|t, _| {
                let mut n = total;
                for (s, now) in &recount {
                    n.add(&entries::usage(t, s)?, *now);
                }
                Ok(n)
            });
            g.total = counted.ok();
        }
        Ok(())
    }

    /// The node's `caps^.0` (`Engine::caps`).
    pub fn set_caps(&mut self, caps: &Caps) {
        let mut g = self.lock();
        g.policy = Policy::from_caps(caps);
        g.caps = caps.clone();
        g.mem.stamps.wrote(&CAPS, true);
    }

    /// How this node syncs S (stamped read).
    pub fn holding(&self, s: &Unit) -> Option<Holding> {
        self.lock().holding(s)
    }

    /// The unit this node syncs named `n` on the wire (spec/wire.md §8), if any: what a peer's
    /// message naming a unit is read as; one not synced here is answered as for a unit not held.
    pub fn unit_named(&self, n: &crate::types::UnitName) -> Option<Unit> {
        self.lock().names.get(n).copied()
    }

    /// How this node syncs S, if it does (stamped read).
    pub fn synced(&self, s: &Unit) -> Option<Holding> {
        let g = self.lock();
        g.mem.syncs.read(s);
        g.holdings.get(s).copied()
    }

    /// The units this node syncs, whole (a stamped read of all of them).
    pub fn syncs(&self) -> BTreeMap<Unit, Holding> {
        let g = self.lock();
        g.mem.syncs.read_all();
        osis_base::costs::count("store: units listed", g.holdings.len() as u64);
        g.holdings.clone()
    }

    /// How many units this node syncs (no stamped read).
    pub fn synced_count(&self) -> usize {
        self.lock().holdings.len()
    }

    /// A cursor over the units whose entry moves from now on (`set_holdings`).
    pub fn syncs_feed(&self) -> osis_base::memo::Feed<Unit> {
        self.lock().mem.syncs.feed()
    }

    // Reads

    pub fn entry(&self, s: &Unit, b: &BlobId) -> Result<Option<Entry>> {
        Ok(self.lock().find(s, b)?.map(|(_, r)| entries::to_entry(*b, &r)))
    }

    /// Every entry of S, durable then ephemeral (stamped reads: memo-safe). O(entries of S).
    pub fn entries(&self, s: &Unit) -> Result<Vec<Entry>> {
        let parts = self.lock().each(|t, _| {
            let mut out = Vec::new();
            for (k, v) in t.scan_local(&[rows::ENTRY, &s.to_bytes()].concat(), b"", usize::MAX)? {
                let (_, b) = rows::tail_ids(&k)?;
                out.push(entries::to_entry(b, &EntryRow::decode(&v, entries::class_of(t))?));
            }
            Ok(out)
        })?;
        Ok(parts.concat())
    }

    /// The length of blob `b` where it is held here, its bytes kept or made by the engine on
    /// demand (`rows::BlobRow`), if it is.
    pub fn blob_len(&self, b: &BlobId) -> Result<Option<u64>> {
        let [d, m] = self.lock().each(|t, _| entries::stored_len(t, b))?;
        Ok(d.or(m))
    }

    /// A reader's cursor over the entries added, removed (reading absent) or whose wrap, stamp
    /// or deposited flag changed from now on (`(S, blob)`, in order).
    pub fn entry_feed(&self) -> osis_base::memo::Feed<(Unit, BlobId)> {
        self.lock().mem.fed.feed()
    }

    /// A cursor over the blobs no entry names any more, from now on (an entry removed, expired or
    /// shredded; one named again since comes too: the reader checks `named`).
    pub fn unnamed_feed(&self) -> osis_base::memo::Feed<BlobId> {
        self.lock().mem.unnamed.feed()
    }

    /// The blobs an entry or tombstone of S names and no entry or tombstone of another unit
    /// does (durable or in memory): what S's shred takes from this node whole (`Engine::shredding`).
    pub fn alone_under(&self, s: &Unit) -> Result<Vec<BlobId>> {
        let mut g = self.lock();
        let [of_d, of_m] = g.each(|t, _| {
            let mut of_s = BTreeSet::new();
            for p in [rows::ENTRY, rows::TOMB] {
                for (k, _) in t.scan_local(&[p, &s.to_bytes()[..]].concat(), b"", usize::MAX)? {
                    of_s.insert(rows::tail_ids(&k)?.1);
                }
            }
            Ok(of_s)
        })?;
        let of_s: BTreeSet<BlobId> = of_d.union(&of_m).copied().collect();
        let [d, m] = g.each(|t, _| {
            let mut alone = BTreeSet::new();
            for b in &of_s {
                if entries::naming(t, b)?.iter().chain(&entries::tombed(t, b)?).all(|x| x == s) {
                    alone.insert(*b);
                }
            }
            Ok(alone)
        })?;
        Ok(d.intersection(&m).copied().collect())
    }

    /// Whether an entry under any unit names blob `b` (durable or in memory).
    pub fn named(&self, b: &BlobId) -> Result<bool> {
        Ok(!self.naming(b)?.is_empty())
    }

    /// Whether some source's stream shows blob `b` present under a unit synced here (its
    /// presence rows, `streams::known`) and serves that unit whole: not one whose rows of it
    /// stand still on a connection up, its deletions untold: S left it there and never joined
    /// again (spec/sync-opens.md §5 Positions). O(the rows showing it).
    pub fn shown_whole(&self, b: &BlobId) -> Result<bool> {
        for m in [true, false] {
            for (s, src) in self.with_read_in(m, |t| source::with_key(t, rows::tag::PRESENT, &b.0))? {
                if self.synced(&s).is_some() && !self.with_read_in(true, |t| source::any_row(t, &s, rows::tag::STILL, &rows::source_bytes(src)))? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// The units whose entries name blob `b` (durable or in memory).
    pub fn naming(&self, b: &BlobId) -> Result<Vec<Unit>> {
        let mut out = self.lock().each(|t, _| entries::naming(t, b))?.concat();
        out.sort();
        out.dedup();
        Ok(out)
    }

    /// The units holding a durable tombstone of blob `b` (each within `TOMBSTONE_LIFETIME`:
    /// the sweep lifts it then).
    pub fn tombstoned_under(&self, b: &BlobId) -> Result<Vec<Unit>> {
        self.lock().read(|t, _| entries::tombed(t, b))
    }

    /// A cursor over the units shredded from now on (`shred`).
    pub fn shred_feed(&self) -> osis_base::memo::Feed<Unit> {
        self.lock().mem.shreds.feed()
    }

    /// A cursor over the units to fetch anew: those whose class moved or owed a pull from the
    /// start at some sources (a room mark owed) whose pull anew is still owed (`N/`, a restart's or a module
    /// restart's before it included), then each one owed from now on (`set_holdings`, `room_grew`,
    /// `refused_may_be_gone`), with whether the marks were
    /// read (a failure: the caller fails its step). O(the marks) to make.
    pub fn anew_feed(&self) -> (osis_base::memo::Feed<Unit>, Result<()>) {
        let mut g = self.lock();
        let feed = g.mem.anew.feed();
        let owed = g.read(|t, _| anew_marks(t)).map(|owed| {
            for s in &owed {
                g.mem.anew.wrote_added(s, true, true);
            }
        });
        (feed, owed)
    }

    /// Blob `b`'s bytes kept here, whoever holds them: never one the engine makes on demand
    /// (`rows::BlobRow`), so read through `blob_bytes`.
    pub fn kept_bytes(&self, b: &BlobId) -> Result<Option<Vec<u8>>> {
        let [d, m] = self.lock().each(|t, _| Ok(t.get_blob(b)?))?;
        Ok(d.or(m))
    }

    pub fn tombstone(&self, s: &Unit, b: &BlobId) -> Result<Option<Tombstone>> {
        let [d, m] = self.lock().each(|t, _| entries::tombstone(t, s, b))?;
        Ok(d.or(m))
    }

    /// What S uses: durable and in memory.
    pub fn usage(&self, s: &Unit) -> Result<(Usage, Usage)> {
        let [d, m] = self.lock().each(|t, _| entries::usage(t, s))?;
        Ok((d, m))
    }

    /// Bytes the memory part's rows and blobs hold, at an estimate of their cost
    /// (`osis_store::Store::memory_held`). O(rows); tests check that rows go.
    #[doc(hidden)]
    pub fn memory_held(&self) -> u64 {
        let g = self.lock();
        g.ram.memory_held()
    }

    // Writes by this node's own judgement

    /// Logs entry `e` under S in this node's own store (a reader's judgement or an own entry),
    /// with `bytes` unless held already; replaces the wrap and flags of one held, and its stamp where
    /// `e` bears one: its caller checked it, and whether a store takes it now (`Engine::stamp_taken`).
    /// Refused: a tombstoned blob ID (never logged again under it), an expired or malformed blob, a
    /// relay-only one (never held).
    pub fn log(&mut self, s: &Unit, e: Entry, bytes: Option<Vec<u8>>) -> Result<Code> {
        let mut g = self.lock();
        let b = e.blob;
        let found = match &bytes {
            Some(v) => check_blob(v, &b),
            None => Ok((e.class, e.expires)),
        };
        let (class, expires) = match found.and_then(|x| kept(x, g.now)) {
            Ok(x) => x,
            Err(c) => return Ok(c),
        };
        let row = EntryRow { wrap: e.wrap, stamp: e.stamp, own: e.own, elsewhere: false, class, expires, size: 0 };
        // a held one keeps its size and record of being held elsewhere, and gains what this copy brings
        let merged = |old: &EntryRow| EntryRow { size: old.size, elsewhere: old.elsewhere, stamp: row.stamp.clone().or_else(|| old.stamp.clone().filter(|_| old.wrap == row.wrap)), own: old.own || row.own, ..row.clone() };
        let memory = class == Class::Ephemeral;
        g.write_in(memory, |t, env| {
            if entries::tombstone(t, s, &b)?.is_some() {
                return Ok(Code::TOMBSTONED);
            }
            let Some(old) = entries::get(t, s, &b)? else {
                let size = match &bytes {
                    Some(v) => Some(v.len() as u64),
                    None => entries::stored_len(t, &b)?,
                };
                // an ephemeral entry is held with its bytes alone (it has no time to wait for them)
                if memory && size.is_none() {
                    return Ok(Code::MALFORMED);
                }
                entries::insert(t, env, s, &b, row.clone(), bytes)?;
                return Ok(Code::OK);
            };
            if let Some(v) = bytes
                && entries::stored_len(t, &b)?.is_none()
            {
                t.put_blob(&b, v)?;
                entries::bytes_arrived(t, env, &b)?;
            }
            let old = entries::get(t, s, &b)?.unwrap_or(old);
            entries::change(t, env, s, &b, &old, merged(&old))?;
            Ok(Code::OK)
        })
    }

    /// Held entry `b` of S gets stamp `stamp` over its wrap, checked by its caller (`log`).
    pub fn set_stamp(&mut self, s: &Unit, b: &BlobId, stamp: Stamp) -> Result<()> {
        let mut g = self.lock();
        let Some((memory, old)) = g.find(s, b)? else { return Ok(()) };
        g.write_in(memory, |t, env| entries::change(t, env, s, b, &old, EntryRow { stamp: Some(stamp), ..old.clone() }))
    }

    /// Drops entry `b` of S by this node's own judgement (spec/sync-judgement.md §4 Own store),
    /// leaving a tombstone with `note` (what the entry was). Whether it was held.
    pub fn drop_entry(&mut self, s: &Unit, b: &BlobId, note: Vec<u8>) -> Result<bool> {
        let mut g = self.lock();
        let tomb = Tombstone { at: g.now, deleted: false, note };
        let memory = g.find(s, b)?.is_some_and(|(m, _)| m);
        g.write_in(memory, |t, env| entries::remove(t, env, s, b, Removal::Tomb(tomb)))
    }

    /// Drops entry `b` of S, judged outside S's required set here, with no tombstone: judged so
    /// wrongly, it is logged or pulled again once required. Whether it was held.
    pub fn unlog_entry(&mut self, s: &Unit, b: &BlobId) -> Result<bool> {
        let mut g = self.lock();
        let Some((memory, _)) = g.find(s, b)? else { return Ok(false) };
        g.write_in(memory, |t, env| entries::remove(t, env, s, b, Removal::Untombed))
    }

    /// Ends S's tombstone of `b` (spec/sync-judgement.md §5: a part counting missing again lifts
    /// this node's own tombstones). Whether there was one.
    pub fn lift_tombstone(&mut self, s: &Unit, b: &BlobId) -> Result<bool> {
        let mut g = self.lock();
        Ok(g.write_in(true, |t, env| entries::lift(t, env, s, b))? | g.write(|t, env| entries::lift(t, env, s, b))?)
    }

    /// Whether a source was recorded holding entry `b` of S (`set_elsewhere`).
    pub fn elsewhere(&self, s: &Unit, b: &BlobId) -> Result<bool> {
        Ok(self.lock().find(s, b)?.is_some_and(|(_, r)| r.elsewhere))
    }

    /// Records that a source holds entry `b` of S (spec/sync-status.md §2: kept while the entry
    /// is), in the entry's row. Nothing for an entry not held.
    pub fn set_elsewhere(&mut self, s: &Unit, b: &BlobId) -> Result<()> {
        let mut g = self.lock();
        let Some((memory, old)) = g.find(s, b)? else { return Ok(()) };
        g.write_in(memory, |t, env| entries::change(t, env, s, b, &old, EntryRow { elsewhere: true, ..old.clone() }))
    }

    // Writes a peer brings

    /// An entry pulled by a node keeping S in a blind store (spec/sync-store.md §6 Taking an entry), or of a
    /// permissions unit, with its bytes: a role entry, or one whose stamp its caller judged. Refused: S read, or not kept in a blind store and no role entry (14); an
    /// oversized (3) or malformed (2) blob; a relay-only one (14: relay-only rules); its prefix expiry passed
    /// (7); its blob ID tombstoned (6); past S's caps (12) unless a role entry: S full, a room mark at each of
    /// `from` (the sources whose place passes the entry once it settles, `wait_room`).
    pub fn take(&mut self, s: &Unit, e: &Entry, bytes: Vec<u8>, from: &[Source]) -> Result<Code> {
        let mut g = self.lock();
        // a permissions unit, and a wanted thing's: role entries alone, which any node holding the unit is served
        if !matches!(g.holding(s), Some(Holding::Kept)) && !(matches!(g.holding(s), Some(Holding::Wanted | Holding::Open)) && e.role()) {
            return Ok(Code::DECLINED);
        }
        let b = e.blob;
        let (class, expires) = match check_blob(&bytes, &b).and_then(|x| kept(x, g.now)) {
            Ok(x) => x,
            Err(c) => return Ok(c),
        };
        let size = bytes.len() as u64;
        let row = EntryRow { wrap: e.wrap, stamp: e.stamp.clone(), own: false, elsewhere: false, class, expires, size: 0 };
        let short = g.write_in(class == Class::Ephemeral, |t, env| {
            if entries::tombstone(t, s, &b)?.is_some() {
                return Ok(Ok(Code::TOMBSTONED));
            }
            if entries::get(t, s, &b)?.is_some() {
                return Ok(Ok(Code::OK));
            }
            let need = size + ENTRY_OVERHEAD;
            if !row.role() && let Some(cap) = make_room(t, env, s, need)? {
                return Ok(Err((cap, need)));
            }
            entries::insert(t, env, s, &b, row, Some(bytes))?;
            Ok(Ok(Code::OK))
        })?;
        match short {
            Ok(code) => Ok(code),
            Err((cap, need)) => {
                g.wait_room(s, cap, need, expires, from)?;
                Ok(Code::STORAGE_CAP)
            }
        }
    }

    /// Delete items for S (spec/sync-store.md §6 Delete), each judged alone and answered with the first that
    /// holds: 13 S not held; 14 S read here; 1 where `takes`, the roster's judgement of the item and of the
    /// stamp of the entry it names, refuses it, or the entry is a role entry; 0 otherwise: the entry gone, leaving
    /// a tombstone, or not held, or its blob not bearing the salt the item names.
    pub fn take_delete(&mut self, s: &Unit, items: &[DeleteItem], takes: &mut dyn FnMut(&DeleteItem, Option<&Stamp>) -> bool) -> Result<Vec<Code>> {
        let mut g = self.lock();
        match g.holding(s) {
            None => return Ok(vec![Code::UNKNOWN_UNIT; items.len()]),
            Some(Holding::Read | Holding::Open | Holding::Wanted) => return Ok(vec![Code::DECLINED; items.len()]),
            Some(Holding::Kept) => {}
        }
        let tomb = Removal::Tomb(Tombstone { at: g.now, deleted: true, note: Vec::new() });
        let mut out = Vec::with_capacity(items.len());
        for d in items {
            let held = g.find(s, &d.blob)?;
            if held.as_ref().is_some_and(|(_, r)| r.role()) || !takes(d, held.as_ref().and_then(|(_, r)| r.stamp.as_ref())) {
                out.push(Code::REFUSED);
                continue;
            }
            if let Some((memory, _)) = held {
                g.write_in(memory, |t, env| match bears(t, d)? {
                    true => entries::remove(t, env, s, &d.blob, tomb.clone()),
                    false => Ok(false),
                })?;
            }
            out.push(Code::OK);
        }
        Ok(out)
    }

    // The node log

    /// Up to `max` events of `members` after `from` (from the start with none, or one that names
    /// no position: `whole`), in log order (spec/sync-streams.md §4 Reading). The cursor covers
    /// what was scanned. Costs the events after `from`.
    pub fn read_log(&self, members: &impl Members, from: Option<&Cursor>, max: usize) -> Result<LogRead> {
        self.lock().read(|t, _| {
            let mut out = LogRead { events: Vec::new(), cursor: from.cloned(), whole: false, more: true };
            let mut first = true;
            while out.events.len() < max && out.more {
                let r = t.log_read(out.cursor.as_deref(), max - out.events.len())?;
                if first {
                    out.whole = r.whole;
                    first = false;
                }
                out.events.extend(r.events.into_iter().filter(|e| members.has(&e.event.unit())));
                out.cursor = r.cursor;
                out.more = r.more;
            }
            Ok(out)
        })
    }

    /// Up to `max` events of S alone after `from` (a join: from the start with none). Costs S's
    /// events after `from`, however many other units hold.
    pub fn read_sync(&self, s: &Unit, from: Option<&Cursor>, max: usize) -> Result<LogRead> {
        self.lock().read(|t, _| Ok(t.log_read_sync(s, from.map(Vec::as_slice), max)?))
    }

    /// The memory part of the log of S after counter `after`: each ephemeral entry's latest event
    /// (`true`: present), and the counter read to.
    pub fn read_memory(&self, s: &Unit, after: u64, max: usize) -> (Vec<(u64, BlobId, bool)>, u64) {
        self.lock().mem.events(s, after, max)
    }

    /// The memory log's events after counter `after` (`memory_mark`), each with its unit.
    pub fn memory_since(&self, after: u64) -> Vec<(u64, Unit)> {
        self.lock().mem.since(after)
    }

    /// The memory part's counter: it moves at each ephemeral event of any unit.
    pub fn memory_mark(&self) -> u64 {
        self.lock().mem.next
    }

    /// The position cursor `c` names on this store's history (spec/sync-streams.md §3): none for
    /// one that does not open, is past the log's end or names an incarnation not held there.
    pub fn position(&self, c: &[u8]) -> Result<Option<Position>> {
        self.lock().read(|t, _| Ok(t.log_position(c)?))
    }

    /// A cursor at position `pos` of this store's log (none past its end).
    pub fn cursor_at(&self, pos: Position) -> Result<Option<Cursor>> {
        self.lock().read(|t, _| Ok(t.log_cursor(pos)?))
    }

    /// The position entry `b` of S was first logged at, while the log holds it: what a reader's
    /// reported position says it holds (spec/sync-status.md §2).
    pub fn first_logged(&self, s: &Unit, b: &BlobId) -> Result<Option<Position>> {
        self.lock().read(|t, _| Ok(t.log_entry_first(s, b)?))
    }

    /// The log's last position and its deletion horizon (spec/sync-streams.md §3).
    pub fn log_bounds(&self) -> Result<(Position, Position)> {
        self.lock().read(|t, _| Ok((t.log_end()?, t.log_horizon()?)))
    }

    // Leaving

    /// The units with a usage or a path here (`U/`, `H/`): every one whose store holds
    /// something. O(those); read at a start (spec/sync-set.md §3: what left while the node was
    /// down still holds its rows).
    pub fn held_ids(&self) -> Result<BTreeSet<Unit>> {
        self.lock().read(|t, _| {
            let mut out = BTreeSet::new();
            for (k, _) in t.scan_local(rows::USAGE, b"", usize::MAX)? {
                out.insert(rows::tail_sync(&k)?);
            }
            Ok(out)
        })
    }

    /// Leaving S (spec/sync-set.md §3): every row of S goes, wraps and keys shredded, with S's
    /// log events, its usage, and S in every peer record (the one transaction that stops it).
    pub fn shred(&mut self, s: &Unit) -> Result<()> {
        let mut g = self.lock();
        let empty = |t: &mut Transaction<'_>, env: &mut Env<'_>| -> Result<()> {
            drop_entries(t, env, s)?;
            for (k, _) in t.scan_local(&[rows::TOMB, &s.to_bytes()].concat(), b"", usize::MAX)? {
                let (_, b) = rows::tail_ids(&k)?;
                entries::lift(t, env, s, &b)?;
            }
            let u = entries::usage(t, s)?;
            entries::put_usage(t, env, s, u, Usage::default())
        };
        g.write_in(true, |t, env| {
            empty(t, env)?;
            // every source's memory rows of S
            Ok(source::forget_sync(t, s)?)
        })?;
        g.write(|t, env| {
            empty(t, env)?;
            t.log_forget(*s)?;
            // S's rows in every record go with it (spec/sync-opens.md §5), but opens' member row:
            // it is what shows the record owes its peer S's leaving, and goes in opens' write that makes
            // the record owe it, which a crash after this transaction would otherwise never make
            t.records_forget_unit(s, &[rows::tag::MEMBER])?;
            t.remove_local(&rows::anew_key(s), Shred::No)?;
            t.remove_local(&rows::first_key(s), Shred::No)?;
            remove_room_rows(t, s)
        })?;
        g.forget_room(s);
        g.room_gone.remove(s);
        g.mem.forget(s);
        g.mem.shreds.wrote_added(s, true, true);
        Ok(())
    }

    /// Whether S's first sync here ended (spec/sync-streams.md §5): a source's stream of S stood
    /// at the end of a listing from the start since S was last shredded or raised here. Stamped
    /// (row `F/`).
    pub fn first_synced(&self, s: &Unit) -> Result<bool> {
        self.lock().read(|t, _| Ok(t.get_local(&rows::first_key(s))?.is_some()))
    }

    /// S's first sync here ended: kept until S is shredded or raised (`first_synced`).
    pub fn set_first_synced(&mut self, s: &Unit) -> Result<()> {
        let k = rows::first_key(s);
        let mut g = self.lock();
        if g.read(|t, _| Ok(t.get_local(&k)?.is_some()))? {
            return Ok(());
        }
        g.write(|t, _| {
            t.put_local(&k, &[], Shred::No)?;
            Ok(())
        })
    }

    /// Streams moved the places of S at `srcs` back to the start (`f`, its writes): in one
    /// transaction the `N/` mark goes and so do those sources' room marks (`unmark`: S full with
    /// none left is full no longer).
    pub(crate) fn reset_anew(&mut self, s: &Unit, srcs: &[Source], f: impl FnOnce(&mut Transaction<'_>) -> std::result::Result<(), osis_store::Error>) -> Result<()> {
        self.lock().unmark(s, srcs, |t| {
            f(t)?;
            t.remove_local(&rows::anew_key(s), Shred::No).map(drop)
        })
    }

    /// In `t`: whether S's pull anew is owed at every source (a dropped copy, a raise to read)
    /// rather than only at those whose rows say so (`ANEW_SOME`, or no mark).
    pub(crate) fn anew_everywhere(t: &mut Transaction<'_>, s: &Unit) -> std::result::Result<bool, osis_store::Error> {
        Ok(t.get_local(&rows::anew_key(s))?.is_some_and(|v| v != rows::ANEW_SOME))
    }

    /// The room marks of S (spec/sync-streams.md §4 Full): each source whose place passed an
    /// entry of S refused for room, and whether S is owed a pull from the start there. O(S's
    /// marks).
    pub fn room_marks(&self, s: &Unit) -> Result<Vec<(Source, bool)>> {
        let mut g = self.lock();
        let mut out = Vec::new();
        for memory in [true, false] {
            out.extend(g.read_in(memory, |t, _| {
                let mut v = Vec::new();
                for src in source::with_row(t, s, ROOM_AT, b"", usize::MAX)? {
                    v.push((src, source::get(t, src, ROOM_AT, s, b"")?.as_deref() == Some(&[rows::ROOM_OWED][..])));
                }
                Ok(v)
            })?);
        }
        Ok(out)
    }

    /// Whether S is full: it refused an entry for room that has not grown since, and some
    /// source's room mark of S stands (spec/sync-streams.md §4 Full).
    pub fn waits_room(&self, s: &Unit) -> bool {
        self.lock().full(s)
    }

    /// Each full S that a refusing cap has room for again (`room_fits`: the least entry it
    /// refused fits), or whose refused entries all expired, is full no longer and is fetched
    /// anew at every source with a room mark of S (`end_full`). S no longer kept in a blind store is full
    /// no longer. O(the full keys whose reads moved since the last call: S's usage, the totals a
    /// cap counts, the caps, S's holding, the clock past a latest expiry). The units full no
    /// longer, those whose last room mark went since the last call (`unmark`) included, each not
    /// full again since.
    pub fn room_grew(&mut self) -> Result<Vec<Unit>> {
        let mut g = self.lock();
        let mut fx = std::mem::replace(&mut g.room_fx, Effects::new(ROOM_JUDGED));
        let judged = judge_rooms(&mut g, &mut fx);
        g.room_fx = fx;
        let ended = judged?;
        end_full(&mut g, &ended)?;
        let mut out = std::mem::take(&mut g.room_gone);
        out.extend(ended);
        Ok(out.into_iter().filter(|s| !g.full(s)).collect())
    }

    /// What S refused for room may be gone at `src` (spec/sync-streams.md §4 Full: its stream
    /// showed the deletion of an entry neither held nor tombstoned here outside a listing from
    /// the start): its standing room mark of S becomes owed, and S is marked to be pulled from
    /// the start there (`N/` `ANEW_SOME` over none, the `anew` feed), in one transaction before
    /// that source's place passes what showed it. Nothing where `src` holds no standing mark of
    /// S: a source whose place passed nothing refused shows nothing of it.
    pub fn refused_may_be_gone(&mut self, s: &Unit, src: Source) -> Result<()> {
        let mut g = self.lock();
        if g.mark(s, src)? != Some(false) {
            return Ok(());
        }
        let feed = g.write(|t, env| {
            set_marks(t, s, &[src], Some(rows::ROOM_OWED))?;
            mark_some(t, env, s)
        })?;
        g.write_in(true, |t, _| Ok(set_marks(t, s, &[src], Some(rows::ROOM_OWED))?))?;
        if feed {
            g.mem.anew.wrote_added(s, true, true);
        }
        Ok(())
    }

    /// `src` lists S from the start (spec/sync-streams.md §4 Full): what it shows of S is shown
    /// again, so its room mark of S goes (`unmark`), before any of the listing is judged; what it
    /// refuses again marks it again.
    pub fn listed_from_start(&mut self, s: &Unit, src: Source) -> Result<()> {
        let mut g = self.lock();
        if g.mark(s, src)?.is_none() {
            return Ok(());
        }
        g.unmark(s, &[src], |_| Ok(()))
    }

    /// A source went: a connection closed, or a peer's record was dropped (a lost record is a
    /// first contact): what was kept for it in memory goes, and its room marks.
    pub fn gone(&mut self, src: Source) -> Result<()> {
        let mut g = self.lock();
        // a connection's room marks go with its memory rows: each S they marked is judged again
        let marked = g.read_in(true, |t, _| Ok(source::syncs_under(t, src, ROOM_AT)?))?;
        Self::gone_memory(&mut g, src)?;
        for s in marked {
            g.unmark(&s, &[src], |_| Ok(()))?;
        }
        Ok(())
    }

    /// Writes `f` (opens' rows of the records in use), then drops the records `dropped` (others
    /// of a pair, spec/sync-opens.md §5 One record per pair) and those past `budget` that are not
    /// `in_use` (`osis_store::Transaction::records_evict`), all in one transaction. The records
    /// that went.
    pub fn write_records(&mut self, budget: u64, in_use: &BTreeSet<RecordId>, dropped: &BTreeSet<RecordId>, f: impl FnOnce(&mut Transaction<'_>) -> std::result::Result<(), osis_store::Error>) -> Result<Vec<RecordId>> {
        let mut g = self.lock();
        let evicted = g.write(|t, _| {
            f(t)?;
            let mut evicted = Vec::new();
            for id in dropped {
                if t.record_remove(id)? {
                    evicted.push(*id);
                }
            }
            evicted.extend(t.records_evict(budget, in_use)?);
            Ok(evicted)
        })?;
        for id in &evicted {
            Self::gone_memory(&mut g, Source::Record(*id))?;
        }
        // a record's room marks went with it: each full S is judged again (rare: brute force)
        if !evicted.is_empty() {
            let full: BTreeSet<Unit> = g.room.keys().map(|(s, _)| *s).collect();
            for s in full {
                g.unmark(&s, &[], |_| Ok(()))?;
            }
        }
        Ok(evicted)
    }

    /// The source's memory rows go.
    fn gone_memory(g: &mut Inner, src: Source) -> Result<()> {
        g.write_in(true, |t, _| Ok(source::forget_source(t, src)?))
    }

    // What a source's record keeps for `read` (spec/sync-judgement.md §5)

    /// Writes (or with `None` removes) the row `src` keeps of S in its own part, written at `at`:
    /// it ages out after `TOMBSTONE_LIFETIME` (`settle_at`).
    fn source_put(&mut self, src: Source, s: &Unit, tag: u8, key: &[u8], val: Option<(Time, Vec<u8>)>) -> Result<()> {
        self.lock().write_in(source::home(src), |t, _| {
            match val {
                Some((at, v)) => source::put_aging(t, src, tag, s, key, at, v)?,
                None => source::drop_row(t, src, tag, s, key)?,
            }
            Ok(())
        })
    }

    fn source_get(&self, src: Source, s: &Unit, tag: u8, key: &[u8]) -> Result<Option<Vec<u8>>> {
        self.lock().read_in(source::home(src), |t, _| Ok(source::get(t, src, tag, s, key)?))
    }

    /// The stand of "logged again once" for `body` at `src` (spec/sync-judgement.md §5).
    pub fn stand(&self, src: Source, s: &Unit, body: &[u8]) -> Result<Option<Stand>> {
        self.source_get(src, s, STAND, body)?.map(|v| Stand::decode(&v)).transpose()
    }

    pub fn set_stand(&mut self, src: Source, s: &Unit, body: &[u8], stand: Option<&Stand>) -> Result<()> {
        self.source_put(src, s, STAND, body, stand.map(|x| (x.at, x.encode())))
    }

    /// This node saw entry `b` of S deleted at `src`, now (spec/sync-judgement.md §4 Neither).
    pub fn saw_deleted(&mut self, src: Source, s: &Unit, b: &BlobId) -> Result<()> {
        let now = self.lock().now;
        self.source_put(src, s, SEEN, &b.0, Some((now, now.0.to_be_bytes().to_vec())))?;
        Ok(())
    }

    /// Every delete this node saw at a source within `TOMBSTONE_LIFETIME`, of every source: a
    /// start judges what each showed deleted as what each shows present. O(rows).
    pub fn deletes_seen_all(&self) -> Result<Vec<(Source, Unit, BlobId)>> {
        let rows = self.lock().each(|t, _| Ok(source::tag_rows(t, SEEN)?))?;
        Ok(rows.into_iter().flatten().filter_map(|(src, s, k)| Some((src, s, BlobId(k.try_into().ok()?)))).collect())
    }

    /// Whether this node saw entry `b` of S deleted at `src` within `TOMBSTONE_LIFETIME`.
    pub fn seen_deleted(&self, src: Source, s: &Unit, b: &BlobId) -> Result<bool> {
        Ok(self.source_get(src, s, SEEN, &b.0)?.is_some())
    }

    // Time

    /// Time is `now`: entries past their expiry go (no tombstone, no event), tombstones and the
    /// rows of deletes seen and stands end after `TOMBSTONE_LIFETIME`, deletion events leave the log, and the caps give way if the total
    /// is past them. At most `PAGE` of each a call; whether anything acted.
    pub fn settle_at(&mut self, now: Time) -> Result<bool> {
        let mut g = self.lock();
        g.now = Time(g.now.0.max(now.0));
        let at = g.now.0;
        g.clock.set(at);
        let now = g.now;
        let mut acted = g.mem.sweep(now);
        // in either part: expiries, tombstone ends, a source's aged rows
        let entry_sweep = |t: &mut Transaction<'_>, env: &mut Env<'_>| -> Result<bool> {
            let mut acted = false;
            for (k, _) in due(t, rows::EXPIRY, Some(now.0))? {
                let (s, b) = rows::tail_ids(&k)?;
                t.remove_local(&k, Shred::No)?;
                entries::remove(t, env, &s, &b, Removal::Expired)?;
                acted = true;
            }
            for (k, _) in due(t, rows::TOMB_AT, Some(now.0))? {
                let (s, b) = rows::tail_ids(&k)?;
                t.remove_local(&k, Shred::No)?;
                entries::lift(t, env, &s, &b)?;
                acted = true;
            }
            for (k, _) in due(t, rows::AGING, now.0.checked_sub(TOMBSTONE_LIFETIME_MS))? {
                let at = time_of(&k)?;
                let mut r = R::new(k.get(rows::AGING.len() + 8..).unwrap_or_default());
                let s = Unit::from_bytes(&r.array::<{ osis_blob::UNIT_LEN }>()?).ok_or(crate::types::Error::Store(osis_store::Error::Corrupt("sync store aging row")))?;
                let (tag, key) = (r.u8()?, r.bytes()?.to_vec());
                let src = rows::read_source(&mut r)?;
                t.remove_local(&k, Shred::No)?;
                // a row written again since ages from its new time
                if source::get(t, src, tag, &s, &key)?.is_some_and(|v| v.get(..8) == Some(&at.to_be_bytes()[..])) {
                    source::drop_row(t, src, tag, &s, &key)?;
                }
                acted = true;
            }
            Ok(acted)
        };
        acted |= g.write_in(true, entry_sweep)?;
        acted |= g.write(|t, env| {
            let mut acted = entry_sweep(t, env)?;
            acted |= t.log_sweep(now.0)?;
            let total = env.total(t)?;
            if total > env.policy.total_bytes {
                acted |= give_way(t, env, total - env.policy.total_bytes)?;
            }
            Ok(acted)
        })?;
        Ok(acted)
    }

    /// When `settle_at` next has something to do.
    pub fn next_wake(&self) -> Option<Time> {
        let mut g = self.lock();
        let m = g.mem.next_due();
        let d = g
            .each(|t, _| {
                let first = |t: &mut Transaction<'_>, p: &[u8], add: u64| -> Result<Option<u64>> { Ok(t.scan_local(p, b"", 1)?.first().map(|(k, _)| time_of(k)).transpose()?.map(|x| x.saturating_add(add))) };
                let all = [first(t, rows::EXPIRY, 0)?, first(t, rows::TOMB_AT, 0)?, first(t, rows::AGING, TOMBSTONE_LIFETIME_MS)?, if t.is_memory() { None } else { t.log_next_due()? }];
                Ok(all.into_iter().flatten().min().map(Time))
            })
            .ok()
            .into_iter()
            .flatten()
            .flatten();
        m.into_iter().chain(d).chain(g.clock.next_wake().map(Time)).min()
    }

    /// Tests only: this store's copy inside a world copy (`osis_base::copying`), the one the
    /// engine's copy holds.
    #[doc(hidden)]
    pub fn test_copy(&self, clock: Arc<dyn osis_base::Clock>) -> Result<Store> {
        Ok(Store(osis_store::test_copy_shared(&self.0, clock)?))
    }
}

/// A page of the rows of time-ordered index `prefix` (keys `prefix || time || ...`) whose time
/// is at most `through` (none: nothing is due): only those are read.
fn due(t: &mut Transaction<'_>, prefix: &[u8], through: Option<u64>) -> Result<Vec<osis_store::KeyValue>> {
    let Some(end) = through.and_then(|x| x.checked_add(1)) else { return Ok(Vec::new()) };
    Ok(t.scan_local_before(prefix, &end.to_be_bytes(), PAGE)?)
}

/// The time a time-keyed sweep row starts with.
fn time_of(k: &[u8]) -> Result<u64> {
    let mut r = R::new(k.get(2..).unwrap_or_default());
    Ok(r.u64()?)
}

/// Removes every entry of S in `t`'s part, as expired (no event). O(S's entries).
fn drop_entries(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit) -> Result<()> {
    for (k, _) in t.scan_local(&[rows::ENTRY, &s.to_bytes()].concat(), b"", usize::MAX)? {
        entries::remove(t, env, s, &rows::tail_ids(&k)?.1, Removal::Expired)?;
    }
    Ok(())
}

/// Room for `add` bytes of a new entry of S kept in a blind store in `t`'s part (spec/sync-store.md §6 Caps):
/// within S's own caps, else none; past the total, the unit using most gives way (its oldest
/// entries, no tombstone) until it fits. A unit read takes nothing from the room. The caps
/// differ by part: S's entries and bytes (per thing) and the total of bytes durably, S's bytes and
/// the memory total in memory.
fn make_room(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit, add: u64) -> Result<Option<Cap>> {
    if env.holding(s) != Some(Holding::Kept) {
        return Ok(None);
    }
    let ((ce, cb), total_cap, (own, all)) = match t.is_memory() {
        false => (env.caps_of(s), env.policy.total_bytes, (Cap::Own, Cap::Total)),
        true => ((u64::MAX, env.policy.memory_bytes), env.policy.memory_total, (Cap::Memory, Cap::MemoryTotal)),
    };
    let u = entries::usage(t, s)?;
    if u.entries.saturating_add(1) > ce || u.bytes.saturating_add(add) > cb {
        return Ok(Some(own));
    }
    let total = part_total(t, env)?.saturating_add(add);
    if total > total_cap {
        give_way(t, env, total - total_cap)?;
        if part_total(t, env)?.saturating_add(add) > total_cap {
            return Ok(Some(all));
        }
    }
    Ok(None)
}

/// The bytes every unit kept in a blind store uses in `t`'s part (`Env::total` durably, kept counted).
fn part_total(t: &mut Transaction<'_>, env: &mut Env<'_>) -> Result<u64> {
    if !t.is_memory() {
        return env.total(t);
    }
    let mut n = 0u64;
    for (k, v) in t.scan_local(rows::USAGE, b"", usize::MAX)? {
        if env.holding(&rows::tail_sync(&k)?) == Some(Holding::Kept) {
            n = n.saturating_add(Usage::decode(&v)?.bytes);
        }
    }
    Ok(n)
}

/// The units kept in a blind store using most in `t`'s part give way, oldest entries first (by the node
/// log, or the memory log), until `need` bytes are freed or nothing gives. Whether anything went.
fn give_way(t: &mut Transaction<'_>, env: &mut Env<'_>, need: u64) -> Result<bool> {
    let goal = part_total(t, env)?.saturating_sub(need);
    let mut acted = false;
    let mut from: Vec<u8> = Vec::new();
    'unit_tids: while part_total(t, env)? > goal {
        let Some((k, _)) = t.scan_local(rows::BY_USE, &from, PAGE)?.into_iter().find(|(k, _)| rows::tail_sync(k).is_ok_and(|s| env.holding(&s) == Some(Holding::Kept))) else {
            break;
        };
        let s = rows::tail_sync(&k)?;
        from = [k.get(rows::BY_USE.len()..).unwrap_or_default(), &[0]].concat();
        let mut cursor: Option<Vec<u8>> = None;
        loop {
            let (page, more) = match t.is_memory() {
                true => (env.mem.present(&s).collect(), false),
                false => {
                    let r = t.log_read_sync(&s, cursor.as_deref(), PAGE)?;
                    cursor = r.cursor;
                    (r.events.iter().filter_map(|e| if let NodeEvent::Added(_, b) = e.event { Some(b) } else { None }).collect::<Vec<_>>(), r.more)
                }
            };
            for b in page {
                if entries::get(t, &s, &b)?.is_some_and(|row| !row.role()) {
                    entries::remove(t, env, &s, &b, Removal::Untombed)?;
                    acted = true;
                    if part_total(t, env)? <= goal {
                        break 'unit_tids;
                    }
                }
            }
            if !more {
                break;
            }
        }
    }
    Ok(acted)
}

/// A cap that refused an entry of a unit kept in a blind store for room (spec/sync-streams.md §4 Full):
/// S's own (entries and bytes), the store's durable total, S's memory part, the memory total.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Cap {
    Own = 0,
    Total = 1,
    Memory = 2,
    MemoryTotal = 3,
}

impl Cap {
    fn of(b: u8) -> Option<Cap> {
        [Cap::Own, Cap::Total, Cap::Memory, Cap::MemoryTotal].into_iter().find(|c| *c as u8 == b)
    }
}

/// The full keys judged (`Effects` name, `costs`).
const ROOM_JUDGED: &str = "store: room judged";
/// The stamp key of the caps and policy (`set_caps`).
const CAPS: &str = "caps";
/// The stamp key of the bytes no give-way frees of every unit kept in a blind store
/// (`entries::put_usage`, `set_holdings`): what the durable total's room reads.
pub(crate) const KEPT_FIXED: &str = "kept fixed";

/// The stamp key of a full key's least need (`Inner::wait_room`).
#[derive(Hash)]
struct RoomNeed<'a>(&'a Unit, Cap);

/// Each of `ended` full no longer (spec/sync-streams.md §4 Full): its `R/` rows go in one
/// transaction with each room mark of it becoming owed and a `N/` mark (`ANEW_SOME`, over none:
/// another pulls from every source) while held, so it is pulled from the start at each source
/// whose place passed what it refused (`anew_feed`); S no longer held loses its marks. On a failure nothing changes and each key is
/// judged again.
fn end_full(g: &mut Inner, ended: &BTreeSet<Unit>) -> Result<()> {
    if ended.is_empty() {
        return Ok(());
    }
    let keys: Vec<(Unit, Cap)> = ended.iter().flat_map(|s| g.room.range((*s, Cap::Own)..=(*s, Cap::MemoryTotal)).map(|(k, _)| *k).collect::<Vec<_>>()).collect();
    let wrote = g.write(|t, env| {
        let mut anew = Vec::new();
        for k in &keys {
            t.remove_local(&room_key(&k.0, k.1), Shred::No)?;
        }
        for s in ended {
            let held = env.holding(s).is_some();
            let srcs = source::with_row(t, s, ROOM_AT, b"", usize::MAX)?;
            set_marks(t, s, &srcs, held.then_some(rows::ROOM_OWED))?;
            if mark_some(t, env, s)? {
                anew.push(*s);
            }
        }
        Ok(anew)
    });
    let anew = match wrote {
        Ok(a) => a,
        Err(e) => {
            for k in &keys {
                g.room_fx.unwant(k);
                g.room_fx.want(*k);
            }
            return Err(e);
        }
    };
    for k in &keys {
        g.room.remove(k);
        g.room_fx.unwant(k);
    }
    g.write_in(true, |t, _| {
        for s in ended {
            let srcs = source::with_row(t, s, ROOM_AT, b"", usize::MAX)?;
            set_marks(t, s, &srcs, anew.contains(s).then_some(rows::ROOM_OWED))?;
        }
        Ok(())
    })?;
    for s in &anew {
        g.mem.anew.wrote_added(s, true, true);
    }
    Ok(())
}

/// In `t`: S held is owed a pull from the start at the sources whose rows say so (`N/`
/// `ANEW_SOME`, written over no mark: another covers it). Whether S is held (it is pulled anew
/// then, by this mark or the one standing).
fn mark_some(t: &mut Transaction<'_>, env: &Env<'_>, s: &Unit) -> Result<bool> {
    if env.holding(s).is_none() {
        return Ok(false);
    }
    let mark = rows::anew_key(s);
    if t.get_local(&mark)?.is_none() {
        t.put_local(&mark, rows::ANEW_SOME, Shred::No)?;
    }
    Ok(true)
}

/// In `t`: each of `srcs` whose own part (`source::home`) `t` is sets its room mark of S to `v`
/// (none: it goes); the others are written in their own part's transaction.
fn set_marks(t: &mut Transaction<'_>, s: &Unit, srcs: &[Source], v: Option<u8>) -> std::result::Result<(), osis_store::Error> {
    let memory = t.is_memory();
    for src in srcs.iter().filter(|x| source::home(**x) == memory) {
        match v {
            Some(v) => source::put(t, *src, ROOM_AT, s, b"", vec![v])?,
            None => drop(source::remove(t, *src, ROOM_AT, s, b"")?),
        }
    }
    Ok(())
}

/// Settles each due full key (`room_fits`); the units one of whose keys fits now.
fn judge_rooms(g: &mut Inner, fx: &mut Effects<(Unit, Cap), bool>) -> Result<BTreeSet<Unit>> {
    let mut ended = BTreeSet::new();
    for k in fx.due() {
        let Some(r) = g.room.get(&k).copied() else {
            fx.unwant(&k);
            continue;
        };
        let fits = || {
            // every entry it refused expired: none of them is left anywhere to take
            if r.expires != u64::MAX && g.clock.reached(r.expires) {
                return Ok(true);
            }
            g.read_in(matches!(k.1, Cap::Memory | Cap::MemoryTotal), |t, env| room_fits(t, env, &k.0, k.1, r.need))
        };
        if let Some((_, true)) = fx.try_settle(&k, fits)? {
            ended.insert(k.0);
        }
    }
    Ok(ended)
}

/// Whether S is full by `cap` no longer (spec/sync-streams.md §4 Full): the cap no longer counts
/// S (caps count it while kept in a blind store: spec/sync-store.md §6 Caps), or the cap has room for one more entry of `need` bytes, the
/// least it refused. Stamped reads only: S's holding, the need, the caps and what the cap counts.
fn room_fits(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit, cap: Cap, need: u64) -> Result<bool> {
    env.mem.syncs.read(s);
    env.mem.stamps.read(&RoomNeed(s, cap));
    env.mem.stamps.read(&CAPS);
    if env.holding(s) != Some(Holding::Kept) {
        return Ok(true);
    }
    let (entries, bytes) = room_now(t, env, s, cap)?;
    Ok(entries >= 1 && bytes >= need)
}

/// The room `cap` has for S now, as the take judges it (`make_room`, `room_fits`): entries and
/// bytes left under it (`u64::MAX` entries for a cap of bytes alone). A total's room counts what
/// give-way frees: the durable total less the bytes no give-way frees (read by its stamp, the
/// count kept, not read by key); the memory total whole (every byte in memory gives way).
fn room_now(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit, cap: Cap) -> Result<(u64, u64)> {
    Ok(match cap {
        // `t` is the part the cap counts
        Cap::Own => {
            let u = entries::usage(t, s)?;
            let (ce, cb) = env.caps_of(s);
            (ce.saturating_sub(u.entries), cb.saturating_sub(u.bytes))
        }
        Cap::Total => {
            env.mem.stamps.read(&KEPT_FIXED);
            (u64::MAX, env.policy.total_bytes.saturating_sub(env.totals(t)?.fixed))
        }
        Cap::Memory => (u64::MAX, env.policy.memory_bytes.saturating_sub(entries::usage(t, s)?.bytes)),
        Cap::MemoryTotal => (u64::MAX, env.policy.memory_total),
    })
}

fn room_key(s: &Unit, cap: Cap) -> Vec<u8> {
    [rows::ROOM, &s.to_bytes(), &[cap as u8]].concat()
}

/// S's `R/` rows go.
fn remove_room_rows(t: &mut Transaction<'_>, s: &Unit) -> Result<()> {
    for (k, _) in t.scan_local(&[rows::ROOM, &s.to_bytes()].concat(), b"", usize::MAX)? {
        t.remove_local(&k, Shred::No)?;
    }
    Ok(())
}

/// The full units' least needs (`R/`).
fn room_rows(t: &mut Transaction<'_>) -> Result<BTreeMap<(Unit, Cap), Refused>> {
    let bad = || crate::types::Error::Store(osis_store::Error::Corrupt("sync store room mark"));
    let mut out = BTreeMap::new();
    for (k, v) in t.scan_local(rows::ROOM, b"", usize::MAX)? {
        let k = k.get(rows::ROOM.len()..).ok_or_else(bad)?;
        let (id, cap) = k.split_first_chunk::<{ osis_blob::UNIT_LEN }>().ok_or_else(bad)?;
        let cap = cap.first().and_then(|c| Cap::of(*c)).ok_or_else(bad)?;
        let mut r = R::new(&v);
        let (need, expires) = (r.u64()?, r.u64()?);
        r.end()?;
        out.insert((Unit::from_bytes(id).ok_or_else(bad)?, cap), Refused { need, expires });
    }
    Ok(out)
}

/// The units marked to be pulled anew (`N/`).
fn anew_marks(t: &mut Transaction<'_>) -> Result<BTreeSet<Unit>> {
    t.scan_local(rows::ANEW, b"", usize::MAX)?.into_iter().map(|(k, _)| rows::tail_sync(&k)).collect()
}

/// Whether the bytes held of `d`'s blob bear the salt `d` names (`DeleteItem::bears`): reads
/// their first `SALT_END` bytes, none for an item naming no salt; none held bear none.
fn bears(t: &mut Transaction<'_>, d: &DeleteItem) -> Result<bool> {
    if d.salt.is_none() {
        return Ok(true);
    }
    Ok(t.read_blob(&d.blob, 0, osis_blob::SALT_END)?.is_some_and(|b| d.bears(&b)))
}
