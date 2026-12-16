//! A node that leaves a thing by its own act (spec/keys.md §12 By its own self-removal): it goes on as before until its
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
