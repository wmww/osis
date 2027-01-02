//! What is left of the mint admin's power once its role has ended (issues/mint-admin-gone-forks.md). Each asserts today's outcome, which is not what is wanted.
use actor_model::{Role::*, *};
const ANN: Person = 0; const BEN: Person = 1; const OLGA: Person = 2; const MAL: Person = 3; const DAN: Person = 4; const NEW: Person = 5; const STORE: Person = 6;
const F: Actor = 7;
/// A, with Ann, Ben and Mal as admins, and F its actor; and T. Nobody is hostile but where a story says so.
struct S { g: Game, a: Thing, t: Thing }
impl std::ops::Deref for S { type Target = Game; fn deref(&self) -> &Game { &self.g } }
impl std::ops::DerefMut for S { fn deref_mut(&mut self) -> &mut Game { &mut self.g } }
/// What a node makes of its own role, of Olga's and of F's, and whether a fork is shown ('s'), its user is asked ('a'), or neither.
type Look = (Role, Role, Role, char);
/// Olga's node and Dan's, which had T; new ones, of somebody whom Olga let in and of Dan, whom F let in; and whether a blind store that has chosen nothing serves F.
type Seen = ([Look; 4], bool);
impl S {
    /// F is an admin of T, as it minted it, or by Olga, who did. It lets Dan in, Olga lets NEW in, and F's role ends, by itself or by Olga. All of T's people have all that.
    fn new(mint: Actor, leaves: bool, off: &[Rule]) -> S {
        let mut g = Game::new(7);
        g.w.off = off.to_vec();
        let a = g.thing(ANN);
        g.actor(ANN, a);
        for p in [BEN, MAL] { g.act(ANN, a, Kind::Give(p, Admin)).unwrap(); }
        g.tell(ANN, &[BEN, MAL]);
        let t = g.thing(mint);
        let mut s = S { g, a, t };
        if mint == F { s.on(ANN, Kind::Give(OLGA, Admin)); } else { s.on(OLGA, Kind::Give(F, Admin)); }
        s.on(ANN, Kind::Give(DAN, Write));
        s.on(OLGA, Kind::Give(NEW, Read));
        if leaves { s.g.act_as(ANN, t, Kind::Lower(F, None), Some(F)).unwrap(); s.meet(); } else { s.on(OLGA, Kind::Lower(F, None)); }
        s
    }
    fn on(&mut self, p: Person, k: Kind) { let t = self.t; self.g.act(p, t, k).expect("may"); self.meet(); }
    fn all(&self) -> Vec<Id> { (0..self.w.commits.len()).collect() }
    fn meet(&mut self) { let l = self.all(); for p in [ANN, OLGA, DAN] { self.g.hear(p, &l); } self.g.rest(&[ANN, OLGA, DAN]); }
    /// Ann puts somebody out of A, for which F's keys change.
    fn keys_change(&mut self, out: Person) { let a = self.a; self.g.act(ANN, a, Kind::Lower(out, None)).unwrap(); self.meet(); }
    fn anew(&mut self, me: Actor) -> Person { let l = self.all(); self.g.views.push(View { me, ..View::default() }); let p = self.g.views.len() - 1; self.g.hear(p, &l); p }
    fn look(&self, p: Person, me: Actor) -> Look {
        let (v, r) = (self.view(p), |a| self.role(p, self.t, a));
        (r(me), r(OLGA), r(F), if v.now().pending.contains(&self.t) { 'a' } else if self.w.entries(v, self.t).is_empty() { '-' } else { 's' })
    }
    fn seen(&mut self) -> Seen {
        let (n, d, b) = (self.anew(NEW), self.anew(DAN), self.anew(STORE));
        ([self.look(OLGA, OLGA), self.look(DAN, DAN), self.look(n, NEW), self.look(d, DAN)], self.w.serves(self.view(b), self.t, F, false))
    }
}

/// As it should be: F's role has ended, and nothing else changes.
const FINE: Seen = ([(Admin, Admin, None, '-'), (Write, Admin, None, '-'), (Read, Admin, None, '-'), (Write, Admin, None, '-')], false);
/// Who had T goes on, with a fork shown for good, and so does whoever Olga let in; Dan is asked at each new node of his; and the store serves F again.
const FORKED: Seen = ([(Admin, Admin, None, 's'), (Write, Admin, None, 's'), (Read, Admin, None, 's'), (None, None, Admin, 'a')], true);

/// Nobody is hostile, and all is delivered. F's role has ended, and then its keys change. Only who has a role may vouch (vision/permissions.md), so nobody can for what F did where F minted T. Where somebody else did, nothing happens.
#[test]
fn a_thing_whose_mint_admin_is_gone_is_forked_by_its_next_keys() {
    for (mint, leaves) in [(F, true), (F, false), (OLGA, true), (OLGA, false)] {
        let mut s = S::new(mint, leaves, &[Rule::Mine]);
        assert_eq!(s.seen(), FINE);
        s.keys_change(MAL);
        assert_eq!(s.seen(), if mint == F { FORKED } else { FINE }, "minted by {mint}, leaves {leaves}");
    }
}

/// The same. Olga, the admin who is left, lets Dan in herself and puts F out again, and nothing of it helps. F's next keys add nothing either.
#[test]
fn no_act_of_the_admins_left_ends_that() {
    let mut s = S::new(F, false, &[Rule::Mine]);
    s.keys_change(MAL);
    for k in [Kind::Give(DAN, Write), Kind::Lower(F, None)] { let t = s.t; s.g.act(OLGA, t, k).expect("may"); s.meet(); }
    let was = s.seen();
    assert_eq!(was, FORKED);
    s.keys_change(BEN);
    assert_eq!(s.seen(), was);
}

/// With the word of an actor for its own commits, which takes no role (rule 2), nothing is forked. But F has to remember each thing that it gave away and reach it at each change of its keys, and where it does not speak, by choice or not, it is the above.
#[test]
fn it_is_not_forked_where_the_one_who_is_gone_speaks() {
    for leaves in [true, false] {
        let mut s = S::new(F, leaves, &[]);
        s.keys_change(MAL);
        assert_eq!(s.seen(), FINE);
    }
}

/// For comparison, somebody hostile, and no change of keys: an admin whose role has ended signs a revoke of Olga by an earlier date, which names what its own role rests on. That forks T whoever minted it, and asks those whom Olga let in too.
#[test]
fn any_ex_admin_forks_a_thing_by_an_earlier_date() {
    for mint in [F, OLGA] {
        let mut s = S::new(mint, false, &[]);
        let t = s.t;
        let on: Vec<Id> = s.all().into_iter().filter(|&c| s.w.commits[c].on == t).collect();
        let (&end, names) = on.split_last().unwrap();
        let ts = s.w.commits[end].ts;
        s.g.push(Commit { on: t, author: F, keys: [FIRST].into(), level: Admin, ts, kind: Kind::Lower(OLGA, None), roles: names.iter().copied().collect(), content: Set::new(), against: Set::new(), path: vec![(ANN, [FIRST].into())], seals: vec![], deputy: Deputy::None, history: true, under: Option::None, tells: vec![], by: ANN });
        s.meet();
        let (l, served) = s.seen();
        assert_eq!((l.map(|x| x.3), served), (['s', 's', 'a', 'a'], true), "minted by {mint}");
    }
}
