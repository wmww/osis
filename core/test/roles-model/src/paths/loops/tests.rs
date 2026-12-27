//! Hand worlds of the rule of `loops`, each beside today's walk; then every small world.

use super::*;
use signed::{judge_signed, How, Judged};
use Role::{Admin, None as Out};

mod features;
mod later;
mod sides;
mod live;
mod writers;

const ALICE: Thing = 1;
const BOB: Thing = 2;
const CAROL: Thing = 3;
const MALLORY: Thing = 5;
const ERIN: Thing = 6;

const LOOPS: Rules = rules(None, Judging::Spec);

const fn rules(signed: Option<How>, judging: Judging) -> Rules {
    Rules { signed, judging, ..Rules::fixed() }
}

fn read(w: &World, r: &Rules, trust: &[Id]) -> Judged {
    judge_signed(w, r, &View::all(w).trusting(trust))
}

/// Alice's team, everybody else an admin of it by her.
fn team(of: &[Thing]) -> (World, Vec<Id>) {
    let mut w = World::new(&[(ALICE, A)]);
    let g = of.iter().map(|&p| w.grant(ALICE, 1, &[], A, p, Admin, &[])).collect();
    (w, g)
}

/// What the old walk got wrong: two removed admins take out nobody.
#[test]
fn a_removal_whose_author_was_out_stands_nowhere() {
    let mut w = World::new(&[(MALLORY, A)]);
    let gb = w.grant(MALLORY, 1, &[], A, BOB, Admin, &[]);
    let gc = w.grant(MALLORY, 1, &[], A, CAROL, Admin, &[]);
    let ge = w.grant(CAROL, 10, &[], A, ERIN, Admin, &[]);
    let r = w.grant(CAROL, 21, &[], A, MALLORY, Out, &[gb, gc]);
    // (Erin names what Carol's removal kept too, as vouching asks)
    let r2 = w.grant(ERIN, 55, &[], A, CAROL, Out, &[gb, gc, ge, r]);
    w.grant(CAROL, 12, &[], A, CAROL, Out, &[]);
    let x = w.grant(MALLORY, 43, &[], A, BOB, Out, &[]);
    for how in [None, Some(How::Rule)] {
        for t in [&[][..], &[r], &[r, r2]] {
            let j = read(&w, &rules(how, Judging::Loops), t);
            assert!(j.rd.role(BOB, A) == Admin && !j.acts().contains(&x) && j.forks().is_empty(), "{how:?} {t:?} {:?}\n{}", j.forks(), signed::trace_acts(&j));
            assert_eq!(read(&w, &rules(how, Judging::Walk), t).rd.role(BOB, A), Out);
        }
    }
}

/// The same issue's ring: A removes B, B removes C, C removes A. One fork, whatever the dates;
/// today dates decide and none is shown.
#[test]
fn a_ring_is_one_fork() {
    for (a, b, c) in [(5, 6, 7), (7, 6, 5), (6, 5, 7)] {
        let mut w = World::new(&[(9, A)]);
        let g: Vec<Id> = (1..=3).map(|p| w.grant(9, 1, &[], A, p, Admin, &[])).collect();
        let ab = w.grant(1, a, &[], A, 2, Out, &[g[1]]);
        let bc = w.grant(2, b, &[], A, 3, Out, &[g[2]]);
        let ca = w.grant(3, c, &[], A, 1, Out, &[g[0]]);
        assert_eq!(open_loops(&w, &LOOPS, &View::all(&w)), [vec![ab, bc, ca]].map(|mut l| { l.sort_by_key(|&i| w.key(i)); l }));
        // one heard first defends itself no more: a node that trusted it asks too
        assert_eq!(open_loops(&w, &LOOPS, &View::all(&w).trusting(&[ab])).len(), 1);
        // choosing one settles it: whom it removes is out, and so is what they did
        let v = choose_loop(&w, &LOOPS, &View::all(&w), ab);
        assert_eq!(v.trust, stood(&w, &LOOPS, &v));
        let j = judge_signed(&w, &LOOPS, &v);
        assert!(j.forks().is_empty() && j.rd.applied.contains(&ab) && !j.rd.applied.contains(&bc) && j.rd.applied.contains(&ca));
    }
}

