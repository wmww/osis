//! Purge on replace (spec/history.md §4): no bound of its own, only the principle's one drop. A
//! held body out of history (a purge-on-replace body once replaced) that a held valid snapshot
//! covers goes as covered at every node, the snapshot's writer holding the purge right over it or
//! not; a writer holding a replaced purge-on-replace body that no snapshot holding the right
//! covers writes one, unless its own would hold no right either and another held cover already
//! drops it, so the body goes there at once and everywhere else when that snapshot arrives: the
//! right holders' covers keep the promise. A node without write writes none and drops only under
//! a writer's snapshot.
//!
//! One verdict per aspect (`judge`, a table of stratum 5 over the aspects with commits purged
//! on replace, `Indexes::on_replace`): what the node owes its purge-on-replace bodies now, from what is held
//! (bodies, snapshots, roles, settings, the minting a snapshot waits for, the time
//! through the memo clock), so whatever arrives last of body, replacement, role, minting and keys
//! triggers the cover, and a body kept to its purge floor goes when the clock passes it. "May
//! write" is the snapshot's own rule judged now (`snapshot::may_snapshot_now`); a writer that may
//! only later waits (`Indexes::cover_waiting`, the may-write table below). Acted on at the end of
//! each transaction (`settle_none`); a cover that fails leaves the body and never fails the
//! transaction.

use crate::engine::judge::Judge;
use crate::engine::maps::JSet;
use crate::engine::reads::Reads;
use crate::engine::write::MayWrite;
use crate::engine::{Core, DropFor, State, Step, Tx};
use crate::error::Result;
use osis_base::{Ak, CommitId, Tid, Ts};
use std::collections::{BTreeMap, BTreeSet};

/// A part: its commit and index.
type Part = (CommitId, usize);

/// The held valid snapshot of `(tid, ak)` that covers held body `c`, holding the right over it
/// when `right`, latest first (spec/history.md §5 Covered; of two covered-equal snapshots only the
/// lower ID covers, spec/sync-compaction.md §1), never another node's own cover at a removal
/// (`others_own_cover`: only its writer drops under it).
fn coverer<R: Reads>(r: &mut R, c: &CommitId, tid: &Tid, ak: &Ak, right: bool) -> Result<Option<CommitId>> {
    let mut snaps: Vec<(Ts, CommitId)> = r.st().held_snapshots(&(*tid, ak.clone())).map(|x| (x.0, x.1)).filter(|x| x.1 != *c).collect();
    snaps.sort();
    for (_, s) in snaps.into_iter().rev() {
        if super::others_own_cover(r.st(), &s) {
            continue;
        }
        if (!right || super::purge::snapshot_right(r.st(), &s, c, tid, ak)) && super::snapshot::drops_under(r, &s, c, tid, ak)? {
            return Ok(Some(s));
        }
    }
    Ok(None)
}

/// Whether held valid body `c` (part `ai`) is replaced (spec/history.md §1 Bodies and deaths): a
/// write of it is dead, superseded by a write lasting at least as long (`bounds::dead`: the held
/// writes at its positions, O(part)). Joined into the state it changes nothing whenever it is held
/// valid: the state is the join of every held valid body, as held (its gone writes stripped,
/// spec/crdt.md §4.6, §4.7), so the join is idempotent and needs no read of the state. Checked
/// against the whole judging state rebuilt from the held bodies, and against the writer's
/// reading, before each drop it decides (`check_replaced`).
fn replaced<R: Reads + ?Sized>(r: &mut R, c: &CommitId, ai: usize) -> Result<bool> {
    Ok(r.st().ix.commits.get(c).is_some_and(|m| m.valid_at(ai)) && super::bounds::dead(r, c, ai)?)
}

