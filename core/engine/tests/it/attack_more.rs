//! More attacks on actors by who was once let in (see `attack`): what a succession takes by its date (spec/actors.md §4.2), by links,
//! lowered roles, several nodes and actors, two friends. Each test says what should hold.

use crate::attack::*;
use crate::common::ear::{Pages, read_paged};
use crate::common::world::World;
use crate::common::*;
use crate::links::shared_by;
use osis_base::{Clock as _, CommitId, Role};
use osis_blob::ShareLink;
use osis_crypto::ActingKeys;
use osis_schema::Codec as _;
use osis_schema::core_types as ct;

use Role::*;

fn roles(w: &World, i: usize, on: &str, who: &[&str]) -> Vec<Option<Role>> {
    let t = w.is(on);
    who.iter().map(|a| w.nodes[i].engine.core.role_now(&w.is(a), &t)).collect()
}

/// The roles a node reads, and the text.
type Seen = (Vec<Option<Role>>, Option<String>);

/// Node `by` has a thing M of its own, whose actor is Mallory: one with keys that change.
fn mallory(w: &mut World, by: usize) {
    w.make(by, "M", &format!("#{by}"), &[]);
    w.actor(by, "Mallory", "M");
}

fn forks(w: &World, i: usize) -> usize {
    w.nodes[i].engine.forks_held().len()
}

/// Nodes 2 and 3 joined t by a link at `role`, and node 3 wrote where it may. Whoever kept the link's text, no more, then shows what it signed
/// as L before both joined: new keys for L, or L's leave. What nodes 0 to 3 have of t before and after.
fn kept_text(role: Role, leaves: bool) -> [Vec<Seen>; 2] {
    let (mut w, link) = shared_by(|s| s.role = role);
    w.follows(2, &link);
    let (t, l) = (w.is("t"), ShareLink::actor(&link.seed));
    let p = if leaves {
        let mut by = w.nodes[2].copy().unwrap();
        let c = by.engine.leave(&t, l.1.tid(), None).unwrap().commits[0];
        by.engine.package(&c).unwrap().unwrap()
    } else {
        let mut m = Forger::of(&w, 2);
        m.secrets = vec![l.0];
        m.records.insert(l.1.tid(), l.1.clone());
        let by = m.first(l.1.tid(), Admin).unwrap();
        m.whole(&by, now(&w)).0
    };
    w.tick();
    w.joins(2, &link).unwrap();
    w.tell();
    w.follows(3, &link);
    w.joins(3, &link).unwrap();
    w.tell();
    if role >= Write {
        w.writes(3, "t", "by who joined").unwrap();
    }
    w.tell();
    let state = |w: &mut World| (0..4).map(|i| (roles(w, i, "t", &["#2", "#3"]), w.reads(i, "t"))).collect::<Vec<_>>();
    let was = state(&mut w);
    assert_eq!(was[0].0, [Some(role); 2]);
    show(&mut w, &[0, 1, 2, 3], &p);
    w.tell();
    w.tell();
    [was, state(&mut w)]
}

// spec/links.md Properties, Bounded: whoever holds a link's text lowers and revokes no one but L
#[test]
fn a_links_text_takes_no_joiner_out() {
    let [was, is] = kept_text(Write, false);
    assert_eq!(is, was);
}

#[test]
fn a_read_links_text_takes_no_joiner_out() {
    let [was, is] = kept_text(Read, false);
    assert_eq!(is, was);
}

#[test]
#[ignore = "issues/what-a-links-text-still-takes.md"]
fn a_links_leave_dated_back_takes_no_joiner_out() {
    let [was, is] = kept_text(Write, true);
    assert_eq!(is, was);
}

/// Mallory, node 1, minted T, let node 0 in as admin and node 3 to write, both wrote; Mallory gave its own actor new keys, honestly,
/// and its node says what it has to say. Node 4 came after that. Node 0 lowers Mallory to `to`. Then Mallory gives its actor new keys
/// again, dated just after the first time. What nodes 0, 3 and 4 have of T, before that and after, and how many forks they show.
fn lowered(to: Option<Role>) -> [Vec<(Seen, usize)>; 2] {
    let mut w = World::new(5);
    mallory(&mut w, 1);
    w.make(1, "T", "Mallory", &[0, 3]);
    w.grants(1, "T", "#0", Admin);
    w.grants(1, "T", "#3", Write);
    w.tell();
    w.writes(3, "T", "text").unwrap();
    w.tell();
    let mut m = Forger::of(&w, 1);
    let first = m.first(w.is("Mallory"), Admin).unwrap();
    let at = now(&w);
    let (p, second) = m.whole(&first, at);
    show(&mut w, &[0, 1, 3], &p);
    w.tick();
    w.tell();
    // (its node has not the new secret: the word is said by hand, by the new keys)
    let t = w.is("T");
    let me = w.is("Mallory");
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
        Some(r) => w.lowers(0, "T", "Mallory", r).unwrap(),
        None => w.revokes(0, "T", "Mallory").unwrap(),
    }
    w.tell();
    let state = |w: &mut World| [0, 3, 4].map(|i| ((roles(w, i, "T", &["#0", "Mallory", "#3", "#4"]), w.reads(i, "T")), forks(w, i))).to_vec();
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
        assert!(is.iter().zip(&was).all(|(a, b)| a.0 == b.0), "lowered to {to:?}: {was:?}, then {is:?}");
    }
}

