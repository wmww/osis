//! Stories, each by the rules and, where one is there for it, with that one left out. Those of notes/studies/whose-commit.md's attack among them.
use whose_model::{Role::*, *};
const F: Actor = 1;
const O: Actor = 2;
const R: Actor = 3;
const M: Actor = 4;
const D: Actor = 5;
const ON: Off = Off { falls: false, counts: false, local: false, takings: false, answers: false, ahead: false, heard: false, level: false, own: false, guest: false, trust: false, first: false, each: false, late: false, dates: false, relay: false, due: false };
struct S(World);
impl S {
    fn new(mint: Actor, off: Off) -> S { S(World { mint, off, ..World::default() }) }
    /// What it is against, and a grant's basis, is all before it, unless told.
    fn add(&mut self, c: Commit) -> Id {
        let w = &mut self.0;
        let i = w.commits.len();
        let knows = (0..i).filter(|&x| w.is_next(x) || matches!(w.commits[x].kind, Kind::Lower(..))).collect();
        w.basis.insert(i, (0..i).filter(|&x| w.is_act(x) && !w.is_next(x)).collect());
        w.commits.push(Commit { knows, ..c });
        i
    }
    fn on(&mut self, author: Actor, set: Id, ts: u64, kind: Kind) -> Id { self.add(Commit::new(author, set, ts, kind)) }
    /// Signed with a write key.
    fn low(&mut self, author: Actor, set: Id, ts: u64, kind: Kind) -> Id { self.add(Commit { low: true, ..Commit::new(author, set, ts, kind) }) }
    fn answer(&mut self, by: Actor, set: Id, s: Id, ts: u64, names: &[Id]) -> Id { self.on(by, set, ts, Kind::Vouch(ids(names), Some(s))) }
    fn word(&mut self, by: Actor, set: Id, ts: u64, names: &[Id]) -> Id { self.on(by, set, ts, Kind::Vouch(ids(names), Option::None)) }
    /// Each batch in turn, at a node that acts as `me`.
    fn hears(&self, me: Option<Actor>, steps: &[&[Id]]) -> View {
        let mut v = View { me, ..View::default() };
        for (i, l) in steps.iter().enumerate() { self.0.hear(&mut v, 5 * i as u64 + 11, l); }
        if !self.0.off.local { assert_eq!(v.strays, 0); }
        v
    }
    fn role(&self, v: &View, a: Actor) -> Role { self.0.role(v, &self.0.read(v), a) }
    fn counts(&self, v: &View, c: Id) -> bool { self.0.read(v).up(Node::Counts(c)) }
    /// Nothing is in question, a side is shown, or its user is asked.
    fn fork(&self, v: &View) -> char { if !self.0.read(v).open().is_empty() { 'a' } else if self.0.shown(v) { 's' } else { '-' } }
}
fn ids(l: &[Id]) -> Set { l.iter().copied().collect() }
fn next(l: &[Id]) -> Kind { Kind::Next(ids(l)) }
fn out(a: Actor, l: &[Id]) -> Kind { Kind::Lower(a, None, ids(l)) }
const NEW: Option<Actor> = Option::None;

/// Mallory (M) minted T; F, or Olga let in by F, revoked her. F's keys are replaced; who had that hears of it with Mallory's revokes of both, and
/// then of F's answer. Whether Mallory is out, and the fork, before the answer and after.
fn gap(by_olga: bool, off: Off) -> [(bool, char); 2] {
    let mut s = S::new(M, off);
    let g = s.on(M, FIRST, 5, Kind::Give(F, Admin));
    let o = s.on(if by_olga { F } else { M }, FIRST, 6, Kind::Give(O, Admin));
    let r = s.on(if by_olga { O } else { F }, FIRST, 10, out(M, &[g, o]));
    let n = s.on(F, FIRST, 20, next(&[FIRST]));
    let l = s.answer(F, n, n, 21, &[if by_olga { o } else { r }]);
    let (x, y) = (s.on(M, FIRST, 22, out(F, &[])), s.on(M, FIRST, 22, out(O, &[])));
    let all: [&[Id]; 3] = [&[g, o, r], &[n, x, y], &[l]];
    [2, 3].map(|k| { let v = s.hears(NEW, &all[..k]); (s.role(&v, M) == None && s.role(&v, O) == Admin, s.fork(&v)) })
}
#[test]
fn a_revoke_outlives_the_keys_that_signed_it() {
    for by_olga in [false, true] {
        assert_eq!(gap(by_olga, ON), [(true, 's'); 2]);
        assert!(!gap(by_olga, Off { falls: true, ..ON })[1].0);
    }
    assert!(!gap(true, Off { takings: true, ..ON })[1].0);
}

