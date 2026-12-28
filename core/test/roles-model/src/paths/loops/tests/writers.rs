//! What an honest removal's list leaves out (spec/validity.md §1.8): no removal fells an end its own basis may reach
//! (spec/commits.md §2 Basis), or the key it makes counts for nothing.

use super::worlds::{any_act, any_world, mostly_removals};
use super::*;
use crate::{Findings, Rng};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Lists {
    /// As the spec says.
    Rule,
    /// Control: every taking from a grant of the removal's path is left out, one a later grant stands over too.
    AnyTaking,
    /// Control: every commit whose acts all fell is, a self-removal that stands as an end too.
    IdleLeaves,
}

fn list_of(w: &World, v: &View, r: Id, how: Lists) -> Set {
    let mut all: Set = w.through(w.sets(r).unwrap(), |i| v.held.contains(&i) && w.cid(i) != w.cid(r)).into_iter().map(|i| w.cid(i)).collect();
    // and what the lists of those name
    let named = all.iter().flat_map(|&c| w.part_ids(c)).filter_map(|i| match &w.commits[i].kind { Kind::Grant { frontier, .. } => Some(frontier), _ => None }).flatten().filter(|i| v.held.contains(i)).map(|&i| w.cid(i));
    all.extend(named.collect::<Set>());
    let mut out = left_out(w, &LOOPS, v, w.rests(r), &all);
    match how {
        Lists::Rule => {}
        Lists::AnyTaking => out.extend(all.iter().copied().filter(|&c| w.part_ids(c).any(|x| takes(w, x) && w.rests(r).iter().any(|e| w.sets(x) == Some(*e))))),
        Lists::IdleLeaves => {
            let on = verdicts(w, &LOOPS, v);
            out.extend(all.iter().copied().filter(|&c| w.part_ids(c).all(|i| w.leave(i) && !on.get(&i).is_some_and(|x| x.iter().any(|a| a.0 || a.1)))));
        }
    }
    all.difference(&out).copied().collect()
}

/// The commits on `on` that hold an end, where each of theirs stands.
fn ends(w: &World, v: &View, on: Thing) -> Set {
    let end = |i: Id| is_end(w, i);
    let of: BTreeSet<Id> = v.held.iter().copied().filter(|&i| w.commits[i].on == on && end(i)).map(|i| w.cid(i)).collect();
    of.into_iter().filter(|&c| w.part_ids(c).filter(|&i| end(i)).all(|i| end_stands(w, &LOOPS, v, i))).collect()
}

/// A grant, lowering, removal or leave among three people on one thing.
fn an_admins(w: &mut World, rng: &mut Rng) {
    let (by, to) = (1 + rng.below(3) as Thing, 1 + rng.below(3) as Thing);
    let role = [Admin, Admin, Role::Write, Out, Out][rng.below(5)];
    w.push(by, 1, &[], A, Kind::set(to, if by == to { Out } else { role }));
}

