//! What carries a pending commit (spec/commits.md §4 Pending storage): per commit, the set of
//! its carriers, persisted with it: an entry of it in the sync store, or the newest stranded
//! report on a unit whose holder keys carry it. Each is a fact kept as long as it is true,
//! whether the commit pends or applied: an entry from when a path takes the commit from it
//! (`Engine::ingest` and its siblings) until sync lets it go (`Engine::release_entry`, once no
//! entry in its store names a blob of the commit); a report until a newer one on its unit is
//! taken (`report_taken`) or its holder or thing goes (`reports_gone`, beside the re-seal asks).
//! A commit this node wrote is carried by that (`Own`, from its write while the commit is held or
//! pends). A memory commit is carried by the memory lane, which keeps it while the node runs: no
//! row.
//!
//! Invariant: at the end of every durable storage transaction a commit pends only while carried.
//! A verdict per commit (`judge`, a table of stratum 5 over the pending set and the commits with
//! carrier rows), acted on by `settle`: a durable pending copy nothing carries goes, as never
//! received, so a copy taken from no carrier goes in the transaction that took it and one goes in
//! the transaction its last carrier leaves in, a part waiting again (excluded, or for an epoch an
//! arrival made it need) staying while its entry does; the rows of a commit neither held nor
//! pending go with it.
//!
//! Who supplies a carrier: an entry, any peer (unbounded per peer: issues/resource-limits.md);
//! a report, anyone, but it carries only what `take_holder_keys` takes along a current holder's
//! chain, one report per unit. Each carried commit is bytes of its carrier, so what is kept for
//! carriers is bounded by the entries and reports held.

use crate::engine::Tx;
use crate::error::{Error, Result};
use osis_base::{CommitId, Tid};
use osis_store::Shred;

/// `pc/` + commit ID + carrier (`Carrier::encode`): a carrier of a pending commit.
const CARRIERS: &[u8] = b"pc/";

/// One carrier of a pending commit (spec/commits.md §4 Pending storage).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Carrier {
    /// An entry in the sync store whose blob opened as the commit: the store says when the last
    /// goes (`Engine::release_entry`).
    Entry,
    /// The newest stranded report taken on a unit of `thing` (a Stranded message), naming
    /// `holder`, a holder of `thing`: ordered by thing first, so a thing's reports are one range.
    Report { thing: Tid, holder: Tid },
    /// This node wrote it (`apply::apply_local`): its own write, kept while the commit is.
    Own,
}

impl Carrier {
    fn encode(&self) -> Vec<u8> {
        match self {
            Carrier::Entry => vec![0],
            Carrier::Report { thing, holder } => [&[1u8][..], thing.as_bytes(), holder.as_bytes()].concat(),
            Carrier::Own => vec![2],
        }
    }
    fn decode(v: &[u8]) -> Option<Carrier> {
        match v.split_first()? {
            (0, []) => Some(Carrier::Entry),
            (2, []) => Some(Carrier::Own),
            (1, r) if r.len() == 30 => Some(Carrier::Report { thing: Tid::from_bytes(r.get(..15)?.try_into().ok()?), holder: Tid::from_bytes(r.get(15..)?.try_into().ok()?) }),
            _ => None,
        }
    }
    /// Whether it is followed by what it is (`Indexes::carrying`): a report.
    fn followed(&self) -> bool {
        matches!(self, Carrier::Report { .. })
    }
}

fn key(c: &CommitId, k: &Carrier) -> Vec<u8> {
    [CARRIERS, &c.0, &k.encode()].concat()
}

/// Loads the carriers (an open or reload).
pub(crate) fn load(tx: &mut Tx<'_>) -> Result<()> {
    let bad = || Error::Corrupt("pending carrier");
    let rows = tx.scan_rows(CARRIERS, |k, _| {
        let c = CommitId(k.get(..32).ok_or_else(bad)?.try_into().map_err(|_| bad())?);
        Ok((c, Carrier::decode(k.get(32..).ok_or_else(bad)?).ok_or_else(bad)?))
    })?;
    for (c, k) in rows {
        insert(tx, c, k);
    }
    Ok(())
}

fn insert(tx: &mut Tx<'_>, c: CommitId, k: Carrier) {
    tx.core.ix.carriers.insert(c, k);
    if k.followed() {
        tx.core.ix.carrying.insert(k, c);
    }
}

/// Commit `c` was taken from `from` (`None`: from nothing): a carrier of it until that goes.
pub(crate) fn taken(tx: &mut Tx<'_>, c: &CommitId, from: Option<Carrier>) -> Result<()> {
    let Some(k) = from else { return Ok(()) };
    if tx.core.ix.carriers.contains(c, &k) {
        return Ok(());
    }
    insert(tx, *c, k);
    tx.txn.put_local(&key(c, &k), &[], Shred::No)?;
    Ok(())
}

