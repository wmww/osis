//! Minting an account (spec/permissions.md §8): A minted with the node thing as mint admin and
//! independent at once, its profile minted with admin A, the node entering both.

use crate::common::T0;
use osis_base::Role;
use osis_engine::local_peer::Peer;
use osis_schema::core_types as ct;

// spec/permissions.md §8 Minting: A is minted with the node thing as mint admin, independent; its
// profile is minted with admin A, independent, held by a strong from A; the node holds A (a strong
// from its root) and reads both, the profile in A's sync unit, with admin on it by A's record
// grant.
#[test]
fn minting_an_account_spec_permissions_8() {
    let mut p = Peer::new(1, T0).unwrap();
    let acc = osis_engine::local_peer::make_account(&mut p.engine).unwrap();
    let e = &mut p.engine;
    let me = e.tid();
    assert_eq!(e.mint_admin(&acc.thing), Some(me));
    assert_eq!(e.mint_admin(&acc.profile), Some(acc.thing));
    assert!(e.closure_holds(&acc.profile) && e.sync_unit(&acc.thing).unwrap().contains(&acc.profile), "in A's sync unit");
    assert_eq!(e.role_on(&acc.profile), Some(Role::Admin));
    for t in [acc.thing, acc.profile] {
        assert!(e.unit_tid_of(&t).unwrap().is_some(), "independent: a unit of its own");
    }
    assert!(e.closure_holds(&acc.thing));
    assert_eq!(e.role_on(&acc.thing), Some(Role::Admin));
    e.check_closure();
}

// spec/sync-set.md §1, spec/permissions.md §8 Minting: a node's settings are its node thing's
// entries on the thing its root's `settings^.0` names, A from its minting. A sibling holding admin
// on A writes the node's caps entry there and the node applies it; one holding write on A cannot
// (`caps^.0` is admin-only: its commit, sent past its own rules, is invalid at the node); and no
// sibling signs as the node: only a key holding a grant on the node thing does.
#[test]
fn a_sibling_writes_a_nodes_settings_and_cannot_sign_as_it_spec_sync_set_1() {
    use crate::common::grant;
    use osis_schema::Codec;
    let mut lp = crate::common::net(3, 0);
    let acc = osis_engine::local_peer::make_account(&mut lp.peers[0].engine).unwrap();
    let a = acc.thing;
    let [n0, n1, n2] = [0, 1, 2].map(|i| lp.peers[i].engine.tid());
    lp.peers[0].engine.grant(&a, &n1, &grant(Role::Admin)).unwrap();
    lp.peers[0].engine.grant(&a, &n2, &grant(Role::Write)).unwrap();
    lp.hold_at(1, a);
    lp.hold_at(2, a);
    lp.sync_all().unwrap();
    let entry = |n: osis_base::Tid, entries: u64| {
        let caps = ct::Caps { policy: [("entries".to_string(), entries)].into(), things: Default::default() };
        let mut m = osis_engine::Mutation::new();
        let path = vec![osis_crdt::PathSeg::Key(osis_base::Weak(n).to_value())];
        m.op(a, &ct::CAPS, osis_crdt::PathOp { path, op: osis_crdt::Op::Set(caps.to_value()) }).unwrap();
        m
    };
    let entries = |lp: &mut osis_engine::local_peer::LocalPeer| lp.peers[0].engine.caps().unwrap().policy.get("entries").copied();
    assert_eq!(entries(&mut lp), None, "no entry: the defaults");
    lp.peers[1].commit(entry(n0, 7)).unwrap().unwrap();
    lp.sync_all().unwrap();
    assert_eq!(entries(&mut lp), Some(7), "an admin sibling's entry for node 0 applies there");
    let c = lp.peers[2].engine.commit_hostile(entry(n0, 1)).unwrap().unwrap();
    lp.sync_all().unwrap();
    assert!(lp.peers[0].engine.header(&c).is_some(), "held at node 0");
    assert_eq!(entries(&mut lp), Some(7), "a writer of A sets no node's settings");
    let mut m = entry(n0, 2);
    m.sign_as(n0);
    assert!(lp.peers[1].commit(m).is_err(), "no key of node 1's holds a grant on node 0's thing");
    lp.peers[0].engine.check_closure();
}
