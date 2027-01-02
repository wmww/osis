//! The store's rows: their keys and their bytes. Every row is a local record of the node's
//! ciphertext store (`osis_store::Transaction::put_local`), keyed by a two-byte tag so each kind is
//! its own stamp family; a memo reading one row moves only when that row (or a scan's prefix)
//! is written. The memory part (`Inner::ram`) keeps the entry rows (`E X G M T t Y x U u V P`)
//! of ephemeral entries alike, and every source's memory rows (`store::source`: `C/`, `K/`, `L/`) with
//! their aging rows (`w`); the rest are the durable store's alone.
//!
//! Nearly every row names a unit, in its key or (`M/`) its value, which the node may leave: what is removed or replaced
//! goes shredded, by the store's own rule (`osis_store::Transaction::put_local`, `remove_local`).
//!
//! - `E/ s b` an entry (`EntryRow`).
//! - `M/ b` blob `b`'s row (`BlobRow`), while an entry names it or the engine makes it: the first
//!   unit whose entry names it, and its length where the engine makes it again whenever asked
//!   (`osis_store::CipherStore::made`: a commit blob from its seal; no bytes of it are kept but
//!   those the engine holds; read through `store::blob_bytes`).
//! - `X/ b s` each further unit whose entry names blob `b`: its bytes go once none does and
//!   the engine holds it no more.
//! - `G/ b` the engine holds blob `b` (`osis_store::CipherStore::hold`; in the memory part, held in
//!   memory).
//! - `T/ s b` a tombstone (`Tomb`); `t/ at s b` tombstones by when they end, for the sweep;
//!   `Y/ b s` the units holding a tombstone of blob `b` (whether a delete of it is recent here).
//! - `x/ T s b` entries by prefix expiry, for the sweep.
//! - `U/ s` S's usage (`Usage`); `u/ !bytes s` units by bytes used, most first, for "the one using most".
//! - `V/ s key` what the entries and tombstones of S taken by a stamp of that key use (`Usage`, `Charge`): what a
//!   side of a fork of an actor's keys uses is their sum. `P/ s key at b` each of them, oldest first.
//! - `w/ at s tag key src` rows a source holds of S that age out (stands, deletes seen), in the
//!   part of the row (`store::source`).
//! - `C/ src s tag key` a source's row in the memory part, `L/ s tag src` and
//!   `K/ tag len key s src` its indexes (`store::source`; a record's durable rows are its record's).
//! - `N/ s` S is owed a pull from the start at every source, gone once streams set their places of S back to the
//!   start (`Store::reset_anew`): the class S is synced as moved (`Store::set_holdings`), S is full no longer
//!   (`Store::room_grew`), or a strong in its sync unit reaches a thing whose record the engine lacks
//!   (`CipherStore::refetch`).
//! - `R/ s part` S kept in a blind store is full (spec/sync-streams.md §4 Full): a pulled entry was refused
//!   for room in that part (0 durable, 1 memory); value the bytes the least entry refused needs,
//!   those the least on no side of a fork does (`u64::MAX`: none was) and the latest expiry of one (`u64::MAX`: one
//!   has none), 8 bytes each (`Store::room_grew`).
//! - `h/ s` how this node syncs S (`Store::set_holdings`; one byte, `holding_byte`): what a
//!   restart finds it syncing, so a unit that left the sync set and has not stopped is judged
//!   again (`leave`).
//! - `F/ s` S's first sync here ended (spec/sync-streams.md §5): a source's stream of S stood at
//!   the end of a listing from the start; gone with S (`shred`).

use crate::types::{Error, Result};
use crate::types::Unit;
use osis_engine::sync::{Holding, StampKey};
use osis_blob::UNIT_LEN;
use osis_base::{ActorId, ActingKeyId, BlobId, Time};
use osis_blob::{Class, Stamp, Wrap};
use osis_store::{R, RecordId, W};