/// Carrier `k` of `c` goes.
fn remove(tx: &mut Tx<'_>, c: &CommitId, k: &Carrier) -> Result<()> {
    if !tx.core.ix.carriers.remove(c, k) {
        return Ok(());
    }
    if k.followed() {
        tx.core.ix.carrying.remove(k, c);
    }
    tx.txn.remove_local(&key(c, k), Shred::No)?;
    Ok(())
}

/// `thing`'s reports and what each carries, in order.
fn reports_of(tx: &Tx<'_>, thing: &Tid) -> Vec<(Carrier, CommitId)> {
    let lo = Carrier::Report { thing: *thing, holder: Tid::from_bytes([0; 15]) };
    let hi = Carrier::Report { thing: *thing, holder: Tid::from_bytes([0xff; 15]) };
    tx.core.ix.carrying.range(lo..=hi).flat_map(|(k, cs)| cs.iter().map(|c| (*k, *c))).collect()
}

/// Report `k` was taken, carrying `ids`: it replaces every earlier report on its thing's units
/// (spec/commits.md §4 Pending storage: the newest per unit), and what `k` itself carried before
/// that it does not carry now.
pub(crate) fn report_taken(tx: &mut Tx<'_>, k: &Carrier, ids: &std::collections::BTreeSet<CommitId>) -> Result<()> {
    let Carrier::Report { thing, .. } = k else { return Ok(()) };
    for (x, c) in reports_of(tx, thing) {
        if x != *k || !ids.contains(&c) {
            remove(tx, &c, &x)?;
        }
    }
    Ok(())
}

/// `thing`'s reports naming a holder `keep` refuses go (beside its re-seal asks,
/// `sync::stranded::drop_asks`: a holder no longer current, every one once this node loses the
/// thing).
pub(crate) fn reports_gone(tx: &mut Tx<'_>, thing: &Tid, keep: &impl Fn(&Tid) -> bool) -> Result<()> {
    for (x, c) in reports_of(tx, thing) {
        if let Carrier::Report { holder, .. } = x
            && !keep(&holder)
        {
            remove(tx, &c, &x)?;
        }
    }
    Ok(())
}

/// Carrier `Entry` of `c` goes (no entry in the store names a blob of it any more), whether it
/// pends or applied.
pub(crate) fn entry_gone(tx: &mut Tx<'_>, c: &CommitId) -> Result<()> {
    remove(tx, c, &Carrier::Entry)
}

/// The table's place in the fixed order (`memo::Verdicts`).
pub(crate) const STRATUM: u8 = 5;

/// What a commit's carriers call for (the carriers verdict).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Carried {
    /// Pending and carried, or not pending.
    Stands,
    /// A durable pending copy nothing carries: forgotten, as never received (`forget`).
    Forget,
    /// Parts waiting on a thing outside the node closure that no unit the node syncs carries
    /// (`uncarried_on`), the grace over: they count as never received (`unreceive_on`).
    Outside,
    /// Neither held nor pending: its carrier rows go.
    Strip,
}

/// The carriers table (`Tables::carriers`).
pub(crate) type Table = osis_base::memo::Verdicts<CommitId, Carried>;

/// A new table, its subjects the pending set's keys and the commits with carrier rows.
pub(crate) fn table(pending: &crate::engine::maps::JMap<CommitId, super::Reason>, carriers: &crate::engine::maps::JSetMap<CommitId, Carrier>) -> Table {
    osis_base::memo::Verdicts::new("carriers", STRATUM, pending.feed(), pending.removals()).also(carriers.feed(), carriers.removals())
}

/// The carriers verdict of `c` (the module doc).
fn judge(j: &mut crate::engine::judge::Judge<'_, '_>, c: &CommitId) -> Carried {
    // scale checks: judged only as what it reads moves
    osis_base::costs::count("carriers: judged", 1);
    let st = j.st();
    match (st.ix.pending.contains_key(c), st.ix.carriers.contains_key(c)) {
        (true, false) if !in_memory_lane(j, c) => Carried::Forget,
        (false, true) if !st.ix.commits.contains_key(c) => Carried::Strip,
        (true, _) if outside(st, c).next().is_some() && pend_over(st, c) => Carried::Outside,
        _ => Carried::Stands,
    }
}

