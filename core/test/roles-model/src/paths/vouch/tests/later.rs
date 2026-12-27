//! Two nodes hear one history of every kind of role write, vouch and withdrawal, in batches, and one of them is also
//! given acts that fall by its reading and by what it trusts. After every later batch, and every choice of their user's,
//! they read alike, or a fork is shown.

use super::*;
use loops::worlds::{any_act, any_world, mostly_removals};
use small::{control, differ, show};

/// A vouch or a withdrawal on some removal, by anyone, along any path, at any date after it.
fn a_word(f: &mut Facts, rng: &mut Rng) {
    let w = &f.w;
    let rs: Vec<Id> = (0..w.commits.len()).filter(|&i| removal(w, i)).collect();
    if rs.is_empty() {
        return;
    }
    let r = rs[rng.below(rs.len())];
    let c = &w.commits[r];
    let ts = c.ts + 1 + rng.below(12) as u32;
    if rng.below(2) == 0 {
        // mostly its own writer's
        let (by, path, on) = (if rng.below(8) == 0 { 1 + rng.below(4) as Thing } else { c.author }, c.path.clone(), c.on);
        f.withdraw(by, ts, &path, on, r);
        return;
    }
    let e = w.sets(r).unwrap();
    let struck: Vec<Id> = w.through(e, |i| w.commits[i].ts <= w.commits[r].ts).into_iter().filter(|&i| !is_content(w, i) || rng.below(3) == 0).collect();
    let named: Vec<Id> = struck.iter().filter_map(|&i| list_of(w, i)).flat_map(|l| l.iter().copied()).collect();
    let l: Vec<Id> = struck.into_iter().chain(named).filter(|_| rng.below(4) > 0).collect();
    let Some(&x) = l.first() else { return };
    // along the path of one of the acts, or by its thing's own grant
    let (path, on) = (if rng.below(2) == 0 { w.commits[x].path.clone() } else { vec![] }, w.commits[x].on);
    f.vouch(1 + rng.below(4) as Thing, ts, &path, on, r, &l);
}

fn an_admins(f: &mut Facts, rng: &mut Rng, people: usize) {
    let (by, at) = (rng.below(people), 2 + rng.below(40) as u32);
    let to = (by + 1 + rng.below(people - 1)) % people;
    let (by, to) = (1 + by as Thing, 1 + to as Thing);
    let mine = f.w.through((to, A), |_| true);
    let named: Vec<Id> = mine.iter().filter_map(|&i| list_of(&f.w, i)).flat_map(|l| l.iter().copied()).collect();
    let some = rng.below(4);
    let l: Vec<Id> = mine.into_iter().chain(named).filter(|&i| f.w.commits[i].ts == 1 || rng.below(4) < some).collect();
    match rng.below(10) {
        0 => { f.w.grant(by, at, &[], A, to, Admin, &[]); }
        1..=3 => a_word(f, rng),
        _ => { f.w.grant(by, at, &[], A, to, Out, &l); }
    }
}

