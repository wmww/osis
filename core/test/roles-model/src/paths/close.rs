//! A holder's close (spec/permissions.md §1.5 Close): its un-making (`Kind::Close`), a request
//! destroying it (`Names::Destroy`), both closing parts, or its record's `expires`.
//!
//! Random worlds: authors P1..P3 (own keys), actors G1 (P1's) and G2 (P2's), targets A1 (P3's) and
//! A2 (minted with G1, so G1 holds a record grant). Grants at the start give P1..P3 roles on the
//! actors (each actor may hold one on the other: a cycle) and the actors write or admin on A1. Then
//! events at distinct `ts`: content on A1 and A2 along paths through G1 and G2, grant writes
//! (lowerings listing a random part of what came before), un-makings and destructions of an actor
//! along a path to it, and an expiry of an actor.
//!
//! Properties (`check`):
//! - **after close**: no applied grant-class part, no valid content and no roster entry rests on a
//!   grant held by a closed thing for a `ts` after its close (the earliest applied closing part of
//!   it, or its `expires`), read from the reading's applied set alone;
//! - **final**: a grant to a closed thing by an admin of the target, written after, gives nothing;
//! - **as self-removals**: where no grant giving a role is written to a thing after its first
//!   closing part and it has no `expires`, the reading is the one where each closing part, besides
//!   itself, is a self-removal of every grant its thing holds by the same author along the same path
//!   (its lists naming them where they name it), closes ending nothing: a close puts nothing in
//!   question, needs admin on its thing, and falls with what it rests on, exactly as those do;
//! - **order**: the reading does not depend on the order the commits were pushed (every `ts`
//!   distinct).
//!
//! Control: `Close::Off` fails after close.

use super::*;
use crate::Findings;

const P1: Thing = 1;
const P2: Thing = 2;
const P3: Thing = 3;
const G1: Thing = 4;
const G2: Thing = 5;
const A1: Thing = 6;
const A2: Thing = 7;
const THINGS: [Thing; 7] = [P1, P2, P3, G1, G2, A1, A2];
const MIDS: [Thing; 2] = [G1, G2];

pub type CStats = Findings<u64>;

/// A world and its index.
pub struct CWorld {
    pub i: u64,
    pub w: World,
}

/// The world's records: G1 minted with P1, G2 with P2, A1 with P3, A2 with G1.
pub fn records() -> Vec<Grant> {
    vec![(P1, G1), (P2, G2), (P3, A1), (G1, A2)]
}

fn pick<T: Copy>(rng: &mut Rng, xs: &[T]) -> T {
    xs[rng.below(xs.len())]
}

/// Random world `i`.
pub fn close_world(i: u64) -> CWorld {
    let mut rng = Rng::thread(0xc105e, i as usize);
    let mut w = World::new(&records());
    let mut ts = 1;
    let mut next = || {
        ts += 1;
        ts
    };
    let roles = [Role::Admin, Role::Write, Role::None];
    // the start: P1..P3 on the actors, an actor on the other, the actors on A1
    for (on, by, holders) in [(G1, P1, [P2, P3, G2]), (G2, P2, [P1, P3, G1]), (A1, P3, [G1, G2, P1])] {
        for h in holders {
            let r = pick(&mut rng, &roles);
            if r > Role::None {
                w.grant(by, next(), &[], on, h, r, &[]);
            }
        }
    }
    let paths: [&[Thing]; 5] = [&[], &[G1], &[G2], &[G1, G2], &[G2, G1]];
    let n = 4 + rng.below(8);
    for _ in 0..n {
        let s = pick(&mut rng, &[P1, P2, P3]);
        let path = pick(&mut rng, &paths);
        let t = next();
        let earlier: Vec<Id> = (0..w.commits.len()).filter(|_| rng.below(3) > 0).collect();
        let all: Vec<Id> = (0..w.commits.len()).collect();
        let f = if rng.below(2) == 0 { all } else { earlier };
        match rng.below(12) {
            0..=3 => {
                w.content(s, t, path, pick(&mut rng, &[A1, A2]));
            }
            4..=6 => {
                let on = pick(&mut rng, &[G1, G2, A1, A2]);
                let holder = pick(&mut rng, &[P1, P2, P3, G1, G2]);
                w.grant(s, t, path, on, holder, pick(&mut rng, &roles), &f);
            }
            7 | 8 => {
                // an actor's mint admin removes a holder, listing part of what came before
                let (g, m) = pick(&mut rng, &[(G1, P1), (G2, P2)]);
                let f: Vec<Id> = (0..w.commits.len()).filter(|_| rng.below(4) > 0).collect();
                w.grant(m, t, &[], g, pick(&mut rng, &[P1, P2, P3, G1, G2]), Role::None, &f);
            }
            _ => {
                // most often a holder on the actor closes it directly, whose grant may fall later
                let (g, s, path) = if rng.below(3) > 0 { let (g, m) = pick(&mut rng, &[(G1, P2), (G1, P3), (G2, P1), (G2, P3)]); (g, m, &[][..]) } else { (pick(&mut rng, &MIDS), s, path) };
                if rng.below(3) > 0 {
                    w.push(s, t, path, g, Kind::Close);
                } else {
                    w.request(s, t, path, g, Names::Destroy);
                }
            }
        }
    }
    for g in MIDS {
        if rng.below(6) == 0 {
            let at = 2 + rng.below(ts as usize) as u32;
            w.expires.insert(g, at);
        }
    }
    CWorld { i, w }
}

