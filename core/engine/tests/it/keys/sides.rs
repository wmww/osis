//! Which side of a fork a node is on (spec/validity.md §5.1, §5.2): the one it heard first, none where one delivery
//! brought both, or the one its user chose, for good until it chooses again.

use super::*;

/// Admins 0 and 1 of `t`, with a write of each made before either heard the other, removed each other; nodes 2 and
/// 3 write it and have heard nothing of it. The commits of 0, then those of 1.
fn apart() -> (World, [Vec<Package>; 2]) {
    let mut w = World::new(4);
    w.make(&["t"]);
    w.given(&[("t", "#1", Admin), ("t", "#2", Write), ("t", "#3", Write)]);
    let before = w.made.len();
    for (by, who, v) in [(0, "#1", "by zero"), (1, "#0", "by one")] {
        w.removes(by, "t", who);
        w.writes(by, "t", v).unwrap();
    }
    w.note();
    let made = w.made.split_off(before);
    let by = |w: &World, i: usize| made.iter().filter(|x| CommitBlob::decode(&x.bytes).unwrap().header.author == w.node(i)).cloned().collect();
    let sides = [by(&w, 0), by(&w, 1)];
    w.made.extend(made);
    (w, sides)
}

impl World {
    /// Node `i` hears `side`.
    pub(super) fn hears_of(&mut self, i: usize, side: &[Package]) {
        side.iter().for_each(|x| assert!(self.nodes[i].receive(x).is_ok()));
    }

    /// Which of admins 0 and 1 are on `t` at node `i`.
    fn admins(&self, i: usize) -> [bool; 2] {
        let r = self.nodes[i].engine.roster(&self.things["t"]);
        ["#0", "#1"].map(|n| r.contains_key(&self.actor(n)))
    }
}

#[test]
fn the_side_first_heard_stands_and_one_delivery_orders_nothing() {
    let (mut w, [zero, one]) = apart();
    w.hears_of(2, &zero);
    w.hears_of(2, &one);
    w.hears_of(3, &one);
    w.hears_of(3, &zero);
    assert_eq!((w.admins(2), w.admins(3)), ([true, false], [false, true]));
    let (mut w, [zero, one]) = apart();
    w.nodes[2].engine.begin_batch();
    w.hears_of(2, &one);
    w.hears_of(2, &zero);
    w.nodes[2].engine.end_batch().unwrap();
    let forks = w.nodes[2].engine.forks_held();
    assert!(forks.len() == 1 && forks[0].len() == 2 && forks[0].iter().all(|f| !f.stands), "{forks:?}");
    let (t, zero, one) = (w.things["t"], w.actor("#0"), w.actor("#1"));
    for f in &forks[0] {
        assert!(f.thing == t && f.roles.contains_key(&zero) != f.roles.contains_key(&one), "who would hold a role: {f:?}");
        assert_eq!(Some(f.author), [zero, one].iter().find(|a| f.roles.contains_key(a)).and_then(|a| a.thing()));
    }
    let mut m = Mutation::new();
    m.set(w.things["t"], &REG, &s("no side")).unwrap();
    let r = w.nodes[2].engine.commit(m);
    assert!(matches!(r, Err(Error::Pending(_))), "it writes nothing of it until a side is taken: {r:?}");
}

#[test]
fn a_side_chosen_stays_over_an_open_and_can_be_left_again() {
    let (mut w, [zero, one]) = apart();
    for i in [2, 3] {
        w.hears_of(i, &zero);
        w.hears_of(i, &one);
    }
    for (with, admins, v) in [(1, [false, true], "by one"), (0, [true, false], "by zero"), (1, [false, true], "by one")] {
        w.sides(2, with);
        // what was dropped as another side's comes again from who has it
        w.hears_of(2, &zero);
        w.hears_of(2, &one);
        for opened in [false, true] {
            if opened {
                w.nodes[2].restart(1).unwrap();
            }
            assert_eq!(w.admins(2), admins, "with {with}, opened {opened}");
            assert_eq!(w.reads(2, "t").as_deref(), Some(v), "with {with}, opened {opened}");
        }
    }
    assert_eq!((w.admins(3), w.reads(3, "t").as_deref()), ([true, false], Some("by zero")), "another's side is its own");
}

impl World {
    /// What `does` writes at node `by`, told nobody.
    pub(super) fn made_by(&mut self, by: usize, does: impl FnOnce(&mut World)) -> Vec<Package> {
        let before = self.made.len();
        does(self);
        self.note();
        let who = self.node(by);
        self.made[before..].iter().filter(|x| CommitBlob::decode(&x.bytes).unwrap().header.author == who).cloned().collect()
    }

