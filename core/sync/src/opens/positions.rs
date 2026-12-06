//! Reported positions (spec/sync-opens.md §6 Lost) and where a member rejoins: the shapes opens
//! and streams share. Streams, serving, says what the peer stored of this node's log, and pulling,
//! which joins the peer refused (`Reported`); opens folds it into `Positions` per connection and names a member's rejoin (`Rejoin`) in
//! `Moved::Joined`.

use crate::types::{ConnId, Cursor, Position};
use crate::types::Unit;
use std::collections::{BTreeMap, BTreeSet};

/// Where a member that joins a connection's stream reads the peer's log from (opens decides: it
/// saw the peer's Lost and the digest; spec/sync-opens.md §6 Where it stopped).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rejoin {
    /// From where this side's stream held it when it left (or the record holds it).
    Held,
    /// From a Lost's cursor (`Some`), or from the start (nothing kept of where it stopped).
    From(Option<Cursor>),
}

/// A reported position: what the peer stored of this node's log, as streams serving it learns it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reported {
    /// The peer's stream stands at this position: every member at the stream stands there.
    Stream(ConnId, Position, Cursor),
    /// A member joining stands at its own position (none: from the start).
    Member(ConnId, Unit, Option<(Position, Cursor)>),
    /// The member's join merged into the stream and the peer stored it: it follows `Stream` (one
    /// opened on the connection and not named by a join yet stays at none).
    Merged(ConnId, Unit),
    /// The peer answered this side's join of the member not shared: it closes keeping nothing
    /// (spec/sync-streams.md §4 Joining). No position.
    Refused(ConnId, Unit),
}

impl Reported {
    pub fn conn(&self) -> ConnId {
        match self {
            Reported::Stream(c, ..) | Reported::Member(c, ..) | Reported::Merged(c, _) | Reported::Refused(c, _) => *c,
        }
    }
}

/// One connection's reported positions, compact so a report costs O(1) whatever the members: the
/// stream's, and each member's own while it joins. A member's position is its own if it has one,
/// else the stream's; a unit that is no member has none.
#[derive(Clone, Debug, Default)]
pub struct Positions {
    stream: Option<(Position, Cursor)>,
    own: BTreeMap<Unit, Option<(Position, Cursor)>>,
    /// Members opened on the connection whose join the peer has not named yet: none of the
    /// peer's reports before its join can speak for them (it may not have known them open), so
    /// a merge does not move them to the stream.
    unnamed: BTreeSet<Unit>,
}

impl Positions {
    /// Takes a report; the unit whose position it moved (none: the stream's).
    pub fn take(&mut self, r: Reported) -> Option<Unit> {
        match r {
            Reported::Stream(_, p, c) => {
                if self.stream.as_ref().is_none_or(|(q, _)| *q < p) {
                    self.stream = Some((p, c));
                }
                None
            }
            Reported::Member(_, s, at) => {
                self.unnamed.remove(&s);
                self.own.insert(s, at);
                Some(s)
            }
            Reported::Merged(_, s) => {
                if !self.unnamed.contains(&s) {
                    self.own.remove(&s);
                }
                Some(s)
            }
            Reported::Refused(..) => None,
        }
    }

    /// Member S opened on this connection: it has no position until the peer's join names it
    /// (the stream's, a Pull's cursor included, says nothing of a member the peer had not opened
    /// when it reported it).
    pub fn opened(&mut self, s: Unit) {
        self.own.insert(s, None);
        self.unnamed.insert(s);
    }

    /// The member S left: a later join reports afresh.
    pub fn forget(&mut self, s: &Unit) {
        self.own.remove(s);
        self.unnamed.remove(s);
    }

    /// Member S's reported position.
    pub fn get(&self, s: &Unit) -> Option<&(Position, Cursor)> {
        match self.own.get(s) {
            Some(at) => at.as_ref(),
            None => self.stream.as_ref(),
        }
    }
}
