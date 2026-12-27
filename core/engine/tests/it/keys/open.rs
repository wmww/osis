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

    /// The current keys of actor `on` as node `i` reads them.
    pub(super) fn keys_at(&self, i: usize, on: &str) -> BTreeSet<KeyId> {
        self.nodes[i].engine.current_keys(&self.things[on])
    }

    /// What node `by` makes by `f`, that no other node has: the role commits, oldest first.
    pub(super) fn aside(&mut self, by: usize, f: impl FnOnce(&mut World)) -> Vec<Package> {
        let before: BTreeSet<CommitId> = self.nodes[by].engine.commit_ids().into_iter().collect();
        f(self);
        let e = &mut self.nodes[by].engine;
        let mut new: Vec<_> = e.commit_ids().into_iter().filter(|c| !before.contains(c)).map(|c| (e.header(&c).unwrap(), c)).filter(|x| x.0.role.is_some()).collect();
        new.sort_by_key(|x| x.0.ts);
        new.into_iter().map(|(_, c)| e.package(&c).unwrap().unwrap()).collect()
    }

    /// Node 0 grants `to` `role` with the may-grant flag, telling nobody yet.
    pub(super) fn may_grant(&mut self, on: &str, to: &str, role: Role) {
        let (t, a) = (self.things[on], self.actor(to));
        let pass = self.nodes[0].engine.open_pass();
        self.show(0, a.thing().unwrap());
        self.nodes[0].engine.grant(&t, a, &ct::Grant { may_grant: true, ..grant(role) }).unwrap();
        self.nodes[0].engine.close_pass(pass).unwrap();
        self.nodes.iter().for_each(|p| p.clock.advance(1_000));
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
            // the blob, which anyone opens, holds no part but the entry's: no box
            let osis_blob::Wrap::Open(wrap) = made.wrap else { panic!("{:?}", made.wrap) };
            let (_, plain) = osis_blob::open(&made.bytes, &osis_crypto::read_open_wrap(&wrap).unwrap().0).unwrap();
            assert_eq!(osis_commit::Envelope::decode(&plain).unwrap().ais().into_iter().collect::<BTreeSet<_>>(), e.parts.iter().copied().collect());
            let b = w.made.iter().find(|p| p.id == c).unwrap();
            assert!(!contains(&b.bytes, t.as_bytes()));
        }
    }
}

