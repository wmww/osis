//! Exclusion under a fork (spec/validity.md §5.4; notes/forks-principle.md, Properties 3-5), one
//! rule per test on one world (`world`, `sided`): admins a (peer 0) and b (peer 1) of actor t
//! (Bob's) remove each other, b's removal stamped later; t reads y; Bob (peer 2) and Carol
//! (peer 3) administer y and y2, so each is valid on both sides; peers 4-6 observe. Exclusion
//! disabled (`Core::keyset_names_held`, `cause_held` ignoring the defeated set) fails
//! `a_box_at_the_other_sides_keyset_makes_its_epoch_stale`; a box put later read as fresh
//! (`members::late_stale` finding nothing) fails the tests of a box put later and of switching
//! sides; junk making or joining forks is `sides::tests::junk_signed_with_no_authority_joins_no_fork`'s.
//! The rule exclusion rests on, an epoch taken in for writes only by its own valid rotation
//! commit or a list (spec/keys.md §9), is tested here on the same world, with and without a fork.

#![allow(clippy::unwrap_used)]
use super::tests::{held_by, synced};
use crate::flows::Lowering;
use crate::local_peer::LocalPeer;
use crate::Mutation;
use osis_base::{Ak, CommitId, Role, Tid, Time, Value};
use osis_schema::core_types as ct;
use std::collections::BTreeSet;

const A: usize = 0;
const B: usize = 1;
const BOB: usize = 2;
const CAROL: usize = 3;
const OBSERVERS: [usize; 3] = [4, 5, 6];
const REG: &str = "t:reg.0";

fn grant(role: Role) -> ct::Grant {
    super::tests::grant(role)
}

/// The world before the fork: (peers, t, y, y2, every peer's tid). Built once.
fn world() -> (LocalPeer, Tid, Tid, Tid, Vec<Tid>) {
    let (lp, (t, y, y2, ps)) = LocalPeer::cached("rotation::tests_forks::world", || {
        let mut lp = synced(7);
        let ps: Vec<Tid> = (0..7).map(|i| lp.peers[i].engine.tid()).collect();
        let made = |lp: &mut LocalPeer, actor: bool| {
            let e = &mut lp.peers[BOB].engine;
            let mut m = Mutation::new();
            let x = if actor { e.new_actor_in(&mut m, ps[BOB]) } else { e.new_thing(&mut m, ps[BOB]) };
            m.set(x, &Ak::new(REG).unwrap(), &Value::Int(0)).unwrap();
            e.commit(m).unwrap().unwrap();
            lp.hold(x);
            x
        };
        let t = made(&mut lp, true);
        let (y, y2) = (made(&mut lp, false), made(&mut lp, false));
        // a and b read t first: their junk, stamped then, rests on grants giving no admin
        for p in [A, B] {
            lp.peers[BOB].engine.grant(&t, &ps[p], &grant(Role::Read)).unwrap();
        }
        lp.sync_all().unwrap();
        // a window before a and b hold t, where their junk is stamped
        lp.advance(10_000);
        let e = &mut lp.peers[BOB].engine;
        for p in [A, B] {
            e.grant(&t, &ps[p], &grant(Role::Admin)).unwrap();
        }
        for x in [y, y2] {
            e.grant(&x, &ps[CAROL], &grant(Role::Admin)).unwrap();
        }
        e.grant(&y, &t, &grant(Role::Read)).unwrap();
        for o in OBSERVERS {
            for x in [t, y, y2] {
                e.grant(&x, &ps[o], &grant(Role::Read)).unwrap();
            }
        }
        lp.sync_all().unwrap();
        lp.advance(1_000);
        (lp, (t, y, y2, ps))
    });
    (lp, t, y, y2, ps)
}

/// Delivers `ids` of peer `from` to `to` as a sync carries them (the parts of the units `to`
/// syncs, certificates among them).
fn send(lp: &mut LocalPeer, from: usize, to: usize, ids: &[CommitId]) {
    for id in ids {
        let synced = lp.synced(to).unwrap();
        let Some(parts) = lp.peers[from].engine.sent_parts(id, &synced).unwrap() else { continue };
        let Some(pk) = lp.peers[from].engine.package_of_parts(id, &parts).unwrap() else { continue };
        lp.deliver(to, &pk).unwrap();
    }
}

/// The party peer `i`'s reading of t removed: a when it reads b admin and not a, b the other
/// way round; none otherwise.
fn removed_at(lp: &LocalPeer, i: usize, t: Tid, ps: &[Tid]) -> Option<usize> {
    let r = lp.peers[i].engine.roster(&t);
    match (r.contains_key(&ps[A]), r.contains_key(&ps[B])) {
        (false, true) => Some(A),
        (true, false) => Some(B),
        _ => None,
    }
}

/// Peer `i` takes the side trusting fork lowering `c` (`Engine::side_with`).
fn side_with(lp: &mut LocalPeer, i: usize, c: CommitId) {
    lp.peers[i].engine.side_with(c);
}

/// A forced commit and the boxes it puts: (commit, thing, field and key, box).
type Forced = (CommitId, Tid, Vec<((u8, ct::BoxKey), ct::SecretBox)>);

/// Peer `i` boxes holder `m` at keyset `to` into read epoch `e` of `x` (its secret held),
/// signed past its writer rules.
fn force_box(lp: &mut LocalPeer, i: usize, x: Tid, m: Tid, e: &osis_crypto::Epoch, to: (osis_crypto::Epoch, osis_crypto::KemPublicKey)) -> Option<Forced> {
    let s = lp.peers[i].engine.epochs(&x).unwrap().read.secret(e).unwrap().secret().clone();
    let mut one = osis_keys::ThingEpochs::default();
    one.role_mut(Role::Read).set_secret(*e, s);
    one.role_mut(Role::Read).set_established(*e, osis_keys::Provenance::Fixed);
    let rcpt = osis_keys::Recipient { holder: m, role: Role::Read, keys: osis_keys::HolderKeys { keysets: [(Role::Read, vec![to])].into(), own: Default::default() }, floor: 0 };
    let w = lp.peers[i].engine.run(|tx| Ok(osis_keys::box_holder(&x, &one, &osis_keys::HistoryBoxes::new(), &rcpt, &[Role::Read].into(), &mut *tx.rng)?)).unwrap();
    let w = w?;
    let mut mu = Mutation::new();
    crate::flows::put_secrets(&mut mu, x, &w, true).unwrap();
    let c = lp.peers[i].engine.commit_hostile(mu).ok()??;
    let boxes = w.boxes.iter().map(|(k, b)| ((0, k.clone()), b.clone())).chain(w.readers.iter().map(|(k, b)| ((2, k.clone()), b.clone()))).collect();
    Some((c, x, boxes))
}

/// The world past the fork, b's removal of a stamped later: Bob holds it first (b's side), and
/// a's removal of b after it where `both`; Carol holds a's first (a's side), then b's. Returns
/// also the fork: (b's removal, a's).
fn sided(both: bool) -> (LocalPeer, Tid, Tid, Tid, Vec<Tid>, (CommitId, CommitId)) {
    let (lp, t, y, y2, ps) = world();
    sided_from(lp, t, y, y2, ps, both)
}

fn sided_from(mut lp: LocalPeer, t: Tid, y: Tid, y2: Tid, ps: Vec<Tid>, both: bool) -> (LocalPeer, Tid, Tid, Tid, Vec<Tid>, (CommitId, CommitId)) {
    lp.peers[B].clock.advance(5_000);
    let mut fork = Vec::new();
    for (p, other) in [(B, A), (A, B)] {
        fork.extend(lp.peers[p].engine.lower(&t, &Lowering { holder: ps[other], new: None, retain: None }).unwrap().commits);
    }
    let (w, r) = (fork[0], fork[1]);
    send(&mut lp, B, BOB, &[w]);
    if both {
        send(&mut lp, A, BOB, &[r]);
    }
    send(&mut lp, A, CAROL, &[r]);
    send(&mut lp, B, CAROL, &[w]);
    assert_eq!(removed_at(&lp, CAROL, t, &ps), Some(B), "Carol on a's side");
    assert_eq!(removed_at(&lp, BOB, t, &ps), Some(A), "Bob on b's side");
    (lp, t, y, y2, ps, (w, r))
}

// spec/validity.md §5.4 Exclusion (Taken in); spec/keys.md §12 Taken in for keys; notes/
// forks-principle.md, Roles and keys: a grant made on one side gives its role on the other
// and no keys. Bob holds b's removal of a first (b's side) and grants t read on y2, boxing t at
// the keyset b's removal rotated t to. Carol holds a's removal first: there b was removed
// before it, so that keyset is held invalid, and it carries b's removal, which her reading
// defeats. She reads t holding read on y2 and seals t nothing for it. Fails where a keyset held
// invalid is taken in whatever it names: Carol seals t at her side's keyset, and her next
// rotation's history hands a what Bob's side wrote under y2.
#[test]
fn a_grant_made_on_one_side_gives_no_keys_on_the_other() {
    let (mut lp, t, _, y2, _, _) = sided(true);
    let g = lp.peers[BOB].engine.grant(&y2, &t, &grant(Role::Read)).unwrap().commits;
    send(&mut lp, BOB, CAROL, &g);
    let k = lp.peers[BOB].engine.core.keysets_of(&t).filter(|k| k.0 == Role::Read).max_by_key(|k| k.1.n()).unwrap().1;
    assert!(lp.peers[CAROL].engine.core.keyset_invalid(&t, Role::Read, &k), "the keyset Bob boxes t at is held invalid at Carol");
    assert!(lp.peers[CAROL].engine.roster(&y2).contains_key(&t), "the role stands at Carol");
    let cap = lp.peers[CAROL].engine.run(|tx| Ok(super::members::seal_role(tx.core, &y2, &t, Role::Read))).unwrap();
    assert_eq!(cap, None, "Carol seals t nothing on the strength of Bob's grant");
}

// spec/keys.md §12 Taken in for keys (each grant its path runs through); notes/forks-principle.md,
// Roles and keys: a grant across sides gives its role and no keys, however many grants removed.
// t reads y from before the fork. Bob (b's side) raises t to admin on y. At a's side that role
// stands with no keys beyond t's read, and a, t's admin there, grants z (a fresh actor of a's)
// read on y through t. Carol (a's side) seals z nothing: its path runs through Bob's raise, which
// she takes in for its role alone. Fails with a grant taken in for keys whatever its path: Carol
// seals z read, and her re-seal hands y's history to a party whose role rests on a grant made on
// the other side.
#[test]
fn a_grant_through_a_grant_across_sides_gives_no_keys() {
    let (mut lp, t, y, _, ps, _) = sided(true);
    lp.peers[BOB].engine.grant(&y, &t, &grant(Role::Admin)).unwrap();
    // every peer holds all of it: each keeps its side (a its own removal of b)
    lp.sync_all().unwrap();
    assert_eq!(removed_at(&lp, CAROL, t, &ps), Some(B), "Carol still on a's side");
    assert_eq!(lp.peers[CAROL].engine.run(|tx| Ok(super::members::seal_role(tx.core, &y, &t, Role::Admin))).unwrap(), Some(Role::Read), "t sealed at its read alone at Carol");
    let z = {
        let e = &mut lp.peers[A].engine;
        let mut m = Mutation::new();
        let z = e.new_actor_in(&mut m, ps[A]);
        e.commit(m).unwrap().unwrap();
        z
    };
    let zg = lp.peers[A].engine.grant(&y, &z, &grant(Role::Read)).unwrap().commits;
    let c = grant_commit(&lp, A, y, &zg);
    let h = lp.peers[A].engine.header(&c).unwrap();
    assert!(matches!(&h.path, osis_commit::Paths::One(p) if p.things.contains(&t)), "a grants through t: {:?}", h.path);
    send(&mut lp, A, CAROL, &zg);
    assert!(lp.peers[CAROL].engine.roster(&y).contains_key(&z), "the role stands at Carol");
    let cap = lp.peers[CAROL].engine.run(|tx| Ok(super::members::seal_role(tx.core, &y, &z, Role::Read))).unwrap();
    assert_eq!(cap, None, "Carol seals z nothing: its path runs through a grant across sides");
}

