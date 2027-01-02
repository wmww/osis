//! A third round of attacks on actors by who was once let in (see `attack`): what people behind an actor take of its keys from what others
//! say of them, and ends that nobody replaces. Each test says what should hold.

use crate::attack::*;
use crate::common::world::World;
use crate::common::take;
use osis_base::{ActingKeyId, Gives, ActingKeySet, Role, SuccessionId, Ts, Value};
use osis_commit::Record;
use osis_schema::Codec as _;
use osis_schema::core_types as ct;
use std::collections::BTreeMap;
use std::sync::Arc;

use Role::*;

const LEVELS: [Role; 3] = [Admin, Write, Read];

/// Node 1, Mallory, was never behind A, whose actor is F, of nodes 0 and 3. It has a thing B with an actor of its own, which F reads. T, of
/// node 2, is written by F.
fn stranger() -> World {
    let mut w = World::new(5);
    w.make(0, "A", "#0", &[3, 4]);
    w.grants(0, "A", "#3", Admin);
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(2, "T", "#2", &[0, 1, 3, 4]);
    w.grants(2, "T", "F", Write);
    w.make(1, "B", "#1", &[0, 3]);
    w.actor(1, "G", "B");
    w.tell();
    w.grants(1, "B", "F", Read);
    w.tell();
    assert_eq!(w.role(0, "B"), Some(Read), "control");
    w
}

/// F's current keys, admin, write and read, as node `i` has them.
fn keys(w: &World, i: usize) -> [ActingKeyId; 3] {
    let k = w.nodes[i].engine.core.perm().keys(&w.who("F")).actors().ends(&w.who("F"), false)[0].1;
    [k.admin.unwrap(), k.write, k.read]
}

/// Seals that say F's keys `of` were sealed to `to`, whose keys are `at`; the sealed bytes open to nobody.
fn claims(w: &World, of: &[ActingKeyId], to: osis_base::ActorId, at: ActingKeyId) -> ct::Seeds {
    let f = w.who("F");
    ct::Seeds { seals: of.iter().map(|k| (ct::SeedId { of: f, key: *k, to }, ct::SeedSeal { keys: [at].into(), sealed: Value::bytes(&[0; 32]) })).collect(), earlier: BTreeMap::new() }
}

/// Mallory writes `seeds` on its own thing B, and shows that to nodes `to`.
fn says_on_b(w: &mut World, m: &mut Forger, seeds: &ct::Seeds, to: &[usize]) {
    let b = w.is("B");
    let (id, k) = w.ear.hiding(w.nodes[1].engine.identity().key(), &b).pop().unwrap();
    let mut rng = osis_crypto::SeededRng::from_u64(5);
    let sealed = osis_crypto::seal_hidden(&b, "seeds.0", &id, &k, &seeds.to_value().to_bytes(), &mut rng).unwrap();
    let me = w.who("#1");
    let by = m.first(me, Admin).unwrap();
    let p = m.role(&by, now(w), &[(b, "seeds.0", ct::Hidden::from([(id, sealed)]).to_value())], |_| ());
    show(w, to, &p);
    assert!(to.iter().all(|i| w.nodes[*i].engine.header(&p.id).is_some()), "control: it is taken");
}

// spec/actors.md §7: a seal of a seed counts only from an actor with the role of that seed's level on A. Mallory, never let into A, says on
// its own thing that F's keys are sealed to it. Nobody behind F replaces them for that
#[test]
fn a_strangers_word_of_seals_replaces_no_keys() {
    let mut w = stranger();
    let was = keys(&w, 0);
    let mut m = Forger::of(&w, 1);
    let mut n = vec![];
    for _ in 0..3 {
        let to = w.who("#1");
        let at = w.nodes[1].engine.identity().key().id();
        let s = claims(&w, &keys(&w, 1), to, at);
        says_on_b(&mut w, &mut m, &s, &[0, 3]);
        w.tell();
        n.push(w.successions(2, "F").len());
    }
    assert_eq!((n, keys(&w, 0)), (vec![0; 3], was), "how often F's keys were replaced");
}

