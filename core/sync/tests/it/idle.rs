//! Work per unit held at idle (spec/sync-streams.md §4 Costs; spec/sync.md §2): node 0 makes
//! `n` things, node 1's account keeps each in a blind store, node 2's reads each; what an idle reconnect
//! and one small commit cost, counted at n and 10n things, never timed.

use crate::harness::Step::*;
use crate::harness::history::shared;
use crate::harness::{World, play};
use std::collections::{BTreeMap, BTreeSet};

const N: usize = 1;

/// Counts exact from here: no memo debug comparison (the history world turns them on) runs
/// in place of a settle.
fn exact() {
    osis_base::memo::check_effects(false);
    osis_base::costs::take();
}

/// Bytes sent, and the named counters.
type Cost = (u64, Vec<(&'static str, u64)>);

/// One idle reconnect of `a` and `b`: which of them dialed (one or both: if both, which of the
/// two connections stays is drawn, spec/sync-opens.md §1 One connection per pair), which one's
/// dial stayed, bytes sent, and the named counters.
fn reconnect(w: &mut World, a: usize, b: usize) -> (BTreeSet<usize>, usize, u64, Vec<(&'static str, u64)>) {
    exact();
    let (bytes, dials) = (w.net.bytes, w.net.dials.len());
    w.cut(a, b);
    w.run();
    let costs = osis_base::costs::take().into_iter().map(|(k, _, n)| (k, n)).collect();
    let dialed = w.net.dials[dials..].iter().filter(|(i, _, k)| w.net.node_of(k).is_some_and(|j| (*i, j) == (a, b) || (*i, j) == (b, a))).map(|(i, ..)| *i).collect();
    let up: Vec<usize> = w.links_up().into_iter().filter(|(i, _, j, _)| (*i, *j) == (a.min(b), a.max(b))).map(|(i, c, j, _)| if c.accepted() { j } else { i }).collect();
    assert_eq!(up.len(), 1, "one connection between {a} and {b}");
    (dialed, up[0], w.net.bytes - bytes, costs)
}

/// What an idle reconnect of `a` and `b` costs by whose dial stays, each of them that dials:
/// reconnects until each has stayed (at most `TRIES`).
fn reconnects(w: &mut World, a: usize, b: usize) -> BTreeMap<usize, Cost> {
    const TRIES: usize = 24;
    let mut by = BTreeMap::new();
    let mut dialers = BTreeSet::new();
    for _ in 0..TRIES {
        let (dialed, stayed, bytes, costs) = reconnect(w, a, b);
        dialers.extend(dialed);
        by.entry(stayed).or_insert((bytes, costs));
        if by.keys().eq(dialers.iter()) {
            return by;
        }
    }
    panic!("{a} and {b}: of the dialers {dialers:?}, only {:?}'s dial stayed at {TRIES} reconnects", by.keys());
}

/// The named counters' sum in `costs`.
fn sum(costs: &[(&'static str, u64)], named: &[&str]) -> u64 {
    costs.iter().filter(|(k, _)| named.contains(k)).map(|(_, n)| n).sum()
}

/// Every counter of `large` is within what `small` counted and less than one a member more: so none is counted per
/// member. `rounds`: the settle rounds one took more than the other, as a crossed dial's messages came in, each reading
/// and trying so much again.
#[track_caller]
fn flat(who: &str, small: &[(&'static str, u64)], large: &[(&'static str, u64)]) {
    const MEMBERS: u64 = (10 * N - N) as u64;
    let rounds = sum(large, &["settle rounds"]).saturating_sub(sum(small, &["settle rounds"]));
    // not all rows read, the harness's checks' among them (each node's own are counted), nor what is staged since a landing
    let counts = |k: &str| k != "store rows read" && !k.starts_with("store: staged rows walked");
    let grown: Vec<_> = large.iter().filter(|(k, _)| counts(k)).map(|(k, _)| (*k, sum(small, &[k]), sum(large, &[k]))).filter(|(_, a, b)| *b >= a + MEMBERS + 16 * rounds).collect();
    assert!(grown.is_empty(), "{who}, {rounds} rounds more: (counter, at n, at 10n) {grown:?}");
}

/// Of `shared`: the writer with a reader, with a node keeping the things in a blind store, and those two.
const PAIRS: [(usize, usize); 3] = [(0, 2), (0, 1), (1, 2)];

// promise: work-proportional
// spec/sync-streams.md §4 (Costs: bytes that do not grow with the number of units shared; Joining: no join for a member
// at the stream's cursor), spec/sync.md §2 (Work in proportion to change): an idle reconnect of the writer and a reader,
// of the writer and a node keeping every thing in a blind store, and of those two, sends the same bytes at n and 10n
// shared units (but for the widths of the integers it names) and counts nothing per unit, whichever side's dial stays.
#[test]
fn an_idle_reconnect_sends_reads_and_judges_the_same_at_10n() {
    let at = |n| {
        let mut w = shared(n);
        PAIRS.map(|(a, b)| reconnects(&mut w, a, b))
    };
    let (small, large) = (at(N), at(10 * N));
    for (i, (x, y)) in PAIRS.into_iter().enumerate() {
        assert!(small[i].keys().eq(large[i].keys()), "{x} and {y}: dialers {:?} at n, {:?} at 10n", small[i].keys(), large[i].keys());
        for (dialer, (sa, ca)) in &small[i] {
            let (sb, cb) = &large[i][dialer];
            let who = format!("{x} and {y}, {dialer}'s dial staying");
            assert!(*sb <= sa + 32, "{who}: {sa} bytes at n, {sb} at 10n");
            flat(&who, ca, cb);
        }
    }
}

// spec/sync.md §2 (Work in proportion to change: Each event re-judges only what it touches; No rule re-derives a whole
// unit, store or connection on a timer): a small commit on one unit, at once and after an hour with nothing due, counts
// nothing per shared unit.
#[test]
fn a_small_commit_costs_the_same_at_10n() {
    let at = |n| {
        let mut w = shared(n);
        // the same side's dial stays at n and 10n: what a commit costs differs with it
        for (a, b) in PAIRS {
            let side = *reconnects(&mut w, a, b).keys().next().unwrap();
            while reconnect(&mut w, a, b).1 != side {}
        }
        [0, 3_600_000].map(|ms| {
            w.jump(ms);
            exact();
            play(&mut w, &[Write(0, 0), Run]);
            osis_base::costs::take().into_iter().map(|(k, _, n)| (k, n)).collect::<Vec<_>>()
        })
    };
    let (small, large) = (at(N), at(10 * N));
    for (i, who) in ["at once", "an hour on"].iter().enumerate() {
        flat(who, &small[i], &large[i]);
    }
}

// promise: work-proportional
// spec/sync.md §2 (Work in proportion to change): an idle reconnect's wakes (its dials' and
// sessions' timers) run no engine transaction, nothing of the engines' being due (fails with
// every wake ticking the engine).
#[test]
fn wakes_run_no_engine_transaction_until_it_is_due() {
    let mut w = shared(N);
    let mut woke = 0;
    for _ in 0..4 {
        let (.., costs) = reconnect(&mut w, 0, 1);
        woke += sum(&costs, &["driver: wakes"]);
        assert_eq!(sum(&costs, &["tx"]), 0, "engine transactions");
    }
    assert!(woke > 0, "the nodes woke");
}

// spec/sync-opens.md §5, spec/sync.md §2 (Work in proportion to change): an idle take writes no row, so the rows opens reads at a reconnect do not grow with the
// reconnects before it.
#[test]
fn an_idle_reconnect_reads_no_row_per_reconnect_before_it() {
    let mut w = shared(N);
    let mut rows = || sum(&reconnect(&mut w, 0, 2).3, &["store rows read <- opens"]);
    let first = rows();
    let later = (0..3).map(|_| rows()).max().unwrap();
    assert!(later <= first, "opens reads {first} rows at a reconnect, {later} at one of the next three");
}
