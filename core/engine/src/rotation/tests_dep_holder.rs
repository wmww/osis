//! A dependent holder (spec/crypto.md §4 Dependent holder; DepHolder.tla): granted a role
//! without becoming independent, sealed through its independent's keysets, and the two
//! staleness clauses that keep such a box from outliving its readers: the independent's keyset
//! superseded (`DH_noI`), the holder counted independent (`DH_nopromo`).

#![allow(clippy::unwrap_used)]
use super::tests::{grant, held_by, independent_thing, leaked, newest_read, synced};
use crate::flows::Lowering;
use crate::local_peer::LocalPeer;
use crate::Mutation;
use osis_base::{Ak, Role, Tid, Value};

/// Peer 0's node: admin of I, B and C.
const P: usize = 0;
/// Holds read on I, so reads B, so reads C through B.
const X: usize = 1;
/// An admin of C alone: rotates C, never I or B.
const G: usize = 2;

/// I (independent, X reads it), B (dependent of I), C (independent; B holds read, G admin),
/// all synced (built once, a copy each call). Returns the peers, I, B and C.
fn shape() -> (LocalPeer, Tid, Tid, Tid) {
    let (lp, (i, b, c)) = LocalPeer::cached("rotation::tests_dep_holder::shape", || {
        let mut lp = synced(3);
        let tids: Vec<Tid> = (0..3).map(|k| lp.peers[k].engine.tid()).collect();
        let i = independent_thing(&mut lp, P);
        lp.peers[P].engine.grant(&i, &tids[X], &grant(Role::Read)).unwrap();
        let mut m = Mutation::new();
        let b = lp.peers[P].engine.new_thing(&mut m, i);
        lp.peers[P].commit(m).unwrap();
        lp.hold(b);
        let c = independent_thing(&mut lp, P);
        lp.grant_through(P, c, b, &grant(Role::Read));
        lp.peers[P].engine.grant(&c, &tids[G], &grant(Role::Admin)).unwrap();
        lp.sync_all().unwrap();
        (lp, (i, b, c))
    });
    (lp, i, b, c)
}

fn ak() -> Ak {
    Ak::new("x:a.0").unwrap()
}

/// Peer `k` writes `v` on `c`, then everything syncs.
fn write(lp: &mut LocalPeer, k: usize, c: Tid, v: i64) {
    let mut m = Mutation::new();
    m.set(c, &ak(), &Value::Int(v)).unwrap();
    lp.peers[k].commit(m).unwrap();
    lp.sync_all().unwrap();
}

/// A grant to a dependent thing leaves it dependent and boxes it through its independent: a
/// reader of the independent reads the target.
#[test]
fn a_dependent_holder_stays_dependent_and_its_readers_read_spec_crypto_4() {
    let (mut lp, i, b, c) = shape();
    for k in 0..3 {
        assert!(!lp.peers[k].engine.core.is_independent(&b), "peer {k}: B stays dependent");
    }
    write(&mut lp, P, c, 1);
    assert_eq!(lp.peers[X].engine.get(&c, &ak()).unwrap(), Some(Value::Int(1)), "X reads C through I and B");
    // the box to B names a keyset of I
    let e = newest_read(&lp, P, c).unwrap();
    let named = lp.peers[P].engine.run(|tx| crate::rotation::members::boxed_keysets(tx, &c, Role::Read, &e)).unwrap();
    let ks = named.iter().find(|(h, _)| *h == b).map(|(_, ks)| ks.clone()).unwrap();
    assert!(ks.iter().all(|k| lp.peers[P].engine.core.keyset(&i, Role::Read, k).is_some()), "B is sealed at I's keyset");
}

/// A departure from I supersedes the keyset C's box to B names: G, a writer of C that holds
/// I's newer keyset (C's admin P not having rotated C), rotates C before it encrypts under it,
/// so the party removed from I opens nothing G writes since (`DH_noI`: the box judged against B's own
/// keysets, of which it has none, is never stale, and X opens G's epoch).
#[test]
fn a_box_to_a_dependent_holder_is_stale_once_its_independents_keyset_is_spec_crypto_4() {
    let (mut lp, i, _b, c) = shape();
    let x = lp.peers[X].engine.tid();
    let start = held_by(&lp, X, &[i, c]);
    let before = newest_read(&lp, P, c);
    lp.peers[P].engine.lower(&i, &Lowering { holder: x, new: None, retain: None }).unwrap();
    assert_eq!(newest_read(&lp, P, c), before, "P has not rotated C");
    lp.sync(P, G).unwrap();
    let ki = lp.peers[P].engine.epochs(&i).unwrap().read.newest_held().unwrap().0;
    assert!(lp.peers[G].engine.core.keyset(&i, Role::Read, &ki).is_some(), "G holds I's new keyset, logged under C");
    // what G does before it encrypts under C (its pass end, a write's logging)
    lp.peers[G].engine.ensure_rotated(&c).unwrap();
    assert_ne!(newest_read(&lp, G, c), before, "G rotated C before writing");
    assert_eq!(leaked(&mut lp, G, &[i, c], x, start), Vec::<Tid>::new(), "X opens nothing G writes since");
}

/// Once B is independent and I is removed from it, B's readers are B's own holders: a box to
/// B naming I's keyset is stale at G, which rotates C before it encrypts under it, sealing B at its own
/// keyset, so a reader of I opens nothing G writes since (`DH_nopromo`: I's keysets unchanged,
/// only this clause applies).
#[test]
fn a_box_to_a_holder_naming_its_old_independents_keyset_is_stale_once_it_is_independent_spec_crypto_4() {
    let (mut lp, i, b, c) = shape();
    let p = lp.peers[P].engine.tid();
    let x = lp.peers[X].engine.tid();
    let start = held_by(&lp, X, &[i, b, c]);
    let before = newest_read(&lp, P, c);
    lp.peers[P].engine.grant(&b, &p, &grant(Role::Admin)).unwrap();
    lp.peers[P].engine.lower(&b, &Lowering { holder: i, new: None, retain: None }).unwrap();
    assert!(lp.peers[P].engine.core.is_independent(&b), "the grant on B made it independent");
    assert_eq!(newest_read(&lp, P, c), before, "P has not rotated C");
    lp.sync(P, G).unwrap();
    assert!(lp.peers[G].engine.core.is_independent(&b));
    // what G does before it encrypts under C (its pass end, a write's logging)
    lp.peers[G].engine.ensure_rotated(&c).unwrap();
    let after = newest_read(&lp, G, c).unwrap();
    assert_ne!(Some(after), before, "G rotated C before writing");
    let named = lp.peers[G].engine.run(|tx| crate::rotation::members::boxed_keysets(tx, &c, Role::Read, &after)).unwrap();
    let ks = named.iter().find(|(h, _)| *h == b).map(|(_, ks)| ks.clone()).unwrap();
    assert!(ks.iter().all(|k| lp.peers[G].engine.core.keyset(&b, Role::Read, k).is_some()), "B is sealed at its own keyset");
    assert_eq!(leaked(&mut lp, G, &[i, b, c], x, start), Vec::<Tid>::new(), "X opens nothing G writes since");
}
