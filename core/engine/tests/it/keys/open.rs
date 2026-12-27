//! An actor's grants in the open (spec/sync-judgement.md §2 Permissions units): who has its permissions unit alone judges
//! by it as who holds the actor does; which role commits a node takes (spec/validity.md §1.9, spec/sync-store.md §3).

use super::*;
use osis_engine::Ingested;

impl World {
    /// A thing minted with the actor `with`.
    pub(super) fn mint(&mut self, name: &'static str, with: &str) {
        let admin = self.things[with];
        let e = &mut self.nodes[0].engine;
        let mut m = Mutation::new();
        let t = if name.starts_with(char::is_uppercase) { e.new_actor_in(&mut m, admin) } else { e.new_thing(&mut m, admin) };
        e.commit(m).unwrap();
        self.things.insert(name, t);
        self.nodes.iter_mut().for_each(|p| p.engine.hold(Strong(t)).unwrap());
        self.tell();
    }

    /// Which of `who` node `i` knows a grant of on `on`.
    pub(super) fn knows<'a>(&self, i: usize, on: &str, who: &[&'a str]) -> Vec<&'a str> {
        who.iter().copied().filter(|a| self.role(i, on, a).is_some()).collect()
    }

    /// The role commits of `on` as made, each writing a grant of `who`.
    pub(super) fn grants_of(&self, on: &str, who: &str) -> Vec<Package> {
        let (t, a) = (self.things[on], self.actor(who));
        let of = |p: &&Package| {
            let b = CommitBlob::decode(&p.bytes).unwrap();
            let at = b.header.aspects.iter().position(|x| x.ak.as_str() == "roles.0" && x.tid == t);
            at.and_then(|ai| part(&b, ai)).is_some_and(|v| ct::ROLES.decode(&v).unwrap().contains_key(&a))
        };
        self.made.iter().filter(of).cloned().collect()
    }

    /// The current keys of actor `on` as node `i` reads them.
    pub(super) fn keys_at(&self, i: usize, on: &str) -> BTreeSet<KeyId> {
        self.nodes[i].engine.current_keys(&self.things[on])
    }

    /// What node `by` makes by `f`, that no other node has: the role commits, oldest first.
    fn aside(&mut self, by: usize, f: impl FnOnce(&mut World)) -> Vec<Package> {
        let before: BTreeSet<CommitId> = self.nodes[by].engine.commit_ids().into_iter().collect();
        f(self);
        let e = &mut self.nodes[by].engine;
        let mut new: Vec<_> = e.commit_ids().into_iter().filter(|c| !before.contains(c)).map(|c| (e.header(&c).unwrap(), c)).filter(|x| x.0.role.is_some()).collect();
        new.sort_by_key(|x| x.0.ts);
        new.into_iter().map(|(_, c)| e.package(&c).unwrap().unwrap()).collect()
    }

    /// Whether node `i` holds `p`.
    fn has(&self, i: usize, p: &Package) -> bool {
        self.nodes[i].engine.holds_commit(&p.id)
    }

    /// The role commits of `on` that `u` of it carries at node `i`.
    fn logs(&mut self, i: usize, u: Unit) -> BTreeSet<CommitId> {
        let e = &mut self.nodes[i].engine;
        let ids = e.commit_ids();
        ids.into_iter().filter(|c| e.header(c).unwrap().role.is_some() && !e.unit_entries(&u, c).unwrap().is_empty()).collect()
    }
}

/// M, with a writer #1, a reader #2 and a reader #3; t and u, minted with it. #4 reads t alone and #5 keeps it in a blind
/// store; #6 reads u. So those have M's permissions unit alone.
fn team() -> World {
    osis_base::copying::cached("team", build_team, World::copy)
}

fn build_team() -> World {
    let mut w = World::new(7);
    w.make(&["M"]);
    w.given(&[("M", "#1", Write), ("M", "#2", Read), ("M", "#3", Read)]);
    w.mint("t", "M");
    w.mint("u", "M");
    w.given(&[("t", "#4", Read), ("t", "#5", Sync), ("u", "#6", Read)]);
    let m = w.things["M"];
    assert!([4, 5, 6].iter().all(|i| w.nodes[*i].engine.syncs_permissions(&m) && !w.nodes[*i].engine.closure_reads(&m)), "{:?}", [4, 5, 6].map(|i| (w.nodes[i].engine.syncs_permissions(&m), w.nodes[i].engine.closure_reads(&m))));
    w
}

