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

use super::maps::{JMap, JNested, JSetMap};
use super::{Core, Meta, Tx, records, scan_table};
use osis_store::Transaction;
use crate::error::{Error, Result};
use crate::events::Origin;
use osis_base::{BlobId, CommitId, Role, Tid, Ts, Value, Time};
use osis_crdt::Dot;
use osis_schema::Codec;
use osis_schema::core_types::BoxKey;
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
const BOXES_TO: &[u8] = b"node/boxes to";
const EPOCH_INTRO: &[u8] = b"node/epoch intro";
const KEYSETS: &[u8] = b"node/keysets";
const SEALED: &[u8] = b"node/sealed";
const BOXED: &[u8] = b"node/boxed";
const STEPS: &[u8] = b"node/steps";
const KEYSETS_INVALID: &[u8] = b"node/invalid-keysets";
const KEYSETS_INVALID_NAMES: &[u8] = b"node/invalid-keyset-names";
const SEALED_INVALID: &[u8] = b"node/sealed-invalid";
const NAMES: &[u8] = b"node/names";
const OUT_CAUSES: &[u8] = b"node/out-causes";
const RETENTION: &[u8] = b"node/retention";
const ORIGINALS: &[u8] = b"node/originals";
const SNAPSHOTS: &[u8] = b"node/snapshots";
/// What each addendum commit says (`validity::AddendaParts`), by commit ID.
pub(super) const ADDENDA: &[u8] = b"node/addenda";
/// Per role commit, what perm's adaptation reads of its held `roles.0` parts (`validity::PermParts`): written with the commit record (`Tx::put_commit`), so an open
/// adapts these rows instead of decoding the bodies.
pub(super) const PERM_PARTS: &[u8] = b"node/perm";

/// A record key or value of the persisted index.
pub(crate) trait Rec: Sized {
    fn to(&self) -> Value;
    fn from(v: &Value) -> Option<Self>;
}