/// Debug builds: `replaced` as the verdict read it (`judged`) agrees with the writer's reading
/// and with the spec's wording (`replaced_judged`).
#[cfg(debug_assertions)]
fn check_replaced(tx: &mut Tx<'_>, c: &CommitId, ai: usize, tid: &Tid, ak: &Ak, judged: bool) -> Result<()> {
    let writer = super::bounds::unseen(tx, |tx| replaced(tx, c, ai))?;
    assert_eq!(judged, writer, "replaced from the rows vs as the writer reads it");
    let whole = super::bounds::unseen(tx, |tx| replaced_judged(tx, c, ai, tid, ak))?;
    assert_eq!(judged, whole, "replaced by the held writes vs the whole judging state");
    Ok(())
}

/// `replaced` by the spec's wording: judged against the state without the writes ending sooner
/// than the body (`snapshot::outlived`, O(state)): a write winning in it wins no longer in the
/// join, or it holds a write the state does not hold by dot, and the join changes nothing.
#[cfg(debug_assertions)]
fn replaced_judged(tx: &mut Tx<'_>, c: &CommitId, ai: usize, tid: &Tid, ak: &Ak) -> Result<bool> {
    let Some(m) = tx.core.ix.commits.get(c) else { return Ok(false) };
    if !m.valid_at(ai) {
        return Ok(false);
    }
    let by = super::snapshot::outlived(tx, tid, ak, m.header.ends(ai))?;
    let mut out = false;
    crate::apply::each_held_piece(tx, c, ai, &mut |tx, f| {
        if out {
            return Ok(());
        }
        let Some(mut st) = super::snapshot::judged_state(tx, tid, ak, &f, by.as_ref(), false)? else { return Ok(()) };
        let mine: BTreeSet<osis_crdt::Dot> = f.writes().into_iter().map(|(d, _)| d).collect();
        let there: BTreeSet<osis_crdt::Dot> = st.writes().into_iter().map(|(d, _)| d).collect();
        let before = crate::engine::state::encode(&st)?;
        let own = f.winners();
        st.join(f);
        let died = !own.minus(&st.winners()).is_empty();
        out = (died || !mine.is_subset(&there)) && crate::engine::state::encode(&st)? == before;
        Ok(())
    })?;
    Ok(out)
}

/// Whether held body `c` (part `ai`) is replaced and under purge on replace
/// (`bounds::purged_on_replace`).
fn under_purge<R: Reads + ?Sized>(r: &mut R, c: &CommitId, ai: usize) -> Result<bool> {
    if !replaced(r, c, ai)? {
        return Ok(false);
    }
    let Some(h) = r.st().ix.commits.get(c).map(|m| m.header.clone()) else { return Ok(false) };
    super::bounds::purged_on_replace(r, &h, c, ai)
}

/// What this node owes the purge-on-replace bodies of one aspect now (`judge`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Owed {
    /// Its parts dropped as covered that strip now and are not marked so
    /// (`per_unit::bodies::strip_due`): their blobs drop them, and what this node keeps of them for
    /// those goes, in the transaction that makes it so.
    strips: Vec<Part>,
    /// A body it owes a cover for waits for what its snapshot waits for (`MayWrite::Later`): the
    /// aspect is in `Indexes::cover_waiting` until that turns.
    waits: bool,
    /// The cover it writes next, by its end: a cover lasts as long as what it covers
    /// (spec/history.md §5 Covered), so it is one per end among the owed bodies, from the state a
    /// write ending then dies in (`snapshot::write_cover`), the latest first, one at a time: a
    /// later one covers an earlier body no write ending between keeps alive.
    cover: Option<Option<u64>>,
    /// The bodies `cover` is for, any end: one that is still among them after covers nothing new.
    asks: BTreeSet<Part>,
    /// Its held bodies that go as covered now.
    drops: Vec<Part>,
}

/// The table's place in the fixed order (`memo::Verdicts`).
const NONE_STRATUM: u8 = STRATUM;

/// The purge-on-replace table (`Tables::none`): what each aspect owes.
pub(crate) type NoneTable = osis_base::memo::Verdicts<(Tid, Ak), Owed>;