    fn on(&self, i: usize, t: &str, who: &str) -> Option<Role> {
        self.nodes[i].engine.roster(&self.things[t]).get(&self.actor(who)).map(|g| g.role)
    }
}

// §5.2 Pending: with no side a node reads and writes nothing of the forked thing, nor of what that holds a role on;
// what arrives for either waits, and applies once a side is taken.
#[test]
fn a_node_with_no_side_waits_there_and_below() {
    let mut w = World::new(4);
    w.make(&["M", "T"]);
    w.given(&[("M", "#1", Admin), ("M", "#2", Write), ("T", "M", Write)]);
    w.writes(0, "T", "old").unwrap();
    w.tell();
    assert_eq!(w.reads(2, "T").as_deref(), Some("old"));
    let one = w.made_by(1, |w| w.removes(1, "M", "#0"));
    let zero = w.made_by(0, |w| w.removes(0, "M", "#1"));
    w.nodes[2].engine.begin_batch();
    for x in [&one, &zero] {
        w.hears_of(2, x);
    }
    w.nodes[2].engine.end_batch().unwrap();
    let (m, t) = (w.things["M"], w.things["T"]);
    let new = w.made_by(0, |w| _ = w.writes(0, "T", "new").unwrap());
    w.hears_of(2, &new);
    for x in [m, t] {
        assert!(w.nodes[2].engine.pending_on_a_fork(&x));
        assert_eq!(w.nodes[2].engine.role_on(&x), Some(Sync));
        let mut b = Mutation::new();
        b.set(x, &REG, &s("no side")).unwrap();
        assert!(matches!(w.nodes[2].engine.commit(b), Err(Error::Pending(_))));
    }
    assert!(w.nodes[2].engine.pends(&new.last().unwrap().id), "what comes waits");
    w.nodes[2].engine.passes_in_flight(&BTreeSet::new()).unwrap();
    let made = w.made.len();
    w.note();
    assert_eq!(w.made.len(), made, "it writes nothing there");
    w.nodes[2].restart(1).unwrap();
    assert!(w.nodes[2].engine.pending_on_a_fork(&t), "nor once opened again");
    w.sides(2, 0);
    assert_eq!(w.reads(2, "T").as_deref(), Some("new"));
    assert!(w.writes(2, "T", "by two").is_ok());
}

// §5.2 Another side's writes: of the other side a node reads nothing but that there is one; taking it applies the
// rest, and leaving it again undoes that.
#[test]
fn what_the_other_side_wrote_applies_once_it_is_taken() {
    let (mut w, [zero, one]) = apart();
    let more = w.made_by(1, |w| w.grants_with(1, "t", "#2", Admin, History::All));
    for x in [&zero, &one, &more] {
        w.hears_of(2, x);
    }
    let took = |w: &World| (w.admins(2), w.on(2, "t", "#2"));
    assert_eq!(took(&w), ([true, false], Some(Write)));
    w.sides(2, 1);
    assert_eq!(took(&w), ([false, true], Some(Admin)));
    w.sides(2, 0);
    assert_eq!(took(&w), ([true, false], Some(Write)));
}

/// The orders of `n` things.
fn orders(n: usize) -> Vec<Vec<usize>> {
    if n == 0 {
        return vec![vec![]];
    }
    orders(n - 1).into_iter().flat_map(|o| (0..n).map(move |at| { let mut o = o.clone(); o.insert(at, n - 1); o })).collect()
}

// §5.1, §5.2: forks over forks. Admins 0, 1 and 2, none hearing another, cross their removals; whatever order a node hears
// them in, opened again or not, the same choice reads the same.
#[test]
fn whatever_it_heard_first_one_choice_reads_alike() {
    let mut w = World::new(4);
    w.make(&["t"]);
    w.given(&[("t", "#1", Admin), ("t", "#2", Admin), ("t", "#3", Read)]);
    let made: Vec<_> = [(1, "#0"), (0, "#1"), (1, "#2"), (2, "#1")].map(|(by, who)| w.made_by(by, |w| w.removes(by, "t", who))).into();
    for (i, order) in orders(made.len()).iter().enumerate() {
        let mut x = w.copy();
        for k in order {
            x.hears_of(3, &made[*k]);
        }
        if i % 2 == 1 {
            x.nodes[3].restart(1).unwrap();
        }
        x.sides(3, 1);
        assert_eq!(["#0", "#1", "#2"].map(|n| x.on(3, "t", n).is_some()), [false, true, false], "{order:?}");
    }
}

