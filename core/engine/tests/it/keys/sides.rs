//! Which side of a fork a node is on (spec/validity.md §5), and what each side opens and reads (spec/keys.md §10, §14).

use super::*;
use osis_engine::Error;
use osis_engine::flows::Lowering;
use osis_engine::peer::Peer;
use osis_schema::Codec;
use std::collections::BTreeSet;

/// Admins 0 and 1 of `t`, with a write of each, revoked each other unheard; nodes 2 and 3 write it and have heard nothing of it. The
/// commits of 0, then those of 1.
fn apart() -> (World, [Vec<Package>; 2]) {
    let mut w = shared(4, &[("#1", Admin), ("#2", Write), ("#3", Write)]);
    let [mut zero, mut one] = w.crosses("t", [(0, "#1"), (1, "#0")]);
    zero.extend(w.made_by(0, |w| _ = w.writes(0, "t", "by zero").unwrap()));
    one.extend(w.made_by(1, |w| _ = w.writes(1, "t", "by one").unwrap()));
    (w, [zero, one])
}

impl World {
    /// Node `i` hears all of it in one batch.
    fn hears_at_once(&mut self, i: usize, all: &[&[Package]]) {
        self.nodes[i].engine.begin_batch();
        self.hears(i, &all.concat());
        self.nodes[i].engine.end_batch().unwrap();
    }

    /// Which of admins 0 and 1 are on `t` at node `i`.
    fn admins(&self, i: usize) -> [bool; 2] {
        ["#0", "#1"].map(|n| self.on(i, "t", n).is_some())
    }

    fn on(&self, i: usize, t: &str, who: &str) -> Option<Role> {
        self.nodes[i].engine.core.role_now(&self.who(who), &self.is(t))
    }

    fn waits(&self, i: usize, on: &str) -> bool {
        self.nodes[i].engine.pending_on_a_fork(&self.is(on))
    }
}

#[test]
fn the_side_first_heard_stands_and_one_delivery_orders_nothing() {
    let (mut w, [zero, one]) = apart();
    let mut both = w.copy();
    w.hears(2, &zero);
    w.hears(2, &one);
    w.hears(3, &one);
    w.hears(3, &zero);
    assert_eq!((w.admins(2), w.admins(3)), ([true, false], [false, true]));
    both.hears_at_once(2, &[&one, &zero]);
    let forks = both.nodes[2].engine.forks_held();
    assert!(forks.len() == 1 && forks[0].len() == 2 && forks[0].iter().all(|f| !f.stands), "{forks:?}");
    let r = both.writes(2, "t", "no side");
    assert!(matches!(r, Err(Error::Pending(_))), "it writes nothing of it until a side is taken: {r:?}");
}

// spec/validity.md §5.1: a fork that leaves a node with no side asks its user once, of each party; one its trust settles asks nothing
#[test]
fn an_open_fork_tells_of_each_party_once() {
    let (mut w, [zero, one]) = apart();
    let mut both = w.copy();
    w.hears(2, &zero);
    w.hears(2, &one);
    assert_eq!((w.nodes[2].engine.forks_held().len(), w.told_forks(2)), (1, 0), "it has a side");
    both.hears_at_once(2, &[&one, &zero]);
    let parties = both.nodes[2].engine.forks_held().concat();
    assert_eq!((parties.len(), both.told_forks(2)), (2, 2));
    let mut opened = both.copy();
    opened.nodes[2].restart(1).unwrap();
    for (mut w, told) in [(both, 2), (opened, 0)] {
        let more = w.made_by(3, |w| _ = w.writes(3, "t", "more").unwrap());
        w.hears(2, &more);
        assert_eq!(w.told_forks(2), told, "still open");
        w.nodes[2].engine.choose(parties[0].commit, parties[0].actor).unwrap();
        assert!(w.nodes[2].engine.forks_held().concat().iter().all(|t| t.stands == (t.commit == parties[0].commit)));
        assert_eq!(w.told_forks(2), told, "chosen");
    }
}

