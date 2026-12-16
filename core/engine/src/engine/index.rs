//! The persisted index (notes/local-store.md: a rebuildable index unit): what `apply::load`
//! would otherwise re-derive at every open by decoding every commit and re-judging every delta.
//! Each applied commit's meta (header and dropped parts in its record's head; per part its
//! validity and rotation role in a small table), the indexes derived from
//! role bodies (box keys, epoch introductions, actors, snapshots) and
//! perm's reading of each role commit's held parts (`PERM_PARTS`, written with the commit
//! record) are written in the transaction that changes them, from what the transaction changed in the in-memory
//! indexes.
//! Tagged with a hash of the sources its judgments follow from (`build.rs`): a build with other
//! rules, a store without the tag, one whose commit records changed outside the indexes
//! (`invalidate`), or one that fails to decode rebuilds it from the commit records once (a full
//! re-judge).

use super::maps::{Indexed, JMap, JNested, JSetMap};
use super::rec::{Rec, dec, enc};
use super::{Core, Meta, Tx, records, scan_table};
use osis_store::Transaction;
use crate::error::{Error, Result};
use crate::events::Origin;
use osis_base::{BlobId, CommitId, Role, Tid, Ts, Value, Time};
use osis_store::Shred;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Whether the index on disk was written by a build with these rules.
pub(super) const VERSION_KEY: &[u8] = b"i/v";
const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "/", env!("OSIS_INDEX_RULES"));
/// Per commit (`meta_row`): what this node judged of it, the rest of its `View` its header's.
pub(super) const METAS: &[u8] = b"node/metas";
// The derived indexes live in rebuildable store index tables of their own (a node's local
// records table is not deepened by them).
const RETENTION: &[u8] = b"node/retention";
const ORIGINALS: &[u8] = b"node/originals";
const SNAPSHOTS: &[u8] = b"node/snapshots";
/// What each addendum commit says (`validity::AddendaParts`), by commit ID.
pub(super) const ADDENDA: &[u8] = b"node/addenda";
/// Per role commit, what perm's adaptation reads of its held `roles.0` parts (`validity::PermParts`): written with the commit record (`Tx::put_commit`), so an open
/// adapts these rows instead of decoding the bodies.
pub(super) const PERM_PARTS: &[u8] = b"node/perm";

/// Writes the rows of `keys` (`value`: a key's row value, `None` to remove it) to index `name`.
fn put_rows<K: Rec>(txn: &mut Transaction<'_>, name: &[u8], keys: Vec<K>, value: impl Fn(&K) -> Option<Vec<u8>>) -> Result<()> {
    if keys.is_empty() {
        return Ok(());
    }
    let t = txn.index(name)?;
    for k in &keys {
        match value(k) {
            Some(v) => txn.table_put(t, &enc(k), v, Shred::No)?,
            None => txn.table_remove(t, &enc(k), Shred::No)?,
        };
    }
    Ok(())
}

/// Writes what the running transaction changed of `m` (`all`: every entry) to index `name`.
fn put_map<K: Rec + Ord + Clone + std::hash::Hash + Send + Sync + 'static, V: Rec + Clone>(txn: &mut Transaction<'_>, name: &[u8], m: &JMap<K, V>, all: bool) -> Result<()> {
    let keys = if all { m.keys().cloned().collect() } else { m.logged() };
    put_rows(txn, name, keys, |k| m.get(k).map(enc))
}

/// Writes what the running transaction changed of a nested map (`all`: every key) to index
/// `name`, a row per key with its entries in order.
fn put_nested<K: Rec + Ord + Clone + std::hash::Hash + Send + Sync + 'static, K2: Rec + Ord + Clone, V: Rec + Clone>(txn: &mut Transaction<'_>, name: &[u8], m: &JNested<K, K2, V>, all: bool) -> Result<()> {
    let keys: Vec<K> = if all { m.iter().map(|(k, _)| k.clone()).collect() } else { m.logged() };
    put_rows(txn, name, keys, |k| m.get(k).map(|i| enc(&i.iter().map(|(k2, v)| (k2.clone(), v.clone())).collect::<Vec<(K2, V)>>())))
}

