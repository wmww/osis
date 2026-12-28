//! The links and locators this node is redeeming (spec/links.md §2, §5), from which their targets are in
//! the sync set (spec/sync-set.md §4). In memory only: sync holds them durably and follows them again at
//! a start.

use osis_base::Tid;
use osis_base::memo::{Feed, Stamped};
use osis_crypto::ActorSecret;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Clone, Default)]
pub(crate) struct Followed {
    /// Per thing followed, what it is redeemed for: the actor of each link to it, and the holder of each locator.
    by: Stamped<Tid, BTreeSet<Tid>>,
    /// Per link, by its actor: its key and its target.
    links: BTreeMap<Tid, (Arc<ActorSecret>, Tid)>,
    /// (Target, the thing it is to be held from).
    locators: BTreeSet<(Tid, Tid)>,
}

impl Followed {
    /// Whether `t` is followed: the target of a link or a locator.
    pub(crate) fn contains(&self, t: &Tid) -> bool {
        self.by.contains_key(t)
    }
    /// The actors of the links and the holders of the locators that `t` is redeemed for.
    pub(crate) fn redeemed_for(&self, t: &Tid) -> BTreeSet<Tid> {
        self.by.get(t).cloned().unwrap_or_default()
    }
    /// Whether a link followed names `t`.
    pub(crate) fn is_link_target(&self, t: &Tid) -> bool {
        self.by.get(t).is_some_and(|s| s.iter().any(|l| self.links.get(l).is_some_and(|x| x.1 == *t)))
    }
    /// Whether a locator being redeemed names `t`.
    pub(crate) fn is_locator_target(&self, t: &Tid) -> bool {
        self.contains(t) && self.locators.iter().any(|x| x.0 == *t)
    }
    /// Every thing a link followed names.
    pub(crate) fn link_targets(&self) -> impl Iterator<Item = &Tid> {
        self.by.keys().filter(|t| self.is_link_target(t))
    }
    /// Everything followed.
    pub(crate) fn things(&self) -> impl Iterator<Item = &Tid> {
        self.by.keys()
    }
    /// Every locator's target.
    pub(crate) fn locator_targets(&self) -> impl Iterator<Item = &Tid> {
        self.by.keys().filter(|t| self.is_locator_target(t))
    }
    /// The things followed from now on, each as it is.
    pub(crate) fn feed(&self) -> Feed<Tid> {
        self.by.feed()
    }
    /// The key of link `l`, while it is followed.
    pub(crate) fn key(&self, l: &Tid) -> Option<&Arc<ActorSecret>> {
        self.links.get(l).map(|x| &x.0)
    }

    /// Follows link `l` to `target`. Gives the target it had before, if another.
    pub(crate) fn link(&mut self, l: Tid, key: Arc<ActorSecret>, target: Tid) -> Option<Tid> {
        let was = self.unlink(&l).filter(|t| *t != target);
        self.links.insert(l, (key, target));
        self.settle(target);
        was
    }
    /// Lets link `l` go. Its target.
    pub(crate) fn unlink(&mut self, l: &Tid) -> Option<Tid> {
        let target = self.links.remove(l)?.1;
        self.settle(target);
        Some(target)
    }
    pub(crate) fn locate(&mut self, target: Tid, holder: Tid) {
        self.locators.insert((target, holder));
        self.settle(target);
    }
    /// Lets each locator of `target` go.
    pub(crate) fn unlocate(&mut self, target: &Tid) {
        self.locators.retain(|x| x.0 != *target);
        self.settle(*target);
    }

    fn settle(&mut self, t: Tid) {
        let links = self.links.iter().filter(|(_, x)| x.1 == t).map(|x| *x.0);
        let by: BTreeSet<Tid> = links.chain(self.locators.iter().filter(|x| x.0 == t).map(|x| x.1)).collect();
        if by.is_empty() {
            self.by.remove(&t);
        } else if self.by.get(&t) != Some(&by) {
            self.by.update_fed(t, |_| Some(by));
        }
    }
}
