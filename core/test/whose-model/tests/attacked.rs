//! Faults of the rules as they stand (notes/studies/whose-commit.md, Attacked): each test asserts what goes wrong, beside a control in which it does not.
use whose_model::play::*;
use whose_model::{Role::*, *};
/// Its keys are replaced in most of these.
const F: Actor = 1;
const O: Actor = 2;
const R: Actor = 3;
const M: Actor = 4;
const D: Actor = 5;
/// The founder, where it is none of these.
const G: Actor = 6;

struct T(Play);
impl T {
    fn new(mint: Actor, people: &[Actor]) -> T {
        let people = people.iter().map(|&actor| Person { actor, v: View { me: Some(actor), ..View::default() }, secrets: [FIRST].into(), out: Default::default() }).collect();
        T(Play { w: World { mint, ..World::default() }, at: 10, people, by: vec![], to: Default::default(), gone: Default::default() })
    }
    /// Person `p` signs with its actor's first keys, dated now, and `to` hear it.
    fn on(&mut self, p: usize, kind: Kind, to: &[usize]) -> Id { self.0.at += 1; let at = self.0.at; self.dated(p, at, kind, to) }
    fn dated(&mut self, p: usize, ts: u64, kind: Kind, to: &[usize]) -> Id {
        let c = self.0.add(p, FIRST, ts, kind);
        self.0.hear(p, &[c]);
        self.tell(to, &[c]);
        c
    }
    /// Person `p` replaces its actor's first keys, for who is in by its reading.
    fn renew(&mut self, p: usize, to: &[usize]) -> Id {
        self.0.at += 1;
        let n = self.0.renew(p, FIRST, [FIRST].into());
        self.0.hear(p, &[n]);
        self.tell(to, &[n]);
        n
    }
    /// Person `p` signs with the keys `set`.
    fn signed(&mut self, p: usize, set: Id, kind: Kind) -> Id {
        self.0.at += 1;
        let c = self.0.add(p, set, self.0.at, kind);
        self.0.hear(p, &[c]);
        c
    }
    fn tell(&mut self, to: &[usize], l: &[Id]) { for &q in to { self.0.at += 1; self.0.hear(q, l); } }
    fn all(&self) -> Vec<Id> { (0..self.0.w.commits.len()).collect() }
    fn role(&self, p: usize, a: Actor) -> Role { let v = &self.0.people[p].v; self.0.w.role(v, &self.0.w.read(v), a) }
    fn counts(&self, p: usize, c: Id) -> bool { self.0.w.read(&self.0.people[p].v).up(Node::Counts(c)) }
    /// Asked, a side listed, or nothing.
    fn fork(&self, p: usize) -> char { let v = &self.0.people[p].v; if !self.0.w.read(v).open().is_empty() { 'a' } else if self.0.w.shown(v) { 's' } else { '-' } }
}
fn next(l: &[Id]) -> Kind { Kind::Next(l.iter().copied().collect()) }
fn out(a: Actor, l: &[Id]) -> Kind { Kind::Lower(a, None, l.iter().copied().collect()) }

/// F, an admin, revoked Mallory. F's keys are replaced where T is not kept. Olga, an admin by the founder, had all in time; or was away since before the revoke;
/// or starts a new node. Mallory's role at Rita, who had the revoke, before Olga's node answers and after, and the fork then. Ann, behind F, then
/// names her revoke; or Mallory revokes F before that.
#[test]
fn an_honest_admin_who_was_away_brings_a_revoked_one_back() {
    for had in [8, 4, 0] {
        let mut t = T::new(G, &[G, F, O, R, M]);
        for (a, r) in [(O, Admin), (F, Admin), (M, Admin), (R, Read)] { t.on(0, Kind::Give(a, r), if had > 0 { &[1, 2, 3, 4] } else { &[1, 3, 4] }); }
        let r = t.on(1, out(M, &[]), if had > 4 { &[2, 3] } else { &[3] });
        let s = t.renew(1, &[3]);
        let before = t.role(3, M);
        t.tell(&[2], &[s]);
        let all = t.all();
        t.0.catches_up(2, &all);
        assert!(t.0.says(2));
        let all = t.all();
        t.tell(&[3, 4], &all);
        assert_eq!((before, t.role(3, M), t.fork(3)), (None, if had > 4 { None } else { Admin }, '-'), "{had}");
        if had > 4 { continue; }
        for quick in [false, true] {
            let mut t = T(t.0.clone());
            if quick { t.on(4, out(F, &[]), &[3]); }
            t.signed(1, s, Kind::Vouch([r].into(), Option::None));
            let all = t.all();
            t.tell(&[3], &all);
            assert_eq!(([M, F].map(|a| t.role(3, a)), t.fork(3)), if quick { ([Admin, None], 's') } else { ([None, Admin], '-') });
        }
    }
}

