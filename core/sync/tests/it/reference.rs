//! Hand worlds checked against the reference (`history::check`): each plays a few steps over
//! nodes of fewer accounts to quiet, then every node reads what it reads as its account's twin,
//! handed every commit, reads it; no needed body is deleted everywhere. A failure prints the
//! script; `OSIS_SYNC_SHRINK=1` shrinks it.

use crate::harness::history::{Lost, check, oracle_world, world_of};
use crate::harness::{Step, World, play, shrinking};
use osis_base::testenv::Seeds;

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
        let mut w = oracle_world(seed, accounts, n);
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


// spec/keys.md §15 (Lost access), spec/sync-store.md §3 (Taking a claim): node 0 grants node
// 1's account sync on its thing (node 1 holds it by a strong), then read, then removes the
// account and grants it sync again. Node 1, holding the account's grants up to the removal and
// reading no roster since, keeps a sync secret only where its epoch covers that removal, and the
// first sync grant's claim gives an epoch that does not: it takes a claim's secret only where it
// keeps it, so the lost-access trigger never drops a sync secret a claim gave, and has nothing
// to drop at quiet (failed: it took every claim's secret and the trigger dropped it again, 5
// times here; at full size, dropped and given back by each pull, a storm).
#[test]
fn an_older_claim_gives_no_sync_secret_its_removal_left_behind() {
    use crate::harness::history::{Gives, Holder};
    let script = [Step::New(0), Step::Give(0, 0, Holder::Node(1), Gives::Syncs), Step::Strong(1, None, 0), Step::Run, Step::Give(0, 0, Holder::Node(1), Gives::Reads), Step::Run, Step::Remove(0, 0, Holder::Node(1)), Step::Run, Step::Give(0, 0, Holder::Node(1), Gives::Syncs), Step::Run];
    osis_base::costs::take();
    let mut w = holds_on(0, 3, 4, &script, String::new(), false);
    let dropped: u64 = osis_base::costs::take().into_iter().filter(|(k, ..)| *k == "lost access: sync secrets alone dropped").map(|(.., n)| n).sum();
    assert_eq!(dropped, 0, "the lost-access trigger dropped sync secrets a claim gave");
    let t = w.history.things[0].0;
    assert!(!w.engine(1).lost_due(&t).unwrap(), "at quiet node 1 holds a secret the lost-access trigger drops");
}

// spec/sync-judgement.md §6 (Read and unread move): node 0 makes thing 0 and thing 1 with thing 0
// as its admin, giving node 1's account read on thing 1 and sync on thing 0, which node 1 holds
// kept in a blind store by a strong; node 1 then holds thing 1 instead. Thing 1's minting is an entry under
// both things' units, both read now; opening it under one makes the commit held with a part
// still sealed for thing 0's secrets, and the other's entry is parked under that too, as an entry
// waits for what it awaits now (failed: parked only when its own entries moved, it still waited
// for its unit's secrets, which open nothing).
#[test]
fn an_entry_whose_commit_another_unit_holds_is_parked_for_what_it_awaits_now() {
    use crate::harness::history::{Gives, Holder};
    let script = [Step::New(0), Step::Rotate(0, 0), Step::NewIn(0, 0), Step::Give(0, 1, Holder::Node(1), Gives::Reads), Step::Give(0, 0, Holder::Node(1), Gives::Syncs), Step::Strong(1, None, 0), Step::Run, Step::Unstrong(1, None, 0), Step::Strong(1, None, 1)];
    holds_on(0, 2, 3, &script, String::new(), false);
}

// interim (notes/representation.md Build order), was Sync unit: the things with random epochs a unit's keys open are in it;
// spec/sync-set.md §2 (Sync set:
// each thing with random epochs in the node closure, read, by its unit): node 1 makes thing 0, gives
// node 0's account write, telling it, and lowers node 0's account to read; node 0's account holds
// it by a strong from the start, before any of it arrives. Held whole in the
// account's unit before its box arrives, it is synced read under its own unit, which brings the
// box (failed: synced under no unit until a read secret was held, node 0 never got the box,
// reading nothing at quiet).
#[test]
fn a_thing_a_unit_holds_whole_is_synced_before_its_box_arrives() {
    use crate::harness::script::*;
    let mut w = holds_on(0, 2, 3, &[New(1), Grant(1, 0, 0, Writes), Lower(1, 0, Holder::Node(0), Reads)], String::new(), false);
    let t = w.history.things[0].0;
    let set = w.engine(0).sync_set().expect("sync set");
    assert!(set.ids.get(&osis_engine::sync::Unit::thing(t)) == Some(&osis_engine::sync::Holding::Read), "node 0 syncs thing 0 read");
    assert!(crate::harness::history::reads(w.engine(0), &t).value.is_some(), "node 0 reads thing 0");
}