/// Mallory, out from behind F, lets D in as F by the old keys. Nobody has spoken; or F has answered; or Olga, an admin, who did not have it in time.
/// Whether D is in, and the fork: at who had that before the new keys; who heard of these first; who gets all at once; and that one, let in by Olga.
fn made_up(answer: u8, off: Off) -> [(bool, char); 4] {
    let mut s = S::new(O, off);
    let g = s.on(O, FIRST, 5, Kind::Give(F, Admin));
    let d = s.on(O, FIRST, 6, Kind::Give(R, Write));
    let n = s.on(F, FIRST, 20, next(&[FIRST]));
    let c = s.on(F, FIRST, 7, Kind::Give(D, Admin));
    let l = match answer { 1 => vec![s.answer(F, n, n, 21, &[])], 2 => vec![s.answer(O, FIRST, n, 21, &[])], _ => vec![] };
    let all: Vec<Id> = [g, d, n, c].into_iter().chain(l.iter().copied()).collect();
    [s.hears(NEW, &[&[g, d, c], &[n], &l]), s.hears(NEW, &[&[g, d], &[n], &[c], &l]), s.hears(NEW, &[&all]), s.hears(Some(R), &[&all])].map(|v| (s.role(&v, D) == Admin, s.fork(&v)))
}
#[test]
fn what_old_keys_make_up_is_a_fork_until_somebody_speaks() {
    assert_eq!(made_up(0, ON), [(true, 's'), (false, 's'), (false, 'a'), (false, 's')]);
    for answer in [1, 2] { assert_eq!(made_up(answer, ON), [(false, '-'); 4]); }
    assert_eq!(made_up(1, Off { answers: true, ..ON })[0], (true, 's'));
    assert_eq!(made_up(0, Off { counts: true, ..ON })[1], (true, '-'));
    assert_eq!(made_up(0, Off { guest: true, ..ON })[3], (false, 'a'));
    // the same commits, read otherwise, and nothing shown
    assert_eq!(made_up(0, Off { local: true, ..ON }).map(|x| x.0), [true, false, false, false]);
}

/// The founder left long ago, and has replaced its keys since. Who comes new, let in by F, whom it had let in; `old`: who has the founder's old
/// keys lets Rita in too. Whether F is an admin, and the fork.
fn founder(old: bool, off: Off) -> (bool, char) {
    let mut s = S::new(M, off);
    let g = s.on(M, FIRST, 5, Kind::Give(F, Admin));
    let r = s.on(F, FIRST, 10, out(M, &[g]));
    let d = s.on(F, FIRST, 12, Kind::Give(R, Write));
    let n = s.on(M, FIRST, 30, next(&[FIRST]));
    let mut all = vec![g, r, d, n];
    if old { let c = s.on(M, FIRST, 6, Kind::Give(R, Write)); s.0.basis.insert(c, Set::new()); all.push(c); }
    let v = s.hears(Some(R), &[&all]);
    (s.role(&v, F) == Admin, s.fork(&v))
}
#[test]
fn a_founder_long_gone_asks_nobody_anything() {
    assert_eq!(founder(false, ON), (true, 's'));
    assert_eq!(founder(false, Off { guest: true, ..ON }).1, 'a');
    assert_eq!(founder(true, ON).1, 'a');
}

