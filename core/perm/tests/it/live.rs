//! What a node reads kept as commits come and go, batch by batch, with choices, against the model after every move
//! (spec/validity.md, Determined; §5.1; spec/actors.md §3 to §5).

use crate::common::{self, compare, give, part, place, start, trust, uncid};
use osis_perm::{Changed, Content, Perm, RequestRoles, Side, Verdict, WriteId};
use roles_model::model::{self as m, Id, Kind, Model, Piece, View, World};
use roles_model::{worlds, Rng, Role};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Debug)]
pub struct Ran {
    pub fails: Vec<String>,
    pub moves: u64,
    pub forks: u64,
    pub key_forks: u64,
    pub choices: u64,
    pub hidden: u64,
}

type Reads = BTreeMap<WriteId, (Option<Content>, Option<RequestRoles>)>;

fn reads(p: &Perm) -> Reads {
    p.contents().keys().map(|id| (*id, (p.content(id), p.request_roles(id)))).collect()
}

/// Every held delta whose verdict moved is among those the update reached.
fn told(p: &Perm, was: &Reads, ch: &Changed) -> Result<(), String> {
    let reached = p.reached(ch);
    match reads(p).iter().find(|(id, c)| was.get(id) != Some(c) && !reached.contains(id)) {
        Some((id, c)) => Err(format!("{:?} reads {c:?}, was {:?}, and is not told: {ch:?}", part(id), was.get(id))),
        None => Ok(()),
    }
}

fn say(w: &World) -> String {
    w.actors.iter().map(|(a, k)| format!("actor {a}: {k:?}\n")).chain(w.commits.iter().enumerate().map(|(i, c)| format!("{i}: at {} by {} with {:?}: {:?}\n", c.ts, c.author, c.keys, c.kind))).chain([format!("puts out {:?}, hands over to {:?}\n", w.puts, w.to)]).collect()
}

/// World `i`, its commits coming in some order, some of them going again.
fn one(i: u64, out: &mut Ran) -> Result<(), String> {
    let mut rng = Rng::thread(0x11fe, i as usize);
    let mix = &worlds::MIXES[(i % worlds::MIXES.len() as u64) as usize];
    let n = 2 + rng.below(9);
    let w = worlds::world(&mut rng, mix, n);
    let base = mix.actors - 1;
    let mut p = start(&w);
    let mut v = View::default();
    let mut now = 1;
    for c in 0..base {
        v.held.insert(c, now);
    }
    give(&mut p, &w, &(0..base).map(|c| (c, 1)).collect::<Vec<_>>(), &[]);
    let fail = |e: String, v: &View| format!("{e}\nheld {:?} trust {:?} keys {:?} taken {:?}\n{}", v.held, v.trust, v.keys, v.taken, say(&w));
    look(&w, &mut v, &mut p, true).map_err(|e| fail(e, &v))?;
    let mut left: Vec<Id> = (base..w.commits.len()).collect();
    // (mostly by date, so that much is had in time)
    if rng.below(3) > 0 {
        left.sort_by_key(|&c| std::cmp::Reverse(w.commits[c].ts));
    }
    let much = if rng.below(4) == 0 { 6 } else { 1 };
    while !left.is_empty() {
        let moves = 1 + rng.below(4) / 3;
        for k in 1..=moves {
            now += rng.below(9) as u64;
            let mut came = vec![];
            for _ in 0..much + rng.below(3) / 2 {
                let i = if rng.below(4) == 0 { rng.below(left.len().max(1)) } else { left.len().saturating_sub(1) };
                if i < left.len() {
                    came.push((left.remove(i), now));
                }
            }
            let gone: Vec<Id> = if v.held.len() > base && rng.below(7) == 0 { v.held.keys().copied().filter(|&c| c >= base).nth(rng.below(v.held.len() - base)).into_iter().collect() } else { vec![] };
            for g in &gone {
                v.held.remove(g);
                if rng.below(2) == 0 {
                    left.push(*g);
                }
            }
            v.held.extend(came.iter().copied());
            let was = reads(&p);
            let ch = give(&mut p, &w, &came, &gone);
            out.moves += 1;
            told(&p, &was, &ch).map_err(|e| fail(e, &v))?;
            look(&w, &mut v, &mut p, k == moves).map_err(|e| fail(format!("came {came:?} gone {gone:?}: {e}"), &v))?;
        }
        out.hidden += u64::from(!p.hidden().is_empty());
        let f = p.forks();
        out.forks += u64::from(!f.open.is_empty());
        out.key_forks += u64::from(!f.keys.is_empty());
        let l: Vec<&BTreeSet<WriteId>> = f.open.iter().chain(&f.settled).collect();
        let was = reads(&p);
        let ch = match rng.below(9) {
            0 | 1 if !l.is_empty() => {
                let l: Vec<&WriteId> = l[rng.below(l.len())].iter().collect();
                let x = *l[rng.below(l.len())];
                v.trust = Model::new(&w, &v).choose(place(&p, &x));
                p.choose(&BTreeSet::from([x]))
            }
            2 | 3 if !f.keys.is_empty() => {
                let l: Vec<_> = f.keys[rng.below(f.keys.len())].rivals.iter().collect();
                let s = l[rng.below(l.len())];
                let s0 = uncid(&(*s).into());
                let [line, all] = Model::new(&w, &v).line(w.commits[s0].author, s0);
                v.keys.retain(|x| !all.contains(x));
                v.keys.extend(line);
                p.choose_keys(s)
            }
            4 if !p.hidden().is_empty() => {
                let c = *p.hidden().iter().next().unwrap();
                v.taken.insert(uncid(&c));
                p.take_as_authored(c)
            }
            _ => continue,
        };
        out.choices += 1;
        told(&p, &was, &ch).map_err(|e| fail(e, &v))?;
        look(&w, &mut v, &mut p, true).map_err(|e| fail(format!("a choice: {e}"), &v))?;
    }
    // opened again from what it keeps, given what it held in two updates
    let mut again = start(&w);
    again.resume(p.kept());
    let (a, b): (Vec<_>, Vec<_>) = v.held.iter().map(|(c, t)| (*c, *t)).partition(|x| x.0 % 2 == 0);
    give(&mut again, &w, &a, &[]);
    give(&mut again, &w, &b, &[]);
    again.end_batch();
    if let Some(e) = compare(&Model::new(&w, &v), &again) {
        return Err(fail(format!("opened again from {:?}: {e}", p.kept()), &v));
    }
    Ok(())
}