// §5.2 Choosing: 1 lowers 0, then removes it; 0, hearing neither, raises node 3 and removes 1 in between. All three are of
// one fork, those that stand among them.
#[test]
fn a_fork_lists_what_stands_in_it() {
    let mut w = World::new(4);
    w.make(&["t"]);
    w.given(&[("t", "#1", Admin), ("t", "#2", Admin), ("t", "#3", Read)]);
    let t = w.things["t"];
    let zero = w.actor("#0");
    let first = w.made_by(1, |w| _ = w.nodes[1].engine.lower(&t, &Lowering { actor: zero, new: Some(grant(Write)), retain: None }).unwrap());
    w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    let raised = w.made_by(0, |w| w.grants_with(0, "t", "#3", Write, History::All));
    let removed = w.made_by(0, |w| w.removes(0, "t", "#1"));
    let second = w.made_by(1, |w| w.removes(1, "t", "#0"));
    for x in [&first, &second, &raised, &removed] {
        w.hears_of(3, x);
    }
    assert_eq!(w.admins(3), [false, true]);
    let told = w.nodes[3].engine.forks_held();
    assert!(told.iter().flatten().any(|f| f.commit == second.last().unwrap().id && f.stands), "{told:?}");
}

// §5.2 Its own: who made a lowering reads by it, whatever it hears after, opened again too; §5: nothing signed without
// the role makes a fork.
#[test]
fn a_remover_stands_by_its_own() {
    let (mut w, [zero, one]) = apart();
    w.hears_of(0, &one);
    w.hears_of(1, &zero);
    for (i, want) in [(0, [true, false]), (1, [false, true])] {
        for _ in 0..2 {
            assert_eq!(w.admins(i), want);
            let f = w.nodes[i].engine.forks_held();
            assert!(f.len() == 1 && f[0].iter().all(|t| t.stands == (t.author == w.node(i))), "{f:?}");
            w.nodes[i].restart(1).unwrap();
        }
    }
    let mut w = World::new(4);
    w.make(&["t"]);
    w.given(&[("t", "#1", Admin), ("t", "#2", Write), ("t", "#3", Read)]);
    w.signs(2, "t", true, &[("#0", None)], &[], &["roles.0"]);
    let by = w.made_by(0, |w| w.removes(0, "t", "#2"));
    w.hears_of(3, &by);
    assert_eq!(w.admins(3), [true, true]);
    assert!(w.nodes[3].engine.forks_held().is_empty());
    assert!(w.reads(3, "t").is_none() && !w.nodes[3].engine.pending_on_a_fork(&w.things["t"]));
}

// §5.2 Its own: who is removed answers by removing in turn, in one commit where two removed it: at its own node the answer
// stands and asks nothing, opened again too. Who has the answer second goes on as it was.
#[test]
fn a_removal_answered_is_a_choice_at_who_answers() {
    for removers in [&["#1"][..], &["#1", "#2"]] {
        let mut w = World::new(4);
        w.make(&["t"]);
        w.given(&[("t", "#1", Admin), ("t", "#2", Admin), ("t", "#3", Read)]);
        let t = w.things["t"];
        let theirs: Vec<_> = (1..=removers.len()).map(|by| w.made_by(by, |w| w.removes(by, "t", "#0"))).collect();
        for i in [0, 3] {
            theirs.iter().for_each(|x| w.hears_of(i, x));
            assert_eq!(w.on(i, "t", "#0"), None);
        }
        let all: Vec<Actor> = removers.iter().map(|a| w.actor(a)).collect();
        let back = w.made_by(0, |w| drop(w.nodes[0].engine.remove_all(&t, &all).unwrap()));
        w.hears_of(3, &back);
        for v in ["mine", "mine again"] {
            assert_eq!((w.on(0, "t", "#0"), w.on(0, "t", "#1")), (Some(Admin), None), "{removers:?}");
            assert!(!w.nodes[0].engine.pending_on_a_fork(&t) && w.writes(0, "t", v).is_ok());
            assert_eq!((w.on(3, "t", "#0"), w.on(3, "t", "#1")), (None, Some(Admin)), "{removers:?}");
            assert!(w.nodes[3].engine.forks(usize::MAX).0.iter().flatten().any(|f| f.author == w.node(0) && !f.stands));
            w.nodes[0].restart(1).unwrap();
            w.nodes[3].restart(1).unwrap();
        }
    }
}