// spec/keys.md §12 Taken in for keys (each grant its path runs through, as it stood when the
// write applied): no fork. Carol, y's admin, rewrites her own grant (a timed admin, a
// self-removal that lowers), then grants z read on y. Bob seals z read: z's grant rests on
// Carol's self-write, and that on Bob's grant of her before it. Fails with a hop judged by the
// holder's newest write: Carol's self-write rests on itself.
#[test]
fn a_grant_after_its_granter_rewrote_its_own_grant_gives_keys() {
    let (mut lp, _, y, _, ps) = world();
    let timed = ct::Grant { until: Some(Time(4_000_000_000_000)), ..grant(Role::Admin) };
    lp.peers[CAROL].engine.grant(&y, &ps[CAROL], &timed).unwrap();
    let z = {
        let e = &mut lp.peers[CAROL].engine;
        let mut m = Mutation::new();
        let z = e.new_actor_in(&mut m, ps[CAROL]);
        e.commit(m).unwrap().unwrap();
        z
    };
    lp.peers[CAROL].engine.grant(&y, &z, &grant(Role::Read)).unwrap();
    lp.sync_all().unwrap();
    assert!(lp.peers[BOB].engine.roster(&y).contains_key(&z), "the role stands at Bob");
    let cap = lp.peers[BOB].engine.run(|tx| Ok(super::members::seal_role(tx.core, &y, &z, Role::Read))).unwrap();
    assert_eq!(cap, Some(Role::Read), "Bob seals z read");
}

// spec/keys.md §5 Stale (a box at a keyset whose body is held and waits); notes/forks-principle.md,
// What leaks or stays open (Forced rotations): Bob, t's mint admin and valid on both sides,
// holds b's removal first and rotates t, his keyset carrying it. Carol holds a's removal first
// and rotates y; Bob, holding that epoch's secret as y's admin, boxes t at his keyset into it.
// At Carol his keyset is valid and waits, so the box is stale and she writes under that epoch no
// more. Fails with a box at a waiting keyset read as fresh: Carol writes under it, and b, in
// Bob's keyset, reads what she writes on a's side.
#[test]
fn a_box_at_the_other_sides_keyset_makes_its_epoch_stale() {
    let (mut lp, t, y, _, _, _) = sided(true);
    let bobs_t = lp.peers[BOB].engine.rotate_leaving_out(&t, &[Role::Read], &[]).unwrap().unwrap();
    let carols_y = lp.peers[CAROL].engine.rotate_leaving_out(&y, &[Role::Read], &[]).unwrap().unwrap();
    send(&mut lp, BOB, CAROL, &[bobs_t]);
    send(&mut lp, CAROL, BOB, &[carols_y]);
    let e = lp.peers[CAROL].engine.epochs(&y).unwrap().read.newest_held().unwrap().0;
    assert!(lp.peers[CAROL].engine.epochs(&y).unwrap().read.is_established(&e));
    let k = lp.peers[BOB].engine.core.keysets_of(&t).filter(|k| k.0 == Role::Read).max_by_key(|k| k.1.n()).unwrap().1;
    let c = &lp.peers[CAROL].engine.core;
    assert!(c.keyset(&t, Role::Read, &k).is_none() && c.ix.keysets.contains_key(&(t, Role::Read, k)), "Bob's keyset of t is valid and waits at Carol");
    let kem = lp.peers[BOB].engine.keyset_kem(&t, Role::Read, &k).unwrap().unwrap();
    let forced = force_box(&mut lp, BOB, y, t, &e, (k, kem)).unwrap();
    send(&mut lp, BOB, CAROL, &[forced.0]);
    assert!(super::tests::blocked_at(&mut lp, CAROL, y).contains(&Role::Read), "the box at Bob's keyset makes Carol's epoch stale");
}

// spec/keys.md §1 (the rotation commit of an epoch: its record, live or removed), §10 (rotator
// departure); notes/forks-principle.md: a keyset another side's rotation removed still names its
// rotator at a node keying from snapshots. Bob (valid on both sides) makes peer 4 an admin of t;
// 4, holding neither removal, rotates t's read (kP); Bob, holding b's removal first, rotates t
// as kP arrives (it names no side: the rotation duty), his keyset listing kP: at a's
// side that keyset waits, so kP stays current there though its record is removed. a snapshots
// t's `keys.0` and `secrets.0`; observer 5, on a's side, keys from them without 4's rotation and
// finds kP's rotation commit and rotator, taking kP in only once it holds that commit (spec/keys.md
// §9: an epoch is judged by its rotation commit alone); once Bob removes 4, it sees 4's rotator
// departure.
#[test]
fn a_rotator_seen_from_a_snapshot_past_another_sides_removal() {
    let (mut lp, t, _, _, ps, (w, r)) = sided(true);
    let (p, o) = (OBSERVERS[0], OBSERVERS[1]);
    let pg = lp.peers[BOB].engine.grant(&t, &ps[p], &grant(Role::Admin)).unwrap().commits;
    send(&mut lp, BOB, p, &pg);
    lp.advance(1_000);
    let p_rot = lp.peers[p].engine.rotate_leaving_out(&t, &[Role::Read], &[]).unwrap().unwrap();
    let kp = lp.peers[p].engine.epochs(&t).unwrap().read.newest_held().unwrap().0;
    // Bob, holding the fork, rotates t's read at once: kP names no side (the rotation duty)
    let before = lp.commit_ids(BOB);
    send(&mut lp, p, BOB, &[p_rot]);
    let of_t = |c: &&CommitId| lp.peers[BOB].engine.header(c).is_some_and(|h| h.aspects.iter().any(|a| a.tid == t && a.ak.as_str() == "keys.0"));
    let bobs: Vec<CommitId> = lp.commit_ids(BOB).difference(&before).filter(|c| **c != p_rot).filter(of_t).copied().collect();
    let [bobs] = bobs[..] else { panic!("Bob rotates t once: {bobs:?}") };
    send(&mut lp, BOB, A, &pg);
    send(&mut lp, p, A, &[p_rot]);
    send(&mut lp, BOB, A, &[bobs]);
    let k: ct::Keys = lp.peers[A].engine.get_typed(&t, &ct::KEYS).unwrap().unwrap();
    assert!(!k.read.contains_key(&osis_keys::aspects::to_schema(&kp)), "Bob's rotation removed kP's entry at a");
    assert!(lp.peers[A].engine.epochs(&t).unwrap().read.is_current(&kp), "kP current at a, Bob's keyset waiting there");
    let snaps: Vec<CommitId> = ["keys.0", "secrets.0"].iter().map(|ak| lp.peers[A].engine.snapshot(&t, &Ak::new(*ak).unwrap()).unwrap().unwrap()).collect();
    send(&mut lp, A, o, &[r]);
    send(&mut lp, B, o, &[w]);
    send(&mut lp, BOB, o, &pg);
    send(&mut lp, BOB, o, &[bobs]);
    send(&mut lp, A, o, &snaps);
    let e = &lp.peers[o].engine;
    assert!(!e.core.ix.commits.contains_key(&p_rot), "5 lacks 4's rotation");
    assert_eq!(removed_at(&lp, o, t, &ps), Some(B), "5 on a's side");
    let e = &lp.peers[o].engine;
    assert_eq!(e.core.ix.epoch_intro.get(&(t, Role::Read, kp)).map(|i| i.commit).zip(e.core.rotator(&t, Role::Read, &kp)), Some((p_rot, ps[p])), "kP's rotation commit and rotator, from its removed record");
    assert!(!e.epochs(&t).unwrap().read.is_established(&kp), "kP not established at 5 without its rotation commit");
    send(&mut lp, p, o, &[p_rot]);
    assert!(lp.peers[o].engine.epochs(&t).unwrap().read.is_current(&kp), "kP current at 5");
    let before = lp.commit_ids(BOB);
    lp.peers[BOB].engine.lower(&t, &Lowering { holder: ps[p], new: None, retain: None }).unwrap();
    let rm: Vec<CommitId> = lp.commit_ids(BOB).difference(&before).copied().collect();
    send(&mut lp, BOB, o, &rm);
    let deps = lp.peers[o].engine.departures(&t).unwrap();
    assert!(deps.iter().any(|d| d.holder == ps[p] && d.grant.is_none()), "5 sees 4's rotator departure: {deps:?}");
}

/// The read keysets of `x` peer `i` holds a valid body of.
fn read_keysets(lp: &LocalPeer, i: usize, x: Tid) -> BTreeSet<osis_crypto::Epoch> {
    lp.peers[i].engine.core.keysets_noted(&x).filter(|k| k.0 == Role::Read).map(|k| k.1).collect()
}

/// The commit of `ids` granting on `x` (its `roles.0` part).
fn grant_commit(lp: &LocalPeer, i: usize, x: Tid, ids: &[CommitId]) -> CommitId {
    *ids.iter().find(|c| lp.peers[i].engine.header(c).is_some_and(|h| h.aspects.iter().any(|a| a.tid == x && a.ak.as_str() == "roles.0"))).unwrap()
}

// spec/keys.md §12 Seal, §5 Stale (a box put later); notes/forks-principle.md, A box put later:
// Bob, holding the fork on b's side, grants t read on y2. A box at y2's epoch from before the
// fork naming his keyset of t, which carries b's removal, would be stale, so the grant rotates
// y2's read in its own commit and boxes t there; at Carol that epoch names the lowering she
// defeats, and waits. Fails with Seal giving the late box: the grant boxes t into the epoch from
// before the fork, which Carol takes in, and her side's history hands on what Bob writes there.
#[test]
fn a_grant_holding_the_fork_rotates_in_its_commit() {
    let (mut lp, t, _, y2, _, _) = sided(true);
    let before = read_keysets(&lp, BOB, y2);
    let ids = lp.peers[BOB].engine.grant(&y2, &t, &grant(Role::Read)).unwrap().commits;
    let g = grant_commit(&lp, BOB, y2, &ids);
    let new: Vec<osis_crypto::Epoch> = read_keysets(&lp, BOB, y2).difference(&before).copied().collect();
    assert_eq!(new.len(), 1, "the grant makes one read epoch of y2");
    let e = new[0];
    assert_eq!(lp.peers[BOB].engine.core.ix.epoch_intro.get(&(y2, Role::Read, e)).map(|x| x.commit), Some(g), "in its own commit");
    let st = lp.peers[BOB].engine.get_typed(&y2, &ct::SECRETS).unwrap().unwrap();
    assert!(st.boxes.keys().any(|k| k.holder.0 == t && k.role == Role::Read && osis_keys::aspects::from_schema(&k.epoch).ok() == Some(e)), "boxing t there");
    send(&mut lp, BOB, CAROL, &ids);
    let v = lp.peers[CAROL].engine.epochs(&y2).unwrap();
    assert!(!v.read.is_established(&e), "the grant's epoch waits at Carol");
}

