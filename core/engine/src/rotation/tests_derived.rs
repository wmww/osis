//! Derived and boxed roles in the engine (spec/crypto.md §4 Derived epochs; models
//! core/test/tla/depjoint, depcarry): a derived role's epochs follow the mint admin's; a grant outside the mint
//! admin freezes sync and read and rotates write and admin random (`E_recon`); a boxed role
//! follows no epoch of the mint admin, sticky, its frozen epochs stale once the mint admin rotates
//! (`C_f1`, `E_f1stale`); one step secret formula (`C_f2`); a random rotation seals the mint admin
//! symmetrically; only actors hold roles, by a grant or as mint admin.

#![allow(clippy::unwrap_used)]
use super::tests::{grant, rotate_as, synced};
use crate::local_peer::LocalPeer;
use crate::Mutation;
use osis_base::{Role, Tid};
use osis_keys::Provenance;
use osis_schema::core_types as ct;
use std::collections::BTreeSet;

/// A thing of peer `i` minted with admin `admin`, nothing rotated.
fn thing(lp: &mut LocalPeer, i: usize, admin: Tid) -> Tid {
    let mut m = Mutation::new();
    let t = lp.peers[i].engine.new_thing(&mut m, admin);
    lp.peers[i].commit(m).unwrap();
    t
}

/// Whether some current epoch of role `r` of `t` at peer `i` is derived.
fn derived_current(lp: &LocalPeer, i: usize, t: Tid, r: Role) -> bool {
    let e = lp.peers[i].engine.epochs(&t).unwrap();
    e.role(r).current().iter().any(|x| e.role(r).provenance(x) == Some(Provenance::Derived))
}

/// The roles whose keyset in `t`'s `keys.0` at peer `i` carries a KEM key.
fn kem_roles(lp: &mut LocalPeer, i: usize, t: Tid) -> BTreeSet<Role> {
    let k: ct::Keys = lp.peers[i].engine.get_typed(&t, &ct::KEYS).unwrap().unwrap_or_default();
    osis_keys::ROLES.into_iter().filter(|r| osis_keys::aspects::keyset_of(&k, *r).is_some_and(|ks| ks.kem_key.is_some())).collect()
}

// spec/crypto.md §4 Derived epochs (A derived role, Freezing): D minted with actor M, M with the
// node. D's write is derived with every holder through M; granting an actor H outside M write rotates D's write random first, so H is boxed at no derived write epoch
// and D's random write epoch is boxed to M.
#[test]
fn a_write_grant_outside_the_mint_admin_boxes_no_derived_write_epoch_spec_crypto_4() {
    let mut lp = synced(1);
    let me = lp.peers[0].engine.tid();
    let m = lp.peers[0].engine.new_actor(me).unwrap();
    let d = thing(&mut lp, 0, m);
    let h = thing(&mut lp, 0, me);
    lp.peers[0].engine.set_actor(&h, true).unwrap();
    assert!(derived_current(&lp, 0, d, Role::Write), "derived with nothing outside M");
    assert_eq!(kem_roles(&mut lp, 0, m), osis_keys::ROLES.into(), "M, an actor, publishes KEM keys");
    lp.peers[0].engine.grant(&d, &h, &grant(Role::Write)).unwrap();
    assert!(!derived_current(&lp, 0, d, Role::Write), "rotated random before the grant");
    let e = lp.peers[0].engine.epochs(&d).unwrap();
    let s: ct::Secrets = lp.peers[0].engine.get_typed(&d, &ct::SECRETS).unwrap().unwrap();
    for k in s.boxes.keys().filter(|k| k.holder == osis_base::Weak(h) && k.role >= Role::Write) {
        let ep = osis_keys::aspects::from_schema(&k.epoch).unwrap();
        assert_ne!(e.role(k.role).provenance(&ep), Some(Provenance::Derived), "H boxed at a derived epoch");
    }
    for w in e.role(Role::Write).current() {
        assert!(s.boxes.keys().any(|k| k.holder == osis_base::Weak(m) && k.role == Role::Write && osis_keys::aspects::from_schema(&k.epoch).ok() == Some(w)), "M boxed at D's write epoch");
    }
}

// spec/crypto.md §3 Actors: a grant to a thing that is no actor is refused at once; made one, it
// is granted; made none again by an `actor.0` write alone, it holds nothing for keys (as a
// destroyed holder).
#[test]
fn only_actors_are_granted_roles_spec_crypto_3() {
    let mut lp = synced(1);
    let me = lp.peers[0].engine.tid();
    let t = thing(&mut lp, 0, me);
    let h = thing(&mut lp, 0, me);
    assert!(matches!(lp.peers[0].engine.grant(&t, &h, &grant(Role::Read)), Err(crate::Error::NotActor(x)) if x == h));
    lp.peers[0].engine.set_actor(&h, true).unwrap();
    assert!(lp.peers[0].engine.core.is_actor(&h));
    lp.peers[0].engine.grant(&t, &h, &grant(Role::Read)).unwrap();
    assert!(lp.peers[0].engine.core.key_holders(&t).iter().any(|(x, _)| *x == h));
    let unmade = lp.peers[0].engine.set_actor(&h, false).unwrap().commits;
    let aks: Vec<String> = unmade.iter().flat_map(|c| lp.peers[0].engine.header(c).unwrap().aspects.clone()).map(|a| a.ak.as_str().to_owned()).collect();
    assert_eq!(aks, ["actor.0"], "un-making writes actor.0 alone");
    assert!(!lp.peers[0].engine.core.is_actor(&h));
    assert!(!lp.peers[0].engine.core.key_holders(&t).iter().any(|(x, _)| *x == h), "no actor holds nothing for keys");
}

// spec/permissions.md §1 (Mint admin), spec/crypto.md §3 Actors: minting with a thing that is
// no actor as mint admin is refused at once, by a commit or as an actor alike.
#[test]
fn minting_with_a_mint_admin_that_is_no_actor_is_refused_spec_perm_1() {
    let mut lp = synced(1);
    let me = lp.peers[0].engine.tid();
    let t = thing(&mut lp, 0, me);
    let e = &mut lp.peers[0].engine;
    let mut m = Mutation::new();
    e.new_thing(&mut m, t);
    assert!(matches!(e.commit(m), Err(crate::Error::NotActor(x)) if x == t));
    assert!(matches!(e.new_actor(t), Err(crate::Error::NotActor(x)) if x == t));
    e.set_actor(&t, true).unwrap();
    let mut m = Mutation::new();
    e.new_thing(&mut m, t);
    e.commit(m).unwrap();
}

// spec/crypto.md §3 Actors, §4 Holders (Closed): a mint admin made no actor holds nothing for
// keys by its record grant, as a destroyed one: it is no holder of D for keys and D's derived
// epochs are not current.
#[test]
fn a_mint_admin_made_no_actor_holds_nothing_for_keys_spec_crypto_3() {
    let mut lp = synced(1);
    let me = lp.peers[0].engine.tid();
    let m = lp.peers[0].engine.new_actor(me).unwrap();
    let d = thing(&mut lp, 0, m);
    let derived = |lp: &LocalPeer| lp.peers[0].engine.epochs(&d).is_some_and(|e| e.read.current().iter().any(|x| e.read.provenance(x) == Some(Provenance::Derived)));
    assert!(lp.peers[0].engine.core.key_holders(&d).iter().any(|(x, _)| *x == m));
    assert!(derived(&lp), "D's read derived from M's");
    lp.peers[0].engine.set_actor(&m, false).unwrap();
    assert!(!lp.peers[0].engine.core.key_holders(&d).iter().any(|(x, _)| *x == m), "M holds D by nothing for keys");
    assert!(!derived(&lp), "D's derived read epochs are not current");
}

// spec/crypto.md §4 Derived and boxed roles (boxed stays boxed): D minted with M, made an actor
// (its roles rotated random) and un-made, keeps every role boxed: a rotation of it is random.
#[test]
fn an_unmade_actor_keeps_its_roles_boxed_spec_crypto_4() {
    let mut lp = synced(1);
    let me = lp.peers[0].engine.tid();
    let m = lp.peers[0].engine.new_actor(me).unwrap();
    let d = thing(&mut lp, 0, m);
    lp.peers[0].engine.set_actor(&d, true).unwrap();
    lp.peers[0].engine.set_actor(&d, false).unwrap();
    assert!(!lp.peers[0].engine.core.is_actor(&d));
    for r in osis_keys::ROLES {
        assert!(super::role_boxed(&lp.peers[0].engine.core, &d, r).is_some(), "{r:?} boxed");
    }
    rotate_as(&mut lp, 0, d, &BTreeSet::from([Role::Read]), &[]).unwrap();
    assert!(!derived_current(&lp, 0, d, Role::Read), "D's rotation random");
}

// spec/crypto.md §4 Seal: a random rotation of D (making it an actor) by a rotator holding its
// mint admin M's secret boxes M symmetrically at M's current epoch.
#[test]
fn a_random_rotation_seals_the_mint_admin_symmetrically_spec_crypto_4() {
    let mut lp = synced(1);
    let me = lp.peers[0].engine.tid();
    let m = lp.peers[0].engine.new_actor(me).unwrap();
    let d = thing(&mut lp, 0, m);
    lp.peers[0].engine.set_actor(&d, true).unwrap();
    let em = lp.peers[0].engine.epochs(&m).unwrap();
    let s: ct::Secrets = lp.peers[0].engine.get_typed(&d, &ct::SECRETS).unwrap().unwrap();
    for r in osis_keys::ROLES {
        let at = em.role(r).newest_held().unwrap().0;
        let b = s.boxes.iter().find(|(k, _)| k.holder == osis_base::Weak(m) && k.role == r).map(|(_, b)| b);
        assert!(matches!(b, Some(ct::SecretBox::Symmetric(x)) if osis_keys::aspects::from_schema(&x.epoch).ok() == Some(at)), "M boxed at {r:?} symmetrically at its current epoch");
    }
}

// spec/crypto.md §4 Derived epochs (A derived role): the mint admin derives D's derived epochs and
// is boxed none of them, by a rotation or a re-seal: D nothing shared, M rotated, the re-seal
// trigger finds nobody to box on D.
#[test]
fn the_mint_admin_is_re_sealed_no_derived_epoch_spec_crypto_4() {
    let mut lp = synced(1);
    let me = lp.peers[0].engine.tid();
    let m = lp.peers[0].engine.new_actor(me).unwrap();
    let d = thing(&mut lp, 0, m);
    rotate_as(&mut lp, 0, m, &BTreeSet::from([Role::Read]), &[]).unwrap();
    assert!(lp.peers[0].engine.reseal_after_pass(&d).unwrap().commits.is_empty(), "nothing re-sealed on D");
}

