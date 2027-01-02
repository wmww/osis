//! A second attack on the rules (issues/attack-on-the-rules.md, What a second attack found). Each story says what should hold; but for the last two it does not, and what is asserted is today's outcome, so a mend turns it over.
use actor_model::{Role::*, *};
const ANN: Person = 0; const BEN: Person = 1; const OLGA: Person = 2; const RITA: Person = 3; const MAL: Person = 4; const DAN: Person = 5; const NEW: Person = 6;
const F: Actor = 7;
/// A, with Ann, Ben and Mallory as admins, and F its actor; and T. Mallory and Dan lie.
struct S { g: Game, a: Thing, t: Thing }
impl std::ops::Deref for S { type Target = Game; fn deref(&self) -> &Game { &self.g } }
impl std::ops::DerefMut for S { fn deref_mut(&mut self) -> &mut Game { &mut self.g } }
impl Drop for S { fn drop(&mut self) { if std::env::var_os("DUMP").is_some() { self.g.dump(); } } }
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
    /// (A succession comes with what made it due.)
    fn hear(&mut self, p: Person, l: &[Id]) {
        let mut l = l.to_vec();
        for i in l.clone() { if self.w.is_next(i) { l.extend(self.w.commits[i].against.iter().copied()); } }
        self.g.hear(p, &l);
    }
    /// Some hear these, and write what they owe.
    fn told(&mut self, to: &[Person], l: &[Id]) { for &p in to { self.hear(p, l); self.g.says(p); } }
    fn on(&mut self, p: Person, k: Kind, to: &[Person]) -> Id { let t = self.t; let c = self.g.act(p, t, k).expect("may"); self.told(to, &[c]); c }
    fn give(&mut self, p: Person, a: Actor, r: Role, to: &[Person]) -> Id { self.on(p, Kind::Give(a, r), to) }
    /// An admin's grant that its actor may hand on.
    fn deputize(&mut self, p: Person, a: Actor, to: &[Person]) -> Id {
        self.g.at += 1;
        let by = self.signs(p, self.t, Admin, Option::None).unwrap();
        let against = self.w.goes(self.view(p), self.t, a).1;
        let c = Commit { deputy: Deputy::Viral, against, ..self.draft(p, self.t, by, Kind::Give(a, Write)) };
        let c = self.g.add(p, c);
        self.told(to, &[c]);
        c
    }
    /// Mallory signs on T, as F by this key set or as Dan; nobody has it yet.
    fn forge(&mut self, a: Actor, set: Id, ts: u64, k: Kind) -> Id {
        let path = if a == F { vec![(MAL, [FIRST].into())] } else { vec![] };
        let t = self.t;
        self.g.push(Commit { on: t, author: a, keys: [set].into(), level: Admin, ts, kind: k, roles: Set::new(), content: Set::new(), against: Set::new(), path, seals: vec![], deputy: Deputy::None, history: true, under: Option::None, tells: vec![], by: MAL })
    }
    /// Mallory replaces F's keys from this set, for herself.
    fn rival_of(&mut self, set: Id, ts: u64, level: Role) -> Id {
        let (a, n) = (self.a, self.w.commits.len());
        self.g.push(Commit { on: a, author: F, keys: [set].into(), level, ts, kind: Kind::Next([set].into(), level), roles: Set::new(), content: Set::new(), against: Set::new(), path: vec![(MAL, [FIRST].into())], seals: vec![Seal { of: F, set: n, role: level, to: MAL, ends: [FIRST].into() }], deputy: Deputy::None, history: true, under: Option::None, tells: vec![], by: MAL })
    }
    /// Somebody puts another out of A, and F's keys change. That succession.
    fn put_out(&mut self, p: Person, x: Person) -> Id { let a = self.a; self.g.act(p, a, Kind::Lower(x, None)).unwrap(); self.next() }
    fn next(&self) -> Id { (0..self.w.commits.len()).rev().find(|&c| self.w.is_next(c)).unwrap() }
    fn all(&self) -> Vec<Id> { (0..self.w.commits.len()).collect() }
    fn is(&self, p: Person, a: Actor) -> Role { self.role(p, self.t, a) }
    /// Nothing, a side shown, or its user asked.
    fn fork(&self, p: Person) -> char { let v = self.view(p); if v.now().pending.contains(&self.t) { 'a' } else if self.w.entries(v, self.t).is_empty() { '-' } else { 's' } }
    /// A node that starts anew as `me`, with these.
    fn anew(&mut self, me: Actor, l: &[Id]) -> Person { self.g.views.push(View { me, ..View::default() }); let p = self.g.views.len() - 1; self.hear(p, l); p }
    fn newcomer(&mut self, me: Actor, a: Actor) -> (Role, char) { let l = self.all(); let p = self.anew(me, &l); (self.is(p, a), self.fork(p)) }
}

