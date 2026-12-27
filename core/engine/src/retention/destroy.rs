//! Destroying a thing (spec/history.md §11 Destruction): purging or expiring its creation. A thing
//! exists while a creation of it is held live; once every held creation of it is gone the
//! thing goes in the transaction that made it so: its parts as bodies dropped (node-sync then
//! deletes them at peers by the dropped-body path), its states and per-aspect rows, but its record, its gone
//! mintings and its role commits, a destruction among them (`stays`). Records are identity, `created.0` is existence:
//! authority that passed through it stands as its held grant writes say. What stays is
//! held by the ordinary rules, never its own: while the thing is in the node closure or a held thing
//! needs it (`retention::needed`), released whole as any thing. So a minting arriving later
//! falls under a held request as any named delta does. `Core::exists` says the
//! thing is gone all the same, and any other part on it is one on an unknown thing.

use crate::engine::facts::Fact;
use crate::engine::maps::JSet;
use crate::engine::records;
use crate::engine::{Core, DropFor, Tx};
use crate::error::Result;
use crate::events::{Cause, Event};
use osis_base::{Ak, CommitId, Tid};
use osis_commit::Header;
use osis_store::Shred;
use std::collections::BTreeSet;

const CREATED: &str = osis_commit::retention::CREATED;

/// Whether a destroyed thing keeps and still takes a part on `ak` of a commit with header `h`, whatever its stamp: its
/// mintings, and its role commits, which say whether a destruction stands.
pub(crate) fn stays(ak: &str, h: &Header) -> bool {
    ak == CREATED || h.kind.is_role()
}

/// Ends the things a gone list changed on in this transaction (`Work::gone`,
/// taken at the end of the transaction, so any arrival order lands here).
pub(crate) fn apply_destructions(tx: &mut Tx<'_>) -> Result<()> {
    let dirty: BTreeSet<Tid> = tx.core.work.gone.iter().filter(|(_, ak)| ak.as_str() == CREATED).map(|(t, _)| *t).collect();
    let (due, fell): (BTreeSet<Tid>, BTreeSet<Tid>) = dirty.into_iter().partition(|t| tx.core.destroyed(t));
    for t in &due {
        note(tx, t, true);
    }
    for t in &fell {
        note(tx, t, false);
    }
    if due.is_empty() && fell.is_empty() {
        return Ok(());
    }
    let mut changed = BTreeSet::new();
    for t in &fell {
        // the parts it dropped are fetched again by their drop verdicts (`drops`), but those a held
        // request drops, gone again; reads of the thing and its roles move, and whatever waited on
        // it is judged again
        tx.core.ix.held.record_back(*t);
        super::purge::rejudge_thing(tx, t, &mut changed)?;
        reads_again(t, &mut changed);
    }
    for t in &due {
        destroy_thing(tx, t, &mut changed)?;
    }
    crate::apply::rejudged(tx, false)?;
    if !changed.is_empty() {
        tx.core.events.queue(Event::Changed { cause: Cause::Expiry, changed: changed.into_iter().collect() });
    }
    Ok(())
}

/// Things held destroyed (`Core::destroyed`): kept where a thing's `destroyed^.0` commits are gone.
pub struct Destroyed(());

impl Fact for Destroyed {
    const PREFIX: &'static [u8] = b"dt/";
    type Map = JSet<Tid>;
    type By = ();
    const SHRED: bool = true;
    const REBUILT: bool = true;
}

/// Notes `t` held destroyed or not (`Indexes::destroyed`).
pub(crate) fn note(tx: &mut Tx<'_>, t: &Tid, destroyed: bool) {
    match destroyed {
        true => drop(tx.core.ix.destroyed.put(Destroyed(()), *t, ())),
        false => drop(tx.core.ix.destroyed.take(Destroyed(()), t)),
    }
}

