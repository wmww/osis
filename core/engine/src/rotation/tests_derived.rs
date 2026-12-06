//! Derived epochs in the engine (spec/crypto.md §4 Derived epochs; model core/test/tla/depjoint):
//! a rotation with nothing outside the mint admin derives; a write grant outside it rotates the
//! derived write epoch random, so no derived write epoch reaches the grantee (`E_recon`), while a
//! derived admin epoch is boxed to it; a random rotation seals the mint admin symmetrically; a
//! salt rotation is wrapped under no epoch of its own salt; only actors hold roles, by a grant or
//! as mint admin.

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

// spec/crypto.md §4 Derived epochs (May derive, Boxed): D minted with actor M, M with the node. A
// rotation of D's write with every holder through M derives it (a salt rotation); granting an
// actor H outside M write rotates D's write random first, so H is boxed at no derived write epoch
// and D's random write epoch is boxed to M.
#[test]
fn a_write_grant_outside_the_mint_admin_boxes_no_derived_write_epoch_spec_crypto_4() {
    let mut lp = synced(1);
    let me = lp.peers[0].engine.tid();
    let m = lp.peers[0].engine.new_actor(me).unwrap();
    let d = thing(&mut lp, 0, m);
    let h = thing(&mut lp, 0, me);
    lp.peers[0].engine.set_actor(&h, true).unwrap();
    rotate_as(&mut lp, 0, d, &BTreeSet::from([Role::Write]), &[]).unwrap();
    assert!(derived_current(&lp, 0, d, Role::Write), "derived with nothing outside M");
    let keys: ct::Keys = lp.peers[0].engine.get_typed(&d, &ct::KEYS).unwrap().unwrap();
    assert!(keys.write.as_ref().is_some_and(|ks| ks.salt.is_some() && ks.kem_key.is_none()), "a salt rotation, no KEM key");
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

// spec/crypto.md §3 Actors, §4 Holders (Destroyed): a mint admin made no actor holds nothing for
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

// spec/crypto.md §5 Who wraps under what (Exception): a salt rotation of D is wrapped under the
// epoch it supersedes, never one of its own salt: the salt derives an epoch at each epoch of M,
// the older ones superseded at once, but only the commit tells the salt. One of those ties the
// superseded epoch's n half the time; ten rotations.
#[test]
fn a_salt_rotation_is_wrapped_under_no_epoch_of_its_salt_spec_crypto_5() {
    let mut lp = synced(1);
    let me = lp.peers[0].engine.tid();
    let m = lp.peers[0].engine.new_actor(me).unwrap();
    let d = thing(&mut lp, 0, m);
    // two epochs of M held
    rotate_as(&mut lp, 0, m, &BTreeSet::from([Role::Sync, Role::Read]), &[]).unwrap();
    for _ in 0..10 {
        let new = rotate_as(&mut lp, 0, d, &BTreeSet::from([Role::Sync, Role::Read]), &[]).unwrap();
        let e = &mut lp.peers[0].engine;
        let view = e.epochs(&d).unwrap();
        let c = e.commit_ids().into_iter().filter(|c| e.header(c).is_some_and(|h| h.kind.is_role() && h.aspects.iter().any(|a| a.tid == d))).max_by_key(|c| e.header(c).unwrap().ts).unwrap();
        let parts: Vec<usize> = (0..e.header(&c).unwrap().aspects.len()).collect();
        let wrap = e.wrap_secret(&d, Some((&c, &parts))).unwrap().expect("wrapped");
        // the wrap goes under a sync roles secret (the commit carries role parts) or a read secret
        let opens = |x: &osis_crypto::Epoch| view.sync.checked_roles(x).as_ref() == Some(&wrap) || view.read.secret(x).is_some_and(|s| *s.secret() == wrap);
        assert!(view.sync.epochs().chain(view.read.epochs()).any(|(x, _)| opens(x)), "wrapped under an epoch of D");
        for (r, n) in [Role::Sync, Role::Read].into_iter().zip(new) {
            let salt = view.role(r).get(&n).and_then(|i| i.derived).expect("a salt rotation").salt;
            for (x, _) in view.role(r).epochs().filter(|(_, i)| i.derived.is_some_and(|dd| dd.salt == salt)) {
                assert!(!opens(x), "wrapped under {x:?} of its own salt");
            }
        }
    }
}

// spec/crypto.md §4 Derived epochs (Boxed): the mint admin derives D's derived epochs and
// is boxed none of them, by a rotation or a re-seal: D nothing shared, M rotated, the re-seal
// trigger finds nobody to box on D.
#[test]
fn the_mint_admin_is_re_sealed_no_derived_epoch_spec_crypto_4() {
    let mut lp = synced(1);
    let me = lp.peers[0].engine.tid();
    let m = lp.peers[0].engine.new_actor(me).unwrap();
    let d = thing(&mut lp, 0, m);
    rotate_as(&mut lp, 0, d, &BTreeSet::from([Role::Read]), &[]).unwrap();
    rotate_as(&mut lp, 0, m, &BTreeSet::from([Role::Read]), &[]).unwrap();
    assert!(lp.peers[0].engine.reseal_after_pass(&d).unwrap().commits.is_empty(), "nothing re-sealed on D");
}

// spec/crypto.md §4 Derived epochs (Boxed; model depjoint `NoMLeak`): peer 0 derives D's write
// while peer 1, concurrently, grants H outside M write (rotating it random). Both current once
// joined, the derived one is boxed to H by no re-seal: its additive write key gives M's scalar.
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
    rotate_as(&mut lp, 0, d, &BTreeSet::from([Role::Write]), &[]).unwrap();
    lp.peers[1].engine.grant(&d, &h, &grant(Role::Write)).unwrap();
    lp.sync_all().unwrap();
    assert!(derived_current(&lp, 0, d, Role::Write), "the derived write epoch stays current beside the random one");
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

// spec/crypto.md §4 Derived epochs (May derive, Boxed): a derived admin epoch has no additive key,
// so a grant boxes it outside M as read and sync: granting H outside M admin rotates D's derived
// write random but keeps D's derived admin epoch, boxing H at it; a later admin rotation, H an
// admin outside M, is random and boxes H.
#[test]
fn an_admin_grant_outside_the_mint_admin_boxes_the_derived_admin_epoch_spec_crypto_4() {
    let mut lp = synced(1);
    let me = lp.peers[0].engine.tid();
    let m = lp.peers[0].engine.new_actor(me).unwrap();
    let d = thing(&mut lp, 0, m);
    let h = thing(&mut lp, 0, me);
    lp.peers[0].engine.set_actor(&h, true).unwrap();
    rotate_as(&mut lp, 0, d, &BTreeSet::from([Role::Write, Role::Admin]), &[]).unwrap();
    assert!(derived_current(&lp, 0, d, Role::Write) && derived_current(&lp, 0, d, Role::Admin), "derived with nothing outside M");
    lp.peers[0].engine.grant(&d, &h, &grant(Role::Admin)).unwrap();
    assert!(!derived_current(&lp, 0, d, Role::Write), "write rotated random before the grant");
    let boxed = |lp: &mut LocalPeer, derived: bool, why: &str| {
        let e = lp.peers[0].engine.epochs(&d).unwrap();
        let s: ct::Secrets = lp.peers[0].engine.get_typed(&d, &ct::SECRETS).unwrap().unwrap();
        let admin = e.role(Role::Admin).current();
        assert!(admin.iter().all(|x| (e.role(Role::Admin).provenance(x) == Some(Provenance::Derived)) == derived), "admin derived {derived} ({why})");
        for x in admin {
            assert!(s.boxes.keys().any(|k| k.holder == osis_base::Weak(h) && k.role == Role::Admin && osis_keys::aspects::from_schema(&k.epoch).ok() == Some(x)), "H boxed at D's admin epoch ({why})");
        }
    };
    boxed(&mut lp, true, "kept by the grant");
    // with H an admin outside M, a rotation of admin is random and boxes H
    rotate_as(&mut lp, 0, d, &BTreeSet::from([Role::Admin]), &[]).unwrap();
    boxed(&mut lp, false, "rotated");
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

/// D's current derived sync epoch at peer 0, with its step key as peer 0 derives it.
fn derived_step(lp: &mut LocalPeer, d: Tid) -> (osis_crypto::Epoch, [u8; 32]) {
    let e = lp.peers[0].engine.epochs(&d).unwrap();
    let at = e.sync.current().into_iter().find(|x| e.sync.provenance(x) == Some(Provenance::Derived)).expect("a derived sync epoch");
    let key = lp.peers[0].engine.core.step_secret(&d, &at).expect("a reader derives it").public();
    (at, key)
}

/// The `steps` entries of D's `keys.0` at peer `i`: per epoch, the step key.
fn steps_at(lp: &mut LocalPeer, i: usize, d: Tid) -> std::collections::BTreeMap<osis_crypto::Epoch, [u8; 32]> {
    let k: ct::Keys = lp.peers[i].engine.get_typed(&d, &ct::KEYS).unwrap().unwrap_or_default();
    k.steps.iter().map(|(e, k)| (osis_keys::aspects::from_schema(e).unwrap(), k.key)).collect()
}

/// Peer `i`'s head of D.
fn head(lp: &mut LocalPeer, i: usize, d: Tid) -> osis_blob::Head {
    lp.peers[i].engine.run(|tx| crate::per_unit::actors::head_of(tx, &d)).unwrap()
}

// spec/crypto.md §3 (`keys.0`), §4 Derived epochs (Published), spec/sync-store.md §3 (Step key),
// spec/permissions.md §3 (A `keys.0` delta writing `steps` and `derived` entries alone): the
// grant of sync on D to peer 1's node, outside M, publishes D's derived sync epoch: its step key
// in `steps`. Peer 1, holding no read secret of D, computes no step secret, takes the entry valid
// and lists that key in its head, as peer 0 does.
#[test]
fn a_grant_outside_the_mint_admin_publishes_the_derived_sync_epochs_step_key_spec_crypto_4() {
    let (mut lp, _, d) = store_outside(2);
    let (at, key) = derived_step(&mut lp, d);
    assert_eq!(steps_at(&mut lp, 0, d), [(at, key)].into(), "the grant publishes the derived sync epoch's step key");
    assert_eq!(steps_at(&mut lp, 1, d), [(at, key)].into(), "taken valid at peer 1");
    assert!(lp.peers[1].engine.core.step_secret(&d, &at).is_none(), "peer 1 computes no step secret");
    assert!(head(&mut lp, 1, d).step_keys().any(|k| *k == key), "peer 1's head lists the step key");
    assert!(head(&mut lp, 0, d).step_keys().any(|k| *k == key), "peer 0's head lists the step key");
}

// spec/crypto.md §4 Derived epochs (Published, Shared), spec/sync-store.md §3 (Head; model
// depcarry `C_share`, control `E_blocks`): peer 1's node keeps D unread at sync, outside M. M
// rotates sync: D's derived sync epoch moves at peer 0 but not at peer 1, which holds the
// published one (M's rotation moves nothing outside M). Peer 1 lacks the moved epoch, so peer 0
// encrypts nothing under it: its role duties rotate D's sync random, re-boxing nothing, and
// peer 1's head is peer 0's once synced.
#[test]
fn after_the_mint_admin_rotates_a_shared_derived_role_rotates_random_spec_crypto_4() {
    let (mut lp, m, d) = store_outside(2);
    let before = head(&mut lp, 1, d);
    rotate_as(&mut lp, 0, m, &BTreeSet::from([Role::Sync]), &[]).unwrap();
    lp.sync_all().unwrap();
    assert_eq!(head(&mut lp, 1, d), before, "M's rotation moves nothing at peer 1");
    let me = lp.peers[0].engine.tid();
    assert!(lp.peers[0].engine.run(|tx| super::blocked_roles(tx, &me, &d)).unwrap().contains(&Role::Sync), "peer 0 holds D's moved sync epoch blocked");
    let duties = lp.role_duties(0).unwrap();
    assert_eq!(duties.iter().filter(|c| lp.peers[0].engine.writes_keyset(&d, c)).count(), 1, "one rotation of D");
    assert!(!derived_current(&lp, 0, d, Role::Sync), "D's sync random");
    assert!(steps_at(&mut lp, 0, d).is_empty() || !steps_at(&mut lp, 0, d).keys().any(|e| lp.peers[0].engine.epochs(&d).unwrap().sync.current().contains(e)), "nothing published at the random epoch");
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

/// Peer `i`'s role duties (re-boxes, rotations due), then its write of `v` on D's register: the
/// commits in that order.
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

/// D's `keys.0` `derived` entries at peer `i`.
fn published(lp: &mut LocalPeer, i: usize, d: Tid) -> std::collections::BTreeMap<ct::HistoryKey, ct::Derivation> {
    lp.peers[i].engine.get_typed(&d, &ct::KEYS).unwrap().unwrap_or_default().derived
}

// spec/crypto.md §4 Derived epochs (Published), Established: a grant of read on D to a holder
// outside M boxes it at D's derived read and sync epochs and publishes them, with D's derived
// write epoch; the holder, holding none of M's secrets, establishes them by that and reads D. No
// rotation of D.
#[test]
fn a_reader_outside_the_mint_admin_establishes_published_epochs_spec_crypto_4() {
    let (mut lp, _, d) = read_outside(1);
    let roles: BTreeSet<Role> = published(&mut lp, 0, d).keys().map(|k| k.role).collect();
    assert_eq!(roles, BTreeSet::from([Role::Read, Role::Write, Role::Sync]), "the grant publishes the derived read, sync and write epochs");
    assert!(lp.peers[1].engine.epochs(&lp.peers[0].engine.core.mint_admin(&d).unwrap()).is_none_or(|e| !e.holds_any()), "peer 1 holds nothing of M");
    for r in [Role::Read, Role::Sync] {
        assert!(derived_current(&lp, 1, d, r), "peer 1 counts D's published {r:?} epoch established");
    }
    assert_eq!(reads(&mut lp, 1, d), Some(osis_base::Value::Int(1)));
    let rotations = lp.peers[0].engine.commit_ids().into_iter().filter(|c| lp.peers[0].engine.writes_keyset(&d, c)).count();
    assert_eq!(rotations, 0, "no rotation of D");
}

// spec/crypto.md §4 Derived epochs (Boxed, Published), notes/epoch-derivation.md (what sharing
// costs): sharing D with a reader outside M rotates nothing (its write epoch published); with a
// writer, D's write rotates random first, alone. Read and sync stay derived.
#[test]
fn sharing_outside_the_mint_admin_costs_a_write_rotation_for_a_writer_alone_spec_crypto_4() {
    for (role, want) in [(Role::Read, 0), (Role::Write, 1)] {
        let mut lp = synced(2);
        let me = lp.peers[0].engine.tid();
        let p1 = lp.peers[1].engine.tid();
        let m = lp.peers[0].engine.new_actor(me).unwrap();
        let d = thing(&mut lp, 0, m);
        lp.peers[0].engine.grant(&d, &p1, &grant(role)).unwrap();
        write(&mut lp, 0, d, 1);
        let rotations = lp.peers[0].engine.commit_ids().into_iter().filter(|c| lp.peers[0].engine.writes_keyset(&d, c)).count();
        assert_eq!(rotations, want, "{role:?} granted outside M");
        assert_eq!(derived_current(&lp, 0, d, Role::Write), role == Role::Read);
        assert!(derived_current(&lp, 0, d, Role::Read) && derived_current(&lp, 0, d, Role::Sync));
    }
}

// spec/crypto.md §4 Derived epochs (Shared): M rotates read and sync, moving D's derived epochs at
// peer 0, which peer 1, a reader outside M, lacks; peer 0's write first rotates them random (and
// write, whose moved epoch is not published), ahead of the write, re-boxing nothing. Peer 1 reads
// the write once it holds that rotation (wrapped under the moved epoch, which peer 1 lacks: it
// takes it by its claim, spec/sync-store.md §3, which this harness stands in for by syncing).
#[test]
fn after_the_mint_admin_rotates_a_writer_rotates_shared_roles_random_before_it_writes_spec_crypto_4() {
    let (mut lp, m, d) = read_outside(1);
    let held = published(&mut lp, 0, d);
    rotate_as(&mut lp, 0, m, &BTreeSet::from([Role::Read, Role::Sync, Role::Write]), &[]).unwrap();
    let ids = write(&mut lp, 0, d, 2);
    let (rot, w) = (ids[..ids.len() - 1].to_vec(), ids[ids.len() - 1]);
    assert_eq!(rot.len(), 1, "one rotation of D, ahead of the write");
    assert!(lp.peers[0].engine.writes_keyset(&d, &rot[0]));
    for r in [Role::Read, Role::Sync, Role::Write] {
        assert!(!derived_current(&lp, 0, d, r), "D's {r:?} random");
    }
    assert_eq!(published(&mut lp, 0, d), held, "nothing published");
    let wp = lp.sealed(0, &[w]).unwrap();
    lp.deliver_sealed(1, &wp).unwrap();
    assert_eq!(reads(&mut lp, 1, d), Some(osis_base::Value::Int(1)), "the write is not read before its rotation");
    lp.sync_all().unwrap();
    assert_eq!(reads(&mut lp, 1, d), Some(osis_base::Value::Int(2)), "read once rotated");
}

// spec/crypto.md §4 Derived epochs (Published: judged outside M as a random epoch boxed to M),
// permissions "No taking back" (models depjoint and depcarry `C_f1`, control `E_f1stale`): D
// minted with M; peer 2 reads M, so derives D's epochs; peer 1 writes D outside M. Peer 0
// removes peer 2 from M, rotating M. Once M's new keyset reaches peer 1, D's published epochs
// are stale there: peer 1 rotates D random before it writes, and peer 2, as it stood before its
// removal (M's old secrets in hand), opens nothing peer 1 writes after.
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
    assert!(derived_current(&lp, 1, d, Role::Read), "peer 1 holds D's published read epoch");
    let stale = lp.peers[2].copy().unwrap();
    lp.peers[0].engine.lower(&m, &crate::flows::Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    lp.sync_all().unwrap();
    let before = lp.peers[1].engine.commit_ids();
    write(&mut lp, 1, d, 2);
    let later = since(&lp, 1, &before);
    let w = *later.last().unwrap();
    assert!(later.iter().any(|c| lp.peers[1].engine.writes_keyset(&d, c)), "peer 1 rotates D before it writes");
    assert!(!derived_current(&lp, 1, d, Role::Read), "peer 1 writes under a random read epoch");
    let l = lp.sealed(1, &later).unwrap();
    lp.peers.push(stale);
    assert!(lp.deliver_sealed(3, &l).unwrap().contains(&w), "the removed party opens peer 1's write");
}

// spec/sync-store.md §3 (Step key: one formula; model depcarry `C_f2share`, control `E_f2share`):
// peer 1, a reader of D outside M, computes the step secret of D's published derived sync epoch
// from D's own secrets and its claim epoch, matching the published step key: so its grant by
// may-grant carries a real claim for its grantee.
#[test]
fn a_reader_outside_the_mint_admin_computes_the_published_step_secret_spec_sync_store_3() {
    let (mut lp, _, d) = read_outside(1);
    let (at, key) = derived_step(&mut lp, d);
    assert_eq!(steps_at(&mut lp, 1, d).get(&at), Some(&key), "the step key published");
    assert_eq!(lp.peers[1].engine.core.step_secret(&d, &at).map(|s| s.public()), Some(key), "peer 1 computes the step secret");
}

// spec/crypto.md §4 Boxes (a grant writes the history box at each epoch it boxes, derived ones
// too; model depcarry `E_hist`): D written under its derived read epoch, M rotates, D written
// again; a reader outside M granted then reads the first write's value through the history box
// of the moved epoch, and the second.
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

// spec/permissions.md §3 (The mint admin's departure), spec/crypto.md §4 (Derived epochs;
// Established and current): D minted with M, peer 0 admin of M; peer 1 reads M, so reads D
// through M; peer 2 holds admin on D outside M. D's record grant is lowered (removed, or to
// sync): by peer 0, a self-removal carrying no rotation, or by peer 2, rotating the roles M left
// random. Concurrently the other writes under D's derived read epoch. Once a node holds the
// lowering, no derived epoch of the roles M left is current there (at peer 0 only once its own
// lowering is out), so peer 2 writes again under
// a random one (rotating first where none is). Peer 1 as it stood before the lowering, M's
// secrets in hand and deriving still, opens the concurrent write and not the later one.
#[test]
fn lowering_the_record_grant_ends_derivation_for_the_mint_admins_readers_spec_permissions_3() {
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
        assert!(derived_current(&lp, 2, d, Role::Read), "by {by}, to {to:?}: D's read epoch derives from M");
        assert_eq!(reads(&mut lp, 1, d), Some(osis_base::Value::Int(1)), "by {by}, to {to:?}: peer 1 reads D through M");
        let stale = lp.peers[1].copy().unwrap();
        let left: Vec<Role> = osis_keys::ROLES.into_iter().filter(|r| Some(*r) > to).collect();
        let lowering = crate::flows::Lowering { holder: m, new: to.map(grant), retain: None };
        lp.peers[by].engine.lower(&d, &lowering).unwrap();
        // peer 0's lowering is its own self-removal: until it is out peer 0 logs it under D's
        // derived epochs (spec/permissions.md §3 Own self-removal), and counts them current so
        if by == 0 {
            assert!(derived_current(&lp, 0, d, Role::Read), "to {to:?}: peer 0 logs its lowering under D's derived read epoch");
        } else {
            for r in &left {
                assert!(!derived_current(&lp, by, d, *r), "by {by}, to {to:?}: peer {by} counts a derived {r:?} epoch of D current");
            }
        }
        // the other writer, concurrent with the lowering, under D's derived read epoch
        let cw = 2 - by;
        let before = lp.peers[cw].engine.commit_ids();
        write(&mut lp, cw, d, 2);
        assert!(derived_current(&lp, cw, d, Role::Read));
        let c = lp.sealed(cw, &since(&lp, cw, &before)).unwrap();
        lp.sync_all().unwrap();
        for r in &left {
            assert!(!derived_current(&lp, 2, d, *r), "by {by}, to {to:?}: peer 2 counts a derived {r:?} epoch of D current");
        }
        let before = lp.peers[2].engine.commit_ids();
        write(&mut lp, 2, d, 3);
        let later = since(&lp, 2, &before);
        let l = lp.sealed(2, &later).unwrap();
        let w = *later.last().unwrap();
        for r in &left {
            assert!(!derived_current(&lp, 2, d, *r), "by {by}, to {to:?}: peer 2 wrote under a derived {r:?} epoch of D");
        }
        let known = super::tests::held_by(&lp, 1, &[m]);
        assert!(super::tests::leaked(&mut lp, 2, &[d], m, known).is_empty(), "by {by}, to {to:?}: D's read epoch opens by M's secrets");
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
        let e = lp.peers[1].engine.epochs(&d).unwrap();
        assert!(e.role(Role::Read).epochs().all(|(_, i)| i.secret.is_none()), "by {by}, to {to:?}: peer 1 derives D's read secrets");
        lp.peers[1].engine.drop_lost_secrets().unwrap();
        assert_eq!(reads(&mut lp, 1, d), None, "by {by}, to {to:?}: peer 1 reads D no more");
        assert!(!lp.peers[1].engine.has_content(&d).unwrap(), "by {by}, to {to:?}: peer 1 holds D's content");
    }
}

// spec/crypto.md §4 Derived epochs (each salt gives one derived epoch per epoch of M, forks
// included), Covers (a derived epoch covers a departure from D as its salt rotation does): peers
// 0 and 1, admins of M, rotate M's read concurrently (a fork of two current epochs); peer 0
// removes H, outside M, from D, its rotation of D's read a salt rotation naming the removal.
// Each of the salt's two derived epochs covers the removal, so nothing more is due on D (failed:
// only the salt rotation's own epoch read its names; the other, uncovered, made a rotation due
// again on every pass, each giving the fork's other epoch a new uncovered sibling, for good).
#[test]
fn every_derived_epoch_of_a_salt_covers_as_its_salt_rotation_spec_crypto_4() {
    let mut lp = synced(2);
    let other = lp.peers[1].engine.tid();
    let m = super::tests::sealable_actor(&mut lp, 0);
    lp.peers[0].engine.grant(&m, &other, &grant(Role::Admin)).unwrap();
    let d = thing(&mut lp, 0, m);
    lp.hold(d);
    let h = super::tests::sealable_actor(&mut lp, 0);
    lp.peers[0].engine.grant(&d, &h, &grant(Role::Read)).unwrap();
    lp.sync_all().unwrap();
    for i in [0, 1] {
        rotate_as(&mut lp, i, m, &BTreeSet::from([Role::Read]), &[]).unwrap();
    }
    lp.sync_all().unwrap();
    assert_eq!(lp.peers[0].engine.epochs(&m).unwrap().read.current().len(), 2, "M's read forked");
    lp.peers[0].engine.lower(&d, &crate::flows::Lowering { holder: h, new: None, retain: None }).unwrap();
    let e = lp.peers[0].engine.epochs(&d).unwrap();
    let current = e.read.current();
    assert!(current.len() == 2 && current.iter().all(|x| e.read.provenance(x) == Some(Provenance::Derived)), "two derived read epochs of one salt: {current:?}");
    assert!(lp.peers[0].engine.ensure_rotated(&d).unwrap().0.commits.is_empty(), "a rotation of D due again");
}
