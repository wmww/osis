//! Attacks on notes/studies/succession-rules.md, each the smallest story, by hand. Each test says what is so, with what the study's Open
//! section proposes (`mends`) and without; where that is not what should be, its name says what goes wrong.
use roles_model::model::*;
use roles_model::Role::{self, Admin, Read, Write};
use std::collections::BTreeSet;
const F: Tid = 1;
const T: Tid = 50;
const NOW: Rules = Rules { line: false, answered: false, leaves: false, raises: false, comes: false, brings: false };
const STUDY: Rules = Rules { line: true, answered: true, leaves: true, raises: true, comes: false, brings: false };

struct S { w: World }
impl S {
    /// F's first keys: 10 admin, 11 write. Actors 2..9 hold key 10 * a. T is minted with `mint`.
    fn new(mint: Tid) -> S {
        let mut actors: std::collections::BTreeMap<Tid, Keys> = (2..=9).map(|a| (a, Keys(Some(a * 10), a * 10, a * 10))).collect();
        actors.insert(F, Keys(Some(10), 11, 11));
        S { w: World { actors, things: [(T, mint)].into(), ..World::default() } }
    }
    fn add(&mut self, c: Commit) -> Id { self.w.commits.push(c); self.w.commits.len() - 1 }
    fn next(&mut self, ts: u64, keys: &[KeyId], of: &[Id], gives: Keys) -> Id {
        self.add(Commit { author: F, keys: keys.iter().copied().collect(), ts, kind: Kind::Next(Some(gives), of.iter().copied().collect()) })
    }
    fn on(&mut self, author: Tid, key: KeyId, ts: u64, parts: Vec<Piece>) -> Id {
        self.add(Commit { author, keys: [key].into(), ts, kind: Kind::On { on: T, parts, names: Set::new(), against: Set::new() } })
    }
    fn word(&mut self, author: Tid, key: KeyId, ts: u64, names: &[Id], against: &[Id]) -> Id {
        self.add(Commit { author, keys: [key].into(), ts, kind: Kind::On { on: T, parts: vec![], names: names.iter().copied().collect(), against: against.iter().copied().collect() } })
    }
    /// One batch at `at`.
    fn hear(&self, v: &mut View, at: u64, ids: &[Id]) {
        for &i in ids { v.held.entry(i).or_insert(at); }
        let m = Model::new(&self.w, v);
        let (t, k) = (m.stood(), m.goes_by());
        (v.trust, v.keys) = (t, k);
    }
    fn text(&self, v: &View, c: Id) -> bool { Model::new(&self.w, v).contents()[&(c, 0)].0.contains(&Write) }
    fn up(&self, v: &View, c: Id) -> bool { Model::new(&self.w, v).verdicts(false)[&(c, 0)].iter().flatten().any(|a| a.0) }
    fn ends(&self, v: &View) -> BTreeSet<Id> { Model::new(&self.w, v).tips(F)[0].iter().map(|t| t.0).collect() }
    fn forks(&self, v: &View) -> usize { Model::new(&self.w, v).forks().len() }
}
fn view(rules: Rules) -> View { View { rules, ..View::default() } }
fn grant(actor: Tid, role: Role, flag: bool) -> Vec<Piece> { vec![Piece::Grant { actor, role, flag, list: None }] }
fn takes(actor: Tid, role: Role, list: &[Id]) -> Vec<Piece> { vec![Piece::Grant { actor, role, flag: false, list: Some(list.iter().copied().collect()) }] }
fn text() -> Vec<Piece> { vec![Piece::Content { needs: Write }] }

