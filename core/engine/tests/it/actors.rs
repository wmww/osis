//! Actors with a thing behind them (spec/actors.md): what those outside see of one, and what those behind it may do and keep as its
//! keys are replaced. Nodes 0 and 1 are behind the account A, whose actor is F; node 2 is outside and shares T with F.

use crate::common::world::World;
use crate::common::*;
use osis_base::{Classified as _, Role, Strong, Tid, Value};
use osis_crdt::{Op, PathOp, PathSeg};
use osis_engine::Mutation;
use osis_engine::sync::Unit;
use std::collections::BTreeSet;

use Role::*;

/// A with nodes 0 and 1 as admins and actor F, and T, minted by node 2, which F writes.
fn account() -> World {
    account_of(3, Write)
}

/// The same among `n` nodes, F having `role` on T.
fn account_of(n: usize, role: Role) -> World {
    let mut w = World::new(n);
    w.make(0, "A", "#0", &[1]);
    w.grants(0, "A", "#1", Admin);
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(2, "T", "#2", &[0, 1]);
    w.grants(2, "T", "F", role);
    w.tell();
    w
}

/// What an outsider must not find: those behind F, by tid and by key.
fn behind(w: &World) -> Vec<(&'static str, Vec<u8>)> {
    let tid = |t: Tid| t.as_bytes().to_vec();
    let key = |i: usize| w.nodes[i].engine.identity().key().id().0.to_vec();
    vec![("A", tid(w.is("A"))), ("#0", tid(w.is("#0"))), ("#1", tid(w.is("#1"))), ("key of #0", key(0)), ("key of #1", key(1))]
}

// the ear's control: a node revoked opens what was written before, and nothing after. Given the seeds of the new keys, it is told of
#[test]
fn the_ear_hears() {
    let mut w = account();
    let before = w.writes(0, "T", "before").unwrap();
    w.tell();
    w.revokes(0, "A", "#1").unwrap();
    w.away = [1].into();
    w.tell();
    let after = w.writes(0, "T", "after").unwrap();
    w.tell();
    for (i, opens) in [(0, [true, true]), (1, [true, false]), (2, [true, true])] {
        assert_eq!([&before, &after].map(|c| w.opens(i, c)), opens, "node {i}");
    }
    w.shut();
    // what node 0 opens by its key is none of node 1's to open
    assert!(!w.ear.wrong(&[w.is("#1")].into(), &[w.nodes[0].engine.identity().key().clone()]).is_empty());
}

#[test]
fn both_behind_an_actor_write_as_it() {
    let mut w = account();
    for i in [0, 1] {
        assert_eq!(w.role(i, "T"), Some(Write), "node {i}");
        let c = w.writes(i, "T", &format!("by {i}")).unwrap();
        assert_eq!(w.nodes[i].engine.header(&c).unwrap().author(), w.is("F"));
        w.tell();
        for j in 0..3 {
            assert_eq!(w.reads(j, "T"), Some(format!("by {i}")), "node {j}");
        }
    }
}

#[test]
fn an_outsider_sees_an_actor_and_nobody_behind_it() {
    let mut w = account();
    w.writes(0, "T", "one").unwrap();
    w.writes(1, "T", "two").unwrap();
    w.tell();
    w.revokes(0, "A", "#1").unwrap();
    w.tell();
    w.writes(0, "T", "three").unwrap();
    w.tell();
    assert_eq!(w.reads(2, "T"), Some("three".into()));
    let names = behind(&w);
    assert!(w.found(2, &names).is_empty(), "{:?}", w.found(2, &names));
    // it reads what the node holds: the actor it does see, and one that leaks
    let seen = [("F", w.is("F").as_bytes().to_vec()), ("text", b"three".to_vec())];
    assert_eq!(w.found(2, &seen).len(), 2);
    let leak = Value::Weak(w.is("#0"));
    let mut m = Mutation::new();
    m.op(w.is("T"), &ak("x:leak.0"), osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Set(leak) }).unwrap();
    w.nodes[0].engine.commit(m).unwrap();
    w.tell();
    assert_eq!(w.found(2, &names).into_iter().collect::<Vec<_>>(), ["#0"]);
    w.shut();
}

#[test]
fn a_node_revoked_from_an_account_acts_as_it_no_more() {
    let mut w = account();
    w.writes(1, "T", "in time").unwrap();
    w.tell();
    w.away.insert(1);
    w.revokes(0, "A", "#1").unwrap();
    w.tell();
    w.writes(0, "T", "after").unwrap();
    w.tell();
    // what it had made before stays, what it makes after counts for nobody
    let late = w.writes(1, "T", "too late").unwrap();
    w.away.clear();
    w.tell();
    for i in [0, 2] {
        assert_eq!(w.reads(i, "T"), Some("after".into()), "node {i}");
        assert!(w.nodes[i].engine.header(&late).is_none(), "node {i} takes no commit by a replaced key");
    }
    assert_eq!(w.role(1, "T"), None);
    assert_ne!(w.reads(1, "T"), Some("after".into()), "it opens nothing written after");
    assert!(w.writes(1, "T", "again").is_err());
    w.shut();
}