/// A new table, its subjects the aspects of `Indexes::on_replace`.
pub(crate) fn none_table(on_replace: &crate::engine::maps::JSetMap<(Tid, Ak), (Ts, CommitId)>) -> NoneTable {
    osis_base::memo::Verdicts::new("purge on replace", NONE_STRATUM, on_replace.feed(), on_replace.removals())
}

/// The purge-on-replace verdict of aspect `k` (`Owed`), `skip` the writer-rule test switch
/// (`Faults::skip_writer_rules`). A read failing owes nothing: judged again when what it read moves.
fn judge(j: &mut Judge<'_, '_>, k: &(Tid, Ak), skip: bool) -> Owed {
    owed(j, k, skip).unwrap_or_default()
}

/// `judge`'s verdict:
/// - Strips: its parts dropped as covered that strip now (`strip_due`).
/// - Covers: of its held bodies no snapshot holding the right covers, those replaced under purge
///   on replace (`under_purge`), where this node may write a snapshot now (every writer holds the
///   right over a `writer` body, spec/history.md §2) and its own would hold the right over the
///   body or no other held cover drops it (one holding no right over a body another held cover
///   already drops adds nothing); a cover ending by now covers nothing (spec/history.md §9).
/// - Drops: each held body a held cover drops (`coverer`), out of history and past its keep
///   bounds (`bounds::cover_due`: a commit carrying a purge request keeps its blobs to the floor,
///   spec/history.md §4). A live delta is no purge-on-replace body: it drops as any covered body
///   does, by node-sync (its author's own covers only there, spec/sync-compaction.md §1 own
///   bodies); a memory body only under purge on replace: any other (a snapshot carrying live
///   writes, one replaced under another setting) is node-sync's too, where its author keeps its
///   own (notes/ephemeral.md Own bodies under own covers).
///
/// Either class: an ephemeral aspect's cover is a memory snapshot, and its replaced bodies drop
/// under any writer's cover, their author's own included (no promise keeps them).
fn owed(j: &mut Judge<'_, '_>, k: &(Tid, Ak), skip: bool) -> Result<Owed> {
    let (tid, ak) = (&k.0, &k.1);
    // scale checks: judged only as what it reads moves
    osis_base::costs::count("purge on replace: judged", 1);
    let memory = ak.ephemeral();
    let st: &State = j.st();
    let mut out = Owed::default();
    let mut held = Vec::new();
    for (_, c) in st.ix.by_aspect.get(k).into_iter().flatten() {
        let Some(m) = st.ix.commits.get(c) else { continue };
        let on = (0..m.view.aspects.len()).filter(|ai| m.view.aspects.get(*ai).is_some_and(|a| a.tid == *tid && a.ak == *ak));
        out.strips.extend(on.filter(|ai| crate::per_unit::bodies::strip_due(st, c, m, *ai)).map(|ai| (*c, ai)));
        if let Some(ai) = super::held_part(st, c, tid, ak).filter(|ai| !m.own_gone(*ai)) {
            held.push((*c, ai));
        }
    }
    let mut uncovered = Vec::new();
    for (c, ai) in &held {
        if coverer(j, c, tid, ak, true)?.is_none() {
            uncovered.push((*c, *ai));
        }
    }
    let may = if uncovered.is_empty() { MayWrite::No } else { super::snapshot::may_snapshot_now(j, tid, ak, memory, skip)? };
    out.waits = may == MayWrite::Later;
    if may == MayWrite::Yes {
        let me = j.st().tid();
        for (c, ai) in &uncovered {
            if !under_purge(j, c, *ai)? {
                continue;
            }
            if !super::purge::would_hold_right(j.st(), &me, c, tid, ak) && coverer(j, c, tid, ak, false)?.is_some() {
                continue;
            }
            let ends = j.st().ix.commits.get(c).and_then(|m| m.header.ends(*ai));
            if ends.is_some_and(|t| j.reached(t)) {
                continue;
            }
            out.asks.insert((*c, *ai));
            if out.cover.is_none_or(|x| x.unwrap_or(u64::MAX) < ends.unwrap_or(u64::MAX)) {
                out.cover = Some(ends);
            }
        }
    }
    for (c, ai) in held {
        if coverer(j, &c, tid, ak, false)?.is_none() {
            continue;
        }
        let gone = match memory {
            true => under_purge(j, &c, ai)?,
            false => j.st().ix.commits.get(&c).is_some_and(|m| m.view.kind.is_compaction()) || replaced(j, &c, ai)?,
        };
        if !gone {
            continue;
        }
        let floor = super::bounds::part_keep(j, &c, tid, ak)?;
        if j.st().ix.commits.get(&c).is_some_and(|m| super::bounds::cover_due(j.st(), &c, m, ai, floor)) {
            out.drops.push((c, ai));
        }
    }
    Ok(out)
}

