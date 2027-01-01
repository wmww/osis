//! The links and locators this node is redeeming (spec/links.md §2, §5), from which their targets are in
//! the sync set (spec/sync-set.md §4). In memory only: sync holds them durably and follows them again at
//! a start.

use osis_base::{ActorId, Tid};
use osis_base::memo::{Feed, Stamped};
use osis_crypto::ActingSecret;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// What a thing is redeemed for: a link, by its actor, or a locator, by the thing it is to be held from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum For {
    Link(ActorId),
    Locator(Tid),
    /// A locator of a thing the public reads: as the public.
    Public,
}

#[derive(Clone, Default)]
pub(crate) struct Followed {
    /// Per thing followed, what it is redeemed for.
    by: Stamped<Tid, BTreeSet<For>>,
    /// Per link, by its actor: its key and its target.
    links: BTreeMap<ActorId, (Arc<ActingSecret>, Tid)>,
    /// (Target, the thing it is to be held from).
    locators: BTreeSet<(Tid, For)>,
}

impl Followed {
    /// Whether `t` is followed: the target of a link or a locator.
    pub(crate) fn contains(&self, t: &Tid) -> bool {
        self.by.contains_key(t)
    }
    /// What `t` is redeemed for (`by`).
    pub(crate) fn redeemed_for(&self, t: &Tid) -> BTreeSet<For> {
        self.by.get(t).cloned().unwrap_or_default()
    }
    /// Whether a link followed names `t`.
    pub(crate) fn is_link_target(&self, t: &Tid) -> bool {
        self.by.get(t).is_some_and(|s| s.iter().any(|x| matches!(x, For::Link(_))))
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
    pub(crate) fn key(&self, l: &ActorId) -> Option<&Arc<ActingSecret>> {
        self.links.get(l).map(|x| &x.0)
    }

    /// Follows link `l` to `target`. Gives the target it had before, if another.
    pub(crate) fn link(&mut self, l: ActorId, key: Arc<ActingSecret>, target: Tid) -> Option<Tid> {
        let was = self.unlink(&l).filter(|t| *t != target);
        self.links.insert(l, (key, target));
        self.settle(target);
        was
    }
    /// Lets link `l` go. Its target.
    pub(crate) fn unlink(&mut self, l: &ActorId) -> Option<Tid> {
        let target = self.links.remove(l)?.1;
        self.settle(target);
        Some(target)
    }
    pub(crate) fn locate(&mut self, target: Tid, by: For) {
        self.locators.insert((target, by));
        self.settle(target);
    }
    /// Lets each locator of `target` go.
    pub(crate) fn unlocate(&mut self, target: &Tid) {
        self.locators.retain(|x| x.0 != *target);
        self.settle(*target);
    }

    fn settle(&mut self, t: Tid) {
        let links = self.links.iter().filter(|(_, x)| x.1 == t).map(|x| For::Link(*x.0));
        let by: BTreeSet<For> = links.chain(self.locators.iter().filter(|x| x.0 == t).map(|x| x.1)).collect();
        if by.is_empty() {
            self.by.remove(&t);
        } else if self.by.get(&t) != Some(&by) {
            self.by.update_fed(t, |_| Some(by));
        }
    }
}
