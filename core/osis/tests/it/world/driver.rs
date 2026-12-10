//! The random driver: a seeded history of writes, sharing and faults on a small world, checked at
//! every quiet (notes/test-design.md, The world).

use super::World;
use osis::Role;

#[derive(Clone, Debug)]
pub enum Step {
    Mint(usize),
    Share(usize, usize, usize, Role),
    Remove(usize, usize, usize),
    Write(usize, usize, usize),
    Clear(usize, usize, usize),
    Offline(usize),
    Restart(usize),
    Lose(usize),
    Advance(u64),
    Run,
    Quiet,
}

/// Draws the next step for `w` (thing indices into `w.log.things`). Writes go mostly to a node the
/// log makes a writer, a fifth to any node (one removed meanwhile among them).
pub fn draw(w: &World, pick: &mut impl FnMut(usize) -> usize) -> Step {
    let n = w.nodes.len();
    let things = w.log.things.len();
    let i = pick(n);
    if things == 0 {
        return Step::Mint(i);
    }
    let ti = pick(things);
    let (t, admin) = w.log.things[ti];
    let k = pick(super::ASPECTS.len());
    let writers: Vec<usize> = w.log.roles.get(&t).into_iter().flatten().filter(|(_, r)| **r >= Role::Write).map(|(j, _)| *j).collect();
    let held: Vec<usize> = w.log.roles.get(&t).into_iter().flatten().map(|(j, _)| *j).filter(|j| *j != admin).collect();
    let writer = if pick(5) == 0 || writers.is_empty() { i } else { writers[pick(writers.len())] };
    match pick(100) {
        0..3 => Step::Mint(i),
        3..18 => Step::Share(admin, ti, pick(n), [Role::Read, Role::Write][pick(2)]),
        18..28 if !held.is_empty() => Step::Remove(admin, ti, held[pick(held.len())]),
        18..28 => Step::Share(admin, ti, pick(n), Role::Write),
        28..58 => Step::Write(writer, ti, k),
        58..64 => Step::Clear(writer, ti, k),
        64..70 => Step::Offline(i),
        70..74 => Step::Restart(i),
        74..78 => Step::Lose(i),
        78..82 => Step::Advance(1 + pick(3_600_000) as u64),
        82..94 => Step::Run,
        _ => Step::Quiet,
    }
}

/// Plays `s` on `w`. A step the API refuses (no role, the node down, a stranger) changes nothing:
/// the checks judge only what was done. A step naming a thing not minted (a shrunk script) is
/// skipped.
pub fn play(w: &mut World, s: &Step) {
    let up = |w: &World, i: usize| w.nodes[i].db.is_some();
    let thing = |w: &World, t: usize| w.log.things.get(t).map(|x| x.0);
    let writer = |w: &World, i: usize, t| up(w, i) && w.db(i).role_on(t).ok().flatten().is_some_and(|r| r >= Role::Write);
    match *s {
        Step::Mint(i) => drop(w.mint(i)),
        Step::Share(i, t, j, role) => {
            if let Some(t) = thing(w, t)
                && i != j
                && w.log.roles.get(&t).and_then(|r| r.get(&i)) == Some(&Role::Admin)
                && w.nodes[i].online
                && w.nodes[j].online
                // issues/regranted-locator-unanswered.md: a removed node granted again
                && !w.log.removed.get(&t).is_some_and(|r| r.contains(&j))
            {
                let _ = w.share(i, t, j, role);
            }
        }
        Step::Remove(i, t, j) => {
            if let Some(t) = thing(w, t)
                && i != j
                && w.log.roles.get(&t).and_then(|r| r.get(&i)) == Some(&Role::Admin)
                && w.log.roles.get(&t).is_some_and(|r| r.contains_key(&j))
            {
                let _ = w.remove(i, t, j);
            }
        }
        Step::Write(i, t, k) => {
            if let Some(t) = thing(w, t)
                && writer(w, i, t)
            {
                let _ = w.write(i, t, k);
            }
        }
        Step::Clear(i, t, k) => {
            if let Some(t) = thing(w, t)
                && writer(w, i, t)
            {
                let _ = w.clear(i, t, k);
            }
        }
        Step::Offline(i) => w.online(i, false),
        Step::Restart(i) => w.restart(i),
        Step::Lose(i) => w.net.lose_next_bytes_to(w.nodes[i].fab_index()),
        Step::Advance(ms) => w.net.advance(ms),
        Step::Run => w.run(),
        Step::Quiet => {
            w.quiet();
            w.check();
        }
    }
}

/// Simpler forms of a step, for shrinking.
fn simpler(s: &Step) -> Vec<Step> {
    match *s {
        Step::Restart(i) | Step::Offline(i) | Step::Lose(i) => vec![Step::Run, Step::Quiet, Step::Offline(i)].into_iter().filter(|x| format!("{x:?}") != format!("{s:?}")).collect(),
        Step::Advance(ms) if ms > 1 => vec![Step::Run, Step::Advance(ms / 2)],
        Step::Clear(i, t, k) => vec![Step::Write(i, t, k)],
        _ => Vec::new(),
    }
}

/// `steps` played on a fresh world of `nodes` nodes from `seed`, then quiet and checked.
pub fn replay(seed: u64, nodes: usize, steps: &[Step]) {
    let mut w = World::new(seed, nodes);
    for s in steps {
        play(&mut w, s);
    }
    w.quiet();
    w.check();
}

/// One history of `steps` steps on `nodes` nodes from `seed`, ending quiet and checked: how many
/// values written after a removal and values superseded the checks judged. A failure prints the
/// steps played; under `OSIS_WORLD_SHRINK=1` it shrinks them first and prints the shrunk script.
pub fn history(seed: u64, nodes: usize, steps: usize) -> (usize, usize) {
    use osis::internals::base::testenv;
    let mut w = World::new(seed, nodes);
    let mut pick = testenv::picker(seed);
    let mut played = Vec::new();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        for _ in 0..steps {
            let s = draw(&w, &mut pick);
            played.push(s.clone());
            play(&mut w, &s);
        }
        w.quiet();
        w.check();
    }));
    let Err(p) = r else { return (w.log.after_removal.len(), w.log.superseded.len()) };
    let msg = testenv::panic_message(&*p).to_string();
    let class = testenv::failure_class(&msg);
    eprintln!("seed {seed}: failed after {} steps: {played:?}", played.len());
    if testenv::u64_var("OSIS_WORLD_SHRINK") == Some(1) {
        let fails = |h: &[Step]| {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| replay(seed, nodes, h)));
            r.is_err_and(|p| testenv::failure_class(testenv::panic_message(&*p)) == class)
        };
        let shrunk = testenv::shrink(played.clone(), 300, fails, simpler, |_, _| {});
        eprintln!("seed {seed}: shrunk to {:?} ({} candidates)", shrunk.steps, shrunk.candidates);
    }
    std::panic::resume_unwind(p);
}
