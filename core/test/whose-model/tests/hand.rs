//! Small stories by hand.
use whose_model::{Role::*, *};
const F: Actor = 1;
const O: Actor = 2;
const M: Actor = 4;
const D: Actor = 5;
struct S(World);
impl S {
    fn new(mint: Actor, off: Off) -> S { S(World { mint, off, ..World::default() }) }
    fn on(&mut self, author: Actor, set: Id, ts: u64, kind: Kind) -> Id { self.0.commits.push(Commit::new(author, set, ts, kind)); self.0.commits.len() - 1 }
}
fn set(l: &[Id]) -> Set { l.iter().copied().collect() }
fn out(a: Actor, l: &[Id]) -> Kind { Kind::Lower(a, None, set(l)) }
const ON: Off = Off { had: false, stood: false, answers: false, late: false, ahead: false, anyone: false, trust: false, idle: false, dates: false, first: false, due: false };
#[derive(Debug, PartialEq)]
struct Seen { mallory: Role, f: Role, open: usize, decided: usize }
fn seen(w: &World, v: &View) -> Seen { let r = w.read(v); Seen { mallory: w.role(v, &r, M), f: w.role(v, &r, F), open: r.open().len(), decided: r.decided().len() } }

/// Each batch in turn, and what is read after the last ones.
fn hears(s: &S, steps: &[&[Id]]) -> View {
    let mut v = View::default();
    for (i, l) in steps.iter().enumerate() { s.0.hear(&mut v, 5 * i as u64 + 11, l); }
    v
}
/// Mallory (M) minted T; F, or Olga let in by F, revoked her. F's keys are replaced. Rita hears of that and of Mallory's own revokes before
/// F's answer. Whether Mallory is out and F in, before the answer and after.
fn gap(by_olga: bool, off: Off) -> [bool; 2] {
    let mut s = S::new(M, off);
    let g = s.on(M, FIRST, 5, Kind::Give(F, Admin));
    let o = s.on(if by_olga { F } else { M }, FIRST, 6, Kind::Give(O, Admin));
    let r = s.on(if by_olga { O } else { F }, FIRST, 10, out(M, &[g, o]));
    let n = s.on(F, FIRST, 20, Kind::Next(set(&[FIRST])));
    let l = s.on(F, n, 21, Kind::Vouch(if by_olga { set(&[o]) } else { set(&[r]) }, Some(n)));
    let (x, y) = (s.on(M, FIRST, 22, out(F, &[])), s.on(M, FIRST, 22, out(O, &[])));
    let all: [&[Id]; 3] = [&[g, o, r], &[n, x, y], &[l]];
    [2, 3].map(|k| { let t = seen(&s.0, &hears(&s, &all[..k])); t.mallory == None && t.f == Admin })
}
#[test]
fn a_revoke_holds_until_its_author_has_answered() {
    for by_olga in [false, true] {
        assert_eq!(gap(by_olga, ON), [true, true]);
        assert_eq!(gap(by_olga, Off { had: true, ..ON }), [false, false]);
    }
}

/// Ben revoked Mallory, and Ann had not heard. `keys`: Ben did it as F, and Ann, behind F too, replaces F's keys; else Ben is an admin in his
/// own name (F), and Ann (D) revokes him. Mallory then revokes Ann and Olga, and Olga, who had Ben's revoke in time, vouches last.
fn unaware(keys: bool) -> [Seen; 3] {
    let mut s = S::new(M, ON);
    let g = s.on(M, FIRST, 5, Kind::Give(F, Admin));
    let o = s.on(M, FIRST, 6, Kind::Give(O, Admin));
    let c = s.on(M, FIRST, 7, Kind::Give(D, Admin));
    let r = s.on(F, FIRST, 10, out(M, &[g, o, c]));
    let first = if keys { vec![s.on(F, FIRST, 20, Kind::Next(set(&[FIRST]))), 0] } else { vec![s.on(D, FIRST, 20, out(F, &[]))] };
    let first = if keys { let l = s.on(F, first[0], 21, Kind::Vouch(set(&[]), Some(first[0]))); vec![first[0], l] } else { first };
    let (x, y) = (s.on(M, FIRST, 22, out(if keys { F } else { D }, &[])), s.on(M, FIRST, 22, out(O, &[])));
    let w = s.on(O, FIRST, 23, Kind::Vouch(set(&[r]), Option::None));
    let all: [&[Id]; 4] = [&[g, o, c, r], &first, &[x, y], &[w]];
    [2, 3, 4].map(|k| seen(&s.0, &hears(&s, &all[..k])))
}
#[test]
fn a_change_of_keys_by_one_unaware_loses_what_a_revoke_by_one_unaware_loses() {
    for keys in [true, false] { assert_eq!(unaware(keys).map(|x| x.mallory), [Admin; 3], "{keys}"); }
}