/// Mallory was a writer behind F, which writes T and may add others. Honest L1 replaces the write keys. Mallory, by the old write key,
/// makes L2 beside it, and signs with its key a text, a grant to a friend. Both are hidden. Then an admin's honest whole one, D, takes
/// L1. Whether text and grant count before D, after it, and `asked` D knew L1.
fn lower_rival(rules: Rules, named: bool) -> [(bool, bool); 2] {
    let mut s = S::new(2);
    let g = s.on(2, 20, 5, grant(F, Write, true));
    let l1 = s.next(20, &[11], &[FIRST], Keys(None, 12, 12));
    let l2 = s.next(30, &[11], &[FIRST], Keys(None, 13, 13));
    let t = s.on(F, 13, 31, text());
    let j = s.on(F, 13, 32, grant(3, Write, true));
    let d = s.next(50, &[10], if named { &[FIRST, 1] } else { &[FIRST] }, Keys(Some(14), 15, 15));
    assert_eq!(l1, 1);
    let mut v = view(rules);
    s.hear(&mut v, 6, &[g]); s.hear(&mut v, 21, &[l1]); s.hear(&mut v, 35, &[l2, t, j]);
    let was = (s.text(&v, t), s.up(&v, j));
    s.hear(&mut v, 51, &[d]);
    [was, (s.text(&v, t), s.up(&v, j))]
}
#[test]
fn a_hidden_lower_rival_stays_hidden_once_a_whole_one_comes() {
    let (no, yes) = ((false, false), (true, true));
    for named in [true, false] { assert_eq!(lower_rival(STUDY, named), [no, no]); }
    assert_eq!((lower_rival(NOW, true), lower_rival(NOW, false)), ([no, no], [no, yes]));
}

/// Ann and Ben replaced F's keys apart, A and B; Ann is out and hands A over to B; Ben goes on to B2 as Mallory, who held B's admin key,
/// is revoked. Mallory hands B over to A. The ends at who had A first and hears the rest, and at who is new.
fn void_hand(back: bool, mends: bool) -> [BTreeSet<Id>; 2] {
    let mut s = S::new(2);
    s.w.mends = mends;
    let a = s.next(20, &[10], &[FIRST], Keys(Some(100), 101, 101));
    let b = s.next(21, &[10], &[FIRST], Keys(Some(110), 111, 111));
    let b2 = s.next(30, &[110], &[b], Keys(Some(120), 121, 121));
    let h = s.next(40, &[100], &[a], Keys(Some(110), 111, 111));
    s.w.to.insert(h, b);
    let mut all = vec![b, b2, h];
    if back { let h2 = s.next(41, &[110], &[b], Keys(Some(100), 101, 101)); s.w.to.insert(h2, a); all.push(h2); }
    let (mut v, mut n) = (view(STUDY), view(STUDY));
    s.hear(&mut v, 22, &[a]);
    s.hear(&mut v, 45, &all);
    all.push(a);
    s.hear(&mut n, 46, &all);
    [s.ends(&v), s.ends(&n)]
}
#[test]
fn handing_back_undoes_a_handing_over() {
    // (0 is A, 2 is B2)
    assert_eq!(void_hand(false, false), [[2].into(), [2].into()]);
    assert_eq!(void_hand(true, false), [[0].into(), [0, 2].into()]);
    assert_eq!(void_hand(true, true), [[2].into(), [2].into()]);
}

/// Actor 3 has `role` on T by founder 2, let 4 in, wrote. It leaves twice, by two nodes apart, each naming all it did before. Forks at who
/// hears both at once, and at who had the first.
fn two_leaves(rules: Rules, role: Role, by_link: bool) -> [(usize, bool, bool); 2] {
    let mut s = S::new(2);
    let g = s.on(2, 20, 5, grant(3, role, role < Admin));
    let j1 = s.on(3, 30, 10, grant(4, Read, false));
    let j2 = s.on(3, 30, 10, grant(5, Read, false));
    let leave = |l: &[Id]| if rules.leaves { takes(3, Role::None, l) } else { grant(3, Role::None, false) };
    let (la, lb): (&[Id], &[Id]) = if by_link { (&[1], &[2]) } else { (&[1, 2], &[1, 2]) };
    let l1 = s.on(3, 30, 20, leave(la));
    let l2 = s.on(3, 30, 21, leave(lb));
    let (mut v, mut n) = (view(rules), view(rules));
    s.hear(&mut v, 22, &[g, j1, j2, l1]); s.hear(&mut v, 23, &[l2]);
    s.hear(&mut n, 23, &[g, j1, j2, l1, l2]);
    [&v, &n].map(|v| (s.forks(v), s.up(v, j1), s.up(v, j2)))
}
#[test]
fn two_leaves_of_one_actor() {
    for (role, by_link) in [(Admin, false), (Write, false), (Read, true)] {
        for rules in [NOW, STUDY] { assert_eq!(two_leaves(rules, role, by_link), [(0, true, true); 2]); }
    }
    // an admin's, of lists that differ: a fork for who comes new
    assert_eq!(two_leaves(STUDY, Admin, true).map(|x| x.0), [0, 1]);
}

