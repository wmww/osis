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
    /// (`World::fork`). Every other node holds `.0` first (a reader unless it keeps it in a blind
    /// store) by the first party's locator; `.3` draws for each, 5 bits a node in node order:
    /// which party it hears alone first, so it takes that side (bit 0); whether it lacks the
    /// second party's locator (bits 1-2 clear), so it may reach its side only through others;
    /// whether it is down through the fork and hears both parties later (bits 3-4 clear). Bits
    /// 15-16 clear, with two other nodes: the first keeps `.0` in a blind store, through which
    /// alone the second hears the second party first.
    Fork(usize, usize, usize, u32),
    /// Node `.0`, on a side of thing `.1`'s fork and no party to it, its role unchanged since,
    /// switches to the other side; one pending there takes a side.
    Switch(usize, usize),
    /// Admin `.0` lowers reader `.2` of thing `.1` to sync.
    Lower(usize, usize, usize),
    Write(usize, usize, usize),
    Clear(usize, usize, usize),
    Offline(usize),
    Restart(usize),
    Lose(usize),
    /// Node `.0`'s messages held back, on each connection from its first of kind `HELD[.1]`
    /// naming thing `.2`'s units (where it names units) on (`World::hold`), until a `Release`
    /// or the next delivery's instant ends.
    Hold(usize, usize, usize),
    /// What every hold held back is delivered (`World::release`).
    Release,
    /// A run with node `i`'s `.1`-th durable write failing so (`World::run_failing`): a power
    /// loss there (`Crash`), a failed write, or a failed sync.
    Device(usize, u64, Fault),
    Advance(u64),
    Run,
    Quiet,
}

/// The kinds a `Hold` stops at: entries and their asks, statements, opens and reports.
pub const HELD: [u64; 9] = [43, 42, 20, 48, 19, 52, 39, 41, 44];

