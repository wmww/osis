//! A round guard for loops that run to a fixpoint, in every build: one that does not come to rest within the
//! bound of its size ends in an error naming itself and its last rounds' progress. So input that keeps two rules
//! undoing each other costs a bounded amount of work and fails what it is part of, and never hangs a node.

use std::collections::VecDeque;
use std::fmt::Debug;

/// Rounds whose progress an error shows (minor consequence: message length; at 0 it shows none,
/// at infinity every round a hang made).
const SHOWN: usize = 4;

/// One run of a loop: call `round` once per round with what the round did.
pub struct LoopGuard<T> {
    name: &'static str,
    rounds: u64,
    /// The bound last derived from the loop's size, and that size described.
    bound: Option<(u64, String)>,
    recent: VecDeque<T>,
}

/// A loop past its bound: its name, its size and its last rounds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endless(pub String);

impl std::fmt::Display for Endless {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Endless {}

impl<T: Debug> LoopGuard<T> {
    pub fn new(name: &'static str) -> LoopGuard<T> {
        LoopGuard { name, rounds: 0, bound: None, recent: VecDeque::new() }
    }

    /// One more round, which did `progress`. `bound` gives the most rounds a loop of its size
    /// can take, and that size described: derived after the first round and again whenever
    /// passed (the size may grow while the loop runs), an error when the loop is past it still.
    /// Each round is a `testenv::checkpoint` at the caller.
    #[track_caller]
    pub fn round(&mut self, progress: T, bound: impl Fn() -> (u64, String)) -> Result<(), Endless> {
        if cfg!(debug_assertions) {
            crate::testenv::checkpoint();
        }
        self.rounds += 1;
        if self.recent.len() == SHOWN {
            self.recent.pop_front();
        }
        self.recent.push_back(progress);
        if self.rounds < 2 || self.bound.as_ref().is_some_and(|(b, _)| self.rounds <= *b) {
            return Ok(());
        }
        let (b, size) = bound();
        if self.rounds > b {
            return Err(Endless(format!("{}: {} rounds, past its bound of {b} ({size}); the last rounds' progress, oldest first: {:?}", self.name, self.rounds, self.recent)));
        }
        self.bound = Some((b, size));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // notes/test-harnesses.md, Loop guards. A loop within its bound runs
    // on, the bound derived again when passed as the size grows; past it the error names the loop,
    // its size and its last rounds.
    #[test]
    fn past_its_bound_a_loop_ends_naming_its_last_rounds() {
        let size = std::cell::Cell::new(3);
        let mut g = LoopGuard::new("probe loop");
        for r in 0..6 {
            if r == 3 {
                size.set(6);
            }
            g.round(r, || (size.get(), format!("size {}", size.get()))).unwrap();
        }
        let Endless(msg) = g.round(6, || (size.get(), format!("size {}", size.get()))).expect_err("past its bound");
        assert!(msg.starts_with("probe loop: 7 rounds, past its bound of 6 (size 6)") && msg.ends_with("[3, 4, 5, 6]"), "{msg}");
        // a loop may take exactly its bound, checked from its second round
        for b in [1, 2] {
            let mut g = LoopGuard::new("probe loop");
            for r in 0..b {
                g.round(r, || (b, String::new())).unwrap();
            }
            assert!(g.round(b, || (b, String::new())).is_err(), "bound {b}");
        }
    }
}
