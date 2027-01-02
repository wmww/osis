//! A second attack on who gets the seeds of an actor's keys (issues/keys-between-nested-actors.md). Each story says what should hold; where it does not, its text says so, and what is asserted is today's outcome, so a mend
//! turns it over.
use actor_model::{Role::*, *};

const PEOPLE: usize = 6;
const ANN: Person = 0;
const BEN: Person = 1;
const OLGA: Person = 2;
const PAT: Person = 3;
const MAL: Person = 4;
const NEW: Person = 5;
/// The actors of the things X and Y.
const F: Actor = PEOPLE;
const H: Actor = PEOPLE + 1;
const X: Thing = 0;
const Y: Thing = 1;
type Grants<'a> = &'a [(Person, Thing, Actor, Role)];
/// Things, each minted by one and with an actor; then grants, of which everybody hears. Mallory lies.
fn set(minted: &[Person], grants: Grants) -> Game {
    let mut g = Game::new(PEOPLE);
    g.bad = [MAL].into();
    for &p in minted { let t = g.thing(p); g.actor(p, t); }
    let all: Vec<Person> = (0..PEOPLE).collect();
    let share = |g: &mut Game| for _ in 0..2 { for p in 0..PEOPLE { g.tell(p, &all); } };
    share(&mut g);
    for &(p, t, a, r) in grants { g.act(p, t, Kind::Give(a, r)).expect("may"); share(&mut g); }
    assert!(g.faults.is_empty());
    g
}
fn held(g: &Game, l: &[Person]) -> Vec<Id> { l.iter().flat_map(|&p| g.view(p).held.keys().copied()).collect::<Set>().into_iter().collect() }
fn nexts(g: &Game, a: Actor) -> Vec<Id> { (0..g.w.commits.len()).filter(|&c| g.w.is_next(c) && g.w.commits[c].author == a).collect() }
/// Whether `q` opens an end of `a`'s that `p` goes by on `t`.
fn opens(g: &Game, q: Person, t: Thing, a: Actor, l: Role, p: Person) -> bool {
    let ring = g.w.ring(q, 0..g.w.commits.len());
    g.w.goes(g.view(p), t, a).0.iter().any(|&e| g.w.opens(&ring, a, e, l))
}
/// An admin takes a role from somebody: that act alone, before any keys are replaced.
fn lowers(g: &mut Game, p: Person, t: Thing, a: Actor) -> Id {
    g.at += 1;
    let s = g.signs(p, t, Admin, Some(p)).expect("an admin");
    let c = g.draft(p, t, s, Kind::Lower(a, None));
    g.push(c)
}
/// Mallory replaces these keys of F's: by new ones, or by a join that leaves those of `stays`.
fn replaces(g: &mut Game, level: Role, of: &[Id], stays: Option<Id>, to: &[Actor]) -> Id {
    g.at += 1;
    let (n, of): (Id, Set) = (g.w.commits.len(), of.iter().copied().collect());
    let against = (0..n).filter(|&c| g.w.commits[c].on == X && matches!(g.w.commits[c].kind, Kind::Lower(..))).collect();
    let seals = to.iter().map(|&to| Seal { of: F, set: n, role: Admin, had: Admin, to, ends: [FIRST].into() }).collect();
    g.push(Commit { on: X, author: F, keys: of.clone(), level, ts: g.at, kind: Kind::Next(of, level), roles: Set::new(), content: Set::new(), against, path: vec![(MAL, [FIRST].into())], seals, deputy: Deputy::None, history: true,
        under: stays, tells: vec![], by: MAL })
}
/// As F, by these keys of it, she makes herself an admin of `t`.
fn lets_herself_in(g: &mut Game, t: Thing, key: Id) -> Id {
    g.at += 1;
    let c = g.draft(MAL, t, SignsAs { actor: F, keys: [key].into(), level: Admin, path: vec![(MAL, [FIRST].into())] }, Kind::Give(MAL, Admin));
    g.push(Commit { ts: g.at, ..c })
}

