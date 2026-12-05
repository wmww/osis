//! Actors, entitlement and closure (spec/sync-store.md §2-§3, spec/sync-judgement.md §1, spec/sync-set.md §2): a thing's independent (the thing if it
//! is independent, else its mint admin's), who may read it, and the units of an independent
//! thing with their heads.

use osis_base::memo::{Memo, Stamped};
use crate::engine::{Core, Engine, Tx};
use crate::error::Result;
use osis_base::{ChainStep, Tid, Role};
use crate::sync::OwnedUnit;
use osis_crypto::{RoleKey, role_key};
use osis_blob::{Head, HeadSync};
use crate::identity::Identity;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// `t`'s head here (spec/sync-store.md §3 Head): of sync, write and admin, each current epoch of
/// `t` that covers every departure from its role this node knows (`rotation::uncovered`), with its
/// role keys: a sync epoch's sync and deposit keys where its secret is held, and its step key
/// from its keyset; a write epoch's write key and an admin epoch's delete key from theirs. A
/// current epoch not covering a departure is blocked at the head and names no key.
///
/// Who writes each input: the epochs and keysets come from held valid rotation commits (a
/// rotator's of the role) and the boxes opened here; the departures from held grant writes. No
/// clock or step decides it: every holder judging the same role entries has the same head.
pub(crate) fn head_of(tx: &mut Tx<'_>, t: &Tid) -> Result<Head> {
    let empty = || Head::new(*t, Vec::new(), Vec::new(), Vec::new());
    let Some(e) = tx.core.epochs(t) else { return Ok(empty()) };
    let deps = crate::rotation::departures(tx, t)?;
    let (mut sync, mut write, mut delete) = (Vec::new(), Vec::new(), Vec::new());
    for r in [Role::Sync, Role::Write, Role::Admin] {
        let re = e.role(r);
        for ep in re.current() {
            if crate::rotation::uncovered(tx, t, r, &ep, &deps)? {
                continue;
            }
            let ks = tx.core.keyset(t, r, &ep);
            let key = ks.and_then(|k| k.key).and_then(|k| osis_crypto::VerifyingKey::from_bytes(&k).ok());
            match r {
                Role::Sync => {
                    let s = re.reading_secret(&ep).map(|s| s.secret().clone());
                    let vk = |k| s.as_ref().map(|s| role_key(k, s).verifying_key());
                    sync.push(HeadSync { sync: vk(RoleKey::Sync), deposit: vk(RoleKey::Deposit), step_keys: ks.and_then(|k| k.step_key).into_iter().collect() });
                }
                Role::Write => write.extend(key),
                _ => delete.extend(key),
            }
        }
    }
    Ok(Head::new(*t, sync, write, delete))
}

impl Core {
    /// Whether this node holds a sync secret of `g`'s own (without one its unit is a hint).
    pub(crate) fn holds_own_sync(&self, g: &Tid) -> bool {
        self.epochs(g).is_some_and(|e| e.sync.holds_any()) || self.unread(g).holds_any()
    }

    /// Whether the secrets of `g` held here are sync secrets alone (one at least): it reads no
    /// grant of `g`, so it keeps `g` unread, judged by its head (spec/sync.md §3, spec/sync-judgement.md
    /// §6).
    pub(crate) fn holds_sync_alone(&self, g: &Tid) -> bool {
        let others = self.ix.secrets.get(g).is_some_and(|e| osis_keys::ROLES.iter().any(|r| *r != osis_base::Role::Sync && e.role(*r).holds_any()));
        self.holds_own_sync(g) && !others
    }

    /// `g`'s unit, its tid (spec/sync-store.md §2), where `g` has a unit of its own here
    /// (`own_unit`), with whether it is a hint: kept unread (`holds_sync_alone`)
    /// holding the secret of no current sync epoch. `None` where `g` is dependent here
    /// (notes/dependence-proposal.md; interim: every thing gets its unit with carriage).
    pub(crate) fn unit_here(&self, g: &Tid) -> Option<(Tid, bool)> {
        if !self.own_unit(g) {
            return None;
        }
        let hint = self.holds_sync_alone(g) && {
            let e = self.epochs(g);
            !e.is_some_and(|e| e.sync.current().iter().any(|x| e.sync.reading_secret(x).is_some()))
        };
        Some(((*g), hint))
    }

    /// The independent of `t`, whose read role reads its deltas: `t` if independent,
    /// else the nearest record-chain thing that has them (one minted with a key is its own).
    pub fn reader_of(&self, t: &Tid) -> Tid {
        // the actor whose secrets `t`'s derive from, up the record chain
        self.secret_actor(t).unwrap_or(*t)
    }

