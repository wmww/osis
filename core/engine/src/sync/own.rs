//! This node's own commits per read unit (spec/sync-status.md §2, `Engine::own_commits`),
//! kept as rows moved by what changed: each (unit, commit) candidate is followed alone
//! (`Effects`), new candidates come from the commits added (`Feed`s) and from a unit's scope
//! moving, so a pass costs what moved, never every own commit again. The rows
//! are (unit, commit) pairs with a feed of those that come and go (`Engine::own_feed`), so a
//! reader follows one more own commit as one pair, never the unit's set handed over whole.

use crate::Engine;
use crate::sync::Unit;
use crate::error::Result;
use osis_base::memo::{Effects, Feed, Quiet, Removals, StampedSet, Unrecorded};
use osis_base::{CommitId, Tid};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// What decides a unit's candidates: its thing read, the things its scope holds, and the authors
/// written as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Scope {
    things: BTreeSet<Tid>,
    members: BTreeSet<Tid>,
    authors: BTreeSet<Tid>,
}

/// Cursors over the (unit, own commit) pairs that come (`Feed`) and go (`Removals`).
pub type OwnFeed = (Feed<(Unit, CommitId)>, Removals<(Unit, CommitId)>);

/// The commits held and the self-removals waiting, each from now on.
type Feeds = (Feed<CommitId>, Feed<CommitId>);

/// The own commits of each unit asked (`own_commits`). Bounded by the candidates: an own
/// commit on a thing of a followed unit's sync unit, or a self-removal waiting; a unit read
/// here no more takes its rows with it.
#[derive(Clone)]
pub(crate) struct OwnCommits {
    /// Per followed unit, its scope (`None`: not read here).
    scope: Effects<Unit, Option<Scope>>,
    /// Per candidate, whether it is an own commit with a body under the unit.
    pairs: Effects<(Unit, CommitId), bool>,
    /// The candidates of each followed unit, and the scope they were found in.
    candidates: BTreeMap<Unit, (Option<Scope>, BTreeSet<CommitId>)>,
    /// Per thing, the followed units whose scope holds it: a commit held is a candidate of
    /// those of its things alone.
    by_member: BTreeMap<Tid, BTreeSet<Unit>>,
    /// Commits held and self-removals waiting from now on; `None` until the first follow.
    feeds: Option<Feeds>,
    /// The rows: each followed unit with each of its own commits.
    rows: StampedSet<(Unit, CommitId)>,
    /// The follow's fixed point.
    quiet: Quiet,
}

impl Default for OwnCommits {
    fn default() -> Self {
        OwnCommits { scope: Effects::new("own: scope"), pairs: Effects::new("own: commits"), candidates: BTreeMap::new(), by_member: BTreeMap::new(), feeds: None, rows: StampedSet::default(), quiet: Quiet::default() }
    }
}

impl OwnCommits {
    fn want(&mut self, s: Unit, c: CommitId) {
        if let Some((_, cs)) = self.candidates.get_mut(&s)
            && cs.insert(c)
        {
            self.pairs.want((s, c));
        }
    }

    fn set(&mut self, s: &Unit, c: &CommitId, own: bool) {
        let _u = Unrecorded::start();
        if own {
            self.rows.insert((*s, *c));
        } else {
            self.rows.remove(&(*s, *c));
        }
    }

    /// Stops following `s` (read here no more, `Engine::forget_read`): nothing of it stays.
    pub(crate) fn unfollow(&mut self, s: &Unit) {
        self.drop_unit(s);
        self.scope.unwant(s);
    }

    /// Notes `s`'s scope moving from `was` to `now` in `by_member`.
    fn index(&mut self, s: &Unit, was: Option<&Scope>, now: Option<&Scope>) {
        for x in was.into_iter().flat_map(|w| w.members.iter()) {
            if let Some(us) = self.by_member.get_mut(x) {
                us.remove(s);
                if us.is_empty() {
                    self.by_member.remove(x);
                }
            }
        }
        for x in now.into_iter().flat_map(|w| w.members.iter()) {
            self.by_member.entry(*x).or_default().insert(*s);
        }
    }

    /// Stops following `s`'s candidates: they and its row go.
    fn drop_unit(&mut self, s: &Unit) {
        let was = self.candidates.get(s).and_then(|x| x.0.clone());
        self.index(s, was.as_ref(), None);
        for c in self.candidates.remove(s).map(|x| x.1).unwrap_or_default() {
            self.pairs.unwant(&(*s, c));
            self.rows.remove(&(*s, c));
        }
    }

}

impl Engine {

    /// `s`'s scope, while read here: its thing, the things of its scope, and the authors this
    /// node writes as (its account, itself, the link key of a link it follows: a join,
    /// spec/permissions.md §7).
    fn own_scope(&mut self, s: &Unit) -> Result<Option<Scope>> {
        let things = self.read_things_of(s)?;
        if things.is_empty() {
            return Ok(None);
        }
        let members = match s.is_kept() {
            true => (*self.sync_unit(&s.tid)?).clone(),
            false => BTreeSet::from([s.tid]),
        };
        let links = self.core.followed_links.all().values().filter_map(|l| *l);
        let authors = std::iter::once(self.core.tid()).chain(links).collect();
        Ok(Some(Scope { things: things.into_iter().collect(), members, authors }))
    }

