//! What a hostile party gets of an honest node (spec/sync-opens.md, Properties). It plays by the same engine, told
//! what it lies about.

use crate::harness::bent::{hold, make};
use crate::harness::{World, grant};
use osis_base::{Ak, Role, Tid, Value};
use osis_crdt::{Op, PathOp};
use osis_engine::Mutation;
use osis_engine::flows::Lowering;
use osis_schema::core_types as ct;

/// Whether a change inside `m`, made and later undone by node `by`, comes to each of `at`.
fn hears(w: &mut World, by: usize, m: Tid, at: &[usize]) -> Vec<bool> {
    let x = make(w, by, true);
    let on = w.write(by, |e| e.grant(&m, x, &grant(Role::Write))).unwrap().commits[0];
    // while it stands, M's holders follow its log
    w.run();
    w.write(by, |e| e.lower(&m, &Lowering { actor: x.into(), new: None, retain: None })).unwrap();
    w.run();
    at.iter().map(|i| w.engine(*i).header(&on).is_some()).collect()
}

// spec/sync-judgement.md Who is shown whom: Bob (node 1) writes T and U through the team M; Carol (node 2) reads T
// alone. She is shown his grant on M once he writes T, not by what he writes on U. Dan (node 3), who keeps T in a blind
// store, the same. Till then nothing either holds names his account, though M's keys are boxed for it.
#[test]
fn a_member_is_shown_where_it_acts() {
    let mut w = World::new(0);
    w.cap = crate::harness::RULE_CAP * 5;
    for _ in 0..4 {
        w.add_node();
    }
    w.run();
    for (i, j) in (0..4).flat_map(|i| (0..4).map(move |j| (i, j))).filter(|(i, j)| i != j) {
        w.discover(i, j);
    }
    w.run();
    let m = make(&mut w, 0, true);
    let alice = w.node(0).account.unwrap();
    let [t, u] = [0, 1].map(|_| {
        w.write(0, |e| {
            let mut b = Mutation::new();
            let t = e.new_thing(&mut b, m);
            b.set(t, &Ak::new("x:v.0").unwrap(), &Value::Str("v".into())).unwrap();
            b.op(alice, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t)) }).unwrap();
            e.commit(b).unwrap();
            t
        })
    });
    let [bob, carol, dan] = [1, 2, 3].map(|i| w.node(i).account.unwrap());
    w.told(0, m, bob, &grant(Role::Write)).unwrap();
    w.told(0, t, carol, &grant(Role::Read)).unwrap();
    w.told(0, t, dan, &grant(Role::Sync)).unwrap();
    w.run();
    for (i, x) in [(1, m), (1, t), (1, u), (2, t), (3, t)] {
        hold(&mut w, i, x);
    }
    w.run();
    let knows = |w: &mut World, i: usize| w.engine(i).core.ix.held.actors_of(&m).any(|a| *a == osis_base::Actor::Thing(bob));
    let writes = |w: &mut World, x: Tid, v: &str| {
        w.write(1, |e| {
            let mut b = Mutation::new();
            b.set(x, &Ak::new("x:v.0").unwrap(), &Value::Str(v.into())).unwrap();
            e.commit(b).unwrap().unwrap()
        })
    };
    assert!(w.engine(1).closure_reads(&t) && w.engine(1).closure_reads(&u));
    writes(&mut w, u, "on U");
    w.run();
    assert_eq!([2, 3].map(|i| knows(&mut w, i)), [false; 2], "what he writes on U");
    for (i, named) in [(0, true), (2, false), (3, false)] {
        let e = w.engine(i);
        let packs: Vec<_> = e.commit_ids().into_iter().filter_map(|c| e.package(&c).unwrap()).collect();
        assert_eq!(packs.iter().any(|p| p.bytes.windows(15).any(|x| x == bob.as_bytes())), named, "node {i}");
        assert!(i == 0 || e.core.created(&bob).is_none());
    }
    // so that nobody but him stamps it for Dan
    w.power_off(0);
    let body = writes(&mut w, t, "on T");
    w.run();
    assert_eq!([2, 3].map(|i| knows(&mut w, i)), [true; 2], "what he writes on T");
    assert_eq!(w.engine(2).get(&t, &Ak::new("x:v.0").unwrap()).unwrap(), Some(Value::Str("on T".into())));
    let s = osis_engine::sync::Unit::kept(t);
    let blobs = w.engine(1).commit_blobs(&body).unwrap();
    assert!(blobs.iter().any(|b| w.store(3).entry(&s, b).unwrap().is_some()), "Dan takes it on Bob's stamp");
}