// spec/keys.md §5 Stale (a box put later), §13 A fork's rotation; notes/forks-principle.md, A
// box put later: Bob holds b's removal alone, no fork, and grants t read on y2, boxing t at his
// keyset of t (which carries that removal) into y2's epoch from before the fork. Once he holds
// a's removal too, that epoch is blocked at Bob, as at Carol: its box names a fork lowering the
// epoch does not (stale), and a rotation of y2 carries that lowering (the rotation duty, which
// rotates past it at once). The stale rule alone: `a_grant_holding_the_fork_rotates_in_its_commit`.
#[test]
fn a_box_put_before_the_fork_was_held_is_stale_once_it_is() {
    let (mut lp, t, _, y2, _, (_, r)) = sided(false);
    let before = read_keysets(&lp, BOB, y2);
    let ids = lp.peers[BOB].engine.grant(&y2, &t, &grant(Role::Read)).unwrap().commits;
    assert_eq!(read_keysets(&lp, BOB, y2), before, "holding no fork, the grant rotates nothing");
    assert!(!super::tests::blocked_at(&mut lp, BOB, y2).contains(&Role::Read));
    let boxed = lp.peers[BOB].engine.epochs(&y2).unwrap().read.current();
    let blocked = |lp: &mut LocalPeer, i: usize| {
        lp.peers[i].engine.run(|tx| {
            let (me, deps) = (tx.core.tid(), super::departures(tx, &y2)?);
            let mut all = true;
            for ep in &boxed {
                all &= super::blocked_epoch(tx, &me, &y2, Role::Read, ep, &deps, super::Walk::Encrypt)?;
            }
            Ok(all)
        }).unwrap()
    };
    send(&mut lp, A, BOB, &[r]);
    assert!(blocked(&mut lp, BOB), "blocked at Bob once he holds the fork");
    send(&mut lp, BOB, CAROL, &ids);
    assert!(blocked(&mut lp, CAROL), "blocked at Carol");
}

// spec/keys.md §11 Blocked, §12 Taken in for keys; notes/
// forks-principle.md, A box put later, Roles and keys (ForkGrant `FG_waits_churn`, `KeyHolder`):
// Bob, on b's side, grants t read on y2, rotating it; Carol, on a's side, rotates y2 without t;
// both pass their commits and do their duties and re-seals. Each side settles: Bob's epoch,
// naming b's removal, waits at Carol, and Carol, reading t a holder by Bob's grant but sealing
// it nothing (not taken in for keys there), does not count it left out with nothing recorded.
// Fails where such a holder counts: each epoch of Carol's leaves t out, so she rotates on every
// round, and Bob, finding t left out of her epochs, with her.
#[test]
fn sides_settle_with_a_grant_on_one() {
    let (mut lp, t, _, y2, _, _) = sided(true);
    let mut made = lp.peers[BOB].engine.grant(&y2, &t, &grant(Role::Read)).unwrap().commits;
    made.extend(lp.peers[CAROL].engine.rotate_leaving_out(&y2, &[Role::Read], &[]).unwrap());
    let mut counts = Vec::new();
    for _ in 0..4 {
        for (from, to) in [(BOB, CAROL), (CAROL, BOB)] {
            let held: Vec<CommitId> = made.iter().copied().filter(|c| lp.peers[from].engine.core.ix.commits.contains_key(c)).collect();
            send(&mut lp, from, to, &held);
        }
        for n in [BOB, CAROL] {
            made.extend(lp.role_duties(n).unwrap());
            made.extend(lp.peers[n].engine.run_upkeep(&y2).unwrap().commits);
        }
        counts.push((read_keysets(&lp, BOB, y2).len(), read_keysets(&lp, CAROL, y2).len()));
    }
    assert_eq!(counts[2], counts[3], "y2's read rotations settle: {counts:?}");
}

// spec/validity.md §5.2 A side is an answer, §5.4 Exclusion; spec/commits.md §4 Judged
// again: Bob, on b's side, grants t read on y2 (rotating it: its epoch names b's removal)
// and writes y2 under that epoch. Switching to a's side excludes the epoch, so his own write,
// applied, waits; switching back takes it in again. Fails where a choice takes in nothing (the
// write stays pending back on b's side).
#[test]
fn a_write_waits_on_the_side_excluding_its_epoch_and_returns_on_switching_back() {
    let (mut lp, t, _, y2, ps, (w, r)) = sided(true);
    lp.peers[BOB].engine.grant(&y2, &t, &grant(Role::Read)).unwrap();
    let mut m = Mutation::new();
    m.set(y2, &Ak::new(REG).unwrap(), &Value::Int(7)).unwrap();
    let c = lp.peers[BOB].commit(m).unwrap().unwrap();
    let read = |lp: &mut LocalPeer| (lp.peers[BOB].engine.get(&y2, &Ak::new(REG).unwrap()).unwrap(), lp.peers[BOB].engine.pending().iter().any(|p| p.0 == c));
    assert_eq!(read(&mut lp), (Some(Value::Int(7)), false));
    side_with(&mut lp, BOB, r);
    assert_eq!(removed_at(&lp, BOB, t, &ps), Some(B), "Bob on a's side");
    assert_eq!(read(&mut lp), (Some(Value::Int(0)), true), "his write waits there");
    side_with(&mut lp, BOB, w);
    assert_eq!(removed_at(&lp, BOB, t, &ps), Some(A), "Bob back on b's side");
    assert_eq!(read(&mut lp), (Some(Value::Int(7)), false), "his write joins again");
}

// notes/forks-principle.md, The store (a trial switch per side): `Engine::trial_sides` reads the node
// as the other side reads it and leaves nothing of it. Bob, on b's side, holds his write under
// the epoch b's side made; inside a trial of a's side it waits, and after it the write is
// applied, the side recorded as before, and an open and a rebuild equal the node (the index
// check). Fails where the trial is a choice not undone, or undoes the store but not the indexes.
#[test]
fn a_trial_switch_reads_the_other_side_and_leaves_nothing() {
    let (mut lp, t, _, y2, ps, (w, _)) = sided(true);
    lp.peers[BOB].engine.grant(&y2, &t, &grant(Role::Read)).unwrap();
    let mut m = Mutation::new();
    m.set(y2, &Ak::new(REG).unwrap(), &Value::Int(7)).unwrap();
    let c = lp.peers[BOB].commit(m).unwrap().unwrap();
    let e = &mut lp.peers[BOB].engine;
    let (op, holder) = e.fork_of(w).unwrap();
    let before = (e.side_of(w), e.roster(&t));
    let a = ps[A];
    let inside = e.trial_sides(&[(osis_perm::WriteId(w, op), holder, false)], |tx| Ok((tx.core.ix.pending.contains_key(&c), tx.core.roster_of(&t).contains_key(&a)))).unwrap().unwrap();
    assert_eq!(inside, (true, true), "on a's side: the write waits and a stands");
    assert_eq!((e.side_of(w), e.roster(&t)), before, "the side and roster as before");
    assert!(!e.core.ix.pending.contains_key(&c));
    assert_eq!(e.get(&y2, &Ak::new(REG).unwrap()).unwrap(), Some(Value::Int(7)));
    e.check_index();
}

// spec/keys.md §9 Established; notes/forks-principle.md, Roles and keys, Through the role: a
// grant across sides gives its role and no keys, so nothing done through that role gives keys
// either. Bob (b's side) raises t to admin on y. At a's side t holds y's keys at read alone; a,
// t's member there, rotates y's write role through the raise (a hand-made rotation: a's own node
// counts the role at read alone), holding the new epoch's secret as its rotator. Carol takes no
// such epoch in. Fails with the path not read for Established: Carol takes it in and writes
// under it, write keys by a grant made on the other side.
#[test]
fn a_rotation_through_a_grant_across_sides_gives_no_keys() {
    let (mut lp, t, y, _, ps, _) = sided(true);
    lp.peers[BOB].engine.grant(&y, &t, &grant(Role::Admin)).unwrap();
    lp.sync_all().unwrap();
    assert_eq!(removed_at(&lp, CAROL, t, &ps), Some(B), "Carol on a's side");
    let c = lp.peers[A].engine.rotate_leaving_out(&y, &[Role::Write], &[]).unwrap().unwrap();
    send(&mut lp, A, CAROL, &[c]);
    let made: Vec<_> = held_by(&lp, A, &[y]).into_iter().filter(|k| k.1 == Role::Write).collect();
    assert!(!made.is_empty(), "a holds the write epoch it made");
    let v = lp.peers[CAROL].engine.epochs(&y).unwrap();
    assert!(made.iter().all(|k| !v.write.is_established(&k.2)), "Carol takes in no write epoch a made through Bob's raise");
    // a held no write secret of y: Carol adds none to the epoch's history
    let adds = lp.peers[CAROL].engine.run_upkeep(&y).unwrap().commits;
    send(&mut lp, CAROL, A, &adds);
    let now: Vec<_> = held_by(&lp, A, &[y]).into_iter().filter(|k| k.1 == Role::Write).collect();
    assert_eq!(now, made, "a gains no earlier write epoch of y");
}

// spec/keys.md §2 Who rotates, §9 Established: a rotation states a path over the grants as taken
// in for keys. Bob (b's side) raises t to admin on y; Carol (a's side) grants a write on y. a
// reaches y at admin through t (taken in at read alone at a's side) and at write by its own
// grant, and rotates y's write role by its own grant: its epoch is established at its own node.
// Fails with the path stated for a's full role: it runs through Bob's raise, and the epoch waits
// at a itself.
#[test]
fn a_rotation_states_a_path_taken_in_for_keys() {
    let (mut lp, t, y, _, ps, _) = sided(true);
    lp.peers[BOB].engine.grant(&y, &t, &grant(Role::Admin)).unwrap();
    lp.peers[CAROL].engine.grant(&y, &ps[A], &grant(Role::Write)).unwrap();
    lp.sync_all().unwrap();
    assert_eq!(removed_at(&lp, A, t, &ps), Some(B), "a on its own side");
    let before = held_by(&lp, A, &[y]);
    let c = lp.peers[A].engine.rotate_leaving_out(&y, &[Role::Write], &[]).unwrap().unwrap();
    let h = lp.peers[A].engine.header(&c).unwrap();
    assert!(matches!(&h.path, osis_commit::Paths::One(p) if !p.things.contains(&t)), "a rotates by its own grant: {:?}", h.path);
    let made: Vec<_> = held_by(&lp, A, &[y]).difference(&before).filter(|k| k.1 == Role::Write).copied().collect();
    let v = lp.peers[A].engine.epochs(&y).unwrap();
    assert!(!made.is_empty() && made.iter().all(|k| v.write.is_established(&k.2)), "its epoch is established at a");
}