/// F, an account, founded T, let in Ann (2) and left or was revoked... M (3), a node's own actor, minted T, let F in; F let in Ann; Ann revoked M;
/// F's keys were replaced, F left before that. M says, dated back, a word against the succession that names nothing. Ben (4) comes new, let
/// in by Ann. `ann`: she had said a word for F's grant.
fn silent(rules: Rules, mword: bool, ann: bool, mends: bool) -> (bool, bool, bool) {
    let mut s = S::new(3);
    s.w.mends = mends;
    let g = s.on(3, 30, 5, grant(F, Admin, false));
    let ga = s.on(F, 10, 6, grant(2, Admin, false));
    let gb = s.on(2, 20, 7, grant(4, Read, false));
    let r = s.on(2, 20, 8, takes(3, Role::None, &[g]));
    let l = s.on(F, 10, 9, if rules.leaves { takes(F, Role::None, &[ga]) } else { grant(F, Role::None, false) });
    let n = s.next(20, &[10], &[FIRST], Keys(Some(100), 101, 101));
    let mut ids = vec![g, ga, gb, r, l, n];
    if mword { ids.push(s.word(3, 30, 21, &[], &[n])); }
    if mword && rules == NOW { let t = s.on(3, 30, 21, text()); ids.push(s.word(3, 30, 22, &[t], &[n])); ids.push(t); }
    if ann { ids.push(s.word(2, 20, 25, &[ga, l], &[n])); }
    let mut v = view(rules);
    s.hear(&mut v, 30, &ids);
    let m = Model::new(&s.w, &v);
    (m.matters().contains(&T), s.up(&v, gb), s.up(&v, r))
}
#[test]
fn a_revoked_founder_ends_the_question() {
    // (asked, Ben let in, M revoked)
    let (asked, not) = ((true, false, false), (false, false, false));
    for rules in [NOW, STUDY] {
        assert_eq!(silent(rules, false, false, false), asked);
        assert_eq!(silent(rules, true, false, false), not);
    }
    assert_eq!((silent(NOW, true, true, false), silent(STUDY, true, true, false)), (not, asked));
    assert_eq!(silent(STUDY, true, false, true), asked);
}

/// As `two_leaves` for an admin, then founder 2 revokes that one again, naming what it let in and, with `end`, the first leave; or says a
/// word for the first leave against the second. The forks at one who takes all at once, and whether both let in stay.
fn after_two_leaves(revoke: bool, end: bool) -> (usize, bool, bool) {
    let mut s = S::new(2);
    let g = s.on(2, 20, 5, grant(3, Admin, false));
    let j1 = s.on(3, 30, 10, grant(4, Read, false));
    let j2 = s.on(3, 30, 10, grant(5, Read, false));
    let l1 = s.on(3, 30, 20, takes(3, Role::None, &[j1, j2]));
    let l2 = s.on(3, 30, 21, takes(3, Role::None, &[j1]));
    let x = if revoke { s.on(2, 20, 30, takes(3, Role::None, if end { &[1, 2, 3] } else { &[1, 2] })) } else { s.word(2, 20, 30, &[l1], &[l2]) };
    let mut v = view(STUDY);
    s.hear(&mut v, 40, &[g, j1, j2, l1, l2, x]);
    (s.forks(&v), s.up(&v, j1), s.up(&v, j2))
}
#[test]
fn what_ends_two_leaves() { for (revoke, end) in [(true, true), (true, false), (false, false)] { assert_eq!(after_two_leaves(revoke, end), (0, true, true)); } }

