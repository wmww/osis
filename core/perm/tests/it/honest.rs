//! What honest people and hostile ones come to, by nodes that act as `net` has them.

use crate::net::{Ev, Net, Plan, Rules, Who, RULES};
use osis_base::Role;
use roles_model::Rng;
use std::collections::BTreeMap;
use Role::{Admin, Read, Write};
use Who::{A, P};

const LONE: &str = "(kept) one below admin reads the roles otherwise";

/// How often each thing went wrong, with the shortest story of each.
#[derive(Default)]
struct Tally {
    runs: u64,
    skipped: u64,
    rounds: usize,
    commits: usize,
    wrong: BTreeMap<String, (u64, String)>,
    counts: BTreeMap<&'static str, u64>,
}

impl Tally {
    fn add(&mut self, what: String, story: String) {
        let e = self.wrong.entry(what).or_insert((0, story.clone()));
        e.0 += 1;
        if story.len() < e.1.len() {
            e.1 = story;
        }
    }
    fn count(&mut self, what: &'static str, n: u64) {
        *self.counts.entry(what).or_default() += n;
    }
    fn and(mut self, o: Tally) -> Tally {
        self.runs += o.runs;
        self.skipped += o.skipped;
        self.rounds = self.rounds.max(o.rounds);
        self.commits += o.commits;
        for (k, (n, s)) in o.wrong {
            let e = self.wrong.entry(k).or_insert((0, s.clone()));
            e.0 += n;
            if s.len() < e.1.len() {
                e.1 = s;
            }
        }
        for (k, n) in o.counts {
            *self.counts.entry(k).or_default() += n;
        }
        self
    }
    fn say(&self) -> String {
        let mut out = format!("{} runs, at most {} rounds, {} commits; {} left out, the grants themselves a fork; {:?}\n", self.runs, self.rounds, self.commits, self.skipped, self.counts);
        for (k, (n, s)) in &self.wrong {
            out += &format!("== {k}: {n}\n{s}\n");
        }
        out
    }
}

/// Runs `f` for each of `0..n` on every core.
fn each(n: u64, f: impl Fn(u64, &mut Tally) + Sync) -> Tally {
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get() as u64);
    let f = &f;
    std::thread::scope(|s| {
        let hs: Vec<_> = (0..cores).map(|k| s.spawn(move || {
            let mut t = Tally::default();
            (k..n).step_by(cores as usize).for_each(|i| f(i, &mut t));
            t
        })).collect();
        hs.into_iter().fold(Tally::default(), |a, h| a.and(h.join().unwrap()))
    })
}

fn story(plan: &Plan, evs: &[Ev], gone: Option<usize>, net: Option<&Net>) -> String {
    format!("{:?}\n{evs:?}; gone {gone:?}\n{}", plan.things, net.map(|n| n.story()).unwrap_or_default())
}

/// A random plan: things with actors, the first of people alone, each next one held by an actor before it too, and a last
/// thing that has none; with `loops`, an actor has a role on one before it.
fn plan(rng: &mut Rng, loops: bool) -> Plan {
    let people = 3 + rng.below(2);
    let deep = 1 + rng.below(3);
    let mut things: Vec<(bool, Vec<(Who, Role)>)> = vec![];
    for n in 0..deep {
        let mut g: Vec<(Who, Role)> = vec![];
        let few = if n == 0 { 2 + rng.below(people - 1) } else { rng.below(3) };
        for p in rng.perm(people).into_iter().take(few) {
            g.push((P(p), [Write, Admin, Admin][rng.below(3)]));
        }
        if n > 0 {
            g.push((A(rng.below(n)), [Write, Admin, Admin][rng.below(3)]));
        }
        // (its founder is an admin)
        g[0].1 = Admin;
        things.push((true, g));
    }
    if loops && deep > 1 {
        let a = 1 + rng.below(deep - 1);
        things[0].1.push((A(a), [Write, Admin][rng.below(2)]));
    }
    let last = deep - 1;
    let mut g = vec![(A(last), Admin)];
    if rng.below(2) == 0 {
        g.push((P(rng.below(people)), Write));
    }
    things.push((false, g));
    Plan { people, things }
}

