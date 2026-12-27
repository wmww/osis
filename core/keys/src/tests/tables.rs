//! Each judgement and each refusal alone.

use super::{at, commit, key, of, person, take, thing, tid};
use crate::{BoxOf, Counts, Error, Heard, Readers, Record, RoleLog, Roster, Said, Seal, Sealing, ThingKeys, Why, World, closed, world, due, key_id, may_carry, missing, needs_write, plan, seal_at, unspent, well_formed};
use osis_base::{Actor, CommitId, KeyId, Tid};
use osis_schema::core_types::{HistoryBox, KemKey, KeyRecord, Keys, Secrets};
use std::collections::{BTreeMap, BTreeSet};

fn ids(ks: &[u8]) -> BTreeSet<KeyId> {
    ks.iter().map(|k| key(*k)).collect()
}

/// Thing `x` gets key `k`, superseding `supersedes`: its floor and its boxes; its commit is `k`'s.
fn keyed(w: &mut World, x: u8, k: u8, floor: u64, supersedes: &[u8], boxes: &[(Actor, &[u8])]) {
    let t = of(w, x);
    let n = 1 + supersedes.iter().filter_map(|s| t.records.get(&key(*s))).map(|r| r.n).max().unwrap_or(0);
    t.records.insert(key(k), Record { n, floor, derived: false, kem: KemKey::X25519MlKem768(Vec::new()), commits: [commit(k)].into() });
    t.superseded.extend(ids(supersedes));
    t.boxes.insert(key(k), boxes.iter().map(|(a, to)| (*a, ids(to))).collect());
}

/// Thing `x` is rotated to `readers`, its new key `k`.
fn rotated(w: &mut World, x: u8, k: u8, readers: &Readers) {
    let p = plan(w, &tid(x), readers, false);
    let t = of(w, x);
    t.records.insert(key(k), Record { n: p.n, floor: p.floor, derived: false, kem: KemKey::X25519MlKem768(Vec::new()), commits: [commit(k)].into() });
    t.superseded.extend(p.supersedes);
    t.boxes.insert(key(k), p.boxes.into_iter().collect());
}

/// `said`, with a commit of its own recording each of `void` that does not count and each of `frozen` that pends.
fn shown(mut said: Vec<Said>, void: &[u8], frozen: &[u8]) -> Heard {
    for (ks, own) in [(void, Counts::No), (frozen, Counts::Frozen)] {
        said.extend(ks.iter().map(|k| Said { own, records: [(key(*k), Record { n: 1, floor: 0, derived: false, kem: KemKey::X25519MlKem768(Vec::new()), commits: [commit(*k)].into() })].into(), ..Said::default() }));
    }
    Heard { said }
}

const ME: u8 = 50;

/// Thing 1 read by this node's key actor and by thing 2, of keys 10 and 20.
fn plain() -> World {
    let mut w = World::new();
    keyed(&mut w, 2, 20, 0, &[], &[(person(7), &[])]);
    keyed(&mut w, 1, 10, 0, &[], &[(person(ME), &[]), (thing(2), &[20])]);
    w
}

