//! Small stories by hand, each with the rules and with the one that it is there for left out (README.md).
use actor_model::{Role::*, *};
const ANN: Person = 0;
const BEN: Person = 1;
const OLGA: Person = 2;
const RITA: Person = 3;
/// Behind F with Ann and Ben until she is put out; in some stories she has a role by herself too.
const MAL: Person = 4;
const DAN: Person = 5;
const NEW: Person = 6;

/// Ann's thing A, its actor F, behind which are Ann, Ben and Mallory; and T, minted by `mint`.
struct S { g: Game, a: Thing, f: Actor, t: Thing }
impl std::ops::Deref for S { type Target = Game; fn deref(&self) -> &Game { &self.g } }
impl std::ops::DerefMut for S { fn deref_mut(&mut self) -> &mut Game { &mut self.g } }
impl Drop for S { fn drop(&mut self) { if std::env::var_os("DUMP").is_some() { self.g.dump(); } } }
const F: Actor = 7;
impl S {
    fn new(mint: Actor, off: &[Rule]) -> S {
        let mut g = Game::new(7);
        g.w.off = off.to_vec();
        g.bad = [MAL, DAN].into();
        let a = g.thing(ANN);
        let f = g.actor(ANN, a);
        for p in [BEN, MAL] { g.act(ANN, a, Kind::Give(p, Admin)).unwrap(); }
        g.tell(ANN, &[BEN, MAL]);
        let t = g.thing(mint);
        S { g, a, f, t }
    }
    /// (A succession comes with what made it due.)
    fn hear(&mut self, p: Person, l: &[Id]) {
        let mut l = l.to_vec();
        for i in l.clone() { if self.w.is_next(i) { l.extend(self.w.commits[i].against.iter().copied()); } }
        self.g.hear(p, &l);
    }
    /// Somebody grants on T, and all of `to` hear of it.
    fn give(&mut self, p: Person, a: Actor, r: Role, to: &[Person]) -> Id { let t = self.t; self.on(p, t, Kind::Give(a, r), to) }
    fn revoke(&mut self, p: Person, a: Actor, to: &[Person]) -> Id { let t = self.t; self.on(p, t, Kind::Lower(a, None), to) }
    fn text(&mut self, p: Person, to: &[Person]) -> Id { let t = self.t; self.on(p, t, Kind::Text, to) }
    fn on(&mut self, p: Person, t: Thing, k: Kind, to: &[Person]) -> Id { let c = self.g.act(p, t, k).expect("may"); for &q in to { self.g.hear(q, &[c]); self.g.says(q); } c }
    /// Mallory signs as `a` with the keys `set`, at any date, and shows nobody.
    fn forge(&mut self, a: Actor, set: Id, ts: u64, k: Kind) -> Id {
        let path = if a == F { vec![(MAL, [FIRST].into())] } else { vec![] };
        let t = self.t;
        self.g.push(Commit { on: t, author: a, keys: [set].into(), level: Admin, ts, kind: k, roles: Set::new(), content: Set::new(), against: Set::new(), path, seals: vec![], deputy: Deputy::None, history: true, under: Option::None, tells: vec![], by: MAL })
    }
    /// Ann puts Mallory out of A, and replaces F's keys. That succession.
    fn put_out(&mut self) -> Id { let a = self.a; self.g.act(ANN, a, Kind::Lower(MAL, None)).unwrap(); self.next() }
    fn next(&self) -> Id { (0..self.w.commits.len()).rev().find(|&c| self.w.is_next(c)).unwrap() }
    fn answer(&self) -> Id { (0..self.w.commits.len()).rev().find(|&c| matches!(self.w.commits[c].kind, Kind::Vouch(Some(_)))).unwrap() }
    fn is(&self, p: Person, a: Actor) -> Role { self.role(p, self.t, a) }
    /// Nothing, a side shown, or its user asked.
    fn fork(&self, p: Person) -> char { let v = self.view(p); if v.now().pending.contains(&self.t) { 'a' } else if self.w.entries(v, self.t).is_empty() { '-' } else { 's' } }
    fn all(&self) -> Vec<Id> { (0..self.w.commits.len()).collect() }
    fn clean(&mut self) { self.g.check(); assert_eq!(self.g.faults, Vec::<String>::new()); }
}

/// Mallory's made-up grant to Dan, by F's old keys: at Olga, who had it before the new keys; at Rita, who heard of these first; at who comes new and
/// gets all at once, let in by Olga. Before F's answer, and after.
fn made_up(off: &[Rule]) -> [[(bool, char); 3]; 2] {
    let mut s = S::new(OLGA, off);
    s.give(OLGA, F, Admin, &[ANN, BEN, RITA, MAL]);
    let early = s.at;
    s.give(OLGA, RITA, Write, &[ANN, BEN, RITA, MAL]);
    s.give(OLGA, NEW, Write, &[ANN, BEN]);
    let n = s.g.act(ANN, s.a, Kind::Lower(MAL, None)).map(|_| s.next()).unwrap();
    let l = s.answer();
    let c = s.forge(F, FIRST, early, Kind::Give(DAN, Admin));
    for p in [OLGA, RITA] { let l = if p == OLGA { [c, n] } else { [n, c] }; for x in l { s.hear(p, &[x]); } }
    let all: Vec<Id> = s.all().into_iter().filter(|&x| x != l).collect();
    s.hear(NEW, &all);
    let at = |s: &S| [OLGA, RITA, NEW].map(|p| (s.is(p, DAN) == Admin, s.fork(p)));
    let before = at(&s);
    if off.is_empty() { s.clean(); }
    for p in [OLGA, RITA, NEW] { s.hear(p, &[l]); }
    [before, at(&s)]
}
#[test]
fn what_old_keys_make_up_is_a_fork_until_the_actor_answers() {
    assert_eq!(made_up(&[]), [[(true, 's'), (false, 's'), (false, 'a')], [(false, '-'); 3]]);
    assert_eq!(made_up(&[Rule::Answer])[1][0], (true, 's'));
    assert_eq!(made_up(&[Rule::Side])[0][1], (false, 'a'));
}

/// The founder let F in and left T, F having revoked it or it itself; then its keys changed, and it speaks no more. Rita is let in by F and comes new.
/// `old`: who has the founder's old keys lets her in too. Whether F is an admin for her, and the fork.
fn founder_gone(old: bool, off: &[Rule]) -> (bool, char) {
    // (the founder is F here, whose people lose T; Olga stays)
    let mut s = S::new(F, off);
    s.give(ANN, OLGA, Admin, &[OLGA]);
    s.revoke(OLGA, F, &[ANN]);
    s.give(OLGA, RITA, Write, &[]);
    s.put_out();
    if old { let at = s.at; s.forge(F, FIRST, at, Kind::Give(RITA, Write)); let n = s.w.commits.len() - 1; s.g.w.commits[n].ts = 30; }
    let n = s.next();
    s.hear(OLGA, &[n]);
    s.says(OLGA);
    let all = s.all();
    s.hear(RITA, &all);
    (s.is(RITA, OLGA) == Admin, s.fork(RITA))
}
#[test]
fn a_founder_long_gone_asks_nobody_anything() {
    assert_eq!(founder_gone(false, &[]), (true, '-'));
    assert_eq!(founder_gone(true, &[]), (true, 's'));
    // and where nobody behind the founder is left to speak
    assert_eq!(founder_gone(false, &[Rule::Mine]), (true, 's'));
    assert_eq!(founder_gone(false, &[Rule::Mine, Rule::Newcomer]).1, 'a');
}