fn event(rng: &mut Rng, plan: &Plan) -> Ev {
    let (p, n) = (rng.below(plan.people), rng.below(plan.things.len()));
    let h = plan.things[n].1[rng.below(plan.things[n].1.len())].0;
    match rng.below(12) {
        0..=3 => Ev::Revoke(p, n, h),
        4 => Ev::Lower(p, n, h),
        5 => Ev::Grant(p, n, P(rng.below(plan.people)), [Read, Write, Admin][rng.below(3)]),
        6..=8 => Ev::Write(p, n),
        _ => Ev::Sync(p, rng.below(plan.people)),
    }
}

/// `event`, or now and then somebody leaves.
fn event_or_leave(rng: &mut Rng, plan: &Plan) -> Ev {
    let (p, n) = (rng.below(plan.people), rng.below(plan.things.len()));
    if rng.below(8) == 0 { Ev::Leave(p, n) } else { event(rng, plan) }
}

/// One history, all alive hearing all of it in the end: whether it comes to what is wanted.
fn run(plan: &Plan, evs: &[Ev], gone: Option<usize>, at_once: bool, rules: Rules, rng: &mut Rng, t: &mut Tally) {
    let mut net = Net::new(plan, rules);
    let live: Vec<usize> = (0..plan.people).filter(|&p| Some(p) != gone).collect();
    let mut go = || -> Result<Option<usize>, crate::net::NoRest> {
        for &e in evs {
            if matches!(e, Ev::Sync(p, q) if p == q) {
                continue;
            }
            net.act(e)?;
        }
        // whoever goes for good had shown somebody what it did
        if let Some(g) = gone {
            net.now += 1;
            let to = live[rng.below(live.len())];
            net.hear(to, g);
        }
        net.settle(&live, at_once, rng).map(Some)
    };
    let rounds = match go() {
        Ok(r) => r.unwrap(),
        Err(e) => {
            if net.is_fork(&live) || net.adminless(&live) {
                t.skipped += 1;
                return;
            }
            t.runs += 1;
            if !e.0.starts_with("a node by itself") && net.wrong(&live).contains(LONE) { t.count("never at rest beside a lone reading", 1) } else { t.add(e.0, story(plan, evs, gone, Some(&net))) }
            return;
        }
    };
    // (nor where the last admins went apart: nobody is left to replace the keys)
    if net.is_fork(&live) || net.adminless(&live) {
        t.skipped += 1;
        return;
    }
    t.runs += 1;
    t.rounds = t.rounds.max(rounds);
    t.commits += net.commits();
    t.count("with several current keys once", u64::from(net.nodes.iter().any(|n| !n.perm.forks().keys.is_empty())));
    let wrong = net.wrong(&live);
    // (one gone for good had made the latest of several: the others wait for it, and each side counts its own)
    if gone.is_some_and(|g| net.waits_for(&live, g)) {
        t.count("a fork of keys waits for who is gone", 1);
        return;
    }
    // (a grant or revoke that one alone had in time who may say nothing of it any more: it reads by it, and nobody else does)
    let lone = wrong.contains(LONE);
    for w in wrong {
        if lone && w != LONE {
            t.count("wrong beside a lone reading", 1);
            continue;
        }
        if w.starts_with("(kept)") {
            t.count(if w.contains("whose keys") { "keys only one who is out has" } else if w.contains("rival") { "one goes by a rival that somebody out made" } else { "one below admin reads the roles otherwise" }, 1);
            continue;
        }
        t.add(w, story(plan, evs, gone, Some(&net)));
    }
    for (i, who, x, yes, no) in net.written(&live) {
        if lone {
            break;
        }
        t.count("texts", 1);
        // (where nobody who counts it may say so, it stays with those who had it)
        if !no.is_empty() && yes.iter().any(|&p| net.levels(p).on.get(&x) >= Some(&Write)) {
            t.add("a text counts at some and not at others".into(), format!("text {i}: counts at {yes:?}, not at {no:?}\n{}", story(plan, evs, gone, Some(&net))));
        }
        if yes.is_empty() && !no.is_empty() {
            if net.still(&live, who, &x) && net.author_in(no[0], i) && live.contains(&who) {
                t.add("a text is lost whose author is here and still in".into(), format!("text {i}\n{}", story(plan, evs, gone, Some(&net))));
            } else {
                t.count("texts lost, their author out or gone", 1);
            }
        }
    }
}