// spec/validity.md §1.8: a list names nothing that fell at its writer. So an admin of one side who removes the other's ends
// the fork at every node, whatever side it was on.
#[test]
fn a_removal_by_a_third_ends_the_fork_everywhere() {
    let mut w = World::new(5);
    w.make(&["t"]);
    w.given(&[("t", "#1", Admin), ("t", "#2", Admin), ("t", "#3", Write), ("t", "#4", Write)]);
    let one = w.made_by(1, |w| w.removes(1, "t", "#0"));
    let zero = w.made_by(0, |w| w.removes(0, "t", "#1"));
    for (i, all) in [(2, [&zero, &one]), (3, [&one, &zero])] {
        all.iter().for_each(|x| w.hears_of(i, x));
    }
    assert_eq!((w.admins(2), w.admins(3)), ([true, false], [false, true]));
    // one heard both at once, and has no side
    w.nodes[4].engine.begin_batch();
    [&one, &zero].iter().for_each(|x| w.hears_of(4, x));
    w.nodes[4].engine.end_batch().unwrap();
    assert!(w.nodes[4].engine.pending_on_a_fork(&w.things["t"]));
    let ends = w.made_by(2, |w| w.removes(2, "t", "#1"));
    [3, 4].iter().for_each(|i| w.hears_of(*i, &ends));
    for i in [2, 3, 4] {
        assert_eq!(w.admins(i), [true, false], "node {i}");
        assert!(w.nodes[i].engine.forks_held().is_empty() && !w.nodes[i].engine.pending_on_a_fork(&w.things["t"]), "node {i}");
    }
}

// spec/commits.md §2 Basis: one is removed, and leaves not having heard it, so its leave finds nothing to take. A key made
// by who heard the leave alone still counts, for everyone.
#[test]
fn a_key_resting_on_a_leave_of_nothing_counts() {
    let mut w = World::new(4);
    w.make(&["t"]);
    w.given(&[("t", "#1", Write), ("t", "#2", Write), ("t", "#3", Read)]);
    let t = w.things["t"];
    let removal = w.made_by(0, |w| w.removes(0, "t", "#1"));
    let leave = w.made_by(1, |w| w.removes(1, "t", "#1"));
    w.hears_of(2, &leave);
    let wrote = w.made_by(2, |w| _ = w.writes(2, "t", "after").unwrap());
    let key = *w.keys_at(2, "t").first().unwrap();
    w.hears_of(2, &removal);
    for x in [&leave, &wrote] {
        w.hears_of(0, x);
    }
    for i in [0, 2] {
        assert!(w.nodes[i].engine.key_counts(&t, &key) && w.keys_at(i, "t").contains(&key), "node {i}");
    }
    w.tell();
    assert_eq!(w.reads(3, "t").as_deref(), Some("after"));
}

// §5.2 Own writes, Pending: what a node owes of a side it writes once it is on one: here the word of a witness.
#[test]
fn a_node_with_no_side_vouches_once_it_takes_one() {
    let mut w = World::new(5);
    w.make(&["t"]);
    w.given(&[("t", "#1", Admin), ("t", "#2", Write), ("t", "#3", Write), ("t", "#4", Read)]);
    let seen = w.made_by(3, |w| _ = w.writes(3, "t", "witnessed").unwrap());
    w.hears_of(2, &seen);
    let one = w.made_by(1, |w| w.removes(1, "t", "#0"));
    let zero = w.made_by(0, |w| { w.removes(0, "t", "#1"); w.removes(0, "t", "#3") });
    w.nodes[2].engine.begin_batch();
    w.hears_of(2, &one);
    w.hears_of(2, &zero);
    w.nodes[2].engine.end_batch().unwrap();
    assert!(w.made_by(2, |w| w.nodes[2].engine.passes_in_flight(&BTreeSet::new()).unwrap()).is_empty());
    let said = w.made_by(2, |w| w.sides(2, 0));
    assert!(said.iter().any(|x| CommitBlob::decode(&x.bytes).unwrap().header.aspects.iter().any(|a| a.ak.as_str() == "vouches.0")), "{said:?}");
    // dropped as invalid, it comes again once vouched for
    for x in [&zero, &seen, &said, &seen] {
        w.hears_of(4, x);
    }
    assert_eq!((w.reads(2, "t").as_deref(), w.reads(4, "t").as_deref()), (Some("witnessed"), Some("witnessed")));
}