/// Mallory, still in, revoked Dan as F. She is put out, and F's keys change where T is not kept (Ben's new node, which then has T). Olga, an admin who was away, or who starts anew, gets
/// all at once. Dan's role at Rita, who had the revoke, and at Olga, before F's people open T and after.
fn away(off: &[Rule]) -> [[Role; 2]; 2] {
    let mut s = S::new(OLGA, off);
    for (a, r) in [(F, Admin), (DAN, Admin), (RITA, Read)] { s.give(OLGA, a, r, &[ANN, RITA, MAL]); }
    let r = s.revoke(MAL, DAN, &[ANN, RITA]);
    // (Ben has never had T)
    let a = s.a;
    s.on(BEN, a, Kind::Lower(MAL, None), &[]);
    let n = s.next();
    s.hear(RITA, &[n]);
    for x in [n, r] { s.hear(OLGA, &[x]); s.says(OLGA); }
    let all = s.all();
    s.hear(RITA, &all);
    let most: Vec<Id> = all.iter().copied().filter(|&c| c != r).collect();
    for l in [&most, &all] { s.hear(BEN, l); s.says(BEN); }
    let all = s.all();
    for p in [RITA, OLGA] { s.hear(p, &all); }
    let before = [RITA, OLGA].map(|p| s.is(p, DAN));
    s.hear(ANN, &all);
    s.says(ANN);
    let all = s.all();
    for p in [RITA, OLGA] { s.hear(p, &all); }
    [before, [RITA, OLGA].map(|p| s.is(p, DAN))]
}
#[test]
fn who_was_away_ends_nothing() {
    assert_eq!(away(&[])[1], [None; 2]);
    assert_eq!(away(&[])[0][0], None);
    for r in [Rule::Alone, Rule::Had] { assert_eq!(away(&[r])[0][0], Admin, "{r:?}"); }
}

/// F revoked Dan, and Olga then lowered F to read, naming that. Who holds F's keys replaces them, by a date before all. Dan's role at Rita and at who comes new.
fn takes_back(off: &[Rule]) -> [(Role, char); 2] {
    let mut s = S::new(OLGA, off);
    for (a, r) in [(F, Admin), (DAN, Admin), (RITA, Read), (NEW, Read)] { s.give(OLGA, a, r, &[ANN, RITA]); }
    s.revoke(ANN, DAN, &[OLGA, RITA]);
    let t = s.t;
    s.on(OLGA, t, Kind::Lower(F, Read), &[ANN, RITA]);
    let n = s.put_out();
    s.g.w.commits[n].ts = 1;
    s.hear(OLGA, &[n]);
    s.says(OLGA);
    let all = s.all();
    for p in [RITA, NEW] { s.hear(p, &all); }
    [RITA, NEW].map(|p| (s.is(p, DAN), s.fork(p)))
}
#[test]
fn a_date_takes_back_nothing_that_a_lowering_names() {
    assert_eq!(takes_back(&[]), [(None, '-'); 2]);
    assert_eq!(takes_back(&[Rule::Immune, Rule::Mine])[1].1, 'a');
}

/// The founder let Dan in, then Rita, then Olga, and revoked Dan. Its keys change, and it does not come back. Rita's new phone gets all: it goes by what let her in, and she is asked about the rest.
#[test]
fn a_new_node_of_an_old_member_is_asked_or_reads_as_she_does() {
    let mut s = S::new(F, &[]);
    for (a, r) in [(DAN, Admin), (RITA, Write), (OLGA, Admin)] { s.give(ANN, a, r, &[RITA]); }
    s.revoke(ANN, DAN, &[RITA]);
    s.put_out();
    let all: Vec<Id> = s.all().into_iter().filter(|&c| s.w.commits[c].on == s.t && !matches!(s.w.commits[c].kind, Kind::Vouch(_)) || s.w.is_next(c)).collect();
    s.g.views.push(View { me: RITA, ..View::default() });
    let phone = s.g.views.len() - 1;
    for p in [RITA, phone] { s.hear(p, &all); }
    let at = [RITA, phone].map(|p| (s.is(p, DAN), s.is(p, OLGA), s.fork(p)));
    assert_eq!(at, [(None, Admin, 's'), (None, None, 'a')]);
}

/// Mallory makes a rival of F's new keys. F then lets Dan in, and writes a text. At Rita, who went by the honest keys first; and at who comes new, let in by F
/// too: whether both count, how many entries are shown, and whether she is asked.
fn rival(off: &[Rule]) -> [(bool, usize, char); 2] {
    let mut s = S::new(OLGA, off);
    for (a, r) in [(F, Admin), (RITA, Read)] { s.give(OLGA, a, r, &[ANN, RITA, MAL]); }
    s.put_out();
    let all = s.all();
    for p in [OLGA, RITA] { s.hear(p, &all); }
    let (a, f) = (s.a, s.f);
    let z = s.g.push(Commit { on: a, author: f, keys: [FIRST].into(), level: Admin, ts: 90, kind: Kind::Next([FIRST].into(), Admin), roles: Set::new(), content: Set::new(), against: Set::new(), path: vec![(MAL, [FIRST].into())], seals: vec![], deputy: Deputy::None, history: true, under: Option::None, tells: vec![], by: MAL });
    for p in [OLGA, RITA, ANN] { s.hear(p, &[z]); }
    let l = [s.give(ANN, NEW, Write, &[RITA]), s.text(ANN, &[RITA])];
    let all = s.all();
    for p in [RITA, NEW] { s.hear(p, &all); }
    [RITA, NEW].map(|p| (l.iter().all(|&c| s.counts(p, c)), s.w.entries(s.view(p), s.t).len(), s.fork(p)))
}
#[test]
fn one_rival_is_one_fork() {
    assert_eq!(rival(&[]), [(true, 1, 's'); 2]);
    assert_eq!(rival(&[Rule::Before])[0].0, false);
    assert!(rival(&[Rule::Line])[0].1 > 1);
}

/// Mallory makes Dan an admin by F's old keys, at Olga alone, who has not heard of the new ones; Olga then lowers F, naming what she has of it. Her list
/// speaks against every succession that it does not name. At Olga, and at Rita, who heard of the new keys first.
fn listed(off: &[Rule], heard: bool) -> [(Role, char); 2] {
    let mut s = S::new(OLGA, off);
    for (a, r) in [(F, Admin), (RITA, Read)] { s.give(OLGA, a, r, &[ANN, RITA]); }
    let n = s.put_out();
    s.hear(RITA, &[n]);
    if heard { s.hear(OLGA, &[n]); }
    let at = s.at;
    let c = s.forge(F, FIRST, at, Kind::Give(DAN, Admin));
    s.hear(OLGA, &[c]);
    s.says(OLGA);
    let t = s.t;
    s.g.act(OLGA, t, Kind::Lower(F, Read)).unwrap();
    let all = s.all();
    for p in [OLGA, RITA] { s.hear(p, &all); s.says(p); }
    s.g.known.clear();
    s.g.check();
    assert_eq!(s.g.faults.iter().any(|f| f.starts_with("out:")), s.fork(RITA) == '-' && s.is(RITA, DAN) == Admin, "{:?}", s.g.faults);
    [OLGA, RITA].map(|p| (s.is(p, DAN), s.fork(p)))
}
#[test]
fn a_list_lets_in_for_good_what_old_keys_made_up() {
    assert_eq!(listed(&[], false), [(Admin, '-'); 2]);
    assert_eq!(listed(&[], true).map(|x| x.0), [None; 2]);
    assert_eq!(listed(&[Rule::Immune], false), [(Admin, 's'), (None, 's')]);
}

/// Mallory, in, signs something as F and keeps it. F's keys change; she vouches for it in her own name, in which she is an admin; Olga revokes her, naming
/// all she had of her. Then it is shown. Whether it counts at Rita.
fn ahead(k: Kind, off: &[Rule]) -> bool {
    let mut s = S::new(OLGA, off);
    for (a, r) in [(F, Admin), (MAL, Admin), (RITA, Read)] { s.give(OLGA, a, r, &[ANN, RITA, MAL]); }
    let at = s.at;
    let text = k == Kind::Text;
    let c = s.forge(F, FIRST, at, k);
    let n = s.put_out();
    let at = s.at;
    let w = s.forge(MAL, FIRST, at, Kind::Vouch(Option::None));
    (if text { &mut s.g.w.commits[w].content } else { &mut s.g.w.commits[w].roles }).insert(c);
    s.g.w.commits[w].against.insert(n);
    let l = (0..w).rev().find(|&c| matches!(s.w.commits[c].kind, Kind::Vouch(Some(_)))).unwrap();
    for p in [OLGA, RITA] { s.hear(p, &[n]); s.hear(p, &[w]); }
    s.revoke(OLGA, MAL, &[RITA]);
    for p in [RITA, OLGA] { s.hear(p, &[c, l]); }
    s.counts(RITA, c)
}
#[test]
fn nothing_named_ahead_counts_but_a_text() {
    for k in [Kind::Give(DAN, Admin), Kind::Lower(RITA, None), Kind::Purge] { assert!(!ahead(k.clone(), &[])); assert!(ahead(k, &[Rule::Wait])); }
    assert!(ahead(Kind::Text, &[]));
}

