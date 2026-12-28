//! Relay-only entries at a node keeping a unit in a blind store (spec/sync-store.md §6 Relay-only): admitted
//! by prefix expiry and size, counted against a per-unit rate, and taken once per blob within
//! its expiry window (a repeat is dropped: a Stream is never answered).

use crate::msg::Code;
use osis_base::format::{MAX_DRIFT_MS, MAX_RELAY_BLOB};
use osis_blob::UnitName;
use osis_base::BlobId;
use std::collections::{BTreeSet, HashMap, HashSet};

/// What becomes of a relay-only entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayVerdict {
    /// New: push it to the others sharing the unit.
    Push,
    /// Taken already within its window, or at or below the unit's floor: dropped.
    Seen,
    /// Dropped by a rule (spec/sync-store.md §6 Relay-only), the code naming which; nobody is told.
    Refused(Code),
}

/// Per-unit relay rate (spec/sync-store.md §6 rate limits). Resource bound: each relay is pushed to
/// every other node sharing the unit (0: no ephemeral signals; infinity: a writer or a replayer of stamped
/// blobs sends traffic at line rate times subscribers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelayLimits {
    /// Relays per unit and window.
    pub count: u32,
    /// Relayed bytes per unit and window.
    pub bytes: u64,
    pub window_ms: u64,
}

impl Default for RelayLimits {
    fn default() -> RelayLimits {
        RelayLimits { count: 6_000, bytes: 32 << 20, window_ms: 60_000 }
    }
}

/// Where a relay-only entry came from: `peer` the connection it came on (`None`: this node's
/// own), `of` how many sources share S here now (its connections and this node). Each source
/// takes at most an equal share of S's rate, so one flooding source (a writer, or a peer passing
/// on a writer's flood) never starves the others' signals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelaySource {
    pub peer: Option<u64>,
    pub of: usize,
}

/// Relayed (unit, blob) pairs remembered until their prefix expiry, node-wide. Resource bound:
/// past it the earliest-expiring pair is forgotten and its expiry becomes its unit's floor, at
/// or below which that unit's relay-only blobs are dropped (spec/sync-store.md §6 Taken once), so
/// no replay is pushed twice; 0: every relay is dropped once one was; infinity: memory grows with
/// every relay of the last two hours. Each pair costs about 200 bytes (a hash-set and a B-tree entry): 13 MiB at the bound.
pub const MAX_RELAY_SEEN: usize = 1 << 16;

/// The relay state of one node (in memory; a restart forgets it).
#[derive(Clone, Debug)]
pub struct RelayGate {
    pub limits: RelayLimits,
    seen: HashSet<(UnitName, BlobId)>,
    by_expiry: BTreeSet<(u64, UnitName, BlobId)>,
    window: u64,
    used: HashMap<UnitName, (u32, u64)>,
    /// What each source used of its unit's rate this window.
    shares: HashMap<(UnitName, Option<u64>), (u32, u64)>,
    /// Per unit, the greatest expiry forgotten past `MAX_RELAY_SEEN` (one per unit that
    /// overflowed; a past floor drops nothing an unexpired blob could be).
    floor: HashMap<UnitName, u64>,
}

impl Default for RelayGate {
    fn default() -> RelayGate {
        RelayGate::new(RelayLimits::default())
    }
}

impl RelayGate {
    pub fn new(limits: RelayLimits) -> RelayGate {
        RelayGate { limits, seen: HashSet::new(), by_expiry: BTreeSet::new(), window: 0, used: HashMap::new(), shares: HashMap::new(), floor: HashMap::new() }
    }

    /// Admits a stamped relay-only blob of `size` bytes with prefix expiry `expiry` at wall
    /// `now` (spec/sync-store.md §6): too large, without an expiry, expired or expiring more than
    /// `2 × MAX_DRIFT` ahead (a writer's `ts` at most `MAX_DRIFT` ahead, plus its window) is
    /// refused; a repeat within its window, or one expiring at or below the unit's floor, is
    /// `Seen`; past the unit's rate, or past `from`'s equal share of it, code 4.
    pub fn admit(&mut self, unit: &UnitName, from: RelaySource, blob_id: &BlobId, size: usize, expiry: Option<u64>, now: u64) -> RelayVerdict {
        if size > MAX_RELAY_BLOB {
            return RelayVerdict::Refused(Code::TOO_LARGE);
        }
        let Some(t) = expiry else { return RelayVerdict::Refused(Code::REFUSED) };
        if t <= now {
            return RelayVerdict::Refused(Code::EXPIRED);
        }
        if t > now.saturating_add(2 * MAX_DRIFT_MS) {
            return RelayVerdict::Refused(Code::REFUSED);
        }
        while let Some(first) = self.by_expiry.first().copied()
            && first.0 <= now
        {
            self.by_expiry.pop_first();
            self.seen.remove(&(first.1, first.2));
        }
        if self.seen.contains(&(*unit, *blob_id)) || self.floor.get(unit).is_some_and(|f| t <= *f) {
            return RelayVerdict::Seen;
        }
        let w = now / self.limits.window_ms.max(1);
        if w != self.window {
            self.window = w;
            self.used.clear();
            self.shares.clear();
        }
        let size = size as u64;
        let of = from.of.max(1);
        let (count, bytes) = (self.limits.count.div_ceil(of as u32), self.limits.bytes.div_ceil(of as u64));
        let used = self.used.get(unit).copied().unwrap_or((0, 0));
        let share = self.shares.get(&(*unit, from.peer)).copied().unwrap_or((0, 0));
        if used.0 >= self.limits.count || used.1.saturating_add(size) > self.limits.bytes || share.0 >= count || share.1.saturating_add(size) > bytes {
            return RelayVerdict::Refused(Code::RATE_LIMITED);
        }
        self.used.insert(*unit, (used.0 + 1, used.1.saturating_add(size)));
        self.shares.insert((*unit, from.peer), (share.0 + 1, share.1.saturating_add(size)));
        self.seen.insert((*unit, *blob_id));
        self.by_expiry.insert((t, *unit, *blob_id));
        if self.seen.len() > MAX_RELAY_SEEN
            && let Some(first) = self.by_expiry.pop_first()
        {
            self.seen.remove(&(first.1, first.2));
            // the earliest of every pair held, so above the unit's floor: no pair below it is
            // admitted, and every one held before it was set expired or went first
            self.floor.insert(first.1, first.0);
        }
        RelayVerdict::Push
    }

