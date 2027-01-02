//! An attack on who gets the seeds of an actor's keys (issues/keys-between-nested-actors.md): plays of nothing but things that have roles on each other,
//! each asked by a reckoning of its own, that excuses nothing.
use actor_model::{Role::*, *};
use std::collections::{BTreeMap, BTreeSet};

// ---- Stories ----
const ANN: Person = 0;
const BEN: Person = 1;
const OLGA: Person = 2;
const PAT: Person = 3;
const MAL: Person = 4;
/// Things, each minted by one and with an actor; then grants, of which everybody hears.
fn set(minted: &[Person], grants: &[(Person, Thing, Actor, Role)], off: &[Rule]) -> Game {
    let mut g = Game::new(PEOPLE);
    g.w.off = off.to_vec();
    for &p in minted { let t = g.thing(p); g.actor(p, t); }
    let all: Vec<Person> = (0..PEOPLE).collect();
    let share = |g: &mut Game| for _ in 0..2 { for p in 0..PEOPLE { g.tell(p, &all); } };
    share(&mut g);
    for &(p, t, a, r) in grants { g.act(p, t, Kind::Give(a, r)).expect("may"); share(&mut g); }
    assert!(g.faults.is_empty() && !g.w.commits.iter().any(|c| matches!(c.kind, Kind::Next(..))), "{:?}", g.faults);
    g
}
/// The actors of the things 0, 1, 2.
const F: Actor = PEOPLE;
const H: Actor = PEOPLE + 1;
const K: Actor = PEOPLE + 2;
const X: Thing = 0;
const Y: Thing = 1;
const Z: Thing = 2;
/// Whether `q` opens an end of `a`'s that `p` goes by.
fn opens(g: &Game, q: Person, a: Actor, p: Person) -> bool {
    let ring = g.w.ring(q, 0..g.w.commits.len());
    g.w.goes(g.view(p), g.w.behind[a].unwrap(), a).0.iter().any(|&e| g.w.opens(&ring, a, e, Read))
}
/// Somebody takes a role from an actor and is lost before any keys are replaced: that commit alone.
fn lowers(g: &mut Game, p: Person, t: Thing, a: Actor) -> Id {
    g.at += 1;
    let s = g.signs(p, t, Admin, Some(p)).expect("an admin");
    let c = g.draft(p, t, s, Kind::Lower(a, None));
    let (roles, content) = g.list(p, t, a, p);
    g.push(Commit { roles, content, ..c })
}
/// Mallory makes up a rival of `a`'s first keys, open to her and to `to`.
fn rival(g: &mut Game, a: Actor, to: &[Person]) -> Id {
    g.at += 1;
    let (n, on) = (g.w.commits.len(), g.w.behind[a].unwrap());
    let seals = [MAL].iter().chain(to).map(|&p| Seal { of: a, set: n, role: Admin, had: Admin, to: p, ends: [FIRST].into() }).collect();
    g.push(Commit { on, author: a, keys: [FIRST].into(), level: Admin, ts: g.at, kind: Kind::Next([FIRST].into(), Admin), roles: Set::new(), content: Set::new(), against: Set::new(), path: vec![(MAL, [FIRST].into())], seals, deputy: Deputy::None, history: true, under: Option::None, tells: vec![], by: MAL })
}
/// Mallory lowers `a` by her own first key, at an old date, and names what it wrote before that.
fn dated_back(g: &mut Game, t: Thing, a: Actor, ts: u64) -> Id {
    let roles = (0..g.w.commits.len()).filter(|&c| g.w.commits[c].on == t && g.w.commits[c].author == a && g.w.commits[c].ts < ts && !g.w.is_next(c)).collect();
    g.push(Commit { on: t, author: MAL, keys: [FIRST].into(), level: Admin, ts, kind: Kind::Lower(a, None), roles, content: Set::new(), against: Set::new(), path: vec![], seals: vec![], deputy: Deputy::None, history: true, under: Option::None, tells: vec![], by: MAL })
}
fn nexts(g: &Game, a: Actor) -> usize { g.w.commits.iter().filter(|c| c.author == a && matches!(c.kind, Kind::Next(..))  && c.under.is_none() && c.by != MAL).count() }

/// Ann and Ben are admins of X, where H is too. Ann puts Mallory out of Y and replaces H's keys. Mallory makes a rival of H's keys, and, where `forks`, an old date's revoke of Ann. She shows Ben
/// first. Later Ben puts Pat out of X. Whether Mallory opens F's newest keys once all have met, and whether what Ann reads on Y calls Mallory out.
fn a_side_made_up(forks: bool, off: &[Rule]) -> (bool, bool, Vec<String>) {
    let mut g = set(&[ANN, ANN], &[(ANN, X, BEN, Admin), (ANN, X, PAT, Admin), (ANN, Y, OLGA, Admin), (ANN, Y, MAL, Admin), (ANN, X, H, Admin)], off);
    g.bad = [MAL].into();
    let early = g.at;
    g.act(ANN, Y, Kind::Lower(MAL, None)).unwrap();
    g.rest(&[ANN, OLGA]);
    let mut l = vec![rival(&mut g, H, &[])];
    if forks { l.push(dated_back(&mut g, Y, ANN, early)); }
    g.hear(BEN, &l);
    g.says(BEN);
    g.rest(&[ANN, BEN, OLGA]);
    g.act(BEN, X, Kind::Lower(PAT, None)).unwrap();
    g.rest(&[ANN, BEN, OLGA]);
    (opens(&g, MAL, F, ANN), g.role(ANN, Y, MAL) == None && g.role(OLGA, Y, MAL) == None, g.faults)
}
#[test]
fn a_side_made_up_after_the_revoke_opens_nothing() { for forks in [false, true] { assert_eq!(a_side_made_up(forks, &[]), (false, true, vec![])); } }