// promise: had-in-time
#[test]
fn what_was_had_in_time_stays() {
    let mut w = account();
    w.writes(1, "T", "in time").unwrap();
    w.tell();
    w.revokes(0, "A", "#1").unwrap();
    w.tell();
    for i in [0, 2] {
        assert_eq!(w.reads(i, "T"), Some("in time".into()), "node {i}");
    }
}

// promise: successions-settle
#[test]
fn two_revokes_made_apart_settle() {
    let mut w = World::new(5);
    w.make(0, "A", "#0", &[1, 3, 4]);
    for n in ["#1", "#3", "#4"] {
        w.grants(0, "A", n, Admin);
    }
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(2, "T", "#2", &[0, 1, 3, 4]);
    w.grants(2, "T", "F", Write);
    w.tell();
    w.revokes(0, "A", "#3").unwrap();
    w.revokes(1, "A", "#4").unwrap();
    w.away = [3, 4].into();
    w.tell();
    for (i, v) in [(0, "by 0"), (1, "by 1")] {
        w.writes(i, "T", v).unwrap();
        w.tell();
        assert_eq!((w.reads(0, "T"), w.reads(1, "T"), w.reads(2, "T")), (Some(v.into()), Some(v.into()), Some(v.into())));
    }
    assert!(w.nodes.iter().take(3).all(|p| p.engine.forks_held().is_empty()));
    w.shut();
}

// §7: what each succession tells opens the next: who is behind F and was away gets the new keys from an outsider alone, though the
// revokes that made them due pend for want of those before them
#[test]
fn a_node_back_after_several_successions_keeps_its_writes() {
    for outsider_alone in [false, true] {
        back_after_several(outsider_alone);
    }
}

fn back_after_several(outsider_alone: bool) {
    let mut w = World::new(5);
    w.make(0, "A", "#0", &[1, 3, 4]);
    for n in ["#1", "#3", "#4"] {
        w.grants(0, "A", n, Admin);
    }
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(2, "T", "#2", &[0, 1]);
    w.grants(2, "T", "F", Write);
    w.tell();
    w.away = [1].into();
    let c = w.writes(1, "T", "made away").unwrap();
    for n in ["#3", "#4"] {
        w.revokes(0, "A", n).unwrap();
        w.tell();
    }
    if outsider_alone {
        w.away = [0, 3, 4].into();
        w.tell();
        assert_eq!(w.reads(2, "T"), Some("made away".into()));
    }
    w.away = [3, 4].into();
    w.tell();
    for i in 0..3 {
        assert_eq!(w.reads(i, "T"), Some("made away".into()), "node {i}");
        assert!(w.nodes[i].engine.header(&c).is_some(), "node {i}");
    }
    w.writes(1, "T", "and on").unwrap();
    w.tell();
    assert_eq!(w.reads(2, "T"), Some("and on".into()));
    w.shut();
}

// spec/actors.md §4.3: what pends for a word is taken as the word comes, though nothing else does
#[test]
fn a_word_brings_in_what_waits_for_it() {
    let mut w = account();
    w.away = [2].into();
    let c = w.writes(1, "T", "in time").unwrap();
    w.tell();
    w.away = [1, 2].into();
    w.revokes(0, "A", "#1").unwrap();
    w.tell();
    let (t, f) = (w.is("T"), w.is("F"));
    let [a, _, o] = &mut w.nodes[..] else { unreachable!() };
    let on = |p: &osis_engine::peer::Peer, c: &osis_base::CommitId, t: Tid, ak: &str| p.engine.header(c).unwrap().aspects.iter().any(|a| a.tid == t && a.ak.as_str() == ak);
    let ids = a.engine.commit_ids();
    let one = |t, ak| ids.iter().copied().find(|c| on(a, c, t, ak)).unwrap();
    let [gone, word] = [one(f, "succession.0"), one(t, "vouches.0")];
    let pass = o.engine.open_pass();
    for (x, waits) in [(gone, true), (c, true), (word, false)] {
        let pk = a.engine.package(&x).unwrap().unwrap();
        o.receive(&pk).unwrap();
        assert_eq!(o.engine.header(&c).is_none(), waits);
    }
    o.engine.close_pass(pass).unwrap();
    assert_eq!(w.reads(2, "T"), Some("in time".into()));
}

// what a revoked node made as F in time stays, compacted text and the grants it gave as well, and whoever comes later has them too
#[test]
fn what_a_revoked_node_compacted_and_granted_stays() {
    let mut w = account_of(5, Admin);
    let t = w.is("T");
    for i in 0..60 {
        let mut m = Mutation::new();
        m.op(t, &BIG, PathOp { path: vec![PathSeg::Key(s(&format!("k{i:03}")))], op: Op::Set(s("a value")) }).unwrap();
        w.nodes[1].engine.commit(m).unwrap();
        w.tick();
    }
    assert!(!w.nodes[1].engine.compactions().unwrap().is_empty());
    crate::covered::drop_all_covered(&mut w.nodes[1].engine).unwrap();
    w.grants(1, "T", "#3", Write);
    w.nodes[3].engine.hold(Strong(t)).unwrap();
    w.tell();
    w.away = [4].into();
    w.revokes(0, "A", "#1").unwrap();
    w.tell();
    w.away = [1].into();
    w.grants(2, "T", "#4", Read);
    w.nodes[4].engine.hold(Strong(t)).unwrap();
    w.tell();
    let all = w.nodes[2].engine.get(&t, &BIG.name()).unwrap();
    assert!(matches!(&all, Some(Value::Map(m)) if m.len() == 60));
    for i in [0, 3, 4] {
        assert_eq!(w.nodes[i].engine.get(&t, &BIG.name()).unwrap(), all, "node {i}");
        assert_eq!(w.nodes[i].engine.core.role_now(&w.is("#3"), &t), Some(Write), "node {i}");
    }
    w.shut();
}

