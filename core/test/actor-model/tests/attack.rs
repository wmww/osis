//! An attack on the rules: each story states what should hold. Those that wait on issues/attack-on-the-rules.md fail today; the others held.
use actor_model::{Role::*, *};
const ANN: Person = 0; const BEN: Person = 1; const OLGA: Person = 2; const RITA: Person = 3; const MAL: Person = 4; const DAN: Person = 5; const NEW: Person = 6;
const F: Actor = 7;
struct S { g: Game, a: Thing, t: Thing }
impl std::ops::Deref for S { type Target = Game; fn deref(&self) -> &Game { &self.g } }
impl std::ops::DerefMut for S { fn deref_mut(&mut self) -> &mut Game { &mut self.g } }
impl S {
    fn new(mint: Actor) -> S {
        let mut g = Game::new(7);
        g.bad = [MAL, DAN].into();
        let a = g.thing(ANN);
        g.actor(ANN, a);
        for p in [BEN, MAL] { g.act(ANN, a, Kind::Give(p, Admin)).unwrap(); }
        g.tell(ANN, &[BEN, MAL]);
        let t = g.thing(mint);
        S { g, a, t }
    }
    fn hear(&mut self, p: Person, l: &[Id]) {
        let mut l = l.to_vec();
        for i in l.clone() { if self.w.is_next(i) { l.extend(self.w.commits[i].against.iter().copied()); } }
        self.g.hear(p, &l);
    }
    fn on(&mut self, p: Person, k: Kind, to: &[Person]) -> Id { let t = self.t; let c = self.g.act(p, t, k).expect("may"); for &q in to { self.g.hear(q, &[c]); self.g.says(q); } c }
    fn give(&mut self, p: Person, a: Actor, r: Role, to: &[Person]) -> Id { self.on(p, Kind::Give(a, r), to) }
    fn revoke(&mut self, p: Person, a: Actor, to: &[Person]) -> Id { self.on(p, Kind::Lower(a, None), to) }
    fn forge(&mut self, a: Actor, set: Id, ts: u64, k: Kind) -> Id {
        let path = if a == F { vec![(MAL, [FIRST].into())] } else { vec![] };
        let t = self.t;
        self.g.push(Commit { on: t, author: a, keys: [set].into(), level: Admin, ts, kind: k, roles: Set::new(), content: Set::new(), against: Set::new(), path, seals: vec![], deputy: Deputy::None, history: true, under: Option::None, tells: vec![], by: MAL })
    }
    fn rival(&mut self, ts: u64) -> Id {
        let (a, n) = (self.a, self.w.commits.len());
        self.g.push(Commit { on: a, author: F, keys: [FIRST].into(), level: Admin, ts, kind: Kind::Next([FIRST].into(), Admin), roles: Set::new(), content: Set::new(), against: Set::new(), path: vec![(MAL, [FIRST].into())], seals: vec![Seal { of: F, set: n, role: Admin, to: MAL, ends: [FIRST].into() }], deputy: Deputy::None, history: true, under: Option::None, tells: vec![], by: MAL })
    }
    fn put_out(&mut self) -> Id { let a = self.a; self.g.act(ANN, a, Kind::Lower(MAL, None)).unwrap(); self.next() }
    fn next(&self) -> Id { (0..self.w.commits.len()).rev().find(|&c| self.w.is_next(c)).unwrap() }
    fn answer(&self) -> Id { (0..self.w.commits.len()).rev().find(|&c| matches!(self.w.commits[c].kind, Kind::Vouch(Some(_)))).unwrap() }
    fn is(&self, p: Person, a: Actor) -> Role { self.role(p, self.t, a) }
    fn fork(&self, p: Person) -> char { let v = self.view(p); if v.now().pending.contains(&self.t) { 'a' } else if self.w.entries(v, self.t).is_empty() { '-' } else { 's' } }
    fn all(&self) -> Vec<Id> { (0..self.w.commits.len()).collect() }
    fn says(&mut self, p: Person) { self.g.says(p); }
    /// A node that starts anew as `me`, and hears these batches.
    fn anew(&mut self, me: Actor, l: &[&[Id]]) -> Person {
        self.g.views.push(View { me, ..View::default() });
        let p = self.g.views.len() - 1;
        for x in l { self.hear(p, x); }
        p
    }
}

