//! Losing read on a thing (spec/keys.md §12): its keys and content go, but for the read-only copy a way
//! that says retain keeps (§13). Whether a thing is lost is judged from what is held; when the loss is
//! acted on is sync's to say, which knows the passes (`Engine::lost`, `Engine::lose`).

use super::Opened;
use crate::engine::facts::Fact;
use crate::engine::maps::JMap;
use crate::engine::{Engine, State, Tx};
use crate::error::Result;
use osis_base::{ActorId, Tid, KeyId, Role};
use crate::engine::Point;
use osis_perm::{Key, Side};
use std::collections::{BTreeMap, BTreeSet};

/// The read-only copies, each with the actors it hangs on.
pub struct Retained(());

impl Fact for Retained {
    const PREFIX: &'static [u8] = b"K/";
    type Map = JMap<Tid, BTreeSet<ActorId>>;
    type By = ();
}

/// A loss of read on a thing whose keys or content this node still holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loss {
    /// Dropped once every pass of its units under way, or begun since, has ended.
    Ended,
    /// By its own self-revoke, not yet out: what it holds and shares stays until it is.
    Leaving,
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
        crate::keys::seeds::role_as(self, &self.node_actors(), a, if self.fork_pending(a) { Side::May } else { Side::Own })
    }

    /// The loss of read on `a`, while this node holds keys or content of it.
    pub(crate) fn loss(&self, a: &Tid) -> Option<Loss> {
        let holds = self.opened(a).next().is_some() || crate::retention::needed::holds_content(self, a) && !self.ix.kept.contains_key(a);
        if !holds || *a == self.root() || self.created(a).is_none() || self.role_given(a) >= Some(Role::Read) {
            return None;
        }
        let waits: BTreeSet<Tid> = self.ix.held_wait.iter().filter_map(|c| self.ix.held.grants(c)).map(|g| g.on).collect();
        if !waits.is_empty() && !waits.is_disjoint(&self.reaching(a)) {
            return Some(Loss::Leaving);
        }
        Some(Loss::Ended)
    }

    /// Whether this node lost `a` by its own act alone: every grant that gave it a role there, of itself or
    /// of an actor it administers, last changed by a self-revoke. One another ended makes the loss
    /// another's, though the node left by another way itself first.
    fn left_itself(&self, a: &Tid) -> bool {
        let administers = |x: &ActorId| *x == self.me() || self.things_of(x).iter().any(|t| self.role_here(t) == Some(Role::Admin));
        let (mut seen, mut go, mut left) = (BTreeSet::from([*a]), vec![*a], false);
        while let Some(x) = go.pop() {
            for h in self.ix.held.actors_of(&x) {
                if !administers(h) {
                    go.extend(self.things_of(h).into_iter().filter(|t| seen.insert(*t)));
                } else if let Some((w, _)) = self.perm().on(&x).last(h, &x, None) {
                    if !crate::waits::held::self_revokes(self, &w.0, |m, on| m == h && *on == x) {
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
        let (mut seen, mut go) = (BTreeSet::from([*a]), vec![*a]);
        while let Some(x) = go.pop() {
            for h in self.ix.held.actors_of(&x) {
                go.extend(self.things_of(h).into_iter().filter(|t| seen.insert(*t)));
            }
        }
        seen
    }

    /// Whether this node is `m`, by the grants.
    pub(crate) fn has(&self, m: &ActorId) -> bool {
        self.node_actors().contains_key(m)
    }

    /// The ways to `a` that its grants show.
    fn ways(&self, a: &Tid) -> BTreeMap<ActorId, Way> {
        let perm = self.perm().on(a);
        let way = |m: &ActorId| {
            if self.role_now(m, a) >= Some(Role::Read) {
                return Some(Way { retains: true, end: None });
            }
            let (w, _) = perm.last(m, a, None)?;
            let read = perm.values(m, a, Some(&perm.key(&w)?), Side::Own).iter().any(|g| g.role >= Role::Read);
            let v = &self.ix.commits.get(&w.0).filter(|_| read)?.view;
            Some(Way { retains: v.retains.contains(m), end: Some(Point { ts: v.ts, author: v.by.actor, commit: w.0 }) })
        };
        self.ix.held.actors_of(a).filter_map(|m| Some((*m, way(m)?))).collect()
    }

    /// The copies to keep of the things in `of`, each with the actors it hangs on (spec/keys.md §13): an
    /// actor this node has, or retains a copy of, whose way to the thing stands or ended saying
    /// retain, read through just before. The least such set, so copies never keep each other.
    ///
    /// An actor lost too, and not acted on yet, is judged with them: whichever goes first, the copies are the same.
    fn copies(&self, of: &BTreeSet<Tid>) -> BTreeMap<Tid, BTreeSet<ActorId>> {
        let mut ways: BTreeMap<Tid, BTreeMap<ActorId, Way>> = BTreeMap::new();
        let mut go: Vec<Tid> = of.iter().copied().collect();
        while let Some(a) = go.pop() {
            if let std::collections::btree_map::Entry::Vacant(e) = ways.entry(a) {
                let to = e.insert(self.ways(&a));
                go.extend(to.keys().flat_map(|m| self.things_of(m)).filter(|t| self.ix.kept.contains_key(t) || self.loss(t).is_some()));
            }
        }
        let read_then = |m: &ActorId, end: Option<Point>| {
            let Some(p) = end.filter(|_| *m != self.me()) else { return true };
            let at = Key { ts: p.ts, author: p.author, commit: p.commit, part: 0 };
            let me = self.node_actors();
            self.things_of(m).iter().any(|t| self.perm().on(t).ever_granted(t).iter().any(|x| me.contains_key(x) && self.perm().role(x, t, Some(&at), Side::Own) >= Some(Role::Read)))
        };
        let mut kept: BTreeMap<Tid, BTreeSet<ActorId>> = BTreeMap::new();
        loop {
            let mut grew = false;
            for (a, ways) in &ways {
                let has = |m: &ActorId| self.has(m) || self.things_of(m).iter().any(|t| kept.contains_key(t));
                let via: BTreeSet<ActorId> = ways.iter().filter(|(m, w)| w.retains && has(m) && read_then(m, w.end)).map(|x| *x.0).collect();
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

    /// Whether a client of this node, `who`, reads the copy of `t` held here: it is, or reads, an actor
    /// the copy hangs on.
    pub(crate) fn copy_readable_by(&self, who: &ActorId, t: &Tid) -> bool {
        self.ix.kept.get(t).into_iter().flatten().any(|m| m == who || self.things_of(m).iter().any(|a| self.client_reads(who, a)))
    }
}

/// The copies held that nothing holds any more: no strong names them, of a thing the node reads or of a copy so held
/// (spec/keys.md §13).
///
/// Invariant: a copy cannot be had again, so none goes while what may hold it is not known: a thing pending on a fork, whose
/// side may yet be the node's own, or one whose loss is not acted on, which may leave a copy that holds it.
fn unheld(tx: &mut Tx<'_>) -> Result<Vec<Tid>> {
    let kept: BTreeSet<Tid> = tx.core.ix.kept.keys().copied().collect();
    if kept.is_empty() {
        return Ok(Vec::new());
    }
    let st = &*tx.core;
    if st.perm().pending().iter().any(|t| st.ix.closure.kept(t) && st.fork_pending(t)) || st.ix.opened.keys().any(|k| st.loss(&k.0).is_some()) {
        return Ok(Vec::new());
    }
    let mut held: BTreeSet<Tid> = kept.iter().filter(|t| tx.core.ix.closure.reaches(t)).copied().collect();
    let mut go: Vec<Tid> = held.iter().copied().collect();
    while held.len() < kept.len()
        && let Some(x) = go.pop()
    {
        let more: Vec<Tid> = crate::closure::strongs_of(tx, &x)?.into_iter().filter(|t| kept.contains(t) && !held.contains(t)).collect();
        held.extend(more.iter().copied());
        go.extend(more);
    }
    Ok(kept.difference(&held).copied().collect())
}

/// Every secret held of `a`'s keys goes.
pub(crate) fn drop_secrets(tx: &mut Tx<'_>, a: &Tid) {
    let keys: Vec<KeyId> = tx.core.opened(a).map(|x| x.0).collect();
    for k in keys {
        tx.core.ix.opened.take(Opened(()), &(*a, k));
    }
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
    // whom it acts as through none left
    let actors: Vec<ActorId> = lost.iter().flat_map(|a| tx.core.actors_of(a)).filter(|f| !tx.core.has(f)).collect();
    actors.iter().for_each(|f| super::seeds::drop_seeds(tx, f));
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
    /// The loss of read on `a`, if this node has one to act on.
    pub fn lost(&self, a: &Tid) -> Option<Loss> {
        self.judged(|st| st.loss(a))
    }

    /// Acts on the losses among `things`: what sync does once their passes have ended.
    pub fn lose(&mut self, things: &[Tid]) -> Result<Vec<Tid>> {
        self.run(|tx| {
            let lost: Vec<Tid> = things.iter().filter(|a| tx.core.loss(a).is_some()).copied().collect();
            if !lost.is_empty() || tx.core.copies_moved() {
                drop_things(tx, &lost, &[])?;
            }
            // a copy just made holds what it names
            let erase = unheld(tx)?;
            if !erase.is_empty() {
                drop_things(tx, &[], &erase)?;
            }
            Ok(lost)
        })
    }

    /// The things this node holds keys of.
    pub fn keyed_things(&self) -> BTreeSet<Tid> {
        self.core.ix.opened.keys().map(|k| k.0).collect()
    }

    /// Whether the read-only copies held are not those their ways keep now and something holds: `lose` brings them in line.
    pub fn copies_due(&mut self) -> Result<bool> {
        Ok(self.judged(|st| st.copies_moved()) || !self.read(unheld)?.is_empty())
    }

    /// For a node with no sync: acts on every loss that waits for no write of its own.
    pub fn role_duties(&mut self) -> Result<Vec<Tid>> {
        let due: Vec<Tid> = self.keyed_things().into_iter().filter(|a| self.lost(a) == Some(Loss::Ended)).collect();
        self.lose(&due)
    }

    /// The read-only copies held.
    pub fn kept_copies(&self) -> Vec<Tid> {
        self.judged(|st| st.ix.kept.keys().copied().collect())
    }
}
