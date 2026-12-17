//! Role flows (spec/permissions.md; notes/engine-roles.md, Writing): grants and removals with what
//! they write of keys, addenda, links. They build role commits with `Mutation` (`sign_as` for another
//! thing this node signs as, `frontier`, `unchecked` where the may-grant and self-removal rules decide
//! authority) and return the commits written. What they write of keys is `crate::keys`' to say.

pub(crate) mod addenda;
mod create;
pub(crate) mod followed;
pub mod grants;
pub(crate) mod links;
pub(crate) mod node;

pub use grants::{Lowering, Removal};
pub use links::{HeldLink, LINK_SEED, LinkSpec};

use crate::Mutation;
use crate::engine::{Core, Engine, Tx};
use crate::error::{Error, Result};
use osis_base::memo::{Cutoff, Memo};
use osis_base::{Actor, Ak, CommitId, KeyActorId, Role, Tid, Time};
use osis_crdt::{Op, PathOp, PathSeg};
use osis_crypto::{KeyActor, Secret32};
use osis_schema::Codec;
use osis_schema::core_types as ct;
use std::collections::BTreeMap;
use std::sync::Arc;

crate::engine::group::derived! {
/// What the role flows keep: links, addenda owed.
pub(crate) struct Kept {
    /// `Engine::held_links`.
    links: Memo<(), Arc<Vec<HeldLink>>> = "held links",
    /// Link key actors held by `Engine::hold_link` until `drop_link` (making a link, a redeem, bearer
    /// use).
    held: BTreeMap<KeyActorId, Arc<KeyActor>>,
    /// This node's own role on a thing now, a row while a removal's decide reads it
    /// (`flows::addenda::Decides`): a role change on the thing that leaves it as it was moves no
    /// reader.
    own_roles: Cutoff<Tid, Option<Role>> = "own roles",
    /// The grant writes signed meanwhile may leave a thing with no untimed admin
    /// (`Engine::leaving_adminless`).
    leave_adminless: bool,
}
}

impl Kept {
    /// What a reload keeps: the link key actors held.
    pub(crate) fn carry(&mut self, was: &mut Kept) {
        self.held = std::mem::take(&mut was.held);
    }
    /// Whether a grant write may leave a thing with no untimed admin (`Engine::leaving_adminless`).
    pub(crate) fn leaves_adminless(&self) -> bool {
        self.leave_adminless
    }
}

/// A flow's result: the commits written. What travels is derived from them by the sync judgement.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Done {
    pub commits: Vec<CommitId>,
}

impl Done {
    pub(crate) fn add(&mut self, c: Option<CommitId>) {
        self.commits.extend(c);
    }
    pub(crate) fn extend(&mut self, o: Done) {
        self.commits.extend(o.commits);
    }
}

pub(crate) fn ak(s: &str) -> Result<Ak> {
    Ak::new(s).map_err(|_| Error::Misuse("ak"))
}

/// The secret a grant of `actor` on `target` written now has: that of its last grant there, else a fresh one
/// (spec/permissions.md §2.2 `secret`).
pub(crate) fn secret_for(tx: &mut Tx<'_>, target: &Tid, actor: &Actor) -> [u8; 32] {
    tx.core.grant_secret(target, actor).unwrap_or_else(|| osis_crypto::aead::draw(&mut *tx.rng))
}

/// A new entry holding `actor`'s whole grant on `target` (spec/crdt.md §5.6 `put_new`): never written
/// into a held entry. The reset of the actor's current entry is the caller's
/// (`grants::reset_current`, spec/permissions.md §2.1).
pub(crate) fn put_grant(tx: &mut Tx<'_>, m: &mut Mutation, target: Tid, actor: impl Into<Actor>, e: &ct::Grant) -> Result<()> {
    let actor = actor.into();
    let mut e = e.clone();
    let secret = match e.secret {
        Some(s) => s,
        None => secret_for(tx, &target, &actor),
    };
    e.secret = Some(secret);
    // a removal that says retain leaves no grant, so marks none
    if !crate::apply::validity::perm_grant(&e).says_retain() {
        m.puts.push((actor, secret));
    }
    let path = vec![PathSeg::Key(crate::apply::validity::actor_key(&actor))];
    m.op(target, &ct::ROLES, PathOp { path, op: Op::Put(e.to_value()) })?;
    Ok(())
}

pub(crate) fn now_ts(core: &Core) -> osis_base::Ts {
    ts_at(core.now().0)
}

/// Wall ms `now` as a `ts`.
pub(crate) fn ts_at(now: u64) -> osis_base::Ts {
    osis_base::Ts::make(Time(now), 0).unwrap_or_default()
}

