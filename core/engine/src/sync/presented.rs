//! What a peer gives to show whom it acts as, and what that makes it (spec/sync-opens.md §2-§3).
//!
//! Invariant: what a peer presents is read here alone. A path it signs is its word, and an answer to a challenge
//! shows the keys of one reading, so neither says anything until it is read against the grants of that reading. What
//! comes out names its reading: a role on a thing in the one asked (`State::role_in`), or whom the peer counts as in
//! this node's own (`State::counts_here`, by `By::Actor`).

use super::peers::{By, Reading, Roles, key_mark};
use crate::engine::State;
use osis_base::{Actor, KeyActorId, Role, Tid};
use std::collections::{BTreeMap, BTreeSet};

/// What a peer presented on a connection, its signatures and its answers to challenges checked.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Presented {
    /// Key actors by signature, each with the things it claims: the one it is granted on, then the path.
    signed: BTreeMap<KeyActorId, BTreeSet<Vec<Tid>>>,
    /// Thing actors by key, each with the mark (`key_mark`) of the set of keys it answered with: those of one side
    /// where the actor forks.
    keyed: BTreeMap<Tid, [u8; 32]>,
}

impl Presented {
    pub fn is_empty(&self) -> bool {
        self.signed.is_empty() && self.keyed.is_empty()
    }

    /// It signed as key actor `k`, claiming `claims`.
    pub fn sign(&mut self, k: KeyActorId, claims: Vec<Tid>) {
        self.signed.entry(k).or_default().insert(claims);
    }

    /// It signed anew, as `p`, in place of what it signed before; its answers stand. Whether that moved anything.
    pub fn sign_again(&mut self, p: Presented) -> bool {
        std::mem::replace(&mut self.signed, p.signed.clone()) != p.signed
    }

    /// The actors it signs as: each key actor, and each thing on a path it claims, whose grants on the next its
    /// proof rests on.
    pub fn signed_as(&self) -> BTreeSet<Actor> {
        self.signed.iter().flat_map(|(k, claims)| std::iter::once(Actor::Key(*k)).chain(claims.iter().flatten().map(|t| Actor::Thing(*t)))).collect()
    }

    /// It answered a challenge on actor `m` by the keys of `mark`. Whether that is new.
    pub fn answer(&mut self, m: Tid, mark: [u8; 32]) -> bool {
        self.keyed.insert(m, mark) != Some(mark)
    }

    /// Its answer on `m` stands no more. Whether one did.
    pub fn lapse(&mut self, m: &Tid) -> bool {
        self.keyed.remove(m).is_some()
    }

    /// Tests only: what a fake judges by its own roster: the signed claims, and the marks answered.
    #[doc(hidden)]
    #[allow(clippy::type_complexity)]
    pub fn claims(&self) -> (&BTreeMap<KeyActorId, BTreeSet<Vec<Tid>>>, &BTreeMap<Tid, [u8; 32]>) {
        (&self.signed, &self.keyed)
    }
}

impl State {
    /// The role on `t` in reading `r` of a peer counting there as `counts` (`counts_as`).
    pub(super) fn role_in(&self, r: &Reading<'_>, t: &Tid, counts: &BTreeMap<Actor, Role>) -> Option<Role> {
        counts.iter().filter_map(|(a, most)| self.grant_in(r, t, a).map(|g| g.role.min(*most))).max()
    }

    /// Whom a peer that presented `p` counts as in this node's own reading, each with the most it gets by one.
    pub(super) fn counts_here(&self, p: &Presented) -> Roles {
        self.counts_as(&Reading::Own, p).into_iter().map(|(a, r)| (By::Actor(a), r)).collect()
    }

    /// The actors whose grants count for a peer that proved `p` in reading `r`, each with the most it gets by one
    /// (spec/sync-opens.md §3): those it proved, each actor the roster held here of which gives one of them read,
    /// and, at sync and no more, what it stated a path of sync grants to.
    ///
    /// Invariant: who counts as an actor of read reads what that actor reads, so serving it as that actor gives
    /// it no more than it can open here; and a key of an actor changing takes nothing from a peer it is boxed to.
    /// Invariant: a key proof counts in the reading alone whose keys it showed: a member of one side of a fork is
    /// none of the other.
    /// Invariant: a thing is proven by signature only along grants of sync, whose ends the actors' logs show. One
    /// removed from an actor it read is known to the things above by the actor's new key alone, and would pass by
    /// its signature.
    pub(super) fn counts_as(&self, r: &Reading<'_>, p: &Presented) -> BTreeMap<Actor, Role> {
        let keyed = p.keyed.iter().filter(|(m, mark)| match r {
            _ if self.forks_reaching(m).is_empty() => true,
            Reading::Own => key_mark(self.thing_keys(m).current()) == **mark,
            Reading::Side(w) => key_mark(self.keys_on(w, m).current()) == **mark,
        });
        let shown = p.signed.keys().map(|k| Actor::Key(*k)).chain(keyed.map(|(m, _)| Actor::Thing(*m))).chain([Actor::PUBLIC]);
        let mut out: BTreeMap<Actor, Role> = shown.map(|a| (a, Role::Admin)).collect();
        let mut go: Vec<Actor> = out.keys().copied().collect();
        while let Some(a) = go.pop() {
            let minted = a.thing().into_iter().flat_map(|t| self.ix.held.branches_of(&t).copied().collect::<Vec<_>>());
            let on: BTreeSet<Tid> = match a {
                Actor::Key(_) => self.ix.held.named_on(a).copied().collect(),
                Actor::Thing(_) => self.ix.held.granted_on(a).copied().chain(minted).collect(),
            };
            for m in on {
                if !out.contains_key(&Actor::Thing(m)) && self.knows_actor(&m) && self.is_actor(&m) && self.grant_in(r, &m, &a).is_some_and(|g| g.role >= Role::Read) {
                    out.insert(Actor::Thing(m), Role::Admin);
                    go.push(Actor::Thing(m));
                }
            }
        }
        let read: BTreeSet<Actor> = out.keys().copied().collect();
        for (k, paths) in &p.signed {
            for path in paths {
                let mut from = Actor::Key(*k);
                for x in path {
                    if self.grant_in(r, x, &from).is_some_and(|g| g.role == Role::Sync) {
                        out.entry(Actor::Thing(*x)).or_insert(Role::Sync);
                    } else if !read.contains(&Actor::Thing(*x)) {
                        break;
                    }
                    from = Actor::Thing(*x);
                }
            }
        }
        out
    }
}
