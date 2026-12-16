//! Roles as the node reads them: the records it holds, who it acts as (spec/permissions.md §1.1) and
//! the role that gives it on each thing (spec/sync-set.md §2 The node's role).

use super::held::Walk;
use super::{Core, State};
use osis_base::{Actor, ActorKeys, CreationRecord, KeyActorId, Role, Tid};
use osis_crypto::{KeyActor, Secret32, SigningSecret, dedup_secret};
use std::collections::BTreeMap;
use std::sync::Arc;

impl State {
    pub fn created(&self, tid: &Tid) -> Option<&CreationRecord> {
        self.ix.held.created(tid)
    }

    pub(crate) fn dedup(&self, tid: &Tid) -> Option<Secret32> {
        self.created(tid).map(|r| dedup_secret(r.nonce()))
    }

    /// The mint admin of `tid` where it is a thing (spec/permissions.md §1.3). None for a thing minted
    /// with a key actor or an unknown one.
    pub(crate) fn mint_admin(&self, tid: &Tid) -> Option<Tid> {
        self.created(tid)?.mint_admin()
    }

    // ---- whom the node acts as ----

    /// The key actors the node holds the seeds of: its own, then each link's (spec/links.md §2).
    pub(crate) fn key_actors(&self) -> impl Iterator<Item = &KeyActor> {
        std::iter::once(self.id.actor()).chain(self.link_actors.values().map(|a| &**a))
    }

    /// Whether the node acts as `a` itself: by its key actor, or as its node thing.
    pub(crate) fn acts_as(&self, a: &Actor) -> bool {
        match a {
            Actor::Thing(t) => *t == self.tid(),
            Actor::Key(k) => *k == self.id.actor().id() || self.link_actors.contains_key(k),
        }
    }

    /// Key actor `k`'s public keys: one the node holds, else as a held record or grant names them.
    pub(crate) fn keys_of(&self, k: &KeyActorId) -> Option<&ActorKeys> {
        self.ix.held.actor_keys(k).or_else(|| self.key_actors().find(|a| a.id() == *k).map(KeyActor::keys))
    }

    /// The key the node signs as `thing` by (spec/permissions.md §1.2 Signed as), with the key actor the
    /// header names (`None`: the one `thing`'s record names): the record's where the node holds it,
    /// else the first held one with a grant alive on `thing`. The walk judges what the grant gives.
    pub(crate) fn key_for(&self, thing: &Tid) -> Option<(&SigningSecret, Option<KeyActorId>)> {
        // the node thing signs before any commit carries its record
        if *thing == self.tid() {
            return Some((self.id.actor().sign(), None));
        }
        let record = self.created(thing).and_then(|r| r.key_actor()).map(ActorKeys::id);
        if let Some(a) = self.key_actors().find(|a| Some(a.id()) == record) {
            return Some((a.sign(), None));
        }
        self.key_actors().find(|a| self.grant_now(thing, &Actor::Key(a.id())).is_some()).map(|a| (a.sign(), Some(a.id())))
    }

    // ---- roles ----

    /// Every actor's effective role on `a` now in walk `w` (spec/permissions.md §1.7), read on the memo
    /// clock up to the first `until` they depend on.
    pub(crate) fn roles_in(&self, w: &impl Walk, a: &Tid) -> Arc<BTreeMap<Actor, Role>> {
        self.time.at(|now| {
            let (roles, until) = w.roles_now(a, crate::flows::ts_at(now));
            (roles, until.map(|u| u.0))
        })
    }

    /// Effective role of `who` on `tid` now.
    pub fn role_now(&self, who: impl Into<Actor>, tid: &Tid) -> Option<Role> {
        self.roles_in(self.timelines(), tid).get(&who.into()).copied()
    }

    /// The node's own role on `a` by the grants held: the best of its key actors'.
    pub(crate) fn own_role(&self, a: &Tid) -> Option<Role> {
        let roles = self.roles_in(self.timelines(), a);
        self.key_actors().filter_map(|k| roles.get(&Actor::Key(k.id())).copied()).max()
    }

    /// The node's role on `a` (spec/sync-set.md §2 The node's role), on walk `w` alone: the best its key
    /// actors and the public hold, where `a`'s grants count.
    pub(crate) fn role_here_in(&self, w: &impl Walk, a: &Tid) -> Option<Role> {
        let roles = self.roles_in(w, a);
        let own = self.key_actors().filter_map(|k| roles.get(&Actor::Key(k.id())).copied()).max().filter(|_| self.grants_count(a));
        own.max(roles.get(&Actor::PUBLIC).copied())
    }

    /// The node's role on `a`: by its own reading, and where that gives none, sync where some side's
    /// does, so a node that reads no side keeps serving every one. Of a thing pending on a fork, the
    /// best of every side's: it is kept as in a blind store, with what any side lets the node hold
    /// (spec/validity.md §5.2 Pending).
    pub(crate) fn role_here(&self, a: &Tid) -> Option<Role> {
        let own = self.role_here_in(self.timelines(), a);
        if self.fork_pending(a) {
            return own.max(self.side_role(a));
        }
        own.or_else(|| self.side_role(a).map(|r| r.min(Role::Sync)))
    }