// spec/actors.md §7: node 1, a writer behind F, says on A that F's keys are sealed to a stranger. That is believed of the keys it may give away, those
// for write and read, and not of the one for admin
#[test]
fn a_writer_says_nothing_of_the_admin_keys_seals() {
    let mut w = account(Write, Write);
    let (f, a) = (w.who("F"), w.is("A"));
    let [admin, write, read] = keys(&w, 0);
    let to = w.who("#2");
    let at = w.nodes[2].engine.identity().key().id();
    let mut m = Forger::of(&w, 1);
    let me = w.who("#1");
    let by = m.first(me, Admin).unwrap();
    let (id, k) = w.ear.hiding(w.nodes[1].engine.identity().key(), &a).pop().unwrap();
    let said = claims(&w, &[admin, write, read], to, at);
    let sealed = osis_crypto::seal_hidden(&a, "seeds.0", &id, &k, &said.to_value().to_bytes(), &mut osis_crypto::SeededRng::from_u64(5)).unwrap();
    let p = m.role(&by, now(&w), &[(a, "seeds.0", ct::Hidden::from([(id, sealed)]).to_value())], |_| ());
    // (node 4 may replace nothing for it)
    show(&mut w, &[4], &p);
    let seals = w.nodes[4].engine.seed_seals(&f);
    let has = |k: ActingKeyId| seals.get(&k).is_some_and(|s| s.iter().any(|x| x.0 == to));
    assert_eq!([admin, write, read].map(has), [false, true, true]);
}

/// Node 1, Mallory, was a reader of A and is revoked; F reads its thing B. With `lies` it says there that the own keys of nodes 0, 3 and 4 are
/// sealed to F's, so that whoever has F's old keys would have theirs. Then node 0 revokes node 2 from A, or (`none`) nobody does anything
/// but Mallory, who says that F's keys are sealed to it. With `gone` node 0's device is lost after that, and node 3 revokes it. Whether nodes 0, 3, 4 write T then as F, and read what node 2 writes.
fn left_out(lies: bool, revokes: bool, gone: bool) -> [[bool; 2]; 3] {
    let mut w = World::new(5);
    w.make(0, "A", "#0", &[1, 2, 3, 4]);
    w.grants(0, "A", "#3", Admin);
    w.grants(0, "A", "#4", Write);
    w.grants(0, "A", "#1", Read);
    w.grants(0, "A", "#2", Read);
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(2, "T", "#2", &[0, 1, 3, 4]);
    w.grants(2, "T", "F", Write);
    w.make(1, "B", "#1", &[0, 3, 4]);
    w.actor(1, "G", "B");
    w.tell();
    w.grants(1, "B", "F", Read);
    w.tell();
    w.revokes(0, "A", "#1").unwrap();
    w.tell();
    w.tell();
    let mut m = Forger::of(&w, 1);
    if lies {
        let f = w.who("F");
        let old = LEVELS.map(|l| m.actors[&f].keys.at(l).id());
        let mut s = ct::Seeds::default();
        for i in [0, 3, 4] {
            let of = w.who(&format!("#{i}"));
            let key = w.nodes[i].engine.identity().key().id();
            s.seals.insert(ct::SeedId { of, key, to: f }, ct::SeedSeal { keys: old.into(), sealed: Value::bytes(&[0; 32]) });
        }
        says_on_b(&mut w, &mut m, &s, &[0, 3, 4]);
        w.tell();
    }
    if revokes {
        w.revokes(0, "A", "#2").unwrap();
    } else {
        let s = claims(&w, &keys(&w, 2), w.who("#1"), w.nodes[1].engine.identity().key().id());
        says_on_b(&mut w, &mut m, &s, &[0, 3, 4]);
    }
    w.away = [1].into();
    w.tell();
    w.tell();
    if gone {
        // (node 0's device is lost)
        w.away.insert(0);
        w.tell();
        w.revokes(3, "A", "#0").unwrap();
        w.tell();
    }
    [0, 3, 4].map(|i| {
        let ok = w.writes(i, "T", &format!("by {i}")).is_ok();
        w.tell();
        let wrote = ok && w.reads(2, "T") == Some(format!("by {i}"));
        w.writes(2, "T", &format!("for {i}")).unwrap();
        w.tell();
        [wrote, w.reads(i, "T") == Some(format!("for {i}"))]
    })
}

