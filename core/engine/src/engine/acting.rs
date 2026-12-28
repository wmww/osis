//! A client of this node, an actor whose keys the node holds, confined to whom that actor may act as (`State::behind`;
//! notes/client-port.md §3): receivers judge a commit by its author, and this node could write as others, so only this node
//! can hold a client to its own. `Mutation::confine` asks for that check before a write;
//! `readable_by`, `acting_role` and `revert_as` are the same rule for reads and reverts.

use super::write::{Mutation, Resolved};
use super::{Engine, Tx};
use crate::error::{Error, Result};
use crate::undo::Reverted;
use osis_base::{Tid, Ak, CommitId, Role};
use std::collections::BTreeSet;

impl crate::engine::State {
    /// The role client `thing` has on `t`, by whom it may act as.
    fn client_role(&self, thing: &Tid, t: &Tid) -> Option<Role> {
        crate::keys::seeds::role_as(self, &self.behind([(*thing, Role::Admin)]), t, osis_perm::Side::Own)
    }

    fn client_may(&self, thing: &Tid, t: &Tid, ak: &str) -> Result<()> {
        let needs = super::write::required_role(ak);
        if self.client_role(thing, t) >= Some(needs) { Ok(()) } else { Err(Error::Permission { tid: *t, needs }) }
    }

    /// Whether a client of this node, `thing`, reads `t` here by its roles: its keys open `t`, or a kept
    /// copy it reads (`copy_readable_by`).
    pub(crate) fn readable_by(&self, thing: &Tid, t: &Tid) -> bool {
        self.client_reads(thing, t) || self.copy_readable_by(thing, t)
    }
}

impl Engine {
    /// The role a client `thing` has on `t` now, by whom it may act as.
    pub fn acting_role(&self, thing: &Tid, t: &Tid) -> Option<Role> {
        self.judged(|st| st.client_role(thing, t))
    }

    /// Whether a client of this node, `thing`, reads `t` here now (`State::readable_by`).
    pub fn readable_by(&self, thing: &Tid, t: &Tid) -> bool {
        self.judged(|st| st.readable_by(thing, t))
    }

    /// Fails `Permission` unless `thing` itself may do all of a confined `m`: every aspect's write,
    /// every creation (write as the mint admin), and an author it names one it acts as. A purge needs write: what it drops receivers
    /// judge by this node's and the thing's roles together (spec/history.md §2).
    pub(crate) fn check_confined(&self, m: &Mutation, thing: &Tid) -> Result<()> {
        if let Some(a) = m.author.filter(|a| !self.core.behind([(*thing, Role::Admin)]).contains_key(a)) {
            return Err(Error::Permission { tid: a, needs: Role::Write });
        }
        let role = |t: &Tid| {
            let own = m.creates.get(t).and_then(|r| r.mint_admin()).filter(|a| m.creates.contains_key(a) || self.core.behind([(*thing, Role::Admin)]).get(a) >= Some(&Role::Write));
            own.map(|_| Role::Admin).or_else(|| self.core.client_role(thing, t))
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

    /// Reverts change `id` for `thing`, held to its roles: on everything the change touched,
    /// whether or not the revert still writes it (the answer tells nothing of what it may not
    /// read), and on every write the revert really makes (`undo_in`, `revert_inner`). An error
    /// names only what it reads.
    pub fn revert_as(&mut self, id: CommitId, thing: Tid) -> Result<Reverted> {
        self.as_thing(id, thing, |e| e.revert_inner(id, None, Some(thing)))
    }

    /// What `revert_as` fails with before writing anything (`Permission`, then `NotKept`),
    /// named as it would, and whether it writes anything (`Engine::check_revertible`).
    pub fn check_revertible_as(&mut self, id: CommitId, thing: Tid) -> Result<bool> {
        self.as_thing(id, thing, |e| e.check_revert(id))
    }

    /// `f` once `thing` holds write on everything commit `id` touched; an error names only what
    /// `thing` reads.
    fn as_thing<T>(&mut self, id: CommitId, thing: Tid, f: impl FnOnce(&mut Engine) -> Result<T>) -> Result<T> {
        let touched: BTreeSet<(Tid, Ak)> = self.header(&id).map(|h| h.aspects.iter().map(|a| (a.tid, a.ak.clone())).collect()).unwrap_or_default();
        let shown = touched.iter().map(|(t, _)| *t).find(|t| self.readable_by(&thing, t));
        let check = touched.iter().try_for_each(|(t, ak)| self.core.client_may(&thing, t, ak.as_str()));
        let r = check.and_then(|()| f(self));
        r.map_err(|e| match (e, shown) {
            (Error::Permission { tid, needs }, Some(s)) if !self.readable_by(&thing, &tid) => Error::Permission { tid: s, needs },
            (e, _) => e,
        })
    }

    /// Whether a client of this node, `thing`, reads the retained copy of `t` (`State::copy_readable_by`).
    pub fn copy_readable_by(&self, thing: &Tid, t: &Tid) -> bool {
        self.judged(|st| st.copy_readable_by(thing, t))
    }

    /// The things `actor` holds a current grant on.
    pub fn grants_of(&self, actor: Tid) -> Vec<Tid> {
        let a = actor.into();
        self.judged(|st| {
            let on: Vec<Tid> = st.ix.held.named_on(a).copied().collect();
            on.into_iter().filter(|t| st.grant_now(t, &a).is_some()).collect()
        })
    }

}

/// A confined revert's durable writes, as `undo_in` is about to make them: `thing`'s roles on each.
pub(crate) fn check_undo(tx: &mut Tx<'_>, thing: Tid, deltas: &[Resolved]) -> Result<()> {
    deltas.iter().try_for_each(|d| tx.core.client_may(&thing, &d.tid, d.ak.as_str()))
}
