//! Published KEM keys (spec/crypto.md §3): every keyset of an actor carries one, at every role.

#![allow(clippy::unwrap_used)]
use super::tests::{grant, synced};
use crate::local_peer::LocalPeer;
use crate::Mutation;
use osis_base::{Role, Tid};
use osis_keys::ROLES;
use osis_schema::core_types as ct;
use std::collections::BTreeSet;

/// A thing of peer `i`'s made an actor, holding no role anywhere. Held at `at`.
fn plain(lp: &mut LocalPeer, i: usize, at: &[usize]) -> Tid {
    let me = lp.peers[i].engine.tid();
    let mut m = Mutation::new();
    let t = lp.peers[i].engine.new_thing(&mut m, me);
    lp.peers[i].commit(m).unwrap();
    lp.peers[i].engine.set_actor(&t, true).unwrap();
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
    ROLES.into_iter().filter(|r| osis_keys::aspects::keysets_of(&k, *r).values().any(|ks| ks.kem_key.is_some())).collect()
}

/// The roles `a`'s `secrets.0` at peer `i` boxes `m` at.
fn boxed_roles(lp: &mut LocalPeer, i: usize, a: Tid, m: Tid) -> BTreeSet<Role> {
    let s = lp.peers[i].engine.get_typed(&a, &ct::SECRETS).unwrap().unwrap();
    s.boxes.keys().filter(|k| k.holder == osis_base::Weak(m)).map(|k| k.role).collect()
}

/// The epoch of `t`'s newest read keyset at peer `i`.
fn read_epoch(lp: &mut LocalPeer, i: usize, t: Tid) -> ct::Epoch {
    keys(lp, i, t).read.into_keys().max_by_key(|e| (e.n, std::cmp::Reverse(e.nonce))).unwrap()
}

// spec/keys.md §1 Published KEM keys: an actor (made one, holding nothing) publishes a KEM key
// in every keyset, as a node thing (minted with a key) does.
#[test]
fn an_actor_publishes_every_kem_key() {
    let mut lp = synced(1);
    let h = plain(&mut lp, 0, &[0]);
    assert_eq!(kem_roles(&mut lp, 0, h), ROLES.into_iter().collect());
    let me = lp.peers[0].engine.tid();
    assert_eq!(kem_roles(&mut lp, 0, me), ROLES.into_iter().collect());
}

// spec/keys.md §1 (Published KEM keys: any role): H holds only read on X, so every keyset of
// H carries a KEM key. Peer 1, a reader of H that may rotate none of it, grants H write on G:
// H is boxed at write there, nothing of H rotated and nothing left out. Fails with KEM keys only
// up to the role held: H's write keyset is bare and H is left out of write.
#[test]
fn a_holder_holding_only_read_is_boxed_at_write() {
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