// spec/keys.md §4 Due: a rotation is due exactly where adding boxes cannot bring a current key to what
// the roster asks; a box that can be added is, and none is due for it
#[test]
fn what_makes_a_rotation_due() {
    type Change = fn(&mut World, &mut Readers, &mut bool, &mut BTreeSet<KeyId>);
    let table: &[(&str, Change, Option<Why>, usize)] = &[
        ("as asked", |_, _, _, _| (), None, 0),
        ("a reader without a box", |_, r, _, _| r.extend([(person(8), 0)]), None, 1),
        ("a box to one who does not read", |_, r, _, _| r.retain(|a, _| *a != thing(2)), Some(Why::NotAsked(thing(2))), 0),
        ("an actor's key superseded", |w, _, _, _| keyed(w, 2, 21, 0, &[20], &[]), Some(Why::NotAsked(thing(2))), 0),
        ("an actor's key no longer valid", |w, _, _, _| { of(w, 2).records.clear(); keyed(w, 2, 22, 0, &[], &[]) }, Some(Why::NotAsked(thing(2))), 0),
        ("an actor with a second current key", |w, _, _, _| keyed(w, 2, 21, 0, &[], &[]), None, 0),
        ("an author that does not read, with no box to show it", |_, _, author, _| *author = false, Some(Why::Author), 0),
        ("a reader whose floor is above the key's", |_, r, _, _| r.extend([(person(8), 1)]), Some(Why::Floor(person(8))), 0),
        ("a key this writer does not open", |_, _, _, o| o.clear(), Some(Why::Locked), 0),
        ("a junk key beside the good one", |w, _, _, _| keyed(w, 1, 11, 0, &[], &[]), Some(Why::Locked), 0),
        ("no current key", |w, _, _, _| drop(w.remove(&tid(1))), Some(Why::NoKey), 0),
        ("rotated, an actor of a floor left out", |w, r, _, o| {
            of(w, 2).boxes.insert(key(20), [(thing(1), ids(&[10]))].into());
            r.insert(thing(2), 1);
            rotated(w, 1, 11, r);
            *o = ids(&[11]);
        }, None, 0),
    ];
    for (name, change, why, owed) in table {
        let (mut w, mut readers, mut author, mut open) = (plain(), Readers::from([(person(ME), 0), (thing(2), 0)]), true, ids(&[10]));
        change(&mut w, &mut readers, &mut author, &mut open);
        let roster = Roster { thing: &tid(1), readers: &readers, author_reads: &|_| author, passed: &|_| true, coming: &|_| false };
        assert_eq!(due(&w, &roster, Some(&|k| open.contains(k))), *why, "{name}");
        assert_eq!(missing(&w, &roster, |k| open.contains(k)).len(), *owed, "{name}");
        // what is owed, once added, is asked for no more
        for Seal { key, actor, to } in missing(&w, &roster, |k| open.contains(k)) {
            of(&mut w, 1).boxes.entry(key).or_default().insert((actor, to));
        }
        assert!(missing(&w, &roster, |k| open.contains(k)).is_empty(), "{name}");
    }
}

// spec/keys.md §6 Left out: an actor whose keys open by an old key of the thing is not boxed, and the
// actor is due for it; once its keys open by the new one alone, it is
#[test]
fn an_actor_is_left_out_while_its_keys_lead_back() {
    let mut w = World::new();
    keyed(&mut w, 1, 10, 0, &[], &[(thing(2), &[20])]);
    keyed(&mut w, 2, 20, 0, &[], &[(thing(1), &[10])]);
    keyed(&mut w, 1, 11, 0, &[10], &[(person(9), &[])]);
    let (mine, theirs) = (Readers::from([(thing(2), 0), (person(9), 0)]), Readers::from([(thing(1), 0)]));
    let roster = |x: &'static Tid, r| Roster { thing: x, readers: r, author_reads: &|_| true, passed: &|_| true, coming: &|_| false };
    const ONE: &Tid = &Tid::from_bytes([1; 15]);
    const TWO: &Tid = &Tid::from_bytes([2; 15]);
    assert_eq!(seal_at(&w, ONE, &key(11), &thing(2), 0), Some(Sealing::LeftOut));
    assert_eq!(missing(&w, &roster(ONE, &mine), |k| *k == key(11)), Vec::new());
    assert_eq!(due(&w, &roster(ONE, &mine), None), None);
    assert_eq!(due(&w, &roster(TWO, &theirs), None), Some(Why::NotAsked(thing(1))));
    keyed(&mut w, 2, 21, 0, &[20], &[(thing(1), &[11])]);
    assert_eq!(missing(&w, &roster(ONE, &mine), |k| *k == key(11)), vec![Seal { key: key(11), actor: thing(2), to: ids(&[21]) }]);
}