/// People who write what their own reading applies, each hearing now and then all another has.
fn honest(from: u64, n: u64, how: Lists) -> Findings<String> {
    crate::family_on_every_core(n as usize, 1, |i, f: &mut Findings<String>| {
        let seed = from + i as u64;
        let mut rng = Rng::thread(0x40e5, seed as usize);
        let mut w = if seed % 2 == 0 { any_world(&mut rng, 0) } else { mostly_removals(&mut rng, 0) };
        w.commits.truncate(w.commits.iter().take_while(|c| c.ts == 1).count());
        w.unlisted.clear();
        let start: Set = (0..w.commits.len()).collect();
        let mut at: Vec<View> = (0..5).map(|_| View { held: start.clone(), trust: Set::new() }).collect();
        for v in &mut at {
            v.trust = stood(&w, &LOOPS, v);
        }
        f.worlds += 1;
        for _ in 0..14 + rng.below(10) {
            let was = w.commits.len();
            let mut x = w.clone();
            match seed % 2 {
                0 => any_act(&mut x, &mut rng, 1),
                _ => an_admins(&mut x, &mut rng),
            }
            let who = x.commits[was].author as usize;
            if rng.below(3) == 0 {
                let other = 1 + rng.below(4);
                let more = at[other].held.clone();
                at[who].held.extend(more);
                at[who].trust = stood(&w, &LOOPS, &at[who]);
            }
            let v = at[who].clone();
            // a node writes nothing of what is pending (spec/validity.md §5.4)
            if verdicts(&x, &LOOPS, &v).values().any(|a| a[0].1 || a[1].1) {
                continue;
            }
            let new: Vec<Id> = (was..x.commits.len()).collect();
            let ts = v.held.iter().map(|&i| x.commits[i].ts).max().unwrap() + 1 + rng.below(3) as u32;
            let lowers: Vec<Id> = new.iter().copied().filter(|&i| x.lowers(i).is_some() && !x.leave(i) && !only_gives(&x, i)).collect();
            // (a commit with a list makes lowerings alone)
            if !lowers.is_empty() && lowers.len() < new.len() {
                continue;
            }
            for &i in &new {
                x.commits[i].ts = ts;
            }
            for &r in &lowers {
                let l = list_of(&x, &v, r, how);
                x.edit(r, |k| k.listing(l));
            }
            if x.commits[was..].iter().any(|c| matches!(c.kind, Kind::Content)) {
                continue;
            }
            // its path gives it admin in its own reading and it stands there as it is, or it answers a taking: it stands
            // by being chosen, which may turn what else was trusted, so its basis is no longer the reading's before it
            let p = standing(&x, &LOOPS, &v);
            let mut has = x.rests(was).iter().all(|&e| p.role(&x, e, x.key(was)) == Admin);
            let mut then = View { held: v.held.iter().chain(&new).copied().collect(), trust: v.trust.clone() };
            // (one along no path is no part here)
            if verdicts(&x, &LOOPS, &then).keys().filter(|i| new.contains(i)).count() < new.len() {
                continue;
            }
            // a node's own takings are chosen by making them, where they do not stand as it is
            for &r in &lowers {
                if !verdicts(&x, &LOOPS, &then)[&r][1].0 {
                    then = choose_loop(&x, &LOOPS, &then, r);
                    has = false;
                }
            }
            then.trust = stood(&x, &LOOPS, &then);
            let on = verdicts(&x, &LOOPS, &then);
            if !new.iter().all(|i| on.get(i).is_some_and(|a| a[0].0 || a[1].0) && (!is_end(&x, *i) || end_stands(&x, &LOOPS, &then, *i))) {
                if has && !lowers.is_empty() {
                    f.count("removals that fall", 1);

                }
                continue;
            }
            if !lowers.is_empty() {
                f.count(if has { "removals" } else { "answers" }, 1);
                let (had, has_now) = (ends(&x, &v, x.commits[was].on), ends(&x, &then, x.commits[was].on));
                let fell: Vec<Id> = had.difference(&has_now).copied().collect();
                if !fell.is_empty() {
                    f.count(if has { "fells an end" } else { "an answer fells an end" }, 1);
                    if has {
                        f.failed(vec!["ends: a removal fells an end its basis may reach".into()], &format!("seed {seed} removal {was} fells {fell:?} trust {:?}\n{}", v.trust, crate::paths::tiny_trace(&x)));
                        return;
                    }
                }
            }
            w = x;
            at[who] = then;
        }
    })
}

#[test]
fn an_honest_removal_fells_no_end_its_basis_reaches_plain() {
    let f = honest(0, 3_000, Lists::Rule);
    assert!(f.failures == 0 && f.get("removals") > 3_000, "{:?} {:?}", f.kinds, f.fail);
    for how in [Lists::AnyTaking, Lists::IdleLeaves] {
        let f = honest(0, 3_000, how);
        assert!(f.kinds.contains_key("ends"), "{how:?} {:?}", f.kinds);
    }
}

/// By hand: `FROM WORLDS LISTS`. Under the rule about 7 in a million worlds are told: somebody lowers whom they lowered
/// before, beside forks trust had settled, and the new taking, untrusted yet, leaves that trust not at rest. No list
/// mends that: the next rotation does (spec/keys.md §4 Due).
#[test]
#[ignore = "by hand"]
fn an_honest_removal_fells_no_end_its_basis_reaches() {
    let e = |k: &str, d: u64| crate::env_u64(k).unwrap_or(d);
    let how = match std::env::var("LISTS").as_deref() { Ok("any") => Lists::AnyTaking, Ok("idle") => Lists::IdleLeaves, _ => Lists::Rule };
    let f = honest(e("FROM", 0), e("WORLDS", 100_000), how);
    f.print(&format!("{how:?}"));
    for (what, w) in &f.fail {
        println!("{what}\n{w}");
    }
}
