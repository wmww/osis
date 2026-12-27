//! What a removed one makes up changes no later reading either: two nodes hear one history, and one of them is also
//! given acts that fall by its reading. After every later batch they read alike, or a fork is shown.

use super::worlds::{any_act, any_world, mostly_removals};
use super::*;
use crate::{Findings, Rng};

/// Full admins of one thing who remove each other and let each other in, at any dates.
fn admins(rng: &mut Rng, acts: usize) -> World {
    let mut w = World::new(&[(9, A)]);
    let people = 3 + rng.below(4);
    for p in 1..=people {
        w.grant(9, 1, &[], A, p as Thing, Admin, &[]);
    }
    for _ in 0..acts {
        an_admins(&mut w, rng, people, usize::MAX);
    }
    w
}

/// An act of `admins`, by one of `people`, naming none from `from` on.
fn an_admins(w: &mut World, rng: &mut Rng, people: usize, from: usize) {
    let (by, at) = (rng.below(people), 2 + rng.below(40) as u32);
    let to = (by + 1 + rng.below(people - 1)) % people;
    let (by, to) = (1 + by as Thing, 1 + to as Thing);
    let some = rng.below(4);
    let l: Vec<Id> = w.through((to, A), |i| i < from).into_iter().filter(|&i| w.commits[i].ts == 1 || rng.below(4) < some).collect();
    if rng.below(8) == 0 {
        w.grant(by, at, &[], A, to, Admin, &[]);
    } else {
        w.grant(by, at, &[], A, to, Out, &l);
    }
}

/// Whether each part of `new` falls where the rest is read as `on`, and by what `v` trusts alone.
fn fall(w: &World, r: &Rules, v: &View, on: &Words, new: &Set) -> (bool, bool) {
    let b = case_of(w, r, v);
    let mut fixed = vec![None; b.case.needs.len()];
    for (k, i) in b.ids.iter().enumerate() {
        if let Some([gives, takes]) = on.get(i).filter(|_| !new.contains(i)) {
            fixed[b.word[k]] = Some(takes.0);
            fixed[b.act[k]] = Some(gives.0);
        }
    }
    let trusted: BTreeSet<usize> = b.ids.iter().zip(&b.word).filter(|x| v.trust.contains(x.0)).map(|x| *x.1).collect();
    let (high, up) = (b.case.known(&fixed, &mut 0).high, b.case.stands(&|x| trusted.contains(&x), &vec![None; fixed.len()]));
    let none = |on: &[bool]| b.ids.iter().enumerate().filter(|(_, i)| new.contains(i)).all(|(k, _)| !on[b.act[k]] && !on[b.word[k]]);
    (none(&high), none(&up))
}

/// What `i` is read as; one that could not have applied, as fallen.
fn word(on: &Words, i: Id) -> [(bool, bool); 2] {
    on.get(&i).copied().unwrap_or_default()
}