/// Which of H's keys Ben hears of first.
#[derive(Clone, Copy, Debug, PartialEq)]
enum First { Anns, Mallorys, Both, /// Mallory's, made while she was in yet.
    Early, /// Mallory's; then Ann, who is an admin of X too, lets H in anew, by what are H's keys.
    Anew }
/// Ben is the only admin of X, which H reads. Ann puts Mallory out of Y, with no fork there, and Mallory makes a rival of H's keys. Later Ben puts Pat out of X. Whether Mallory, and Olga, who is in, open F's newest keys.
fn outsider(first: First, off: &[Rule]) -> (bool, bool, Vec<String>) {
    let mut g = set(&[BEN, ANN], &[(BEN, X, PAT, Admin), (ANN, Y, OLGA, Admin), (ANN, Y, MAL, Admin), (BEN, X, H, Read)], off);
    g.bad = [MAL].into();
    if first == First::Early { let z = rival(&mut g, H, &[]); for p in [BEN, ANN] { g.hear(p, &[z]); g.says(p); } }
    g.act(ANN, Y, Kind::Lower(MAL, None)).unwrap();
    let z = if first == First::Early { g.w.commits.iter().position(|c| c.by == MAL && matches!(c.kind, Kind::Next(..))).unwrap() } else { rival(&mut g, H, &[]) };
    let l: Vec<Id> = g.view(ANN).held.keys().copied().collect();
    if first == First::Anew {
        g.act(BEN, X, Kind::Give(ANN, Admin)).unwrap();
        g.hear(BEN, &[z]); g.says(BEN); g.hear(BEN, &l); g.says(BEN); g.tell(BEN, &[ANN]);
        let c = g.act(ANN, X, Kind::Give(H, Read)).unwrap();
        g.hear(BEN, &[c]); g.says(BEN);
        // (Ann does no more: what Ben does next he does by himself)
        g.act(BEN, X, Kind::Lower(PAT, None)).unwrap();
        return (opens(&g, MAL, F, BEN), opens(&g, OLGA, F, BEN), g.faults);
    }
    let both: Vec<Id> = l.iter().copied().chain([z]).collect();
    match first { First::Anns => { g.hear(BEN, &l); g.says(BEN); g.hear(BEN, &[z]); } First::Both => g.hear(BEN, &both), _ => { g.hear(BEN, &[z]); g.says(BEN); g.hear(BEN, &l); } }
    g.says(BEN);
    g.rest(&[ANN, BEN, OLGA]);
    g.act(BEN, X, Kind::Lower(PAT, None)).unwrap();
    g.rest(&[ANN, BEN, OLGA]);
    (opens(&g, MAL, F, BEN), opens(&g, OLGA, F, BEN), g.faults)
}
#[test]
fn who_is_not_behind_an_actor_seals_to_whoever_was_first_and_to_rivals_together() {
    let opens = |f, off: &[Rule]| { let x = outsider(f, off); assert!(x.2.iter().all(|f| f.starts_with("keys"))); (x.0, x.1) };
    assert_eq!([First::Anns, First::Mallorys, First::Both, First::Early].map(|f| opens(f, &[])), [(false, true), (true, false), (false, false), (true, false)]);
    assert_eq!(opens(First::Both, &[Rule::Together]), (true, true));
    // (who can tell ends it for Ben, and for good)
    assert_eq!((opens(First::Anew, &[]), opens(First::Anew, &[Rule::ToKeys])), ((false, true), (true, false)));
}

/// Ann puts Mallory out of X. Mallory makes up `n` rivals of F's first keys, each open to Ann too, and shows them one by one. How often F's keys change, and H's, which F has a role behind.
fn made_up_rivals(n: usize, off: &[Rule]) -> (usize, usize, Vec<String>) {
    let mut g = set(&[ANN, ANN], &[(ANN, X, BEN, Admin), (ANN, X, MAL, Admin), (ANN, Y, F, Admin)], off);
    g.bad = [MAL].into();
    g.act(ANN, X, Kind::Lower(MAL, None)).unwrap();
    g.rest(&[ANN, BEN]);
    for _ in 0..n { let z = rival(&mut g, F, &[ANN]); g.hear(ANN, &[z]); g.says(ANN); g.rest(&[ANN, BEN]); }
    (nexts(&g, F), nexts(&g, H), g.faults)
}
#[test]
fn a_made_up_rival_changes_no_keys() { assert_eq!([0, 1, 5].map(|n| made_up_rivals(n, &[])), [(1, 1, vec![]), (1, 1, vec![]), (1, 1, vec![])]); }