// Who has M's permissions unit alone reads its roster and its current keys as who holds it, step by step, a fork inside it,
// two admins that remove each other, among them.
#[test]
fn a_permissions_unit_judges_as_the_actor_held() {
    let mut w = team();
    let steps: [fn(&mut World); 8] = [
        |w| w.grants(0, "M", "#2", Write),
        |w| w.writes(1, "M", "one").map(drop).unwrap(),
        |w| w.grants(0, "M", "#3", Admin),
        |w| w.removes(3, "M", "#2"),
        |w| w.grants(0, "M", "#2", Read),
        |w| w.grants(3, "M", "#1", Admin),
        |w| w.removes(1, "M", "#2"),
        |w| {
            // a fork: neither heard the other
            w.removes(1, "M", "#3");
            w.removes(3, "M", "#1");
        },
    ];
    let all = ["#0", "#1", "#2", "#3", "#4"];
    for (n, step) in steps.iter().enumerate() {
        step(&mut w);
        w.tell();
        for i in [4, 5] {
            assert_eq!(w.keys_at(i, "M"), w.keys_at(0, "M"), "step {n}, node {i}");
            assert_eq!(w.knows(i, "M", &all), w.knows(0, "M", &all), "step {n}, node {i}");
        }
    }
}

// It has no sealed key, names nothing the actor has a role on, and holds every role commit of the actor.
#[test]
fn what_a_permissions_unit_holds() {
    let mut w = team();
    let (m, u) = (w.things["M"], Unit::permissions(w.things["M"]));
    let t = w.things["t"];
    let logged = w.logs(0, u);
    assert_eq!(logged, w.logs(0, Unit::thing(m)));
    for c in logged {
        for e in w.nodes[0].engine.unit_entries(&u, &c).unwrap() {
            let h = w.nodes[0].engine.header(&c).unwrap();
            assert!(e.parts.iter().all(|ai| h.aspects[*ai].ak.as_str() != "secrets.0"));
            let made = w.nodes[0].engine.seal_entry(&u, &e, &[], &mut w.rng).unwrap().unwrap();
            assert!(matches!(made.wrap, osis_blob::Wrap::Open(_)));
            let b = w.made.iter().find(|p| p.id == c).unwrap();
            assert!(!contains(&b.bytes, t.as_bytes()));
        }
    }
}

// A thing that never was an actor has no permissions unit, whatever roster names it (hostile): who holds it serves none.
#[test]
fn a_thing_that_never_was_an_actor_has_no_permissions_unit() {
    let mut w = World::new(3);
    w.make(&["p", "T"]);
    w.given(&[("p", "#1", Read), ("T", "#1", Admin), ("T", "#2", Read)]);
    let (p, t) = (w.things["p"], w.things["T"]);
    w.nodes[1].engine.sign_role(&t, false, &[(Actor::Thing(p), Some(grant(Read)))], &[]).unwrap().unwrap();
    w.tell();
    assert!(w.nodes[0].engine.roster(&t).contains_key(&w.actor("#1")));
    for i in [0, 1] {
        assert!(!w.nodes[i].engine.syncs_permissions(&p), "node {i} holds it");
        assert!(w.logs(i, Unit::permissions(p)).is_empty(), "node {i}");
    }
    // who does not hold it can not tell before it has the unit, so asks for it
    w.nodes[2].engine.unhold(Strong(p)).unwrap();
    assert!(w.nodes[2].engine.syncs_permissions(&p));
}