pub(crate) const ENTRY: &[u8] = b"E/";
pub(crate) const BY_BLOB: &[u8] = b"X/";
pub(crate) const ENGINE: &[u8] = b"G/";
pub(crate) const BLOB: &[u8] = b"M/";
pub(crate) const TOMB: &[u8] = b"T/";
pub(crate) const TOMB_AT: &[u8] = b"t/";
pub(crate) const TOMB_BY_BLOB: &[u8] = b"Y/";
pub(crate) const EXPIRY: &[u8] = b"x/";
pub(crate) const USAGE: &[u8] = b"U/";
pub(crate) const BY_USE: &[u8] = b"u/";
pub(crate) const CHARGED: &[u8] = b"V/";
pub(crate) const BY_CHARGE: &[u8] = b"P/";
pub(crate) const AGING: &[u8] = b"w/";
pub(crate) const ANEW: &[u8] = b"N/";
pub(crate) const ROOM: &[u8] = b"R/";
pub(crate) const FIRST: &[u8] = b"F/";
pub(crate) const SYNCS: &[u8] = b"h/";

/// The tags of the rows each module keeps of a source: in a peer's record (`osis_store::
/// Transaction::record_put_row`, `record_put_wide_row` for a row about the record as a whole) or
/// in the memory part (`store::source`), one owner per tag (notes/sync-store.md). All go with
/// the source (a record's with the record, `RECORD_BUDGET`), a unit's also with their unit.
pub(crate) mod tag {
    // store: stands, deletes seen
    pub(crate) const STAND: u8 = b's';
    pub(crate) const SEEN: u8 = b'd';
    // opens (`opens::records`): the record's own state and position (record-wide); a unit it shares; a
    // statement whose answer is unread (record-wide, by unit name); per key unit this side's class, and the
    // addresses the peer did (record-wide, by name); what the peer was last shown of a thing; a unit the
    // peer says it keeps in a blind store, or wants (record-wide, by name)
    pub(crate) const OPENS: u8 = b'R';
    pub(crate) const RECORD_AT: u8 = b'i';
    pub(crate) const MEMBER: u8 = b'M';
    pub(crate) const OWING: u8 = b'N';
    pub(crate) const OPEN: u8 = b'L';
    pub(crate) const SHOWN: u8 = b'G';
    pub(crate) const ASKED: u8 = b'A';
    // streams: the stream's cursor (record-wide), a member at it, where a member not at it
    // joins from; what the source showed: an entry present, a refusal standing, that it is full for S (told on a
    // connection: a connection's row)
    pub(crate) const CURSOR: u8 = b'c';
    pub(crate) const AT_STREAM: u8 = b'a';
    pub(crate) const JOIN_FROM: u8 = b'j';
    pub(crate) const PRESENT: u8 = b'k';
    pub(crate) const REFUSED: u8 = b'r';
    pub(crate) const FULL: u8 = b'n';
}

