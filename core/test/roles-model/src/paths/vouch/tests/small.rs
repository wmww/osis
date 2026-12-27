//! Every small world of full admins of one thing: removals with any list, grants, leaves, vouches and withdrawals, in any
//! order of dates. Of each, every one or two acts that fall by the reading of the rest are what removed ones made up.

use super::*;

#[derive(Clone, Copy)]
struct Size {
    people: usize,
    acts: usize,
}

/// The acts that may come next, dated last.
fn next(f: &Facts, z: Size) -> Vec<Facts> {
    let w = &f.w;
    let (first, start) = (w.commits.len() == z.people, z.people);
    let ts = 2 + (w.commits.len() - start) as u32;
    let mut out = vec![];
    let subsets = |all: &[Id]| (0..1usize << all.len()).map(|m| all.iter().enumerate().filter(|(k, _)| m >> k & 1 == 1).map(|x| *x.1).collect::<Vec<Id>>()).collect::<Vec<_>>();
    // what rests on `who`'s grant, and what that names
    let of = |who: Thing, before: Key| {
        let mine: Vec<Id> = (start..w.commits.len()).filter(|&i| w.commits[i].author == who && w.key(i) < before).collect();
        let named = mine.iter().filter_map(|&i| list_of(w, i)).flat_map(|l| l.iter().copied()).collect::<Vec<Id>>();
        mine.into_iter().chain(named).filter(|&i| i >= start).collect::<BTreeSet<Id>>().into_iter().collect::<Vec<Id>>()
    };
    for p in 1..=z.people as Thing {
        for q in 1..=z.people as Thing {
            if first && (p, q) != (1, 2) && (p, q) != (1, 1) {
                continue;
            }
            if p == q {
                let mut g = f.clone();
                g.w.grant(p, ts, &[], A, p, Out, &[]);
                out.push(g);
                continue;
            }
            let mut g = f.clone();
            g.w.grant(p, ts, &[], A, q, Admin, &[]);
            out.push(g);
            for l in subsets(&of(q, (ts, 0, 0))) {
                let mut g = f.clone();
                g.w.grant(p, ts, &[], A, q, Out, &l);
                out.push(g);
            }
        }
        for r in (start..w.commits.len()).filter(|&r| removal(w, r)) {
            if w.commits[r].author == p {
                let mut g = f.clone();
                g.withdraw(p, ts, &[], A, r);
                out.push(g);
            }
            for l in subsets(&of(w.sets(r).unwrap().0, w.key(r))).into_iter().filter(|l| !l.is_empty()) {
                let mut g = f.clone();
                g.vouch(p, ts, &[], A, r, &l);
                out.push(g);
            }
        }
    }
    out
}

pub fn show(f: &Facts) -> String {
    let w = &f.w;
    w.commits.iter().enumerate().filter(|x| x.1.ts > 1).map(|(i, c)| match &c.kind {
        Kind::Grant { holder, role, frontier, may_grant, .. } => format!("{i}: {} at {} on {} via {:?}: {holder} := {role:?}{} naming {:?}", c.author, c.ts, c.on, c.path, if *may_grant { " flag" } else { "" }, frontier.iter().collect::<Vec<_>>()),
        Kind::Addendum { removal, .. } if f.backs.contains(&i) => format!("{i}: {} at {} on {} via {:?}: withdraws {removal}", c.author, c.ts, c.on, c.path),
        Kind::Addendum { removal, list } => format!("{i}: {} at {} on {} via {:?}: vouches against {removal} for {:?}", c.author, c.ts, c.on, c.path, list.iter().collect::<Vec<_>>()),
        k => format!("{i}: {} at {} on {} via {:?}: {k:?}", c.author, c.ts, c.on, c.path),
    }).collect::<Vec<_>>().join("\n")
}

/// Whether the readings differ on an act outside `but`; where `open`, undecided ones of `b` left out.
pub fn differ(a: &Reading, b: &Reading, but: &Set, open: bool) -> Vec<Id> {
    a.on.iter().filter(|(i, x)| !but.contains(i) && b.on.get(i).is_some_and(|y| (0..2).any(|k| x[k] != y[k] && !(open && y[k].1)))).map(|x| *x.0).collect()
}

/// Acts of removed ones that stand though nobody who is still in, or left by themselves, names them.
fn unspoken(f: &Facts, r: &Reading) -> Vec<Id> {
    let w = &f.w;
    let out = |who: Thing, k: Key| r.on.keys().any(|&x| w.sets(x) == Some((who, A)) && removal(w, x) && r.takes(x) && w.key(x) > k);
    r.on.keys().copied().filter(|&i| r.any(i) && w.commits[i].ts > 1 && out(w.commits[i].author, w.key(i))).filter(|&i| {
        !(0..w.commits.len()).any(|c| names(w, c, i) && (r.any(c) || r.words.contains(&(c, i))) && !out(w.commits[c].author, w.key(c)))
    }).collect()
}

