//! Ground marks (spec/sync-judgement.md §5 Logged again once): per aspect, how many durable
//! transactions changed a held commit with a part on it (a part applied, dropped, fetched again,
//! turned valid or invalid, its purges judged again); per thing, how many changed one on its
//! role, setting or purge aspects (`is_content` false). A body's mark sums
//! its aspects' and their things' (`Engine::ground_mark`), so it moves with any move of what its
//! verdict reads here, and never goes down while the body is held (an aspect's mark dropped as it
//! holds nothing passes to its thing's). Durable, so a stand of "logged again once" compares the mark it was taken
//! at with the mark now and a restart is no change of ground.
//! Invariant (convergence): an input of a body's verdict arriving or falling here after this node
//! logged it again lets it log once more.

use crate::engine::facts::Fact;
use crate::engine::maps::JMap;
use crate::engine::{Engine, Tx};
use osis_base::{Ak, Tid};
use std::collections::BTreeMap;

/// Per aspect, its ground mark.
pub struct AspectMarks(());

impl Fact for AspectMarks {
    const PREFIX: &'static [u8] = b"gm/";
    type Map = JMap<(Tid, Ak), u64>;
    type By = ();
    // a count of transactions, moved by nearly every one
    const SHRED: bool = false;
}

/// Per thing, its ground mark.
pub struct ThingMarks(());

impl Fact for ThingMarks {
    const PREFIX: &'static [u8] = b"gt/";
    type Map = JMap<Tid, u64>;
    type By = ();
    // a count of transactions, moved by nearly every one
    const SHRED: bool = false;
}

/// The running durable transaction's end: each durable aspect a changed commit has a part on
/// moves its mark once, and its thing's where it is no content, while a part there is held; one
/// holding none loses its mark. O(those aspects and the commits scanned to a held one).
pub(crate) fn settle(tx: &mut Tx<'_>) {
    // an ephemeral aspect's bodies are memory, never logged again, and no durable body's verdict
    // reads them
    let on: Vec<(Tid, Ak)> = tx.core.ix.commits.changed_aspects().filter(|(_, ak)| !ak.ephemeral()).cloned().collect();
    let mut things: BTreeMap<Tid, u64> = BTreeMap::new();
    for (t, ak) in on {
        // a mark is kept only while a part there is held: what holds nothing is no body's input
        // (newest first: a held aspect's latest commits hold their parts). Its count passes to its
        // thing's, so no body's mark goes down and comes back to a value a stand holds
        let core = &*tx.core;
        let holds = |c: &osis_base::CommitId| core.ix.commits.get(c).is_some_and(|m| m.aspect(&t, &ak).is_some_and(|ai| m.holds(ai)));
        if !core.ix.by_aspect.get(&(t, ak.clone())).into_iter().flatten().rev().any(|(_, c)| holds(c)) {
            if let Some(n) = tx.core.ix.aspect_marks.get(&(t, ak.clone())).copied() {
                forget(tx, &t, &ak);
                *things.entry(t).or_default() += n + 1;
            }
            continue;
        }
        let n = tx.core.ix.aspect_marks.get(&(t, ak.clone())).copied().unwrap_or(0) + 1;
        tx.core.ix.aspect_marks.put(AspectMarks(()), (t, ak.clone()), n);
        if !osis_schema::core_types::is_content(ak.as_str()) {
            let by = things.entry(t).or_default();
            *by = (*by).max(1);
        }
    }
    for (t, by) in things {
        let n = tx.core.ix.thing_marks.get(&t).copied().unwrap_or(0) + by;
        tx.core.ix.thing_marks.put(ThingMarks(()), t, n);
    }
}

/// `(t, ak)` is forgotten as on a node that never held a part of it: its mark goes
/// (`retention::destroy::forget_aspect_rows`).
pub(crate) fn forget(tx: &mut Tx<'_>, t: &Tid, ak: &Ak) {
    tx.core.ix.aspect_marks.take(AspectMarks(()), &(*t, ak.clone()));
}

/// Thing `t` is forgotten whole: its mark goes (`waits::held::forget_thing`).
pub(crate) fn forget_thing(tx: &mut Tx<'_>, t: &Tid) {
    tx.core.ix.thing_marks.take(ThingMarks(()), t);
}

impl Engine {
    /// The ground mark of `(t, ak)` and of `t`, summed; reads only their keys.
    pub fn ground_mark(&self, t: &Tid, ak: &Ak) -> u64 {
        let a = self.core.ix.aspect_marks.get(&(*t, ak.clone())).copied().unwrap_or(0);
        a.saturating_add(self.core.ix.thing_marks.get(t).copied().unwrap_or(0))
    }
}
