//! Each judgement and each refusal alone.

use super::{Succeeded, succ, tid, actor_view, aid, aids, at, commit, ids, key, plain_actors, public, said, act, view, whole};
use crate::{ActorView, Actors, Behind, Counts, Error, Found, Grants, LEVELS, Readers, Record, RoleLog, Said, Seal, SealOf, Sealing, SeedSeals, SeedTo, SeedWhy, Stands, ThingKeys, Why, due, key_id, may_carry, missing, needs_write, plan, seal_at, well_formed};
use osis_base::{ActorId, ActorKeyId, CommitId, Gives, KeyId, LevelKeys, Role, Ts};
use osis_schema::core_types::{HistoryEntry, KeyRecord, Keys, Secrets};
use std::collections::{BTreeMap, BTreeSet};

fn record(n: u64, floor: u64, by: u8) -> Record {
    Record { n, floor, derived: false, commits: [commit(by)].into() }
}

/// The thing gets key `k`, superseding `supersedes`: its floor and its seals; its commit is `k`'s.
fn keyed(t: &mut ThingKeys, k: u8, floor: u64, supersedes: &[u8], seals: &[(u8, &[u8])]) {
    let n = 1 + supersedes.iter().filter_map(|s| t.records.get(&key(*s))).map(|r| r.n).max().unwrap_or(0);
    t.records.insert(key(k), record(n, floor, k));
    t.superseded.extend(ids(supersedes));
    t.seals.insert(key(k), seals.iter().map(|(a, to)| (act(*a), aids(to))).collect());
}

const ME: u8 = 50;

/// An actor whose one key signs, and is none to seal to.
fn unsealable(n: u8) -> std::sync::Arc<ActorView> {
    let key = osis_base::ActorKey::new([n; osis_base::SIGN_KEY_LEN], [0xff; osis_base::KEM_KEY_LEN]);
    std::sync::Arc::new(actor_view(&LevelKeys::one(key), &[], |_| true))
}

/// A thing of key 10, read by this node's actor and by actor 2.
fn plain() -> ThingKeys {
    let mut t = ThingKeys::default();
    keyed(&mut t, 10, 0, &[], &[(ME, &[ME]), (2, &[2])]);
    t
}

// spec/keys.md §4 Due: a rotation is due exactly where adding seals cannot bring a current key to what
// the grants ask; a seal that can be added is, and none is due for it
#[test]
fn what_makes_a_rotation_due() {
    struct S {
        keys: ThingKeys,
        actors: Actors,
        readers: Readers,
        rotator: bool,
        open: BTreeSet<KeyId>,
    }
    type Change = fn(&mut S);
    let table: &[(&str, Change, Option<Why>, usize)] = &[
        ("as asked", |_| (), None, 0),
        ("a reader without a seal", |s| s.readers.extend([(act(8), 0)]), None, 1),
        ("one whose keys are not known", |s| s.readers.extend([(act(9), 0)]), None, 0),
        ("one that is closed", |s| { s.readers.extend([(act(9), 0)]); s.actors.insert(act(9), view(9, &[Succeeded { gives: Gives::Nothing, ..whole(1, &[9]) }], &[])); }, None, 0),
        ("one of a key nothing is sealed to", |s| { s.readers.extend([(act(9), 0)]); s.actors.insert(act(9), unsealable(9)); }, None, 0),
        ("a seal to one who does not read", |s| { s.readers.remove(&act(2)); }, Some(Why::NotAsked(act(2))), 0),
        ("an actor's key replaced", |s| drop(s.actors.insert(act(2), view(2, &[whole(3, &[2])], &[]))), Some(Why::NotAsked(act(2))), 0),
        ("an actor closed", |s| drop(s.actors.insert(act(2), view(2, &[Succeeded { gives: Gives::Nothing, ..whole(1, &[2]) }], &[]))), Some(Why::NotAsked(act(2))), 0),
        ("replaced by rivals, and sealed to one", |s| { s.actors.insert(act(2), view(2, &[whole(3, &[2]), whole(4, &[2])], &[])); keyed(&mut s.keys, 11, 0, &[10], &[(ME, &[ME]), (2, &[3])]); s.open = ids(&[11]) }, None, 0),
        ("a key of an actor not known", |s| drop(s.keys.seals.insert(key(10), [(act(2), aids(&[3])), (act(ME), aids(&[ME]))].into())), Some(Why::Unknown(act(2))), 0),
        ("that and another reason", |s| { s.keys.seals.insert(key(10), [(act(2), aids(&[3])), (act(ME), aids(&[ME]))].into()); s.rotator = false }, Some(Why::Rotator), 0),
        ("a rotator that does not read, with no seal to show it", |s| s.rotator = false, Some(Why::Rotator), 0),
        ("a reader whose floor is above the key's", |s| s.readers.extend([(act(8), 1)]), Some(Why::Floor(act(8))), 0),
        ("a key this writer does not open", |s| s.open.clear(), Some(Why::Locked), 0),
        ("a junk key beside the good one", |s| keyed(&mut s.keys, 11, 0, &[], &[]), Some(Why::Locked), 0),
        ("no current key", |s| s.keys = ThingKeys::default(), Some(Why::NoKey), 0),
    ];
    for (name, change, why, owed) in table {
        let mut s = S { keys: plain(), actors: plain_actors(&[ME, 2, 8]), readers: Readers::from([(act(ME), 0), (act(2), 0)]), rotator: true, open: ids(&[10]) };
        change(&mut s);
        assert_eq!(due(&s.keys, &Grants { readers: &s.readers, rotator_reads: &|_| s.rotator }, &s.actors, Some(&|k| s.open.contains(k))), *why, "{name}");
        let missing = |keys: &ThingKeys| missing(keys, &s.readers, &s.actors, |k| s.open.contains(k));
        let more = missing(&s.keys);
        assert_eq!(more.len(), *owed, "{name}");
        // what is owed, once added, is asked for no more
        for Seal { key, actor, to } in more {
            s.keys.seals.entry(key).or_default().insert((actor, to));
        }
        assert!(missing(&s.keys).is_empty(), "{name}");
    }
}

