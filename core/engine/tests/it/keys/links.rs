//! Links (spec/links.md): a stranger takes K and the target up by the link's key actor, joins, and stays by its own
//! grant; what ends a link, for whom.

use super::*;
use osis_base::Time;
use osis_blob::ShareLink;
use osis_engine::flows::LinkSpec;

const HOUR: u64 = 3_600_000;

/// Node 0 shares `t`, which it wrote, by a link: nodes 2 and 3 know nothing of it; node 1 is another admin of the
/// account thing `S` the link is made with.
fn shared_by(spec: impl FnOnce(&mut LinkSpec)) -> (World, ShareLink) {
    let mut w = World::new(4);
    w.make(&["S", "t"]);
    w.grants(0, "S", "#1", Admin);
    w.grants(0, "t", "S", Admin);
    w.writes(0, "t", "one").unwrap();
    let t = w.things["t"];
    for i in [2, 3] {
        w.nodes[i].engine.unhold(Strong(t)).unwrap();
    }
    let mut spec_ = LinkSpec { target: t, role: Write, until: None, peers: Vec::new(), single_use: false };
    spec(&mut spec_);
    let s = w.things["S"];
    let (link, keep, _) = w.nodes[0].engine.create_link(&s, &spec_).unwrap();
    w.things.insert("K", link.k);
    w.things.insert("the seed", keep);
    w.tell();
    (w, link)
}

impl World {
    fn follows(&mut self, i: usize, link: &ShareLink) {
        self.nodes[i].engine.follow_link(link).unwrap();
        // who saw the seed has it for good
        self.ears.acts_as(i, &osis_crypto::KeyActor::from_seed(&link.seed));
        self.tell();
    }

    fn joins(&mut self, i: usize, link: &ShareLink) -> Result<(), Error> {
        let me = self.node(i);
        self.nodes[i].engine.redeem(link, me, link.single_use)?;
        self.nodes[i].engine.unfollow_link(&link.k)?;
        self.nodes.iter().for_each(|p| p.clock.advance(1_000));
        Ok(())
    }

    fn on_link(&self, i: usize, who: usize) -> bool {
        self.nodes[i].engine.roster(&self.things["K"]).contains_key(&Actor::Thing(self.node(who)))
    }

    /// Whether node `i` is to end the link once a pass of K has ended.
    fn due(&mut self, i: usize) -> bool {
        let k = self.things["K"];
        let e = &mut self.nodes[i].engine;
        assert_ne!(e.link_end_due(&k).unwrap(), Some(true), "before a pass");
        let p = e.begin_pass();
        e.note_complete_pass(&Unit::thing(k), p).unwrap();
        e.link_end_due(&k).unwrap() == Some(true)
    }

    /// Node `i`, following `link`, hands its may-grant on to a key of its own making: the link by that key.
    fn hands_on(&mut self, i: usize, link: &ShareLink, seed: u8) -> ShareLink {
        let seed = osis_crypto::Secret32::from_bytes([seed; 32]);
        let key = osis_crypto::KeyActor::from_seed(&seed);
        let g = osis_schema::core_types::Grant { may_grant: true, keys: Some(key.keys().clone()), ..grant(Write) };
        self.nodes[i].engine.grant_as(link.k, link.k, Actor::Key(key.id()), &g).unwrap();
        ShareLink { seed, ..link.clone() }
    }

    /// Whether anyone may add actors to the link's thing, as each of the nodes `at` reads it.
    fn open(&self, at: &[usize]) -> Vec<bool> {
        at.iter().map(|i| !self.nodes[*i].engine.link_adders(&self.things["K"]).unwrap().1.is_empty()).collect()
    }

    fn after(&self, ms: u64) {
        self.nodes.iter().for_each(|p| p.clock.advance(ms));
    }
}

// §2 Redeem, §1 Bearer use: who follows a link reads the target and writes nothing of it; joined, it holds both by
// its own grant, writes, and needs the seed no more.
#[test]
fn a_stranger_joins_by_a_link() {
    let (mut w, link) = shared_by(|_| ());
    assert!(!w.nodes[2].engine.redeemable(&link));
    w.follows(2, &link);
    assert_eq!(w.reads(2, "t").as_deref(), Some("one"));
    assert!(matches!(w.writes(2, "t", "as a bearer"), Err(Error::Permission { .. })));
    w.joins(2, &link).unwrap();
    w.tell();
    assert!(w.on_link(0, 2));
    w.writes(2, "t", "joined").unwrap();
    w.tell();
    for i in [0, 1, 2] {
        assert_eq!(w.reads(i, "t").as_deref(), Some("joined"), "node {i}");
    }
    assert_eq!(w.reads(3, "t"), None);
    // one that stops before it joined keeps nothing
    w.follows(3, &link);
    assert!(w.reads(3, "t").is_some());
    w.nodes[3].engine.unfollow_link(&link.k).unwrap();
    w.tell();
    assert_eq!(w.reads(3, "t"), None);
    let c = w.writes(0, "t", "later").unwrap();
    w.tell();
    assert_eq!(w.reads(3, "t"), None);
    assert!(w.hears(3, &c), "who saw the seed reads until the link ends");
}