/// The same issue's other world: a write that applies nowhere decides nothing unshown.
#[test]
fn an_idle_write_decides_nothing_unshown() {
    // H is A's mint admin; Z and N6 as in `repro_an_idle_write_with_no_right_decides_nothing`
    let (h, z, n6) = (1, 2, 3);
    let mut w = World::new(&[(h, A)]);
    w.grant(z, 12, &[], A, n6, Out, &[]);
    let again = w.grant(n6, 8, &[], A, h, Admin, &[0]);
    let less_h = w.grant(n6, 7, &[], A, h, Role::Write, &[0, 1]);
    w.grant(z, 5, &[], A, n6, Admin, &[1, 2]);
    let r = w.grant(h, 10, &[], A, z, Out, &[]);
    w.grant(h, 2, &[], A, z, Admin, &[0, 2]);
    let all = read(&w, &LOOPS, &[]);
    let less = judge_signed(&w, &LOOPS, &View::all(&w).without(&[again]));
    assert!(all.rd.observed(&w) == less.rd.observed(&w) || !all.forks().is_empty(), "{again} {less_h} {r}");
}

/// Two admins remove each other: one fork, and trust in either settles it.
#[test]
fn a_pair_is_a_fork_and_trust_settles_it() {
    let (mut w, g) = team(&[BOB, CAROL]);
    let bc = w.grant(BOB, 5, &[], A, CAROL, Out, &[g[1]]);
    let cb = w.grant(CAROL, 6, &[], A, BOB, Out, &[g[0]]);
    assert_eq!(open_loops(&w, &LOOPS, &View::all(&w)), [vec![bc, cb]]);
    assert!(read(&w, &LOOPS, &[bc]).rd.role(CAROL, A) == Out && read(&w, &LOOPS, &[bc]).rd.role(BOB, A) == Admin);
    assert!(read(&w, &LOOPS, &[cb]).rd.role(BOB, A) == Out && read(&w, &LOOPS, &[cb]).rd.role(CAROL, A) == Admin);
    // Alice removing one, naming neither removal, ends it everywhere
    w.grant(ALICE, 9, &[], A, BOB, Out, &[g[0]]);
    let j = read(&w, &LOOPS, &[]);
    assert!(j.forks().is_empty() && j.rd.role(CAROL, A) == Admin && j.rd.role(BOB, A) == Out);
}

/// Bob, removed by Carol, dates a removal of her after it. Where Carol's is trusted nothing is
/// open. Today a fork is, and Bob's is no seed of Carol's, being later, so nothing takes a side.
#[test]
fn a_removed_one_opens_no_fork_with_a_later_date() {
    let (mut w, g) = team(&[BOB, CAROL]);
    let cb = w.grant(CAROL, 6, &[], A, BOB, Out, &[g[0]]);
    let x = w.grant(BOB, 9, &[], A, CAROL, Out, &[g[1]]);
    let j = read(&w, &LOOPS, &[cb]);
    assert!(j.forks().is_empty() && j.rd.role(CAROL, A) == Admin && j.rd.role(BOB, A) == Out);
    let today = Rules::fixed();
    assert_eq!(read(&w, &today, &[cb]).forks(), [x]);
    assert!(!seeds(&w, &today, &View::all(&w), &Set::from([cb])).contains_key(&x));
}

/// Carol removes Bob, who had made her admin, and does not name it: her removal falls alone.
/// Control: shown as a fork.
#[test]
fn a_removal_taking_its_own_ground_falls() {
    let (mut w, g) = team(&[BOB]);
    let c = w.grant(BOB, 3, &[], A, CAROL, Admin, &[]);
    let r = w.grant(CAROL, 6, &[], A, BOB, Out, &[g[0]]);
    let j = read(&w, &LOOPS, &[]);
    assert!(j.forks().is_empty() && !j.rd.applied.contains(&r) && j.rd.applied.contains(&c));
    assert_eq!(read(&w, &rules(None, Judging::SelfForks), &[]).forks(), [r]);
}

/// Bob made Carol admin, and she removes him, naming that. He dates a leave back to before it: as
/// if he had never made her one. That is a fork, his leave one side; trust in her removal settles it.
#[test]
fn a_leave_dated_back_under_its_remover_is_a_fork() {
    let (mut w, _) = team(&[BOB]);
    let c = w.grant(BOB, 3, &[], A, CAROL, Admin, &[]);
    let r = w.grant(CAROL, 6, &[], A, BOB, Out, &[c]);
    let l = w.grant(BOB, 2, &[], A, BOB, Out, &[]);
    assert_eq!(open_loops(&w, &LOOPS, &View::all(&w)), [vec![l, r]]);
    let j = read(&w, &LOOPS, &[r]);
    assert!(j.forks().is_empty() && j.rd.role(CAROL, A) == Admin && j.rd.role(BOB, A) == Out && !j.rd.applied.contains(&l));
}