    /// The thing whose unit carries `t` (interim: notes/dependence-proposal.md Build order 2a, 3):
    /// up the record chain to one with a unit of its own (`own_unit`), one minted with a key at
    /// the latest. Every thing's epochs are its own (spec/crypto.md §4); a thing nothing rotated
    /// derives them from its mint admin's under the zero salt, as this one's.
    pub fn secret_actor(&self, t: &Tid) -> Option<Tid> {
        for step in self.record_chain(t) {
            let cur = step.thing()?;
            if self.own_unit(&cur) {
                return Some(cur);
            }
            match step {
                ChainStep::Up { .. } => {}
                ChainStep::Key(k) => return Some(k),
                _ => return None,
            }
        }
        None
    }

    /// Whether `t` has a unit of its own here (interim: notes/dependence-proposal.md Build order
    /// 2a, 3; every thing gets one once units follow epochs): a held valid keyset part of it
    /// while its `keys.0` holds a random keyset (`apply::keys::refresh_actors`), or minted with a key.
    pub(crate) fn own_unit(&self, t: &Tid) -> bool {
        self.ix.own_units.contains(t) || self.created(t).is_some_and(|r| r.key().is_some())
    }

    /// Actor `x`'s role on actor `a` now as far as grants with key access give it (spec/crypto.md
    /// §4 Holds, Key access, Destroyed: a keyless grant, one closing a cycle of grants, and
    /// a destroyed thing read nothing through them): what gives, takes and opens `a`'s secrets.
    /// Read on the memo clock (`role_now`).
    pub(crate) fn keyed_role_now(&self, x: &Tid, a: &Tid) -> Option<Role> {
        let role = self.role_now(x, a);
        if role.is_none() || crate::rotation::members::key_skip(self).is_empty() {
            return role;
        }
        role.min(crate::rotation::members::role_for_keys(self, x, a))
    }

    /// Whether actor `x` reads actor `a` now (`keyed_role_now`).
    pub(crate) fn reads_now(&self, x: &Tid, a: &Tid) -> bool {
        self.keyed_role_now(x, a) >= Some(Role::Read)
    }

    /// Whether actor `x` may read thing `t` now: `t`'s secrets derive from `x`'s, or `x` holds
    /// read or above on the actor they derive from (spec/sync-judgement.md §1, entitlement),
    /// through grants with key access (`reads_now`), or the public reads it by its own grant
    /// there (`public_reads`). An actor up the record chain of an independent thing reads it only
    /// by its role there: a record grant lowered or removed takes that role (spec/permissions.md §1).
    pub fn may_read(&self, x: &Tid, t: &Tid) -> bool {
        let Some(a) = self.secret_actor(t) else { return false };
        a == *x || self.reads_now(x, &a) || self.public_reads(&a)
    }
}

impl Engine {
    /// The keyless grants held here, each (target, holder) (spec/crypto.md §4 Key access):
    /// for tests modelling what reads through grants.
    #[doc(hidden)]
    pub fn keyless_grants(&self) -> BTreeSet<(Tid, Tid)> {
        (*self.core.timelines().keyless()).clone()
    }

    /// `g`'s unit here (`held_units`), with its head. Derived once per write of what it reads
    /// (`Core::unit_tids`), a destroyed thing's too.
    pub(crate) fn owned_units(&mut self, g: &Tid) -> Result<Arc<Vec<OwnedUnit>>> {
        Memo::get_in(self, |e| &e.core.unit_tids, g, |e| e.read(|tx| held_units(tx, g)).map(Arc::new))
    }
}

/// `g`'s unit here (spec/sync-store.md §2), its tid, at most one: where `g` is independent here
/// (`Core::unit_here`), or followed (`followed`), as a hint then.
pub(crate) fn held_units(tx: &mut Tx<'_>, g: &Tid) -> Result<Vec<OwnedUnit>> {
    let hint = match tx.core.unit_here(g) {
        Some((_, hint)) => hint,
        None if followed(tx.core, g) => true,
        None => return Ok(Vec::new()),
    };
    Ok(vec![OwnedUnit { id: *g, head: Arc::new(head_of(tx, g)?), hint }])
}

/// The things this node follows by a locator or link being redeemed (`Engine::follow_link`,
/// `follow_locator`), each under its unit, its tid (spec/sync-store.md §2): per thing, a share
/// link's key L (none: a locator), read per key two ways (by thing; by L, an author this node
/// writes as), so a reader asking about one thing or actor moves only when that one does. Each
/// key L is kept exactly while some followed link names it, so it goes with the last link naming
/// it (`Engine::settle_link_key`). In memory only (`Core::followed_links`). Who writes them: a
/// link text is its sharer's.
#[derive(Clone, Default)]
pub(crate) struct FollowedLinks {
    /// Per thing followed, its link's key (none: a locator).
    by_k: Stamped<Tid, Option<Tid>>,
    /// Per link key L, the links K it is the key of.
    by_actor: Stamped<Tid, BTreeSet<Tid>>,
    /// Per link key L, its identity from the seed: kept exactly while `by_actor` names L.
    keys: BTreeMap<Tid, Arc<Identity>>,
    /// The links being redeemed (`insert`): per K (a locator: its target's independent), its key
    /// (a locator: none).
    links: BTreeMap<Tid, Option<Arc<Identity>>>,
}