// spec/keys.md §2 Who rotates; notes/forks-principle.md, Roles and keys, Through the role: a
// counts a grant for rotating at most at what it is taken in for keys at. Bob (b's side) raises
// t to admin on y; at a's side t holds y's keys at read alone, so a's node may rotate nothing of
// y, and its upkeep of y rotates nothing. Fails with the role counted whole: a may rotate all
// four roles, and each rotation it makes waits.
#[test]
fn a_grant_across_sides_counts_for_rotating_at_its_keys() {
    let (mut lp, t, y, _, _, _) = sided(true);
    lp.peers[BOB].engine.grant(&y, &t, &grant(Role::Admin)).unwrap();
    lp.sync_all().unwrap();
    let me = lp.peers[A].engine.core.tid();
    assert!(super::departures::may_rotate(&lp.peers[A].engine.core, &me, &y).is_empty(), "a may rotate nothing of y");
    let keysets = |lp: &LocalPeer| lp.peers[A].engine.core.keysets_noted(&y).count();
    let before = keysets(&lp);
    lp.peers[A].engine.run_upkeep(&y).unwrap();
    assert_eq!(keysets(&lp), before, "a's upkeep rotates nothing of y");
}

// spec/keys.md §2 Who rotates, §9 Established: a rotation rests on its path at the role rotating
// needs. t writes y from before the fork; Bob (b's side) raises it to admin. At a's side t is
// sealed at write, so a may rotate y's write role through t, and its epoch is established at a
// and Carol. Fails with the path read at each grant's full role: a's own epoch waits, and every
// upkeep of y at a rotates again.
#[test]
fn a_grant_raised_across_sides_rotates_at_its_keys() {
    let (mut lp, t, y, y2, ps) = world();
    lp.peers[BOB].engine.grant(&y, &t, &grant(Role::Write)).unwrap();
    lp.sync_all().unwrap();
    lp.advance(1_000);
    let (mut lp, t, y, _, ps, _) = sided_from(lp, t, y, y2, ps, true);
    lp.peers[BOB].engine.grant(&y, &t, &grant(Role::Admin)).unwrap();
    lp.sync_all().unwrap();
    assert_eq!(removed_at(&lp, A, t, &ps), Some(B), "a on its own side");
    let before = held_by(&lp, A, &[y]);
    let c = lp.peers[A].engine.rotate_leaving_out(&y, &[Role::Write], &[]).unwrap().unwrap();
    let h = lp.peers[A].engine.header(&c).unwrap();
    assert!(matches!(&h.path, osis_commit::Paths::One(p) if p.things.contains(&t)), "a rotates through t: {:?}", h.path);
    send(&mut lp, A, CAROL, &[c]);
    let made: Vec<_> = held_by(&lp, A, &[y]).difference(&before).filter(|k| k.1 == Role::Write).copied().collect();
    assert!(!made.is_empty());
    for i in [A, CAROL] {
        let v = lp.peers[i].engine.epochs(&y).unwrap();
        assert!(made.iter().all(|k| v.write.is_established(&k.2)), "its epoch is established at {i}");
    }
    let keysets = |lp: &LocalPeer| lp.peers[A].engine.core.keysets_noted(&y).count();
    lp.peers[A].engine.run_upkeep(&y).unwrap();
    let settled = keysets(&lp);
    lp.peers[A].engine.run_upkeep(&y).unwrap();
    assert_eq!(keysets(&lp), settled, "a's upkeep of y settles");
}

// spec/keys.md §9 Established (an epoch judged by its rotation commit alone); notes/
// forks-principle.md, Roles and keys, Through the role: Bob (b's side) raises t to admin on y; a,
// t's member at a's side, rotates y's write role through the raise (its epoch waits at a and
// Carol), then, hostile, snapshots y's `keys.0` and `secrets.0` keying it. Observer 4, on a's
// side, keys y from the snapshots without the rotation commit and takes no such epoch in. Fails
// with an epoch established from a snapshot, its writer trusted, where its rotation commit is not
// held.
#[test]
fn a_snapshot_through_a_grant_across_sides_keys_nothing() {
    let (mut lp, t, y, _, ps, (w, r)) = sided(true);
    let o = OBSERVERS[0];
    let raise = lp.peers[BOB].engine.grant(&y, &t, &grant(Role::Admin)).unwrap().commits;
    for p in [A, CAROL] {
        send(&mut lp, BOB, p, &raise);
    }
    let c = lp.peers[A].engine.rotate_leaving_out(&y, &[Role::Write], &[]).unwrap().unwrap();
    let made: Vec<_> = held_by(&lp, A, &[y]).into_iter().filter(|k| k.1 == Role::Write).map(|k| k.2).collect();
    assert!(!made.is_empty(), "a holds the write epoch it made");
    lp.peers[A].engine.core.faults.vouch_all = true;
    let snaps: Vec<CommitId> = ["keys.0", "secrets.0"].iter().map(|ak| lp.peers[A].engine.snapshot(&y, &Ak::new(*ak).unwrap()).unwrap().unwrap()).collect();
    send(&mut lp, A, o, &[r]);
    send(&mut lp, B, o, &[w]);
    send(&mut lp, BOB, o, &raise);
    send(&mut lp, A, o, &snaps);
    assert_eq!(removed_at(&lp, o, t, &ps), Some(B), "4 on a's side");
    assert!(!lp.peers[o].engine.core.ix.commits.contains_key(&c), "4 lacks a's rotation");
    assert!(lp.peers[o].engine.core.ix.epoch_intro.get(&(y, Role::Write, made[0])).is_some(), "4 holds the epoch's record, from the snapshot");
    let v = lp.peers[o].engine.epochs(&y).unwrap();
    assert!(made.iter().all(|e| !v.write.is_established(e)), "4 takes in no write epoch a made through Bob's raise");
}

// spec/keys.md §1 (rotation commit of: the earliest held commit whose own body writes its record)
// and §9 Established: as a_snapshot_through_a_grant_across_sides_keys_nothing, but a's
// `keys.0` snapshot names a write of Bob's on y, which 4 holds and whose path rests, as the
// commit writing its epoch's record. 4 takes no such epoch in. Fails with the rotation commit read
// off the earliest record's dot: 4 judges Bob's write and takes a's epoch in.
#[test]
fn a_snapshot_dot_names_no_rotation_commit() {
    let (mut lp, t, y, _, ps, (w, r)) = sided(true);
    let o = OBSERVERS[0];
    let raise = lp.peers[BOB].engine.grant(&y, &t, &grant(Role::Admin)).unwrap().commits;
    send(&mut lp, BOB, A, &raise);
    // at a time that gives c an ID sorting well inside the table (below)
    lp.peers[A].clock.advance(10_000);
    let c = lp.peers[A].engine.rotate_leaving_out(&y, &[Role::Write], &[]).unwrap().unwrap();
    let made: Vec<_> = held_by(&lp, A, &[y]).into_iter().filter(|k| k.1 == Role::Write).map(|k| k.2).collect();
    assert!(!made.is_empty(), "a holds the write epoch it made");
    // an honest commit on y with no `keys.0` part (so not yet in the snapshot's tables) whose
    // path rests: Bob's write
    lp.peers[A].engine.core.faults.vouch_all = true;
    let ss = lp.peers[A].engine.snapshot(&y, &Ak::new("secrets.0").unwrap()).unwrap().unwrap();
    // the snapshot's source table is sorted by commit ID, so the swap keeps its bytes canonical
    // only where g sorts as c does among the table's other commits: Bob writes again until one
    // does (LocalPeer is seeded: the same write every run). Only that refusal is retried
    let (g, ks) = (7..40)
        .find_map(|v| {
            let mut m = Mutation::new();
            m.set(y, &Ak::new(REG).unwrap(), &Value::Int(v)).unwrap();
            let g = lp.peers[BOB].engine.commit(m).unwrap().unwrap();
            send(&mut lp, BOB, A, &[g]);
            lp.peers[A].engine.core.faults.snap_swap = vec![(c.0.to_vec(), g.0.to_vec())];
            let ks = lp.peers[A].engine.snapshot(&y, &Ak::new("keys.0").unwrap());
            lp.peers[A].engine.core.faults.snap_swap.clear();
            match ks {
                Err(crate::Error::Data(osis_commit::Error::Delta(osis_crdt::Error::Malformed("not canonical")))) => None,
                ks => Some((g, ks.unwrap().unwrap())),
            }
        })
        .expect("a write of Bob's sorts as c does");
    send(&mut lp, A, o, &[r]);
    send(&mut lp, B, o, &[w]);
    send(&mut lp, BOB, o, &raise);
    send(&mut lp, BOB, o, &[g]);
    send(&mut lp, A, o, &[ks, ss]);
    assert_eq!(removed_at(&lp, o, t, &ps), Some(B), "4 on a's side");
    let e = &lp.peers[o].engine;
    assert!(!e.core.ix.commits.contains_key(&c), "4 lacks a's rotation");
    assert_eq!(e.core.ix.epoch_intro.get(&(y, Role::Write, made[0])).map(|i| (i.commit, i.own)), Some((g, false)), "the snapshot's record names Bob's write, which did not write it");
    let v = e.epochs(&y).unwrap();
    assert!(made.iter().all(|e| !v.write.is_established(e)), "4 takes in no write epoch a made through Bob's raise");
}