/// Nodes 0 and 2 on one side of `t`'s fork (or of that of the actor `t` is written through), 1 and 3 on the other.
fn parted(through: Option<&'static str>) -> World {
    let mut w = World::new(4);
    let on = through.unwrap_or("t");
    match through {
        Some(m) => {
            w.make(&[m, "t"]);
            w.given(&[("t", m, Admin)]);
        }
        None => w.make(&["t"]),
    }
    w.given(&[(on, "#1", Admin), (on, "#2", Write), (on, "#3", Write)]);
    if through.is_some() {
        // by the actor alone: the one who made it is an admin of it apart
        w.removes(0, "t", "#0");
        w.tell();
    }
    w.writes(0, "t", "before").unwrap();
    w.tell();
    let one = w.made_by(1, |w| w.removes(1, on, "#0"));
    let zero = w.made_by(0, |w| w.removes(0, on, "#1"));
    for (i, all) in [(2, [&zero, &one]), (3, [&one, &zero])] {
        all.iter().for_each(|x| w.hears_of(i, x));
    }
    w.tell();
    for (i, with) in [(2, 0), (3, 1)] {
        w.sides(i, with);
    }
    w.tell();
    w
}

// spec/keys.md §10 Another side's: what is written on one side is read by that side alone, also where one of the
// other side opens it, which hands it to nobody; whoever changes sides reads it, and leaves it again; in the forked
// thing, and in one above a forked actor.
#[test]
fn a_write_under_one_sides_key_waits_on_the_other() {
    for through in [None, Some("M")] {
        let mut w = parted(through);
        w.writes(3, "t", "by three").unwrap();
        w.tell();
        let c = w.made.last().unwrap().id;
        let reads = |w: &mut World| [0, 1, 2, 3].map(|i| w.reads(i, "t"));
        let [before, three] = ["before", "by three"].map(|x| Some(x.to_string()));
        assert_eq!(reads(&mut w), [before.clone(), three.clone(), before.clone(), three.clone()], "{through:?}");
        assert!(w.hears(2, &c) && !w.hears(0, &c), "{through:?}: two opens it");
        assert!(!w.is_passed(0, "t", &c), "{through:?}: the one removed is handed it");
        w.nodes[2].restart(1).unwrap();
        assert_eq!(w.reads(2, "t"), before, "{through:?}: opened again");
        w.sides(2, 1);
        assert_eq!(w.reads(2, "t"), three, "{through:?}: that side taken");
        w.sides(2, 0);
        assert_eq!(w.reads(2, "t"), before, "{through:?}: left again");
        // the other side gives in: everyone reads what its nodes wrote
        w.sides(2, 1);
        w.sides(0, 1);
        w.tell();
        assert_eq!(reads(&mut w)[1..], [three.clone(), three.clone(), three.clone()], "{through:?}");
    }
}

// spec/keys.md §10: a writer that heard of no fork goes on under the key both sides have, and both read it; so does
// one under a key whose rotator was removed before it made it, where there is no fork.
#[test]
fn a_write_under_a_key_of_no_side_is_read_by_all() {
    let (mut w, [zero, one]) = apart();
    let more = w.made_by(2, |w| _ = w.writes(2, "t", "by two").unwrap());
    for i in [0, 1, 3] {
        w.hears_of(i, &more);
    }
    w.hears_of(3, &zero);
    w.hears_of(3, &one);
    assert_eq!([0, 1, 3].map(|i| w.reads(i, "t")), [0; 3].map(|_| Some("by two".to_string())));

    let mut w = World::new(4);
    w.make(&["t"]);
    w.given(&[("t", "#1", Admin), ("t", "#2", Write), ("t", "#3", Read)]);
    // removed, and not having heard it, node 1 removes a reader
    w.removes(0, "t", "#1");
    let its = w.made_by(1, |w| w.removes(1, "t", "#3"));
    w.hears_of(2, &its);
    let wrote = w.made_by(2, |w| _ = w.writes(2, "t", "in good faith").unwrap());
    // by hand: the ear takes a key for wrong whose rotator was removed unheard
    let ended = w.made.iter().filter(|x| CommitBlob::decode(&x.bytes).unwrap().header.author == w.node(0)).cloned().collect::<Vec<_>>();
    w.hears_of(2, &ended);
    for i in [0, 3] {
        for x in [&ended, &its, &wrote] {
            w.hears_of(i, x);
        }
    }
    assert!(w.nodes[0].engine.forks_held().is_empty(), "no fork");
    assert!(w.on(0, "t", "#3").is_some() && w.on(0, "t", "#1").is_none(), "the removal fell with its author");
    assert_eq!([0, 2, 3].map(|i| w.reads(i, "t")), [0; 3].map(|_| Some("in good faith".to_string())));
}


