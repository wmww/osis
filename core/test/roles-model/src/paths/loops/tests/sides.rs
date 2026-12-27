//! What may be on some side (spec/validity.md §5.3) against the sides themselves: every reading a user's choices lead
//! to from nothing trusted.

use super::worlds::{any_world, mostly_removals};
use super::*;
use crate::{Findings, Rng};
use Role::{Read, Write};

/// The trust sets of every side of what `held` holds, up to `max`; none past that.
fn sides(w: &World, held: &Set, max: usize) -> Option<Vec<View>> {
    let (mut seen, mut todo, mut out) = (BTreeSet::new(), vec![View { held: held.clone(), trust: Set::new() }], vec![]);
    while let Some(v) = todo.pop() {
        if !seen.insert(v.trust.clone()) {
            continue;
        }
        if seen.len() > max {
            return None;
        }
        let open = open_loops(w, &LOOPS, &v);
        if open.is_empty() {
            out.push(v.clone());
        }
        todo.extend(open.iter().flatten().map(|&r| choose_loop(w, &LOOPS, &v, r)));
    }
    Some(out)
}

/// Admins of one thing, two of whom removed each other, and what they and others then did there.
fn quarrel(rng: &mut Rng, acts: usize) -> World {
    let mut w = World::new(&[(1, A)]);
    let g: Vec<Id> = (2..=4).map(|p| w.grant(1, 1, &[], A, p, Admin, &[])).collect();
    w.grant(1, 10, &[], A, 2, Out, &[]);
    w.grant(2, 11, &[], A, 1, Out, &g);
    for k in 0..acts {
        let (by, to) = (1 + rng.below(6) as Thing, 1 + rng.below(6) as Thing);
        let role = [Out, Out, Read, Write, Admin][rng.below(5)];
        let ts = if rng.below(4) == 0 { 2 + rng.below(30) as u32 } else { 12 + k as u32 };
        let some = rng.below(3);
        let l: Vec<Id> = w.through((to, A), |i| w.commits[i].ts <= ts).into_iter().filter(|_| rng.below(2) < some).collect();
        let mut k = Kind::set(to, role).listing(list(&l));
        if rng.below(5) == 0 { k = k.may_grant(); }
        if rng.below(8) == 0 { k = k.until(ts + rng.below(9) as u32); }
        match rng.below(6) {
            0 => { w.content(by, ts, &[], A); }
            _ => { let i = w.push(by, ts, &[], A, k); if rng.below(5) == 0 && role > Out { w.unlisted.insert(i); } }
        }
    }
    w
}

/// As `quarrel`, over an account M that holds a role on A: what removes a link of a path through M is on either.
fn through(rng: &mut Rng, acts: usize) -> World {
    const M: Thing = 7;
    let mut w = World::new(&[(1, M), (1, A)]);
    let g: Vec<Id> = (2..=3).map(|p| w.grant(1, 1, &[], M, p, Admin, &[])).collect();
    w.grant(1, 1, &[], A, M, Admin, &[]);
    w.grant(1, 1, &[], A, 3, Admin, &[]);
    w.grant(1, 10, &[], M, 2, Out, &[]);
    if rng.below(2) == 0 { w.grant(2, 11, &[], M, 1, Out, &g); }
    for k in 0..acts {
        let by = 1 + rng.below(4) as Thing;
        let (on, path): (Thing, &[Thing]) = [(M, &[][..]), (A, &[M][..]), (A, &[][..])][rng.below(3)];
        let to = [1, 2, 3, 4, M][rng.below(if on == A { 5 } else { 4 })];
        let ts = 9 + k as u32 + rng.below(4) as u32;
        let some = rng.below(3);
        let l: Vec<Id> = w.through((to, on), |i| w.commits[i].ts <= ts).into_iter().filter(|_| rng.below(2) < some).collect();
        if rng.below(5) == 0 { w.content(by, ts, path, on); } else { w.push(by, ts, path, on, Kind::set(to, [Out, Out, Out, Read, Write, Admin][rng.below(6)]).listing(list(&l))); }
    }
    w
}