// spec/actors.md §2, §3: how each key stands, for each way successions meet
#[test]
fn how_an_actors_keys_stand() {
    let set = |a, w, r| LevelKeys { admin: public(a), write: Some(public(w)), read: Some(public(r)) };
    let by = |n: u8, by: &[u8], gives| Succeeded { id: succ(n), by: by.iter().map(|k| aid(*k)).collect(), gives };
    let lower = |n, of: &[u8], w, r| by(n, of, Gives::Lower { write: public(w), read: Some(public(r)) });
    // a whole one replaces also what came lower of the set; one lower leaves the admin key
    let (w1, l2, w3) = (by(101, &[1], Gives::Whole(set(11, 12, 13))), lower(102, &[2], 22, 23), by(103, &[11], Gives::Whole(set(31, 32, 33))));
    let closed = by(104, &[1], Gives::Nothing);
    let joins = by(105, &[11, 41], Gives::Whole(set(51, 52, 53)));
    let rival = by(106, &[1], Gives::Whole(set(41, 42, 43)));
    let rivals_next = lower(107, &[42], 72, 73);
    // successions, those not gone by, the current keys by level, the astray ones for read
    type Case<'a> = (&'a str, Vec<&'a Succeeded>, &'a [u8], [&'a [u8]; 3], &'a [u8]);
    let table: Vec<Case> = vec![
        ("the first", vec![], &[], [&[1], &[2], &[3]], &[]),
        ("lower", vec![&l2], &[], [&[1], &[22], &[23]], &[]),
        ("whole over lower", vec![&w1, &l2], &[], [&[11], &[12], &[13]], &[]),
        ("in turn, any order", vec![&w3, &w1], &[], [&[31], &[32], &[33]], &[]),
        ("closed", vec![&closed], &[], [&[], &[], &[]], &[]),
        ("rivals, both gone by", vec![&w1, &rival], &[], [&[11, 41], &[12, 42], &[13, 43]], &[]),
        ("rivals, one gone by", vec![&w1, &rival], &[106], [&[11], &[12], &[13]], &[43]),
        ("and what came of the other", vec![&w1, &rival, &rivals_next], &[106, 107], [&[11], &[12], &[13]], &[73]),
        ("joined again", vec![&w1, &rival, &joins], &[106], [&[51], &[52], &[53]], &[]),
        ("signed with a key not known", vec![&w3], &[], [&[1], &[2], &[3]], &[]),
    ];
    for (name, successions, not, current, astray) in table {
        let all: Vec<Succeeded> = successions.into_iter().cloned().collect();
        let v = actor_view(&set(1, 2, 3), &all, |c| !not.contains(&c.0[0]));
        assert_eq!(LEVELS.map(|l| v.current(l).clone()), current.map(aids), "{name}");
        assert_eq!(*v.astray(Role::Read), aids(astray), "{name}");
        for k in [3, 13, 23, 33, 43, 53, 73] {
            let given = k == 3 || all.iter().any(|s| match &s.gives { Gives::Whole(s) => *s.at(Role::Read) == public(k), Gives::Lower { read, .. } => *read == Some(public(k)), Gives::Nothing | Gives::To(_) => false });
            let want = if current[2].contains(&k) { Stands::Current } else if astray.contains(&k) { Stands::Astray } else if given && name != "signed with a key not known" { Stands::Replaced } else if k == 3 { Stands::Current } else { Stands::Unknown };
            assert_eq!(v.stands(Role::Read, &aid(k)), want, "{name}: {k}");
            assert_eq!(v.old(&aid(k)), want == Stands::Replaced, "{name}: {k}");
        }
        assert!(v.for_read(&aid(3)) && !v.for_read(&aid(2)) && !v.for_read(&aid(1)));
    }
    // one key for every level: a lower succession leaves it for admin alone
    let v = actor_view(&LevelKeys::one(public(1)), &[lower(1, &[1], 22, 23)], |_| true);
    assert_eq!(LEVELS.map(|l| v.current(l).clone()), [&[1][..], &[22], &[23]].map(aids));
    assert!(v.stands(Role::Write, &aid(1)) == Stands::Replaced && !v.old(&aid(1)));
}