// promise: roster
// A thing that never was an actor has no permissions unit, whatever roster names it (hostile): who holds it serves none.
#[test]
fn a_thing_that_never_was_an_actor_has_no_permissions_unit() {
    let mut w = World::new(3);
    w.make(&["p", "T"]);
    w.given(&[("p", "#1", Read), ("T", "#1", Admin), ("T", "#2", Read)]);
    let (p, t) = (w.things["p"], w.things["T"]);
    w.nodes[1].engine.sign_role(&t, None, &[(Actor::Thing(p), Some(grant(Read)))], &[]).unwrap().unwrap();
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
        w.nodes[1].engine.sign_role(&t, None, &[(Actor::Thing(p), Some(grant(Admin)))], &[]).unwrap().unwrap();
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
        let c = w.aside(by, |w| assert!(w.nodes[by].engine.sign_role(&m, list.then_some(&[][..]), &writes, &[]).unwrap().is_some()));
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
    // a reader's grants in pages it keeps back: they wait for no page, as whatever they say none of it could have applied
    let keys = (0..60).map(|n| osis_crypto::KeyActor::from_seed(&osis_crypto::Secret32::from_bytes([n; 32])).keys().clone());
    let many: Vec<_> = keys.map(|k| (Actor::Key(k.id()), Some(ct::Grant { keys: Some(k), ..grant(Read) }))).collect();
    let paged = |w: &mut World, by: usize, on: &str| {
        let t = w.things[on];
        let mut c = w.aside(by, |w| assert!(w.nodes[by].engine.sign_role(&t, None, &many, &[]).unwrap().is_some())).remove(0);
        assert!(!std::mem::take(&mut c.blobs).is_empty(), "in pages");
        c
    };
    let c = paged(&mut w, 6, "M");
    let record = w.nodes[6].engine.provers()[0].record.clone().unwrap();
    for i in [0, 1, 4, 5] {
        let pass = w.nodes[i].engine.open_pass();
        w.nodes[i].engine.learn_records(vec![record.clone()]).unwrap();
        assert!(matches!(w.serves(i, &c).unwrap(), Ingested::Refused(..)), "node {i}");
        w.nodes[i].engine.close_pass(pass).unwrap();
    }
    // nor for a list it keeps back
    let long: Vec<CommitId> = (0..5_000u32).map(|n| CommitId(osis_base::hash::hash(&n.to_be_bytes()))).collect();
    let mut c = w.aside(6, |w| assert!(w.nodes[6].engine.sign_role(&m, Some(&long), &[(six, None)], &[]).unwrap().is_some())).remove(0);
    assert!(!std::mem::take(&mut c.blobs).is_empty(), "a list by link");
    for i in [0, 1, 4, 5] {
        let pass = w.nodes[i].engine.open_pass();
        let r = w.serves(i, &c).unwrap();
        assert!(matches!(r, Ingested::Refused(_, ref l) if !l.is_empty()), "node {i}: {r:?}");
        w.nodes[i].engine.close_pass(pass).unwrap();
    }
    let c = paged(&mut w, 2, "M");
    assert!(matches!(w.serves(0, &c).unwrap(), Ingested::Pending(..)), "a reader's may be its leave");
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

// the model taken `nested`: E's removal of B is held and stands. B, not having heard, makes team N an admin of M; one in N removes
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
    let n = w.things["N"];
    w.nodes[6].engine.unhold(Strong(n)).unwrap();
    assert!(!w.nodes[6].engine.syncs_permissions(&n));
    let pass = w.nodes[6].engine.open_pass();
    for p in &b {
        w.serves(6, p).unwrap();
    }
    assert!(b.iter().all(|p| w.has(6, p)) && w.role(6, "M", "N").is_none(), "held, and applied nowhere");
    assert!(w.nodes[6].engine.syncs_permissions(&n), "a grant that could have applied counts for reach");
    [n, w.node(5)].iter().for_each(|x| w.serve(5, 6, &Unit::permissions(*x)));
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
    w.gone.clear();
    assert_eq!(w.note(), 1);
    assert!(!w.hears(1, &hidden), "handed to the one removed");
    for p in of(&w, n) {
        let _ = w.serves(3, &p);
    }
    w.tell();
    w.grants(0, "X", "#1", Read);
    assert!(w.hears(1, &hidden), "one granted since reads what was under it");
}

// spec/keys.md §7 (the model withheld, `gone`): M's key j, made after #1 was removed from M, is spent and its record gone at #3,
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

// spec/commits.md §2 Basis: a finalize of a grant that has not ended (hostile) ends nothing, so a key that names it counts
// for nobody: whoever holds M and whoever has its permissions unit alone read the same current keys.
#[test]
fn a_key_that_names_a_finalize_before_its_time() {
    let mut w = team();
    let m = w.things["M"];
    let p = w.signs(1, "M", false, &[("#2", None)], &[], &["roles.0"]);
    w.nodes[1].engine.rotate_naming(&m, p.id).unwrap();
    w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    w.tell();
    assert_eq!(w.role(0, "M", "#2"), Some(Read));
    let keys = w.keys_at(0, "M");
    for i in [0, 4, 5, 6] {
        assert_eq!(w.keys_at(i, "M"), keys, "node {i}");
        assert!(w.has(i, &p) && w.nodes[i].engine.frozen(&m).is_empty(), "node {i}");
    }
    assert!(!keys.contains(&w.current("M")), "the key made last counts");
}