pub(crate) fn entry_key(s: &Unit, b: &BlobId) -> Vec<u8> {
    [ENTRY, &s.to_bytes(), &b.0].concat()
}
pub(crate) fn by_blob_key(b: &BlobId, s: &Unit) -> Vec<u8> {
    [BY_BLOB, &b.0, &s.to_bytes()].concat()
}
pub(crate) fn engine_key(b: &BlobId) -> Vec<u8> {
    [ENGINE, &b.0].concat()
}
pub(crate) fn blob_key(b: &BlobId) -> Vec<u8> {
    [BLOB, &b.0].concat()
}
/// A source as a key or row part (`read_source` reads it): 1 and a record, or `CONN` and a
/// connection.
pub(crate) fn source_bytes(src: Source) -> Vec<u8> {
    match src {
        Source::Record(r) => [&[1u8][..], &r].concat(),
        Source::Conn(c) => [&[CONN][..], &c.0.to_be_bytes()].concat(),
    }
}
pub(crate) const CONN: u8 = 2;
pub(crate) fn tomb_key(s: &Unit, b: &BlobId) -> Vec<u8> {
    [TOMB, &s.to_bytes(), &b.0].concat()
}
pub(crate) fn tomb_at_key(at: Time, s: &Unit, b: &BlobId) -> Vec<u8> {
    [TOMB_AT, &at.0.to_be_bytes(), &s.to_bytes(), &b.0].concat()
}
pub(crate) fn expiry_key(t: Time, s: &Unit, b: &BlobId) -> Vec<u8> {
    [EXPIRY, &t.0.to_be_bytes(), &s.to_bytes(), &b.0].concat()
}
pub(crate) fn anew_key(s: &Unit) -> Vec<u8> {
    [ANEW, &s.to_bytes()].concat()
}
pub(crate) fn syncs_key(s: &Unit) -> Vec<u8> {
    [SYNCS, &s.to_bytes()].concat()
}
/// A holding's byte in its `h/` row.
pub(crate) fn holding_byte(h: Holding) -> u8 {
    match h {
        Holding::Read => 0,
        Holding::Open => 1,
        Holding::Kept => 2,
        Holding::Wanted => 3,
    }
}
/// The holding an `h/` row's value names.
pub(crate) fn holding_of(v: &[u8]) -> Result<Holding> {
    match v {
        [0] => Ok(Holding::Read),
        [1] => Ok(Holding::Open),
        [2] => Ok(Holding::Kept),
        [3] => Ok(Holding::Wanted),
        _ => Err(Error::Store(osis_store::Error::Corrupt("syncs row"))),
    }
}
pub(crate) fn first_key(s: &Unit) -> Vec<u8> {
    [FIRST, &s.to_bytes()].concat()
}
pub(crate) fn usage_key(s: &Unit) -> Vec<u8> {
    [USAGE, &s.to_bytes()].concat()
}
pub(crate) fn by_use_key(bytes: u64, s: &Unit) -> Vec<u8> {
    [BY_USE, &(u64::MAX - bytes).to_be_bytes(), &s.to_bytes()].concat()
}
/// S's row of what stamps by key `by` use.
pub(crate) fn charged_key(s: &Unit, by: &StampKey) -> Vec<u8> {
    [CHARGED, &s.to_bytes(), by.0.as_bytes(), &by.1.0].concat()
}
pub(crate) fn by_charge_key(s: &Unit, c: &Charge, b: &BlobId) -> Vec<u8> {
    [BY_CHARGE, &s.to_bytes(), c.by.0.as_bytes(), &c.by.1.0, &c.at.0.to_be_bytes(), &b.0].concat()
}
pub(crate) fn aging_key(at: Time, s: &Unit, tag: u8, key: &[u8], src: Source) -> Vec<u8> {
    [AGING, &at.0.to_be_bytes(), &s.to_bytes(), &[tag], &(key.len() as u32).to_be_bytes(), key, &source_bytes(src)].concat()
}

fn corrupt() -> Error {
    Error::Store(osis_store::Error::Corrupt("sync store row"))
}

/// The source `r` reads (`source_bytes`).
pub(crate) fn read_source(r: &mut R<'_>) -> std::result::Result<Source, osis_store::Error> {
    match r.u8()? {
        1 => Ok(Source::Record(r.array()?)),
        CONN => Ok(Source::Conn(crate::types::ConnId(r.u64()?))),
        _ => Err(osis_store::Error::Corrupt("sync source")),
    }
}

/// The trailing fixed-size ids of a key: `(s, b)` of `prefix || [extra] || s || b`.
pub(crate) fn tail_ids(key: &[u8]) -> Result<(Unit, BlobId)> {
    let n = key.len();
    let s = key.get(n.wrapping_sub(32 + UNIT_LEN)..n.wrapping_sub(32)).and_then(Unit::from_bytes).ok_or_else(corrupt)?;
    let b: [u8; 32] = key.get(n.wrapping_sub(32)..).and_then(|x| x.try_into().ok()).ok_or_else(corrupt)?;
    Ok((s, BlobId(b)))
}

/// The unit a key ends with.
pub(crate) fn tail_sync(key: &[u8]) -> Result<Unit> {
    key.get(key.len().wrapping_sub(UNIT_LEN)..).and_then(Unit::from_bytes).ok_or_else(corrupt)
}

