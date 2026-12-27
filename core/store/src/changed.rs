//! The held-set log (notes/sync-opens.md, Records): per unit this node may name to a peer, the position of its
//! latest change and the fingerprint of how it was held then. A sequence of its own: records say how far
//! their peers were told (`told`), and nothing else compares with it.
//!
//! Rows, catalog rows under `kind::CHANGED`: `h` the log's end; `u unit` a unit's position and fingerprint.

use crate::codec::{R, W};
use crate::store::{Shred, Transaction, kind};
use crate::Error;

const END: &[u8] = &[kind::CHANGED, b'h'];
const HELD: &[u8] = &[kind::CHANGED, b'u'];

impl Transaction<'_> {
    /// How unit `unit` (its bytes) is held now, as a fingerprint: its position, a new one where the
    /// fingerprint is new or differs.
    pub fn held_note(&mut self, unit: &[u8], fingerprint: &[u8; 32]) -> Result<u64, Error> {
        let slot = [HELD, unit].concat();
        if let Some(v) = self.cat_get(&slot)?.filter(|v| v.get(8..) == Some(fingerprint.as_slice())) {
            return R::new(v.get(..8).ok_or(Error::Corrupt("held-set log"))?).u64();
        }
        let pos = self.held_end()? + 1;
        self.cat_put_to(END, W::new().u64(pos).take(), Shred::No, false)?;
        self.cat_put_to(&slot, W::new().u64(pos).raw(fingerprint).take(), Shred::No, false)?;
        Ok(pos)
    }

    /// Every entry's key (the `unit` of `held_note`). O(entries).
    pub fn held_keys(&mut self) -> Result<Vec<Vec<u8>>, Error> {
        let mut out = Vec::new();
        self.cat_each(HELD, |_, k, _| {
            out.push(k.get(HELD.len()..).unwrap_or_default().to_vec());
            Ok(())
        })?;
        Ok(out)
    }

    /// The log's end: the position `held_note` last gave, 0 before any.
    pub fn held_end(&mut self) -> Result<u64, Error> {
        self.cat_get(END)?.map_or(Ok(0), |v| R::new(&v).u64())
    }

    /// `unit` is named to nobody any more: its entry goes, shredded (its tid stays nowhere).
    pub fn held_forget(&mut self, unit: &[u8]) -> Result<(), Error> {
        self.cat_remove(&[HELD, unit].concat(), Shred::Yes).map(drop)
    }
}
