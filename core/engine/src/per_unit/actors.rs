//! Actors, entitlement and closure (spec/sync-store.md §2, spec/sync-judgement.md §1, spec/sync-set.md §2): a thing's independent (the thing if it
//! is independent, else its mint admin's), who may read it, and the units of an independent
//! thing (`sync.0`).

use osis_base::memo::{Memo, Stamped};
use crate::engine::{Core, Engine, Tx};
use crate::error::Result;
use osis_base::{ChainStep, Tid, Role};
use crate::sync::{OwnedUnit, Path};
use osis_crypto::{RoleKey, role_key};
use osis_blob::{Step, StepId};
use osis_schema::core_types as ct;
use crate::identity::Identity;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The recorded path of a thing from its steps (spec/sync-store.md §5 Path): root to head, the head
/// being the newest recorded step (`head_of`). `None` when no step's path verifies.
pub(crate) fn recorded_path(steps: &BTreeMap<StepId, Step>) -> Option<Path> {
    let head = head_of(steps)?;
    let mut path = Vec::new();
    let mut at = Some(head);
    while let Some(s) = at.and_then(|id| steps.get(&id)) {
        path.push(s.clone());
        at = s.prev;
    }
    path.reverse();
    Some(Path { steps: path })
}

/// The head a node reading S takes from its `sync.0` steps (spec/sync-store.md §3 Head).
pub(crate) fn head_of(steps: &BTreeMap<StepId, Step>) -> Option<StepId> {
    super::steps::head(super::steps::placed_depths(steps))
}

/// `g`'s unit with its recorded path from decoded `sync.0` `m` (none whose path verifies: an
/// empty path), `hint` as given.
fn owned(m: &ct::SyncSteps, g: &Tid, hint: bool) -> OwnedUnit {
    let id = *g;
    let steps = osis_blob::sync_steps(&id, m);
    let path = recorded_path(&steps).unwrap_or_default();
    OwnedUnit { id, path: Arc::new(path), tree: Arc::new(steps), hint }
}

impl Core {
    /// Whether this node holds a sync secret of `g`'s own (`owns` judges `g`'s `sync.0` by it;
    /// without one its entries are hints).
    pub(crate) fn holds_own_sync(&self, g: &Tid) -> bool {
        self.own_record(g).is_some_and(|e| e.sync.holds_any()) || self.unread(g).holds_any()
    }

    /// Whether the secrets of `g` held here are sync secrets alone (one at least): it reads no
    /// grant of `g`, so it keeps `g` unread, judged by its steps (spec/sync.md §3, spec/sync-judgement.md
    /// §6), what it holds of `g`'s roster and `keys.0` being from when it read.
    pub(crate) fn holds_sync_alone(&self, g: &Tid) -> bool {
        let others = self.ix.secrets.get(g).is_some_and(|e| osis_keys::ROLES.iter().any(|r| *r != osis_base::Role::Sync && e.role(*r).holds_any()));
        self.holds_own_sync(g) && !others
    }

    /// `g`'s unit, its tid (spec/sync-store.md §2), where `g` is independent by what this node
    /// holds (`sync.0` places a step of it, or `counts_independent`), with whether its recorded
    /// path is a hint: kept unread (`holds_sync_alone`, its `sync.0` from when it read) with no
    /// placed step bearing a held sync key. `None` where `g` is dependent here.
    pub(crate) fn unit_here(&self, g: &Tid) -> Option<(Tid, bool)> {
        let placed = self.ix.steps.get(g);
        if placed.is_none() && !self.counts_independent(g) {
            return None;
        }
        let hint = self.holds_sync_alone(g) && {
            let held = self.held_sync_keys(g);
            !placed.is_some_and(|r| r.steps.values().any(|s| held.contains(&s.sync)))
        };
        Some(((*g), hint))
    }

