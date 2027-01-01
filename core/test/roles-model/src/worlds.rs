//! Random worlds for the comparison of osis-perm with `model`: anybody's acts, words and successions, at any date, signed
//! with any keys their author ever had.

use crate::model::{FIRST, Commit, Id, KeyId, Keys, Kind, Piece, Set, Tid, World, PUBLIC};
use crate::{Rng, Role};
use std::collections::BTreeSet;

/// (The top bits: the low ones of this generator are linear in the seed's.)
fn pick(rng: &mut Rng, n: usize) -> usize {
    ((rng.next().wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) % n.max(1) as u64) as usize
}

/// What a family of worlds is made of, each a weight.
#[derive(Clone, Copy, Debug)]
pub struct Mix {
    pub actors: usize,
    pub grants: usize,
    pub successions: usize,
    pub words: usize,
    pub content: usize,
    /// Of the grant writes, how many of ten revoke.
    pub revokes: usize,
}

pub const MIXES: [Mix; 5] = [
    Mix { actors: 4, grants: 8, successions: 3, words: 3, content: 3, revokes: 5 },
    // admins that mostly revoke each other
    Mix { actors: 4, grants: 12, successions: 0, words: 3, content: 1, revokes: 8 },
    // one actor's keys, and what hangs on them
    Mix { actors: 2, grants: 4, successions: 6, words: 5, content: 3, revokes: 4 },
    Mix { actors: 3, grants: 6, successions: 4, words: 6, content: 1, revokes: 6 },
    Mix { actors: 5, grants: 8, successions: 1, words: 6, content: 2, revokes: 5 },
];

pub const THING: Tid = 50;
pub const OTHER: Tid = 51;
/// The last ms anything is dated at.
pub const LATE: u64 = 40;

fn first(a: Tid, rng: &mut Rng) -> Keys {
    let k = a * 1000;
    match pick(rng, 3) {
        0 => Keys(Some(k), k, k),
        1 => Keys(Some(k), k + 1, k + 1),
        _ => Keys(Some(k), k + 1, k + 2),
    }
}

/// `n` commits after the start: a thing of actor 1's, on which the others are mostly admins, and another.
pub fn world(rng: &mut Rng, m: &Mix, n: usize) -> World {
    let mut w = World::default();
    for a in 1..=m.actors as Tid {
        let k = first(a, rng);
        w.actors.insert(a, k);
    }
    w.things.insert(THING, 1);
    w.things.insert(OTHER, 1 + pick(rng, m.actors) as Tid);
    for a in 2..=m.actors as Tid {
        let role = [Role::Admin, Role::Admin, Role::Admin, Role::Write][pick(rng, 4)];
        let flag = pick(rng, 4) == 0;
        w.commits.push(Commit { author: 1, keys: [w.actors[&1].0.unwrap()].into(), ts: 1, kind: Kind::On { on: THING, parts: vec![Piece::Grant { actor: a, role, flag, list: None }], names: Set::new(), against: Set::new() } });
    }
    let mut fresh: KeyId = 100_000;
    for _ in 0..n {
        let c = commit(rng, m, &w, &mut fresh);
        if let Kind::Next(k, names) = &c.kind {
            // now and then it puts some out, or hands over
            if names.len() > 1 && pick(rng, 2) == 0 {
                w.puts.insert(w.commits.len(), names.iter().copied().filter(|_| pick(rng, 2) == 0).collect());
            }
            let sets: Vec<Id> = std::iter::once(FIRST).chain((0..w.commits.len()).filter(|&i| w.commits[i].author == c.author && matches!(w.commits[i].kind, Kind::Next(..)))).collect();
            if k.is_none_or(|k| k.0.is_some()) && pick(rng, 5) == 0 {
                w.to.insert(w.commits.len(), sets[pick(rng, sets.len())]);
            }
        }
        w.commits.push(c);
    }
    // now and then the last actor is the public, whose keys nothing replaces
    let last = m.actors as Tid;
    if pick(rng, 4) == 0 && last > 1 && !w.commits.iter().any(|c| c.author == last && matches!(c.kind, Kind::Next(..))) {
        let to = |a: &mut Tid| if *a == last { *a = PUBLIC };
        let k = w.actors.remove(&last).unwrap();
        w.actors.insert(PUBLIC, k);
        w.things.values_mut().for_each(to);
        for c in &mut w.commits {
            to(&mut c.author);
            if let Kind::On { parts, .. } = &mut c.kind {
                parts.iter_mut().for_each(|p| if let Piece::Grant { actor, .. } = p { to(actor) });
            }
        }
    }
    w
}

