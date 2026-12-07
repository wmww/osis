//! The node log (spec/sync-streams.md §3): one durable sequence of events over
//! every unit a store holds, written in the transaction that makes each event true.
//!
//! The rule: a cursor names a position of this store's own history, and what it covers is
//! everything at or below that position. So:
//! - Every event gets the next position; a position is never reused by this history.
//! - Retention is compaction, never trimming by position: a slot holds a subject's one latest
//!   event (an entry's add or stamp, its deletion, a unit's head or its began event), so an earlier event of
//!   the subject goes when a later one is logged; a deletion event goes `TOMBSTONE_LIFETIME`
//!   after it was logged. A listing from the start is then the live set plus recent deletions.
//! - An incarnation is a run of positions of one store history. The first log append after a
//!   store start draws a new one and records the end of the one before; a start that appends
//!   nothing costs nothing. A store restored from a backup, or a copy running beside the
//!   original, is told apart by exactly this: its next append ends the old incarnation at the
//!   position it holds, so a cursor past that from the lost store, or naming a sibling's
//!   incarnation, is on no history this store has (`Valid` of core/test/tla/net/NetStream.tla).
//!
//! Rows, all catalog rows under `kind::LOG`:
//! `m` meta (cursor key, current incarnation, end position); `n` the ended incarnations;
//! `z` the deletion horizon (`log_horizon`);
//! `e pos` an event; `I unit pos` the same event indexed by its unit, so one unit's events
//! read without the others' (a join from the start costs that unit's events, not the log's);
//! `i unit blob` an entry's slot (its latest event's position and the
//! position it was first logged at); `h unit` a head's slot; `b unit` the slot of the unit's
//! began event (the start of its incarnation here, `log_began`); `d at pos` the deletion events by
//! when they were logged, for the sweep. Whether this open of the store has
//! drawn is the pager's `Meta::log_drawn`, memory only and carried in the transaction, so a
//! suspended transaction may append.
//!
//! Rows hold positions and IDs only (a blob ID is no fingerprint and names a deleted blob's
//! ciphertext in the blob area anyway, notes/local-store.md): an overwrite, and a subject's
//! event replaced by its later one, shred nothing; a subject's removal (the sweep, `log_forget`)
//! shreds.

use crate::codec::{R, W};
use crate::store::{PAGE, Shred, Transaction, kind, tail};
use crate::Error;
use osis_base::format::TOMBSTONE_LIFETIME_MS;
use osis_base::BlobId;
use osis_blob::{UNIT_LEN, Unit};
use osis_crypto::aead::{self, NONCE_LEN, TAG_LEN};

/// Ended incarnations kept by default (`StoreConfig::incarnations_kept`), oldest evicted
/// (spec/wire.md §2 `INCARNATIONS_KEPT`). Resource
/// bound: 0 makes every cursor from before an appending start no cursor (correct, one listing
/// per peer), infinity is disk growing with appending starts. 24 bytes each, one per start that
/// appends: at 50 such starts a day the cap is 82 days and 98 KB.
pub const INCARNATIONS_KEPT: usize = 4096;

const PLAIN_LEN: usize = 16 + 8;
/// The bytes of a cursor: opaque to whoever holds one.
pub const CURSOR_LEN: usize = NONCE_LEN + PLAIN_LEN + TAG_LEN;

const META: &[u8] = &[kind::LOG, b'm'];
const ENDED: &[u8] = &[kind::LOG, b'n'];
/// The deletion horizon: the highest position a deletion event the sweep dropped held.
const HORIZON: &[u8] = &[kind::LOG, b'z'];
const EVENT: &[u8] = &[kind::LOG, b'e'];
/// An event by its unit: `I unit pos`, empty.
const BY_SYNC: &[u8] = &[kind::LOG, b'I'];
const ENTRY_SLOT: &[u8] = &[kind::LOG, b'i'];
const HEAD_SLOT: &[u8] = &[kind::LOG, b'h'];
const BEGAN_SLOT: &[u8] = &[kind::LOG, b'b'];
const DELETED: &[u8] = &[kind::LOG, b'd'];