// spec/sync-store.md §4 Judged: a store takes a stamp only where its path gives write by the roles it holds now. Bob
// (node 1) writes T through M while Dan (node 3), who keeps T in a blind store, is away; Carol (node 2), a reader, takes
// it from him alone, with his stamp. Alice (node 0) has it from him too, removes him from M, tells Dan and leaves.
// Carol, meeting nobody else, passes Bob's write on to Dan as it came, with the removal: Dan refuses the stamp, though
// the write stands. (A writer holding the write, as Alice was, would stamp it again for Dan.)
#[test]
fn a_store_refuses_the_stamp_of_one_removed() {
    let mut w = World::new(0);
    w.cap = crate::harness::RULE_CAP * 5;
    w.expect_lost(1);
    for _ in 0..4 {
        w.add_node();
    }
    w.run();
    let m = make(&mut w, 0, true);
    let t = make(&mut w, 0, false);
    let [bob, carol, dan] = [1, 2, 3].map(|i| w.node(i).account.unwrap());
    w.told(0, m, bob, &grant(Role::Write)).unwrap();
    w.grants(0, t, m, &grant(Role::Write)).unwrap();
    w.told(0, t, carol, &grant(Role::Read)).unwrap();
    w.told(0, t, dan, &grant(Role::Sync)).unwrap();
    w.run();
    for (i, x) in [(1, m), (1, t), (2, t), (3, t)] {
        hold(&mut w, i, x);
    }
    w.run();
    // each meets every other once it holds what they share
    for (i, j) in (0..4).flat_map(|i| (0..4).map(move |j| (i, j))).filter(|(i, j)| i != j) {
        w.discover(i, j);
    }
    w.run();
    for (i, j) in [(0, 2), (0, 3), (1, 3), (2, 3)] {
        w.partition(i, j);
    }
    w.run();
    let ak = Ak::new("x:v.0").unwrap();
    let body = w.write(1, |e| {
        let mut b = Mutation::new();
        b.set(t, &ak, &Value::Str("before".into())).unwrap();
        e.commit(b).unwrap().unwrap()
    });
    let by = w.engine(1).signs_as(&t).unwrap().by;
    w.run();
    w.partition(1, 2);
    w.write(0, |e| e.lower(&m, &Lowering { actor: bob.into(), new: None, retain: None })).unwrap();
    w.rejoin(0, 3);
    w.advance(60_000);
    assert!(!w.engine(3).stamps(&t, &by), "Dan knows the removal");
    w.power_off(0);
    w.rejoin(2, 3);
    w.advance(60_000);
    assert_eq!(w.engine(2).get(&t, &ak).unwrap(), Some(Value::Str("before".into())), "made while he wrote");
    let s = osis_engine::sync::Unit::kept(t);
    let blobs = w.engine(2).commit_blobs(&body).unwrap();
    assert!(blobs.iter().any(|b| w.store(2).entry(&s, b).unwrap().and_then(|e| e.stamp).is_some_and(|st| st.by == by)), "Carol shows it with Bob's stamp alone");
    assert!(!blobs.iter().any(|b| w.store(3).entry(&s, b).unwrap().is_some()), "Dan takes no stamp of Bob's");
}

/// X (node 0) made M, which A, C and T's admin D are in or grant: nodes 1 (A) and 2 (C) have M; node 3 (D) made T,
/// read by M, and node 4 reads T by a grant of its own. A and C hold T.
fn through_m() -> (World, Tid, Tid) {
    let mut w = World::new(0);
    w.cap = crate::harness::RULE_CAP * 5;
    for _ in 0..5 {
        w.add_node();
    }
    w.run();
    for (i, j) in (0..5).flat_map(|i| (0..5).map(move |j| (i, j))).filter(|(i, j)| i != j) {
        w.discover(i, j);
    }
    w.run();
    let (m, t) = (make(&mut w, 0, true), make(&mut w, 3, false));
    for (i, role) in [(1, Role::Read), (2, Role::Admin)] {
        let to = w.node(i).account.unwrap();
        w.told(0, m, to, &grant(role)).unwrap();
        w.run();
        hold(&mut w, i, m);
        w.run();
    }
    w.grants(3, t, m, &grant(Role::Read)).unwrap();
    let to = w.node(4).account.unwrap();
    w.told(3, t, to, &grant(Role::Read)).unwrap();
    w.run();
    let link = w.locator(3, t).unwrap();
    for i in [1, 2] {
        w.redeem_any(i, &link);
        w.run();
        hold(&mut w, i, t);
        w.run();
    }
    (w, m, t)
}