// spec/keys.md §4 Current: a key is known to be old by the commits' headers, which stay, with the record
// between two rotations gone
#[test]
fn a_skipped_record_leaves_no_old_key_current() {
    let by = |k: u8, old: u8, gone| Said { supersedes: vec![key(old)], gone, records: [(key(k), record(1, 0, k))].into(), ..Said::default() };
    let first = Said { records: [(key(10), record(1, 0, 10))].into(), ..Said::default() };
    let t = ThingKeys::of(&[first, by(11, 10, true), by(12, 11, false)], &Actors::new());
    assert_eq!((t.current(), plan(&t, &Readers::new(), &Actors::new(), false).supersedes, t.known()), (ids(&[12]), ids(&[12]), ids(&[10, 11, 12])));
}

// spec/commits.md §2 Held beside: a commit names every applied role commit it rests on nothing of, the
// newest of them, so whoever holds it holds the revoke its writer read by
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

// spec/keys.md §14, spec/commits.md §2 Basis: what rests on an end the reading does not apply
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

// spec/keys.md §14 Frozen: what a commit that pends rests on is not known, nor what one naming it does: its keys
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

/// A commit of key `k` in commit `by`, that key sealed to `to`.
fn made(k: u8, by: u8, own: Counts, to: &[(u8, u8)]) -> Said {
    Said { own, records: [(key(k), record(1, 0, by))].into(), seals: seals(k, to), ..Said::default() }
}
fn seals(k: u8, to: &[(u8, u8)]) -> Vec<SealOf> {
    to.iter().map(|(a, j)| SealOf { key: key(k), to: (act(*a), aids(&[*j])), untrue: false }).collect()
}
/// Actor 2 forked, the node going by the side of key 21 and not of 22, both after 20.
fn forked() -> Actors {
    Actors::from([(act(2), view(20, &[whole(21, &[20]), whole(22, &[20])], &[22])), (act(3), view(3, &[], &[]))])
}

// spec/keys.md §14: a key is as good as its best commit. Anyone can sign a record again: a copy in a commit that
// does not count, or that seals it to a rival's key, takes nothing from the commit that made it; a key
// whose every commit fails so counts for nothing
#[test]
fn a_copied_record_takes_nothing_from_its_key() {
    use Counts::{Frozen, No, Yes};
    let t = ThingKeys::of(
        &[made(10, 1, Yes, &[]), made(10, 2, Yes, &[(2, 22)]), made(10, 3, No, &[]), made(10, 4, Frozen, &[]), made(11, 5, Yes, &[(2, 22)]), made(11, 6, No, &[]), made(12, 7, Frozen, &[]), made(12, 8, No, &[])],
        &forked(),
    );
    assert_eq!((t.current(), t.frozen.clone(), t.failed.keys().copied().collect(), t.astray.clone()), (ids(&[10]), ids(&[12]), ids(&[11]), ids(&[11])));
    assert_eq!(t.records[&key(10)].commits, BTreeSet::from([commit(1)]));
    assert_eq!(t.failing.keys().copied().collect::<Vec<_>>(), [2, 3, 4, 5, 6, 7, 8].map(commit));
}

// spec/keys.md §14: a seal to a rival's key that the node does not go by makes a key count for nothing in the key's
// own commit, and is not there in a later one, whoever added it: so it costs this side no rotation
#[test]
fn a_seal_to_a_rivals_key_is_not_there() {
    let readers = Readers::from([(act(2), 0), (act(3), 0)]);
    let grants = Grants { readers: &readers, rotator_reads: &|_| true };
    let added = Said { seals: seals(10, &[(2, 22)]), ..Said::default() };
    let t = ThingKeys::of(&[made(10, 1, Counts::Yes, &[(3, 3)]), added], &forked());
    assert_eq!(due(&t, &grants, &forked(), None), None);
    assert_eq!(missing(&t, &readers, &forked(), |_| true), vec![Seal { key: key(10), actor: act(2), to: aids(&[21]) }]);
    // once a succession replaces both sides their keys count, and are due
    let joined = Actors::from([(act(2), view(20, &[whole(21, &[20]), whole(22, &[20]), whole(23, &[21, 22])], &[22])), (act(3), view(3, &[], &[]))]);
    let t = ThingKeys::of(&[made(11, 1, Counts::Yes, &[(2, 22)])], &joined);
    assert_eq!((t.current(), due(&t, &grants, &joined, None)), (ids(&[11]), Some(Why::NotAsked(act(2)))));
}