impl FollowedLinks {
    /// Thing `k`'s link key (none: a locator), read per K; `None` while `k` is not followed.
    pub(crate) fn get(&self, k: &Tid) -> Option<Option<Tid>> {
        self.by_k.get(k).copied()
    }

    pub(crate) fn contains(&self, k: &Tid) -> bool {
        self.by_k.contains_key(k)
    }

    /// A cursor over the things followed from now on, each as it is followed (`Feed`).
    pub(crate) fn followed_feed(&self) -> osis_base::memo::Feed<Tid> {
        self.by_k.feed()
    }

    /// Every thing followed: a read of all of them.
    pub(crate) fn all(&self) -> &BTreeMap<Tid, Option<Tid>> {
        &self.by_k
    }

    /// Whether `a` is the key of a link followed, read per actor.
    pub(crate) fn is_key(&self, a: &Tid) -> bool {
        self.by_actor.contains_key(a)
    }

    /// Link key `l` while a followed link names it.
    pub(crate) fn key(&self, l: &Tid) -> Option<&Arc<Identity>> {
        self.keys.get(l)
    }

    /// Follows link `k` with key `l` (none: a locator); the same again moves nothing. Returns the
    /// key `k` was followed under before, if any.
    pub(crate) fn insert(&mut self, k: Tid, l: Option<Arc<Identity>>) -> Option<Tid> {
        self.links.insert(k, l);
        self.refresh(k)
    }

    /// Lets link `k` go: returns its key, if it was followed with one (gone here with the last
    /// link naming it).
    pub(crate) fn remove(&mut self, k: &Tid) -> Option<Tid> {
        self.links.remove(k);
        self.refresh(*k)
    }

    /// The link being redeemed for `k`: its key (none: a locator); `None` when none is. Read
    /// per K (`by_k`).
    pub(crate) fn link_of(&self, k: &Tid) -> Option<Option<&Arc<Identity>>> {
        self.by_k.get(k).map(|l| l.as_ref().and_then(|l| self.keys.get(l)))
    }

    /// Sets `k`'s entry from its link: the same again moves nothing. Returns the key `k` was
    /// followed under before, if it moved.
    fn refresh(&mut self, k: Tid) -> Option<Tid> {
        let Some(l) = self.links.get(&k).cloned() else { return self.unset(&k) };
        let lt = l.as_ref().map(|l| l.tid());
        if self.by_k.get(&k) == Some(&lt) {
            return None;
        }
        let old = self.unset(&k);
        self.by_k.update_fed(k, |_| Some(lt));
        if let Some(l) = l {
            Self::add(&mut self.by_actor, l.tid(), k);
            self.keys.insert(l.tid(), l);
        }
        old
    }

    fn unset(&mut self, k: &Tid) -> Option<Tid> {
        let l = self.by_k.remove(k)??;
        Self::take(&mut self.by_actor, &l, k);
        if !self.by_actor.contains_key(&l) {
            self.keys.remove(&l);
        }
        Some(l)
    }

    fn add<K: Ord + std::hash::Hash + Clone>(m: &mut Stamped<K, BTreeSet<Tid>>, at: K, k: Tid) {
        let mut ks = m.get(&at).cloned().unwrap_or_default();
        ks.insert(k);
        m.insert(at, ks);
    }

    fn take<K: Ord + std::hash::Hash + Clone>(m: &mut Stamped<K, BTreeSet<Tid>>, at: &K, k: &Tid) {
        let mut ks = m.get(at).cloned().unwrap_or_default();
        ks.remove(k);
        match ks.is_empty() {
            true => drop(m.remove(at)),
            false => drop(m.insert(at.clone(), ks)),
        }
    }
}

/// Whether thing `k` is followed here under its unit, its tid (spec/sync-set.md §2): by a link
/// being redeemed or a locator (`FollowedLinks`) where `k` may be followed here (`followable`), or
/// by a sync-only cut taken here (interim (notes/dependence-proposal.md Build order): was Kept for T). Who writes each input: the
/// followed values are a link's sharer's; a cut is anyone's who may log under a unit of a
/// holder.
fn followed(core: &Core, k: &Tid) -> bool {
    core.cut_taken(k) || followable(core, k)
}

/// Whether followed link `k` may be a link's K here: a thing this node holds only as a link's K
/// (its creation record has the `link` field), or one it knows nothing of yet (no record). A link text naming any other thing as K changes nothing of it.
/// A locator's target may be any thing.
pub(crate) fn followable(core: &Core, k: &Tid) -> bool {
    match core.followed_links.get(k) {
        None => false,
        Some(None) => true,
        Some(Some(_)) => core.created(k).is_none_or(|r| r.link_target().is_some()),
    }
}
