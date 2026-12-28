//! More attacks on actors by who was once let in (see `attack`): what a succession takes by its date (spec/actors.md §4.2), by links,
//! lowered roles, several nodes and actors, two friends. Each test says what should hold.

use crate::attack::*;
use crate::common::world::World;
use crate::common::*;
use crate::links::shared_by;
use osis_base::{Clock as _, CommitId, Role, Tid, Value};
use osis_blob::ShareLink;
use osis_schema::Codec as _;

use Role::*;

fn roles(w: &World, i: usize, on: &str, who: &[&str]) -> Vec<Option<Role>> {
    let t = w.is(on);
    who.iter().map(|a| w.nodes[i].engine.core.role_now(&w.is(a), &t)).collect()
}

fn forks(w: &World, i: usize) -> usize {
    w.nodes[i].engine.forks_held().len()
}

/// Nodes 2 and 3 joined t by a link at `role`, and node 3 wrote where it may. Whoever kept the link's text, no more, gives L new keys, dated
/// before both joins or now, after an admin ended the link or not. What nodes 0 to 3 have of t before and after.
fn kept_text(role: Role, back: bool, ended: bool) -> [Vec<(Vec<Option<Role>>, Option<String>)>; 2] {
    let (mut w, link) = shared_by(|s| s.role = role);
    let start = now(&w);
    w.tick();
    for i in [2, 3] {
        w.follows(i, &link);
        w.joins(i, &link).unwrap();
        w.tell();
    }
    if role >= Write {
        w.writes(3, "t", "by who joined").unwrap();
    }
    w.tell();
    if ended {
        w.nodes[0].engine.end_link(&ShareLink::actor(&link.seed).1.tid()).unwrap();
        w.tick();
        w.tell();
    }
    let state = |w: &mut World| (0..4).map(|i| (roles(w, i, "t", &["#2", "#3"]), w.reads(i, "t"))).collect::<Vec<_>>();
    let was = state(&mut w);
    assert_eq!(was[0].0, [Some(role); 2]);
    let mut m = Forger::of(&w, 2);
    let (k, r) = ShareLink::actor(&link.seed);
    m.secrets = vec![k];
    m.records.insert(r.tid(), r.clone());
    let l = m.first(r.tid(), Admin).unwrap();
    let (p, _) = m.whole(&l, if back { start } else { now(&w) });
    show(&mut w, &[0, 1, 2, 3], &p);
    w.tell();
    w.tell();
    for i in 0..4 {
        for f in w.nodes[i].engine.forks_held() {
            for x in f {
                let name = |t: &Tid| w.things.iter().find(|x| x.1 == t).map(|x| x.0.to_string()).or_else(|| (0..4).find(|i| w.nodes[*i].engine.tid() == *t).map(|i| format!("#{i}")));
                println!("node {i}: on {:?} by {:?} actor {:?} stands {}", name(&x.thing), name(&x.author), x.actor.map(|a| name(&a)), x.stands);
            }
            println!("--");
        }
    }
    let is = state(&mut w);
    if is != was {
        let picks: Vec<_> = w.nodes[0].engine.forks_held().into_iter().flatten().filter(|x| !x.stands).collect();
        for x in picks {
            println!("shown {:?} choose {:?}", w.nodes[0].engine.forks(9).0.len(), w.nodes[0].engine.choose(x.commit, x.actor));
        }
        w.tick();
        w.tell();
        println!("after node 0 chose: {:?}", state(&mut w));
    }
    [was, is]
}

// spec/links.md Properties, Bounded: whoever holds a link's text lowers and revokes no one but L
#[test]
fn a_links_text_takes_no_joiner_out() {
    let [was, is] = kept_text(Write, true, false);
    assert_eq!(is, was);
}

#[test]
fn a_read_links_text_takes_no_joiner_out() {
    let [was, is] = kept_text(Read, true, false);
    assert_eq!(is, was);
}

// (the controls: once the link is ended, or dated now, nobody goes)
#[test]
fn an_ended_links_text_or_an_honest_date_takes_no_joiner_out() {
    for (back, ended) in [(true, true), (false, false)] {
        let [was, is] = kept_text(Write, back, ended);
        assert_eq!(is, was, "dated back {back}, ended {ended}");
    }
}

/// Mallory, node 1, minted T, let node 0 in as admin and node 3 to write, both wrote; Mallory gave its own actor new keys, honestly,
/// and its node says what it has to say. Node 4 came after that. Node 0 lowers Mallory to `to`. Then Mallory gives its actor new keys
/// again, dated just after the first time. What nodes 0, 3 and 4 have of T, before that and after, and how many forks they show.
fn lowered(to: Option<Role>) -> [Vec<(Vec<Option<Role>>, Option<String>, usize)>; 2] {
    let mut w = World::new(5);
    w.make(1, "T", "#1", &[0, 3]);
    w.grants(1, "T", "#0", Admin);
    w.grants(1, "T", "#3", Write);
    w.tell();
    w.writes(3, "T", "text").unwrap();
    w.tell();
    let mut m = Forger::of(&w, 1);
    let first = m.first(w.is("#1"), Admin).unwrap();
    let at = now(&w);
    let (p, second) = m.whole(&first, at);
    show(&mut w, &[0, 1, 3], &p);
    w.tick();
    w.tell();
    // (its node has not the new secret: the word is said by hand, by the new keys)
    let t = w.is("T");
    let me = w.is("#1");
    let gave: Vec<CommitId> = {
        let e = &w.nodes[0].engine;
        e.commit_ids().into_iter().filter(|c| e.header(c).is_some_and(|h| h.author() == me && h.things().contains(&t))).collect()
    };
    let v = w.nodes[0].clock.now_wall_ms().0;
    let word = m.role(&second, v, &[(t, "vouches.0", osis_base::Time(v).to_value())], |cb| {
        let mut l = gave.clone();
        l.sort();
        cb.list = Some(l.into());
        cb.role.as_mut().unwrap().against = vec![p.id];
    });
    show(&mut w, &[0, 1, 3], &word);
    assert!(w.nodes[0].engine.header(&word.id).is_some(), "control: the word is taken");
    w.tick();
    w.tell();
    w.away = [1].into();
    w.nodes[4].engine.hold(osis_base::Strong(t)).unwrap();
    w.grants(0, "T", "#4", Read);
    w.tell();
    match to {
        Some(r) => w.lowers(0, "T", "#1", r).unwrap(),
        None => w.revokes(0, "T", "#1").unwrap(),
    }
    w.tell();
    let state = |w: &mut World| [0, 3, 4].map(|i| (roles(w, i, "T", &["#0", "#1", "#3", "#4"]), w.reads(i, "T"), forks(w, i))).to_vec();
    let was = state(&mut w);
    let (p, _) = m.whole(&second, at + 1);
    show(&mut w, &[0, 3, 4], &p);
    w.tell();
    w.tell();
    [was, state(&mut w)]
}

// spec/actors.md Properties, One revoked takes nobody along: who is lowered neither
#[test]
fn one_lowered_takes_nobody_along() {
    for to in [None, Some(Read), Some(Write)] {
        let [was, is] = lowered(to);
        println!("lowered to {to:?}: {is:?}");
        assert!(is.iter().zip(&was).all(|(a, b)| (&a.0, &a.1) == (&b.0, &b.1)), "lowered to {to:?}: {was:?}, then {is:?}");
    }
}