/// `put_nested` of a nested map keyed by aspect, a row per aspect with its entries' values in
/// order: a memory aspect's row is memory, whichever transaction writes it.
fn put_aspect_nested<K2: Ord + Clone, V: Rec + Clone>(txn: &mut Transaction<'_>, name: &[u8], m: &JNested<(Tid, osis_base::Ak), K2, V>, all: bool) -> Result<()> {
    let keys: Vec<(Tid, osis_base::Ak)> = if all { m.iter().map(|(k, _)| k.clone()).collect() } else { m.logged() };
    if keys.is_empty() {
        return Ok(());
    }
    let t = txn.index(name)?;
    for k in &keys {
        match m.get(k) {
            Some(i) => txn.table_put_in(t, &enc(k), enc(&i.values().cloned().collect::<Vec<V>>()), Shred::No, k.1.ephemeral())?,
            None => txn.table_remove(t, &enc(k), Shred::No)?,
        };
    }
    Ok(())
}

/// `put_map` of a map of sets: a row per (key, item).
fn put_setmap<K: Rec + Ord + Clone + std::hash::Hash + Send + Sync + 'static, T: Rec + Ord + Clone + Send + Sync + 'static>(txn: &mut Transaction<'_>, name: &[u8], s: &JSetMap<K, T>, all: bool) -> Result<()> {
    let items = if all { s.iter().flat_map(|(k, x)| x.iter().map(|t| (k.clone(), t.clone()))).collect() } else { s.logged() };
    put_rows(txn, name, items, |(k, t)| s.get(k).is_some_and(|x| x.contains(t)).then(Vec::new))
}

/// Writes a role commit's `PERM_PARTS` row (with its record).
pub(crate) fn put_perm(tx: &mut Tx<'_>, id: &CommitId, parts: &crate::apply::validity::PermParts, shred: Shred) -> Result<()> {
    put_commit_row(tx, PERM_PARTS, id, parts, shred)
}

/// Writes an addendum commit's `ADDENDA` row (with its record).
pub(crate) fn put_addenda(tx: &mut Tx<'_>, id: &CommitId, parts: &crate::apply::validity::AddendaParts, shred: Shred) -> Result<()> {
    put_commit_row(tx, ADDENDA, id, parts, shred)
}

/// Removes a commit's `PERM_PARTS` row, shredded (with its record).
pub(crate) fn remove_perm(tx: &mut Tx<'_>, id: &CommitId) -> Result<()> {
    remove_commit_row(tx, PERM_PARTS, id)
}

/// Removes a commit's `ADDENDA` row, shredded (with its record).
pub(crate) fn remove_addenda(tx: &mut Tx<'_>, id: &CommitId) -> Result<()> {
    remove_commit_row(tx, ADDENDA, id)
}

/// Writes commit `id`'s row of index `name`, a table keyed by commit: a durable one's (a role
/// commit, an addendum).
fn put_commit_row<T: Rec>(tx: &mut Tx<'_>, name: &[u8], id: &CommitId, row: &T, shred: Shred) -> Result<()> {
    let t = tx.txn.index(name)?;
    tx.txn.table_put_in(t, &id.0, enc(row), shred, false)?;
    Ok(())
}

fn remove_commit_row(tx: &mut Tx<'_>, name: &[u8], id: &CommitId) -> Result<()> {
    let t = tx.txn.index(name)?;
    tx.txn.table_remove(t, &id.0, Shred::Yes)?;
    Ok(())
}

/// Every row of index `name`, a table keyed by commit; an error when one does not decode (the
/// open then rebuilds).
fn load_commit_rows<T: Rec>(tx: &mut Tx<'_>, name: &[u8]) -> Result<BTreeMap<CommitId, T>> {
    let t = tx.txn.index(name)?;
    let mut out = BTreeMap::new();
    scan_table(&mut tx.txn, t, &[], None, |k, v| {
        let id = CommitId(k.as_slice().try_into().map_err(|_| Error::Corrupt("commit row key"))?);
        out.insert(id, dec(&v)?);
        Ok(())
    })?;
    Ok(out)
}

/// Every addendum's `ADDENDA` row, from the in-memory index (after a rebuild, which read the
/// bodies).
fn write_addenda_all(tx: &mut Tx<'_>) -> Result<()> {
    let ids: Vec<CommitId> = tx.core.ix.addenda.keys().map(|(_, c)| *c).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    for id in ids {
        let Some(aspects) = tx.core.ix.commits.get(&id).map(|m| m.view.aspects.clone()) else { continue };
        let parts = crate::apply::validity::AddendaParts::from_index(tx.core, &id, &aspects);
        put_addenda(tx, &id, &parts, Shred::No)?;
    }
    Ok(())
}