/// Two removals of Bob, one having his grant of Erin: no fork, and without vouching it falls.
/// With it, it stands where the one who had it speaks for it.
#[test]
fn two_removals_of_one_are_no_fork() {
    for (first, second) in [(5, 6), (6, 5)] {
        let (mut w, g) = team(&[BOB, CAROL]);
        let e = w.grant(BOB, 3, &[], A, ERIN, Admin, &[]);
        let ra = w.grant(ALICE, first, &[], A, BOB, Out, &[g[0], e]);
        let rc = w.grant(CAROL, second, &[], A, BOB, Out, &[g[0]]);
        for t in [&[][..], &[ra], &[rc], &[ra, rc]] {
            let j = read(&w, &LOOPS, t);
            assert!(j.forks().is_empty() && !j.acts().contains(&e));
        }
        w.addendum(ALICE, 8, &[], A, rc, &[e]);
        for t in [&[][..], &[ra], &[rc], &[ra, rc]] {
            let j = read(&w, &rules(Some(How::Rule), Judging::Loops), t);
            assert!(j.forks().is_empty() && j.acts().contains(&e), "{first} {t:?}");
        }
    }
}

/// A world of `n` people, the first the founder, and what everyone wrote.
/// `acts` as (author, whom, admin or out, list), dated by position, or by `dates`.
fn small(acts: &[(Thing, Thing, Role, Set)], dates: &[u32]) -> World {
    let mut w = World::new(&[(1, A)]);
    for ((a, b, r, l), t) in acts.iter().zip(dates) {
        w.push(*a, *t, &[], A, Kind::set(*b, *r).listing(l.clone()));
    }
    w
}

/// (Of a leave only what it takes is compared: one by somebody who had no grant could not have applied.)
fn standing(w: &World, r: &Rules, held: &Set, trust: &Set) -> (Set, bool, BTreeMap<Grant, Role>) {
    let v = View { held: held.clone(), trust: trust.clone() };
    let rd = judge(w, r, &v);
    let open = !forks(w, r, &v).is_empty();
    let on = rd.applied.iter().copied().filter(|&i| !w.leave(i)).collect();
    (on, open, rd.roles.into_iter().filter(|x| x.1 > Out).collect())
}

/// Whether act `h` rests on a grant that `on`, what stood before, ends for it: a standing removal
/// after every standing grant of its author's does not name it, or its author never had one.
fn cut_off(w: &World, on: &Set, h: Id) -> bool {
    let author = w.commits[h].author;
    let set = |i: Id| w.sets(i) == Some((author, A));
    let grant = on.iter().filter(|&&g| set(g) && w.lowers(g).is_none()).map(|&g| w.key(g)).chain((author == 1).then_some((0, 0, 0))).max();
    grant.is_none_or(|g| on.iter().any(|&r| set(r) && w.lowers(r).is_some() && !w.leave(r) && w.key(r) > g && !w.in_frontier(r, h)))
}

type Act = (Thing, Thing, Role, Set);

/// Every trust set a node may come to with the whole of `w`: its commits after the first `from` reach it one
/// at a time in any order, and its user chooses, and chooses again, among the removals of a loop.
/// `keeps`: it goes on trusting what fell.
fn trusts(w: &World, r: &Rules, from: usize, keeps: bool) -> BTreeSet<Set> {
    let n = w.commits.len();
    let next = |v: View| View { trust: if keeps { stood(w, r, &v).union(&v.trust).copied().collect() } else { stood(w, r, &v) }, held: v.held };
    let mut seen: BTreeSet<(Set, Set)> = BTreeSet::new();
    let mut todo = vec![next(View { held: (0..from).collect(), trust: Set::new() })];
    while let Some(v) = todo.pop() {
        if !seen.insert((v.held.clone(), v.trust.clone())) {
            continue;
        }
        for i in (0..n).filter(|i| !v.held.contains(i)) {
            let mut x = v.clone();
            x.held.insert(i);
            todo.push(next(x));
        }
        let (b, s) = settled(w, r, &v);
        for l in s.loops.iter().chain(&s.decided) {
            for i in b.ids.iter().zip(&b.word).filter(|(&i, k)| l.contains(k) && w.lowers(i).is_some()).map(|x| *x.0) {
                todo.push(next(choose_loop(w, r, &v, i)));
            }
        }
    }
    seen.into_iter().filter(|x| x.0.len() == n).map(|x| x.1).collect()
}

/// What `every` runs.
struct Family {
    people: Thing,
    /// The founder first lets this many of the others in.
    team: usize,
    /// Then this many acts by anyone, with any lists,
    acts: usize,
    /// all of them standing in the end (else any).
    stand: bool,
    /// Then this many made up at any date by whoever is cut off, naming nothing or everything.
    made_up: usize,
    stride: usize,
    /// Read also by nodes that a user's choices, or what they held, left trusting any of its removals.
    sided: bool,
    /// Control: such a node goes on trusting what fell.
    keeps: bool,
}