// The oracle's own corners (notes/test-harnesses.md, Storms and oracle fixes): each a small world built to
// reach one rule the oracle judges by, asserting the oracle's answer there, then the checks.

// spec/sync-set.md §3 (Nothing of R stays: a node's own writes on a thing it releases, not yet
// held elsewhere, go, and a release waits for no peer not connected): node 1 makes a thing and
// grants node 0's account read; a run connects them while no node of that account holds it (the
// grant an offer, its value fetched by no one); node 2 of that account then holds it by a strong
// and node 1, cut off from both, releases it. The
// oracle counts the minting lost: a run gives a node a value write only where its account's node
// closure holds the thing then (`history::ran`).
#[test]
fn a_minting_released_before_a_grantee_held_it_is_lost() {
    use crate::harness::script::*;
    let mut w = holds_on(0, 2, 3, &[New(1), Give(1, 0, Holder::Node(0), Reads), Run, Strong(2, None, 0), Partition(1, 0), Partition(1, 2), Unstrong(1, None, 0)], String::new(), false);
    assert!(crate::harness::history::lost(&mut w).contains(&Lost::Minting(0)), "the minting counted lost");
}

// spec/sync-set.md §3 (Nothing of R stays): node 1 makes a thing, gives the public sync and node
// 0's account read, and releases it before any run; node 0 holds it by a strong, the grant to its
// account reaching it as an offer. The oracle counts the public's grant lost as it counts a value
// write (`history::freeze`), so the reference holds the roster node 0 can learn of.
#[test]
fn a_grant_released_before_anyone_received_it_is_lost() {
    use crate::harness::script::*;
    let mut w = holds_on(0, 2, 2, &[New(1), Give(1, 0, Holder::Public, Syncs), Give(1, 0, Holder::Node(0), Reads), Unstrong(1, None, 0), Strong(0, None, 0)], String::new(), false);
    assert!(crate::harness::history::lost(&mut w).contains(&Lost::Change(0)), "the public's grant counted lost");
}

// spec/sync-set.md §3 (Nothing of R stays): node 1 makes a thing and grants node 0's account read
// (a run gives node 0 its stub); node 1 writes it twice (its third body: compacted into a
// snapshot node 1 signs) and releases it cut off from node 0, which holds it by a strong only
// after. The writes and the snapshot carrying them are at no node: the oracle counts the snapshot
// lost with them, by its author, the writing node (`history::snapshots_lost`).
#[test]
fn a_snapshot_released_with_the_writes_it_carries_is_lost() {
    use crate::harness::script::*;
    let script = [New(1), Give(1, 0, Holder::Node(0), Reads), Run, Write(1, 0), Write(1, 0), Partition(1, 0), Unstrong(1, None, 0), Run, Heal, Strong(0, None, 0)];
    let mut w = holds_on(0, 2, 2, &script, String::new(), false);
    assert!(crate::harness::history::lost(&mut w).contains(&Lost::Snapshot(0)), "the snapshot counted lost");
}

// spec/links.md §5 (Redeeming: a locator is followed until the link reaches its target and
// the node closure holds it): node 0 redeems a locator of its own thing, held, so the redemption is done
// at once; it then lets go of the thing. The oracle follows no locator a redeem ended at once,
// so node 0 holds nothing of the thing at quiet (failed: the oracle judged reaching by the end
// state alone and kept the thing a stub of node 0's).
#[test]
fn a_locator_done_at_once_is_followed_no_more() {
    use crate::harness::script::*;
    let w = holds_on(0, 3, 4, &[New(0), Partition(0, 1), Give(0, 0, Holder::Public, Reads), Strong(2, None, 0), Redeem(0, 0), Run, Unstrong(0, None, 0)], String::new(), false);
    assert!(w.history.told.is_empty(), "the locator counted followed");
}

