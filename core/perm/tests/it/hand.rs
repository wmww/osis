//! A rule each, that random worlds meet too seldom. F (actor 2) has a role on the thing T, minted with Ann (actor 1), and its
//! keys are kept on the thing A, minted with Ann too. A key is a number; F's first is 20.

use crate::common::{cid, delta, key, list, ms, act, sid, tid};
use osis_base::{ActorId, CommitId, Role, SuccessionId};
use osis_perm::{Commit, Content, DeltaClass, Gives, Grant, GrantWrite, Keys, InnerAuthor, Moves, Part, PartKind, Perm, Succession, Word, WriteId};
use std::collections::{BTreeMap, BTreeSet};

pub const ANN: u32 = 1;
pub const F: u32 = 2;
pub const ZED: u32 = 3;
pub const BEN: u32 = 4;
pub const T: u32 = 50;
pub const A: u32 = 51;
/// Zed's own.
pub const B: u32 = 52;

pub fn node() -> Perm {
    let actors: Vec<(ActorId, Option<Keys>)> = [ANN, F, ZED, BEN].iter().map(|&a| (act(a), Some(Keys::one(key(10 * a))))).collect();
    let records = [(tid(T), Some(act(ANN))), (tid(A), Some(act(ANN)))];
    let mut p = Perm::default();
    p.sync(&Moves { records: &records, actors: &actors, ..Moves::default() }, &BTreeMap::new());
    p
}

/// Commit `id` by `a` signed with `k`, dated `ts` and received at `at`.
pub fn by(id: usize, a: u32, k: u32, ts: u64, at: u64) -> Commit {
    Commit { id: cid(id), ts: ms(ts), received: at, author: act(a), signed: vec![key(k)], word: None, parts: vec![] }
}
pub fn grant(c: Commit, on: u32, to: u32, role: Option<Role>, l: Option<&[usize]>) -> Commit {
    Commit { parts: vec![Part { on: tid(on), kind: PartKind::Grant(GrantWrite { actor: act(to), value: role.map(Grant::new), list: l.map(list) }) }], ..c }
}
pub fn text(c: Commit) -> Commit {
    Commit { parts: vec![Part { on: tid(T), kind: PartKind::Delta(delta(Role::Write, DeltaClass::Plain)) }], ..c }
}
pub fn purge(c: Commit) -> Commit {
    Commit { parts: vec![Part { on: tid(T), kind: PartKind::Delta(delta(Role::Write, DeltaClass::Purge { destroy: false })) }], ..c }
}
pub fn word(c: Commit, names: &[usize], against: &[usize]) -> Commit {
    Commit { word: Some(Word { on: tid(T), names: list(names), against: against.iter().map(|&s| cid(s)).collect() }), ..c }
}
pub fn next(id: usize, signed: &[u32], gives: u32, ts: u64, at: u64) -> Succession {
    Succession { id: sid(id), actor: act(F), ts: ms(ts), received: at, signed: signed.iter().map(|&k| key(k)).collect(), gives: Gives::Keys(Keys::one(key(gives))), names: vec![], puts_out: vec![], inner_author: None }
}
/// One batch. A succession that names no set replaces each that has a key it is signed with.
pub fn give(p: &mut Perm, commits: &[Commit], successions: &[Succession]) {
    let held: Vec<Succession> = (0..100).filter_map(|i| p.actors().succession(&sid(i))).chain(successions).cloned().collect();
    let successions: Vec<Succession> = successions.iter().map(|s| replacing(s, &held)).collect();
    let successions = &successions[..];
    p.sync(&Moves { commits, successions, ..Moves::default() }, &BTreeMap::new());
    p.end_batch();
}
fn replacing(s: &Succession, held: &[Succession]) -> Succession {
    let lower = |s: &Succession| matches!(s.gives, Gives::Keys(k) if k.admin.is_none());
    let has = |k: &Keys| if lower(s) { Some(k.write) } else { k.admin }.is_some_and(|k| s.signed.contains(&k));
    let sets = held.iter().filter_map(|x| if let Gives::Keys(k) = x.gives { Some((x.id, k)) } else { None }).chain([ANN, F, ZED, BEN].iter().filter(|a| act(**a) == s.actor).map(|a| (SuccessionId::first(&s.actor), Keys::one(key(10 * a)))));
    let of: Vec<SuccessionId> = sets.filter(|x| has(&x.1)).map(|x| x.0).collect();
    let named = s.names.iter().any(|n| *n == SuccessionId::first(&s.actor) || held.iter().any(|x| x.id == *n && (lower(s) || !lower(x))));
    Succession { names: if named { s.names.clone() } else { s.names.iter().copied().chain(of).collect() }, ..s.clone() }
}
pub fn reads(p: &Perm, id: usize) -> Option<Content> {
    p.content(&WriteId(cid(id), 0))
}
/// F and Zed have these roles on T.
pub fn with(f: Role, zed: Role) -> Perm {
    let mut p = node();
    give(&mut p, &[grant(by(1, ANN, 10, 1, 1), T, F, Some(f), None), grant(by(2, ANN, 10, 2, 2), T, ZED, Some(zed), None)], &[]);
    p
}