// spec/crypto.md §4 Derived epochs (A boxed role: a derived epoch not frozen is not current;
// model depjoint `NoMLeak`): peer 0 rotates M's write, moving D's derived write epoch, while peer
// 1, concurrently, grants H outside M write (rotating it random). Once joined the derived one is current nowhere, and boxed to H by
// no re-seal: its additive write key gives M's scalar.
#[test]
fn a_derived_write_epoch_concurrent_with_an_outside_grant_is_re_sealed_to_nobody_spec_crypto_4() {
    let mut lp = synced(2);
    let me = lp.peers[0].engine.tid();
    let p1 = lp.peers[1].engine.tid();
    let m = lp.peers[0].engine.new_actor(me).unwrap();
    lp.peers[0].engine.grant(&m, &p1, &grant(Role::Admin)).unwrap();
    let d = thing(&mut lp, 0, m);
    let h = thing(&mut lp, 0, me);
    lp.peers[0].engine.set_actor(&h, true).unwrap();
    for t in [m, d, h] {
        lp.hold(t);
    }
    lp.sync_all().unwrap();
    rotate_as(&mut lp, 0, m, &BTreeSet::from([Role::Write]), &[]).unwrap();
    lp.peers[1].engine.grant(&d, &h, &grant(Role::Write)).unwrap();
    lp.sync_all().unwrap();
    for i in 0..2 {
        assert!(!lp.peers[i].engine.epochs(&d).unwrap().write.current().iter().any(|x| lp.peers[i].engine.epochs(&d).unwrap().write.get(x).is_some_and(osis_keys::EpochInfo::is_derived)), "peer {i}: the derived write epoch current");
    }
    for i in 0..2 {
        lp.peers[i].engine.reseal_after_pass(&d).unwrap();
    }
    lp.sync_all().unwrap();
    for i in 0..2 {
        let e = lp.peers[i].engine.epochs(&d).unwrap();
        let s: ct::Secrets = lp.peers[i].engine.get_typed(&d, &ct::SECRETS).unwrap().unwrap();
        for k in s.boxes.keys().filter(|k| k.holder == osis_base::Weak(h) && k.role == Role::Write) {
            let ep = osis_keys::aspects::from_schema(&k.epoch).unwrap();
            assert!(!e.role(k.role).get(&ep).is_some_and(osis_keys::EpochInfo::is_derived), "H boxed at a derived write epoch");
        }
    }
}

// spec/crypto.md §4 Derived epochs (Freezing: write and admin cannot be frozen): granting H outside
// M admin rotates D's derived write and admin random first, boxing H and M at the random epochs;
// a later admin rotation is random and boxes H.
#[test]
fn an_admin_grant_outside_the_mint_admin_rotates_write_and_admin_random_spec_crypto_4() {
    let mut lp = synced(1);
    let me = lp.peers[0].engine.tid();
    let m = lp.peers[0].engine.new_actor(me).unwrap();
    let d = thing(&mut lp, 0, m);
    let h = thing(&mut lp, 0, me);
    lp.peers[0].engine.set_actor(&h, true).unwrap();
    assert!(derived_current(&lp, 0, d, Role::Write) && derived_current(&lp, 0, d, Role::Admin), "derived with nothing outside M");
    lp.peers[0].engine.grant(&d, &h, &grant(Role::Admin)).unwrap();
    let boxed = |lp: &mut LocalPeer, why: &str| {
        let e = lp.peers[0].engine.epochs(&d).unwrap();
        let s: ct::Secrets = lp.peers[0].engine.get_typed(&d, &ct::SECRETS).unwrap().unwrap();
        for r in [Role::Write, Role::Admin] {
            let cur = e.role(r).current();
            assert!(!cur.is_empty() && cur.iter().all(|x| e.role(r).provenance(x) != Some(Provenance::Derived)), "{r:?} random ({why})");
            for x in cur {
                for who in [h, m] {
                    assert!(s.boxes.keys().any(|k| k.holder == osis_base::Weak(who) && k.role == r && osis_keys::aspects::from_schema(&k.epoch).ok() == Some(x)), "{who:?} boxed at D's {r:?} epoch ({why})");
                }
            }
        }
    };
    boxed(&mut lp, "rotated before the grant");
    rotate_as(&mut lp, 0, d, &BTreeSet::from([Role::Admin]), &[]).unwrap();
    boxed(&mut lp, "rotated again");
}

/// D (minted with M, M with peer 0's node) whose sync peer 1's node holds outside M, synced: the
/// peers, M and D.
fn store_outside(n: usize) -> (LocalPeer, Tid, Tid) {
    let mut lp = synced(n);
    let me = lp.peers[0].engine.tid();
    let p1 = lp.peers[1].engine.tid();
    let m = lp.peers[0].engine.new_actor(me).unwrap();
    let d = thing(&mut lp, 0, m);
    for t in [m, d] {
        lp.hold(t);
    }
    lp.peers[0].engine.grant(&d, &p1, &grant(Role::Sync)).unwrap();
    lp.sync_all().unwrap();
    (lp, m, d)
}

/// D's keyset of `r` in its `keys.0` at peer `i`.
fn keyset(lp: &mut LocalPeer, i: usize, d: Tid, r: Role) -> Option<ct::Keyset> {
    let k: ct::Keys = lp.peers[i].engine.get_typed(&d, &ct::KEYS).unwrap().unwrap_or_default();
    osis_keys::aspects::keyset_of(&k, r).cloned()
}

/// Whether D's `secrets.0` at peer `i` boxes `h` at epoch `e` of `r`.
fn boxed(lp: &mut LocalPeer, i: usize, d: Tid, h: Tid, r: Role, e: &osis_crypto::Epoch) -> bool {
    let s: ct::Secrets = lp.peers[i].engine.get_typed(&d, &ct::SECRETS).unwrap().unwrap_or_default();
    s.boxes.contains_key(&osis_keys::aspects::box_key(h, r, e))
}

/// Peer `i`'s head of D.
fn head(lp: &mut LocalPeer, i: usize, d: Tid) -> osis_blob::Head {
    lp.peers[i].engine.run(|tx| crate::per_unit::actors::head_of(tx, &d)).unwrap()
}

// spec/crypto.md §4 Derived epochs (Freezing), spec/wire.md §7 (Frozen keyset), spec/sync-store.md
// §3 (Step key): the grant of sync on D to peer 1's node, outside M, freezes D's derived sync
// epoch: it writes that epoch's frozen keyset (its epoch of M) and peer 0's step entry there (as
// it computes it from D's own secrets), and boxes M there. Peer 1, holding no read secret of D,
// takes both valid and lists the step key in its head, as peer 0 does; no rotation of D. A
// second grant outside M freezes nothing again (a cost: it would write the same keyset anew).
#[test]
fn a_grant_outside_the_mint_admin_freezes_the_derived_sync_epoch_spec_crypto_4() {
    let mut lp = synced(2);
    let me = lp.peers[0].engine.tid();
    let p1 = lp.peers[1].engine.tid();
    let m = lp.peers[0].engine.new_actor(me).unwrap();
    let d = thing(&mut lp, 0, m);
    for t in [m, d] {
        lp.hold(t);
    }
    let e = lp.peers[0].engine.epochs(&d).unwrap();
    let at = e.sync.newest_held().unwrap().0;
    let base = e.sync.get(&at).and_then(|i| i.derived).expect("derived before the grant");
    lp.peers[0].engine.grant(&d, &p1, &grant(Role::Sync)).unwrap();
    lp.sync_all().unwrap();
    let ks = keyset(&mut lp, 0, d, Role::Sync).expect("a sync keyset");
    assert_eq!(osis_keys::aspects::from_schema(&ks.epoch).unwrap(), at, "frozen at D's derived sync epoch");
    assert_eq!(ks.frozen.as_ref().map(|x| osis_keys::aspects::from_schema(x).unwrap()), Some(base), "naming its epoch of M");
    let key = lp.peers[0].engine.core.step_secret(&d, &at).expect("peer 0 derives a step entry").public();
    assert_eq!(lp.peers[1].engine.core.step_keys(&d, &at), vec![key], "its step key at peer 1");
    assert!(boxed(&mut lp, 0, d, m, Role::Sync, &at), "M boxed at the frozen epoch");
    assert!(lp.peers[1].engine.epochs(&d).unwrap().sync.is_current(&at), "current at peer 1");
    assert!(lp.peers[1].engine.core.step_secret(&d, &at).is_none(), "peer 1 computes no step secret");
    assert!(head(&mut lp, 1, d).step_keys().any(|k| *k == key), "peer 1's head lists the step key");
    assert!(head(&mut lp, 0, d).step_keys().any(|k| *k == key), "peer 0's head lists the step key");
    let rotations = lp.peers[0].engine.commit_ids().into_iter().filter(|c| lp.peers[0].engine.writes_keyset(&d, c) && lp.peers[0].engine.header(c).is_some_and(|h| h.aspects.iter().all(|a| a.ak.as_str() != "roles.0"))).count();
    assert_eq!(rotations, 0, "no rotation of D");
    // a second grant outside M finds the epoch frozen: it writes no keyset again
    let g = super::tests::sealable_actor(&mut lp, 0);
    let done = lp.peers[0].engine.grant(&d, &g, &grant(Role::Sync)).unwrap();
    assert!(!done.commits.is_empty() && done.commits.iter().all(|c| !super::members::writes_keyset(&lp.peers[0].engine.core, c)), "nothing frozen again");
}

// spec/crypto.md §4 Derived epochs (A boxed role; Holders, Stale), spec/sync-store.md §3 (Head);
// model depcarry `C_box`, control `E_mixed`. Peer 1's node keeps D unread at sync, outside M. M
// rotates sync: D's frozen sync epoch's box to M goes stale, at peer 0 and peer 1 alike, and D's
// sync follows no epoch of M: peer 1's head is unmoved, and peer 0's role duties rotate D's sync
// random, after which both heads agree.
#[test]
fn after_the_mint_admin_rotates_a_boxed_role_rotates_random_spec_crypto_4() {
    let (mut lp, m, d) = store_outside(2);
    let before = head(&mut lp, 1, d);
    rotate_as(&mut lp, 0, m, &BTreeSet::from([Role::Sync]), &[]).unwrap();
    lp.sync_all().unwrap();
    assert_eq!(head(&mut lp, 1, d), before, "M's rotation moves nothing at peer 1");
    assert_eq!(head(&mut lp, 0, d), before, "nor at peer 0");
    let me = lp.peers[0].engine.tid();
    assert!(lp.peers[0].engine.run(|tx| super::blocked_roles(tx, &me, &d)).unwrap().contains(&Role::Sync), "peer 0 holds D's frozen sync epoch blocked");
    let duties = lp.role_duties(0).unwrap();
    assert_eq!(duties.iter().filter(|c| lp.peers[0].engine.writes_keyset(&d, c)).count(), 1, "one rotation of D");
    assert!(keyset(&mut lp, 0, d, Role::Sync).is_some_and(|ks| ks.frozen.is_none()), "D's sync random");
    lp.sync_all().unwrap();
    assert_eq!(head(&mut lp, 1, d), head(&mut lp, 0, d), "peer 1's head moved by D's rotation");
    assert_ne!(head(&mut lp, 1, d), before);
}

/// D (minted with M, M with peer 0's node) granted read to peer 1's node, a holder outside M,
/// synced; D's register written by peer 0 as `v`.
fn read_outside(v: i64) -> (LocalPeer, Tid, Tid) {
    let mut lp = synced(2);
    let me = lp.peers[0].engine.tid();
    let p1 = lp.peers[1].engine.tid();
    let m = lp.peers[0].engine.new_actor(me).unwrap();
    let d = thing(&mut lp, 0, m);
    for t in [m, d] {
        lp.hold(t);
    }
    lp.peers[0].engine.grant(&d, &p1, &grant(Role::Read)).unwrap();
    write(&mut lp, 0, d, v);
    lp.sync_all().unwrap();
    (lp, m, d)
}

const REG: &str = "t:reg.0";

/// Peer `i`'s role duties (rotations due), then its write of `v` on D's register: the commits in
/// that order.
fn write(lp: &mut LocalPeer, i: usize, d: Tid, v: i64) -> Vec<osis_base::CommitId> {
    let mut ids = lp.role_duties(i).unwrap();
    let mut m = Mutation::new();
    m.set(d, &osis_base::Ak::new(REG).unwrap(), &osis_base::Value::Int(v)).unwrap();
    ids.push(lp.peers[i].commit(m).unwrap().unwrap());
    ids
}