/// Cuts every pair but those of `keep`.
fn only(w: &mut World, keep: &[(usize, usize)]) {
    for (i, j) in (0..5).flat_map(|i| (i + 1..5).map(move |j| (i, j))).filter(|p| !keep.contains(p)) {
        w.partition(i, j);
    }
}

// §2 Logs: a log goes on from follower to follower, each judging for itself: 4 meets only 3, which meets only 1, a
// plain reader of M.
#[test]
fn a_log_goes_on_from_follower_to_follower() {
    let (mut w, m, _) = through_m();
    only(&mut w, &[(0, 1), (1, 3), (3, 4)]);
    w.run();
    assert_eq!(hears(&mut w, 0, m, &[3, 4]), [true; 2]);
    assert!(w.engine(4).follows_log(&m));
}

/// `World::told` by node `i` on `t` of node `j`'s account.
pub(super) fn gives(w: &mut World, i: usize, t: Tid, j: usize, role: Role) {
    let a = w.node(j).account.unwrap();
    w.told(i, t, a, &grant(role)).unwrap();
}

// spec/sync-judgement.md §2 Evidence: X reads M, M reads N and N reads X. 1 writes X and holds neither other; 2 has X by
// M alone. 1 comes to hold the grants of the ring, whichever comes first, and rests.
#[test]
fn a_ring_is_read_by_who_holds_one_of_it() {
    let mut w = World::new(0);
    w.cap = crate::harness::WIDE_CAP;
    for _ in 0..3 {
        w.add_node();
    }
    w.run();
    for (i, j) in (0..3).flat_map(|i| (0..3).map(move |j| (i, j))).filter(|(i, j)| i != j) {
        w.discover(i, j);
    }
    w.run();
    let [x, m, n] = [0; 3].map(|_| make(&mut w, 0, true));
    w.run();
    for (on, to) in [(m, x), (n, m), (x, n)] {
        w.told(0, on, to, &grant(Role::Read)).unwrap();
    }
    gives(&mut w, 0, x, 1, Role::Write);
    gives(&mut w, 0, m, 2, Role::Read);
    w.run();
    hold(&mut w, 2, m);
    w.run();
    hold(&mut w, 2, x);
    hold(&mut w, 1, x);
    w.run();
    for (on, to) in [(m, x), (n, m)] {
        assert!(!w.engine(1).closure_holds(&on));
        assert!(w.engine(1).core.ix.held.actors_of(&on).any(|a| *a == osis_base::Actor::Thing(to)), "{to:?} on {on:?} of {:?}", [x, m, n]);
        assert!(w.engine(1).pending().is_empty());
    }
}

/// Mallory (node 1) writes T, and was in X once; X has since been given the team M, which T is read by, or has not
/// (`there`). She signs a grant on T along [X, M], and a rotation that names it. Nodes 2 and 4 read and write T, and 3
/// keeps it in a blind store; none holds X or M. T, X, M, the grant and the rotation.
fn guesses(there: bool) -> (World, [Tid; 3], [osis_base::CommitId; 2]) {
    let mut w = World::new(0);
    w.cap = crate::harness::WIDE_CAP;
    w.expect_lost(1);
    for _ in 0..5 {
        w.add_node();
    }
    w.run();
    for (i, j) in (0..5).flat_map(|i| (0..5).map(move |j| (i, j))).filter(|(i, j)| i != j) {
        w.discover(i, j);
    }
    w.run();
    let [x, m] = [0; 2].map(|_| make(&mut w, 0, true));
    let t = make(&mut w, 0, false);
    w.run();
    let mallory = w.node(1).account.unwrap();
    gives(&mut w, 0, x, 1, Role::Write);
    for (j, role) in [(1, Role::Write), (2, Role::Read), (3, Role::Sync), (4, Role::Write)] {
        gives(&mut w, 0, t, j, role);
    }
    w.told(0, t, m, &grant(Role::Write)).unwrap();
    w.run();
    (1..5).for_each(|i| hold(&mut w, i, t));
    w.run();
    w.write(0, |e| e.lower(&x, &Lowering { actor: mallory.into(), new: None, retain: None })).unwrap();
    if there {
        w.told(0, m, x, &grant(Role::Write)).unwrap();
    }
    w.run();
    let path = osis_commit::Path { purge: 0, things: vec![mallory, x, m], direct: 0 };
    let by = w.node(1).account.map(|_| w.engine(1).tid()).unwrap();
    w.ears.log.hostile.insert(by);
    let writer = w.node(4).account.unwrap();
    let states = w.write(1, |e| e.grant_along(&t, writer.into(), &grant(Role::Admin), path)).unwrap().unwrap();
    let before: std::collections::BTreeSet<_> = w.engine(1).commit_ids().into_iter().collect();
    w.write(1, |e| e.rotate_naming(&t, states)).unwrap();
    let rotates = w.engine(1).commit_ids().into_iter().find(|c| !before.contains(c)).unwrap();
    w.run();
    (w, [t, x, m], [states, rotates])
}

