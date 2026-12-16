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

    /// The links node `i` is to finalize once a pass of K has ended.
    fn due(&mut self, i: usize) -> Vec<osis_base::KeyActorId> {
        let k = self.things["K"];
        let e = &mut self.nodes[i].engine;
        assert!(e.link_finalize_due(&k).unwrap().is_empty(), "before a pass");
        let p = e.begin_pass();
        e.note_complete_pass(&Unit::thing(k), p).unwrap();
        e.link_finalize_due(&k).unwrap()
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

// §2: a link is worth what K's grant on the target it names is, whatever its text says.
#[test]
fn a_link_naming_another_target() {
    let (mut w, link) = shared_by(|_| ());
    w.make(&["u"]);
    let lie = ShareLink { target: w.things["u"], seed: link.seed.clone(), k: link.k, peers: Vec::new(), single_use: false };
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
    let due = w.due(0);
    let k = link.k;
    assert_eq!(due.len(), 1);
    w.nodes[0].engine.finalize_link(&k, &due[0]).unwrap();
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
    assert!(w.due(0).is_empty(), "done once");
}

// §4 Finalized: past its `until` a link joins nobody, and either node of the sharer ends it: what was joined in time
// and seen stays, a join signed back in time after that is none.
#[test]
fn a_link_that_ended() {
    let until = Time(T0.0 + 5 * HOUR);
    let (mut w, link) = shared_by(|s| s.until = Some(until));
    w.follows(2, &link);
    w.follows(3, &link);
    w.joins(2, &link).unwrap();
    w.tell();
    assert!(w.due(1).is_empty(), "not before it ended");
    // node 3's clock stands still
    (0..3).for_each(|i| w.nodes[i].clock.advance(6 * HOUR));
    w.nodes.iter_mut().for_each(|p| p.tick().unwrap());
    assert!(w.nodes[0].engine.link_ended(&link));
    let due = w.due(1);
    assert_eq!(due.len(), 1, "any node acting as the sharer's thing");
    w.joins(3, &link).unwrap();
    w.nodes[1].engine.finalize_link(&link.k, &due[0]).unwrap();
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
    let (l, two) = (osis_crypto::KeyActor::from_seed(&link.seed).id(), w.node(2));
    w.nodes[0].engine.remove_joiner(&link.k, Some(&l), two, None).unwrap();
    w.after(1_000);
    w.tell();
    assert!(!w.on_link(1, 2) && w.nodes[1].engine.held_links().unwrap().is_empty());
    w.follows(2, &link);
    assert!(w.joins(2, &link).is_err());
    let c = w.writes(0, "t", "two").unwrap();
    w.tell();
    assert!(!w.hears(2, &c));
}
