//! A holder left out, and parts that wait for what they name (spec/keys.md §12 Left out,
//! Encrypting under, Held keyset, Established and current, Key access). X holds peer Q (read)
//! under admin P; Y is Bob's, Dave an admin of it. P removes Q from X; Bob learns the removal but
//! holds no keyset of X made since, so X's only keyset he holds is blocked at him; Dave learns
//! nothing of it and holds X's old keyset, which Q opens.
//!
//! Invariant: a write Bob makes knowing the removal is opened by Q through no box another node
//! writes later, whatever that node was told (`NoLeak` in core/test/tla/rotation/ForkSeed.tla).

#![allow(clippy::unwrap_used)]
use super::tests::{grant, held_by, newest_read, openable, put_on, sealable_actor, send_skipping, synced, target_thing};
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
    lp.peers[DAVE].engine.reseal_after_pass(&w.y).unwrap();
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
                lp.peers[DAVE].engine.reseal_after_pass(&w.y).unwrap();
            }
            Step::Bob => {
                send_skipping(lp, DAVE, BOB, &BTreeSet::new());
                lp.role_duties(BOB).unwrap();
                lp.peers[BOB].engine.reseal_after_pass(&w.y).unwrap();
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
// blocking nothing, with a record read void for want of its cause, with a grant's standing or a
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
/// writes; Dave holds the grant and the write but not that keyset. The grant's standing waits at
/// Dave (spec/keys.md §2 Key access, Standing for keys): his rotation of Y boxes X nowhere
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


/// spec/keys.md §4 Reader boxes, key clause: X holds read on Y; Bob, knowing the removal, rotates
/// Y leaving X out (recorded). A reader box to X at X's old keyset (its blocked one) at that epoch
/// sits at a key `boxes` leaves empty. Each such box makes Bob rotate before his next write, and
/// each rotation leaves X out again: one hostile reader commit per rotation, without bound.
#[ignore = "issues/reader-box-at-a-left-out-key.md"]
#[test]
fn repro_a_reader_box_at_a_left_out_keyset_forces_no_rotation() {
    let mut w = world(true);
    let (x, y) = (w.x, w.y);
    let lp = &mut w.lp;
    // X's box at Y's current read epoch, sealed to X's old keyset
    let old = lp.peers[BOB].engine.get_typed(&y, &ct::SECRETS).unwrap().unwrap().boxes.into_iter().find(|(k, _)| k.holder.0 == x && k.role == Role::Read).unwrap().1;
    for round in 0..2 {
        lp.role_duties(BOB).unwrap();
        let e = newest_read(lp, BOB, y).unwrap();
        assert_eq!(lp.peers[BOB].engine.ensure_rotated(&y).unwrap().0.commits.len(), 0, "round {round}: nothing due before the box");
        let key = osis_keys::aspects::box_key(x, Role::Read, &e);
        let mut m = crate::Mutation::new();
        crate::flows::put_secrets(&mut m, y, &osis_keys::SecretsWrite { readers: [(key, old.clone())].into(), ..Default::default() }, false).unwrap();
        lp.peers[BOB].engine.commit(m).unwrap();
        let due = lp.peers[BOB].engine.ensure_rotated(&y).unwrap().0.commits.len();
        assert_eq!(due, 0, "round {round}: a reader box at X's left-out keyset forced a rotation");
    }
}
