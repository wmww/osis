//! What a node writes to its disk (notes/sync-driver.md, The step: one step, one commit), counted and never
//! timed: each commit of its store file and each write of the file's root (`osis_store::Faults::writes`).

use crate::harness::{DiskFault, World, fixture_with};
use osis_base::{Role, Tid, Value};
use osis_blob::ShareLink;
use osis_engine::Mutation;
use std::collections::BTreeSet;

/// The most writes a step makes: its rows, the new root where it shreds, and the old rows gone.
const LANDING: u64 = 3;

/// Node 0 shares its profile by a link, having made `n` others; node 1 is new.
fn sharer(n: usize) -> (World, ShareLink) {
    fixture_with(&format!("writes sharer {n}"), || {
        let mut w = World::new(0);
        w.add_node();
        w.add_node();
        let p = w.node(0).account.unwrap().profile;
        let link = (0..=n).map(|_| w.make_link(0, p, Role::Read)).last().unwrap();
        w.run();
        (w, link)
    })
}

/// Node 1 redeems the link: its writes, and its steps.
fn join(n: usize) -> (u64, u64) {
    let (mut w, link) = sharer(n);
    let at = (w.store_faults(1).writes(), w.steps_of(1));
    w.redeem(1, &link);
    w.run();
    joined(&mut w, &link);
    (w.store_faults(1).writes() - at.0, w.steps_of(1) - at.1)
}

fn joined(w: &mut World, link: &ShareLink) {
    let me = w.node(1).account.unwrap().actor;
    for i in [0, 1] {
        assert!(w.engine(i).grants(&link.target).contains_key(&me), "node {i}: joined");
    }
}

/// A node paired into an account of `n` things of one value each: its writes, and its steps.
fn pair(n: usize) -> (u64, u64) {
    let mut w = World::new(0);
    w.add_node();
    let me = w.node(0).account.unwrap();
    for _ in 0..n {
        w.write(0, |e| {
            let mut m = Mutation::new();
            let t = crate::harness::mint(e, &mut m, &me);
            m.set(t, &crate::harness::history::value_ak(), &Value::Int(1))?;
            e.commit(m)
        }).unwrap();
    }
    w.run();
    let j = w.pair(0);
    w.run();
    (w.store_faults(j).writes(), w.steps_of(j))
}

/// `small` and `large`: (writes, steps) at two sizes.
#[track_caller]
fn once_a_step(small: (u64, u64), large: (u64, u64)) {
    for (writes, steps) in [small, large] {
        assert!(writes <= LANDING * steps, "{writes} writes in {steps} steps");
    }
    assert!(large.0 <= small.0 + LANDING * 2, "{} writes, then {} at the larger size", small.0, large.0);
}

// notes/sync-driver.md, The step: joining by a link writes the disk once a step, whatever the sharer's profile
// brings (each link made before adds its commits). With none made before, a round of messages fewer.
#[test]
fn a_join_writes_once_a_step() {
    once_a_step(join(1), join(10));
}

// notes/sync-driver.md, The step: a node paired into an account takes in what it holds in as many writes at any size.
#[test]
fn a_pairing_writes_once_a_step() {
    once_a_step(pair(5), pair(30));
}

/// A crash at each `by`th write of a join.
fn crashed(by: usize) {
    let writes = join(0).0;
    for n in (0..writes).step_by(by) {
        let (mut w, link) = sharer(0);
        w.disk_fault(1, n, DiskFault::Crash);
        w.redeem(1, &link);
        w.run();
        assert_eq!(w.closes, 1, "write {n}: crashed");
        // a redemption is the session's: asked again
        w.redeem(1, &link);
        w.run();
        joined(&mut w, &link);
    }
}

// notes/sync-driver.md, The step; spec/commits.md §4: a crash at any write of a join leaves a node that opens and
// joins, nothing half taken in: what is then held at quiet is checked as every world's is. Every fourth write meets
// each of a landing's.
#[test]
fn a_join_crashed_at_a_write_ends_joined() {
    crashed(4);
}

#[test]
#[ignore = "property"]
fn a_join_crashed_at_any_write_ends_joined_exhaustive() {
    crashed(1);
}

const LET_GO: u64 = 20;

/// Node 0 (and node 1, `paired` into its account) holds things of one value: `alone` made each by a commit, then `n`
/// ten a commit, in that order. A step lets go of `LET_GO` entries, things and units.
fn holding(alone: usize, n: usize, paired: bool) -> (World, Vec<Tid>) {
    fixture_with(&format!("writes holding {alone} {n} {paired}"), || {
        let mut w = World::new(0);
        w.cap = crate::harness::WIDE_CAP;
        w.write_cap = u64::MAX;
        w.add_node();
        let me = w.node(0).account.unwrap();
        let mut made = Vec::new();
        for many in std::iter::repeat_n(1, alone).chain((0..n).step_by(10).map(|i| (n - i).min(10))) {
            w.write(0, |e| {
                let mut m = Mutation::new();
                for _ in 0..many {
                    let t = crate::harness::mint(e, &mut m, &me);
                    m.set(t, &crate::harness::history::value_ak(), &Value::Int(1))?;
                    made.push(t);
                }
                e.commit(m)
            }).unwrap();
        }
        if paired {
            w.pair(0);
        }
        w.run();
        for i in 0..=usize::from(paired) {
            bound(&mut w, i, LET_GO);
        }
        (w, made)
    })
}