// spec/actors.md §7: an entry of `actor.0` names an actor only where the actor's record is minted for that thing. Node 1, once an
// admin of A, knows what F's record commits to; naming F on a thing of its own that node 2 reads makes nobody act as F by it
#[test]
fn a_thing_that_names_anothers_actor_has_none() {
    let mut w = account();
    w.revokes(0, "A", "#1").unwrap();
    w.tell();
    let f = w.is("F");
    w.make(1, "X", "#1", &[2]);
    w.grants(1, "X", "#2", Admin);
    let (a, x) = (w.is("A"), w.is("X"));
    w.nodes[1].engine.claim_actor(&a, &x, f).unwrap();
    w.tell();
    assert_eq!(w.role(2, "X"), Some(Admin));

    for i in [1, 2] {
        let e = &w.nodes[i].engine;
        assert!(e.claims(&x).contains(&f), "node {i} read the entry");
        assert!(e.actors_of(&x).is_empty() && !e.names().iter().any(|(a, _)| *a == f), "node {i}");
    }
    assert_eq!(w.role(1, "T"), None);
    w.revokes(2, "X", "#1").unwrap();
    w.tell();
    w.writes(0, "T", "undisturbed").unwrap();
    w.tell();
    assert_eq!(w.reads(2, "T"), Some("undisturbed".into()));
}

/// Nodes 0 and 1, behind F with nodes 3 and 4, each revoke one of these without the other, and node 2 hears of both
/// successions, node 0's first.
fn forked() -> World {
    let mut w = World::new(5);
    w.make(0, "A", "#0", &[1, 3, 4]);
    for n in ["#1", "#3", "#4"] {
        w.grants(0, "A", n, Admin);
    }
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(2, "T", "#2", &[0, 1, 3, 4]);
    w.grants(2, "T", "F", Write);
    w.tell();
    w.revokes(0, "A", "#3").unwrap();
    w.revokes(1, "A", "#4").unwrap();
    // (told to no one else: whoever holds both keys and hears of both joins them)
    for other in [1, 0] {
        w.away = [other, 3, 4].into();
        w.sync(2);
    }
    w
}

// §3.4: two successions of the same keys are a fork at who is outside, who goes by the first it had until its user chooses
#[test]
fn rival_successions_are_a_fork_reported_and_chosen() {
    let mut w = forked();
    let f = w.is("F");
    let rivals = |w: &World| w.nodes[2].engine.forks_held().into_iter().find(|x| x.iter().all(|t| t.thing == f)).unwrap_or_default();
    let fork = rivals(&w);
    assert_eq!(fork.len(), 2);
    assert_eq!(fork.iter().filter(|t| t.stands).count(), 1);
    // it takes what the line it goes by writes, and no other
    w.away = [1, 3, 4].into();
    w.writes(0, "T", "by 0").unwrap();
    w.sync(2);
    assert_eq!(w.reads(2, "T"), Some("by 0".into()));
    w.away = [0, 3, 4].into();
    let c = w.writes(1, "T", "by 1").unwrap();
    w.sync(2);
    assert_eq!(w.reads(2, "T"), Some("by 0".into()));
    assert!(w.nodes[2].engine.header(&c).is_none());
    let other = rivals(&w).into_iter().find(|t| !t.stands).unwrap();
    w.nodes[2].engine.choose(other.commit, None).unwrap();
    assert!(rivals(&w).iter().all(|t| t.stands == (t.commit == other.commit)));
    w.sync(2);
    assert_eq!(w.reads(2, "T"), Some("by 1".into()));
}

// §3.4, §8: the next succession by who holds both rivals' keys joins them everywhere, with no user
#[test]
fn the_next_succession_joins_rivals() {
    let mut w = forked();
    w.away = [3, 4].into();
    w.tell();
    for i in [0, 1, 2] {
        assert!(w.nodes[i].engine.forks_held().is_empty(), "node {i}");
    }
    for i in [0, 1] {
        w.writes(i, "T", &format!("by {i}")).unwrap();
        w.tell();
        assert_eq!(w.reads(2, "T"), Some(format!("by {i}")));
    }
}

