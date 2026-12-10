//! A holder left out, and parts that wait for what they name (spec/keys.md §12 Left out,
//! Encrypting under, Held keyset, Established and current, Key access). X holds peer Q (read)
//! under admin P; Y is Bob's, Dave an admin of it. P removes Q from X; Bob learns the removal but
//! holds no keyset of X made since, so X's only keyset he holds is blocked at him; Dave learns
//! nothing of it and holds X's old keyset, which Q opens.
//!
//! Invariant: a write Bob makes knowing the removal is opened by Q through no box another node
//! writes later, whatever that node was told (`NoLeak` in core/test/tla/forks/ForkSeed.tla).

#![allow(clippy::unwrap_used)]
use super::tests::{grant, held_by, newest_read, openable, put_on, reads_key, sealable_actor, send_skipping, synced, target_thing};
use osis_schema::core_types as ct;
use crate::flows::Lowering;
use crate::local_peer::LocalPeer;
use osis_base::{CommitId, Role, Tid};
use std::collections::BTreeSet;

const P: usize = 0;
const Q: usize = 1;
const BOB: usize = 2;
const DAVE: usize = 3;

struct World {
    lp: LocalPeer,
    x: Tid,
    y: Tid,
    /// Q's secrets of X before its removal.
    q_keys: BTreeSet<(Tid, Role, osis_crypto::Epoch)>,
    /// P's removal of Q (with X's rotation).
    rm: CommitId,
}

/// X (Q reading, P its admin) and Y (Bob's, Dave admin), all synced; P removes Q from X, and Bob
/// holds the removal without its `keys.0` part on X. `x_on_y`: X already holds read on Y.
fn world(x_on_y: bool) -> World {
    let (lp, (x, y, q_keys, rm)) = LocalPeer::cached(&format!("rotation::tests_left_out::world/{x_on_y}"), || {
        let mut lp = synced(4);
        let tid = |lp: &LocalPeer, i: usize| lp.peers[i].engine.tid();
        let x = sealable_actor(&mut lp, P);
        let q = tid(&lp, Q);
        lp.peers[P].engine.grant(&x, &q, &grant(Role::Read)).unwrap();
        lp.sync_all().unwrap();
        let y = target_thing(&mut lp, BOB);
        let dave = tid(&lp, DAVE);
        lp.peers[BOB].engine.grant(&y, &dave, &grant(Role::Admin)).unwrap();
        if x_on_y {
            lp.peers[BOB].engine.grant(&y, &x, &grant(Role::Read)).unwrap();
        }
        lp.sync_all().unwrap();
        let q_keys = held_by(&lp, Q, &[x]);
        assert!(!q_keys.is_empty(), "Q reads X");
        let before = lp.commit_ids(P);
        lp.peers[P].engine.lower(&x, &Lowering { holder: q, new: None, retain: None }).unwrap();
        let rm = *lp.commit_ids(P).difference(&before).next().unwrap();
        // Bob: the removal's grant writes, not X's keyset it rotates
        removal_alone(&mut lp, BOB, x, rm);
        assert!(lp.peers[BOB].engine.core.role_now(&q, &x).is_none(), "Bob holds Q's removal");
        (lp, (x, y, q_keys, rm))
    });
    World { lp, x, y, q_keys, rm }
}

/// Peer `to` takes removal `rm` (P's) cut to its grant writes on `x`, without X's keyset it rotates.
fn removal_alone(lp: &mut LocalPeer, to: usize, x: Tid, rm: CommitId) {
    for pk in lp.packages_for(P, to).unwrap().into_iter().filter(|p| p.id == rm) {
        let b = osis_commit::CommitBlob::decode(&pk.bytes).unwrap();
        let cut = osis_commit::rewrite(&b, |ai| b.header.aspects.get(ai).is_some_and(|a| a.tid == x && a.ak.as_str() != "roles.0"));
        lp.peers[to].receive(&cut.encode(), pk.blobs.clone()).unwrap();
    }
}

/// Bob writes on Y; Dave, holding everything of Bob's but the removal, completes a pass of Y
/// (re-seals) and settles. Whether Q opens the epoch Bob wrote under from Dave's state.
fn bob_writes_dave_reseals(w: &mut World) -> bool {
    let lp = &mut w.lp;
    // the role duty sync runs before a write
    lp.role_duties(BOB).unwrap();
    put_on(lp, BOB, w.y, "k", 1);
    let written = newest_read(lp, BOB, w.y).unwrap();
    send_skipping(lp, BOB, DAVE, &BTreeSet::from([w.rm]));
    lp.role_duties(DAVE).unwrap();
    lp.peers[DAVE].engine.upkeep_after_pass(&w.y).unwrap();
    let q = lp.peers[Q].engine.tid();
    openable(lp, DAVE, &[w.y], q, w.q_keys.clone()).contains(&(w.y, Role::Read, written))
}

/// The issue's first world: Bob grants X read on Y while X's only keyset he holds is blocked at
/// him. Dave holds the grant and X's old keyset (failed: the grant boxed and recorded nothing,
/// Dave re-sealed X at it into the epoch Bob wrote under).
#[test]
fn a_grant_leaving_its_holder_out_keeps_it_out_where_it_travels() {
    let mut w = world(false);
    w.lp.peers[BOB].engine.grant(&w.y, &w.x, &grant(Role::Read)).unwrap();
    assert!(!bob_writes_dave_reseals(&mut w), "Q opens what Bob wrote knowing its removal");
}

/// The issue's second world: X holds read on Y, and Bob, knowing the removal, rotates Y leaving X
/// out with nothing recorded (as a rotator not knowing X held a role would). Dave re-seals X at
/// its old keyset into that epoch (failed: Bob wrote under it, nothing blocking it at him).
#[test]
fn an_epoch_leaving_a_holder_out_unrecorded_is_blocked_where_its_keysets_are() {
    let mut w = world(true);
    let rot = BTreeSet::from([Role::Sync, Role::Read]);
    super::tests::rotate_as(&mut w.lp, BOB, w.y, &rot, &[(w.x, None)]).unwrap();
    assert!(!bob_writes_dave_reseals(&mut w), "Q opens what Bob wrote knowing its removal");
}

/// A grant leaving its holder out records why (spec/keys.md §12 Left out), as a rotation does:
/// Bob's grant records X left out at its old keyset with the removal for cause, so his epochs
/// leave X out recorded and he writes with no rotation, and Dave, holding the record, re-seals
/// nothing (failed: recording nothing, the grant left Y's epochs blocked at Bob, who rotated).
#[test]
fn a_grant_leaving_its_holder_out_records_it() {
    let mut w = world(false);
    let c = w.lp.peers[BOB].engine.grant(&w.y, &w.x, &grant(Role::Read)).unwrap().commits[0];
    let (x, y) = (w.x, w.y);
    let recs = w.lp.peers[BOB].engine.run(|tx| {
        let e = tx.core.epochs(&y).unwrap().read.newest_held().unwrap().0;
        super::members::records_at(tx, &y, Role::Read, &e)
    });
    let recs = recs.unwrap();
    assert!(recs.get(&x).is_some_and(|ks| ks.values().any(|c| c.contains(&w.rm))), "the grant records X left out for the removal: {recs:?}");
    let made = w.lp.role_duties(BOB).unwrap();
    assert!(made.is_empty(), "no rotation at Bob after the grant {c:?}: {made:?}");
    assert!(!bob_writes_dave_reseals(&mut w), "Q opens what Bob wrote knowing its removal");
}