// spec/keys.md §1 Who adds, §2 Freezing: a may-granter that only reads d records d's derived key beside its grant, while
// an admin makes d an actor: that key counts for who has d's permissions unit alone as for who holds d.
#[test]
fn a_derived_key_recorded_beside_a_grant() {
    let mut w = World::new(6);
    w.make(&["M"]);
    w.may_grant("M", "#1", Read);
    w.tell();
    w.mint("d", "M");
    let d = w.things["d"];
    let before = w.writes(0, "d", "before").unwrap();
    w.tell();
    w.gone.insert(0);
    w.grants_with(1, "d", "#5", Read, History::All);
    let recorded = w.keys_at(1, "d");
    w.nodes[0].engine.set_actor(&d, true).unwrap();
    w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    w.gone.clear();
    w.make(&["t"]);
    w.nodes[4].engine.unhold(Strong(d)).unwrap();
    w.given(&[("t", "d", Read), ("t", "#4", Read)]);
    w.tell();
    assert!(!w.nodes[4].engine.closure_holds(&d));
    let counts = |i: usize| w.nodes[i].engine.key_counts(&d, recorded.first().unwrap());
    assert!(!recorded.is_empty() && counts(0) && counts(4));
    assert_eq!(w.keys_at(4, "d"), w.keys_at(0, "d"));
    // whom the reader granted is boxed at d's own key, and reads what was written before
    assert_eq!(w.nodes[0].engine.boxes_owed(&d), 0);
    w.writes(0, "d", "after").unwrap();
    w.tell();
    assert!(w.hears(5, &before) && w.reads(5, "d").as_deref() == Some("after"));
}

// spec/history.md §12 What a held thing needs: a grant write that never could have applied keeps nothing of whom it names.
// A may-granter's commit puts a grant it may and one it may not, naming K, whose record came in the pass that brought it.
#[test]
fn who_a_grant_that_never_could_have_applied_names_is_not_kept() {
    let mut w = World::new(4);
    w.make(&["t", "K"]);
    w.may_grant("t", "#1", Read);
    w.given(&[("t", "#3", Read)]);
    let (t, k) = (w.things["t"], w.things["K"]);
    w.nodes[3].engine.unhold(Strong(k)).unwrap();
    let grants = [("#2", Read), ("K", Admin)].map(|(a, r)| (w.actor(a), Some(grant(r))));
    let c = w.aside(1, |w| assert!(w.nodes[1].engine.sign_role(&t, None, &grants, &[]).unwrap().is_some()));
    let two = w.node(2);
    let pass = w.nodes[3].engine.open_pass();
    w.serves(3, &c[0]).unwrap();
    let records = [(0, k), (2, two)].map(|(i, x)| w.nodes[i].engine.core.created(&x).unwrap().clone());
    w.nodes[3].engine.learn_records(records.into()).unwrap();
    assert!(w.has(3, &c[0]));
    w.nodes[3].engine.close_pass(pass).unwrap();
    w.nodes[3].engine.passes_in_flight(&BTreeSet::new()).unwrap();
    assert_eq!([two, k].map(|x| w.nodes[3].engine.knows(&x)), [true, false]);
}

