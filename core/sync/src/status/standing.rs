//! How a thing, or everything here, stands in sync (spec/sync-status.md §3), for the node or for an actor it serves, of
//! whom only what that one reads counts.
//!
//! **Everything** is kept by what moved: what each unit counts for is an `Effects` key, and only the sums are read. So
//! following it costs the units that moved, never the units held.

use super::{State, SyncStatus};
use crate::types::{Result, Unit};
use osis_base::ActorId;
use osis_base::memo::{Effects, Feed};
use std::collections::{BTreeMap, BTreeSet};

/// How a thing, or everything here, stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    /// Some unit of it has a source.
    pub connected: bool,
    pub state: State,
    /// A source of it is full or refusing.
    pub full: bool,
    /// While stranded: by whose writes.
    pub stranded_by: BTreeSet<ActorId>,
}

impl Standing {
    /// `stranded`, or else `synced`, or what having a source says.
    pub(crate) fn new(connected: bool, stranded: bool, synced: bool, full: bool, stranded_by: BTreeSet<ActorId>) -> Standing {
        let state = match (stranded, synced, connected) {
            (true, _, _) => State::Stranded,
            (_, true, _) => State::Synced,
            (_, _, true) => State::Syncing,
            _ => State::Unconnected,
        };
        Standing { connected, state, full, stranded_by }
    }
}

/// What one unit counts for in how everything stands; nothing by default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Counted {
    /// Not synced.
    waits: bool,
    connected: bool,
    full: bool,
    stranded: Option<BTreeSet<ActorId>>,
}

impl Counted {
    pub(crate) fn new(st: &SyncStatus, waits: bool) -> Counted {
        Counted { waits, connected: !st.sources.is_empty(), full: st.sources.values().any(|x| !x.waited()), stranded: st.stranded.clone() }
    }
}

/// How everything that counts for one asker stands, followed (`Node::everything`).
pub struct Everything {
    pub(crate) of: Option<ActorId>,
    /// The units synced, as they come and go; none before the first look.
    pub(crate) moved: Option<Feed<Unit>>,
    units: Effects<Unit, Counted>,
    waits: usize,
    connected: usize,
    full: usize,
    stranded: usize,
    by: BTreeMap<ActorId, usize>,
}

impl Everything {
    /// For the node, or an actor it serves.
    pub fn new(of: Option<ActorId>) -> Everything {
        Everything { of, moved: None, units: Effects::new("status: units of everything"), waits: 0, connected: 0, full: 0, stranded: 0, by: BTreeMap::new() }
    }

    /// Unit `s` came or went (`synced`).
    pub(crate) fn note(&mut self, s: Unit, synced: bool) {
        if synced {
            return self.units.want(s);
        }
        if let Some(was) = self.units.value(&s) {
            self.sum(&was, false);
        }
        self.units.unwant(&s);
    }

    /// Takes again what each unit that moved counts for.
    pub(crate) fn follow(&mut self, mut count: impl FnMut(&Unit) -> Result<Counted>) -> Result<Standing> {
        for s in self.units.due() {
            // (one failed before is forgotten there, so it goes here first)
            let had = self.units.value(&s);
            match self.units.try_settle(&s, || count(&s)) {
                Ok(None) => {}
                Ok(Some((was, now))) => {
                    was.iter().for_each(|c| self.sum(c, false));
                    self.sum(&now, true);
                }
                Err(e) => {
                    had.iter().for_each(|c| self.sum(c, false));
                    return Err(e);
                }
            }
        }
        Ok(Standing::new(self.connected > 0, self.stranded > 0, self.waits == 0, self.full > 0, self.by.keys().copied().collect()))
    }

    fn sum(&mut self, c: &Counted, add: bool) {
        let put = |n: &mut usize, on: bool| match add {
            true => *n += usize::from(on),
            false => *n = n.saturating_sub(usize::from(on)),
        };
        put(&mut self.waits, c.waits);
        put(&mut self.connected, c.connected);
        put(&mut self.full, c.full);
        put(&mut self.stranded, c.stranded.is_some());
        for a in c.stranded.iter().flatten() {
            let n = self.by.entry(*a).or_default();
            put(n, true);
            if *n == 0 {
                self.by.remove(a);
            }
        }
    }
}