/// Ben puts Mallory out, replaces F's keys and answers. She lets Dan in by the old keys at Ann, who has not heard, and who puts her out too, replaces the
/// keys and names that, as does Olga. All meet. Dan's role at Olga, and at who comes new.
fn two_answers(off: &[Rule]) -> [Role; 2] {
    let mut s = S::new(OLGA, off);
    for (a, r) in [(F, Admin), (NEW, Read)] { s.give(OLGA, a, r, &[ANN, BEN]); }
    let a = s.a;
    s.on(BEN, a, Kind::Lower(MAL, None), &[]);
    let b: Vec<Id> = s.all();
    let at = s.at;
    let c = s.forge(F, FIRST, at, Kind::Give(DAN, Admin));
    for p in [ANN, OLGA] { s.hear(p, &[c]); }
    let n = s.put_out();
    s.hear(OLGA, &[n]);
    s.says(OLGA);
    s.hear(OLGA, &b);
    s.g.rest(&[ANN, BEN, OLGA]);
    let all = s.all();
    s.hear(NEW, &all);
    [OLGA, NEW].map(|p| s.is(p, DAN))
}
#[test]
fn a_vouch_says_nothing_of_what_its_writer_had_not_heard_of() {
    assert_eq!(two_answers(&[]), [None; 2]);
    assert_eq!(two_answers(&[Rule::Against]), [Admin; 2]);
}

/// Ann and Ben replaced F's keys apart. Ben then writes, holding both. Whether that counts at Olga, who goes by Ann's.
fn each(off: &[Rule]) -> bool {
    let mut s = S::new(OLGA, off);
    s.give(OLGA, F, Admin, &[ANN, BEN]);
    let a = s.a;
    s.on(BEN, a, Kind::Lower(MAL, None), &[]);
    let n = s.put_out();
    s.hear(OLGA, &[n]);
    let l: Vec<Id> = s.view(ANN).held.keys().copied().collect();
    s.hear(BEN, &l);
    let t = s.t;
    let keys = s.signs(BEN, t, Write, Some(F)).unwrap();
    let c = s.draft(BEN, t, keys, Kind::Text);
    let c = s.g.add(BEN, c);
    let all = s.all();
    s.hear(OLGA, &all);
    s.counts(OLGA, c)
}
#[test]
fn who_signs_with_a_key_of_each_end_counts_at_all() { assert!(each(&[]) && !each(&[Rule::Each])); }

/// Who has F's old key has it leave, dated back. F has read, and has answered. F's role and the fork at Rita, who heard of the new keys first, and at who
/// comes new; and there once Olga has let F in anew.
#[test]
fn a_made_up_leave_asks_everybody_new_though_it_is_answered() {
    let mut s = S::new(OLGA, &[]);
    s.give(OLGA, F, Read, &[ANN, RITA]);
    let at = s.at;
    for p in [RITA, NEW] { s.give(OLGA, p, Read, &[ANN, RITA]); }
    let n = s.put_out();
    let c = s.forge(F, FIRST, at, Kind::Lower(F, None));
    for p in [OLGA, RITA] { s.hear(p, &[n]); s.hear(p, &[c]); }
    s.hear(ANN, &[c]);
    s.says(ANN);
    let all = s.all();
    for p in [OLGA, RITA, NEW] { s.hear(p, &all); }
    assert_eq!([RITA, NEW].map(|p| (s.is(p, F), s.fork(p))), [(Read, 's'), (Read, 'a')]);
    // the way out is an admin's: to put F out and let it in again
    s.revoke(OLGA, F, &[]);
    s.give(OLGA, F, Read, &[]);
    let all = s.all();
    s.hear(NEW, &all);
    assert_eq!((s.is(NEW, F), s.fork(NEW)), (Read, 's'));
}

/// The phone reaches Olga's node before the new keys do: it lets Dan in and revokes her, naming her grant of F. Dan's role there and hers, once the keys
/// have come, and once F's answer has.
#[test]
fn a_lost_phone_puts_out_who_has_not_heard_until_the_actor_answers() {
    let mut s = S::new(OLGA, &[]);
    let g = s.give(OLGA, F, Admin, &[ANN]);
    let n = s.put_out();
    let at = s.at;
    let l = [s.forge(F, FIRST, at, Kind::Give(DAN, Admin)), s.forge(F, FIRST, at, Kind::Lower(OLGA, None))];
    s.g.w.commits[l[1]].roles.insert(g);
    s.hear(OLGA, &l);
    s.hear(OLGA, &[n]);
    s.says(OLGA);
    assert_eq!((s.is(OLGA, DAN), s.is(OLGA, OLGA), s.fork(OLGA)), (Admin, None, 's'));
    let a = s.answer();
    s.hear(OLGA, &[a]);
    assert_eq!((s.is(OLGA, DAN), s.is(OLGA, OLGA), s.fork(OLGA)), (None, Admin, '-'));
}

/// Mallory shows Ben what she signs as F by keys that Ann's succession has replaced; Ben, who has not heard, had put Ann out, so Ann's revoke of her falls for him and
/// she is in. His node speaks for what she writes, as its author is in. Then somebody who had Ann's revoke in time vouches for it, and Mallory is out for
/// everybody. What she wrote meanwhile: whether it counts at Rita, who heard of Ann's keys first, and the fork.
#[test]
fn a_vouch_for_who_is_in_outlives_her_being_in() {
    let mut s = S::new(OLGA, &[]);
    for (a, r) in [(F, Admin), (DAN, Read), (RITA, Read)] { s.give(OLGA, a, r, &[ANN, BEN, RITA, MAL]); }
    let a = s.a;
    s.on(ANN, a, Kind::Give(RITA, Admin), &[BEN, RITA, MAL]);
    let m = s.g.act(ANN, a, Kind::Lower(MAL, None)).unwrap();
    let n = s.next();
    s.g.hear(RITA, &[m]);
    s.g.act(BEN, a, Kind::Lower(ANN, None)).unwrap();
    let b = s.next();
    s.hear(BEN, &[m, n]);
    let at = s.at;
    let c = s.forge(F, FIRST, at, Kind::Give(DAN, Admin));
    s.hear(BEN, &[c]);
    s.says(BEN);
    s.hear(RITA, &[n, b]);
    s.g.rest(&[BEN, RITA, OLGA]);
    assert_eq!((s.counts(OLGA, c), s.fork(OLGA), [BEN, RITA].map(|p| s.role(p, a, MAL))), (true, '-', [None, None]));
}

/// Mallory writes as F by the old keys at Olga, who has not heard. The new keys come, and Olga compacts. Whether the text shows at Rita, who heard of them first.
fn folded(off: &[Rule]) -> bool {
    let mut s = S::new(OLGA, off);
    for (a, r) in [(F, Admin), (RITA, Read)] { s.give(OLGA, a, r, &[ANN, RITA]); }
    let n = s.put_out();
    let at = s.at;
    let c = s.forge(F, FIRST, at, Kind::Text);
    s.hear(OLGA, &[c]);
    s.hear(OLGA, &[n]);
    assert!(s.counts(OLGA, c));
    let t = s.t;
    s.g.compact(OLGA, t).unwrap();
    let all = s.all();
    s.hear(RITA, &[n]);
    s.hear(RITA, &all);
    s.view(RITA).now().things[t].shows(&s.w, c)
}
#[test]
fn a_snapshot_takes_in_nothing_late() { assert!(!folded(&[]) && folded(&[Rule::Guard])); }

/// Content had before the new keys shows on, and is out of view only for who comes new, until F names it.
#[test]
fn a_text_stays_in_view_where_it_was_had() {
    let mut s = S::new(OLGA, &[]);
    for (a, r) in [(F, Admin), (RITA, Read), (NEW, Read)] { s.give(OLGA, a, r, &[ANN, RITA]); }
    let c = s.text(ANN, &[RITA]);
    let n = s.put_out();
    let l = s.answer();
    let all: Vec<Id> = s.all().into_iter().filter(|&x| x != l).collect();
    s.hear(RITA, &[n]);
    s.hear(NEW, &all);
    assert_eq!([RITA, NEW].map(|p| (s.counts(p, c), s.fork(p))), [(true, 's'), (false, 's')]);
    for p in [RITA, NEW] { s.hear(p, &[l]); }
    assert_eq!([RITA, NEW].map(|p| (s.counts(p, c), s.fork(p))), [(true, '-'); 2]);
}