/// Every world of a family: what those cut off make up changes no reading trusting the removals
/// that stood, where no fork is open, and none trusting nothing unless a fork is shown; and trusting what stands moves nothing.
fn every(fam: &Family, r: &Rules) -> crate::Findings<String> {
    let kinds: Vec<(Thing, Thing, Role)> = (1..=fam.people).flat_map(|a| (1..=fam.people).flat_map(move |b| [(a, b, Admin), (a, b, Out)])).filter(|&(a, b, r)| a != b || r == Out).collect();
    let start: Vec<Act> = (0..fam.team).map(|k| (1, 2 + k as Thing, Admin, Set::new())).collect();
    let made = |acts: &[Act]| small(acts, &(0..acts.len() as u32).map(|k| 10 + 10 * k).collect::<Vec<_>>());
    let mut worlds = vec![start];
    for _ in 0..fam.acts {
        let mut next = vec![];
        for acts in &worlds {
            for &(a, b, role) in &kinds {
                // a list is a removal's, and names only what rests on what it lowers
                let may: Vec<Id> = if role == Admin || a == b { vec![] } else { (0..acts.len()).filter(|&j| acts[j].0 == b).collect() };
                for bits in 0..1usize << may.len() {
                    let l: Set = may.iter().enumerate().filter(|(k, _)| bits >> k & 1 == 1).map(|(_, &j)| j).collect();
                    let mut x = acts.clone();
                    x.push((a, b, role, l));
                    next.push(x);
                }
            }
        }
        if fam.stand {
            next.retain(|acts| judge(&made(acts), &LOOPS, &View::all(&made(acts))).applied.len() == acts.len());
        }
        worlds = next;
    }
    crate::family_on_every_core(worlds.len(), fam.stride, |i, f: &mut crate::Findings<String>| {
        let w = made(&worlds[i]);
        let old_n = w.commits.len();
        let held: Set = (0..old_n).collect();
        f.worlds += 1;
        let (_, open, _) = standing(&w, r, &held, &Set::new());
        f.count("forks", u64::from(open));
        if r.judging != Judging::Walk && open_loops(&w, r, &View::all(&w)).iter().any(|l| l.len() < 2) {
            f.failed(vec!["alone: a fork of one removal".into()], &format!("{:?}", worlds[i]));
        }
        let mut starts: Vec<(Set, Set, BTreeMap<Grant, Role>)> = vec![];
        let all: BTreeSet<Set> = if fam.sided { trusts(&w, r, fam.team, fam.keeps) } else { BTreeSet::from([Set::new()]) };
        for t in all {
            let (base, open, roles) = standing(&w, r, &held, &t);
            let trust = if fam.sided { t } else { base.iter().copied().filter(|&i| w.lowers(i).is_some() && !w.leave(i)).collect() };
            if !open && !trust.is_empty() {
                starts.push((base, trust, roles));
            }
        }
        let show = |x: &World| format!("{:?}", x.commits.iter().map(|c| match &c.kind { Kind::Grant { holder, role, frontier, .. } => (c.ts, c.author, *role, *holder, frontier.clone()), _ => unreachable!() }).collect::<Vec<_>>());
        for (base, trust, roles) in starts {
        if standing(&w, r, &held, &trust).0 != base {
            f.failed(vec!["still: trust in what stood moves the reading".into()], &format!("{trust:?} {}", show(&w)));
            continue;
        }
        let settled = !standing(&w, r, &held, &Set::new()).1;
        let mut stack = vec![(w.clone(), 0usize)];
        while let Some((x, k)) = stack.pop() {
            if k > 0 {
                let all: Set = (0..x.commits.len()).collect();
                // who holds what, and which of the acts from before stand
                let same = |s: &Set, now: &BTreeMap<Grant, Role>| *now == roles && s.iter().copied().filter(|&i| i < old_n).collect::<Set>() == base;
                f.count("hostile ends", 1);
                let mut fails = vec![];
                let (now, open, has) = standing(&x, r, &all, &trust);
                if open {
                    fails.push("asked: a fork is open at one trusting the removals".to_string());
                }
                if !same(&now, &has) {
                    fails.push("trusted: a removed one changes a reading that trusts the removals".to_string());
                }
                let (now, open, has) = standing(&x, r, &all, &Set::new());
                if settled && !open && !same(&now, &has) {
                    fails.push("unshown: a removed one changes a reading and no fork is shown".to_string());
                }
                f.count("hostile forks", u64::from(open));
                f.failed(fails, &format!("{trust:?} {}", show(&x)));
            }
            if k == fam.made_up {
                continue;
            }
            for &(a, b, role) in &kinds {
                for t in 0..=old_n as u32 {
                    for full in [false, true] {
                        if full && (role == Admin || a == b) {
                            continue;
                        }
                        let mut y = x.clone();
                        let l: Set = if full { (0..y.commits.len()).collect() } else { Set::new() };
                        let h = y.push(a, 5 + 10 * t + k as u32, &[], A, Kind::set(b, role).listing(l));
                        if cut_off(&y, &base, h) {
                            stack.push((y, k + 1));
                        }
                    }
                }
            }
        }
        }
    })
}

