//! A grant is shown where it is used (spec/sync-judgement.md, Who is shown whom, §2 Evidence; spec/commits.md §2
//! Marks, Opens): who acted on a thing through an actor is shown to the thing's holders and stores, to no other
//! thing's, and no longer than they hold what it did.

use super::*;
use osis_commit::{Opens, grant_mark, mark_secret};

/// `pack` without its `roles.0` part.
pub(super) fn header_of(pack: &Package) -> Package {
    let mut b = CommitBlob::decode(&pack.bytes).unwrap();
    let h = b.header.clone();
    b.parts.retain(|p| h.aspects[p.ai].ak.as_str() != "roles.0");
    Package { bytes: b.encode(), ..pack.clone() }
}

impl World {
    /// A thing minted with the actor `with`, so that it shows it used.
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

    /// The secret of `who`'s grant on `on`, as each of the commits that write it holds it.
    fn secrets(&self, on: &str, who: &str) -> Vec<[u8; 32]> {
        let a = self.actor(who);
        let of = |p: &Package| {
            let b = CommitBlob::decode(&p.bytes).unwrap();
            let ai = b.header.aspects.iter().position(|x| x.ak.as_str() == "roles.0").unwrap();
            ct::ROLES.decode(&part(&b, ai).unwrap()).unwrap()[&a].secret.unwrap()
        };
        self.grants_of(on, who).iter().map(of).collect()
    }

    /// The current keys of actor `on` as node `i` reads them.
    pub(super) fn keys_at(&self, i: usize, on: &str) -> BTreeSet<KeyId> {
        self.nodes[i].engine.challenge_keys(&self.things[on]).into_iter().flatten().map(|k| k.0).collect()
    }

    /// The entries of commit `c` that each unit of `on` node `i` holds carries.
    fn carried(&mut self, i: usize, on: &str, c: &CommitId) -> Vec<Entry> {
        let t = self.things[on];
        [Unit::thing(t), Unit::kept(t)].iter().flat_map(|u| self.nodes[i].engine.unit_bodies(u, c).unwrap().iter().cloned().collect::<Vec<_>>()).collect()
    }
}

/// M, with a writer #1, a reader #2 and a reader #3; t and u, minted with it. #4 reads t alone and #5 keeps it in
/// a blind store; #6 reads u.
pub(super) fn team() -> World {
    let mut w = World::new(7);
    w.make(&["M"]);
    w.given(&[("M", "#1", Write), ("M", "#2", Read), ("M", "#3", Read)]);
    w.mint("t", "M");
    w.mint("u", "M");
    w.given(&[("t", "#4", Read), ("t", "#5", Sync), ("u", "#6", Read)]);
    w
}

pub(super) const MEMBERS: [&str; 3] = ["#1", "#2", "#3"];

// Shown where used: who writes t is shown to t's reader and its store, to nobody who holds u alone. Who signs
// nothing is shown to nobody. Who signs a role commit of M is shown to all that follow it.
#[test]
fn shown_where_used() {
    let mut w = team();
    assert!([4, 5, 6].iter().all(|i| w.knows(*i, "M", &MEMBERS).is_empty()), "nobody acted");
    w.writes(1, "t", "one").unwrap();
    w.tell();
    assert_eq!(w.reads(4, "t").as_deref(), Some("one"));
    assert_eq!(w.knows(4, "M", &MEMBERS), ["#1"], "t's reader");
    assert!(w.knows(6, "M", &MEMBERS).is_empty(), "u's reader");
    // a store judges what a writer signs there, by the statement that goes with it
    w.will_sign(1, "t");
    assert_eq!(w.knows(5, "M", &MEMBERS), ["#1"], "t's store");
    assert!(w.knows(6, "M", &MEMBERS).is_empty(), "u's reader");
    // #1 ends a member: a role commit of M
    w.grants(0, "M", "#1", Admin);
    assert!(w.knows(6, "M", &MEMBERS).is_empty(), "a raise is no act of who is raised");
    w.removes(1, "M", "#3");
    w.tell();
    assert_eq!([4, 5, 6].map(|i| w.knows(i, "M", &MEMBERS)), [["#1"]; 3], "every follower");
}