/// Whether a history ends with `World::removed_never_held`. Interim
/// (issues/removed-holds-what-never-held-lacks.md): off, a removed node still holds
/// some of its thing's role commits.
pub const NEVER_HELD: bool = false;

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
    // of a forked thing, a party changes roles on its own side
    let admin = w.log.forks.get(&t).map_or(admin, |&(a, b)| [a, b][pick(2)]);
    let k = pick(super::ASPECTS.len());
    let writers: Vec<usize> = w.log.roles.get(&t).into_iter().flatten().filter(|(_, r)| **r >= Role::Write).map(|(j, _)| *j).collect();
    let held: Vec<usize> = w.log.roles.get(&t).into_iter().flatten().map(|(j, _)| *j).filter(|j| *j != admin).collect();
    let readers: Vec<usize> = w.readers(&t).into_iter().filter(|j| *j != admin).collect();
    let writer = if pick(5) == 0 || writers.is_empty() { i } else { writers[pick(writers.len())] };
    let forkable = FORKS && !w.log.forks.contains_key(&t);
    match pick(100) {
        0..3 => Step::Mint(i),
        3..4 => Step::Contact(i, pick(n)),
        4..6 if forkable => Step::Fork(ti, admin, (admin + 1 + pick(n - 1)) % n, pick(1 << 17) as u32),
        4..18 => Step::Share(admin, ti, pick(n), [Role::Sync, Role::Read, Role::Write, Role::Write, Role::Admin, Role::Admin][pick(6)].min(if FORKS { Role::Admin } else { Role::Write })),
        18..23 if !readers.is_empty() => Step::Lower(admin, ti, readers[pick(readers.len())]),
        18..28 if !held.is_empty() => Step::Remove(admin, ti, held[pick(held.len())]),
        18..28 => Step::Share(admin, ti, pick(n), Role::Write),
        28..58 => Step::Write(writer, ti, k),
        58..64 => Step::Clear(writer, ti, k),
        64..67 => Step::Offline(i),
        67..72 => Step::Hold(i, pick(HELD.len()), ti),
        72..73 => Step::Restart(i),
        73..74 => Step::Device(i, pick(4) as u64, Fault::Crash),
        74..78 => Step::Lose(i),
        78..82 => Step::Advance(1 + pick(3_600_000) as u64),
        82..88 => Step::Device(i, pick(3) as u64, [Fault::Fail, Fault::Unsynced][pick(2)]),
        88..92 if FORKS && w.log.forks.contains_key(&t) => Step::Switch(i, ti),
        88..92 => Step::Run,
        92..94 => Step::Release,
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
    let forked = |w: &World, t: usize| thing(w, t).filter(|t| w.log.forks.contains_key(t));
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
            } else if let Some(t) = forked(w, t) {
                side_share(w, i, t, j, role);
            }
        }
        Step::Remove(i, t, j) => {
            if let Some(t) = roles(w, t)
                && i != j
                && w.log.roles.get(&t).and_then(|r| r.get(&i)) == Some(&Role::Admin)
                && w.log.roles.get(&t).is_some_and(|r| r.contains_key(&j))
            {
                let _ = w.remove(i, t, j);
            } else if let Some(t) = forked(w, t) {
                side_lower(w, i, t, j, None);
            }
        }
        Step::Fork(t, a, b, bits) => {
            let n = w.nodes.len();
            let others: Vec<usize> = (0..n).filter(|i| ![a, b].contains(i)).collect();
            // a blind store bridging to the second party's side: the first other node keeps the
            // thing in a blind store holding the second party's locator, the next hears the second
            // party first through it alone (a contact of the store's, lacking the second's locator)
            let bridged = others.len() >= 2 && (bits >> 15) & 3 == 0;
            // per other node: the party it hears first, whether it holds the second's locator,
            // whether it is down
            let drawn = |k: usize| {
                let x = bits >> (5 * k);
                match (bridged, k) {
                    (true, 0) => (b, true, false),
                    (true, 1) => (b, false, false),
                    _ => ([a, b][(x & 1) as usize], x & 6 != 0, x & 24 == 0),
                }
            };
            if let Some(t) = roles(w, t)
                && a != b
                && (0..n).all(|i| up(w, i))
                && w.log.roles.get(&t).and_then(|r| r.get(&a)) == Some(&Role::Admin)
            {
                for i in 0..n {
                    w.online(i, true);
                }
                if w.log.roles.get(&t).and_then(|r| r.get(&b)) != Some(&Role::Admin) {
                    share(w, a, t, b, Role::Admin);
                }
                // the parties hear each other before the step's own grants, which they may not:
                // a second party yet to hear its own admin grant removes with no authority, so
                // makes no fork
                for i in 0..n {
                    w.online(i, i == a || i == b);
                }
                w.run();
                for i in 0..n {
                    w.online(i, true);
                }
                let role = |w: &World, c: usize| w.log.roles.get(&t).and_then(|r| r.get(&c)).copied();
                if bridged {
                    let (s, c) = (others[0], others[1]);
                    match role(w, s) {
                        None => share(w, a, t, s, Role::Sync),
                        Some(r) if r >= Role::Read => drop(w.lower(a, t, s, Some(Role::Sync))),
                        Some(_) => {}
                    }
                    if !w.log.contacts.contains(&(s, c)) {
                        let _ = w.contact(s, c);
                    }
                }
                for (k, &c) in others.iter().enumerate() {
                    if role(w, c).is_none() {
                        share(w, a, t, c, Role::Read);
                    }
                    if w.log.held.contains(&(t, c)) && drawn(k).1 {
                        let _ = w.hand(b, t, c);
                    }
                }
                if role(w, b) == Some(Role::Admin) {
                    for (k, &c) in others.iter().enumerate() {
                        w.online(c, !drawn(k).2);
                    }
                    if w.fork(t, a, b).is_ok() {
                        w.log.forked_down += others.iter().enumerate().filter(|(k, _)| drawn(*k).2).count();
                        // a node holding the fork pending later takes the side it heard first
                        w.log.answers.extend(others.iter().enumerate().map(|(k, &c)| ((t, c), drawn(k).0)));
                        // each reader up hears its first party alone, the second party's with the
                        // blind stores (first, so they carry that party's removal alone)
                        let stores: Vec<usize> = others.iter().copied().filter(|c| role(w, *c).is_some_and(|r| r < Role::Read)).collect();
                        let mut runs: Vec<(usize, usize)> = others.iter().enumerate().filter(|(k, c)| !drawn(*k).2 && !stores.contains(c)).map(|(k, c)| (drawn(k).0, *c)).collect();
                        runs.sort_by_key(|(p, _)| *p != b);
                        for (p, c) in runs {
                            for i in 0..n {
                                w.online(i, i == c || i == p || p == b && stores.contains(&i));
                            }
                            w.run();
                        }
                        for (k, &c) in others.iter().enumerate() {
                            w.online(c, !drawn(k).2);
                        }
                        w.online(a, false);
                        w.online(b, false);
                    }
                }
            }
        }
        Step::Switch(i, t) => {
            if let Some(t) = thing(w, t)
                && up(w, i)
                && let Some(&(a, b)) = w.log.forks.get(&t)
                && ![a, b].contains(&i)
                && !w.log.fork_changed.contains(&(t, i))
            {
                match w.log.sides[&t].get(&i) {
                    Some(&side) => w.choose_side(i, t, if side == a { b } else { a }),
                    // pending (no order): its user chooses, by the node's parity
                    None if w.pending(i, t) => w.choose_side(i, t, if i % 2 == 0 { a } else { b }),
                    None => {}
                }
            }
        }
        Step::Lower(i, t, j) => {
            if let Some(t) = roles(w, t)
                && i != j
                && w.log.roles.get(&t).and_then(|r| r.get(&i)) == Some(&Role::Admin)
                && w.log.roles.get(&t).and_then(|r| r.get(&j)).is_some_and(|r| *r >= Role::Read)
            {
                let _ = w.lower(i, t, j, Some(Role::Sync));
            } else if let Some(t) = forked(w, t) {
                side_lower(w, i, t, j, Some(Role::Sync));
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
        Step::Lose(i) => w.lose(i),
        Step::Hold(i, k, t) => {
            if let Some(&kind) = HELD.get(k) {
                w.hold(i, kind, thing(w, t));
            }
        }
        Step::Release => w.release(),
        Step::Device(i, n, f) => w.run_failing(i, n, f),
        Step::Advance(ms) => {
            w.release_at_idle();
            w.net.advance(ms);
        }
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
    if i != j
        && w.log.roles.get(&t).and_then(|r| r.get(&i)) == Some(&Role::Admin)
        && w.nodes[i].online
        && w.nodes[j].online
        && w.grant(i, t, j, role, osis::GrantOpts::default()).is_ok()
    {
        let r = w.hand(i, t, j);
        assert!(r.is_ok(), "node {j} granted {role:?} on {t} fails to redeem node {i}'s locator: {r:?}");
    }
}

/// Fork party `p` of `t` grants node `j` read or write (`role`, clamped) on its own side: `j` on
/// `p`'s side, or removed there (`j` is then on `p`'s side), or removed on the other party's
/// side. That last stays there: a node's side is the trust it recorded, which no grant on the
/// other side moves (notes/forks.md, Detection and sides), so it reads nothing and the log gives
/// it nothing.
fn side_share(w: &mut World, p: usize, t: osis::Tid, j: usize, role: Role) {
    let role = role.clamp(Role::Read, Role::Write);
    let (a, b) = w.log.forks[&t];
    let removed = w.log.side_removed.get(&(t, j)).copied().filter(|_| !w.log.sides[&t].contains_key(&j));
    if ![a, b].contains(&p) || [a, b].contains(&j) || !w.nodes[p].online || !w.nodes[j].online {
        return;
    }
    if removed.is_some_and(|q| q != p) {
        if w.granting(p, t, j, role, osis::GrantOpts::default()).is_ok() {
            w.log.fork_changed.insert((t, j));
        }
    } else if (removed == Some(p) || w.log.sides[&t].get(&j) == Some(&p) && !w.log.side_removed.contains_key(&(t, j)))
        && w.grant(p, t, j, role, osis::GrantOpts::default()).is_ok()
    {
        w.log.fork_changed.insert((t, j));
        w.log.sides.get_mut(&t).unwrap().insert(j, p);
        // one with no role there shares nothing with the party and does not look for it: it is told where to
        let dropped = w.log.dropped.entry((t, p)).or_default().remove(&j);
        if removed.is_some() || dropped {
            let r = w.hand(p, t, j);
            assert!(r.is_ok(), "node {j} granted {role:?} on {t} by fork party {p} fails to redeem its locator: {r:?}");
        }
    }
}

/// Fork party `p` of `t` removes node `j`, a reader on its side, or lowers it to sync (`to`):
/// on `p`'s side alone.
fn side_lower(w: &mut World, p: usize, t: osis::Tid, j: usize, to: Option<Role>) {
    let (a, b) = w.log.forks[&t];
    if [a, b].contains(&p)
        && ![a, b].contains(&j)
        && w.log.sides[&t].get(&j) == Some(&p)
        && w.log.roles.get(&t).and_then(|r| r.get(&j)).is_some_and(|r| *r >= Role::Read)
        && w.lower(p, t, j, to).is_ok()
    {
        w.log.fork_changed.insert((t, j));
        w.log.side_removed.insert((t, j), p);
        w.log.sides.get_mut(&t).unwrap().remove(&j);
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
    replay_on(world(seed, nodes), steps)
}

fn replay_on(mut w: World, steps: &[Step]) {
    for s in steps {
        osis::internals::base::testenv::checkpoint();
        play(&mut w, s);
    }
    w.quiet();
    w.check();
}

/// A script as a failing history prints it (`[Mint(1), Write(1, 0, 0), ...]`, the `Debug` of
/// `Vec<Step>`), parsed back. Panics on what it does not read.
pub fn parse(script: &str) -> Vec<Step> {
    let body = script.trim().trim_start_matches('[').trim_end_matches(']');
    let mut out = Vec::new();
    let mut rest = body;
    while !rest.trim().is_empty() {
        let r = rest.trim_start_matches([',', ' ', '\n']);
        let (name, args, tail) = match (r.find('('), r.find(',')) {
            (Some(p), c) if c.is_none_or(|c| p < c) => {
                let end = r[p..].find(')').map(|e| p + e).unwrap_or_else(|| panic!("no ')' after {r:?}"));
                (&r[..p], r[p + 1..end].split(',').map(str::trim).collect::<Vec<_>>(), &r[end + 1..])
            }
            (_, Some(c)) => (&r[..c], Vec::new(), &r[c..]),
            (_, None) => (r, Vec::new(), ""),
        };
        let n = |k: usize| -> u64 { args.get(k).and_then(|a| a.parse().ok()).unwrap_or_else(|| panic!("{name}: argument {k} of {args:?}")) };
        let u = |k: usize| n(k) as usize;
        let role = |k: usize| match args.get(k).copied() {
            Some("Sync") => Role::Sync,
            Some("Read") => Role::Read,
            Some("Write") => Role::Write,
            Some("Admin") => Role::Admin,
            a => panic!("{name}: no role {a:?}"),
        };
        let step = match name.trim() {
            "Contact" => Step::Contact(u(0), u(1)),
            "Mint" => Step::Mint(u(0)),
            "Share" => Step::Share(u(0), u(1), u(2), role(3)),
            "Remove" => Step::Remove(u(0), u(1), u(2)),
            "Fork" => Step::Fork(u(0), u(1), u(2), n(3) as u32),
            "Switch" => Step::Switch(u(0), u(1)),
            "Lower" => Step::Lower(u(0), u(1), u(2)),
            "Write" => Step::Write(u(0), u(1), u(2)),
            "Clear" => Step::Clear(u(0), u(1), u(2)),
            "Offline" => Step::Offline(u(0)),
            "Restart" => Step::Restart(u(0)),
            "Lose" => Step::Lose(u(0)),
            "Hold" => Step::Hold(u(0), u(1), u(2)),
            "Release" => Step::Release,
            "Device" => Step::Device(u(0), n(1), match args.get(2).copied() {
                Some("Fail") => Fault::Fail,
                Some("Crash") => Fault::Crash,
                Some("Unsynced") => Fault::Unsynced,
                a => panic!("Device: no fault {a:?}"),
            }),
            "Advance" => Step::Advance(n(0)),
            "Run" => Step::Run,
            "Quiet" => Step::Quiet,
            x => panic!("no step {x:?}"),
        };
        out.push(step);
        rest = tail;
    }
    out
}

/// What one history reached, for the coverage floors.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reached {
    /// Values written after a removal, judged by `no-taking-back`.
    pub after_removal: usize,
    /// Values superseded, judged by `crdt-ops`.
    pub superseded: usize,
    /// Durable writes failed.
    pub failed_writes: usize,
    /// Readers reached at the end only by a locator's route.
    pub by_locator: usize,
    /// Nodes on a fork's side beside its parties.
    pub sided: usize,
    /// Forks with nodes beside the parties on both sides.
    pub split: usize,
    /// Nodes reached on their side only through a blind store.
    pub through_store: usize,
    /// Nodes whose role a fork party changed on its side.
    pub side_changes: usize,
    /// Nodes down through a fork.
    pub forked_down: usize,
    /// Fork parties that had not received some role change of the other party's.
    pub partial: usize,
    /// Readers on a fork's side whose grant that side's party never received.
    pub dropped: usize,
    /// Messages held back and then delivered (`Step::Hold`).
    pub released: usize,
    /// (thing, node) pairs a lost role was judged against a twin (`World::removed_never_held`).
    pub never_held: usize,
}

/// One history of `steps` steps on `nodes` nodes from `seed`, ending quiet and checked, and what
/// it reached. A failure prints the steps played; under `OSIS_WORLD_SHRINK=1` it shrinks them
/// first, candidates side by side (`testenv::shrink_wide`), and prints the shrunk script.
pub fn history(seed: u64, nodes: usize, steps: usize) -> Reached {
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
        let never_held = if NEVER_HELD { w.removed_never_held() } else { 0 };
        let l = &w.log;
        let beside = |t: &osis::Tid, side: usize| l.sides[t].iter().filter(|(j, s)| **s == side && **j != side).map(|(j, _)| *j).collect::<Vec<_>>();
        let r = Reached {
            after_removal: l.after_removal.len(),
            superseded: l.superseded.len(),
            failed_writes: l.failed_writes,
            by_locator: l.things.iter().map(|(t, _)| w.readers(t).into_iter().filter(|i| w.reached(t, *i) && !w.reached_by(t, *i, false)).count()).sum(),
            sided: l.sides.values().map(|s| s.len() - 2).sum(),
            split: l.forks.iter().filter(|(t, (a, b))| !beside(t, *a).is_empty() && !beside(t, *b).is_empty()).count(),
            through_store: l.forks.iter().flat_map(|(t, (a, b))| [*a, *b].into_iter().flat_map(move |p| beside(t, p).into_iter().map(move |j| (t, p, j)))).filter(|&(t, p, j)| w.reached_on(t, j, p) && !w.reached_on_sided(t, j, p)).count(),
            side_changes: l.fork_changed.len(),
            forked_down: l.forked_down,
            partial: l.partial,
            dropped: l.dropped.iter().map(|((t, p), d)| d.iter().filter(|j| l.sides[t].get(*j) == Some(p)).count()).sum(),
            never_held,
            released: l.released,
        };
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
        // a storm's candidates each run to the storm cap: a lower one for them
        // (`ManualNet::storm_sooner`), and the shrunk script played at the full caps after
        let storm = msg.starts_with("manual net: a storm");
        let fails_at = |h: &[Step], sooner: bool| {
            let f = testenv::quiet_failure(|| {
                let w = world(seed, nodes);
                if sooner {
                    w.net.storm_sooner();
                }
                replay_on(w, h)
            });
            f.is_some_and(|f| testenv::failure_class(&f.msg) == class)
        };
        let found = |h: &[Step], tried: u64| eprintln!("seed {seed}: {} steps fail after {tried} candidates", h.len());
        let shrunk = testenv::shrink_wide(played.clone(), 300, |h| fails_at(h, storm), simpler, found);
        let full = if storm && !fails_at(&shrunk.steps, false) { "; NOT a storm at the full caps" } else { "" };
        eprintln!("seed {seed}: shrunk to {:?} ({} candidates{full})", shrunk.steps, shrunk.candidates);
    }
    std::panic::resume_unwind(p);
}

/// The driver's world size for `seed`: three nodes, or four at odd seeds, so two nodes beside a
/// fork's parties can take opposite sides.
pub fn nodes(seed: u64) -> usize {
    3 + (seed % 2) as usize
}