impl Rec for CommitId {
    fn to(&self) -> Value {
        Value::Bytes(self.0.to_vec())
    }
    fn from(v: &Value) -> Option<Self> {
        match v {
            Value::Bytes(b) => Some(CommitId(b.as_slice().try_into().ok()?)),
            _ => None,
        }
    }
}
impl Rec for Tid {
    fn to(&self) -> Value {
        Value::Bytes(self.as_bytes().to_vec())
    }
    fn from(v: &Value) -> Option<Self> {
        match v {
            Value::Bytes(b) => Some(Tid::from_bytes(b.as_slice().try_into().ok()?)),
            _ => None,
        }
    }
}
/// A thing by its 15 tid bytes, a key by its 32.
impl Rec for osis_base::Holder {
    fn to(&self) -> Value {
        match self {
            osis_base::Holder::Thing(t) => t.to(),
            osis_base::Holder::Key(k) => Value::Bytes(k.0.to_vec()),
        }
    }
    fn from(v: &Value) -> Option<Self> {
        match v {
            Value::Bytes(b) if b.len() == 32 => Some(osis_base::Holder::Key(osis_base::SignKey(b.as_slice().try_into().ok()?))),
            v => Some(osis_base::Holder::Thing(Rec::from(v)?)),
        }
    }
}
impl Rec for usize {
    fn to(&self) -> Value {
        Value::uint(*self as u64)
    }
    fn from(v: &Value) -> Option<Self> {
        match v {
            Value::Int(i) => usize::try_from(*i).ok(),
            _ => None,
        }
    }
}
impl Rec for Ts {
    fn to(&self) -> Value {
        Value::uint(self.to_u64())
    }
    fn from(v: &Value) -> Option<Self> {
        match v {
            Value::Int(i) => Ts::from_u64(u64::try_from(*i).ok()?),
            _ => None,
        }
    }
}
impl Rec for Role {
    fn to(&self) -> Value {
        self.to_value()
    }
    fn from(v: &Value) -> Option<Self> {
        Role::from_value(v).ok()
    }
}
impl Rec for super::HeldKeyset {
    fn to(&self) -> Value {
        let left_out: Vec<(Tid, osis_crypto::Epoch, BTreeSet<CommitId>)> = self.left_out.iter().flat_map(|(m, xs)| xs.iter().map(|(x, c)| (*m, *x, c.clone()))).collect();
        Value::List(vec![self.lists.to(), self.kem_in.to(), self.since.to(), self.names.to(), left_out.to(), self.lowerings.to(), self.by.to(), self.rotations.to(), self.key.to()])
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(f) = v else { return None };
        let [lists, kem_in, since, names, left_out, lowerings, by, rotations, key] = f.as_slice() else { return None };
        let (key, rotations) = (Rec::from(key)?, Rec::from(rotations)?);
        let (lists, kem_in, since, names, lowerings, by) = (Rec::from(lists)?, Rec::from(kem_in)?, Rec::from(since)?, Rec::from(names)?, Rec::from(lowerings)?, Rec::from(by)?);
        let mut out: BTreeMap<Tid, BTreeMap<osis_crypto::Epoch, BTreeSet<CommitId>>> = BTreeMap::new();
        for (m, x, c) in <Vec<(Tid, osis_crypto::Epoch, BTreeSet<CommitId>)> as Rec>::from(left_out)? {
            out.entry(m).or_default().insert(x, c);
        }
        Some(super::HeldKeyset { lists, kem_in, since, names, left_out: out, lowerings, by, rotations, key })
    }
}
impl Rec for super::SealedAt {
    // `[holder, keysets]` pairs: an open-form box names none
    fn to(&self) -> Value {
        self.keysets.iter().map(|(m, ks)| (*m, ks.clone())).collect::<Vec<_>>().to()
    }
    fn from(v: &Value) -> Option<Self> {
        Some(super::SealedAt { keysets: <Vec<(Tid, BTreeSet<osis_crypto::Epoch>)> as Rec>::from(v)?.into_iter().collect() })
    }
}
impl Rec for BoxKey {
    fn to(&self) -> Value {
        self.to_value()
    }
    fn from(v: &Value) -> Option<Self> {
        BoxKey::from_value(v).ok()
    }
}
impl Rec for osis_crypto::Epoch {
    fn to(&self) -> Value {
        self.to_wire()
    }
    fn from(v: &Value) -> Option<Self> {
        osis_crypto::Epoch::from_wire(v).ok()
    }
}
impl Rec for Value {
    fn to(&self) -> Value {
        self.clone()
    }
    fn from(v: &Value) -> Option<Self> {
        Some(v.clone())
    }
}
impl Rec for Dot {
    fn to(&self) -> Value {
        records::dot_value(self)
    }
    fn from(v: &Value) -> Option<Self> {
        records::dot_of(v).ok()
    }
}
impl Rec for osis_base::Ak {
    fn to(&self) -> Value {
        Value::Str(self.as_str().to_string())
    }
    fn from(v: &Value) -> Option<Self> {
        match v {
            Value::Str(s) => osis_base::Ak::new(s).ok(),
            _ => None,
        }
    }
}
impl Rec for osis_crdt::Frontiers {
    fn to(&self) -> Value {
        Value::List(self.sources().map(|(s, c)| Value::List(vec![s.to(), Value::uint(c)])).collect())
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(x) = v else { return None };
        let mut out = osis_crdt::Frontiers::default();
        for e in x {
            let (s, c) = <(osis_crdt::Source, usize) as Rec>::from(e)?;
            out.insert(&s, c as u64).then_some(())?;
        }
        Some(out)
    }
}
impl Rec for crate::retention::snapshot::Spans {
    fn to(&self) -> Value {
        Value::List(self.entries().map(|(s, lo, hi)| Value::List(vec![s.to(), Value::uint(lo), Value::uint(hi)])).collect())
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(x) = v else { return None };
        let e = x.iter().map(<(osis_crdt::Source, u64, u64) as Rec>::from).collect::<Option<Vec<_>>>()?;
        Some(crate::retention::snapshot::Spans::of(e))
    }
}
impl Rec for crate::retention::snapshot::Carried {
    fn to(&self) -> Value {
        self.spans().to()
    }
    fn from(v: &Value) -> Option<Self> {
        Some(crate::retention::snapshot::Carried::of(Rec::from(v)?))
    }
}
impl Rec for osis_crdt::Facts {
    fn to(&self) -> Value {
        let row = |((ts, src), f): (&(Ts, osis_crdt::Source), &osis_crdt::Fact)| Value::List(vec![ts.to(), src.to(), Value::uint(f.by as u64), f.purge_author.to()]);
        Value::List(self.iter().map(row).collect())
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(x) = v else { return None };
        let mut out = osis_crdt::Facts::new();
        for e in x {
            let Value::List(r) = e else { return None };
            let [ts, src, by, purge_author] = r.as_slice() else { return None };
            let by = osis_base::PurgeBy::from_id(<u64 as Rec>::from(by)?)?;
            out.insert((<Ts as Rec>::from(ts)?, <osis_crdt::Source as Rec>::from(src)?), osis_crdt::Fact { by, purge_author: Rec::from(purge_author)? });
        }
        Some(out)
    }
}
impl Rec for [u8; 32] {
    fn to(&self) -> Value {
        Value::bytes(self)
    }
    fn from(v: &Value) -> Option<Self> {
        match v {
            Value::Bytes(b) => b.as_slice().try_into().ok(),
            _ => None,
        }
    }
}
impl<T: Rec + Ord> Rec for BTreeSet<T> {
    fn to(&self) -> Value {
        Value::List(self.iter().map(Rec::to).collect())
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(x) = v else { return None };
        x.iter().map(T::from).collect()
    }
}
impl<T: Rec> Rec for Vec<T> {
    fn to(&self) -> Value {
        Value::List(self.iter().map(Rec::to).collect())
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(x) = v else { return None };
        x.iter().map(T::from).collect()
    }
}
impl Rec for osis_crdt::Source {
    fn to(&self) -> Value {
        Value::Bytes(match self.kind() {
            osis_crdt::SourceKind::Session(s) => s.to_bytes().to_vec(),
            osis_crdt::SourceKind::Commit(c) => c.0.to_vec(),
            osis_crdt::SourceKind::Derived(_) => Vec::new(),
        })
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::Bytes(b) = v else { return None };
        if let Ok(s) = <[u8; 31]>::try_from(b.as_slice()) {
            return Some(osis_crdt::Source::session(osis_crdt::Session::from_bytes(&s)));
        }
        Some(osis_crdt::Source::commit(CommitId(b.as_slice().try_into().ok()?)))
    }
}
impl Rec for std::sync::Arc<osis_schema::core_types::RetentionSetting> {
    fn to(&self) -> Value {
        self.to_value()
    }
    fn from(v: &Value) -> Option<Self> {
        Codec::from_value(v).ok().map(std::sync::Arc::new)
    }
}
impl Rec for () {
    fn to(&self) -> Value {
        Value::List(Vec::new())
    }
    fn from(_: &Value) -> Option<Self> {
        Some(())
    }
}
impl<A: Rec, B: Rec> Rec for (A, B) {
    fn to(&self) -> Value {
        Value::List(vec![self.0.to(), self.1.to()])
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(x) = v else { return None };
        let [a, b] = x.as_slice() else { return None };
        Some((A::from(a)?, B::from(b)?))
    }
}
impl<A: Rec, B: Rec, C: Rec> Rec for (A, B, C) {
    fn to(&self) -> Value {
        Value::List(vec![self.0.to(), self.1.to(), self.2.to()])
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(x) = v else { return None };
        let [a, b, c] = x.as_slice() else { return None };
        Some((A::from(a)?, B::from(b)?, C::from(c)?))
    }
}
impl<A: Rec, B: Rec, C: Rec, D: Rec> Rec for (A, B, C, D) {
    fn to(&self) -> Value {
        Value::List(vec![self.0.to(), self.1.to(), self.2.to(), self.3.to()])
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(x) = v else { return None };
        let [a, b, c, d] = x.as_slice() else { return None };
        Some((A::from(a)?, B::from(b)?, C::from(c)?, D::from(d)?))
    }
}

