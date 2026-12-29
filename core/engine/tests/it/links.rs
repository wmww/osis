//! Links (spec/links.md): a stranger takes the target up by the link's actor, joins, and stays by its own grant; what ends a
//! link, for whom.

use crate::common::ear::Act;
use crate::common::world::World;
use crate::common::*;
use osis_base::{Role, Time};
use osis_blob::ShareLink;
use osis_engine::Error;
use osis_engine::flows::Ending;
use osis_engine::flows::LinkSpec;
use osis_engine::sync::Unit;

use Role::*;

const HOUR: u64 = 3_600_000;

/// Node 0 shares `t`, minted with the actor F of the account `A` it has with node 1, by a link kept at their home `H`: nodes 2 and 3
/// know nothing of it.
pub fn shared_by(spec: impl FnOnce(&mut LinkSpec)) -> (World, ShareLink) {
    let mut w = World::new(4);
    w.make(0, "A", "#0", &[1]);
    w.grants(0, "A", "#1", Admin);
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(0, "H", "F", &[1]);
    w.make(0, "t", "F", &[1]);
    w.writes(0, "t", "one").unwrap();
    let mut s = LinkSpec { target: w.is("t"), role: Write, until: None, peers: Vec::new(), single_use: false };
    spec(&mut s);
    let home = w.is("H");
    let (link, keep, _) = w.nodes[0].engine.create_link(&home, &s).unwrap();
    w.actors.insert("L", ShareLink::actor(&link.seed).1.id());
    [0, 1].into_iter().for_each(|i| w.has_link(i, &link));
    w.did(0, Act::Role(w.is("t"), w.who("L"), Some(s.role)));
    w.things.insert("the seed", keep);
    w.after(1_000);
    w.tell();
    (w, link)
}

impl World {
    fn after(&self, ms: u64) {
        self.nodes.iter().for_each(|p| p.clock.advance(ms));
    }

    pub fn follows(&mut self, i: usize, link: &ShareLink) {
        self.nodes[i].engine.follow_link(link).unwrap();
        self.has_link(i, link);
        self.tell();
    }

    fn unfollows(&mut self, i: usize, link: &ShareLink) {
        self.nodes[i].engine.unfollow_link(&ShareLink::actor(&link.seed).1.id()).unwrap();
    }

    pub fn joins(&mut self, i: usize, link: &ShareLink) -> Result<(), Error> {
        let e = &mut self.nodes[i].engine;
        let (me, root) = (e.node_actor(), e.root());
        e.redeem(link, root, link.single_use)?;
        self.unfollows(i, link);
        self.did(i, Act::Role(link.target, me, Some(Write)));
        if link.single_use {
            self.did(i, Act::Role(link.target, ShareLink::actor(&link.seed).1.id(), None));
        }
        self.tick();
        Ok(())
    }

    /// Node `i` ends the link: `others`, by whom it was handed on, and each of nodes 2 and 3 whose join it has not heard go with it.
    fn ends(&mut self, i: usize, others: &[&str]) {
        let (l, t) = (self.who("L"), self.is("t"));
        self.nodes[i].engine.end_link(&l).unwrap();
        let late = ["#2", "#3"].into_iter().map(|n| self.who(n)).filter(|a| !self.ear.knows(i, &t, a));
        let gone = late.chain(others.iter().map(|n| self.who(n))).chain([l]).collect();
        self.did(i, Act::End(t, gone));
        self.tick();
    }

    /// Node `who`'s role on the target as node `i` reads it.
    pub fn joined(&self, i: usize, who: usize) -> Option<Role> {
        self.nodes[i].engine.core.role_now(&self.nodes[who].engine.node_actor(), &self.is("t"))
    }

