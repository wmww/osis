//! Finding which things two peers share under one open, counted in bytes and round trips
//! (notes/carriage-design.md, Finding shared things). Nodes hold sets of addresses under one
//! credential; a reconnect after churn finds the shared set by one of three rules:
//! - min-list (branch `cleat-addresses`): on a digest difference the side holding fewer lists
//!   its addresses, the other answers which it shares;
//! - change-log: each side keeps, per peer, how far into its own log of held-set changes the
//!   peer has acknowledged, and sends only the changes since; with no record, min-list;
//! - range: range-based set reconciliation with no per-peer state (negentropy-like): ranges
//!   compared by fingerprint, split in `FANOUT` while they differ, the smaller side listing a
//!   range once it holds at most `LEAF` there.
//!
//! Sizes: an address is 16 bytes on the wire (a prefix is enough among peers already sharing a
//! credential), a fingerprint 16, a count 4, an answer one bit per address named.
use std::collections::BTreeSet;

pub const ADDR: usize = 16;
pub const FP: usize = 16;
pub const FANOUT: usize = 16;
pub const LEAF: usize = 8;

/// Bytes both ways and round trips of one finding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cost {
    pub bytes: usize,
    pub trips: usize,
}

/// min-list over held sets `a` and `b`, with digests agreeing when `same_digest`.
pub fn min_list(a: &BTreeSet<u64>, b: &BTreeSet<u64>, same_digest: bool) -> Cost {
    if same_digest {
        return Cost { bytes: 2 * FP, trips: 1 };
    }
    let n = a.len().min(b.len());
    Cost { bytes: 2 * FP + 2 * 4 + n * ADDR + n.div_ceil(8), trips: 2 }
}

/// change-log given each side's changes since the other's acknowledgement.
pub fn change_log(changes_a: usize, changes_b: usize) -> Cost {
    let c = changes_a + changes_b;
    if c == 0 {
        return Cost { bytes: 2 * 8, trips: 1 };
    }
    // A change: an address and a flag (held or gone); the answer a bit per added address.
    Cost { bytes: 2 * 8 + c * (ADDR + 1) + c.div_ceil(8), trips: 2 }
}

/// range between sorted sets `a` and `b`.
pub fn range(a: &BTreeSet<u64>, b: &BTreeSet<u64>) -> Cost {
    let (a, b): (Vec<u64>, Vec<u64>) = (a.iter().copied().collect(), b.iter().copied().collect());
    let mut cost = Cost::default();
    let mut level = vec![(0u64, u64::MAX)];
    while !level.is_empty() {
        cost.trips += 1;
        let mut next = vec![];
        for (lo, hi) in level {
            let sa = slice(&a, lo, hi);
            let sb = slice(&b, lo, hi);
            if sa.len().min(sb.len()) <= LEAF || hi - lo < FANOUT as u64 {
                // The side holding fewer there lists them, the other answers a bit per address.
                let m = sa.len().min(sb.len());
                cost.bytes += 4 + m * ADDR + m.div_ceil(8);
                continue;
            }
            cost.bytes += 2 * (FP + 4);
            if sa == sb {
                continue;
            }
            let step = (hi - lo) / FANOUT as u64;
            for i in 0..FANOUT as u64 {
                let l = lo + i * step;
                let h = if i + 1 == FANOUT as u64 { hi } else { l + step };
                next.push((l, h));
            }
        }
        level = next;
    }
    cost
}

fn slice(v: &[u64], lo: u64, hi: u64) -> &[u64] {
    let s = v.partition_point(|&x| x < lo);
    let e = v.partition_point(|&x| x < hi);
    &v[s..e]
}

/// A small deterministic generator.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// One scenario: a server holding `n` things under one credential, a peer holding `p` of them;
/// each side then changes `c` of its holdings (half added, half dropped) and they reconnect.
/// Returns (first contact, reconnect) per rule: [MinList, ChangeLog, Range].
pub fn scenario(seed: u64, n: usize, p: usize, c: usize) -> [(Cost, Cost); 3] {
    let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let server: Vec<u64> = (0..n).map(|_| r.next()).collect();
    let mut a: BTreeSet<u64> = server.iter().copied().collect();
    let mut b: BTreeSet<u64> = server.iter().take(p).copied().collect();
    let first = [min_list(&a, &b, false), min_list(&a, &b, false), range(&a, &b)];
    // Churn: the server mints c/2 and drops c/2 it holds alone; the peer takes c/2 more of the
    // server's and drops c/2.
    for _ in 0..c / 2 {
        a.insert(r.next());
        let x = server[p + (r.next() as usize % (n - p).max(1))];
        a.remove(&x);
        b.insert(server[p + (r.next() as usize % (n - p).max(1))]);
        let y = *b.iter().nth(r.next() as usize % b.len()).unwrap();
        b.remove(&y);
    }
    let again = [min_list(&a, &b, false), change_log(c, c), range(&a, &b)];
    [(first[0], again[0]), (first[1], again[1]), (first[2], again[2])]
}