/// Mallory, an admin in her own name and behind F, signs `kind` as F and keeps it. Once F's keys are replaced she vouches for it by name; Olga
/// revokes her, naming all she had of her. Then it is shown. Whether it counts, at who was there and who is new.
fn ahead(kind: Kind, off: Off) -> [bool; 2] {
    let mut s = S::new(O, off);
    let g = s.on(O, FIRST, 5, Kind::Give(M, Admin));
    let f = s.on(O, FIRST, 5, Kind::Give(F, Admin));
    let c = s.on(F, FIRST, 6, kind);
    let n = s.on(F, FIRST, 7, Kind::Next(set(&[FIRST])));
    let l = s.on(F, n, 7, Kind::Vouch(set(&[]), Some(n)));
    let w = s.on(M, FIRST, 8, Kind::Vouch(set(&[c]), Option::None));
    let has = hears(&s, &[&[g, f], &[n, l], &[w]]).held.contains_key(&w);
    let r = s.on(O, FIRST, 20, out(M, &if has { vec![w] } else { vec![] }));
    [hears(&s, &[&[g, f], &[n, l], &[w], &[r], &[c]]), hears(&s, &[&[g, f, n, l, w, r, c]])].map(|v| s.0.read(&v).up(Node::Counts(c)))
}
#[test]
fn nothing_named_ahead_counts_but_a_text() {
    for k in [Kind::Give(D, Admin), out(F, &[]), Kind::Purge] {
        assert_eq!(ahead(k.clone(), ON), [false, false]);
        assert_eq!(ahead(k, Off { ahead: true, ..ON }), [true, true]);
    }
    assert_eq!(ahead(Kind::Text, ON), [true, true]);
}

/// Nobody behind F keeps T, so nobody answers. Mallory, who was behind F, lets D in as F by the old keys, or by a rival of the new ones, after
/// Rita has heard of these. Whether D is in.
fn unanswered(rival: bool, off: Off) -> bool {
    let mut s = S::new(O, off);
    let g = s.on(O, FIRST, 5, Kind::Give(F, Admin));
    let n = s.on(F, FIRST, 12, Kind::Next(set(&[FIRST])));
    let z = s.on(F, FIRST, 12, Kind::Next(set(&[FIRST])));
    let c = s.on(F, if rival { z } else { FIRST }, 6, Kind::Give(D, Admin));
    let v = hears(&s, &[&[g], &[n], &[z, c]]);
    s.0.role(&v, &s.0.read(&v), D) == Admin
}
#[test]
fn who_has_heard_of_new_keys_takes_nothing_by_the_old() {
    assert_eq!([unanswered(false, ON), unanswered(true, ON)], [false, false]);
    assert!(unanswered(false, Off { late: true, ..ON }) && unanswered(true, Off { first: true, ..ON }));
}

/// The founder has long left, and its keys are replaced, by itself for its own reasons. Who comes new reads T, and is asked nothing.
#[test]
fn a_founder_long_gone_asks_nobody_anything() {
    let mut s = S::new(M, ON);
    let g = s.on(M, FIRST, 5, Kind::Give(F, Admin));
    let o = s.on(M, FIRST, 6, Kind::Give(O, Write));
    let r = s.on(F, FIRST, 10, out(M, &[g, o]));
    let n = s.on(M, FIRST, 30, Kind::Next(set(&[FIRST])));
    let v = hears(&s, &[&[g, o, r, n]]);
    assert_eq!(seen(&s.0, &v), Seen { mallory: None, f: Admin, open: 0, decided: 0 });
}

