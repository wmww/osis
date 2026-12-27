//! Durable per-peer records (spec/sync-opens.md §5): one per node thing a peer proved, found by it and
//! the pair key both hold, never by a transport key.
//!
//! The rule: a record says only what need not be sent again, so losing one is a first contact.
//! The record itself is its pair key, the peer's node thing and its place in the LRU order; all
//! else is rows the modules of osis-sync keep in it (`record_put_row`), each module under its
//! own tags and each row written by the transaction that makes it true. A record and every row
//! of it go together (`records_evict`), and a unit leaving the node leaves every record
//! (`records_forget_unit`), but for the rows a module removes itself.
//!
//! Rows, all catalog rows under `kind::RECORD`, keyed by a random ID so no row key holds r:
//! `m` meta (total bytes, LRU sequence); `c id` the record; `a thing id` the index by the peer's node thing;
//! `u seq id` least recently used first; `x id tag unit key` a module's row about a unit;
//! `X unit tag id` which records hold rows about a unit, by tag: what leaves with it;
//! `k tag len key unit id` which records hold a row with a key, about which units
//! (`records_with_key`); `w id tag key` a module's row about the record as a whole (no unit,
//! no index). A tag's rows all have a key, or none has one.

use crate::codec::{R, W};
use crate::store::{PAGE, Shred, Transaction, kind, tail};
use crate::Error;
use osis_base::Tid;
use osis_base::format::TID_LEN;
use osis_blob::{UNIT_LEN, Unit};
use std::collections::BTreeSet;

/// Total bytes of durable records a node keeps (spec/sync-opens.md §5). Resource bound: past it
/// the least recently used record not in use goes, which is that record's loss, a first contact.
/// 0: every connection a first contact (correct, more bytes); infinity: disk, and memory for
/// the records with a member (opens keeps those in memory between connections).
pub const RECORD_BUDGET: u64 = 256 * 1024 * 1024;

/// A record's row ID: random, stays in this store.
pub type RecordId = [u8; 16];

const META: &[u8] = &[kind::RECORD, b'm'];
const CORE: &[u8] = &[kind::RECORD, b'c'];
const THING: &[u8] = &[kind::RECORD, b'a'];
const USED: &[u8] = &[kind::RECORD, b'u'];
const ROW: &[u8] = &[kind::RECORD, b'x'];
const ABOUT: &[u8] = &[kind::RECORD, b'X'];
const KEYED: &[u8] = &[kind::RECORD, b'k'];
const WIDE: &[u8] = &[kind::RECORD, b'w'];

/// A module row of a record: its unit, key and value.
pub type RecordRow = (Unit, Vec<u8>, Vec<u8>);

/// A record as held.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub id: RecordId,
    /// The pair key: 32 bytes only the two nodes know.
    pub r: [u8; 32],
    /// The peer's node thing.
    pub node: Tid,
    /// Its place in the LRU order: higher is more recent.
    pub used: u64,
    /// Bytes of its module rows.
    row_bytes: u64,
}

fn core_key(id: &RecordId) -> Vec<u8> {
    [CORE, id].concat()
}
fn thing_key(a: &Tid, id: &RecordId) -> Vec<u8> {
    [THING, a.as_bytes(), id].concat()
}
fn used_key(seq: u64, id: &RecordId) -> Vec<u8> {
    [USED, &seq.to_be_bytes(), id].concat()
}
fn row_key(id: &RecordId, tag: u8, l: &Unit, key: &[u8]) -> Vec<u8> {
    [ROW, id, &[tag], &l.to_bytes(), key].concat()
}
fn about_prefix(l: &Unit, tag: u8) -> Vec<u8> {
    [ABOUT, &l.to_bytes(), &[tag]].concat()
}
fn keyed_prefix(tag: u8, key: &[u8]) -> Vec<u8> {
    [KEYED, &[tag], &(key.len() as u32).to_be_bytes(), key].concat()
}
/// What the IDs of the records holding row `key` about `l` under `tag` follow.
fn with_row_prefix(l: &Unit, tag: u8, key: &[u8]) -> Vec<u8> {
    match key.is_empty() {
        true => about_prefix(l, tag),
        false => [&keyed_prefix(tag, key)[..], &l.to_bytes()].concat(),
    }
}
fn wide_key(id: &RecordId, tag: u8, key: &[u8]) -> Vec<u8> {
    [WIDE, id, &[tag], key].concat()
}