/// The `ADDENDA` rows (what each addendum commit says); an error when one does not decode (the
/// open then rebuilds).
pub(crate) fn load_addenda(tx: &mut Tx<'_>) -> Result<BTreeMap<CommitId, crate::apply::validity::AddendaParts>> {
    load_commit_rows(tx, ADDENDA)
}

/// Every role commit's `PERM_PARTS` row, from its record (after a rebuild).
fn write_perm_all(tx: &mut Tx<'_>) -> Result<()> {
    let ids: Vec<CommitId> = tx.core.ix.commits.iter().filter(|(_, m)| m.view.kind.is_role()).map(|(id, _)| *id).collect();
    for id in ids {
        let parts = crate::apply::perm_parts(tx, &id)?;
        put_perm(tx, &id, &parts, Shred::No)?;
    }
    Ok(())
}

/// The `PERM_PARTS` rows of the held role commits; an error when one is missing or does not
/// decode (the open then rebuilds).
pub(crate) fn load_perm(tx: &mut Tx<'_>) -> Result<BTreeMap<CommitId, crate::apply::validity::PermParts>> {
    let _s = osis_base::costs::span("open: grants rows");
    load_commit_rows(tx, PERM_PARTS)
}

/// What of a commit its record holds ahead of its blob (version 1): received, origin, dropped
/// parts and what each keeps (`Hold::Dropped`), and the header's linked lists (a held header is
/// whole on its own: the list blobs live by the sync rules, gone as the commit's last delta ends).
pub(crate) struct RecordHead {
    pub received: Time,
    pub origin: Origin,
    /// `Meta::repair`.
    pub repair: Option<Arc<BTreeSet<BlobId>>>,
    pub signed: osis_commit::Signed,
    pub dropped: BTreeMap<usize, super::Dropped>,
    pub stripped: BTreeSet<usize>,
    pub own_live: BTreeSet<usize>,
    pub lists: Vec<(osis_commit::ListField, Vec<u8>)>,
}

impl RecordHead {
    /// Fills `h`'s linked lists from the record (`Corrupt` when one is missing there).
    pub fn resolve(&self, h: &mut osis_commit::Header) -> Result<()> {
        for (f, b) in &self.lists {
            h.fill_stored_list(*f, b).map_err(|_| Error::Corrupt("header lists"))?;
        }
        if !h.is_resolved() {
            return Err(Error::Corrupt("header lists"));
        }
        Ok(())
    }
}

pub(crate) fn record_head(m: &Meta) -> Vec<u8> {
    let mut w = records::Wr::new().u8(1).u64(m.received.0).u8(match (m.origin, m.repair()) {
        (Origin::Local, None) => 0,
        (Origin::Remote, _) => 1,
        (Origin::Local, Some(_)) => 2,
    });
    // a repair's blobs encrypted afresh
    if let (Origin::Local, Some(fresh)) = (m.origin, m.repair()) {
        w = w.u32(fresh.len() as u32);
        for b in fresh.iter() {
            w = w.raw(&b.0);
        }
    }
    w = w.raw(&m.signed().to_bytes()).u32(m.dropped_parts().count() as u32);
    for (a, d) in m.dropped_parts() {
        w = w.u32(a as u32).u8(u8::from(d.as_cover()) | u8::from(d.why == super::DropFor::Destroyed) << 1 | u8::from(d.why == super::DropFor::Invalid) << 6 | u8::from(d.strips) << 7).u32(d.covered_by.len() as u32);
        for s in &d.covered_by {
            w = w.raw(&s.0);
        }
        w = w.u64(d.peer_delete_from);
        w = match d.dated {
            None => w.u8(0),
            Some(r) => w.u8(1).u64(r.to_u64()),
        };
        w = match &d.setting {
            Some((ts, s)) => w.u8(1).u64(ts.to_u64()).bytes(&osis_schema::codec::Codec::to_value(&**s).to_bytes()),
            None => w.u8(0),
        };
    }
    w = w.u32(m.stripped_parts().count() as u32);
    for a in m.stripped_parts() {
        w = w.u32(a as u32).u8(u8::from(m.own_live(a)));
    }
    // a header applies resolved (spec/commits.md §4)
    debug_assert!(m.header.is_resolved(), "record of an unresolved header");
    let lists = m.header.linked_lists();
    w = w.u8(lists.len() as u8);
    for (f, b) in &lists {
        w = w.u8(osis_commit::ListField::ALL.iter().position(|x| x == f).unwrap_or_default() as u8).bytes(b);
    }
    w.take()
}