// §9: a closed actor writes nothing more, for anybody; what it wrote stays
#[test]
fn a_closed_actor_writes_no_more() {
    let mut w = account();
    w.writes(1, "T", "before").unwrap();
    w.tell();
    let f = w.is("F");
    w.nodes[0].engine.close_actor(&f).unwrap();
    w.tick();
    w.tell();
    for i in [0, 1] {
        assert!(w.writes(i, "T", "after").is_err(), "node {i}");
    }
    for i in 0..3 {
        assert_eq!(w.reads(i, "T"), Some("before".into()), "node {i}");
    }
    assert!(!w.nodes[2].engine.grantable(&f));
    assert!(w.nodes.iter().all(|p| p.engine.forks_held().is_empty()));
}

// §8 When: one that hears of a revoke on A alone replaces nothing before a complete pass, as the revoker's succession is on its way: else
// there would be two of the same keys
#[test]
fn another_replaces_keys_only_after_a_pass() {
    let mut w = World::new(4);
    w.make(0, "A", "#0", &[1, 3]);
    ["#1", "#3"].into_iter().for_each(|n| w.grants(0, "A", n, Admin));
    w.actor(0, "F", "A");
    w.make(2, "T", "#2", &[0, 1, 3]);
    w.tell();
    w.grants(2, "T", "F", Write);
    w.tell();
    let (a, made) = (w.is("A"), w.made_by(0, |w| w.revokes(0, "A", "#3").unwrap()));
    let revoke: Vec<_> = made.into_iter().filter(|p| w.nodes[0].engine.header(&p.id).unwrap().list.is_some() && w.nodes[0].engine.header(&p.id).unwrap().things().contains(&a)).collect();
    assert_eq!(revoke.len(), 1);
    w.hears(1, &revoke);
    assert_eq!((successions(&w, 0, "F"), successions(&w, 1, "F")), (1, 0));
    w.away.insert(3);
    w.tell();
    assert_eq!([0, 1, 2].map(|i| successions(&w, i, "F")), [1; 3]);
    // the revoker gone before it told of it: then it is for who is left
    let mut w = w.copy();
    w.away.insert(0);
    w.writes(1, "T", "on").unwrap();
    w.tell();
    w.all_read("T", &[1, 2], "on");
}

// §7: a succession carries what made it due. Node 1 takes one from an outsider while its cause, the revoke of node 3, still waits for a
// commit it names: node 1 adds no seal of the new keys for node 3, whom it still reads as an admin of A
#[test]
fn nobody_seals_to_who_a_cause_not_held_yet_took_out() {
    let mut w = World::new(5);
    w.make(0, "A", "#0", &[1, 3, 4]);
    ["#1", "#3"].into_iter().for_each(|n| w.grants(0, "A", n, Admin));
    w.actor(0, "F", "A");
    w.make(2, "T", "#2", &[0, 1, 3]);
    w.tell();
    w.grants(2, "T", "F", Write);
    w.tell();
    let (a, f) = (w.is("A"), w.is("F"));
    w.grants(0, "A", "#4", Read);
    let revoke = w.made_by(0, |w| w.revokes(0, "A", "#3").unwrap()).into_iter().find(|p| w.nodes[0].engine.header(&p.id).unwrap().things().contains(&a)).unwrap().id;
    let s: Vec<_> = on(&mut w.nodes[0], &f).into_iter().filter(|p| w.nodes[0].engine.header(&p.id).unwrap().aspects[0].ak.as_str() == "succession.0").collect();
    assert_eq!(s.len(), 1);
    let pass = w.nodes[1].engine.open_pass();
    let said = w.made_by(1, |w| w.hears(1, &s));
    let e = &w.nodes[1].engine;
    assert!(e.behind_kept().contains(&format!("({:?}, Part", s[0].id)), "it opened what the succession tells");
    assert!(!e.holds_commit(&revoke), "its cause waits");
    assert_eq!(w.nodes[1].engine.core.role_now(&w.is("#3"), &a), Some(Admin));
    assert!(said.iter().all(|p| s.iter().any(|x| x.id == p.id)), "node 1 wrote {} commits", said.len() - 1);
    w.nodes[1].engine.close_pass(pass).unwrap();
    w.away.insert(3);
    w.tell();
    let c = w.writes(1, "T", "after").unwrap();
    w.tell();
    assert!(!w.opens(3, &c));
    w.shut();
}

// spec/validity.md §1.9: a role commit by a key that its author's unit does not show yet is refused, and named among what could be taken
// once the succession that gives the key comes: whoever asks peers for commits asks for it again
#[test]
fn what_was_refused_for_its_authors_keys_is_wanted_again() {
    let mut w = account_of(4, Admin);
    w.away = [1, 2].into();
    w.revokes(0, "A", "#1").unwrap();
    let f = w.is("F");
    let s: Vec<_> = on(&mut w.nodes[0], &f).into_iter().filter(|p| w.nodes[0].engine.header(&p.id).unwrap().aspects[0].ak.as_str() == "succession.0").collect();
    let grants = w.made_by(0, |w| w.grants(0, "T", "#3", Read));
    let p = &mut w.nodes[2];
    let mut feed = p.engine.could_feed();
    assert!(matches!(p.engine.ingest(&grants.last().unwrap().bytes, Vec::new()).unwrap(), osis_engine::Ingested::Refused(_, l) if l.contains(&(f, f))));
    p.receive(&s[0]).unwrap();
    assert!(feed.added().contains(&(f, f)));
}

