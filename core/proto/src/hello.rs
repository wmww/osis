//! Hello and version negotiation (spec/wire.md §11.1), clock offset estimation (spec/sync-streams.md §1).

use crate::Error;
use crate::dec::{Fields, uint};
use crate::limits::{MAX_HELLO_FRAME, MAX_HELLO_VERSIONS};
use osis_base::{Limits, Value, cbor};

/// The protocol version this build speaks (spec/wire.md §11; separate from the format version).
pub const PROTOCOL_VERSION: u64 = 1;
/// Clock offsets beyond this are reported as a `clock_skew` notification (spec/sync-streams.md §1: "a few seconds").
pub const OFFSET_REPORT_MS: u64 = 5_000;
/// Clock samples kept (`ClockSamples`).
const MAX_SAMPLES: usize = 9;
/// Pongs before a clock offset is reported (one outlier among three moves nothing).
const MIN_PONGS: usize = 3;

/// `Hello := ["osis", [version+], wall_ms, challenge]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    /// Strictly ascending, 1 to 16 entries.
    pub versions: Vec<u64>,
    pub wall_ms: u64,
    pub challenge: [u8; 32],
}

impl Hello {
    pub fn new(wall_ms: u64, challenge: [u8; 32]) -> Hello {
        Hello { versions: vec![PROTOCOL_VERSION], wall_ms, challenge }
    }

    pub fn to_value(&self) -> Value {
        Value::List(vec![
            Value::Str("osis".into()),
            Value::List(self.versions.iter().map(|v| Value::uint(*v)).collect()),
            Value::uint(self.wall_ms),
            Value::bytes(&self.challenge),
        ])
    }

    pub fn encode(&self) -> Vec<u8> {
        cbor::encode(&self.to_value())
    }

    /// Decodes a Hello frame's body: at most `MAX_HELLO_FRAME` bytes with its length.
    pub fn decode(body: &[u8]) -> Result<Hello, Error> {
        if body.len() + 4 > MAX_HELLO_FRAME {
            return Err(Error::Cap("hello"));
        }
        let v = cbor::decode(body, &Limits::new(2, body.len()))?;
        let mut f = Fields::exact(v, 4, "hello")?;
        match f.next()? {
            Value::Str(s) if s == "osis" => {}
            _ => return Err(Error::Malformed("hello magic")),
        }
        let mut versions = Vec::new();
        for v in f.list(1, MAX_HELLO_VERSIONS, "hello versions")? {
            let v = uint(v, "hello versions")?;
            if versions.last().is_some_and(|l| *l >= v) {
                return Err(Error::Malformed("hello versions"));
            }
            versions.push(v);
        }
        let wall_ms = f.uint()?;
        let challenge = f.fixed()?;
        f.end()?;
        Ok(Hello { versions, wall_ms, challenge })
    }
}

/// The greatest version both list.
pub fn negotiate(ours: &[u64], theirs: &[u64]) -> Result<u64, Error> {
    ours.iter().rev().find(|v| theirs.contains(v)).copied().ok_or(Error::NoCommonVersion)
}

/// One round trip: local send and receive times around the peer's wall clock reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OffsetSample {
    pub sent: u64,
    pub peer: u64,
    pub received: u64,
}

impl OffsetSample {
    /// Peer clock minus local clock, assuming symmetric delay.
    pub fn offset(&self) -> i64 {
        let mid = self.sent / 2 + self.received / 2 + (self.sent % 2 + self.received % 2) / 2;
        (self.peer as i128 - mid as i128).clamp(i64::MIN as i128, i64::MAX as i128) as i64
    }
}

/// Round trips longer than this give no offset sample (spec/sync-streams.md §1: "a few seconds"):
/// the error is up to half the round trip, and a reply held across a suspend would set the clock
/// by the suspend's length.
pub const MAX_SAMPLE_RTT_MS: u64 = 10_000;

/// Clock offset (peer minus local, ms) from round-trip samples: the median of the per-sample
/// offsets, so one outlier among three samples moves nothing. Samples received before they were
/// sent, or more than `MAX_SAMPLE_RTT_MS` after, are dropped. `None` without a usable sample.
pub fn estimate_offset(samples: &[OffsetSample]) -> Option<i64> {
    let mut offsets: Vec<i64> = samples.iter().filter(|s| s.received >= s.sent && s.received - s.sent <= MAX_SAMPLE_RTT_MS).map(|s| s.offset()).collect();
    offsets.sort_unstable();
    offsets.get(offsets.len().checked_sub(1)? / 2).copied()
}

/// A connection's Ping round trips (spec/sync-streams.md §1): the newest `MAX_SAMPLES`, and the offset
/// once `MIN_PONGS` came back.
#[derive(Clone, Debug, Default)]
pub struct ClockSamples {
    samples: std::collections::VecDeque<OffsetSample>,
    pongs: usize,
}