/// What a node log event says of its unit. The entry's wrap and stamp, or the head's step,
/// are read from what the node holds when the event is served.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeEvent {
    /// An entry became servable here (its row and its bytes both held), or the wrap or stamp of
    /// one that is changed. An entry whose bytes have not arrived has no event: nothing serves it.
    Added(Unit, BlobId),
    /// An entry left the node. `at` (wall ms) only ages the event.
    Deleted { unit: Unit, blob: BlobId, at: u64 },
    /// The unit's head moved.
    Head(Unit),
    /// The store began holding the unit: the unit's log here starts a new incarnation, nothing
    /// of an earlier one kept (spec/sync-streams.md §3).
    Began(Unit),
}

/// An event and its position, which stays in this store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoggedEvent {
    pub pos: u64,
    pub event: NodeEvent,
}

/// A page of the log (`Transaction::log_read`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogRead {
    pub events: Vec<LoggedEvent>,
    /// Where the next read goes on from. `None` only for a log with nothing ever appended.
    pub cursor: Option<Vec<u8>>,
    /// The cursor given was no cursor: these are events from the start.
    pub whole: bool,
    pub more: bool,
}

struct Meta {
    /// Drawn with the log and never replaced: a cursor another log sealed does not open.
    key: [u8; 32],
    incarnation: [u8; 16],
    end: u64,
}

impl Meta {
    fn encode(&self) -> Vec<u8> {
        W::new().raw(&self.key).raw(&self.incarnation).u64(self.end).take()
    }

    fn decode(b: &[u8]) -> Result<Meta, Error> {
        let mut r = R::new(b);
        let m = Meta { key: r.array()?, incarnation: r.array()?, end: r.u64()? };
        r.end()?;
        Ok(m)
    }
}

fn pos_key(prefix: &[u8], pos: u64) -> Vec<u8> {
    [prefix, &pos.to_be_bytes()].concat()
}

fn entry_slot(l: &Unit, b: &BlobId) -> Vec<u8> {
    [ENTRY_SLOT, &l.to_bytes(), &b.0].concat()
}

fn head_slot(l: &Unit) -> Vec<u8> {
    [HEAD_SLOT, &l.to_bytes()].concat()
}

fn began_slot(l: &Unit) -> Vec<u8> {
    [BEGAN_SLOT, &l.to_bytes()].concat()
}

fn by_sync_key(l: &Unit, pos: u64) -> Vec<u8> {
    [BY_SYNC, &l.to_bytes(), &pos.to_be_bytes()].concat()
}

fn deleted_key(at: u64, pos: u64) -> Vec<u8> {
    [DELETED, &at.to_be_bytes(), &pos.to_be_bytes()].concat()
}

/// An entry slot's extra: the position the entry was first logged at, the earlier one kept.
fn first_logged(pos: u64, old: Option<&[u8]>) -> Vec<u8> {
    old.filter(|o| o.len() == 8).map_or_else(|| pos.to_be_bytes().to_vec(), <[u8]>::to_vec)
}

fn pos_value(v: &[u8]) -> Result<u64, Error> {
    let mut r = R::new(v);
    let p = r.u64()?;
    r.end()?;
    Ok(p)
}

/// A slot's latest event position.
fn slot_pos(v: &[u8]) -> Result<u64, Error> {
    R::new(v.get(..8).ok_or(Error::Corrupt("node log slot"))?).u64()
}

fn encode_event(e: &NodeEvent) -> Vec<u8> {
    match e {
        NodeEvent::Added(l, b) => W::new().u8(0).raw(&l.to_bytes()).raw(&b.0).take(),
        NodeEvent::Deleted { unit, blob, at } => W::new().u8(1).raw(&unit.to_bytes()).raw(&blob.0).u64(*at).take(),
        NodeEvent::Head(l) => W::new().u8(2).raw(&l.to_bytes()).take(),
        NodeEvent::Began(l) => W::new().u8(3).raw(&l.to_bytes()).take(),
    }
}

/// A unit's key bytes read back.
fn unit(b: [u8; UNIT_LEN]) -> Result<Unit, Error> {
    Unit::from_bytes(&b).ok_or(Error::Corrupt("node log unit"))
}

