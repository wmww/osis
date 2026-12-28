//! The readings kept current as commits come and go, against from scratch and against the model, after every move
//! (spec/validity.md, Determined; §5.1).

use super::{all, as_known, compare, input, made, model_cid, rules, Input};
use crate::common::{seeded, sharded};
use osis_perm::paths::{Commit, Content, Moves, Paths};
use osis_base::CommitId;
use osis_perm::WriteId;
use roles_model::paths::loops::{self, worlds};
use roles_model::paths::{self as m, Id, Set, View, World};
use roles_model::Rng;
use std::collections::{BTreeMap, BTreeSet};

/// World `i`: every kind of role write; admins that mostly remove each other; content with vouches and covers; purges and own
/// covers; closes.
fn world(i: u64) -> World {
    let mut rng = Rng::thread(0x11fe, i as usize);
    let acts = 3 + rng.below(9);
    match i % 9 {
        0..=2 => worlds::any_world(&mut rng, acts),
        3..=5 => worlds::mostly_removals(&mut rng, acts),
        6 => super::content::world(i).0,
        7 => m::purge_world(i, &rules()).w,
        _ => m::close_world(i).w,
    }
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

/// `p` with the `expires` of `w`'s records.
fn expiring(w: &World, mut p: Paths) -> Paths {
    p.sync(&Moves { expires: &super::expires(w), ..Moves::default() }, &BTreeMap::new());
    p
}

fn one(i: u64, out: &mut Ran) -> Result<(), String> {
    let mut rng = Rng::thread(0x11ff, i as usize);
    let w = world(i);
    let whole = input(&w, &all(&w, &[]));
    let part: BTreeMap<WriteId, Id> = whole.ids.iter().map(|(a, b)| (*b, *a)).collect();
    let mut cids: Vec<Id> = (0..w.commits.len()).filter(|&j| w.cid(j) == j).collect();
    let base: Vec<Commit> = whole.commits.iter().filter(|c| !cids.iter().any(|&j| model_cid(&w, j) == c.id)).cloned().collect();
    let mut p = expiring(&w, Paths::evaluate(&whole.records, BTreeSet::new(), &base));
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
            let ch = p.sync(&Moves { gone: &gone, commits: &commits, ..Default::default() }, &BTreeMap::new());
            told(&p, &was, &ch).map_err(|e| format!("{e}\n{}", m::tiny_trace(&w)))?;
            out.moves += 1;
            let v = view(&held, &trust);
            check(&w, &v, &p, &whole, &base).map_err(|e| format!("held {held:?} trust {trust:?} came {came:?} gone {gone:?}: {e}\n{}", m::tiny_trace(&w)))?;
        }
        let v = view(&held, &trust);
        p.trust_what_stands();
        trust = loops::stood(&w, &rules(), &v);
        let f = p.forks();
        let mut afresh = p.clone();
        afresh.set_trust(p.trust().iter().copied().collect());
        if p.open_forks() != afresh.open_forks() {
            return Err(format!("held {held:?}: open forks {:?}, afresh {:?}\n{}", p.open_forks(), afresh.open_forks(), m::tiny_trace(&w)));
        }
        out.forks += u64::from(!f.open.is_empty());
        if let Some(l) = f.open.iter().chain(&f.settled).find(|l| l.is_empty()) {
            return Err(format!("held {held:?} under {trust:?}: a fork of no takings {l:?}: {:?}\n{}", loops::verdicts(&w, &rules(), &v), m::tiny_trace(&w)));
        }
        let (which, often) = if f.open.is_empty() { (&f.settled, 3) } else { (&f.open, 2) };
        if !which.is_empty() && rng.below(often) == 0 {
            out.choices += 1;
            let l: Vec<&WriteId> = which[rng.below(which.len())].iter().collect();
            let pick = *l[rng.below(l.len())];
            let v = loops::choose_loop(&w, &rules(), &view(&held, &trust), part[&pick]);
            let was = p.contents();
            let chosen = p.choosing(&BTreeSet::from([pick]));
            let ch = p.set_trust(chosen);
            told(&p, &was, &ch).map_err(|e| format!("{e}\n{}", m::tiny_trace(&w)))?;
            check(&w, &v, &p, &whole, &base).map_err(|e| format!("held {held:?} chose {} of {trust:?}: {e}\n{}", part[&pick], m::tiny_trace(&w)))?;
            p.trust_what_stands();
            trust = loops::stood(&w, &rules(), &v);
        }
        let mine: Set = p.trust().iter().filter_map(|x| part.get(x)).copied().collect();
        if mine != trust {
            return Err(format!("held {held:?}: trusts {mine:?}, the model {trust:?}\n{}", m::tiny_trace(&w)));
        }
        check(&w, &view(&held, &trust), &p, &whole, &base).map_err(|e| format!("held {held:?} moved its trust to {trust:?}: {e}\n{}", m::tiny_trace(&w)))?;
        // opened again from what it keeps (`Paths::answers`), given what it held in two updates
        let ids: Vec<CommitId> = held.iter().map(|&j| model_cid(&w, j)).collect();
        let (first, then): (Vec<_>, Vec<_>) = whole.commits.iter().filter(|c| ids.contains(&c.id)).cloned().partition(|c| ids.iter().position(|x| *x == c.id).is_some_and(|n| n % 2 == 0));
        let mut opened = expiring(&w, Paths::new(&whole.records, BTreeSet::new()));
        opened.resume(p.answers());
        [&base, &first, &then].into_iter().for_each(|l| drop(opened.add(l)));
        opened.trust_what_stands();
        if opened.trust() != p.trust() || opened.verdicts(false) != p.verdicts(false) {
            return Err(format!("held {held:?} under {trust:?}: opened again from {:?} it trusts {:?} and reads {:?}\n{}", p.answers(), opened.trust(), opened.verdicts(false).iter().filter(|(k, v)| p.verdicts(false).get(k) != Some(v)).collect::<Vec<_>>(), m::tiny_trace(&w)));
        }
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

fn check(w: &World, v: &View, p: &Paths, whole: &Input, base: &[Commit]) -> Result<(), String> {
    let w = &as_known(w, v);
    let inp = input(w, v);
    let mut commits = base.to_vec();
    commits.extend(whole.commits.iter().filter(|c| inp.commits.iter().any(|x| x.id == c.id) && !base.iter().any(|b| b.id == c.id)).cloned());
    let anew = expiring(w, Paths::evaluate(&whole.records, inp.trust.clone(), &commits));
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
    match compare(w, v, &inp, p) {
        Some(d) => Err(d),
        None => Ok(()),
    }
}

// spec/validity.md §1.5, §5.1: Carol and Dave each removed Bob, one after the other, and he makes up a removal of the
// founder, dated back. It falls and moves nothing. Then a removal of Dave from before his comes: all of it is one loop, in
// which Carol's removal defends itself and Dave's falls, as without what Bob made up.
#[test]
fn what_a_removed_one_made_up_holds_up_no_trusted_removal() {
    use roles_model::Role::{Admin, None as Gone};
    let (h, bob, carol, dave, erin) = (m::H, m::B, m::X, m::N5, m::Z);
    let mut w = World::new(&[(h, m::A)]);
    let g: Vec<Id> = [bob, carol, dave, erin].iter().map(|&x| w.grant(h, 1, &[], m::A, x, Admin, &[])).collect();
    let first = w.grant(carol, 5, &[], m::A, bob, Gone, &[]);
    let second = w.grant(dave, 7, &[], m::A, bob, Gone, &[]);
    let made_up = w.grant(bob, 3, &[], m::A, h, Gone, &[g[0]]);
    let late = w.grant(erin, 6, &[], m::A, dave, Gone, &[]);
    let inp = input(&w, &all(&w, &[]));
    let of = |i: Id| inp.commits.iter().filter(|c| c.id == model_cid(&w, i)).cloned().collect::<Vec<_>>();
    let mut p = Paths::evaluate(&inp.records, BTreeSet::new(), &inp.commits.iter().filter(|c| ![first, second, made_up, late].iter().any(|&i| model_cid(&w, i) == c.id)).cloned().collect::<Vec<_>>());
    p.trust_what_stands();
    for (i, stands) in [(first, true), (second, true), (made_up, false), (late, true)] {
        p.add(&of(i));
        assert_eq!(p.applies(&inp.ids[&i]), Some(stands), "{i}");
        assert_eq!(compare(&w, &all(&w, &[first, second]).without(&(i + 1..=late).collect::<Vec<_>>()), &input(&w, &all(&w, &[]).without(&(i + 1..=late).collect::<Vec<_>>())), &p).filter(|_| i > first), None);
        p.trust_what_stands();
    }
    assert_eq!([first, second, made_up].map(|i| p.applies(&inp.ids[&i])), [Some(true), Some(false), Some(false)]);
}

// spec/validity.md §1.5, 2: Carol removed Bob. In one batch come his removal of her, dated later, by a grant she had made him
// between, and her older lowering of her own role. With her removal read as standing his takes its own ground, so her
// lowering stands: something new, against which her removal cannot defend itself. Control: what reads a trusted taking
// is not looked at again for loops.
#[test]
fn a_loop_that_trust_leaves_is_worked_out_too() {
    use roles_model::Role::{Admin, None as Gone, Write};
    let (h, bob, carol) = (m::H, m::B, m::X);
    let mut w = World::new(&[(h, m::A)]);
    let team = [bob, carol].map(|x| w.grant(h, 1, &[], m::A, x, Admin, &[]));
    let removal = w.grant(carol, 5, &[], m::A, bob, Gone, &[]);
    let late = [w.grant(carol, 7, &[], m::A, bob, Admin, &[]), w.grant(bob, 9, &[], m::A, carol, Gone, &[]), w.grant(carol, 3, &[], m::A, carol, Write, &[])];
    let (_, p) = in_turn(&w, &[&team, &[removal], &late]);
    assert_eq!(p.forks().open.len(), 1);
}

/// The commits of `batches` of `w` come, each batch by itself, trust moving after it: read as from scratch under the
/// trust the last batch found.
fn in_turn(w: &World, batches: &[&[Id]]) -> (Input, Paths) {
    let inp = input(w, &all(w, &[]));
    let of = |ids: &[Id]| inp.commits.iter().filter(|c| ids.iter().any(|&i| model_cid(w, i) == c.id)).cloned().collect::<Vec<_>>();
    let made = made::makings(&inp.records);
    let mut p = made::new(&inp.records, BTreeSet::new());
    for b in batches {
        p.trust_what_stands();
        p.add(&of(b));
    }
    let anew = Paths::evaluate(&inp.records, p.trust().iter().copied().collect(), &[made, of(&batches.concat())].concat());
    assert_eq!([p.verdicts(true), p.verdicts(false)], [anew.verdicts(true), anew.verdicts(false)]);
    (inp, p)
}

// spec/validity.md §1.5: Bob and Carol removed each other, both heard at once, where Bob's earlier removal of Erin was trusted:
// it waits on their fork, and is trusted no more. Erin's removal of Bob joins the two into one loop, which is open. Control:
// only loops of what just came are worked out.
#[test]
fn a_new_act_joins_a_fork_with_what_waited_on_it() {
    use roles_model::Role::{Admin, None as Gone};
    let (bob, carol, erin) = (m::B, m::X, m::Z);
    let mut w = World::new(&[(m::H, m::A)]);
    let mut team: Vec<Id> = [bob, carol, erin].iter().map(|&x| w.grant(m::H, 1, &[], m::A, x, Admin, &[])).collect();
    team.push(w.grant(bob, 9, &[], m::A, erin, Gone, &[]));
    let fork = [w.grant(bob, 5, &[], m::A, carol, Gone, &[]), w.grant(carol, 6, &[], m::A, bob, Gone, &[])];
    let joins = w.grant(erin, 10, &[], m::A, bob, Gone, &[]);
    let (inp, p) = in_turn(&w, &[&team, &fork, &[joins]]);
    let all: BTreeSet<WriteId> = [team[3], fork[0], fork[1], joins].iter().map(|i| inp.ids[i]).collect();
    assert_eq!((p.forks().open, p.trust().len()), (vec![all], 0));
}

// spec/validity.md §1.3, §5.4: Bob, an admin of the team, let Carol read the thing by a grant that only gives. The team's founder
// lowers him to one who may grant, not naming that, and he removes the founder: a fork. His grant stands on either side,
// as what he is left with lets grant it, so nothing is undecided on the thing. Control: whether an admin's act in its
// place would stand is taken for an undecided act, and the thing, which the team holds no role on any more, is pending.
#[test]
fn a_grant_that_stands_by_a_flag_is_not_undecided() {
    use roles_model::Role::{Admin, None as Gone, Read};
    let (h, bob, carol, erin, team, thing) = (m::H, m::B, m::X, m::Z, m::A, m::T1);
    let mut w = World::new(&[(h, team), (erin, thing)]);
    let made = w.grant(h, 1, &[], team, bob, Admin, &[]);
    let on = w.grant(erin, 1, &[], thing, team, Admin, &[]);
    let let_in = w.grant(bob, 3, &[team], thing, carol, Read, &[]);
    w.unlisted.insert(let_in);
    w.push(h, 5, &[], team, m::Kind::set(bob, Read).may_grant());
    w.grant(bob, 6, &[], team, h, Gone, &[made]);
    w.grant(erin, 7, &[], thing, team, Gone, &[on, let_in]);
    let v = all(&w, &[]);
    let inp = input(&w, &v);
    let p = Paths::evaluate(&inp.records, BTreeSet::new(), &inp.commits);
    assert_eq!(compare(&w, &v, &inp, &p), None);
    assert_eq!((p.applies(&inp.ids[&let_in]), p.forks().open.len()), (Some(true), 1));
    assert_eq!(p.undecided(), BTreeSet::from([super::tid(team)]));
}

// spec/validity.md §1, §5.1: after every commit that comes or goes, every batch and every choice, what is kept reads as from
// scratch and as the model.
#[test]
fn kept_as_from_scratch_and_as_the_model() {
    let r = run(0, 300);
    assert!(r.fails.is_empty(), "{}", r.fails.join("\n"));
    assert!(r.forks > 0 && r.choices > 5, "{} forks, {} choices", r.forks, r.choices);
}

#[test]
#[ignore = "by hand"]
fn kept_in_world() {
    let i = std::env::var("WORLD").unwrap().parse().unwrap();
    assert_eq!(one(i, &mut Ran::default()), Ok(()));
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