/// The first `ts` after each closed thing's close, read from the reading's applied set and the
/// world's expiries alone.
pub fn closes(w: &World, rd: &Reading) -> BTreeMap<Thing, u32> {
    let mut out: BTreeMap<Thing, u32> = w.expires.clone();
    for &i in &rd.applied {
        if let Some(g) = w.closes(i) {
            let x = out.entry(g).or_insert(u32::MAX);
            *x = (*x).min(w.commits[i].ts + 1);
        }
    }
    out
}

/// The failures of world `cw` under `rules`.
pub fn close_check(cw: &CWorld, rules: &Rules, st: &mut CStats) {
    let w = &cw.w;
    st.worlds += 1;
    let v = View::all(w);
    let rd = judge(w, rules, &v);
    let mut fails = vec![];
    let closed = closes(w, &rd);
    st.count("closed", closed.len() as u64);
    st.count("closes fallen", (0..w.commits.len()).filter(|i| w.closes(*i).is_some() && !rd.applied.contains(i)).count() as u64);
    // after close
    for &i in rd.applied.iter().chain(&rd.valid) {
        let ts = w.commits[i].ts;
        if let Some(e) = w.rests(i).iter().find(|e| closed.get(&e.0).is_some_and(|&from| ts >= from)) {
            fails.push(format!("after close: {i} at {ts} rests on {e:?}"));
        }
    }
    for (e, r) in &rd.roles {
        if closed.contains_key(&e.0) && *r > Role::None {
            fails.push(format!("after close: {e:?} holds {r:?} in the end"));
        }
    }
    // final: the target's record holder grants the closed thing admin after everything
    let last = w.commits.iter().map(|c| c.ts).max().unwrap_or(1) + 1;
    for (&g, _) in &closed {
        for &(m, x) in records().iter().filter(|e| e.1 != g && e.0 != g && !MIDS.contains(&e.0)) {
            let mut w2 = w.clone();
            let j = w2.grant(m, last, &[], x, g, Role::Admin, &[]);
            let rd2 = judge(&w2, rules, &View::all(&w2));
            if rd2.applied.contains(&j) {
                st.count("re-grants after close", 1);
                if rd2.role(g, x) > Role::None {
                    fails.push(format!("final: {g} holds {:?} on {x} after a grant to it after its close", rd2.role(g, x)));
                }
            }
        }
    }
    // as self-removals
    // (at an open fork a self-removal on the forked thing is undecided, where the close is not)
    let settled = loops::open_loops(w, rules, &v).is_empty();
    if let Some((rw, rv)) = as_self_removals(w).filter(|_| settled) {
        st.count("as self-removals", 1);
        let off = Rules { close: Close::Off, ..*rules };
        let (a, b) = (seen(w, rules, &v), seen(&rw, &off, &rv));
        if a != b {
            fails.push(format!("as self-removals: the readings differ: {a:?} / {b:?}"));
        }
    }
    // order
    let rev: Vec<Id> = (0..w.commits.len()).rev().collect();
    let (rw, map) = pushed(w, &rev);
    let rd2 = judge(&rw, rules, &View::all(&rw));
    let back = |s: &Set| s.iter().map(|j| *map.iter().find(|(_, n)| *n == j).unwrap().0).collect::<Set>();
    let fin = |rd: &Reading| rd.roles.iter().filter(|(_, r)| **r > Role::None).map(|(e, r)| (*e, *r)).collect::<Vec<_>>();
    if back(&rd2.valid) != rd.valid || back(&rd2.applied) != rd.applied || back(&rd2.purged) != rd.purged || fin(&rd2) != fin(&rd) {
        fails.push("order: the reading changes with the order the commits were pushed".to_string());
    }
    st.failed(fails, &cw.i);
}