/// A step of node `i` lets go of `most`.
fn bound(w: &mut World, i: usize, most: u64) {
    let mut cfg = w.node(i).node.config().clone();
    cfg.let_go = most;
    w.node_mut(i).node.set_config(cfg);
}

/// `me` holds `t` no more.
fn let_go(m: &mut Mutation, me: Tid, t: Tid) {
    m.op(me, &osis_schema::core_types::HOLDS, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Remove(Value::Strong(t)) }).unwrap();
}

/// A `holding`, as node 0 lets go of its first `n`: written, node 0 not stepped since. The others.
fn letting_go(n: usize, (mut w, things): (World, Vec<Tid>)) -> (World, Vec<Tid>) {
    w.write_cap = u64::MAX;
    w.cap = u64::MAX;
    let me = w.node(0).account.unwrap();
    let mut m = Mutation::new();
    for t in &things[..n] {
        let_go(&mut m, me.home, *t);
    }
    w.engine(0).commit(m).unwrap();
    let rest = things[n..].to_vec();
    (w, rest)
}

/// The things of one value node `i` holds, and the things whose units its store holds or syncs.
fn held(w: &mut World, i: usize) -> (BTreeSet<Tid>, BTreeSet<Tid>) {
    let things = w.engine(i).all_aspects().unwrap().into_iter().filter(|x| x.1 == crate::harness::history::value_ak()).map(|x| x.0).collect();
    let mut units = w.store(i).held_ids().unwrap();
    units.extend(w.store(i).syncs().into_keys());
    (things, units.into_iter().filter(|s| !s.is_kept()).filter_map(|s| s.tid()).collect())
}

/// A revoke reaching `n` things, `most` a step, the node killed after each step that lands any of it: it ends, each
/// life letting go of as much as a step does, and what is left between two is a store any start goes on from. The lives.
fn killed_letting_go(n: usize, most: u64) -> u64 {
    let mut w = letting_go(n, holding(0, n, false)).0;
    bound(&mut w, 0, most);
    let all = held(&mut w, 0).0;
    assert_eq!(all.len(), n);
    let (mut left, mut lives) = (n, 0);
    while left > 0 {
        w.power_off(0);
        w.power_on(0);
        let (things, units) = held(&mut w, 0);
        assert!(things.len() < left, "life {lives} let go of nothing: {left}");
        // a thing and its unit go in one landing, or the next start would fetch the one for the other
        assert_eq!(things, &all & &units, "life {lives}");
        left = things.len();
        lives += 1;
    }
    let least = n as u64 / most;
    assert!(lives > least, "{lives} lives: more than one step let go of too much");
    w.run();
    assert_eq!(held(&mut w, 0).0.len(), 0);
    lives
}

// notes/sync-leave.md, So much a step: a revoke reaching many things ends though the node is killed after every
// landing of it.
#[test]
fn a_large_revoke_killed_at_each_landing_ends() {
    killed_letting_go(50, LET_GO);
}

// notes/sync-leave.md, So much a step: no landing grows with the things a revoke reaches, at the node that wrote it
// or another of its account; both end with none, and another call has the node between two landings.
#[test]
fn no_landing_grows_with_what_a_revoke_reaches() {
    let most = |n: usize| {
        let mut w = letting_go(n, holding(0, n, true)).0;
        osis_base::costs::take();
        let steps = w.steps_of(0);
        w.write(0, |_| ());
        // one step is over and the revoke is not: whoever waits for the node has it now
        let between = held(&mut w, 0).0.len();
        w.run();
        assert_eq!((held(&mut w, 0).0.len(), held(&mut w, 1).0.len()), (0, 0));
        let most = osis_base::costs::take().into_iter().filter(|x| x.0 == "store: most changes in a landing").map(|x| x.2).max().unwrap();
        (most, w.steps_of(0) - steps, between)
    };
    let (small, large) = (most(30), most(90));
    // pages written, so a level more of the store's tree shows
    assert!(large.0 <= small.0 + small.0 / 5, "{small:?} then {large:?}");
    assert!(large.1 > small.1 && large.2 > 0, "{small:?} then {large:?}");
}

/// The work of node 0 since the last `costs::take`: rows, keys looked at, and what is read whole.
fn work() -> Vec<(&'static str, u64)> {
    let taken = osis_base::costs::take();
    ["store rows read", "effects: candidates", "needed: things judged", "store: units listed", "closure: things left listed", "refs: value read", "own: units asked"]
        .map(|k| (k, taken.iter().filter(|x| x.0 == k).map(|x| x.2).sum())).to_vec()
}

/// Each count of `now` is at most `times` that of `was`, but for a tenth.
#[track_caller]
fn at_most(was: &[(&str, u64)], now: &[(&str, u64)], times: u64, what: &str) {
    for ((k, a), (_, b)) in was.iter().zip(now) {
        assert!(*b <= a * times + a * times / 10 + 2, "{what}: {k} {a}, then {b}, over {times} times");
    }
}