// spec/keys.md §9 Established (an epoch judged by its rotation commit alone; model `ForkIntake`
// `FI_built`): a snapshot judged apart from its writer holds nothing up. Bob raises t to admin on
// y; Carol rotates y's write role (e0), then again (e1, listing e0). a, t's member at Carol's
// side, takes e0 in and snapshots y's `keys.0` and `secrets.0` keying it. Observer 4 holds those
// and Carol's second rotation, not her first: e0 is not established (its rotation commit not
// held) and e1 is. Fails with e0 judged by the snapshot's path where its rotation commit is not
// held: e0 waits at 4, and e1, listing it, with it, for good once e0 is superseded everywhere and
// its rotation commit goes.
#[test]
fn an_epoch_keyed_by_a_snapshot_alone_holds_up_nothing() {
    let (mut lp, t, y, _, ps, (w, r)) = sided(true);
    let o = OBSERVERS[0];
    let raise = lp.peers[BOB].engine.grant(&y, &t, &grant(Role::Admin)).unwrap().commits;
    for p in [A, CAROL] {
        send(&mut lp, BOB, p, &raise);
    }
    let write_epochs = |lp: &LocalPeer, i: usize| held_by(lp, i, &[y]).into_iter().filter(|k| k.1 == Role::Write).map(|k| k.2).collect::<BTreeSet<_>>();
    let before = write_epochs(&lp, CAROL);
    let c0 = lp.peers[CAROL].engine.rotate_leaving_out(&y, &[Role::Write], &[]).unwrap().unwrap();
    let e0: Vec<_> = write_epochs(&lp, CAROL).difference(&before).copied().collect();
    assert_eq!(e0.len(), 1, "Carol made e0");
    send(&mut lp, CAROL, A, &[c0]);
    assert!(lp.peers[A].engine.epochs(&y).unwrap().write.is_established(&e0[0]), "a takes e0 in");
    let snaps: Vec<CommitId> = ["keys.0", "secrets.0"].iter().map(|ak| lp.peers[A].engine.snapshot(&y, &Ak::new(*ak).unwrap()).unwrap().unwrap()).collect();
    let before = write_epochs(&lp, CAROL);
    let c1 = lp.peers[CAROL].engine.rotate_leaving_out(&y, &[Role::Write], &[]).unwrap().unwrap();
    let e1: Vec<_> = write_epochs(&lp, CAROL).difference(&before).copied().collect();
    assert_eq!(e1.len(), 1, "Carol made e1");
    assert!(lp.peers[CAROL].engine.epochs(&y).unwrap().write.is_established(&e1[0]), "e1 is established at Carol");
    send(&mut lp, A, o, &[r]);
    send(&mut lp, B, o, &[w]);
    send(&mut lp, BOB, o, &raise);
    send(&mut lp, A, o, &snaps);
    send(&mut lp, CAROL, o, &[c1]);
    assert_eq!(removed_at(&lp, o, t, &ps), Some(B), "4 on a's side");
    let e = &lp.peers[o].engine;
    assert!(!e.core.ix.commits.contains_key(&c0), "4 lacks e0's rotation commit");
    let v = e.epochs(&y).unwrap();
    assert!(!v.write.is_established(&e0[0]), "e0 is not established at 4");
    assert!(v.write.is_established(&e1[0]), "e1 is established at 4");
}

// spec/keys.md §1, §9 Established: as a_snapshot_through_a_grant_across_sides_keys_nothing, but
// a re-writes its epoch's keyset and history box in a second rotation commit through the same
// raise. Observer 4 holds a `keys.0` snapshot carrying the first's record and the second, not the
// first: the second is the earliest held commit whose own body writes the record, so the epoch's
// rotation commit there, and 4 takes no such epoch in. Fails with an epoch whose rotation commit
// is not held established by a re-write unjudged.
#[test]
fn a_rewritten_epoch_through_a_grant_across_sides_keys_nothing() {
    let (mut lp, t, y, _, _, (w, r)) = sided(true);
    let o = OBSERVERS[0];
    let raise = lp.peers[BOB].engine.grant(&y, &t, &grant(Role::Admin)).unwrap().commits;
    send(&mut lp, BOB, A, &raise);
    let c = lp.peers[A].engine.rotate_leaving_out(&y, &[Role::Write], &[]).unwrap().unwrap();
    let made: Vec<_> = held_by(&lp, A, &[y]).into_iter().filter(|k| k.1 == Role::Write).map(|k| k.2).collect();
    let ks = lp.peers[A].engine.snapshot(&y, &Ak::new("keys.0").unwrap()).unwrap().unwrap();
    let h = lp.peers[A].engine.header(&c).unwrap();
    let ai = |ak: &str| h.aspects.iter().position(|a| a.tid == y && a.ak.as_str() == ak).unwrap();
    let (kai, sai) = (ai("keys.0"), ai("secrets.0"));
    let (kw, sw) = lp.peers[A].engine.run(|tx| {
        let mut d = |x| match crate::apply::held_part(tx, &c, x).unwrap() {
            Some(osis_commit::Decoded::Delta(d)) => d.fragment,
            _ => unreachable!("a holds its rotation's parts"),
        };
        Ok((crate::apply::keys::keys_write(&d(kai)), crate::apply::keys::secrets_write(&d(sai))))
    }).unwrap();
    lp.advance(10);
    let mut mu = Mutation::new();
    crate::flows::put_keysets(&mut mu, y, &kw).unwrap();
    crate::flows::put_secrets(&mut mu, y, &sw, false).unwrap();
    let again = lp.peers[A].engine.commit_hostile(mu).unwrap().unwrap();
    send(&mut lp, A, o, &[r]);
    send(&mut lp, B, o, &[w]);
    send(&mut lp, BOB, o, &raise);
    send(&mut lp, A, o, &[ks, again]);
    let e = &lp.peers[o].engine;
    assert!(!e.core.ix.commits.contains_key(&c) && e.core.ix.commits.contains_key(&again), "4 holds the re-write alone");
    assert_eq!(e.core.ix.epoch_intro.get(&(y, Role::Write, made[0])).map(|i| i.commit), Some(again), "the epoch's rotation commit is the re-write");
    let v = e.epochs(&y).unwrap();
    assert!(v.write.get(&made[0]).is_some_and(|i| i.rotations.contains_key(&again)), "the re-write counts as a rotation commit of it");
    assert!(made.iter().all(|e| !v.write.is_established(e)), "4 takes in no write epoch a made through Bob's raise");
}

/// Whether peer `i` holds commit `c`'s part on `x` waiting for its write epoch, unread.
fn waits_for_epoch(lp: &mut LocalPeer, i: usize, c: &CommitId, x: Tid, v: i64) -> bool {
    let read = lp.peers[i].engine.get(&x, &Ak::new(REG).unwrap()).unwrap() == Some(Value::Int(v));
    !read && lp.peers[i].engine.pending().iter().any(|(id, why)| id == c && matches!(why, crate::apply::Reason::Epoch(..)))
}

/// Peer `i` writes `v` to `x`'s register; the commit and the epoch it names.
fn write(lp: &mut LocalPeer, i: usize, x: Tid, v: i64) -> (CommitId, osis_crypto::Epoch) {
    let mut m = Mutation::new();
    m.set(x, &Ak::new(REG).unwrap(), &Value::Int(v)).unwrap();
    let c = lp.peers[i].commit(m).unwrap().unwrap();
    let e = lp.peers[i].engine.header(&c).unwrap().epoch_of(&x).unwrap().epoch;
    (c, e)
}

// spec/keys.md §4 Validity of key writes (a box needs the role its key names), §9 Established;
// spec/commits.md §4 Apply: a writer's own epoch. Observer 5, granted write on y, makes up a read
// epoch no rotation made, boxes it to observer 4 alone and writes under it. 4 opens the box but
// holds no rotation commit of the epoch: the write waits there as at every reader. Fails with an
// epoch no rotation made taken in: 4 reads what the readers 5 did not pick never open. A rotation
// 5 makes outright picks its readers alike, a write sent to some (notes/keys.md, Lockouts).
#[test]
fn a_writers_own_epoch_establishes_nothing() {
    own_epoch_write();
}

/// The world with t admin of y2, and a admin of y2 directly where `a_direct`, past the fork
/// (`sided(false)`); then b rotates y2's read through t, and Bob, on b's side, takes it in. Returns
/// the peers, y2, the fork, b's rotation and its epoch.
fn b_rotates_y2(a_direct: bool) -> (LocalPeer, Tid, (CommitId, CommitId), CommitId, osis_crypto::Epoch) {
    let (mut lp, t, y, y2, ps) = world();
    lp.peers[BOB].engine.grant(&y2, &t, &grant(Role::Admin)).unwrap();
    if a_direct {
        lp.peers[BOB].engine.grant(&y2, &ps[A], &grant(Role::Admin)).unwrap();
    }
    lp.sync_all().unwrap();
    lp.advance(1_000);
    // Bob holds b's removal alone: holding the fork, his duty would rotate y2 first
    let (mut lp, _, _, y2, _, fork) = sided_from(lp, t, y, y2, ps, false);
    let rot = lp.peers[B].engine.rotate_leaving_out(&y2, &[Role::Read], &[]).unwrap().unwrap();
    let e = lp.peers[B].engine.epochs(&y2).unwrap().read.newest_held().unwrap().0;
    send(&mut lp, B, BOB, &[rot]);
    assert!(lp.peers[BOB].engine.epochs(&y2).unwrap().read.is_current(&e), "Bob takes b's epoch in");
    (lp, y2, fork, rot, e)
}

// spec/keys.md §9 Taken in for writes (unbacked); spec/validity.md §5.4 Exclusion;
// notes/forks-principle.md (Names of an epoch): the other side's epoch. t administers y2; b
// rotates y2's read through t after the fork, and Bob, on b's side, writes y2 under b's epoch. At
// Carol, on a's side, b's rotation is invalid (b removed there): its epoch is never current, and
// it names b's removal of a, which Carol's side defeats: where a holds y2 through t alone, in its
// keyset (fails with the keyset's names not read); where a administers y2 directly too, its
// keyset names nothing, but its box to t seals at t's keyset on b's side, which carries the
// removal (fails with the boxes' keysets not read: Carol reads b's side's write). Bob's write
// waits at Carol either way.
#[test]
fn the_other_sides_epoch_takes_in_no_write() {
    for a_direct in [true, false] {
        let (mut lp, y2, _, rot, e) = b_rotates_y2(a_direct);
        let (c, named) = write(&mut lp, BOB, y2, 7);
        assert_eq!(named, e, "Bob writes under b's epoch");
        send(&mut lp, B, CAROL, &[rot]);
        send(&mut lp, BOB, CAROL, &[c]);
        let names = lp.peers[CAROL].engine.core.ix.keysets_invalid_names.get(&(y2, Role::Read, e)).is_some_and(|n| !n.is_empty());
        assert_eq!(names, !a_direct, "b's keyset names b's removal of a only where a holds y2 through t alone");
        assert!(!lp.peers[CAROL].engine.epochs(&y2).unwrap().read.is_current(&e), "b's epoch is not current at Carol");
        assert!(waits_for_epoch(&mut lp, CAROL, &c, y2, 7), "a_direct {a_direct}: Bob's write waits at Carol");
    }
}