// spec/actors.md §3.1, §4.2: a node goes by 10, and then a rival comes, and a text by its key. An honest succession replaces both. Where that
// puts the rival out the text needs a word; else it had come in time.
#[test]
fn a_rivals_text_goes_with_a_rival_put_out() {
    for (out, reading) in [(vec![sid(11)], Content::Hidden), (vec![], Content::Valid)] {
        let mut p = with(Role::Write, Role::Write);
        give(&mut p, &[], &[next(10, &[20], 21, 10, 10)]);
        give(&mut p, &[], &[next(11, &[20], 22, 9, 20)]);
        give(&mut p, &[text(by(12, F, 22, 21, 21)), text(by(13, F, 21, 22, 22))], &[]);
        assert_eq!([12, 13].map(|c| reads(&p, c)), [Some(Content::Hidden), Some(Content::Valid)]);
        give(&mut p, &[], &[Succession { puts_out: out, ..next(14, &[21, 22], 23, 30, 30) }]);
        assert_eq!([12, 13].map(|c| reads(&p, c)), [Some(reading), Some(Content::Valid)]);
    }
}

// spec/actors.md §5.5: a node speaks against what it goes by alone, and once the two have come together against that one.
#[test]
fn what_is_said_beside_a_rival_and_after() {
    let mut p = with(Role::Write, Role::Write);
    give(&mut p, &[text(by(9, F, 20, 5, 5))], &[]);
    give(&mut p, &[], &[next(10, &[20], 21, 10, 10)]);
    give(&mut p, &[text(by(12, F, 21, 18, 18))], &[]);
    give(&mut p, &[], &[next(11, &[20], 22, 15, 20)]);
    let on = |s: usize, c: usize| BTreeMap::from([(cid(s), BTreeSet::from([cid(c)]))]);
    assert_eq!(owed(&p, ZED, 30, 30, &[9, 12], true), on(10, 9));
    give(&mut p, &[], &[next(14, &[21, 22], 23, 30, 30)]);
    assert_eq!(owed(&p, ZED, 30, 31, &[12], true), on(14, 12));
}

// spec/actors.md §5.3, §5.5: F granted Ben with replaced keys, late. Zed, an admin, has nothing to say for that and says so. The text that had come
// in time counts no more by that alone. A writer says no such thing, nor does an admin where nothing is hidden.
#[test]
fn an_admin_with_nothing_to_say_says_that() {
    let empty = |p: &Perm, a, k, of: &[usize]| owed(p, a, k, 31, of, false).get(&cid(10)) == Some(&BTreeSet::new());
    let start = || {
        let mut p = with(Role::Admin, Role::Admin);
        give(&mut p, &[text(by(9, F, 20, 5, 5))], &[]);
        give(&mut p, &[], &[next(10, &[20], 21, 10, 10)]);
        p
    };
    let mut p = start();
    assert!(!empty(&p, ZED, 30, &[]));
    give(&mut p, &[grant(by(11, F, 20, 6, 20), T, BEN, Some(Role::Read), None)], &[]);
    assert!(empty(&p, ZED, 30, &[11]) && reads(&p, 9) == Some(Content::Valid));
    give(&mut p, &[word(by(12, ZED, 30, 31, 31), &[], &[10])], &[]);
    assert!(!empty(&p, ZED, 30, &[11]) && reads(&p, 9) == Some(Content::Hidden));
    let mut p = with(Role::Admin, Role::Write);
    give(&mut p, &[], &[next(10, &[20], 21, 10, 10)]);
    give(&mut p, &[grant(by(11, F, 20, 6, 20), T, BEN, Some(Role::Read), None)], &[]);
    assert!(!empty(&p, ZED, 30, &[11]));
}

// spec/actors.md §2, §4.2: a lower succession that gives again the write key it is signed with asks nothing of what that signs, before or after.
#[test]
fn the_read_key_alone() {
    let mut p = with(Role::Write, Role::Write);
    give(&mut p, &[], &[Succession { gives: pair(21, 31), ..next(10, &[20], 21, 2, 2) }]);
    let read = Succession { gives: Gives::Keys(Keys { admin: None, write: key(31), read: key(41) }), ..next(11, &[31], 0, 4, 4) };
    give(&mut p, &[], &[named(read, &[10])]);
    give(&mut p, &[text(by(12, F, 31, 3, 9)), text(by(13, F, 31, 8, 9))], &[]);
    assert_eq!([12, 13].map(|c| reads(&p, c)), [Some(Content::Valid); 2]);
    assert_eq!(p.actors().ends(&act(F), true), [(sid(11), Keys { admin: Some(key(21)), write: key(31), read: key(41) })]);
}