// spec/permissions.md §1.5: a grant along a thing never made an actor applies nowhere and is not held, by who holds that
// thing too, so what names it reaches everyone. Once made one, what is signed later counts.
#[test]
fn a_grant_along_a_thing_never_made_an_actor() {
    let mut w = World::new(4);
    w.make(&["p", "T"]);
    w.given(&[("p", "#1", Admin), ("T", "#1", Admin), ("T", "#2", Read), ("T", "#3", Read)]);
    let (p, t) = (w.things["p"], w.things["T"]);
    let puts = w.aside(1, |w| {
        w.nodes[1].engine.sign_role(&t, false, &[(Actor::Thing(p), Some(grant(Admin)))], &[]).unwrap().unwrap();
    });
    let along = osis_commit::Path { purge: 0, things: vec![p], direct: 0 };
    let along = w.aside(1, |w| {
        let two = w.actor("#2");
        w.nodes.iter().for_each(|n| n.clock.advance(1_000));
        w.nodes[1].engine.grant_along(&t, two, &grant(Admin), along.clone()).unwrap().unwrap();
    });
    for i in [0, 2, 3] {
        w.serves(i, &puts[0]).unwrap();
        // who does not hold p waits for its record, which no unit brings
        let r = w.serves(i, &along[0]).unwrap();
        assert!(matches!(r, Ingested::Refused(..)) || i > 1 && matches!(r, Ingested::Pending(..)), "node {i}: {r:?}");
    }
    w.tell();
    assert!([0, 2, 3].iter().all(|i| !w.has(*i, &along[0])));
    assert_eq!(w.role(0, "T", "#2"), Some(Read));
}

/// Node `from`'s commits on `on`, oldest first, are served to node `i`: what became of each.
fn all_to(w: &mut World, from: usize, on: &str, i: usize) {
    let t = w.things[on];
    let mut ps: Vec<_> = w.nodes[from].engine.commit_ids().into_iter().collect();
    ps.sort_by_key(|c| w.nodes[from].engine.header(c).unwrap().ts);
    for c in ps {
        if w.nodes[from].engine.header(&c).unwrap().aspects[0].tid == t {
            let p = w.nodes[from].engine.package(&c).unwrap().unwrap();
            let _ = w.serves(i, &p);
        }
    }
}

// spec/sync-store.md §3 Taken on their own signature: what a stranger or a reader signs on an actor is held by nobody, by who
// holds the actor, who has its permissions unit alone, or a blind store: a grant, a leave, a grant to itself, a leave
// that sets more than its grant gave. An honest one waits for nothing else.
#[test]
fn a_role_commit_that_never_could_have_applied_is_held_by_nobody() {
    let mut w = team();
    let m = w.things["M"];
    let [two, six] = ["#2", "#6"].map(|a| w.actor(a));
    type Junk<'a> = (&'a str, usize, Vec<(Actor, Option<ct::Grant>)>);
    let junk: [Junk; 5] = [
        ("a stranger's grant", 6, vec![(six, Some(grant(Read)))]),
        ("a stranger's leave", 6, vec![(six, None)]),
        ("a reader's grant", 2, vec![(six, Some(grant(Read)))]),
        ("a reader's grant to itself", 2, vec![(two, Some(grant(Admin)))]),
        ("a reader's removal of another", 2, vec![(w.actor("#3"), None)]),
    ];
    for (what, by, writes) in junk {
        let list = what.ends_with("another");
        let c = w.aside(by, |w| assert!(w.nodes[by].engine.sign_role(&m, list, &writes, &[]).unwrap().is_some()));
        for i in [0, 1, 4, 5].into_iter().filter(|i| *i != by) {
            // one whose record is not here waits for that, as long as the pass
            let pass = w.nodes[i].engine.open_pass();
            let r = w.serves(i, &c[0]).unwrap();
            let unknown = by == 6 && matches!(r, Ingested::Pending(_, osis_engine::Reason::MissingChain(t)) if t == w.node(6));
            assert!(unknown || matches!(r, Ingested::Refused(_, ref l) if !l.is_empty()), "{what}, node {i}: {r:?}");
            w.nodes[i].engine.close_pass(pass).unwrap();
            w.nodes[i].engine.passes_in_flight(&BTreeSet::new()).unwrap();
            assert!(!w.has(i, &c[0]) && (unknown || !w.nodes[i].engine.pends(&c[0].id)), "{what}, node {i}");
        }
    }
    let leave = w.aside(2, |w| w.removes(2, "M", "#2"));
    for i in [0, 1, 4, 5] {
        w.serves(i, &leave[0]).unwrap();
        assert!(w.has(i, &leave[0]), "node {i}");
        assert_eq!(w.role(i, "M", "#2"), None, "node {i}");
    }
}