fn held(s: &S, p: Person) -> Vec<Id> { s.view(p).ids().into_iter().collect() }
/// A blind store that starts with these: whether it serves an actor.
fn served(s: &mut S, l: &[Id], a: Actor) -> bool { let (p, t) = (s.anew(DAN, l), s.t); s.w.serves(s.view(p), t, a, false) }
/// A user says this of what they are asked.
fn says(s: &mut S, p: Person, l: &[Pick]) { s.g.at += 1; let (w, at, t) = (s.g.w.clone(), s.at, s.t); w.choose(&mut s.g.views[p], at, t, l); }
fn forks(s: &S, p: Person) -> Vec<Vec<Pick>> { let n = s.view(p).now(); s.w.forks(&n.things[s.t], &n.sides[s.t]) }

// ---- An act written unasked ----
/// F may let others in to T. Its keys change, as Mallory is put out. Olga has not heard, and Mallory shows her two acts by the old keys: F lets Dan in, and leaves. Olga's node closes F (rule 12), naming what it has of F, and a list stands against every succession that it does not name (rule 3).
/// What everybody new makes of F and of Dan, once all have met, F's people too. Should be: F is in, or it is asked; Dan is not in.
fn closed(off: &[Rule]) -> [(Role, char); 2] {
    let mut s = S::new(OLGA);
    s.g.w.off = off.to_vec();
    s.deputize(OLGA, F, &[ANN]);
    s.give(OLGA, RITA, Read, &[ANN]);
    let n = s.put_out(ANN, MAL);
    let at = s.at;
    let c = s.forge(F, FIRST, at, Kind::Give(DAN, Write));
    let l = s.forge(F, FIRST, at + 1, Kind::Lower(F, None));
    s.g.at += 2;
    s.told(&[OLGA], &[c, l]);
    s.told(&[OLGA], &[n]);
    s.g.rest(&[ANN, BEN, OLGA]);
    [F, DAN].map(|a| s.newcomer(RITA, a))
}
#[test]
fn closing_makes_a_made_up_leave_an_admins_own() { assert_eq!((closed(&[]), closed(&[Rule::Close])), ([(None, '-'), (Write, '-')], [(Write, 'a'), (None, 'a')])); }

/// Everybody is honest. Wim (here Dan) may let others in, and leaves. Ben, an admin, lets him in anew. Olga, an admin too, hears of the leave and not of that, and her node closes Wim by a later date. His role at who is new, once all have met. Should be: he is in, as nobody decided otherwise.
fn back_again(off: &[Rule]) -> (Role, char) {
    let mut s = S::new(OLGA);
    s.g.w.off = off.to_vec();
    s.g.bad.clear();
    s.give(OLGA, BEN, Admin, &[BEN]);
    s.deputize(OLGA, DAN, &[BEN, DAN]);
    let t = s.t;
    let l = s.g.act_as(DAN, t, Kind::Lower(DAN, None), Some(DAN)).unwrap();
    s.hear(BEN, &[l]);
    s.give(BEN, DAN, Write, &[]);
    s.g.at += 5;
    s.told(&[OLGA], &[l]);
    s.g.rest(&[BEN, OLGA]);
    s.newcomer(RITA, DAN)
}
#[test]
fn closing_puts_out_who_was_let_in_again() { assert_eq!((back_again(&[]), back_again(&[Rule::Close])), ((None, '-'), (Write, '-'))); }