/// What somebody who starts anew with all there is reads of an actor, and the fork.
fn newcomer(s: &mut S, me: Actor, a: Actor) -> (Role, char) { let all = s.all(); let p = s.anew(me, &[&all]); (s.is(p, a), s.fork(p)) }
fn store_serves(s: &mut S, l: &[&[Id]], a: Actor) -> bool { let (p, t) = (s.anew(NEW, l), s.t); s.w.serves(s.view(p), t, a, false) }
/// Olga's grant to an actor that it may hand on with anything.
fn deputize(s: &mut S, a: Actor) -> Id {
    s.at += 1;
    let by = s.signs(OLGA, s.t, Admin, Option::None).unwrap();
    let c = Commit { deputy: Deputy::Viral, ..s.draft(OLGA, s.t, by, Kind::Give(a, Write)) };
    s.g.add(OLGA, c)
}
/// Olga lets Rita in to read, without history.
fn without_history(s: &mut S) {
    s.at += 1;
    let by = s.signs(OLGA, s.t, Admin, Option::None).unwrap();
    let c = Commit { history: false, ..s.draft(OLGA, s.t, by, Kind::Give(RITA, Read)) };
    s.g.add(OLGA, c);
}
fn has_history(s: &S) -> bool { s.w.history(&s.view(OLGA).now().things[s.t], RITA) }

/// F only reads T. Mallory, once behind F, has it leave by its old key; Olga puts F out and lets it in anew, which settles that. Mallory makes up the next leave. Who comes new is asked again, as often as she likes.
#[test]
#[ignore = "issues/attack-on-the-rules.md"]
fn letting_an_actor_in_anew_ends_made_up_leaves() {
    let mut s = S::new(OLGA);
    for a in [F, NEW] { s.give(OLGA, a, Read, &[ANN]); }
    let n = s.put_out();
    s.hear(OLGA, &[n]);
    for again in [false, true] {
        let at = s.at;
        let c = s.forge(F, FIRST, at, Kind::Lower(F, None));
        s.at += 1;
        for p in [OLGA, ANN] { s.hear(p, &[c]); s.says(p); }
        if again { break; }
        s.revoke(OLGA, F, &[ANN]);
        s.give(OLGA, F, Read, &[ANN]);
        assert_eq!(newcomer(&mut s, NEW, F), (Read, 's'));
    }
    assert_ne!(newcomer(&mut s, NEW, F).1, 'a');
}

/// F's keys have changed and it has answered. By its old ones Mallory makes Dan an admin, and he puts F out, naming that, all dated before. The role that the answer rests on falls with what it ends, so it ends nothing. `olga`: he puts her out too, naming whom she let in.
fn answer_struck(olga: bool) -> [(Role, char); 2] {
    let mut s = S::new(OLGA);
    let g = s.give(OLGA, F, Admin, &[ANN]);
    let r = s.give(OLGA, NEW, Read, &[ANN]);
    let at = s.at;
    s.at += 5;
    let n = s.put_out();
    let l = s.answer();
    for x in [n, l] { s.hear(OLGA, &[x]); }
    let c = s.forge(F, FIRST, at, Kind::Give(DAN, Admin));
    let d = s.forge(DAN, FIRST, at + 1, Kind::Lower(F, None));
    s.g.w.commits[d].roles = [c].into();
    let mut made = vec![c, d];
    if olga { let e = s.forge(DAN, FIRST, at + 2, Kind::Lower(OLGA, None)); s.g.w.commits[e].roles = [g, r].into(); made.push(e); }
    for p in [OLGA, ANN] { s.hear(p, &made); s.says(p); }
    let was = newcomer(&mut s, NEW, DAN);
    s.revoke(OLGA, DAN, &[ANN]);
    s.revoke(OLGA, F, &[ANN]);
    s.give(OLGA, F, Admin, &[ANN]);
    s.says(ANN);
    [was, newcomer(&mut s, NEW, DAN)]
}
#[test]
#[ignore = "issues/attack-on-the-rules.md"]
fn an_answer_ends_also_what_puts_its_actor_out() { assert_eq!([false, true].map(|o| answer_struck(o)[0].1), ['-'; 2]); }
#[test]
fn an_admin_that_is_not_put_out_too_ends_it() { assert_eq!(answer_struck(false)[1], (None, '-')); }