// A leave shows its actor's ID and nothing it held, and stands at everyone; so does a removal.
#[test]
fn who_goes_is_not_shown() {
    let mut w = team();
    let (m, a) = (w.things["M"], w.actor("#2"));
    w.nodes[2].engine.lower(&m, &Lowering { actor: a, new: None, retain: Some(false) }).unwrap();
    w.tell();
    w.removes(0, "M", "#3");
    w.tell();
    let keys = w.keys_at(0, "M");
    let named = |w: &World, i: usize| w.made.iter().filter_map(|p| w.nodes[i].engine.header(&p.id)?.role.clone()).any(|r| r.ends.contains(&a));
    for i in [4, 5, 6] {
        // #1, a writer, rotates after the leave
        assert!(w.knows(i, "M", &["#2", "#3"]).is_empty() && named(&w, i), "node {i}");
        assert_eq!(w.keys_at(i, "M"), keys, "node {i}");
    }
}

// Counts alike: whoever follows M and whoever holds it read the same current keys, step by step, with grants nobody
// used between them, and two admins that remove each other.
#[test]
fn a_follower_counts_keys_as_a_holder_does() {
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
    for (n, step) in steps.iter().enumerate() {
        step(&mut w);
        w.tell();
        for i in [4, 6] {
            assert_eq!(w.keys_at(i, "M"), w.keys_at(0, "M"), "step {n}, node {i}");
        }
    }
}

/// What opens a grant of these secrets.
fn opened(secrets: Vec<[u8; 32]>) -> Vec<[u8; 32]> {
    let mut m: Vec<_> = secrets.iter().map(mark_secret).collect();
    m.sort_unstable();
    m
}

/// A leave from `on` by the key actor of node `by`, opening `secrets` and naming `names`, its grant written by nobody.
fn leave_of(w: &mut World, by: usize, on: &str, secrets: Vec<[u8; 32]>, names: &[CommitId]) -> Package {
    let t = w.things[on];
    let actor = w.nodes[by].engine.identity().actor().clone();
    let a = Actor::Key(actor.id());
    let p = w.nodes[by].engine.sign_leave(&t, &actor, Opens { keys: Some(actor.keys().clone()), secrets: opened(secrets) }, names).unwrap();
    w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    assert_eq!(CommitBlob::decode(&p.bytes).unwrap().header.role.unwrap().ends, [a]);
    p
}

// A stranger's leave (hostile): a key never granted on M signs one, with no secret of M's or, as M's reader, with
// another member's. It pends at a holder, a follower and a store, and a commit that names it with it.
#[test]
fn a_leave_of_who_was_never_granted_anything() {
    let mut w = team();
    let another = w.secrets("M", "#1");
    for secrets in [vec![[7; 32]], another] {
        let mut w = w.copy();
        let before = w.keys_at(0, "M");
        let p = leave_of(&mut w, 2, "M", secrets, &[]);
        for i in [0, 4, 5, 6] {
            w.serves(i, &header_of(&p)).unwrap();
            assert!(w.nodes[i].engine.pends(&p.id), "node {i}");
        }
        w.tell();
        assert!([0, 4, 6].iter().all(|i| w.keys_at(*i, "M") == before), "nobody rotates");
    }
}