/// Ben revoked Mallory, and Ann had not heard. `keys`: Ben did it as F, and Ann, behind F too, replaces F's keys and answers; else Ben is an admin in
/// his own name (F), and Ann (D) revokes him. Mallory then revokes Ann and Olga, and Olga, who had Ben's revoke in time, vouches last.
fn unaware(keys: bool) -> [Role; 3] {
    let mut s = S::new(M, ON);
    let g = s.on(M, FIRST, 5, Kind::Give(F, Admin));
    let o = s.on(M, FIRST, 6, Kind::Give(O, Admin));
    let c = s.on(M, FIRST, 7, Kind::Give(D, Admin));
    let r = s.on(F, FIRST, 10, out(M, &[g, o, c]));
    let first = if keys { let n = s.on(F, FIRST, 20, next(&[FIRST])); vec![n, s.answer(F, n, n, 21, &[])] } else { vec![s.on(D, FIRST, 20, out(F, &[]))] };
    let (x, y) = (s.on(M, FIRST, 22, out(if keys { F } else { D }, &[])), s.on(M, FIRST, 22, out(O, &[])));
    let w = s.word(O, FIRST, 23, &[r]);
    let all: [&[Id]; 4] = [&[g, o, c, r], &first, &[x, y], &[w]];
    [2, 3, 4].map(|k| s.role(&s.hears(NEW, &all[..k]), M))
}
#[test]
fn an_answer_by_one_unaware_loses_what_a_revoke_by_one_unaware_loses() { for keys in [true, false] { assert_eq!(unaware(keys), [Admin; 3], "{keys}"); } }

/// Mallory, an admin in her own name and behind F, signs `kind` as F and keeps it. Once F's keys are replaced she vouches for it by name; Olga
/// revokes her, naming all she had of her. Then it is shown. Whether it counts, at who was there and who is new.
fn ahead(kind: Kind, off: Off) -> [bool; 2] {
    let mut s = S::new(O, off);
    let g = s.on(O, FIRST, 5, Kind::Give(M, Admin));
    let f = s.on(O, FIRST, 5, Kind::Give(F, Admin));
    let c = s.on(F, FIRST, 6, kind);
    let n = s.on(F, FIRST, 7, next(&[FIRST]));
    let l = s.answer(F, n, n, 7, &[]);
    let w = s.word(M, FIRST, 8, &[c]);
    let has = s.hears(NEW, &[&[g, f], &[n, l], &[w]]).held.contains_key(&w);
    let r = s.on(O, FIRST, 20, out(M, &if has { vec![w] } else { vec![] }));
    [s.hears(NEW, &[&[g, f], &[n, l], &[w], &[r], &[c]]), s.hears(NEW, &[&[g, f, n, l, w, r, c]])].map(|v| s.counts(&v, c))
}
#[test]
fn nothing_named_ahead_counts_but_a_text() {
    for k in [Kind::Give(D, Admin), out(F, &[]), Kind::Purge] {
        assert_eq!(ahead(k.clone(), ON), [false; 2]);
        assert_eq!(ahead(k, Off { ahead: true, ..ON }), [true; 2]);
    }
    assert_eq!(ahead(Kind::Text, ON), [true; 2]);
}

/// Ben puts Cat out of F, replaces F's keys (b) and answers. Cat, by the old keys, lets D in, where Ann has not heard; Ann replaces the keys
/// too (a) and answers by what she had. She joins both, and names what she reads. Whether D is in, at Olga who heard Ben first, and at who comes new.
fn two_answers(off: Off) -> [bool; 2] {
    let mut s = S::new(O, off);
    let g = s.on(O, FIRST, 5, Kind::Give(F, Admin));
    let b = s.on(F, FIRST, 20, next(&[FIRST]));
    let lb = s.answer(F, b, b, 21, &[]);
    let c = s.on(F, FIRST, 22, Kind::Give(D, Admin));
    let a = s.on(F, FIRST, 30, next(&[FIRST]));
    let la = s.answer(F, a, a, 31, &[c]);
    for l in [a, la] { s.0.commits[l].knows = ids(&[a]); }
    let j = s.on(F, a, 40, next(&[a, b]));
    let lj = s.answer(F, j, j, 41, &[la, lb]);
    [s.hears(NEW, &[&[g], &[b, lb], &[c, a, la], &[j, lj]]), s.hears(NEW, &[&[g, b, lb, c, a, la, j, lj]])].map(|v| s.role(&v, D) == Admin)
}
#[test]
fn a_name_says_nothing_of_a_change_its_writer_had_not_heard_of() {
    assert_eq!(two_answers(ON), [false; 2]);
    assert_eq!(two_answers(Off { heard: true, ..ON }), [true; 2]);
}