/// One step of `left_out_history`.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// Bob grants X read on Y (once, where X holds nothing on Y yet).
    Grant,
    /// Bob rotates Y leaving X out with nothing recorded.
    Unrecorded,
    /// Bob runs his role duty and writes; the epoch written under is noted.
    Write,
    /// Dave takes everything of Bob's but the removal, runs his role duty and re-seals.
    Dave,
    /// Bob takes everything of Dave's, runs his role duty and re-seals.
    Bob,
    /// Bob takes X's keyset made knowing the removal.
    Keyset,
    /// Dave takes everything of Bob's but the removal (X's keyset made knowing it) and rotates Y.
    DaveRotates,
}

/// A random history in the world (X holding read on Y or not): no epoch Bob wrote under knowing
/// the removal is opened by Q from Bob's or Dave's state, whatever Dave was told.
fn left_out_history(seed: u64) {
    let mut rng = super::tests::Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let x_on_y = rng.next(2) == 1;
    let mut w = world(x_on_y);
    let q = w.lp.peers[Q].engine.tid();
    let (mut granted, mut written) = (x_on_y, BTreeSet::new());
    let mut log = Vec::new();
    for _ in 0..8 {
        let step = [Step::Grant, Step::Unrecorded, Step::Write, Step::Write, Step::Dave, Step::Bob, Step::Keyset, Step::DaveRotates][rng.next(8) as usize];
        log.push(step);
        let lp = &mut w.lp;
        match step {
            Step::Grant if !granted => {
                granted = true;
                lp.peers[BOB].engine.grant(&w.y, &w.x, &grant(Role::Read)).unwrap();
            }
            Step::Grant => {}
            Step::Unrecorded => {
                let rot = BTreeSet::from([Role::Sync, Role::Read]);
                super::tests::rotate_as(lp, BOB, w.y, &rot, &[(w.x, None)]).unwrap();
            }
            Step::Write => {
                lp.role_duties(BOB).unwrap();
                put_on(lp, BOB, w.y, "k", log.len() as i64);
                written.insert(newest_read(lp, BOB, w.y).unwrap());
            }
            Step::Dave => {
                send_skipping(lp, BOB, DAVE, &BTreeSet::from([w.rm]));
                lp.role_duties(DAVE).unwrap();
                lp.peers[DAVE].engine.upkeep_after_pass(&w.y).unwrap();
            }
            Step::Bob => {
                send_skipping(lp, DAVE, BOB, &BTreeSet::new());
                lp.role_duties(BOB).unwrap();
                lp.peers[BOB].engine.upkeep_after_pass(&w.y).unwrap();
            }
            Step::Keyset => send_skipping(lp, P, BOB, &BTreeSet::new()),
            Step::DaveRotates => {
                send_skipping(lp, BOB, DAVE, &BTreeSet::from([w.rm]));
                super::tests::rotate_as(lp, DAVE, w.y, &BTreeSet::from([Role::Sync, Role::Read]), &[]).unwrap();
            }
        }
        for i in [BOB, DAVE] {
            let o = openable(&mut w.lp, i, &[w.y], q, w.q_keys.clone());
            let leak: Vec<_> = written.iter().filter(|e| o.contains(&(w.y, Role::Read, **e))).collect();
            assert!(leak.is_empty(), "seed {seed}: after {log:?}, Q opens {leak:?} from peer {i}'s state");
        }
    }
}

// spec/keys.md §11 (Encrypting under), §5 (Held keyset), §9 (Established and current), §2 (Key access): the
// randomized differential: `left_out_history` over a few seeds (a property: seeds 0..24). Fails with an unrecorded epoch
// blocking nothing, with a record read void for want of its cause, with a grant's tenure or a
// rotation counted while what its boxes name is not held, and with an epoch taken in while one
// it lists waits (a grant recording nothing then only costs Bob a rotation,
// `a_grant_leaving_its_holder_out_records_it`).
#[test]
#[ignore = "property"]
fn left_out_holds_plain() {
    let name = "rotation::tests_left_out::left_out_holds_plain";
    let replay = |_: u64| format!("cargo test -p osis-engine --lib -- --ignored --exact {name}");
    osis_base::testenv::run_seeds(name, &(0..24).collect::<Vec<u64>>(), false, replay, left_out_history);
}

/// A grant by a reader with may-grant, leaving its holder out, records nothing (a left-out record
/// needs write, spec/keys.md §4 Boxes) and is written all the same: Bob, a reader of Z with
/// may-grant, grants X read on Z while X's only keyset he holds is blocked at him (failed: the
/// record's write refused the grant).
#[test]
fn a_readers_may_grant_grant_leaving_its_holder_out_records_nothing() {
    let mut w = world(false);
    let lp = &mut w.lp;
    let z = target_thing(lp, DAVE);
    let bob = lp.peers[BOB].engine.tid();
    lp.peers[DAVE].engine.grant(&z, &bob, &ct::Grant { may_grant: true, ..grant(Role::Read) }).unwrap();
    send_skipping(lp, DAVE, BOB, &BTreeSet::new());
    lp.peers[BOB].engine.grant(&z, &w.x, &grant(Role::Read)).unwrap();
    let x = w.x;
    let recs = lp.peers[BOB].engine.run(|tx| {
        let e = tx.core.epochs(&z).unwrap().read.newest_held().unwrap().0;
        super::members::records_at(tx, &z, Role::Read, &e)
    });
    assert!(!recs.unwrap().contains_key(&x), "a reader records nothing");
}


/// Bob, holding X's keyset made knowing the removal, grants X read on Y (boxing it there) and
/// writes; Dave holds the grant and the write but not that keyset. The grant's tenure waits at
/// Dave (spec/keys.md §2 Key access, Taken in for keys): his rotation of Y boxes X nowhere
/// (failed: it boxed X at its old keyset, Q's, and its history handed Q what Bob wrote).
#[test]
fn a_grant_boxing_a_keyset_not_held_seals_its_holder_nowhere() {
    let mut w = world(false);
    let lp = &mut w.lp;
    send_skipping(lp, P, BOB, &BTreeSet::new());
    lp.peers[BOB].engine.grant(&w.y, &w.x, &grant(Role::Read)).unwrap();
    lp.role_duties(BOB).unwrap();
    put_on(lp, BOB, w.y, "k", 1);
    let written = newest_read(lp, BOB, w.y).unwrap();
    send_skipping(lp, BOB, DAVE, &BTreeSet::from([w.rm]));
    let rot = BTreeSet::from([Role::Sync, Role::Read]);
    let made = super::tests::rotate_as(lp, DAVE, w.y, &rot, &[]).unwrap();
    let (x, y) = (w.x, w.y);
    let boxed = lp.peers[DAVE].engine.run(|tx| made.iter().map(|e| super::members::boxed_keysets(tx, &y, Role::Read, e)).collect::<crate::Result<Vec<_>>>()).unwrap();
    assert!(boxed.iter().flatten().all(|(m, _)| *m != x), "Dave seals X: {boxed:?}");
    let q = lp.peers[Q].engine.tid();
    assert!(!openable(lp, DAVE, &[y], q, w.q_keys.clone()).contains(&(y, Role::Read, written)), "Q opens what Bob wrote knowing its removal");
}