const ANY: Family = Family { people: 3, team: 1, acts: 2, stand: false, made_up: 1, stride: 1, sided: true, keeps: false };

#[test]
fn every_tiny_world_holds() {
    let f = every(&ANY, &LOOPS);
    assert!(f.failures == 0 && f.get("hostile ends") > 0 && f.get("hostile forks") > 0, "{:?}", f.fail);
    // the check finds a rule that lets one removal be a fork
    assert!(every(&ANY, &rules(None, Judging::SelfForks)).kinds.contains_key("alone"));
}

/// Two made up, and the controls: the check finds today's walk and a rule deaf to trust.
#[test]
#[ignore = "by hand"]
fn every_small_world_holds() {
    let f = every(&Family { made_up: 2, ..ANY }, &LOOPS);
    f.print("loops");
    assert!(f.failures == 0, "{:?}", f.fail);
    let hole = Family { people: 4, team: 2, acts: 3, stand: true, made_up: 2, stride: 509, sided: false, ..ANY };
    for (how, kind) in [(Judging::Walk, "unshown"), (Judging::Untrusted, "asked")] {
        let f = every(&hole, &rules(None, how));
        f.print(&format!("{how:?}"));
        assert!(f.kinds.contains_key(kind), "{how:?}: {:?}", f.kinds);
    }
}

/// By hand: `PEOPLE TEAM ACTS ANY MADE STRIDE JUDGING`.
#[test]
#[ignore = "by hand"]
fn every_world() {
    let e = |k: &str, d: u64| crate::env_u64(k).unwrap_or(d) as usize;
    let judging = match std::env::var("JUDGING").as_deref() { Ok("walk") => Judging::Walk, Ok("untrusted") => Judging::Untrusted, Ok("self") => Judging::SelfForks, Ok("yields") => Judging::Yields, Ok("raises") => Judging::Loops, _ => Judging::Spec };
    let f = every(&Family { people: e("PEOPLE", 3) as Thing, team: e("TEAM", 1), acts: e("ACTS", 2), stand: e("ANY", 0) == 0, made_up: e("MADE", 2), stride: e("STRIDE", 1), sided: e("SIDED", 1) == 1, keeps: e("KEEPS", 0) == 1 }, &rules(None, judging));
    f.print(&format!("{judging:?}"));
    println!("{:#?}", f.fail);
}

/// The search of `signed` under this rule, with and without vouching.
/// By hand: `SIGNED_FROM SIGNED_WORLDS JUDGING HOW`.
#[test]
#[ignore = "by hand"]
fn plays() {
    let from = crate::env_u64("SIGNED_FROM").unwrap_or(0);
    let n = crate::env_u64("SIGNED_WORLDS").unwrap_or(2_000);
    let how = match std::env::var("HOW").as_deref() { Ok("none") => None, Ok("lists") => Some(How::ListsOnly), Ok("planted") => Some(How::Planted), Ok("anydate") => Some(How::AnyDate), Ok("actnamed") => Some(How::ActNamed), _ => Some(How::Rule) };
    let judging = if std::env::var("JUDGING").as_deref() == Ok("walk") { Judging::Walk } else { Judging::Loops };
    let f = signed::run_by(from..from + n, &rules(how, judging));
    f.print(&format!("{how:?} {judging:?}"));
    println!("{:#?}", f.fail);
}

/// World `SEED` of `plays`, whole.
#[test]
#[ignore = "by hand"]
fn play_one() {
    let how = if std::env::var("HOW").as_deref() == Ok("none") { None } else { Some(How::Rule) };
    let r = rules(how, Judging::Loops);
    let s = crate::env_u64("SEED").unwrap_or(0);
    let j = read(&signed::play(s, &r).0.w, &r, &[]);
    println!("{}forks {:?}", signed::trace_acts(&j), j.forks());
}