/// Whether the held state agrees with verdict `v` of aspect `k`: nothing to strip, cover or drop,
/// and waiting where it waits.
fn agrees(core: &Core, k: &(Tid, Ak), v: &Owed) -> bool {
    v.strips.is_empty() && (v.cover.is_none() || is_aside(core, k)) && v.drops.is_empty() && (!v.waits || core.ix.cover_waiting.contains(k))
}

/// What aspect `k`'s cover is judged on: its held bodies, and which are valid.
fn ground(st: &State, k: &(Tid, Ak)) -> [u8; 32] {
    let mut out = Vec::new();
    for (_, c) in st.ix.by_aspect.get(k).into_iter().flatten() {
        let ai = super::held_part(st, c, &k.0, &k.1);
        out.extend(c.0);
        out.push(u8::from(ai.is_some()) | u8::from(ai.is_some_and(|ai| st.ix.commits.get(c).is_some_and(|m| m.valid_at(ai)))) << 1);
    }
    osis_base::hash::hash(&out)
}

/// Whether `k`'s cover was tried on what it stands on now, and covered nothing.
fn is_aside(core: &Core, k: &(Tid, Ak)) -> bool {
    core.covers_aside.get(k).is_some_and(|on| *on == ground(&core.st, k))
}

/// The aspects whose held state differs from their verdict (`memo::Verdicts::due`), with it. A
/// memory transaction acts on ephemeral aspects only (it writes no durable commit): the rest are
/// given again at the next.
fn due(tx: &mut Tx<'_>) -> Vec<((Tid, Ak), Owed)> {
    let Some(mut t) = tx.core.tables.none.take() else { return Vec::new() };
    let skip = tx.core.faults.skip_writer_rules;
    let keys = t.due(tx, |tx, k| tx.core.ix.on_replace.contains_key(k), |tx, k| judge(&mut Judge::of(tx), k, skip), |tx, k, v| agrees(tx.core, k, v));
    let memory_only = tx.txn.is_memory();
    let out = keys.into_iter().filter(|k| !memory_only || k.1.ephemeral()).filter_map(|k| t.verdict(&k).map(|v| (k, v))).collect();
    tx.core.tables.none = Some(t);
    out
}

/// Brings every aspect whose purge-on-replace verdict moved into line (`due`, `act`), the held
/// writes settled before each round (the verdict reads them from the rows), until none differs.
/// A verdict acted on that is given again unchanged in the same transaction (a cover that failed)
/// waits for the next.
pub(crate) fn settle_none(tx: &mut Tx<'_>) -> Result<()> {
    let mut acted: BTreeMap<(Tid, Ak), Owed> = BTreeMap::new();
    let mut guard = osis_base::loop_guard::LoopGuard::new("retention::replace::settle_none (covers and drops moving the verdicts)");
    loop {
        super::bounds::settle_changed(tx)?;
        let due: Vec<((Tid, Ak), Owed)> = due(tx).into_iter().filter(|(k, v)| acted.get(k) != Some(v)).collect();
        if due.is_empty() {
            return Ok(());
        }
        guard.round(due.len() as u64, || {
            let n = acted.len() as u64;
            (2 * n + 4, format!("{n} aspects acted on"))
        })?;
        for (k, v) in due {
            // partway through an input a cover waits for its end, its verdict left disagreeing
            // (`engine::own`)
            let cover = tx.core.writes_own(v.cover.is_some()) && !is_aside(tx.core, &k);
            act(tx, &k, &v, cover)?;
            acted.insert(k, v);
        }
    }
}

