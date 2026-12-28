//! More attacks on actors by who was once let in (see `attack`): what a succession takes by its date (spec/actors.md §4.2), by links,
//! lowered roles, several nodes and actors, two friends. Each test says what should hold.

use crate::attack::*;
use crate::common::world::World;
use crate::common::*;
use crate::links::shared_by;
use osis_base::{Clock as _, CommitId, Role, Tid};
use osis_blob::ShareLink;
use osis_crypto::ActingKeys;
use osis_schema::Codec as _;
use osis_schema::core_types as ct;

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
#[ignore = "fault: a date takes what its actor may not undo in the open (spec/actors.md §4.2)"]
fn a_links_text_takes_no_joiner_out() {
    let [was, is] = kept_text(Write, true, false);
    assert_eq!(is, was);
}

#[test]
#[ignore = "fault: a date takes what its actor may not undo in the open (spec/actors.md §4.2)"]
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
#[ignore = "fault: a date takes a word of its actor's own whatever role is left (spec/actors.md §4.2)"]
fn one_lowered_takes_nobody_along() {
    for to in [None, Some(Read), Some(Write)] {
        let [was, is] = lowered(to);
        println!("lowered to {to:?}: {is:?}");
        assert!(is.iter().zip(&was).all(|(a, b)| (&a.0, &a.1) == (&b.0, &b.1)), "lowered to {to:?}: {was:?}, then {is:?}");
    }
}

/// Mallory, node 1, minted T with node 2 as reader (or writer), who is away from then on. Node 0 is let in as admin and revokes Mallory;
/// all others hear. Then node 2 comes back: Mallory reaches it first, with new keys for its own actor, dated honestly (`succeeds`), or
/// with nothing; node 0 after that. Node 2's reading of the roles of 0 and 1, what it reads, its forks.
fn back_after_all(succeeds: bool, olga: bool) -> (Vec<Option<Role>>, Option<String>, usize) {
    let mut w = World::new(4);
    let (by, founder) = if olga { (3, "#3") } else { (1, "#1") };
    w.make(by, "T", founder, &[0, 1, 2, 3]);
    if olga {
        w.grants(3, "T", "#1", Admin);
        w.tell();
    }
    w.grants(1, "T", "#2", Write);
    w.tell();
    w.away = [2, 3].into();
    w.grants(1, "T", "#0", Admin);
    w.tell();
    w.revokes(0, "T", "#1").unwrap();
    w.tell();
    w.writes(0, "T", "after the revoke").unwrap();
    w.tell();
    let mut m = Forger::of(&w, 1);
    let me = m.first(w.is("#1"), Admin).unwrap();
    let (p, _) = m.whole(&me, now(&w));
    if succeeds {
        show(&mut w, &[2, 0], &p);
    }
    w.tick();
    w.away = [1, 3].into();
    w.tell();
    w.tell();
    let r = roles(&w, 2, "T", &["#0", "#1"]);
    (r, w.reads(2, "T"), forks(&w, 2))
}

// spec/actors.md Properties: who was away hears of the revoke whatever the revoked one showed it first; else it is shown a fork
#[test]
fn who_was_away_hears_of_a_revoke_after_the_revoked_ones_new_keys() {
    for olga in [false, true] {
        let good = back_after_all(false, olga);
        assert_eq!(good.0, [Some(Admin), None], "control");
        let is = back_after_all(true, olga);
        println!("olga {olga}: {is:?}, else {good:?}");
        assert!((&is.0, &is.1) == (&good.0, &good.1) || is.2 > 0, "olga {olga}: {is:?}, else {good:?}");
    }
}

// spec/actors.md Properties, Replaced keys give nothing: F writes T and may let others in, no admin. Mallory, just revoked from A, lets a
// friend in as F at who has not heard. That falls everywhere once the succession comes, and nobody speaks for it
#[test]
fn one_behind_an_actor_that_may_grant_lets_nobody_in_once_revoked() {
    let mut w = World::new(5);
    w.make(0, "A", "#0", &[1]);
    w.grants(0, "A", "#1", Admin);
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(2, "T", "#2", &[0, 1, 3, 4]);
    w.grants_with(2, "T", "F", &osis_schema::core_types::Grant { may_grant: true, ..grant(Write) }, osis_engine::flows::grants::History::All);
    w.grants(2, "T", "#4", Write);
    w.tell();
    w.away = [0, 3].into();
    // (the honest one first, by its date)
    w.revokes(0, "A", "#1").unwrap();
    w.grants(1, "T", "#3", Write);
    w.tell();
    assert_eq!([2, 4].map(|i| roles(&w, i, "T", &["#3"])[0]), [Some(Write); 2], "control: before anybody heard");
    w.away = [1].into();
    w.tell();
    w.tell();
    assert_eq!([0, 2, 4].map(|i| roles(&w, i, "T", &["#3"])[0]), [None; 3]);
    println!("forks held {:?}, shown {:?}", [0, 2, 4].map(|i| forks(&w, i)), [0, 2, 4].map(|i| w.nodes[i].engine.forks(9).0));
}