/// Ann revoked Dan as F, which Olga had in time, and F's keys change. Ben's node, behind F too, had T and not that revoke, and answers. Dan's role at Rita.
fn overridden(off: &[Rule]) -> Role {
    let mut s = S::new(OLGA, off);
    for (a, r) in [(F, Admin), (DAN, Admin), (RITA, Read)] { s.give(OLGA, a, r, &[MAL, BEN, RITA]); }
    s.revoke(MAL, DAN, &[OLGA]);
    let a = s.a;
    s.on(BEN, a, Kind::Lower(MAL, None), &[]);
    let n = s.next();
    s.hear(OLGA, &[n]);
    s.says(OLGA);
    let all = s.all();
    s.hear(RITA, &all);
    s.is(RITA, DAN)
}
#[test]
fn a_vouch_overrides_an_answer() { assert_eq!(overridden(&[]), None); }

/// F let Rita in and left, naming that; then its keys changed. Somebody behind it answers with no name. Whether Rita is in at Olga, who had all.
fn answers_after_leaving(off: &[Rule]) -> Role {
    let mut s = S::new(F, off);
    s.give(ANN, OLGA, Admin, &[OLGA]);
    s.give(ANN, RITA, Write, &[OLGA]);
    let (t, f) = (s.t, s.f);
    let c = s.g.act_as(ANN, t, Kind::Lower(f, None), Some(f)).unwrap();
    s.hear(OLGA, &[c]);
    let n = s.put_out();
    s.hear(OLGA, &[n]);
    let keys = SignsAs { actor: f, keys: [n].into(), level: Admin, path: vec![(ANN, [FIRST].into())] };
    let mut l = s.draft(ANN, t, keys, Kind::Vouch(Some(n)));
    l.against.insert(n);
    let l = s.g.push(l);
    s.hear(OLGA, &[l]);
    s.is(OLGA, RITA)
}
#[test]
fn who_has_left_ends_nothing() { assert_eq!((answers_after_leaving(&[]), answers_after_leaving(&[Rule::Rests])), (Write, None)); }

/// Ben, still in, has not heard of F's new keys and writes by the old ones. Ann meets that later. Whether it counts at Rita, who heard of the keys first.
fn late(off: &[Rule]) -> bool {
    let mut s = S::new(OLGA, off);
    for (a, r) in [(F, Admin), (RITA, Read)] { s.give(OLGA, a, r, &[ANN, BEN, RITA]); }
    let n = s.put_out();
    s.hear(RITA, &[n]);
    let c = s.text(BEN, &[ANN, RITA]);
    let all = s.all();
    s.hear(RITA, &all);
    s.counts(RITA, c)
}
#[test]
fn what_somebody_in_wrote_is_named_whenever_it_comes() { assert!(late(&[]) && !late(&[Rule::Inner])); }

/// Alice (Ann) and Eve (Mallory) put each other out of A. Ben hears Ann first and Rita Mallory, both behind F. Dan, let in by one side, replaces F's keys, and is put out there.
/// All meet. What goes wrong with the keys.
fn beside_a_fork(off: &[Rule]) -> Vec<String> {
    let mut s = S::new(OLGA, off);
    s.g.bad.clear();
    let a = s.a;
    for p in [RITA, DAN] { s.on(ANN, a, Kind::Give(p, Admin), &[BEN, RITA, MAL, DAN]); }
    let all = s.all();
    for p in [BEN, RITA, MAL, DAN] { s.hear(p, &all); }
    s.on(ANN, a, Kind::Lower(MAL, None), &[BEN]);
    s.g.act(MAL, a, Kind::Lower(ANN, None)).unwrap();
    s.g.tell(MAL, &[RITA]);
    s.g.tell(ANN, &[BEN]);
    // Dan replaces them too, for a reason of his own: he puts out nobody that Ann has
    s.g.tell(ANN, &[DAN]);
    s.g.act(DAN, a, Kind::Give(NEW, Admin)).unwrap();
    s.g.act(DAN, a, Kind::Lower(NEW, None)).unwrap();
    let n = s.next();
    s.hear(OLGA, &[n]);
    s.g.act(ANN, a, Kind::Lower(DAN, None)).unwrap();
    s.g.act(RITA, a, Kind::Lower(DAN, None)).unwrap();
    s.g.rest(&[OLGA, ANN, BEN, RITA, MAL]);
    // (each side has keys of its own, so nobody who is in by their own side is without)
    for p in [ANN, BEN, RITA, MAL] { let v = s.view(p); let ring = s.w.ring(p, v.held.keys().copied()); if !s.w.goes(v, a, F).0.iter().any(|&e| s.w.opens(&ring, F, e, Admin)) { s.g.faults.push("without".into()); } }
    s.g.faults.iter().map(|f| f.split(':').next().unwrap().to_string()).collect::<std::collections::BTreeSet<_>>().into_iter().collect()
}
#[test]
fn each_side_replaces_by_its_own_reading() {
    assert_eq!(beside_a_fork(&[]), Vec::<String>::new());
    assert_eq!((beside_a_fork(&[Rule::Replace]), beside_a_fork(&[Rule::Aside])), (vec!["end".to_string()], vec!["without".to_string()]));
}

/// Mallory makes Dan an admin by F's old keys, after the new ones are made and before Olga has heard of them. She is an admin. Whether Dan is in at Rita, once Olga and F have spoken.
fn in_time(off: &[Rule]) -> Role {
    let mut s = S::new(OLGA, off);
    for (a, r) in [(F, Admin), (RITA, Read)] { s.give(OLGA, a, r, &[ANN, RITA]); }
    let n = s.put_out();
    let at = s.at;
    let c = s.forge(F, FIRST, at, Kind::Give(DAN, Admin));
    for x in [c, n] { s.hear(OLGA, &[x]); s.says(OLGA); }
    let all = s.all();
    s.hear(RITA, &all);
    s.is(RITA, DAN)
}
#[test]
fn nobody_speaks_for_what_came_after_the_date_of_the_change() { assert_eq!((in_time(&[]), in_time(&[Rule::InTime])), (None, Admin)); }

/// Mallory makes Dan an admin by F's old keys, and he lets in who comes new, who has a role on no other side: she takes that side, unasked. It is shown.
#[test]
fn whom_a_made_up_admin_lets_in_goes_by_what_made_it() {
    let mut s = S::new(OLGA, &[]);
    s.give(OLGA, F, Admin, &[ANN]);
    let n = s.put_out();
    let at = s.at;
    let c = s.forge(F, FIRST, at, Kind::Give(DAN, Admin));
    let g = s.forge(DAN, FIRST, at + 1, Kind::Give(NEW, Read));
    let g0 = (0..c).find(|&c| matches!(s.w.commits[c].kind, Kind::Give(F, _))).unwrap();
    s.hear(NEW, &[g0, n, c, g]);
    assert_eq!((s.is(NEW, DAN), s.fork(NEW)), (Admin, 's'));
}

/// Ben puts Mallory out of A and she him, and Ann, who hears hers first, replaces F's keys, which are then open to Mallory though Ann had heard of Ben's revoke. Rita had that in time and
/// vouches for it, which ends the fork: nobody is on Mallory's side any more. What goes wrong with the keys.
fn a_side_that_is_gone(off: &[Rule]) -> bool {
    let mut s = S::new(OLGA, off);
    s.g.bad.clear();
    let a = s.a;
    for p in [RITA, DAN] { s.on(ANN, a, Kind::Give(p, Admin), &[BEN, RITA, MAL, DAN]); }
    let all = s.all();
    for p in [BEN, RITA, MAL, DAN] { s.hear(p, &all); }
    let b = s.g.act(BEN, a, Kind::Lower(MAL, None)).unwrap();
    s.g.hear(RITA, &[b]);
    s.g.act(MAL, a, Kind::Lower(BEN, None)).unwrap();
    s.g.tell(MAL, &[ANN]);
    s.g.hear(ANN, &[b]);
    s.g.act(ANN, a, Kind::Lower(DAN, None)).unwrap();
    let n = s.next();
    s.hear(OLGA, &[n]);
    s.g.act(ANN, a, Kind::Lower(BEN, None)).unwrap();
    s.g.rest(&[OLGA, ANN, RITA]);
    assert_eq!([ANN, RITA].map(|p| s.role(p, a, MAL)), [None, None]);
    s.g.faults.iter().any(|f| f.starts_with("end"))
}
#[test]
fn an_end_is_another_sides_only_while_there_is_one() { assert!(!a_side_that_is_gone(&[]) && a_side_that_is_gone(&[Rule::Lasts])); }