/// Roles that some side gives and the open reading does not, and how many it gives that none does.
fn enclosed(from: u64, n: u64) -> Findings<String> {
    crate::family_on_every_core(n as usize, 1, |i, f: &mut Findings<String>| {
        let seed = from + i as u64;
        let mut rng = Rng::thread(0x51de, seed as usize);
        let acts = 2 + rng.below(7);
        let w = match seed % 5 { 0 => any_world(&mut rng, acts), 1 => mostly_removals(&mut rng, acts), 2 => through(&mut rng, acts), _ => quarrel(&mut rng, acts) };
        let held: Set = (0..w.commits.len()).collect();
        if open_loops(&w, &LOOPS, &View::all(&w)).is_empty() {
            return;
        }
        let Some(all) = sides(&w, &held, 60) else { f.count("too many sides", 1); return };
        f.worlds += 1;
        f.count("sides", all.len() as u64);
        let grants: BTreeSet<Grant> = (0..w.commits.len()).filter_map(|i| w.sets(i)).chain(w.records.iter().copied()).collect();
        let last = w.commits.iter().map(|c| c.ts).max().unwrap() + 1;
        let of: Vec<(Grant, Key)> = grants.iter().flat_map(|&e| (1..=last).step_by(1 + last as usize / 12).chain([last]).map(move |t| (e, (t, 0, 0)))).collect();
        let s = sides_of(&w, &LOOPS, &held);
        let on: Vec<Vec<Role>> = all.iter().map(|v| roles_at(&w, &LOOPS, v, &of)).collect();
        for (k, &(e, pos)) in of.iter().enumerate() {
            for r in [Read, Write, Admin] {
                let (sure, may) = some_side(&w, &s, &[e], pos, r);
                let (some, every) = (on.iter().any(|o| o[k] >= r), on.iter().all(|o| o[k] >= r));
                f.count("given on a side", u64::from(some));
                f.count("given on none, read as may", u64::from(may && !some));
                f.count("given on every, not read as surely", u64::from(every && !sure));
                if some && !may || sure && !every {
                    f.failed(vec!["enclose: a role a side gives is left out, or a sure one is not".into()], &format!("seed {seed} {e:?} at {} {r:?}: sure {sure} may {may}, {some} {every}\n{}", pos.0, crate::paths::tiny_trace(&w)));
                    return;
                }
            }
        }
        // along whole paths, those commits state
        let ways: BTreeSet<Vec<Grant>> = (0..w.commits.len()).map(|i| w.rests(i).to_vec()).filter(|p| !p.is_empty()).collect();
        for p in &ways {
            for t in [last / 2, last] {
                let of: Vec<(Grant, Key)> = p.iter().map(|&e| (e, (t, 0, 0))).collect();
                let on: Vec<Role> = all.iter().map(|v| roles_at(&w, &LOOPS, v, &of).into_iter().min().unwrap()).collect();
                for r in [Read, Write, Admin] {
                    let (may, some) = (some_side(&w, &s, p, (t, 0, 0), r).1, on.iter().any(|o| *o >= r));
                    f.count("path on a side", u64::from(some));
                    f.count("path on none, read as may", u64::from(may && !some));
                    if some && !may {
                        f.failed(vec!["path: a side's is left out".into()], &format!("seed {seed} {p:?} at {t} {r:?}\n{}", crate::paths::tiny_trace(&w)));
                        return;
                    }
                }
            }
        }
        let (low, high) = content_of(&w, &LOOPS, &View::all(&w));
        let valid: Vec<Set> = all.iter().map(|v| judge(&w, &LOOPS, v).valid).collect();
        for i in (0..w.commits.len()).filter(|&i| !w.grant_class(i) && w.well(i)) {
            let (some, every) = (valid.iter().any(|v| v.contains(&i)), valid.iter().all(|v| v.contains(&i)));
            f.count("content valid on a side", u64::from(some));
            f.count("content valid on none, read as may", u64::from(high.contains(&i) && !some));
            if some && !high.contains(&i) || low.contains(&i) && !every {
                f.failed(vec!["content: a side's is left out".into()], &format!("seed {seed} {i}\n{}", crate::paths::tiny_trace(&w)));
                return;
            }
        }
    })
}

#[test]
fn the_sides_are_enclosed_plain() {
    let f = enclosed(0, 4_000);
    assert!(f.failures == 0 && f.get("sides") > 1_000, "{:?} {:?}", f.kinds, f.fail);
    // little is given on none (each act read by itself: ten times this)
    assert!(f.get("given on none, read as may") * 200 < f.get("given on a side"), "{:?}", f.counts);
}

/// By hand: `FROM WORLDS`.
#[test]
#[ignore = "by hand"]
fn the_sides_are_enclosed() {
    let e = |k: &str, d: u64| crate::env_u64(k).unwrap_or(d);
    let f = enclosed(e("FROM", 0), e("WORLDS", 40_000));
    f.print("sides");
    for (what, w) in &f.fail {
        println!("{what}\n{w}");
    }
}

/// Alice and Eve removed each other; then `more` came. Whether `who` may be read on A in the end, and whether some side has them.
fn after(more: impl Fn(&mut World)) -> impl Fn(Thing) -> (bool, bool) {
    let mut w = World::new(&[(9, A)]);
    let g = [ALICE, EVE, FRANK].map(|p| w.grant(9, 1, &[], A, p, Admin, &[]));
    w.grant(ALICE, 10, &[], A, EVE, Out, &g);
    w.grant(EVE, 11, &[], A, ALICE, Out, &g);
    more(&mut w);
    let held: Set = (0..w.commits.len()).collect();
    let all = sides(&w, &held, 60).unwrap();
    let end = (60, 0, 0);
    move |who| {
        let may = some_side(&w, &sides_of(&w, &LOOPS, &held), &[(who, A)], end, Read).1;
        (may, all.iter().any(|v| roles_at(&w, &LOOPS, v, &[((who, A), end)])[0] >= Read))
    }
}