// spec/keys.md §8: a grant's floor counts as no more than the greatest `n` of a current key, so a grant with one
// above every key gets a seal of a key of that floor
#[test]
fn a_reader_of_a_floor_above_every_key_gets_a_seal() {
    let mut t = plain();
    keyed(&mut t, 11, 2, &[10], &[]);
    let actors = plain_actors(&[8]);
    assert_eq!(seal_at(&t, &actors, &key(11), &act(8), 1 << 40), Some(Sealing::To(aids(&[8]))));
    assert_eq!(seal_at(&t, &actors, &key(10), &act(8), 1), Some(Sealing::Floor));
}

// spec/keys.md §14: a record's `n` is at most one above the number of role commits its basis reaches, each
// counted once
#[test]
fn a_keys_number_is_bounded_by_its_basis() {
    let mut log = RoleLog::default();
    for (c, basis) in [(1, vec![]), (2, vec![1]), (3, vec![1]), (4, vec![2, 3])] {
        log.add(commit(c), basis.into_iter().map(commit).collect(), Vec::new(), false);
    }
    assert_eq!([(1, 1), (1, 2), (4, 4), (4, 5)].map(|(c, n)| log.bounds(&commit(c), n)), [true, false, true, false]);
}

// spec/keys.md §9: what is kept is the tips
#[test]
fn spent_keys() {
    let mut t = plain();
    keyed(&mut t, 11, 0, &[10], &[]);
    assert_eq!(t.unspent(), ids(&[10, 11]), "its secret is handed on by nothing yet");
    t.carries.insert(key(11), ids(&[10]));
    assert_eq!(t.unspent(), ids(&[11]));
    // a floor keeps the key before it, which hands on what is older
    keyed(&mut t, 12, 3, &[10, 11], &[]);
    assert_eq!(t.unspent(), ids(&[11, 12]));
    // with the floor gone, one key carries all again
    keyed(&mut t, 13, 0, &[10, 11, 12], &[]);
    t.carries.insert(key(13), ids(&[10, 11, 12]));
    assert_eq!((t.unspent(), t.newest()), (ids(&[13]), Some(key(13))));
}

/// A part recording one key of thing 1, sealed to actor 2, carrying an older key.
fn part() -> (Keys, Secrets, KeyId) {
    let r = KeyRecord { suite: 1, n: 2, check: [3; 32], floor: 0, base: None };
    let id = key_id(&tid(1), &r);
    let to_two = at(id, act(2));
    let keys = Keys { records: BTreeMap::from([(id, r)]), sealed_to: BTreeMap::from([(to_two, aids(&[20]))]), carries: BTreeMap::from([(id, ids(&[5]))]) };
    let sealed = osis_base::Value::Bytes(Vec::new());
    let seals = BTreeMap::from([(to_two, sealed)]);
    let history = BTreeMap::from([(id, HistoryEntry { nonce: [0; 16], roles: BTreeSet::new(), sealed: Vec::new() })]);
    (keys, Secrets { seals, history }, id)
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
        ("a record's n and floor", |k, _| refiled(k, |r| r.n = 0)),
        ("a record's n and floor", |k, _| refiled(k, |r| r.floor = 3)),
        ("two new keys", |k, _| { let mut other = k.clone(); refiled(&mut other, |r| r.n = 7); k.records.extend(other.records) }),
        ("a derived key's record", |k, _| refiled(k, |r| r.base = Some(aid(1)))),
        ("a derived key's record", |k, _| refiled(k, |r| (r.base, r.n, r.floor) = (Some(aid(1)), 1, 1))),
        ("what a seal is to", |k, _| k.sealed_to.values_mut().for_each(BTreeSet::clear)),
        ("seals and what they are to", |k, _| drop(k.sealed_to.insert(at(key(1), act(3)), aids(&[20])))),
        ("seals and what they are to", |_, s| s.seals.clear()),
        ("seals and what they are to", |_, s| drop(s.seals.insert(at(key(1), act(3)), osis_base::Value::Bytes(Vec::new())))),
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
    let (mut k, s, _) = part();
    refiled(&mut k, |r| r.suite = 2);
    assert_eq!(well_formed(&tid(1), &[], &k, Some(&s)), Err(Error::Suite(2)));
}

fn writes(k: &Keys, s: &Secrets, granted: &BTreeSet<ActorId>, admin: ActorId) -> bool {
    let seals = s.seals.keys().copied().collect();
    needs_write(k, &seals, &s.history.keys().copied().collect(), granted, Some(admin))
}

