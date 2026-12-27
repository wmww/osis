//! What a making gives (spec/permissions.md §1.5 Making and close): a grant a thing holds gives nothing before one, at
//! whoever holds the thing as at who does not (notes/permissions-unit.md, Cases that shaped the rules).

use super::{cid, commit, hand_records, made::making, ms, own, t};
use osis_base::{Actor, Role, Tid};
use osis_perm::paths::{Commit, GrantWrite, Part, PartKind, Paths, Status};
use osis_perm::{Frontier, Grant, WriteId};
use std::collections::{BTreeMap, BTreeSet};

// E signs along P, which E was given admin on
const A: u32 = 1;
const E: u32 = 2;
const P: u32 = 3;
const X: u32 = 4;
const T: u32 = 10;
const D: u32 = 11;

fn puts(id: u64, at: u64, by: u32, path: &[u32], on: u32, who: u32, g: Option<Role>) -> Commit {
    let kind = PartKind::Grant(GrantWrite { actor: Actor::Thing(t(who)), value: g.map(Grant::new), frontier: g.is_none().then(Frontier::default) });
    commit(id, ms(at), by, vec![Part { on: t(on), path: path.iter().map(|&x| t(x)).collect(), direct: 0, kind }])
}

fn made(id: u64, at: u64, x: u32) -> Commit {
    making(id, ms(at), (t(x), own(t(x))), t(x))
}

/// T is minted with A, D with P; every other thing is made an actor at 1.
fn world(cs: &[Commit]) -> (Paths, BTreeMap<Tid, Actor>) {
    let recs = hand_records([(t(T), t(A)), (t(D), t(P))]);
    let mut p = Paths::new(&recs, BTreeSet::new());
    p.add(&[made(90, 1, A), made(91, 1, E), made(92, 1, X)]);
    p.add(cs);
    (p, recs)
}

#[test]
fn a_grant_held_by_a_thing_never_made_an_actor_gives_nothing() {
    let admin = Some(Role::Admin);
    let base = [puts(1, 10, A, &[], T, P, admin), puts(2, 11, P, &[], P, E, admin)];
    // along P; down the record grant of a thing minted with P; P leaving
    let rest = [puts(3, 20, E, &[P], T, X, admin), puts(4, 21, P, &[], D, X, admin), puts(5, 22, P, &[], T, P, None)];
    let (mut p, recs) = world(&base);
    for c in &rest {
        assert_eq!(p.takes(c, &BTreeMap::new()), Err([(Actor::Thing(t(P)), t(P))].into()), "taken by nobody, until a making of P comes");
    }
    p.add(&rest);
    let stands = |p: &Paths, on: [bool; 3]| {
        for (i, on) in on.into_iter().enumerate() {
            let w = WriteId(cid(3 + i as u64), 0);
            assert_eq!((p.status(&w) == Some(Status::Applied), p.could(&w)), (on, on), "{w:?}");
        }
    };
    stands(&p, [false; 3]);
    // made one between: what it signs later counts, and nothing before
    let ch = p.add(&[made(6, 21, P)]);
    assert!(ch.closes.contains(&t(P)) && ch.could.contains(&(Actor::Thing(t(P)), t(P))));
    stands(&p, [false, false, true]);
    // and one before all of it
    p.add(&[made(7, 15, P)]);
    stands(&p, [true; 3]);
    let mut all = [&base[..], &rest, &[made(7, 15, P), made(6, 21, P)]].concat();
    all.reverse();
    let (q, _) = world(&all);
    assert_eq!((q.statuses(), q.finals()), (p.statuses(), p.finals()), "whatever the order");
    p.forget(&[cid(7)]);
    stands(&p, [false, false, true]);
    // one by who may not make it is none
    let bad = making(8, ms(15), (t(X), own(t(X))), t(P));
    p.add(&[bad]);
    stands(&p, [false, false, true]);
    drop(recs);
}