// spec/keys.md §7, §9 (the model withheld, `tips`): #1 writes M and X, which M reads, makes M's key j and X's key K sealed to it,
// and is removed from both, unheard. #2, not in M, has not heard of j: it wrote under K, carries it nowhere, and boxes it to
// #3, granted on X since, who reads that from X's kept unit alone. M was boxed there and is boxed no second time.
#[test]
fn what_is_under_a_fallen_key_sealed_to_one_not_heard_of() {
    let mut w = World::new(4);
    w.make(&["M", "X"]);
    w.given(&[("M", "#1", Write), ("X", "M", Read), ("X", "#1", Write), ("X", "#2", Admin)]);
    let (m, x) = (w.things["M"], w.things["X"]);
    w.gone.extend(0..4);
    let made = |w: &World, t: Tid| w.made.iter().filter(|p| CommitBlob::decode(&p.bytes).unwrap().header.aspects[0].tid == t).cloned().collect::<Vec<_>>();
    w.nodes[1].engine.rotate_now(&m).unwrap();
    w.nodes[1].engine.rotate_now(&x).unwrap();
    w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    w.gone.remove(&1);
    w.note();
    w.gone.insert(1);
    let k = w.current("X");
    let pass = w.nodes[2].engine.open_pass();
    for p in made(&w, x) {
        let _ = w.serves(2, &p);
    }
    let c = w.writes(2, "X", "under K").unwrap();
    assert_eq!(w.nodes[2].engine.package(&c).unwrap().unwrap().under.first().unwrap().2, k);
    w.nodes[2].engine.close_pass(pass).unwrap();
    let ends = w.aside(0, |w| ["M", "X"].iter().for_each(|on| w.removes(0, on, "#1")));
    for p in &ends {
        w.serves(2, p).unwrap();
    }
    assert!(!w.keys_at(2, "X").contains(&k));
    w.grants_with(2, "X", "#3", Read, History::All);
    // what a store has of #2 alone
    w.gone.remove(&2);
    w.note();
    let pass = w.nodes[3].engine.open_pass();
    for u in [Unit::kept(x), Unit::permissions(m), Unit::permissions(w.node(2)), Unit::kept(x)] {
        w.serve(2, 3, &u);
    }
    w.nodes[3].engine.close_pass(pass).unwrap();
    assert_eq!(w.reads(3, "X").as_deref(), Some("under K"));
    let boxes: Vec<Actor> = w.keys_parts("X").into_iter().flat_map(|p| p.sealed_to.into_keys()).filter(|b| b.key == k).map(|b| b.actor).collect();
    let at = |a: &str| boxes.iter().filter(|b| **b == w.actor(a)).count();
    assert_eq!((at("M"), at("#3")), (1, 1));
}

// spec/validity.md §1.9 (the model taken, `dropping`): #2, in M, removes #0 from t, naming what #3 did there by M's grant. It has
// heard since that who granted #3 in M had been removed before, so nothing of #3's stands with it. It still hands on that
// grant: a node served by it alone takes the removal.
#[test]
fn a_removal_resting_on_a_grant_that_fell_since() {
    let mut w = World::new(6);
    w.make(&["M", "t"]);
    w.given(&[("M", "#1", Admin), ("M", "#2", Read), ("t", "M", Admin), ("t", "#1", Read), ("t", "#2", Admin), ("t", "#4", Read), ("t", "#5", Read)]);
    let m = w.things["M"];
    w.nodes[5].engine.unhold(Strong(m)).unwrap();
    w.gone.extend(0..6);
    let ends = w.aside(0, |w| w.removes(0, "M", "#1"));
    let grants = w.aside(1, |w| w.grants_with(1, "M", "#3", Admin, History::All));
    let pass = w.nodes[3].engine.open_pass();
    for p in &grants {
        w.serves(3, p).unwrap();
    }
    all_to(&mut w, 1, "M", 3);
    all_to(&mut w, 1, "t", 3);
    let removes = w.aside(3, |w| w.removes(3, "t", "#4"));
    w.nodes[3].engine.close_pass(pass).unwrap();
    let pass = w.nodes[2].engine.open_pass();
    for p in &grants {
        w.serves(2, p).unwrap();
    }
    let three = w.node(3);
    w.serve(3, 2, &Unit::permissions(three));
    for p in &removes {
        w.serves(2, p).unwrap();
    }
    w.nodes[2].engine.close_pass(pass).unwrap();
    assert_eq!((w.role(2, "M", "#3"), w.role(2, "t", "#4")), (Some(Admin), None));
    let last = w.aside(2, |w| w.removes(2, "t", "#1")).pop().unwrap();
    let names = |p: &Package, of: &Package| CommitBlob::decode(&p.bytes).unwrap().header.role.unwrap().names().any(|c| *c == of.id);
    assert!(removes.iter().any(|p| names(&last, p)));
    for p in &ends {
        w.serves(2, p).unwrap();
    }
    assert_eq!((w.role(2, "M", "#3"), w.role(2, "t", "#4")), (None, Some(Read)));
    w.gone = [0, 1, 3, 4].into();
    w.note();
    w.sync(5);
    assert!(w.has(5, &last) && w.role(5, "t", "#1").is_none(), "{:?}", w.nodes[5].engine.pending());
}