// ---- Rest ----
/// X is Ann's, for Mallory, for H, and for Olga, who reads it. Y is Ben's, for Olga and for F, which reads it. So Ben is in X by H alone. Ann puts Mallory out and is lost before she replaces any keys. Ben and Olga hear of
/// that, and after that of all that the other has written, both at once or one after the other. How often they do until nobody writes, of `most`; and the successions of H in each.
fn two_left(at_once: bool, most: usize) -> (usize, Vec<usize>) {
    let mut g = set(&[ANN, BEN], &[(ANN, X, MAL, Admin), (ANN, X, OLGA, Read), (ANN, X, H, Admin), (BEN, Y, OLGA, Admin), (BEN, Y, F, Read)]);
    let c = lowers(&mut g, ANN, X, MAL);
    let l = [BEN, OLGA];
    for p in l { g.hear(p, &[c]); g.says(p); }
    let mut each = vec![];
    for n in 0..most {
        let (was, had) = (g.w.commits.len(), nexts(&g, H).len());
        let all = held(&g, &l);
        for p in l { let all = if at_once { all.clone() } else { held(&g, &l) }; g.hear(p, &all); g.pass(p); if !at_once { g.says(p); } }
        if at_once { for p in l { g.says(p); } }
        if g.w.commits.len() == was { return (n, each); }
        each.push(nexts(&g, H).len() - had);
    }
    (most, each)
}
/// It should come to rest. It does not: of H's ends Ben and Olga each take their own for the one that stays, as the keys of the other's lead to an end of F's that only one of them opens. Each writes the join, and the two
/// joins are two ends again. Nobody is at fault, and one after the other they are done at once.
#[test]
fn two_who_take_another_end_for_the_one_that_stays_join_for_ever() {
    assert_eq!(two_left(true, 10), (10, vec![2; 10]));
    assert!(two_left(false, 10).0 < 4);
}

// ---- Who is in and has no keys ----
/// Ann puts Pat out of X, having heard that Mallory is out of Y and not yet of H's new keys. So F's new keys go to nobody by H, and say so. Ann is lost. Olga is an admin of X by H alone, and holds the keys before these.
/// She should come to new ones, as nobody else is left. She waits for ever, and F has no keys that anybody opens. Nothing shows it, and putting out somebody else changes nothing: only putting out Ann, who did no wrong, does.
#[test]
fn who_waits_for_keys_waits_until_they_put_out_who_made_them() {
    let mut g = set(&[ANN, OLGA], &[(ANN, X, PAT, Admin), (OLGA, Y, MAL, Admin), (OLGA, Y, ANN, Read), (ANN, X, H, Admin)]);
    let c = lowers(&mut g, OLGA, Y, MAL);
    g.hear(ANN, &[c]);
    g.says(ANN);
    g.act(ANN, X, Kind::Lower(PAT, None)).unwrap();
    let all = held(&g, &[ANN]);
    g.hear(OLGA, &all);
    g.says(OLGA);
    g.rest(&[OLGA]);
    assert!(g.role(OLGA, X, H) == Admin && !opens(&g, OLGA, X, F, Read, OLGA) && g.due(OLGA, F).is_empty() && g.w.entries(g.view(OLGA), X).is_empty());
    for (who, ends) in [(NEW, false), (ANN, true)] {
        g.act(OLGA, X, Kind::Lower(who, None)).unwrap();
        g.rest(&[OLGA]);
        assert_eq!(opens(&g, OLGA, X, F, Read, OLGA), ends);
    }
}

/// Mallory, an admin of X, replaces F's keys and says that she gives them to H, but what she seals is junk. Olga is in X by H alone. Ann and Ben hold the keys and should give them to her: they see a seal, and only Olga can
/// tell that it opens nothing. So nobody does, until Mallory is put out.
#[test]
fn a_seal_that_opens_nothing_shuts_out_who_is_in_by_an_actor() {
    let mut g = set(&[ANN, OLGA], &[(ANN, X, BEN, Admin), (ANN, X, MAL, Admin), (ANN, X, H, Admin)]);
    let z = replaces(&mut g, Admin, &[FIRST], Option::None, &[ANN, BEN, MAL, H]);
    g.w.junk.insert((z, H));
    let l = [ANN, BEN, OLGA];
    for p in l { g.hear(p, &[z]); g.says(p); }
    g.rest(&l);
    assert_eq!(l.map(|p| opens(&g, p, X, F, Read, p)), [true, true, false]);
    assert!(l.iter().all(|&p| g.w.entries(g.view(p), X).is_empty()));
    g.act(BEN, X, Kind::Lower(MAL, None)).unwrap();
    g.rest(&l);
    assert_eq!(l.map(|p| opens(&g, p, X, F, Read, p)), [true; 3]);
}