// spec/keys.md §4 Current: a key is known to be old by the commits' headers, which stay: with the record
// between two rotations gone and the last naming only the one before it, a key boxed at two rotations
// back is still not current
#[test]
fn a_skipped_record_leaves_no_old_key_current() {
    let mut w = plain();
    let readers = Readers::from([(person(ME), 0), (thing(2), 0)]);
    let judge = |w: &World| due(w, &Roster { thing: &tid(1), readers: &readers, author_reads: &|_| true, passed: &|_| true, coming: &|_| false }, None);
    take(of(&mut w, 2), commit(22), &[key(21)], &Keys::default(), None);
    assert_eq!(judge(&w), None, "its last header alone: what keeping every header prevents");
    take(of(&mut w, 2), commit(21), &[key(20)], &Keys::default(), None);
    assert_eq!(judge(&w), Some(Why::NotAsked(thing(2))));
    keyed(&mut w, 2, 22, 0, &[21], &[]);
    assert_eq!(plan(&w, &tid(2), &Readers::new(), false).supersedes, ids(&[22]));
    assert_eq!(w[&tid(2)].known(), ids(&[20, 21, 22]));
}

// spec/commits.md §2 Held beside: a commit names every applied role commit it rests on nothing of, the
// newest of them, so whoever holds it holds the removal its writer read by
#[test]
fn what_a_writer_read_by_is_held_beside_its_basis() {
    let mut log = RoleLog::default();
    let names = |x: &[u8]| x.iter().map(|c| commit(*c)).collect::<Vec<_>>();
    // 2 falls; 3 and 4 rest on it and are applied; 5 holds 3 beside its basis
    for (c, basis, beside, ends) in [(1, &[][..], &[][..], false), (2, &[1], &[], true), (3, &[2], &[], true), (4, &[3], &[], false)] {
        log.add(commit(c), names(basis), names(beside), ends);
    }
    let applied = |c: &CommitId| *c != commit(2);
    let basis = log.newest(applied, |c| *c != commit(2));
    assert_eq!((basis.clone(), log.beside(&basis, applied)), (names(&[1]), names(&[4])));
    log.add(commit(5), names(&[1]), names(&[4]), false);
    assert_eq!(log.ends(&commit(5)), Some(BTreeSet::new()), "it rests on nothing held beside");
    let basis = log.newest(applied, |c| *c != commit(2));
    assert_eq!((basis.clone(), log.beside(&basis, applied)), (names(&[5]), Vec::new()));
}

// spec/keys.md §1; Counts, spec/commits.md §2 Basis: what rests on an end the reading does not apply
// counts for nothing, and a new commit's basis reaches none of it
#[test]
fn what_rests_on_a_fallen_end_does_not_count() {
    let mut log = RoleLog::default();
    let all = |_: &CommitId| true;
    for (c, basis, ends) in [(1, vec![], false), (2, vec![1], true), (3, vec![2], false), (4, vec![1], false)] {
        log.add(commit(c), basis.into_iter().map(commit).collect(), Vec::new(), ends);
    }
    assert_eq!(log.newest(all, all), vec![commit(3), commit(4)]);
    let without = |c: &CommitId| *c != commit(2);
    assert_eq!((log.counts(&commit(3), all), log.counts(&commit(3), without), log.counts(&commit(4), without)), (Counts::Yes, Counts::No, Counts::Yes));
    assert_eq!(log.newest(all, without), vec![commit(4)]);
    assert_eq!(log.newest(|c| *c != commit(4), without), vec![commit(1)]);
    assert_eq!(log.ends(&commit(3)), Some(BTreeSet::from([commit(2)])));
    let (one, none) = (BTreeSet::from([commit(2)]), BTreeSet::new());
    assert!(may_carry(&none, &one, |_| false) && !may_carry(&one, &none, |_| false) && may_carry(&one, &none, |c| *c == commit(2)));
}

// spec/keys.md §1 Frozen: what a commit that pends rests on is not known, nor what one naming it does: its keys
// neither count nor fail, whatever else is seen to fall, and a new commit rests on what is left
#[test]
fn what_rests_on_what_is_not_held_is_frozen() {
    let all = |_: &CommitId| true;
    let mut log = RoleLog::default();
    log.add(commit(2), vec![commit(1)], Vec::new(), true);
    log.add(commit(3), vec![commit(2)], Vec::new(), false);
    log.add(commit(4), vec![], Vec::new(), false);
    assert_eq!((log.ends(&commit(3)), log.counts(&commit(3), all), log.newest(all, all)), (None, Counts::Frozen, vec![commit(4)]));
    assert_eq!((log.counts(&commit(3), |_| false), log.counts(&commit(9), all)), (Counts::Frozen, Counts::Frozen));
    log.add(commit(1), vec![], Vec::new(), false);
    assert_eq!((log.ends(&commit(3)), log.counts(&commit(3), all)), (Some(BTreeSet::from([commit(2)])), Counts::Yes));
}