// spec/keys.md §9 Taken in for writes (one door: a history entry takes nothing in), §4 Validity of
// key writes (a reader's history add is valid): as `the_other_sides_epoch_takes_in_no_write`
// where a administers y2 directly, Carol rotates y2's read twice on a's side (n past b's epoch),
// and observer 4, a reader valid on
// both sides, adds to her newest epoch's history box an entry carrying b's epoch's secret. Carol
// holds b's rotation commit, invalid there, or not yet. Fails with a history entry taking an epoch
// in (model `ForkIntake` `FI_rc_hadd*` pass where the rule before failed): Bob's write, b's side's,
// is taken in at Carol.
#[test]
fn a_reader_naming_the_other_sides_epoch_in_a_history_box_takes_nothing_in() {
    for held in [true, false] {
    let (mut lp, y2, _, rot, e) = b_rotates_y2(true);
    let (c, _) = write(&mut lp, BOB, y2, 7);
    if held {
        send(&mut lp, B, CAROL, &[rot]);
    }
    send(&mut lp, BOB, CAROL, &[c]);
    for _ in 0..2 {
        lp.peers[CAROL].engine.rotate_leaving_out(&y2, &[Role::Read], &[]).unwrap().unwrap();
    }
    let (f, sf) = lp.peers[CAROL].engine.epochs(&y2).unwrap().read.newest_held().map(|(f, s)| (f, s.clone())).unwrap();
    assert!(f.n() > e.n(), "Carol's epoch past b's");
    let se = lp.peers[B].engine.epochs(&y2).unwrap().read.secret(&e).unwrap().secret().clone();
    let o = OBSERVERS[0];
    lp.sync(CAROL, o).unwrap();
    let names = lp.peers[o].engine.run(|tx| Ok(tx.core.epochs(&y2).unwrap().read.history_names(Role::Read, &f, &tx.core.names_held(&y2)).unwrap())).unwrap();
    let entry = osis_crypto::HistoryEntry { earlier: vec![(e, se)], names: names.to_value(), floor: 0, roles: Vec::new() };
    let ct = osis_crypto::seal_history(&sf, &y2, Role::Read, &f, &entry).unwrap();
    let mut m = Mutation::new();
    let history = [(osis_keys::aspects::history_key(Role::Read, &f), ct)].into_iter().collect();
    crate::flows::put_secrets(&mut m, y2, &osis_keys::SecretsWrite { history, ..Default::default() }, true).unwrap();
    let add = lp.peers[o].engine.commit_hostile(m).unwrap().unwrap();
    send(&mut lp, o, CAROL, &[add]);
    assert_eq!(lp.peers[CAROL].engine.body_valid(&add, &y2, &Ak::new("secrets.0").unwrap()), Some(true), "4's history add is valid at Carol");
    assert!(lp.peers[CAROL].engine.epochs(&y2).unwrap().read.get(&f).is_some_and(|i| i.taken && i.supersedes.contains(&e)), "Carol's epoch, taken in, carries b's");
    assert!(waits_for_epoch(&mut lp, CAROL, &c, y2, 7), "Bob's write waits at Carol (b's rotation commit held: {held})");
    }
}

// spec/keys.md §1 (The rotation commit of: a snapshot's record names only what to fetch), §9 Established;
// spec/validity.md §5.4 Exclusion: the other side's epoch, its keyset carried by a valid
// snapshot. b rotates y2 through t, its keyset carrying b's removal of a; Bob, on b's side,
// snapshots y2's `keys.0` and writes under b's epoch. At Carol, on a's side, Bob's snapshot makes
// b's keyset held valid, so it is no longer held only invalid, yet she holds no valid rotation
// commit of the epoch: Bob's write waits. Fails with an epoch lacking a valid rotation commit
// taken in: Carol reads b's side's write.
#[test]
fn the_other_sides_epoch_in_a_valid_snapshot_waits() {
    let (mut lp, y2, _, rot, e) = b_rotates_y2(false);
    let ks = lp.peers[BOB].engine.snapshot(&y2, &Ak::new("keys.0").unwrap()).unwrap().unwrap();
    let (c, named) = write(&mut lp, BOB, y2, 7);
    assert_eq!(named, e, "Bob writes under b's epoch");
    send(&mut lp, B, CAROL, &[rot]);
    send(&mut lp, BOB, CAROL, &[ks, c]);
    assert!(lp.peers[CAROL].engine.core.ix.keysets.contains_key(&(y2, Role::Read, e)), "b's keyset held valid at Carol, by Bob's snapshot");
    assert!(waits_for_epoch(&mut lp, CAROL, &c, y2, 7), "Bob's write waits at Carol");
}

// spec/keys.md §9 Taken in for writes (one door): no fork. Bob writes y under Carol's epoch e0;
// Carol rotates again (e1, listing e0). Observers 4 and 6 hold e1's rotation commit and Bob's
// write, not e0's: 4 takes the rotation first, 6 the write. e1 lists e0, which takes nothing in:
// the write waits at both until e0's rotation commit arrives. Fails with a list taking an epoch
// in.
#[test]
fn a_write_waits_for_its_epochs_rotation_commit() {
    let (mut lp, _, y, _, _) = world();
    let (first, then) = (OBSERVERS[0], OBSERVERS[2]);
    let c0 = lp.peers[CAROL].engine.rotate_leaving_out(&y, &[Role::Read], &[]).unwrap().unwrap();
    let e0 = lp.peers[CAROL].engine.epochs(&y).unwrap().read.newest_held().unwrap().0;
    send(&mut lp, CAROL, BOB, &[c0]);
    let (c, named) = write(&mut lp, BOB, y, 7);
    assert_eq!(named, e0, "Bob writes under e0");
    send(&mut lp, BOB, CAROL, &[c]);
    let c1 = lp.peers[CAROL].engine.rotate_leaving_out(&y, &[Role::Read], &[]).unwrap().unwrap();
    send(&mut lp, CAROL, first, &[c1]);
    send(&mut lp, BOB, first, &[c]);
    send(&mut lp, BOB, then, &[c]);
    send(&mut lp, CAROL, then, &[c1]);
    for o in [first, then] {
        assert!(!lp.peers[o].engine.core.ix.commits.contains_key(&c0), "e0's rotation commit not held at {o}");
        assert!(waits_for_epoch(&mut lp, o, &c, y, 7), "Bob's write waits at {o}");
        send(&mut lp, CAROL, o, &[c0]);
        assert_eq!(lp.peers[o].engine.get(&y, &Ak::new(REG).unwrap()).unwrap(), Some(Value::Int(7)), "Bob's write taken in at {o} once e0's rotation commit arrives");
    }
}

/// Observer 5, granted write on y, makes up a read epoch no rotation made, boxes it to observer 4
/// alone and writes under it (`a_writers_own_epoch_establishes_nothing`). Returns the peers, y,
/// 4, Bob's node thing and 5's write, held by 4 waiting.
fn own_epoch_write() -> (LocalPeer, Tid, usize, Tid, CommitId) {
    let (mut lp, _, y, _, ps) = world();
    let (o, w) = (OBSERVERS[0], OBSERVERS[1]);
    lp.peers[BOB].engine.grant(&y, &ps[w], &grant(Role::Write)).unwrap();
    lp.sync_all().unwrap();
    // 5 holds a made-up epoch above y's newest, as its own
    let e = lp.peers[w].engine.run(|tx| {
        let mut held = tx.core.ix.secrets.get(&y).cloned().unwrap();
        let n = tx.core.epochs(&y).unwrap().read.newest().unwrap().n() + 1;
        let s = osis_crypto::Secret32::from_bytes([7; 32]);
        let e = osis_crypto::Epoch::derive(&y, Role::Read, n, &s).unwrap();
        held.read.set_secret(e, s);
        held.read.set_established(e, osis_keys::Provenance::Fixed);
        tx.core.ix.secrets.insert(y, held);
        Ok(e)
    }).unwrap();
    let k = lp.peers[w].engine.core.keysets_of(&ps[o]).filter(|k| k.0 == Role::Read).max_by_key(|k| k.1.n()).unwrap().1;
    let kem = lp.peers[w].engine.keyset_kem(&ps[o], Role::Read, &k).unwrap().unwrap();
    let boxed = force_box(&mut lp, w, y, ps[o], &e, (k, kem)).unwrap().0;
    let (c, named) = write(&mut lp, w, y, 7);
    assert_eq!(named, e, "5 writes under its own epoch");
    send(&mut lp, w, o, &[boxed, c]);
    assert!(lp.peers[o].engine.epochs(&y).unwrap().read.get(&e).is_some_and(|i| i.secret.is_some()), "4 opens the box");
    assert!(waits_for_epoch(&mut lp, o, &c, y, 7), "5's write waits at 4");
    (lp, y, o, ps[BOB], c)
}

// spec/keys.md §9 Taken in for writes (an epoch not known): 5's write as in
// `a_writers_own_epoch_establishes_nothing`, its header naming instead a made-up epoch of y with a
// derivation list through y's mint admin (Bob's node thing). Sections open by trial under every
// held secret, so a part let in would read at 4. Fails with a write named through a derivation
// list let in unjudged wherever its epoch is not known.
#[test]
fn a_made_up_derived_epoch_lets_no_write_in() {
    let (lp, y, o, bob, c) = own_epoch_write();
    let mut h = (*lp.peers[o].engine.header(&c).unwrap()).clone();
    let a = h.aspects[h.aspect_index(&y, REG).unwrap()].clone();
    let made_up = osis_crypto::Epoch::new(1, [9; 32]).unwrap();
    for (t, w) in h.epochs.iter_mut() {
        if *t == y {
            *w = osis_commit::WriteEpoch { epoch: made_up, chain: vec![bob] };
        }
    }
    assert!(crate::apply::epoch_waits(&lp.peers[o].engine.core, &h, &a).is_some(), "a write named through a made-up derived epoch waits");
}

// spec/history.md §4 Kept for keys (a read epoch a held write names), spec/keys.md §9 Taken in
// for writes: Bob writes y under Carol's e0; Carol rotates twice (e1, e2) and compacts `keys.0` and
// `secrets.0`, covering e0's rotation commit, superseded. She keeps it while she holds Bob's
// write, so observer 4, handed what she holds and the write, takes the write in; e1's, named by no
// write, drops. Fails with the write clause of `retention::rotation_keeps` off: Carol drops e0's
// too and the write waits at 4 for good.
#[test]
fn a_write_two_rotations_back_keeps_its_epochs_rotation_commit() {
    let (mut lp, _, y, _, _) = world();
    let o = OBSERVERS[0];
    let c0 = lp.peers[CAROL].engine.rotate_leaving_out(&y, &[Role::Read], &[]).unwrap().unwrap();
    send(&mut lp, CAROL, BOB, &[c0]);
    let (c, _) = write(&mut lp, BOB, y, 7);
    send(&mut lp, BOB, CAROL, &[c]);
    let c1 = lp.peers[CAROL].engine.rotate_leaving_out(&y, &[Role::Read], &[]).unwrap().unwrap();
    lp.peers[CAROL].engine.rotate_leaving_out(&y, &[Role::Read], &[]).unwrap().unwrap();
    let keys = Ak::new("keys.0").unwrap();
    for ak in [keys.clone(), Ak::new("secrets.0").unwrap()] {
        lp.peers[CAROL].engine.snapshot(&y, &ak).unwrap().unwrap();
    }
    // the keep bounds pass on the memo clock, read once the peers settle
    lp.settle_needs().unwrap();
    lp.advance(osis_base::format::ROLE_KEEP_MS + 1);
    lp.settle_needs().unwrap();
    for c in [c0, c1] {
        for (t, ak) in lp.peers[CAROL].engine.covered_drops(&c).unwrap() {
            lp.peers[CAROL].engine.drop_body(&c, &t, &ak).unwrap();
        }
    }
    let held = lp.peers[CAROL].engine.held_body_ids(&y, &keys);
    assert!(!held.contains(&c1), "e1's rotation commit, superseded, covered and named by no write, drops");
    assert!(held.contains(&c0), "Carol keeps e0's rotation commit, which Bob's write names");
    let held = lp.peers[CAROL].engine.commit_ids();
    send(&mut lp, CAROL, o, &held);
    assert_eq!(lp.peers[o].engine.get(&y, &Ak::new(REG).unwrap()).unwrap(), Some(Value::Int(7)), "Bob's write taken in at 4");
}