// It is taken once a grant write that could have applied comes for each of its hops, the last of several, whatever order
// they come in; and it says which it waits for.
#[test]
fn a_refused_role_commit_is_taken_once_its_grants_come() {
    let mut w = World::new(5);
    w.make(&["M", "N", "t"]);
    w.given(&[("M", "#2", Read), ("N", "#2", Read), ("M", "#1", Read), ("N", "#1", Read), ("t", "#1", Read), ("t", "#2", Read), ("t", "#3", Sync), ("M", "#3", Sync), ("N", "#3", Sync)]);
    w.gone.extend([2, 3, 4]);
    let given = w.aside(0, |w| {
        for (on, to) in [("M", "#1"), ("N", "M"), ("t", "N")] {
            w.grants_with(0, on, to, Admin, History::All);
        }
    });
    let hops = [("#1", "M"), ("M", "N"), ("N", "t")].map(|(a, on)| (w.actor(a), w.things[on]));
    w.note();
    w.sync(1);
    let c = w.aside(1, |w| w.grants_with(1, "t", "#4", Read, History::All)).pop().unwrap();
    for i in [2, 3] {
        for order in [[0, 1, 2], [2, 1, 0], [1, 2, 0]] {
            let mut p = w.nodes[i].copy().unwrap();
            let pass = p.engine.open_pass();
            let mut lacking = hops.to_vec();
            for n in order {
                let r = p.receive(&c).unwrap();
                let Ingested::Refused(_, l) = r else { panic!("without {lacking:?}: {r:?}") };
                assert_eq!(l, lacking.iter().copied().collect(), "node {i}");
                for g in given.iter().filter(|g| CommitBlob::decode(&g.bytes).unwrap().header.aspects[0].tid == hops[n].1) {
                    p.receive(g).unwrap();
                }
                lacking.retain(|h| *h != hops[n]);
            }
            p.receive(&c).unwrap();
            assert!(p.engine.holds_commit(&c.id), "node {i}, {order:?}");
            p.engine.close_pass(pass).unwrap();
        }
    }
}

// taken.py `nested`: E's removal of B is held and stands. B, not having heard, makes team N an admin of M; one in N removes
// C; an admin that has not heard either removes D, naming that one. All of it lands at who holds E's removal and M's
// permissions unit alone, and D is out.
#[test]
fn what_names_a_removal_made_by_one_removed_before() {
    let mut w = World::new(7);
    w.make(&["M", "N"]);
    w.given(&[("M", "#1", Admin), ("M", "#2", Admin), ("M", "#3", Read), ("M", "#4", Read), ("N", "#5", Admin)]);
    w.mint("t", "M");
    w.given(&[("t", "#6", Write)]);
    w.gone.extend([0, 6]);
    let e = w.aside(0, |w| w.removes(0, "M", "#1"));
    let b = w.aside(1, |w| w.grants_with(1, "M", "N", Admin, History::All));
    let m = w.things["M"];
    let pass = w.nodes[5].engine.open_pass();
    let nina = w.aside(5, |w| {
        all_to(w, 1, "M", 5);
        w.removes(5, "M", "#3");
    });
    let hal = w.aside(2, |w| {
        all_to(w, 5, "M", 2);
        w.removes(2, "M", "#4");
    });
    w.nodes[5].engine.close_pass(pass).unwrap();
    for p in &e {
        w.serves(6, p).unwrap();
    }
    assert_eq!(w.role(6, "M", "#1"), None);
    // in the order they name each other, with N's permissions unit once M reaches it
    let pass = w.nodes[6].engine.open_pass();
    for p in &b {
        w.serves(6, p).unwrap();
    }
    assert!(b.iter().all(|p| w.has(6, p)) && w.role(6, "M", "N").is_none(), "held, and applied nowhere");
    let n = w.things["N"];
    assert!(w.nodes[6].engine.syncs_permissions(&n), "a grant that could have applied counts for reach");
    all_to(&mut w, 5, "N", 6);
    for p in nina.iter().chain(&hal) {
        w.serves(6, p).unwrap();
        assert!(w.has(6, p), "{:?}", w.nodes[6].engine.pending());
    }
    w.nodes[6].engine.close_pass(pass).unwrap();
    assert_eq!((w.role(6, "M", "#4"), w.nodes[6].engine.syncs_permissions(&m)), (None, true));
}