fn reads(lp: &mut LocalPeer, i: usize, d: Tid) -> Option<osis_base::Value> {
    lp.peers[i].engine.get(&d, &osis_base::Ak::new(REG).unwrap()).unwrap()
}

/// The commits peer `i` holds that rotate D (write a keyset of it, a grant aside).
fn rotations(lp: &LocalPeer, i: usize, d: Tid) -> usize {
    let e = &lp.peers[i].engine;
    e.commit_ids().into_iter().filter(|c| e.writes_keyset(&d, c) && e.header(c).is_some_and(|h| h.aspects.iter().all(|a| a.ak.as_str() != "roles.0"))).count()
}

// spec/crypto.md §4 Derived epochs (Freezing), Established: a grant of read on D to a holder
// outside M freezes D's derived read and sync epochs (no rotation); the holder, holding none of
// M's secrets, establishes them by the grant and reads D. D's write stays derived (granted to
// nobody outside M).
#[test]
fn a_reader_outside_the_mint_admin_establishes_frozen_epochs_spec_crypto_4() {
    let (mut lp, _, d) = read_outside(1);
    for r in [Role::Read, Role::Sync] {
        assert!(keyset(&mut lp, 0, d, r).is_some_and(|ks| ks.frozen.is_some()), "{r:?} frozen");
        let e = lp.peers[1].engine.epochs(&d).unwrap();
        let ks = osis_keys::aspects::from_schema(&keyset(&mut lp, 1, d, r).unwrap().epoch).unwrap();
        assert!(e.role(r).is_current(&ks), "peer 1 counts D's frozen {r:?} epoch current");
    }
    assert!(lp.peers[1].engine.epochs(&lp.peers[0].engine.core.mint_admin(&d).unwrap()).is_none_or(|e| !e.holds_any()), "peer 1 holds nothing of M");
    assert_eq!(reads(&mut lp, 1, d), Some(osis_base::Value::Int(1)));
    assert_eq!(rotations(&lp, 0, d), 0, "no rotation of D");
    assert!(derived_current(&lp, 0, d, Role::Write), "D's write derived");
}

// spec/crypto.md §4 Derived epochs (Freezing), notes/epoch-derivation.md (what it costs): sharing
// D with a reader outside M rotates nothing; with a writer, D's write rotates random first, alone.
// Read and sync are frozen at the epochs they were derived at.
#[test]
fn sharing_outside_the_mint_admin_costs_a_write_rotation_for_a_writer_alone_spec_crypto_4() {
    for (role, want) in [(Role::Read, 0), (Role::Write, 1)] {
        let mut lp = synced(2);
        let me = lp.peers[0].engine.tid();
        let p1 = lp.peers[1].engine.tid();
        let m = lp.peers[0].engine.new_actor(me).unwrap();
        let d = thing(&mut lp, 0, m);
        let e = lp.peers[0].engine.epochs(&d).unwrap();
        let was: Vec<osis_crypto::Epoch> = [Role::Read, Role::Sync].into_iter().map(|r| e.role(r).newest_held().unwrap().0).collect();
        lp.peers[0].engine.grant(&d, &p1, &grant(role)).unwrap();
        write(&mut lp, 0, d, 1);
        assert_eq!(rotations(&lp, 0, d), want, "{role:?} granted outside M");
        assert_eq!(derived_current(&lp, 0, d, Role::Write), role == Role::Read);
        let e = lp.peers[0].engine.epochs(&d).unwrap();
        for (r, x) in [Role::Read, Role::Sync].into_iter().zip(was) {
            assert_eq!(e.role(r).current(), vec![x], "{role:?}: {r:?} frozen where it was derived");
            assert!(!derived_current(&lp, 0, d, r), "{role:?}: {r:?} no longer derived");
        }
    }
}

// spec/crypto.md §4 Derived epochs (A boxed role, A derived role): M rotates read, sync and write.
// D's frozen read and sync epochs go stale (their boxes to M), so peer 0's write first rotates
// them random, alone; D's write, derived, moved with M and needs nothing. Peer 1, a reader
// outside M, reads the write once it holds that rotation.
#[test]
fn after_the_mint_admin_rotates_a_writer_rotates_boxed_roles_random_before_it_writes_spec_crypto_4() {
    let (mut lp, m, d) = read_outside(1);
    rotate_as(&mut lp, 0, m, &BTreeSet::from([Role::Read, Role::Sync, Role::Write]), &[]).unwrap();
    let ids = write(&mut lp, 0, d, 2);
    let (rot, w) = (ids[..ids.len() - 1].to_vec(), ids[ids.len() - 1]);
    assert_eq!(rot.len(), 1, "one rotation of D, ahead of the write");
    assert!(lp.peers[0].engine.writes_keyset(&d, &rot[0]));
    for r in [Role::Read, Role::Sync] {
        assert!(keyset(&mut lp, 0, d, r).is_some_and(|ks| ks.frozen.is_none()), "D's {r:?} random");
    }
    assert!(derived_current(&lp, 0, d, Role::Write), "D's write follows M");
    let wp = lp.sealed(0, &[w]).unwrap();
    lp.deliver_sealed(1, &wp).unwrap();
    assert_eq!(reads(&mut lp, 1, d), Some(osis_base::Value::Int(1)), "the write is not read before its rotation");
    lp.sync_all().unwrap();
    assert_eq!(reads(&mut lp, 1, d), Some(osis_base::Value::Int(2)), "read once rotated");
}