/// What a reading gives over time and in the end, and which content counts.
fn seen(w: &World, rules: &Rules, v: &View) -> (BTreeMap<(Grant, u32), Role>, Set, Set) {
    let grants: BTreeSet<Grant> = (0..w.commits.len()).filter_map(|i| w.sets(i)).chain(w.records.iter().copied()).collect();
    let last = w.commits.iter().map(|c| c.ts).max().unwrap_or(0) + 1;
    let of: Vec<(Grant, Key)> = grants.iter().flat_map(|&e| (0..=last).chain([u32::MAX]).map(move |t| (e, (t, 0, 0)))).collect();
    let roles = of.iter().map(|x| (x.0, x.1.0)).zip(loops::roles_at(w, rules, v, &of)).filter(|x| x.1 > Role::None).collect();
    let rd = judge(w, rules, v);
    (roles, rd.valid, rd.purged)
}

/// `w`'s commits pushed in the order `ids`, and each one's new number.
fn pushed(w: &World, ids: &[Id]) -> (World, BTreeMap<Id, Id>) {
    let map: BTreeMap<Id, Id> = ids.iter().enumerate().map(|(k, &i)| (i, k)).collect();
    let mut out = World::new(&w.records);
    out.expires = w.expires.clone();
    for &i in ids {
        let c = &w.commits[i];
        let mut kind = c.kind.clone();
        match &mut kind {
            Kind::Grant { frontier: l, .. } | Kind::Addendum { list: l, .. } | Kind::Cover { carries: l } => *l = l.iter().map(|j| map[j]).collect(),
            _ => {}
        }
        out.put(c.key, c.author, c.ts, &c.path, c.on, kind, &c.direct);
    }
    (out, map)
}

/// The reference world of `as self-removals` (the module doc) and its view, where the world has
/// no expiry and no grant giving a role written to a thing after a closing part of it.
pub fn as_self_removals(w: &World) -> Option<(World, View)> {
    if !w.expires.is_empty() {
        return None;
    }
    let cl: Vec<Id> = (0..w.commits.len()).filter(|&i| w.closes(i).is_some()).collect();
    if cl.is_empty() {
        return None;
    }
    for &c in &cl {
        let (g, ts) = (w.commits[c].on, w.commits[c].ts);
        let regrant = |i: Id| matches!(&w.commits[i].kind, Kind::Grant { holder, role, .. } if *holder == g && *role > Role::None);
        if (0..w.commits.len()).any(|i| w.commits[i].ts > ts && regrant(i)) {
            return None;
        }
    }
    let mut rw = w.clone();
    let mut extra: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
    for &c in &cl {
        let cc = w.commits[c].clone();
        let mut path = cc.path.clone();
        path.push(cc.on);
        for x in THINGS.into_iter().filter(|&x| x != cc.on) {
            let j = rw.push(cc.author, cc.ts, &path, x, Kind::set(cc.on, Role::None));
            extra.entry(c).or_default().push(j);
        }
    }
    // a list naming a closing part names its self-removals; a close rests on its path alone, not
    // on the grants it ends, so a write on such a grant names the self-removal of it (else a
    // lowering of it would put the self-removal in question, finding 14)
    for i in 0..w.commits.len() {
        let Kind::Grant { frontier, .. } = &w.commits[i].kind else { continue };
        let ends = |j: Id| w.sets(i) == rw.sets(j);
        let named: Vec<Id> = extra.iter().flat_map(|(c, js)| js.iter().copied().filter(move |&j| frontier.iter().any(|&e| w.names(e, *c)) || ends(j))).collect();
        if named.is_empty() {
            continue;
        }
        let mut f = frontier.clone();
        f.extend(named);
        rw.edit(i, |k| k.listing(f));
    }
    let v = View::all(&rw);
    Some((rw, v))
}

/// Worlds `start..start + n` on every core.
pub fn close_run_from(start: u64, n: u64, rules: &Rules) -> CStats {
    crate::on_every_core(|th, threads, st: &mut CStats| {
        for i in (start + th as u64..start + n).step_by(threads) {
            close_check(&close_world(i), rules, st);
        }
    })
}

#[cfg(test)]
mod tests;