#[test]
fn a_side_chosen_stays_over_an_open_and_can_be_left_again() {
    let (mut w, [zero, one]) = apart();
    for i in [2, 3] {
        w.hears(i, &zero);
        w.hears(i, &one);
    }
    // (who made one stands by its own)
    w.hears(1, &zero);
    w.hears(0, &one);
    for (with, admins, v) in [(1, [false, true], "by one"), (0, [true, false], "by zero"), (1, [false, true], "by one")] {
        w.sides(2, with);
        // what was dropped as another side's comes again from who has it
        w.hears(2, &zero);
        w.hears(2, &one);
        for opened in [false, true] {
            if opened {
                w.nodes[2].restart(1).unwrap();
            }
            assert_eq!(w.admins(2), admins, "with {with}, opened {opened}");
            assert_eq!(w.reads(2, "t").as_deref(), Some(v), "with {with}, opened {opened}");
        }
    }
    assert_eq!((w.admins(3), w.reads(3, "t").as_deref()), ([true, false], Some("by zero")), "another's side is its own");
    for (i, mine) in [(0, [true, false]), (1, [false, true])] {
        w.nodes[i].restart(1).unwrap();
        assert_eq!(w.admins(i), mine, "who made a revoke stands by it");
    }
}

// keys.md §14: each side of a fork has its own current keys, and supersedes only its own. Neither's revoker opens what the other side
// writes, both come to rest, a write on one makes no rotation due on the other, and one who switches reads the side it came to
#[test]
fn each_side_of_a_fork_has_its_own_keys() {
    let (mut w, [zero, one]) = apart();
    w.hears(2, &zero);
    w.hears(3, &one);
    w.tell();
    [(2, 0), (3, 1)].into_iter().for_each(|(i, with)| w.sides(i, with));
    let (a, b) = (w.writes(2, "t", "by two").unwrap(), w.writes(3, "t", "by three").unwrap());
    w.tell();
    assert!(!w.opens(1, &a) && !w.opens(0, &b), "a party revoked on a side opens what it writes");
    let t = w.is("t");
    w.nodes[3].engine.rotate_now(&t).unwrap();
    w.tell();
    let before = w.rotations(2, "t");
    w.writes(2, "t", "more by two").unwrap();
    w.tell();
    assert_eq!(w.rotations(2, "t"), before, "the other side's key is nothing here");
    w.shut();
    w.sides(3, 0);
    w.tell();
    w.all_read("t", &[2, 3], "more by two");
    let c = w.writes(3, "t", "agreed").unwrap();
    w.tell();
    w.all_read("t", &[0, 2, 3], "agreed");
    assert!(!w.opens(1, &c));
}

// keys.md §10 Another side's: what is written on one side is read by that side alone, also where one of the other side opens it; whoever
// changes sides reads it, and leaves it again
#[test]
fn a_write_under_one_sides_key_waits_on_the_other() {
    let mut w = shared(4, &[("#1", Admin), ("#2", Write), ("#3", Write)]);
    w.writes(0, "t", "before").unwrap();
    w.tell();
    let [zero, one] = w.crosses("t", [(0, "#1"), (1, "#0")]);
    w.hears(2, &zero);
    w.hears(3, &one);
    w.tell();
    [(2, 0), (3, 1)].into_iter().for_each(|(i, with)| w.sides(i, with));
    let c = w.writes(3, "t", "by three").unwrap();
    w.tell();
    w.all_read("t", &[0, 2], "before");
    w.all_read("t", &[1, 3], "by three");
    assert!(w.opens(2, &c) && !w.opens(0, &c));
    w.nodes[2].restart(1).unwrap();
    w.all_read("t", &[2], "before");
    w.sides(2, 1);
    w.all_read("t", &[2], "by three");
    w.sides(2, 0);
    w.all_read("t", &[2], "before");
    // the other side gives in: everyone reads what its nodes wrote
    w.sides(2, 1);
    w.sides(0, 1);
    w.tell();
    w.all_read("t", &[1, 2, 3], "by three");
}

