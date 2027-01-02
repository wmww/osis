//! Actors with a thing behind them (spec/actors.md): what those outside see of one, and what those behind it may do and keep as its
//! keys are replaced. Nodes 0 and 1 are behind the account A, whose actor is F; node 2 is outside and shares T with F.

use crate::common::world::World;
use crate::common::*;
use osis_base::{ActorId, Clock, Role, Strong, Tid, Value};
use osis_crdt::{Op, PathOp, PathSeg};
use osis_engine::{Lack, Mutation};
use osis_commit::Record;
use osis_engine::sync::{Opened, Unit};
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

/// What an outsider must not find: those behind F, by ID and by key.
fn behind(w: &World) -> Vec<(&'static str, Vec<u8>)> {
    let tid = |t: Tid| t.as_bytes().to_vec();
    let actor = |a: ActorId| a.as_bytes().to_vec();
    let key = |i: usize| w.nodes[i].engine.identity().key().id().0.to_vec();
    vec![("A", tid(w.is("A"))), ("#0", actor(w.who("#0"))), ("#1", actor(w.who("#1"))), ("root of #0", tid(w.is("#0"))), ("key of #0", key(0)), ("key of #1", key(1))]
}

/// `account`, and Y, which node 0 writes as its own actor #0 and node 3 reads; node 1 holds it once it may.
fn two_actors() -> World {
    let mut w = account_of(4, Write);
    w.make(0, "Y", "#0", &[1, 3]);
    w.grants(0, "Y", "#3", Read);
    w.tell();
    w
}

/// What commit `c`, which node `i` holds, is by and is stamped.
fn stamp(w: &World, i: usize, c: &osis_base::CommitId) -> (ActorId, osis_base::Ts) {
    let h = w.nodes[i].engine.header(c).unwrap();
    (h.author(), h.ts)
}

const AHEAD: u64 = osis_base::format::MAX_DRIFT_MS / 2;

// spec/crdt.md §2.2 Next stamp: node 2 shares T with F alone and writes there ahead of time. What node 0 then writes as F on T beats that.
// What it writes as #0 on Y says nothing of it, or node 3 and node 2 would know #0 and F for one node's.
#[test]
fn a_stamp_ties_no_two_actors_of_a_node() {
    let mut w = two_actors();
    w.nodes[2].clock.advance(AHEAD);
    let ahead = w.writes(2, "T", "ahead").unwrap();
    w.tell();
    assert_eq!(w.reads(0, "T").as_deref(), Some("ahead"));
    let as_f = w.writes(0, "T", "over it").unwrap();
    let now = w.nodes[0].clock.now_wall_ms();
    let as_0 = w.writes(0, "Y", "apart").unwrap();
    let (_, pushed) = stamp(&w, 0, &ahead);
    assert!(pushed.wall_ms() > now, "the clock of node 2 is ahead");
    let (by, ts) = stamp(&w, 0, &as_f);
    assert!(by == w.who("F") && ts > pushed, "{ts:?} does not beat {pushed:?}");
    assert_eq!(stamp(&w, 0, &as_0), (w.who("#0"), osis_base::Ts::make(now, 0).unwrap()));
}

// The same of all else node 0 writes as #0 once T ran ahead: on two things at once, ephemeral, a signal, and what it writes unasked, a
// vouch, a rotation and the seeds of F's new keys. Nor does how much is written as F in a millisecond show.
#[test]
fn nothing_written_as_another_actor_is_stamped_ahead() {
    let mut w = two_actors();
    w.grants(0, "Y", "#1", Admin);
    w.grants(0, "Y", "#3", Write);
    w.make(0, "Z", "#0", &[]);
    w.tell();
    w.nodes[2].clock.advance(AHEAD);
    w.writes(2, "T", "ahead").unwrap();
    w.tell();
    w.writes(0, "T", "as F").unwrap();
    let before: BTreeSet<_> = w.nodes[0].engine.commit_ids().into_iter().collect();
    let (y, z, t, me) = (w.is("Y"), w.is("Z"), w.is("T"), w.who("#0"));
    let mut n = 0;
    let mut write = |w: &mut World, on: &[Tid], k: &str| {
        n += 1;
        let mut m = Mutation::new();
        on.iter().for_each(|t| _ = m.set(*t, &ak(k), &Value::Int(n)).unwrap());
        w.nodes[0].engine.write(m).unwrap().unwrap().ts
    };
    // one millisecond: what F writes on T, and how often, is not in what #0 writes beside it
    let now = w.nodes[0].clock.now_wall_ms();
    let mut x = w.copy();
    (0..3).for_each(|_| assert!(write(&mut x, &[t], "u:reg.0").wall_ms() > now));
    let made = [write(&mut x, &[y, z], "u:reg.0"), write(&mut x, &[y], "u:eph+.0"), write(&mut x, &[y], "t:ring+~0")];
    assert_eq!(made, [0, 1, 2].map(|i| osis_base::Ts::make(now, i).unwrap()));
    w.tick();
    // node 0 alone had what #3 wrote as node 1 revokes it there: it says so, and its next write rotates
    let theirs = w.made_by(3, |w| _ = w.writes(3, "Y", "in time").unwrap());
    w.hears(0, &theirs);
    w.revokes(1, "Y", "#3").unwrap();
    w.tell();
    w.writes(0, "Y", "after").unwrap();
    w.revokes(0, "A", "#1").unwrap();
    w.tell();
    let now = w.nodes[0].clock.now_wall_ms();
    let e = &mut w.nodes[0].engine;
    let mut on = BTreeSet::new();
    for c in e.commit_ids().into_iter().filter(|c| !before.contains(c)) {
        let h = e.header(&c).unwrap();
        if h.author() == me {
            assert!(h.ts.wall_ms() <= now, "{:?} at {:?}, now {now:?}", h.aspects, h.ts);
            on.extend(h.aspects.iter().map(|a| a.ak.to_string()));
        }
    }
    for k in ["vouches.0", "keys.0", "seeds.0", "roles.0"] {
        assert!(on.contains(k), "no {k} written as #0: {on:?}");
    }
}