/// Ann and Ben replaced F's keys apart and both answered, and who would join them is gone for good. Who comes new: whether what both named counts.
/// And Ben's work after that, at Olga, who goes by Ann's: signed with a key of his end, or of both.
#[test]
fn two_honest_answers_do_not_end_each_other() {
    let mut s = S::new(O, ON);
    let g = s.on(O, FIRST, 5, Kind::Give(F, Admin));
    let c = s.on(F, FIRST, 6, Kind::Give(R, Write));
    let (a, b) = (s.on(F, FIRST, 20, next(&[FIRST])), s.on(F, FIRST, 20, next(&[FIRST])));
    let (la, lb) = (s.answer(F, a, a, 21, &[c]), s.answer(F, b, b, 21, &[c]));
    s.0.commits[la].knows = ids(&[a]);
    s.0.commits[lb].knows = ids(&[b]);
    let v = s.hears(Some(R), &[&[g, c, a, b, la, lb]]);
    assert_eq!(s.role(&v, R), Write);
    for both in [false, true] {
        let c = s.on(F, b, 30, Kind::Give(M, Write));
        if both { s.0.commits[c].more = ids(&[a]); }
        assert_eq!(s.role(&s.hears(NEW, &[&[g], &[a], &[b], &[c]]), M) == Write, both);
    }
}

/// F may add others, and lets Rita in. F's keys are replaced, and the answer names that. Whether Rita is in, at who had it and at who heard of
/// the new keys first.
#[test]
fn who_may_grant_names_its_own_grants() {
    let of = |off: Off| {
        let mut s = S::new(O, off);
        let g = s.on(O, FIRST, 5, Kind::May(F, Write));
        let c = s.on(F, FIRST, 6, Kind::Give(R, Write));
        let n = s.on(F, FIRST, 20, next(&[FIRST]));
        let l = s.answer(F, n, n, 21, &[c]);
        [s.hears(NEW, &[&[g, c], &[n, l]]), s.hears(NEW, &[&[g], &[n], &[c, l]])].map(|v| s.role(&v, R) == Write)
    };
    assert_eq!(of(ON), [true; 2]);
    assert_eq!(of(Off { level: true, own: true, ..ON }), [true, false]);
}

/// Cat has only write behind F, an admin of T, and the old admin key from before it was lowered. It makes up a grant by that, and names it by F's
/// new write key. Whether D is an admin.
#[test]
fn a_write_key_names_nothing_that_takes_the_admin_key() {
    let of = |off: Off| {
        let mut s = S::new(O, off);
        let g = s.on(O, FIRST, 5, Kind::Give(F, Admin));
        let n = s.on(F, FIRST, 20, next(&[FIRST]));
        let l = s.answer(F, n, n, 21, &[]);
        let c = s.on(F, FIRST, 6, Kind::Give(D, Admin));
        let w = s.low(F, n, 22, Kind::Vouch(ids(&[c]), Option::None));
        s.role(&s.hears(NEW, &[&[g], &[n, l], &[c, w]]), D) == Admin
    };
    assert!(!of(ON) && of(Off { level: true, ..ON }));
}

/// F leaves T, and its keys are replaced later. Rita hears of these before the leave. Whether F is out, and the fork, at who had the leave in time and
/// at Rita; then with Olga's name for it, who is an admin and had it in time.
#[test]
fn a_leave_holds_by_an_admins_name() {
    let mut s = S::new(O, ON);
    let g = s.on(O, FIRST, 5, Kind::Give(F, Admin));
    let t = s.on(F, FIRST, 10, out(F, &[]));
    let n = s.on(F, FIRST, 20, next(&[FIRST]));
    let w = s.word(O, FIRST, 21, &[t]);
    let at = |steps: &[&[Id]]| { let v = s.hears(NEW, steps); (s.role(&v, F) == None, s.fork(&v)) };
    assert_eq!([at(&[&[g], &[t], &[n]]), at(&[&[g], &[n], &[t]])], [(true, 's'), (false, 's')]);
    assert_eq!([at(&[&[g], &[t], &[n], &[w]]), at(&[&[g], &[n], &[t], &[w]])], [(true, '-'); 2]);
}