impl<A: Rec, B: Rec, C: Rec, D: Rec, E: Rec> Rec for (A, B, C, D, E) {
    fn to(&self) -> Value {
        Value::List(vec![self.0.to(), self.1.to(), self.2.to(), self.3.to(), self.4.to()])
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(x) = v else { return None };
        let [a, b, c, d, e] = x.as_slice() else { return None };
        Some((A::from(a)?, B::from(b)?, C::from(c)?, D::from(d)?, E::from(e)?))
    }
}

impl Rec for super::Intro {
    fn to(&self) -> Value {
        (self.ts, self.commit, if self.own { 1u64 } else { 0 }).to()
    }
    fn from(v: &Value) -> Option<Self> {
        let (ts, commit, own) = <(Option<Ts>, CommitId, u64) as Rec>::from(v)?;
        Some(super::Intro { ts, commit, own: own == 1 })
    }
}

impl Rec for osis_perm::Point {
    fn to(&self) -> Value {
        Value::List(vec![self.ts.to(), self.node.to(), self.commit.to()])
    }
    fn from(v: &Value) -> Option<Self> {
        let (ts, node, commit) = Rec::from(v)?;
        Some(osis_perm::Point { ts, node, commit })
    }
}
impl<T: Rec> Rec for Option<T> {
    fn to(&self) -> Value {
        Value::List(self.iter().map(Rec::to).collect())
    }
    fn from(v: &Value) -> Option<Self> {
        match v {
            Value::List(l) if l.is_empty() => Some(None),
            Value::List(l) if l.len() == 1 => Some(Some(T::from(l.first()?)?)),
            _ => None,
        }
    }
}
impl Rec for osis_perm::Grant {
    fn to(&self) -> Value {
        Value::List(vec![self.role.to(), self.until.map(|u| u.0).to(), Value::Bool(self.may_grant), Value::Bool(self.retain), self.floor.to()])
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(x) = v else { return None };
        let [role, until, Value::Bool(may_grant), Value::Bool(retain), floor] = x.as_slice() else { return None };
        let until = <Option<u64> as Rec>::from(until)?.map(Time);
        Some(osis_perm::Grant { role: Rec::from(role)?, until, may_grant: *may_grant, retain: *retain, floor: Rec::from(floor)? })
    }
}
impl Rec for u64 {
    fn to(&self) -> Value {
        Value::uint(*self)
    }
    fn from(v: &Value) -> Option<Self> {
        match v {
            Value::Int(i) => u64::try_from(*i).ok(),
            _ => None,
        }
    }
}