// spec/keys.md §1 Who adds: a part needs only read where all it adds is for actors its commit grants read
#[test]
fn what_needs_write() {
    const ADMIN: ActorId = ActorId::from_bytes([2; 32]);
    let granted = BTreeSet::from([act(7)]);
    let one = |k: KeyId, a: ActorId| {
        let at = at(k, a);
        (Keys { sealed_to: BTreeMap::from([(at, aids(&[20]))]), ..Keys::default() }, Secrets { seals: BTreeMap::from([(at, osis_base::Value::Bytes(Vec::new()))]), ..Secrets::default() })
    };
    let needs = |(k, s): &(Keys, Secrets), g: &BTreeSet<ActorId>| writes(k, s, g, ADMIN);
    let grantee = one(key(1), act(7));
    assert!(!needs(&grantee, &granted), "the grantee's seal");
    assert!(needs(&grantee, &BTreeSet::new()), "a re-seal");
    assert!(needs(&one(key(1), act(8)), &granted), "another's seal");
    assert!(needs(&one(key(1), act(2)), &granted), "the mint admin's, at no derived key");
    let (keys, secrets, _) = part();
    assert!(needs(&(keys, secrets), &granted), "a rotation");
    // recording a derived key with the mint admin's seal and history
    let (mut keys, mut secrets, id) = part();
    refiled(&mut keys, |r| (r.base, r.n) = (Some(aid(20)), 1));
    let frozen = *keys.records.keys().next().unwrap();
    keys.sealed_to = [(at(frozen, act(2)), aids(&[20]))].into();
    secrets.seals = secrets.seals.into_values().zip([act(2), act(7)]).map(|(v, a)| (at(frozen, a), v)).collect();
    let (c, h) = (keys.carries.remove(&id).unwrap(), secrets.history.remove(&id).unwrap());
    (keys.carries, secrets.history) = (BTreeMap::from([(frozen, c.clone())]), BTreeMap::from([(frozen, h)]));
    assert!(!writes(&keys, &secrets, &granted, ADMIN));
    assert!(writes(&keys, &secrets, &granted, act(3)), "a seal to an actor that is no mint admin");
    keys.carries.insert(key(1), c);
    assert!(writes(&keys, &secrets, &granted, ADMIN), "history at another key");
}

// parts in any order give the same keys
#[test]
fn parts_only_add() {
    let (k, s, id) = part();
    let reseal = Secrets { seals: BTreeMap::from([(at(id, act(3)), osis_base::Value::Bytes(Vec::new()))]), ..Secrets::default() };
    let to = Keys { sealed_to: BTreeMap::from([(at(id, act(3)), aids(&[3]))]), ..Keys::default() };
    let (a, b) = (said(commit(1), &[], &k, Some(&s), Found::default()), said(commit(2), &[key(5)], &to, Some(&reseal), Found::default()));
    let of = |x: [&Said; 2]| ThingKeys::of(x, &Actors::new());
    assert_eq!(of([&a, &b]), of([&b, &a]));
    assert_eq!(of([&a, &b]).seals[&id], BTreeSet::from([(act(2), aids(&[20])), (act(3), aids(&[3]))]));
}

// spec/keys.md §4 Current keys: a derived key is current while its thing has no key of its own
#[test]
fn a_derived_key_beside_an_own_one() {
    let mut t = ThingKeys::default();
    keyed(&mut t, 10, 0, &[], &[]);
    t.records.get_mut(&key(10)).unwrap().derived = true;
    assert_eq!(t.current(), ids(&[10]));
    keyed(&mut t, 11, 0, &[], &[]);
    assert_eq!((t.current(), t.tips()), (ids(&[11]), ids(&[10, 11])));
}

// spec/keys.md §9: a key that fell is no tip, so it is sealed to nobody; it is kept while something is written under it
// and no tip carries it.
#[test]
fn a_fallen_key_is_kept_and_sealed_to_nobody() {
    let readers = Readers::from([(act(ME), 0), (act(7), 0), (act(2), 0)]);
    let actors = plain_actors(&[ME, 7, 2]);
    for (named, carries, kept) in [(true, &[][..], true), (true, &[10], false), (false, &[], false)] {
        let mut t = ThingKeys::default();
        keyed(&mut t, 11, 0, &[], &[(ME, &[ME]), (2, &[2])]);
        t.failed.insert(key(10), record(1, 0, 10));
        t.carries.insert(key(11), ids(carries));
        t.named.extend(ids(if named { &[10] } else { &[] }));
        let what = format!("named {named}, carried {carries:?}");
        assert_eq!(due(&t, &Grants { readers: &readers, rotator_reads: &|_| true }, &actors, None), None, "{what}: it is no current key");
        assert!(missing(&t, &readers, &actors, |_| true).iter().all(|s| s.key != key(10)), "{what}");
        assert_eq!(t.unspent().contains(&key(10)), kept, "{what}");
    }
}

