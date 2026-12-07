//! The record-chain walk (spec/permissions.md §1.3 Mint admin): every walk up creation records goes through
//! `record_chain`, so the chain's stop rules live in one place. The chain goes up mint-admin links
//! with no length bound; it says nothing about authority, which is the role timeline's (a record
//! grant may be removed).

use crate::ids::{CreationRecord, Tid};

/// What a thing's creation record puts above it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RecordLink {
    /// An ordinary thing's mint admin: the record chain goes on to that admin.
    Admin(Tid),
    /// A thing minted with a key: the top of its chain.
    Key,
}

impl CreationRecord {
    /// What the record puts above its thing.
    pub fn record_link(&self) -> RecordLink {
        self.mint_admin().map_or(RecordLink::Key, RecordLink::Admin)
    }
}

/// One step of a record-chain walk. Every step but `Up` ends the walk.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChainStep {
    /// `thing`'s mint admin is `admin`, where the walk goes on.
    Up { thing: Tid, admin: Tid },
    /// `thing` is minted with a key: the top.
    Key(Tid),
    /// `thing`'s creation record is not known to the lookup.
    Unknown(Tid),
    /// The chain comes back to a thing it passed: the walk's first thing has no record chain.
    /// Only hand-made records loop (a tid hashes its record, its mint admin's tid in it).
    Cycle,
}

impl ChainStep {
    /// The thing this step is at (none for a cycle).
    pub fn thing(&self) -> Option<Tid> {
        match *self {
            ChainStep::Up { thing, .. } | ChainStep::Key(thing) | ChainStep::Unknown(thing) => Some(thing),
            ChainStep::Cycle => None,
        }
    }
}

/// The steps up `t`'s record chain, `t` first, with creation records looked up by `lookup`: one
/// `Up` per link, then the end (a thing minted with a key, an unknown record, or `Cycle`, found
/// within twice the chain's length by Brent's method, storing nothing per step).
pub fn record_chain<F: FnMut(&Tid) -> Option<RecordLink>>(t: Tid, lookup: F) -> RecordChain<F> {
    RecordChain { at: Some(t), looped: false, mark: t, power: 1, since: 0, lookup }
}

/// See `record_chain`.
pub struct RecordChain<F> {
    /// The next thing.
    at: Option<Tid>,
    /// The last step came back to `mark`: `Cycle` comes next.
    looped: bool,
    /// Brent's cycle check: a thing passed, moved up to the current one each `power` steps
    /// (`since` counts them), `power` doubling.
    mark: Tid,
    power: usize,
    since: usize,
    lookup: F,
}

impl<F: FnMut(&Tid) -> Option<RecordLink>> RecordChain<F> {
    /// The step that ends the walk.
    pub fn end(self) -> ChainStep {
        self.last().unwrap_or(ChainStep::Cycle)
    }
}

impl<F: FnMut(&Tid) -> Option<RecordLink>> Iterator for RecordChain<F> {
    type Item = ChainStep;
    fn next(&mut self) -> Option<ChainStep> {
        if std::mem::take(&mut self.looped) {
            return Some(ChainStep::Cycle);
        }
        let thing = self.at.take()?;
        Some(match (self.lookup)(&thing) {
            Some(RecordLink::Admin(admin)) => {
                self.since += 1;
                if admin == self.mark {
                    self.looped = true;
                } else {
                    if self.since == self.power {
                        (self.mark, self.power, self.since) = (admin, self.power.saturating_mul(2), 0);
                    }
                    self.at = Some(admin);
                }
                ChainStep::Up { thing, admin }
            }
            Some(RecordLink::Key) => ChainStep::Key(thing),
            None => ChainStep::Unknown(thing),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn tid(i: u8) -> Tid {
        Tid::from_bytes([i; crate::format::TID_LEN])
    }

    /// A chain of `n` things below `top`: `tid(1)` deepest, `tid(n)`'s mint admin `top`.
    fn chain(n: u8, top: Option<RecordLink>) -> BTreeMap<Tid, RecordLink> {
        let mut m: BTreeMap<Tid, RecordLink> = (1..n).map(|i| (tid(i), RecordLink::Admin(tid(i + 1)))).collect();
        m.insert(tid(n), RecordLink::Admin(tid(0)));
        if let Some(o) = top {
            m.insert(tid(0), o);
        }
        m
    }

    fn walk(m: &BTreeMap<Tid, RecordLink>, t: Tid) -> Vec<ChainStep> {
        record_chain(t, |x| m.get(x).copied()).collect()
    }

    #[test]
    fn each_end() {
        let ups = |n: u8| -> Vec<ChainStep> { (1..=n).map(|i| ChainStep::Up { thing: tid(i), admin: tid(if i == n { 0 } else { i + 1 }) }).collect() };
        let with = |n: u8, end: ChainStep| -> Vec<ChainStep> { ups(n).into_iter().chain([end]).collect() };
        assert_eq!(walk(&chain(3, Some(RecordLink::Key)), tid(1)), with(3, ChainStep::Key(tid(0))));
        assert_eq!(walk(&chain(3, None), tid(1)), with(3, ChainStep::Unknown(tid(0))));
        // the first thing itself a top, or unknown
        assert_eq!(walk(&chain(3, Some(RecordLink::Key)), tid(0)), vec![ChainStep::Key(tid(0))]);
        assert_eq!(walk(&BTreeMap::new(), tid(5)), vec![ChainStep::Unknown(tid(5))]);
        assert_eq!(record_chain(tid(1), |x| chain(2, Some(RecordLink::Key)).get(x).copied()).end(), ChainStep::Key(tid(0)));
    }

    #[test]
    fn long_chain_and_cycles() {
        // no length bound: a chain longer than any former limit walks to its top
        let m: BTreeMap<Tid, RecordLink> = (0..300u16).map(|i| (big(i), if i == 299 { RecordLink::Key } else { RecordLink::Admin(big(i + 1)) })).collect();
        let steps = walk(&m, big(0));
        assert_eq!((steps.len(), steps.last()), (300, Some(&ChainStep::Key(big(299)))));
        // a cycle ends, of any length and entered after any tail
        for (tail, len) in [(0u16, 1u16), (0, 2), (3, 1), (5, 7), (40, 33)] {
            let mut cyc: BTreeMap<Tid, RecordLink> = (0..tail + len - 1).map(|i| (big(i), RecordLink::Admin(big(i + 1)))).collect();
            cyc.insert(big(tail + len - 1), RecordLink::Admin(big(tail)));
            let steps = walk(&cyc, big(0));
            assert_eq!(steps.last(), Some(&ChainStep::Cycle), "tail {tail} len {len}");
            assert!(steps.len() <= 3 * usize::from(tail + len) + 2, "tail {tail} len {len}: {}", steps.len());
        }
    }

    fn big(i: u16) -> Tid {
        let mut b = [0; crate::format::TID_LEN];
        b[..2].copy_from_slice(&i.to_be_bytes());
        b[2] = 1;
        Tid::from_bytes(b)
    }
}