/// Olga revokes Dan, which Rita hears. Dan, out, revokes Ben by whatever date. Olga and Ben, neither having heard of the other, revoke each other, and that comes to Rita at once. Ben's side cannot
/// hold: were his revoke of Olga to stand, hers of Dan would fall, and Dan's of Ben stand. So it is no fork for anybody, whatever they had trusted. Who is in, and the fork, at Rita and who comes new.
fn no_side(off: &[Rule], ts: u64) -> [(Role, Role, char); 2] {
    let mut s = S::new(OLGA, off);
    for (a, r) in [(BEN, Admin), (DAN, Admin), (RITA, Read), (NEW, Read)] { s.give(OLGA, a, r, &[BEN, RITA]); }
    s.revoke(OLGA, DAN, &[RITA]);
    let d = s.forge(DAN, FIRST, s.at + ts, Kind::Lower(BEN, None));
    s.hear(RITA, &[d]);
    let t = s.t;
    s.g.act(OLGA, t, Kind::Lower(BEN, None)).unwrap();
    s.g.act(BEN, t, Kind::Lower(OLGA, None)).unwrap();
    let all = s.all();
    for p in [RITA, NEW] { s.hear(p, &all); }
    s.g.check();
    assert_eq!(s.g.faults.is_empty(), off.is_empty(), "{:?}", s.g.faults);
    [RITA, NEW].map(|p| (s.is(p, OLGA), s.is(p, BEN), s.fork(p)))
}
#[test]
fn a_side_that_cannot_hold_is_offered_to_nobody() {
    for ts in [0, 20] {
        assert_eq!(no_side(&[], ts), [(Admin, None, '-'); 2]);
        assert_eq!(no_side(&[Rule::Last], ts)[0].2, 'a');
    }
}

/// Ann puts Mallory out, who only wrote behind F: F's keys for write and read change, and the key for admin stays. F had let Rita in and written a text. What is asked about these at Olga.
fn levels(off: &[Rule]) -> [usize; 2] {
    let mut s = S::new(OLGA, off);
    let a = s.a;
    s.on(ANN, a, Kind::Lower(MAL, Write), &[BEN, MAL]);
    s.give(OLGA, F, Admin, &[ANN, BEN]);
    let g = s.give(ANN, RITA, Read, &[OLGA]);
    let c = s.text(ANN, &[OLGA]);
    s.on(ANN, a, Kind::Lower(MAL, None), &[]);
    let n = s.next();
    assert!(matches!(s.w.commits[n].kind, Kind::Next(_, Write)));
    let all: Vec<Id> = s.all().into_iter().filter(|&x| s.w.commits[x].on == a).collect();
    s.hear(OLGA, &all);
    [g, c].map(|c| s.view(OLGA).now().things[s.t].asks[&c].iter().filter(|&&s| s == n).count())
}
#[test]
fn a_write_succession_asks_nothing_of_what_the_admin_key_signed() { assert_eq!((levels(&[]), levels(&[Rule::Level])), ([0, 1], [1, 1])); }

/// Mallory had write behind F and is out. By the old key for write she makes up a grant of F's, a vouch for one that the old admin key made up, and a text. What counts at Rita, who had not heard of the
/// new keys.
#[test]
fn a_key_for_write_signs_no_more_than_write() {
    let mut s = S::new(OLGA, &[]);
    for (a, r) in [(F, Admin), (RITA, Read)] { s.give(OLGA, a, r, &[ANN, RITA]); }
    let at = s.at;
    let l: Vec<Id> = [Kind::Give(DAN, Admin), Kind::Lower(F, None), Kind::Text].into_iter().map(|k| { let c = s.forge(F, FIRST, at, k); s.g.w.commits[c].level = Write; c }).collect();
    let n = s.put_out();
    let c = s.forge(F, FIRST, at, Kind::Give(DAN, Admin));
    let w = s.forge(F, n, at + 9, Kind::Vouch(Option::None));
    (s.g.w.commits[w].level, s.g.w.commits[w].roles, s.g.w.commits[w].against) = (Write, [c].into(), [n].into());
    s.hear(RITA, &l);
    assert_eq!(l.iter().map(|&c| s.counts(RITA, c)).collect::<Vec<_>>(), [false, false, true]);
    s.hear(RITA, &[n]);
    s.hear(RITA, &[c, w]);
    assert_eq!(s.is(RITA, DAN), None);
}

/// X, with Ann and Ben as admins, and its actor F; Y, with Olga and F as admins, and its actor H, which writes X. As F, Ben puts Olga out of Y and replaces H's keys; Ann, who has
/// not heard of that, has F leave Y. Her list cannot name Ben's revoke, so this falls with the leave: Olga is in and F is out, and the newest keys of H are for F alone.
fn crossed(off: &[Rule]) -> (Game, [Thing; 2], [Actor; 2]) {
    let mut g = Game::new(5);
    g.w.off = off.to_vec();
    let x = g.thing(ANN);
    let f = g.actor(ANN, x);
    let y = g.thing(OLGA);
    let h = g.actor(OLGA, y);
    g.act(ANN, x, Kind::Give(BEN, Admin)).unwrap();
    g.act(ANN, x, Kind::Give(h, Write)).unwrap();
    g.tell(ANN, &[OLGA]);
    g.act(OLGA, y, Kind::Give(f, Admin)).unwrap();
    for _ in 0..2 { g.tell(OLGA, &[ANN, BEN]); g.tell(ANN, &[OLGA, BEN]); }
    assert!(g.faults.is_empty(), "{:?}", g.faults);
    g.act_as(BEN, y, Kind::Lower(OLGA, None), Some(f)).unwrap();
    g.act_as(ANN, y, Kind::Lower(f, None), Some(f)).unwrap();
    g.rest(&[ANN, BEN, OLGA]);
    (g, [x, y], [f, h])
}
/// Ben made the newest keys of H, and hears that he is out. He seals them to Olga, who goes on from them, and whoever is outside of Y goes on with her. Without that Ann and he stay with his, as they had these first, seal
/// F's to them, and Olga, who is in and writes X as H, holds no key of F's.
#[test]
fn crossed_revokes_leave_nobody_in_without_a_key() {
    let (g, [x, y], [f, h]) = crossed(&[]);
    assert_eq!((g.role(OLGA, y, OLGA), g.role(OLGA, y, f), &g.faults), (Admin, None, &vec![]));
    let ends = |g: &Game| [ANN, BEN, OLGA].map(|p| g.w.goes(g.view(p), x, h).0);
    assert!(ends(&g).iter().all(|e| *e == ends(&g)[0]));
    // (she lets nobody out open anything)
    assert!([ANN, BEN].iter().all(|&p| !g.w.opens(&g.w.ring(p, 0..g.w.commits.len()), h, *ends(&g)[0].first().unwrap(), Read)));
    let holds = |g: &Game| g.w.goes(g.view(OLGA), x, f).0.iter().any(|&e| g.w.opens(&g.w.ring(OLGA, g.view(OLGA).held.keys().copied()), f, e, Write));
    assert!(holds(&g) && !holds(&crossed(&[Rule::Hands]).0));
}

/// X with an actor F, Y with an actor H; Ann is an admin of both, and each of the others. H has `role` on X, and F on Y where `both`.
fn nested(both: bool, off: &[Rule]) -> (Game, [Thing; 2], [Actor; 2]) {
    let mut g = Game::new(5);
    g.w.off = off.to_vec();
    let x = g.thing(ANN);
    let f = g.actor(ANN, x);
    let y = g.thing(ANN);
    let h = g.actor(ANN, y);
    for p in [BEN, OLGA] { g.act(ANN, x, Kind::Give(p, Admin)).unwrap(); }
    for p in [OLGA, DAN - 1] { g.act(ANN, y, Kind::Give(p, Admin)).unwrap(); }
    g.act(ANN, x, Kind::Give(h, Admin)).unwrap();
    if both { g.act(ANN, y, Kind::Give(f, Admin)).unwrap(); }
    g.tell(ANN, &[BEN, OLGA, DAN - 1]);
    (g, [x, y], [f, h])
}
/// Ann puts Ben out of X. F's keys change, then H's, whose seed went to these, and there it ends.
fn round(off: &[Rule]) -> bool {
    let (mut g, [x, _], _) = nested(true, off);
    g.act(ANN, x, Kind::Lower(BEN, None)).unwrap();
    if g.faults.is_empty() { g.rest(&[ANN, OLGA, DAN - 1]); }
    g.faults.is_empty()
}
#[test]
fn two_things_with_roles_on_each_other_come_to_rest() { assert!(round(&[]) && !round(&[Rule::Sound])); }