impl Rec for crate::apply::validity::AddendaParts {
    fn to(&self) -> Value {
        Value::List(self.0.iter().map(|(t, es)| Value::List(vec![t.to(), Value::List(es.iter().map(|(r, l)| Value::List(vec![r.to(), Value::List(l.iter().map(Rec::to).collect())])).collect())])).collect())
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(x) = v else { return None };
        let mut out = Vec::with_capacity(x.len());
        for p in x {
            let Value::List(p) = p else { return None };
            let [t, Value::List(items)] = p.as_slice() else { return None };
            let es = items
                .iter()
                .map(|e| {
                    let Value::List(e) = e else { return None };
                    let [r, Value::List(l)] = e.as_slice() else { return None };
                    Some((Rec::from(r)?, std::sync::Arc::new(l.iter().map(Rec::from).collect::<Option<_>>()?)))
                })
                .collect::<Option<Vec<_>>>()?;
            out.push((Rec::from(t)?, es));
        }
        Some(crate::apply::validity::AddendaParts(out))
    }
}

impl Rec for crate::apply::validity::PermParts {
    fn to(&self) -> Value {
        let grants = self
            .grants
            .iter()
            .map(|(ai, es)| {
                let es = es
                    .iter()
                    .map(|(d, k, v)| {
                        let v = match v {
                            None => Value::Int(0),
                            Some(v) => v.to(),
                        };
                        Value::List(vec![records::dot_value(d), k.to(), v])
                    })
                    .collect();
                Value::List(vec![Value::uint(*ai as u64), Value::List(es)])
            })
            .collect();
        Value::List(grants)
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(grants) = v else { return None };
        let mut out = crate::apply::validity::PermParts::default();
        for p in grants {
            let Value::List(p) = p else { return None };
            let [ai, Value::List(items)] = p.as_slice() else { return None };
            let es = items
                .iter()
                .map(|e| {
                    let Value::List(e) = e else { return None };
                    let [d, k, v] = e.as_slice() else { return None };
                    let v = match v {
                        Value::Int(0) => None,
                        v => Some(Rec::from(v)?),
                    };
                    Some((records::dot_of(d).ok()?, Rec::from(k)?, v))
                })
                .collect::<Option<Vec<_>>>()?;
            out.grants.push((<usize as Rec>::from(ai)?, es));
        }
        Some(out)
    }
}