/// Ann and Olga put each other out of Y. On Olga's side H's keys are open to Pat, whom she lets in `late`, by a seal of its own, or who was in before. Then each side puts Pat out, and Olga is lost
/// before she replaces any keys. Whether Pat, out on every side, opens F's keys.
fn by_a_later_seal(late: bool, off: &[Rule]) -> (bool, Vec<String>) {
    let mut l = vec![(ANN, X, BEN, Admin), (ANN, X, OLGA, Admin), (ANN, Y, OLGA, Admin), (ANN, X, H, Admin)];
    if !late { l.push((ANN, Y, PAT, Admin)); }
    let mut g = set(&[ANN, ANN], &l, off);
    g.act(ANN, Y, Kind::Lower(OLGA, None)).unwrap();
    g.act_as(OLGA, Y, Kind::Lower(ANN, None), Some(OLGA)).unwrap();
    g.rest(&[ANN, OLGA]);
    if late { g.act_as(OLGA, Y, Kind::Give(PAT, Admin), Some(OLGA)).unwrap(); g.rest(&[ANN, OLGA]); }
    let c = lowers(&mut g, OLGA, Y, PAT);
    // (Ann's side too, whether or not it ever let Pat in)
    g.act_as(ANN, Y, Kind::Lower(PAT, None), Some(ANN)).unwrap();
    g.hear(ANN, &[c]);
    g.says(ANN);
    let all: Vec<Id> = g.view(ANN).held.keys().copied().collect();
    g.hear(BEN, &all);
    g.rest(&[ANN, BEN]);
    (opens(&g, PAT, F, ANN), g.faults)
}
#[test]
fn two_sides_of_one_actor_rest_and_who_is_out_on_both_opens_nothing() {
    for late in [false, true] { assert_eq!((by_a_later_seal(late, &[]), by_a_later_seal(late, &[Rule::Left]).1), ((false, vec![]), vec!["rest: never".to_string()])); }
}

/// The same fork; then Ann puts K, behind which is Pat, out of Y, and Olga keeps it. There is no fork of Z: Ann puts Pat out there, and replaces K's keys. Olga is lost before she hears of it.
fn by_an_actor_behind() -> (bool, Vec<String>) {
    let mut g = set(&[ANN, ANN, ANN], &[(ANN, X, BEN, Admin), (ANN, X, OLGA, Admin), (ANN, Y, OLGA, Admin), (ANN, Z, PAT, Admin), (ANN, Y, K, Read), (ANN, X, H, Admin)], &[]);
    g.act(ANN, Y, Kind::Lower(OLGA, None)).unwrap();
    g.act_as(OLGA, Y, Kind::Lower(ANN, None), Some(OLGA)).unwrap();
    g.rest(&[ANN, OLGA]);
    g.act_as(ANN, Y, Kind::Lower(K, None), Some(ANN)).unwrap();
    g.rest(&[ANN, OLGA]);
    g.act(ANN, Z, Kind::Lower(PAT, None)).unwrap();
    let all: Vec<Id> = g.view(ANN).held.keys().copied().collect();
    g.hear(BEN, &all);
    g.rest(&[ANN, BEN]);
    (opens(&g, PAT, F, ANN), g.faults)
}
#[test]
fn who_is_out_two_things_further_in_opens_nothing() { assert_eq!(by_an_actor_behind(), (false, vec![])); }

/// H reads X, and Ann is an admin there and reads Y. She hears that Mallory is out of Y, and not yet of H's new keys, and puts Pat out of X: F's new keys may not go to H's old ones. Then she is lost. Ben is an admin of X too, and not behind H.
/// Olga, who changed H's keys, is in X by H alone. Whether she gets a key of F's.
fn left_out(ann_stays: bool) -> bool {
    let mut g = set(&[ANN, OLGA], &[(ANN, X, BEN, Admin), (OLGA, Y, MAL, Admin), (OLGA, Y, ANN, Read), (ANN, X, PAT, Admin), (ANN, X, H, Read)], &[]);
    g.bad = [MAL].into();
    let c = lowers(&mut g, OLGA, Y, MAL);
    g.hear(ANN, &[c]);
    g.says(ANN);
    g.act(ANN, X, Kind::Lower(PAT, None)).unwrap();
    g.hear(OLGA, &[c]);
    g.says(OLGA);
    let all: Vec<Id> = g.view(ANN).held.keys().copied().collect();
    for p in [BEN, OLGA] { g.hear(p, &all); g.says(p); }
    g.rest(if ann_stays { &[ANN, BEN, OLGA] } else { &[BEN, OLGA] });
    assert!(!g.faults.iter().any(|f| !f.starts_with("keys")), "{:?}", g.faults);
    opens(&g, OLGA, F, OLGA)
}
#[test]
fn who_was_left_out_for_its_keys_gets_a_seed_once_it_has_others() { assert!(left_out(true) && left_out(false)); }