/// Seals of the seed of key `k` of actor `of`.
fn seed(of: u8, k: u8, to: &[(u8, &[u8])]) -> SeedSeals {
    SeedSeals::from([(act(of), std::sync::Arc::new(BTreeMap::from([(aid(k), to.iter().map(|(a, ks)| (act(*a), aids(ks))).collect())])))])
}

// spec/actors.md §8 Due: a key is due where a seal of its seed is not asked for, its inner author is out or one who is
// to have it lacks it and the node cannot help
#[test]
fn what_makes_an_actors_keys_due() {
    const F: u8 = 1;
    struct S {
        seeds: SeedSeals,
        actors: Actors,
        roles: BTreeMap<ActorId, Role>,
        out: Option<ActorKeyId>,
        open: bool,
    }
    let set = LevelKeys { admin: public(1), write: Some(public(2)), read: Some(public(3)) };
    let base = || {
        let mut actors = plain_actors(&[50, 60, 61, 70]);
        actors.insert(act(F), std::sync::Arc::new(actor_view(&set, &[], |_| true)));
        let at = |k: u8, to: &[u8]| (aid(k), to.iter().map(|a| (act(*a), aids(&[*a]))).collect());
        let seeds = SeedSeals::from([(act(F), std::sync::Arc::new(BTreeMap::from([at(1, &[50]), at(2, &[50, 60]), at(3, &[50, 60, 61])])))]);
        S { seeds, actors, roles: BTreeMap::from([(act(50), Role::Admin), (act(60), Role::Write), (act(61), Role::Read)]), out: None, open: true }
    };
    type Change = fn(&mut S);
    use SeedWhy::{Absent, InnerAuthor, NotAsked};
    // what is due, and how many seals are missing
    type Row<'a> = (&'a str, Change, &'a [(Role, SeedWhy)], usize);
    let table: &[Row] = &[
        ("as asked", |_| (), &[], 0),
        ("a reader revoked", |s| { s.roles.remove(&act(61)); }, &[(Role::Read, NotAsked(act(61)))], 0),
        ("an admin and a reader revoked", |s| { s.roles.remove(&act(50)); s.roles.remove(&act(61)); }, &[(Role::Admin, NotAsked(act(50))), (Role::Write, NotAsked(act(50))), (Role::Read, NotAsked(act(50)))], 0),
        ("a writer revoked", |s| { s.roles.remove(&act(60)); }, &[(Role::Write, NotAsked(act(60))), (Role::Read, NotAsked(act(60)))], 0),
        ("an admin lowered to write", |s| { s.roles.insert(act(50), Role::Write); }, &[(Role::Admin, NotAsked(act(50)))], 0),
        ("a reader's keys replaced", |s| drop(s.actors.insert(act(61), view(61, &[whole(62, &[61])], &[]))), &[(Role::Read, NotAsked(act(61)))], 0),
        ("one joins as writer", |s| { s.roles.insert(act(70), Role::Write); }, &[], 2),
        ("one joins and the node has no seed", |s| { s.roles.insert(act(70), Role::Read); s.open = false }, &[(Role::Read, Absent(act(70)))], 0),
        ("another joins and the node has no seed", |s| { s.roles.insert(act(71), Role::Read); s.actors.insert(act(71), plain_actors(&[71])[&act(71)].clone()); s.open = false }, &[], 0),
        ("one joins that is closed", |s| { s.roles.insert(act(70), Role::Read); s.open = false; s.actors.insert(act(70), view(70, &[Succeeded { gives: Gives::Nothing, ..whole(9, &[70]) }], &[])); }, &[], 0),
        ("one joins of a key nothing is sealed to", |s| { s.roles.insert(act(70), Role::Read); s.open = false; s.actors.insert(act(70), unsealable(70)); }, &[], 0),
        ("the inner author of a key is out", |s| s.out = Some(aid(2)), &[(Role::Write, InnerAuthor)], 0),
        ("sealed on the other side of a fork", |s| drop(s.actors.insert(act(61), view(60, &[whole(61, &[60]), whole(62, &[60])], &[61]))), &[], 1),
        ("sealed to a key not known", |s| drop(std::sync::Arc::make_mut(s.seeds.get_mut(&act(F)).unwrap()).insert(aid(3), [(act(50), aids(&[50])), (act(60), aids(&[60])), (act(61), aids(&[99]))].into())), &[], 0),
    ];
    for (name, change, why, owed) in table {
        let mut s = base();
        change(&mut s);
        let of = Behind { actor: &act(F), roles: &s.roles, seeds: &s.seeds, actors: &s.actors, unread: &BTreeSet::new() };
        let is_due = of.dues(|k| s.out == Some(*k), |_| s.open, |a, _| *a == act(70));
        assert_eq!(is_due, why.iter().map(|(l, w)| (aid(match l { Role::Admin => 1, Role::Write => 2, _ => 3 }), *w)).collect(), "{name}");
        assert_eq!(of.missing(&is_due, |_| s.open).len(), *owed, "{name}");
    }
}