// spec/actors.md §7, Left out: whether an actor's key leads back to one of F's is said by the thing behind that actor, and by nobody else.
// Mallory, once a reader, keeps nobody of A from the new keys of A's actor
#[test]
fn one_revoked_has_nobody_left_out_of_new_keys() {
    for revokes in [true, false] {
        assert_eq!([false, true].map(|lies| left_out(lies, revokes, false)), [[[true; 2]; 3]; 2], "nodes 0, 3, 4 write as F and read what is written, first with no lie; an honest revoke: {revokes}");
    }
}

/// Node 1, once an admin of A and revoked, makes a rival of F's keys by the first ones, three times. What each tells, sealed under a key of A it
/// had, with `lies` says that the keys F goes by are sealed to it. How many successions of F there are at node 2 after each, but for those rivals.
fn told_lies(lies: bool) -> Vec<usize> {
    let mut w = account(Admin, Write);
    w.revokes(0, "A", "#1").unwrap();
    w.away = [1].into();
    w.tell();
    let mut m = Forger::of(&w, 1);
    let (f, a) = (w.who("F"), w.is("A"));
    let by = m.first(f, Admin).unwrap();
    let me = m.first(w.who("#1"), Admin).unwrap();
    let key = osis_crypto::DataKey::new(w.ear.hiding(w.nodes[1].engine.identity().key(), &a).pop().unwrap().1);
    let mut rng = osis_crypto::SeededRng::from_u64(6);
    (1..4).map(|n| {
        let mut told = ct::SuccessionTold::default();
        if lies {
            told.seeds = claims(&w, &keys(&w, 2), w.who("#1"), w.nodes[1].engine.identity().key().id());
        }
        let tell = osis_commit::Tell { key: &key, by: &me, behind: &[], told: &told };
        let gives = Gives::Admin(ActingKeySet { admin: m.fresh().key().clone(), write: None, read: None });
        let ts = Ts::make(osis_base::Time(now(&w)), 0).unwrap();
        let (s, sealed) = osis_commit::SignedSuccession::make(&by, [SuccessionId::first(&f)], [], gives, ts, Some(tell), &mut rng).unwrap();
        let s = Arc::new(s);
        show(&mut w, &[0, 2, 3, 4], &s);
        for i in [0, 3, 4] {
            take(&mut w.nodes[i], &Record::Told(s.id(), sealed.clone().unwrap()));
            w.nodes[i].engine.tick().unwrap();
        }
        w.tell();
        w.successions(2, "F").len() - n
    }).collect()
}

// The same, node 0's device being lost afterwards: F's keys are not lost with it
#[test]
fn one_revoked_loses_nobody_the_actors_keys() {
    assert_eq!([false, true].map(|lies| left_out(lies, false, true)[1..].to_vec()), [vec![[true; 2]; 2], vec![[true; 2]; 2]], "nodes 3, 4 write as F and read, first with no lie");
}

// spec/actors.md §7: the same of what a succession tells, by a key long replaced
#[test]
fn what_a_replaced_key_tells_of_seals_replaces_no_keys() {
    let [good, bad] = [false, true].map(told_lies);
    assert_eq!(bad, good, "how many honest successions, without a lie and with one");
}

// spec/actors.md §7; whoever holds a seed adds the seals: node 1, once an admin of A and revoked, makes a rival of F's keys that gives the honest
// ones again, and tells of a cause that nobody ever wrote. Who is let into A after that acts as F all the same
#[test]
fn a_cause_that_is_none_keeps_nobody_out() {
    let mut out = vec![];
    for lies in [false, true] {
        let mut w = account(Admin, Write);
        w.revokes(0, "A", "#1").unwrap();
        w.away = [1].into();
        w.tell();
        let m = Forger::of(&w, 1);
        let (f, a) = (w.who("F"), w.is("A"));
        let by = m.first(f, Admin).unwrap();
        let me = m.first(w.who("#1"), Admin).unwrap();
        let key = osis_crypto::DataKey::new(w.ear.hiding(w.nodes[1].engine.identity().key(), &a).pop().unwrap().1);
        let mut told = ct::SuccessionTold::default();
        if lies {
            told.lacking.insert(osis_base::CommitId([7; 32]));
            told.left_out.insert(w.who("#5"));
        }
        let given = w.successions(2, "F").pop().unwrap().body.gives.clone();
        assert!(matches!(given, Gives::Admin(_)), "control");
        let tell = osis_commit::Tell { key: &key, by: &me, behind: &[], told: &told };
        let ts = Ts::make(osis_base::Time(now(&w)), 0).unwrap();
        let (s, sealed) = osis_commit::SignedSuccession::make(&by, [SuccessionId::first(&f)], [], given, ts, Some(tell), &mut osis_crypto::SeededRng::from_u64(6)).unwrap();
        let s = Arc::new(s);
        show(&mut w, &[0, 2, 3, 4], &s);
        for i in [0, 3, 4] {
            take(&mut w.nodes[i], &Record::Told(s.id(), sealed.clone().unwrap()));
            w.nodes[i].engine.tick().unwrap();
        }
        w.tell();
        w.nodes[5].engine.hold(osis_base::Strong(a)).unwrap();
        w.grants(0, "A", "#5", Write);
        w.tell();
        w.tell();
        let ok = w.writes(5, "T", "by who was let in").is_ok();
        w.tell();
        out.push((ok, w.reads(2, "T"), w.successions(2, "F").len()));
    }
    assert!(out.iter().all(|x| x.0 && x.1.as_deref() == Some("by who was let in")), "without the lie, with it: {out:?}");
}