pub(super) fn enc<T: Rec>(x: &T) -> Vec<u8> {
    osis_base::encode(&x.to())
}

fn dec<T: Rec>(b: &[u8]) -> Result<T> {
    let lim = osis_base::Limits::new(16, b.len());
    let v = osis_base::decode(b, &lim).map_err(|_| Error::Corrupt("index record"))?;
    T::from(&v).ok_or(Error::Corrupt("index record"))
}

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
    let row = |k: &(Tid, osis_base::Ak)| m.get(k).map(|i| enc(&i.values().cloned().collect::<Vec<V>>()));
    let mode = txn.is_memory();
    let (mem, dur): (Vec<_>, Vec<_>) = keys.into_iter().partition(|(_, a)| a.ephemeral());
    put_rows(txn, name, dur, row)?;
    txn.set_memory(true);
    let r = put_rows(txn, name, mem, row);
    txn.set_memory(mode);
    r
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

/// Writes commit `id`'s row of index `name`, a table keyed by commit.
fn put_commit_row<T: Rec>(tx: &mut Tx<'_>, name: &[u8], id: &CommitId, row: &T, shred: Shred) -> Result<()> {
    let t = tx.txn.index(name)?;
    tx.txn.table_put(t, &id.0, enc(row), shred)?;
    Ok(())
}

fn remove_commit_row(tx: &mut Tx<'_>, name: &[u8], id: &CommitId) -> Result<()> {
    let t = tx.txn.index(name)?;
    tx.txn.table_remove(t, &id.0, Shred::Yes)?;
    Ok(())
}