/// Nodes 0 to 3 lower, remove, grant, close, rotate and write on an actor `M` and on `t`, which it writes, each hearing
/// the others now and then. Node 4 keeps both in a blind store and node 5 reads both: they have heard all, 5 dropping
/// nothing. With it, how each of 0 to 3 ever stated its way to `t`.
fn crossing(seed: u64) -> (World, Vec<std::sync::Arc<osis_blob::Along>>) {
    let mut pick = osis_base::testenv::picker(seed);
    let mut w = osis_base::copying::cached("crossing", || {
        let mut w = World::new(6);
        w.make(&["M", "t"]);
        let on_m = ["#1", "#2"].map(|a| ("M", a, Admin)).into_iter().chain([("M", "#3", Write)]);
        w.given(&on_m.chain([("t", "M", Admin), ("t", "#1", Admin), ("t", "#3", Admin)]).chain(["M", "t"].into_iter().flat_map(|t| [(t, "#4", Sync), (t, "#5", Read)])).collect::<Vec<_>>());
        w
    }, World::copy);
    w.nodes[5].engine.keep_all();
    let (mut ways, t) = (Vec::new(), w.things["t"]);
    let first = ["M", "t"][pick(2)];
    for step in 0..14 {
        let (by, on) = (pick(4), if step < 2 { first } else { ["M", "t"][pick(2)] });
        // the first two cross each other
        let who = w.actor(["#0", "#1", "#2", "#3", "M"][pick(if on == "t" { 5 } else { 4 })]);
        let (by, who, does) = if step < 2 { (step, w.actor(["#1", "#0"][step]), 0) } else { (by, who, pick(9)) };
        let x = w.things[on];
        let e = &mut w.nodes[by].engine;
        // what it may not do it does not
        let _ = match does {
            0..=3 => e.lower(&x, &Lowering { actor: who, new: [None, None, Some(grant(Write))][pick(3)].clone(), retain: None }).map(drop),
            4 => e.rotate_now(&x).map(drop),
            5 => e.grant(&x, who, &grant([Read, Admin][pick(2)])).map(drop),
            6 => e.set_actor(&w.things["M"], pick(2) == 0).map(drop),
            7 => w.writes(by, on, &format!("{step}")).map(drop),
            _ => {
                let all = w.made.clone();
                all.iter().for_each(|p| drop(w.serves(by, p)));
                Ok(())
            }
        };
        w.nodes.iter().for_each(|p| p.clock.advance(1_000));
        w.note();
        for i in 0..4 {
            ways.extend(w.nodes[i].engine.signs_as(&t).map(|s| s.by).filter(|by| !ways.iter().any(|x: &std::sync::Arc<osis_blob::Along>| x.author == by.author && x.path == by.path)));
        }
    }
    let all = w.made.clone();
    for i in [4, 5] {
        for _ in 0..2 {
            all.iter().for_each(|p| drop(w.serves(i, p)));
        }
    }
    (w, ways)
}

/// `p` on every side it can come to, by what stands there.
fn every_side(p: &mut Peer) -> Vec<Peer> {
    let mut seen = BTreeSet::new();
    let mut go = vec![p.copy().unwrap()];
    let mut out = Vec::new();
    while let Some(mut x) = go.pop().filter(|_| out.len() < 8) {
        let forks = x.engine.forks_held();
        if !seen.insert(forks.iter().flatten().map(|t| (t.commit, t.actor, t.stands)).collect::<BTreeSet<_>>()) {
            continue;
        }
        for t in forks.iter().flatten().filter(|t| !t.stands) {
            let mut y = x.copy().unwrap();
            y.engine.choose(t.commit, t.actor).unwrap();
            go.push(y);
        }
        out.push(x);
    }
    out
}