// One leave gives per grant written to a party, whoever reads it: the first of a key actor stands, its second does
// not, and one after it is granted again does.
#[test]
fn one_leave_for_each_grant() {
    let mut w = team();
    let k = w.nodes[2].engine.identity().actor().clone();
    let a = Actor::Key(k.id());
    let m = w.things["M"];
    let g = ct::Grant { keys: Some(k.keys().clone()), ..grant(Read) };
    let gives = |w: &World, p: &Package| [0, 4, 6].map(|i| w.nodes[i].engine.gives(&p.id));
    for round in 0..2 {
        w.nodes[0].engine.grant(&m, a, &g).unwrap();
        w.tell();
        let secrets = w.nodes[0].engine.grant_secrets(&m, &a);
        assert_eq!(secrets.len(), 1, "a grant again repeats the secret");
        let first = leave_of(&mut w, 2, "M", secrets.clone(), &[]);
        let second = leave_of(&mut w, 2, "M", secrets, &[]);
        for p in [&first, &second] {
            for i in [0, 4, 6] {
                w.serves(i, p).unwrap();
            }
        }
        assert_eq!((gives(&w, &first), gives(&w, &second)), ([true; 3], [false; 3]), "round {round}");
        w.tell();
        assert!([4, 6].iter().all(|i| w.keys_at(*i, "M") == w.keys_at(0, "M")));
    }
    // one made up beside it opens nothing: the leave waits
    let secrets = [w.nodes[0].engine.grant_secrets(&m, &a)[0], [7; 32]].into();
    let p = leave_of(&mut w, 2, "M", secrets, &[]);
    for i in [0, 4, 6] {
        w.serves(i, &p).unwrap();
        assert!(w.nodes[i].engine.pends(&p.id), "node {i}");
    }
}

// A party lowered by an admin, or that lowers itself, still has a grant to leave: its leave gives. A lowering of one's
// own that leaves a grant is judged by its parts, and shows who signed it as any role commit does; one that lowers
// nothing gives nothing, so no follower is shown it.
#[test]
fn a_leave_after_a_lowering() {
    for by in [0, 1] {
        let mut w = team();
        let (m, one) = (w.things["M"], w.actor("#1"));
        w.lowers(by, "M", "#1", Read);
        w.tell();
        assert_eq!(w.knows(4, "M", &["#1"]), if by == 1 { vec!["#1"] } else { vec![] });
        let before = w.made.len();
        w.nodes[1].engine.lower(&m, &Lowering { actor: one, new: None, retain: Some(false) }).unwrap();
        w.note();
        let leave = w.made[before..].iter().find(|p| CommitBlob::decode(&p.bytes).unwrap().header.role.is_some_and(|r| r.opens.is_some())).unwrap().id;
        // who may rotate hears of it first: until then #1 opens what is current
        w.sync(0);
        w.note();
        w.tell();
        assert!([0, 4, 6].iter().all(|i| w.nodes[*i].engine.gives(&leave)), "by {by}");
        assert!([4, 6].iter().all(|i| w.keys_at(*i, "M") == w.keys_at(0, "M")), "by {by}");
    }
    let mut w = team();
    for _ in 0..3 {
        let c = w.signs(1, "M", &["#1"], false, &[("#1", Some(Admin))], &["roles.0"]).id;
        assert!([4, 5, 6].iter().all(|i| !w.nodes[*i].engine.gives(&c) && w.knows(*i, "M", &MEMBERS).is_empty()), "what lowers nothing");
    }
    assert_eq!(w.role(0, "M", "#1"), Some(Write));
}

// A granter's header marks a stranger beside whom it grants (hostile): the stranger's leave stands for whoever holds M
// and whoever follows it alike, as all judge it by headers, and it has one.
#[test]
fn a_leave_of_one_marked_and_not_granted() {
    let mut w = team();
    w.grants(0, "M", "#3", Admin);
    let who = w.actor("#5");
    w.show(3, who.thing().unwrap());
    let stranger = Actor::Key(w.nodes[2].engine.identity().actor().id());
    w.signs_with(3, "M", &[], false, &[("#5", Some(Read))], &["roles.0"], |puts, _| puts.push((stranger, [9; 32])));
    w.tell();
    let leaves = [leave_of(&mut w, 2, "M", vec![[9; 32]], &[]), leave_of(&mut w, 2, "M", vec![[9; 32]], &[])];
    for p in &leaves {
        for i in [0, 4, 6] {
            w.serves(i, p).unwrap();
        }
    }
    assert_eq!(leaves.map(|p| [0, 4, 6].map(|i| w.nodes[i].engine.gives(&p.id))), [[true; 3], [false; 3]]);
    w.tell();
    assert!([4, 6].iter().all(|i| w.keys_at(*i, "M") == w.keys_at(0, "M")));
}