// §8 When: whoever lowers on A replaces at once the keys of the levels that takes, though nobody is up to hear and no pass has ended:
// node 1, an admin of A lowered to write, grants as F no more, and writes on
#[test]
fn a_lowering_behind_an_actor_replaces_its_keys_at_once() {
    let mut w = account_of(4, Admin);
    w.away.insert(1);
    // (what came last came by no pass)
    let more = w.made_by(1, |w| w.grants(1, "A", "#3", Read));
    w.hears(0, &more);
    w.lowers(0, "A", "#1", Write).unwrap();
    assert_eq!(successions(&w, 0, "F"), 1);
    w.tell();
    let late = w.made_by(1, |w| w.grants(1, "T", "#3", Admin));
    w.away.clear();
    [0, 2].into_iter().for_each(|i| _ = w.hears_some(i, &late));
    w.tell();
    for i in [0, 2] {
        assert_eq!(w.nodes[i].engine.core.role_now(&w.is("#3"), &w.is("T")), None, "node {i}");
    }
    w.writes(1, "T", "as a writer").unwrap();
    w.tell();
    w.all_read("T", &[0, 1, 2], "as a writer");
}

/// The successions of actor `f` that node `i` holds.
fn successions(w: &World, i: usize, f: &str) -> usize {
    let f = w.is(f);
    let e = &w.nodes[i].engine;
    e.commit_ids().iter().filter(|c| e.header(c).unwrap().aspects.iter().any(|a| a.tid == f && a.ak.as_str() == "succession.0")).count()
}

// §8 Who, Rest: an admin leaves; with no admin up a writer replaces the keys it may, once, and rests; the next admin replaces the rest
#[test]
fn a_writer_replaces_what_it_may_and_an_admin_the_rest() {
    let mut w = World::new(4);
    w.make(0, "A", "#0", &[1, 3]);
    w.grants(0, "A", "#1", Write);
    w.grants(0, "A", "#3", Admin);
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(2, "T", "#2", &[0, 1, 3]);
    w.grants(2, "T", "F", Write);
    w.tell();
    let (a, me) = (w.is("A"), w.is("#3"));
    let mut was = w.nodes[2].copy().unwrap();
    let left = w.nodes[3].engine.leave(&a, me, None).unwrap();
    let told = w.nodes[3].engine.package(&left.commits[0]).unwrap().unwrap();
    w.tick();
    w.nodes[1].receive(&told).unwrap();
    w.away = [0, 3].into();
    w.tell();
    assert_eq!(successions(&w, 2, "F"), 1, "the writer's");
    w.writes(1, "T", "by the writer").unwrap();
    w.tell();
    assert_eq!((successions(&w, 2, "F"), w.reads(2, "T")), (1, Some("by the writer".into())));
    // its own admin key it left
    w.away = [3].into();
    w.tell();
    assert_eq!(successions(&w, 2, "F"), 2, "the admin's");
    // §2 Takes in: it names the first set and the writer's, and whoever is handed it alone waits for that
    let f = w.is("F");
    let all: Vec<_> = on(&mut w.nodes[0], &f).into_iter().filter(|p| w.nodes[0].engine.header(&p.id).unwrap().aspects[0].ak.as_str() == "succession.0").collect();
    let names = |p: &osis_engine::peer::Package| w.nodes[0].engine.header(&p.id).unwrap().role.clone().unwrap().basis;
    let first = osis_base::CommitId::first_set(&f);
    assert_eq!((names(&all[0]), names(&all[1]).into_iter().collect()), (vec![first], BTreeSet::from([first, all[0].id])));
    let mut p = was.copy().unwrap();
    p.receive(&all[1]).unwrap();
    assert!(p.engine.pends(&all[1].id));
    p.receive(&all[0]).unwrap();
    assert!(p.engine.header(&all[1].id).is_some() && p.engine.pending().is_empty());
    for i in [0, 1] {
        w.writes(i, "T", &format!("by {i}")).unwrap();
        w.tell();
        assert_eq!(w.reads(2, "T"), Some(format!("by {i}")));
    }
    w.shut();
}

// §2 Takes in: a succession names nothing but successions of its own actor, and a lower one nothing: any other is bad input, held by
// nobody; one that names what is not held waits
#[test]
fn a_succession_that_names_another_commit() {
    let mut w = account();
    let c = w.writes(1, "T", "content").unwrap();
    w.tell();
    let (f, t) = (w.is("F"), w.is("T"));
    let grants = on(&mut w.nodes[1], &t)[0].id;
    // a lower one that its inner author alone has
    let mut has_lower = w.nodes[1].copy().unwrap();
    let id = |b: &[u8]| osis_commit::CommitBlob::decode(b).unwrap().id();
    let lower_one = id(&has_lower.engine.succeed_naming(f, &[], true).unwrap());
    for (names, lower, taken, waits) in [(vec![], false, true, false), (vec![], true, true, false), (vec![c], false, false, false), (vec![grants], false, false, false), (vec![lower_one], false, false, true), (vec![c], true, false, false)] {
        let mut by = w.nodes[1].copy().unwrap();
        let bytes = by.engine.succeed_naming(f, &names, lower).unwrap();
        let id = id(&bytes);
        for i in [0, 2] {
            let mut p = w.nodes[i].copy().unwrap();
            let r = p.engine.ingest(&bytes, Vec::new());
            assert_eq!((p.engine.holds_commit(&id), p.engine.pends(&id)), (taken, waits), "node {i}, {names:?}, lower {lower}: {r:?}");
            assert_eq!(r.is_ok(), taken || waits, "{r:?}");
        }
    }
}