// spec/validity.md §5.3, spec/sync-store.md §3, §4, spec/keys.md §9: what a store answers and keeps covers every side: each
// role and stamp of any, every key one still needs; it takes no delete by one who does not write on a side whose writer
// stamped. A reader that let the spent keys go opens on each side what one that kept them all does.
#[test]
fn what_is_owed_covers_every_side() {
    let (mut sides, mut went) = (0, 0);
    for seed in 0..osis_base::testenv::large_n(80) {
        let (mut w, ways) = crossing(seed);
        let (t, m) = (w.things["t"], w.things["M"]);
        // opened again it drops what it may
        let mut lean = w.nodes[5].copy().unwrap();
        lean.reopen_alone(3).unwrap();
        for at in every_side(&mut w.nodes[5]) {
            sides += 1;
            let store = &w.nodes[4].engine;
            for x in [m, t] {
                for (a, g) in at.engine.roster(&x) {
                    assert!(store.may_have(&x, &a, g.role), "seed {seed}: {a:?} has {:?} on a side", g.role);
                }
                let (needs, kept) = (at.engine.unspent_here(&x), w.nodes[5].engine.unspent_keys(&x));
                // (one a kept key carries is had by that)
                let lost: Vec<_> = needs.difference(&kept).filter(|k| at.engine.carriers_of(&x, k).is_disjoint(&kept)).collect();
                assert!(lost.is_empty(), "seed {seed}: {lost:?} of a side, kept {kept:?}");
            }
            for a in &ways {
                let writes = at.engine.writes_along(&t, a);
                assert!(!writes || store.stamps(&t, a), "seed {seed}: a stamp of a side");
                assert!(writes || ways.iter().all(|b| !at.engine.writes_along(&t, b) || !store.deletes(&t, a, Some(b))), "seed {seed}: it deletes what a side needs");
            }
            // the same side, by the same answers
            let mut x = lean.copy().unwrap();
            for _ in 0..4 {
                for f in at.engine.forks_held().iter().flatten().filter(|f| f.stands) {
                    let _ = x.engine.choose(f.commit, f.actor);
                }
            }
            let stand = |p: &Peer| p.engine.forks_held().into_iter().flatten().filter(|f| f.stands).map(|f| (f.commit, f.actor)).collect::<BTreeSet<_>>();
            if stand(&x) != stand(&at) {
                continue;
            }
            for y in [m, t] {
                let keys = at.engine.current_keys(&y);
                let opens = |p: &Peer| keys.iter().filter(|k| p.engine.opens(&y, k)).copied().collect::<BTreeSet<_>>();
                assert_eq!((x.engine.current_keys(&y), opens(&x)), (keys.clone(), opens(&at)), "seed {seed}: the current keys of a side");
            }
        }
        went += lean.engine.role_commits_dropped();
    }
    assert!(sides > 10 && went > 10, "{sides} sides, {went} commits whose keys went");
}

// spec/validity.md §1.3: who grants itself what it has, by that very grant, would take nothing: nothing is written.
#[test]
fn a_grant_that_changes_nothing_writes_nothing() {
    let mut w = World::new(2);
    w.make(&["M"]);
    w.mint("d", "M");
    let (d, m) = (w.things["d"], w.actor("M"));
    assert!(w.nodes[0].engine.grant(&d, m, &grant(Admin)).unwrap().commits.is_empty());
}

/// Node 0 shares `t` with 1 at write, takes it back, and shares it at admin: node 1 holds the commits of each. Node 2
/// reads it.
fn lowered_and_raised() -> (World, Vec<CommitId>) {
    let mut w = World::new(3);
    w.nodes[1].clock.advance(10_000);
    w.make(&["t"]);
    w.given(&[("t", "#2", Read), ("t", "#1", Write)]);
    let of_t = |w: &World| w.nodes[1].engine.commit_ids().into_iter().filter(|c| w.nodes[1].engine.header(c).is_some_and(|h| h.kind.is_role() && h.author == w.node(0) && h.things().contains(&w.things["t"]))).collect::<Vec<_>>();
    w.removes(0, "t", "#1");
    w.tell();
    w.grants(0, "t", "#1", Admin);
    let all = of_t(&w);
    (w, all)
}

// spec/validity.md §1.8: a list names a lowering of its writer that a later grant stands over. Left out it falls, and
// with it all that rests on it, the key the removal makes among it.
#[test]
fn a_removal_by_one_lowered_before_makes_a_key_that_counts() {
    let (mut w, _) = lowered_and_raised();
    let t = w.things["t"];
    w.removes(1, "t", "#0");
    assert_eq!(w.nodes[1].engine.keys_stand(&t), (1, 1, false, 0));
    w.tell();
    w.writes(1, "t", "two").unwrap();
    w.tell();
    assert_eq!(w.reads(2, "t").as_deref(), Some("two"));
}