// spec/crypto.md §4 Derived epochs (A boxed role: judged as a random epoch boxed to M; Holders,
// Stale), permissions "No taking back" (models depjoint and depcarry `C_f1`, controls `E_f1`,
// `E_f1stale`): D minted with M; peer 2 reads M, so derives D's epochs; peer 1 writes D outside M.
// Peer 0 removes peer 2 from M, rotating M. Once M's new keyset reaches peer 1, D's frozen read
// epoch is stale there: peer 1 rotates D random before it writes, and peer 2, as it stood before
// its removal (M's old secrets in hand), opens nothing peer 1 writes after.
#[test]
fn an_outside_writer_stops_writing_to_a_party_removed_from_the_mint_admin_spec_crypto_4() {
    let mut lp = synced(3);
    let tids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
    let m = lp.peers[0].engine.new_actor(tids[0]).unwrap();
    let d = thing(&mut lp, 0, m);
    for t in [m, d] {
        lp.hold(t);
    }
    lp.peers[0].engine.grant(&m, &tids[2], &grant(Role::Read)).unwrap();
    lp.peers[0].engine.grant(&d, &tids[1], &grant(Role::Write)).unwrap();
    write(&mut lp, 0, d, 1);
    lp.sync_all().unwrap();
    assert_eq!(reads(&mut lp, 2, d), Some(osis_base::Value::Int(1)), "peer 2 reads D through M");
    let frozen = osis_keys::aspects::from_schema(&keyset(&mut lp, 1, d, Role::Read).filter(|ks| ks.frozen.is_some()).expect("D's read frozen").epoch).unwrap();
    assert!(lp.peers[1].engine.epochs(&d).unwrap().read.is_current(&frozen), "peer 1 holds D's frozen read epoch");
    let stale = lp.peers[2].copy().unwrap();
    lp.peers[0].engine.lower(&m, &crate::flows::Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    lp.sync_all().unwrap();
    let before = lp.peers[1].engine.commit_ids();
    write(&mut lp, 1, d, 2);
    let later = since(&lp, 1, &before);
    let w = *later.last().unwrap();
    assert!(later.iter().any(|c| lp.peers[1].engine.writes_keyset(&d, c)), "peer 1 rotates D before it writes");
    assert!(!lp.peers[1].engine.epochs(&d).unwrap().read.is_current(&frozen), "peer 1 writes under a random read epoch");
    let l = lp.sealed(1, &later).unwrap();
    lp.peers.push(stale);
    assert!(lp.deliver_sealed(3, &l).unwrap().contains(&w), "the removed party opens peer 1's write");
}

// spec/sync-store.md §3 (Step key); model depcarry `C_f2`, controls `E_f2`, `E_f2box` (one
// formula). Peer 1, a reader of D outside M, computes the step secret of D's frozen sync epoch
// from D's own secrets and the step entry's claim epoch, matching the entry's step key: so a grant
// it makes by may-grant carries a real claim for its grantee.
#[test]
fn a_reader_outside_the_mint_admin_computes_the_frozen_step_secret_spec_sync_store_3() {
    let (mut lp, _, d) = read_outside(1);
    let ks = keyset(&mut lp, 1, d, Role::Sync).filter(|ks| ks.frozen.is_some()).expect("D's sync frozen");
    let at = osis_keys::aspects::from_schema(&ks.epoch).unwrap();
    let ss = lp.peers[1].engine.core.step_secret(&d, &at).expect("peer 1 computes the step secret");
    assert!(lp.peers[1].engine.core.step_keys(&d, &at).contains(&ss.public()));
}

// spec/crypto.md §4 Derived epochs (Freezing: the grantee and M boxed, spec/permissions.md §2
// May-grant grant): peer 1 reads M with may-grant, so derives D's epochs; it grants H, outside
// M, read on D by may-grant: the grant freezes D's read and sync, boxing H and M at the frozen
// epochs, and is valid at peer 0 (its boxes to M and frozen keysets within what a may-grant grant
// carries). Failed when a may-grant grant's boxes to the mint admin were overreach.
#[test]
fn a_may_grant_grant_by_a_reader_through_the_mint_admin_freezes_spec_perm_2() {
    let mut lp = synced(2);
    let me = lp.peers[0].engine.tid();
    let p1 = lp.peers[1].engine.tid();
    let m = lp.peers[0].engine.new_actor(me).unwrap();
    let d = thing(&mut lp, 0, m);
    let h = super::tests::sealable_actor(&mut lp, 0);
    for t in [m, d, h] {
        lp.hold(t);
    }
    lp.peers[0].engine.grant(&m, &p1, &ct::Grant { may_grant: true, ..grant(Role::Read) }).unwrap();
    lp.sync_all().unwrap();
    let done = lp.peers[1].engine.grant(&d, &h, &grant(Role::Read)).unwrap();
    lp.sync_all().unwrap();
    for r in [Role::Read, Role::Sync] {
        let at = osis_keys::aspects::from_schema(&keyset(&mut lp, 0, d, r).filter(|ks| ks.frozen.is_some()).expect("frozen").epoch).unwrap();
        assert!(boxed(&mut lp, 0, d, h, r, &at) && boxed(&mut lp, 0, d, m, r, &at), "{r:?}: H and M boxed at the frozen epoch");
        assert!(lp.peers[0].engine.epochs(&d).unwrap().role(r).is_current(&at), "{r:?}: frozen at peer 0");
    }
    for c in &done.commits {
        let v = lp.peers[0].engine.core.ix.commits.get(c).unwrap().valid().to_vec();
        assert!(v.iter().all(|x| *x), "the grant valid at peer 0");
    }
}

// spec/crypto.md §4 Derived epochs (Derived and boxed roles: sticky; A boxed role: a rotation of M
// moves nothing): D's read granted to H outside M, then H removed, so every holder of D's read is
// through M again. D's read stays boxed: M rotates read, and no current read epoch of D derives
// from M at peer 0, before or after D rotates; D's rotations stay random. (Not a model control:
// depjoint passes without stickiness; it lets every node read the state off the history it holds.)
#[test]
fn a_boxed_role_stays_boxed_once_its_outside_holder_leaves_spec_crypto_4() {
    let mut lp = synced(1);
    let me = lp.peers[0].engine.tid();
    let m = lp.peers[0].engine.new_actor(me).unwrap();
    let d = thing(&mut lp, 0, m);
    let h = super::tests::sealable_actor(&mut lp, 0);
    lp.peers[0].engine.grant(&d, &h, &grant(Role::Read)).unwrap();
    lp.peers[0].engine.lower(&d, &crate::flows::Lowering { holder: h, new: None, retain: None }).unwrap();
    assert!(!lp.peers[0].engine.core.key_holders(&d).iter().any(|(x, _)| *x == h), "H holds D no more");
    assert!(super::role_boxed(&lp.peers[0].engine.core, &d, Role::Read).is_some(), "read boxed");
    rotate_as(&mut lp, 0, m, &BTreeSet::from([Role::Read]), &[]).unwrap();
    assert!(!derived_current(&lp, 0, d, Role::Read), "no read epoch of D follows M");
    lp.peers[0].engine.ensure_rotated(&d).unwrap();
    rotate_as(&mut lp, 0, d, &BTreeSet::from([Role::Read]), &[]).unwrap();
    assert!(!derived_current(&lp, 0, d, Role::Read), "D's read rotates random");
    assert!(keyset(&mut lp, 0, d, Role::Read).is_some_and(|ks| ks.frozen.is_none()), "a random keyset");
}

// spec/crypto.md §4 Boxes (a grant writes the history box at each epoch it boxes; model depcarry
// `E_hist`): D written under its derived read epoch, M rotates, D written again; a reader outside
// M granted then reads the first write's value through the history box of the frozen epoch, and
// the second.
#[test]
fn a_reader_granted_outside_the_mint_admin_reads_what_was_written_under_an_older_epoch_of_it_spec_crypto_4() {
    let mut lp = synced(2);
    let me = lp.peers[0].engine.tid();
    let p1 = lp.peers[1].engine.tid();
    let m = lp.peers[0].engine.new_actor(me).unwrap();
    let d = thing(&mut lp, 0, m);
    for t in [m, d] {
        lp.hold(t);
    }
    let first = write(&mut lp, 0, d, 1);
    rotate_as(&mut lp, 0, m, &BTreeSet::from([Role::Read, Role::Sync]), &[]).unwrap();
    lp.peers[0].engine.grant(&d, &p1, &grant(Role::Read)).unwrap();
    lp.sync_all().unwrap();
    let w = *first.last().unwrap();
    assert!(lp.peers[1].engine.header(&w).is_some(), "the first write is held at peer 1");
    assert_eq!(lp.peers[1].engine.body_valid(&w, &d, &osis_base::Ak::new(REG).unwrap()), Some(true), "and opened");
    write(&mut lp, 0, d, 2);
    lp.sync_all().unwrap();
    assert_eq!(reads(&mut lp, 1, d), Some(osis_base::Value::Int(2)));
}

/// The commits peer `i` holds beyond `before`.
fn since(lp: &LocalPeer, i: usize, before: &[osis_base::CommitId]) -> Vec<osis_base::CommitId> {
    lp.peers[i].engine.commit_ids().into_iter().filter(|c| !before.contains(c)).collect()
}

// spec/permissions.md §3 (The mint admin's departure), spec/crypto.md §4 (Derived and boxed
// roles; Departures): D minted with M, peer 0 admin of M; peer 1 reads M, so reads D through M;
// peer 2 holds admin on D outside M, so every role of D is boxed, M boxed at each epoch. D's
// record grant is lowered (removed, or to sync): by peer 0, a self-removal carrying no rotation,
// or by peer 2, rotating the roles M left random. Concurrently the other writes under D's
// epochs from before. Peer 2 writes again under new ones (rotating first: M's box at the old
// ones is its departure, which none covers). Peer 1 as it stood before the lowering, M's secrets
// in hand, opens the concurrent write and not the later one.
#[test]
fn lowering_the_record_grant_ends_the_mint_admins_readers_access_spec_permissions_3() {
    for (by, to) in [(0, None), (0, Some(Role::Sync)), (2, None), (2, Some(Role::Sync))] {
        let mut lp = synced(3);
        let tids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
        let m = lp.peers[0].engine.new_actor(tids[0]).unwrap();
        let d = thing(&mut lp, 0, m);
        for t in [m, d] {
            lp.hold(t);
        }
        lp.peers[0].engine.grant(&m, &tids[1], &grant(Role::Read)).unwrap();
        lp.peers[0].engine.grant(&d, &tids[2], &grant(Role::Admin)).unwrap();
        write(&mut lp, 0, d, 1);
        lp.sync_all().unwrap();
        assert_eq!(reads(&mut lp, 1, d), Some(osis_base::Value::Int(1)), "by {by}, to {to:?}: peer 1 reads D through M");
        let old: std::collections::BTreeMap<Role, Vec<osis_crypto::Epoch>> = osis_keys::ROLES.into_iter().map(|r| (r, lp.peers[2].engine.epochs(&d).unwrap().role(r).current())).collect();
        let old_current = |lp: &LocalPeer, i: usize, r: Role| old[&r].iter().any(|x| lp.peers[i].engine.epochs(&d).unwrap().role(r).is_current(x));
        let stale = lp.peers[1].copy().unwrap();
        let left: Vec<Role> = osis_keys::ROLES.into_iter().filter(|r| Some(*r) > to).collect();
        let lowering = crate::flows::Lowering { holder: m, new: to.map(grant), retain: None };
        lp.peers[by].engine.lower(&d, &lowering).unwrap();
        // peer 0's lowering is its own self-removal: until it is out peer 0 logs it under D's
        // epochs from before (spec/permissions.md §3 Own self-removal)
        if by == 0 {
            assert!(old_current(&lp, 0, Role::Read), "to {to:?}: peer 0 logs its lowering under D's read epoch");
        } else {
            for r in &left {
                assert!(!old_current(&lp, by, *r), "by {by}, to {to:?}: peer {by} counts D's {r:?} epoch from before current");
            }
        }
        // the other writer, concurrent with the lowering, under D's read epoch from before
        let cw = 2 - by;
        let before = lp.peers[cw].engine.commit_ids();
        write(&mut lp, cw, d, 2);
        assert!(old_current(&lp, cw, Role::Read));
        let c = lp.sealed(cw, &since(&lp, cw, &before)).unwrap();
        lp.sync_all().unwrap();
        let before = lp.peers[2].engine.commit_ids();
        write(&mut lp, 2, d, 3);
        let later = since(&lp, 2, &before);
        let l = lp.sealed(2, &later).unwrap();
        let w = *later.last().unwrap();
        for r in &left {
            assert!(!old_current(&lp, 2, *r), "by {by}, to {to:?}: peer 2 wrote under D's {r:?} epoch from before");
        }
        lp.peers.push(stale);
        assert!(lp.deliver_sealed(3, &c).unwrap().is_empty(), "by {by}, to {to:?}: peer 1 opens the concurrent write");
        assert!(lp.deliver_sealed(3, &l).unwrap().contains(&w), "by {by}, to {to:?}: peer 1 opens the write after the lowering");
    }
}

// spec/permissions.md §3 (Lost access; No secret taken back: deriving is taking): D minted with
// M; peer 1 reads M, so reads D through M alone; peer 2 holds admin on D. Peer 2 (rotating) or
// peer 0 (a self-removal carrying no rotation) removes D's record grant, or lowers it to sync: peer 1 derives no read secret of D any more and, once it
// drops what it lost, holds none of D's content.
#[test]
fn a_mint_admins_reader_drops_the_thing_once_its_record_grant_is_lowered_spec_permissions_3() {
    for (by, to) in [(0, None), (0, Some(Role::Sync)), (2, None), (2, Some(Role::Sync))] {
        let mut lp = synced(3);
        let tids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
        let m = lp.peers[0].engine.new_actor(tids[0]).unwrap();
        let d = thing(&mut lp, 0, m);
        for t in [m, d] {
            lp.hold(t);
        }
        lp.peers[0].engine.grant(&m, &tids[1], &grant(Role::Read)).unwrap();
        lp.peers[0].engine.grant(&d, &tids[2], &grant(Role::Admin)).unwrap();
        write(&mut lp, 0, d, 1);
        lp.sync_all().unwrap();
        assert_eq!(reads(&mut lp, 1, d), Some(osis_base::Value::Int(1)), "by {by}, to {to:?}: peer 1 reads D through M");
        lp.peers[by].engine.lower(&d, &crate::flows::Lowering { holder: m, new: to.map(grant), retain: None }).unwrap();
        lp.sync_all().unwrap();
        lp.peers[1].engine.drop_lost_secrets().unwrap();
        assert_eq!(reads(&mut lp, 1, d), None, "by {by}, to {to:?}: peer 1 reads D no more");
        assert!(!lp.peers[1].engine.has_content(&d).unwrap(), "by {by}, to {to:?}: peer 1 holds D's content");
    }
}

// spec/crypto.md §4 Derived epochs (A derived role: its rotations are derived, by a rotator holding
// an established current epoch of M not blocked at it; one holding none waits), Derived and boxed
// roles (nothing differs between M and another admin): D minted with actor A, whose read epoch e1
// is blocked at peer 0 (study C2's fork: e1 does not name a removal peer 0 made). A rotation of D's
// read asked there derives nothing and rotates nothing: D's read stays derived (failed: it rotated
// random, a role derived by its history holding a random epoch boxed to A).
#[test]
fn a_derived_role_rotates_derived_or_not_at_all_spec_crypto_4() {
    use super::tests::{blocked_at, granted, newest_read, rotate_leaving_out, send_skipping};
    let read = BTreeSet::from([Role::Read]);
    let (mut lp, a, tids) = granted(3, &[(1, Role::Admin)]);
    let d = thing(&mut lp, 0, a);
    lp.hold(d);
    lp.peers[0].engine.grant(&a, &tids[2], &grant(Role::Read)).unwrap();
    rotate_leaving_out(&mut lp, 1, a, &read, &[]);
    rotate_leaving_out(&mut lp, 1, a, &read, &[]);
    let e1 = newest_read(&lp, 1, a).unwrap();
    send_skipping(&mut lp, 0, 2, &BTreeSet::new());
    lp.peers[0].engine.lower(&a, &crate::flows::Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    send_skipping(&mut lp, 1, 0, &BTreeSet::new());
    assert_eq!(newest_read(&lp, 0, a), Some(e1), "peer 0 takes e1 as newest");
    assert!(blocked_at(&mut lp, 0, a).contains(&Role::Read), "e1 does not name the removal");
    assert!(super::role_boxed(&lp.peers[0].engine.core, &d, Role::Read).is_none(), "D's read derived");
    let me = tids[0];
    lp.peers[0].engine.run(|tx| super::rotate_now(tx, me, d, &read)).unwrap();
    let e = lp.peers[0].engine.epochs(&d).unwrap();
    assert!(e.read.current().iter().all(|x| e.read.provenance(x) == Some(Provenance::Derived)), "D's read derived: {:?}", e.read.current().iter().map(|x| e.read.provenance(x)).collect::<Vec<_>>());
}

// spec/permissions.md §3 (No secret taken back: a box the node's own claim reached gives only
// while the node holds no grant on the thing of an own thing or a thing it reads, the record
// grant among them). Peer 0's node reads M, so holds D through M by its record grant: a box its own
// claim reached on D (one to M) is dropped at its next commit, as for a grantee once its grant
// applies, so D's secrets are judged by its roles (lost access once it leaves M). Failed when only
// grant writes counted: a node through M kept its claimed boxes, and every secret of D, forever.
#[test]
fn a_node_through_the_mint_admin_takes_nothing_by_its_own_claim_spec_permissions_3() {
    let mut lp = synced(1);
    let me = lp.peers[0].engine.tid();
    let m = lp.peers[0].engine.new_actor(me).unwrap();
    let d = thing(&mut lp, 0, m);
    let e = lp.peers[0].engine.epochs(&d).unwrap().read.newest_held().unwrap().0;
    lp.peers[0].engine.core.ix.claimed.insert(d, (Role::Read, e));
    write(&mut lp, 0, d, 1);
    assert!(super::claimed::gives(&lp.peers[0].engine.core, &d).is_none(), "nothing given by a claim");
    assert!(lp.peers[0].engine.core.ix.claimed.get(&d).is_none_or(|s| s.is_empty()), "the claimed box dropped");
}

// spec/permissions.md §3 (No secret taken back; Lost access): a box the node's own claim reached
// in a commit that never applies gives nothing, so it keeps nothing either: peer 1, reading actor
// D through H (D granted to H, H to peer 1) and holding a claimed box at an epoch of D it never
// takes (the commit never applies), drops D once it leaves H. Failed while any claimed box kept
// every secret of D.
#[test]
fn a_claimed_box_never_applied_keeps_nothing_spec_permissions_3() {
    let mut lp = synced(2);
    let tids: Vec<Tid> = (0..2).map(|i| lp.peers[i].engine.tid()).collect();
    let h = lp.peers[0].engine.new_actor(tids[0]).unwrap();
    let d = lp.peers[0].engine.new_actor(tids[0]).unwrap();
    for t in [h, d] {
        lp.hold(t);
    }
    lp.peers[0].engine.grant(&h, &tids[1], &grant(Role::Read)).unwrap();
    lp.peers[0].engine.grant(&d, &h, &grant(Role::Read)).unwrap();
    write(&mut lp, 0, d, 1);
    lp.sync_all().unwrap();
    assert_eq!(reads(&mut lp, 1, d), Some(osis_base::Value::Int(1)), "peer 1 reads D through H");
    lp.peers[0].engine.lower(&h, &crate::flows::Lowering { holder: tids[1], new: None, retain: None }).unwrap();
    lp.peers[1].engine.core.ix.claimed.insert(d, (Role::Read, osis_crypto::Epoch::new(99, [7; 32]).unwrap()));
    lp.sync_all().unwrap();
    assert!(super::claimed::gives(&lp.peers[1].engine.core, &d).is_some(), "the claimed box stands: peer 1 holds no grant on D");
    lp.peers[1].engine.drop_lost_secrets().unwrap();
    assert_eq!(reads(&mut lp, 1, d), None, "peer 1 reads D no more");
    assert!(!lp.peers[1].engine.has_content(&d).unwrap(), "peer 1 holds D's content");
}

// spec/permissions.md §3 (No secret taken back; Lost access): a claimed box of a commit that never
// applies keeps nothing also where it names an epoch the node took by another path: peer 1,
// holding D's read epoch through H, notes a claimed box at that very epoch (any syncer reads the
// epoch's name), then leaves H, and drops D. Failed while a claimed box kept D wherever the node
// held its epoch's secret, whoever gave it.
#[test]
fn a_claimed_box_never_applied_at_an_epoch_held_keeps_nothing_spec_permissions_3() {
    let mut lp = synced(2);
    let tids: Vec<Tid> = (0..2).map(|i| lp.peers[i].engine.tid()).collect();
    let h = lp.peers[0].engine.new_actor(tids[0]).unwrap();
    let d = lp.peers[0].engine.new_actor(tids[0]).unwrap();
    for t in [h, d] {
        lp.hold(t);
    }
    lp.peers[0].engine.grant(&h, &tids[1], &grant(Role::Read)).unwrap();
    lp.peers[0].engine.grant(&d, &h, &grant(Role::Read)).unwrap();
    write(&mut lp, 0, d, 1);
    lp.sync_all().unwrap();
    assert_eq!(reads(&mut lp, 1, d), Some(osis_base::Value::Int(1)), "peer 1 reads D through H");
    let held: Vec<osis_crypto::Epoch> = lp.peers[1].engine.core.ix.secrets.get(&d).unwrap().role(Role::Read).epochs().filter(|(_, i)| i.checked().is_some()).map(|(e, _)| *e).collect();
    assert!(!held.is_empty(), "peer 1 holds D's read epochs");
    for e in held {
        lp.peers[1].engine.core.ix.claimed.insert(d, (Role::Read, e));
    }
    lp.peers[0].engine.lower(&h, &crate::flows::Lowering { holder: tids[1], new: None, retain: None }).unwrap();
    lp.sync_all().unwrap();
    assert!(super::claimed::gives(&lp.peers[1].engine.core, &d).is_some(), "the claimed box stands: peer 1 holds no grant on D");
    lp.peers[1].engine.drop_lost_secrets().unwrap();
    assert_eq!(reads(&mut lp, 1, d), None, "peer 1 reads D no more");
    assert!(!lp.peers[1].engine.has_content(&d).unwrap(), "peer 1 holds D's content");
}

// spec/permissions.md §3 (No secret taken back; Lost access), a differential: random grant graphs
// over actors H0, H1 and D (peer 1 granted read on some H, D on some H, H1 on H0), edges removed
// and given again, and before each sync claimed boxes of commits that never apply planted at
// peer 1 on D (at epochs it holds by another path, or at none). After each sync and lost-access
// drop, peer 1 reads D and holds its content exactly when the grants give it a path to D (failed
// with a claimed box keeping D whatever its commit, and with one kept wherever its epoch's secret
// was held). Seeds: OSIS_CLAIMED_START, OSIS_CLAIMED_SEEDS (default 0..16).
#[test]
#[ignore = "property"]
fn claimed_boxes_never_applied_keep_nothing_plain_spec_permissions_3() {
    use osis_crypto::{RngCore, SeededRng};
    let replay = |s: u64| format!("OSIS_CLAIMED_START={s} OSIS_CLAIMED_SEEDS=1 cargo test -p osis-engine --lib -- --ignored --exact rotation::tests_derived::claimed_boxes_never_applied_keep_nothing_plain_spec_permissions_3");
    let seeds = osis_base::testenv::Seeds::from_env("OSIS_CLAIMED_START", "OSIS_CLAIMED_SEEDS", 0..16);
    seeds.run("rotation::tests_derived::claimed_boxes_never_applied_keep_nothing_plain_spec_permissions_3", replay, |seed| {
        let mut rng = SeededRng::from_u64(seed ^ 0x636c_6d64);
        let mut pick = |m: u64| rng.next_u64() % m;
        let mut lp = synced(2);
        let tids: Vec<Tid> = (0..2).map(|i| lp.peers[i].engine.tid()).collect();
        let hs: Vec<Tid> = (0..2).map(|_| lp.peers[0].engine.new_actor(tids[0]).unwrap()).collect();
        let d = lp.peers[0].engine.new_actor(tids[0]).unwrap();
        for t in hs.iter().chain([&d]) {
            lp.hold(*t);
        }
        // the possible edges (on, holder)
        let edges: Vec<(Tid, Tid)> = vec![(hs[0], tids[1]), (hs[1], tids[1]), (d, hs[0]), (d, hs[1]), (hs[0], hs[1])];
        let mut on: Vec<bool> = edges.iter().map(|_| pick(3) != 0).collect();
        // peer 1 reads D at first
        on[0] = true;
        on[2] = true;
        for (t, h) in edges.iter().zip(&on).filter(|x| *x.1).map(|x| x.0) {
            lp.peers[0].engine.grant(t, h, &grant(Role::Read)).unwrap();
        }
        write(&mut lp, 0, d, 1);
        lp.sync_all().unwrap();
        let reach = |on: &[bool]| {
            let mut r: BTreeSet<Tid> = BTreeSet::from([tids[1]]);
            for _ in 0..edges.len() {
                for (i, (t, h)) in edges.iter().enumerate() {
                    if on[i] && r.contains(h) {
                        r.insert(*t);
                    }
                }
            }
            r.contains(&d)
        };
        let mut script = Vec::new();
        for step in 0..5 {
            // mostly a removal, mostly of an edge to peer 1 or H1 (a cut of D's own grant to a
            // holder peer 1 still reads leaves that grant held, so the claims drop: `claimed::settle`)
            let below: Vec<usize> = (0..edges.len()).filter(|i| on[*i] && edges[*i].0 != d).collect();
            let present: Vec<usize> = if !below.is_empty() && pick(3) != 0 { below } else { (0..edges.len()).filter(|i| on[*i]).collect() };
            let i = if !present.is_empty() && pick(3) != 0 { present[pick(present.len() as u64) as usize] } else { pick(edges.len() as u64) as usize };
            let (t, h) = edges[i];
            if on[i] {
                lp.peers[0].engine.lower(&t, &crate::flows::Lowering { holder: h, new: None, retain: None }).unwrap();
            } else {
                lp.peers[0].engine.grant(&t, &h, &grant(Role::Read)).unwrap();
            }
            on[i] = !on[i];
            let mut planted = 0;
            if pick(4) != 0 {
                let core = &mut lp.peers[1].engine.core;
                let held: Vec<(Role, osis_crypto::Epoch)> = core.ix.secrets.get(&d).map(|x| osis_keys::ROLES.into_iter().flat_map(|r| x.role(r).epochs().filter(|(_, i)| i.checked().is_some()).map(move |(e, _)| (r, *e)).collect::<Vec<_>>()).collect()).unwrap_or_default();
                let fake = (Role::Read, osis_crypto::Epoch::new(99 + step, [7; 32]).unwrap());
                for b in held.into_iter().chain([fake]).filter(|_| pick(2) == 0) {
                    core.ix.claimed.insert(d, b);
                    planted += 1;
                }
            }
            script.push((edges[i], on[i], planted));
            lp.sync_all().unwrap();
            let path = reach(&on);
            lp.peers[1].engine.drop_lost_secrets().unwrap();
            let r = reads(&mut lp, 1, d);
            assert_eq!(r.is_some(), path, "seed {seed}: peer 1 reads D {r:?}, path {path} after {script:?}");
            if !path {
                assert!(!lp.peers[1].engine.has_content(&d).unwrap(), "seed {seed}: peer 1 holds D's content, no path, after {script:?}");
            }
        }
    });
}

/// The epochs of role `r` of D at which D's `secrets.0` at peer `i` boxes `h`.
fn boxed_at(lp: &mut LocalPeer, i: usize, d: Tid, h: Tid, r: Role) -> BTreeSet<osis_crypto::Epoch> {
    let s: ct::Secrets = lp.peers[i].engine.get_typed(&d, &ct::SECRETS).unwrap().unwrap_or_default();
    s.boxes.keys().filter(|k| k.holder.0 == h && k.role == r).map(|k| osis_keys::aspects::from_schema(&k.epoch).unwrap()).collect()
}

// spec/crypto.md §4 Derived epochs (Freezing: concurrent freezes fork); model freeze, control
// `E_first`. Peer 1 reads M with may-grant. M rotates at peer 0, which then grants G1 read on D;
// peer 1, not yet holding M's rotation, grants G2: two freezes at two epochs of M. Each frozen epoch
// is current at both peers, so each grantee holds a current epoch with no writer acting. Failed
// when only the first freezing commit by key order counted.
#[test]
fn concurrent_freezes_each_count_spec_crypto_4() {
    let mut lp = synced(2);
    let me = lp.peers[0].engine.tid();
    let p1 = lp.peers[1].engine.tid();
    let m = lp.peers[0].engine.new_actor(me).unwrap();
    let d = thing(&mut lp, 0, m);
    let (g1, g2) = (super::tests::sealable_actor(&mut lp, 0), super::tests::sealable_actor(&mut lp, 0));
    for t in [m, d] {
        lp.hold(t);
    }
    lp.peers[0].engine.grant(&m, &p1, &ct::Grant { may_grant: true, ..grant(Role::Read) }).unwrap();
    lp.sync_all().unwrap();
    rotate_as(&mut lp, 0, m, &BTreeSet::from([Role::Read, Role::Sync]), &[]).unwrap();
    lp.peers[0].engine.grant(&d, &g1, &grant(Role::Read)).unwrap();
    lp.peers[1].engine.grant(&d, &g2, &grant(Role::Read)).unwrap();
    lp.sync_all().unwrap();
    for r in [Role::Read, Role::Sync] {
        let (a1, a2) = (boxed_at(&mut lp, 0, d, g1, r), boxed_at(&mut lp, 0, d, g2, r));
        assert!(a1.len() == 1 && a2.len() == 1 && a1 != a2, "{r:?}: two frozen epochs");
        for i in 0..2 {
            let e = lp.peers[i].engine.epochs(&d).unwrap();
            for at in a1.iter().chain(&a2) {
                assert!(e.role(r).is_current(at), "{r:?}: each frozen epoch current at peer {i}");
            }
        }
    }
}

// spec/crypto.md §4 Established and current (a frozen epoch current as a random one), Holders
// (Closed); model freeze, control `E_record`. D's read and sync frozen by a grant to peer 1's node,
// outside M; M is un-made (closed). The frozen epochs stay current at both peers, as a random
// epoch boxed to a closed admin does. Failed when a frozen epoch was current only while D's
// record grant stood.
#[test]
fn a_frozen_epoch_stays_current_past_the_mint_admins_close_spec_crypto_4() {
    let (mut lp, m, d) = read_outside(1);
    let at: Vec<(Role, osis_crypto::Epoch)> = [Role::Read, Role::Sync].into_iter().map(|r| (r, osis_keys::aspects::from_schema(&keyset(&mut lp, 0, d, r).filter(|k| k.frozen.is_some()).unwrap().epoch).unwrap())).collect();
    lp.peers[0].engine.set_actor(&m, false).unwrap();
    lp.sync_all().unwrap();
    for i in 0..2 {
        let e = lp.peers[i].engine.epochs(&d).unwrap();
        for (r, x) in &at {
            assert!(e.role(*r).is_current(x), "{r:?}: frozen epoch current at peer {i}");
        }
    }
}

/// D minted with M (peer 0's), peer 1 holding M at `role` with may-grant, an actor H whose keys
/// both peers hold; synced.
fn may_grant_through(role: Role) -> (LocalPeer, Tid, Tid, Tid) {
    let mut lp = synced(2);
    let me = lp.peers[0].engine.tid();
    let p1 = lp.peers[1].engine.tid();
    let m = lp.peers[0].engine.new_actor(me).unwrap();
    let d = thing(&mut lp, 0, m);
    let h = super::tests::sealable_actor(&mut lp, 0);
    for t in [m, d] {
        lp.hold(t);
    }
    lp.peers[0].engine.grant(&m, &p1, &ct::Grant { may_grant: true, ..grant(role) }).unwrap();
    lp.sync_all().unwrap();
    (lp, m, d, h)
}

// spec/crypto.md §4 Derived epochs (Freezing), spec/sync-store.md §3 (Steps); model freeze,
// control `E_key`. Peer 1 holds M at sync with may-grant: it grants H sync on D, freezing D's
// sync with no step entry (it derives none; its claims are dummies, as on a random thing). Peer
// 0's later grant of read to peer 1's node at the frozen epoch puts its own step entry, under
// which its claims go. Failed when the frozen keyset had to carry a step key ("no current read
// secret held").
#[test]
fn a_sync_holder_with_may_grant_freezes_sync_spec_crypto_4() {
    let (mut lp, _, d, h) = may_grant_through(Role::Sync);
    let p1 = lp.peers[1].engine.tid();
    lp.peers[1].engine.grant(&d, &h, &grant(Role::Sync)).unwrap();
    lp.sync_all().unwrap();
    let at = osis_keys::aspects::from_schema(&keyset(&mut lp, 0, d, Role::Sync).filter(|k| k.frozen.is_some()).expect("sync frozen").epoch).unwrap();
    assert!(boxed(&mut lp, 0, d, h, Role::Sync, &at), "H boxed at the frozen epoch");
    assert!(lp.peers[0].engine.core.step_keys(&d, &at).is_empty(), "no step entry");
    lp.peers[0].engine.grant(&d, &p1, &grant(Role::Read)).unwrap();
    assert!(lp.peers[0].engine.core.step_secret(&d, &at).is_some(), "peer 0's grant puts the entry its claims go under");
}

// spec/sync-store.md §3 (Steps: a junk entry leaves only its writer's claims unfound); model
// freeze, control `E_junkkey`. Peer 1 (sync with may-grant) freezes D's sync, putting no step
// entry; a junk entry is then put there. Peer 0's grant to H at that epoch finds no entry it
// derives and puts its own, so its claims go under a real step key; both keys are listed. Failed
// when a commit's claims went only under a step key already held.
#[test]
fn a_junk_step_entry_leaves_others_claims_found_spec_sync_store_3() {
    let (mut lp, _, d, h) = may_grant_through(Role::Sync);
    let g = super::tests::sealable_actor(&mut lp, 0);
    lp.sync_all().unwrap();
    lp.peers[1].engine.grant(&d, &g, &grant(Role::Sync)).unwrap();
    lp.sync_all().unwrap();
    let at = osis_keys::aspects::from_schema(&keyset(&mut lp, 0, d, Role::Sync).filter(|k| k.frozen.is_some()).expect("sync frozen").epoch).unwrap();
    // junk: a key no secret derives, at a claim epoch peer 0 holds
    let claim = lp.peers[0].engine.epochs(&d).unwrap().read.newest_held().unwrap().0;
    let mut mu = Mutation::new();
    let k = ct::StepKey { epoch: osis_keys::aspects::to_schema(&at), key: [7; 32] };
    mu.op(d, &ct::KEYS, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Field(crate::flows::STEPS), osis_crdt::PathSeg::Key(osis_schema::Codec::to_value(&k))], op: osis_crdt::Op::Put(osis_schema::Codec::to_value(&osis_keys::aspects::to_schema(&claim))) }).unwrap();
    lp.peers[0].commit(mu).unwrap();
    assert_eq!(lp.peers[0].engine.core.step_keys(&d, &at), vec![[7; 32]], "the junk entry alone");
    assert!(lp.peers[0].engine.core.step_secret(&d, &at).is_none(), "none peer 0 derives");
    lp.peers[0].engine.grant(&d, &h, &grant(Role::Read)).unwrap();
    let ss = lp.peers[0].engine.core.step_secret(&d, &at).expect("peer 0's grant puts its own entry");
    let keys = lp.peers[0].engine.core.step_keys(&d, &at);
    assert!(keys.contains(&ss.public()) && keys.contains(&[7; 32]), "both listed");
}

