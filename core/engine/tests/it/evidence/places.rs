//! Delete-key placings (spec/permissions.md §4 Evidence of a commit; spec/crypto.md §7 Checked
//! keys): a part listing a level-1 or level-3 key for its delete base B brings every held `keys.0`
//! write on B placing that key at that level, whatever order they arrive in. Hand worlds; each
//! step incremental equals from scratch.
use osis_engine::evidence::{CopyId, Del, Evidence, Kind, Level, Part, Places, Reason};
use std::collections::BTreeSet;

type E = Evidence<u32, u16, u32>;
type Copies = BTreeSet<CopyId<u32, u16>>;

const X: u16 = 1;
const B: u16 = 50;
const D: u16 = 100;
/// A thing outside D's unit whose part on it lists a key of B.
const O: u16 = 60;

fn req(ev: &E) -> Copies {
    ev.check().unwrap();
    ev.required(&D).unwrap().keys().copied().collect()
}

fn d_unit() -> E {
    let mut ev = E::new();
    ev.add_sid(D);
    ev.join(&D, D);
    ev
}

/// A `keys.0` write on B placing `places`, signed by B's mint admin.
fn keys0(places: Vec<Places<u32>>) -> Vec<Part<u16, u32>> {
    vec![Part { places, ..Part::new(Kind::Content, Some(vec![(X, B)])) }]
}

fn at(level: Level, key: u32) -> Places<u32> {
    Places { level, key }
}

/// A content part on `on` listing `key` at `level` for base B.
fn listing(on: u16, level: Level, key: u32) -> Vec<Part<u16, u32>> {
    vec![Part { dels: vec![Del { base: B, level, key }], ..Part::new(Kind::Content, Some(vec![(X, on)])) }]
}

/// A body of D listing a delete key brings each write placing it at its level, never one placing
/// another key or the same key at the other level, in whichever order they arrive.
#[test]
fn a_listed_key_brings_the_writes_placing_it_spec_permissions_4() {
    let writes = [(1, vec![at(Level::Admin, 11), at(Level::Writer, 21)]), (2, vec![at(Level::Admin, 11)]), (3, vec![at(Level::Admin, 12)]), (4, vec![at(Level::Writer, 11)])];
    for reversed in [false, true] {
        let mut ev = d_unit();
        ev.add((9, D), listing(D, Level::Admin, 11));
        let mut order: Vec<_> = writes.iter().collect();
        if reversed {
            order.reverse();
        }
        for (c, places) in order {
            ev.add((*c, B), keys0(places.clone()));
            req(&ev);
        }
        assert_eq!(req(&ev), Copies::from([(1, B), (2, B)]), "reversed {reversed}");
        assert_eq!(ev.required(&D).unwrap().get(&(2, B)), Some(&Reason::Places(B, 11)));
    }
}

/// A key no held write places brings nothing until one arrives; a placing write forgotten leaves;
/// the last body listing the key gone, every placing write leaves.
#[test]
fn placings_follow_what_is_held_spec_permissions_4() {
    let mut ev = d_unit();
    ev.add((9, D), listing(D, Level::Admin, 12));
    assert_eq!(req(&ev), Copies::new());
    ev.add((1, B), keys0(vec![at(Level::Admin, 12)]));
    ev.add((2, B), keys0(vec![at(Level::Admin, 12)]));
    assert_eq!(req(&ev), Copies::from([(1, B), (2, B)]));
    ev.forget(&(1, B));
    assert_eq!(req(&ev), Copies::from([(2, B)]));
    ev.forget(&(9, D));
    assert_eq!(req(&ev), Copies::new());
}

/// A copy outside the unit listing a key brings its placings too (the evidence of the evidence):
/// K's write on D through [O] brings O's writes on (K, O), one of which lists a key of B.
#[test]
fn a_member_listing_a_key_brings_its_placings_spec_permissions_4() {
    const K: u16 = 2;
    let mut ev = d_unit();
    ev.add((1, B), keys0(vec![at(Level::Admin, 11)]));
    let grant = Part { dels: vec![Del { base: B, level: Level::Admin, key: 11 }], ..Part::new(Kind::Write(osis_engine::evidence::Write { holder: K }), Some(vec![(X, O)])) };
    ev.add((5, O), vec![grant]);
    assert_eq!(req(&ev), Copies::new());
    ev.add((9, D), vec![Part::new(Kind::Content, Some(vec![(K, O), (O, D)]))]);
    assert_eq!(req(&ev), Copies::from([(5, O), (1, B)]));
}

/// Count: a body listing a key other bodies already list walks no placing, the same with n and
/// 10n placing writes of other keys.
#[test]
fn a_body_listing_a_placed_key_walks_no_placing() {
    let at_n = |n: u32| {
        let mut ev = d_unit();
        for i in 1..=n {
            ev.add((i, B), keys0(vec![at(Level::Admin, 10 + i)]));
        }
        ev.add((1000, D), listing(D, Level::Admin, 10 + n));
        assert_eq!(req(&ev).len(), 1);
        let before = ev.counts();
        ev.add((1001, D), listing(D, Level::Admin, 10 + n));
        ev.counts() - before
    };
    let (a, b) = (at_n(10), at_n(100));
    assert_eq!(a, b);
    assert_eq!((a.places, a.closes), (0, 0), "{a:?}");
}