// spec/validity.md §5.4: a fork on a link's thing, heard of whole, leaves who redeems the link its target, and the join.
#[test]
fn a_link_redeemed_while_two_of_its_admins_revoke_each_other() {
    let (mut w, link) = shared_by(|_| ());
    for i in [1, 3] {
        w.nodes[i].engine.hold(Strong(link.k)).unwrap();
    }
    w.given(&[("K", "#1", Admin), ("K", "#3", Admin)]);
    for (by, who) in [(1, 3), (3, 1)] {
        let actor = Actor::Thing(w.node(who));
        w.nodes[by].engine.lower(&link.k, &Lowering { actor, new: None, retain: None }).unwrap();
    }
    w.note();
    w.nodes[2].engine.follow_link(&link).unwrap();
    w.ears.acts_as(2, &osis_crypto::KeyActor::from_seed(&link.seed));
    w.nodes[2].engine.begin_batch();
    w.sync(2);
    w.nodes[2].engine.end_batch().unwrap();
    let forks = w.nodes[2].engine.forks_held();
    assert!(!forks.is_empty() && forks.iter().flatten().all(|t| !t.stands), "it takes no side");
    assert!(!w.nodes[2].engine.pending_on_a_fork(&w.things["t"]) && w.reads(2, "t").is_some());
    w.joins(2, &link).unwrap();
}

// §2: a link is worth what K's grant on the target it names is, whatever its text says.
#[test]
fn a_link_naming_another_target() {
    let (mut w, link) = shared_by(|_| ());
    w.make(&["u"]);
    let lie = ShareLink { target: w.things["u"], seed: link.seed.clone(), k: link.k, peers: Vec::new(), until: None, single_use: false };
    w.follows(2, &lie);
    assert!(!w.nodes[2].engine.redeemable(&lie));
    assert!(w.joins(2, &lie).is_err());
    assert_eq!(w.reads(2, "u"), None);
}

// §4: a link of one use: the first join ends it; of two that raced, the sharer's removal keeps the one it had, and
// the other reads nothing written after.
#[test]
fn a_link_of_one_use_joined_twice() {
    let (mut w, link) = shared_by(|s| s.single_use = true);
    w.follows(2, &link);
    w.follows(3, &link);
    w.joins(2, &link).unwrap();
    w.note();
    w.sync(0);
    w.joins(3, &link).unwrap();
    assert!(w.due(0));
    w.nodes[0].engine.end_link(&link.k).unwrap();
    w.after(1_000);
    w.tell();
    for i in [0, 1, 2] {
        assert!(w.on_link(i, 2) && !w.on_link(i, 3), "node {i}");
    }
    let seed = w.things["the seed"];
    assert!(!w.nodes[0].engine.closure_holds(&seed), "its seed goes with it");
    assert!(w.nodes[0].engine.held_links().unwrap().is_empty());
    let c = w.writes(0, "t", "two").unwrap();
    w.tell();
    assert_eq!(w.reads(2, "t").as_deref(), Some("two"));
    assert!(!w.hears(3, &c), "the one left out reads on");
    assert!(w.joins(3, &link).is_err());
    assert!(!w.due(0), "done once");
}

// §1 End date, §4: past its end date a link joins nobody who is honest, and either node of the sharer ends it: what
// was joined by then and seen stays, a join it had not seen, signed back in time, is none.
#[test]
fn a_link_that_ended() {
    let until = Time(T0.0 + 5 * HOUR);
    let (mut w, link) = shared_by(|s| s.until = Some(until));
    assert_eq!(ShareLink::from_text(&link.to_text().unwrap()).unwrap().until, Some(until));
    w.follows(2, &link);
    w.follows(3, &link);
    w.joins(2, &link).unwrap();
    w.tell();
    assert!(!w.due(1), "not before it ended");
    // node 3's clock stands still
    (0..3).for_each(|i| w.nodes[i].clock.advance(6 * HOUR));
    w.nodes.iter_mut().for_each(|p| p.tick().unwrap());
    assert!(w.nodes[0].engine.link_ended(&link) && !w.nodes[0].engine.redeemable(&link) && w.joins(0, &link).is_err());
    assert!(w.due(1), "any node acting as the sharer's thing");
    w.joins(3, &link).unwrap();
    w.nodes[1].engine.end_link(&link.k).unwrap();
    w.tell();
    for i in [0, 1, 2] {
        assert!(w.on_link(i, 2) && !w.on_link(i, 3), "node {i}");
    }
    let c = w.writes(0, "t", "two").unwrap();
    w.tell();
    assert!(!w.hears(3, &c));
    assert_eq!(w.reads(2, "t").as_deref(), Some("two"));
}