/// Peer `i`'s hostile grant to `h` of read on D, freezing D's read and sync each at a made-up
/// epoch (a secret of its choosing) at its newest held epoch's n and its newest held epoch of M,
/// H boxed it and M boxed junk. The made-up epochs, by role.
fn junk_freeze(lp: &mut LocalPeer, i: usize, d: Tid, m: Tid, h: Tid) -> std::collections::BTreeMap<Role, osis_crypto::Epoch> {
    let me = lp.peers[i].engine.tid();
    let v = lp.peers[i].engine.epochs(&d).unwrap();
    let (mut fake, mut other) = (osis_keys::ActorEpochs::default(), osis_keys::ActorEpochs::default());
    let (mut frozen, mut out) = (Vec::new(), std::collections::BTreeMap::new());
    for (r, seed) in [(Role::Read, 7u8), (Role::Sync, 8)] {
        let (e, _) = v.role(r).newest_held().unwrap();
        let base = lp.peers[i].engine.epochs(&m).unwrap().role(r).newest_held().unwrap().0;
        let s = osis_crypto::Secret32::from_bytes([seed; 32]);
        let x = osis_crypto::Epoch::derive(&d, r, e.n(), &s).unwrap();
        // junk for M: a box of another epoch, keyed at x
        let s2 = osis_crypto::Secret32::from_bytes([seed + 10; 32]);
        let y = osis_crypto::Epoch::derive(&d, r, e.n(), &s2).unwrap();
        for (view, at, s) in [(&mut fake, x, s), (&mut other, y, s2)] {
            view.role_mut(r).set_secret(at, s);
            view.role_mut(r).set_established(at, Provenance::Fixed);
        }
        frozen.push(osis_keys::Freeze { role: r, epoch: x, base });
        out.insert(r, x);
    }
    let sealed = |lp: &mut LocalPeer, t: Tid| match lp.peers[i].engine.run(|tx| super::members::sealed_granted(tx, &me, &d, &t, Role::Read)).unwrap() {
        super::members::Sealed::Boxed(r) => r,
        super::members::Sealed::Out => panic!("no keyset to seal to"),
    };
    let (rh, rm) = (sealed(lp, h), sealed(lp, m));
    let mut rng = osis_crypto::SeededRng::from_u64(9);
    let (mut w, k) = osis_keys::freeze(&d, &fake, &osis_keys::HistoryBoxes::new(), &[rh], &frozen, &mut rng).unwrap().unwrap();
    let junk = osis_keys::box_holder(&d, &other, &osis_keys::HistoryBoxes::new(), &rm, &BTreeSet::from([Role::Read, Role::Sync]), &mut rng).unwrap().unwrap();
    w.boxes.extend(junk.boxes.into_iter().map(|(mut key, b)| {
        key.epoch = osis_keys::aspects::to_schema(&out[&key.role]);
        (key, b)
    }));
    let mut mu = Mutation::new();
    crate::flows::put_grant(&mut mu, d, h, &grant(Role::Read)).unwrap();
    crate::flows::put_secrets(&mut mu, d, &w, true).unwrap();
    crate::flows::put_keysets(&mut mu, d, &k).unwrap();
    lp.peers[i].engine.commit_hostile(mu).unwrap().unwrap();
    lp.sync_all().unwrap();
    out
}