/// A commit's `METAS` row: what this node judged of it, never what its header says (an open
/// decodes the header for that): the part count, a byte per part, a request's grades its purges
/// were last judged by (`Meta::rights`: a count, a byte each), and in a split commit what is
/// decided here of each thing's path (`View::paths`).
pub(super) fn meta_row(core: &Core, id: &CommitId, m: &Meta) -> Vec<u8> {
    let rights = m.rights();
    let mut out = Vec::with_capacity(12 + m.parts() + rights.len());
    out.extend_from_slice(&(m.parts() as u32).to_be_bytes());
    for (ai, v) in m.valid().iter().enumerate() {
        out.push(u8::from(*v) | (u8::from(m.missing(ai)) << 5));
    }
    out.extend_from_slice(&(rights.len() as u32).to_be_bytes());
    out.extend(rights.iter().map(|g| g.byte()));
    let mut w = records::Wr(out);
    if let Some(p) = &m.view.paths {
        w = w.raw(&(p.len() as u32).to_be_bytes());
        for (t, path) in p.iter() {
            w = w.raw(t.as_bytes()).u8(u8::from(path.is_some()));
            if let Some(path) = path {
                w = w.u32(path.purge as u32).raw(&path.direct.to_be_bytes()).u32(path.things.len() as u32);
                for x in &path.things {
                    w = w.raw(x.as_bytes());
                }
            }
        }
    }
    w.take()
}

/// A `METAS` row read: its part bytes, a request's grades (`Meta::rights`) and decided paths.
type MetaRow<'a> = (&'a [u8], Vec<crate::retention::purge::Grade>, Option<Arc<super::Decided>>);

/// A `METAS` row's part bytes, grades and decided paths.
fn parse_meta_row(row: &[u8]) -> Result<MetaRow<'_>> {
    let mut r = records::Rd::new(row);
    let n = r.u32()? as usize;
    let parts = r.take(n)?;
    let n = r.u32()? as usize;
    let rights = r.take(n)?.iter().map(|b| crate::retention::purge::Grade::from_byte(*b)).collect();
    if r.is_empty() {
        return Ok((parts, rights, None));
    }
    let mut m = std::collections::BTreeMap::new();
    for _ in 0..r.u32()? {
        let t = r.tid()?;
        let path = if r.u8()? != 0 {
            let (purge, direct, n) = (r.u32()? as usize, u128::from_be_bytes(r.arr()?), r.u32()?);
            let things = (0..n).map(|_| r.tid()).collect::<Result<Vec<Tid>>>()?;
            Some(osis_commit::Path { purge, things, direct })
        } else {
            None
        };
        m.insert(t, path);
    }
    r.end()?;
    Ok((parts, rights, Some(Arc::new(m))))
}

