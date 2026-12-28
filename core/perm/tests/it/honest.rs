//! What honest people and hostile ones come to, by nodes that act as `net` has them.

use crate::net::{Ev, Net, Plan, Rules, Who, RULES};
use osis_base::Role;
use roles_model::Rng;
use std::collections::BTreeMap;
use Role::{Admin, Read, Write};
use Who::{A, P};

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
            if net.is_fork(&live) { t.skipped += 1 } else { t.runs += 1; t.add(e.0, story(plan, evs, gone, Some(&net))) }
            return;
        }
    };
    if net.is_fork(&live) {
        t.skipped += 1;
        return;
    }
    t.runs += 1;
    t.rounds = t.rounds.max(rounds);
    t.commits += net.commits();
    t.count("with several current keys once", u64::from(net.nodes.iter().any(|n| !n.perm.forks().keys.is_empty())));
    for w in net.wrong(&live) {
        if w.starts_with("(kept)") {
            t.count("one below admin reads the roles otherwise", 1);
            continue;
        }
        t.add(w, story(plan, evs, gone, Some(&net)));
    }
    for (i, who, x, yes, no) in net.texts(&live) {
        t.count("texts", 1);
        // (where nobody who counts it may say so, it stays with those who had it)
        if !no.is_empty() && yes.iter().any(|&p| net.levels(p).get(&x) >= Some(&Write)) {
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

fn random(n: u64, seed: u64, loops: bool, gone: bool, rules: Rules) -> Tally {
    each(n, |i, t| {
        let mut rng = Rng::thread(seed, i as usize);
        let plan = plan(&mut rng, loops);
        let evs: Vec<Ev> = (0..2 + rng.below(7)).map(|_| event(&mut rng, &plan)).collect();
        let gone = gone.then(|| rng.below(plan.people));
        run(&plan, &evs, gone, i % 2 == 0, rules, &mut rng, t);
    })
}

#[test]
fn honest_revokes_settle() {
    let t = random(300, 1, false, false, RULES);
    assert!(t.wrong.is_empty(), "{}", t.say());
}

#[test]
#[ignore = "property"]
fn honest_revokes_settle_large() {
    let n: u64 = std::env::var("RUNS").ok().and_then(|x| x.parse().ok()).unwrap_or(20_000);
    let t = random(n, 2, false, false, RULES);
    println!("{}", t.say());
    assert!(t.wrong.is_empty());
}