// spec/actors.md §7, With the succession: one revoked sees who was left by the succession that its revoke made due, and by none after it
#[test]
fn one_revoked_opens_what_one_succession_tells_and_no_later_one() {
    for (reads, writes) in [(false, false), (true, false), (true, true)] {
        let mut w = World::new(6);
        w.make(0, "A", "#0", &[1, 2, 3, 4]);
        for n in ["#1", "#2", "#3", "#4"] {
            w.grants(0, "A", n, Admin);
        }
        w.tell();
        w.actor(0, "F", "A");
        w.tell();
        let mut each = vec![];
        for (n, who) in ["#1", "#2", "#3"].into_iter().enumerate() {
            w.revokes(0, "A", who).unwrap();
            if writes {
                w.writes(0, "A", who).unwrap();
            }
            w.away.insert(n + 1);
            if reads {
                w.tell();
            }
            let k = w.nodes[1].engine.identity().key().clone();
            each.push(w.ear.opens_told(&[k]).len());
        }
        let zero = w.nodes[0].engine.identity().key().clone();
        assert_eq!(w.ear.opens_told(&[zero]).len(), 3, "control: node 0 opens all");
        println!("told with others {reads}, content between {writes}: {each:?}");
        assert_eq!(each[2], each[0], "told with others {reads}, content between {writes}: {each:?}");
    }
}

// spec/actors.md §2, §7: G reads A, and gives itself the very keys that F, A's actor, goes by. Those behind F come to rest, write no more
// for it than once, and all still read and write
#[test]
fn a_reader_that_takes_the_actors_own_keys_moves_nobody() {
    let mut w = World::new(5);
    w.make(0, "A", "#0", &[4]);
    w.grants(0, "A", "#4", Admin);
    w.make(3, "B", "#3", &[]);
    w.tell();
    w.actor(0, "F", "A");
    w.actor(3, "G", "B");
    w.tell();
    w.grants(0, "A", "G", Read);
    let a = w.is("A");
    w.nodes[3].engine.hold(osis_base::Strong(a)).unwrap();
    w.make(2, "T", "#2", &[0, 3, 4]);
    w.grants(2, "T", "F", Write);
    w.tell();
    let mut m = Forger::of(&w, 3);
    let f = m.records[&w.is("F")].keys().unwrap().clone();
    let by = m.first(w.is("G"), Admin).unwrap();
    let at = now(&w);
    let p = m.succession(&by, at, ct::Gives::Whole(f));
    show(&mut w, &[0, 2, 3, 4], &p);
    w.tell();
    for i in [0, 2, 4] {
        w.writes(i, "T", &format!("by {i}")).unwrap();
        w.tell();
        for j in [0, 2, 4] {
            assert_eq!(w.reads(j, "T"), Some(format!("by {i}")));
        }
    }
    let before = commits(&w, 0);
    for _ in 0..3 {
        w.nodes.iter_mut().for_each(|p| p.tick().unwrap());
        w.tell();
    }
    assert_eq!(commits(&w, 0), before);
}

