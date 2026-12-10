//! The HLC (spec/crdt.md §2.2) over the step's time (`Core::now`, the wall clock as the step
//! began): `max(time, last ts seen)`, `logical` incremented on equal `wall_ms`. A writer that
//! exhausts the 16 logical bits within one millisecond moves to the next millisecond instead of
//! waiting. It reads no clock of its own: a step stamps and judges at one time.

use osis_base::{Ts, Time};

#[derive(Clone)]
pub struct Hlc {
    last: Ts,
}

impl Hlc {
    pub fn new(last: Ts) -> Hlc {
        Hlc { last }
    }

    pub fn last(&self) -> Ts {
        self.last
    }

    /// A fresh `ts` for a local commit at time `w`, above every `ts` seen.
    pub fn next(&mut self, w: Time) -> Ts {
        let ts = self.peek(w);
        self.last = ts;
        ts
    }

    /// The `ts` `next` would give at `w`.
    pub fn peek(&self, w: Time) -> Ts {
        let l = self.last;
        let ts = if w > l.wall_ms() {
            Ts::make(w, 0)
        } else if l.logical() < 0xffff {
            Ts::make(l.wall_ms(), l.logical() + 1)
        } else {
            Ts::make(l.wall_ms().saturating_add(1), 0)
        };
        // Beyond 2^47 ms (year 6429) the clock stops advancing.
        ts.unwrap_or(l)
    }

    /// A received commit's `ts` (not parked) advances the clock.
    pub fn observe(&mut self, ts: Ts) {
        if ts > self.last {
            self.last = ts;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec/crdt.md §2.2: ts = max(wall, last seen), logical incremented on equal wall_ms.
    #[test]
    fn hlc_rules() {
        let mut h = Hlc::new(Ts::default());
        let a = h.next(Time(1000));
        assert_eq!((a.wall_ms(), a.logical()), (Time(1000), 0));
        let b = h.next(Time(1000));
        assert_eq!((b.wall_ms(), b.logical()), (Time(1000), 1));
        h.observe(Ts::make(Time(5000), 7).unwrap());
        let d = h.next(Time(1000));
        assert_eq!((d.wall_ms(), d.logical()), (Time(5000), 8));
        assert_eq!(h.next(Time(6000)), Ts::make(Time(6000), 0).unwrap());
    }

    // spec/crdt.md §2.2: 16 logical bits; exhausting them moves to the next millisecond.
    #[test]
    fn hlc_logical_exhaustion() {
        let mut h = Hlc::new(Ts::make(Time(1000), 0xffff).unwrap());
        assert_eq!(h.next(Time(1000)), Ts::make(Time(1001), 0).unwrap());
    }
}
