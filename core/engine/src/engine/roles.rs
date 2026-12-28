//! Roles as the node reads them: the records it holds, who it acts as (spec/permissions.md §1.1) and
//! the role that gives it on each thing (spec/sync-set.md §2 The node's role).

use super::State;
use crate::keys::seeds::role_as;
use osis_base::{CreationRecord, Role, Tid};
use osis_crypto::{Secret32, dedup_secret};
use osis_perm::Side;
use std::collections::BTreeMap;

impl State {
    /// Perm over the held set, its reads stamped at the grain each sees.
    pub(crate) fn perm(&self) -> &super::held::Perms {
        &self.perm
    }

    pub fn created(&self, tid: &Tid) -> Option<&CreationRecord> {
        self.ix.held.created(tid)
    }

    pub(crate) fn dedup(&self, tid: &Tid) -> Option<Secret32> {
        self.created(tid).map(|r| dedup_secret(r.nonce()))
    }

    /// The mint admin of `tid`: none of an actor, or a thing not known.
    pub(crate) fn mint_admin(&self, tid: &Tid) -> Option<Tid> {
        self.created(tid)?.mint_admin()
    }

    // ---- roles ----

    /// The succession held under `id` as perm takes it, with who made it where that was opened here.
    pub(crate) fn succession(&self, id: &osis_base::CommitId) -> Option<osis_perm::Succession> {
        let s = self.ix.held.succession(id)?;
        Some(osis_perm::Succession { maker: self.ix.makers.get(id).cloned(), ..s.it.clone() })
    }

    /// Every actor's role on `a` now.
    pub(crate) fn roles_in(&self, a: &Tid) -> BTreeMap<Tid, Role> {
        self.grants_now(a).into_iter().map(|(x, g)| (x, g.role)).collect()
    }

    /// The role of `who` on `tid` now by its grant there.
    pub fn role_now(&self, who: &Tid, tid: &Tid) -> Option<Role> {
        self.grant_now(tid, who).map(|g| g.role)
    }

    /// The node's role on `a` read as `side`: the best of those it may act as, of its grant and the level it acts at.
    pub(crate) fn role_by(&self, side: Side, a: &Tid) -> Option<Role> {
        if !self.grants_count(a) {
            return self.role_now(&Tid::PUBLIC, a);
        }
        role_as(self, &self.node_actors(), a, side)
    }

    /// The node's role on `a` (spec/sync-set.md §2 The node's role): by its own reading, and where that gives none, sync where
    /// it may have one, so a node that reads no side keeps serving every one. Of a thing pending, the best it may have
    /// (spec/validity.md §5.4).
    pub(crate) fn role_here(&self, a: &Tid) -> Option<Role> {
        let may = || self.perm().unsettled().and_then(|_| self.role_by(Side::May, a));
        if self.fork_pending(a) {
            return may();
        }
        self.role_by(Side::Own, a).or_else(|| may().map(|r| r.min(Role::Sync)))
    }

    /// The node's role on `a` as it may use it now: `role_here`'s, at most sync while `a` is pending, and to write only as an
    /// actor it signs as now.
    pub(crate) fn node_role(&self, a: &Tid) -> Option<Role> {
        let role = self.role_here(a)?;
        if self.fork_pending(a) {
            return Some(Role::Sync);
        }
        let writes = [Role::Admin, Role::Write].into_iter().find(|r| role >= *r && self.writer(&[*a], *r, None).is_some());
        Some(role.min(writes.unwrap_or(Role::Read)))
    }

    /// The actor this node writes as, needing `level` on each of `things`: of those that may make the whole write the one with
    /// the best role on all of them, then the nearest to the node, then the least tid; of `among` alone where given.
    pub(crate) fn writer(&self, things: &[Tid], level: Role, among: Option<&BTreeMap<Tid, Role>>) -> Option<Tid> {
        let roles = |f: &Tid, l: Role| things.iter().map(|t| self.role_now(f, t).map(|r| r.min(l))).min().flatten();
        let own = self.node_actors();
        let links = |f: &Tid| self.link_actors.contains_key(f);
        let of = own.iter().filter(|(f, _)| !links(f) && among.is_none_or(|m| m.contains_key(*f)));
        let able = of.filter_map(|(f, l)| {
            let role = roles(f, *l)?.min(self.signs(f)?);
            Some((role, std::cmp::Reverse((self.way_in(f, level)?.len(), *f))))
        }).filter(|x| x.0 >= level);
        able.max().map(|x| x.1.0.1)
    }

    /// Whether the grants the node holds of `a` count for its role: a strong of the node closure names
    /// it, it is leaving, or a link or locator being redeemed names it. A grant of any other thing is
    /// held as another's evidence and gives nothing.
    pub(crate) fn grants_count(&self, a: &Tid) -> bool {
        let cl = &self.ix.closure;
        *a == self.tid() || cl.reaches(a) || cl.left_at(a).is_some() || self.followed.contains(a)
    }

    /// Whether `tid` is an actor (spec/actors.md §1) whose record is held.
    pub(crate) fn is_actor(&self, tid: &Tid) -> bool {
        self.created(tid).is_some_and(|r| r.keys().is_some())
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

impl crate::Engine {
    /// The node's role on `t` by the grants held, as it may use it on a fork (`State::node_role`).
    pub fn node_role(&self, t: &Tid) -> Option<Role> {
        self.judged(|st| st.node_role(t))
    }

    /// Whether `t` is an actor this node may grant to: the public, or one whose keys are held.
    pub fn grantable(&self, t: &Tid) -> bool {
        self.judged(|st| t.is_public() || st.is_actor(t))
    }

    /// `role` on `t` as this node can use it now (`State::usable`).
    pub fn usable_role(&self, t: &Tid, role: Option<Role>) -> Option<Role> {
        self.judged(|st| st.usable(t, role))
    }
}