// spec/sync-status.md §1 (Complete pass: with a peer to be waited for, it ends at `PASS_WAIT_MS`),
// spec/keys.md §14 (Complete pass: after the newest role commit from elsewhere): nodes 0, 1
// and 2 of one account hold thing 0; node 0 is cut off from node 2, whose record holds the thing.
// Node 1 rotates thing 0's secrets: node 0 begins a pass waiting for node 2. Node 1 gives the
// public read while it is under way, so node 0 begins another at its end, an hour on. The
// horizon is shorter than the hour, so quiet comes first, waits the first pass out, sees the
// second begun while it waited, and waits that one out too (`World::run`), ending with no pass
// under way.
#[test]
fn quiet_waits_out_a_pass_begun_while_it_waits() {
    use crate::harness::script::*;
    let mut w = world_of(0, 1, 3);
    w.horizon_ms = 10 * 60 * 1000;
    play(&mut w, &[New(0), Run, Partition(0, 2), Rotate(1, 0)], String::new());
    let under_way = |w: &World| w.node(0).node.status().values().any(|x| x.pass_waits.is_some());
    while !under_way(&w) {
        assert!(w.step(), "node 0 began no pass");
    }
    play(&mut w, &[Give(1, 0, Holder::Public, Reads), Run], String::new());
    assert_eq!(w.pass_waits, 2, "quiet waited for a pass begun while it waited");
    assert!(!w.passes_under_way(), "a pass under way at quiet");
}

// spec/sync-judgement.md §2 (Public key record: every holder on a thing's roster goes under its
// unit), spec/sync-set.md §2 (Node closure; Stubs): node 0 makes things 0 and 1, gives thing 1
// sync on thing 0 and the public sync on thing 0, and node 2's account sync on thing 1, telling
// no one; node 2 holds both by strongs. Keeping thing 0 in a blind store, it takes thing 1's record as a
// holder's, so its strong and grant make it keep thing 1 in a blind store. The oracle gives an account the
// record of each holder on the roster of what it reads or keeps in a blind store (failed: it knew thing 1's
// record only by a want's answer, none here, and counted node 2's entries under thing 1 as held
// for nothing).
#[test]
fn a_holder_on_a_kept_things_roster_is_known_by_its_record() {
    use crate::harness::script::*;
    let script = [New(0), New(0), Rotate(0, 1), Give(0, 0, Holder::Thing(1), Syncs), Give(0, 0, Holder::Public, Syncs), Give(0, 1, Holder::Node(2), Syncs), Strong(2, None, 0), Strong(2, None, 1)];
    let mut w = holds_on(0, 3, 3, &script, String::new(), false);
    let t = w.history.things[1].0;
    let set = w.engine(2).sync_set().expect("sync set");
    assert_eq!(set.ids.get(&osis_engine::sync::Unit::kept(t)), Some(&osis_engine::sync::Holding::Unread), "node 2 keeps thing 1 in a blind store");
}

// spec: none (test harness: a write's outcome is unknown only when its store fails): node 3,
// paired to node 0's account, removes node 2 before it holds the account's roles: the removal is
// refused, and node 2 is of the account still (`history::unpair`), reading what node 3 makes.
#[test]
fn a_refused_removal_removes_no_one() {
    use crate::harness::script::*;
    let w = holds_on(0, 2, 3, &[Pair(0), Unpair(3, 2), Run, New(3)], String::new(), false);
    assert!(w.node(2).account.is_some(), "node 2 is of its account");
}

// spec/sync-judgement.md §6 (Stops: it shows only the sync proofs of the secrets it holds that no
// step of its path bears), (notes/representation.md; interim: at once at a source that keeps nothing):
// node 2's account holds sync on node 0's thing, read by node 1's; node 2's is removed (node 2
// stops past its keys), then node 1's (a second step), then node 2's is granted sync again. Node 2
// takes the grant and stands at the readers' head, registered on at once from its step past its
// keys.
#[test]
fn a_store_granted_again_two_steps_past_its_head_reenters() {
    use crate::harness::script::*;
    let script = [New(0), Give(0, 0, Holder::Node(1), Reads), Strong(1, None, 0), Give(0, 0, Holder::Node(2), Syncs), Strong(2, None, 0), Run, Remove(0, 0, Holder::Node(2)), Run, Remove(0, 0, Holder::Node(1)), Run, Give(0, 0, Holder::Node(2), Syncs), Run];
    holds_on(0, 3, 3, &script, String::new(), false);
}