/// Somebody is put out of Y and Ben out of X, by who had no time to replace any keys. Ann hears both at once. Whether she seals F's new keys to H's old ones, which the first still opens.
fn both_at_once(off: &[Rule]) -> bool {
    let (mut g, [x, y], _) = nested(false, off);
    let l = [(y, DAN - 1), (x, BEN)].map(|(t, a)| { let s = g.signs(OLGA, t, Admin, Some(OLGA)).unwrap(); let c = g.draft(OLGA, t, s, Kind::Lower(a, None)); g.push(c) });
    g.hear(ANN, &l);
    g.says(ANN);
    g.faults.iter().any(|f| f.starts_with("seal"))
}
#[test]
fn nobody_seals_to_a_key_that_is_due_itself() { assert!(!both_at_once(&[]) && both_at_once(&[Rule::Sound])); }

/// X with an actor F, behind which are Ann and Mallory; Y with an actor H, behind which is Olga. Each has a role on the other thing, F only to read Y. Ann puts Mallory out and replaces F's keys. H's
/// were sealed to F's old ones, so Mallory opens them, and the new ones of F may not go to H until somebody of Y's has replaced its keys. Ann is the only one who holds them, and is lost before that.
fn lost_between(ann_stays: bool, off: &[Rule]) -> (Vec<String>, bool) {
    let mut g = Game::new(5);
    g.w.off = off.to_vec();
    g.bad = [MAL].into();
    let x = g.thing(ANN);
    let f = g.actor(ANN, x);
    let y = g.thing(OLGA);
    let h = g.actor(OLGA, y);
    g.act(ANN, x, Kind::Give(MAL, Admin)).unwrap();
    g.act(ANN, x, Kind::Give(h, Admin)).unwrap();
    g.tell(ANN, &[OLGA]);
    g.act(OLGA, y, Kind::Give(f, Read)).unwrap();
    for _ in 0..2 { g.tell(OLGA, &[ANN, MAL]); g.tell(ANN, &[OLGA, MAL]); }
    g.act(ANN, x, Kind::Lower(MAL, None)).unwrap();
    if !off.is_empty() { return (g.faults, false); }
    g.tell(ANN, &[OLGA]);
    g.rest(if ann_stays { &[ANN, OLGA] } else { &[OLGA] });
    let (w, v) = (&g.w, g.view(OLGA));
    let ring = w.ring(OLGA, v.held.keys().copied());
    (g.faults.clone(), v.now().mine[&f] == Admin && w.goes(v, x, f).0.iter().any(|&e| w.opens(&ring, f, e, Admin)))
}
#[test]
fn who_is_in_by_the_other_thing_alone_waits_for_the_revoker() {
    assert_eq!(lost_between(true, &[]), (vec![], true));
    assert_eq!(lost_between(false, &[]), (vec![], false));
    // the other way, she would seal them to keys that Mallory opens
    assert!(lost_between(false, &[Rule::Sound]).0.iter().any(|f| f.starts_with("seal")));
}

/// Ann and Olga are behind F and behind H, which has a role on X; neither has heard that the other puts them out of Y. So there is a fork of Y, and each side has its own keys of H. X is not forked, and F has one set of
/// keys, sealed to both ends of H's: who H is, is open on X until that fork ends. `both`: F has a role on Y too. `third`: one whom both sides have put out of Y before, or whom each puts out after, with Ann lost before she
/// replaces any keys (3) or not (2); or Olga alone puts out (4). What goes wrong.
fn one_actor_for_two_sides(both: bool, third: u8, off: &[Rule]) -> Vec<String> {
    let (mut g, [x, y], _) = nested(both, off);
    const P: Person = DAN - 1;
    // (the third is on X by H alone)
    if third > 0 { g.act(ANN, x, Kind::Lower(P, None)); }
    if third == 1 { g.act(ANN, y, Kind::Lower(P, None)).unwrap(); g.tell(ANN, &[OLGA]); }
    g.act(ANN, y, Kind::Lower(OLGA, None)).unwrap();
    g.act_as(OLGA, y, Kind::Lower(ANN, None), Some(OLGA)).unwrap();
    g.rest(&[ANN, OLGA]);
    if third == 2 {
        for p in [ANN, OLGA] { g.act_as(p, y, Kind::Lower(P, None), Some(p)).unwrap(); }
        g.rest(&[ANN, OLGA]);
    }
    if third == 4 {
        g.act_as(OLGA, y, Kind::Lower(P, None), Some(OLGA)).unwrap();
        g.rest(&[ANN, OLGA]);
    }
    if third == 3 {
        let s = g.signs(ANN, y, Admin, Some(ANN)).unwrap();
        let c = g.draft(ANN, y, s, Kind::Lower(P, None));
        let c = g.push(c);
        g.act_as(OLGA, y, Kind::Lower(P, None), Some(OLGA)).unwrap();
        g.rest(&[ANN, OLGA]);
        g.hear(OLGA, &[c]);
        g.rest(&[OLGA]);
    }
    if std::env::var_os("DUMP").is_some() { g.dump(); }
    // who is out on every side opens no end of F's keys
    let f = g.w.behind.iter().position(|b| *b == Some(x)).unwrap();
    if (1..4).contains(&third) {
        let ring = g.w.ring(P, 0..g.w.commits.len());
        for &p in if third == 3 { &[OLGA][..] } else { &[ANN, OLGA] } { for e in g.w.goes(g.view(p), x, f).0 { if g.w.opens(&ring, f, e, Read) { g.faults.push("open: to who is out on every side".into()); } } }
    }
    g.faults
}
#[test]
fn two_sides_behind_one_actor_come_to_rest() {
    assert_eq!(one_actor_for_two_sides(false, 0, &[Rule::Left]), ["rest: never"]);
    for both in [false, true] {
        for third in [0, 1, 2, 3, 4] { assert_eq!(one_actor_for_two_sides(both, third, &[]), Vec::<String>::new(), "{both} {third}"); }
    }
}

/// Mallory is out of Y for everybody, and makes a rival of H's keys from the old ones. Ben, on X and not on Y, hears that first, and seals F's keys to it. Whether she opens an end of F's once all have met.
fn rival_of_nobodys_side(off: &[Rule]) -> (bool, Vec<String>) {
    let (mut g, [x, y], [f, h]) = nested(false, off);
    const P: Person = DAN - 1;
    g.bad = [P].into();
    let (n, at) = (g.w.commits.len(), g.at);
    let z = g.push(Commit { on: y, author: h, keys: [FIRST].into(), level: Admin, ts: at, kind: Kind::Next([FIRST].into(), Admin), roles: Set::new(), content: Set::new(), against: Set::new(), path: vec![(P, [FIRST].into())], seals: vec![Seal { of: h, set: n, role: Admin, had: Admin, to: P, ends: [FIRST].into() }], deputy: Deputy::None, history: true, under: Option::None, tells: vec![], by: P });
    g.hear(BEN, &[z]);
    g.says(BEN);
    g.tell(BEN, &[ANN, OLGA]);
    let was = g.w.opens(&g.w.ring(P, 0..g.w.commits.len()), f, g.w.goes(g.view(BEN), x, f).0.into_iter().max_by_key(|&e| (e != FIRST, e)).unwrap(), Read);
    assert!(was);
    g.act(ANN, y, Kind::Lower(P, None)).unwrap();
    g.rest(&[ANN, BEN, OLGA]);
    let ring = g.w.ring(P, 0..g.w.commits.len());
    (g.w.goes(g.view(BEN), x, f).0.iter().any(|&e| g.w.opens(&ring, f, e, Read)), g.faults)
}
#[test]
fn a_rival_end_of_nobodys_side_opens_nothing() {
    assert_eq!(rival_of_nobodys_side(&[]), (false, vec![]));
}