// spec/keys.md §9: a removal whose list leaves that lowering out, as no writer's does, voids every key since (here one that lowers node 0 to read). The thing
// has none only until the next write, which rotates first (an actor's writer rotates unasked).
#[test]
fn a_thing_left_with_no_current_key_gets_one() {
    let (mut w, all) = lowered_and_raised();
    let (t, zero) = (w.things["t"], w.actor("#0"));
    let lowering = |w: &World, c: &CommitId| w.nodes[1].engine.header(c).unwrap().frontier.is_some();
    let list: BTreeSet<CommitId> = all.iter().filter(|c| !lowering(&w, c)).copied().collect();
    assert_eq!(list.len() + 1, all.len());
    let mut m = Mutation::new();
    m.op(t, &ct::ROLES, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(osis_schema::Codec::to_value(&zero))], op: osis_crdt::Op::Put(osis_schema::Codec::to_value(&grant(Read))) }).unwrap();
    m.frontier(osis_perm::Frontier::new(list));
    // dated before its own node heard of the lowering, which else would vouch for it
    m.dated(all.iter().map(|c| w.nodes[1].engine.header(c).unwrap().ts).max().map(|ts| osis_base::Ts::from_u64(ts.to_u64() + 1).unwrap()).unwrap());
    w.nodes[1].engine.commit_hostile(m).unwrap().unwrap();
    w.tell();
    let stand = |w: &World| w.nodes[1].engine.keys_stand(&t);
    assert_eq!(stand(&w), (0, 0, true, 0), "none counts, a rotation is due");
    w.writes(1, "t", "two").unwrap();
    assert_eq!(stand(&w), (1, 1, false, 0));
    w.tell();
    assert_eq!((w.reads(1, "t").as_deref(), w.reads(2, "t").as_deref()), (Some("two"), Some("two")));
}

// spec/validity.md §5.1: what waited while a node was closed is new to it when it opens: it takes no side from what the
// node held.
#[test]
fn what_falls_due_while_closed_takes_no_side() {
    let mut w = World::new(3);
    w.make(&["t"]);
    w.given(&[("t", "#1", Admin), ("t", "#2", Write)]);
    let zero = w.made_by(0, |w| w.removes(0, "t", "#1"));
    w.hears_of(2, &zero);
    w.nodes[1].clock.advance(3 * osis_base::format::MAX_DRIFT_MS);
    let one = w.made_by(1, |w| w.removes(1, "t", "#0"));
    w.hears_of(2, &one);
    assert!(w.nodes[2].engine.pends(&one.last().unwrap().id));
    assert_eq!(w.admins(2), [true, false]);
    w.nodes[2].clock.advance(4 * osis_base::format::MAX_DRIFT_MS);
    for closed in [false, true] {
        let mut x = w.copy();
        if closed {
            x.nodes[2].restart(1).unwrap();
        } else {
            x.nodes[2].tick().unwrap();
        }
        assert!(!x.nodes[2].engine.pends(&one.last().unwrap().id), "closed {closed}");
        assert_eq!(x.admins(2), [true, false], "closed {closed}");
        assert!(!x.nodes[2].engine.pending_on_a_fork(&x.things["t"]), "closed {closed}");
    }
}

// spec/validity.md §5.4: a node root is never pending at its node, and nothing pends through it. Two others are admins of node
// 0's node root and revoke each other there; node 0 hears of both at once and goes on with what it made.
#[test]
fn a_fork_on_the_node_root_leaves_the_node_its_things() {
    let mut w = World::new(3);
    w.make(&["t"]);
    let n = w.node(0);
    w.things.insert("N", n);
    for i in [1, 2] {
        w.nodes[i].engine.hold(osis_base::Strong(n)).unwrap();
    }
    w.given(&[("N", "#1", Admin), ("N", "#2", Admin)]);
    for (by, who) in [(1, 2), (2, 1)] {
        let actor = Actor::Thing(w.node(who));
        w.nodes[by].engine.lower(&n, &Lowering { actor, new: None, retain: None }).unwrap();
    }
    w.note();
    w.nodes[0].engine.begin_batch();
    w.sync(0);
    w.nodes[0].engine.end_batch().unwrap();
    let e = &w.nodes[0].engine;
    assert!(e.forks_held().iter().flatten().all(|t| !t.stands) && !e.forks_held().is_empty(), "it takes no side");
    assert!(!e.pending_on_a_fork(&n) && !e.pending_on_a_fork(&w.things["t"]));
    w.writes(0, "t", "one").unwrap();
}