/// The unit this node holds `t` by: its thing unit, or its kept unit where it keeps it in a blind store.
fn held_in(tx: &Tx<'_>, t: &Tid) -> Option<crate::sync::Unit> {
    let follows = tx.core.ix.closure.reaches(t) || tx.core.followed.contains(t);
    (follows && tx.core.created(t).is_some()).then(|| if tx.core.ix.closure.kept(t) { crate::sync::Unit::kept(*t) } else { crate::sync::Unit::thing(*t) })
}

/// `t`'s unit (`held_in`) is pulled anew from every source (spec/sync-judgement.md §4
/// Dropped bodies): what was forgotten of what they carry is fetched again. Durable before the
/// transaction commits; a test peer's fetch stand-in reads it (`Engine::take_pulled_anew`).
pub(crate) fn pull_anew(tx: &mut Tx<'_>, t: &Tid) -> Result<()> {
    if let Some(s) = held_in(tx, t) {
        osis_base::costs::count("units pulled anew", 1);
        tx.blobs.refetch(&s);
        if let Some(w) = &mut tx.core.faults.pulled_anew {
            w.insert(s);
        }
    }
    Ok(())
}

impl Engine {
    /// Holds the key actor of a link's seed until `drop_link`: the node acts by it (`Mutation::sign_as`)
    /// and opens what is boxed to it.
    pub fn hold_link(&mut self, seed: &Secret32) -> Result<KeyActorId> {
        let a = Arc::new(KeyActor::from_seed(seed));
        let l = a.id();
        self.core.flows.held.insert(l, a);
        self.settle_actor(&l)?;
        Ok(l)
    }

    /// Lets go of a link's key actor held by `hold_link`; a followed link naming it still holds it.
    pub fn drop_link(&mut self, l: &KeyActorId) -> Result<()> {
        self.core.flows.held.remove(l);
        self.settle_actor(l)
    }

    /// Follows a link being redeemed (spec/sync-set.md §4, spec/links.md §2): holds its key actor, and K
    /// and the target as strongs of the node thing would, until `unfollow_link`.
    pub fn follow_link(&mut self, link: &osis_blob::ShareLink) -> Result<KeyActorId> {
        let a = Arc::new(KeyActor::from_seed(&link.seed));
        let l = a.id();
        let was = self.core.followed.link(link.k, a, link.target);
        if let Some((o, _)) = &was {
            self.settle_actor(&o.id())?;
        }
        self.settle_actor(&l)?;
        self.refollow([link.k, link.target].into_iter().chain(was.map(|w| w.1)))?;
        Ok(l)
    }

    /// Follows a locator being redeemed (spec/links.md §5): wants its target until `unfollow_locator`.
    pub fn follow_locator(&mut self, link: &osis_blob::Locator) -> Result<()> {
        self.core.followed.locate(link.target);
        self.refollow([link.target].into_iter())
    }

    /// Stops following link K: its key actor goes with the last link of it.
    pub fn unfollow_link(&mut self, k: &Tid) -> Result<()> {
        let Some((a, target)) = self.core.followed.unlink(k) else { return Ok(()) };
        self.settle_actor(&a.id())?;
        self.refollow([*k, target].into_iter())
    }

    /// Stops following the locator of `target`.
    pub fn unfollow_locator(&mut self, target: &Tid) -> Result<()> {
        self.core.followed.unlocate(target);
        self.refollow([*target].into_iter())
    }

    /// The node thing's follow of `ts` moved: the node closure judges them again.
    fn refollow(&mut self, ts: impl Iterator<Item = Tid>) -> Result<()> {
        let ts: Vec<Tid> = ts.collect();
        self.run(|tx| {
            let n = tx.core.tid();
            for t in ts {
                tx.core.st.ix.closure.note_row(n, t);
            }
            Ok(())
        })
    }

    /// Holds key actor `l` exactly while `hold_link` or a followed link names it; what is boxed to it
    /// opens at the transaction's end.
    fn settle_actor(&mut self, l: &KeyActorId) -> Result<()> {
        let want = self.core.flows.held.get(l).or_else(|| self.core.followed.key_actor(l)).cloned();
        match want {
            Some(a) if !self.core.link_actors.contains_key(l) => drop(self.core.link_actors.replace(*l, a)),
            None if self.core.link_actors.contains_key(l) => drop(self.core.link_actors.remove(l)),
            _ => return Ok(()),
        }
        self.moved_between()
    }

    /// Commits `m` in a running transaction.
    pub(crate) fn commit_tx(tx: &mut Tx<'_>, m: Mutation) -> Result<Option<CommitId>> {
        crate::engine::write::commit_in(tx, m)
    }
}
