//! Losing read on a thing (spec/keys.md §12): its keys and content go, but for the read-only copy a way
//! that says retain keeps (§13). Whether a thing is lost is judged from what is held; when the loss is
//! acted on is sync's to say, which knows the passes (`Engine::lost`, `Engine::lose`).

use super::Opened;
use crate::engine::facts::Fact;
use crate::engine::maps::JMap;
use crate::engine::{Engine, State, Tx};
use crate::error::Result;
use osis_base::{Actor, KeyId, Role, Tid};
use osis_perm::{At, Point};
use std::collections::{BTreeMap, BTreeSet};

/// How long a thing lost by an `until` passing alone waits to hear its units out before it is dropped
/// anyway (spec/keys.md §12 By an `until`).
pub const LOST_HEARD_WAIT_MS: u64 = osis_base::format::ROLE_KEEP_MS;

/// The things lost by an `until` passing alone, each with when this node found it (wall ms).
pub struct Timed(());

impl Fact for Timed {
    const PREFIX: &'static [u8] = b"T/";
    type Map = JMap<Tid, u64>;
    type By = ();
}

/// The read-only copies, each with the actors it hangs on.
pub struct Retained(());

impl Fact for Retained {
    const PREFIX: &'static [u8] = b"K/";
    type Map = JMap<Tid, BTreeSet<Actor>>;
    type By = ();
}

/// A loss of read on a thing whose keys or content this node still holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loss {
    /// Dropped once every pass of its units under way, or begun since, has ended.
    Ended,
    /// By its own self-removal, not yet out: what it holds and shares stays until it is.
    Leaving,
    /// By an `until` passing alone: a renewal may yet come, until this time at the latest.
    Timed(osis_base::Time),
}

/// One way to a thing (spec/keys.md §13).
struct Way {
    /// It still stands, or ended saying retain.
    retains: bool,
    /// The write that ended it: the node must have read through the actor just before.
    end: Option<Point>,
}

impl State {
    /// The node's role on `a` by the grants held, whether or not they count for it: a thing let go
    /// loses no role, its release drops it.
    fn role_given(&self, a: &Tid) -> Option<Role> {
        let roles = self.roles_in(self.timelines(), a);
        let own = self.key_actors().map(|k| Actor::Key(k.id()));
        let role = own.chain([Actor::PUBLIC]).filter_map(|x| roles.get(&x).copied()).max();
        if self.fork_pending(a) { role.max(self.side_role(a)) } else { role }
    }

    /// The loss of read on `a`, while this node holds keys or content of it.
    pub(crate) fn loss(&self, a: &Tid) -> Option<Loss> {
        let holds = self.opened(a).next().is_some() || crate::retention::needed::holds_content(self, a) && !self.ix.kept.contains_key(a);
        if !holds || *a == self.tid() || self.created(a).is_none() || self.role_given(a) >= Some(Role::Read) {
            return None;
        }
        if self.reaching(a).iter().any(|x| self.ix.held_wait.iter().any(|c| self.ix.held.grant_commit(c).is_some_and(|r| r.ops.iter().any(|o| o.target == *x)))) {
            return Some(Loss::Leaving);
        }
        // every `until` disregarded and every finalize undone, some role stands
        let by_time = self.timelines().get(a).is_some_and(|tl| self.key_actors().any(|k| tl.role_unfinalized(&Actor::Key(k.id()), a, osis_base::Ts::default()) >= Some(Role::Read)));
        match by_time {
            true => Some(Loss::Timed(osis_base::Time(self.ix.timed_lost.get(a).copied().unwrap_or(self.time.now()).saturating_add(LOST_HEARD_WAIT_MS)))),
            false => Some(Loss::Ended),
        }
    }

    /// Whether this node lost `a` by its own act alone: every grant that gave it a role there, of itself or
    /// of an actor it administers, last changed by a self-removal. One another ended makes the loss
    /// another's, though the node left by another way itself first.
    fn left_itself(&self, a: &Tid) -> bool {
        let administers = |x: &Actor| self.acts_as(x) || x.thing().is_some_and(|t| self.own_role(&t) == Some(Role::Admin));
        let (mut seen, mut go, mut left) = (BTreeSet::from([*a]), vec![*a], false);
        while let Some(x) = go.pop() {
            go.extend(self.mint_admin(&x).filter(|m| !administers(&Actor::Thing(*m)) && seen.insert(*m)));
            let Some(tl) = self.timelines().get(&x) else { continue };
            for h in self.ix.held.actors_of(&x) {
                if !administers(h) {
                    go.extend(h.thing().filter(|t| !t.is_public() && seen.insert(*t)));
                } else if let Some((w, _)) = tl.paths().last(h, &x) {
                    if !crate::waits::held::self_removes(self, &w.0, |m, on| m == h && *on == x) {
                        return false;
                    }
                    left = true;
                }
            }
        }
        left
    }