// §2: a node root has nothing behind it and keeps its keys: a succession of it is bad input, whatever its date, and it goes on by them
#[test]
fn a_node_root_keeps_its_keys() {
    let mut w = World::new(3);
    w.make(0, "t", "#0", &[1, 2]);
    w.grants(0, "t", "#1", Admin);
    w.grants(0, "t", "#2", Read);
    w.tell();
    let me = w.is("#1");
    for lower in [false, true] {
        let mut by = w.nodes[1].copy().unwrap();
        let bytes = by.engine.succeed_naming(me, &[], lower).unwrap();
        let id = osis_commit::CommitBlob::decode(&bytes).unwrap().id();
        for i in [0, 2] {
            let r = w.nodes[i].engine.ingest(&bytes, Vec::new());
            assert!(matches!(&r, Err(e) if e.class() == osis_base::ErrorClass::BadInput), "{r:?}");
            assert!(!w.nodes[i].engine.holds_commit(&id) && !w.nodes[i].engine.pends(&id));
        }
    }
    w.writes(1, "t", "goes on").unwrap();
    w.tell();
    assert_eq!([0, 1, 2].map(|i| w.reads(i, "t")), [0; 3].map(|_| Some("goes on".into())));
}

// §8 Rest, issue of things with roles on each other: A's actor F is an admin of B, B's actor G one of A. A revoke on either replaces
// the keys of both once; it comes to rest at one node alone and at all
#[test]
fn things_with_roles_on_each_other_come_to_rest() {
    let mut w = World::new(4);
    w.make(0, "A", "#0", &[1, 3]);
    w.grants(0, "A", "#1", Admin);
    w.make(0, "B", "#0", &[1, 3]);
    w.grants(0, "B", "#3", Admin);
    w.tell();
    w.actor(0, "F", "A");
    w.actor(0, "G", "B");
    w.tell();
    w.grants(0, "B", "F", Admin);
    w.grants(0, "A", "G", Admin);
    w.tell();
    w.make(2, "T", "#2", &[0, 1, 3]);
    w.grants(2, "T", "F", Write);
    w.tell();
    w.writes(3, "T", "through both").unwrap();
    w.tell();
    assert_eq!(w.reads(2, "T"), Some("through both".into()));
    let before = (successions(&w, 0, "F"), successions(&w, 0, "G"));
    w.away = [1, 3].into();
    w.revokes(0, "A", "#1").unwrap();
    let made = |w: &World, i| (successions(w, i, "F") - before.0, successions(w, i, "G") - before.1);
    assert_eq!(made(&w, 0), (1, 1), "each replaced once, by the revoker at once");
    w.tell();
    w.away = [1].into();
    w.tell();
    assert_eq!(made(&w, 0), (1, 1));
    for i in [0, 3] {
        w.writes(i, "T", &format!("by {i}")).unwrap();
        w.tell();
        assert_eq!(w.reads(2, "T"), Some(format!("by {i}")));
    }
    let late = w.writes(1, "T", "too late").unwrap();
    w.away.clear();
    w.tell();
    assert!(w.nodes[2].engine.header(&late).is_none());
    assert_eq!(w.role(1, "T"), None);
    w.shut();
}