// spec/keys.md §1 Frozen: a key sealed to a frozen one is frozen, at any height, also where another of its
// boxes makes it fail; it supersedes nothing
#[test]
fn a_key_above_a_frozen_one_is_frozen() {
    let made = |k: u8, old: &[u8], to: &[(u8, u8)]| Said {
        supersedes: old.iter().map(|k| key(*k)).collect(),
        records: [(key(k), Record { n: 1, floor: 0, derived: false, kem: KemKey::X25519MlKem768(Vec::new()), commits: [commit(k)].into() })].into(),
        boxes: to.iter().map(|(m, j)| BoxOf { key: key(k), actor: thing(*m), to: ids(&[*j]), untrue: false }).collect(),
        ..Said::default()
    };
    let heard = |said: Vec<Said>, void: &[u8], frozen: &[u8]| std::sync::Arc::new(shown(said, void, frozen));
    let w = world(&BTreeMap::from([
        (tid(1), heard(vec![made(10, &[], &[]), made(11, &[10], &[(2, 20)]), made(12, &[10], &[(2, 21)])], &[], &[])),
        (tid(2), heard(vec![made(22, &[], &[])], &[21], &[20])),
        (tid(3), heard(vec![made(30, &[], &[(1, 11), (1, 12)]), made(31, &[], &[(1, 12)])], &[], &[])),
    ]));
    let of = |x: u8| (w[&tid(x)].current(), w[&tid(x)].frozen.clone());
    assert_eq!([1, 2, 3].map(of), [(ids(&[10]), ids(&[11])), (ids(&[22]), ids(&[20])), (ids(&[]), ids(&[30]))]);
}

// spec/keys.md §1: a key is as good as its best commit. Anyone can sign a record again: a copy in a commit that
// does not count, or that is sealed to a key that does not, takes nothing from the commit that made it; a key
// whose every commit fails so counts for nothing.
#[test]
fn a_copied_record_takes_nothing_from_its_key() {
    let made = |k: u8, by: u8, to: &[(u8, u8)]| Said {
        records: [(key(k), Record { n: 1, floor: 0, derived: false, kem: KemKey::X25519MlKem768(Vec::new()), commits: [commit(by)].into() })].into(),
        boxes: to.iter().map(|(m, j)| BoxOf { key: key(k), actor: thing(*m), to: ids(&[*j]), untrue: false }).collect(),
        ..Said::default()
    };
    let heard = |said: Vec<Said>, void: &[u8], frozen: &[u8]| std::sync::Arc::new(shown(said, void, frozen));
    let w = world(&BTreeMap::from([
        // 10: made, and copied in commits sealed to a void key and to a frozen one, and shown by ones that are void
        // themselves. 11: every commit of it sealed to a void key. 12: its one good commit frozen
        (tid(1), heard(vec![made(10, 1, &[]), made(10, 2, &[(2, 21)]), made(10, 3, &[(2, 20)]), made(11, 4, &[(2, 21)]), made(11, 5, &[(2, 21)]), made(12, 6, &[(2, 20)]), made(12, 7, &[(2, 21)])], &[10, 11], &[10])),
        (tid(2), heard(vec![made(22, 8, &[])], &[21], &[20])),
        // above: sealed to the key that stands, and to one that does not
        (tid(3), heard(vec![made(30, 9, &[(1, 10)]), made(31, 10, &[(1, 11)])], &[], &[])),
    ]));
    let of = |x: u8| (w[&tid(x)].current(), w[&tid(x)].frozen.clone());
    assert_eq!([1, 3].map(of), [(ids(&[10]), ids(&[12])), (ids(&[30]), ids(&[]))]);
    assert_eq!(w[&tid(1)].records[&key(10)].commits, BTreeSet::from([commit(1)]));
}