// Marked by one who may grant nothing (hostile), a reader or an admin removed that dates it back: the leave of who it
// marked gives nowhere, so no junk of one removed stays with whoever holds M or follows it. One that does not name what
// marked it waits: who is handed the leave would lack the mark.
#[test]
fn a_leave_of_one_marked_by_who_may_not() {
    let mut w = team();
    w.grants(0, "M", "#3", Admin);
    let k = Actor::Key(w.nodes[2].engine.identity().actor().id());
    for by in [2, 3] {
        let (mut w, mut back) = (w.copy(), w.copy());
        let me = format!("#{by}");
        let marks = back.signs_with(by, "M", &[], false, &[(&me, Some(Read))], &[], |puts, _| puts.push((k, [9; 32])));
        let (named, unnamed) = (leave_of(&mut back, 2, "M", vec![[9; 32]], &[marks.id]), leave_of(&mut back, 2, "M", vec![[9; 32]], &[]));
        w.nodes.iter().for_each(|p| p.clock.advance(10_000));
        if by == 3 {
            w.removes(0, "M", "#3");
            w.note();
            // who hears of the removal last took the leave at first
            for p in [&marks, &named] {
                w.serves(1, p).unwrap();
            }
            assert!(w.nodes[1].engine.gives(&named.id));
            w.tell();
        }
        for i in [0, 1, 4] {
            for p in [&marks, &named, &unnamed] {
                w.serves(i, p).unwrap();
            }
            let e = &mut w.nodes[i].engine;
            assert_eq!(e.holds_commit(&named.id), i != 4 || by == 3, "{me} at node {i}");
            assert!(!e.gives(&named.id) && !e.gives(&marks.id), "{me} at node {i}");
            assert!(e.pends(&unnamed.id), "{me} at node {i}");
        }
    }
}

// A thing's leave: signed by a member of the thing that leaves. Those who follow M judge it, shown that member's
// grant inside the thing and no other's.
#[test]
fn a_thing_leaves() {
    let mut w = World::new(5);
    w.make(&["M", "P"]);
    w.given(&[("P", "#1", Admin), ("P", "#2", Read), ("M", "P", Write), ("M", "#3", Read)]);
    w.mint("t", "M");
    w.given(&[("t", "#4", Read)]);
    let (m, p) = (w.things["M"], w.actor("P"));
    w.nodes[1].engine.lower(&m, &Lowering { actor: p, new: None, retain: Some(false) }).unwrap();
    w.tell();
    assert_eq!(w.knows(4, "P", &["#1", "#2"]), ["#1"]);
    assert_eq!(w.role(4, "M", "P"), None);
    assert_eq!(w.keys_at(4, "M"), w.keys_at(0, "M"));
}

// The same by a stranger (hostile): an actor never granted on M, whose own admin signs its leave, opening a secret of
// another's. It pends at whoever holds M and whoever follows it.
#[test]
fn a_thing_never_granted_leaves() {
    let mut w = World::new(5);
    w.make(&["M", "P"]);
    w.given(&[("P", "#1", Admin), ("M", "#1", Read), ("M", "#3", Write)]);
    w.mint("t", "M");
    w.given(&[("t", "#4", Read)]);
    let secrets = w.secrets("M", "#3");
    let before = w.keys_at(0, "M");
    let p = w.signs_with(1, "M", &["P"], false, &[("P", None)], &[], |_, opens| *opens = Some(Opens { keys: None, secrets: opened(secrets) }));
    for i in [0, 3, 4] {
        assert!(!w.nodes[i].engine.holds_commit(&p.id) && !w.nodes[i].engine.gives(&p.id), "node {i}");
    }
    assert_eq!(w.keys_at(4, "M"), before);
}