// promise: replaced-keys
// §Properties, Replaced keys give nothing: node 1, revoked and holding F's old keys, makes up something after each honest step: a write,
// a grant to itself, a revoke of T's own admin, a succession of its own, all dated now. Nodes 0 and 2, which had the succession first,
// read on as if it had made nothing
#[test]
fn one_revoked_who_goes_on_making_things_up_gets_nowhere() {
    let mut w = World::new(5);
    w.make(0, "A", "#0", &[1, 3, 4]);
    for n in ["#1", "#3", "#4"] {
        w.grants(0, "A", n, Admin);
    }
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(2, "T", "#2", &[0, 1]);
    w.grants(2, "T", "F", Admin);
    w.tell();
    w.revokes(0, "A", "#1").unwrap();
    w.away = [1].into();
    w.tell();
    let steps: [fn(&mut World); 5] = [
        |w| _ = w.writes(0, "T", "honest").unwrap(),
        |w| w.grants(0, "T", "#3", Read),
        |w| w.revokes(0, "A", "#3").unwrap(),
        |w| w.revokes(2, "T", "#3").unwrap(),
        |w| w.revokes(0, "A", "#4").unwrap(),
    ];
    for (n, step) in steps.into_iter().enumerate() {
        step(&mut w);
        let v = format!("honest {n}");
        w.writes(0, "T", &v).unwrap();
        w.tell();
        let made = |w: &mut World, k: usize| match k {
            0 => w.writes(1, "T", &format!("made up {n}")).map(drop),
            5 => w.writes(1, "T", &format!("and more {n}")).map(drop),
            1 => { w.grants(1, "T", "#1", Admin); Ok(()) }
            2 => w.revokes(1, "T", "#2"),
            3 => w.revokes(1, "A", ["#3", "#4", "#0"][n.min(2)]),
            _ => w.nodes[1].engine.rotate_now(&w.things["T"]),
        };
        // (what it cannot make any more it does not)
        _ = made(&mut w, n);
        _ = made(&mut w, 5);
        let units = [Unit::keys(w.is("F")), Unit::thing(w.is("A")), Unit::kept(w.is("T")), Unit::thing(w.is("T"))];
        for to in [0, 2] {
            for u in &units {
                w.serve(1, to, u);
            }
            w.nodes[to].engine.tick().unwrap();
        }
        w.tell();
        for i in [0, 2] {
            assert_eq!(w.reads(i, "T").as_ref(), Some(&v), "node {i} after step {n}");
            let role = |a: &str| w.nodes[i].engine.core.role_now(&w.is(a), &w.is("T"));
            assert_eq!([role("#1"), role("#2"), role("F")], [None, Some(Admin), Some(Admin)], "node {i} after step {n}");
            assert!(w.role(i, "T").is_some() && !w.nodes[i].engine.pending_on_a_fork(&w.is("T")), "node {i} after step {n}");
        }
        assert_ne!(w.reads(1, "T"), Some(v));
    }
    w.shut();
}

// spec/validity.md §1.8 Giving way, as an actor: node 0 revokes node 3 from T as F, and node 3 revokes F. Node 0's user takes node 3's:
// F leaves from before its own revoke, so F is out for everybody and node 3 stays
#[test]
fn a_node_gives_way_as_the_actor_it_wrote_by() {
    for minted in ["#2", "F"] {
        [true, false].into_iter().for_each(|apart| gives_way(minted, apart));
    }
}

/// T minted with `minted`. `apart`: the two revokes are not of one millisecond.
fn gives_way(minted: &str, apart: bool) {
    let mut w = World::new(4);
    w.make(0, "A", "#0", &[1]);
    w.grants(0, "A", "#1", Admin);
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    let by = if minted == "F" { 0 } else { 2 };
    w.make(by, "T", minted, &[0, 1, 2, 3]);
    for to in ["F", "#2", "#3"].into_iter().filter(|a| *a != minted) {
        w.grants(by, "T", to, Admin);
    }
    w.tell();
    let (t, f, frank) = (w.is("T"), w.is("F"), w.is("#3"));
    let revoke = |actor| osis_engine::flows::Lowering { actor, new: None, retain: None };
    w.nodes[0].engine.lower(&t, &revoke(frank)).unwrap();
    if apart {
        w.tick();
    }
    w.nodes[3].engine.lower(&t, &revoke(f)).unwrap();
    w.tick();
    w.tell();
    let fork = w.nodes[0].engine.forks_held().into_iter().next().unwrap();
    let other = fork.iter().find(|t| t.actor == Some(f)).unwrap();
    let held: BTreeSet<_> = w.nodes[0].engine.commit_ids().into_iter().collect();
    w.nodes[0].engine.choose(other.commit, other.actor).unwrap();
    assert_eq!([&f, &frank].map(|a| w.nodes[0].engine.core.role_now(a, &t)), [None, Some(Admin)], "who chose, minted with {minted}, apart {apart}");
    w.tick();
    // (who left a thing serves it no more: its leave is handed over, as sync does)
    let left: Vec<_> = w.nodes[0].engine.commit_ids().into_iter().filter(|c| !held.contains(c)).collect();
    assert_eq!(left.len(), 1);
    let leave = w.nodes[0].engine.package(&left[0]).unwrap().unwrap();
    [2, 3].iter().for_each(|i| _ = w.nodes[*i].receive(&leave).unwrap());
    w.tell();
    for i in [2, 3] {
        let role = |a| w.nodes[i].engine.core.role_now(a, &t);
        assert_eq!((role(&f), role(&frank)), (None, Some(Admin)), "node {i}");
        assert!(w.nodes[i].engine.forks_held().is_empty(), "node {i}");
    }
}

// The same where F had let node 3 in in the very millisecond of its revoke: no leave fits between, so the choice is that node's alone,
// and stands there though the choice takes the node's own role on T
#[test]
fn a_choice_with_no_room_for_a_leave_is_its_nodes_alone() {
    [0, 1, 2, 3].into_iter().for_each(no_room);
}

