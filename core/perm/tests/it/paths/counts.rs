//! What one more commit costs beside n held: counted, at n and 10n (notes/perm-paths.md, What it costs).

use super::{cid, commit, made, ms, t};
use osis_base::{Actor, Role, Tid};
use osis_perm::paths::{Commit, Delta, DeltaClass, GrantWrite, Part, PartKind, Paths, Side};
use osis_perm::{Frontier, Grant, WriteId};
use std::collections::{BTreeMap, BTreeSet};

const ALICE: u32 = 1;
const BOB: u32 = 2;
const CAROL: u32 = 3;
const DAVE: u32 = 4;
const A: u32 = 10;

fn put(id: u64, at: u64, by: u32, whom: u32, role: Option<Role>, list: Option<Vec<u64>>) -> Commit {
    let kind = PartKind::Grant(GrantWrite { actor: Actor::Thing(t(whom)), value: role.map(Grant::new), frontier: list.map(|l| Frontier::new(l.into_iter().map(cid))) });
    commit(id, ms(at), by, vec![Part { on: t(A), path: vec![], direct: 0, kind }])
}

fn content(id: u64, at: u64, by: u32) -> Commit {
    let kind = PartKind::Delta(Delta { aspect: osis_base::Ak::new("doc.0").unwrap(), needs: Role::Write, purge_author: 0, class: DeltaClass::Plain });
    commit(id, ms(at), by, vec![Part { on: t(A), path: vec![], direct: 0, kind }])
}

/// Alice's A with Bob, Carol and Dave its admins, Bob removed by a list naming what he did, and n more people let in by
/// Alice, each of whom wrote something, one in ten removed again. Trust in what stands.
fn team(n: u64) -> (BTreeMap<Tid, Actor>, Paths) {
    let recs = super::hand_records([(t(A), t(ALICE))]);
    let mut cs: Vec<Commit> = [BOB, CAROL, DAVE].iter().map(|&p| put(u64::from(p), 1, ALICE, p, Some(Role::Admin), None)).collect();
    cs.push(put(5, 2, BOB, 50, Some(Role::Read), None));
    cs.push(put(6, 5, CAROL, BOB, None, Some(vec![5])));
    for k in 0..n {
        let (id, at, who) = (1000 + 10 * k, 100 + 10 * k, 1000 + k as u32);
        cs.push(put(id, at, ALICE, who, Some(Role::Write), None));
        cs.push(content(id + 1, at + 1, 1000 + k as u32));
        if k % 10 == 0 {
            cs.push(put(id + 2, at + 2, ALICE, who, None, Some(vec![id + 1])));
        }
    }
    let recs: BTreeMap<Tid, Actor> = recs.into_iter().chain((0..n).map(|k| (t(1000 + k as u32), Actor::Key(super::own(t(1000 + k as u32)))))).collect();
    let mut p = made::evaluate(&recs, BTreeSet::new(), &cs);
    p.trust_what_stands();
    (recs, p)
}

fn cost(p: &mut Paths, cs: &[Commit]) -> u64 {
    let was = osis_perm::commits_walked();
    for c in cs {
        p.add(std::slice::from_ref(c));
        p.trust_what_stands();
    }
    osis_perm::commits_walked() - was
}

/// The cost of `last`, after `first`, beside n and 10n.
fn at_n_and_10n(first: &[Commit], last: &[Commit]) -> [u64; 2] {
    [100, 1_000].map(|n| {
        let mut p = team(n).1;
        cost(&mut p, first);
        cost(&mut p, last)
    })
}

const LATE: u64 = 1 << 30;

// One more act costs what it reads, whatever is held: a grant; a removal; an act that falls, a removed admin's removal of the
// one all rests on among them, dated back or on, once and again; an honest act beside those.
#[test]
fn one_more_act_costs_what_it_reads() {
    let back = put(7, 3, BOB, ALICE, None, Some(vec![2]));
    let on = put(8, LATE, BOB, ALICE, None, Some(vec![2]));
    let grant = put(9, LATE + 1, ALICE, 60, Some(Role::Admin), None);
    let removal = put(11, LATE + 2, ALICE, 60, None, Some(vec![]));
    let none = put(12, LATE + 1, 1000, ALICE, None, Some(vec![]));
    let again = put(13, LATE + 3, BOB, ALICE, None, Some(vec![2]));
    let cases: [(&str, &[Commit], &[Commit]); 5] = [
        ("a grant and its removal", &[], &[grant.clone(), removal.clone()]),
        ("by a writer who may not", &[], &[none]),
        ("a removed admin again", &[back.clone(), on.clone()], &[again]),
        ("a grant beside what a removed admin made up", &[back.clone(), on.clone()], &[grant]),
        ("a removal beside it", &[back, on, put(9, LATE + 1, ALICE, 60, Some(Role::Admin), None)], &[removal]),
    ];
    for (name, first, last) in cases {
        let [few, many] = at_n_and_10n(first, last);
        println!("{name}: {few}, {many}");
        assert!(many <= few + few / 4, "{name}: {few} parts read beside 100, {many} beside 1000");
    }
}

// k removals of one actor, none naming the others' acts: each costs what hangs on them.
#[test]
fn k_removals_of_one_actor() {
    let cost = |k: u64| cost(&mut team(100).1, &(0..k).map(|i| put(20 + i, LATE + i, [ALICE, CAROL][i as usize % 2], DAVE, None, Some(vec![]))).collect::<Vec<_>>());
    let [few, many] = [10, 100].map(cost);
    println!("{few}, {many}");
    assert!(many <= 12 * few, "{few} for 10, {many} for 100");
}