/// F revoked Mallory, and Olga then lowered F, naming that. Who has F's keys replaces them, at a date before all. Olga's node, which had everything in
/// time, answers by itself. Mallory's role at Rita, and the fork.
#[test]
fn who_was_an_admin_takes_back_what_it_did_by_a_date() {
    for (left, date, back) in [(Read, 1, true), (Write, 1, true), (None, 1, false), (Read, 90, false)] {
        let mut t = T::new(O, &[O, F, R]);
        for (a, r) in [(F, Admin), (M, Admin), (R, Read)] { t.on(0, Kind::Give(a, r), &[1, 2]); }
        let r = t.on(1, out(M, &[]), &[0, 2]);
        t.on(0, Kind::Lower(F, left, [r].into()), &[1, 2]);
        t.0.at = 100;
        t.dated(1, date, next(&[FIRST]), &[2, 0]);
        assert_eq!(t.role(2, M), None);
        t.0.says(0);
        let all = t.all();
        t.tell(&[2], &all);
        assert_eq!((t.role(2, M), t.fork(2)), (if back { Admin } else { None }, '-'), "{left:?} {date}");
    }
}

/// The founder let Mallory in, then Rita, then Olga, and revoked Mallory. Its keys are replaced, and it does not come back. Mallory's role and Olga's at Rita's phone, and at the new one that
/// she starts after that, both holding the same; and the fork.
#[test]
fn a_new_node_of_an_old_member_has_who_was_revoked_still_in() {
    let mut t = T::new(G, &[G, R, R]);
    t.on(0, Kind::Give(M, Admin), &[1]);
    t.on(0, Kind::Give(R, Write), &[1]);
    t.on(0, Kind::Give(O, Admin), &[1]);
    t.on(0, out(M, &[]), &[1]);
    t.on(0, next(&[FIRST]), &[1]);
    let all = t.all();
    t.tell(&[2], &all);
    t.0.says(1);
    t.0.says(2);
    let all = t.all();
    t.tell(&[1, 2], &all);
    assert_eq!([1, 2].map(|p| (t.role(p, M), t.role(p, O), t.fork(p))), [(None, Admin, 's'), (Admin, None, 's')]);
}

/// Wim may let in others to write, no more. Who has F's old keys makes D an admin. Wim lets Rita in by a grant whose basis reaches that, or not. D's role at Rita.
#[test]
fn who_may_let_in_picks_the_admins_a_newcomer_reads() {
    for named in [false, true] {
        let mut t = T::new(O, &[O, F, M, R]);
        t.on(0, Kind::Give(F, Admin), &[1, 2]);
        t.on(0, Kind::May(M, Write), &[1, 2]);
        t.on(1, next(&[FIRST]), &[0, 2]);
        let c = t.on(1, Kind::Give(D, Admin), &[2]);
        let g = t.on(2, Kind::Give(R, Write), &[]);
        if named { t.0.w.basis.get_mut(&g).unwrap().insert(c); }
        let all = t.all();
        t.tell(&[3], &all);
        assert_eq!((t.role(3, D), t.fork(3)), (if named { Admin } else { None }, 's'));
    }
}