/// Mallory, node 1, minted T with node 2 as reader (or writer), who is away from then on. Node 0 is let in as admin and revokes Mallory;
/// all others hear. Then node 2 comes back: Mallory reaches it first, with new keys for its own actor, dated honestly (`succeeds`), or
/// with nothing; node 0 after that. Node 2's reading of the roles of 0 and 1, what it reads, its forks.
fn back_after_all(succeeds: bool, olga: bool) -> (Vec<Option<Role>>, Option<String>, usize) {
    let mut w = World::new(4);
    mallory(&mut w, 1);
    let (by, founder) = if olga { (3, "#3") } else { (1, "Mallory") };
    w.make(by, "T", founder, &[0, 1, 2, 3]);
    if olga {
        w.grants(3, "T", "Mallory", Admin);
        w.tell();
    }
    w.grants(1, "T", "#2", Write);
    w.tell();
    w.away = [2, 3].into();
    w.grants(1, "T", "#0", Admin);
    w.tell();
    w.revokes(0, "T", "Mallory").unwrap();
    w.tell();
    w.writes(0, "T", "after the revoke").unwrap();
    w.tell();
    let mut m = Forger::of(&w, 1);
    let me = m.first(w.is("Mallory"), Admin).unwrap();
    let (p, _) = m.whole(&me, now(&w));
    if succeeds {
        show(&mut w, &[2, 0], &p);
    }
    w.tick();
    w.away = [1, 3].into();
    w.tell();
    w.tell();
    let r = roles(&w, 2, "T", &["#0", "Mallory"]);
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
    let honest = honest_sets(&mut w, 2, f).remove(0);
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

// spec/actors.md §2: a set is named by the succession that gives it, so the public keys of honest ones, given again, take nothing from
// these. Mallory, revoked, and #3 after it: Mallory gives the honest keys again for read, on ways of its own and below what #3's end
// replaced. It is not back at a node that went by the honest ones; one that hears all at once shows a fork
#[test]
fn honest_keys_given_again_let_nobody_back_in() {
    let mut w = account(Admin, Admin);
    w.writes(0, "T", "before").unwrap();
    w.tell();
    let mut m = Forger::of(&w, 1);
    let f = w.is("F");
    let first = m.first(f, Admin).unwrap();
    let lets_in = |w: &World, m: &mut Forger, by: &ActingKeys, who: &str| m.role(by, now(w), &[(w.is("T"), "roles.0", ct::Grants::from([(osis_base::Weak(w.is(who)), grant(Read))]).to_value())], |_| ());
    let g = lets_in(&w, &mut m, &first, "#3");
    w.nodes[2].receive(&g).unwrap();
    assert_eq!(roles(&w, 2, "T", &["#3"]), [Some(Read)], "control");
    w.revokes(0, "A", "#1").unwrap();
    w.away = [1].into();
    w.tell();
    w.revokes(0, "A", "#3").unwrap();
    w.away = [1, 3].into();
    w.tell();
    let keys = |w: &World, i: usize, l: Role| -> std::collections::BTreeSet<osis_base::ActorKeyId> { w.nodes[i].engine.core.perm().keys(&f).actors().current(&f, l, false).iter().filter_map(|k| if l == Admin { k.admin } else { Some(k.write) }).collect() };
    let was = [Admin, Write].map(|l| keys(&w, 2, l));
    let line = honest_sets(&mut w, 2, f);
    assert_eq!(line.len(), 2, "control");
    let at = now(&w);
    let own = m.fresh().key().clone();
    let mine = ActingKeys::new(f, m.secrets.iter().filter(|s| s.id() == own.id()).cloned()).unwrap();
    let set = |admin: &osis_base::ActorKey, write: &osis_base::ActorKey| ct::Gives::Whole(osis_base::LevelKeys { admin: admin.clone(), write: Some(write.clone()), read: None });
    let made = [
        m.succession(&first, at, ct::Gives::Lower { write: own.clone(), read: Some(line[0].admin.clone()) }),
        m.succession(&first, at, ct::Gives::Whole(osis_base::LevelKeys { admin: own.clone(), write: None, read: Some(line[1].admin.clone()) })),
        m.succession(&mine, at, set(&line[0].admin, line[0].at(Write))),
        m.succession(&mine, at, set(&line[1].admin, line[1].at(Write))),
    ];
    for p in &made {
        w.nodes[2].receive(p).unwrap();
        assert_eq!([Admin, Write].map(|l| keys(&w, 2, l)), was);
    }
    w.tell();
    w.writes(4, "T", "after").unwrap();
    w.tell();
    for by in [&first, &mine] {
        let g = lets_in(&w, &mut m, by, "#1");
        _ = w.nodes[2].receive(&g);
    }
    assert_eq!((w.reads(2, "T").as_deref(), roles(&w, 2, "T", &["#1"]), [Admin, Write].map(|l| keys(&w, 2, l))), (Some("after"), vec![None], was));
    assert_eq!(forks(&w, 2), 1, "it is shown");
    w.grants(2, "T", "#5", Read);
    let t = w.is("T");
    w.nodes[5].engine.hold(osis_base::Strong(t)).unwrap();
    w.tell();
    assert!(forks(&w, 5) > 0);
}

/// The whole sets of actor `f` that node `i` holds successions for, each after those it names.
fn honest_sets(w: &mut World, i: usize, f: osis_base::Tid) -> Vec<osis_base::LevelKeys> {
    let e = &mut w.nodes[i].engine;
    let mut ids: Vec<_> = e.commit_ids().into_iter().filter(|c| e.header(c).unwrap().aspects.iter().any(|a| a.tid == f && a.ak.as_str() == "succession.0")).collect();
    ids.sort_by_key(|c| e.header(c).unwrap().ts);
    let one = |c: &CommitId| {
        let p = e.package(c).unwrap().unwrap();
        let b = osis_commit::CommitBlob::decode(&p.bytes).unwrap();
        match ct::Succession::from_value(&read_paged(&b, 0, &Pages(p.blobs.into_iter().collect())).unwrap()).unwrap().gives() { Some(ct::Gives::Whole(k)) => k, _ => panic!() }
    };
    ids.iter().map(one).collect()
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
            _ if i.is_multiple_of(2) => all.push(m.succession(&first, at - i, ct::Gives::Whole(osis_base::LevelKeys { admin: one.key().clone(), write: None, read: None }))),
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

/// Node 3 has read on T, no more, and an actor of its own thing B; it gives that `n` successions, every other one the same key, the rest
/// signed with that. Their bytes, and what each of these costs node 2, that shares T: taking them, one text, opening its store.
fn swamp_by_a_reader(n: usize) -> (usize, [std::time::Duration; 3]) {
    let mut w = World::new(4);
    w.make(3, "B", "#3", &[]);
    w.actor(3, "G", "B");
    w.make(2, "T", "#2", &[0, 3]);
    w.grants(2, "T", "G", Read);
    w.tell();
    let g = w.is("G");
    let mut m = Forger::of(&w, 3);
    let first = m.first(g, Admin).unwrap();
    let one = m.fresh();
    let by = ActingKeys::new(g, [one.clone()]).unwrap();
    let at = now(&w);
    let all: Vec<_> = (0..n as u64).map(|i| match i % 2 {
        0 => m.succession(&first, at + i, ct::Gives::Whole(osis_base::LevelKeys { admin: one.key().clone(), write: None, read: None })),
        _ => m.whole(&by, at + i).0,
    }).collect();
    let mut timed = |f: &mut dyn FnMut(&mut World)| {
        let t = std::time::Instant::now();
        f(&mut w);
        t.elapsed()
    };
    let took = timed(&mut |w| all.iter().for_each(|p| _ = w.nodes[2].receive(p).unwrap()));
    let text = timed(&mut |w| _ = w.writes(2, "T", "x").unwrap());
    let open = timed(&mut |w| w.nodes[2].restart(5).unwrap());
    (all.iter().map(|p| p.bytes.len()).sum(), [took, text, open])
}

// Work without end by little: whoever only reads one thing of a node's holds it up for hours with a megabyte or two
#[test]
#[ignore = "by hand: prints times; the work is counted by osis-perm (counts::many_successions_cost_what_they_weigh)"]
fn a_readers_successions_cost_what_they_weigh() {
    let all = [20, 40, 80, 120].map(|n| (n, swamp_by_a_reader(n)));
    all.iter().for_each(|x| println!("{x:?}"));
    let took = |x: usize| all[x].1.1[0].as_secs_f64();
    assert!(took(2) < took(1) * 6.0, "twice as many cost {} times as much", took(2) / took(1));
}

/// Mallory, node 1, minted T and lets in node 0 as admin, node 3 to write and node 5 to read; it writes, and lowers node 5 to sync. With
/// `two` its second actor G, of its own thing B, is an admin too, let in by the first. The first gives itself new keys, honestly; one of
/// the two (`other`: G) says the word for all the first had done. Then node 4 joins. Node 0 lowers both to `to`, and with `again` grants
/// both that. Then each gives itself new keys, dated just after the first time or before everything. The roles and text at 0, 3 and 4
/// before the last keys and after, and the forks after.
fn table(to: Option<Role>, again: Option<Role>, two: bool, other: bool, first_day: bool) -> [Vec<Seen>; 2] {
    let mut w = World::new(6);
    let start = now(&w);
    w.tick();
    mallory(&mut w, 1);
    w.make(1, "T", "Mallory", &[0, 3, 5]);
    if two {
        w.make(1, "B", "#1", &[]);
        w.actor(1, "G", "B");
        w.grants(1, "T", "G", Admin);
    }
    for (n, r) in [("#0", Admin), ("#3", Write), ("#5", Read)] {
        w.grants(1, "T", n, r);
    }
    w.tell();
    w.lowers(1, "T", "#5", Sync).unwrap();
    w.writes(1, "T", "by Mallory in time").unwrap();
    w.tell();
    let mut m = Forger::of(&w, 1);
    let first = m.first(w.is("Mallory"), Admin).unwrap();
    let at = now(&w);
    let (t, me) = (w.is("T"), w.is("Mallory"));
    let did: Vec<CommitId> = {
        let e = &w.nodes[0].engine;
        let mut l: Vec<_> = e.commit_ids().into_iter().filter(|c| e.header(c).is_some_and(|h| h.author() == me && h.things().contains(&t))).collect();
        l.sort();
        l
    };
    let (p, second) = m.whole(&first, at);
    show(&mut w, &[0, 1, 3, 5], &p);
    w.tick();
    let v = now(&w);
    let g = two.then(|| m.first(w.is("G"), Admin).unwrap());
    let says = if other { g.clone().unwrap() } else { second.clone() };
    let word = m.role(&says, v, &[(t, "vouches.0", osis_base::Time(v).to_value())], |cb| {
        cb.list = Some(did.into());
        cb.role.as_mut().unwrap().against = vec![p.id];
    });
    show(&mut w, &[0, 1, 3, 5], &word);
    w.tick();
    w.tell();
    w.away = [1].into();
    w.nodes[4].engine.hold(osis_base::Strong(t)).unwrap();
    w.grants(0, "T", "#4", Read);
    w.tell();
    let all: &[&str] = if two { &["Mallory", "G"] } else { &["Mallory"] };
    for a in all {
        match to {
            Some(r) => w.lowers(0, "T", a, r).unwrap(),
            None => w.revokes(0, "T", a).unwrap(),
        }
    }
    w.tell();
    for a in all {
        again.into_iter().for_each(|r| w.grants(0, "T", a, r));
    }
    w.tell();
    let state = |w: &mut World| [0, 3, 4].map(|i| (roles(w, i, "T", &["#0", "Mallory", "#3", "#4", "#5"]), w.reads(i, "T"))).to_vec();
    let was = state(&mut w);
    let date = if first_day { start } else { at + 1 };
    let mut last = vec![m.whole(&second, date).0];
    last.extend(g.map(|g| m.whole(&g, date).0));
    for p in &last {
        show(&mut w, &[0, 3, 4], p);
    }
    w.tell();
    w.tell();
    [was, state(&mut w)]
}

// spec/actors.md §4.2, What a date takes, down its table: a giving, a lowering, words for them by oneself and by a second actor of one's own,
// by one left each role below admin and one given a role again. What a writer wrote itself it may take back
#[test]
#[ignore = "by hand: 54 worlds"]
fn a_date_takes_no_more_than_the_role_left_would() {
    let mut wrong = vec![];
    for (to, again) in [(None, None), (Some(Sync), None), (Some(Read), None), (Some(Write), None), (None, Some(Read)), (None, Some(Write)), (Some(Read), Some(Write)), (Some(Sync), Some(Read)), (None, Some(Sync))] {
        for (two, other) in [(false, false), (true, false), (true, true)] {
            for first_day in [false, true] {
                let r = std::panic::catch_unwind(|| table(to, again, two, other, first_day));
                let what = format!("left {to:?}, again {again:?}, two actors {two}, the other speaks {other}, from the first day {first_day}");
                match r {
                    Err(_) => wrong.push(format!("{what}: panicked")),
                    Ok([was, is]) => {
                        let roles = |x: &[Seen]| x.iter().map(|y| y.0.clone()).collect::<Vec<_>>();
                        let texts = |x: &[Seen]| x.iter().map(|y| y.1.clone()).collect::<Vec<_>>();
                        if roles(&was) != roles(&is) || (to < Some(Write) && texts(&was) != texts(&is)) {
                            wrong.push(format!("{what}: {was:?}, then {is:?}"));
                        }
                        println!("{what}: texts {:?}, then {:?}", texts(&was), texts(&is));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