/// Ann and Olga put each other out of Y. Somebody third behind H hears both at once, and has no side: to them both are in. Were they to seal each side's keys to the other, each would replace its own again, for ever.
fn without_a_side(off: &[Rule]) -> Vec<String> {
    let (mut g, [_, y], _) = nested(false, off);
    g.act(ANN, y, Kind::Lower(OLGA, None)).unwrap();
    g.act_as(OLGA, y, Kind::Lower(ANN, None), Some(OLGA)).unwrap();
    let l: Set = [ANN, OLGA].iter().flat_map(|&p| g.view(p).held.keys().copied().collect::<Vec<_>>()).collect();
    g.hear(DAN - 1, &l.into_iter().collect::<Vec<_>>());
    assert!(g.view(DAN - 1).now().pending.contains(&y));
    g.rest(&[ANN, OLGA, DAN - 1]);
    g.faults
}
#[test]
fn who_has_no_side_adds_to_none() {
    assert_eq!(without_a_side(&[Rule::Left]), ["rest: never"]);
    // (the third is on X by H alone: the price of the rule)
    assert_eq!(without_a_side(&[]), ["keys: 4 has Admin behind 5, and holds no key of it for that"]);
}

/// When honest people alone have who comes new asked (issues/let-in-by-who-had-not-heard.md). Olga minted T, unless F did, and F let Rita in there. Then F's keys change, and NEW, let in by Olga or by F, gets all there is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Spoke { Nobody, Actor, AdminInTime, AdminLate }
fn grants_in_question(spoke: Spoke) -> char {
    let mut s = S::new(OLGA, &[]);
    s.give(OLGA, F, Admin, &[ANN]);
    s.give(OLGA, NEW, Read, &[ANN]);
    let g = s.give(ANN, RITA, Read, if spoke == Spoke::AdminInTime { &[OLGA] } else { &[] });
    let n = s.put_out();
    let l = s.answer();
    match spoke {
        Spoke::AdminInTime => { s.hear(OLGA, &[n]); s.says(OLGA); }
        Spoke::AdminLate => { s.hear(OLGA, &[g, n]); s.says(OLGA); }
        _ => {}
    }
    let all: Vec<Id> = s.all().into_iter().filter(|&c| spoke == Spoke::Actor || c != l).collect();
    s.hear(NEW, &all);
    s.fork(NEW)
}
#[test]
fn a_grant_by_replaced_keys_asks_until_the_actor_or_an_admin_who_had_it_speaks() {
    assert_eq!([Spoke::Nobody, Spoke::Actor, Spoke::AdminInTime, Spoke::AdminLate].map(grants_in_question), ['a', '-', '-', 'a']);
}

/// F leaves T, and its keys change later. Olga had heard of the leave before that, or hears of both at once; in the end she puts F out herself. The fork at who comes new.
fn honest_leave(in_time: bool, ends: bool, off: &[Rule]) -> char {
    let mut s = S::new(OLGA, off);
    s.give(OLGA, F, Admin, &[ANN]);
    s.give(OLGA, NEW, Read, &[ANN]);
    let (t, f) = (s.t, s.f);
    let c = s.g.act_as(ANN, t, Kind::Lower(f, None), Some(f)).unwrap();
    if in_time { s.hear(OLGA, &[c]); }
    let n = s.put_out();
    s.hear(OLGA, &[c, n]);
    s.says(OLGA);
    if ends {
        // (she is asked too, and says that F is out; then she puts it out, whatever became of the leave)
        let s1 = SignsAs { actor: OLGA, keys: [FIRST].into(), level: Admin, path: vec![] };
        let c = s.draft(OLGA, t, s1, Kind::Lower(f, None));
        s.g.at += 1;
        let c = Commit { ts: s.at, ..c };
        s.g.add(OLGA, c);
    }
    let all = s.all();
    s.hear(NEW, &all);
    s.fork(NEW)
}
#[test]
fn an_honest_leave_asks_nobody() {
    let all = |off: &[Rule]| [(true, false), (false, false), (false, true)].map(|(a, b)| honest_leave(a, b, off));
    assert_eq!((all(&[]), all(&[Rule::Mine])), (['-'; 3], ['-', 'a', 's']));
}

/// F let Olga in, its keys changed, it answered, and Olga lowers it: having heard of that, or not. Where not, her lowering does not list F's answer, and all else that speaks for her rests on F's grant of her, by replaced keys. F minted T, or Rita
/// did, who had that grant in time. The fork at NEW, let in by Olga.
fn lowered_by_whom_it_let_in(heard: bool, other: bool, off: &[Rule]) -> char {
    let mut s = S::new(if other { RITA } else { F }, off);
    if other { s.give(RITA, F, Admin, &[ANN]); }
    let g = s.give(ANN, OLGA, Admin, &[OLGA, RITA]);
    let n = s.put_out();
    let l = s.answer();
    if heard { s.hear(OLGA, &[n, l]); }
    if other { let r = s.g.w.commits.iter().position(|c| c.author == RITA).unwrap(); s.hear(OLGA, &[r, g]); }
    s.revoke(OLGA, F, &[]);
    s.give(OLGA, NEW, Read, &[]);
    let all = s.all();
    s.hear(OLGA, &all);
    s.says(OLGA);
    if other { s.hear(RITA, &[n]); s.says(RITA); }
    let all = s.all();
    s.hear(NEW, &all);
    s.fork(NEW)
}
#[test]
fn who_is_let_in_by_one_who_lowered_who_let_them_in_is_not_asked() {
    let all = |off: &[Rule]| [(true, false), (false, false), (false, true)].map(|(a, b)| lowered_by_whom_it_let_in(a, b, off));
    assert_eq!((all(&[]), all(&[Rule::Mine])), (['-'; 3], ['-', 'a', '-']));
}

/// Mallory, an admin, revokes Dan, which makes a new data key of T. Ben (here Rita, who writes) writes under it. Olga revokes Mallory, not having heard of that, so Mallory's revoke falls and the text is read. Then Mallory shows a revoke of Olga that she had kept back. Whether the text
/// is still read, at Olga and at its writer, before that and after.
fn under_a_key_of_theirs(off: &[Rule]) -> [[bool; 2]; 2] {
    let mut s = S::new(OLGA, off);
    s.g.data = true;
    for (a, r) in [(MAL, Admin), (DAN, Read), (RITA, Write)] { s.give(OLGA, a, r, &[RITA, MAL]); }
    let k = s.revoke(MAL, DAN, &[RITA]);
    let c = s.text(RITA, &[]);
    assert_eq!(s.w.commits[c].under, Some(k));
    let at = s.at;
    let x = s.forge(MAL, FIRST, at, Kind::Lower(OLGA, None));
    s.g.w.commits[x].roles = (0..k).filter(|&c| matches!(s.w.commits[c].kind, Kind::Give(..)) && s.w.commits[c].on == s.t).collect();
    s.revoke(OLGA, MAL, &[]);
    let all: Vec<Id> = s.all().into_iter().filter(|&c| c != x).collect();
    for p in [OLGA, RITA] { s.hear(p, &all); s.says(p); }
    let was = [OLGA, RITA].map(|p| s.w.shows(s.view(p), c));
    for p in [OLGA, RITA] { s.hear(p, &[x]); s.says(p); }
    [was, [OLGA, RITA].map(|p| s.w.shows(s.view(p), c))]
}
#[test]
fn a_made_up_fork_hides_no_text() { assert_eq!((under_a_key_of_theirs(&[]), under_a_key_of_theirs(&[Rule::Under])), ([[true; 2]; 2], [[true; 2], [false; 2]])); }

/// Olga and Ann (an admin by herself) revoke each other, and each makes a new data key for her side. Ben, an admin of both sides, was told Ann's first and writes under it. Rita, on Olga's side, was told that too, and Olga not. What they read of it once the two have met.
fn read_alike(off: &[Rule]) -> [bool; 2] {
    let mut s = S::new(OLGA, off);
    s.g.data = true;
    for (a, r) in [(ANN, Admin), (BEN, Admin), (RITA, Write)] { s.give(OLGA, a, r, &[ANN, BEN, RITA]); }
    s.revoke(OLGA, ANN, &[RITA]);
    s.revoke(ANN, OLGA, &[BEN]);
    let c = s.text(BEN, &[]);
    let l: Vec<Id> = s.view(BEN).held.keys().copied().collect();
    for p in [RITA, OLGA] { s.hear(p, &l); }
    s.g.rest(&[OLGA, RITA]);
    assert!([OLGA, RITA].iter().all(|&p| s.counts(p, c)));
    [OLGA, RITA].map(|p| s.w.shows(s.view(p), c))
}
#[test]
fn who_is_on_one_side_reads_the_same() { assert_eq!((read_alike(&[]), read_alike(&[Rule::Tell])), ([true; 2], [false, true])); }

