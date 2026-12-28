//! The links and locators this node is redeeming (spec/links.md §2, §5), from which their things are in
//! the sync set (spec/sync-set.md §4). In memory only: sync holds them durably and follows them again at
//! a start.

use osis_base::memo::{Feed, Stamped};
use osis_base::{ActorKeyId, Tid};
use osis_crypto::ActorSecret;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Clone, Default)]
pub(crate) struct Followed {
    /// Per thing followed, the links (by K) and locators (by target) it is followed for.
    by: Stamped<Tid, BTreeSet<Tid>>,
    /// Per link, by K: its key actor and its target.
    links: BTreeMap<Tid, (Arc<ActorSecret>, Tid)>,
    locators: BTreeSet<Tid>,
}

impl Followed {
    /// Whether `t` is followed: a link's K, its target or a locator's.
    pub(crate) fn contains(&self, t: &Tid) -> bool {
        self.by.contains_key(t)
    }
    /// The links `t` is followed for, by K.
    pub(crate) fn links_of(&self, t: &Tid) -> impl Iterator<Item = &Tid> {
        self.by.get(t).into_iter().flatten().filter(|k| self.links.contains_key(k))
    }
    /// Whether a locator being redeemed names `t`.
    pub(crate) fn is_locator_target(&self, t: &Tid) -> bool {
        self.contains(t) && self.locators.contains(t)
    }
    /// Every link followed, by K.
    pub(crate) fn link_actors(&self) -> impl Iterator<Item = &Tid> {
        self.by.keys().filter(|t| self.links.contains_key(t))
    }
    /// Every thing a link followed names.
    pub(crate) fn link_things(&self) -> impl Iterator<Item = &Tid> {
        self.by.keys().filter(|t| self.links_of(t).next().is_some())
    }
    /// Everything followed.
    pub(crate) fn things(&self) -> impl Iterator<Item = &Tid> {
        self.by.keys()
    }
    /// Every locator's target.
    pub(crate) fn locator_targets(&self) -> impl Iterator<Item = &Tid> {
        self.by.keys().filter(|t| self.locators.contains(t))
    }
    /// The things followed from now on, each as it is.
    pub(crate) fn feed(&self) -> Feed<Tid> {
        self.by.feed()
    }
    /// Key actor `l`, while a followed link is its.
    pub(crate) fn key_actor(&self, l: &ActorKeyId) -> Option<&Arc<ActorSecret>> {
        self.links.values().map(|x| &x.0).find(|a| a.id() == *l)
    }

    /// Follows link `k` of key actor `l` to `target`. Gives the link it was before, if another.
    pub(crate) fn link(&mut self, k: Tid, l: Arc<ActorSecret>, target: Tid) -> Option<(Arc<ActorSecret>, Tid)> {
        let was = self.unlink(&k);
        self.links.insert(k, (l, target));
        self.add(k, k);
        self.add(target, k);
        was
    }
    /// Lets link `k` go.
    pub(crate) fn unlink(&mut self, k: &Tid) -> Option<(Arc<ActorSecret>, Tid)> {
        let was = self.links.remove(k)?;
        if !self.locators.contains(k) {
            self.take(k, k);
        }
        self.take(&was.1, k);
        Some(was)
    }
    pub(crate) fn locate(&mut self, target: Tid) {
        self.locators.insert(target);
        self.add(target, target);
    }
    pub(crate) fn unlocate(&mut self, target: &Tid) {
        self.locators.remove(target);
        if !self.links.contains_key(target) {
            self.take(target, target);
        }
    }

    fn add(&mut self, t: Tid, by: Tid) {
        let mut s = self.by.get(&t).cloned().unwrap_or_default();
        if s.insert(by) {
            self.by.update_fed(t, |_| Some(s));
        }
    }
    fn take(&mut self, t: &Tid, by: &Tid) {
        let Some(mut s) = self.by.get(t).cloned() else { return };
        s.remove(by);
        match s.is_empty() {
            true => drop(self.by.remove(t)),
            false => drop(self.by.replace(*t, s)),
        }
    }
}