/// F, behind which are Ben and Pat, has a role on Y, and Ann writes there. Pat has F leave Y. Ann hears of that before F's keys change, or not, and Ben after: so to her F is out of Y, and to him it is in. Both are in to
/// each other, and there is one set of keys of H. What goes wrong, and how often these change.
fn in_question(in_time: bool, off: &[Rule]) -> (Vec<String>, usize) {
    let mut g = set(&[BEN, BEN], &[(BEN, X, PAT, Admin), (BEN, Y, ANN, Write), (BEN, Y, F, Read)], off);
    let s = g.signs(PAT, Y, Sync, Some(F)).unwrap();
    g.at += 1;
    let c = g.draft(PAT, Y, SignsAs { level: Admin, ..s }, Kind::Lower(F, None));
    let c = g.push(c);
    if in_time { g.hear(ANN, &[c]); g.says(ANN); }
    g.act(BEN, X, Kind::Lower(PAT, None)).unwrap();
    g.hear(BEN, &[c]);
    g.says(BEN);
    g.rest(&[ANN, BEN]);
    (g.faults.clone(), nexts(&g, H))
}
#[test]
fn who_is_in_question_has_nobody_change_keys_for_ever() {
    assert_eq!((in_question(false, &[]), in_question(true, &[])), ((vec![], 1), (vec![], 2)));
    assert_eq!(in_question(true, &[Rule::Left]).0, ["rest: never"]);
}

/// Ann is an admin of X, and not behind H. She hears of Mallory's rival of H's keys before those of Ben's, who is in X by H alone, or of both at once. By H, Ben lets Olga into X: to Ann that is by keys that are not H's, or in
/// question; to Ben, who knows that Mallory is out, there is no question at all.
fn in_question_to_others(first: bool, off: &[Rule]) -> Vec<String> {
    let mut g = set(&[ANN, BEN], &[(BEN, Y, MAL, Admin), (ANN, X, H, Admin), (ANN, X, PAT, Admin)], off);
    g.bad = [MAL].into();
    g.act(BEN, Y, Kind::Lower(MAL, None)).unwrap();
    let z = rival(&mut g, H, &[]);
    if first { g.hear(ANN, &[z]); g.says(ANN); }
    g.act_as(BEN, X, Kind::Give(OLGA, Admin), Some(H)).unwrap();
    let all: Vec<Id> = g.view(BEN).held.keys().copied().chain([z]).collect();
    for p in [ANN, OLGA, BEN] { g.hear(p, &all); g.says(p); }
    g.act_as(BEN, X, Kind::Lower(PAT, None), Some(H)).unwrap();
    g.rest(&[ANN, BEN, OLGA]);
    if std::env::var_os("DUMP").is_some() && off.is_empty() && !g.faults.is_empty() { g.dump(); }
    g.faults.into_iter().filter(|f| f.starts_with("rest")).collect()
}
#[test]
fn who_is_in_question_to_others_has_nobody_change_keys_for_ever() {
    for first in [false, true] { println!("{:?}", in_question_to_others(first, &[Rule::Left])); assert!(in_question_to_others(first, &[]).is_empty()); }
}

/// Olga is in X by H, and puts Mallory out of Y. What she does at once: new keys of F, whose seed went to H, signed by H's old keys; and new ones of H. Whether Ben, who is on X and not behind H, goes by her keys of F.
fn made_by_keys_since_replaced(off: &[Rule]) -> bool {
    let mut g = set(&[BEN, OLGA], &[(OLGA, Y, MAL, Admin), (BEN, X, H, Admin)], off);
    g.act(OLGA, Y, Kind::Lower(MAL, None)).unwrap();
    g.tell(OLGA, &[BEN]);
    g.view(BEN).out.is_empty()
}
#[test]
fn an_end_outlives_the_keys_of_who_made_it() { assert!(made_by_keys_since_replaced(&[]) && !made_by_keys_since_replaced(&[Rule::Upheld])); }

/// Mallory, an admin of Y or only a writer there, replaces H's keys and keeps them to herself. H has a role on X. Whether Ann, who minted Y, and Olga, who is on X by H alone, open H's keys and F's; whether anything is
/// shown on Y; and the same once Ann has put Mallory out.
fn kept_to_herself(role: Role, off: &[Rule]) -> ([[bool; 3]; 2], Vec<String>) {
    let mut g = set(&[BEN, ANN], &[(ANN, Y, OLGA, Admin), (ANN, Y, MAL, role), (BEN, X, PAT, Admin), (BEN, X, H, Read)], off);
    g.bad = [MAL].into();
    let z = rival(&mut g, H, &[]);
    if role == Write { g.w.commits[z].level = Write; g.w.commits[z].kind = Kind::Next([FIRST].into(), Write); g.w.commits[z].seals[0].role = Write; }
    for p in [ANN, OLGA, BEN] { g.hear(p, &[z]); g.says(p); }
    let at = |g: &mut Game| {
        g.rest(&[ANN, OLGA, BEN]);
        g.act(BEN, X, Kind::Give(PAT, Write)).unwrap();
        let holds = |p: Person, t: Thing, a: Actor| { let ring = g.w.ring(p, g.view(p).held.keys().copied()); g.w.goes(g.view(p), t, a).0.iter().any(|&e| g.w.opens(&ring, a, e, Read)) };
        [holds(ANN, Y, H), holds(OLGA, X, F), !g.w.entries(g.view(ANN), Y).is_empty() || !g.w.entries(g.view(BEN), X).is_empty()]
    };
    let was = at(&mut g);
    g.act(ANN, Y, Kind::Lower(MAL, None)).unwrap();
    let then = at(&mut g);
    ([was, then], g.faults)
}
#[test]
fn nobody_keeps_new_keys_to_herself() {
    // (on X Ben goes by hers, which he heard of first)
    assert_eq!((kept_to_herself(Admin, &[]).0[0], kept_to_herself(Write, &[]).0[0]), ([true, false, true], [true, true, false]));
    assert_eq!(kept_to_herself(Admin, &[Rule::Kept]).0[0], [false, false, false]);
}

