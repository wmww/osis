//! What a peer is by the key actors it proved (spec/sync-opens.md §2-§3).
//!
//! Invariant: a proof says who signs and nothing more. What it gives is read here alone, from the grants held, in one
//! reading at a time: a role on a thing in the one asked (`State::role_in`), or whom the peer counts as in this node's
//! own (`State::counts_here`, by `By::Actor`).

use super::peers::{By, Reading, Roles};
use crate::engine::State;
use osis_base::{Actor, KeyActorId, Role, Tid};
use std::collections::{BTreeMap, BTreeSet};

/// The key actors a peer proved on a connection, its signatures checked.
pub type Proved = BTreeSet<KeyActorId>;

impl State {
    /// The role on `t` in reading `r` of a peer counting there as `counts` (`counts_as`).
    pub(super) fn role_in(&self, r: &Reading<'_>, t: &Tid, counts: &BTreeMap<Actor, Role>) -> Option<Role> {
        counts.iter().filter_map(|(a, most)| self.grant_in(r, t, a).map(|g| g.role.min(*most))).max()
    }

    /// Whom a peer that proved `p` counts as in this node's own reading, each with the most it gets by one.
    pub(super) fn counts_here(&self, p: &Proved) -> Roles {
        self.counts_as(&Reading::Own, p).into_iter().map(|(a, r)| (By::Actor(a), r)).collect()
    }

    /// The actors through which a peer that proved `p` has a role in reading `r`, each with its effective role there
    /// (spec/permissions.md §1.7), itself and the public first: the walk along the grants held, up from those.
    pub(super) fn counts_as(&self, r: &Reading<'_>, p: &Proved) -> BTreeMap<Actor, Role> {
        let mut out: BTreeMap<Actor, Role> = p.iter().map(|k| Actor::Key(*k)).chain([Actor::PUBLIC]).map(|a| (a, Role::Admin)).collect();
        let mut go: Vec<Actor> = out.keys().copied().collect();
        while let Some(a) = go.pop() {
            let Some(most) = out.get(&a).copied() else { continue };
            for m in self.ix.held.named_on(a).copied().collect::<BTreeSet<Tid>>() {
                let on = Actor::Thing(m);
                if !self.was_actor(&m) {
                    continue;
                }
                let Some(role) = self.grant_in(r, &m, &a).map(|g| g.role.min(most)) else { continue };
                // again where a better way comes: each time it rises, so at most once per role
                if out.get(&on).is_none_or(|had| *had < role) {
                    out.insert(on, role);
                    go.push(on);
                }
            }
        }
        out
    }
}
