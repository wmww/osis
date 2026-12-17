//! What a thing shows of the actors used on it, and the statements that make it show them
//! (spec/sync-judgement.md §2 Logs).

use super::*;
use osis_engine::closure::used::STATEMENT_SPREAD_MS;

impl World {
    /// Whether node `i` reads `on` as showing `actor` used.
    fn shows(&mut self, i: usize, on: &str, actor: &str) -> bool {
        let (t, m) = (self.things[on], self.things[actor]);
        self.nodes[i].engine.shows_used(&t, &m)
    }

    /// The role commits on `on` that add nothing.
    fn statements(&self, on: &str) -> usize {
        let t = self.things[on];
        let of = |p: &&Package| self.nodes.iter().any(|n| n.engine.core.ix.said.get(&p.id).is_some_and(|s| s.thing == t && s.states));
        self.made.iter().filter(of).count()
    }

    /// Time passes a little at a time, everyone telling everyone, until each has had its time to state.
    fn settles(&mut self) {
        for _ in 0..20 {
            self.nodes.iter_mut().for_each(|p| {
                p.clock.advance(STATEMENT_SPREAD_MS / 20 + 1);
                p.tick().unwrap();
            });
            self.tell();
        }
    }
}

// Used: whoever administers `u`, which node 1 holds by a grant to itself, makes it show nothing of `M` by granting
// `M` a role there, nor by what it signs itself. `t`, had through `M` alone, shows it, to a holder outside `M` too.
#[test]
fn a_grant_shows_nothing_of_its_actor() {
    let mut w = World::new(3);
    w.make(&["M", "u", "t"]);
    w.given(&[("M", "#1", Write), ("u", "#1", Read), ("u", "#2", Admin), ("t", "M", Write), ("t", "#2", Read)]);
    w.removes(0, "t", "#1");
    w.grants(2, "u", "M", Write);
    w.settles();
    assert!((0..3).all(|i| !w.shows(i, "u", "M")), "by a grant");
    assert!(w.shows(1, "t", "M") && w.shows(2, "t", "M"));
}

// Statement: one is enough, whichever of those that have `t` through `M` writes it; once its author is out of `M`,
// another writes one, and no more.
#[test]
fn one_statement_stands_for_an_actor() {
    let mut w = World::new(6);
    w.make(&["M"]);
    w.given(&[("M", "#1", Admin), ("M", "#2", Read), ("M", "#3", Read), ("M", "#4", Read)]);
    // a thing of node 5's, so that nobody has it but through `M`
    let owner = w.node(5);
    let e = &mut w.nodes[5].engine;
    let mut m = Mutation::new();
    let t = e.new_thing(&mut m, owner);
    e.commit(m).unwrap();
    w.things.insert("t", t);
    (0..5).for_each(|i| w.nodes[i].engine.hold(Strong(t)).unwrap());
    w.tell();
    w.grants(5, "t", "M", Read);
    w.settles();
    assert_eq!(w.statements("t"), 1);
    assert!((0..6).all(|i| w.shows(i, "t", "M")));
    let by = w.made.iter().find(|p| w.nodes[5].engine.core.ix.said.get(&p.id).is_some_and(|s| s.thing == t && s.states)).map(|p| p.id).unwrap();
    let (stated, by) = (by, w.nodes[5].engine.header(&by).unwrap().author);
    let i = (0..5).find(|i| w.node(*i) == by).unwrap();
    let who = ["#0", "#1", "#2", "#3", "#4"][i];
    w.removes(if i == 1 { 0 } else { 1 }, "M", who);
    w.tell();
    let m = w.things["M"];
    let ends = w.nodes[5].engine.use_ends(&t, &m, false);
    assert!(!w.shows(5, "t", "M") && ends.contains(&stated) && ends.len() == 2, "the statement and what ended it, {ends:?}");
    w.settles();
    assert_eq!(w.statements("t"), 2);
    assert!((0..6).filter(|j| *j != i).all(|j| w.shows(j, "t", "M")));
}

// Used: a path that never gave a role shows nothing, whoever signs along it, and has no end to tell.
#[test]
fn a_path_no_grant_joins_shows_nothing() {
    let mut w = World::new(3);
    w.make(&["M", "u"]);
    w.given(&[("u", "#1", Admin), ("u", "M", Write)]);
    let (m, u) = (w.things["M"], w.things["u"]);
    w.nodes[1].engine.commit_hostile(Mutation::statement(u, osis_commit::Path { purge: 0, things: vec![m], direct: 0 })).unwrap().unwrap();
    w.settles();
    assert!((0..2).all(|i| !w.shows(i, "u", "M")));
    assert!(w.nodes[0].engine.use_ends(&u, &m, false).is_empty());
}

