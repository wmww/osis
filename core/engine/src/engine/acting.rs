//! A node acting as a thing it administers, confined to that thing's roles (notes/client-port.md
//! §3): receivers judge a commit by its author node's roles (spec/permissions.md §1.2; of the
//! thing its path acts on only that the node acts for it, spec/validity.md §2), and this node's are usually wider than
//! the thing's, so only this node can hold it to them. `Mutation::confine` asks for that check before a write;
//! `readable_by`, `acting_role` and `revert_as` are the same rule for reads and reverts.

use super::write::{check_authority, check_role, Mutation, Records, Resolved};
use super::{Engine, Tx};
use crate::error::{Error, Result};
use crate::undo::Reverted;
use crate::flows::Done;
use crate::rotation;
use osis_base::{Ak, CommitId, Role, Tid, Ts};
use osis_perm::At;
use std::collections::BTreeSet;

impl crate::engine::State {
    /// Whether a client of this node, `thing`, reads `t` here by its roles: `entitled`, or a kept
    /// copy it reads (`copy_readable_by`).
    pub(crate) fn readable_by(&self, thing: &Tid, t: &Tid) -> bool {
        self.keys_open(thing, t) || crate::rotation::lost::copy_readable_by(self, thing, t)
    }
}

impl Engine {
    fn acting_ts(&self) -> Ts {
        Ts::make(self.core.now(), 0).unwrap_or_default()
    }

    /// The role `thing` holds on `t` now as this node acts by it: its effective role
    /// (spec/permissions.md §1.7 Effective role) over the held grant writes.
    pub fn acting_role(&self, thing: &Tid, t: &Tid) -> Option<Role> {
        self.judged(|st| st.role_now(thing, t))
    }

    /// Whether a client of this node, `thing`, reads `t` here now (`State::readable_by`), and this
    /// node's copy is current: not in a sync unit read at another node, or still catching up as it
    /// moves back, where it is stale here and this node would serve it to a client as if current
    /// (notes/client-port.md §6).
    pub fn readable_by(&self, thing: &Tid, t: &Tid) -> bool {
        !self.core.sourced_elsewhere.contains(t) && self.judged(|st| st.readable_by(thing, t))
    }

    /// The permission model's entitlement (spec/sync-judgement.md §1). False for what this node does not
    /// know.
    pub fn entitled(&self, thing: &Tid, t: &Tid) -> bool {
        self.core.keys_open(thing, t)
    }

    /// Fails `Permission` unless `thing` itself may do all of a confined `m`: every aspect's write,
    /// every creation (write on the mint admin). A purge needs write: what it drops receivers
    /// judge by this node's and the thing's rights together (spec/history.md §2).
    pub(crate) fn check_confined(&self, m: &Mutation, thing: &Tid) -> Result<()> {
        let ts = self.acting_ts();
        let creates = &m.creates;
        let records: Records<'_> = &|t| creates.get(t);
        let created = "created.0";
        for (t, ak) in m.aspects.keys() {
            check_authority(&self.core, *thing, records, t, ak.as_str(), ts)?;
        }
        for t in m.creates.keys() {
            check_authority(&self.core, *thing, records, t, created, ts)?;
        }
        for p in &m.purge {
            check_role(&self.core, *thing, records, p.tid(), Role::Write, ts)?;
        }
        Ok(())
    }

    /// Reverts change `id` for `thing`, held to its roles: on everything the change touched,
    /// whether or not the revert still writes it (the answer tells nothing of what it may not
    /// read), and on every write the revert really makes (`undo_in`, `revert_inner`). An error
    /// names only what it reads.
    pub fn revert_as(&mut self, id: CommitId, thing: Tid) -> Result<Reverted> {
        self.as_thing(id, thing, |e| e.revert_inner(id, thing, true))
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
        let ts = self.acting_ts();
        let check = touched.iter().try_for_each(|(t, ak)| check_authority(&self.core, thing, &|_| None, t, ak.as_str(), ts));
        let r = check.and_then(|()| f(self));
        r.map_err(|e| match (e, shown) {
            (Error::Permission { tid, needs }, Some(s)) if !self.readable_by(&thing, &tid) => Error::Permission { tid: s, needs },
            (e, _) => e,
        })
    }

