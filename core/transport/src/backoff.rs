//! Redial backoff (a P2P listener's relay registrations).

use crate::util::Rng;

/// Exponential backoff with seeded jitter: delay `n` is uniform in `[d/2, d]`, `d = min(base * 2^n, max)`.
#[derive(Clone, Debug)]
pub(crate) struct Backoff {
    base_ms: u64,
    max_ms: u64,
    attempt: u32,
    rng: Rng,
}

impl Backoff {
    /// Defaults for redialing a relay (provisional): 500 ms doubling to 60 s.
    pub fn new(seed: u64) -> Backoff {
        Backoff::with(500, 60_000, seed)
    }

    fn with(base_ms: u64, max_ms: u64, seed: u64) -> Backoff {
        Backoff { base_ms, max_ms, attempt: 0, rng: Rng::new(seed) }
    }

    pub fn next_delay_ms(&mut self) -> u64 {
        let d = self.base_ms.saturating_mul(1u64.checked_shl(self.attempt).unwrap_or(u64::MAX)).min(self.max_ms);
        self.attempt = self.attempt.saturating_add(1);
        d - self.rng.below(d / 2 + 1)
    }

    /// After a connection that worked.
    pub fn reset(&mut self) {
        self.attempt = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Reconnect policy: delays grow to the cap, jitter stays in [d/2, d], same seed same delays.
    #[test]
    fn backoff_grows_and_is_seeded() {
        let mut b = Backoff::with(100, 3000, 0);
        let d: Vec<u64> = (0..8).map(|_| b.next_delay_ms()).collect();
        for (i, &x) in d.iter().enumerate() {
            let cap = (100u64 << i).min(3000);
            assert!(x <= cap && x >= cap / 2, "{i}: {x}");
        }
        let mut b2 = Backoff::with(100, 3000, 0);
        assert_eq!(d, (0..8).map(|_| b2.next_delay_ms()).collect::<Vec<_>>());
        b.reset();
        assert!(b.next_delay_ms() <= 100);
        // both ends of [d/2, d] are drawn
        let firsts: std::collections::BTreeSet<u64> = (0..2000).map(|s| Backoff::with(100, 3000, s).next_delay_ms()).collect();
        assert_eq!((firsts.first(), firsts.last()), (Some(&50), Some(&100)));
    }
}