/// A row key's parts after `ROW id`: its tag, unit and key.
fn row_parts(rest: &[u8]) -> Result<(u8, Unit, &[u8]), Error> {
    let (tag, rest) = rest.split_first().ok_or(Error::Corrupt("peer record row"))?;
    let (l, key) = rest.split_first_chunk::<UNIT_LEN>().ok_or(Error::Corrupt("peer record row"))?;
    Ok((*tag, Unit::from_bytes(l).ok_or(Error::Corrupt("peer record row"))?, key))
}

impl Record {
    fn encode(&self) -> Vec<u8> {
        let mut w = W::new();
        w.raw(&self.r);
        w.raw(self.node.as_bytes());
        w.u64(self.used).u64(self.row_bytes);
        w.take()
    }

    fn decode(id: RecordId, b: &[u8]) -> Result<Record, Error> {
        let mut r = R::new(b);
        let key: [u8; 32] = r.array()?;
        let node = Tid::from_bytes(r.array()?);
        let (used, row_bytes) = (r.u64()?, r.u64()?);
        r.end()?;
        Ok(Record { id, r: key, node, used, row_bytes })
    }

    /// The bytes this record's rows take: what `RECORD_BUDGET` counts.
    fn cost(&self) -> u64 {
        let core = self.encode().len() + CORE.len() + 16;
        let things = THING.len() + TID_LEN + 16;
        let used = USED.len() + 8 + 16;
        (core + things + used) as u64 + self.row_bytes
    }
}

/// A row's share of the budget, its index row included.
fn row_bytes(key: &[u8], value: &[u8]) -> u64 {
    (2 * key.len() + value.len()) as u64
}

/// A record-wide row's share of the budget (it has no index row).
fn wide_bytes(key: &[u8], value: &[u8]) -> u64 {
    (key.len() + value.len()) as u64
}