impl ClockSamples {
    /// A Ping sent at `sent` answered by a Pong of the peer's `peer` wall ms, received at
    /// `received`: the offset estimate (peer minus local), once enough came back.
    pub fn pong(&mut self, sample: OffsetSample) -> Option<i64> {
        if self.samples.len() == MAX_SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
        self.pongs += 1;
        if self.pongs < MIN_PONGS {
            return None;
        }
        estimate_offset(self.samples.make_contiguous())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec/wire.md §11.1: a Hello frame is at most 256 bytes, its length included
    #[test]
    fn hello_frame_cap() {
        let at = |n: usize| Value::List(vec![Value::Str("osis".into()), Value::List(vec![Value::uint(1)]), Value::uint(5), Value::Bytes(vec![0; n])]);
        // a body of exactly 252 bytes: a valid layout but for its challenge length, refused as such
        let body = cbor::encode(&at(252 - 11));
        assert_eq!(body.len(), 252);
        assert_eq!(Hello::decode(&body), Err(Error::Malformed("hello")));
        let body = cbor::encode(&at(253 - 11));
        assert_eq!(Hello::decode(&body), Err(Error::Cap("hello")));
    }

    // spec/wire.md §11.1: Hello layout and the greatest common version
    #[test]
    fn hello_round_trip_and_negotiation() {
        let h = Hello { versions: vec![1, 3], wall_ms: 1_700_000_000_000, challenge: [7; 32] };
        assert_eq!(Hello::decode(&h.encode()), Ok(h));
        assert_eq!(negotiate(&[1, 2, 3], &[1, 3, 9]), Ok(3));
        assert_eq!(negotiate(&[1], &[2]), Err(Error::NoCommonVersion));
    }

    // spec/wire.md §11.1: versions ascending, at most 16; challenge 32 bytes
    #[test]
    fn hello_rejects() {
        let bad = |v: Value| Hello::decode(&cbor::encode(&v)).is_err();
        let mk = |vs: Vec<u64>, c: usize| {
            Value::List(vec![Value::Str("osis".into()), Value::List(vs.into_iter().map(Value::uint).collect()), Value::uint(5), Value::Bytes(vec![0; c])])
        };
        assert!(!bad(mk(vec![1], 32)));
        assert!(bad(mk(vec![], 32)));
        assert!(bad(mk(vec![2, 1], 32)));
        assert!(bad(mk(vec![1, 1], 32)));
        assert!(bad(mk((1..=17).collect(), 32)));
        assert!(bad(mk(vec![1], 31)));
        assert!(bad(mk(vec![1], 33)));
        assert!(bad(Value::List(vec![Value::Str("osiz".into()), Value::List(vec![Value::uint(1)]), Value::uint(5), Value::Bytes(vec![0; 32])])));
    }

    // spec/sync-streams.md §1: round-trip corrected, robust to an outlier
    #[test]
    fn offset_median() {
        let s = |sent, peer, received| OffsetSample { sent, peer, received };
        assert_eq!(estimate_offset(&[]), None);
        assert_eq!(estimate_offset(&[s(100, 1150, 200)]), Some(1000));
        let est = estimate_offset(&[s(100, 1150, 200), s(300, 1340, 360), s(400, 90_000, 402)]).unwrap();
        assert_eq!(est, 1010);
        assert_eq!(estimate_offset(&[s(200, 5, 100)]), None);
    }

    // spec/sync-streams.md §1: a round trip over MAX_SAMPLE_RTT_MS (pings held across a suspend) is no
    // sample: three of them set nothing, and beside short ones they move nothing
    #[test]
    fn offset_ignores_long_round_trips() {
        let s = |sent, peer, received| OffsetSample { sent, peer, received };
        let day = 86_400_000;
        let held = [s(0, day / 2, day), s(10, day / 2 + 10, day + 10), s(20, day / 2 + 20, day + 20)];
        assert_eq!(estimate_offset(&held), None);
        let mut mixed = held.to_vec();
        mixed.push(s(day + 100, day + 1150, day + 200));
        assert_eq!(estimate_offset(&mixed), Some(1000));
    }

    // spec/sync-streams.md §1: no offset before three Pongs, then the median of the samples kept
    #[test]
    fn offset_after_three_pongs() {
        let s = |sent, peer, received| OffsetSample { sent, peer, received };
        let mut c = ClockSamples::default();
        assert_eq!(c.pong(s(100, 1150, 200)), None);
        assert_eq!(c.pong(s(300, 1340, 360)), None);
        assert_eq!(c.pong(s(400, 90_000, 402)), Some(1010));
    }

    // spec/sync-streams.md §1: the median of the last MAX_SAMPLES samples; a round trip of
    // exactly MAX_SAMPLE_RTT_MS still counts
    #[test]
    fn offset_of_the_last_samples() {
        let s = |off: u64| OffsetSample { sent: 0, peer: 50 + off, received: 100 };
        let mut c = ClockSamples::default();
        for _ in 0..MAX_SAMPLES {
            c.pong(s(0));
        }
        let last = (0..MAX_SAMPLES).map(|_| c.pong(s(1_000))).last().flatten();
        assert_eq!(last, Some(1_000), "the earlier samples dropped");
        assert_eq!(estimate_offset(&[OffsetSample { sent: 0, peer: 5_000 + 7, received: MAX_SAMPLE_RTT_MS }]), Some(7));
    }
}