/// Holds `p` to the model, and where a batch `ends`, both again after its end: by the same model where nothing it trusts or goes by moved.
fn look(w: &World, v: &mut View, p: &mut Perm, ends: bool) -> Result<(), String> {
    let m = Model::new(w, v);
    if let Some(e) = compare(&m, p) {
        return Err(format!("perm trusts {:?}: {e}", trust(p)));
    }
    if !ends {
        return Ok(());
    }
    p.end_batch();
    let (trusts, goes_by) = (m.stood(), m.goes_by());
    let read = m.read();
    let asked = read.takings_of(&(0..read.case.needs.len()).collect::<Vec<usize>>());
    // (each knows some of what a succession may take by its date that nothing asks for)
    let (ours, dated) = (trust(p), |x: &(Id, usize)| x.1 >= 100 || (60..80).contains(&x.1));
    if ours.iter().any(|x| asked.contains(x) && !trusts.contains(x)) || trusts.iter().any(|x| !dated(x) && !ours.contains(x)) {
        return Err(format!("trusts {ours:?}, the model {trusts:?}"));
    }
    let keys: BTreeSet<Id> = p.actors().trust().map(|s| uncid(&s.into())).collect();
    if keys != goes_by {
        return Err(format!("goes by {keys:?}, the model {goes_by:?}"));
    }
    let wrong = if (&trusts, &goes_by) == (&v.trust, &v.keys) {
        compare(&m, p)
    } else {
        (v.trust, v.keys) = (trusts, goes_by);
        compare(&Model::new(w, v), p)
    };
    wrong.map_or(Ok(()), |e| Err(format!("at the end of a batch: {e}")))
}

fn run(from: u64, n: u64) -> Ran {
    let mut out = Ran::default();
    for i in from..from + n {
        if let Err(e) = one(i, &mut out) {
            out.fails.push(format!("world {i}: {e}"));
            if out.fails.len() == 2 {
                break;
            }
        }
    }
    out
}