/// The act on aspect `k` for verdict `v`: its strips marked, its wait entered, its cover written
/// where `cover` (one that fails is reported, never failing the transaction: the write's own check
/// at its stamp has the last word), its covered bodies dropped, a memory commit so spent forgotten
/// (`memory::forget_if_spent`). Each checks what it changes first: an act of another aspect in
/// the same round may have moved it.
fn act(tx: &mut Tx<'_>, k: &(Tid, Ak), v: &Owed, cover: bool) -> Result<()> {
    let (tid, ak) = (&k.0, &k.1);
    let memory = ak.ephemeral();
    mark_strips(tx, &v.strips)?;
    if v.waits {
        await_cover(tx.core, tid, ak);
    }
    if let Some(ends) = v.cover.filter(|_| cover) {
        let on = ground(tx.core, k);
        let wrote = tx.step(Step::Cover, |tx| {
            if tx.in_class(memory, |tx| super::snapshot::write_cover(tx, tid, ak, memory, ends))?.is_none() {
                return Ok(true);
            }
            let skip = tx.core.faults.skip_writer_rules;
            // Invariant: a cover is kept only where it covers one of those that ask for it. A snapshot with a
            // false copy of a write is covered by no honest one, and would have this node write covers without end
            match v.asks.is_subset(&judge(&mut Judge::of(tx), k, skip).asks) {
                true => Err(crate::Error::Misuse("a cover that covers nothing")),
                false => Ok(false),
            }
        });
        match wrote {
            Ok(_) => drop(tx.core.covers_aside.remove(k)),
            Err(e) => {
                // told once, and tried again as what it stands on moves
                if tx.core.covers_aside.insert(k.clone(), on).is_none() {
                    tx.core.events.notify(crate::Note::uncommitted(vec![*tid], format!("purge-on-replace cover: {e}")), tx.core.mono);
                }
            }
        }
    }
    for (c, ai) in &v.drops {
        if super::held_part(tx.core, c, tid, ak) != Some(*ai) {
            continue;
        }
        #[cfg(debug_assertions)]
        if !memory && !tx.core.ix.commits.get(c).is_some_and(|m| m.view.kind.is_compaction()) {
            check_replaced(tx, c, *ai, tid, ak, true)?;
        }
        tx.in_class(memory, |tx| {
            super::drop_part_for(tx, c, *ai, DropFor::Cover)?;
            super::memory::forget_if_spent(tx, c)
        })?;
    }
    Ok(())
}

/// Each of `parts` dropped as covered that still strips now is marked so in its record
/// (`per_unit::bodies::strip_due`, `Dropped::strips`).
fn mark_strips(tx: &mut Tx<'_>, parts: &[Part]) -> Result<()> {
    let mut by: BTreeMap<CommitId, Vec<usize>> = BTreeMap::new();
    for (c, ai) in parts {
        by.entry(*c).or_default().push(*ai);
    }
    for (c, ais) in by {
        let Some(m) = tx.core.ix.commits.get(&c) else { continue };
        let due: Vec<usize> = ais.into_iter().filter(|ai| crate::per_unit::bodies::strip_due(tx.core, &c, m, *ai)).collect();
        if due.is_empty() {
            continue;
        }
        let mut m = m.clone();
        for ai in due {
            if let Some(d) = m.dropped_mut(ai) {
                d.strips = true;
            }
        }
        tx.core.touch();
        tx.put_meta_record(&c, m)?;
    }
    Ok(())
}