/// A source: a peer's record, durably, or a connection with no record, while it lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    Record(RecordId),
    Conn(crate::types::ConnId),
}

/// The key of a `V/` row.
pub(crate) fn tail_stamp_key(k: &[u8]) -> Result<StampKey> {
    let mut r = R::new(k.get(CHARGED.len() + UNIT_LEN..).ok_or_else(corrupt)?);
    Ok((ActorId::from_bytes(r.array()?), ActingKeyId(r.array()?)))
}

/// By whose stamp a blind store took an entry, and when: whom the room it takes counts to (spec/sync-store.md §5 Sides). It
/// stays as it was taken, whoever stamps the entry anew, and goes over to the entry's tombstone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Charge {
    pub by: StampKey,
    pub at: Time,
}

impl Charge {
    fn write(&self, w: &mut W) {
        w.raw(self.by.0.as_bytes()).raw(&self.by.1.0).u64(self.at.0);
    }
    fn read(r: &mut R<'_>) -> Result<Charge> {
        Ok(Charge { by: (ActorId::from_bytes(r.array()?), ActingKeyId(r.array()?)), at: Time(r.u64()?) })
    }
}

/// An entry as stored. Its class is its part's (the memory part holds the ephemeral ones) and
/// its size its blob's (`entries::stored_len`): neither is in the row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EntryRow {
    pub wrap: Wrap,
    /// Its signature verified as it was taken (`Entry::stamp`).
    pub stamp: Option<Stamp>,
    pub own: bool,
    /// A source was recorded holding it (spec/sync-status.md §2 Held elsewhere), kept while it is.
    pub elsewhere: bool,
    pub charge: Option<Charge>,
    /// Its blob's prefix expiry, as it was logged.
    pub expires: Option<Time>,
    /// Its part's class; not stored.
    pub class: Class,
    /// Its blob's length here (`entries::stored_len`), 0 until its bytes are held; not stored.
    pub size: u64,
}

const STAMPED: u8 = 1;
const OWN: u8 = 2;
const ELSEWHERE_FLAG: u8 = 4;
const EXPIRES: u8 = 8;
const CHARGES: u8 = 16;

impl EntryRow {
    /// A role entry (spec/sync-store.md §2 Wraps): its blob's key in the clear.
    pub(crate) fn role(&self) -> bool {
        self.wrap.is_open()
    }

    /// Flags, then each optional part present, the wrap and the stamp.
    pub(crate) fn encode(&self) -> Vec<u8> {
        let bit = |on: bool, f: u8| if on { f } else { 0 };
        let flags = bit(self.stamp.is_some(), STAMPED) | bit(self.own, OWN) | bit(self.elsewhere, ELSEWHERE_FLAG) | bit(self.expires.is_some(), EXPIRES) | bit(self.charge.is_some(), CHARGES);
        let mut w = W::new();
        w.u8(flags);
        if let Some(t) = self.expires {
            w.u64(t.0);
        }
        if let Some(c) = &self.charge {
            c.write(&mut w);
        }
        w.bytes(self.wrap.as_bytes());
        if let Some(st) = &self.stamp {
            w.raw(&osis_base::cbor::encode(&st.to_value()));
        }
        w.take()
    }

    /// The row `v` of an entry in the part holding `class` (its size 0: `entries::get` fills it).
    pub(crate) fn decode(v: &[u8], class: Class) -> Result<EntryRow> {
        let value = |b: &[u8]| osis_base::cbor::decode(b, &osis_base::Limits::new(8, osis_base::format::MAX_MESSAGE)).map_err(|_| corrupt());
        let mut r = R::new(v);
        let flags = r.u8()?;
        let expires = if flags & EXPIRES != 0 { Some(Time(r.u64()?)) } else { None };
        let charge = if flags & CHARGES != 0 { Some(Charge::read(&mut r)?) } else { None };
        let wrap = Wrap::from_slice(r.bytes()?).map_err(|_| corrupt())?;
        let stamp = if flags & STAMPED != 0 { Some(Stamp::from_value(&value(r.rest())?).map_err(|_| corrupt())?) } else { None };
        Ok(EntryRow { wrap, stamp, own: flags & OWN != 0, elsewhere: flags & ELSEWHERE_FLAG != 0, charge, expires, class, size: 0 })
    }
}

