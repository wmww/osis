//! Random worlds of every kind of role write, for the searches here and for osis-perm's comparison with the rule.

use super::*;
use crate::Rng;
use Role::{Admin, None as Out, Read, Write};

const ALICE: Thing = 1;
const BOB: Thing = 2;
const CAROL: Thing = 3;
/// A thing that is an actor, and one it may hold a role on.
pub const M: Thing = 7;
pub const DOC: Thing = 8;

fn list(ids: &[Id]) -> Set {
    ids.iter().copied().collect()
}

/// A world of every kind of role write on an account M, a thing DOC it has a role on and a thing A of one founder,
/// by six people and two keys, any of them acting along any path at any date, with any list.
pub fn any_world(rng: &mut Rng, acts: usize) -> World {
    let mut w = World::new(&[(ALICE, M), (M, DOC), (ALICE, A)]);
    for p in [BOB, CAROL] {
        w.grant(ALICE, 1, &[], M, p, Admin, &[]);
        w.grant(ALICE, 1, &[], A, p, Admin, &[]);
    }
    while w.commits.len() < 4 + acts {
        let ts = 5 + 5 * rng.below(12) as u32;
        any_act(&mut w, rng, ts);
    }
    w
}

/// Admins of one thing or two that mostly remove each other, with content, vouches and returns between.
pub fn mostly_removals(rng: &mut Rng, acts: usize) -> World {
    let (deep, cast) = (pick(rng, 3) == 0, 2 + pick(rng, 3));
    let acts = acts + 3;
    let mut w = World::new(if deep { &[(ALICE, M), (M, DOC)] } else { &[(ALICE, A)] });
    let on = if deep { M } else { A };
    let team = 2 + pick(rng, 3) as Thing;
    for p in 2..=team { w.grant(ALICE, 1, &[], on, p, Admin, &[]); }
    if deep && pick(rng, 2) == 0 { w.push(ALICE, 1, &[], M, Kind::Make); }
    for _ in 0..acts {
        let ts = 2 + pick(rng, 12) as u32;
        let (who, to) = (1 + pick(rng, cast) as Thing, 1 + pick(rng, cast) as Thing);
        let (at, path): (Thing, Vec<Thing>) = if deep && pick(rng, 4) == 0 { (DOC, if pick(rng, 4) == 0 { vec![] } else { vec![M] }) } else { (on, vec![]) };
        let (some, late) = (pick(rng, 4), pick(rng, 6) == 0);
        let l: Vec<Id> = w.through((to, at), |i| late || w.commits[i].ts <= ts).into_iter().filter(|_| pick(rng, 4) < some).collect();
        let mut k = Kind::set(to, [Out, Out, Out, Read, Write, Admin, Admin][pick(rng, 7)]).listing(list(&l));
        if pick(rng, 8) == 0 { k = k.may_grant() }
        match pick(rng, 13) {
            0..=2 => { w.push(who, ts, &path, at, Kind::Content); }
            3 => {
                let rs: Vec<Id> = (0..w.commits.len()).filter(|&i| w.lowers(i).is_some()).collect();
                let cs: Vec<Id> = (0..w.commits.len()).filter(|&i| i % 3 != 0 || matches!(w.commits[i].kind, Kind::Content)).collect();
                if !rs.is_empty() { let r = rs[pick(rng, rs.len())]; w.vouch(who, w.commits[r].ts + 1 + pick(rng, 3) as u32, &path, at, r, &cs); }
            }
            4 if deep => { w.push(who, ts, &[], M, if pick(rng, 3) == 0 { Kind::Make } else { Kind::Close }); }
            _ => { let i = w.push(who, ts, &path, at, k); if pick(rng, 5) == 0 { w.unlisted.insert(i); } }
        }
    }
    w
}

/// (The top bits: the low ones of this generator are linear in the seed's.)
fn pick(rng: &mut Rng, n: usize) -> usize { ((rng.next().wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) % n as u64) as usize }

pub fn any_act(w: &mut World, rng: &mut Rng, ts: u32) {
    let who = 1 + rng.below(4) as Thing;
    let (on, path): (Thing, Vec<Thing>) = match rng.below(5) { 0 | 1 => (A, vec![]), 2 => (M, vec![]), 3 => (DOC, vec![M]), _ => (DOC, vec![]) };
    let key = match rng.below(8) { 0 => KEYS | 60, 1 => KEYS | 61, _ => own_key(who) };
    let part = |rng: &mut Rng, w: &World| {
        let holder = if rng.below(12) == 0 { M } else { 1 + rng.below(4) as Thing };
        let mut k = Kind::set(holder, [Admin, Admin, Write, Read, Out, Out, Out][rng.below(7)]);
        if rng.below(4) == 0 {
            k = k.may_grant();
        }
        let grant = (holder, on);
        let half = rng.below(5);
        let l: Vec<Id> = w.through(grant, |_| true).into_iter().filter(|_| half < 3 || (half == 3 && rng.below(2) == 0)).collect();
        k.listing(list(&l))
    };
    match rng.below(16) {
        0 => { w.push_signed(key, who, ts, &[], M, Kind::Close); }
        1 | 14 => {
            // against any lowering, for anything
            let rs: Vec<Id> = (0..w.commits.len()).filter(|&i| w.lowers(i).is_some()).collect();
            let l: Set = (0..w.commits.len()).filter(|_| rng.below(2) == 0).collect();
            match rs.get(rng.below(rs.len().max(1))) {
                Some(&r) => w.push_signed(key, who, w.commits[r].ts + 5 * rng.below(5) as u32, &path, on, Kind::Vouch { removal: r, list: l }),
                None => w.push_signed(key, who, ts, &path, on, Kind::Content),
            };
        }
        2 => {
            // a key of `who`, added or taken by whoever acts as them
            let k = Kind::set(KEYS | (60 + rng.below(2) as Thing), if rng.below(2) == 0 { Admin } else { Out });
            w.push_signed(key, who, ts, &[], who, k);
        }
        3 | 4 => {
            let two = vec![part(rng, w), part(rng, w)];
            w.commit_signed(key, who, ts, &path, on, two, &[]);
        }
        5 => { let _ = w.push_signed(key, who, ts, if on == DOC { &[] } else { &path }, on, Kind::set(if on == DOC { M } else { who }, Out)); }
        6 | 7 => { w.push_signed(key, who, ts, &path, on, Kind::Content); }
        _ => { let k = part(rng, w); w.push_signed(key, who, ts, &path, on, k); }
    }
    // one that gives a role may carry no list
    if rng.below(3) == 0 {
        let cid = w.cid(w.commits.len() - 1);
        w.unlisted.extend(w.part_ids(cid).collect::<Vec<_>>());
    }
}