    /// Whether node `i` is to end the link once a pass of the target has ended.
    fn due(&mut self, i: usize) -> bool {
        let (l, t) = (self.who("L"), self.is("t"));
        let e = &mut self.nodes[i].engine;
        assert_ne!(e.end_due(&Ending::Link(l)).unwrap(), Some(true), "before a pass");
        let p = e.begin_pass();
        e.note_complete_pass(&Unit::Thing(t), p).unwrap();
        e.end_due(&Ending::Link(l)).unwrap() == Some(true)
    }

    fn told(&mut self, i: usize) -> Vec<String> {
        self.nodes[i].engine.noted().into_iter().map(|(n, _)| format!("{:?}", n.kind)).collect()
    }
}

// §2 Redeem, §1 Bearer use: who follows a link reads the target and writes nothing of it; joined, it holds it by its own grant,
// writes, and needs the seed no more
#[test]
fn a_stranger_joins_by_a_link() {
    let (mut w, link) = shared_by(|_| ());
    assert!(!w.nodes[2].engine.redeemable(&link));
    w.follows(2, &link);
    assert_eq!(w.reads(2, "t").as_deref(), Some("one"));
    assert!(matches!(w.writes(2, "t", "as a bearer"), Err(Error::Permission { .. })));
    w.joins(2, &link).unwrap();
    w.tell();
    assert_eq!(w.joined(0, 2), Some(Write));
    w.writes(2, "t", "joined").unwrap();
    w.tell();
    for i in [0, 1, 2] {
        assert_eq!(w.reads(i, "t").as_deref(), Some("joined"), "node {i}");
    }
    assert_eq!(w.reads(3, "t"), None);
    // one that stops before it joined keeps nothing
    w.follows(3, &link);
    assert!(w.reads(3, "t").is_some());
    w.unfollows(3, &link);
    w.tell();
    assert_eq!(w.reads(3, "t"), None);
    w.shut();
}

// §4: a link of one use: the first join ends it; of two that raced, the sharer's revoke keeps the one it had, and the other reads
// nothing written after
#[test]
fn a_link_of_one_use_joined_twice() {
    let (mut w, link) = shared_by(|s| s.single_use = true);
    w.follows(2, &link);
    w.follows(3, &link);
    w.joins(2, &link).unwrap();
    w.away = [3].into();
    w.sync(0);
    w.joins(3, &link).unwrap();
    assert!(w.due(0));
    w.ends(0, &[]);
    w.away.clear();
    w.tell();
    for i in [0, 1, 2] {
        assert_eq!((w.joined(i, 2), w.joined(i, 3)), (Some(Write), None), "node {i}");
    }
    let seed = w.is("the seed");
    assert!(!w.nodes[0].engine.closure_holds(&seed), "its seed goes with it");
    assert!(w.nodes[0].engine.held_links().unwrap().is_empty());
    w.writes(0, "t", "two").unwrap();
    w.tell();
    assert_eq!(w.reads(2, "t").as_deref(), Some("two"));
    assert_ne!(w.reads(3, "t").as_deref(), Some("two"));
    assert!(w.joins(3, &link).is_err());
    w.shut();
}

// §1 End date, §4: past its end date a link joins nobody who is honest, and either node of the sharer ends it: what was joined by
// then and seen stays, with no word to the joiner, and so when the sharer's keys are replaced; a join not seen, signed back in time, is none
#[test]
fn a_join_outlives_its_link_and_its_granters_keys() {
    let until = Time(T0.0 + 5 * HOUR);
    let (mut w, link) = shared_by(|s| s.until = Some(until));
    assert_eq!(ShareLink::from_text(&link.to_text().unwrap()).unwrap().until, Some(until));
    w.follows(2, &link);
    w.follows(3, &link);
    w.joins(2, &link).unwrap();
    w.tell();
    let l = w.who("L");
    assert_eq!(w.nodes[1].engine.end_due(&Ending::Link(l)).unwrap(), None, "not before it ended");
    // node 3's clock stands still
    (0..3).for_each(|i| w.nodes[i].clock.advance(6 * HOUR));
    w.nodes.iter_mut().for_each(|p| p.tick().unwrap());
    assert!(w.nodes[0].engine.link_ended(&link) && !w.nodes[0].engine.redeemable(&link));
    assert!(w.due(1), "any node acting as the sharer");
    w.joins(3, &link).unwrap();
    w.ends(1, &[]);
    w.tell();
    for i in [0, 1, 2] {
        assert_eq!((w.joined(i, 2), w.joined(i, 3)), (Some(Write), None), "node {i}");
    }
    w.revokes(0, "A", "#1").unwrap();
    w.away = [1].into();
    w.tell();
    w.writes(0, "t", "two").unwrap();
    w.tell();
    assert_eq!((w.joined(0, 2), w.joined(2, 2)), (Some(Write), Some(Write)));
    assert_eq!(w.reads(2, "t").as_deref(), Some("two"));
    assert_ne!(w.reads(3, "t").as_deref(), Some("two"));
    assert_eq!(w.told(2), Vec::<String>::new());
    w.shut();
}