// spec/actors.md §8 Who, What: an admin makes one whole set of all ends whose keys it holds; a writer a lower one in each whole set by
// people who are in, and the read key alone where nothing else is due. Of rivals whoever made the latest makes the next: of whole sets
// where there are several, else of the lower ones of one
#[test]
fn which_successions_are_to_be_made() {
    use crate::{End, SetAuthor, Succeed, hands_over, successions};
    const IN: SetAuthor = SetAuthor::In { mine: false };
    const MINE: SetAuthor = SetAuthor::In { mine: true };
    const OUT: SetAuthor = SetAuthor::Out { mine: false, may: false };
    // set n of whole set w, keys 10n+1 (of w), 10n+2, 10n+3; later by number
    let end = |n: u8, w: u8, author, whole_author| End { set: succ(n), whole: succ(w), keys: [aid(10 * w + 1), aid(10 * n + 2), aid(10 * n + 3)], own: n == 1, author, whole_author, made: Ts::from_u64(u64::from(n)).unwrap(), whole_made: Ts::from_u64(u64::from(w)).unwrap() };
    let whole = |n: u8, m| end(n, n, m, m);
    let sets = |l: &[u8]| l.iter().map(|n| succ(*n)).collect::<BTreeSet<_>>();
    let one = |level, names: &[u8], puts: &[u8], by: &[u8], again: Option<u8>| Succeed { level, names: sets(names), puts_out: sets(puts), by: aids(by), again: again.map(aid) };
    use Role::{Admin, Write};
    // ends, the role, the keys due, those held (none: all), what is made
    type Row<'a> = (&'a str, Vec<End>, Role, &'a [u8], Option<&'a [u8]>, Vec<Succeed>);
    let table: Vec<Row> = vec![
        ("nothing due", vec![whole(1, IN)], Admin, &[], None, vec![]),
        ("an admin, the read key", vec![whole(1, IN)], Admin, &[13], None, vec![one(Write, &[1], &[], &[12], Some(12))]),
        ("an admin, the write key", vec![whole(1, IN)], Admin, &[12, 13], None, vec![one(Admin, &[1], &[], &[11], None)]),
        ("a writer, the read key", vec![whole(1, IN)], Write, &[13], None, vec![one(Write, &[1], &[], &[12], Some(12))]),
        ("a writer, the write key", vec![whole(1, IN)], Write, &[12, 13], None, vec![one(Write, &[1], &[], &[12], None)]),
        ("a writer, the admin key", vec![whole(1, IN)], Write, &[11], None, vec![]),
        ("a reader", vec![whole(1, IN)], Role::Read, &[13], None, vec![]),
        ("one of those out is put out", vec![whole(1, IN), whole(2, OUT)], Admin, &[21, 22, 23], None, vec![one(Admin, &[1, 2], &[2], &[11, 21], None)]),
        ("one it holds no key of is not named", vec![whole(1, IN), whole(2, OUT)], Admin, &[21, 11], Some(&[11, 12]), vec![one(Admin, &[1], &[], &[11], None)]),
        ("all by who is out: its own stays", vec![whole(2, OUT), whole(1, OUT)], Admin, &[11], None, vec![one(Admin, &[1, 2], &[2], &[11, 21], None)]),
        ("a writer beside one whole set by who is out", vec![whole(1, IN), whole(2, OUT)], Write, &[12, 22], None, vec![one(Write, &[1], &[], &[12], None)]),
        ("whole sets, another's the latest", vec![whole(1, MINE), whole(2, IN)], Admin, &[], None, vec![]),
        ("whole sets, its own the latest", vec![whole(1, IN), whole(2, MINE)], Admin, &[], None, vec![one(Admin, &[1, 2], &[], &[11, 21], None)]),
        ("lower ones of two whole sets", vec![end(3, 1, IN, IN), end(4, 2, IN, MINE)], Admin, &[], None, vec![one(Admin, &[3, 4], &[], &[11, 21], None)]),
        ("the same at who made the lower ones", vec![end(3, 1, MINE, IN), end(4, 2, MINE, IN)], Write, &[], None, vec![]),
        ("lower ones of one", vec![end(3, 1, IN, IN), end(4, 1, MINE, IN)], Write, &[], None, vec![one(Write, &[3, 4], &[], &[32, 42], None)]),
    ];
    for (name, ends, role, due, held, want) in table {
        let (due, held) = (aids(due), held.map(aids));
        assert_eq!(successions(&ends, role, |k| due.contains(k), |k| held.as_ref().is_none_or(|h| h.contains(k))), want, "{name}");
    }
    let left = SetAuthor::Out { mine: true, may: false };
    let to = |ends: &[End]| hands_over(ends, |_| true).map(|h| (h.0, h.2));
    assert_eq!(to(&[whole(1, left), whole(2, IN)]), Some((succ(1), succ(2))));
    assert_eq!(to(&[whole(1, left), whole(2, IN), whole(3, IN)]), None, "which is not known");
    assert_eq!(to(&[end(3, 1, left, IN), end(4, 1, IN, IN)]), None, "within one whole set it would lead round");
    assert_eq!(to(&[whole(1, OUT), whole(2, IN)]), None, "another's");
}