/// Every row of index `name`, a table keyed by commit; an error (`what`) when one does not
/// decode (the open then rebuilds).
fn load_commit_rows<T: Rec>(tx: &mut Tx<'_>, name: &[u8], what: &'static str) -> Result<BTreeMap<CommitId, T>> {
    let t = tx.txn.index(name)?;
    let mut out = BTreeMap::new();
    scan_table(&mut tx.txn, t, &[], None, |k, v| {
        let id = CommitId(k.as_slice().try_into().map_err(|_| Error::Corrupt(what))?);
        let lim = osis_base::Limits::new(2 * osis_base::format::MAX_OBJECT_DEPTH, v.len());
        let v = osis_base::decode(&v, &lim).map_err(|_| Error::Corrupt(what))?;
        out.insert(id, Rec::from(&v).ok_or(Error::Corrupt(what))?);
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
    load_commit_rows(tx, ADDENDA, "addenda row")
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
    load_commit_rows(tx, PERM_PARTS, "grants row")
}

/// What of a commit its record holds ahead of its blob (version 1): received, origin, dropped
/// parts and what each keeps (`Hold::Dropped`), and the header's linked lists (a held header is
/// whole on its own: the list blobs live by the sync rules, gone at the commit's expiry).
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
        let role = d.role.map_or(0, |r| 1 + r as u8);
        w = w.u32(a as u32).u8(u8::from(d.as_cover()) | u8::from(d.why == super::DropFor::Destroyed) << 1 | role << 2 | u8::from(d.why == super::DropFor::Invalid) << 6 | u8::from(d.strips) << 7).u32(d.covered_by.len() as u32);
        for s in &d.covered_by {
            w = w.raw(&s.0);
        }
        w = w.u32(d.keysets.len() as u32);
        for k in &d.keysets {
            w = w.u8(k.role as u8).u64(k.epoch.n()).raw(k.epoch.nonce()).u32(k.lists.len() as u32);
            for x in &k.lists {
                w = w.u64(x.n()).raw(x.nonce());
            }
            w = match &k.kem {
                Some(x) => w.u8(1).bytes(x.as_bytes()),
                None => w.u8(0),
            };
            w = w.raw(&k.names).u32(k.left_out.len() as u32);
            for (m, x, causes) in &k.left_out {
                w = w.raw(m.as_bytes()).u64(x.n()).raw(x.nonce()).u32(causes.len() as u32);
                for c in causes {
                    w = w.raw(&c.0);
                }
            }
            w = w.u32(k.lowerings.len() as u32);
            for c in &k.lowerings {
                w = w.raw(&c.0);
            }
            w = w.u32(k.by.len() as u32);
            for c in &k.by {
                w = w.raw(&c.0);
            }
            w = match &k.key {
                Some(b) => w.u8(1).raw(b),
                None => w.u8(0),
            };
            w = match k.at {
                Some(t) => w.u8(1).u64(t.to_u64()),
                None => w.u8(0),
            };
        }
        w = w.u64(d.peer_delete_from);
        w = match d.dated {
            super::Dating::Live => w.u8(0),
            super::Dating::Replaced(r, x) => w.u8(1).u64(r.to_u64()).u64(x.to_u64()),
            super::Dating::Undated(at) => w.u8(2).u64(at.to_u64()),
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
        let role = core.ix.rotation_role.get(&(*id, ai)).map_or(0, |r| 1 + *r as u8);
        out.push(u8::from(*v) | (role << 1) | (u8::from(m.missing(ai)) << 5) | (u8::from(m.whole(ai)) << 6));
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
        let mut keysets = Vec::new();
        for _ in 0..r.u32()? {
            let role = Role::ALL.get(<usize as From<u8>>::from(r.u8()?)).copied().ok_or(Error::Corrupt("dropped keyset role"))?;
            let e = osis_crypto::Epoch::new(r.u64()?, r.arr()?).map_err(|_| Error::Corrupt("dropped keyset epoch"))?;
            let mut lists = Vec::new();
            for _ in 0..r.u32()? {
                lists.push(osis_crypto::Epoch::new(r.u64()?, r.arr()?).map_err(|_| Error::Corrupt("dropped keyset epoch"))?);
            }
            let key = || Error::Corrupt("dropped keyset key");
            let kem = if r.u8()? != 0 { Some(osis_crypto::KemPublicKey::from_slice(r.bytes()?).map_err(|_| key())?) } else { None };
            let names = r.arr()?;
            let mut left_out = Vec::new();
            for _ in 0..r.u32()? {
                let m = Tid::from_bytes(r.arr()?);
                let x = osis_crypto::Epoch::new(r.u64()?, r.arr()?).map_err(|_| Error::Corrupt("dropped keyset epoch"))?;
                let mut causes = Vec::new();
                for _ in 0..r.u32()? {
                    causes.push(CommitId(r.arr()?));
                }
                left_out.push((m, x, causes));
            }
            let mut lowerings = Vec::new();
            for _ in 0..r.u32()? {
                lowerings.push(CommitId(r.arr()?));
            }
            let mut by = Vec::new();
            for _ in 0..r.u32()? {
                by.push(CommitId(r.arr()?));
            }
            let key = if r.u8()? != 0 { Some(r.arr()?) } else { None };
            let at = if r.u8()? != 0 { Some(Ts::from_u64(r.u64()?).ok_or(Error::Corrupt("dropped keyset stamp"))?) } else { None };
            keysets.push(super::KeysetRec { role, epoch: e, lists, kem, names, left_out, lowerings, by, key, at });
        }
        let peer_delete_from = r.u64()?;
        let ts = |n| Ts::from_u64(n).ok_or(Error::Corrupt("dropped part's date"));
        let dated = match r.u8()? {
            0 => super::Dating::Live,
            1 => super::Dating::Replaced(ts(r.u64()?)?, ts(r.u64()?)?),
            2 => super::Dating::Undated(ts(r.u64()?)?),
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
        let role = Role::ALL.get(<usize as From<u8>>::from((flags >> 2) & 7).wrapping_sub(1)).copied();
        dropped.insert(a, super::Dropped { covered_by, why: if flags & 1 != 0 { super::DropFor::Cover } else if flags & 64 != 0 { super::DropFor::Invalid } else if flags & 2 != 0 { super::DropFor::Destroyed } else { super::DropFor::Other }, peer_delete_from, dated, setting, role, keysets, superseded: false, strips: flags & 128 != 0 });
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
        let mut s: BTreeSet<CommitId> = c.ix.commits.logged().into_iter().collect();
        s.extend(c.ix.rotation_role.logged().into_iter().map(|k| k.0));
        s.into_iter().collect()
    };
    if !ids.is_empty() {
        let t = txn.index(METAS)?;
        let mode = txn.is_memory();
        for id in &ids {
            match c.ix.commits.get(id) {
                Some(m) => {
                    // a memory commit's row is memory, whichever transaction writes it
                    txn.set_memory(mode || m.view.memory);
                    txn.table_put(t, &id.0, meta_row(c, id, m), Shred::No)?;
                    txn.set_memory(mode);
                }
                None => {
                    txn.table_remove(t, &id.0, Shred::No)?;
                }
            };
        }
    }
    put_setmap(txn, BOXES_TO, &c.ix.boxes_to, all)?;
    put_map(txn, EPOCH_INTRO, &c.ix.epoch_intro, all)?;
    put_map(txn, KEYSETS, &c.ix.keysets, all)?;
    put_map(txn, SEALED, &c.ix.sealed, all)?;
    put_map(txn, BOXED, &c.ix.boxed, all)?;
    put_setmap(txn, STEPS, &c.ix.steps, all)?;
    put_setmap(txn, KEYSETS_INVALID, &c.ix.keysets_invalid, all)?;
    put_setmap(txn, KEYSETS_INVALID_NAMES, &c.ix.keysets_invalid_names, all)?;
    put_setmap(txn, SEALED_INVALID, &c.ix.sealed_invalid, all)?;
    put_setmap(txn, OUT_CAUSES, &c.ix.out_causes, all)?;
    put_setmap(txn, NAMES, &c.ix.names_on, all)?;
    put_nested(txn, RETENTION, &c.ix.retention, all)?;
    put_setmap(txn, ORIGINALS, &c.ix.originals, all)?;
    put_aspect_nested(txn, SNAPSHOTS, &c.ix.snapshots, all)?;
    write_secrets(tx, all)?;
    Ok(())
}

/// The held epochs' rows (`records::SECRETS`, shredded): what the running transaction changed of
/// `Indexes::secrets` (`all`: every thing, and no row for one not held). The one place they are
/// written, so the store holds what the index does by construction.
fn write_secrets(tx: &mut Tx<'_>, all: bool) -> Result<()> {
    let row = |a: &Tid| [records::SECRETS, a.as_bytes()].concat();
    let mut things: BTreeSet<Tid> = if all { tx.core.ix.secrets.keys().copied().collect() } else { tx.core.ix.secrets.logged().into_iter().collect() };
    if all {
        tx.scan(records::SECRETS, |k, _| {
            things.insert(Tid::from_bytes(k.try_into().map_err(|_| Error::Corrupt("secrets"))?));
            Ok(())
        })?;
    }
    for a in things {
        match tx.core.ix.secrets.get(&a) {
            Some(e) => tx.txn.put_local(&row(&a), &super::secrets::encode_epochs(e), Shred::Yes)?,
            None => {
                tx.txn.remove_local(&row(&a), Shred::Yes)?;
            }
        }
    }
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

/// Writes what the running transaction changed in the persisted indexes (before it commits).
pub(crate) fn persist(tx: &mut Tx<'_>) -> Result<()> {
    write(tx, false)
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
/// validity. `None` when it does not decode; a store failure fails it.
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
    match r {
        Ok(()) => Ok(Some(parts)),
        Err(e) if e.is_store() => Err(e),
        Err(_) => Ok(None),
    }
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
            hold.push(super::Hold::stored(ai, &mut head, p & 32 != 0, p & 64 != 0));
            if let Some(r) = Role::ALL.get(<usize as From<u8>>::from((p >> 1) & 7).wrapping_sub(1)) {
                tx.core.ix.rotation_role.insert((id, ai), *r);
            }
        }
        let view = Arc::new(super::View::of(&header, paths));
        crate::apply::index_commit(tx.core, &id, &view, &header);
        let mut m = Meta::of(view, header, head.received, head.origin, head.repair.clone(), head.signed, valid, hold);
        m.set_rights(rights);
        tx.core.put_meta(id, m);
        tx.core.index_validity(&id);
    }
    drop(_ms);
    for ((m, x), _) in scan::<(Tid, (Tid, Value))>(tx, BOXES_TO)? {
        if tx.core.ix.boxes_to.insert(m, x) {
            tx.core.note_boxes(m);
        }
    }
    for (k, v) in scan::<(Tid, Role, osis_crypto::Epoch)>(tx, EPOCH_INTRO)? {
        tx.core.ix.epoch_intro.insert(k, dec(&v)?);
    }
    for (k, v) in scan::<(Tid, Role, osis_crypto::Epoch)>(tx, KEYSETS)? {
        tx.core.ix.keysets.insert(k, dec(&v)?);
    }
    for (k, v) in scan::<(Tid, CommitId, Role, osis_crypto::Epoch)>(tx, SEALED)? {
        tx.core.ix.sealed.insert(k, dec(&v)?);
    }
    for (k, v) in scan::<(Tid, Role, osis_crypto::Epoch, CommitId)>(tx, BOXED)? {
        tx.core.ix.boxed.insert(k, dec(&v)?);
    }
    for ((k, x), _) in scan::<((Tid, osis_crypto::Epoch), ([u8; 32], osis_crypto::Epoch))>(tx, STEPS)? {
        tx.core.ix.steps.insert(k, x);
    }
    for ((k, c), _) in scan::<((Tid, Role, osis_crypto::Epoch), CommitId)>(tx, KEYSETS_INVALID)? {
        tx.core.ix.keysets_invalid.insert(k, c);
    }
    for ((k, c), _) in scan::<((Tid, Role, osis_crypto::Epoch), CommitId)>(tx, KEYSETS_INVALID_NAMES)? {
        tx.core.ix.keysets_invalid_names.insert(k, c);
    }
    for ((k, x), _) in scan::<((Tid, Role, osis_crypto::Epoch), (Tid, osis_crypto::Epoch))>(tx, SEALED_INVALID)? {
        tx.core.ix.sealed_invalid.insert(k, x);
    }
    for ((k, c), _) in scan::<((Tid, CommitId, Tid), CommitId)>(tx, OUT_CAUSES)? {
        tx.core.ix.out_causes.insert(k, c);
    }
    for ((a, c), _) in scan::<(Tid, CommitId)>(tx, NAMES)? {
        tx.core.name(a, c);
    }
    for ((k, x), _) in scan::<((Tid, osis_base::Ak), (Ts, CommitId))>(tx, ORIGINALS)? {
        tx.core.ix.originals.insert(k, x);
    }
    for (k, v) in scan::<Tid>(tx, RETENTION)? {
        for (p, s) in dec::<Vec<(osis_perm::Point, std::sync::Arc<osis_schema::core_types::RetentionSetting>)>>(&v)? {
            tx.core.ix.retention.insert(k, p, s);
        }
    }
    for (k, v) in scan::<(Tid, osis_base::Ak)>(tx, SNAPSHOTS)? {
        for s in dec::<Vec<super::HeldSnapshot>>(&v)? {
            tx.core.ix.snapshots.insert(k.clone(), (s.0, s.1), s);
        }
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
        for k in ["a", "b", "c", "d", "e", "f", "g", "h", "i"] {
            m.set(t, &Ak::new(format!("x:{k}.0")).unwrap(), &Value::Int(1)).unwrap();
        }
        let id = lp.peers[0].commit(m).unwrap().unwrap();
        let e = &lp.peers[0].engine;
        let mut meta = e.core.ix.commits.get(&id).unwrap().clone();
        let cover = Dropped { covered_by: [c].into(), why: DropFor::Cover, peer_delete_from: 7, ..Dropped::default() };
        let invalid = Dropped { why: DropFor::Invalid, ..Dropped::default() };
        let other = Dropped { why: DropFor::Other, peer_delete_from: 3, ..Dropped::default() };
        let states = [
            Hold::Body { whole: false },
            Hold::Body { whole: true },
            Hold::Leftover { whole: true, own_live: true },
            Hold::Leftover { whole: false, own_live: false },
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
        let back: Vec<Hold> = parts.iter().enumerate().map(|(ai, p)| Hold::stored(ai, &mut head, p & 32 != 0, p & 64 != 0)).collect();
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
