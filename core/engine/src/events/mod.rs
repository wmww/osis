//! Engine events (notes/architecture.md §2): typed, sent on subscriber channels after the store
//! transaction is durable. The `osis` API builds watches on them; node-sync consumes local
//! commits from them. Notifications noted wait in memory (`notices`) until the node writes them.

pub mod notices;

use osis_base::{Ak, CommitId, Mono, Tid, Ts, Time};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

/// Where an applied commit came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Local,
    Remote,
}

/// Why aspects changed without a commit being applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// Validity changed (un-merge or re-merge, spec/validity.md §2).
    Validity,
    /// A delta reached its expiry (spec/history.md §9).
    Expiry,
    /// A purge request applied (spec/history.md §8).
    Purge,
    /// A late delta of an applied commit joined (spec/commits.md §4).
    LateDelta,
    /// This node lost read access and forgot the aspects (spec/keys.md §15 Lost access).
    LostAccess,
    /// This node forgot its local copy of a released thing (spec/sync-set.md §3).
    Released,
    /// A blob arrived that a read of these aspects had missed (spec/data-model.md §6).
    Fetched,
}

/// A commit whose listed form at one aspect may read otherwise (`Event::Commits`).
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A commit applied. `changed`: every `(tid, ak)` whose read may have changed. `purge_author`:
    /// its one purge author (`View::purge_author`).
    Applied { id: CommitId, origin: Origin, author: Tid, purge_author: Tid, ts: Ts, received: Time, changed: Vec<(Tid, Ak)> },
    /// Late deltas of applied commit `id` joined (reads they changed come as `Changed`).
    Joined { id: CommitId, origin: Origin, author: Tid, purge_author: Tid, ts: Ts, received: Time },
    /// Aspects changed outside a commit's application.
    Changed { cause: Cause, changed: Vec<(Tid, Ak)> },
    /// The role timeline's roster of `thing` may have changed.
    Roster { thing: Tid },
    /// A creation record arrived: `thing`'s mint-admin grant, the start of its roster.
    Created { thing: Tid },
    /// A reference index row naming each of these targets on that aspect appeared or went
    /// (`refs`): their backlinks changed. Only once a backlinks watch was asked for
    /// (`Engine::watch_references`).
    References(Arc<Vec<(Tid, Ak)>>),
    /// Ephemeral state changed in memory (notes/ephemeral.md): `id` is the ephemeral commit that
    /// carried the change.
    Ephemeral { id: CommitId, origin: Origin, author: Tid, purge_author: Tid, ts: Ts, received: Time, changed: Vec<(Tid, Ak)> },
    /// What these commits' parts on these aspects hold or are judged changed: new, turned valid or
    /// invalid, body arrived, dropped, purged (`Engine::commit_row` reads them), and ephemeral
    /// signals fired. One per transaction, or per fire; only once a commit watch was asked for
    /// (`Engine::watch_commits`).
    Commits(Arc<Vec<CommitChange>>),
}

/// Subscribers and the queue of events awaiting durability.
#[derive(Default)]
pub struct Events {
    subs: Vec<Sender<Event>>,
    queued: Vec<Event>,
    /// Notifications noted and not yet written.
    pub notices: notices::Notices,
}

/// A world copy's (notes/test-harnesses.md, Copied worlds): the queue and the notifications as
/// they are, no subscriber (a copy's owner subscribes again).
impl Clone for Events {
    fn clone(&self) -> Events {
        Events { subs: Vec::new(), queued: self.queued.clone(), notices: self.notices.clone() }
    }
}

impl Events {
    pub fn subscribe(&mut self) -> Receiver<Event> {
        let (tx, rx) = channel();
        self.subs.push(tx);
        rx
    }

    /// Tests only (world copies): `subscribe` whose receiver holds `pending` first, the events a
    /// copied receiver had not read.
    #[doc(hidden)]
    pub fn test_subscribe_with(&mut self, pending: Vec<Event>) -> Receiver<Event> {
        let (tx, rx) = channel();
        for e in pending {
            let _ = tx.send(e);
        }
        self.subs.push(tx);
        rx
    }

    /// Queues an event; sent by `flush` once the transaction is durable.
    pub fn queue(&mut self, e: Event) {
        self.queued.push(e);
    }

    /// The number of events queued (`truncate`).
    pub(crate) fn queued(&self) -> usize {
        self.queued.len()
    }

    /// Drops the events queued after the first `n` (the transaction or step that queued them
    /// failed).
    pub(crate) fn truncate(&mut self, n: usize) {
        self.queued.truncate(n);
    }

    /// Sends every queued event, in order; drops subscribers that hung up.
    pub fn flush(&mut self) {
        for e in std::mem::take(&mut self.queued) {
            self.subs.retain(|s| s.send(e.clone()).is_ok());
        }
    }

    /// Notes a notification at `now` (the monotonic clock), written later
    /// (`Engine::write_notifications`), never inside the step that found it.
    pub fn notify(&mut self, n: notices::Note, now: Mono) {
        self.notices.note(n, now);
    }
}
