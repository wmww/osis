//! The engine's one evidence derivation (`Kept`), brought up to date with what moved since the
//! last ask (`Engine::kept_evidence`): each held commit's copies (`held::copy_parts`) and each opened unit with its scope, followed per key
//! (`memo::Effects`), so a change costs what it moved and never the held set. `held::derive` over
//! the same inputs is the oracle (`Engine::check_evidence`; debug builds compare at the 1st, 2nd,
//! 4th, ... follow this thread's own writes owed, so other threads move no comparison).

use super::held::{Ev, copy_parts};
use crate::Engine;
use crate::error::Result;
use osis_base::memo::{Effects, Feed, Quiet, Unrecorded};
use crate::sync::Unit;
use osis_base::{CommitId, Tid};
use std::collections::BTreeSet;
use std::sync::Arc;

/// One commit's copies: per thing its parts there.
type Parts = Arc<super::held::CopyParts>;

/// What gives the keys to follow from the first follow on.
#[derive(Clone)]
struct Feeds {
    held: Feed<CommitId>,
    read: Feed<Unit>,
}

/// The derivation, handed to each ask's reader. A copy of the engine gets one of its own: its
/// stamps are the copy's (`osis_base::copying`), as what the copy's followers read must be.
struct Own(Arc<Ev>);

impl Clone for Own {
    fn clone(&self) -> Self {
        Own(Arc::new((*self.0).clone()))
    }
}

#[derive(Clone)]
pub(crate) struct Kept {
    ev: Own,
    feeds: Option<Feeds>,
    /// Per held commit, its copies as the derivation holds them.
    copies: Effects<CommitId, Parts>,
    /// Per opened unit (`SyncRows::read`), its scope while it is one: a unit of the derivation.
    units: Effects<Unit, Option<Arc<BTreeSet<Tid>>>>,
    quiet: Quiet,
    /// Commits whose copies were read (`held::copy_parts`) so far: what a count test reads.
    pub(crate) read: u64,
    /// Follows this thread's own writes owed (`Quiet::holds_here`): the comparison's schedule.
    #[cfg(debug_assertions)]
    follows: u64,
}

impl Default for Kept {
    fn default() -> Self {
        Kept {
            ev: Own(Arc::new(Ev::new())),
            feeds: None,
            copies: Effects::new("evidence: copies"),
            units: Effects::new("evidence: units"),
            quiet: Quiet::default(),
            read: 0,
            #[cfg(debug_assertions)]
            follows: 0,
        }
    }
}

impl Kept {
    fn idle(&self) -> bool {
        self.copies.idle() && self.units.idle()
    }
}

impl Engine {
    /// The evidence derivation over the held set, each opened unit a unit of it with its scope
    /// (spec/sync-judgement.md §2 Evidence of a unit), up to date.
    pub(crate) fn kept_evidence(&mut self) -> Result<Arc<Ev>> {
        self.follow_rows()?;
        let k = &self.core.units.evidence;
        if k.feeds.is_some() && k.quiet.holds(k.idle()) {
            return Ok(k.ev.0.clone());
        }
        // a follow only another thread's writes ran moves no schedule (`Quiet::holds_here`)
        #[cfg(debug_assertions)]
        let owed = !k.quiet.holds_here(k.idle());
        let _u = Unrecorded::start();
        let from = Quiet::begin();
        let mut k = std::mem::take(&mut self.core.units.evidence);
        let out = self.follow_evidence(&mut k);
        k.quiet.ended(from, out.is_ok());
        let ev = k.ev.0.clone();
        self.core.units.evidence = k;
        out?;
        #[cfg(debug_assertions)]
        if owed {
            self.core.units.evidence.follows += 1;
            if self.core.units.evidence.follows.is_power_of_two() {
                let differs = osis_base::costs::paused(|| self.kept_differs(&ev))?;
                debug_assert_eq!(differs, None, "the kept evidence derivation differs from the one derived anew");
            }
        }
        Ok(ev)
    }