    /// The things `holder` holds a current grant on.
    pub fn grants_of(&self, holder: &Tid) -> Vec<Tid> {
        self.judged(|st| {
            let Some(tl) = st.timelines().get(holder) else { return Vec::new() };
            let ts = crate::flows::ts_at(st.time.now());
            let grants = tl.edges_at(At::now(ts).point);
            let mut out: Vec<Tid> = grants.targets(holder).copied().collect();
            out.retain(|t| st.roster(t).contains_key(holder));
            out
        })
    }

    /// Whether this node holds `holder`'s current keys to seal a grant to it (spec/permissions.md
    /// §2.5 Granting to a thing, spec/sync-judgement.md §2 Public key record: a holder's keys travel under the unit of each thing it holds
    /// a role on): `holder` is the public, a thing this node reads, or a current holder of one.
    /// Keys held otherwise (of a thing this node read once) may be stale, so they do not count.
    pub fn keys_current(&self, holder: &Tid) -> bool {
        // a write refused for want of an epoch still reads (`role_on`)
        let reads = |t: &Tid| self.core.exists(t) && crate::rotation::node_role(&self.core, t) >= Some(osis_base::Role::Read);
        holder.is_public() || reads(holder) || self.grants_of(holder).iter().any(reads)
    }

    /// Mints things as actors (spec/keys.md §1 Actors), each with its mint admin (a thing, or one
    /// minted before it here), then commits what `also` builds for them, in order, all in one
    /// transaction: a crash or a failure leaves all or none (`flows::links` shares the shape). Their
    /// tids, in `admins`' order.
    pub fn mint_actors(&mut self, admins: &[MintAdmin], also: impl FnOnce(&[Tid]) -> Result<Vec<Mutation>>) -> Result<(Vec<Tid>, Done)> {
        self.run(|tx| {
            let mut done = Done::default();
            let mut recs: Vec<osis_base::CreationRecord> = Vec::new();
            for a in admins {
                let admin = match a {
                    MintAdmin::Thing(t) => *t,
                    MintAdmin::Minted(i) => recs.get(*i).ok_or(Error::Misuse("a mint admin minted later"))?.tid(),
                };
                recs.push(crate::identity::thing_record(admin, None, &mut *tx.rng));
            }
            let ts: Vec<Tid> = recs.iter().map(osis_base::CreationRecord::tid).collect();
            let muts = also(&ts)?;
            mint_actors_in(tx, recs, &mut done)?;
            for m in muts {
                done.add(Engine::commit_tx(tx, m)?);
            }
            Ok((ts, done))
        })
    }
}

/// Mints the things of `recs` as actors (spec/keys.md §1 Epochs and keysets), in order, each one's record in
/// the rotation making it one, ahead of the commits the transaction writes for them.
pub(crate) fn mint_actors_in(tx: &mut Tx<'_>, recs: Vec<osis_base::CreationRecord>, done: &mut Done) -> Result<()> {
    for rec in recs {
        rotation::mint_actor(tx, rec, None, done)?;
    }
    Ok(())
}

/// A mint admin of a thing `Engine::mint_actors` mints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MintAdmin {
    /// A thing that exists.
    Thing(Tid),
    /// The thing minted at this index of the same call.
    Minted(usize),
}

/// A confined revert's durable writes, as `undo_in` is about to make them: `thing`'s roles on
/// each.
pub(crate) fn check_undo(tx: &mut Tx<'_>, thing: Tid, deltas: &[Resolved], ts: Ts) -> Result<()> {
    for d in deltas {
        check_authority(tx.core, thing, &|_| None, &d.tid, d.ak.as_str(), ts)?;
    }
    Ok(())
}
