//! What read owes each source (spec/sync-judgement.md §4 Deletes, §5): the acts its
//! judgements hold toward it (`Act::toward`), keyed by (S, commit, act) under the source's record,
//! never by connection. A judgement reads the record's facts alone (what its stream showed, its
//! class, its membership of S), so a reconnect moves none; an act goes on the record's
//! connection once it runs (`Ground::connected`), and again on the next one while it
//! is not done: a request once taken (a Delete answered 0; refused, it goes on the next
//! connection), anything else once carried out (a logging
//! again; a Fetch, whose answer is streams', goes on each connection while the body
//! is still missing there). A Delete waits while no actor of this side there may sign it, and goes once one may. A
//! restart judges every body again.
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

/// One act owed: under S, for a body (`Some`) or a piece, freed link or certificate blob.
pub(crate) type Key = (Unit, Option<BodyId>, Act);

/// Whether `k` is a Delete, which an actor signs.
pub(crate) fn signed(k: &Key) -> bool {
    matches!(k.2, Act::Delete { .. } | Act::DeleteFreed { .. })
}

/// Where an owed act stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Waiting,
    /// Carried out on this connection, its answer not in.
    Sent(ConnId),
    Done,
}

#[derive(Clone)]
pub(crate) struct Owed {
    /// Per source, the acts owed: stamped, so `on` reads a source's acts and is due when one
    /// comes to be owed. Where each stands (`state`) moves nothing: only a connection does.
    pub by: Stamped<Source, BTreeSet<Key>>,
    pub state: BTreeMap<Key, State>,
    /// Per connection, the requests out and the act each answers.
    out: BTreeMap<ConnId, BTreeMap<RequestId, Key>>,
    /// Per source owed something, the connection its acts go on, and the units of which a Delete may not be signed there: a take,
    /// a release, an agreement or a grant to an actor of this side makes it due.
    pub on: Effects<Source, Option<(ConnId, BTreeSet<Unit>)>>,
}

impl Default for Owed {
    fn default() -> Self {
        Owed { by: Stamped::new("read: acts owed"), state: BTreeMap::new(), out: BTreeMap::new(), on: Effects::new("read: owed") }
    }
}

impl Owed {
    /// A judgement came to hold act `k` toward its source.
    pub fn add(&mut self, k: Key) {
        let Some(at) = k.2.toward() else { return };
        if !self.state.contains_key(&k) {
            self.state.insert(k.clone(), State::Waiting);
            self.by.update(at, |m| {
                let mut m = m.unwrap_or_default();
                m.insert(k);
                Some(m)
            });
        }
        self.on.want(at);
    }

    /// No judgement holds act `k` any more.
    pub fn remove(&mut self, k: &Key) {
        let Some(at) = k.2.toward() else { return };
        if self.state.remove(k).is_none() {
            return;
        }
        let mut empty = false;
        self.by.update(at, |m| {
            let mut m = m.unwrap_or_default();
            m.remove(k);
            empty = m.is_empty();
            (!empty).then_some(m)
        });
        if empty {
            self.on.unwant(&at);
        }
    }

    /// Every act owed under S goes (S no longer read here).
    pub fn forget(&mut self, s: &Unit) {
        // (from the least key of S)
        let keys: Vec<Key> = self.state.range((*s, None, Act::Log)..).map(|x| x.0).take_while(|k| k.0 == *s).cloned().collect();
        for k in keys {
            self.remove(&k);
        }
    }

    /// The sources whose acts may go now: what they are owed, or where they go, moved.
    pub fn due(&mut self) -> Vec<Source> {
        self.on.due()
    }

    /// Act `k` stands at `st` now.
    pub fn set(&mut self, k: &Key, st: State) {
        if let Some(x) = self.state.get_mut(k) {
            *x = st;
        }
    }

    /// Request `id` on `conn` carrying act `k` is out.
    pub fn sent(&mut self, conn: ConnId, id: RequestId, k: Key) {
        self.out.entry(conn).or_default().insert(id, k);
    }

    /// The answer to request `id` on `conn` came: its act is done once `taken`; refused (for now
    /// or for good), it stays owed and goes again on the record's next connection, as before
    /// it was answered.
    pub fn answered(&mut self, conn: ConnId, id: RequestId, taken: bool) {
        let Some(k) = self.out.get_mut(&conn).and_then(|m| m.remove(&id)) else { return };
        if taken {
            self.set(&k, State::Done);
        }
    }

    /// `conn` ended: what it carried and was not answered goes on the record's next connection.
    pub fn closed(&mut self, conn: ConnId) {
        self.out.remove(&conn);
    }

    /// Tests: the acts owed, not done.
    pub fn pending(&self) -> usize {
        self.state.values().filter(|st| **st != State::Done).count()
    }
}
