//! How sync stands (notes/api.md Sync configuration and status; spec/sync-status.md §3): `status` of a thing, or of
//! everything by the node root. What a watch reads of it is kept up to date at the end of each sync step
//! (`Inner::statuses`). A call that waits for another node is a future polled again after each step.

use crate::error::{Error, Result};
use crate::handle::{Inner, Osis, Reads, WeakOsis, sync_err};
use crate::read::thing_key;
use crate::watch::{digest, lock};
use osis_base::memo::{Effects, Stamps};
use osis_base::{ActorId, Tid};
use osis_sync::Node;
use osis_sync::status::{Everything, Standing, State};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, Weak};
use std::task::{Context, Poll};

/// Where a thing's sync has got to, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SyncState {
    /// Each connected node that has it open is caught up both ways, and what was written here is held elsewhere. So too
    /// what no other node may hold: there is nothing to do.
    Synced,
    /// A node is connected with it open, and something is still on its way.
    Syncing,
    /// Others may hold it, and no node is connected with it open: what is written here stays here for now.
    NotConnected,
    /// This node may read the thing and was not given the means to read what its peers hold now:
    /// it reads nothing new until someone who writes it gives them again.
    Stranded,
}

/// How a thing syncs, or with the node root everything here (`Reads::status`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    /// Whether another node is connected now with it open. How many cannot be said: a node meets others under a name for
    /// each of its actors, and tells nobody which of them are one.
    pub connected: bool,
    /// Where its sync has got to; of everything, the worst.
    pub state: SyncState,
    /// A connected node with it open takes no more of it for now, full or refusing what this node sends. It is not waited
    /// for.
    pub full: bool,
    /// While `Stranded`: whose writes left it so. A writer stranding others shows here, as does
    /// one that left this node out unknowingly; revoking it is an admin's call.
    pub stranded_by: BTreeSet<ActorId>,
}

/// As whom, and of which thing.
pub(crate) type StatusKey = (Option<ActorId>, Tid);

/// How what is watched syncs, as reads read it: a copy is a pointer copy.
#[derive(Clone, Default)]
pub(crate) struct Statuses {
    now: osis_base::flat::Map<StatusKey, Result<Status>>,
    stamps: Stamps,
}

impl Statuses {
    /// None of one no watch reads it of yet.
    pub(crate) fn get(&self, k: &StatusKey) -> Option<Result<Status>> {
        self.stamps.read(k);
        self.now.get(k).cloned()
    }

    fn set(&mut self, k: StatusKey, v: Option<Result<Status>>) {
        if self.now.get(&k) == v.as_ref() {
            return;
        }
        self.stamps.wrote(&k, v.is_some());
        match v {
            Some(v) => drop(self.now.insert(k, v)),
            None => drop(self.now.remove(&k)),
        }
    }
}

/// Whose status is read, by how many, and which came or went since the last step.
#[derive(Default)]
pub(crate) struct Asked {
    by: BTreeMap<StatusKey, usize>,
    moved: BTreeSet<StatusKey>,
}

/// Keeps one status up to date while it lives (`Inner::statuses`).
pub(crate) struct StatusOf {
    key: StatusKey,
    of: Weak<Inner>,
}

impl StatusOf {
    pub(crate) fn new(inner: &Arc<Inner>, key: StatusKey) -> StatusOf {
        let mut a = lock(&inner.statuses);
        let n = a.by.entry(key).or_default();
        *n += 1;
        if *n == 1 {
            a.moved.insert(key);
        }
        StatusOf { key, of: Arc::downgrade(inner) }
    }
}

impl Drop for StatusOf {
    fn drop(&mut self) {
        let Some(i) = self.of.upgrade() else { return };
        let mut a = lock(&i.statuses);
        if let Some(n) = a.by.get_mut(&self.key) {
            *n -= 1;
            if *n == 0 {
                a.by.remove(&self.key);
                a.moved.insert(self.key);
            }
        }
    }
}

/// The writer's: how what is watched syncs, each worked out again where something it read moved.
pub(crate) struct Syncs {
    things: Effects<StatusKey, Result<Status>>,
    /// Of everything, per asker.
    all: BTreeMap<Option<ActorId>, Everything>,
    pub(crate) now: Statuses,
}

impl Default for Syncs {
    fn default() -> Syncs {
        Syncs { things: Effects::new("status: things"), all: BTreeMap::new(), now: Statuses::default() }
    }
}

