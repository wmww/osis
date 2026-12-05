//! Actors, entitlement and closure (spec/sync-store.md §2-§3, spec/sync-judgement.md §1, spec/sync-set.md §2): a thing's independent (the thing if it
//! is independent, else its mint admin's), who may read it, and the units of an independent
//! thing with their heads.

use osis_base::memo::{Memo, Stamped};
use crate::engine::{Core, Engine, Tx};
use crate::error::Result;
use osis_base::{Tid, Role};
use crate::sync::OwnedUnit;
use osis_crypto::{RoleKey, role_key};
use osis_blob::{Head, HeadSync};
use crate::identity::Identity;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// `t`'s head here (spec/sync-store.md §3 Head): of sync, write and admin, each current epoch of
/// `t` that covers every departure from its role this node knows (`rotation::uncovered`), with its
/// role keys: a sync epoch's sync and deposit keys where its secret is held, and the step keys
/// known of it (`Core::step_keys`); a write epoch's write key and an admin epoch's delete key from theirs. A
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
                    sync.push(HeadSync { sync: vk(RoleKey::Sync), deposit: vk(RoleKey::Deposit), step_keys: tx.core.step_keys(t, &ep) });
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

    /// Whether `g`'s units here are a hint (spec/sync-store.md §2): kept unread
    /// (`holds_sync_alone`) holding the secret of no current sync epoch. `None` where its record
    /// is not held.
    pub(crate) fn unit_here(&self, g: &Tid) -> Option<bool> {
        self.created(g)?;
        let hint = self.holds_sync_alone(g) && {
            let e = self.epochs(g);
            !e.is_some_and(|e| e.sync.current().iter().any(|x| e.sync.reading_secret(x).is_some()))
        };
        Some(hint)
    }

    /// The actor whose read role reads `t`'s deltas: `t` itself (spec/crypto.md §4: every thing's
    /// epochs are its own, derived or random).
    pub fn reader_of(&self, t: &Tid) -> Tid {
        *t
    }

    /// The thing whose epochs `t`'s secrets are: `t`, where its record is held (spec/crypto.md §4;
    /// a derived epoch derives from its mint admin's, but is `t`'s own).
    pub fn secret_actor(&self, t: &Tid) -> Option<Tid> {
        self.created(t).map(|_| *t)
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
    pub(crate) fn owned_units(&mut self, g: &Tid) -> Result<Option<OwnedUnit>> {
        Memo::get_in(self, |e| &e.core.unit_tids, g, |e| e.read(|tx| held_units(tx, g)))
    }
}

/// `g`'s units here with its head (spec/sync-store.md §2-§3): where its record is held, or it is
/// followed (`followable`), as a hint then.
pub(crate) fn held_units(tx: &mut Tx<'_>, g: &Tid) -> Result<Option<OwnedUnit>> {
    let hint = match tx.core.unit_here(g) {
        Some(hint) => hint,
        None if followable(tx.core, g) => true,
        None => return Ok(None),
    };
    Ok(Some(OwnedUnit { head: Arc::new(head_of(tx, g)?), hint }))
}

/// The things this node follows by a locator or link being redeemed (`Engine::follow_link`,
/// `follow_locator`), each under its thing unit (spec/sync-set.md §5): per K, a share link's key L
/// (none: a locator's sharing point); per share link's target, the Ks it is followed for; per
/// locator's target (wanted, not held), its sharing point. Read per key
/// (by thing; by L, an author this node writes as), so a reader asking about one thing or actor
/// moves only when that one does. Each key L is kept exactly while some followed link names it,
/// so it goes with the last link naming it (`Engine::settle_link_key`). In memory only
/// (`Core::followed_links`). Who writes them: a link text is its sharer's.
#[derive(Clone, Default)]
pub(crate) struct FollowedLinks {
    /// Per K followed, its link's key (none: a locator's sharing point).
    by_k: Stamped<Tid, Option<Tid>>,
    /// Per share link's target followed, the Ks it is followed for.
    by_target: Stamped<Tid, BTreeSet<Tid>>,
    /// Per link key L, the links K it is the key of.
    by_actor: Stamped<Tid, BTreeSet<Tid>>,
    /// Per link key L, its identity from the seed: kept exactly while `by_actor` names L.
    keys: BTreeMap<Tid, Arc<Identity>>,
    /// The share links being redeemed (`insert`): per K, its key and target.
    links: BTreeMap<Tid, (Option<Arc<Identity>>, Option<Tid>)>,
    /// The locators being redeemed (`insert_locator`): per target, the sharing point named.
    locators: Stamped<Tid, Tid>,
}

impl FollowedLinks {
    /// Thing `k`'s link key (none: a locator's sharing point), read per K; `None` while `k` is
    /// not followed as a link's K or a locator's sharing point.
    pub(crate) fn get(&self, k: &Tid) -> Option<Option<Tid>> {
        self.by_k.get(k).copied()
    }

    /// Whether `k` is followed: a link's K, its target, or a locator's sharing point.
    pub(crate) fn contains(&self, k: &Tid) -> bool {
        self.by_k.contains_key(k) || self.by_target.contains_key(k)
    }

    /// The Ks share link target `t` is followed for, read per target.
    pub(crate) fn target_of(&self, t: &Tid) -> Option<&BTreeSet<Tid>> {
        self.by_target.get(t)
    }

    /// Cursors over the things followed from now on, each as it is followed (`Feed`): Ks and
    /// locators' sharing points, and targets.
    pub(crate) fn followed_feed(&self) -> [osis_base::memo::Feed<Tid>; 2] {
        [self.by_k.feed(), self.by_target.feed()]
    }