// spec/history.md §4 Kept for keys (a held content part naming its write epoch: a content
// snapshot is one, spec/wire.md §4 field 6): Carol writes y under e0 and compacts it, then rotates
// twice and compacts `keys.0` and `secrets.0`; the write drops as covered and the snapshot alone
// names e0. Carol keeps e0's rotation commit, so observer 4, handed what she holds, takes the
// snapshot in. Fails with content snapshots left out of `Indexes::writes_at`.
#[test]
fn a_content_snapshot_keeps_its_epochs_rotation_commit() {
    let (mut lp, _, y, _, _) = world();
    let o = OBSERVERS[0];
    let c0 = lp.peers[CAROL].engine.rotate_leaving_out(&y, &[Role::Read], &[]).unwrap().unwrap();
    let (c, e0) = write(&mut lp, CAROL, y, 7);
    let s = lp.peers[CAROL].engine.snapshot(&y, &Ak::new(REG).unwrap()).unwrap().unwrap();
    assert_eq!(lp.peers[CAROL].engine.header(&s).unwrap().epoch_of(&y).unwrap().epoch, e0, "the snapshot names e0");
    for _ in 0..2 {
        lp.peers[CAROL].engine.rotate_leaving_out(&y, &[Role::Read], &[]).unwrap().unwrap();
    }
    let keys = Ak::new("keys.0").unwrap();
    for ak in [keys.clone(), Ak::new("secrets.0").unwrap()] {
        lp.peers[CAROL].engine.snapshot(&y, &ak).unwrap().unwrap();
    }
    lp.settle_needs().unwrap();
    lp.advance(osis_base::format::ROLE_KEEP_MS + 1);
    lp.settle_needs().unwrap();
    for x in [c, c0] {
        for (t, ak) in lp.peers[CAROL].engine.covered_drops(&x).unwrap() {
            lp.peers[CAROL].engine.drop_body(&x, &t, &ak).unwrap();
        }
    }
    assert!(!lp.peers[CAROL].engine.held_body_ids(&y, &Ak::new(REG).unwrap()).contains(&c), "the write drops as covered");
    assert!(lp.peers[CAROL].engine.held_body_ids(&y, &keys).contains(&c0), "Carol keeps e0's rotation commit, which the snapshot names");
    let held = lp.peers[CAROL].engine.commit_ids();
    send(&mut lp, CAROL, o, &held);
    assert_eq!(lp.peers[o].engine.get(&y, &Ak::new(REG).unwrap()).unwrap(), Some(Value::Int(7)), "the snapshot taken in at 4");
}

// spec/validity.md §5.2 Pending, Sides of its forks; spec/keys.md §15 Lost access: X, Bob's
// writer on t, holds a's removal of b first, then b's, then a's lowering of X to read and b's
// write rotation (invalid at X's reading). Pending on the fork, it keeps t as in a blind store,
// judged by its sides: b's keeps it a writer, so it drops nothing, live or loaded afresh, and
// writes nothing there. Taking b's side it holds write again, b's rotation's epoch among them.
// Fails with the pending thing judged by X's own reading (its write secrets dropped).
#[test]
fn lowered_on_one_side_its_write_comes_back_on_the_other() {
    const X: usize = 4;
    let (mut lp, t, y, y2, ps) = world();
    lp.peers[BOB].engine.grant(&t, &ps[X], &grant(Role::Write)).unwrap();
    lp.sync_all().unwrap();
    let (mut lp, t, _, _, ps, (w, r)) = sided_from(lp, t, y, y2, ps, false);
    let low = lp.peers[A].engine.lower(&t, &Lowering { holder: ps[X], new: Some(grant(Role::Read)), retain: None }).unwrap().commits;
    let before: BTreeSet<CommitId> = lp.peers[B].engine.commit_ids().into_iter().collect();
    super::tests::rotate_random(&mut lp, B, t, &BTreeSet::from([Role::Write]));
    let rot: Vec<CommitId> = lp.peers[B].engine.commit_ids().into_iter().filter(|c| !before.contains(c)).collect();
    send(&mut lp, A, X, &[r]);
    send(&mut lp, B, X, &[w]);
    send(&mut lp, A, X, &low);
    send(&mut lp, B, X, &rot);
    let e = &mut lp.peers[X].engine;
    assert!(e.core.fork_pending(&t), "X is pending");
    let writes = |e: &crate::Engine| e.epochs(&t).is_some_and(|x| x.write.holds_any());
    assert!(writes(e), "X held no write secret");
    for at in ["live", "reload"] {
        if at == "reload" {
            e.reload().unwrap();
        }
        assert!(!e.lost_due(&t).unwrap() && e.drop_lost_secrets().unwrap().is_empty(), "{at}: pending, judged lowered");
        assert!(writes(e), "{at}: pending, its write secrets went");
    }
    assert_eq!(e.role_on(&t).unwrap(), Some(Role::Sync), "pending, it reads or writes");
    side_with(&mut lp, X, w);
    lp.sync_all().unwrap();
    assert_eq!(lp.peers[X].engine.role_on(&t).unwrap(), Some(Role::Write));
    let newest = lp.peers[B].engine.epochs(&t).unwrap().write.newest().unwrap();
    assert!(lp.peers[X].engine.epochs(&t).unwrap().write.get(&newest).is_some_and(|i| i.checked().is_some()), "b's side: it lacks b's write epoch");
    lp.peers[X].engine.check_index();
}

/// The current epochs peer `i` holds of `x`, in `roles`, a derived one as the epoch it derives
/// from (spec/keys.md §3 Derived epochs: a departure from it is its mint admin's).
fn current_of(lp: &LocalPeer, i: usize, x: Tid, roles: &[Role]) -> Vec<(Tid, Role, osis_crypto::Epoch)> {
    let core = &lp.peers[i].engine.core;
    let e = lp.peers[i].engine.epochs(&x).unwrap();
    roles.iter().flat_map(|r| e.role(*r).current().into_iter().map(move |ep| (*r, ep))).map(|(r, ep)| {
        let (chain, root) = core.derivation(&x, r, &ep, true);
        (chain.last().copied().unwrap_or(x), r, root)
    }).collect()
}

/// Of `pre`, what peer `i` judges not blocked (`blocked_epoch`, encrypting) on each side of the
/// fork it lists over one of `fork` (its two lowerings): (fork lowering, trusted, thing, role, epoch).
fn unblocked(lp: &mut LocalPeer, i: usize, fork: [CommitId; 2], pre: &[(Tid, Role, osis_crypto::Epoch)]) -> Vec<(CommitId, bool, Tid, Role, osis_crypto::Epoch)> {
    let e = &mut lp.peers[i].engine;
    let listed: Vec<(CommitId, u32, osis_base::Holder)> = fork.iter().filter_map(|c| e.fork_of(*c).map(|(op, h)| (*c, op, h))).collect();
    assert_eq!(listed.len(), 1, "peer {i} lists the fork once");
    let mut out = Vec::new();
    for (c, op, holder) in listed {
        for trust in [false, true] {
            let w = osis_perm::WriteId(c, op);
            let found = e.trial_sides(&[(w, holder, trust)], |tx| {
                let me = tx.core.tid();
                let mut v = Vec::new();
                for (x, r, ep) in pre {
                    let deps = super::departures(tx, x)?;
                    if !super::blocked_epoch(tx, &me, x, *r, ep, &deps, super::Walk::Encrypt)? {
                        v.push((c, trust, *x, *r, *ep));
                    }
                }
                Ok(v)
            });
            out.extend(found.unwrap().unwrap());
        }
    }
    out
}

// The premise of judging a store's epochs by their own side (issues/store-sides-found.md, What
// it rests on): a fork is a departure on every side from the forked thing, so every epoch from
// before the fork of the forked thing, and of each thing boxing it, is blocked on every side.
// t (a and b removing each other) reads y and is the mint admin of y3, whose derived epochs are
// judged at the epochs of t they derive from (spec/keys.md §3: a departure from them is t's).
#[test]
fn a_fork_blocks_what_boxes_its_thing_on_every_side() {
    let (mut lp, t, y, y2, ps) = world();
    let mut m = Mutation::new();
    let y3 = lp.peers[BOB].engine.new_thing(&mut m, t);
    m.set(y3, &Ak::new(REG).unwrap(), &Value::Int(0)).unwrap();
    lp.peers[BOB].commit(m).unwrap().unwrap();
    lp.hold(y3);
    lp.sync_all().unwrap();
    let mut pre = current_of(&lp, BOB, t, &osis_keys::ROLES);
    pre.extend(current_of(&lp, BOB, y, &[Role::Sync, Role::Read]));
    pre.extend(current_of(&lp, BOB, y3, &osis_keys::ROLES));
    let (mut lp, .., (w, r)) = sided_from(lp, t, y, y2, ps, true);
    assert_eq!(unblocked(&mut lp, BOB, [w, r], &pre), vec![]);
}

// The rotation duty covers every fork lowering a rotation carries (notes/forks-principle.md,
// The rotation duty; model ForkNamed `FN_nb_carry`): t reads y, so a rotation of y carries the
// fork on t, and each of y's roles is blocked on every side until rotated, write and admin too,
// which box no holder the fork departs. Bob, y's admin, rotates y once, every role naming his
// side. Fails with the duty on t's own lowerings alone (`departures::fork_duty` `on` = {t}).
#[test]
fn a_fork_blocks_every_role_of_a_thing_carrying_it() {
    let (lp, t, y, y2, ps) = world();
    let pre = current_of(&lp, BOB, y, &[Role::Write, Role::Admin]);
    let (mut lp, .., (w, r)) = sided_from(lp, t, y, y2, ps, true);
    for i in [BOB, CAROL] {
        assert_eq!(unblocked(&mut lp, i, [w, r], &pre), vec![], "peer {i}");
    }
    let e = &mut lp.peers[BOB].engine;
    for role in osis_keys::ROLES {
        for ep in e.epochs(&y).unwrap().role(role).current() {
            assert!(e.core.ix.keysets.get(&(y, role, ep)).is_some_and(|v| v.lowerings.contains(&w)), "{role:?} of y names Bob's side");
        }
    }
}

/// Peer `i`, on the side of its own lowering `own` of t, handed the other lowering `other` of
/// peer `from`, meets the rotation duty (`departures::fork_duty`) at the input's end, unasked
/// (`Engine::write_duty`): one commit rotating each role of t whose current epochs do not name
/// `own`, each keyset carrying it (spec/keys.md §5 Carried lowerings), and nothing due again.
fn duty_rotates_once(lp: &mut LocalPeer, i: usize, from: usize, other: &[CommitId], t: Tid, own: CommitId) {
    let before: BTreeSet<CommitId> = lp.peers[i].engine.commit_ids().into_iter().chain(other.iter().copied()).collect();
    send(lp, from, i, other);
    let e = &mut lp.peers[i].engine;
    let made: Vec<CommitId> = e.commit_ids().into_iter().filter(|c| !before.contains(c)).collect();
    assert_eq!(made.len(), 1, "peer {i}: one rotation");
    for r in osis_keys::ROLES {
        for ep in e.epochs(&t).unwrap().role(r).current() {
            assert!(e.core.ix.keysets.get(&(t, r, ep)).is_some_and(|v| v.lowerings.contains(&own)), "peer {i}: {r:?} names its side");
        }
    }
    assert_eq!(e.ensure_rotated(&t).unwrap(), (Default::default(), BTreeSet::new()), "peer {i}: due again, or blocked");
}