// The same behind an actor: those on the two sides of A's fork are, for who is outside, a fork of the keys of A's actor F, which goes by
// the first it had. Who holds the keys of both sides signs with both, so it reads those; who made one alone it reads no more. Nobody
// opens what those write who revoked it
#[test]
fn a_fork_behind_an_actor() {
    let mut w = World::new(5);
    w.make(0, "A", "#0", &[1, 2, 3]);
    [("#1", Admin), ("#2", Admin), ("#3", Admin)].into_iter().for_each(|(n, r)| w.grants(0, "A", n, r));
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(4, "t", "#4", &[0, 1, 2, 3]);
    w.grants(4, "t", "F", Write);
    w.tell();
    let [zero, one] = w.crosses("A", [(0, "#1"), (1, "#0")]);
    w.hears(2, &zero);
    w.hears(3, &one);
    w.away = [1, 3].into();
    w.sync(4);
    w.away.clear();
    w.tell();
    [(2, 0), (3, 1)].into_iter().for_each(|(i, with)| w.sides(i, with));
    // (node 4 is outside: it goes by what it had first)
    let falls = w.ear.falls[&0].clone();
    w.ear.falls.insert(4, falls);
    w.tell();
    let a = w.writes(2, "t", "by two").unwrap();
    w.tell();
    w.all_read("t", &[4], "by two");
    let b = w.writes(3, "t", "by three").unwrap();
    w.tell();
    w.all_read("t", &[4], "by three");
    let c = w.writes(1, "t", "by one").unwrap();
    w.tell();
    w.all_read("t", &[4], "by three");
    assert!(w.nodes[4].engine.header(&c).is_none());
    assert!(!w.opens(1, &a) && !w.opens(0, &b));
    assert_eq!(w.nodes[4].engine.forks_held().len(), 1);
}

// §5.4 Pending: with no side a node reads and writes nothing of the forked thing; what arrives waits, and applies once a side is
// taken; what it owes of a side, here the word of a witness, it writes then
#[test]
fn a_node_with_no_side_waits_and_vouches_once_it_takes_one() {
    let mut w = shared(5, &[("#1", Admin), ("#2", Write), ("#3", Write), ("#4", Read)]);
    let seen = w.made_by(3, |w| _ = w.writes(3, "t", "witnessed").unwrap());
    w.hears(2, &seen);
    let [mut zero, one] = w.crosses("t", [(0, "#1"), (1, "#0")]);
    zero.extend(w.made_by(0, |w| w.revokes(0, "t", "#3").unwrap()));
    w.hears_at_once(2, &[&one, &zero]);
    let new = w.made_by(0, |w| _ = w.writes(0, "t", "new").unwrap());
    let early = w.made_by(2, |w| w.hears(2, &new));
    assert!(early.is_empty() && w.waits(2, "t"));
    w.nodes[2].restart(1).unwrap();
    assert!(w.waits(2, "t"), "nor once opened again");
    w.hears(0, &one);
    let vouch = |p: &Package| osis_commit::CommitBlob::decode(&p.bytes).unwrap().header.aspects.iter().any(|a| a.ak.as_str() == "vouches.0");
    let said: Vec<Package> = w.made_by(2, |w| w.sides(2, 0)).into_iter().filter(vouch).collect();
    assert_eq!(said.len(), 1);
    w.all_read("t", &[2], "new");
    // dropped as invalid, it comes again once vouched for
    [&zero, &seen, &said, &seen].iter().for_each(|x| _ = w.hears_some(4, x));
    w.all_read("t", &[4], "witnessed");
}

/// The orders of `n` things.
fn orders(n: usize) -> Vec<Vec<usize>> {
    if n == 0 {
        return vec![vec![]];
    }
    orders(n - 1).into_iter().flat_map(|o| (0..n).map(move |at| { let mut o = o.clone(); o.insert(at, n - 1); o })).collect()
}

