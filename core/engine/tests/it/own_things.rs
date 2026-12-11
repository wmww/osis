//! A node's role is by the thing's grants as it holds them (spec/sync-set.md §2 The node's role): a
//! grant standing again, and a grant held on a thing not synced.

use crate::common::{REG, ak, s};
use crate::flows::{grant_of, people};
use osis_base::{CommitId, Role, Tid};
use osis_engine::Mutation;
use osis_engine::local_peer::LocalPeer;
use osis_schema::core_types as ct;

/// Hands peer `to` the role-class parts on `x` of peer `from`'s commits `ids`, as a copy of each
/// reaches a node that does not sync `x`.
fn carry_roles(lp: &mut LocalPeer, from: usize, to: usize, ids: &[CommitId], x: Tid) {
    for id in ids {
        let h = lp.peers[from].engine.header(id).unwrap();
        let parts: std::collections::BTreeSet<usize> = h.aspects.iter().enumerate().filter(|(_, a)| a.tid == x && ct::ROLE_CLASS.contains(&a.ak.as_str())).map(|(i, _)| i).collect();
        if parts.is_empty() {
            continue;
        }
        let pk = lp.peers[from].engine.package_of_parts(id, &parts).unwrap().unwrap();
        lp.deliver(to, &pk).unwrap();
    }
}

// spec/sync-set.md §2 The node's role (the node's role is by the thing's grants as the node holds
// them): Alice makes Carol admin of X and grants Bob read. Alice removes Carol; before Carol
// hears of it she removes Bob, and her removal reaches Bob first: his grant has ended. Then
// Alice's removal of Carol reaches him: Carol's removal is judged invalid, Bob's grant stands
// again and he reads X by it, with no new write from anyone.
#[test]
fn a_grant_standing_again_by_an_invalid_removal_gives_its_role_again() {
    let (mut lp, ps) = people(3);
    let x = crate::flows::thing_of(&mut lp, 0, ps[0]);
    lp.peers[0].engine.grant(&x, &ps[2], &grant_of(Role::Admin)).unwrap();
    crate::flows::spread(&mut lp);
    lp.peers[0].engine.grant(&x, &ps[1], &grant_of(Role::Read)).unwrap();
    crate::flows::spread(&mut lp);
    assert_eq!(lp.peers[1].engine.role_on(&x).unwrap(), Some(Role::Read), "Bob reads X");
    let carol_out = lp.peers[0].engine.lower(&x, &osis_engine::flows::Lowering { holder: ps[2], new: None, retain: Some(false) }).unwrap().commits;
    lp.advance(1_000);
    let removal = lp.peers[2].engine.lower(&x, &osis_engine::flows::Lowering { holder: ps[1], new: None, retain: Some(false) }).unwrap().commits;
    lp.sync(2, 1).unwrap();
    carry_roles(&mut lp, 2, 1, &removal, x);
    assert_eq!(lp.peers[1].engine.role_on(&x).unwrap(), None, "Carol's removal applies at Bob");
    carry_roles(&mut lp, 0, 1, &carol_out, x);
    assert!(lp.peers[1].engine.roster(&x).contains_key(&ps[1]), "Carol's removal is invalid: Bob's grant stands");
    assert_eq!(lp.peers[1].engine.role_on(&x).unwrap(), Some(Role::Read), "Bob reads X again");
}

// spec/sync-set.md §2 The node's role (a grant is its target's own data: its grants count where the
// node holds the thing, and a strong is the node's choice to hold it): Alice grants Bob read on
// X, untold. The grant's commits handed to his node are held as another thing's certificate
// would be: they name him on X's roster and give no role and no secret of X. Then his node thing
// strongly references X: X is held, and the same commits give him read, X's secrets and X.
// Fails with a role read from every held grant write.
#[test]
fn a_held_grant_counts_only_where_its_thing_is_held() {
    let (mut lp, ps) = people(2);
    lp.hold_tells(true);
    let before: std::collections::BTreeSet<CommitId> = lp.peers[0].engine.commit_ids().into_iter().collect();
    let e = &mut lp.peers[0].engine;
    let mut m = Mutation::new();
    let x = e.new_thing(&mut m, ps[0]);
    m.set(x, &REG, &s("x")).unwrap();
    e.commit(m).unwrap().unwrap();
    e.grant(&x, &ps[1], &grant_of(Role::Read)).unwrap();
    let mut new: Vec<CommitId> = e.commit_ids().into_iter().filter(|c| !before.contains(c)).collect();
    new.sort_by_key(|c| e.header(c).unwrap().ts);
    // by hand, whole: no sync sends them to a node not syncing X
    for c in &new {
        let pk = lp.peers[0].engine.package(c).unwrap().unwrap();
        lp.deliver_any(1, &pk).unwrap();
    }
    let held = |lp: &LocalPeer| lp.peers[1].engine.epochs(&x).is_some_and(|e| e.read.held().next().is_some());
    assert!(lp.peers[1].engine.roster(&x).contains_key(&ps[1]), "Bob's node holds the grant");
    assert_eq!(lp.peers[1].engine.role_on(&x).unwrap(), None, "which gives no role on a thing he does not sync");
    assert!(!held(&lp), "and no secret of it");
    lp.hold_at(1, x);
    crate::flows::send_carried(&mut lp, 0, 1, &new);
    assert_eq!(lp.peers[1].engine.role_on(&x).unwrap(), Some(Role::Read), "held, X's grants count");
    assert!(held(&lp), "and its boxes open");
    assert_eq!(lp.peers[1].engine.get(&x, &ak("t:reg.0")).unwrap(), Some(s("x")), "Bob reads X");
}

// spec/sync-set.md §1 (Node thing: a node grants no thing a role on N): a grant on the node's
// own thing, to another node, to the public or to a share link's key, is refused, and nothing
// is written. Fails with the grant written: its holder would read N's strongs and settings.
#[test]
fn no_thing_is_granted_a_role_on_the_node_thing() {
    let (mut lp, ps) = people(2);
    let n = ps[0];
    let e = &mut lp.peers[0].engine;
    let before = e.commit_ids().len();
    assert!(e.grant(&n, &ps[1], &grant_of(Role::Read)).is_err(), "a grant to another node");
    assert!(e.grant(&n, &Tid::PUBLIC, &grant_of(Role::Read)).is_err(), "a grant to the public");
    let spec = osis_engine::flows::LinkSpec { target: n, role: Role::Read, until: None, peers: Vec::new(), single_use: false };
    assert!(e.create_link(&n, &spec).is_err(), "a share link");
    assert_eq!(e.commit_ids().len(), before, "nothing written");
}