// ---- A rival of an actor's keys ----
/// F made Dan an admin of T and put him out, let Olga and NEW in, and in some left. Mallory is put out of A, and F has spoken for all that. Then she makes a rival of its keys from the first ones. Nobody's word is against that (rule 3: F's is against what its keys came of), and the admins whom F let in
/// have no ground without it. Whether a blind store serves Dan, and what NEW makes of him: before; after; and once Olga has put F out and let it in anew. Should be: nothing changes.
fn rival_after(mint: Actor, left: bool) -> [(bool, (Role, char)); 3] {
    let mut s = S::new(mint);
    let t = s.t;
    if mint != F { s.give(mint, F, Admin, &[ANN]); }
    for x in [DAN, OLGA, NEW] { if x != mint { s.give(ANN, x, if x == NEW { Read } else { Admin }, &[OLGA]); } }
    s.on(ANN, Kind::Lower(DAN, None), &[OLGA]);
    if left { let c = s.g.act_as(ANN, t, Kind::Lower(F, None), Some(F)).unwrap(); s.told(&[OLGA], &[c]); }
    let n = s.put_out(ANN, MAL);
    let meet = |s: &mut S| { s.g.rest(&[ANN, BEN, OLGA]); let l = s.all(); (served(s, &l, DAN), s.newcomer(NEW, DAN)) };
    let was = meet(&mut s);
    let z = s.rival_of(FIRST, 1, Admin);
    s.told(&[ANN, OLGA], &[z]);
    let now = meet(&mut s);
    // (each act is asked about beside the one question that settles all: which end is F's)
    let all = s.all();
    let p = s.anew(NEW, &all);
    assert!(forks(&s, p).len() >= 6);
    says(&mut s, p, &[Pick::End(F, n)]);
    assert!(forks(&s, p).is_empty());
    for k in [Kind::Lower(F, None), Kind::Give(F, Admin)] { s.g.act(OLGA, t, k); }
    [was, now, meet(&mut s)]
}
#[test]
fn a_rival_of_keys_puts_in_question_all_that_a_founder_did() {
    let (fine, asked, ended) = ((false, (None, '-')), (true, (None, 'a')), (false, (None, 's')));
    for left in [false, true] { assert_eq!((rival_after(F, left), rival_after(OLGA, left)), ([fine, asked, asked], [fine, asked, ended]), "left {left}"); }
}

/// Mallory only wrote behind F. She is put out, and F's keys for write and read change; by the old one for write she makes a rival, which Rita, an admin, hears first. Olga, who goes by the honest one, lets F in. F's key for admin is the same in both. F's role at Rita, and whether what F does by that key counts there.
/// Should be: F is an admin. An admin of F's ends it by replacing all its keys.
#[test]
fn a_rival_for_write_hides_a_grant_to_who_holds_the_admin_key() {
    let mut s = S::new(OLGA);
    let a = s.a;
    s.g.act(ANN, a, Kind::Lower(MAL, Write)).unwrap();
    s.give(OLGA, RITA, Admin, &[ANN, RITA]);
    let all = s.all();
    for p in [OLGA, RITA] { s.hear(p, &all); }
    let base = s.next();
    let n = s.put_out(ANN, MAL);
    let z = s.rival_of(base, 3, Write);
    s.hear(RITA, &[z]);
    s.hear(OLGA, &[n]);
    s.give(OLGA, F, Admin, &[ANN]);
    let c = s.give(ANN, NEW, Read, &[OLGA]);
    let all = s.all();
    s.hear(RITA, &all);
    assert_eq!((s.is(RITA, F), s.counts(RITA, c), s.fork(RITA)), (None, true, 's'));
}