// §5.1, §5.2: forks over forks. Admins 0, 1 and 2, none hearing another, cross their revokes; whatever order a node hears them in,
// opened again or not, the same choice reads the same
#[test]
fn whatever_it_heard_first_one_choice_reads_alike() {
    let mut w = shared(4, &[("#1", Admin), ("#2", Admin), ("#3", Read)]);
    let made: Vec<_> = [(1, "#0"), (0, "#1"), (1, "#2"), (2, "#1")].map(|(by, who)| w.made_by(by, |w| w.revokes(by, "t", who).unwrap())).into();
    let mut one = w.copy();
    [&made[1], &made[3]].iter().for_each(|x| w.hears(1, x));
    for (i, order) in orders(made.len()).iter().enumerate() {
        let mut x = one.copy();
        x.nodes[1] = w.nodes[1].copy().unwrap();
        order.iter().for_each(|k| x.hears(3, &made[*k]));
        if i % 2 == 1 {
            x.nodes[3].restart(1).unwrap();
        }
        x.sides(3, 1);
        assert_eq!(["#0", "#1", "#2"].map(|n| x.on(3, "t", n).is_some()), [false, true, false], "{order:?}");
    }
}

// §5.2 Its own: who is revoked answers by revoking in turn, in one commit where two revoked it: at its own node the answer stands and
// asks nothing, opened again too. Who has the answer second goes on as it was
#[test]
fn a_revoke_answered_is_a_choice_at_who_answers() {
    for revokers in [&["#1"][..], &["#1", "#2"]] {
        let mut w = shared(4, &[("#1", Admin), ("#2", Admin), ("#3", Read)]);
        let t = w.is("t");
        let theirs: Vec<_> = (1..=revokers.len()).map(|by| w.made_by(by, |w| w.revokes(by, "t", "#0").unwrap())).collect();
        for i in [0, 3] {
            theirs.iter().for_each(|x| w.hears(i, x));
            assert_eq!(w.on(i, "t", "#0"), None);
        }
        let all: Vec<osis_base::ActorId> = revokers.iter().map(|a| w.who(a)).collect();
        let back = w.made_by(0, |w| drop(w.nodes[0].engine.revoke_all(&t, &all).unwrap()));
        w.tick();
        w.hears(3, &back);
        for v in ["mine", "mine again"] {
            assert_eq!((w.on(0, "t", "#0"), w.on(0, "t", "#1")), (Some(Admin), None), "{revokers:?}");
            assert!(!w.waits(0, "t") && w.writes(0, "t", v).is_ok());
            assert_eq!((w.on(3, "t", "#0"), w.on(3, "t", "#1")), (None, Some(Admin)), "{revokers:?}");
            w.nodes[0].restart(1).unwrap();
            w.nodes[3].restart(1).unwrap();
        }
    }
}

// spec/validity.md §1.8: a list names nothing that fell at its writer. So an admin of one side who revokes the other's ends the fork at
// every node, whatever side it was on
#[test]
fn a_revoke_by_a_third_ends_the_fork_everywhere() {
    let mut w = shared(5, &[("#1", Admin), ("#2", Admin), ("#3", Write), ("#4", Write)]);
    let [zero, one] = w.crosses("t", [(0, "#1"), (1, "#0")]);
    w.hears(2, &[&zero[..], &one].concat());
    w.hears(3, &[&one[..], &zero].concat());
    w.hears_at_once(4, &[&one, &zero]);
    assert_eq!((w.admins(2), w.admins(3), w.waits(4, "t")), ([true, false], [false, true], true));
    let ends = w.made_by(2, |w| w.revokes(2, "t", "#1").unwrap());
    [3, 4].into_iter().for_each(|i| w.hears(i, &ends));
    for i in [2, 3, 4] {
        assert_eq!(w.admins(i), [true, false], "node {i}");
        assert!(w.nodes[i].engine.forks_held().is_empty() && !w.waits(i, "t"), "node {i}");
    }
}