/// A's admins 0 and 3 revoke apart: node 0 Mallory (node 1, an admin), node 3 node 4; so F's keys are replaced twice, and node 3's are sealed to
/// Mallory. Node 2, T's admin, had node 3's first, and node 3 is `gone` for good. With `forks` Mallory made a revoke of node 0 before it heard of its
/// own, which node 0 hears after it. Then all go on. Whether node 2 takes a friend that Mallory lets into T as F, whether Mallory opens what node 2 writes,
/// and the forks of node 0 and 2.
fn honest_end(forks: bool, gone: bool) -> (bool, bool, [usize; 2]) {
    let mut w = account(Admin, Admin);
    let f = w.who("F");
    w.away = [0, 1, 4, 5].into();
    w.revokes(3, "A", "#4").unwrap();
    w.tell();
    w.away = [0, 2, 3, 4, 5].into();
    let of_a = w.is("A");
    let mut by = w.nodes[1].copy().unwrap();
    let had: std::collections::BTreeSet<_> = by.engine.commit_ids().into_iter().collect();
    by.engine.lower(&of_a, &osis_engine::flows::Lowering { actor: w.who("#0"), new: None, retain: None }).unwrap();
    let back: Vec<_> = by.engine.commit_ids().into_iter().filter(|c| !had.contains(c) && by.engine.header(c).unwrap().things().contains(&of_a)).collect();
    let back: Vec<_> = back.iter().map(|c| by.engine.package(c).unwrap().unwrap()).collect();
    w.tick();
    w.revokes(0, "A", "#1").unwrap();
    w.nodes[0].engine.tick().unwrap();
    if forks {
        back.iter().for_each(|p| show(&mut w, &[0], p));
    }
    w.away = if gone { [1, 3].into() } else { [1].into() };
    w.tell();
    w.tell();
    w.writes(0, "T", "by node 0").unwrap();
    w.tell();
    assert_eq!(w.reads(2, "T").as_deref(), Some("by node 0"), "control");
    let c = w.writes(2, "T", "for F").unwrap();
    w.tell();
    let opens = w.opens(1, &c);
    // Mallory lets a friend in as F, by whichever key it has of those node 2 goes by
    let mut m = Forger::of(&w, 1);
    let friend = w.nodes[5].engine.node_actor();
    let ends = w.nodes[2].engine.core.perm().keys(&f).actors().ends(&f, false);
    for by in ends.iter().filter_map(|e| m.by_key(f, e.1.admin?)).collect::<Vec<_>>() {
        let p = m.role(&by, now(&w), &[(w.is("T"), "roles.0", ct::Grants::from([(friend, crate::common::grant(Write))]).to_value())], |_| ());
        show(&mut w, &[2], &p);
    }
    w.tell();
    let has = w.nodes[2].engine.core.role_now(&friend, &w.is("T")).is_some();
    (has, opens, [0, 2].map(|i| w.nodes[i].engine.forks_held().len()))
}

