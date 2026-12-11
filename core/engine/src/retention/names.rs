//! A forgotten commit's name (spec/history.md §12 Forgetting, Purge): a commit forgotten here whose
//! writes a held snapshot still carries keeps, per such aspect, its stamp and purge facts from its
//! header (`Name`), so a purge naming it by ID finds the copies (`Core::purge_item`) and a request
//! naming its stamp is judged by its own facts, as by its header (`purge::rejudge_carried`,
//! `check_request`). It goes once no held snapshot of the aspect carries a write stamped with it:
//! a verdict per aspect (`judge`, a table of stratum 5 over `Indexes::forgotten_names`) reading
//! its held snapshots' bodies, whether each named commit is held again and the time, acted on at
//! the transaction's end (`settle`). Only a
//! value-carrying write or a write in a keyed map record (it holds the key) not past its expiry
//! keeps one: a purge acts on values alone, so a removal's tombstone keeps none, nor an expired write gone. So names are bounded by the live values held snapshots carry; a dead write's goes with
//! the last snapshot holding it. Durable rows `records::FORGOTTEN_NAMES`; an ephemeral aspect's in memory, as its
//! data.
//!
//! Only the header binds an ID to a stamp: a node that never held it (a late joiner) has no name
//! and resolves no ID, though the request, naming the stamp, still reaches its copies there.
//! Rejected: snapshots carrying ID → stamp (the snapshot writer's word, so a writer could steer a
//! purge by ID onto another's write wherever the header is gone).

use super::purge::Target;
use crate::engine::records::{self, Rd, Wr};
use crate::engine::judge::Judge;
use crate::engine::{Core, Tx};
use crate::error::{Error, Result};
use osis_base::{Ak, CommitId, PurgeBy, Tid, Ts};
use osis_crdt::{Source, SourceKind};
use osis_store::Shred;
use std::collections::BTreeSet;

/// A forgotten commit's stamp and purge facts on one aspect, from its header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
    pub ts: Ts,
    /// Its own source (spec/crdt.md §2.1).
    pub src: Source,
    pub purge_author: Tid,
    pub by: PurgeBy,
    pub expires: Option<u64>,
}

impl Name {
    /// The delta it names on `(tid, ak)`, as a request judges it.
    pub(crate) fn target(&self, tid: Tid, ak: Ak) -> Target {
        Target { tid, ak, ts: self.ts, src: self.src.clone(), purge_author: self.purge_author, by: self.by, expires: self.expires, own_writes: true }
    }

    fn encode(&self) -> Vec<u8> {
        let w = Wr::new().u64(self.ts.to_u64()).u8(self.by as u8).raw(self.purge_author.as_bytes());
        let w = match self.expires {
            Some(e) => w.u8(1).u64(e),
            None => w.u8(0),
        };
        match self.src.kind() {
            SourceKind::Session(s) => w.u8(0).raw(&s.to_bytes()),
            SourceKind::Commit(c) => w.u8(1).raw(&c.0),
            // an own source is never derived
            SourceKind::Derived(_) => w.u8(2),
        }
        .take()
    }

    fn decode(b: &[u8]) -> Result<Name> {
        let bad = || Error::Corrupt("forgotten name");
        let mut r = Rd::new(b);
        let ts = Ts::from_u64(r.u64()?).ok_or_else(bad)?;
        let by = PurgeBy::from_id(r.u8()?.into()).ok_or_else(bad)?;
        let purge_author = r.tid()?;
        let expires = match r.u8()? {
            0 => None,
            1 => Some(r.u64()?),
            _ => return Err(bad()),
        };
        let src = match r.u8()? {
            0 => Source::session(osis_crdt::Session::from_bytes(&r.arr()?)),
            1 => Source::commit(CommitId(r.arr()?)),
            _ => return Err(bad()),
        };
        r.end()?;
        Ok(Name { ts, src, purge_author, by, expires })
    }
}