/// The keys of `a`, first and given, each with whether it is one for admin, or write.
fn keys(w: &World, a: Tid) -> Vec<(KeyId, bool, bool)> {
    let given = w.commits.iter().filter(|c| c.author == a).filter_map(|c| if let Kind::Next(k, _) = &c.kind { *k } else { None });
    let all = std::iter::once(w.actors[&a]).chain(given);
    let mut out = vec![];
    for k in all {
        out.extend(k.0.map(|x| (x, true, k.1 == x)));
        out.push((k.1, k.0 == Some(k.1), true));
        out.push((k.2, k.0 == Some(k.2), k.2 == k.1));
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn some(rng: &mut Rng, of: &[KeyId]) -> BTreeSet<KeyId> {
    // mostly the newest
    let one = |rng: &mut Rng| if pick(rng, 3) > 0 { of[of.len() - 1 - pick(rng, of.len().min(2))] } else { of[pick(rng, of.len())] };
    let mut out = BTreeSet::from([one(rng)]);
    if pick(rng, 4) == 0 {
        out.insert(one(rng));
    }
    out
}

fn commit(rng: &mut Rng, m: &Mix, w: &World, fresh: &mut KeyId) -> Commit {
    let author = 1 + pick(rng, m.actors) as Tid;
    let ts = 2 + pick(rng, LATE as usize - 2) as u64;
    let all = keys(w, author);
    let of = |ok: &dyn Fn(&(KeyId, bool, bool)) -> bool| all.iter().filter(|k| ok(k)).map(|k| k.0).collect::<Vec<_>>();
    let on = if pick(rng, 6) == 0 { OTHER } else { THING };
    let ids: Vec<Id> = (0..w.commits.len()).collect();
    let part = |rng: &mut Rng, few: usize| -> Set { ids.iter().copied().filter(|_| pick(rng, 4) < few).collect() };
    let mut k = pick(rng, m.grants + m.successions + m.words + m.content);
    let role_of = |kind| Commit { author, keys: BTreeSet::new(), ts, kind };
    if k < m.successions {
        let write = pick(rng, 3) == 0;
        let alone = pick(rng, 3) == 0;
        let mut new = || { *fresh += 1; *fresh };
        let (a, b, c) = (new(), new(), new());
        let give = match (write, pick(rng, 8)) {
            (true, 0) => Some(Keys(None, a, b)),
            (true, _) => Some(Keys(None, a, a)),
            (false, 0) => None,
            (false, 1 | 2) => Some(Keys(Some(a), a, a)),
            (false, 3) => Some(Keys(Some(a), b, c)),
            // (now and then a key had before)
            (false, 4) if pick(rng, 3) == 0 => Some(Keys(Some(a), all[pick(rng, all.len())].0, b)),
            (false, _) => Some(Keys(Some(a), b, b)),
        };
        // the sets given so far, mostly one of the newest or two, signed with the key of each; now and then with others
        let given = |c: Id| match w.commits.get(c).map(|c| &c.kind) { Some(Kind::Next(k, _)) => *k, _ => Some(w.actors[&author]).filter(|_| c == FIRST) };
        let sets: Vec<Id> = std::iter::once(FIRST).chain(ids.iter().copied().filter(|&c| w.commits[c].author == author && matches!(w.commits[c].kind, Kind::Next(..)))).collect();
        let key = |c: Id| given(c).and_then(|k| if write { Some(k.1) } else { k.0 });
        let may: Vec<Id> = sets.iter().copied().filter(|&c| key(c).is_some() || pick(rng, 20) == 0).collect();
        let one = |rng: &mut Rng| if pick(rng, 3) > 0 { may[may.len() - 1 - pick(rng, may.len().min(2))] } else { may[pick(rng, may.len())] };
        let mut names = Set::from([one(rng)]);
        if pick(rng, 4) == 0 {
            names.insert(one(rng));
        }
        let mut signed: BTreeSet<KeyId> = names.iter().filter_map(|&c| key(c)).collect();
        if signed.is_empty() || pick(rng, 12) == 0 {
            signed = some(rng, &of(&|k| if write { k.2 } else { k.1 }));
        }
        if pick(rng, 3) == 0 {
            // (or each set with one of these keys)
            names.extend(may.iter().copied().filter(|&c| key(c).is_some_and(|k| signed.contains(&k))));
        }
        // some, all or none of its author's write successions so far
        let few = pick(rng, 5);
        names.extend(sets.iter().copied().filter(|&c| !write && given(c).is_some_and(|k| k.0.is_none())).filter(|_| pick(rng, 4) < few));
        // (or it gives a write key again it is signed with)
        let give = match (give, signed.first()) {
            (Some(Keys(None, _, r)), Some(&k)) if alone => Some(Keys(None, k, r)),
            _ => give,
        };
        return Commit { keys: signed, ..role_of(Kind::Next(give, names)) };
    }
    k -= m.successions;
    let any = of(&|k| k.1);
    let any = if pick(rng, 3) == 0 { of(&|_| true) } else { any };
    let keys = some(rng, &any);
    if k < m.content {
        let any = of(&|k| k.2 || k.1);
        let piece = match pick(rng, 5) {
            0 => Piece::Purge,
            1 => Piece::Content { needs: Role::Admin },
            2 => Piece::Content { needs: Role::Read },
            _ => Piece::Content { needs: Role::Write },
        };
        return Commit { keys: some(rng, &any), ..role_of(Kind::On { on, parts: vec![piece], names: Set::new(), against: Set::new() }) };
    }
    k -= m.content;
    let takes = |c: Id| matches!(w.commits[c].kind, Kind::Next(..)) || w.parts(c).iter().any(|p| matches!(p, Piece::Grant { list: Some(_), .. }));
    let words = |rng: &mut Rng, few: usize| -> (Set, Set) {
        let against: Vec<Id> = ids.iter().copied().filter(|&c| takes(c)).collect();
        let mut a: Set = against.iter().copied().filter(|_| pick(rng, 3) == 0).collect();
        if let Some(&x) = against.get(pick(rng, against.len())) {
            a.insert(x);
        }
        (part(rng, few), a)
    };
    if k < m.words {
        let (names, against) = words(rng, 2);
        return Commit { keys, ..role_of(Kind::On { on, parts: vec![], names, against }) };
    }
    let grant = |rng: &mut Rng| {
        let actor = 1 + pick(rng, m.actors) as Tid;
        let revoke = pick(rng, 10) < m.revokes;
        let role = if revoke { [Role::None, Role::None, Role::None, Role::Write][pick(rng, 4)] } else { [Role::Admin, Role::Admin, Role::Write, Role::Read, Role::Sync][pick(rng, 5)] };
        let few = pick(rng, 5);
        let list = (revoke || pick(rng, 3) == 0).then(|| part(rng, few));
        Piece::Grant { actor, role, flag: pick(rng, 5) == 0 && role > Role::None, list }
    };
    let mut parts = vec![grant(rng)];
    if pick(rng, 6) == 0 {
        parts.push(grant(rng));
    }
    let (names, against) = if pick(rng, 5) == 0 { words(rng, 2) } else { Default::default() };
    // (one list, as a commit has)
    let list = parts.iter().find_map(|p| if let Piece::Grant { list: Some(l), .. } = p { Some(l.clone()) } else { None });
    for p in &mut parts {
        if let Piece::Grant { list: l @ Some(_), .. } = p {
            l.clone_from(&list);
        }
    }
    Commit { keys, ..role_of(Kind::On { on, parts, names, against }) }
}
