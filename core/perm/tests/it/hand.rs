//! A rule each, that random worlds meet too seldom. F (actor 2) has a role on the thing T, minted with Ann (actor 1), and its
//! keys are kept on the thing A, minted with Ann too. A key is a number; F's first is 20.

use crate::common::{cid, delta, key, list, ms, tid};
use osis_base::{CommitId, Role, Tid};
use osis_perm::{Commit, Content, DeltaClass, Gives, Grant, GrantWrite, Keys, Maker, Moves, Part, PartKind, Perm, Succession, Word, WriteId};
use std::collections::{BTreeMap, BTreeSet};

const ANN: u32 = 1;
const F: u32 = 2;
const ZED: u32 = 3;
const BEN: u32 = 4;
const T: u32 = 50;
const A: u32 = 51;

fn node() -> Perm {
    let actors: Vec<(Tid, Option<Keys>)> = [ANN, F, ZED, BEN].iter().map(|&a| (tid(a), Some(Keys::one(key(10 * a))))).collect();
    let mut records: Vec<(Tid, Option<Tid>)> = actors.iter().map(|a| (a.0, Some(a.0))).collect();
    records.extend([(tid(T), Some(tid(ANN))), (tid(A), Some(tid(ANN)))]);
    let mut p = Perm::default();
    p.sync(&Moves { records: &records, actors: &actors, ..Moves::default() }, &BTreeMap::new());
    p
}

/// Commit `id` by `a` signed with `k`, dated `ts` and received at `at`.
fn by(id: usize, a: u32, k: u32, ts: u64, at: u64) -> Commit {
    Commit { id: cid(id), ts: ms(ts), received: at, author: tid(a), signed: vec![key(k)], word: None, parts: vec![] }
}
fn grant(c: Commit, on: u32, to: u32, role: Option<Role>, l: Option<&[usize]>) -> Commit {
    Commit { parts: vec![Part { on: tid(on), kind: PartKind::Grant(GrantWrite { actor: tid(to), value: role.map(Grant::new), list: l.map(list) }) }], ..c }
}
fn text(c: Commit) -> Commit {
    Commit { parts: vec![Part { on: tid(T), kind: PartKind::Delta(delta(Role::Write, DeltaClass::Plain)) }], ..c }
}
fn purge(c: Commit) -> Commit {
    Commit { parts: vec![Part { on: tid(T), kind: PartKind::Delta(delta(Role::Write, DeltaClass::Purge { destroy: false })) }], ..c }
}
fn word(c: Commit, names: &[usize], against: &[usize]) -> Commit {
    Commit { word: Some(Word { on: tid(T), names: list(names), against: against.iter().map(|&s| cid(s)).collect() }), ..c }
}
fn next(id: usize, signed: &[u32], gives: u32, ts: u64, at: u64) -> Succession {
    Succession { id: cid(id), actor: tid(F), ts: ms(ts), received: at, signed: signed.iter().map(|&k| key(k)).collect(), gives: Gives::Keys(Keys::one(key(gives))), maker: None }
}
/// One batch.
fn give(p: &mut Perm, commits: &[Commit], successions: &[Succession]) {
    p.sync(&Moves { commits, successions, ..Moves::default() }, &BTreeMap::new());
    p.end_batch();
}
fn reads(p: &Perm, id: usize) -> Option<Content> {
    p.content(&WriteId(cid(id), 0))
}
/// F and Zed have these roles on T.
fn with(f: Role, zed: Role) -> Perm {
    let mut p = node();
    give(&mut p, &[grant(by(1, ANN, 10, 1, 1), T, F, Some(f), None), grant(by(2, ANN, 10, 2, 2), T, ZED, Some(zed), None)], &[]);
    p
}

// spec/actors.md §4.2, In time: a node goes by 10, and then a rival with a key of its own comes, and two texts by that key, one
// of them shown before anything else was. An honest succession takes both keys. The texts were had before that one, and count no more
// for it.
#[test]
fn a_rivals_text_does_not_turn_good_once_its_key_is_taken_along() {
    let mut p = with(Role::Write, Role::Write);
    give(&mut p, &[text(by(9, F, 22, 5, 5))], &[]);
    give(&mut p, &[], &[next(10, &[20], 21, 10, 10)]);
    give(&mut p, &[], &[next(11, &[20], 22, 9, 20)]);
    give(&mut p, &[text(by(12, F, 22, 8, 21)), text(by(13, F, 21, 22, 22))], &[]);
    assert_eq!([9, 12, 13].map(|c| reads(&p, c)), [Some(Content::Hidden), Some(Content::Hidden), Some(Content::Valid)]);
    give(&mut p, &[], &[next(14, &[21, 22], 23, 30, 30)]);
    assert_eq!([9, 12, 13].map(|c| reads(&p, c)), [Some(Content::Hidden), Some(Content::Hidden), Some(Content::Valid)]);
}