fn key(tid: &Tid, ak: &Ak, c: &CommitId) -> Vec<u8> {
    [records::aspect_key(records::FORGOTTEN_NAMES, tid, ak).as_slice(), &c.0].concat()
}

/// Commit `id`, being forgotten: a name on each aspect it has writes of its own on where a
/// snapshot is held (one may carry them; the names table keeps it only if one does, `judge`).
pub(crate) fn note(tx: &mut Tx<'_>, id: &CommitId) -> Result<()> {
    let Some((h, purge_author)) = tx.core.ix.commits.get(id).map(|m| (m.header.clone(), m.view.purge_author)) else { return Ok(()) };
    // past its expiry a write has no value for a purge to act on
    if !h.kind.has_own_writes() || h.expires.is_some_and(|t| t <= tx.now().0) {
        return Ok(());
    }
    let src = h.form.own_source(h.author, *id);
    for a in &h.aspects {
        let k = (a.tid, a.ak.clone());
        if tx.core.ix.snapshots.get(&k).is_none() {
            continue;
        }
        let n = Name { ts: h.ts, src: src.clone(), purge_author, by: a.purge_by, expires: h.expires };
        let row = n.encode();
        tx.in_class(a.ak.ephemeral(), |tx| Ok(tx.txn.put_local(&key(&a.tid, &a.ak, id), &row, Shred::No)?))?;
        tx.core.ix.forgotten_names.insert(k.clone(), *id, n);
    }
    Ok(())
}

/// The table's place in the fixed order (`memo::Verdicts`).
pub(crate) const STRATUM: u8 = 5;

/// The names table (`Tables::names`): per aspect, the names that go now.
pub(crate) type Table = osis_base::memo::Verdicts<(Tid, Ak), BTreeSet<CommitId>>;

/// A new table, its subjects the aspects of `Indexes::forgotten_names`.
pub(crate) fn table(names: &crate::engine::maps::JNested<(Tid, Ak), CommitId, Name>) -> Table {
    osis_base::memo::Verdicts::new("names", STRATUM, names.feed(), names.removals())
}

/// The names on `k` that go now: those whose commit is held again (its header decides), or
/// stamped like no value-carrying write the held snapshots of `k` carry (an expired write's value
/// is stripped from them, `retention::leftover`). A store failure reading a snapshot drops
/// nothing.
fn judge(j: &mut Judge<'_, '_>, k: &(Tid, Ak)) -> BTreeSet<CommitId> {
    // scale checks: judged only as what it reads moves
    osis_base::costs::count("names: judged", 1);
    let st = j.st();
    let names: Vec<(CommitId, Name)> = st.ix.forgotten_names.get(k).map(|m| m.iter().map(|(c, n)| (*c, n.clone())).collect()).unwrap_or_default();
    let Ok(carried) = carried(j, k) else { return BTreeSet::new() };
    names.into_iter().filter(|(c, n)| st.ix.commits.contains_key(c) || !carried.contains(&(n.ts, n.src.clone()))).map(|(c, _)| c).collect()
}

/// The stamps `(ts, origin source)` of every value-carrying write (spec/crdt.md §4.7) the held
/// snapshots of `k` carry, valid or not, and of every write in a keyed map record (it holds the
/// key): one body read each. A purge acts only on values, so elsewhere a reset, flag, position
/// write or value removal (a set element's tombstone among them) needs no name.
fn carried(j: &mut Judge<'_, '_>, k: &(Tid, Ak)) -> Result<BTreeSet<(Ts, Source)>> {
    let st = j.st();
    let snaps: Vec<(CommitId, usize)> = st.held_snapshots(k).filter_map(|x| st.ix.commits.get(&x.1).and_then(|m| m.aspect(&k.0, &k.1).filter(|ai| m.holds(*ai))).map(|ai| (x.1, ai))).collect();
    let mut out = BTreeSet::new();
    for (s, sai) in snaps {
        crate::apply::each_held_piece(j, &s, sai, &mut |_, f| {
            let mut valued = BTreeSet::new();
            f.each_valued(&mut |d| _ = valued.insert(d.clone()));
            out.extend(f.writes().into_iter().filter(|(d, _)| valued.contains(d)).filter_map(|(d, ts)| Some((ts?, osis_crdt::fact_source(&d.src)))));
            Ok(())
        })?;
    }
    Ok(out)
}