/// spec/keys.md §12 Taken in for keys, spec/history.md §3 Kept while live: as above, but Dave
/// first rotates Y while the grant waits (leaving X out: the grant's box leaves Y's state), then
/// snapshots Y's `secrets.0` and passes `ROLE_KEEP`. The grant's part stays, naming a keyset Dave
/// lacks, so his next rotation still boxes X nowhere (failed: the part dropped under the
/// snapshot, the grant counted taken in, and Dave sealed X at its old keyset, Q's).
#[test]
fn a_waiting_grants_part_outlasts_its_cover() {
    let mut w = world(false);
    let lp = &mut w.lp;
    send_skipping(lp, P, BOB, &BTreeSet::new());
    let g = lp.peers[BOB].engine.grant(&w.y, &w.x, &grant(Role::Read)).unwrap().commits[0];
    send_skipping(lp, BOB, DAVE, &BTreeSet::from([w.rm]));
    let (x, y) = (w.x, w.y);
    let rot = BTreeSet::from([Role::Sync, Role::Read]);
    super::tests::rotate_as(lp, DAVE, y, &rot, &[]).unwrap();
    let secrets = osis_base::Ak::new("secrets.0").unwrap();
    lp.peers[DAVE].engine.snapshot(&y, &secrets).unwrap().unwrap();
    lp.advance(osis_base::format::ROLE_KEEP_MS + 1);
    assert!(super::tests::drop_covered(lp, DAVE, y) > 0, "Dave drops a body his snapshot covers");
    assert!(crate::retention::held_part(&lp.peers[DAVE].engine.core, &g, &y, &secrets).is_some(), "the grant's part, naming a keyset Dave lacks, stays");
    lp.advance(1_000);
    let made = super::tests::rotate_as(lp, DAVE, y, &rot, &[]).unwrap();
    let boxed = lp.peers[DAVE].engine.run(|tx| made.iter().map(|e| super::members::boxed_keysets(tx, &y, Role::Read, e)).collect::<crate::Result<Vec<_>>>()).unwrap();
    assert!(boxed.iter().flatten().all(|(m, _)| *m != x), "Dave seals X: {boxed:?}");
}

/// X holds read on Y; Bob takes X's keyset made knowing the removal, rotates Y (boxing X there)
/// and writes; Dave holds that rotation and the write but not the keyset. Bob's epoch waits at
/// Dave (spec/keys.md §9 Established and current: the keysets its box records name), so Dave's
/// rotation does not carry it (failed: it did, boxing X at its old keyset, Q's).
#[test]
fn a_rotation_boxing_a_keyset_not_held_waits() {
    let mut w = world(true);
    let lp = &mut w.lp;
    send_skipping(lp, P, BOB, &BTreeSet::new());
    lp.role_duties(BOB).unwrap();
    put_on(lp, BOB, w.y, "k", 1);
    let written = newest_read(lp, BOB, w.y).unwrap();
    send_skipping(lp, BOB, DAVE, &BTreeSet::from([w.rm]));
    let y = w.y;
    assert!(lp.peers[DAVE].engine.epochs(&y).unwrap().read.get(&written).is_some_and(|i| i.waiting && i.established.is_none()), "Bob's epoch waits at Dave");
    let rot = BTreeSet::from([Role::Sync, Role::Read]);
    super::tests::rotate_as(lp, DAVE, y, &rot, &[]).unwrap();
    let q = lp.peers[Q].engine.tid();
    assert!(!openable(lp, DAVE, &[y], q, w.q_keys.clone()).contains(&(y, Role::Read, written)), "Q opens what Bob wrote knowing its removal");
    // once the keyset comes, Bob's epoch is taken in
    send_skipping(lp, P, DAVE, &BTreeSet::new());
    assert!(lp.peers[DAVE].engine.epochs(&y).unwrap().read.is_established(&written), "taken in with the keyset");
}

/// spec/keys.md §9 Established, spec/history.md §4 Kept for keys: as above, but Bob rotates Y twice
/// (w4 boxing X at the keyset Dave lacks, then w5 removing w4's boxes) and snapshots Y's
/// `secrets.0`; Dave holds it all but the removal, and passes `ROLE_KEEP`. w4's rotation commit
/// keeps its `secrets.0` part while w4 is unsuperseded at Dave, so w4 still waits and Dave's
/// upkeep hands Q nothing (failed: the part dropped under Bob's snapshot, which holds w4's boxes
/// removed, so w4 named no keyset, was established, and Dave re-sealed X there at Q's keyset).
#[test]
fn a_waiting_epochs_rotation_outlasts_its_cover() {
    let mut w = world(true);
    let lp = &mut w.lp;
    let y = w.y;
    send_skipping(lp, P, BOB, &BTreeSet::new());
    lp.role_duties(BOB).unwrap();
    let rot = BTreeSet::from([Role::Sync, Role::Read]);
    let before = lp.commit_ids(BOB);
    super::tests::rotate_as(lp, BOB, y, &rot, &[]).unwrap();
    let r4 = *lp.commit_ids(BOB).difference(&before).next().unwrap();
    let w4 = newest_read(lp, BOB, y).unwrap();
    lp.advance(1_000);
    super::tests::rotate_as(lp, BOB, y, &rot, &[]).unwrap();
    let secrets = osis_base::Ak::new("secrets.0").unwrap();
    lp.peers[BOB].engine.snapshot(&y, &secrets).unwrap().unwrap();
    send_skipping(lp, BOB, DAVE, &BTreeSet::from([w.rm]));
    let waits = |lp: &LocalPeer| lp.peers[DAVE].engine.epochs(&y).unwrap().read.get(&w4).is_some_and(|i| i.waiting && i.established.is_none());
    assert!(waits(lp), "w4 waits at Dave");
    lp.advance(osis_base::format::ROLE_KEEP_MS + 1);
    assert!(super::tests::drop_covered(lp, DAVE, y) > 0, "Dave drops a body Bob's snapshot covers");
    assert!(crate::retention::held_part(&lp.peers[DAVE].engine.core, &r4, &y, &secrets).is_some(), "w4's rotation commit keeps its part");
    assert!(waits(lp), "w4 still waits at Dave");
    lp.role_duties(DAVE).unwrap();
    lp.peers[DAVE].engine.upkeep_after_pass(&y).unwrap();
    let q = lp.peers[Q].engine.tid();
    assert!(!openable(lp, DAVE, &[y], q, w.q_keys.clone()).contains(&(y, Role::Read, w4)), "Q opens w4 from Dave's state");
}