/// Many behind one actor, who revoke each other, leave and write apart, and hear of it now and then.
fn crowd(rng: &mut Rng) -> (Plan, Vec<Ev>) {
    let people = 4 + rng.below(2);
    let who = (0..people).map(|p| (P(p), if p > 0 && rng.below(4) == 0 { Write } else { Admin })).collect();
    let plan = Plan { people, things: vec![(true, who), (false, vec![(A(0), Admin)])] };
    let evs = (0..3 + rng.below(7)).map(|_| {
        let (p, q) = (rng.below(people), rng.below(people));
        match rng.below(8) {
            0..=2 => Ev::Revoke(p, 0, P(q)),
            3 => Ev::Leave(p, 0),
            4 | 5 => Ev::Write(p, 1),
            _ => Ev::Sync(p, q),
        }
    }).collect();
    (plan, evs)
}

/// Half of them of a `crowd`.
fn random(n: u64, seed: u64, loops: bool, gone: bool, rules: Rules) -> Tally {
    each(n, |i, t| {
        let mut rng = Rng::thread(seed, i as usize);
        let (plan, evs) = if i % 4 < 2 && !loops { crowd(&mut rng) } else {
            let plan = plan(&mut rng, loops);
            let evs = (0..2 + rng.below(7)).map(|_| event_or_leave(&mut rng, &plan)).collect();
            (plan, evs)
        };
        let gone = gone.then(|| rng.below(plan.people));
        run(&plan, &evs, gone, i % 2 == 0, rules, &mut rng, t);
    })
}

