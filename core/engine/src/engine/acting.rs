//! A client of this node, an actor whose keys the node holds, confined to whom that actor may act as (`State::behind`;
//! notes/client-port.md §3): receivers judge a commit by its author, and this node could write as others, so only this node
//! can hold a client to its own. `Mutation::confine` asks for that check before a write;
//! `readable_by`, `acting_role` and `revert_as` are the same rule for reads and reverts.

use super::write::{Mutation, Resolved};
use super::{Engine, Tx};
use crate::error::{Error, Result};
use crate::undo::Reverted;
use osis_base::{ActorId, Tid, Ak, CommitId, Role};
use std::collections::BTreeSet;

impl crate::engine::State {
    /// The role client `who` has on `t`, by whom it may act as.
    pub(crate) fn client_role(&self, who: &ActorId, t: &Tid) -> Option<Role> {
        crate::keys::seeds::role_as(self, &self.behind([(*who, Role::Admin)]), t, osis_perm::Side::Own)
    }

    fn client_may(&self, who: &ActorId, t: &Tid, ak: &str) -> Result<()> {
        let needs = super::write::required_role(ak);
        if self.client_role(who, t) >= Some(needs) { Ok(()) } else { Err(Error::Permission { tid: *t, needs }) }
    }

    /// Whether a client of this node, `who`, reads `t` here by its roles: its keys open `t`, or a kept
    /// copy it reads (`copy_readable_by`).
    pub(crate) fn readable_by(&self, who: &ActorId, t: &Tid) -> bool {
        self.client_reads(who, t) || self.copy_readable_by(who, t)
    }
}

impl Engine {
    /// The role a client `who` has on `t` now, by whom it may act as.
    pub fn acting_role(&self, who: &ActorId, t: &Tid) -> Option<Role> {
        self.judged(|st| st.client_role(who, t))
    }

    /// Whether a client of this node, `who`, reads `t` here now (`State::readable_by`).
    pub fn readable_by(&self, who: &ActorId, t: &Tid) -> bool {
        self.judged(|st| st.readable_by(who, t))
    }

    /// Fails `Permission` unless `who` itself may do all of a confined `m`: every aspect's write,
    /// every creation (write as the mint admin), and an author it names one it acts as. A purge needs write: what it drops receivers
    /// judge by this node's and the thing's roles together (spec/history.md §2).
    pub(crate) fn check_confined(&self, m: &Mutation, who: &ActorId) -> Result<()> {
        if let Some(a) = m.author.filter(|a| !self.core.behind([(*who, Role::Admin)]).contains_key(a)) {
            return Err(Error::NotActing(a));
        }
        let role = |t: &Tid| {
            let own = m.creates.get(t).map(|r| r.admin).filter(|a| self.core.behind([(*who, Role::Admin)]).get(a) >= Some(&Role::Write));
            own.map(|_| Role::Admin).or_else(|| self.core.client_role(who, t))
        };
        let writes = m.aspects.keys().map(|(t, ak)| (*t, super::write::required_role(ak.as_str())));
        let all = writes.chain(m.creates.keys().map(|t| (*t, Role::Write))).chain(m.purge.iter().map(|p| (*p.tid(), Role::Write)));
        for (tid, needs) in all {
            if role(&tid) < Some(needs) {
                return Err(Error::Permission { tid, needs });
            }
        }
        Ok(())
    }

    /// Reverts change `id` for `who`, held to its roles: on everything the change touched,
    /// whether or not the revert still writes it (the answer tells nothing of what it may not
    /// read), and on every write the revert really makes (`undo_in`, `revert_inner`). An error
    /// names only what it reads.
    pub fn revert_as(&mut self, id: CommitId, who: ActorId) -> Result<Reverted> {
        self.as_client(id, who, |e| e.revert_inner(id, None, Some(who)))
    }

    /// What `revert_as` fails with before writing anything (`Permission`, then `NotKept`),
    /// named as it would, and whether it writes anything (`Engine::check_revertible`).
    pub fn check_revertible_as(&mut self, id: CommitId, who: ActorId) -> Result<bool> {
        self.as_client(id, who, |e| e.check_revert(id))
    }

    /// `f` once `who` holds write on everything commit `id` touched; an error names only what
    /// `who` reads.
    fn as_client<T>(&mut self, id: CommitId, who: ActorId, f: impl FnOnce(&mut Engine) -> Result<T>) -> Result<T> {
        let touched: BTreeSet<(Tid, Ak)> = self.header(&id).map(|h| h.aspects.iter().map(|a| (a.tid, a.ak.clone())).collect()).unwrap_or_default();
        let shown = touched.iter().map(|(t, _)| *t).find(|t| self.readable_by(&who, t));
        let check = touched.iter().try_for_each(|(t, ak)| self.core.client_may(&who, t, ak.as_str()));
        let r = check.and_then(|()| f(self));
        r.map_err(|e| match (e, shown) {
            (Error::Permission { tid, needs }, Some(s)) if !self.readable_by(&who, &tid) => Error::Permission { tid: s, needs },
            (e, _) => e,
        })
    }

    /// Whether a client of this node, `who`, reads the retained copy of `t` (`State::copy_readable_by`).
    pub fn copy_readable_by(&self, who: &ActorId, t: &Tid) -> bool {
        self.judged(|st| st.copy_readable_by(who, t))
    }

    /// The things `actor` holds a current grant on.
    pub fn grants_of(&self, actor: ActorId) -> Vec<Tid> {
        let a = actor;
        self.judged(|st| {
            let on: Vec<Tid> = st.ix.held.named_on(a).copied().collect();
            on.into_iter().filter(|t| st.grant_now(t, &a).is_some()).collect()
        })
    }

}

/// A confined revert's durable writes, as `undo_in` is about to make them: `who`'s roles on each.
pub(crate) fn check_undo(tx: &mut Tx<'_>, who: ActorId, deltas: &[Resolved]) -> Result<()> {
    deltas.iter().try_for_each(|d| tx.core.client_may(&who, &d.tid, d.ak.as_str()))
}