// spec/actors.md §5.2: a leave of F's made with replaced keys and dated back would strike F's own revokes. Zed, an admin of T,
// speaks for it: only F could.
#[test]
fn nobody_else_speaks_for_a_leave() {
    let mut p = with(Role::Admin, Role::Admin);
    give(&mut p, &[], &[next(10, &[20], 21, 10, 10)]);
    let leave = WriteId(cid(11), 0);
    give(&mut p, &[grant(by(11, F, 20, 5, 11), T, F, None, None), word(by(12, ZED, 30, 12, 12), &[11], &[10])], &[]);
    assert_eq!(p.applies(&leave), Some(false));
    give(&mut p, &[word(by(13, F, 21, 13, 13), &[11], &[10])], &[]);
    assert_eq!(p.applies(&leave), Some(true));
}

// spec/actors.md §5.2: a writer could not make a purge that F may make as an author, so it says nothing for one. An admin does.
#[test]
fn a_writer_speaks_for_no_purge() {
    for (zed, stands) in [(Role::Write, false), (Role::Admin, true)] {
        let mut p = with(Role::Write, zed);
        give(&mut p, &[], &[next(10, &[20], 21, 10, 10)]);
        give(&mut p, &[purge(by(11, F, 20, 5, 11)), text(by(12, F, 20, 5, 11)), word(by(13, ZED, 30, 12, 12), &[11, 12], &[10])], &[]);
        assert_eq!((p.request_roles(&WriteId(cid(11), 0)).unwrap().write, reads(&p, 12)), (stands, Some(Content::Valid)));
    }
}

// spec/actors.md §4.2: 10 and 11 are rivals, and a lower succession takes the write keys of both. An admin's act by the key 11 gave did not
// come by 10 for that. So a word against 10 speaks for it. (It was asked for one, and none could be given.)
#[test]
fn an_admin_key_does_not_come_by_a_rival_through_a_lower_set() {
    let set = |a: u32, w: u32| Gives::Keys(Keys { admin: Some(key(a)), write: key(w), read: key(w) });
    let mut p = with(Role::Admin, Role::Admin);
    give(&mut p, &[], &[Succession { gives: set(21, 31), ..next(10, &[20], 21, 10, 10) }]);
    let low = Succession { gives: Gives::Keys(Keys { admin: None, write: key(40), read: key(40) }), ..next(12, &[31, 32], 40, 12, 12) };
    give(&mut p, &[], &[Succession { gives: set(22, 32), ..next(11, &[20], 22, 11, 11) }, low]);
    // the key 11 gave, replaced in turn: that takes the lower set with it
    give(&mut p, &[grant(by(14, F, 23, 14, 14), T, BEN, Some(Role::Admin), None)], &[Succession { gives: set(23, 33), ..next(13, &[22], 23, 13, 13) }]);
    let act = WriteId(cid(14), 0);
    assert_eq!(p.applies(&act), Some(false));
    give(&mut p, &[word(by(15, ZED, 30, 15, 15), &[14], &[10])], &[]);
    assert_eq!(p.applies(&act), Some(true));
}

/// What a vouch by `a` signed with `k` at `at` has to say: per what it is against, the commits.
fn owed(p: &Perm, a: u32, k: u32, at: u64, of: &[usize], is_in: bool) -> BTreeMap<CommitId, BTreeSet<CommitId>> {
    let mut out: BTreeMap<CommitId, BTreeSet<CommitId>> = BTreeMap::new();
    for w in p.owed(&by(90, a, k, at, at), &tid(T), &of.iter().map(|&c| cid(c)).collect(), &|_| is_in) {
        for s in w.against {
            out.entry(s).or_default().extend(w.names.commits());
        }
    }
    out
}

// spec/actors.md §5.4: the node goes by 10, and a rival, 11, stands apart. F's text was had in time against both. A vouch by F's key
// that 10 gave says so against 10 alone: 11 takes that key too, so the vouch would need one of its own. Zed says it against both.
#[test]
fn a_vouch_says_nothing_against_what_takes_its_own_keys() {
    let mut p = with(Role::Write, Role::Write);
    give(&mut p, &[text(by(9, F, 20, 5, 5))], &[]);
    give(&mut p, &[], &[next(10, &[20], 21, 10, 10)]);
    give(&mut p, &[], &[next(11, &[20], 22, 15, 20)]);
    let on = |l: &[usize]| l.iter().map(|&s| (cid(s), BTreeSet::from([cid(9)]))).collect::<BTreeMap<_, _>>();
    assert_eq!(owed(&p, F, 21, 30, &[9], false), on(&[10]));
    assert_eq!(owed(&p, ZED, 30, 30, &[9], false), on(&[10, 11]));
}

