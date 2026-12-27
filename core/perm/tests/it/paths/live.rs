//! The readings kept current as commits come and go, against from scratch and against the model, after every move
//! (spec/validity.md §1 Determined, §5.1).

use super::{all, as_known, compare, input, model_cid, rules, Input};
use crate::common::{seeded, sharded};
use osis_perm::paths::{Commit, Content, Paths};
use osis_perm::WriteId;
use roles_model::paths::loops::{self, worlds};
use roles_model::paths::{self as m, Id, Set, View, World};
use roles_model::Rng;
use std::collections::{BTreeMap, BTreeSet};

/// World `i`: every kind of role write; admins that mostly remove each other; content with addenda and covers; purges and own
/// covers.
fn world(i: u64) -> World {
    let mut rng = Rng::thread(0x11fe, i as usize);
    let acts = 3 + rng.below(9);
    let mut w = match i % 8 {
        0..=2 => worlds::any_world(&mut rng, acts),
        3..=5 => worlds::mostly_removals(&mut rng, acts),
        6 => super::content::world(i).0,
        _ => m::purge_world(i, &rules()).w,
    };
    // (the model's unlisted removal is no finalize)
    let idle: Vec<Id> = w.unlisted.iter().copied().filter(|&j| matches!(w.commits[j].kind, m::Kind::Grant { role: roles_model::Role::None, .. })).collect();
    w.unlisted.retain(|j| !idle.contains(j));
    w
}

#[derive(Default)]
pub struct Ran {
    pub fails: Vec<String>,
    pub moves: u64,
    pub choices: u64,
    pub forks: u64,
}

fn run(from: u64, n: u64) -> Ran {
    let mut out = Ran::default();
    for i in from..from + n {
        if let Err(e) = one(i, &mut out) {
            out.fails.push(format!("world {i}: {e}"));
            if out.fails.len() == 3 {
                break;
            }
        }
    }
    out
}

fn one(i: u64, out: &mut Ran) -> Result<(), String> {
    let mut rng = Rng::thread(0x11ff, i as usize);
    let w = world(i);
    let whole = input(&w, &all(&w, &[]));
    let part: BTreeMap<WriteId, Id> = whole.ids.iter().map(|(a, b)| (*b, *a)).collect();
    let mut cids: Vec<Id> = (0..w.commits.len()).filter(|&j| w.cid(j) == j).collect();
    let base: Vec<Commit> = whole.commits.iter().filter(|c| !cids.iter().any(|&j| model_cid(&w, j) == c.id)).cloned().collect();
    let mut p = Paths::evaluate(&whole.records, BTreeSet::new(), &base);
    p.trust_what_stands();
    let mut held: Vec<Id> = vec![];
    let mut trust = Set::new();
    let view = |held: &[Id], trust: &Set| {
        let held: Set = held.iter().flat_map(|&c| w.part_ids(c)).collect();
        View { trust: trust.iter().copied().filter(|j| held.contains(j)).collect(), held }
    };
    // (mostly acts one by one, whose reading takes sides; now and then many at once, which leaves forks open)
    let much = if rng.below(3) == 0 { 8 } else { 1 };
    while !cids.is_empty() || rng.below(4) > 0 {
        // several inputs in one batch now and then, and several updates
        for _ in 0..1 + rng.below(4) / 2 {
            let mut came = vec![];
            for _ in 0..much + rng.below(3) / 2 {
                if !cids.is_empty() {
                    came.push(cids.swap_remove(rng.below(cids.len())));
                }
            }
            let gone: Vec<Id> = if !held.is_empty() && rng.below(6) == 0 { vec![held.swap_remove(rng.below(held.len()))] } else { vec![] };
            held.extend(&came);
            cids.extend(gone.iter().copied().filter(|_| rng.below(2) == 0));
            let ids = |l: &[Id]| l.iter().map(|&j| model_cid(&w, j)).collect::<Vec<_>>();
            let (came, gone) = (ids(&came), ids(&gone));
            let commits: Vec<Commit> = whole.commits.iter().filter(|c| came.contains(&c.id)).cloned().collect();
            let was: BTreeMap<WriteId, Content> = p.contents();
            let ch = p.sync(&osis_perm::paths::Moves { gone: &gone, commits: &commits, ..Default::default() }, &BTreeMap::new());
            told(&p, &was, &ch)?;
            out.moves += 1;
            let v = view(&held, &trust);
            check(&w, &v, &p, &whole, &base, false).map_err(|e| format!("held {held:?} trust {trust:?} came {came:?} gone {gone:?}: {e}\n{}", m::tiny_trace(&w)))?;
        }
        let v = view(&held, &trust);
        p.trust_what_stands();
        trust = loops::stood(&w, &rules(), &v);
        let f = p.forks();
        out.forks += u64::from(!f.open.is_empty());
        let (which, often) = if f.open.is_empty() { (&f.settled, 3) } else { (&f.open, 2) };
        if !which.is_empty() && rng.below(often) == 0 {
            out.choices += 1;
            let l: Vec<&WriteId> = which[rng.below(which.len())].iter().collect();
            let pick = *l[rng.below(l.len())];
            let v = loops::choose_loop(&w, &rules(), &view(&held, &trust), part[&pick]);
            let was = p.contents();
            let chosen = p.choosing(&BTreeSet::from([pick]));
            let ch = p.set_trust(chosen);
            told(&p, &was, &ch)?;
            check(&w, &v, &p, &whole, &base, true).map_err(|e| format!("held {held:?} chose {} of {trust:?}: {e}\n{}", part[&pick], m::tiny_trace(&w)))?;
            p.trust_what_stands();
            trust = loops::stood(&w, &rules(), &v);
        }
        let mine: Set = p.trust().iter().filter_map(|x| part.get(x)).copied().collect();
        if mine != trust {
            return Err(format!("held {held:?}: trusts {mine:?}, the model {trust:?}\n{}", m::tiny_trace(&w)));
        }
        check(&w, &view(&held, &trust), &p, &whole, &base, true).map_err(|e| format!("held {held:?} moved its trust to {trust:?}: {e}\n{}", m::tiny_trace(&w)))?;
    }
    Ok(())
}