/// The things pending `c` has parts waiting on to enter the node closure that nothing carries
/// (`uncarried_on`).
fn outside<'a>(st: &'a crate::engine::State, c: &CommitId) -> impl Iterator<Item = Tid> + 'a {
    let found = st.ix.pend_found.get(c).cloned();
    found.into_iter().flat_map(|f| f.awaits.clone()).filter_map(|w| match w {
        super::Await::Enters(t) if uncarried_on(st, &t) => Some(t),
        _ => None,
    })
}

/// Whether no carrier carries a part waiting on `t` to enter the node closure (spec/commits.md
/// §4 Outside the node closure): the node closure does not hold `t` (one kept as in a blind
/// store, a fork pending among them, keeps its units synced) nor holds it whole, and the node
/// holds a commit minting it, so it judges `t` in the scope of no unit it syncs (a unit holds
/// only things of the node closure). Until it holds one, such a part is carried as its commit
/// is.
fn uncarried_on(st: &crate::engine::State, t: &Tid) -> bool {
    !st.ix.closure.holds(t) && !crate::retention::needed::whole(st, t) && crate::retention::needed::minted_here(st, t)
}

/// Whether every pass in flight as commit `c` came to pend has ended (spec/history.md §12
/// Judged at the end of the pass): the one grace for what of it nothing carries, its unjudged
/// entries (`Engine::pend_passes_ended`) and its parts outside the node closure. A stamped read
/// of the passes in flight.
pub(crate) fn pend_over(st: &crate::engine::State, c: &CommitId) -> bool {
    let since = st.ix.pend_since.get(c).copied().unwrap_or(crate::retention::needed::Since::At(0));
    st.flights.over(&since)
}

/// Whether pending `c` is a memory commit, carried by the memory lane (the module doc): read from
/// its record where held, else from its stored copy's header.
pub(crate) fn in_memory_lane(j: &mut crate::engine::judge::Judge<'_, '_>, c: &CommitId) -> bool {
    match j.st().ix.commits.get(c) {
        Some(m) => m.view.memory,
        None => j.stored(c).is_some_and(|(_, b)| b.header.ephemeral.is_some()),
    }
}

/// Brings every commit whose carriers verdict calls for it into line (`judge`), to a fixpoint:
/// forgetting stops it pending.
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<()> {
    let mut guard = osis_base::loop_guard::LoopGuard::new("apply::carriers::settle");
    loop {
        let Some(mut t) = tx.core.tables.carriers.take() else { return Ok(()) };
        if !t.may_be_due() {
            tx.core.tables.carriers = Some(t);
            return Ok(());
        }
        let due = t.due(tx, |tx, c| tx.core.ix.pending.contains_key(c) || tx.core.ix.carriers.contains_key(c), |tx, c| judge(&mut crate::engine::judge::Judge::of(tx), c), |_, _, v| *v == Carried::Stands);
        let out: Vec<(CommitId, Carried)> = due.into_iter().filter_map(|c| t.verdict(&c).map(|v| (c, v))).collect();
        tx.core.tables.carriers = Some(t);
        if out.is_empty() {
            return Ok(());
        }
        let n = out.len() as u64;
        guard.round(n, || (n + 2, format!("{n} commits")));
        for (c, v) in out {
            match v {
                Carried::Forget => {
                    forget(tx, &c)?;
                }
                Carried::Outside => {
                    let on: std::collections::BTreeSet<Tid> = outside(tx.core, &c).collect();
                    super::unreceive_on(tx, &c, |t| on.contains(t))?;
                }
                Carried::Strip => {
                    let ks: Vec<Carrier> = tx.core.ix.carriers.get(&c).into_iter().flatten().copied().collect();
                    for k in ks {
                        remove(tx, &c, &k)?;
                    }
                }
                Carried::Stands => {}
            }
        }
    }
}

/// Drops the stored pending copy of durable commit `id` (a pending or parked commit, or an
/// applied one's parts that wait alone): its last carrier left, or it came from none. Its parts
/// count as never received; the next carrier bringing it brings it back. A memory commit's copy
/// is the memory lane's, and stays. Whether there was one.
pub(crate) fn forget(tx: &mut Tx<'_>, id: &CommitId) -> Result<bool> {
    let Some(osis_store::Pending { bytes, .. }) = tx.txn.get_pending(id)? else { return Ok(false) };
    let blob = osis_commit::CommitBlob::decode_stored(&bytes).ok();
    let things: Vec<Tid> = blob.filter(|b| b.header.kind.is_role()).map(|b| b.header.aspects.iter().map(|a| a.tid).collect()).unwrap_or_default();
    super::drop_pending(tx, id)?;
    super::keys::forget_unchecked(tx, id)?;
    // secrets read from its boxes go unless something else reads them
    crate::rotation::touch_held(tx, things);
    Ok(true)
}