/// `n` other writes of node 0 in that millisecond before its revoke: they move its stamp.
fn no_room(n: usize) {
    let mut w = World::new(4);
    w.make(0, "A", "#0", &[1]);
    w.grants(0, "A", "#1", Admin);
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(0, "T", "F", &[1, 2, 3]);
    w.grants(0, "T", "#2", Write);
    w.tell();
    let (t, f, frank) = (w.is("T"), w.is("F"), w.is("#3"));
    let revoke = |actor| osis_engine::flows::Lowering { actor, new: None, retain: None };
    let pass = w.nodes[0].engine.open_pass();
    w.show(0, frank);
    w.nodes[0].engine.grant(&t, frank, &grant(Admin)).unwrap();
    w.sync(3);
    for i in 0..n {
        let mut m = Mutation::new();
        m.set(t, &REG, &s(&format!("{i}"))).unwrap();
        w.nodes[0].engine.commit(m).unwrap();
    }
    w.nodes[0].engine.lower(&t, &revoke(frank)).unwrap();
    w.nodes[0].engine.close_pass(pass).unwrap();
    w.nodes[3].engine.lower(&t, &revoke(f)).unwrap();
    w.tick();
    w.tell();
    let role = |w: &World, i: usize| [&f, &frank].map(|a| w.nodes[i].engine.core.role_now(a, &t));
    assert_eq!(role(&w, 0), [Some(Admin), None]);
    let fork = w.nodes[0].engine.forks_held().into_iter().next().unwrap();
    let other = fork.iter().find(|x| x.actor == Some(f)).unwrap();
    w.nodes[0].engine.choose(other.commit, other.actor).unwrap();
    assert_eq!(role(&w, 0), [None, Some(Admin)], "who chose");
    w.nodes[0].engine.tick().unwrap();
    assert_eq!(role(&w, 0), [None, Some(Admin)], "who chose, a tick on");
    w.tick();
    w.tell();
    assert_eq!(role(&w, 0), [None, Some(Admin)], "who chose, at rest, {n}");
    assert_eq!(role(&w, 2), [Some(Admin), None], "who did not");
}

// spec/validity.md §1.3: F, the actor of A, has a grant on T, and node 1 a role on A. Whom node 1 lets in on T as F. An admin's grant is an admin's
// to use; one with may-grant a writer's, for a role below admin and up to its own; and a reader lets in nobody.
#[test]
fn who_behind_an_actor_lets_others_in() {
    for behind in [Read, Write, Admin] {
        for (role, may_grant) in [(Admin, false), (Admin, true), (Write, true), (Read, true), (Write, false)] {
            let mut w = World::new(4);
            w.make(0, "A", "#0", &[1]);
            w.grants(0, "A", "#1", behind);
            w.tell();
            w.actor(0, "F", "A");
            w.tell();
            w.make(2, "T", "#2", &[0, 1, 3]);
            w.grants_with(2, "T", "F", &osis_schema::core_types::Grant { may_grant, ..grant(role) }, osis_engine::flows::grants::History::All);
            w.tell();
            let (t, to) = (w.is("T"), w.is("#3"));
            // (what is shown is kept while a pass is under way)
            w.nodes[1].engine.open_pass();
            w.show(1, to);
            for gives in [Admin, Write, Read] {
                let may = behind == Admin && role == Admin || behind >= Write && may_grant && gives < Admin && gives <= role;
                let mut n = w.nodes[1].copy().unwrap();
                let r = n.engine.grant(&t, to, &grant(gives));
                let what = format!("{behind:?} behind F with {role:?}, may-grant {may_grant}, gives {gives:?}: {r:?}");
                println!("{what}");
                let needs = if may_grant && gives < Admin && gives <= role { Write } else { Admin };
                match r {
                    Ok(_) => assert!(may, "{what}"),
                    Err(e) => assert!(!may && matches!(e, osis_engine::Error::Permission { needs: n, .. } if n == needs), "{what}"),
                }
                assert_eq!(n.engine.grants(&t).get(&to).map(|g| g.role), may.then_some(gives), "{what}");
            }
        }
    }
}

// spec/validity.md §1.1: may-grant is taken from an admin's grant by a lowering, whose list keeps who was let in by it until then
#[test]
fn an_admins_may_grant_goes_and_who_it_let_in_stays() {
    let mut w = World::new(4);
    w.make(0, "A", "#0", &[1]);
    w.grants(0, "A", "#1", Write);
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(2, "T", "#2", &[0, 1, 3]);
    let admin = |may_grant| osis_schema::core_types::Grant { may_grant, ..grant(Admin) };
    w.grants_with(2, "T", "F", &admin(true), osis_engine::flows::grants::History::All);
    w.tell();
    w.grants(1, "T", "#3", Read);
    w.tell();
    let (t, f, two, three) = (w.is("T"), w.is("F"), w.is("#2"), w.is("#3"));
    w.nodes[2].engine.grant(&t, f, &admin(false)).unwrap();
    w.tell();
    for i in 0..4 {
        let g = w.nodes[i].engine.grants(&t);
        assert_eq!((g[&f].role, g[&f].may_grant, g.get(&three).map(|g| g.role)), (Admin, false, Some(Read)), "node {i}");
    }
    w.nodes[1].engine.lower(&t, &osis_engine::flows::grants::Lowering { actor: three, new: None, retain: None }).unwrap_err();
    assert!(matches!(w.nodes[1].engine.grant(&t, two, &grant(Read)), Err(osis_engine::Error::Permission { needs: Admin, .. })));
}