/// Mallory, once an admin behind F and out, makes R beside the honest S; Fay, who writes behind F and is in, makes a lower one on R. The
/// ends at one new behind F, who sees that Mallory is out; with `fay`, or without.
fn friend_who_writes(rules: Rules, fay: bool) -> BTreeSet<Id> {
    let mut s = S::new(2);
    let a = s.next(20, &[10], &[FIRST], Keys(Some(100), 101, 101));
    let r = s.next(21, &[10], &[FIRST], Keys(Some(110), 111, 111));
    let mut all = vec![a, r];
    if fay { all.push(s.next(22, &[111], &[r], Keys(None, 112, 112))); }
    let mut v = view(rules);
    v.out.insert(r);
    s.hear(&mut v, 30, &all);
    s.ends(&v)
}
#[test]
fn a_friend_who_writes_holds_up_a_rival_behind_f() { assert_eq!((friend_who_writes(STUDY, false), friend_who_writes(STUDY, true)), ([0].into(), [0, 2].into())); }

/// Lower and whole successions of F made one after another, each whole one naming the last lower one or (`unheard`) not. One who had the first
/// write key makes lower rivals and texts at any time after the first of these. How many runs end with a text of its own that counts.
fn random(seed: u64, unheard: bool) -> bool {
    let mut r = roles_model::Rng::thread(seed, 7);
    let mut s = S::new(F);
    let mut v = view(STUDY);
    let (mut base, mut admin, mut tip, mut write, mut k) = (FIRST, 10, FIRST, 11, 100);
    let (mut at, mut bad, mut made) = (20, vec![(FIRST, 11)], vec![]);
    for step in 0..3 + r.below(5) {
        at += 10;
        k += 3;
        if step == 0 || r.below(2) == 0 {
            let l = s.next(at, &[write], &[tip], Keys(None, k, k));
            (tip, write) = (l, k);
        } else {
            let of: &[Id] = if tip == base || unheard && r.below(2) == 0 { &[base] } else { &[base, tip] };
            let w = s.next(at, &[admin], of, Keys(Some(k), k + 1, k + 1));
            (base, admin, tip, write) = (w, k, w, k + 1);
        }
        let i = s.w.commits.len() - 1;
        s.hear(&mut v, at, &[i]);
        for _ in 0..r.below(4) {
            at += 1;
            let (x, key) = bad[r.below(bad.len())];
            k += 3;
            let ts = 15 + r.below(at as usize) as u64;
            let i = if r.below(2) == 0 { let i = s.next(ts, &[key], &[x], Keys(None, k, k)); bad.push((i, k)); i } else { let i = s.on(F, key, ts, text()); made.push(i); i };
            s.hear(&mut v, at, &[i]);
        }
    }
    made.iter().any(|&i| s.text(&v, i))
}
/// Mallory, out as a writer by L1, signs a text with the very key that L1 replaced; D, whole, does not know L1. Whether it counts at one who
/// had L1 first, before D and after; and whether Olga, who writes T and had it before she heard of L1, may say a word for it that stands at one new.
fn by_the_old_key(rules: Rules) -> (bool, bool, bool, bool) {
    let mut s = S::new(2);
    let g = s.on(2, 20, 5, [grant(F, Write, true), grant(5, Write, false)].concat());
    let l1 = s.next(20, &[11], &[FIRST], Keys(None, 12, 12));
    let t = s.on(F, 11, 31, text());
    let d = s.next(50, &[10], &[FIRST], Keys(Some(14), 15, 15));
    let w = s.word(5, 50, 51, &[t], &[d]);
    let (mut v, mut n, mut o) = (view(rules), view(rules), view(rules));
    s.hear(&mut v, 6, &[g]); s.hear(&mut v, 21, &[l1]); s.hear(&mut v, 35, &[t]);
    let was = s.text(&v, t);
    s.hear(&mut v, 52, &[d]);
    let is = s.text(&v, t);
    s.hear(&mut o, 35, &[g, t]); s.hear(&mut o, 52, &[d]);
    s.hear(&mut n, 60, &[g, l1, t, d, w]);
    (was, is, s.text(&o, t), s.text(&n, t))
}
#[test]
fn a_whole_one_that_knew_no_lower_one_brings_back_the_old_key() { for rules in [NOW, STUDY] { assert_eq!(by_the_old_key(rules), (false, true, true, true)); } }