// spec/commits.md §4 Unjudgeable: whether X has a role on M shows neither by what pends, nor in what anyone holds of T
// or of M's log. The grant is each reader's, writer's and store's as its header, and the rotation goes on.
#[test]
fn a_guessed_path_tells_nothing() {
    let told = [true, false].map(|there| {
        let (mut w, [t, x, m], commits) = guesses(there);
        assert_eq!(w.engine(0).core.ix.held.actors_of(&m).any(|a| *a == osis_base::Actor::Thing(x)), there);
        // nor by what one who knows shows
        let shown = w.engine(0).shown(Some(&t), &commits.into(), &Default::default()).unwrap();
        let on = |c: &Value| osis_commit::CommitBlob::decode(&osis_base::encode(c)).unwrap().header.aspects[0].tid;
        assert!(shown.commits.len() > 1 && shown.commits.iter().all(|c| on(c) != x) && shown.records.iter().all(|r| r.tid() != x));
        (1..5).map(|i| {
            let e = w.engine(i);
            assert!(commits.iter().all(|c| e.gives(c) && !e.pends(c)) && e.pending().is_empty(), "node {i}");
            // T reaches M, so its holders follow M's log, which shows no grant of X's; Mallory keeps the grant on X her
            // roles came by, and X's record with it
            assert!(!e.core.ix.held.actors_of(&m).any(|a| *a == osis_base::Actor::Thing(x)) && (i == 1 || e.core.created(&x).is_none()), "node {i}");
            let c = e.package(&commits[0]).unwrap().map(|p| osis_commit::CommitBlob::decode(&p.bytes).unwrap().parts.len());
            (c, e.core.on_thing(&t).count())
        }).collect::<Vec<_>>()
    });
    for (i, (a, b)) in told[0].iter().zip(&told[1]).enumerate() {
        assert_eq!(a, b, "node {}", i + 1);
        assert_eq!(a.0, Some(usize::from(i == 0)), "its header alone, but at who signed it");
    }
}

// spec/sync-judgement.md Who is shown whom: Bob (node 1) has A by the team M. Rob (node 2) was in M, and reads T, which
// Carol (node 3) has by A: he is served A's log, and no name nor log of M, whatever he asks for: A's log shows no grant
// of M, nobody having signed a role commit of A through it.
#[test]
fn who_is_in_an_actor_is_not_named_above_it() {
    let mut w = World::new(0);
    w.cap = crate::harness::WIDE_CAP;
    w.expect_lost(2);
    for _ in 0..4 {
        w.add_node();
    }
    w.run();
    for (i, j) in (0..4).flat_map(|i| (0..4).map(move |j| (i, j))).filter(|(i, j)| i != j) {
        w.discover(i, j);
    }
    w.run();
    let [m, a] = [0; 2].map(|_| make(&mut w, 0, true));
    let t = make(&mut w, 0, false);
    w.run();
    gives(&mut w, 0, m, 1, Role::Read);
    gives(&mut w, 0, m, 2, Role::Read);
    gives(&mut w, 0, a, 3, Role::Write);
    w.told(0, a, m, &grant(Role::Read)).unwrap();
    w.told(0, t, a, &grant(Role::Write)).unwrap();
    gives(&mut w, 0, t, 2, Role::Read);
    w.run();
    for (i, x) in [(1, m), (1, a), (2, t), (3, a), (3, t)] {
        hold(&mut w, i, x);
    }
    w.run();
    let rob = w.node(2).account.unwrap();
    w.write(0, |e| e.lower(&m, &Lowering { actor: rob.into(), new: None, retain: None })).unwrap();
    w.run();
    let knows = crate::harness::lies::Knows { things: vec![m, a, t], ..Default::default() };
    w.lies(2, &[crate::harness::lies::Lie::Names(osis_proto::SourceClass::Follower), crate::harness::lies::Lie::Asks]);
    w.learns(2, knows);
    assert_eq!(hears(&mut w, 0, m, &[2]), [false]);
    for (i, names) in [(0, true), (1, false), (3, true)] {
        let named = [a, m].map(|x| w.net.named(i, 2).contains(&osis_engine::sync::Unit::log(x).name()));
        assert_eq!(named, [names, false], "by node {i}");
    }
}