// ---- An actor's own word ----
#[derive(Clone, Copy, Debug, PartialEq)]
enum Word { There, KeptBack, Forgotten }
/// Everybody but Mallory is honest. F minted T, let Olga, Rita and NEW in, and left. Its keys change, and NEW starts anew. F's word is there; or Mallory brought T's people the new keys without it; or Ann, whose node alone remembers what F signed, is gone, and Ben changes the keys once more: he holds F's first word, in its
/// key unit, and may not repeat what he does not remember. What NEW makes of Olga, and whether a blind store serves F. Should be: as where the word is there.
fn handed_over(word: Word) -> ((Role, char), bool) {
    let mut s = S::new(F);
    let t = s.t;
    for x in [OLGA, RITA, NEW] { s.give(ANN, x, if x == NEW { Read } else { Admin }, &[OLGA, RITA]); }
    let c = s.g.act_as(ANN, t, Kind::Lower(F, None), Some(F)).unwrap();
    s.told(&[OLGA, RITA], &[c]);
    let n = s.put_out(ANN, MAL);
    let here = |s: &S| -> Vec<Id> { s.all().into_iter().filter(|&x| !(s.w.commits[x].by == BEN && s.w.commits[x].on == t)).collect() };
    match word {
        Word::There => { let l = s.all(); s.told(&[OLGA, RITA], &l); }
        Word::KeptBack => s.told(&[OLGA, RITA], &[n]),
        Word::Forgotten => {
            let of: Vec<Id> = s.all().into_iter().filter(|&x| s.w.commits[x].on == s.a).collect();
            s.told(&[BEN], &of);
            s.put_out(BEN, ANN);
            // (in the model everybody has a thing that F minted: what Ben's node said there is as not said, and it starts anew)
            let l = here(&s);
            s.g.views[BEN] = View { me: BEN, ..View::default() };
            s.told(&[BEN, OLGA, RITA], &l);
            s.g.rest(&[BEN, OLGA, RITA]);
        }
    }
    s.g.rest(&[OLGA, RITA]);
    let l = held(&s, OLGA);
    let p = s.anew(NEW, &l);
    ((s.is(p, OLGA), s.fork(p)), served(&mut s, &l, F))
}
#[test]
fn a_handed_over_thing_is_asked_about_where_the_word_is_kept_back_or_forgotten() {
    assert_eq!([Word::There, Word::KeptBack, Word::Forgotten].map(handed_over), [((Admin, '-'), false), ((None, 'a'), true), ((None, 'a'), true)]);
}

/// By README.md's road F's key unit, which anybody who knows F can sync, carries F's words on the things where it has no role. Mallory had T once and knows its role commits. F's keys change: whether the unit names one of them, with F still on T, and with F gone. Should be alike: else each change of F's keys tells her whether F has a role on T.
fn unit_names(left: bool) -> bool {
    let mut s = S::new(F);
    let t = s.t;
    let g = s.give(ANN, OLGA, Admin, &[OLGA]);
    if left { s.g.act_as(ANN, t, Kind::Lower(F, None), Some(F)).unwrap(); }
    s.put_out(ANN, MAL);
    (0..s.w.commits.len()).any(|w| s.w.commits[w].author == F && s.w.commits[w].kind == Kind::Vouch(Option::None) && s.w.names(w, g))
}
#[test]
fn a_key_unit_tells_who_had_a_thing_whether_its_actor_left() { assert_eq!([false, true].map(unit_names), [false, true]); }