/// Three things whose actors have roles on each other at mixed levels. Ann puts Ben out of one. How many successions she writes at once, though one for each actor would do.
#[test]
fn one_act_changes_each_actors_keys_once() {
  for (off, n) in [(vec![], 3), (vec![Rule::Whole], 6)] {
    let mut g = set(&[ANN, ANN, ANN], &[(ANN, X, BEN, Admin), (ANN, X, K, Write), (ANN, Y, F, Write), (ANN, Y, K, Admin), (ANN, Z, F, Admin), (ANN, Z, H, Admin)], &off);
    g.act(ANN, X, Kind::Lower(BEN, None)).unwrap();
    assert_eq!((nexts(&g, F) + nexts(&g, H) + nexts(&g, K), g.faults), (n, vec![]));
  }
}

/// Olga is in X by H alone, and Pat by K alone. F, the actor of X, has a role on each of their things, so that each sees the other's, and may replace nothing there. Ann, who minted X, puts Mallory out, and is lost or
/// not. How often the keys of each change.
fn two_by_their_own(ann_stays: bool, back: Role, off: &[Rule]) -> (Vec<usize>, Vec<String>) {
    let mut g = set(&[ANN, OLGA, PAT], &[(ANN, X, MAL, Admin), (ANN, X, H, Admin), (ANN, X, K, Admin), (OLGA, Y, F, back), (PAT, Z, F, back)], off);
    g.bad = [MAL].into();
    g.act(ANN, X, Kind::Lower(MAL, None)).unwrap();
    g.tell(ANN, &[OLGA, PAT]);
    g.rest(if ann_stays { &[ANN, OLGA, PAT] } else { &[OLGA, PAT] });
    ([F, H, K].map(|a| nexts(&g, a)).to_vec(), g.faults)
}
#[test]
fn two_in_by_their_own_actors_alone_change_keys_once() { for stays in [true, false] { for back in [Read, Write, Admin] { assert_eq!(two_by_their_own(stays, back, &[]), (vec![1, 1, 1], vec![])); } } }

/// X and Y, and maybe Z, whose actors read each other; everybody in `people` has a role that replaces keys on some of them. Somebody is put out, whom all hear of at once; then all write at the same moment, each having heard
/// what was there before. After how many such rounds nobody writes, of 7.
fn all_at_once(grants: &[(Person, Thing, Actor, Role)], things: usize, off: &[Rule]) -> usize {
    let minted = [ANN, BEN, OLGA];
    let mut g = set(&minted[..things], grants, off);
    let c = lowers(&mut g, ANN, X, MAL);
    let mut all: Set = (0..c + 1).collect();
    let l = [ANN, BEN, OLGA, PAT, 5];
    for n in 0..7 {
        let was = all.len();
        let ids: Vec<Id> = all.iter().copied().collect();
        for p in l { g.hear(p, &ids); }
        for p in l { g.says(p); }
        all.extend(l.iter().flat_map(|&p| g.view(p).held.keys().copied()).collect::<Vec<_>>());
        if all.len() == was { return n; }
    }
    7
}
#[test]
fn who_writes_at_the_same_moment_comes_to_rest() {
    let all = [(ANN, X, MAL, Admin), (ANN, X, BEN, Write), (ANN, X, PAT, Write), (ANN, X, 5, Write), (ANN, X, H, Read), (ANN, X, K, Read), (BEN, Y, OLGA, Write), (BEN, Y, PAT, Write), (BEN, Y, F, Read), (BEN, Y, K, Read),
        (OLGA, Z, F, Read), (OLGA, Z, H, Read)];
    assert_eq!((all_at_once(&all, 3, &[]), all_at_once(&all, 3, &[Rule::Answered])), (4, 7));
    let three = [(ANN, X, MAL, Admin), (ANN, X, BEN, Write), (ANN, X, PAT, Write), (ANN, X, 5, Write), (ANN, X, H, Read), (ANN, X, K, Read), (BEN, Y, 5, Write), (BEN, Y, F, Read), (BEN, Y, K, Read),
        (OLGA, Z, ANN, Write), (OLGA, Z, BEN, Write), (OLGA, Z, PAT, Write), (OLGA, Z, F, Read), (OLGA, Z, H, Read)];
    assert_eq!((all_at_once(&three, 3, &[]), all_at_once(&three, 3, &[Rule::Stay])), (5, 7));
}

/// Ann only writes X. Olga, its admin, puts Mallory out, and each replaces F's keys not having heard the other's: Olga all of them, so Ann's are no end. Then Olga puts Pat out, leaves, and is lost before she changes any. No
/// admin is left. Whether Pat still opens the keys of F that Ann goes by: she holds the key for write of Olga's set, and can go on from that one.
#[test]
fn a_writer_goes_on_from_the_set_that_others_go_by() {
    let mut g = set(&[OLGA], &[(OLGA, X, ANN, Write), (OLGA, X, PAT, Read), (OLGA, X, MAL, Admin)], &[]);
    let c = lowers(&mut g, OLGA, X, MAL);
    for p in [ANN, OLGA] { g.hear(p, &[c]); g.says(p); }
    for a in [PAT, OLGA] { let c = lowers(&mut g, OLGA, X, a); g.hear(OLGA, &[c]); }
    let all: Vec<Id> = g.view(OLGA).held.keys().copied().collect();
    g.hear(ANN, &all);
    g.rest(&[ANN]);
    assert_eq!((opens(&g, PAT, F, ANN), g.faults), (false, vec![]));
}

