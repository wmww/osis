//! Stories that break the rules of notes/studies/whose-commit.md as written, each beside the mend that stops it (Attacked, there).
use whose_model::{Role::*, *};
const F: Actor = 1;
const O: Actor = 2;
const R: Actor = 3;
const M: Actor = 4;
const D: Actor = 5;
struct S(World);
impl S {
    fn new(mint: Actor, mend: Mend) -> S { S(World { mint, mend, ..World::default() }) }
    fn add(&mut self, c: Commit, knows: &[Id]) -> Id { self.0.commits.push(Commit { knows: set(knows), ..c }); self.0.commits.len() - 1 }
    fn on(&mut self, author: Actor, s: Id, ts: u64, kind: Kind) -> Id { self.add(Commit::new(author, s, ts, kind), &[]) }
    /// Signed with a write key.
    fn low(&mut self, author: Actor, s: Id, ts: u64, kind: Kind) -> Id { self.add(Commit { low: true, ..Commit::new(author, s, ts, kind) }, &[]) }
    /// An answer to `s` by its author, which went by what `s` came of.
    fn answer(&mut self, s: Id, ts: u64, names: &[Id]) -> Id { let a = self.0.commits[s].author; self.add(Commit::new(a, s, ts, Kind::Vouch(set(names), Some(s))), &[s]) }
    fn hears(&self, steps: &[&[Id]]) -> View {
        let mut v = View::default();
        for (i, l) in steps.iter().enumerate() { self.0.hear(&mut v, 5 * i as u64 + 11, l); }
        v
    }
    fn role(&self, v: &View, a: Actor) -> Role { self.0.role(v, &self.0.read(v), a) }
    fn counts(&self, v: &View, c: Id) -> bool { self.0.read(v).up(Node::Counts(c)) }
    fn shown(&self, v: &View) -> bool { let r = self.0.read(v); !r.open().is_empty() || !r.decided().is_empty() }
}
fn set(l: &[Id]) -> Set { l.iter().copied().collect() }
fn next(l: &[Id]) -> Kind { Kind::Next(set(l)) }
fn out(a: Actor, l: &[Id]) -> Kind { Kind::Lower(a, None, set(l)) }
const NO: Mend = Mend { heard: false, soon: false, close: false, same: false, each: false, sure: false };

/// Ben puts Cat out of F, replaces F's keys (`b`) and answers. Cat, by the old keys, lets D in, where Ann has not heard; Ann replaces the keys
/// too (`a`), as Cat can make her node do by leaving, and answers by what she had. Hers is the latest, so she joins both, and names again what she kept.
/// Whether D is in, and a fork shown, at Olga who heard Ben first, and at who comes new.
fn two_answers(mend: Mend) -> [(bool, bool); 2] {
    let mut s = S::new(O, mend);
    let g = s.on(O, FIRST, 5, Kind::Give(F, Admin));
    let b = s.on(F, FIRST, 20, next(&[FIRST]));
    let lb = s.answer(b, 21, &[]);
    let c = s.on(F, FIRST, 22, Kind::Give(D, Admin));
    let a = s.on(F, FIRST, 30, next(&[FIRST]));
    let la = s.answer(a, 31, &[c]);
    let j = s.on(F, a, 40, next(&[a, b]));
    let mut ann = View { mine: Some(F), ..View::default() };
    for (i, l) in [&[g][..], &[c], &[a, la], &[b, lb], &[j]].iter().enumerate() { s.0.hear(&mut ann, 15 + 5 * i as u64, l); }
    // (she reads Ben's answer as F's, as he is in)
    if mend.heard { ann.own.insert(lb); }
    let keeps: Vec<Id> = if s.counts(&ann, c) { vec![c] } else { vec![] };
    let lj = s.answer(j, 41, &keeps);
    [s.hears(&[&[g], &[b, lb], &[c, a, la], &[j, lj]]), s.hears(&[&[g, b, lb, c, a, la, j, lj]])].map(|v| (s.role(&v, D) == Admin, s.shown(&v)))
}
#[test]
fn who_is_out_lets_a_friend_in_by_a_change_of_keys_of_one_unaware() {
    assert_eq!(two_answers(NO), [(true, false); 2]);
    assert_eq!(two_answers(Mend { heard: true, ..NO }), [(false, false); 2]);
}

/// Ann and Ben replaced F's keys apart and both answered, and who would join them is gone for good. Who comes new: whether there is a fork on T, and
/// whether what both named counts.
fn never_joined(mend: Mend) -> (bool, bool) {
    let mut s = S::new(O, mend);
    let g = s.on(O, FIRST, 5, Kind::Give(F, Admin));
    let c = s.on(F, FIRST, 6, Kind::Give(R, Write));
    let (a, b) = (s.on(F, FIRST, 20, next(&[FIRST])), s.on(F, FIRST, 20, next(&[FIRST])));
    let (la, lb) = (s.answer(a, 21, &[c]), s.answer(b, 21, &[c]));
    let v = s.hears(&[&[g, c, a, b, la, lb]]);
    (s.shown(&v), s.role(&v, R) == Write)
}
#[test]
fn two_honest_answers_end_each_other() {
    assert_eq!(never_joined(NO).0, true);
    assert_eq!(never_joined(Mend { heard: true, ..NO }), (false, true));
}