// spec/crypto.md §4 Derived epochs (Freezing: a node holding a frozen keyset's epoch of M derives
// the frozen epoch, whatever the keyset names); model freeze, control `E_box`. Peer 1, a reader
// of M with may-grant, freezes D's read and sync at epochs of its own choosing, boxing M junk.
// Each made-up epoch counts at both peers (judged by its commit), and both, through M, still hold
// a current epoch of each: the derivation at the keyset's epoch of M, frozen there, named by no
// frozen keyset. Failed when the frozen epoch through M was only what its box to M carried.
#[test]
fn a_junk_freeze_leaves_the_mint_admins_side_a_current_epoch_spec_crypto_4() {
    let (mut lp, m, d, h) = may_grant_through(Role::Read);
    let junk = junk_freeze(&mut lp, 1, d, m, h);
    for i in 0..2 {
        let v = lp.peers[i].engine.epochs(&d).unwrap();
        for (r, x) in &junk {
            assert!(v.role(*r).is_current(x), "{r:?}: the made-up epoch current at peer {i}");
            // (peer 0 holds H's keys, so the made-up secret too)
            assert!(v.role(*r).current().iter().any(|e| v.role(*r).get(e).is_some_and(|x| x.unkeyed && x.secret.is_some())), "{r:?}: peer {i} holds the derivation, current, unkeyed");
        }
    }
}