// spec/commits.md §2 Basis: one is revoked, and leaves not having heard it, so its leave finds nothing to take. A key made by who heard
// the leave alone still counts, for everyone
#[test]
fn a_key_resting_on_a_leave_of_nothing_counts() {
    let mut w = shared(4, &[("#1", Write), ("#2", Write), ("#3", Read)]);
    let t = w.is("t");
    let revoke = w.made_by(0, |w| w.revokes(0, "t", "#1").unwrap());
    let leave = w.made_by(1, |w| w.revokes(1, "t", "#1").unwrap());
    w.hears(2, &leave);
    let wrote = w.made_by(2, |w| _ = w.writes(2, "t", "after").unwrap());
    let key = *w.nodes[2].engine.current_keys(&t).first().unwrap();
    w.hears(2, &revoke);
    w.hears(0, &[&leave[..], &wrote].concat());
    for i in [0, 2] {
        assert!(w.nodes[i].engine.current_keys(&t).contains(&key), "node {i}");
    }
    w.tell();
    w.all_read("t", &[3], "after");
    w.shut();
}

// keys.md §10: a writer that heard of no fork goes on under the key both sides have, and both read it
#[test]
fn a_write_under_a_key_of_no_side_is_read_by_all() {
    let (mut w, [zero, one]) = apart();
    let more = w.made_by(2, |w| _ = w.writes(2, "t", "by two").unwrap());
    [0, 1, 3].into_iter().for_each(|i| w.hears(i, &more));
    w.hears(3, &zero);
    w.hears(3, &one);
    w.all_read("t", &[0, 1, 3], "by two");
}

/// Node 0 shares `t` with 1 at write, takes it back, and shares it at admin, by a clock behind that one's. Node 2 reads it.
fn lowered_and_raised() -> World {
    let mut w = World::new(3);
    w.nodes[1].clock.advance(10_000);
    w.make(0, "t", "#0", &[1, 2]);
    w.given(&[("t", "#2", Read), ("t", "#1", Write)]);
    w.revokes(0, "t", "#1").unwrap();
    w.tell();
    let t = w.is("t");
    w.nodes[1].engine.hold(Strong(t)).unwrap();
    w.given(&[("t", "#1", Admin)]);
    w
}

// spec/validity.md §1.8: a list names a lowering of its writer that a later grant stands over. Left out it falls, and with it all that
// rests on it, the key the revoke makes among it
#[test]
fn a_revoke_by_one_lowered_before_makes_a_key_that_counts() {
    let mut w = lowered_and_raised();
    let t = w.is("t");
    w.revokes(1, "t", "#0").unwrap();
    assert_eq!(w.nodes[1].engine.keys_stand(&t), (1, 1, false, 0));
    w.tell();
    w.writes(1, "t", "two").unwrap();
    w.tell();
    w.all_read("t", &[2], "two");
}

// keys.md §4 Due: a revoke whose list leaves that lowering out, as no writer's does, voids every key since (here one that lowers node 0
// to read). The thing has none only until the next write, which rotates first
#[test]
fn a_thing_left_with_no_current_key_gets_one() {
    let mut w = lowered_and_raised();
    let (t, zero) = (w.is("t"), w.who("#0"));
    let of_t: Vec<_> = on(&mut w.nodes[1], &t).iter().map(|p| p.id).collect();
    let head = |w: &World, c: &CommitId| w.nodes[1].engine.header(c).unwrap();
    let list: BTreeSet<CommitId> = of_t.iter().filter(|c| head(&w, c).list.is_none()).copied().collect();
    assert_eq!(list.len() + 1, of_t.len());
    let mut m = Mutation::new();
    m.op(t, &ct::ROLES, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(osis_base::Value::bytes(zero.as_bytes()))], op: osis_crdt::Op::Put(grant(Read).to_value()) }).unwrap();
    m.list(osis_perm::CommitList::new(list));
    // dated before its own node heard of the lowering, which else would vouch for it
    m.dated(of_t.iter().map(|c| head(&w, c).ts).max().map(|ts| osis_base::Ts::from_u64(ts.to_u64() + 1).unwrap()).unwrap());
    w.nodes[1].engine.commit_hostile(m).unwrap().unwrap();
    w.tell();
    let stand = |w: &World| w.nodes[1].engine.keys_stand(&t);
    assert_eq!(stand(&w), (0, 0, true, 0), "none counts, a rotation is due");
    w.writes(1, "t", "two").unwrap();
    assert_eq!(stand(&w), (1, 1, false, 0));
    w.tell();
    w.all_read("t", &[1, 2], "two");
}