/// A commit record's head and its blob bytes.
pub(crate) fn parse_head(v: &[u8]) -> Result<(RecordHead, &[u8])> {
    let mut r = records::Rd::new(v);
    if r.u8()? != 1 {
        return Err(Error::Corrupt("commit record version"));
    }
    let received = Time(r.u64()?);
    let (origin, repair) = match r.u8()? {
        0 => (Origin::Local, None),
        1 => (Origin::Remote, None),
        2 => {
            let n = r.u32()? as usize;
            let mut fresh = BTreeSet::new();
            for _ in 0..n {
                fresh.insert(BlobId(r.take(32)?.try_into().map_err(|_| Error::Corrupt("commit record repair"))?));
            }
            (Origin::Local, Some(Arc::new(fresh)))
        }
        _ => return Err(Error::Corrupt("commit record origin")),
    };
    let signed = osis_commit::Signed::from_kept(r.arr()?);
    let mut dropped = BTreeMap::new();
    for _ in 0..r.u32()? {
        let a = r.u32()? as usize;
        let flags = r.u8()?;
        let mut covered_by = BTreeSet::new();
        for _ in 0..r.u32()? {
            covered_by.insert(CommitId(r.arr()?));
        }
        let peer_delete_from = r.u64()?;
        let ts = |n| Ts::from_u64(n).ok_or(Error::Corrupt("dropped part's date"));
        let dated = match r.u8()? {
            0 => None,
            1 => Some(ts(r.u64()?)?),
            _ => return Err(Error::Corrupt("dropped part's date")),
        };
        let setting = match r.u8()? {
            0 => None,
            _ => {
                let at = ts(r.u64()?)?;
                let s = osis_base::Value::from_bytes(r.bytes()?).and_then(|v| osis_schema::core_types::retention_setting(&v)).ok_or(Error::Corrupt("dropped setting"))?;
                Some((at, Arc::new(s)))
            }
        };
        dropped.insert(a, super::Dropped { covered_by, why: if flags & 1 != 0 { super::DropFor::Cover } else if flags & 64 != 0 { super::DropFor::Invalid } else if flags & 2 != 0 { super::DropFor::Destroyed } else { super::DropFor::Other }, peer_delete_from, dated, setting, superseded: false, strips: flags & 128 != 0 });
    }
    let (mut stripped, mut own_live) = (BTreeSet::new(), BTreeSet::new());
    for _ in 0..r.u32()? {
        let a = r.u32()? as usize;
        stripped.insert(a);
        if r.u8()? != 0 {
            own_live.insert(a);
        }
    }
    let mut lists = Vec::new();
    for _ in 0..r.u8()? {
        let f = *osis_commit::ListField::ALL.get(<usize as From<u8>>::from(r.u8()?)).ok_or(Error::Corrupt("header list field"))?;
        lists.push((f, r.bytes()?.to_vec()));
    }
    Ok((RecordHead { received, origin, repair, signed, dropped, stripped, own_live, lists }, r.rest()))
}

/// Writes the given changes (`all`: everything) of the indexes to the persisted index.
fn write(tx: &mut Tx<'_>, all: bool) -> Result<()> {
    let c = &*tx.core;
    let txn = &mut tx.txn;
    // a commit's parts row carries their validity and rotation roles
    let ids: Vec<CommitId> = if all {
        c.ix.commits.keys().copied().collect()
    } else {
        c.ix.commits.logged().into_iter().collect::<BTreeSet<_>>().into_iter().collect()
    };
    if !ids.is_empty() {
        let t = txn.index(METAS)?;
        for id in &ids {
            match c.ix.commits.get(id) {
                Some(m) => {
                    // a memory commit's row is memory, whichever transaction writes it
                    txn.table_put_in(t, &id.0, meta_row(c, id, m), Shred::No, m.view.memory)?;
                }
                None => {
                    txn.table_remove(t, &id.0, Shred::No)?;
                }
            };
        }
    }
    put_nested(txn, RETENTION, &c.ix.retention, all)?;
    put_setmap(txn, ORIGINALS, &c.ix.originals, all)?;
    put_aspect_nested(txn, SNAPSHOTS, &c.ix.snapshots, all)?;
    Ok(())
}

/// `Core::update_timelines` at open: the walk over every held commit, read from the loaded
/// index (the timeline is derived state, built again at each open).
pub(crate) fn update_timelines_loaded(tx: &mut Tx<'_>) -> Result<()> {
    let ids: Vec<CommitId> = tx.core.ix.commits.keys().copied().collect();
    for id in ids {
        tx.core.ix.held.touch_commit(id);
    }
    tx.core.update_timelines();
    Ok(())
}

/// Writes what the running transaction changed of the stored facts (`super::facts`) and the
/// persisted indexes (before it commits).
pub(crate) fn persist(tx: &mut Tx<'_>) -> Result<()> {
    store_facts(tx, false)?;
    write(tx, false)
}

fn store_facts(tx: &mut Tx<'_>, all: bool) -> Result<()> {
    let Tx { core, txn, .. } = tx;
    core.ix.store(&core.ix, txn, all)
}

/// Writes the whole persisted index (after a rebuild from the commit records) and tags it; what
/// an older one held goes shredded (forgotten commits' headers among it).
pub(crate) fn write_all(tx: &mut Tx<'_>) -> Result<()> {
    // what an older index held goes shredded (forgotten things' entries among it)
    tx.txn.drop_indexes()?;
    // the tables memory rows go to exist whatever they hold: a memory transaction registering
    // one would write it durably (a table's registration is always durable)
    for name in [METAS, SNAPSHOTS, ADDENDA, super::refs::TO, super::refs::FROM, super::refs::LINKS, super::refs::WAITS] {
        tx.txn.index(name)?;
    }
    super::refs::write_all(tx)?;
    super::refs::kept::write_all(tx)?;
    write_perm_all(tx)?;
    write_addenda_all(tx)?;
    store_facts(tx, true)?;
    write(tx, true)?;
    tx.txn.put_local(VERSION_KEY, VERSION.as_bytes(), Shred::No)?;
    Ok(())
}