    /// Every thing followed as a link's K or a locator's sharing point: a read of all of them.
    pub(crate) fn all(&self) -> &BTreeMap<Tid, Option<Tid>> {
        &self.by_k
    }

    /// Every share link target followed: a read of all of them.
    pub(crate) fn targets(&self) -> &BTreeMap<Tid, BTreeSet<Tid>> {
        &self.by_target
    }

    /// Whether `a` is the key of a link followed, read per actor.
    pub(crate) fn is_key(&self, a: &Tid) -> bool {
        self.by_actor.contains_key(a)
    }

    /// Link key `l` while a followed link names it.
    pub(crate) fn key(&self, l: &Tid) -> Option<&Arc<Identity>> {
        self.keys.get(l)
    }

    /// Follows share link `k` with key `l` and target `target`; the same again moves nothing. Returns the key `k` was followed under before, if any, and the
    /// target it was followed for before, if it moved.
    pub(crate) fn insert(&mut self, k: Tid, l: Option<Arc<Identity>>, target: Option<Tid>) -> (Option<Tid>, Option<Tid>) {
        let was = self.links.insert(k, (l, target)).and_then(|(_, t)| t).filter(|t| Some(*t) != target);
        if let Some(t) = was {
            Self::take(&mut self.by_target, &t, &k);
        }
        if let Some(t) = target {
            Self::add(&mut self.by_target, t, k);
        }
        (self.refresh(k), was)
    }

    /// Lets link `k` go: returns its key, if it was followed with one (gone here with the last
    /// link naming it), and its target.
    pub(crate) fn remove(&mut self, k: &Tid) -> (Option<Tid>, Option<Tid>) {
        let target = self.links.remove(k).and_then(|(_, t)| t);
        if let Some(t) = target {
            Self::take(&mut self.by_target, &t, k);
        }
        (self.refresh(*k), target)
    }

    /// Follows a locator of `target` naming sharing point `point` (the target where it names
    /// none); the same again moves nothing. Returns the sharing point `target` was followed
    /// under before, if it moved.
    pub(crate) fn insert_locator(&mut self, target: Tid, point: Tid) -> Option<Tid> {
        let was = self.locators.get(&target).copied().filter(|p| *p != point);
        self.locators.update_fed(target, |_| Some(point));
        if let Some(p) = was {
            self.refresh(p);
        }
        self.refresh(point);
        was
    }

    /// Lets the locator of `target` go: returns the sharing point it named.
    pub(crate) fn remove_locator(&mut self, target: &Tid) -> Option<Tid> {
        let p = self.locators.remove(target)?;
        self.refresh(p);
        Some(p)
    }

    /// Whether `t` is a locator's target being redeemed (wanted while its record is not held),
    /// read per target.
    pub(crate) fn is_locator_target(&self, t: &Tid) -> bool {
        self.locators.contains_key(t)
    }

    /// A cursor over the locators' targets followed from now on (`Feed`).
    pub(crate) fn locator_feed(&self) -> osis_base::memo::Feed<Tid> {
        self.locators.feed()
    }

    /// Every locator's target followed: a read of all of them.
    pub(crate) fn locator_targets(&self) -> impl Iterator<Item = &Tid> {
        self.locators.keys()
    }

    /// The link being redeemed for `k`: its key (none: a locator); `None` when none is. Read
    /// per K (`by_k`).
    pub(crate) fn link_of(&self, k: &Tid) -> Option<Option<&Arc<Identity>>> {
        self.by_k.get(k).map(|l| l.as_ref().and_then(|l| self.keys.get(l)))
    }

    /// Sets `k`'s entry from its link: the same again moves nothing. Returns the key `k` was
    /// followed under before, if it moved.
    fn refresh(&mut self, k: Tid) -> Option<Tid> {
        let l = match self.links.get(&k) {
            Some(x) => x.0.clone(),
            None if self.locators.values().any(|p| *p == k) => None,
            None => return self.unset(&k),
        };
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

    fn add(m: &mut Stamped<Tid, BTreeSet<Tid>>, at: Tid, k: Tid) {
        let mut ks = m.get(&at).cloned().unwrap_or_default();
        let new = ks.is_empty();
        ks.insert(k);
        match new {
            true => m.update_fed(at, |_| Some(ks)),
            false => drop(m.insert(at, ks)),
        }
    }

    fn take(m: &mut Stamped<Tid, BTreeSet<Tid>>, at: &Tid, k: &Tid) {
        let mut ks = m.get(at).cloned().unwrap_or_default();
        ks.remove(k);
        match ks.is_empty() {
            true => drop(m.remove(at)),
            false => drop(m.insert(*at, ks)),
        }
    }
}

/// Whether `k` is followed outside the node closure: a wanted thing a peer found or a thing of
/// its chain (`Found`); a share link's target or a locator's thing,
/// any thing; a link's K, a thing this node holds only as a link's K (its creation record has the
/// `link` field), or one it knows nothing of yet (no record). A link text naming any other thing
/// as K changes nothing of it.
pub(crate) fn followable(core: &Core, k: &Tid) -> bool {
    if core.followed_links.target_of(k).is_some() || core.found.by.contains_key(k) {
        return true;
    }
    match core.followed_links.get(k) {
        None => false,
        Some(None) => true,
        Some(Some(_)) => core.created(k).is_none_or(|r| r.link_target().is_some()),
    }
}
