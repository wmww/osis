//! The random driver: a seeded history of writes, sharing and faults on a small world, checked at
//! every quiet (notes/test-design.md, The world).

use super::World;
use osis::Role;
use osis::internals::Fault;

#[derive(Clone, Debug)]
pub enum Step {
    /// Node `.1` becomes a contact of node `.0` (it can dial it).
    Contact(usize, usize),
    Mint(usize),
    Share(usize, usize, usize, Role),
    Remove(usize, usize, usize),
    /// Admin `.1` of thing `.0` and node `.2`, made an admin, cut off, remove each other
    /// (`World::fork`); every other node is a reader of `.0` first, holding both parties'
    /// locators, and hears party `.3` (0 or 1) first, so it takes a side.
    Fork(usize, usize, usize, usize),
    /// Node `.0`, on a side of thing `.1`'s fork and no party to it, switches to the other side.
    Switch(usize, usize),
    /// Admin `.0` lowers reader `.2` of thing `.1` to sync.
    Lower(usize, usize, usize),
    Write(usize, usize, usize),
    Clear(usize, usize, usize),
    Offline(usize),
    Restart(usize),
    Lose(usize),
    /// A run with node `i`'s `.1`-th durable write failing so (`World::run_failing`): a power
    /// loss there (`Crash`), a failed write, or a failed sync.
    Device(usize, u64, Fault),
    Advance(u64),
    Run,
    Quiet,
}

/// Whether the driver gives admin beside the minting one, forks things (`Step::Fork`) and
/// switches sides (`Step::Switch`).
pub const FORKS: bool = true;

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
    let readers: Vec<usize> = w.readers(&t).into_iter().filter(|j| *j != admin).collect();
    let writer = if pick(5) == 0 || writers.is_empty() { i } else { writers[pick(writers.len())] };
    let forkable = FORKS && !w.log.forks.contains_key(&t);
    match pick(100) {
        0..3 => Step::Mint(i),
        3..4 => Step::Contact(i, pick(n)),
        4..6 if forkable => Step::Fork(ti, admin, (admin + 1 + pick(n - 1)) % n, pick(2)),
        4..18 => Step::Share(admin, ti, pick(n), [Role::Sync, Role::Read, Role::Write, Role::Write, Role::Admin, Role::Admin][pick(6)].min(if FORKS { Role::Admin } else { Role::Write })),
        18..23 if !readers.is_empty() => Step::Lower(admin, ti, readers[pick(readers.len())]),
        18..28 if !held.is_empty() => Step::Remove(admin, ti, held[pick(held.len())]),
        18..28 => Step::Share(admin, ti, pick(n), Role::Write),
        28..58 => Step::Write(writer, ti, k),
        58..64 => Step::Clear(writer, ti, k),
        64..70 => Step::Offline(i),
        70..72 => Step::Restart(i),
        72..74 => Step::Device(i, pick(4) as u64, Fault::Crash),
        74..78 => Step::Lose(i),
        78..82 => Step::Advance(1 + pick(3_600_000) as u64),
        82..88 => Step::Device(i, pick(3) as u64, [Fault::Fail, Fault::Unsynced][pick(2)]),
        88..92 if FORKS && w.log.forks.contains_key(&t) => Step::Switch(i, ti),
        88..94 => Step::Run,
        _ => Step::Quiet,
    }
}