    /// Admitted `blob_id` did not open as it was given: another source may give it so that it does. What it took of
    /// its source's share stays taken.
    ///
    /// Invariant: a blob given falsely, under a wrap that is not its own, keeps out no other source's giving of it.
    pub fn untake(&mut self, unit: &UnitName, blob_id: &BlobId, expiry: Option<u64>) {
        self.seen.remove(&(*unit, *blob_id));
        if let Some(t) = expiry {
            self.by_expiry.remove(&(t, *unit, *blob_id));
        }
    }

    /// Pairs remembered (tests).
    #[cfg(test)]
    pub fn remembered(&self) -> usize {
        self.seen.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_000_000_000;
    /// The node's own sends, its only source of S.
    const ME: RelaySource = RelaySource { peer: None, of: 1 };

    fn id(n: u32) -> BlobId {
        let mut b = [0u8; 32];
        b[..4].copy_from_slice(&n.to_le_bytes());
        BlobId(b)
    }

    // spec/sync-store.md §6 (relay-only): a replay within the window is pushed once; expiry,
    // size and rate bound what one replayer can make a node push
    #[test]
    fn replay_pushed_once_and_bounded() {
        let mut g = RelayGate::new(RelayLimits { count: 3, bytes: 1 << 20, window_ms: 60_000 });
        let l = UnitName([1; 33]);
        let t = Some(NOW + MAX_DRIFT_MS);
        assert_eq!(g.admit(&l, ME, &id(0), 100, t, NOW), RelayVerdict::Push);
        for _ in 0..1000 {
            assert_eq!(g.admit(&l, ME, &id(0), 100, t, NOW + 1), RelayVerdict::Seen, "a replay floods nobody");
        }
        assert_eq!(g.admit(&l, ME, &id(1), MAX_RELAY_BLOB + 1, t, NOW), RelayVerdict::Refused(Code::TOO_LARGE));
        assert_eq!(g.admit(&l, ME, &id(1), 100, None, NOW), RelayVerdict::Refused(Code::REFUSED));
        assert_eq!(g.admit(&l, ME, &id(1), 100, Some(NOW), NOW), RelayVerdict::Refused(Code::EXPIRED));
        assert_eq!(g.admit(&l, ME, &id(1), 100, Some(NOW + 2 * MAX_DRIFT_MS + 1), NOW), RelayVerdict::Refused(Code::REFUSED), "far future");
        assert_eq!(g.admit(&l, ME, &id(1), 100, t, NOW), RelayVerdict::Push);
        assert_eq!(g.admit(&l, ME, &id(2), 100, t, NOW), RelayVerdict::Push);
        assert_eq!(g.admit(&l, ME, &id(3), 100, t, NOW), RelayVerdict::Refused(Code::RATE_LIMITED), "the unit's rate");
        assert_eq!(g.admit(&UnitName([2; 33]), ME, &id(3), 100, t, NOW), RelayVerdict::Push, "per unit");
        assert_eq!(g.admit(&l, ME, &id(3), 100, t, NOW + 60_000), RelayVerdict::Push, "next window");
        // past its expiry the pair is forgotten (and the blob refused as expired)
        assert_eq!(g.admit(&l, ME, &id(0), 100, t, NOW + MAX_DRIFT_MS), RelayVerdict::Refused(Code::EXPIRED));
        assert_eq!(g.admit(&l, ME, &id(9), 100, Some(NOW + 3 * MAX_DRIFT_MS), NOW + MAX_DRIFT_MS + 120_000), RelayVerdict::Push);
        assert_eq!(g.remembered(), 1, "expired pairs are forgotten");
    }

    // spec/sync-store.md §6 (taken once): the memory is bounded; past it the earliest-expiring pair
    // goes and its expiry becomes the unit's floor, at or below which its blobs are dropped
    #[test]
    fn remembered_pairs_bounded_by_a_floor() {
        let mut g = RelayGate::new(RelayLimits { count: u32::MAX, bytes: u64::MAX, window_ms: 60_000 });
        let l = UnitName([1; 33]);
        for n in 0..(MAX_RELAY_SEEN as u32 + 10) {
            assert_eq!(g.admit(&l, ME, &id(n), 10, Some(NOW + 1_000 + u64::from(n)), NOW), RelayVerdict::Push);
        }
        assert_eq!(g.remembered(), MAX_RELAY_SEEN);
        assert_eq!(g.admit(&l, ME, &id(0), 10, Some(NOW + 1_000), NOW), RelayVerdict::Seen, "the earliest went: replayed, it is at the floor");
        assert_eq!(g.admit(&l, ME, &id(u32::MAX), 10, Some(NOW + 1_009), NOW), RelayVerdict::Seen, "a new blob at or below the floor");
        assert_eq!(g.admit(&UnitName([2; 33]), ME, &id(0), 10, Some(NOW + 1_000), NOW), RelayVerdict::Push, "the floor is per unit");
        assert_eq!(g.admit(&l, ME, &id(MAX_RELAY_SEEN as u32 + 5), 10, Some(NOW + 1_000 + MAX_RELAY_SEEN as u64 + 5), NOW), RelayVerdict::Seen);
        assert_eq!(g.admit(&l, ME, &id(u32::MAX - 1), 10, Some(NOW + 1_010 + MAX_RELAY_SEEN as u64), NOW), RelayVerdict::Push, "above the floor");
    }

    // spec/sync-store.md §6 (Relay-only): the unit's rate bounds its sources together, counts and
    // bytes, whatever share each holds; a source's share bounds its bytes too
    #[test]
    fn the_units_rate_bounds_every_source() {
        let mut g = RelayGate::new(RelayLimits { count: 4, bytes: 1_000, window_ms: 60_000 });
        let l = UnitName([1; 33]);
        let t = Some(NOW + MAX_DRIFT_MS);
        // two sources, each alone when it sent (`of` 1)
        let (a, b) = (RelaySource { peer: Some(1), of: 1 }, RelaySource { peer: Some(2), of: 1 });
        for n in 0..4u32 {
            assert_eq!(g.admit(&l, a, &id(n), 10, t, NOW), RelayVerdict::Push);
        }
        assert_eq!(g.admit(&l, b, &id(10), 10, t, NOW), RelayVerdict::Refused(Code::RATE_LIMITED), "the unit's count");
        let next = NOW + 60_000;
        assert_eq!(g.admit(&l, a, &id(20), 600, t, next), RelayVerdict::Push);
        assert_eq!(g.admit(&l, b, &id(21), 600, t, next), RelayVerdict::Refused(Code::RATE_LIMITED), "the unit's bytes");
        let next = next + 60_000;
        let half = RelaySource { peer: Some(1), of: 2 };
        assert_eq!(g.admit(&l, half, &id(30), 300, t, next), RelayVerdict::Push);
        assert_eq!(g.admit(&l, half, &id(31), 300, t, next), RelayVerdict::Refused(Code::RATE_LIMITED), "the source's half of the bytes");
    }

    // spec/sync-store.md §6 (taken once): a pair is forgotten at its expiry
    #[test]
    fn a_pair_is_forgotten_at_its_expiry() {
        let mut g = RelayGate::default();
        let l = UnitName([1; 33]);
        assert_eq!(g.admit(&l, ME, &id(0), 10, Some(NOW + 5), NOW), RelayVerdict::Push);
        assert_eq!(g.admit(&l, ME, &id(1), 10, Some(NOW + MAX_DRIFT_MS), NOW + 5), RelayVerdict::Push);
        assert_eq!(g.remembered(), 1);
    }

    // spec/sync-store.md §6 (Relay-only): each source takes at most an equal share of S's rate, so
    // one flooding source leaves the others theirs
    #[test]
    fn a_flooding_source_leaves_the_others_their_share() {
        let mut g = RelayGate::new(RelayLimits { count: 10, bytes: 1 << 20, window_ms: 60_000 });
        let l = UnitName([1; 33]);
        let t = Some(NOW + MAX_DRIFT_MS);
        let (flood, honest) = (RelaySource { peer: Some(1), of: 2 }, RelaySource { peer: Some(2), of: 2 });
        let pushed = (0..100u32).filter(|n| g.admit(&l, flood, &id(*n), 100, t, NOW) == RelayVerdict::Push).count();
        assert_eq!(pushed, 5, "the flooder's half of S's rate");
        for n in 0..5u32 {
            assert_eq!(g.admit(&l, honest, &id(1_000 + n), 100, t, NOW), RelayVerdict::Push, "the other source's share stays");
        }
        assert_eq!(g.admit(&l, honest, &id(2_000), 100, t, NOW), RelayVerdict::Refused(Code::RATE_LIMITED), "its share, and S's rate, used up");
    }
}