/// spec/history.md §4 Kept for keys (the rotation commit's part while its epoch is unsuperseded),
/// notes/growth.md: Bob rotates Y, every keyset its boxes name held, and snapshots Y's
/// `secrets.0`; past `ROLE_KEEP` the rotation's part stays while its epoch is current, and goes
/// once a second rotation supersedes it, the second's staying instead: one part per
/// unsuperseded epoch (failed without the keep: the first part dropped under the first snapshot).
#[test]
fn a_rotations_part_is_kept_while_its_epoch_is_unsuperseded() {
    let mut w = world(false);
    let (lp, y) = (&mut w.lp, w.y);
    let secrets = osis_base::Ak::new("secrets.0").unwrap();
    let rot = BTreeSet::from([Role::Sync, Role::Read]);
    let rotate = |lp: &mut LocalPeer| -> CommitId {
        let before = lp.commit_ids(BOB);
        super::tests::rotate_as(lp, BOB, y, &rot, &[]).unwrap();
        let c = *lp.commit_ids(BOB).difference(&before).next().unwrap();
        lp.peers[BOB].engine.snapshot(&y, &secrets).unwrap().unwrap();
        lp.advance(osis_base::format::ROLE_KEEP_MS + 1);
        super::tests::drop_covered(lp, BOB, y);
        c
    };
    let held = |lp: &LocalPeer, c: &CommitId| crate::retention::held_part(&lp.peers[BOB].engine.core, c, &y, &secrets).is_some();
    let r1 = rotate(lp);
    assert!(held(lp, &r1), "the rotation of the current epochs keeps its part");
    let r2 = rotate(lp);
    assert!(!held(lp, &r1) && held(lp, &r2), "the superseded rotation's part goes, the current one's stays");
}

/// As above: Bob's write names the epoch it is under (spec/wire.md §4 `WriteEpoch`), and its part
/// waits at Dave while that epoch does (spec/commits.md §4 Apply: a write is taken in only with
/// the epoch it names), joining once the keyset comes (failed: it applied at once, read under an
/// epoch Dave had not taken in).
#[test]
fn a_write_naming_a_waiting_epoch_waits_with_it() {
    let mut w = world(true);
    let lp = &mut w.lp;
    send_skipping(lp, P, BOB, &BTreeSet::new());
    lp.role_duties(BOB).unwrap();
    put_on(lp, BOB, w.y, "k", 1);
    let written = newest_read(lp, BOB, w.y).unwrap();
    send_skipping(lp, BOB, DAVE, &BTreeSet::from([w.rm]));
    let y = w.y;
    assert!(lp.peers[DAVE].engine.epochs(&y).unwrap().read.get(&written).is_some_and(|i| i.waiting), "Bob's epoch waits at Dave");
    assert!(!reads_key(lp, DAVE, y, "k"), "Dave applies a write under an epoch that waits");
    assert!(lp.peers[DAVE].engine.pending().iter().any(|(_, r)| matches!(r, crate::Reason::Epoch(t, e) if *t == y && *e == written)), "it waits for its epoch: {:?}", lp.peers[DAVE].engine.pending());
    send_skipping(lp, P, DAVE, &BTreeSet::new());
    assert!(lp.peers[DAVE].engine.epochs(&y).unwrap().read.is_established(&written), "taken in with the keyset");
    assert!(reads_key(lp, DAVE, y, "k"), "the write joins with its epoch");
}

/// As above, the write first: before Bob's rotation Dave knows no such epoch, so nothing waits
/// and the write joins; the rotation makes its epoch wait, and the write waits with it, as at a
/// node holding both from the start (spec/commits.md §4 Apply; failed: it stayed joined, read
/// under an epoch that waits).
#[test]
fn a_joined_write_waits_once_its_epoch_does() {
    let mut w = world(true);
    let lp = &mut w.lp;
    send_skipping(lp, P, BOB, &BTreeSet::new());
    let before = lp.commit_ids(BOB);
    lp.role_duties(BOB).unwrap();
    let rotations: BTreeSet<CommitId> = lp.commit_ids(BOB).difference(&before).copied().collect();
    assert!(!rotations.is_empty(), "Bob rotates Y first");
    put_on(lp, BOB, w.y, "k", 1);
    let written = newest_read(lp, BOB, w.y).unwrap();
    let y = w.y;
    send_skipping(lp, BOB, DAVE, &rotations.iter().copied().chain([w.rm]).collect());
    assert!(lp.peers[DAVE].engine.epochs(&y).unwrap().read.get(&written).is_none(), "Dave knows no epoch Bob wrote under");
    assert!(reads_key(lp, DAVE, y, "k"), "the write joins, naming an epoch not known here");
    send_skipping(lp, BOB, DAVE, &BTreeSet::from([w.rm]));
    assert!(lp.peers[DAVE].engine.epochs(&y).unwrap().read.get(&written).is_some_and(|i| i.waiting), "Bob's epoch waits at Dave");
    assert!(!reads_key(lp, DAVE, y, "k"), "the write stays joined under an epoch that waits");
    send_skipping(lp, P, DAVE, &BTreeSet::new());
    assert!(reads_key(lp, DAVE, y, "k"), "the write joins again with its epoch");
}

/// As above, the write purged by Dave: a purged write is nothing, waiting or joined. Given the
/// rotation first, the write waits on its epoch when the request strips it; given the write
/// first, it joins and drops before its epoch waits. Either way nothing of it is pending
/// (spec/history.md §8 Waiting parts; failed: the waiting copy stayed pending on its epoch with
/// nothing left to join, so arrival order decided what pends).
#[test]
fn a_purged_write_waits_for_nothing() {
    for write_first in [false, true] {
        let mut w = world(true);
        let lp = &mut w.lp;
        send_skipping(lp, P, BOB, &BTreeSet::new());
        let before = lp.commit_ids(BOB);
        lp.role_duties(BOB).unwrap();
        let rotations: BTreeSet<CommitId> = lp.commit_ids(BOB).difference(&before).copied().collect();
        let before = lp.commit_ids(BOB);
        put_on(lp, BOB, w.y, "k", 1);
        let write = *lp.commit_ids(BOB).difference(&before).next().unwrap();
        let written = newest_read(lp, BOB, w.y).unwrap();
        let y = w.y;
        let skip = if write_first { rotations.iter().copied().chain([w.rm]).collect() } else { BTreeSet::from([w.rm]) };
        send_skipping(lp, BOB, DAVE, &skip);
        let pends = |lp: &LocalPeer| lp.peers[DAVE].engine.pending().iter().any(|(c, _)| *c == write);
        assert_eq!(pends(lp), !write_first, "the write waits on its epoch where Dave knows it");
        let item = lp.peers[DAVE].engine.purge_item(&write, y, osis_base::Ak::new("x:m.0").unwrap()).unwrap();
        let mut m = crate::Mutation::new();
        m.set(y, &ct::PURGE, &lp.peers[DAVE].engine.wall()).unwrap();
        m.purge(item);
        lp.peers[DAVE].engine.commit_hostile(m).unwrap().unwrap();
        send_skipping(lp, BOB, DAVE, &BTreeSet::from([w.rm]));
        let e = &lp.peers[DAVE].engine;
        assert!(e.epochs(&y).unwrap().read.get(&written).is_some_and(|i| i.waiting), "{write_first}: Bob's epoch waits at Dave");
        let m = e.core.ix.commits.get(&write).unwrap();
        assert!(matches!(m.hold(0), Some(crate::engine::Hold::Dropped(_))), "{write_first}: the write is gone: {:?}", m.hold(0));
        assert!(!pends(lp), "{write_first}: the purged write pends: {:?}", lp.peers[DAVE].engine.pending());
    }
}