// spec/crypto.md §4 Derived epochs (Freezing: a grant boxing a derived epoch no frozen keyset
// names writes one); model freeze, control `E_refreeze`. After peer 1's junk freeze, its own grant
// of read to G (it may not rotate D) freezes the derivation it holds: G is boxed there and the
// grant writes its frozen keyset, so G's node can establish it. Failed when only a grant making
// the role boxed froze (the grant found no epoch to box).
#[test]
fn a_grant_after_a_junk_freeze_writes_the_frozen_keyset_spec_crypto_4() {
    let (mut lp, m, d, h) = may_grant_through(Role::Read);
    let g = super::tests::sealable_actor(&mut lp, 0);
    lp.sync_all().unwrap();
    junk_freeze(&mut lp, 1, d, m, h);
    let held = lp.peers[1].engine.epochs(&d).unwrap().read.newest_held().unwrap().0;
    lp.peers[1].engine.grant(&d, &g, &grant(Role::Read)).unwrap();
    let ks = keyset(&mut lp, 1, d, Role::Read).filter(|k| k.frozen.is_some()).expect("a frozen read keyset");
    assert_eq!(osis_keys::aspects::from_schema(&ks.epoch).unwrap(), held, "naming the derivation");
    assert!(boxed(&mut lp, 1, d, g, Role::Read, &held), "G boxed there");
}

// spec/crypto.md §4 Encrypting under (a frozen epoch no frozen keyset names is due a rotation),
// Derived epochs (Freezing: judged boxed to M at its epoch of M). After peer 1's junk freeze, M's
// rotation leaves peer 1's unkeyed derivation blocked (it has no box to M to go stale), and peer
// 0, which may rotate D, rotates it random before it writes, though the made-up epoch's junk box
// to M makes nothing else due. Failed without each rule.
#[test]
fn a_junk_freezes_derivation_is_rotated_away_spec_crypto_4() {
    let (mut lp, m, d, h) = may_grant_through(Role::Read);
    let junk = junk_freeze(&mut lp, 1, d, m, h);
    write(&mut lp, 0, d, 1);
    let ks = keyset(&mut lp, 0, d, Role::Read).unwrap();
    assert!(ks.frozen.is_none(), "D's read rotated random before the write");
    assert!(!lp.peers[0].engine.epochs(&d).unwrap().read.is_current(&junk[&Role::Read]), "superseding the made-up epoch");

    let (mut lp, m, d, h) = may_grant_through(Role::Read);
    junk_freeze(&mut lp, 1, d, m, h);
    rotate_as(&mut lp, 0, m, &BTreeSet::from([Role::Read, Role::Sync]), &[]).unwrap();
    lp.sync_all().unwrap();
    let p1 = lp.peers[1].engine.tid();
    assert!(lp.peers[1].engine.run(|tx| super::blocked_roles(tx, &p1, &d)).unwrap().contains(&Role::Read), "peer 1's derivation blocked");
}

// spec/crypto.md §4 Derived epochs (Freezing: a freeze arriving after a random rotation is
// superseded on arrival); model freeze. D's read and sync go random (peer 0 rotates them); then
// peer 1, a reader of M with may-grant and of D, writes a junk freeze with its grant to H. On a
// random thing a reader makes no epoch: the made-up epochs must not be current at either peer.
#[test]
fn a_junk_freeze_after_a_random_rotation_gives_nothing_spec_crypto_4() {
    let (mut lp, m, d, h) = may_grant_through(Role::Read);
    let p1 = lp.peers[1].engine.tid();
    lp.peers[0].engine.grant(&d, &p1, &grant(Role::Read)).unwrap();
    rotate_as(&mut lp, 0, d, &BTreeSet::from([Role::Read, Role::Sync]), &[]).unwrap();
    lp.sync_all().unwrap();
    assert!(!derived_current(&lp, 1, d, Role::Read), "D's read random");
    let junk = junk_freeze(&mut lp, 1, d, m, h);
    for i in 0..2 {
        let v = lp.peers[i].engine.epochs(&d).unwrap();
        for (r, x) in &junk {
            assert!(!v.role(*r).is_current(x), "{r:?}: the made-up epoch current at peer {i}");
        }
    }
}

// spec/crypto.md §4 Encrypting under (a junk keyset's own epoch is due a rotation where the node
// derives at its epoch of M), Derived epochs (Freezing); model freeze (`Due`: a writer through M
// rotates a current epoch it does not hold). D frozen by peer 0's grant to G; then peer 1 junk-
// freezes with its grant to H, whose keys peer 0 lacks. Peer 0, which may rotate D, rotates before
// it writes, superseding the made-up epochs at both peers. Failed with the junk epoch due nothing
// (current at every node until some other rotation was due).
#[test]
fn a_junk_freeze_after_an_honest_one_is_rotated_away_spec_crypto_4() {
    let (mut lp, m, d, _) = may_grant_through(Role::Read);
    let g = super::tests::sealable_actor(&mut lp, 0);
    let h = super::tests::sealable_actor(&mut lp, 1);
    lp.sync_all().unwrap();
    lp.peers[0].engine.grant(&d, &g, &grant(Role::Read)).unwrap();
    lp.sync_all().unwrap();
    let junk = junk_freeze(&mut lp, 1, d, m, h);
    for (r, x) in &junk {
        assert!(lp.peers[0].engine.epochs(&d).unwrap().role(*r).reading_secret(x).is_none(), "{r:?}: peer 0 holds no made-up secret");
    }
    write(&mut lp, 0, d, 5);
    lp.sync_all().unwrap();
    assert!(keyset(&mut lp, 0, d, Role::Read).is_some_and(|k| k.frozen.is_none()), "D's read rotated random before the write");
    for i in 0..2 {
        let v = lp.peers[i].engine.epochs(&d).unwrap();
        for (r, x) in &junk {
            assert!(!v.role(*r).is_current(x), "{r:?}: the made-up epoch current at peer {i}");
        }
    }
    assert_eq!(reads(&mut lp, 1, d), Some(osis_base::Value::Int(5)), "peer 1 reads the write");
}

// spec/crypto.md §4 Derived epochs (Freezing), spec/permissions.md (Same thing, other cost); model
// freeze, controls `E_box`, `E_first`. A differential: one random script on D derived (unshared)
// and on D random (boxed to M from a first grant and rotation): peer 0 (M's admin) and peer 1 (M's
// reader with may-grant) grant read to fresh actors, peer 1 also freezes junk to actors only it
// holds, M rotates, peer 0 writes, with syncs between at random. After each step's sync, in both
// worlds, both peers hold a current read and sync epoch of D and peer 1 reads the last write; an
// honest grantee granted before any junk freeze and boxed at a current read epoch on the random D
// is so on the derived one. Failed when a node through
// M held the frozen epoch its box carried (a junk freeze left it nothing current): about one seed
// in ten, the `a_junk_freeze_*` examples at every gate. Seeds: OSIS_FREEZE_START,
// OSIS_FREEZE_SEEDS (default 0..8).
#[test]
#[ignore = "property"]
fn a_derived_thing_freezes_as_a_random_one_plain_spec_crypto_4() {
    use osis_crypto::{RngCore, SeededRng};
    let replay = |s: u64| format!("OSIS_FREEZE_START={s} OSIS_FREEZE_SEEDS=1 cargo test -p osis-engine --lib -- --ignored --exact rotation::tests_derived::a_derived_thing_freezes_as_a_random_one_plain_spec_crypto_4");
    let seeds = osis_base::testenv::Seeds::from_env("OSIS_FREEZE_START", "OSIS_FREEZE_SEEDS", 0..8);
    seeds.run("rotation::tests_derived::a_derived_thing_freezes_as_a_random_one_plain_spec_crypto_4", replay, |seed| {
        let mut rng = SeededRng::from_u64(seed ^ 0x6672_7a65);
        let script: Vec<Vec<(u64, bool)>> = (0..4).map(|_| (0..1 + rng.next_u64() % 3).map(|_| (rng.next_u64() % 5, rng.next_u64().is_multiple_of(2))).collect()).collect();
        let worlds: Vec<Vec<Vec<bool>>> = [false, true].into_iter().map(|rnd| {
            let (mut lp, m, d, x0) = may_grant_through(Role::Read);
            let honest: Vec<Tid> = (0..6).map(|_| super::tests::sealable_actor(&mut lp, 0)).collect();
            let hostile: Vec<Tid> = (0..4).map(|_| super::tests::sealable_actor(&mut lp, 1)).collect();
            if rnd {
                lp.peers[0].engine.grant(&d, &x0, &grant(Role::Read)).unwrap();
                rotate_as(&mut lp, 0, d, &BTreeSet::from([Role::Read, Role::Sync]), &[]).unwrap();
            }
            lp.sync_all().unwrap();
            assert_eq!(derived_current(&lp, 0, d, Role::Read), !rnd, "seed {seed}: the world");
            let (mut granted, mut hi, mut ji, mut last) = (Vec::new(), 0, 0, None);
            let mut out = Vec::new();
            for (s, ops) in script.iter().enumerate() {
                for (op, sync) in ops {
                    match op {
                        0 | 1 if hi < honest.len() => {
                            lp.peers[*op as usize].engine.grant(&d, &honest[hi], &grant(Role::Read)).unwrap();
                            // after a junk freeze, the rotation it costs a writer through M may
                            // strand a grantee boxed concurrently until a re-seal (issue
                            // junk-freeze-costs-a-rotation)
                            if ji == 0 {
                                granted.push(honest[hi]);
                            }
                            hi += 1;
                        }
                        2 if ji < hostile.len() => {
                            junk_freeze(&mut lp, 1, d, m, hostile[ji]);
                            ji += 1;
                        }
                        3 => {
                            rotate_as(&mut lp, 0, m, &BTreeSet::from([Role::Read, Role::Sync]), &[]).unwrap();
                        }
                        4 => {
                            let v = last.as_ref().map_or(1, |x| if let osis_base::Value::Int(n) = x { n + 1 } else { 1 });
                            write(&mut lp, 0, d, v);
                            last = Some(osis_base::Value::Int(v));
                        }
                        _ => {}
                    }
                    if *sync {
                        lp.sync_all().unwrap();
                    }
                }
                lp.sync_all().unwrap();
                let at = format!("seed {seed}, rnd {rnd}, step {s} of {script:?}");
                for i in 0..2 {
                    let v = lp.peers[i].engine.epochs(&d).unwrap();
                    for r in [Role::Read, Role::Sync] {
                        assert!(v.role(r).newest_held().is_some(), "{at}: peer {i} holds no current {r:?} epoch");
                    }
                }
                if last.is_some() {
                    assert_eq!(reads(&mut lp, 1, d), last, "{at}: peer 1 reads the last write");
                }
                let current = lp.peers[0].engine.epochs(&d).unwrap().read.current();
                out.push(granted.iter().map(|g| boxed_at(&mut lp, 0, d, *g, Role::Read).iter().any(|e| current.contains(e))).collect());
            }
            out
        }).collect();
        // a random D pays a rotation where M's rotation made its box to M stale, stranding a
        // grantee boxed concurrently until a re-seal; a derived D never strands more
        let (der, rnd) = (worlds[0].concat(), worlds[1].concat());
        assert!(der.iter().zip(&rnd).all(|(d, r)| *d || !*r), "seed {seed}: a grantee holding a current epoch on a random D, none on a derived one: {der:?} vs {rnd:?}, over {script:?}");
    });
}