const DAVE: Thing = 4;
const EVE: Thing = 7;
const FRANK: Thing = 8;

#[test]
fn whom_one_side_let_in_and_removed_no_side_has() {
    // by one person, directly and through whom they let in; a second removal by another of the side; a leave
    let may = after(|w| {
        w.grant(ALICE, 12, &[], A, BOB, Admin, &[]);
        w.grant(BOB, 13, &[], A, CAROL, Read, &[]);
        w.grant(ALICE, 14, &[], A, BOB, Out, &[]);
        w.grant(ALICE, 12, &[], A, DAVE, Read, &[]);
        w.grant(FRANK, 13, &[], A, DAVE, Out, &[]);
        w.grant(ALICE, 12, &[], A, ERIN, Read, &[]);
        w.grant(ERIN, 13, &[], A, ERIN, Out, &[]);
    });
    assert_eq!([BOB, CAROL, DAVE, ERIN].map(&may), [(false, false); 4]);
    // what the removal names stays; so does what is granted again, or was granted before and one side alone took
    let may = after(|w| {
        w.grant(9, 2, &[], A, DAVE, Read, &[]);
        w.grant(ALICE, 12, &[], A, BOB, Admin, &[]);
        let c = w.grant(BOB, 13, &[], A, CAROL, Read, &[]);
        w.grant(ALICE, 14, &[], A, BOB, Out, &[c]);
        w.grant(ALICE, 14, &[], A, DAVE, Out, &[]);
        w.grant(ALICE, 12, &[], A, ERIN, Read, &[]);
        w.grant(ALICE, 13, &[], A, ERIN, Out, &[]);
        w.grant(ALICE, 14, &[], A, ERIN, Read, &[]);
    });
    assert_eq!([BOB, CAROL, DAVE, ERIN].map(&may), [(false, false), (true, true), (true, true), (true, true)]);
}

/// A lowering takes what it leaves less of, and no more.
#[test]
fn a_lowering_beside_a_fork_leaves_what_it_says() {
    let mut w = World::new(&[(9, A)]);
    let g = [ALICE, EVE].map(|p| w.grant(9, 1, &[], A, p, Admin, &[]));
    w.grant(ALICE, 10, &[], A, EVE, Out, &g);
    w.grant(EVE, 11, &[], A, ALICE, Out, &g);
    w.grant(ALICE, 12, &[], A, BOB, Admin, &[]);
    w.grant(ALICE, 13, &[], A, BOB, Read, &[]);
    let held: Set = (0..w.commits.len()).collect();
    assert_eq!([Read, Write].map(|r| some_side(&w, &sides_of(&w, &LOOPS, &held), &[(BOB, A)], (60, 0, 0), r).1), [true, false]);
}

/// One side let Dave in and Eve, on hers, took out Frank, who removes Dave: a side may have Dave only where Frank's removal falls.
/// No such side is, but that is found by more than one step, so he may be: wider than the sides, never narrower.
/// This asserts a fault: issues/store-serves-by-no-side.md.
#[test]
fn what_takes_two_steps_is_read_as_may() {
    let may = after(|w| {
        w.grant(EVE, 12, &[], A, FRANK, Out, &[]);
        w.grant(ALICE, 12, &[], A, DAVE, Read, &[]);
        w.grant(FRANK, 13, &[], A, DAVE, Out, &[]);
    });
    assert_eq!(may(DAVE), (true, false));
}

/// Eve is an admin of the team, and the team of A. Alice removed Eve from the team; Eve, as the team, took it off A. On either side
/// one link of her path is gone, a different one: no side gives her a role on A, though a side has each link.
#[test]
fn a_path_cut_at_another_link_on_each_side_gives_nothing() {
    let team: Thing = 6;
    let mut w = World::new(&[(ALICE, team), (ALICE, A)]);
    let g = w.grant(ALICE, 1, &[], team, EVE, Admin, &[]);
    let on = w.grant(ALICE, 1, &[], A, team, Admin, &[]);
    w.grant(ALICE, 10, &[], team, EVE, Out, &[]);
    w.grant(EVE, 11, &[], team, ALICE, Out, &[g, on]);
    w.grant(EVE, 12, &[team], A, team, Out, &[]);
    let s = sides_of(&w, &LOOPS, &(0..w.commits.len()).collect());
    let may = |p: &[Grant]| some_side(&w, &s, p, (60, 0, 0), Read).1;
    assert_eq!([may(&[(EVE, team)]), may(&[(team, A)]), may(&[(EVE, team), (team, A)])], [true, true, false]);
}
