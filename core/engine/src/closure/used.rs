//! What a thing shows of the actors used on it (spec/sync-judgement.md §2 Logs, Used), and the statements this
//! node owes so that it shows its own (Statement).
//!
//! Invariant: every answer comes of role commits that a path giving a role signed, as this node reads them: no
//! grant, name or claim of another's enters it, so whoever administers a thing learns nothing of an actor by
//! granting it a role there, and one removed from an actor nothing past its removal.

use crate::engine::write::Mutation;
use crate::engine::{Meta, State, Tx};
use crate::error::Result;
use crate::flows::ts_at;
use crate::keys::read::sure;
use osis_base::format::PathMarks;
use osis_base::memo::{Cutoff, Verdicts};
use osis_base::{Actor, CommitId, Role, Tid};
use osis_commit::Path;
use osis_perm::Need;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The time over which the members of an actor spread the statement each could write, so that the first one
/// written reaches the rest (class M, notes/arbitrary-values.md: a little extra work). At 0 every member writes
/// one at once; at infinity none does, and the thing's holders hear nothing of the actor.
pub const STATEMENT_SPREAD_MS: u64 = 10_000;

/// The table of the statements owed, per thing held.
pub(crate) type Table = Verdicts<Tid, Option<Path>>;

impl State {
    /// Whether `actor`'s grant on `thing` gives a role now.
    fn hop_gives(&self, hop: &(Actor, Tid)) -> bool {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.hops, hop, |s, h| Ok(s.read_hop(h))))
    }

    pub(crate) fn read_hop(&self, (actor, thing): &(Actor, Tid)) -> bool {
        match self.timelines().on(thing) {
            Some(_) => self.grant_now(thing, actor).is_some(),
            None => self.exists(thing) && self.created(thing).is_some_and(|r| r.actor() == *actor),
        }
    }

    /// The grants that the path role commit `m` states to `t` rests on, its key's first.
    fn hops_stated(&self, m: &Meta, t: &Tid) -> Option<Vec<(Actor, Tid)>> {
        let (along, marks, _) = crate::apply::validity::stated(&m.header, &m.view, t)?;
        self.timelines().path_hops(crate::apply::validity::signing_key(self, &m.view), m.header.author, &along, marks, *t)
    }

    /// Whether `hops`, a path to `t`, give a role there now, as this node or a side of a fork it holds reads them:
    /// a blind store serves every side, and a reader may take another.
    fn path_gives(&self, t: &Tid, hops: &[(Actor, Tid)]) -> bool {
        !hops.is_empty() && (hops.iter().all(|h| self.hop_gives(h)) || self.side_gives(t, hops))
    }

    /// The actors `t` itself shows used: the things on its record chain, and whom each path that a role commit of
    /// it states, and that gives a role on it now, runs through. With whether its log shows it too.
    pub(crate) fn uses(&self, t: &Tid) -> Arc<BTreeMap<Actor, bool>> {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.uses, t, |s, t| Ok(Arc::new(s.read_uses(t)))))
    }

    pub(crate) fn read_uses(&self, t: &Tid) -> BTreeMap<Actor, bool> {
        osis_base::costs::count("used: things judged", 1);
        // many are signed along one path
        let mut paths: BTreeMap<Vec<(Actor, Tid)>, bool> = BTreeMap::new();
        for (c, m) in self.role_commits(t) {
            if let Some(p) = self.hops_stated(m, t) {
                *paths.entry(p).or_default() |= !self.unlogged(&c);
            }
        }
        let mut out = BTreeMap::new();
        for (p, logged) in paths.into_iter().filter(|(p, _)| self.path_gives(t, p)) {
            p.into_iter().for_each(|h| *out.entry(h.0).or_default() |= logged);
        }
        // and what divides its keys, whose logs tell which count
        let chain = std::iter::successors(self.mint_admin(t), |m| self.mint_admin(m)).map(Actor::Thing);
        out.extend(chain.chain(self.divides(t).iter().copied()).map(|a| (a, true)));
        out.remove(&Actor::Thing(*t));
        out
    }

    /// Whether `t` shows actor `m` used: itself, or by an actor it shows used whose log does.
    ///
    /// Invariant: so a holder of that actor and who follows it read it alike, and who states on an actor that it has it
    /// is shown to the actor's holders and to nobody above.
    pub(crate) fn shows_used(&self, t: &Tid, m: &Tid) -> bool {
        let (mut seen, mut go) = (BTreeSet::from([*t]), vec![*t]);
        while let Some(x) = go.pop() {
            let uses = self.uses(&x);
            let shown = uses.iter().filter(|(_, logged)| x == *t || **logged).filter_map(|(a, _)| a.thing());
            for y in shown {
                if y == *m {
                    return true;
                }
                go.extend(Some(y).filter(|y| seen.insert(*y)));
            }
        }
        false
    }

    /// The role commits of `t` that state a path through `m` that gave a role on it once and gives none now, and the
    /// writes that ended each: none of a path that never gave one. `logged`: as `t`'s log has them alone.
    ///
    /// Invariant: each grant having ended is not enough, they must have stood at once, just before the commit, whatever names it: one out
    /// of `m`, admin of `t`, would state a path through `m` now, and its stamp would let what is shown reach past its
    /// end.
    pub(crate) fn use_ends(&self, t: &Tid, m: &Tid, logged: bool) -> BTreeSet<CommitId> {
        let mut out = BTreeSet::new();
        for ((c, at), p) in self.role_commits(t).filter(|(c, _)| !logged || !self.unlogged(c)).filter_map(|(c, x)| Some(((c, crate::apply::validity::place(&x.header, &c)), self.hops_stated(x, t)?))) {
            if p.iter().any(|h| h.0 == Actor::Thing(*m)) && self.timelines().gave_along(&p, &at) && !self.path_gives(t, &p) {
                let ends: Option<Vec<CommitId>> = p.iter().filter(|h| !self.hop_gives(h)).map(|h| self.hop_end(h)).collect();
                out.extend(ends.into_iter().flat_map(|e| e.into_iter().chain([c])));
            }
        }
        out
    }

    /// The write that ended a grant: on it, or closing its actor. None where none did.
    fn hop_end(&self, (actor, thing): &(Actor, Tid)) -> Option<CommitId> {
        let gone = self.timelines().on(thing)?.actors_gone(ts_at(self.time.now()));
        let closed = |m: Tid| self.role_commits(&m).find(|(_, c)| c.header.role.as_ref().is_some_and(|r| r.closes) && c.gives()).map(|x| x.0);
        gone.get(actor).and_then(|x| x.1).map(|p| p.commit).or_else(|| actor.thing().filter(|m| self.closed(m)).and_then(closed))
    }

    /// The path of the statement this node owes `t`: it has `t` by a grant to itself or to actors it has a role on,
    /// and `t` shows none of them used. Along the shortest path, which no other is part of, so that it shows no
    /// actor the node could have had `t` without.
    ///
    /// Any member's shows an actor used, so each waits its own part of `STATEMENT_SPREAD_MS` from the last role
    /// commit that came of the things on its path; but a node granted the role itself, the only one that can, and
    /// one redeeming `t`, which nobody else has by the actor yet.
    fn statement_owed(&self, t: &Tid) -> Option<Path> {
        osis_base::costs::count("used: duties judged", 1);
        let me = self.tid();
        if *t == me || self.created(t).is_none() {
            return None;
        }
        let mine = |a: &Tid| *a == me || self.role_there(a).is_some();
        let by: Vec<Tid> = self.standing(t).into_iter().filter_map(|(a, _)| a.thing()).filter(|a| !a.is_public() && mine(a)).collect();
        // it can show the keys of no actor it has `t` by, so it signs
        let syncs = !by.is_empty() && by.iter().all(|a| *a != me && self.role_there(a) == Some(Role::Sync));
        if syncs && let Some(path) = self.signature_owed(t, Role::Sync) {
            return Some(path);
        }
        // and its stamps and deletes are judged by what it signed there
        if self.signs_on.contains(t) && let Some(path) = self.signature_owed(t, Role::Write) {
            return Some(path);
        }
        if by.is_empty() || by.iter().any(|a| self.shows_used(t, a)) || self.fork_pending(t) {
            return None;
        }
        let (path, alone) = self.time.at(|now| {
            let Some((things, direct, _)) = self.timelines().path_now(&me, t, Need::Role(Role::Sync), ts_at(now)) else { return (None, None) };
            let alone = things.is_empty() || self.followed.contains(t);
            let due = match alone {
                true => 0,
                false => {
                    let came = things.iter().chain([t]).filter_map(|x| self.role_commits(x).map(|(_, m)| m.received.0).max()).max().unwrap_or(0);
                    // by the actor, not the thing: who is first states all its things together
                    let by = things.last().unwrap_or(t);
                    let h = osis_base::hash::hash(&[me.as_bytes().as_slice(), by.as_bytes()].concat());
                    came.saturating_add(u64::from(u16::from_be_bytes([h[0], h[1]])) * STATEMENT_SPREAD_MS / (u64::from(u16::MAX) + 1))
                }
            };
            if now < due { (None, Some(due)) } else { (Some((Path { purge: 0, things, direct }, alone)), None) }
        })?;
        // a pass under way may bring another's. Read last: passes begin and end with every delivery
        (alone || self.flights.none() || self.complete_pass(t)).then_some(path)
    }

    /// Whether a role commit of this node's own along `path` stands on `t`: what its holders judge that path by.
    fn states_along(&self, t: &Tid, path: &Path) -> bool {
        let along = |m: &Meta| m.header.author == self.tid() && m.gives() && matches!(&m.header.path, osis_commit::Paths::One(p) if p.things == path.things && p.direct == path.direct);
        self.role_commits(t).any(|(_, m)| along(m))
    }

    /// The path of the statement this node owes `t` for what it signs to its holders by `role` there, a proof
    /// (spec/sync-opens.md §2 Signed proof) or a stamp: no role commit of its own along that path stands, and what it
    /// signs rests on nothing else a unit carries.
    fn signature_owed(&self, t: &Tid, role: Role) -> Option<Path> {
        let me = self.tid();
        let (things, direct) = self.time.at(|now| (self.timelines().path_now(&me, t, Need::Role(role), ts_at(now)).map(|x| (x.0, x.1)), None))?;
        let path = Path { purge: 0, things, direct };
        (!path.things.is_empty() && !self.fork_pending(t) && !self.states_along(t, &path)).then_some(path)
    }

    /// This node's own thing's role on actor `a`, whether or not it counts here (`grants_count`).
    pub(super) fn role_there(&self, a: &Tid) -> Option<Role> {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.roles, a, |s, a| Ok(s.read_role_there(a))))
    }

    pub(crate) fn read_role_there(&self, a: &Tid) -> Option<Role> {
        self.role_now(self.tid(), a)
    }

    pub(super) fn has_read(&self, a: &Tid) -> bool {
        self.role_there(a) >= Some(Role::Read)
    }

    fn side_gives(&self, t: &Tid, hops: &[(Actor, Tid)]) -> bool {
        self.side_walks(&self.forks_reaching(t)).iter().any(|w| hops.iter().all(|(a, x)| self.grant_on_side(w, x, a).is_some()))
    }
}