// spec/validity.md §5.1: what waited while a node was closed is new to it when it opens: it takes no side from what the node held
#[test]
fn what_falls_due_while_closed_takes_no_side() {
    let mut w = shared(3, &[("#1", Admin), ("#2", Write)]);
    let zero = w.made_by(0, |w| w.revokes(0, "t", "#1").unwrap());
    w.hears(2, &zero);
    w.nodes[1].clock.advance(3 * osis_base::format::MAX_DRIFT_MS);
    let one = w.made_by(1, |w| w.revokes(1, "t", "#0").unwrap());
    w.hears(2, &one);
    assert!(w.nodes[2].engine.pends(&one.last().unwrap().id));
    w.nodes[2].clock.advance(4 * osis_base::format::MAX_DRIFT_MS);
    for closed in [false, true] {
        let mut x = w.copy();
        if closed { x.nodes[2].restart(1).unwrap() } else { x.nodes[2].tick().unwrap() }
        assert!(!x.nodes[2].engine.pends(&one.last().unwrap().id), "closed {closed}");
        assert_eq!((x.admins(2), x.waits(2, "t")), ([true, false], false), "closed {closed}");
    }
}

// spec/validity.md §1.3: who grants itself what it has, by that very grant, would take nothing: nothing is written
#[test]
fn a_grant_that_changes_nothing_writes_nothing() {
    let mut w = shared(1, &[]);
    let (t, me) = (w.is("t"), w.who("#0"));
    assert!(w.nodes[0].engine.grant(&t, me, &grant(Admin)).unwrap().commits.is_empty());
}

// spec/validity.md §5.3: 0 and 1 revoke each other, then 0 lets 3 in and revokes it again. No side has 3, and a blind store, 2, serves it. By all
// that was ever made it opens nothing written since, on either side
#[test]
fn whom_a_store_serves_though_on_no_side_opens_nothing_new() {
    let mut w = shared(4, &[("#1", Admin), ("#2", Sync)]);
    let (t, dave) = (w.is("t"), w.who("#3"));
    w.crosses("t", [(0, "#1"), (1, "#0")]);
    w.away = [1].into();
    w.tell();
    w.given(&[("t", "#3", Write)]);
    let before = w.writes(0, "t", "while it is in").unwrap();
    w.tell();
    w.revokes(0, "t", "#3").unwrap();
    w.away.clear();
    w.tell();
    let new = [(0, "by zero"), (1, "by one")].map(|(i, v)| w.writes(i, "t", v).unwrap());
    w.tell();
    assert!([0, 1].iter().all(|i| w.nodes[*i].engine.core.role_now(&dave, &t).is_none()));
    assert!(w.nodes[2].engine.may_have(&t, &dave, Write) && w.opens(3, &before));
    for (i, c) in new.iter().enumerate() {
        assert!(w.opens(i, c) && !w.opens(3, c), "what {i} wrote");
    }
}

