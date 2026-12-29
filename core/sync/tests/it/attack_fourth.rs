//! Whole accounts over sync in the order people meet, with nodes away for long, restarts and clocks that are off, nobody hostile (spec/actors.md
//! Properties, Had in time stays, Honest successions settle).

use crate::harness::*;
use osis_base::{Ak, CommitId, Role, Tid, Value};
use osis_engine::flows::Lowering;

/// Node `i` writes a text of its own, beside what is there.
fn adds(w: &mut World, i: usize, t: Tid, v: &str) -> Option<CommitId> {
    let v = v.to_string();
    w.write(i, |e| {
        let mut m = osis_engine::Mutation::new();
        m.set(t, &Ak::new(format!("x:{v}.0")).unwrap(), &Value::Str(v)).ok()?;
        e.commit(m).ok()?
    })
}

fn has(w: &mut World, i: usize, t: Tid, v: &str) -> bool {
    matches!(w.engine(i).get(&t, &Ak::new(format!("x:{v}.0")).unwrap()), Ok(Some(_)))
}

/// T is administered by F, the actor of an account A of nodes 0, 1, 2 and 3; written by the actor of nodes 4 and 5; read by node 6; kept by node 7 in a
/// blind store.
fn town() -> (World, Tid) {
    let mut w = World::new(0);
    w.cap = WIDE_CAP;
    w.expect(|_, _| true);
    w.add_node();
    w.run();
    for _ in 0..3 {
        w.pair(0);
        w.run();
    }
    w.add_node();
    w.run();
    w.pair(4);
    w.add_node();
    w.add_node();
    w.run();
    let l = w.make_link(0, w.node(0).account.unwrap().profile, Role::Read);
    for i in [4, 6, 7] {
        w.redeem(i, &l);
    }
    w.run();
    let t = make(&mut w, 0);
    for (i, r) in [(4, Role::Write), (6, Role::Read), (7, Role::Sync)] {
        let a = w.node(i).account.unwrap().actor;
        w.told(0, t, a, &grant(r)).unwrap();
        w.run();
        hold(&mut w, i, t);
    }
    w.run();
    for i in 0..8 {
        w.write(i, |e| e.publish_dial_on(&[t])).ok();
    }
    w.run();
    w.advance(60_000);
    adds(&mut w, 0, t, "first").unwrap();
    w.run();
    assert!((0..7).all(|i| has(&mut w, i, t, "first")), "control");
    (w, t)
}