/// Whether the persisted index was written by this build (else `load` rebuilds it).
pub(crate) fn current(tx: &mut Tx<'_>) -> Result<bool> {
    Ok(tx.txn.get_local(VERSION_KEY)?.is_some_and(|v| v == VERSION.as_bytes()))
}

/// Marks the persisted index stale: the next open rebuilds it (commit records changed outside
/// the in-memory indexes, e.g. by forgetting).
pub(crate) fn invalidate(tx: &mut Tx<'_>) -> Result<()> {
    tx.txn.remove_local(VERSION_KEY, Shred::No)?;
    Ok(())
}

fn scan<T: Rec>(tx: &mut Tx<'_>, name: &[u8]) -> Result<Vec<(T, Vec<u8>)>> {
    let t = tx.txn.index(name)?;
    let mut out = Vec::new();
    scan_table(&mut tx.txn, t, &[], None, |k, v| {
        out.push((dec(&k)?, v));
        Ok(())
    })?;
    Ok(out)
}

/// What the persisted index judged, read before a rebuild replaces it: per commit its parts'
/// validity. `None` when it does not decode.
pub(crate) type OldJudgments = BTreeMap<CommitId, Vec<bool>>;

pub(crate) fn old_judgments(tx: &mut Tx<'_>) -> Result<Option<OldJudgments>> {
    let mut parts = BTreeMap::new();
    let t = tx.txn.index(METAS)?;
    let r = scan_table(&mut tx.txn, t, &[], None, |k, v| {
        let p = parse_meta_row(&v)?.0;
        let id = CommitId(k.as_slice().try_into().map_err(|_| Error::Corrupt("meta row key"))?);
        parts.insert(id, p.iter().map(|p| p & 1 != 0).collect());
        Ok(())
    });
    Ok(r.is_ok().then_some(parts))
}

/// Loads the persisted index into `core`: commit metas (each header decoded from its record,
/// lists by link resolved; the judgments from its `METAS` row), and the indexes derived from
/// role-commit bodies.
pub(crate) fn load(tx: &mut Tx<'_>) -> Result<()> {
    // commit records: the head and the header, no part decoded
    let hs = osis_base::costs::span("open: headers");
    let recs = tx.scan_rows(records::COMMIT, |k, v| {
        let id = CommitId(k.try_into().map_err(|_| Error::Corrupt("commit record key"))?);
        let (head, blob) = parse_head(&v)?;
        // the blob is `[header, signature, parts]`: its first item
        let lim = osis_base::Limits::new(osis_base::format::MAX_OBJECT_DEPTH, blob.len());
        let hb = osis_base::item_prefix(blob.get(1..).unwrap_or_default(), &lim).map_err(|_| Error::Corrupt("commit record header"))?;
        let mut h = super::decode_stored_header(&id, hb).ok_or(Error::Corrupt("commit record header"))?;
        head.resolve(&mut h)?;
        Ok((id, head, Arc::new(h)))
    })?;
    drop(hs);
    let _ms = osis_base::costs::span("open: metas");
    let mut rows: BTreeMap<CommitId, Vec<u8>> = BTreeMap::new();
    let t = tx.txn.index(METAS)?;
    scan_table(&mut tx.txn, t, &[], None, |k, v| {
        rows.insert(CommitId(k.as_slice().try_into().map_err(|_| Error::Corrupt("meta row key"))?), v);
        Ok(())
    })?;
    for (id, mut head, header) in recs {
        let row = rows.remove(&id).ok_or(Error::Corrupt("meta row missing"))?;
        let (parts, rights, paths) = parse_meta_row(&row)?;
        if header.aspects.len() != parts.len() {
            return Err(Error::Corrupt("meta row"));
        }
        let mut valid = Vec::with_capacity(parts.len());
        let mut hold = Vec::with_capacity(parts.len());
        for (ai, p) in parts.iter().enumerate() {
            valid.push(p & 1 != 0);
            hold.push(super::Hold::stored(ai, &mut head, p & 32 != 0));
        }
        let view = Arc::new(super::View::of(&header, paths));
        super::filing::index_commit(tx.core, &id, &view, &header);
        let mut m = Meta::of(view, header, head.received, head.origin, head.repair.clone(), head.signed, valid, hold);
        m.set_rights(rights);
        tx.core.put_meta(id, m);
        tx.core.index_validity(&id);
    }
    drop(_ms);
    for ((k, x), _) in scan::<((Tid, osis_base::Ak), (Ts, CommitId))>(tx, ORIGINALS)? {
        super::edits::load_original(tx.core, k, x);
    }
    for (k, v) in scan::<Tid>(tx, RETENTION)? {
        for (p, s) in dec::<Vec<(osis_perm::Point, std::sync::Arc<osis_schema::core_types::RetentionSetting>)>>(&v)? {
            crate::apply::validity::hold_setting(tx.core, k, p, s);
        }
    }
    for (k, v) in scan::<(Tid, osis_base::Ak)>(tx, SNAPSHOTS)? {
        super::filing::load_snapshots(tx.core, &k, dec(&v)?);
    }
    Ok(())
}


