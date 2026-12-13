//! The node closure's stubs and wanted things (spec/sync-set.md §2).
#![allow(clippy::unwrap_used)]

use crate::local_peer::LocalPeer;
use crate::Mutation;
use osis_base::Role;
use osis_schema::core_types as ct;

const T0: osis_base::Time = osis_base::Time(1_700_000_000_000);

// spec/sync-set.md §2 (Stubs: a holder at sync or above on a roster, wanted where its record is
// not held): peer 1 holds X, given what a sync sends but its record blobs, X's roster naming H
// (an actor of peer 0's) at sync: with no record of H, H is wanted, not followed as a stub; once
// H's record arrives (a record blob a sync brings) it is followed as a stub and wanted no more.
#[test]
fn a_roster_holder_whose_record_is_not_held_is_wanted() {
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
    // what a sync sends but its record blobs (H's record among them)
    for pk in lp.packages_for(0, 1).unwrap() {
        lp.deliver(1, &pk).unwrap();
    }
    let e = &mut lp.peers[1].engine;
    assert!(e.core.created(&h).is_none(), "no record of H at peer 1");
    assert!(e.wants(&h), "H wanted");
    assert!(!e.sync_things().unwrap().contains(&h), "H followed as no stub");
    lp.sync(0, 1).unwrap();
    let e = &mut lp.peers[1].engine;
    assert!(e.core.created(&h).is_some());
    assert!(!e.wants(&h), "wanted no more");
    assert!(e.sync_things().unwrap().contains(&h), "H followed as a stub");
}

// spec/keys.md §9 (Reading-only secrets: how a node holds a thing counts only secrets held for a
// role); spec/sync-set.md §2 Node closure: peer 1 holds X at read, then at sync. With X's
// secrets held for their role it holds X read, then kept in a blind store; with the same secrets held for
// reading only (as a box in a commit not taken in gives them) it holds X as a stub in both.
// Failed with the class counting any secret held, reading-only ones included.
#[test]
fn the_class_counts_only_secrets_held_for_a_role() {
    use super::units::Class;
    for (role, held) in [(Role::Read, Class::Read), (Role::Sync, Class::Kept)] {
        let mut lp = LocalPeer::new(2, 0, T0).unwrap();
        let (p0, p1) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid());
        lp.sync_all().unwrap();
        let mut m = Mutation::new();
        let x = lp.peers[0].engine.new_thing(&mut m, p0);
        lp.peers[0].commit(m).unwrap();
        lp.peers[0].engine.grant(&x, &p1, &ct::Grant { role, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        lp.hold_at(1, x);
        lp.sync_all().unwrap();
        let e = &mut lp.peers[1].engine;
        assert_eq!(super::units::class_of(&e.core, &x), held, "{role:?}: X held by its secrets");
        let from = osis_keys::Unchecked { author: p0, commit: osis_base::CommitId([9; 32]) };
        if role == Role::Sync {
            // spec/sync-store.md §6 Delete (a side takes a deposit where its deposit key is of a
            // sync epoch it takes in): the head sync epoch's deposit key is among those taken
            let (head, taken) = e.run(|tx| Ok((crate::per_unit::heads::head_of(tx, &x)?, crate::per_unit::heads::taken_keys(tx, &x)?))).unwrap();
            let dk = head.sync.iter().find_map(|s| s.deposit).expect("a head deposit key");
            assert!(taken.contains(&dk.to_bytes()), "the head deposit key is taken");
            // a read secret for opening beside them: X still kept in a blind store by its sync secrets
            e.run(|tx| {
                let mut with = tx.core.ix.secrets.get(&x).cloned().unwrap_or_default();
                let s = osis_crypto::Secret32::random(&mut osis_crypto::SeededRng::from_u64(5));
                with.read.set_reading_secret(osis_crypto::Epoch::new(1, [5; 32]).unwrap(), s, from);
                tx.core.ix.secrets.insert(x, with);
                Ok(())
            })
            .unwrap();
            assert!(e.core.holds_sync_alone(&x), "kept in a blind store beside a read secret for opening");
            assert_eq!(super::units::class_of(&e.core, &x), Class::Kept);
        }
        e.run(|tx| {
            let mut reading = osis_keys::ThingEpochs::default();
            let held = tx.core.ix.secrets.get(&x).cloned().unwrap_or_default();
            for r in osis_keys::ROLES {
                for (ep, s) in held.role(r).held() {
                    reading.role_mut(r).set_reading_secret(ep, s.secret().clone(), from);
                }
            }
            tx.core.ix.secrets.insert(x, reading);
            Ok(())
        })
        .unwrap();
        let e = &lp.peers[1].engine;
        assert!(e.core.ix.secrets.get(&x).is_some_and(|t| t.holds_any()), "{role:?}: X's secrets held for reading");
        assert_eq!(super::units::class_of(&e.core, &x), Class::Stub, "{role:?}: X held as a stub");
    }
}

// spec/keys.md §9 (Reading-only secrets: how a node holds a thing counts only secrets held for a
// role); spec/sync-set.md §4 (a link's or locator's target, followed outside the node closure, is
// read once a read secret of it is held): peer 1 follows a locator to X, which it holds no role
// on, then holds X's read secret for reading only (as a box in a commit not taken in gives it):
// X is followed as a stub still. Read, its content would open and wait to enter the node closure
// with no carrier (spec/commits.md §4 Outside the node closure), fetched again each pass while
// the locator reaches nothing (notes/pending.md, Premise of `UJC_part_only`). Failed with any
// secret counting.
#[test]
fn a_followed_thing_is_read_only_by_secrets_held_for_a_role() {
    use super::{Holding, Unit};
    let mut lp = LocalPeer::new(2, 0, T0).unwrap();
    let p0 = lp.peers[0].engine.tid();
    lp.sync_all().unwrap();
    let mut m = Mutation::new();
    let x = lp.peers[0].engine.new_actor_in(&mut m, p0);
    lp.peers[0].commit(m).unwrap();
    let link = lp.peers[0].engine.locator(&x, Vec::new()).unwrap().unwrap();
    lp.peers[1].engine.follow_locator(&link).unwrap();
    lp.sync_all().unwrap();
    let e = &mut lp.peers[1].engine;
    assert!(e.core.created(&x).is_some() && !e.core.ix.closure.holds(&x), "X's record held, X outside");
    assert_eq!(e.sync_holder(&Unit::thing(x)).unwrap(), Some(Holding::Stub), "no secret: a stub");
    let from = osis_keys::Unchecked { author: p0, commit: osis_base::CommitId([9; 32]) };
    e.run(|tx| {
        let mut with = tx.core.ix.secrets.get(&x).cloned().unwrap_or_default();
        let s = osis_crypto::Secret32::random(&mut osis_crypto::SeededRng::from_u64(5));
        with.read.set_reading_secret(osis_crypto::Epoch::new(1, [5; 32]).unwrap(), s, from);
        tx.core.ix.secrets.insert(x, with);
        Ok(())
    })
    .unwrap();
    assert_eq!(e.sync_holder(&Unit::thing(x)).unwrap(), Some(Holding::Stub), "a read secret for reading only: a stub still");
}