/// `choices`: a user answers each open fork, alike at both; else a history ends at the first.
fn later(from: u64, n: u64, r: &Rules, choices: bool) -> Findings<String> {
    crate::family_on_every_core(n as usize, 1, |i, f: &mut Findings<String>| {
        let seed = from + i as u64;
        let mut rng = Rng::thread(0x1a7e, seed as usize);
        let acts = 3 + rng.below(9);
        let kind = seed % 4;
        let mut w = match kind {
            0 => any_world(&mut rng, acts),
            1 => mostly_removals(&mut rng, acts),
            _ => admins(&mut rng, acts),
        };
        let start = w.commits.iter().take_while(|c| c.ts == 1).count();
        let n = w.commits.len();
        f.worlds += 1;
        let mut left: Vec<Id> = (start..n).filter(|&i| w.cid(i) == i).collect();
        let mut made = Set::new();
        // without what was made up, and with it
        let mut v = [0; 2].map(|_| View { held: (0..start).collect(), trust: Set::new() });
        for v in &mut v {
            v.trust = stood(&w, r, v);
        }
        while !left.is_empty() {
            for _ in 0..rng.below(4) {
                let (mut x, old) = (w.clone(), w.commits.len());
                if kind < 2 {
                    let ts = 2 + rng.below(66) as u32;
                    any_act(&mut x, &mut rng, ts);
                } else {
                    an_admins(&mut x, &mut rng, 3, n);
                }
                let new: Set = (old..x.commits.len()).filter(|&i| x.grant_class(i)).collect();
                let held = View { held: v[1].held.union(&new).copied().collect(), trust: v[1].trust.clone() };
                if new.is_empty() || !fall(&x, r, &held, &verdicts(&w, r, &v[1]), &new).0 {
                    continue;
                }
                let on = verdicts(&w, r, &v[1]);
                (w, v[1]) = (x, held);
                made.extend(new.iter().copied());
                f.count("made up", 1);
                let now = verdicts(&w, r, &v[1]);
                if (0..old).any(|i| word(&on, i) != word(&now, i)) {
                    f.failed(vec!["at once: what falls moves a reading".into()], &format!("seed {seed} new {new:?} moved {:?} {}\n{}", (0..old).filter(|&i| word(&on, i) != word(&now, i)).map(|i| (i, word(&on, i), word(&now, i))).collect::<Vec<_>>(), why(&w, r, &v[1], &new), crate::paths::tiny_trace(&w)));
                    return;
                }
            }
            for _ in 0..1 + rng.below(4) {
                if !left.is_empty() {
                    let c = left.swap_remove(rng.below(left.len()));
                    for v in &mut v {
                        v.held.extend(w.part_ids(c));
                    }
                }
            }
            f.count("batches", 1);
            for asked in 0.. {
                let open = v.each_ref().map(|v| open_loops(&w, r, v));
                let on = v.each_ref().map(|v| verdicts(&w, r, v));
                // (one whose removal is undone, or who is let in again, is no removed one)
                let (falls, down) = fall(&w, r, &v[1], &on[0], &made);
                if !falls || !down {
                    f.count("no longer made up", 1);
                    return;
                }
                if (0..w.commits.len()).any(|i| !made.contains(&i) && word(&on[0], i) != word(&on[1], i)) {
                    if open[1].is_empty() {
                        f.failed(vec!["later: what fell moves a later reading, and no fork is shown".into()], &format!("seed {seed} made up {made:?} held {:?} trust {:?}\n{}", v[1].held, v[1].trust, crate::paths::tiny_trace(&w)));
                    } else {
                        f.count("shown", 1);
                    }
                    return;
                }
                for v in &mut v {
                    v.trust = stood(&w, r, v);
                }
                if on != v.each_ref().map(|v| verdicts(&w, r, v)) {
                    f.failed(vec!["still: trust in what stood moves the reading".into()], &format!("seed {seed}"));
                    return;
                }
                let Some(l) = open[0].first() else { break };
                if !choices {
                    return;
                }
                if asked > n {
                    f.failed(vec!["asked: without end".into()], &format!("seed {seed}"));
                    return;
                }
                f.count("choices", 1);
                let pick = l[rng.below(l.len())];
                v = v.map(|v| choose_loop(&w, r, &v, pick));
            }
        }
    })
}

#[test]
fn what_fell_moves_no_later_reading_plain() {
    let f = later(0, 3_000, &LOOPS, false);
    assert!(f.failures == 0 && f.get("made up") > 1_000, "{:?} {:?}", f.kinds, f.fail);
    let f = later(0, 3_000, &rules(None, Judging::Forced), false);
    assert!(f.kinds.contains_key("later"), "{:?}", f.kinds);
}

/// By hand: `FROM WORLDS CHOICES JUDGING`.
#[test]
#[ignore = "by hand"]
fn what_fell_moves_no_later_reading() {
    let e = |k: &str, d: u64| crate::env_u64(k).unwrap_or(d);
    let judging = if std::env::var("JUDGING").as_deref() == Ok("forced") { Judging::Forced } else { Judging::Spec };
    let f = later(e("FROM", 0), e("WORLDS", 100_000), &rules(None, judging), e("CHOICES", 0) == 1);
    f.print(&format!("{judging:?}"));
    for (what, w) in &f.fail {
        println!("{what}\n{w}");
    }
}

fn why(w: &World, r: &Rules, v: &View, new: &Set) -> String {
    let show = |v: &View| {
        let (b, s) = settled(w, r, v);
        let name = |l: &Vec<usize>| l.iter().map(|k| b.ids.iter().zip(b.act.iter().zip(&b.word)).filter(|x| x.1 .0 == k || x.1 .1 == k).map(|x| (*x.0, if x.1 .0 == k { "g" } else { "t" })).collect::<Vec<_>>()).collect::<Vec<_>>();
        format!("void {:?} decided {:?}", name(&s.void), s.decided.iter().map(name).collect::<Vec<_>>())
    };
    let mut before = v.clone();
    before.held = v.held.iter().copied().filter(|i| !new.contains(i)).collect();
    format!("trust {:?} held {:?}\nbefore {}\nnow {}", v.trust, v.held, show(&before), show(v))
}
