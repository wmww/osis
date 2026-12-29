//! What one more commit costs beside n held: parts read, at n and 10n (notes/perm.md, What it costs).

use crate::common::{cid, delta, key, list, ms, act, sid, tid};
use osis_base::{ActorId, Role, SuccessionId};
use osis_perm::{Commit, DeltaClass, Gives, Grant, GrantWrite, Keys, Moves, Part, PartKind, Perm, Succession};
use std::collections::BTreeMap;

const T: u32 = 5;

/// Actor 1's thing with n people let in, each of whom wrote something, one in ten revoked again; beside them actor 2, an admin.
fn team(n: u32) -> Perm {
    let actors: Vec<(ActorId, Option<Keys>)> = (1..n + 10).map(|a| (act(100 + a), Some(Keys::one(key(a))))).collect();
    let records = [(tid(T), Some(act(101)))];
    let mut p = Perm::default();
    p.sync(&Moves { records: &records, actors: &actors, ..Moves::default() }, &BTreeMap::new());
    let mut cs = vec![put(1, 1, 1, 2, Some(Role::Admin), None)];
    for k in 0..n {
        let (id, who) = (10 + 3 * k, 10 + k - k / n);
        cs.push(put(id, 1, u64::from(id), who, Some(Role::Write), None));
        cs.push(by(id + 1, who, u64::from(id) + 1, PartKind::Delta(delta(Role::Write, DeltaClass::Plain))));
        if k % 10 == 0 {
            cs.push(put(id + 2, 1, u64::from(id) + 2, who, None, Some(&[id as usize + 1])));
        }
    }
    p.sync(&Moves { commits: &cs, ..Moves::default() }, &BTreeMap::new());
    p.end_batch();
    p
}

fn by(id: u32, a: u32, at: u64, kind: PartKind) -> Commit {
    Commit { id: cid(id as usize), ts: ms(at), received: at, author: act(100 + a), signed: vec![key(a)], word: None, parts: vec![Part { on: tid(T), kind }] }
}
fn put(id: u32, a: u32, at: u64, to: u32, role: Option<Role>, l: Option<&[usize]>) -> Commit {
    by(id, a, at, PartKind::Grant(GrantWrite { actor: act(100 + to), value: role.map(Grant::new), list: l.map(list) }))
}

/// The parts read as `f` moves a node beside 100 and 1000.
fn cost(f: impl Fn(&mut Perm)) -> [u64; 2] {
    [100, 1000].map(|n| {
        let mut p = team(n);
        let was = osis_perm::commits_walked();
        f(&mut p);
        p.end_batch();
        osis_perm::commits_walked() - was
    })
}

#[test]
fn one_more_costs_what_it_reads() {
    let (id, at) = (90_000, 90_000);
    let give = |cs: Vec<Commit>| move |p: &mut Perm| drop(p.sync(&Moves { commits: &cs, ..Moves::default() }, &BTreeMap::new()));
    let new = |a: u32| Succession { id: sid(id as usize), actor: act(100 + a), ts: ms(at), received: at, signed: vec![key(a)], gives: Gives::Keys(Keys::one(key(5_000_000))), names: vec![SuccessionId::first(&act(100 + a))], puts_out: vec![], inner_author: None };
    let next = |a: u32| move |p: &mut Perm| drop(p.sync(&Moves { successions: &[new(a)], ..Moves::default() }, &BTreeMap::new()));
    for (what, [a, b]) in [
        ("a grant", cost(give(vec![put(id, 1, at, 9, Some(Role::Write), None)]))),
        ("a revoke of one who made nothing", cost(give(vec![put(id, 2, at, 12, None, Some(&[]))]))),
        ("a text", cost(give(vec![by(id, 12, at, PartKind::Delta(delta(Role::Write, DeltaClass::Plain)))]))),
        ("a key of one who wrote", cost(next(12))),
        ("a key of the admin that let all in, whose acts were had in time", cost(next(1))),
    ] {
        assert!(b <= a + 20, "{what}: {a} beside 100, {b} beside 1000");
    }
    // (what takes everything down reads it all: the count counts)
    let [a, b] = cost(give(vec![put(id, 2, at, 1, None, Some(&[]))]));
    assert!(b > 5 * a, "{a} beside 100, {b} beside 1000");
}

