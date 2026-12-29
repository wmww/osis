//! A node that leaves a thing by its own act (spec/keys.md §12 By its own self-revoke): it goes on as before until its leave is out, and
//! then has nothing of it. And what one lowered to sync still holds.

use super::*;
use osis_engine::flows::Lowering;
use std::collections::BTreeSet;

/// `t`, written by node 2 and read by node 1, itself or as F, whose thing A it administers.
fn read_as(through: bool) -> World {
    let mut w = World::new(3);
    if through {
        w.make(1, "A", "#1", &[]);
        w.actor(1, "F", "A");
    }
    w.make(0, "t", "#0", &[1, 2]);
    w.tell();
    w.given(&[("t", "#2", Write), ("t", if through { "F" } else { "#1" }, Read)]);
    w.writes(2, "t", "before").unwrap();
    w.tell();
    w
}

#[test]
fn a_leave_takes_effect_once_it_is_out() {
    for (through, new) in [(false, None), (false, Some(Sync)), (true, None)] {
        let mut w = read_as(through);
        let t = w.is("t");
        let actor = w.who(if through { "F" } else { "#1" });
        let e = &mut w.nodes[1].engine;
        let c = e.lower(&t, &Lowering { actor, new: new.map(grant), retain: None }).unwrap().commits[0];
        w.did(1, crate::common::ear::Act::Role(t, actor, new));
        let e = &mut w.nodes[1].engine;
        e.passes_in_flight(&BTreeSet::new()).unwrap();
        e.role_duties().unwrap();
        for opened in [false, true] {
            if opened {
                w.nodes[1].restart(1).unwrap();
            }
            assert_eq!(*w.nodes[1].engine.waiting_revokes(), [c].into());
            assert_eq!(w.reads(1, "t").as_deref(), Some("before"), "through {through}, {new:?}, opened {opened}");
        }
        w.tick();
        let pack = w.nodes[1].engine.package(&c).unwrap().unwrap();
        [0, 2].into_iter().for_each(|i| w.hears(i, std::slice::from_ref(&pack)));
        assert!(w.nodes[1].engine.keys_stand(&t).1 > 0);
        w.nodes[1].engine.revoke_done(&c).unwrap();
        w.nodes[1].engine.role_duties().unwrap();
        assert!(w.nodes[1].engine.waiting_revokes().is_empty());
        assert_eq!((w.nodes[1].engine.keys_stand(&t).1, w.reads(1, "t")), (0, None), "through {through}, {new:?}");
        w.tell();
        let after = w.writes(2, "t", "after").unwrap();
        w.tell();
        assert!(!w.opens(1, &after), "through {through}, {new:?}");
        w.all_read("t", &[0], "after");
        w.shut();
    }
}

#[test]
fn anothers_revoke_waits_for_nothing() {
    let mut w = read_as(false);
    w.revokes(0, "t", "#1").unwrap();
    w.tell();
    assert!(w.nodes[1].engine.waiting_revokes().is_empty());
    assert_eq!(w.reads(1, "t"), None);
}

// spec/actors.md §8 Due, Who: one leaves the thing behind an actor, and whoever is left replaces the keys it had: it acts as the actor no
// more, nor opens what is written after
#[test]
fn one_who_leaves_an_account_acts_as_it_no_more() {
    let mut w = World::new(3);
    w.make(0, "A", "#0", &[1]);
    w.grants(0, "A", "#1", Write);
    w.actor(0, "F", "A");
    w.make(2, "t", "#2", &[0, 1]);
    w.tell();
    w.grants(2, "t", "F", Write);
    w.tell();
    w.writes(1, "t", "in time").unwrap();
    w.tell();
    let leave = w.made_by(1, |w| w.revokes(1, "A", "#1").unwrap());
    w.hears(0, &leave);
    w.away.insert(1);
    w.tell();
    w.away.clear();
    w.nodes[1].engine.revoke_done(&leave[0].id).unwrap();
    w.nodes[1].engine.role_duties().unwrap();
    assert!(w.writes(1, "t", "late").is_err());
    let c = w.writes(0, "t", "after").unwrap();
    w.tell();
    assert!(!w.opens(1, &c));
    w.all_read("t", &[0, 2], "after");
    w.shut();
}

// §12 Lost, spec/commits.md §2 Held whole: one lowered to sync holds every role commit another names: a rotation whose keys are spent, by
// its header, and a vouch, which says of what a lowering struck that it stands
#[test]
fn one_lowered_to_sync_holds_what_its_lowering_names() {
    let mut w = shared(4, &[("#1", Read), ("#2", Write), ("#3", Write)]);
    let t = w.is("t");
    let rotation = w.made_by(0, |w| w.nodes[0].engine.rotate_now(&t).unwrap());
    w.tell();
    let seen = w.made_by(3, |w| _ = w.writes(3, "t", "witnessed").unwrap());
    w.hears(2, &seen);
    let revoke = w.made_by(0, |w| w.revokes(0, "t", "#3").unwrap());
    let said = w.made_by(2, |w| w.hears(2, &revoke));
    let vouch = said.iter().find(|p| osis_commit::CommitBlob::decode(&p.bytes).unwrap().header.aspects.iter().any(|a| a.ak.as_str() == "vouches.0")).expect("a vouch").id;
    w.tell();
    w.lowers(0, "t", "#1", Sync).unwrap();
    w.tell();
    let e = &mut w.nodes[1].engine;
    e.role_duties().unwrap();
    assert_eq!(e.keys_stand(&t).1, 0, "read is lost");
    assert!(e.pending().is_empty() && e.commit_ids().contains(&rotation[0].id));
    assert!(e.core.ix.commits.get(&vouch).unwrap().holds(0));
    w.shut();
}
