//! The reference-graph differential (harness::history, notes/test-properties.md): random
//! histories over a few nodes of fewer accounts; at quiet every node holds what held-model
//! `closure` says its node closure is, built from the history alone. Fresh worlds per seed;
//! `OSIS_SYNC_START`/`OSIS_SYNC_SEEDS` pick the seeds (`history::size`: 6 at small size, 100
//! under `OSIS_FULL=1`); a failure prints the history as a script, `OSIS_SYNC_SHRINK=1` shrinks
//! it. A failure is a finding: its reproducer is a new hand-written test, never the seed.

use crate::harness::history::{check, history, size, world_of};
use crate::harness::{Step, World, play, shrinking};
use osis_base::testenv::Seeds;

/// The world a history plays on, the history played once (twice when `twice`: its two traces,
/// every delivery and the bytes' digest, must be identical, as a history is a function of its
/// seed), then the checks at quiet. The replay call a failure prints is a debugging aid in a
/// scratch test, never a committed test (notes/principles.md, Never pin a seed).
pub(crate) fn holds(seed: u64, steps: &[Step], replay: String, twice: bool) -> World {
    let (n, accounts, _, _) = size();
    holds_on(seed, accounts, n, steps, replay, twice)
}

/// `holds` on a world of `n` nodes of `accounts` accounts, a failure shrunk under
/// `OSIS_SYNC_SHRINK=1` (`shrinking`), the shrunk script then played on seed 0's world too
/// (printed: whether it fails the same way there).
fn holds_on(seed: u64, accounts: usize, n: usize, steps: &[Step], replay: String, twice: bool) -> World {
    let mut out = None;
    let on_zero = |steps: &[Step]| drop(checked(0, accounts, n, steps, String::new(), false));
    let elsewhere: &[osis_base::testenv::Elsewhere<Step>] = &[("seed 0's world", &on_zero)];
    shrinking(
        || out = Some(checked(seed, accounts, n, steps, replay.clone(), twice)),
        |steps, again| drop(checked(seed, accounts, n, steps, replay.clone(), again && twice)),
        if seed == 0 { &[] } else { elsewhere },
    );
    out.expect("a run that returns has its world")
}

/// One play of `holds_on`, unshrunk.
fn checked(seed: u64, accounts: usize, n: usize, steps: &[Step], replay: String, twice: bool) -> World {
    // the script lives through the check: a failing check prints it
    let (mut w, _script) = played_with(seed, accounts, n, steps, replay, twice);
    check(&mut w);
    w
}

/// A history played to quiet, with its script (printed, and kept for a shrink, if dropped in a panic).
fn played_with(seed: u64, accounts: usize, n: usize, steps: &[Step], replay: String, twice: bool) -> (World, osis_base::testenv::Script<Step>) {
    let played = |replay: String, again: bool| {
        let mut w = world_of(seed, accounts, n);
        if again {
            w.untrace();
        }
        w.cap = crate::harness::STORM_CAP;
        w.trace = twice;
        w.parks = true;
        let script = play(&mut w, steps, replay);
        // every history ends at quiet (a shrunk one too): healed, every node on, faults off, run
        let end: Vec<Step> = [Step::Lossy(crate::harness::Loss::NONE), Step::Heal].into_iter().chain((0..w.len()).map(Step::PowerOn)).chain([Step::Run]).collect();
        for s in &end {
            crate::harness::step(&mut w, s);
        }
        (w, script)
    };
    let (w, script) = played(replay.clone(), false);
    if twice {
        let (again, _) = played(replay, true);
        if let Some(i) = (0..w.seen.len().max(again.seen.len())).find(|&i| w.seen.get(i) != again.seen.get(i)) {
            panic!("not deterministic: replay differs at delivery {i} of {}: {:?} then {:?}", w.seen.len(), w.seen.get(i), again.seen.get(i));
        }
    }
    (w, script)
}

/// Every fourth seed's history plays twice (the determinism check: a source of order a run
/// draws from, such as a hashed collection's iteration, reorders any history on its path).
const TWICE_EVERY: u64 = 4;

// spec: none (property: spec/requirements.md Convergence; spec/sync-set.md §1-§4: a node holds
// exactly its node closure): histories of minting things with the account or other
// things as admin, strongs added and removed from roots and things, grants of sync, read and write to
// accounts and to things (chains), lowering, removing, rotating, a grantee holding what it is
// granted by a strong (or not), pairing and removing a node, and on every second seed power loss,
// partitions, lost, repeated and held-back messages, device faults and clock skew, healed and run
// to quiet (within the storm cap): each node of an account reads a thing exactly when held-model's
// node closure of the account reads it, then as the reference; its sync set and store hold what
// the model holds; a removed node reads and keeps nothing of the history; no needed body is
// deleted everywhere.
#[test]
#[ignore = "property"]
fn histories_hold_their_closure_plain() {
    let (n, accounts, len, _) = size();
    worlds("histories_hold_their_closure_plain", |seed| history(seed, n, accounts, len, seed % 2 == 1));
}

