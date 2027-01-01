//! What a local commit is stamped (spec/crdt.md §2.2 Next stamp). It reads no clock of its own: a
//! step stamps and judges at one time (`Core::now`, the wall clock as the step began).

use super::Core;
use osis_base::{ActorId, Tid, Time, Ts};
use std::collections::HashMap;

/// The latest `ts` of each actor's commits and successions held, but the public's, and of what this node wrote as it
/// and holds nowhere (an ephemeral signal). In memory: an open reads it from what is held.
#[derive(Clone, Default)]
pub struct Latest(HashMap<ActorId, Ts>);

impl Latest {
    /// Something of `by`'s stamped `ts` is held, or was made here. The public's is anybody's: to stamp above it would tell of what
    /// its writer holds, and who writes as the public has no order to keep.
    pub(crate) fn note(&mut self, by: ActorId, ts: Ts) {
        if by == ActorId::PUBLIC {
            return;
        }
        let last = self.0.entry(by).or_insert(ts);
        *last = ts.max(*last);
    }

    /// Nothing of `by`'s is held any more.
    pub(crate) fn forget(&mut self, by: &ActorId) {
        self.0.remove(by);
    }
}

/// The least `ts` at `now` or later above `last`. One that exhausts the 16 logical bits within a
/// millisecond moves to the next instead of waiting.
fn above(last: Ts, now: Time) -> Ts {
    let ts = if now > last.wall_ms() {
        Ts::make(now, 0)
    } else if last.logical() < 0xffff {
        Ts::make(last.wall_ms(), last.logical() + 1)
    } else {
        Ts::make(last.wall_ms().saturating_add(1), 0)
    };
    // Beyond 2^47 ms (year 6429) the clock stops advancing.
    ts.unwrap_or(last)
}

impl Core {
    /// A fresh `ts` for what `by` writes now on `things`: above all held there and all of `by`'s.
    ///
    /// Invariant: it follows from nothing else the node holds. Whoever shares a thing with one of the
    /// node's actors could else set what another of them stamps, and know both for one node's.
    pub(crate) fn next_ts(&mut self, by: ActorId, things: impl IntoIterator<Item = Tid>) -> Ts {
        let ts = self.peek_ts(by, things);
        self.latest.note(by, ts);
        ts
    }

    /// The `ts` `next_ts` would give.
    pub(crate) fn peek_ts(&self, by: ActorId, things: impl IntoIterator<Item = Tid>) -> Ts {
        let on = things.into_iter().filter_map(|t| Some(self.ix.by_thing.get(&t)?.last()?.0));
        above(on.chain(self.latest.0.get(&by).copied()).max().unwrap_or_default(), self.now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec/crdt.md §2.2: the wall clock where that is later, else one logical step on; 16 logical
    // bits, and exhausting them moves to the next millisecond.
    #[test]
    fn the_next_stamp() {
        let ts = |w, l| Ts::make(Time(w), l).unwrap();
        assert_eq!(above(Ts::default(), Time(1000)), ts(1000, 0));
        assert_eq!(above(ts(1000, 0), Time(1000)), ts(1000, 1));
        assert_eq!(above(ts(5000, 7), Time(1000)), ts(5000, 8));
        assert_eq!(above(ts(5000, 7), Time(6000)), ts(6000, 0));
        assert_eq!(above(ts(1000, 0xffff), Time(1000)), ts(1001, 0));
    }
}