    /// `a` and every thing a role on it comes through, by any grant ever held there.
    fn reaching(&self, a: &Tid) -> BTreeSet<Tid> {
        self.ix.held.upstream(Actor::Thing(*a)).iter().filter_map(Actor::thing).collect()
    }

    /// Whether this node acts as `m`, or reads the thing it is.
    pub(crate) fn has(&self, m: &Actor) -> bool {
        *m == Actor::PUBLIC || self.acts_as(m) || m.thing().is_some_and(|t| self.role_given(&t) >= Some(Role::Read))
    }

    /// The ways to `a` the timeline shows.
    fn ways(&self, a: &Tid) -> BTreeMap<Actor, Way> {
        let ts = crate::flows::ts_at(self.time.now());
        let mut out = BTreeMap::new();
        let Some(on) = self.timelines().on(a) else { return out };
        out.extend(on.actors_gone(ts).into_iter().filter(|(_, (_, _, r))| *r >= Role::Read).map(|(m, (retains, end, _))| (m, Way { retains, end })));
        out.extend(on.roster(At::now(ts)).into_iter().filter(|(_, g)| g.role >= Role::Read).map(|(m, _)| (m, Way { retains: true, end: None })));
        out
    }

    /// The copies to keep of the things in `of`, each with the actors it hangs on (spec/keys.md §13): an
    /// actor this node has, or retains a copy of, whose way to the thing stands or ended saying
    /// retain, read through just before. The least such set, so copies never keep each other.
    ///
    /// An actor lost too, and not acted on yet, is judged with them: whichever goes first, the copies are the same.
    fn copies(&self, of: &BTreeSet<Tid>) -> BTreeMap<Tid, BTreeSet<Actor>> {
        let mut ways: BTreeMap<Tid, BTreeMap<Actor, Way>> = BTreeMap::new();
        let mut go: Vec<Tid> = of.iter().copied().collect();
        while let Some(a) = go.pop() {
            if let std::collections::btree_map::Entry::Vacant(e) = ways.entry(a) {
                let to = e.insert(self.ways(&a));
                go.extend(to.keys().filter_map(Actor::thing).filter(|m| self.ix.kept.contains_key(m) || self.loss(m).is_some()));
            }
        }
        let read_then = |m: &Actor, end: Option<Point>| {
            let (Some(p), Some(t)) = (end, m.thing()) else { return true };
            self.acts_as(m) || self.timelines().on(&t).is_some() && self.key_actors().any(|k| self.timelines().role(&Actor::Key(k.id()), &t, At::before(p)) >= Some(Role::Read))
        };
        let mut kept: BTreeMap<Tid, BTreeSet<Actor>> = BTreeMap::new();
        loop {
            let mut grew = false;
            for (a, ways) in &ways {
                let has = |m: &Actor| self.has(m) || m.thing().is_some_and(|t| kept.contains_key(&t));
                let via: BTreeSet<Actor> = ways.iter().filter(|(m, w)| w.retains && has(m) && read_then(m, w.end)).map(|x| *x.0).collect();
                if !via.is_empty() && kept.get(a) != Some(&via) {
                    kept.insert(*a, via);
                    grew = true;
                }
            }
            if !grew {
                kept.retain(|a, _| of.contains(a));
                return kept;
            }
        }
    }

    /// Whether the copies held are not those their ways now keep.
    fn copies_moved(&self) -> bool {
        let held: BTreeSet<Tid> = self.ix.kept.keys().copied().collect();
        !held.is_empty() && self.copies(&held) != self.ix.kept.iter().map(|(a, v)| (*a, v.clone())).collect()
    }

    /// Whether a client of this node, `thing`, reads the copy of `t` held here: it is, or reads, an actor
    /// the copy hangs on.
    pub(crate) fn copy_readable_by(&self, thing: &Tid, t: &Tid) -> bool {
        self.ix.kept.get(t).into_iter().flatten().any(|m| m.thing() == Some(*thing) || m.thing().is_some_and(|m| self.keys_open(thing, &m)))
    }
}

/// Every secret held of `a`'s keys goes.
pub(crate) fn drop_secrets(tx: &mut Tx<'_>, a: &Tid) {
    let keys: Vec<KeyId> = tx.core.opened(a).map(|x| x.0).collect();
    for k in keys {
        tx.core.ix.opened.take(Opened(()), &(*a, k));
    }
    tx.core.ix.timed_lost.take(Timed(()), a);
}