    /// Whether `c` is an own commit with a body under `s` (spec/sync-status.md §2): written here
    /// on a thing of `s`'s sync unit by one of its authors, or a self-removal sync waits on
    /// (`waiting_removals`, a sibling's among them), and with a body under `s`.
    fn own_under(&mut self, s: &Unit, c: &CommitId) -> Result<bool> {
        let waits = self.core.ix.held_wait.contains(c);
        if !self.read_things_of(s)?.is_empty() {
            let ctx = self.body_ctx(s)?;
            // an author asked per key: one link followed or let go moves only its key's commits
            let own = waits || {
                let core = &self.core;
                core.ix.commits.get(c).is_some_and(|m| {
                    let a = &m.view.signer;
                    m.origin == crate::events::Origin::Local && (core.tid() == *a || core.followed_links.is_key(a)) && m.view.aspects.iter().any(|x| ctx.holds(core, &x.tid))
                })
            };
            if own && !self.commit_bodies_under(&ctx, c)?.is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The commits on `x` by `authors`.
    fn authored_on(&self, x: &Tid, authors: &BTreeSet<Tid>) -> Vec<CommitId> {
        authors.iter().flat_map(|a| self.core.ix.by_thing.get(&(*x, *a)).into_iter().flatten().copied()).collect()
    }

    /// Brings the own commits of each followed unit up to date: work in proportion to the
    /// commits added, the things entering a sync unit and the candidates whose reads moved.
    pub fn follow_own(&mut self) -> Result<()> {
        let o = &self.core.own_commits;
        if o.quiet.holds(o.scope.idle() && o.pairs.idle()) {
            return Ok(());
        }
        let _u = Unrecorded::start();
        let from = Quiet::begin();
        let mut o = std::mem::take(&mut self.core.own_commits);
        let r = self.follow_own_in(&mut o);
        o.quiet.ended(from, r.is_ok());
        self.core.own_commits = o;
        r
    }

    fn follow_own_in(&mut self, o: &mut OwnCommits) -> Result<()> {
        // scopes: a unit followed afresh, its scope moved, or written as other authors, finds
        // its candidates in its scope whole
        for s in o.scope.due() {
            let Some((_, now)) = o.scope.try_settle(&s, || self.own_scope(&s))? else { continue };
            let Some(now) = now else {
                // read here no more: nothing of it is kept
                o.unfollow(&s);
                continue;
            };
            let was = o.candidates.get(&s).and_then(|x| x.0.clone());
            let mut found: Vec<CommitId> = Vec::new();
            if was.as_ref() != Some(&now) {
                for x in &now.members {
                    found.extend(self.authored_on(x, &now.authors));
                }
            }
            if was.is_none() {
                found.extend(self.core.ix.held_wait.iter().copied());
            }
            o.index(&s, was.as_ref(), Some(&now));
            o.candidates.entry(s).or_default().0 = Some(now);
            for c in found {
                o.want(s, c);
            }
        }
        // commits held and removals waiting since: candidates of each unit whose sync unit
        // holds one of their things
        let (held, waits) = o.feeds.as_mut().map(|(h, w)| (h.added(), w.added())).unwrap_or_default();
        for c in held {
            let things: BTreeSet<Tid> = self.core.ix.commits.get(&c).map(|m| m.view.aspects.iter().map(|a| a.tid).collect()).unwrap_or_default();
            let units: BTreeSet<Unit> = things.iter().flat_map(|x| o.by_member.get(x).into_iter().flatten().copied()).collect();
            for s in units {
                o.want(s, c);
            }
        }
        if !waits.is_empty() {
            let ids: Vec<Unit> = o.candidates.iter().filter(|(_, (sc, _))| sc.is_some()).map(|(s, _)| *s).collect();
            for c in waits {
                for s in &ids {
                    o.want(*s, c);
                }
            }
        }
        for (s, c) in o.pairs.due() {
            let Some((was, now)) = o.pairs.try_settle(&(s, c), || self.own_under(&s, &c))? else { continue };
            if now || was.is_some() {
                o.set(&s, &c, now);
            }
            // gone: a copy held again comes through the feed
            if !now && !self.core.ix.commits.contains_key(&c) && !self.core.ix.held_wait.contains(&c) {
                o.pairs.unwant(&(s, c));
                if let Some((_, cs)) = o.candidates.get_mut(&s) {
                    cs.remove(&c);
                }
            }
        }
        Ok(())
    }

    /// This node's commits and the own self-removals sync waits on with a body under `s`
    /// (spec/sync-status.md §2, `own_under`): its pairs, followed from its first ask, moved by
    /// `follow_own` (here and at `Engine::follow`).
    pub fn own_commits(&mut self, s: &Unit) -> Result<Arc<BTreeSet<CommitId>>> {
        {
            let o = &mut self.core.own_commits;
            if o.feeds.is_none() {
                o.feeds = Some((self.core.ix.commits.feed(), self.core.ix.held_wait.feed()));
            }
            if !o.candidates.contains_key(s) {
                o.candidates.insert(*s, (None, BTreeSet::new()));
                o.scope.want(*s);
            }
        }
        self.follow_own()?;
        let lo = (*s, CommitId([0; 32]));
        Ok(Arc::new(self.core.own_commits.rows.range(lo..=(*s, CommitId([0xff; 32]))).map(|x| x.1).collect()))
    }

    /// Whether `c` is among `own_commits(s)` as last followed: a read of that pair alone.
    pub fn own_has(&self, s: &Unit, c: &CommitId) -> bool {
        self.core.own_commits.rows.contains(&(*s, *c))
    }

    /// Cursors over the (unit, own commit) pairs that come and go from now on (`own_commits`'
    /// rows, moved by `follow_own`): a reader follows each own commit by itself.
    pub fn own_feed(&self) -> OwnFeed {
        let r = &self.core.own_commits.rows;
        (r.feed(), r.removals())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    
    
    
    

}