/// One leave dated before what its list names; and who left (naming what it did) signs a second one dated back, by `same` list or an empty
/// one: forks, and whether who it let in stays, at one who had the honest one first and at one new.
fn leave_again(same: bool) -> [(usize, bool); 3] {
    let mut s = S::new(2);
    let g = s.on(2, 20, 5, grant(3, Admin, false));
    let j = s.on(3, 30, 10, grant(4, Admin, false));
    let l = s.on(3, 30, 20, takes(3, Role::None, &[j]));
    let back = s.on(3, 30, 8, takes(3, Role::None, if same { &[1] } else { &[] }));
    let (mut a, mut v, mut n) = (view(STUDY), view(STUDY), view(STUDY));
    s.hear(&mut a, 30, &[g, j, back]);
    s.hear(&mut v, 22, &[g, j, l]); s.hear(&mut v, 31, &[back]);
    s.hear(&mut n, 31, &[g, j, l, back]);
    [&a, &v, &n].map(|v| (s.forks(v), s.up(v, j)))
}
#[test]
fn a_second_leave_dated_back() {
    assert_eq!(leave_again(true), [(0, true); 3]);
    // (alone it is a leave as any; after the honest one nothing changes; who is new is asked)
    assert_eq!(leave_again(false), [(0, false), (0, true), (1, false)]);
}

#[test]
fn random_lower_rivals() { assert_eq!((0..300).filter(|&i| random(i, false)).count(), 0); }

/// Hugo (6) writes T by a grant of its own, no admin. F's text, had in time by Rita, who only reads, is of somebody who is gone. F's keys are
/// replaced; Hugo says a word against that which names nothing. Whether the text and F's grant to Dan count at Rita before and after.
fn a_word_for_nothing(rules: Rules, admin: bool, mends: bool) -> [(bool, bool); 2] {
    let mut s = S::new(2);
    s.w.mends = mends;
    let g = s.on(2, 20, 5, [grant(F, Admin, false), grant(6, if admin { Admin } else { Write }, false)].concat());
    let t = s.on(F, 11, 6, text());
    let dan = s.on(F, 10, 7, grant(7, Read, false));
    let n = s.next(20, &[10], &[FIRST], Keys(Some(100), 101, 101));
    let w = s.word(6, 60, 21, &[], &[n]);
    let mut v = view(rules);
    s.hear(&mut v, 8, &[g, t, dan]); s.hear(&mut v, 21, &[n]);
    let was = (s.text(&v, t), s.up(&v, dan));
    s.hear(&mut v, 30, &[w]);
    [was, (s.text(&v, t), s.up(&v, dan))]
}
#[test]
fn who_writes_answers_for_all_text() {
    let had = (true, true);
    assert_eq!(a_word_for_nothing(NOW, false, false), [had, had]);
    assert_eq!(a_word_for_nothing(STUDY, false, false), [had, (false, true)]);
    assert_eq!(a_word_for_nothing(STUDY, false, true), [had, had]);
    for mends in [false, true] { assert_eq!(a_word_for_nothing(STUDY, true, mends), [had, (false, false)]); }
}

/// Ann and Ben replace F's keys apart, A and B. Ann, by A, lets Dan in and writes; who had A first counts both. Ann then leaves F's thing for
/// good. Ben's D replaces both and puts A out. Whether both still count at who had A first; and with a word of Olga's, an admin of T, who had
/// both in time.
fn retired(puts: bool, word: bool) -> (bool, bool) {
    let mut s = S::new(2);
    let g = s.on(2, 20, 5, grant(F, Admin, false));
    let a = s.next(20, &[10], &[FIRST], Keys(Some(100), 101, 101));
    let b = s.next(21, &[10], &[FIRST], Keys(Some(110), 111, 111));
    let dan = s.on(F, 100, 25, grant(7, Read, false));
    let t = s.on(F, 101, 26, text());
    let d = s.next(60, &[100, 110], &[a, b], Keys(Some(120), 121, 121));
    if puts { s.w.puts.insert(d, [a].into()); }
    let w = s.word(2, 20, 62, &[dan, t], &[b, d]);
    let mut v = view(STUDY);
    s.hear(&mut v, 20, &[g]); s.hear(&mut v, 21, &[a]); s.hear(&mut v, 27, &[dan, t]); s.hear(&mut v, 30, &[b]); s.hear(&mut v, 61, &[d]);
    if word { s.hear(&mut v, 63, &[w]); }
    (s.up(&v, dan), s.text(&v, t))
}
#[test]
fn what_one_since_out_did_on_a_line_put_out() { assert_eq!([retired(false, false), retired(true, false), retired(true, true)], [(true, true), (false, false), (true, true)]); }