/// A blob's row (`BLOB`): the first unit whose entry names it (the others in `X/`), and its
/// length where the engine makes it. Either part present or not: value the unit (`UNIT_LEN` bytes),
/// then the length (8).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct BlobRow {
    pub first: Option<Unit>,
    pub made: Option<u64>,
}

impl BlobRow {
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut w = W::new();
        if let Some(s) = &self.first {
            w.raw(&s.to_bytes());
        }
        if let Some(n) = self.made {
            w.u64(n);
        }
        w.take()
    }
    pub(crate) fn decode(v: &[u8]) -> Result<BlobRow> {
        let mut r = R::new(v);
        let first = if v.len() == UNIT_LEN || v.len() == UNIT_LEN + 8 { Some(Unit::from_bytes(&r.array::<UNIT_LEN>()?).ok_or_else(corrupt)?) } else { None };
        let made = if r.is_empty() { None } else { Some(r.u64()?) };
        r.end()?;
        Ok(BlobRow { first, made })
    }
}

/// A tombstone (spec/sync-store.md §5): when it was made, whether a verified Delete made it (else
/// the node's own judgement), and what the node keeps with it (spec/sync-judgement.md §4: what
/// the entry was), opaque here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tombstone {
    pub at: Time,
    pub deleted: bool,
    /// That of the entry it is of.
    pub charge: Option<Charge>,
    pub note: Vec<u8>,
}

impl Tombstone {
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut w = W::new();
        w.u64(self.at.0).u8(u8::from(self.deleted)).u8(u8::from(self.charge.is_some()));
        if let Some(c) = &self.charge {
            c.write(&mut w);
        }
        w.raw(&self.note).take()
    }
    pub(crate) fn decode(v: &[u8]) -> Result<Tombstone> {
        let mut r = R::new(v);
        let (at, deleted) = (Time(r.u64()?), r.u8()? != 0);
        let charge = if r.u8()? != 0 { Some(Charge::read(&mut r)?) } else { None };
        Ok(Tombstone { at, deleted, charge, note: r.rest().to_vec() })
    }
}

/// What a unit uses of the store (spec/sync-store.md §5 Caps): entries and bytes outside role entries (each
/// entry's and tombstone's overhead, its blob), and of those bytes the entries' (what give-way frees). Kept
/// beside the rows it counts, in their transaction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub entries: u64,
    pub bytes: u64,
    pub entry_bytes: u64,
}

impl Usage {
    /// Whether one more entry of `add` bytes is within `caps`, entries and bytes.
    pub(crate) fn fits(&self, (entries, bytes): (u64, u64), add: u64) -> bool {
        self.entries < entries && self.bytes.saturating_add(add) <= bytes
    }
    fn each(&mut self, o: &Usage, f: fn(u64, u64) -> u64) {
        (self.entries, self.bytes, self.entry_bytes) = (f(self.entries, o.entries), f(self.bytes, o.bytes), f(self.entry_bytes, o.entry_bytes));
    }
    pub(crate) fn add(&mut self, o: &Usage) {
        self.each(o, u64::saturating_add);
    }
    pub(crate) fn take(&mut self, o: &Usage) {
        self.each(o, u64::saturating_sub);
    }
    /// The bytes no give-way frees: tombstones'.
    pub(crate) fn fixed(&self) -> u64 {
        self.bytes.saturating_sub(self.entry_bytes)
    }
    pub(crate) fn encode(&self) -> Vec<u8> {
        W::new().u64(self.entries).u64(self.bytes).u64(self.entry_bytes).take()
    }
    pub(crate) fn decode(v: &[u8]) -> Result<Usage> {
        let mut r = R::new(v);
        let u = Usage { entries: r.u64()?, bytes: r.u64()?, entry_bytes: r.u64()? };
        r.end()?;
        Ok(u)
    }
}
