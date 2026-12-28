//! A node that leaves a thing by its own act (spec/keys.md §12 By its own self-revoke): it goes on as before until its
//! leave is out, and then has nothing of it.

use super::*;

#[test]
fn a_leave_takes_effect_once_it_is_out() {
    for (through, new) in [(false, None), (false, Some(Sync)), (true, None)] {
        let mut w = World::new(3);
        w.make(&["G", "t"]);
        w.given(&[("G", "#1", Admin), ("t", "#2", Write), if through { ("t", "G", Read) } else { ("t", "#1", Read) }]);
        w.writes(2, "t", "before").unwrap();
        w.tell();
        let t = w.things["t"];
        let who = w.actor(if through { "G" } else { "#1" });
        let e = &mut w.nodes[1].engine;
        let c = e.lower(&t, &Lowering { actor: who, new: new.map(grant), retain: None }).unwrap().commits[0];
        e.passes_in_flight(&BTreeSet::new()).unwrap();
        e.role_duties().unwrap();
        for opened in [false, true] {
            if opened {
                w.nodes[1].restart(1).unwrap();
            }
            assert_eq!(*w.nodes[1].engine.waiting_removals(), [c].into());
            assert_eq!(w.reads(1, "t").as_deref(), Some("before"), "{new:?}, opened {opened}");
        }
        let pack = w.nodes[1].engine.package(&c).unwrap().unwrap();
        w.note();
        [0, 2].into_iter().for_each(|i| _ = w.nodes[i].receive(&pack).unwrap());
        let held = w.nodes[1].engine.keys_stand(&t).1;
        assert!(held > 0);
        w.nodes[1].engine.removal_done(&c).unwrap();
        w.nodes[1].engine.role_duties().unwrap();
        assert!(w.nodes[1].engine.waiting_removals().is_empty());
        assert_eq!((w.nodes[1].engine.keys_stand(&t).1, w.reads(1, "t")), (0, None), "{new:?}");
        w.tell();
        let after = w.writes(2, "t", "after").unwrap();
        w.tell();
        assert!(!w.hears(1, &after), "through {through}, {new:?}");
        assert_eq!(w.reads(0, "t").as_deref(), Some("after"));
    }
    // another's removal of it waits for nothing of its own
    let mut w = World::new(3);
    w.make(&["t"]);
    w.given(&[("t", "#1", Read), ("t", "#2", Write)]);
    w.removes(0, "t", "#1");
    w.tell();
    assert!(w.nodes[1].engine.waiting_removals().is_empty());
}

// §12 Lost, spec/commits.md §2 Basis: one lowered to sync keeps every role commit another names, a rotation too whose
// keys are spent and of which it holds the header alone: else what names it would pend there for good.
#[test]
fn one_lowered_to_sync_holds_what_its_lowering_names() {
    let mut w = World::new(3);
    w.make(&["t"]);
    w.given(&[("t", "#1", Read), ("t", "#2", Read)]);
    let t = w.things["t"];
    let was = w.nodes[0].engine.commit_ids().into_iter().collect::<BTreeSet<_>>();
    let all = ["#0", "#1", "#2"].map(|n| w.actor(n));
    w.nodes[0].engine.rotate_sealing_only(&t, &all).unwrap();
    let rotation = w.nodes[0].engine.commit_ids().into_iter().find(|c| !was.contains(c)).unwrap();
    w.tell();
    let who = w.actor("#1");
    w.nodes[0].engine.lower(&t, &Lowering { actor: who, new: Some(grant(Sync)), retain: None }).unwrap();
    w.tell();
    let e = &mut w.nodes[1].engine;
    e.role_duties().unwrap();
    assert_eq!(e.keys_stand(&t).1, 0, "read is lost");
    assert!(e.commit_ids().contains(&rotation) && e.pending().is_empty());
}

// spec/commits.md §2 Held whole: the same of a vouch, which says of what a lowering struck that it stands.
#[test]
fn one_lowered_to_sync_holds_the_vouches() {
    let mut w = World::new(4);
    w.make(&["t"]);
    w.given(&[("t", "#1", Read), ("t", "#2", Write), ("t", "#3", Write)]);
    let seen = w.made_by(3, |w| _ = w.writes(3, "t", "witnessed").unwrap());
    w.hears_of(2, &seen);
    let removal = w.made_by(0, |w| w.removes(0, "t", "#3"));
    let said = w.made_by(2, |w| w.hears_of(2, &removal));
    let vouch = CommitBlob::decode(&said.last().unwrap().bytes).unwrap().id();
    w.tell();
    let (t, who) = (w.things["t"], w.actor("#1"));
    w.nodes[0].engine.lower(&t, &Lowering { actor: who, new: Some(grant(Sync)), retain: None }).unwrap();
    w.tell();
    let e = &mut w.nodes[1].engine;
    e.role_duties().unwrap();
    assert_eq!(e.keys_stand(&t).1, 0, "read is lost");
    assert!(e.core.ix.commits.get(&vouch).unwrap().holds(0));
}