/// The founder, out, replaces its own keys at a date of before and answers with a list that names nothing, or the revoke of it. Who had T stays
/// where it was; who comes new is asked.
#[test]
fn who_is_out_takes_nobody_along_by_its_own_keys() {
    let mut s = S::new(M, ON);
    let g = s.on(M, FIRST, 5, Kind::Give(F, Admin));
    let r = s.on(F, FIRST, 10, out(M, &[g]));
    let n = s.on(M, FIRST, 6, Kind::Next(set(&[FIRST])));
    let l = s.on(M, n, 7, Kind::Vouch(set(&[]), Some(n)));
    let had = hears(&s, &[&[g, r], &[n, l]]);
    assert_eq!((seen(&s.0, &had).mallory, seen(&s.0, &had).f), (None, Admin));
    assert_eq!(seen(&s.0, &hears(&s, &[&[g, r, n, l]])).open, 1);
}

/// Mallory, out from behind F, makes a rival of F's new keys and reaches Olga, another admin, first. Rita has the honest ones. If Olga could answer
/// for F, all would take her side.
fn beaten(off: Off) -> bool {
    let mut s = S::new(O, off);
    let g = s.on(O, FIRST, 5, Kind::Give(F, Admin));
    let n = s.on(F, FIRST, 10, Kind::Next(set(&[FIRST])));
    let l = s.on(F, n, 11, Kind::Vouch(set(&[]), Some(n)));
    let c = s.on(F, n, 12, Kind::Give(D, Write));
    let z = s.on(F, FIRST, 10, Kind::Next(set(&[FIRST])));
    let a = s.on(O, FIRST, 20, Kind::Vouch(set(&[]), Some(z)));
    let v = hears(&s, &[&[g], &[n, l, c], &[z, a]]);
    s.0.read(&v).up(Node::Counts(c))
}
#[test]
fn nobody_answers_for_another() { assert!(beaten(ON) && !beaten(Off { anyone: true, ..ON })); }

/// A page that F wrote counts at who had it until F's answer, and after it by being named; so at who comes new.
#[test]
fn a_text_is_never_gone_from_view_where_it_was_had() {
    let mut s = S::new(O, ON);
    let g = s.on(O, FIRST, 5, Kind::Give(F, Write));
    let t = s.on(F, FIRST, 6, Kind::Text);
    let n = s.on(F, FIRST, 20, Kind::Next(set(&[FIRST])));
    let l = s.on(F, n, 21, Kind::Vouch(set(&[t]), Some(n)));
    for steps in [&[&[g, t][..], &[n]][..], &[&[g, t], &[n], &[l]], &[&[g, t, n]], &[&[g, t, n, l]]] { assert!(s.0.read(&hears(&s, steps)).up(Node::Counts(t))); }
}

/// Mallory, an admin in her own name, vouches for what she made up as F by keys since replaced, and is then revoked by a list that leaves it out.
fn vouched(off: Off) -> bool {
    let mut s = S::new(O, off);
    let g = s.on(O, FIRST, 5, Kind::Give(M, Admin));
    let f = s.on(O, FIRST, 5, Kind::Give(F, Admin));
    let n = s.on(F, FIRST, 7, Kind::Next(set(&[FIRST])));
    let c = s.on(F, FIRST, 6, Kind::Give(D, Admin));
    let w = s.on(M, FIRST, 8, Kind::Vouch(set(&[c]), Option::None));
    let r = s.on(O, FIRST, 20, out(M, &[]));
    s.0.read(&hears(&s, &[&[g, f], &[n], &[c, w], &[r]])).up(Node::Counts(c))
}
#[test]
fn a_vouch_falls_with_who_gave_it() { assert!(!vouched(ON) && vouched(Off { stood: true, ..ON })); }
