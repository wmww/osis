//! Leftovers (spec/crdt.md §4.7, notes/engine-retention.md, Leftovers): a part whose values went
//! (expired, purged, a snapshot carrying purged values, a waiting part a held request names) is
//! kept as its body without the writes gone here, one row per (commit, aspect)
//! (`records::LEFTOVER`), and read as the held body (`apply::each_held_piece`). Nothing else of
//! it is kept: a leftover holds stamps, dots, resets, flags and positions, never a value.

use crate::engine::rec::{Rec, dec};
use crate::engine::records;
use crate::engine::{Gives, Tx};
use crate::error::{Error, Result};
use osis_base::{Ak, CommitId, Tid, Value};
use osis_crdt::Fragment;
use osis_store::Shred;

/// A leftover: the stripped fragment and, a snapshot's, its frontiers, `Absorbed` and facts, and
/// the gone-list entries its strips took writes of (`taken`): a snapshot's leftover lacks a write
/// no longer gone while one of them is off the list (`short`).
pub(crate) struct Leftover {
    pub fragment: Fragment,
    pub gives: Option<Gives>,
    pub taken: Vec<crate::engine::Owned>,
}

impl Leftover {
    fn encode(&self) -> Result<Vec<u8>> {
        let body = Value::Bytes(crate::engine::state::encode(&self.fragment)?);
        Ok(osis_base::encode(&Value::List(vec![body, self.gives.to(), self.taken.to()])))
    }

    fn decode(b: &[u8]) -> Result<Leftover> {
        let (Value::Bytes(body), gives, taken) = dec(b)? else { return Err(Error::Corrupt("leftover")) };
        Ok(Leftover { fragment: crate::engine::state::decode(&body)?, gives, taken })
    }

    /// Whether a snapshot's leftover lacks a write that is no longer gone (an entry it was
    /// stripped for left the list `list`: its purge fell): it counts as never received whole,
    /// read meanwhile (spec/history.md §8 Falling).
    pub fn short(&self, list: crate::engine::maps::Members<'_, (Tid, Ak), crate::engine::Owned>) -> bool {
        self.gives.is_some() && self.taken.iter().any(|o| !list.contains(o))
    }
}

/// The leftover of part `ai` of `c` on `(tid, ak)`, if kept (an applied part's, `Hold::Leftover`,
/// or a waiting part's).
pub(crate) fn get<R: crate::engine::reads::Reads + ?Sized>(tx: &mut R, tid: &Tid, ak: &Ak, c: &CommitId, ai: usize) -> Result<Option<Leftover>> {
    tx.local(&records::leftover_key(tid, ak, c, ai))?.as_deref().map(Leftover::decode).transpose()
}

/// Keeps `l` as the leftover of part `ai` of `c` (replacing one kept), in the aspect's class.
pub(crate) fn put(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, c: &CommitId, ai: usize, l: &Leftover) -> Result<()> {
    let key = records::leftover_key(tid, ak, c, ai);
    let enc = l.encode()?;
    tx.core.bodies_rewritten.push((*tid, ak.clone(), *c));
    Ok(tx.txn.put_local_in(&key, &enc, Shred::Yes, ak.ephemeral())?)
}

/// Forgets the leftover of part `ai` of `c`, shredded.
pub(crate) fn remove(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, c: &CommitId, ai: usize) -> Result<()> {
    tx.core.bodies_rewritten.push((*tid, ak.clone(), *c));
    tx.txn.remove_local(&records::leftover_key(tid, ak, c, ai), Shred::Yes)?;
    Ok(())
}

/// Whether a leftover of part `ai` of `c` is kept.
pub(crate) fn has(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, c: &CommitId, ai: usize) -> Result<bool> {
    Ok(tx.txn.get_local(&records::leftover_key(tid, ak, c, ai))?.is_some())
}