/// Honest people, somebody revoked who makes things up after each batch, in time and late, and honest ones who go on: beside
/// the same with nothing made up. What each honest node reads is to be the same, but where a fork is left open.
fn hostile(n: u64, seed: u64, rules: Rules) -> Tally {
    each(n, |i, t| {
        let mut rng = Rng::thread(seed, i as usize);
        let plan = plan(&mut rng, false);
        let all: Vec<usize> = (0..plan.people).collect();
        let mut a = Net::new(&plan, rules);
        let bad = rng.below(plan.people);
        let live: Vec<usize> = all.iter().copied().filter(|&p| p != bad).collect();
        let mut evs: Vec<Ev> = vec![];
        for _ in 0..rng.below(6) {
            // (much of it the bad one's: whom it let in, what it wrote)
            let (n, q) = (rng.below(plan.things.len()), rng.below(plan.people));
            evs.push(match rng.below(6) {
                0 => Ev::Grant(bad, n, P(q), [Write, Admin][rng.below(2)]),
                1 => Ev::Write(bad, n),
                2 => Ev::Sync(bad, q),
                _ => event_or_leave(&mut rng, &plan),
            });
        }
        // every way of the bad one's into anything goes
        let by = plan.things.iter().enumerate().flat_map(|(n, x)| x.1.iter().filter(|w| w.0 == P(bad)).map(move |_| n)).collect::<Vec<_>>();
        for n in by {
            evs.extend(live.iter().map(|&p| Ev::Revoke(p, n, P(bad))));
        }
        let rest: Vec<Ev> = (0..1 + rng.below(5)).map(|_| event_or_leave(&mut rng, &plan)).filter(|e| !touches(e, bad)).collect();
        let play = |net: &mut Net, evs: &[Ev], rng: &mut Rng, live: &[usize]| -> bool {
            evs.iter().filter(|e| !matches!(e, Ev::Sync(p, q) if p == q)).all(|&e| net.act(e).is_ok()) && net.settle(live, false, rng).is_ok()
        };
        if !play(&mut a, &evs, &mut rng, &all) || a.is_fork(&all) || (0..plan.things.len()).any(|n| a.still_any(&all, bad, n)) {
            t.skipped += 1;
            return;
        }
        let mut b = a.clone();
        let mut made = vec![];
        // now and then a friend of the bad one's is still in, who writes and is no admin
        let friend = live.iter().copied().find(|&p| rng.below(2) == 0 && (0..plan.things.len()).all(|n| !a.is_admin(p, n)) && (0..plan.things.len()).any(|n| a.still_any(&all, p, n)));
        for e in &rest {
            for _ in 0..rng.below(3) {
                let to = live[rng.below(live.len())];
                let by = friend.filter(|_| rng.below(2) == 0).unwrap_or(bad);
                made.push(b.make_up(by, by == bad, to, &mut rng));
            }
            let (one, two) = (a.act(*e), b.act(*e));
            let (ok, too) = (one.is_ok(), two.is_ok());
            if !ok {
                t.skipped += 1;
                return;
            }
            if !too {
                t.runs += 1;
                t.add("a node never rests beside what was made up".into(), story(&plan, &evs, Some(bad), Some(&b)));
                return;
            }
        }
        let to = live[rng.below(live.len())];
        made.push(b.make_up(bad, true, to, &mut rng));
        let (mut r1, mut r2) = (Rng::thread(seed, 7), Rng::thread(seed, 7));
        // (nor where the last admins left or were revoked apart: nobody is left to replace the keys)
        if a.settle(&live, false, &mut r1).is_err() || a.is_fork(&live) || a.adminless(&live) {
            t.skipped += 1;
            return;
        }
        t.runs += 1;
        t.count("made up", made.len() as u64);
        t.count("with a friend still in", u64::from(friend.is_some()));
        if let Err(e) = b.settle(&live, false, &mut r2) {
            t.add(format!("beside what was made up: {}", e.0), story(&plan, &rest, Some(bad), Some(&b)));
            return;
        }
        for &p in &live {
            if b.open_at(p) {
                t.count("a fork is left open", 1);
                continue;
            }
            // (what a friend says for people gone is little, and what came in time counts no more: spec/actors.md §5.3; and until it seals the
            // keys it made nobody writes by them)
            let of = |net: &Net| {
                let (roles, mut texts) = net.reading(p);
                texts.retain(|&n, _| friend.is_none() || a.reading(p).1.get(&n) == Some(&true) && b.reading(p).1.contains_key(&n) && net.still(&live, net.text_by(n), &net.text_on(n)));
                (roles, texts)
            };
            if of(&a) != of(&b) {
                t.add("a node reads otherwise for what was made up".into(), format!("P{p}: {:?}\nbeside it: {:?}\n{}", a.reading(p), b.reading(p), story(&plan, &rest, Some(bad), Some(&b))));
            }
            if let Some(&i) = made.iter().find(|&&i| friend.is_none() && b.made_up_counts(p, i) && !a.still_in_at(p, bad, i, &b)) {
                t.add("what was made up counts".into(), format!("{i} at P{p}\n{}", story(&plan, &rest, Some(bad), Some(&b))));
            }
        }
        for w in b.wrong(&live) {
            if !w.starts_with("(kept)") && !a.wrong(&live).contains(&w) {
                t.add(format!("beside what was made up: {w}"), story(&plan, &rest, Some(bad), Some(&b)));
            }
        }
    })
}

/// Whether `e` lets `bad` do or have something.
fn touches(e: &Ev, bad: usize) -> bool {
    match *e {
        Ev::Sync(p, q) => p == bad || q == bad,
        Ev::Write(p, _) | Ev::Leave(p, _) => p == bad,
        Ev::Grant(p, _, h, _) | Ev::Revoke(p, _, h) | Ev::Lower(p, _, h) => p == bad || h == P(bad),
    }
}

fn runs(or: u64) -> u64 {
    std::env::var("RUNS").ok().and_then(|x| x.parse().ok()).unwrap_or(or)
}

// spec/actors.md, Honest successions settle; §8 Rest
#[test]
fn honest_revokes_settle() {
    let t = random(300, 1, false, false, RULES);
    assert!(t.wrong.is_empty(), "{}", t.say());
}

// spec/actors.md, Replaced keys give nothing
#[test]
fn what_is_made_up_moves_nothing() {
    let t = hostile(400, 6, RULES);
    assert!(t.wrong.is_empty(), "{}", t.say());
}

