//! The rule of `loops` on every kind of role write, by hand worlds, each with the control its
//! clause answers; then random worlds of them all.

use super::*;
use Role::{Read, Write};

const DAVE: Thing = 4;
/// A thing that is an actor, and one it may hold a role on.
const M: Thing = 7;
const DOC: Thing = 8;

const fn but(judging: Judging) -> Rules {
    Rules { judging, ..LOOPS }
}

fn stands(w: &World, r: &Rules, trust: &[Id], i: Id) -> bool {
    judge(w, r, &View::all(w).trusting(trust)).applied.contains(&i)
}

fn open(w: &World, r: &Rules, trust: &[Id]) -> usize {
    open_loops(w, r, &View::all(w).trusting(trust)).len()
}

/// Bob and Carol removed each other and a node took Bob's side; Alice ended it for Carol. Bob, out, dates
/// back a removal of Alice. A node that goes on trusting Bob's first removal, which fell, reads both
/// Carol and Bob out, unshown.
#[test]
fn what_fell_is_trusted_no_more() {
    let (mut w, g) = team(&[BOB, CAROL]);
    let bc = w.grant(BOB, 5, &[], A, CAROL, Out, &[g[1]]);
    w.grant(CAROL, 6, &[], A, BOB, Out, &[g[0]]);
    let a = w.grant(ALICE, 9, &[], A, BOB, Out, &[g[0]]);
    let was = View::all(&w).trusting(&[bc]);
    let now = stood(&w, &LOOPS, &was);
    assert!(judge(&w, &LOOPS, &was).role(CAROL, A) == Admin && !now.contains(&bc) && now.contains(&a));
    w.grant(BOB, 8, &[], A, ALICE, Out, &g);
    let read = |trust: Set| judge(&w, &LOOPS, &View { trust, ..View::all(&w) });
    let rd = read(now.clone());
    assert!(rd.role(CAROL, A) == Admin && rd.role(BOB, A) == Out && rd.role(ALICE, A) == Admin);
    let rd = read(now.into_iter().chain([bc]).collect());
    assert!(rd.role(CAROL, A) == Out && rd.role(BOB, A) == Out);
}

/// Bob takes back his removal of Carol by a leave dated before it. Today that ends their fork at every
/// node. Here the leave joins the loop. What ends it for nodes on a side is to grant her again and leave.
#[test]
fn one_of_a_pair_gives_way() {
    let pair = || {
        let (mut w, g) = team(&[BOB, CAROL]);
        let bc = w.grant(BOB, 5, &[], A, CAROL, Out, &[g[1]]);
        let cb = w.grant(CAROL, 6, &[], A, BOB, Out, &[g[0]]);
        (w, bc, cb)
    };
    let (mut w, bc, cb) = pair();
    w.grant(BOB, 4, &[], A, BOB, Out, &[]);
    for t in [&[][..], &[bc], &[cb]] {
        assert_eq!(read(&w, &rules(None, Judging::Walk), t).rd.role(CAROL, A), Admin);
    }
    assert_eq!(open(&w, &LOOPS, &[]), 1);
    assert_eq!(read(&w, &LOOPS, &[bc]).rd.role(CAROL, A), Out);
    assert_eq!(open(&w, &but(Judging::Yields), &[]), 0);
    let (mut w, bc, cb) = pair();
    w.grant(BOB, 9, &[], A, CAROL, Admin, &[]);
    w.grant(BOB, 10, &[], A, BOB, Out, &[]);
    for t in [bc, cb] {
        let rd = read(&w, &LOOPS, &[t]).rd;
        assert!(rd.role(CAROL, A) == Admin && rd.role(BOB, A) == Out);
    }
    assert_eq!(open(&w, &LOOPS, &[]), 1);
}

/// Removed and granted again, twice; a leave and a return; two admins who hand the role to and fro; an
/// account whose devices remove each other, which forks the account and leaves the thing alone.
#[test]
fn honest_comings_and_goings() {
    let mut w = World::new(&[(ALICE, A)]);
    let mut all = vec![];
    for t in [1, 11, 21] {
        all.push(w.grant(ALICE, t, &[], A, BOB, Admin, &[]));
        all.push(w.grant(BOB, t + 2, &[], A, 10 + t as Thing, Admin, &[]));
        let l = all.clone();
        all.push(w.grant(ALICE, t + 5, &[], A, BOB, Out, &l));
    }
    let late = w.grant(BOB, 18, &[], A, DAVE, Admin, &[]);
    let rd = read(&w, &LOOPS, &[]).rd;
    assert!(all.iter().all(|i| rd.applied.contains(i)) && !rd.applied.contains(&late));

    let mut w = World::new(&[(ALICE, A)]);
    w.grant(ALICE, 1, &[], A, BOB, Admin, &[]);
    let kept = w.grant(BOB, 2, &[], A, CAROL, Admin, &[]);
    w.grant(BOB, 3, &[], A, BOB, Out, &[]);
    let away = w.grant(BOB, 4, &[], A, DAVE, Admin, &[]);
    w.grant(CAROL, 5, &[], A, BOB, Admin, &[]);
    let back = w.grant(BOB, 6, &[], A, ERIN, Admin, &[]);
    w.grant(ALICE, 7, &[], A, ALICE, Out, &[]);
    w.grant(BOB, 8, &[], A, ALICE, Admin, &[]);
    let last = w.grant(ALICE, 9, &[], A, CAROL, Out, &(0..8).collect::<Vec<_>>());
    let rd = read(&w, &LOOPS, &[]).rd;
    assert!([kept, back, last].iter().all(|i| rd.applied.contains(i)) && !rd.applied.contains(&away));

    let (d1, d2) = (20, 21);
    let mut w = World::new(&[(d1, M), (M, DOC)]);
    let g2 = w.grant(d1, 1, &[], M, d2, Admin, &[]);
    let x = w.grant(d2, 2, &[M], DOC, DAVE, Write, &[]);
    w.grant(d1, 5, &[], M, d2, Out, &[g2, x]);
    w.grant(d2, 6, &[], M, d1, Out, &[g2]);
    assert!(open(&w, &LOOPS, &[]) == 1 && read(&w, &LOOPS, &[]).rd.role(M, DOC) == Admin);
}