// A removal by one removed before it, unheard, is held and stands again once that one's removal falls: at a holder and at a
// blind store alike.
#[test]
fn a_removal_stands_again_once_its_authors_falls() {
    let mut w = World::new(6);
    w.make(&["t"]);
    w.given(&[("t", "#1", Admin), ("t", "#2", Admin), ("t", "#3", Read), ("t", "#4", Read), ("t", "#5", Sync)]);
    w.gone.extend(0..6);
    let ends_1 = w.aside(2, |w| w.removes(2, "t", "#1"));
    let ends_3 = w.aside(1, |w| w.removes(1, "t", "#3"));
    // stamped after both: node 0 heard neither, and its list leaves #2's removal out
    let ends_2 = w.aside(0, |w| w.removes(0, "t", "#2"));
    for i in [4, 5] {
        for p in ends_1.iter().chain(&ends_3) {
            w.serves(i, p).unwrap();
        }
        assert!(ends_3.iter().all(|p| w.has(i, p)), "node {i}");
        assert_eq!((w.role(i, "t", "#1"), w.role(i, "t", "#3")), (None, Some(Read)), "node {i}");
        for p in &ends_2 {
            w.serves(i, p).unwrap();
        }
        assert_eq!((w.role(i, "t", "#1"), w.role(i, "t", "#3")), (Some(Admin), None), "node {i}");
    }
}

// Two nodes that hold the same, each on its side of a fork, log the same role commits, a thing's roster and an actor's
// permissions unit alike.
#[test]
fn both_sides_of_a_fork_log_the_same() {
    let mut w = World::new(5);
    w.make(&["M", "t"]);
    w.given(&[("M", "#1", Admin), ("M", "#2", Read), ("M", "#3", Read), ("t", "M", Read), ("t", "#4", Read)]);
    let rotate = |w: &mut World, by: usize| { let m = w.things["M"]; w.nodes[by].engine.rotate_now(&m).unwrap(); };
    w.removes(0, "M", "#1");
    w.removes(1, "M", "#0");
    w.removes(1, "M", "#2");
    rotate(&mut w, 1);
    w.note();
    for i in [0, 1] {
        for p in w.made.clone() {
            let _ = w.serves(i, &p);
        }
    }
    let m = w.things["M"];
    assert!(w.nodes[0].engine.roster(&m) != w.nodes[1].engine.roster(&m), "each on its side");
    for u in [Unit::thing(m), Unit::permissions(m)] {
        assert_eq!(w.logs(0, u), w.logs(1, u), "{u:?}");
    }
}

// spec/history.md §11: two admins destroy a thing, neither having heard the other. The later destruction, come after the
// first, stands once the first falls, at a holder and at who has the permissions unit alone; so does any role commit
// stamped after a destruction.
#[test]
fn a_second_destruction_stands_once_the_first_falls() {
    let mut w = World::new(5);
    w.make(&["M", "t"]);
    w.given(&[("M", "#1", Admin), ("M", "#2", Admin), ("M", "#3", Read), ("t", "M", Read), ("t", "#4", Read)]);
    let m = w.things["M"];
    w.gone.extend(0..5);
    let destroys = |w: &mut World, i: usize| w.aside(i, |w| {
        w.nodes[i].engine.destroy(&m).unwrap();
        w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    });
    let first = destroys(&mut w, 1);
    let second = destroys(&mut w, 2);
    let removal = w.aside(0, |w| w.removes(0, "M", "#1"));
    let on_t = |w: &World, i: usize| w.nodes[i].engine.standing_role(&w.things["t"], Actor::Thing(m)).is_some();
    for i in [3, 4] {
        for p in &first {
            w.serves(i, p).unwrap();
        }
        assert!(!on_t(&w, i), "node {i}: closed");
        for p in &removal {
            w.serves(i, p).unwrap();
        }
        assert!(removal.iter().all(|p| w.has(i, p)) && on_t(&w, i), "node {i}: the first fell");
        for p in &second {
            w.serves(i, p).unwrap();
        }
        assert!(second.iter().all(|p| w.has(i, p)) && !on_t(&w, i), "node {i}: the second stands");
    }
    // the second come between
    let mut w2 = w.copy();
    for p in first.iter().chain(&second).chain(&removal) {
        w2.serves(0, p).unwrap();
    }
    assert!(!on_t(&w2, 0));
}