// spec/keys.md §1 There: a box a later part adds, sealed to an actor's key that does not count, is not there. A
// hostile writer's box to an actor sealed to the other side's key costs this side no rotation: the box is added anew.
#[test]
fn a_box_sealed_to_a_key_that_does_not_count_is_not_there() {
    let made = |k: u8, to: &[(u8, u8)]| Said {
        records: [(key(k), Record { n: 1, floor: 0, derived: false, kem: KemKey::X25519MlKem768(Vec::new()), commits: [commit(k)].into() })].into(),
        boxes: to.iter().map(|(m, j)| BoxOf { key: key(10), actor: thing(*m), to: ids(&[*j]), untrue: false }).collect(),
        ..Said::default()
    };
    let added = Said { boxes: vec![BoxOf { key: key(10), actor: thing(3), to: ids(&[30]), untrue: false }], ..Said::default() };
    let heard = |said: Vec<Said>, void: &[u8]| std::sync::Arc::new(shown(said, void, &[]));
    let w = world(&BTreeMap::from([(tid(1), heard(vec![made(10, &[(2, 20)]), added], &[])), (tid(2), heard(vec![made(20, &[])], &[])), (tid(3), heard(vec![made(31, &[])], &[30]))]));
    let readers = Readers::from([(thing(2), 0), (thing(3), 0)]);
    let roster = Roster { thing: &tid(1), readers: &readers, author_reads: &|_| true, passed: &|_| true, coming: &|_| false };
    assert_eq!(due(&w, &roster, None), None);
    assert_eq!(missing(&w, &roster, |_| true), vec![Seal { key: key(10), actor: thing(3), to: ids(&[31]) }]);
}

// spec/keys.md §8: a grant's floor counts as no more than the greatest `n` of a current key, so a grant with one
// above every key is boxed at a key of that floor
#[test]
fn a_floor_above_every_key_is_boxed() {
    let mut w = plain();
    keyed(&mut w, 1, 11, 2, &[10], &[]);
    assert_eq!(seal_at(&w, &tid(1), &key(11), &person(8), 1 << 40), Some(Sealing::To(BTreeSet::new())));
    assert_eq!(seal_at(&w, &tid(1), &key(10), &person(8), 1), Some(Sealing::Floor));
}

// spec/keys.md §1: a record's `n` is at most one above the number of role commits its basis reaches, each
// counted once
#[test]
fn a_keys_number_is_bounded_by_its_basis() {
    let mut log = RoleLog::default();
    for (c, basis) in [(1, vec![]), (2, vec![1]), (3, vec![1]), (4, vec![2, 3])] {
        log.add(commit(c), basis.into_iter().map(commit).collect(), Vec::new(), false);
    }
    assert_eq!([(1, 1), (1, 2), (4, 4), (4, 5)].map(|(c, n)| log.bounds(&commit(c), n)), [true, false, true, false]);
}

// spec/keys.md §9: what is kept is the tips and what their boxes are sealed to
#[test]
fn spent_keys() {
    let mut w = plain();
    let carry = |w: &mut World, x: u8, k: u8, c: &[u8]| drop(of(w, x).carries.insert(key(k), ids(c)));
    keyed(&mut w, 1, 11, 0, &[10], &[]);
    assert_eq!(unspent(&w)[&tid(1)], ids(&[10, 11]), "its secret is handed on by nothing yet");
    carry(&mut w, 1, 11, &[10]);
    assert_eq!(unspent(&w)[&tid(1)], ids(&[11]));
    // a floor keeps the key before it, which hands on what is older
    keyed(&mut w, 1, 12, 3, &[10, 11], &[]);
    assert_eq!(unspent(&w)[&tid(1)], ids(&[11, 12]));
    // with the floor gone, one key carries all again
    keyed(&mut w, 1, 13, 0, &[10, 11, 12], &[(thing(2), &[20])]);
    carry(&mut w, 1, 13, &[10, 11, 12]);
    assert_eq!(unspent(&w)[&tid(1)], ids(&[13]));
    // an actor's old key stays while a box names it
    keyed(&mut w, 2, 21, 0, &[20], &[]);
    carry(&mut w, 2, 21, &[20]);
    assert_eq!(unspent(&w)[&tid(2)], ids(&[20, 21]));
    keyed(&mut w, 1, 14, 0, &[10, 11, 12, 13], &[(thing(2), &[21])]);
    carry(&mut w, 1, 14, &[10, 11, 12, 13]);
    assert_eq!(unspent(&w)[&tid(2)], ids(&[21]));
    assert_eq!(w[&tid(1)].newest(), Some(key(14)));
}

