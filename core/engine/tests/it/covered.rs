//! Covered drops over the engine alone (spec/sync-compaction.md §1, spec/history.md §5): every
//! durable aspect's held content snapshots judge each body of it. The order harness runs it where a node would drop.

use osis_engine::Result;
use osis_base::{Ak, CommitId, Tid};
use osis_commit::Kind;
use std::collections::BTreeSet;

/// Drops every body of `e` a held cover lets it drop now; returns them. A body not judged
/// droppable yet (not established covered, before its keep bound) is judged again at the next
/// call.
pub fn drop_all_covered(e: &mut osis_engine::Engine) -> Result<Vec<CommitId>> {
    let aspects: Vec<(Tid, Ak)> = e.core.ix.by_aspect.keys().filter(|k| !k.1.ephemeral()).cloned().collect();
    let mut pass = CoverPass { engine: e, covered_judged: BTreeSet::new(), dropped: Vec::new() };
    for (t, a) in aspects {
        let snaps: Vec<CommitId> = pass.engine.core.durable_on(&(t, a.clone())).filter(|s| pass.engine.core.ix.commits.get(s).is_some_and(|m| m.header.kind == Kind::ContentSnapshot)).collect();
        for s in snaps {
            pass.drop_covered(&t, &a, &s)?;
        }
    }
    Ok(pass.dropped)
}

fn is_snapshot(k: Kind) -> bool {
    matches!(k, Kind::ContentSnapshot | Kind::RoleSnapshot)
}

struct CoverPass<'a> {
    engine: &'a mut osis_engine::Engine,
    /// Settled pairs: (snapshot, body, thing, aspect) judged kept while both are held.
    covered_judged: BTreeSet<(CommitId, CommitId, Tid, Ak)>,
    dropped: Vec<CommitId>,
}

impl CoverPass<'_> {
    /// Drops the bodies of `(t, ak)` that snapshot `s` covers whose keep bound has passed.
    fn drop_covered(&mut self, t: &Tid, ak: &Ak, s: &CommitId) -> Result<()> {
        let s = *s;
        let now = self.engine.wall();
        let held: Vec<CommitId> = self.engine.core.durable_on(&(*t, ak.clone())).collect();
        for c in held {
            if c == s {
                continue;
            }
            // a settled judgment holds while both bodies are held
            let k = (s, c, *t, ak.clone());
            let both = self.engine.body_not_dropped(&s, t, ak) && self.engine.droppable_if_covered(&c, t, ak);
            if self.covered_judged.contains(&k) {
                if both {
                    continue;
                }
                self.covered_judged.remove(&k);
            }
            if !self.engine.droppable_if_covered(&c, t, ak) {
                continue;
            }
            let Some(h) = self.engine.header(&c) else { continue };
            // a live delta this node wrote drops only under its own covers (spec/sync-compaction.md
            // §1 own bodies)
            if self.engine.own_kept_under(&s, &c, t, ak)? {
                continue;
            }
            // out of history any held valid writer's cover drops it (spec/history.md §4)
            let due = self.engine.drop_from(&c, t, ak)?;
            // not due yet (kept for good while live too: spec/history.md §3 Accessible history)
            if due > now.0 {
                continue;
            }
            match self.engine.covered(&s, &c, t, ak)? {
                None => continue,
                Some(false) => {
                    if h.aspect_index(t, ak.as_str()).is_none_or(|ai| h.ends(ai).is_none()) || !self.engine.body_not_dropped(&c, t, ak) {
                        self.covered_judged.insert(k);
                    }
                    continue;
                }
                Some(true) => {}
            }
            // covered-equal snapshots (equal `ts`): only the higher commit ID goes
            if is_snapshot(h.kind) && c < s && self.engine.covered(&c, &s, t, ak)? == Some(true) {
                self.covered_judged.insert(k);
                continue;
            }
            self.engine.drop_body(&c, t, ak)?;
            self.dropped.push(c);
        }
        Ok(())
    }
}
