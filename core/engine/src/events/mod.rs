//! What the engine tells (notes/architecture.md §2): the fires of signals that read otherwise (`Fires`), sent once the store
//! transaction is durable. All else is read, and followed by what it was read from (`osis_base::memo::Effects`).
//! Notifications noted wait in memory (`notices`) until the node writes them.

pub mod notices;

use osis_base::{Ak, CommitId, Mono, Tid};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

/// Where an applied commit came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Local,
    Remote,
}

/// A commit whose listed part at one signal may read otherwise (`Fires`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitChange {
    pub tid: Tid,
    pub ak: Ak,
    pub id: CommitId,
    /// The commit as it arrived, for one nobody holds (an ephemeral signal fired here or
    /// received, spec/sync-compaction.md §2): no read finds it, so it is told once, here.
    pub fired: Option<crate::engine::listing::CommitRow>,
}

impl CommitChange {
    /// A held commit: read when told (`Engine::commit_row`).
    pub fn held(tid: Tid, ak: Ak, id: CommitId) -> CommitChange {
        CommitChange { tid, ak, id, fired: None }
    }
}

/// Fires of signals that read otherwise, of one transaction, or one that nobody holds: new, turned valid or invalid, body
/// arrived, dropped, purged (`Engine::commit_row` reads them). Only once somebody listens (`Engine::hear_fires`).
pub type Fires = Arc<Vec<CommitChange>>;

/// Subscribers and the queue of events awaiting durability.
#[derive(Default)]
pub struct Events {
    subs: Vec<Sender<Fires>>,
    queued: Vec<Fires>,
    /// What commits is staged, not durable yet (`Engine::stage`): events wait for `landed`.
    staged: bool,
    /// Notifications noted since the last `settle`, in order: a failed transaction or step drops
    /// its own (`truncate`), so a report tells only what stood.
    noted: Vec<(notices::Note, Mono)>,
    /// Notifications settled and not yet written.
    pub notices: notices::Notices,
}

/// A world copy's (notes/test-harnesses.md, Copied worlds): the queue and the notifications as
/// they are, no subscriber (a copy's owner subscribes again).
impl Clone for Events {
    fn clone(&self) -> Events {
        Events { subs: Vec::new(), staged: self.staged, queued: self.queued.clone(), noted: self.noted.clone(), notices: self.notices.clone() }
    }
}

impl Events {
    pub fn subscribe(&mut self) -> Receiver<Fires> {
        let (tx, rx) = channel();
        self.subs.push(tx);
        rx
    }

    /// Tests only (world copies): `subscribe` whose receiver holds `pending` first, the events a
    /// copied receiver had not read.
    #[doc(hidden)]
    pub fn test_subscribe_with(&mut self, pending: Vec<Fires>) -> Receiver<Fires> {
        let (tx, rx) = channel();
        for e in pending {
            let _ = tx.send(e);
        }
        self.subs.push(tx);
        rx
    }

    /// Queues an event; sent by `flush` once the transaction is durable.
    pub fn queue(&mut self, e: Fires) {
        self.queued.push(e);
    }

    /// The events queued and the notifications noted (`truncate`).
    pub(crate) fn queued(&self) -> (usize, usize) {
        (self.queued.len(), self.noted.len())
    }

    /// Drops the events queued and the notifications noted after `n` (`queued`): the
    /// transaction or step that made them failed.
    pub(crate) fn truncate(&mut self, n: (usize, usize)) {
        self.queued.truncate(n.0);
        self.noted.truncate(n.1);
    }

    /// A transaction committed: settles what was noted, and sends every queued event, in order,
    /// unless they wait for the landing. Drops subscribers that hung up.
    pub fn flush(&mut self) {
        if !self.staged {
            for e in std::mem::take(&mut self.queued) {
                self.subs.retain(|s| s.send(e.clone()).is_ok());
            }
        }
        self.settle();
    }

    /// Events wait from now on (`landed`).
    pub(crate) fn stage(&mut self) {
        self.staged = true;
    }

    /// What was staged landed, or (`ok` false) may not have: its events are sent, or dropped.
    pub(crate) fn landed(&mut self, ok: bool) {
        self.staged = false;
        if !ok {
            self.queued.clear();
        }
        self.flush();
    }

    /// Notes a notification at `now` (the monotonic clock), written later
    /// (`Engine::write_notifications`), never inside the step that found it; dropped if that
    /// step fails (`truncate`).
    pub fn notify(&mut self, n: notices::Note, now: Mono) {
        self.noted.push((n, now));
    }

    /// The open reports with what was noted counted in (tests).
    pub(crate) fn settled(&self) -> notices::Notices {
        let mut n = self.notices.clone();
        for (x, at) in &self.noted {
            n.note(x.clone(), *at);
        }
        n
    }

    /// Counts what was noted into the open reports: it stood (its transaction committed, or it
    /// was noted outside one).
    pub(crate) fn settle(&mut self) {
        for (n, at) in std::mem::take(&mut self.noted) {
            self.notices.note(n, at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // notes/notifications.md, Writing: what a failed transaction or step noted goes with
    // it (`truncate`); what stood is counted
    #[test]
    fn a_failed_steps_notes_go_with_it() {
        let mut ev = Events::default();
        let n = || notices::Note::callback("");
        ev.notify(n(), Mono(0));
        let m = ev.queued();
        ev.notify(n(), Mono(0));
        ev.truncate(m);
        ev.settle();
        assert_eq!(ev.notices.reports().map(|r| r.count).sum::<u64>(), 1);
    }
}