// ---- By hand ----
fn env(k: &str, or: u64) -> u64 { std::env::var(k).ok().and_then(|x| x.parse().ok()).unwrap_or(or) }
const PEOPLE: usize = 6;
/// One play: 2 or 3 things, each with an actor or two, and these with roles on each other, at random.
struct Play { g: Game, r: Rng, things: Vec<Thing>, owned: Vec<Actor>, gone: Set, hidden: Vec<Id> }
impl Play {
    fn new(seed: u64, lies: usize, off: &[Rule]) -> Play {
        let mut r = Rng::thread(seed, 7);
        let mut g = Game::new(PEOPLE);
        g.w.off = off.to_vec();
        g.bad = (PEOPLE - lies..PEOPLE).collect();
        let n = env("THINGS", 2 + r.below(2) as u64) as usize;
        let (mut things, mut owned) = (vec![], vec![]);
        let one = |r: &mut Rng, l: &[Role]| l[r.below(l.len())];
        for i in 0..n {
            let m = i % 3;
            let t = g.thing(m);
            things.push(t);
            owned.push(g.actor(m, t));
            if r.below(4) == 0 { owned.push(g.actor(m, t)); }
            for p in 0..PEOPLE { if p != m && r.below(2) == 0 { let l = one(&mut r, &[Read, Write, Admin, Admin]); g.act(m, t, Kind::Give(p, l)); } }
        }
        let all: Vec<Person> = (0..PEOPLE).collect();
        for p in 0..3 { g.tell(p, &all); }
        for i in 0..n { for &a in &owned.clone() { if g.w.behind[a] != Some(things[i]) && r.below(3) > 0 { let l = one(&mut r, &[Read, Write, Admin, Admin]); g.act(i % 3, things[i], Kind::Give(a, l)); } } }
        for _ in 0..3 { for p in 0..PEOPLE { g.tell(p, &all); } }
        Play { g, r, things, owned, gone: Set::new(), hidden: vec![] }
    }
    fn one<T: Copy>(&mut self, l: &[T]) -> T { l[self.r.below(l.len())] }
    fn held(&self, p: Person) -> Vec<Id> { self.g.view(p).held.keys().copied().collect() }
    fn some(&mut self) -> Vec<Person> { (0..PEOPLE).filter(|p| !self.gone.contains(p) && self.r.below(2) == 0).collect() }
    fn give_out(&mut self, l: &[Id], to: &[Person]) { for &q in to { self.g.hear(q, l); if !self.g.bad.contains(&q) { self.g.says(q); } } }
    fn step(&mut self) {
        let p = self.r.below(PEOPLE);
        if self.gone.contains(&p) { return; }
        let t = self.one(&self.things.clone());
        if self.g.bad.contains(&p) && self.r.below(3) > 0 { return self.lie(p); }
        match self.r.below(10) {
            0..=4 => {
                let was = self.g.w.commits.len();
                let x = if self.r.below(3) > 0 { self.r.below(PEOPLE) } else { self.one(&self.owned.clone()) };
                if self.g.w.behind[x] == Some(t) { return; }
                let k = if self.r.below(4) > 0 { Kind::Lower(x, self.one(&[None, None, Read, Write])) } else { Kind::Give(x, self.one(&[Read, Write, Admin])) };
                if self.g.act(p, t, k).is_none() { return; }
                // (heard whole, or as if its author were lost before it replaced any keys)
                let l = if self.r.below(3) == 0 { vec![was] } else { self.held(p) };
                let to = self.some();
                self.give_out(&l, &to);
            }
            5..=8 => { let l = self.held(p); let l = if self.r.below(3) == 0 { l.into_iter().filter(|_| self.r.below(4) > 0).collect() } else { l }; let to = self.some(); self.give_out(&l, &to); }
            _ => if p > 0 && self.r.below(2) == 0 { self.gone.insert(p); },
        }
    }
    /// A rival of some keys that they hold, or a role commit by these, at any date; to some, or kept.
    fn lie(&mut self, p: Person) {
        let (w, v) = (&self.g.w, self.g.view(p));
        let ring: Vec<(Actor, Role, Id)> = w.ring(p, v.held.keys().copied().chain(self.hidden.iter().copied()).collect::<Set>().into_iter().collect::<Vec<_>>().into_iter()).into_iter().filter(|x| x.1 >= Write).collect();
        let (by, level, set) = self.one(&ring);
        let (at, n) = (self.g.at, self.g.w.commits.len());
        let ts = if self.r.below(2) == 0 { at } else { 1 + self.r.below(at as usize) as u64 };
        let w = &self.g.w;
        let path = if w.behind[by].is_some() { vec![(p, [FIRST].into())] } else { vec![] };
        let lowers: Set = w.commits.iter().enumerate().filter(|(_, c)| matches!(c.kind, Kind::Lower(..))).map(|x| x.0).collect();
        let c = Commit { on: 0, author: by, keys: [set].into(), level, ts, kind: Kind::Text, roles: Set::new(), content: Set::new(), against: Set::new(), path, seals: vec![], deputy: Deputy::None, history: true, under: Option::None, tells: vec![], by: p };
        let c = if w.behind[by].is_some() && self.r.below(2) == 0 {
            let on = self.g.w.behind[by].unwrap();
            let mut seals = vec![Seal { of: by, set: n, role: level, had: level, to: p, ends: [FIRST].into() }];
            if self.r.below(2) == 0 { let q = self.r.below(PEOPLE); seals.push(Seal { of: by, set: n, role: level, had: level, to: q, ends: [FIRST].into() }); }
            let against = if self.r.below(2) == 0 { lowers.into_iter().filter(|&x| self.g.w.commits[x].on == on).collect() } else { Set::new() };
            Commit { on, kind: Kind::Next([set].into(), level), against, seals, ..c }
        } else {
            if level < Admin { return; }
            let x = self.r.below(PEOPLE);
            let on = self.one(&self.things.clone());
            Commit { on, kind: if self.r.below(3) > 0 { Kind::Lower(x, None) } else { Kind::Give(p, Admin) }, ..c }
        };
        let i = self.g.push(c);
        self.hidden.push(i);
        self.g.hear(p, &[i]);
        let to = self.some();
        let l: Vec<Id> = if self.r.below(2) == 0 { self.hidden.clone() } else { vec![i] };
        self.give_out(&l, &to);
    }
}
/// What is wrong at rest among `l`, whom all commits have reached. Nothing is excused: each says who could still do something about it.
fn wrong(g: &Game, l: &[Person]) -> Vec<String> {
    let (w, mut out) = (&g.w, vec![]);
    let rings: BTreeMap<Person, Ring> = (0..g.views.len()).map(|q| (q, w.ring(q, 0..w.commits.len()))).collect();
    let mine: BTreeMap<Person, Ring> = l.iter().map(|&q| (q, w.ring(q, g.view(q).held.keys().copied()))).collect();
    for f in 0..w.behind.len() {
        let Some(b) = w.behind[f] else { continue };
        let behind: Vec<Person> = l.iter().copied().filter(|&p| g.view(p).now().mine.contains_key(&f)).collect();
        if behind.is_empty() { continue; }
        let ends: Set = l.iter().flat_map(|&p| w.goes(g.view(p), b, f).0).collect();
        let fork = behind.iter().any(|&p| (0..w.mint.len()).any(|t| g.view(p).now().role(t) > None && w.entries(g.view(p), t).iter().any(|e| matches!(e.fork, Fork::Roles(_)))));
        for q in 0..g.views.len() {
            if behind.contains(&q) || behind.iter().any(|&p| g.may_be(p, q).get(&f).is_some_and(|&r| r >= Read)) { continue; }
            // (out at each of these, or also on every side of each fork)
            let some = behind.iter().any(|&p| w.behind.iter().flatten().any(|&t| g.view(p).now().role(t) > None && w.from_no_side(g.view(p), t).may_have(q) >= Read));
            for &e in &ends { if w.opens(&rings[&q], f, e, Read) {
                // (the key of the level that it takes to replace it)
                let can = behind.iter().any(|&p| w.opens(&mine[&p], f, e, Write) && g.view(p).now().mine[&f] >= Write);
                let hostile = e != FIRST && g.bad.contains(&w.commits[e].by);
                out.push(format!("leak: {q} opens {e} of {f}; on some side {some}, fork {fork}, somebody in could replace it {can}, made by a liar {hostile}"));
            } }
        }
        for &p in &behind {
            let v = g.view(p);
            if v.now().pending.contains(&b) { continue; }
            let role = v.now().mine[&f];
            let has = |x: Person, e: Id| LEVELS.iter().filter(|&&l| l <= role).all(|&l| w.opens(&mine[&x], f, e, l));
            if w.goes(v, b, f).0.iter().any(|&e| has(p, e)) { continue; }
            let help = behind.iter().any(|&x| x != p && g.view(x).now().mine[&f] >= Write && ends.iter().any(|&e| has(x, e)) && g.may_be(x, p).get(&f).is_some_and(|&r| r >= role));
            let any = w.opens(&mine[&p], f, *w.goes(v, b, f).0.first().unwrap(), Read);
            let liar = w.goes(v, b, f).0.iter().any(|&e| e != FIRST && g.bad.contains(&w.commits[e].by));
            out.push(format!("shut: {p} has {role:?} behind {f}, and no key for it; reads {any}, somebody here has one {help}, fork {fork}, by a liar's keys {liar}"));
        }
    }
    out
}
fn run(seed: u64, lies: usize, off: &[Rule]) -> (Play, Vec<String>) {
    let mut p = Play::new(seed, lies, off);
    for _ in 0..env("STEPS", 2 + seed % 9) { p.step(); }
    let l: Vec<Person> = (0..PEOPLE).filter(|x| !p.gone.contains(x) && !p.g.bad.contains(x)).collect();
    let mut bad: Vec<String> = p.g.faults.iter().filter(|f| f.starts_with("rest")).cloned().collect();
    let kept: Vec<Id> = p.hidden.clone().into_iter().filter(|_| p.r.below(2) == 0).collect();
    // all that anybody has made, in an order of each one's own
    let mut all: Vec<Id> = l.iter().flat_map(|&q| p.held(q)).chain(kept).collect::<Set>().into_iter().collect();
    let turns = std::env::var_os("TOGETHER").is_none();
    for n in 0.. {
        if std::env::var_os("TRACE").is_some() { println!("round {n} at {}", p.g.at); }
        if n == env("ROUNDS", if turns { 14 } else { 40 }) as usize { bad.push("rest: never".into()); break; }
        let mut moved = false;
        // (all at the same time, each having heard what there was before)
        if !turns {
            for &q in &l { if all.iter().any(|c| !p.g.view(q).held.contains_key(c) && !p.g.view(q).waits.contains(c)) { p.g.hear(q, &all); moved = true; } }
            for &q in &l { p.g.pass(q); moved |= p.g.says(q); }
            all = l.iter().flat_map(|&q| p.held(q)).chain(all).collect::<Set>().into_iter().collect();
            if moved { continue; }
            break;
        }
        for &q in &l {
            if all.iter().any(|c| !p.g.view(q).held.contains_key(c) && !p.g.view(q).waits.contains(c)) { p.g.hear(q, &all); moved = true; }
            p.g.pass(q);
            moved |= p.g.says(q);
            all = all.into_iter().chain(p.held(q)).collect::<Set>().into_iter().collect();
        }
        if !moved { break; }
    }
    bad.extend(p.g.faults.iter().filter(|f| f.starts_with("rest") || f.starts_with("seal")).cloned());
    if !bad.iter().any(|f| f.starts_with("rest")) { bad.extend(wrong(&p.g, &l)); }
    (p, bad)
}
fn off() -> Vec<Rule> { RULES.into_iter().filter(|r| std::env::var("ONLY").is_ok_and(|x| x.split(',').any(|x| x == format!("{r:?}")))).collect() }
#[test]
#[ignore = "by hand: RUNS plays FROM, with LIES people who lie"]
fn plays() {
    let (from, n, lies, off) = (env("FROM", 0), env("RUNS", 400), env("LIES", 0) as usize, off());
    let k = env("JOBS", 8);
    let l: Vec<(u64, String)> = std::thread::scope(|x| (0..k).map(|i| { let off = &off; x.spawn(move || (from + i..from + n).step_by(k as usize).flat_map(|s| {
        let at = std::time::Instant::now();
        let r = std::panic::catch_unwind(|| run(s, lies, off).1).unwrap_or(vec!["panic".into()]);
        let slow = at.elapsed().as_secs() > 20;
        r.into_iter().chain(slow.then(|| "slow".to_string())).map(move |f| (s, f)).collect::<Vec<_>>()
    }).collect::<Vec<_>>()) }).collect::<Vec<_>>().into_iter().flat_map(|h| h.join().unwrap()).collect());
    let mut by: BTreeMap<String, BTreeSet<u64>> = BTreeMap::new();
    for (s, f) in l { let f: String = f.split_once(':').map(|(k, r)| format!("{k}:{}", r.split(';').nth(1).unwrap_or(""))).unwrap_or(f); by.entry(f).or_default().insert(s); }
    for (f, l) in by { let mut v: Vec<u64> = l.iter().copied().collect(); v.sort_by_key(|s| (s % 9, *s)); println!("{} {f} {:?}", l.len(), &v[..v.len().min(6)]); }
}
/// As `one_act_changes_each_actors_keys_once`, of N things with roles at random; `two`: one of them has two actors.
fn some_on_each_other(n: usize, two: bool, seed: u64) -> (usize, usize) {
    let mut r = Rng::thread(seed, 3);
    let mut g = Game::new(3);
    let mut owned = vec![];
    for i in 0..n { let t = g.thing(ANN); owned.push((t, g.actor(ANN, t))); if two && i == 0 { owned.push((t, g.actor(ANN, t))); } }
    g.act(ANN, X, Kind::Give(BEN, Admin)).unwrap();
    for t in 0..n { for &(b, a) in &owned { if b != t { let x = [None, Read, Write, Admin][r.below(4)]; if x > None { g.act(ANN, t, Kind::Give(a, x)).unwrap(); } } } }
    let was = g.w.commits.len();
    g.act(ANN, X, Kind::Lower(BEN, None)).unwrap();
    ((was..g.w.commits.len()).filter(|&c| g.w.is_next(c)).count(), g.faults.len())
}
#[test]
#[ignore = "by hand: what one act costs where RUNS times N things have roles on each other"]
fn spread() {
    for two in [false, true] { for n in 2..=env("N", 4) as usize {
        let all: Vec<_> = (0..env("RUNS", 100)).map(|s| some_on_each_other(n, two, s)).collect();
        println!("actors {}: most {} mean {:.1}, past the limit of writes {}", n + two as usize, all.iter().map(|x| x.0).max().unwrap(), all.iter().map(|x| x.0).sum::<usize>() as f64 / all.len() as f64, all.iter().filter(|x| x.1 > 0).count());
    } }
}
#[test]
#[ignore = "by hand: one of these plays, SEED"]
fn play() { let (p, bad) = run(env("SEED", 0), env("LIES", 0) as usize, &off()); p.g.dump(); println!("gone {:?} hidden {:?}", p.gone, p.hidden); for b in bad { println!("WRONG {b}"); } }