// spec/keys.md §7, §9: the same of a key the other side of a fork made is boxed to nobody. #1, that made j, removes #0 from X
// with K; #0 removes #1, neither having heard. #2 read under K first and takes #0's side: it boxes #3 at none of #1's keys.
#[test]
fn a_fallen_key_of_the_other_side_is_boxed_to_nobody() {
    let mut w = World::new(4);
    w.make(&["M", "X"]);
    w.given(&[("M", "#1", Write), ("X", "M", Read), ("X", "#1", Admin), ("X", "#2", Admin)]);
    let m = w.things["M"];
    w.gone.extend(0..4);
    let ends = w.aside(0, |w| w.removes(0, "X", "#1"));
    let made = w.aside(1, |w| {
        w.nodes[1].engine.rotate_now(&m).unwrap();
        w.nodes.iter().for_each(|p| p.clock.advance(1_000));
        w.removes(1, "X", "#0");
    });
    let made: Vec<_> = made.into_iter().filter(|p| CommitBlob::decode(&p.bytes).unwrap().header.aspects[0].tid != m).collect();
    let k = *w.keys_at(1, "X").first().unwrap();
    let pass = w.nodes[2].engine.open_pass();
    for p in &made {
        w.serves(2, p).unwrap();
    }
    let c = w.writes(2, "X", "under K").unwrap();
    assert_eq!(w.nodes[2].engine.package(&c).unwrap().unwrap().under.first().unwrap().2, k);
    w.nodes[2].engine.close_pass(pass).unwrap();
    for p in &ends {
        w.serves(2, p).unwrap();
    }
    w.sides(2, 0);
    assert!(!w.keys_at(2, "X").contains(&k) && w.nodes[2].engine.opens(&w.things["X"], &k));
    let grants = w.aside(2, |w| w.grants_with(2, "X", "#3", Read, History::All));
    let boxed = |p: &Package| {
        let b = CommitBlob::decode(&p.bytes).unwrap();
        let ai = b.header.aspects.iter().position(|a| a.ak.as_str() == "keys.0")?;
        Some(ct::KEYS.decode(&part(&b, ai)?).unwrap().sealed_to.into_keys().map(|x| x.key).collect::<BTreeSet<_>>())
    };
    let boxed: BTreeSet<KeyId> = grants.iter().filter_map(boxed).flatten().collect();
    assert!(!boxed.is_empty() && !boxed.contains(&k), "{boxed:?}");
}

// spec/history.md §11 Nobody writes on it after: #2, that has not heard of #1's destruction of M, removes one and then
// another. Both are held where M is destroyed, the second, which names the first, waiting for nothing.
#[test]
fn role_commits_on_a_destroyed_thing_are_held() {
    let mut w = World::new(5);
    w.make(&["M", "t"]);
    w.given(&[("M", "#1", Admin), ("M", "#2", Admin), ("M", "#3", Read), ("t", "M", Read), ("t", "#4", Read)]);
    let m = w.things["M"];
    w.gone.extend(0..5);
    let ends = w.aside(1, |w| {
        w.nodes[1].engine.destroy(&m).unwrap();
        w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    });
    let after = w.aside(2, |w| ["#0", "#3"].iter().for_each(|a| w.removes(2, "M", a)));
    for i in [3, 4] {
        for p in ends.iter().chain(&after) {
            w.serves(i, p).unwrap();
        }
        assert!(w.nodes[i].engine.destroyed(&m) || i == 4, "node {i}");
        assert!(after.iter().all(|p| w.has(i, p) && !w.nodes[i].engine.pends(&p.id)), "node {i}");
    }
}