// spec/sync-judgement.md Who is shown whom, spec/sync-opens.md §2 Key proof: Mia (node 1) is in the team M, which Alice
// (node 0) made, and holds D through it alone. Eve (node 2) made D and granted M a role there: she follows M as anyone who
// knows its tid may, and learns nothing of who is in it. Rob (node 3) reads D and Sam (node 4) keeps it in a blind
// store. Mia never writes D: she is served it as M, by her key proof, and none of them holds or is sent anything naming
// her.
#[test]
fn a_member_that_signs_nothing_is_shown_to_nobody() {
    let mut w = World::new(0);
    w.cap = crate::harness::RULE_CAP * 5;
    for _ in 0..5 {
        w.add_node();
    }
    w.run();
    for (i, j) in (0..5).flat_map(|i| (0..5).map(move |j| (i, j))).filter(|(i, j)| i != j) {
        w.discover(i, j);
    }
    w.run();
    let (m, d) = (make(&mut w, 0, true), make(&mut w, 2, false));
    let mia = w.node(1).account.unwrap();
    w.told(0, m, mia, &grant(Role::Read)).unwrap();
    w.grants(2, d, m, &grant(Role::Read)).unwrap();
    for (i, role) in [(3, Role::Read), (4, Role::Sync)] {
        let to = w.node(i).account.unwrap();
        w.told(2, d, to, &grant(role)).unwrap();
    }
    w.run();
    for i in [1, 3, 4] {
        hold(&mut w, i, d);
    }
    w.run();
    let v = crate::harness::history::value_ak();
    assert_eq!(w.engine(1).get(&d, &v).unwrap(), Some(Value::Str("v".into())), "Mia reads D by M");
    for i in [2, 3, 4] {
        let e = w.engine(i);
        assert!(e.follows_log(&m), "node {i} follows M");
        assert!(!e.core.ix.held.actors_of(&m).any(|a| *a == osis_base::Actor::Thing(mia)) && e.core.created(&mia).is_none(), "node {i} holds Mia's grant");
        let packs: Vec<_> = e.commit_ids().into_iter().filter_map(|c| e.package(&c).unwrap()).collect();
        assert!(!packs.iter().any(|p| p.bytes.windows(15).any(|x| x == mia.as_bytes())), "node {i} holds a commit naming Mia");
    }
    // M's log, as its holders serve it, shows her grant as its header alone, and no entry any of them was given
    // carries its part
    let e0 = w.engine(0);
    let grant_of_mia = e0.commit_ids().into_iter().find(|c| e0.core.ix.held.grant_commit(c).is_some_and(|r| r.ops.iter().any(|o| o.actor == osis_base::Actor::Thing(mia)))).unwrap();
    let roles = w.engine(0).header(&grant_of_mia).unwrap().aspects.iter().position(|a| a.ak.as_str() == "roles.0").unwrap();
    for i in [0, 1] {
        assert!(w.engine(i).log_parts(&m, &grant_of_mia).is_none_or(|p| !p.contains(&roles)), "node {i}'s log of M shows Mia's grant");
    }
    for i in [2, 3, 4] {
        for u in w.store(i).held_ids().unwrap() {
            for e in w.store(i).entries(&u).unwrap() {
                let row = w.engine(i).core.ix.blob_parts.get(&e.blob).cloned();
                let carries = row.is_some_and(|r| r.commit == grant_of_mia && (r.parts.contains(&roles) || r.grants.contains(&osis_base::Actor::Thing(mia))));
                assert!(!carries, "node {i} was sent Mia's grant under {u:?}");
            }
        }
    }
}
