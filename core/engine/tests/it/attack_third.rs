//! A third round of attacks on actors by who was once let in (see `attack`): what people behind an actor take of its keys from what others
//! say of them, and ends that nobody replaces. Each test says what should hold.

use crate::attack::*;
use crate::common::world::World;
use crate::common::take;
use osis_base::{ActorKeyId, Gives, LevelKeys, Role, SuccessionId, Ts, Value};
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
fn keys(w: &World, i: usize) -> [ActorKeyId; 3] {
    let k = w.nodes[i].engine.core.perm().keys(&w.who("F")).actors().ends(&w.who("F"), false)[0].1;
    [k.admin.unwrap(), k.write, k.read]
}

/// Seals that say F's keys `of` were sealed to `to`, whose keys are `at`; the sealed bytes open to nobody.
fn claims(w: &World, of: &[ActorKeyId], to: osis_base::ActorId, at: ActorKeyId) -> ct::Seeds {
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
#[ignore = "a fault: what any part or succession says of seals is taken for every actor (spec/actors.md §7)"]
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
#[ignore = "a fault: what any part or succession says of seals is taken for every actor (spec/actors.md §7)"]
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
    let key = osis_crypto::ReadKey::new(w.ear.hiding(w.nodes[1].engine.identity().key(), &a).pop().unwrap().1);
    let mut rng = osis_crypto::SeededRng::from_u64(6);
    (1..4).map(|n| {
        let mut told = ct::SuccessionTold::default();
        if lies {
            told.seeds = claims(&w, &keys(&w, 2), w.who("#1"), w.nodes[1].engine.identity().key().id());
        }
        let tell = osis_commit::Tell { key: &key, by: &me, behind: &[], told: &told };
        let gives = Gives::Whole(LevelKeys { admin: m.fresh().key().clone(), write: None, read: None });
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
#[ignore = "a fault: what any part or succession says of seals is taken for every actor (spec/actors.md §7)"]
fn one_revoked_loses_nobody_the_actors_keys() {
    assert_eq!([false, true].map(|lies| left_out(lies, false, true)[1..].to_vec()), [vec![[true; 2]; 2], vec![[true; 2]; 2]], "nodes 3, 4 write as F and read, first with no lie");
}

// spec/actors.md §7: the same of what a succession tells, by a key long replaced
#[test]
#[ignore = "a fault: what any part or succession says of seals is taken for every actor (spec/actors.md §7)"]
fn what_a_replaced_key_tells_of_seals_replaces_no_keys() {
    let [good, bad] = [false, true].map(told_lies);
    assert_eq!(bad, good, "how many honest successions, without a lie and with one");
}

// spec/actors.md §7; whoever holds a seed adds the seals: node 1, once an admin of A and revoked, makes a rival of F's keys that gives the honest
// ones again, and tells of a cause that nobody ever wrote. Who is let into A after that acts as F all the same
#[test]
#[ignore = "a fault: a made up cause told by a replaced key holds back every seal (spec/actors.md §7)"]
fn a_cause_that_is_none_keeps_nobody_out() {
    let mut out = vec![];
    for lies in [false, true] {
        let mut w = account(Admin, Write);
        w.revokes(0, "A", "#1").unwrap();
        w.away = [1].into();
        w.tell();
        let mut m = Forger::of(&w, 1);
        let (f, a) = (w.who("F"), w.is("A"));
        let by = m.first(f, Admin).unwrap();
        let me = m.first(w.who("#1"), Admin).unwrap();
        let key = osis_crypto::ReadKey::new(w.ear.hiding(w.nodes[1].engine.identity().key(), &a).pop().unwrap().1);
        let mut told = ct::SuccessionTold::default();
        if lies {
            told.lacking.insert(osis_base::CommitId([7; 32]));
        }
        let given = w.successions(2, "F").pop().unwrap().body.gives.clone();
        assert!(matches!(given, Gives::Whole(_)), "control");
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
