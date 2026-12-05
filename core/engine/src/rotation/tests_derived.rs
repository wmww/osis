//! Derived epochs in the engine (spec/crypto.md §4 Derived epochs; model core/test/tla/depjoint):
//! a rotation with nothing outside the mint admin derives; a write grant outside it rotates the
//! derived write epoch random and keys the mint admin, so no derived write epoch reaches the
//! grantee (`E_recon`, `E_unkeyed`); only actors are granted roles.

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

// spec/crypto.md §4 Derived epochs (May derive, Boxed, Keyed mint admin): D minted with M, M with
// the node. A rotation of D's write with every holder through M derives it (a salt rotation);
// granting an actor H outside M write rotates D's write random first and keys M at the roles up
// to write first (M had no keyset), so H is boxed at no derived write epoch and D's random
// write epoch is sealed to M.
#[test]
fn a_write_grant_outside_the_mint_admin_boxes_no_derived_write_epoch_spec_crypto_4() {
    let mut lp = synced(1);
    let me = lp.peers[0].engine.tid();
    let m = thing(&mut lp, 0, me);
    let d = thing(&mut lp, 0, m);
    let h = thing(&mut lp, 0, me);
    lp.peers[0].engine.set_actor(&h, true).unwrap();
    rotate_as(&mut lp, 0, d, &BTreeSet::from([Role::Write]), &[]).unwrap();
    assert!(derived_current(&lp, 0, d, Role::Write), "derived with nothing outside M");
    let keys: ct::Keys = lp.peers[0].engine.get_typed(&d, &ct::KEYS).unwrap().unwrap();
    assert!(keys.write.as_ref().is_some_and(|ks| ks.salt.is_some() && ks.kem_key.is_none()), "a salt rotation, no KEM key");
    assert!(kem_roles(&mut lp, 0, m).is_empty());
    lp.peers[0].engine.grant(&d, &h, &grant(Role::Write)).unwrap();
    assert!(!derived_current(&lp, 0, d, Role::Write), "rotated random before the grant");
    let e = lp.peers[0].engine.epochs(&d).unwrap();
    let s: ct::Secrets = lp.peers[0].engine.get_typed(&d, &ct::SECRETS).unwrap().unwrap();
    for k in s.boxes.keys().filter(|k| k.holder == osis_base::Weak(h) && k.role >= Role::Write) {
        let ep = osis_keys::aspects::from_schema(&k.epoch).unwrap();
        assert_ne!(e.role(k.role).provenance(&ep), Some(Provenance::Derived), "H boxed at a derived epoch");
    }
    assert!(BTreeSet::from([Role::Sync, Role::Read, Role::Write]).is_subset(&kem_roles(&mut lp, 0, m)), "M keyed up to write");
    // M, nothing rotated, had no keyset: keyed before D's random write epoch, which seals to it
    for w in e.role(Role::Write).current() {
        assert!(s.boxes.keys().any(|k| k.holder == osis_base::Weak(m) && k.role == Role::Write && osis_keys::aspects::from_schema(&k.epoch).ok() == Some(w)), "M boxed at D's write epoch");
    }
}

// spec/crypto.md §3 Actors: a grant to a thing that is no actor is refused at once; made one, it
// is granted; made none again, it holds nothing for keys (as a destroyed holder).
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
    lp.peers[0].engine.set_actor(&h, false).unwrap();
    assert!(!lp.peers[0].engine.core.is_actor(&h));
    assert!(!lp.peers[0].engine.core.key_holders(&t).iter().any(|(x, _)| *x == h), "no actor holds nothing for keys");
}