/// Successions of actor 1, each a ms after the last, and whether they come in one batch, so that no trust picks among them.
const SHAPES: [(&str, bool); 6] = [("a line", false), ("rivals", false), ("one key given again and again", false), ("a fork", true), ("a line, then a fork", true), ("a rival at every step", true)];

fn successions(shape: &str, n: u32) -> Vec<Succession> {
    let own = |i: u32| 1_000_000 + i;
    (0..n).map(|i| {
        // (which it replaces: none, the first)
        let of = match shape {
            "a line" => i.checked_sub(1),
            "a line, then a fork" => i.min(n / 2).checked_sub(1),
            "one key given again and again" if i % 2 == 1 => Some(i - 1),
            // (each even one goes on from the even one before, beside an odd one)
            "a rival at every step" => (i / 2).checked_sub(1).map(|x| 2 * x),
            _ => None,
        };
        let gives = |i: u32| if shape == "one key given again and again" && i.is_multiple_of(2) { 999_999 } else { own(i) };
        let (by, name) = of.map_or((1, SuccessionId::first(&act(101))), |x| (gives(x), sid(x as usize)));
        let at = 10 + u64::from(i);
        Succession { id: sid(i as usize), actor: act(101), ts: ms(at), received: at, signed: vec![key(by)], gives: Gives::Keys(Keys::one(key(gives(i)))), names: vec![name], puts_out: vec![], inner_author: None }
    }).collect()
}

// spec/actors.md §2 to §4: who holds keys of an actor makes what others pay for its successions, so that is what these weigh
#[test]
fn many_successions_cost_what_they_weigh() {
    let give = |p: &mut Perm, s: &[Succession]| {
        p.sync(&Moves { successions: s, ..Moves::default() }, &BTreeMap::new());
        p.end_batch();
    };
    let start = || {
        let mut p = Perm::default();
        p.sync(&Moves { records: &[(tid(T), Some(act(101)))], actors: &[(act(101), Some(Keys::one(key(1))))], ..Moves::default() }, &BTreeMap::new());
        p.end_batch();
        p
    };
    let work = |f: &mut dyn FnMut()| {
        let was = osis_perm::commits_walked();
        f();
        osis_perm::commits_walked() - was
    };
    for (shape, fork) in SHAPES {
        let [a, b] = [100, 1000].map(|n| {
            let all = successions(shape, n);
            let (last, had) = all.split_last().unwrap();
            let mut p = start();
            had.chunks(if fork { had.len() } else { 1 }).for_each(|s| give(&mut p, s));
            let one = work(&mut || give(&mut p, std::slice::from_ref(last)));
            let mut q = start();
            q.resume(p.kept());
            let open = work(&mut || give(&mut q, &all));
            assert_eq!(q.forks().keys.iter().map(|f| f.by.len()).sum::<usize>() > 1, fork, "{shape}");
            let by_each = |from: u32, kind: &dyn Fn(u32) -> PartKind| -> Vec<Commit> {
                all.iter().zip(0..).map(|(s, i)| {
                    let Gives::Keys(k) = s.gives else { panic!() };
                    Commit { signed: vec![k.write], ..by(from + i, 1, 9_000_000 + u64::from(from + i), kind(i)) }
                }).collect()
            };
            let texts = by_each(500_000, &|_| PartKind::Delta(delta(Role::Write, DeltaClass::Plain)));
            let read = work(&mut || {
                q.sync(&Moves { commits: &texts, ..Moves::default() }, &BTreeMap::new());
                assert_eq!(q.contents().len(), texts.len());
            });
            let grants = by_each(600_000, &|i| PartKind::Grant(GrantWrite { actor: act(5000 + i), value: Some(Grant::new(Role::Write)), list: None }));
            let grant = work(&mut || give_commits(&mut q, &grants));
            [("one more", one), ("opening", open), ("a text by each", read), ("a grant by each", grant)]
        });
        for ((what, a), (_, b)) in a.into_iter().zip(b) {
            // (a commit by each key is asked at an end that its key did not come to: how far back they part, a step for each set)
            let most = if fork && shape != "a fork" && what == "a text by each" { 100 } else { 15 };
            assert!(a > 0 && b <= most * a + 15, "{shape}, {what}: {a} beside 100, {b} beside 1000");
        }
    }
}

fn give_commits(p: &mut Perm, commits: &[Commit]) {
    p.sync(&Moves { commits, ..Moves::default() }, &BTreeMap::new());
    p.end_batch();
}
