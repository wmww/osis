//! What one who lost read keeps where a way it had says retain (spec/keys.md §13): a copy as it stood, read only, for as long as a way
//! says so; and nothing where none does (§12 Lost).

use super::*;
use osis_base::Time;

const HOUR: u64 = 3_600_000;
const FIRST: &str = "the first value";

impl World {
    fn says(&mut self, on: &str, who: &str, retain: Option<bool>) {
        self.revokes_saying(0, on, who, retain).unwrap();
        self.tell();
    }

    /// Whether node `i`'s device gives up `v`.
    fn device_has(&mut self, i: usize, v: &str) -> bool {
        plaintexts(&mut self.nodes[i]).iter().any(|x| contains(x, v.as_bytes()))
    }
}

/// `t`, written by node 2 and read by node 1, itself or as F, the actor of A, with a value on it.
fn read_by(way: &'static str) -> World {
    let mut w = World::new(3);
    w.make(0, "A", "#0", &[1]);
    w.grants(0, "A", "#1", Read);
    w.actor(0, "F", "A");
    w.make(0, "t", "#0", &[1, 2]);
    w.tell();
    w.given(&[("t", way, Read), ("t", "#2", Write)]);
    w.writes(2, "t", FIRST).unwrap();
    w.tell();
    w.all_read("t", &[1], FIRST);
    w
}

#[test]
fn a_revoked_reader_keeps_a_copy_where_the_revoke_says_so() {
    for (says, default, keeps) in [(Some(true), false, true), (Some(false), true, false), (None, true, true), (None, false, false)] {
        let mut w = read_by("#1");
        let t = w.is("t");
        if default {
            let mut m = Mutation::new();
            m.set(t, &ct::RETENTION, &ct::RetentionSetting { retain: true, ..Default::default() }).unwrap();
            w.nodes[0].engine.commit(m).unwrap();
            w.tick();
            w.tell();
        }
        w.says("t", "#1", says);
        let want = keeps.then(|| FIRST.to_string());
        assert_eq!((w.reads(1, "t"), w.device_has(1, FIRST)), (want.clone(), keeps), "{says:?}, by default {default}");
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
        w.shut();
        // a role again, and it holds the thing as before
        w.nodes[1].engine.hold(Strong(t)).unwrap();
        w.given(&[("t", "#1", Read)]);
        w.all_read("t", &[1], "a later value");
    }
}

// A way is worth what keeps it: a copy had through an actor lasts while the node reads the thing behind it, or keeps that too
#[test]
fn a_copy_lasts_as_long_as_a_way_to_it() {
    for (of_the_account, keeps) in [(None, true), (Some(true), true), (Some(false), false)] {
        let mut w = read_by("F");
        w.says("t", "F", Some(true));
        w.all_read("t", &[1], FIRST);
        if of_the_account.is_some() {
            w.says("A", "#1", of_the_account);
        }
        assert_eq!((w.reads(1, "t").is_some(), w.device_has(1, FIRST)), (keeps, keeps), "{of_the_account:?}");
    }
    // lost with the thing behind the actor, it goes or stays as that one's revoke says
    for says in [true, false] {
        let mut w = read_by("F");
        w.says("A", "#1", Some(says));
        assert_eq!((w.reads(1, "t").is_some(), w.device_has(1, FIRST)), (says, says));
        assert!(!w.nodes[1].engine.behind_kept().contains("Seed") || w.role(1, "t").is_none());
        w.shut();
    }
}

