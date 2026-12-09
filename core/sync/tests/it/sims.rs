//! The simulation set (notes/test-properties.md, Reference-graph differential and sims): short scripted
//! scenarios with fault schedules over three nodes of three accounts, one property. Each scenario
//! runs over a seed per variant it draws by seed at small size, 40 under `OSIS_FULL=1` (the seed
//! draws the world's IDs, keys and the network's faults); the scenarios of a seed share its
//! world and common start, built once.
//!
//! The common start: node 0 makes thing 0, gives node 1's account write and node 2's sync, and
//! both hold it, so node 2 keeps the thing's unit unread; then it runs to quiet.

use crate::harness::Step::*;
use crate::harness::history::{Gives, Holder, check, oracle_world, reads_as, reference};
use crate::harness::lies::Lie;
use crate::harness::{DiskFault, Loss, Step, World, fixture, play};
use osis_base::testenv::Seeds;

/// A scenario: its name, how many variants it draws by seed, and its run on a started world.
struct Scenario {
    name: &'static str,
    variants: u64,
    run: fn(&mut World, u64),
}

const SCENARIOS: [Scenario; 5] = [
    Scenario { name: "a_reader_through_a_node_keeping_it_unread", variants: 2, run: reader_through_unread },
    Scenario { name: "crashes_and_restarts_in_place", variants: 2, run: crashes_and_restarts },
    Scenario { name: "lost_and_repeated_messages", variants: 2, run: lost_and_repeated },
    Scenario { name: "a_peer_refusing_role_entries", variants: 4, run: refusing_role_entries },
    Scenario { name: "store_failures", variants: 3, run: store_failures },
];

// spec/overview.md Convergence ( under duplicates and partial receipt), spec/sync.md §3 (kept
// unread), spec/sync-store.md §5 (the store is the truth for ciphertext): every scenario, at quiet
// with faults and lies off, leaves every node holding its node closure (the differential's oracle,
// `history::check`) and meets its stated outcome. Seeds: OSIS_SYNC_START, OSIS_SYNC_SEEDS (default
// 0..4, each scenario at as many of them as it has variants; 0..40 under OSIS_FULL=1, every
// scenario at each).
#[test]
#[ignore = "issues/sims-lossy-storm.md"]
fn scenarios_hold_their_closure_plain() {
    let full = osis_base::testenv::u64_var("OSIS_FULL") == Some(1);
    let most = SCENARIOS.iter().map(|s| s.variants).max().unwrap_or(1);
    let seeds = Seeds::from_env("OSIS_SYNC_START", "OSIS_SYNC_SEEDS", 0..if full { 40 } else { most });
    let first = seeds.range.start;
    seeds.run("sims::scenarios_hold_their_closure_plain", |s| format!("OSIS_SYNC_START={s} OSIS_SYNC_SEEDS=1"), |seed| {
        for sc in SCENARIOS.iter().filter(|sc| full || seed - first < sc.variants) {
            let _in = Failing(sc.name);
            let mut w = started(seed);
            (sc.run)(&mut w, seed);
        }
    });
}

/// Names its scenario when a check in it panics.
struct Failing(&'static str);

impl Drop for Failing {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("sims: the failure above is in scenario {}", self.0);
        }
    }
}

/// A copy of seed `seed`'s world after the common start, built once per process.
fn started(seed: u64) -> World {
    fixture(&format!("sims start {seed}"), || {
        let mut w = oracle_world(seed, 3, 3);
        w.cap = crate::harness::STORM_CAP;
        let _ = play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Writes), Grant(0, 0, 2, Gives::Syncs), Run], String::new());
        w
    })
}

/// Writes by nodes 0 and 1, a run after each.
fn writes(n: usize) -> Vec<Step> {
    (0..n).flat_map(|i| [Write(i % 2, 0), Run]).collect()
}

/// Plays `body`, then every node on, healed, faults and lies off, run to quiet; then the oracle.
fn faulted(w: &mut World, body: Vec<Step>, what: String) {
    let end = [Lossy(Loss::NONE), Truth(0), Truth(1), Truth(2), Heal, PowerOn(0), PowerOn(1), PowerOn(2), Run];
    let _ = play(w, &[body, end.to_vec()].concat(), what);
    check(w);
}

/// spec/overview.md Threat model, spec/sync-set.md §2: a sync grant stores the unit unread; a
/// reader away while the writer writes, back when the writer is gone, reads every write through
/// the node keeping the thing unread by its sync grant alone.
fn reader_through_unread(w: &mut World, seed: u64) {
    let _ = play(w, &[vec![PowerOff(1)], writes(2), vec![PowerOff(0), PowerOn(1), Run]].concat(), format!("sims reader (seed {seed})"));
    let mut r = reference(w, &Default::default());
    reads_as(w, &mut r, 0, 1);
}

/// spec/sync-set.md §3, spec/sync-deposits.md §1: nodes losing power at a durable write (drawn
/// per seed) restart in place and every node holds its closure; a grant made across the crashes
/// reaches its grantee.
fn crashes_and_restarts(w: &mut World, seed: u64) {
    let body = [vec![Disk(1, seed % 7, DiskFault::Crash), Disk(2, seed % 5, DiskFault::Crash)], writes(2), vec![New(0), Disk(0, seed % 3, DiskFault::Crash), Give(0, 1, Holder::Node(1), Gives::Reads), PowerOff(1), Run, PowerOn(1), Strong(1, None, 1)], writes(2)].concat();
    faulted(w, body, format!("sims crashes (seed {seed})"));
    assert!(w.crashes > 0);
}

/// spec/sync-streams.md §1 Stall: writes over a network losing, repeating and holding back
/// messages, and on odd seeds a peer holding every request open, hold their closure once it is
/// clean.
fn lost_and_repeated(w: &mut World, seed: u64) {
    let hold: Vec<Step> = if seed % 2 == 1 { vec![Lies(2, Lie::Hold)] } else { Vec::new() };
    faulted(w, [hold, vec![Lossy(Loss { drop: 100, dup: 100, delay: 300, delay_ms: 5_000 })], writes(4)].concat(), format!("sims lossy (seed {seed})"));
    assert!(w.net.faulted != (0, 0, 0));
}

/// spec/sync-judgement.md §4 Role entries first, spec/sync.md §2: the node keeping the thing
/// unread refuses every role entry (or, by seed, says it is full, or lies in its own log: shows
/// what it adds as deleted, or hides it); through a removal, a rotation and a grant again, node 1
/// still reads every write and holds its closure.
fn refusing_role_entries(w: &mut World, seed: u64) {
    let lie = [Lie::RefuseRoles, Lie::Full, Lie::Forget, Lie::Withhold][(seed % 4) as usize];
    let body = [vec![Lies(2, lie)], writes(2), vec![Remove(0, 0, Holder::Node(1)), Rotate(0, 0), Run, Grant(0, 0, 1, Gives::Writes)], writes(2)].concat();
    faulted(w, body, format!("sims refusing (seed {seed})"));
}

/// spec/sync-store.md §5: a failed durable write, and one whose sync failed followed by a power
/// loss, leave every node holding its closure; clocks skewed by seed.
fn store_failures(w: &mut World, seed: u64) {
    let skew = [0i64, 600_000, -600_000][(seed % 3) as usize];
    let body = [vec![Skew(1, skew), Disk(1, seed % 6, DiskFault::Fail), Disk(2, seed % 4, DiskFault::Unsynced)], writes(4), vec![PowerOff(2), PowerOn(2)], writes(2)].concat();
    faulted(w, body, format!("sims store failures (seed {seed})"));
}
