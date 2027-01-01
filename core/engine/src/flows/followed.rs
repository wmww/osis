//! The links and locators this node is redeeming (spec/links.md §2, §5), from which their targets are in
//! the sync set (spec/sync-set.md §4). In memory only: sync holds them durably and follows them again at
//! a start.

use osis_base::{ActorId, Tid};
use osis_base::memo::{Feed, Stamped};
use osis_crypto::ActingSecret;
use std::collections::BTreeSet;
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
    links: Stamped<ActorId, (Arc<ActingSecret>, Tid)>,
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
        self.by.get(t).is_some_and(|s| s.iter().any(|x| !matches!(x, For::Link(_))))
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
        let was = self.links.replace(l, (key, target)).map(|x| x.1).filter(|t| *t != target);
        if let Some(t) = &was {
            self.set(t, For::Link(l), false);
        }
        self.set(&target, For::Link(l), true);
        was
    }
    /// Lets link `l` go. Its target.
    pub(crate) fn unlink(&mut self, l: &ActorId) -> Option<Tid> {
        let target = self.links.remove(l)?.1;
        self.set(&target, For::Link(*l), false);
        Some(target)
    }
    pub(crate) fn locate(&mut self, target: Tid, by: For) {
        self.set(&target, by, true);
    }
    /// Lets each locator of `target` go.
    pub(crate) fn unlocate(&mut self, target: &Tid) {
        for x in self.redeemed_for(target).into_iter().filter(|x| !matches!(x, For::Link(_))) {
            self.set(target, x, false);
        }
    }

    /// `t` is redeemed for `x`, or no more.
    fn set(&mut self, t: &Tid, x: For, on: bool) {
        if self.by.get(t).is_some_and(|s| s.contains(&x)) != on {
            self.by.update_fed(*t, |s| {
                let mut s = s.unwrap_or_default();
                if on { s.insert(x) } else { s.remove(&x) };
                Some(s).filter(|s| !s.is_empty())
            });
        }
    }
}