// §3: K's grant on the target gone, who joined by the link leaves K; §4: a joiner removed with the link cannot come
// back by its seed.
#[test]
fn a_joiner_goes() {
    let (mut w, link) = shared_by(|_| ());
    w.follows(2, &link);
    w.joins(2, &link).unwrap();
    w.tell();
    assert!(!w.nodes[2].engine.joined_link_ended(&link.k));
    let mut x = w.copy();
    x.removes(0, "t", "K");
    x.tell();
    assert!(x.nodes[2].engine.joined_link_ended(&link.k));
    x.nodes[2].engine.leave_link(&link.k).unwrap();
    x.tell();
    assert!(!x.on_link(0, 2));
    let c = x.writes(0, "t", "two").unwrap();
    x.tell();
    assert!(!x.hears(2, &c));
    // removed by name, with the link's key
    let two = w.node(2);
    w.nodes[0].engine.remove_joiner(&link.k, two, None).unwrap();
    w.after(1_000);
    w.tell();
    assert!(!w.on_link(1, 2) && w.nodes[1].engine.held_links().unwrap().is_empty());
    w.follows(2, &link);
    assert!(w.joins(2, &link).is_err());
    let c = w.writes(0, "t", "two").unwrap();
    w.tell();
    assert!(!w.hears(2, &c));
}

// §4: a link ends with every key its may-grant was handed on to, those the sharer never heard of too: whom such a
// key let in before stays as any joiner does, and nobody comes after.
#[test]
fn a_link_handed_on_ends_whole() {
    let (mut w, link) = shared_by(|s| s.single_use = true);
    w.follows(2, &link);
    let second = w.hands_on(2, &link, 8);
    w.joins(2, &link).unwrap();
    w.tell();
    assert_eq!(w.open(&[0, 1]), [true; 2]);
    let mut x = w.copy();
    // the second key hands on to a third as the link ends: the two cross
    w.follows(3, &second);
    let third = w.hands_on(3, &second, 9);
    assert!(w.due(0));
    w.nodes[0].engine.end_link(&link.k).unwrap();
    w.after(1_000);
    w.tell();
    assert_eq!(w.open(&[0, 1, 2]), [false; 3]);
    for l in [&link, &second, &third] {
        w.nodes[3].engine.follow_link(l).unwrap();
        w.tell();
        assert!(!w.nodes[3].engine.redeemable(l));
        w.nodes[3].engine.unfollow_link(&l.k).unwrap();
    }
    let c = w.writes(0, "t", "two").unwrap();
    w.tell();
    assert!(!w.hears(3, &c));
    assert_eq!(w.reads(2, "t").as_deref(), Some("two"));
    // let in by the second key before the end
    x.follows(3, &second);
    x.joins(3, &second).unwrap();
    x.tell();
    x.nodes[0].engine.end_link(&link.k).unwrap();
    x.after(1_000);
    x.tell();
    assert!(x.on_link(0, 3));
    assert_eq!(x.open(&[0, 1, 2, 3]), [false; 4]);
}

// §4: two nodes of the sharer end it apart, one having heard of a second key and one not, whichever is first.
#[test]
fn a_link_handed_on_ended_by_two() {
    for first in [0, 1] {
        let (mut w, link) = shared_by(|_| ());
        w.follows(2, &link);
        let second = w.hands_on(2, &link, 8);
        w.note();
        w.sync(first);
        w.after(1_000);
        w.nodes[first].engine.end_link(&link.k).unwrap();
        w.after(1_000);
        w.nodes[1 - first].engine.end_link(&link.k).unwrap();
        w.tell();
        assert_eq!(w.open(&[0, 1]), [false; 2]);
        w.follows(3, &second);
        assert!(w.joins(3, &second).is_err());
        let c = w.writes(1 - first, "t", "two").unwrap();
        w.tell();
        assert!(!w.hears(3, &c));
    }
}

// §4: an admin of the link's thing that has not its seed ends it all the same.
#[test]
fn a_link_ended_without_its_seed() {
    let (mut w, link) = shared_by(|_| ());
    w.grants(0, "K", "#3", Admin);
    w.nodes[3].engine.hold(Strong(link.k)).unwrap();
    w.tell();
    assert!(w.nodes[3].engine.held_links().unwrap().is_empty());
    w.nodes[3].engine.end_link(&link.k).unwrap();
    w.after(1_000);
    w.tell();
    assert_eq!(w.open(&[0, 1, 3]), [false; 3]);
    w.follows(2, &link);
    assert!(!w.nodes[2].engine.redeemable(&link));
}

// spec/validity.md §1.5: two nodes of the sharer end a link past its end date, one having received a join the other had
// not: neither removed the other, so neither is to wait on a side of a fork.
#[test]
fn a_link_ended_by_two_is_no_fork() {
    let until = Time(T0.0 + 5 * HOUR);
    let (mut w, link) = shared_by(|s| s.until = Some(until));
    w.follows(2, &link);
    w.joins(2, &link).unwrap();
    w.note();
    w.sync(0);
    w.after(6 * HOUR);
    for i in [0, 1] {
        w.nodes[i].engine.end_link(&link.k).unwrap();
        w.after(1_000);
    }
    w.tell();
    let t = w.things["t"];
    assert_eq!([0, 1].map(|i| w.nodes[i].engine.node_role(&t)), [Some(Admin); 2]);
    assert_eq!(w.on_link(0, 2), w.on_link(1, 2));
}