/// Ann is the admin of X, where H reads, and F reads Y. Ben alone could replace H's keys, and leaves Y. Nobody left there can: those of H's stay open to him, and by them F's. Ann sees all of that and could replace F's keys.
/// By rule 9 they are not good, as they are sealed to some that are not, and by rule 10 she replaces them. She does not: what leads to a bad key goes only with that key. Once she puts somebody else out she gives H nothing.
#[test]
fn a_key_that_leads_to_one_that_nobody_can_replace_stays() {
    let mut g = set(&[ANN, BEN], &[(ANN, X, PAT, Read), (ANN, X, H, Read), (BEN, Y, F, Read)]);
    g.act_as(BEN, Y, Kind::Lower(BEN, None), Some(BEN)).unwrap();
    g.rest(&[ANN, BEN, PAT]);
    assert!(g.role(ANN, Y, BEN) == None && g.due(ANN, H) == [(FIRST, Admin), (FIRST, Write), (FIRST, Read)] && g.due(ANN, F).is_empty());
    assert!(opens(&g, BEN, X, F, Read, ANN));
    g.act(ANN, X, Kind::Lower(PAT, None)).unwrap();
    g.rest(&[ANN, BEN]);
    assert!(!opens(&g, BEN, X, F, Read, ANN));
}

// ---- Joins ----
/// Mallory was an admin of X while F's keys changed once, and is put out. T is Olga's, and F an admin there. All have heard, and are at rest. Then Mallory makes a rival of F's first keys, and joins it with the keys she last
/// had, so that the rival's stay; by these, as F, she makes herself an admin of T. Whether that counts at Olga's, at Ann's and at somebody's who is new, where she makes the join or only the rival. And once Olga has put both
/// out and let F in anew, whether the same done again counts.
fn a_join_of_old_keys(join: bool) -> ([bool; 3], bool) {
    let mut g = set(&[ANN, OLGA], &[(ANN, X, MAL, Admin), (ANN, X, PAT, Admin), (OLGA, Y, F, Admin)]);
    let l = [ANN, OLGA];
    g.act(ANN, X, Kind::Lower(PAT, None)).unwrap();
    g.rest(&l);
    let last = *nexts(&g, F).last().unwrap();
    g.act(ANN, X, Kind::Lower(MAL, None)).unwrap();
    g.rest(&l);
    let mut made = vec![replaces(&mut g, Admin, &[FIRST], Option::None, &[MAL])];
    if join { let r = made[0]; made.push(replaces(&mut g, Admin, &[last, r], Some(r), &[MAL])); }
    let key = *made.last().unwrap();
    let c = lets_herself_in(&mut g, Y, key);
    made.push(c);
    for p in l { g.hear(p, &made); g.says(p); }
    g.rest(&l);
    let all = held(&g, &[OLGA]);
    g.hear(NEW, &all);
    let counts = [OLGA, ANN, NEW].map(|p| g.counts(p, c));
    for (a, r) in [(MAL, None), (F, None), (F, Admin)] { g.act_as(OLGA, Y, if r == None { Kind::Lower(a, r) } else { Kind::Give(a, r) }, Some(OLGA)).unwrap(); }
    g.rest(&l);
    let c = lets_herself_in(&mut g, Y, key);
    for p in l { g.hear(p, &[c]); g.says(p); }
    (counts, g.counts(OLGA, c))
}
/// Nothing that she signs should count. By the rival alone it does not. By the join all of it does, at every node, and no word is asked: the join came of her last keys, so the succession that gave these asks nothing of it
/// (rule 1); and its own keys came of the rival's alone, so the one that put her out asks nothing either.
#[test]
fn a_join_of_old_keys_gives_who_was_put_out_all_that_the_actor_may() {
    assert_eq!(a_join_of_old_keys(false), ([false; 3], false));
    assert_eq!(a_join_of_old_keys(true), ([true; 3], true));
}

