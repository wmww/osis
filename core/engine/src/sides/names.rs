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

/// What a rotation commit writes and what other commits name: an epoch of a thing, or a salt of
/// a thing's derived epochs (spec/crypto.md §4 Derived epochs).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mark {
    Epoch(Tid, Epoch),
    Salt(Tid, [u8; 16]),
}

/// One thing a commit names, or a mark it writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Name {
    /// A mark its rotation writes (a role commit's `keys.0` delta): a keyset's epoch, and a salt
    /// rotation's salt. What names the mark names the commit, once every commit writing it is
    /// out.
    Writes(Mark),
    /// Another commit whose lowerings a keyset it writes carries (spec/crypto.md §4 Carried
    /// lowerings).
    Commit(CommitId),
    /// A mark: an epoch a keyset lists, a snapshot's copy of a keyset, one a box is at or a box
    /// is sealed at (the holder's keyset), a named epoch of the mint admin; a salt a keyset
    /// lists, copies or a named epoch is derived by; a thing's write epoch in its header (spec/wire.md
    /// §4 field 7): the random epoch it derives from and each salt on its derivation list.
    Names(Mark),
}

pub(crate) fn mark_to(m: Mark) -> Value {
    match m {
        Mark::Epoch(t, e) => Value::List(vec![Value::Int(0), Value::Bytes(t.as_bytes().to_vec()), e.to_wire()]),
        Mark::Salt(t, s) => Value::List(vec![Value::Int(1), Value::Bytes(t.as_bytes().to_vec()), Value::Bytes(s.to_vec())]),
    }
}

pub(crate) fn mark_from(v: &Value) -> Option<Mark> {
    let Value::List(f) = v else { return None };
    let tid = |b: &[u8]| Some(Tid::from_bytes(b.try_into().ok()?));
    match f.as_slice() {
        [Value::Int(0), Value::Bytes(t), e] => Some(Mark::Epoch(tid(t)?, Epoch::from_wire(e).ok()?)),
        [Value::Int(1), Value::Bytes(t), Value::Bytes(s)] => Some(Mark::Salt(tid(t)?, s.as_slice().try_into().ok()?)),
        _ => None,
    }
}

impl Name {
    fn to(self) -> Value {
        match self {
            Name::Writes(m) => Value::List(vec![Value::Int(0), mark_to(m)]),
            Name::Commit(c) => Value::List(vec![Value::Int(1), Value::Bytes(c.0.to_vec())]),
            Name::Names(m) => Value::List(vec![Value::Int(2), mark_to(m)]),
        }
    }

    fn from(v: &Value) -> Option<Name> {
        let Value::List(f) = v else { return None };
        match f.as_slice() {
            [Value::Int(0), m] => Some(Name::Writes(mark_from(m)?)),
            [Value::Int(1), Value::Bytes(c)] => Some(Name::Commit(CommitId(c.as_slice().try_into().ok()?))),
            [Value::Int(2), m] => Some(Name::Names(mark_from(m)?)),
            _ => None,
        }
    }
}

fn row(id: &CommitId, n: Name) -> Vec<u8> {
    [records::NAMES, &id.0[..], &n.to().to_bytes()].concat()
}

/// A salt other than the zero salt (which no rotation writes).
fn salt(t: Tid, s: [u8; 16]) -> Option<Name> {
    (s != osis_crypto::ZERO_SALT).then_some(Name::Names(Mark::Salt(t, s)))
}

