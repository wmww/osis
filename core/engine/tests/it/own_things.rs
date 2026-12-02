//! A node's role is by the thing's grants as it holds them (spec/sync-set.md §2 Own things): a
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

// spec/sync-set.md §2 Own things (the node's role is by the thing's grants as the node holds
// them): Alice makes Carol admin of X and grants Bob read. Alice removes Carol; before Carol
// hears of it she removes Bob, and her removal reaches Bob first: his grant has ended. Then
// Alice's removal of Carol reaches him: Carol's removal is judged invalid, Bob's grant stands
// again and he reads X by it, with no new write from anyone.
#[test]
fn a_grant_standing_again_by_an_invalid_removal_gives_its_role_again_spec_sync_set_2() {
    let (mut lp, ps) = people(3);
    let x = crate::flows::thing_of(&mut lp, 0, ps[0]);
    lp.peers[0].engine.grant(&x, &ps[2], &grant_of(Role::Admin)).unwrap();
    crate::flows::spread(&mut lp);
    lp.peers[0].engine.grant(&x, &ps[1], &grant_of(Role::Read)).unwrap();
    crate::flows::spread(&mut lp);
    assert_eq!(lp.peers[1].engine.role_on(&x), Some(Role::Read), "Bob reads X");
    let carol_out = lp.peers[0].engine.lower(&x, &osis_engine::flows::Lowering { holder: ps[2], new: None, retain: Some(false) }).unwrap().commits;
    lp.advance(1_000);
    let removal = lp.peers[2].engine.lower(&x, &osis_engine::flows::Lowering { holder: ps[1], new: None, retain: Some(false) }).unwrap().commits;
    lp.sync(2, 1).unwrap();
    carry_roles(&mut lp, 2, 1, &removal, x);
    assert_eq!(lp.peers[1].engine.role_on(&x), None, "Carol's removal applies at Bob");
    carry_roles(&mut lp, 0, 1, &carol_out, x);
    assert!(lp.peers[1].engine.roster(&x).contains_key(&ps[1]), "Carol's removal is invalid: Bob's grant stands");
    assert_eq!(lp.peers[1].engine.role_on(&x), Some(Role::Read), "Bob reads X again");
}

// spec/sync-set.md §2 Own things, First entry, The local part's log (a grant is its target's own
// data: a node judges its role on a thing by what it syncs, and enters it only by a route that
// gives it the thing's role entries): Alice grants Bob read on X, untold. The grant's commits
// handed to his node are held as another thing's certificate would be: they name him on X's
// roster and give no role and no secret of X, and a strong to X from his node root changes nothing
// (being handed role commits is no entry). Then he is told of the grant: he follows X, and the
// same commits give him read, X's secrets and X. Fails with a role read
// from every held grant write (or the local part judged from them).
#[test]
fn a_held_grant_counts_only_where_its_thing_is_synced_spec_sync_set_2() {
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
    let hand = |lp: &mut LocalPeer| {
        for c in &new {
            let pk = lp.peers[0].engine.package(c).unwrap().unwrap();
            lp.deliver(1, &pk).unwrap();
        }
    };
    hand(&mut lp);
    let held = |lp: &LocalPeer| lp.peers[1].engine.epochs(&x).is_some_and(|e| e.read.held().next().is_some());
    assert!(lp.peers[1].engine.roster(&x).contains_key(&ps[1]), "Bob's node holds the grant");
    assert_eq!(lp.peers[1].engine.role_on(&x), None, "which gives no role on a thing he does not sync");
    assert!(!held(&lp), "and no secret of it");
    lp.hold_at(1, x);
    hand(&mut lp);
    assert_eq!(lp.peers[1].engine.role_on(&x), None, "a strong alone: still no role");
    assert!(!held(&lp), "nor a secret");
    assert_eq!(lp.peers[1].engine.get(&x, &ak("t:reg.0")).unwrap(), None, "nor X");
    lp.hold_tells(false);
    lp.tell_unless_held(1).unwrap();
    hand(&mut lp);
    assert_eq!(lp.peers[1].engine.role_on(&x), Some(Role::Read), "told, X's grants count");
    assert!(held(&lp), "and its boxes open");
    assert_eq!(lp.peers[1].engine.get(&x, &ak("t:reg.0")).unwrap(), Some(s("x")), "Bob reads X");
}
