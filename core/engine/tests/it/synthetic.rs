#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! Synthetic aspects, notifications.

use crate::common;
use common::*;

// notes/notifications-design.md, Coalescing: one report per (kind, subject), counting each
// occurrence.
#[test]
fn notifications_coalesce() {
    let mut lp = net(2, 0);
    new_thing(&mut lp, 0);
    let pk = lp.packages_for(0, 1).unwrap().pop().unwrap();
    // malformed: the blob's outer array one short
    let mut bad = pk.bytes.clone();
    bad[0] ^= 1;
    for _ in 0..3 {
        let _ = lp.peers[1].receive(&bad, Vec::new());
    }
    let d = lp.peers[1].engine.noted();
    assert_eq!(d.iter().map(|(_, n)| n).collect::<Vec<_>>(), [&3], "one report counting the three: {d:?}");
}