// spec/sync-set.md §3 (Stopping), spec/sync-store.md §5:
// node 1 keeps node 0's thing in a blind store (the public syncs it) and lets go
// of its strong; its device crashes at the release, before S's rows go. Restarted, it finds S
// synced still (what it syncs is durable), judges it left again and stops it (failed: what it
// synced was in memory alone, so the restart found rows of a unit neither synced nor keyed,
// judged them a deposit's and kept them for good).
#[test]
fn a_unit_whose_stop_a_crash_cut_stops_after_the_restart() {
    use crate::harness::script::*;
    let w = holds_on(0, 2, 2, &[New(0), Strong(1, None, 0), Give(0, 0, Holder::Public, Syncs), Run, Unstrong(1, None, 0), Disk(1, 0, Crash)], String::new(), false);
    assert_eq!(w.crashes, 1, "node 1 crashed");
    let t = w.history.things[0].0;
    let n: usize = [osis_engine::sync::Unit::thing(t), osis_engine::sync::Unit::kept(t)].iter().map(|u| w.store(1).entries(u).expect("entries").len()).sum();
    assert_eq!(n, 0, "node 1 keeps entries under the thing it let go of");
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

// spec/sync-opens.md §4 (Wanted; Asks: an ask is answered once the peer comes to share it):
// node 2 holds node 0's thing by a strong and names it wanted; node 0's account gives node 2's
// sync, untold, which answers nothing (a grant its holder was not told of is found by no one);
// a run later it gives the public read. Node 0 answers the kept ask then, the public now holding
// a role on the thing, and node 2 reads it (failed: asks were answered only when an open or how
// the node holds the thing moved, so the ask waited for good).
#[test]
fn an_ask_is_answered_once_the_public_comes_to_hold_a_role() {
    use crate::harness::script::*;
    let mut w = holds_on(0, 3, 3, &[New(0), Run, Strong(2, None, 0), Give(0, 0, Holder::Node(2), Syncs), Run, Give(0, 0, Holder::Public, Reads)], String::new(), false);
    let t = w.history.things[0].0;
    assert!(crate::harness::history::reads(w.engine(2), &t).value.is_some(), "node 2 reads thing 0");
}

// spec/sync-set.md §2 (Stubs: a node keeping X in a blind store follows X as a stub, serving its role
// entries), spec/sync-opens.md §4 (Wanted): node 3's thing is read by the public, then lowered to
// sync, so node 2 keeps it in a blind store; node 4, paired to node 2's account and reaching node 2 alone,
// strongs it, its record not held. Node 2 finds it, and serves its thing unit in the stub class:
// node 4 gets the record and the role entries and keeps the thing in a blind store too (failed: node 2
// synced no thing unit of it, so node 4 followed it as a stub that nothing served, for good).
#[test]
fn a_wanted_thing_is_served_as_a_stub_by_a_node_keeping_it_in_a_blind_store() {
    use crate::harness::script::*;
    let mut w = holds_on(0, 3, 4, &[New(3), Run, Give(0, 0, Holder::Public, Reads), Run, Pair(2), Lower(3, 0, Holder::Public, Syncs), Run, Strong(4, None, 0)], String::new(), false);
    let t = w.history.things[0].0;
    assert_eq!(w.engine(4).sync_holder(&osis_engine::sync::Unit::kept(t)).unwrap(), Some(osis_engine::sync::Holding::Unread), "node 4 keeps the thing in a blind store");
}

// spec/sync-set.md §2 (Stubs: a node keeping X in a blind store follows X's thing unit as a stub),
// spec/sync-store.md §3 (Head): node 1 keeps thing 0 in a blind store (the public syncs it) and node 2
// rotates it: node 1 takes the new sync epoch from the rotation's role entries, which reach it by thing
// 0's thing unit, and keeps the thing at its readers' head (failed: node 1 synced the kept unit
// alone, took the new epoch's secret and never established it, its head left one epoch behind).
#[test]
fn a_blind_store_follows_a_rotation_to_its_readers_head() {
    use crate::harness::script::*;
    let mut w = holds_on(0, 3, 4, &[New(2), Give(2, 0, Holder::Public, Reads), Strong(1, None, 0), Lower(2, 0, Holder::Public, Syncs), Rotate(2, 0)], String::new(), false);
    let t = w.history.things[0].0;
    let mut head = |i: usize| w.engine(i).unit_head(&t).unwrap().map(|h| h.head.id());
    let (h1, h2) = (head(1), head(2));
    assert!(h2.is_some(), "node 2 reads thing 0");
    assert_eq!(h1, h2, "node 1 keeps thing 0 in a blind store at its readers' head");
}

// spec/keys.md §15 (No secret taken back: a box the node's own claim reached), spec/sync-store.md
// §3 (Taking a claim): random short histories in which node 0 grants nodes 1 and 2 (kept apart or
// not) roles on things 0 and 1, then rotates thing 0, makes it or thing 1 an actor, writes and
// mints, mostly before the grantees run. A grant is logged under an epoch no head lists by the time
// its grantee meets the thing: the grantee finds only a later rotation's claim, takes its secrets
// while it holds no grant of its holders there, and reads the grant through its history. At quiet
// each node holds what the closure says (failed with `rotation::claimed` off: the grantee opened
// the claim and took nothing, never holding its grant; 3 seeds in 4, the default one among them).
// Seeds: OSIS_SYNC_START, OSIS_SYNC_SEEDS (default 1..2).
#[test]
fn a_grantee_meeting_rotations_past_its_grant_takes_its_claims_secrets() {
    use crate::harness::history::{Gives, Holder};
    use osis_crypto::{RngCore, SeededRng};
    let seeds = Seeds::from_env("OSIS_SYNC_START", "OSIS_SYNC_SEEDS", 1..2);
    seeds.run("a_grantee_meeting_rotations_past_its_grant", |s| format!("OSIS_SYNC_START={s} OSIS_SYNC_SEEDS=1"), |seed| {
        let mut rng = SeededRng::from_u64(seed ^ 0x636c_6169);
        let mut pick = |m: u64| rng.next_u64() % m;
        let gives = [Gives::Syncs, Gives::Reads, Gives::Writes];
        let mut h = Vec::new();
        if pick(4) != 0 {
            h.push(Step::Partition(1, 2));
        }
        h.extend([Step::New(0), Step::New(0)]);
        // node 1 granted on both things, node 2 on thing 0 and maybe thing 1
        h.push(Step::Grant(0, 0, 1, gives[pick(3) as usize]));
        h.push(Step::Grant(0, 1, 1, gives[pick(3) as usize]));
        h.push(Step::Grant(0, 0, 2, gives[pick(3) as usize]));
        if pick(2) == 0 {
            h.push(Step::Grant(0, 1, 2, gives[pick(3) as usize]));
        }
        // then a rotation of thing 0, and after it thing 0 made an actor (a grant to it), among
        // more rotations, writes and mintings in it
        let other = |pick: &mut dyn FnMut(u64) -> u64| match pick(4) {
            0 => Step::Write(0, pick(2) as usize),
            1 => Step::NewIn(0, 0),
            _ => Step::Rotate(0, 0),
        };
        let before: Vec<Step> = (0..pick(2)).map(|_| other(&mut pick)).collect();
        let mut after: Vec<Step> = (0..pick(3)).map(|_| other(&mut pick)).collect();
        let at = pick(after.len() as u64 + 1) as usize;
        after.insert(at, Step::Give(0, 1, Holder::Thing(0), gives[pick(3) as usize]));
        h.extend(before);
        h.push(Step::Rotate(0, 0));
        h.extend(after);
        h.push(Step::Run);
        let replay = format!("reference::holds_on({seed}, 3, 3, &script, String::new(), false)");
        holds_on(seed, 3, 3, &h, replay, false);
    });
}

// spec/sync-opens.md §4 (Wanted: an ask is answered once the peer comes to share it), spec/history.md
// §12 (What a held thing needs): node 2 makes thing 0 and gives node 1's account read,
// untold; after a run it gives the public sync, node 1 holds thing 0 by a strong, and node 2 takes
// the public's grant away before the next run. Node 1's want is answered while the public's
// grant stands; holding the record, its strong and its read grant make it read thing 0.
#[test]
fn a_want_answered_before_its_route_went_stays_found() {
    use crate::harness::script::*;
    let mut w = holds_on(0, 2, 3, &[New(2), Give(2, 0, Holder::Node(1), Reads), Run, Give(2, 0, Holder::Public, Syncs), Strong(1, None, 0), Remove(2, 0, Holder::Public)], String::new(), false);
    let t = w.history.things[0].0;
    assert!(crate::harness::history::reads(w.engine(1), &t).value.is_some(), "node 1 reads thing 0");
}

// spec/sync-opens.md §4 (Wanted: answered within an open covering the thing, which a peer with a proven role on it opens):
// node 2 makes thing 0, gives the public sync and takes it away after a run, then gives node 1's
// account read, untold; node 1 holds thing 0 by a strong. Node 1's role on thing 0, proven by the
// role parts node 2 holds, opens it: node 1 finds and reads thing 0 though no one told it.
#[test]
fn a_proven_role_finds_a_thing_untold() {
    use crate::harness::script::*;
    let mut w = holds_on(0, 2, 3, &[New(2), Give(2, 0, Holder::Public, Syncs), Run, Remove(2, 0, Holder::Public), Give(2, 0, Holder::Node(1), Reads), Strong(1, None, 0)], String::new(), false);
    let t = w.history.things[0].0;
    assert!(crate::harness::history::reads(w.engine(1), &t).value.is_some(), "node 1 reads thing 0");
}

// spec/sync-set.md §2 (Stubs: a held strong to a thing whose record the node holds follows it as
// a stub): node 0's account holds write on node 1's thing 0, which node 0 holds by a strong; the
// grant is removed, then node 1 gives the public read and takes it away again between two runs.
// Node 0 found thing 0 while the public could answer; holding its record, its strong keeps
// thing 0 a stub.
#[test]
fn a_thing_found_and_no_longer_readable_stays_a_stub() {
    use crate::harness::script::*;
    let mut w = holds_on(0, 2, 3, &[New(1), Give(1, 0, Holder::Node(0), Writes), Strong(0, None, 0), Unpair(0, 2), Remove(1, 0, Holder::Node(0)), Run, New(1), Write(1, 0), Give(1, 0, Holder::Public, Reads), Remove(1, 0, Holder::Public), Run], String::new(), false);
    let t = w.history.things[0].0;
    let set = w.engine(0).sync_set().expect("sync set");
    assert_eq!(set.ids.get(&osis_engine::sync::Unit::thing(t)), Some(&osis_engine::sync::Holding::Stub), "node 0 follows thing 0 as a stub");
}

// spec: none (harness quiet check; issues/differential-classes.md, A caught-up reader lacks a must-hold body): node 1 makes thing 0
// readable by the public and pairs node 3; after a run it gives node 0's account read, node 3
// rotates, node 1 lowers node 0's account to sync and powers off; node 0 then holds thing 0 by a
// strong. At quiet a caught-up reader lacks bodies a holder must hold (`World` quiet check).
#[test]
#[ignore = "issues/differential-classes.md"]
fn a_caught_up_reader_holds_every_must_hold_body() {
    use crate::harness::script::*;
    holds_on(0, 2, 3, &[New(1), Give(1, 0, Holder::Public, Reads), Pair(1), Run, Give(1, 0, Holder::Node(0), Reads), Rotate(3, 0), Lower(1, 0, Holder::Node(0), Syncs), PowerOff(1), Strong(0, None, 0)], String::new(), false);
}

// spec: none (harness quiet check; issues/differential-classes.md, A paired node holding no role on its account): node 1 pairs node
// 3, whose device fails its 13th write. At quiet node 3 holds no role on its account.
#[test]
#[ignore = "issues/differential-classes.md"]
fn a_paired_node_whose_write_failed_holds_its_role() {
    use crate::harness::script::*;
    holds_on(0, 2, 3, &[Pair(1), Disk(3, 13, Fail)], String::new(), false);
}

// spec: none (property: spec/overview.md Convergence; issues/differential-classes.md, A node reads a thing unlike the reference): node 0 makes thing 0,
// node 1 holds it by a strong, node 0 gives the public read; after a run node 0 removes node 2
// from its account and writes thing 0. At quiet node 1 reads thing 0 unlike its account's twin.
#[test]
#[ignore = "issues/differential-classes.md"]
fn a_reader_reads_a_write_after_a_node_removal_as_the_reference() {
    use crate::harness::script::*;
    holds_on(0, 2, 3, &[New(0), Strong(1, None, 0), Give(0, 0, Holder::Public, Reads), Run, Unpair(0, 2), Write(0, 0)], String::new(), false);
}
