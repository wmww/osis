//! Heads per unit (spec/sync-store.md §3): the head this store serves for S, as the engine judges
//! it from S's thing's role entries, at a reader and a node keeping S unread alike
//! (`Store::serve_head`); with the head served before it, what a stamp or Delete under a
//! superseded key is told by (code 9). A head move logs a head event.

use super::entries::add_usage;
use crate::types::Unit;
use super::rows::{self, R, W};
use super::Env;
use crate::types::Result;
use osis_blob::Head;
use osis_crypto::VerifyingKey;
use osis_store::{Shred, Transaction};
use std::collections::BTreeMap;
use std::sync::Arc;

/// S's head as its row holds it, parsed, with the head before it.
#[derive(Clone, Debug)]
pub(crate) struct Kept {
    pub head: Arc<Head>,
    pub before: Option<Arc<Head>>,
}

/// The durable part's heads parsed (`Kept`), per unit: parsed at the first read, then changed by
/// `serve` and `erase`, staged in the transaction and taken at its commit (`end`). A read of one
/// reads its stamp in `Memory::stamps`, which a committed change moves. The memory part holds no
/// head.
#[derive(Clone, Default)]
pub(crate) struct Heads {
    kept: BTreeMap<Unit, Arc<Kept>>,
    /// This transaction's changes: `None`, no head.
    staged: BTreeMap<Unit, Option<Arc<Kept>>>,
}

/// The stamp key of S's head in `Memory::stamps`.
#[derive(Hash)]
struct HeadOf<'a>(&'static str, &'a Unit);

impl Heads {
    /// Whether this transaction changed a head.
    pub(crate) fn staged(&self) -> bool {
        !self.staged.is_empty()
    }

    /// The transaction ends, committed or not.
    pub(crate) fn end(&mut self, committed: bool, stamps: &osis_base::memo::Stamps) {
        for (s, k) in std::mem::take(&mut self.staged) {
            if !committed {
                continue;
            }
            stamps.wrote(&HeadOf("head", &s), true);
            match k {
                Some(k) => self.kept.insert(s, k),
                None => self.kept.remove(&s),
            };
        }
    }
}

/// The row: the head's bytes, then the head before it's (empty: none).
fn encode(k: &Kept) -> Vec<u8> {
    let head = k.head.to_bytes();
    let before = k.before.as_ref().map(|h| h.to_bytes()).unwrap_or_default();
    W::default().u32(head.len() as u32).raw(&head).u32(before.len() as u32).raw(&before).take()
}

fn decode(v: &[u8]) -> Result<Kept> {
    let bad = || osis_engine::Error::Corrupt("head row");
    let mut r = R::new(v);
    let n = r.u32()? as usize;
    let head = Head::parse(r.take(n)?).map_err(|_| bad())?;
    let n = r.u32()? as usize;
    let before = if n == 0 { None } else { Some(Arc::new(Head::parse(r.take(n)?).map_err(|_| bad())?)) };
    r.end()?;
    Ok(Kept { head: Arc::new(head), before })
}

/// S's head, parsed once per change (`Heads`). O(1) once parsed.
pub(crate) fn kept(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit) -> Result<Option<Arc<Kept>>> {
    if t.is_memory() {
        return Ok(None);
    }
    env.mem.stamps.read(&HeadOf("head", s));
    if let Some(k) = env.heads.staged.get(s) {
        return Ok(k.clone());
    }
    if let Some(k) = env.heads.kept.get(s) {
        return Ok(Some(k.clone()));
    }
    let Some(v) = t.get_local(&rows::head_key(s))? else { return Ok(None) };
    let k = Arc::new(decode(&v)?);
    env.heads.kept.insert(*s, k.clone());
    Ok(Some(k))
}

/// S's head.
pub(crate) fn head(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit) -> Result<Option<Arc<Head>>> {
    Ok(kept(t, env, s)?.map(|k| k.head.clone()))
}

/// Writes S's row (its usage with it).
fn put(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit, k: Option<Kept>) -> Result<()> {
    debug_assert!(!t.is_memory(), "a head written in the memory part");
    let old = t.get_local(&rows::head_key(s))?.map_or(0, |v| v.len() as u64);
    let row = k.as_ref().map(encode);
    let new = row.as_ref().map_or(0, |v| v.len() as u64);
    match &row {
        Some(v) => t.put_local(&rows::head_key(s), v, Shred::No)?,
        None => drop(t.remove_local(&rows::head_key(s), Shred::No)?),
    }
    env.heads.staged.insert(*s, k.map(Arc::new));
    add_usage(t, env, s, |u| u.bytes = u.bytes.saturating_sub(old).saturating_add(new))
}

/// Drops S's head row (its usage with it).
pub(crate) fn erase(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit) -> Result<()> {
    put(t, env, s, None)
}

/// S's served head made `head` (spec/sync-store.md §3), the head event logged: whether it moved.
/// A head moved over a refusal told to a record's source marks S anew (`rows::ANEW_SOME`) unless
/// a mark stands: refusals told under the old head are shown again (spec/sync-streams.md §4
/// Refused).
pub(crate) fn serve(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit, head: &Head) -> Result<bool> {
    let old = kept(t, env, s)?;
    if old.as_ref().is_some_and(|k| *k.head == *head) {
        return Ok(false);
    }
    t.log_head(*s, &head.id().0)?;
    put(t, env, s, Some(Kept { head: Arc::new(head.clone()), before: old.map(|k| k.head.clone()) }))?;
    let mark = rows::anew_key(s);
    if t.get_local(&mark)?.is_none() && t.records_any_row(s, rows::tag::TOLD, b"")? {
        t.put_local(&mark, rows::ANEW_SOME, Shred::No)?;
    }
    Ok(true)
}

/// Whether `ok` holds of a write key of the head served before S's head and not of it: a stamp
/// verifying under such a key only is under a superseded key (code 9, spec/sync-store.md §6).
pub(crate) fn earlier(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit, ok: impl Fn(&VerifyingKey) -> bool) -> Result<bool> {
    let Some(k) = kept(t, env, s)? else { return Ok(false) };
    Ok(k.before.iter().flat_map(|b| b.write.iter()).filter(|x| !k.head.write.contains(x)).any(ok))
}