// spec/actors.md §5.4: beside a rival that stands apart Zed, behind F, speaks for what came before it, not for all that F writes on.
#[test]
fn what_came_after_a_rival_is_not_spoken_for_beside_it() {
    let mut p = with(Role::Write, Role::Write);
    give(&mut p, &[], &[next(10, &[20], 21, 10, 10)]);
    give(&mut p, &[text(by(12, F, 21, 18, 18))], &[]);
    give(&mut p, &[], &[next(11, &[20], 22, 9, 20)]);
    give(&mut p, &[text(by(13, F, 21, 25, 25))], &[]);
    assert_eq!(owed(&p, ZED, 30, 30, &[12, 13], true), BTreeMap::from([(cid(11), BTreeSet::from([cid(12)]))]));
    // once they have come together it is
    give(&mut p, &[], &[next(14, &[21, 22], 23, 30, 30)]);
    assert_eq!(owed(&p, ZED, 30, 31, &[13], true).get(&cid(11)), Some(&BTreeSet::from([cid(13)])));
}

// spec/actors.md §5.4: a text that came before the rival, and after its date, was not had in time against it.
#[test]
fn what_came_after_the_date_is_not_said_to_be_had_in_time() {
    let mut p = with(Role::Write, Role::Write);
    give(&mut p, &[text(by(9, F, 20, 5, 5)), text(by(12, F, 20, 12, 12))], &[]);
    give(&mut p, &[], &[next(10, &[20], 21, 10, 20)]);
    assert_eq!(owed(&p, ZED, 30, 30, &[9, 12], false), BTreeMap::from([(cid(10), BTreeSet::from([cid(9)]))]));
}

// spec/actors.md §3.3, 1: Ben and Ann each replaced F's keys, apart, and Ben's came first. Once the node, behind F, hears that Ben was
// revoked from A it goes by Ann's.
#[test]
fn behind_an_actor_a_rival_goes_with_who_made_it() {
    let maker = |a: u32| Some(Maker { thing: tid(A), actor: tid(a), signed: vec![key(10 * a)], inner: None });
    let mut p = with(Role::Write, Role::Write);
    give(&mut p, &[grant(by(5, ANN, 10, 3, 3), A, BEN, Some(Role::Admin), None)], &[]);
    give(&mut p, &[], &[Succession { maker: maker(BEN), ..next(10, &[20], 21, 10, 10) }]);
    give(&mut p, &[], &[Succession { maker: maker(ANN), ..next(11, &[20], 22, 11, 11) }]);
    assert_eq!(p.actors().goes_by(&tid(F)), BTreeSet::from([cid(10)]));
    give(&mut p, &[grant(by(12, ANN, 10, 9, 12), A, BEN, None, Some(&[]))], &[]);
    assert_eq!(p.actors().goes_by(&tid(F)), BTreeSet::from([cid(11)]));
}

// spec/actors.md §5.3: F granted Ben with keys since replaced. One who never read T holds it pending for that; once an admin has spoken
// against that succession, and not for the grant, it matters no more. One who had read T goes on reading it.
#[test]
fn a_hidden_grant_matters_until_an_admin_has_spoken() {
    let late = grant(by(11, F, 20, 5, 11), T, BEN, Some(Role::Read), None);
    let start = [grant(by(1, ANN, 10, 1, 1), T, F, Some(Role::Admin), None), text(by(8, F, 20, 4, 11))];
    let mut new = node();
    // (all of it in the batch that brings T's record would do; here T is read for the first time with the hidden grant there)
    new.sync(&Moves { records: &[(tid(T), None)], ..Moves::default() }, &BTreeMap::new());
    new.sync(&Moves { records: &[(tid(T), Some(tid(ANN)))], commits: &[&start[..], std::slice::from_ref(&late)].concat(), successions: &[next(10, &[20], 21, 10, 10)], ..Moves::default() }, &BTreeMap::new());
    new.end_batch();
    assert_eq!(new.pending(), BTreeSet::from([tid(T)]));
    give(&mut new, &[word(by(12, ANN, 10, 12, 12), &[8], &[10])], &[]);
    assert_eq!((new.pending(), new.applies(&WriteId(cid(11), 0))), (BTreeSet::new(), Some(false)));
    let mut old = node();
    give(&mut old, &start, &[]);
    give(&mut old, &[], &[next(10, &[20], 21, 10, 10)]);
    give(&mut old, &[late], &[]);
    assert_eq!((old.pending(), old.matters().len()), (BTreeSet::new(), 1));
}