// The same where one party of the fork is a key: observer 4's key holds admin on t; a removes the
// key while the key, signing as t, removes a. A key's removal is no departure (it holds nothing
// sealed, spec/permissions.md §2.4): fails without the rotation duty, as where a's lowering stands
// nothing is blocked. a, holding the fork, rotates every role of t once, carrying the key's removal.
#[test]
fn a_fork_with_a_key_blocks_what_boxes_its_thing_on_every_side() {
    const K: usize = OBSERVERS[0];
    let (mut lp, t, y, _, ps) = world();
    let key = osis_base::SignKey(lp.peers[K].engine.identity().signing().verifying_key().to_bytes());
    lp.peers[BOB].engine.grant_key(&t, &key, Some(&grant(Role::Admin))).unwrap();
    lp.sync_all().unwrap();
    lp.advance(1_000);
    let mut pre = current_of(&lp, BOB, t, &osis_keys::ROLES);
    pre.extend(current_of(&lp, BOB, y, &[Role::Sync, Role::Read]));
    let r = lp.peers[A].engine.grant_key(&t, &key, None).unwrap().commits;
    let w = lp.peers[K].engine.remove_signed(Some(t), &t, &Lowering { holder: ps[A], new: None, retain: None }, &[]).unwrap().commits;
    let fork = [grant_commit(&lp, A, t, &r), grant_commit(&lp, K, t, &w)];
    send(&mut lp, K, BOB, &w);
    send(&mut lp, A, BOB, &r);
    send(&mut lp, A, CAROL, &r);
    send(&mut lp, K, CAROL, &w);
    for i in [BOB, CAROL] {
        assert_eq!(unblocked(&mut lp, i, fork, &pre), vec![], "peer {i}");
    }
    duty_rotates_once(&mut lp, A, K, &w, t, fork[0]);
}

// The same where one side's lowering leaves its holder a role: a lowers b to write while b
// removes a. Where a's lowering stands b departs admin alone: fails without the rotation duty, as
// t's epochs of sync, read and write, and y's, are not blocked there. a, holding the fork,
// rotates them once, carrying its lowering (its admin rotation, in the lowering's commit, does).
#[test]
fn a_fork_lowering_to_a_role_blocks_what_boxes_its_thing_on_every_side() {
    let (mut lp, t, y, _, ps) = world();
    let mut pre = current_of(&lp, BOB, t, &osis_keys::ROLES);
    pre.extend(current_of(&lp, BOB, y, &[Role::Sync, Role::Read]));
    lp.peers[B].clock.advance(5_000);
    let w = lp.peers[B].engine.lower(&t, &Lowering { holder: ps[A], new: None, retain: None }).unwrap().commits;
    let r = lp.peers[A].engine.lower(&t, &Lowering { holder: ps[B], new: Some(grant(Role::Write)), retain: None }).unwrap().commits;
    let fork = [grant_commit(&lp, A, t, &r), grant_commit(&lp, B, t, &w)];
    send(&mut lp, B, BOB, &w);
    send(&mut lp, A, BOB, &r);
    send(&mut lp, A, CAROL, &r);
    send(&mut lp, B, CAROL, &w);
    for i in [BOB, CAROL] {
        assert_eq!(unblocked(&mut lp, i, fork, &pre), vec![], "peer {i}");
    }
    duty_rotates_once(&mut lp, A, B, &w, t, fork[0]);
}

// spec/keys.md §5 Carried lowerings, for a key: Bob's removal of a key holding admin on t is
// carried until the key holds admin on t again. Fails with a key read as never holding a role
// again (its removal carried for good, a fork's duty with it).
#[test]
fn a_keys_removal_is_carried_until_it_is_granted_again() {
    let (mut lp, t, ..) = world();
    let key = osis_base::SignKey(lp.peers[OBSERVERS[0]].engine.identity().signing().verifying_key().to_bytes());
    let e = &mut lp.peers[BOB].engine;
    e.grant_key(&t, &key, Some(&grant(Role::Admin))).unwrap();
    let gone = e.grant_key(&t, &key, None).unwrap().commits;
    let c = *gone.iter().find(|c| super::departures::carried(&e.core, &t).contains(c)).expect("the removal is carried");
    e.grant_key(&t, &key, Some(&grant(Role::Admin))).unwrap();
    assert!(!super::departures::carried(&e.core, &t).contains(&c), "carried after the key holds admin again");
}

// The rotation duty's cost (notes/forks-principle.md, The rotation duty; the hostile writer
// floor, notes/principles.md): the keys of observers 4 and 5 hold admin on t; a removes both,
// and each key, signing as t, removes a: two forks a hostile party signs, neither departing
// anything at a. Each, delivered alone, costs a at most one rotation of t, after which nothing
// is due. Fails with the duty asking what a rotation does not carry (one every input).
#[test]
fn a_party_adding_forks_forces_one_rotation_per_fork() {
    let (mut lp, t, ..) = world();
    let ks: Vec<(usize, osis_base::SignKey)> = [OBSERVERS[0], OBSERVERS[1]].into_iter().map(|k| (k, osis_base::SignKey(lp.peers[k].engine.identity().signing().verifying_key().to_bytes()))).collect();
    for (_, key) in &ks {
        lp.peers[BOB].engine.grant_key(&t, key, Some(&grant(Role::Admin))).unwrap();
    }
    lp.sync_all().unwrap();
    lp.advance(1_000);
    let a = lp.peers[A].engine.tid();
    for (_, key) in &ks {
        lp.peers[A].engine.grant_key(&t, key, None).unwrap();
    }
    let rotations = |lp: &LocalPeer| lp.commit_ids(A).into_iter().filter(|c| lp.peers[A].engine.header(c).is_some_and(|h| h.author == a && h.aspects.iter().any(|x| x.tid == t && x.ak.as_str() == "keys.0"))).count();
    let start = rotations(&lp);
    for (k, _) in &ks {
        let w = lp.peers[*k].engine.remove_signed(Some(t), &t, &Lowering { holder: a, new: None, retain: None }, &[]).unwrap().commits;
        let before = rotations(&lp);
        send(&mut lp, *k, A, &w);
        lp.peers[A].engine.ensure_rotated(&t).unwrap();
        assert!(rotations(&lp) <= before + 1, "more than one rotation for one fork");
    }
    assert!(rotations(&lp) > start, "the duty rotated nothing");
}

/// The commits peer `i` made rotating t's keys among `ids`.
fn t_rotations(lp: &LocalPeer, i: usize, t: Tid, ids: &BTreeSet<CommitId>) -> usize {
    let me = lp.peers[i].engine.tid();
    ids.iter().filter(|c| lp.peers[i].engine.header(c).is_some_and(|h| h.author == me && h.aspects.iter().any(|x| x.tid == t && x.ak.as_str() == "keys.0"))).count()
}

// spec/validity.md §5.2 Pending; notes/forks-principle.md, The rotation duty: the duty waits for
// a side. Observer 4's key holds admin on t; a removes the key while the key, signing as t,
// removes a (a key's removal departs nothing, so no rotation names it). Bob, t's admin, takes
// both in one delivery: no order, no side, pending, and he rotates nothing. Once he takes a's
// side, one rotation names it. Fails with a pending node owing the duty and let write
// (`may_rotate` not empty and `write::check_role` passing while pending).
#[test]
fn the_rotation_duty_waits_for_a_side() {
    const K: usize = OBSERVERS[0];
    let (mut lp, t, _, _, ps) = world();
    let key = osis_base::SignKey(lp.peers[K].engine.identity().signing().verifying_key().to_bytes());
    lp.peers[BOB].engine.grant_key(&t, &key, Some(&grant(Role::Admin))).unwrap();
    lp.sync_all().unwrap();
    lp.advance(1_000);
    let r = lp.peers[A].engine.grant_key(&t, &key, None).unwrap().commits;
    let w = lp.peers[K].engine.remove_signed(Some(t), &t, &Lowering { holder: ps[A], new: None, retain: None }, &[]).unwrap().commits;
    let side = grant_commit(&lp, A, t, &r);
    let before = lp.commit_ids(BOB);
    lp.peers[BOB].engine.begin_batch();
    send(&mut lp, K, BOB, &w);
    send(&mut lp, A, BOB, &r);
    lp.peers[BOB].engine.end_batch().unwrap();
    assert!(lp.peers[BOB].engine.core.fork_pending(&t), "no order: pending");
    let after = lp.commit_ids(BOB);
    assert_eq!(t_rotations(&lp, BOB, t, &after.difference(&before).copied().collect()), 0, "pending, it rotated t");
    side_with(&mut lp, BOB, side);
    let made: BTreeSet<CommitId> = lp.commit_ids(BOB).difference(&after).copied().collect();
    assert_eq!(t_rotations(&lp, BOB, t, &made), 1, "on a side: one rotation");
    let e = &mut lp.peers[BOB].engine;
    for role in osis_keys::ROLES {
        for ep in e.epochs(&t).unwrap().role(role).current() {
            assert!(e.core.ix.keysets.get(&(t, role, ep)).is_some_and(|v| v.lowerings.contains(&side)), "{role:?} names a's side");
        }
    }
}

// spec/keys.md §3 (a departure from a derived role is its mint admin's), §11: a derived epoch
// is blocked where the epoch of its mint admin it derives from is. y3, minted by t, derives
// every role from t's epochs; past the fork each is blocked at Bob (who derives them) on every
// side, as t's are. Fails with `blocked_epoch` judging a derived epoch by its own boxes alone
// (`root_blocking` none).
#[test]
fn a_derived_epoch_is_blocked_where_its_root_is() {
    let (mut lp, t, y, y2, ps) = world();
    let mut m = Mutation::new();
    let y3 = lp.peers[BOB].engine.new_thing(&mut m, t);
    m.set(y3, &Ak::new(REG).unwrap(), &Value::Int(0)).unwrap();
    lp.peers[BOB].commit(m).unwrap().unwrap();
    lp.hold(y3);
    lp.sync_all().unwrap();
    let e = lp.peers[BOB].engine.epochs(&y3).unwrap();
    let pre: Vec<_> = osis_keys::ROLES.iter().flat_map(|r| e.role(*r).current().into_iter().map(move |ep| (y3, *r, ep))).collect();
    assert!(pre.iter().all(|(_, r, ep)| e.role(*r).get(ep).is_some_and(|i| i.derived.is_some())), "y3's epochs are derived");
    let (mut lp, .., (w, r)) = sided_from(lp, t, y, y2, ps, true);
    assert_eq!(unblocked(&mut lp, BOB, [w, r], &pre), vec![]);
}