// Ended use: nor one whose grants stood each at its time and never at once. Node 1, out of `M`, grants it a role on a
// thing of its own and signs along it: what it was shown would reach to its own stamp, past its end.
#[test]
fn one_out_of_an_actor_signs_along_it_for_nothing() {
    let mut w = World::new(3);
    w.make(&["M", "u"]);
    w.given(&[("M", "#1", Read), ("u", "#1", Admin), ("u", "#2", Read)]);
    let (m, u) = (w.things["M"], w.things["u"]);
    w.removes(0, "M", "#1");
    w.tell();
    w.grants(1, "u", "M", Sync);
    let c = w.nodes[1].engine.commit_hostile(Mutation::statement(u, osis_commit::Path { purge: 0, things: vec![m], direct: 0 })).unwrap().unwrap();
    w.tell();
    // which no honest node hands on
    let shown = w.nodes[1].engine.shown(None, &[c].into()).unwrap();
    w.nodes[0].engine.take_shown(&shown).unwrap();
    assert!(w.nodes[0].engine.header(&c).is_some() && !w.shows(0, "u", "M"));
    assert_eq!(w.nodes[0].engine.use_ends(&u, &m, false), BTreeSet::new());
    // nor where a key of hers names it, by which it gives as what is named does
    w.nodes[1].engine.rotate_naming(&u, c).unwrap();
    w.tell();
    assert!(w.nodes[0].engine.gives(&c));
    assert_eq!(w.nodes[0].engine.use_ends(&u, &m, false), BTreeSet::new());
}

// What it costs an actor with many things: one statement a thing and no more, and a change inside the actor judges
// again no thing it has.
#[test]
fn an_actor_of_many_things() {
    let cost = |n: usize| {
        let mut w = World::new(4);
        w.make(&["M"]);
        w.given(&[("M", "#1", Admin)]);
        let owner = w.node(2);
        for _ in 0..n {
            let e = &mut w.nodes[2].engine;
            let mut m = Mutation::new();
            let t = e.new_thing(&mut m, owner);
            e.commit(m).unwrap();
            w.things.insert(Box::leak(format!("t{t:?}").into_boxed_str()), t);
            (0..2).for_each(|i| w.nodes[i].engine.hold(Strong(t)).unwrap());
        }
        w.tell();
        let names: Vec<&'static str> = w.things.keys().copied().filter(|k| *k != "M").collect();
        names.iter().for_each(|t| w.grants(2, t, "M", Read));
        w.settles();
        let stated: usize = names.iter().map(|t| w.statements(t)).sum();
        assert!(names.iter().all(|t| w.shows(2, t, "M")));
        osis_base::costs::take();
        w.grants(0, "M", "#3", Read);
        (stated, osis_base::costs::take().into_iter().filter(|c| ["used: things judged", "used: duties judged"].contains(&c.0)).map(|c| (c.0, c.2)).collect::<BTreeMap<_, _>>())
    };
    let ((a, x), (b, y)) = (cost(2), cost(8));
    // two whose time comes together may both write one
    assert!((2..4).contains(&a) && (8..16).contains(&b), "{a} and {b} statements by two members");
    assert_eq!(x, y, "things judged again by a grant inside the actor");
}

// Ended use: what is shown of it stops at the end. `t`'s admin takes `M` off it; what `M` does after, also to the
// grant of the one who signed for it, is none of `t`'s.
#[test]
fn what_ended_a_use_shows_nothing_since() {
    let mut w = World::new(3);
    w.make(&["M", "t"]);
    w.given(&[("M", "#1", Admin), ("t", "M", Read)]);
    let (t, m, one) = (w.things["t"], w.things["M"], w.node(1));
    let path = osis_commit::Path { purge: 0, things: vec![m], direct: 0 };
    let stated = w.nodes[1].engine.commit_hostile(Mutation::statement(t, path)).unwrap().unwrap();
    w.tell();
    assert!(w.shows(0, "t", "M"));
    w.removes(0, "t", "M");
    w.grants(0, "M", "#2", Read);
    let since = w.nodes[0].engine.lower(&m, &Lowering { actor: Actor::Thing(one), new: Some(grant(Read)), retain: None }).unwrap().commits;
    let e = &mut w.nodes[0].engine;
    let ends = e.use_ends(&t, &m, false);
    assert!(ends.contains(&stated) && ends.len() == 2, "{ends:?}");
    let shown: BTreeSet<CommitId> = e.shown(Some(&t), &ends).unwrap().commits.iter().map(|c| CommitBlob::decode(&osis_base::encode(c)).unwrap().id()).collect();
    assert!(shown.is_superset(&ends) && since.iter().all(|c| !shown.contains(c)), "what M did since");
}

// spec/sync-set.md §2 Wanted: an actor a thing is read by, not held, is wanted: but not where another actor held
// gives the thing, so whoever grants `M` a role on it learns nothing by being told what the node wants.
#[test]
fn an_actor_read_by_is_wanted_where_it_alone_gives() {
    let mut w = World::new(3);
    w.make(&["M", "N", "t", "u"]);
    w.given(&[("M", "#1", Read), ("N", "#1", Read), ("t", "M", Read), ("u", "N", Read), ("u", "M", Read)]);
    let [m, t, u] = ["M", "t", "u"].map(|n| w.things[n]);
    assert!(w.nodes[1].engine.closure_reads(&t) && w.nodes[1].engine.closure_reads(&u));
    let wants = |w: &mut World| {
        w.nodes[1].engine.follow_units();
        w.nodes[1].engine.wants(&m)
    };
    assert!(!wants(&mut w), "held");
    w.nodes[1].engine.unhold(Strong(m)).unwrap();
    assert!(wants(&mut w), "it reads t by M alone");
    w.nodes[1].engine.unhold(Strong(t)).unwrap();
    assert!(!wants(&mut w), "u comes by N, which it holds");
}