// A thing's leave by one who is no admin in it (hostile), a writer of P that opens P's own secret: P stays, for
// whoever holds M and whoever follows it.
#[test]
fn a_writer_in_a_thing_signs_its_leave() {
    let mut w = World::new(5);
    w.make(&["M", "P"]);
    w.given(&[("P", "#1", Write), ("M", "P", Write), ("M", "#3", Read)]);
    w.mint("t", "M");
    w.given(&[("t", "#4", Read)]);
    let secrets = w.secrets("M", "P");
    let p = w.signs_with(1, "M", &["P"], false, &[("P", None)], &[], |_, opens| *opens = Some(Opens { keys: None, secrets: opened(secrets) }));
    w.tell();
    for i in [0, 3, 4] {
        assert!(!w.nodes[i].engine.gives(&p.id), "node {i}");
        assert_eq!(w.keys_at(i, "M"), w.keys_at(0, "M"), "node {i}");
    }
    assert_eq!(w.role(0, "M", "P"), Some(Write));
    // who holds M goes on by a key that rests on no end of P
    let (m, all) = (w.things["M"], ["#0", "P", "#3"].map(|a| w.actor(a)));
    w.nodes[0].engine.rotate_boxing_only(&m, &all).unwrap();
    w.tell();
    assert!(!w.keys_at(0, "M").is_empty() && w.keys_at(4, "M") == w.keys_at(0, "M"));
}

// Two hops, a key in M1, M1 in M2, M2 on t: t carries a copy for each, and its holders hold no other grant of either.
// One held back: the act waits, refused by nobody, and applies when it comes.
#[test]
fn an_act_through_two_actors() {
    let mut w = World::new(5);
    w.make(&["M", "N"]);
    w.given(&[("M", "#1", Write), ("M", "#2", Read), ("N", "M", Write), ("N", "#3", Read)]);
    w.mint("t", "N");
    w.given(&[("t", "#4", Read)]);
    assert!(w.knows(4, "M", &MEMBERS).is_empty() && w.knows(4, "N", &["M", "#3"]).is_empty());
    let c = w.writes(1, "t", "one").unwrap();
    let mut late = w.copy();
    w.tell();
    assert_eq!((w.knows(4, "M", &MEMBERS), w.knows(4, "N", &["M", "#3"])), (vec!["#1"], vec!["M"]));
    assert_eq!(w.reads(4, "t").as_deref(), Some("one"));
    for (on, who) in [("M", "#1"), ("N", "M")] {
        let part = w.grants_of(on, who).pop().unwrap();
        assert_eq!(w.carried(4, "t", &part.id).len(), 1, "{who} on {on}");
        let mut w = late.copy();
        w.gone.insert(4);
        w.tell();
        let pass = w.nodes[4].engine.open_pass();
        for p in w.made.clone() {
            let h = CommitBlob::decode(&p.bytes).unwrap().header;
            let mine = [w.things["t"], w.things["M"], w.things["N"], w.node(1)].contains(&h.aspects[0].tid);
            if mine && (h.role.is_some() || p.id == c) {
                w.serves(4, &if p.id == part.id { header_of(&p) } else { p }).unwrap();
            }
        }
        assert_ne!(w.reads(4, "t").as_deref(), Some("one"), "{who} on {on} held back");
        assert!(w.nodes[4].engine.pends(&c), "{who} on {on} held back");
        w.serves(4, &part).unwrap();
        assert_eq!(w.reads(4, "t").as_deref(), Some("one"), "{who} on {on} came");
        w.nodes[4].engine.close_pass(pass).unwrap();
    }
}