crate::engine::group::indexes! {
/// The may-write table's subjects.
pub struct Waiting {
    /// Aspects holding a purge-on-replace body this node would cover, a re-snapshot owed or a
    /// weighing the trigger owes (`compact::owe_unwritable`), that this node may not snapshot yet
    /// (`snapshot::snapshot_waits`): the subjects of the may-write table
    /// (`retention::replace::wake_covers`), read by the trigger table (`compact::judge`). Not
    /// persisted: an open judges every held purge-on-replace aspect again, and the trigger owes
    /// a weighing of every aspect it may not write (`compact::act`).
    on: JSet<(Tid, Ak)> = apart,
}
}

impl Waiting {
    pub(crate) fn contains(&self, k: &(Tid, Ak)) -> bool {
        self.on.contains(k)
    }
}

/// Aspect `(t, ak)` waits to be snapshotted before this node covers its bodies, weighs it for
/// the trigger or writes its owed re-snapshot (`Indexes::cover_waiting`), until its may-write
/// verdict (`judge`) turns.
pub(crate) fn await_cover(core: &mut Core, t: &Tid, ak: &Ak) {
    core.ix.cover_waiting.on.insert((*t, ak.clone()));
}

/// `(t, ak)` waits no more (`Indexes::cover_waiting`).
fn end_wait(core: &mut Core, t: &Tid, ak: &Ak) {
    core.ix.cover_waiting.on.remove(&(*t, ak.clone()));
}

/// The may-write table's place in the fixed order (`memo::Verdicts`).
pub(crate) const STRATUM: u8 = 5;

/// The may-write table (`Tables::may_write`): whether a snapshot of each waiting aspect may be
/// written now, as far as the held inputs say.
pub(crate) type Table = osis_base::memo::Verdicts<(Tid, Ak), MayWrite>;

/// A new table, its subjects `Indexes::cover_waiting`.
pub(crate) fn table(st: &State) -> Table {
    let on = &st.ix.cover_waiting.on;
    osis_base::memo::Verdicts::new("may write", STRATUM, on.feed(), on.removals())
}

/// The may-write verdict of waiting aspect `k` (`snapshot::snapshot_waits`), the rule it entered
/// the waits by: its thing's minting, record chain,
/// setting and destruction.
fn judge_wait(j: &mut Judge<'_, '_>, k: &(Tid, Ak)) -> MayWrite {
    // scale checks: judged only as what it reads moves
    osis_base::costs::count("may write: judged", 1);
    // a read failing judges it waiting still: judged again when what it read moves
    super::snapshot::snapshot_waits(j, &k.0, &k.1).unwrap_or(MayWrite::Later)
}

/// The waiting aspects whose verdict turned (`judge_wait`): each leaves the waits. The
/// purge-on-replace verdict reads the same rule (`snapshot::may_snapshot_now`), and the trigger's
/// the waits (`compact::judge`), so each turns with it.
pub(crate) fn wake_covers(tx: &mut Tx<'_>) -> Result<()> {
    let Some(mut table) = tx.core.tables.may_write.take() else { return Ok(()) };
    if !table.may_be_due() {
        tx.core.tables.may_write = Some(table);
        return Ok(());
    }
    let due = table.due(tx, |tx, k| tx.core.ix.cover_waiting.contains(k), |tx, k| judge_wait(&mut Judge::of(tx), k), |_, _, may| *may == MayWrite::Later);
    let out: Vec<((Tid, Ak), MayWrite)> = due.into_iter().filter_map(|k| table.verdict(&k).map(|v| (k, v))).collect();
    tx.core.tables.may_write = Some(table);
    for ((t, ak), _) in out {
        end_wait(tx.core, &t, &ak);
    }
    Ok(())
}