/// Bob, an admin lowered to write: his grant of Erin that the lowering does not name falls, his later
/// content stands, his later grant does not. Lowered to write with the flag, he keeps what a flag gives.
#[test]
fn a_lowering_takes_what_needs_more_than_it_leaves() {
    let (mut w, _) = team(&[BOB]);
    let e = w.grant(BOB, 3, &[], A, ERIN, Admin, &[]);
    let d = w.grant(BOB, 4, &[], A, DAVE, Write, &[]);
    let r = w.grant(ALICE, 5, &[], A, BOB, Write, &[]);
    let late = w.grant(BOB, 6, &[], A, CAROL, Write, &[]);
    let c = w.content(BOB, 6, &[], A);
    let rd = read(&w, &LOOPS, &[]).rd;
    assert!(rd.applied.contains(&r) && ![e, d, late].iter().any(|i| rd.applied.contains(i)) && rd.valid.contains(&c));
    w.edit(r, |k| k.may_grant());
    let rd = read(&w, &LOOPS, &[]).rd;
    assert!(!rd.applied.contains(&e) && rd.applied.contains(&d) && rd.applied.contains(&late));
}

/// Wendy adds actors by a flag, only where there is no grant: Bob stays a reader. Two who add Dave at
/// once: he stays when the first is taken. Without that clause she raises Bob, and takes nothing from
/// Carol, an admin.
#[test]
fn a_flag_gives_and_takes_nothing() {
    let wendy = MALLORY;
    let (mut w, _) = team(&[CAROL]);
    w.grant_flagged(ALICE, 1, &[], A, wendy, Write, &[]);
    w.grant(ALICE, 1, &[], A, BOB, Read, &[]);
    w.push(wendy, 3, &[], A, Kind::set(BOB, Write));
    w.push(wendy, 3, &[], A, Kind::set(CAROL, Read));
    let late = w.grant(CAROL, 4, &[], A, ERIN, Admin, &[]);
    let raises = but(Judging::Loops);
    let rd = read(&w, &raises, &[]).rd;
    assert!(rd.role(BOB, A) == Write && rd.role(CAROL, A) == Admin && rd.applied.contains(&late));
    let rd = read(&w, &LOOPS, &[]).rd;
    assert!(rd.role(BOB, A) == Read && rd.role(CAROL, A) == Admin && rd.applied.contains(&late));
    let d1 = w.push(wendy, 5, &[], A, Kind::set(DAVE, Write));
    w.grant_flagged(ALICE, 1, &[], A, 9, Write, &[]);
    let d2 = w.push(9, 6, &[], A, Kind::set(DAVE, Write));
    assert!(stands(&w, &raises, &[], d1) && stands(&w, &raises, &[], d2) && !stands(&w, &LOOPS, &[], d2));
    w.grant(ALICE, 7, &[], A, wendy, Out, &[]);
    for r in [LOOPS, raises] {
        assert!(read(&w, &r, &[]).rd.role(DAVE, A) == Write && !stands(&w, &r, &[], d1));
    }
}

/// An end put on Carol's admin: what she did before it stands, unnamed, and what she dates after it does not,
/// though the grant it changed stands. Control: an end strikes nothing. She removes Bob, who set it, from
/// after it: a fork of an end and a removal. An end already past when written is a removal.
#[test]
fn an_end_is_a_removal_from_its_day_on() {
    let (mut w, g) = team(&[BOB, CAROL]);
    let end = w.push(BOB, 5, &[], A, Kind::set(CAROL, Admin).until(20));
    let before = w.grant(CAROL, 10, &[], A, DAVE, Admin, &[]);
    let after = w.grant(CAROL, 25, &[], A, ERIN, Admin, &[]);
    assert!(stands(&w, &LOOPS, &[], before) && !stands(&w, &LOOPS, &[], after) && stands(&w, &but(Judging::EndsIdle), &[], after));
    let mut x = w.clone();
    let r = x.grant(CAROL, 26, &[], A, BOB, Out, &[g[0]]);
    assert_eq!(open_loops(&x, &LOOPS, &View::all(&x)), [vec![end, r]]);
    assert!(stands(&x, &LOOPS, &[end], end) && !stands(&x, &LOOPS, &[end], r) && !stands(&x, &LOOPS, &[r], end));
    let past = w.push(ALICE, 30, &[], A, Kind::set(CAROL, Admin).until(8));
    assert!(!stands(&w, &LOOPS, &[], before) && stands(&w, &LOOPS, &[], past));
}

/// A finalize says that a grant ended: no act stands or falls by it, also one written over a renewal.
#[test]
fn a_finalize_strikes_nothing() {
    let build = |fin: bool| {
        let (mut w, _) = team(&[CAROL]);
        w.push(ALICE, 2, &[], A, Kind::set(BOB, Admin).until(10));
        w.grant(BOB, 5, &[], A, DAVE, Admin, &[]);
        w.push(ALICE, 9, &[], A, Kind::set(BOB, Admin).until(30));
        w.grant(BOB, 20, &[], A, ERIN, Admin, &[]);
        if fin {
            w.push(CAROL, 12, &[], A, Kind::finalize(BOB));
            w.push(CAROL, 31, &[], A, Kind::finalize(BOB));
        }
        let mut on = read(&w, &LOOPS, &[]).rd.applied;
        on.retain(|&i| !matches!(w.commits[i].kind, Kind::Grant { finalize: true, .. }));
        on
    };
    assert!(build(false).len() == 5 && build(false) == build(true));
}