/// Everybody is honest. F mints T and makes Olga an admin, who puts F out, or F leaves. Then somebody behind F changes its keys. Rita, let in by Olga, comes new. `away`: Ben's node, behind F too, had T, and hears of all that at once. What Rita makes of F, and whether a blind store serves F.
fn handed_over(leaves: bool, away: bool) -> ((Role, char), bool) {
    let mut s = S::new(F);
    let t = s.t;
    s.give(ANN, OLGA, Admin, &[OLGA]);
    if leaves { let c = s.g.act_as(ANN, t, Kind::Lower(F, None), Some(F)).unwrap(); s.hear(OLGA, &[c]); s.says(OLGA); } else { s.revoke(OLGA, F, &[ANN]); }
    s.give(OLGA, RITA, Write, &[]);
    let all = s.all();
    assert!(!store_serves(&mut s, &[&all], F));
    let n = s.put_out();
    s.hear(OLGA, &[n]);
    s.says(OLGA);
    s.g.rest(if away { &[ANN, BEN, OLGA] } else { &[ANN, OLGA] });
    let all = s.all();
    (newcomer(&mut s, RITA, F), store_serves(&mut s, &[&all], F))
}
#[test]
#[ignore = "issues/attack-on-the-rules.md"]
fn who_handed_a_thing_over_and_then_changes_keys_opens_no_fork() {
    for (l, a) in [(false, false), (true, false), (false, true)] { assert_eq!(handed_over(l, a), ((None, '-'), false), "leaves {l}, away {a}"); }
}

/// F let Rita in. By its old keys Mallory has it revoke her. Olga, who had the one and not the other before the keys changed, keeps the one. Who has no side yet, before F's answer: no choice gives that reading, so rule 6 finds Rita no side, she can pick none, and a store refuses her.
#[test]
#[ignore = "issues/attack-on-the-rules.md"]
fn a_side_that_others_are_on_can_be_chosen() {
    let mut s = S::new(OLGA);
    s.give(OLGA, F, Admin, &[ANN]);
    let g = s.give(ANN, RITA, Write, &[OLGA]);
    let n = s.put_out();
    let (l, at, t) = (s.answer(), s.at, s.t);
    let c = s.forge(F, FIRST, at, Kind::Lower(RITA, None));
    for x in [n, c] { s.hear(OLGA, &[x]); }
    assert_eq!((s.is(OLGA, RITA), s.fork(OLGA)), (Write, 's'));
    let all: Vec<Id> = s.all().into_iter().filter(|&x| x != l).collect();
    let p = s.anew(RITA, &[&all]);
    let picks = [true, false].map(|k| { let (mut v, at) = (s.view(p).clone(), s.at + 1); s.w.choose(&mut v, at, t, &Pick::Commits([g, c].into(), n, k)); v.now().things[t].role(RITA) });
    assert!(picks.contains(&Write) && store_serves(&mut s, &[&all], RITA), "{picks:?}");
}

/// A thing and an actor's keys come as two units. Who comes new is asked about a made-up grant where the keys come first or with the thing, and has it stand where they come after.
#[test]
#[ignore = "issues/attack-on-the-rules.md"]
fn what_comes_first_to_who_is_new_says_nothing() {
    let mut s = S::new(OLGA);
    s.give(OLGA, F, Admin, &[ANN]);
    s.give(OLGA, NEW, Read, &[ANN]);
    let n = s.put_out();
    let (l, at, t) = (s.answer(), s.at, s.t);
    s.forge(F, FIRST, at, Kind::Give(DAN, Admin));
    let on: Vec<Id> = s.all().into_iter().filter(|&x| x != l && !s.w.is_next(x) && s.w.commits[x].on == t).collect();
    let (p, q) = (s.anew(NEW, &[&on, &[n]]), s.anew(NEW, &[&[n], &on]));
    assert_eq!((s.is(p, DAN), s.fork(p)), (s.is(q, DAN), s.fork(q)));
}

/// Mallory makes a rival of F's new keys, and whoever a newcomer or a store meets first shows them that first. F lets NEW in by its new keys. NEW's role at its own node, and whether the store serves it.
fn rival_first(first: bool) -> (Role, bool) {
    let mut s = S::new(OLGA);
    s.give(OLGA, F, Admin, &[ANN]);
    s.put_out();
    let z = s.rival(3);
    s.at += 1;
    s.give(ANN, NEW, Write, &[OLGA]);
    let all = s.all();
    let l: Vec<&[Id]> = if first { vec![std::slice::from_ref(&z), &all] } else { vec![&all] };
    let p = s.anew(NEW, &l);
    (s.is(p, NEW), store_serves(&mut s, &l, NEW))
}
#[test]
fn a_rival_end_that_comes_with_all_else_shuts_nobody_out() { assert_eq!(rival_first(false), (Write, true)); }
#[test]
#[ignore = "issues/attack-on-the-rules.md"]
fn a_rival_end_shown_first_shuts_nobody_out() { assert_eq!(rival_first(true), (Write, true)); }

