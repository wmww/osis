//! How sync stands (notes/api.md Sync configuration and status; spec/sync-status.md §3): `status` of a thing, or of
//! everything by the node root. What a watch reads of it is kept up to date at the end of each sync step
//! (`Inner::statuses`). A call that waits for another node is a future polled again after each step.

use crate::error::{Error, Result};
use crate::handle::{Locked, Osis, Reads, WeakOsis};
use crate::read::thing_key;
use crate::watch::{digest, lock};
use osis_base::{ActorId, Tid};
use osis_engine::sync::{Holding, Unit};
use osis_sync::status::{State, SyncStatus, own_unit, stands};
use osis_sync::types::{Scope, Waiting as Wait};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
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

/// How `thing` syncs as of the last step, as `acting` may see it (notes/client-port.md §3 Status); with the node root,
/// everything `acting` may read, or this node holds.
pub(crate) fn status_in(l: &mut Locked, acting: Option<ActorId>, thing: Tid) -> Result<Status> {
    let root = l.engine().root();
    match (thing == root, acting) {
        (false, a) => status_of(l, a, thing)?.ok_or(Error::UnknownThing { tid: thing }),
        (true, None) => {
            let all = l.node.status();
            let wait = l.node.wait(Scope::All);
            let connected = l.node.connections() > 0;
            Ok(standing(connected, wait, connected, all.values()))
        }
        (true, Some(_)) => {
            let things: BTreeSet<Tid> = l.node.status().keys().filter_map(|u| u.tid()).collect();
            let mut out = Status { connected: false, state: SyncState::Synced, full: false, stranded_by: BTreeSet::new() };
            for t in things {
                let Some(s) = status_of(l, acting, t)? else { continue };
                out.connected |= s.connected;
                out.state = out.state.max(s.state);
                out.full |= s.full;
                out.stranded_by.extend(s.stranded_by);
            }
            Ok(out)
        }
    }
}

/// How `thing` syncs; none of one this node holds not, or `acting` may not read.
fn status_of(l: &mut Locked, acting: Option<ActorId>, thing: Tid) -> Result<Option<Status>> {
    if acting.is_some_and(|a| !l.engine().readable_by(&a, &thing)) {
        return Ok(None);
    }
    let units = l.engine().carrying(&thing)?;
    let of: BTreeMap<Unit, SyncStatus> = units.iter().filter_map(|u| Some((*u, l.node.status_of(u)?))).filter(|(_, s)| s.holding.is_some()).collect();
    // held: read (its thing unit read) or kept in a blind store (its kept unit)
    let held = |u: Unit, h: Holding| of.get(&u).is_some_and(|s| s.holding == Some(h));
    if !held(Unit::Thing(thing), Holding::Read) && !held(Unit::Kept(thing), Holding::Kept) {
        return Ok(None);
    }
    let wait = l.node.wait(Scope::Thing(thing));
    let own = own_unit(thing, &of.keys().copied().collect());
    let connected = of.values().any(|s| !s.sources.is_empty());
    Ok(Some(standing(connected, wait, stands(&own, of.iter()) != State::Unconnected, of.values())))
}

/// `connected`: as it is told; `open`: a node is there to sync with.
fn standing<'a>(connected: bool, wait: Wait, open: bool, units: impl Iterator<Item = &'a SyncStatus> + Clone) -> Status {
    let state = match wait {
        Wait::Done => SyncState::Synced,
        Wait::Stranded(_) => SyncState::Stranded,
        _ if open => SyncState::Syncing,
        _ => SyncState::NotConnected,
    };
    let full = units.clone().flat_map(|s| s.sources.values()).any(|x| !x.waited());
    let stranded_by = units.filter_map(|s| s.stranded.as_ref()).flatten().copied().collect();
    Status { connected, state, full, stranded_by }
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
        let Some(r) = &self.reading else { return self.locked(|l| status_in(l, key.0, key.1)) };
        let known = self.shown()?.statuses.contains_key(&key);
        if self.follow_status(r, key, known) {
            return self.locked(|l| {
                let s = status_in(l, key.0, key.1);
                std::sync::Arc::make_mut(&mut l.statuses).insert(key, s.clone());
                s
            });
        }
        self.read_answer(|| thing_key("status", thing), digest, move |r| r.statuses.get(&key).cloned().unwrap_or(Err(Error::UnknownThing { tid: thing })))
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