// No growth: copies of real grants that nothing on t rests on are let go as they come, and so are those of an act
// once nothing of it is held.
#[test]
fn evidence_goes_with_what_it_judged() {
    let mut w = team();
    // they hold no strong to M: M would be wanted, and its grants that come kept (spec/sync-set.md §2)
    let m = w.things["M"];
    for i in [4, 5, 6] {
        w.nodes[i].engine.unhold(Strong(m)).unwrap();
    }
    w.tell();
    let all: Vec<Package> = MEMBERS.iter().flat_map(|a| w.grants_of("M", a)).collect();
    for i in [4, 5, 6] {
        for p in &all {
            w.serves(i, p).unwrap();
            assert!(w.carried(i, "t", &p.id).is_empty() && w.carried(i, "u", &p.id).is_empty(), "node {i}");
        }
        assert!(w.knows(i, "M", &MEMBERS).is_empty(), "node {i}");
    }
    let part = w.grants_of("M", "#1").pop().unwrap();
    // the body alone: the statement written with it stays, and what judges that
    let body = w.writes(1, "t", "one").unwrap();
    w.note();
    let body = w.made.iter().find(|p| p.id == body).unwrap().clone();
    let pass = w.nodes[4].engine.open_pass();
    w.show(4, w.node(1));
    w.serves(4, &part).unwrap();
    w.serves(4, &body).unwrap();
    w.nodes[4].engine.close_pass(pass).unwrap();
    assert_eq!(w.reads(4, "t").as_deref(), Some("one"));
    assert_eq!(w.knows(4, "M", &MEMBERS), ["#1"]);
    assert!(!w.carried(4, "t", &part.id).is_empty());
    // its body was all of it there: purged, nothing rests on the grant
    let t = w.things["t"];
    let mut m = Mutation::new();
    m.purge(osis_commit::PurgeItem::Aspect { tid: t, ak: REG.name() });
    let purge = w.nodes[0].engine.commit(m).unwrap().unwrap();
    w.note();
    w.serves(4, &w.made.iter().find(|p| p.id == purge).unwrap().clone()).unwrap();
    assert!(w.knows(4, "M", &MEMBERS).is_empty());
    assert!(w.carried(4, "t", &part.id).is_empty());
}

/// Node `i`, which follows M for t alone, is shown every role commit made, in the order made, those of `hidden` as
/// their headers.
pub(super) fn hides(w: &mut World, i: usize, hidden: &[CommitId]) {
    let pass = w.nodes[i].engine.open_pass();
    let mut made: Vec<(CommitBlob, Package)> = w.made.iter().map(|p| (CommitBlob::decode(&p.bytes).unwrap(), p.clone())).collect();
    made.sort_by_key(|x| x.0.header.ts);
    for (b, p) in made {
        let on = b.header.aspects[0].tid;
        if on == w.things["M"] || on == w.things["t"] || (0..w.nodes.len()).any(|n| on == w.node(n)) && b.header.role.is_some() {
            let _ = w.serves(i, &if hidden.contains(&p.id) { header_of(&p) } else { p });
        }
    }
    w.nodes[i].engine.close_pass(pass).unwrap();
}

// Held back: an earlier grant, its part kept back, leaves a later may-grant grant to the same party undecided: the key
// the party makes by it is used by nobody who lacks the part, and counts for nothing once it comes. However many
// grants nobody used are held as headers, nothing is undecided by them.
#[test]
fn a_grant_held_back_before_a_may_grant_grant() {
    let mut w = team();
    let (m, one) = (w.things["M"], w.actor("#1"));
    w.nodes[0].engine.grant(&m, one, &ct::Grant { may_grant: true, ..grant(Write) }).unwrap();
    w.tell();
    w.grants(0, "M", "#5", Read);
    w.removes(0, "M", "#5");
    w.tell();
    let before = w.keys_at(4, "M");
    w.gone.extend([0, 4]);
    // neither has heard the other: the admin's grant is the earlier
    w.grants_with(0, "M", "#5", Read, History::All);
    w.grants_with(1, "M", "#5", Write, History::All);
    w.tell();
    let all = ["#0", "#1", "#2", "#3", "#5"].map(|a| w.actor(a));
    w.nodes[5].engine.rotate_boxing_only(&m, &all).unwrap();
    w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    w.note();
    let made = w.keys_at(5, "M");
    w.gone.clear();
    w.note();
    let kept_back = w.grants_of("M", "#5").into_iter().find(|p| CommitBlob::decode(&p.bytes).unwrap().header.author == w.node(0) && !w.nodes[1].engine.holds_commit(&p.id)).unwrap();
    hides(&mut w, 4, &[kept_back.id]);
    assert!(w.keys_at(4, "M").is_disjoint(&made), "undecided: used by nobody");
    assert!(made.iter().all(|k| w.nodes[4].engine.frozen(&m).contains(k)), "and not refused");
    w.serves(4, &kept_back).unwrap();
    assert!(w.keys_at(4, "M").is_disjoint(&made) && w.nodes[4].engine.frozen(&m).is_empty());
    w.tell();
    assert_eq!((w.keys_at(4, "M"), w.keys_at(0, "M")), (before.clone(), before));
}