/// Mallory is lowered from admin of X to write. By the first keys she makes a rival for admin, and joins it with the end that Ann made, as a succession for write: she holds the keys for write of both. Who reads T goes by what
/// F's keys say. The join should count for nothing, as it takes an admin's end away. Olga goes by it alone, and nothing is shown; the key for admin is Mallory's. It lasts until Ann or Ben hears.
#[test]
fn who_only_writes_joins_ends_for_admin() {
    for join in [false, true] {
        let mut g = set(&[ANN, OLGA], &[(ANN, X, BEN, Admin), (ANN, X, MAL, Admin), (OLGA, Y, F, Admin)]);
        g.act(ANN, X, Kind::Lower(MAL, Write)).unwrap();
        g.rest(&[ANN, BEN, OLGA]);
        let end = *nexts(&g, F).last().unwrap();
        let r = replaces(&mut g, Admin, &[FIRST], Option::None, &[MAL]);
        let mut l = vec![r];
        if join { l.push(replaces(&mut g, Write, &[end, r], Some(r), &[MAL])); }
        g.hear(OLGA, &l);
        g.says(OLGA);
        assert_eq!((opens(&g, MAL, Y, F, Admin, OLGA), g.w.entries(g.view(OLGA), Y).is_empty()), (join, join));
        for p in [ANN, BEN] { g.hear(p, &l); g.says(p); }
        g.rest(&[ANN, BEN, OLGA]);
        assert!(!opens(&g, MAL, Y, F, Admin, OLGA) && g.faults.is_empty());
    }
}

// ---- What a side on one thing does to another ----
/// Ann and Ben put each other out of X, and Ben Pat. Pat, whom Ann let in, hears of both at once, and is in on Ann's side alone: so that is theirs, unasked. F has a role on Pat's Y. There Pat should go by Ann's keys of F alone,
/// as Y read by itself has it. They go by Ben's too, until they next hear anything; and by that they write a word that stays.
#[test]
fn a_side_taken_behind_an_actor_comes_to_the_other_things_late() {
    let mut g = set(&[ANN, PAT], &[(ANN, X, BEN, Admin), (ANN, X, PAT, Write), (PAT, Y, F, Write)]);
    g.act(BEN, X, Kind::Lower(PAT, None)).unwrap();
    g.act_as(BEN, X, Kind::Lower(ANN, None), Some(BEN)).unwrap();
    g.act_as(ANN, X, Kind::Lower(BEN, None), Some(ANN)).unwrap();
    let all = held(&g, &[ANN, BEN]);
    g.hear(PAT, &all);
    let ends = |g: &Game| g.w.goes(g.view(PAT), Y, F).0.len();
    let alone = g.w.read_alone(g.view(PAT), Y, g.at, true).sides[Y].ends[&F].0.len();
    assert_eq!((ends(&g), alone), (2, 1));
    let owed = g.owes(PAT).expect("a word");
    assert!(matches!(owed.kind, Kind::Vouch(_)) && owed.on == Y);
    g.hear(PAT, &[]);
    assert_eq!(ends(&g), 1);
    assert!(!g.owes(PAT).is_some_and(|c| matches!(c.kind, Kind::Vouch(_))));
}
/// F minted T, let Olga in there, and put her out once its keys had changed. Mallory makes a rival from the first keys. Olga starts anew. By the true keys she has nothing on T. By the rival's she is an admin: so these are
/// taken, unasked (rule 6), and no answer of hers could lead her to what the others read.
#[test]
fn who_was_put_out_goes_by_a_rivals_keys_unasked() {
    let mut g = set(&[ANN], &[(ANN, X, MAL, Admin)]);
    let t = g.thing(F);
    g.act_as(ANN, t, Kind::Give(OLGA, Admin), Some(F)).unwrap();
    g.act(ANN, X, Kind::Lower(MAL, None)).unwrap();
    g.act_as(ANN, t, Kind::Lower(OLGA, None), Some(F)).unwrap();
    let r = replaces(&mut g, Admin, &[FIRST], Option::None, &[MAL]);
    for (with, role) in [(false, None), (true, Admin)] {
        let mut v = View { me: OLGA, ..View::default() };
        let l: Vec<Id> = held(&g, &[ANN]).into_iter().chain(with.then_some(r)).collect();
        g.w.hear(&mut v, g.at + 1, &l, true);
        assert!(v.role(t) == role && v.now().pending.is_empty() && g.w.goes(&v, t, F).0.contains(&r) == with);
    }
}