#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::super::{DropFor, Dropped, Hold, Missing};
    use crate::Mutation;
    use crate::local_peer::LocalPeer;
    use osis_base::{Ak, Value, Time};

    // notes/engine-store.md, the commit record and meta row. Every part
    // state and the repair mark are stored as the record head and the meta row's bits and read
    // back as they were, but `Missing::ToFetch`, a memory commit's mark, which no store keeps.
    #[test]
    fn every_part_state_reads_back_as_stored() {
        let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
        let a = lp.peers[0].engine.tid();
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, a);
        let c = lp.peers[0].commit(m).unwrap().unwrap();
        lp.hold(t);
        let mut m = Mutation::new();
        for k in ["a", "b", "c", "d", "e", "f", "g", "h"] {
            m.set(t, &Ak::new(format!("x:{k}.0")).unwrap(), &Value::Int(1)).unwrap();
        }
        let id = lp.peers[0].commit(m).unwrap().unwrap();
        let e = &lp.peers[0].engine;
        let mut meta = e.core.ix.commits.get(&id).unwrap().clone();
        let cover = Dropped { covered_by: [c].into(), why: DropFor::Cover, peer_delete_from: 7, ..Dropped::default() };
        let invalid = Dropped { why: DropFor::Invalid, ..Dropped::default() };
        let other = Dropped { why: DropFor::Other, peer_delete_from: 3, ..Dropped::default() };
        let states = [
            Hold::Body,
            Hold::Leftover { own_live: true },
            Hold::Leftover { own_live: false },
            Hold::Dropped(cover),
            Hold::Dropped(invalid),
            Hold::Dropped(other),
            Hold::Missing(Missing::Plain),
            Hold::Dropped(Dropped { why: DropFor::Destroyed, ..Dropped::default() }),
        ];
        assert_eq!(meta.parts(), states.len());
        for (ai, h) in states.iter().enumerate() {
            meta.set_hold(ai, h.clone());
        }
        let head = super::record_head(&meta);
        let row = super::meta_row(&e.core, &id, &meta);
        let (mut head, _) = super::parse_head(&head).unwrap();
        let (parts, _, _) = super::parse_meta_row(&row).unwrap();
        let back: Vec<Hold> = parts.iter().enumerate().map(|(ai, p)| Hold::stored(ai, &mut head, p & 32 != 0)).collect();
        assert_eq!(back, states.to_vec());
        // an own commit and an own repair (`Meta::repair`) read back as written
        assert!(head.origin == crate::events::Origin::Local && head.repair.is_none());
        let fresh: std::collections::BTreeSet<osis_base::BlobId> = [osis_base::BlobId([7; 32]), osis_base::BlobId([9; 32])].into();
        meta.set_repair(Some(std::sync::Arc::new(fresh.clone())));
        let (head, _) = super::parse_head(&super::record_head(&meta)).unwrap();
        assert!(head.origin == crate::events::Origin::Local && head.repair.as_deref() == Some(&fresh));
        // memory only: read back as a plain missing part
        meta.set_hold(6, Hold::Missing(Missing::ToFetch));
        let row = super::meta_row(&e.core, &id, &meta);
        let (parts, _, _) = super::parse_meta_row(&row).unwrap();
        assert_eq!(parts[6] & (32 | 64 | 128), 32);
    }
}