// A false mark (hostile): a granter marks its own grant to one as another's. No secret marks another's grant, so the
// part that puts one its header does not mark puts nothing, and what the other writes is decided.
#[test]
fn a_mark_of_anothers_grant() {
    let mut w = team();
    w.grants(0, "M", "#3", Admin);
    let anothers = w.secrets("M", "#1")[0];
    let who = w.actor("#5");
    w.show(3, who.thing().unwrap());
    let one = w.actor("#1");
    w.signs_with(3, "M", &[], false, &[("#5", Some(Read))], &["roles.0"], |puts, _| *puts = vec![(one, anothers)]);
    w.gone.insert(3);
    w.writes(1, "t", "one").unwrap();
    w.tell();
    assert_eq!(w.role(0, "M", "#5"), None);
    assert_eq!(w.reads(4, "t").as_deref(), Some("one"));
    assert!(!w.knows(4, "M", &["#1"]).is_empty());
    assert_ne!(grant_mark(&anothers, &[0; 16], &who), grant_mark(&anothers, &[0; 16], &one));
}

// Two secrets: two admins grant a party apart. Both parts are shown once it acts, and a third grant repeats one.
#[test]
fn two_admins_grant_one_party_apart() {
    let mut w = team();
    w.grants(0, "M", "#3", Admin);
    let m = w.things["M"];
    let who = w.actor("#5");
    w.show(0, who.thing().unwrap());
    w.show(3, who.thing().unwrap());
    for by in [0, 3] {
        w.nodes[by].engine.grant(&m, who, &grant(Write)).unwrap();
        w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    }
    w.tell();
    let apart = w.secrets("M", "#5");
    assert!(apart.len() == 2 && apart[0] != apart[1]);
    w.writes(5, "t", "five").unwrap();
    w.tell();
    let shown: Vec<bool> = w.grants_of("M", "#5").iter().map(|p| !w.carried(4, "t", &p.id).is_empty()).collect();
    assert_eq!(shown, [true, true]);
    w.grants(0, "M", "#5", Admin);
    assert!(apart.contains(&w.secrets("M", "#5")[2]));
    assert_eq!(w.role(4, "M", "#5"), Some(Admin));
}

// A finalize of a grant nobody was shown. Those who follow M are shown the grant it ends, and count the key it makes
// as a holder does. Held back from one, it is undecided there: the key is used by nobody, and refused by nobody.
#[test]
fn a_finalize_of_a_grant_nobody_was_shown() {
    let mut w = team();
    w.gone.insert(4);
    w.times(0, "M", "#2");
    w.tell();
    let before = w.keys_at(4, "M");
    w.finalizes(1, "M");
    w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    w.tell();
    let theirs: Vec<CommitId> = w.grants_of("M", "#2").iter().map(|p| p.id).collect();
    hides(&mut w, 4, &theirs);
    let (m, now) = (w.things["M"], w.keys_at(0, "M"));
    assert!(!now.is_empty() && now.is_disjoint(&before));
    assert_eq!(w.keys_at(6, "M"), now);
    assert!(w.keys_at(4, "M").is_disjoint(&now) && now.iter().all(|k| w.nodes[4].engine.frozen(&m).contains(k)));
    w.gone.clear();
    w.tell();
    assert_eq!(w.keys_at(4, "M"), now);
}

// A header that marks that grant, its part held back, dated back by an admin since removed (hostile): the removal
// leaves it out, so it hides nothing, and who follows M counts the finalize's key as a holder does.
#[test]
fn a_finalize_past_a_header_dated_back() {
    let mut w = team();
    w.grants(0, "M", "#3", Admin);
    w.times(0, "M", "#2");
    w.tell();
    let mut back = w.copy();
    let secret = w.secrets("M", "#2")[0];
    let who = w.actor("#2");
    let hidden = back.signs_with(3, "M", &[], false, &[("#3", Some(Read))], &[], |puts, _| puts.push((who, secret)));
    w.nodes.iter().for_each(|p| p.clock.advance(2_000));
    w.removes(0, "M", "#3");
    w.tell();
    w.finalizes(1, "M");
    w.tell();
    let now = w.keys_at(0, "M");
    for i in [0, 4, 6] {
        w.serves(i, &hidden).unwrap();
        assert_eq!(w.keys_at(i, "M"), now, "node {i}");
        assert!(w.nodes[i].engine.frozen(&w.things["M"]).is_empty(), "node {i}");
    }
}