/// Everybody is honest. F may let others in and is no admin. It let Rita in, its keys change, and who is behind it is there, with all. NEW comes.
#[test]
#[ignore = "issues/attack-on-the-rules.md"]
fn a_deputized_actor_speaks_for_whom_it_let_in() {
    let mut s = S::new(OLGA);
    s.give(OLGA, NEW, Read, &[ANN]);
    let g = deputize(&mut s, F);
    s.hear(ANN, &[g]);
    s.at += 1;
    let by = s.signs(ANN, s.t, Write, Some(F)).unwrap();
    let c = s.draft(ANN, s.t, by, Kind::Give(RITA, Write));
    s.g.add(ANN, c);
    s.put_out();
    s.g.rest(&[ANN, BEN]);
    assert_eq!(newcomer(&mut s, NEW, RITA), (Write, '-'));
}

/// Wim (here Mallory) might let others in, and left, which Olga's node has heard. Later he lets Dan in, by today's date.
#[test]
#[ignore = "issues/attack-on-the-rules.md"]
fn who_has_left_lets_nobody_in() {
    let mut s = S::new(OLGA);
    deputize(&mut s, MAL);
    let at = s.at + 1;
    let l = s.forge(MAL, FIRST, at, Kind::Lower(MAL, None));
    s.at += 5;
    s.hear(OLGA, &[l]);
    s.says(OLGA);
    let at = s.at + 5;
    let c = s.forge(MAL, FIRST, at, Kind::Give(DAN, Write));
    s.g.w.commits[c].level = Write;
    s.hear(OLGA, &[c]);
    assert_eq!((s.is(OLGA, MAL), s.is(OLGA, DAN)), (None, None));
}

/// Olga let Rita in without history. Wim, who might let others in before that, dates a grant of her before Olga's.
#[test]
#[ignore = "issues/attack-on-the-rules.md"]
fn a_deputized_grant_dated_back_gives_no_history() {
    let mut s = S::new(OLGA);
    deputize(&mut s, MAL);
    let at = s.at + 1;
    s.at += 5;
    without_history(&mut s);
    assert!(!has_history(&s));
    let c = s.forge(MAL, FIRST, at, Kind::Give(RITA, Read));
    s.g.w.commits[c].level = Write;
    s.hear(OLGA, &[c]);
    assert!(!has_history(&s));
}
/// Rita had history, and was put out. Olga lets her in anew, without.
#[test]
#[ignore = "issues/attack-on-the-rules.md"]
fn who_was_put_out_and_let_in_without_history_has_none() {
    let mut s = S::new(OLGA);
    s.give(OLGA, RITA, Read, &[]);
    s.revoke(OLGA, RITA, &[]);
    s.on(OLGA, Kind::Text, &[]);
    without_history(&mut s);
    assert!(!has_history(&s));
}
/// The rule that one side reads alike has nodes tell each reader every data key under which something counts, also who was let in without history.
#[test]
#[ignore = "issues/attack-on-the-rules.md"]
fn nobody_without_history_is_told_earlier_keys() {
    let mut s = S::new(OLGA);
    s.g.data = true;
    s.on(OLGA, Kind::Text, &[]);
    without_history(&mut s);
    assert_eq!((has_history(&s), s.w.untold(s.view(OLGA), s.t)), (false, vec![]));
}

/// Everybody is honest now. While in, Mallory had F revoke Dan and let NEW in. This reaches the others late. Ann's clock is then set back, to after these were written and before they came. She puts Mallory out and replaces F's keys. What Dan and NEW have once all have met.
fn clock(back: bool) -> [Role; 2] {
    let mut s = S::new(OLGA);
    for a in [F, DAN] { s.give(OLGA, a, Admin, &[ANN, MAL]); }
    let l = [s.revoke(MAL, DAN, &[]), s.give(MAL, NEW, Admin, &[])];
    let then = s.at + 5;
    s.at += 50;
    for p in [ANN, OLGA] { s.hear(p, &l); s.says(p); }
    s.at += 50;
    let a = s.a;
    let by = s.signs(ANN, a, Admin, Some(ANN)).unwrap();
    let c = s.draft(ANN, a, by, Kind::Lower(MAL, None));
    let c = s.g.add(ANN, c);
    let mut n = s.g.owes(ANN).unwrap();
    assert!(matches!(n.kind, Kind::Next(..)));
    if back { n.ts = then; }
    let n = s.g.add(ANN, n);
    s.says(ANN);
    s.hear(OLGA, &[c, n]);
    s.says(OLGA);
    s.g.rest(&[ANN, BEN, OLGA]);
    assert_eq!(s.fork(OLGA), '-');
    [DAN, NEW].map(|a| s.is(OLGA, a))
}
#[test]
#[ignore = "issues/attack-on-the-rules.md"]
fn a_clock_set_back_undoes_nothing() { assert_eq!([clock(false), clock(true)], [[None, Admin]; 2]); }
