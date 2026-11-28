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

// spec/permissions.md §3 (Lost access), spec/sync-ids.md §3 (Taking a claim): node 0 grants node
// 1's account sync on its thing (node 1 holds it by a strong), then read, then removes the
// account and grants it sync again. Node 1, holding the account's grants up to the removal and
// reading no roster since, keeps a sync secret only where its epoch covers that removal, and the
// first sync grant's claim gives an epoch that does not: it takes a claim's secret only where it
// keeps it, so the lost-access trigger never drops a sync secret a claim gave, and has nothing
// to drop at quiet (failed: it took every claim's secret and the trigger dropped it again, 5
// times here; at full size, dropped and given back by each pull, a storm).
#[test]
fn an_older_claim_gives_no_sync_secret_its_removal_left_behind_spec_permissions_3() {
    use crate::harness::history::{Gives, Holder};
    let script = [Step::New(0), Step::Give(0, 0, Holder::Node(1), Gives::Syncs), Step::Strong(1, None, 0), Step::Run, Step::Give(0, 0, Holder::Node(1), Gives::Reads), Step::Run, Step::RemoveHolder(0, 0, Holder::Node(1)), Step::Run, Step::Give(0, 0, Holder::Node(1), Gives::Syncs), Step::Run];
    osis_base::costs::take();
    let mut w = holds_on(0, 3, 4, &script, String::new(), false);
    let dropped: u64 = osis_base::costs::take().into_iter().filter(|(k, ..)| *k == "lost access: sync secrets alone dropped").map(|(.., n)| n).sum();
    assert_eq!(dropped, 0, "the lost-access trigger dropped sync secrets a claim gave");
    let t = w.history.things[0].0;
    assert!(!w.engine(1).lost_due(&t).unwrap(), "at quiet node 1 holds a secret the lost-access trigger drops");
}

// spec/sync-judgement.md §6 (Read and unread move): node 0 makes thing 0 and thing 1 with thing 0
// as its admin, giving node 1's account read on thing 1 and sync on thing 0, which node 1 holds
// kept unread by a strong; node 1 then holds thing 1 instead. Thing 1's minting is an entry under
// both things' sync IDs, both read now; opening it under one makes the commit held with a part
// still sealed for thing 0's secrets, and the other's entry is parked under that too, as an entry
// waits for what it awaits now (failed: parked only when its own entries moved, it still waited
// for its sync ID's secrets, which open nothing).
#[test]
fn an_entry_whose_commit_another_sync_id_holds_is_parked_for_what_it_awaits_now_spec_sync_judgement_6() {
    use crate::harness::history::{Gives, Holder};
    let script = [Step::New(0), Step::NewIn(0, 0), Step::Give(0, 1, Holder::Node(1), Gives::Reads), Step::Give(0, 0, Holder::Node(1), Gives::Syncs), Step::Strong(1, None, 0), Step::Run, Step::Unstrong(1, None, 0), Step::Strong(1, None, 1)];
    holds_on(0, 2, 3, &script, String::new(), false);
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