/// Every held delta whose verdict moved is among those the update reached.
fn told(p: &Paths, was: &BTreeMap<WriteId, Content>, ch: &osis_perm::paths::Changed) -> Result<(), String> {
    let reached = p.reached(ch);
    let copy = |a: Option<&Content>, b: &Content| a.is_some_and(|a| *a != Content::Valid && *b != Content::Valid);
    match p.contents().iter().find(|(id, c)| was.get(id) != Some(c) && !reached.contains(id) && !copy(was.get(id), c)) {
        Some((id, c)) => Err(format!("{id:?} reads {c:?}, was {:?}, and is not told: {ch:?}", was.get(id))),
        None => Ok(()),
    }
}

fn check(w: &World, v: &View, p: &Paths, whole: &Input, base: &[Commit], model: bool) -> Result<(), String> {
    let w = &as_known(w, v);
    let inp = input(w, v);
    let mut commits = base.to_vec();
    commits.extend(whole.commits.iter().filter(|c| inp.commits.iter().any(|x| x.id == c.id) && !base.iter().any(|b| b.id == c.id)).cloned());
    let anew = Paths::evaluate(&whole.records, inp.trust.clone(), &commits);
    for open in [true, false] {
        let (a, b) = (anew.verdicts(open), p.verdicts(open));
        if a != b {
            let d: Vec<_> = a.iter().filter(|(id, x)| b.get(id) != Some(x)).map(|(id, x)| (inp.ids.iter().find(|y| y.1 == id).map(|y| y.0), x, b.get(id))).collect();
            return Err(format!("open {open}: (part, from scratch, kept) {d:?}"));
        }
    }
    for (id, c) in anew.contents() {
        if p.content(&id) != Some(c) {
            return Err(format!("{id:?} from scratch {c:?}, kept {:?}", p.content(&id)));
        }
    }
    match model.then(|| compare(w, v, &inp, p)).flatten() {
        Some(d) => Err(d),
        None => Ok(()),
    }
}

// spec/validity.md §1, §5.1: after every commit that comes or goes, every batch and every choice, what is kept reads as from
// scratch and as the model.
#[test]
fn kept_as_from_scratch_and_as_the_model() {
    let r = run(0, std::env::var("WORLDS").map_or(400, |x| x.parse().unwrap()));
    assert!(r.fails.is_empty(), "{}", r.fails.join("\n"));
    assert!(r.forks > 20 && r.choices > 20, "{} forks, {} choices", r.forks, r.choices);
}

#[test]
#[ignore = "property"]
fn kept_as_from_scratch_and_as_the_model_large() {
    let r: Vec<Ran> = sharded(100_000, 0x5eed_11fe, |n, seed| run(seeded(seed) % (1 << 40), n));
    let sum = |f: fn(&Ran) -> u64| r.iter().map(f).sum::<u64>();
    println!("{} moves, {} choices, {} open forks", sum(|r| r.moves), sum(|r| r.choices), sum(|r| r.forks));
    let fails: Vec<&String> = r.iter().flat_map(|r| &r.fails).collect();
    assert!(fails.is_empty(), "{fails:?}");
}

#[test]
fn zz() {
    let mut o = Ran::default();
    let i = std::env::var("W").unwrap().parse().unwrap();
    let w = world(i);
    println!("unlisted {:?}", w.unlisted);
    println!("{:?}", one(i, &mut o));
}
