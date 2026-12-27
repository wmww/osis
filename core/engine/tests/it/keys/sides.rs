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
    let forks = w.nodes[2].engine.core.forks(usize::MAX, false).0;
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
        assert!(w.nodes[2].engine.core.fork_pending(&x));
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
    assert!(w.nodes[2].engine.core.fork_pending(&t), "nor once opened again");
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
    let told = w.nodes[3].engine.core.forks(usize::MAX, false).0;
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
            let f = w.nodes[i].engine.core.forks(usize::MAX, false).0;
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
    assert!(w.nodes[3].engine.core.forks(usize::MAX, false).0.is_empty());
    assert!(w.reads(3, "t").is_none() && !w.nodes[3].engine.core.fork_pending(&w.things["t"]));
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
    assert!(said.iter().any(|x| CommitBlob::decode(&x.bytes).unwrap().header.aspects.iter().any(|a| a.ak.as_str() == "addenda.0")), "{said:?}");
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
    assert!(w.nodes[0].engine.core.forks(usize::MAX, false).0.is_empty(), "no fork");
    assert!(w.on(0, "t", "#3").is_some() && w.on(0, "t", "#1").is_none(), "the removal fell with its author");
    assert_eq!([0, 2, 3].map(|i| w.reads(i, "t")), [0; 3].map(|_| Some("in good faith".to_string())));
}