    /// The sync keys (spec/sync-store.md §3) of the sync secrets of `g` held here, reading-only
    /// ones included (`memo`: a key derivation per secret, asked at every write listing a step).
    pub(crate) fn held_sync_keys(&self, g: &Tid) -> Arc<BTreeSet<[u8; 32]>> {
        self.held_sync_keys.get(g, || {
            let e = self.epochs(g);
            let mut out: BTreeSet<[u8; 32]> = e.iter().flat_map(|e| e.sync.held_newest_first()).map(|(_, s)| role_key(RoleKey::Sync, s).verifying_key().to_bytes()).collect();
            // kept unread: the sync secrets held (`per_unit::unread`)
            out.extend(self.unread(g).candidates.values().map(crate::per_unit::unread::sync_key));
            Arc::new(out)
        })
    }

    /// The independent of `t`, whose read role reads its deltas: `t` if independent,
    /// else the nearest record-chain thing that has them (one minted with a key is its own).
    pub fn reader_of(&self, t: &Tid) -> Tid {
        // the actor whose secrets `t`'s derive from, up the record chain
        self.secret_actor(t).unwrap_or(*t)
    }

    /// The thing whose secrets `t`'s derive from: up the record chain to a thing with secrets of
    /// its own, one minted with a key at the latest (independent from its minting).
    pub fn secret_actor(&self, t: &Tid) -> Option<Tid> {
        for step in self.record_chain(t) {
            let cur = step.thing()?;
            // independent by its role commits or by a box of its own a step bears (`counts_independent`:
            // a grantee holds no rotation that made a granted epoch current)
            if self.counts_independent(&cur) {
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

    /// Things with a `sync.0` state.
    pub fn things_with_units(&self) -> Vec<Tid> {
        self.core.ix.sync_recorded.iter().copied().collect()
    }

    /// `g`'s unit here (`held_units`), with its recorded path. Decoded once per
    /// write of what it reads (`Core::unit_tids`), a destroyed thing's too. A `sync.0` the store refuses to read is the error, read again at the next ask.
    pub(crate) fn owned_units(&mut self, g: &Tid) -> Result<Arc<Vec<OwnedUnit>>> {
        Memo::get_in(self, |e| &e.core.unit_tids, g, |e| e.read(|tx| held_units(tx, g)).map(Arc::new))
    }
}

/// `g`'s `sync.0` state as held here (a destroyed thing's too: it stays, `retention::destroy`).
fn recorded(tx: &mut Tx<'_>, g: &Tid) -> Result<ct::SyncSteps> {
    use osis_schema::RawKey;
    let ak = crate::flows::ak(ct::SYNC.ak())?;
    Ok(match tx.state(g, &ak)?.and_then(osis_crdt::Fragment::read) {
        Some(v) => ct::SYNC.decode(&v)?,
        None => Default::default(),
    })
}

/// `g`'s unit here (spec/sync-store.md §2), its tid, at most one: where `g` is independent here
/// (`Core::unit_here`), or followed (`followed`) or wanted (its record not held, so it may be
/// independent: its claim keys are tested at a heard head, spec/sync-opens.md §4 Admissible), as
/// a hint then.
pub(crate) fn held_units(tx: &mut Tx<'_>, g: &Tid) -> Result<Vec<OwnedUnit>> {
    let m = recorded(tx, g)?;
    let hint = match tx.core.unit_here(g) {
        Some((_, hint)) => hint,
        None if followed(tx.core, g) || tx.core.ix.closure.awaits_record(g) || !tx.core.naming_head(g).is_empty() => true,
        None => return Ok(Vec::new()),
    };
    Ok(vec![owned(&m, g, hint)])
}

/// Per wanted thing X (a strong target whose record is not held), its independent I as a peer
/// sharing X's thing unit named it (spec/sync-opens.md §4 Wanted): X's record blobs are wrapped
/// under I's sync roles secrets, so I is X's head here and is followed as a stub, found through
/// the things whose strongs want X, until X's record is held. A peer's word: a false I costs a
/// stub followed while X is wanted. In memory only: a start hears it again at the next open.
#[derive(Clone, Default)]
pub(crate) struct WantedHeads {
    /// Per wanted thing, the record chain named (its head last).
    by_x: Stamped<Tid, Vec<Tid>>,
    /// Per head named, the wanted things naming it.
    by_head: Stamped<Tid, BTreeSet<Tid>>,
}

impl WantedHeads {
    /// Sets `x`'s record chain (not empty); the same again moves nothing.
    pub(crate) fn insert(&mut self, x: Tid, chain: Vec<Tid>) {
        if self.by_x.get(&x) == Some(&chain) {
            return;
        }
        self.remove(&x);
        let Some(&i) = chain.last() else { return };
        self.by_x.insert(x, chain);
        let mut xs = self.by_head.get(&i).cloned().unwrap_or_default();
        xs.insert(x);
        self.by_head.update_fed(i, |_| Some(xs));
    }

    /// Forgets `x`'s head.
    pub(crate) fn remove(&mut self, x: &Tid) {
        let Some(i) = self.by_x.remove(x).and_then(|c| c.last().copied()) else { return };
        let mut xs = self.by_head.get(&i).cloned().unwrap_or_default();
        xs.remove(x);
        match xs.is_empty() {
            true => drop(self.by_head.remove(&i)),
            false => drop(self.by_head.insert(i, xs)),
        }
    }

    /// The things named, a key each.
    pub(crate) fn wanted(&self) -> Vec<Tid> {
        self.by_x.iter().map(|(x, _)| *x).collect()
    }

    /// A cursor over the heads named from now on.
    pub(crate) fn heads_feed(&self) -> osis_base::memo::Feed<Tid> {
        self.by_head.feed()
    }
}

impl Core {
    /// Wanted thing `x`'s head as a peer named it (`WantedHeads`), while `x` is wanted.
    pub(crate) fn wanted_head(&self, x: &Tid) -> Option<Tid> {
        self.wanted_chain(x).and_then(|c| c.last().copied())
    }

    /// Wanted thing `x`'s record chain as a peer named it (`WantedHeads`), while `x` is wanted.
    pub(crate) fn wanted_chain(&self, x: &Tid) -> Option<&Vec<Tid>> {
        self.wanted_heads.by_x.get(x).filter(|_| self.ix.closure.awaits_record(x))
    }

    /// The wanted things naming `i` their head (`WantedHeads`), each still wanted.
    pub(crate) fn naming_head(&self, i: &Tid) -> Vec<Tid> {
        self.wanted_heads.by_head.get(i).into_iter().flatten().filter(|x| self.ix.closure.awaits_record(x)).copied().collect()
    }

    /// Every head named for a thing still wanted.
    pub(crate) fn wanted_heads(&self) -> BTreeSet<Tid> {
        self.wanted_heads.by_x.iter().filter(|(x, _)| self.ix.closure.awaits_record(x)).filter_map(|(_, c)| c.last().copied()).collect()
    }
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
    /// Per share link's target being redeemed, the links K naming it: followed as a locator's
    /// target is, found through K (spec/permissions.md §7 Redeem, step 3).
    via: BTreeMap<Tid, BTreeSet<Tid>>,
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
    /// link naming it). A target only `k` named goes with it.
    pub(crate) fn remove(&mut self, k: &Tid) -> Option<Tid> {
        self.links.remove(k);
        let targets: Vec<Tid> = self.via.iter().filter(|(_, ks)| ks.contains(k)).map(|(t, _)| *t).collect();
        for t in targets {
            if let Some(ks) = self.via.get_mut(&t) {
                ks.remove(k);
                if ks.is_empty() {
                    self.via.remove(&t);
                }
            }
            self.refresh(t);
        }
        self.refresh(*k)
    }

    /// Follows `t` as the target of share link `k` while `k` is followed.
    pub(crate) fn insert_target(&mut self, t: Tid, k: Tid) {
        self.via.entry(t).or_default().insert(k);
        self.refresh(t);
    }

    /// The links being redeemed whose target `t` is.
    pub(crate) fn via(&self, t: &Tid) -> impl Iterator<Item = &Tid> {
        self.via.get(t).into_iter().flatten()
    }

    /// Whether `t` is followed as a locator's (its target's independent, or the target).
    pub(crate) fn is_locator(&self, t: &Tid) -> bool {
        matches!(self.links.get(t), Some(None))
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
            Some(l) => l.clone(),
            None if self.via.contains_key(&k) => None,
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

/// Whether thing `k` is followed here under its unit, its tid (spec/sync-set.md §5): by a link
/// being redeemed or a locator (`FollowedLinks`) where `k` may be followed here (`followable`).
/// Who writes it: the followed values are a link's sharer's.
fn followed(core: &Core, k: &Tid) -> bool {
    followable(core, k)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn root(id: Tid, b: u8) -> Step {
        let a = osis_crypto::Secret32::from_bytes([b; 32]);
        Step::root(id, osis_blob::StepKeys::derive(&a, &a, &a), [b; 32])
    }

    // spec/sync-store.md §3 (Head): of two tips at one depth (two admins promoting or stepping at
    // once) the head is the lower step ID, whichever was recorded; a deeper step beats both,
    // under either root.
    #[test]
    fn equal_depth_tips_take_the_lowest_step_id_spec_sync_store_3() {
        let id = Tid::from_bytes([1; 15]);
        let (a, b) = (root(id, 1), root(id, 2));
        let of = |ss: &[&Step]| head_of(&ss.iter().map(|s| (s.id(), (*s).clone())).collect());
        let low = a.id().min(b.id());
        assert_eq!(of(&[&a, &b]), Some(low), "sibling roots");
        assert_eq!(of(&[&b, &a]), Some(low));
        let high = if low == a.id() { &b } else { &a };
        let c = Step::child(high, high.keys, [3; 32]);
        assert_eq!(of(&[&a, &b, &c]), Some(c.id()), "deeper, under the other root");
        assert_eq!(recorded_path(&[&a, &b, &c].iter().map(|s| (s.id(), (*s).clone())).collect()).unwrap().steps, vec![high.clone(), c.clone()]);
    }

    // spec/sync-store.md §3 (Head), §4: the head and recorded path read only the steps of the
    // thing's tid on a path from a root. A recorded step whose parent is not recorded counts for
    // nothing; a deeper path of another unit, and a record that is no step, are ignored.
    // Fails with the head taken among steps no record names as parent (the orphan hides the
    // head), or with one bad record emptying the path.
    #[test]
    fn only_recorded_paths_of_the_thing_bear_on_its_head_spec_sync_store_3() {
        let g = Tid::from_bytes([1; 15]);
        let s0 = root(g, 1);
        let a = Step::child(&s0, s0.keys, [1; 32]);
        let unrecorded = Step::child(&a, s0.keys, [2; 32]);
        let orphan = Step::child(&unrecorded, s0.keys, [3; 32]);
        let o0 = root(Tid::from_bytes([2; 15]), 2);
        let o1 = Step::child(&o0, o0.keys, [1; 32]);
        let o2 = Step::child(&o1, o0.keys, [2; 32]);
        let records = |ss: &[&Step], junk: bool| {
            let mut m: ct::SyncSteps = ss.iter().map(|s| (s.id().0, osis_blob::step_record(s))).collect();
            if junk {
                m.insert([9; 32], ct::StepRecord { step: vec![1, 2, 3] });
            }
            m
        };
        let path = |m: &ct::SyncSteps| owned(m, &g, false).path.steps.iter().map(Step::id).collect::<Vec<_>>();
        let want = vec![s0.id(), a.id()];
        assert_eq!(path(&records(&[&s0, &a, &orphan], false)), want, "an orphan");
        assert_eq!(path(&records(&[&s0, &a, &o0, &o1, &o2], false)), want, "another unit's path");
        assert_eq!(path(&records(&[&s0, &a], true)), want, "a record that is no step");
    }
}