// spec/keys.md §1 Frozen, §7: a key sealed to one not heard of is carried nowhere, and is once that one comes.
#[test]
fn a_key_sealed_to_one_not_heard_of_is_carried_once_that_comes() {
    let mut w = World::new(5);
    w.make(&["N", "X"]);
    w.given(&[("N", "#1", Read), ("N", "#2", Read), ("X", "N", Read), ("X", "#3", Write), ("X", "#4", Write)]);
    w.gone.insert(3);
    w.removes(0, "N", "#1");
    w.tell();
    let sealed = w.current("X");
    let hidden = w.writes(0, "X", "hidden").unwrap();
    w.tell();
    let (n, x) = (w.things["N"], w.things["X"]);
    let of = |w: &World, t: Tid| w.made.iter().filter(|p| CommitBlob::decode(&p.bytes).unwrap().header.aspects[0].tid == t).cloned().collect::<Vec<_>>();
    for p in of(&w, x) {
        let _ = w.serves(3, &p);
    }
    assert!(w.nodes[3].engine.opens(&x, &sealed));
    // it holds that key, and rotates by what it has heard: whom the unheard removal ended gets no way to it
    w.nodes[3].engine.rotate_now(&x).unwrap();
    w.note();
    assert!(!w.hears(1, &hidden), "handed to the one removed");
    for p in of(&w, n) {
        let _ = w.serves(3, &p);
    }
    w.gone.clear();
    w.tell();
    w.grants(0, "X", "#1", Read);
    assert!(w.hears(1, &hidden), "one granted since reads what was under it");
}

// spec/keys.md §7 (withheld.py, `gone`): M's key j, made after #1 was removed from M, is spent and its record gone at #3,
// who is not on X, whose key is sealed to j. The other side of a fork takes that removal away; #3 takes its side, comes to
// write X, and rotates it: whom the first side removed is handed nothing written there.
#[test]
fn a_key_whose_record_went_is_not_carried_across_a_fork() {
    let mut w = World::new(5);
    w.make(&["M", "X", "y"]);
    w.given(&[("M", "#1", Admin), ("M", "#2", Admin), ("M", "#4", Read), ("X", "M", Read), ("X", "#2", Admin), ("y", "M", Read), ("y", "#3", Write)]);
    let (m, x) = (w.things["M"], w.things["X"]);
    // the other side, by #1, unheard: it removes #2, whose removal of #1 comes
    w.gone.insert(1);
    let mut late = w.aside(1, |w| w.removes(1, "M", "#2"));
    w.removes(2, "M", "#1");
    w.tell();
    let j = w.keys_at(3, "M");
    let hidden = w.writes(2, "X", "hidden").unwrap();
    w.nodes[0].engine.rotate_now(&m).unwrap();
    w.tell();
    let held = |w: &World| w.nodes[3].engine.core.ix.said.iter().any(|(_, p)| p.thing == m && p.keys.records.keys().any(|k| j.contains(k)));
    assert!(!held(&w), "its record went as spent");
    late.iter().for_each(|p| drop(w.serves(3, p).unwrap()));
    late.clear();
    w.sides(3, 1);
    w.gone.clear();
    w.gone.extend([0, 1, 4]);
    w.grants_with(2, "X", "#3", Write, History::All);
    w.note();
    w.sync(3);
    assert!(w.nodes[3].engine.may_encrypt(&x) || w.writes(3, "X", "mine").is_ok());
    let _ = w.writes(3, "X", "mine");
    w.note();
    assert!(!w.hears(1, &hidden), "handed to whom the other side removed");
}