/// M, un-made, holds nothing from then on, whatever it is granted; what was done through it before
/// stands. The un-making falls with its author's removal that does not name it. Control: a grant
/// after the close gives again.
#[test]
fn a_close_is_a_leave_of_everything() {
    let mut w = World::new(&[(ALICE, M), (ALICE, DOC)]);
    w.grant(ALICE, 1, &[], M, BOB, Admin, &[]);
    w.grant(ALICE, 1, &[], DOC, M, Admin, &[]);
    let before = w.grant(BOB, 3, &[M], DOC, DAVE, Write, &[]);
    let close = w.push(BOB, 5, &[], M, Kind::Close);
    let after = w.grant(BOB, 6, &[M], DOC, ERIN, Write, &[]);
    w.grant(ALICE, 7, &[], DOC, M, Admin, &[before]);
    let again = w.grant(BOB, 8, &[M], DOC, CAROL, Write, &[]);
    let on = |w: &World, r: &Rules| [before, close, after, again].map(|i| stands(w, r, &[], i));
    assert_eq!(on(&w, &LOOPS), [true, true, false, false]);
    assert_eq!(on(&w, &Rules { close: Close::NotFinal, ..LOOPS }), [true, true, false, true]);
    w.grant(ALICE, 9, &[], M, BOB, Out, &[before, again]);
    assert_eq!(on(&w, &LOOPS), [true, false, false, true]);
}

/// M holds roles from its making. Bob made it an actor and Alice removes him, not having received that. Its
/// role stays, as the making could have applied. Control: where it must stand, all M did goes.
#[test]
fn a_making_is_a_ground_that_need_not_stand() {
    let mut w = World::new(&[(ALICE, M), (CAROL, DOC)]);
    w.grant(ALICE, 1, &[], M, BOB, Admin, &[]);
    w.push(BOB, 4, &[], M, Kind::Make);
    w.grant(CAROL, 2, &[], DOC, M, Admin, &[]);
    let early = w.grant(ALICE, 3, &[M], DOC, DAVE, Write, &[]);
    let late = w.grant(ALICE, 5, &[M], DOC, ERIN, Write, &[]);
    assert!(!stands(&w, &LOOPS, &[], early) && stands(&w, &LOOPS, &[], late));
    w.grant(ALICE, 6, &[], M, BOB, Out, &[]);
    assert!(stands(&w, &LOOPS, &[], late) && !stands(&w, &but(Judging::MakingStands), &[], late));
}

/// Keys are actors: a key's removal takes what it signed unnamed; a key that leaves ends itself alone;
/// two keys of one account that remove each other are a fork of that account.
#[test]
fn key_actors_are_actors() {
    let (k, k2) = (KEYS | 60, KEYS | 61);
    let mut w = World::new(&[(ALICE, DOC)]);
    let g = w.push(ALICE, 1, &[], ALICE, Kind::set(k, Admin));
    let a = w.push_signed(k, ALICE, 2, &[], DOC, Kind::set(DAVE, Write));
    let b = w.push_signed(k, ALICE, 3, &[], DOC, Kind::set(ERIN, Write));
    let mut x = w.clone();
    x.grant(ALICE, 5, &[], ALICE, k, Out, &[a]);
    assert!(stands(&x, &LOOPS, &[], a) && !stands(&x, &LOOPS, &[], b));
    let mut x = w.clone();
    let own = x.push_signed(k, ALICE, 5, &[], ALICE, Kind::set(k, Out));
    let late = x.push_signed(k, ALICE, 6, &[], DOC, Kind::set(CAROL, Write));
    assert!(x.leave(own) && [a, b, own].iter().all(|&i| stands(&x, &LOOPS, &[], i)) && !stands(&x, &LOOPS, &[], late));
    let g2 = w.push(ALICE, 1, &[], ALICE, Kind::set(k2, Admin));
    w.push_signed(k, ALICE, 5, &[], ALICE, Kind::set(k2, Out).listing(list(&[g2])));
    w.push_signed(k2, ALICE, 6, &[], ALICE, Kind::set(k, Out).listing(list(&[g, a, b])));
    assert!(open(&w, &LOOPS, &[]) == 1 && stands(&w, &LOOPS, &[], a));
}

/// A single-use link used twice out of touch: the later use falls to the earlier one's leave, and its own
/// leave with it, so one joins. Alice then ends the link naming the later use, the one she had: that one
/// joins, and the leave she did not name takes nothing.
#[test]
fn a_link_used_twice_lets_in_whom_the_sharer_named() {
    let link = MALLORY;
    let mut w = World::new(&[(ALICE, A)]);
    w.grant_flagged(ALICE, 1, &[], A, link, Read, &[]);
    w.commit(link, 3, &[], A, vec![Kind::set(BOB, Read), Kind::set(link, Out)]);
    let two = w.commit(link, 4, &[], A, vec![Kind::set(CAROL, Read), Kind::set(link, Out)]);
    let joined = |w: &World, r: &Rules| { let rd = read(w, r, &[]).rd; (rd.role(BOB, A), rd.role(CAROL, A)) };
    assert_eq!(joined(&w, &LOOPS), (Read, Out));
    w.grant(ALICE, 6, &[], A, link, Out, &two);
    assert_eq!(joined(&w, &LOOPS), (Out, Read));
    assert_eq!(open(&w, &LOOPS, &[]), 0);
}