/// As above, the write P's, purged by Dave while its whole commit pends there (P's grant on Y not
/// held yet: unjudgeable): its part pends with the commit, stripped to nothing. Once the grant
/// comes the commit applies and the part would wait on Bob's epoch: with nothing left it goes,
/// as where it was stripped already waiting (spec/history.md §8 Waiting parts).
#[test]
fn a_write_purged_while_its_commit_pends_waits_for_nothing() {
    let mut w = world(true);
    let lp = &mut w.lp;
    let y = w.y;
    send_skipping(lp, P, BOB, &BTreeSet::new());
    lp.role_duties(BOB).unwrap();
    let p = lp.peers[P].engine.tid();
    let g = lp.peers[BOB].engine.grant(&y, &p, &grant(Role::Write)).unwrap().commits[0];
    send_skipping(lp, BOB, P, &BTreeSet::new());
    let written = newest_read(lp, BOB, y).unwrap();
    assert_eq!(newest_read(lp, P, y), Some(written), "P writes under Bob's newest epoch");
    let before = lp.commit_ids(P);
    put_on(lp, P, y, "k", 1);
    let write = *lp.commit_ids(P).difference(&before).next().unwrap();
    let skip = BTreeSet::from([w.rm, g]);
    send_skipping(lp, BOB, DAVE, &skip);
    send_skipping(lp, P, DAVE, &skip);
    let pends = |lp: &LocalPeer| lp.peers[DAVE].engine.pending().iter().any(|(c, _)| *c == write);
    assert!(pends(lp) && !lp.peers[DAVE].engine.core.ix.commits.contains_key(&write), "the write's commit pends at Dave");
    let item = lp.peers[P].engine.purge_item(&write, y, osis_base::Ak::new("x:m.0").unwrap()).unwrap();
    // stamped after the write: Dave's clock has not taken in a stamp of a commit that pends
    lp.advance(7);
    let mut m = crate::Mutation::new();
    m.set(y, &ct::PURGE, &lp.peers[DAVE].engine.wall()).unwrap();
    m.purge(item);
    lp.peers[DAVE].engine.commit_hostile(m).unwrap().unwrap();
    // a copy coming again is a look at the pending commit: the request strips it there
    send_skipping(lp, P, DAVE, &skip);
    assert_eq!(lp.peers[DAVE].engine.stripped_count(&write).unwrap(), 1, "stripped while its commit pends");
    send_skipping(lp, BOB, DAVE, &BTreeSet::from([w.rm]));
    let e = &lp.peers[DAVE].engine;
    assert!(e.epochs(&y).unwrap().read.get(&written).is_some_and(|i| i.waiting), "Bob's epoch waits at Dave");
    assert!(e.core.ix.commits.contains_key(&write), "the write's commit applies with the grant");
    assert!(!pends(lp), "the purged write pends: {:?}", lp.peers[DAVE].engine.pending());
    let m = lp.peers[DAVE].engine.core.ix.commits.get(&write).unwrap();
    assert!(matches!(m.hold(0), Some(crate::engine::Hold::Dropped(_))), "the write is gone: {:?}", m.hold(0));
}

/// As above, the write dropped as covered first: Bob compacts it under a later epoch Dave does
/// not know. Once the write's epoch waits, the write waits too, its body fetched again, as at a
/// node given the rotation first, where a waiting part keeps its body (spec/commits.md §4 Apply,
/// spec/history.md §4 Keep bounds; failed: it stayed dropped as covered, its commit not pending).
#[test]
fn a_write_dropped_as_covered_waits_once_its_epoch_does() {
    let mut w = world(true);
    let lp = &mut w.lp;
    send_skipping(lp, P, BOB, &BTreeSet::new());
    let before = lp.commit_ids(BOB);
    lp.role_duties(BOB).unwrap();
    let first: BTreeSet<CommitId> = lp.commit_ids(BOB).difference(&before).copied().collect();
    assert!(!first.is_empty(), "Bob rotates Y first");
    let before = lp.commit_ids(BOB);
    put_on(lp, BOB, w.y, "k", 1);
    let write = *lp.commit_ids(BOB).difference(&before).next().unwrap();
    let written = newest_read(lp, BOB, w.y).unwrap();
    let y = w.y;
    let before = lp.commit_ids(BOB);
    super::tests::rotate_as(lp, BOB, y, &BTreeSet::from([Role::Sync, Role::Read]), &[]).unwrap();
    let later: BTreeSet<CommitId> = lp.commit_ids(BOB).difference(&before).copied().collect();
    put_on(lp, BOB, y, "j", 2);
    let ak = osis_base::Ak::new("x:m.0").unwrap();
    lp.peers[BOB].engine.snapshot(&y, &ak).unwrap().unwrap();
    // Dave: the write and its cover, neither rotation
    let skip: BTreeSet<CommitId> = first.iter().chain(&later).copied().chain([w.rm]).collect();
    send_skipping(lp, BOB, DAVE, &skip);
    // node-sync's covered drop (refused unless a held valid snapshot covers it)
    lp.peers[DAVE].engine.drop_body(&write, &y, &ak).unwrap();
    let part = |lp: &LocalPeer| {
        let m = lp.peers[DAVE].engine.core.ix.commits.get(&write).unwrap();
        m.hold(m.aspect(&y, &ak).unwrap()).cloned()
    };
    assert!(matches!(part(lp), Some(crate::engine::Hold::Dropped(d)) if d.as_cover()), "the write drops as covered: {:?}", part(lp));
    // the write's epoch: waiting at Dave (no removal)
    for pk in lp.packages_for(BOB, DAVE).unwrap().into_iter().filter(|p| first.contains(&p.id)) {
        let _ = lp.peers[DAVE].receive(&pk.bytes, pk.blobs.clone());
    }
    assert!(lp.peers[DAVE].engine.epochs(&y).unwrap().read.get(&written).is_some_and(|i| i.waiting), "Bob's epoch waits at Dave");
    assert!(matches!(part(lp), Some(crate::engine::Hold::Missing(_))), "the write is no longer covered: {:?}", part(lp));
    // and no cover drops it again while it waits: node-sync's covered drops judge as the drop table
    let e = &mut lp.peers[DAVE].engine;
    assert!(e.covered_drops(&write).unwrap().is_empty() && !e.droppable_if_covered(&write, &y, &ak), "a waiting part is dropped as covered again");
    // fetched again, it waits with its epoch
    send_skipping(lp, BOB, DAVE, &skip);
    let pending = lp.peers[DAVE].engine.pending();
    assert!(pending.iter().any(|(c, r)| *c == write && matches!(r, crate::Reason::Epoch(t, e) if *t == y && *e == written)), "the write waits for its epoch: {pending:?}");
    send_skipping(lp, P, DAVE, &BTreeSet::new());
    assert!(lp.peers[DAVE].engine.pending().iter().all(|(c, _)| *c != write), "the write joins with its epoch");
}

