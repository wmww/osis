//! What one who lost read keeps where a way it had says retain (spec/keys.md §13): a copy as it stood, read only, for
//! as long as a way says so; and nothing where none does (§12 Lost).

use super::*;
use osis_base::Time;

const HOUR: u64 = 3_600_000;

impl World {
    /// Node 0 removes, saying `retain` or leaving it to the thing's setting.
    fn removes_saying(&mut self, on: &str, who: &str, retain: Option<bool>) {
        let (t, a) = (self.things[on], self.actor(who));
        self.nodes[0].engine.lower(&t, &Lowering { actor: a, new: None, retain }).unwrap();
        self.nodes.iter().for_each(|p| p.clock.advance(1_000));
        self.tell();
    }

    /// Whether node `i`'s device gives up `v`.
    fn device_has(&mut self, i: usize, v: &str) -> bool {
        plaintexts(&mut self.nodes[i]).iter().any(|x| contains(x, v.as_bytes()))
    }
}

/// `t`, read by node 1 itself or through `G`, with a value on it.
fn read_by(way: &'static str) -> World {
    let mut w = World::new(3);
    // what the device is written from now on, for `device_has`
    w.nodes[1].backend.record_history();
    w.nodes[1].blob_disk.0.record_history();
    w.make(&["G", "t"]);
    w.given(&[("G", "#1", Read), ("t", way, Read), ("t", "#2", Write)]);
    w.writes(2, "t", "the first value").unwrap();
    w.tell();
    assert_eq!(w.reads(1, "t").is_some(), way != "#2");
    w
}

#[test]
fn a_removed_reader_keeps_a_copy_where_the_removal_says_so() {
    for (says, default, keeps) in [(Some(true), false, true), (Some(false), true, false), (None, true, true), (None, false, false)] {
        let mut w = read_by("#1");
        let t = w.things["t"];
        if default {
            let mut m = Mutation::new();
            m.set(t, &ct::RETENTION, &ct::RetentionSetting { retain: true, ..Default::default() }).unwrap();
            w.nodes[0].engine.commit(m).unwrap();
            w.tell();
        }
        w.removes_saying("t", "#1", says);
        let want = keeps.then(|| "the first value".to_string());
        assert_eq!((w.reads(1, "t"), w.device_has(1, "the first value")), (want.clone(), keeps), "{says:?}, by default {default}");
        assert_eq!(w.nodes[1].engine.keys_stand(&t).1, 0, "no key of it");
        // nothing joins it, nothing is written on it, and it is nobody else's to have
        w.writes(2, "t", "a later value").unwrap();
        w.tell();
        assert!(w.writes(1, "t", "mine").is_err());
        for opened in [false, true] {
            if opened {
                w.nodes[1].restart(1).unwrap();
            }
            assert_eq!(w.reads(1, "t"), want, "{says:?}, opened {opened}");
        }
        assert!(!w.nodes[1].engine.closure_reads(&t) || w.nodes[1].engine.served(&t).is_empty());
        // a role again, and it holds the thing as before
        w.grants(0, "t", "#1", Read);
        assert_eq!(w.reads(1, "t").as_deref(), Some("a later value"));
    }
}

// A copy of a thing whose signals are kept has its fires, listed as they were, at once and after a restart.
#[test]
fn a_copy_keeps_its_fires() {
    let mut w = read_by("#1");
    w.keeps_all();
    let (t, ping) = (w.things["t"], ak("t:ping~0"));
    for v in ["one", "two"] {
        let mut m = Mutation::new();
        m.set(t, &ping, &s(v)).unwrap();
        w.nodes[2].engine.commit(m).unwrap();
        w.tell();
    }
    let fires = |w: &World| w.nodes[1].engine.places(&[(t, ping.clone())], osis_engine::engine::listing::CommitFrom::Oldest, usize::MAX).len();
    assert_eq!(fires(&w), 2);
    w.removes_saying("t", "#1", Some(true));
    assert_eq!(fires(&w), 2);
    w.nodes[1].restart(1).unwrap();
    assert_eq!(fires(&w), 2);
}

// The user may drop a copy; another stays.
#[test]
fn a_copy_dropped_by_its_user() {
    let mut w = read_by("#1");
    w.make(&["u"]);
    w.grants(0, "u", "#1", Read);
    w.writes(0, "u", "another value").unwrap();
    w.tell();
    for t in ["t", "u"] {
        w.removes_saying(t, "#1", Some(true));
    }
    let t = w.things["t"];
    assert_eq!(w.nodes[1].engine.kept_copies().len(), 2);
    w.nodes[1].engine.erase_copies(&[t]).unwrap();
    assert_eq!((w.reads(1, "t"), w.reads(1, "u").as_deref()), (None, Some("another value")));
    assert!(!w.device_has(1, "the first value"));
}

// A way is worth what keeps it: a copy had through an actor lasts while the node reads that actor, or keeps it too.
#[test]
fn a_copy_lasts_as_long_as_a_way_to_it() {
    for (of_the_actor, keeps) in [(None, true), (Some(true), true), (Some(false), false)] {
        let mut w = read_by("G");
        w.removes_saying("t", "G", Some(true));
        assert!(w.reads(1, "t").is_some());
        if of_the_actor.is_some() {
            w.removes_saying("G", "#1", of_the_actor);
        }
        assert_eq!((w.reads(1, "t").is_some(), w.device_has(1, "the first value")), (keeps, keeps), "{of_the_actor:?}");
    }
    // lost with the actor, it goes or stays as the actor's removal says
    for says in [true, false] {
        let mut w = read_by("G");
        w.removes_saying("G", "#1", Some(says));
        assert_eq!((w.reads(1, "t").is_some(), w.device_has(1, "the first value")), (says, says));
    }
}

// What ends in a copy ends there too; a grant that ends by its `until` says retain itself.
#[test]
fn a_copy_ages() {
    let mut w = read_by("#2");
    let t = w.things["t"];
    let me = w.actor("#1");
    let now = w.nodes[0].engine.wall().0;
    let g = ct::Grant { until: Some(Time(now + HOUR)), retain: true, ..grant(Read) };
    let pass = w.nodes[0].engine.open_pass();
    w.show(0, me.thing().unwrap());
    w.nodes[0].engine.grant(&t, me, &g).unwrap();
    w.nodes[0].engine.close_pass(pass).unwrap();
    let mut m = Mutation::new();
    m.set(t, &REG, &s("a brief value")).unwrap();
    m.expires(t, &REG, Time(now + 3 * HOUR)).unwrap();
    w.nodes[0].engine.commit(m).unwrap();
    w.tell();
    let pass = |w: &mut World, ms: u64| {
        w.nodes.iter_mut().for_each(|p| { p.clock.advance(ms); p.tick().unwrap(); });
        w.writes(2, "G", "a pass").err();
        w.tell();
        w.nodes[1].engine.role_duties().unwrap();
    };
    pass(&mut w, 2 * HOUR);
    assert_eq!(w.nodes[1].engine.keys_stand(&t).1, 0);
    assert_eq!(w.reads(1, "t").as_deref(), Some("a brief value"));
    pass(&mut w, 2 * HOUR);
    assert!(!w.device_has(1, "a brief value"));
    assert_eq!(w.reads(1, "t").as_deref(), Some("the first value"));
}