/// D minted with M, peer 0 M's admin and peer 1 an admin of it, X an actor of peer 2: (M, D, X,
/// the peers' tids). Built once per process, a copy each call.
fn void_grant_world() -> (LocalPeer, (Tid, Tid, Tid, Vec<Tid>)) {
    LocalPeer::cached("rotation::tests_derived::void_grant", || {
        let mut lp = synced(3);
        let tids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
        let m = lp.peers[0].engine.new_actor(tids[0]).unwrap();
        let d = thing(&mut lp, 0, m);
        for t in [m, d] {
            lp.hold(t);
        }
        lp.peers[0].engine.grant(&m, &tids[1], &grant(Role::Admin)).unwrap();
        let x = super::tests::sealable_actor(&mut lp, 2);
        lp.sync_all().unwrap();
        (lp, (m, d, x, tids))
    })
}

// spec/crypto.md §4 Derived and boxed roles (a box or a rotation makes the role boxed, whatever
// became of the grant); model rotboxed `S_box`, controls `E_grant`, `E_rot`. D minted with M;
// peers 0 and 1 admins of M, so of D. Peer 1 grants X read on D, without history (a cut: a random
// read rotation boxing X and M) or with it (a freeze: X and M boxed at the derived epoch);
// concurrently peer 0 lowers peer 1 to writer on M. The grant is void (it needs admin), its boxes and cut valid (they need write).
// Once settled no current read epoch of D boxes the grantee, at either peer. Failed with the role
// boxed by grants alone: read stayed derived, the cut or the derived epoch current and boxed to
// the grantee, nothing due; with rotations counted but not boxes, for the freeze.
#[test]
fn a_void_grants_grantee_is_rotated_out_spec_crypto_4() {
    use crate::flows::grants::History;
    for history in [History::None, History::All] {
        let (mut lp, (m, d, to, tids)) = void_grant_world();
        let at = format!("{history:?}");
        lp.peers[1].engine.grant_with(&d, &to, &grant(Role::Read), history).unwrap();
        lp.peers[0].engine.lower(&m, &crate::flows::Lowering { holder: tids[1], new: Some(grant(Role::Write)), retain: None }).unwrap();
        lp.sync_all().unwrap();
        for _ in 0..2 {
            for i in 0..2 {
                lp.peers[i].engine.ensure_rotated(&d).unwrap();
            }
            lp.sync_all().unwrap();
        }
        for i in 0..2 {
            assert!(!lp.peers[i].engine.core.key_holders(&d).iter().any(|(h, _)| *h == to), "{at}: peer {i}: the grant void");
            let current = lp.peers[i].engine.epochs(&d).unwrap().read.current();
            assert!(!current.is_empty(), "{at}: peer {i}: a current read epoch");
            assert!(current.iter().all(|e| !boxed(&mut lp, i, d, to, Role::Read, e)), "{at}: peer {i}: a current read epoch of D boxes the grantee");
        }
    }
}

// spec/crypto.md §4 Derived and boxed roles (a rotation makes the role boxed, boxing nobody too);
// model rotboxed. D minted with M; peer 0 admin of M, peer 1 writer of M. Peer 1 rotates D's read
// leaving M out: the rotation boxes nobody, and peer 1 alone holds the new epoch. Peer 0 removes
// peer 1 from M, then rotates what is due on D: no current read epoch of D is peer 1's. Failed with
// only boxes counted: read stayed derived, peer 1's epoch current (it supersedes every derived
// one), nothing due.
#[test]
fn a_rotation_boxing_nobody_makes_the_role_boxed_spec_crypto_4() {
    let mut lp = synced(2);
    let tids: Vec<Tid> = (0..2).map(|i| lp.peers[i].engine.tid()).collect();
    let m = lp.peers[0].engine.new_actor(tids[0]).unwrap();
    let d = thing(&mut lp, 0, m);
    for t in [m, d] {
        lp.hold(t);
    }
    lp.peers[0].engine.grant(&m, &tids[1], &grant(Role::Write)).unwrap();
    lp.sync_all().unwrap();
    let mine = lp.peers[1].engine.run(|tx| {
        tx.random.push(d);
        let held = tx.core.epochs(&d).unwrap();
        let holders = super::recipients(tx, &tx.core.tid(), &d, &[(m, None)])?;
        let mut mu = Mutation::new();
        let r = super::rotation_into(tx, &mut mu, d, &BTreeSet::from([Role::Read]), &held, &holders, super::Departs::No)?;
        crate::engine::Engine::commit_tx(tx, mu)?;
        super::record(tx, d, &r)?;
        Ok(r.rotated.iter().map(|x| x.epoch).collect::<Vec<_>>())
    }).unwrap();
    lp.sync_all().unwrap();
    lp.peers[0].engine.lower(&m, &crate::flows::Lowering { holder: tids[1], new: None, retain: None }).unwrap();
    lp.peers[0].engine.ensure_rotated(&d).unwrap();
    let current = lp.peers[0].engine.epochs(&d).unwrap().read.current();
    assert!(!current.is_empty(), "a current read epoch");
    assert!(!current.iter().any(|e| mine.contains(e)), "peer 1's read epoch current");
}

// spec/crypto.md §4 Derived and boxed roles (a box or a rotation makes the role boxed), Departures
// (a box departure); model rotboxed. A differential against the key holders: D minted with M,
// peers 0 and 1 admins of M. A random script: peer 0 lowers peer 1 to writer on M once; peer 1
// grants fresh actors read on D, with history or without; peer 0 grants one, rotates M; peer 0
// or 1 writes D; syncs between at random, so grants run concurrent with the lowering. Once synced and
// settled (due rotations and re-seals), at peers 0 and 1, a read epoch is current and none boxes a
// granted actor that holds no read on D. Failed with the role boxed by grants alone (a void
// grant's grantee kept the cut or the derived epoch). Seeds: OSIS_VOIDGRANT_START,
// OSIS_VOIDGRANT_SEEDS (default 0..100).
#[test]
#[ignore = "property"]
fn void_grants_leave_their_grantees_nothing_plain_spec_crypto_4() {
    use osis_crypto::{RngCore, SeededRng};
    let name = "rotation::tests_derived::void_grants_leave_their_grantees_nothing_plain_spec_crypto_4";
    let replay = |s: u64| format!("OSIS_VOIDGRANT_START={s} OSIS_VOIDGRANT_SEEDS=1 cargo test -p osis-engine --lib -- --ignored --exact {name}");
    let seeds = osis_base::testenv::Seeds::from_env("OSIS_VOIDGRANT_START", "OSIS_VOIDGRANT_SEEDS", osis_base::testenv::large(0..100));
    seeds.run(name, replay, |seed| {
        let mut rng = SeededRng::from_u64(seed ^ 0x766f_6964);
        let (mut lp, (m, d, _, tids)) = void_grant_world();
        let actors: Vec<Tid> = (0..4).map(|_| super::tests::sealable_actor(&mut lp, 2)).collect();
        lp.sync_all().unwrap();
        let mut script = Vec::new();
        let mut next = 0;
        // the lowering once, at a random step; peer 1's grants weighted up
        let len = 2 + rng.next_u64() % 5;
        let lower_at = rng.next_u64() % len;
        for step in 0..len {
            let op = if step == lower_at { 3 } else { [0, 1, 0, 1, 2, 4, 5, 6][(rng.next_u64() % 8) as usize] };
            let sync = rng.next_u64().is_multiple_of(3);
            script.push((op, sync));
            match op {
                0..=2 if next < actors.len() => {
                    let (by, history) = match op {
                        0 => (1, crate::flows::grants::History::None),
                        1 => (1, crate::flows::grants::History::All),
                        _ => (0, crate::flows::grants::History::All),
                    };
                    // refused once the granter knows it holds admin no more
                    let _ = lp.peers[by].engine.grant_with(&d, &actors[next], &grant(Role::Read), history);
                    next += 1;
                }
                3 => {
                    lp.peers[0].engine.lower(&m, &crate::flows::Lowering { holder: tids[1], new: Some(grant(Role::Write)), retain: None }).unwrap();
                }
                4 => {
                    rotate_as(&mut lp, 0, m, &BTreeSet::from([Role::Read, Role::Sync]), &[]).unwrap();
                }
                5 | 6 => {
                    let i = (op - 5) as usize;
                    lp.role_duties(i).unwrap();
                    let mut w = Mutation::new();
                    w.set(d, &osis_base::Ak::new(REG).unwrap(), &osis_base::Value::Int(script.len() as i64)).unwrap();
                    assert!(lp.peers[i].commit(w).unwrap().is_some(), "seed {seed}, {script:?}: peer {i} writes nothing");
                }
                _ => {}
            }
            if sync {
                lp.sync_all().unwrap();
            }
        }
        lp.sync_all().unwrap();
        for _ in 0..3 {
            for i in 0..2 {
                lp.peers[i].engine.ensure_rotated(&d).unwrap();
                lp.peers[i].engine.reseal_after_pass(&d).unwrap();
            }
            lp.sync_all().unwrap();
        }
        let at = format!("seed {seed}, {script:?}");
        for i in 0..2 {
            let holders: Vec<Tid> = lp.peers[i].engine.core.key_holders(&d).iter().map(|(h, _)| *h).collect();
            let current = lp.peers[i].engine.epochs(&d).unwrap().read.current();
            assert!(!current.is_empty(), "{at}: peer {i} has no current read epoch");
            for a in actors.iter().filter(|a| !holders.contains(a)) {
                assert!(!current.iter().any(|e| boxed(&mut lp, i, d, *a, Role::Read, e)), "{at}: peer {i}: a current read epoch boxes {a:?}, holding no read");
            }
        }
    });
}

// spec/crypto.md §4 Derived and boxed roles (a box at an epoch of r, the public's included,
// makes r boxed). D minted with M; peer 0 admin of M, peer 1 writer of M. Peer 1 boxes D's
// current derived read epoch to the public alone, in the open form: valid (it needs write), no
// grant. At peer 0 read is boxed, and once it rotates what is due that epoch is current no more.
// Failed with open-form boxes left out of the rule: read stayed derived, the public's epoch
// current, nothing due.
#[test]
fn an_open_box_makes_the_role_boxed_spec_crypto_4() {
    let mut lp = synced(2);
    let tids: Vec<Tid> = (0..2).map(|i| lp.peers[i].engine.tid()).collect();
    let m = lp.peers[0].engine.new_actor(tids[0]).unwrap();
    let d = thing(&mut lp, 0, m);
    for t in [m, d] {
        lp.hold(t);
    }
    lp.peers[0].engine.grant(&m, &tids[1], &grant(Role::Write)).unwrap();
    lp.sync_all().unwrap();
    let e = lp.peers[1].engine.run(|tx| {
        let held = tx.core.epochs(&d).unwrap();
        let (e, base) = held.read.newest_held().and_then(|(e, _)| Some((e, held.read.get(&e)?.derived?))).unwrap();
        let rcpt = osis_keys::Recipient::public(Role::Read, 0);
        let freeze = osis_keys::Freeze { role: Role::Read, epoch: e, base };
        let (w, _) = osis_keys::freeze(&d, &held, &Default::default(), &[rcpt], &[freeze], &mut *tx.rng).unwrap().unwrap();
        let mut mu = Mutation::new();
        crate::flows::put_secrets(&mut mu, d, &w, false)?;
        crate::engine::Engine::commit_tx(tx, mu)?;
        Ok(e)
    }).unwrap();
    lp.sync_all().unwrap();
    assert!(boxed(&mut lp, 0, d, Tid::PUBLIC, Role::Read, &e), "the open box held");
    assert!(lp.peers[0].engine.run(|tx| Ok(super::role_boxed(tx.core, &d, Role::Read))).unwrap().is_some(), "read boxed");
    lp.peers[0].engine.ensure_rotated(&d).unwrap();
    let current = lp.peers[0].engine.epochs(&d).unwrap().read.current();
    assert!(!current.is_empty() && !current.contains(&e), "the public's epoch current: {current:?}");
}