/// Who held F's keys once has F leave, dated back. F has `role` on T. Whether it is out at who comes new, though it has answered.
#[test]
fn a_made_up_leave_is_ended_by_an_answer_that_any_role_may_give() {
    for role in [Read, Write, Admin] {
        let mut s = S::new(O, ON);
        let g = s.on(O, FIRST, 5, Kind::Give(F, role));
        let n = s.on(F, FIRST, 20, next(&[FIRST]));
        let t = s.on(F, FIRST, 6, out(F, &[]));
        let l = s.answer(F, n, n, 21, &[]);
        assert_eq!([s.hears(NEW, &[&[g, n, t]]), s.hears(NEW, &[&[g, n, t, l]])].map(|v| (s.role(&v, F), s.fork(&v))), [(role, 'a'), (role, '-')]);
    }
}

/// Mallory, out, lets D in by F's old keys or by a rival of the new ones, and D, by its own, lets M in. Whether M has a role: at who had that
/// before the new keys, at who heard of these first, and at who comes new, let in by Olga.
#[test]
fn who_is_let_in_at_second_hand_has_no_more_than_the_first() {
    for rival in [false, true] {
        let mut s = S::new(O, ON);
        let g = s.on(O, FIRST, 5, Kind::Give(F, Admin));
        let d = s.on(O, FIRST, 6, Kind::Give(R, Write));
        let n = s.on(F, FIRST, 20, next(&[FIRST]));
        let z = s.on(F, FIRST, 20, next(&[FIRST]));
        let c = s.on(F, if rival { z } else { FIRST }, 7, Kind::Give(D, Admin));
        let e = s.on(D, FIRST, 8, Kind::Give(M, Read));
        let made: &[Id] = if rival { &[z, c, e] } else { &[c, e] };
        let all: Vec<Id> = [g, d, n].iter().chain(made).copied().collect();
        let at = [s.hears(NEW, &[&[g, d], made, &[n]]), s.hears(NEW, &[&[g, d], &[n], made]), s.hears(Some(R), &[&all])];
        assert_eq!(at.map(|v| (s.role(&v, M) >= Read, s.fork(&v))), [(true, 's'), (false, 's'), (false, 's')], "{rival}");
    }
}

/// Ben, still in but not having heard of F's new keys, revokes Mallory by the old ones. Who heard of these first, and has F's answer, goes on without
/// that until it is named.
#[test]
fn a_revoke_by_one_who_had_not_heard_waits_for_a_name() {
    let mut s = S::new(O, ON);
    let (g, m) = (s.on(O, FIRST, 5, Kind::Give(F, Admin)), s.on(O, FIRST, 5, Kind::Give(M, Read)));
    let n = s.on(F, FIRST, 20, next(&[FIRST]));
    let l = s.answer(F, n, n, 21, &[]);
    let r = s.on(F, FIRST, 30, out(M, &[]));
    let w = s.word(F, n, 31, &[r]);
    assert_eq!([s.hears(NEW, &[&[g, m], &[n, l], &[r]]), s.hears(NEW, &[&[g, m], &[n, l], &[r], &[w]])].map(|v| s.role(&v, M)), [Read, None]);
}

/// F is closed: a succession that nobody has the keys of. Mallory lets D in by the old ones. Olga, an admin, answers.
#[test]
fn an_admin_answers_for_an_actor_that_is_closed() {
    let mut s = S::new(O, ON);
    let g = s.on(O, FIRST, 5, Kind::Give(F, Admin));
    let n = s.on(F, FIRST, 20, next(&[FIRST]));
    let c = s.on(F, FIRST, 6, Kind::Give(D, Admin));
    let l = s.answer(O, FIRST, n, 21, &[]);
    assert_eq!([s.hears(NEW, &[&[g, c], &[n]]), s.hears(NEW, &[&[g, c], &[n], &[l]]), s.hears(NEW, &[&[g, c, n, l]])].map(|v| (s.role(&v, D), s.fork(&v))), [(Admin, 's'), (None, '-'), (None, '-')]);
}

/// Mallory's rival of F's new keys reaches Olga, an admin, first, and she answers that. Whether what F's people signed by the honest ones counts
/// at Rita, who had those first, and at who comes new, let in by F.
#[test]
fn an_answer_to_a_rival_ends_nothing_of_the_honest_line() {
    let mut s = S::new(O, ON);
    let g = s.on(O, FIRST, 5, Kind::Give(F, Admin));
    let n = s.on(F, FIRST, 10, next(&[FIRST]));
    let l = s.answer(F, n, n, 11, &[]);
    let c = s.on(F, n, 12, Kind::Give(R, Write));
    let z = s.on(F, FIRST, 10, next(&[FIRST]));
    let a = s.answer(O, FIRST, z, 20, &[]);
    s.0.commits[a].knows = ids(&[z]);
    assert!([s.hears(NEW, &[&[g], &[n, l, c], &[z, a]]), s.hears(Some(R), &[&[g, n, l, c, z, a]])].iter().all(|v| s.counts(v, c)));
}

