//! What may be on some side of the forks held (spec/validity.md §5.3) against the sides themselves: what a node reads by the trust it came
//! to, and by every choice of its user from there. `FROM`, `WORLDS`: which.
use roles_model::model::*;
use roles_model::worlds::{world, LATE, MIXES, THING};
use roles_model::{Rng, Role};
use std::collections::BTreeSet;
type Grant = (Tid, Tid);
/// Whether an act, standing or undecided, is read as standing.
type Reads = fn((bool, bool)) -> bool;

const STANDS: Reads = |a| a.0;
const MAY: Reads = |a| a.0 || a.1;

/// Whether `g` gives `l` in the end, its givings read by `up` and its takings by `down`.
fn gives(w: &World, v: &Verdicts, (actor, on): Grant, l: Role, up: Reads, down: Reads) -> bool {
    let mut acts: Vec<_> = v.iter().filter(|(x, _)| w.on(x.0) == Some(on)).filter_map(|(&x, a)| match w.parts(x.0)[x.1] {
        Piece::Grant { actor: to, role, .. } if to == actor => Some(((w.commits[x.0].ts, w.commits[x.0].author, x), role, a.map(|a| a.unwrap_or_default()))),
        _ => None,
    }).collect();
    acts.sort_by_key(|a| a.0);
    acts.iter().fold(w.things[&on] == actor, |has, (_, role, [gives, takes])| *role >= l && up(*gives) || has && (*role >= l || !down(*takes)))
}

/// `v` by every choice from there, each once; none past `max`.
fn sides(w: &World, v: &View, max: usize) -> Option<Vec<View>> {
    let (mut seen, mut todo, mut out) = (BTreeSet::new(), vec![v.clone()], vec![]);
    while let Some(v) = todo.pop() {
        if !seen.insert(v.trust.clone()) { continue }
        if seen.len() > max { return None }
        let m = Model::new(w, &v);
        let r = m.read();
        todo.extend(r.s.loops.iter().chain(&r.s.decided).flat_map(|l| r.takings_of(l)).map(|x| View { trust: m.choose(x), ..v.clone() }));
        out.push(v);
    }
    Some(out)
}

/// Roles that a side gives, and those that may be: how many some rule leaves out, and how many no side gives.
#[derive(Default, Debug)]
struct Count { worlds: u64, sides: u64, given: u64, by_none: u64, left_out: u64, not_sure: u64, takings_strike: u64, givings_fall: u64, content: u64, content_by_none: u64 }

/// World `i`, heard batch by batch in some order.
fn one(i: u64, n: &mut Count) {
    let mut r = Rng::thread(0x51de, i as usize);
    let mix = &MIXES[i as usize % MIXES.len()];
    let more = 2 + r.below(9);
    let mut w = world(&mut r, mix, more);
    // mostly with two that revoke each other
    if r.below(5) > 0 {
        for (by, of) in [(1, 2), (2, 1)] {
            let (Some(k), true) = (w.actors.get(&by).and_then(|k| k.0), w.actors.contains_key(&of)) else { continue };
            let list: Set = (0..w.commits.len()).filter(|_| r.below(2) == 0).collect();
            let ts = 2 + r.below(LATE as usize) as u64;
            w.commits.push(Commit { author: by, keys: [k].into(), ts, kind: Kind::On { on: THING, parts: vec![Piece::Grant { actor: of, role: Role::None, flag: false, list: Some(list) }], names: Set::new(), against: Set::new() } });
        }
    }
    let (mut v, mut left, mut now) = (View::default(), (0..w.commits.len()).collect::<Vec<Id>>(), 0);
    let much = 1 + r.below(w.commits.len());
    while !left.is_empty() {
        now += 1 + r.below(9) as u64;
        for _ in 0..much.min(left.len()) { let k = r.below(left.len().min(4)); v.held.insert(left.remove(k), now); }
        let m = Model::new(&w, &v);
        (v.trust, v.keys) = (m.stood(), m.goes_by());
    }
    let m = Model::new(&w, &v);
    if m.unsure().is_empty() { return }
    let Some(all) = sides(&w, &v, 40) else { return };
    let (open, mut on) = (m.verdicts(true), vec![]);
    for v in &all {
        let m = Model::new(&w, v);
        on.push((m.undecided(), m.verdicts(false), m.contents()));
    }
    n.worlds += 1;
    n.sides += on.len() as u64;
    let gs: Vec<Grant> = w.things.keys().flat_map(|&t| w.actors.keys().map(move |&a| (a, t))).collect();
    for ((g, l), (sure, may)) in m.sides(&gs) {
        // (one still pending is on no side)
        let has: Vec<bool> = on.iter().filter(|x| !x.0.contains(&g.1)).map(|x| gives(&w, &x.1, g, l, STANDS, STANDS)).collect();
        let by = |up, down| gives(&w, &open, g, l, up, down);
        assert_eq!((sure, may), (by(STANDS, MAY), by(MAY, STANDS)), "world {i}: {g:?} {l:?}");
        let given = has.contains(&true);
        n.given += u64::from(given);
        n.by_none += u64::from(may && !given);
        n.takings_strike += u64::from(given && !by(MAY, MAY));
        n.givings_fall += u64::from(given && !by(STANDS, STANDS));
        for (bad, of) in [(given && !may, &mut n.left_out), (sure && has.contains(&false), &mut n.not_sure)] {
            if bad { *of += 1; println!("world {i}: {g:?} {l:?}: sure {sure}, may {may}, on the sides {has:?}"); }
        }
    }
    for (x, was) in &open {
        for (k, was) in was.iter().enumerate().filter_map(|(k, a)| Some((k, (*a)?))) {
            // (what it gives, what it takes)
            let has: Vec<bool> = on.iter().filter(|o| !o.0.contains(&w.on(x.0).unwrap())).filter_map(|o| Some(o.1[x][k]?.0)).collect();
            for (bad, of) in [(!MAY(was) && has.contains(&true), &mut n.left_out), (STANDS(was) && has.contains(&false), &mut n.not_sure)] {
                if bad { *of += 1; println!("world {i}: act {k} of {x:?}: open {was:?}, on the sides {has:?}"); }
            }
        }
    }
    for ((x, l), (sure, may)) in m.content_sides() {
        let has: Vec<bool> = on.iter().filter(|o| !o.0.contains(&w.on(x.0).unwrap())).map(|o| o.2[&x].0.contains(&l)).collect();
        let given = has.contains(&true);
        n.content += u64::from(given);
        n.content_by_none += u64::from(may && !given);
        for (bad, of) in [(given && !may, &mut n.left_out), (sure && has.contains(&false), &mut n.not_sure)] {
            if bad { *of += 1; println!("world {i}: content {x:?} at {l:?}: sure {sure}, may {may}, on the sides {has:?}"); }
        }
    }
}

fn env(name: &str, or: u64) -> u64 { std::env::var(name).ok().and_then(|x| x.parse().ok()).unwrap_or(or) }

#[test]
fn no_side_gives_what_may_not_be() {
    let (from, worlds) = (env("FROM", 0), env("WORLDS", 600));
    let mut c = Count::default();
    (from..from + worlds).for_each(|i| one(i, &mut c));
    println!("{c:?}");
    assert_eq!((c.left_out, c.not_sure), (0, 0));
    // what a narrower rule leaves out is found: by which an undecided taking strikes, or an undecided giving does not give
    assert!(c.takings_strike > 0 && c.givings_fall > 0, "{c:?}");
}