/// X holds read on Y; Bob, knowing the removal but holding no keyset of X made since, rotates Y
/// leaving X out, recorded with the removal for cause. Dave, lacking the removal, takes that epoch
/// in only once he holds it (spec/keys.md §5 Held keyset: a keyset is held only with the causes
/// it records; failed: taken in at once, its record read void for want of its cause).
#[test]
fn a_rotation_recording_a_cause_not_held_waits() {
    let mut w = world(true);
    let lp = &mut w.lp;
    lp.role_duties(BOB).unwrap();
    let e = newest_read(lp, BOB, w.y).unwrap();
    let (x, y) = (w.x, w.y);
    let recs = lp.peers[BOB].engine.run(|tx| super::members::records_at(tx, &y, Role::Read, &e)).unwrap();
    assert!(recs.get(&x).is_some_and(|ks| ks.values().any(|c| c.contains(&w.rm))), "Bob records X left out for the removal: {recs:?}");
    send_skipping(lp, BOB, DAVE, &BTreeSet::from([w.rm]));
    let at = |lp: &LocalPeer| lp.peers[DAVE].engine.epochs(&y).unwrap().read.get(&e).cloned().unwrap_or_default();
    assert!(at(lp).waiting && at(lp).established.is_none(), "waits at Dave without the removal");
    removal_alone(lp, DAVE, x, w.rm);
    assert!(at(lp).established.is_some(), "taken in with the removal");
}


/// A reader box of `y`'s newest read epoch at Bob to X, naming X's keyset `k` (bytes `like`'s:
/// counting reads only the keysets a box names), put by Bob as a holder of the epoch.
fn reader_box_at(lp: &mut LocalPeer, x: Tid, y: Tid, like: &ct::SecretBox, k: osis_crypto::Epoch) {
    let e = newest_read(lp, BOB, y).unwrap();
    let mut b = like.clone();
    let ct::SecretBox::Sealed(sb) = &mut b else { panic!("X is sealed to: {b:?}") };
    sb.keyset = Some(osis_keys::aspects::to_schema(&k));
    let mut m = crate::Mutation::new();
    crate::flows::put_secrets(&mut m, y, &osis_keys::SecretsWrite { readers: [(osis_keys::aspects::box_key(x, Role::Read, &e), b)].into(), ..Default::default() }, false).unwrap();
    lp.peers[BOB].engine.commit(m).unwrap();
}

/// Bob's box to X at Y's first read epoch (X's first keyset), and that keyset.
fn first_box(lp: &mut LocalPeer, x: Tid, y: Tid) -> (ct::SecretBox, osis_crypto::Epoch) {
    let b = lp.peers[BOB].engine.get_typed(&y, &ct::SECRETS).unwrap().unwrap().boxes.into_iter().find(|(k, _)| k.holder.0 == x && k.role == Role::Read).unwrap().1;
    let k = osis_keys::box_keysets(&b)[0];
    (b, k)
}

/// spec/keys.md §4 Reader boxes, the left-out clause: X holds read on Y; Bob, knowing the
/// removal, rotates Y leaving X out (recorded), and a rotation leaving X out leaves its key empty
/// again. A reader box to X at its left-out keyset counts for nothing while X is left out at a
/// current keyset (failed with the clause off: each such box made Bob rotate, each rotation left
/// X out again, one reader commit per rotation without bound).
#[test]
fn a_reader_box_at_a_left_out_keyset_forces_no_rotation() {
    let mut w = world(true);
    let (x, y) = (w.x, w.y);
    let lp = &mut w.lp;
    let (old, k0) = first_box(lp, x, y);
    for round in 0..2 {
        lp.role_duties(BOB).unwrap();
        assert_eq!(lp.peers[BOB].engine.ensure_rotated(&y).unwrap().0.commits.len(), 0, "round {round}: nothing due before the box");
        reader_box_at(lp, x, y, &old, k0);
        let due = lp.peers[BOB].engine.ensure_rotated(&y).unwrap().0.commits.len();
        assert_eq!(due, 0, "round {round}: a reader box at X's left-out keyset forced a rotation");
    }
}

/// spec/keys.md §4 Reader boxes, the left-out clause: once X's keyset made knowing the removal
/// reaches Bob, X is left out at no current keyset, and a reader box to X there counts (failed
/// with the clause reading any record of X: it stayed uncounted, X's re-seal by a reader with it).
#[test]
fn a_reader_box_counts_once_its_left_out_holder_rekeys() {
    let mut w = world(true);
    let (x, y) = (w.x, w.y);
    let lp = &mut w.lp;
    let (old, _) = first_box(lp, x, y);
    lp.role_duties(BOB).unwrap();
    send_skipping(lp, P, BOB, &BTreeSet::new());
    let k1 = lp.peers[BOB].engine.core.keysets_of(&x).filter(|k| k.0 == Role::Read).map(|k| k.1).max_by_key(|k| k.n()).unwrap();
    reader_box_at(lp, x, y, &old, k1);
    let counted = lp.peers[BOB].engine.run(|tx| crate::flows::readers_counted(tx, &y)).unwrap();
    assert!(counted.keys().any(|k| k.holder.0 == x), "X's reader box at its new keyset counts");
}

/// spec/keys.md §4 Reader boxes, the left-out clause's bound: once X re-keys, a reader box at its
/// old keyset counts and is stale, so Bob rotates once, boxing X at its new keyset; a box at the
/// old keyset at the new epoch then forces nothing (its key is filled).
#[test]
fn a_stale_reader_box_forces_one_rotation_per_rekey() {
    let mut w = world(true);
    let (x, y) = (w.x, w.y);
    let lp = &mut w.lp;
    let (old, k0) = first_box(lp, x, y);
    lp.role_duties(BOB).unwrap();
    reader_box_at(lp, x, y, &old, k0);
    send_skipping(lp, P, BOB, &BTreeSet::new());
    assert_eq!(lp.peers[BOB].engine.ensure_rotated(&y).unwrap().0.commits.len(), 1, "the stale box counts once X re-keys");
    reader_box_at(lp, x, y, &old, k0);
    assert_eq!(lp.peers[BOB].engine.ensure_rotated(&y).unwrap().0.commits.len(), 0, "X is boxed: the key is filled");
}