// §4: a link ends with every actor its may-grant was handed on to: whom one of these let in before stays as any joiner does, and
// nobody comes after
#[test]
fn a_link_handed_on_ends_whole() {
    let (mut w, link) = shared_by(|_| ());
    w.follows(2, &link);
    let (second, record) = handed_on(&link);
    let (l, l2, t) = (w.who("L"), record.id(), w.is("t"));
    w.actors.insert("L2", l2);
    let g = osis_schema::core_types::Grant { may_grant: true, ..grant(Write) };
    let e = &mut w.nodes[2].engine;
    let pass = e.open_pass();
    e.learn_records(vec![osis_commit::Record::Actor(record)]).unwrap();
    e.grant_as(l, t, l2, &g).unwrap();
    e.close_pass(pass).unwrap();
    w.did(2, Act::Role(t, l2, Some(Write)));
    w.has_link(2, &second);
    w.tick();
    w.joins(2, &link).unwrap();
    w.tell();
    w.follows(3, &second);
    w.joins(3, &second).unwrap();
    w.tell();
    w.ends(0, &["L2"]);
    w.tell();
    assert_eq!((w.joined(0, 2), w.joined(0, 3)), (Some(Write), Some(Write)));
    for i in 0..4 {
        assert!(!w.nodes[i].engine.redeemable(&second) && !w.nodes[i].engine.redeemable(&link), "node {i}");
    }
    w.shut();
}

// spec/validity.md §1.5: two nodes of the sharer end a link, one having received a join the other had not: neither revoked the
// other, so neither is to wait on a side of a fork
#[test]
fn a_link_ended_by_two_is_no_fork() {
    let (mut w, link) = shared_by(|_| ());
    w.follows(2, &link);
    w.joins(2, &link).unwrap();
    w.sync(0);
    for i in [0, 1] {
        w.ends(i, &[]);
    }
    w.tell();
    assert_eq!([0, 1].map(|i| w.role(i, "t")), [Some(Admin); 2]);
    assert_eq!(w.joined(0, 2), w.joined(1, 2));
    assert!(w.nodes[0].engine.forks_held().is_empty());
}