/// Alice removes Carol and makes Dave an admin, in one commit, or she removes Carol and lets Dave in until a day.
/// Dave removes Alice naming no ground of his: that takes his own, and falls. Carol, out, dates a grant of Dave
/// back. It gives his removal another ground while the loop is open, and falls with the trust in hers. What
/// Alice gave must not stand by that trust, or his removal then stands on what it strikes.
#[test]
fn trust_is_in_what_a_write_takes() {
    let one = |r: &Rules, whole: bool| {
        let (mut w, _) = team(&[CAROL]);
        let mut t = vec![];
        if whole {
            t.extend(w.commit(ALICE, 5, &[], A, vec![Kind::set(CAROL, Out), Kind::set(DAVE, Admin)]));
        } else {
            t.push(w.grant(ALICE, 5, &[], A, CAROL, Out, &[]));
            t.push(w.push(ALICE, 5, &[], A, Kind::set(DAVE, Admin).until(99)));
        }
        let x = w.grant(DAVE, 7, &[], A, ALICE, Out, &[0]);
        let before = stood(&w, r, &View::all(&w).trusting(&t));
        w.grant(CAROL, 3, &[], A, DAVE, Admin, &[x]);
        let v = View { trust: before, ..View::all(&w) };
        assert!(open_loops(&w, r, &v).is_empty());
        judge(&w, r, &v).role(ALICE, A)
    };
    assert_eq!([one(&LOOPS, true), one(&LOOPS, false)], [Admin, Admin]);
    assert_eq!(one(&but(Judging::Whole), true), Out);
    assert_eq!(one(&but(Judging::TrustGives), false), Out);
}

/// An act through Org on Doc needs every grant of its path, a record grant among them: Org's record grant
/// removed takes it unless named, and so does Bob's removal from Org, seen by whoever judges Doc.
#[test]
fn every_grant_of_a_path_is_a_ground() {
    let mut w = World::new(&[(ALICE, M), (M, DOC)]);
    w.grant(ALICE, 1, &[], M, BOB, Admin, &[]);
    let gc = w.grant(ALICE, 1, &[M], DOC, CAROL, Admin, &[]);
    let x = w.grant(BOB, 3, &[M], DOC, DAVE, Write, &[]);
    for named in [false, true] {
        let l = if named { vec![gc, x] } else { vec![gc] };
        let mut a = w.clone();
        a.grant(CAROL, 5, &[], DOC, M, Out, &l);
        let mut b = w.clone();
        b.grant(ALICE, 5, &[], M, BOB, Out, &l);
        assert!(stands(&a, &LOOPS, &[], x) == named && stands(&b, &LOOPS, &[], x) == named);
    }
}

/// A leave its remover did not name undoes nothing the remover did name, also where the removal leaves more than
/// the leave does. Control: a leave judged by its need.
#[test]
fn a_lowering_strikes_every_leave_it_does_not_name() {
    let (mut w, _) = team(&[BOB]);
    let e = w.grant(BOB, 3, &[], A, ERIN, Admin, &[]);
    w.grant(ALICE, 5, &[], A, BOB, Write, &[e]);
    w.grant(BOB, 2, &[], A, BOB, Out, &[]);
    assert!(stands(&w, &LOOPS, &[], e) && !stands(&w, &but(Judging::LeavesByNeed), &[], e));
}

/// A world of every kind of role write on an account M, a thing DOC it has a role on and a thing A of one founder,
/// by six people and two keys, any of them acting along any path at any date, with any list.
fn any_world(rng: &mut Rng, acts: usize) -> World {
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

/// Admins of one thing or two that mostly remove each other, with content, addenda and returns between.
fn mostly_removals(rng: &mut Rng, acts: usize) -> World {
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
        if pick(rng, 10) == 0 { k = k.until(pick(rng, 16) as u32) }
        match pick(rng, 13) {
            0..=2 => { w.push(who, ts, &path, at, Kind::Content); }
            3 => {
                let rs: Vec<Id> = (0..w.commits.len()).filter(|&i| w.lowers(i).is_some()).collect();
                let cs: Vec<Id> = (0..w.commits.len()).filter(|&i| matches!(w.commits[i].kind, Kind::Content)).collect();
                if !rs.is_empty() { let r = rs[pick(rng, rs.len())]; w.addendum(who, w.commits[r].ts + 1 + pick(rng, 3) as u32, &path, at, r, &cs); }
            }
            4 if deep => { w.push(who, ts, &[], M, if pick(rng, 3) == 0 { Kind::Make } else { Kind::Close }); }
            _ => { let i = w.push(who, ts, &path, at, k); if pick(rng, 5) == 0 { w.unlisted.insert(i); } }
        }
    }
    w
}

/// (The top bits: the low ones of this generator are linear in the seed's.)
fn pick(rng: &mut Rng, n: usize) -> usize { ((rng.next().wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) % n as u64) as usize }