/// What header `h` of commit `id` and its parts `parts` name; `mint` gives a thing's mint admin.
fn names_of(h: &Header, id: &CommitId, parts: &PartsRead<'_>, mint: &dyn Fn(&Tid) -> Option<Tid>) -> BTreeSet<Name> {
    let mut out = BTreeSet::new();
    for (t, w) in &h.epochs {
        let root = w.chain.last().map_or(*t, |hop| hop.0);
        out.insert(Name::Names(Mark::Epoch(root, w.epoch)));
        // each hop's salt is of the thing below it
        let below = std::iter::once(*t).chain(w.chain.iter().map(|hop| hop.0));
        out.extend(below.zip(&w.chain).filter_map(|(b, hop)| salt(b, hop.1)));
    }
    for (i, (ai, d)) in parts.all().iter().enumerate() {
        let Some(a) = h.aspects.get(*ai) else { continue };
        if let Some(k) = parts.keys(i) {
            let role = h.kind == Kind::Role;
            for r in &k.recs {
                // a rotation writes its keysets; a snapshot's copy names the epoch
                let e = Mark::Epoch(a.tid, r.epoch);
                out.insert(if role { Name::Writes(e) } else { Name::Names(e) });
                out.extend(r.lists.iter().map(|e| Name::Names(Mark::Epoch(a.tid, *e))));
                out.extend(r.lowerings.iter().filter(|c| *c != id).map(|c| Name::Commit(*c)));
            }
            for ks in k.write.keysets.values() {
                if let Some(s) = ks.salt {
                    let m = Mark::Salt(a.tid, s);
                    out.insert(if role { Name::Writes(m) } else { Name::Names(m) });
                }
                out.extend(ks.salts.iter().filter_map(|s| salt(a.tid, *s)));
            }
            let m = mint(&a.tid);
            for (_, n) in crate::apply::keys::named_in(d.fragment()) {
                out.extend(salt(a.tid, n.salt));
                if let (Some(m), Ok(b)) = (m, osis_keys::aspects::from_schema(&n.base)) {
                    out.insert(Name::Names(Mark::Epoch(m, b)));
                }
            }
        } else if a.ak.as_str() == "secrets.0" {
            for (k, b) in crate::apply::keys::secrets_write(d.fragment()).boxes {
                if let Ok(e) = osis_keys::aspects::from_schema(&k.epoch) {
                    out.insert(Name::Names(Mark::Epoch(a.tid, e)));
                }
                out.extend(osis_keys::box_keysets(&b).into_iter().map(|e| Name::Names(Mark::Epoch(k.holder.0, e))));
            }
        }
    }
    out
}

/// Notes what commit `id` names in its header and the parts read (`parts`). The walk reads it
/// again with them: a commit applied or a late role-class part is given to the walk again.
pub(crate) fn note(tx: &mut Tx<'_>, h: &Header, id: &CommitId, parts: &PartsRead<'_>) -> Result<()> {
    let core = &*tx.core;
    let names = names_of(h, id, parts, &|t| core.mint_admin(t));
    for n in names {
        if !tx.core.ix.names.insert(*id, n) {
            continue;
        }
        tx.core.touch();
        tx.core.ix.namers.insert(n, *id);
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
        tx.core.ix.namers.insert(n, c);
    }
    Ok(())
}

/// The held commits naming commit `id` (`osis_perm::paths::Source::naming`), the commits `gone`
/// out (`id` among them): those carrying its lowerings, and those naming a mark it writes that
/// no held commit outside `gone` writes.
///
/// Invariant: a mark goes only with every commit writing it. Anyone can write a keyset of an
/// existing epoch or salt again (the keyset is public), in a commit of any validity: were one
/// such commit going enough, a removed party's lowering (filtered where it is sided against)
/// re-writing an honest epoch's keyset would take out every honest commit naming that epoch.
pub(crate) fn naming(core: &Core, id: &CommitId, gone: &BTreeSet<CommitId>) -> Vec<CommitId> {
    let set = |n: &Name| core.ix.namers.get(n).into_iter().flatten().copied();
    let mut out: BTreeSet<CommitId> = set(&Name::Commit(*id)).collect();
    // a commit no longer held writes the marks noted when it went (`Sides::gone`)
    let held = core.ix.names.get(id).into_iter().flatten().filter_map(|n| if let Name::Writes(m) = n { Some(*m) } else { None });
    let marks: Vec<Mark> = match core.sides.gone_marks(id) {
        Some(ms) if !core.ix.names.contains_key(id) => ms.to_vec(),
        _ => held.collect(),
    };
    for m in marks {
        if set(&Name::Writes(m)).all(|w| w == *id || gone.contains(&w)) {
            out.extend(set(&Name::Names(m)));
        }
    }
    out.remove(id);
    out.into_iter().collect()
}