// spec/validity.md §1.9: everybody holds the public's keys, so none of its writes on its own grant could have applied: with a list, as a
// self-revoke is a lowering, or without one.
#[test]
fn the_public_takes_nothing_from_itself() {
    let public = |c: Commit| Commit { author: ActorId::PUBLIC, ..c };
    let to = |c: Commit, role, l: Option<&[usize]>| Commit { parts: vec![Part { on: tid(T), kind: PartKind::Grant(GrantWrite { actor: ActorId::PUBLIC, value: role, list: l.map(list) }) }], ..c };
    let mut p = node();
    p.sync(&Moves { actors: &[(ActorId::PUBLIC, Some(Keys::one(key(99))))], ..Moves::default() }, &BTreeMap::new());
    give(&mut p, &[to(by(1, ANN, 10, 1, 1), Some(Grant::new(Role::Admin)), None)], &[]);
    // (what it does to others could)
    assert!(p.takes(&public(grant(by(2, ANN, 99, 5, 5), T, BEN, Some(Role::Read), None))).is_ok());
    for (id, role, l) in [(3, None, Some(&[][..])), (4, Some(Grant::new(Role::Read)), Some(&[1][..])), (5, None, None)] {
        let c = public(to(by(id, ANN, 99, 5, 5), role, l));
        assert!(p.takes(&c).is_err());
        give(&mut p, &[c], &[]);
        assert!(!p.could(&WriteId(cid(id), 0)) && p.gives(&ActorId::PUBLIC, &tid(T), Role::Admin, None, osis_perm::Side::Own));
    }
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

/// F's sets with a key for admin and one for write, and one for write alone.
fn pair(a: u32, w: u32) -> Gives {
    Gives::Keys(Keys { admin: Some(key(a)), write: key(w), read: key(w) })
}
fn low(id: usize, signed: u32, gives: u32, ts: u64, at: u64) -> Succession {
    Succession { gives: Gives::Keys(Keys { admin: None, write: key(gives), read: key(gives) }), ..next(id, &[signed], 0, ts, at) }
}
fn named(s: Succession, l: &[usize]) -> Succession {
    Succession { names: l.iter().map(|&s| sid(s)).collect(), ..s }
}

// spec/actors.md §2: a writer behind F, revoked since, makes a lower succession of F's first set, dated before everything. Whoever goes by a
// whole one is not asked against it: the text all had stays, with nobody to speak for it. Before any whole one came it does hide it.
#[test]
fn a_revoked_writer_hides_nothing_under_a_whole_succession() {
    for whole in [true, false] {
        let mut p = with(Role::Write, Role::Write);
        give(&mut p, &[text(by(9, F, 20, 5, 5))], &[]);
        if whole {
            give(&mut p, &[], &[next(10, &[20], 21, 10, 10)]);
        }
        give(&mut p, &[], &[low(11, 20, 40, 3, 20)]);
        // (20 is an admin key too, and those a lower one leaves alone: the text is by the write key below)
        assert_eq!(reads(&p, 9), Some(Content::Valid));
    }
    for (whole, reading) in [(true, Content::Valid), (false, Content::Hidden)] {
        let mut p = with(Role::Write, Role::Write);
        give(&mut p, &[], &[Succession { gives: pair(21, 31), ..next(10, &[20], 21, 4, 4) }]);
        give(&mut p, &[text(by(9, F, 31, 5, 5))], &[]);
        if whole {
            give(&mut p, &[], &[Succession { gives: pair(22, 32), ..next(12, &[21], 22, 10, 10) }]);
        }
        give(&mut p, &[], &[low(11, 31, 40, 3, 20)]);
        assert_eq!(reads(&p, 9), Some(reading));
        assert!(!p.actors().goes_by(&act(F)).is_empty());
    }
}

// spec/actors.md §2, §4.2: lower, whole, lower, whole, each naming what it takes in: what was had under each key stands.
#[test]
fn a_chain_of_both_kinds() {
    let mut p = with(Role::Write, Role::Write);
    give(&mut p, &[], &[Succession { gives: pair(21, 31), ..next(10, &[20], 21, 2, 2) }]);
    give(&mut p, &[text(by(20, F, 31, 3, 3))], &[]);
    give(&mut p, &[], &[low(11, 31, 41, 4, 4)]);
    give(&mut p, &[text(by(21, F, 41, 5, 5))], &[]);
    give(&mut p, &[], &[named(Succession { gives: pair(22, 32), ..next(12, &[21], 22, 6, 6) }, &[11])]);
    give(&mut p, &[text(by(22, F, 32, 7, 7))], &[]);
    give(&mut p, &[], &[low(13, 32, 42, 8, 8)]);
    give(&mut p, &[text(by(23, F, 42, 9, 9))], &[]);
    give(&mut p, &[], &[named(Succession { gives: pair(23, 33), ..next(14, &[22], 23, 10, 10) }, &[13])]);
    give(&mut p, &[text(by(24, F, 33, 11, 11)), text(by(25, F, 41, 5, 11))], &[]);
    assert_eq!([20, 21, 22, 23, 24, 25].map(|c| reads(&p, c)), [Content::Valid, Content::Valid, Content::Valid, Content::Valid, Content::Valid, Content::Hidden].map(Some));
}

/// What a vouch by `a` signed with `k` at `at` has to say: per what it is against, the commits.
pub fn owed(p: &Perm, a: u32, k: u32, at: u64, of: &[usize], is_in: bool) -> BTreeMap<CommitId, BTreeSet<CommitId>> {
    let mut out: BTreeMap<CommitId, BTreeSet<CommitId>> = BTreeMap::new();
    for w in p.owed(&by(90, a, k, at, at), &tid(T), &of.iter().map(|&c| cid(c)).collect(), &|_| is_in) {
        for s in w.against {
            out.entry(s).or_default().extend(w.names.commits());
        }
    }
    out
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
    let inner_author = |a: u32| Some(InnerAuthor { thing: tid(A), actor: act(a), signed: vec![key(10 * a)], inner: None });
    let mut p = with(Role::Write, Role::Write);
    give(&mut p, &[grant(by(5, ANN, 10, 3, 3), A, BEN, Some(Role::Admin), None)], &[]);
    give(&mut p, &[], &[Succession { inner_author: inner_author(BEN), ..next(10, &[20], 21, 10, 10) }]);
    give(&mut p, &[], &[Succession { inner_author: inner_author(ANN), ..next(11, &[20], 22, 11, 11) }]);
    assert_eq!(p.actors().goes_by(&act(F)), BTreeSet::from([sid(10)]));
    give(&mut p, &[grant(by(12, ANN, 10, 9, 12), A, BEN, None, Some(&[]))], &[]);
    assert_eq!(p.actors().goes_by(&act(F)), BTreeSet::from([sid(11)]));
}

// spec/actors.md §3.3, 1: Zed replaced F's keys, was revoked from A, and let in there again. One left out in an earlier batch is not left
// out for good: beside a rival by Ben, who is out, the node goes by Zed's.
#[test]
fn one_let_in_again_is_left_out_no_more() {
    let inner_author = |a: u32| Some(InnerAuthor { thing: tid(A), actor: act(a), signed: vec![key(10 * a)], inner: None });
    let mut p = with(Role::Write, Role::Write);
    give(&mut p, &[grant(by(5, ANN, 10, 3, 3), A, ZED, Some(Role::Admin), None)], &[]);
    give(&mut p, &[], &[Succession { inner_author: inner_author(ZED), ..next(10, &[20], 21, 10, 10) }, Succession { inner_author: inner_author(BEN), ..next(11, &[20], 22, 11, 10) }]);
    assert_eq!(p.actors().goes_by(&act(F)), BTreeSet::from([sid(10)]));
    give(&mut p, &[grant(by(12, ANN, 10, 12, 12), A, ZED, None, Some(&[]))], &[]);
    give(&mut p, &[grant(by(13, ANN, 10, 13, 13), A, ZED, Some(Role::Admin), None)], &[]);
    assert_eq!(p.kept().out, BTreeSet::from([sid(11)]));
    assert_eq!(p.actors().goes_by(&act(F)), BTreeSet::from([sid(10)]));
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
    new.sync(&Moves { records: &[(tid(T), Some(act(ANN)))], commits: &[&start[..], std::slice::from_ref(&late)].concat(), successions: &[replacing(&next(10, &[20], 21, 10, 10), &[])], ..Moves::default() }, &BTreeMap::new());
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

// spec/validity.md §1.3: F has a grant on T, and somebody behind it holds F's key for read, for write or for admin, and lets Ben in. An admin's grant
// takes F's key for admin; one with may-grant that for write, adds only one who had nothing, and up to F's role.
#[test]
fn who_lets_others_in_goes_by_the_key_and_the_grant() {
    let keys = |k| match k { Role::Admin => 21, Role::Write => 22, _ => 23 };
    let start = |role, may_grant| {
        let mut p = node();
        let value = Some(Grant { may_grant, ..Grant::new(role) });
        give(&mut p, &[Commit { parts: vec![Part { on: tid(T), kind: PartKind::Grant(GrantWrite { actor: act(F), value, list: None }) }], ..by(1, ANN, 10, 1, 1) }], &[]);
        give(&mut p, &[], &[Succession { gives: Gives::Keys(Keys { admin: Some(key(21)), write: key(22), read: key(23) }), ..next(2, &[20], 0, 2, 2) }]);
        p
    };
    for (role, may_grant) in [(Role::Admin, false), (Role::Admin, true), (Role::Write, true), (Role::Read, true), (Role::Write, false)] {
        for signed in [Role::Read, Role::Write, Role::Admin] {
            for gives in [Role::Sync, Role::Read, Role::Write, Role::Admin] {
                let as_admin = role == Role::Admin && signed == Role::Admin;
                let adds = may_grant && signed >= Role::Write && gives < Role::Admin && gives <= role;
                let mut p = start(role, may_grant);
                let let_in = |id, ts, r| grant(by(id, F, keys(signed), ts, ts), T, BEN, Some(r), None);
                assert_eq!(p.takes(&let_in(3, 5, gives)).is_ok(), as_admin || adds, "taken: {role:?} {may_grant} {signed:?} {gives:?}");
                give(&mut p, &[let_in(3, 5, gives)], &[]);
                let applies = |p: &Perm, id| p.applies(&WriteId(cid(id), 0)) == Some(true);
                assert_eq!(applies(&p, 3), as_admin || adds, "{role:?} {may_grant} {signed:?} {gives:?}");
                // to one who has a role there already
                let mut p = start(role, may_grant);
                give(&mut p, &[grant(by(4, ANN, 10, 4, 4), T, BEN, Some(Role::Sync), None)], &[]);
                give(&mut p, &[let_in(5, 5, gives)], &[]);
                assert_eq!(applies(&p, 5), as_admin || adds, "a role already: {role:?} {may_grant} {signed:?} {gives:?}");
            }
        }
    }
}

// spec/validity.md §1.1: who had admin with may-grant is left admin alone, by a lowering. What a writer behind F did by the first goes, but what the
// lowering's list names; what is done by F's key for admin stays.
#[test]
fn may_grant_is_taken_from_an_admin() {
    let mut p = node();
    let to_f = |id, ts, may_grant, l: Option<&[usize]>| Commit { parts: vec![Part { on: tid(T), kind: PartKind::Grant(GrantWrite { actor: act(F), value: Some(Grant { may_grant, ..Grant::new(Role::Admin) }), list: l.map(list) }) }], ..by(id, ANN, 10, ts, ts) };
    give(&mut p, &[to_f(1, 1, true, None)], &[]);
    give(&mut p, &[], &[Succession { gives: Gives::Keys(Keys { admin: Some(key(21)), write: key(22), read: key(22) }), ..next(2, &[20], 0, 2, 2) }]);
    let let_in = |id, k, ts, a| grant(by(id, F, k, ts, ts), T, a, Some(Role::Write), None);
    give(&mut p, &[let_in(3, 22, 3, BEN), let_in(4, 21, 4, ZED)], &[]);
    let read = |p: &Perm| [3, 4].map(|c| p.applies(&WriteId(cid(c), 0)));
    assert_eq!(read(&p), [Some(true); 2]);
    for (l, kept) in [(&[][..], false), (&[3][..], true)] {
        let mut p = p.clone();
        give(&mut p, &[to_f(5, 6, false, Some(l))], &[]);
        assert_eq!((read(&p), is_admin(&p, F)), ([Some(kept), Some(true)], true));
        give(&mut p, &[let_in(6, 22, 7, 5)], &[]);
        assert_eq!(p.applies(&WriteId(cid(6), 0)), Some(false));
    }
}

// notes/perm.md, Content: a vouch by a replaced key speaks for a text, and one that comes later for that vouch. The text counts from then on, and
// is told.
#[test]
fn what_a_word_upholds_through_another_is_told() {
    let mut p = with(Role::Write, Role::Admin);
    give(&mut p, &[], &[next(10, &[20], 21, 10, 10)]);
    give(&mut p, &[text(by(11, F, 20, 5, 11)), word(by(12, F, 20, 12, 12), &[11], &[10])], &[]);
    assert_eq!(reads(&p, 11), Some(Content::Hidden));
    let ch = p.sync(&Moves { commits: &[word(by(13, ZED, 30, 13, 13), &[12], &[10])], ..Moves::default() }, &BTreeMap::new());
    assert_eq!((reads(&p, 11), p.reached(&ch).contains(&WriteId(cid(11), 0))), (Some(Content::Valid), true));
}

/// Zed as F lets Ben in, by keys Ann then replaced with a succession dated before that and heard after it.
fn made_up(more: &[Commit]) -> Perm {
    let mut p = with(Role::Admin, Role::Read);
    give(&mut p, &[grant(by(9, F, 20, 12, 12), T, BEN, Some(Role::Admin), None)], &[]);
    give(&mut p, more, &[]);
    assert!(p.gives(&act(BEN), &tid(T), Role::Admin, None, osis_perm::Side::Own));
    give(&mut p, &[], &[next(10, &[20], 21, 10, 20)]);
    p
}
pub fn is_admin(p: &Perm, a: u32) -> bool {
    p.gives(&act(a), &tid(T), Role::Admin, None, osis_perm::Side::Own)
}

// spec/actors.md §4.2: what came after the date falls while F is in on T, and still when F leaves by its new keys, or is revoked by one who
// went by the succession and names it.
#[test]
fn a_date_goes_on_taking_once_its_actor_is_out() {
    let mut p = made_up(&[]);
    assert!(!is_admin(&p, BEN) && p.forks() == Default::default());
    let mut left = p.clone();
    give(&mut left, &[grant(by(11, F, 21, 30, 30), T, F, None, Some(&[10]))], &[]);
    assert!(!is_admin(&left, BEN) && !is_admin(&left, F));
    let list: Vec<usize> = p.resting(&act(F), &tid(T)).iter().map(crate::common::uncid).filter(|c| *c != 9).collect();
    assert_eq!(list, [10]);
    give(&mut p, &[grant(by(11, ANN, 10, 30, 30), T, F, None, Some(&list))], &[]);
    assert!(!is_admin(&p, BEN) && !is_admin(&p, F));
}

// spec/actors.md §4.2, §5.4: Ann revoked F without having heard of the succession, whose date takes nothing then. Zed, an admin who had it
// first, says so; what Zed holds by its side of a fork alone it says nothing for.
#[test]
fn one_who_had_the_succession_says_so_to_who_revokes() {
    let mut p = with(Role::Admin, Role::Admin);
    give(&mut p, &[grant(by(9, F, 20, 12, 12), T, BEN, Some(Role::Write), None)], &[]);
    give(&mut p, &[], &[next(10, &[20], 21, 10, 20)]);
    give(&mut p, &[grant(by(11, ANN, 10, 30, 31), T, F, None, Some(&[9]))], &[]);
    assert_eq!(p.applies(&WriteId(cid(9), 0)), Some(true));
    assert_eq!(owed(&p, ZED, 30, 32, &[9, 11], false), BTreeMap::from([(cid(11), BTreeSet::from([cid(10)]))]));
    give(&mut p, &[word(by(12, ZED, 30, 32, 32), &[10], &[11])], &[]);
    assert_eq!(p.applies(&WriteId(cid(9), 0)), Some(false));
}

// spec/actors.md §4.2: Ben, let in so, revoked F before the succession came. Nothing tells this from a founder's revenge on Ben: it is a fork,
// and the node stays where it was, says nothing for that unasked, and its user may choose the succession.
#[test]
fn a_revoke_that_rests_on_what_a_date_takes_is_a_fork() {
    let mut p = made_up(&[grant(by(8, BEN, 40, 13, 13), T, F, None, Some(&[9]))]);
    assert!(is_admin(&p, BEN) && !is_admin(&p, F));
    let f = p.forks();
    assert_eq!((f.open.len(), f.settled.len()), (0, 1));
    assert_eq!(owed(&p, ANN, 10, 30, &[8, 9], false), BTreeMap::new());
    let s = f.settled[0].iter().find(|w| p.dated(w) == Some((sid(10), tid(T)))).copied().unwrap();
    p.choose(&BTreeSet::from([s]));
    assert!(!is_admin(&p, BEN) && is_admin(&p, F));
}

// spec/actors.md §4.2: F let Ben in and Ann revoked F, its list naming that. F then replaces its own keys, dated back.
#[test]
fn one_revoked_takes_nothing_by_a_date() {
    let mut p = made_up(&[grant(by(8, ANN, 10, 13, 13), T, F, None, Some(&[9]))]);
    assert!(is_admin(&p, BEN) && !is_admin(&p, F) && p.forks() == Default::default());
    give(&mut p, &[grant(by(11, F, 21, 11, 40), T, BEN, None, Some(&[]))], &[]);
    assert!(is_admin(&p, BEN));
}

// spec/actors.md §4.2: Ann, the founder (an account), replaced her keys and said for her grant to Zed that it was hers. Zed leaves her read. Ann
// replaces her keys again, dated before that word: to one who came after the first time, the word counts still, and with it Zed's revoke.
#[test]
fn a_date_takes_a_word_as_what_it_speaks_for() {
    let mut p = node();
    let next = |id: usize, k: u32, gives: u32, ts: u64, at: u64| Succession { actor: act(ANN), ..next(id, &[k], gives, ts, at) };
    give(&mut p, &[], &[next(5, 10, 11, 5, 9)]);
    give(&mut p, &[grant(by(1, ANN, 10, 2, 10), T, ZED, Some(Role::Admin), None), word(by(6, ANN, 11, 7, 10), &[1], &[5])], &[]);
    give(&mut p, &[grant(by(7, ZED, 30, 12, 12), T, ANN, Some(Role::Read), Some(&[1, 5, 6]))], &[]);
    assert!(is_admin(&p, ZED) && !is_admin(&p, ANN));
    give(&mut p, &[], &[next(8, 11, 12, 6, 20)]);
    // (Zed's revoke rests on it: a fork, and the node stays)
    assert!(is_admin(&p, ZED) && !is_admin(&p, ANN) && p.forks().open.is_empty());
}

// spec/actors.md §2: keys are no secret, so who holds one that was replaced can give those of honest successions again, by
// successions of its own that come late. None of that takes an honest succession down. Each: what F did, what then comes, and who
// is out by what F did last
#[test]
fn keys_given_again_void_no_succession() {
    let x = Succession { gives: Gives::Keys(Keys { read: key(23), ..Keys::one(key(60)) }), ..next(20, &[20], 0, 20, 20) };
    let line = || vec![next(10, &[20], 21, 10, 10), next(11, &[21], 22, 11, 11), next(12, &[22], 23, 12, 12)];
    let lower = Succession { gives: Gives::Keys(Keys { admin: None, write: key(60), read: key(22) }), ..next(20, &[20], 0, 20, 20) };
    let joined = vec![next(10, &[20], 21, 10, 10), next(11, &[20], 31, 11, 11), next(12, &[31], 32, 12, 12), next(13, &[32], 33, 13, 13), next(14, &[21, 33], 23, 14, 14)];
    let mut void = vec![];
    for (what, honest, made_up) in [
        ("a key for read", line(), vec![lower]),
        ("a key on a way on which the next was had", line(), vec![x, next(21, &[60], 22, 21, 21)]),
        ("one of two that a succession is signed with, on a way from the other", joined, vec![next(20, &[21], 60, 20, 20), next(21, &[60], 33, 21, 21), next(22, &[60], 61, 22, 22)]),
        ("a way that comes round to what a key was given by", vec![next(10, &[20], 21, 10, 10), next(11, &[21], 22, 11, 11), next(12, &[22], 25, 12, 12), next(13, &[25], 23, 13, 13)], vec![next(20, &[20], 22, 20, 20), next(21, &[20], 60, 20, 20), next(22, &[25], 60, 20, 20), next(5, &[60], 21, 20, 20)]),
    ] {
        let mut p = node();
        honest.iter().for_each(|s| give(&mut p, &[], std::slice::from_ref(s)));
        let current = |p: &Perm| p.actors().ends(&act(F), false).into_iter().map(|e| e.1).collect::<Vec<_>>();
        assert_eq!(current(&p), [Keys::one(key(23))], "{what}: control");
        give(&mut p, &[], &made_up);
        void.extend((current(&p) != [Keys::one(key(23))]).then_some(what));
    }
    assert!(void.is_empty(), "taken down by {void:?}");
}

// spec/validity.md §2.4 Own cover: Zed, a writer of T that is revoked, makes a snapshot of T dated before that, and names it by a lowering on a thing
// of its own. No lowering on another thing holds up anything on T
#[test]
fn a_lowering_elsewhere_keeps_no_cover() {
    let mut p = with(Role::Write, Role::Write);
    give(&mut p, &[grant(by(3, ANN, 10, 10, 10), T, ZED, None, Some(&[]))], &[]);
    let own = DeltaClass::Snapshot { carries: list(&[]), own: true };
    let snapshot = Commit { parts: vec![Part { on: tid(T), kind: PartKind::Delta(delta(Role::Write, own)) }], ..by(4, ZED, 30, 5, 20) };
    p.sync(&Moves { records: &[(tid(B), Some(act(ZED)))], ..Moves::default() }, &BTreeMap::new());
    give(&mut p, &[snapshot, grant(by(5, ZED, 30, 6, 20), B, BEN, None, Some(&[4]))], &[]);
    assert_eq!(reads(&p, 4), Some(Content::Invalid));
}

// spec/validity.md §2.4 Own cover, §1.4: Zed, a writer of T that has left it, naming all it did (or was revoked), signs a second leave dated before that,
// and a snapshot of T dated before this one, its own cover. What it so carries counts at nobody who had the first leave
#[test]
#[ignore = "waits for a rule: a leave dated back undoes who left as a writer (spec/validity.md §1.4)"]
fn who_is_gone_brings_in_no_own_cover() {
    let mut out = vec![];
    for left in [false, true] {
        for role in [Role::Write, Role::Admin] {
            let mut p = with(Role::Write, role);
            let gone = if left { by(3, ZED, 30, 10, 10) } else { by(3, ANN, 10, 10, 10) };
            give(&mut p, &[grant(gone, T, ZED, None, Some(&[]))], &[]);
            let own = DeltaClass::Snapshot { carries: list(&[]), own: true };
            let snapshot = Commit { parts: vec![Part { on: tid(T), kind: PartKind::Delta(delta(Role::Write, own)) }], ..by(4, ZED, 30, 5, 20) };
            give(&mut p, &[snapshot, grant(by(5, ZED, 30, 6, 20), T, ZED, None, Some(&[4]))], &[]);
            out.push((left, role, reads(&p, 4), p.forks().open.len()));
        }
    }
    assert!(out.iter().all(|x| x.2 != Some(Content::Valid)), "left by itself, its role, the snapshot: {out:?}");
}

// spec/actors.md §5.5; Properties, Had in time stays: F's text 9, by somebody since gone, was had in time by Ann, an admin of T who is in. F's keys are
// replaced, and Zed, an admin too, says a word against that which names nothing. Where both come in one batch Ann has a word to say for the text too
#[test]
fn a_word_for_nothing_silences_nobody_who_had_it() {
    let mut p = with(Role::Write, Role::Admin);
    give(&mut p, &[text(by(9, F, 20, 5, 5))], &[]);
    give(&mut p, &[word(by(11, ZED, 30, 11, 11), &[], &[10])], &[next(10, &[20], 21, 10, 11)]);
    assert_eq!(owed(&p, ANN, 10, 30, &[9], false), BTreeMap::from([(cid(10), BTreeSet::from([cid(9)]))]));
}

// spec/actors.md §5.2: F's keys are replaced and all have heard. Somebody signs a text as F by the old key, dated today, and one who only writes T by a
// grant of its own (Zed, or the public, as whom anybody signs) says a word for it. It is not F's. An admin of T can lend that name, as it may let in anybody
#[test]
fn a_writers_word_makes_nobody_elses_text_an_actors() {
    let mut out = vec![];
    for public in [false, true] {
        let mut p = with(Role::Write, Role::Write);
        let who = if public { roles_model::model::PUBLIC } else { ZED };
        if public {
            let k = Keys::one(key(99));
            p.sync(&Moves { actors: &[(ActorId::PUBLIC, Some(k))], ..Moves::default() }, &BTreeMap::new());
            give(&mut p, &[grant(by(3, ANN, 10, 3, 3), T, who, Some(Role::Write), None)], &[]);
        }
        give(&mut p, &[], &[next(10, &[20], 21, 10, 10)]);
        give(&mut p, &[text(by(12, F, 20, 30, 30))], &[]);
        assert_eq!(reads(&p, 12), Some(Content::Hidden), "control");
        let mut w = word(by(13, who, 30, 31, 31), &[12], &[10]);
        if public {
            w.signed = vec![key(99)];
        }
        give(&mut p, &[w], &[]);
        out.push((public, reads(&p, 12)));
    }
    assert!(out.iter().all(|x| x.1 == Some(Content::Hidden)), "the word by the public, the text by the old key: {out:?}");
    for (who, ts, reading) in [(Role::Write, 9, Content::Valid), (Role::Write, 10, Content::Hidden), (Role::Admin, 30, Content::Valid)] {
        let mut p = with(Role::Write, who);
        give(&mut p, &[], &[next(10, &[20], 21, 10, 10)]);
        give(&mut p, &[text(by(12, F, 20, ts, 30)), word(by(13, ZED, 30, 31, 31), &[12], &[10])], &[]);
        assert_eq!(reads(&p, 12), Some(reading), "a word by one with {who:?} for what is dated {ts}");
    }
}

// spec/validity.md §1.4: Zed, who may let others write T, lets Ben in and leaves. A second leave of its own, dated before that and naming a new text,
// brings that in nowhere: both stand, and a text counts where each names it. Nobody is asked, and Ben stays
#[test]
#[ignore = "waits for a rule: a leave dated back undoes who left as a writer (spec/validity.md §1.4)"]
fn a_second_leave_dated_back_revives_nobody() {
    let may = |c: Commit, to: u32| Commit { parts: vec![Part { on: tid(T), kind: PartKind::Grant(GrantWrite { actor: act(to), value: Some(Grant { role: Role::Write, may_grant: true, floor: None }), list: None }) }], ..c };
    let first = [may(by(3, ANN, 10, 3, 3), ZED), grant(by(4, ZED, 30, 4, 4), T, BEN, Some(Role::Write), None), text(by(5, ZED, 30, 5, 5)), grant(by(6, ZED, 30, 10, 10), T, ZED, None, Some(&[4, 5]))];
    let then = [text(by(7, ZED, 30, 5, 20)), grant(by(8, ZED, 30, 6, 20), T, ZED, None, Some(&[7]))];
    let role = |p: &Perm, a: u32| p.role(&act(a), &tid(T), None, osis_perm::Side::Own);
    let mut had = node();
    give(&mut had, &first, &[]);
    give(&mut had, &then, &[]);
    let mut new = node();
    give(&mut new, &[&first[..], &then[..]].concat(), &[]);
    for p in [&had, &new] {
        assert_eq!((reads(p, 7), role(p, BEN), role(p, ZED), p.forks().open.len()), (Some(Content::Invalid), Some(Role::Write), None, 0));
    }
}

// The same of a grant, by the word of an admin of T: F, an admin there, whose keys were replaced, is said to have let Ben in, today. Beside it one that
// is dated before that, which nobody can tell from an honest one
#[test]
#[ignore = "a fault: an admin's word makes a grant by replaced keys the actor's, whatever its date (spec/actors.md §5.2)"]
fn an_admins_word_makes_nobody_elses_grant_an_actors() {
    let let_in = |date: u64| {
        let mut p = with(Role::Admin, Role::Admin);
        give(&mut p, &[], &[next(10, &[20], 21, 10, 10)]);
        give(&mut p, &[grant(by(12, F, 20, date, 30), T, BEN, Some(Role::Admin), None)], &[]);
        assert!(!is_admin(&p, BEN), "control");
        give(&mut p, &[word(by(13, ZED, 30, 31, 31), &[12], &[10])], &[]);
        // (and it outlasts who said so, where that one is revoked by an admin that lists the word)
        let was = is_admin(&p, BEN);
        give(&mut p, &[grant(by(14, ANN, 10, 40, 40), T, ZED, None, Some(&[13]))], &[]);
        (was, is_admin(&p, BEN))
    };
    assert_eq!(let_in(30), (false, false), "dated after the keys were replaced; dated before, for the record: {:?}", let_in(5));
}

// spec/validity.md §1.4: Zed may add others up to write, and leaves T. Later it lets Ben in, dated before its leave. (By the words "or gives, whatever
// the dates" that stands: what ends it is a revoke of Zed, who has no role any more, by an admin)
#[test]
#[ignore = "a fault or a choice: who left goes on letting others in, dated before its leave, until an admin revokes it though it has no role (spec/validity.md §1.4)"]
fn who_left_lets_nobody_in() {
    let mut p = with(Role::Write, Role::Write);
    let may = Grant { may_grant: true, ..Grant::new(Role::Write) };
    let mut g = grant(by(3, ANN, 10, 3, 3), T, ZED, Some(Role::Write), None);
    g.parts = vec![Part { on: tid(T), kind: PartKind::Grant(GrantWrite { actor: act(ZED), value: Some(may), list: None }) }];
    give(&mut p, &[g], &[]);
    give(&mut p, &[grant(by(4, ZED, 30, 10, 10), T, ZED, None, Some(&[]))], &[]);
    let has = |p: &Perm| p.gives(&act(BEN), &tid(T), Role::Write, None, osis_perm::Side::Own);
    give(&mut p, &[grant(by(5, ZED, 30, 11, 20), T, BEN, Some(Role::Write), None)], &[]);
    let after = has(&p);
    give(&mut p, &[grant(by(6, ZED, 30, 9, 21), T, BEN, Some(Role::Write), None)], &[]);
    let before = has(&p);
    give(&mut p, &[grant(by(7, ANN, 10, 30, 30), T, ZED, None, Some(&[4]))], &[]);
    assert_eq!((after, before, has(&p)), (false, false, false), "let in after its leave: dated after that, dated before, and once an admin revoked who left");
}