fn any_act(w: &mut World, rng: &mut Rng, ts: u32) {
    let who = 1 + rng.below(4) as Thing;
    let (on, path): (Thing, Vec<Thing>) = match rng.below(5) { 0 | 1 => (A, vec![]), 2 => (M, vec![]), 3 => (DOC, vec![M]), _ => (DOC, vec![]) };
    let key = match rng.below(8) { 0 => KEYS | 60, 1 => KEYS | 61, _ => own_key(who) };
    let part = |rng: &mut Rng, w: &World| {
        let holder = if rng.below(12) == 0 { M } else { 1 + rng.below(4) as Thing };
        let mut k = Kind::set(holder, [Admin, Admin, Write, Read, Out, Out, Out][rng.below(7)]);
        if rng.below(4) == 0 {
            k = k.may_grant();
        }
        if rng.below(4) == 0 {
            k = k.until(5 * rng.below(14) as u32 + 2);
        }
        let grant = (holder, on);
        let half = rng.below(5);
        let l: Vec<Id> = w.through(grant, |_| true).into_iter().filter(|_| half < 3 || (half == 3 && rng.below(2) == 0)).collect();
        k.listing(list(&l))
    };
    match rng.below(14) {
        0 => { w.push_signed(key, who, ts, &[], M, Kind::Close); }
        1 => { w.push_signed(key, who, ts, &path, on, Kind::finalize(1 + rng.below(4) as Thing)); }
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

/// Every reading a node may come to of a world: what stands, the roles over time and the trust it is left with.
fn state(w: &World, r: &Rules, v: &View) -> (Set, BTreeMap<Grant, Vec<(Key, Val)>>, bool) {
    let rd = judge(w, r, v);
    let hist = if r.judging.spec() {
        // what each grant gives over time
        let p = as_walk(w, r, v).pass;
        let grants: BTreeSet<Grant> = (0..w.commits.len()).filter_map(|i| w.sets(i)).chain(w.records.iter().copied()).collect();
        let at = |e| (0..75).filter(|t| [1, 4].contains(&(t % 5))).map(|t| ((t, 0, 0), (role_at(w, &p, e, (t, 0, 0)), None))).chain([((u32::MAX, 0, 0), (rd.roles.get(&e).copied().unwrap_or(Out), None))]).collect::<Vec<(Key, Val)>>();
        grants.into_iter().map(|e| (e, at(e))).filter(|x| x.1.iter().any(|v| v.1 .0 > Out)).collect()
    } else {
        rd.hist
    };
    (rd.applied, hist, open_loops(w, r, v).is_empty())
}

/// Random worlds of every kind of write, heard in any order with a choice at each open fork. Then acts at any
/// date by anyone, each of which would fall if nothing else moved: they change no reading that trusts what stood, and
/// none trusting nothing unless a fork is shown. `keeps`: nodes go on trusting what fell.
fn any(from: u64, n: u64, r: &Rules, keeps: bool) -> crate::Findings<String> {
    crate::family_on_every_core(n as usize, 1, |i, f: &mut crate::Findings<String>| {
        let mut rng = Rng::thread(0x100b, (from + i as u64) as usize);
        let acts = 3 + rng.below(8);
        // (random acts by anybody seldom make a fork)
        let w = if i % 2 == 0 { any_world(&mut rng, acts) } else { mostly_removals(&mut rng, acts) };
        let start = w.commits.iter().take_while(|c| c.ts == 1).count();
        let n = w.commits.len();
        f.worlds += 1;
        let next = |v: View| { let t = stood(&w, r, &v); View { trust: if keeps { t.union(&v.trust).copied().collect() } else { t }, held: v.held } };
        let mut v = next(View { held: (0..start).collect(), trust: Set::new() });
        let mut left: Vec<Id> = (start..n).filter(|&i| w.cid(i) == i).collect();
        loop {
            let shut = open_loops(&w, r, &v);
            if let Some(l) = shut.first() {
                f.count("choices", 1);
                if l.is_empty() {
                    f.failed(vec!["alone: a loop nobody can settle".into()], &format!("seed {}", from + i as u64));
                    return;
                }
                let pick = l[rng.below(l.len())];
                v = next(choose_loop(&w, r, &v, pick));
                if open_loops(&w, r, &v).iter().any(|x| x.contains(&pick)) {
                    f.failed(vec!["choice: a choice leaves its loop open".into()], &format!("seed {}", from + i as u64));
                    return;
                }
                continue;
            }
            if left.is_empty() {
                break;
            }
            // one input, or several at once, which gives no side; and now and then the user turns to another
            for _ in 0..1 + rng.below(4) / 2 {
                if !left.is_empty() {
                    let c = left.swap_remove(rng.below(left.len()));
                    v.held.extend(w.part_ids(c));
                }
            }
            v = next(v);
            if rng.below(3) == 0 {
                let (b, s) = settled(&w, r, &v);
                let l = s.decided.first().map(|l| strikers(&w, &b, |k| l.contains(&k))).unwrap_or_default();
                if !l.is_empty() {
                    f.count("switches", 1);
                    v = next(choose_loop(&w, r, &v, l[rng.below(l.len())]));
                }
            }
        }
        let base = state(&w, r, &v);
        let on = words(&w, r, &v);
        let bare = View::all(&w);
        let free = state(&w, r, &bare);
        f.count("forks", u64::from(!free.2));
        if state(&w, r, &View { trust: stood(&w, r, &v), ..v.clone() }) != base {
            f.failed(vec!["still: trust in what stood moves the reading".into()], &format!("seed {}", from + i as u64));
        }
        // content, read here a second way
        let (low, high) = content_of(&w, r, &v);
        if low != high || (r.judging.spec() && low != judge(&w, r, &v).valid) {
            f.failed(vec!["content: open where no act is, or read two ways".into()], &format!("seed {}", from + i as u64));
        }
        f.count("content", (0..n).filter(|&i| !w.grant_class(i)).count() as u64);
        f.count("content valid", low.len() as u64);
        if r.judging.spec() {
            rosters(&w, r, &v, from + i as u64, f);
        }
        let ((low, high), here) = (content_of(&w, r, &bare), content_of(&w, r, &v).0);
        if !low.is_subset(&here) || !here.is_subset(&high) {
            f.failed(vec!["content: the sides do not enclose".into()], &format!("seed {}", from + i as u64));
        }
        // under the control, a leave of a grant that gives nothing then too
        let p = as_walk(&w, r, &v).pass;
        let idle = |y: &World, i: Id| r.judging == Judging::IdleLeaves && y.leave(i) && y.sets(i).is_some_and(|e| role_at(&w, &p, e, y.key(i)) == Out);
        for _ in 0..12 {
            let (mut x, mut made) = (w.clone(), 0);
            for _ in 0..6 {
                let mut y = x.clone();
                let ts = 5 * rng.below(14) as u32 + 3;
                any_act(&mut y, &mut rng, ts);
                let new: Vec<Id> = (n..y.commits.len()).filter(|&i| y.grant_class(i)).collect();
                if new.len() > made && falls_alone(&y, r, &on, &new, &idle) {
                    (x, made) = (y, new.len());
                }
            }
            if made == 0 {
                continue;
            }
            f.count("made up", 1);
            let old = |s: (Set, BTreeMap<Grant, Vec<(Key, Val)>>, bool)| (s.0.iter().copied().filter(|&i| i < n || x.closes(i).is_some()).collect::<Set>(), s.1, s.2);
            let all: Set = (0..x.commits.len()).collect();
            if old(state(&x, r, &View { held: all.clone(), trust: v.trust.clone() })) != base {
                f.failed(vec!["trusted: what falls alone moves a reading that trusts what stood".into()], &format!("seed {} {}", from + i as u64, trace(&x, r, &View { held: all.clone(), trust: v.trust.clone() }, &on)));
            }
            let now = old(state(&x, r, &View { held: all, trust: Set::new() }));
            f.count("made-up forks", u64::from(free.2 && !now.2));
            if free.2 && free.0 == base.0 && now.2 && now != free {
                f.failed(vec!["unshown: what falls alone moves a reading and no fork is shown".into()], &format!("seed {}", from + i as u64));
            }
        }
    })
}

/// A node on a side reads no role a store does not think may be held, and has every role it is
/// sure of; and whatever stands could have applied.
fn rosters(w: &World, r: &Rules, v: &View, seed: u64, f: &mut crate::Findings<String>) {
    let p = as_walk(w, r, v).pass;
    let grants: BTreeSet<Grant> = (0..w.commits.len()).filter_map(|i| w.sets(i)).chain(w.records.iter().copied()).collect();
    for e in grants {
        for ts in (0..75).step_by(6) {
            for role in [Read, Write, Admin] {
                let pos = (ts, 0, 0);
                let here = role_at(w, &p, e, pos) >= role;
                let (sure, may) = some_side(w, r, &v.held, e, pos, role);
                f.count("roles unsure", u64::from(sure != may));
                if (sure && !here) || (here && !may) {
                    f.failed(vec!["sides: a store does not enclose a side".into()], &format!("seed {seed}"));
                    return;
                }
            }
        }
    }
    let could = signed::could(w, &v.held, signed::Could::Rule);
    if p.applied.iter().any(|i| !could.contains(i)) {
        f.failed(vec!["could: what could not have applied stands".into()], &format!("seed {seed} {}", trace(w, r, v, &BTreeMap::new())));
    }
}

/// Each part, how it was read before and how it is now.
fn trace(w: &World, r: &Rules, v: &View, was: &BTreeMap<Id, (bool, bool)>) -> String {
    let now = words(w, r, v);
    let (b, s) = settled(w, r, v);
    let name = |k: &usize| b.ids.iter().zip(&b.word).filter(|x| x.1 == k).map(|x| *x.0).collect::<Vec<_>>();
    let mut out = format!("trust {:?} void {:?} decided {:?} open {:?}", v.trust, s.void.iter().map(name).collect::<Vec<_>>(), s.decided.iter().map(|l| l.iter().map(name).collect::<Vec<_>>()).collect::<Vec<_>>(), s.loops.len());
    for (i, c) in w.commits.iter().enumerate() {
        out += &format!("\n  {i} of {} at {} by {}/{:x} {:?} on {}: {:?} was {:?} now {:?}", w.cid(i), c.ts, c.author, c.key, c.path, c.on, c.kind, was.get(&i), now.get(&i));
    }
    out
}

/// Per part, whether it stands, and whether as an admin's word.
fn words(w: &World, r: &Rules, v: &View) -> BTreeMap<Id, (bool, bool)> {
    let (b, s) = settled(w, r, v);
    b.ids.iter().enumerate().map(|(k, &i)| (i, (s.stands[b.act[k]], s.stands[b.word[k]]))).collect()
}

/// Whether each act of `new` falls where the rest is as `on` says, or is `idle`.
fn falls_alone(w: &World, r: &Rules, on: &BTreeMap<Id, (bool, bool)>, new: &[Id], idle: &dyn Fn(&World, Id) -> bool) -> bool {
    let b = case_of(w, r, &View::all(w));
    let mut fixed: Vec<Option<bool>> = vec![None; b.case.needs.len()];
    for (k, i) in b.ids.iter().enumerate() {
        if let Some(&(act, word)) = on.get(i) {
            fixed[b.word[k]] = Some(word);
            fixed[b.act[k]] = Some(act);
        } else if !new.contains(i) {
            return false;
        }
    }
    let known = b.case.known(&fixed, &mut 0);
    b.ids.iter().enumerate().filter(|(_, i)| new.contains(i)).all(|(k, &i)| !known.high[b.act[k]] || idle(w, i))
}

#[test]
fn any_kind_of_write_holds_plain() {
    let f = any(0, 1_000, &LOOPS, false);
    assert!(f.failures == 0 && f.get("made-up forks") > 0, "{:?} {:?}", f.kinds, f.fail);
}

/// By hand: `FROM WORLDS KEEPS JUDGING`.
#[test]
#[ignore = "by hand"]
fn any_kind_of_write_holds() {
    let e = |k: &str, d: u64| crate::env_u64(k).unwrap_or(d);
    let judging = match std::env::var("JUDGING").as_deref() { Ok("untrusted") => Judging::Untrusted, Ok("self") => Judging::SelfForks, Ok("yields") => Judging::Yields, Ok("ifnone") => Judging::IfNone, Ok("whole") => Judging::Whole, Ok("trustgives") => Judging::TrustGives, Ok("ends") => Judging::EndsIdle, Ok("leaves") => Judging::LeavesByNeed, Ok("raises") => Judging::Loops, Ok("idle") => Judging::IdleLeaves, _ => Judging::Spec };
    let f = any(e("FROM", 0), e("WORLDS", 10_000), &but(judging), e("KEEPS", 0) == 1);
    f.print(&format!("{judging:?}"));
    for (what, w) in &f.fail {
        println!("{what}\n{w}");
    }
}

/// The worlds of purges, own covers and closes under this rule. A node stamps above all it holds (spec/crdt.md
/// §2.2), so worlds with a list naming what is dated after it are passed over.
fn other_worlds(n: u64, rules: &Rules) -> PStats {
    let mut st = PStats::default();
    for i in 0..n {
        let m = purge_world(i, rules);
        let w = &m.w;
        if !(0..w.commits.len()).any(|r| (0..w.commits.len()).any(|j| w.in_frontier(r, j) && w.commits[j].ts > w.commits[r].ts)) {
            purge_check(&m, rules, &mut st);
        }
    }
    st
}

#[test]
fn purges_covers_and_closes_hold_plain() {
    let n = crate::env_u64("WORLDS").unwrap_or(400);
    let r = Rules { judging: Judging::Spec, ..Rules::purging() };
    let st = other_worlds(n, &r);
    st.print("purges");
    // a request that only a witness had falls, as today (issues/addenda-gaps.md)
    assert!(st.worlds > n / 3 && st.failures() == st.fails.get("purge witnessed").copied().unwrap_or(0), "{:?}", st.first);
    assert_eq!(other_worlds(n, &Rules { purge_addenda: true, ..r }).failures(), 0);
    assert!(other_worlds(n, &Rules { own_cover: false, ..r }).fails.contains_key("own cover"));
    assert!(other_worlds(n, &Rules { purge_at_key: true, ..r }).fails.contains_key("purge safety"));
    let st = close_run_from(0, 5 * n, &LOOPS);
    st.print("closes");
    assert!(st.failures == 0, "{:?} {:?}", st.kinds, st.fail);
    assert!(close_run_from(0, 5 * n, &Rules { close: Close::Off, ..LOOPS }).failures > 0);
}

/// Two ends of one grant both stand for keys (spec/commits.md §2 Basis): two leaves, a leave after a removal,
/// two removals, two finalizes. A leave its remover did not name does not.
#[test]
fn two_ends_of_one_grant_both_stand() {
    let end = |w: &World, i: Id| end_stands(w, &LOOPS, &View::all(w), i);
    for by in [[BOB, BOB], [ALICE, BOB], [ALICE, ALICE]] {
        let (mut w, _) = team(&[BOB]);
        let e = [5, 6].map(|t| w.grant(by[t as usize - 5], t, &[], A, BOB, Out, &[]));
        assert!(e.iter().all(|&i| end(&w, i)), "{by:?}");
        assert_eq!(stands(&w, &LOOPS, &[], e[1]), by[1] == ALICE);
        let l = w.grant(BOB, 3, &[], A, BOB, Out, &[]);
        assert_eq!(end(&w, l), by == [BOB, BOB]);
    }
    let (mut w, _) = team(&[CAROL]);
    w.push(ALICE, 2, &[], A, Kind::set(BOB, Write).until(10));
    let f = [12, 13].map(|t| w.push(CAROL, t, &[], A, Kind::finalize(BOB)));
    assert!(f.iter().all(|&i| stands(&w, &LOOPS, &[], i)));
    // a renewal dated before them: neither ends anything
    w.push(ALICE, 9, &[], A, Kind::set(BOB, Write).until(30));
    assert!(!f.iter().any(|&i| end(&w, i)));
}

/// Alice removed Carol, Bob removed Alice and Carol removed Bob: a node that had heard Alice's first trusts hers and
/// Bob's. Carol then dates a leave between her removal and what she did after it. She had nothing to leave, so it
/// falls. Control: it stands, takes her removal of Bob out of the ring, and with that Alice's of her falls to Bob's,
/// unshown: Carol was never removed.
#[test]
fn a_leave_of_nothing_undoes_no_trusted_removal() {
    let (mut w, g) = team(&[BOB, CAROL]);
    let ac = w.grant(ALICE, 35, &[], A, CAROL, Out, &[]);
    let ba = w.grant(BOB, 5, &[], A, ALICE, Out, &g);
    w.grant(CAROL, 60, &[], A, BOB, Out, &[]);
    let mut v = View::all(&w).trusting(&[ac]);
    v.trust = stood(&w, &LOOPS, &v);
    assert_eq!(v.trust, Set::from([ac, ba]));
    let leave = w.grant(CAROL, 58, &[], A, CAROL, Out, &[]);
    v.held.insert(leave);
    for (r, keeps) in [(LOOPS, true), (but(Judging::IdleLeaves), false)] {
        assert!(open_loops(&w, &r, &v).is_empty() && judge(&w, &r, &v).applied.contains(&ac) == keeps);
    }
}

/// Bob and Carol removed each other. Alice, on Carol's side, removes Bob too. Her list leaves out what
/// fell in her reading, his removal of Carol: that ends the fork at every node. Naming it leaves the fork open.
#[test]
fn a_list_that_leaves_out_what_fell_ends_the_fork() {
    for named in [false, true] {
        let (mut w, g) = team(&[BOB, CAROL]);
        let e = w.grant(BOB, 3, &[], A, ERIN, Admin, &[]);
        let bc = w.grant(BOB, 5, &[], A, CAROL, Out, &[g[1]]);
        let cb = w.grant(CAROL, 6, &[], A, BOB, Out, &[e]);
        assert!(!stands(&w, &LOOPS, &[cb], bc));
        w.grant(ALICE, 9, &[], A, BOB, Out, if named { &[2, 3] } else { &[2] });
        assert_eq!(open(&w, &LOOPS, &[]), usize::from(named));
        if !named {
            let rd = read(&w, &LOOPS, &[bc]).rd;
            assert!(rd.role(CAROL, A) == Admin && rd.role(BOB, A) == Out && rd.role(ERIN, A) == Admin);
        }
    }
}

/// Bob, removed, removes Carol back at his own node: it falls there, as hers stood first, until his choice of it,
/// which making it is.
#[test]
fn a_counter_removal_is_a_choice() {
    let (mut w, g) = team(&[BOB, CAROL]);
    let cb = w.grant(CAROL, 5, &[], A, BOB, Out, &[]);
    let bc = w.grant(BOB, 9, &[], A, CAROL, Out, &[g[1]]);
    let v = View::all(&w).trusting(&[cb]);
    assert!(!judge(&w, &LOOPS, &v).applied.contains(&bc));
    let v = choose_loop(&w, &LOOPS, &v, bc);
    let rd = judge(&w, &LOOPS, &v);
    assert!(rd.role(BOB, A) == Admin && rd.role(CAROL, A) == Out && stood(&w, &LOOPS, &v) == Set::from([bc]));
}

/// A purge request stands only where every removal of its author names it, as a grant does, and no
/// addendum speaks for one: a second removal by an admin who had not received it undoes the purge. Today
/// the first alone is asked.
#[test]
fn a_second_removal_asks_after_a_purge_too() {
    let (mut w, _) = team(&[BOB, CAROL]);
    let c = w.content(ALICE, 2, &[], A);
    let q = w.request(BOB, 3, &[], A, Names::Aspect);
    w.grant(ALICE, 5, &[], A, BOB, Out, &[q]);
    w.grant(CAROL, 6, &[], A, BOB, Out, &[]);
    let purged = |judging| judge(&w, &Rules { judging, ..Rules::purging() }, &View::all(&w)).purged.contains(&c);
    assert!(purged(Judging::Walk) && !purged(Judging::Spec));
}

/// Alice grants Bob write, with no list, not knowing that Carol made him an admin: he stays one, whichever came
/// first, and his acts stand. With a list it is a lowering, that names none of them.
#[test]
fn a_grant_with_no_list_only_gives() {
    for (first, second) in [(3, 5), (5, 3)] {
        let (mut w, _) = team(&[CAROL]);
        w.grant(CAROL, first, &[], A, BOB, Admin, &[]);
        let g = w.grant(ALICE, second, &[], A, BOB, Write, &[]);
        let e = w.grant(BOB, 6, &[], A, ERIN, Admin, &[]);
        assert_eq!(stands(&w, &LOOPS, &[], e), first > second);
        w.unlisted.insert(g);
        assert!(stands(&w, &LOOPS, &[], e) && read(&w, &LOOPS, &[]).rd.role(BOB, A) == Admin);
    }
}

/// Bob's write falls to a removal that does not name it, stands again by a re-grant, and is then named by a second
/// removal, whose writer read it valid: it stays. Where Bob's second grant had run out by then, its writer did not.
#[test]
fn a_removal_that_took_down_a_re_grant_answers_the_earlier_one() {
    for ran_out in [false, true] {
        let mut w = World::new(&[(ALICE, A)]);
        w.grant(ALICE, 1, &[], A, BOB, Write, &[]);
        let c = w.content(BOB, 2, &[], A);
        w.grant(ALICE, 3, &[], A, BOB, Out, &[]);
        assert!(!read(&w, &LOOPS, &[]).rd.valid.contains(&c));
        w.push(ALICE, 4, &[], A, if ran_out { Kind::set(BOB, Write).until(5) } else { Kind::set(BOB, Write) });
        assert_eq!(read(&w, &LOOPS, &[]).rd.valid.contains(&c), !ran_out);
        w.grant(ALICE, 6, &[], A, BOB, Out, &[c]);
        assert_eq!(read(&w, &LOOPS, &[]).rd.valid.contains(&c), !ran_out);
    }
}

/// Bob and Carol each removed Alice and she both of them: one loop of four. Whoever sides with her answers twice,
/// and the second answer does not withdraw the first, or the two questions would take turns for ever.
#[test]
fn an_answer_is_not_asked_again() {
    let (mut w, g) = team(&[BOB, CAROL]);
    for p in [BOB, CAROL] {
        w.grant(p, 5, &[], A, ALICE, Out, &g);
    }
    let hers = [BOB, CAROL].map(|p| w.grant(ALICE, 7, &[], A, p, Out, &[]));
    let mut v = View::all(&w);
    for x in hers {
        assert!(open_loops(&w, &LOOPS, &v).iter().any(|l| l.contains(&x)));
        v = choose_loop(&w, &LOOPS, &v, x);
        v.trust = stood(&w, &LOOPS, &v);
    }
    assert!(open_loops(&w, &LOOPS, &v).is_empty() && hers.iter().all(|x| v.trust.contains(x)));
}

/// Alice removed Bob without his write D and let him in again; Carol removed him naming D; he left. D stands by
/// Carol's removal, which answers Alice's. Dave and Carol then removed each other: on her side D stands, on his it
/// does not, so a store may need it and is not sure of it.
#[test]
fn a_removal_that_answers_is_open_too() {
    let (mut w, g) = team(&[BOB, CAROL, DAVE]);
    let d = w.content(BOB, 3, &[], A);
    let r = w.grant(ALICE, 5, &[], A, BOB, Out, &[g[0]]);
    let again = w.grant(ALICE, 6, &[], A, BOB, Admin, &[]);
    w.grant(CAROL, 8, &[], A, BOB, Out, &[d, r, again]);
    let cd = w.grant(CAROL, 9, &[], A, DAVE, Out, &[g[2]]);
    w.grant(BOB, 9, &[], A, BOB, Out, &[]);
    let dc = w.grant(DAVE, 10, &[], A, CAROL, Out, &[g[1]]);
    let valid = |t: Id| judge(&w, &LOOPS, &View::all(&w).trusting(&[t])).valid.contains(&d);
    assert!(valid(cd) && !valid(dc));
    let (sure, may) = content_of(&w, &LOOPS, &View::all(&w));
    assert!(may.contains(&d) && !sure.contains(&d));
}