/// Ann's and Ben's ends are not joined. Ben lets Rita in, and Olga goes by Ann's. With a key of each end it counts there.
#[test]
fn work_by_one_end_is_nothing_where_the_other_came_first() {
    let mut s = S::new(O, NO);
    let g = s.on(O, FIRST, 5, Kind::Give(F, Admin));
    let (a, b) = (s.on(F, FIRST, 20, next(&[FIRST])), s.on(F, FIRST, 20, next(&[FIRST])));
    for both in [false, true] {
        let c = s.on(F, b, 30, Kind::Give(R, Write));
        if both { s.0.commits[c].more = set(&[a]); }
        assert_eq!(s.role(&s.hears(&[&[g], &[a], &[b], &[c]]), R) == Write, both);
    }
}

/// F has write with may-grant and lets Rita in. F's keys are replaced, and the answer names that. Whether Rita is in, at who had it and at who
/// heard of the new keys first.
fn may_grant(mend: Mend) -> [bool; 2] {
    let mut s = S::new(O, mend);
    let g = s.on(O, FIRST, 5, Kind::May(F, Write));
    let c = s.on(F, FIRST, 6, Kind::Give(R, Write));
    let n = s.on(F, FIRST, 20, next(&[FIRST]));
    let l = s.answer(n, 21, &[c]);
    [s.hears(&[&[g, c], &[n, l]]), s.hears(&[&[g], &[n], &[c, l]])].map(|v| s.role(&v, R) == Write)
}
#[test]
fn who_may_grant_cannot_name_its_own_grants() {
    assert_eq!(may_grant(NO), [true, false]);
    assert_eq!(may_grant(Mend { same: true, ..NO }), [true, true]);
}

/// Cat has only write behind F, an admin of T, and the old admin key from before it was lowered. It makes up a grant by that key, and names it by
/// F's new write key. Whether D is an admin.
fn by_write_key(mend: Mend) -> bool {
    let mut s = S::new(O, mend);
    let g = s.on(O, FIRST, 5, Kind::Give(F, Admin));
    let n = s.on(F, FIRST, 20, next(&[FIRST]));
    let l = s.answer(n, 21, &[]);
    let c = s.on(F, FIRST, 6, Kind::Give(D, Admin));
    let w = s.low(F, n, 22, Kind::Vouch(set(&[c]), Option::None));
    s.role(&s.hears(&[&[g], &[n, l], &[c, w]]), D) == Admin
}
#[test]
fn a_write_key_names_what_takes_the_admin_key() {
    assert!(by_write_key(NO) && !by_write_key(Mend { same: true, ..NO }));
}

/// F leaves T. Its keys are replaced later, for another reason, and nobody behind it answers, as it has no role there. Rita hears of the keys
/// before the leave. Whether F is out, at who had the leave in time and at Rita; `closed`: an admin lowered F after it left.
fn leaves(closed: bool) -> [bool; 2] {
    let mut s = S::new(O, NO);
    let g = s.on(O, FIRST, 5, Kind::Give(F, Admin));
    let t = s.on(F, FIRST, 10, out(F, &[]));
    let c = if closed { vec![s.on(O, FIRST, 11, out(F, &[t]))] } else { vec![] };
    let n = s.on(F, FIRST, 20, next(&[FIRST]));
    let rest: Vec<Id> = [t].into_iter().chain(c).collect();
    [s.hears(&[&[g], &rest, &[n]]), s.hears(&[&[g], &[n], &rest])].map(|v| s.role(&v, F) == None)
}
#[test]
fn a_leave_is_undone_by_the_next_change_of_keys() {
    assert_eq!(leaves(false), [true, false]);
    assert_eq!(leaves(true), [true, true]);
}

/// Ann leaves T as F, and Ben, apart, replaces F's keys and answers, not naming that. Who had the leave first: whether F is out, and a fork
/// shown. Who had the answer first: the same.
#[test]
fn a_leave_beside_an_answer_parts_honest_people() {
    let mut s = S::new(O, NO);
    let g = s.on(O, FIRST, 5, Kind::Give(F, Admin));
    let t = s.on(F, FIRST, 10, out(F, &[]));
    let n = s.on(F, FIRST, 12, next(&[FIRST]));
    let l = s.answer(n, 13, &[]);
    let at = |steps: &[&[Id]]| { let v = s.hears(steps); (s.role(&v, F) == None, s.shown(&v)) };
    assert_eq!([at(&[&[g], &[t], &[n, l]]), at(&[&[g], &[n, l], &[t]])], [(true, true), (false, false)]);
}