/// The founder, out, replaces its own keys at a date of before and answers with a list that names nothing. Who had T stays where it was; who comes new
/// is asked, or goes by who let it in.
#[test]
fn who_is_out_takes_nobody_along_by_its_own_keys() {
    let mut s = S::new(M, ON);
    let g = s.on(M, FIRST, 5, Kind::Give(F, Admin));
    let r = s.on(F, FIRST, 10, out(M, &[g]));
    let d = s.on(F, FIRST, 12, Kind::Give(R, Write));
    let n = s.on(M, FIRST, 6, next(&[FIRST]));
    let l = s.answer(M, n, n, 7, &[]);
    let at = [s.hears(NEW, &[&[g, r, d], &[n, l]]), s.hears(NEW, &[&[g, r, d, n, l]])].map(|v| (s.role(&v, F), s.fork(&v)));
    assert_eq!(at[0], (Admin, 's'));
    assert_eq!(at[1].1, 'a');
}

/// A text by replaced keys is gone from view until somebody names it, wherever it was had.
#[test]
fn a_text_counts_once_it_is_named() {
    let mut s = S::new(O, ON);
    let g = s.on(O, FIRST, 5, Kind::Give(F, Write));
    let t = s.on(F, FIRST, 6, Kind::Text);
    let n = s.on(F, FIRST, 20, next(&[FIRST]));
    let l = s.answer(F, n, n, 21, &[t]);
    for (steps, is) in [(&[&[g, t][..], &[n]][..], false), (&[&[g, t], &[n], &[l]], true), (&[&[g, t, n]], false), (&[&[g, t, n, l]], true)] { assert_eq!(s.counts(&s.hears(NEW, steps), t), is); }
}

/// Ben, who writes behind F, puts Cat out of writing: a write succession w. Ann, not having heard, makes an admin one n, a rival. Ben wrote x by w,
/// Cat y by the first write key, which reached Ann in time. However Rita hears it all: what counts at the end.
#[test]
fn a_write_succession_beside_an_admin_one() {
    for named in [false, true] {
        let mut s = S::new(O, ON);
        let g = s.on(O, FIRST, 5, Kind::Give(F, Write));
        let w = s.low(F, FIRST, 10, Kind::Write(FIRST));
        let lw = s.low(F, w, 11, Kind::Vouch(Set::new(), Some(w)));
        let x = s.low(F, w, 12, Kind::Text);
        let y = s.low(F, FIRST, 13, Kind::Text);
        let n = s.on(F, FIRST, 20, next(&[FIRST]));
        let l = s.answer(F, n, n, 21, &if named { vec![y, x] } else { vec![y] });
        let all = [g, w, lw, x, y, n, l];
        let mut r = Rng::thread(0, 1);
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..500 {
            let steps: Vec<[Id; 1]> = r.perm(all.len()).into_iter().map(|i| [all[i]]).collect();
            let v = s.hears(NEW, &steps.iter().map(|x| &x[..]).collect::<Vec<_>>());
            seen.insert((s.counts(&v, x), s.counts(&v, y)));
        }
        assert_eq!(seen, [(named, true)].into());
    }
}

/// A rival of F's new keys, made by somebody out, comes to Rita, who goes by the honest ones. What F's people sign after that counts there.
#[test]
fn a_rival_that_comes_later_takes_nothing() {
    let of = |off: Off| {
        let mut s = S::new(O, off);
        let g = s.on(O, FIRST, 5, Kind::Give(F, Admin));
        let n = s.on(F, FIRST, 10, next(&[FIRST]));
        let z = s.on(F, FIRST, 10, next(&[FIRST]));
        let c = s.on(F, n, 12, Kind::Give(R, Write));
        s.role(&s.hears(NEW, &[&[g], &[n], &[z], &[c]]), R) == Write
    };
    assert!(of(ON) && !of(Off { first: true, ..ON }));
}