/// A read-alone one is a lower one with the same write key: Mallory, out as a writer, makes R by the old write key; L1 is the honest lower one.
/// The ends at who had R first (taken here as the lower kind that the text leaves open), and whether what the old write key signs counts.
fn read_alone() -> (BTreeSet<Id>, bool) {
    let mut s = S::new(2);
    let g = s.on(2, 20, 5, grant(F, Write, false));
    let r = s.next(20, &[11], &[FIRST], Keys(None, 11, 90));
    let l1 = s.next(20, &[11], &[FIRST], Keys(None, 12, 12));
    let t = s.on(F, 11, 40, text());
    let mut v = view(STUDY);
    s.hear(&mut v, 6, &[g]); s.hear(&mut v, 21, &[r]); s.hear(&mut v, 22, &[l1]); s.hear(&mut v, 41, &[t]);
    (s.ends(&v), s.text(&v, t))
}
#[test]
fn a_read_alone_one_beside_a_lower_one() { assert_eq!(read_alone(), ([1].into(), true)); }

/// An admin lowered Zed from write to read. Lena, who may add others up to write, grants Zed write. What Zed may.
fn raised(rules: Rules) -> bool {
    let mut s = S::new(2);
    let g = s.on(2, 20, 5, [grant(8, Write, true), grant(9, Write, false)].concat());
    let l = s.on(2, 20, 10, takes(9, Read, &[]));
    let z = s.on(8, 80, 20, grant(9, Write, false));
    let t = s.on(9, 90, 30, text());
    let mut v = view(rules);
    s.hear(&mut v, 31, &[g, l, z, t]);
    s.text(&v, t)
}
#[test]
fn one_lowered_is_raised_by_who_may_add() { assert_eq!((raised(NOW), raised(STUDY)), (false, true)); }

/// Mallory (3), an admin, let Ann in and left, naming that. It then signs a leave dated before, with an empty list, and shows it first to Olga
/// (2), an admin who was away: she goes by that one and vouches for it against the honest one. Whether Ann is in at who had the honest one
/// first, and at one new; and the forks.
fn vouched_leave(vouch: bool) -> [(usize, bool); 2] {
    let mut s = S::new(2);
    let g = s.on(2, 20, 5, grant(3, Admin, false));
    let j = s.on(3, 30, 10, grant(4, Admin, false));
    let l = s.on(3, 30, 20, takes(3, Role::None, &[j]));
    let back = s.on(3, 30, 15, takes(3, Role::None, &[]));
    let w = s.word(2, 20, 40, &[back], &[l]);
    let (mut v, mut n) = (view(STUDY), view(STUDY));
    s.hear(&mut v, 22, &[g, j, l]); s.hear(&mut v, 41, &[back]); if vouch { s.hear(&mut v, 42, &[w]); }
    s.hear(&mut n, 50, if vouch { &[0, 1, 2, 3, 4] } else { &[0, 1, 2, 3] });
    [&v, &n].map(|v| (s.forks(v), s.up(v, j)))
}
#[test]
fn a_vouch_for_a_leave_dated_back() {
    assert_eq!(vouched_leave(false), [(0, true), (1, false)]);
    // (so nobody may say it who had that leave after the honest one's date: spec/validity.md §1.8, In time)
    assert_eq!(vouched_leave(true), [(0, false); 2]);
}