//! Which commits a held commit names (spec/permissions.md §5.4 Filter): what the filter's closure
//! takes out with a filtered commit (`HeldSet::naming`). Facts of a commit's signed header and
//! bodies, whatever their validity, noted as its parts are read and kept while it is held
//! (`records::NAMES`), whatever becomes of the bodies: a commit whose body dropped still names
//! what it named, so it stays out with what it names.

use crate::apply::PartsRead;
use crate::engine::{records, Core, Tx};
use crate::error::{Error, Result};
use osis_base::{CommitId, Tid, Value};
use osis_commit::{Header, Kind};
use osis_crypto::Epoch;
use osis_store::Shred;
use std::collections::BTreeSet;

/// One thing a commit names, or a keyset it writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Name {
    /// A keyset its rotation writes (a role commit's `keys.0` delta): actor and epoch. What
    /// names the epoch names the commit.
    Writes(Tid, Epoch),
    /// Another commit whose lowerings a keyset it writes carries (spec/crypto.md §4 Carried
    /// lowerings).
    Commit(CommitId),
    /// An epoch of an actor: one a keyset lists, a snapshot's copy of a keyset, one a box is at
    /// or a box is sealed at (the holder's keyset), or a thing's write epoch in its header
    /// (spec/wire.md §4 field 7).
    Epoch(Tid, Epoch),
}

impl Name {
    fn to(self) -> Value {
        match self {
            Name::Writes(t, e) => Value::List(vec![Value::Int(0), Value::Bytes(t.as_bytes().to_vec()), e.to_wire()]),
            Name::Commit(c) => Value::List(vec![Value::Int(1), Value::Bytes(c.0.to_vec())]),
            Name::Epoch(t, e) => Value::List(vec![Value::Int(2), Value::Bytes(t.as_bytes().to_vec()), e.to_wire()]),
        }
    }

    fn from(v: &Value) -> Option<Name> {
        let Value::List(f) = v else { return None };
        let tid = |b: &Value| match b {
            Value::Bytes(b) => Some(Tid::from_bytes(b.as_slice().try_into().ok()?)),
            _ => None,
        };
        match f.as_slice() {
            [Value::Int(0), t, e] => Some(Name::Writes(tid(t)?, Epoch::from_wire(e).ok()?)),
            [Value::Int(1), Value::Bytes(c)] => Some(Name::Commit(CommitId(c.as_slice().try_into().ok()?))),
            [Value::Int(2), t, e] => Some(Name::Epoch(tid(t)?, Epoch::from_wire(e).ok()?)),
            _ => None,
        }
    }
}

fn row(id: &CommitId, n: Name) -> Vec<u8> {
    [records::NAMES, &id.0[..], &n.to().to_bytes()].concat()
}

/// What header `h` of commit `id` and its parts `parts` name.
fn names_of(h: &Header, id: &CommitId, parts: &PartsRead<'_>) -> BTreeSet<Name> {
    let mut out: BTreeSet<Name> = h.epochs.iter().map(|(t, e)| Name::Epoch(*t, *e)).collect();
    for (i, (ai, d)) in parts.all().iter().enumerate() {
        let Some(a) = h.aspects.get(*ai) else { continue };
        if let Some(k) = parts.keys(i) {
            for r in &k.recs {
                // a rotation writes its keysets; a snapshot's copy names the epoch
                out.insert(if h.kind == Kind::Role { Name::Writes(a.tid, r.epoch) } else { Name::Epoch(a.tid, r.epoch) });
                out.extend(r.lists.iter().map(|e| Name::Epoch(a.tid, *e)));
                out.extend(r.lowerings.iter().filter(|c| *c != id).map(|c| Name::Commit(*c)));
            }
        } else if a.ak.as_str() == "secrets.0" {
            for (k, b) in crate::apply::keys::secrets_write(d.fragment()).boxes {
                if let Ok(e) = osis_keys::aspects::from_schema(&k.epoch) {
                    out.insert(Name::Epoch(a.tid, e));
                }
                out.extend(osis_keys::box_keysets(&b).into_iter().map(|e| Name::Epoch(k.holder.0, e)));
            }
        }
    }
    out
}

/// Notes what commit `id` names in its header and the parts read (`parts`). The walk reads it
/// again with them: a commit applied or a late role-class part is given to the walk again.
pub(crate) fn note(tx: &mut Tx<'_>, h: &Header, id: &CommitId, parts: &PartsRead<'_>) -> Result<()> {
    for n in names_of(h, id, parts) {
        if !tx.core.ix.names.insert(*id, n) {
            continue;
        }
        tx.core.touch();
        if !matches!(n, Name::Writes(..)) {
            tx.core.ix.namers.insert(n, *id);
        }
        tx.txn.put_local(&row(id, n), &[], Shred::No)?;
    }
    Ok(())
}

/// Commit `id` is forgotten: what it names goes with it.
pub(crate) fn unindex(tx: &mut Tx<'_>, id: &CommitId) -> Result<()> {
    let names: Vec<Name> = tx.core.ix.names.get(id).into_iter().flatten().copied().collect();
    for n in names {
        tx.core.touch();
        tx.core.ix.names.remove(id, &n);
        tx.core.ix.namers.remove(&n, id);
        tx.txn.remove_local(&row(id, n), Shred::No)?;
    }
    Ok(())
}

/// Loads `Indexes::names` and `namers` (an open or reload).
pub(crate) fn load(tx: &mut Tx<'_>) -> Result<()> {
    let rows = tx.scan_rows(records::NAMES, |k, _| {
        let bad = || Error::Corrupt("names");
        let (c, n) = k.split_at_checked(32).ok_or_else(bad)?;
        let n = Value::from_bytes(n).as_ref().and_then(Name::from).ok_or_else(bad)?;
        Ok((CommitId(c.try_into().map_err(|_| bad())?), n))
    })?;
    for (c, n) in rows {
        tx.core.ix.names.insert(c, n);
        if !matches!(n, Name::Writes(..)) {
            tx.core.ix.namers.insert(n, c);
        }
    }
    Ok(())
}

/// The held commits naming commit `id` (`osis_perm::paths::Source::naming`): those carrying its
/// lowerings, and those naming an epoch whose keyset it writes.
pub(crate) fn naming(core: &Core, id: &CommitId) -> Vec<CommitId> {
    let mut out: BTreeSet<CommitId> = core.ix.namers.get(&Name::Commit(*id)).into_iter().flatten().copied().collect();
    for n in core.ix.names.get(id).into_iter().flatten() {
        if let Name::Writes(t, e) = n {
            out.extend(core.ix.namers.get(&Name::Epoch(*t, *e)).into_iter().flatten().copied());
        }
    }
    out.remove(id);
    out.into_iter().collect()
}