/// `holds` for each seed of `OSIS_SYNC_START`/`OSIS_SYNC_SEEDS` (default: the size's range) on
/// the history `steps_of(seed)`, each failure shrunk under `OSIS_SYNC_SHRINK=1`. A shrunk script
/// replays over many worlds, or shrinks further from where a seed timeout cut it, in a scratch
/// test: `differential::worlds("scratch", |_| vec![New(2), ..])` (notes/sync-test-harness.md,
/// Replaying a script).
pub(crate) fn worlds(name: &str, steps_of: impl Fn(u64) -> Vec<Step> + Sync) {
    let seeds = Seeds::from_env("OSIS_SYNC_START", "OSIS_SYNC_SEEDS", 0..size().3);
    seeds.run(name, |s| format!("OSIS_SYNC_START={s} OSIS_SYNC_SEEDS=1"), |seed| {
        let h = steps_of(seed);
        let replay = format!("differential::holds({seed}, &script, String::new(), false)");
        holds(seed, &h, replay, seed.is_multiple_of(TWICE_EVERY));
    });
}

// spec: none (test harness): a hand probe tells the engine copies apart (`osis_base::trace::copy`):
// a node the world hands out or steps is named by the world's number and its index, each
// reference twin by the world's number and its account's, and a copy of a world is a world of
// its own number.
#[test]
fn each_engine_copy_is_named_for_probes() {
    use osis_base::trace::{Copy, copy};
    let mut w = world_of(0, 2, 3);
    w.engine(1);
    assert_eq!(copy(), Copy { world: w.id, kind: 'n', index: 1 });
    let a = w.node(2).account.expect("an account");
    assert_eq!(copy(), Copy { world: w.id, kind: 'n', index: 2 });
    let mut refs = crate::harness::history::reference(&mut w, &Default::default());
    refs.of(&a);
    assert_eq!((copy().world, copy().kind), (w.id, 'r'));
    assert_ne!(w.copy().id, w.id);
}

// spec: none (test harness): a history is a function of its seed, faults included, and the
// property's seeds at small size draw every kind of step the oracle judges.
#[test]
fn a_history_is_a_function_of_its_seed() {
    let (n, accounts, len, seeds) = size();
    assert_eq!(history(0, n, accounts, len, true), history(0, n, accounts, len, true));
    let hs: Vec<Vec<Step>> = (0..seeds).map(|seed| history(seed, n, accounts, len, seed % 2 == 1)).collect();
    let drawn = |f: &dyn Fn(&Step) -> bool| hs.iter().flatten().any(f);
    for (name, has) in [
        ("new", drawn(&|s| matches!(s, Step::New(..) | Step::NewIn(..)))),
        ("give", drawn(&|s| matches!(s, Step::Give(..)))),
        ("hold", drawn(&|s| matches!(s, Step::Strong(_, None, _)))),
        ("pair", drawn(&|s| matches!(s, Step::Pair(..)))),
        ("unpair", drawn(&|s| matches!(s, Step::Unpair(..)))),
        ("public", drawn(&|s| matches!(s, Step::Give(_, _, crate::harness::history::Holder::Public, _)))),
        ("redeem", drawn(&|s| matches!(s, Step::Redeem(..)))),
        ("card", drawn(&|s| matches!(s, Step::Card(..)))),
        ("inbox", drawn(&|s| matches!(s, Step::Inbox(_, Some(_))))),
        ("fault", drawn(&|s| matches!(s, Step::Lossy(..) | Step::Disk(..) | Step::PowerOff(..)))),
    ] {
        assert!(has, "no {name} step");
    }
}

// spec/sync-ids.md §6 (Steps: at a source on a step past its keys, at once), spec/sync-judgement.md
// §6 (Stops): thing 0's sync epoch moves on (thing 1 is given sync on it and removed), then node
// 1's account is given sync on it and holds it by a strong: node 1 holds the newest sync epoch
// alone. Its store is registered the genesis step, whose sync key it does not hold: it takes
// nothing there, so it never shows the role commits the next step depends on. Node 0 registers
// at once while the store is past the keys S opened there by, and it stands at the readers' head
// (failed without: it stayed at genesis for good, which the end check flags).
#[test]
fn a_store_granted_past_genesis_is_moved_spec_sync_ids_6() {
    use crate::harness::history::{Gives, Holder};
    let (n, accounts, ..) = size();
    let script = [Step::New(0), Step::New(0), Step::Give(0, 0, Holder::Thing(1), Gives::Syncs), Step::RemoveHolder(0, 0, Holder::Thing(1)), Step::Give(0, 0, Holder::Node(1), Gives::Syncs), Step::Run, Step::Strong(1, None, 0), Step::Write(0, 0), Step::Run];
    holds_on(0, accounts, n, &script, String::new(), false);
}