/// Wim (here Mallory) may let others in, to write: with nothing more, or with anything. What counts of what he grants: to write, with nothing; to write, limited; as an admin. And once he is lowered from `viral` to `limited`.
fn deputized(d: Deputy, then: Option<Deputy>, off: &[Rule]) -> [bool; 3] {
    let mut s = S::new(OLGA, off);
    let g = s.give(OLGA, RITA, Read, &[]);
    let t = s.t;
    let grant = |s: &mut S, a: Actor, r: Role, d: Deputy| { s.g.at += 1; let at = s.at; let c = s.forge(MAL, FIRST, at, Kind::Give(a, r)); (s.g.w.commits[c].deputy, s.g.w.commits[c].level) = (d, Write); c };
    let by = |s: &mut S, k: Kind, d: Deputy| { s.g.at += 1; let x = SignsAs { actor: OLGA, keys: [FIRST].into(), level: Admin, path: vec![] }; let c = s.draft(OLGA, t, x, k); s.g.push(Commit { deputy: d, ..c }) };
    let w = by(&mut s, Kind::Give(MAL, Write), d);
    let lower = then.map(|d| by(&mut s, Kind::Lower(MAL, Write), d));
    let l = [grant(&mut s, RITA, Write, Deputy::None), grant(&mut s, DAN, Write, Deputy::Limited), grant(&mut s, NEW, Admin, Deputy::None)];
    let all: Vec<Id> = [g, w].into_iter().chain(lower).chain(l).collect();
    s.hear(OLGA, &all);
    l.map(|c| s.counts(OLGA, c))
}
#[test]
fn a_deputized_grant_has_two_ceilings() {
    assert_eq!(deputized(Deputy::None, Option::None, &[]), [false; 3]);
    assert_eq!(deputized(Deputy::Limited, Option::None, &[]), [true, false, false]);
    assert_eq!(deputized(Deputy::Viral, Option::None, &[]), [true, true, false]);
    assert_eq!(deputized(Deputy::Viral, Some(Deputy::Limited), &[]), [true, false, false]);
    assert_eq!(deputized(Deputy::Viral, Option::None, &[Rule::Deputy]), [false; 3]);
}

/// A link is an actor L (here Dan's) with a limited grant to write. By it Rita, who reads without history, comes to write; Olga makes her a reader again, and she comes back by the link, until an admin ends that. Roles and history at Olga.
#[test]
fn a_link_raises_and_goes_on_until_an_admin_ends_it() {
    let mut s = S::new(OLGA, &[]);
    let (l, t) = (DAN, s.t);
    let by = |s: &mut S, a: Actor, k: Kind, d: Deputy, history: bool| {
        s.g.at += 1;
        let level = if a == OLGA { Admin } else { Write };
        let c = s.draft(OLGA, t, SignsAs { actor: a, keys: [FIRST].into(), level, path: vec![] }, k);
        let c = s.g.push(Commit { deputy: d, history, ..c });
        s.hear(OLGA, &[c]);
        c
    };
    let has = |s: &S| (s.is(OLGA, RITA), s.w.history(t, &s.view(OLGA).now().things[t], RITA));
    by(&mut s, OLGA, Kind::Give(RITA, Read), Deputy::None, false);
    by(&mut s, OLGA, Kind::Give(l, Write), Deputy::Limited, false);
    by(&mut s, l, Kind::Give(RITA, Write), Deputy::None, true);
    assert_eq!(has(&s), (Write, false));
    // (it lowers nobody)
    by(&mut s, l, Kind::Give(OLGA, Read), Deputy::None, false);
    assert_eq!(s.is(OLGA, OLGA), Admin);
    by(&mut s, OLGA, Kind::Lower(RITA, Read), Deputy::None, false);
    assert_eq!((has(&s), s.is(OLGA, l)), ((Read, false), Write));
    by(&mut s, l, Kind::Give(RITA, Write), Deputy::None, true);
    assert_eq!(has(&s), (Write, false));
    by(&mut s, OLGA, Kind::Lower(RITA, Read), Deputy::None, false);
    by(&mut s, OLGA, Kind::Lower(l, None), Deputy::None, false);
    by(&mut s, l, Kind::Give(RITA, Write), Deputy::None, true);
    assert_eq!(has(&s).0, Read);
    by(&mut s, OLGA, Kind::Give(RITA, Write), Deputy::None, true);
    assert_eq!(has(&s), (Write, true));
}

/// Olga and Rita, admins, revoke each other, and Rita's side lets Dan in. A blind store, here NEW, holds all of it: whom it serves of the three, before its owner has chosen a side and after they chose Olga's.
#[test]
fn a_blind_store_serves_every_side_until_one_is_chosen() {
    let mut s = S::new(ANN, &[]);
    for a in [OLGA, RITA] { s.give(ANN, a, Admin, &[OLGA, RITA]); }
    s.g.act_as(OLGA, s.t, Kind::Lower(RITA, None), Some(OLGA)).unwrap();
    let t = s.t;
    let x = s.g.act_as(RITA, t, Kind::Lower(OLGA, None), Some(RITA)).unwrap();
    s.g.act_as(RITA, t, Kind::Give(DAN, Sync), Some(RITA)).unwrap();
    let all = s.all();
    s.hear(NEW, &all);
    let who = |s: &S, chosen| [OLGA, RITA, DAN].map(|a| s.w.serves(s.view(NEW), t, a, chosen));
    assert_eq!(who(&s, false), [true; 3]);
    let mine = (0..x).rev().find(|&c| matches!(s.w.commits[c].kind, Kind::Lower(a, _) if a == RITA)).unwrap();
    let (mut v, at) = (s.view(NEW).clone(), s.at + 1);
    s.g.w.choose(&mut v, at, t, &[Pick::Taking(Node::Takes(mine))]);
    s.g.views[NEW] = v;
    assert_eq!(who(&s, true), [true, false, false]);
}

/// Mallory, out, makes Dan an admin by F's old keys, and he lets in who comes new by his own. Whether NEW has a role at Olga, who had that before the new keys; at Rita, who heard of these first; and at Olga once F has answered.
#[test]
fn who_is_let_in_at_second_hand_has_no_more_than_the_first() {
    let mut s = S::new(OLGA, &[]);
    for (a, r) in [(F, Admin), (RITA, Read)] { s.give(OLGA, a, r, &[ANN, RITA]); }
    let n = s.put_out();
    let l = s.answer();
    let at = s.at;
    let made = [s.forge(F, FIRST, at, Kind::Give(DAN, Admin)), s.forge(DAN, FIRST, at + 1, Kind::Give(NEW, Read))];
    s.hear(OLGA, &made);
    s.hear(OLGA, &[n]);
    s.hear(RITA, &[n]);
    s.hear(RITA, &made);
    assert_eq!([OLGA, RITA].map(|p| (s.is(p, NEW), s.fork(p))), [(Read, 's'), (None, 's')]);
    s.hear(OLGA, &[l]);
    assert_eq!(s.is(OLGA, NEW), None);
}

/// Somebody behind F revoked Dan, which only Rita has heard, who reads. Ann, who has not, replaces F's keys, puts Mallory out and answers, so Dan is back. Once Ann meets that revoke she speaks for it if its author is in, Ben, and not if it is Mallory. Dan's role at Rita.
#[test]
fn an_answer_by_one_who_had_not_heard_ends_what_nobody_in_speaks_for() {
    for (by, then) in [(BEN, None), (MAL, Admin)] {
        let mut s = S::new(OLGA, &[]);
        for (a, r) in [(F, Admin), (DAN, Admin), (RITA, Read)] { s.give(OLGA, a, r, &[ANN, BEN, RITA, MAL]); }
        s.revoke(by, DAN, &[RITA]);
        s.put_out();
        let l: Vec<Id> = s.view(ANN).held.keys().copied().collect();
        s.hear(RITA, &l);
        assert_eq!((s.is(RITA, DAN), s.fork(RITA)), (Admin, '-'));
        s.g.rest(&[ANN, RITA]);
        assert_eq!(s.is(RITA, DAN), then);
    }
}