/// Admins 0 and 1 of A, whose actor is F, revoke each other where `fork`, and 1 revokes 2 too where `by` is 2. Node 0 lets 3 in. 3 revokes 5,
/// and so replaces F's keys, which node 4, outside, hears first; `by`, on the side of 0, revokes 3, not having heard that. All but 3 then hear
/// all. Whether 3 opens what 4 writes after.
fn an_end_by_one_out(fork: bool, by: usize) -> bool {
    let mut w = World::new(6);
    w.make(0, "A", "#0", &[1, 2, 3, 5]);
    ["#1", "#2", "#5"].into_iter().for_each(|n| w.grants(0, "A", n, Admin));
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(4, "t", "#4", &[0, 1, 2, 3, 5]);
    w.grants(4, "t", "F", Write);
    w.tell();
    if fork {
        w.crosses("A", [(0, "#1"), (1, "#0")]);
        if by == 2 {
            w.revokes(1, "A", "#2").unwrap();
        }
    }
    w.away = [1].into();
    w.tell();
    w.given(&[("A", "#3", Admin)]);
    w.away = [0, 1, 2, 5].into();
    w.revokes(3, "A", "#5").unwrap();
    w.tell();
    w.away = [1, 3, 4, 5].into();
    w.revokes(by, "A", "#3").unwrap();
    w.tell();
    w.away = [3, 4, 5].into();
    w.tell();
    w.away = [3].into();
    w.tell();
    w.tell();
    let c = w.writes(4, "t", "new").unwrap();
    w.tell();
    w.opens(3, &c)
}

// spec/actors.md §8 Tended: an end made by one who is out on every side is replaced, a fork beside it or none
#[test]
#[ignore = "issues/simplify-successions.md"]
fn an_end_by_one_out_on_every_side_is_replaced() {
    assert_eq!([false, true].map(|fork| an_end_by_one_out(fork, 0)), [false, false], "3 opens new text: no fork; a fork");
}

// The same where one whom the other side revoked revokes it
#[test]
#[ignore = "issues/simplify-successions.md"]
fn an_end_by_one_out_by_a_third_is_replaced() {
    assert_eq!([false, true].map(|fork| an_end_by_one_out(fork, 2)), [false, false], "3 opens new text: no fork; a fork");
}

/// 1, an admin, revokes 4, which makes a new key, and 2 writes under that. 0 revokes 1, not having heard, and hears all but 1 after. Then, where
/// `shows`, 1 shows a revoke of 0 it had kept to itself. What 0 and 2 read.
fn text_by_a_key_of_one_revoked(shows: bool) -> [Option<String>; 2] {
    let mut w = shared(5, &[("#1", Admin), ("#2", Write), ("#4", Write)]);
    w.away = [0, 3, 4].into();
    w.revokes(1, "t", "#4").unwrap();
    w.tell();
    w.writes(2, "t", "by two").unwrap();
    let (t, zero) = (w.is("t"), w.who("#0"));
    let kept = w.copy().made_by(1, |w| _ = w.nodes[1].engine.lower(&t, &Lowering { actor: zero, new: None, retain: None }).unwrap());
    w.revokes(0, "t", "#1").unwrap();
    w.away = [1].into();
    w.tell();
    w.all_read("t", &[0, 2], "by two");
    if shows {
        [0, 2].into_iter().for_each(|i| _ = w.hears_some(i, &kept));
    }
    w.tell();
    assert_eq!(!w.nodes[0].engine.forks_held().is_empty(), shows);
    [w.reads(0, "t"), w.reads(2, "t")]
}

// spec/validity.md Properties, A revoked party gains nothing: where its revoke stands, a fork it makes up takes no text from anybody
#[test]
#[ignore = "issues/a-made-up-fork-hides-text.md"]
fn a_made_up_fork_hides_no_text() {
    let had = Some("by two".to_string());
    assert_eq!([false, true].map(text_by_a_key_of_one_revoked), [[had.clone(), had.clone()], [had.clone(), had]], "nodes 0 and 2: no fork; a fork");
}

