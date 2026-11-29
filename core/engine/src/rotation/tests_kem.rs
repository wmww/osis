//! Published KEM keys (spec/crypto.md §3): only where something seals to a keyset; a grant
//! needing no keys of its holder (spec/permissions.md §2 Granting to a thing); KEM key due
//! (KemKeys.tla `KK_written`).

#![allow(clippy::unwrap_used)]
use super::tests::{grant, rotate_as, synced};
use crate::flows::Lowering;
use crate::local_peer::LocalPeer;
use crate::Mutation;
use osis_base::{Role, Tid};
use osis_keys::ROLES;
use osis_schema::core_types as ct;
use std::collections::BTreeSet;

/// A thing of peer `i`'s made independent, holding no role anywhere, no signal enabled: nobody
/// seals to it. Held at `at`.
fn plain(lp: &mut LocalPeer, i: usize, at: &[usize]) -> Tid {
    let me = lp.peers[i].engine.tid();
    let mut m = Mutation::new();
    let t = lp.peers[i].engine.new_thing(&mut m, me);
    lp.peers[i].commit(m).unwrap();
    lp.peers[i].engine.make_independent(&t).unwrap();
    for j in at {
        lp.hold_at(*j, t);
    }
    t
}

fn keys(lp: &mut LocalPeer, i: usize, t: Tid) -> ct::Keys {
    lp.peers[i].engine.get_typed(&t, &ct::KEYS).unwrap().unwrap()
}

/// The roles whose keyset in `t`'s `keys.0` at peer `i` carries a KEM key.
fn kem_roles(lp: &mut LocalPeer, i: usize, t: Tid) -> BTreeSet<Role> {
    let k = keys(lp, i, t);
    ROLES.into_iter().filter(|r| osis_keys::aspects::keyset_of(&k, *r).is_some_and(|ks| ks.kem_key.is_some())).collect()
}

/// The roles `a`'s `secrets.0` at peer `i` boxes `m` at.
fn boxed_roles(lp: &mut LocalPeer, i: usize, a: Tid, m: Tid) -> BTreeSet<Role> {
    let s = lp.peers[i].engine.get_typed(&a, &ct::SECRETS).unwrap().unwrap();
    s.boxes.keys().filter(|k| k.holder == osis_base::Weak(m)).map(|k| k.role).collect()
}

/// The epoch of `t`'s read keyset at peer `i`.
fn read_epoch(lp: &mut LocalPeer, i: usize, t: Tid) -> ct::Epoch {
    keys(lp, i, t).read.unwrap().epoch
}

// An independent thing nobody seals to (made independent, holding nothing, no signal) publishes
// no KEM key in any keyset and no read key in its step keys; a node thing (minted with a key)
// publishes every one.
#[test]
fn a_thing_nobody_seals_to_publishes_no_kem_key_spec_crypto_3() {
    let mut lp = synced(1);
    let h = plain(&mut lp, 0, &[0]);
    assert_eq!(kem_roles(&mut lp, 0, h), BTreeSet::new());
    assert!(keys(&mut lp, 0, h).step.unwrap().read.unwrap().kem_key.is_none(), "no read KEM key in its step keys");
    let me = lp.peers[0].engine.tid();
    assert_eq!(kem_roles(&mut lp, 0, me), ROLES.into_iter().collect());
}

// A grant of read to such a thing rotates its sync and read roles first, in the grant's
// transaction, with KEM keys (the granter may write it); its write and admin keysets stay bare.
#[test]
fn a_grant_rotates_the_holders_roles_first_spec_permissions_2() {
    let mut lp = synced(1);
    let (h, g) = (plain(&mut lp, 0, &[0]), plain(&mut lp, 0, &[0]));
    let before = read_epoch(&mut lp, 0, h);
    lp.peers[0].engine.grant(&g, &h, &grant(Role::Read)).unwrap();
    assert_ne!(read_epoch(&mut lp, 0, h), before, "rotated");
    assert_eq!(kem_roles(&mut lp, 0, h), BTreeSet::from([Role::Sync, Role::Read]));
}

// A writer of H, not an admin, holding H's keys: a read grant rotates H's sync and read (a
// writer may); an admin grant stands, H boxed at the roles whose keysets carry KEM keys (its
// out of admin (a writer may not rotate it): H's admins rotate those once they learn of it.
#[test]
fn a_granter_that_may_not_rotate_the_holder_leaves_it_out_spec_permissions_2() {
    let mut lp = synced(2);
    let p1 = lp.peers[1].engine.tid();
    let h = plain(&mut lp, 0, &[0, 1]);
    lp.peers[0].engine.grant(&h, &p1, &grant(Role::Write)).unwrap();
    let g = plain(&mut lp, 1, &[0, 1]);
    lp.sync_all().unwrap();
    lp.peers[1].engine.grant(&g, &h, &grant(Role::Admin)).unwrap();
    let below = BTreeSet::from([Role::Sync, Role::Read, Role::Write]);
    assert_eq!(kem_roles(&mut lp, 1, h), below);
    assert_eq!(boxed_roles(&mut lp, 1, g, h), below, "boxed up to write, left out of admin");
}