// spec/actors.md §8: an honest end sealed to one since revoked is replaced, whatever that one made up on the thing behind the actor
#[test]
#[ignore = "a fault: an honest end that a made up fork behind the actor makes not surely due is left open for good (spec/actors.md §8)"]
fn an_end_open_to_one_revoked_is_replaced_beside_a_fork() {
    let all = [(false, true), (true, true), (true, false)].map(|(forks, gone)| honest_end(forks, gone));
    assert!(all.iter().all(|x| !x.0 && !x.1), "Mallory (lets a friend in as F at node 2, opens what node 2 writes): no fork; a fork; a fork, node 3 comes back: {all:?}");
}

/// Nobody hostile. Node 3, behind F, wrote text on T that reached node 2, T's admin, alone, and is then revoked from A. Node 0 had a text of its own on
/// another aspect there; node 5, an admin of T too, had that alone, hears of the new keys and says a word for it. Node 2 then hears from node 5 of the
/// new keys first, or of T first. What nodes 2 and 5 have of the text.
fn heard_by_one(keys_first: bool) -> [Option<String>; 2] {
    use osis_engine::sync::Unit;
    let mut w = account(Admin, Write);
    w.grants(2, "T", "#5", Admin);
    w.tell();
    let (t, f) = (w.is("T"), w.who("F"));
    let mut m = osis_engine::Mutation::new();
    m.op(t, &crate::common::TAGS, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Add(crate::common::s("by 0")) }).unwrap();
    w.nodes[0].engine.commit(m).unwrap();
    w.tick();
    w.serve(0, 5, &Unit::Thing(t));
    w.writes(3, "T", "by who is revoked later").unwrap();
    w.serve(3, 2, &Unit::Thing(t));
    assert_eq!(w.reads(2, "T").as_deref(), Some("by who is revoked later"), "control");
    w.tick();
    w.revokes(0, "A", "#3").unwrap();
    w.nodes[0].engine.tick().unwrap();
    w.away = [1, 3].into();
    w.serve(0, 5, &Unit::Keys(f));
    w.nodes[5].engine.tick().unwrap();
    for u in if keys_first { [Unit::Keys(f), Unit::Thing(t)] } else { [Unit::Thing(t), Unit::Keys(f)] } {
        w.serve(5, 2, &u);
        w.nodes[2].engine.tick().unwrap();
    }
    w.tell();
    w.tell();
    [w.reads(2, "T"), w.reads(5, "T")]
}

// spec/actors.md Properties, Had in time stays; §5.5: what an admin of T had in time stays, whichever unit it hears first
#[test]
fn what_one_alone_had_in_time_stays_whichever_unit_comes_first() {
    let all = [true, false].map(heard_by_one);
    assert!(all.iter().flatten().all(|x| x.as_deref() == Some("by who is revoked later")), "nodes 2 and 5, the keys first, the thing first: {all:?}");
}

type Has = (Option<Role>, Option<Role>, Option<String>, usize);