/// Nodes 0 to 3 lower, revoke, grant, rotate and write on `t`, each hearing the others now and then. Node 4 keeps it in a blind store and
/// node 5 reads it: they have heard all, 5 dropping nothing.
fn crossing(seed: u64) -> World {
    let mut pick = osis_base::testenv::picker(seed);
    let mut w = osis_base::copying::cached("crossing", || shared(6, &[("#1", Admin), ("#2", Admin), ("#3", Admin), ("#4", Sync), ("#5", Read)]), World::copy);
    w.nodes[5].engine.keep_all();
    let (t, mut made) = (w.is("t"), Vec::new());
    for step in 0..14 {
        // the first two cross each other
        let (by, who, does) = if step < 2 { (step, 1 - step, 0) } else { (pick(4), pick(4), pick(8)) };
        let actor = w.nodes[who].engine.node_actor();
        let heard: Vec<Package> = made.clone();
        // what it may not do it does not
        let new = w.made_by(by, |w| {
            let e = &mut w.nodes[by].engine;
            match does {
                0..=3 => _ = e.lower(&t, &Lowering { actor, new: [None, None, Some(grant(Write))][pick(3)].clone(), retain: None }),
                4 => _ = e.rotate_now(&t),
                5 => _ = e.grant(&t, actor, &grant([Read, Admin][pick(2)])),
                6 => _ = w.writes(by, "t", &format!("{step}")),
                _ => heard.iter().for_each(|p| _ = w.nodes[by].receive(p)),
            }
        });
        made.extend(new);
        w.tick();
    }
    for i in [4, 5] {
        (0..2).for_each(|_| made.iter().for_each(|p| _ = w.nodes[i].receive(p)));
    }
    w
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

// spec/validity.md §5.3, keys.md §9 For every side: what a store keeps covers every side: each role of any, every key one still needs. A
// reader that let the spent keys go opens on each side what one that kept them all does
#[test]
#[ignore = "property"]
fn what_is_kept_covers_every_side_plain() {
    let (mut sides, mut went) = (0, 0);
    for seed in 0..osis_base::testenv::large_n(80) {
        let mut w = crossing(seed);
        let t = w.is("t");
        // opened again it drops what it may
        let mut lean = w.nodes[5].copy().unwrap();
        lean.reopen_alone(3).unwrap();
        for at in every_side(&mut w.nodes[5]) {
            sides += 1;
            // (one still pending on a fork is on no side)
            for (a, g) in at.engine.grants(&t).into_iter().filter(|_| !at.engine.pending_on_a_fork(&t)) {
                assert!(w.nodes[4].engine.may_have(&t, &a, g.role), "seed {seed}: {a:?} has {:?} on a side", g.role);
            }
            let (needs, kept) = (at.engine.unspent_here(&t), w.nodes[5].engine.unspent_keys(&t));
            // (one a kept key carries is had by that)
            let lost: Vec<_> = needs.difference(&kept).filter(|k| at.engine.carriers_of(&t, k).is_disjoint(&kept)).collect();
            assert!(lost.is_empty(), "seed {seed}: {lost:?} of a side, kept {kept:?}");
            // the same side, by the same answers
            let mut x = lean.copy().unwrap();
            for _ in 0..4 {
                at.engine.forks_held().iter().flatten().filter(|f| f.stands).for_each(|f| _ = x.engine.choose(f.commit, f.actor));
            }
            let stand = |p: &Peer| p.engine.forks_held().into_iter().flatten().filter(|f| f.stands).map(|f| (f.commit, f.actor)).collect::<BTreeSet<_>>();
            if stand(&x) == stand(&at) {
                let keys = at.engine.current_keys(&t);
                let opens = |p: &Peer| keys.iter().filter(|k| p.engine.opens(&t, k)).copied().collect::<BTreeSet<_>>();
                assert_eq!((x.engine.current_keys(&t), opens(&x)), (keys.clone(), opens(&at)), "seed {seed}: the current keys of a side");
            }
        }
        went += lean.engine.role_commits_dropped();
    }
    assert!(sides > 10 && went > 10, "{sides} sides, {went} commits whose keys went");
}