// spec/crdt.md §2.2 Next stamp: the wall clock goes back, and the node begins anew holding of its writes a snapshot alone. What it writes
// next beats what it read all the same, here and at who holds both.
#[test]
fn a_write_beats_what_was_read_whatever_the_clock_did() {
    let mut w = account();
    let t = w.is("T");
    w.nodes[0].clock.advance(AHEAD);
    w.writes(0, "T", "first").unwrap();
    let first = w.writes(0, "T", "second").unwrap();
    let p = &mut w.nodes[0];
    p.engine.snapshot(&t, &REG.name()).unwrap().unwrap();
    p.engine.drop_body(&first, &t, &REG.name()).unwrap();
    let now = p.clock.now_wall_ms();
    p.clock.set(osis_base::Time(now.0 - AHEAD));
    p.restart(7).unwrap();
    assert_eq!(w.reads(0, "T").as_deref(), Some("second"));
    w.writes(0, "T", "third").unwrap();
    w.tell();
    for i in 0..3 {
        assert_eq!(w.reads(i, "T").as_deref(), Some("third"), "node {i}");
    }
}

// spec/crdt.md §2.2 Next stamp, spec/actors.md §4.2: node 1 writes as F on T ahead of time, and node 0 revokes it on A, where nothing is
// ahead. The succession this makes of F's keys is above what node 1 wrote, also where node 0 began anew in between.
#[test]
fn a_succession_is_above_all_its_actor_wrote() {
    for anew in [false, true] {
        let mut w = account();
        w.nodes[1].clock.advance(AHEAD);
        let ahead = w.writes(1, "T", "ahead").unwrap();
        w.tell();
        let (by, pushed) = stamp(&w, 0, &ahead);
        assert_eq!(by, w.who("F"));
        if anew {
            w.nodes[0].restart(7).unwrap();
        }
        w.revokes(0, "A", "#1").unwrap();
        let e = &mut w.nodes[0].engine;
        let all: Vec<_> = e.actor_records().into_iter().filter_map(|r| match e.record(&r).unwrap() {
            Some(Record::Succession(s)) if s.actor() == by => Some(s.body.ts),
            _ => None,
        }).collect();
        assert!(all.iter().any(|ts| *ts > pushed), "begun anew: {anew}. {all:?}, none above {pushed:?}");
    }
}

// spec/actors.md §4.2, §5.5: node 0's clock is behind as it replaces F's keys, and it does not hold what node 1 wrote as F on T since. So
// the succession is dated before that, which came to node 2 after that date. Who wrote it is gone; node 0 speaks for it once it has it.
#[test]
fn what_a_succession_by_a_slow_clock_takes_is_spoken_for() {
    let mut w = account_of(4, Write);
    w.grants(0, "A", "#3", Write);
    w.tell();
    w.nodes.iter().for_each(|p| p.clock.advance(2 * AHEAD));
    w.away = [0].into();
    let since = w.writes(1, "T", "since").unwrap();
    w.tell();
    let p = &w.nodes[0];
    p.clock.set(osis_base::Time(p.clock.now_wall_ms().0 - AHEAD));
    w.revokes(0, "A", "#3").unwrap();
    let dated = w.successions(0, "F").iter().map(|s| s.body.ts).max().unwrap();
    assert!(dated < stamp(&w, 2, &since).1, "the succession is dated before");
    w.away = [1].into();
    w.tell();
    for i in [0, 2] {
        assert_eq!(w.reads(i, "T").as_deref(), Some("since"), "node {i}");
    }
    let e = &w.nodes[2].engine;
    let word = |c: &osis_base::CommitId| e.header(c).is_some_and(|h| h.author() != w.who("#2") && h.list.as_ref().is_some_and(|l| l.contains(&since)));
    assert!(e.commit_ids().iter().any(word), "by nobody's word");
}