/// Drops the keys and content of `lost`, keeping the copies their ways keep, and erases each copy held
/// that none keeps now, or that is in `erase`. In the caller's transaction.
pub(crate) fn drop_things(tx: &mut Tx<'_>, lost: &[Tid], erase: &[Tid]) -> Result<()> {
    let was: BTreeSet<Tid> = tx.core.ix.kept.keys().copied().collect();
    // read again: the thing is held as before, and is no copy
    let again: BTreeSet<Tid> = was.iter().filter(|a| tx.core.role_given(a) >= Some(Role::Read) && tx.core.holds_key(a)).copied().collect();
    let of: BTreeSet<Tid> = was.iter().filter(|a| !again.contains(*a) && !erase.contains(a)).chain(lost).copied().collect();
    let kept = tx.core.copies(&of);
    for a in was.iter().filter(|a| !kept.contains_key(*a)) {
        tx.core.ix.kept.take(Retained(()), a);
    }
    for (a, via) in &kept {
        tx.core.ix.kept.put(Retained(()), *a, via.clone());
    }
    for a in lost {
        drop_secrets(tx, a);
        let say = if kept.contains_key(a) { "lost read access: its keys dropped, a read-only copy kept" } else { "lost read access: its keys and content dropped" };
        // by its own leave: the user's act, told nothing
        if !tx.core.left_itself(a) {
            tx.core.events.notify(crate::Note::lost_access(*a, say), tx.core.mono);
        }
    }
    let gone: BTreeSet<Tid> = lost.iter().copied().chain(was.into_iter().filter(|a| !kept.contains_key(a) && !again.contains(a))).collect();
    crate::retention::forget::forget(tx, crate::retention::forget::Scope::Lost(&gone))?;
    // kept in a blind store now: its kept unit is fetched as a store takes it
    for a in lost.iter().filter(|a| tx.core.ix.closure.kept(a)).copied().collect::<Vec<_>>() {
        crate::flows::pull_anew(tx, &a)?;
    }
    Ok(())
}

impl Engine {
    /// The loss of read on `a`, if this node has one to act on. Noted by when it was found, for one by an
    /// `until`.
    pub fn lost(&mut self, a: &Tid) -> Result<Option<Loss>> {
        let a = *a;
        let loss = self.judged(|st| st.loss(&a));
        let timed = matches!(loss, Some(Loss::Timed(_)));
        if timed != self.core.ix.timed_lost.contains_key(&a) {
            self.run(|tx| {
                let now = tx.core.now().0;
                match timed {
                    true => drop(tx.core.ix.timed_lost.put(Timed(()), a, now)),
                    false => drop(tx.core.ix.timed_lost.take(Timed(()), &a)),
                }
                Ok(())
            })?;
        }
        Ok(loss)
    }

    /// Acts on the losses among `things`: what sync does once their passes have ended.
    pub fn lose(&mut self, things: &[Tid]) -> Result<Vec<Tid>> {
        self.run(|tx| {
            let lost: Vec<Tid> = things.iter().filter(|a| tx.core.loss(a).is_some()).copied().collect();
            if !lost.is_empty() || tx.core.copies_moved() {
                drop_things(tx, &lost, &[])?;
            }
            Ok(lost)
        })
    }

    /// The things this node holds keys of.
    pub fn keyed_things(&self) -> BTreeSet<Tid> {
        self.core.ix.opened.keys().map(|k| k.0).collect()
    }

    /// Whether the read-only copies held are not those their ways keep now: `lose` brings them in line.
    pub fn copies_due(&self) -> bool {
        self.judged(|st| st.copies_moved())
    }

    /// For a node with no sync: acts on every loss that waits for no write of its own and no renewal.
    pub fn role_duties(&mut self) -> Result<Vec<Tid>> {
        let held: BTreeSet<Tid> = self.core.ix.opened.keys().map(|k| k.0).collect();
        let mut due = Vec::new();
        for a in held {
            let now = self.wall();
            match self.lost(&a)? {
                Some(Loss::Ended) => due.push(a),
                Some(Loss::Timed(t)) if t <= now => due.push(a),
                _ => {}
            }
        }
        self.lose(&due)
    }

    /// The read-only copies held.
    pub fn kept_copies(&self) -> Vec<Tid> {
        self.judged(|st| st.ix.kept.keys().copied().collect())
    }

    /// The user drops these copies.
    pub fn erase_copies(&mut self, copies: &[Tid]) -> Result<()> {
        self.run(|tx| drop_things(tx, &[], copies))
    }
}