fn decode_event(v: &[u8]) -> Result<NodeEvent, Error> {
    let mut r = R::new(v);
    let e = match r.u8()? {
        0 => NodeEvent::Added(unit(r.array::<UNIT_LEN>()?)?, BlobId(r.array()?)),
        1 => NodeEvent::Deleted { unit: unit(r.array::<UNIT_LEN>()?)?, blob: BlobId(r.array()?), at: r.u64()? },
        2 => NodeEvent::Head(unit(r.array::<UNIT_LEN>()?)?),
        3 => NodeEvent::Began(unit(r.array::<UNIT_LEN>()?)?),
        _ => return Err(Error::Corrupt("node log event")),
    };
    r.end()?;
    Ok(e)
}

impl NodeEvent {
    /// The unit the event is of.
    pub fn unit(&self) -> Unit {
        match self {
            NodeEvent::Added(l, _) | NodeEvent::Head(l) | NodeEvent::Began(l) => *l,
            NodeEvent::Deleted { unit, .. } => *unit,
        }
    }
}

impl Transaction<'_> {
    /// The ended incarnations, oldest first.
    fn log_ended(&mut self) -> Result<Vec<([u8; 16], u64)>, Error> {
        let v = self.cat_get(ENDED)?.unwrap_or_default();
        let mut r = R::new(&v);
        let mut out = Vec::new();
        while !r.is_empty() {
            out.push((r.array()?, r.u64()?));
        }
        Ok(out)
    }

    fn log_meta(&mut self) -> Result<Option<Meta>, Error> {
        self.cat_get(META)?.map(|b| Meta::decode(&b)).transpose()
    }

    fn log_put_meta(&mut self, m: &Meta) -> Result<(), Error> {
        self.cat_put_to(META, m.encode(), Shred::No, false)
    }

    /// The meta row, this start's incarnation drawn: the first durable advance of a start.
    fn log_started(&mut self) -> Result<Meta, Error> {
        let drawn = self.log_drawn();
        let m = match self.log_meta()? {
            Some(mut m) => {
                if !drawn {
                    let mut ended = self.log_ended()?;
                    ended.push((m.incarnation, m.end));
                    let extra = ended.len().saturating_sub(self.cfg().incarnations_kept);
                    ended.drain(..extra);
                    let mut w = W::new();
                    for (id, end) in &ended {
                        w.raw(id).u64(*end);
                    }
                    self.cat_put_to(ENDED, w.take(), Shred::No, false)?;
                    self.rng().fill_bytes(&mut m.incarnation);
                }
                m
            }
            None => {
                let mut m = Meta { key: [0; 32], incarnation: [0; 16], end: 0 };
                self.rng().fill_bytes(&mut m.key);
                self.rng().fill_bytes(&mut m.incarnation);
                m
            }
        };
        // gone with this open of the store, by a reopen or a crash alike
        self.set_log_drawn();
        Ok(m)
    }

    /// The next position, the incarnation drawn at a start's first.
    fn log_advance(&mut self) -> Result<u64, Error> {
        let mut m = self.log_started()?;
        m.end += 1;
        self.log_put_meta(&m)?;
        Ok(m.end)
    }

    /// The log's end: the position an append last gave, 0 before any.
    pub fn log_end(&mut self) -> Result<u64, Error> {
        Ok(self.log_meta()?.map_or(0, |m| m.end))
    }

    /// Removes the event at `pos` with what ages it. The caller handles the slot.
    fn log_drop_event(&mut self, pos: u64, shred: Shred) -> Result<(), Error> {
        let key = pos_key(EVENT, pos);
        if let Some(v) = self.cat_get(&key)? {
            let e = decode_event(&v)?;
            if let NodeEvent::Deleted { at, .. } = e {
                self.cat_remove(&deleted_key(at, pos), shred)?;
            }
            self.cat_remove(&by_sync_key(&e.unit(), pos), shred)?;
            self.cat_remove(&key, shred)?;
        }
        Ok(())
    }

    /// Places an event at the next position, its subject's earlier event going; `extra` (of the
    /// position and the slot's earlier extra) follows the position in the slot. It joins this
    /// transaction, so it is durable exactly when the effect written beside it is.
    fn log_place(&mut self, slot: Vec<u8>, e: NodeEvent, extra: impl FnOnce(u64, Option<&[u8]>) -> Vec<u8>) -> Result<u64, Error> {
        let pos = self.log_advance()?;
        let old = self.cat_get(&slot)?;
        // the subject's earlier event is replaced, not removed: it names what the new one does
        if let Some(v) = &old {
            self.log_drop_event(slot_pos(v)?, Shred::No)?;
        }
        let extra = extra(pos, old.as_ref().and_then(|v| v.get(8..)));
        // an overwrite keeps the slot's key: what it replaces is positions, so it shreds nothing
        // (removals do)
        self.cat_put_to(&slot, W::new().u64(pos).raw(&extra).take(), Shred::No, false)?;
        self.cat_put_to(&pos_key(EVENT, pos), encode_event(&e), Shred::No, false)?;
        self.cat_put_to(&by_sync_key(&e.unit(), pos), Vec::new(), Shred::No, false)?;
        if let NodeEvent::Deleted { at, .. } = e {
            self.cat_put_to(&deleted_key(at, pos), Vec::new(), Shred::No, false)?;
        }
        Ok(pos)
    }

    /// Logs that an entry became servable or its wrap or stamp changed. Returns its position.
    pub fn log_added(&mut self, l: Unit, b: BlobId) -> Result<u64, Error> {
        self.log_place(entry_slot(&l, &b), NodeEvent::Added(l, b), first_logged)
    }

    /// The position an entry was first logged at, kept while its slot is (its later events move
    /// only the latest): `None` with none in the log. What a member ended at `until` is served
    /// (spec/sync-opens.md §6).
    pub fn log_entry_first(&mut self, l: &Unit, b: &BlobId) -> Result<Option<u64>, Error> {
        let Some(v) = self.cat_get(&entry_slot(l, b))? else { return Ok(None) };
        Ok(Some(pos_value(v.get(8..).ok_or(Error::Corrupt("node log slot"))?)?))
    }

    /// Logs that an entry left the node at `at` (wall ms). Returns its position.
    pub fn log_deleted(&mut self, unit: Unit, blob: BlobId, at: u64) -> Result<u64, Error> {
        self.log_place(entry_slot(&unit, &blob), NodeEvent::Deleted { unit, blob, at }, first_logged)
    }

    /// Drops an entry's slot and event with no deletion event: it left by a rule every holder
    /// applies alone (its expiry), so no reader needs telling. Whether it was in the log.
    pub fn log_remove(&mut self, l: &Unit, b: &BlobId) -> Result<bool, Error> {
        let slot = entry_slot(l, b);
        let Some(v) = self.cat_get(&slot)? else { return Ok(false) };
        self.log_drop_event(slot_pos(&v)?, Shred::Yes)?;
        self.cat_remove(&slot, Shred::Yes)?;
        Ok(true)
    }

    /// Logs a head event only if `head` is not the head last logged for `l`. Whether it did.
    pub fn log_head(&mut self, l: Unit, head: &[u8; 32]) -> Result<bool, Error> {
        let slot = head_slot(&l);
        if self.cat_get(&slot)?.is_some_and(|v| v.get(8..) == Some(head.as_slice())) {
            return Ok(false);
        }
        self.log_place(slot, NodeEvent::Head(l), |_, _| head.to_vec())?;
        Ok(true)
    }

    /// Logs that the store began holding `l`, once per incarnation of `l`'s log here: nothing
    /// while its began event stands (`log_forget` drops it). Whether it logged.
    pub fn log_began(&mut self, l: Unit) -> Result<bool, Error> {
        let slot = began_slot(&l);
        if self.cat_get(&slot)?.is_some() {
            return Ok(false);
        }
        self.log_place(slot, NodeEvent::Began(l), |_, _| Vec::new())?;
        Ok(true)
    }

    /// Every unit's last logged head.
    pub fn log_heads(&mut self) -> Result<Vec<(Unit, [u8; 32])>, Error> {
        let mut out = Vec::new();
        self.cat_each(HEAD_SLOT, |_, k, v| {
            let head: [u8; 32] = v.get(8..).and_then(|x| x.try_into().ok()).ok_or(Error::Corrupt("node log slot"))?;
            out.push((unit(tail::<UNIT_LEN>(&k)?)?, head));
            Ok(())
        })?;
        Ok(out)
    }

    /// Drops a unit's every event and slot, with no deletion event: the node stopped holding
    /// it, which says nothing of the entries.
    pub fn log_forget(&mut self, l: Unit) -> Result<(), Error> {
        self.cat_each(&[ENTRY_SLOT, &l.to_bytes()].concat(), |t, k, v| {
            t.log_drop_event(slot_pos(&v)?, Shred::Yes)?;
            t.cat_remove(&k, Shred::Yes).map(drop)
        })?;
        for slot in [head_slot(&l), began_slot(&l)] {
            if let Some(v) = self.cat_get(&slot)? {
                self.log_drop_event(slot_pos(&v)?, Shred::Yes)?;
                self.cat_remove(&slot, Shred::Yes)?;
            }
        }
        Ok(())
    }

    /// Drops deletion events past `TOMBSTONE_LIFETIME` at `now` (at most `PAGE` a call).
    /// Whether more remain to look at.
    pub fn log_sweep(&mut self, now: u64) -> Result<bool, Error> {
        // only the deletion events past their lifetime are read: keys `DELETED || at || pos`
        let Some(end) = now.checked_sub(TOMBSTONE_LIFETIME_MS).and_then(|x| x.checked_add(1)) else { return Ok(false) };
        let rows = self.cat_scan_to(DELETED, [DELETED, &end.to_be_bytes()].concat(), PAGE)?;
        let full = rows.len() == PAGE;
        for (k, _) in rows {
            let mut r = R::new(k.get(2..).ok_or(Error::Corrupt("node log"))?);
            let (_at, pos) = (r.u64()?, r.u64()?);
            let Some(v) = self.cat_get(&pos_key(EVENT, pos))? else {
                self.cat_remove(&k, Shred::Yes)?;
                continue;
            };
            if let NodeEvent::Deleted { unit, blob, .. } = decode_event(&v)? {
                self.cat_remove(&entry_slot(&unit, &blob), Shred::Yes)?;
            }
            self.log_drop_event(pos, Shred::Yes)?;
            if pos > self.log_horizon()? {
                self.cat_put_to(HORIZON, pos.to_be_bytes().to_vec(), Shred::No, false)?;
            }
        }
        Ok(full)
    }

    /// The deletion horizon: a position below it may have had deletion events the sweep has
    /// dropped since, so a reader at such a position does not hear of those deletions by reading
    /// on (spec/sync-streams.md §4 Reading: a listing from the start, marked trimmed, tells it). 0 while
    /// none was dropped.
    pub fn log_horizon(&mut self) -> Result<u64, Error> {
        self.cat_get(HORIZON)?.map_or(Ok(0), |v| pos_value(&v))
    }

    /// When `log_sweep` next has a deletion event to drop: `None` with none held.
    pub fn log_next_due(&mut self) -> Result<Option<u64>, Error> {
        let Some((k, _)) = self.cat_scan(DELETED, b"", 1)?.into_iter().next() else { return Ok(None) };
        let at = R::new(k.get(2..).ok_or(Error::Corrupt("node log"))?).u64()?;
        Ok(Some(at.saturating_add(TOMBSTONE_LIFETIME_MS)))
    }

    fn seal_cursor(&mut self, m: &Meta, pos: u64) -> Result<Vec<u8>, Error> {
        let mut nonce = [0u8; NONCE_LEN];
        self.rng().fill_bytes(&mut nonce);
        let plain = W::new().raw(&m.incarnation).u64(pos).take();
        let sealed = aead::seal(&m.key, &nonce, &[], &plain).map_err(|_| Error::Corrupt("node log cursor"))?;
        Ok([nonce.as_slice(), &sealed].concat())
    }

    /// A cursor for position `pos` of this store's history, naming the current incarnation.
    /// `None` past the end, and for a log with nothing ever appended.
    pub fn log_cursor(&mut self, pos: u64) -> Result<Option<Vec<u8>>, Error> {
        let Some(m) = self.log_meta()? else { return Ok(None) };
        if pos > m.end {
            return Ok(None);
        }
        self.seal_cursor(&m, pos).map(Some)
    }

    /// The position a cursor names on this store's history. `None` is no cursor: it does not
    /// open, is past the log's end, or names an incarnation this store's history does not hold
    /// at that position.
    pub fn log_position(&mut self, cursor: &[u8]) -> Result<Option<u64>, Error> {
        let Some(m) = self.log_meta()? else { return Ok(None) };
        if cursor.len() != CURSOR_LEN {
            return Ok(None);
        }
        let Some((nonce, sealed)) = cursor.split_at_checked(NONCE_LEN) else { return Ok(None) };
        let Ok(nonce) = <[u8; NONCE_LEN]>::try_from(nonce) else { return Ok(None) };
        let Ok(plain) = aead::open(&m.key, &nonce, &[], sealed) else { return Ok(None) };
        let mut r = R::new(&plain);
        let (incarnation, pos): ([u8; 16], u64) = (r.array()?, r.u64()?);
        r.end()?;
        if pos > m.end {
            return Ok(None);
        }
        if incarnation == m.incarnation {
            return Ok(Some(pos));
        }
        Ok(self.log_ended()?.iter().find(|(id, _)| *id == incarnation).filter(|(_, end)| pos <= *end).map(|_| pos))
    }

    /// Up to `limit` events after position `after` in log order, and the position the read
    /// covers: its last event's when more remain, else the log's end. Costs what it returns.
    fn log_after(&mut self, after: u64, limit: usize) -> Result<(Vec<LoggedEvent>, u64, bool), Error> {
        let end = self.log_end()?;
        let rows = self.cat_scan(EVENT, &after.saturating_add(1).to_be_bytes(), limit.saturating_add(1))?;
        let more = rows.len() > limit;
        let mut events = Vec::with_capacity(rows.len().min(limit));
        for (k, v) in rows.into_iter().take(limit) {
            let pos = R::new(k.get(2..).ok_or(Error::Corrupt("node log"))?).u64()?;
            events.push(LoggedEvent { pos, event: decode_event(&v)? });
        }
        let at = if more { events.last().map_or(after, |e| e.pos) } else { end.max(after) };
        Ok((events, at, more))
    }

    /// Up to `limit` events of unit `l` after `cursor` in log order, or from the start with no
    /// cursor or one that is no cursor (`whole`): a join. The cursor returned covers `l` alone.
    /// Costs what it returns, however many events other units hold.
    pub fn log_read_sync(&mut self, l: &Unit, cursor: Option<&[u8]>, limit: usize) -> Result<LogRead, Error> {
        let Some(m) = self.log_meta()? else {
            return Ok(LogRead { whole: true, ..LogRead::default() });
        };
        let after = cursor.map(|c| self.log_position(c)).transpose()?.flatten();
        let prefix = [BY_SYNC, &l.to_bytes()].concat();
        let rows = self.cat_scan(&prefix, &after.unwrap_or(0).saturating_add(1).to_be_bytes(), limit.saturating_add(1))?;
        let more = rows.len() > limit;
        let mut events = Vec::with_capacity(rows.len().min(limit));
        for (k, _) in rows.into_iter().take(limit) {
            let pos = u64::from_be_bytes(tail(&k)?);
            let v = self.cat_get(&pos_key(EVENT, pos))?.ok_or(Error::Corrupt("node log index"))?;
            events.push(LoggedEvent { pos, event: decode_event(&v)? });
        }
        let at = if more { events.last().map_or(0, |e| e.pos) } else { m.end };
        let cursor = Some(self.seal_cursor(&m, at.max(after.unwrap_or(0)))?);
        Ok(LogRead { events, cursor, whole: after.is_none(), more })
    }

    /// Up to `limit` events after `cursor` in log order, or from the start with no cursor or one
    /// that is no cursor (`whole`). Costs what it returns, however large the log.
    pub fn log_read(&mut self, cursor: Option<&[u8]>, limit: usize) -> Result<LogRead, Error> {
        let Some(m) = self.log_meta()? else {
            return Ok(LogRead { whole: true, ..LogRead::default() });
        };
        let after = cursor.map(|c| self.log_position(c)).transpose()?.flatten();
        let (events, at, more) = self.log_after(after.unwrap_or(0), limit)?;
        let cursor = Some(self.seal_cursor(&m, at)?);
        Ok(LogRead { events, cursor, whole: after.is_none(), more })
    }
}