// spec/permissions.md §2.3: a grant write without a list only gives. By anybody, at any date, to one who made no role commit there: all that
// counted counts still.
#[test]
fn what_gives_takes_nothing() {
    let (mut gave, mut stood) = (0, 0);
    for i in 0..1500 {
        let mut rng = Rng::thread(0x91fe, i);
        let mix = &worlds::MIXES[i % worlds::MIXES.len()];
        let n = 2 + rng.below(9);
        let mut w = worlds::world(&mut rng, mix, n);
        let all: Vec<(Id, u64)> = (0..w.commits.len()).map(|c| (c, 1 + rng.below(40) as u64)).collect();
        let mut p = start(&w);
        give(&mut p, &w, &all, &[]);
        p.end_batch();
        let on = *w.things.keys().nth(rng.below(w.things.len())).unwrap();
        let free = |a: &u32| !w.commits.iter().any(|c| c.author == *a && matches!(&c.kind, Kind::On { on: t, parts, against, .. } if *t == on && (!against.is_empty() || parts.iter().any(|p| matches!(p, Piece::Grant { .. })))));
        let Some(to) = w.actors.keys().copied().find(free) else { continue };
        let by = *w.actors.keys().filter(|a| **a != to).nth(rng.below(w.actors.len() - 1)).unwrap();
        let k = w.actors[&by];
        let role = [Role::Sync, Role::Read, Role::Write, Role::Admin][rng.below(4)];
        w.commits.push(m::Commit { author: by, keys: [k.0.unwrap(), k.1].into(), ts: 1 + rng.below(40) as u64, kind: Kind::On { on, parts: vec![Piece::Grant { actor: to, role, flag: rng.below(2) == 0, list: None }], names: Default::default(), against: Default::default() } });
        let new = w.commits.len() - 1;
        let counts = |p: &Perm| {
            let texts = p.contents().into_iter().filter(|x| x.1 == Content::Valid).map(|x| x.0);
            let acts = p.verdicts(false).into_iter().filter(|x| x.1.contains(&Some(Verdict::Stands))).map(|x| x.0);
            let roles = w.actors.keys().map(|a| (*a, p.role(&common::act(*a), &common::tid(on), None, Side::Own))).collect::<BTreeMap<_, _>>();
            (texts.chain(acts).collect::<BTreeSet<WriteId>>(), roles)
        };
        let was = counts(&p);
        give(&mut p, &w, &[(new, 50)], &[]);
        let now = counts(&p);
        gave += usize::from(p.applies(&WriteId(common::cid(new), 0)) == Some(true));
        stood += was.0.len();
        assert!(was.0.is_subset(&now.0) && was.1.iter().all(|(a, r)| now.1[a] >= *r), "world {i}: {:?}\n{}", was.0.difference(&now.0).map(part).collect::<Vec<_>>(), say(&w));
    }
    assert!(gave > 100 && stood > 1000, "{gave} {stood}");
}

// spec/validity.md §1.2: writes of one ms go by their authors' IDs, so the model's actors must sort as osis-perm's do, the public among them.
#[test]
fn actors_sort_as_the_models_do() {
    assert!((m::PUBLIC..9).is_sorted_by(|a, b| common::act(*a) < common::act(*b)));
}

// spec/validity.md §1, §5; spec/actors.md §3 to §5
#[test]
fn kept_as_the_model_reads_it() {
    let r = run(0, 400);
    assert!(r.fails.is_empty(), "{}", r.fails.join("\n"));
    println!("{r:?}");
    assert!(r.forks > 0 && r.key_forks > 0 && r.choices > 5 && r.hidden > 0, "{r:?}");
}

#[test]
#[ignore = "by hand: WORLD"]
fn kept_in_world() {
    let i = std::env::var("WORLD").unwrap().parse().unwrap();
    if let Err(e) = one(i, &mut Ran::default()) {
        panic!("{e}");
    }
}

#[test]
#[ignore = "property"]
fn kept_as_the_model_reads_it_large() {
    let n: u64 = std::env::var("WORLDS").ok().and_then(|x| x.parse().ok()).unwrap_or(200_000);
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get() as u64);
    let each = n / cores;
    let hs: Vec<_> = (0..cores).map(|k| std::thread::spawn(move || run(1_000_000 + k * each, each))).collect();
    let r: Vec<Ran> = hs.into_iter().map(|h| h.join().unwrap()).collect();
    let sum = |f: fn(&Ran) -> u64| r.iter().map(f).sum::<u64>();
    println!("{n} worlds: {} moves, {} open forks, {} of keys, {} choices, {} with something hidden", sum(|r| r.moves), sum(|r| r.forks), sum(|r| r.key_forks), sum(|r| r.choices), sum(|r| r.hidden));
    let fails: Vec<&String> = r.iter().flat_map(|r| &r.fails).collect();
    fails.iter().filter_map(|x| x.lines().next()).for_each(|x| println!("{x}"));
    assert!(fails.is_empty(), "{} failing threads; the shortest:\n{}", r.iter().filter(|r| !r.fails.is_empty()).count(), fails.iter().min_by_key(|x| x.len()).unwrap());
}

