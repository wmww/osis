//! Forgetting a commit (memory: expired, superseded, covered; durable: covered, purged or invalid,
//! `Engine::forgettable`): `unindex_commit`, the mirror of
//! what applying a commit indexes (`tests::forget_equals_never_indexed`).

use crate::engine::filing;
use crate::engine::facts::Fact;
use crate::engine::maps::JMap;
use crate::engine::Tx;
use crate::error::Result;
use osis_base::{CommitId, Tid};

/// Per aspect, the newest `ts` of a delta purged on replace whose commit was forgotten, gone with
/// the thing: an undo of a later one may have replaced it (`undo::history_tells`).
pub struct Forgotten(());

impl Fact for Forgotten {
    const PREFIX: &'static [u8] = b"f/";
    type Map = JMap<(Tid, osis_base::Ak), osis_base::Ts>;
    type By = ();
    const SHRED: bool = true;
}

/// Removes commit `id` from every index applying it added to and its records from the store:
/// the mirror of `index_commit` and the rest of `apply_verified`.
pub(crate) fn unindex_commit(tx: &mut Tx<'_>, id: &CommitId) -> Result<()> {
    unindex(tx, id, true)?;
    tx.core.update_timelines();
    Ok(())
}

/// `unindex_commit` of a commit forgotten as never received (`retention::forget`: its thing
/// released or unreadable here): nothing of it stays as a cover, a name or a forgotten mark; the
/// rows of its blobs as this node opened or sealed them (`per_unit::bodies`) stay with the blobs, which
/// the sync store may keep (an own entry, opened again once the thing reads again); a release
/// drops them, and the store's own entries of them (`per_unit::bodies::forget`). The caller gives
/// the timelines the held set's change (`Core::update_timelines`) once it has forgotten all it
/// forgets: each update re-walks the components touched.
pub(crate) fn unindex_unreceived(tx: &mut Tx<'_>, id: &CommitId) -> Result<()> {
    // every thing it writes on had something forgotten (a part waiting on one outside the node
    // closure goes with it)
    let things: Vec<Tid> = tx.core.ix.commits.get(id).into_iter().flat_map(|m| m.header.aspects.iter().map(|a| a.tid)).collect();
    for t in things {
        tx.core.unreceived_on(&t);
    }
    // never received, nothing keeps it out: fetched again where present once needed
    let blobs: Vec<osis_base::BlobId> = tx.core.ix.blob_parts.by().get(id).into_iter().flatten().copied().collect();
    for b in blobs {
        tx.blobs.unreceived(&b);
    }
    unindex(tx, id, false)
}

/// `marks`: forgotten as covered, purged, spent or invalid, so it leaves its marks and its
/// blobs' rows go; else as never received.
fn unindex(tx: &mut Tx<'_>, id: &CommitId, marks: bool) -> Result<()> {
    crate::flows::addenda::forget(tx.core, id);
    // the indexes change
    tx.core.touch();
    // its deltas leave what a removal's gathering reads (`flows::addenda::gather`)
    tx.core.st.timelines.stated_went(id);
    // its bodies leave with the record
    let held: Vec<usize> = tx.core.ix.commits.get(id).map(|m| (0..m.view.aspects.len()).filter(|ai| m.holds(*ai) && !m.stripped(*ai)).collect()).unwrap_or_default();
    tx.pin_states(id, &held)?;
    // what it dropped under stays its covers while something names it
    if marks {
        crate::retention::handed::note(tx, id);
    }
    // the holders its `roles.0` entries keyed
    super::validity::unkey_holders(tx, id, &|_| true)?;
    // a role commit's `secrets.0` bodies: what they noted (`boxes_to`) goes with them, re-derived
    // from the bodies still held, as a drop re-derives it (`keys::forget_dropped`)
    let mut boxes: Vec<(usize, Vec<osis_crdt::Fragment>)> = Vec::new();
    if let Some(m) = tx.core.ix.commits.get(id).filter(|m| m.view.kind.is_role()).cloned() {
        for ai in (0..m.view.aspects.len()).filter(|ai| m.holds(*ai) && m.view.aspects.get(*ai).is_some_and(|a| a.ak.as_str() == "secrets.0")) {
            boxes.push((ai, super::held_fragment(tx, id, ai)?.into_iter().collect()));
        }
    }
    // what sync's facade kept of it: blob parts
    if marks {
        crate::per_unit::bodies::forget(tx, id)?;
    }
    // a memory commit's held parts go with it: what they link joins the freed sets
    // (`retention::freed`), memory rows; node-sync deletes the pieces as durable ones
    let held: Vec<usize> = tx.core.ix.commits.get(id).filter(|m| m.view.memory).map(|m| (0..m.header.aspects.len()).filter(|ai| m.holds(*ai)).collect()).unwrap_or_default();
    for ai in held {
        crate::retention::freed::free_part(tx, id, ai)?;
    }
    // a held snapshot carrying its writes keeps its name (`retention::names`)
    if marks {
        crate::retention::names::note(tx, id);
    }
    let core = &mut *tx.core;
    let Some(m) = core.take_meta(id) else { return Ok(()) };
    filing::unindex_commit(core, id, &m);
    let v = &m.view;
    for ai in 0..v.aspects.len() {
        unjudge_part(core, id, ai);
    }
    for (ai, a) in v.aspects.iter().enumerate() {
        let k = (a.tid, a.ak.clone());
        if a.ak.as_str() == osis_commit::retention::RETENTION {
            super::validity::forget_setting(core, &a.tid, id);
        }
        // a memory commit's aspect holds no durable one (ephemeral aspects): one row per aspect;
        // an invalid part replaced nothing (`undo::parts_before` skips it), so it stands for none;
        // nor does a fire: a signal reads absent before and after any write (spec/history.md §14);
        // nor a part on a thing whose record is not held (a release forgot it): the row goes with
        // the thing, so none is written for one gone
        if marks && m.header.aspects.get(ai).is_some_and(|a| a.purge_on_replace) && m.valid_at(ai) && !a.ak.signal() && core.created(&a.tid).is_some() && core.ix.forgotten.get(&k).is_none_or(|t| *t < v.ts) {
            core.ix.forgotten.put(Forgotten(()), k, v.ts);
        }
    }
    super::validity::forget_addenda(core, id, &v.aspects);
    crate::engine::edits::unindex_commit(core, id, v);
    super::atomic::unvoid(core, id);
    super::set_pending(tx, id, None);
    let core = &mut *tx.core;
    super::validity::note_names(core, id, &m.view.names, false);
    // perm reads nothing of a commit not held: its grant writes
    core.ix.held.remove(id);
    // its writes off the gone list: a copy arriving again applies as new (a batched
    // rebuild still to run strips their values first, `apply::run_batched`)
    for (ai, a) in m.header.aspects.iter().enumerate() {
        let owned = crate::retention::writes_of(&m.header, id, ai);
        if owned.is_empty() {
            continue;
        }
        match &mut tx.core.work.batched {
            Some(b) => {
                // a memory aspect's rebuild: in the memory class however it was asked
                let e = b.entry((a.tid, a.ak.clone())).or_default();
                e.unlist.extend(owned);
                e.memory |= v.memory;
            }
            None => crate::retention::off_gone(tx, &a.tid, &a.ak, &owned),
        }
    }
    // a signal with no fire left held keeps no cursor (`retention::leaving`)
    for a in m.header.aspects.iter().filter(|a| a.ak.signal()) {
        crate::retention::leaving::unplaced(tx, &a.tid, &a.ak);
    }
    tx.remove_commit(id)?;
    Ok(())
}