/// As above, Dave holding the removal's grant writes before Bob's write: the keyset Bob's epoch
/// waits for comes alone, moving no grant write, and the part joins with its epoch (failed: it
/// waited for an unrelated role input to move).
#[test]
fn a_write_joins_when_its_epoch_is_taken_in_by_a_keyset_alone() {
    let mut w = world(true);
    let lp = &mut w.lp;
    send_skipping(lp, P, BOB, &BTreeSet::new());
    lp.role_duties(BOB).unwrap();
    put_on(lp, BOB, w.y, "k", 1);
    let written = newest_read(lp, BOB, w.y).unwrap();
    removal_alone(lp, DAVE, w.x, w.rm);
    send_skipping(lp, BOB, DAVE, &BTreeSet::from([w.rm]));
    let y = w.y;
    assert!(!reads_key(lp, DAVE, y, "k"), "Dave applies a write under an epoch that waits");
    send_skipping(lp, P, DAVE, &BTreeSet::new());
    assert!(lp.peers[DAVE].engine.epochs(&y).unwrap().read.is_established(&written), "taken in with the keyset");
    assert!(reads_key(lp, DAVE, y, "k"), "the write joins with its epoch: {:?}", lp.peers[DAVE].engine.pending());
}

/// Bob writes on Y with its rotation due (X's keyset he holds is stale): the write rotates Y
/// first and names the new epoch, so it waits at Dave while that epoch does (spec/keys.md §11
/// Encrypting under: a write is encrypted under its write epoch at the write; failed: it named
/// the old epoch, its parts went under the new one once Bob rotated, and Dave applied it).
#[test]
fn a_write_with_a_rotation_due_rotates_first_and_names_the_new_epoch() {
    let mut w = world(true);
    let lp = &mut w.lp;
    send_skipping(lp, P, BOB, &BTreeSet::new());
    let before = newest_read(lp, BOB, w.y).unwrap();
    put_on(lp, BOB, w.y, "k", 1);
    lp.role_duties(BOB).unwrap();
    let written = newest_read(lp, BOB, w.y).unwrap();
    assert!(written.n() > before.n(), "Y rotated before the write");
    send_skipping(lp, BOB, DAVE, &BTreeSet::from([w.rm]));
    let y = w.y;
    assert!(lp.peers[DAVE].engine.epochs(&y).unwrap().read.get(&written).is_some_and(|i| i.waiting), "Bob's epoch waits at Dave");
    assert!(!reads_key(lp, DAVE, y, "k"), "Dave applies a write whose epoch waits at him");
    send_skipping(lp, P, DAVE, &BTreeSet::new());
    assert!(reads_key(lp, DAVE, y, "k"), "the write joins with its epoch");
}

/// The read epoch of `t` at peer `i` whose secret opens the section of `t` in commit `c`'s blob
/// as peer `from` seals it now.
fn sealed_under(lp: &mut LocalPeer, from: usize, i: usize, c: CommitId, t: Tid) -> Option<osis_crypto::Epoch> {
    let pk = lp.sealed(from, &[c]).unwrap().pop()?;
    let e = pk.entries.first()?;
    let eng = &mut lp.peers[i].engine;
    let key = e.wraps.iter().find_map(|(a, w)| osis_blob::unwrap_any(eng.opening_secrets_of(a).iter(), &e.id, w).map(|x| x.1))?;
    let env = osis_commit::Envelope::decode(&osis_blob::open_commit(&e.blob, &key).unwrap().1).unwrap();
    let secrets = eng.opening_secrets_by_epoch(&t);
    env.sections.iter().find_map(|s| secrets.iter().find(|(_, k)| s.opens_under(&c, k)).map(|(ep, _)| *ep))
}

/// Bob writes on Y; Dave rotates Y before Bob logs the write. Bob seals it under the epoch its
/// header names, the one it was written under (spec/wire.md §4 `WriteEpoch`; failed: sealed under
/// Dave's newer epoch, while readers gated it on the older).
#[test]
fn a_write_logged_after_a_rotation_seals_under_the_epoch_it_names() {
    let mut w = world(false);
    let lp = &mut w.lp;
    let before = lp.commit_ids(BOB);
    put_on(lp, BOB, w.y, "k", 1);
    let c = *lp.commit_ids(BOB).difference(&before).next().unwrap();
    let named = lp.peers[BOB].engine.header(&c).unwrap().epoch_of(&w.y).cloned().unwrap();
    assert!(named.chain.is_empty(), "Y's epochs are its own");
    let dave = lp.peers[DAVE].engine.tid();
    lp.peers[DAVE].engine.run(|tx| super::rotate_now(tx, dave, w.y, &BTreeSet::from([Role::Read]))).unwrap();
    send_skipping(lp, DAVE, BOB, &BTreeSet::new());
    assert!(newest_read(lp, BOB, w.y).unwrap().n() > named.epoch.n(), "Bob holds Dave's rotation");
    assert_eq!(sealed_under(lp, BOB, BOB, c, w.y), Some(named.epoch), "Bob seals the write under another epoch than it names");
}

/// Dave rotates Y boxing himself alone, leaving Bob unboxed. Bob's next write rotates Y first
/// (spec/keys.md §13 Before encrypting, left unboxed), names that new epoch, and Dave reads it.
#[test]
fn a_write_left_unboxed_rotates_first() {
    let mut w = world(false);
    let lp = &mut w.lp;
    let (y, dave) = (w.y, lp.peers[DAVE].engine.tid());
    lp.peers[DAVE].engine.rotate_boxing_only(&[y], &[Role::Read], &[dave]).unwrap().unwrap();
    send_skipping(lp, DAVE, BOB, &BTreeSet::new());
    let unboxed = newest_read(lp, DAVE, y).unwrap();
    assert!(lp.peers[BOB].engine.epochs(&y).unwrap().read.secret(&unboxed).is_none(), "Bob is left unboxed");
    let before = lp.commit_ids(BOB);
    put_on(lp, BOB, y, "k", 1);
    let written = newest_read(lp, BOB, y).unwrap();
    assert!(written.n() > unboxed.n(), "Bob rotated Y before the write");
    // the content commits' write epochs (a role commit names the sync epoch it is sealed under)
    let named: Vec<_> = lp.commit_ids(BOB).difference(&before).filter_map(|c| lp.peers[BOB].engine.header(c).filter(|h| !h.kind.is_role()).and_then(|h| h.epoch_of(&y).cloned())).collect();
    assert_eq!(named.iter().map(|e| e.epoch).collect::<Vec<_>>(), vec![written], "the write names the new epoch");
    send_skipping(lp, BOB, DAVE, &BTreeSet::new());
    assert!(reads_key(lp, DAVE, y, "k"), "Dave reads the write");
}

