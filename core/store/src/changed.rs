//! `changed_at` (spec/sync-opens.md §3): per sharing point a position of its own sequence
//! that moves when the sharing point's fingerprint (its credentials) changes.
//! Only the per-peer records' `acked_pos` (record.rs, the same store) compares
//! with it; it shares no positions with the node log, which may live in another store.
//!
//! The held-set log (spec/sync-opens.md §4 Held-set log) lives here too, a sequence of its own:
//! per unit the position of its latest change, the fingerprint of how it was held then, and the
//! unit itself (a start finds there the units that left the sync set unseen).
//!
//! Rows, catalog rows under `kind::CHANGED`: `n` the sequence's end; `c tid` a sharing point's
//! `changed_at` and the fingerprint it was computed from; `h` the held-set log's end; `u unit`
//! a unit's log position, fingerprint and the unit, by its wire name (a wanted thing's, its tid); `f tid` a wanted thing a peer found
//! (spec/sync-opens.md §4 Wanted), what the peer named. A fingerprint is a keyed hash: it shows nothing to whoever lacks the node's
//! credentials, and a unit's row is overwritten only by the same unit, so overwrites shred
//! nothing; a unit's row is shredded as it leaves.

use crate::codec::{R, W};
use crate::store::{Shred, Transaction, kind};
use crate::Error;
use osis_base::Tid;

const END: &[u8] = &[kind::CHANGED, b'n'];
const SLOT: &[u8] = &[kind::CHANGED, b'c'];
const HELD_END: &[u8] = &[kind::CHANGED, b'h'];
const HELD: &[u8] = &[kind::CHANGED, b'u'];
const FOUND: &[u8] = &[kind::CHANGED, b'f'];

fn slot_pos(v: &[u8]) -> Result<u64, Error> {
    R::new(v.get(..8).ok_or(Error::Corrupt("changed_at slot"))?).u64()
}

impl Transaction<'_> {
    /// A sharing point's current fingerprint: `changed_at` advances if it is new or differs. The
    /// new position, or `None` when nothing changed. One row per sharing point.
    pub fn changed_note(&mut self, p: &Tid, fingerprint: &[u8; 32]) -> Result<Option<u64>, Error> {
        let slot = [SLOT, p.as_bytes()].concat();
        let old = self.cat_get(&slot)?;
        if old.as_ref().is_some_and(|v| v.get(8..) == Some(fingerprint.as_slice())) {
            return Ok(None);
        }
        let pos = self.changed_end()? + 1;
        self.cat_put_to(END, W::new().u64(pos).take(), Shred::No, false)?;
        self.cat_put_to(&slot, W::new().u64(pos).raw(fingerprint).take(), Shred::No, false)?;
        Ok(Some(pos))
    }

    /// The sequence's end: the position `changed_note` last gave, 0 before any.
    pub fn changed_end(&mut self) -> Result<u64, Error> {
        self.cat_get(END)?.map_or(Ok(0), |v| R::new(&v).u64())
    }

    /// `changed_at` of `p`, `None` for a sharing point not followed.
    pub fn changed_at(&mut self, p: &Tid) -> Result<Option<u64>, Error> {
        let Some(v) = self.cat_get(&[SLOT, p.as_bytes()].concat())? else { return Ok(None) };
        Ok(Some(slot_pos(&v)?))
    }

    /// `p` is followed no more: its `changed_at` goes.
    pub fn changed_forget(&mut self, p: &Tid) -> Result<(), Error> {
        self.cat_remove(&[SLOT, p.as_bytes()].concat(), Shred::No).map(drop)
    }

    /// How unit `unit` (its name's bytes) is held now, as a fingerprint: its held-set log position,
    /// a new one where the fingerprint is new or differs. `subject` is what the entry is of (a
    /// unit's bytes), read back by `held_subjects`. One row per unit.
    pub fn held_note(&mut self, unit: &[u8], fingerprint: &[u8; 32], subject: &[u8]) -> Result<u64, Error> {
        let slot = [HELD, unit].concat();
        let old = self.cat_get(&slot)?;
        if let Some(v) = old.as_ref().filter(|v| v.get(8..40) == Some(fingerprint.as_slice())) {
            return slot_pos(v);
        }
        let pos = self.held_end()? + 1;
        self.cat_put_to(HELD_END, W::new().u64(pos).take(), Shred::No, false)?;
        self.cat_put_to(&slot, W::new().u64(pos).raw(fingerprint).raw(subject).take(), Shred::No, false)?;
        Ok(pos)
    }

    /// Every held-set log entry's `subject` (`held_note`). O(entries).
    pub fn held_subjects(&mut self) -> Result<Vec<Vec<u8>>, Error> {
        let mut out = Vec::new();
        self.cat_each(HELD, |_, _, v| {
            out.push(v.get(40..).unwrap_or_default().to_vec());
            Ok(())
        })?;
        Ok(out)
    }

    /// The held-set log's end: the position `held_note` last gave, 0 before any.
    pub fn held_end(&mut self) -> Result<u64, Error> {
        self.cat_get(HELD_END)?.map_or(Ok(0), |v| R::new(&v).u64())
    }

    /// `unit` left the sync set: its log entry goes, shredded (a unit's name stays nowhere once
    /// it left).
    pub fn held_forget(&mut self, unit: &[u8]) -> Result<(), Error> {
        self.cat_remove(&[HELD, unit].concat(), Shred::Yes).map(drop)
    }

    /// Wanted thing `t` a peer found, with what it named (`v`): shredded when it goes.
    pub fn found_note(&mut self, t: &Tid, v: Vec<u8>) -> Result<(), Error> {
        self.cat_put_to(&[FOUND, t.as_bytes()].concat(), v, Shred::Yes, false)
    }

    /// `t` is found no more.
    pub fn found_forget(&mut self, t: &Tid) -> Result<(), Error> {
        self.cat_remove(&[FOUND, t.as_bytes()].concat(), Shred::Yes).map(drop)
    }

    /// Every wanted thing found, with what its peer named.
    pub fn found_rows(&mut self) -> Result<Vec<(Tid, Vec<u8>)>, Error> {
        let mut out = Vec::new();
        self.cat_each(FOUND, |_, k, v| {
            let t: [u8; 15] = k.get(FOUND.len()..).and_then(|x| x.try_into().ok()).ok_or(Error::Corrupt("found row"))?;
            out.push((Tid::from_bytes(t), v));
            Ok(())
        })?;
        Ok(out)
    }
}