// notes/sync-leave.md, So much a step; notes/principles.md, Fast by construction: letting go of things reads what goes,
// not what is held beside it, nor again at each step what waits for a later one.
#[test]
fn letting_go_reads_what_goes() {
    let all = |n: usize, rest: usize| {
        let mut w = letting_go(n, holding(n, rest, false)).0;
        osis_base::memo::check_effects(false);
        osis_base::memo::prune_removals(false);
        osis_base::costs::take();
        w.write(0, |_| ());
        w.run();
        let work = work();
        assert_eq!(held(&mut w, 0).0.len(), rest);
        work
    };
    let few = all(10, 0);
    at_most(&few, &all(10, 200), 1, "with 200 held beside");
    at_most(&few, &all(60, 0), 6, "six times as many");
}

// notes/principles.md, Fast by construction: an edit, a new thing, a role change and a thing let go of cost the same
// whatever is held at rest.
#[test]
fn one_change_costs_the_same_whatever_is_held() {
    let at = |n: usize| {
        let (mut w, things) = holding(0, n, false);
        osis_base::memo::check_effects(false);
        osis_base::memo::prune_removals(false);
        let me = w.node(0).account.unwrap();
        let change = |w: &mut World, i: usize, what: &str| {
            let t = things[i];
            w.write(0, |e| {
                let mut m = Mutation::new();
                let v = crate::harness::history::value_ak();
                match what {
                    "edit" => _ = m.set(t, &v, &Value::Int(7)).unwrap(),
                    "new" => {
                        let t = crate::harness::mint(e, &mut m, &me);
                        m.set(t, &v, &Value::Int(1)).unwrap();
                    }
                    "grant" => return drop(e.grant(&t, osis_base::ActorId::PUBLIC, &crate::harness::grant(Role::Read)).unwrap()),
                    _ => let_go(&mut m, me.home, t),
                }
                e.commit(m).unwrap();
            });
            w.run();
        };
        ["edit", "new", "grant", "release"].map(|what| {
            change(&mut w, 0, what);
            // the least of three: one may be the write that sets off a snapshot of what lists the things held
            let runs = [1, 2, 3].map(|i| {
                osis_base::costs::take();
                change(&mut w, i, what);
                work()
            });
            let [a, b, c] = &runs;
            (what, a.iter().zip(b).zip(c).map(|((a, b), c)| (a.0, a.1.min(b.1).min(c.1))).collect::<Vec<_>>())
        })
    };
    for ((what, few), (_, many)) in at(20).into_iter().zip(at(200)) {
        at_most(&few, &many, 1, what);
    }
}

// notes/sync-leave.md, So much a step: an edit made while a large revoke goes on is held at the other node within a
// few steps, the revoke not over.
#[test]
fn an_edit_made_while_letting_go_does_not_wait() {
    let (mut w, rest) = letting_go(100, holding(0, 101, true));
    let t = rest[0];
    w.write(0, |_| ());
    let ak = crate::harness::history::value_ak();
    w.write(0, |e| {
        let mut m = Mutation::new();
        m.set(t, &ak, &Value::Int(7))?;
        e.commit(m)
    }).unwrap();
    let from = w.steps_of(0);
    while w.engine(1).get(&t, &ak).unwrap() != Some(Value::Int(7)) {
        assert!(w.step_or_wake());
    }
    let steps = w.steps_of(0) - from;
    let left = held(&mut w, 0).0.len();
    assert!(left > 50 && steps < 8, "{steps} steps, {left} things still to go");
}

// notes/sync-leave.md, So much a step: a revoke of 10,000 things ends at the product's bound.
#[test]
#[ignore = "by hand: 10,000 things, minutes"]
fn a_revoke_of_ten_thousand_things_ends() {
    let mut w = letting_go(10_000, holding(0, 10_000, false)).0;
    bound(&mut w, 0, osis_sync::leave::LET_GO);
    let (from, began) = (w.steps_of(0), std::time::Instant::now());
    w.write(0, |_| ());
    w.run();
    assert_eq!(held(&mut w, 0).0.len(), 0);
    eprintln!("ended in {} steps, {:?}", w.steps_of(0) - from, began.elapsed());
}

// The same, killed at each landing.
#[test]
#[ignore = "by hand: 10,000 things and a start of the node for each landing, an hour"]
fn a_revoke_of_ten_thousand_things_killed_at_each_landing_ends() {
    eprintln!("{} lives", killed_letting_go(10_000, osis_sync::leave::LET_GO));
}

// notes/sync-leave.md, So much a step: what a step leaves over goes at once, the clock standing and nothing else to
// wake the node.
#[test]
fn what_a_step_leaves_over_goes_at_once() {
    let mut w = letting_go(50, holding(0, 50, false)).0;
    w.write(0, |_| ());
    assert!(!held(&mut w, 0).0.is_empty(), "more than a step's");
    w.advance(0);
    assert_eq!(held(&mut w, 0).0.len(), 0);
}