/// After a rebuild: the things held destroyed, from their mintings.
pub(crate) fn rebuilt(tx: &mut Tx<'_>) {
    let now: BTreeSet<Tid> = tx.core.ix.held.things().filter(|t| tx.core.destroyed(t)).copied().collect();
    for t in now.union(&tx.core.ix.destroyed.iter().copied().collect()) {
        note(tx, t, now.contains(t));
    }
}

/// What reads differently once `t` reads as gone or back while its record stays held.
fn reads_again(t: &Tid, changed: &mut BTreeSet<(Tid, Ak)>) {
    for ak in [CREATED, "roles.0"] {
        if let Ok(ak) = Ak::new(ak) {
            changed.insert((*t, ak));
        }
    }
}

/// Drops everything of `t` (`apply_destructions`) but what stays (`stays`).
fn destroy_thing(tx: &mut Tx<'_>, t: &Tid, changed: &mut BTreeSet<(Tid, Ak)>) -> Result<()> {
    // what stays still reads as gone (`Core::exists`): observers hear it
    reads_again(t, changed);
    let keeps = |core: &Core, ak: &Ak, id: &CommitId| core.ix.commits.get(id).is_some_and(|m| stays(ak.as_str(), &m.header));
    // per aspect what goes, and whether anything of it stays
    let of = tx.core.aspects_of(t).map(|((_, ak), s)| {
        let (keep, go): (Vec<CommitId>, Vec<CommitId>) = s.iter().map(|x| x.1).partition(|c| keeps(tx.core, ak, c));
        (ak.clone(), go, !keep.is_empty())
    });
    let (partly, aspects): (Vec<_>, Vec<_>) = of.filter(|(_, go, _)| !go.is_empty()).partition(|x| x.2);
    for (ak, commits, _) in aspects.iter().chain(&partly) {
        for c in commits {
            if let Some(ai) = tx.core.ix.commits.get(c).and_then(|m| m.aspect(t, ak)) {
                super::drop_part_for(tx, c, ai, DropFor::Destroyed)?;
            }
        }
    }
    for (ak, ..) in &partly {
        crate::apply::rebuild(tx, t, ak)?;
        changed.insert((*t, ak.clone()));
    }
    for (ak, ..) in &aspects {
        let k = (*t, ak.clone());
        crate::apply::rebuild(tx, t, ak)?;
        crate::engine::refs::clear(tx, t, ak)?;
        tx.txn.drop_aspect(t, ak)?;
        // what the state gave goes with it
        // as a node that never held it (spec/history.md §12 Forgetting); no write on it is owed
        super::names::forget_aspect(tx, t, ak);
        crate::apply::unindex::unforgotten(tx, &k);
        super::resnapshots::unowe(tx, t, ak);
        super::gone::clear(tx, t, ak);
        changed.insert(k);
    }
    // its history cursors and rows (`leaving`), purged parts' included: the parts it dropped may
    // be none (every one purged), so no part's change dates them out
    super::leaving::forget_aspects(tx, aspects.into_iter().map(|(ak, ..)| (*t, ak)))
}

/// Every per-aspect row of `(t, ak)` goes, as on a node that never held a part of it.
pub(super) fn forget_aspect_rows(tx: &mut Tx<'_>, t: &Tid, ak: &Ak) -> Result<()> {
    super::names::forget_aspect(tx, t, ak);
    let k = (*t, ak.clone());
    crate::apply::unindex::unforgotten(tx, &k);
    super::resnapshots::unowe(tx, t, ak);
    super::gone::clear(tx, t, ak);
    for p in [records::GONE, records::PURGES] {
        tx.txn.remove_local(&records::aspect_key(p, t, ak), Shred::Yes)?;
    }
    crate::per_unit::ground::forget(tx, t, ak);
    for p in [records::LEFTOVER, records::PURGES_NAMED] {
        tx.remove_scanned(&records::aspect_key(p, t, ak), |_| Ok(true))?;
    }
    Ok(())
}