/// A part recording one key of thing 1, boxed to thing 2 and a key actor, carrying an older key.
fn part() -> (Keys, Secrets, KeyId) {
    let r = KeyRecord { suite: 1, n: 2, check: [3; 32], kem: KemKey::X25519MlKem768(osis_crypto::KemSecret::derive(&osis_crypto::Secret32::from_bytes([1; 32])).public().as_bytes().to_vec()), floor: 0, base: None };
    let id = key_id(&tid(1), &r);
    let boxed_to = at(id, thing(2));
    let keys = Keys { records: BTreeMap::from([(id, r)]), sealed_to: BTreeMap::from([(boxed_to, ids(&[20]))]), carries: BTreeMap::from([(id, ids(&[5]))]) };
    let boxed = osis_base::Value::Bytes(Vec::new());
    let boxes = BTreeMap::from([(boxed_to, boxed.clone()), (at(id, person(7)), boxed)]);
    let history = BTreeMap::from([(id, HistoryBox { nonce: [0; 16], roles: BTreeSet::new(), boxed: Vec::new() })]);
    (keys, Secrets { boxes, history }, id)
}

/// The one record of `k` changed by `f` and filed under its own ID.
fn refiled(k: &mut Keys, f: impl FnOnce(&mut KeyRecord)) {
    let mut r = k.records.pop_first().unwrap().1;
    f(&mut r);
    k.records.insert(key_id(&tid(1), &r), r);
}

// spec/wire.md §7: what makes a part on keys bad input
#[test]
fn refused_parts() {
    type Change = fn(&mut Keys, &mut Secrets);
    let table: &[(&str, Change)] = &[
        ("a record under another ID", |k, _| k.records.values_mut().for_each(|r| r.floor = 1)),
        ("a record's public key", |k, _| refiled(k, |r| r.kem = KemKey::X25519MlKem768(vec![0; 1216]))),
        ("a record's n and floor", |k, _| refiled(k, |r| r.n = 0)),
        ("a record's n and floor", |k, _| refiled(k, |r| r.floor = 3)),
        ("two new keys", |k, _| { let mut other = k.clone(); refiled(&mut other, |r| r.n = 7); k.records.extend(other.records) }),
        ("a derived key's record", |k, _| refiled(k, |r| r.base = Some(key(1)))),
        ("a derived key's record", |k, _| refiled(k, |r| (r.base, r.n, r.floor) = (Some(key(1)), 1, 1))),
        ("what a box is sealed to", |k, _| drop(k.sealed_to.insert(at(key(1), thing(3)), BTreeSet::new()))),
        ("boxes and what they are sealed to", |k, _| k.sealed_to.values_mut().for_each(BTreeSet::clear)),
        ("boxes and what they are sealed to", |k, _| drop(k.sealed_to.insert(at(key(1), thing(3)), ids(&[20])))),
        ("boxes and what they are sealed to", |_, s| s.boxes.clear()),
        ("boxes and what they are sealed to", |_, s| drop(s.boxes.insert(at(key(1), thing(3)), osis_base::Value::Bytes(Vec::new())))),
        ("what a box is sealed to", |k, _| drop(k.sealed_to.insert(at(key(1), person(3)), ids(&[20])))),
        ("history named and not held", |_, s| s.history.clear()),
    ];
    let (k, s, _) = part();
    assert_eq!(well_formed(&tid(1), &[], &k, Some(&s)), Ok(()));
    assert_eq!(well_formed(&tid(1), &[], &k, None), Ok(()), "a copy, without its secrets");
    assert!(well_formed(&tid(2), &[], &k, Some(&s)).is_err(), "another thing's record");
    let old = [KeyId([7; 32])];
    assert_eq!(well_formed(&tid(1), &old, &k, Some(&s)), Ok(()));
    assert_eq!(well_formed(&tid(1), &old, &Keys::default(), None), Err(Error::Malformed("superseded keys without a new one")));
    for (i, (what, change)) in table.iter().enumerate() {
        let (mut k, mut s, _) = part();
        change(&mut k, &mut s);
        assert_eq!(well_formed(&tid(1), &[], &k, Some(&s)), Err(Error::Malformed(what)), "row {i}");
    }
    // an actor left out as closed: named at the new key, with no box
    let (mut k, s, id) = part();
    k.sealed_to.insert(at(id, thing(3)), BTreeSet::new());
    assert_eq!((well_formed(&tid(1), &[], &k, Some(&s)), closed(&k).collect::<Vec<_>>()), (Ok(()), vec![tid(3)]));
    assert!(super::said(commit(1), &[], &k, None, Default::default()).boxes.iter().all(|b| b.actor != thing(3)), "no box");
    let (mut k, s, _) = part();
    refiled(&mut k, |r| r.suite = 2);
    assert_eq!(well_formed(&tid(1), &[], &k, Some(&s)), Err(Error::Suite(2)));
}