impl Transaction<'_> {
    fn record_meta(&mut self) -> Result<(u64, u64), Error> {
        let Some(v) = self.cat_get(META)? else { return Ok((0, 0)) };
        let mut r = R::new(&v);
        let m = (r.u64()?, r.u64()?);
        r.end()?;
        Ok(m)
    }

    fn record_put_meta(&mut self, total: u64, seq: u64) -> Result<(), Error> {
        self.cat_put_to(META, W::new().u64(total).u64(seq).take(), Shred::No, false)
    }

    /// Writes `rec` and its total, given what it cost before (0: new).
    fn record_store(&mut self, rec: &Record, before: u64) -> Result<(), Error> {
        self.cat_put_to(&core_key(&rec.id), rec.encode(), Shred::Yes, false)?;
        let (total, seq) = self.record_meta()?;
        self.record_put_meta(total.saturating_sub(before).saturating_add(rec.cost()), seq)
    }

    fn record_next_used(&mut self) -> Result<u64, Error> {
        let (total, seq) = self.record_meta()?;
        let seq = seq + 1;
        self.record_put_meta(total, seq)?;
        Ok(seq)
    }

    /// The record `id`.
    pub fn record(&mut self, id: &RecordId) -> Result<Option<Record>, Error> {
        self.cat_get(&core_key(id))?.map(|b| Record::decode(*id, &b)).transpose()
    }

    /// A new record with pair key `r` of the peer that proved node thing `node`, the most recently used.
    pub fn record_create(&mut self, r: [u8; 32], node: &Tid) -> Result<RecordId, Error> {
        let mut id = [0u8; 16];
        self.rng().fill_bytes(&mut id);
        let used = self.record_next_used()?;
        let rec = Record { id, r, node: *node, used, row_bytes: 0 };
        self.cat_put_to(&thing_key(node, &id), Vec::new(), Shred::No, false)?;
        self.cat_put_to(&used_key(used, &id), Vec::new(), Shred::No, false)?;
        self.record_store(&rec, 0)?;
        Ok(id)
    }

    /// Every record kept. O(records): what a start indexes (osis-sync's opens: records by
    /// acknowledgement position).
    pub fn records_all(&mut self) -> Result<Vec<Record>, Error> {
        let mut out = Vec::new();
        self.cat_each(CORE, |_, k, v| {
            out.push(Record::decode(tail(&k)?, &v)?);
            Ok(())
        })?;
        Ok(out)
    }

    /// The records of node thing `node`, most recently used first. O(those).
    pub fn records_of(&mut self, node: &Tid) -> Result<Vec<Record>, Error> {
        let mut ids = Vec::new();
        self.cat_each(&[THING, node.as_bytes()].concat(), |_, k, _| {
            ids.push(tail(&k)?);
            Ok(())
        })?;
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            out.extend(self.record(&id)?);
        }
        out.sort_by_key(|r| std::cmp::Reverse(r.used));
        Ok(out)
    }

    /// `id` was taken by a connection: it becomes the most recently used.
    pub fn record_used(&mut self, id: &RecordId) -> Result<(), Error> {
        let Some(mut rec) = self.record(id)? else { return Err(Error::Corrupt("peer record")) };
        let before = rec.cost();
        self.cat_remove(&used_key(rec.used, id), Shred::No)?;
        rec.used = self.record_next_used()?;
        self.cat_put_to(&used_key(rec.used, id), Vec::new(), Shred::No, false)?;
        self.record_store(&rec, before)
    }

    /// Module `tag`'s row `key` about unit `l` in record `id` (one owner per tag), with its
    /// index rows, in this transaction; counted in the record's
    /// bytes, gone with the record or with `l`. A record that is gone takes nothing: what it
    /// would say of the peer went with it.
    pub fn record_put_row(&mut self, id: &RecordId, tag: u8, l: &Unit, key: &[u8], val: Vec<u8>) -> Result<(), Error> {
        if self.record_put(id, row_key(id, tag, l, key), val, row_bytes)? != Some(true) {
            return Ok(());
        }
        for p in BTreeSet::from([about_prefix(l, tag), with_row_prefix(l, tag, key)]) {
            let k = [&p[..], id].concat();
            if self.cat_get(&k)?.is_none() {
                self.cat_put_to(&k, Vec::new(), Shred::No, false)?;
            }
        }
        Ok(())
    }

    /// Puts row `k` of record `id`, its share of the budget by `bytes`: whether it is new. None,
    /// writing nothing, when the record is gone.
    fn record_put(&mut self, id: &RecordId, k: Vec<u8>, val: Vec<u8>, bytes: fn(&[u8], &[u8]) -> u64) -> Result<Option<bool>, Error> {
        let Some(mut rec) = self.record(id)? else { return Ok(None) };
        let before = rec.cost();
        let old = self.cat_get(&k)?.map(|old| bytes(&k, &old));
        rec.row_bytes = rec.row_bytes.saturating_sub(old.unwrap_or(0)) + bytes(&k, &val);
        self.cat_put_to(&k, val, Shred::Yes, false)?;
        self.record_store(&rec, before)?;
        Ok(Some(old.is_none()))
    }

    /// Removes row `k` of record `id`, its share of the budget by `bytes`; whether it was there.
    fn record_drop(&mut self, id: &RecordId, k: &[u8], bytes: fn(&[u8], &[u8]) -> u64) -> Result<bool, Error> {
        let Some(old) = self.cat_get(k)? else { return Ok(false) };
        self.cat_remove(k, Shred::Yes)?;
        if let Some(mut rec) = self.record(id)? {
            let before = rec.cost();
            rec.row_bytes = rec.row_bytes.saturating_sub(bytes(k, &old));
            self.record_store(&rec, before)?;
        }
        Ok(true)
    }

    pub fn record_get_row(&mut self, id: &RecordId, tag: u8, l: &Unit, key: &[u8]) -> Result<Option<Vec<u8>>, Error> {
        self.cat_get(&row_key(id, tag, l, key))
    }

    /// Removes module `tag`'s row `key` about `l` in record `id`; whether it was there.
    pub fn record_remove_row(&mut self, id: &RecordId, tag: u8, l: &Unit, key: &[u8]) -> Result<bool, Error> {
        let gone = self.record_drop(id, &row_key(id, tag, l, key), row_bytes)?;
        if gone && !key.is_empty() {
            self.cat_remove(&[&with_row_prefix(l, tag, key)[..], id].concat(), Shred::No)?;
        }
        if gone && !self.cat_any(&[ROW, id, &[tag], &l.to_bytes()].concat())? {
            self.cat_remove(&[&about_prefix(l, tag)[..], id].concat(), Shred::No)?;
        }
        Ok(gone)
    }

    /// Module `tag`'s rows about `l` in record `id`, by key, from `from` on, at most `limit`.
    /// Costs what it returns.
    pub fn record_rows(&mut self, id: &RecordId, tag: u8, l: &Unit, from: &[u8], limit: usize) -> Result<Vec<crate::KeyValue>, Error> {
        let prefix = [ROW, id, &[tag], &l.to_bytes()].concat();
        Ok(self.cat_scan(&prefix, from, limit)?.into_iter().map(|(k, v)| (k.get(prefix.len()..).unwrap_or_default().to_vec(), v)).collect())
    }

    /// Module `tag`'s rows in record `id` about every unit, by unit and key. Costs what it
    /// returns.
    pub fn record_tag_rows(&mut self, id: &RecordId, tag: u8) -> Result<Vec<RecordRow>, Error> {
        let prefix = [ROW, id, &[tag]].concat();
        let mut out = Vec::new();
        self.cat_each(&prefix, |_, k, v| {
            let (_, l, key) = row_parts(k.get(ROW.len() + 16..).unwrap_or_default())?;
            out.push((l, key.to_vec(), v));
            Ok(())
        })?;
        Ok(out)
    }

    /// The records holding module `tag`'s row `key` about `l`, at most `limit`. Costs what it
    /// returns.
    pub fn records_with_row(&mut self, l: &Unit, tag: u8, key: &[u8], limit: usize) -> Result<Vec<RecordId>, Error> {
        self.cat_scan(&with_row_prefix(l, tag, key), b"", limit)?.iter().map(|(k, _)| tail(k)).collect()
    }

    /// The units and records of module `tag`'s rows `key` (not empty). Costs what it returns.
    pub fn records_with_key(&mut self, tag: u8, key: &[u8]) -> Result<Vec<(Unit, RecordId)>, Error> {
        let prefix = keyed_prefix(tag, key);
        let bad = || Error::Corrupt("peer record row index");
        self.cat_scan(&prefix, b"", usize::MAX)?.iter().map(|(k, _)| {
            let l = k.get(prefix.len()..).and_then(|x| x.first_chunk::<UNIT_LEN>()).and_then(|x| Unit::from_bytes(x)).ok_or_else(bad)?;
            Ok((l, tail(k)?))
        }).collect()
    }

    /// Whether some record holds module `tag`'s row `key` about `l`: moves only as that turns
    /// (`cat_any`: a record's row coming or going while another stands moves nothing).
    pub fn records_any_row(&mut self, l: &Unit, tag: u8, key: &[u8]) -> Result<bool, Error> {
        self.cat_any(&with_row_prefix(l, tag, key))
    }

    /// Module `tag`'s row `key` about record `id` as a whole (no unit), in this transaction;
    /// counted in the record's bytes, gone with the record. A record that is gone takes nothing.
    pub fn record_put_wide_row(&mut self, id: &RecordId, tag: u8, key: &[u8], val: Vec<u8>) -> Result<(), Error> {
        self.record_put(id, wide_key(id, tag, key), val, wide_bytes).map(drop)
    }

    pub fn record_get_wide_row(&mut self, id: &RecordId, tag: u8, key: &[u8]) -> Result<Option<Vec<u8>>, Error> {
        self.cat_get(&wide_key(id, tag, key))
    }

    /// Removes module `tag`'s record-wide row `key` in record `id`; whether it was there.
    pub fn record_remove_wide_row(&mut self, id: &RecordId, tag: u8, key: &[u8]) -> Result<bool, Error> {
        self.record_drop(id, &wide_key(id, tag, key), wide_bytes)
    }

    /// Module `tag`'s record-wide rows in record `id`, by key. Costs what it returns.
    pub fn record_wide_rows(&mut self, id: &RecordId, tag: u8) -> Result<Vec<crate::KeyValue>, Error> {
        let prefix = [WIDE, id, &[tag]].concat();
        let mut out = Vec::new();
        self.cat_each(&prefix, |_, k, v| {
            out.push((k.get(prefix.len()..).unwrap_or_default().to_vec(), v));
            Ok(())
        })?;
        Ok(out)
    }

    /// The node stopped holding `l`: every module row about it leaves every record, in this one
    /// transaction, but those under the tags `but`: rows their module removes itself, in the
    /// write that says what their going owes the record's peer. O(rows about it).
    pub fn records_forget_unit(&mut self, l: &Unit, but: &[u8]) -> Result<(), Error> {
        let prefix = [ABOUT, &l.to_bytes()].concat();
        self.cat_each(&prefix, |t, k, _| {
            let tag = *k.get(prefix.len()).ok_or(Error::Corrupt("peer record row index"))?;
            if but.contains(&tag) {
                return Ok(());
            }
            let id: RecordId = tail(&k)?;
            for (key, _) in t.record_rows(&id, tag, l, b"", usize::MAX)? {
                t.record_remove_row(&id, tag, l, &key)?;
            }
            Ok(())
        })
    }

    /// Removes a record and every row of it.
    fn record_delete(&mut self, rec: Record) -> Result<(), Error> {
        let before = rec.cost();
        let id = rec.id;
        self.cat_each(&[ROW, &id].concat(), |t, k, _| {
            let (tag, l, key) = row_parts(k.get(ROW.len() + 16..).unwrap_or_default())?;
            for p in BTreeSet::from([about_prefix(&l, tag), with_row_prefix(&l, tag, key)]) {
                t.cat_remove(&[&p[..], &id].concat(), Shred::No)?;
            }
            t.cat_remove(&k, Shred::Yes).map(drop)
        })?;
        self.cat_each(&[WIDE, &id].concat(), |t, k, _| t.cat_remove(&k, Shred::Yes).map(drop))?;
        self.cat_remove(&thing_key(&rec.node, &id), Shred::No)?;
        self.cat_remove(&used_key(rec.used, &id), Shred::No)?;
        self.cat_remove(&core_key(&id), Shred::Yes)?;
        let (total, seq) = self.record_meta()?;
        self.record_put_meta(total.saturating_sub(before), seq)
    }

    /// Removes record `id` and every row of it; whether it was kept. O(its rows).
    pub fn record_remove(&mut self, id: &RecordId) -> Result<bool, Error> {
        let Some(rec) = self.record(id)? else { return Ok(false) };
        self.record_delete(rec)?;
        Ok(true)
    }

    /// Bytes of records kept (what `RECORD_BUDGET` bounds).
    pub fn records_total(&mut self) -> Result<u64, Error> {
        Ok(self.record_meta()?.0)
    }

    /// Drops least recently used records not in `in_use` until the total fits `budget`, each with
    /// every row of it. If every record left is in use the total stays over: a record in use is
    /// not dropped from under its connection. Returns the records that went (what their peers
    /// brought and that was charged to them goes too: the caller tells the owner, osis-sync's
    /// store `gone`). O(records dropped and skipped).
    pub fn records_evict(&mut self, budget: u64, in_use: &BTreeSet<RecordId>) -> Result<Vec<RecordId>, Error> {
        let mut evicted = Vec::new();
        let mut from: Vec<u8> = Vec::new();
        while self.record_meta()?.0 > budget {
            let rows = self.cat_scan(USED, &from, PAGE)?;
            let n = rows.len();
            for (k, _) in rows {
                let (seq, id) = (k.get(2..10).and_then(|x| x.try_into().ok()).map(u64::from_be_bytes).ok_or(Error::Corrupt("peer record key"))?, tail(&k)?);
                from = [&seq.to_be_bytes()[..], &id, &[0]].concat();
                if in_use.contains(&id) {
                    continue;
                }
                if let Some(rec) = self.record(&id)? {
                    self.record_delete(rec)?;
                    evicted.push(id);
                }
                if self.record_meta()?.0 <= budget {
                    return Ok(evicted);
                }
            }
            // the last page read: every record left is in use
            if n < PAGE {
                break;
            }
        }
        Ok(evicted)
    }
}
