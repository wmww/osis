//! The node closure's stubs and wanted things (spec/sync-set.md §2).
#![allow(clippy::unwrap_used)]

use crate::local_peer::LocalPeer;
use crate::Mutation;
use osis_base::{CommitId, Role, Tid};
use osis_schema::core_types as ct;

const T0: osis_base::Time = osis_base::Time(1_700_000_000_000);

fn send(lp: &mut LocalPeer, from: usize, to: usize, ids: &[CommitId]) {
    for id in ids {
        let pk = lp.peers[from].engine.package(id).unwrap().unwrap();
        lp.deliver(to, &pk).unwrap();
    }
}

/// The commits peer `i` holds writing `t`, in `ts` order.
fn writing(lp: &LocalPeer, i: usize, t: Tid) -> Vec<CommitId> {
    let e = &lp.peers[i].engine;
    let mut ids: Vec<CommitId> = lp.commit_ids(i).into_iter().filter(|c| e.header(c).is_some_and(|h| h.aspects.iter().any(|a| a.tid == t))).collect();
    ids.sort_by_key(|c| e.header(c).unwrap().ts);
    ids
}

// spec/sync-set.md §2 (Stubs: a holder at sync or above on a roster, wanted where its record is
// not held): peer 1 holds X, given X's commits alone, X's roster naming H (an actor of peer 0's)
// at sync: with no record of H, H is wanted, not followed as a stub; once H's record arrives it
// is followed as a stub and wanted no more.
#[test]
fn a_roster_holder_whose_record_is_not_held_is_wanted_spec_sync_set_2() {
    let mut lp = LocalPeer::new(2, 0, T0).unwrap();
    let (p0, p1) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid());
    lp.sync_all().unwrap();
    let thing = |lp: &mut LocalPeer| {
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, p0);
        lp.peers[0].commit(m).unwrap();
        lp.peers[0].engine.set_actor(&t, true).unwrap();
        t
    };
    let (x, h) = (thing(&mut lp), thing(&mut lp));
    let g = |role| ct::Grant { role, until: None, may_grant: false, retain: false, floor: None };
    lp.peers[0].engine.grant(&x, &p1, &g(Role::Read)).unwrap();
    lp.peers[0].engine.grant(&x, &h, &g(Role::Sync)).unwrap();
    lp.hold_at(1, x);
    let ids = writing(&lp, 0, x);
    send(&mut lp, 0, 1, &ids);
    let e = &mut lp.peers[1].engine;
    assert!(e.core.created(&h).is_none(), "no record of H at peer 1");
    assert!(e.wants(&h), "H wanted");
    assert!(!e.sync_things().unwrap().contains(&h), "H followed as no stub");
    let ids = writing(&lp, 0, h);
    send(&mut lp, 0, 1, &ids);
    let e = &mut lp.peers[1].engine;
    assert!(e.core.created(&h).is_some());
    assert!(!e.wants(&h), "wanted no more");
    assert!(e.sync_things().unwrap().contains(&h), "H followed as a stub");
}
