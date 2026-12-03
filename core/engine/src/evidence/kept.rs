//! The engine's one evidence derivation (`Kept`), brought up to date with what moved since the
//! last ask (`Engine::kept_evidence`): each held commit's copies (`held::copy_parts`), each read thing as a unit and each thing of its unit, followed per key
//! (`memo::Effects`), so a change costs what it moved and never the held set. `held::derive` over
//! the same inputs is the oracle (`Engine::check_evidence`; debug builds compare at the 1st, 2nd,
//! 4th, ... follow this thread's own writes owed, so other threads move no comparison).

use super::held::{Ev, copy_parts};
use crate::Engine;
use crate::error::Result;
use osis_base::memo::{Effects, Feed, Quiet, Unrecorded};
use osis_base::{CommitId, Tid};
use std::sync::Arc;

/// One commit's copies: per thing its parts there.
type Parts = Arc<super::held::CopyParts>;

/// What gives the keys to follow from the first follow on.
#[derive(Clone)]
struct Feeds {
    held: Feed<CommitId>,
    read: Feed<Tid>,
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
    /// Per read thing (`SyncRows::read`), whether it is one: a unit of the derivation.
    sids: Effects<Tid, bool>,
    /// Per read thing, the scope of its unit (`Engine::sync_unit`).
    units: Effects<Tid, Arc<std::collections::BTreeSet<Tid>>>,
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
            sids: Effects::new("evidence: units"),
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
        self.copies.idle() && self.sids.idle() && self.units.idle()
    }
}

impl Engine {
    /// The evidence derivation over the held set, each read thing a unit with its sync unit
    /// (spec/permissions.md §4 Evidence of a unit), up to date.
    pub(crate) fn kept_evidence(&mut self) -> Result<Arc<Ev>> {
        self.follow_rows()?;
        let k = &self.core.evidence;
        if k.feeds.is_some() && k.quiet.holds(k.idle()) {
            return Ok(k.ev.0.clone());
        }
        // a follow only another thread's writes ran moves no schedule (`Quiet::holds_here`)
        #[cfg(debug_assertions)]
        let owed = !k.quiet.holds_here(k.idle());
        let _u = Unrecorded::start();
        let from = Quiet::begin();
        let mut k = std::mem::take(&mut self.core.evidence);
        let out = self.follow_evidence(&mut k);
        k.quiet.ended(from, out.is_ok());
        let ev = k.ev.0.clone();
        self.core.evidence = k;
        out?;
        #[cfg(debug_assertions)]
        if owed {
            self.core.evidence.follows += 1;
            if self.core.evidence.follows.is_power_of_two() {
                let differs = osis_base::costs::paused(|| self.kept_differs(&ev))?;
                debug_assert_eq!(differs, None, "the kept evidence derivation differs from the one derived anew");
            }
        }
        Ok(ev)
    }

    fn follow_evidence(&mut self, k: &mut Kept) -> Result<()> {
        let Kept { ev, feeds, copies, sids, units, read: copies_read, .. } = k;
        let ev = Arc::make_mut(&mut ev.0);
        let (held, read) = match feeds.as_mut() {
            Some(f) => (f.held.added(), f.read.added()),
            None => {
                let (ix, rows) = (&self.core.ix, &self.core.sync_rows);
                *feeds = Some(Feeds { held: ix.commits.feed(), read: rows.read.feed() });
                (ix.commits.keys().copied().collect(), rows.read.iter().copied().collect())
            }
        };
        // the units: a read thing, with its unit's scope as it moves
        for g in read {
            sids.want(g);
        }
        for g in sids.due() {
            let Some((_, now)) = sids.settle(&g, || self.core.sync_rows.read.contains(&g)) else { continue };
            if now {
                ev.add_sid(g);
                units.want(g);
            } else {
                ev.remove_sid(&g);
                sids.unwant(&g);
                units.unwant(&g);
            }
        }
        for g in units.due() {
            if !self.core.sync_rows.read.contains(&g) {
                units.unwant(&g);
                continue;
            }
            let Some((was, now)) = units.try_settle(&g, || self.sync_unit(&g))? else { continue };
            let was = was.unwrap_or_default();
            for t in now.difference(&was) {
                ev.join(&g, *t);
            }
            for t in was.difference(&now) {
                ev.leave(&g, *t);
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

    /// The first difference between `ev` and the derivation built from nothing over the held
    /// set and the read things' units (`held::derive`), and `ev`'s own check (tests, debug builds).
    pub(crate) fn kept_differs(&mut self, ev: &Ev) -> Result<Option<String>> {
        let read: Vec<Tid> = self.core.sync_rows.read.iter().copied().collect();
        let mut sids: Vec<(Tid, Vec<Tid>)> = Vec::new();
        for g in &read {
            sids.push((*g, self.sync_unit(g)?.iter().copied().collect()));
        }
        let anew = self.evidence(&sids)?;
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
        let extra: Vec<Tid> = ev.sids().filter(|g| !read.contains(g)).collect();
        Ok((!extra.is_empty()).then(|| format!("kept units {extra:?} are not read")))
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    #![allow(clippy::unwrap_used)]
    use crate::local_peer::LocalPeer;
    use osis_base::Time;

    // spec: none (internal: notes/engine.md, Quiet). The comparison's schedule counts the
    // follows this thread's own writes owed: a follow another thread's write ran, which finds
    // nothing, moves it not, so when the evidence is compared is a function of the node's history.
    #[test]
    fn another_threads_write_moves_no_comparison_schedule() {
        let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
        let e = &mut lp.peers[0].engine;
        e.kept_evidence().unwrap();
        e.kept_evidence().unwrap();
        let follows = e.core.evidence.follows;
        for i in 0..3u8 {
            std::thread::spawn(move || osis_base::memo::Stamps::default().wrote(&i, true)).join().unwrap();
            e.kept_evidence().unwrap();
        }
        assert_eq!(e.core.evidence.follows, follows, "follows only other threads' writes ran");
    }
}