// One of a grant that has not ended (hostile), and a key that names it: it ends nothing, for who holds M and who
// follows it alike.
#[test]
fn a_finalize_before_its_time() {
    let mut w = team();
    let m = w.things["M"];
    let p = w.signs(1, "M", &["#2"], false, &[("#2", None)], &["roles.0"]);
    w.nodes[1].engine.rotate_naming(&m, p.id).unwrap();
    w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    w.tell();
    assert_eq!(w.role(0, "M", "#2"), Some(Read));
    for i in [4, 6] {
        assert_eq!(w.keys_at(i, "M"), w.keys_at(0, "M"), "node {i}");
        assert!(w.nodes[i].engine.frozen(&m).is_empty(), "node {i}");
    }
}

// A statement nobody names is in no log, so who has a role and states it is shown to no follower. One that a hostile
// writer's key names is, or who follows M would wait for good for what whoever holds it goes by.
#[test]
fn a_key_that_names_a_statement() {
    let mut w = team();
    let (m, two) = (w.things["M"], w.node(2));
    let states = |w: &World, c: &CommitId| w.nodes[0].engine.header(c).is_some_and(|h| h.author == two && h.role.is_some() && h.aspects[0].tid == m);
    let stated = w.made.iter().map(|p| p.id).find(|c| states(&w, c)).expect("what #2 states of its role on M");
    assert!([4, 5, 6].iter().all(|i| !w.nodes[*i].engine.holds_commit(&stated)));
    let was = w.keys_at(4, "M");
    w.nodes[1].engine.rotate_naming(&m, stated).unwrap();
    w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    w.tell();
    for i in [4, 6] {
        assert_eq!(w.keys_at(i, "M"), w.keys_at(0, "M"), "node {i}");
        assert!(w.keys_at(i, "M").is_disjoint(&was) && w.nodes[i].engine.pending().is_empty(), "node {i}");
    }
}

// A may-granter that only reads d records d's derived key beside its grant, while an admin makes d an actor: who
// follows d counts that key as who holds d does, the grant shown to it or not.
#[test]
fn a_derived_key_recorded_beside_a_grant() {
    let mut w = World::new(6);
    w.make(&["M"]);
    let (m, one) = (w.things["M"], w.actor("#1"));
    let pass = w.nodes[0].engine.open_pass();
    w.show(0, one.thing().unwrap());
    w.nodes[0].engine.grant(&m, one, &ct::Grant { may_grant: true, ..grant(Read) }).unwrap();
    w.nodes[0].engine.close_pass(pass).unwrap();
    w.tell();
    w.mint("d", "M");
    let d = w.things["d"];
    let before = w.writes(0, "d", "before").unwrap();
    w.tell();
    w.show(1, w.actor("#5").thing().unwrap());
    w.gone.extend([0]);
    w.grants_with(1, "d", "#5", Read, History::All);
    w.nodes[0].engine.set_actor(&d, true).unwrap();
    w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    w.gone.clear();
    w.make(&["t"]);
    w.given(&[("t", "d", Read), ("t", "#4", Read)]);
    w.tell();
    assert!(!w.nodes[4].engine.closure_holds(&d));
    assert_eq!(w.keys_at(4, "d"), w.keys_at(0, "d"));
    // whom the reader granted is boxed at d's own key, and reads what was written before
    assert_eq!(w.nodes[0].engine.boxes_owed(&d), 0);
    w.writes(0, "d", "after").unwrap();
    w.tell();
    assert!(w.hears(5, &before) && w.reads(5, "d").as_deref() == Some("after"));
}
