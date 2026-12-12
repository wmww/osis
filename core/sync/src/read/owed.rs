//! What read owes each source (spec/sync-judgement.md §4 Deletes, §5): the acts its
//! judgements hold toward it (`Act::toward`), keyed by (S, commit, act) under the source's record,
//! never by connection. A judgement reads the record's facts alone (what its stream showed, its
//! head and class, its membership of S), so a reconnect moves none; an act goes on the record's
//! connection once its digests agree (`Ground::connected`), and again on the next one while it
//! is not done: a request once taken (a Delete answered 0; refused, it goes on the next
//! connection), anything else once carried out (a deposit,
//! a logging again; a Fetch, whose answer is streams', goes on each connection while the body
//! is still missing there). One owed only while the source is full (`Act::needs_full`) goes only
//! on a connection the source told so. A restart judges every body again.
//!
//! Bound: an act is owed exactly while some judgement's value holds it (added and removed with
//! the value), so the acts per source are what its `known` rows and S's must-hold bodies give,
//! as `RECORD_BUDGET` bounds them; a peer that never answers holds its acts at `Sent` and adds
//! none. Requests out per connection go with the connection (`closed`).

use super::judge::Act;
use crate::types::Unit;
use crate::session::RequestId;
use crate::store::Source;
use crate::types::ConnId;
use osis_base::memo::{Effects, Stamped};
use osis_engine::sync::BodyId;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// One act owed: under S, for a body (`Some`) or a piece, freed link or certificate blob.
pub(crate) type Key = (Unit, Option<BodyId>, Act);

/// Where an owed act stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Waiting,
    /// Carried out on this connection, its answer not in.
    Sent(ConnId),
    Done,
}

/// The connection a source's acts go on, and the units of its acts owed only while full that
/// the source told it is full for there.
pub(crate) type On = (Option<ConnId>, Arc<BTreeSet<Unit>>);

#[derive(Clone)]
pub(crate) struct Owed {
    /// Per source, the acts owed and where each stands: stamped, so `on` reads a source's acts
    /// and is due when one is owed or moves.
    pub by: Stamped<Source, BTreeMap<Key, State>>,
    /// Per connection, the requests out and the act each answers.
    out: BTreeMap<ConnId, BTreeMap<RequestId, (Source, Key)>>,
    /// Per source owed something, where its acts go (`On`): a take, a release, an agreement, a
    /// `full` moving or its acts owed only while full moving (`wanted_full`) makes it due.
    pub on: Effects<Source, On>,
    /// Per source, the units of its acts owed only while full and not done: stamped, so `on`
    /// reads it. How many such acts each has: `full_count`.
    pub wanted_full: Stamped<Source, BTreeSet<Unit>>,
    full_count: BTreeMap<(Source, Unit), usize>,
}

impl Default for Owed {
    fn default() -> Self {
        Owed { by: Stamped::named("read: acts owed"), out: BTreeMap::new(), on: Effects::new("read: owed"), wanted_full: Stamped::named("read: owed while full"), full_count: BTreeMap::new() }
    }
}

impl Owed {
    /// A judgement came to hold act `k` toward its source.
    pub fn add(&mut self, k: Key) {
        let Some(at) = k.2.toward() else { return };
        if !self.by.get(&at).is_some_and(|m| m.contains_key(&k)) {
            self.count_full(at, &k, true);
            self.by.update(at, |m| {
                let mut m = m.unwrap_or_default();
                m.insert(k, State::Waiting);
                Some(m)
            });
        }
        self.on.want(at);
    }

    /// No judgement holds act `k` any more.
    pub fn remove(&mut self, k: &Key) {
        let Some(at) = k.2.toward() else { return };
        let Some(st) = self.by.get(&at).and_then(|m| m.get(k)).copied() else { return };
        let mut empty = false;
        self.by.update(at, |m| {
            let mut m = m.unwrap_or_default();
            m.remove(k);
            empty = m.is_empty();
            (!empty).then_some(m)
        });
        if st != State::Done {
            self.count_full(at, k, false);
        }
        if empty {
            self.on.unwant(&at);
        }
    }

    /// Every act owed under S goes (S no longer read here).
    pub fn forget(&mut self, s: &Unit) {
        let keys: Vec<Key> = self.by.values().flat_map(|m| m.keys().filter(|k| k.0 == *s).cloned()).collect();
        for k in keys {
            self.remove(&k);
        }
    }

    /// The sources whose acts may go now: what they are owed, or where they go, moved.
    pub fn due(&mut self) -> Vec<Source> {
        self.on.due()
    }

    /// One more (`up`) or one fewer act `k` toward `at` owed and not done: counted in
    /// `wanted_full` where it is owed only while full.
    fn count_full(&mut self, at: Source, k: &Key, up: bool) {
        if !k.2.needs_full() {
            return;
        }
        let n = self.full_count.entry((at, k.0)).or_default();
        *n = if up { *n + 1 } else { n.saturating_sub(1) };
        let n = *n;
        if n == 0 {
            self.full_count.remove(&(at, k.0));
        }
        // the set `on` reads moves only as a unit comes or goes
        if (up && n == 1) || n == 0 {
            self.wanted_full.update(at, |m| {
                let mut m = m.unwrap_or_default();
                if n == 0 {
                    m.remove(&k.0);
                } else {
                    m.insert(k.0);
                }
                (!m.is_empty()).then_some(m)
            });
        }
    }

    /// Act `k` toward `at` stands at `st` now.
    pub fn set(&mut self, at: Source, k: &Key, st: State) {
        let Some(was) = self.by.get(&at).and_then(|m| m.get(k)).copied() else { return };
        if was == st {
            return;
        }
        self.by.update(at, |m| {
            let mut m = m.unwrap_or_default();
            m.insert(k.clone(), st);
            Some(m)
        });
        if was != State::Done && st == State::Done {
            self.count_full(at, k, false);
        }
    }

    /// Request `id` on `conn` carrying act `k` toward `at` is out.
    pub fn sent(&mut self, conn: ConnId, id: RequestId, at: Source, k: Key) {
        self.out.entry(conn).or_default().insert(id, (at, k));
    }

    /// The answer to request `id` on `conn` came: its act is done once `taken`; refused (for now
    /// or for good), it stays owed and goes again on the record's next connection, as before
    /// it was answered.
    pub fn answered(&mut self, conn: ConnId, id: RequestId, taken: bool) {
        let Some((at, k)) = self.out.get_mut(&conn).and_then(|m| m.remove(&id)) else { return };
        if taken {
            self.set(at, &k, State::Done);
        }
    }

    /// `conn` ended: what it carried and was not answered goes on the record's next connection.
    pub fn closed(&mut self, conn: ConnId) {
        self.out.remove(&conn);
    }

    /// Tests: the acts owed, not done.
    pub fn pending(&self) -> usize {
        self.by.values().flat_map(|m| m.values()).filter(|st| **st != State::Done).count()
    }
}