// spec/actors.md §7 Left out: an actor whose keys open by a replaced key of F gets no seed of F's, at any depth; once its keys
// open by the new one alone, it does
#[test]
fn an_actor_is_left_out_while_its_keys_lead_back() {
    let roles = BTreeMap::from([(act(2), Role::Admin)]);
    let mut actors = plain_actors(&[2, 3]);
    actors.insert(act(1), view(1, &[whole(11, &[1])], &[]));
    // 2's seed is sealed to 3, and 3's to 1's first key
    let mut seeds = seed(2, 2, &[(3, &[3])]);
    seeds.extend(seed(3, 3, &[(1, &[1])]));
    let judge = |seeds: &SeedSeals, actors: &Actors| {
        let of = Behind { actor: &act(1), roles: &roles, seeds, actors, unread: &BTreeSet::new() };
        (of.dues(|_| false, |_| true, |_, _| true).is_empty(), of.missing(&BTreeMap::new(), |_| true), of.planned(Role::Admin, None))
    };
    assert_eq!(judge(&seeds, &actors), (true, vec![], vec![]));
    // of a new key of 3's, sealed to 1's new one
    actors.insert(act(3), view(3, &[whole(31, &[3])], &[]));
    actors.insert(act(2), view(2, &[whole(21, &[2])], &[]));
    seeds.extend(seed(3, 31, &[(1, &[11])]));
    seeds.extend(seed(2, 21, &[(3, &[31])]));
    let to = aids(&[21]);
    assert_eq!(judge(&seeds, &actors), (true, vec![SeedTo { key: aid(11), actor: act(2), to }], vec![]), "a seal of the key it leads to, and none of one that replaces it");
    // nor one whose keys lead to another that came with the key
    let set = LevelKeys { admin: public(1), write: Some(public(4)), read: None };
    let actors = Actors::from([(act(1), std::sync::Arc::new(actor_view(&set, &[], |_| true))), (act(2), view(2, &[], &[]))]);
    assert_eq!(judge(&seed(2, 2, &[(1, &[4])]), &actors).1.iter().map(|s| s.key).collect::<Vec<_>>(), [aid(4)]);
}

// spec/actors.md §7: a seal of a seed counts by an author of that seed's level on the thing alone
#[test]
fn a_seal_of_a_seed_needs_its_level() {
    use osis_schema::core_types::{SeedId, SeedSeal, Seeds};
    let set = LevelKeys { admin: public(1), write: Some(public(2)), read: Some(public(3)) };
    let actors = Actors::from([(act(1), std::sync::Arc::new(actor_view(&set, &[], |_| true)))]);
    let seal = || SeedSeal { keys: aids(&[5]), sealed: osis_base::Value::Bytes(Vec::new()) };
    let seeds = Seeds { seals: [1, 2, 3, 9].map(|k| (SeedId { of: act(1), key: aid(k), to: act(5) }, seal())).into(), ..Seeds::default() };
    for (role, keys) in [(Role::Admin, &[1, 2, 3][..]), (Role::Write, &[2, 3]), (Role::Read, &[3]), (Role::Sync, &[])] {
        let mut held = SeedSeals::new();
        crate::take_seeds(&mut held, &seeds, &actors, role);
        assert_eq!(held.values().flat_map(|s| s.keys().copied()).collect::<BTreeSet<_>>(), aids(keys), "{role:?}");
    }
}

// spec/actors.md §7: a thing has the actors alone whose records are committed to it
#[test]
fn a_thing_names_no_actor_of_another() {
    let of = osis_crypto::actor_of(&tid(1), &[7; 32]);
    let named = |thing, opener| crate::actors_named(&thing, &[(act(5), opener)].into(), |f| (*f == act(5)).then_some(&of));
    assert_eq!(named(tid(1), [7; 32]), [act(5)].into());
    assert!(named(tid(2), [7; 32]).is_empty() && named(tid(1), [8; 32]).is_empty());
}