impl Syncs {
    /// At the end of a step: brings what `asked` names up to date. Work in proportion to what moved.
    pub(crate) fn follow(&mut self, node: &mut Node, asked: &Mutex<Asked>) {
        let root = node.engine().root();
        let (came, gone): (Vec<_>, Vec<_>) = {
            let mut a = lock(asked);
            std::mem::take(&mut a.moved).into_iter().partition(|k| a.by.contains_key(k))
        };
        for (of, t) in came {
            match t == root {
                true => drop(self.all.entry(of).or_insert_with(|| Everything::new(of))),
                false => self.things.want((of, t)),
            }
        }
        for k in gone {
            match k.1 == root {
                true => drop(self.all.remove(&k.0)),
                false => self.things.unwant(&k),
            }
            self.now.set(k, None);
        }
        for k in self.things.due() {
            if let Some((_, s)) = self.things.settle(&k, || of_thing(node, k)) {
                self.now.set(k, Some(s));
            }
        }
        for (of, e) in &mut self.all {
            let s = node.everything(e).map(Status::from).map_err(sync_err);
            self.now.set((*of, root), Some(s));
        }
    }
}

fn of_thing(node: &mut Node, (of, t): StatusKey) -> Result<Status> {
    node.standing(of, t).map_err(sync_err)?.map(Status::from).ok_or(Error::UnknownThing { tid: t })
}

impl From<Standing> for Status {
    fn from(s: Standing) -> Status {
        let state = match s.state {
            State::Synced => SyncState::Synced,
            State::Syncing => SyncState::Syncing,
            State::Unconnected => SyncState::NotConnected,
            State::Stranded => SyncState::Stranded,
        };
        Status { connected: s.connected, state, full: s.full, stranded_by: s.stranded_by }
    }
}

impl Reads {
    /// How `thing` syncs now; of the node root, how everything here does. To wait until something has reached another node,
    /// watch this until it is `Synced`. `UnknownThing` while `thing` is not here. For a client with an actor of its own,
    /// what it may read counts alone.
    pub fn status(&self, thing: Tid) -> Result<Status> {
        if !self.has_store() {
            return self.forward(crate::port::method::STATUS, (thing,));
        }
        let key = (self.acting, thing);
        let Some(r) = &self.reading else {
            return self.locked(|l| match thing == l.engine().root() {
                true => l.node.everything(&mut Everything::new(key.0)).map(Status::from).map_err(sync_err),
                false => of_thing(&mut l.node, key),
            });
        };
        r.keep_status(StatusOf::new(&self.inner, key));
        if self.shown().is_ok_and(|s| s.statuses.get(&key).is_none()) {
            // this reading's view does not show it: the closure runs again, on one that does
            r.again.store(true, Ordering::Release);
            return self.locked(|l| {
                l.syncs.follow(&mut l.node, &self.inner.statuses);
                l.syncs.now.get(&key).unwrap_or(Err(Error::UnknownThing { tid: thing }))
            });
        }
        self.read_answer(|| thing_key("status", thing), digest, move |r| r.statuses.get(&key).unwrap_or(Err(Error::UnknownThing { tid: thing })))
    }
}

impl Osis {
    /// A future that asks `check` now and after each sync step until it answers. With no
    /// network anything but success fails `Network` at once: nothing will ever step the node.
    pub(crate) fn waiting<R, F: FnMut(&Osis) -> Option<Result<R>> + Send + Unpin>(&self, check: F) -> Waiting<F> {
        Waiting { db: self.downgrade(), check, online: self.inner.net.online() }
    }
}

/// A wait on sync (`Osis::waiting`): runtime-agnostic, polled again after each sync step;
/// dropping it leaves nothing behind.
pub(crate) struct Waiting<F> {
    db: WeakOsis,
    check: F,
    online: bool,
}

impl<R, F: FnMut(&Osis) -> Option<Result<R>> + Unpin> Future for Waiting<F> {
    type Output = Result<R>;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<R>> {
        let Some(db) = self.db.hold() else { return Poll::Ready(Err(Error::Closed)) };
        // registered before asking: a step between the two wakes it
        {
            let mut w = lock(&db.inner.waiters);
            if !w.iter().any(|x| x.will_wake(cx.waker())) {
                w.push(cx.waker().clone());
            }
        }
        match (self.check)(&db) {
            Some(Ok(r)) => Poll::Ready(Ok(r)),
            _ if !self.online => Poll::Ready(Err(Error::Network("no network: nothing would ever sync (Config.runtime)".into()))),
            Some(Err(e)) => Poll::Ready(Err(e)),
            None => Poll::Pending,
        }
    }
}