// spec/crdt.md §2.2 Next stamp: an ephemeral signal is held nowhere, and the next that the same actor fires is above it all the same: who
// forgot whom it delivered drops what is stamped no later (spec/sync-compaction.md §2 Delivered once).
#[test]
fn fires_of_one_actor_rise() {
    let mut w = account();
    let t = w.is("T");
    let fired: Vec<_> = (0..3).map(|i| {
        let mut m = Mutation::new();
        m.set(t, &ak("t:ring+~0"), &Value::Int(i)).unwrap();
        w.nodes[0].engine.write(m).unwrap().unwrap().ts
    }).collect();
    assert!(fired.is_sorted_by(|a, b| a < b), "{fired:?}");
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
    assert!(!w.ear.wrong(&[w.who("#1")].into(), &[w.nodes[0].engine.identity().key().clone()]).is_empty());
}

#[test]
fn both_behind_an_actor_write_as_it() {
    let mut w = account();
    for i in [0, 1] {
        assert_eq!(w.role(i, "T"), Some(Write), "node {i}");
        let c = w.writes(i, "T", &format!("by {i}")).unwrap();
        assert_eq!(w.nodes[i].engine.header(&c).unwrap().author(), w.who("F"));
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
    let seen = [("F", w.who("F").as_bytes().to_vec()), ("text", b"three".to_vec())];
    assert_eq!(w.found(2, &seen).len(), 2);
    let leak = Value::bytes(w.who("#0").as_bytes());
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

// §7: who is behind F and was away for two successions has its write counted, whether or not it meets an outsider first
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
        // (it lacks the data key that the second told under: a set of its own, that node 0's next joins)
        w.away = [0, 3, 4].into();
        w.tell();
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
    let (t, gone) = (w.is("T"), w.records(0, "F"));
    let [a, _, o] = &mut w.nodes[..] else { unreachable!() };
    let on = |p: &crate::common::Peer, c: &osis_base::CommitId, t: Tid, ak: &str| p.engine.header(c).unwrap().aspects.iter().any(|a| a.tid == t && a.ak.as_str() == ak);
    let ids = a.engine.commit_ids();
    let one = |t, ak| ids.iter().copied().find(|c| on(a, c, t, ak)).unwrap();
    let word = one(t, "vouches.0");
    let pass = o.engine.open_pass();
    gone.iter().for_each(|r| _ = take(o, r));
    for (x, waits) in [(c, true), (word, false)] {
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
        assert_eq!(w.nodes[i].engine.core.role_now(&w.who("#3"), &t), Some(Write), "node {i}");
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
    let f = w.who("F");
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
    let f = w.who("F");
    let rivals = |w: &World| w.nodes[2].engine.forks_held().into_iter().find(|x| x.iter().all(|t| t.thing.is_none() && t.author == f)).unwrap_or_default();
    let fork = rivals(&w);
    assert_eq!(fork.len(), 2);
    assert_eq!(fork.iter().filter(|t| t.stands).count(), 1);
    assert_eq!(w.told_forks(2), 2, "of each once");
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
    let f = w.who("F");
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
    w.make(0, "D", "F", &[1]);
    w.tell();
    w.grants(2, "T", "F", Write);
    w.tell();
    assert_eq!(repairs(&w.nodes[1], w.is("D")), Some(Admin));
    let (a, made) = (w.is("A"), w.made_by(0, |w| w.revokes(0, "A", "#3").unwrap()));
    let revoke: Vec<_> = made.into_iter().filter(|p| w.nodes[0].engine.header(&p.id).unwrap().list.is_some() && w.nodes[0].engine.header(&p.id).unwrap().things().contains(&a)).collect();
    assert_eq!(revoke.len(), 1);
    w.hears(1, &revoke);
    assert_eq!((successions(&mut w, 0, "F"), successions(&mut w, 1, "F")), (1, 0));
    // (nor does it write on what goes under their key, a lost piece neither)
    let d = w.is("D");
    assert_eq!(repairs(&w.nodes[1], d), None);
    w.away.insert(3);
    w.tell();
    assert_eq!(repairs(&w.nodes[1], d), Some(Admin));
    assert_eq!([0, 1, 2].map(|i| successions(&mut w, i, "F")), [1; 3]);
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
    let a = w.is("A");
    // (no seal goes to node 4, or that key would be due, and none added at all)
    w.grants(0, "A", "#4", Sync);
    let revoke = w.made_by(0, |w| w.revokes(0, "A", "#3").unwrap()).into_iter().find(|p| w.nodes[0].engine.header(&p.id).unwrap().things().contains(&a)).unwrap().id;
    let s = w.records(0, "F");
    let id = w.successions(0, "F")[0].id();
    assert_eq!(s.len(), 3, "the record, a succession and what it tells");
    let pass = w.nodes[1].engine.open_pass();
    let said = w.made_by(1, |w| s.iter().for_each(|r| _ = take(&mut w.nodes[1], r)));
    let e = &w.nodes[1].engine;
    assert!(e.behind_kept().contains(&format!("({:?}, Part", osis_base::CommitId::from(id))), "it opened what the succession tells");
    assert!(!e.holds_commit(&revoke), "its cause waits");
    assert_eq!(w.nodes[1].engine.core.role_now(&w.who("#3"), &a), Some(Admin));
    assert!(said.is_empty(), "node 1 wrote {} commits", said.len());
    // Nor once a pass from somebody who had not heard either is done; whoever is let in after has one
    w.nodes[1].engine.close_pass(pass).unwrap();
    w.nodes[1].engine.tick().unwrap();
    w.nodes[1].engine.hold(osis_base::Strong(a)).unwrap();
    w.grants(1, "A", "#2", Read);
    w.nodes[1].engine.tick().unwrap();
    let key = w.nodes[1].engine.core.perm().keys(&w.who("F")).actors().ends(&w.who("F"), false)[0].1.read;
    let to: std::collections::BTreeSet<_> = w.nodes[1].engine.seed_seals(&w.who("F"))[&key].iter().map(|x| x.0).collect();
    assert!(!w.nodes[1].engine.holds_commit(&revoke), "its cause waits still");
    assert_eq!([2, 3].map(|n| to.contains(&w.who(&format!("#{n}")))), [true, false], "whether who was let in, and who was revoked, has the new key");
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
    let f = w.who("F");
    let s = w.records(0, "F");
    let grants = w.made_by(0, |w| w.grants(0, "T", "#3", Read));
    let p = &mut w.nodes[2];
    let mut feed = p.engine.could_feed();
    assert!(matches!(p.engine.ingest(&grants.last().unwrap().bytes, Vec::new()).unwrap(), osis_engine::Ingested::Refused(_, l) if l.contains(&Lack::Key(f))));
    s.iter().for_each(|r| _ = take(p, r));
    assert!(feed.added().contains(&Lack::Key(f)));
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
    assert_eq!(successions(&mut w, 0, "F"), 1);
    w.tell();
    let late = w.made_by(1, |w| w.grants(1, "T", "#3", Admin));
    w.away.clear();
    [0, 2].into_iter().for_each(|i| _ = w.hears_some(i, &late));
    w.tell();
    for i in [0, 2] {
        assert_eq!(w.nodes[i].engine.core.role_now(&w.who("#3"), &w.is("T")), None, "node {i}");
    }
    w.writes(1, "T", "as a writer").unwrap();
    w.tell();
    w.all_read("T", &[0, 1, 2], "as a writer");
}

/// How many successions of actor `f` node `i` holds.
fn successions(w: &mut World, i: usize, f: &str) -> usize {
    w.successions(i, f).len()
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
    let (a, me) = (w.is("A"), w.who("#3"));
    let mut was = w.nodes[2].copy().unwrap();
    let left = w.nodes[3].engine.leave(&a, me, None).unwrap();
    let told = w.nodes[3].engine.package(&left.commits[0]).unwrap().unwrap();
    w.tick();
    w.nodes[1].receive(&told).unwrap();
    w.away = [0, 3].into();
    w.tell();
    assert_eq!(successions(&mut w, 2, "F"), 1, "the writer's");
    w.writes(1, "T", "by the writer").unwrap();
    w.tell();
    assert_eq!((successions(&mut w, 2, "F"), w.reads(2, "T")), (1, Some("by the writer".into())));
    // its own admin key it left
    w.away = [3].into();
    w.tell();
    assert_eq!(successions(&mut w, 2, "F"), 2, "the admin's");
    // §8 What: it names the end alone, the writer's, and whoever is handed it alone takes it once that came
    let f = w.who("F");
    let all = w.successions(0, "F");
    let first = osis_base::SuccessionId::first(&f);
    assert_eq!((all[0].body.names.clone(), all[1].body.names.iter().copied().collect()), (vec![first], BTreeSet::from([all[0].id()])));
    let mut p = was.copy().unwrap();
    let holds = |p: &crate::common::Peer| p.engine.actor_records().contains(&osis_commit::RecordId::Succession(all[1].id()));
    take(&mut p, &Record::Succession(all[1].clone()));
    assert!(!holds(&p));
    take(&mut p, &Record::Succession(all[0].clone()));
    take(&mut p, &Record::Succession(all[1].clone()));
    assert!(holds(&p));
    for i in [0, 1] {
        w.writes(i, "T", &format!("by {i}")).unwrap();
        w.tell();
        assert_eq!(w.reads(2, "T"), Some(format!("by {i}")));
    }
    w.shut();
}

// §2: a succession names nothing but sets of its own actor whose keys sign it: another's is bad input, one that names what is not held
// is as never received, and asked for again once that came
#[test]
fn a_succession_that_names_another() {
    let mut w = account();
    w.make(1, "B", "#1", &[]);
    w.actor(1, "G", "B");
    w.grants(2, "T", "G", Read);
    w.tell();
    let (f, g) = (w.who("F"), w.who("G"));
    let first = osis_base::SuccessionId::first(&f);
    let mut by = w.nodes[1].copy().unwrap();
    // one of another actor that all hold, and one of F that its author alone has
    let of_g = by.engine.succeed_naming(g, &[osis_base::SuccessionId::first(&g)], false).unwrap();
    let write = by.engine.succeed_naming(f, &[first], true).unwrap();
    let id = |r: &Record| if let Record::Succession(s) = r { s.id() } else { unreachable!() };
    for (names, taken, bad) in [(vec![first], true, false), (vec![id(&of_g)], false, true), (vec![first, id(&write)], false, false)] {
        let r = by.engine.succeed_naming(f, &names, false).unwrap();
        for i in [0, 2] {
            let mut p = w.nodes[i].copy().unwrap();
            take(&mut p, &of_g);
            let held = |p: &crate::common::Peer| p.engine.actor_records().contains(&r.id());
            let mut wanted = p.engine.could_feed();
            let got = take(&mut p, &r);
            assert_eq!(matches!(got, Opened::Bad), bad, "node {i}, {names:?}");
            assert_eq!(matches!(got, Opened::Refused(l) if l == Lack::Set(id(&write))), !bad && !taken, "node {i}, {names:?}: {got:?}");
            assert_eq!(held(&p), taken, "node {i}, {names:?}");
            wanted.added();
            take(&mut p, &write);
            assert!(wanted.added().contains(&Lack::Set(id(&write))));
            take(&mut p, &r);
            assert_eq!(held(&p), !bad, "node {i}, {names:?}, once all is there");
        }
    }
}

// §2: a node's own actor has nothing behind it and keeps its keys: a succession of it is bad input, whatever its date, and it goes on
// by them
#[test]
fn a_nodes_own_actor_keeps_its_keys() {
    let mut w = World::new(3);
    w.make(0, "t", "#0", &[1, 2]);
    w.grants(0, "t", "#1", Admin);
    w.grants(0, "t", "#2", Read);
    w.tell();
    let me = w.who("#1");
    for write in [false, true] {
        let r = w.nodes[1].engine.succeed_naming(me, &[osis_base::SuccessionId::first(&me)], write).unwrap();
        for i in [0, 2] {
            assert!(matches!(take(&mut w.nodes[i], &r), Opened::Bad));
            assert!(!w.nodes[i].engine.actor_records().contains(&r.id()));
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
    let before = (successions(&mut w, 0, "F"), successions(&mut w, 0, "G"));
    w.away = [1, 3].into();
    w.revokes(0, "A", "#1").unwrap();
    let made = |w: &mut World, i| (successions(w, i, "F") - before.0, successions(w, i, "G") - before.1);
    assert_eq!(made(&mut w, 0), (1, 1), "each replaced once, by the revoker at once");
    w.tell();
    w.away = [1].into();
    w.tell();
    assert_eq!(made(&mut w, 0), (1, 1));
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
        let units = [Unit::Keys(w.who("F")), Unit::Thing(w.is("A")), Unit::Kept(w.is("T")), Unit::Thing(w.is("T"))];
        for to in [0, 2] {
            for u in &units {
                w.serve(1, to, u);
            }
            w.nodes[to].engine.tick().unwrap();
        }
        w.tell();
        for i in [0, 2] {
            assert_eq!(w.reads(i, "T").as_ref(), Some(&v), "node {i} after step {n}");
            let role = |a: &str| w.nodes[i].engine.core.role_now(&w.who(a), &w.is("T"));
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
    let (t, f, frank) = (w.is("T"), w.who("F"), w.who("#3"));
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
    let (t, f, frank) = (w.is("T"), w.who("F"), w.who("#3"));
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
            let (t, to) = (w.is("T"), w.who("#3"));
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
    let (t, f, two, three) = (w.is("T"), w.who("F"), w.who("#2"), w.who("#3"));
    w.nodes[2].engine.grant(&t, f, &admin(false)).unwrap();
    w.tell();
    for i in 0..4 {
        let g = w.nodes[i].engine.grants(&t);
        assert_eq!((g[&f].role, g[&f].may_grant, g.get(&three).map(|g| g.role)), (Admin, false, Some(Read)), "node {i}");
    }
    w.nodes[1].engine.lower(&t, &osis_engine::flows::grants::Lowering { actor: three, new: None, retain: None }).unwrap_err();
    assert!(matches!(w.nodes[1].engine.grant(&t, two, &grant(Read)), Err(osis_engine::Error::Permission { needs: Admin, .. })));
}

// §2: a node wakes to ask again for one stamped further ahead than clocks may drift, as its time comes though nothing else happens
#[test]
fn a_succession_stamped_far_ahead_waits_for_its_time() {
    let mut w = account();
    let f = w.who("F");
    let mut by = w.nodes[1].copy().unwrap();
    by.clock.advance(3 * 3_600_000);
    let r = by.engine.succeed_naming(f, &[osis_base::SuccessionId::first(&f)], false).unwrap();
    let p = &mut w.nodes[2];
    take(p, &r);
    p.tick().unwrap();
    assert!(!p.engine.actor_records().contains(&r.id()));
    let at = p.engine.clock_next().expect("the node wakes for it");
    let mut wanted = p.engine.could_feed();
    p.clock.set(at);
    p.tick().unwrap();
    assert!(wanted.added().contains(&Lack::Key(f)));
    take(p, &r);
    assert!(p.engine.actor_records().contains(&r.id()), "at {at:?}");
}

// §1, §7: once nothing held names an actor all goes that was held of it, the seeds this node opened among that
#[test]
fn an_actor_that_nothing_names_leaves_no_seeds() {
    let mut w = World::new(1);
    w.make(0, "A", "#0", &[]);
    w.actor(0, "F", "A");
    let kept = |w: &World| (w.nodes[0].engine.actor_records().len(), w.nodes[0].engine.seeds_held());
    assert_eq!(kept(&w), (2, 3), "its own record and F's, and F's seeds");
    let a = w.is("A");
    w.nodes[0].engine.unhold(Strong(a)).unwrap();
    w.sync(0);
    assert_eq!(kept(&w), (1, 0));
}

// §4: what a thing that left was written by reads as its author's until it goes: the actors its grants name stay as long, and
// then go too
#[test]
fn a_thing_that_left_keeps_its_authors_until_it_goes() {
    let mut w = World::new(2);
    w.make(0, "T", "#0", &[1]);
    w.grants(0, "T", "#1", Write);
    w.tell();
    let c = w.writes(1, "T", "by the other").unwrap();
    w.tell();
    let (t, other) = (w.is("T"), osis_commit::RecordId::Actor(w.who("#1")));
    let e = &mut w.nodes[0].engine;
    e.unhold(Strong(t)).unwrap();
    assert!(e.core.st.ix.commits.contains_key(&c) && e.actor_records().contains(&other));
    assert!(e.core.st.ix.commits.get(&c).unwrap().valid().iter().all(|v| *v));
    w.sync(0);
    let e = &w.nodes[0].engine;
    assert!(!e.core.st.ix.commits.contains_key(&c) && !e.actor_records().contains(&other));
}

// §7 Told: the revoker reaches one outsider alone and is lost. Whoever is left behind F gets the new seeds and why they were made from
// that outsider, and goes on as F by the one succession; whoever was revoked gets nothing by them
#[test]
fn what_a_lost_revoker_told_an_outsider_reaches_those_left() {
    let mut w = World::new(5);
    w.make(0, "A", "#0", &[1, 3]);
    ["#1", "#3"].into_iter().for_each(|n| w.grants(0, "A", n, Admin));
    w.actor(0, "F", "A");
    w.make(2, "T", "#2", &[0, 1, 3]);
    w.tell();
    w.grants(2, "T", "F", Write);
    w.tell();
    w.away = [1, 3, 4].into();
    w.revokes(0, "A", "#1").unwrap();
    w.sync(2);
    let told = w.told_of(2, "F");
    assert_eq!(told.len(), 1);
    // node 0 is gone for good
    w.away = [0, 1, 4].into();
    w.tell();
    let (a, one) = (w.is("A"), w.who("#1"));
    assert_eq!(w.nodes[3].engine.core.role_now(&one, &a), None, "it was told the revoke");
    let c = w.writes(3, "T", "by who is left").unwrap();
    w.tell();
    w.all_read("T", &[2, 3], "by who is left");
    for i in [2, 3] {
        assert_eq!((successions(&mut w, i, "F"), w.nodes[i].engine.forks_held().len()), (1, 0), "node {i}");
    }
    w.away = [0, 4].into();
    w.tell();
    assert!(!w.opens(1, &c));
    w.shut();
}

// §7 Told: an outsider holds it while an end has a key it gave, so of a fork each side's, and no more with every succession: of the last
// admin set, and of the last read succession
#[test]
fn what_a_succession_tells_goes_once_its_set_is_replaced() {
    let mut w = forked();
    let lines: BTreeSet<_> = w.successions(2, "F").iter().map(|s| s.id()).collect();
    assert_eq!((lines.len(), w.told_of(2, "F")), (2, lines.clone()), "a fork: each line's");
    w.away = [3, 4].into();
    w.tell();
    let admin = w.successions(2, "F").last().unwrap().id();
    for n in 0..4 {
        w.grants(0, "A", "#3", Read);
        w.tell();
        w.revokes(0, "A", "#3").unwrap();
        w.tell();
        let last = w.successions(2, "F").last().unwrap().id();
        for i in 0..3 {
            assert_eq!(w.told_of(i, "F"), [admin, last].into(), "node {i}, after {n} more");
        }
        let rows = w.nodes[2].engine.local_census().unwrap();
        assert_eq!(rows["tb/"].0, 2, "{rows:?}");
    }
    assert!(successions(&mut w, 2, "F") > lines.len() + 3);
}

// §7 Told: one behind F that has a succession and the new seeds, and not what the succession tells, does not take it to be by one who is
// out: it makes no rival, though a pass has ended
#[test]
fn who_lacks_what_a_succession_tells_replaces_nothing() {
    let mut w = World::new(4);
    w.make(0, "A", "#0", &[1, 3]);
    ["#1", "#3"].into_iter().for_each(|n| w.grants(0, "A", n, Admin));
    w.actor(0, "F", "A");
    w.make(2, "T", "#2", &[0, 1, 3]);
    w.tell();
    w.grants(2, "T", "F", Write);
    w.tell();
    w.revokes(0, "A", "#3").unwrap();
    let a = w.is("A");
    let s = w.successions(0, "F").remove(0);
    take(&mut w.nodes[1], &Record::Succession(s));
    let made = on(&mut w.nodes[0], &a);
    w.hears(1, &made);
    w.away = [0, 2, 3].into();
    w.sync(1);
    assert!(w.told_of(1, "F").is_empty());
    assert_eq!(successions(&mut w, 1, "F"), 1);
    w.away = [3].into();
    w.writes(1, "T", "by the new keys").unwrap();
    w.tell();
    w.all_read("T", &[0, 1, 2], "by the new keys");
}

// §7 Left out: A's actor F reads B, and B's actor G reads A. Node 1, behind both, hears that F's keys were replaced and not yet to whom
// the new ones are sealed, and then replaces G's: F gets no seal of them before that is known, as its new key may lead back to what
// G's replaced
#[test]
fn a_key_whose_seals_are_not_known_yet_gets_no_seed() {
    let mut w = World::new(5);
    for (a, f) in [("A", "F"), ("B", "G")] {
        w.make(0, a, "#0", &[1, 2, 3]);
        ["#1", "#3"].into_iter().for_each(|n| w.grants(0, a, n, Admin));
        w.actor(0, f, a);
    }
    w.tell();
    w.grants(0, "B", "F", Read);
    w.grants(0, "A", "G", Read);
    w.tell();
    w.away = [1, 3].into();
    w.revokes(0, "A", "#3").unwrap();
    let new = w.successions(0, "F").remove(0);
    let key = new.body.gives.keys().into_iter().next_back().unwrap().id();
    take(&mut w.nodes[1], &Record::Succession(new));
    w.revokes(1, "B", "#3").unwrap();
    let (f, g) = (w.who("F"), w.who("G"));
    let sealed = |w: &World, to: &osis_base::ActingKeyId| w.nodes[1].engine.seed_seals(&g).into_values().flatten().any(|(a, keys)| a == f && keys.contains(to));
    assert!(successions(&mut w, 1, "G") == 1 && !sealed(&w, &key));
    w.away = [3].into();
    w.tell();
    for (i, n) in [(0, "one"), (1, "two")] {
        w.writes(i, "A", n).unwrap();
        w.tell();
        w.all_read("A", &[0, 1], n);
    }
    let of = |w: &mut World, i| (successions(w, i, "F"), successions(w, i, "G"));
    assert_eq!(of(&mut w, 0), of(&mut w, 1));
    assert!(w.nodes[0].engine.forks_held().is_empty());
}

// spec/actors.md §8 Handing over: nodes 0 and 1 revoke each other from A, and each replaces F's keys. Node 2, outside, had node 0's first.
// Node 0's user takes the other side, so node 0 is out for everybody, and signs its set over to node 1's: node 2 goes by that, with no user
#[test]
fn who_gives_way_hands_its_keys_over() {
    let mut w = World::new(4);
    w.make(0, "A", "#0", &[1]);
    w.grants(0, "A", "#1", Admin);
    w.tell();
    w.actor(0, "F", "A");
    w.make(2, "T", "#2", &[0, 1]);
    w.tell();
    w.grants(2, "T", "F", Write);
    w.tell();
    w.crosses("A", [(0, "#1"), (1, "#0")]);
    w.away = [1].into();
    w.sync(2);
    let sides = |w: &World| { let f = w.who("F"); w.nodes[2].engine.core.perm().keys(&f).actors().ends(&f, false).iter().map(|e| e.0).collect::<Vec<_>>() };
    let had = sides(&w);
    w.away.clear();
    [0, 1].into_iter().for_each(|i| w.sync(i));
    let me = w.who("#0");
    let theirs = w.nodes[0].engine.forks_held().into_iter().flatten().find(|t| t.actor == Some(me)).unwrap();
    w.nodes[0].engine.choose(theirs.commit, theirs.actor).unwrap();
    w.tick();
    let over = |s: &osis_commit::SignedSuccession| matches!(s.body.gives, osis_base::Gives::To(_));
    assert_eq!(w.successions(0, "F").iter().filter(|s| over(s)).count(), 1);
    w.tell();
    assert_ne!(sides(&w), had);
    w.writes(1, "T", "by who stayed").unwrap();
    w.away = [0].into();
    w.tell();
    assert_eq!((w.reads(2, "T").as_deref(), w.nodes[2].engine.forks_held().len()), (Some("by who stayed"), 0));
}

// spec/actors.md §7 Seeds, spec/keys.md §10: node 1, an admin, replaced F's keys, and node 3 wrote by them for a while. Then node 1 is out, and
// its set put out: its read key is handed to nobody, but what node 3 wrote is spoken for, and one let in later reads it
#[test]
fn what_was_written_beside_a_set_put_out_is_read_later() {
    let mut w = World::new(7);
    w.make(0, "A", "#0", &[1, 3, 6]);
    [("#1", Admin), ("#3", Write), ("#4", Write), ("#5", Write)].into_iter().for_each(|(n, r)| w.grants(0, "A", n, r));
    w.tell();
    w.actor(0, "F", "A");
    w.make(2, "T", "#2", &[0, 1, 3, 6]);
    w.tell();
    w.grants(2, "T", "F", Write);
    w.tell();
    w.revokes(0, "A", "#5").unwrap();
    w.revokes(1, "A", "#4").unwrap();
    w.away = [0, 6].into();
    w.tell();
    let week = w.writes(3, "T", "a week").unwrap();
    w.tell();
    w.away = [1, 6].into();
    w.sync(0);
    w.revokes(0, "A", "#1").unwrap();
    w.tell();
    let last = w.successions(0, "F").pop().unwrap();
    assert_eq!((last.body.names.len(), last.body.puts_out.len()), (2, 1), "it puts out node 1's");
    w.grants(0, "A", "#6", Read);
    w.away = [1].into();
    w.tell();
    for x in ["A", "T"].map(|x| w.is(x)) {
        w.nodes[6].engine.hold(osis_base::Strong(x)).unwrap();
    }
    w.tell();
    // (T has no actor: its next write makes the key that hands the past on)
    w.writes(0, "T", "after").unwrap();
    w.tell();
    for i in [0, 2, 3, 6] {
        assert_eq!((w.reads(i, "T").as_deref(), w.opens(i, &week)), (Some("after"), true), "node {i}");
    }
    let put = last.body.puts_out[0];
    let read = w.successions(0, "F").iter().find(|s| s.id() == put).and_then(|s| if let osis_base::Gives::Admin(k) = &s.body.gives { Some(k.at(Read).id()) } else { None }).unwrap();
    assert!(!w.ear.secrets(w.nodes[6].engine.identity().key()).iter().any(|s| s.id() == read), "its read key is no part of what is handed on");
}