fn later(from: u64, n: u64, how: How, choices: bool) -> Findings<String> {
    crate::family_on_every_core(n as usize, 1, |i, t: &mut Findings<String>| {
        let seed = from + i as u64;
        let mut rng = Rng::thread(0x1a7e_0002, seed as usize);
        let (acts, kind, people) = (3 + rng.below(7), seed % 4, 3 + rng.below(3));
        let mut f = match kind {
            0 => Facts { w: lasting(any_world(&mut rng, acts)), backs: Set::new() },
            1 => Facts { w: lasting(mostly_removals(&mut rng, acts)), backs: Set::new() },
            _ => team(&(1..=people as Thing).collect::<Vec<_>>()).0,
        };
        // (addenda of the generators' own are left as vouches)
        for _ in 0..if kind < 2 { 1 + rng.below(3) } else { acts } {
            if kind < 2 { a_word(&mut f, &mut rng) } else { an_admins(&mut f, &mut rng, people) }
        }
        let start = f.w.commits.iter().take_while(|c| c.ts == 1).count();
        let n = f.w.commits.len();
        t.worlds += 1;
        let mut left: Vec<Id> = (start..n).filter(|&i| f.w.cid(i) == i).collect();
        let mut made = Set::new();
        let none = Set::new();
        let mut held = [0; 2].map(|_| (0..start).collect::<Set>());
        let mut trust = held.each_ref().map(|h| read(&f, how, h, &none).trust(&f));
        while !left.is_empty() {
            for _ in 0..rng.below(4) {
                let old = f.w.commits.len();
                let mut g = f.clone();
                if rng.below(3) == 0 {
                    a_word(&mut g, &mut rng);
                } else if kind < 2 {
                    let ts = 2 + rng.below(66) as u32;
                    any_act(&mut g.w, &mut rng, ts);
                    g.w = lasting(g.w);
                } else {
                    an_admins(&mut g, &mut rng, people);
                }
                let new: Set = (old..g.w.commits.len()).collect();
                let more: Set = held[1].union(&new).copied().collect();
                // (what the others name is held with it or not at all: a list may name what nobody has)
                let on = read(&f, how, &held[1], &trust[1]);
                if new.is_empty() || !falls_by(&g, how, &more, &on, &new) || !taken_by(&g, how, &more, &trust[1], &new) {
                    continue;
                }
                f = g;
                held[1] = more;
                made.extend(new.iter().copied());
                t.count("made up", 1);
                t.count("made up words", new.iter().filter(|&&i| on_removal(&f.w, i).is_some()).count() as u64);
                let now = read(&f, how, &held[1], &trust[1]);
                if !differ(&on, &now, &made, false).is_empty() {
                    t.failed(vec!["at once: ".into()], &format!("seed {seed} new {new:?} moved {:?} trust {:?} held {:?}\n{on:?}\n{now:?}\n{}", differ(&on, &now, &made, false), trust[1], held[1], show(&f)));
                    return;
                }
            }
            for _ in 0..1 + rng.below(4) {
                if !left.is_empty() {
                    let c = left.swap_remove(rng.below(left.len()));
                    let parts: Vec<Id> = f.w.part_ids(c).collect();
                    held.iter_mut().for_each(|h| h.extend(parts.iter().copied()));
                }
            }
            t.count("batches", 1);
            for asked in 0.. {
                let on = [0, 1].map(|k| read(&f, how, &held[k], &trust[k]));
                if !falls_by(&f, how, &held[1], &on[0], &made) || !taken_by(&f, how, &held[1], &trust[1], &made) {
                    t.count("no longer made up", 1);
                    return;
                }
                if !differ(&on[0], &on[1], &made, false).is_empty() {
                    let party = |&x: &Id| f.backs.contains(&x) && on[0].forks.iter().flatten().any(|&r| f.w.cid(r) == f.w.cid(on_removal(&f.w, x).unwrap()));
                    if !on[0].forks.is_empty() && made.iter().any(|x| party(x)) {
                        // (that is what a withdrawal is for)
                        t.count("a party of an open fork took its removal back", 1);
                    } else if on[1].forks.is_empty() {
                        t.count("a made up act stands", made.iter().any(|&i| on[1].any(i)) as u64);
                        t.failed(vec!["later: ".into()], &format!("seed {seed} made up {made:?} moved {:?} held {:?} trust {:?}\n{}", differ(&on[0], &on[1], &made, false), held[1], trust, show(&f)));
                    } else {
                        t.count("shown", 1);
                    }
                    return;
                }
                trust = on.each_ref().map(|r| r.trust(&f));
                let again = [0, 1].map(|k| read(&f, how, &held[k], &trust[k]));
                if (0..2).any(|k| again[k].on != on[k].on) {
                    t.failed(vec!["still: trust in what stood moves the reading".into()], &format!("seed {seed} trust {trust:?} moved {:?}\n{}", differ(&on[0], &again[0], &Set::new(), false), show(&f)));
                    return;
                }
                let Some(l) = on[0].forks.first() else { break };
                if l.is_empty() {
                    t.failed(vec!["a fork of no takings: ".into()], &format!("seed {seed} held {:?} trust {:?} {:?}\n{}", held[0], trust[0], on[0], show(&f)));
                    return;
                }
                if !choices {
                    return;
                }
                if asked > n {
                    t.failed(vec!["asked: without end".into()], &format!("seed {seed}\n{}", show(&f)));
                    return;
                }
                t.count("choices", 1);
                let pick = l[rng.below(l.len())];
                trust = [0, 1].map(|k| choose(&f, how, &held[k], &trust[k], pick));
            }
        }
        t.count("heard out", 1);
    })
}

#[test]
#[ignore = "property"]
fn what_fell_moves_no_later_reading_plain() {
    let t = later(0, 6_000, RULE, false);
    t.print("later");
    assert!(t.failures == 0 && t.get("made up") > 1_000 && t.get("made up words") > 100, "{t:#?}");
}

/// By hand: `FROM WORLDS CHOICES HOW`.
#[test]
#[ignore = "by hand"]
fn what_fell_moves_no_later_reading() {
    let e = |k: &str, d: u64| crate::env_u64(k).unwrap_or(d);
    let how = control(&std::env::var("HOW").unwrap_or_default());
    let t = later(e("FROM", 0), e("WORLDS", 100_000), how, e("CHOICES", 0) == 1);
    t.print(&format!("{how:?}"));
    for (what, w) in &t.fail {
        println!("{what}\n{w}");
    }
}