// ---- What is asked ----
/// Olga, an admin, gets F's new keys from Mallory, and with them `n` acts by the old ones. How many questions she has, whether she may act, and the fork once F's answer came. Should be: a stranger's `n` signatures are not `n` questions, and an admin may act.
fn asked(n: usize) -> (usize, bool, char) {
    let mut s = S::new(OLGA);
    s.give(OLGA, F, Admin, &[ANN]);
    let at = s.at;
    let k = s.put_out(ANN, MAL);
    let l: Vec<Id> = (0..n).map(|i| s.forge(F, FIRST, at, if i % 2 == 0 { Kind::Give(DAN, Admin) } else { Kind::Lower(OLGA, None) })).chain([k]).collect();
    s.hear(OLGA, &l);
    let (q, t) = (forks(&s, OLGA).len(), s.t);
    let may = s.g.act(OLGA, t, Kind::Give(RITA, Read)).is_some();
    let all = s.all();
    s.hear(OLGA, &all);
    (q, may, s.fork(OLGA))
}
#[test]
fn who_brings_an_actors_new_keys_asks_an_admin_as_much_as_they_like() { assert_eq!([1, 32].map(asked), [(1, false, '-'), (32, false, '-')]); }

/// Ann and Ben put Mallory out of A at once: two ends of F's keys, both honest, joined later. F left T, by its first keys, and nobody says so. NEW is asked, and says of the leave that it stands (`keep`), or not: of the act and each succession that asks, as the fork lists them, or once of the act (`whole`). After
/// how many answers nothing is open; none: the same is asked for ever. Should be: one.
fn said(keep: bool, whole: bool) -> Option<usize> {
    let mut s = S::new(OLGA);
    for x in [F, NEW] { s.give(OLGA, x, if x == F { Admin } else { Read }, &[ANN, BEN]); }
    let at = s.at;
    let both = [ANN, BEN].map(|p| s.put_out(p, MAL));
    let c = s.forge(F, FIRST, at, Kind::Lower(F, None));
    s.g.rest(&[ANN, BEN]);
    let all = s.all();
    let p = s.anew(NEW, &all);
    for i in 0..20 {
        let f = forks(&s, p);
        if f.is_empty() { assert_eq!(s.is(p, F) == None, keep); return Some(i); }
        let l: Vec<Pick> = if whole { both.map(|x| Pick::Commits([c].into(), x, keep)).to_vec() } else { f[0].iter().filter(|x| matches!(x, Pick::Commits(_, _, k) if *k == keep)).cloned().collect() };
        says(&mut s, p, &l);
    }
    Option::None
}
#[test]
fn what_is_answered_for_one_succession_at_a_time_is_asked_for_ever() { assert_eq!([(true, false), (true, true), (false, false), (false, true)].map(|(k, w)| said(k, w)), [Option::None, Some(1), Some(1), Some(1)]); }

/// Everybody is honest. F minted T and let Olga, Rita and NEW in by Ann's phone, which is lost: Ben, behind F, puts it out, and only then comes to T. His node may not answer, as it never had T. His user is asked, and says that all of it stands. What NEW makes of Olga then. Should be: Ben's word is written, and nobody else is asked.
#[test]
fn what_a_user_behind_the_actor_says_is_told_to_nobody() {
    let mut s = S::new(F);
    s.g.bad.clear();
    for x in [OLGA, RITA, NEW] { s.give(ANN, x, if x == NEW { Read } else { Admin }, &[OLGA, RITA]); }
    let n = s.put_out(BEN, ANN);
    // (as in `handed_over`: his node starts anew, without the answer that the model had it give)
    let l: Vec<Id> = s.all().into_iter().filter(|&x| !(s.w.commits[x].by == BEN && s.w.commits[x].on == s.t)).collect();
    s.told(&[OLGA, RITA], &[n]);
    s.g.views[BEN] = View { me: BEN, ..View::default() };
    s.told(&[BEN], &l);
    for _ in 0..8 { if let Some(f) = forks(&s, BEN).first() { let k = f[0].clone(); says(&mut s, BEN, &[k]); s.g.says(BEN); } }
    assert_eq!((s.is(BEN, OLGA), s.fork(BEN)), (Admin, 's'));
    s.g.rest(&[BEN, OLGA, RITA]);
    let l = held(&s, OLGA);
    let p = s.anew(NEW, &l);
    assert_eq!((s.is(p, OLGA), s.fork(p)), (None, 'a'));
}