// What takes everything down costs one pass over it.
#[test]
fn what_takes_all_down_costs_one_pass() {
    let mut out = [100u64, 1_000].map(|n| cost(&mut team(n).1, &[put(7, 3, BOB, ALICE, None, Some(vec![]))]));
    println!("{out:?}");
    assert!(out[1] <= 12 * out[0], "{out:?}");
    // and so when an admin still in does it, whose word it is
    out = [100u64, 1_000].map(|n| cost(&mut team(n).1, &[put(7, 6, CAROL, ALICE, None, Some(vec![3]))]));
    println!("{out:?}");
    assert!(out[1] <= 12 * out[0], "{out:?}");
    // so does each removal by one removed that takes its own ground, beside an open fork
    let made_up = |id| put(id, LATE + id, BOB, ALICE, None, Some(vec![]));
    out = [100u64, 1_000].map(|n| {
        let mut p = team(n).1;
        cost(&mut p, &[made_up(7)]);
        cost(&mut p, &[made_up(8)])
    });
    println!("{out:?}");
    assert!(out[1] <= 12 * out[0], "{out:?}");
    let mut p = team(100).1;
    p.add(&[put(7, 6, CAROL, ALICE, None, Some(vec![3]))]);
    assert_eq!(p.applies(&WriteId(cid(1000), 0)), Some(false));
}

// What every side is owed, asked beside a fork (spec/validity.md §5.3): each grant costs what it comes from. Once of everybody,
// n and 10n let in and removed by one side; once of the end of a chain, each let in twice by the one before.
#[test]
fn who_may_hold_a_role_costs_what_it_comes_from() {
    let fork = [put(7, 200, CAROL, ALICE, None, Some(vec![2, 3, 4])), put(8, 201, ALICE, CAROL, None, Some(vec![]))];
    let asked = |p: &Paths, whom: &mut dyn Iterator<Item = u32>| {
        let was = osis_perm::commits_walked();
        let some = whom.filter(|&x| !p.values(&Actor::Thing(t(x)), &t(A), None, Side::May).is_empty()).count();
        (osis_perm::commits_walked() - was, some)
    };
    let [few, many] = [100u32, 1_000].map(|n| {
        let mut p = team(1).1;
        p.add(&fork);
        p.add(&(0..n).flat_map(|k| [put(5_000 + 2 * u64::from(k), 300, ALICE, 5_000 + k, Some(Role::Read), None), put(5_001 + 2 * u64::from(k), 301, ALICE, 5_000 + k, None, Some(vec![]))]).collect::<Vec<_>>());
        asked(&p, &mut (5_000..5_000 + n))
    });
    println!("{few:?}, {many:?}");
    assert!((few.1, many.1) == (0, 0) && many.0 <= 11 * few.0);
    let [short, long] = [30u32, 60].map(|n| {
        let mut p = team(u64::from(n)).1;
        p.add(&fork);
        let by = |k: u32| if k == 0 { ALICE } else { 1_000 + k - 1 };
        p.add(&(0..n).flat_map(|k| [0, 1].map(|j| put(6_000 + 2 * u64::from(k) + j, 9_000 + 2 * u64::from(k) + j, by(k), 1_000 + k, Some(Role::Admin), None))).collect::<Vec<_>>());
        asked(&p, &mut std::iter::once(1_000 + n - 1))
    });
    println!("{short:?}, {long:?}");
    assert!((short.1, long.1) == (1, 1) && long.0 <= 9 * short.0);
}

// A removed admin who takes from everybody tells no more sides apart: what its removals cost to read is what hangs on them.
#[test]
fn removals_of_everybody_split_nothing() {
    let [few, many] = [100u32, 1_000].map(|n| {
        let mut p = team(u64::from(n)).1;
        p.add(&[put(7, 90, CAROL, ALICE, None, Some(vec![2, 3, 4])), put(8, 91, ALICE, CAROL, None, Some(vec![]))]);
        p.add(&(0..n).map(|k| put(5_000 + u64::from(k), 50_000, CAROL, 1_000 + k, None, Some(vec![]))).collect::<Vec<_>>());
        let was = osis_perm::commits_walked();
        let parts = p.parts(Side::May).len();
        (osis_perm::commits_walked() - was, parts)
    });
    println!("{few:?}, {many:?}");
    assert!(few.1 == many.1 && many.0 <= 12 * few.0);
}

// A flood by one removed, each naming what the one it strikes was given by, so that no removal takes its own ground: once
// a node trusts its side, a grant costs what reads the same grant, the end of a batch nothing, and listing the forks each
// removal once beside each act that hangs on whom they strike, not once more for each other removal.
#[test]
fn a_flood_of_removals_by_one_removed() {
    let walked = |f: &mut dyn FnMut()| {
        let was = osis_perm::commits_walked();
        f();
        osis_perm::commits_walked() - was
    };
    let costs = |n: u64, k: u64| {
        let mut p = team(n).1;
        cost(&mut p, &(0..k).map(|i| put(20 + i, LATE + i, BOB, ALICE, None, Some(vec![2]))).collect::<Vec<_>>());
        let grant = cost(&mut p, &[put(900_000, LATE * 2, ALICE, 60, Some(Role::Read), None)]);
        let end = walked(&mut || assert!(p.open_forks().is_empty()));
        [grant, end, walked(&mut || assert_eq!(p.forks().settled.len(), 1))]
    };
    let [[grant, end, few], [grants, ends, many], [wide, _, more]] = [(100, 10), (100, 100), (1_000, 10)].map(|(n, k)| costs(n, k));
    println!("a grant {grant}, {grants}, {wide}; a batch's end {end}, {ends}; the forks {few}, {many}, {more}");
    assert!(grants <= 12 * grant && wide <= grant + grant / 4 && ends == 0);
    assert!(many <= 12 * few && more <= 12 * few);
}