/// Drops the names whose verdict says they go (`judge`).
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<()> {
    let Some(mut t) = tx.core.tables.names.take() else { return Ok(()) };
    if !t.may_be_due() {
        tx.core.tables.names = Some(t);
        return Ok(());
    }
    let due = t.due(tx, |tx, k| tx.core.ix.forgotten_names.get(k).is_some(), |tx, k| judge(&mut Judge::of(tx), k), |_, _, go| go.is_empty());
    let out: Vec<((Tid, Ak), BTreeSet<CommitId>)> = due.into_iter().filter_map(|k| t.verdict(&k).map(|v| (k, v))).collect();
    tx.core.tables.names = Some(t);
    for ((tid, ak), go) in out {
        for c in go {
            if tx.core.ix.forgotten_names.get(&(tid, ak.clone())).is_some_and(|m| m.contains_key(&c)) {
                drop_name(tx, &tid, &ak, &c)?;
            }
        }
    }
    Ok(())
}

fn drop_name(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, c: &CommitId) -> Result<()> {
    tx.core.ix.forgotten_names.remove(&(*tid, ak.clone()), c);
    tx.in_class(ak.ephemeral(), |tx| Ok(tx.txn.remove_local(&key(tid, ak, c), Shred::Yes).map(|_| ())?))
}

/// Every name on `(tid, ak)` goes, as on a node that never held a part of it.
pub(crate) fn forget_aspect(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak) -> Result<()> {
    let cs: Vec<CommitId> = tx.core.ix.forgotten_names.get(&(*tid, ak.clone())).map(|m| m.keys().copied().collect()).unwrap_or_default();
    for c in cs {
        drop_name(tx, tid, ak, &c)?;
    }
    Ok(())
}

/// The names kept at the last stop.
pub(crate) fn load(tx: &mut Tx<'_>) -> Result<()> {
    let rows = tx.scan_rows(records::FORGOTTEN_NAMES, |k, v| {
        let mut r = Rd::new(k);
        let (tid, ak, c) = (r.tid()?, r.ak()?, CommitId(r.arr()?));
        r.end()?;
        Ok(((tid, ak), c, Name::decode(&v)?))
    })?;
    for (k, c, n) in rows {
        tx.core.ix.forgotten_names.insert(k, c, n);
    }
    Ok(())
}

impl Core {
    /// The name of forgotten commit `c` on `(tid, ak)`, if kept.
    pub(crate) fn forgotten_name(&self, c: &CommitId, tid: &Tid, ak: &Ak) -> Option<&Name> {
        self.ix.forgotten_names.get(&(*tid, ak.clone()))?.get(c)
    }

    /// The names on `(tid, ak)` stamped `ts` with own source `src`, as the deltas they name.
    pub(crate) fn forgotten_by_stamp(&self, tid: &Tid, ak: &Ak, ts: Ts, src: &Source) -> Vec<Target> {
        self.ix.forgotten_names.get(&(*tid, ak.clone())).into_iter().flatten().filter(|(_, n)| n.ts == ts && n.src == *src).map(|(_, n)| n.target(*tid, ak.clone())).collect()
    }

    /// Every name on `(tid, ak)`, as the deltas they name.
    pub(crate) fn forgotten_on(&self, tid: &Tid, ak: &Ak) -> Vec<Target> {
        self.ix.forgotten_names.get(&(*tid, ak.clone())).into_iter().flatten().map(|(_, n)| n.target(*tid, ak.clone())).collect()
    }
}