// ---- Clocks ----
/// In A, before she is put out, Mallory writes by a date `ahead`. What is written there next is dated after it, F's new keys too. She then shows Olga a grant of F's by the old ones, made since; then Olga hears of the keys, and by their date she had it in time. Dan's role at who is new. Should be none: Ann's clock and Olga's are right.
/// (spec/crdt.md §2.2 has a node wait with what is more than `MAX_DRIFT` ahead, which the model has not: so it is that long.)
fn pushed(ahead: u64) -> (Role, char) {
    let mut s = S::new(OLGA);
    for x in [F, RITA] { s.give(OLGA, x, if x == F { Admin } else { Read }, &[ANN]); }
    let (a, at) = (s.a, s.at);
    let by = s.signs(MAL, a, Write, Some(MAL)).unwrap();
    let c = Commit { ts: at + ahead, ..s.draft(MAL, a, by, Kind::Text) };
    let c = s.g.push(c);
    s.hear(ANN, &[c]);
    let n = s.put_out(ANN, MAL);
    s.g.at += 5;
    let at = s.at;
    let c = s.forge(F, FIRST, at, Kind::Give(DAN, Admin));
    for x in [c, n] { s.told(&[OLGA], &[x]); }
    s.g.rest(&[ANN, BEN, OLGA]);
    s.newcomer(RITA, DAN)
}
#[test]
fn a_date_ahead_makes_what_old_keys_sign_since_in_time() { assert_eq!([0, 100].map(pushed), [(None, '-'), (Admin, '-')]); }

// ---- What held ----
/// Two admins close who left at once, and one of them had not heard of a grant that the other names.
#[test]
fn two_who_close_at_once_come_to_read_alike() {
    let mut s = S::new(OLGA);
    s.g.bad.clear();
    s.give(OLGA, BEN, Admin, &[BEN]);
    s.deputize(OLGA, DAN, &[BEN, DAN]);
    let t = s.t;
    let g = s.g.lets_in(DAN, t, RITA, Write, Deputy::None).unwrap();
    s.hear(BEN, &[g]);
    let l = s.g.act_as(DAN, t, Kind::Lower(DAN, None), Some(DAN)).unwrap();
    s.g.w.commits[l].roles.clear();
    for p in [OLGA, BEN] { s.told(&[p], &[l]); }
    s.g.rest(&[BEN, OLGA]);
    assert_eq!(([BEN, OLGA].map(|p| (s.is(p, RITA), s.fork(p))), s.newcomer(NEW, RITA)), ([(Write, '-'); 2], (Write, '-')));
}
/// Olga lets F in by its honest keys, and Rita, an admin too, by Mallory's rival of them. Who is new is asked, until one of the two puts F out and lets it in anew. Rita's own side stays as it is.
#[test]
fn two_admins_who_name_different_ends_are_a_fork_that_one_ends() {
    let mut s = S::new(OLGA);
    for x in [RITA, NEW] { s.give(OLGA, x, if x == NEW { Read } else { Admin }, &[RITA]); }
    let n = s.put_out(ANN, MAL);
    let z = s.rival_of(FIRST, 3, Admin);
    s.hear(OLGA, &[n]);
    s.hear(RITA, &[z]);
    for p in [OLGA, RITA] { s.give(p, F, Admin, &[]); }
    let all = s.all();
    for p in [OLGA, RITA] { s.told(&[p], &all); }
    assert_eq!(s.newcomer(NEW, F), (None, 'a'));
    s.on(OLGA, Kind::Lower(F, None), &[RITA]);
    s.give(OLGA, F, Admin, &[RITA]);
    assert_eq!((s.newcomer(NEW, F), (s.is(RITA, F), s.fork(RITA))), ((Admin, 's'), (None, 's')));
}