fn check(f: &Facts, how: How, start: usize, t: &mut Findings<String>) {
    let all = f.all();
    let n = f.w.commits.len();
    t.worlds += 1;
    let none = Set::new();
    let new = read(f, how, &all, &none);
    if new.forks.is_empty() && !unspoken(f, &new).is_empty() {
        t.failed(vec!["unspoken: ".into()], &format!("{:?}\n{}", unspoken(f, &new), show(f)));
    }
    for a in start..n {
        for b in a..n {
            let h = Set::from_iter([a, b]);
            let rest: Set = all.iter().copied().filter(|i| !h.contains(i)).collect();
            let x = read(f, how, &rest, &none);
            if !x.forks.is_empty() || !falls_by(f, how, &all, &x, &h) {
                continue;
            }
            t.count("made up", 1);
            if !differ(&x, &new, &h, true).is_empty() {
                t.failed(vec!["new node: ".into()], &format!("made up {h:?}, moved {:?}\n{}", differ(&x, &new, &h, true), show(f)));
            }
            t.count("a fork at a new node", !new.forks.is_empty() as u64);
            let trust = x.trust(f);
            let holds = read(f, how, &all, &trust);
            t.count("a fork at one that held the rest", !holds.forks.is_empty() as u64);
            if !differ(&x, &holds, &h, true).is_empty() || (holds.forks.is_empty() && !differ(&x, &holds, &h, false).is_empty()) {
                t.failed(vec!["one that held the rest: ".into()], &format!("made up {h:?}, moved {:?}\n{}", differ(&x, &holds, &h, false), show(f)));
            }
            // and one more comes
            for c in rest.iter().copied().filter(|&c| c >= start) {
                let was: Set = rest.iter().copied().filter(|&i| i != c).collect();
                let before = read(f, how, &was, &none);
                let held: Set = all.iter().copied().filter(|&i| i != c).collect();
                if !before.forks.is_empty() || !falls_by(f, how, &held, &before, &h) {
                    continue;
                }
                let trust = before.trust(f);
                let (one, other) = (read(f, how, &rest, &trust), read(f, how, &all, &trust));
                // (one the node's trust does not take down is no removed one's: who is let in again, or whose removal is undone)
                if !falls_by(f, how, &all, &one, &h) || !taken_by(f, how, &all, &trust, &h) {
                    continue;
                }
                t.count("later", 1);
                if other.forks.is_empty() && !differ(&one, &other, &h, false).is_empty() {
                    t.failed(vec!["later: ".into()], &format!("made up {h:?}, then {c}, moved {:?}\n{}", differ(&one, &other, &h, false), show(f)));
                }
            }
        }
    }
}

fn every(z: Size, how: How, stride: usize) -> Findings<String> {
    let (f, _) = team(&(1..=z.people as Thing).collect::<Vec<_>>());
    let mut heads = vec![f];
    for _ in 0..z.acts.min(3) {
        heads = heads.iter().flat_map(|f| next(f, z)).collect();
    }
    let depth = z.acts - z.acts.min(3);
    println!("{} heads", heads.len());
    let total = heads.len();
    crate::family_on_every_core(total, stride, |i, t| {
        let mut worlds = vec![heads[i].clone()];
        for _ in 0..depth {
            worlds = worlds.iter().flat_map(|f| next(f, z)).collect();
        }
        for f in worlds {
            check(&f, how, z.people, t);
        }
    })
}

#[test]
#[ignore = "property"]
fn every_small_world_plain() {
    for (people, acts) in [(3, 1), (3, 2), (3, 3)] {
        let t = every(Size { people, acts }, RULE, 1);
        t.print(&format!("{people} {acts}"));
        assert!(t.failures == 0, "{t:#?}");
    }
}

/// Each control fails a search that the rule passes.
#[test]
#[ignore = "property"]
fn the_controls_fail_plain() {
    let small = |how, acts| every(Size { people: 3, acts }, control(how), 1).kinds;
    assert!(small("act", 3).contains_key("unspoken") && small("falls", 4).contains_key("unspoken") && small("eager", 4).contains_key("new node"));
    let none = play::play(0, 300, RULE, play::Manner { vouches: false, ..play::MANNER });
    assert!(none.kinds.contains_key("lost"), "{:?}", none.kinds);
}

/// By hand: `PEOPLE ACTS STRIDE HOW`.
#[test]
#[ignore = "by hand"]
fn every_small_world() {
    let e = |k: &str, d: u64| crate::env_u64(k).unwrap_or(d) as usize;
    let how = control(&std::env::var("HOW").unwrap_or_default());
    let t = every(Size { people: e("PEOPLE", 3), acts: e("ACTS", 4) }, how, e("STRIDE", 1));
    t.print(&format!("{how:?}"));
    for (what, w) in &t.fail {
        println!("{what}\n{w}");
    }
}

pub fn control(name: &str) -> How {
    match name {
        "" => RULE,
        "any" => How { any: true, ..RULE },
        "content" => How { content: false, ..RULE },
        "eager" => How { eager: true, ..RULE },
        "narrow" => How { narrow: true, ..RULE },
        "first" => How { first: true, ..RULE },
        "falls" => How { falls: false, ..RULE },
        "later" => How { later: false, ..RULE },
        "back" => How { own_back: false, ..RULE },
        "reason" => How { reason: false, ..RULE },
        "act" => How { act: false, ..RULE },
        "concede" => How { concede: false, ..RULE },
        _ => panic!("no control {name}"),
    }
}