/// T, of node 0, gives the public `role`, with may-grant where `adds`; node 2 reads T. The public is revoked, node 2 having heard. Node 1, a stranger, had not:
/// it wrote; and as the public it signs, dated before the revoke and after, a friend's grant, and a word for all of that against the revoke. What nodes 0, 2,
/// and 3, let in after that, have of T: the friend's role, the public's, the text, whether they hold a fork; before the stranger shows it and after.
fn after_the_public(role: Role, adds: bool) -> [Vec<Has>; 2] {
    let mut w = World::new(5);
    w.make(0, "T", "#0", &[1, 2]);
    let t = w.is("T");
    w.grants(0, "T", "#2", Read);
    let g = ct::Grant { may_grant: adds, ..crate::common::grant(role) };
    w.nodes[0].engine.grant(&t, osis_base::ActorId::PUBLIC, &g).unwrap();
    w.writes(0, "T", "honest").unwrap();
    w.tell();
    let mut m = Forger::of(&w, 1);
    let by = osis_crypto::ActingSecrets::new(osis_base::ActorId::PUBLIC, [osis_crypto::public_key().clone()]).unwrap();
    let before = now(&w);
    w.tick();
    w.away = [1].into();
    let had: std::collections::BTreeSet<_> = w.nodes[1].engine.commit_ids().into_iter().collect();
    w.nodes[0].engine.lower(&t, &osis_engine::flows::Lowering { actor: osis_base::ActorId::PUBLIC, new: None, retain: None }).unwrap();
    let revoke = w.nodes[0].engine.commit_ids().into_iter().filter(|c| !had.contains(c)).filter(|c| w.nodes[0].engine.header(c).unwrap().list.is_some() || w.nodes[0].engine.header(c).unwrap().role.is_some()).collect::<Vec<_>>();
    w.tick();
    w.tell();
    let friend = w.who("#4");
    let mut made: Vec<crate::common::Package> = vec![];
    if role >= Write {
        let c = w.writes(1, "T", "by a stranger, late").unwrap();
        made.push(w.nodes[1].engine.package(&c).unwrap().unwrap());
    }
    for at in [before, now(&w)] {
        let p = m.role(&by, at, &[(t, "roles.0", ct::Grants::from([(friend, crate::common::grant(Read))]).to_value())], |_| ());
        made.push(p);
    }
    let mut names: Vec<_> = made.iter().map(|p| p.id).collect();
    names.sort();
    for at in [before + 1, now(&w)] {
        let word = m.role(&by, at, &[(t, "vouches.0", osis_base::Time(at).to_value())], |cb| {
            cb.list = Some(names.clone().into());
            cb.role.as_mut().unwrap().against = revoke.clone();
        });
        made.push(word);
    }
    let state = |w: &mut World, of: &[usize]| of.iter().map(|&i| (w.nodes[i].engine.core.role_now(&friend, &t), w.nodes[i].engine.core.role_now(&osis_base::ActorId::PUBLIC, &t), w.reads(i, "T"), w.nodes[i].engine.forks_held().len())).collect::<Vec<_>>();
    let was = state(&mut w, &[0, 2, 0]);
    // (at the stranger's own node, which has not heard, the grant counts where the public may add)
    show(&mut w, &[1], &made[usize::from(role >= Write)]);
    assert_eq!(w.nodes[1].engine.core.role_now(&friend, &t), adds.then_some(Read), "control");
    for p in &made {
        show(&mut w, &[0, 2], p);
    }
    w.tell();
    w.nodes[3].engine.hold(osis_base::Strong(t)).unwrap();
    w.grants(0, "T", "#3", Read);
    w.tell();
    w.tell();
    [was, state(&mut w, &[0, 2, 3])]
}

// spec/permissions.md §1.1: what an admin revokes of the public stays revoked where that was held first; below admin nobody new is led by it either
#[test]
fn nothing_by_the_public_counts_once_it_is_revoked() {
    for (role, adds) in [(Read, false), (Read, true), (Write, false), (Write, true), (Admin, true)] {
        let [was, is] = after_the_public(role, adds);
        let hold = if role == Admin { 2 } else { 3 };
        assert_eq!(is[..hold], was[..hold], "{role:?}, may-grant {adds}, nodes 0, 2 and one let in later");
    }
}

// notes/permissions.md, The public: whoever acts by its role signs as it, and nobody can tell who. Node 1 writes two things as the public in one run, and node
// 3 one of them. Whether what stands in the clear for readers says which texts are by one hand
#[test]
fn what_one_writes_as_the_public_is_not_known_for_one_hands() {
    let mut w = World::new(4);
    for t in ["T", "U"] {
        w.make(0, t, "#0", &[1, 2, 3]);
        let x = w.is(t);
        w.nodes[0].engine.grant(&x, osis_base::ActorId::PUBLIC, &crate::common::grant(Write)).unwrap();
        w.writes(0, t, "open").unwrap();
    }
    w.tell();
    let mut adds = |i: usize, t: &str, v: &str| {
        let mut m = osis_engine::Mutation::new();
        m.op(w.is(t), &crate::common::TAGS, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Add(crate::common::s(v)) }).unwrap();
        w.nodes[i].engine.commit(m).unwrap().unwrap()
    };
    let made = [adds(1, "T", "a"), adds(1, "T", "b"), adds(1, "U", "c"), adds(3, "T", "d")];
    w.tell();
    let head = |k: usize| w.nodes[2].engine.header(&made[k]).unwrap();
    assert!((0..4).all(|k| head(k).author() == osis_base::ActorId::PUBLIC), "control");
    // (in session form a nonce would stand on each, the same on all that one run of a node writes)
    assert!((0..4).all(|k| head(k).form == osis_commit::Form::Commit && head(k).inner_author.is_none()));
}