// spec/actors.md §3: Mallory, revoked, gives by its old key a rival set of the honest admin key and a write key of its own. Who was there
// goes on; who joins after comes to the same; and Mallory's write key writes nothing
#[test]
fn a_rival_set_with_the_honest_admin_key_gives_nothing() {
    let mut w = account(Admin, Write);
    w.writes(0, "T", "before").unwrap();
    w.tell();
    w.revokes(0, "A", "#1").unwrap();
    w.away = [1].into();
    w.tell();
    let f = w.is("F");
    let honest = {
        let e = &mut w.nodes[2].engine;
        let c = e.commit_ids().into_iter().find(|c| e.header(c).unwrap().aspects.iter().any(|a| a.ak.as_str() == "succession.0")).unwrap();
        let p = e.package(&c).unwrap().unwrap();
        let b = osis_commit::CommitBlob::decode(&p.bytes).unwrap();
        match ct::Succession::from_value(&read_paged(&b, 0, &Pages(p.blobs.into_iter().collect())).unwrap()).unwrap().gives() { Some(ct::Gives::Whole(k)) => k, _ => panic!() }
    };
    let mut m = Forger::of(&w, 1);
    let by = m.first(f, Admin).unwrap();
    let own = m.fresh();
    let at = now(&w);
    let p = m.succession(&by, at, ct::Gives::Whole(osis_base::LevelKeys { admin: honest.admin.clone(), write: Some(own.key().clone()), read: None }));
    show(&mut w, &[0, 2, 4], &p);
    w.tell();
    w.grants(2, "T", "#5", Read);
    let t = w.is("T");
    w.nodes[5].engine.hold(osis_base::Strong(t)).unwrap();
    w.tell();
    println!("node 5: {:?}, forks {}", w.reads(5, "T"), forks(&w, 5));
    // the next honest one ends it at every node
    w.revokes(0, "A", "#3").unwrap();
    w.away = [1, 3].into();
    w.tell();
    for (i, v) in [(0, "one"), (4, "two"), (2, "three")] {
        w.writes(i, "T", v).unwrap();
        w.tell();
        for j in [0, 2, 4, 5] {
            assert_eq!((w.reads(j, "T").as_deref(), forks(&w, j)), (Some(v), 0), "node {j}");
        }
    }
}

/// What node 0 does for `n` successions of F by one with its first key: rivals; a line; rivals that all give one key, and as many
/// signed with that.
fn swamp(n: usize, how: usize) -> (std::time::Duration, std::time::Duration) {
    let mut w = account(Admin, Write);
    for v in 0..5 {
        w.writes(0, "T", &format!("{v}")).unwrap();
    }
    w.tell();
    w.revokes(0, "A", "#1").unwrap();
    w.away = [1].into();
    w.tell();
    let f = w.is("F");
    let mut m = Forger::of(&w, 1);
    let first = m.first(f, Admin).unwrap();
    let at = now(&w);
    let mut all = vec![];
    let mut by = first.clone();
    let one = m.fresh();
    for i in 0..n {
        let i = i as u64;
        match how {
            0 => all.push(m.whole(&first, at - i).0),
            1 => {
                let (p, next) = m.whole(&by, at - i);
                by = next;
                all.push(p);
            }
            _ if i % 2 == 0 => all.push(m.succession(&first, at - i, ct::Gives::Whole(osis_base::LevelKeys { admin: one.key().clone(), write: None, read: None }))),
            _ => {
                let k = ActingKeys::new(f, [one.clone()]).unwrap();
                all.push(m.whole(&k, at - i).0);
            }
        }
    }
    let mut spent = [0, 2].map(|i| {
        let t = std::time::Instant::now();
        for p in &all {
            _ = w.nodes[i].receive(p);
        }
        t.elapsed()
    });
    let t = std::time::Instant::now();
    w.nodes[0].engine.tick().unwrap();
    spent[0] += t.elapsed();
    (spent[0], spent[1])
}

#[test]
#[ignore = "by hand: prints what a flood of successions costs"]
fn a_flood_of_successions_costs() {
    for how in 0..3 {
        for n in [25, 50, 100, 200] {
            println!("how {how}, {n}: behind F, outside {:?}", swamp(n, how));
        }
    }
}

// The same one step further out: B's actor G is an admin of A, whose actor is F. Mallory is out of B; whom A has on it, and when that
// changes, is told later by successions it does not open
#[test]
fn one_revoked_a_step_away_opens_what_one_succession_tells_and_no_later_one() {
    let mut w = World::new(6);
    w.make(0, "B", "#0", &[1, 2, 3]);
    for n in ["#1", "#2", "#3"] {
        w.grants(0, "B", n, Admin);
    }
    w.tell();
    w.actor(0, "G", "B");
    w.make(0, "A", "#0", &[1, 2, 3]);
    w.grants(0, "A", "G", Admin);
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    let mut each = vec![];
    for (n, who) in ["#1", "#2", "#3"].into_iter().enumerate() {
        w.revokes(0, "B", who).unwrap();
        w.away.insert(n + 1);
        w.tell();
        let k = w.nodes[1].engine.identity().key().clone();
        each.push(w.ear.opens_told(&[k]).len());
    }
    // (one of G and one of F)
    println!("told a step away {each:?}");
    assert!(each[0] > 0, "control");
    assert_eq!(each[2], each[0], "told a step away: {each:?}");
}