    fn follow_evidence(&mut self, k: &mut Kept) -> Result<()> {
        let Kept { ev, feeds, copies, units, read: copies_read, .. } = k;
        let ev = Arc::make_mut(&mut ev.0);
        let (held, read) = match feeds.as_mut() {
            Some(f) => (f.held.added(), f.read.added()),
            None => {
                let (ix, rows) = (&self.core.ix, self.core.closure.sync_rows());
                *feeds = Some(Feeds { held: ix.commits.feed(), read: rows.read.feed() });
                (ix.commits.keys().copied().collect(), rows.read.iter().copied().collect())
            }
        };
        // the units, each with its scope (spec/sync.md §1): a thing unit its thing, a kept unit
        // its thing's readable closure
        for g in read {
            units.want(g);
        }
        for g in units.due() {
            let Some((was, now)) = units.try_settle(&g, || self.opened_scope(&g))? else { continue };
            let was = was.flatten().unwrap_or_default();
            match now {
                Some(now) => {
                    ev.add_unit(g);
                    for x in was.difference(&now) {
                        ev.leave(&g, *x);
                    }
                    for x in now.difference(&was) {
                        ev.join(&g, *x);
                    }
                }
                None => {
                    ev.remove_unit(&g);
                    units.unwant(&g);
                }
            }
        }
        // the copies
        for c in held {
            copies.want(c);
        }
        for c in copies.due() {
            *copies_read += 1;
            let Some((was, now)) = copies.try_settle(&c, || self.read(|tx| copy_parts(tx, &c)).map(Arc::new))? else { continue };
            let was = was.unwrap_or_default();
            ev.forget_all(was.keys().filter(|t| !now.contains_key(*t)).map(|t| (c, *t)));
            for (t, parts) in now.iter() {
                if was.get(t) != Some(parts) {
                    ev.add((c, *t), parts.clone());
                }
            }
            if now.is_empty() && !self.core.ix.commits.contains_key(&c) {
                copies.unwant(&c);
            }
        }
        Ok(())
    }

    /// Unit `g`'s scope while it is opened here (`SyncRows::read`).
    fn opened_scope(&mut self, g: &Unit) -> Result<Option<Arc<BTreeSet<Tid>>>> {
        if !self.core.closure.sync_rows().read.contains(g) {
            return Ok(None);
        }
        self.scope(g).map(Some)
    }

    /// The first difference between `ev` and the derivation built from nothing over the held
    /// set and the opened units (`held::derive`), and `ev`'s own check (tests, debug builds).
    pub(crate) fn kept_differs(&mut self, ev: &Ev) -> Result<Option<String>> {
        let read: Vec<Unit> = self.core.closure.sync_rows().read.iter().copied().collect();
        let mut units: Vec<(Unit, Vec<Tid>)> = Vec::new();
        for g in &read {
            units.push((*g, self.scope(g)?.iter().copied().collect()));
        }
        let anew = self.evidence(&units)?;
        if let Err(e) = ev.check() {
            return Ok(Some(e));
        }
        for g in &read {
            let (a, b) = (ev.required(g).map(|r| r.keys().collect::<Vec<_>>()), anew.required(g).map(|r| r.keys().collect::<Vec<_>>()));
            if a != b {
                return Ok(Some(format!("unit {g:?}: kept {a:?}, derived anew {b:?}")));
            }
            if ev.edges(g) != anew.edges(g) {
                return Ok(Some(format!("unit {g:?}: kept edges {:?}, derived anew {:?}", ev.edges(g), anew.edges(g))));
            }
        }
        if ev.copies() != anew.copies() {
            return Ok(Some("the kept copies are not the held ones".into()));
        }
        let extra: Vec<Unit> = ev.units().filter(|g| !read.contains(g)).collect();
        Ok((!extra.is_empty()).then(|| format!("kept units {extra:?} are not read")))
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    #![allow(clippy::unwrap_used)]
    use crate::local_peer::LocalPeer;
    use osis_base::Time;

    // notes/engine.md, Quiet. The comparison's schedule counts the
    // follows this thread's own writes owed: a follow another thread's write ran, which finds
    // nothing, moves it not, so when the evidence is compared is a function of the node's history.
    #[test]
    fn another_threads_write_moves_no_comparison_schedule() {
        let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
        let e = &mut lp.peers[0].engine;
        e.kept_evidence().unwrap();
        e.kept_evidence().unwrap();
        let follows = e.core.units.evidence.follows;
        for i in 0..3u8 {
            std::thread::spawn(move || osis_base::memo::Stamps::default().wrote(&i, true)).join().unwrap();
            e.kept_evidence().unwrap();
        }
        assert_eq!(e.core.units.evidence.follows, follows, "follows only other threads' writes ran");
    }
}