// A copy of a thing whose signals are kept has its fires, at once and after a restart; one nothing holds any more goes, and another stays
#[test]
fn a_copy_keeps_its_fires_till_nothing_holds_it() {
    let mut w = read_by("#1");
    w.make(0, "u", "#0", &[1]);
    w.grants(0, "u", "#1", Read);
    w.writes(0, "u", "another value").unwrap();
    let (t, ping) = (w.is("t"), ak("t:ping~0"));
    let mut m = Mutation::new();
    m.set(t, &ct::RETENTION, &ct::RetentionSetting { default: Some(osis_schema::History::Forever.into()), ..Default::default() }).unwrap();
    w.nodes[0].engine.commit(m).unwrap();
    w.tick();
    w.tell();
    for v in ["one", "two"] {
        let mut m = Mutation::new();
        m.set(t, &ping, &s(v)).unwrap();
        w.nodes[2].engine.commit(m).unwrap();
        w.tick();
        w.tell();
    }
    let fires = |w: &World| w.nodes[1].engine.places(&[(t, ping.clone())], osis_engine::engine::listing::CommitFrom::Oldest, usize::MAX).len();
    assert_eq!(fires(&w), 2);
    w.says("t", "#1", Some(true));
    w.says("u", "#1", Some(true));
    assert_eq!(fires(&w), 2);
    w.nodes[1].restart(1).unwrap();
    assert_eq!((fires(&w), w.nodes[1].engine.kept_copies().len()), (2, 2));
    let root = w.nodes[1].engine.root();
    let mut m = Mutation::new();
    m.op(root, &ct::HOLDS, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Remove(osis_base::Value::Strong(t)) }).unwrap();
    w.nodes[1].engine.commit(m).unwrap();
    w.nodes[1].engine.role_duties().unwrap();
    assert_eq!((w.reads(1, "t"), fires(&w)), (None, 0));
    w.all_read("u", &[1], "another value");
    assert!(!w.device_has(1, FIRST));
}

// What ends in a copy ends there too
#[test]
fn a_copy_ages() {
    let mut w = read_by("#1");
    let t = w.is("t");
    let now = w.nodes[0].engine.wall().0;
    let mut m = Mutation::new();
    m.set(t, &REG, &s("a brief value")).unwrap();
    m.expires(t, &REG, Time(now + 3 * HOUR)).unwrap();
    w.nodes[0].engine.commit(m).unwrap();
    w.tick();
    w.tell();
    w.says("t", "#1", Some(true));
    w.all_read("t", &[1], "a brief value");
    w.nodes.iter_mut().for_each(|p| { p.clock.advance(4 * HOUR); p.tick().unwrap(); });
    assert!(!w.device_has(1, "a brief value"));
    w.all_read("t", &[1], FIRST);
}

/// A copy of `t` at node 1, held from `H` alone, which admins 0 and 2 share with it.
fn held_from_h() -> World {
    let mut w = World::new(3);
    w.make(0, "t", "#0", &[]);
    w.make(0, "H", "#0", &[1, 2]);
    let (t, h) = (w.is("t"), w.is("H"));
    let mut m = Mutation::new();
    m.op(h, &ct::HOLDS, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Add(osis_base::Value::Strong(t)) }).unwrap();
    w.nodes[0].engine.commit(m).unwrap();
    w.tick();
    w.tell();
    w.given(&[("H", "#1", Read), ("H", "#2", Admin), ("t", "#1", Read)]);
    w.writes(0, "t", FIRST).unwrap();
    w.tell();
    w.says("t", "#1", Some(true));
    w.all_read("t", &[1], FIRST);
    assert_eq!(w.nodes[1].engine.kept_copies().len(), 1);
    w
}

// §13 It ends: while what holds a copy is pending on a fork nobody can say that nothing holds it
#[test]
fn a_copy_stays_while_what_holds_it_waits_on_a_fork() {
    let mut w = held_from_h();
    let [zero, two] = w.crosses("H", [(0, "#2"), (2, "#0")]);
    w.nodes[1].engine.begin_batch();
    w.hears(1, &[two, zero].concat());
    w.nodes[1].engine.end_batch().unwrap();
    assert!(w.nodes[1].engine.pending_on_a_fork(&w.is("H")));
    w.nodes[1].engine.role_duties().unwrap();
    let side = w.nodes[1].engine.forks_held().concat()[0].clone();
    w.nodes[1].engine.choose(side.commit, side.actor).unwrap();
    w.nodes[1].engine.role_duties().unwrap();
    w.all_read("t", &[1], FIRST);
}

// and one held from a thing that is lost too stays with the copy of that
#[test]
fn a_copy_stays_with_the_copy_that_holds_it() {
    for keeps in [true, false] {
        let mut w = held_from_h();
        w.says("H", "#1", Some(keeps));
        w.nodes[1].engine.role_duties().unwrap();
        assert_eq!((w.reads(1, "t").is_some(), w.device_has(1, FIRST)), (keeps, keeps));
    }
}
