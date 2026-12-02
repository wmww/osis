//! Published KEM keys (spec/crypto.md §3): every keyset of a thing something may seal to, none
//! of one nothing does; a grant rotating them in where the granter may (spec/permissions.md §2
//! Granting to a thing); the sticky clause (KemKeys.tla `KK_sticky_untold`).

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

// A first grant (read) to such a thing, by its admin, rotates every role of it in the grant's
// transaction: from its first role every keyset carries a KEM key.
#[test]
fn a_first_grant_gives_every_keyset_a_kem_key_spec_crypto_3() {
    let mut lp = synced(1);
    let (h, g) = (plain(&mut lp, 0, &[0]), plain(&mut lp, 0, &[0]));
    let before = read_epoch(&mut lp, 0, h);
    lp.peers[0].engine.grant(&g, &h, &grant(Role::Read)).unwrap();
    assert_ne!(read_epoch(&mut lp, 0, h), before, "rotated");
    assert_eq!(kem_roles(&mut lp, 0, h), ROLES.into_iter().collect());
}

// A writer of H, not an admin, holding H's keys: a read grant rotates H's sync and read (a
// writer may); an admin grant stands, H boxed at the roles whose keysets carry KEM keys and left
// out of admin (a writer may not rotate it) until H's admins rotate it (KEM key due).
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

// spec/crypto.md §3 (KEM key due: a first role, any role): a writer of H grants H read on G,
// rotating H's roles up to write in; H's admin keyset stays bare. Peer 0, H's admin, learns of
// the grant and runs KEM key due: H's admin keyset comes to carry one too, though H holds only
// read. Fails with KEM keys only up to the role held.
#[test]
fn kem_key_due_gives_a_holder_of_read_an_admin_kem_key_spec_crypto_3() {
    let mut lp = synced(2);
    let p1 = lp.peers[1].engine.tid();
    let h = plain(&mut lp, 0, &[0, 1]);
    lp.peers[0].engine.grant(&h, &p1, &grant(Role::Write)).unwrap();
    let g = plain(&mut lp, 1, &[0, 1]);
    lp.sync_all().unwrap();
    lp.peers[1].engine.grant(&g, &h, &grant(Role::Read)).unwrap();
    assert_eq!(kem_roles(&mut lp, 1, h), BTreeSet::from([Role::Sync, Role::Read, Role::Write]));
    lp.sync_all().unwrap();
    lp.peers[0].engine.kem_key_due(&h).unwrap();
    assert_eq!(kem_roles(&mut lp, 0, h), ROLES.into_iter().collect());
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

// spec/crypto.md §3 (Published KEM keys: any role): H holds only read on X, so every keyset of
// H carries a KEM key. Peer 1, a reader of H that may rotate none of it, grants H write on G:
// H is boxed at write there, nothing of H rotated and nothing left out. Fails with KEM keys only
// up to the role held: H's write keyset is bare and H is left out of write.
#[test]
fn a_holder_holding_only_read_is_boxed_at_write_spec_crypto_3() {
    let mut lp = synced(2);
    let p1 = lp.peers[1].engine.tid();
    let h = plain(&mut lp, 0, &[0, 1]);
    let x = plain(&mut lp, 0, &[0]);
    lp.peers[0].engine.grant(&x, &h, &grant(Role::Read)).unwrap();
    lp.peers[0].engine.grant(&h, &p1, &grant(Role::Read)).unwrap();
    let g = plain(&mut lp, 1, &[0, 1]);
    lp.sync_all().unwrap();
    let epoch = read_epoch(&mut lp, 1, h);
    assert_eq!(read_epoch(&mut lp, 0, h), epoch, "peer 1 holds H's current keys");
    lp.peers[1].engine.grant(&g, &h, &grant(Role::Write)).unwrap();
    assert_eq!(read_epoch(&mut lp, 1, h), epoch, "nothing of H rotated");
    assert_eq!(boxed_roles(&mut lp, 1, g, h), BTreeSet::from([Role::Sync, Role::Read, Role::Write]));
}