/// Plays `s` on `w`. A step the API refuses (no role, the node down, a stranger) changes nothing:
/// the checks judge only what was done; but a grantee fails to redeem its granter's locator
/// only as a failure. A step naming a thing not minted (a shrunk script) is
/// skipped.
pub fn play(w: &mut World, s: &Step) {
    let up = |w: &World, i: usize| w.nodes[i].db.is_some();
    let thing = |w: &World, t: usize| w.log.things.get(t).map(|x| x.0);
    // a forked thing's roles change no more
    let roles = |w: &World, t: usize| thing(w, t).filter(|t| !w.log.forks.contains_key(t));
    let writer = |w: &World, i: usize, t| up(w, i) && w.db(i).role_on(t).ok().flatten().is_some_and(|r| r >= Role::Write);
    match *s {
        Step::Mint(i) => drop(w.mint(i)),
        Step::Contact(i, j) => {
            if i != j && !w.log.contacts.contains(&(i, j)) && up(w, i) && up(w, j) && w.nodes[i].online && w.nodes[j].online {
                let _ = w.contact(i, j);
            }
        }
        Step::Share(i, t, j, role) => {
            if let Some(t) = roles(w, t) {
                share(w, i, t, j, role);
            }
        }
        Step::Remove(i, t, j) => {
            if let Some(t) = roles(w, t)
                && i != j
                && w.log.roles.get(&t).and_then(|r| r.get(&i)) == Some(&Role::Admin)
                && w.log.roles.get(&t).is_some_and(|r| r.contains_key(&j))
            {
                let _ = w.remove(i, t, j);
            }
        }
        Step::Fork(t, a, b, first) => {
            let others = |w: &World| (0..w.nodes.len()).filter(|i| ![a, b].contains(i)).collect::<Vec<_>>();
            if let Some(t) = roles(w, t)
                && a != b
                && (0..w.nodes.len()).all(|i| up(w, i))
                && w.log.roles.get(&t).and_then(|r| r.get(&a)) == Some(&Role::Admin)
            {
                for i in 0..w.nodes.len() {
                    w.online(i, true);
                }
                if w.log.roles.get(&t).and_then(|r| r.get(&b)) != Some(&Role::Admin) {
                    share(w, a, t, b, Role::Admin);
                }
                // every other node a reader linked to both parties: each takes a side
                for c in others(w) {
                    if !w.log.roles.get(&t).is_some_and(|r| r.contains_key(&c)) {
                        share(w, a, t, c, Role::Read);
                    }
                    if w.log.held.contains(&(t, c)) {
                        let _ = w.hand(b, t, c);
                    }
                }
                if w.log.roles.get(&t).and_then(|r| r.get(&b)) == Some(&Role::Admin) && w.fork(t, a, b).is_ok() {
                    // the others hear one party's removal first, so take its side
                    w.online([a, b][first], true);
                    w.run();
                }
            }
        }
        Step::Switch(i, t) => {
            if let Some(t) = thing(w, t)
                && up(w, i)
                && let Some(&(a, b)) = w.log.forks.get(&t)
                && ![a, b].contains(&i)
                && let Some(&side) = w.log.sides[&t].get(&i)
            {
                w.choose_side(i, t, if side == a { b } else { a });
            }
        }
        Step::Lower(i, t, j) => {
            if let Some(t) = roles(w, t)
                && i != j
                && w.log.roles.get(&t).and_then(|r| r.get(&i)) == Some(&Role::Admin)
                && w.log.roles.get(&t).and_then(|r| r.get(&j)).is_some_and(|r| *r >= Role::Read)
            {
                let _ = w.lower(i, t, j, Some(Role::Sync));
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
        Step::Device(i, n, f) => w.run_failing(i, n, f),
        Step::Advance(ms) => w.net.advance(ms),
        Step::Run => w.run(),
        Step::Quiet => {
            w.quiet();
            w.check();
        }
    }
}

/// Admin `i` grants node `j` `role` on `t` and hands it a locator, both online. A grantee fails
/// to redeem its granter's locator only as a failure.
fn share(w: &mut World, i: usize, t: osis::Tid, j: usize, role: Role) {
    // Interim (issues/regranted-writer-stops-syncing.md): no grant to a node removed or
    // lowered on the thing
    let regrant = w.log.removed.get(&t).is_some_and(|r| r.contains(&j));
    if !regrant
        && i != j
        && w.log.roles.get(&t).and_then(|r| r.get(&i)) == Some(&Role::Admin)
        && w.nodes[i].online
        && w.nodes[j].online
        && w.grant(i, t, j, role, osis::GrantOpts::default()).is_ok()
    {
        let r = w.hand(i, t, j);
        assert!(r.is_ok(), "node {j} granted {role:?} on {t} fails to redeem node {i}'s locator: {r:?}");
    }
}

/// Simpler forms of a step, for shrinking.
fn simpler(s: &Step) -> Vec<Step> {
    match *s {
        Step::Restart(i) | Step::Offline(i) | Step::Lose(i) | Step::Device(i, _, _) => vec![Step::Run, Step::Quiet, Step::Offline(i)].into_iter().filter(|x| format!("{x:?}") != format!("{s:?}")).collect(),
        Step::Advance(ms) if ms > 1 => vec![Step::Run, Step::Advance(ms / 2)],
        Step::Clear(i, t, k) => vec![Step::Write(i, t, k)],
        _ => Vec::new(),
    }
}

/// A driver's world: `nodes` nodes from `seed`, contacts drawn, each clock up to half `MAX_DRIFT_MS` off the
/// world's either way (within it, no node's writes wait on a clock: a clock past it is
/// `promises::a_clock_far_ahead_delays_only_its_own_writes`).
pub fn world(seed: u64, nodes: usize) -> World {
    let mut w = World::strangers(seed, nodes);
    let mut pick = osis::internals::base::testenv::picker(seed);
    // each node a contact of each other at one in four: mostly strangers to begin with
    for i in 0..nodes {
        for j in (0..nodes).filter(|j| *j != i) {
            if pick(4) == 0 {
                w.contact(i, j).unwrap();
            }
        }
    }
    w.run();
    let half = osis::internals::base::format::MAX_DRIFT_MS / 2;
    for i in 0..nodes {
        w.skew(i, pick(2 * half as usize + 1) as i64 - half as i64);
    }
    w
}

/// `steps` played on a fresh world of `nodes` nodes from `seed`, then quiet and checked.
pub fn replay(seed: u64, nodes: usize, steps: &[Step]) {
    let mut w = world(seed, nodes);
    for s in steps {
        osis::internals::base::testenv::checkpoint();
        play(&mut w, s);
    }
    w.quiet();
    w.check();
}

/// One history of `steps` steps on `nodes` nodes from `seed`, ending quiet and checked: how many
/// values written after a removal and values superseded the checks judged, durable writes
/// failed, readers reached at the end only by a locator's route, and nodes put on a fork's side
/// beside its parties. A failure prints the
/// steps played; under `OSIS_WORLD_SHRINK=1` it shrinks them first and prints the shrunk script.
pub fn history(seed: u64, nodes: usize, steps: usize) -> (usize, usize, usize, usize, usize) {
    use osis::internals::base::testenv;
    let mut pick = testenv::picker(testenv::seed_at(&[seed, 1]));
    let mut played = Vec::new();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut w = world(seed, nodes);
        for _ in 0..steps {
            let s = draw(&w, &mut pick);
            played.push(s.clone());
            testenv::checkpoint();
            play(&mut w, &s);
        }
        w.quiet();
        w.check();
        let by_locator = w.log.things.iter().map(|(t, _)| w.readers(t).into_iter().filter(|i| w.reached(t, *i) && !w.reached_by(t, *i, false)).count()).sum();
        // nodes put on a side of a fork beside its parties
        let sided = w.log.sides.values().map(|s| s.len() - 2).sum();
        let r = (w.log.after_removal.len(), w.log.superseded.len(), w.log.failed_writes, by_locator, sided);
        // the nodes' end checks (index, verdicts, rows) run as they close: a failure there is
        // the history's too, printed and shrunk
        drop(w);
        r
    }));
    let p = match r {
        Ok(r) => return r,
        Err(p) => p,
    };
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