    /// The node's role on `a` as it may use it now: `role_here`'s, at most sync while `a` is pending on a
    /// fork, and at most read where only a link's key actor or the public gives it: the node writes
    /// nothing as either but a join (spec/links.md §2).
    pub(crate) fn node_role(&self, a: &Tid) -> Option<Role> {
        let role = self.role_here(a)?;
        if self.fork_pending(a) {
            return Some(Role::Sync);
        }
        let own = self.role_now(Actor::Key(self.id.actor().id()), a).filter(|_| self.grants_count(a));
        Some(role.min(own.unwrap_or(Role::Read).max(Role::Read)))
    }

    /// Whether the grants the node holds of `a` count for its role: a strong of the node closure names
    /// it, it is leaving, a link or locator being redeemed names it, or the node reads a held thing by it. A grant of any other thing is
    /// held as another's evidence and gives nothing.
    pub(crate) fn grants_count(&self, a: &Tid) -> bool {
        let cl = &self.ix.closure;
        *a == self.tid() || cl.reaches(a) || cl.left_at(a).is_some() || self.followed.contains(a) || self.on_way(a)
    }

    /// Whether `tid` is an actor here (spec/permissions.md §1.1): its `actor.0` is true and it is not
    /// closed.
    pub(crate) fn is_actor(&self, tid: &Tid) -> bool {
        let makes = |c: &osis_base::CommitId| self.ix.said.get(c).is_some_and(|p| p.actor == Some(true)) && self.part_counts(c, tid, "actor.0");
        !self.closed(tid) && self.ix.said.by().get(tid).into_iter().flatten().any(makes)
    }

    /// Whether a closing part the walk applies closes `tid` (spec/permissions.md §1.5), or it was
    /// destroyed.
    pub(crate) fn closed(&self, tid: &Tid) -> bool {
        self.timelines().closed(tid) || self.destroyed(tid)
    }

    // ---- the role a writer may use ----

    /// Whether this node waits for a `retention^.0` setting on `t` while it holds none valid: a held
    /// header lists a valid part there not received yet, and no complete pass of `t`'s units begun
    /// after this node started waiting ended without it (`waits::missing`). What it writes is
    /// written under the setting (spec/history.md §3 The setting, Waiting for it).
    pub(crate) fn awaits_setting(&self, t: &Tid) -> bool {
        crate::waits::missing::waiting(self, t) && crate::apply::validity::settings(self, t).is_empty()
    }

    /// `role` on `t` as this node can use it now: a write or admin role counts as read while it waits
    /// for `t`'s setting. The one rule for every local call that needs a role; never for judging a
    /// received commit.
    pub(crate) fn usable(&self, t: &Tid, role: Option<Role>) -> Option<Role> {
        role.map(|r| if r >= Role::Write && self.awaits_setting(t) { Role::Read } else { r })
    }
}

impl Core {
    /// Current actors of `thing` with their role and `until` (alive grants), its record grant included
    /// while it stands.
    pub fn current_actors(&self, thing: &Tid) -> Vec<(Actor, Role, Option<osis_base::Time>)> {
        self.roster_of(thing).into_iter().map(|(m, e)| (m, e.role, e.until)).collect()
    }
}

impl crate::Engine {
    /// The node's role on `t` by the grants held, as it may use it on a fork (`State::node_role`).
    pub fn node_role(&self, t: &Tid) -> Option<Role> {
        self.judged(|st| st.node_role(t))
    }

    /// The role `actor`'s grant on `t` gives until a write ends it, every `until` disregarded.
    pub fn standing_role(&self, t: &Tid, actor: impl Into<Actor>) -> Option<Role> {
        let g = self.core.timelines().get(t)?.edges_at(None).get(&actor.into(), t).copied()?;
        (!g.says_retain()).then_some(g.role)
    }

    /// Whether `t`, a thing this node reads, is no actor.
    pub fn no_actor(&self, t: &Tid) -> bool {
        self.judged(|st| st.role_here(t) >= Some(Role::Read) && !st.is_actor(t))
    }

    /// Whether a thing is an actor this node knows enough of to grant it a role
    /// (spec/permissions.md §2.4): one it holds, or that holds a role on a thing it holds or follows,
    /// so that its log comes here as it moves.
    pub fn grantable(&self, t: &Tid) -> bool {
        let shown = self.core.faults.shown.contains(t);
        let comes = |st: &State| st.ix.closure.holds(t) || st.ix.held.named_on(*t).any(|x| (st.ix.closure.holds(x) || st.follows_log(x)) && st.grant_now(x, &Actor::Thing(*t)).is_some());
        self.judged(|st| (shown || comes(st)) && st.is_actor(t) && crate::flows::grants::actor_keys_held(st, t))
    }

    /// `role` on `t` as this node can use it now (`State::usable`).
    pub fn usable_role(&self, t: &Tid, role: Option<Role>) -> Option<Role> {
        self.judged(|st| st.usable(t, role))
    }
}