/// F's keys are replaced where T is not kept. Before Olga's node, the only other admin's, hears so, who has the old ones makes D an admin there, and then
/// revokes Olga or not. Whether she answers, and D's role at her node.
#[test]
fn a_lost_phone_puts_out_who_would_answer() {
    for first in [false, true] {
        let mut t = T::new(O, &[O, F, F]);
        let g = t.on(0, Kind::Give(F, Admin), &[1, 2]);
        let s = t.renew(1, &[]);
        t.on(2, Kind::Give(D, Admin), &[0]);
        if first { t.on(2, out(O, &[g]), &[0]); }
        t.tell(&[0], &[s]);
        assert_eq!((t.0.says(0), t.role(0, D), t.role(0, O)), if first { (false, Admin, None) } else { (true, None, Admin) });
    }
}

/// As before, but the phone replaces F's keys too, and that reaches Rita first, or after the honest keys. Ann, behind F, and Olga both answer the honest ones, knowing of
/// the rival. D's role at Rita, and whether Ann's later work counts there.
#[test]
fn no_answer_ends_what_a_lost_phone_signs_by_a_rival() {
    for first in [false, true] {
        let mut t = T::new(O, &[O, F, F, R]);
        t.0.people[1].out.insert(2);
        t.on(0, Kind::Give(F, Admin), &[1, 2, 3]);
        t.on(0, Kind::Give(R, Read), &[1, 2, 3]);
        let s = t.renew(1, &[0]);
        let z = t.on(2, next(&[FIRST]), &[]);
        let c = t.signed(2, z, Kind::Give(D, Admin));
        for l in if first { [vec![z, c], vec![s]] } else { [vec![s], vec![z, c]] } { t.tell(&[3], &l); }
        t.tell(&[0, 1], &[z, c]);
        t.signed(1, s, Kind::Vouch(Set::new(), Some(s)));
        t.signed(0, FIRST, Kind::Vouch(Set::new(), Some(s)));
        let w = t.signed(1, s, Kind::Give(M, Write));
        let all = t.all();
        t.tell(&[3], &all);
        assert_eq!((t.role(3, D), t.counts(3, w), t.fork(3)), if first { (Admin, false, 's') } else { (None, true, 's') });
    }
}

/// Who has F's old keys makes a rival of its new ones, and nothing else. F then lets Olga in, writes a text, and names both; or the founder names them. At Rita, who went
/// by the honest keys first: how many of F's commits are asked about the rival. At her new node: Olga's role, whether the text counts, and the fork.
#[test]
fn one_rival_puts_in_question_all_that_an_actor_does_from_then_on() {
    for (rival, by) in [(false, 1), (true, 1), (true, 0)] {
        let mut t = T::new(G, &[G, F, R, R, F]);
        t.on(0, Kind::Give(F, Admin), &[1, 2, 4]);
        t.on(0, Kind::Give(R, Write), &[1, 2, 4]);
        let s = t.renew(1, &[0, 2]);
        if rival { t.on(4, next(&[FIRST]), &[0, 1, 2]); }
        let l = [t.signed(1, s, Kind::Give(O, Admin)), t.signed(1, s, Kind::Text)];
        t.tell(&[0], &l);
        t.signed(by, if by == 1 { s } else { FIRST }, Kind::Vouch(l.into(), Option::None));
        let all = t.all();
        t.tell(&[2, 3], &all);
        let asked = all.iter().filter(|&&c| t.0.w.is_act(c) && !t.0.w.is_next(c) && !t.0.w.asks(&t.0.people[2].v, c).is_empty()).count();
        let cured = !rival || by == 0;
        assert_eq!((t.role(2, O), t.counts(2, l[1]), asked), (Admin, true, if rival { 2 - by.abs_diff(1) } else { 0 }), "{rival} {by}");
        assert_eq!((t.role(3, O), t.counts(3, l[1]), t.fork(3)), (if cured { Admin } else { None }, cured, if rival { 's' } else { '-' }), "{rival} {by}");
    }
}