fn writes(k: &Keys, s: &Secrets, granted: &BTreeSet<Actor>, admin: Tid) -> bool {
    let boxes = s.boxes.keys().copied().collect();
    needs_write(k, &boxes, &s.history.keys().copied().collect(), granted, Some(admin))
}

// spec/keys.md §1 Who adds: a part needs only read where all it adds is for actors its commit grants read
#[test]
fn what_needs_write() {
    const ADMIN: Tid = Tid::from_bytes([2; 15]);
    let granted = BTreeSet::from([person(7)]);
    let one = |k: KeyId, a: Actor| {
        let at = at(k, a);
        let sealed_to = a.thing().map(|_| (at, ids(&[20]))).into_iter().collect();
        (Keys { sealed_to, ..Keys::default() }, Secrets { boxes: BTreeMap::from([(at, osis_base::Value::Bytes(Vec::new()))]), ..Secrets::default() })
    };
    let needs = |(k, s): &(Keys, Secrets), g: &BTreeSet<Actor>| writes(k, s, g, ADMIN);
    let grantee = one(key(1), person(7));
    assert!(!needs(&grantee, &granted), "the grantee's box");
    assert!(needs(&grantee, &BTreeSet::new()), "a re-seal");
    assert!(needs(&one(key(1), person(8)), &granted), "another's box");
    assert!(needs(&one(key(1), thing(2)), &granted), "the mint admin's, at no derived key");
    let (keys, secrets, _) = part();
    assert!(needs(&(keys, secrets), &granted), "a rotation");
    // recording a derived key with the mint admin's box and history
    let (mut keys, mut secrets, id) = part();
    refiled(&mut keys, |r| (r.base, r.n) = (Some(key(20)), 1));
    let frozen = *keys.records.keys().next().unwrap();
    keys.sealed_to = [(at(frozen, thing(2)), ids(&[20]))].into();
    secrets.boxes = secrets.boxes.into_values().zip([thing(2), person(7)]).map(|(v, a)| (at(frozen, a), v)).collect();
    let (c, h) = (keys.carries.remove(&id).unwrap(), secrets.history.remove(&id).unwrap());
    (keys.carries, secrets.history) = (BTreeMap::from([(frozen, c.clone())]), BTreeMap::from([(frozen, h)]));
    assert!(!writes(&keys, &secrets, &granted, ADMIN));
    assert!(writes(&keys, &secrets, &granted, tid(3)), "a box to a thing that is no mint admin");
    keys.carries.insert(key(1), c);
    assert!(writes(&keys, &secrets, &granted, ADMIN), "history at another key");
}

// the records a world is read from: parts in any order give one world, an actor's boxes read from either half
#[test]
fn parts_only_add() {
    let (k, s, id) = part();
    let (mut a, mut b) = (ThingKeys::default(), ThingKeys::default());
    let reseal = Secrets { boxes: BTreeMap::from([(at(id, Actor::PUBLIC), osis_base::Value::Bytes(Vec::new()))]), ..Secrets::default() };
    take(&mut a, commit(1), &[], &k, Some(&s));
    take(&mut a, commit(2), &[key(5)], &Keys::default(), Some(&reseal));
    take(&mut b, commit(2), &[key(5)], &Keys::default(), Some(&reseal));
    take(&mut b, commit(1), &[], &k, Some(&s));
    assert_eq!(a, b);
    assert_eq!(a.boxes[&id].iter().map(|x| x.0).collect::<BTreeSet<_>>(), BTreeSet::from([thing(2), person(7), Actor::PUBLIC]));
    let mut copy = ThingKeys::default();
    take(&mut copy, commit(1), &[], &k, None);
    assert_eq!(copy.boxes[&id], BTreeSet::from([(thing(2), ids(&[20]))]), "a copy shows what leads back");
}