// spec/actors.md §8: Ann revokes admin Ben, and is gone before anybody hears who may replace the admin key. Cat, a writer, makes a
// write succession and rests; Dan, an admin who comes later, makes an admin one.
#[test]
fn a_writer_replaces_what_it_may_and_rests() {
    let plan = Plan { people: 4, things: vec![(true, vec![(P(0), Admin), (P(1), Admin), (P(2), Write), (P(3), Admin)]), (false, vec![(A(0), Admin)])] };
    let mut net = Net::new(&plan, Rules { at_once: false, ..RULES });
    assert!(net.act(Ev::Revoke(0, 0, P(1))).unwrap());
    assert_eq!(net.successions(), 0);
    net.rules.at_once = true;
    net.hear(2, 0);
    assert!(net.alone(2).unwrap());
    assert_eq!(net.successions(), 1);
    assert!(!net.alone(2).unwrap());
    net.hear(3, 2);
    assert!(net.alone(3).unwrap());
    assert_eq!((net.successions(), net.by_admins()), (2, 1));
    let mut rng = Rng(1);
    net.settle(&[2, 3], false, &mut rng).unwrap();
    assert_eq!((net.successions(), net.wrong(&[2, 3])), (2, Default::default()));
}

#[test]
#[ignore = "property"]
fn honest_revokes_settle_large() {
    let t = random(runs(20_000), 2, false, false, RULES);
    println!("{}", t.say());
    assert!(t.wrong.is_empty());
}

#[test]
#[ignore = "property"]
fn honest_revokes_settle_loops() {
    // (several at once may go on for long: spec/actors.md §8 Rest)
    let t = random(runs(3_000), 3, true, false, RULES);
    println!("{}", t.say());
    assert!(t.wrong.keys().all(|k| k.starts_with("never comes to rest, all acting at once")));
}

#[test]
#[ignore = "property"]
fn honest_revokes_settle_gone() {
    let t = random(runs(10_000), 2, false, true, RULES);
    println!("{}", t.say());
    assert!(t.wrong.is_empty());
}

#[test]
#[ignore = "property"]
fn what_is_made_up_moves_nothing_large() {
    let t = hostile(runs(20_000), 5, RULES);
    println!("{}", t.say());
    assert!(t.wrong.is_empty());
}

// Each rule turned off is to show.
#[test]
#[ignore = "property"]
fn controls() {
    let n = runs(6_000);
    for (name, rules) in [
        ("the rules", RULES),
        ("no words", Rules { words: false, ..RULES }),
        ("words by date alone", Rules { by_author: false, ..RULES }),
        ("nobody left out, loops", Rules { left_out: false, ..RULES }),
        ("causes stay behind", Rules { causes: false, ..RULES }),
        ("one made by who is out is not due", Rules { inner_author: false, ..RULES }),
        ("nobody hands over", Rules { hands: false, ..RULES }),
        ("nothing is put out", Rules { puts: false, ..RULES }),
        ("the other side's keys are replaced too", Rules { sides: false, ..RULES }),
        ("an admin replaces all for a reader", Rules { least: false, ..RULES }),
        ("leaves name nothing", Rules { lists: false, ..RULES }),
    ] {
        for gone in [false, true] {
            let t = random(n, 2, name.ends_with("loops"), gone, rules);
            println!("{name}{}: {} runs; {:?}; {:?}", if gone { ", one gone" } else { "" }, t.runs, t.wrong.iter().map(|(k, v)| (k, v.0)).collect::<Vec<_>>(), t.counts);
        }
    }
}

// spec/actors.md §8 Rest: P1 and P2 replace the keys of A0 apart, and P0, who judges A0 from outside, hears of both at once. P2 replaces its own
// again. P3, who has not heard of that, joins the first two. P0 goes by P2's, so not by the join, and by nothing in place of P1's: it seals to a
// key that is current on no line, which is due at once.
#[test]
fn a_node_rests_beside_a_join_it_does_not_go_by() {
    let plan = Plan { people: 7, things: vec![(true, (1..7).map(|p| (P(p), Admin)).collect()), (true, vec![(P(0), Admin), (A(0), Admin)])] };
    let mut net = Net::new(&plan, RULES);
    net.act(Ev::Revoke(1, 0, P(4))).unwrap();
    net.act(Ev::Revoke(2, 0, P(5))).unwrap();
    net.hear(3, 1);
    net.hear(3, 2);
    net.hear(0, 3);
    net.act(Ev::Revoke(2, 0, P(6))).unwrap();
    net.hear(0, 2);
    net.alone(3).unwrap();
    net.hear(0, 3);
    net.alone(0).unwrap();
}