// spec/permissions.md §2 (Granting to a thing: no keys needed), spec/crypto.md §4 (Reported): peer
// 1 may not write H and holds none of its keys; its grant of read on G stands, boxing H nothing.
// Once H's keys reach it (a stranded report), its re-seal boxes H at sync and read. H reads X,
// so its keysets carry KEM keys to seal to. Fails with the granter refused for want of H's keys.
#[test]
fn a_grant_needs_no_keys_of_its_holder_spec_permissions_2() {
    let mut lp = synced(2);
    let h = plain(&mut lp, 0, &[0]);
    let x = plain(&mut lp, 0, &[0]);
    lp.peers[0].engine.grant(&x, &h, &grant(Role::Read)).unwrap();
    let g = plain(&mut lp, 1, &[0, 1]);
    lp.sync_all().unwrap();
    lp.peers[1].engine.grant(&g, &h, &grant(Role::Read)).unwrap();
    assert_eq!(boxed_roles(&mut lp, 1, g, h), BTreeSet::new(), "H boxed nothing");
    let report = lp.peers[0].engine.holder_keys(&h).unwrap();
    let s = lp.peers[1].engine.sync_ids(&g).unwrap()[0].id;
    assert!(lp.peers[1].engine.take_stranded(&s, &h, &report).unwrap(), "re-seal asked");
    lp.peers[1].engine.reseal_run(&g).unwrap();
    assert_eq!(boxed_roles(&mut lp, 1, g, h), BTreeSet::from([Role::Sync, Role::Read]), "re-sealed");
}

// spec/crypto.md §3 (Published KEM keys: sticky), KemKeys.tla `KK_sticky_untold`: peer 1 grants
// M read on A, sealing at M's keyset k1 (with KEM keys: M read X). M leaves X, and peer 0, M's
// admin, rotates M (k2) before the grant reaches it: knowing of no role of M's, it still writes
// a KEM key, since k1 carries one, so peer 1 seals A to M at k2 at once. Fails without the sticky
// clause: k2 carries none and M is left out of A.
#[test]
fn a_keyset_carries_a_kem_key_where_the_one_it_supersedes_did_spec_crypto_3() {
    let mut lp = synced(2);
    let p1 = lp.peers[1].engine.tid();
    let m = plain(&mut lp, 0, &[0, 1]);
    let x = plain(&mut lp, 0, &[0]);
    lp.peers[0].engine.grant(&x, &m, &grant(Role::Read)).unwrap();
    lp.peers[0].engine.grant(&m, &p1, &grant(Role::Read)).unwrap();
    lp.sync_all().unwrap();
    let a = plain(&mut lp, 1, &[0, 1]);
    lp.peers[1].engine.grant(&a, &m, &grant(Role::Read)).unwrap();
    lp.peers[0].engine.lower(&x, &Lowering { holder: m, new: None, retain: None }).unwrap();
    rotate_as(&mut lp, 0, m, &BTreeSet::from([Role::Sync, Role::Read]), &[]).unwrap();
    assert!(kem_roles(&mut lp, 0, m).contains(&Role::Read), "k2 carries a KEM key");
    lp.sync_all().unwrap();
    let k = read_epoch(&mut lp, 1, m);
    rotate_as(&mut lp, 1, a, &BTreeSet::from([Role::Sync, Role::Read]), &[]).unwrap();
    let ae = read_epoch(&mut lp, 1, a);
    let sealed = keys(&mut lp, 1, a).sealed;
    let named = sealed.get(&ct::BoxKey { holder: m.into(), role: Role::Read, epoch: ae }).cloned().unwrap_or_default();
    assert!(named.contains(&k), "A boxes M at its newest keyset: {named:?}, {k:?}");
}

// A reader of H, neither writer nor holding a card, holds H's current `keys.0` (the newest it
// holds, carrying KEM keys: H reads X): its grant to H stands, sealed at H's newest read keyset
// there, and rotates nothing of H (it may not).
#[test]
fn a_reader_holding_the_holders_current_keys_grants_spec_permissions_2() {
    let mut lp = synced(2);
    let p1 = lp.peers[1].engine.tid();
    let h = plain(&mut lp, 0, &[0, 1]);
    let x = plain(&mut lp, 0, &[0]);
    lp.peers[0].engine.grant(&x, &h, &grant(Role::Read)).unwrap();
    lp.peers[0].engine.grant(&h, &p1, &grant(Role::Read)).unwrap();
    let g = plain(&mut lp, 1, &[0, 1]);
    lp.sync_all().unwrap();
    let epoch = read_epoch(&mut lp, 1, h);
    assert_eq!(read_epoch(&mut lp, 0, h), epoch, "peer 1 holds H's current read keyset");
    assert!(lp.peers[1].engine.core.role_now(&p1, &h) < Some(Role::Write));
    lp.peers[1].engine.grant(&g, &h, &grant(Role::Read)).unwrap();
    assert_eq!(read_epoch(&mut lp, 1, h), epoch, "nothing of H rotated");
}