// spec/keys.md §4 Current keys: a derived key is current while its thing has no key of its own
#[test]
fn a_derived_key_beside_an_own_one() {
    let mut w = World::new();
    keyed(&mut w, 1, 10, 0, &[], &[]);
    of(&mut w, 1).records.get_mut(&key(10)).unwrap().derived = true;
    assert_eq!(w[&tid(1)].current(), ids(&[10]));
    keyed(&mut w, 1, 11, 0, &[], &[]);
    assert_eq!((w[&tid(1)].current(), w[&tid(1)].tips()), (ids(&[11]), ids(&[10, 11])));
}

/// Thing 1's key 10, made by a commit that fell and sealed to thing 2's key 20, boxed besides to key actor 7, and its
/// current key 11, which carries `carries`.
fn fallen(named: bool, barred: bool, carries: &[u8]) -> World {
    let mut w = World::new();
    keyed(&mut w, 2, 21, 0, &[], &[]);
    keyed(&mut w, 1, 11, 0, &[], &[(person(ME), &[]), (thing(2), &[21])]);
    let t = of(&mut w, 1);
    t.failed.insert(key(10), Record { n: 1, floor: 0, derived: false, kem: KemKey::X25519MlKem768(Vec::new()), commits: [commit(10)].into() });
    t.unsound.insert(key(10), [(thing(2), ids(&[20])), (person(7), BTreeSet::new())].into());
    t.carries.insert(key(11), ids(carries));
    t.named.extend(ids(if named { &[10] } else { &[] }));
    t.barred.extend(ids(if barred { &[10] } else { &[] }));
    w
}

// spec/keys.md §9: a key that fell, with something written under it, that no history may carry for a key not heard of
// alone: whoever has no box there gets one, and nobody a second. One that another reason bars, or that a tip carries,
// is no tip, and is kept while no tip carries it.
#[test]
fn a_fallen_key_only_an_unheard_one_bars_is_boxed() {
    let readers = Readers::from([(person(ME), 0), (person(7), 0), (person(8), 0), (thing(2), 0)]);
    let roster = Roster { thing: &tid(1), readers: &readers, author_reads: &|_| true, passed: &|_| true, coming: &|_| false };
    for (named, barred, carries, tip, kept) in [(true, true, &[][..], true, true), (true, false, &[], false, true), (true, true, &[10], false, false), (false, false, &[], false, false)] {
        let w = fallen(named, barred, carries);
        let what = format!("named {named}, barred {barred}, carried {carries:?}");
        assert_eq!(due(&w, &roster, None), None, "{what}: it is no current key");
        let boxed = |of: Vec<Seal>| of.into_iter().filter(|s| s.key == key(10)).map(|s| s.actor).collect::<Vec<_>>();
        let want = if tip { vec![person(8), person(ME)] } else { vec![] };
        assert_eq!(boxed(missing(&w, &roster, |_| true)), want, "{what}");
        assert_eq!(boxed(crate::granted(&w, &tid(1), &person(8), 0, |_| true)), if tip { vec![person(8)] } else { vec![] }, "{what}");
        assert_eq!(unspent(&w)[&tid(1)].contains(&key(10)), kept, "{what}");
    }
}

// spec/keys.md §9: what a box at a key that fell is sealed to is unspent with it: gone, it would read as not heard of
#[test]
fn what_a_kept_fallen_key_is_sealed_to_is_kept() {
    let mut w = fallen(true, false, &[]);
    of(&mut w, 2).failed.insert(key(20), Record { n: 1, floor: 0, derived: false, kem: KemKey::X25519MlKem768(Vec::new()), commits: [commit(20)].into() });
    assert_eq!(unspent(&w)[&tid(2)], ids(&[20, 21]));
    of(&mut w, 1).named.clear();
    assert_eq!(unspent(&w)[&tid(2)], ids(&[21]));
}