// §4 Ending revoke: a link handed on, ended by two nodes of the sharer, each having received another join: neither the link nor what it
// was handed on to works after, and each joiner stays that one of the two had
#[test]
fn a_link_handed_on_and_ended_by_two() {
    let (mut w, link) = shared_by(|_| ());
    w.follows(2, &link);
    w.follows(3, &link);
    let (second, record) = handed_on(&link);
    let (l, l2, t) = (w.who("L"), record.id(), w.is("t"));
    w.actors.insert("L2", l2);
    let handed = w.made_by(2, |w| {
        let e = &mut w.nodes[2].engine;
        let pass = e.open_pass();
        e.learn_records(vec![osis_commit::Record::Actor(record)]).unwrap();
        e.grant_as(l, t, l2, &osis_schema::core_types::Grant { may_grant: true, ..grant(Write) }).unwrap();
        e.close_pass(pass).unwrap();
        w.did(2, Act::Role(t, l2, Some(Write)));
        w.has_link(2, &second);
    });
    w.tick();
    // node 0 hears of the first join and of what it was handed on to, node 1 of the second join alone
    w.joins(2, &link).unwrap();
    w.joins(3, &link).unwrap();
    w.away = [1, 3].into();
    w.sync(0);
    w.away = [0, 2].into();
    w.sync(1);
    assert!(!handed.is_empty() && w.nodes[0].engine.grantable(&l2));
    w.away.clear();
    w.ends(0, &["L2"]);
    w.ends(1, &[]);
    w.tell();
    for i in [0, 1] {
        assert_eq!(w.role(i, "t"), Some(Admin), "node {i}");
        assert!(w.nodes[i].engine.forks_held().is_empty(), "node {i}");
        assert_eq!([l, l2].map(|a| w.nodes[i].engine.core.role_now(&a, &t)), [None, None], "node {i}");
        assert_eq!((w.joined(i, 2), w.joined(i, 3)), (w.joined(0, 2), w.joined(0, 3)), "node {i}");
    }
    assert_eq!((w.joined(0, 2), w.joined(0, 3)), (Some(Write), Some(Write)), "each had by one of them");
    for i in [2, 3] {
        assert!(!w.nodes[i].engine.redeemable(&second) && !w.nodes[i].engine.redeemable(&link), "node {i}");
    }
}

// §4: an admin of the target that has no seed revokes the link's actor as any: nobody joins by it after, who had joined and was heard of
// stays, and the sharer has but the seed to let go
#[test]
fn a_link_ended_by_one_without_its_seed() {
    let (mut w, link) = shared_by(|_| ());
    w.follows(2, &link);
    w.joins(2, &link).unwrap();
    w.tell();
    w.grants(0, "t", "#2", Admin);
    w.follows(3, &link);
    assert!(w.nodes[2].engine.held_links().unwrap().is_empty());
    let late = w.made_by(3, |w| w.joins(3, &link).unwrap());
    let (l, t) = (w.who("L"), w.is("t"));
    w.nodes[2].engine.lower(&t, &osis_engine::flows::Lowering { actor: l, new: None, retain: None }).unwrap();
    let gone = [l, w.who("#3")].into();
    w.did(2, Act::End(t, gone));
    w.tick();
    [0, 2].into_iter().for_each(|i| w.hears(i, &late));
    w.tell();
    for i in [0, 1, 2] {
        assert_eq!((w.joined(i, 2), w.joined(i, 3)), (Some(Admin), None), "node {i}");
    }
    assert!((0..4).all(|i| !w.nodes[i].engine.redeemable(&link)));
    assert_eq!(w.nodes[0].engine.end_due(&Ending::Link(l)).unwrap(), Some(false), "once it heard all");
    assert!(w.nodes[0].engine.end(&Ending::Link(l)).unwrap().commits.is_empty(), "nobody is lowered again");
    w.tell();
    assert!(w.nodes[0].engine.held_links().unwrap().is_empty());
    w.writes(2, "t", "after").unwrap();
    w.tell();
    assert_ne!(w.reads(3, "t").as_deref(), Some("after"));
    w.shut();
}