impl crate::Engine {
    /// `signs_as`, for a stamp or a delete about to be signed: a blind store judges it by a role commit of this node's
    /// along the path it states, so one is owed where none stands (spec/sync-judgement.md §2 Statement).
    pub fn signs_for(&mut self, t: &Tid) -> Option<crate::sync::SignsAs> {
        let w = self.signs_as(t)?;
        if !w.by.path.things.is_empty() && !self.core.signs_on.contains(t) {
            self.core.signs_on.insert(*t);
        }
        Some(w)
    }

    /// Whether `t` shows actor `m` used (`State::shows_used`).
    pub fn shows_used(&self, t: &Tid, m: &Tid) -> bool {
        self.judged(|st| st.shows_used(t, m))
    }
}

/// Signs a statement on `t` along `path`.
fn state(tx: &mut Tx<'_>, t: &Tid, path: Path) -> Result<Option<CommitId>> {
    osis_base::costs::count("statements written", 1);
    crate::engine::write::commit_in(tx, Mutation::statement(*t, path))
}

/// Writes the statements owed.
pub(crate) fn settle(tx: &mut Tx<'_>, done: &mut crate::flows::Done) -> Result<()> {
    crate::keys::read::Views::follow_used(&tx.core.st);
    let mut table = tx.core.duties.stated.take().unwrap_or_else(|| {
        let h = tx.core.ix.closure.holding();
        Verdicts::new("used: statements owed", crate::keys::act::STRATUM, h.feed(), h.removals()).with(h.keys().copied())
    });
    let due = table.due(tx, |tx, t| tx.core.ix.closure.holds(t), |tx, t| tx.core.st.statement_owed(t), |_, _, p| p.is_none());
    let owed: Vec<(Tid, Path)> = due.into_iter().filter_map(|t| Some((t, table.verdict(&t)??))).collect();
    tx.core.duties.stated = Some(table);
    for (t, path) in owed {
        // one just written may have shown this one's
        if tx.core.st.statement_owed(&t).is_none() {
            continue;
        }
        match tx.step(crate::engine::Step::Keys, |tx| state(tx, &t, path)) {
            Err(e) if e.is_store() => return Err(e),
            r => done.add(r.ok().flatten()),
        }
    }
    Ok(())
}

/// This node wrote content on `t` along (`things`, `marks`): its holders judge it by the logs of those on the path,
/// so `t` shows each used (spec/sync-judgement.md §2 Statement).
pub(crate) fn wrote(tx: &mut Tx<'_>, t: &Tid, things: Vec<Tid>, marks: PathMarks) -> Result<()> {
    let me = tx.core.tid();
    // nor is there anything to state on what it destroyed
    if *t == me || tx.core.destroyed(t) || things.iter().chain([&me]).all(|x| x == t || tx.core.st.shows_used(t, x)) {
        return Ok(());
    }
    state(tx, t, Path { purge: 0, things, direct: marks }).map(drop)
}