/// One random story of honest people; what is wrong at its end. `off`: clocks are off by up to a minute.
fn honest(seed: u64, off: bool) -> Vec<String> {
    let (mut w, t) = fixture_with("attack_fourth town", town);
    let mut pick = osis_base::testenv::picker(seed);
    let mut said = vec![];
    if off {
        for i in 0..8 {
            w.skew(i, pick(120_000) as i64 - 60_000);
        }
    }
    let [a, b] = [0, 4].map(|i| w.node(i).account.unwrap());
    // per text its writer, and whether it is to stay
    let mut texts: Vec<(String, usize, bool)> = vec![("first".into(), 0, true)];
    let mut gone: Vec<usize> = vec![];
    for n in 0..12 {
        match pick(10) {
            0..4 => {
                let i = [0, 1, 2, 3, 4, 5][pick(6)];
                let v = format!("n{n}by{i}");
                let c = if w.online(i) { adds(&mut w, i, t, &v) } else { None };
                said.push(format!("{v}: {}", c.is_some()));
                if c.is_some() {
                    texts.push((v, i, i == 0 || i == 4));
                }
            }
            4 | 5 => {
                let (i, j) = (pick(8), pick(8));
                if i != j {
                    w.partition(i, j);
                    said.push(format!("{i} | {j}"));
                }
            }
            6 => {
                // one alone
                let (i, but) = (pick(7), pick(8));
                (0..8).filter(|j| *j != i && *j != but).for_each(|j| w.partition(i, j));
                said.push(format!("{i} meets {but} alone"));
            }
            7 => {
                let (by, who, of) = [(0, 1, a.thing), (0, 2, a.thing), (0, 3, a.thing), (1, 2, a.thing), (1, 3, a.thing), (4, 5, b.thing)][pick(6)];
                if gone.contains(&who) || !w.online(by) {
                    continue;
                }
                // (what one who stays and may write had by now stays)
                #[allow(clippy::needless_range_loop)]
                for k in 0..texts.len() {
                    let (v, by_who, _) = texts[k].clone();
                    if by_who == who && [0, 4].into_iter().any(|i| w.online(i) && has(&mut w, i, t, &v)) {
                        texts[k].2 = true;
                    }
                }
                w.advance(1_000);
                let root = w.engine(who).node_actor();
                let ok = w.write(by, |e| e.lower(&of, &Lowering { actor: root, new: None, retain: None })).is_ok();
                said.push(format!("{by} revokes {who}: {ok}"));
                if ok {
                    gone.push(who);
                }
            }
            8 => {
                let i = pick(8);
                if w.online(i) {
                    w.power_off(i);
                    said.push(format!("{i} off"));
                } else {
                    w.power_on(i);
                    said.push(format!("{i} on"));
                }
            }
            _ => {
                let ms = [1_000, 60_000, 7_200_000][pick(3)];
                w.advance(ms);
                said.push(format!("{ms} ms"));
            }
        }
        if pick(2) == 0 {
            w.run();
            said.push("run".into());
        }
        w.advance(1_000);
    }
    // everybody comes back, one pair after another
    (0..8).for_each(|i| w.power_on(i));
    let mut pairs: Vec<(usize, usize)> = (0..8).flat_map(|i| (i + 1..8).map(move |j| (i, j))).collect();
    while !pairs.is_empty() {
        let (i, j) = pairs.swap_remove(pick(pairs.len()));
        w.rejoin(i, j);
        if pick(3) == 0 {
            w.run();
            w.advance(5_000);
        }
    }
    w.heal();
    for _ in 0..3 {
        w.run();
        w.advance(120_000);
    }
    println!("seed {seed}: {} revoked, {} texts: {}", gone.len(), texts.len(), said.join("; "));
    let mut wrong = vec![];
    let here: Vec<usize> = (0..7).filter(|i| !gone.contains(i)).collect();
    for i in here.iter().copied() {
        let forks = w.engine(i).forks_held().len();
        if w.engine(i).role_on(&t).is_none() || w.engine(i).pending_on_a_fork(&t) || forks > 0 {
            wrong.push(format!("node {i}: role {:?}, pends {}, forks {forks}", w.engine(i).role_on(&t), w.engine(i).pending_on_a_fork(&t)));
        }
    }
    for (v, by, stays) in &texts {
        let at: Vec<usize> = here.iter().copied().filter(|i| has(&mut w, *i, t, v)).collect();
        if !at.is_empty() && at.len() < here.len() || at.is_empty() && *stays {
            wrong.push(format!("{v} (by {by}, to stay {stays}) is at {at:?} of {here:?}"));
        }
    }
    if !wrong.is_empty() {
        wrong.insert(0, format!("seed {seed}"));
    }
    wrong
}

fn honest_all(off: bool) {
    let n: u64 = std::env::var("STORIES").ok().and_then(|x| x.parse().ok()).unwrap_or(4);
    let from: u64 = std::env::var("FROM").ok().and_then(|x| x.parse().ok()).unwrap_or(0);
    let wrong: Vec<_> = (from..from + n).filter_map(|s| {
        let r = std::panic::catch_unwind(|| honest(s, off)).unwrap_or_else(|e| vec![format!("seed {s} panics: {}", e.downcast_ref::<String>().cloned().unwrap_or_default().chars().take(600).collect::<String>())]);
        (!r.is_empty()).then_some(r)
    }).collect();
    assert!(wrong.is_empty(), "{} of {n} stories: {wrong:#?}", wrong.len());
}

#[test]
#[ignore = "by hand: STORIES, FROM"]
fn honest_people_lose_nothing() {
    honest_all(false);
}

#[test]
#[ignore = "by hand: STORIES, FROM"]
fn honest_people_with_clocks_off_agree() {
    honest_all(true);
}