/// Bob knows Q's removal from X and holds X's keyset made with it; Dave, an admin of X and of Y
/// not told of it, rotates X (Q boxed) and grants X read on Y at that keyset, which Bob never
/// takes, so Bob seals X at nothing (spec/keys.md §12 Taken in for keys). Bob rotates Y, leaving
/// X out with nothing recorded, and writes; Dave re-seals X into that epoch at his keyset of X.
/// The epoch still leaves X out with nothing recorded at Bob, so it is blocked there (§11) and
/// Q opens nothing Bob wrote (failed: a holder sealed nothing for want of a tenure taken in
/// counted as none, and Q opened Bob's write through Dave's re-seal).
#[test]
fn an_epoch_leaving_out_a_holder_whose_grant_is_not_taken_in_is_blocked() {
    let mut lp = synced(4);
    let tid = |lp: &LocalPeer, i: usize| lp.peers[i].engine.tid();
    let (q, dave) = (tid(&lp, Q), tid(&lp, DAVE));
    let x = sealable_actor(&mut lp, P);
    lp.peers[P].engine.grant(&x, &dave, &grant(Role::Admin)).unwrap();
    lp.peers[P].engine.grant(&x, &q, &grant(Role::Read)).unwrap();
    lp.sync_all().unwrap();
    let y = target_thing(&mut lp, BOB);
    lp.peers[BOB].engine.grant(&y, &dave, &grant(Role::Admin)).unwrap();
    lp.sync_all().unwrap();
    // Dave rotates X, boxing Q; Q takes it, Bob never does
    let rot = lp.peers[DAVE].engine.rotate_leaving_out(&x, &[Role::Read], &[]).unwrap().unwrap();
    send_skipping(&mut lp, DAVE, Q, &BTreeSet::new());
    let q_keys = held_by(&lp, Q, &[x]);
    // P removes Q; Bob takes all of it, Dave nothing
    let before = lp.commit_ids(P);
    lp.peers[P].engine.lower(&x, &Lowering { holder: q, new: None, retain: None }).unwrap();
    let rm = *lp.commit_ids(P).difference(&before).next().unwrap();
    send_skipping(&mut lp, P, BOB, &BTreeSet::new());
    lp.peers[DAVE].engine.grant(&y, &x, &grant(Role::Read)).unwrap();
    send_skipping(&mut lp, DAVE, BOB, &BTreeSet::from([rot]));
    let cap = lp.peers[BOB].engine.run(|tx| Ok(super::members::seal_role(tx.core, &y, &x, Role::Read))).unwrap();
    assert!(cap < Some(Role::Read), "Bob seals X at nothing: {cap:?}");
    super::tests::rotate_as(&mut lp, BOB, y, &BTreeSet::from([Role::Sync, Role::Read]), &[]).unwrap();
    lp.role_duties(BOB).unwrap();
    put_on(&mut lp, BOB, y, "k", 1);
    let written = newest_read(&lp, BOB, y).unwrap();
    send_skipping(&mut lp, BOB, DAVE, &BTreeSet::from([rm]));
    lp.role_duties(DAVE).unwrap();
    lp.peers[DAVE].engine.upkeep_after_pass(&y).unwrap();
    assert!(!openable(&mut lp, DAVE, &[x, y], q, q_keys).contains(&(y, Role::Read, written)), "Q opens what Bob wrote knowing its removal");
}

/// Q, granted write on Y, writes under Bob's later epoch, which waits at Dave (no removal), while
/// Bob removes Q: the write is invalid at Dave. Taken with its epoch already waiting, it waits,
/// not judged; taken first and dropped as invalid, it is missing once its epoch waits, and a copy
/// fetched again waits (spec/commits.md §4: a delta that waits is judged when the wait ends;
/// failed: judged and dropped while waiting, roles first or last). Once the epoch is taken in it
/// drops as invalid, fetched again or not.
#[test]
fn an_invalid_write_waits_with_its_epoch() {
    let base = || {
        let mut w = world(true);
        let lp = &mut w.lp;
        let y = w.y;
        let q = lp.peers[Q].engine.tid();
        send_skipping(lp, P, BOB, &BTreeSet::new());
        lp.role_duties(BOB).unwrap();
        lp.peers[BOB].engine.grant(&y, &q, &grant(Role::Write)).unwrap();
        // Dave: all of Bob's so far but the removal
        send_skipping(lp, BOB, DAVE, &BTreeSet::from([w.rm]));
        let before = lp.commit_ids(BOB);
        super::tests::rotate_as(lp, BOB, y, &BTreeSet::from([Role::Sync, Role::Read]), &[]).unwrap();
        let rot: BTreeSet<CommitId> = lp.commit_ids(BOB).difference(&before).copied().collect();
        let w4 = newest_read(lp, BOB, y).unwrap();
        lp.sync(BOB, Q).unwrap();
        let before = lp.commit_ids(Q);
        put_on(lp, Q, y, "w", 3);
        let write = *lp.commit_ids(Q).difference(&before).next().unwrap();
        let before = lp.commit_ids(BOB);
        lp.peers[BOB].engine.lower(&y, &Lowering { holder: q, new: None, retain: None }).unwrap();
        let lo: BTreeSet<CommitId> = lp.commit_ids(BOB).difference(&before).copied().collect();
        (w, rot, write, lo, w4)
    };
    // content first, its body fetched again or not; roles first
    for (roles_first, fetched) in [(false, true), (false, false), (true, true)] {
        let (mut w, rot, write, lo, w4) = base();
        let lp = &mut w.lp;
        let y = w.y;
        let ak = osis_base::Ak::new("x:m.0").unwrap();
        let give = |lp: &mut LocalPeer, ids: &BTreeSet<CommitId>| {
            for pk in lp.packages_for(BOB, DAVE).unwrap().into_iter().filter(|p| ids.contains(&p.id)) {
                let _ = lp.peers[DAVE].receive(&pk.bytes, pk.blobs.clone());
            }
        };
        let part = |lp: &LocalPeer| {
            let m = lp.peers[DAVE].engine.core.ix.commits.get(&write).unwrap();
            m.hold(m.aspect(&y, &ak).unwrap()).cloned()
        };
        let pending = |lp: &LocalPeer| lp.peers[DAVE].engine.pending().into_iter().any(|(c, r)| c == write && matches!(r, crate::Reason::Epoch(t, e) if t == y && e == w4));
        let pk = lp.peers[Q].engine.package(&write).unwrap().unwrap();
        if roles_first {
            give(lp, &rot);
            give(lp, &lo);
        } else {
            let _ = lp.peers[DAVE].receive(&pk.bytes, pk.blobs.clone());
            give(lp, &lo);
            assert!(matches!(part(lp), Some(crate::engine::Hold::Dropped(d)) if d.why == crate::engine::DropFor::Invalid), "dropped as invalid, its epoch not known: {:?}", part(lp));
            give(lp, &rot);
            assert!(matches!(part(lp), Some(crate::engine::Hold::Missing(_))), "missing once its epoch waits: {:?}", part(lp));
        }
        assert!(lp.peers[DAVE].engine.epochs(&y).unwrap().read.get(&w4).is_some_and(|i| i.waiting), "the epoch waits at Dave");
        if fetched {
            let _ = lp.peers[DAVE].receive(&pk.bytes, pk.blobs.clone());
            assert!(pending(lp), "roles first {roles_first}: the write waits for its epoch: {:?}", part(lp));
        }
        send_skipping(lp, P, DAVE, &BTreeSet::new());
        assert!(!pending(lp), "roles first {roles_first}: the epoch taken in");
        assert!(matches!(part(lp), Some(crate::engine::Hold::Dropped(d)) if d.why == crate::engine::DropFor::Invalid), "roles first {roles_first}, fetched {fetched}: dropped as invalid with its epoch taken in: {:?}", part(lp));
    }
}