/// Who held F's keys once, and is out, has F leave, dated back, and shows that to somebody new. F has `role` on T. Whether F is out there though it
/// has answered. (The answer has the role that a leave takes: any.)
#[test]
fn a_made_up_leave_is_ended_by_an_answer_that_any_role_may_give() {
    for role in [Read, Write, Admin] {
        let mut s = S::new(O, NO);
        let g = s.on(O, FIRST, 5, Kind::Give(F, role));
        let n = s.on(F, FIRST, 20, next(&[FIRST]));
        let t = s.on(F, FIRST, 6, out(F, &[]));
        let l = s.answer(n, 21, &[]);
        assert_eq!([s.hears(&[&[g, n, t]]), s.hears(&[&[g, n, t, l]])].map(|v| s.role(&v, F)), [None, role]);
    }
}

/// Nobody behind F has answered yet. Mallory, out, lets D in by F's old keys, and D, by its own, lets M in. Who comes new has both. Whether it seals
/// T's key to D and to M.
fn deep(mend: Mend) -> [bool; 2] {
    let mut s = S::new(O, mend);
    let g = s.on(O, FIRST, 5, Kind::Give(F, Admin));
    let n = s.on(F, FIRST, 20, next(&[FIRST]));
    let c = s.on(F, FIRST, 6, Kind::Give(D, Admin));
    let e = s.on(D, FIRST, 7, Kind::Give(M, Read));
    let v = s.hears(&[&[g, n, c, e]]);
    [D, M].map(|a| s.0.seals(&v, a))
}
/// The same by a rival of F's new keys, which for who comes new is an end as any, and no replaced key.
fn rival(mend: Mend) -> bool {
    let mut s = S::new(O, mend);
    let g = s.on(O, FIRST, 5, Kind::Give(F, Admin));
    let n = s.on(F, FIRST, 20, next(&[FIRST]));
    let z = s.on(F, FIRST, 20, next(&[FIRST]));
    let c = s.on(F, z, 21, Kind::Give(D, Read));
    s.0.seals(&s.hears(&[&[g, n, z, c]]), D)
}
#[test]
fn a_key_is_sealed_to_who_is_let_in_at_second_hand() {
    assert_eq!((deep(NO), rival(NO)), ([false, true], true));
    let sure = Mend { sure: true, ..NO };
    assert_eq!((deep(sure), rival(sure)), ([false, false], false));
}

/// Ben, still in but not having heard of F's new keys, revokes Mallory by the old ones. Everybody has that and nobody counts it, so goes on sealing
/// keys to Mallory, until somebody behind F names it.
#[test]
fn a_revoke_by_one_who_had_not_heard_waits_for_somebody_behind_its_author() {
    let mut s = S::new(O, NO);
    let (g, m) = (s.on(O, FIRST, 5, Kind::Give(F, Admin)), s.on(O, FIRST, 5, Kind::Give(M, Read)));
    let n = s.on(F, FIRST, 20, next(&[FIRST]));
    let l = s.answer(n, 21, &[]);
    let r = s.on(F, FIRST, 30, out(M, &[]));
    let w = s.on(F, n, 31, Kind::Vouch(set(&[r]), Option::None));
    let v = [s.hears(&[&[g, m], &[n, l], &[r]]), s.hears(&[&[g, m], &[n, l], &[r], &[w]])];
    assert_eq!(v.map(|v| s.0.seals(&v, M)), [true, false]);
}

/// Ben, who writes behind F, puts Cat out of writing: a write succession `w`. Ann, not having heard, makes an admin one `n`, a rival. Ben wrote
/// `x` by w, Cat `y` by the first write key, which reached Ann before she changed the keys. Every order in which Rita may hear it all: what
/// counts at the end.
#[test]
fn a_write_succession_beside_an_admin_one() {
    for named in [false, true] {
        let mut s = S::new(O, NO);
        let g = s.on(O, FIRST, 5, Kind::Give(F, Write));
        let w = s.low(F, FIRST, 10, Kind::Write(FIRST));
        let lw = s.0.commits.len();
        let mut c = Commit::new(F, w, 11, Kind::Vouch(set(&[]), Some(w)));
        c.low = true;
        s.add(c, &[w]);
        let x = s.low(F, w, 12, Kind::Text);
        let y = s.low(F, FIRST, 13, Kind::Text);
        let n = s.on(F, FIRST, 20, next(&[FIRST]));
        // (Ann names what she had, and x once it comes, as Ben is in)
        let l = s.answer(n, 21, &if named { vec![y, x] } else { vec![y] });
        let ids = [g, w, lw, x, y, n, l];
        let mut r = Rng::thread(0, 1);
        for _ in 0..500 {
            let steps: Vec<[Id; 1]> = r.perm(ids.len()).into_iter().map(|i| [ids[i]]).collect();
            let steps: Vec<&[Id]> = std::iter::once(&[][..]).chain(steps.iter().map(|x| &x[..])).collect();
            let v = s.hears(&steps);
            assert_eq!((s.counts(&v, x), s.counts(&v, y)), (named, true));
        }
    }
}
