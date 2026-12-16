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
    let dialed = w.net.dials[dials..].iter().filter(|(i, _, k)| w.net.map.node_of(k).is_some_and(|j| (*i, j) == (a, b) || (*i, j) == (b, a))).map(|(i, ..)| *i).collect();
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

// promise: work-proportional
// spec/sync-streams.md §4 (Costs: bytes that do not grow with the number of units shared;
// Joining: no join for a member at the stream's cursor), spec/sync-opens.md §5 (filter: additions
// of the units whose `changed_at` is past `acked_pos`): an idle reconnect of the writer and a
// reader, of the writer and a node keeping every thing in a blind store, and of those two, sends the same
// bytes at n and 10n shared units (but for the widths of the integers it names), whichever
// side's dial stays. Where both dial at once, one connection closes with a filter generation
// unanswered on it.
//
// spec/sync-opens.md §5 (Held-set log: how a node may name a unit moves only by its sync set
// and the sharing points covering it): time passing between meetings re-derives no unit's
// naming (its covering and stub covering read the clock only up to the next `until` they depend
// on).
//
// spec/sync.md §2 (Work in proportion to change: Each event re-judges only what it touches): the
// same reconnects judge nothing of a member again: no stranding (S's sources are read only where
// the engine's word could strand it), no register plan with a reader (only a store keeping S
// unread registers steps), no member's standing (followed per record, across its connections:
// spec/sync-opens.md §6), no certificate blobs (S's sources read only where a blob loses to
// another), no register plan or lacking count at a store (kept per record, the connection read
// only where a step is to go or an entry lacks by the record's rows), and no thing enters the
// sync set: as many at n as at 10n shared units. Not yet flat (issues/many-units-cost.md):
// store rows.
//
// spec/sync-streams.md §4 (Joining: a connection that takes a record pulls its members from where
// the record holds them, with no join for a member at the stream's cursor; Costs),
// spec/sync-judgement.md §4 (what is owed at a source is judged from `known` alone, connected or
// not), spec/sync-status.md §1 (sources), spec/sync-deposits.md §1 (Sending): the same reconnects
// read no row per member in streams (the place and what the source showed are the record's),
// read, status or deposits (what each keeps is the record's, a take moving only its connection): as
// many store rows by each at n as at 10n shared units, but for a settle round more or fewer
// (streams: past the log's bounds it reads each round, a crossed dial taking rounds more or fewer
// by the order its messages come in).
// Opens reads its peer filter's entries again at the take (dropped while no connection holds the
// record: notes/sync-opens.md, One connection, one record per pair), under a row per member. The rest are per input the
// node handles, not per unit (about 15 each: `Store::next_wake`'s scans 8, the driver's store
// step 5, flush 1), and an idle reconnect at 10n handles about as many inputs as at n.
#[test]
fn an_idle_reconnect_sends_reads_and_judges_the_same_at_10n() {
    const READER: &[&str] = &["opens: members judged", "status: stranded", "opens standing", "perm: roles walked", "read: certificate blobs", "sync set: entered", "status: members moved", "deposits: members moved", "deposits: offer judged"];
    const STORE: &[&str] = &["opens: members judged", "status: stranded", "opens standing", "perm: roles walked", "read: certificate blobs", "status: lacking", "status: members moved", "deposits: members moved", "deposits: offer judged"];
    const NAMING: &[&str] = &["opens naming", "sync: covering", "sync: stub covering"];
    const MEMBERS: u64 = (10 * N - N) as u64;
    // streams' rows per settle round: the log's horizon and end, read by its push and its scan
    const STREAMS_PER_ROUND: u64 = 4;
    // with a reader, with a node keeping them in a blind store, of those two
    const PAIRS: [(usize, usize); 3] = [(0, 2), (0, 1), (1, 2)];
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
            let named = [READER, STORE, &[]][i];
            for k in named.iter().chain(NAMING) {
                let (a, b) = (sum(ca, &[k]), sum(cb, &[k]));
                assert!(b <= a, "{who}: {k} {a} at n, {b} at 10n");
            }
            if i == 2 {
                continue;
            }
            for module in ["store rows read <- read", "store rows read <- status", "store rows read <- deposits", "store rows read <- redeem", "store rows read <- stranded"] {
                let (a, b) = (sum(ca, &[module]), sum(cb, &[module]));
                assert!(b <= a + 8, "{who}: {module} {a} at n, {b} at 10n");
            }
            // streams reads the log's bounds at each settle round, and how many rounds a crossed
            // dial takes moves with the order its messages come in (the draws): compared per round
            let rounds = |c: &[(&'static str, u64)]| sum(c, &["settle rounds"]);
            let streams = |c: &[(&'static str, u64)]| sum(c, &["store rows read <- streams"]).saturating_sub(STREAMS_PER_ROUND * rounds(c));
            let (a, b) = (streams(ca), streams(cb));
            assert!(b <= a + 8, "{who}: streams reads {a} rows past its per-round reads at n ({} rounds), {b} at 10n ({} rounds)", rounds(ca), rounds(cb));
            let (a, b) = (sum(ca, &["store rows read <- opens"]), sum(cb, &["store rows read <- opens"]));
            assert!(b < a + MEMBERS, "{who}: opens reads {a} rows at n, {b} at 10n: a row or more per member");
            // the nodes' rows, not the harness's checks between steps
            let nodes = |c: &[(&'static str, u64)]| sum(c, &["store rows read @node 0", "store rows read @node 1", "store rows read @node 2"]);
            let (a, b) = (nodes(ca), nodes(cb));
            let more = rounds(cb).saturating_sub(rounds(ca)).max(4);
            assert!(b <= a + MEMBERS + more * 16, "{who}: {a} rows at n, {b} at 10n, {more} rounds more");
        }
    }
}

/// The named counters' sum over one small commit by node 0 on thing 0, run to quiet.
fn commit(w: &mut World, named: &[&str]) -> u64 {
    exact();
    play(w, &[Write(0, 0), Run]);
    osis_base::costs::take().into_iter().filter(|(k, ..)| named.contains(k)).map(|(.., n)| n).sum()
}

// spec/sync.md §2 (Work in proportion to change: Each event re-judges only what it touches),
// spec/sync-status.md §1 (caught up: another unit's traffic on the connection moves
// nothing of S's caught up): a small commit on one unit re-judges as many strandings at n as at 10n
// shared units.
//
// spec/sync.md §2 (Work in proportion to change: No rule re-derives a whole unit, store or
// connection on a timer): time passing re-judges no held thing's duties (a role commit owed, a
// lost access to drop) unless a grant's `until` or a role commit's `ts` falls due on what reaches
// it: a small commit after an hour with nothing due judges as many at n as at 10n things.
//
// spec/sync.md §2 (Work in proportion to change): the store judges again only the parkings of
// the entries whose reads a small commit moves (`follow::Follow::parks`), as many at n as at 10n
// held things.
#[test]
fn a_commit_judges_one_stranding_and_time_passing_no_duty_per_thing() {
    let at = |n| {
        let mut w = shared(n);
        let stranded = commit(&mut w, &["status: stranded"]);
        let reparked = commit(&mut w, &["store: parks judged"]);
        w.jump(3_600_000);
        (stranded, commit(&mut w, &["life: role duty owed", "life: lost access"]), reparked)
    };
    let (small, large) = (at(N), at(10 * N));
    assert!(large.0 <= small.0, "strandings judged: {} at n, {} at 10n", small.0, large.0);
    assert!(large.1 <= small.1, "duties judged: {} at n, {} at 10n", small.1, large.1);
    assert!(large.2 <= small.2, "parkings judged: {} at n, {} at 10n", small.2, large.2);
}

/// By hand: every counter of an idle reconnect with a reader (R), with a node keeping every
/// thing unread (S) and of one small commit (C), at n and 10n things (`--ignored --nocapture`).
/// What issues/many-units-cost.md counts.
#[test]
#[ignore = "by hand: prints counts"]
fn probe_counts() {
    for n in [N, 10 * N] {
        let mut w = shared(n);
        for (tag, b) in [("R", 2), ("S", 1)] {
            let (_, _, bytes, costs) = reconnect(&mut w, 0, b);
            println!("{tag}{n} bytes {bytes}");
            for (k, v) in costs {
                println!("  {tag}{n} {k} {v}");
            }
        }
        exact();
        play(&mut w, &[Write(0, 0), Run]);
        for (k, _, v) in osis_base::costs::take() {
            println!("  C{n} {k} {v}");
        }
    }
}

// promise: work-proportional
// spec/sync.md §2 (Work in proportion to change): an idle reconnect's wakes (its dials' and
// sessions' timers) run no engine transaction, nothing of the engines' being due (fails with
// every wake ticking the engine).
#[test]
fn wakes_run_no_engine_transaction_until_it_is_due() {
    let mut w = shared(N);
    for _ in 0..4 {
        let (.., costs) = reconnect(&mut w, 0, 1);
        assert!(sum(&costs, &["driver: wakes"]) > 0, "the nodes woke");
        assert_eq!(sum(&costs, &["tx"]), 0, "engine transactions");
    }
}

// spec/sync-opens.md §5 (Filter: a take sends the additions since the last acknowledged
// generation), spec/sync.md §2 (Work in proportion to change): an idle take's additions bring
// no entry and write no row, so the rows opens reads at a reconnect do not grow with the
// reconnects before it (failed with a row per addition generation, entries or none: two rows
// more at each reconnect).
#[test]
fn an_idle_reconnect_reads_no_row_per_reconnect_before_it() {
    let mut w = shared(N);
    let mut rows = || sum(&reconnect(&mut w, 0, 2).3, &["store rows read <- opens"]);
    let first = rows();
    let later = (0..3).map(|_| rows()).max().unwrap();
    assert!(later <= first, "opens reads {first} rows at a reconnect, {later} at one of the next three");
}