/// What part `ai` of `c` says of keys goes, the part having gone missing (`retention::reopen_in`): the
/// commit's reading moves with it, the caller giving it to the walk.
pub(crate) fn unjudge_part(core: &mut crate::engine::Core, c: &CommitId, ai: usize) {
    let Some(ak) = core.ix.commits.get(c).and_then(|m| m.header.aspects.get(ai)).map(|a| a.ak.clone()) else { return };
    if !osis_schema::core_types::is_role_class(ak.as_str()) {
        return;
    }
    crate::keys::forget_part(&mut core.st.ix, c, ak.as_str());
    core.ix.held.touch_commit(*c);
}

/// The forgotten table's place in the fixed order (`memo::Verdicts`).
pub(crate) const FORGOTTEN_STRATUM: u8 = 5;

/// The forgotten table (`Tables::forgotten`): whether each aspect's forgotten mark stays.
pub(crate) type ForgottenTable = osis_base::memo::Verdicts<(Tid, osis_base::Ak), bool>;

/// A new forgotten table, its subjects the keys of `Indexes::forgotten`.
pub(crate) fn forgotten_table(marks: &crate::engine::maps::JMap<(Tid, osis_base::Ak), osis_base::Ts>) -> ForgottenTable {
    osis_base::memo::Verdicts::new("forgotten", FORGOTTEN_STRATUM, marks.feed(), marks.removals())
}

/// Whether the forgotten mark on `(tid, ak)` stays. A mark's owner is the aspect's held bodies
/// an undo could revert (a part with own writes held here, `undo::undone_parts`): only an undo of
/// one walks the aspect's history past what was forgotten (`undo::history_tells`), so the mark
/// goes with the last of them. One arriving late is judged as at a node that
/// never held the forgotten ones.
fn forgotten_stays(st: &crate::engine::State, k: &(Tid, osis_base::Ak)) -> bool {
    // scale checks: judged only as what it reads moves
    osis_base::costs::count("forgotten: judged", 1);
    revertible_held(st, &k.0, &k.1)
}

/// The forgotten marks whose verdict says they go (`forgotten_stays`): dropped with their rows.
pub(crate) fn settle_forgotten(tx: &mut Tx<'_>) -> Result<()> {
    let Some(mut t) = tx.core.tables.forgotten.take() else { return Ok(()) };
    if !t.may_be_due() {
        tx.core.tables.forgotten = Some(t);
        return Ok(());
    }
    let due = t.due(tx, |tx, k| tx.core.ix.forgotten.contains_key(k), |tx, k| forgotten_stays(crate::engine::judge::Judge::of(tx).st(), k), |_, _, stays| *stays);
    tx.core.tables.forgotten = Some(t);
    for k in due {
        tx.core.ix.forgotten.take(Forgotten(()), &k);
    }
    Ok(())
}

/// Nothing of `(tid, ak)` is held any more: what was forgotten on it stands for nothing.
pub(crate) fn unforgotten(tx: &mut Tx<'_>, k: &(Tid, osis_base::Ak)) {
    tx.core.ix.forgotten.take(Forgotten(()), k);
}

/// Whether a commit on `(tid, ak)` holds its part there with own writes (newest first: a live
/// write's body is held).
fn revertible_held(core: &crate::engine::State, tid: &Tid, ak: &osis_base::Ak) -> bool {
    let held = |c: &CommitId| core.ix.commits.get(c).is_some_and(|m| m.view.kind.has_own_writes() && m.aspect(tid, ak).is_some_and(|ai| m.holds(ai)));
    core.ix.by_aspect.get(&(*tid, ak.clone())).into_iter().flatten().rev().any(|(_, c)| held(c))
}