// spec/sync-streams.md §4 (Fill order: an entry waits for the read secrets that open it):
// node 0's thing 0 holds by a strong thing 1, which node 1 made public and holds from its
// thing 2 that node 0 reads; node 1 then removes the public. Node 2, of node 0's account, held
// thing 1's minting whole while the public read it, part of it from another blob; the removal
// drops that part, so the minting's blob it holds waits for thing 1's read secrets. Every entry
// waiting for a read secret is parked under it (failed: what a blob waited for was judged on the
// parts missing at its opening, and a part dropped later parked nothing).
#[test]
fn an_entry_waits_for_a_part_dropped_after_its_opening_spec_sync_streams_4() {
    use crate::harness::history::{Gives, Holder};
    let script = [
        Step::New(0),
        Step::New(1),
        Step::NewIn(1, 1),
        Step::Give(1, 2, Holder::Node(0), Gives::Reads),
        Step::Strong(0, None, 2),
        Step::Strong(1, Some(2), 1),
        Step::Give(1, 1, Holder::Public, Gives::Reads),
        Step::Run,
        Step::New(0),
        Step::Strong(0, Some(0), 1),
        Step::RemoveHolder(1, 1, Holder::Public),
    ];
    let mut w = world_of(0, 2, 3);
    w.cap = crate::harness::STORM_CAP;
    w.parks = true;
    play(&mut w, &script, String::new());
    for s in [Step::Heal, Step::Run] {
        crate::harness::step(&mut w, &s);
    }
}

// spec/sync-opens.md §6 (Where it stopped: a node that stops holding S tells each stop kept),
// spec/sync-ids.md §6 (Walk: a Hit refused counts as that credential not shown): node 1 grants
// node 0's account sync on thing 0, a thing minted with thing 0 as mint admin beside it; node 0 holds thing 0 and
// removes its account's other node, so node 1 rotates thing 0's sync role and issues a step.
// Node 0 takes the step before the box under it, judges itself past its keys, stops
// S (its store shredded) and syncs it again before its sync modules see it leave. Node 0 keeps
// thing 0 unread at its readers' head. Failed without either rule: node 1 kept node 0's old head
// and registered onto an empty path (13), or tested the newest step's key first forever, a beacon
// node 0's filter keeps showing.
#[test]
fn a_store_that_stops_and_syncs_again_is_registered_from_genesis_spec_sync_opens_6() {
    use crate::harness::script::*;
    let script = [New(1), Give(1, 0, Holder::Node(0), Syncs), NewIn(1, 0), Run, Strong(0, None, 0), Unpair(0, 3)];
    holds_on(0, 3, 4, &script, String::new(), false);
}

// spec/sync-ids.md §6 (Steps; Taking a stamped entry: one under a superseded write key goes as a
// deposit), spec/sync-judgement.md §3 (Giving a body): node 1 grants node 0's account sync on
// thing 0 and makes thing 1 in it, which issues step 2; node 0, holding both steps' sync secrets
// and no head, keeps thing 0, so node 1 opens S there by step 2's key and moves it from genesis
// to step 2 at once (a source on a step past its keys): node 0 never takes the rotation pinned
// under genesis. Removing node 0's account's other node issues step 3, which waits on it too.
// Failed while a writer gave a store nothing but what it pulls: node 0 refused the genesis stamp
// (a superseded write key) and kept thing 0 unread at step 2; node 1 now deposits the entry.
#[test]
fn a_store_moved_at_once_takes_the_next_step_spec_sync_ids_6() {
    use crate::harness::script::*;
    let script = [New(1), Give(1, 0, Holder::Node(0), Syncs), NewIn(1, 0), Run, Strong(0, None, 0), Run, Unpair(0, 3)];
    holds_on(0, 3, 4, &script, String::new(), false);
}



// spec/sync-judgement.md §6 (Stops: a claim giving it its head's sync secret keeps S again):
// node 0 grants node 2's account sync on its thing, node 2 keeps it unread, is removed (its store
// stops at a head past its keys), then is granted read. The grant's claim bound to the head gets
// it in through the one open rule, and it reads the thing (failed while a stopped store took
// nothing: no claim could reach it).
#[test]
fn a_stopped_store_granted_again_reads_spec_sync_judgement_6() {
    use crate::harness::script::*;
    holds_on(0, 3, 4, &[New(0), Give(0, 0, Holder::Node(2), Syncs), Strong(2, None, 0), Run, RemoveHolder(0, 0, Holder::Node(2)), Give(0, 0, Holder::Node(2), Reads)], String::new(), false);
}

// spec/sync-opens.md §5 (Testing: a Head unanswered tested nothing), §1 (one connection per pair):
// node 2 grants node 1's account sync on its thing twice, node 1 strongs it, and node 2's disk
// fails. Node 1 asks Head of the thing's sync ID on a connection that then loses the pair rule to
// one dialed meanwhile; the survivor takes the record, which counted S tested. Node 1 keeps the
// thing unread, as the model says (failed: it never asked Head again and held a stub).
#[test]
fn a_head_unanswered_on_a_released_connection_is_asked_again_spec_sync_opens_5() {
    use crate::harness::script::*;
    holds_on(0, 3, 4, &[New(2), Give(2, 0, Holder::Node(1), Syncs), Strong(1, None, 0), Give(2, 0, Holder::Node(1), Syncs), Disk(2, 0, Fail)], String::new(), false);
}