// spec/keys.md §9 What goes: a join by a link of read is its author's to make as it seals its own grant alone. What its seals were goes as
// spent, and the join stands, opened again too, and for who comes later
#[test]
fn a_join_stands_once_its_seals_went() {
    let (mut w, link) = shared_by(|s| s.role = Read);
    w.follows(2, &link);
    let join = w.made_by(2, |w| w.joins(2, &link).unwrap());
    w.tell();
    let t = w.is("t");
    let join = join.iter().find(|p| w.nodes[2].engine.header(&p.id).unwrap().things().contains(&t)).unwrap().id;
    for v in ["two", "three", "four"] {
        w.grants(0, "t", "#3", Read);
        w.tell();
        w.revokes(0, "t", "#3").unwrap();
        w.writes(0, "t", v).unwrap();
        w.tell();
    }
    assert!(w.nodes[0].engine.role_commits_dropped() > 0);
    for i in [0, 1, 2] {
        w.nodes[i].restart(1).unwrap();
        assert_eq!(w.joined(i, 2), Some(Read), "node {i}");
        let e = &w.nodes[i].engine;
        assert!((0..e.header(&join).unwrap().aspects.len()).all(|ai| e.part_valid(&join, ai) == Some(true)), "node {i}");
    }
    w.nodes[3].engine.hold(osis_base::Strong(t)).unwrap();
    w.grants(0, "t", "#3", Read);
    w.tell();
    assert_eq!(w.joined(3, 2), Some(Read));
    w.all_read("t", &[2, 3], "four");
    w.shut();
}

/// Another link of the same target, of a seed whoever held `link` made up, and its actor's record.
fn handed_on(link: &ShareLink) -> (ShareLink, osis_base::ActorRecord) {
    let seed = osis_crypto::Secret32::from_bytes([8; 32]);
    (ShareLink { seed: seed.clone(), ..link.clone() }, ShareLink::actor(&seed).1)
}

// spec/permissions.md §2.5: node 1 may let others write T, lets node 2 in and leaves; on a copy of it, it had let node 3 in too, which nobody hears of.
// Node 0, T's admin, closes that once it heard all there is, or by letting node 1 in `again`; then the copy's grant comes. Node 1 keeps the new role
#[test]
fn who_left_is_closed_once() {
    for again in [false, true] {
        let mut w = World::new(4);
        w.make(0, "T", "#0", &[1, 2, 3]);
        w.grants_with(0, "T", "#1", &osis_schema::core_types::Grant { may_grant: true, ..grant(Write) }, osis_engine::flows::grants::History::All);
        w.tell();
        let (t, one) = (w.is("T"), w.who("#1"));
        w.grants(1, "T", "#2", Write);
        let (three, pass) = (w.who("#3"), w.nodes[1].engine.open_pass());
        w.show(1, three);
        let mut copy = w.nodes[1].copy().unwrap();
        w.nodes[1].engine.close_pass(pass).unwrap();
        let had: std::collections::BTreeSet<_> = copy.engine.commit_ids().into_iter().collect();
        copy.engine.grant(&t, three, &grant(Write)).unwrap();
        let late: Vec<_> = copy.engine.commit_ids().into_iter().filter(|c| !had.contains(c)).map(|c| copy.engine.package(&c).unwrap().unwrap()).collect();
        w.tell();
        w.tick();
        // (nobody asks one who left for anything)
        let leave = w.made_by(1, |w| w.revokes(1, "T", "#1").unwrap());
        [0, 2].into_iter().for_each(|i| w.hears(i, &leave));
        w.tell();
        assert_eq!(w.nodes[0].engine.left_open().unwrap(), [(t, one)]);
        let left = Ending::Left(t, one);
        let e = &mut w.nodes[0].engine;
        if again {
            e.grant(&t, one, &grant(Write)).unwrap();
        } else {
            assert_eq!(e.end_due(&left).unwrap(), Some(false), "before a pass");
            let p = e.begin_pass();
            e.note_complete_pass(&Unit::Thing(t), p).unwrap();
            assert_eq!(e.end_due(&left).unwrap(), Some(true));
            e.end(&left).unwrap();
        }
        assert!(e.left_open().unwrap().is_empty());
        w.tick();
        w.tell();
        late.iter().for_each(|p| crate::attack::show(&mut w, &[0, 2], p));
        w.tell();
        for i in [0, 2] {
            let of = [1, 2, 3].map(|n| w.nodes[i].engine.core.role_now(&w.who(&format!("#{n}")), &t));
            assert_eq!(of, [again.then_some(Write), Some(Write), None], "node {i}, let in again: {again}");
        }
    }
}
